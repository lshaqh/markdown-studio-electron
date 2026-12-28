// ===========================================================
//  Markdown Studio · Tauri 2 壳层（原 Electron main.js / preload.js 的移植）
//  负责：窗口、原生菜单、托盘、单实例、文件对话框、最近文件、
//        后台驻留偏好、开机自启、窗口状态记忆、剪贴板、未保存关闭流程。
//  前端（renderer/）通过 renderer/js/tauri-native.js 暴露的 window.native 调用本文件命令。
// ===========================================================

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, State};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_clipboard_manager::ClipboardExt as _;
use tauri_plugin_dialog::DialogExt as _;
use tauri_plugin_opener::OpenerExt as _;

const MAX_TREE_FILES: usize = 5000;
const MAX_RECENT: usize = 12;
const MD_EXT: [&str; 6] = ["md", "markdown", "mdown", "mkd", "mdx", "txt"];
const SKIP_DIRS: [&str; 3] = ["node_modules", "dist", "build"];

/* ===========================================================
 *  状态
 * =========================================================== */

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Prefs {
    #[serde(rename = "closeToTray")]
    close_to_tray: bool,
    #[serde(rename = "autoLaunch")]
    auto_launch: bool,
    #[serde(rename = "tipShown")]
    tip_shown: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { close_to_tray: true, auto_launch: false, tip_shown: false }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrefsPatch {
    close_to_tray: Option<bool>,
    auto_launch: Option<bool>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct WindowState {
    width: f64,
    height: f64,
    x: Option<f64>,
    y: Option<f64>,
    maximized: bool,
    dark: bool,
}

struct AppState {
    pending_open: Mutex<Option<String>>,
    doc_dirty: AtomicBool,
    close_prompt_open: AtomicBool,
    force_quit: AtomicBool,
    quit_requested: AtomicBool,
    pending_close_action: Mutex<String>,
    prefs: Mutex<Prefs>,
    recent: Mutex<Vec<String>>,
    data_dir: PathBuf,
    zoom: Mutex<f64>,
}

impl AppState {
    fn new(data_dir: PathBuf) -> Self {
        let prefs = read_prefs(&data_dir);
        let recent = read_recent(&data_dir);
        Self {
            pending_open: Mutex::new(None),
            doc_dirty: AtomicBool::new(false),
            close_prompt_open: AtomicBool::new(false),
            force_quit: AtomicBool::new(false),
            quit_requested: AtomicBool::new(false),
            pending_close_action: Mutex::new("tray".to_string()),
            prefs: Mutex::new(prefs),
            recent: Mutex::new(recent),
            data_dir,
            zoom: Mutex::new(1.0),
        }
    }
}

/* ===========================================================
 *  数据文件（prefs.json / recent.json / window.json）
 * =========================================================== */

fn read_prefs(dir: &Path) -> Prefs {
    fs::read(dir.join("prefs.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Prefs>(&b).ok())
        .unwrap_or_default()
}

fn write_prefs(dir: &Path, prefs: &Prefs) {
    if let Ok(s) = serde_json::to_string_pretty(prefs) {
        let _ = fs::write(dir.join("prefs.json"), s);
    }
}

fn recent_file(dir: &Path) -> PathBuf {
    dir.join("recent.json")
}

fn read_recent(dir: &Path) -> Vec<String> {
    let raw = fs::read_to_string(recent_file(dir)).unwrap_or_default();
    let list: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
    list.into_iter().filter(|p| Path::new(p).is_file()).take(MAX_RECENT).collect()
}

fn write_recent(dir: &Path, list: &[String]) {
    if let Ok(s) = serde_json::to_string_pretty(list) {
        let _ = fs::write(recent_file(dir), s);
    }
}

fn load_window_state(dir: &Path) -> Option<WindowState> {
    let raw = fs::read_to_string(dir.join("window.json")).ok()?;
    let ws: WindowState = serde_json::from_str(&raw).ok()?;
    if ws.width <= 0.0 || ws.height <= 0.0 {
        return None;
    }
    Some(ws)
}

fn save_window_state(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else { return };
    let dir = app.state::<AppState>().data_dir.clone();
    let maximized = win.is_maximized().unwrap_or(false);
    // 最大化时保留上一次非最大化的尺寸与位置，避免把"最大化尺寸"写死成普通尺寸
    let mut ws = load_window_state(&dir).unwrap_or_default();
    ws.maximized = maximized;
    if !maximized {
        if let Ok(scale) = win.scale_factor() {
            if let Ok(size) = win.inner_size() {
                let s = size.to_logical::<f64>(scale);
                ws.width = s.width;
                ws.height = s.height;
            }
            if let Ok(pos) = win.outer_position() {
                let p = pos.to_logical::<f64>(scale);
                ws.x = Some(p.x);
                ws.y = Some(p.y);
            }
        }
    }
    if ws.width <= 0.0 { ws.width = 1440.0; }
    if ws.height <= 0.0 { ws.height = 900.0; }
    if let Ok(s) = serde_json::to_string(&ws) {
        let _ = fs::write(dir.join("window.json"), s);
    }
}

fn resolve_data_dir(app: &AppHandle) -> PathBuf {
    app.path().app_config_dir().unwrap_or_else(|_| {
        app.path()
            .home_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(".markdown-studio")
    })
}

/// 从旧 Electron 版的数据目录（%APPDATA%\markdown-studio 等）迁移偏好 / 最近文件 / 窗口状态。
/// 新目录里已经有数据时直接跳过；只在 Windows 有效（APPDATA 不存在时静默返回）。
fn migrate_legacy(dir: &Path) {
    if dir.join("prefs.json").exists() || dir.join("recent.json").exists() {
        return;
    }
    let Ok(appdata) = std::env::var("APPDATA") else { return };
    for name in ["markdown-studio", "Markdown Studio", "MarkdownStudio"] {
        let old = PathBuf::from(&appdata).join(name);
        if !old.is_dir() {
            continue;
        }
        let _ = fs::create_dir_all(dir);
        for f in ["prefs.json", "recent.json", "window.json"] {
            let src = old.join(f);
            let dst = dir.join(f);
            if src.is_file() && !dst.exists() {
                let _ = fs::copy(&src, &dst);
            }
        }
        break;
    }
}

fn public_prefs(prefs: &Prefs) -> serde_json::Value {
    serde_json::json!({
        "closeToTray": prefs.close_to_tray,
        "autoLaunch": prefs.auto_launch
    })
}

/* ===========================================================
 *  目录扫描
 * =========================================================== */

#[derive(Serialize, Clone)]
struct TreeEntry {
    path: String,
    abs: String,
}

fn is_md(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| MD_EXT.contains(&e.to_lowercase().as_str()))
        .unwrap_or(false)
}

fn walk_tree(dir: &Path, prefix: &str, out: &mut Vec<TreeEntry>) {
    if out.len() > MAX_TREE_FILES {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut items: Vec<(String, PathBuf, bool)> = Vec::new();
    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let is_dir = ent.file_type().map(|t| t.is_dir()).unwrap_or(false);
        items.push((name, ent.path(), is_dir));
    }
    // 目录在前、同类按名称排序（与原 Electron 侧的目录树观感一致）
    items.sort_by(|a, b| match (a.2, b.2) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.0.to_lowercase().cmp(&b.0.to_lowercase()),
    });
    for (name, p, is_dir) in items {
        if out.len() > MAX_TREE_FILES {
            return;
        }
        if is_dir {
            if SKIP_DIRS.contains(&name.as_str()) {
                continue;
            }
            walk_tree(&p, &format!("{prefix}{name}/"), out);
        } else if is_md(&name) {
            out.push(TreeEntry {
                path: format!("{prefix}{name}"),
                abs: p.to_string_lossy().to_string(),
            });
        }
    }
}

fn list_tree_entries(dir: &Path) -> Result<Vec<TreeEntry>, String> {
    if !dir.is_dir() {
        return Err(format!("目录不存在或不可访问：{}", dir.display()));
    }
    let mut out = Vec::new();
    walk_tree(dir, "", &mut out);
    Ok(out)
}

fn file_name_of(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

/// 从命令行参数里挑出要打开的 md 文件（双击 .md 时 Windows 把它作为 argv 传进来）
fn pick_file_from_argv(argv: &[String]) -> Option<String> {
    // 不同调用方传入的 argv 有的带程序路径、有的不带：统一全量扫描，
    // 程序自身的 .exe 不以 md 结尾，会被自然跳过
    for a in argv.iter() {
        if a.starts_with('-') {
            continue;
        }
        if !is_md(a) {
            continue;
        }
        let p = Path::new(a);
        if p.is_file() {
            let abs = if p.is_absolute() {
                p.to_path_buf()
            } else {
                std::env::current_dir().map(|d| d.join(p)).unwrap_or_else(|_| p.to_path_buf())
            };
            return Some(abs.to_string_lossy().to_string());
        }
    }
    None
}

/* ===========================================================
 *  托盘 / 偏好 / 登录项
 * =========================================================== */

fn apply_login_item(app: &AppHandle, prefs: &Prefs) {
    if prefs.auto_launch {
        let _ = app.autolaunch().enable();
    } else {
        let _ = app.autolaunch().disable();
    }
}

fn build_tray_menu(app: &AppHandle, prefs: &Prefs) -> tauri::Result<Menu<tauri::Wry>> {
    let show = MenuItem::with_id(app, "tray-show", "显示主界面", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let close_to_tray = CheckMenuItem::with_id(
        app,
        "tray-close-to-tray",
        "关闭时最小化到托盘",
        true,
        prefs.close_to_tray,
        None::<&str>,
    )?;
    let auto_launch = CheckMenuItem::with_id(
        app,
        "tray-auto-launch",
        "开机自动启动（后台）",
        true,
        prefs.auto_launch,
        None::<&str>,
    )?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "tray-quit", "退出 Markdown Studio", true, None::<&str>)?;
    Menu::with_items(app, &[&show, &sep1, &close_to_tray, &auto_launch, &sep2, &quit])
}

fn update_tray_menu(app: &AppHandle, prefs: &Prefs) {
    if let Ok(menu) = build_tray_menu(app, prefs) {
        if let Some(tray) = app.tray_by_id("main") {
            let _ = tray.set_menu(Some(menu));
        }
    }
}

fn handle_tray_menu(app: &AppHandle, id: &str) {
    match id {
        "tray-show" => show_main_window(app),
        "tray-close-to-tray" => {
            let cur = app.state::<AppState>().prefs.lock().unwrap().close_to_tray;
            apply_prefs_patch(
                app,
                PrefsPatch { close_to_tray: Some(!cur), auto_launch: None },
            );
        }
        "tray-auto-launch" => {
            let cur = app.state::<AppState>().prefs.lock().unwrap().auto_launch;
            apply_prefs_patch(
                app,
                PrefsPatch { close_to_tray: None, auto_launch: Some(!cur) },
            );
        }
        "tray-quit" => quit_app(app),
        _ => {}
    }
}

fn apply_prefs_patch(app: &AppHandle, patch: PrefsPatch) -> serde_json::Value {
    let state = app.state::<AppState>();
    {
        let mut prefs = state.prefs.lock().unwrap();
        if let Some(v) = patch.close_to_tray {
            prefs.close_to_tray = v;
        }
        if let Some(v) = patch.auto_launch {
            prefs.auto_launch = v;
        }
        write_prefs(&state.data_dir, &prefs);
    }
    let prefs = state.prefs.lock().unwrap().clone();
    apply_login_item(app, &prefs);
    update_tray_menu(app, &prefs);
    let public = public_prefs(&prefs);
    let _ = app.emit("prefs-changed", public.clone());
    public
}

/* ===========================================================
 *  窗口操作
 * =========================================================== */

fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

fn hide_to_tray(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
    save_window_state(app);
    // 首次隐藏记一次 tipShown（与原 Electron 版一致）；Tauri 无托盘气泡 API，不再弹气泡
    let state = app.state::<AppState>();
    let mut prefs = state.prefs.lock().unwrap().clone();
    if !prefs.tip_shown {
        prefs.tip_shown = true;
        write_prefs(&state.data_dir, &prefs);
        *state.prefs.lock().unwrap() = prefs;
    }
}

/// 关闭动作的最终落点：隐藏到托盘，或真正结束进程
fn finish_close(app: &AppHandle, action: &str) {
    save_window_state(app);
    let state = app.state::<AppState>();
    state.close_prompt_open.store(false, Ordering::SeqCst);
    if action == "quit" {
        state.force_quit.store(true, Ordering::SeqCst);
        app.exit(0);
    } else {
        hide_to_tray(app);
    }
}

fn quit_app(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.quit_requested.store(true, Ordering::SeqCst);
    if let Some(win) = app.get_webview_window("main") {
        // close 会走 CloseRequested：有未保存修改时先弹确认，没有则直接退出
        let _ = win.close();
    } else {
        app.exit(0);
    }
}

fn emit_menu(app: &AppHandle, cmd: &str, payload: Option<&str>) {
    let p = match payload {
        Some(v) => serde_json::json!(v),
        None => serde_json::Value::Null,
    };
    let _ = app.emit("menu-command", (cmd, p));
}

fn queue_open_file(app: &AppHandle, file: String) {
    show_main_window(app);
    let _ = app.emit("open-file", file);
}

/* ===========================================================
 *  原生菜单
 * =========================================================== */

fn recent_filtered(state: &AppState) -> Vec<String> {
    state
        .recent
        .lock()
        .unwrap()
        .iter()
        .filter(|p| Path::new(p.as_str()).is_file())
        .cloned()
        .collect()
}

fn build_app_menu(app: &AppHandle, state: &AppState) -> tauri::Result<Menu<tauri::Wry>> {
    let sep = || PredefinedMenuItem::separator(app);

    // ---------------- 文件 ----------------
    let file = Submenu::with_id(app, "file", "文件", true)?;
    let new_i = MenuItem::with_id(app, "new", "新建", true, Some("CmdOrCtrl+N"))?;
    let open_i = MenuItem::with_id(app, "open", "打开文件…", true, Some("CmdOrCtrl+O"))?;
    let open_folder_i =
        MenuItem::with_id(app, "open-folder", "打开文件夹…", true, Some("CmdOrCtrl+Shift+O"))?;
    let save_i = MenuItem::with_id(app, "save", "保存", true, Some("CmdOrCtrl+S"))?;
    let save_as_i = MenuItem::with_id(app, "save-as", "另存为…", true, Some("CmdOrCtrl+Shift+S"))?;
    let export_i = MenuItem::with_id(app, "export-html", "导出公众号 HTML…", true, None::<&str>)?;
    let hide_i = MenuItem::with_id(app, "file-hide", "隐藏到托盘", true, None::<&str>)?;
    let quit_i =
        MenuItem::with_id(app, "file-quit", "退出（结束后台驻留）", true, Some("CmdOrCtrl+Q"))?;

    let recent_sub = Submenu::with_id(app, "recent-sub", "最近打开", true)?;
    let recent_list = recent_filtered(state);
    if recent_list.is_empty() {
        let none = MenuItem::with_id(app, "recent-none", "（暂无）", false, None::<&str>)?;
        recent_sub.append(&none)?;
    } else {
        for (i, p) in recent_list.iter().enumerate() {
            let label = file_name_of(Path::new(p));
            let item = MenuItem::with_id(app, format!("recent:{i}"), label, true, None::<&str>)?;
            recent_sub.append(&item)?;
        }
    }

    file.append(&new_i)?;
    file.append(&open_i)?;
    file.append(&open_folder_i)?;
    file.append(&sep()?)?;
    file.append(&recent_sub)?;
    file.append(&sep()?)?;
    file.append(&save_i)?;
    file.append(&save_as_i)?;
    file.append(&export_i)?;
    file.append(&sep()?)?;
    file.append(&hide_i)?;
    file.append(&quit_i)?;

    // ---------------- 编辑 ----------------
    // 撤销/重做/剪切/复制/粘贴/全选不挂 accelerator：
    // 键盘快捷键交给 WebView（Ctrl+C/V/X/Z/A）与 CodeMirror（Mod-Z 等）原生处理，
    // 菜单点击走前端 JS 命令，避免菜单抢走按键导致粘贴两次 / 撤销两次。
    let edit = Submenu::with_id(app, "edit", "编辑", true)?;
    let undo_i = MenuItem::with_id(app, "edit-undo", "撤销", true, None::<&str>)?;
    let redo_i = MenuItem::with_id(app, "edit-redo", "重做", true, None::<&str>)?;
    let cut_i = MenuItem::with_id(app, "edit-cut", "剪切", true, None::<&str>)?;
    let copy_i = MenuItem::with_id(app, "edit-copy", "复制", true, None::<&str>)?;
    let paste_i = MenuItem::with_id(app, "edit-paste", "粘贴", true, None::<&str>)?;
    let select_all_i = MenuItem::with_id(app, "edit-selectall", "全选", true, None::<&str>)?;
    let find_i = MenuItem::with_id(app, "find", "查找替换", true, Some("CmdOrCtrl+F"))?;
    edit.append(&undo_i)?;
    edit.append(&redo_i)?;
    edit.append(&sep()?)?;
    edit.append(&cut_i)?;
    edit.append(&copy_i)?;
    edit.append(&paste_i)?;
    edit.append(&select_all_i)?;
    edit.append(&sep()?)?;
    edit.append(&find_i)?;

    // ---------------- 插入 ----------------
    let insert = Submenu::with_id(app, "insert", "插入", true)?;
    let bold_i = MenuItem::with_id(app, "act-bold", "加粗", true, Some("CmdOrCtrl+B"))?;
    let italic_i = MenuItem::with_id(app, "act-italic", "斜体", true, Some("CmdOrCtrl+I"))?;
    let link_i = MenuItem::with_id(app, "act-link", "链接", true, Some("CmdOrCtrl+K"))?;
    let code_i = MenuItem::with_id(app, "act-code", "行内代码", true, None::<&str>)?;
    let codeblock_i = MenuItem::with_id(app, "act-codeblock", "代码块", true, None::<&str>)?;
    let math_i = MenuItem::with_id(app, "act-math", "块级公式", true, None::<&str>)?;
    let table_i = MenuItem::with_id(app, "act-table", "表格", true, None::<&str>)?;
    let diagram_i = MenuItem::with_id(app, "act-diagram", "流程图", true, None::<&str>)?;
    let image_i = MenuItem::with_id(app, "act-image", "图片…", true, None::<&str>)?;
    insert.append(&bold_i)?;
    insert.append(&italic_i)?;
    insert.append(&link_i)?;
    insert.append(&sep()?)?;
    insert.append(&code_i)?;
    insert.append(&codeblock_i)?;
    insert.append(&math_i)?;
    insert.append(&table_i)?;
    insert.append(&diagram_i)?;
    insert.append(&image_i)?;

    // ---------------- 视图 ----------------
    let view = Submenu::with_id(app, "view", "视图", true)?;
    let v_split = MenuItem::with_id(app, "view-split", "分栏", true, Some("CmdOrCtrl+1"))?;
    let v_write = MenuItem::with_id(app, "view-write", "仅编辑", true, Some("CmdOrCtrl+2"))?;
    let v_read = MenuItem::with_id(app, "view-read", "仅阅读", true, Some("CmdOrCtrl+3"))?;
    let v_theme = MenuItem::with_id(app, "view-theme", "主题面板…", true, None::<&str>)?;
    let v_sidebar = MenuItem::with_id(
        app,
        "view-toggle-sidebar",
        "文件栏",
        true,
        Some("CmdOrCtrl+Shift+E"),
    )?;
    let v_dark = CheckMenuItem::with_id(app, "view-dark", "深色界面", true, false, None::<&str>)?;
    let v_zoom_reset = MenuItem::with_id(app, "zoom-reset", "实际大小", true, None::<&str>)?;
    let v_zoom_in = MenuItem::with_id(app, "zoom-in", "放大", true, None::<&str>)?;
    let v_zoom_out = MenuItem::with_id(app, "zoom-out", "缩小", true, None::<&str>)?;
    let v_fullscreen =
        MenuItem::with_id(app, "view-fullscreen", "全屏", true, Some("F11"))?;
    let v_devtools = MenuItem::with_id(app, "view-devtools", "开发者工具", true, None::<&str>)?;
    view.append(&v_split)?;
    view.append(&v_write)?;
    view.append(&v_read)?;
    view.append(&sep()?)?;
    view.append(&v_theme)?;
    view.append(&v_sidebar)?;
    view.append(&v_dark)?;
    view.append(&sep()?)?;
    view.append(&v_zoom_reset)?;
    view.append(&v_zoom_in)?;
    view.append(&v_zoom_out)?;
    view.append(&sep()?)?;
    view.append(&v_fullscreen)?;
    view.append(&v_devtools)?;

    // ---------------- 帮助 ----------------
    let help = Submenu::with_id(app, "help", "帮助", true)?;
    let h_shortcuts = MenuItem::with_id(app, "help-shortcuts", "快捷键说明", true, None::<&str>)?;
    let h_about = MenuItem::with_id(app, "help-about", "关于 Markdown Studio", true, None::<&str>)?;
    help.append(&h_shortcuts)?;
    help.append(&h_about)?;

    Menu::with_items(app, &[&file, &edit, &insert, &view, &help])
}

fn rebuild_menu(app: &AppHandle) {
    let state = app.state::<AppState>();
    if let Ok(menu) = build_app_menu(app, &state) {
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.set_menu(menu);
        }
    }
}

fn set_zoom_level(app: &AppHandle, z: f64) {
    let state = app.state::<AppState>();
    *state.zoom.lock().unwrap() = z;
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_zoom(z);
    }
}

fn handle_app_menu(app: &AppHandle, id: &str) {
    // 最近打开：recent:N
    if let Some(rest) = id.strip_prefix("recent:") {
        if let Ok(idx) = rest.parse::<usize>() {
            let list = recent_filtered(&app.state::<AppState>());
            if let Some(p) = list.get(idx) {
                queue_open_file(app, p.clone());
            }
        }
        return;
    }
    match id {
        // 文件
        "new" => emit_menu(app, "new", None),
        "open" => emit_menu(app, "open", None),
        "open-folder" => emit_menu(app, "open-folder", None),
        "save" => emit_menu(app, "save", None),
        "save-as" => emit_menu(app, "save-as", None),
        "export-html" => emit_menu(app, "export-html", None),
        "file-hide" => hide_to_tray(app),
        "file-quit" => quit_app(app),
        // 编辑
        "edit-undo" => emit_menu(app, "edit", Some("undo")),
        "edit-redo" => emit_menu(app, "edit", Some("redo")),
        "edit-cut" => emit_menu(app, "edit", Some("cut")),
        "edit-copy" => emit_menu(app, "edit", Some("copy")),
        "edit-paste" => emit_menu(app, "edit", Some("paste")),
        "edit-selectall" => emit_menu(app, "edit", Some("select-all")),
        "find" => emit_menu(app, "find", None),
        // 插入
        "act-bold" => emit_menu(app, "act", Some("bold")),
        "act-italic" => emit_menu(app, "act", Some("italic")),
        "act-link" => emit_menu(app, "act", Some("link")),
        "act-code" => emit_menu(app, "act", Some("code")),
        "act-codeblock" => emit_menu(app, "act", Some("codeblock")),
        "act-math" => emit_menu(app, "act", Some("math")),
        "act-table" => emit_menu(app, "act", Some("table")),
        "act-diagram" => emit_menu(app, "act", Some("diagram")),
        "act-image" => emit_menu(app, "act", Some("image")),
        // 视图
        "view-split" => emit_menu(app, "view", Some("split")),
        "view-write" => emit_menu(app, "view", Some("write")),
        "view-read" => emit_menu(app, "view", Some("read")),
        "view-theme" => emit_menu(app, "theme", None),
        "view-toggle-sidebar" => emit_menu(app, "toggle-sidebar", None),
        "view-dark" => emit_menu(app, "toggle-ui-dark", None),
        "zoom-reset" => set_zoom_level(app, 1.0),
        "zoom-in" => {
            let cur = *app.state::<AppState>().zoom.lock().unwrap();
            set_zoom_level(app, (cur * 1.1).min(2.0));
        }
        "zoom-out" => {
            let cur = *app.state::<AppState>().zoom.lock().unwrap();
            set_zoom_level(app, (cur / 1.1).max(0.5));
        }
        "view-fullscreen" => {
            if let Some(win) = app.get_webview_window("main") {
                let fs = win.is_fullscreen().unwrap_or(false);
                let _ = win.set_fullscreen(!fs);
            }
        }
        "view-devtools" => {
            if let Some(win) = app.get_webview_window("main") {
                win.open_devtools();
            }
        }
        // 帮助
        "help-shortcuts" => emit_menu(app, "shortcuts", None),
        "help-about" => emit_menu(app, "about", None),
        _ => {}
    }
}

/* ===========================================================
 *  最近文件写入
 * =========================================================== */

fn add_recent_internal(app: &AppHandle, path: &str) -> Vec<String> {
    let state = app.state::<AppState>();
    let mut list = recent_filtered(&state);
    list.retain(|p| p != path);
    list.insert(0, path.to_string());
    list.truncate(MAX_RECENT);
    write_recent(&state.data_dir, &list);
    *state.recent.lock().unwrap() = list.clone();
    rebuild_menu(app);
    list
}

/* ===========================================================
 *  命令（供前端 invoke 调用）
 * =========================================================== */

#[tauri::command]
async fn open_file_dialog(app: AppHandle) -> Result<Option<serde_json::Value>, String> {
    let picked = app
        .dialog()
        .file()
        .set_title("打开 Markdown 文件")
        .add_filter("Markdown", &["md", "markdown", "mdown", "mkd", "txt"])
        .add_filter("所有文件", &["*"])
        .blocking_pick_file();
    let Some(fp) = picked else { return Ok(None) };
    let path = fp.into_path().map_err(|e| e.to_string())?;
    let content = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let pstring = path.to_string_lossy().to_string();
    add_recent_internal(&app, &pstring);
    Ok(Some(serde_json::json!({
        "path": pstring,
        "name": file_name_of(&path),
        "content": content
    })))
}

#[tauri::command]
async fn save_as_dialog(
    app: AppHandle,
    default_name: String,
    content: String,
) -> Result<Option<serde_json::Value>, String> {
    let name = if default_name.trim().is_empty() {
        "untitled.md".to_string()
    } else {
        default_name.clone()
    };
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    let mut dlg = app.dialog().file().set_title("保存");
    dlg = if ext == "html" {
        dlg.add_filter("HTML 网页", &["html"]).add_filter("所有文件", &["*"])
    } else if ext == "txt" {
        dlg.add_filter("纯文本", &["txt"]).add_filter("所有文件", &["*"])
    } else {
        dlg.add_filter("Markdown", &["md"]).add_filter("所有文件", &["*"])
    };
    let dlg = dlg.set_file_name(name);
    let Some(fp) = dlg.blocking_save_file() else { return Ok(None) };
    let path = fp.into_path().map_err(|e| e.to_string())?;
    fs::write(&path, content.as_bytes()).map_err(|e| e.to_string())?;
    let pstring = path.to_string_lossy().to_string();
    add_recent_internal(&app, &pstring);
    Ok(Some(serde_json::json!({
        "path": pstring,
        "name": file_name_of(&path)
    })))
}

#[tauri::command]
async fn open_folder_dialog(app: AppHandle) -> Result<Option<serde_json::Value>, String> {
    let picked = app
        .dialog()
        .file()
        .set_title("选择文件夹")
        .blocking_pick_folder();
    let Some(fp) = picked else { return Ok(None) };
    let dir = fp.into_path().map_err(|e| e.to_string())?;
    let entries = list_tree_entries(&dir)?;
    let name = dir
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "文件夹".to_string());
    Ok(Some(serde_json::json!({
        "dir": dir.to_string_lossy(),
        "name": name,
        "entries": entries
    })))
}

#[tauri::command]
async fn read_file(path: String) -> serde_json::Value {
    match fs::read_to_string(&path) {
        Ok(content) => serde_json::json!({ "ok": true, "content": content }),
        Err(e) => serde_json::json!({ "ok": false, "error": e.to_string() }),
    }
}

#[tauri::command]
async fn write_file(path: String, content: String) -> serde_json::Value {
    match fs::write(&path, content.as_bytes()) {
        Ok(_) => serde_json::json!({ "ok": true }),
        Err(e) => serde_json::json!({ "ok": false, "error": e.to_string() }),
    }
}

#[tauri::command]
async fn list_tree(dir: String) -> serde_json::Value {
    match list_tree_entries(Path::new(&dir)) {
        Ok(entries) => serde_json::json!({ "ok": true, "entries": entries }),
        Err(e) => serde_json::json!({ "ok": false, "error": e }),
    }
}

#[tauri::command]
fn take_pending_file(state: State<'_, AppState>) -> Option<String> {
    state.pending_open.lock().unwrap().take()
}

#[tauri::command]
fn get_info(app: AppHandle) -> serde_json::Value {
    let path = app.path();
    let platform = if cfg!(target_os = "windows") {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    };
    serde_json::json!({
        "version": app.package_info().version.to_string(),
        "platform": platform,
        "home": path.home_dir().map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
        "pictures": path.picture_dir().map(|p| p.to_string_lossy().to_string()).unwrap_or_default()
    })
}

#[tauri::command]
fn set_title(app: AppHandle, title: String) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_title(if title.is_empty() { "Markdown Studio" } else { &title });
    }
}

#[tauri::command]
fn set_dirty(state: State<'_, AppState>, dirty: bool) {
    state.doc_dirty.store(dirty, Ordering::SeqCst);
}

#[tauri::command]
fn get_recent(state: State<'_, AppState>) -> Vec<String> {
    recent_filtered(&state)
}

#[tauri::command]
fn add_recent(app: AppHandle, path: String) -> Vec<String> {
    add_recent_internal(&app, &path)
}

#[tauri::command]
fn show_in_folder(app: AppHandle, path: String) {
    let _ = app.opener().reveal_item_in_dir(Path::new(&path));
}

#[tauri::command]
fn open_external(app: AppHandle, url: String) {
    let lower = url.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let _ = app.opener().open_url(&url, None::<&str>);
    }
}

#[tauri::command]
fn get_app_prefs(state: State<'_, AppState>) -> serde_json::Value {
    let prefs = state.prefs.lock().unwrap().clone();
    public_prefs(&prefs)
}

#[tauri::command]
fn set_app_prefs(app: AppHandle, patch: PrefsPatch) -> serde_json::Value {
    apply_prefs_patch(&app, patch)
}

#[tauri::command]
fn toggle_devtools(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        win.open_devtools();
    }
}

#[tauri::command]
fn read_clipboard(app: AppHandle) -> Option<String> {
    app.clipboard().read_text().ok()
}

#[tauri::command]
fn write_clipboard(app: AppHandle, text: String) -> bool {
    app.clipboard().write_text(text).is_ok()
}

/// 关闭确认弹窗的结果：save（JS 已保存）/ discard（不保存）/ cancel（取消关闭）
#[tauri::command]
fn close_prompt_finish(app: AppHandle, state: State<'_, AppState>, action: String) {
    state.close_prompt_open.store(false, Ordering::SeqCst);
    match action.as_str() {
        "save" | "discard" => {
            state.doc_dirty.store(false, Ordering::SeqCst);
            let pending = state.pending_close_action.lock().unwrap().clone();
            finish_close(&app, &pending);
        }
        _ => {
            state.quit_requested.store(false, Ordering::SeqCst);
        }
    }
}

/// 旧「保存并关闭」流程收尾（native.js 的 save-then-close 路径）
#[tauri::command]
fn app_close(app: AppHandle, state: State<'_, AppState>) {
    state.doc_dirty.store(false, Ordering::SeqCst);
    state.close_prompt_open.store(false, Ordering::SeqCst);
    let pending = state.pending_close_action.lock().unwrap().clone();
    finish_close(&app, &pending);
}

/* ===========================================================
 *  启动
 * =========================================================== */

/// 便携版：如果 exe 同级目录下放着 WebView2 固定运行时（`WebView2Runtime/msedgewebview2.exe`），
/// 就优先使用它，不依赖系统是否装过 WebView2。
/// 该环境变量必须在 Tauri 创建 WebView2 运行时之前设置，因此只能放在启动最前面调用。
/// 没有这个目录时什么都不做，行为与原来完全一致（走系统运行时的默认逻辑）。
fn setup_portable_webview2() {
    #[cfg(windows)]
    {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let runtime = dir.join("WebView2Runtime");
                if runtime.join("msedgewebview2.exe").is_file() {
                    std::env::set_var("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", &runtime);
                }
            }
        }
    }
}

pub fn run() {
    // 必须在 Builder 之前：WebView2 运行时在窗口创建时才初始化
    setup_portable_webview2();
    tauri::Builder::default()
        // 单实例必须最先注册：已有实例在后台时，再次双击 .md / 图标直接唤起现有窗口
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            let file = pick_file_from_argv(&argv);
            if let Some(f) = &file {
                {
                    let st = app.state::<AppState>();
                    *st.pending_open.lock().unwrap() = Some(f.clone());
                }
                show_main_window(app);
                let _ = app.emit("open-file", f.clone());
            } else if !argv.iter().any(|a| a == "--background") {
                show_main_window(app);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--background"]),
        ))
        .setup(|app| {
            let handle = app.handle().clone();
            let data_dir = resolve_data_dir(&handle);
            let _ = fs::create_dir_all(&data_dir);
            migrate_legacy(&data_dir);
            app.manage(AppState::new(data_dir.clone()));

            // 启动参数：双击 .md 时的文件，以及 --background（开机自启只驻留托盘）
            let args: Vec<String> = std::env::args().collect();
            let start_hidden = args.iter().any(|a| a == "--background");
            if let Some(file) = pick_file_from_argv(&args) {
                let st = app.state::<AppState>();
                *st.pending_open.lock().unwrap() = Some(file);
            }

            let prefs = app.state::<AppState>().prefs.lock().unwrap().clone();
            apply_login_item(&handle, &prefs);

            let win = app
                .get_webview_window("main")
                .ok_or("main window not found")?;

            // 原生菜单（含动态的「最近打开」）
            let state = app.state::<AppState>();
            let menu = build_app_menu(&handle, &state)?;
            win.set_menu(menu)?;

            // 托盘：左键点击显示主界面（不弹菜单），右键弹菜单。
            // 托盘创建失败时不阻断启动（回退为「关闭即退出」，与原 Electron 版一致）。
            if let Ok(tray_menu) = build_tray_menu(&handle, &prefs) {
                if let Ok(tray_icon) =
                    tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png"))
                {
                    let _ = TrayIconBuilder::with_id("main")
                        .icon(tray_icon)
                        .tooltip("Markdown Studio · 点击显示，右键更多")
                        .menu(&tray_menu)
                        .show_menu_on_left_click(false)
                        .on_menu_event(|app, event| {
                            handle_tray_menu(app, event.id().0.as_str())
                        })
                        .on_tray_icon_event(|tray, event| {
                            if let TrayIconEvent::Click {
                                button: MouseButton::Left,
                                button_state: MouseButtonState::Up,
                                ..
                            } = event
                            {
                                show_main_window(tray.app_handle());
                            }
                        })
                        .build(&handle);
                }
            }

            // 恢复上次窗口大小 / 位置 / 最大化
            let mut maximized = false;
            if let Some(ws) = load_window_state(&data_dir) {
                maximized = ws.maximized;
                let _ = win.set_size(LogicalSize::new(
                    ws.width.clamp(860.0, 8000.0),
                    ws.height.clamp(560.0, 8000.0),
                ));
                if let (Some(x), Some(y)) = (ws.x, ws.y) {
                    let _ = win.set_position(LogicalPosition::new(x, y));
                }
            }

            if !start_hidden {
                if maximized {
                    let _ = win.maximize();
                }
                let _ = win.show();
                let _ = win.set_focus();
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            open_file_dialog,
            save_as_dialog,
            open_folder_dialog,
            read_file,
            write_file,
            list_tree,
            take_pending_file,
            get_info,
            set_title,
            set_dirty,
            get_recent,
            add_recent,
            show_in_folder,
            open_external,
            get_app_prefs,
            set_app_prefs,
            toggle_devtools,
            read_clipboard,
            write_clipboard,
            close_prompt_finish,
            app_close
        ])
        .on_menu_event(|app, event| handle_app_menu(app, event.id().0.as_str()))
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                let state = app.state::<AppState>();
                if state.force_quit.load(Ordering::SeqCst) {
                    save_window_state(app);
                    return;
                }
                let prefs = state.prefs.lock().unwrap().clone();
                let has_tray = app.tray_by_id("main").is_some();
                let quitting = state.quit_requested.load(Ordering::SeqCst)
                    || !prefs.close_to_tray
                    || !has_tray;
                *state.pending_close_action.lock().unwrap() =
                    if quitting { "quit" } else { "tray" }.to_string();

                // 确认框已弹出时再次点 × ：忽略，不重复弹
                if state.close_prompt_open.load(Ordering::SeqCst) {
                    api.prevent_close();
                    return;
                }

                if state.doc_dirty.load(Ordering::SeqCst) {
                    api.prevent_close();
                    state.close_prompt_open.store(true, Ordering::SeqCst);
                    let _ = window.unminimize();
                    let _ = window.show();
                    let _ = window.set_focus();
                    let _ = app.emit("close-ask", serde_json::json!({ "quit": quitting }));
                    return;
                }

                if quitting {
                    // 显式结束进程：不依赖「最后一个窗口关闭后自动退出」的平台差异
                    save_window_state(app);
                    state.force_quit.store(true, Ordering::SeqCst);
                    app.exit(0);
                    return;
                }
                api.prevent_close();
                hide_to_tray(app);
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
