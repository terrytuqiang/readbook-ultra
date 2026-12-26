#!/usr/bin/env python3
"""Generate ReadBook Ultra macOS icon set (pure Python + sips + iconutil, no Pillow needed)."""
import math, os, struct, subprocess, zlib

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..'))
ICONS = os.path.join(ROOT, 'src-tauri', 'icons')
os.makedirs(ICONS, exist_ok=True)
S = 2048
buf = bytearray(S * S * 3)

def lerp(a, b, t):
    return tuple(int(round(a[i] + (b[i]-a[i])*t)) for i in range(3))

# Deep pine-teal vertical gradient with subtle radial warmth
for y in range(S):
    t = y / (S - 1)
    base = lerp((30, 62, 57), (22, 43, 40), t)
    y0 = y * S * 3
    row = bytes(base) * S
    buf[y0:y0+S*3] = row

def fill_poly(points, color):
    ys = [p[1] for p in points]
    y_start = max(0, int(math.floor(min(ys))))
    y_end = min(S - 1, int(math.ceil(max(ys))))
    n = len(points)
    cb = bytes(color)
    for y in range(y_start, y_end + 1):
        sy = y + 0.5
        xs = []
        for i in range(n):
            x1, y1 = points[i]
            x2, y2 = points[(i + 1) % n]
            if (y1 <= sy < y2) or (y2 <= sy < y1):
                xs.append(x1 + (sy - y1) * (x2 - x1) / (y2 - y1))
        xs.sort()
        for k in range(0, len(xs) - 1, 2):
            a = max(0, int(math.ceil(xs[k] - 0.5)))
            b = min(S - 1, int(math.floor(xs[k+1] - 0.5)))
            if b >= a:
                off = (y * S + a) * 3
                buf[off:off+(b-a+1)*3] = cb * (b - a + 1)

# Apple squircle-ish rounded rectangle (superellipse n=4.6) as outer alpha mask via per-row spans
R_OUT = 96
N = 4.8
half = S / 2
for y in range(S):
    ny = (y + 0.5 - half) / half
    ay = abs(ny)
    if ay >= 1: continue
    nx = (1 - ay ** N) ** (1 / N)
    x0 = int(round(half - nx * half))
    x1 = int(round(half + nx * half))
    off = (y * S + x0) * 3
    # fill outside with transparent black? Better write alpha PNG later; for base mark alpha separately
    # Store outside as white for now, track in alpha mask below
pass

# Build RGBA directly for clean rounded corners
rgba = bytearray(S * S * 4)
for y in range(S):
    ny = (y + 0.5 - half) / half
    ay = abs(ny)
    if ay >= 1:
        continue
    nx = (1 - ay ** N) ** (1 / N)
    x0 = int(round(half - nx * half))
    x1 = int(round(half + nx * half))
    t = y / (S - 1)
    col = lerp((38, 79, 72), (21, 44, 40), t)
    # subtle highlight band on upper left
    pos = 0
    for x in range(x0, x1):
        edge = min(x - x0, x1 - 1 - x)
        if edge < 5:
            cc = lerp(col, (120, 165, 150), 0.25)
        else:
            cc = col
        idx = (y * S + x) * 4
        rgba[idx:idx+4] = bytes((cc[0], cc[1], cc[2], 255))

# Rebind fill_poly to write onto RGBA only inside squircle
def inside_sq(x, y):
    ny = abs((y - half) / half)
    nx = abs((x - half) / half)
    return (nx ** N + ny ** N) <= 1.0

def draw_poly(points, color):
    ys = [p[1] for p in points]
    y_start = max(0, int(math.floor(min(ys))))
    y_end = min(S - 1, int(math.ceil(max(ys))))
    n = len(points)
    cb = bytes((color[0], color[1], color[2], 255))
    for y in range(y_start, y_end + 1):
        sy = y + 0.5
        xs = []
        for i in range(n):
            x1, y1 = points[i]
            x2, y2 = points[(i + 1) % n]
            if (y1 <= sy < y2) or (y2 <= sy < y1):
                xs.append(x1 + (sy - y1) * (x2 - x1) / (y2 - y1))
        xs.sort()
        for k in range(0, len(xs) - 1, 2):
            a = max(0, int(math.ceil(xs[k] - 0.5)))
            b = min(S - 1, int(math.floor(xs[k+1] - 0.5)))
            for x in range(a, b + 1):
                if inside_sq(x + 0.5, y + 0.5):
                    idx = (y * S + x) * 4
                    rgba[idx:idx+4] = cb

def arc_pts(cx, cy, rx, ry, a0, a1, steps=28):
    return [(cx + rx*math.cos(a0+(a1-a0)*i/steps), cy + ry*math.sin(a0+(a1-a0)*i/steps)) for i in range(steps+1)]

# Soft drop shadow under book
shadow = []
shadow += arc_pts(512, 1170, 470, 70, math.pi*0.05, math.pi*0.95)
draw_poly([(360,1060),(1688,1060),(1770,1230),(280,1230)], (14, 30, 27))

# Back cover dark warm leather
left_cover = [(238, 660)] + arc_pts(420, 640, 180, 70, math.pi*1.08, math.pi*1.9) + [(992, 710), (992, 1500)] + arc_pts(420, 1430, 570, 100, 0.1, math.pi*0.92) + [(238, 1370)]
# Cleaner geometric open book polygons with curved spine
def bezier(p0, p1, p2, p3, steps=24):
    pts=[]
    for i in range(steps+1):
        t=i/steps; u=1-t
        pts.append((u**3*p0[0]+3*u*u*t*p1[0]+3*u*t*t*p2[0]+t**3*p3[0], u**3*p0[1]+3*u*u*t*p1[1]+3*u*t*t*p2[1]+t**3*p3[1]))
    return pts

cover = bezier((250,700),(450,585),(740,600),(1024,720)) + [(1774,700)][1:] + bezier((1024,720),(1308,600),(1598,585),(1798,700))[1:] + bezier((1798,700),(1804,1080),(1790,1370),(1780,1420)) + bezier((1780,1420),(1520,1330),(1260,1350),(1024,1490))[::-1][::-1] 
# Build explicit clean book cover outline
cover = (bezier((250,700),(480,585),(790,600),(1024,730),24)
         + bezier((1024,730),(1258,600),(1568,585),(1798,700),24)[1:]
         + [(1784,1430)]
         + bezier((1784,1430),(1530,1340),(1260,1360),(1024,1495),24)[1:]
         + bezier((1024,1495),(788,1360),(518,1340),(264,1430),24)[1:]
         + [(250,700)])
draw_poly(cover, (196, 112, 50))

pages = (bezier((290,670),(500,565),(795,580),(1024,708),24)
         + bezier((1024,708),(1253,580),(1548,565),(1758,670),24)[1:]
         + bezier((1758,670),(1752,1010),(1744,1300),(1738,1378),18)[1:]
         + bezier((1738,1378),(1510,1295),(1252,1315),(1024,1448),24)[1:]
         + bezier((1024,1448),(796,1315),(538,1295),(310,1378),24)[1:]
         + [(290,670)])
draw_poly(pages, (250, 244, 230))

# Page inner soft tone near spine
draw_poly(bezier((985,710),(996,1020),(998,1290),(1024,1448),16)+[(1024,708)], (228, 216, 194))
draw_poly(bezier((1063,710),(1052,1020),(1050,1290),(1024,1448),16)+[(1024,708)], (236, 226, 206))

# Text lines on left and right pages (subtle warm grey)
ink = (156, 148, 134)
for i in range(11):
    yy = 730 + i * 52
    # follow page slope
    off = int((yy - 700) * -0.06)
    w = 460 if i % 4 != 3 else 330
    draw_poly([(390, yy + off + 18), (390 + w, yy + off - 6), (390 + w, yy + off + 10), (390, yy + off + 34)], ink)
    x2 = 1658 - w
    draw_poly([(x2, yy + off - 6), (1658, yy + off + 18), (1658, yy + off + 34), (x2, yy + off + 10)], ink)

# Amber bookmark ribbon rising from top of book
ribbon = [(1090, 560), (1210, 548), (1210, 1120), (1150, 1072), (1090, 1120)]
draw_poly(ribbon, (214, 116, 46))
ribbon_hi = [(1090, 560), (1124, 556), (1124, 1104), (1090, 1120)]
draw_poly(ribbon_hi, (235, 150, 74))

# Write PNG RGBA
raw = bytearray()
stride = S * 4
for y in range(S):
    raw.append(0)
    raw.extend(rgba[y*stride:(y+1)*stride])
def chunk(tag, data):
    return struct.pack('>I', len(data)) + tag + data + struct.pack('>I', zlib.crc32(tag + data) & 0xffffffff)
png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', S, S, 8, 6, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(bytes(raw), 6)) + chunk(b'IEND', b'')
master = os.path.join(ICONS, 'icon-master.png')
open(master, 'wb').write(png)
iconset = os.path.join(ICONS, 'icon.iconset')
os.makedirs(iconset, exist_ok=True)
sizes = [(16,1),(16,2),(32,1),(32,2),(128,1),(128,2),(256,1),(256,2),(512,1),(512,2)]
for base, scale in sizes:
    px = base * scale
    name = f'icon_{base}x{base}.png' if scale == 1 else f'icon_{base}x{base}@{scale}x.png'
    out = os.path.join(iconset, name)
    subprocess.run(['sips', '-z', str(px), str(px), master, '--out', out], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
subprocess.run(['iconutil', '-c', 'icns', iconset, '-o', os.path.join(ICONS, 'icon.icns')], check=True)
subprocess.run(['sips', '-z', '1024', '1024', master, '--out', os.path.join(ICONS, 'icon.png')], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
subprocess.run(['sips', '-z', '32', '32', master, '--out', os.path.join(ICONS, '32x32.png')], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
subprocess.run(['sips', '-z', '128', '128', master, '--out', os.path.join(ICONS, '128x128.png')], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
subprocess.run(['sips', '-z', '256', '256', master, '--out', os.path.join(ICONS, '128x128@2x.png')], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
import shutil
shutil.rmtree(iconset)
os.remove(master)
print('Generated icons:', sorted(os.listdir(ICONS)))
