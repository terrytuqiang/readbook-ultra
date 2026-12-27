use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, CONTROLS};
use std::path::Path;

const URL_PATH_SET: &AsciiSet = &CONTROLS
    .add(b'%')
    .add(b'#')
    .add(b'?')
    .add(b' ')
    .add(b'"')
    .add(b'\'')
    .add(b'<')
    .add(b'>')
    .add(b'\\')
    .add(0x60)
    .add(b'{')
    .add(b'}');

pub fn encode_url_path(s: &str) -> String {
    utf8_percent_encode(s, URL_PATH_SET).to_string()
}

pub fn decode_percent(s: &str) -> String {
    percent_decode_str(s).decode_utf8_lossy().into_owned()
}

pub fn short_hash(s: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    format!("{:016x}", h.finish())
}

pub fn file_fingerprint(path: &Path) -> String {
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let meta = std::fs::metadata(path).ok();
    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime_ns = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    short_hash(&format!(
        "v4|{}|{}|{}",
        canon.to_string_lossy(),
        size,
        mtime_ns
    ))
}

pub fn mime_for_path(path: &str) -> &'static str {
    let lower = path.rsplit('?').next().unwrap_or(path).to_ascii_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    match ext {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" | "svgz" => "image/svg+xml",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "css" => "text/css; charset=utf-8",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "mp3" => "audio/mpeg",
        "mp4" | "m4v" => "video/mp4",
        "ogg" | "oga" => "audio/ogg",
        _ => "application/octet-stream",
    }
}

/// Resolve an archive-relative href against base_file (full path inside archive, e.g. "OEBPS/ch1.xhtml").
pub fn resolve_href(base_file: &str, href: &str) -> (String, String) {
    let mut h = href.trim().replace('\\', "/");
    let mut fragment = String::new();
    if let Some(idx) = h.find('#') {
        fragment = decode_percent(&h[idx + 1..]);
        h.truncate(idx);
    }
    if let Some(q) = h.find('?') {
        h.truncate(q);
    }
    h = decode_percent(&h);
    let base_dir = if base_file.ends_with('/') {
        base_file.to_string()
    } else {
        base_file
            .rfind('/')
            .map(|i| base_file[..=i].to_string())
            .unwrap_or_default()
    };
    let joined = if h.starts_with('/') {
        h.trim_start_matches('/').to_string()
    } else if h.is_empty() {
        base_file.to_string()
    } else {
        format!("{}{}", base_dir, h)
    };
    let mut parts: Vec<&str> = Vec::new();
    for seg in joined.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    (parts.join("/"), fragment)
}

/// Tauri v2 custom protocol origin prefix (Windows uses http://<scheme>.localhost).
pub fn protocol_base(scheme: &str) -> String {
    #[cfg(windows)]
    {
        format!("http://{}.localhost", scheme)
    }
    #[cfg(not(windows))]
    {
        format!("{}://localhost", scheme)
    }
}

/// Whether a URL points to our local rbres resource protocol (either scheme:// or Windows http(s)://rbres.localhost).
pub fn is_local_res_url(s: &str) -> bool {
    let t = s.trim_start().to_ascii_lowercase();
    t.starts_with("rbres://")
        || t.starts_with("http://rbres.localhost")
        || t.starts_with("https://rbres.localhost")
}

pub fn asset_url(session_id: &str, archive_path: &str) -> String {
    format!(
        "{}/res/{}/{}",
        protocol_base("rbres"),
        encode_url_path(session_id),
        encode_url_path(archive_path)
    )
}

pub fn is_external_url(s: &str) -> bool {
    if is_local_res_url(s) {
        return false;
    }
    let t = s.trim_start();
    t.starts_with("http://") || t.starts_with("https://") || t.starts_with("//")
}

pub fn is_safe_inline_url(s: &str) -> bool {
    let t = s.trim_start().to_ascii_lowercase();
    t.starts_with("data:image/") || is_local_res_url(&t)
}

/// Rewrite CSS url(...) to rbres URLs; drop remote @import and remote url() trackers.
pub fn rewrite_css(css: &str, css_base_file: &str, session_id: &str) -> String {
    let mut out = String::with_capacity(css.len() + css.len() / 8);
    let mut i = 0usize;
    let bytes = css.as_bytes();
    while i < bytes.len() {
        if i + 7 <= bytes.len() && css[i..].to_ascii_lowercase().starts_with("@import") {
            if let Some(semi) = css[i..].find(';') {
                i += semi + 1;
                continue;
            } else {
                break;
            }
        }
        if i + 4 <= bytes.len()
            && bytes
                .get(i..i + 4)
                .map(|s| s.eq_ignore_ascii_case(b"url("))
                .unwrap_or(false)
        {
            let start = i + 4;
            let mut j = start;
            let mut quote: Option<u8> = None;
            while j < bytes.len() {
                let b = bytes[j];
                if let Some(q) = quote {
                    if b == q && (j == 0 || bytes[j - 1] != b'\\') {
                        quote = None;
                    }
                } else if b == b'"' || b == b'\'' {
                    quote = Some(b);
                } else if b == b')' {
                    break;
                }
                j += 1;
            }
            let raw = css[start..j.min(css.len())]
                .trim()
                .trim_matches(|c| c == '"' || c == '\'')
                .trim();
            let low = raw.to_ascii_lowercase();
            if low.starts_with("data:image/")
                || is_local_res_url(&low)
                || low.starts_with("data:font/")
                || low.starts_with("data:application/font")
            {
                out.push_str("url(\"");
                out.push_str(raw);
                out.push_str("\")");
            } else if is_external_url(raw) || low.starts_with("javascript:") || raw.is_empty() {
                out.push_str("url(\"\")");
            } else {
                let (full, _) = resolve_href(css_base_file, raw);
                out.push_str("url(\"");
                out.push_str(&asset_url(session_id, &full));
                out.push_str("\")");
            }
            i = (j + 1).min(bytes.len());
            continue;
        }
        let ch = css[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn find_tag_end(html: &str, lt: usize) -> usize {
    let bytes = html.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = lt + 1;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

#[derive(Debug)]
struct Attr {
    name: String,
    value: String,
}

fn parse_tag(tag: &str) -> (String, bool, bool, Vec<Attr>) {
    if tag.len() < 2 {
        return (String::new(), false, false, Vec::new());
    }
    let inner = tag[1..tag.len().saturating_sub(1)].trim();
    if inner.is_empty() {
        return (String::new(), false, false, Vec::new());
    }
    let closing = inner.starts_with('/');
    let inner2 = if closing {
        inner[1..].trim_start()
    } else {
        inner
    };
    let self_close = inner2.ends_with('/');
    let inner3 = if self_close {
        inner2[..inner2.len() - 1].trim_end()
    } else {
        inner2
    };
    let name_end = inner3
        .find(|c: char| c.is_whitespace())
        .unwrap_or(inner3.len());
    let name = inner3[..name_end].to_ascii_lowercase();
    let mut attrs = Vec::new();
    let mut rest = &inner3[name_end..];
    while !rest.trim_start().is_empty() {
        rest = rest.trim_start();
        let bytes = rest.as_bytes();
        let mut ne = 0;
        while ne < bytes.len()
            && !bytes[ne].is_ascii_whitespace()
            && bytes[ne] != b'='
            && bytes[ne] != b'/'
        {
            ne += 1;
        }
        if ne == 0 {
            let ch = rest.chars().next().unwrap_or(' ');
            rest = &rest[ch.len_utf8()..];
            continue;
        }
        let aname = rest[..ne].to_string();
        rest = &rest[ne..].trim_start();
        let mut val = String::new();
        if rest.starts_with('=') {
            rest = rest[1..].trim_start();
            if rest.starts_with('"') || rest.starts_with('\'') {
                let q = rest.as_bytes()[0];
                rest = &rest[1..];
                if let Some(end) = rest.as_bytes().iter().position(|&b| b == q) {
                    val = rest[..end].to_string();
                    rest = &rest[end + 1..];
                } else {
                    val = rest.to_string();
                    rest = "";
                }
            } else {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                val = rest[..end].to_string();
                rest = &rest[end..];
            }
        }
        attrs.push(Attr {
            name: aname.to_ascii_lowercase(),
            value: decode_html_entities(&val),
        });
    }
    (name, closing, self_close, attrs)
}

pub fn decode_html_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        if let Some(semi) = tail.find(';') {
            if semi <= 12 {
                let ent = &tail[1..semi];
                let decoded: Option<String> = match ent {
                    "amp" => Some("&".into()),
                    "lt" => Some("<".into()),
                    "gt" => Some(">".into()),
                    "quot" => Some("\"".into()),
                    "apos" => Some("'".into()),
                    "nbsp" => Some(" ".into()),
                    _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                        u32::from_str_radix(&ent[2..], 16)
                            .ok()
                            .and_then(char::from_u32)
                            .map(|c| c.to_string())
                    }
                    _ if ent.starts_with('#') => ent[1..]
                        .parse::<u32>()
                        .ok()
                        .and_then(char::from_u32)
                        .map(|c| c.to_string()),
                    _ => None,
                };
                if let Some(d) = decoded {
                    out.push_str(&d);
                    rest = &tail[semi + 1..];
                    continue;
                }
            }
        }
        out.push('&');
        rest = &rest[pos + 1..];
    }
    out.push_str(rest);
    out
}

pub fn html_to_plain(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut skip_until: Option<&str> = None;
    let lower = html.to_ascii_lowercase();
    let bytes = html.as_bytes();
    let lbytes = lower.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(endtag) = skip_until {
            if i + endtag.len() <= lbytes.len() && &lbytes[i..i + endtag.len()] == endtag.as_bytes()
            {
                i += endtag.len();
                skip_until = None;
            } else {
                i += 1;
                continue;
            }
        }
        if bytes[i] == b'<' {
            let end = find_tag_end(html, i);
            let tag = &lower[i..end.min(lower.len())];
            if tag.starts_with("<script") {
                skip_until = Some("</script>");
            } else if tag.starts_with("<style") {
                skip_until = Some("</style>");
            } else if tag.starts_with("<p")
                || tag.starts_with("</p")
                || tag.starts_with("<br")
                || tag.starts_with("<h")
                || tag.starts_with("</h")
                || tag.starts_with("<div")
                || tag.starts_with("<li")
            {
                out.push(' ');
            }
            i = end;
            continue;
        }
        let ch = html[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    let decoded = decode_html_entities(&out);
    let mut clean = String::with_capacity(decoded.len());
    let mut last_space = true;
    for c in decoded.chars() {
        if c.is_whitespace() {
            if !last_space {
                clean.push(' ');
            }
            last_space = true;
        } else {
            clean.push(c);
            last_space = false;
        }
    }
    clean.trim().to_string()
}

fn should_drop_tag(tag: &str) -> bool {
    matches!(
        tag,
        "script"
            | "iframe"
            | "object"
            | "embed"
            | "applet"
            | "meta"
            | "base"
            | "noscript"
            | "link"
            | "form"
            | "input"
            | "button"
            | "select"
            | "textarea"
    )
}

pub struct CleanedSection {
    pub body_html: String,
    pub css_text: String,
    pub plain_text: String,
}

pub fn clean_section_html<F>(
    raw_html: &str,
    section_path: &str,
    session_id: &str,
    mut read_asset_text: F,
) -> CleanedSection
where
    F: FnMut(&str) -> Option<String>,
{
    let mut out = String::with_capacity(raw_html.len() + raw_html.len() / 10);
    let mut css_parts: Vec<String> = Vec::new();
    let mut i = 0usize;
    let bytes = raw_html.as_bytes();
    let lower_full = raw_html.to_ascii_lowercase();

    while i < bytes.len() {
        if bytes[i] != b'<' {
            let ch = raw_html[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if raw_html[i..].starts_with("<!--") {
            if let Some(end) = raw_html[i + 4..].find("-->") {
                i += 4 + end + 3;
            } else {
                break;
            }
            continue;
        }
        if i + 9 <= raw_html.len()
            && bytes
                .get(i..i + 9)
                .map(|s| s.eq_ignore_ascii_case(b"<![cdata["))
                .unwrap_or(false)
        {
            if let Some(end) = raw_html[i + 9..].find("]]>") {
                out.push_str(&raw_html[i + 9..i + 9 + end]);
                i += 9 + end + 3;
            } else {
                break;
            }
            continue;
        }
        if raw_html[i..].starts_with("<!") || raw_html[i..].starts_with("<?") {
            i = find_tag_end(raw_html, i);
            continue;
        }

        let end = find_tag_end(raw_html, i);
        let tag_str = &raw_html[i..end];
        let (tag_name, closing, self_close, attrs) = parse_tag(tag_str);
        i = end;
        if tag_name.is_empty() {
            continue;
        }

        if !closing && tag_name == "style" {
            let close_tag = "</style>";
            if let Some(cpos) = lower_full[i..].find(close_tag) {
                let inner = &raw_html[i..i + cpos];
                css_parts.push(rewrite_css(inner, section_path, session_id));
                i += cpos + close_tag.len();
            } else {
                break;
            }
            continue;
        }
        if closing && tag_name == "style" {
            continue;
        }

        if !closing && tag_name == "link" {
            let rel = attrs
                .iter()
                .find(|a| a.name == "rel")
                .map(|a| a.value.to_ascii_lowercase())
                .unwrap_or_default();
            if rel.contains("stylesheet") {
                if let Some(href) = attrs
                    .iter()
                    .find(|a| a.name == "href")
                    .map(|a| a.value.clone())
                {
                    if !is_external_url(&href) {
                        let (css_path, _) = resolve_href(section_path, &href);
                        if let Some(text) = read_asset_text(&css_path) {
                            css_parts.push(rewrite_css(&text, &css_path, session_id));
                        }
                    }
                }
            }
            continue;
        }

        if should_drop_tag(&tag_name) {
            if matches!(
                tag_name.as_str(),
                "script" | "iframe" | "object" | "embed" | "applet" | "noscript"
            ) && !self_close
            {
                let close_prefix = format!("</{}", tag_name);
                if let Some(cpos) = lower_full[i..].find(&close_prefix) {
                    let close_abs = i + cpos;
                    i = find_tag_end(raw_html, close_abs);
                } else {
                    break;
                }
            }
            continue;
        }
        if closing {
            if matches!(
                tag_name.as_str(),
                "meta" | "link" | "input" | "br" | "img" | "hr" | "wbr" | "col"
            ) {
                continue;
            }
            out.push_str("</");
            out.push_str(&tag_name);
            out.push('>');
            continue;
        }

        out.push('<');
        out.push_str(&tag_name);
        for a in &attrs {
            let an = a.name.as_str();
            if an.starts_with("on") && an.len() > 2 {
                continue;
            }
            if an == "srcdoc" || an == "http-equiv" {
                continue;
            }
            if an == "href" || an == "src" || an == "poster" || an == "xlink:href" || an == "action"
            {
                let val = a.value.trim();
                let low = val.to_ascii_lowercase();
                if low.starts_with("javascript:")
                    || low.starts_with("vbscript:")
                    || low.starts_with("data:text/html")
                {
                    continue;
                }
                if tag_name == "a" && an == "href" {
                    if is_external_url(val) {
                        out.push_str(" href=\"");
                        push_escaped_attr(&mut out, val);
                        out.push_str("\" data-external=\"1\"");
                    } else if val.starts_with('#') {
                        let frag = decode_percent(&val[1..]);
                        out.push_str(" href=\"#rb-link\" data-href=\"");
                        push_escaped_attr(&mut out, &format!("#{}", frag));
                        out.push('"');
                    } else {
                        let (full, fragment) = resolve_href(section_path, val);
                        let target = if fragment.is_empty() {
                            full
                        } else {
                            format!("{}#{}", full, fragment)
                        };
                        out.push_str(" href=\"#rb-link\" data-href=\"");
                        push_escaped_attr(&mut out, &target);
                        out.push('"');
                    }
                    continue;
                }
                if is_external_url(val) {
                    continue;
                }
                if is_safe_inline_url(val) {
                    out.push(' ');
                    out.push_str(an);
                    out.push_str("=\"");
                    push_escaped_attr(&mut out, val);
                    out.push('"');
                    continue;
                }
                let (full, _) = resolve_href(section_path, val);
                out.push(' ');
                out.push_str(an);
                out.push_str("=\"");
                push_escaped_attr(&mut out, &asset_url(session_id, &full));
                out.push('"');
                continue;
            }
            if an == "srcset" {
                let mut parts_out: Vec<String> = Vec::new();
                for cand in a.value.split(',') {
                    let mut toks = cand.split_whitespace();
                    let u = toks.next().unwrap_or("");
                    let desc = toks.collect::<Vec<_>>().join(" ");
                    if u.is_empty() || is_external_url(u) {
                        continue;
                    }
                    if is_safe_inline_url(u) {
                        parts_out.push(format!("{} {}", u, desc));
                    } else {
                        let (full, _) = resolve_href(section_path, u);
                        parts_out.push(format!("{} {}", asset_url(session_id, &full), desc));
                    }
                }
                if !parts_out.is_empty() {
                    out.push_str(" srcset=\"");
                    push_escaped_attr(&mut out, &parts_out.join(", "));
                    out.push('"');
                }
                continue;
            }
            if an == "style" {
                let clean_style = rewrite_css(&a.value, section_path, session_id);
                if !clean_style.to_ascii_lowercase().contains("expression(") {
                    out.push_str(" style=\"");
                    push_escaped_attr(&mut out, &clean_style);
                    out.push('"');
                }
                continue;
            }
            if an.contains(' ')
                || an.contains('"')
                || an.contains('<')
                || an.contains('>')
                || an.is_empty()
            {
                continue;
            }
            out.push(' ');
            out.push_str(an);
            out.push_str("=\"");
            push_escaped_attr(&mut out, &a.value);
            out.push('"');
        }
        if self_close
            && !matches!(
                tag_name.as_str(),
                "p" | "div" | "span" | "section" | "h1" | "h2" | "h3" | "li"
            )
        {
            out.push('/');
        }
        out.push('>');
    }

    let plain_text = html_to_plain(&out);
    CleanedSection {
        body_html: out,
        css_text: css_parts.join("\n"),
        plain_text,
    }
}

fn push_escaped_attr(out: &mut String, val: &str) {
    for c in val.chars() {
        match c {
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '\u{0}' => {}
            c => out.push(c),
        }
    }
}

pub fn extract_body_inner(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if let Some(bpos) = lower.find("<body") {
        if let Some(gt) = raw[bpos..].find('>') {
            let content_start = bpos + gt + 1;
            let content_end = lower
                .rfind("</body>")
                .unwrap_or(raw.len())
                .max(content_start);
            return raw[content_start..content_end.min(raw.len())].to_string();
        }
    }
    if let Some(hpos) = lower.find("</head>") {
        return raw[hpos + 7..].to_string();
    }
    raw.to_string()
}

pub fn base64_decode(input: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits = 0u32;
    for &b in input.as_bytes() {
        if b.is_ascii_whitespace() || b == b'=' {
            continue;
        }
        let v = val(b)?;
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

pub fn generate_svg_cover(title: &str, author: &str, format: &str) -> Vec<u8> {
    let palettes = [
        ("#2D5A52", "#EBD9B4", "#C98B4E"),
        ("#334E78", "#F2E8D5", "#D29B59"),
        ("#5B3A29", "#F5E9D3", "#E0B26E"),
        ("#4B3E68", "#EFE9F5", "#C49A6C"),
        ("#2E4B3C", "#E6EFE4", "#B8C68A"),
        ("#6E3B3B", "#F8ECE3", "#E1AE77"),
        ("#263746", "#E8EEF2", "#C8894B"),
    ];
    let mut sum = 0usize;
    for b in title.bytes().take(64) {
        sum = sum.wrapping_mul(31).wrapping_add(b as usize);
    }
    let (bg, paper, accent) = palettes[sum % palettes.len()];
    let title_clean = polish_title_string(title);
    let title_text = title_clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = if title_text.is_empty() {
        "未命名".chars().collect()
    } else {
        title_text.chars().collect()
    };
    let per_line = 8usize;
    let max_lines = 4usize;
    let trunc = chars.len() > per_line * max_lines;
    let mut lines: Vec<String> = Vec::new();
    for chunk in chars.chunks(per_line).take(max_lines) {
        let mut s: String = chunk.iter().collect();
        lines.push(std::mem::take(&mut s));
    }
    if trunc {
        if let Some(last) = lines.last_mut() {
            let mut lc: Vec<char> = last.chars().take(per_line - 1).collect();
            lc.push('…');
            *last = lc.into_iter().collect();
        }
    }
    let max_w = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1);
    let font_size = if max_w <= 6 {
        36
    } else if max_w <= 7 {
        33
    } else {
        30
    };
    let step = font_size + 13;
    let block_h = (lines.len().saturating_sub(1)) * step;
    let start_y = 266i32 - (block_h / 2) as i32;
    let mut text_svg = String::new();
    for (i, line) in lines.iter().enumerate() {
        text_svg.push_str(&format!(
            "<text x=\"180\" y=\"{}\" text-anchor=\"middle\" font-family=\"'Songti SC','STSong',serif\" font-size=\"{}\" font-weight=\"600\" fill=\"{}\">{}</text>",
            start_y + (i * step) as i32,
            font_size,
            bg,
            xml_escape(line)
        ));
    }
    let author_disp = if author.is_empty() || author.eq_ignore_ascii_case("unknown") {
        String::new()
    } else {
        let ac: Vec<char> = author.chars().collect();
        if ac.len() > 12 {
            let s: String = ac.into_iter().take(11).collect();
            format!("{}…", s)
        } else {
            author.to_string()
        }
    };
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"360\" height=\"480\" viewBox=\"0 0 360 480\">\
<defs><linearGradient id=\"bg\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"1\"><stop offset=\"0\" stop-color=\"{bg}\"/><stop offset=\"1\" stop-color=\"#16211E\"/></linearGradient></defs>\
<rect width=\"360\" height=\"480\" rx=\"12\" fill=\"url(#bg)\"/>\
<rect x=\"24\" y=\"26\" width=\"312\" height=\"428\" rx=\"4\" fill=\"{paper}\"/>\
<rect x=\"34\" y=\"36\" width=\"292\" height=\"408\" rx=\"2\" fill=\"none\" stroke=\"{accent}\" stroke-width=\"1.5\" opacity=\"0.65\"/>\
<rect x=\"290\" y=\"26\" width=\"18\" height=\"86\" fill=\"{accent}\"/><path d=\"M290 112 L299 100 L308 112 Z\" fill=\"#16211E\" opacity=\"0.28\"/>\
<text x=\"180\" y=\"112\" text-anchor=\"middle\" font-family=\"-apple-system,'PingFang SC',sans-serif\" font-size=\"17\" font-weight=\"600\" letter-spacing=\"3\" fill=\"{bg}\" opacity=\"0.72\">{fmt_upper}</text>\
<line x1=\"80\" y1=\"142\" x2=\"280\" y2=\"142\" stroke=\"{accent}\" stroke-width=\"2\"/>\
{title_svg}\n<text x=\"180\" y=\"408\" text-anchor=\"middle\" font-family=\"'PingFang SC',sans-serif\" font-size=\"18\" fill=\"{bg}\" opacity=\"0.85\">{author}</text>\n</svg>",
        bg = bg,
        paper = paper,
        accent = accent,
        fmt_upper = xml_escape(&format.to_uppercase()),
        title_svg = text_svg,
        author = xml_escape(&author_disp)
    );
    svg.into_bytes()
}

pub fn polish_title_string(raw: &str) -> String {
    let t = raw.trim();
    if let Some(l) = t.find('《') {
        if let Some(rel_r) = t[l + '《'.len_utf8()..].find('》') {
            let inner = t[l + '《'.len_utf8()..l + '《'.len_utf8() + rel_r].trim();
            if !inner.is_empty() && inner.chars().count() <= 60 {
                return inner.to_string();
            }
        }
    }
    let mut cut_len = t.len();
    for pat in ["作者：", "作者:"] {
        if let Some(p) = t.find(pat) {
            if p < cut_len {
                cut_len = p;
            }
        }
    }
    let mut base = t[..cut_len]
        .trim()
        .trim_matches(|c| c == '"' || c == '“' || c == '”')
        .to_string();
    for tag in ["（校对", "(校对", "（精校", "(精校", "（全本", "(全本"] {
        if let Some(p) = base.find(tag) {
            base.truncate(p);
            break;
        }
    }
    base.trim().to_string()
}

pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' && c != '\r' => {}
            c => out.push(c),
        }
    }
    out
}

pub fn run_command_timeout(
    program: &str,
    args: &[&str],
    timeout_secs: u64,
) -> Result<(bool, Vec<u8>, String), String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: never flash a black console window for powershell/soffice/ebook-convert.
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("无法启动外部工具 {}：{}", program, e))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut out = Vec::new();
                let mut err = String::new();
                if let Some(mut so) = child.stdout.take() {
                    let _ = so.read_to_end(&mut out);
                }
                if let Some(mut se) = child.stderr.take() {
                    let mut s = String::new();
                    let _ = se.read_to_string(&mut s);
                    err = s;
                }
                return Ok((status.success(), out, err));
            }
            Ok(None) => {
                if start.elapsed() > Duration::from_secs(timeout_secs) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("外部转换超时（{} 秒）", timeout_secs));
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(e) => return Err(format!("等待外部工具失败：{}", e)),
        }
    }
}

/// Strip namespace prefixes like `<enc:EncryptedData>` -> `<EncryptedData>` on tag names for tiny XML manifests.
pub fn strip_tag_ns_prefixes(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let bytes = xml.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            out.push('<');
            i += 1;
            if i < bytes.len() && bytes[i] == b'/' {
                out.push('/');
                i += 1;
            }
            let start = i;
            let mut colon_at: Option<usize> = None;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b':'
                    || bytes[i] == b'-'
                    || bytes[i] == b'_')
            {
                if bytes[i] == b':' {
                    colon_at = Some(i);
                }
                i += 1;
            }
            if let Some(c) = colon_at {
                // Only strip prefix if colon is within tag name and non-empty prefix/local
                if c > start && c + 1 < i {
                    out.push_str(&xml[c + 1..i]);
                    continue;
                }
            }
            out.push_str(&xml[start..i]);
        } else {
            let ch = xml[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}
