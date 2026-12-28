/* ===========================================================
 *  Markdown Studio · Tauri 2 桥接层（替代 Electron 的 preload.js）
 *  把 window.native 的同名 API 映射到 Rust 命令 / Tauri 事件，
 *  让 native.js / vault.js / app.js 保持原样即可工作。
 * =========================================================== */
(function () {
  const T = window.__TAURI__;
  if (!T || !T.core || typeof T.core.invoke !== 'function') return;

  const invoke = T.core.invoke;
  const listen = T.event.listen;
  const call = (cmd, args) => invoke(cmd, args || {});

  window.native = {
    isTauri: true,
    isElectron: false,
    platform: 'win32',

    // 文件
    openFileDialog: () => call('open_file_dialog'),
    saveAsDialog: (defaultName, content) => call('save_as_dialog', {
      defaultName: defaultName || '',
      content: content == null ? '' : String(content)
    }),
    openFolderDialog: () => call('open_folder_dialog'),
    readFile: (p) => call('read_file', { path: p }),
    writeFile: (p, content) => call('write_file', {
      path: p,
      content: content == null ? '' : String(content)
    }),
    listTree: (dir) => call('list_tree', { dir }),

    // 应用
    getInfo: () => call('get_info'),
    takePendingFile: () => call('take_pending_file'),
    setTitle: (t) => call('set_title', { title: t || '' }),
    setDirty: (d) => call('set_dirty', { dirty: !!d }),
    getRecent: () => call('get_recent'),
    addRecent: (p) => call('add_recent', { path: p }),
    showInFolder: (p) => call('show_in_folder', { path: p }),
    openExternal: (url) => call('open_external', { url: String(url || '') }),
    close: () => call('app_close'),
    toggleDevTools: () => call('toggle_devtools'),

    // 后台驻留偏好（托盘菜单与设置面板共用同一份状态）
    getAppPrefs: () => call('get_app_prefs'),
    setAppPrefs: (patch) => call('set_app_prefs', { patch: patch || {} }),

    // 事件
    onOpenFile: (cb) => {
      listen('open-file', (e) => cb(e.payload));
    },
    onMenuCommand: (cb) => {
      listen('menu-command', (e) => {
        const p = Array.isArray(e.payload) ? e.payload : [];
        cb(p[0], p[1]);
      });
    },
    onPrefsChanged: (cb) => {
      listen('prefs-changed', (e) => cb(e.payload));
    }
  };

  /* ---------------- 外部链接：只用系统浏览器打开，禁止 webview 内跳转 ---------------- */
  document.addEventListener('click', (e) => {
    const a = e.target && e.target.closest ? e.target.closest('a[href]') : null;
    if (!a) return;
    const href = a.getAttribute('href') || '';
    if (/^https?:/i.test(href)) {
      e.preventDefault();
      invoke('open_external', { url: href });
    } else if (/^(javascript|file|data):/i.test(href)) {
      e.preventDefault();
    }
  }, true);

  /* ---------------- 编辑菜单命令 ----------------
   * Electron 版用原生 role 接管撤销/剪切/复制/粘贴/全选；
   * 这里改为在 CodeMirror 选区上执行，剪贴板读写走 Rust 侧（避免 WebView 权限问题）。
   * 菜单项不挂快捷键：Ctrl+C/V/X/Z/A 仍由 WebView / CodeMirror 原生处理。 */
  window.native.__edit = function (action) {
    // 注意：editor.js 里 EditorAdapter 是顶层 const，不会挂到 window 上
    const E = (typeof EditorAdapter !== 'undefined') ? EditorAdapter : window.EditorAdapter;
    if (!E || !E.view) return;
    const v = E.view;
    if (action === 'undo') return E.undo();
    if (action === 'redo') return E.redo();
    if (action === 'select-all') {
      v.dispatch({ selection: { anchor: 0, head: v.state.doc.length } });
      v.focus();
      return;
    }
    const sel = v.state.selection.main;
    const from = sel.from, to = sel.to;
    const selected = v.state.sliceDoc(from, to);
    if (action === 'copy') {
      if (selected) invoke('write_clipboard', { text: selected });
      return;
    }
    if (action === 'cut') {
      if (!selected) return;
      invoke('write_clipboard', { text: selected }).then(() => {
        E.replaceRange(from, to, '');
        E.focus();
      });
      return;
    }
    if (action === 'paste') {
      invoke('read_clipboard').then((text) => {
        if (!text) return;
        const s = E.view.state.selection.main;
        E.replaceRange(s.from, s.to, text);
        E.focus();
      });
    }
  };

  /* ---------------- 未保存关闭确认（替代 Electron 主进程 messageBox） ---------------- */
  function initClosePrompt() {
    const mask = document.getElementById('closeMask');
    if (!mask) return;
    const txt = document.getElementById('closePromptText');
    let busy = false;

    const hide = () => mask.classList.remove('show');
    const send = (action) => {
      if (busy) return;
      busy = true;
      hide();
      invoke('close_prompt_finish', { action }).catch(() => {}).finally(() => { busy = false; });
    };

    const btnCancel = document.getElementById('btnCloseCancel');
    const btnDiscard = document.getElementById('btnCloseDiscard');
    const btnSave = document.getElementById('btnCloseSave');
    if (btnCancel) btnCancel.addEventListener('click', () => send('cancel'));
    if (btnDiscard) btnDiscard.addEventListener('click', () => send('discard'));
    if (btnSave) btnSave.addEventListener('click', async () => {
      if (busy) return;
      busy = true;
      hide();
      try {
        await window.App.saveDocument();
        window.App.setDirtyFlag(false);
      } catch (e) { /* 保存失败也按确认处理，与原 Electron 流程一致 */ }
      invoke('close_prompt_finish', { action: 'save' }).catch(() => {}).finally(() => { busy = false; });
    });

    // 点遮罩等同「取消」：普通弹层是直接隐藏，但这里必须告知 Rust，否则它会一直等确认
    mask.addEventListener('click', (e) => {
      if (e.target !== mask) return;
      e.stopImmediatePropagation();
      send('cancel');
    }, true);

    // Esc 也走「取消」（阻止 app.js 里通用的 Esc 关弹层逻辑直接隐藏）
    document.addEventListener('keydown', (e) => {
      if (e.key === 'Escape' && mask.classList.contains('show')) {
        e.stopImmediatePropagation();
        e.preventDefault();
        send('cancel');
      }
    }, true);

    listen('close-ask', (e) => {
      const quitting = !!(e.payload && e.payload.quit);
      if (txt) {
        txt.textContent = quitting
          ? '当前文档有未保存的修改，要保存吗？保存后将退出程序。'
          : '当前文档有未保存的修改，要保存吗？完成后窗口会最小化到托盘，程序继续在后台运行。';
      }
      busy = false;
      mask.classList.add('show');
    });
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', initClosePrompt, { once: true });
  } else {
    initClosePrompt();
  }
})();
