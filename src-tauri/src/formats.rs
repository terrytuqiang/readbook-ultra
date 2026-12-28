use crate::util::{file_fingerprint, resolve_href, short_hash};
use encoding_rs::{Encoding, GB18030, UTF_16BE, UTF_16LE, UTF_8, WINDOWS_1252};
use fumi_core::zip::ZipArchive;
use fumi_core::PageProgression;
use fumi_epub::Epub;
use memmap2::Mmap;
use serde::Serialize;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, Debug)]
pub enum Backing {
    Mapped(Arc<Mmap>),
    Owned(Arc<Vec<u8>>),
}

impl AsRef<[u8]> for Backing {
    fn as_ref(&self) -> &[u8] {
        match self {
            Backing::Mapped(m) => &m[..],
            Backing::Owned(v) => &v[..],
        }
    }
}

pub fn backing_from_file(path: &Path) -> Result<Backing, String> {
    let file = File::open(path).map_err(|e| format!("无法打开文件：{}", e))?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if meta.len() == 0 {
        return Err("[UNSUPPORTED]文件为空".into());
    }
    if meta.len() >= 32 * 1024 {
        MmapOptionsMap::map_file(&file)
            .map(|m| Backing::Mapped(Arc::new(m)))
            .or_else(|_| read_owned(path))
    } else {
        read_owned(path)
    }
}

struct MmapOptionsMap;
impl MmapOptionsMap {
    fn map_file(file: &File) -> Result<Mmap, std::io::Error> {
        unsafe { memmap2::MmapOptions::new().map(file) }
    }
}

fn read_owned(path: &Path) -> Result<Backing, String> {
    std::fs::read(path)
        .map(|v| Backing::Owned(Arc::new(v)))
        .map_err(|e| format!("读取文件失败：{}", e))
}

pub fn open_epub(backing: Backing) -> Result<Epub<Backing>, String> {
    let arch = archive_of_backing(&backing)?;
    check_epub_drm(&arch)?;
    Epub::open(backing).map_err(|e| format!("[UNSUPPORTED]EPUB 解析失败：{}", e))
}

fn archive_of_backing(b: &Backing) -> Result<ZipArchive<Backing>, String> {
    ZipArchive::new(b.clone()).map_err(|e| format!("[UNSUPPORTED]ZIP 归档损坏：{}", e))
}

fn check_epub_drm(archive: &ZipArchive<Backing>) -> Result<(), String> {
    let xml = match archive.read_to_string("META-INF/encryption.xml") {
        Ok(s) => crate::util::strip_tag_ns_prefixes(&s),
        Err(_) => return Ok(()),
    };
    for block in xml.split("<EncryptedData").skip(1) {
        let alg = extract_attr_in_block(block, "EncryptionMethod", "Algorithm");
        let uri = extract_attr_in_block(block, "CipherReference", "URI").unwrap_or_default();
        let alg_str = alg.unwrap_or_default();
        let is_font_alg = alg_str == "http://www.idpf.org/2008/embedding"
            || alg_str == "http://ns.adobe.com/pdf/enc#RC";
        if !is_font_alg {
            return Err("[DRM]该 EPUB 使用加密算法保护（DRM），ReadBook Ultra 不破解 DRM。请使用支持该书 DRM 授权的官方应用阅读。".into());
        }
        let low_uri = uri.to_ascii_lowercase();
        let is_font_ext = [".otf", ".ttf", ".woff", ".woff2", ".sfnt"]
            .iter()
            .any(|e| low_uri.ends_with(e));
        if !is_font_ext {
            return Err("[DRM]该 EPUB 的正文/资源被加密保护（非字体混淆），属于 DRM 保护书籍，无法直接本地阅读。".into());
        }
    }
    Ok(())
}

fn extract_attr_in_block(block: &str, tag: &str, attr: &str) -> Option<String> {
    let tpos = block.find(&format!("<{}", tag))?;
    let snippet = &block[tpos..block.len().min(tpos + 600)];
    let apos = snippet.find(&format!("{}=", attr))?;
    let after = snippet[apos + attr.len() + 1..].trim_start();
    let q = after.chars().next()?;
    if q != '"' && q != '\'' {
        return None;
    }
    let rest = &after[1..];
    let end = rest.find(q)?;
    Some(rest[..end].to_string())
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeMeta {
    pub format: String,
    pub title: String,
    pub author: String,
    pub language: String,
    pub fixed_layout: bool,
    pub page_count: i64,
    pub cover_bytes: Option<Vec<u8>>,
    pub has_cover: bool,
}

fn clean_filename_title(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "未命名书籍".into());
    let mut s = stem.trim().to_string();
    for suffix in ["_n", "_converted", "_calibre", "(1)", "（1）"] {
        if s.ends_with(suffix) && s.len() > suffix.len() + 2 {
            s.truncate(s.len() - suffix.len());
        }
    }
    s.trim().to_string()
}

fn author_from_filename(path: &Path) -> String {
    let stem = clean_filename_title(path);
    for marker in ["作者：", "作者:"] {
        if let Some(pos) = stem.find(marker) {
            let after = &stem[pos + marker.len()..];
            let clean = after
                .trim()
                .trim_end_matches('）')
                .trim_end_matches(')')
                .trim_end_matches('】')
                .trim()
                .to_string();
            if !clean.is_empty() && clean.chars().count() <= 40 {
                return clean;
            }
        }
    }
    String::new()
}

fn looks_like_hash(s: &str) -> bool {
    let t = s.trim();
    (t.len() == 32 || t.len() == 40 || t.len() == 64) && t.chars().all(|c| c.is_ascii_hexdigit())
}

fn clean_title_candidate(s: &str, path: &Path) -> String {
    let polished = crate::util::polish_title_string(s);
    if polished.trim().is_empty()
        || looks_like_hash(&polished)
        || polished.eq_ignore_ascii_case("unknown")
    {
        crate::util::polish_title_string(&clean_filename_title(path))
    } else {
        polished
    }
}

pub fn ext_of(path: &Path) -> String {
    path.extension()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn is_supported_ext(ext: &str) -> bool {
    matches!(
        ext,
        "epub"
            | "pdf"
            | "mobi"
            | "prc"
            | "azw"
            | "azw3"
            | "kfx"
            | "txt"
            | "text"
            | "docx"
            | "doc"
            | "odt"
            | "rtf"
            | "fb2"
            | "md"
            | "markdown"
            | "html"
            | "htm"
    )
}

pub fn detect_format(path: &Path, head: &[u8]) -> String {
    let ext = ext_of(path);
    if head.starts_with(b"%PDF-") {
        return "pdf".into();
    }
    if head.starts_with(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1") && ext != "docx" {
        return "doc".into();
    }
    if head.len() >= 68 && (&head[60..68] == b"BOOKMOBI" || &head[60..68] == b"TEXtREAd") {
        return match ext.as_str() {
            "azw3" => "azw3".into(),
            "azw" => "azw".into(),
            "prc" => "prc".into(),
            _ => "mobi".into(),
        };
    }
    if head.starts_with(b"{\\rtf") {
        return "rtf".into();
    }
    if head.starts_with(b"CONT") && (ext == "kfx" || head.get(4..6) == Some(&[2, 0])) {
        return "kfx".into();
    }
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        if let Ok(z) = ZipArchive::new(&head[..]) {
            if z.entry("word/document.xml").is_some() {
                return "docx".into();
            }
            if let Ok(m) = z.read_to_string("mimetype") {
                if m.contains("epub+zip") {
                    return "epub".into();
                }
                if m.contains("opendocument.text") {
                    return "odt".into();
                }
            }
            if z.entry("META-INF/container.xml").is_some() {
                return "epub".into();
            }
        }
    }
    match ext.as_str() {
        "text" => "txt".into(),
        "htm" => "html".into(),
        "markdown" => "md".into(),
        e => e.to_string(),
    }
}

fn be16(b: &[u8], o: usize) -> u16 {
    b.get(o..o + 2)
        .map(|s| u16::from_be_bytes([s[0], s[1]]))
        .unwrap_or(0)
}
fn be32(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4)
        .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
        .unwrap_or(0)
}

fn decode_mobi_str(bytes: &[u8], utf8: bool) -> String {
    if utf8 {
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        WINDOWS_1252.decode(bytes).0.into_owned()
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn looks_like_image(b: &[u8]) -> bool {
    b.starts_with(b"\xFF\xD8\xFF")
        || b.starts_with(b"\x89PNG")
        || b.starts_with(b"GIF8")
        || b.starts_with(b"BM")
}

pub fn is_kfx_drm(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"\xEADMION")
        || bytes.windows(6).any(|w| w == b"DRMION") && bytes.len() < 65536
    {
        // Still verify binary marker in payload region below
    }
    let marker = [0xEAu8, b'D', b'R', b'M', b'I', b'O', b'N', 0xEEu8];
    if find_subslice(bytes, &marker).is_some() {
        return true;
    }
    let head_len = bytes.len().min(131072);
    let head_str = String::from_utf8_lossy(&bytes[..head_len]);
    head_str.contains("bcDRMScheme")
        || head_str.contains("$DRM")
        || head_str.contains("kfx_drm")
        || head_str.contains("ProtectedData")
}

pub fn probe_kindle_header(path: &Path, bytes: &[u8]) -> Result<ProbeMeta, String> {
    if bytes.len() < 100
        || (bytes.get(60..68) != Some(b"BOOKMOBI") && bytes.get(60..68) != Some(b"TEXtREAd"))
    {
        if bytes.get(16..20) != Some(b"MOBI") {
            return Err("[UNSUPPORTED]这不是有效的 Kindle / MOBI 电子书文件".into());
        }
    }
    let n = be16(bytes, 76) as usize;
    if n < 2 || 78 + n * 8 > bytes.len() {
        return Err("[UNSUPPORTED]MOBI 记录表损坏".into());
    }
    let offsets: Vec<usize> = (0..n).map(|i| be32(bytes, 78 + 8 * i) as usize).collect();
    let mut r0_end = offsets
        .get(1)
        .copied()
        .unwrap_or(bytes.len())
        .min(bytes.len());
    if r0_end == 0 {
        r0_end = bytes.len().min(10000);
    }
    let r0_start = offsets[0].min(bytes.len());
    let r0 = &bytes[r0_start..r0_end.max(r0_start)];

    let encryption = be16(r0, 12);
    if encryption != 0 {
        return Err("[DRM]这本 Kindle 电子书受 DRM 版权保护（加密类型非 0）。ReadBook Ultra 不破解 DRM，请在 Kindle 官方应用中阅读，或导入合法的无 DRM 版本。".into());
    }

    let utf8 = be32(r0, 0x1C) == 65001;
    let mut exth: Vec<(u32, &[u8])> = Vec::new();
    if let Some(ex) = find_subslice(r0, b"EXTH") {
        if ex + 12 <= r0.len() {
            let count = be32(r0, ex + 8).min(10000) as usize;
            let mut q = ex + 12;
            for _ in 0..count {
                if q + 8 > r0.len() {
                    break;
                }
                let kind = be32(r0, q);
                let size = be32(r0, q + 4) as usize;
                if size < 8 || q + size > r0.len() {
                    break;
                }
                exth.push((kind, &r0[q + 8..q + size]));
                q += size;
            }
        }
    }
    let exth_strs = |kind: u32| -> Vec<String> {
        exth.iter()
            .filter(|(k, _)| *k == kind)
            .map(|(_, v)| decode_mobi_str(v, utf8).trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    };
    let exth_u32 = |kind: u32| -> Option<u32> {
        exth.iter()
            .find(|(k, v)| *k == kind && v.len() >= 4)
            .and_then(|(_, v)| v.get(..4).map(|s| be32(s, 0)))
    };

    let raw_title = exth_strs(503).into_iter().next().unwrap_or_default();
    let name_off = be32(r0, 0x54) as usize;
    let name_len = be32(r0, 0x58) as usize;
    let full_name = r0
        .get(name_off..name_off.saturating_add(name_len).min(r0.len()))
        .map(|b| decode_mobi_str(b, utf8))
        .unwrap_or_default();
    let title = if !raw_title.is_empty() && !looks_like_hash(&raw_title) {
        clean_title_candidate(&raw_title, path)
    } else if !full_name.trim().is_empty() && !looks_like_hash(&full_name) {
        clean_title_candidate(&full_name, path)
    } else {
        clean_filename_title(path)
    };

    let authors: Vec<String> = exth_strs(100)
        .into_iter()
        .filter(|a| !a.eq_ignore_ascii_case("unknown"))
        .collect();
    let author = if !authors.is_empty() {
        authors.join(" / ")
    } else {
        let fa = author_from_filename(path);
        if !fa.is_empty() {
            fa
        } else {
            exth_strs(100).into_iter().next().unwrap_or_default()
        }
    };
    let language = exth_strs(524).into_iter().next().unwrap_or_default();

    // Cover image extraction from PalmDB image records without full decompression.
    let mut cover: Option<Vec<u8>> = None;
    let first_img_idx = be32(r0, 0x6C);
    let cover_off = exth_u32(201);
    let rec_at = |idx: usize| -> Option<&[u8]> {
        if idx >= offsets.len() {
            return None;
        }
        let s = offsets[idx];
        let e = offsets.get(idx + 1).copied().unwrap_or(bytes.len());
        if s >= bytes.len() || e <= s || e > bytes.len() {
            return None;
        }
        Some(&bytes[s..e])
    };
    if let (Some(coff), true) = (
        cover_off,
        first_img_idx != 0xFFFF_FFFF && first_img_idx != 0,
    ) {
        let idx = first_img_idx as usize + coff as usize;
        if let Some(r) = rec_at(idx) {
            if looks_like_image(r) {
                cover = Some(r.to_vec());
            }
        }
    }
    if cover.is_none() {
        let start_scan = if first_img_idx != 0xFFFF_FFFF && first_img_idx != 0 {
            (first_img_idx as usize).min(offsets.len())
        } else {
            (text_records_of(r0) as usize + 1).min(offsets.len())
        };
        let mut candidates: Vec<&[u8]> = Vec::new();
        for idx in start_scan..offsets.len().min(start_scan + 48) {
            if let Some(r) = rec_at(idx) {
                if looks_like_image(r) && r.len() > 3000 {
                    candidates.push(r);
                }
            }
        }
        candidates.sort_by_key(|r| std::cmp::Reverse(r.len()));
        if let Some(best) = candidates.into_iter().next() {
            cover = Some(best.to_vec());
        }
    }
    let has_cover = cover.is_some();
    Ok(ProbeMeta {
        format: ext_of(path),
        title,
        author,
        language,
        fixed_layout: false,
        page_count: 0,
        cover_bytes: cover,
        has_cover,
    })
}

fn text_records_of(r0: &[u8]) -> u16 {
    be16(r0, 8)
}

pub fn decode_text_bytes(bytes: &[u8]) -> (String, &'static str) {
    if bytes.starts_with(&[0xFF, 0xFE, 0x00, 0x00]) {
        let s = decode_utf32(&bytes[4..], true);
        return (s, "UTF-32LE");
    }
    if bytes.starts_with(&[0x00, 0x00, 0xFE, 0xFF]) {
        let s = decode_utf32(&bytes[4..], false);
        return (s, "UTF-32BE");
    }
    if bytes.starts_with(b"\xEF\xBB\xBF") {
        return (UTF_8.decode(&bytes[3..]).0.into_owned(), "UTF-8");
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return (UTF_16LE.decode(&bytes[2..]).0.into_owned(), "UTF-16LE");
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return (UTF_16BE.decode(&bytes[2..]).0.into_owned(), "UTF-16BE");
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return (s.to_string(), "UTF-8");
    }
    let mut det = chardetng::EncodingDetector::new();
    det.feed(bytes, true);
    let guessed = det.guess(None, true);
    let is_latin_guess = guessed == WINDOWS_1252
        || guessed.name() == "ISO-8859-1"
        || guessed.name() == "windows-1252";
    if is_latin_guess {
        let (gb, _, had_err_gb) = GB18030.decode(bytes);
        let non_ascii = bytes.iter().filter(|&&b| b >= 0x80).count();
        if !had_err_gb && non_ascii > 8 {
            return (gb.into_owned(), "GB18030");
        }
    }
    let (cow, _, had_err) = guessed.decode(bytes);
    if had_err {
        let (gb, _, gb_err) = GB18030.decode(bytes);
        if !gb_err {
            return (gb.into_owned(), "GB18030");
        }
    }
    (cow.into_owned(), guessed.name())
}

fn decode_utf32(bytes: &[u8], le: bool) -> String {
    let mut s = String::new();
    for chunk in bytes.chunks_exact(4) {
        let arr = [chunk[0], chunk[1], chunk[2], chunk[3]];
        let code = if le {
            u32::from_le_bytes(arr)
        } else {
            u32::from_be_bytes(arr)
        };
        s.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
    }
    s
}

const TXT_HORIZONTAL_CSS: &str = "body{margin:0;padding:0}p{margin:0 0 .7em 0;text-indent:2em;text-align:justify;orphans:2;widows:2}h1,h2{font-weight:600;line-height:1.4;text-align:center;margin:1.2em 0 1em;text-indent:0;break-after:avoid-column}h1{font-size:1.45em}h2{font-size:1.2em}p.verse{text-indent:0;white-space:pre-wrap;margin-left:1em}hr{border:0;text-align:center;margin:1.2em 0}hr::after{content:'*  *  *'}";

pub fn horizontal_plain_epub(text: &str, filename: &str) -> Result<Vec<u8>, String> {
    let plain = fumi_text::parse_plain(text, filename);
    let title = if plain.title.trim().is_empty() {
        clean_filename_title(Path::new(filename))
    } else {
        plain.title.clone()
    };
    let lang = if plain.language.is_empty() {
        "zh".to_string()
    } else {
        plain.language.clone()
    };
    let dir = "txt/";
    let path_for = |i: usize| format!("{}{:04}.xhtml", dir, i);
    let mut sections = Vec::with_capacity(plain.sections.len());
    for (i, body) in plain.sections.iter().enumerate() {
        let mut content = fumi_text::document_head(&title, &lang, TXT_HORIZONTAL_CSS);
        content.push_str(body);
        content.push_str(fumi_text::DOCUMENT_TAIL);
        sections.push(fumi_text::Section {
            path: path_for(i),
            content,
        });
    }
    let flat: Vec<(u8, String, String)> = plain
        .toc
        .iter()
        .map(|(level, label, s, id)| (*level, label.clone(), format!("{}#{}", path_for(*s), id)))
        .collect();
    let toc = fumi_text::Package::toc_tree(&flat);
    let pkg = fumi_text::Package {
        title,
        authors: if plain.author.trim().is_empty() {
            Vec::new()
        } else {
            vec![plain.author]
        },
        language: lang,
        sections,
        toc,
        resources: Vec::new(),
        page_progression: String::new(),
    };
    Ok(pkg.to_epub())
}

fn epub_bytes_from_fb2(bytes: &[u8], fallback_title: &str) -> Result<Vec<u8>, String> {
    let text = String::from_utf8_lossy(bytes);
    // Extract metadata and body sections in a light pass.
    let title =
        extract_between_tag(&text, "book-title").unwrap_or_else(|| fallback_title.to_string());
    let mut authors = Vec::new();
    for chunk in text.split("<author").skip(1).take(5) {
        let first = extract_between_tag(chunk, "first-name").unwrap_or_default();
        let last = extract_between_tag(chunk, "last-name").unwrap_or_default();
        let full = format!("{} {}", first, last).trim().to_string();
        if !full.is_empty() {
            authors.push(full);
        }
    }
    // Convert simple FB2 markup to XHTML body fragments.
    let body = extract_between_tag(&text, "body").unwrap_or_else(|| text.to_string());
    let html_body = fb2_markup_to_html(&body);
    let doc = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><html><head><meta charset=\"utf-8\"/></head><body>{}</body></html>",
        html_body
    );
    let mut sections = Vec::new();
    sections.push(fumi_text::Section {
        path: "fb2/part.xhtml".into(),
        content: doc,
    });
    let pkg = fumi_text::Package {
        title: clean_title_candidate(&title, Path::new(fallback_title)),
        authors,
        language: "ru".into(),
        sections,
        toc: Vec::new(),
        resources: Vec::new(),
        page_progression: String::new(),
    };
    Ok(pkg.to_epub())
}

fn extract_between_tag(s: &str, tag: &str) -> Option<String> {
    let open = format!("<{}", tag);
    let p = s.find(&open)?;
    let gt = s[p..].find('>')? + p;
    let close = format!("</{}>", tag);
    let e = s[gt + 1..].find(&close)? + gt + 1;
    Some(s[gt + 1..e].to_string())
}

fn fb2_markup_to_html(body: &str) -> String {
    // Split at top-level-ish <section> boundaries to keep chapters readable.
    let mut parts: Vec<String> = Vec::new();
    for (idx, seg) in body.split("<section").enumerate() {
        let s = if idx == 0 {
            if seg.contains("</section>") {
                String::new()
            } else {
                seg.to_string()
            }
        } else {
            seg.to_string()
        };
        if s.trim().is_empty() {
            continue;
        }
        let mut h = String::new();
        for token in s.split('<') {
            if token.is_empty() {
                continue;
            }
            if let Some(gt) = token.find('>') {
                let tag = token[..gt].to_ascii_lowercase();
                let content = &token[gt + 1..];
                let clean = strip_fb2_inline_tags(content);
                match tag.as_str() {
                    "title" | "/title" => {}
                    _ if tag.starts_with("title>") || tag == "title" => {
                        h.push_str("<h2>");
                        h.push_str(&clean);
                        h.push_str("</h2>");
                    }
                    "p" | "p " => {
                        if !clean.trim().is_empty() {
                            h.push_str("<p>");
                            h.push_str(&clean);
                            h.push_str("</p>");
                        }
                    }
                    "subtitle" => {
                        h.push_str("<h3>");
                        h.push_str(&clean);
                        h.push_str("</h3>");
                    }
                    _ => {
                        if tag.contains(' ') {
                            // e.g. "p attr=..."
                            let name = tag.split_whitespace().next().unwrap_or("");
                            if name == "p" && !clean.trim().is_empty() {
                                h.push_str("<p>");
                                h.push_str(&clean);
                                h.push_str("</p>");
                            }
                        }
                    }
                }
            }
        }
        if !h.trim().is_empty() {
            parts.push(h);
        }
    }
    if parts.is_empty() {
        format!(
            "<p>{}</p>",
            crate::util::xml_escape(&crate::util::html_to_plain(body))
        )
    } else {
        parts.join("")
    }
}

fn strip_fb2_inline_tags(s: &str) -> String {
    crate::util::html_to_plain(s)
}

fn find_calibre_binary() -> Option<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut candidates: Vec<String> = vec![
        "/Applications/calibre.app/Contents/MacOS/ebook-convert".to_string(),
        "/Applications/Calibre.app/Contents/MacOS/ebook-convert".to_string(),
        format!(
            "{}/Applications/calibre.app/Contents/MacOS/ebook-convert",
            home
        ),
        "/usr/local/bin/ebook-convert".to_string(),
        "/opt/homebrew/bin/ebook-convert".to_string(),
    ];
    if cfg!(windows) {
        let local_app = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".to_string());
        let pf86 = std::env::var("ProgramFiles(x86)")
            .unwrap_or_else(|_| "C:\\Program Files (x86)".to_string());
        candidates.extend([
            "C:\\Program Files\\Calibre2\\ebook-convert.exe".to_string(),
            "C:\\Program Files (x86)\\Calibre2\\ebook-convert.exe".to_string(),
            "C:\\Program Files\\Calibre\\ebook-convert.exe".to_string(),
            format!("{}\\Calibre2\\ebook-convert.exe", pf),
            format!("{}\\Calibre2\\ebook-convert.exe", pf86),
            format!("{}\\Programs\\calibre\\ebook-convert.exe", local_app),
            format!("{}\\Programs\\Calibre\\ebook-convert.exe", local_app),
        ]);
    }
    for c in candidates {
        let p = PathBuf::from(c);
        if p.is_file() {
            return Some(p);
        }
    }
    let exe_name = if cfg!(windows) {
        "ebook-convert.exe"
    } else {
        "ebook-convert"
    };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let p = dir.join(exe_name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Decode legacy RTF \'xx bytes using the WHATWG encoding label supplied by fumi-office
/// (e.g. "gbk", "big5", "shift_jis", "euc-kr"). Word writes Chinese body text as \uN
/// escapes which fumi-office decodes natively; this handles non-Unicode font/legacy runs.
fn decode_rtf_codepage(label: &str, bytes: &[u8]) -> String {
    if label == "gbk" || label == "gb18030" {
        return GB18030.decode(bytes).0.into_owned();
    }
    if label == "windows-1252" {
        return WINDOWS_1252.decode(bytes).0.into_owned();
    }
    let enc = Encoding::for_label(label.as_bytes()).unwrap_or(WINDOWS_1252);
    enc.decode(bytes).0.into_owned()
}

fn is_rtf_bytes(bytes: &[u8]) -> bool {
    if bytes.len() <= 20 {
        return false;
    }
    let head: Vec<u8> = bytes
        .iter()
        .copied()
        .skip_while(|b| b.is_ascii_whitespace())
        .take(8)
        .collect();
    head.starts_with(b"{\\rtf") || head.starts_with(b"{\\urtf")
}

fn rtf_bytes_to_epub(rtf: &[u8]) -> Result<Vec<u8>, String> {
    let epub = fumi_office::rtf_to_epub(rtf, &|label: &str, b: &[u8]| decode_rtf_codepage(label, b));
    if epub.len() < 22 || !epub.starts_with(b"PK") {
        return Err("RTF 转换生成的内部 EPUB 无效".to_string());
    }
    Ok(epub)
}

fn find_soffice_binary() -> Option<PathBuf> {
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".to_string());
    let pf86 = std::env::var("ProgramFiles(x86)")
        .unwrap_or_else(|_| "C:\\Program Files (x86)".to_string());
    let candidates = [
        PathBuf::from("C:\\Program Files\\LibreOffice\\program\\soffice.exe"),
        PathBuf::from("C:\\Program Files (x86)\\LibreOffice\\program\\soffice.exe"),
        PathBuf::from(format!("{}\\LibreOffice\\program\\soffice.exe", pf)),
        PathBuf::from(format!("{}\\LibreOffice\\program\\soffice.exe", pf86)),
    ];
    for p in candidates {
        if p.is_file() {
            return Some(p);
        }
    }
    let exe_name = if cfg!(windows) { "soffice.exe" } else { "soffice" };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let p = dir.join(exe_name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn doc_tmp_unique(tag: &str) -> String {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("rb-{}-{}-{}-{}", tag, std::process::id(), nanos, seq)
}

/// Convert legacy binary .doc to EPUB bytes on Windows:
/// 1) Word COM (powershell.exe) -> RTF -> fumi-office rtf_to_epub
/// 2) LibreOffice soffice --headless --convert-to rtf -> RTF -> rtf_to_epub
/// 3) Calibre ebook-convert -> EPUB directly
/// Only cross-platform std/process APIs are used so this also compiles on macOS.
fn convert_doc_epub_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let src = path.to_string_lossy().into_owned();
    let mut errors: Vec<String> = Vec::new();

    // 1) Microsoft Word COM automation -> wdFormatRTF (6)
    let tmp_rtf = std::env::temp_dir().join(format!("{}.rtf", doc_tmp_unique("doc-word")));
    let esc_ps = |s: &str| s.replace('\'', "''");
    let mut script = String::from("$ErrorActionPreference = 'Stop'\n$src = '");
    script.push_str(&esc_ps(&src));
    script.push_str("'\n$dst = '");
    script.push_str(&esc_ps(&tmp_rtf.to_string_lossy()));
    script.push_str(
        "'\n$word = $null; $doc = $null\ntry {\n  $word = New-Object -ComObject Word.Application\n  $word.Visible = $false\n  $word.DisplayAlerts = 0\n  $doc = $word.Documents.Open($src, $false, $true)\n  $doc.SaveAs2($dst, 6)\n  $doc.Close(0)\n  $doc = $null\n  $word.Quit()\n  $word = $null\n} finally {\n  if ($null -ne $doc) { try { $doc.Close(0) } catch {} }\n  if ($null -ne $word) { try { $word.Quit() } catch {} }\n  [GC]::Collect()\n  [GC]::WaitForPendingFinalizers()\n}",
    );
    match crate::util::run_command_timeout(
        "powershell.exe",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ],
        90,
    ) {
        Ok((ok, _out, err)) => {
            let rtf_read = std::fs::read(&tmp_rtf);
            let _ = std::fs::remove_file(&tmp_rtf);
            if ok {
                if let Ok(bytes) = rtf_read {
                    if is_rtf_bytes(&bytes) {
                        match rtf_bytes_to_epub(&bytes) {
                            Ok(epub) => return Ok(epub),
                            Err(e) => errors.push(format!("Word RTF 解析失败：{}", e)),
                        }
                    } else {
                        errors.push("Word 输出的 RTF 文件头无效".to_string());
                    }
                } else {
                    errors.push("Word 未生成 RTF 输出文件".to_string());
                }
            } else {
                let msg = err.trim();
                errors.push(format!(
                    "Word COM 转换失败：{}",
                    if msg.is_empty() { "未知错误" } else { msg }
                ));
            }
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_rtf);
            errors.push(format!("Word COM 启动失败：{}", e));
        }
    }

    // 2) LibreOffice headless -> RTF
    if let Some(soffice) = find_soffice_binary() {
        let tmp_dir = std::env::temp_dir().join(doc_tmp_unique("doc-lo"));
        if std::fs::create_dir_all(&tmp_dir).is_ok() {
            let outdir_str = tmp_dir.to_string_lossy().into_owned();
            let run_res = crate::util::run_command_timeout(
                &soffice.to_string_lossy(),
                &[
                    "--headless",
                    "--norestore",
                    "--convert-to",
                    "rtf",
                    "--outdir",
                    &outdir_str,
                    &src,
                ],
                90,
            );
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "out".to_string());
            let expected = tmp_dir.join(format!("{}.rtf", stem));
            let rtf_file = if expected.is_file() {
                Some(expected)
            } else {
                std::fs::read_dir(&tmp_dir)
                    .ok()
                    .and_then(|rd| {
                        rd.filter_map(|e| e.ok().map(|x| x.path()))
                            .find(|p| {
                                p.extension()
                                    .map(|x| x.to_string_lossy().eq_ignore_ascii_case("rtf"))
                                    .unwrap_or(false)
                            })
                    })
            };
            let rtf_read = rtf_file.and_then(|p| std::fs::read(p).ok());
            let _ = std::fs::remove_dir_all(&tmp_dir);
            if let Some(bytes) = rtf_read {
                if is_rtf_bytes(&bytes) {
                    match rtf_bytes_to_epub(&bytes) {
                        Ok(epub) => return Ok(epub),
                        Err(e) => errors.push(format!("LibreOffice RTF 解析失败：{}", e)),
                    }
                } else {
                    errors.push("LibreOffice 输出的 RTF 头无效".to_string());
                }
            } else {
                let err_brief = run_res
                    .ok()
                    .map(|(ok, _, e)| format!("ok={}, err={}", ok, e.trim()))
                    .unwrap_or_else(|| "启动失败".to_string());
                errors.push(format!("LibreOffice 未输出 RTF（{}）", err_brief));
            }
        } else {
            errors.push("无法创建 LibreOffice 临时目录".to_string());
        }
    } else {
        errors.push("未找到 LibreOffice soffice.exe".to_string());
    }

    // 3) Calibre ebook-convert -> EPUB
    if let Some(bin) = find_calibre_binary() {
        let tmp_epub = std::env::temp_dir().join(format!("{}.epub", doc_tmp_unique("doc-cal")));
        let dst_str = tmp_epub.to_string_lossy().into_owned();
        let run_res = crate::util::run_command_timeout(
            &bin.to_string_lossy(),
            &[src.as_str(), dst_str.as_str()],
            120,
        );
        let epub_read = std::fs::read(&tmp_epub);
        let _ = std::fs::remove_file(&tmp_epub);
        if let Ok(bytes) = epub_read {
            if bytes.len() >= 22 && bytes.starts_with(b"PK\x03\x04") {
                return Ok(bytes);
            }
        }
        let err_brief = run_res
            .ok()
            .map(|(ok, _, e)| format!("ok={}, err={}", ok, e.trim()))
            .unwrap_or_else(|| "启动失败".to_string());
        errors.push(format!("Calibre 转换失败（{}）", err_brief));
    } else {
        errors.push("未找到 Calibre ebook-convert.exe".to_string());
    }

    let brief: String = errors.join("；").chars().take(200).collect();
    Err(format!(
        "[UNSUPPORTED]DOC 转换失败（Windows 可安装 Microsoft Word、LibreOffice 或 Calibre 任一组件以支持 .doc）：{}",
        if brief.is_empty() { "无可用转换器".to_string() } else { brief }
    ))
}

pub fn convert_with_calibre_to_path(
    src: &Path,
    cache_dir: &Path,
    password: Option<&str>,
) -> Result<String, String> {
    let bin = find_calibre_binary().ok_or_else(|| {
        "[NO_CALIBRE]未检测到本机安装的 Calibre。ReadBook Ultra 不会捆绑或自动下载它；如需转换非 DRM 的 KFX 文件，可从 calibre-ebook.com 自行安装 Calibre 后再试。".to_string()
    })?;
    let out_dir = cache_dir.join("calibre");
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    let key = format!("calibre-v1|{}", file_fingerprint(src));
    let out_path = out_dir.join(format!("{}.epub", short_hash(&key)));
    if out_path.is_file()
        && std::fs::metadata(&out_path)
            .map(|m| m.len() > 100)
            .unwrap_or(false)
    {
        return Ok(out_path.to_string_lossy().into_owned());
    }
    let out_str = out_path.to_string_lossy().into_owned();
    let src_str = src.to_string_lossy().into_owned();
    let mut args = vec![src_str.as_str(), out_str.as_str()];
    if let Some(pwd) = password {
        args.push("--password");
        args.push(pwd);
    }
    let (ok, _stdout, err) = crate::util::run_command_timeout(&bin.to_string_lossy(), &args, 120)?;
    if !ok || !out_path.is_file() {
        let msg = err.trim().chars().take(500).collect::<String>();
        if msg.to_ascii_lowercase().contains("drm") {
            return Err("[DRM]该文件受 DRM 保护，Calibre 也无法在未去除 DRM 的情况下转换。".into());
        }
        return Err(format!(
            "[UNSUPPORTED]Calibre 转换失败：{}",
            if msg.is_empty() { "未知错误" } else { &msg }
        ));
    }
    Ok(out_str)
}

pub const CONVERTED_CACHE_DEFAULT_MAX_BYTES: u64 = 512 * 1024 * 1024;

/// Effective converted-EPUB cache cap in bytes (overridable via `RB_CONVERT_CACHE_MB`).
pub fn converted_cache_max_bytes() -> u64 {
    std::env::var("RB_CONVERT_CACHE_MB")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(|mb| mb.clamp(32, 8192) * 1024 * 1024)
        .unwrap_or(CONVERTED_CACHE_DEFAULT_MAX_BYTES)
}

fn touch_cache_mtime(path: &Path) {
    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = f.set_times(std::fs::FileTimes::new().set_modified(std::time::SystemTime::now()));
    }
}

/// Bounds the converted EPUB cache directory to `max_bytes`, evicting least-recently used
/// cache files first. Only `conv2-*.epub` / `conv3-*.epub` files are ever removed; also
/// cleans legacy uncompressed `conv2-*` caches. Returns bytes freed.
pub fn prune_converted_cache(converted_dir: &Path, max_bytes: u64) -> u64 {
    let Ok(rd) = std::fs::read_dir(converted_dir) else {
        return 0;
    };
    let mut items: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !(name.starts_with("conv2-") || name.starts_with("conv3-")) || !name.ends_with(".epub") {
            continue;
        }
        let Ok(ft) = entry.file_type() else { continue; };
        if !ft.is_file() {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue; };
        let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        items.push((entry.path(), meta.len(), mtime));
    }
    let mut total: u64 = items.iter().map(|x| x.1).sum();
    if total <= max_bytes {
        return 0;
    }
    items.sort_by_key(|x| x.2);
    let mut freed = 0u64;
    for (p, len, _) in items {
        if total <= max_bytes {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(len);
            freed += len;
        }
    }
    freed
}

fn write_cached_epub(cache_dir: &Path, fingerprint: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = cache_dir.join("converted");
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建缓存目录：{}", e))?;
    let final_path = dir.join(format!("{}.epub", fingerprint));
    if final_path.is_file() {
        if let Ok(meta) = std::fs::metadata(&final_path) {
            if meta.len() as usize == bytes.len() {
                return Ok(final_path);
            }
        }
    }
    let tmp_path = dir.join(format!("{}.tmp-{}", fingerprint, std::process::id()));
    std::fs::write(&tmp_path, bytes).map_err(|e| format!("写入转换缓存失败：{}", e))?;
    std::fs::rename(&tmp_path, &final_path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_path);
        format!("保存转换缓存失败：{}", e)
    })?;
    let _ = prune_converted_cache(&dir, converted_cache_max_bytes());
    Ok(final_path)
}

#[derive(Debug)]
pub struct BuiltReflow {
    pub backing: Backing,
    pub from_cache: bool,
    pub convert_ms: f64,
}

/// Opens any reflowable source file and returns an mmap-backed EPUB handle input.
pub fn open_reflow_backing(
    path: &Path,
    format: &str,
    cache_dir: &Path,
) -> Result<BuiltReflow, String> {
    let fmt = format.to_ascii_lowercase();
    if fmt == "epub" {
        let backing = backing_from_file(path)?;
        ZipArchive::new(backing.clone())
            .map_err(|e| format!("[UNSUPPORTED]EPUB ZIP 结构损坏：{}", e))?;
        return Ok(BuiltReflow {
            backing,
            from_cache: true,
            convert_ms: 0.0,
        });
    }
    let fingerprint = format!("conv3-{}", file_fingerprint(path));
    let cached_path = cache_dir
        .join("converted")
        .join(format!("{}.epub", fingerprint));
    if cached_path.is_file() {
        if let Ok(backing) = backing_from_file(&cached_path) {
            if ZipArchive::new(backing.clone()).is_ok() {
                touch_cache_mtime(&cached_path);
                return Ok(BuiltReflow {
                    backing,
                    from_cache: true,
                    convert_ms: 0.0,
                });
            }
        }
    }

    let t0 = Instant::now();
    let epub_bytes: Vec<u8> = match fmt.as_str() {
        "mobi" | "azw" | "azw3" | "prc" => {
            let raw = std::fs::read(path).map_err(|e| format!("读取文件失败：{}", e))?;
            let epub = fumi_mobi::to_epub(&raw).map_err(|e| match e {
                fumi_mobi::Error::Encrypted => "[DRM]这本 Kindle 书受 DRM 加密保护，无法在本地解密阅读。请使用 Kindle 官方应用，或导入无 DRM 版本。".to_string(),
                fumi_mobi::Error::NotMobi => "[UNSUPPORTED]文件不是有效的 MOBI/AZW/AZW3 格式".to_string(),
                other => format!("[UNSUPPORTED]Kindle 格式解析失败：{}", other),
            })?;
            epub
        }
        "docx" => {
            let raw = std::fs::read(path).map_err(|e| e.to_string())?;
            fumi_office::docx_to_epub(&raw)
                .map_err(|e| format!("[UNSUPPORTED]DOCX 解析失败：{}", e))?
        }
        "odt" => {
            let raw = std::fs::read(path).map_err(|e| e.to_string())?;
            fumi_office::odt_to_epub(&raw)
                .map_err(|e| format!("[UNSUPPORTED]ODT 解析失败：{}", e))?
        }
        "rtf" => {
            let raw = std::fs::read(path).map_err(|e| e.to_string())?;
            fumi_office::rtf_to_epub(&raw, &|_cs, bytes| {
                if std::str::from_utf8(bytes).is_ok() {
                    String::from_utf8_lossy(bytes).into_owned()
                } else {
                    GB18030.decode(bytes).0.into_owned()
                }
            })
        }
        "doc" => {
            if cfg!(target_os = "macos") {
                let src = path.to_string_lossy().into_owned();
                let (ok, out, err) = crate::util::run_command_timeout(
                    "/usr/bin/textutil",
                    &["-convert", "rtf", "-stdout", &src],
                    40,
                )?;
                if !ok || out.is_empty() {
                    return Err(format!(
                        "[UNSUPPORTED]DOC 转换失败（textutil）：{}",
                        err.chars().take(200).collect::<String>()
                    ));
                }
                fumi_office::rtf_to_epub(&out, &|_cs, b| GB18030.decode(b).0.into_owned())
            } else {
                convert_doc_epub_bytes(path)?
            }
        }
        "txt" => {
            let raw = std::fs::read(path).map_err(|e| format!("读取文本失败：{}", e))?;
            let (decoded, _enc) = decode_text_bytes(&raw);
            let fname = path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "book.txt".into());
            horizontal_plain_epub(&decoded, &fname)?
        }
        "html" => {
            let raw = std::fs::read(path).map_err(|e| e.to_string())?;
            let cs = fumi_text::html_charset(&raw);
            let enc = Encoding::for_label(cs.as_bytes()).unwrap_or(UTF_8);
            let text = enc.decode(&raw).0.into_owned();
            let fname = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "网页".into());
            fumi_text::html_to_epub(&text, &fname)
        }
        "md" => {
            let raw = std::fs::read(path).map_err(|e| e.to_string())?;
            let (text, _) = decode_text_bytes(&raw);
            crate::markdown::build_markdown_epub(path, &text, &clean_filename_title(path))?
        }
        "fb2" => {
            let raw = std::fs::read(path).map_err(|e| e.to_string())?;
            epub_bytes_from_fb2(&raw, &clean_filename_title(path))?
        }
        "kfx" => {
            let raw = std::fs::read(path).map_err(|e| e.to_string())?;
            if is_kfx_drm(&raw) {
                return Err("[DRM]该 KFX 文件包含 Amazon DRM 加密（DRMION / voucher），不能在本地解密阅读。请在 Kindle 官方应用中打开，或使用合法无 DRM 版本。".into());
            }
            if raw.starts_with(b"PK\x03\x04") {
                return Err("[UNSUPPORTED]该文件是 KFX-zip / 打包容器（非单体 CONT KFX）。若已移除 DRM，可点击「用本机 Calibre 转换并阅读」。".into());
            }
            if !raw.starts_with(b"CONT") {
                return Err("[UNSUPPORTED]KFX 文件结构不是单体 CONT 容器。若是 Kindle 下载的分片 KFX+SDR 目录或 KFX-zip，可在无 DRM 前提下使用「用本机 Calibre 转换并阅读」。".into());
            }
            let book = ebook_rs::KfxBook::parse(&raw)
                .map_err(|e| format!("[UNSUPPORTED]非 DRM KFX 解析失败（部分 KFX 变体暂不支持）：{}。可尝试用本机 Calibre 转换。", e))?;
            book.export_epub3_bytes()
                .map_err(|e| format!("[UNSUPPORTED]KFX 转换失败：{}", e))?
        }
        _ => return Err(format!("[UNSUPPORTED]暂不支持的电子书格式：{}", fmt)),
    };

    if epub_bytes.len() < 22 {
        return Err("[UNSUPPORTED]解析结果为空，文件内容可能损坏或受保护".into());
    }
    // Validate generated EPUB before caching.
    Epub::open(epub_bytes.clone())
        .map_err(|e| format!("[UNSUPPORTED]生成内部 EPUB 无效：{}", e))?;
    let final_path = write_cached_epub(cache_dir, &fingerprint, &epub_bytes)?;
    drop(epub_bytes);
    let backing = backing_from_file(&final_path)?;
    let convert_ms = t0.elapsed().as_secs_f64() * 1000.0;
    Ok(BuiltReflow {
        backing,
        from_cache: false,
        convert_ms,
    })
}

/// Fast library import metadata + cover probe (avoids full conversion for Kindle/DOCX/TXT).
pub fn probe_for_library(
    path: &Path,
    format: &str,
    pdf_mgr: Option<&crate::pdf_engine::PdfManager>,
) -> Result<ProbeMeta, String> {
    let mut m = probe_for_library_inner(path, format, pdf_mgr)?;
    let polished = crate::util::polish_title_string(&m.title);
    if !polished.is_empty() {
        m.title = polished;
    } else {
        m.title = crate::util::polish_title_string(&clean_filename_title(path));
    }
    if m.author.trim().is_empty() || m.author.trim() == "未知作者" {
        let fa = author_from_filename(path);
        if !fa.is_empty() {
            m.author = fa;
        }
    }
    Ok(m)
}

fn probe_for_library_inner(
    path: &Path,
    format: &str,
    pdf_mgr: Option<&crate::pdf_engine::PdfManager>,
) -> Result<ProbeMeta, String> {
    let raw_head = std::fs::File::open(path)
        .ok()
        .and_then(|mut f| {
            use std::io::Read;
            let mut buf = vec![0u8; 262144];
            let n = f.read(&mut buf).ok()?;
            buf.truncate(n);
            Some(buf)
        })
        .unwrap_or_default();
    let fmt = {
        let detected = detect_format(path, &raw_head);
        if is_supported_ext(&detected) {
            detected
        } else {
            format.to_string()
        }
    };
    match fmt.as_str() {
        "pdf" => {
            let mgr = pdf_mgr.ok_or_else(|| "[UNSUPPORTED]PDF 引擎不可用".to_string())?;
            let sid = format!(
                "probe-{}",
                std::process::id() as u64
                    ^ (std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos() as u64)
            );
            let meta = match mgr.open_document(&sid, path, None) {
                Ok(m) => m,
                Err(e) => {
                    mgr.close_document(&sid);
                    return Err(e);
                }
            };
            mgr.close_document(&sid);
            let cover_png = mgr.render_cover_png(path, 480).ok();
            Ok(ProbeMeta {
                format: "pdf".into(),
                title: crate::util::polish_title_string(&clean_filename_title(path)),
                author: String::new(),
                language: String::new(),
                fixed_layout: true,
                page_count: meta.page_count as i64,
                has_cover: cover_png.is_some(),
                cover_bytes: cover_png,
            })
        }
        "mobi" | "azw" | "azw3" | "prc" => {
            let raw = std::fs::read(path).map_err(|e| e.to_string())?;
            let mut meta = probe_kindle_header(path, &raw)?;
            meta.format = format.to_string();
            Ok(meta)
        }
        "epub" => {
            let backing = backing_from_file(path)?;
            let epub = open_epub(backing)?;
            let m = &epub.package.metadata;
            let title = clean_title_candidate(&m.title, path);
            let author = m
                .creators
                .iter()
                .filter(|a| !a.trim().is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join(" / ");
            let mut cover_bytes = None;
            if let Some(ci) = epub.package.cover_image {
                if let Some(item) = epub.package.manifest.get(ci) {
                    if let Ok(bytes) = epub.read(&item.path) {
                        cover_bytes = Some(bytes.into_owned());
                    }
                }
            }
            if cover_bytes.is_none() {
                // Fallback: first image in first spine doc
                if let Some(sp) = epub.package.spine.first() {
                    if let Some(manifest) = epub.package.manifest.get(sp.manifest) {
                        if let Ok(raw_html) = epub.read_to_string_lossy(&manifest.path) {
                            if let Some(src) = first_img_src(&raw_html) {
                                let (img_path, _) = resolve_href(&manifest.path, &src);
                                let real = epub.resource_path(&img_path).to_string();
                                if let Ok(bytes) = epub.read(&real) {
                                    cover_bytes = Some(bytes.into_owned());
                                }
                            }
                        }
                    }
                }
            }
            let has_cover = cover_bytes.is_some();
            Ok(ProbeMeta {
                format: "epub".into(),
                title,
                author,
                language: m.language.clone(),
                fixed_layout: epub.package.fixed_layout
                    || epub.package.spine.iter().any(|s| s.fixed_layout),
                page_count: 0,
                cover_bytes,
                has_cover,
            })
        }
        "md" => {
            let raw = std::fs::File::open(path)
                .ok()
                .and_then(|mut f| {
                    use std::io::Read;
                    let mut buf = vec![0u8; 512 * 1024];
                    let n = f.read(&mut buf).ok()?;
                    buf.truncate(n);
                    Some(buf)
                })
                .unwrap_or_default();
            let (text, _) = decode_text_bytes(&raw);
            let (title, author, language) = crate::markdown::probe_markdown_metadata(&text, &clean_filename_title(path));
            Ok(ProbeMeta {
                format: "md".into(),
                title: crate::util::polish_title_string(&title),
                author,
                language,
                fixed_layout: false,
                page_count: 0,
                cover_bytes: None,
                has_cover: false,
            })
        }
        "doc" => Ok(ProbeMeta {
            format: "doc".into(),
            title: clean_title_candidate("", path),
            author: String::new(),
            language: String::new(),
            fixed_layout: false,
            page_count: 0,
            cover_bytes: None,
            has_cover: false,
        }),
        "docx" | "odt" => {
            let raw = std::fs::read(path).map_err(|e| e.to_string())?;
            let mut title = String::new();
            let mut author = String::new();
            if let Ok(z) = ZipArchive::new(&raw[..]) {
                if let Ok(core) = z.read_to_string("docProps/core.xml") {
                    title = extract_between_tag(&core, "dc:title").unwrap_or_default();
                    author = extract_between_tag(&core, "dc:creator").unwrap_or_default();
                }
            }
            Ok(ProbeMeta {
                format: fmt,
                title: clean_title_candidate(&title, path),
                author: author.trim().to_string(),
                language: String::new(),
                fixed_layout: false,
                page_count: 0,
                cover_bytes: None,
                has_cover: false,
            })
        }
        "kfx" => {
            // Validate magic + DRM cheaply, defer heavy KFX Ion parse to open time.
            let raw = std::fs::read(path).map_err(|e| e.to_string())?;
            if is_kfx_drm(&raw) {
                return Err("[DRM]该 Kindle KFX 文件受 DRM 保护，无法直接阅读。".into());
            }
            if !raw.starts_with(b"CONT") {
                return Err(
                    "[UNSUPPORTED]KFX 不是单体 CONT 容器（分片或打包 KFX 请用本机 Calibre 转换）"
                        .into(),
                );
            }
            Ok(ProbeMeta {
                format: "kfx".into(),
                title: crate::util::polish_title_string(&clean_filename_title(path)),
                author: String::new(),
                language: String::new(),
                fixed_layout: false,
                page_count: 0,
                cover_bytes: None,
                has_cover: false,
            })
        }
        _ => {
            // TXT / RTF / HTML / MD / DOC / FB2: title from filename (TXT author detected on open or cheaply here)
            let mut author = String::new();
            if fmt == "txt" {
                if let Ok(mut f) = File::open(path) {
                    use std::io::Read;
                    let mut buf = vec![0u8; 8192];
                    if let Ok(n) = f.read(&mut buf) {
                        let (text, _) = decode_text_bytes(&buf[..n]);
                        for line in text.lines().take(25) {
                            let l = line.trim();
                            for p in ["作者：", "作者:", "作者:"] {
                                if let Some(rest) = l.strip_prefix(p) {
                                    let a = rest.trim();
                                    if !a.is_empty() && a.chars().count() <= 40 {
                                        author = a.to_string();
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Ok(ProbeMeta {
                format: fmt,
                title: crate::util::polish_title_string(&clean_filename_title(path)),
                author,
                language: String::new(),
                fixed_layout: false,
                page_count: 0,
                cover_bytes: None,
                has_cover: false,
            })
        }
    }
}

fn first_img_src(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let pos = lower.find("<img").or_else(|| lower.find("<image"))?;
    let end = crate::util::find_tag_end(html, pos);
    let tag = &html[pos..end.min(html.len())];
    for key in ["src=", "href=", "xlink:href="] {
        if let Some(kp) = tag.to_ascii_lowercase().find(key) {
            let after = tag[kp + key.len()..].trim_start();
            let q = after.chars().next()?;
            if q == '"' || q == '\'' {
                let rest = &after[1..];
                let e = rest.find(q)?;
                return Some(rest[..e].to_string());
            }
        }
    }
    None
}

/// Helper on Epub for lossy string read without requiring UTF-8 strictness.
pub trait EpubReadLossy<D: AsRef<[u8]>> {
    fn read_to_string_lossy(&self, path: &str) -> Result<String, String>;
}

impl<D: AsRef<[u8]>> EpubReadLossy<D> for Epub<D> {
    fn read_to_string_lossy(&self, path: &str) -> Result<String, String> {
        self.read(path)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .map_err(|e| e.to_string())
    }
}

pub fn page_progression_rtl(epub_rtl: bool) -> PageProgression {
    if epub_rtl {
        PageProgression::Rtl
    } else {
        PageProgression::Ltr
    }
}

#[cfg(test)]
mod converted_cache_tests {
    use super::*;
    use std::fs::FileTimes;
    use std::time::{Duration, SystemTime};

    fn write_aged(dir: &Path, name: &str, len: usize, age_secs: u64) {
        let p = dir.join(name);
        std::fs::write(&p, vec![0u8; len]).unwrap();
        let t = SystemTime::now() - Duration::from_secs(age_secs);
        let f = std::fs::OpenOptions::new().write(true).open(&p).unwrap();
        f.set_times(FileTimes::new().set_modified(t)).unwrap();
    }

    #[test]
    fn prune_evicts_oldest_cache_files_and_ignores_unrelated_files() {
        let d = tempfile::tempdir().unwrap();
        write_aged(d.path(), "conv2-old.epub", 300, 300);
        write_aged(d.path(), "conv3-mid.epub", 300, 200);
        write_aged(d.path(), "conv3-new.epub", 300, 10);
        std::fs::write(d.path().join("notes.txt"), b"keep me").unwrap();
        std::fs::write(d.path().join("conv3-partial.tmp-123"), b"temp").unwrap();
        let freed = prune_converted_cache(d.path(), 600);
        assert_eq!(freed, 300);
        assert!(!d.path().join("conv2-old.epub").exists(), "oldest evicted");
        assert!(d.path().join("conv3-mid.epub").exists());
        assert!(d.path().join("conv3-new.epub").exists());
        assert!(d.path().join("notes.txt").exists());
        assert!(d.path().join("conv3-partial.tmp-123").exists());
    }

    #[test]
    fn prune_noop_when_under_budget_or_dir_missing() {
        let d = tempfile::tempdir().unwrap();
        write_aged(d.path(), "conv3-a.epub", 100, 10);
        assert_eq!(prune_converted_cache(d.path(), 500), 0);
        assert_eq!(prune_converted_cache(&d.path().join("missing-subdir"), 10), 0);
        assert!(d.path().join("conv3-a.epub").exists());
    }
}
