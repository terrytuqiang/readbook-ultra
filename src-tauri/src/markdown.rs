//! First-class Markdown reader support.
//!
//! Parses CommonMark + GFM (tables, task lists, strikethrough, footnotes) with
//! `pulldown-cmark`, extracts YAML front-matter metadata, builds heading anchors and
//! a multi-level TOC, embeds referenced local images into the internal EPUB package
//! (deduplicated, with size and extension guards), and sanitizes every section with
//! the same `clean_section_html` filter used by the live reader session.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use pulldown_cmark::{html, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_SINGLE_SPLIT_BYTES: usize = 120_000;

const MD_CSS: &str = "body{margin:0;padding:0;overflow-wrap:break-word}p{text-align:left;text-indent:0;margin:0 0 .75em 0}h1,h2,h3,h4,h5,h6{font-weight:600;line-height:1.35;text-indent:0;text-align:left;break-after:avoid;margin:1.3em 0 .6em}h1{font-size:1.55em;padding-bottom:.25em;border-bottom:1px solid rgba(128,128,128,.25)}h2{font-size:1.3em}h3{font-size:1.15em}h4{font-size:1.05em}h5,h6{font-size:1em}li{text-indent:0;text-align:left;margin:.22em 0}li>p{margin:.15em 0 .35em 0}ul,ol{margin:.4em 0 .8em 0;padding-left:1.6em}pre{white-space:pre-wrap;overflow-wrap:anywhere;margin:0 0 .9em 0;padding:.65em .85em;background:rgba(127,127,127,.1);border-radius:6px}code{font-family:ui-monospace,SFMono-Regular,Consolas,monospace;font-size:.9em}pre code{background:transparent;padding:0;font-size:inherit}p code,li code,td code,th code{background:rgba(127,127,127,.12);border-radius:4px;padding:0 .28em}blockquote{margin:.8em 0;padding:.25em 1em;border-left:3px solid rgba(128,128,128,.4);opacity:.92}table{border-collapse:collapse;max-width:100%;margin:.8em 0;font-size:.94em}th,td{border:1px solid rgba(128,128,128,.32);padding:.35em .6em;text-align:left;vertical-align:top;text-indent:0;word-break:break-word}th{font-weight:600}img{max-width:100%;height:auto;border-radius:4px;margin:.35em 0}hr{border:0;border-top:1px solid rgba(128,128,128,.3);margin:1.6em 0}a{text-underline-offset:2px}del{opacity:.75}.rb-md-check{display:inline-block;min-width:1.15em;margin-right:.15em;color:#7a746d}.rb-md-check.checked{font-weight:600;color:#4a5e45}.md-missing-img,.md-ext-img{font-size:.9em;opacity:.8}";

fn level_no(l: HeadingLevel) -> u8 {
    match l {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn escape_html(s: &str) -> String {
    crate::util::xml_escape(s)
}

/// Sanitize user-supplied raw HTML tags/blocks at conversion time without baking
/// session-specific resource URLs into the stored EPUB. Live sessions run
/// `clean_section_html` again with their real session ID on delivery.
fn sanitize_raw_html_fragment(raw: &str, css_out: &mut Vec<String>) -> String {
    const SENTINEL: &str = "md-sanitize-sentinel";
    let cleaned = crate::util::clean_section_html(raw, "md-section.xhtml", SENTINEL, |_| None);
    if !cleaned.css_text.trim().is_empty() {
        css_out.push(cleaned.css_text);
    }
    let prefix = crate::util::asset_url(SENTINEL, "");
    cleaned.body_html.replace(&prefix, "")
}

fn safe_link_href(url: &str) -> String {
    let low = url.trim().to_ascii_lowercase();
    if low.starts_with("javascript:") || low.starts_with("vbscript:") || low.starts_with("data:text/html") {
        String::new()
    } else {
        url.to_string()
    }
}

fn clean_heading_label(raw: &str) -> String {
    let t = raw.trim().trim_end_matches('#').trim();
    t.trim_matches('`').trim().to_string()
}

/// Split leading YAML front matter (`---` ... `---` / `...`) from Markdown body.
pub fn split_front_matter(text: &str) -> (HashMap<String, String>, &str) {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let rest = if let Some(r) = text.strip_prefix("---\r\n") {
        r
    } else if let Some(r) = text.strip_prefix("---\n") {
        r
    } else {
        return (HashMap::new(), text);
    };
    let mut fields = HashMap::new();
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        offset += line.len();
        let l = line.trim_end_matches(['\r', '\n']).trim();
        if l == "---" || l == "..." {
            return (fields, &rest[offset..]);
        }
        if let Some((k, v)) = l.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            let val = if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
                || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
            {
                &val[1..val.len() - 1]
            } else {
                val.split('#').next().unwrap_or(val).trim()
            };
            if !key.is_empty() && !fields.contains_key(&key) {
                fields.insert(key, val.to_string());
            }
        }
    }
    (HashMap::new(), text)
}

fn guess_language_tag(body: &str, fields: &HashMap<String, String>) -> String {
    for k in ["lang", "language"] {
        if let Some(v) = fields.get(k) {
            let v = v.trim();
            if !v.is_empty() {
                return v.to_string();
            }
        }
    }
    fumi_text::guess_language(body).to_string()
}

/// Cheap metadata probe for library import (title / author / language).
pub fn probe_markdown_metadata(text: &str, fallback_title: &str) -> (String, String, String) {
    let (fields, body) = split_front_matter(text);
    let mut title = fields.get("title").cloned().unwrap_or_default().trim().to_string();
    if title.is_empty() {
        for line in body.lines().take(120) {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("# ").or_else(|| t.strip_prefix("#\t")) {
                title = clean_heading_label(rest);
                break;
            }
        }
    }
    if title.is_empty() {
        title = fallback_title.trim().to_string();
    }
    if title.is_empty() {
        title = "未命名 Markdown".to_string();
    }
    let author = fields
        .get("author")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let language = guess_language_tag(body, &fields);
    (title, author, language)
}

struct HeadingInfo {
    level: u8,
    label: String,
    chunk: usize,
    id: String,
}

fn local_path_from_href(href: &str, source_dir: Option<&Path>) -> Option<PathBuf> {
    let raw = href.trim();
    if raw.is_empty()
        || raw.starts_with("data:")
        || raw.starts_with("http://")
        || raw.starts_with("https://")
        || raw.starts_with("//")
    {
        return None;
    }
    // Strip query/fragment BEFORE percent-decoding so encoded %23 / %3F in filenames survive.
    let no_frag = raw.split(['?', '#']).next().unwrap_or(raw);
    let decoded = crate::util::decode_percent(no_frag);
    let normalized = decoded.replace('\\', "/");
    if let Some(rest) = normalized.strip_prefix("file://").or_else(|| normalized.strip_prefix("file:")) {
        let p = if cfg!(windows) && rest.len() >= 3 && rest.as_bytes()[0] == b'/' && rest.as_bytes()[2] == b':' {
            &rest[1..]
        } else {
            rest
        };
        return Some(PathBuf::from(p));
    }
    let p = Path::new(&normalized);
    if p.is_absolute() {
        Some(p.to_path_buf())
    } else {
        source_dir.map(|d| d.join(p))
    }
}

fn try_embed_local_image(
    dest_url: &str,
    source_dir: Option<&Path>,
    resources: &mut Vec<fumi_text::Resource>,
    cache: &mut HashMap<PathBuf, String>,
) -> Option<String> {
    let candidate = local_path_from_href(dest_url, source_dir)?;
    let canon = candidate.canonicalize().ok()?;
    if let Some(existing) = cache.get(&canon) {
        return Some(existing.clone());
    }
    let meta = std::fs::metadata(&canon).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let ext = canon
        .extension()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let ext = match ext.as_str() {
        "jpg" | "jpeg" => "jpg",
        "png" => "png",
        "gif" => "gif",
        "webp" => "webp",
        "bmp" => "bmp",
        _ => return None,
    };
    let bytes = std::fs::read(&canon).ok()?;
    let rel_path = format!("md-images/img-{}.{}", resources.len() + 1, ext);
    resources.push(fumi_text::Resource {
        path: rel_path.clone(),
        data: bytes,
    });
    cache.insert(canon, rel_path.clone());
    Some(rel_path)
}

/// Build an EPUB `Package` from Markdown text.
///
/// `source_dir` is the directory of the original `.md` file used to resolve local
/// relative images. When `None`, local images render a graceful placeholder.
pub fn build_markdown_package(
    text: &str,
    fallback_title: &str,
    source_dir: Option<&Path>,
) -> fumi_text::Package {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let (fields, body) = split_front_matter(text);

    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS;
    let raw_events: Vec<Event> = Parser::new_ext(body, opts).collect();

    let count_heading = |want: HeadingLevel| {
        raw_events
            .iter()
            .filter(|e| matches!(e, Event::Start(Tag::Heading { level, .. }) if *level == want))
            .count()
    };
    let plain_total: usize = raw_events
        .iter()
        .map(|e| match e {
            Event::Text(t) | Event::Code(t) => t.len(),
            _ => 0,
        })
        .sum();
    let h1_count = count_heading(HeadingLevel::H1);
    let h2_count = count_heading(HeadingLevel::H2);
    // Keep normal single-title Markdown documents continuous so paging does not chop
    // every ## subsection into tiny pages; split chapters on multiple H1s or very long
    // H2-structured manuscripts.
    let split_level: u8 = if h1_count >= 2 {
        1
    } else if plain_total > MAX_SINGLE_SPLIT_BYTES && h2_count >= 3 {
        2
    } else {
        0
    };

    let mut chunks: Vec<(String, String)> = Vec::new();
    let mut cur_events: Vec<Event> = Vec::new();
    let mut cur_css: Vec<String> = Vec::new();
    let mut cur_text_len = 0usize;
    let mut headings: Vec<HeadingInfo> = Vec::new();
    let mut resources: Vec<fumi_text::Resource> = Vec::new();
    let mut image_cache: HashMap<PathBuf, String> = HashMap::new();
    let mut heading_seq = 0usize;
    let mut open_heading: Option<(u8, String, String, usize)> = None;

    let flush_chunk = |events: &mut Vec<Event>, css: &mut Vec<String>, text_len: &mut usize, chunks: &mut Vec<(String, String)>| {
        if events.is_empty() {
            return;
        }
        let mut html_body = String::new();
        html::push_html(&mut html_body, std::mem::take(events).into_iter());
        if html_body.trim().is_empty() && *text_len == 0 {
            css.clear();
            return;
        }
        chunks.push((html_body, css.join("\n")));
        css.clear();
        *text_len = 0;
    };

    let mut i = 0usize;
    while i < raw_events.len() {
        match &raw_events[i] {
            Event::Start(Tag::Heading { level, .. }) => {
                let lv = level_no(*level);
                if split_level > 0 && lv <= split_level && cur_text_len > 0 {
                    flush_chunk(&mut cur_events, &mut cur_css, &mut cur_text_len, &mut chunks);
                }
                heading_seq += 1;
                let id = format!("md-h-{}", heading_seq);
                cur_events.push(Event::Html(
                    format!("<h{} id=\"{}\">", lv, id).into(),
                ));
                open_heading = Some((lv, String::new(), id, chunks.len()));
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((lv, label, id, chunk_idx)) = open_heading.take() {
                    cur_events.push(Event::Html(format!("</h{}>", lv).into()));
                    let clean_label = label.trim().to_string();
                    if !clean_label.is_empty() {
                        headings.push(HeadingInfo {
                            level: lv,
                            label: clean_label,
                            chunk: chunk_idx,
                            id,
                        });
                    }
                }
            }
            Event::Start(Tag::Image { dest_url, title, .. }) => {
                let mut depth = 1usize;
                let mut j = i + 1;
                let mut alt = String::new();
                while j < raw_events.len() && depth > 0 {
                    match &raw_events[j] {
                        Event::Start(Tag::Image { .. }) => {
                            depth += 1;
                        }
                        Event::End(TagEnd::Image) => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        Event::Text(t) | Event::Code(t) => {
                            alt.push_str(t);
                        }
                        _ => {}
                    }
                    j += 1;
                }
                let src = dest_url.trim();
                let low_src = src.to_ascii_lowercase();
                let alt_clean = alt.trim();
                let alt_attr = escape_html(alt_clean);
                let title_attr = if title.trim().is_empty() {
                    String::new()
                } else {
                    format!(" title=\"{}\"", escape_html(title.trim()))
                };
                let tag_html = if low_src.starts_with("data:image/") {
                    format!("<img src=\"{}\" alt=\"{}\"{} />", escape_html(src), alt_attr, title_attr)
                } else if low_src.starts_with("http://") || low_src.starts_with("https://") || low_src.starts_with("//") {
                    let label = if alt_clean.is_empty() { src } else { alt_clean };
                    format!(
                        "<span class=\"md-ext-img\">[外部图片：<a href=\"{}\">{}</a>]</span>",
                        escape_html(src),
                        escape_html(label)
                    )
                } else if let Some(rel) = try_embed_local_image(src, source_dir, &mut resources, &mut image_cache) {
                    format!("<img src=\"{}\" alt=\"{}\"{} />", escape_html(&rel), alt_attr, title_attr)
                } else {
                    let label = if alt_clean.is_empty() { src } else { alt_clean };
                    format!(
                        "<span class=\"md-missing-img\">[图片：{}（本地文件未找到或格式不支持）]</span>",
                        escape_html(label)
                    )
                };
                cur_events.push(Event::Html(tag_html.into()));
                // Skip inner alt events and the closing TagEnd::Image.
                i = (j + 1).min(raw_events.len());
                continue;
            }
            Event::TaskListMarker(checked) => {
                let cls = if *checked { "rb-md-check checked" } else { "rb-md-check" };
                let glyph = if *checked { '☑' } else { '☐' };
                cur_events.push(Event::Html(
                    format!("<span class=\"{}\">{}</span> ", cls, glyph).into(),
                ));
            }
            Event::Start(Tag::Link { link_type, dest_url, title, id }) => {
                let safe_href = safe_link_href(dest_url);
                cur_events.push(Event::Start(Tag::Link {
                    link_type: *link_type,
                    dest_url: safe_href.into(),
                    title: title.clone(),
                    id: id.clone(),
                }));
            }
            Event::Html(h) | Event::InlineHtml(h) => {
                if let Some((_, label, _, _)) = open_heading.as_mut() {
                    label.push_str(h);
                }
                cur_text_len += h.len();
                let clean_h = sanitize_raw_html_fragment(h, &mut cur_css);
                cur_events.push(Event::Html(clean_h.into()));
            }
            e => {
                if let Some((_, label, _, _)) = open_heading.as_mut() {
                    match e {
                        Event::Text(t) | Event::Code(t) => label.push_str(t),
                        _ => {}
                    }
                }
                if let Event::Text(t) | Event::Code(t) = e {
                    cur_text_len += t.len();
                }
                cur_events.push(e.clone());
            }
        }
        i += 1;
    }
    flush_chunk(&mut cur_events, &mut cur_css, &mut cur_text_len, &mut chunks);

    let title = probe_markdown_metadata(text, fallback_title).0;
    let author = fields
        .get("author")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let lang = guess_language_tag(body, &fields);

    let section_path = |idx: usize| format!("md-section-{}.xhtml", idx);
    let mut sections = Vec::new();
    if chunks.is_empty() {
        let content = format!(
            "{}<p class=\"md-empty\">（本文档没有正文内容）</p>{}",
            fumi_text::document_head(&title, &lang, MD_CSS),
            fumi_text::DOCUMENT_TAIL
        );
        sections.push(fumi_text::Section {
            path: section_path(0),
            content,
        });
    } else {
        for (idx, (chunk, extra_css)) in chunks.iter().enumerate() {
            let path = section_path(idx);
            // Keep relative image `src` values intact in the stored EPUB so that
            // `session.get_section` can rewrite them with the live session ID.
            let mut content = fumi_text::document_head(&title, &lang, MD_CSS);
            if !extra_css.trim().is_empty() {
                content.push_str("<style>");
                content.push_str(extra_css);
                content.push_str("</style>");
            }
            content.push_str(chunk);
            content.push_str(fumi_text::DOCUMENT_TAIL);
            sections.push(fumi_text::Section {
                path,
                content,
            });
        }
    }

    let flat_toc: Vec<(u8, String, String)> = headings
        .iter()
        .map(|h| {
            (
                h.level,
                h.label.clone(),
                format!("{}#{}", section_path(h.chunk), h.id),
            )
        })
        .collect();

    fumi_text::Package {
        title,
        authors: author.into_iter().collect(),
        language: lang,
        sections,
        toc: fumi_text::Package::toc_tree(&flat_toc),
        resources,
        page_progression: String::new(),
    }
}

/// Build EPUB bytes for a Markdown file on disk (resolving relative images next to it).
pub fn build_markdown_epub(
    path: &Path,
    text: &str,
    fallback_title: &str,
) -> Result<Vec<u8>, String> {
    let pkg = build_markdown_package(text, fallback_title, path.parent());
    Ok(pkg.to_epub())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_matter_extracts_title_author_lang() {
        let src = "---\ntitle: \"我的笔记\"\nauthor: 张三\nlang: zh-CN\n---\n\n# 正文标题\n内容\n";
        let (fields, body) = split_front_matter(src);
        assert_eq!(fields.get("title").map(String::as_str), Some("我的笔记"));
        assert_eq!(fields.get("author").map(String::as_str), Some("张三"));
        assert!(body.contains("# 正文标题"));
        let (t, a, l) = probe_markdown_metadata(src, "fallback");
        assert_eq!(t, "我的笔记");
        assert_eq!(a, "张三");
        assert_eq!(l, "zh-CN");
    }

    #[test]
    fn bom_and_first_h1_fallback() {
        let src = "\u{FEFF}# 实际第一篇\n\n正文";
        let (t, a, _) = probe_markdown_metadata(src, "文件名");
        assert_eq!(t, "实际第一篇");
        assert_eq!(a, "");
    }

    #[test]
    fn gfm_features_render_properly() {
        let src = "# 标题\n\n## 小节\n\n- 列表项 **加粗**\n- [x] 已完成任务\n- [ ] 未完成任务\n\n> 引用一句话\n\n`行内代码` 和 ~~删除线~~\n\n| 名称 | 值 |\n| --- | --- |\n| A | 1 |\n\n```rust\nfn main() { println!(\"hi\"); }\n```\n";
        let pkg = build_markdown_package(src, "fallback", None);
        assert_eq!(pkg.title, "标题");
        assert!(!pkg.sections.is_empty());
        let all: String = pkg.sections.iter().map(|s| s.content.as_str()).collect();
        assert!(all.contains("<strong>加粗</strong>"), "strong missing: {}", all);
        assert!(all.contains("☑") && all.contains("☐"), "task checkboxes missing");
        assert!(!all.contains("<input"), "raw input checkbox must not remain");
        assert!(all.contains("<blockquote>"), "blockquote missing");
        assert!(all.contains("<del>删除线</del>"), "strikethrough missing");
        assert!(all.contains("<table>"), "table missing");
        assert!(all.contains("fn main()"), "code block missing");
    }

    #[test]
    fn all_heading_levels_and_ids_in_toc() {
        let src = "# 一级\n\n#### 四级\n\n##### 五级\n\n###### 六级\n";
        let pkg = build_markdown_package(src, "fallback", None);
        assert_eq!(pkg.sections.len(), 1, "single H1 document stays continuous");
        let s = &pkg.sections[0].content;
        assert!(s.contains("<h1 id=\"md-h-1\">一级</h1>"), "h1 html: {}", s);
        assert!(s.contains("<h4 id=\"md-h-2\">四级</h4>"));
        assert!(s.contains("<h6 id=\"md-h-4\">六级</h6>"));
        assert_eq!(pkg.toc.len(), 1);
        assert_eq!(pkg.toc[0].children.len(), 1);
        assert_eq!(pkg.toc[0].children[0].label, "四级");
    }

    #[test]
    fn multiple_h1_splits_chapters_with_anchors() {
        let src = "# 第一章\n\n内容一\n\n# 第二章\n\n内容二\n";
        let pkg = build_markdown_package(src, "fallback", None);
        assert_eq!(pkg.sections.len(), 2);
        assert!(pkg.sections[1].content.contains("内容二"));
        assert_eq!(pkg.toc.len(), 2);
        assert_eq!(pkg.toc[1].label, "第二章");
        assert!(pkg.toc[1].href.contains("md-section-1.xhtml#"));
    }

    #[test]
    fn raw_html_xss_is_sanitized() {
        let src = "# 安全\n\n<script>window.__pwn=1;</script>\n\n<div onclick=\"evil()\">块</div>\n\n[点我](javascript:alert(1))\n\n![外链](https://tracker.example.com/pixel.png)\n";
        let pkg = build_markdown_package(src, "fallback", None);
        let s = &pkg.sections[0].content;
        let low = s.to_ascii_lowercase();
        assert!(!low.contains("<script"), "script tag survived: {}", s);
        assert!(!low.contains("onclick="), "onclick survived");
        assert!(!low.contains("href=\"javascript:"), "javascript href survived");
        assert!(!low.contains("<img src=\"https://"), "external image must not auto-load");
    }

    #[test]
    fn local_images_embed_deduplicate_and_missing_is_graceful() {
        let dir = tempfile::tempdir().unwrap();
        let img_dir = dir.path().join("assets");
        std::fs::create_dir_all(&img_dir).unwrap();
        let png: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
            0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
            0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
            0x42, 0x60, 0x82,
        ];
        std::fs::write(img_dir.join("图 1.png"), png).unwrap();
        let md = "![封面](assets/%E5%9B%BE%201.png)\n\n![再引一次](<assets/图 1.png>)\n\n![丢失](missing.png)\n";
        let pkg = build_markdown_package(md, "笔记", Some(dir.path()));
        assert_eq!(pkg.resources.len(), 1, "same image must be embedded once");
        assert_eq!(pkg.resources[0].data, png);
        assert_eq!(pkg.resources[0].path, "md-images/img-1.png");
        let body = &pkg.sections[0].content;
        assert!(body.contains("src=\"md-images/img-1.png\""), "img src relative to root section: {}", body);
        assert!(body.contains("md-missing-img"), "missing image placeholder expected");
    }

    #[test]
    fn empty_markdown_still_has_nonempty_spine() {
        let pkg = build_markdown_package("---\ntitle: 只有题头\n---\n", "fallback", None);
        assert_eq!(pkg.sections.len(), 1);
        assert_eq!(pkg.title, "只有题头");
        let epub = pkg.to_epub();
        assert!(epub.len() > 200);
    }
}