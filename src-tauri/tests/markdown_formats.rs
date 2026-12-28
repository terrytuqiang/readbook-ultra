use readbook_ultra_lib::formats::{
    detect_format, is_supported_ext, open_reflow_backing, probe_for_library,
};
use readbook_ultra_lib::util::clean_section_html;

const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

#[test]
fn markdown_and_markdown_ext_are_supported() {
    assert!(is_supported_ext("md"));
    assert!(is_supported_ext("markdown"));
    assert_eq!(detect_format(std::path::Path::new("guide.markdown"), b"# Hi\n"), "md");
    assert_eq!(detect_format(std::path::Path::new("notes.md"), b"# Hi\n"), "md");
}

#[test]
fn markdown_end_to_end_probe_convert_sanitize_and_embedded_images() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::fs::write(root.join("assets/fig.png"), TINY_PNG).unwrap();
    let md_path = root.join("study-notes.md");
    let md = [
        "---",
        "title: Rust 阅读指南",
        "author: 测试作者",
        "---",
        "",
        "# 入门",
        "",
        "这是 **Markdown** 正文，含代码 `let a = 1;`。",
        "",
        "- [x] 已学会基础",
        "- [ ] 继续练习",
        "",
        "| 特性 | 状态 |",
        "| --- | --- |",
        "| GFM 表格 | 支持 |",
        "",
        "![示意图](assets/fig.png)",
        "",
        "<script>window.evil = true;</script>",
        "",
        "# 进阶",
        "",
        "第二章内容，独立成章方便跳转。",
    ]
    .join("\n");
    std::fs::write(&md_path, md.as_bytes()).unwrap();

    let probe = probe_for_library(&md_path, "md", None).expect("probe md");
    assert_eq!(probe.format, "md");
    assert_eq!(probe.title, "Rust 阅读指南");
    assert_eq!(probe.author, "测试作者");

    let cache = root.join("cache");
    let built = open_reflow_backing(&md_path, "md", &cache).expect("convert md to epub");
    let book = fumi_epub::Epub::open(built.backing).expect("open converted epub");
    assert!(book.package.spine.len() >= 2, "two H1 sections become two spine chapters");

    let raw0 = book.read_spine_text(0).expect("read spine 0");
    let cleaned = clean_section_html(&raw0, "md-section-0.xhtml", "testsid", |_| None);
    assert!(!cleaned.body_html.to_ascii_lowercase().contains("<script"), "script stripped");
    assert!(cleaned.body_html.contains("<strong>Markdown</strong>"));
    assert!(cleaned.body_html.contains("☑") && cleaned.body_html.contains("☐"));
    assert!(cleaned.body_html.contains("<table>"));
    assert!(
        cleaned.body_html.contains("/res/testsid/md-images/img-1.png"),
        "relative embedded image should be rewritten to session rbres URL: {}",
        cleaned.body_html
    );

    let img_bytes = book.read("md-images/img-1.png").expect("embedded image readable");
    assert_eq!(img_bytes.as_ref(), TINY_PNG);

    let raw1 = book.read_spine_text(1).expect("read spine 1");
    assert!(raw1.contains("第二章内容"));
}
#[test]
fn markdown_open_reflow_session_toc_and_sections() {
    let dir = tempfile::tempdir().unwrap();
    let md = "# 第一章 中文\n\n这是一段中文正文，测试字符边界。\n\n## 小节\n\n更多内容。\n\n# 第二章\n\n下一章正文。\n";
    let p = dir.path().join("session-test.md");
    std::fs::write(&p, md).unwrap();
    let prog = readbook_ultra_lib::session::ProgressInfo {
        section_index: 0, char_offset: 0, page_index: 0, percent: 0.0, locator_json: String::new(),
    };
    let (book, _) = readbook_ultra_lib::session::OpenBook::open_reflow(
        "s-md".into(), 1, p.to_string_lossy().into_owned(), &p, "md", String::new(), prog.clone(), &dir.path().join("c"),
    ).unwrap();
    let info = book.build_info(prog);
    assert_eq!(info.format, "md");
    assert_eq!(info.sections.len(), 2, "two H1 chapters split into two session sections");
    assert_eq!(info.toc.len(), 2);
    assert_eq!(info.toc[0].label, "第一章 中文");
    assert_eq!(info.toc[1].label, "第二章");
    assert_eq!(info.toc[0].children.len(), 1, "H2 nested under H1 in sidebar TOC");
    assert_eq!(info.toc[0].children[0].label, "小节");
    let s0 = book.get_section(0).unwrap();
    assert!(s0.body_html.contains("<h1"), "h1 rendered");
    assert!(s0.plain_text.contains("中文正文"));
    let s1 = book.get_section(1).unwrap();
    assert!(s1.plain_text.contains("下一章正文"));

    // Re-open with the same cache dir to exercise persistent converted-EPUB cache path.
    let prog2 = readbook_ultra_lib::session::ProgressInfo {
        section_index: 0, char_offset: 0, page_index: 0, percent: 0.0, locator_json: String::new(),
    };
    let (book2, _) = readbook_ultra_lib::session::OpenBook::open_reflow(
        "s-md-2".into(), 1, p.to_string_lossy().into_owned(), &p, "md", String::new(), prog2.clone(), &dir.path().join("c"),
    ).unwrap();
    let info2 = book2.build_info(prog2);
    assert_eq!(info2.sections.len(), 2);
    let p2_text = book2.get_section(1).unwrap().plain_text;
    assert!(p2_text.contains("第二章") && p2_text.contains("下一章正文"));
}
