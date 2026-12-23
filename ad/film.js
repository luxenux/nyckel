// The ad, scene by scene. Everything is timed in seconds at 120 beats a minute, so a beat is half a second.
import * as E from './engine.js';
const { T, S, RX, RY, RZ, chain, hex, world, text, glyph, box, picture, ring } = E;
export const LENGTH = 74;

// ---- timing ------------------------------------------------------------------------------------------
const clamp = x => Math.min(1, Math.max(0, x)), mix = (a, b, k) => a + (b - a) * k, p = (t, a, b) => clamp((t - a) / (b - a));
const ss = (a, b, t) => { const x = p(t, a, b); return x * x * (3 - 2 * x) }, out = x => 1 - (1 - x) ** 4, inn = x => x ** 3, io = x => x < .5 ? 8 * x ** 4 : 1 - 8 * (1 - x) ** 4;
const spr = (t, f = 2, z = .45) => { if (t <= 0) return 0; const w = 2 * Math.PI * f, d = w * Math.sqrt(1 - z * z); return 1 - Math.exp(-z * w * t) * (Math.cos(d * t) + z * w / d * Math.sin(d * t)) };
const hit = (t, a, k = 7) => t < a ? 0 : Math.exp(-(t - a) * k), rnd = i => { const x = Math.sin(i * 127.1 + 311.7) * 43758.5453; return x - Math.floor(x) };
const shake = (t, list) => { let x = 0, y = 0, r = 0; for (const [a, k] of list) { const e = hit(t, a, 9) * k; x += Math.sin((t - a) * 71) * 16 * e; y += Math.cos((t - a) * 83) * 20 * e; r += Math.sin((t - a) * 59) * .5 * e } return chain(T(x, y), RZ(r)) };
/// A ring that runs outwards through the sheet from (x, y), in halves of the frame's height.
const ripple = (t, a, x, y, k = .3, w = .10, v = 2.1) => t < a || t > a + 2 ? null : { x, y, r: (t - a) * v, a: k * Math.exp(-(t - a) * 2.2), w: w + (t - a) * .06 };
const flood = (t, a, x, y, over = .9, k = .5) => { const q = p(t, a, a + over); return { x, y, r: mix(-.05, 4.2, 1 - (1 - q) ** 1.7), a: k * (1 - q) + 1e-4, w: .10 + q * .22 } };

// ---- colours: each pair is the sheet, as the app takes it from a cover ---------------------------------
const P = { night: ['#1d2f42', '#053b40'], amber: ['#3f3828', '#29251f'], cream: ['#efeae2', '#dcd5cb'], green: ['#033b3d', '#0a4a33'], navy: ['#1a2a4c', '#0a3a52'], rust: ['#4a2013', '#2b1410'], dark: ['#123038', '#0c2a2a'], moss: ['#0b4a40', '#123a2c'], teal: ['#0f3d4a', '#0a2f3a'], plum: ['#4c1c44', '#2b1238'], violet: ['#33378a', '#22205c'] };
for (const k in P) P[k] = P[k].map(hex);
const CORAL = hex('#ff8f6b'), GOLD = hex('#f6c724'), ORANGE = hex('#fab062'), RUST = hex('#ff7a3d'), INK = hex('#1d1b18'), WHITE = [.965, .985, .98], GREY = hex('#9fb0bd'), PINK = hex('#ff9db0'), LILAC = hex('#b9b4ff');
const pals = (a, b = a) => world.pal = [...P[a], ...P[b]];

/// Counters change every third frame, so a digit is never smeared over the next one.
const tick = t => Math.floor(t * 20 + 1e-6) / 20;
let L = {}; const line = (s, z, f = E.big, tr) => f.line(s, z, tr);
const lay = () => { };
/// Words that drop out of the air on to the sheet, one after another.
const slam = (str, size, x, y, t, times, o = {}) => { const ln = line(str, size, o.font ?? E.big, o.track ?? (o.font ? 0 : -size * .012)); text(ln, T(x, y, o.z ?? 0), { level: .9, depth: size * .045, ...o }, g => { const a = times[Math.min(g.word, times.length - 1)], q = p(t, a - .16, a + .05); if (q <= 0) return null; const s = 1 - spr(t - a, 3.2, .4); return { M: chain(T(0, 0, (o.from ?? 1100) * (1 - q) ** 2 + (t > a ? 26 * s : 0)), RZ((1 - q) * (rnd(g.i + size) - .5) * 14)), alpha: (o.alpha ?? 1) * clamp(q * 2.2) } }) };
/// Letters that swing up from lying flat, left to right.
const swing = (str, size, x, y, t, a, o = {}) => { const ln = line(str, size, o.font ?? E.big, o.track ?? (o.font ? 0 : -size * .012)); text(ln, T(x, y), { level: .9, depth: size * .045, ...o }, g => { const s = spr(t - a - g.i * (o.gap ?? .022), 2.1, .48); if (s <= 0) return null; return { M: chain(T(0, size * .35), RX(mix(-105, 0, s)), T(0, -size * .35)), alpha: (o.alpha ?? 1) * clamp((t - a - g.i * (o.gap ?? .022)) * 9) } }) };
/// Holds something still in front of the camera, whatever the camera does.
const held = (c, M) => { const r = E.I(); for (let i = 0; i < 3; i++) { for (let j = 0; j < 3; j++) r[j * 4 + i] = c[i * 4 + j]; r[12 + i] = -(c[i * 4] * c[12] + c[i * 4 + 1] * c[13] + c[i * 4 + 2] * c[14]) } return E.mul(r, M) };
const leave = (t, a, over = .35) => 1 - ss(a, a + over, t);

// ---- the app's own footage -------------------------------------------------------------------------
const lyricF = t => 738 + (t - 15) * 60, setF = t => t < 25.6 ? mix(10, 112, p(t, 24.55, 25.5)) : t < 26.7 ? mix(118, 222, p(t, 25.6, 26.6)) : mix(228, 350, p(t, 26.7, 27.9));
const eqF = t => t < 30 ? Math.max(1, 55 - (30 - t) * 60) : t < 31 ? 55 + (t - 30) * 62 : 117 + (t - 31) * 60;
const clips0 = t => t < 5.2 ? [] : t < 11 ? [['home-d', Math.min(310, 1 + (t - 5.9) * 62)], ['home-l', Math.min(310, 1 + (t - 5.9) * 62)]] : t < 14.4 ? [] : t < 18.2 ? [['lyrics-d', lyricF(t)]] : t < 24.2 ? [] : t < 28 ? [['settings-d', setF(t)]] : t > 29 && t < 32.1 ? [['equalizer-l', eqF(t)]] : [];
/// The letters of the search land on these beats, and FIRST is where the recording types the first of them, GAP frames apart.
const TYPED = [.5, .625, .75, 1, 1.25, 1.375, 1.5, 1.75], FIRST = 40, GAP = 19;
const searchF = u => { if (u < TYPED[0]) return mix(9, FIRST, p(u, .1, .5)); const i = TYPED.findLastIndex(a => u >= a); return i < 7 ? FIRST + GAP * (i + p(u, TYPED[i], TYPED[i + 1])) : u < 2.7 ? mix(FIRST + GAP * 7, FIRST + GAP * 11.3, p(u, 1.75, 2.7)) : Math.min(310, FIRST + GAP * 11.3 + (u - 2.7) * 60) };
/// The pages of the year, on the beat. Each one hurries through the change from the page before it.
const page = (v, k) => v < .12 ? 1 + v * 158 : 20 + (v - .12) * k, yearF = u => u < 1.92 ? ['year1-d', Math.min(151, 20 + Math.max(0, u - .25) * 72)] : u < 2.92 ? ['year2-d', page(u - 1.92, 66)] : u < 3.92 ? ['year3-d', page(u - 2.92, 75)] : ['year4-d', Math.min(160, 1 + (u - 3.92) * 62)];
export const clips = t => { const [s, u] = at(t); return s === SEARCH ? [['search-d', searchF(u)]] : s === YEAR ? [yearF(u)] : s === CORD ? [] : clips0(u) };

// ---- scenes --------------------------------------------------------------------------------------------
/// The largest file there is to download, in millions of bytes: 0.5.1 for the Mac. The others are smaller.
const SIZE = 12.4;
const RISE = [1, 1.25, 1.5, 1.75, 2, 2.25];
const nyckel = (t, at, y, o = {}) => {
  const ln = line('Nyckel', 440, E.big, -4), x0 = -ln.w / 2; const each = g => { const a = at[g.i], s = spr(t - a, 1.9, .36); return { g, a, s } }; const list = ln.g.map(each); const M = g => T(x0 + g.x, y);
  for (const { g, s, a } of list) if (s > .02) glyph(ln, g, M(g), { pass: 'shadow', high: o.high * Math.max(0, s), alpha: 1, dark: .7 });
  for (const { g, s, a } of o.rev ? [...list].reverse() : list) {
    if (t < a) { const k = ss(.15, 1, t - (o.ghost ?? 0)) * .75; if (k > .01) glyph(ln, g, M(g), { pass: 'face', level: -k, depth: 13, amt: 0 }); continue }
    const c = Math.max(hit(t, a, 2.6), o.paint ? ss(o.paint + g.i * .05, o.paint + .22 + g.i * .05, t) : 0) * .96; glyph(ln, g, M(g), { pass: 'face', high: Math.max(.6, o.high * s), depth: 20, ink: o.ink, amt: c, side: o.ink, sideAmt: c * .9, layers: 120 });
  }
};
const scenes = [
  { // Meet Nyckel
    to: 6, cam(t) { const k = io(p(t, .2, 3.3)), dive = p(t, 5.15, 6) ** 3.4, aim = io(p(t, 5.05, 5.75)); const c = E.big.line('Nyckel', 440, -4); const cx = -c.w / 2 + c.g[2].x; const drift = Math.sin(t * .5) * 2; return chain(shake(t, [...RISE.map(a => [a, .16]), [3.75, .5]]), T(0, 0, mix(mix(260, 90, k), 1640, dive)), RX(mix(mix(50, 16, k), 0, aim)), RY(mix(mix(-10, -6, k) + drift, 0, aim)), RZ(mix(mix(-19, -3, k), 0, aim)), T(-mix(mix(-430, 0, k), cx + 30, aim), -mix(mix(-120, 0, k), -30, aim))) },
    draw(t) {
      pals('night'); world.amb = [mix(.17, .86, ss(0, 2.2, t)), .6]; const a = mix(-2.6, .1, ss(0, 3, t)); world.lamp = [mix(-2.3, -.7, ss(0, 2.6, t)), -.7, 1.3, .55]; world.light = [Math.sin(a) * .8 + .1, -.62, .5]; world.waves = [null, ...RISE.map((r, i) => ripple(t, r, -1.0 + i * .4, 0, .13, .06, 1.5)).filter(Boolean).slice(-2), ripple(t, 3.75, .2, .45, .42)].map(x => x || null); world.waves = [null, ...world.waves.filter(Boolean).slice(-3)];
      nyckel(t, RISE, -70, { high: 135, ink: CORAL, paint: 2.75, rev: true });
      const m = line('Meet', 150); text(m, T(-line('Nyckel', 440, E.big, -4).w / 2 + 6, -362, 125), { level: .9, depth: 7, dark: .35, ink: WHITE }, g => { const s = spr(t - .3 - g.i * .06, 2, .5); return s <= 0 ? null : { M: chain(T(0, 0, 420 * (1 - s)), RX((1 - s) * -80)), alpha: clamp((t - .3 - g.i * .06) * 7) } });
      slam('Your new favorite audio player.', 92, -line('Your new favorite audio player.', 92).w / 2 + 14, 305, t, [2.75, 3, 3.25, 3.5, 3.75], { ink: WHITE });
    }
  },
  { // Look
    to: 12, cam(t) { const k = out(p(t, 6, 7.3)), b = io(p(t, 8.85, 9.6)); return chain(shake(t, [[6, .8], [8, .35], [9, .6]]), RX(mix(mix(26, 5, k), 7, b) + Math.sin(t * .8) * 1.2), RY(mix(mix(26, 9, k) - (t - 6) * 2.4, 0, b)), T(0, 0, -mix(mix(900, 0, k), 0, b))) },
    draw(t) {
      if (t < 8) { pals('amber', 'amber'); if (t < 7) { world.pal = [...P.night, ...P.amber]; world.waves = [flood(t, 5.95, 0, 0, .9, .6)] } } else if (t < 9) { pals('amber', 'cream'); world.waves = [flood(t, 7.95, .5, 0, .75, .35)] } else { world.pal = [...P.cream, ...P.night]; world.waves = [flood(t, 8.95, 0, 0, .8, .5)] }
      const b = p(t, 8.85, 9.5), inS = spr(t - 5.9, 1.35, .62), W = 1240, hgt = W * .625; const out2 = inn(b);
      if (b < 1) picture(chain(T(560 + (1 - inS) * 500, 10 + (1 - inS) * 1500, (1 - inS) * -900 - out2 * 2600), RX((1 - inS) * 85), RY(-20 + (t - 6) * 3), RZ((1 - inS) * 25)), W, hgt, 26, 'c0', { thick: 18, depth: 60, alpha: 1 - ss(.55, 1, b), wipe: t < 7.9 ? -3 : mix(-1.6, 1.6, io(p(t, 7.95, 8.55))), sheenAt: mix(-2, 2.5, p(t, 6.4, 7.8)), sheen: 1.2 });
      const dark = p(t, 8.02, 8.3), k = leave(t, 7.86, .2); if (t < 8.1) { swing('Soft', 178, -890, -190, t, 6.3, { ink: WHITE, alpha: k }); swing('shapes.', 178, -890, -15, t, 6.55, { ink: WHITE, alpha: k }); slam('Real depth.', 112, -886, 150, t, [7, 7.25], { ink: GOLD, alpha: k }) }
      if (t >= 7.95 && t < 9.2) { const k2 = leave(t, 8.92, .2); swing('Light', 178, -890, -120, t, 8, { ink: INK, alpha: k2, shine: .5, dark: .3 }); swing('or dark.', 178, -890, 60, t, 8.2, { ink: INK, alpha: k2, shine: .5, dark: .3 }) }
      if (t > 8.9) {
        const g = out(p(t, 8.95, 10)), spin = 420 * (1 - Math.exp(-(t - 8.95) * .95)) + (t - 9) * 9, end = inn(p(t, 11.2, 11.95)); const cs = []; for (let i = 0; i < 40; i++) { const row = i % 2, th = (i / 40) * 360 * 1 + spin * (row ? 1 : -1) + row * 9, a = th * Math.PI / 180, R = mix(80, 1150, g) * (1 + end * .9); const z = Math.cos(a) * R - 420; cs.push({ i, z, M: chain(T(Math.sin(a) * R, (row ? 455 : -455) * g + Math.sin(a * 2 + t) * 22, z), RY(th), RX(row ? 9 : -9), RZ(row ? 3 : -3), S(mix(.2, 1, g) * (1 - end))) }) } cs.sort((a, b) => a.z - b.z); const c1 = c => picture(c.M, 290, 290, 20, (c.i * 7) % 20, { depth: 14, thick: 9, alpha: clamp((t - 8.95) * 6) });
        cs.filter(c => c.z < 0).forEach(c1); const n = Math.round(60000 * out(p(tick(t), 9.1, 10.1))); const s = spr(t - 9.05, 2, .5) * (1 - end), str = (n >= 1000 ? Math.floor(n / 1000) + ',' + String(n % 1000).padStart(3, '0') : String(n)) + ' songs';
        const ln = line(str, 240, E.big, -3.6); if (s > .01) text(ln, chain(T(0, -30), S(s)), { align: 'center', level: 1, depth: 14, ink: GOLD }); swing('Ready in about a second.', 100, -line('Ready in about a second.', 100, E.big, -1.2).w / 2, 135, t, 10.1, { ink: WHITE, gap: .014, alpha: 1 - end }); cs.filter(c => c.z >= 0).forEach(c1);
      }
    }
  },
  { // Lyrics
    to: 18, cam(t) { const k = io(p(t, 14.6, 15.4)), sq = inn(p(t, 17.45, 17.95)); return chain(shake(t, [[12, .5]]), RX(mix(mix(-10, 4, out(p(t, 12, 13.5))), 10 * (1 - p(t, 15, 17.4)), k)), RY(mix(mix(-16, 6, p(t, 12, 14.8)), mix(16, -8, p(t, 15, 17.6)), k) * (1 - sq)), RZ(mix(0, mix(-2.5, 1.5, p(t, 15, 17.6)), k) * (1 - sq)), T(mix(0, 175, k) * (1 - sq), mix(0, 50, k) * (1 - sq), mix(mix(-500, 0, out(p(t, 12, 12.8))), mix(120, 420, p(t, 15, 17.4)), k) * (1 - sq))) },
    draw(t) {
      pals('green'); const deep = ss(14.6, 15.2, t); world.amb = [mix(.86, .42, deep), 0]; world.lamp = [mix(-1.4, .8, p(t, 12, 18)), -.7, 1.4, .4]; world.waves = [null, ripple(t, 12, 0, 0, .5, .16), ripple(t, 14, .35, .2, .22)];
      if (t < 12.25) picture(held(scenes[2].cam(t), T(0, 0, 1560 + (t - 12) * 700)), 560, 560, 6, 12, { depth: 0, alpha: 1 - p(t, 12, 12.22) });
      const go = io(p(t, 14.62, 15.1)); if (go < 1) {
        const words = [[12.5, 13], [13, 13.45], [13.5, 13.75], [13.75, 14], [14, 14.85]]; let w0 = 0; [['Every word,', -150], ['right on time.', 100]].forEach(([str, y], li) => { const ln = line(str, 250, E.big, -3); const span = []; ln.g.forEach(g => { const s = span[g.word] ??= [1e9, -1e9]; s[0] = Math.min(s[0], g.x - g.w / 2); s[1] = Math.max(s[1], g.x + g.w / 2) }); const base = w0; w0 += ln.words;
          text(ln, T(-860, y - go * 900), { level: .7, depth: 10, ink: li ? ORANGE : WHITE }, g => { const inn2 = spr(t - 12.05 - li * .12 - g.i * .015, 2, .6); if (inn2 <= 0) return null; const [a, b] = words[base + g.word], s = span[g.word]; const q = p(t, a, b), hot = ss(a - .05, a + .12, t) * (1 - ss(b, b + .5, t)); const held = b - a > .6 ? hot : 0; const local = (g.x - s[0]) / (s[1] - s[0]), bump = Math.exp(-(((q * 1.3 - .1 - local) * 4.5) ** 2)) * held; return { M: chain(T(0, 60 * (1 - inn2) - 12 * hot - 34 * bump, 60 * hot + 110 * bump), S(1 + .04 * hot + .13 * bump)), alpha: clamp((t - 12.05 - li * .12 - g.i * .015) * 8), level: .7 + .6 * hot, depth: 10 + 9 * hot, fill: [mix(s[0] - 40, s[1] + 40, q) - g.x, 38], dry: .30, amt: 1 } }) })
      }
      const inS = spr(t - 14.75, 1.3, .68); if (inS > 0) { const sq = inn(p(t, 17.45, 17.93)); picture(chain(T(0, (1 - inS) * 1500, (1 - inS) * -700), RX((1 - inS) * 80), S(mix(1, 2.2, sq), mix(1, .008, sq))), 1500, 937, 28 * (1 - sq), 'c0', { thick: 16 * (1 - sq), depth: mix(50, 6, sq), ink: ORANGE, amt: sq * sq, sheenAt: mix(-2, 2.5, p(t, 15.2, 16.8)), sheen: .9 }) }
    }
  },
  { // Sound
    to: 28, cam(t) { const a = io(p(t, 19.8, 20.3)), b = io(p(t, 23.3, 23.7)), c = io(p(t, 24.35, 24.8)); const push = ss(21.2, 21.75, t) * (1 - ss(22, 22.7, t)); return chain(shake(t, [[18.5, .4], [19, .8], [20.75, .5], [21.75, 1.1], [24, .8]]), RX(mix(mix(mix(24, 10, out(p(t, 18, 20))), 9, a), mix(12, 9, c), b)), RY(mix(mix(mix(-28, 8, p(t, 18, 20)), mix(-13, 3, p(t, 20, 23.4)), a), mix(0, mix(-11, 7, p(t, 24.4, 28)), c), b)), T(-push * 150, 0, -mix(mix(mix(300, 0, out(p(t, 18, 19))), -60 + push * 160, a), 0, b))) },
    draw(t) {
      pals('green', 'navy'); world.waves = [flood(t, 17.92, 0, 0, .9, .5), ripple(t, 19, .3, -.2, .4), ripple(t, 20.75, -.75, -.36, .22), ripple(t, 21.75, .95, .16, .6, .14, 2.6)]; if (t > 23) world.waves = [flood(17.92 + 1, 17.92, 0, 0), ripple(t, 24, 0, -.12, .5, .12)]; world.lamp = [Math.sin(t * .7) * .9, -.7, 1.4, .38];
      const beat = Math.exp(-((t * 2) % 1) * 3.2);
      const bars = (cx, y, n, gap, hh, seed, al, ink, amt, tail = 0) => { for (let i = 0; i < n; i++) { const u = i / (n - 1) * 2 - 1, v = .22 + .78 * Math.abs(Math.sin(i * .37 + seed + t * 1.1) * Math.sin(i * .113 + seed * 2 - t * .7)); const env = tail === 0 ? Math.cos(u * 1.45) ** .7 : 1; box(T(cx + (i - (n - 1) / 2) * gap, y), gap * .52, Math.max(8, hh * v * env * (.62 + .5 * beat)), gap * .26, { level: 1, depth: gap * .22, ink, amt, alpha: al, shine: .15, dark: .45 }) } };
      if (t < 20.4) { const g = out(p(t, 17.9, 18.6)), al = leave(t, 19.85, .35); if (al > 0) { for (let r = 0; r < 1; r++) bars(0, mix(0, 285, io(p(t, 18.02, 18.5))), 96, 25, 420 * g, 1, al, ORANGE, .95); slam('Hear the', 250, -870, -285, t, [18.5, 18.75], { ink: WHITE, alpha: al }); slam('original.', 330, -876, -30, t, [19], { ink: WHITE, alpha: al, from: 1500 }) } }
      if (t > 19.9 && t < 23.75) {
        const al = ss(19.95, 20.2, t) * leave(t, 23.35, .3), W = 1600, wave = u => .16 + .84 * Math.abs(Math.sin(u * 9.2 + t * .9) * Math.cos(u * 3.1 - t * .55 + .6)) * (.35 + .65 * Math.cos((u - .5) * 2.7));
        const row = (y, lab, rate, a0, a1, val, ink, on, big) => { const s = spr(t - on, 1.8, .6); if (s <= 0) return; const M = T(0, y), n = Math.round(rate / 2), hh = 128; for (let i = 0; i < n; i++) { const u = (i + .5) / n, up = spr(t - mix(a0, a1, u), 3, .5); if (up <= 0) continue; const h = hh * wave(u) * up * (1 + (big ? .22 : .1) * beat); box(mul(M, T((u - .5) * W, 0)), 9.5, Math.max(9.5, h), 4.7, { level: 1, depth: 3.4, ink, amt: .97, alpha: al, dark: .5, shine: .12 }) }
          const lift = (1 - s) * 160; text(line(lab, 74, E.big, -1), mul(M, T(-W / 2 - 4, -108 + lift)), { level: .9, depth: 4, ink: WHITE, alpha: al * clamp((t - on) * 6) }); const v = line(val, big ? 118 : 84, E.big, -1); text(v, mul(M, T(W / 2 + 4, (big ? -120 : -108) + lift)), { align: 'right', level: .9, depth: big ? 7 : 4, ink: big ? ORANGE : WHITE, alpha: al * clamp((t - on - .12) * 6) }) };
        row(-215, 'Spotify Lossless', 44, 20.1, 20.6, 'up to 44.1 kHz', GREY, 20.05, false); const q = inn(p(tick(t), 20.75, 21.75)); row(100, 'Nyckel', 192, 20.85, 21.72, 'up to ' + (q >= 1 ? '192' : mix(44.1, 192, q).toFixed(1)) + ' kHz', ORANGE, 20.7, true);
        slam('Your files, just as they are.', 112, -line('Your files, just as they are.', 112, E.big, -1.35).w / 2, 350, t, [22, 22.12, 22.25, 22.37, 22.5, 22.62], { ink: WHITE, alpha: al }); const nt = E.small.line("Each bar is 2,000 samples a second. Spotify's limit as announced in September 2025. What you hear depends on your sound card.", 26); text(nt, T(0, 470), { align: 'center', flat: true, ink: WHITE, alpha: .72 * al * ss(20.8, 21.1, t) })
      }
      if (t > 23.4 && t < 24.85) { const j = io(p(t, 23.5, 24)), al = leave(t, 24.5, .25) * clamp((t - 23.45) * 6), k = 30, gap = 26, off = (k * gap) / 2; bars(-off - 900 * (1 - j), -70, k, gap, 420, 3, al, ORANGE, .95, 1); bars(off + 900 * (1 - j), -70, k, gap, 420, 3 + k * .37, al, mix3(CORAL, ORANGE, ss(24, 24.3, t)), .95, 1); slam('Gapless albums.', 190, -line('Gapless albums.', 190, E.big, -2.28).w / 2, 290, t, [23.75, 24], { ink: WHITE, alpha: al }) }
      if (t > 24.4) {
        const inS = spr(t - 24.5, 1.5, .62), off = inn(p(t, 27.66, 28)); picture(chain(T(0, 165 + (1 - inS) * 1200 + 1300 * off, (1 - inS) * -600 - 500 * off), RX((1 - inS) * 75 - 60 * off), RY(-5)), 1640, 595, 34, 'c0', { uv: [.075, .468, .725, .845], thick: 18, depth: 56, sheenAt: mix(-2, 2.5, p(t, 24.8, 26)), sheen: .8 });
        const say = (s, a, b, ink) => { if (t > a - .2 && t < b + .3) swing(s, 215, -815, -275 - 260 * inn(p(t, b, b + .25)), t, a, { ink, alpha: leave(t, b, .2), gap: .018 }) }; say('Crossfade.', 24.55, 25.52, WHITE); say('Even loudness.', 25.6, 26.6, WHITE); say('Full quality.', 26.68, 28, ORANGE)
      }
    }
  },
  { // Rust
    to: 34, cam(t) { const a = io(p(t, 29.7, 30.25)), b = io(p(t, 31.75, 32.1)); return chain(shake(t, [[28, .7], [28.5, .4], [29, 1.8], [30, .3], [30.5, .3], [31, .3], [32, .9], [33, 1.1]]), RX(mix(mix(mix(40, 30, p(t, 28, 29.8)), 10, a), 8, b)), RY(mix(mix(mix(-14, 12, p(t, 28, 29.8)), mix(8, -8, p(t, 30, 32)), a), mix(-9, 6, p(t, 32, 34)), b)), RZ(mix(mix(-8, 3, p(t, 28, 29.8)), 0, a)), T(0, mix(-40, 0, a), -mix(mix(120, 0, p(t, 28, 29.8)), 0, a))) },
    draw(t) {
      pals('teal', 'rust'); if (t < 29) world.pal = [...P.violet, ...P.rust]; world.waves = [flood(t, 27.95, 0, 0, .7, .6), ripple(t, 29, .1, .2, .9, .16, 2.8), ripple(t, 32, 0, -.2, .4), ripple(t, 33, 0, .25, .5)]; if (t >= 33.75) { world.amb = [.03, 1]; world.lamp = [0, 0, 1, 0] } else world.lamp = [Math.sin(t) * .8, -.8, 1.4, .45]; const lx = Math.sin((t - 28) * .9 - .6); world.light = [lx * .6 - .1, -.62, .55];
      const al = leave(t, 29.8, .3); if (al > 0) { slam('Built in', 235, -590, -285, t, [28, 28.5], { ink: WHITE, alpha: ss(0, .6, al), from: 1500, z: 175, dark: .35 }); const q = p(t, 28.72, 29), ln = line('Rust.', 560, E.big, -7); if (q > 0) { const M = chain(T(-ln.w / 2, 110, 2600 * (1 - q) ** 1.6), RZ((1 - q) * -8)), h = 190 * (1 - .22 * hit(t, 29, 10)) * al; const o = { high: h, ink: RUST, amt: .97 * al, side: RUST, sideAmt: .95 * al, depth: 26, alpha: clamp(q * 3) * clamp(al * 7), layers: 150, dark: .8 * al, shine: .3 * al }; text(ln, M, o) } }
      if (t > 29.85 && t < 32.1) { const go = leave(t, 31.72, .28); [['MB to download', 30, -385, 0, 770, 640], ['processor use|at rest', 30.5, 425, -168, 770, 304], ['frames|a second', 31, 425, 168, 770, 304]].forEach(([l, a, x, y, w, h], i) => { const s = spr(t - a + .12, 1.7, .5); if (s <= 0) return; const c = out(p(tick(t), a - .05, a + .40)); const num = i === 0 ? (SIZE * c).toFixed(1) : i === 1 ? Math.round(100 - 100 * c) + '%' : String(Math.round(60 * c)); const M = chain(T(x, y), i ? RY((1 - s) * 110) : RX((1 - s) * -110), S(.6 + .4 * s)); box(M, w, h, 54, { high: 50 * s * go, alpha: clamp(go * 7), depth: 16, ink: RUST, amt: i ? 0 : .96 * go, dark: .62 * go, shine: .3 * go }); const F = mul(M, T(0, 0, 50 * s * go + 1)), ls = l.split('|');
        if (i === 0) { text(line(num, 305, E.big, -4.6), mul(F, T(0, -45)), { align: 'center', level: .9, depth: 12, ink: INK, alpha: go }); text(line(l, 78, E.big, -.8), mul(F, T(0, 190)), { align: 'center', flat: true, ink: INK, alpha: go }) } else { text(line(num, 205, E.big, -3), mul(F, T(-340, 0)), { level: .9, depth: 9, ink: RUST, alpha: go }); ls.forEach((s, j) => text(E.small.line(s, 43), mul(F, T(36, (j - .5) * 54)), { flat: true, ink: WHITE, alpha: go * ss(a + .16, a + .32, t) })) } }) }
      if (t > 31.7) { slam('More features.', 226, -line('More features.', 226, E.big, -2.712).w / 2, -120, t, [31.87, 32], { ink: WHITE }); slam('No slowdown.', 226, -line('No slowdown.', 226, E.big, -2.712).w / 2, 160, t, [32.87, 33], { ink: RUST }) }
    }
  },
  { // Privacy
    to: 40, cam(t) { const k = io(p(t, 37.4, 38)); return chain(shake(t, [[35, .35], [36, .35], [37, .35], [37.75, .5], [38.25, .5], [38.75, 1]]), RX(mix(12, 7, k)), RY(mix(mix(-9, 7, p(t, 34, 37.5)), mix(-10, 5, p(t, 37.7, 40)), k)), T(0, 0, -mix(mix(-60, 120, p(t, 34, 37.5)), mix(-120, 60, p(t, 37.7, 40)), k) - 1500 * inn(p(t, 39.6, 40.05)))) },
    draw(t) {
      if (t < 37.75) {
        pals('dark'); const on = t < 37.5 ? ss(34.05, 34.2, t) : 0; const Y = [-.46, .02, .5]; let i = t < 35 ? 0 : t < 36 ? 1 : 2; const a = [34, 35, 36][i], q = (t - a); const w = ss(0, .22, q), y = i ? mix(Y[i - 1], Y[i], w) : Y[0], x = i ? (i % 2 ? mix(1.05, -1.1, ss(.2, 1, q)) : mix(-1.1, .9, ss(.2, 1.1, q))) : mix(-1.5, 1.05, ss(.05, .95, q)); world.amb = [mix(.03, .20, on), .78]; world.lamp = [x, y, .72, 1.05 * on]; world.light = [-x * .7 - .15, -.6, .45]; world.waves = [null, ...[35, 36, 37].map((a, i) => ripple(t, a, -.6, Y[i], .3))];
        [['No tracking.', 34.1, 35], ['No ads.', 35.05, 36], ['No data collected.', 36.05, 37]].forEach(([s, a, b], i) => { const ln = line(s, 182, E.big, -2.2); const pr = spr(t - b, 3, .5); const q = p(t, a, a + .3); if (q <= 0) return; text(ln, T(-ln.w / 2, Y[i] * 540, 0), { level: pr > 0 ? mix(.9, -1, clamp(pr)) : .9, depth: 10, ink: WHITE, amt: mix(.96, .62, clamp(pr)) }, g => ({ alpha: clamp((t - a - g.i * .02) * 8), M: T(0, 0, 60 * (1 - out(p(t, a + g.i * .02, a + .3 + g.i * .02)))) })) })
      } else {
        pals('dark', 'moss'); world.waves = [flood(t, 37.72, -.4, -.4, 1.2, .5), ripple(t, 38.25, -.3, 0, .3), ripple(t, 38.75, -.3, .45, .55)]; const k = ss(37.72, 38.9, t); world.amb = [mix(.2, .9, k), .6 * (1 - k)]; world.lamp = [mix(-1, .2, k), mix(-.6, .1, k), 1.5, mix(.9, .45, k)];
        slam('Your music.', 275, -870, -235, t, [37.6, 37.75], { ink: WHITE, from: 700 }); slam('Your server.', 275, -870, 25, t, [38.1, 38.25], { ink: WHITE, from: 700 }); slam('Yours alone.', 275, -870, 285, t, [38.6, 38.75], { ink: ORANGE, from: 1600 })
      }
    }
  },
  { // Everything it does, as keys
    to: 48, cam(t) { const k = io(p(t, 42.6, 44.2)); const u = p(t, 40, 43.6); return chain(shake(t, [[44, .8], [46, .5], [47, .5]]), T(0, 0, mix(mix(330, 150, u), -165, k)), RX(mix(mix(50, 40, u), 7, k)), RZ(mix(mix(-20, 12, u), 0, k)), RY(mix(0, Math.sin((t - 44) * .9) * 4, k)), T(-mix(mix(-330, 180, u), 0, k), -mix(mix(-370, 250, u), 0, k))) },
    draw(t) {
      pals('moss', 'teal'); world.waves = [flood(t, 39.95, 0, 0, .8, .5), ripple(t, 44, 0, 0, .6, .14), ripple(t, 46, 0, 0, .35), ripple(t, 47, 0, 0, .35)]; world.lamp = [Math.sin(t * .9), -.6, 1.3, .42]; const lx = Math.sin((t - 40) * .8); world.light = [lx * .5 - .15, -.6, .55];
      const KW = 292, KH = 150, GX = 312, GY = 178, end = inn(p(t, 47.55, 48)), items = []; KEYS.forEach((lab, i) => { const c = i % 6, r = Math.floor(i / 6), a = 40 + i * .125, s = spr(t - a, 2.6, .42); if (s <= 0) return; const wave = t > 43.9 ? hit(t, 44 + Math.hypot(c - 2.5, (r - 2) * .7) * .09, 5) : 0, tap = Math.max(hit(t, a, 5), wave, ...TAPS.filter(x => x[1] === i).map(x => t < x[0] ? 0 : hit(t, x[0], 4.5))); const h = 62 * s * (1 - .72 * tap) * (1 - end); items.push({ lab, x: (c - 2.5) * GX, y: (r - 2) * GY + 4, h: Math.max(.6, h), tap, s, al: clamp((t - a) * 40) * clamp((1 - end) * 7), end, r }) });
      for (const k of items) box(T(k.x, k.y), KW, KH, 34, { pass: 'shadow', high: k.h, depth: 12, alpha: k.al, dark: .62 * (1 - k.end), shine: .3 * (1 - k.end) }); for (const k of items) { const ink = k.tap; box(T(k.x, k.y), KW, KH, 34, { pass: 'face', high: k.h, depth: 12, ink: CORAL, amt: ink * .96, alpha: k.al }); const ls = k.lab.split('|'); ls.forEach((s, j) => text(E.small.line(s, 37), T(k.x, k.y + (j - (ls.length - 1) / 2) * 45, k.h + 1), { align: 'center', flat: true, ink: mix3(WHITE, INK, ss(.44, .54, ink)), alpha: k.al * (1 - k.end) })) }
    }
  },
  { // Nyckel
    to: 54, cam(t) { const k = out(p(t, 48, 50.5)); return chain(shake(t, [[48, 1], [50, .35]]), RX(mix(38, 13, k) - (t - 50) * .6), RY(mix(16, -5, k) + (t - 50) * 1.6), RZ(mix(8, -1, k)), T(0, 0, -mix(420, -170, k) - (t - 48) * 10)) },
    draw(t) { pals('teal', 'night'); world.waves = [flood(t, 47.95, 0, 0, .9, .7), ripple(t, 50, 0, .5, .3)]; world.lamp = [mix(-1.6, 1.2, p(t, 48, 53)), -.6, 1.2, .55]; world.light = [mix(-.75, .5, p(t, 48, 53.5)), -.6, .55]; nyckel(t, [0, 1, 2, 3, 4, 5].map(i => 48 + i * .0625), -95, { high: 130, ink: CORAL, paint: 48, ghost: 40 }); const s = 'Your new favorite audio player.'; swing(s, 92, -line(s, 92, E.big, -1.1).w / 2, 275, t, 49.4, { ink: WHITE, gap: .014 }); const l = E.small.line('For Navidrome, Jellyfin and Subsonic servers', 50); text(l, T(0, 400), { align: 'center', ink: WHITE, level: .6, depth: 2.4, alpha: ss(50.4, 50.9, t) }); const os = E.small.line('On Linux, Windows and macOS', 40); text(os, T(0, 464), { align: 'center', ink: WHITE, level: .6, depth: 2, alpha: .78 * ss(50.9, 51.4, t) }); world.fade = 1 - ss(53.1, 53.95, t) }
  }
];
const mix3 = (a, b, k) => a.map((x, i) => mix(x, b[i], k)), mul = E.mul;
const KEYS = ['Word-by-word|lyrics', 'Gapless|albums', 'Crossfade', 'Ten-band|equalizer', 'Even|loudness', 'Original|quality', 'Internet|radio', 'Sleep|timer', 'Downloads', 'Playlists', 'Genres', 'Star|ratings', 'Light|and dark', 'Less motion,|if you like', 'Media keys', 'Screen reader|support', 'Keyboard|shortcuts', 'Instant|search', 'Your year|in music', 'Discord|status', 'Plays on in|the tray', 'Updates|itself', 'Typos|forgiven', 'Colors from|the cover', 'Lyric|translations', 'Right-to-left|lyrics', 'Several|accounts', 'Navidrome', 'Jellyfin', 'Subsonic'];
const TAPS = [[45, 0], [45.25, 8], [45.5, 18], [45.75, 5], [46, 13], [46.25, 27], [46.5, 3], [46.75, 19], [47, 28], [47, 27], [47, 29], [47.25, 1], [47.25, 20]];
// Where the search part of a recorded window is: left, top, right, bottom, and its height for a width of one.
const SBOX = [.2712, .1195, .7278, .4105, (.291 * 1350) / (.4566 * 2160)];
// The equalizer has four seconds of its own, from 28 to 32. The scenes after it are written as if it weren't there.
const CURVE = [6, 4.5, 2, -1.5, -3, -1, 2.5, 4.5, 5.5, 4], BANDS = ['31', '62', '125', '250', '500', '1k', '2k', '4k', '8k', '16k'];
const EQ = {
  cam(t) { const k = io(p(t, 27.9, 29.3)), a = io(p(t, 29.12, 29.72)); return chain(shake(t, [[28, .6], [29.5, 1], [30, .22], [30.5, .22], [31, .22]]), RX(mix(mix(50, 36, k), 8, a)), RZ(mix(mix(-13, -2, k), 0, a)), RY(mix(mix(-6, 5, k), mix(7, -8, p(t, 29.5, 32)), a)), T(-mix(mix(-210, -12, k), 0, a), -mix(20, 0, a), -mix(mix(260, -165, k), 0, a))) },
  draw(t) {
    pals('navy', 'teal'); world.waves = [flood(t, 27.95, -.8, .3, .9, .5), ripple(t, 28.5, -.4, -.4, .3), ripple(t, 29.5, 0, .2, .6, .14, 2.6)]; world.lamp = [mix(-1.1, 1, p(t, 28, 29.4)), -.6, 1.3, .45]; const lx = Math.sin((t - 28) * .9 - .5); world.light = [lx * .5 - .15, -.62, .55];
    const al = leave(t, 29.16, .24); if (al > 0) {
      const X = i => (i - 4.5) * 160, Y = 195, run = 195; for (let i = 0; i < 10; i++) {
        const a = 28 + i * .125, k = spr(t - a, 2.3, .4), db = mix(-12, CURVE[i] * 1.35, k), y = Y - db / 12 * run, lit = hit(t, a, 5); box(T(X(i), Y), 34, run * 2 + 70, 17, { level: -al, depth: 11, alpha: clamp(al * 4) });
        const h = Math.abs(y - Y); if (h > 16) box(T(X(i), (y + Y) / 2), 15, h, 7, { level: 0, depth: 1, ink: ORANGE, amt: .97, alpha: clamp(al * 4) });
        const up = al * (34 + 46 * lit); box(T(X(i), y), 112, 62, 27, { pass: 'shadow', high: up, depth: 11, alpha: clamp(al * 5), dark: .7 * al }); box(T(X(i), y), 112, 62, 27, { pass: 'face', high: up, depth: 11, ink: mix3(WHITE, ORANGE, clamp(lit * 1.5)), amt: .95 * al, alpha: clamp(al * 5) });
        text(E.small.line(BANDS[i], 42), T(X(i), Y + run + 92), { align: 'center', flat: true, ink: WHITE, alpha: .85 * al }) }
      const s = 'Ten-band equalizer.'; slam(s, 168, -line(s, 168, E.big, -2.016).w / 2, -225, t, [28, 28.5], { ink: WHITE, alpha: al })
    }
    if (t > 29.1) { const s = spr(t - 29.3, 1.5, .62), go = leave(t, 31.8, .2), off = inn(p(t, 31.66, 32)); picture(chain(T(0, 170 + (1 - s) * 1200 + 1300 * off, (1 - s) * -600 - 500 * off), RX((1 - s) * 75 - 60 * off), RY(-4)), 1660, 581, 34, 'c0', { uv: [.075, .3533, .7333, .7222], thick: 18, depth: 56, sheenAt: mix(-2, 2.5, p(t, 29.6, 30.8)), sheen: .35 }); slam('Your sound.', 235, -825, -240, t, [29.5, 29.75], { ink: ORANGE, alpha: go, from: 1400 }) }
  }
};
// Search has four seconds of its own after the look, the year and Discord six each after the equalizer. They count from their own start.
const SEARCH = {
  cam(u) { return chain(shake(u, [[0, .5], [.25, .5], [2, .7], [2.75, .25]]), RX(mix(mix(24, 7, out(p(u, 0, 1))), 4, p(u, 1, 4))), RY(mix(-10, 7, p(u, 0, 4))), T(0, 0, mix(-120, 60, p(u, 0, 3.4)))) },
  draw(u) {
    pals('night', 'amber'); world.waves = [flood(u, -.05, 0, 0, .8, .5), ripple(u, 2, -.4, -.4, .4), ripple(u, 2.75, -.5, .2, .3)]; world.lamp = [mix(-1, .9, p(u, 0, 4)), -.7, 1.3, .42];
    const s = spr(u - .1, 1.5, .62), drop = inn(p(u, 3.4, 3.9)); picture(chain(T(0, 175 + (1 - s) * 1200 + drop * 1500, (1 - s) * -600 - drop * 500), RX((1 - s) * 75 - drop * 40), RY(-3)), 1560, 1560 * SBOX[4], 88, 'c0', { uv: SBOX.slice(0, 4), thick: 18, depth: 56, sheenAt: mix(-2, 2.5, p(u, .5, 1.7)), sheen: .5 });
    const a = leave(u, 1.8, .18); if (u < 2.05) slam('Just type.', 235, -815, -255, u, [0, .25], { ink: WHITE, alpha: a }); if (u > 1.8) slam('Typos are fine.', 205, -815, -255, u, [2, 2.125, 2.25], { ink: GOLD, alpha: leave(u, 3.45, .3), from: 1400 });
    const f = p(u, 3.12, 4); if (f > 0) { const k = io(clamp(f * 1.35)), e = f ** 2.6; picture(held(this.cam(u), chain(T(mix(-655, 0, k), mix(152, 0, k), mix(70, 1560, e)), RZ(-14 * Math.sin(Math.PI * k)), S(mix(.2, 1, k)))), 560, 560, mix(90, 6, k), 12, { depth: 30 * k, thick: 14 * k * (1 - e), alpha: clamp(f * 9) }) }
  }
};
const YEAR = {
  cam(u) { const b = io(p(u, 3.7, 4.25)); return chain(shake(u, [[0, .7], [.5, .5], [2, .3], [3, .3], [4, .9], [4.5, .5]]), RX(mix(mix(26, 6, out(p(u, 0, 1.2))), 4, b) + Math.sin(u * .9) * 1.1), RY(mix(mix(20, 8, out(p(u, 0, 1.2))) - u * 1.6, 5 - (u - 4) * 2.4, b)), T(0, 0, -mix(200, 0, out(p(u, 0, 1))) + 1500 * inn(p(u, 5.62, 6.04)))) },
  draw(u) {
    pals('teal', 'plum'); world.waves = [flood(u, -.05, -.4, 0, .9, .55), ripple(u, 2, .6, 0, .3), ripple(u, 3, .6, 0, .3), ripple(u, 4, -.3, .1, .6, .14, 2.6)]; world.lamp = [Math.sin(u * .8 - .8) * 1.1, -.7, 1.4, .42];
    const s = spr(u - .05, 1.35, .62), W = 1070, go = leave(u, 5.6, .34); picture(chain(T(352 + (1 - s) * 500, 5 + (1 - s) * 1500, (1 - s) * -900), RX((1 - s) * 85), RY(-13 + u * 1.5), RZ((1 - s) * 22)), W, W * .625, 26, 'c0', { thick: 18, depth: 60, alpha: go, sheenAt: mix(-2, 2.5, p((u * 1) % 2, .1, 1.1)), sheen: .8 });
    const say = (words, size, at, ink, a) => words.forEach((w, i) => slam(w, size, -850, (i - 1) * size * 1.03, u, at[i], { ink: i ? ink : WHITE, alpha: a, from: i ? 1400 : undefined }));
    if (u < 3.95) say(['Your', 'year in', 'music.'], 150, [[0], [.25, .5], [.75]], PINK, leave(u, 3.72, .2)); if (u > 3.75) say(['Made on', 'your own', 'computer.'], 118, [[4, 4.125], [4.25, 4.375], [4.5]], PINK, go);
  }
};
const SONGS = [['Slow Light', 'Oda Fenn', 12, 176, 58], ['Eleven Doors', 'Mira Okonjo-Hale', 9, 203, -2]], clock = s => Math.floor(s / 60) + ':' + String(Math.floor(s % 60)).padStart(2, '0');
const CORD = {
  cam(u) { const b = io(p(u, 3.7, 4.2)); return chain(shake(u, [[0, .7], [.5, .5], [1, .4], [4, .8], [4.5, .5], [5, .8]]), RX(mix(mix(28, 11, out(p(u, 0, 1.2))), 9, b)), RY(mix(mix(-15, 7, p(u, 0, 4)), mix(7, -7, p(u, 4, 6)), b)), T(0, 0, mix(-160, 20, out(p(u, 0, 1.4))) + (u - 1) * 8)) },
  draw(u) {
    pals('plum', 'violet'); world.waves = [flood(u, -.05, 0, 0, .8, .55), ripple(u, 1, 0, .3, .5, .14), u < 4.4 ? ripple(u, 2.5, -.7, .3, .35) : ripple(u, 4.5, .6, -.45, .35), ripple(u, 5, .6, -.45, .6, .14, 2.6)]; world.lamp = [Math.sin(u * .8 - 1) * 1.1, -.7, 1.4, .45]; const lx = Math.sin(u * .9 - .6); world.light = [lx * .5 - .15, -.62, .55];
    const a = leave(u, 3.7, .2), go = leave(u, 5.7, .26); if (u < 3.95) { slam('Now playing', 200, -815, -300, u, [0, .25], { ink: WHITE, alpha: a }); slam('on Discord.', 200, -815, -105, u, [.5, .75], { ink: LILAC, alpha: a, from: 1400 }) }
    // Off and on again: the card sinks into the sheet and comes back.
    const on = u < 4.5 ? 1 : u < 5 ? 1 - ss(4.5, 4.62, u) : spr(u - 5, 2.1, .5), seen = clamp(on * 1.4 - .2), s = spr(u - 1, 1.55, .5), W = 1500, HH = 392, high = Math.max(0, 48 * s * on * go);
    if (s > 0) {
      const M = chain(T(0, 212 + (1 - s) * 900, (1 - s) * -300), RX((1 - s) * 70)); box(M, W, HH, 58, { high, level: mix(-.8, 1, clamp(on)), depth: 14, alpha: clamp(go * 5), dark: .62 * go, shine: .3 * go }); const F = mul(M, T(0, 0, high + 1)), al = seen * go;
      const q = io(p(u, 2.38, 2.88)), n = q < .5 ? 0 : 1, turn = q < .5 ? q * 180 : (q - 1) * 180, [title, who, art, len, from] = SONGS[n], fresh = Math.abs(q * 2 - 1), sec = from + u, x0 = -W / 2 + 372, GW = W - 372 - 62;
      if (al > .01) { picture(chain(F, T(-W / 2 + 196, 0, 10 + 60 * Math.sin(Math.PI * q)), RY(turn)), 280, 280, 28, art, { depth: 16, thick: 9 * al, alpha: al });
        const word = (str, size, y, o) => text(E.small.line(str, size), mul(F, T(x0, y)), { flat: true, ink: WHITE, ...o }); word('Listening to Nyckel', 38, -122, { ink: LILAC, alpha: al }); text(line(title, 92, E.big, -1.1), mul(F, T(x0 - 3, -46)), { level: .9, depth: 5, ink: WHITE, alpha: al * fresh }); word(who, 48, 28, { alpha: .82 * al * fresh });
        const f = clamp(Math.max(0, sec) / len), y = 96; box(mul(F, T(x0 + GW / 2, y)), GW, 16, 8, { level: -1, depth: 3, alpha: al }); const fw = Math.max(16, GW * f * (n ? 1 : fresh)); box(mul(F, T(x0 + fw / 2, y)), fw, 16, 8, { level: 0, depth: 1, ink: LILAC, amt: .97, alpha: al }); word(clock(Math.max(0, sec)), 36, 146, { alpha: .8 * al }); text(E.small.line(clock(len), 36), mul(F, T(x0 + GW, 146)), { flat: true, align: 'right', ink: WHITE, alpha: .8 * al }) }
    }
    if (u > 3.75) {
      slam('Your call.', 235, -815, -232, u, [4, 4.25], { ink: WHITE, alpha: go, from: 1500 }); const k = spr(u - 3.95, 1.9, .5); if (k > 0) { const M = chain(T(560, -232 - (1 - k) * 500), S(clamp(.4 + .6 * k))), h = Math.max(0, 34 * go * k), now = clamp(on); box(M, 340, 178, 89, { level: -go, depth: 13, alpha: clamp(go * 5), ink: CORAL, amt: .96 * now }); const K = mul(M, T(mix(-81, 81, on), 0)); box(K, 140, 140, 70, { high: h, depth: 12, ink: WHITE, amt: .95, alpha: clamp(go * 5), dark: .7 * go }) }
      const nt = E.small.line('Off until you turn it on in Settings.', 36); text(nt, T(0, 455), { align: 'center', flat: true, ink: WHITE, alpha: .78 * go * ss(4.1, 4.5, u) })
    }
  }
};
const at = t => t < 12 ? [scenes.find(s => t < s.to), t] : t < 16 ? [SEARCH, t - 12] : t < 32 ? [scenes.find(s => t - 4 < s.to), t - 4] : t < 36 ? [EQ, t - 4] : t < 42 ? [YEAR, t - 36] : t < 48 ? [CORD, t - 42] : [scenes.find(s => t - 20 < s.to) ?? scenes.at(-1), t - 20]; const film = t => { const [s, u] = at(t); return s.cam(u) }; film.draw = t => { const [s, u] = at(t); s.draw(u) };

// ---- run: draws the frames it is asked for and hands them to the recorder --------------------------------
const q = new URLSearchParams(location.search); const main = async () => {
  await E.fonts('Meet Nyckl Your new favorite audio player.Soft shapes.Real depth.Light or dark.0123456789, songsReady in about a second.Every word,right on time.Hear the original.Spotify Losslesup to kHzNyckelYour files, just as they are.Gapless albums.Crossfade.Even loudness.Full quality.Ten-band equalizer.Your sound.Built in Rust.18.5%0More features.No slowdown.No tracking.No ads.No data collected.Your music.Your server.Yours alone.Just type.Typos are fine.Your year in music.Made on your own computer.Now playing on Discord.Slow LightEleven DoorsYour call.12.4', KEYS.join('').replaceAll('|', '') + "Each bar is 2,000 samples a second. Spotify's limit as announced in September 2025. What you hear depends on your sound card.MB to downloadprocessor use at restframes a secondFor Navidrome, Jellyfin and Subsonic servers0123456789kHzOn Linux, Windows and macOSListening to NyckelOda FennMira Okonjo-HaleOff until you turn it on in Settings.:"); await E.covers(20);
  const frames = q.get('at') ? q.get('at').split(',').map(x => Math.round(+x * 60)) : Array.from({ length: +q.get('to') - +q.get('from') }, (_, i) => +q.get('from') + i); const subs = +(q.get('subs') ?? 16);
  for (const f of frames) { await E.footage(clips(f / 60)); const px = E.render(film, f, subs); const r = await fetch(`/frame?n=${f}`, { method: 'POST', body: px }); if (!r.ok) throw new Error('recorder: ' + r.status) } await fetch('/done', { method: 'POST' });
};
main().catch(e => fetch('/error', { method: 'POST', body: String(e.stack ?? e) }));
