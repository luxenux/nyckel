#!/usr/bin/env python3
"""Draws Nyckel's logo and writes every size the packages need.   usage: packaging/icon.py [PREVIEW_DIR]
"Ny" on a raised box, tilted, like a key standing up from the board. The letters are Rubik's own, pushed back into depth.
Needs fonttools, Pillow and rsvg-convert."""
import struct, subprocess, sys
from math import cos, pi, sin
from pathlib import Path
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

root = Path(__file__).resolve().parent.parent; font = instantiateVariableFont(TTFont(root / "assets/Rubik.ttf"), {"wght": 900}); glyphs = font.getGlyphSet()

def outline(name, dx=0, steps=10):
    """A letter as closed rings of points, curves flattened, y pointing down."""
    pen = DecomposingRecordingPen(glyphs); glyphs[name].draw(pen); rings, pts = [], []
    for op, a in pen.value:
        if op == "moveTo": pts = [a[0]]
        elif op == "lineTo": pts.append(a[0])
        elif op == "qCurveTo":
            p0 = pts[-1]; offs = list(a[:-1]); ends = [((offs[i][0] + offs[i + 1][0]) / 2, (offs[i][1] + offs[i + 1][1]) / 2) for i in range(len(offs) - 1)] + [a[-1]]
            for c, e in zip(offs, ends):
                for k in range(1, steps + 1): t = k / steps; pts.append(tuple((1 - t) ** 2 * p0[i] + 2 * t * (1 - t) * c[i] + t * t * e[i] for i in (0, 1)))
                p0 = e
        elif op == "closePath": rings.append([(x + dx, -y) for i, (x, y) in enumerate(pts) if (x, y) != pts[i - 1]])
    return rings
def bounds(rings): xs, ys = [x for r in rings for x, _ in r], [y for r in rings for _, y in r]; return min(xs), min(ys), max(xs), max(ys)
def box(cx, cy, size, radius, steps=16):
    h = size / 2 - radius; return [[(cx + sx * h + radius * cos(a), cy + sy * h + radius * sin(a)) for q, (sx, sy) in enumerate(((1, 1), (-1, 1), (-1, -1), (1, -1))) for a in ((q + k / steps) * pi / 2 for k in range(steps + 1))]]
def word(cx, cy, width, gap=-18):
    n = outline("N"); y = outline("y", bounds(n)[2] + gap - bounds(outline("y"))[0]); a = n + y; x0, y0, x1, y1 = bounds(a); s = width / (x1 - x0)
    return [[((x - (x0 + x1) / 2) * s + cx, (y - (y0 + y1) / 2) * s + cy) for x, y in r] for r in a]

TILT = 15 * pi / 180  # clockwise. The light stays put, so shapes turn before they get their depth.
def turn(rings, cx, cy): c, s = cos(TILT), sin(TILT); return [[(cx + (x - cx) * c - (y - cy) * s, cy + (x - cx) * s + (y - cy) * c) for x, y in r] for r in rings]
path = lambda rings, dx=0, dy=0: "".join("M" + "L".join(f"{x + dx:.1f} {y + dy:.1f}" for x, y in r) + "Z" for r in rings)
def solid(rings, depth, face, right, below):
    """A shape with depth. Walls facing down catch less light than walls facing right."""
    a, b = depth; walls = {}; tone = lambda k: "#%02x%02x%02x" % tuple(round(p + (q - p) * k / 32) for p, q in zip(right, below))
    for r in rings:
        way = sum(p[0] * q[1] - q[0] * p[1] for p, q in zip(r, r[1:] + r[:1]))
        for (x0, y0), (x1, y1) in zip(r, r[1:] + r[:1]):
            ex, ey = x1 - x0, y1 - y0
            if (ey * a - ex * b) * way > 0: walls.setdefault(round(32 * abs(ex) / ((ex * ex + ey * ey) ** .5 or 1)), []).append(path([[(x0, y0), (x1, y1), (x1 + a, y1 + b), (x0 + a, y0 + b)]]))
    return f'<path d="{path(rings, a, b)}" fill="{tone(24)}"/>' + "".join(f'<path d="{"".join(d)}" fill="{tone(k)}" stroke="{tone(k)}" stroke-width="1.5" stroke-linejoin="round"/>' for k, d in sorted(walls.items())) + f'<path d="{path(rings)}" fill="{face}"/>'
def soft(cx, cy, size, radius, spread, dark, n=14):
    """A blurred shadow out of stacked see-through boxes, because not every launcher can draw a real blur."""
    return "".join(f'<path d="{path(turn(box(cx, cy, size + spread * (1 - 2 * i / (n - 1)), max(radius + spread * (.5 - i / (n - 1)), 1)), cx, cy))}" fill="#021017" fill-opacity="{dark / n:.4f}"/>' for i in range(n))

DEFS = '''<defs>
<linearGradient id="board" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#15505a"/><stop offset="1" stop-color="#08222f"/></linearGradient>
<linearGradient id="key" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#2f8a88"/><stop offset=".6" stop-color="#17626a"/><stop offset="1" stop-color="#114c5a"/></linearGradient>
<linearGradient id="rim" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#a8f0e6" stop-opacity=".75"/><stop offset=".5" stop-color="#a8f0e6" stop-opacity=".06"/><stop offset="1" stop-color="#a8f0e6" stop-opacity=".16"/></linearGradient>
<linearGradient id="edge" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#8fe0d6" stop-opacity=".4"/><stop offset=".45" stop-color="#8fe0d6" stop-opacity="0"/></linearGradient>
<linearGradient id="ink" x1="0" y1="0" x2=".5" y2="1"><stop offset="0" stop-color="#ffb799"/><stop offset="1" stop-color="#ff8560"/></linearGradient>
</defs>'''
def svg(tile, board=True, scale=1.0):
    """`tile` is how much of the 1024 px square is filled; macOS wants a margin, the others don't. Tiny sizes drop the board and show only the key."""
    k = tile / 1024; g = lambda v: v * k; c = 512
    if board:
        a, b = g(48), g(58); size = g(692); x, y = c - a / 2, c - b / 2; rad = g(160); la, lb = g(27), g(33); lw = g(540)
        base = f'<path d="{path(box(c, c, tile, g(228)))}" fill="url(#board)"/><path d="{path(box(c, c, tile - g(8), g(224)))}" fill="none" stroke="url(#edge)" stroke-width="{g(8):.1f}"/>' + soft(x + a * 1.5, y + b * 1.6, size, rad, g(130), .6)
    else:
        a, b = g(34), g(66); size = g(828); x, y = c - a / 2, c - b / 2; rad = g(178); la, lb = g(26), g(38); lw = size * .82; base = ""
    key = solid(turn(box(x, y, size, rad), x, y), (a, b), "url(#key)", (0x12, 0x4a, 0x55), (0x07, 0x2a, 0x36)); w = g(9)
    rim = f'<path d="{path(turn(box(x, y, size - w, rad - w / 2), x, y))}" fill="none" stroke="url(#rim)" stroke-width="{w:.1f}"/>'
    letters = turn(word(x - la / 2, y - lb / 2 + g(6), lw), x, y); shade = f'<path d="{path(letters, la * 1.7, lb * 1.7)}" fill="#04161f" fill-opacity=".26"/>'
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">\n{DEFS}\n{base}{key}{rim}{shade}{solid(letters, (la, lb), "url(#ink)", (0xc9, 0x5c, 0x3e), (0x93, 0x39, 0x27))}\n</svg>\n'
def bar():
    """The letters by themselves, for the Mac's menu bar, which only looks at the shape."""
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 878" width="1024" height="878"><path d="{path(turn(word(512, 445, 900), 512, 439))}"/></svg>'
def png(src, px): return subprocess.run(["rsvg-convert", "-w", str(px), "-h", str(px)], input=src.encode(), capture_output=True, check=True).stdout

full, small, mac = svg(1000), svg(1024, False), svg(824); pick = lambda px, big: small if px <= 32 else big
if len(sys.argv) > 1:
    d = Path(sys.argv[1]); d.mkdir(parents=True, exist_ok=True); [(d / f"{px}.png").write_bytes(png(pick(px, full), px)) for px in (16, 24, 32, 48, 64, 128, 512)]; (d / "mac.png").write_bytes(png(mac, 512)); (d / "full.svg").write_text(full); sys.exit()
out = root / "assets/icons"; out.mkdir(parents=True, exist_ok=True); (out / "nyckel.svg").write_text(full)
for px in (16, 24, 32, 48, 64, 128, 256, 512): (out / f"{px}.png").write_bytes(png(pick(px, full), px))
(out / "menubar.png").write_bytes(subprocess.run(["rsvg-convert", "-w", "42", "-h", "36"], input=bar().encode(), capture_output=True, check=True).stdout)
# Windows: one .ico holding PNGs, which every version since Vista reads.
ico = [(px, png(pick(px, full), px)) for px in (16, 20, 24, 32, 40, 48, 64, 128, 256)]; at = 6 + 16 * len(ico); head = struct.pack("<HHH", 0, 1, len(ico))
for px, d in ico: head += struct.pack("<BBBBHHII", px % 256, px % 256, 0, 0, 1, 32, len(d), at); at += len(d)
(root / "packaging/windows/nyckel.ico").write_bytes(head + b"".join(d for _, d in ico))
# macOS: the same idea, with Apple's own four-letter names for each size.
icns = b"".join(k + struct.pack(">I", len(d) + 8) + d for k, d in ((k, png(pick(px, mac), px)) for k, px in ((b"icp4", 16), (b"icp5", 32), (b"ic11", 32), (b"ic12", 64), (b"ic07", 128), (b"ic13", 256), (b"ic08", 256), (b"ic14", 512), (b"ic09", 512), (b"ic10", 1024))))
(root / "packaging/macos/nyckel.icns").write_bytes(b"icns" + struct.pack(">I", len(icns) + 8) + icns)
