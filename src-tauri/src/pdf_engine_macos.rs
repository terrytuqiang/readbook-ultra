// macOS PDFKit native PDF engine (compiled only on macOS; selected by pdf_engine facade).
#![allow(unused_unsafe)]

use std::collections::{HashMap, VecDeque};
use std::ffi::CStr;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::Arc;
use std::time::Duration;

use objc2::rc::{autoreleasepool, Retained};
use objc2::AllocAnyThread;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
use objc2_foundation::{
    NSData, NSDictionary, NSRect, NSSize, NSString, NSStringCompareOptions, NSURL,
};
use objc2_pdf_kit::{PDFDisplayBox, PDFDocument, PDFOutline, PDFPage, PDFSelection};
use parking_lot::Mutex;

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

type CacheKey = (String, usize, u32);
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

fn enqueue_prefetch(
    prefetch_q: &mut VecDeque<PrefetchItem>,
    cache: &LruCache,
    session_id: &str,
    pages: Vec<usize>,
    width: u32,
) {
    for page in pages {
        if prefetch_q.len() >= MAX_PREFETCH_QUEUE {
            break;
        }
        let key: CacheKey = (session_id.to_string(), page, width);
        if cache.contains_key(&key) {
            continue;
        }
        if prefetch_q
            .iter()
            .any(|(s, p, w)| s == session_id && *p == page && *w == width)
        {
            continue;
        }
        prefetch_q.push_back((session_id.to_string(), page, width));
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
            .name("rb-pdfkit-worker".to_string())
            .spawn(move || worker_loop(rx, worker_cache))
            .expect("无法启动 PDFKit 工作线程");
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
        let width = norm_width(width_px);
        let key = (session_id.to_string(), page_index, width);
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
                reply,
            })
            .map_err(|_| "PDF 工作线程已退出".to_string())?;
        rx.recv_timeout(Duration::from_secs(15))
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

fn ns_to_string(s: &NSString) -> String {
    let ptr = s.UTF8String();
    if ptr.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned()
    }
}

fn nsdata_to_vec(data: &NSData) -> Result<Vec<u8>, String> {
    unsafe {
        let len: usize = objc2::msg_send![data, length];
        if len == 0 {
            return Err("PNG 编码结果为空".to_string());
        }
        let raw: *const std::ffi::c_void = objc2::msg_send![data, bytes];
        let ptr = raw as *const u8;
        if ptr.is_null() {
            return Err("PNG 数据指针为空".to_string());
        }
        Ok(std::slice::from_raw_parts(ptr, len).to_vec())
    }
}

fn page_label(page: &PDFPage, index: usize) -> String {
    unsafe {
        page.label()
            .map(|s| ns_to_string(&s))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| (index + 1).to_string())
    }
}

fn display_size(page: &PDFPage) -> (f64, f64, i32) {
    unsafe {
        let bounds = page.boundsForBox(PDFDisplayBox::MediaBox);
        let rot = page.rotation();
        let mut w = bounds.size.width;
        let mut h = bounds.size.height;
        if rot.rem_euclid(180) != 0 {
            std::mem::swap(&mut w, &mut h);
        }
        (w, h, rot as i32)
    }
}

fn worker_loop(rx: Receiver<Job>, cache: Arc<Mutex<LruCache>>) {
    unsafe {
        let mut docs: HashMap<String, Retained<PDFDocument>> = HashMap::new();
        let mut prefetch_q: VecDeque<PrefetchItem> = VecDeque::new();
        loop {
            for job in rx.try_iter() {
                autoreleasepool(|_| handle_job(job, &mut docs, &mut prefetch_q, &cache));
            }
            if let Some((session_id, page, width)) = prefetch_q.pop_front() {
                autoreleasepool(|_| unsafe {
                    let key = (session_id.clone(), page, width);
                    if cache.lock().get(&key).is_none() {
                        if let Some(doc) = docs.get(&session_id) {
                            if let Ok(bytes) = render_page_png(doc, page, width) {
                                cache.lock().put(key, bytes);
                            }
                        }
                    }
                });
                continue;
            }
            match rx.recv_timeout(Duration::from_millis(15)) {
                Ok(job) => autoreleasepool(|_| handle_job(job, &mut docs, &mut prefetch_q, &cache)),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    }
}

fn handle_job(
    job: Job,
    docs: &mut HashMap<String, Retained<PDFDocument>>,
    prefetch_q: &mut VecDeque<PrefetchItem>,
    cache: &Arc<Mutex<LruCache>>,
) {
    unsafe {
        match job {
            Job::Open {
                session_id,
                path,
                password,
                reply,
            } => {
                let res = open_on_worker(&session_id, &path, password.as_deref(), docs);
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
                reply,
            } => {
                let key = (session_id.clone(), page, width);
                let cached_opt = {
                    let mut guard = cache.lock();
                    guard.get(&key)
                };
                let res = if let Some(cached) = cached_opt {
                    Ok(cached.as_ref().clone())
                } else {
                    match docs.get(&session_id) {
                        Some(doc) => render_page_png(doc, page, width).map(|bytes| {
                            let shared = Arc::new(bytes);
                            cache.lock().put_arc(key, Arc::clone(&shared));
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
                let cache_guard = cache.lock();
                enqueue_prefetch(prefetch_q, &cache_guard, &session_id, pages, width);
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
                let _ = reply.send(render_standalone_job(&path, width));
            }
        }
    }
}

fn open_on_worker(
    session_id: &str,
    path: &Path,
    password: Option<&str>,
    docs: &mut HashMap<String, Retained<PDFDocument>>,
) -> Result<PdfMeta, String> {
    unsafe {
        let path_str = path.to_string_lossy().into_owned();
        let ns_path = NSString::from_str(&path_str);
        let url = NSURL::fileURLWithPath(&ns_path);
        let alloc = PDFDocument::alloc();
        let doc = unsafe { PDFDocument::initWithURL(alloc, &url) }
            .ok_or_else(|| "无法打开 PDF 文件".to_string())?;
        if doc.isLocked() {
            if let Some(pw) = password {
                let ns_pw = NSString::from_str(pw);
                let _ = doc.unlockWithPassword(&ns_pw);
            }
            if doc.isLocked() {
                return Err(LOCKED_MESSAGE.to_string());
            }
        }
        let meta = build_meta(&doc);
        docs.insert(session_id.to_string(), doc);
        Ok(meta)
    }
}

fn build_meta(doc: &PDFDocument) -> PdfMeta {
    unsafe {
        let page_count = doc.pageCount();
        let mut page_labels = Vec::with_capacity(page_count);
        let mut page_sizes = Vec::with_capacity(page_count);
        for i in 0..page_count {
            if let Some(page) = doc.pageAtIndex(i) {
                page_labels.push(page_label(&page, i));
                let (w, h, _) = display_size(&page);
                page_sizes.push([w, h]);
            } else {
                page_labels.push((i + 1).to_string());
                page_sizes.push([0.0, 0.0]);
            }
        }
        let mut outline = Vec::new();
        if let Some(root) = doc.outlineRoot() {
            let mut count = 0usize;
            let n = root.numberOfChildren() as usize;
            for i in 0..n {
                if count >= MAX_OUTLINE_NODES {
                    break;
                }
                if let Some(child) = root.childAtIndex(i) {
                    if let Some(item) = build_outline(doc, &child, 0, &mut count) {
                        outline.push(item);
                    }
                }
            }
        }
        PdfMeta {
            page_count,
            page_labels,
            page_sizes,
            outline,
        }
    }
}

fn build_outline(
    doc: &PDFDocument,
    node: &PDFOutline,
    depth: usize,
    count: &mut usize,
) -> Option<PdfOutlineItem> {
    unsafe {
        if depth >= MAX_OUTLINE_DEPTH || *count >= MAX_OUTLINE_NODES {
            return None;
        }
        *count += 1;
        let label = node.label().map(|s| ns_to_string(&s)).unwrap_or_default();
        let page = node
            .destination()
            .and_then(|dest| dest.page())
            .map(|p| doc.indexForPage(&p))
            .unwrap_or(0);
        let mut children = Vec::new();
        let n = node.numberOfChildren() as usize;
        for i in 0..n {
            if *count >= MAX_OUTLINE_NODES || depth + 1 >= MAX_OUTLINE_DEPTH {
                break;
            }
            if let Some(child) = node.childAtIndex(i) {
                if let Some(item) = build_outline(doc, &child, depth + 1, count) {
                    children.push(item);
                }
            }
        }
        Some(PdfOutlineItem {
            label,
            page,
            children,
        })
    }
}

fn render_page_png(doc: &PDFDocument, page_index: usize, width: u32) -> Result<Vec<u8>, String> {
    unsafe {
        autoreleasepool(|_| unsafe {
            let page = doc
                .pageAtIndex(page_index)
                .ok_or_else(|| format!("页码超出范围: {page_index}"))?;
            let (page_w_pt, page_h_pt, _) = display_size(&page);
            if page_w_pt <= 0.0 || page_h_pt <= 0.0 {
                return Err("PDF 页面尺寸无效".to_string());
            }
            let target_w = norm_width(width) as f64;
            let target_h = (target_w * page_h_pt / page_w_pt).round().max(1.0);
            let img = page.thumbnailOfSize_forBox(
                NSSize {
                    width: target_w,
                    height: target_h,
                },
                PDFDisplayBox::MediaBox,
            );
            let tiff = img
                .TIFFRepresentation()
                .ok_or_else(|| "无法生成 TIFF 图像".to_string())?;
            let rep = NSBitmapImageRep::imageRepWithData(&tiff)
                .ok_or_else(|| "无法创建 NSBitmapImageRep".to_string())?;
            let png = unsafe {
                rep.representationUsingType_properties(
                    NSBitmapImageFileType::PNG,
                    &NSDictionary::new(),
                )
            }
            .ok_or_else(|| "PNG 编码失败".to_string())?;
            nsdata_to_vec(&png)
        })
    }
}

fn render_standalone_job(path: &Path, width: u32) -> Result<Vec<u8>, String> {
    unsafe {
        autoreleasepool(|_| unsafe {
            let path_str = path.to_string_lossy().into_owned();
            let ns_path = NSString::from_str(&path_str);
            let url = NSURL::fileURLWithPath(&ns_path);
            let alloc = PDFDocument::alloc();
            let doc = unsafe { PDFDocument::initWithURL(alloc, &url) }
                .ok_or_else(|| "无法打开封面 PDF".to_string())?;
            if doc.isLocked() {
                return Err(LOCKED_MESSAGE.to_string());
            }
            let res = render_page_png(&doc, 0, width);
            drop(doc);
            res
        })
    }
}

fn page_info_job(
    docs: &HashMap<String, Retained<PDFDocument>>,
    session_id: &str,
    page_index: usize,
) -> Result<PdfPageInfo, String> {
    unsafe {
        let doc = docs
            .get(session_id)
            .ok_or_else(|| "PDF 文档未打开".to_string())?;
        autoreleasepool(|_| unsafe {
            let page = doc
                .pageAtIndex(page_index)
                .ok_or_else(|| format!("页码超出范围: {page_index}"))?;
            let (width_pt, height_pt, rotation) = display_size(&page);
            let label = page_label(&page, page_index);
            let text_length = page
                .string()
                .map(|s| ns_to_string(&s).chars().count())
                .unwrap_or(0);
            Ok(PdfPageInfo {
                page_index,
                label,
                width_pt,
                height_pt,
                rotation,
                text_length,
            })
        })
    }
}

fn clean_snippet(raw: &str) -> String {
    let joined = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.chars().take(160).collect()
}

fn norm_rect(r: &NSRect, b: &NSRect, _rot: isize) -> Option<[f64; 4]> {
    let (bw, bh) = (b.size.width, b.size.height);
    if bw <= 0.0 || bh <= 0.0 || !bw.is_finite() || !bh.is_finite() {
        return None;
    }
    let x = (r.origin.x - b.origin.x) / bw;
    let y = 1.0 - (r.origin.y + r.size.height - b.origin.y) / bh;
    let w = r.size.width / bw;
    let h = r.size.height / bh;
    if ![x, y, w, h].iter().all(|v| v.is_finite()) {
        return None;
    }
    Some([
        x.clamp(0.0, 1.0),
        y.clamp(0.0, 1.0),
        w.clamp(0.0, 1.0),
        h.clamp(0.0, 1.0),
    ])
}

fn same_rect(a: &[f64; 4], b: &[f64; 4]) -> bool {
    (0..4).all(|i| (a[i] - b[i]).abs() < 1e-3)
}

fn search_job(
    docs: &HashMap<String, Retained<PDFDocument>>,
    session_id: &str,
    query: &str,
    max_results: usize,
    case_sensitive: bool,
) -> Result<Vec<PdfSearchHit>, String> {
    unsafe {
        let q = query.trim();
        if q.is_empty() || max_results == 0 {
            return Ok(Vec::new());
        }
        let doc = docs
            .get(session_id)
            .ok_or_else(|| "PDF 文档未打开".to_string())?;
        autoreleasepool(|_| unsafe {
            let ns_query = NSString::from_str(q);
            let options = NSStringCompareOptions(if case_sensitive { 0 } else { 1 });
            let selections = doc.findString_withOptions(&ns_query, options);
            let limit = selections.count().min(max_results.saturating_mul(4));
            let mut hits: Vec<PdfSearchHit> = Vec::new();
            for i in 0..limit {
                if hits.len() >= max_results {
                    break;
                }
                let sel: Retained<PDFSelection> = unsafe { selections.objectAtIndex(i) };
                let snippet = sel
                    .string()
                    .map(|s| clean_snippet(&ns_to_string(&s)))
                    .unwrap_or_default();
                let pages = sel.pages();
                let page_total = pages.count();
                for pi in 0..page_total {
                    let page: Retained<PDFPage> = unsafe { pages.objectAtIndex(pi) };
                    let r = sel.boundsForPage(&page);
                    if r.size.width <= 0.0 || r.size.height <= 0.0 {
                        continue;
                    }
                    let bounds = page.boundsForBox(PDFDisplayBox::MediaBox);
                    let Some(rect) = norm_rect(&r, &bounds, page.rotation()) else {
                        continue;
                    };
                    let page_index = doc.indexForPage(&page);
                    if let Some(hit) = hits.iter_mut().find(|h| h.page_index == page_index) {
                        if !hit.rects.iter().any(|old| same_rect(old, &rect)) {
                            hit.rects.push(rect);
                        }
                    } else {
                        hits.push(PdfSearchHit {
                            page_index,
                            snippet: snippet.clone(),
                            rects: vec![rect],
                        });
                    }
                }
            }
            Ok(hits)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdfkit_engine_real_sample() {
        let path = &std::env::var("RB_TEST_PDF").map(std::path::PathBuf::from).unwrap_or_else(|_| {
            let root = std::env::var("RB_TEST_BOOKS_DIR").unwrap_or_else(|_| format!("{}/Documents/Books", std::env::var("HOME").unwrap_or_default()));
            std::path::PathBuf::from(root).join("中国历史地图集/历史朝代公元对照简表及简介（两种格式）/历史朝代公元对照简表及简介.pdf")
        });
        if !path.exists() {
            return;
        }
        let manager = PdfManager::new();
        let meta = manager
            .open_document("t1", path, None)
            .expect("打开样本 PDF 失败");
        assert_eq!(meta.page_count, 37);

        let png = manager.render_png("t1", 0, 800).expect("渲染第 1 页失败");
        assert!(png.len() > 5000, "PNG 体积异常: {}", png.len());
        assert_eq!(&png[..4], &[0x89, 0x50, 0x4E, 0x47]);
        std::fs::write(std::env::temp_dir().join("rb-ultra-test-pdf-p1.png"), &png).expect("写出测试 PNG 失败");

        let info = manager.page_info("t1", 0).expect("读取页信息失败");
        assert_eq!(info.page_index, 0);
        let hits = manager.search("t1", "朝代", 10, false).expect("搜索失败");
        assert!(hits.len() <= 10);
        manager.close_document("t1");
    }
}

#[cfg(test)]
mod cache_budget_tests {
    use super::*;
    fn key(s: &str, page: usize) -> CacheKey { (s.to_string(), page, 800) }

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

    #[test]
    fn prefetch_queue_caps_at_32_and_dedupes_pages() {
        let mut q: VecDeque<PrefetchItem> = VecDeque::new();
        let c = LruCache::with_limits(1000, 10);
        let pages: Vec<usize> = (0..50).chain(0..50).collect();
        enqueue_prefetch(&mut q, &c, "s1", pages, 800);
        assert_eq!(q.len(), MAX_PREFETCH_QUEUE);
        assert_eq!(MAX_PREFETCH_QUEUE, 32);
        enqueue_prefetch(&mut q, &c, "s1", vec![0, 1, 2], 800);
        assert_eq!(q.len(), MAX_PREFETCH_QUEUE);
    }

    #[test]
    fn prefetch_queue_skips_already_cached_pages() {
        let mut q: VecDeque<PrefetchItem> = VecDeque::new();
        let mut c = LruCache::with_limits(1000, 10);
        c.put(key("s1", 1), vec![1u8; 64]);
        enqueue_prefetch(&mut q, &c, "s1", vec![1, 2], 800);
        assert_eq!(q, vec![("s1".to_string(), 2, 800)]);
    }
}
