//! Colour. The whole interface is tinted by the cover art in focus: a palette is pulled out of the
//! image in OKLab, then mapped onto fixed lightness bands so text contrast never depends on the art.
use egui::Color32;
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lab { pub l: f32, pub a: f32, pub b: f32 }

fn lin(c: f32) -> f32 { if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } }
fn gam(c: f32) -> f32 { let c = c.clamp(0.0, 1.0); if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 } }

impl Lab {
    pub const fn new(l: f32, a: f32, b: f32) -> Self { Self { l, a, b } }
    pub fn lch(l: f32, c: f32, h: f32) -> Self { Self { l, a: c * h.cos(), b: c * h.sin() } }
    pub fn chroma(self) -> f32 { self.a.hypot(self.b) }
    pub fn hue(self) -> f32 { self.b.atan2(self.a) }
    pub fn mix(self, o: Lab, t: f32) -> Lab { Lab { l: self.l + (o.l - self.l) * t, a: self.a + (o.a - self.a) * t, b: self.b + (o.b - self.b) * t } }
    pub fn dist(self, o: Lab) -> f32 { ((self.l - o.l).powi(2) + (self.a - o.a).powi(2) + (self.b - o.b).powi(2)).sqrt() }
    pub fn srgb8(r: u8, g: u8, b: u8) -> Lab {
        let (r, g, b) = (lin(r as f32 / 255.0), lin(g as f32 / 255.0), lin(b as f32 / 255.0));
        let l = (0.41222147 * r + 0.53633254 * g + 0.051445995 * b).cbrt();
        let m = (0.2119035 * r + 0.6806995 * g + 0.10739696 * b).cbrt();
        let s = (0.08830246 * r + 0.28171884 * g + 0.6299787 * b).cbrt();
        Lab { l: 0.21045426 * l + 0.7936178 * m - 0.004072047 * s, a: 1.9779985 * l - 2.4285922 * m + 0.4505937 * s, b: 0.025904037 * l + 0.78277177 * m - 0.80867577 * s }
    }
    fn linear(self) -> [f32; 3] {
        let l = (self.l + 0.39633778 * self.a + 0.21580376 * self.b).powi(3);
        let m = (self.l - 0.10556135 * self.a - 0.06385417 * self.b).powi(3);
        let s = (self.l - 0.08948418 * self.a - 1.2914855 * self.b).powi(3);
        [4.0767417 * l - 3.3077116 * m + 0.23096994 * s, -1.268438 * l + 2.6097574 * m - 0.34131938 * s, -0.0041960863 * l - 0.7034186 * m + 1.7076147 * s]
    }
    /// To sRGB, pulling chroma in until the colour fits the gamut (keeps hue and lightness).
    pub fn color(self) -> Color32 {
        let mut c = self;
        for _ in 0..12 {
            if c.linear().iter().all(|v| (-0.002..=1.002).contains(v)) { break }
            c.a *= 0.9; c.b *= 0.9;
        }
        let [r, g, b] = c.linear();
        Color32::from_rgb((gam(r) * 255.0).round() as u8, (gam(g) * 255.0).round() as u8, (gam(b) * 255.0).round() as u8)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Palette { pub cols: [Lab; 4], pub accent: Lab }

impl Default for Palette { fn default() -> Self { Palette::onboarding(0) } }

/// How far a hue sits in the orange to yellow-green stretch, which turns to beige when pale and
/// brown when dark. Surfaces give up most of their colour there and leave it to the accent.
fn sallow(h: f32) -> f32 { let d = (h.to_degrees().rem_euclid(360.0) - 82.0).abs(); let t = ((d - 32.0) / 30.0).clamp(0.0, 1.0); 1.0 - t * t * (3.0 - 2.0 * t) }

impl Palette {
    /// The accent holds still through onboarding while the surface moves on a little with each answer.
    pub fn onboarding(step: usize) -> Palette { let d = 236.0 - 11.0 * step as f32; let h = |c: f32, d: f32| Lab::lch(0.5, c, d.to_radians()); Palette { cols: [h(0.08, d), h(0.09, d - 14.0), h(0.05, d + 14.0), h(0.08, d - 24.0)], accent: Lab::lch(0.70, 0.165, 0.70) } }
    pub fn extract(rgba: &[u8], w: usize, h: usize) -> Palette {
        let step = ((w * h) as f32 / 2300.0).sqrt().max(1.0) as usize;
        let mut px = Vec::with_capacity(2600);
        for y in (0..h).step_by(step) { for x in (0..w).step_by(step) {
            let i = (y * w + x) * 4;
            px.push(Lab::srgb8(rgba[i], rgba[i + 1], rgba[i + 2]));
        } }
        if px.is_empty() { return Palette::default() }
        // k-means with farthest-point seeding: deterministic and good at keeping small vivid areas.
        const K: usize = 7;
        let mut c = vec![px[px.len() / 2]];
        while c.len() < K {
            let far = px.iter().max_by(|a, b| {
                let d = |p: &Lab| c.iter().map(|q| p.dist(*q)).fold(f32::MAX, f32::min);
                d(a).total_cmp(&d(b))
            }).unwrap();
            c.push(*far);
        }
        let mut n = [0f32; K];
        for _ in 0..9 {
            let mut sum = [Lab::new(0.0, 0.0, 0.0); K];
            n = [0.0; K];
            for p in &px {
                let j = (0..K).min_by(|&a, &b| p.dist(c[a]).total_cmp(&p.dist(c[b]))).unwrap();
                sum[j].l += p.l; sum[j].a += p.a; sum[j].b += p.b; n[j] += 1.0;
            }
            for j in 0..K { if n[j] > 0.0 { c[j] = Lab::new(sum[j].l / n[j], sum[j].a / n[j], sum[j].b / n[j]) } }
        }
        let total = px.len() as f32;
        let mut ks: Vec<(Lab, f32)> = (0..K).filter(|&j| n[j] > 0.0).map(|j| (c[j], n[j] / total)).collect();
        let vivid = |k: &(Lab, f32)| (k.0.chroma() + 0.004) * k.1.powf(0.3) * (1.0 - (k.0.l - 0.66).abs() * 0.9).max(0.15);
        let accent = ks.iter().max_by(|a, b| vivid(a).total_cmp(&vivid(b))).unwrap().0;
        // Surface colours: favour area, let colourful clusters outrank big grey ones, and prefer hues
        // that set the accent off. Orange art with some teal in it gets a teal room and orange controls.
        let fit = |k: &(Lab, f32)| { let away = ((k.0.hue() - accent.hue() + PI).rem_euclid(TAU) - PI).abs() / PI; k.1.sqrt() * (0.05 + k.0.chroma()) * (1.0 + 2.2 * away) * (1.0 - 0.45 * sallow(k.0.hue())) };
        ks.sort_by(|a, b| fit(b).total_cmp(&fit(a)));
        let g = |i: usize| ks[i.min(ks.len() - 1)].0;
        Palette { cols: [g(0), g(1), g(2), g(3)], accent }
    }
    /// Eases every colour toward `to`. Returns true while visibly changing.
    pub fn approach(&mut self, to: &Palette, t: f32) -> bool {
        let mut d = self.accent.dist(to.accent);
        self.accent = self.accent.mix(to.accent, t);
        for i in 0..4 { d = d.max(self.cols[i].dist(to.cols[i])); self.cols[i] = self.cols[i].mix(to.cols[i], t) }
        if d < 0.003 { *self = *to; false } else { true }
    }
}

/// Resolved colours for one frame. `dark` is continuous so switching themes is itself a transition.
/// `accent` is for filled surfaces and carries `on_accent`; `mark` is the
/// same hue as text or a glyph, `live` as a line or bar.
/// `shade` and `shine` are the two shadows everything is moulded with, `lamp` points at the light.
#[derive(Clone, Copy)]
pub struct Theme { pub bg: [Lab; 4], pub stage: [Lab; 4], pub text: Color32, pub text2: Color32, pub text3: Color32, pub accent: Color32, pub on_accent: Color32, pub mark: Color32, pub live: Color32, pub shade: Color32, pub shade_a: f32, pub shine: Color32, pub shine_a: f32, pub dark: f32, pub lamp: egui::Vec2 }

impl Theme {
    pub fn new(p: &Palette, dark: f32) -> Theme {
        let both = |d: Lab, l: Lab| l.mix(d, dark);
        // One hue family per cover: the others are pulled toward the leading one, because opposing hues
        // turn to mud when blended. The odd one out still shows up as the accent.
        let lead = p.cols[0]; let calm = (lead.chroma() / 0.05).min(1.0);
        let hue = |i: usize| { let d = (p.cols[i].hue() - lead.hue() + PI).rem_euclid(TAU) - PI; lead.hue() + d.clamp(-0.6, 0.6) * calm };
        let pale = |h: f32, c: f32| c * (1.0 - 0.74 * sallow(h));
        // As text or fine lines, yellow has to lean toward amber or it reads as olive.
        let amber = |h: f32| { let deg = h.to_degrees().rem_euclid(360.0); let k = 1.0 - ((deg - 98.0).abs() / 42.0).min(1.0); (deg + (62.0 - deg) * k * 0.9).to_radians() };
        // Mid-dark and off-white rather than black and white: the material needs room to go both
        // darker and lighter than itself, or nothing can look raised.
        let band = |i: usize, dl: f32, dc: f32, ll: f32, lc: f32| {
            let k = p.cols[i].chroma().max(lead.chroma() * 0.6); both(Lab::lch(dl, pale(hue(i), k.min(dc)), hue(i)), Lab::lch(ll, pale(hue(i), k.min(lc)), hue(i)))
        };
        let bg = [band(0, 0.292, 0.040, 0.905, 0.030), band(1, 0.306, 0.052, 0.892, 0.044), band(2, 0.278, 0.032, 0.920, 0.020), band(3, 0.298, 0.046, 0.900, 0.038)];
        let stage = [band(0, 0.310, 0.062, 0.878, 0.052), band(1, 0.334, 0.078, 0.858, 0.070), band(2, 0.284, 0.048, 0.900, 0.036), band(3, 0.322, 0.070, 0.868, 0.062)];
        let h = hue(0); let c = lead.chroma(); let tc = pale(h, (c * 0.25).min(0.018));
        // Filled accents keep the cover's own lightness, but skip the middle where neither black nor
        // white text is readable.
        let ah = p.accent.hue(); let ac = p.accent.chroma().min(0.17); let light = p.accent.l > 0.60;
        let day = if light { p.accent.l.clamp(0.74, 0.86) } else { p.accent.l.clamp(0.44, 0.54) }; let fill = both(Lab::lch(p.accent.l.clamp(0.76, 0.88), ac, ah), Lab::lch(day, ac, ah)); let mh = amber(ah);
        Theme {
            bg, stage,
            text: both(Lab::lch(0.972, tc * 0.6, h), Lab::lch(0.225, tc * 1.4, h)).color(),
            text2: both(Lab::lch(0.840, tc, h), Lab::lch(0.395, tc, h)).color(),
            text3: both(Lab::lch(0.755, tc, h), Lab::lch(0.465, tc, h)).color(),
            accent: fill.color(),
            on_accent: if fill.l > 0.64 { Lab::lch(0.19, ac.min(0.05), ah) } else { Lab::lch(0.985, 0.006, ah) }.color(),
            mark: both(Lab::lch(p.accent.l.clamp(0.78, 0.88), ac, ah), Lab::lch(0.468, ac.min(0.16), mh)).color(),
            live: both(Lab::lch(p.accent.l.clamp(0.76, 0.88), ac, ah), Lab::lch(0.560, ac, mh)).color(),
            shade: both(Lab::lch(0.150, pale(h, c.min(0.030)), h), Lab::lch(0.690, pale(h, c.min(0.055)), h)).color(), shade_a: mix(0.62, 0.74, dark),
            shine: both(Lab::lch(0.430, pale(h, c.min(0.050)), h), Lab::lch(0.998, c.min(0.004), h)).color(), shine_a: mix(0.95, 0.48, dark),
            dark, lamp: egui::vec2(-0.707, -0.707),
        }
    }
}
fn mix(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }
pub fn alpha(c: Color32, a: f32) -> Color32 { c.gamma_multiply(a.clamp(0.0, 1.0)) }
pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 { a.lerp_to_gamma(b, t.clamp(0.0, 1.0)) }

#[cfg(test)]
mod tests {
    use super::*;
    fn lum(c: Color32) -> f32 { 0.2126 * lin(c.r() as f32 / 255.0) + 0.7152 * lin(c.g() as f32 / 255.0) + 0.0722 * lin(c.b() as f32 / 255.0) }
    fn contrast(a: Color32, b: Color32) -> f32 { let (x, y) = (lum(a).max(lum(b)), lum(a).min(lum(b))); (x + 0.05) / (y + 0.05) }
    #[test]
    fn text_is_readable_on_any_cover() {
        for dark in [0.0, 1.0] { for h in 0..24 { for l in [0.05, 0.5, 0.98] { for c in [0.0, 0.12, 0.3] {
            let k = Lab::lch(l, c, h as f32 * 0.2618);
            let t = Theme::new(&Palette { cols: [k; 4], accent: k }, dark);
            for b in t.bg { let b = b.color();
                assert!(contrast(t.text, b) >= 7.0, "text {} dark={dark} h={h} l={l} c={c}", contrast(t.text, b));
                assert!(contrast(t.text2, b) >= 4.5, "text2 {} dark={dark} h={h} l={l} c={c}", contrast(t.text2, b));
                assert!(contrast(t.text3, b) >= 4.5, "text3 {} dark={dark} h={h} l={l} c={c}", contrast(t.text3, b));
            }
            for b in t.stage { let b = b.color(); assert!(contrast(t.text, b) >= 7.0); assert!(contrast(t.text2, b) >= 4.5, "stage text2 {} dark={dark} h={h} l={l} c={c}", contrast(t.text2, b)) }
            // Accent-coloured text, on the material and on its lit, raised face.
            for b in t.bg { for up in [0u8, 6] { let b = b.color(); let b = Color32::from_rgb(b.r().saturating_add(up), b.g().saturating_add(up), b.b().saturating_add(up)); assert!(contrast(t.mark, b) >= 4.5, "mark {} dark={dark} h={h} l={l} c={c}", contrast(t.mark, b)) } }
            assert!(contrast(t.on_accent, t.accent) >= 4.5, "on_accent {} dark={dark} h={h} l={l} c={c}", contrast(t.on_accent, t.accent));
            for b in t.bg { assert!(contrast(t.live, b.color()) >= 3.0, "live {} dark={dark} h={h} l={l} c={c}", contrast(t.live, b.color())) }
            // The material has to leave room for both shadows.
            for b in t.bg { assert!(lum(t.shine) > lum(b.color()) && lum(t.shade) < lum(b.color())) }
        } } } }
    }
    #[test]
    fn oklab_round_trips() {
        for (r, g, b) in [(0, 0, 0), (255, 255, 255), (230, 60, 40), (12, 90, 200)] {
            let c = Lab::srgb8(r, g, b).color();
            assert!((c.r() as i32 - r as i32).abs() <= 2 && (c.g() as i32 - g as i32).abs() <= 2 && (c.b() as i32 - b as i32).abs() <= 2);
        }
    }
}
