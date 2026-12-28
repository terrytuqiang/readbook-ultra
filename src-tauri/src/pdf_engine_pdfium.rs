// Cross-platform non-macOS PDF engine powered by PDFium (pdfium.dll).
// Mirrors the public API and worker-thread + LRU + prefetch design of pdf_engine_macos.rs.

use image::ImageEncoder;
use parking_lot::Mutex;
use pdfium_render::prelude::*;
use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

const DEFAULT_CACHE_MAX_BYTES: usize = 128 * 1024 * 1024;
const DEFAULT_CACHE_MAX_ITEMS: usize = 128;
const MAX_PREFETCH_QUEUE: usize = 32;

fn default_cache_budget_bytes() -> usize {
    std::env::var("RB_PDF_CACHE_MB")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(|mb| mb.clamp(32, 1024) as usize * 1024 * 1024)
        .unwrap_or(DEFAULT_CACHE_MAX_BYTES)
}
const MAX_OUTLINE_DEPTH: usize = 16;
const MAX_OUTLINE_NODES: usize = 5000;
const LOCKED_MESSAGE: &str = "[LOCKED]该 PDF 受密码保护，需要正确的打开密码";

/// tag = 0 -> default page transfer format (BMP on non-macOS, zero-deflate fast transfer)
/// tag = 1 -> forced PNG (render_png / covers)
const TAG_DEFAULT: u8 = 0;
const TAG_PNG: u8 = 1;

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfOutlineItem {
    pub label: String,
    pub page: usize,
    pub children: Vec<PdfOutlineItem>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfMeta {
    pub page_count: usize,
    pub page_labels: Vec<String>,
    pub page_sizes: Vec<[f64; 2]>,
    pub outline: Vec<PdfOutlineItem>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfPageInfo {
    pub page_index: usize,
    pub label: String,
    pub width_pt: f64,
    pub height_pt: f64,
    pub rotation: i32,
    pub text_length: usize,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfSearchHit {
    pub page_index: usize,
    pub snippet: String,
    pub rects: Vec<[f64; 4]>,
}

type CacheKey = (String, usize, u32, u8);
type PrefetchItem = (String, usize, u32);

struct LruCache {
    entries: HashMap<CacheKey, (Arc<Vec<u8>>, u64)>,
    total_bytes: usize,
    max_bytes: usize,
    max_items: usize,
    tick: u64,
}

impl LruCache {
    fn new() -> Self {
        Self::with_limits(default_cache_budget_bytes(), DEFAULT_CACHE_MAX_ITEMS)
    }

    fn with_limits(max_bytes: usize, max_items: usize) -> Self {
        Self {
            entries: HashMap::new(),
            total_bytes: 0,
            max_bytes: max_bytes.max(1),
            max_items: max_items.max(1),
            tick: 0,
        }
    }

    fn next_tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }

    fn get(&mut self, key: &CacheKey) -> Option<Arc<Vec<u8>>> {
        let tick = self.next_tick();
        self.entries.get_mut(key).map(|entry| {
            entry.1 = tick;
            Arc::clone(&entry.0)
        })
    }

    fn contains_key(&self, key: &CacheKey) -> bool {
        self.entries.contains_key(key)
    }

    fn put(&mut self, key: CacheKey, data: Vec<u8>) {
        self.put_arc(key, Arc::new(data));
    }

    fn put_arc(&mut self, key: CacheKey, data: Arc<Vec<u8>>) {
        if let Some(old) = self.entries.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(old.0.len());
        }
        let tick = self.next_tick();
        self.total_bytes += data.len();
        self.entries.insert(key, (data, tick));
        self.evict_to_budget();
    }

    /// Evict least-recently-used pages until both byte budget and entry cap are met.
    /// Keeps at least the newest page so a single oversized page never empties the cache.
    fn evict_to_budget(&mut self) {
        while self.entries.len() > 1
            && (self.total_bytes > self.max_bytes || self.entries.len() > self.max_items)
        {
            let oldest_key = self
                .entries
                .iter()
                .min_by_key(|(_, value)| value.1)
                .map(|(k, _)| k.clone());
            match oldest_key {
                Some(k) => {
                    if let Some((buf, _)) = self.entries.remove(&k) {
                        self.total_bytes = self.total_bytes.saturating_sub(buf.len());
                    }
                }
                None => break,
            }
        }
    }

    fn remove_session(&mut self, session_id: &str) {
        let removed_bytes: usize = self
            .entries
            .iter()
            .filter(|(k, _)| k.0 == session_id)
            .map(|(_, v)| v.0.len())
            .sum();
        self.total_bytes = self.total_bytes.saturating_sub(removed_bytes);
        self.entries.retain(|key, _| key.0 != session_id);
    }
}

enum Job {
    Open {
        session_id: String,
        path: PathBuf,
        password: Option<String>,
        reply: SyncSender<Result<PdfMeta, String>>,
    },
    Close {
        session_id: String,
    },
    Render {
        session_id: String,
        page: usize,
        width: u32,
        tag: u8,
        reply: SyncSender<Result<Vec<u8>, String>>,
    },
    Prefetch {
        session_id: String,
        pages: Vec<usize>,
        width: u32,
    },
    PageInfo {
        session_id: String,
        page: usize,
        reply: SyncSender<Result<PdfPageInfo, String>>,
    },
    Search {
        session_id: String,
        query: String,
        max_results: usize,
        case_sensitive: bool,
        reply: SyncSender<Result<Vec<PdfSearchHit>, String>>,
    },
    RenderStandalone {
        path: PathBuf,
        width: u32,
        reply: SyncSender<Result<Vec<u8>, String>>,
    },
}

struct PdfInner {
    tx: mpsc::Sender<Job>,
    cache: Arc<Mutex<LruCache>>,
}

#[derive(Clone)]
pub struct PdfManager {
    inner: Arc<PdfInner>,
}

impl PdfManager {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        let cache = Arc::new(Mutex::new(LruCache::new()));
        let worker_cache = cache.clone();
        std::thread::Builder::new()
            .name("rb-pdfium-worker".to_string())
            .spawn(move || worker_loop(rx, worker_cache))
            .expect("无法启动 PDFium 工作线程");
        Self {
            inner: Arc::new(PdfInner { tx, cache }),
        }
    }

    pub fn open_document(
        &self,
        session_id: &str,
        path: &Path,
        password: Option<&str>,
    ) -> Result<PdfMeta, String> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.inner
            .tx
            .send(Job::Open {
                session_id: session_id.to_string(),
                path: path.to_path_buf(),
                password: password.map(|s| s.to_string()),
                reply,
            })
            .map_err(|_| "PDF 工作线程已退出".to_string())?;
        wait_reply(rx, 60)
    }

    pub fn close_document(&self, session_id: &str) {
        self.inner.cache.lock().remove_session(session_id);
        let _ = self.inner.tx.send(Job::Close {
            session_id: session_id.to_string(),
        });
    }

    pub fn page_info(&self, session_id: &str, page_index: usize) -> Result<PdfPageInfo, String> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.inner
            .tx
            .send(Job::PageInfo {
                session_id: session_id.to_string(),
                page: page_index,
                reply,
            })
            .map_err(|_| "PDF 工作线程已退出".to_string())?;
        wait_reply(rx, 30)
    }

    pub fn render_png(
        &self,
        session_id: &str,
        page_index: usize,
        width_px: u32,
    ) -> Result<Vec<u8>, String> {
        self.render_tagged(session_id, page_index, width_px, TAG_PNG)
    }

    pub fn render_bmp(
        &self,
        session_id: &str,
        page_index: usize,
        width_px: u32,
    ) -> Result<Vec<u8>, String> {
        self.render_tagged(session_id, page_index, width_px, TAG_DEFAULT)
    }

    fn render_tagged(
        &self,
        session_id: &str,
        page_index: usize,
        width_px: u32,
        tag: u8,
    ) -> Result<Vec<u8>, String> {
        let width = norm_width(width_px);
        let key = (session_id.to_string(), page_index, width, tag);
        if let Some(cached) = self.inner.cache.lock().get(&key) {
            return Ok(cached.as_ref().clone());
        }
        let (reply, rx) = mpsc::sync_channel(1);
        self.inner
            .tx
            .send(Job::Render {
                session_id: session_id.to_string(),
                page: page_index,
                width,
                tag,
                reply,
            })
            .map_err(|_| "PDF 工作线程已退出".to_string())?;
        rx.recv_timeout(Duration::from_secs(20))
            .map_err(|_| "PDF 渲染超时或工作线程已退出".to_string())?
    }

    pub fn prefetch(&self, session_id: &str, pages: &[usize], width_px: u32) {
        if pages.is_empty() {
            return;
        }
        let _ = self.inner.tx.send(Job::Prefetch {
            session_id: session_id.to_string(),
            pages: pages.to_vec(),
            width: norm_width(width_px),
        });
    }

    pub fn search(
        &self,
        session_id: &str,
        query: &str,
        max_results: usize,
        case_sensitive: bool,
    ) -> Result<Vec<PdfSearchHit>, String> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.inner
            .tx
            .send(Job::Search {
                session_id: session_id.to_string(),
                query: query.to_string(),
                max_results,
                case_sensitive,
                reply,
            })
            .map_err(|_| "PDF 工作线程已退出".to_string())?;
        wait_reply(rx, 60)
    }

    pub fn render_cover_png(&self, path: &Path, width_px: u32) -> Result<Vec<u8>, String> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.inner
            .tx
            .send(Job::RenderStandalone {
                path: path.to_path_buf(),
                width: norm_width(width_px),
                reply,
            })
            .map_err(|_| "PDF 工作线程已退出".to_string())?;
        wait_reply(rx, 30)
    }
}

fn wait_reply<T>(rx: Receiver<Result<T, String>>, secs: u64) -> Result<T, String> {
    rx.recv_timeout(Duration::from_secs(secs))
        .map_err(|_| "PDF 工作线程响应超时或已退出".to_string())?
}

fn norm_width(width_px: u32) -> u32 {
    ((width_px.clamp(160, 3200) + 15) / 16) * 16
}

fn resolve_pdfium_library_path() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("RB_PDFIUM_PATH") {
        if !custom.trim().is_empty() {
            let p = PathBuf::from(custom);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("pdfium.dll"));
            candidates.push(dir.join("resources").join("pdfium.dll"));
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    candidates.push(manifest_dir.join("resources").join("pdfium.dll"));
    candidates.push(manifest_dir.join("pdfium.dll"));
    for c in candidates {
        if c.is_file() {
            return Some(c);
        }
    }
    None
}

// Process-wide PDFium instance. pdfium-render's thread_safe feature wraps every
// underlying C call in a thread-safe binding layer, so sharing one instance is safe.
// Documents are only ever accessed from the single worker thread of their PdfManager.
static PDFIUM_GLOBAL: OnceLock<Result<&'static Pdfium, String>> = OnceLock::new();

fn global_pdfium() -> Result<&'static Pdfium, String> {
    let res = PDFIUM_GLOBAL.get_or_init(|| {
        let lib_path = resolve_pdfium_library_path().ok_or_else(|| {
            "找不到 PDFium 动态库 pdfium.dll（请确认其与程序位于同一目录，或设置 RB_PDFIUM_PATH）"
                .to_string()
        })?;
        let bindings = Pdfium::bind_to_library(&lib_path)
            .map_err(|e| format!("加载 PDFium 动态库失败（{}）：{}", lib_path.display(), e))?;
        let pdfium = Box::leak(Box::new(Pdfium::new(bindings)));
        let _ = pdfium.use_platform_default_font_provider();
        Ok(pdfium as &'static Pdfium)
    });
    match res {
        Ok(p) => Ok(*p),
        Err(e) => Err(e.clone()),
    }
}

fn rotation_deg(page: &PdfPage<'_>) -> i32 {
    match page.rotation() {
        Ok(PdfPageRenderRotation::Degrees90) => 90,
        Ok(PdfPageRenderRotation::Degrees180) => 180,
        Ok(PdfPageRenderRotation::Degrees270) => 270,
        _ => 0,
    }
}

fn page_label(page: &PdfPage<'_>, index: usize) -> String {
    page.label()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| (index + 1).to_string())
}

/// Returns displayed (width_pt, height_pt) in points.
/// FPDF_GetPageWidthF/HeightF (used by page.width()/height()) already include intrinsic /Rotate.
fn display_size(page: &PdfPage<'_>) -> (f64, f64, i32) {
    let w = page.width().value as f64;
    let h = page.height().value as f64;
    (w, h, rotation_deg(page))
}

fn worker_loop(rx: Receiver<Job>, cache: Arc<Mutex<LruCache>>) {
    let pdfium = match global_pdfium() {
        Ok(p) => p,
        Err(e) => {
            // Drain jobs and fail them cleanly so callers get a real error instead of timeouts.
            for job in rx {
                match job {
                    Job::Open { reply, .. } => {
                        let _ = reply.send(Err(e.clone()));
                    }
                    Job::Render { reply, .. } => {
                        let _ = reply.send(Err(e.clone()));
                    }
                    Job::RenderStandalone { reply, .. } => {
                        let _ = reply.send(Err(e.clone()));
                    }
                    Job::PageInfo { reply, .. } => {
                        let _ = reply.send(Err(e.clone()));
                    }
                    Job::Search { reply, .. } => {
                        let _ = reply.send(Err(e.clone()));
                    }
                    Job::Close { .. } | Job::Prefetch { .. } => {}
                }
            }
            return;
        }
    };
    let mut docs: HashMap<String, PdfDocument<'static>> = HashMap::new();
    let mut prefetch_q: VecDeque<PrefetchItem> = VecDeque::new();
    loop {
        for job in rx.try_iter() {
            handle_job(pdfium, job, &mut docs, &mut prefetch_q, &cache);
        }
        if let Some((session_id, page, width)) = prefetch_q.pop_front() {
            let key = (session_id.clone(), page, width, TAG_DEFAULT);
            if cache.lock().get(&key).is_none() {
                if let Some(doc) = docs.get(&session_id) {
                    if let Ok(bytes) = render_page_bytes(doc, page, width, TAG_DEFAULT) {
                        cache.lock().put(key, bytes);
                    }
                }
            }
            continue;
        }
        match rx.recv_timeout(Duration::from_millis(15)) {
            Ok(job) => handle_job(pdfium, job, &mut docs, &mut prefetch_q, &cache),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn handle_job(
    pdfium: &'static Pdfium,
    job: Job,
    docs: &mut HashMap<String, PdfDocument<'static>>,
    prefetch_q: &mut VecDeque<PrefetchItem>,
    cache: &Arc<Mutex<LruCache>>,
) {
    match job {
        Job::Open {
            session_id,
            path,
            password,
            reply,
        } => {
            let res = open_on_worker(&session_id, &path, password.as_deref(), pdfium, docs);
            let _ = reply.send(res);
        }
        Job::Close { session_id } => {
            docs.remove(&session_id);
            prefetch_q.retain(|(sid, _, _)| sid != &session_id);
            cache.lock().remove_session(&session_id);
        }
        Job::Render {
            session_id,
            page,
            width,
            tag,
            reply,
        } => {
            let key = (session_id.clone(), page, width, tag);
            let cached_opt = cache.lock().get(&key);
            let res = if let Some(cached) = cached_opt {
                Ok(cached.as_ref().clone())
            } else {
                match docs.get(&session_id) {
                    Some(doc) => render_page_bytes(doc, page, width, tag).map(|bytes| {
                        let shared = Arc::new(bytes);
                        cache.lock().put_arc(key, shared.clone());
                        shared.as_ref().clone()
                    }),
                    None => Err("PDF 文档未打开".to_string()),
                }
            };
            let _ = reply.send(res);
        }
        Job::Prefetch {
                session_id,
                pages,
                width,
            } => {
                let width_px = norm_width(width);
                for page in pages {
                    if prefetch_q.len() >= MAX_PREFETCH_QUEUE {
                        break;
                    }
                    let key: CacheKey = (session_id.clone(), page, width_px, TAG_DEFAULT);
                    if cache.lock().contains_key(&key) {
                        continue;
                    }
                    if prefetch_q
                        .iter()
                        .any(|(s, p, w)| s == &session_id && *p == page && *w == width_px)
                    {
                        continue;
                    }
                    prefetch_q.push_back((session_id.clone(), page, width_px));
                }
            }

        Job::PageInfo {
            session_id,
            page,
            reply,
        } => {
            let _ = reply.send(page_info_job(docs, &session_id, page));
        }
        Job::Search {
            session_id,
            query,
            max_results,
            case_sensitive,
            reply,
        } => {
            let res = search_job(docs, &session_id, &query, max_results, case_sensitive);
            let _ = reply.send(res);
        }
        Job::RenderStandalone { path, width, reply } => {
            let res = (|| -> Result<Vec<u8>, String> {
                let doc = pdfium
                    .load_pdf_from_file(&path, None)
                    .map_err(|e| match e {
                        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => {
                            LOCKED_MESSAGE.to_string()
                        }
                        other => format!("[UNSUPPORTED]无法打开封面 PDF：{}", other),
                    })?;
                render_page_bytes(&doc, 0, width, TAG_PNG)
            })();
            let _ = reply.send(res);
        }
    }
}

fn open_on_worker(
    session_id: &str,
    path: &Path,
    password: Option<&str>,
    pdfium: &'static Pdfium,
    docs: &mut HashMap<String, PdfDocument<'static>>,
) -> Result<PdfMeta, String> {
    let doc = pdfium
        .load_pdf_from_file(path, password)
        .map_err(|e| match e {
            PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => {
                LOCKED_MESSAGE.to_string()
            }
            PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::SecurityError) => {
                format!("{}（安全策略限制）", LOCKED_MESSAGE)
            }
            other => format!("[UNSUPPORTED]无法打开 PDF 文件：{}", other),
        })?;
    let meta = build_meta(&doc);
    docs.insert(session_id.to_string(), doc);
    Ok(meta)
}

fn build_meta(doc: &PdfDocument<'_>) -> PdfMeta {
    let page_count = doc.pages().len().max(0) as usize;
    let mut page_labels = Vec::with_capacity(page_count);
    let mut page_sizes = Vec::with_capacity(page_count);
    for i in 0..page_count {
        if let Ok(page) = doc.pages().get(i as PdfPageIndex) {
            page_labels.push(page_label(&page, i));
            let (w, h, _) = display_size(&page);
            page_sizes.push([w, h]);
        } else {
            page_labels.push((i + 1).to_string());
            page_sizes.push([0.0, 0.0]);
        }
    }
    let mut outline = Vec::new();
    let mut count = 0usize;
    let mut cur = doc.bookmarks().root();
    while let Some(bm) = cur {
        if count >= MAX_OUTLINE_NODES {
            break;
        }
        if let Some(item) = build_outline(&bm, 0, &mut count) {
            outline.push(item);
        }
        cur = bm.next_sibling();
    }
    PdfMeta {
        page_count,
        page_labels,
        page_sizes,
        outline,
    }
}

fn bookmark_target_page(bm: &PdfBookmark<'_>) -> usize {
    if let Some(dest) = bm.destination() {
        if let Ok(idx) = dest.page_index() {
            if idx >= 0 {
                return idx as usize;
            }
        }
    }
    // Many generators emit /A (GoTo action) instead of direct /Dest.
    if let Some(action) = bm.action() {
        if let Some(local) = action.as_local_destination_action() {
            if let Ok(dest) = local.destination() {
                if let Ok(idx) = dest.page_index() {
                    if idx >= 0 {
                        return idx as usize;
                    }
                }
            }
        }
    }
    0
}

fn build_outline(
    bm: &PdfBookmark<'_>,
    depth: usize,
    count: &mut usize,
) -> Option<PdfOutlineItem> {
    if depth >= MAX_OUTLINE_DEPTH || *count >= MAX_OUTLINE_NODES {
        return None;
    }
    *count += 1;
    let label = bm.title().unwrap_or_default();
    let page = bookmark_target_page(bm);
    let mut children = Vec::new();
    if depth + 1 < MAX_OUTLINE_DEPTH {
        let mut cur = bm.first_child();
        while let Some(child) = cur {
            if *count >= MAX_OUTLINE_NODES {
                break;
            }
            if let Some(item) = build_outline(&child, depth + 1, count) {
                children.push(item);
            }
            cur = child.next_sibling();
        }
    }
    Some(PdfOutlineItem {
        label,
        page,
        children,
    })
}

fn render_page_bytes(
    doc: &PdfDocument<'_>,
    page_index: usize,
    width_px: u32,
    tag: u8,
) -> Result<Vec<u8>, String> {
    let page_count = doc.pages().len().max(0) as usize;
    if page_index >= page_count {
        return Err(format!("页码超出范围: {page_index}"));
    }
    let page = doc
        .pages()
        .get(page_index as PdfPageIndex)
        .map_err(|e| format!("读取页面失败: {}", e))?;
    let (w_pt, h_pt, _) = display_size(&page);
    if w_pt <= 0.0 || h_pt <= 0.0 {
        return Err("PDF 页面尺寸无效".to_string());
    }
    let target_w = norm_width(width_px) as i32;
    let target_h = ((target_w as f64) * h_pt / w_pt).round().max(1.0) as i32;

    if tag == TAG_PNG {
        // FPDF_RenderPageBitmap (used internally by render_with_config) scales the rotated
        // page into target_w x target_h with rotate=0 applying intrinsic page rotation.
        let config = PdfRenderConfig::new()
            .set_target_size(target_w, target_h)
            .set_format(PdfBitmapFormat::BGRA)
            .set_reverse_byte_order(true)
            .render_annotations(true);
        let bitmap = page
            .render_with_config(&config)
            .map_err(|e| format!("PDF 渲染失败: {}", e))?;
        let rgba = bitmap.as_rgba_bytes();
        let bw = bitmap.width().max(1) as u32;
        let bh = bitmap.height().max(1) as u32;
        if rgba.len() < (bw as usize) * (bh as usize) * 4 {
            return Err("PDF 位图缓冲区尺寸异常".to_string());
        }
        let mut out = Vec::with_capacity((bw as usize) * (bh as usize) / 3);
        image::codecs::png::PngEncoder::new_with_quality(
            Cursor::new(&mut out),
            image::codecs::png::CompressionType::Fast,
            image::codecs::png::FilterType::Sub,
        )
        .write_image(&rgba, bw, bh, image::ExtendedColorType::Rgba8)
        .map_err(|e| format!("PNG 编码失败: {}", e))?;
        Ok(out)
    } else {
        let config = PdfRenderConfig::new()
            .set_target_size(target_w, target_h)
            .set_format(PdfBitmapFormat::BGRx)
            .set_reverse_byte_order(false)
            .render_annotations(true);
        let bitmap = page
            .render_with_config(&config)
            .map_err(|e| format!("PDF 渲染失败: {}", e))?;
        let rgba = bitmap.as_rgba_bytes();
        let bw = bitmap.width().max(1) as u32;
        let bh = bitmap.height().max(1) as u32;
        encode_bmp24_from_rgba(&rgba, bw, bh)
    }
}

/// Encode 24-bit uncompressed BMP (bottom-up rows, BI_RGB) from top-down RGBA bytes.
/// Avoids PNG deflate on the Rust side and PNG inflate in WebView2 on every page turn.
fn encode_bmp24_from_rgba(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return Err("RGBA 数据长度与尺寸不匹配".to_string());
    }
    let row_bytes = w * 3;
    let stride = (row_bytes + 3) & !3;
    let pad_len = stride - row_bytes;
    let img_size = stride * h;
    let file_size = 54 + img_size;
    let mut out = Vec::with_capacity(file_size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(file_size as u32).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(h as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&(img_size as u32).to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    debug_assert_eq!(out.len(), 54);
    let pad = [0u8; 3];
    for y in (0..h).rev() {
        let row = &rgba[y * w * 4..(y + 1) * w * 4];
        for px in row.chunks_exact(4) {
            out.push(px[2]);
            out.push(px[1]);
            out.push(px[0]);
        }
        if pad_len > 0 {
            out.extend_from_slice(&pad[..pad_len]);
        }
    }
    Ok(out)
}

fn page_info_job(
    docs: &HashMap<String, PdfDocument<'static>>,
    session_id: &str,
    page_index: usize,
) -> Result<PdfPageInfo, String> {
    let doc = docs
        .get(session_id)
        .ok_or_else(|| "PDF 文档未打开".to_string())?;
    if page_index >= doc.pages().len().max(0) as usize {
        return Err(format!("页码超出范围: {page_index}"));
    }
    let page = doc
        .pages()
        .get(page_index as PdfPageIndex)
        .map_err(|e| format!("读取页面失败: {}", e))?;
    let (width_pt, height_pt, rotation) = display_size(&page);
    let label = page_label(&page, page_index);
    let text_length = page.text().map(|t| t.len().max(0) as usize).unwrap_or(0);
    Ok(PdfPageInfo {
        page_index,
        label,
        width_pt,
        height_pt,
        rotation,
        text_length,
    })
}

fn clean_snippet(raw: &str) -> String {
    let joined = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.chars().take(160).collect()
}

fn same_rect(a: &[f64; 4], b: &[f64; 4]) -> bool {
    (0..4).all(|i| (a[i] - b[i]).abs() < 1e-3)
}

/// Convert PDFium unrotated user-space PdfRect bounds into normalized [x, y, w, h]
/// relative to the displayed (rotated) page image top-left corner.
fn norm_rect(r: &PdfRect, pw_unrot: f64, ph_unrot: f64, rot_deg: i32) -> Option<[f64; 4]> {
    if pw_unrot <= 0.0 || ph_unrot <= 0.0 || !pw_unrot.is_finite() || !ph_unrot.is_finite() {
        return None;
    }
    let left = r.left().value as f64;
    let right = r.right().value as f64;
    let top = r.top().value as f64;
    let bottom = r.bottom().value as f64;
    let nx = left / pw_unrot;
    let ny = (ph_unrot - top) / ph_unrot;
    let nw = (right - left) / pw_unrot;
    let nh = (top - bottom) / ph_unrot;
    let raw = match rot_deg.rem_euclid(360) {
        90 => [1.0 - ny - nh, nx, nh, nw],
        180 => [1.0 - nx - nw, 1.0 - ny - nh, nw, nh],
        270 => [ny, 1.0 - nx - nw, nh, nw],
        _ => [nx, ny, nw, nh],
    };
    if !raw.iter().all(|v| v.is_finite()) {
        return None;
    }
    let x = raw[0].clamp(0.0, 1.0);
    let y = raw[1].clamp(0.0, 1.0);
    let w = raw[2].clamp(0.0, 1.0).min(1.0 - x);
    let h = raw[3].clamp(0.0, 1.0).min(1.0 - y);
    if w < 1e-4 || h < 1e-4 {
        return None;
    }
    Some([x, y, w, h])
}

fn context_snippet(full_text: &str, query: &str, case_sensitive: bool) -> Option<String> {
    let hay = if case_sensitive {
        full_text.to_string()
    } else {
        full_text.to_lowercase()
    };
    let needle = if case_sensitive {
        query.to_string()
    } else {
        query.to_lowercase()
    };
    let byte_pos = hay.find(&needle)?;
    let char_off = hay[..byte_pos].chars().count();
    let chars: Vec<char> = full_text.chars().collect();
    let total = chars.len();
    let start = char_off.saturating_sub(36);
    let end = (char_off + query.chars().count() + 64).min(total);
    let mut s: String = chars[start..end].iter().collect();
    if start > 0 {
        s.insert(0, '…');
    }
    if end < total {
        s.push('…');
    }
    Some(clean_snippet(&s))
}

fn search_job(
    docs: &HashMap<String, PdfDocument<'static>>,
    session_id: &str,
    query: &str,
    max_results: usize,
    case_sensitive: bool,
) -> Result<Vec<PdfSearchHit>, String> {
    let q = query.trim();
    if q.is_empty() || max_results == 0 {
        return Ok(Vec::new());
    }
    let doc = docs
        .get(session_id)
        .ok_or_else(|| "PDF 文档未打开".to_string())?;
    let page_count = doc.pages().len().max(0) as usize;
    let options = PdfSearchOptions::new().match_case(case_sensitive);
    let mut hits: Vec<PdfSearchHit> = Vec::new();

    for page_index in 0..page_count {
        if hits.len() >= max_results {
            break;
        }
        let Ok(page) = doc.pages().get(page_index as PdfPageIndex) else {
            continue;
        };
        let Ok(text) = page.text() else {
            continue;
        };
        let Ok(searcher) = text.search(q, &options) else {
            continue;
        };
        let (_, _, rot_deg) = display_size(&page);
        // Unrotated page dimensions for normalizing FPDFText_GetRect user-space bounds.
        let disp_w = page.width().value as f64;
        let disp_h = page.height().value as f64;
        let (pw_u, ph_u) = if rot_deg % 180 != 0 {
            (disp_h, disp_w)
        } else {
            (disp_w, disp_h)
        };
        let mut page_full_text: Option<String> = None;
        let mut match_budget = 3000usize;
        while match_budget > 0 {
            match_budget -= 1;
            let Some(segments) = searcher.find_next() else {
                break;
            };
            if segments.is_empty() {
                break;
            }
            let mut rects: Vec<[f64; 4]> = Vec::new();
            let mut seg_texts: Vec<String> = Vec::new();
            for seg in segments.iter() {
                seg_texts.push(seg.text());
                if rects.len() < 256 {
                    if let Some(rect) = norm_rect(&seg.bounds(), pw_u, ph_u, rot_deg) {
                        if !rects.iter().any(|old| same_rect(old, &rect)) {
                            rects.push(rect);
                        }
                    }
                }
            }
            if rects.is_empty() {
                continue;
            }
            if hits.len() >= max_results
                && !hits.iter().any(|h| h.page_index == page_index)
            {
                break;
            }
            let full = page_full_text.get_or_insert_with(|| text.all());
            let snippet = context_snippet(full, q, case_sensitive).unwrap_or_else(|| {
                let s = clean_snippet(&seg_texts.join(" "));
                if s.is_empty() {
                    q.to_string()
                } else {
                    s
                }
            });
            if let Some(hit) = hits.iter_mut().find(|h| h.page_index == page_index) {
                for r in rects {
                    if hit.rects.len() >= 512 {
                        break;
                    }
                    if !hit.rects.iter().any(|old| same_rect(old, &r)) {
                        hit.rects.push(r);
                    }
                }
            } else {
                hits.push(PdfSearchHit {
                    page_index,
                    snippet,
                    rects,
                });
            }
        }
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn assemble_pdf(objects: &[(u32, Vec<u8>)], root_id: u32, encrypt_id: Option<u32>, file_id: &[u8; 16]) -> Vec<u8> {
        let map: BTreeMap<u32, Vec<u8>> = objects.iter().cloned().collect();
        let max_id = *map.keys().max().unwrap_or(&root_id);
        let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut offsets = vec![0usize; (max_id + 1) as usize];
        for (&id, body) in &map {
            offsets[id as usize] = out.len();
            out.extend_from_slice(format!("{} 0 obj\n", id).as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref_pos = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", max_id + 1).as_bytes());
        for i in 1..=max_id as usize {
            let off = offsets[i];
            if off == 0 {
                out.extend_from_slice(b"0000000000 00000 f \n");
            } else {
                out.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
            }
        }
        let id_hex: String = file_id.iter().map(|b| format!("{:02X}", b)).collect();
        let enc_str = encrypt_id
            .map(|e| format!(" /Encrypt {} 0 R", e))
            .unwrap_or_default();
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root {} 0 R /ID [<{}><{}>]{} >>\nstartxref\n{}\n%%EOF\n",
                max_id + 1, root_id, id_hex, id_hex, enc_str, xref_pos
            )
            .as_bytes(),
        );
        out
    }

    fn stream_obj(content: &[u8]) -> Vec<u8> {
        let mut v = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
        v.extend_from_slice(content);
        v.extend_from_slice(b"\nendstream");
        v
    }

    fn synthetic_test_pdf() -> Vec<u8> {
        let mut objs: Vec<(u32, Vec<u8>)> = Vec::new();
        objs.push((1, b"<< /Type /Catalog /Pages 2 0 R /Outlines 20 0 R >>".to_vec()));
        objs.push((2, b"<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R 6 0 R] /Count 4 >>".to_vec()));
        objs.push((3, b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 10 0 R >> >> /Contents 11 0 R >>".to_vec()));
        objs.push((4, b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Rotate 90 /Resources << /Font << /F1 10 0 R >> >> /Contents 12 0 R >>".to_vec()));
        objs.push((5, b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 10 0 R >> >> /Contents 13 0 R >>".to_vec()));
        objs.push((6, b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 10 0 R >> >> /Contents 14 0 R >>".to_vec()));
        objs.push((10, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec()));
        objs.push((11, stream_obj(b"1 1 1 rg 0 0 612 792 re f 1 0 0 rg 0 642 150 150 re f 0 0 1 rg 462 0 150 150 re f BT /F1 24 Tf 1 0 0 1 60 500 Tm (Page 1 Hello ReadBook keyword) Tj ET\n")));
        objs.push((12, stream_obj(b"BT /F1 24 Tf 1 0 0 1 60 500 Tm (Page 2 rotated keyword) Tj ET\n")));
        objs.push((13, stream_obj(b"BT /F1 20 Tf 1 0 0 1 72 700 Tm (keyword alpha line one) Tj 0 -60 Td (keyword beta keyword gamma) Tj ET\n")));
        objs.push((14, stream_obj(b"BT /F1 24 Tf 1 0 0 1 60 500 Tm (Page 4 omega) Tj ET\n")));
        objs.push((20, b"<< /Type /Outlines /First 21 0 R /Last 22 0 R /Count 3 >>".to_vec()));
        objs.push((21, b"<< /Title (Chapter One) /Parent 20 0 R /Next 22 0 R /First 23 0 R /Last 23 0 R /Count 1 /Dest [3 0 R /Fit] >>".to_vec()));
        objs.push((22, b"<< /Title (Chapter Two) /Parent 20 0 R /Prev 21 0 R /Dest [5 0 R /Fit] >>".to_vec()));
        objs.push((23, b"<< /Title (Sub One) /Parent 21 0 R /Dest [4 0 R /Fit] >>".to_vec()));
        assemble_pdf(&objs, 1, None, &[0x11; 16])
    }

    // --- Minimal RC4 + PDF Standard Security Handler R2 (40-bit) for password test ---

    fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
        let mut s = [0u8; 256];
        for (i, item) in s.iter_mut().enumerate() {
            *item = i as u8;
        }
        let mut j = 0usize;
        for i in 0..256 {
            j = (j + s[i] as usize + key[i % key.len()] as usize) & 0xff;
            s.swap(i, j);
        }
        let mut i = 0usize;
        let mut j2 = 0usize;
        let mut out = Vec::with_capacity(data.len());
        for &b in data {
            i = (i + 1) & 0xff;
            j2 = (j2 + s[i] as usize) & 0xff;
            s.swap(i, j2);
            let k = s[(s[i] as usize + s[j2] as usize) & 0xff];
            out.push(b ^ k);
        }
        out
    }

    fn rc4_pdf_encrypt_stream_key(file_key: &[u8], obj_num: u32, plain: &[u8]) -> Vec<u8> {
        let mut input = file_key.to_vec();
        input.extend_from_slice(&obj_num.to_le_bytes()[0..3]);
        input.extend_from_slice(&[0, 0]); // generation 0 (2 bytes LE)
        let h = md5::compute(&input);
        rc4(&h.0[..10], plain)
    }

    fn encrypted_pdf(password: &str) -> Vec<u8> {
        let pad: [u8; 32] = [
            0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
            0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
        ];
        let file_id = [0x42u8; 16];
        let perm: i32 = -4;
        let mut pw_pad = vec![0u8; 32];
        for i in 0..32 {
            if i < password.len() {
                pw_pad[i] = password.as_bytes()[i];
            } else {
                pw_pad[i] = pad[i - password.len()];
            }
        }

        // O value: owner == user password here.
        let owner_key_full = md5::compute(&pw_pad);
        let o_val = rc4(&owner_key_full.0[..5], &pw_pad);

        // File key: MD5(pad_pw || O || P_le || file_id)[0..5]
        let mut key_input = pw_pad.clone();
        key_input.extend_from_slice(&o_val);
        key_input.extend_from_slice(&perm.to_le_bytes());
        key_input.extend_from_slice(&file_id);
        let fk = md5::compute(&key_input);
        let file_key = fk.0[..5].to_vec();
        // PDF spec Algorithm 3.4: U = RC4(file_key, standard_32_byte_padding_string)
        let u_val = rc4(&file_key, &pad);

        let enc_dict = format!(
            "<< /Filter /Standard /V 1 /Length 40 /R 2 /O <{}> /U <{}> /P {} >>",
            o_val.iter().map(|b| format!("{:02X}", b)).collect::<String>(),
            u_val.iter().map(|b| format!("{:02X}", b)).collect::<String>(),
            perm
        );

        let stream0 = rc4_pdf_encrypt_stream_key(&file_key, 11, b"BT /F1 24 Tf 1 0 0 1 72 700 Tm (SecretDocument Alpha) Tj ET\n");
        let stream1 = rc4_pdf_encrypt_stream_key(&file_key, 12, b"BT /F1 24 Tf 1 0 0 1 72 700 Tm (SecretDocument Beta) Tj ET\n");

        let mut objs: Vec<(u32, Vec<u8>)> = Vec::new();
        objs.push((1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()));
        objs.push((2, b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>".to_vec()));
        objs.push((3, b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 10 0 R >> >> /Contents 11 0 R >>".to_vec()));
        objs.push((4, b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 10 0 R >> >> /Contents 12 0 R >>".to_vec()));
        objs.push((10, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec()));
        objs.push((11, stream_obj(&stream0)));
        objs.push((12, stream_obj(&stream1)));
        objs.push((30, enc_dict.into_bytes()));
        assemble_pdf(&objs, 1, Some(30), &file_id)
    }

    fn pixel_rgb(img: &image::RgbaImage, fx: f64, fy: f64) -> (u8, u8, u8) {
        let x = ((fx * img.width() as f64) as u32).min(img.width() - 1);
        let y = ((fy * img.height() as f64) as u32).min(img.height() - 1);
        let p = img.get_pixel(x, y);
        (p[0], p[1], p[2])
    }

    #[test]
    fn pdfium_engine_render_bmp_png_outline_pageinfo_and_search() {
        let tmp = tempfile::tempdir().unwrap();
        let pdf_path = tmp.path().join("synthetic.pdf");
        std::fs::write(&pdf_path, synthetic_test_pdf()).unwrap();

        let mgr = PdfManager::new();
        let t0 = std::time::Instant::now();
        let meta = mgr.open_document("t", &pdf_path, None).expect("open synthetic PDF");
        eprintln!("pdfium open_document ms: {:.2}", t0.elapsed().as_secs_f64() * 1000.0);

        assert_eq!(meta.page_count, 4);
        assert_eq!(meta.page_labels.len(), 4);
        assert_eq!(meta.page_sizes.len(), 4);
        assert!((meta.page_sizes[0][0] - 612.0).abs() < 0.5);
        assert!((meta.page_sizes[0][1] - 792.0).abs() < 0.5);
        // Page 1 has /Rotate 90 so displayed width/height must be swapped.
        assert!((meta.page_sizes[1][0] - 792.0).abs() < 0.5);
        assert!((meta.page_sizes[1][1] - 612.0).abs() < 0.5);

        assert_eq!(meta.outline.len(), 2, "expected 2 top-level bookmarks, got {:?}", meta.outline);
        assert_eq!(meta.outline[0].label, "Chapter One");
        assert_eq!(meta.outline[0].page, 0);
        assert_eq!(meta.outline[0].children.len(), 1);
        assert_eq!(meta.outline[0].children[0].label, "Sub One");
        assert_eq!(meta.outline[0].children[0].page, 1);
        assert_eq!(meta.outline[1].label, "Chapter Two");
        assert_eq!(meta.outline[1].page, 2);

        let info1 = mgr.page_info("t", 1).expect("page_info page 1");
        assert!((info1.width_pt - 792.0).abs() < 0.5);
        assert!((info1.height_pt - 612.0).abs() < 0.5);
        assert_eq!(info1.rotation, 90);
        assert!(info1.text_length > 5);

        // PNG check + red/blue corner colors (top-left red, bottom-right blue).
        let t_png = std::time::Instant::now();
        let png = mgr.render_png("t", 0, 800).expect("render_png");
        let png_ms = t_png.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(&png[..4], &[0x89, b'P', b'N', b'G']);
        let dyn_png = image::load_from_memory(&png).expect("decode PNG");
        let rgba_png = dyn_png.to_rgba8();
        assert_eq!(rgba_png.width(), 800);
        let expected_h: u32 = ((800.0_f64 * 792.0 / 612.0).round()) as u32;
        assert!((rgba_png.height() as i64 - expected_h as i64).abs() <= 2);
        let (tr, tg, tb) = pixel_rgb(&rgba_png, 0.12, 0.08);
        assert!(tr > 180 && tg < 90 && tb < 90, "top-left should be red, got {:?}", (tr, tg, tb));
        let (br, bg, bb) = pixel_rgb(&rgba_png, 0.88, 0.93);
        assert!(bb > 180 && br < 90 && bg < 90, "bottom-right should be blue, got {:?}", (br, bg, bb));

        // BMP check + red/blue corner colors (proves BMP header/stride/row order/channels).
        let t_bmp = std::time::Instant::now();
        let bmp = mgr.render_bmp("t", 0, 800).expect("render_bmp");
        let bmp_ms = t_bmp.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(&bmp[..2], b"BM");
        let dyn_bmp = image::load_from_memory(&bmp).expect("decode BMP");
        let rgba_bmp = dyn_bmp.to_rgba8();
        assert_eq!(rgba_bmp.width(), 800);
        assert!((rgba_bmp.height() as i64 - expected_h as i64).abs() <= 2);
        let (tr2, tg2, tb2) = pixel_rgb(&rgba_bmp, 0.12, 0.08);
        assert!(tr2 > 180 && tg2 < 90 && tb2 < 90, "BMP top-left should be red, got {:?}", (tr2, tg2, tb2));
        let (br2, bg2, bb2) = pixel_rgb(&rgba_bmp, 0.88, 0.93);
        assert!(bb2 > 180 && br2 < 90 && bg2 < 90, "BMP bottom-right should be blue, got {:?}", (br2, bg2, bb2));

        // Cached render is instant and identical.
        let t_cached = std::time::Instant::now();
        let bmp2 = mgr.render_bmp("t", 0, 800).expect("cached render_bmp");
        let cached_ms = t_cached.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(bmp, bmp2);
        eprintln!("pdfium first png={:.1}ms, first bmp={:.1}ms, cached bmp={:.3}ms (bmp size={}B, png size={}B)", png_ms, bmp_ms, cached_ms, bmp.len(), png.len());

        // Rotated page render dimensions match display aspect.
        let bmp_rot = mgr.render_bmp("t", 1, 1000).expect("render rotated page");
        let img_rot = image::load_from_memory(&bmp_rot).expect("decode rotated BMP").to_rgba8();
        assert_eq!(img_rot.width(), 1008);
        let exp_rot_h: u32 = (1008.0_f64 * 612.0 / 792.0).round() as u32;
        assert!((img_rot.height() as i64 - exp_rot_h as i64).abs() <= 2);

        // Search finds matches with normalized rects and groups multiple rects per page.
        let hits = mgr.search("t", "keyword", 20, false).expect("pdf search");
        assert!(!hits.is_empty(), "expected search hits for keyword");
        assert!(hits.len() <= 20);
        for h in &hits {
            assert!(!h.rects.is_empty(), "hit on page {} has no rects", h.page_index);
            for r in &h.rects {
                assert!(r.iter().all(|v| *v >= 0.0 && *v <= 1.0), "rect out of [0,1]: {:?}", r);
                assert!(r[0] + r[2] <= 1.001 && r[1] + r[3] <= 1.001);
            }
        }
        let p2_hit = hits.iter().find(|h| h.page_index == 2).expect("page 2 hit");
        assert!(p2_hit.rects.len() >= 2, "page 2 has multiple keyword lines, expected >=2 rects, got {:?}", p2_hit.rects);

        // Prefetch neighbor pages into default cache.
        mgr.prefetch("t", &[2, 3], 800);
        std::thread::sleep(Duration::from_millis(300));
        let _ = mgr.render_bmp("t", 2, 800).expect("render prefetched page 2");

        // Cover PNG standalone render.
        let cover = mgr.render_cover_png(&pdf_path, 360).expect("cover png");
        assert_eq!(&cover[..4], &[0x89, b'P', b'N', b'G']);

        mgr.close_document("t");
        // After close, render fails cleanly.
        assert!(mgr.render_png("t", 0, 800).is_err());
    }

    #[test]
    fn pdfium_password_protected_pdf_locks_and_unlocks() {
        let tmp = tempfile::tempdir().unwrap();
        let pdf_path = tmp.path().join("locked.pdf");
        std::fs::write(&pdf_path, encrypted_pdf("secret123")).unwrap();

        let mgr = PdfManager::new();
        let err_none = mgr.open_document("e0", &pdf_path, None).expect_err("no password must fail");
        assert!(err_none.starts_with("[LOCKED]"), "expected LOCKED error, got {}", err_none);

        let err_bad = mgr.open_document("e1", &pdf_path, Some("wrong-pass")).expect_err("bad password must fail");
        assert!(err_bad.starts_with("[LOCKED]"), "expected LOCKED error for bad pw, got {}", err_bad);

        let meta = mgr
            .open_document("e2", &pdf_path, Some("secret123"))
            .expect("correct password unlocks");
        assert_eq!(meta.page_count, 2);
        let png = mgr.render_png("e2", 0, 800).expect("render unlocked page");
        assert_eq!(&png[..4], &[0x89, b'P', b'N', b'G']);
        let hits = mgr.search("e2", "SecretDocument", 10, false).expect("search encrypted content");
        assert!(!hits.is_empty(), "search inside decrypted PDF should find text");
        mgr.close_document("e2");
    }
}

#[cfg(test)]
mod cache_budget_tests {
    use super::*;
    fn key(s: &str, page: usize) -> CacheKey { (s.to_string(), page, 800, TAG_DEFAULT) }

    #[test]
    fn byte_budget_evicts_oldest_first_and_tracks_total_bytes() {
        let mut c = LruCache::with_limits(1000, 100);
        for i in 0..3 { c.put(key("s1", i), vec![i as u8; 300]); }
        assert_eq!(c.total_bytes, 900);
        c.put(key("s1", 3), vec![9u8; 300]);
        assert_eq!(c.total_bytes, 900);
        assert_eq!(c.entries.len(), 3);
        assert!(c.get(&key("s1", 0)).is_none());
        assert!(c.get(&key("s1", 3)).is_some());
    }

    #[test]
    fn replacing_key_does_not_double_count_bytes() {
        let mut c = LruCache::with_limits(1000, 10);
        c.put(key("s1", 0), vec![1u8; 400]);
        c.put(key("s1", 0), vec![2u8; 600]);
        assert_eq!(c.total_bytes, 600);
        assert_eq!(c.entries.len(), 1);
    }

    #[test]
    fn lru_recency_protects_recently_accessed_page() {
        let mut c = LruCache::with_limits(1000, 10);
        c.put(key("s1", 0), vec![1u8; 400]);
        c.put(key("s1", 1), vec![2u8; 400]);
        let _ = c.get(&key("s1", 0));
        c.put(key("s1", 2), vec![3u8; 400]);
        assert!(c.get(&key("s1", 0)).is_some());
        assert!(c.get(&key("s1", 1)).is_none());
        assert!(c.total_bytes <= 1000);
    }

    #[test]
    fn remove_session_reclaims_only_its_bytes() {
        let mut c = LruCache::with_limits(5000, 50);
        c.put(key("s1", 0), vec![1u8; 500]);
        c.put(key("s2", 0), vec![2u8; 700]);
        c.put(key("s1", 1), vec![3u8; 300]);
        c.remove_session("s1");
        assert_eq!(c.total_bytes, 700);
        assert_eq!(c.entries.len(), 1);
    }

    #[test]
    fn oversized_single_page_stays_resident_without_infinite_loop() {
        let mut c = LruCache::with_limits(100, 10);
        c.put(key("s1", 0), vec![7u8; 500]);
        assert_eq!(c.total_bytes, 500);
        assert_eq!(c.get(&key("s1", 0)).map(|b| b.len()), Some(500));
    }
}
