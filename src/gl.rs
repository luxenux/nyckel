//! The GPU side. Everything is moulded from one sheet of material: `field` paints the sheet, `soft`
//! raises shapes out of it or presses them in, and `relief` does the same to large lettering.
use crate::color::{Lab, Theme};
use eframe::glow::{self, HasContext as _};
use egui::{Color32, PaintCallback, Painter, Pos2, Rect};
use egui_glow::{CallbackFn, ShaderVersion};
use std::sync::{Arc, Mutex};

const QUAD: &str = "uniform vec4 u_quad; out vec2 v; void main(){ vec2 c=vec2(float(gl_VertexID&1),float((gl_VertexID>>1)&1)); v=mix(u_quad.xy,u_quad.zw,c); gl_Position=vec4(v*2.0-1.0,0.0,1.0); }";

/// The sheet: four close shades folded into each other, so it reads as one material with a slow grain.
const FIELD: &str = r#"in vec2 v; out vec4 o; uniform vec3 c0,c1,c2,c3; uniform float t,aspect,energy; uniform vec4 mouse;
vec3 rgb(vec3 k){ float l=k.x+0.39633778*k.y+0.21580376*k.z, m=k.x-0.10556135*k.y-0.06385417*k.z, s=k.x-0.08948418*k.y-1.2914855*k.z; l*=l*l; m*=m*m; s*=s*s;
  vec3 c=clamp(vec3(4.0767417*l-3.3077116*m+0.23096994*s,-1.268438*l+2.6097574*m-0.34131938*s,-0.0041960863*l-0.7034186*m+1.7076147*s),0.0,1.0);
  return mix(12.92*c,1.055*pow(max(c,vec3(1e-5)),vec3(0.41666))-0.055,step(0.0031308,c)); }
void main(){
  vec2 p=(v-0.5)*vec2(aspect,1.0)*1.55; vec2 m=(mouse.xy-0.5)*vec2(aspect,1.0)*1.55;
  p-=mouse.zw*exp(-dot(p-m,p-m)*5.0);
  for(int i=1;i<5;i++){ float f=float(i);
    p+=vec2(sin(p.y*1.25*f+t*0.31+f*1.7),cos(p.x*1.10*f-t*0.27+f*2.9))*(0.46+energy*0.10)/f; }
  float a=0.5+0.5*sin(p.x*1.15+t*0.11), b=0.5+0.5*sin(p.y*1.35-t*0.09+1.2);
  a=smoothstep(0.08,0.92,a); b=smoothstep(0.10,0.90,b);
  vec3 lab=mix(mix(c0,c1,a),mix(c2,c3,a),b); lab.x+=(energy*0.016)*(a-0.3);
  o=vec4(rgb(lab),1.0); }"#;

/// Dither, shared by everything that samples the sheet, so a shape's face matches what's around it.
const GRAIN: &str = "vec3 grain(vec3 c,vec2 px){ return c+(fract(sin(dot(px,vec2(12.9898,78.233)))*43758.5453)-0.5)*(1.6/255.0); }\n";

const SHOW: &str = r#"in vec2 v; out vec4 o; uniform sampler2D tex; uniform vec2 screen; uniform vec4 fade;
void main(){ float a=clamp((v.y-fade.x)/(fade.y-fade.x),0.0,1.0); a=a*a*(3.0-2.0*a); o=vec4(grain(texture(tex,v).rgb,v*screen)*a,a); }"#;

/// A rounded box in the material. `level` runs from -1 (pressed in) through 0 (flush, invisible) to
/// 1 (raised): cast shade away from the lamp, shine toward it, and the reverse inside when pressed.
const SOFT: &str = r#"in vec2 v; out vec4 o; uniform sampler2D tex; uniform vec2 screen,lamp; uniform vec4 box,fill,shade,shine; uniform float radius,alpha,level,depth,k,dark;
float sd(vec2 p){ vec2 q=abs(p)-box.zw+radius; return length(max(q,0.0))+min(max(q.x,q.y),0.0)-radius; }
float soft(float d,float b){ float t=clamp(0.5-0.5*d/b,0.0,1.0); return t*t*(3.0-2.0*t); }
void main(){
  vec2 p=v*screen-box.xy; float d=sd(p), up=max(level,0.0), dn=max(-level,0.0);
  float e=depth*k*up, b=e*1.9+0.6;
  float hs=soft(sd(p-lamp*e),b)*shine.a*min(up*1.5,1.0), ds=soft(sd(p+lamp*e),b)*shade.a*min(up*1.5,1.0);
  vec4 c=vec4(shade.rgb*ds,ds); c=vec4(shine.rgb*hs,hs)+c*(1.0-hs);
  vec3 f=mix(texture(tex,v).rgb,fill.rgb,fill.a);
  float g=dot(p/max(box.zw,vec2(1.0)),lamp)*0.5;
  f+=g*(up*mix(0.020,0.030,dark)*(1.0+fill.a*2.0)-dn*0.022)+up*0.014*(1.0-fill.a)-dn*mix(0.018,0.026,dark);
  if(dn>0.001){ float q=depth*k*dn, w=q*1.9+0.6;
    vec3 deep=mix(shade.rgb,fill.rgb*0.45,fill.a), lit=mix(shine.rgb,mix(fill.rgb,vec3(1.0),0.4),fill.a);
    f=mix(f,deep,(1.0-soft(sd(p+lamp*q),w))*mix(shade.a,0.55,fill.a)*min(dn*1.4,1.0)); f=mix(f,lit,(1.0-soft(sd(p-lamp*q),w))*shine.a*0.85*min(dn*1.4,1.0)); }
  vec2 h=vec2(0.75,0.0), n=vec2(sd(p+h.xy)-sd(p-h.xy),sd(p+h.yx)-sd(p-h.yx)); n/=max(length(n),1e-4);
  f+=smoothstep(1.3*k,0.0,abs(d+0.75*k))*dot(n,lamp)*(up*mix(0.10,0.085,dark)-dn*0.03);
  float a=smoothstep(0.6,-0.6,d); c=vec4(grain(clamp(f,0.0,1.0),v*screen),1.0)*a+c*(1.0-a); o=c*alpha; }"#;

const BLUR: &str = r#"in vec2 v; out vec4 o; uniform sampler2D tex; uniform vec2 dir;
void main(){ vec3 c=texture(tex,v).rgb*0.2270270; c+=(texture(tex,v+dir*1.3846154).rgb+texture(tex,v-dir*1.3846154).rgb)*0.3162162; c+=(texture(tex,v+dir*3.2307692).rgb+texture(tex,v-dir*3.2307692).rgb)*0.0702703; o=vec4(c,1.0); }"#;

/// Lettering in the material. The mask holds, per pixel, coverage (r), level (g, 0.5 is flush) and
/// ink (b), so each letter can be raised, pressed and inked on its own. The lamp hangs at `lamp`:
/// shadows fall away from it, longer the further off it is.
const RELIEF: &str = r#"in vec2 v; out vec4 o; uniform sampler2D tex,mask,wide; uniform vec2 screen,lamp; uniform vec4 ink,shade,shine; uniform float depth,k,dark,alpha;
void main(){
  vec2 px=v*screen, l=lamp-px; l/=length(l)+220.0*k; vec2 u=l/screen;
  vec3 m=texture(mask,v).rgb; float r=m.r, lv=r>0.004?clamp(2.0*m.g/r-1.0,-1.0,1.0):0.0, i=r>0.004?clamp(m.b/r,0.0,1.0):0.0;
  float e=depth*k; vec3 a=texture(wide,v+u*e).rgb, b=texture(wide,v-u*e).rgb;
  float ds=clamp((2.0*a.g-a.r)*1.25,0.0,1.0)*shade.a, hs=clamp((2.0*b.g-b.r)*1.25,0.0,1.0)*shine.a;
  vec4 c=vec4(shade.rgb*ds,ds); c=vec4(shine.rgb*hs,hs)+c*(1.0-hs); vec3 base=texture(tex,v).rgb;
  float up=max(lv,0.0), dn=max(-lv,0.0), bev=0.0;
  for(int j=1;j<5;j++){ vec2 s=u*k*float(j)*mix(0.7,1.5,clamp(depth/22.0,0.0,1.0)); bev+=texture(mask,v-s).r-texture(mask,v+s).r; } bev*=0.25;
  vec3 f=mix(base,ink.rgb,i*ink.a);
  f+=bev*(up*mix(0.16,0.15,dark)-dn*0.10)+up*0.012*(1.0-i)-dn*0.022*(1.0-i);
  vec3 deep=mix(shade.rgb,ink.rgb*0.45,i*ink.a);
  f=mix(f,deep,clamp(1.0-a.r,0.0,1.0)*dn*0.95*mix(shade.a,0.6,i)); f=mix(f,shine.rgb,clamp(1.0-b.r,0.0,1.0)*dn*shine.a*0.7*(1.0-0.7*i));
  o=(vec4(grain(clamp(f,0.0,1.0),px),1.0)*r+c*(1.0-r))*alpha; }"#;

struct Target { tex: glow::Texture, fbo: glow::Framebuffer, w: i32, h: i32 }
struct Gpu { vao: glow::VertexArray, field: glow::Program, show: glow::Program, soft: glow::Program, bg: Target, screen: [u32; 2], relief: Option<Relief>, masking: bool, off: Option<glow::Framebuffer> }
/// Only exists while lettering is on screen: during onboarding, with timed lyrics, and when looking back on a year.
struct Relief { blur: glow::Program, relief: glow::Program, mask: Target, half: Target, q: [Target; 2], idle: u16 }

#[derive(Clone, Copy)]
pub struct Field { pub cols: [Lab; 4], pub time: f32, pub energy: f32, pub mouse: [f32; 4] }
/// How a shape sits in the material. `fill` replaces the material's own colour by its alpha.
#[derive(Clone, Copy)]
pub struct Soft { pub level: f32, pub depth: f32, pub shine: f32, pub fill: Color32, pub fill_a: f32 }

static GPU: Mutex<Option<Gpu>> = Mutex::new(None);
/// The window is gone, and everything made for it.
pub fn let_go() { *GPU.lock().unwrap() = None }

unsafe fn program(gl: &glow::Context, frag: &str) -> glow::Program { unsafe {
    let v = ShaderVersion::get(gl);
    let head = if v.is_embedded() { "#version 300 es\nprecision highp float;\nprecision highp int;\n" } else { "#version 140\n" };
    let p = gl.create_program().expect("create GL program");
    for (kind, src) in [(glow::VERTEX_SHADER, QUAD.to_owned()), (glow::FRAGMENT_SHADER, format!("{GRAIN}{frag}"))] {
        let s = gl.create_shader(kind).expect("create shader");
        gl.shader_source(s, &format!("{head}{src}")); gl.compile_shader(s);
        assert!(gl.get_shader_compile_status(s), "shader: {}", gl.get_shader_info_log(s));
        gl.attach_shader(p, s); gl.delete_shader(s);
    }
    gl.link_program(p);
    assert!(gl.get_program_link_status(p), "link: {}", gl.get_program_info_log(p));
    p
} }
/// `deep` keeps ten bits per channel: soft gradients band visibly in eight.
unsafe fn target(gl: &glow::Context, w: i32, h: i32, deep: bool) -> Target { unsafe {
    let (w, h) = (w.max(1), h.max(1));
    let tex = gl.create_texture().expect("texture"); gl.bind_texture(glow::TEXTURE_2D, Some(tex));
    let (fmt, ty) = if deep { (glow::RGB10_A2, glow::UNSIGNED_INT_2_10_10_10_REV) } else { (glow::RGBA8, glow::UNSIGNED_BYTE) };
    gl.tex_image_2d(glow::TEXTURE_2D, 0, fmt as i32, w, h, 0, glow::RGBA, ty, glow::PixelUnpackData::Slice(None));
    for (k, v) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] { gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32) }
    let fbo = gl.create_framebuffer().expect("framebuffer"); gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
    gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
    Target { tex, fbo, w, h }
} }
unsafe fn free(gl: &glow::Context, t: &Target) { unsafe { gl.delete_texture(t.tex); gl.delete_framebuffer(t.fbo) } }
unsafe fn uni(gl: &glow::Context, p: glow::Program, k: &str, v: &[f32]) { unsafe {
    let l = gl.get_uniform_location(p, k); let l = l.as_ref();
    match v { [a] => gl.uniform_1_f32(l, *a), [a, b] => gl.uniform_2_f32(l, *a, *b), [a, b, c] => gl.uniform_3_f32(l, *a, *b, *c), [a, b, c, d] => gl.uniform_4_f32(l, *a, *b, *c, *d), _ => unreachable!() }
} }
fn vec4(c: Color32, a: f32) -> [f32; 4] { [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, a] }

impl Gpu {
    unsafe fn new(gl: &glow::Context, s: [u32; 2]) -> Gpu { unsafe {
        Gpu { vao: gl.create_vertex_array().expect("vao"), field: program(gl, FIELD), show: program(gl, SHOW), soft: program(gl, SOFT), bg: target(gl, s[0] as i32 / 6, s[1] as i32 / 6, true), screen: s, relief: None, masking: false, off: None }
    } }
    unsafe fn resize(&mut self, gl: &glow::Context, s: [u32; 2]) { unsafe {
        if s == self.screen { return }
        free(gl, &self.bg); self.bg = target(gl, s[0] as i32 / 6, s[1] as i32 / 6, true); self.drop_relief(gl); self.screen = s;
    } }
    unsafe fn drop_relief(&mut self, gl: &glow::Context) { unsafe { if let Some(r) = self.relief.take() { for t in [&r.mask, &r.half, &r.q[0], &r.q[1]] { free(gl, t) } gl.delete_program(r.blur); gl.delete_program(r.relief) } } }
    unsafe fn quad(&self, gl: &glow::Context, p: glow::Program, q: [f32; 4]) { unsafe { uni(gl, p, "u_quad", &q); gl.bind_vertex_array(Some(self.vao)); gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4) } }
}

/// `r` in points -> (centre x, centre y from the bottom, half width, half height) in pixels.
fn boxed(r: Rect, k: f32, s: [u32; 2]) -> [f32; 4] { [r.center().x * k, s[1] as f32 - r.center().y * k, r.width() * 0.5 * k, r.height() * 0.5 * k] }

fn call(p: &Painter, f: impl Fn(&glow::Context, &mut Gpu, f32, Option<glow::Framebuffer>) + Send + Sync + 'static) {
    p.add(PaintCallback { rect: p.ctx().viewport_rect(), callback: Arc::new(CallbackFn::new(move |i, pt| {
        let gl = pt.gl(); let mut g = GPU.lock().unwrap();
        unsafe {
            let g = g.get_or_insert_with(|| Gpu::new(gl, i.screen_size_px)); let out = g.off.or(pt.intermediate_fbo()); g.resize(gl, i.screen_size_px);
            gl.active_texture(glow::TEXTURE0);
            f(gl, g, i.pixels_per_point, out);
            // While a mask is being filled, everything egui paints goes there instead of the window.
            gl.bind_framebuffer(glow::FRAMEBUFFER, if g.masking { g.relief.as_ref().map(|r| r.mask.fbo) } else { out }); gl.viewport(0, 0, g.screen[0] as i32, g.screen[1] as i32);
        }
    })) });
}

/// Repaints the sheet for this frame, at 1/6 resolution (it is all low frequencies, so this looks
/// identical and costs almost nothing), and fills the window with it.
pub fn field(p: &Painter, f: Field) {
    call(p, move |gl, g, _, out| unsafe {
        if let Some(r) = &mut g.relief { r.idle += 1; if r.idle > 600 { g.drop_relief(gl) } }
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(g.bg.fbo)); gl.viewport(0, 0, g.bg.w, g.bg.h); gl.disable(glow::SCISSOR_TEST); gl.disable(glow::BLEND);
        gl.use_program(Some(g.field));
        for (n, c) in ["c0", "c1", "c2", "c3"].iter().zip(f.cols) { uni(gl, g.field, n, &[c.l, c.a, c.b]) }
        uni(gl, g.field, "t", &[f.time]); uni(gl, g.field, "aspect", &[g.bg.w as f32 / g.bg.h as f32]); uni(gl, g.field, "energy", &[f.energy]); uni(gl, g.field, "mouse", &f.mouse);
        g.quad(gl, g.field, [0.0, 0.0, 1.0, 1.0]);
        gl.bind_framebuffer(glow::FRAMEBUFFER, out); gl.viewport(0, 0, g.screen[0] as i32, g.screen[1] as i32); gl.enable(glow::BLEND);
        gl.use_program(Some(g.show)); gl.bind_texture(glow::TEXTURE_2D, Some(g.bg.tex)); uni(gl, g.show, "screen", &[g.screen[0] as f32, g.screen[1] as f32]); uni(gl, g.show, "fade", &[-2.0, -1.0, 0.0, 0.0]);
        g.quad(gl, g.show, [0.0, 0.0, 1.0, 1.0]);
    });
}

/// Dissolves whatever is drawn so far back into the sheet, from nothing at `r`'s top edge to fully
/// covered two thirds of the way down.
pub fn dissolve(p: &Painter, r: Rect) {
    call(p, move |gl, g, k, _| unsafe {
        let (sw, sh) = (g.screen[0] as f32, g.screen[1] as f32); let b = boxed(r, k, g.screen); let (lo, hi) = ((b[1] - b[3]) / sh, (b[1] + b[3]) / sh);
        gl.use_program(Some(g.show)); gl.bind_texture(glow::TEXTURE_2D, Some(g.bg.tex)); uni(gl, g.show, "screen", &[sw, sh]); uni(gl, g.show, "fade", &[hi, mix(hi, lo, 0.66), 0.0, 0.0]);
        g.quad(gl, g.show, [(b[0] - b[2]) / sw, lo, (b[0] + b[2]) / sw, hi]);
    });
}

/// Raises, or presses in, a rounded box.
pub fn soft(p: &Painter, th: &Theme, r: Rect, radius: f32, s: Soft) {
    let alpha = p.opacity(); if alpha < 0.004 || r.width() < 1.0 || r.height() < 1.0 || (s.level.abs() < 0.004 && s.fill_a < 0.004) { return }
    if !p.clip_rect().intersects(r.expand(s.depth * 3.0)) { return }
    let radius = radius.min(r.width().min(r.height()) * 0.5); let (shade, shine, lamp, dark) = (vec4(th.shade, th.shade_a), vec4(th.shine, th.shine_a * s.shine), th.lamp, th.dark); let fill = vec4(s.fill, s.fill_a);
    call(p, move |gl, g, k, _| unsafe {
        let (sw, sh) = (g.screen[0] as f32, g.screen[1] as f32); let b = boxed(r, k, g.screen); let pr = g.soft;
        gl.use_program(Some(pr)); gl.bind_texture(glow::TEXTURE_2D, Some(g.bg.tex));
        uni(gl, pr, "screen", &[sw, sh]); uni(gl, pr, "lamp", &[lamp.x, -lamp.y]); uni(gl, pr, "box", &b); uni(gl, pr, "fill", &fill); uni(gl, pr, "shade", &shade); uni(gl, pr, "shine", &shine);
        uni(gl, pr, "radius", &[radius * k]); uni(gl, pr, "alpha", &[alpha]); uni(gl, pr, "level", &[s.level]); uni(gl, pr, "depth", &[s.depth]); uni(gl, pr, "k", &[k]); uni(gl, pr, "dark", &[dark]);
        let e = 2.0 + s.level.max(0.0) * s.depth * 3.0 * k; g.quad(gl, pr, [(b[0] - b[2] - e) / sw, (b[1] - b[3] - e) / sh, (b[0] + b[2] + e) / sw, (b[1] + b[3] + e) / sh]);
    });
}

/// A box in pixels from the bottom left, grown to the grid the small copies are made on.
fn cells(r: Rect, k: f32, s: [u32; 2], by: f32) -> [i32; 4] { let r = r.expand(by); let (w, h) = (s[0] as f32, s[1] as f32); let f = |v: f32, top: f32| (v.clamp(0.0, top) / 4.0).floor() as i32 * 4; let g = |v: f32, top: f32| (v.clamp(0.0, top) / 4.0).ceil() as i32 * 4; [f(r.left() * k, w), f(h - r.bottom() * k, h), g(r.right() * k, w), g(h - r.top() * k, h)] }
/// Starts a mask for lettering within `r`. Until `relief`, paint text only, with its colour as
/// (255, level, ink). It lands in a buffer of its own, not in the window.
pub fn relief_mask(p: &Painter, r: Rect) {
    call(p, move |gl, g, k, _| unsafe {
        let (w, h) = (g.screen[0] as i32, g.screen[1] as i32); let c = cells(r, k, g.screen, 40.0);
        if g.relief.is_none() { g.relief = Some(Relief { blur: program(gl, BLUR), relief: program(gl, RELIEF), mask: target(gl, w, h, false), half: target(gl, w / 2, h / 2, false), q: [target(gl, w / 4, h / 4, false), target(gl, w / 4, h / 4, false)], idle: 0 }) }
        let t = g.relief.as_mut().unwrap(); t.idle = 0; gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.mask.fbo)); gl.enable(glow::SCISSOR_TEST); gl.scissor(c[0], c[1], c[2] - c[0], c[3] - c[1]); gl.clear_color(0.0, 0.0, 0.0, 1.0); gl.clear(glow::COLOR_BUFFER_BIT); g.masking = true;
    });
}
/// Lays the masked lettering into what is already drawn, lit from `lamp`.
pub fn relief(p: &Painter, th: &Theme, r: Rect, ink: Color32, lamp: Pos2, depth: f32) {
    let (shade, shine, dark, ink, alpha) = (vec4(th.shade, th.shade_a), vec4(th.shine, th.shine_a), th.dark, vec4(ink, 1.0), p.opacity()); let r = r.intersect(p.clip_rect());
    call(p, move |gl, g, k, out| unsafe {
        g.masking = false; let Some(t) = &g.relief else { return }; let (w, h) = (g.screen[0] as i32, g.screen[1] as i32); let (sw, sh) = (w as f32, h as f32); let c = cells(r, k, g.screen, 40.0); gl.disable(glow::SCISSOR_TEST); if !r.is_positive() { return }
        let mut from = (&t.mask, 1); for (to, d) in [(&t.half, 2), (&t.q[0], 4)] {
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(from.0.fbo)); gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(to.fbo)); let (a, b) = (from.1, d);
            gl.blit_framebuffer(c[0] / a, c[1] / a, c[2] / a, c[3] / a, c[0] / b, c[1] / b, c[2] / b, c[3] / b, glow::COLOR_BUFFER_BIT, glow::LINEAR); from = (to, d);
        }
        let area = [c[0] as f32 / sw, c[1] as f32 / sh, c[2] as f32 / sw, c[3] as f32 / sh]; gl.disable(glow::BLEND); gl.use_program(Some(t.blur)); gl.viewport(0, 0, t.q[0].w, t.q[0].h);
        for spread in [0.05, 0.085, 0.12] { for i in 0..2 {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.q[1 - i].fbo)); gl.bind_texture(glow::TEXTURE_2D, Some(t.q[i].tex));
            let d = (spread * depth * k).max(0.35); uni(gl, t.blur, "dir", &if i == 0 { [d / t.q[0].w as f32, 0.0] } else { [0.0, d / t.q[0].h as f32] });
            g.quad(gl, t.blur, area);
        } }
        gl.enable(glow::BLEND); gl.bind_framebuffer(glow::FRAMEBUFFER, out); gl.viewport(0, 0, w, h); let pr = t.relief; gl.use_program(Some(pr));
        for (i, (n, t)) in [("tex", g.bg.tex), ("mask", t.mask.tex), ("wide", t.q[0].tex)].into_iter().enumerate() { gl.active_texture(glow::TEXTURE0 + i as u32); gl.bind_texture(glow::TEXTURE_2D, Some(t)); gl.uniform_1_i32(gl.get_uniform_location(pr, n).as_ref(), i as i32) }
        gl.active_texture(glow::TEXTURE0);
        uni(gl, pr, "screen", &[sw, sh]); uni(gl, pr, "lamp", &[lamp.x * k, sh - lamp.y * k]); uni(gl, pr, "ink", &ink); uni(gl, pr, "shade", &shade); uni(gl, pr, "shine", &shine); uni(gl, pr, "depth", &[depth]); uni(gl, pr, "k", &[k]); uni(gl, pr, "dark", &[dark]); uni(gl, pr, "alpha", &[alpha]);
        let b = boxed(r, k, g.screen); g.quad(gl, pr, [(b[0] - b[2]) / sw, (b[1] - b[3]) / sh, (b[0] + b[2]) / sw, (b[1] + b[3]) / sh]);
    });
}
fn mix(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }

/// A finished drawing that hasn't been painted yet, with the textures it needs.
pub struct Off { pub shapes: Vec<egui::ClippedPrimitive>, pub tex: egui::TexturesDelta, pub size: [u32; 2], pub scale: f32 }
/// Paints a drawing into a buffer of its own, whatever the size of the window, and hands over the pixels from the top
/// row down. It takes over the sheet for this, so nothing else can be drawn in the same frame afterwards.
pub fn off(p: &Painter, o: Off, done: impl Fn(Vec<u8>) + Send + Sync + 'static) {
    let o = Mutex::new(Some(o));
    p.add(PaintCallback { rect: p.ctx().viewport_rect(), callback: Arc::new(CallbackFn::new(move |_, pt| {
        let Some(mut o) = o.lock().unwrap().take() else { return }; let gl = pt.gl(); let [w, h] = o.size; let mut v = vec![0u8; (w * h * 4) as usize];
        let steer = |to: Option<glow::Framebuffer>| if let Some(g) = GPU.lock().unwrap().as_mut() { g.off = to };
        unsafe {
            let t = target(gl, w as i32, h as i32, false); let Ok(mut own) = egui_glow::Painter::new(gl.clone(), "", None, true) else { return free(gl, &t) }; steer(Some(t.fbo)); gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.fbo));
            own.paint_and_update_textures(o.size, o.scale, &o.shapes, &mut o.tex); own.destroy(); steer(None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.fbo)); gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1); gl.read_pixels(0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut v)));
            gl.bind_framebuffer(glow::FRAMEBUFFER, pt.intermediate_fbo()); free(gl, &t);
        }
        let row = w as usize * 4; done(v.chunks_exact(row).rev().flatten().copied().collect());
    })) });
}

/// Waits for the graphics card, so a frame's full cost can be timed.
#[cfg(feature = "capture")]
pub fn finish(p: &Painter) { call(p, |gl, _, _, _| unsafe { gl.finish() }) }
/// Reads the finished frame back (bottom row first).
#[cfg(feature = "capture")]
pub fn grab(p: &Painter, f: impl Fn(Vec<u8>, u32, u32) + Send + Sync + 'static) {
    call(p, move |gl, g, _, out| unsafe {
        let [w, h] = g.screen; let mut v = vec![0u8; (w * h * 4) as usize];
        gl.bind_framebuffer(glow::FRAMEBUFFER, out); gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
        gl.read_pixels(0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut v)));
        f(v, w, h);
    });
}
