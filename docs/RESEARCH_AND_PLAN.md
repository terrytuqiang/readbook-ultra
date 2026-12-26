# ReadBook Ultra — 竞品调研、产品规划与技术架构方案

> 编写日期：2026-12-26（在编写任何业务代码之前完成）
> 目标平台：macOS（本机 Intel x86_64，macOS 14.8.9，32GB 内存；代码尽量保留跨平台可移植层）
> 产品口号：**为阅读而生，而非为管理而生 —— 秒开、轻盈、护眼、有翻书的手感。**

---

## 1. 本机现状与旧项目问题诊断

本机已有一套旧项目 `~/Documents/readbook`（Tauri 2 + SQLx），经只读审查发现它并不能满足需求：
- **MOBI 是假解析**：`src/parser/mobi.rs` 虽然依赖了 `mobi` crate，代码却完全没调用，而是直接 `fs::read` 二进制文件 → `from_utf8_lossy` → 手删 `<...>` 标签，真实 `.mobi/.azw3` 会满屏乱码。
- **PDF 只抽纯文本**：`src/parser/pdf.rs` 用 `pdf-extract` 抽文本后按 3000 字符硬切块，`total_pages` 写死为 0，目录恒为空，不渲染 PDF 原始版面。
- **EPUB 丢失排版**：`html2text` 转纯文本再按 2000 字符硬切，图片、表格、粗斜体、CSS 全丢；`extract_text` 循环未先重置游标，读完一遍后再次提取会漏章。
- **沙盒与后台进程隐患**：生产包开启 App Sandbox，且 dev 配置通过 Python `http.server` 后台起服务不清理；打包产物里没有任何 PDF 渲染引擎。

本机环境（已实测）：
- `rustc 1.93.1` / `cargo 1.93.1`（位于 `~/.cargo/bin`，非交互 shell 默认 PATH 不含它，脚本中必须 `export PATH="$HOME/.cargo/bin:$PATH"`）。
- `cargo-tauri 2.10.1` 已安装；`node v22.22.0` / `npm 10.9.4` / `pnpm 10.30.3`。
- 仅安装 Xcode Command Line Tools 16.2（无完整 Xcode.app），自带 clang 16 与 macOS 15.2 SDK、`iconutil`、`sips`、`textutil`、`swift`。
- **无 PDFium**（夸克网盘内置 dylib 不导出标准 `FPDF_*` C ABI，不可用）；**无 Calibre**；机器上装有 Amazon Kindle、Foxit PDF Reader。
- `git config` 中存在全局 `url.insteadOf` 把 GitHub URL 重写到第三方代理且 TLS 握手失败，因此**不使用 `git = ...` Cargo 依赖**，改用本地 `vendor/` 路径依赖，构建确定且可离线复现。
- 本机有丰富的真实测试书籍：`~/Documents/Books` 下有 EPUB（含单文件超大章节 18.7MB 解压体积的《刑宋》）、纯 KF8/HUFF-CDIC 压缩的 `.azw3`（《地下铁道》）、多个 MOBI6 大书（11–16MB），以及 PDF（37 页地图集）、GBK/UTF-8 TXT；`~/Documents/Impact_Manuscript_2026-08-01_22-20.docx` 可用于真实 DOCX 测试。

---

## 2. 高分/高口碑电子书阅读器界面与功能调研

调研口径说明：不编造精确评分。macOS App Store 不少阅读器（Clearview、BookReader）显示“评分数量不足”或仅有评论原文；Kindle App ID `302584613` 的 iTunes Lookup 返回约 4.86 / 591.8 万条，但混入海量 iOS 评价，不能当 Mac 口碑。我们同时参考官方手册、官网功能表、GitHub issue/changelog、App Store 评论原文、Impress Watch 等媒体报道，并下载查看了 Clearview、Clearview X、BookReader、OmniReader 与 Foliate 的实际界面截图。

### 2.1 横向对比摘要

| 软件 | 平台 / 体量 | 界面布局与交互亮点 | 值得借鉴 | 用户差评痛点（我们要避开） |
|---|---|---|---|---|
| **Apple Books** | macOS 原生 | 左栏（书库/收藏集/待读/已读完）+ 封面网格/列表；阅读时指针移到顶部才浮现工具栏；`⌘D` 书签、`⌘F` 搜索；Original/Paper/夜间主题，脚注弹窗，页底“返回” | 原生融合标题栏、沉浸式自动隐藏 chrome、纸张主题、一键书签 | Mac 导入 PDF 交给“预览”而非内置读；不支持 AZW/MOBI；首页混入商城推荐；大库 iCloud beachball；无竖向连续滚动 |
| **Clearview / Clearview X** | Mac 商业（官方包仅 6.9MB / 2.1MB），美区 $9.99；多数地区评分不足 | 多标签单窗口（书架与多本书标签共存）；左侧栏放文件夹/收藏集/颜色标签；封面网格 + 顶部居中分段控件；翻页×单双栏四布局，批注自动入库 | Clearview X 的现代浅色侧栏+大封面网格+顶部居中视图切换非常干净 | 老用户报批注/书签容器随年限膨胀，启动慢、内存超过 3GB 甚至卡死，清容器则丢书签；最近阅读开 PDF 闪退；笔记弹框遮字不可移动 |
| **BookReader (Mac)** | Mac 商业 $9.99，包约 9.3MB | 拟物书架+自然双页+仿真翻页动画+可开关翻页音效，边距/字体/行距自由调 | 用户明确好评“边距可调（Apple Books 做不到）”、双页与翻页质感 | 评论镜像报一次导入 1–2 本书内存飙到约 46GB；退出后不记得上次读到哪（丢进度）；PDF 旧版跳预览/崩溃 |
| **Kindle for Mac / PC** | 官方 Mac 包约 229MB（新版跨平台/Electron 化），聚合分 4.855（混 iOS） | 顶栏悬停（返回、目录、搜索、Aa、全屏），选字出高亮浮条，百分比与章末剩余时间 | 剩余阅读时间提示、暗色模式、进度百分比直观 | 强绑账号与 DRM，本地 EPUB 必须上传云端转换；新版被多国评论批跳页等数秒、响应慢；两步高亮选色被骂；2026 新 Win11 版 Microsoft Store 一度跌至 1.7 星（Impress Watch） |
| **Thorium Reader** | Win/Mac/Linux，Electron + Readium | Bookshelf 网格/列表；Reader 顶栏（返回、i、书签、Aa、Navigation、全屏）；Aa 弹层分 Theme/Text/Display/Spacing 四组；侧栏 TOC/书签/批注/搜索 | 排版控制维度最细（字体/行距/段距/字距/边距独立滑块、阅读障碍字体）、无障碍标杆 | Electron 体积内存大、多窗更吃资源；大 PDF 崩溃或极慢且承认 PDF 不能重排；无仿真翻页 |
| **SumatraPDF** | Windows 主力（轻量标杆），Mac 移植版新写 UI | 多标签、精简可定制工具栏、左栏 TOC/缩略图/Favorites 切换、`Ctrl+K` 命令面板、`F11` 全屏与 `F5` 演示 | 秒开低内存、无广告无账号、PDF 单页/对开/书籍版/连续滚动、smart 主题（**只改字与底色，图片保持原色**）、收藏记录页内偏移 | 无封面书库（仅历史/收藏）；无翻页动画；EPUB/MOBI 排版自定义基础；EPUB 高亮按矩形存导致重排漂移（issue #6523） |
| **Okular** | Win/Linux，macOS 仅未测试 nightly | 左栏多图标页签（目录/缩略图/书签/批注/附件）复用同一侧栏；单页/对开/Overview/连续；书签记录页内精确位置且一页可多个 | 侧栏页签复用（我们的目录/书签/笔记/搜索共用一个左抽屉）、页内精确定位、位置前进后退历史 | KDE/Qt 非原生；浏览/选字/点链接需切鼠标工具，繁琐；macOS 体验非一等公民 |
| **KOReader** | 墨水屏设备为主；桌面仅 Linux 正式，macOS 仅开发者 emulator | 阅读时无窗口 chrome，顶部/底部呼出菜单；分段渲染（先排当前章让设置即时预览，后台再排全书）；书签丝带；可配状态栏 | **分段渲染即时预览排版**、书签丝带、状态栏信息密度；专注阅读无干扰 | 菜单深、设置难找；为墨水屏刻意无动画；不是原生 Mac 应用 |
| **Foliate** | Linux GTK4，被 OMG! Ubuntu 称 “The Best eBook Reader for Linux” | 书库与阅读统一单窗口；阅读侧栏顶部放当前书封面+书名+作者，下方 TOC，底部 Contents / Annotations / Bookmarks 分段切换；加书签后页面右上角显示丝带；自动隐藏窗控；带章节刻度的进度滑块（拖动实时预览）；分页/滚动 `Ctrl+M` | 我们重点参考的**阅读侧栏结构**（书信息头 + TOC + 底部分段页签）、页角书签丝带、进度滑块刻度、重排后锚定原位置不闪屏 | 曾有断栏/双页变三页 bug（#1744/#1685）；深色 invert 把插图一起反色；主题只改正文不改窗框 |
| **Calibre** | Win/Mac/Linux，免费开源 | 管理台：顶密集按钮栏+左 Tag browser+中书单+右详情；阅读器是独立进程/窗口，动画可选手动触发滑动/覆盖/淡入/卷曲 | 翻页动画五档与时长、页眉页脚（剩余时间/章节/位置）、写回书签 | Qt 界面臃肿不像 Mac；强制复制文件占双份空间；极端大库报数分钟启动与巨额内存；书库与阅读双窗重 |
| **Readwise Reader / 其他（Readest、Yomu、OmniReader）** | Readwise 云订阅；Readest 美区 4.50（235 评）、Yomu 4.76（1670 评，跨 iOS/Mac） | Readwise 三栏邮件式；OmniReader 顶栏直接排布目录/前进后退/缩放/书签/样式/主题图标，左栏树状 TOC | 最近阅读优先、简洁工具条图标顺序、高亮一步完成 | Readwise 贵且强绑云与账号、离线弱、首屏慢 |

### 2.2 可核查主要来源 URL（节选）
- Apple Books 官方手册：https://support.apple.com/guide/books/welcome/mac 、https://support.apple.com/guide/books/import-books-audiobooks-or-pdfs-ibkseed72068/7.0/mac/15.0 、https://support.apple.com/guide/books/keyboard-shortcuts-and-gestures-ibk0a716cf4-9a70-485b-9835-72e3c7ed6c29/7.0/mac/15.0
- Clearview App Store（描述与评论）：https://apps.apple.com/us/app/clearview/id557090104?mt=12&see-all=reviews&platform=mac ，Clearview X：https://apps.apple.com/cn/app/clearview-x/id1557106464 ，API：https://itunes.apple.com/lookup?id=557090104&country=us&entity=macSoftware
- BookReader App Store：https://apps.apple.com/us/app/bookreader/id448943039?mt=12&see-all=reviews&platform=mac ，评论镜像：https://appranks.app/app/bookreader-448943039
- Thorium Desktop Reading 官方支持文档：https://support.thoriumreader.com/hc/en-us/articles/26749951794460-Reading-Desktop ，大 PDF issue：https://github.com/edrlab/thorium-reader/issues/3390 、#4207
- SumatraPDF 官网与文档：https://www.sumatrapdfreader.org/free-pdf-reader 、https://www.sumatrapdfreader.org/docs/Viewing-modes 、https://www.sumatrapdfreader.org/docs/Customize-theme-colors 、https://github.com/sumatrapdfreader/sumatrapdf/issues/6523
- Okular 文档：https://docs.kde.org/stable_kf6/en/okular/okular/navigating.html 、https://docs.kde.org/stable_kf6/en/okular/okular/bookmark-management.html 、https://okular.kde.org/download/
- KOReader 用户指南与 README：https://koreader.rocks/user_guide/zh_Hans.html 、https://raw.githubusercontent.com/koreader/koreader/master/README.md
- Foliate 官网、FAQ、Release notes：https://johnfactotum.github.io/foliate/ 、https://github.com/johnfactotum/foliate/blob/gtk4/docs/faq.md 、https://github.com/johnfactotum/foliate/releases/tag/3.0.0 、https://www.omgubuntu.co.uk/2019/05/foliate-ebook-reader-linux
- Calibre 手册：https://manual.calibre-ebook.com/viewer.html 、https://manual.calibre-ebook.com/gui.html
- Kindle 官方支持格式（AZW3/AZW/TXT/PDF/MOBI 无 DRM/PRC 原生，其余走转换）：https://www.amazon.com/Amazon-Kindle/dp/B0CNVCQZG1 ，Win11 版舆情：https://internet.watch.impress.co.jp/docs/yajiuma/2117404.html
- Amazon Kindle 格式转换表（同上官方页面列出的原生/转换格式）。

---

## 3. 产品定位与功能优先级

**一句话定位**：本地优先、零账号零广告零商城、单窗口原生融合外观的极速阅读器。书库负责“找书和继续读”，阅读器负责“没有任何打扰地读下去”。

### P0（必须做好、做到可验证）
1. **极速加载与低占用**
   - Tauri 2 使用系统 WKWebView（不捆绑 Chromium），Rust 原生后端，前端无框架原生 ES 模块（无 React/Vue 运行时）。
   - EPUB 只解析 OPF/目录/ZIP 中央目录，正文与图片**按需懒读取**；mmap 映射原书/缓存文件，减少常驻内存。
   - MOBI/AZW/AZW3 用纯 Rust 解析 PalmDOC 与 HUFF/CDIC、KF8 SKEL/FRAG/FDST 重建，首次转换为带合法 CRC32 的无压缩内部 EPUB 缓存到磁盘；**第二次打开直接 mmap 缓存，毫秒级**且只读当前章。
   - 封面统一缩略为最大 360×500 JPEG（质量 82）缓存，绝不让书库网格一次加载几十张原尺寸 10MB 大图。
   - PDF 使用 macOS 原生 PDFKit 渲染（无第三方 dylib），专用串行渲染线程 + 有界 LRU 缓存 + 邻页预取，自定义 URI 协议返回 PNG 二进制流，不走 base64 IPC。
2. **多格式真解析**
   - 直接支持：EPUB 2/3（OPF/NAV/NCX、字体解混淆、固定版式与 RTL 元数据）、PDF（原版渲染、大纲、页码标签、页内搜索与缩放）、TXT（BOM/UTF-8/GB18030/Big5/Shift-JIS 等自动编码 + 智能章节与硬换行合并，默认横排）、DOCX（标题/列表/表格/图片/脚注/尾注/ruby）、MOBI / PRC / AZW / AZW3 / KF8。
   - 额外赠送：ODT、RTF、FB2（实验）、Markdown、HTML；旧版 `.doc` 通过 macOS 自带 `/usr/bin/textutil` 先转 RTF 再走内置解析器，无需安装 Office。
   - **Kindle 兼容边界（对用户诚实透明）**：
     - `.mobi` / `.prc` / `.azw` / `.azw3`（无 DRM，含 PalmDOC、HUFF/CDIC、KF8 与 MOBI6+KF8 双格式合体书）原生直接读。
     - 单体非 DRM `.kfx`（`CONT` 容器）：集成 MIT 许可的 `ebook-rs` KFX Ion 解析器尽力解析并转为内部 EPUB；若用户自行安装了 Calibre，还提供“用本机 Calibre 转换”可选兜底按钮（调外部 `ebook-convert`，不捆绑 GPL 代码、不做 DRM 解密、带超时与缓存）。
     - **带 DRM 的 Kindle 书**（MOBI `encryption != 0`、KFX `DRMION`/voucher、EPUB 非字体加密）以及 `.kfx-zip`/分片目录：明确弹窗提示“受 DRM 保护”，说明为什么（保护版权与法律合规），并引导用户在 Kindle 设备/应用阅读，或在拥有合法权利且移除 DRM 后导入、或用官方 Send to Kindle/Calibre 流程处理非保护文件。**绝不内置破解 DRM**。
3. **翻页与排版手感**
   - 五种动画：**仿真卷曲（3D 纸张正反面+动态书脊阴影+高光）**、滑动、覆盖、淡入、无动画；时长可调（默认 380ms 轻快）。
   - 交互：左右方向键、Space/Shift+Space、PgUp/PgDn、点击左右页边、触控板双指横滑、底部右下角折角拖拽跟手（1:1 跟手旋转，松手超过阈值完成翻页否则回弹）；跳转目录/书签/进度条默认不播翻页动画防眩晕。
   - 布局：分页单栏 / 双栏对开（可选封面单起）、连续滚动一键切换（`⌃⌘M`）；支持横排/竖排切换、两端对齐、首行缩进开关。
   - 分段分页与渐进全书页数：当前章立即精确分页（CSS 多列测量），邻章空闲预排，全书页数在后台闲时逐步测量并缓存到 SQLite（按排版参数哈希失效）；**调字号/窗口大小后按字符偏移锚定原段落不跳页**（避免 Foliate #1744 类跳位）。
4. **护眼体系**
   - 预设主题：纸白、暖纸（Sepia）、豆绿护眼、奶油杏、静灰 Paper、夜间墨灰、纯黑 OLED、跟随系统自动深色。
   - 深色只改字色与底色，**插图/照片/PDF 不暴力反色**（避免 Foliate 深色反色污染插图）；提供可选夜间图片微降亮度滑块。
   - 暖色温滤光（蓝光减少）强度滑块（0–60%，叠加柔和暖色 `mix-blend-mode: multiply`，绝不影响文字锐利度）、软件亮度遮光罩（0–40%）、20-20-20 护眼休息提醒开关与间隔（非模态提示）。
   - 字体（自动检测本机已装中文字体：宋体/苹方/楷体/黑体/圆体/Georgia/Palatino 等 + 书内嵌字体开关）、字号、行距、段距、字距、页边距/版心宽度、字重；阅读主题改变时书库/抽屉 UI 同步协调配色（不学 Foliate #1597 只改正文）。
5. **书签与批注（永不丢）**
   - 页角书签丝带（点击丝带可移除）+ 顶栏书签实心/空心按钮 + `⌘D` 一键切换，无二级菜单。
   - 书签记录 `{sectionIndex, charOffset, pageIndex, quote, prefix/suffix, locatorJson}`；PDF 记录页码+页内归一化位置；重排后按 charOffset/quote 精确定位（避免 Sumatra 矩形漂移）。
   - 选中文字立即弹出**单行扁平浮条**：4 色高亮（记忆上次颜色，一键上色）、下划线、笔记、复制；**笔记在右侧抽屉编辑，绝不在正文弹不可移动遮挡框**（Clearview 教训）。
   - 阅读进度每次翻页立即进入串行写入队列落盘 SQLite（WAL 模式），窗口关闭与退出前 flush，保证异常退出也不丢进度（BookReader 教训）。
   - 跳转历史栈（`⌘[` 返回、`⌘]` 前进）：跳目录/书签/搜索/脚注后可一键返回原位。
6. **搜索与书库**
   - 书内搜索 `⌘F`（立即聚焦输入框，避免 Kindle `Cmd+F` 不聚焦差评）：显示前后文片段、命中计数、上一个/下一个（`⌘G` / `⇧⌘G`），PDF 搜索额外在页面上画高亮框。
   - 书库：左栏（继续阅读、全部、最近、收藏、未读/已读完、格式筛选、标签、全局书签）、自适应封面网格与列表切换、排序（最近阅读/添加时间/标题/作者）、即时前端筛选（零 IPC 延迟）、支持双击/回车打开、右键菜单、元数据编辑、**引用原路径不复制文件**、移除记录不删原文件。
   - 导入：原生文件多选对话框、选择文件夹递归扫描、Finder 拖拽文件/文件夹进窗口（Tauri drag-drop 事件给真实路径）、macOS Finder“打开方式”双击文件（Tauri `RunEvent::Opened` 与 `fileAssociations`）。后台受限并发解析 + 事务批量入库 + `import-progress` 事件，避免 BookReader 式内存爆炸。

### P1（本次尽量实现/打好接口）
- 脚注/尾注弹窗（点击 `epub:type=noteref` 或指向 `<aside epub:type=footnote>` 的链接时浮出卡片，不打断阅读）。
- PDF 单页/对开/连续滚动、适应页面/适应宽度/自定义缩放（`⌘+`/`⌘-`/`⌘0`/`⌘2`）、Ctrl+滚轮缩放、缩略图侧栏、裁白边。
- 高亮/笔记/书签跨书汇总、按颜色筛选、导出 Markdown / JSON 备份。
- 命令面板式快捷操作（保留核心快捷键，完整快捷键速查面板）。

### 明确不做
强制登录、云订阅墙、书城内嵌推荐广告、捆绑破解 DRM、重型 PDF 表单编辑、为 P2 功能拖慢冷启动。

---

## 4. 界面设计定稿（融合 Foliate 阅读侧栏 + Clearview X 书库 + Apple Books 原生融合标题栏）

视觉风格：现代 macOS 原生毛玻璃（`backdrop-filter: blur(24px) saturate(140%)`）与暖纸质感结合。品牌主色为**琥珀铜 `#B86B35`**（书签丝带、进度条、选中态），辅以低饱和鼠尾草绿作护眼提示。圆角克制（卡片 12px、按钮 8px、弹层 14px），细边框 `rgba(0,0,0,0.07)`，柔和多层阴影。使用 SF Pro / -apple-system 中文苹方界面字体，正文默认衬线（中文宋体/思源宋体优先回退，西文 Palatino/Georgia）。

### 4.1 书库线框
```text
┌──────────────────────────────────────────────────────────────────────┐
│ ● ● ●  ReadBook Ultra      [≡]     [ 🔍 搜索书名 / 作者 / 标签… ]   [▦|☰] [＋ 导入 ▾] │ ← Overlay 融合标题栏（左留 78px 给红黄绿灯）
├───────────────┬──────────────────────────────────────────────────────┤
│ 书库          │  继续阅读                                            │
│  ◉ 全部书籍 N │  ┌────────────── 横向最近阅读大卡（封面+书名+进度条+继续阅读按钮） ──────────┐ │
│  ◷ 最近阅读   │  └──────────────────────────────────────────────────┘ │
│  ★ 我的收藏   │  全部书籍  (当前排序: 最近阅读 ▾)                          │
│  ✓ 已读完     │  ┌─────┐  ┌─────┐  ┌─────┐  ┌─────┐  ┌─────┐              │
│  ⌑ 全部书签   │  │封面 │  │封面 │  │封面 │  │封面 │  │封面 │  ...        │
│ ──────────── │  │     │  │     │  │     │  │     │  │     │              │
│ 格式          │  └─────┘  └─────┘  └─────┘  └─────┘  └─────┘              │
│  EPUB · PDF  │  书名（2 行截断）  作者  [EPUB] 细进度条                 │
│  MOBI · AZW3 │                                                      │
│ ──────────── │  拖放书籍或文件夹到此处即可导入（引用原文件，不复制）      │
│ 标签 (动态)   │                                                      │
│ 底部：+导入文件夹│                                                    │
└───────────────┴──────────────────────────────────────────────────────┘
```
- 无封面书：后端生成专属 SVG 书封（按标题哈希的雅致配色 + 竖排/横排书名排版 + 作者 + 细线框），比灰底占位符漂亮且体积极小。
- 空书库引导：展示 3 张示例格式卡片与醒目的「导入书籍」「打开文件直接读」「选择文件夹」三个按钮。

### 4.2 阅读器线框（默认无干扰，鼠标移动或悬停顶部显示顶栏；`Esc` 切换控件）
```text
┌──────────────────────────────────────────────────────────────────────┐
│ ● ● ●  [← 书库]   《书名》 · 当前章                  [搜索][Aa][护眼][🔖][⛶] │ ← 顶栏（静止 1.8s 可自动淡出）
├──────────────┬───────────────────────────────────────────────────────┤
│ 左侧导航抽屉  │  页眉淡字：当前章节标题                        ◢书签丝带 │
│ (默认收起,    │                                                       │
│  可固定停靠)  │        ‹                                        ›    │
│ ┌──────────┐ │     ╭──────────────────────────────────────╮           │
│ │封面|书名|作者│ │     │  纸张感书页（带细腻纹理与两侧书脊阴影） │           │
│ ├──────────┤ │     │  正文排版 / PDF 原版面（支持单页/双页）  │           │
│ │目录│缩略图│ │     ╰──────────────────────────────────────╯           │
│ ├──────────┤ │     （右下角折角可拖，翻页时 3D 叶子掀起）               │
│ │  ▸ 第一章  │ │                                                       │
│ │  ▾ 第二章● │ │                                                       │
│ ├──────────┤ │                                                       │
│ │目录│书签│批注│检索│ 底部浮条： ‹  [─────●───────]  12.4%  · 本章剩 8 分钟  › │
│ └──────────┘ │  （搜索模式弹出搜索条：输入框 [3/48] ↑ ↓ ×）              │
└──────────────┴───────────────────────────────────────────────────────┘
右侧抽屉（默认收起，用于编辑笔记、显示批注列表或详细护眼参数，不遮挡正文）：
  笔记编辑框（可移动侧边固定） / 全部书签与批注列表（颜色筛选、点击跳转、导出 MD/JSON）
```

### 4.3 关键快捷键
- `←` / `→`、`Space` / `Shift+Space`、`PgUp` / `PgDn`：翻页（RTL 书自动反转左右方向）
- `⌘D`：切换当前页书签；`⌘T`：目录抽屉；`⇧⌘T`：缩略图；`⇧⌘B`：书签列表；`⇧⌘N`：批注侧栏
- `⌘F`：书内搜索；`⌘G` / `⇧⌘G`：下一处 / 上一处搜索结果
- `⌘[` / `⌘]`：跳转历史后退 / 前进；`⌃⌘M`：分页 / 连续滚动切换
- `⌘+` / `⌘-` / `⌘0`：文字字号缩放（PDF 下为页面缩放）
- `⌘O`：打开文件；`⌘⇧O`：导入到书库；`⌘,`：阅读与护眼设置；`⌘⏎` 或 `⌃⌘F`：原生全屏；`Esc`：关弹层/隐藏控件或退出全屏（全屏时再按）

---

## 5. 技术架构方案

### 5.1 总体分层
```text
WKWebView 原生 ES 模块 UI (ui/)
  ├─ library.js  书库网格/列表/筛选/导入/右键/元数据/全局书签/设置
  └─ reader.js + pager.js  分页测量/3D翻页与拖拽/滚动/双页/PDF/书签/高亮/搜索/快捷键
         │ Tauri IPC (invoke JSON，仅传当前章 HTML 与命令参数，绝不传整本书)
         │ 自定义二进制流协议 rbres:// 与 rbpdf://（图片/字体/CSS/PDF页 PNG，带 CORS 与 Cache-Control）
Rust 后端 (src-tauri/src/)
  ├─ session.rs     OpenSession 管理（LRU ≤ 4 本打开会话）、懒加载章节、HTML/CSS 清洗与 URL 重写、LRU 章节缓存
  ├─ formats/       统一内部模型 = EPUB3 Spine/OPF/资源 或 PDF 固定页
  │   ├─ EPUB       fumi-epub（mmap 原文件；只读 OPF/NAV/NCX；按需解压章节；IDPF/Adobe 字体解混淆；DRM 预检）
  │   ├─ Kindle     .mobi/.prc/.azw/.azw3 → fumi-mobi（PalmDOC+HUFF/CDIC+KF8 SKEL/FRAG/FDST）→ 磁盘 EPUB 缓存 → mmap
  │   │            .kfx（非 DRM 单体 CONT）→ ebook-rs KfxBook → EPUB；可选调用用户自装 Calibre ebook-convert 兜底
  │   ├─ Office     .docx/.odt/.rtf → fumi-office → 磁盘 EPUB 缓存 → mmap；.doc → macOS textutil 转 RTF → 同上
  │   └─ TXT/MD/HTML encoding_rs + chardetng 解码 → fumi-text 智能断章/硬换行合并 → 强制横排 Package → 缓存 EPUB
  ├─ pdf_engine.rs  macOS PDFKit (objc2-pdf-kit)：专用线程持有 PDFDocument，页数/页码标签/大纲/搜索/密码解锁/PNG 渲染+LRU+预取
  ├─ db.rs          rusqlite（WAL）书籍、进度、书签/高亮/笔记统一 annotations 表、JSON 设置、分页页数缓存
  └─ cover.rs       image crate 缩放编码 360×500 JPEG 封面缓存；无封面生成精致 SVG 书封
```

### 5.2 为什么选 PDFKit 而不是 PDFium / MuPDF
- 本机是 Intel Mac、无 PDFium 库（夸克那个 dylib 不导出标准 C API），引入 `pdfium-render` 还要额外下载签名打包 6MB+ 动态库并处理 rpath/hardened runtime 公证问题。
- PDFKit 是 macOS 系统框架：零额外打包体积、对中文 CJK 字体与复杂排版兼容性最好、自带大纲 `PDFOutline`、页码标签 `page.label`、文本与选区坐标搜索、密码解锁 `unlockWithPassword`、封面缩略渲染；无 MuPDF AGPL 许可负担。
- 不把原生 `PDFView` 叠到 WKWebView 上（层级/裁剪/全屏坐标同步容易出问题），而是把 `PDFPage` 渲染成 PNG 通过 `rbpdf://` 提供给 `<img>` 与翻页层，拥有与电子书完全一致的翻页动画、书签丝带与主题体验。ObjC 对象严格放在专用串行工作线程与 `autoreleasepool` 内。

### 5.3 为什么组合 vendored fumi + 受控 ebook-rs（KFX）
- `fumi`（commit `ef85c2bc…`，MIT OR Apache-2.0）的解析器全部纯 Rust、`#![forbid(unsafe_code)]`、依赖极少（`quick-xml` + `miniz_oxide`）。其 `fumi-mobi` 正确实现了 KF8 SKEL/FRAG 碎片重建、`kindle:pos`/`embed`/`flow` 重写、HUFF/CDIC、内嵌字体 XOR 去混淆+zlib 解压、NCX TOC 与 MOBI6 `filepos`/`recindex` 处理——本机《地下铁道》纯 KF8 + HUFF/CDIC 样本头结构已逐项核对吻合。
- 已核实上游两个坑并在 vendor 层修补/绕开：
  1. `fumi-core::epub::write` 的 `write_stored` 原先 CRC 全写 0 且无 `dcterms:modified` → 已打补丁计算标准 IEEE CRC-32 并写入 `dcterms:modified`（不压缩保持极速 mmap 零拷贝，内部缓存不受 CPU 压缩开销）；转换器硬编码 identifier 的问题在我们的包装层改写为每书确定性唯一标识。
  2. `fumi-text` 对中文 `parse_plain` 的 `to_package()` 硬编码 `writing-mode: vertical-rl` + `rtl` → 我们在外层取公开 `PlainBook` 字段自行组装横排 CSS 的 `Package`（保留用户一键切竖排的能力），同时处理非 UTF-8 编码解码。
  3. `fumi-epub` 只把 `encryption.xml` 用于字体解混淆 → 我们增加严格 DRM 预检：解析 `META-INF/encryption.xml`，凡是非 IDPF/Adobe 字体混淆算法或加密对象为非字体资源（XHTML/OPF/图片）一律拒绝并提示 DRM；ZIP entry 加密标志位也会拦截。
- `.kfx` 单体非 DRM 支持选用 crates.io 上 MIT 许可的 `ebook-rs 0.23.1`（`default-features = false`，关闭 server/mcp/opds/pdf/uniffi 等默认重功能），仅调用 `KfxBook::parse` 和 `Book::export_epub3_bytes`，调用前自行检查 `DRMION` magic（`EA 44 52 4D 49 4F 4E EE`）、`$DRM`/`voucher` 等特征；任何 DRM 迹象立即明确拒绝。

### 5.4 HTML 清洗与资源协议安全/速度设计
- 在 Rust 后端对每个章节做一次性快速流式标签清洗：移除 `<script>`（连同内容）、`<iframe>/<object>/<embed>/<applet>`、表单提交、`meta http-equiv=refresh`、`on*` 事件属性、`javascript:` 链接、`http(s)` 外部图片/样式/@import（**离线隐私保护，绝不加载外部追踪像素**）。
- `<img src/srcset>`、SVG `<image>`、CSS `url(...)`、内嵌 `<link rel=stylesheet>`（后端内联 CSS 文本并递归改写其内部 `url()` 与 `@font-face`）统一重写为 `rbres://localhost/res/<session_id>/<percent-encoded-zip-path>`。
- `<a href>` 非外部链接改写为 `data-href="<resolved-full-path#fragment>"`，由阅读器 JS 拦截：内部章节跳转记入历史栈；指向脚注元素则显示气泡弹窗。
- 自定义协议只从内存中已打开的归档对象按规范化后的 ZIP 内部路径读取，**绝不把 URL 当本地文件路径直接读盘**，杜绝路径穿越；MIME 白名单（image/css/font/media）+ `Access-Control-Allow-Origin: *` + 长缓存头。

### 5.5 分页与 3D 翻页引擎细节
- 阅读区是一个同 origin 的 `<iframe>`（`srcdoc`），隔离书籍 CSS 不污染外壳 UI。iframe 内放置一个书页舞台 `.rb-stage`（`perspective: 1800px`）包含：
  - `.rb-under`：底层目标页（翻下一页时预置 p+1；翻上一页时预置 p-1）；
  - `.rb-base`：当前静态页；
  - `.rb-leaf`：3D 翻页叶子（`transform-origin: left center`，含 `.rb-face-front` 与 `.rb-face-back` 两个 `backface-visibility: hidden` 面 + 动态 `.rb-shade` 渐变阴影层）。
  - 四个 `.rb-flow` 容器共享同一份章节正文 HTML 和书内 CSS，设置 `width: var(--col-w); height: var(--page-h); columns: var(--col-w) var(--col-gap); column-fill: auto; transform: translate3d(-offset,0,0)`。页码偏移 = `pageIndex * (colW + colGap)`，总页数由 `(scrollWidth + colGap) / (colW + colGap)` 四舍五入获得。翻页过程中只改 `transform: rotateY(...)` 与阴影透明度（GPU 合成，60fps，文字始终矢量级清晰，不像 canvas 截图发虚）。
- 双页对开：宽屏且开启双栏时，每个物理页宽度 = `2*colW + innerGap`，一次翻两列；封面页可选单独起页（奇偶对齐偏移）。
- 定位与恢复：保存当前页第一个可见文本节点的全章字符偏移 `charOffset` 和短引文 `quote`。窗口 resize 或改字号/字体时，在隐藏测量流中用 `TreeWalker` 找到第 `charOffset` 个字符位置创建 `Range`，读取 `range.getClientRects()[0]` 计算新页码 → **字号怎么调都停在原来那段话**（根治 Sumatra 坐标漂移与部分 Foliate 断栏跳位问题）。
- 页数预算与进度：章节字符权重数组先给出即时进度百分比估计；测量过的章节把真实页数写入 SQLite `page_cache`（key = 版式参数 hash），下次同版式打开**立刻显示精确全书页码**。

---

## 6. 性能与质量验收目标

在目标 Intel Mac 上制定可测量指标（实测后把数据写入 `docs/BENCHMARKS.md`）：
- 书库冷启动到可交互：≤ 600ms（不含首次冷盘系统缓存极端情况），常驻内存目标 < 150MB（WKWebView 基线约 60–100MB）。
- EPUB（普通 5MB 内）首次打开出首章：≤ 80ms（不含首次进程冷启动）；大章节《刑宋》（单 HTML 解压 18.7MB）做智能预切分或分块 HTML 段落窗口化，保证单章 DOM 节点可控。
- MOBI/AZW3 首次转换打开：≤ 1.5s（13MB 书实测记录）；**二次打开走磁盘缓存 mmap**：≤ 100ms。
- DOCX / TXT 打开：常规文档 ≤ 50ms；16MB TXT ≤ 500ms（含编码与分章，落盘缓存后二次 ≤ 60ms）。
- PDF 首页渲染：≤ 60ms；翻页命中预取缓存 ≤ 5ms。
- 3D 翻页动画：WKWebView 内稳定接近 60fps，只改合成属性；书签与进度写入不阻塞翻页（异步串行队列）。
- 测试：`cargo test`（单元 + 集成测试覆盖 EPUB/NCX/NAV、MOBI PalmDOC、AZW3 KF8 HUFF/CDIC、TXT 多编码、DOCX、PDFKit 渲染页数与像素非空白、SQLite CRUD/进度持久化/重启恢复、DRM 拒绝、损坏文件不 panic）；用 Python `zipfile` 严格校验我们生成的转换 EPUB CRC 合法；生成合成 DRM 标记样本验证友好报错；构建 release `.app` 和 `.dmg` 并用 CUA 实际打开、截图检查各格式与功能。

---

## 7. 并行开发分工（多子代理加速）
1. **lead（主代理）**：调研与架构契约、vendor 修补、Cargo/Tauri 配置、`formats/` 统一解析与缓存、`session.rs` 清洗与 URL 重写、`protocol.rs`、`commands.rs`、`lib.rs` 集成、图标、测试基准、构建与 CUA 实机验收。
2. **`pdf-engine` 子代理**：只编写 `src-tauri/src/pdf_engine.rs`（PDFKit 串行线程渲染 PNG/LRU/预取/大纲/页码标签/搜索/解锁）。
3. **`db-store` 子代理**：只编写 `src-tauri/src/db.rs`（SQLite schema/WAL/书籍/进度/批注/设置/页数缓存 CRUD 与单元测试）。
4. **`ui-library` 子代理**：只编写 `ui/css/base.css`、`ui/css/library.css`、`ui/js/api.js`、`ui/js/icons.js`、`ui/js/library.js`（书库、导入、右键、元数据、全局书签、设置弹窗、与 `window.RBReader` 对接）。
5. **`ui-reader` 子代理**：只编写 `ui/css/reader.css`、`ui/js/pager.js`、`ui/js/reader.js`（分页、多模式翻页动画与拖拽、护眼参数、书签丝带、高亮/笔记、搜索、目录/缩略图、快捷键、脚注弹窗、PDF 视图控制）。

接口边界统一写在 `docs/CONTRACTS.md` 与主代理预先创建的 `ui/index.html` DOM 骨架中，各子代理**不得修改 `Cargo.toml`、`lib.rs` 或彼此的文件**，集成编译与联调由主代理统一完成。
