"""The ad's soundtrack, made from sines and noise. 120 beats a minute, D Dorian, 74 seconds. Writes score.wav."""
import numpy as np, sys, os
from scipy.signal import fftconvolve, butter, sosfilt, sosfiltfilt
from scipy.io import wavfile
SR, LEN = 48000, 74.0; N = int(SR * LEN); rng = np.random.default_rng(7); BEAT = .5
stem = lambda: np.zeros((N + SR * 4, 2)); drums, bass, pad, lead, pluck, fx = (stem() for _ in range(6)); wet = stem()
hz = lambda m: 440 * 2 ** ((m - 69) / 12); db = lambda x: 10 ** (x / 20); noise = lambda n: rng.standard_normal(n)
OFF = 0. # added to every time from here on, so later sections keep their own
def put(s, t, x, g=1., pan=0., send=0.):
    t += OFF
    if x.ndim == 1: a = (pan + 1) * np.pi / 4; x = np.stack([x * np.cos(a), x * np.sin(a)], 1) * 1.414
    i = int(round(t * SR)); 
    if i < 0: x = x[-i:]; i = 0
    n = min(len(x), len(s) - i); s[i:i + n] += x[:n] * g
    if send: wet[i:i + n] += x[:n] * g * send
def filt(x, lo=None, hi=None, order=2):
    if lo: x = sosfilt(butter(order, lo, 'high', fs=SR, output='sos'), x, axis=0)
    if hi: x = sosfilt(butter(order, hi, 'low', fs=SR, output='sos'), x, axis=0)
    return x
def sweep(x, f0, f1, q=1.2, curve=1.):
    """Band of noise that moves from f0 to f1: a chain of short overlapping filtered pieces."""
    n = len(x); hop = 1024; out = np.zeros(n + 4096); w = np.hanning(2 * hop)
    for i in range(0, n - 1, hop):
        k = (i / n) ** curve; f = f0 * (f1 / f0) ** k; seg = np.zeros(2 * hop); p = x[max(0, i - 0):i + 2 * hop]; seg[:len(p)] = p; F = np.fft.rfft(seg * w); fr = np.fft.rfftfreq(2 * hop, 1 / SR); F *= np.exp(-(np.log2(np.maximum(fr, 1) / f) * q) ** 2); out[i:i + 2 * hop] += np.fft.irfft(F)
    return out[:n]
# ---- instruments ----------------------------------------------------------------------------------------
BODY = [(290, .45, 1.), (520, .35, .8), (980, .4, .9), (1700, .4, .55), (2900, .5, .6)]
body = lambda f: .10 + sum(g * np.exp(-(np.log2(f / c) / w) ** 2) for c, w, g in BODY)
def bow(m, d, vel=1., vib=1., att=.05, scoop=.35, bright=1.):
    """A bowed string: harmonics through a wooden body, a scoop into the note, late vibrato, a little rosin."""
    n = int((d + .16) * SR); t = np.arange(n) / SR; out = np.zeros((n, 2)); e = np.minimum(1, t / att) ** 1.4 * np.minimum(1, np.maximum(0, d + .16 - t) / .16) ** 1.5 * (.82 + .18 * np.sin(np.pi * np.minimum(1, t / max(d, .1))))
    for c, (det, ph) in enumerate([(-3.5, 0.), (3.5, .7)]):
        cents = det - scoop * 100 * np.exp(-t / .022) + vib * 13 * np.sin(2 * np.pi * 5.6 * t + ph) * np.clip((t - .16) / .25, 0, 1); f = hz(m) * 2 ** (cents / 1200); phase = 2 * np.pi * np.cumsum(f) / SR; y = np.zeros(n)
        for k in range(1, 48):
            fk = hz(m) * k
            if fk > 11000: break
            y += np.sin(k * phase + k * k * .37) * body(fk) / k ** (.92 / bright) * (1 + .12 * np.sin(2 * np.pi * (3.1 + .37 * k) * t + k))
        r = filt(noise(n), 1800, 7000) * (.5 + .5 * np.sin(phase)) * (.035 + .10 * np.exp(-t / .03)); out[:, c] = y * .32 + r
    return out * e[:, None] * vel
def key(m, d=1.4, vel=1., hard=1.):
    """A key going down: a wooden knock and a short, round note."""
    n = int(d * SR); t = np.arange(n) / SR; f = hz(m); y = sum(a * np.sin(2 * np.pi * f * r * t) * np.exp(-t * k) for r, a, k in [(1, 1, 3.6), (2.0, .34, 6), (3.01, .16, 9), (4.02, .10 * hard, 15), (6.8, .07 * hard, 30)]); kn = filt(noise(n), 700, 4200) * np.exp(-t / .006) * .5 * hard + np.sin(2 * np.pi * 190 * t) * np.exp(-t / .018) * .5
    return (y * np.minimum(1, t / .002) + kn) * vel * np.minimum(1, (d - t) / .05)
def saw(f, n, ph=0., top=9000):
    t = np.arange(n) / SR; y = np.zeros(n); k = 1
    while f * k < top and k < 60: y += np.sin(2 * np.pi * f * k * t + ph * k) / k; k += 1
    return y * .6
def chord(ms, d, cut=1400, att=.5, rel=.8, vel=1.):
    n = int((d + rel) * SR); t = np.arange(n) / SR; o = np.zeros((n, 2))
    for i, m in enumerate(ms):
        for j, det in enumerate((-7, 0, 6)): a = saw(hz(m) * 2 ** (det / 1200), n, rng.uniform(0, 6), cut * 3); pn = (j - 1) * .75; o[:, 0] += a * (1 - pn) / 2; o[:, 1] += a * (1 + pn) / 2
    return filt(o, 130, cut) * (np.minimum(1, t / att) * np.minimum(1, (d + rel - t) / rel))[:, None] * vel / len(ms) ** .5 * .5
def low(m, d, vel=1., grit=.25, rel=.05):
    n = int((d + rel) * SR); t = np.arange(n) / SR; y = np.sin(2 * np.pi * hz(m) * t) + .32 * np.sin(4 * np.pi * hz(m) * t) + grit * filt(saw(hz(m), n, 0, 2400), None, 900); return np.tanh(y * 1.1) * np.minimum(1, t / .006) * np.minimum(1, (d + rel - t) / rel) ** 1.5 * vel
def kick(vel=1., deep=48, d=.42):
    n = int(d * SR); t = np.arange(n) / SR; f = deep + 105 * np.exp(-t / .028) + 260 * np.exp(-t / .006); return (np.sin(2 * np.pi * np.cumsum(f) / SR) * np.exp(-t / (d * .36)) + filt(noise(n), 2500, 9000) * np.exp(-t / .003) * .25) * vel * np.minimum(1, (d - t) / .03)
def clap(vel=1.):
    n = int(.34 * SR); t = np.arange(n) / SR; e = sum(np.where(t >= o, np.exp(-(t - o) / .007), 0) for o in (0, .011, .021)) * .55 + np.where(t >= .028, np.exp(-(t - .028) / .075), 0); x = np.stack([filt(noise(n), 900, 7500) for _ in 'LR'], 1); return (x * .55 + filt(noise(n), 900, 7500)[:, None] * .5) * e[:, None] * vel * .5 + (np.sin(2 * np.pi * 195 * t) * np.exp(-t / .05) * .3 * vel)[:, None]
def hat(vel=1., d=.045): n = int(max(.09, d * 5) * SR); t = np.arange(n) / SR; return filt(noise(n), 7200, 15000) * np.exp(-t / d) * vel * .35
def stomp(vel=1.): n = int(.6 * SR); t = np.arange(n) / SR; return (np.sin(2 * np.pi * np.cumsum(62 + 70 * np.exp(-t / .03)) / SR) * np.exp(-t / .13) + filt(noise(n), 90, 700) * np.exp(-t / .05) * .8) * vel
def boom(vel=1., d=2.6): n = int(d * SR); t = np.arange(n) / SR; x = np.sin(2 * np.pi * np.cumsum(38 + 60 * np.exp(-t / .07)) / SR) * np.exp(-t / (d * .24)); y = np.stack([sweep(noise(n), 2600, 160) for _ in 'LR'], 1) * np.exp(-t / .28)[:, None] * 2.2; return (np.tanh(x * 1.5)[:, None] + y) * vel * np.minimum(1, (d - t) / .3)[:, None]
def whoosh(d, f0, f1, vel=1., peak=.8): n = int(d * SR); t = np.arange(n) / n; e = np.where(t < peak, (t / peak) ** 2.4, np.maximum(0, (1 - t) / (1 - peak)) ** 1.5); a = sweep(noise(n), f0, f1); b = sweep(noise(n), f0, f1); pn = np.linspace(-.8, .8, n); return np.stack([a * (1 - pn) / 2 + b * .3, a * (1 + pn) / 2 + b * .3], 1) * e[:, None] * vel * 3
def riser(d, m, vel=1.): n = int(d * SR); t = np.arange(n) / SR; k = t / d; f = hz(m) * 2 ** (k ** 1.6); ph = 2 * np.pi * np.cumsum(f) / SR; y = sum(np.sin(ph * h + h) / h for h in range(1, 9)) * .3; return np.stack([y + sweep(noise(n), 500, 7000) * 2, y + sweep(noise(n), 500, 7000) * 2], 1) * (k ** 2.2 * np.minimum(1, (d - t) / .012))[:, None] * vel
tock = lambda vel=1., f=1500: (lambda n: (np.sin(2 * np.pi * f * np.arange(n) / SR) * np.exp(-np.arange(n) / SR / .006) + filt(noise(n), 1500, 6000) * np.exp(-np.arange(n) / SR / .003) * .6) * vel)(int(.06 * SR))
def press(vel=1.): n = int(.5 * SR); t = np.arange(n) / SR; return (np.sin(2 * np.pi * np.cumsum(70 + 50 * np.exp(-t / .02)) / SR) * np.exp(-t / .09) + filt(noise(n), 250, 1800) * np.exp(-t / .018) * .7) * vel
# ---- the piece --------------------------------------------------------------------------------------------
CH = {'Dm': [50, 57, 62, 65, 69], 'F': [53, 57, 60, 65, 69], 'C': [48, 55, 60, 64, 67], 'G': [55, 59, 62, 67, 71], 'Bb': [46, 53, 58, 62, 65], 'D': [50, 57, 62, 66, 69], 'D5': [50, 57, 62, 69]}
ROOT = {'Dm': 38, 'F': 41, 'C': 36, 'G': 43, 'Bb': 34, 'D': 38, 'D5': 38}
def groove(t0, t1, root, k=1., hats=True, claps=True, roll=False):
    b = int(round((t1 - t0) / BEAT))
    for i in range(b):
        t = t0 + i * BEAT; put(drums, t, kick(.95 * k)); kicks.append((t, k))
        if claps and i % 2: put(drums, t, clap(.62), send=.10)
        if hats:
            for j, v in enumerate((.35, .22, .7, .25)): put(drums, t + j * .125 + (.012 if j % 2 else 0), hat(v * .75, .05 if j == 2 else .025), pan=.3 if j % 2 else -.15)
        if roll and i % 4 == 3: put(drums, t + .375, stomp(.4))
        for j, v in ((0, .0), (1, .75), (2, 1.), (3, .7)):
            if v: put(bass, t + j * .125, low(root + (12 if j == 3 and i % 2 else 0), .115, v * .55))
class Times(list):
    def append(self, x): super().append((x[0] + OFF, x[1]))
kicks = Times(); HOOK = {'Dm': [(0, .75, 74), (.75, .25, 76), (1, .5, 77), (1.5, .5, 76), (2, .75, 74), (2.75, .25, 72), (3, 1, 69)], 'F': [(0, .75, 72), (.75, .25, 74), (1, .5, 76), (1.5, .5, 77), (2, 1, 81), (3, .5, 79), (3.5, .5, 77)], 'C': [(0, .75, 76), (.75, .25, 77), (1, .5, 79), (1.5, .5, 76), (2, 1, 72), (3, .5, 74), (3.5, .5, 76)], 'G': [(0, 1, 74), (1, .5, 71), (1.5, .5, 74), (2, 1, 79), (3, 1, 81)]}
def hook(t, c, vel=.5, up=0, send=.28):
    for b, d, m in HOOK[c]: put(lead, t + b * BEAT, bow(m + up, d * BEAT * .96, vel, att=.028 if d < .6 else .045), send=send)
def pads(t, d, c, vel=.35, cut=1500, att=.25): put(pad, t, chord(CH[c], d, cut, att, .5, vel), send=.25)
def arp(t0, t1, c, vel=.22, step=.125):
    ms = [m + 12 for m in CH[c]]; pat = [0, 2, 4, 3, 1, 3, 4, 2]
    for i in range(int(round((t1 - t0) / step))): put(pluck, t0 + i * step, key(ms[pat[i % 8] % len(ms)], .5, vel * (1 if i % 4 == 0 else .7), .6), pan=(-.45, .45)[i % 2], send=.22)
hit = lambda t, v=1., d=2.6: (put(fx, t, boom(.75 * v, d), send=.12), kicks.append((t, 1.)))

# 0 to 6: the sheet, the six keys, the line
put(pad, 0, chord([38, 50, 57], 5.2, 500, 2.2, .8, .55), send=.4); put(fx, .1, whoosh(1.0, 200, 1500, .16, .85), send=.4)
for i, m in enumerate([62, 65, 69, 72, 76, 81]): t = 1 + i * .25; put(pluck, t, key(m, 2.2, .62 + i * .03), pan=-.5 + i * .2, send=.45); put(fx, t, press(.42), send=.1); put(lead, t, bow(m, 2.75 - i * .25 + .1, .10 + .012 * i, vib=.6, att=.25, scoop=.1), send=.5)
for i, m in enumerate([69, 72, 74, 76, 74]): t = 2.75 + i * .25; put(drums, t, stomp(.5 + .1 * i), send=.1); put(pluck, t, key(m + 12, 1.2, .3), send=.4); put(lead, t, bow(m, .24 if i < 4 else 1.3, .42, att=.03), send=.4)
hit(3.75, .75, 1.8); pads(3.75, 1.9, 'C', .3, 1200, .1); put(fx, 4.4, riser(1.55, 57, .20), send=.2); put(fx, 5.0, whoosh(1.15, 250, 5200, .42, .87), send=.2)
for i in range(8): put(drums, 5 + i * .125, clap(.10 + .05 * i), send=.1)
# 6 to 12: the look
hit(6, 1.)
for t, d, c in ((6, 2, 'Dm'), (8, 1, 'F'), (9, 1, 'F'), (10, 2, 'C')): groove(t, t + d, ROOT[c], roll=True); pads(t, d, c); arp(t, t + d, c)
hook(6, 'Dm'); hook(8, 'F'); hook(10, 'C'); put(fx, 6.4, whoosh(.5, 500, 2400, .10, .5)); put(fx, 7.65, whoosh(.7, 800, 6500, .24, .45), send=.2); hit(9, .7, 1.6); put(fx, 8.6, whoosh(.8, 300, 3500, .28, .5), send=.2)
for i in range(22): put(fx, 9.1 + 1.0 * (i / 22) ** 1.7, tock(.13, 2200 + i * 30), pan=(-.4, .4)[i % 2])
put(fx, 11.1, whoosh(.95, 200, 5000, .42, .95), send=.2)
# four seconds of search: a key for every letter, a pair that comes the wrong way round and is right anyway
hit(12, .85, 1.8); groove(12, 14, ROOT['Bb'], .85, claps=False); groove(14, 16, ROOT['C'], roll=True); pads(12, 2, 'Bb', .36, 1200, .05); pads(14, 2, 'C', .42, 2000, .05); put(fx, 12.02, whoosh(.45, 500, 2400, .12, .5))
for i, (o, m) in enumerate(zip((.5, .625, .75, 1, 1.25, 1.375, 1.5, 1.75), (70, 74, 77, 74, 77, 82, 81, 77))): put(pluck, 12 + o, key(m, 1.1, .55), pan=-.4 + .1 * i, send=.3); put(fx, 12 + o, tock(.34, 1300 + 90 * i), pan=-.3 + .08 * i); put(fx, 12 + o, press(.16))
hit(14, .7, 1.5); arp(14, 16, 'C', .2)
for t, d, m in ((14, .23, 79), (14.25, .23, 76), (14.5, .7, 84), (15.25, .24, 83), (15.5, .45, 79)): put(lead, t, bow(m, d, .46, att=.03), send=.4)
put(fx, 14.75, tock(.42, 1500), send=.1); put(fx, 14.75, press(.3)); put(fx, 15.05, whoosh(.98, 220, 5000, .40, .95), send=.2); OFF = 4.
# 12 to 18: a line you could sing, one note a word
hit(12, .7, 1.6); pads(12, 2, 'Dm', .42, 1100, .05); pads(14, 2, 'F', .42, 1500); pads(16, 2, 'G', .42, 1900)
for t, d, m in ((12.5, .48, 69), (13, .46, 74), (13.5, .24, 76), (13.75, .24, 77), (14, .95, 81), (15, .5, 79), (15.5, .5, 77), (16, 1, 74), (17, .5, 71), (17.5, .45, 79)): put(lead, t, bow(m, d, .62, att=.035), send=.42); put(lead, t, bow(m - 12, d, .22, att=.05), send=.3)
for i in range(4): put(drums, 12 + i * .5, kick(.55)); kicks.append((12 + i * .5, .5))
for i in range(8): put(drums, 12.25 + i * .25, hat(.25 + .2 * (i % 2), .03), pan=.2)
for c, t in (('F', 14), ('G', 16)): groove(t, t + 2, ROOT[c], .8); arp(t, t + 2, c, .16)
put(fx, 14.55, whoosh(.6, 300, 3000, .24, .5), send=.2); put(fx, 17.3, whoosh(.75, 4000, 300, .30, .8), send=.2)
# 18 to 24: closed, then open; the race; the note that rests
for t, c in ((18, 'Bb'),): put(pad, t, filt(chord(CH[c], 1, 420, .05, .1, .6), None, 420), send=.1); put(pad, 19, chord([m + 12 for m in CH[c]] + CH[c], 1.0, 5200, .01, .6, .55), send=.4)
put(drums, 18.5, stomp(.6)); put(drums, 18.75, stomp(.7)); hit(19, 1.05); put(fx, 18.3, riser(.7, 58, .16)); put(lead, 19, bow(77, .9, .55), send=.5); put(lead, 19, bow(65, .9, .35), send=.4)
for i in range(4): put(drums, 19 + i * .25, hat(.5, .05), pan=(-.3, .3)[i % 2])
pads(20, 1.75, 'C', .35, 900, .1); 
for i in range(22): put(fx, 20.1 + i * .5 / 22, tock(.10, 900), pan=-.7 + 1.4 * i / 22)
put(pluck, 20.25, key(60, 1.2, .5), send=.3); n = 96
for i in range(n): put(fx, 20.85 + .87 * (i / n), tock(.05 + .09 * i / n, 1100 + 2300 * i / n), pan=-.8 + 1.6 * i / n)
put(fx, 20.7, riser(1.05, 60, .26), send=.15)
for i in range(7): put(drums, 20 + i * .25, kick(.4 + .06 * i)); kicks.append((20 + i * .25, .4))
hit(21.75, 1.15); pads(21.75, 2.1, 'Dm', .5, 2600, .01)
for i, m in enumerate([81, 77, 76, 74, 72, 74]): put(lead, 22 + i * .125, bow(m, .13 if i < 5 else 1.1, .5, att=.02), send=.4); put(drums, 22 + i * .125, stomp(.28))
groove(22, 23.5, ROOT['Dm'], .7, claps=False); put(fx, 23.3, whoosh(.9, 300, 4200, .30, .75), send=.2)
# 24 to 28: joined up, with the settings clicking over
hit(24, .8, 1.8); groove(24, 26, ROOT['F'], roll=True); groove(26, 28, ROOT['C'], roll=True); pads(24, 2, 'F'); pads(26, 2, 'C'); arp(24, 26, 'F'); arp(26, 28, 'C'); hook(24, 'F'); hook(26, 'C')
for t in (24.62, 25.42, 25.95, 26.27, 26.62, 27.08, 27.38, 27.64): put(fx, t, tock(.38, 1500), send=.08); put(fx, t, press(.14))
put(fx, 27.45, whoosh(.6, 3500, 200, .30, .9), send=.2)
# 28 to 32: the equalizer. Ten faders, one note each from low to high; `shaped` below opens each band of the music as its fader jumps
hit(28, .55, 1.4); groove(28, 30, ROOT['Dm'], roll=True); groove(30, 32, ROOT['G'], roll=True); pads(28, 2, 'Dm', .42, 2600, .05); pads(30, 2, 'G', .42, 2600); arp(28, 30, 'Dm', .26); arp(30, 32, 'G', .26); hook(28, 'Dm'); hook(30, 'G')
for i, m in enumerate([50, 57, 62, 65, 69, 74, 77, 81, 86, 93]): put(pluck, 28 + i * .125, key(m, 1.5, .62), pan=-.6 + 1.2 * i / 9, send=.3); put(fx, 28 + i * .125, press(.3))
put(fx, 29.05, whoosh(.55, 300, 4200, .26, .82), send=.2); hit(29.5, .8, 1.6)
for t in (30, 30.5, 31): put(fx, t, tock(.42, 1500), send=.08); put(fx, t, press(.2))
put(fx, 31.45, whoosh(.6, 3500, 200, .30, .9), send=.2); put(fx, 31.0, riser(1.0, 57, .18), send=.15)
# six seconds of looking back. A softer beat, the numbers running up, a page on every bar
hit(32, .9, 2.); groove(32, 34, ROOT['F'], .8, claps=False); groove(34, 35, ROOT['C'], .9); groove(35, 36, ROOT['Bb'], .9); groove(36, 38, ROOT['C'], roll=True); pads(32, 2, 'F', .46, 1700, .05); pads(34, 1, 'C', .42, 2000, .05); pads(35, 1, 'Bb', .42, 2000, .05); pads(36, 2, 'C', .46, 2600, .05)
for i in range(26): put(fx, 32.3 + 1.35 * (i / 26) ** 1.5, tock(.12, 1500 + 45 * i), pan=(-.35, .35)[i % 2])
for t, d, m in ((32, .7, 77), (32.75, .24, 79), (33, .95, 81), (34, .7, 79), (34.75, .24, 76), (35, .45, 74), (35.5, .45, 77), (36, .24, 79), (36.25, .24, 81), (36.5, 1.1, 84)): put(lead, t, bow(m, d, .46, att=.035), send=.42); put(lead, t, bow(m - 12, d, .20, att=.05), send=.3)
arp(32, 34, 'F', .16); arp(36, 38, 'C', .2)
for t, m in ((34, 72), (35, 70), (36, 72)): put(fx, t - .12, whoosh(.3, 700, 3600, .16, .5), send=.2); put(fx, t, press(.4)); put(pluck, t, key(m + 12, 1.4, .45), send=.35)
put(fx, 37.15, whoosh(.9, 260, 5000, .36, .94), send=.2)
# six seconds on Discord. The card lands, the song changes, and a switch turns the band off and on again
hit(38, 1., 2.); groove(38, 40, ROOT['Dm'], roll=True); groove(40, 41.5, ROOT['G'], roll=True); pads(38, 2, 'Dm', .44, 2200, .05); pads(40, 1.5, 'G', .44, 2200, .05); arp(38, 40, 'Dm'); hook(38, 'Dm', .46); put(fx, 38.72, whoosh(.3, 400, 2600, .18, .85)); put(fx, 39, press(.8), send=.15); hit(39, .4, 1.1)
put(fx, 40.3, whoosh(.55, 900, 5200, .22, .5), send=.2)
for t, d, m in ((40, .45, 74), (40.5, .24, 83), (40.75, .24, 81), (41, .45, 79)): put(lead, t, bow(m, d, .46, att=.03), send=.4)
for i, m in enumerate((74, 79, 83, 86)): put(pluck, 40.5 + i * .0625, key(m, 1.3, .42), pan=-.3 + .2 * i, send=.35)
groove(41.5, 42.5, ROOT['Bb'], roll=True); pads(41.5, 1., 'Bb', .44, 2400, .02); put(lead, 41.5, bow(77, .95, .5), send=.4); hit(42, .7, 1.4)
put(fx, 42.5, tock(.62, 1050), send=.1); put(fx, 42.5, press(.7)); put(pad, 42.5, filt(chord([48, 60, 64, 67], .5, 420, .02, .06, .5), None, 420))
put(fx, 43, tock(.62, 1700), send=.1); put(fx, 43, press(.8)); hit(43, 1.05, 1.8); pads(43, 1., 'C', .56, 3000, .01); put(lead, 43, bow(79, .9, .6), send=.45); put(lead, 43, bow(67, .9, .4), send=.35); put(bass, 43, low(ROOT['C'], .8, .8, .6))
for i in range(4): put(drums, 43 + i * .25, hat(.6, .05), pan=(-.3, .3)[i % 2]); put(drums, 43.5 + i * .125, stomp(.3 + .12 * i))
put(fx, 43.2, riser(.8, 57, .20), send=.15); put(fx, 43.45, whoosh(.6, 3500, 200, .30, .9), send=.2); OFF = 20.
# 28 to 34: Rust
put(drums, 28, stomp(1.), send=.15); put(drums, 28.5, stomp(1.1), send=.15); put(fx, 28.35, riser(.65, 50, .26)); hit(29, 1.45, 3.2); kicks.append((28, .8)); kicks.append((28.5, .8))
for t, d, m in ((28, .4, 38), (28.5, .4, 41), (29, .9, 26)): put(bass, t, low(m, d, .85, .9))
clang = sum(a * np.sin(2 * np.pi * f * np.arange(SR * 2) / SR) * np.exp(-np.arange(SR * 2) / SR * k) for f, a, k in ((587, .5, 3), (1241, .4, 5), (1873, .3, 7), (2790, .22, 9), (4120, .15, 13))); put(fx, 29, clang, .20, send=.4)
RIFF = [(0, 38), (.25, 38), (.375, 50), (.5, 41), (.75, 38), (1, 36), (1.25, 38), (1.5, 45), (1.75, 43)]
for t0 in (30,): 
    for o, m in RIFF: put(bass, t0 + o, low(m, .2, .72, 1.1))
    for i in range(4): put(drums, t0 + i * .5, kick(1.)); kicks.append((t0 + i * .5, 1.)); put(drums, t0 + i * .5 + .25, hat(.7, .05)); (i % 2) and put(drums, t0 + i * .5, clap(.7), send=.12)
for t, m in ((30, 62), (30.5, 69), (31, 74)): put(pluck, t, key(m + 12, 1.4, .55), send=.35); put(pluck, t, key(m, 1.4, .5), send=.3); put(fx, t, press(.5))
pads(30, 2, 'Dm', .3, 1300); put(fx, 31.5, whoosh(.6, 300, 4500, .30, .85), send=.2)
for t, c, m in ((32, 'Bb', 77), (33, 'C', 79)): hit(t, .85, 1.6); pads(t, .8, c, .55, 3000, .01); put(lead, t, bow(m, .85, .6), send=.45); put(lead, t, bow(m - 12, .85, .4), send=.35); put(bass, t, low(ROOT[c], .8, .8, .7)); [put(drums, t + .5 + i * .125, stomp(.35 + .12 * i)) for i in range(3)]
# 34 to 40: lights off; three things pressed away; lights on
put(pad, 33.8, chord([26, 38, 45], 3.6, 260, .3, .3, .7), send=.3)
for t, m in ((35, 62), (36, 60), (37, 57)): put(fx, t - .55, whoosh(.6, 900, 2600, .10, .9), send=.4); put(fx, t, press(.95), send=.35); put(fx, t, tock(.4, 900), send=.4); put(pluck, t, key(m, 2, .34, .4), send=.7)
for t in (34, 34.3, 35.5, 35.8, 36.5, 36.8): put(drums, t, kick(.34 if t % 1 < .2 or t % 1 == .5 else .22, 44, .3))
for t, c, m in ((37.75, 'Bb', 74), (38.25, 'C', 76), (38.75, 'Dm', 81)): hit(t, .8 if c != 'Dm' else 1.2, 1.8); pads(t, .42 if c != 'Dm' else 1.2, c, .6, 2400 if c != 'Dm' else 4200, .01); put(lead, t, bow(m, .42 if c != 'Dm' else 1.2, .6), send=.45); put(lead, t, bow(m - 12, .42 if c != 'Dm' else 1.2, .42), send=.35); put(bass, t, low(ROOT[c], .4 if c != 'Dm' else 1.1, .75, .5))
put(fx, 39, riser(1.0, 62, .24), send=.2); [put(drums, 39.25 + i * .125, clap(.16 + .07 * i), send=.1) for i in range(6)]
# 40 to 48: every feature is a key
SC = [62, 65, 69, 72, 74, 77, 65, 69, 72, 74, 77, 81, 67, 71, 74, 76, 79, 83, 69, 72, 76, 79, 81, 84, 72, 76, 79, 81, 84, 88]; hit(40, .9, 1.8)
for i, m in enumerate(SC): put(pluck, 40 + i * .125, key(m, 1.2, .62), pan=-.6 + 1.2 * (i % 6) / 5, send=.3); put(fx, 40 + i * .125, press(.20))
for t, c in ((40, 'Dm'), (42, 'F')): groove(t, t + 2, ROOT[c], .9, hats=t > 41); pads(t, 2, c, .3)
hook(42, 'F', .34, 0); put(fx, 43.2, whoosh(.9, 300, 5500, .34, .88), send=.2); hit(44, 1.0)
for t, c in ((44, 'C'), (46, 'G')): groove(t, t + 2, ROOT[c], 1., roll=True); pads(t, 2, c, .42, 2200); hook(t, c, .5); hook(t, c, .20, -12); arp(t, t + 2, c, .18)
for i, t in enumerate((45, 45.25, 45.5, 45.75, 46, 46.25, 46.5, 46.75, 47, 47.25)): put(pluck, t, key([76, 79, 84, 79, 83, 86, 83, 79, 86, 91][i], 1.1, .45), pan=(-.4, .4)[i % 2], send=.35); put(fx, t, press(.24))
put(fx, 47, riser(1.0, 62, .24), send=.2); [put(drums, 47.25 + i * .125, clap(.16 + .07 * i), send=.1) for i in range(6)]
# 48 to 54: home
hit(48, 1.35, 4.); put(pad, 48, chord([m for m in CH['D']] + [74, 78], 3.6, 2600, .01, 2.0, .62), send=.5); put(bass, 48, low(26, .4, .6, .2, 4.2)); put(bass, 48, low(38, .4, .5, .3, 4.6))
for i, m in enumerate([62, 66, 69, 74, 78, 81]): put(pluck, 48 + i * .0625, key(m, 3, .6), pan=-.5 + i * .2, send=.5)
for t, d, m in ((48.375, .62, 81), (49, .24, 78), (49.25, .24, 76), (49.5, .48, 74), (50, .48, 76), (50.5, 2.6, 74)): put(lead, t, bow(m, d, .5, att=.05), send=.55); put(lead, t, bow(m - 12, d, .26, att=.07), send=.4)
for i, m in enumerate([62, 66, 69, 74, 78, 81]): put(pluck, 51.5 + i * .125, key(m, 2.4, .30, .5), pan=-.5 + i * .2, send=.6)
# ---- mix ----------------------------------------------------------------------------------------------------
print('notes done', file=sys.stderr); M = N + SR * 4; t = np.arange(M) / SR; duck = np.ones(M)
for a, k in kicks: i = int(a * SR); n = int(.26 * SR); x = np.arange(n) / n; e = 1 - .62 * k * (1 - x) ** 1.6 * np.minimum(1, x * 60); j = min(n, M - i); duck[i:i + j] = np.minimum(duck[i:i + j], e[:j])
def ringing(x, strings):
    """The strings nobody bows. They answer whatever is played."""
    n = int(2.6 * SR); tt = np.arange(n) / SR; ir = np.zeros((n, 2))
    for m in strings:
        for h in (1, 2, 3):
            f = hz(m) * h
            for c in (0, 1): ir[:, c] += np.sin(2 * np.pi * f * (1 + rng.uniform(-6e-4, 6e-4)) * tt + rng.uniform(0, 6.28)) * np.exp(-tt * (1.5 + h * 1.1)) / h
    ir *= np.minimum(1, tt / .004)[:, None] / np.sqrt((ir ** 2).sum(0)); return np.stack([fftconvolve(x[:, c], ir[:, c])[:M] for c in (0, 1)], 1)
def room(x):
    n = int(2.4 * SR); tt = np.arange(n) / SR; ir = np.stack([filt(noise(n), 220, 6500) for _ in 'LR'], 1) * (np.exp(-tt * 3.0) * np.minimum(1, tt / .012))[:, None]; ir = ir + np.stack([filt(ir[:, c], None, 2200) for c in (0, 1)], 1) * np.minimum(1, tt)[:, None]; ir /= np.sqrt((ir ** 2).sum(0)); return np.stack([fftconvolve(x[:, c], ir[:, c])[:M] for c in (0, 1)], 1)
HZ = [31.25 * 2 ** i for i in range(10)]
def bands(t):
    """What the ten faders say at second t, in decibels. The presets are the app's own, a little stronger."""
    curve, bass, voice, bright = [6, 4.5, 2, -1.5, -3, -1, 2.5, 4.5, 5.5, 4], [6, 5.5, 4, 2, 0, 0, 0, 0, 0, 0], [-5, -4, -2, 0, 2, 3, 3.5, 2, 0, -1], [-1, -1, 0, 0, 0, 1, 2, 3.5, 4.5, 5]
    if t < 32 or t > 35.95: return np.zeros(10)
    a = np.array([-30 + (30 + c) * np.clip((t - 32 - i * .125) / .05, 0, 1) for i, c in enumerate(curve)]); steps = [(34, bass), (34.5, voice), (35, bright), (35.7, [0] * 10)]
    for at, g in steps: a = a + (np.array(g) * 1.7 - a) * np.clip((t - at) / (.05 if at < 35.5 else .25), 0, 1)
    return a
trim = lambda t: 10 ** (np.interp(t, [31.98, 32, 35.75, 35.95], [0, -3.6, -3.6, 0]) / 20) # boosts are made up for, as in the app
def shaped(x, t0, t1, size=2048):
    """Runs a stretch of the mix through those faders."""
    h = size // 4; w = np.sqrt(np.hanning(size + 1)[:-1] / 2); i0, i1 = int(t0 * SR), int(t1 * SR); seg = np.pad(x[i0 - size:i1 + size], ((0, size), (0, 0))); o = np.zeros_like(seg); fr = np.log2(np.maximum(np.fft.rfftfreq(size, 1 / SR), 20))
    for i in range(0, len(seg) - size, h): g = 10 ** (np.interp(fr, np.log2(HZ), bands((i0 - size + i + size / 2) / SR)) / 20) * trim((i0 - size + i + size / 2) / SR); o[i:i + size] += np.fft.irfft(np.fft.rfft(seg[i:i + size] * w[:, None], axis=0) * g[:, None], axis=0) * w[:, None]
    y = x.copy(); y[i0:i1] = o[size:size + i1 - i0]; return y
home = np.clip((t - 67.9) / .05, 0, 1)[:, None]; lead = lead + (ringing(lead * (1 - home), (62, 64, 65, 67, 69, 71, 72, 74, 76, 77, 81)) * np.clip((68.4 - t) / .5, 0, 1)[:, None] + ringing(lead * home, (62, 64, 66, 69, 71, 74, 76, 78, 81))) * .20; D = duck[:, None]; S = {'drums': drums * .66 + filt(drums, 5000) * .9, 'bass': filt(bass, 34) * D * .40, 'pad': pad * D * .92 + filt(pad, 2200) * D * .8, 'lead': filt(lead, 160) * (.45 + .55 * D) * .60 + filt(lead, 3200) * .55, 'pluck': pluck * (.4 + .6 * D) * .60 + filt(pluck, 3000) * .4, 'fx': filt(fx, 32) * .56 + filt(fx, 3500) * .35, 'room': filt(room(wet), 180) * (.3 + .7 * D) * .62}
if len(sys.argv) > 1: [print(f'{k:6} {20 * np.log10(np.sqrt((v ** 2).mean()) + 1e-9):6.1f} dB') for k, v in S.items()]
mix = shaped(sum(S.values())[:N], 31.9, 36.1); mono = filt(mix.mean(1), None, 120, 2); side = (mix[:, 0] - mix[:, 1]) / 2; side = filt(side, 130); mid = mix.mean(1); mix = np.stack([mid + side, mid - side], 1)
ride = np.interp(np.arange(N) / SR, [0, 2.5, 3.75, 5.2, 5.98, 6, 11.9, 12, 12.4, 15.9, 16, 17.9, 18, 21.9, 22, 22.98, 23, 23.9, 24, 25.7, 25.75, 27.9, 28, 31.9, 32, 35.9, 36, 37.9, 38, 41.9, 42, 46.45, 46.5, 46.95, 47, 47.9, 48, 48.95, 49, 53.8, 54, 57.7, 57.75, 58.7, 58.75, 59.9, 60, 63.9, 64, 67.95, 68, 74], [0.62, 0.7, 0.8, 0.72, 0.9, 1, 1, 0.9, 0.86, 0.96, 0.66, 0.72, 0.88, 0.88, 0.55, 0.55, 0.95, 0.8, 0.62, 0.82, 1.05, 0.9, 1, 1, 1, 1, 0.92, 0.92, 0.98, 0.98, 1, 1, 0.62, 0.62, 1.1, 1.02, 0.8, 0.8, 1.15, 1, 0.5, 0.5, 0.92, 0.92, 1.1, 1, 0.9, 0.98, 1.1, 1.1, 1, 1.05]); mix *= ride[:, None]; fade = np.ones(N); a, b = int(72.4 * SR), int(73.95 * SR); fade[a:b] = np.cos(np.linspace(0, np.pi / 2, b - a)) ** 1.3; fade[b:] = 0; mix *= fade[:, None]
def limit(x, ceil):
    from scipy.ndimage import maximum_filter1d, uniform_filter1d
    pk = np.abs(x).max(1); g = np.minimum(1, ceil / np.maximum(maximum_filter1d(pk, 2 * 240 + 1), 1e-9)); g = uniform_filter1d(g, 481); rel = g.copy(); return x * rel[:, None]
gain = float(os.environ.get('GAIN', '.62')); x = np.tanh(mix * gain * .9) / .9; x = limit(x, db(-1.6)); wavfile.write(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'score.wav'), SR, (x * 32767 + rng.uniform(-.5, .5, x.shape)).astype(np.int16)); print('peak', round(20 * np.log10(np.abs(x).max()), 2))
