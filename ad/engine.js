// Draws moulded shapes, letters and pictures on one lit sheet, in perspective, with real motion blur.
export const W = 1920, H = 1080, D = 1800;
const canvas = document.getElementById('c'); canvas.width = W; canvas.height = H;
const gl = canvas.getContext('webgl2', { antialias: false, alpha: false, preserveDrawingBuffer: true, powerPreference: 'high-performance' });
gl.getExtension('EXT_color_buffer_float'); gl.getExtension('OES_texture_float_linear');

// ---- matrices (column major) ---------------------------------------------------------------------
export const mul = (a, b) => { const o = new Float64Array(16); for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++) { let s = 0; for (let k = 0; k < 4; k++) s += a[k * 4 + r] * b[c * 4 + k]; o[c * 4 + r] = s } return o };
export const I = () => new Float64Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
export const T = (x, y, z = 0) => { const m = I(); m[12] = x; m[13] = y; m[14] = z; return m };
export const S = (x, y = x, z = 1) => { const m = I(); m[0] = x; m[5] = y; m[10] = z; return m };
const rad = Math.PI / 180;
export const RX = a => { const c = Math.cos(a * rad), s = Math.sin(a * rad), m = I(); m[5] = c; m[6] = s; m[9] = -s; m[10] = c; return m };
export const RY = a => { const c = Math.cos(a * rad), s = Math.sin(a * rad), m = I(); m[0] = c; m[2] = -s; m[8] = s; m[10] = c; return m };
export const RZ = a => { const c = Math.cos(a * rad), s = Math.sin(a * rad), m = I(); m[0] = c; m[1] = s; m[4] = -s; m[5] = c; return m };
export const chain = (...m) => m.reduce(mul);
const persp = (jx, jy) => { const n = 40, f = 20000, m = new Float64Array(16); m[0] = 2 * D / W; m[5] = -2 * D / H; m[8] = jx * 2 / W; m[9] = jy * 2 / H; m[10] = (f + n) / (n - f); m[11] = -1; m[14] = 2 * f * n / (n - f); return m };

// ---- shaders ---------------------------------------------------------------------------------------
const SHEET = `
uniform vec3 uPal[4]; uniform vec4 uWave[4]; uniform vec4 uWaveB[4]; uniform vec4 uLamp; uniform vec2 uAmb; uniform vec2 uL; uniform float uT;
vec2 scr(vec2 f){ return (f - vec2(${W / 2}., ${H / 2}.)) / ${H / 2}. * vec2(1., -1.); }
float lit(vec2 q){ vec2 d = q - uLamp.xy; return uAmb.x + uLamp.w * exp(-dot(d, d) / (uLamp.z * uLamp.z)); }
vec3 duo(vec3 a, vec3 b, vec2 q){ return mix(a, b, smoothstep(-1.5, 1.5, dot(q, vec2(.75, .55)) + .22 * sin(q.y * 1.7 + uT * .35) + .16 * sin(q.x * 1.3 - uT * .27))); }
vec3 sheet(vec2 f){
  vec2 q = scr(f); vec3 c = duo(uPal[0], uPal[1], q); vec4 w0 = uWave[0]; float r0 = length(q - w0.xy) - w0.z;
  if (w0.w != 0.) c = mix(duo(uPal[2], uPal[3], q), c, smoothstep(-.012, .012, r0));
  float s = 0.; for (int i = 0; i < 4; i++) { vec4 w = uWave[i]; if (w.w == 0.) continue; vec2 v = q - w.xy; float l = length(v); float x = (l - w.z) / uWaveB[i].x; s += -2. * x * exp(-x * x) * dot(v / max(l, 1e-3), -uL) * w.w; }
  return max(c * lit(q) * (1. + s) + s * .035 * step(0., s), 0.);
}`;
const VS = `#version 300 es
precision highp float; in vec2 q; in vec4 a0, a1, a2, b0, b1, b2, b3, b4, b5; out vec2 p; flat out vec4 B0, B1, B2, B3, B4, B5;
void main(){ B0 = b0; B1 = b1; B2 = b2; B3 = b3; B4 = b4; B5 = b5; float pad = b0.z < 1.5 ? 0. : (b1.x > .5 && b1.x < 1.5 ? b1.z * 3.2 + 4. : 3.); p = q * (b0.xy + pad); gl_Position = a0 * p.x + a1 * p.y + a2; }`;
const FS = `#version 300 es
precision highp float; precision highp sampler2DArray; in vec2 p; flat in vec4 B0, B1, B2, B3, B4, B5; out vec4 o;
uniform sampler2DArray uBig, uSmall, uArt; uniform sampler2D uC0, uC1, uC2;
${SHEET}
float box(vec2 q, vec2 h, float r){ vec2 d = abs(q) - h + r; return length(max(d, 0.)) + min(max(d.x, d.y), 0.) - r; }
// Distance to the edge of whatever this is: below zero inside.
float sd(vec2 q){
  int k = int(B0.z + .5);
  if (k == 0) return texture(uBig, vec3(q / (2. * B0.xy) + .5, B0.w)).r * B1.w;
  if (k == 1) return texture(uSmall, vec3(q / (2. * B0.xy) + .5, B0.w)).r * B1.w;
  if (k == 7) { float r = length(q); return abs(r - B5.x) - B5.y; }
  return box(q, B0.xy, B1.w);
}
vec2 slope(vec2 q){ float e = B0.z < 1.5 ? max(B1.w * 1.5, .6) : .8; vec2 g = vec2(sd(q + vec2(e, 0.)) - sd(q - vec2(e, 0.)), sd(q + vec2(0., e)) - sd(q - vec2(0., e))); return g / max(length(g), 1e-4); }
void main(){
  float mode = B1.x, level = B1.y, depth = B1.z; vec2 L = B2.xy; vec3 s = sheet(gl_FragCoord.xy); float glow = lit(scr(gl_FragCoord.xy)); float dark = mix(1., clamp(glow, 0., 1.25), uAmb.y);
  if (mode > .5 && mode < 1.5) {
    // Soft shadow away from the light, soft shine towards it.
    float off = depth * abs(level), blur = depth * 1.25 + .5; float a = smoothstep(blur, -blur, sd(p + L * off)) * B4.z, b = smoothstep(blur, -blur, sd(p - L * off * .8)) * B4.w; a *= abs(level) * B2.w; b *= abs(level) * B2.w;
    vec3 c = (s * 1.55 + .045 * glow) * b; float al = b; c = c * (1. - a) + s * .16 * a; al = al * (1. - a) + a; o = vec4(c, al); return;
  }
  float d = sd(p); float aa = max(fwidth(d), 1e-4) * .75; float cov = clamp(.5 - d / aa, 0., 1.) * B2.w; if (cov <= 0.) discard;
  int k = int(B0.z + .5); vec3 c; float ink = B3.w;
  if (mode > 1.5) { vec2 g = slope(p); float l = dot(g, L); c = mix(s * 1.25, B3.rgb * dark, ink) * (.20 + .62 * max(l, 0.) + .16 * max(-l * .4 + .2, 0.)) * mix(.55, 1.05, B4.x); o = vec4(c * cov, cov); return; }
  if (k >= 3 && k <= 6) {
    vec2 uv = mix(B5.xy, B5.zw, p / (2. * B0.xy) + .5); c = k == 3 ? texture(uArt, vec3(uv, B0.w)).rgb : k == 4 ? texture(uC0, uv).rgb : k == 5 ? texture(uC1, uv).rgb : texture(uC2, uv).rgb;
    if (B4.y > 0.) { float w = dot(p / B0.xy, normalize(vec2(1., .45))) - B4.x; vec3 c2 = k == 4 ? texture(uC1, uv).rgb : texture(uC2, uv).rgb; c = mix(c2, c, smoothstep(-.004, .004, w)); c += .5 * exp(-w * w * 900.); }
    c = mix(c, B3.rgb, ink); c *= dark * (.80 + .25 * B2.z); float sh = dot(p / B0.xy, vec2(.8, .6)) - B4.w; c += .10 * exp(-sh * sh * 9.) * B4.z;
    vec2 g = slope(p); float e = smoothstep(-3.5, -.5, d); c += e * (max(dot(g, L), 0.) * .28 - max(-dot(g, L), 0.) * .22); o = vec4(max(c, 0.) * cov, cov); return;
  }
  if (B4.y > 0.) ink = mix(B4.z, B3.w, smoothstep(B4.y, -B4.y, p.x - B4.x));
  if (k == 7) { float a = atan(p.x, -p.y); ink *= smoothstep(.02, -.02, a - B5.z); }
  vec3 face = level > 0. ? s * (1. + .16 * level * B2.z) + .012 * level * glow : s * (1. + .20 * level); c = mix(face, B3.rgb * dark, ink);
  vec2 g = slope(p); float lam = dot(g, L);
  if (level > 0.) { float w = max(depth * .42, 1.2); float e = smoothstep(-w, 0., d) * min(level, 1.); c += e * (max(lam, 0.) * (.30 * c + .07 * glow) - max(-lam, 0.) * .42 * c); }
  else if (level < 0.) { float off = depth, bl = depth * 1.1 + .5; float a = smoothstep(-bl, bl, sd(p + L * off)), b = smoothstep(-bl, bl, sd(p - L * off)); c = c * (1. - .72 * a * -level) + b * -level * (.16 * c + .05 * glow); }
  o = vec4(max(c, 0.) * cov, cov);
}`;
const FULL = `#version 300 es
in vec2 q; void main(){ gl_Position = vec4(q, 0., 1.); }`;
const BG = `#version 300 es
precision highp float; out vec4 o; ${SHEET} void main(){ o = vec4(sheet(gl_FragCoord.xy), 1.); }`;
const ADD = `#version 300 es
precision highp float; uniform sampler2D uI; uniform float uK; out vec4 o; void main(){ vec3 c = clamp(texelFetch(uI, ivec2(gl_FragCoord.xy), 0).rgb, 0., 1.4); o = vec4(pow(c, vec3(2.2)) * uK, 1.); }`;
const OUT = `#version 300 es
precision highp float; uniform sampler2D uI; uniform float uSeed; uniform vec2 uFade; out vec4 o;
float h(vec2 p){ vec3 a = fract(vec3(p.xyx) * .1031 + uSeed); a += dot(a, a.yzx + 33.33); return fract((a.x + a.y) * a.z); }
void main(){ ivec2 i = ivec2(gl_FragCoord.x, ${H - 1} - int(gl_FragCoord.y)); vec3 c = pow(texelFetch(uI, i, 0).rgb, vec3(1. / 2.2)); vec2 q = (gl_FragCoord.xy / vec2(${W}., ${H}.) - .5); c *= 1. - .42 * dot(q, q); c = mix(c, vec3(1.), uFade.y) * uFade.x;
  float n = h(gl_FragCoord.xy) + h(gl_FragCoord.xy + 71.) - 1.; o = vec4(c + n * 1.6 / 255., 1.); }`;
const prog = (v, f, at) => { const p = gl.createProgram(); for (const [t, s] of [[gl.VERTEX_SHADER, v], [gl.FRAGMENT_SHADER, f]]) { const o = gl.createShader(t); gl.shaderSource(o, s); gl.compileShader(o); if (!gl.getShaderParameter(o, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(o)); gl.attachShader(p, o) } at.forEach((n, i) => gl.bindAttribLocation(p, i, n)); gl.linkProgram(p); if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p)); const u = {}; const n = gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS); for (let i = 0; i < n; i++) { const a = gl.getActiveUniform(p, i).name.replace('[0]', ''); u[a] = gl.getUniformLocation(p, a) } return { p, u } };
const AT = ['q', 'a0', 'a1', 'a2', 'b0', 'b1', 'b2', 'b3', 'b4', 'b5']; const main = prog(VS, FS, AT), bg = prog(FULL, BG, ['q']), add = prog(FULL, ADD, ['q']), fin = prog(FULL, OUT, ['q']);

// ---- buffers ---------------------------------------------------------------------------------------
const N = 36, MAX = 24000, data = new Float32Array(N * MAX); let count = 0;
const quad = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, quad); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
const inst = gl.createBuffer(); const vao = gl.createVertexArray(); gl.bindVertexArray(vao); gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
gl.bindBuffer(gl.ARRAY_BUFFER, inst); gl.bufferData(gl.ARRAY_BUFFER, data.byteLength, gl.STREAM_DRAW); for (let i = 1; i < 10; i++) { gl.enableVertexAttribArray(i); gl.vertexAttribPointer(i, 4, gl.FLOAT, false, N * 4, (i - 1) * 16); gl.vertexAttribDivisor(i, 1) }
const flat = gl.createVertexArray(); gl.bindVertexArray(flat); gl.bindBuffer(gl.ARRAY_BUFFER, quad); gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
const target = f => { const t = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, t); gl.texStorage2D(gl.TEXTURE_2D, 1, f, W, H); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST); const b = gl.createFramebuffer(); gl.bindFramebuffer(gl.FRAMEBUFFER, b); gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, t, 0); return { t, b } };
const sub = target(gl.RGBA16F), sum = target(gl.RGBA32F), last = target(gl.RGBA8);

// ---- letters: distance fields made from the font -----------------------------------------------------
const edt = (f, n, m) => { // squared distance transform, columns then rows
  const pass = (g, len, off, step, v, z, d) => { let k = 0; v[0] = 0; z[0] = -1e20; z[1] = 1e20; for (let q = 0; q < len; q++) d[q] = g[off + q * step]; for (let q = 1; q < len; q++) { let s; do { const r = v[k]; s = (d[q] + q * q - d[r] - r * r) / (2 * q - 2 * r) } while (s <= z[k] && --k > -1); k++; v[k] = q; z[k] = s; z[k + 1] = 1e20 } k = 0; for (let q = 0; q < len; q++) { while (z[k + 1] < q) k++; const r = v[k]; g[off + q * step] = (q - r) * (q - r) + d[r] } };
  const L = Math.max(n, m), v = new Int32Array(L), z = new Float64Array(L + 1), d = new Float64Array(L); for (let x = 0; x < n; x++) pass(f, m, x, n, v, z, d); for (let y = 0; y < m; y++) pass(f, n, y * n, 1, v, z, d) };
class Font {
  constructor(weight, px, pad, tile, unit) { Object.assign(this, { weight, px, pad, tile, unit, at: new Map() }); const c = document.createElement('canvas'); c.width = c.height = tile; this.c = c.getContext('2d', { willReadFrequently: true }); this.c.font = `${weight} ${px}px Rubik`; this.c.textBaseline = 'alphabetic'; }
  load(chars) {
    chars = [...new Set(chars)].filter(c => c !== ' '); const n = this.tile; this.tex = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D_ARRAY, this.tex); gl.texStorage3D(gl.TEXTURE_2D_ARRAY, Math.floor(Math.log2(n)) + 1, gl.R16F, n, n, chars.length);
    const base = Math.round(n * .5 + this.px * .35); this.base = base; const out = new Float32Array(n * n), a = new Float64Array(n * n), b = new Float64Array(n * n);
    chars.forEach((ch, i) => { this.c.fillStyle = '#000'; this.c.fillRect(0, 0, n, n); this.c.fillStyle = '#fff'; const w = this.c.measureText(ch).width; this.c.fillText(ch, n / 2 - w / 2, base); const px = this.c.getImageData(0, 0, n, n).data;
      for (let k = 0; k < n * n; k++) { const v = px[k * 4] / 255; a[k] = v === 1 ? 0 : v === 0 ? 1e20 : Math.max(0, .5 - v) ** 2; b[k] = v === 0 ? 0 : v === 1 ? 1e20 : Math.max(0, v - .5) ** 2 } edt(a, n, n); edt(b, n, n); for (let k = 0; k < n * n; k++) out[k] = Math.sqrt(a[k]) - Math.sqrt(b[k]);
      gl.texSubImage3D(gl.TEXTURE_2D_ARRAY, 0, 0, 0, i, n, n, 1, gl.RED, gl.FLOAT, out); this.at.set(ch, i) });
    gl.generateMipmap(gl.TEXTURE_2D_ARRAY); gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR); gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE); gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  }
  /// Places a line of text: letters with their centres, measured from the left end of the baseline.
  line(str, size, track = 0) { const key = str + '|' + size + '|' + track; this.memo ??= new Map(); if (this.memo.has(key)) return this.memo.get(key); const k = size / this.px, m = s => this.c.measureText(s).width; const out = []; let word = 0; const cs = [...str]; cs.forEach((ch, i) => { const w = m(ch); const x = m(cs.slice(0, i + 1).join('')) - w; if (ch === ' ') { word++; return } out.push({ ch, i: out.length, word, x: (x + w / 2) * k + track * i, w: w * k }) }); const r = { g: out, w: m(str) * k + track * (cs.length - 1), size, k, font: this, words: word + 1 }; this.memo.set(key, r); return r }
}
export let big, small;
export const fonts = async (bigChars, smallChars) => { const f = new FontFace('Rubik', 'url(Rubik.ttf)', { weight: '300 900' }); await f.load(); document.fonts.add(f); big = new Font(900, 360, 90, 640, 0); small = new Font(600, 120, 28, 224, 1); big.load(bigChars); small.load(smallChars) };

// ---- pictures and footage -------------------------------------------------------------------------
let art; export const covers = async (n, size = 1000) => { art = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D_ARRAY, art); gl.texStorage3D(gl.TEXTURE_2D_ARRAY, 10, gl.RGBA8, size, size, n); await Promise.all([...Array(n).keys()].map(async i => { const b = await createImageBitmap(await (await fetch(`/covers/${String(i).padStart(2, '0')}.jpg`)).blob()); gl.bindTexture(gl.TEXTURE_2D_ARRAY, art); gl.texSubImage3D(gl.TEXTURE_2D_ARRAY, 0, 0, 0, i, size, size, 1, gl.RGBA, gl.UNSIGNED_BYTE, b) })); gl.bindTexture(gl.TEXTURE_2D_ARRAY, art); gl.generateMipmap(gl.TEXTURE_2D_ARRAY); gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR) };
const aniso = gl.getExtension('EXT_texture_filter_anisotropic'); const slots = [0, 1, 2].map(() => { const t = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, t); gl.texStorage2D(gl.TEXTURE_2D, 11, gl.RGBA8, 2160, 1350); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE); if (aniso) gl.texParameterf(gl.TEXTURE_2D, aniso.TEXTURE_MAX_ANISOTROPY_EXT, 8); return { t, has: '' } });
export const footage = async list => { await Promise.all(list.map(async ([clip, frame], i) => { const key = `${clip}/${String(Math.max(1, Math.round(frame))).padStart(4, '0')}.jpg`; if (slots[i].has === key) return; const r = await fetch('/clips/' + key); if (!r.ok) throw new Error('missing ' + key); const b = await createImageBitmap(await r.blob()); gl.bindTexture(gl.TEXTURE_2D, slots[i].t); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, gl.RGBA, gl.UNSIGNED_BYTE, b); gl.generateMipmap(gl.TEXTURE_2D); slots[i].has = key; b.close() })) };

// ---- the scene being built ------------------------------------------------------------------------
let vp; export const world = { pal: null, waves: [], lamp: [0, 0, 1, 0], amb: [1, 0], light: [-.52, -.62, .59], fade: 1, white: 0 };
const put = (M, half, kind, layer, mode, level, depth, k, alpha, ink, inkAmt, e, uv) => {
  if (count >= MAX || alpha <= .002) return; const m = mul(vp, M); const o = count++ * N; for (let r = 0; r < 4; r++) { data[o + r] = m[r]; data[o + 4 + r] = m[4 + r]; data[o + 8 + r] = m[12 + r] }
  const [x, y, z] = world.light; const lx = Math.hypot(M[0], M[1], M[2]) || 1, ly = Math.hypot(M[4], M[5], M[6]) || 1; let a = (M[0] * x + M[1] * y + M[2] * z) / lx, b = (M[4] * x + M[5] * y + M[6] * z) / ly; const l = Math.hypot(a, b) || 1; const nz = Math.sqrt(Math.max(0, 1 - Math.min(1, a * a + b * b))); a /= l; b /= l;
  data.set([half[0], half[1], kind, layer, mode, level, depth, k, a, b, nz, alpha, ink[0], ink[1], ink[2], inkAmt, e[0], e[1], e[2], e[3], uv[0], uv[1], uv[2], uv[3]], o + 12);
};
const NO = [0, 0, 0, 0], WHITE = [.965, .985, .98]; export const hex = s => [1, 3, 5].map(i => parseInt(s.slice(i, i + 2), 16) / 255);
/// One letter. `M` puts the centre of the letter's box in the world; the baseline sits `.35` of the size below it.
export const glyph = (ln, g, M, o = {}) => {
  const f = ln.font, half = f.tile / 2 * ln.k, lay = f.at.get(g.ch); if (lay === undefined) throw new Error('no letter ' + g.ch); const a = o.alpha ?? 1, lv = o.level ?? 0, dp = o.depth ?? ln.size * .035, ink = o.ink ?? WHITE, amt = o.amt ?? 1, h = o.high ?? 0;
  if (o.pass !== 'face' && (lv > 0 || h > 0)) put(M, [half, half], f.unit, lay, 1, h > 0 ? 1 : lv, Math.min(h > 0 ? Math.max(h * .55, dp) : dp, f.pad * ln.k * .62), ln.k, a, ink, 0, [0, 0, o.dark ?? .62, o.shine ?? .30], NO);
  if (o.pass === 'shadow') return;
  if (h > .5) { const n = Math.min(o.layers ?? 90, Math.ceil(h / 1.1)); for (let i = 0; i < n; i++) put(mul(M, T(0, 0, h * i / n)), [half, half], f.unit, lay, 2, 0, 0, ln.k, a, o.side ?? ink, o.sideAmt ?? amt, [i / n, 0, 0, 0], NO) }
  put(h > 0 ? mul(M, T(0, 0, h)) : M, [half, half], f.unit, lay, 0, h > 0 ? 1 : lv, dp, ln.k, a, ink, amt, o.fill ? [o.fill[0], o.fill[1], o.dry ?? .35, 0] : NO, NO);
};
/// A whole line. `each(g)` returns what is different about a letter: {M, alpha, level, ...}.
export const text = (ln, M, o = {}, each) => { const x0 = o.align === 'center' ? -ln.w / 2 : o.align === 'right' ? -ln.w : 0; const list = ln.g.map(g => { const e = each ? each(g) : {}; return e && [g, chain(M, T(x0 + g.x, 0), ...(e.M ? [e.M] : [])), { ...o, ...e }] }).filter(Boolean); if (!o.flat) for (const [g, m, e] of list) glyph(ln, g, m, { ...e, pass: 'shadow' }); for (const [g, m, e] of list) glyph(ln, g, m, { ...e, pass: 'face' }) };
export const box = (M, w, h, r, o = {}) => { const lv = o.level ?? 1, dp = o.depth ?? 12, a = o.alpha ?? 1, hi = o.high ?? 0; if (o.pass !== 'face' && (lv > 0 || hi > 0)) put(M, [w / 2, h / 2], 2, 0, 1, hi > 0 ? 1 : lv, hi > 0 ? Math.max(hi * .5, dp) : dp, r, a, WHITE, 0, [0, 0, o.dark ?? .62, o.shine ?? .30], NO); if (o.pass === 'shadow') return; if (hi > .5) { const n = Math.min(o.layers ?? 40, Math.ceil(hi / 1.4)); for (let i = 0; i < n; i++) put(mul(M, T(0, 0, hi * i / n)), [w / 2, h / 2], 2, 0, 2, 0, 0, r, a, o.ink ?? WHITE, o.amt ?? 0, [i / n, 0, 0, 0], NO) } put(hi > 0 ? mul(M, T(0, 0, hi)) : M, [w / 2, h / 2], 2, 0, 0, lv, dp, r, a, o.ink ?? WHITE, o.amt ?? 0, o.fill ? [o.fill[0], o.fill[1], o.dry ?? 0, 0] : NO, NO) };
export const ring = (M, r, w, o = {}) => put(M, [r + w + 2, r + w + 2], 7, 0, 0, o.level ?? 0, o.depth ?? 4, 0, o.alpha ?? 1, o.ink ?? WHITE, o.amt ?? 1, NO, [r, w, o.to ?? 9, 0]);
/// A picture: `src` is a cover number, or 'c0' to 'c2' for footage. `wipe` shows the next footage slot behind a moving edge.
export const picture = (M, w, h, r, src, o = {}) => { const k = typeof src === 'number' ? 3 : 4 + +src[1], uv = o.uv ?? [0, 0, 1, 1], a = o.alpha ?? 1, dp = o.depth ?? 26; if (dp > 0) put(M, [w / 2, h / 2], 2, 0, 1, 1, dp, r, a, WHITE, 0, [0, 0, o.dark ?? .72, o.shine ?? .22], NO); const t = o.thick ?? 0; if (t > .5) { const n = Math.ceil(t / 1.4); for (let i = 0; i < n; i++) put(mul(M, T(0, 0, -t + t * i / n)), [w / 2, h / 2], 2, 0, 2, 0, 0, r, a, WHITE, 0, [i / n, 0, 0, 0], NO) } put(M, [w / 2, h / 2], k, k === 3 ? src : 0, 0, 1, 2, r, a, o.ink ?? WHITE, o.amt ?? 0, [o.wipe ?? 0, o.wipe === undefined ? 0 : 1, o.sheen ?? .6, o.sheenAt ?? 0], uv) };

// ---- rendering --------------------------------------------------------------------------------------
const setSheet = (u, t) => { gl.uniform3fv(u.uPal, world.pal.flat()); const w = new Float32Array(16), b = new Float32Array(16); world.waves.slice(0, 4).forEach((x, i) => { if (x) { w.set([x.x, x.y, x.r, x.a], i * 4); b[i * 4] = x.w } }); gl.uniform4fv(u.uWave, w); gl.uniform4fv(u.uWaveB, b); gl.uniform4fv(u.uLamp, world.lamp); gl.uniform2fv(u.uAmb, world.amb); const l = Math.hypot(world.light[0], world.light[1]) || 1; gl.uniform2f(u.uL, world.light[0] / l, world.light[1] / l); gl.uniform1f(u.uT, t) };
const halton = (i, b) => { let f = 1, r = 0; while (i > 0) { f /= b; r += f * (i % b); i = Math.floor(i / b) } return r };
export const render = (film, frame, subs = 16, shutter = .55) => {
  gl.bindFramebuffer(gl.FRAMEBUFFER, sum.b); gl.viewport(0, 0, W, H); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT); let fade = 1, white = 0;
  for (let j = 0; j < subs; j++) {
    const t = (frame + (subs > 1 ? j / subs * shutter : 0)) / 60; count = 0; Object.assign(world, { waves: [], lamp: [-.9, -.8, 1.7, .32], amb: [.86, 0], light: [-.52, -.62, .59], fade: 1, white: 0 }); const cam = film(t); vp = chain(persp(halton(j + 1, 2) - .5, halton(j + 1, 3) - .5), T(0, 0, -D), cam); film.draw(t); fade = world.fade; white = world.white;
    gl.bindFramebuffer(gl.FRAMEBUFFER, sub.b); gl.disable(gl.BLEND); gl.useProgram(bg.p); setSheet(bg.u, t); gl.bindVertexArray(flat); gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    if (count) { gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA); gl.useProgram(main.p); setSheet(main.u, t); [[gl.TEXTURE_2D_ARRAY, big.tex, 'uBig'], [gl.TEXTURE_2D_ARRAY, small.tex, 'uSmall'], [gl.TEXTURE_2D_ARRAY, art, 'uArt'], [gl.TEXTURE_2D, slots[0].t, 'uC0'], [gl.TEXTURE_2D, slots[1].t, 'uC1'], [gl.TEXTURE_2D, slots[2].t, 'uC2']].forEach(([k, x, n], i) => { gl.activeTexture(gl.TEXTURE0 + i); gl.bindTexture(k, x); gl.uniform1i(main.u[n], i) }); gl.activeTexture(gl.TEXTURE0); gl.bindVertexArray(vao); gl.bindBuffer(gl.ARRAY_BUFFER, inst); gl.bufferSubData(gl.ARRAY_BUFFER, 0, data, 0, count * N); gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, count) }
    gl.bindFramebuffer(gl.FRAMEBUFFER, sum.b); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE); gl.useProgram(add.p); gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, sub.t); gl.uniform1i(add.u.uI, 0); gl.uniform1f(add.u.uK, 1 / subs); gl.bindVertexArray(flat); gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  }
  gl.bindFramebuffer(gl.FRAMEBUFFER, last.b); gl.disable(gl.BLEND); gl.useProgram(fin.p); gl.bindTexture(gl.TEXTURE_2D, sum.t); gl.uniform1i(fin.u.uI, 0); gl.uniform1f(fin.u.uSeed, (frame * .6180339) % 1); gl.uniform2f(fin.u.uFade, fade, white); gl.bindVertexArray(flat); gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  const px = new Uint8Array(W * H * 4); gl.readPixels(0, 0, W, H, gl.RGBA, gl.UNSIGNED_BYTE, px); const e = gl.getError(); if (e) throw new Error('gl error ' + e); return px;
};
