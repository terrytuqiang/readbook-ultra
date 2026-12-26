use crate::formats::{open_reflow_backing, Backing};
use crate::util::{clean_section_html, extract_body_inner, html_to_plain, resolve_href};
use fumi_core::PageProgression;
use fumi_epub::{Epub, NavPoint};
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TocItem {
    pub label: String,
    pub href: String,
    pub section_index: usize,
    pub fragment: String,
    pub level: usize,
    pub children: Vec<TocItem>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionSummary {
    pub index: usize,
    pub path: String,
    pub label: String,
    pub weight: usize,
    pub linear: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressInfo {
    pub section_index: i64,
    pub char_offset: i64,
    pub page_index: i64,
    pub percent: f64,
    pub locator_json: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timings {
    pub open_ms: f64,
    pub from_cache: bool,
}

#[cfg(target_os = "macos")]
use crate::pdf_engine::{PdfManager, PdfMeta};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenBookInfo {
    pub session_id: String,
    pub book_id: i64,
    pub format: String,
    pub kind: String,
    pub fixed_layout: bool,
    pub path: String,
    pub title: String,
    pub author: String,
    pub language: String,
    pub cover_url: String,
    pub sections: Vec<SectionSummary>,
    pub toc: Vec<TocItem>,
    pub rtl: bool,
    pub writing_mode_vertical: bool,
    pub progress: ProgressInfo,
    #[cfg(target_os = "macos")]
    pub pdf: Option<PdfMeta>,
    pub timings: Timings,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionPayload {
    pub index: usize,
    pub path: String,
    pub body_html: String,
    pub css_text: String,
    pub plain_text: String,
    pub char_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub section_index: usize,
    pub page_index: i64,
    pub char_offset: i64,
    pub snippet: String,
    pub title: String,
    pub rects: Vec<[f64; 4]>,
}

#[derive(Debug, Clone)]
pub struct VirtualSection {
    pub path: String,
    pub spine_index: usize,
    pub label: String,
    pub weight: usize,
    pub start_byte: usize, // relative to extract_body_inner(raw)
    pub end_byte: usize,   // usize::MAX = whole
}

pub struct SectionCache {
    map: HashMap<usize, SectionPayload>,
    order: VecDeque<usize>,
}

impl SectionCache {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }
    fn get(&mut self, idx: usize) -> Option<SectionPayload> {
        if let Some(v) = self.map.get(&idx).cloned() {
            self.order.retain(|k| *k != idx);
            self.order.push_back(idx);
            Some(v)
        } else {
            None
        }
    }
    fn put(&mut self, idx: usize, val: SectionPayload) {
        if !self.map.contains_key(&idx) {
            self.order.push_back(idx);
        }
        self.map.insert(idx, val);
        while self.order.len() > 8 {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            } else {
                break;
            }
        }
    }
}

pub struct SourceBodyCache {
    map: HashMap<String, Arc<String>>,
    order: VecDeque<String>,
}

impl SourceBodyCache {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }
    fn get(&mut self, key: &str) -> Option<Arc<String>> {
        let v = self.map.get(key).cloned();
        if v.is_some() {
            self.order.retain(|k| k != key);
            self.order.push_back(key.to_string());
        }
        v
    }
    fn put(&mut self, key: String, val: Arc<String>) {
        if !self.map.contains_key(&key) {
            self.order.push_back(key.clone());
        }
        self.map.insert(key, val);
        while self.order.len() > 2 {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            } else {
                break;
            }
        }
    }
}

pub enum OpenBookInner {
    Reflow {
        epub: Mutex<Epub<Backing>>,
        sections: Vec<VirtualSection>,
        linear_flags: Vec<bool>,
        toc: Vec<TocItem>,
        fixed_layout: bool,
        cache: Mutex<SectionCache>,
        source_bodies: Mutex<SourceBodyCache>,
    },
    #[cfg(target_os = "macos")]
    Pdf { meta: PdfMeta },
}

pub struct OpenBook {
    pub session_id: String,
    pub book_id: i64,
    pub original_path: String,
    pub opened_source_path: String,
    pub format: String,
    pub title: String,
    pub author: String,
    pub language: String,
    pub cover_url: String,
    pub rtl: bool,
    pub writing_mode_vertical: bool,
    pub open_ms: f64,
    pub from_cache: bool,
    pub inner: OpenBookInner,
}

fn normalize_full_href(opf_path: &str, href: &str) -> (String, String) {
    let (p1, f1) = resolve_href("", href);
    let (p2, _f2) = resolve_href(opf_path, href);
    // fumi-epub NavPoint.href is documented as full container path; prefer p1, but keep p2 fallback logic at lookup.
    let _ = p2;
    (p1, f1)
}

fn build_raw_toc_tree(
    points: &[NavPoint],
    opf_path: &str,
    level: usize,
    sections: &[VirtualSection],
    anchor_map: &HashMap<String, usize>,
) -> Vec<TocItem> {
    let mut out = Vec::new();
    for p in points {
        let label = p.label.trim().to_string();
        let (path1, frag) = normalize_full_href(opf_path, &p.href);
        let path2 = resolve_href(opf_path, &p.href).0;
        let mut target_sec = find_section_for_path(sections, &path1, &frag, anchor_map);
        if !sections.iter().any(|s| s.path == path1) && path2 != path1 {
            target_sec = find_section_for_path(sections, &path2, &frag, anchor_map);
        }
        let sec = target_sec
            .unwrap_or(0)
            .min(sections.len().saturating_sub(1));
        let children = build_raw_toc_tree(&p.children, opf_path, level + 1, sections, anchor_map);
        out.push(TocItem {
            label: if label.is_empty() {
                "未命名章节".into()
            } else {
                label
            },
            href: p.href.clone(),
            section_index: sec,
            fragment: frag,
            level,
            children,
        });
    }
    out
}

fn find_section_for_path(
    sections: &[VirtualSection],
    path: &str,
    frag: &str,
    anchor_map: &HashMap<String, usize>,
) -> Option<usize> {
    if !frag.is_empty() {
        let key = format!("{}\u{0}{}", path, frag);
        if let Some(&idx) = anchor_map.get(&key) {
            return Some(idx);
        }
    }
    let mut first = None;
    for (i, s) in sections.iter().enumerate() {
        if s.path == path || (s.path.ends_with(path) && !path.is_empty()) {
            if first.is_none() {
                first = Some(i);
            }
        }
    }
    first
}

fn find_cut_positions(body: &str) -> Vec<usize> {
    let lower = body.to_ascii_lowercase();
    let b = lower.as_bytes();
    let mut cuts = vec![0usize];
    let mut last_cut = 0usize;
    let mut i = 0usize;
    const MIN_GAP: usize = 60 * 1024;
    const MAX_GAP: usize = 150 * 1024;
    while i + 4 <= b.len() {
        let at_marker = (b[i] == b'<')
            && (lower[i..].starts_with("<h1")
                || lower[i..].starts_with("<h2")
                || lower[i..].starts_with("<mbp:pagebreak"));
        let since = i.saturating_sub(last_cut);
        if (at_marker && since >= MIN_GAP) || since >= MAX_GAP {
            // Avoid cutting inside a tag: if inside '<'..'>' move past '>'
            let cut = if b[i] == b'<' {
                i
            } else {
                // Find next '<p' or '<' after i
                lower[i..].find('<').map(|off| i + off).unwrap_or(i)
            };
            if cut > last_cut + 1024 {
                cuts.push(cut);
                last_cut = cut;
            }
        }
        let ch = body[i..].chars().next().unwrap_or(' ');
        i += ch.len_utf8();
    }
    if *cuts.last().unwrap_or(&0) < body.len() {
        cuts.push(body.len());
    }
    cuts
}

fn scan_anchors_in_slice(
    body: &str,
    base_offset: usize,
    anchor_map: &mut HashMap<String, usize>,
    sec_idx: usize,
    source_path: &str,
) {
    let bytes = body.as_bytes();
    for prefix in ["id=\"", "id='", "name=\"", "name='"] {
        let mut start = 0usize;
        while let Some(rel) = body[start..].find(prefix) {
            let val_start = start + rel + prefix.len();
            let quote = prefix.as_bytes()[prefix.len() - 1];
            if let Some(end_rel) = bytes[val_start..].iter().position(|&b| b == quote) {
                let id = &body[val_start..val_start + end_rel];
                if !id.is_empty() && id.len() < 200 {
                    let key = format!("{}\u{0}{}", source_path, id);
                    anchor_map.entry(key).or_insert(sec_idx);
                    let _ = base_offset;
                }
                start = val_start + end_rel + 1;
            } else {
                break;
            }
        }
    }
}

fn heading_in_slice(slice_html: &str) -> Option<String> {
    let lower = slice_html.to_ascii_lowercase();
    for tag in ["h1", "h2", "h3"] {
        let open = format!("<{}", tag);
        if let Some(pos) = lower.find(&open) {
            if let Some(gt) = slice_html[pos..].find('>') {
                let close = format!("</{}>", tag);
                if let Some(end) = lower[pos + gt + 1..].find(&close) {
                    let inner = &slice_html[pos + gt + 1..pos + gt + 1 + end];
                    let text = html_to_plain(inner);
                    let t = text.trim();
                    if !t.is_empty() && t.chars().count() <= 70 {
                        return Some(t.to_string());
                    }
                }
            }
        }
    }
    None
}

impl OpenBook {
    pub fn open_reflow(
        session_id: String,
        book_id: i64,
        original_path: String,
        opened_source_path: &Path,
        format_label: &str,
        cover_url: String,
        progress: ProgressInfo,
        cache_dir: &Path,
    ) -> Result<(Self, ProgressInfo), String> {
        let t0 = std::time::Instant::now();
        let built = open_reflow_backing(opened_source_path, format_label, cache_dir)?;
        let from_cache = built.from_cache;
        let open_ms = built.convert_ms;
        let epub = fumi_epub::Epub::open(built.backing)
            .map_err(|e| format!("[UNSUPPORTED]内部书籍读取失败：{}", e))?;
        let fixed_layout =
            epub.package.fixed_layout || epub.package.spine.iter().any(|s| s.fixed_layout);
        let rtl = matches!(epub.page_progression(), PageProgression::Rtl);
        let writing_vertical = epub
            .package
            .metadata
            .primary_writing_mode
            .as_deref()
            .map(|w| w.contains("vertical"))
            .unwrap_or(false);
        let opf_path = epub.package.opf_path.clone();
        let mut sections: Vec<VirtualSection> = Vec::new();
        let mut linear_flags: Vec<bool> = Vec::new();
        let mut anchor_map: HashMap<String, usize> = HashMap::new();

        for (si, sp) in epub.package.spine.iter().enumerate() {
            let manifest = match epub.package.manifest.get(sp.manifest) {
                Some(m) => m,
                None => continue,
            };
            let path = manifest.path.clone();
            let usize_size = epub
                .archive()
                .entry(&path)
                .map(|e| e.uncompressed_size as usize)
                .unwrap_or(0);
            if usize_size > 700 * 1024 {
                if let Ok(raw) = epub.read(&path) {
                    let s = String::from_utf8_lossy(&raw);
                    let body = extract_body_inner(&s);
                    let cuts = find_cut_positions(&body);
                    for w in cuts.windows(2) {
                        let a = w[0];
                        let b = w[1];
                        if b <= a {
                            continue;
                        }
                        let sec_idx = sections.len();
                        let slice_str = body.get(a..b).unwrap_or("");
                        let weight = b - a;
                        let init_label = heading_in_slice(slice_str).unwrap_or_default();
                        sections.push(VirtualSection {
                            path: path.clone(),
                            spine_index: si,
                            label: init_label,
                            weight,
                            start_byte: a,
                            end_byte: b,
                        });
                        linear_flags.push(sp.linear);
                        scan_anchors_in_slice(slice_str, a, &mut anchor_map, sec_idx, &path);
                    }
                    continue;
                }
            }
            sections.push(VirtualSection {
                path: path.clone(),
                spine_index: si,
                label: String::new(),
                weight: usize_size.max(512),
                start_byte: 0,
                end_byte: usize::MAX,
            });
            linear_flags.push(sp.linear);
        }

        if sections.is_empty() {
            return Err("[UNSUPPORTED]该 EPUB 的 spine 阅读顺序为空，没有可显示的章节".into());
        }

        let toc = build_raw_toc_tree(&epub.package.toc, &opf_path, 1, &sections, &anchor_map);
        let mut labels_by_sec: HashMap<usize, String> = HashMap::new();
        fn collect_labels(items: &[TocItem], map: &mut HashMap<usize, String>) {
            for it in items {
                map.entry(it.section_index)
                    .or_insert_with(|| it.label.clone());
                collect_labels(&it.children, map);
            }
        }
        collect_labels(&toc, &mut labels_by_sec);

        for (i, vs) in sections.iter_mut().enumerate() {
            if let Some(l) = labels_by_sec.get(&i) {
                vs.label = l.clone();
            } else if vs.label.is_empty() {
                vs.label = format!("第 {} 节", i + 1);
            }
        }

        let total_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let metadata = &epub.package.metadata;
        let polished_title = crate::util::polish_title_string(&metadata.title);
        let title = if polished_title.trim().is_empty() {
            format!("未命名书籍")
        } else {
            polished_title
        };
        let author = metadata
            .creators
            .iter()
            .filter(|a| !a.trim().is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" / ");
        let language = metadata.language.clone();

        let inner = OpenBookInner::Reflow {
            epub: Mutex::new(epub),
            sections,
            linear_flags,
            toc,
            fixed_layout,
            cache: Mutex::new(SectionCache::new()),
            source_bodies: Mutex::new(SourceBodyCache::new()),
        };
        let book = Self {
            session_id,
            book_id,
            original_path,
            opened_source_path: opened_source_path.to_string_lossy().into_owned(),
            format: format_label.to_string(),
            title,
            author,
            language,
            cover_url,
            rtl,
            writing_mode_vertical: writing_vertical,
            open_ms: total_ms + open_ms,
            from_cache,
            inner,
        };
        Ok((book, progress))
    }

    #[cfg(target_os = "macos")]
    pub fn open_pdf(
        session_id: String,
        book_id: i64,
        original_path: String,
        source_path: &Path,
        cover_url: String,
        _progress: ProgressInfo,
        title_hint: String,
        author_hint: String,
        pdf_mgr: &PdfManager,
        password: Option<&str>,
    ) -> Result<(Self, PdfMeta), String> {
        let meta = pdf_mgr.open_document(&session_id, source_path, password)?;
        let book = Self {
            session_id,
            book_id,
            original_path,
            opened_source_path: source_path.to_string_lossy().into_owned(),
            format: "pdf".into(),
            title: if title_hint.is_empty() {
                source_path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "PDF 文档".into())
            } else {
                title_hint
            },
            author: author_hint,
            language: String::new(),
            cover_url,
            rtl: false,
            writing_mode_vertical: false,
            open_ms: 0.0,
            from_cache: false,
            inner: OpenBookInner::Pdf { meta: meta.clone() },
        };
        Ok((book, meta))
    }

    pub fn build_info(&self, progress: ProgressInfo) -> OpenBookInfo {
        match &self.inner {
            OpenBookInner::Reflow {
                sections,
                linear_flags,
                toc,
                fixed_layout,
                ..
            } => OpenBookInfo {
                session_id: self.session_id.clone(),
                book_id: self.book_id,
                format: self.format.clone(),
                kind: if *fixed_layout {
                    "fixed".into()
                } else {
                    "reflow".into()
                },
                fixed_layout: *fixed_layout,
                path: self.original_path.clone(),
                title: self.title.clone(),
                author: self.author.clone(),
                language: self.language.clone(),
                cover_url: self.cover_url.clone(),
                sections: sections
                    .iter()
                    .enumerate()
                    .map(|(i, s)| SectionSummary {
                        index: i,
                        path: s.path.clone(),
                        label: s.label.clone(),
                        weight: s.weight,
                        linear: linear_flags.get(i).copied().unwrap_or(true),
                    })
                    .collect(),
                toc: toc.clone(),
                rtl: self.rtl,
                writing_mode_vertical: self.writing_mode_vertical,
                progress,
                #[cfg(target_os = "macos")]
                pdf: None,
                timings: Timings {
                    open_ms: self.open_ms,
                    from_cache: self.from_cache,
                },
            },
            #[cfg(target_os = "macos")]
            OpenBookInner::Pdf { meta } => OpenBookInfo {
                session_id: self.session_id.clone(),
                book_id: self.book_id,
                format: self.format.clone(),
                kind: "fixed".into(),
                fixed_layout: true,
                path: self.original_path.clone(),
                title: self.title.clone(),
                author: self.author.clone(),
                language: self.language.clone(),
                cover_url: self.cover_url.clone(),
                sections: Vec::new(),
                toc: Vec::new(),
                rtl: false,
                writing_mode_vertical: false,
                progress,
                pdf: Some(meta.clone()),
                timings: Timings {
                    open_ms: self.open_ms,
                    from_cache: self.from_cache,
                },
            },
        }
    }

    pub fn section_count(&self) -> usize {
        match &self.inner {
            OpenBookInner::Reflow { sections, .. } => sections.len(),
            #[cfg(target_os = "macos")]
            OpenBookInner::Pdf { meta } => meta.page_count,
        }
    }

    fn full_body_arc(&self, vs: &VirtualSection) -> Result<Arc<String>, String> {
        let (epub, source_bodies) = match &self.inner {
            OpenBookInner::Reflow {
                epub,
                source_bodies,
                ..
            } => (epub, source_bodies),
            #[cfg(target_os = "macos")]
            OpenBookInner::Pdf { .. } => return Err("PDF 无文本章节".into()),
        };
        let is_slice = vs.end_byte != usize::MAX;
        if is_slice {
            if let Some(hit) = source_bodies.lock().get(&vs.path) {
                return Ok(hit);
            }
        }
        let raw_bytes = {
            let guard = epub.lock();
            guard.read(&vs.path).map(|c| c.into_owned()).map_err(|e| {
                let msg = format!("{}", e);
                if msg.to_ascii_lowercase().contains("encrypt") {
                    "[DRM]该章节受加密保护（DRM）".to_string()
                } else {
                    format!("[UNSUPPORTED]章节读取失败：{}", msg)
                }
            })?
        };
        let raw_str = String::from_utf8_lossy(&raw_bytes);
        let raw_str = raw_str.strip_prefix('\u{FEFF}').unwrap_or(&raw_str);
        let body = Arc::new(extract_body_inner(raw_str));
        if is_slice {
            source_bodies.lock().put(vs.path.clone(), body.clone());
        }
        Ok(body)
    }

    fn slice_html_of(&self, vs: &VirtualSection) -> Result<String, String> {
        let body = self.full_body_arc(vs)?;
        if vs.end_byte == usize::MAX {
            return Ok((*body).clone());
        }
        let len = body.len();
        let mut a = vs.start_byte.min(len);
        let mut b = vs.end_byte.min(len).max(a);
        while a > 0 && !body.is_char_boundary(a) {
            a -= 1;
        }
        while b > a && !body.is_char_boundary(b) {
            b -= 1;
        }
        Ok(body.get(a..b).unwrap_or("").to_string())
    }

    pub fn get_section(&self, section_index: usize) -> Result<SectionPayload, String> {
        match &self.inner {
            OpenBookInner::Reflow {
                epub,
                sections,
                cache,
                ..
            } => {
                let vs = sections
                    .get(section_index)
                    .ok_or_else(|| "[UNSUPPORTED]章节索引超出范围".to_string())?;
                {
                    let mut c = cache.lock();
                    if let Some(v) = c.get(section_index) {
                        return Ok(v);
                    }
                }
                let slice_html = self.slice_html_of(vs)?;

                let cleaned = {
                    let guard = epub.lock();
                    clean_section_html(&slice_html, &vs.path, &self.session_id, |css_path| {
                        let real = guard.resource_path(css_path);
                        guard
                            .read(real)
                            .ok()
                            .map(|b| String::from_utf8_lossy(&b).into_owned())
                    })
                };
                let char_count = cleaned.plain_text.chars().count();
                let payload = SectionPayload {
                    index: section_index,
                    path: vs.path.clone(),
                    body_html: cleaned.body_html,
                    css_text: cleaned.css_text,
                    plain_text: cleaned.plain_text,
                    char_count,
                };
                cache.lock().put(section_index, payload.clone());
                Ok(payload)
            }
            #[cfg(target_os = "macos")]
            OpenBookInner::Pdf { .. } => {
                Err("[UNSUPPORTED]PDF 请通过 rbpdf:// 页面图像协议读取".into())
            }
        }
    }

    pub fn read_asset(&self, rel_path: &str) -> Result<(Vec<u8>, &'static str), String> {
        match &self.inner {
            OpenBookInner::Reflow { epub, .. } => {
                let clean_rel = rel_path.trim_start_matches('/');
                // Try exact normalized path, also decode percent just in case
                let decoded = crate::util::decode_percent(clean_rel);
                let guard = epub.lock();
                let real = guard.resource_path(&decoded).to_string();
                match guard.read(&real) {
                    Ok(cow) => {
                        let mime = crate::util::mime_for_path(&real);
                        // Only serve non-HTML assets over this protocol to keep origin safe.
                        if mime.starts_with("text/html") || mime.contains("javascript") {
                            return Err("forbidden asset type".into());
                        }
                        Ok((cow.into_owned(), mime))
                    }
                    Err(_) => {
                        // Fallback try original without fallback remap
                        if let Ok(cow) = guard.read(&decoded) {
                            let mime = crate::util::mime_for_path(&decoded);
                            if mime.starts_with("text/html") {
                                return Err("forbidden asset type".into());
                            }
                            return Ok((cow.into_owned(), mime));
                        }
                        Err("resource not found".into())
                    }
                }
            }
            #[cfg(target_os = "macos")]
            OpenBookInner::Pdf { .. } => Err("no archive assets".into()),
        }
    }

    #[cfg(target_os = "macos")]
    pub fn search(
        &self,
        query: &str,
        max_results: usize,
        case_sensitive: bool,
        pdf_mgr: &PdfManager,
    ) -> Result<Vec<SearchHit>, String> {
        match &self.inner {
            OpenBookInner::Pdf { meta } => {
                let hits = pdf_mgr.search(&self.session_id, query, max_results, case_sensitive)?;
                Ok(hits
                    .into_iter()
                    .map(|h| {
                        let label = meta
                            .page_labels
                            .get(h.page_index)
                            .cloned()
                            .filter(|s| !s.is_empty());
                        let title = match label {
                            Some(l) if l != (h.page_index + 1).to_string() => {
                                format!("第 {} 页（{}）", h.page_index + 1, l)
                            }
                            _ => format!("第 {} 页", h.page_index + 1),
                        };
                        SearchHit {
                            section_index: h.page_index,
                            page_index: h.page_index as i64,
                            char_offset: -1,
                            snippet: h.snippet,
                            title,
                            rects: h.rects,
                        }
                    })
                    .collect())
            }
            OpenBookInner::Reflow { sections, .. } => {
                let q_trim = query.trim();
                if q_trim.is_empty() {
                    return Ok(Vec::new());
                }
                let q = if case_sensitive {
                    q_trim.to_string()
                } else {
                    q_trim.to_lowercase()
                };
                let max_n = max_results.clamp(1, 500);
                let n_sections = sections.len();
                let workers = std::thread::available_parallelism()
                    .map(|v| v.get())
                    .unwrap_or(4)
                    .clamp(2, 6);
                let next_idx = AtomicUsize::new(0);
                let found_total = AtomicUsize::new(0);

                let this = self;
                let results: Vec<Vec<(usize, i64, SearchHit)>> = std::thread::scope(|scope| {
                    let mut handles = Vec::new();
                    for _ in 0..workers.min(n_sections.max(1)) {
                        let next_idx = &next_idx;
                        let found_total = &found_total;
                        let q = &q;
                        handles.push(scope.spawn(move || {
                            let mut local: Vec<(usize, i64, SearchHit)> = Vec::new();
                            loop {
                                if found_total.load(Ordering::Relaxed) >= max_n {
                                    break;
                                }
                                let i = next_idx.fetch_add(1, Ordering::Relaxed);
                                if i >= n_sections {
                                    break;
                                }
                                let vs = &sections[i];
                                let slice_html = match this.slice_html_of(vs) {
                                    Ok(s) => s,
                                    Err(_) => continue,
                                };
                                let plain = html_to_plain(&slice_html);
                                if plain.is_empty() {
                                    continue;
                                }
                                let hay = if case_sensitive {
                                    plain.clone()
                                } else {
                                    plain.to_lowercase()
                                };
                                let mut search_from = 0usize;
                                while search_from <= hay.len() {
                                    if found_total.load(Ordering::Relaxed) >= max_n {
                                        break;
                                    }
                                    let found = match hay[search_from..].find(q.as_str()) {
                                        Some(rel) => search_from + rel,
                                        None => break,
                                    };
                                    let char_off = hay[..found].chars().count();
                                    let snippet =
                                        make_snippet(&plain, char_off, q_trim.chars().count());
                                    let cur = found_total.fetch_add(1, Ordering::Relaxed);
                                    if cur >= max_n {
                                        break;
                                    }
                                    local.push((
                                        i,
                                        char_off as i64,
                                        SearchHit {
                                            section_index: i,
                                            page_index: -1,
                                            char_offset: char_off as i64,
                                            snippet,
                                            title: vs.label.clone(),
                                            rects: Vec::new(),
                                        },
                                    ));
                                    search_from = found + q.len().max(1);
                                }
                            }
                            local
                        }));
                    }
                    handles
                        .into_iter()
                        .map(|h| h.join().unwrap_or_default())
                        .collect()
                });

                let mut merged: Vec<(usize, i64, SearchHit)> =
                    results.into_iter().flatten().collect();
                merged.sort_by_key(|(sec, ch, _)| (*sec, *ch));
                Ok(merged.into_iter().take(max_n).map(|(_, _, h)| h).collect())
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub fn search(
        &self,
        query: &str,
        max_results: usize,
        case_sensitive: bool,
    ) -> Result<Vec<SearchHit>, String> {
        let _ = (query, max_results, case_sensitive);
        Err("non-macos stub".into())
    }
}

fn make_snippet(text: &str, char_off: usize, q_chars: usize) -> String {
    let total_chars = text.chars().count();
    let start = char_off.saturating_sub(42);
    let end = (char_off + q_chars + 70).min(total_chars);
    let mut s: String = text
        .chars()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect();
    if start > 0 {
        s.insert_str(0, "…");
    }
    if end < total_chars {
        s.push('…');
    }
    s
}

pub struct SessionStore {
    inner: Mutex<SessionStoreInner>,
    max_sessions: usize,
}

struct SessionStoreInner {
    map: HashMap<String, Arc<OpenBook>>,
    order: VecDeque<String>,
}

impl SessionStore {
    pub fn new(max_sessions: usize) -> Self {
        Self {
            inner: Mutex::new(SessionStoreInner {
                map: HashMap::new(),
                order: VecDeque::new(),
            }),
            max_sessions: max_sessions.max(2),
        }
    }

    pub fn get(&self, session_id: &str) -> Option<Arc<OpenBook>> {
        let mut g = self.inner.lock();
        let b = g.map.get(session_id).cloned();
        if b.is_some() {
            g.order.retain(|k| k != session_id);
            g.order.push_back(session_id.to_string());
        }
        b
    }

    pub fn find_existing(&self, book_id: i64, source_path: &str) -> Option<Arc<OpenBook>> {
        let g = self.inner.lock();
        g.map
            .values()
            .find(|b| b.book_id == book_id && b.opened_source_path == source_path)
            .cloned()
    }

    /// Inserts and returns evicted sessions (caller closes PDF resources on worker for evicted ones).
    pub fn insert(&self, book: Arc<OpenBook>) -> Vec<Arc<OpenBook>> {
        let mut g = self.inner.lock();
        let sid = book.session_id.clone();
        g.map.insert(sid.clone(), book);
        g.order.retain(|k| k != &sid);
        g.order.push_back(sid);
        let mut evicted = Vec::new();
        while g.map.len() > self.max_sessions {
            if let Some(old_sid) = g.order.pop_front() {
                if let Some(old) = g.map.remove(&old_sid) {
                    evicted.push(old);
                }
            } else {
                break;
            }
        }
        evicted
    }

    pub fn remove(&self, session_id: &str) -> Option<Arc<OpenBook>> {
        let mut g = self.inner.lock();
        g.order.retain(|k| k != session_id);
        g.map.remove(session_id)
    }
}
