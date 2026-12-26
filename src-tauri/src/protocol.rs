use crate::cover::cover_thumb_path;
use crate::util::{decode_percent, generate_svg_cover};
use crate::AppState;
use tauri::http::{Request, Response, StatusCode};
use tauri::{AppHandle, Manager, UriSchemeContext, Wry};

fn base_response(
    status: StatusCode,
    content_type: &str,
    cache: &str,
    bytes: Vec<u8>,
) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header("Content-Type", content_type)
        .header("Access-Control-Allow-Origin", "*")
        .header("Access-Control-Allow-Methods", "GET, OPTIONS")
        .header("Access-Control-Allow-Headers", "*")
        .header("Cross-Origin-Resource-Policy", "cross-origin")
        .header("Cache-Control", cache)
        .body(bytes)
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

fn not_found(msg: &str) -> Response<Vec<u8>> {
    base_response(
        StatusCode::NOT_FOUND,
        "text/plain; charset=utf-8",
        "no-store",
        msg.as_bytes().to_vec(),
    )
}

fn options_response() -> Response<Vec<u8>> {
    base_response(StatusCode::NO_CONTENT, "text/plain", "no-store", Vec::new())
}

pub fn handle_rbres(
    ctx: UriSchemeContext<'_, Wry>,
    request: Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    if request.method() == tauri::http::Method::OPTIONS {
        return options_response();
    }
    let app: &AppHandle<Wry> = ctx.app_handle();
    let state = app.state::<std::sync::Arc<AppState>>();
    let path = request.uri().path().trim_start_matches('/');

    if let Some(rest) = path.strip_prefix("cover/") {
        let id_str = rest
            .split('/')
            .next()
            .unwrap_or("")
            .split('?')
            .next()
            .unwrap_or("");
        if let Ok(id) = id_str.parse::<i64>() {
            if id > 0 {
                let jpg = cover_thumb_path(&state.covers_dir, id);
                if let Ok(bytes) = std::fs::read(&jpg) {
                    if !bytes.is_empty() {
                        return base_response(
                            StatusCode::OK,
                            "image/jpeg",
                            "public, max-age=3600",
                            bytes,
                        );
                    }
                }
                // Fallback: clean vector SVG cover from book metadata in DB
                let row = state.db.get_book(id).ok().flatten();
                let (title, author, fmt) = match row {
                    Some(r) => (r.title, r.author, r.format),
                    None => ("书籍".to_string(), String::new(), "EBOOK".to_string()),
                };
                let svg = generate_svg_cover(&title, &author, &fmt);
                return base_response(
                    StatusCode::OK,
                    "image/svg+xml; charset=utf-8",
                    "public, max-age=120",
                    svg,
                );
            }
        }
        return not_found("invalid cover id");
    }

    if let Some(rest) = path.strip_prefix("res/") {
        let (sid_raw, asset_raw) = match rest.split_once('/') {
            Some((a, b)) => (a, b),
            None => return not_found("missing asset path"),
        };
        let session_id = decode_percent(sid_raw);
        let rel_asset = decode_percent(asset_raw);
        if let Some(book) = state.sessions.get(&session_id) {
            match book.read_asset(&rel_asset) {
                Ok((bytes, mime)) => {
                    let ct = if mime == "image/svg+xml" {
                        "image/svg+xml"
                    } else {
                        mime
                    };
                    return base_response(StatusCode::OK, ct, "private, max-age=86400", bytes);
                }
                Err(_) => return not_found("asset not found"),
            }
        }
        return not_found("session not found");
    }

    not_found("unknown rbres route")
}

pub fn handle_rbpdf(
    ctx: UriSchemeContext<'_, Wry>,
    request: Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    if request.method() == tauri::http::Method::OPTIONS {
        return options_response();
    }
    let app: &AppHandle<Wry> = ctx.app_handle();
    let state = app.state::<std::sync::Arc<AppState>>();
    let path = request.uri().path().trim_start_matches('/');
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() < 2 {
        return not_found("invalid pdf page url");
    }
    let session_id = decode_percent(parts[0]);
    let page_index: usize = match parts[1].parse() {
        Ok(p) => p,
        Err(_) => return not_found("invalid page index"),
    };
    let mut width: u32 = 1200;
    if let Some(q) = request.uri().query() {
        for kv in q.split('&') {
            if let Some(val) = kv.strip_prefix("w=") {
                if let Ok(n) = val.parse::<u32>() {
                    width = n;
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        // Ensure session exists or belongs to this PDF; render_png handles its own cache & worker.
        match state.pdf.render_png(&session_id, page_index, width) {
            Ok(png) => base_response(StatusCode::OK, "image/png", "private, max-age=1800", png),
            Err(e) => base_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "text/plain; charset=utf-8",
                "no-store",
                e.into_bytes(),
            ),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (session_id, page_index, width);
        not_found("PDF only on macOS")
    }
}
