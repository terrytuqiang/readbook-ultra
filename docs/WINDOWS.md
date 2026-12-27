# ReadBook Ultra Windows 平台说明（Windows 10 / 11）

> 本文介绍 ReadBook Ultra 在 Windows 10/11 上的架构复用与平台适配点、数据存放位置、构建与测试方法、快捷键、实测验证数据以及 DRM 边界政策。
> 第 6 节汇总了本机（Windows 11 + RTX 2060 + WebView2 159）的真实测试与安装验证结果。

---

## 1. 总体架构与组件复用

Windows 版与 macOS 版共用同一套 Rust 核心、SQLite 数据层、书籍解析管线以及纯原生 HTML/CSS/JavaScript 前端（`ui/`），通过 **Tauri 2.10.3（wry 0.54.x）** 在 Windows 上承载于系统 **WebView2 Runtime**（Chromium 内核），在 macOS 上承载于 WKWebView。

共用部分包括：

- **Rust 后端核心**（`src-tauri/src/`）：书籍元数据与目录解析、SQLite 书库/批注/进度/页数缓存（`db.rs`、`rusqlite` bundled SQLite）、会话 LRU 与 mmap 映射（`session.rs`）、EPUB/MOBI/AZW3/TXT/FB2 等格式的纯 Rust 解析（`formats.rs` + `vendor/fumi` 下的 `fumi-*` crate）、MOBI/AZW3 转内部 EPUB 后的 mmap 直读与二次秒开逻辑。
- **前端阅读器与书库**（`ui/`）：书库视图（`v2-library.js`）、排版与多动画翻页内核（`v2-pager-core.js`、`v2-stage.js`）、PDF 原版面视图（`v2-pdf.js`）、书签/高亮/笔记零位移覆盖层（`v2-marks.js`）、工具栏与快捷键外壳（`v2-controls.js`、`v2-reader-shell.js`、`v2-reader.js`）。排版与翻页逻辑不区分底层是 WKWebView 还是 WebView2，只通过 `ui/js/v2-api.js` 的 `RBApi.isWindows` 与 CSS 的 `html.platform-windows` 作用域做平台差异适配。
- **接口契约**：前后端 Tauri command 名称、参数与返回结构保持一致；`app_start_info` 额外返回 `platform`（值为 `std::env::consts::OS`，Windows 上为 `"windows"`，macOS 上为 `"macos"`）。

### 1.1 macOS 与 Windows 组件对照表

| 子系统 | macOS 实现 | Windows 实现 |
|---|---|---|
| 窗口与 WebView | WKWebView，保留 `titleBarStyle: Overlay` 与原生红绿灯按钮，顶栏右侧同时提供内嵌窗口控制按钮（v1.0.2 起） | WebView2 Runtime，v1.0.2 起主窗口设为无边框（`decorations: false`）采用一体化顶栏：内嵌最小化/最大化（还原）/关闭按钮（顶栏拖拽移动、双击最大化、四边/四角拖拽缩放均已支持） |
| 应用 UI 字体 | `-apple-system` / `SF Pro Text` / `PingFang SC` | `Segoe UI` / `Microsoft YaHei UI` / `Microsoft YaHei`（`html.platform-windows` 下覆盖 `--font-ui`） |
| 正文排版字体 | Palatino / Songti SC / Kaiti SC / PingFang SC / Yuanti SC / Menlo | Palatino Linotype+Georgia+SimSun / SimSun / KaiTi / Microsoft YaHei / Microsoft YaHei+YouYuan / Cascadia Mono+Consolas（`ui/js/v2-pager-core.js` 仅在 Windows UA 下切换，`sys:` 系统字体回退链为 `"目标字体","Microsoft YaHei","SimSun",sans-serif`） |
| PDF 引擎 | 系统 **PDFKit**（`pdf_engine_macos.rs`，`objc2-pdf-kit`） | **PDFium**（`pdf_engine_pdfium.rs`，`pdfium-render` 0.9.8 绑定 `pdfium.dll`），由跨平台门面 `pdf_engine.rs` 在编译期选择 |
| PDF 位图传输协议 `rbpdf` | `render_page_image` 在 macOS 恒返回 PNG（`image/png`） | 默认返回 **24 位无压缩 BMP**（`image/bmp`），URL 加 `fmt=png` 时返回 `image/png`；PNG 与 BMP 均可被 `<img>` 原生解码。BMP 省去每页 PNG deflate/inflate 的 CPU 编解码开销，以稍大的内存传输换取更轻量的翻页编码路径 |
| PDF 并发与缓存 | 单专用工作线程串行处理 PDF 任务 + 48 页 LRU 缓存 + 邻页预取队列 | 复用相同设计（`CACHE_CAPACITY = 48`、独立 worker 线程与预取队列）；PDFium 通过 `use_platform_default_font_provider()` 使用 Windows 平台字体提供程序渲染页面文字；搜索结果仍返回页面命中 `rects` 供前端画高亮框 |
| 系统字体列表 `list_system_fonts` | CoreText `CTFontManagerCopyAvailableFontFamilyNames` | GDI **`EnumFontFamiliesExW`** 枚举已安装字体族，返回中文与英文族名（如 `宋体`、`微软雅黑`/`Microsoft YaHei`、`楷体`/`KaiTi`、`黑体`/`SimHei`、`仿宋` 及西文字体），中文字体优先排列，结果进程内缓存 |
| 旧版 `.doc` 转换 | macOS 自带 `/usr/bin/textutil -convert rtf -stdout` 先转成 RTF | 外部转换器链：**Word COM（`Word.Application` 导出 RTF）→ LibreOffice（无头模式转 RTF）→ Calibre** 逐级回退 |
| RTF 解析（共用后半段） | `fumi_office::rtf_to_epub`（UTF-8 / GB18030 代码页解码） | **完全复用同一条 `fumi_office::rtf_to_epub` 管线**：外部工具只负责把 `.doc` 转成 RTF 字节流，后续 RTF→EPUB→缓存落盘→mmap 阅读与 macOS 一致；`.docx` / `.odt` / `.rtf` 本身也直接走纯 Rust `fumi-office` |
| 在文件管理器中显示 `reveal_in_finder` | `open -R <path>`（Finder 中定位） | **`explorer.exe /select,` 选中目标文件**（资源管理器中定位；前端 Windows 文案显示为「在资源管理器中显示」） |
| 系统默认应用打开 `open_with_external` | `open <path>` | 通过系统 Shell 默认关联程序打开原文件 |
| 用 Kindle 打开 `open_in_kindle` | `open -b com.amazon.Kindle <path>` | 查找本机 **`Kindle.exe`**（常见安装目录、卸载/APP Paths 注册表等位置）并以其打开书籍路径；找不到时给出明确错误提示 |
| 双击关联文件 / 外部打开事件 | `RunEvent::Opened`（`tauri::RunEvent::Opened` URL 回调） | Windows 双击关联文件会拉起新进程：**首次冷启动**读取命令行参数（`std::env::args` 过滤受支持扩展名且存在的文件），进入 `pending_open_paths` 供 `app_start_info.openPaths` 读取；**已运行时再次双击**由 `tauri-plugin-single-instance` 拦截第二个实例，把命令行路径转发给已有实例（写入 `pending_open_paths` 并 emit `open-paths` 事件），同时唤醒并聚焦主窗口 |
| E2E 窗口截图 `e2e_snapshot` | WKWebView `takeSnapshotWithConfiguration` | WebView2 **`CapturePreview`** 捕获为 PNG 写入 `<RB_E2E_DIR>/shots/<name>.png` |

### 1.2 自定义协议在 Windows 上的 URL 形式

wry / WebView2 在 Windows 上通过本地回环 HTTP 域名映射提供自定义协议，与 macOS 的原生自定义 scheme 不同：

| 用途 | macOS | Windows |
|---|---|---|
| 书籍图片 / 封面 `rbres` | `rbres://localhost/<path>` | `http://rbres.localhost/<path>` |
| PDF 页面位图 `rbpdf` | `rbpdf://localhost/<session>/<page>?w=<width>` | `http://rbpdf.localhost/<session>/<page>?w=<width>` |

注意路径部分完全不变（协议 host 从 `localhost` 变为 `<scheme>.localhost`），后端 `protocol.rs` 仍按 `path()` 解析 `cover/<id>`、`res/<sid>/<asset>`、`<sid>/<page>`。协议响应头带有 `Access-Control-Allow-Origin: *` 与 `Cross-Origin-Resource-Policy: cross-origin`，允许 WebView2 页面跨源加载图片。

前端为此做了三层保障（`ui/js/v2-api.js`、`v2-pdf.js`、`v2-reader-shell.js`、`v2-library.js`、`v2-reader.js`）：

1. **后端重写**：Windows 上后端返回的书籍资源 URL 与 `coverUrl` 已改写为 `http://rbres.localhost/...`。
2. **协议基地址生成**：新拼装的 PDF 页面与缩略图 URL 统一使用 `RBApi.protocolBase('rbpdf')`（Windows 返回 `http://rbpdf.localhost`，macOS 返回 `rbpdf://localhost`），不写死 scheme。
3. **旧数据兜底**：`RBApi.fixProtocolUrl(u)` 在 Windows 上把残留的 `rbres://localhost/`、`rbpdf://localhost/` 前缀替换为对应的 `http://<scheme>.localhost/`（幂等，非 Windows 平台原样返回），用于书库卡片、继续阅读卡片、元数据弹窗封面和阅读器侧栏封面的旧数据库记录兜底。

`src-tauri/tauri.conf.json` 中的 CSP 已同时放行 `rbres:`、`rbpdf:` 与 `http://rbres.localhost`、`http://rbpdf.localhost`（覆盖 `img-src`、`font-src`、`connect-src`），Windows 专用窗口与打包配置位于自动合并的 `src-tauri/tauri.windows.conf.json`。

### 1.3 `pdfium.dll` 的打包与运行时定位

- 仓库内置 `src-tauri/resources/pdfium.dll`，同时附带 `pdfium-LICENSE.txt` 以及 `pdfium-licenses/` 下各第三方组件（FreeType、libjpeg-turbo、openjpeg、harfbuzz、icu 等）的许可证文件。
- **开发/测试/E2E**：`src-tauri/build.rs` 在 Windows 构建时自动把 `pdfium.dll` 复制到 `target/<profile>/pdfium.dll`（即可执行文件旁），因此 `cargo test`、`npx tauri dev` 和 `scripts/run_e2e.ps1` 直接运行 `target/release/readbook-ultra.exe` 时无需手工设置环境变量。
- **NSIS 安装包**：`tauri.windows.conf.json` 的 `bundle.resources` 把 `pdfium.dll`、许可证文件与 `pdfium-licenses/` 一并打包到安装目录（exe 同级）。
- **运行时查找顺序**（`pdf_engine_pdfium.rs`）：环境变量 **`RB_PDFIUM_PATH`**（若指向存在的文件则优先）→ 可执行文件所在目录的 `pdfium.dll` 与 `resources/pdfium.dll` → `src-tauri/resources/pdfium.dll` 与 `src-tauri/` 下候选路径。全部找不到时 PDF 功能返回明确错误，不影响其他格式阅读。

### 1.4 `tauri.windows.conf.json` 打包行为

Tauri 在 Windows 上执行 `tauri build` 时会自动把 `src-tauri/tauri.windows.conf.json` 深度合并到 `tauri.conf.json` 之上：

- `bundle.targets` 为 `["nsis"]`：Windows 构建直接产出 NSIS 安装程序，输出目录为 `src-tauri/target/release/bundle/nsis/`。
- `bundle.windows.nsis.installMode` 为 `currentUser`：默认按当前用户安装（免管理员提权）。
- `bundle.windows.webviewInstallMode` 为 `{ "type": "downloadBootstrapper", "silent": true }`：安装包内嵌 WebView2 引导下载器，若目标机器缺少 WebView2 Runtime 会静默联网下载安装。

### 1.5 前端平台初始化与键盘事件

- `ui/js/v2-api.js`（首个 `defer` 脚本）通过 `navigator.userAgent` 是否包含 `Windows` **同步**判定 `RBApi.isWindows`，在首帧渲染前给 `<html>` 与 `<body>` 加上 `platform-windows` / `platform-macos` class 与 `data-platform` 属性，避免首屏闪动 macOS 布局。随后 `v2-library.js` 的既有 `app_start_info` 调用会把返回结果回传给 `RBApi.confirmPlatform` 复核（不重复调用 `app_start_info`，避免消费一次性的 `openPaths`）。
- Windows 平台初始化会同步调整界面文案与提示：右键菜单与「更多」菜单显示「在资源管理器中显示」，快捷键帮助弹窗展示 Ctrl 系列快捷键，带 `⌘` 的按钮 tooltip 改为 `Ctrl` / `Shift` / `Alt` 等价说明，字体预设下拉框标签改为「优雅衬线（中文宋体）」「宋体（SimSun）」「微软雅黑无衬线」（**option 的 `value` 完全不变**，设置文件跨平台通用）。
- **iframe 内键盘事件**：`#rd-frame`（`srcdoc`）内部触发的键盘事件只在其自身 `Document` 中传播，不会冒泡到顶层 `window`。因此前端在每个 iframe `Document` 实例上单独绑定一次 `handleKeydown`（通过 `doc._rbKeyPagingBound` 标记防重复绑定，`srcdoc` 重载产生新 Document 后自动重新绑定），使方向键、Space、PageUp/PageDown、`Ctrl+D` 书签、`Ctrl+F` 搜索、`Alt+H` 高亮、`Ctrl+M` 切换分页/滚动等快捷键在焦点位于正文内部时同样生效，并对已处理的 Ctrl 快捷键调用 `preventDefault()` 阻止 WebView2 默认浏览器加速键。Windows 下排除了 `Ctrl+Alt`（AltGr）组合以免干扰特殊键盘布局输入。
- `flowMode` 的规范取值为 `'page'` 与 `'scroll'`（与 `#set-flow-mode` 下拉框值、`RBApp.updateSettings` 及翻页内核一致）。

### 1.6 窗口控制、弹层关闭与字体即时预览（v1.0.2，双平台共用）

- **内嵌窗口控制按钮**：书库顶栏（`#lib-win-controls`）与阅读器顶栏（`#rd-win-controls`）右侧各有一组最小化、最大化/还原（图标随状态自动切换）、关闭按钮。前端 `RBApi.windowAction` 调用后端跨平台 Tauri 命令 `window_action`（`minimize` / `unminimize` / `maximize` / `unmaximize` / `toggle_maximize` / `close` / `query`），并在点击与窗口 `resize` 时同步按钮图标。按钮不带有 `data-tauri-drag-region` 属性，点击与双击不会误触发拖拽；顶栏其余拖拽区仍由 Tauri `drag.js` 处理拖动与双击最大化。
- **Windows 无边框窗口**：`tauri.windows.conf.json` 在 `app.windows` 中设置 `decorations` 为 `false`（数组整体替换，因此保留完整尺寸/最小尺寸等字段）。无边框窗口由 tao 的 `WM_NCHITTEST` 处理四边与四角缩放，实测左边缘返回 `HTLEFT`、左上角返回 `HTTOPLEFT`。macOS 不设置无边框，保留原生红绿灯。
- **弹层关闭（排版/字体、主题、跳转）**：头部均带可见 × 按钮（`[data-popover-close]`）。外部点击关闭函数 `bindOutsideDoc(doc)` 同时绑定在顶层 `document` 与阅读器 iframe `contentDocument` 上（`_rbPopoverOutsideBound` 去重，`RBReaderControls.bindDoc` 接入 `v2-reader.js` 的 `bindIframeKeyboardDoc` 保证 `srcdoc` 重载后自动重绑）——原因是 iframe 内点击事件不会冒泡到父文档，旧代码只监听顶层 `document` 导致点正文无法关闭弹层。点 × 或点外部都会走 `closePopovers()` 同步清除触发按钮高亮；`Esc` 关闭逻辑继续有效。
- **字体所见即所得**：旧版 `applySettings` 只给外层容器 `.rb-flow` 更新字体，没覆盖初次挂载时 `buildReaderCss` 写进 `#rb-reader-style` 的 `.rb-flow p/div/span...` 硬编码字体规则，导致正文 `<p>` 实际字形没变。v1.0.2 在 `#rb-live-type` 末尾统一追加覆盖 `.rb-flow` 与 `.rb-scroll-inner` 及其全部文本子元素的 `font-family !important` 规则（覆盖预设、`sys:` 系统字体与 `book` 全部模式）。由于 `makeSig` 含 `fontFamily`，`onSettingsChanged` 会自动调用 `relayoutPage` 用新字体重量页数并按字符偏移锚定位置，无需刷新按钮。下拉框每个 `<option>` 也设置自身字体用于列表内预览。

---

## 2. 数据与缓存目录

未设置 `RB_DATA_DIR` 时，Windows 上的数据与缓存位置如下（见 `src-tauri/src/lib.rs` 的 `app_dirs()`）：

| 内容 | 路径 |
|---|---|
| SQLite 数据库（书库、书签、高亮笔记、进度、设置、页数缓存） | `%APPDATA%\com.readbookultra.reader\readbook-ultra.db`（展开后通常为 `C:\Users\<用户名>\AppData\Roaming\com.readbookultra.reader\readbook-ultra.db`） |
| 缓存根目录 | `%LOCALAPPDATA%\com.readbookultra.reader\Cache\`（展开后通常为 `C:\Users\<用户名>\AppData\Local\com.readbookultra.reader\Cache\`） |
| 封面缩略图缓存 | `%LOCALAPPDATA%\com.readbookultra.reader\Cache\covers\` |
| 转换生成的内部 EPUB 缓存（MOBI/AZW3/KFX/DOCX/ODT/RTF/DOC/TXT 等） | `%LOCALAPPDATA%\com.readbookultra.reader\Cache\converted\` |
| Calibre 转换工作目录 | `%LOCALAPPDATA%\com.readbookultra.reader\Cache\calibre\` |
| 前端日志（`frontend_log` command 写入；超过 5 MB 自动截断重建） | `%LOCALAPPDATA%\com.readbookultra.reader\Cache\frontend.log` |

### 2.1 安装目录、快捷方式与卸载（NSIS）

默认 `installMode` 为 `currentUser`，NSIS 安装包默认安装到 **`%LOCALAPPDATA%\ReadBook Ultra\`**（实测本机为 `C:\Users\<用户名>\AppData\Local\ReadBook Ultra\`）：

- 安装目录包含 `readbook-ultra.exe`、`pdfium.dll`（与 exe 同级）、`pdfium-LICENSE.txt`、`pdfium-licenses\` 和卸载器 `uninstall.exe`。
- 开始菜单快捷方式：`%APPDATA%\Microsoft\Windows\Start Menu\Programs\ReadBook Ultra.lnk`，目标指向上述 `readbook-ultra.exe`。
- 卸载注册项：`HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\ReadBook Ultra`；卸载器 `uninstall.exe` 支持 `/S` 静默卸载。
- 文件关联：NSIS 按 `tauri.conf.json` 的 `fileAssociations` 在 `HKCU\Software\Classes` 注册各格式的 ProgID 及 `shell\open\command`（值为 `"<安装目录>\readbook-ultra.exe" "%1"`）。Windows 的 `UserChoice` 受系统保护哈希保护，首次双击若弹出「选择打开方式」，选 ReadBook Ultra 并勾选始终即可；也可右键「打开方式」直接用它打开。

补充说明：

- 引用原文件阅读：导入书库只记录原文件路径并提取元数据/封面，**不会复制或移动你的原始书籍文件**；从书库移除也只删除数据库记录与缩略图。
- 若设置了环境变量 `RB_DATA_DIR`（例如 E2E 测试脚本使用隔离临时目录），则数据库位于 `<RB_DATA_DIR>\data\readbook-ultra.db`，缓存与 `frontend.log` 位于 `<RB_DATA_DIR>\cache\`（封面在其 `covers\` 子目录）。

---

## 3. 环境要求与构建、测试命令

### 3.1 前置依赖

1. **Windows 10 / 11**（x64）。
2. **WebView2 Runtime（Evergreen）**：Windows 11 系统自带；绝大多数已更新的 Windows 10 也已预装。若未安装，可从微软官网下载「Microsoft Edge WebView2 Runtime」常青版安装程序；使用本文打包出的 NSIS 安装包时，安装器也会按 `webviewInstallMode` 配置自动静默引导安装缺失的 WebView2。
3. **Rust MSVC 工具链**（`rustup`，默认 `x86_64-pc-windows-msvc`）以及 **Visual Studio 2022 Build Tools 的「使用 C++ 的桌面开发」工作负载**（提供 MSVC 链接器 `link.exe` 与 Windows SDK）。安装 `rustup` 后默认 cargo 位于 `%USERPROFILE%\.cargo\bin\cargo.exe`。
4. **Node.js 与 npm**（用于 Tauri CLI；仓库 `package.json` 已锁定 `@tauri-apps/cli` 2.10.x）。
5. **Python 3**（仅运行测试样书生成脚本 `scripts/make_demo_samples.py` 需要，纯标准库；应用日常运行不需要 Python）。
6. **NSIS**：打包 NSIS 安装包时由 Tauri bundler 自动准备/下载 NSIS 工具链；`pdfium.dll` 已随仓库提供，无需另行下载。

> 网络提示：仓库 `.cargo/config.toml` 配置了 USTC crates.io 稀疏镜像以规避部分网络环境下直连 crates.io 超时；在海外或直连良好的网络下如需使用官方源，可临时移除或注释该镜像配置（不要修改用户全局 cargo 配置即可）。

### 3.2 安装依赖与运行

在 PowerShell（Windows PowerShell 5.1 或 PowerShell 7 均可）中进入仓库根目录执行：

```powershell
# 安装 Tauri CLI 依赖
npm install

# 开发模式运行（加载 ui/ 静态资源）
npx tauri dev

# 运行 Rust 单元测试（release 优化级别）
cargo test --release --manifest-path src-tauri/Cargo.toml

# 如需显示测试输出明细：
cargo test --release --manifest-path src-tauri/Cargo.toml -- --nocapture

# 若 cargo 不在当前 PATH 中，可直接使用完整路径：
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test --release --manifest-path src-tauri/Cargo.toml

# 前端 JS 语法快速自检（不启动 GUI）：
Get-ChildItem ui\js\*.js, tests\e2e_suite.js | ForEach-Object { node --check $_.FullName }

# 生成 Windows 发布构建（自动合并 tauri.windows.conf.json，产出 NSIS 安装包）
npx tauri build
```

构建产物位置：

- 主程序可执行文件：`src-tauri\target\release\readbook-ultra.exe`（同目录下有 `build.rs` 自动复制的 `pdfium.dll`）。
- **NSIS 安装包**：`src-tauri\target\release\bundle\nsis\` 目录下的 `.exe` 安装程序（默认按当前用户安装，内嵌 PDFium 与许可证文件）。

### 3.3 Windows 端到端测试（`scripts/run_e2e.ps1`）

脚本兼容 **Windows PowerShell 5.1** 与 **PowerShell 7**，文件以 UTF-8 with BOM 保存以保证 PS 5.1 正确识别中文。

```powershell
# 默认方式：若 release exe 不存在则先 cargo build --release，然后运行全部 15 个 E2E 用例
powershell -ExecutionPolicy Bypass -File scripts\run_e2e.ps1

# PowerShell 7（pwsh）下也可直接执行：
.\scripts\run_e2e.ps1

# 常用参数组合：
.\scripts\run_e2e.ps1 -NoBuild                                  # 不自动构建，直接运行已存在的 exe
.\scripts\run_e2e.ps1 -ExePath 'D:\path\to\readbook-ultra.exe'  # 指定要测试的 exe
.\scripts\run_e2e.ps1 -BuildOnly                                # 只执行 cargo build --release 后退出，不启动 GUI
```

参数说明：


| 参数 | 类型 | 默认行为 |
| `ExePath` | `[string]` | 默认取 `%CARGO_TARGET_DIR%\release\readbook-ultra.exe`（若设置了 `CARGO_TARGET_DIR`），否则为 `src-tauri\target\release\readbook-ultra.exe` |
| `-NoBuild` | switch | 当指定/默认的 exe 不存在时不自动构建，直接报错退出（退出码 1） |
| `-BuildOnly` | switch | 只执行 `cargo build --release --manifest-path src-tauri/Cargo.toml` 并以构建结果退出，不生成样书、不启动应用 |

脚本执行流程与机制：

1. **生成演示样书**：`$SamplesDir = Join-Path $env:TEMP 'rb-ultra-samples'`，运行 `python scripts/make_demo_samples.py $SamplesDir`（若 `python` 不存在或返回非零退出码，自动回退 `py -3`；两者都失败则退出码 1）。生成 4 个无 DRM 测试文件：`样例小说_青云夜读.epub`（含目录、插图、搜索词「青云令」与脚注）、`样例文档_山河手册.docx`（含标题层级与表格）、`编码测试_GBK小说.txt`（GB18030 编码）、`ReadBook_Ultra_5pages.pdf`（5 页 PDF）。
2. **可选真实 Kindle 样本**：查找 `$env:RB_TEST_BOOKS_DIR`（未设置则为 `"$HOME\Documents\Books"`）目录下体积小于 **200 MB** 的 `.azw3` 与 `.mobi` 文件，**每类最多取 1 个**。通过 `[string[]]` 强转配合 `ConvertTo-Json -InputObject` 生成 `RB_E2E_EXTRA_PATHS` 的 JSON 数组字符串（0 个为 `'[]'`，1 个也是合法数组），避免 PowerShell 管道把单元素数组展开成裸字符串。
   - 提示：E2E 第 10 项「Kindle AZW3 与 MOBI 真解析」只有在传入的样本中同时包含 `.azw3` 与 `.mobi` 时才执行真机解析断言，否则返回 `{ skipped: '...' }` 并记为通过；其余用例（EPUB 3D 翻页、护眼主题与字号锚定、书签持久化、选区高亮与笔记落库、书内搜索与脚注弹窗、PDF 协议渲染/翻页/缩放/搜索高亮框、DOCX 表格与 GBK 文本、阅读进度重开恢复、系统字体列表与切换、滚轮翻页与防连翻节流等）都会使用生成样书严格执行，不会跳过。
3. **隔离目录与进程启动**：在 `$env:TEMP` 下创建带 GUID 后缀的 `rb-e2e-out-<guid>`（结果目录）和 `rb-e2e-data-<guid>`（应用数据目录），通过 `$env:` 设置 `RB_E2E=1`、`RB_E2E_DIR`、`RB_DATA_DIR`、`RB_E2E_SCRIPT`（`tests/e2e_suite.js` 绝对路径）、`RB_E2E_SAMPLES_DIR`、`RB_E2E_EXTRA_PATHS`，使用 `Start-Process -PassThru` 启动应用，stdout 与 stderr 分别重定向到结果目录下互不相同的 `stdout.log` 和 `stderr.log`，工作目录设为仓库根目录。
4. **超时与提前退出处理**：最多轮询 **480 秒**（每次 `Start-Sleep -Milliseconds 1000`）读取 `report.json`（UTF-8 解析），直到 JSON 可解析且 `done -eq $true`。若进程提前 `HasExited`，额外给予最多 5 秒收尾时间，仍未完成则中断等待并判失败。无论成功失败，`finally` 块都会强制停止仍在运行的测试进程并回收句柄。
5. **输出与退出码**：逐项打印 `PASS` / `FAIL`、`name`、耗时 `ms` 与失败错误摘要（跳过项显示跳过原因），打印 `SUMMARY: total=... passed=... failed=...`、报告路径、截图目录及所有 `$OutDir\shots\*.png` 的完整路径列表。若未完成或断言失败，还会附带打印 `frontend.log`（`$DataDir\cache\frontend.log`）以及 `stdout.log`、`stderr.log` 各自最后 **80 行**日志。
6. **退出码**：仅当 `report.json` 完整写出且 `done == true`、`summary.failed -eq 0` 且 `summary.passed -gt 0` 时返回退出码 **0**，其余一律返回 **1**。

产物目录速查（一次运行的 `$OutDir` / `$DataDir` 路径会在控制台开头打印）：

```text
%TEMP%\rb-e2e-out-<guid>\
  ├── report.json        # 结构化报告（cases / summary / metrics / snapshotResults）
  ├── progress.log       # 已完成用例的进度清单
  ├── stdout.log         # 进程标准输出日志
  ├── stderr.log         # 进程 stderr（含 eprintln 输出的 [UI][level] 日志）
  └── shots\*.png        # WebView2 CapturePreview 抓取的各测试阶段截图

%TEMP%\rb-e2e-data-<guid>\
  ├── data\readbook-ultra.db   # 本次测试专用隔离数据库
  └── cache\frontend.log      # 前端 frontend_log 落盘文件（失败排障首选）
```

排障建议：若遇到前端断言失败，优先查看失败日志中打印的 `frontend.log` 末尾 80 行（其中包含 `E2E FAIL ...` 的完整堆栈）以及 `report.json` 里对应 case 的 `error` 字段；若界面白屏或协议加载失败，检查 `stderr.log` 与 `http://rbres.localhost` / `http://rbpdf.localhost` 是否被代理或安全软件拦截（WebView2 访问 `*.localhost` 应直连本机回环）。

---

## 4. Windows 快捷键一览

macOS 的 `⌘` 快捷键在 Windows 上对应 `Ctrl`，部分全屏与翻页键提供 Windows 习惯的等价键。焦点在阅读器正文 iframe 内或顶层窗口内均可使用。

| 快捷键（Windows） | 功能 | 备注 / macOS 对应键 |
| `Ctrl+O` | 打开文件直接阅读（书库中；阅读器内同样拦截默认浏览器行为并打开文件选择器） | macOS：`⌘O` |
| `Ctrl+Shift+O` | 导入书籍到书库（书库视图） | macOS：`⌘⇧O` |
| `Ctrl+,` | 书库中打开偏好设置；阅读器中打开「排版与翻页」面板 | macOS：`⌘,` |
| `Ctrl+M` | 分页（`page`）/ 连续滚动（`scroll`）切换（正文为流式书时；PDF 仍由 PDF 单页/连续控件控制） | macOS：`⌃⌘M`（亦兼容 `⌃M`） |
| `Ctrl+Enter` / `F11` | 原生全屏切换 | macOS：`⌘⏎`（macOS 不绑定 F11） |
| `Ctrl+D` | 添加 / 移除当前页书签（页角琥珀丝带同步切换） | macOS：`⌘D` |
| `Alt+H` | 用上次选择的颜色高亮当前选区 | macOS：`⌥H`；输入框聚焦时不拦截 |
| `Ctrl+Shift+B` | 打开书签列表面板 | macOS：`⇧⌘B` |
| `Ctrl+Shift+N` | 打开批注列表侧栏 | macOS：`⇧⌘N` |
| `Ctrl+T` / `Ctrl+Shift+T` | 目录抽屉 / 缩略图抽屉 | macOS：`⌘T` / `⇧⌘T` |
| `Ctrl+F` | 打开书内搜索并聚焦输入框 | macOS：`⌘F` |
| `Ctrl+G` / `Ctrl+Shift+G` | 下一处 / 上一处搜索结果（搜索框内 `Enter` / `Shift+Enter` 同样可用） | macOS：`⌘G` / `⇧⌘G` |
| `Ctrl+[` / `Ctrl+]` | 跳转历史后退 / 前进 | macOS：`⌘[` / `⌘]` |
| `Ctrl++`（即 `Ctrl+=`） / `Ctrl+-` / `Ctrl+0` | 字号放大 / 缩小 / 恢复 19px；PDF 模式下为页面放大 / 缩小 / 适应页面 | macOS：`⌘+` / `⌘-` / `⌘0` |
| `←` / `→`、`Space` / `Shift+Space`、`PageUp` / `PageDown` | 上一页 / 下一页翻页（尊重书籍左右阅读方向 `rtl`）；`Home` / `End` 跳到本章或全书首/末位置 | 输入框聚焦时不拦截普通翻页键 |
| `Esc` | 逐级关闭右键菜单、弹窗、脚注气泡、选区浮条、弹出面板、搜索条、侧栏，无浮层时返回书库 | 与 macOS 一致 |
| `Enter` / `双击` | 书库中打开当前选中的书籍（未在输入框时） | 与 macOS 一致 |

注意：为避免干扰 Windows 欧陆键盘布局的 AltGr（系统会同时上报 `Ctrl+Alt`），阅读器中所有 `Ctrl` 快捷键在 `Ctrl+Alt` 同时按下时均不触发。

---

---

## 5. DRM 非规避（Non-Circumvention）政策

ReadBook Ultra 在 Windows 与 macOS 上执行**完全一致的版权保护边界**：

1. **绝不破解、绕过或移除任何 DRM / 加密保护**。本项目不包含、也不调用任何用于去除 Kindle（AZW3/MOBI/KFX）、Adobe ADEPT 或出版社专有 DRM 的解密组件。
2. **明确识别并拒绝加密书籍**：
   - MOBI / AZW / AZW3 / PRC / KFX 经头部与 PalmDB/EXTH 标志预检发现 DRM 保护时，或 EPUB 包含 `META-INF/encryption.xml` 加密描述时，后端返回结构化 `[DRM]` 错误码。
   - 前端弹出明确的「此书受 DRM 版权保护，无法直接打开」说明弹窗，解释原因并提供**合法阅读途径**：
     - Windows 上提供「**在资源管理器中显示**」（调用系统资源管理器定位文件）；
     - 「**用系统默认应用打开**」（交由系统默认阅读器处理）；
     - 菜单中的「**用 Kindle 应用打开原文件**」会查找本机官方 `Kindle.exe` 并打开原文件——这是调用用户已合法安装、已登录自己账号的官方 Kindle 客户端，不是破解；
     - 引导用户改用官方 Kindle 应用 / Kindle 设备或购买平台官方阅读器阅读，或导入用户自己合法拥有、未加 DRM 的版本。
3. **PDF 打开密码 ≠ DRM 破解**：部分 PDF 由作者/机构自行设置了阅读密码（用户打开权限密码），软件弹出密码输入框，**只有用户输入正确且本人知悉的密码后**才会交给 PDFium 解锁渲染；不会尝试暴力猜解或绕过加密。
4. **Calibre 转换仅限非 DRM 文件**：菜单「用本机 Calibre 转换并阅读」与格式转换管线只处理未加 DRM 的文件；带 DRM 的文件在进入转换前已被拦截，绝不会把受保护文件交给外部转换器尝试破解。
5. **本地离线、隐私最小化**：阅读过程无需账号、不联网上传书籍内容与笔记；所有书签、高亮与进度保存在用户本机 SQLite 数据库中。

---

## 6. 本机实测验证摘要（Windows 11）

### 6.1 实测环境

- 操作系统：Windows 11（Build 22000，64 位）；CPU：Intel Core i7-9750H；GPU：NVIDIA GeForce RTX 2060（驱动正常启用）。
- 运行时：WebView2 Runtime `159.0.4402.78`；Rust `1.101.0`（`x86_64-pc-windows-msvc`），VS 2022 Build Tools MSVC `14.44`；Tauri `2.10.3`。
- PDFium：`bblanchon/pdfium-binaries` `chromium/8179` 无 V8 版 `pdfium.dll`（7,849,984 字节，仓库 `scripts/fetch_pdfium.py` 带 SHA-256 校验可复现下载）。

### 6.2 自动化测试结果

- **Rust 单元与集成测试（`cargo test --release`）**：**15 / 15 通过（5 单元 + 10 集成，0 失败，0 编译警告）**。新增跨平台测试覆盖：PDFium 原版面渲染（PNG/BMP 解码与四角颜色方向校验）、90° 旋转页尺寸与缩放比例、多级书签大纲、页标签与 `page_info`、多行搜索命中矩形分组与归一化坐标、邻页预取与 LRU 缓存命中、RC4 密码 PDF 无密码/错密码返回 `[LOCKED]` 且正确密码可解锁渲染和检索；真实 Microsoft Word COM `.doc` 转 RTF 再经 `fumi_office` 转 EPUB（中文正文完整、无 U+FFFD）；合成非 DRM MOBI6 转 EPUB、`OpenBook` 打开读取中文正文并搜索命中；GBK TXT、EPUB/MOBI/KFX DRM 拦截、SQLite 进度跨重启持久化等。外部私有样本缺失时按 README 契约自动 SKIP。
- **真实 WebView2 E2E（`scripts/run_e2e.ps1`）**：v1.0.2 已扩充至 **16 个场景**，本机实测 **16 / 16 PASS（`failed = 0`，退出码 0）**（v1.0.1 移植初版为 15/15；v1.0.2 强化第 14 项新增正文 `<p>` 段落字体断言，新增第 16 项验证内嵌最小化/最大化/关闭按钮、弹层 × 按钮与 iframe 内外部点击关闭、切换楷体与无衬线后正文 `<p>` 即时改变；内嵌关闭按钮另有独立点击后进程自行以退出码 0 退出的测试验证），全部自动截图成功。其中 Kindle 第 10 项因本机无外部 `.azw3`/`.mobi` 私有样本按套件原设计返回 skipped 并记为通过。

### 6.3 GPU 加速与性能实测数据

- **GPU 硬件合成确认**：E2E 在运行中的 WebView2 内实测 WebGL `UNMASKED_RENDERER_WEBGL` 为 `ANGLE (NVIDIA, NVIDIA GeForce RTX 2060 (0x00001F11) Direct3D11 vs_5_0 ps_5_0, D3D11)`，`hardwareAccelerated = true`（非 SwiftShader 软件渲染），`preserve-3d` 支持为 `true`。3D 仿真翻页的正反面纸页动画直接由 WebView2 的 Direct3D 11 / DirectComposition GPU 合成器加速（翻页中途实测 `leaf` 激活且 transform 为 `rotateY(-8.94deg)`）。
- **PDF 页面渲染与传输加速**（release 优化下合成测试页 800px 宽实测）：
  - PDFium 首次渲染 + Fast PNG 编码：**3.4–6.1 ms/页**；
  - PDFium 首次渲染 + 免压缩 24 位 BMP：**6.8–7.0 ms/页**（复杂图文页省去 PNG deflate 与 WebView2 侧 PNG inflate 开销更明显）；
  - 48 页 LRU 缓存命中：**约 0.5 ms/页**（实测 `0.49–0.52 ms`）；配合前端 ±2 邻页低优先级预取，连续翻页基本直接命中缓存。
- **E2E 场景耗时参考**：书库启动 701ms、导入 4 本样书含 PDF 封面 839ms、PDF 原版面渲染/翻页/缩放/搜索 2521ms、系统字体 296 个枚举与切换 1505ms、缓存命中重开已读 EPUB 会话接口约 33ms。

### 6.4 打包、安装与桌面运行验证

- 构建产物：`ReadBook Ultra_1.0.1_x64-setup.exe`（NSIS，约 **7.13 MB**），主程序 `readbook-ultra.exe` 约 **16.3–17.1 MB**。
- 实测 `setup.exe /S` 静默安装退出码 0；安装目录、快捷方式、注册表卸载项与文件关联均已核验。
- 真实桌面运行验证：命令行传入 `.epub` 冷启动直接进入该书阅读；运行中再次传入 `.pdf` 触发 `tauri-plugin-single-instance` 转发，**进程数保持 1**，原窗口切换为 PDF；正常关闭后数据库 `PRAGMA integrity_check` 返回 `ok`，再次冷启动书库完整恢复已导入书籍与「继续阅读」记录。

### 6.5 构建环境注意事项（MSVC 与沙箱环境）

- 在命令行编译 C/C++ 依赖（如 `libsqlite3-sys` 内置 SQLite）前请确保已导入 VS 2022 x64 环境（运行 `vcvars64.bat` 或使用 `scripts/build_windows.ps1`，脚本会自动导入）。否则 `cl.exe` 可能因缺少 `INCLUDE`/`LIB` 或加载错误 DLL 而失败（例如 `D8050` / `C1034`）。
- 若在带有进程/目录沙箱的宿主环境（对工作区目录施加了低完整性标签 `Low Mandatory Level` 或受限 AppContainer ACL）中构建，置于工作区内的 `target/` 下生成的构建脚本二进制派生编译器时会被降为低完整性级别而无法写文件。此时把 target 目录指向工作区外的普通用户目录即可，例如：

```powershell
.\scripts\build_windows.ps1 -TargetDir 'C:\Users\<你的用户名>\rb-target'
.\scripts\run_e2e.ps1 -ExePath 'C:\Users\<你的用户名>\rb-target\release\readbook-ultra.exe' -NoBuild
```

- 若 `Cargo.lock` 与 `package-lock.json` 从 macOS 检出后直接运行 `npm install`，npm 有时只会安装锁文件中已有的 darwin 可选包；Windows 上若发现 `node_modules` 缺少 win32-x64 CLI，可执行一次 `npm install --no-save @tauri-apps/cli-win32-x64-msvc@2.10.1`（不修改 `package.json` 与锁文件依赖声明）。

---
