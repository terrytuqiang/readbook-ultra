> **实现状态说明（交付版）**：本文档为早期接口设计稿；实际交付并已通过 13 项 WKWebView 端到端测试的实现以 `ui/js/v2-api.js`、`ui/js/v2-reader.js`、`ui/js/v2-marks.js`、`ui/js/v2-pdf.js` 与 `src-tauri/src/commands.rs` 中的导出名和命令参数为准（例如翻页动画配置为 `animStyle`/`animDuration`，高亮渲染采用 `.rb-clip` 内绝对定位矩形层）。

# ReadBook Ultra — 模块接口契约（所有子代理必须严格遵守）

> 项目根目录：`readbook-ultra（仓库根目录）`
> Rust 代码目录：`src-tauri/src/`（Cargo crate 根 `src-tauri/Cargo.toml`）
> 前端静态目录：`ui/`（无构建步骤、无 npm 依赖；原生 `<script defer src=...>` 顺序加载，不能用 ES `import` 跨文件，因为 Tauri 生产 origin 为自定义协议时模块跨域策略容易踩坑；统一挂到 `window` 命名空间）
> **严禁修改不属于你任务的文件**（尤其 `Cargo.toml`、`tauri.conf.json`、`ui/index.html`、`src-tauri/src/lib.rs`、其他代理的模块）。集成编译由 lead 完成。

## 1. 文件分工与加载顺序

- `src-tauri/src/pdf_engine.rs` — 仅由 `pdf-engine` 代理编写。
- `src-tauri/src/db.rs` — 仅由 `db-store` 代理编写。
- `ui/index.html` — **lead 已写好完整 DOM 骨架**，所有元素 ID 固定，任何人不得改动它。
- `ui/css/base.css`、`ui/css/library.css`、`ui/js/api.js`、`ui/js/icons.js`、`ui/js/library.js` — 仅由 `ui-library` 代理编写。
- `ui/css/reader.css`、`ui/js/pager.js`、`ui/js/reader.js` — 仅由 `ui-reader` 代理编写。

`ui/index.html` 末尾的 `<script defer>` 顺序固定为：
`js/api.js` → `js/icons.js` → `js/library.js` → `js/pager.js` → `js/reader.js`。
所有脚本都是普通脚本（非 `type=module`），用 IIFE 包裹避免全局变量污染，只暴露约定的 `window.RBApi`、`window.RBIcons`、`window.RBTheme`、`window.RBApp`、`window.RBPager`、`window.RBReader`。
`library.js` 在 `DOMContentLoaded` 后自行初始化（`defer` 脚本执行时 DOM 已就绪，但 `library.js` 先于 `reader.js` 执行，因此启动引导必须放到 `window.addEventListener('DOMContentLoaded', ...)` 里，确保 `window.RBReader` 已定义！）。

## 2. Tauri 调用约定

- 前端使用 `const { invoke } = window.__TAURI__.core; const { listen } = window.__TAURI__.event;`（`withGlobalTauri: true`）。
- 所有 Rust 命令错误以 `Err(String)` 返回，错误字符串带机器可读前缀：
  - `[DRM]` 受 DRM/加密保护（不可直接阅读）
  - `[LOCKED]` PDF 需要打开密码（前端调 `RBApp.promptPassword` 后带 `password` 重试 `open_book`）
  - `[UNSUPPORTED]` 格式不支持或内容为空/损坏
  - `[NO_CALIBRE]` 本机未安装 Calibre（用户点击“用 Calibre 转换非 DRM KFX”时）
  - 其他为普通 I/O 或解析错误（前端 toast 展示去掉前缀后的中文消息）。
- 命令参数名在 JS `invoke` 中一律使用 **camelCase**（如 `bookId`, `sessionId`, `sectionIndex`, `layoutKey`, `maxResults`, `caseSensitive`, `addToLibrary`），结构体字段也是 **camelCase**（Rust 端 `#[serde(rename_all = "camelCase")]`）。

## 3. 自定义 URI 协议（二进制资源，不走 base64）

1. **封面**：`rbres://localhost/cover/<bookId>?v=<版本时间戳>`
   - 返回 JPEG（有封面时，最大 360×500 缩略图）或 `image/svg+xml`（无封面时后端生成的漂亮排版封面）。
   - 前端直接赋值给 `<img src>`，加 `loading="lazy" decoding="async"`。
2. **章节内图片 / 字体 / 媒体资源**：后端已把清洗后的 `bodyHtml` 和 `cssText` 中所有相对资源 URL 改写为绝对 URL：
   `rbres://localhost/res/<sessionId>/<percent-encoded-full-zip-path>`
   - 前端**不需要自己拼这个 URL**，直接使用 `SectionPayload.bodyHtml` 和 `SectionPayload.cssText` 即可。
   - 注意 `<a href>` 已被后端改写为 `href="#rb-link" data-href="..."`：`data-href` 为 `"#fragment"`（同章锚点）或 `"<zip内完整路径>"` / `"<zip内完整路径>#fragment"`（跨章）。外部 `http(s)` 链接保留 `href` 原样并带 `data-external="1"`（点击时提示或用系统浏览器打开，可用 `window.open` 或忽略，优先拦截防跳转 iframe）。
3. **PDF 页面图像（PNG）**：`rbpdf://localhost/<sessionId>/<pageIndex>?w=<像素宽度>`
   - `pageIndex` 从 0 开始；`w` 为渲染目标像素宽（建议 = `CSS显示宽度 * window.devicePixelRatio * zoom`，四舍五入并 clamp 到 160..3000）。
   - 响应 `image/png`，带 `Cache-Control` 与 `Access-Control-Allow-Origin: *`。直接给 `<img src="...">` 或克隆到翻页层。
   - 预取：`invoke('prefetch_pdf', { sessionId, pages: [p-1, p+1, p+2], width })`（无返回值，后台线程队列渲染进内存 LRU）。

## 4. 数据结构（serde camelCase 后的 JSON 形状）

### BookSummary
```ts
{
  id: number, path: string, format: string, // epub,pdf,mobi,azw,azw3,prc,kfx,txt,docx,doc,odt,rtf,fb2,md,html
  title: string, author: string, language: string,
  fileSize: number, addedAt: number, lastReadAt: number, // unix 秒，未读为 0
  progress: number,          // 0.0..1.0
  sectionIndex: number, pageIndex: number, progressLabel: string,
  favorite: boolean, tag: string,
  hasCover: boolean, coverUrl: string,
  fixedLayout: boolean, pageCount: number, // PDF 为真实页数，其余未测量可为 0
  bookmarkCount: number
}
```

### ImportReport / SearchHit
```ts
ImportReport = { imported: number, skipped: number, failed: Array<{path:string, error:string}>, books: BookSummary[], firstBookId: number|null };
SearchHit = {
  sectionIndex: number, // reflow: 章节 index；PDF: 同 pageIndex
  pageIndex: number,    // PDF: 0-based 页码；reflow: -1（由前端按 charOffset 算页）
  charOffset: number,   // reflow: 在 SectionPayload.plainText / body 纯文本中的字符偏移；PDF: -1
  snippet: string,      // 含前后文的纯文本片段（不要含 HTML 标签，前端用 escapeHtml 后高亮 query 或后端返回 snippet 纯文本）
  title: string,        // 章节标题或 `第 N 页`
  rects: Array<[number,number,number,number]> // PDF 命中高亮框，页面左上角为原点的归一化 [x,y,w,h]（0..1），reflow 为空数组
};
```

### OpenBookInfo（`open_book` 返回值）
```ts
{
  sessionId: string, bookId: number, format: string,
  kind: "reflow" | "fixed", // PDF 为 fixed；fixed-layout EPUB 为 fixed 且 fixedLayout=true
  fixedLayout: boolean,      // fixedLayout EPUB 时 true（按原书页尺寸缩放显示 iframe，不做文字重排）；PDF 时 pdf 字段非空
  title: string, author: string, language: string, coverUrl: string,
  sections: Array<{ index: number, path: string, label: string, weight: number, linear: boolean }>,
  toc: Array<{ label: string, href: string, sectionIndex: number, fragment: string, level: number, children: Array<...> }>,
  rtl: boolean,                 // 阅读方向是否从右往左（影响左右翻页键方向）
  writingModeVertical: boolean, // 原书是否为竖排写作（epub rendition:writing-mode 等）
  progress: { sectionIndex: number, charOffset: number, pageIndex: number, percent: number, locatorJson: string },
  pdf: null | {
    pageCount: number, pageLabels: string[], pageSizes: Array<[number, number]>, // [宽pt, 高pt]
    outline: Array<{ label: string, page: number, children: Array<...> }>
  },
  timings: { openMs: number, fromCache: boolean }
}
```

### SectionPayload（`get_section` 返回值）
```ts
{
  index: number, path: string,
  bodyHtml: string,  // 已清洗的 <body> 内部 HTML（不含 <body> 标签本身），图片/资源已改为 rbres:// 绝对地址
  cssText: string,   // 合并的 <style> 与 <link rel=stylesheet> 内联 CSS，url() 已改写为 rbres://，已去外部 @import
  plainText: string, // 正文纯文本（与 DOM TreeWalker 文本尽量一致，供 charOffset 参考；前端定位时以 DOM TreeWalker 字符索引为准）
  charCount: number
}
```

### Annotation 与 Progress
```ts
// upsert_annotation 参数: { item: AnnotationInput }；返回 AnnotationItem
AnnotationInput = {
  id: number|null, bookId: number,
  kind: "bookmark" | "highlight" | "note", // highlight 有 color/note 也可以；bookmark 也可以带 note
  sectionIndex: number, charOffset: number, pageIndex: number,
  label: string,    // 书签标题（如 第3章 · 第12页）或笔记标题
  quote: string,    // 选中文本或页首短引文（前 120 字）
  note: string,     // 用户笔记文本
  color: string,    // "yellow" | "green" | "blue" | "pink"
  locatorJson: string // JSON 字符串，如 JSON.stringify({sectionIndex,charOffset,pageIndex,prefix,suffix,percent,pdfPage,pdfY})
};
AnnotationItem = AnnotationInput & { id: number, createdAt: number, updatedAt: number, bookTitle?: string, bookFormat?: string };
// 查询参数: list_annotations({ bookId: number|null, kind: string|null })，kind 也可为 "mark" 表示 highlight+note？——不要，kind 仅传 null（全部）或 "bookmark"/"highlight"/"note"，前端自行筛选合并。
// save_progress 参数: { bookId: number, progress: { sectionIndex, charOffset, pageIndex, percent, progressLabel, locatorJson, pageCount: number|null } }
```

## 5. Tauri 命令完整清单（lead 实现，子代理按此调用）

| 命令名 | 参数（JS 对象 key） | 返回 | 说明 |
|---|---|---|---|
| `list_books` | `{}` | `BookSummary[]` | 按最近阅读/添加时间排序的全部书（前端做毫秒级筛选排序） |
| `pick_files` | `{}` | `string[]` | 原生多选文件面板（取消返回 `[]`） |
| `pick_folder` | `{}` | `string\|null` | 原生选文件夹面板 |
| `import_paths` | `{ paths: string[] }` | `ImportReport` | 导入文件或文件夹（递归扫描、去重、后台受限并发解析封面元数据）。过程 emit `import-progress` `{current,total,path,stage}` |
| `open_book` | `{ bookId: number\|null, path: string\|null, password: string\|null, addToLibrary: boolean\|null }` | `OpenBookInfo` | 打开书并创建/复用 session。`path` 可为转换出的临时 epub 而 `bookId` 传原书 id（此时 `addToLibrary=false`） |
| `close_book` | `{ sessionId: string }` | `null` | 释放会话引用（内存 LRU 仍会保留少量热数据加速重开） |
| `get_section` | `{ sessionId: string, sectionIndex: number }` | `SectionPayload` | 懒加载当前章，带内存 LRU |
| `search_in_book` | `{ sessionId: string, query: string, maxResults: number\|null, caseSensitive: boolean\|null }` | `SearchHit[]` | reflow 后端多线程按章搜索；PDF 走 PDFKit 搜索返回归一化 rects |
| `prefetch_pdf` | `{ sessionId: string, pages: number[], width: number\|null }` | `null` | 异步预取 PDF 页 |
| `get_pdf_page_info` | `{ sessionId: string, pageIndex: number }` | `{ pageIndex, label, widthPt, heightPt, rotation, textLength }` | PDF 单页元信息 |
| `save_progress` | `{ bookId: number, progress: object }` | `null` | 持久化进度 |
| `list_annotations` | `{ bookId: number\|null, kind: string\|null }` | `AnnotationItem[]` | `bookId=null` 查全部书的批注（带 `bookTitle`） |
| `upsert_annotation` | `{ item: AnnotationInput }` | `AnnotationItem` | 新增或更新 |
| `delete_annotation` | `{ id: number }` | `null` | 删除一条批注/书签 |
| `update_book_meta` | `{ id: number, title: string\|null, author: string\|null, favorite: boolean\|null, tag: string\|null }` | `BookSummary` | 修改元数据/收藏/标签 |
| `remove_books` | `{ ids: number[] }` | `null` | **只从书库移除记录，绝不删用户原文件** |
| `reveal_in_finder` | `{ path: string }` | `null` | 在 Finder 中显示（`open -R`） |
| `open_with_external` | `{ path: string }` | `null` | 用系统默认应用打开 |
| `open_in_kindle` | `{ path: string }` | `null` | 用本机 Kindle 应用打开（备用） |
| `convert_with_calibre` | `{ path: string, password: string\|null }` | `string` | 调用本机已安装 Calibre `ebook-convert` 转为临时 EPUB（带超时与缓存），返回 EPUB 路径；未安装报 `[NO_CALIBRE]` |
| `get_settings` | `{}` | `object` | 返回默认设置与已保存 JSON 深度合并后的对象 |
| `save_settings` | `{ settings: object }` | `null` | 整体覆盖保存设置 JSON |
| `get_page_counts` | `{ bookId: number, layoutKey: string }` | `Array<[number, number]>` | `[[sectionIndex, pageCount], ...]`，无则 `[]` |
| `save_page_counts` | `{ bookId: number, layoutKey: string, counts: Array<[number, number]> }` | `null` | 缓存各章分页数 |
| `toggle_fullscreen` | `{}` | `boolean` | 切换原生全屏，返回新状态 |
| `is_fullscreen` | `{}` | `boolean` | 查询全屏状态 |
| `pick_save_path` | `{ defaultName: string }` | `string\|null` | 原生保存对话框返回目标路径 |
| `save_text_file` | `{ path: string, content: string }` | `null` | 写 UTF-8 文本到指定路径 |
| `app_start_info` | `{}` | `{ version: string, openPaths: string[] }` | 启动信息 + 启动前由 Finder/CLI 传入的待打开文件路径（读后清空队列） |
| `frontend_log` | `{ level: string, message: string }` | `null` | 把前端错误/日志输出到终端 stderr（用于实机调试） |

**Rust 事件（`listen`）**：
- `import-progress` → `{ current, total, path, stage }`
- `open-paths` → `{ paths: string[] }`（应用运行期间 Finder “打开方式”/双击文件关联传入）

## 6. 前端模块契约

### 6.1 `api.js` 暴露
- `window.RBApi`：
  - `invoke(cmd, args = {})`：包装 `window.__TAURI__.core.invoke`，捕获错误转成带 `.code` 的 `Error`（解析 `[DRM]`/`[LOCKED]` 等前缀），同时非取消类错误记录 `frontend_log`。
  - `listen(event, cb)`：包装 Tauri `listen`，返回 unlisten 函数（若不存在则 no-op）。
  - `log(level, msg)`：调 `frontend_log`（静默失败）。
  - `onWindowResize(cb)`：监听窗口尺寸变化并触发 `cb`，同时刷新 `body.is-fullscreen`（通过 `invoke('is_fullscreen')` 防抖检查）。
- `window.RBTheme`：
  - `palette(settings)` → `{ name, bg, fg, muted, surface, surface2, border, accent, link, shadow }`。支持 `theme`：`paper`（纸白 `#F7F4EE` / `#2C2824`）、`sepia`（暖纸 `#F2E7D0` / `#4A3828`）、`green`（豆绿护眼 `#CFE6D5` / `#24382B`）、`cream`（奶油 `#FBF0D9` / `#3F3122`）、`quiet`（静灰 `#E9ECEF` / `#2E3338`）、`dark`（墨灰夜间 `#1D2024` / `#CFCAC2`，绝不反色图片）、`oled`（纯黑 `#0B0C0E` / `#C5C2BC`）、`auto`（按 `prefers-color-scheme` 映射到 `paper` 或 `dark`）、`custom`（用 `settings.customBg` / `settings.customFg`）。
  - `applyChrome(settings)`：把 palette 的 CSS 变量（`--rd-bg`, `--rd-fg`, `--rd-surface`, `--rd-surface-2`, `--rd-border`, `--rd-muted`, `--rd-accent`, `--rd-link`）设置到 `document.documentElement` 和 `#reader-root`，并根据 `settings.uiTheme`（`auto|light|dark`）设置 `document.body.dataset.uiTheme`（书库 chrome 配色），让阅读器抽屉/顶栏与纸张主题协调（修复 Foliate 主题只改正文的问题）。
  - 监听 `prefers-color-scheme` 变化，当 `settings.theme==='auto'` 或 `settings.uiTheme==='auto'` 时自动重新 `applyChrome`。

### 6.2 `library.js` 暴露 `window.RBApp`
- 属性：`books: BookSummary[]`、`settings: object`（默认设置与后端合并）。
- 方法：
  - `ready()` → Promise（初始化完成 resolve；内部在 `DOMContentLoaded` 自动执行 `init()`）
  - `refreshBooks()` → Promise（调 `list_books` 并重新渲染当前书库视图）
  - `importPaths(paths)` → Promise<ImportReport>（显示导入进度条、调 `import_paths`、刷新书库、汇总 toast：成功 X 本，跳过 Y，失败 Z 可展开看原因）
  - `openBookById(id, opts = {})` → Promise（调 `open_book`，处理 `[LOCKED]` 密码弹窗重试、`[DRM]`/`[UNSUPPORTED]` 弹窗说明；成功后隐藏 `#library-view`、显示 `#reader-view`、调 `window.RBReader.open(info)`，并更新该书 `lastReadAt` 本地状态）
  - `openBookPath(path, opts = {})` → Promise（先 `import_paths([path])` 获取 bookId 或路径匹配，再 `openBookById`）
  - `backToLibrary()` → Promise（调 `window.RBReader.close()`，隐藏 `#reader-view` 显示 `#library-view`，`refreshBooks()`）
  - `updateSettings(patch, persist = true)` → Promise（合并到 `settings`，调 `RBTheme.applyChrome`，派发 `window` CustomEvent `rb-settings-changed`（`event.detail = settings`），`persist` 时调 `save_settings`）
  - `toast(message, type = "info", duration = 3200)`（`type`: `info|success|warn|error`）
  - `confirm(title, message, okText = "确定")` → Promise<boolean>（使用 `#confirm-modal`）
  - `promptPassword(title)` → Promise<string|null>（使用 `#password-modal` 与 `#password-input`）
  - `promptText(title, value = "", placeholder = "")` → Promise<string|null>（可选：若实现可在 `#metadata-modal` 外简单复用一个动态 prompt modal 或只用 `promptPassword` 改 type=text；**提供 `promptText` 更好**，供书签重命名/标签编辑使用）
  - `isModalOpen()` → boolean（任何 `.modal` 未隐藏或打开的书库下拉菜单）
  - `escapeHtml(str)`、`formatBytes(n)`、`formatTimeAgo(ts)`
  - `openSettingsModal()`（打开 `#settings-modal` 并把当前 `settings` 渲染到 `#settings-body`，绑定 `#settings-close-btn` / `#settings-reset-btn`）
- 书库交互必须实现：
  - 左栏视图切换（`[data-lib-view]`：`all/recent/favorites/unread/finished/bookmarks`），更新 `#count-all` 等计数和 `#lib-format-list`、`#lib-tag-list` 动态列表。
  - 即时搜索 `#lib-search-input`（匹配 title/author/tag/format）、清空按钮 `#lib-search-clear`、排序 `#lib-sort-select`（`recent,added,title,author,format`）、网格/列表切换 `#lib-layout-grid` / `#lib-layout-list`（切换 `#lib-books-container` 的 `.book-grid` / `.book-list` class）。
  - 「继续阅读」横排区域 `#lib-continue-row`（有阅读记录的书取前 6 本；搜索或切到非 all/recent 视图时可隐藏 `#lib-continue-section`）。
  - 封面 `<img src=book.coverUrl loading=lazy decoding=async>`；卡片显示格式胶囊（按格式着色：PDF 红、EPUB 蓝绿、MOBI/AZW/AZW3/KFX 橙、TXT 灰蓝、DOCX 蓝）、书名、作者、进度细条和百分比；收藏星标；书签数小标。
  - 单击选中（`.selected`）、双击或 Enter 打开；右键 `#context-menu`（打开阅读、继续阅读、收藏/取消收藏、编辑书名/作者/标签、在 Finder 中显示、用系统默认应用打开、从书库移除（明确提示不删除原文件））。
  - 原生按钮：`#lib-import-btn`（`pick_files` → `importPaths`）、`#lib-import-folder-btn` / `#lib-add-folder-bottom`（`pick_folder` → `importPaths([folder])`）、`#lib-add-files-bottom` / `#lib-open-btn`（`#lib-open-btn` 为「打开文件直接读」：`pick_files` → 逐本 `importPaths`/`openBookPath` 打开第一本；空状态按钮 `#empty-import-btn`、`#empty-open-btn`、`#empty-folder-btn` 同样绑定）。
  - 拖拽导入：监听 Tauri `listen('tauri://drag-drop', e => ...)`（payload 形如 `{ paths: [...], position: {...} }`），以及 `tauri://drag-enter` / `tauri://drag-leave` 控制 `#lib-drop-overlay` 显隐；同时支持 HTML5 `drop` 兜底（若有 `file.path`）。
  - 全局书签视图 `#lib-bookmarks-view`：切到 `bookmarks` 时隐藏 `#lib-books-section` 和 `#lib-continue-section`、显示 `#lib-bookmarks-view`；调 `list_annotations({bookId:null, kind:"bookmark"})` 渲染卡片/行（书名、章节、引文、时间、打开按钮跳该书对应位置），支持 `#lib-bookmarks-search` 过滤、`#lib-bookmarks-export` 导出 JSON/MD，点击打开书并跳转（把跳转目标存到 `window.RBApp.pendingJump = { bookId, annotation }`，`reader.js` 在 `open(info)` 完成后检查并跳转）。
  - 监听 Rust `open-paths` 事件（payload `e.payload.paths`）→ 逐个 `openBookPath`（多本时打开第一本并 toast 已加入其余书）；`init()` 时调用 `app_start_info` 处理启动队列 `openPaths`（延迟到 `RBReader` 就绪后执行）。
  - `#lib-settings-btn` 打开 `#settings-modal`：书库相关设置（界面主题 `uiTheme`、默认排序、默认视图、自动隐藏顶栏、护眼休息提醒等）+ 快捷键速查按钮 `#open-shortcuts-btn`（`#shortcuts-modal` 展示快捷键表，静态内容即可）。

### 6.3 `pager.js` + `reader.js` 暴露 `window.RBPager` 和 `window.RBReader`
- `pager.js` 实现纯分页与动画原语（供 `reader.js` 调用，也可由 reader.js 内部使用）：
  - 在 `<iframe id="rd-frame">` 内创建/更新舞台 DOM（`.rb-stage`、`.rb-under`、`.rb-base`、`.rb-leaf`、`.rb-face-front`、`.rb-face-back` 及 `.rb-flow`），插入 `SectionPayload.cssText` 与阅读器排版 CSS（CSS 变量 `--rb-font-family`, `--rb-font-size`, `--rb-line-height`, `--rb-para-spacing`, `--rb-letter-spacing`, `--rb-fg`, `--rb-bg`, `--rb-accent` 等）。
  - 精确测量章节总页数 `measurePages()`；按 `translate3d` 偏移切页；按 `charOffset` 找当前页首字符偏移 `charOffsetAtPage(page)` 与指定 `charOffset` 所在页 `pageForCharOffset(charOffset)`（用 `TreeWalker` 在测量 flow 中数文本字符 + `Range.getClientRects()` 结合列宽算页；对 PDF/固定版式无文本流时用页码）。
  - 翻页动画（只改 transform/opacity，GPU 友好）：`curl`（3D 正反面纸叶 `rotateY` 0→-180° 或反向，动态书脊阴影渐变与底部高光，前后面 `backface-visibility:hidden`）、`slide`（新页从右/左滑入）、`cover`（新页带阴影滑过盖住旧页）、`fade`（淡入淡出）、`none`（立即切换）。`animDuration` 可调；动画进行中若连续快速翻页应能干净完成/排队最多 1 次，不丢页不错乱。
  - 右下角折角拖拽跟手（监听 pointerdown/move/up：在舞台右下 140×140 折角热区按下拖动时按水平距离比例实时更新角度与阴影；位移超过 22% 页宽或松手速度够快则完成翻页，否则弹回原页）。
  - 连续滚动模式：单个长 `.rb-flow`（width 限版心、自动高度、多列关闭），章节末尾哨兵/底部按钮「下一章」自动加载下一章（`IntersectionObserver` 或滚动接近底部预取），滚动时更新 `charOffset` 与进度；窗口 resize 重排后按 `charOffset` 恢复滚动位置。
- `reader.js` 实现完整阅读体验（`window.RBReader`）：
  - `open(info)`：保存当前会话状态、绑定书籍 UI（书名/作者/封面/侧栏封面）、预取保存的 `get_page_counts`（`layoutKey` 由影响分页的参数 JSON 哈希：fontFamily/fontSize/lineHeight/paragraphSpacing/letterSpacing/pageWidth/marginX/marginY/fontWeight/vertical/columns/视口宽高 → 简单字符串 hash）、恢复 `info.progress`（通过 locatorJson 或 `sectionIndex`+`charOffset`/`pageIndex`）或跳到 `RBApp.pendingJump`、渲染 TOC 树（`info.toc`；PDF 则用 `info.pdf.outline`，`page` 0-based）、绑定缩略图（reflow 按章节封面式卡片列表或页码卡片，PDF 用 `rbpdf://...?w=200` 懒加载 `<img loading=lazy>`）、渲染书签/批注侧栏（`list_annotations`）、应用 `RBTheme.palette` 与字号等设置、显示首屏并预取相邻章节 `get_section`（预取结果缓存 Map，LRU 最多保留 6 章 HTML，避免无限涨内存）、预取 PDF 邻页。
  - `close()`：flush 最后一次 `save_progress`，调用 `close_book`，移除 `window` 级快捷键监听（或标记 inactive），清空 iframe 与 large DOM、关闭抽屉/弹窗/搜索条。
  - `jumpTo(target)`：支持 `{ sectionIndex, charOffset, pageIndex }`（目录/书签/搜索/全局跳转 `pendingJump` 共用）；跳前 push 导航历史栈，跳后不播翻页动画。
  - 翻页 `nextPage()` / `prevPage()`：到章末/章首时无缝加载下一/上一章（下一章跳到第 0 页；上一章跨章时应先 `get_section(prev)` 渲染并跳到**上一章最后一页**——要求 `reader.js` 支持打开目标章并定位最后一页）；同步底部进度条 `#rd-progress-slider`（0..1000 代表全书进度估计，拖动时实时更新 `#rd-progress-tooltip` 预览文字，松手 `change` 跳转全书位置）、`#rd-progress-label`（`第 X / Y 页 · Z%`，未全测页数时 Y 前加 `约 `）、`#rd-chapter-label`、`#rd-header-left`、书签按钮激活态与 `#rd-bookmark-ribbon` 显隐；触发防抖 `save_progress`（串行 Promise 链确保写入顺序）+ 空闲测量相邻章节更新真实页数并批量 `save_page_counts`。
  - 章节剩余时间估算：按当前章剩余字符数 ÷ 中文 450 字/分钟（英文按词数 220 wpm，简单按 CJK 占比判断）显示在 `#rd-time-label`。
  - 动画模式：`curl/slide/cover/fade/none`；`animDuration`；`soundEffect` 开启时用 WebAudio 合成极轻纸张沙沙声（白噪短包络 80ms，无需外部音频文件，默认关）。
  - 翻页输入：键盘 `ArrowLeft/ArrowRight`（注意 `info.rtl` 时反向）、`Space`/`Shift+Space`、`PageDown/PageUp`、`Home/End`（跳到本章首/末页）；鼠标点击左/右页边区域（点击正文普通位置或按 `Esc` 切换 chrome 显隐，文字选中拖拽不触发翻页）；触控板横向双指滑动（wheel `deltaX` 阈值+冷却 500ms）；`#rd-prev-btn` / `#rd-next-btn` / `#rd-prev-bottom` / `#rd-next-bottom`。
  - 护眼主题：`#rd-theme-btn` 切换 `#rd-theme-popover`；所有色板 `.theme-swatch[data-theme]` 点击调用 `RBApp.updateSettings({ theme })`；绑定主题弹层内全部控件（`#set-custom-bg`, `#set-custom-fg`（change 时更新 `customBg/customFg` 并把 `theme` 设为 `custom`）、`#set-warmth`+`#set-warmth-val`、`#set-brightness`+`#set-brightness-val`、`#set-image-dim`+`#set-image-dim-val`、`#set-eye-rest`、`#set-ui-theme`）。`warmth` 通过 `#rd-warmth-overlay`（`background: rgb(255,166,60)` 或暖橙，`opacity: warmth/100 * 0.22`，`mix-blend-mode: multiply`）呈现柔和暖光且不影响文字清晰度；`brightness` 通过 `#rd-brightness-overlay` 黑色半透明遮罩（`opacity: (100-brightness)/100`）实现；`imageDim` 在 iframe 内对 `img, svg` 应用 `filter: brightness(...)`（**只降亮度，绝不 invert**）。护眼休息提醒（`eyeRestMinutes` 分钟无打断阅读后弹一个非模态可关闭提示卡/toast“休息一下，眺望 6 米外 20 秒”并重新开始计时，鼠标/翻页活动更新计时）。
  - 排版设置 `#rd-style-btn` → `#rd-style-popover`，绑定 `#set-*` 控件列表（见 `ui/index.html` 对应元素 id；同步初始值从 `RBApp.settings`，修改时 `updateSettings` 触发重排并保持当前 `charOffset` 不跳段）。竖排 `writing-mode: vertical-rl` 时翻页方向适配（垂直多列在 CSS 中列沿块方向排布，验证 offsetLeft/offsetTop 与 scrollHeight/scrollWidth，选择可靠计算方式；若横向页码复杂，可提示竖排建议用滚动模式或做垂直滚动条偏移）。
  - 书签：页角丝带 `#rd-bookmark-ribbon`（仅当前页有书签时显示，点击移除该书签）与 `#rd-bookmark-btn` / `#rd-bm-add-btn` / `⌘D` 切换当前页书签（`upsert_annotation` / `delete_annotation`，同步本地 `annotations` 数组、`#rd-bookmarks-list` 和丝带状态，无需重开书）。书签项可点击跳转、重命名 label（`RBApp.promptText`）、删除。
  - 选区高亮/笔记：监听 iframe 内 `mouseup` 与 `selectionchange`（延迟 10ms），当选区非空时显示 `#rd-selection-toolbar`（fixed 定位在选区 `getBoundingClientRect()` 上方居中，clamp 在视口内，下方空间足够才不遮字）；点颜色 `.hl-color[data-color]` 立即创建 `kind:"highlight"` 记录（`quote` 为选中文字、`charOffset` 为选区起点在全文 DOM TreeWalker 中的字符偏移、`locatorJson` 存 `{sectionIndex, charOffset, endCharOffset, prefix, suffix, quote}`），并把上次颜色存入 `settings.lastHighlightColor`（下次选中后按快捷键 `⌘H` 或点高亮默认色直接用该色，可给 `.hl-color.last-used` 加圈标记）。在 iframe 中用内联 `<span class="rb-hl rb-hl-yellow">`（只加 background-color，绝不改 font-size/padding/display，保证不改变分页布局！）或 CSS Custom Highlight API（若 `window.CSS?.highlights` 可用优先用 `Highlight` 注册表——零 DOM 改动更完美！Safari 17.2+ 支持 CSS Custom Highlight API，macOS 14 WKWebView 支持；提供 `<span>` 回退）渲染已有高亮。点击已有高亮 span 或点「批注」列表项可在右侧抽屉 `#rd-notes-drawer` 编辑 note（`#rd-note-text` 等控件），`#sel-note-btn` 对当前选区直接创建 `kind:"note"` 并在右侧抽屉打开编辑（**绝不浮在正文上遮挡**）。`#sel-underline-btn` 创建下划线样式高亮（记录 `color` 和 `locatorJson.underline=true` 或 kind=highlight + style）。
  - 右侧抽屉 `#rd-notes-drawer`：显示选中笔记编辑（`#rd-note-editor`）与本书全部批注/高亮列表（`#rd-notes-drawer-list`），`#rd-note-save` / `#rd-note-delete` 持久化；`#rd-notes-drawer-close` 关闭。
  - 批注面板（左栏 `#rd-panel-notes`）：颜色筛选按钮 `#rd-notes-filter [data-color]`（all/yellow/green/blue/pink）、列表 `#rd-notes-list`（点击跳转、编辑、删除）、导出按钮 `#rd-notes-export-btn`（弹出导出 MD 或 JSON，调 `pick_save_path` + `save_text_file` 写盘，toast 成功）。
  - 搜索 `⌘F` / `#rd-search-toggle`：显示 `#rd-searchbar` 并**立即 focus `#rd-search-input`**（`setTimeout(()=>input.focus(), 30)` 保证 WKWebView 内聚焦成功）；输入防抖 250ms 或 Enter 触发 `search_in_book`；显示 `#rd-search-count`（如 `3 / 48`）；`Enter`/`#rd-search-next`/`⌘G` 下一处、`Shift+Enter`/`#rd-search-prev`/`⇧⌘G` 上一处；`#rd-search-case` 切换大小写重搜；点击结果跳转到 `sectionIndex`+`charOffset`（PDF 跳 `pageIndex` 并把 `rects` 画成覆盖在页面上的 `.pdf-hit-rect` 高亮框 3 秒后淡出或保留到下次翻页）；`#rd-search-close`/`Esc` 关闭搜索条清空临时高亮。左栏搜索页签 `#rd-side-search-input` 和 `#rd-side-search-list` 同步显示结果列表。
  - PDF 工具栏：当 `info.pdf` 非空显示 `#rd-pdfbar`（也可常显于 `kind==='fixed'` 且 pdf 非空），支持 `#rd-pdf-fit-page`（适应页）、`#rd-pdf-fit-width`（适应宽）、`#rd-pdf-zoom-out`/`#rd-pdf-zoom-in`（步进 0.15，范围 0.5..4）、`#rd-pdf-zoom-label`（显示如 `125%`，点击恢复 100%）、`#rd-pdf-single` / `#rd-pdf-spread` / `#rd-pdf-scroll`（单页/双页/连续滚动切换，双页时奇偶对开封面单起）、`#rd-pdf-rotate`（CSS 旋转 0/90/180/270 并相应交换适配宽高）、`#rd-pdf-trim`（裁白边：切换给 PDF 容器加 `margin: -4%` 或内层 clip/scale 简单裁边效果并在 tooltip 说明）。PDF 页面 `<img>` 外层包固定宽高比容器防止跳动，页码显示用 `pageLabels`（如 `第 12 页 (标签 5)`），进度条按页码。
  - 脚注弹窗：拦截 iframe 内 `a[data-href]` 点击：解析目标（同章 `#frag` 或跨章 `path#frag`，用 `info.sections` 找到 `path` 对应的 `sectionIndex`），若链接含 `noteref` 或目标元素 `aside` / `[epub\:type="footnote"]` / `role="doc-footnote"`（跨章时先 `get_section` 目标章并从临时 DOM 按 `id` 或 `name` 找到对应节点 `outerHTML`），则在 `#rd-footnote-popover` 中渲染该 HTML 浮在点击位置附近（不遮字，点外部/Esc 关闭），不翻页！普通链接跳转并压入历史栈（`⌘[` 后退 / `⌘]` 前进返回原位）。
  - 顶栏更多菜单 `#rd-more-btn` / `#rd-more-menu`：`[data-rd-action]` 实现 `export-md`（导出本书所有书签和高亮笔记为 Markdown）、`export-json`、`shortcuts`（打开 `#shortcuts-modal`）、`reveal-finder`、`external-open`、`open-kindle`（若菜单提供）。
  - 全屏 `#rd-fullscreen-btn`：`invoke('toggle_fullscreen')` 并设置 `body.is-fullscreen`；`onWindowResize` 同步。`⌘,` 打开阅读样式弹层（在阅读器里）。
  - 快捷键在输入框（`input, textarea, select, [contenteditable=true]`）聚焦时不拦截字符键（除 `Escape`）；`RBApp.isModalOpen()` 时只处理 `Escape` 关弹窗（`library.js` 处理 modal 自身 Escape）。

## 7. `ui/index.html` 关键元素 ID 索引（已存在，直接使用，不要创建重复 ID）

见 `ui/index.html` 源文件（真实 DOM 以此文件为准；不要改 HTML 结构，JS 可在指定容器内动态生成子节点）。

### 补充确认（已写入 `ui/index.html` 的真实节点）
- `<iframe id="rd-frame" class="reader-frame" sandbox="allow-same-origin">` **已静态存在**于 `#rd-content-host` 内！`reader.js` 直接复用 `document.getElementById('rd-frame')`，给它设置 `srcdoc` 并通过 `iframe.contentDocument` 操作内部舞台（`sandbox` 含 `allow-same-origin` 但不含 `allow-scripts`，因此同源父页面可完全读取和操作 iframe DOM，同时书内任何脚本都无法执行）。不要新建第二个同 id 的 iframe，也不要移除这个静态 iframe。
- `#rd-content-host` 内已含静态 iframe，因此 PDF `<img>` 视图或滚动容器也由 `reader.js` 创建并放进 `#rd-content-host`（非当前模式时隐藏 iframe 或隐藏自建容器，确保切换格式/模式干净切换）。
- 文本输入小弹窗已存在：`#text-prompt-modal`、`#text-prompt-title`、`#text-prompt-input`、`#text-prompt-ok`、`#text-prompt-cancel` → `RBApp.promptText(title, value='', placeholder='')` 用它实现（支持 Enter 确认 / Esc 取消）。
- 信息/DRM 弹窗已存在：`#info-modal`、`#info-title`、`#info-body`（可放富文本 HTML，按钮回调请绑定在创建的元素上）、`#info-actions`（动态附加操作按钮容器，例如「用本机 Calibre 转换并阅读」「在 Finder 中显示」「用 Kindle 打开」）、`#info-ok-btn`。遇到 `[DRM]` 错误时弹 `#info-modal` 友好解释（不破解 DRM、合法转换途径说明）；`openBookById` 遇到 `[LOCKED]` 自动 `promptPassword` 后重试 `open_book`。
- 设置弹层关闭按钮：`#settings-close-btn`（在 `#settings-modal` 头部），底部还有 `#open-shortcuts-btn` 和 `#settings-reset-btn`；所有带 `.modal-x[data-close-modal]` 的 `×` 按钮点击时隐藏对应 modal（若 modal 处于 `.modal-backdrop` 中且没有其他 modal 可见，同时给 `#modal-backdrop` 加 `.hidden`）。
- 阅读页码跳转弹层已存在：`#rd-goto-popover`、`#rd-goto-input`、`#rd-goto-btn`；点击 `#rd-progress-label` 切换显示，Enter/点击按钮支持输入页码（如 `120`）或百分比（如 `45%`）。
- 更多菜单项已存在的 `data-rd-action`：`export-md`、`export-json`、`shortcuts`、`reveal-finder`、`external-open`、`open-kindle`、`calibre-convert`（最后一个对当前书原文件调 `convert_with_calibre` 拿到 epub 路径后调 `open_book({ bookId: 当前书bookId, path: 转换后epub路径, addToLibrary: false })` 替换会话内容，失败时 toast 提示）。
- `#open-shortcuts-btn` 点击打开 `#shortcuts-modal` 并把快捷键表填进 `#shortcuts-body`；`#shortcuts-close-btn` 关闭它。`#shortcuts-modal` 也由 reader.js 的 `shortcuts` 动作打开（如果 library.js 提供 `window.RBApp.showShortcuts()` 方法最方便，请在 library.js 实现并暴露 `showShortcuts()`）。
- **iframe 加载时序**：给 `#rd-frame` 设置 `srcdoc` 后必须等 `iframe` 的 `load` 事件触发（Promise + `addEventListener('load', ..., {once:true})` 加 1500ms 超时兜底）后再测量 `contentDocument` 的 DOM/分页，否则可能测到空白页导致页数恒为 1。iframe 的 `sandbox="allow-same-origin"` 禁止 iframe 内执行 `<script>`，所以清洗后的 HTML 不要放 `<script>`；所有事件由父页面直接通过 `iframe.contentDocument` 绑定（同源可操作）。
- **字符偏移一致性**：书签/进度/高亮的 `charOffset` 统一用前端在渲染后的 `.rb-flow` 根节点上用 `TreeWalker(NodeFilter.SHOW_TEXT)` 顺序累计的字符索引（保存和恢复用同一个规则，因此重排后绝对精确）。后端 `SearchHit.charOffset` 基于后端剥离 HTML 后的 `plainText`，前端收到搜索结果跳转时可在目标 `charOffset` 前后 ±600 字符窗口内用 `indexOf(query, approx - 200)` 在 DOM 文本串中重新精确定位 query 字符串，确保高亮框精准套在命中的词上。

