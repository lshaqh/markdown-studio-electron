# v2.0.1 · 2026-12-28

## 新增：便携版（免安装）

在不装任何东西的情况下直接运行，新增两种便携产物：

| 文件 | 大小 | 适用场景 |
| --- | --- | --- |
| `Markdown-Studio_2.0.1_x64-portable.exe` | 约 4 MB | 单文件绿色版，拷走即用；使用系统自带的 WebView2 运行时（Windows 11 与正常更新的 Windows 10 都有） |
| `Markdown-Studio_2.0.1_x64-portable-webview2.zip` | 约 440 MB | 适合没有 WebView2 的电脑（精简版系统、离线机、老版本 Win10）：解压后目录内自带 `WebView2Runtime`，双击 `Markdown Studio.exe` 即可，完全不依赖系统组件 |

便携版（`Markdown-Studio_2.0.1_x64-portable.exe`）：

- 单文件、免安装，不写注册表、不建开始菜单/桌面快捷方式
- **检测机制**：exe 同级目录若存在 `WebView2Runtime\msedgewebview2.exe`，程序启动时自动改用这份自带运行时；不存在则走系统 WebView2，行为与前一版一致。因此可以把上面两个文件放在同一个文件夹里用：平时只需 4 MB 的 exe，缺运行时再补 zip 里的内容
- 便携版不支持自动文件关联（安装版才有）；需要关联时用「打开方式 → 始终使用此应用」，或命令行 `Markdown Studio.exe D:\docs\a.md` 直接打开
- 配置仍存在 `%APPDATA%\com.mdstudio.editor`（偏好 / 最近文件 / 窗口状态）与 `%LOCALAPPDATA%`（WebView 的主题、草稿），与安装版共享同一份数据，换机器不会跟随

## 为什么需要 WebView2 / 没有会怎样

- 界面由 HTML/CSS/JS 写成（CodeMirror 6 编辑器、MathJax 公式、mermaid 图表、26 套主题、公众号导出），必须有浏览器内核来渲染。Electron 自带 Chromium，所以安装包约 100 MB；Tauri 改用系统自带的 WebView2（Chromium 内核），安装包才降到约 2.8 MB、便携 exe 约 4 MB
- Windows 11 全系内置 WebView2；Windows 10 1803 及以上通常随 Edge 更新已装好。可能缺失的情况：Windows 10 LTSC / 精简版 / 禁止更新的老系统、Windows Server、Windows 7/8（WebView2 本身已不支持 Win7/8）
- 安装版（NSIS）在 WebView2 缺失时会自动联网下载安装引导程序；便携 exe 不会自动装，缺失时请改用带运行时的 zip，或自行安装一次 Microsoft 官方的 WebView2 Runtime（Evergreen，约 150 MB 离线包）
- 内置的 WebView2 固定运行时（Fixed Version 159.0.4402.78 x64）不会自动更新，随应用发版更新；官方下载页：https://developer.microsoft.com/microsoft-edge/webview2/

## 与 v2.0.0 相同

本版其余功能与 v2.0.0 完全一致：Tauri 2 + Rust 壳层、左侧文件夹记忆与启动自动恢复开关、双击 `.md` 文件关联与第二实例转发、托盘驻留、原生菜单与快捷键、未保存提醒、最近文件、窗口状态记忆、公众号 HTML 导出。详见 v2.0.0 发布说明。

## 下载

| 文件 | 说明 |
| --- | --- |
| `Markdown Studio_2.0.1_x64-setup.exe` | NSIS 安装版（推荐日常使用）：自动注册 `.md / .markdown / .mdown / .mkd` 文件关联，按当前用户安装、无需管理员权限 |
| `Markdown-Studio_2.0.1_x64-portable.exe` | 单文件便携版，约 4 MB，依赖系统 WebView2 |
| `Markdown-Studio_2.0.1_x64-portable-webview2.zip` | 便携版 + 内置 WebView2 固定运行时（159.0.4402.78 x64），解压即用 |
