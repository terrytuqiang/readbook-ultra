# ReadBook Ultra 实测性能与验证报告

> 测量时间：2026-12-26 · 机器：MacBook Pro（Intel Core i7-8750H，6 核 12 线程，32 GB 内存），macOS 14.8.9。
> 构建配置：`--release`（`opt-level = 3`、`lto = "thin"`、`codegen-units = 8`、`panic = "unwind"`）。

## 1. 测试总览（最终交付二进制实测）

| 测试层级 | 内容 | 结果 |
|---|---|---|
| Rust 单元测试（release） | SQLite 书签/批注 CRUD 与计数、设置与页数缓存读写、进度持久化跨重开、PDFKit 真实 PDF 渲染 | **4 / 4 通过** |
| Rust 集成测试（release，`src-tauri/tests/integration_formats.rs`） | CRC32 标准向量、合成加密 MOBI/KFX 拒绝、带 `encryption.xml`（含 `enc:` 前缀）EPUB DRM 拒绝、PDFKit 37 页 PDF 渲染/搜索框选坐标、7 本真实书籍解析与搜索基准、SQLite 进度持久化、UTF-8 与 GBK TXT 横排切章 | **7 / 7 通过** |
| 转换缓存 ZIP CRC 校验 | 用 Python 标准库 `zipfile.testzip()` 严格校验软件生成的内部 EPUB 缓存每个条目 CRC32 | **6 / 6 文件全部合法，0 损坏** |
| 真实 WKWebView 端到端测试（`tests/e2e_suite.js`，运行最终 `.app` 二进制） | 13 大场景覆盖书库导入/封面协议/视图切换/搜索过滤、EPUB 分页与 3D 翻页旋转角实测、护眼绿/深色切换与字号重排锚定、书签丝带切换与重开持久化、选区浮条/高亮落库/右侧抽屉笔记保存、书内搜索/脚注气泡、PDF 原版面 `rbpdf://` 渲染/翻页/缩放/搜索坐标框、AZW3(KF8 HUFF/CDIC) 与 MOBI 真解析、DOCX 表格与 GB18030 TXT 渲染、进度落盘与重开恢复 | **15 / 15 通过（0 失败，v1.0.1 新增系统字体与滚轮翻页 2 项用例）** |
| 视觉与产物验证 | WKWebView `takeSnapshot` 离屏实拍 10 张界面与功能图（存于 `docs/screenshots/`），逐张人工检查排版、翻页正反面文字方向、高亮覆盖、主题配色；`codesign --verify --deep` 验证签名；`hdiutil attach -readonly` 挂载 DMG 检查目录结构并卸载 | **全部通过** |

## 2. 后端真实书籍解析与搜索基准（release 测试输出）

> 复现说明：测试样本路径支持通过环境变量 `RB_TEST_BOOKS_DIR`（书籍根目录）、`RB_TEST_PDF`（PDF 测试样本）与 `RB_TEST_DOCX`（可选 DOCX 样本）覆盖，默认读取当前用户 `$HOME/Documents/Books`。WKWebView 端到端测试可直接运行 `./scripts/run_e2e.sh`；本 README 画廊截图均为 `scripts/make_showcase_books.py` 生成的纯原创封面演示书。

> 以下数据直接来自 `cargo test --release` 的真实样本测试打印（测试时机器同时运行系统其他进程）。

| 样本书籍 | 格式与难点 | 元数据/封面探测 | 首次打开（含转换） | 二次打开（命中缓存 mmap） | 单章读取 | 书内搜索 `'的'`（取前 50 条） | 小节数 |
|---|---|---|---|---|---|---|---|
| 地下铁道 `_n.azw3` | **AZW3 / KF8，HUFF-CDIC 压缩** | **0.2 ms** | **10.7 ms** | **0.2 ms** | 0.06 ms | **2.1 ms**（50 命中） | 18 |
| 地下铁道 `_n.epub` | 标准 EPUB | 2.3 ms | 0.6 ms | 0.6 ms | 0.28 ms | 6.3 ms（50 命中） | 19 |
| 《甲壳狂潮》MOBI | MOBI6，11.4 MB，3667 记录 | 1.6 ms | 949 ms（写无压缩缓存） | 413 ms | 6.2 ms | 5.8 ms（50 命中） | 99 |
| 修真聊天群 MOBI | 大型 MOBI，13.4 MB | 5.3 ms | 980 ms | 330 ms | 4.8 ms | 5.7 ms（50 命中） | 107 |
| 刑宋 EPUB | 6.7 MB ZIP，解压 HTML 约 18.7 MB | 195 ms | 696 ms（自动切为 122 个虚拟小节） | ~746 ms | 首次加载源切片后即缓存；后续翻页纯 DOM | 4.5 ms（50 命中） | 122（虚拟切片） |
| 《甲壳狂潮》TXT | 8.5 MB 纯文本，编码识别 + 章节切分 | 5.4 ms | 2176 ms（切出 2009 章并写缓存） | **152 ms** | **0.01 ms** | **1.1 ms**（50 命中） | 2009 |
| 真实 DOCX 手稿 | DOCX 段落/标题/样式 | 0.2 ms | **2.8 ms** | **0.3 ms** | 0.02 ms | —（英文稿无 `'的'`） | 2 |

补充：
- **PDFKit 原版面渲染**：37 页中文对照表 PDF 第 0 页 PNG 渲染清晰、方向正、尺寸精确；搜索 `'朝代'` 返回 5 条命中并带精确页面高亮框坐标。
- **EPUB/MOBI 图片与字体**：EPUB 内嵌图片通过 `rbres://` 协议懒加载，内嵌字体经解密混淆（仅放行标准 IDPF/Adobe 字体混淆）后引用；深色模式不反色插图。

## 3. 前端/IPC 打开耗时（真实 WebView 内计时）

- 冷启动打开样例 EPUB：`RBApp.openBookById` 全链路约 **80 ms**（后端 `open_book` 与首屏挂载合计）；目录跳转 `jumpTo` 约 **12 ms**；返回书库 `backToLibrary` 约 **15 ms**。
- 11.4 MB MOBI 首开（含首次 PalmDOC/KF8 转换缓存生成与首屏 95 页多栏排版测量）端到端约 **1.3 s**，后端纯打开约 **0.84 s**，后续打开命中转换缓存。
- PDF 打开（`open_book`）约 **81 ms**；PDF 页内搜索 IPC 往返约 **46 ms**。
- 注：测试时本机 macOS 屏幕处于锁屏状态，WebKit 对遮挡窗口会暂停 `requestAnimationFrame` 并将 `setTimeout` 限流到 1 Hz（后台计时器节流），因此锁屏自动化中测得的翻页动画墙钟耗时（~1 s）不代表正常解锁前台帧率；前台下动画按 `requestAnimationFrame` 以 380 ms（可调）平滑运行，且我们加入了计时器兜底保证遮挡恢复时动画也能正确收尾。

## 4. 资源占用与体积

- **可执行文件大小**：约 **12.9 MB**（x86_64 Mach-O，stripped）；`.app` 包约 13 MB。
- **安装 DMG 大小**：**5.7 MB**（UDZO zlib-9 压缩），内含 `ReadBook Ultra.app` 与 `/Applications` 快捷方式。
- **内存 RSS 实测（`ps rss` 汇总，包含系统共享框架常驻页）**：
  - 书库静置（含后端会话缓存）时：Rust 主进程 RSS 约 **107 MB**；连同 3 个 macOS 系统级 WKWebView 辅助进程（GPU / WebContent / Networking）合计 RSS 约 **303 MB**。
  - 阅读器加载章节与插图时：主进程 RSS 约 107–240 MB（随 PDFKit 字体缓存与内嵌图像变化），连同系统 WebKit 辅助进程合计约 **300–460 MB**。
  - 注：WKWebView 的 WebContent/GPU/Networking 进程是 macOS 系统共享架构进程（非捆绑 Chromium）。对比参考为 Clearview 公开差评中“内存占用上 GB”的用户痛点描述（非同一工况对照测量），本项目通过封面缩略 JPEG、4 线程受限导入、mmap 零拷贝、最多 2 份大源文缓存、章节 LRU 上限 8 与页图 LRU 上限 48 严格控制内存。

## 5. 开发过程中通过实测发现并修复的关键问题（质量保障记录）

1. **PDFKit 渲染缓存自死锁**：`if let Some(c) = cache.lock().get(...)` 临时 MutexGuard 在 `else` 分支未释放导致缓存未命中时重复加锁自死锁 —— 改为块作用域先取后锁，PDF 测试由超时失败变为 2.7 s 全部通过。
2. **超大 HTML 重复解压 O(N×M)**：122 个切片的超大 EPUB 在生成标签和每次读取/搜索时反复整文件解压 deflate —— 改为切片时一次计算标题标签 + 最多 2 份 `Arc<String>` 源文缓存共享给读取与多线程搜索，后端搜索降到毫秒级。
3. **iframe `sandbox` 阻断正文事件**：`sandbox="allow-same-origin"`（无 `allow-scripts`）导致 WebKit 屏蔽 iframe 内 JS 事件监听器，选区高亮与脚注点击全部失效 —— 移除 `sandbox` 属性（安全由后端严格 HTML 清洗：去 `<script>`/事件属性/`javascript:`/外链 + CSP `script-src 'self'` + 链接点击统一 `preventDefault` 共同保障），实测监听器与脚注气泡、选区工具条全部恢复。
4. **按钮原生 Aqua 外观与主题串色**：`<button>` 默认 `-webkit-appearance:auto` 在系统外观下绘制灰色原生边框 —— 统一 `appearance:none` 与 `color-scheme` 后，浅色/护眼/深色主题按钮均完全自定义渲染。
5. **3D 翻页纸背文字镜像与空白**：WebKit 对共面 3D 正反面处理依赖 `backface-visibility` 易串面 —— 改为在翻页循环、起始帧和 1:1 折角拖拽中根据精确旋转角（`> -90°` 与 `≤ -90°`）显式切换正反面 `display/visibility`，背面装入对侧章节内容与正确偏移，翻页前后两面文字均正向清晰。
6. **高亮伪元素在离屏/复杂多栏下不稳定**：改用页面裁剪容器 `.rb-clip` 内的绝对定位高亮矩形层（`range.getClientRects()` 计算、裁剪区外剔除、`pointer-events:none`、随页码位置刷新），**完全不改动正文 DOM 节点、不改变分页**，任何环境都稳定着色且文字清晰可读。
7. **防误读**:无 DRM 破解功能；`encryption.xml`（兼容 `enc:` 命名空间前缀）与 Kindle `DRMION`/`bcDRMScheme`/MOBI DRM 记录预检拒绝并返回 `[DRM]` 分类错误码供前端展示合法引导。


## 6. v1.0.1 功能回归记录

- **系统字体**：通过 CoreText `CTFontManagerCopyAvailableFontFamilyNames` 读取系统已安装字体族（本机实测去重后 **247 款**，过滤隐藏点开头字体与 Emoji，优先排列中文字体族并缓存）。`pager-core.fontStackOf` 统一供初始样式与 `stage.applySettings` 使用，避免运行时样式回退旧字体；切换系统字体后重排签名触发 `relayoutPage` 并按字符偏移锚定页码，实测切至 `Kaiti SC` 后正文 `computed font-family` 为 `"Kaiti SC", ...` 且原有高亮位置不漂移。
- **鼠标滚轮翻页**：在内嵌正文 `contentDocument` 与外层舞台同时绑定 `{ passive: false }` 滚轮监听（修复原先只在外层监听且只处理横向 `deltaX` 导致正文滚轮无效的问题）。采用 50px 累积阈值、200ms 手势间隔重置与 480ms 翻页冷却抑制触控板惯性连翻；连续滚动模式、侧栏/弹窗滚轮、`Ctrl`/`⌘`+滚轮均不拦截。E2E 实测：单次向下滚 120px 由 `{sec:2,page:0}` 翻到 `{sec:2,page:1}`，同拍连发 8 次滚轮最多只前进约 1 页，向上滚 120px 精确回到 `{sec:2,page:1}`。
