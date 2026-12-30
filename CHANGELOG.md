# Changelog

本项目所有重要版本改动记录在此。Windows 与 macOS 共享核心代码，跨平台修复在两个平台的代码路径上同步生效。

---

## [1.0.4] - 2026-12-28

### Changed（性能与资源占用专项优化）

- **PDF 位图缓存按字节预算控制（A1）**：`pdf_engine_pdfium.rs`（Windows）与 `pdf_engine_macos.rs`（macOS PDFKit，本次随 macOS 1.0.4 构建同步移植）的 LRU 从固定 48 页条数改为按字节预算淘汰（默认 128 MiB，可用 `RB_PDF_CACHE_MB` 调整），同时受条目数上限 128 保护；删除替换键时不再重复累计字节；预取队列上限从 512 收紧到 32 页、自动去重并跳过已在缓存中的页；渲染结果以 `Arc<Vec<u8>>` 入缓存避免插入时多复制一份大缓冲。
- **内部转换 EPUB 压缩与缓存治理（A2）**：`fumi-core` 新增 `write_epub_entries`（`mimetype` 首项保持 method 0 不压缩以满足 EPUB 规范，其余文本条目 deflate 压缩，压不小反而变大的条目自动回退 stored），转换产物统一走压缩写入；转换缓存命名升级为 `conv3-` 前缀，新增 `prune_converted_cache` 按最近修改时间 LRU 控制缓存目录总容量（默认 512 MiB，可用 `RB_CONVERT_CACHE_MB` 调整），写入后自动清理，命中缓存时刷新修改时间，并顺带清理历史未压缩 `conv2-*` 缓存；仅处理 `conv2-*.epub` / `conv3-*.epub`，不影响目录内任何其他文件。
- **冷启动与外部打开体验（B3）**：`tauri.conf.json` 与 `tauri.windows.conf.json` 窗口初始 `visible: false`；前端初始化并行拉取 `get_settings` 与 `app_start_info`；存在命令行/外部打开路径时优先进入阅读器（书库列表并发加载），普通启动并行加载书库与书签；窗口等首屏数据就绪并经过两次 `requestAnimationFrame` 绘制后再通过 `window_action("show")` 显示，消除空壳等待；Rust 端保留 4 秒兜底显示（避开 `RB_E2E` 测试模式）。
- **第三方许可全文按需读取（B4）**：`get_license_notices` 改为运行时从 `resource_dir`、可执行文件同级目录及开发目录按序读取 `THIRD_PARTY_LICENSES.txt`，不再 `include_str!` 内嵌 1.08 MB 全文进二进制；读不到文件时回退到内置简短说明 + MIT 全文，`LICENSE-MIT` / `LICENSE-APACHE` 文本仍在软件内可直接查看。

### Tests

- 单元测试 21 / 21 通过（新增 PDF 字节预算 LRU 5 个、转换缓存清理 2 个、许可候选路径读取 1 个）。
- 集成测试：`markdown_formats` 3 / 3、`cache_perf_tests` 1 / 1（验证 `mimetype` 不压缩 + 正文 deflate、zip 可读、正文无损、缓存命中与清理，并通过 Python 标准库 `zipfile.testzip()` 独立 CRC 校验）、原有 `integration_formats` 9 / 9 通过（Word COM 自动化项因沙箱禁跨进程命名管道跳过）。
- 运行时实测（`CreateProcess` 隔离环境直接启动，不依赖 ShellExecute）：外部传入 `.md` 冷启动自动直接进入阅读器并完整渲染 Markdown 与任务列表；窗口在首屏内容就绪后才显示（A/B 同条件测试中 1.0.4 窗口可见时间与书库就绪时间分别为 711/708 ms、895/892 ms，重合一致，消除 1.0.3 先出空壳界面的等待）；书库空闲总私有内存约 167–168 MB（主 Rust 进程约 7.2–7.4 MB）；`get_license_notices` 在软件内实时返回 1,080,921 字符磁盘全文。
- 实测主程序体积由 18,698,240 字节降至 17,699,328 字节（减少 998,912 字节，约 1 MB）。

### macOS 1.0.4 发布验收记录（x86_64 Intel Mac，PDFKit / WKWebView）

- **macOS PDFKit 同步 A1**：`pdf_engine_macos.rs` 原先仍为固定 48 条缓存与 512 页预取队列，本次移植为默认 128 MiB（`RB_PDF_CACHE_MB` 可调 32–1024 MB）、条目上限 128 的字节预算 LRU，以及上限 32 页、跳过已缓存页且队列去重的预取队列；新增 7 个单元测试覆盖字节记账、替换键不重复计数、LRU 顺序、超大页驻留、会话字节回收与预取队列上限/去重。
- **E2E 测试脚本修复**：`scripts/run_e2e.sh` 显式导出 `RB_E2E_SAMPLES_DIR=/tmp/rb-ultra-samples`，修复 macOS `std::env::temp_dir()`（`$TMPDIR`）与 `/tmp` 不一致导致 E2E 找不到样本目录的问题。
- `cargo test --release` **35 / 35 通过、0 失败**（22 个单元测试含 7 个新缓存/预取测试与真实 37 页中文 PDF 的 PDFKit 测试、1 个 `cache_perf_tests`、9 个 `integration_formats`、3 个 `markdown_formats`）。
- 真实 WKWebView E2E `./scripts/run_e2e.sh`：**16 / 16 全部通过**（含第 16 项内嵌窗口控制按钮、最大化/还原与最小化状态同步、弹层 × 与面板外点击关闭、字体即选即用），并核读书架与阅读器截图无布局遮挡。
- 独立运行验收：书库关闭按钮点击后进程以退出码 **0** 退出（约 3.0s）；阅读器关闭按钮点击后以退出码 **0** 退出；外部 `.md` 命令行冷启动**窗口可见且直达阅读器**（标题、任务列表、脚注、代码块渲染正确）；`get_license_notices` 返回版本 `1.0.4` 并从 `.app` 的 `Contents/Resources/THIRD_PARTY_LICENSES.txt` 读取完整 **1,080,921** 字符第三方许可全文；DMG 挂载校验版本（1.0.4）/签名（`codesign --verify --deep --strict`）/许可资源并拷贝到独立目录卸载 DMG 后，普通模式（非 `RB_E2E`）启动 6 秒保持存活且功能正常。
- 产物体积：x86_64 主程序 `13,551,680` 字节（12.92 MiB），DMG `6,321,847` 字节（6.03 MiB，ad-hoc 签名）。内存优化机制由单测验证；当前沙箱环境限制 `vmmap`/`task_for_pid`，未填报无法实测的内存数值。

---
## [1.0.3] - 2026-12-28

本版本新增完整的 **Markdown 文件阅读能力**，补齐了开源许可合规文件与随包分发的第三方许可声明，并将版本号统一升级为 **1.0.3**（Windows 与 macOS 共用核心代码同步生效）。

### 一、Markdown（`.md` / `.markdown`）升级为完整阅读功能
- **解析引擎**：新增独立模块 `src-tauri/src/markdown.rs`，引入 MIT 许可的 `pulldown-cmark` 0.13（CommonMark + GFM 表格、任务列表、删除线、脚注），替换原先仅识别 `#`/`##`/`###` 标题并把其余行拼成普通段落的 `simple_markdown_epub`。
- **元数据与书库信息**：支持 YAML front matter（`title`、`author`、`lang`/`language`），导入书库时即可提取文档标题与作者（无 front matter 时回退首个 H1 再回退文件名），UTF-8/UTF-16 BOM 与中文编码沿用 `decode_text_bytes`。
- **目录与章节**：为全部 H1–H6 标题生成稳定锚点 `id` 并构建多层级侧边栏目录；默认保持单个主标题文档的连续阅读流（避免把每个 `##` 小节切成碎页），包含多个 H1 或超大长文时自动按章分节并正确关联目录跳转。
- **本地图片嵌入与安全**：Markdown 中引用的本地相对图片（支持中文名、带空格与百分号编码路径）按规范化路径去重后内嵌到转换产物的 `md-images/` 资源目录，复用现有 `rbres` 资源协议离线显示；不自动加载远程追踪图片（改为可点击链接）；每节内容均经过与阅读会话完全一致的 `clean_section_html` 安全清洗（剥离 `<script>`、`<iframe>`、`on*` 事件属性与 `javascript:` 链接）。
- **排版适配**：任务列表渲染为跨平台可见的 `☑`/`☐` 标记（阅读器 HTML 清洗器默认会移除 `<input>` 表单元素，故不使用 checkbox 控件）；开启 Markdown 文档时阅读器自动使用左对齐、取消段落首行缩进、保留代码等宽字体与代码块底纹（初始样式 `buildReaderCss` 与动态调整 `applySettings` 均已同步）。
- **文件关联**：`tauri.conf.json` 中将 `.md` 从 FB2 条目中拆出，为 `.md` 与 `.markdown` 注册独立的 Markdown 文件关联（`text/markdown`）；书库导入对话框、拖拽导入、「打开文件直接读」均已覆盖；空书库格式标签中补充 Markdown 展示。
- **测试**：`markdown.rs` 内置 8 个单元测试（front matter、GFM 渲染、全级别目录、多 H1 分章、XSS 清洗、本地图片嵌入去重与缺失回退、空正文兜底等），新增 `src-tauri/tests/markdown_formats.rs` 端到端集成测试（probe → 转换内部 EPUB → 章节清洗 → 嵌入图片经资源读取链验证）。

### 二、开源许可合规补齐
- **许可证文本落地**：根目录新增 `LICENSE-MIT`（`Copyright (c) 2026 terrytuqiang`）、`LICENSE-APACHE` （标准 Rust 双许可文件布局）；`package.json` / `package-lock.json` 补充 `"license": "MIT OR Apache-2.0"`；`tauri.conf.json` 配置 `bundle.licenseFile` 指向 `LICENSE-MIT`、`bundle.copyright`，GitHub 可自动识别 MIT OR Apache-2.0 双许可。
- **第三方声明随包与软件内查看**：新增 `scripts/generate_third_party_notices.py`（生成时显式使用 UTF-8 字节解码，避免中文 Windows 默认 GBK 导致 `cargo metadata` 解析失败），生成 `THIRD_PARTY_LICENSES.txt`；该文件通过 `bundle.resources` 进入 NSIS 安装目录与 macOS `.app` 资源目录，并通过内嵌字符串命令 `get_license_notices` 在软件内「关于与开源许可」弹窗中离线展示（设置弹窗底部与阅读器更多菜单均提供入口）。
- **依赖许可护栏**：新增 `deny.toml`（cargo-deny 许可白名单，拒绝 GPL/AGPL/LGPL/SSPL，显式允许 `Unicode-3.0` 与弱传染 `MPL-2.0` 并记录原因）。
- **外部程序边界保持**：继续不捆绑、不链接 Calibre 与 MuPDF，仅作为独立外部程序调用用户自装的 `ebook-convert`；PDFium 的 `pdfium-LICENSE.txt` 与 `pdfium-licenses/` 完整保留随包分发。

### 三、版本与分支同步
- `src-tauri/Cargo.toml`、`Cargo.lock`、`src-tauri/tauri.conf.json`、`package.json`、`package-lock.json` 版本统一更新为 **1.0.3**。Windows 版以普通用户模式（`asInvoker` / NSIS `currentUser`）构建与验证。

## [1.0.2] - 2026-12-27

本次版本针对桌面使用反馈集中的三项交互问题进行了根因修复，**Windows 与 macOS 同步修改**，并将版本号统一升级至 **1.0.2**。

### 一、主界面补齐标准窗口控制按钮：最小化 / 最大化（还原）/ 关闭

#### 问题现象
- 用户反馈主界面内看不到标准的最小化、最大化和关闭按钮（Windows 上原生系统标题栏与界面分离，阅读器自动隐藏工具栏时按钮脱离视线），至少希望有明确的最小化按钮，最好最小化、最大化、退出三者齐全。

#### 实现方案与改动明细
1. **Windows 改为无边框窗口 + 内嵌一体化顶栏**：
   - 在 `src-tauri/tauri.windows.conf.json` 的 `app.windows` 中完整配置主窗口并设置 `"decorations": false`（Tauri 对平台配置采用 RFC 7396 JSON Merge Patch，数组整体替换，因此 `app.windows` 保留原有尺寸、最小宽高、居中、背景色等全部字段）。
   - 去掉外置蓝色系统标题栏后，应用主顶栏（书库顶栏与阅读器顶栏）直接承担窗口控制与拖拽职责，按钮始终在主界面内可见。
   - **窗口拖拽与双击最大化保留**：顶栏 `.lib-titlebar`、`#reader-topbar`、`.reader-title-block` 已带 `data-tauri-drag-region`，由 Tauri 内置 `drag.js` 原生处理按住拖动与双击切换最大化（`start_dragging` 权限 `core:window:allow-start-dragging` 原本已在 `capabilities/default.json` 中授予）。
   - **四周边框缩放保留**：tao 0.34 对 `decorations: false` 且 `resizable: true` 的窗口实现了 `WM_NCHITTEST` 边框命中测试。本机实测向无边框窗口左边缘发送 `WM_NCHITTEST` 返回 `HTLEFT (10)`，左上角返回 `HTTOPLEFT (13)`，证明仍可拖动边框和边角调整大小。
2. **内嵌标准窗口按钮组（双平台渲染）**：
   - 在 `ui/index.html` 的书库顶栏（`#lib-win-controls`）和阅读器顶栏 `#reader-topbar` 右侧（`#rd-win-controls`）各加入一组按钮 `.win-controls`：
     - `最小化`（`data-win-action="minimize"`，横线图标）；
     - `最大化 / 还原`（`data-win-action="toggle-maximize"`，最大化显示单框图标，最大化状态下自动切换为双叠框“还原”图标 `.is-maximized`）；
     - `关闭`（`data-win-action="close"`，叉号图标，悬停显示标准警示红底色）。
   - 样式统一放在 `ui/css/v2-base.css`，Windows 与 macOS 均加载。
3. **跨平台后端窗口命令 `window_action`**：
   - 在 `src-tauri/src/commands.rs` 新增 `#[tauri::command] window_action(app: AppHandle, action: String)`，支持动作：`query`（仅查询）、`minimize`、`unminimize`、`maximize`、`unmaximize`、`toggle_maximize`、`close`，返回 `{ maximized, minimized, fullscreen }` JSON 状态（`close` 立即关闭主窗口并返回 `{ closed: true }`）。
   - 在 `src-tauri/src/lib.rs` 的 `tauri::generate_handler!` 中注册 `commands::window_action`；使用自有 Tauri command 调用，无需额外 window plugin 权限配置。
4. **前端统一处理逻辑（`ui/js/v2-api.js`）**：
   - `RBApi.windowAction(action)` 调用后端 `window_action` 并在返回后自动同步按钮图标（`syncWindowButtons` 更新 `.is-maximized` 和 title「最大化 / 还原」）。
   - `initWindowControls()` 在脚本加载与 `DOMContentLoaded` 时幂等初始化：监听 `document` 上 `[data-win-action]` 点击；监听 `window.resize` 与 `tauri://resize` 事件同步图标（因此拖拽区双击触发的最大化也会自动更新按钮图标）；在 `.win-controls` 捕获阶段拦截 `pointerdown` 冒泡防止按钮区域触发窗口拖拽。
5. **macOS 同步对应修改**：
   - macOS 保留原有 `titleBarStyle: "Overlay"` 原生标题栏与左上角红黄绿红绿灯按钮（`tauri.conf.json` 的窗口装饰参数未改），同时阅读器与书库顶栏右侧也渲染同一套 `.win-controls` 窗口按钮，共用同一 `window_action` 命令与前端事件逻辑。

### 二、字体排版与护眼主题弹层：增加 × 关闭按钮，支持点击面板外任意位置关闭

#### 问题现象与根因
- 「选择字体（排版与翻页）」和「护眼与主题」两个浮层原本头部只有标题文字，没有关闭按钮；想关闭只能再点一次顶栏对应图标或按 `Esc`。
- 原代码其实有“点击外部关闭”的监听（`document.addEventListener('pointerdown', ...)`），但正文内容渲染在 **`<iframe id="rd-frame">`** 里。**DOM 事件中 iframe 内部触发的事件不会冒泡到外层 document**，因此用户点击浮层外的正文文字时外层监听器根本收不到事件，只有点到工具栏等 iframe 外区域才能关闭。

#### 实现方案与改动明细
1. **可见的 × 关闭按钮（`ui/index.html` + `ui/css/v2-reader.css`）**：
   - 为 `#rd-style-popover`（排版与翻页，含字体选择）、`#rd-theme-popover`（护眼与主题）加入 `×` 关闭按钮（`#rd-style-popover-close`、`#rd-theme-popover-close`），顺带为同类弹层 `#rd-goto-popover`（页码跳转）也补上 `#rd-goto-popover-close`，交互一致。
   - 弹层头部重构为 `.popover-head > .popover-head-text + button.popover-close`，左侧标题与提示文字横向排列（长提示文字省略号防挤压），右侧固定 24×24 圆角关闭图标，带悬停底色。
   - 按钮统一带 `data-popover-close` 属性，`v2-controls.js` 在 `bindPopovers()` 中绑定点击，调用已有的 `closePopovers()` 统一隐藏所有浮层并同步清除触发按钮的 `.active` 高亮态。
2. **点击面板外关闭覆盖 iframe 正文区域（`ui/js/v2-controls.js`、`ui/js/v2-reader.js`）**：
   - 将外部指针按下关闭逻辑抽成独立的 `onOutsidePointerDown(e)` 与幂等绑定函数 `bindOutsideDoc(doc)`（每个 Document 用 `_rbPopoverOutsideBound` 标记防重复绑定；内部自动排除弹层自身及工具栏触发按钮，避免点击触发按钮时出现“先关闭再重开”的闪动）。
   - 绑定范围：`document` 本身 + `#rd-frame` 的 `contentDocument`（在 `bindPopovers()` 中监听 iframe `load` 事件绑定，并暴露 `RBReaderControls.bindDoc`）；
   - 同时在 `v2-reader.js` 的 `bindIframeKeyboardDoc(doc)` 内调用 `RBReaderControls.bindDoc(doc)`——该函数在 iframe `load`、`bindIframeLinks` 等章节挂载流程中都会执行，确保 `srcdoc` 切换章节或重排重建 iframe Document 后外部点击关闭依然有效。
   - 保留原有 `Esc` 关闭逻辑（`v2-reader-shell.js` 已调用 `RBReaderControls.closePopovers()` 且 iframe 内同样绑定键盘处理），现在支持 **点 × 按钮 / 点击弹窗外（含正文区域）/ 再点一次图标 / 按 Esc** 四种方式退出弹层。
3. **macOS 同步对应修改**：全部 HTML/CSS/JS 改动均位于双平台共用文件，macOS WKWebView 与 Windows WebView2 行为完全一致。

### 三、字体选择修复为“所见即所得”（自动即时应用 + 自动重排，无需刷新按钮）

#### 问题现象与根因（深层原因分析）
- 用户反馈在排版面板中切换字体不是所见即所得：别的选项（字号、行距、主题颜色等）立即生效，唯独字体不立即变化。
- **根因是 CSS 选择器覆盖不完整导致的“假生效”**：
  - 初次挂载阅读舞台时，`ui/js/v2-pager-core.js` 的 `buildReaderCss` 把当时的字面值（例如初始衬线 `serif` 的字体栈）**硬编码**写进了 `#rb-reader-style` 中的规则：`.rb-flow p, .rb-flow div, .rb-flow span, .rb-flow li, .rb-flow blockquote, .rb-scroll-inner ... { font-family: <初始字体> !important; }`。
  - 后续修改字体时，`ui/js/v2-stage.js` 的 `applySettings` 通过动态样式节点 `#rb-live-type` 更新样式，但旧代码**只给容器 `.rb-flow` 写了 `font-family`**，仅在 `fontFamily === 'book'` 时才额外写 `p/span/div` 的覆盖规则。
  - 结果：外层容器 `.rb-flow` 的 `computedStyle.fontFamily` 确实变了（原 E2E 第 14 项正是只检测了容器 `#rb-base-flow`，所以误报通过），但承载所有正文的 `<p>`、`<span>` 等子元素仍被初次挂载时的 `#rb-reader-style` 规则以相同 `!important` 优先级命中并保持旧字体，直到用户改字号触发重新挂载 `srcdoc` 后才偶然“刷新”出来。

#### 实现方案与改动明细
1. **核心修复：让实时字体规则覆盖所有正文子元素（`ui/js/v2-stage.js` `applySettings`）**：
   - 在 `#rb-live-type` 中统一构造覆盖目标集合 `ffTargets`：`.rb-flow`、`.rb-scroll-inner` 以及它们各自的 `p, div, span, li, blockquote` 全部子选择器（与 `buildReaderCss` 中第 84/85 行硬编码的选择器完整对齐）。
   - 对所有字体模式统一生成 `ffTargets { font-family: <flowFamily> !important; }`（预设字体、`sys:` 系统字体、书籍自带 `'book'` 的 `inherit` 均适用），并把这条规则放在 `rules` 数组**末尾**（`#rb-live-type` 本身在 `<head>` 中位于 `#rb-reader-style` 之后，同选择器、同 `!important` 优先级下后写规则稳定胜出）。
   - 非 `'book'` 模式下同步设置 `iframe body.style.fontFamily` 保证继承链一致。
2. **自动触发分页重排与阅读位置锚定（无需手动刷新）**：
   - 现有 `onSettingsChanged`（`ui/js/v2-reader.js`）的签名 `makeSig` 本就包含 `fontFamily`，所以 `applySettings` 修好子元素字体的同时：
     - **分页模式**：`relayoutPage(keepChar)` 立即用新字体的实际字宽度量 `measurePages`（由于应用的是本机系统字体，无网络字体加载延迟，测量同步完成）重算总页数，并用 `pageForCharOffset` 按当前字符位置锚定回新页码，不丢失阅读位置；
     - **连续滚动模式 / 竖排模式**：通过 `applySettings` 更新 `.rb-scroll-inner` 字体后立即重算显示位置。
   - 选择了**自动即时触发**方案而非额外加“刷新”按钮，体验与字号调节一致，真正做到“所见即所得”。
3. **下拉框自身预览增强（`ui/js/v2-controls.js`）**：
   - 预设字体 `<option>` 通过 `RBPagerCore.fontStackOf` 按当前平台字体栈设置各自的 `style.fontFamily`；系统字体 `<option>` 直接设置对应系统字体的 `style.fontFamily`，展开字体下拉列表时每一项都以自己的字形显示。
   - 字体选择事件仍沿用 `<select>` 的 `change`（选择即触发 `updateSettings({ fontFamily }, true)`，同步派发 `rb-settings-changed` 立即更新界面并后台保存到 SQLite），未做多余的双事件绑定，避免重复保存。
4. **macOS 同步对应修改**：
   - 根因与修复都在共用 `v2-stage.js` / `v2-controls.js` 中，macOS 同样存在该“容器变、子元素不变”的 bug，本次一并修复。macOS 上 `'kai'` 对应 `Kaiti SC / STKaiti`，`sys:` 系统字体栈同样走平台感知回退链（macOS 保留 `PingFang SC / Songti SC` 回退）。

### 四、版本号与打包配置变更（1.0.1 → 1.0.2）

| 文件 | 变更 |
|---|---|
| `src-tauri/Cargo.toml` | `[package].version` 改为 `"1.0.2"` |
| `src-tauri/Cargo.lock` | `readbook-ultra` 包版本同步更新为 `1.0.2` |
| `src-tauri/tauri.conf.json` | `"version"` 改为 `"1.0.2"`（Windows 与 macOS 共用主配置，两端安装包版本号统一） |
| `src-tauri/tauri.windows.conf.json` | 增加 `app.windows`（含 `decorations: false` 无边框主窗口配置）；NSIS 打包与 `pdfium.dll` 资源映射保持不变 |
| `package.json`、`package-lock.json` | 顶层版本号改为 `"1.0.2"` |

### 五、测试与验证（全部在本机 Windows 11 实测通过）

1. **Rust release 测试（`cargo test --release`）**：**15 / 15 通过（5 单元 + 10 集成，0 失败、0 编译警告）**，涵盖 PDFium 渲染/密码/大纲/搜索、Word COM `.doc` 转换、MOBI6 合成转换、GBK TXT、SQLite 持久化、DRM 拦截。
2. **WebView2 端到端测试（`scripts/run_e2e.ps1`）**：用例从 15 项扩充至 **16 项**，实测 **16 / 16 PASS（`failed = 0`，退出码 0）**：
   - **强化原第 14 项**（系统字体切换）：在原有容器 `#rb-base-flow` 断言基础上，新增对正文 `<p>` 段落的 computed `font-family` 必须包含所选字体的断言（专门堵住本次修复的“假生效”漏洞）；
   - **新增第 16 项「窗口控制按钮弹层关闭与字体即选即用」**（本次实测耗时约 3.37 秒），自动验证：
     - 书库与阅读器顶栏的最小化/最大化/关闭按钮全部存在；
     - 点击最大化按钮后后端窗口状态变为最大化且按钮出现 `.is-maximized` 还原图标，再点击后恢复窗口并切回最大化图标；
     - 点击最小化按钮后窗口最小化，再经接口恢复窗口正常显示；
     - 主题面板与字体面板均能通过各自 `×` 按钮关闭，也能通过在**阅读器正文 iframe 内部**派发 `pointerdown` 点击面板外区域关闭；
     - 直接给 `#set-font-family` 设置 `'kai'` 并触发 `change`，无需任何刷新按钮，正文 `<p>` 的 computed `font-family` 自动变为楷体栈（实测从 `"Palatino Linotype", Georgia, SimSun, 宋体, serif` 变为 `KaiTi, 楷体, serif`），再切换 `'sans'` 又即时变为 `"Microsoft YaHei UI", "Microsoft YaHei", 微软雅黑, sans-serif`，且下拉选中值与全局设置同步。
3. **关闭按钮独立端到端验证**：另以隔离数据库启动应用，通过真实 DOM 点击 `#rd-win-controls [data-win-action="close"]` 按钮，**应用主窗口关闭且进程在 20 秒内自行正常退出（退出码 0）**。
4. **打包与安装验证**：
   - 构建 `ReadBook Ultra_1.0.2_x64-setup.exe`（NSIS，约 7.13 MB），静默安装 `/S` 成功（退出码 0）；
   - 安装后的 `readbook-ultra.exe` 文件版本（FileVersion）与 ProductVersion 均为 **1.0.2**，同目录 `pdfium.dll` 就位；
   - 用户桌面快捷方式（含 OneDrive 重定向桌面路径）已刷新指向新版本；
   - 实测安装版无边框窗口边框缩放命中（`HTLEFT`/`HTTOPLEFT`）正常，正常桌面启动运行正常，**原有用户数据库（藏书与阅读进度）完整保留未受影响**。
5. **macOS 说明**：macOS 原生代码（PDFKit、CoreText 等）未作破坏性改动，本次共享 JS/CSS/HTML 与跨平台 Tauri 窗口命令全部可在 macOS 编译使用；因本次开发机为 Windows，macOS 二进制需 Mac 用户按 README 的 `make build` 重新打包生成。

---

## [1.0.1] - 2026-12-27（基线说明）

- 原始 `main` 分支基线为 v1.0.1（支持 macOS 系统字体与鼠标滚轮翻页节流）。
- 在本仓库分支 `feat/windows-port` 上于 v1.0.1 基线之上完成 Windows 10/11 移植（WebView2 + PDFium 引擎 + Word COM `.doc` 转 RTF + 单实例文件关联打开 + NSIS 安装包），作为 1.0.2 的版本起点。