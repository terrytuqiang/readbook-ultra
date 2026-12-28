#!/usr/bin/env python3
"""Generate deterministic EPUB, DOCX, GBK TXT, Markdown and multi-page PDF test samples (stdlib only)."""
import os, sys, zipfile, zlib, struct

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/rb-ultra-samples"
os.makedirs(OUT, exist_ok=True)

def make_png(w, h, title_band=True):
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
    raw = bytearray()
    for y in range(h):
        raw.append(0)
        row = bytearray()
        for x in range(w):
            if y < 54:
                r, g, b = (178, 105, 48) if x < w * 0.7 else (42, 92, 82)
            elif 70 < y < 76 and 30 < x < w - 30:
                r, g, b = (190, 140, 90)
            else:
                shade = int(250 - (y / h) * 22)
                r, g, b = (shade, max(0, shade - 4), max(0, shade - 14))
            row.extend((r, g, b))
        raw.extend(row)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(bytes(raw), 6)) + chunk(b"IEND", b"")
    return png

cover_png = make_png(600, 800)
illus_png = make_png(640, 360)

chapters = []
toc_items = []
chap_titles = [
    ("序章 灯下读书", "light", 0),
    ("第一卷 风起青云", "vol1", 0),
    ("第一章 山间初遇", "ch1", 1),
    ("第二章 竹林听雨", "ch2", 1),
    ("第三章 古城灯火", "ch3", 1),
    ("第二卷 云深不知处", "vol2", 0),
    ("第四章 江上明月", "ch4", 1),
    ("第五章 归途与星光", "ch5", 1),
]
for idx, (title, anchor, level) in enumerate(chap_titles):
    paras = []
    for p in range(16):
        if idx == 2 and p == 1:
            paras.append(f'<p>这里埋下一个用于书内搜索的特殊词：青云令。少年站在山门前，回望来时的青石小路，心中一片澄明。<sup><a epub:type="noteref" role="doc-noteref" href="ch{idx+1:02d}.xhtml#fn{idx}">[1]</a></sup></p>')
        else:
            paras.append(f"<p>第 {p+1} 段：暮色从远山缓缓漫上来，松风穿过庭院，书页上的字迹在灯下显得格外安静。读书最难得的是心无旁骛，一页翻过，时光也跟着慢了下来。</p>")
    if idx == 1:
        paras.append(f'<div style="text-align:center;margin:1em 0"><img src="../images/illus.png" alt="山水插图" style="max-width:80%"/></div>')
    note = f'<aside epub:type="footnote" id="fn{idx}"><p>[1] 这是第 {idx} 章的测试脚注：点击正文角标应弹出气泡，而不是跳转离开当前页。</p></aside>'
    body = f"<h1>{title}</h1>" + "\n".join(paras) + note
    fn = f"OEBPS/text/ch{idx+1:02d}.xhtml"
    html = f'<?xml version="1.0" encoding="utf-8"?>\n<!DOCTYPE html><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><meta charset="utf-8"/><title>{title}</title><link rel="stylesheet" type="text/css" href="../styles/book.css"/></head><body>{body}</body></html>'
    chapters.append((fn, html))
    toc_items.append((level, title, f"text/ch{idx+1:02d}.xhtml", anchor))

opf_items = "\n".join(
    f'<item id="c{i}" href="text/ch{i+1:02d}.xhtml" media-type="application/xhtml+xml"/>' for i in range(len(chapters))
)
opf_spine = "\n".join(f'<itemref idref="c{i}"/>' for i in range(len(chapters)))
opf = f'''<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="uid">urn:uuid:rb-ultra-demo-2026</dc:identifier>
    <dc:title>青云夜读（测试书）</dc:title>
    <dc:creator>ReadBook Ultra 样例作者</dc:creator>
    <dc:language>zh-CN</dc:language>
    <meta property="dcterms:modified">2026-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="cover" href="images/cover.png" media-type="image/png" properties="cover-image"/>
    <item id="illus" href="images/illus.png" media-type="image/png"/>
    <item id="css" href="styles/book.css" media-type="text/css"/>
    {opf_items}
  </manifest>
  <spine>
    {opf_spine}
  </spine>
</package>'''

nav_lis = []
for level, title, href, _a in toc_items:
    nav_lis.append(f'<li style="margin-left:{level*20}px"><a href="{href}">{title}</a></li>')
nav = f'''<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><meta charset="utf-8"/><title>目录</title></head>
<body><nav epub:type="toc"><h1>目录</h1><ol>{"".join(nav_lis)}</ol></nav></body></html>'''

container = '''<?xml version="1.0" encoding="utf-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>'''
css = "body{margin:0}p{margin:0 0 .8em 0}h1{color:#333;text-align:center;margin:1em 0}aside{margin-top:2em;border-top:1px solid #ccc;font-size:.85em}"

epub_path = os.path.join(OUT, "样例小说_青云夜读.epub")
with zipfile.ZipFile(epub_path, "w") as z:
    z.writestr("mimetype", "application/epub+zip", compress_type=zipfile.ZIP_STORED)
    z.writestr("META-INF/container.xml", container, compress_type=zipfile.ZIP_DEFLATED)
    z.writestr("OEBPS/content.opf", opf, compress_type=zipfile.ZIP_DEFLATED)
    z.writestr("OEBPS/nav.xhtml", nav, compress_type=zipfile.ZIP_DEFLATED)
    z.writestr("OEBPS/styles/book.css", css, compress_type=zipfile.ZIP_DEFLATED)
    z.writestr("OEBPS/images/cover.png", cover_png, compress_type=zipfile.ZIP_STORED)
    z.writestr("OEBPS/images/illus.png", illus_png, compress_type=zipfile.ZIP_STORED)
    for fn, html in chapters:
        z.writestr(fn, html, compress_type=zipfile.ZIP_DEFLATED)
with zipfile.ZipFile(epub_path) as z:
    assert z.testzip() is None, "EPUB CRC check failed"

# DOCX minimal with headings, runs, table, footnote-ish paragraph
docx_path = os.path.join(OUT, "样例文档_山河手册.docx")
content_types = '''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/></Types>'''
rels = '''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>'''
core = '''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>山河手册（DOCX 样例）</dc:title><dc:creator>ReadBook Ultra</dc:creator></cp:coreProperties>'''
styles = '''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/></w:style><w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/></w:style></w:styles>'''

def wp(text, style=None, bold=False):
    ppr = f'<w:pPr><w:pStyle w:val="{style}"/></w:pPr>' if style else ''
    rpr = '<w:rPr><w:b/></w:rPr>' if bold else ''
    return f'<w:p>{ppr}<w:r>{rpr}<w:t xml:space="preserve">{text}</w:t></w:r></w:p>'

body_parts = [wp("山河手册", "Title")]
for h in range(1, 5):
    body_parts.append(wp(f"第{h}章 地理与山川（第{h}篇）", "Heading1"))
    for s in range(2):
        body_parts.append(wp(f"{h}.{s+1} 风土概览", "Heading2"))
        for k in range(6):
            body_parts.append(wp(f"这是 DOCX 测试正文第 {h}-{s}-{k+1} 段。<w:raw>占位".replace("<w:raw>占位", "") + "山川壮丽，江河奔流，排版测试文字保持清晰稳定。", bold=(k == 0)))
    rows = "".join("<w:tr>" + "".join(f'<w:tc><w:p><w:r><w:t>项目 {r}-{c}</w:t></w:r></w:p></w:tc>' for c in range(3)) + "</w:tr>" for r in range(3))
    body_parts.append(f'<w:tbl>{rows}</w:tbl>')
doc_xml = f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{"".join(body_parts)}<w:sectPr/></w:body></w:document>'''
with zipfile.ZipFile(docx_path, "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("[Content_Types].xml", content_types)
    z.writestr("_rels/.rels", rels)
    z.writestr("docProps/core.xml", core)
    z.writestr("word/_rels/document.xml.rels", '''<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="s1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>''')
    z.writestr("word/styles.xml", styles)
    z.writestr("word/document.xml", doc_xml)
with zipfile.ZipFile(docx_path) as z:
    assert z.testzip() is None

# GB18030 TXT
txt_gb = os.path.join(OUT, "编码测试_GBK小说.txt")
txt_content = "编码测试小说标题\n作者：测试者\n\n" + "\n\n".join(
    f"第{cn}章 章节标题{cn}\n\n" + ("\n".join(f"　　这是 GBK 编码测试小说的第 {i} 段。青山隐隐水迢迢，秋尽江南草未凋。" for i in range(12)))
    for cn in ["一", "二", "三", "四", "五"]
)
with open(txt_gb, "wb") as f:
    f.write(txt_content.encode("gb18030"))

# Markdown (.md) with local relative image, GFM tables/task lists/code and two chapters
md_img_dir = os.path.join(OUT, "md_assets")
os.makedirs(md_img_dir, exist_ok=True)
with open(os.path.join(md_img_dir, "sample_illus.png"), "wb") as f:
    f.write(illus_png)
md_path = os.path.join(OUT, "Markdown阅读演示.md")
md_text = chr(10).join([
    "---",
    "title: Markdown 阅读演示手册",
    "author: ReadBook Ultra 样例作者",
    "lang: zh-CN",
    "---",
    "",
    "# 第一章 基础语法与排版",
    "",
    "这是一段 **加粗文字**、*斜体*、~~删除线~~ 与 `行内代码` 的混排测试。支持脚注[^1]与[外部链接](https://example.com)。",
    "",
    "[^1]: 这是 Markdown 脚注测试内容。",
    "",
    "### 任务清单",
    "",
    "- [x] 支持 CommonMark 与 GFM",
    "- [ ] 拖拽本地图片与引用",
    "",
    "### 本地插图（自动内嵌）",
    "",
    "![本地演示插图](md_assets/sample_illus.png)",
    "",
    "> 本地相对图片会被打包进文档内部离线显示，不依赖外部网络。",
    "",
    "```rust",
    "fn main() {",
    '    println!("Hello, ReadBook Ultra 1.0.3!");',
    "}",
    "```",
    "",
    "# 第二章 表格与分章目录",
    "",
    "| 格式 | 扩展名 | 说明 |",
    "| --- | --- | --- |",
    "| Markdown | .md / .markdown | 原生支持 GFM |",
    "| 电子书 | .epub | 流式排版 |",
    "",
    "## 小节：侧边栏目录跳转",
    "",
    "点击左侧目录中的任意标题，应能跳转到对应锚点位置。",
    "",
])
with open(md_path, "w", encoding="utf-8", newline="\n") as f:
    f.write(md_text)

# Minimal 5-page PDF with Helvetica
pdf_path = os.path.join(OUT, "ReadBook_Ultra_5pages.pdf")
objs = []
def add_obj(s):
    objs.append(s)
    return len(objs)
add_obj("<< /Type /Catalog /Pages 2 0 R >>")
kids = " ".join(f"{4+i*2} 0 R" for i in range(5))
add_obj(f"<< /Type /Pages /Kids [{kids}] /Count 5 >>")
add_obj("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>")
for i in range(5):
    pno = add_obj("")  # placeholder page obj id
    stream = f"BT /F1 28 Tf 72 720 Td (ReadBook Ultra - PDF Page {i+1}) Tj /F1 16 Tf 0 -50 Td (Fast native PDFKit rendering and page turn test.) Tj 0 -30 Td (Page number {i+1} of 5.) Tj ET".encode("ascii")
    cid = add_obj(f"<< /Length {len(stream)} >>\nstream\n".encode("latin1") + stream + b"\nendstream")
    objs[pno - 1] = f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {cid} 0 R >>"
out = bytearray(b"%PDF-1.4\n")
offsets = [0]
for idx, body in enumerate(objs, 1):
    offsets.append(len(out))
    b = body.encode("latin1") if isinstance(body, str) else body
    out.extend(f"{idx} 0 obj\n".encode("ascii") + b + b"\nendobj\n")
xref_pos = len(out)
out.extend(f"xref\n0 {len(objs)+1}\n0000000000 65535 f \n".encode("ascii"))
for off in offsets[1:]:
    out.extend(f"{off:010d} 00000 n \n".encode("ascii"))
out.extend(f"trailer\n<< /Size {len(objs)+1} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n".encode("ascii"))
open(pdf_path, "wb").write(out)

print("Generated samples in", OUT)
for f in sorted(os.listdir(OUT)):
    print(" ", f, os.path.getsize(os.path.join(OUT, f)))
