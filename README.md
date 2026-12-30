# ReadBook Ultra

> 为阅读而生，而非为管理而生 —— **秒开、轻盈、护眼、有翻书的手感。**

ReadBook Ultra 是一款使用 **Rust + Tauri 2** 开发的本地电子书阅读器（macOS 使用系统 WKWebView，Intel x86_64 原生 Mach-O，1.0.4 主程序约 12.92 MiB、DMG 安装包约 6.03 MiB；Windows 10/11 使用系统 WebView2）。

它针对当前阅读器常见痛点设计：Electron 阅读器捆绑 Chromium 内存动辄上 GB、PDF 阅读器只抽纯文本丢版面、Kindle 格式支持停留在 2009 年的假解析、批注重排后漂移、退出重开丢进度。

> **Windows 10/11 支持**：自 v1.0.3 起 `main` 与 `feat/windows-port` 均包含完整的 Windows 原生实现（复用 Rust 内核 + WebView2 + PDFium，支持 NSIS 当前用户安装、Markdown 阅读与完整开源许可声明随包分发）。完整说明见 [docs/WINDOWS.md](docs/WINDOWS.md)。

## 立即打开与安装

- **已安装到应用程序目录**：`/Applications/ReadBook Ultra.app`（已做 ad-hoc 签名并通过 `codesign --verify --deep` 校验，无 App Sandbox，直接双击即可运行）。
- **DMG 安装镜像**：`src-tauri/target/release/bundle/dmg/ReadBook Ultra_1.0.4_x64.dmg`（GitHub Release 上传后文件名为 `ReadBook.Ultra_1.0.4_x64.dmg`）
- **从 GitHub 下载 DMG 后的首次打开**：因为本地构建未使用 Apple 开发者证书公证，浏览器下载后 macOS 会加上隔离属性。拖入“应用程序”后请在 Finder 中右键点“打开”，或在终端执行一次 `xattr -cr "/Applications/ReadBook Ultra.app"` 再双击即可正常运行。
（已经 `hdiutil` 挂载验证，拖入 Applications 即可）。
- **首次开箱体验**：作者本机已安装的副本里预置了若干本地无 DRM 书籍；从 Release 下载安装或自行编译的全新应用书库初始为空，可直接导入自己的书籍。若想快速体验全部格式，可运行 `python3 scripts/make_showcase_books.py /tmp/rb-demo-books` 生成原创演示 EPUB 与 PDF 后导入。点击「导入」、把文件/文件夹拖进窗口或在 Finder 右键“打开方式”均可继续添加书籍。

## 界面与功能实拍（真实 WKWebView 运行截图）

> 以下截图中的书籍均为 `scripts/make_showcase_books.py` 程序自动生成的纯原创几何封面演示书与自制矢量 PDF（不含第三方出版社版权封面，不含个人私有书目），可用 `./scripts/capture_screenshots.sh` 一键重拍。

### 书库（现代融合标题栏 + 左侧栏 + 封面网格 + 继续阅读）
![书库网格](docs/screenshots/01-bookshelf.png)

### 纸感阅读（自定义版心与字体排版，5 种翻页动画与右下折角拖拽）
![纸感阅读](docs/screenshots/02-reader-paper.png)

### 系统字体支持（可列出并切换 macOS 已安装的 247 款字体族，图为切换至 Kaiti SC 楷体后效果，高亮随段落重排保留）
![系统楷体字体应用效果](docs/screenshots/11-system-font-kaiti.png)

### 护眼模式与深色模式（深色不反色插图，暖色温滤光）
![豆绿护眼主题](docs/screenshots/04-reader-eye-care-green.png)

![深色夜读主题](docs/screenshots/05-reader-dark.png)

### 选中即高亮胶囊浮条 + 无漂移高亮（绝对定位高亮层，不改 DOM 不挤动分页）
![选区浮条](docs/screenshots/06-selection-toolbar.png)

![高亮应用](docs/screenshots/07-highlight-applied.png)

### 右侧笔记抽屉 + 页角书签丝带与书签面板
![右侧笔记抽屉](docs/screenshots/08-note-drawer.png)

![书签丝带与书签列表](docs/screenshots/09-bookmarks-ribbon-and-panel.png)

### PDF 原版面（macOS 系统 PDFKit 渲染，不抽纯文本）
![PDF 原版面](docs/screenshots/10-pdf-reader.png)

## Windows 10/11 构建、测试与安装

> **当前版本 v1.0.2**：主界面顶栏内嵌标准最小化 / 最大化（还原）/ 关闭按钮（Windows 采用无边框一体化顶栏，支持拖拽移动、双击最大化、边框缩放）；字体排版与护眼主题弹层新增 × 关闭按钮并支持点击面板外任意位置（含正文区域）关闭；字体切换改为即选即生效（所见即所得自动重排锚定，无需刷新）。Windows 与 macOS 共用代码同步适配。详细逐项根因与改动记录见 [CHANGELOG.md](CHANGELOG.md)。

前置条件：Windows 10 (1809+) / Windows 11、Rust MSVC 工具链（`rustup` 默认 `x86_64-pc-windows-msvc`）、Visual Studio 2022 Build Tools（C++ 工作负载）、WebView2 Runtime（Windows 11 及新版 Windows 10 已预装）、Node.js（仅用于运行 Tauri CLI 打包）与 Python 3（生成测试样书）。

```powershell
# 1) 安装 Tauri CLI（若 node_modules 尚未包含 win32-x64 二进制）
npm install --no-audit --no-fund
npm install --no-save --no-audit --no-fund @tauri-apps/cli-win32-x64-msvc@2.10.1

# 2) Rust 单元与集成测试（自动包含 PDFium 渲染/大纲/密码/搜索、.doc Word COM 转换等测试）
cargo test --release --manifest-path src-tauri/Cargo.toml -- --nocapture

# 3) WebView2 真实端到端测试（15 个场景 + 自动截图 + GPU 渲染器信息记录）
.\scripts\run_e2e.ps1 -ExePath src-tauri\target\release\readbook-ultra.exe

# 4) 构建 NSIS 安装包（自动导入 vcvars64 环境；生成 currentUser 安装包，无需 UAC 管理员权限）
.\scripts\build_windows.ps1

# 5) 安装到本机（静默安装当前用户）
& (Get-ChildItem src-tauri\target\release\bundle\nsis\*-setup.exe | Select-Object -First 1).FullName /S
```

Windows 端安装后（NSIS 按当前用户安装，默认目录 `%LOCALAPPDATA%\ReadBook Ultra\`）：目录内含 `readbook-ultra.exe`、`pdfium.dll` 与许可证文件、`uninstall.exe`，开始菜单创建 `ReadBook Ultra` 快捷方式，并注册 `.epub` / `.pdf` 等文件关联（双击经命令行参数冷启动直接阅读，已运行时经单实例转发在原窗口打开）。数据库位于 `%APPDATA%\com.readbookultra.reader\readbook-ultra.db`，转换缓存与封面缩略图位于 `%LOCALAPPDATA%\com.readbookultra.reader\Cache\`。详见 [docs/WINDOWS.md](docs/WINDOWS.md)。

### Windows 界面实拍（v1.0.2：内嵌窗口按钮 / 弹层关闭 / 字体即时预览 / PDFium 原版面）

![Windows 书库主界面（顶栏右侧内嵌最小化/最大化/关闭按钮）](docs/screenshots-windows/01-library-installed.png)

![字体选择楷体后正文立即变楷体（× 关闭按钮 + 面板外点击关闭）](docs/screenshots-windows/03-font-wysiwyg-popover-close.png)

![PDF 原版面（PDFium 渲染）](docs/screenshots-windows/02-pdf-pdfium-installed.png)

![Markdown 阅读器实拍（行内格式、脚注、任务列表与护眼主题排版）](docs/screenshots-windows/04-markdown-reader.png)
## 支持格式与 Kindle / DRM 边界（诚实说明）

| 格式 | 支持程度 | 实现说明与边界 |
|---|---|---|
| **EPUB 2 / 3** | 完整支持（无 DRM） | mmap 原文件、先读 ZIP 中央目录与 OPF/NCX/NAV；章节与图片懒加载；支持目录层级、内嵌图片、IDPF/Adobe 标准内嵌字体解混淆、封面提取、超大 HTML 自动切虚拟小节。带 `encryption.xml` 加密的 DRM EPUB 明确拒绝并给出提示。 |
| **PDF** | 完整支持 | macOS 调用系统 **PDFKit**；Windows 调用 **PDFium**（随安装包分发的 `pdfium.dll`），均按原版面渲染为位图经自定义 `rbpdf` 二进制协议传给 `<img>`（Windows 默认传输免压缩 BMP 以省去 PNG 编解码开销，另支持 `fmt=png`），保留原图表与排版；专用工作线程 + 按字节预算淘汰的 LRU 缓存（默认 128 MiB、条目上限 128，可用 `RB_PDF_CACHE_MB` 在 32–1024 MB 间调整，Windows PDFium 与 macOS PDFKit 一致）+ 上限 32 页且自动去重的邻页低优先级预取；支持大纲目录、密码解锁、全文搜索及页面命中高亮框、单页/双页/连续滚动、缩放、旋转、裁白边。 |
| **MOBI / PRC** | 完整支持（无 DRM） | 纯 Rust 解析 PalmDB/PalmDOC 压缩（含 HUFF/CDIC）、EXTH 元数据、`filepos`/`recindex` 链接与图片、目录索引，转换为合法 CRC32 的内部 EPUB 缓存落盘并 **mmap**，二次打开毫秒级。自动从 `《书名》...作者：xxx` 文件名智能清洗标题与作者。 |
| **AZW / AZW3 (KF8)** | 完整支持（无 DRM） | 支持纯 KF8 与 MOBI6+KF8 合体（BOUNDARY）书、HUFF/CDIC 解压、SKEL/FRAG 碎片骨架重组、`kindle:pos`/`embed`/`flow` 引用重写、内嵌字体 FONT 解压与解混淆。 |
| **TXT** | 完整支持 | BOM 识别（UTF-8/16/32）→ 严格 UTF-8 → `chardetng` + GB18030 回退，支持 GBK/GB2312/BIG5 等中文编码（实测无乱码）；智能识别“第X章/回”等目录并去假目录页；**默认横排**，也可手动切竖排。 |
| **DOCX** | 完整支持 | 纯 Rust 解析标题层级目录、粗斜体/上下标、列表、表格、超链接、书签、脚注/尾注、ruby 注音。 |
| **DOC / ODT / RTF** | 支持 | `.doc` 在 macOS 调用自带 `textutil` 转换；Windows 优先调用本机 Word COM 转为 RTF（未装 Word 时回退 LibreOffice 或 Calibre），再复用与 macOS 相同的纯 Rust RTF→EPUB 解析器；`.odt` / `.rtf` 内置纯 Rust 解析（含中文代码页解码）。 |
| **Kindle `.kfx`** | 非 DRM 单体尽力支持 | 预检 DRM 标记后，对单体非 DRM CONT KFX 用 MIT 许可的 `ebook-rs` 解析；多文件 `.kfx-zip`、分片目录或复杂转换可在软件内一键调用本机已安装 Calibre 的 `ebook-convert`（若已安装）。 |
| **Markdown**（`.md` / `.markdown`） | 完整支持（v1.0.3 起） | 基于 `pulldown-cmark`（MIT）解析 CommonMark + GFM：H1–H6 多级标题与侧边栏层级目录/锚点跳转、表格、代码块、引用、有序/无序列表、任务列表（☑/☐）、删除线、脚注、YAML front matter（识别 `title` / `author` / `lang`）；本地相对图片自动去重嵌入内部 EPUB 离线显示（支持带空格和百分号编码的路径），远程图片默认不自动加载以防追踪（转为可点击链接）；正文经与 EPUB 相同的 `clean_section_html` 清洗器剥离脚本与危险属性；Markdown 下默认左对齐且不做首行缩进。支持文件关联双击、导入对话框、拖拽导入与「打开文件直接读」。 |
| **FB2 / HTML** | 附加支持 | 本地解析转换后统一排版。 |

### 关于 DRM（版权保护）的重要声明

- **本项目绝不破解、绕过或移除 DRM**。
- 从 Amazon Kindle 商店购买并下载的**带 DRM 加密**的 `.azw3`/`.mobi`/`.kfx` 书籍无法直接在本软件中阅读。遇到这类文件（以及带 DRM 的 EPUB），软件会**明确弹出 DRM 保护提示**，并提供“在 Finder 中显示”、“用系统默认应用（如官方 Kindle 应用）打开”等合法途径。
- 请使用您自己合法拥有、无 DRM 加密的电子书文件导入阅读。

## 核心功能清单

### 翻页与阅读体验
- **鼠标滚轮上下翻页**：分页模式下滚轮向下翻下一页、向上翻上一页（带防惯性连翻节流；连续滚动模式与侧栏/弹窗内保持自然滚动；`Ctrl`/`⌘`+滚轮缩放不拦截）。
- **5 种翻页动画**：仿真卷曲（正反面双层 3D 纸页 + 动态明暗阴影 + 右下折角，实测纸背文字不镜像）、滑动、覆盖、淡入淡出、无动画；时长 150–800 ms 可调。
- **1:1 跟手折角拖拽**：鼠标按住右下角折角向左拖动实时掀起纸页，松手按进度完成或回弹；也可点击页边箭头/底部翻页键/左右方向键/Space/Shift+Space/触控板双指横滑翻页。
- **分页 / 连续滚动**随时切换（快捷键 `⌃⌘M`），分页模式支持**双栏对开**（宽窗口自动适配版心）。
- **重排不丢位置**：书签与阅读进度以 DOM 字符偏移 + 前后文上下文记录，调整字号、行距、窗口大小后自动锚定回原段落（实测偏移误差在段落内）。
- **会话与页数**：最多保留 5 个书籍会话（LRU），自动切分超大章节并后台异步预统计页数与章节阅读时间估算，不卡首屏。

### 护眼与排版
- **8 套主题**：纸白、暖纸（羊皮纸）、豆绿护眼、奶油、静灰、夜读、纯黑 OLED、跟随系统自动。
- **深色模式不反色插图**：只改背景与字色，插图不做反相滤镜。
- **暖色温防蓝光（0–60%）与软件亮度遮光（40–100%）**滑条、**20-20-20 护眼休息提醒**（可设 20/30/45 分钟或关闭）。
- 字体（内置宋体/楷体/苹方/圆体等预设 + **自动列出 macOS 系统已安装的全部字体族**，通过 CoreText 读取并优先排列中文字体，选中即用并按新字体重排锚定页码）、字号、行距、段距、字距、版心宽度、页边距、两端对齐、首行缩进、竖排模式、书籍自带样式开关、纸张轻音（默认关闭）。

### 书签、批注、笔记与搜索
- **一键书签**：`⌘D`、页角琥珀色丝带（点丝带移除）或顶栏书签按钮；书签在左栏「书签」标签页与书库「全部书签」中同步展示，支持重命名、跳转、删除。
- **选区胶囊浮条**：选中文字弹出悬浮胶囊条，提供 4 色高亮、下划线、写笔记、复制、关闭；最近一次使用的颜色高亮标记。
- **零位移高亮渲染**：高亮与下划线通过页面裁剪层中的绝对定位矩形绘制（基于 `Range.getClientRects()`），**不拆分或包裹正文 DOM 节点**，因此绝不改变分页与行宽，调整字号后按字符偏移重新定位。
- **右侧笔记抽屉**：编辑笔记、修改颜色、重命名标题、跳转原文、删除，自动保存到本地 SQLite；支持跨书按颜色筛选批注、导出 Markdown / JSON（弹窗选择保存路径）。
- **五合一左侧导航栏**：目录（多级缩进、当前章高亮）/ 缩略图（章节预览）/ 书签 / 批注（颜色筛选）/ 书内检索。
- **书内搜索 `⌘F`**：打开即自动聚焦输入框，实时检索显示前后文片段与 `当前 / 总数` 计数，`Enter`/`Shift+Enter` 或 `⌘G`/`⇧⌘G` 上下跳转；PDF 命中直接在页面上画高亮框。
- **脚注气泡弹窗**：点击正文尾注/脚注角标弹出悬浮气泡卡片展示注释内容，不跳转离开当前页。
- **跳转历史**：`⌘[` / `⌘]` 在目录跳转、搜索跳转、脚注跳转等历史位置间后退/前进。

## 快捷键速查

| 快捷键 | 功能 |
|---|---|
| `←` / `→`、`Space` / `Shift+Space`、`PgUp` / `PgDn` | 翻页（自动尊重书籍左右阅读方向） |
| `⌘D` | 添加 / 移除当前页书签 |
| `⌥H`（Option+H） | 用上次的颜色高亮当前选区（避免与 macOS 隐藏应用的 `⌘H` 冲突） |
| `⌘T` / `⇧⌘T` | 目录抽屉 / 缩略图抽屉 |
| `⇧⌘B` / `⇧⌘N` | 书签列表 / 批注列表 |
| `⌘F`，`Enter` / `Shift+Enter` | 书内搜索（自动聚焦），下一处 / 上一处 |
| `⌘[` / `⌘]` | 跳转历史后退 / 前进 |
| `⌃⌘M` | 分页 / 连续滚动切换 |
| `⌘+` / `⌘-` / `⌘0` | 字号缩放（PDF 下为页面缩放） |
| `⌘O` / `⌘⇧O` | 直接打开文件阅读 / 导入到书库 |
| `⌘,` | 设置面板 |
| `⌘⏎` | 原生全屏切换（也可点击顶栏全屏按钮） |
| `Esc` | 逐级关闭弹窗/抽屉/搜索或退出全屏；无弹层时返回书库 |

## 常用构建、测试与打包命令

本机 Cargo 位于 `~/.cargo/bin`（非交互 shell 默认 PATH 不含它），请用仓库自带 Makefile / 脚本（已自动 `export PATH`）。

    # 开发模式运行（直接加载静态 ui/，无需起 Python 服务器）
    make dev

    # 发布构建，生成签名好的 .app
    make build

    # 用 hdiutil 生成拖放式 .dmg（无需 Finder AppleScript 权限，稳定可靠）
    make dmg

    # 全部单元测试与真实格式集成测试（release）
    make test

打包与安装产物：
- 项目内 `.app`：`src-tauri/target/release/bundle/macos/ReadBook Ultra.app`
- DMG：`src-tauri/target/release/bundle/dmg/ReadBook Ultra_1.0.4_x64.dmg`

### 自动化测试说明

- **Rust 测试**（`make test` 或 `cargo test --release`）：覆盖数据库 CRUD 与进度重开持久化、标准 CRC32 向量、合成 DRM MOBI/KFX 与 `encryption.xml` EPUB 拒绝、GBK/UTF-8 TXT 切章、真实样本解析与搜索基准、PDFKit 渲染与搜索坐标。真实样本默认目录为 `$HOME/Documents/Books`（也可通过环境变量 `RB_TEST_BOOKS_DIR` 指定；`RB_TEST_DOCX` 可额外指定 DOCX 测试稿，`RB_TEST_PDF` 指定 37 页中文测试 PDF；不存在的可选样本自动跳过，基础编码/CRC/DRM/SQLite 测试不依赖外部文件）。
- **真实 WKWebView E2E（16 个场景）**：运行 `./scripts/run_e2e.sh` 即可一键执行——脚本先调用 `scripts/make_demo_samples.py` 生成确定性的原创 EPUB/DOCX/GBK TXT/PDF 测试样本，并自动在本机书目录（若存在）寻找可选 AZW3/MOBI 样本通过环境变量 `RB_E2E_EXTRA_PATHS` 注入；覆盖书库、翻页动画、护眼主题、书签持久化、选区高亮、笔记抽屉、搜索、脚注、PDF 渲染、Kindle 真解析、DOCX/GBK、进度恢复、系统字体切换、鼠标滚轮翻页与节流、内嵌窗口控制按钮与最大化/最小化状态同步、弹层 × 与面板外（含 iframe 正文）点击关闭、字体即选即用等场景。随后用隔离的临时数据库目录启动应用，驱动真实界面并输出逐项 PASS/FAIL 报告。应用只有设置了环境变量 `RB_E2E=1` 才会启用测试脚本注入与 `e2e_snapshot` 离屏截图能力；正常双击启动不会执行任何外部脚本。
- **重拍 README 截图**：运行 `./scripts/capture_screenshots.sh`，脚本通过 `scripts/make_showcase_books.py` 生成纯原创几何封面示例书并离屏截取 9 张界面功能图到 `docs/screenshots/`。

## 数据与缓存位置

- **SQLite 数据库（WAL 模式）**：`~/Library/Application Support/com.readbookultra.reader/readbook-ultra.db`（书籍索引、阅读进度、书签、高亮、笔记、页数缓存、全局设置）。
- **转换缓存与封面缩略图**：`~/Library/Caches/com.readbookultra.reader/`（`converted/` 存放压缩转换的内部 EPUB（`conv3-*.epub`，`mimetype` 不压缩、正文 deflate），默认总容量上限 512 MiB、超出按最近最少使用清理，可用 `RB_CONVERT_CACHE_MB` 调整；`covers/` 存放 360×500 JPEG 封面缩略图，`frontend.log` 为前端错误日志）。
- **隐私与本地性**：完全本地离线运行，不上传任何书籍内容或阅读记录，不追踪；引用原文件路径，移除书库记录不删除原文件。

## 性能数据摘要（本机实测，详见 docs/BENCHMARKS.md）

- 非 DRM KF8/AZW3（HUFF/CDIC《地下铁道》）：元数据探测 **0.2 ms**，首次转换并打开 **10.7 ms**，缓存二次打开 **0.2 ms**，书内搜索前 50 条命中 **2.1 ms**。
- 11.4–13.4 MB 大型 MOBI：首开含转换 **~0.95 s**，缓存二开 **0.33–0.41 s**，50 条搜索命中 **~5.8 ms**。
- 8.5 MB 大 TXT（自动切出 2009 章）：首开转换 **2.18 s**，缓存二开 **152 ms**，单章读取 **0.01 ms**，搜索 **1.1 ms**。
- 8.5 MB TXT 之外的标准 EPUB（《地下铁道》）：整书会话打开 **0.6 ms**；18.7 MB 解压 HTML 的巨型单文件 EPUB 自动切为 122 个虚拟小节，打开不到 1 秒。
- 书库静置总 RSS（1.0.1 含 3 个 macOS 系统 WebKit 辅助进程的基准记录，详见基准文档）约 **303 MB**（主 Rust 进程 RSS 约 107 MB）；1.0.4 主可执行文件 **12.92 MiB**、DMG **6.03 MiB**。

## 架构与目录结构

- `src-tauri/src/formats.rs`：魔数/扩展格式识别、DRM 预检、Kindle PalmDB/EXTH 快速探测、MOBI/AZW3/Office/TXT/KFX 转无压缩缓存 EPUB、封面提取与编码识别。
- `src-tauri/src/session.rs`：mmap 后端抽象、虚拟小节切分（>700KB 大 HTML 切片为 ~100KB 小节）、`SourceBodyCache` 源文复用缓存、TOC 映射、多线程并行书内搜索、PDF 会话封装。
- `src-tauri/src/pdf_engine_macos.rs`（macOS PDFKit）与 `src-tauri/src/pdf_engine_pdfium.rs`（Windows PDFium）：专用 `rb-pdfkit-worker` / PDFium 串行工作线程、页面渲染与按字节预算淘汰的 LRU 缓存（默认 128 MiB，可用 `RB_PDF_CACHE_MB` 调整）及 32 页去重预取队列、大纲/页标签/搜索高亮框、密码解锁。
- `src-tauri/src/db.rs` / `cover.rs` / `protocol.rs` / `commands.rs` / `lib.rs`：SQLite WAL 数据层、封面 JPEG 缩略缓存、`rbres://` 与 `rbpdf://` 自定义协议、全部异步 Tauri 命令与 `RunEvent::Opened` 文件关联处理。
- `ui/`：无框架原生 HTML/CSS/JS 前端（`v2-api.js` 桥接与主题、`v2-library.js` 书库、`v2-pager-core.js` 多栏测量、`v2-stage.js` 3D 翻页舞台、`v2-pdf.js` PDF 视图、`v2-marks.js` 书签/高亮/笔记、`v2-controls.js` 设置与工具栏、`v2-reader*.js` 阅读器壳层）。
- `vendor/fumi/`：固定 commit `ef85c2bc…` 内嵌的纯 Rust 解析库（MIT OR Apache-2.0），本地补丁（真实 IEEE CRC32、`dcterms:modified`、标识符后缀、纯路径依赖）与许可证见 `vendor/fumi/PROVENANCE.md` 与 `LICENSE-*`。

## 离线可复现构建与镜像配置

- 项目内 `.cargo/config.toml` **仅对本项目**配置了中科大 USTC crates 稀疏镜像（实测本机直连 `crates.io` 超时停滞，而 USTC 镜像可达 2.8 MB/s）。若在网络直连正常的海外环境构建，删除该文件即可使用官方 crates.io 源；未修改用户全局 `~/.cargo` 配置。
- 所有 Rust git 依赖均避免使用（本机全局 git 配置了失效的 URL 重写代理），纯 Rust EPUB/MOBI/DOCX 解析器已 vendor 到 `vendor/fumi`，`Cargo.lock` 已锁定版本。
- `tauri.conf.json` 设置 `signingIdentity: "-"` 做本地 ad-hoc 签名、关闭 App Sandbox 与 hardened runtime，方便本地直接分发使用；未使用 Apple 开发者证书公证（首次在 Finder 中如被 Gatekeeper 拦截，可右键点“打开”一次即可，本机直接编译/拷贝则直接可运行）。

## 许可与版权说明

- **项目自有代码采用 **MIT OR Apache-2.0** 双许可**，使用时可任选其一。仓库根目录提供完整的 `LICENSE-MIT` 与 `LICENSE-APACHE` 文本（版权人 `Copyright (c) 2026 terrytuqiang`），`Cargo.toml` 与 `package.json` 均已声明 `MIT OR Apache-2.0`，安装器通过 `bundle.licenseFile` 展示 MIT 许可条款并在安装目录附带双许可文本。
- **第三方组件声明随包分发并在软件内可查**：`THIRD_PARTY_LICENSES.txt` 汇总了运行时 Rust 依赖（含 `Unicode-3.0`、`MPL-2.0` 等）、内嵌 `vendor/fumi` 与 Windows PDFium 全部子组件的版权与许可证文本。它随 Windows NSIS 安装包和 macOS `.app` 资源一起分发，也可在软件内通过「设置 → 关于与开源许可」或阅读器「更多 → 关于与开源许可」直接查看。重新生成：`python3 scripts/generate_third_party_notices.py`。
- **许可护栏（cargo-deny）**：根目录 `deny.toml` 配置了宽松许可证白名单（含 `MIT`、`Apache-2.0`、`BSD-*`、`ISC`、`Zlib`、`Unicode-3.0`、`MPL-2.0` 等），明确拒绝 GPL / AGPL / LGPL / SSPL 混入二进制发行，可运行 `cargo deny check licenses` 校验。
- `vendor/fumi` 来自开源项目 fumi（MIT OR Apache-2.0，版权人 kent-tokyo，固定提交与本地修改见 `vendor/fumi/PROVENANCE.md`），完整保留其 `LICENSE-MIT` 与 `LICENSE-APACHE`；`ebook-rs`（MIT，仅非 DRM KFX 解析）、`pulldown-cmark`（MIT，Markdown 解析）、`tauri` / `tauri-plugin-*` / `wry`（Apache-2.0 OR MIT）、`pdfium-render`（MIT OR Apache-2.0）等遵循各自开源协议。
- PDF 引擎：Windows 安装包随附 `pdfium.dll`（来自 `bblanchon/pdfium-binaries`，PDFium 为 BSD-3-Clause 体系）以及完整的 `pdfium-LICENSE.txt` 和 `pdfium-licenses/` 第三方许可目录；macOS 使用系统自带 PDFKit。macOS 的 WKWebView、`textutil` 同样为系统自带框架与工具。
- **外部程序边界与 DRM 声明**：Calibre（GPL-3.0，`ebook-convert`）和 LibreOffice（MPL-2.0）**从不被打包或静态链接进本软件**，仅在用户自行安装时作为独立外部命令行程序调用。本软件绝不破解、绕过或移除任何电子书 DRM。


## 性能与资源占用设计（v1.0.4 优化）

- **轻量内核与体积**：主程序与 PDFium 独立发行，安装后约 27 MB，不捆绑 Chromium；运行时主 Rust 进程私有内存仅约 7–10 MB（界面内存底数主要来自系统 WebView2）。
- **内部转换 EPUB 压缩存储**：TXT / Markdown / MOBI / DOCX 等转换缓存 EPUB 按 EPUB 规范将 `mimetype` 不压缩存储、其余正文条目 deflate 压缩（已压缩图片不重复压缩），相比旧版未压缩缓存体积大幅缩小，读取仍可 mmap 直接映射。
- **有上限的转换缓存**：转换缓存目录默认总容量上限 **512 MiB**（环境变量 `RB_CONVERT_CACHE_MB` 可调，单位 MB），超出按最近最少使用淘汰，并自动清理旧版 `conv2-*` 缓存；只删 `conv2-*.epub` / `conv3-*.epub` 缓存文件，绝不动其他文件。
- **PDF 位图按字节预算缓存**：PDFium 渲染位图缓存不再按固定页数上限无限堆大图，默认按 **128 MiB 字节预算**（环境变量 `RB_PDF_CACHE_MB` 可调，32–1024 MiB）LRU 淘汰，预取队列上限 32 页并去重、跳过已缓存页，内部共享缓冲避免重复分配。
- **更顺滑的冷启动**：窗口初始隐藏，首屏数据就绪并绘制完成后再一次性显示（避免弹出空壳等数秒）；首屏设置与外部打开路径并行请求，双击 `.md` / `.epub` 等文件冷启动时优先进阅读器；保留 4 秒兜底显示避免极端异常下窗口不弹出。
- **许可文本随包读取**：`THIRD_PARTY_LICENSES.txt` 随安装包放在可执行文件旁，软件内查看时按需从磁盘读取，不再把 1 MB 以上全文编进 exe。

