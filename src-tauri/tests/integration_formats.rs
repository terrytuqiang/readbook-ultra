#![cfg(target_os = "macos")]

use readbook_ultra_lib::db::{Db, NewBook, ProgressInput};
use readbook_ultra_lib::formats::{
    detect_format, open_reflow_backing, probe_for_library, probe_kindle_header,
};
use readbook_ultra_lib::pdf_engine::PdfManager;
use readbook_ultra_lib::session::{OpenBook, ProgressInfo};
use std::path::PathBuf;
use std::time::Instant;

fn books_dir() -> PathBuf {
    std::env::var("RB_TEST_BOOKS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Documents/Books"))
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
                path: "/tmp/fake-book.epub".into(),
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
    std::fs::write("/tmp/rb-ultra-real-bench.txt", out_lines).unwrap();
}

#[test]
fn real_pdf_pdfkit_render_and_outline_and_search() {
    let pdf_path = books_dir().join(
        "中国历史地图集/历史朝代公元对照简表及简介（两种格式）/历史朝代公元对照简表及简介.pdf",
    );
    assert!(pdf_path.exists(), "sample PDF missing");
    let mgr = PdfManager::new();
    let meta = mgr
        .open_document("pdf-int-test", &pdf_path, None)
        .expect("open pdf");
    assert_eq!(meta.page_count, 37);
    assert_eq!(meta.page_sizes.len(), 37);
    let info = mgr.page_info("pdf-int-test", 0).expect("page info");
    assert!(info.width_pt > 10.0 && info.height_pt > 10.0);
    let png0 = mgr
        .render_png("pdf-int-test", 0, 960)
        .expect("render page 0");
    assert_eq!(&png0[..4], &[0x89, b'P', b'N', b'G']);
    std::fs::write("/tmp/rb-ultra-pdf-page0.png", &png0).unwrap();
    let png5 = mgr
        .render_png("pdf-int-test", 5, 960)
        .expect("render page 5");
    std::fs::write("/tmp/rb-ultra-pdf-page5.png", &png5).unwrap();
    let search_res = mgr.search("pdf-int-test", "朝代", 20, false);
    println!(
        "PDF search result: {:?}",
        search_res.as_ref().map(|v| v.len())
    );
    mgr.prefetch("pdf-int-test", &[1, 2, 3], 960);
    mgr.close_document("pdf-int-test");
}
