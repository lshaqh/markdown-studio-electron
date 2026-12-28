# Markdown Studio（Tauri 2 + Rust 桌面版）

离线 Markdown 编辑器 / 阅读器，Windows 桌面应用。支持公式、代码高亮、mermaid 图表、多主题、**一键导出微信公众号 HTML**，并且可以把 `.md` 设为默认打开程序。

> 2.0 起壳层从 Electron 换成 **Tauri 2（Rust 主进程）+ 系统 WebView2**：安装包从约 100 MB 量级降到几 MB，冷启动与内存占用明显下降；渲染层（CodeMirror 6 + marked + MathJax + mermaid + 26 套主题 + 公众号导出）保持不变。

---

## 一、构建（在 Windows 上）

需要 **Node.js 20+**、**Rust stable**（[rustup.rs](https://rustup.rs)，安装时选 MSVC 工具链，同时装好 Visual Studio Build Tools 的「使用 C++ 的桌面开发」）。Windows 10/11 自带 WebView2，无需额外安装。

```bash
# 1. 安装前端依赖（只有 Tauri CLI，很快）
npm install

# 2. 开发模式试跑（自动起 tauri dev）
npm run dev

# 3. 打包 NSIS 安装包
npm run build
```

产物在 `src-tauri/target/release/bundle/nsis/`：

| 文件 | 说明 |
|---|---|
| `Markdown Studio_2.0.1_x64-setup.exe` | NSIS 安装包，**安装时自动注册 .md / .markdown / .mdown / .mkd 文件关联** |

发布时还会额外出两个便携版产物（由 CI 组装，见工作流）：

| 文件 | 说明 |
|---|---|
| `Markdown-Studio_2.0.1_x64-portable.exe` | 单文件便携版（约 4 MB）：免安装、不写注册表，可直接运行 `src-tauri/target/release/markdown-studio.exe`；依赖系统 WebView2 |
| `Markdown-Studio_2.0.1_x64-portable-webview2.zip` | 便携版 + WebView2 固定运行时（约 440 MB）：解压即用，目录内 `WebView2Runtime/` 随 exe 一起带走 |

> 便携版检测逻辑：启动时若 exe 同级存在 `WebView2Runtime\msedgewebview2.exe`，就通过环境变量 `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER` 使用自带运行时；否则走系统 WebView2。便携版没有自动文件关联（需「打开方式 → 始终使用此应用」或命令行带路径打开）。

> 不需要本地环境时：往仓库推送 `v*` 标签（或在 Actions 里手动运行 **Build & Release (Windows)** 并填 tag），GitHub Actions 的 `windows-latest` 会自动编译并发布到 Releases（安装包 + 两种便携版）。

## 二、文件关联

安装包（NSIS）会自动把 `.md` / `.markdown` / `.mdown` / `.mkd` 注册到本应用，并在资源管理器右键菜单里出现「打开方式」。验证：

1. 装完后双击任意 `.md` → 直接打开并载入内容
2. 若之前关联给了别的编辑器：右键 md → 打开方式 → 选择其他应用 → 勾选「始终使用此应用」

想彻底取消：设置 → 应用 → 默认应用 → 按文件类型指定 → `.md` 改回其他程序。

## 三、桌面版特有的功能

| 功能 | 说明 |
|---|---|
| **双击 / 命令行打开** | `Markdown Studio.exe D:\docs\a.md` 也能打开；已开窗口时是「第二实例转发」，不会开两个窗口 |
| **原生文件夹树** | Ctrl+Shift+O 或顶栏「文件夹」，递归读任意目录（跳过 `.` 开头、`node_modules`、`dist`、`build`） |
| **记住上次的文件夹** | 左侧文件栏会记住上次打开的目录；设置里可开关「启动时自动打开上次的文件夹」（默认开启），启动时自动恢复目录树，不抢占当前文档 / 双击打开的文件 |
| **直接保存** | Ctrl+S 写回原文件，不再弹下载框；未命名文档才弹「另存为」 |
| **未保存提醒** | 关窗口或退出时若有改动，弹「保存 / 不保存 / 取消」（应用内弹窗） |
| **关闭后后台驻留** | 点 × 只隐藏窗口、进程与渲染状态全部保留；点托盘图标、再次双击图标或打开 `.md` 文件都直接恢复，无需重新加载 |
| **托盘菜单** | 左键点托盘图标显示主界面；右键：显示主界面、关闭时最小化到托盘（开关）、开机自动启动（开关）、退出 |
| **最近文件** | 文件 → 最近打开（存在 `%APPDATA%\com.mdstudio.editor\recent.json`） |
| **窗口状态记忆** | 隐藏 / 关闭时的位置、大小、是否最大化会记住 |
| **系统菜单 + 快捷键** | 见下表，全部走原生菜单，可在菜单里看到对应快捷键 |
| **导出 HTML** | 文件 → 导出公众号 HTML，直接存成 `.html` 文件 |

### 快捷键

| 键 | 动作 |
|---|---|
| `Ctrl+N` / `Ctrl+O` / `Ctrl+Shift+O` | 新建 / 打开文件 / 打开文件夹 |
| `Ctrl+S` / `Ctrl+Shift+S` | 保存 / 另存为 |
| `Ctrl+B` `Ctrl+I` `Ctrl+K` | 加粗 / 斜体 / 链接 |
| `Ctrl+F` | 编辑器内查找替换 |
| `Ctrl+1` `Ctrl+2` `Ctrl+3` | 分栏 / 仅编辑 / 仅阅读 |
| `Ctrl+Shift+E` | 收起或展开文件栏 |
| `Ctrl+Q` | 真正退出（结束后台驻留） |
| `F11` | 全屏 |
| `Ctrl+滚轮` | 缩放界面 |

> 说明：撤销 / 重做 / 剪切 / 复制 / 粘贴 / 全选在菜单里可点击，但不再挂全局加速键——`Ctrl+Z/X/C/V/A` 由 WebView 与 CodeMirror 原生处理，避免菜单抢键造成粘贴 / 撤销执行两次。菜单点击通过 CodeMirror 选区与 Rust 侧剪贴板命令完成。

### 后台驻留与秒开

点窗口右上角 × 时，默认不结束进程，只把窗口隐藏到系统托盘：CodeMirror 编辑器状态、预览 DOM、已加载的公式与图表引擎都留在内存里。之后从托盘图标、桌面快捷方式、开始菜单或 `.md` 文件关联唤起，都是直接显示现有窗口，不再走建窗 / 解析脚本 / 渲染文档这一整套冷启动流程。

要完全退出，用托盘右键菜单的「退出 Markdown Studio」、菜单「文件 → 退出」或 `Ctrl+Q`。若文档有未保存改动，无论隐藏还是退出都会先询问保存。

「设置」面板和托盘右键菜单里都能切换：

- **关闭时最小化到托盘**（默认开）：关掉后点 × 就是正常退出。
- **开机自动启动（后台）**（默认关）：登录时以 `--background` 启动，只驻留托盘不弹窗口。
- **启动时自动打开上次的文件夹**（默认开）：左侧文件栏恢复上次打开的目录。

偏好存在 `%APPDATA%\com.mdstudio.editor\prefs.json`，与窗口状态（`window.json`）、最近文件（`recent.json`）分开；首次启动会自动从旧版（`%APPDATA%\markdown-studio`）迁移这三个文件。渲染端设置与草稿存在 WebView 的 localStorage 里（从 1.8 等 Electron 旧版升级时，界面设置无法跨内核迁移，主题等需重新选一次）。托盘图标取自 `src-tauri/icons/tray.png`（16×16）。

## 四、编辑器（CodeMirror 6）

源码区使用 CodeMirror 6：

- Markdown 语法着色（标题、粗体、链接、行内代码、列表符号分色）
- 行号、当前行高亮、括号匹配、代码折叠
- `Ctrl+F` 搜索替换、多光标（`Alt+点击`）、矩形选择
- 列表自动续写：回车自动补 `- ` / `1. `，空项回车退出列表
- 大文档虚拟化渲染，10 万字也不卡

着色走 CSS 变量（`--cm-h1` 等），深色界面自动换配色。

## 五、目录结构

```
markdown-studio-electron/
├─ src-tauri/            Rust 壳层（Tauri 2）
│  ├─ src/main.rs        入口
│  ├─ src/lib.rs         窗口、原生菜单、托盘、单实例、文件对话框、最近文件、
│  │                     偏好、开机自启、窗口状态、剪贴板、未保存关闭流程
│  ├─ tauri.conf.json    窗口 / 打包 / 文件关联配置
│  ├─ capabilities/      权限声明（仅 core:default）
│  ├─ icons/             应用图标与托盘图标
│  ├─ Cargo.toml
│  └─ build.rs
├─ renderer/             渲染端（与 Web 版同一套代码）
│  ├─ index.html
│  ├─ css/app.css
│  ├─ js/
│  │  ├─ editor.js       CodeMirror 6 适配层（暴露 textarea 兼容 API）
│  │  ├─ app.js          应用主逻辑
│  │  ├─ vault.js        文件夹树（handle / files / native 三种后端）
│  │  ├─ tauri-native.js Tauri 桥接层：把 window.native 映射到 invoke / 事件
│  │  ├─ native.js       桌面增强层（菜单命令、原生对话框）
│  │  ├─ render.js       渲染管线
│  │  ├─ inline.js       CSS 内联引擎（公众号导出）
│  │  └─ themes.js       26 套主题（浅色 / 纸质·衬线 / 深色分组）
│  └─ lib/               marked / highlight.js / MathJax / mermaid / cm6
├─ tools/                CM6 打包工程（esbuild）
├─ .github/workflows/    Windows 构建与发布（GitHub Actions）
└─ package.json          Tauri CLI 开发依赖与脚本
```

## 六、常见问题

**Q：安全吗？会不会有网络请求？**
A：完全离线。Rust 主进程没有引入任何网络模块；渲染端只能通过 `tauri-native.js` 暴露的 `window.native` 调用本应用自定义命令（文件读写、对话框、剪贴板、托盘/菜单事件），没有开启任意文件系统 / shell 插件权限；点击正文里的外链会交给系统默认浏览器打开，不会在 webview 内跳转。

**Q：能装到没有管理员权限的电脑吗？**
A：可以。Tauri 的 NSIS 默认按当前用户安装（`%LOCALAPPDATA%`），不需要 UAC 提权。

**Q：电脑上没有 WebView2 怎么办？**
A：Windows 11 全系自带；Windows 10 1803+ 一般随 Edge 更新已装好。缺失时（LTSC / 精简版 / 老 Win10 / Server）：① 用安装版，NSIS 会自动联网安装引导程序；② 用 `-portable-webview2.zip` 便携包，解压即用、自带运行时；③ 手动装一次 Microsoft 官方 WebView2 Runtime。界面基于 HTML/JS，必须有 Chromium 内核渲染，这是 Tauri 复用系统组件换来的小体积代价。Windows 7/8 不在支持范围（WebView2 已停止支持）。

**Q：改代码后怎么重新打 CM6 包？**
A：`npm run build:cm6`（需要先在 `tools/` 下 `npm install`）。

**Q：文件关联失效了？**
A：Windows 有时会被其他编辑器抢回关联。重新运行安装包，或右键 md → 打开方式 → 始终使用。

**Q：为什么编辑菜单里的复制/粘贴快捷键没写出来？**
A：为避免与 WebView 原生快捷键冲突，`Ctrl+C/V/X/Z/A` 不在菜单里注册全局加速键；功能区仍可用（菜单点击同样生效）。

## 七、交互修复与性能优化

- **便携版**（2.0.1 新增）：发布单文件便携 `exe`（约 4 MB）与「便携 + WebView2 固定运行时」zip（约 440 MB）。便携版启动时检测 exe 同级 `WebView2Runtime\msedgewebview2.exe`，存在则设置 `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER` 使用自带运行时，否则用系统 WebView2；不需要改动安装版行为。
- **左侧文件夹记忆**（2.0 新增）：打开 / 切换文件夹后把路径写进配置（`lastFolder`）；启动时若开启「启动时自动打开上次的文件夹」，在首屏渲染之后异步 `list_tree` 恢复目录树。恢复过程带 `restored` 标记，不触发「自动打开第一篇文档」，所以不会覆盖上次文档或双击打开的文件；目录失效时静默跳过并保留记忆。
- **Tauri 化**（2.0）：主进程、菜单、托盘、单实例、文件关联由 Rust 实现；壳层体积从 Electron 的约 100 MB 级降到几 MB 级，安装包由 WebView2 系统运行时承载。
- **侧栏「选择文件夹」**：📁 按钮、顶栏「文件夹」、菜单「文件 → 打开文件夹」统一走原生目录对话框。
- **编辑栏长行自动折行**：CodeMirror 6 开启 `lineWrapping`，内容随窗口宽度自适应。
- **主题扩充到 26 套**：借鉴 doocs/md、Typora、GitHub、掘金、Solarized、Nord、Dracula 等开源项目的配色，按「浅色 / 纸质·衬线 / 深色」分组筛选；代码高亮配色同步增加到 7 套。
- **精准滚动同步**：渲染时给每个顶层块标注源码行号（`data-md-line`），按相邻锚点局部插值换算两侧位置，公式、图片、代码块造成的高度差不再累积成整页偏移。
- **滚动同步加固**：行号严格按 `token.raw` 累计；预览顶部留白线性淡出；滚动主控权改为事件驱动（`wheel / touch / pointerdown / keydown`）；预览关闭 `overflow-anchor`；异步高度变化由 `ResizeObserver` 重建锚点并闭环迭代对齐。
- **冷启动优化**：MathJax（约 2 MB）与 mermaid（约 2.5 MB）按需加载，只有文档含公式 / 图表时才在界面空闲后载入；主进程在窗口创建后立即显示，不等待整页脚本执行；桌面桥接层在 DOMContentLoaded 即注册。
- **后台驻留 / 再次打开秒开**：关闭事件改为隐藏窗口并保留渲染状态；托盘提供显示、开关、退出，单实例转发唤起现有窗口并优先亮窗再加载文件。

> 导出前会自动等待公式与图表引擎就绪，导出内容不受懒加载影响。

## 八、协议

MIT。依赖：CodeMirror 6（MIT）、marked（MIT）、highlight.js（BSD）、MathJax（Apache-2.0）、mermaid（MIT）、Tauri 2（MIT / Apache-2.0）。
