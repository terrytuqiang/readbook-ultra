use crate::cover::{cover_thumb_path, save_cover_thumbnail_to};
use crate::db::{AnnotationInput, AnnotationItem, BookRow, NewBook, ProgressInput};
use crate::formats::{
    convert_with_calibre_to_path, detect_format, ext_of, is_supported_ext, probe_for_library,
    ProbeMeta,
};
use crate::session::{
    OpenBook, OpenBookInfo, OpenBookInner, ProgressInfo, SearchHit, SectionPayload,
};
use crate::AppState;
use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Instant;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportFailure {
    pub path: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub imported: usize,
    pub skipped: usize,
    pub failed: Vec<ImportFailure>,
    pub books: Vec<BookRow>,
    pub first_book_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportProgress {
    current: usize,
    total: usize,
    path: String,
    stage: String,
}

fn canonical_string(path: &Path) -> String {
    let p = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    p.to_string_lossy().into_owned()
}

fn collect_supported_files(inputs: &[String]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for input in inputs {
        let p = PathBuf::from(input);
        if p.is_file() {
            let c = canonical_string(&p);
            if seen.insert(c.clone()) {
                out.push(PathBuf::from(c));
            }
        } else if p.is_dir() {
            let mut stack = vec![(p, 0usize)];
            while let Some((dir, depth)) = stack.pop() {
                if depth > 12 {
                    continue;
                }
                let mut entries: Vec<PathBuf> = match std::fs::read_dir(&dir) {
                    Ok(rd) => rd.filter_map(|e| e.ok().map(|x| x.path())).collect(),
                    Err(_) => continue,
                };
                entries.sort();
                for entry in entries {
                    let name = entry
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    if name.starts_with('.') || name == "$RECYCLE.BIN" || name == "node_modules" {
                        continue;
                    }
                    if entry.is_dir() {
                        stack.push((entry, depth + 1));
                    } else if entry.is_file() {
                        let ext = ext_of(&entry);
                        if is_supported_ext(&ext) {
                            let c = canonical_string(&entry);
                            if seen.insert(c.clone()) {
                                out.push(PathBuf::from(c));
                            }
                        }
                    }
                }
            }
        }
    }
    out.sort();
    out
}

enum Slot {
    Pending,
    Done(Result<(ProbeMeta, i64), String>),
    Skipped(BookRow),
}

fn import_files_sync(app: &AppHandle, st: &AppState, targets: Vec<PathBuf>) -> ImportReport {
    let total = targets.len();
    if total == 0 {
        return ImportReport {
            imported: 0,
            skipped: 0,
            failed: Vec::new(),
            books: Vec::new(),
            first_book_id: None,
        };
    }
    let _ = app.emit(
        "import-progress",
        ImportProgress {
            current: 0,
            total,
            path: String::new(),
            stage: "开始导入".into(),
        },
    );

    // Probe in parallel with bounded workers so only a few books' bytes are in memory at once.
    let queue: StdMutex<VecDeque<usize>> = StdMutex::new((0..total).collect());
    let slots: Vec<StdMutex<Slot>> = (0..total).map(|_| StdMutex::new(Slot::Pending)).collect();

    std::thread::scope(|scope| {
        for _ in 0..4usize.min(total.max(1)) {
            let app_ref = app;
            let st_ref = st;
            let queue_ref = &queue;
            let slots_ref = &slots;
            let targets_ref = &targets;
            scope.spawn(move || loop {
                let idx = {
                    let mut q = queue_ref.lock().unwrap();
                    q.pop_front()
                };
                let idx = match idx {
                    Some(i) => i,
                    None => break,
                };
                let p = &targets_ref[idx];
                let size = std::fs::metadata(p).map(|m| m.len() as i64).unwrap_or(0);
                let canon = canonical_string(p);
                // Reuse DB row if file size unchanged and row already imported.
                if let Ok(Some(existing)) = st_ref.db.get_book_by_path(&canon) {
                    if existing.file_size == size && size > 0 {
                        let name = p
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let _ = app_ref.emit(
                            "import-progress",
                            ImportProgress {
                                current: idx + 1,
                                total,
                                path: name,
                                stage: "跳过已存在".into(),
                            },
                        );
                        *slots_ref[idx].lock().unwrap() = Slot::Skipped(existing);
                        continue;
                    }
                }
                let ext = ext_of(p);
                let probe = probe_for_library(p, &ext, Some(&st_ref.pdf_for_probe()));
                let out = probe.map(|meta| (meta, size)).map_err(|e| e);
                *slots_ref[idx].lock().unwrap() = Slot::Done(out);
            });
        }
    });

    let mut imported = 0usize;
    let mut skipped = 0usize;
    let mut failed: Vec<ImportFailure> = Vec::new();
    let mut books_out: Vec<BookRow> = Vec::new();
    let mut first_book_id: Option<i64> = None;
    let mut seen_ids: HashSet<i64> = HashSet::new();

    for idx in 0..total {
        let p = &targets[idx];
        let canon = canonical_string(p);
        let slot = std::mem::replace(&mut *slots[idx].lock().unwrap(), Slot::Pending);
        let done = match slot {
            Slot::Skipped(existing) => {
                skipped += 1;
                if first_book_id.is_none() {
                    first_book_id = Some(existing.id);
                }
                if seen_ids.insert(existing.id) {
                    books_out.push(existing);
                }
                continue;
            }
            Slot::Done(Ok((meta, size))) => Ok((meta, size)),
            Slot::Done(Err(err)) => Err(err),
            Slot::Pending => Err("导入任务异常中断".to_string()),
        };
        match done {
            Ok((meta, size)) => {
                let nb = NewBook {
                    path: canon.clone(),
                    format: meta.format.clone(),
                    title: crate::util::polish_title_string(&(meta.title.clone())),
                    author: meta.author.clone(),
                    language: meta.language.clone(),
                    file_size: size,
                    has_cover: meta.has_cover,
                    fixed_layout: meta.fixed_layout,
                    page_count: meta.page_count,
                };
                match st.db.upsert_book(&nb) {
                    Ok(row) => {
                        let thumb = cover_thumb_path(&st.covers_dir, row.id);
                        if let Some(cb) = &meta.cover_bytes {
                            let ok = save_cover_thumbnail_to(cb, &thumb);
                            if !ok {
                                let _ = std::fs::remove_file(&thumb);
                            }
                        } else {
                            let _ = std::fs::remove_file(&thumb);
                        }
                        imported += 1;
                        if first_book_id.is_none() {
                            first_book_id = Some(row.id);
                        }
                        let fresh = st.db.get_book(row.id).ok().flatten().unwrap_or(row);
                        if seen_ids.insert(fresh.id) {
                            books_out.push(fresh);
                        }
                    }
                    Err(e) => {
                        failed.push(ImportFailure {
                            path: canon,
                            error: format!("写入书库数据库失败：{}", e),
                        });
                    }
                }
            }
            Err(err) => {
                failed.push(ImportFailure {
                    path: canon,
                    error: err,
                });
            }
        }
        let name = p
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let _ = app.emit(
            "import-progress",
            ImportProgress {
                current: idx + 1,
                total,
                path: name,
                stage: "已处理".into(),
            },
        );
    }

    ImportReport {
        imported,
        skipped,
        failed,
        books: books_out,
        first_book_id,
    }
}

fn import_single_sync(st: &AppState, path: &Path) -> Result<BookRow, String> {
    let size = std::fs::metadata(path)
        .map_err(|e| format!("无法读取文件信息：{}", e))?
        .len() as i64;
    let ext = ext_of(path);
    let meta = probe_for_library(path, &ext, Some(st.pdf_for_probe()))?;
    let canon = canonical_string(path);
    let nb = NewBook {
        path: canon.clone(),
        format: meta.format.clone(),
        title: crate::util::polish_title_string(&(meta.title)),
        author: meta.author,
        language: meta.language,
        file_size: size,
        has_cover: meta.has_cover,
        fixed_layout: meta.fixed_layout,
        page_count: meta.page_count,
    };
    let row = st
        .db
        .upsert_book(&nb)
        .map_err(|e| format!("书库写入失败：{}", e))?;
    let thumb = cover_thumb_path(&st.covers_dir, row.id);
    if let Some(cb) = &meta.cover_bytes {
        if !save_cover_thumbnail_to(cb, &thumb) {
            let _ = std::fs::remove_file(&thumb);
        }
    } else {
        let _ = std::fs::remove_file(&thumb);
    }
    st.db
        .get_book(row.id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "书库记录读取失败".to_string())
}

fn progress_from_row(row: &BookRow) -> ProgressInfo {
    ProgressInfo {
        section_index: row.section_index,
        char_offset: row.last_char_offset,
        page_index: row.page_index,
        percent: row.progress,
        locator_json: row.progress_locator.clone(),
    }
}

fn close_pdf_if_needed(state: &AppState, book: &OpenBook) {
    if matches!(&book.inner, OpenBookInner::Pdf { .. }) {
        state.pdf.close_document(&book.session_id);
    }
}

fn default_settings_value() -> serde_json::Value {
    serde_json::json!({
        "uiTheme": "auto",
        "librarySort": "recent",
        "libraryLayout": "grid",
        "theme": "paper",
        "customBg": "#F7F4EE",
        "customFg": "#2C2824",
        "fontFamily": "serif",
        "customFontFamily": "",
        "fontSize": 19,
        "lineHeight": 1.75,
        "paragraphSpacing": 0.75,
        "letterSpacing": 0.02,
        "pageWidth": 760,
        "marginX": 56,
        "marginY": 28,
        "fontWeight": 400,
        "textAlign": "justify",
        "textIndent": true,
        "useBookStyles": true,
        "flowMode": "page",
        "columns": 1,
        "verticalWriting": false,
        "animStyle": "curl",
        "animDuration": 380,
        "soundEffect": false,
        "warmth": 12,
        "brightness": 100,
        "imageDim": 0,
        "eyeRestMinutes": 0,
        "autoHideToolbar": true,
        "lastHighlightColor": "yellow"
    })
}

// ==================== Commands ====================

#[tauri::command]
pub async fn list_books(state: State<'_, Arc<AppState>>) -> Result<Vec<BookRow>, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || st.db.list_books().map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn pick_files(app: AppHandle) -> Result<Vec<String>, String> {
    let (tx, rx) = std::sync::mpsc::channel::<Vec<String>>();
    let exts = [
        "epub", "pdf", "mobi", "prc", "azw", "azw3", "kfx", "txt", "text", "docx", "doc", "odt",
        "rtf", "fb2", "md", "markdown", "html", "htm",
    ];
    app.dialog()
        .file()
        .add_filter("电子书与文档", &exts)
        .pick_files(move |files| {
            let paths: Vec<String> = files
                .unwrap_or_default()
                .into_iter()
                .filter_map(|fp| fp.into_path().ok())
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            let _ = tx.send(paths);
        });
    tauri::async_runtime::spawn_blocking(move || rx.recv().unwrap_or_default())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = std::sync::mpsc::channel::<Option<String>>();
    app.dialog().file().pick_folder(move |folder| {
        let p = folder
            .and_then(|fp| fp.into_path().ok())
            .map(|p| p.to_string_lossy().into_owned());
        let _ = tx.send(p);
    });
    tauri::async_runtime::spawn_blocking(move || rx.recv().unwrap_or(None))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn pick_save_path(
    app: AppHandle,
    default_name: String,
) -> Result<Option<String>, String> {
    let (tx, rx) = std::sync::mpsc::channel::<Option<String>>();
    app.dialog()
        .file()
        .set_file_name(&default_name)
        .save_file(move |file| {
            let p = file
                .and_then(|fp| fp.into_path().ok())
                .map(|p| p.to_string_lossy().into_owned());
            let _ = tx.send(p);
        });
    tauri::async_runtime::spawn_blocking(move || rx.recv().unwrap_or(None))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn import_paths(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    paths: Vec<String>,
) -> Result<ImportReport, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let targets = collect_supported_files(&paths);
        Ok(import_files_sync(&app, &st, targets))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn open_book(
    state: State<'_, Arc<AppState>>,
    book_id: Option<i64>,
    path: Option<String>,
    password: Option<String>,
    add_to_library: Option<bool>,
) -> Result<OpenBookInfo, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let t0 = Instant::now();
        let use_add = add_to_library.unwrap_or(true);

        let (row, source_path) = if let Some(p) = path.as_ref().filter(|s| !s.trim().is_empty()) {
            let pb = PathBuf::from(p);
            if !pb.is_file() {
                return Err(format!("找不到文件：{}", p));
            }
            if let Some(bid) = book_id {
                if !use_add {
                    let r = match st.db.get_book(bid).map_err(|e| e.to_string())? {
                        Some(r) => r,
                        None => import_single_sync(&st, &pb)?,
                    };
                    (r, pb)
                } else {
                    let r = import_single_sync(&st, &pb)?;
                    let sp = PathBuf::from(&r.path);
                    (r, sp)
                }
            } else {
                let r = import_single_sync(&st, &pb)?;
                let sp = PathBuf::from(&r.path);
                (r, sp)
            }
        } else if let Some(bid) = book_id {
            let r = st
                .db
                .get_book(bid)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "书库中找不到这本书".to_string())?;
            {
                let sp = PathBuf::from(&r.path);
                (r, sp)
            }
        } else {
            return Err("缺少 bookId 或文件路径".into());
        };

        // Destructure cleanly (above tuple built row and source_path)
        let row = row;
        let source_path = source_path;
        let source_str = source_path.to_string_lossy().into_owned();
        let progress = progress_from_row(&row);

        // Reuse an already open session for same book and same source file.
        if password.is_none() {
            if let Some(existing) = st.sessions.find_existing(row.id, &source_str) {
                let mut info = existing.build_info(progress);
                info.timings.open_ms = t0.elapsed().as_secs_f64() * 1000.0;
                info.timings.from_cache = true;
                // Touch last_read_at in DB (async fire-and-forget blocking here is fine ~1ms)
                let _ = st.db.save_progress(
                    row.id,
                    &ProgressInput {
                        section_index: row.section_index,
                        char_offset: row.last_char_offset,
                        page_index: row.page_index,
                        percent: row.progress,
                        progress_label: row.progress_label.clone(),
                        locator_json: row.progress_locator.clone(),
                        page_count: if row.page_count > 0 {
                            Some(row.page_count)
                        } else {
                            None
                        },
                    },
                );
                return Ok(info);
            }
        }

        // Detect real format from magic for opening (important when path is a Calibre-converted epub).
        let head = read_head(&source_path, 262144);
        let detected = detect_format(&source_path, &head);
        let fmt = if path.as_ref().map(|p| !p.is_empty()).unwrap_or(false) {
            detected
        } else if !row.format.is_empty() && row.format != "pdf" {
            row.format.clone()
        } else {
            detected
        };
        let fmt = if fmt == "pdf" {
            "pdf".to_string()
        } else if fmt.is_empty() {
            ext_of(&source_path)
        } else {
            fmt
        };

        let session_id = uuid::Uuid::new_v4().to_string();
        if fmt == "pdf" {
            let (book, _meta) = OpenBook::open_pdf(
                session_id.clone(),
                row.id,
                row.path.clone(),
                &source_path,
                row.cover_url.clone(),
                progress.clone(),
                row.title.clone(),
                row.author.clone(),
                &st.pdf,
                password.as_deref(),
            )?;
            let mut book = book;
            book.open_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let thumb = cover_thumb_path(&st.covers_dir, row.id);
            if !thumb.is_file() {
                if let Ok(png) = st.pdf.render_cover_png(&source_path, 480) {
                    let _ = save_cover_thumbnail_to(&png, &thumb);
                }
            }
            let arc = Arc::new(book);
            let evicted = st.sessions.insert(arc.clone());
            for old in evicted {
                close_pdf_if_needed(&st, &old);
            }
            let _ = st.db.save_progress(
                row.id,
                &ProgressInput {
                    section_index: row.section_index,
                    char_offset: row.last_char_offset,
                    page_index: row.page_index,
                    percent: row.progress,
                    progress_label: row.progress_label.clone(),
                    locator_json: row.progress_locator.clone(),
                    page_count: if row.page_count > 0 {
                        Some(row.page_count)
                    } else {
                        None
                    },
                },
            );
            return Ok(arc.build_info(progress));
        }

        let opened_fmt = if path.as_ref().map(|s| !s.is_empty()).unwrap_or(false) && fmt == "epub" {
            "epub".to_string()
        } else {
            fmt.clone()
        };
        let (mut book, _) = OpenBook::open_reflow(
            session_id.clone(),
            row.id,
            row.path.clone(),
            &source_path,
            &opened_fmt,
            row.cover_url.clone(),
            progress.clone(),
            &st.cache_dir,
        )?;
        if !row.title.trim().is_empty() {
            book.title = row.title.clone();
        }
        if !row.author.trim().is_empty() {
            book.author = row.author.clone();
        }
        book.cover_url = row.cover_url.clone();
        book.open_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let arc = Arc::new(book);
        let evicted = st.sessions.insert(arc.clone());
        for old in evicted {
            close_pdf_if_needed(&st, &old);
        }
        let _ = st.db.save_progress(
            row.id,
            &ProgressInput {
                section_index: row.section_index,
                char_offset: row.last_char_offset,
                page_index: row.page_index,
                percent: row.progress,
                progress_label: row.progress_label.clone(),
                locator_json: row.progress_locator.clone(),
                page_count: if row.page_count > 0 {
                    Some(row.page_count)
                } else {
                    None
                },
            },
        );
        Ok(arc.build_info(progress))
    })
    .await
    .map_err(|e| format!("打开任务异常：{}", e))?
}

fn read_head(path: &Path, n: usize) -> Vec<u8> {
    use std::io::Read;
    if let Ok(mut f) = std::fs::File::open(path) {
        let mut buf = vec![0u8; n];
        if let Ok(read) = f.read(&mut buf) {
            buf.truncate(read);
            return buf;
        }
    }
    Vec::new()
}

#[tauri::command]
pub async fn close_book(state: State<'_, Arc<AppState>>, session_id: String) -> Result<(), String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(book) = st.sessions.remove(&session_id) {
            close_pdf_if_needed(&st, &book);
        }
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_section(
    state: State<'_, Arc<AppState>>,
    session_id: String,
    section_index: usize,
) -> Result<SectionPayload, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let book = st
            .sessions
            .get(&session_id)
            .ok_or_else(|| "阅读会话已失效，请重新打开这本书".to_string())?;
        book.get_section(section_index)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn search_in_book(
    state: State<'_, Arc<AppState>>,
    session_id: String,
    query: String,
    max_results: Option<usize>,
    case_sensitive: Option<bool>,
) -> Result<Vec<SearchHit>, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let book = st
            .sessions
            .get(&session_id)
            .ok_or_else(|| "阅读会话已失效".to_string())?;
        book.search(
            &query,
            max_results.unwrap_or(200),
            case_sensitive.unwrap_or(false),
            &st.pdf,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn prefetch_pdf(
    state: State<'_, Arc<AppState>>,
    session_id: String,
    pages: Vec<usize>,
    width: Option<u32>,
) -> Result<(), String> {
    state
        .pdf
        .prefetch(&session_id, &pages, width.unwrap_or(1200));
    Ok(())
}

#[tauri::command]
pub async fn get_pdf_page_info(
    state: State<'_, Arc<AppState>>,
    session_id: String,
    page_index: usize,
) -> Result<crate::pdf_engine::PdfPageInfo, String> {
    state.pdf.page_info(&session_id, page_index)
}

#[tauri::command]
pub async fn save_progress(
    state: State<'_, Arc<AppState>>,
    book_id: i64,
    progress: ProgressInput,
) -> Result<(), String> {
    state
        .db
        .save_progress(book_id, &progress)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_annotations(
    state: State<'_, Arc<AppState>>,
    book_id: Option<i64>,
    kind: Option<String>,
) -> Result<Vec<AnnotationItem>, String> {
    state
        .db
        .list_annotations(book_id, kind.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn upsert_annotation(
    state: State<'_, Arc<AppState>>,
    item: AnnotationInput,
) -> Result<AnnotationItem, String> {
    state.db.upsert_annotation(&item).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_annotation(state: State<'_, Arc<AppState>>, id: i64) -> Result<(), String> {
    state.db.delete_annotation(id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_book_meta(
    state: State<'_, Arc<AppState>>,
    id: i64,
    title: Option<String>,
    author: Option<String>,
    favorite: Option<bool>,
    tag: Option<String>,
) -> Result<BookRow, String> {
    state
        .db
        .update_book_meta(
            id,
            title.as_deref(),
            author.as_deref(),
            favorite,
            tag.as_deref(),
        )
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "未找到该书".to_string())
}

#[tauri::command]
pub async fn remove_books(state: State<'_, Arc<AppState>>, ids: Vec<i64>) -> Result<(), String> {
    for id in &ids {
        let thumb = cover_thumb_path(&state.covers_dir, *id);
        let _ = std::fs::remove_file(thumb);
    }
    state.db.remove_books(&ids).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn reveal_in_finder(path: String) -> Result<(), String> {
    if !Path::new(&path).exists() {
        return Err("原文件已移动或不存在".into());
    }
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("open")
            .args(["-R", &path])
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err("在 Finder 中显示失败".into())
        }
    }
    #[cfg(windows)]
    {
        // explorer.exe frequently exits with code 1 even on success; only check spawn success.
        std::process::Command::new("explorer.exe")
            .arg(format!("/select,\"{}\"", path))
            .spawn()
            .map_err(|_| "在资源管理器中显示失败".to_string())?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        Err("当前平台不支持".into())
    }
}

#[tauri::command]
pub async fn open_with_external(path: String) -> Result<(), String> {
    if !Path::new(&path).exists() {
        return Err("原文件不存在".into());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&path)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let wide: Vec<u16> = std::ffi::OsStr::new(&path)
            .encode_wide()
            .chain(std::iter::once(0u16))
            .collect();
        let hinst = unsafe {
            ShellExecuteW(
                None,
                PCWSTR::null(),
                PCWSTR(wide.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        // ShellExecute returns HINSTANCE > 32 on success.
        let code = hinst.0 as usize;
        if code > 32 {
            Ok(())
        } else {
            Err(format!(
                "使用系统默认应用打开文件失败（ShellExecute 返回码 {}）",
                code
            ))
        }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        Err("当前平台不支持".into())
    }
}

#[tauri::command]
pub async fn open_in_kindle(path: String) -> Result<(), String> {
    if !Path::new(&path).exists() {
        return Err("原文件不存在".into());
    }
    #[cfg(target_os = "macos")]
    {
        let candidates = [
            ("/Applications/Amazon Kindle.app", "com.amazon.Kindle"),
            ("/Applications/Kindle.app", "com.amazon.Kindle"),
            ("", "com.amazon.Kindle"),
        ];
        for (app_path, bundle_id) in candidates {
            let mut cmd = std::process::Command::new("open");
            if !app_path.is_empty() && Path::new(app_path).exists() {
                cmd.args(["-b", bundle_id]).arg(&path);
                if cmd.status().map(|s| s.success()).unwrap_or(false) {
                    return Ok(());
                }
            } else if app_path.is_empty() {
                cmd.args(["-b", bundle_id]).arg(&path);
                if cmd.status().map(|s| s.success()).unwrap_or(false) {
                    return Ok(());
                }
            }
        }
        Err("本机未安装 Kindle 应用或无法用 Kindle 打开该文件".into())
    }
    #[cfg(windows)]
    {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(la) = std::env::var("LOCALAPPDATA") {
            candidates.push(PathBuf::from(la).join("Amazon\\Kindle\\application\\Kindle.exe"));
        }
        let pf86 = std::env::var("ProgramFiles(x86)")
            .unwrap_or_else(|_| "C:\\Program Files (x86)".to_string());
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".to_string());
        candidates.push(PathBuf::from(&pf86).join("Amazon\\Kindle\\Kindle.exe"));
        candidates.push(PathBuf::from(&pf).join("Amazon\\Kindle\\Kindle.exe"));
        candidates.push(PathBuf::from(&pf).join("Kindle\\Kindle.exe"));

        for exe in candidates {
            if exe.is_file() {
                if std::process::Command::new(&exe).arg(&path).spawn().is_ok() {
                    return Ok(());
                }
            }
        }
        if let Some(reg_exe) = kindle_exe_from_app_paths() {
            if reg_exe.is_file() {
                if std::process::Command::new(&reg_exe).arg(&path).spawn().is_ok() {
                    return Ok(());
                }
            }
        }
        Err("本机未安装 Kindle 应用或无法用 Kindle 打开该文件".into())
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        Err("当前平台不支持".into())
    }
}

#[cfg(windows)]
fn kindle_exe_from_app_paths() -> Option<PathBuf> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
        KEY_READ,
    };

    let encode_wide_os = |s: &str| -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0u16))
            .collect()
    };
    let sub_wide: Vec<u16> = encode_wide_os(
        "Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\Kindle.exe",
    );

    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut hkey = HKEY(std::ptr::null_mut());
        let rc = unsafe { RegOpenKeyExW(root, PCWSTR(sub_wide.as_ptr()), Some(0), KEY_READ, &mut hkey) };
        if rc.0 != 0 || hkey.0.is_null() {
            continue;
        }
        let mut cb: u32 = 0;
        let rc_sz = unsafe {
            RegQueryValueExW(hkey, PCWSTR::null(), None, None, None, Some(&mut cb))
        };
        if rc_sz.0 != 0 || cb < 4 || cb > 65536 {
            let _ = unsafe { RegCloseKey(hkey) };
            continue;
        }
        let mut buf = vec![0u8; cb as usize];
        let mut ty = windows::Win32::System::Registry::REG_SZ;
        let rc_rd = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR::null(),
                None,
                Some(&mut ty),
                Some(buf.as_mut_ptr()),
                Some(&mut cb),
            )
        };
        let _ = unsafe { RegCloseKey(hkey) };
        if rc_rd.0 != 0 {
            continue;
        }
        let n = (cb as usize).min(buf.len()) & !1usize;
        let units: Vec<u16> = buf[..n]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let raw = String::from_utf16_lossy(&units);
        let cleaned = raw
            .trim_matches('\0')
            .trim()
            .trim_matches('"')
            .trim()
            .to_string();
        if !cleaned.is_empty() {
            return Some(PathBuf::from(cleaned));
        }
    }
    None
}

#[tauri::command]
pub async fn convert_with_calibre(
    state: State<'_, Arc<AppState>>,
    path: String,
    password: Option<String>,
) -> Result<String, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        convert_with_calibre_to_path(Path::new(&path), &st.cache_dir, password.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn get_settings(state: State<'_, Arc<AppState>>) -> Result<serde_json::Value, String> {
    let raw = state.db.get_settings().map_err(|e| e.to_string())?;
    let mut base = default_settings_value();
    if let Ok(saved) = serde_json::from_str::<serde_json::Value>(&raw) {
        if let (Some(b), Some(s)) = (base.as_object_mut(), saved.as_object()) {
            for (k, v) in s {
                b.insert(k.clone(), v.clone());
            }
        }
    }
    Ok(base)
}

#[tauri::command]
pub async fn save_settings(
    state: State<'_, Arc<AppState>>,
    settings: serde_json::Value,
) -> Result<(), String> {
    let s = serde_json::to_string(&settings).map_err(|e| e.to_string())?;
    state.db.save_settings(&s).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_page_counts(
    state: State<'_, Arc<AppState>>,
    book_id: i64,
    layout_key: String,
) -> Result<Vec<(i64, i64)>, String> {
    state
        .db
        .get_page_counts(book_id, &layout_key)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_page_counts(
    state: State<'_, Arc<AppState>>,
    book_id: i64,
    layout_key: String,
    counts: Vec<(i64, i64)>,
) -> Result<(), String> {
    state
        .db
        .save_page_counts(book_id, &layout_key, &counts)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn toggle_fullscreen(app: AppHandle) -> Result<bool, String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "找不到主窗口".to_string())?;
    let cur = window.is_fullscreen().unwrap_or(false);
    window.set_fullscreen(!cur).map_err(|e| e.to_string())?;
    Ok(!cur)
}

#[tauri::command]
pub async fn is_fullscreen(app: AppHandle) -> Result<bool, String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "找不到主窗口".to_string())?;
    window.is_fullscreen().map_err(|e| e.to_string())
}

/// Cross-platform window controls for the in-app titlebar buttons (Windows & macOS).
#[tauri::command]
pub async fn window_action(app: AppHandle, action: String) -> Result<serde_json::Value, String> {
    let win = app
        .get_webview_window("main")
        .ok_or_else(|| "找不到主窗口".to_string())?;
    match action.as_str() {
        "query" => {}
        "show" => {
            win.show().map_err(|e| e.to_string())?;
            let _ = win.unminimize();
        }
        "minimize" => win.minimize().map_err(|e| e.to_string())?,
        "unminimize" => win.unminimize().map_err(|e| e.to_string())?,
        "maximize" => win.maximize().map_err(|e| e.to_string())?,
        "unmaximize" => win.unmaximize().map_err(|e| e.to_string())?,
        "toggle_maximize" => {
            if win.is_maximized().unwrap_or(false) {
                win.unmaximize().map_err(|e| e.to_string())?;
            } else {
                win.maximize().map_err(|e| e.to_string())?;
            }
        }
        "close" => {
            win.close().map_err(|e| e.to_string())?;
            return Ok(serde_json::json!({ "closed": true }));
        }
        other => return Err(format!("未知窗口操作：{}", other)),
    }
    Ok(serde_json::json!({
        "maximized": win.is_maximized().unwrap_or(false),
        "minimized": win.is_minimized().unwrap_or(false),
        "fullscreen": win.is_fullscreen().unwrap_or(false),
        "visible": win.is_visible().unwrap_or(true),
    }))
}

#[tauri::command]
pub async fn save_text_file(path: String, content: String) -> Result<(), String> {
    if let Some(parent) = Path::new(&path).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    std::fs::write(&path, content.as_bytes()).map_err(|e| format!("保存文件失败：{}", e))
}

#[tauri::command]
pub async fn app_start_info(state: State<'_, Arc<AppState>>) -> Result<serde_json::Value, String> {
    let open_paths: Vec<String> = {
        let mut p = state.pending_open_paths.lock();
        std::mem::take(&mut *p)
    };
    Ok(serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "openPaths": open_paths,
        "platform": std::env::consts::OS,
    }))
}

const FALLBACK_THIRD_PARTY_NOTE: &str = "THIRD_PARTY_LICENSES.txt (full third-party license texts) is distributed alongside the executable in its install directory and in source releases. It could not be read from disk in this environment, so this fallback shows the project MIT license text below. Full online copy: https://github.com/terrytuqiang/readbook-ultra/blob/main/THIRD_PARTY_LICENSES.txt";

/// Reads UTF-8 text from the first readable candidate path, else returns `fallback`.
/// File-based at runtime so the 1 MB+ notices text is not embedded into the exe.
pub fn read_text_from_candidates(candidates: &[std::path::PathBuf], fallback: &str) -> String {
    for p in candidates {
        if let Ok(text) = std::fs::read_to_string(p) {
            if !text.trim().is_empty() {
                return text;
            }
        }
    }
    fallback.to_string()
}

#[tauri::command]
pub fn get_license_notices(app: AppHandle) -> serde_json::Value {
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(rd) = app.path().resource_dir() {
        candidates.push(rd.join("THIRD_PARTY_LICENSES.txt"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("THIRD_PARTY_LICENSES.txt"));
            candidates.push(dir.join("resources").join("THIRD_PARTY_LICENSES.txt"));
        }
    }
    candidates.push(std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../THIRD_PARTY_LICENSES.txt")));
    let fallback = format!("{}\n\n{}", FALLBACK_THIRD_PARTY_NOTE, include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../LICENSE-MIT")));
    let third_party = read_text_from_candidates(&candidates, &fallback);
    serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "license": "MIT OR Apache-2.0",
        "copyright": "Copyright (c) 2026 terrytuqiang",
        "mitLicense": include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../LICENSE-MIT")),
        "apacheLicense": include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../LICENSE-APACHE")),
        "thirdParty": third_party,
    })
}

#[tauri::command]
pub fn frontend_log(state: State<'_, Arc<AppState>>, level: String, message: String) {
    use std::io::Write;
    let trimmed: String = message.chars().take(2000).collect();
    eprintln!("[UI][{}] {}", level, trimmed);
    let log_path = state.cache_dir.join("frontend.log");
    if let Ok(meta) = std::fs::metadata(&log_path) {
        if meta.len() > 5 * 1024 * 1024 {
            let _ = std::fs::remove_file(&log_path);
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
    {
        let _ = writeln!(f, "[{}] {}", level, trimmed);
    }
}

#[cfg(target_os = "macos")]
fn find_wkwebview(
    v: *mut objc2::runtime::AnyObject,
    depth: usize,
) -> Option<*mut objc2::runtime::AnyObject> {
    if v.is_null() || depth > 8 {
        return None;
    }
    unsafe {
        let sel =
            objc2::runtime::Sel::register(c"takeSnapshotWithConfiguration:completionHandler:");
        let responds: bool = objc2::msg_send![v, respondsToSelector: sel];
        if responds {
            return Some(v);
        }
        let subs: *mut objc2::runtime::AnyObject = objc2::msg_send![v, subviews];
        if subs.is_null() {
            return None;
        }
        let count: usize = objc2::msg_send![subs, count];
        for idx in 0..count {
            let child: *mut objc2::runtime::AnyObject = objc2::msg_send![subs, objectAtIndex: idx];
            if let Some(found) = find_wkwebview(child, depth + 1) {
                return Some(found);
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn capture_main_window_png_to(app: &AppHandle, out_path: &Path) -> Result<String, String> {
    // Called on main thread: trigger WKWebView async snapshot; completion block writes PNG.
    use block2::RcBlock;
    use objc2::rc::autoreleasepool;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSWindow};
    use objc2_foundation::{NSDictionary, NSError};
    use std::ptr::NonNull;

    let win = app
        .get_webview_window("main")
        .ok_or_else(|| "找不到主窗口".to_string())?;
    let raw = win.ns_window().map_err(|e| e.to_string())?;
    if raw.is_null() {
        return Err("ns_window 为空".into());
    }
    let nswin: &NSWindow = unsafe { &*(raw as *const NSWindow) };
    let content: *mut AnyObject = unsafe { objc2::msg_send![nswin, contentView] };
    let wk = find_wkwebview(content, 0).ok_or_else(|| "未找到 WKWebView 视图".to_string())?;

    let out_owned = out_path.to_path_buf();
    // Simpler: use raw C-compatible closure box via RcBlock into_raw; keep leaked block in thread-local for later reclaim.
    let block = RcBlock::new(
        move |snap: Option<NonNull<NSImage>>, _err: Option<NonNull<NSError>>| {
            autoreleasepool(|_| unsafe {
                let mut result = Err("WKWebView 快照为空".to_string());
                if let Some(nn) = snap {
                    let img_ref: &NSImage = nn.as_ref();
                    if let Some(tiff) = img_ref.TIFFRepresentation() {
                        if let Some(rep) = NSBitmapImageRep::imageRepWithData(&tiff) {
                            if let Some(png) = rep.representationUsingType_properties(
                                NSBitmapImageFileType::PNG,
                                &NSDictionary::new(),
                            ) {
                                let png_ref: &objc2_foundation::NSData = &*png;
                                let len: usize = objc2::msg_send![png_ref, length];
                                let rawp: *const std::ffi::c_void =
                                    objc2::msg_send![png_ref, bytes];
                                if len > 0 && !rawp.is_null() {
                                    let bytes = std::slice::from_raw_parts(rawp as *const u8, len);
                                    match std::fs::write(&out_owned, bytes) {
                                        Ok(_) => {
                                            result = Ok(out_owned.to_string_lossy().into_owned())
                                        }
                                        Err(e) => result = Err(format!("写快照文件失败: {}", e)),
                                    }
                                }
                            }
                        }
                    }
                }
                // Store result in a global/thread slot so async command can poll it via file existence; write result also to a .done marker
                let done_path = out_owned.with_extension("png.done");
                let body = match &result {
                    Ok(p) => format!("OK:{}", p),
                    Err(e) => format!("ERR:{}", e),
                };
                let _ = std::fs::write(&done_path, body);
            });
        },
    );
    type SnapBlock = block2::Block<dyn Fn(Option<NonNull<NSImage>>, Option<NonNull<NSError>>)>;
    thread_local! { static LAST_SNAP_BLOCK: std::cell::Cell<*mut SnapBlock> = const { std::cell::Cell::new(std::ptr::null_mut()) }; }
    let raw_block_ptr: *mut SnapBlock = RcBlock::into_raw(block);
    LAST_SNAP_BLOCK.with(|cell| {
        let prev = cell.replace(raw_block_ptr);
        if !prev.is_null() {
            // WebKit already copied the block during the previous async call.
            unsafe {
                let _ = RcBlock::from_raw(prev);
            }
        }
    });
    let raw_block = raw_block_ptr as *mut AnyObject;
    let cfg: *const AnyObject = std::ptr::null();
    unsafe {
        let _: () =
            objc2::msg_send![wk, takeSnapshotWithConfiguration: cfg, completionHandler: raw_block];
    }
    // Poll for .done marker on main thread? Must NOT block main thread run loop (blocks WebKit callback!).
    // So this function only kicks off snapshot; outer e2e_snapshot awaits completion on worker thread.
    Ok(out_path.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn e2e_snapshot(app: AppHandle, name: String) -> Result<String, String> {
    if std::env::var("RB_E2E").is_err() {
        return Err("E2E snapshot disabled".into());
    }
    #[cfg(target_os = "macos")]
    {
        let safe: String = name
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
            .take(60)
            .collect();
        let dir = std::env::var("RB_E2E_DIR").unwrap_or_else(|_| "/tmp/rb-ultra-e2e".into());
        let out = PathBuf::from(&dir)
            .join("shots")
            .join(format!("{}.png", safe));
        let done_marker = out.with_extension("png.done");
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let _ = std::fs::remove_file(&done_marker);
        let _ = std::fs::remove_file(&out);
        let app2 = app.clone();
        let out2 = out.clone();
        app.run_on_main_thread(move || {
            let _ = capture_main_window_png_to(&app2, &out2);
        })
        .map_err(|e| e.to_string())?;
        // Wait on worker thread so main thread run loop stays free to run WKWebView completion block
        let dm = done_marker.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let start = std::time::Instant::now();
            loop {
                if let Ok(txt) = std::fs::read_to_string(&dm) {
                    let _ = std::fs::remove_file(&dm);
                    if let Some(p) = txt.strip_prefix("OK:") {
                        return Ok(p.to_string());
                    }
                    return Err(txt.trim_start_matches("ERR:").to_string());
                }
                if start.elapsed().as_secs() > 15 {
                    return Err("WKWebView 快照超时".to_string());
                }
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
        })
        .await
        .map_err(|e| e.to_string())?
    }
    #[cfg(windows)]
    {
        use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
        use windows::Win32::System::Com::{STREAM_SEEK_END, STREAM_SEEK_SET};

        let safe: String = name
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
            .take(60)
            .collect();
        let safe = if safe.is_empty() { "shot".to_string() } else { safe };
        let dir = std::env::var_os("RB_E2E_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("rb-ultra-e2e"));
        let out = dir.join("shots").join(format!("{}.png", safe));
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let _ = std::fs::remove_file(&out);

        let win = app
            .get_webview_window("main")
            .ok_or_else(|| "找不到主窗口".to_string())?;
        let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
        let out_cb = out.clone();
        win.with_webview(move |pw| {
            let tx_err = tx.clone();
            let kickoff: Result<(), String> = (|| {
                let controller = pw.controller();
                let webview = unsafe { controller.CoreWebView2() }
                    .map_err(|e| format!("获取 ICoreWebView2 失败：{}", e))?;
                let stream = unsafe { windows::Win32::UI::Shell::SHCreateMemStream(None) }
                    .ok_or_else(|| "创建内存 IStream 失败".to_string())?;
                let stream_read = stream.clone();
                let handler = webview2_com::CapturePreviewCompletedHandler::create(Box::new(
                    move |res: windows::core::Result<()>| {
                        let r: Result<(), String> = (|| {
                            res.map_err(|e| format!("CapturePreview 异步回调失败：{}", e))?;
                            let mut end_pos: u64 = 0;
                            unsafe { stream_read.Seek(0, STREAM_SEEK_END, Some(&mut end_pos)) }
                                .map_err(|e| format!("定位截图流末尾失败：{}", e))?;
                            unsafe { stream_read.Seek(0, STREAM_SEEK_SET, None) }
                                .map_err(|e| format!("定位截图流起点失败：{}", e))?;
                            let cap = end_pos.min(64 * 1024 * 1024) as usize;
                            let mut bytes: Vec<u8> = Vec::with_capacity(cap);
                            let mut buf = [0u8; 65536];
                            loop {
                                let mut got: u32 = 0;
                                let hr = unsafe {
                                    stream_read.Read(
                                        buf.as_mut_ptr() as *mut core::ffi::c_void,
                                        buf.len() as u32,
                                        Some(&mut got),
                                    )
                                };
                                if hr.is_err() {
                                    return Err(format!("读取截图流失败：HRESULT {:#x}", hr.0 as u32));
                                }
                                if got == 0 || got as usize > buf.len() {
                                    break;
                                }
                                bytes.extend_from_slice(&buf[..got as usize]);
                                if bytes.len() > 128 * 1024 * 1024 {
                                    return Err("截图数据大小异常".into());
                                }
                            }
                            if bytes.len() < 8 || !bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
                                return Err(format!("WebView2 截图非有效 PNG（{} 字节）", bytes.len()));
                            }
                            std::fs::write(&out_cb, &bytes)
                                .map_err(|e| format!("写入截图文件失败：{}", e))?;
                            Ok(())
                        })();
                        let _ = tx.send(r);
                        Ok(())
                    },
                ));
                unsafe {
                    webview.CapturePreview(
                        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                        &stream,
                        &handler,
                    )
                }
                .map_err(|e| format!("启动 CapturePreview 失败：{}", e))?;
                Ok(())
            })();
            if let Err(e) = kickoff {
                let _ = tx_err.send(Err(e));
            }
        })
        .map_err(|e| format!("调度 WebView2 截图失败：{}", e))?;

        let recv = tauri::async_runtime::spawn_blocking(move || {
            rx.recv_timeout(std::time::Duration::from_secs(25))
        })
        .await
        .map_err(|e| format!("截图等待任务异常：{}", e))?;
        match recv {
            Ok(Ok(())) => {
                let meta = std::fs::metadata(&out)
                    .map_err(|e| format!("截图文件未生成：{}", e))?;
                if meta.len() == 0 {
                    return Err("截图文件为空".into());
                }
                Ok(out.to_string_lossy().into_owned())
            }
            Ok(Err(e)) => Err(e),
            Err(e) => Err(format!("等待 WebView2 截图超时或通道关闭：{}", e)),
        }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        Err("当前平台不支持 E2E 截图".into())
    }
}


#[cfg(target_os = "macos")]
fn collect_system_font_families() -> Vec<String> {
    use objc2::runtime::AnyObject;
    use std::ffi::CStr;

    #[link(name = "CoreText", kind = "framework")]
    unsafe extern "C" {
        fn CTFontManagerCopyAvailableFontFamilyNames() -> *const std::ffi::c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const std::ffi::c_void);
    }

    let mut out: Vec<String> = Vec::new();
    unsafe {
        let arr = CTFontManagerCopyAvailableFontFamilyNames();
        if !arr.is_null() {
            let obj = arr as *mut AnyObject;
            let count: usize = objc2::msg_send![obj, count];
            for i in 0..count {
                let s_obj: *mut AnyObject = objc2::msg_send![obj, objectAtIndex: i];
                if s_obj.is_null() {
                    continue;
                }
                let utf8: *const std::os::raw::c_char = objc2::msg_send![s_obj, UTF8String];
                if utf8.is_null() {
                    continue;
                }
                if let Ok(s) = CStr::from_ptr(utf8).to_str() {
                    let name = s.trim();
                    if !name.is_empty()
                        && !name.starts_with('.')
                        && !name.contains("Emoji")
                    {
                        out.push(name.to_string());
                    }
                }
            }
            CFRelease(arr);
        }
    }
    out.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    out.dedup_by(|a, b| a.eq_ignore_ascii_case(b));

    let preferred = [
        "PingFang SC", "Songti SC", "Kaiti SC", "Heiti SC", "Yuanti SC",
        "STSong", "STKaiti", "STHeiti", "Hiragino Sans GB", "Hiragino Mincho ProN",
        "Noto Sans CJK SC", "Noto Serif CJK SC", "Source Han Sans SC", "Source Han Serif SC",
        "Lantinghei SC", "Libian SC", "Wawati SC", "Xingkai SC", "Weibei SC", "Baoli SC",
        "Hannotate SC", "Hanzipen SC", "Songti TC", "PingFang TC", "PingFang HK", "Kaiti TC",
    ];
    let mut front: Vec<String> = Vec::new();
    for p in preferred {
        if let Some(pos) = out.iter().position(|x| x.eq_ignore_ascii_case(p)) {
            front.push(out.remove(pos));
        }
    }
    let mut cjk = Vec::new();
    let mut rest = Vec::new();
    for x in out {
        let lower = x.to_lowercase();
        let is_cjk = ["SC", "TC", "CN", "CJK", "Hei", "Song", "Kai", "Fang", "Min", "Gothic"]
            .iter()
            .any(|k| x.contains(k))
            || lower.contains("song")
            || lower.contains("hei")
            || lower.contains("kai");
        if is_cjk {
            cjk.push(x);
        } else {
            rest.push(x);
        }
    }
    front.extend(cjk);
    front.extend(rest);
    front
}

#[cfg(windows)]
unsafe extern "system" fn enum_font_family_proc(
    lpfont: *const windows::Win32::Graphics::Gdi::LOGFONTW,
    _tm: *const windows::Win32::Graphics::Gdi::TEXTMETRICW,
    _font_type: u32,
    lparam: windows::Win32::Foundation::LPARAM,
) -> i32 {
    if !lpfont.is_null() && lparam.0 != 0 {
        // Safety: lparam is the stack-local Vec<String> kept alive across EnumFontFamiliesExW.
        let names = &mut *(lparam.0 as *mut Vec<String>);
        let face = &(*lpfont).lfFaceName;
        let len = face.iter().position(|&c| c == 0).unwrap_or(face.len());
        if len > 0 {
            let s = String::from_utf16_lossy(&face[..len]);
            let t = s.trim();
            if !t.is_empty()
                && !t.starts_with('@')
                && !t.starts_with('.')
                && !t.contains("Emoji")
            {
                names.push(t.to_string());
            }
        }
    }
    1
}

#[cfg(windows)]
fn collect_system_font_families() -> Vec<String> {
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, EnumFontFamiliesExW, LOGFONTW, DEFAULT_CHARSET,
    };

    let mut out: Vec<String> = Vec::new();
    unsafe {
        let hdc = CreateCompatibleDC(None);
        if !hdc.0.is_null() {
            let mut lf: LOGFONTW = std::mem::zeroed();
            lf.lfCharSet = DEFAULT_CHARSET;
            EnumFontFamiliesExW(
                hdc,
                &lf,
                Some(enum_font_family_proc),
                LPARAM(&mut out as *mut Vec<String> as isize),
                0,
            );
            let _ = DeleteDC(hdc);
        }
    }

    out.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    out.dedup_by(|a, b| a.eq_ignore_ascii_case(b));

    let preferred = [
        "宋体",
        "SimSun",
        "微软雅黑",
        "Microsoft YaHei",
        "等线",
        "DengXian",
        "楷体",
        "KaiTi",
        "黑体",
        "SimHei",
        "仿宋",
        "FangSong",
        "Noto Sans CJK SC",
        "Noto Serif CJK SC",
        "Source Han Sans SC",
        "Source Han Serif SC",
    ];
    let mut front: Vec<String> = Vec::new();
    for p in preferred {
        if let Some(pos) = out.iter().position(|x| x.eq_ignore_ascii_case(p)) {
            front.push(out.remove(pos));
        }
    }
    let mut cjk = Vec::new();
    let mut rest = Vec::new();
    for x in out {
        let lower = x.to_lowercase();
        let is_cjk = ["SC", "TC", "CJK", "Hei", "Song", "Kai", "Fang", "Han"]
            .iter()
            .any(|k| x.contains(k))
            || ["雅黑", "宋", "楷", "黑", "仿"].iter().any(|k| x.contains(k))
            || lower.contains("hei")
            || lower.contains("song")
            || lower.contains("kai")
            || lower.contains("cjk");
        if is_cjk {
            cjk.push(x);
        } else {
            rest.push(x);
        }
    }
    front.extend(cjk);
    front.extend(rest);
    front
}

#[tauri::command]
pub fn list_system_fonts() -> Result<Vec<String>, String> {
    #[cfg(any(target_os = "macos", windows))]
    {
        static CACHE: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        return Ok(CACHE.get_or_init(collect_system_font_families).clone());
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod license_file_tests {
    use super::read_text_from_candidates;

    #[test]
    fn license_notices_candidate_reader_reads_file_or_falls_back() {
        let d = tempfile::tempdir().unwrap();
        let missing = d.path().join("missing.txt");
        let present = d.path().join("THIRD_PARTY_LICENSES.txt");
        std::fs::write(&present, b"FULL THIRD PARTY TEXT FROM DISK").unwrap();
        let fallback = "FALLBACK SMALL";
        assert_eq!(read_text_from_candidates(&[missing.clone(), present.clone()], fallback), "FULL THIRD PARTY TEXT FROM DISK");
        assert_eq!(read_text_from_candidates(&[missing], fallback), fallback);
        std::fs::write(&present, b"   ").unwrap();
        assert_eq!(read_text_from_candidates(&[present], fallback), fallback);
    }
}
