//! Lyrics on the stage. The words lie in the surface. Each one takes ink and rises as it is sung,
//! long notes ripple letter by letter, and the line sinks back once it is over.
use crate::{app::*, gl, lyrics::{Line, Lyrics}, motion::*, script, widgets::*};
use egui::*;
use std::sync::Arc;

/// How long the view stays where it was scrolled to before it follows the song again.
const STAY: f64 = 3.5;

impl App {
    /// The song's position, smoothed: the sound card reports it in steps, and those show in the ink.
    pub fn tick(&mut self) -> f32 {
        let at = self.at(); let gone = at - self.beat_t; if !self.playing || self.scrub.is_some() || gone.abs() > 0.3 { self.beat_t = at } else if self.beat_n != self.m.frame { self.beat_t += self.dt + (gone - self.dt) * (self.dt * 5.0).min(1.0) } self.beat_n = self.m.frame; 
        // What has been handed to the sound card is heard about 0.07 seconds later. The words come a touch early, as singing along needs.
        self.beat_t + self.cfg.nudge - 0.04
    }
    pub fn words_now(&self) -> Option<Arc<Lyrics>> { let s = self.song()?; self.lyrics.as_ref().filter(|l| l.0 == s.id && !l.1.lines.is_empty()).map(|l| l.1.clone()) }

    /// `size` is the height of the lettering; `a` fades the whole view.
    pub fn sing_ui(&mut self, ui: &mut Ui, p: &Painter, r: Rect, l: &Lyrics, size: f32, live: bool) {
        let t = self.tick(); let (on, at) = if l.synced { l.active(t) } else { (vec![], None) }; let th = self.th; let calm = self.m.reduce; let key = self.queue.get(self.qi).map_or(0, |q| q.uid); let vid = Id::unique(("sing", key)); let wide = r.width();
        if l.synced && self.playing && !on.is_empty() { self.m.moving = true }
        // Heights first. A rest takes up room only while it lasts.
        let gap = size * 0.62; let small = size * 0.62; let under = (size * 0.50).max(15.0); let gloss = self.cfg.gloss; let mut y = 0.0; let mut rows = Vec::with_capacity(l.lines.len());
        for (i, x) in l.lines.iter().enumerate() {
            let lit = self.m.flag(vid.with(("on", i)), on.contains(&i), Spec { k: 150.0, c: 23.0 }).clamp(0.0, 1.0); if x.rest { rows.push((y, vec![], lit)); y += (size * 1.1 + gap) * lit; continue }
            let room = wide * if l.lines.iter().any(|l| l.far) { 0.84 } else { 0.97 }; let mut gs = vec![verse(p, &x.text, size, 780.0, room)]; let mut h = gs[0].size().y;
            for (s, z, w) in [(x.back.as_ref().map(|b| b.text.as_str()), small, 640.0), (Some(x.said.as_str()).filter(|_| gloss), under, 520.0), (Some(x.means.as_str()).filter(|_| gloss), under, 520.0)] { let g = verse(p, s.unwrap_or(""), z, w, room); if s.is_some_and(|s| !s.is_empty()) { h += g.size().y + size * 0.10 } gs.push(g) }
            rows.push((y, gs, lit)); y += h + gap;
        }
        let total = y; let hold = r.height() * if l.synced { if r.height() > 420.0 { 0.30 } else { 0.22 } } else { 0.0 };
        // Follow the song unless someone is reading ahead.
        let to = at.map_or(0.0, |i| rows[i].0); let s = &mut self.sing_y; s.max = (total - r.height() * 0.6).max(0.0); let before = s.seen; if live { wheel(ui, r, s, self.now) } if self.sing_y.seen != before && self.sing_free.is_none() { let from = self.m.peek(vid.with("all")).unwrap_or(to); self.sing_y.y = Spring::at(from); self.sing_y.to = (from + self.sing_y.to - self.sing_was).clamp(0.0, self.sing_y.max) }
        if self.sing_y.seen != before { self.sing_free = Some(self.now) } if l.synced && let Some(f) = self.sing_free && self.playing { if self.now - f > STAY { self.sing_free = None } else { self.ctx.request_repaint_after_secs(0.2) } }
        let free = self.sing_free.is_some() || !l.synced; if free { let dt = self.dt; if calm { self.sing_y.y = Spring::at(self.sing_y.to) } else if self.sing_y.y.step(self.sing_y.to, Spec { k: 260.0, c: 32.0 }, dt) { self.m.moving = true } self.m.set(vid.with("all"), self.sing_y.y.x) } else { self.sing_y.to = to; self.sing_y.y = Spring::at(to) } self.sing_was = self.sing_y.to;
        let all = if free { self.sing_y.y.x } else { self.m.to(vid.with("all"), to, Spec { k: 105.0, c: 19.0 }) }; let clip = Rect::from_min_max(pos2(r.left() - size, r.top()), pos2(r.right() + size, r.bottom())).intersect(p.clip_rect()); let ground = p.with_clip_rect(clip); let mut mask = ground.clone(); mask.set_opacity(1.0);
        let edge = |y: f32| smooth(r.top() + size * 0.35, r.top() + size * 1.5, y) * smooth(r.bottom() - size * 0.35, r.bottom() - size * 1.7, y); let mut rests = vec![]; let mut plain = vec![]; gl::relief_mask(&ground, clip);
        for (i, x) in l.lines.iter().enumerate() {
            // Lines further down follow a moment later, so the page moves like cloth rather than a board.
            let (y0, gs, lit) = &rows[i]; let far = at.map_or(0, |a| i.abs_diff(a)); let id = vid.with(("y", i)); let off = if free || calm { self.m.set(id, all); all } else { let k = mix(150.0, 62.0, (i.saturating_sub(at.unwrap_or(0)) as f32 / 7.0).min(1.0)); self.m.from(id, all, to, Spec { k, c: 1.86 * k.sqrt() }) };
            let top = r.top() + hold + y0 - off; if x.rest { if *lit > 0.01 { rests.push((x, top, *lit)) } continue } let h: f32 = gs.iter().map(|g| g.size().y).sum::<f32>() + size * 0.3; if top > r.bottom() + 40.0 || top + h < r.top() - 40.0 { if live && l.synced && reader() { plain.push((i, Rect::NOTHING)) } continue }
            let width = gs.iter().map(|g| g.size().x).fold(0.0, f32::max); let right = x.far != rtl(&x.text); let b = Rect::from_min_size(pos2(if right { r.right() - width } else { r.left() }, top), vec2(width, h - size * 0.3)); let hid = vid.with(("line", i)); let hit = hit(ui, hid, b.expand2(vec2(10.0, gap * 0.35)).intersect(r), live && l.synced); let hot = self.m.flag(hid, hit.over || hit.focus, SNAP); if hit.click { self.seek(x.at - self.cfg.nudge); self.sing_free = None } if hit.gained && !hit.over { self.sing_free = Some(self.now); self.sing_y.to = *y0 }
            tag(ui, hid, Role::Button, &x.text); if hit.focus { plain.push((i, b)) }
            let past = at.is_some_and(|a| i < a) && !on.contains(&i); let rest = if !l.synced { 0.94 } else if past { 0.40 } else { mix(0.62, 0.42, (far as f32 / 6.0).min(1.0)) }; let rest = mix(rest, 0.86, hot * (1.0 - lit)); let grow = if calm || !l.synced { 1.0 } else { mix(0.955, 1.0, *lit) }; let pin = pos2(if right { b.right() } else { b.left() }, b.center().y); let mut y = top;
            for (k, g) in gs.iter().enumerate() {
                if k > 0 { if g.text().is_empty() { continue } y += size * 0.10 } let part = match k { 0 => Some(x), 1 => x.back.as_deref(), _ => None }; let q = pos2(if right { b.right() - g.size().x } else { b.left() }, y); let base = if k == 0 { rest } else { rest * mix(0.80, 1.0, *lit * (k > 1) as u8 as f32) };
                let whole = match part { Some(w) if !w.words.is_empty() => None, _ => Some(mix(base, if k == 0 { 1.0 } else { 0.86 }, *lit)) }; self.ink(&mask, g, q, &Pen { size: if k == 0 { size } else { small }, t, lit: *lit, base, whole, line: part, grow, pin, calm, fade: &edge }); y += g.size().y;
            }
        }
        gl::relief(&ground, &th, clip, th.text, clip.center() + th.lamp * 5000.0, size * 0.115);
        let turned = l.lines.iter().find(|l| !l.rest).is_some_and(|l| rtl(&l.text)); for (x, y, k) in rests { self.breathe(&ground, pos2(if turned { r.right() - size * 1.58 } else { r.left() + size * 0.34 }, y + size * 0.55), size, t, x, k * edge(y + size * 0.5)) }
        for (i, b) in plain { if b.is_positive() { ring(&ground, &th, b.expand(4.0), 14.0) } else { let id = vid.with(("line", i)); let b = Rect::from_min_size(pos2(r.left(), if i < at.unwrap_or(0) { r.top() } else { r.bottom() - 2.0 }), vec2(2.0, 1.0)); if hit(ui, id, b, true).click { self.seek(l.lines[i].at) } tag(ui, id, Role::Button, &l.lines[i].text) } }
        // A way back while reading ahead.
        let show = self.m.flag(vid.with("back"), l.synced && self.sing_free.is_some() && at.is_some_and(|i| (rows[i].0 - all).abs() > size * 1.5), SNAP); if show > 0.02 { let mut q = p.clone(); q.multiply_opacity(show); let w = pill_w(p, "", "Back to the song", 44.0); if big_pill(ui, &q, &mut self.m, &th, vid.with("back-b"), pos2(r.right() - w, r.bottom() - 48.0), "", "Back to the song", 44.0, false, live && show > 0.5).0.click { self.sing_free = None } }
    }

    /// Three wells that fill and rise in turn, counting down to the next line.
    fn breathe(&mut self, p: &Painter, c: Pos2, size: f32, t: f32, x: &Line, a: f32) {
        let k = ((t - x.at) / (x.end - x.at).max(0.1)).clamp(0.0, 1.0); let th = self.th; let mut p = p.clone(); p.multiply_opacity(a); let swell = if self.m.reduce { 0.0 } else { (t * 2.1).sin() * 0.05 }; let last = smooth(x.end - 0.5, x.end - 0.05, t);
        for i in 0..3 { let f = smooth(i as f32 / 3.0, (i + 1) as f32 / 3.0, k); let d = size * (0.36 + 0.06 * f + swell * f) * (1.0 + 0.25 * last); gl::soft(&p, &th, Rect::from_center_size(c + vec2(i as f32 * size * 0.62, 0.0), Vec2::splat(d)), d, gl::Soft { level: mix(-1.0, 1.0, f), depth: size * 0.09, shine: 1.0, fill: th.text, fill_a: f * 0.9 }); }
    }

    /// Puts one block of text into the mask, letter by letter.
    fn ink(&self, p: &Painter, g: &Arc<Galley>, at: Pos2, pen: &Pen) {
        let k = p.pixels_per_point(); let snap = pos2((at.x * k).round() / k, (at.y * k).round() / k); let slip = at - snap; let mut out = Galley::clone(g); let mut byte = 0; let flip = rtl(g.text()); let mut nth_word = 0; let words = pen.line.map_or(&[][..], |l| &l.words[..]);
        for row in &mut out.rows {
            let o = row.pos.to_vec2() + snap.to_vec2(); let place = row.pos; let row = Arc::make_mut(&mut row.row); let first = row.visuals.glyph_vertex_range.start; let mut quad = 0; let mut spans: Vec<(usize, f32, f32, usize, usize)> = vec![]; let mut of = Vec::with_capacity(row.glyphs.len());
            // Letters are counted off against the text, except where that is not possible.
            let spots = if flip && pen.whole.is_none() { spots(&row.glyphs, g.text(), &mut nth_word) } else { vec![] };
            if pen.whole.is_none() { for (n, gl) in row.glyphs.iter().enumerate() {
                let here = spots.get(n).copied().unwrap_or(byte); let w = words.partition_point(|w| w.to <= here); let w = if words.get(w).is_some_and(|x| x.from <= here) { w } else { usize::MAX }; of.push(w); if w != usize::MAX { let (a, b) = (gl.pos.x, gl.pos.x + gl.advance_width); match spans.last_mut() { Some(s) if s.0 == w => { s.1 = s.1.min(a); s.2 = s.2.max(b); s.4 = n } _ => spans.push((w, a, b, n, n)) } } byte += gl.chr.len_utf8() } }
            let fade = (pen.fade)(place.y + snap.y + row.size.y * 0.5); let verts = &mut row.visuals.mesh.vertices;
            for (n, gl) in row.glyphs.iter().enumerate() {
                if gl.uv_rect.is_nothing() { continue } let v0 = first + quad * 4; quad += 1; if v0 + 4 > verts.len() { break } let mid = gl.pos.x + gl.advance_width * 0.5; let mut move_by = Vec2::ZERO; let mut scale = 1.0; let mut about = pos2(mid, gl.pos.y); let mut level = 0.0; let mut wet: Option<(f32, f32, f32)> = None; let whole = pen.whole;
                if whole.is_some() { level = pen.lit * 0.72 } else if let Some(s) = of.get(n).filter(|w| **w != usize::MAX).and_then(|w| spans.iter().find(|s| s.0 == *w)) {
                    let w = &words[s.0]; let long = w.end - w.at; let rise = smooth(w.at - 0.05, w.at + 0.16, pen.t); let fall = smooth(w.end, w.end + 0.6, pen.t); let hot = rise * (1.0 - fall);
                    // The ink runs through the word in the time it is sung, with a soft edge.
                    let soft = pen.size * 0.55; let run = if pen.calm { (pen.t >= w.at) as u8 as f32 } else { ((pen.t - w.at) / long).clamp(0.0, 1.0) }; let back = row.glyphs[s.3..=s.4].iter().any(|g| turns(g.chr)); let far = run * (s.2 - s.1 + soft * 2.0); wet = Some(if back { (s.2 + soft - far, soft, -1.0) } else { (s.1 - soft + far, soft, 1.0) }); level = pen.lit * mix(mix(-0.30, 1.0, rise), 0.62, fall);
                    if !pen.calm { move_by.y = -pen.size * 0.030 * hot; scale = 1.0 + 0.022 * hot; about = pos2((s.1 + s.2) * 0.5, gl.pos.y);
                        // A held note travels through the word: each letter swells as it passes.
                        let held = smooth(0.85, 2.2, long) * pen.lit; let n_in = row.glyphs[s.3..=s.4].iter().filter(|g| !g.uv_rect.is_nothing()).count() as f32; let nth = (if back { s.2 - mid } else { mid - s.1 } / (s.2 - s.1).max(1.0) * n_in - 0.5).max(0.0); if held > 0.0 && n_in < 15.0 { let u = ((pen.t - w.at) / long * (n_in + 1.5) - nth - 0.6) / 1.5; let bump = (-u * u).exp() * held * hot; move_by.y -= pen.size * 0.060 * bump; move_by.x += (mid - about.x) * 0.045 * hot * held; scale += 0.075 * bump; about = pos2(mid, gl.pos.y); level += 0.35 * bump } }
                }
                let ink = |x: f32| whole.unwrap_or_else(|| { let dry = pen.base.max(0.5); mix(pen.base, wet.map_or(dry, |(edge, soft, way)| mix(dry, 1.0, smooth(-soft, soft, (edge - x) * way))), pen.lit) }); let c = |x: f32| (x.clamp(0.0, 1.0) * fade * 255.0).round() as u8;
                for v in &mut verts[v0..v0 + 4] { v.color = Color32::from_rgba_premultiplied(c(1.0), c(0.5 + 0.5 * level.clamp(-1.0, 1.0)), c(ink(v.pos.x)), c(1.0)); let q = about + (v.pos - about) * scale + move_by + o; v.pos = (pen.pin + (q - pen.pin) * pen.grow + slip) - o; }
            }
            row.visuals.mesh_bounds = row.visuals.mesh_bounds.expand(pen.size * 0.25);
        }
        p.add(Shape::Text(epaint::TextShape::new(snap, Arc::new(out), Color32::WHITE)));
    }
}
/// Where in the text each letter of a right-to-left row stands. Such words are drawn back to front and
/// carry invisible extra letters, so they are matched word by word, using the spaces between them.
fn spots(row: &[epaint::text::Glyph], text: &str, nth: &mut usize) -> Vec<usize> {
    let mut out = vec![usize::MAX; row.len()]; let mut i = 0;
    while i < row.len() {
        if row[i].chr == ' ' { *nth += 1; i += 1; continue }
        let mut j = i; while j < row.len() && row[j].chr != ' ' { j += 1 }
        let start = text.split(' ').take(*nth).map(|w| w.len() + 1).sum::<usize>(); let word = text.split(' ').nth(*nth).unwrap_or_default(); let at: Vec<usize> = word.char_indices().map(|c| c.0).collect(); let back = word.chars().any(turns);
        let seen: Vec<usize> = (i..j).filter(|k| !row[*k].uv_rect.is_nothing()).collect(); for (k, n) in seen.iter().enumerate() { let k = if back { seen.len() - 1 - k } else { k }; if let Some(b) = at.get(k * at.len() / seen.len()) { out[*n] = start + b } }
        i = j;
    }
    if row.last().is_some_and(|g| g.chr != ' ') { *nth += 1 } out
}
/// Lays out a line to be sung. Spaces are set wider than usual, so words have room to swell.
fn verse(p: &Painter, s: &str, size: f32, weight: f32, max: f32) -> Arc<Galley> {
    let face = script::face(s, weight); let fmt = |gap: f32| TextFormat { font_id: FontId::new(size, face.clone()), color: Color32::WHITE, coords: epaint::text::VariationCoords::new([(b"wght", weight)]), extra_letter_spacing: gap, line_height: Some(size * if size > 26.0 { 1.12 } else { 1.3 }), ..Default::default() };
    let mut j = text::LayoutJob::default(); let tight = if size > 26.0 { -size * 0.014 } else { 0.0 }; let mut rest = s; while let Some(i) = rest.find(' ') { j.append(&rest[..i], 0.0, fmt(tight)); j.append(" ", 0.0, fmt(size * 0.055)); rest = &rest[i + 1..] } j.append(rest, 0.0, fmt(tight)); j.wrap.max_width = max; let g = p.layout_job(j); if rtl(s) { turn(g) } else { g }
}
/// Letters of scripts written from right to left.
fn turns(c: char) -> bool { matches!(c as u32, 0x590..=0x8FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF) }
fn rtl(s: &str) -> bool { s.chars().find(|c| c.is_alphabetic()).is_some_and(turns) }
/// Words are set one by one, left to right. This puts them in reading order for right-to-left scripts,
/// against the right edge. Neighbouring words of another script keep their own order.
fn turn(g: Arc<Galley>) -> Arc<Galley> {
    let wide = g.size().x; let mut g = Arc::unwrap_or_clone(g);
    for row in &mut g.rows {
        let row = Arc::make_mut(&mut row.row); let mut runs: Vec<(usize, usize, bool)> = vec![]; let mut i = 0;
        while i < row.glyphs.len() { let gap = row.glyphs[i].chr == ' '; let mut j = i + 1; while j < row.glyphs.len() && (row.glyphs[j].chr == ' ') == gap { j += 1 } let ltr = !gap && !row.glyphs[i..j].iter().any(|g| turns(g.chr)); let n = runs.len(); if ltr && n >= 2 && runs[n - 2].2 { runs.truncate(n - 1); runs[n - 2].1 = j } else { runs.push((i, j, ltr)) } i = j }
        let mut shift = vec![0.0; row.glyphs.len()]; for (a, b, _) in runs { let x0 = row.glyphs[a..b].iter().map(|g| g.pos.x).fold(f32::MAX, f32::min); let x1 = row.glyphs[a..b].iter().map(|g| g.pos.x + g.advance_width).fold(f32::MIN, f32::max); shift[a..b].fill(wide - x0 - x1) }
        let mut v = row.visuals.glyph_vertex_range.start; for (g, dx) in row.glyphs.iter_mut().zip(shift) { g.pos.x += dx; if g.uv_rect.is_nothing() { continue } if let Some(q) = row.visuals.mesh.vertices.get_mut(v..v + 4) { for q in q { q.pos.x += dx } } v += 4 }
        row.visuals.mesh_bounds = row.visuals.mesh.calc_bounds();
    }
    Arc::new(g)
}
/// How a block of text stands at this moment. `whole` is the ink of text without word times.
struct Pen<'a> { size: f32, t: f32, lit: f32, base: f32, whole: Option<f32>, line: Option<&'a Line>, grow: f32, pin: Pos2, calm: bool, fade: &'a dyn Fn(f32) -> f32 }
