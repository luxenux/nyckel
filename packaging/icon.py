#!/usr/bin/env python3
"""Draws Nyckel's icon and writes every size the packages need.   usage: packaging/icon.py
Needs fonttools, numpy, Pillow and rsvg-convert. The letter is Rubik's own N, pushed back into depth."""
import io, struct, subprocess
from pathlib import Path
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

root = Path(__file__).resolve().parent.parent; out = root / "assets/icons"; out.mkdir(parents=True, exist_ok=True)
font = instantiateVariableFont(TTFont(root / "assets/Rubik.ttf"), {"wght": 900}); glyphs = font.getGlyphSet(); pen = DecomposingRecordingPen(glyphs); glyphs["N"].draw(pen)

def outline(steps=10):
    """The letter as one closed ring of points, curves flattened."""
    pts = []
    for op, a in pen.value:
        if op in ("moveTo", "lineTo"): pts.append(a[0])
        elif op == "qCurveTo":
            p0 = pts[-1]; offs = list(a[:-1]); ends = [((offs[i][0] + offs[i + 1][0]) / 2, (offs[i][1] + offs[i + 1][1]) / 2) for i in range(len(offs) - 1)] + [a[-1]]
            for c, e in zip(offs, ends):
                for k in range(1, steps + 1): t = k / steps; pts.append(tuple((1 - t) ** 2 * p0[i] + 2 * t * (1 - t) * c[i] + t * t * e[i] for i in (0, 1)))
                p0 = e
        elif op == "closePath": return [p for i, p in enumerate(pts) if p != pts[i - 1]]

ring = outline(); xs, ys = [p[0] for p in ring], [p[1] for p in ring]; mid = ((min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2)

def svg(tile, radius, size, depth, edge=True):
    """`tile` is how much of the 1024 px square the tile fills; macOS wants a margin, the others don't."""
    s = size / (max(ys) - min(ys)); a, b = depth; cx, cy = 512 - a / 2, 512 - b / 2
    front = [((x - mid[0]) * s * 1.04 + cx, (mid[1] - y) * s + cy) for x, y in ring]; n = len(front)
    f = lambda pts: "M" + "L".join(f"{x:.1f} {y:.1f}" for x, y in pts) + "Z"
    # Each edge of the letter drags a side wall behind it. Walls that face down catch less light than those that face right.
    walls = {}
    for i in range(n):
        (x0, y0), (x1, y1) = front[i], front[(i + 1) % n]; ex, ey = x1 - x0, y1 - y0
        if ex * b - ey * a <= 0: down = abs(ex) / ((ex * ex + ey * ey) ** .5 or 1); walls.setdefault(round(down * 6), []).append(f([(x0, y0), (x1, y1), (x1 + a, y1 + b), (x0 + a, y0 + b)]))
    shade = lambda k: "#%02x%02x%02x" % tuple(round(p + (q - p) * k / 6) for p, q in zip((0xc4, 0x5a, 0x3d), (0x8e, 0x37, 0x26)))
    back = f([(x + a, y + b) for x, y in front]); sides = "".join(f'<path d="{"".join(d)}" fill="{shade(k)}" stroke="{shade(k)}" stroke-width="2" stroke-linejoin="round"/>' for k, d in sorted(walls.items())); o = (1024 - tile) / 2
    rim = f'<rect x="{o + 5}" y="{o + 5}" width="{tile - 10}" height="{tile - 10}" rx="{radius - 5}" fill="none" stroke="url(#rim)" stroke-width="10"/>' if edge else ""
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">
<defs>
<linearGradient id="tile" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#1f6a6c"/><stop offset=".55" stop-color="#0d4650"/><stop offset="1" stop-color="#0a2f3f"/></linearGradient>
<linearGradient id="rim" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#8fe0d6" stop-opacity=".55"/><stop offset=".45" stop-color="#8fe0d6" stop-opacity="0"/><stop offset="1" stop-color="#04161f" stop-opacity=".5"/></linearGradient>
<linearGradient id="face" x1="0" y1="0" x2=".6" y2="1"><stop offset="0" stop-color="#ffb091"/><stop offset="1" stop-color="#ff8460"/></linearGradient>
</defs>
<rect x="{o}" y="{o}" width="{tile}" height="{tile}" rx="{radius}" fill="url(#tile)"/>{rim}
<path d="{f([(x + a * 1.55, y + b * 1.55) for x, y in front])}" fill="#04161f" fill-opacity=".28"/><path d="{back}" fill="{shade(4)}"/>{sides}<path d="{f(front)}" fill="url(#face)"/>
</svg>
'''

def png(src, px): return subprocess.run(["rsvg-convert", "-w", str(px), "-h", str(px)], input=src.encode(), capture_output=True, check=True).stdout

full = svg(1024 - 32, 232, 560, (66, 78)); small = svg(1024, 220, 690, (70, 82), False); mac = svg(824, 186, 470, (54, 64))
(out / "nyckel.svg").write_text(full)
for px in (16, 24, 32, 48, 64, 128, 256, 512): (out / f"{px}.png").write_bytes(png(small if px <= 32 else full, px))

# Windows: one .ico holding PNGs, which every version since Vista reads.
ico = [(px, png(small if px <= 32 else full, px)) for px in (16, 20, 24, 32, 40, 48, 64, 128, 256)]; at = 6 + 16 * len(ico); head = struct.pack("<HHH", 0, 1, len(ico))
for px, d in ico: head += struct.pack("<BBBBHHII", px % 256, px % 256, 0, 0, 1, 32, len(d), at); at += len(d)
(root / "packaging/windows/nyckel.ico").write_bytes(head + b"".join(d for _, d in ico))
# macOS: the same idea, with Apple's own four-letter names for each size.
icns = b"".join(k + struct.pack(">I", len(d) + 8) + d for k, d in ((k, png(small if px <= 32 else mac, px)) for k, px in ((b"icp4", 16), (b"icp5", 32), (b"ic11", 32), (b"ic12", 64), (b"ic07", 128), (b"ic13", 256), (b"ic08", 256), (b"ic14", 512), (b"ic09", 512), (b"ic10", 1024))))
(root / "packaging/macos/nyckel.icns").write_bytes(b"icns" + struct.pack(">I", len(icns) + 8) + icns)
