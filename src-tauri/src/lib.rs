mod commands;
pub mod cover;
pub mod db;
pub mod formats;
mod protocol;
pub mod session;
pub mod util;

#[cfg(target_os = "macos")]
pub mod pdf_engine;

use db::Db;
use parking_lot::Mutex;
use session::SessionStore;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{Emitter, Manager};

pub struct AppState {
    pub db: Db,
    #[cfg(target_os = "macos")]
    pub pdf: pdf_engine::PdfManager,
    pub sessions: SessionStore,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub covers_dir: PathBuf,
    pub pending_open_paths: Mutex<Vec<String>>,
}

impl AppState {
    #[cfg(target_os = "macos")]
    pub fn pdf_for_probe(&self) -> &pdf_engine::PdfManager {
        &self.pdf
    }
}

fn app_dirs() -> (PathBuf, PathBuf, PathBuf) {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    if let Ok(custom) = std::env::var("RB_DATA_DIR") {
        if !custom.trim().is_empty() {
            let base = PathBuf::from(custom);
            let data_dir = base.join("data");
            let cache_dir = base.join("cache");
            let covers_dir = cache_dir.join("covers");
            let _ = std::fs::create_dir_all(&data_dir);
            let _ = std::fs::create_dir_all(&covers_dir);
            return (data_dir, cache_dir, covers_dir);
        }
    }
    let data_dir = PathBuf::from(&home).join("Library/Application Support/com.readbookultra.reader");
    let cache_dir = PathBuf::from(&home).join("Library/Caches/com.readbookultra.reader");
    let covers_dir = cache_dir.join("covers");
    let _ = std::fs::create_dir_all(&data_dir);
    let _ = std::fs::create_dir_all(&cache_dir);
    let _ = std::fs::create_dir_all(&covers_dir);
    (data_dir, cache_dir, covers_dir)
}

fn is_cli_book_path(s: &str) -> bool {
    if s.starts_with('-') {
        return false;
    }
    let p = std::path::Path::new(s);
    if !p.is_file() {
        return false;
    }
    p.extension()
        .map(|e| formats::is_supported_ext(&e.to_string_lossy().to_ascii_lowercase()))
        .unwrap_or(false)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let (data_dir, cache_dir, covers_dir) = app_dirs();
    let db_path = data_dir.join("readbook-ultra.db");
    let db = Db::open(&db_path).expect("无法初始化 ReadBook Ultra 数据库");

    #[cfg(target_os = "macos")]
    let pdf = pdf_engine::PdfManager::new();

    let cli_paths: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| is_cli_book_path(a))
        .collect();

    let app_state = AppState {
        db,
        #[cfg(target_os = "macos")]
        pdf,
        sessions: SessionStore::new(5),
        data_dir,
        cache_dir,
        covers_dir,
        pending_open_paths: Mutex::new(cli_paths),
    };

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Arc::new(app_state))
        .register_uri_scheme_protocol("rbres", protocol::handle_rbres)
        .register_uri_scheme_protocol("rbpdf", protocol::handle_rbpdf)
        .invoke_handler(tauri::generate_handler![
            commands::list_books,
            commands::pick_files,
            commands::pick_folder,
            commands::pick_save_path,
            commands::import_paths,
            commands::open_book,
            commands::close_book,
            commands::get_section,
            commands::search_in_book,
            commands::prefetch_pdf,
            commands::get_pdf_page_info,
            commands::save_progress,
            commands::list_annotations,
            commands::upsert_annotation,
            commands::delete_annotation,
            commands::update_book_meta,
            commands::remove_books,
            commands::reveal_in_finder,
            commands::open_with_external,
            commands::open_in_kindle,
            commands::convert_with_calibre,
            commands::get_settings,
            commands::save_settings,
            commands::get_page_counts,
            commands::save_page_counts,
            commands::toggle_fullscreen,
            commands::is_fullscreen,
            commands::save_text_file,
            commands::app_start_info,
            commands::frontend_log,
            commands::e2e_snapshot,
            commands::list_system_fonts
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            {
                // Ensure window title is clean with Overlay style
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.set_title("ReadBook Ultra");
                }
            }
            Ok(())
        });

    let app = builder
        .build(tauri::generate_context!())
        .expect("构建 ReadBook Ultra 应用失败");

    if std::env::var("RB_E2E").is_ok() {
        let handle = app.handle().clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(2200));
            let script_path = std::env::var("RB_E2E_SCRIPT").unwrap_or_default();
            let js = if !script_path.is_empty() {
                std::fs::read_to_string(&script_path).unwrap_or_default()
            } else {
                include_str!("../../tests/e2e_suite.js").to_string()
            };
            if js.is_empty() {
                return;
            }
            let dir_js = serde_json::to_string(&std::env::var("RB_E2E_DIR").unwrap_or_else(|_| "/tmp/rb-ultra-e2e".to_string())).unwrap_or_else(|_| "\"/tmp/rb-ultra-e2e\"".to_string());
            let extra_raw = std::env::var("RB_E2E_EXTRA_PATHS").unwrap_or_else(|_| "[]".to_string());
            let extra_trim = extra_raw.trim();
            let extra_js = if extra_trim.starts_with('[') && extra_trim.ends_with(']') { extra_trim } else { "[]" };
            let js = format!("window.__RB_E2E_DIR = {}; window.__RB_E2E_EXTRA_PATHS = {};\n{}", dir_js, extra_js, js);
            let h_main = handle.clone();
            let _ = handle.run_on_main_thread(move || {
                if let Some(w) = h_main.get_webview_window("main") {
                    let _ = w.eval(js);
                }
            });
        });
    }

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Opened { urls } = event {
            let paths: Vec<String> = urls
                .into_iter()
                .filter_map(|u| u.to_file_path().ok())
                .map(|p| p.to_string_lossy().into_owned())
                .filter(|p| is_cli_book_path(p))
                .collect();
            if !paths.is_empty() {
                let st = app_handle.state::<Arc<AppState>>();
                {
                    let mut pending = st.pending_open_paths.lock();
                    pending.extend(paths.clone());
                }
                let _ = app_handle.emit("open-paths", serde_json::json!({ "paths": paths }));
            }
        }
    });
}
