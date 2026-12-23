#!/usr/bin/env python3
"""Draws what the installers show: the same moulded lettering and buttons as the app's own welcome.
usage: packaging/installer.py [PREVIEW_DIR]   Needs fonttools, numpy and Pillow.

The colours are those of `Theme::new(&Palette::onboarding(0))` in src/color.rs, and the light is that of the RELIEF
shader in src/gl.rs. Everything is drawn once, at twice its size, and Setup scales it to the screen."""
import io, sys
from math import cos, pi, radians, sin
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont
from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

root = Path(__file__).resolve().parent.parent; K = 2

def lch(l, c, h):
    """OKLab to sRGB between 0 and 1, pulling the colour in until it fits, as Lab::color does."""
    a, b = c * cos(h), c * sin(h)
    for _ in range(13):
        x, y, z = (l + .39633778 * a + .21580376 * b) ** 3, (l - .10556135 * a - .06385417 * b) ** 3, (l - .08948418 * a - 1.2914855 * b) ** 3
        rgb = np.array([4.0767417 * x - 3.3077116 * y + .23096994 * z, -1.268438 * x + 2.6097574 * y - .34131938 * z, -.0041960863 * x - .7034186 * y + 1.7076147 * z])
        if ((rgb >= -.002) & (rgb <= 1.002)).all(): break
        a, b = a * .9, b * .9
    rgb = rgb.clip(0, 1); return np.where(rgb <= .0031308, rgb * 12.92, 1.055 * rgb ** (1 / 2.4) - .055)

H = [radians(d) for d in (236, 222, 250, 212)]; CORAL = .70  # hues of the surface, and of what stands out on it
class Theme:
    def __init__(t, dark):
        t.dark = dark; band = lambda i, dl, dc, ll, lc: lch(dl, dc, H[i]) if dark else lch(ll, lc, H[i])
        t.bg = [band(0, .292, .040, .905, .030), band(1, .306, .052, .892, .044), band(2, .278, .032, .920, .020), band(3, .298, .046, .900, .038)]
        t.text = lch(.972, .011, H[0]) if dark else lch(.225, .025, H[0]); t.text2 = lch(.840, .018, H[0]) if dark else lch(.395, .018, H[0])
        t.accent = lch(.76, .165, CORAL) if dark else lch(.74, .165, CORAL); t.on_accent = lch(.19, .05, CORAL); t.mark = lch(.78, .165, CORAL) if dark else lch(.468, .16, CORAL)
        t.shade, t.shade_a = (lch(.150, .030, H[0]), .62) if dark else (lch(.690, .055, H[0]), .74); t.shine, t.shine_a = (lch(.430, .050, H[0]), .95) if dark else (lch(.998, .004, H[0]), .48)
LIGHT, DARK = Theme(False), Theme(True)

def font(weight, size):
    f = io.BytesIO(); instantiateVariableFont(TTFont(root / "assets/Rubik.ttf"), {"wght": weight}).save(f); f.seek(0); return ImageFont.truetype(f, round(size * K))
FONTS = {}
def rubik(weight, size): return FONTS.setdefault((weight, size), None) or FONTS.__setitem__((weight, size), font(weight, size)) or FONTS[weight, size]
def px(im): return np.asarray(im, np.float32) / 255
def blur(m, r): return px(Image.fromarray((m * 255).round().astype(np.uint8)).filter(ImageFilter.GaussianBlur(r)))
def moved(m, x, y): return np.roll(m, (round(y), round(x)), (0, 1))

def relief(mask, t, depth, ink=None, strength=1.0):
    """A raised shape as a picture that can lie on any part of the surface. The light comes from the top left."""
    e = depth * K; u = .707 * e; wide = blur(mask, e * .62)
    ds = (moved(wide, u, u) * 1.25).clip(0, 1) * t.shade_a * strength; hs = (moved(wide, -u, -u) * 1.25).clip(0, 1) * t.shine_a * strength
    a = hs + ds * (1 - hs); rgb = (t.shine * hs[..., None] + t.shade * (ds * (1 - hs))[..., None]) / np.maximum(a, 1e-4)[..., None]
    step = K * (.7 + .8 * min(depth / 22, 1)) * .707; bev = sum(moved(mask, -j * step, -j * step) - moved(mask, j * step, j * step) for j in range(1, 5)) * .25 * (.15 if t.dark else .16)
    # A shape without a colour of its own is the surface itself, so only its lit and shaded edges are drawn.
    if ink is None: face, fa = np.where(bev[..., None] > 0, 1.0, 0.0), (np.abs(bev) * (1.3 if t.dark else 2.2) + .012).clip(0, 1) * mask
    else: face, fa = (np.asarray(ink) + bev[..., None]).clip(0, 1), mask
    rest = a * (1 - mask); out_a = fa + rest; out = (face * fa[..., None] + rgb * rest[..., None]) / np.maximum(out_a, 1e-4)[..., None]
    return Image.fromarray((np.dstack([out, out_a]).clip(0, 1) * 255).round().astype(np.uint8), "RGBA")

def lettering(words, size, t, ink, depth, pad=26):
    """One line of type standing up from the surface. `pad` leaves room for its shadow."""
    f = rubik(900, size); l, top, r, b = f.getbbox(words); p = round(pad * K); m = Image.new("L", (r - l + 2 * p, b - top + 2 * p)); ImageDraw.Draw(m).text((p - l, p - top), words, 255, f); return relief(px(m), t, depth, ink)
def pill(label, tall, t, solid, pad=14, square=False):
    f = rubik(620, 14 + (tall - 40) * .16); w = f.getlength(label) / K; wide = tall if square else w + tall * .96; W, H_, p = round((wide + 2 * pad) * K), round((tall + 2 * pad) * K), pad * K
    S = 4; m = Image.new("L", (W * S, H_ * S)); ImageDraw.Draw(m).rounded_rectangle([p * S, p * S, W * S - p * S - 1, H_ * S - p * S - 1], tall * K * S / 2, 255); m = m.resize((W, H_), Image.LANCZOS)
    im = relief(px(m), t, tall * .10, t.accent if solid else None); c = tuple((np.array([*(t.on_accent if solid else t.text), 1]) * 255).round().astype(int)); d = Image.new("RGBA", im.size, c[:3] + (0,)); ImageDraw.Draw(d).text((W / 2, H_ / 2), label, c, f, anchor="mm"); im.alpha_composite(d); return im
def surface(w, h, t):
    x, y = np.meshgrid(np.linspace(0, 1, w), np.linspace(0, 1, h)); s = lambda v: v * v * (3 - 2 * v); x, y = s(x)[..., None], s(y)[..., None]
    c = (t.bg[2] * (1 - x) + t.bg[0] * x) * (1 - y) + (t.bg[3] * (1 - x) + t.bg[1] * x) * y; return Image.fromarray((c * 255).round().astype(np.uint8), "RGB")
def groove(w, tall, t, fill=False, pad=10):
    W, H_, p, S = round((w + 2 * pad) * K), round((tall + 2 * pad) * K), pad * K, 4; m = Image.new("L", (W * S, H_ * S)); ImageDraw.Draw(m).rounded_rectangle([p * S, p * S, W * S - p * S - 1, H_ * S - p * S - 1], tall * K * S / 2, 255); m = px(m.resize((W, H_), Image.LANCZOS))
    if fill: return relief(m, t, 1.6, t.accent)
    e = 2.4 * K; d = (1 - blur(m, e * .8)); dark = (moved(d, e, e) * 1.7).clip(0, 1) * m * t.shade_a; light = (moved(d, -e, -e) * 1.7).clip(0, 1) * m * t.shine_a; a = light + dark * (1 - light)
    rgb = (t.shine * light[..., None] + t.shade * (dark * (1 - light))[..., None]) / np.maximum(a, 1e-4)[..., None]; return Image.fromarray((np.dstack([rgb, a]).clip(0, 1) * 255).round().astype(np.uint8), "RGBA")

def text_font(to):
    """Rubik for the running text, cut down to Latin and under a name of its own, so it never stands in for an installed Rubik."""
    f = instantiateVariableFont(TTFont(root / "assets/Rubik.ttf"), {"wght": 500}); s = subset.Subsetter(subset.Options(hinting=False, layout_features=["kern"], name_IDs=[0, 1, 2, 3, 4, 5, 6, 13, 14], notdef_outline=True)); s.populate(unicodes=[*range(0x20, 0x7f), *range(0xa0, 0x180), 0x2013, 0x2014, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2026]); s.subset(f)
    for i, v in ((1, "Nyckel Text"), (2, "Regular"), (3, "Nyckel Text"), (4, "Nyckel Text"), (6, "NyckelText-Regular")): f["name"].setName(v, i, 3, 1, 0x409)
    f["OS/2"].usWeightClass = 400; f["OS/2"].fsSelection = 0x40; f["head"].macStyle = 0; f["head"].modified = f["head"].created; f.recalcTimestamp = False; f.save(to)

def arrow(w, tall, t, pad=24):
    """Points from the app to the Applications folder."""
    S = 4; W, H_, p, u = round((w + 2 * pad) * K), round((tall + 2 * pad) * K), pad * K * S, K * S; m = Image.new("L", (W * S, H_ * S)); d = ImageDraw.Draw(m)
    r = 6 * u; y = H_ * S / 2; x0, x1, h = p + r, W * S - p - r, tall * u / 2 - r; line = [(x0, y), (x1, y)], [(x1 - h, y - h), (x1, y), (x1 - h, y + h)]
    for points in line: d.line(points, 255, 2 * r, joint="curve"); [d.ellipse([a - r, b - r, a + r, b + r], 255) for a, b in points]
    return relief(px(m.resize((W, H_), Image.LANCZOS)), t, 6, t.accent)

def disk(t):
    """The window of the Mac's disk image. Finder puts the two icons on it, where packaging/macos/disk.py says."""
    im = surface(640 * K, 400 * K, t).convert("RGBA"); put = lambda what, x, y, pad: im.alpha_composite(what, (round((x - pad) * K), round((y - pad) * K)))
    put(lettering("Drag it in", 84, t, t.text, 7), 48, 40, 26); a = arrow(116, 52, t); put(a, 320 - 58, 226 - 26, 24)
    ImageDraw.Draw(im).text((48 * K, 356 * K), "Then open Nyckel from Applications.", tuple((t.text * 255).round().astype(int)), rubik(500, 15), anchor="lm"); return im.convert("RGB")

if __name__ == "__main__":
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else root / "packaging/windows/art"; out.mkdir(parents=True, exist_ok=True); mac = out if len(sys.argv) > 1 else root / "packaging/macos"
    im = disk(LIGHT); im.save(mac / "disk@2x.png", optimize=True); im.resize((640, 400), Image.LANCZOS).save(mac / "disk.png", optimize=True)
    text_font(out / "text.ttf")
    for t, n in ((LIGHT, "light"), (DARK, "dark")):
        save = lambda im, name: im.save(out / f"{name}-{n}.png", optimize=True)
        save(surface(700, 440, t), "surface"); save(lettering("Nyckel", 168, t, None, 11, 34), "nyckel")  # as in the app, coral is kept for the one thing to press
        for name, words in (("where", "Where to?"), ("working", "Installing"), ("done", "All set")): save(lettering(words, 110, t, t.text, 8), name)
        for name, label, tall, solid in (("install", "Install", 54, True), ("update", "Update", 54, True), ("open", "Open Nyckel", 54, True), ("choose", "Choose where", 54, False), ("close", "Close", 54, False), ("back", "Back", 54, False), ("browse", "Browse", 40, False)): save(pill(label, tall, t, solid), name)
        save(groove(604, 14, t), "groove"); [save(groove(w, 14, t, True), f"bar{i}") for i, w in enumerate((60, 200, 604))]  # Setup squeezes the next longer one, which hardly shows
