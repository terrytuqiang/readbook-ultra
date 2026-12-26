#!/usr/bin/env python3
"""Generate original copyright-free demo EPUBs and a vector PDF for README screenshots."""
import math, os, sys, zipfile, zlib, struct

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/rb-ultra-showcase-books"
os.makedirs(OUT, exist_ok=True)
W, H = 480, 680

class Canvas:
    def __init__(self, w=W, h=H, bg=(245, 242, 235)):
        self.w, self.h = w, h
        self.buf = bytearray(w * h * 3)
        for y in range(h):
            for x in range(w):
                i = (y * w + x) * 3
                self.buf[i:i+3] = bytes(bg)

    def rect(self, x0, y0, x1, y1, col):
        x0, x1 = max(0, int(x0)), min(self.w, int(x1))
        y0, y1 = max(0, int(y0)), min(self.h, int(y1))
        if x1 <= x0 or y1 <= y0: return
        row = bytes(col) * (x1 - x0)
        for y in range(y0, y1):
            i = (y * self.w + x0) * 3
            self.buf[i:i + len(row)] = row

    def circle(self, cx, cy, r, col):
        cx, cy, r = int(cx), int(cy), int(r)
        r2 = r * r
        for y in range(max(0, cy - r), min(self.h, cy + r + 1)):
            dy = y - cy
            span = int(math.sqrt(max(0, r2 - dy * dy)))
            x0, x1 = max(0, cx - span), min(self.w, cx + span)
            if x1 > x0:
                i = (y * self.w + x0) * 3
                self.buf[i:i + (x1 - x0) * 3] = bytes(col) * (x1 - x0)

    def ring(self, cx, cy, r_outer, r_inner, col):
        self.circle(cx, cy, r_outer, col)
        self.circle(cx, cy, r_inner, self._sample_bg(cx, cy, r_outer + 5))

    def _sample_bg(self, cx, cy, r):
        # sample gradient by calling polygon frame helper; unused where ring uses explicit bg
        return (0, 0, 0)

    def ring_color(self, cx, cy, r_outer, r_inner, col, bg_col):
        self.circle(cx, cy, r_outer, col)
        self.circle(cx, cy, r_inner, bg_col)

    def poly(self, pts, col):
        ys = [p[1] for p in pts]
        y_start, y_end = max(0, int(min(ys))), min(self.h - 1, int(max(ys)) + 1)
        n = len(pts)
        for y in range(y_start, y_end + 1):
            xs = []
            for i in range(n):
                x1, y1 = pts[i]
                x2, y2 = pts[(i + 1) % n]
                if (y1 <= y < y2) or (y2 <= y < y1):
                    t = (y - y1) / (y2 - y1)
                    xs.append(x1 + t * (x2 - x1))
            xs.sort()
            for k in range(0, len(xs) - 1, 2):
                xa, xb = max(0, int(xs[k] + 0.5)), min(self.w, int(xs[k + 1] + 0.5))
                if xb > xa:
                    i = (y * self.w + xa) * 3
                    self.buf[i:i + (xb - xa) * 3] = bytes(col) * (xb - xa)

    def vgrad(self, top, bottom):
        for y in range(self.h):
            t = y / max(1, self.h - 1)
            col = tuple(int(top[c] * (1 - t) + bottom[c] * t) for c in range(3))
            self.rect(0, y, self.w, y + 1, col)

    def png(self):
        raw = bytearray()
        for y in range(self.h):
            raw.append(0)
            raw.extend(self.buf[y * self.w * 3:(y + 1) * self.w * 3])
        def chunk(tag, data):
            return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        return (b"\x89PNG\r\n\x1a\n" +
                chunk(b"IHDR", struct.pack(">IIBBBBB", self.w, self.h, 8, 2, 0, 0, 0)) +
                chunk(b"IDAT", zlib.compress(bytes(raw), 6)) + chunk(b"IEND", b""))

def cover_art(kind):
    if kind == 0:  # 松风书简
        c = Canvas(bg=(36, 82, 72))
        c.vgrad((42, 98, 84), (26, 62, 56))
        c.circle(345, 150, 62, (238, 220, 178))
        for off, col in [(0, (22, 52, 46)), (26, (30, 68, 59)), (54, (18, 46, 41))]:
            for x in [90 + off, 170 + off]:
                c.poly([(x, 580), (x + 42, 260 - off), (x + 84, 580)], col)
        c.rect(34, 34, 446, 646, (0,0,0)) if False else None
        c.poly([(34, 34), (46, 34), (46, 646), (34, 646)], (218, 181, 118))
        return c
    if kind == 1:  # 纸上星河
        c = Canvas()
        c.vgrad((22, 34, 66), (58, 46, 96))
        for i in range(60):
            x = (i * 97 + 53) % 440 + 20
            y = (i * 151 + 71) % 600 + 40
            r = 2 if i % 4 else 4
            c.circle(x, y, r, (242, 218, 150) if i % 3 else (235, 240, 255))
        c.ring_color(240, 330, 165, 155, (226, 178, 92), (44, 44, 88))
        c.circle(240, 330, 98, (236, 224, 198))
        c.circle(210, 300, 16, (214, 198, 170))
        c.circle(270, 352, 12, (214, 198, 170))
        return c
    if kind == 2:  # 青瓷手记
        c = Canvas(bg=(176, 206, 196))
        for r, col in [(195, (148, 186, 174)), (165, (190, 216, 207)), (135, (136, 178, 165)), (104, (198, 222, 213)), (70, (120, 164, 150)), (36, (210, 229, 221))]:
            c.circle(240, 330, r, col)
        c.rect(0, 610, W, 616, (166, 126, 74))
        c.rect(0, 622, W, 624, (166, 126, 74))
        return c
    if kind == 3:  # 海岛慢邮
        c = Canvas(bg=(226, 196, 158))
        c.circle(120, 130, 54, (242, 164, 92))
        for j, col in enumerate([(62, 122, 132), (48, 102, 114), (34, 82, 96)]):
            pts = [(0, 380 + j * 62)]
            for x in range(0, W + 20, 20):
                pts.append((x, 370 + j * 62 + int(18 * math.sin((x / 70.0) + j))))
            pts += [(W, H), (0, H)]
            c.poly(pts, col)
        c.poly([(270, 360), (290, 360), (296, 220), (264, 220)], (248, 244, 232))
        c.rect(256, 202, 304, 222, (182, 72, 56))
        c.poly([(264, 222), (292, 212), (110, 170), (110, 254)], (250, 224, 158))
        return c
    if kind == 4:  # 雨夜咖啡馆
        c = Canvas()
        c.vgrad((64, 42, 34), (34, 24, 22))
        for i in range(24):
            x = (i * 61 + 20) % W
            c.rect(x, 30, x + 3, 150, (110, 82, 66))
        c.circle(240, 360, 132, (222, 168, 102))
        c.circle(240, 360, 104, (74, 44, 30))
        c.circle(240, 360, 96, (46, 28, 22))
        c.ring_color(362, 360, 38, 20, (222, 168, 102), (60, 40, 32))
        c.rect(120, 492, 360, 504, (214, 160, 98))
        return c
    if kind == 5:  # 云端漫步
        c = Canvas()
        c.vgrad((120, 180, 222), (220, 236, 246))
        c.poly([(0, 520), (130, 360), (260, 520), (380, 400), (480, 540), (480, 680), (0, 680)], (86, 126, 160))
        c.poly([(0, 580), (180, 440), (340, 580), (480, 490), (480, 680), (0, 680)], (62, 100, 132))
        for cx, cy, s in [(110, 200, 1.0), (330, 140, 0.85)]:
            c.circle(cx, cy, int(46 * s), (252, 253, 255))
            c.circle(cx + int(48 * s), cy - int(12 * s), int(56 * s), (252, 253, 255))
            c.circle(cx + int(100 * s), cy + int(4 * s), int(42 * s), (252, 253, 255))
            c.rect(cx - int(40 * s), cy, cx + int(140 * s), cy + int(42 * s), (252, 253, 255))
        return c
    if kind == 6:  # 墨色山河
        c = Canvas(bg=(242, 237, 226))
        c.poly([(0, 480), (95, 260), (180, 390), (290, 210), (410, 380), (480, 300), (480, 680), (0, 680)], (120, 122, 118))
        c.poly([(0, 560), (120, 390), (250, 480), (370, 330), (480, 470), (480, 680), (0, 680)], (66, 68, 66))
        c.poly([(0, 620), (150, 510), (300, 585), (430, 500), (480, 560), (480, 680), (0, 680)], (32, 34, 34))
        c.rect(392, 76, 434, 118, (178, 52, 42))
        c.circle(120, 120, 44, (230, 220, 198))
        return c
    # 冬日信件
    c = Canvas()
    c.vgrad((128, 36, 52), (90, 24, 38))
    c.poly([(90, 210), (390, 210), (390, 420), (90, 420)], (246, 236, 216))
    c.poly([(90, 210), (240, 322), (390, 210), (376, 210), (240, 304), (104, 210)], (214, 184, 140))
    c.poly([(90, 420), (205, 314), (240, 338), (275, 314), (390, 420)], (232, 218, 194))
    for i in range(12):
        a = i * math.pi / 6
        x, y = 240 + int(128 * math.cos(a)), 124 + int(54 * math.sin(a)) + 230
        if y > 450: continue
    for cx, cy in [(84, 84), (398, 90), (74, 540), (404, 548), (240, 530)]:
        c.poly([(cx, cy - 14), (cx + 10, cy), (cx, cy + 14), (cx - 10, cy)], (236, 206, 140))
    return c

books_meta = [
    ("松风书简", "林澈", "山间隐居手记"),
    ("纸上星河", "沈星河", "夜航与天文随笔"),
    ("青瓷手记", "顾青", "器物与生活之美"),
    ("海岛慢邮", "陆远", "岛屿书信与远方"),
    ("雨夜咖啡馆", "苏晚", "都市短篇集"),
    ("云端漫步", "周云", "气象与飞行故事"),
    ("墨色山河", "陈墨", "古画里的山水"),
    ("冬日信件", "白露", "十二封未寄出的信"),
]

sentences = [
    "清晨推开木窗，薄雾正从山谷里缓缓退去，远处的松林像被水洗过一样清亮。",
    "我把热水注进粗陶杯里，看白汽慢慢升起来，一天的安静就从这一刻开始。",
    "旧木桌上摊着半页没写完的字，墨香混着窗外泥土的气息，时间仿佛也慢了下来。",
    "风翻过屋后的竹梢，发出细碎的声响，像有人在很远的地方轻轻翻动书页。",
    "午后阳光斜斜落在地板上，灰尘在光柱里浮动，连最普通的事物都有了温柔的轮廓。",
    "走下山坡的时候遇见一位老人，他笑着指了指天边的云，说今天适合慢慢走路。",
    "夜里点上灯，窗外的世界安静下来，只剩下笔尖划过纸面的沙沙声陪伴着思绪。",
    "很多时候我们寻找的答案并不在远方，而在愿意停下来认真看一眼的日常里。",
]

def make_epub(title, author, subtitle, idx):
    cover_png = cover_art(idx).png()
    chapters = []
    for c in range(5):
        paras = []
        for p in range(12):
            s = sentences[(p + c + idx) % len(sentences)]
            paras.append(f"<p>{s}第 {c+1} 章第 {p+1} 节，「{title}」里写下这些字句，是为了纪念那些在忙碌中依然愿意抬头看天的人。生活未必总有壮阔的波澜，更多时候，它只是杯中的温度、窗前的光影，和一本翻开的书。</p>")
        if c == 1:
            paras.insert(2, f'<p style="text-align:center;color:#8a6a3b">—— {subtitle} · 插图页 ——</p>')
        fn = f"OEBPS/text/ch{c+1}.xhtml"
        html = f'<?xml version="1.0" encoding="utf-8"?><!DOCTYPE html><html xmlns="http://www.w3.org/1999/xhtml"><head><meta charset="utf-8"/><title>第{c+1}章</title></head><body><h1>第 {c+1} 章 {subtitle.split("与")[0]}记</h1>{"".join(paras)}</body></html>'
        chapters.append((fn, html))
    items = "\n".join(f'<item id="c{i}" href="text/ch{i+1}.xhtml" media-type="application/xhtml+xml"/>' for i in range(5))
    spine = "\n".join(f'<itemref idref="c{i}"/>' for i in range(5))
    nav_lis = "".join(f'<li><a href="text/ch{i+1}.xhtml">第 {i+1} 章 {subtitle}</a></li>' for i in range(5))
    opf = f'''<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="uid">urn:uuid:rb-demo-{idx+1:04d}</dc:identifier><dc:title>{title}</dc:title><dc:creator>{author}</dc:creator><dc:language>zh-CN</dc:language><meta property="dcterms:modified">2026-01-01T00:00:00Z</meta></metadata>
<manifest><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="cover" href="cover.png" media-type="image/png" properties="cover-image"/>{items}</manifest>
<spine>{spine}</spine></package>'''
    nav = f'<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>目录</title></head><body><ol>{nav_lis}</ol></body></html>'
    container = '<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>'
    path = os.path.join(OUT, f"{title}.epub")
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("mimetype", "application/epub+zip", compress_type=zipfile.ZIP_STORED)
        z.writestr("META-INF/container.xml", container, compress_type=zipfile.ZIP_DEFLATED)
        z.writestr("OEBPS/content.opf", opf, compress_type=zipfile.ZIP_DEFLATED)
        z.writestr("OEBPS/nav.xhtml", nav, compress_type=zipfile.ZIP_DEFLATED)
        z.writestr("OEBPS/cover.png", cover_png, compress_type=zipfile.ZIP_STORED)
        for fn, html in chapters:
            z.writestr(fn, html, compress_type=zipfile.ZIP_DEFLATED)
    with zipfile.ZipFile(path) as z:
        assert z.testzip() is None

for i, (t, a, s) in enumerate(books_meta):
    make_epub(t, a, s, i)

# Vector PDF: 10 pages with colored bars and text
objs = []
def add(b):
    objs.append(b)
    return len(objs)
add("<< /Type /Catalog /Pages 2 0 R >>")
kids = " ".join(f"{4+i*2} 0 R" for i in range(10))
add(f"<< /Type /Pages /Kids [{kids}] /Count 10 >>")
add("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>")
for i in range(10):
    pno = add(b"")
    ops = [f"0.10 0.34 0.30 rg 0 650 612 142 re f", f"0.85 0.56 0.25 rg 0 642 612 8 re f"]
    if i == 0:
        ops += ["0.96 0.94 0.88 rg 110 230 392 330 re f", "0.18 0.20 0.24 rg 160 450 290 10 re f", "0.55 0.58 0.62 rg 160 420 240 6 re f", "0.55 0.58 0.62 rg 160 404 260 6 re f"]
    stream = ("\n".join(ops) + f"\nBT 1 1 1 rg /F1 30 Tf 50 708 Td (ReadBook Ultra PDF Layout {i+1}) Tj /F1 13 Tf 0 -24 Td (Native PDFKit rendering - vector shapes and crisp fonts) Tj ET\nBT 0.16 0.17 0.20 rg /F1 16 Tf 150 500 Td (Page {i+1} of 10) Tj /F1 12 Tf 0 -34 Td (Single page / Spread / Continuous scroll - Zoom - Rotate - Outline) Tj ET").encode("ascii")
    cid = add(f"<< /Length {len(stream)} >>\nstream\n".encode("latin1") + stream + b"\nendstream")
    objs[pno - 1] = f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {cid} 0 R >>"
out = bytearray(b"%PDF-1.4\n")
offsets = [0]
for idx, body in enumerate(objs, 1):
    offsets.append(len(out))
    b = body.encode("latin1") if isinstance(body, str) else body
    out.extend(f"{idx} 0 obj\n".encode("ascii") + b + b"\nendobj\n")
xp = len(out)
out.extend(f"xref\n0 {len(objs)+1}\n0000000000 65535 f \n".encode("ascii"))
for off in offsets[1:]:
    out.extend(f"{off:010d} 00000 n \n".encode("ascii"))
out.extend(f"trailer\n<< /Size {len(objs)+1} /Root 1 0 R >>\nstartxref\n{xp}\n%%EOF\n".encode("ascii"))
open(os.path.join(OUT, "ReadBook_PDF_Layout_Guide.pdf"), "wb").write(out)
print("Generated clean demo showcase books in", OUT)
