use readbook_ultra_lib::formats::{open_reflow_backing, prune_converted_cache};
use std::path::PathBuf;

#[test]
fn converted_internal_epub_uses_deflate_with_stored_mimetype_and_roundtrips() {
    use fumi_core::zip::ZipArchive;
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("long-note.md");
    // Compressible repeated body ~200KB so deflate size win is unmistakable.
    let para = "这是一段用于验证 deflate 压缩效果的重复文字：清风徐来，水波不兴，开卷有益。";
    let mut md = String::from("# 压缩测试标题\n\n");
    for i in 0..4000 {
        md.push_str(&format!("{} 第{}段。\n\n", para, i));
    }
    std::fs::write(&src, md.as_bytes()).unwrap();
    let cache = d.path().join("cache");
    let built = open_reflow_backing(&src, "md", &cache).expect("convert md");
    assert!(!built.from_cache, "first open converts");
    let raw = built.backing.as_ref();
    assert!(raw.len() < md.len() / 4, "internal EPUB should be compressed: {} vs {}", raw.len(), md.len());
    assert_eq!(&raw[0..4], b"PK\x03\x04");
    assert_eq!(u16::from_le_bytes([raw[8], raw[9]]), 0, "first entry (mimetype) must be stored uncompressed");

    // Validate every zip entry via ZipArchive and confirm chapter text roundtrips.
    let z = ZipArchive::new(raw).expect("zip archive readable");
    let mut saw_deflate = false;
    for entry in z.entries().iter() {
        if entry.method == 8 { saw_deflate = true; }
    }
    assert!(saw_deflate, "expected deflate-compressed content entries");

    let epub = fumi_epub::Epub::open(built.backing.clone()).expect("epub opens");
    let ch0 = epub.read_spine_text(0).expect("read spine 0");
    assert!(ch0.contains("压缩测试标题") || ch0.contains("清风徐来"));

    // Second open hits compressed disk cache via conv3-* filename.
    let built2 = open_reflow_backing(&src, "md", &cache).expect("open cached");
    assert!(built2.from_cache);
    assert_eq!(built2.backing.as_ref().len(), raw.len());
    let converted_dir = cache.join("converted");
    let conv_files: Vec<PathBuf> = std::fs::read_dir(&converted_dir).unwrap()
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.extension().map(|e| e == "epub").unwrap_or(false))
        .collect();
    assert_eq!(conv_files.len(), 1);
    assert!(conv_files[0].file_name().unwrap().to_string_lossy().starts_with("conv3-"));

    // Prune with tiny budget removes the cache epub cleanly.
    let freed = prune_converted_cache(&converted_dir, 1);
    assert!(freed >= raw.len() as u64);
    assert!(!conv_files[0].exists());
}
