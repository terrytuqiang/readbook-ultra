use readbook_ultra_lib::db::{Db, NewBook, ProgressInput};
use readbook_ultra_lib::formats::{
    detect_format, open_reflow_backing, probe_for_library, probe_kindle_header,
};
use readbook_ultra_lib::pdf_engine::PdfManager;
use readbook_ultra_lib::session::{OpenBook, ProgressInfo};
use std::path::PathBuf;
use std::time::Instant;

fn books_dir() -> PathBuf {
    if let Ok(d) = std::env::var("RB_TEST_BOOKS_DIR") {
        if !d.trim().is_empty() {
            return PathBuf::from(d);
        }
    }
    let home = std::env::var("USERPROFILE")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("HOME").ok().filter(|s| !s.is_empty()))
        .unwrap_or_default();
    PathBuf::from(home).join("Documents").join("Books")
}

fn test_progress() -> ProgressInfo {
    ProgressInfo {
        section_index: 0,
        char_offset: 0,
        page_index: 0,
        percent: 0.0,
        locator_json: String::new(),
    }
}

#[test]
fn crc32_known_vector_is_standard() {
    assert_eq!(fumi_core::zip::crc32(b"123456789"), 0xCBF4_3926u32);
}

#[test]
fn sqlite_progress_persists_across_reopen() {
    let tmp = tempfile::tempdir().unwrap();
    let db_file = tmp.path().join("t.db");
    {
        let db = Db::open(&db_file).unwrap();
        let row = db
            .upsert_book(&NewBook {
                path: tmp.path().join("fake-book.epub").to_string_lossy().into_owned(),
                format: "epub".into(),
                title: "测试书".into(),
                author: "作者".into(),
                language: "zh".into(),
                file_size: 1234,
                has_cover: false,
                fixed_layout: false,
                page_count: 0,
            })
            .unwrap();
        db.save_progress(
            row.id,
            &ProgressInput {
                section_index: 3,
                char_offset: 4567,
                page_index: 12,
                percent: 0.42,
                progress_label: "第 12 页 · 42%".into(),
                locator_json: "{\"sectionIndex\":3}".into(),
                page_count: Some(100),
            },
        )
        .unwrap();
    }
    let db2 = Db::open(&db_file).unwrap();
    let r = db2.list_books().unwrap().into_iter().next().unwrap();
    assert_eq!(r.title, "测试书");
    assert!((r.progress - 0.42).abs() < 1e-6);
    assert_eq!(r.section_index, 3);
    assert_eq!(r.last_char_offset, 4567);
    assert_eq!(r.page_count, 100);
}

#[test]
fn txt_utf8_and_gbk_decode_and_horizontal_chapters() {
    let tmp = tempfile::tempdir().unwrap();
    let body = "第一章 风起云涌\n\n这是一个用于验证编码的中文段落，确认没有乱码。明月松间照，清泉石上流。\n\n第二章 大江奔流\n\n第二段正文内容继续验证分页与标题检测。";
    let utf8_path = tmp.path().join("utf8_sample.txt");
    std::fs::write(&utf8_path, body.as_bytes()).unwrap();
    let gb_path = tmp.path().join("gbk_sample.txt");
    let (gb_bytes, _, _) = encoding_rs::GB18030.encode(body);
    std::fs::write(&gb_path, &gb_bytes).unwrap();

    for (p, expected_label) in [(&utf8_path, "utf8"), (&gb_path, "gbk")] {
        let built = open_reflow_backing(p, "txt", &tmp.path().join("cache")).expect("txt convert");
        let book = fumi_epub::Epub::open(built.backing).expect("open epub from txt");
        assert!(book.package.spine.len() >= 1);
        let raw = book.read_spine_text(0).expect("spine 0");
        assert!(
            raw.contains("第一章"),
            "{} chapter title missing: {}",
            expected_label,
            &raw[..raw.len().min(300)]
        );
        assert!(
            raw.contains("明月松间照"),
            "{} body mojibake!",
            expected_label
        );
        assert!(
            !raw.contains("vertical-rl"),
            "{} should default horizontal!",
            expected_label
        );
        assert!(
            book.package.metadata.title.contains("sample"),
            "title: {}",
            book.package.metadata.title
        );
    }
}

#[test]
fn drm_guard_rejects_synthetic_encrypted_mobi_and_kfx() {
    let tmp = tempfile::tempdir().unwrap();
    // Synthetic minimal PalmDB with 2 records, encryption type = 2.
    let mut data = vec![0u8; 600];
    data[60..68].copy_from_slice(b"BOOKMOBI");
    data[76..78].copy_from_slice(&2u16.to_be_bytes()); // 2 records
                                                       // record 0 at offset 256, record 1 at offset 512
    data[78..82].copy_from_slice(&256u32.to_be_bytes());
    data[86..90].copy_from_slice(&512u32.to_be_bytes());
    let r0 = 256usize;
    data[r0..r0 + 2].copy_from_slice(&2u16.to_be_bytes()); // PalmDOC comp
    data[r0 + 12..r0 + 14].copy_from_slice(&2u16.to_be_bytes()); // encryption = 2 (DRM)
    data[r0 + 16..r0 + 20].copy_from_slice(b"MOBI");
    let p = tmp.path().join("fake_drm.mobi");
    std::fs::write(&p, &data).unwrap();
    let err = probe_kindle_header(&p, &data).unwrap_err();
    assert!(err.starts_with("[DRM]"), "expected DRM error, got {}", err);

    let kfx_path = tmp.path().join("fake_drm.kfx");
    let mut k = b"CONT\x02\x00\x00\x00".to_vec();
    k.extend_from_slice(&vec![0u8; 2048]);
    k.extend_from_slice(b"bcDRMScheme");
    std::fs::write(&kfx_path, &k).unwrap();
    let err2 = open_reflow_backing(&kfx_path, "kfx", &tmp.path().join("cache")).unwrap_err();
    assert!(
        err2.starts_with("[DRM]"),
        "expected KFX DRM error, got {}",
        err2
    );
}

#[test]
fn epub_drm_encryption_xml_is_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let enc_xml = r#"<?xml version="1.0"?><encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#"><enc:EncryptedData><enc:EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#aes256-cbc"/><enc:CipherData><enc:CipherReference URI="OEBPS/ch1.xhtml"/></enc:CipherData></enc:EncryptedData></encryption>"#;
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    let opf = r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Encrypted</dc:title></metadata><manifest><item id="c1" href="ch1.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="c1"/></spine></package>"#;
    let zip = fumi_core::zip::testing::build(
        &[
            ("mimetype", b"application/epub+zip"),
            ("META-INF/container.xml", container.as_bytes()),
            ("META-INF/encryption.xml", enc_xml.as_bytes()),
            ("OEBPS/content.opf", opf.as_bytes()),
            (
                "OEBPS/ch1.xhtml",
                b"<html><body><p>secret</p></body></html>",
            ),
        ],
        false,
    );
    let p = tmp.path().join("enc.epub");
    std::fs::write(&p, &zip).unwrap();
    let backing = readbook_ultra_lib::formats::backing_from_file(&p).unwrap();
    let err = readbook_ultra_lib::formats::open_epub(backing)
        .err()
        .expect("must reject DRM EPUB");
    assert!(err.starts_with("[DRM]"), "got {}", err);
}

#[test]
fn real_samples_epub_mobi_azw3_docx_txt_benchmark_and_search() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    let pdf_mgr = PdfManager::new();

    let b = books_dir();
    let candidates = [
        ("azw3-kf8-huff", b.join("地下铁道（奥巴马、奥普拉齐声赞叹，新晋奥斯卡奖得主导演巴里·詹金斯新片改编！）_n.azw3")),
        ("mobi-big-1", b.join("《甲壳狂潮》（校对版全本）作者：金属裂纹.mobi")),
        ("mobi-big-2", b.join("修真聊天群（更至第1821章）-圣骑士的传说-2020更新.mobi")),
        ("epub-刑宋", b.join("刑宋.epub")),
        ("epub-地下铁道", b.join("地下铁道（奥巴马、奥普拉齐声赞叹，新晋奥斯卡奖得主导演巴里·詹金斯新片改编！）_n.epub")),
        ("txt-real", b.join("《甲壳狂潮》（校对版全本）作者：金属裂纹.txt")),
        ("docx-real", std::env::var("RB_TEST_DOCX").map(PathBuf::from).unwrap_or_default()),
    ];
    let mut out_lines = String::new();
    for (tag, path) in &candidates {
        if !path.exists() {
            println!("SKIP missing {}", path.display());
            continue;
        }
        let head = std::fs::read(path)
            .map(|v| v[..v.len().min(65536)].to_vec())
            .unwrap_or_default();
        let fmt = detect_format(path, &head);
        let probe_t = Instant::now();
        let pm = match probe_for_library(path, &fmt, Some(&pdf_mgr)) {
            Ok(m) => m,
            Err(e) => {
                println!("PROBE FAILED {}: {}", tag, e);
                out_lines.push_str(&format!("{} probe FAILED: {}\n", tag, e));
                continue;
            }
        };
        let probe_ms = probe_t.elapsed().as_secs_f64() * 1000.0;
        if let Some(cb) = &pm.cover_bytes {
            assert!(!cb.is_empty());
        }
        assert!(!pm.title.is_empty(), "{} title empty", tag);

        let open_t = Instant::now();
        let sess_id = format!("bench-{}-first", tag);
        let (book1, _) = OpenBook::open_reflow(
            sess_id.clone(),
            1,
            path.to_string_lossy().into_owned(),
            path,
            &fmt,
            "rbres://localhost/cover/1".into(),
            test_progress(),
            &cache,
        )
        .unwrap_or_else(|e| panic!("open failed for {}: {}", tag, e));
        let first_open_ms = open_t.elapsed().as_secs_f64() * 1000.0;
        let sc = book1.section_count();
        assert!(sc > 0, "{} section_count 0", tag);
        let s0 = book1.get_section(0).expect("get_section 0");
        assert!(
            !s0.body_html.is_empty() || tag.starts_with("docx"),
            "{} section 0 body empty",
            tag
        );
        assert!(
            !s0.body_html.to_ascii_lowercase().contains("<script"),
            "{} script tag survived!",
            tag
        );
        assert!(
            !s0.body_html.contains("onload="),
            "{} event handler survived!",
            tag
        );

        let t_sec = Instant::now();
        let _s1 = book1.get_section(if sc > 1 { 1 } else { 0 }).ok();
        let sec_ms = t_sec.elapsed().as_secs_f64() * 1000.0;

        let search_t = Instant::now();
        let hits = book1
            .search("的", 50, false, &pdf_mgr)
            .expect("search should work");
        let search_ms = search_t.elapsed().as_secs_f64() * 1000.0;

        let reopen_t = Instant::now();
        let sess_id2 = format!("bench-{}-second", tag);
        let (book2, _) = OpenBook::open_reflow(
            sess_id2,
            1,
            path.to_string_lossy().into_owned(),
            path,
            &fmt,
            "rbres://localhost/cover/1".into(),
            test_progress(),
            &cache,
        )
        .expect("second open");
        let second_open_ms = reopen_t.elapsed().as_secs_f64() * 1000.0;
        assert!(
            book2.from_cache || fmt == "epub",
            "{} expected cache hit on second open",
            tag
        );

        let line = format!(
            "{} | fmt={} | title={} | author={} | probe={:.1}ms | sections={} | firstOpen={:.1}ms(fromCache={}) | secondOpen={:.1}ms(fromCache={}) | secRead={:.2}ms(plain {} chars) | search('的')={} hits in {:.1}ms | coverBytes={}",
            tag,
            fmt,
            pm.title.chars().take(24).collect::<String>(),
            pm.author.chars().take(16).collect::<String>(),
            probe_ms,
            sc,
            first_open_ms,
            book1.from_cache,
            second_open_ms,
            book2.from_cache,
            sec_ms,
            if s0.char_count < 30 { s0.char_count } else { 30 },
            hits.len(),
            search_ms,
            pm.cover_bytes.as_ref().map(|v| v.len()).unwrap_or(0)
        );
        println!("BENCH {}", line);
        out_lines.push_str(&line);
        out_lines.push('\n');
        assert!(
            fmt == "docx" || hits.len() > 0 || sc <= 2,
            "{} expected search hits for '的'",
            tag
        );
    }
    let _ = std::fs::write(std::env::temp_dir().join("rb-ultra-real-bench.txt"), out_lines);
}

#[test]
fn real_pdf_render_and_search_optional() {
    let pdf_path = std::env::var("RB_TEST_PDF")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            books_dir().join(
                "中国历史地图集/历史朝代公元对照简表及简介（两种格式）/历史朝代公元对照简表及简介.pdf",
            )
        });
    if !pdf_path.is_file() {
        println!("SKIP optional PDF sample missing: {}", pdf_path.display());
        return;
    }
    let mgr = PdfManager::new();
    let sid = format!("pdf-int-test-{}", std::process::id());
    let meta = mgr
        .open_document(&sid, &pdf_path, None)
        .expect("open pdf");
    assert!(meta.page_count > 0, "pdf page_count should be positive");
    assert_eq!(meta.page_sizes.len(), meta.page_count);
    let info = mgr.page_info(&sid, 0).expect("page info");
    assert!(info.width_pt > 10.0 && info.height_pt > 10.0);
    let png0 = mgr
        .render_png(&sid, 0, 960)
        .expect("render page 0");
    assert_eq!(&png0[..4], &[0x89, b'P', b'N', b'G']);
    let _ = std::fs::write(std::env::temp_dir().join("rb-ultra-pdf-page0.png"), &png0);
    let page_b = if meta.page_count > 5 { 5 } else { meta.page_count - 1 };
    let png5 = mgr
        .render_png(&sid, page_b, 960)
        .expect("render sample page");
    assert_eq!(&png5[..4], &[0x89, b'P', b'N', b'G']);
    let _ = std::fs::write(std::env::temp_dir().join("rb-ultra-pdf-page5.png"), &png5);
    let search_res = mgr.search(&sid, "朝代", 20, false);
    println!(
        "PDF search result: {:?}",
        search_res.as_ref().map(|v| v.len())
    );
    assert!(search_res.is_ok(), "PDF search should succeed when sample exists");
    mgr.prefetch(&sid, &[1.min(meta.page_count - 1)], 960);
    mgr.close_document(&sid);
}

fn pdf_stream_obj(content: &str) -> Vec<u8> {
    let mut v = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
    v.extend_from_slice(content.as_bytes());
    v.extend_from_slice(b"\nendstream");
    v
}

/// Build a self-contained, uncompressed 3-page PDF 1.4 with Helvetica (WinAnsiEncoding)
/// text and 2 top-level bookmarks (/Dest [page_obj 0 R /Fit]) using exact xref offsets.
/// Cross-platform: opens in both PDFKit (macOS) and PDFium (Windows/Linux).
pub fn build_synthetic_3page_pdf() -> Vec<u8> {
    let s0 = "BT /F1 22 Tf 1 0 0 1 60 680 Tm (Page 1 Alpha test document) Tj 0 -34 Td (Alpha body line one for rendering density.) Tj 0 -30 Td (Alpha body line two for rendering density.) Tj 0 -30 Td (Alpha body line three for rendering density.) Tj ET\n";
    let s1 = "BT /F1 22 Tf 1 0 0 1 60 680 Tm (Page 2 Beta keyword keyword) Tj 0 -34 Td (Another keyword line on page two.) Tj 0 -30 Td (Beta body line three for rendering density.) Tj ET\n";
    let s2 = "BT /F1 22 Tf 1 0 0 1 60 680 Tm (Page 3 Gamma) Tj 0 -34 Td (Gamma body line one for rendering density.) Tj 0 -30 Td (Gamma body line two for rendering density.) Tj ET\n";

    let mut objs: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R /Outlines 10 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [4 0 R 5 0 R 6 0 R] /Count 3 >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents 7 0 R >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents 8 0 R >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents 9 0 R >>".to_vec(),
        pdf_stream_obj(s0),
        pdf_stream_obj(s1),
        pdf_stream_obj(s2),
        b"<< /Type /Outlines /First 11 0 R /Last 12 0 R /Count 2 >>".to_vec(),
        b"<< /Title (Chapter One) /Parent 10 0 R /Next 12 0 R /Dest [4 0 R /Fit] >>".to_vec(),
        b"<< /Title (Chapter Two) /Parent 10 0 R /Prev 11 0 R /Dest [5 0 R /Fit] >>".to_vec(),
    ];
    // Defensive check: object count matches hardcoded object references above.
    assert_eq!(objs.len(), 12);
    objs.shrink_to_fit();

    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets: Vec<usize> = Vec::with_capacity(objs.len());
    for (i, body) in objs.iter().enumerate() {
        let id = i + 1;
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", id).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref_pos = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for off in &offsets {
        out.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            objs.len() + 1,
            xref_pos
        )
        .as_bytes(),
    );
    out
}

#[test]
fn synthetic_pdf_render_search_outline_and_probe_cross_platform() {
    let tmp = tempfile::tempdir().unwrap();
    let pdf_path = tmp.path().join("synthetic_3pages.pdf");
    std::fs::write(&pdf_path, build_synthetic_3page_pdf()).unwrap();

    let mgr = PdfManager::new();
    let sid = format!("pdf-synth-3p-{}", std::process::id());
    let meta = mgr
        .open_document(&sid, &pdf_path, None)
        .expect("open synthetic 3-page PDF");
    assert_eq!(meta.page_count, 3, "expected 3 pages");
    assert_eq!(meta.page_sizes.len(), 3);
    assert!(
        meta.outline.len() >= 2,
        "expected at least 2 top-level outline items, got {:?}",
        meta.outline
    );

    let info0 = mgr.page_info(&sid, 0).expect("page_info(0)");
    assert!(info0.width_pt > 10.0 && info0.height_pt > 10.0);
    assert!(info0.text_length > 5, "page 0 text_length: {}", info0.text_length);

    let png = mgr.render_png(&sid, 0, 800).expect("render_png page 0");
    assert!(png.len() > 1000, "rendered PNG too small: {} bytes", png.len());
    assert_eq!(&png[..4], &[0x89, b'P', b'N', b'G']);

    let hits = mgr
        .search(&sid, "keyword", 10, false)
        .expect("search keyword");
    assert!(!hits.is_empty(), "expected at least 1 search hit for 'keyword'");
    assert!(
        hits.iter().any(|h| !h.rects.is_empty()),
        "expected non-empty rects in search hits: {:?}",
        hits.iter().map(|h| h.rects.len()).collect::<Vec<_>>()
    );

    mgr.prefetch(&sid, &[1, 2], 800);

    // Cross-platform PDF probe (exercises formats::probe_for_library PDF branch).
    let pm = probe_for_library(&pdf_path, "pdf", Some(&mgr)).expect("probe pdf");
    assert_eq!(pm.format, "pdf");
    assert_eq!(pm.page_count, 3);
    assert!(pm.fixed_layout);
    assert!(pm.has_cover && pm.cover_bytes.as_ref().map(|b| !b.is_empty()).unwrap_or(false));

    mgr.close_document(&sid);
}

#[cfg(windows)]
fn winword_pids() -> Vec<u32> {
    let out = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-Process WINWORD -ErrorAction SilentlyContinue | ForEach-Object { $_.Id }",
        ])
        .output();
    match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter_map(|l| l.trim().parse::<u32>().ok())
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Tracks WINWORD processes that did not exist before our test and terminates only
/// those newly spawned instances on drop, so a test run never leaves orphan Word COM servers
/// and never touches a user's pre-existing Word session.
#[cfg(windows)]
struct WinwordCleanupGuard {
    before: Vec<u32>,
}

#[cfg(windows)]
impl Drop for WinwordCleanupGuard {
    fn drop(&mut self) {
        for _ in 0..2 {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let now = winword_pids();
            let mut killed_any = false;
            for pid in now {
                if !self.before.contains(&pid) {
                    killed_any = true;
                    let _ = std::process::Command::new("taskkill.exe")
                        .args(["/PID", &pid.to_string(), "/T", "/F"])
                        .output();
                }
            }
            if !killed_any {
                break;
            }
        }
    }
}

#[cfg(windows)]
#[test]
fn doc_word_com_convert_integration_test() {
    let guard = WinwordCleanupGuard {
        before: winword_pids(),
    };
    let tmp = tempfile::tempdir().unwrap();
    // Include apostrophe, space and CJK in filename to verify PowerShell single-quote escaping.
    let doc_path = tmp.path().join("doc's 中文样例.doc");
    let dst_ps = doc_path
        .to_string_lossy()
        .replace('\'', "''");
    let mut script = String::from("$ErrorActionPreference = 'Stop'\n$dst = '");
    script.push_str(&dst_ps);
    script.push_str(
        "'\n$word = $null; $doc = $null\ntry {\n  try {\n    $word = New-Object -ComObject Word.Application\n  } catch {\n    [Console]::Out.WriteLine('RB_WORD_COM_UNAVAILABLE')\n    exit 90\n  }\n  $word.Visible = $false\n  $word.DisplayAlerts = 0\n  $doc = $word.Documents.Add()\n  $txt = '第一章 DOC转换测试' + [char]13 + '山川异域风月同天，用于验证旧版 Word 文档解析。' + [char]13\n  $doc.Range(0, 0).Text = $txt\n  $doc.SaveAs2($dst, 0)\n  $doc.Close(0)\n  $doc = $null\n  $word.Quit()\n  $word = $null\n} finally {\n  if ($null -ne $doc) { try { $doc.Close(0) } catch {} }\n  if ($null -ne $word) { try { $word.Quit() } catch {} }\n  [GC]::Collect()\n  [GC]::WaitForPendingFinalizers()\n}\n",
    );

    let res = readbook_ultra_lib::util::run_command_timeout(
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
    );
    let (ok, out, err) = match res {
        Ok(v) => v,
        Err(e) => {
            println!("SKIP: cannot run powershell.exe for Word COM test: {}", e);
            return;
        }
    };
    drop(script);

    if !ok || !doc_path.is_file() {
        let out_txt = String::from_utf8_lossy(&out);
        let com_unavailable = out_txt.contains("RB_WORD_COM_UNAVAILABLE")
            || err.contains("New-Object")
            || err.contains("COMException")
            || err.contains("80040154");
        if com_unavailable {
            println!(
                "SKIP: Word COM unavailable on this machine: {}",
                err.trim().chars().take(200).collect::<String>()
            );
            return;
        }
        panic!(
            "Word COM .doc creation failed after COM init: ok={} out={} err={}",
            ok,
            String::from_utf8_lossy(&out).chars().take(300).collect::<String>(),
            err.chars().take(400).collect::<String>()
        );
    }

    let raw = std::fs::read(&doc_path).expect("read generated .doc");
    assert!(
        raw.starts_with(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1"),
        ".doc must be an OLE2 binary Word document"
    );

    let built = open_reflow_backing(&doc_path, "doc", &tmp.path().join("cache"))
        .expect("open_reflow_backing should convert .doc to EPUB via Word COM RTF");
    let epub = fumi_epub::Epub::open(built.backing).expect("generated EPUB should open");
    assert!(!epub.package.spine.is_empty(), "EPUB spine should not be empty");
    let mut all_text = String::new();
    for i in 0..epub.package.spine.len() {
        if let Ok(t) = epub.read_spine_text(i) {
            all_text.push_str(&t);
            all_text.push('\n');
        }
    }
    assert!(
        all_text.contains("山川"),
        "converted DOC text missing 山川; got: {}",
        all_text.chars().take(500).collect::<String>()
    );
    assert!(
        all_text.contains("风月同天"),
        "converted DOC text missing 风月同天; got: {}",
        all_text.chars().take(500).collect::<String>()
    );
    assert!(
        !all_text.contains('\u{FFFD}'),
        "converted DOC text contains U+FFFD mojibake: {}",
        all_text.chars().take(500).collect::<String>()
    );

    let pm = probe_for_library(&doc_path, "doc", None).expect("doc probe");
    assert_eq!(pm.format, "doc");
    assert!(!pm.title.is_empty(), "doc probe title must not be empty");
    drop(guard);
}

#[test]
fn synthetic_mobi6_convert_open_and_search_cross_platform() {
    fn be32_at(buf: &mut [u8], at: usize, v: u32) {
        buf[at..at + 4].copy_from_slice(&v.to_be_bytes());
    }
    fn be16_at(buf: &mut [u8], at: usize, v: u16) {
        buf[at..at + 2].copy_from_slice(&v.to_be_bytes());
    }

    let title = "合成MOBI测试书";
    let author = "测试作者";
    let mut exth_body = Vec::new();
    for (kind, val) in [(503u32, title.as_bytes()), (100u32, author.as_bytes())] {
        let size = 8 + val.len();
        exth_body.extend_from_slice(&kind.to_be_bytes());
        exth_body.extend_from_slice(&(size as u32).to_be_bytes());
        exth_body.extend_from_slice(val);
    }
    while exth_body.len() % 4 != 0 {
        exth_body.push(0);
    }
    let mut exth = b"EXTH".to_vec();
    exth.extend_from_slice(&((12 + exth_body.len()) as u32).to_be_bytes());
    exth.extend_from_slice(&2u32.to_be_bytes());
    exth.extend_from_slice(&exth_body);

    let name_off = 248 + exth.len() + ((4 - (exth.len() % 4)) % 4);
    let name_bytes = title.as_bytes();
    let mut rec0 = vec![0u8; (name_off + name_bytes.len() + 7) & !3];
    be16_at(&mut rec0, 0, 1); // compression = 1 (uncompressed PalmDOC)
    be16_at(&mut rec0, 8, 2); // text_records = 2
    be16_at(&mut rec0, 12, 0); // encryption = 0 (non-DRM)
    rec0[16..20].copy_from_slice(b"MOBI");
    be32_at(&mut rec0, 20, 232); // MOBI header length
    be32_at(&mut rec0, 24, 2); // Mobipocket book type
    be32_at(&mut rec0, 28, 65001); // UTF-8
    be32_at(&mut rec0, 0x54, name_off as u32);
    be32_at(&mut rec0, 0x58, name_bytes.len() as u32);
    be32_at(&mut rec0, 0x68, 6); // MOBI version 6
    be32_at(&mut rec0, 0x6C, 0xFFFFFFFF); // first_resource = NULL
    be32_at(&mut rec0, 0x70, 0xFFFFFFFF); // huff_offset = NULL
    be32_at(&mut rec0, 0x74, 0xFFFFFFFF); // huff_count = NULL
    be16_at(&mut rec0, 0xF2, 0); // extra_flags = 0
    be32_at(&mut rec0, 0xF4, 0xFFFFFFFF); // ncx = NULL
    be32_at(&mut rec0, 0x80, 0x40); // EXTH flag
    rec0[248..248 + exth.len()].copy_from_slice(&exth);
    rec0[name_off..name_off + name_bytes.len()].copy_from_slice(name_bytes);

    let part1 = "<html><head><title>合成MOBI测试书</title></head><body><h1>第一章 山水相逢</h1><p>青山隐隐水迢迢，秋尽江南草未凋，合成 MOBI 测试正文第一段。</p>".as_bytes();
    let part2 = "<mbp:pagebreak/><h1>第二章 灯火可亲</h1><p>夜阑人静读书时，松风煮茗，第二章正文包含独特词炉边雪。</p></body></html>".as_bytes();
    let n = 3usize;
    let r0_off = (78 + n * 8 + 2 + 3) & !3;
    let r1_off = r0_off + rec0.len();
    let r2_off = r1_off + part1.len();
    let total = r2_off + part2.len();
    let mut mobi = vec![0u8; total];
    mobi[0..14].copy_from_slice(b"SyntheticMobi6");
    mobi[60..68].copy_from_slice(b"BOOKMOBI");
    be16_at(&mut mobi, 76, n as u16);
    for (i, off) in [r0_off, r1_off, r2_off].iter().enumerate() {
        be32_at(&mut mobi, 78 + 8 * i, *off as u32);
    }
    mobi[r0_off..r1_off].copy_from_slice(&rec0);
    mobi[r1_off..r2_off].copy_from_slice(part1);
    mobi[r2_off..total].copy_from_slice(part2);

    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("合成测试.mobi");
    std::fs::write(&p, &mobi).unwrap();
    let cache = tmp.path().join("cache");

    let head = &mobi[..mobi.len().min(1024)];
    assert_eq!(detect_format(&p, head), "mobi", "MOBI magic detect failed");

    let pm = probe_for_library(&p, "mobi", None).expect("mobi probe");
    assert_eq!(pm.format, "mobi");
    assert!(!pm.title.is_empty(), "mobi probe title empty");

    let built = open_reflow_backing(&p, "mobi", &cache).expect("mobi -> epub convert");
    let epub = fumi_epub::Epub::open(built.backing).expect("converted mobi is valid EPUB");
    assert!(!epub.package.spine.is_empty(), "converted mobi EPUB spine empty");

    let (book, _) = OpenBook::open_reflow(
        "mobi-synth-sess".to_string(),
        777,
        p.to_string_lossy().into_owned(),
        &p,
        "mobi",
        String::new(),
        test_progress(),
        &cache,
    )
    .expect("OpenBook::open_reflow for mobi");
    let sc = book.section_count();
    assert!(sc >= 1, "mobi session has 0 sections");
    let mut all_text = String::new();
    for i in 0..sc {
        if let Ok(sec) = book.get_section(i) {
            all_text.push_str(&sec.plain_text);
            all_text.push('\n');
        }
    }
    assert!(
        all_text.contains("青山"),
        "converted MOBI text missing 青山: {}",
        all_text.chars().take(300).collect::<String>()
    );
    assert!(
        !all_text.contains('\u{FFFD}'),
        "converted MOBI text has U+FFFD mojibake"
    );

    let pdf_mgr = PdfManager::new();
    let hits = book.search("炉边雪", 10, false, &pdf_mgr).expect("search mobi text");
    assert!(!hits.is_empty(), "expected search hits for unique MOBI keyword 炉边雪");
}
