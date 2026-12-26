use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use std::io::Cursor;
use std::path::{Path, PathBuf};

/// Decode arbitrary cover bytes (JPEG/PNG/GIF/WebP/BMP), downscale to fit 360x500 and save JPEG q82.
pub fn save_cover_thumbnail(bytes: &[u8], covers_dir: &Path, book_id: i64) -> bool {
    let out = cover_thumb_path(covers_dir, book_id);
    save_cover_thumbnail_to(bytes, &out)
}

pub fn save_cover_thumbnail_to(bytes: &[u8], out: &Path) -> bool {
    if bytes.is_empty() {
        return false;
    }
    let img = match image::load_from_memory(bytes) {
        Ok(i) => i,
        Err(_) => return false,
    };
    let resized = img.resize(360, 500, FilterType::Triangle).to_rgb8();
    let mut jpg = Vec::with_capacity(32 * 1024);
    {
        let mut enc = JpegEncoder::new_with_quality(Cursor::new(&mut jpg), 82);
        if enc.encode_image(&resized).is_err() {
            return false;
        }
    }
    if let Some(parent) = out.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    let tmp = out.with_extension("jpg.tmp");
    if std::fs::write(&tmp, &jpg).is_err() {
        return false;
    }
    match std::fs::rename(&tmp, out) {
        Ok(_) => true,
        Err(_) => {
            let _ = std::fs::remove_file(&tmp);
            false
        }
    }
}

pub fn cover_thumb_path(covers_dir: &Path, book_id: i64) -> PathBuf {
    covers_dir.join(format!("{}.jpg", book_id))
}
