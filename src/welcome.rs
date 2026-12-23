//! Onboarding: one question per screen, asked in type big enough to be the interface. The letters
//! are part of the surface. They rise out of it, sink under the pointer, and are lit by it.
use crate::{app::*, color::lerp, gl, motion::*, store::Tone, widgets::*};
use egui::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Step { #[default] Hello, Server, User, Pass, Wait, Look }
impl Step {
    fn lines(self) -> &'static [&'static str] {
        match self { Step::Hello => &["Nyckel"], Step::Server => &["Where is", "your music?"], Step::User => &["And who", "are you?"], Step::Pass => &["What's the", "password?"], Step::Wait => &["Opening up"], Step::Look => &["Light", "or dark?"] }
    }
    fn before(self) -> Option<Step> { match self { Step::Server => Some(Step::Hello), Step::User => Some(Step::Server), Step::Pass => Some(Step::User), _ => None } }
}
/// How long the old headline takes to sink before the next one rises.
pub const SINK: f32 = 0.26;
/// How wide a figure and the mark between thousands are in a number that counts up, for a size of one.
pub const DIGIT: f32 = 0.71;
pub const COMMA: f32 = 0.30;
/// A headline made of single letters. `even` gives every figure the same width, `wave` lets them rise and fall in
/// turn, and `sinks` starts them in the colour of the surface and inks them as they are pressed in.
pub struct Letters<'a> { pub key: Id, pub lines: &'a [&'a str], pub since: f64, pub gone: f32, pub size: f32, pub at: Pos2, pub even: bool, pub wave: bool, pub sinks: bool }

impl App {
    pub fn ask(&mut self, step: Step) { let l = &mut self.login; if l.step == step { return } l.was = Some(l.step); l.step = step; l.at = self.now; l.error = None; l.focus = true }
    fn answer(&mut self) {
        let l = &self.login; let missing = match l.step { Step::Server if l.url.trim().is_empty() => "I need your server's address first.", Step::User if l.user.trim().is_empty() => "I need your username first.", Step::Pass if l.pass.is_empty() => "I need your password first.", _ => "" };
        if !missing.is_empty() { self.login.error = Some(missing.into()); self.login.focus = true; return }
        match self.login.step { Step::Hello => self.ask(Step::Server), Step::Server => self.ask(Step::User), Step::User => self.ask(Step::Pass), Step::Pass => self.sign_in(), Step::Look => self.enter_library(), Step::Wait => {} }
    }
    /// Leaves onboarding. Reloading the fonts drops the very large letters from the glyph atlas.
    pub fn enter_library(&mut self) { self.welcome = false; self.since = self.now; self.reel_at = self.now; self.ctx.set_fonts(fonts()); }

    pub fn welcome_ui(&mut self, ui: &mut Ui) {
        let w = self.win; let calm = self.m.reduce; if self.login.busy && self.login.step == Step::Pass && self.now - self.login.busy_at > 0.3 { self.ask(Step::Wait) }
        if ui.input(|i| i.key_pressed(Key::Escape)) && let Some(s) = self.login.step.before() { if self.login.adding && self.login.step == Step::Server { self.welcome = false; self.login.adding = false; self.ctx.set_fonts(fonts()); return } self.ask(s) }
        let (step, was, at) = (self.login.step, self.login.was, self.login.at); let t = (self.now - at) as f32; let old = was.filter(|_| t < SINK && !calm); let since = at + if was.is_some() && !calm { SINK as f64 } else { 0.0 };

                let lamp = self.lamp(ui, if step == Step::Hello { 0.9 } else { 0.55 }); let th = self.th; let x0 = (w.width() * 0.075).max(56.0);

        // Lettering first: it needs the window to itself.
        let p = self.layer(ui, 1.0); gl::relief_mask(&p, w); let shown = old.unwrap_or(step); let gone = if old.is_some() { smooth(0.0, 1.0, t / SINK) } else { 0.0 }; if old.is_some() { self.m.moving = true }
        let big = shown == Step::Hello; say(ui, Id::unique("ask-title"), Rect::from_min_size(pos2(x0, w.height() * 0.14), vec2(w.width() * 0.6, w.height() * 0.3)), Role::Heading, &shown.lines().join(" ")); let size = if big { (w.width() * 0.212).min(w.height() * 0.50) } else { (w.width() * 0.108).min(w.height() * 0.185) }; let top = if big { w.height() * 0.055 } else { w.height() * 0.135 };
        self.lettering(ui, &p, Letters { key: Id::unique(("letter", shown)), lines: shown.lines(), since: if old.is_some() { 0.0 } else { since }, gone, size, at: pos2(x0 - size * if big { 0.057 } else { 0.035 }, top), even: false, wave: shown == Step::Wait, sinks: big }); gl::relief(&p, &th, w, if big { th.accent } else { th.text }, lamp, if big { 24.0 } else { 9.0 });

        // Then whatever answers it.
        let e = if old.is_some() { 1.0 - gone } else { self.m.enter(since + 0.22, 0) }; let live = old.is_none() && !self.login.busy && !self.covered(); let p = self.layer(ui, e); let rise = if old.is_some() { 0.0 } else { (1.0 - e) * 34.0 };
        if let Some(b) = step.before().filter(|_| old.is_none() || was != Some(Step::Hello)) { let c = pos2(x0 + 26.0, 62.0); if round_btn(ui, &p, &mut self.m, &th, Id::unique("ask-back"), "Back", c, 50.0, ic::ARROW_LEFT, 20.0, th.text, 1.0, None, live).click { if self.login.adding && step == Step::Server { self.welcome = false; self.login.adding = false; self.ctx.set_fonts(fonts()) } else { self.ask(b) } } }
        let small = (w.width() * 0.108).min(w.height() * 0.185); let y = (w.height() * 0.135 + small * 2.0 + 74.0).max(w.height() * 0.585) + rise;
        match shown {
            Step::Hello => {
                let y = w.height() * 0.70 + rise; let g = layout(&p, "Hi, nice to meet you :) Let's get your music playing.", (w.width() * 0.021).clamp(20.0, 32.0), 620.0, th.text, w.width() * 0.8, 2); p.galley(pos2(x0, y), g.clone(), th.text);
                if big_pill(ui, &p, &mut self.m, &th, Id::unique("start"), pos2(x0, y + g.size().y + 30.0), "", "Let's go", 76.0, true, live).0.click || live && ui.input(|i| i.key_pressed(Key::Enter)) { self.answer() }
            }
            Step::Server | Step::User | Step::Pass => {
                let (label, hint) = match shown { Step::Server => ("Server address", "music.example.com"), Step::User => ("Username", ""), _ => ("Password", "") };
                let r = Rect::from_min_size(pos2(x0, y), vec2((w.width() * 0.48).clamp(420.0, 720.0), 84.0)); text(&p, r.left_top() + vec2(4.0, -12.0), Align2::LEFT_BOTTOM, label, 17.0, 620.0, th.text2);
                let id = Id::unique(("ask", shown)); let on = ui.memory(|m| m.has_focus(id)); mould(&p, &th, r, 30.0, -1.0, 7.0); let f = self.m.flag(id.with("f"), on, SNAP); if f > 0.01 { p.rect_stroke(r, round(30.0), Stroke::new(2.5 * f, th.mark), StrokeKind::Inside); }
                let ir = r.shrink2(vec2(30.0, 0.0)); let l = &mut self.login; let (buf, secret) = match shown { Step::Server => (&mut l.url, false), Step::User => (&mut l.user, false), _ => (&mut l.pass, true) };
                if buf.is_empty() { text(&p, ir.left_center(), Align2::LEFT_CENTER, hint, 32.0, 560.0, th.text3); }
                let mut go = false; if live { let f = ui.scope(|ui| { ui.set_opacity(e); input(ui, id, label, ir, buf, 32.0, 620.0, &th, secret) }).inner; if l.focus && t > 0.05 { f.request_focus(); l.focus = false } go = f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)); if f.changed() { l.error = None } }
                let label = if shown == Step::Pass { "Connect" } else { "Continue" }; if big_pill(ui, &p, &mut self.m, &th, Id::unique("ask-go"), pos2(r.right() + 24.0, r.top()), "", label, 84.0, true, live).0.click || go { self.answer() }
                if let Some(m) = &self.login.error { icon_fill(&p, pos2(r.left() + 16.0, r.bottom() + 32.0), ic::WARNING_CIRCLE, 22.0, th.mark); text(&p, pos2(r.left() + 36.0, r.bottom() + 32.0), Align2::LEFT_CENTER, m, 18.0, 560.0, th.text); announce(ui, Id::unique("ask-error"), Rect::from_min_size(pos2(r.left(), r.bottom() + 16.0), vec2(500.0, 32.0)), m, true) }
                // Earlier answers stay in reach.
                let host = self.login.url.split("://").last().unwrap_or("").to_owned(); let mut cx = x0; for (s, g, v) in [(Step::Server, ic::HARD_DRIVES, host), (Step::User, ic::USER, self.login.user.clone())] { if (s as u8) < shown as u8 && !v.is_empty() { let (h, r) = big_pill(ui, &p, &mut self.m, &th, Id::unique(("chip", s)), pos2(cx, w.bottom() - 84.0), g, &v, 46.0, false, live); cx = r.right() + 16.0; if h.click { self.ask(s) } } }
            }
            Step::Wait => { let host = self.login.url.split("://").last().unwrap_or("").to_owned(); text(&p, pos2(x0, y - small), Align2::LEFT_TOP, &host, 24.0, 560.0, th.text2); }
            Step::Look => {
                let (tw, tall) = (((w.width() - x0 * 2.0 - 48.0) / 3.0).min(212.0), 146.0);
                for (i, (tone, g, l)) in [(Tone::Light, ic::SUN, "Light"), (Tone::Dark, ic::MOON, "Dark"), (Tone::System, ic::DESKTOP, "Match system")].into_iter().enumerate() {
                    let e = self.m.enter(since + 0.22, i * 4); let mut p = self.layer(ui, if old.is_some() { 1.0 - gone } else { e }); let r = Rect::from_min_size(pos2(x0 + i as f32 * (tw + 24.0), y - rise + (1.0 - e) * 40.0), vec2(tw, tall)); let id = Id::unique(("tone-key", i)); let h = hit(ui, id, r, live); let on = self.cfg.tone == tone; tag_on(ui, id, Role::RadioButton, l, on); let lv = level(&mut self.m, id, &h, 0.9, on); let k = self.m.flag(id, on, SNAP);
                    mould(&p, &th, r, 34.0, lv, 11.0); if h.focus { ring(&p, &th, r, 34.0) } let c = lerp(th.text2, th.mark, k); p.set_clip_rect(self.win); if on { icon_fill(&p, r.center() - vec2(0.0, 18.0), g, 46.0, c) } else { icon(&p, r.center() - vec2(0.0, 18.0), g, 44.0, c) } text(&p, r.center_bottom() - vec2(0.0, 32.0), Align2::CENTER_CENTER, l, 17.0, 620.0, th.text); if h.click { self.cfg.tone = tone; self.cfg.save() }
                }
                if big_pill(ui, &p, &mut self.m, &th, Id::unique("open"), pos2(x0, y + tall + 40.0), "", "Show me my music", 76.0, true, live).0.click || live && t > 0.6 && ui.input(|i| i.key_pressed(Key::Enter)) { self.answer() }
            }
        }
        // The surface drifts a little, so it never looks like a flat fill.
        self.flow = self.flow.max(if calm { 0.0 } else { 0.35 }); if !calm { self.ctx.request_repaint_after_secs(1.0 / 30.0) }
    }

    /// The lamp follows the pointer, `reach` of the way, and every shadow on screen follows the lamp.
    pub fn lamp(&mut self, ui: &Ui, reach: f32) -> Pos2 {
        let w = self.win; let home = pos2(w.width() * 0.10, -w.height() * 0.35); let calm = self.m.reduce; let q = ui.input(|i| i.pointer.hover_pos()).filter(|_| !calm); let to = q.map_or(home, |q| home + (q - home) * reach); let s = Spec { k: 70.0, c: 15.0 }; let lamp = pos2(self.m.to(Id::unique("lx"), to.x, s), self.m.to(Id::unique("ly"), to.y, s));
        let d = (lamp - w.center()) / ((lamp - w.center()).length() + 200.0); self.th.lamp = (d + vec2(-0.45, -0.60)).normalized(); lamp
    }
    /// Lays out one headline letter by letter into the relief mask. Each rises on its own spring while
    /// its weight runs from light to black.
    pub fn lettering(&mut self, ui: &Ui, p: &Painter, l: Letters) {
        let Letters { key, lines, since, gone, size, at, even, wave, sinks } = l;
        let q = ui.input(|i| i.pointer.hover_pos()).filter(|_| gone == 0.0); let mut n = 0;
        for (row, line) in lines.iter().enumerate() {
            let mut x = at.x; let y = at.y + row as f32 * size * 0.98;
            for ch in line.chars() {
                if ch == ' ' { x += size * 0.24; continue }
                let id = key.with(n); let k = ((self.now - since) as f32 - n as f32 * 0.032) / 0.75; let e = if self.m.reduce { 1.0 } else { ease_out(k) }; if k < 1.0 && !self.m.reduce { self.m.moving = true }
                let g = layout(p, ch.encode_utf8(&mut [0; 4]), size, (mix(300.0, 900.0, e) / 60.0).round() * 60.0, Color32::WHITE, f32::INFINITY, 1); let wide = if even { size * if ch.is_ascii_digit() { DIGIT } else { COMMA } } else { g.size().x }; let r = Rect::from_min_size(pos2(x + (wide - g.size().x) * 0.5, y), g.size()); let over = q.is_some_and(|q| r.shrink2(vec2(0.0, size * 0.12)).contains(q));
                if k < 0.0 { self.m.set(id, 0.0) } let wave = wave && !self.m.reduce; if wave { self.m.moving = true } let to = if wave { (self.now as f32 * 5.0 - n as f32 * 0.65).sin() } else if over { -1.0 } else { 1.0 };
                let lv = (self.m.from(id, 0.0, to, Spec { k: 190.0, c: if over { 24.0 } else { 14.0 } }) * (1.0 - gone)).clamp(-1.0, 1.0); let ink = if sinks { (-lv * 1.3).clamp(0.0, 1.0) } else { 1.0 };
                let mut o = p.clone(); o.multiply_opacity(smooth(0.0, 0.45, e) * (1.0 - gone)); o.galley_with_override_text_color(r.min + vec2(0.0, (1.0 - e) * size * 0.30), g, Color32::from_rgb(255, ((0.5 + 0.5 * lv) * 255.0) as u8, (ink * 255.0) as u8)); x += wide; n += 1;
            }
        }
    }
}
