"""Generative cover art for the demo library. Everything here is original and procedural."""
import math, numpy as np, cairo
from PIL import Image, ImageFilter
from scipy.ndimage import gaussian_filter, zoom

S = 1000

def rgb(h):
    h = h.lstrip('#'); return tuple(int(h[i:i+2], 16)/255 for i in (0, 2, 4))

def noise(rng, octaves=4, base=3, size=S):
    out = np.zeros((size, size)); amp = 1; tot = 0
    for o in range(octaves):
        n = base * 2**o + 3
        g = rng.standard_normal((n, n))
        z = zoom(g, (size + 2) / (n - 3 + 1e-9) , order=3) if False else zoom(g, size / (n - 1) * 1.02, order=3)
        out += amp * z[:size, :size]; tot += amp; amp *= .5
    out -= out.min(); return out / out.max()

def ramp(t, cols):
    t = np.clip(t, 0, 1) * (len(cols) - 1); i = np.minimum(t.astype(int), len(cols) - 2); f = (t - i)[..., None]
    c = np.array([rgb(c) for c in cols]); return c[i] * (1 - f) + c[i + 1] * f

def grid():
    y, x = np.mgrid[0:S, 0:S] / S; return x, y

class Ctx:
    def __init__(s, bg):
        s.surf = cairo.ImageSurface(cairo.FORMAT_RGB24, S, S); s.c = cairo.Context(s.surf)
        s.c.set_antialias(cairo.ANTIALIAS_BEST); s.c.set_source_rgb(*rgb(bg)); s.c.paint()
    def arr(s):
        b = np.ndarray((S, S, 4), np.uint8, s.surf.get_data()); return b[..., 2::-1].astype(float) / 255
    def fill(s, h, a=1): s.c.set_source_rgba(*rgb(h), a); s.c.fill()
    def stroke(s, h, w, a=1): s.c.set_source_rgba(*rgb(h), a); s.c.set_line_width(w); s.c.stroke()

def saltwater(r):
    k = Ctx('#0c3b46'); c = k.c
    c.arc(690, 330, 170, 0, 7); k.fill('#ff7a59')
    cols = ['#11505c', '#15697a', '#1c8a96', '#39adad', '#7fcfc2', '#d5ecd9']
    for i, col in enumerate(cols):
        y0 = 380 + i * 105; c.move_to(0, S)
        for x in range(0, S + 5, 5):
            c.line_to(x, y0 + 38 * math.sin(x / (150 - i * 9) + i * 1.3) + 16 * math.sin(x / 61 + i * 2))
        c.line_to(S, S); k.fill(col)
    return k.arr()

def weather(r):
    n = gaussian_filter(noise(r, 3, 3), 12); a = np.ones((S, S, 3)) * rgb('#f1ded0')
    v = n * 17; d = np.abs(v - np.round(v)); gy, gx = np.gradient(v); w = np.hypot(gx, gy) + 1e-6
    line = np.clip(2.4 - d / w, 0, 1)[..., None]
    a = np.where((n > .56)[..., None], np.array(rgb('#e8502a')), a); ink = np.where((n > .56)[..., None], np.array(rgb('#f1ded0')), np.array(rgb('#c33d1c')))
    return a * (1 - line) + ink * line

def botany(r):
    k = Ctx('#0f2418'); c = k.c
    def leaf(x, y, l, ang, col, a):
        c.save(); c.translate(x, y); c.rotate(ang); c.move_to(0, 0)
        c.curve_to(l * .25, -l * .34, l * .75, -l * .28, l, 0); c.curve_to(l * .75, l * .28, l * .25, l * .34, 0, 0); k.fill(col, a)
        c.move_to(0, 0); c.line_to(l * .94, 0); k.stroke('#0f2418', 3)
        for j in range(1, 9):
            t = j / 9 * l; h = l * .2 * math.sin(j / 9 * 3.14); c.move_to(t, 0); c.line_to(t + h * .8, -h); c.move_to(t, 0); c.line_to(t + h * .8, h)
        k.stroke('#0f2418', 2); c.restore()
    cols = ['#1f4d33', '#2f7a4a', '#58a55c', '#a9d86e', '#e4f59a']
    for i in range(5):
        for j in range(11 - i):
            leaf(500, 540, 520 - i * 88, j / (11 - i) * 6.283 + i * .31, cols[i], .96)
    c.arc(500, 540, 40, 0, 7); k.fill('#ff9f5a'); return k.arr()

def orchard(r):
    a = np.ones((S, S, 3)) * rgb('#fbe3df'); x, y = grid()
    for cx, cy, rad, col in [(.36, .4, .29, '#ef4a5b'), (.63, .36, .23, '#f9a03f'), (.56, .65, .27, '#c2255c'), (.27, .72, .15, '#ffb4a8'), (.8, .62, .12, '#7b1e4b')]:
        d = np.hypot(x - cx, y - cy); m = np.clip((rad - d) * S / 1.5, 0, 1)[..., None]
        shade = 1 - .28 * np.clip(d / rad, 0, 1)[..., None] ** 3
        a = a * (1 - m) + a * (np.array(rgb(col)) * .92 + .08) * shade * m
    return a

def kilometre(r):
    k = Ctx('#f3c318'); c = k.c
    for i in range(13):
        s = 1000 * .8 ** i; o = i * 9; c.save(); c.translate(500 + o * 1.6, 500 - o); c.rotate(i * .055)
        c.rectangle(-s / 2, -s / 2, s, s); k.fill('#17161a' if i % 2 else '#f3c318'); c.restore()
    return k.arr()

def dunes(r):
    x, y = grid(); a = ramp(y * 1.5, ['#f7b267', '#f4845f', '#d6455d'])
    d = np.hypot(x - .3, y - .37); m = np.clip((.1 - d) * S, 0, 1)[..., None]; a = a * (1 - m) + np.array(rgb('#fff1cf')) * m
    for i, (p, q) in enumerate([('#d94f4a', '#a4324a'), ('#b3364a', '#6f1f43'), ('#7d2446', '#3d1236'), ('#451539', '#1c0a24')]):
        h = .46 + i * .13 + .07 * np.sin(x * (5 + i) + i * 2.1) + .03 * np.sin(x * 13 + i); m = np.clip((y - h) * S, 0, 1)[..., None]
        t = np.clip((y - h) * 3.2 + .35 * np.sin(x * (5 + i) + i * 2.1 + 1.2), 0, 1); a = a * (1 - m) + ramp(t, [p, q]) * m
    return a

def rooms(r):
    k = Ctx('#f6c9a8'); c = k.c
    for i, col in enumerate(['#204e8a', '#f2efe4', '#3b7fc4', '#f6c9a8', '#17315c', '#ee7d5b', '#f2efe4', '#17315c']):
        w = 860 - i * 104; h = 900 - i * 98; x = 500 - w / 2; top = S - h
        c.new_path(); c.arc(500, top + w / 2, w / 2, math.pi, 0); c.line_to(x + w, S); c.line_to(x, S); c.close_path(); k.fill(col)
    return k.arr()

def copper(r):
    x, y = grid(); ang = np.arctan2(y - .5, x - .5); d = np.hypot(x - .5, y - .5)
    a = ramp(.5 + .5 * np.sin(ang * 2 + d * 9), ['#3a1610', '#8f3f1f', '#d98046', '#ffd6a1'])
    k = Ctx('#000000'); c = k.c
    for i in range(60):
        t = i / 60 * 6.283; r0 = 388 if i % 5 else 350; c.move_to(500 + r0 * math.cos(t), 500 + r0 * math.sin(t)); c.line_to(500 + 420 * math.cos(t), 500 + 420 * math.sin(t))
    k.stroke('#ffffff', 5); c.arc(500, 500, 92, 0, 7); k.fill('#ffffff'); m = k.arr()[..., :1]; return a * (1 - m) + np.array(rgb('#1e0b0a')) * m

def fires(r):
    k = Ctx('#0d1226'); n = noise(r, 3, 3); c = k.c
    for i in range(27):
        for j in range(27):
            x = 45 + i * 35; y = 45 + j * 35; v = n[int(y), int(x)]; rad = max(1.6, (v - .3) * 25)
            c.arc(x, y, rad, 0, 7); k.fill(['#2c3a68', '#7a4a7c', '#ff7043', '#ffc15e', '#fff2c4'][min(4, int(v * 5.2))])
    a = k.arr(); g = np.stack([gaussian_filter(np.where(a[..., 0] > .8, a[..., q], 0), 22) for q in range(3)], -1); return np.clip(a + g * .8, 0, 1)

def umbra(r):
    x, y = grid(); d = np.hypot(x - .5, y - .5); e = np.hypot(x - .535, y - .465)
    glow = np.exp(-np.abs(d - .3) * 11) * (.35 + .65 * np.clip((x - y) * 1.1 + .5, 0, 1)); a = ramp(glow, ['#0b0b0e', '#3b3c44', '#b9bac0', '#ffffff'])
    m = np.clip((.3 - d) * S / 1.5, 0, 1)[..., None]; inner = ramp(np.clip(e * 1.1, 0, 1), ['#050506', '#131318']); return a * (1 - m) + inner * m

def magnetic(r):
    k = Ctx('#e9e7e1'); c = k.c
    for s in (1, -1):
        for i in range(26):
            L = 60 * 1.155 ** i; first = True
            for t in np.linspace(.02, math.pi - .02, 260):
                q = L * math.sin(t) ** 2; X = 500 + s * q * math.sin(t); Y = 500 - q * math.cos(t)
                a = .42; dx, dy = X - 500, Y - 500; px = 500 + dx * math.cos(a) - dy * math.sin(a); py = 500 + dx * math.sin(a) + dy * math.cos(a)
                c.move_to(px, py) if first else c.line_to(px, py); first = False
            k.stroke('#d3272f', 6.5)
    c.arc(500, 500, 46, 0, 7); k.fill('#16181d'); return k.arr()

def exposure(r):
    x, y = grid(); a = ramp(y, ['#0a0e1f', '#171436', '#0a0e1f']); cols = ['#ff3d5a', '#ffb02e', '#fff0d0', '#27b7ff', '#ff6b35', '#7be0ff']
    for i in range(64):
        y0 = .5 + r.normal() * .17; w = abs(r.normal()) * .0045 + .0012; ph = r.random() * 6; b = r.random() * .8 + .25
        yy = y0 + (.09 * np.sin(x * 3 + .6) + (y0 - .5) * x * 1.5) + .004 * np.sin(x * 40 + ph); a = a + np.array(rgb(cols[i % 6])) * (np.exp(-((y - yy) / w) ** 2) * b * (.5 + .5 * np.sin(x * 5 + ph)))[..., None]
    g = np.stack([gaussian_filter(a[..., q], 14) for q in range(3)], -1); return np.clip(a * .8 + g * .6, 0, 1)

def doors(r):
    k = Ctx('#efe9f4'); c = k.c; cols = ['#5b2a86', '#e85d75', '#f2a541', '#2a9d8f', '#264653', '#e76f51', '#9b5de5', '#00a6a6', '#f15bb5', '#3a506b', '#ffbe0b']
    for i, col in enumerate(cols):
        x = 62 + i * 80; h = 400 + 380 * abs(math.sin(i * 1.27 + .5)); c.rectangle(x, 920 - h, 68, h); k.fill(col); c.arc(x + 54, 920 - h * .45, 5.5, 0, 7); k.fill('#efe9f4')
    return k.arr()

def circuitry(r):
    k = Ctx('#0b1d3a'); c = k.c; n = 12; s = S / n
    for i in range(n):
        for j in range(n):
            x, y = i * s, j * s; f = r.random() < .5
            for (cx, cy, a0) in ([(0, 0, 0), (s, s, math.pi)] if f else [(s, 0, math.pi / 2), (0, s, -math.pi / 2)]):
                for rr, col, w in ((s / 2, '#bfe6ff', 20), (s / 2, '#3f86d6', 8)):
                    c.new_path(); c.arc(x + cx, y + cy, rr, a0, a0 + math.pi / 2); k.stroke(col, w)
    return k.arr()

def concrete(r):
    from scipy.spatial import cKDTree
    p = r.random((70, 2)); x, y = grid(); t = cKDTree(p); d, i = t.query(np.stack([x, y], -1).reshape(-1, 2), k=2); i0 = i[:, 0].reshape(S, S); e = (d[:, 1] - d[:, 0]).reshape(S, S)
    v = (r.random(70) * .45 + .3)[i0]; a = np.stack([v, v, v * 1.02], -1); g = np.argsort(np.hypot(p[:, 0] - .58, p[:, 1] - .45))[:4]
    for q, col in zip(g, ['#4fb06d', '#2f8a58', '#8fd18a', '#1f6b4a']): a[i0 == q] = rgb(col)
    a = a * (.82 + .18 * np.clip(e * 14, 0, 1))[..., None]; m = np.clip(e * S / 5, 0, 1)[..., None]; return a * m + np.array(rgb('#1b1c1e')) * (1 - m)

def perihelion(r):
    x, y = grid(); a = ramp(y * .8 + x * .2, ['#1b1035', '#3a1a5e', '#1b1035'])
    k = Ctx('#000000'); c = k.c
    for i in range(7):
        c.save(); c.translate(420, 560); c.rotate(-.5); c.scale(1, .34); c.new_path(); c.arc(0, 0, 260 + i * 92, 0, 7); c.restore(); k.stroke('#ffffff', 2.5, .75 - i * .08)
    a = a + k.arr() * np.array(rgb('#ffb8a0')) * .7; d = np.hypot(x - .42, y - .56) / .21; m = np.clip((1 - d) * .21 * S / 1.5, 0, 1)[..., None]
    lit = np.clip(np.hypot(x - .33, y - .46) / .34, 0, 1); a = a * (1 - m) + ramp(lit, ['#ffe2a8', '#ff8b5e', '#c43a6b', '#3b1150']) * m
    d = np.hypot(x - .8, y - .3); m = np.clip((.034 - d) * S, 0, 1)[..., None]; return a * (1 - m) + np.array(rgb('#9be7e0')) * m

def slowlight(r):
    n1, n2 = noise(r, 3, 3), noise(r, 3, 3); X, Y = np.meshgrid(np.arange(S), np.arange(S)); b = gaussian_filter(noise(r, 4, 3), 3)
    u = np.clip(X + (n1 - .5) * 760, 0, S - 1).astype(int); v = np.clip(Y + (n2 - .5) * 760, 0, S - 1).astype(int); f = gaussian_filter(b[v, u], 2.2); f = (f - f.min()) / np.ptp(f)
    return ramp(.5 + .5 * np.sin(f * 15), ['#06343f', '#0e7c7b', '#56c6a9', '#f7e3a1', '#f4a259'])

def moth(r):
    x, y = grid(); u = np.abs(x - .5); wing = np.sin(u * 13 - y * 3.4) * .5 + np.cos(y * 9 + u * 10) * .5; env = np.exp(-((u - .2) / .19) ** 2 - ((y - .47 - .25 * (u - .2)) / .27) ** 2)
    v = env * (.62 + .38 * wing); n = 62; gx, gy = (x * n) % 1 - .5, (y * n) % 1 - .5; m = np.clip((np.sqrt(np.clip(v, 0, 1)) * .72 - np.hypot(gx, gy)) * S / n / 1.2, 0, 1)[..., None]
    return np.array(rgb('#1a1712')) * (1 - m) + np.array(rgb('#ffd23f')) * m

def harbour(r):
    k = Ctx('#e7dfce'); c = k.c
    def poly(p, col): c.move_to(*p[0]); [c.line_to(*q) for q in p[1:]]; c.close_path(); k.fill(col)
    poly([(0, 640), (1000, 520), (1000, 1000), (0, 1000)], '#1d3557'); poly([(140, 620), (430, 140), (430, 586)], '#e63946'); poly([(460, 582), (460, 230), (720, 551)], '#f4a93b'); poly([(90, 668), (800, 583), (690, 740), (190, 780)], '#101820')
    for i in range(9): c.move_to(0, 800 + i * 24); c.line_to(1000, 690 + i * 34)
    k.stroke('#7fb7be', 4); c.arc(835, 225, 88, 0, 7); k.fill('#457b9d'); return k.arr()

def lanterns(r):
    k = Ctx('#2a0f2e'); c = k.c
    for x, y, s, col in [(270, 330, 1.1, '#ff5d47'), (610, 250, .8, '#ffa23a'), (770, 560, 1.15, '#ff3b5c'), (430, 700, .95, '#ffc857'), (150, 760, .62, '#ff7d4d')]:
        c.move_to(x, 0); c.line_to(x, y - 120 * s); k.stroke('#5c2a57', 4); c.save(); c.translate(x, y); c.scale(100 * s, 130 * s); c.arc(0, 0, 1, 0, 7); c.restore(); k.fill(col)
        for w in (.28, .62):
            c.save(); c.translate(x, y); c.scale(100 * s * w, 130 * s); c.new_path(); c.arc(0, 0, 1, 0, 7); c.restore(); k.stroke('#2a0f2e', 3, .35)
        c.rectangle(x - 42 * s, y - 138 * s, 84 * s, 20 * s); c.rectangle(x - 42 * s, y + 118 * s, 84 * s, 20 * s); k.fill('#160618')
    a = k.arr(); g = np.stack([gaussian_filter(np.where(a[..., 0] > .9, a[..., q], 0), 60) for q in range(3)], -1); return np.clip(a + g * .55, 0, 1)

def save(fn, seed, path):
    r = np.random.default_rng(seed); a = fn(r); a = np.clip(a + r.normal(0, .014, (S, S, 1)), 0, 1)
    Image.fromarray((a * 255).astype(np.uint8)).save(path, quality=93)
