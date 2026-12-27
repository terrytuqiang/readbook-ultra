// Cross-platform PDF engine facade.
// - macOS: PDFKit via objc2-pdf-kit (pdf_engine_macos.rs)
// - Windows / other non-macOS platforms: PDFium (pdf_engine_pdfium.rs)

#[cfg(target_os = "macos")]
pub use crate::pdf_engine_macos::{PdfManager, PdfMeta, PdfOutlineItem, PdfPageInfo, PdfSearchHit};

#[cfg(not(target_os = "macos"))]
pub use crate::pdf_engine_pdfium::{PdfManager, PdfMeta, PdfOutlineItem, PdfPageInfo, PdfSearchHit};

/// Render a PDF page for the `rbpdf` binary protocol.
///
/// `want_png == true` always returns PNG bytes (`image/png`).
/// When `want_png == false`, platforms with a fast uncompressed transfer path
/// (PDFium on Windows) may return 24-bit BMP bytes (`image/bmp`), avoiding CPU-bound
/// PNG deflate/inflate on every page turn; macOS keeps returning PNG like before.
pub fn render_page_image(
    mgr: &PdfManager,
    session_id: &str,
    page_index: usize,
    width_px: u32,
    want_png: bool,
) -> Result<(Vec<u8>, &'static str), String> {
    #[cfg(target_os = "macos")]
    {
        let _ = want_png;
        mgr.render_png(session_id, page_index, width_px).map(|b| (b, "image/png"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        if want_png {
            mgr.render_png(session_id, page_index, width_px).map(|b| (b, "image/png"))
        } else {
            mgr.render_bmp(session_id, page_index, width_px).map(|b| (b, "image/bmp"))
        }
    }
}
