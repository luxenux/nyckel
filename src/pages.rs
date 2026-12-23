//! The browsing screens.
use crate::{api::*, app::*, color::{alpha, lerp}, covers::Size, diary::Moment, hello::hello, motion::*, overlay::{Dialog, Thing}, widgets::*};
use egui::*;
use std::sync::Arc;

const TILT: f32 = 0.20;
const GRID_GAP: f32 = 32.0;

pub fn grid_layout(width: f32, want: f32) -> (usize, f32, f32) {
    let cols = (((width + GRID_GAP) / (want + GRID_GAP)).round() as usize).max(2);
    let side = (width - GRID_GAP * (cols - 1) as f32) / cols as f32;
    (cols, side, side + 86.0)
}

impl App {
    pub fn pages_ui(&mut self, ui: &mut Ui, stage: f32) {
        // Opening the queue doesn't cover the page, it makes room: everything reflows into what's left.
        let left = 132.0; let push = (400.0 * self.m.peek(Id::unique("queue")).unwrap_or(0.0)).min((self.win.width() - left - 620.0).max(0.0)) * (1.0 - stage); let r = Rect::from_min_max(pos2(self.win.left() + left, self.win.top()), self.win.max - vec2(56.0 + push, 0.0));
        let free = !self.covered() && !self.stage && stage < 0.5;
        if stage > 0.985 { return }
        if let Some((old, since, at)) = self.prev.clone() { let a = 1.0 - ((self.now - at) as f32 / 0.15).min(1.0); if a > 0.0 { let v = View { r, a, live: false, old: true, since, p: self.layer(ui, a) }; self.page_ui(ui, &old, &v) } }
        let v = View { r, a: 1.0, live: free, old: false, since: self.since, p: self.layer(ui, 1.0) }; let page = self.page();
        // Settings needs nothing from the server, and is where to go when the server can't be reached.
        if page != Page::Settings { if let Some(e) = self.lib.error.clone() { self.trouble(ui, &v, &e); return } if !self.lib.ready { self.skeleton(&v); return } }
        self.page_ui(ui, &page, &v); self.scrollbar(ui, &page, &v);
        if self.stack.len() > 1 {
            let e = self.m.enter(self.since, 0); let c = pos2(r.left() + 22.0, 46.0); let mut p = v.p.clone(); p.set_opacity(e);
            if round_btn(ui, &p, &mut self.m, &self.th, Id::unique("back"), "Back", c, 44.0, ic::ARROW_LEFT, 18.0, self.th.text, 1.0, None, v.live).click { self.back() }
        }
    }
    fn page_ui(&mut self, ui: &mut Ui, page: &Page, v: &View) {
        match page { Page::Home => self.home(ui, v), Page::Albums => self.albums(ui, v), Page::Artists => self.artists(ui, v), Page::Songs => self.songs(ui, v), Page::Genres => self.genres(ui, v), Page::Playlists => self.playlists(ui, v), Page::Radio => self.radio(ui, v), Page::Settings => self.settings(ui, v), Page::Genre(_) | Page::Artist(_) => self.album_and_songs(ui, v, page), Page::Album(_) | Page::List(_) => self.collection(ui, v, page), Page::Found(q) => self.found(ui, v, q) }
    }
    fn trouble(&mut self, ui: &Ui, v: &View, e: &str) {
        let y = self.win.center().y - 70.0; text(&v.p, pos2(v.r.left(), y), Align2::LEFT_TOP, "I can't reach your music", 56.0, 860.0, self.th.text); text(&v.p, pos2(v.r.left(), y + 74.0), Align2::LEFT_TOP, e, 18.0, 430.0, self.th.text2); announce(ui, Id::unique("trouble"), Rect::from_min_size(pos2(v.r.left(), y), vec2(700.0, 100.0)), &format!("I can't reach your music. {e}"), true);
        if pill_btn(ui, &v.p, &mut self.m, &self.th, Id::unique("retry"), pos2(v.r.left(), y + 118.0), "", "Try again", true, true).0.click { self.refresh() }
    }
    fn skeleton(&mut self, v: &View) {
        let f = (v.r.height() * 0.36).clamp(230.0, 380.0); let mut x = v.r.left(); let t = (self.now * 2.2).sin() as f32 * 0.5 + 0.5; self.m.moving = true;
        for i in 0..7 { let s = if i == 0 { f } else { f * 0.62 }; mould(&v.p, &self.th, Rect::from_min_size(pos2(x, 64.0 + f - s), Vec2::splat(s)), 22.0, -0.35 - 0.45 * t, 8.0); x += s + 26.0 }
        for (i, w) in [300.0, 180.0].iter().enumerate() { mould(&v.p, &self.th, Rect::from_min_size(pos2(v.r.left() + 82.0, 64.0 + f + 40.0 + i as f32 * 42.0), vec2(*w, if i == 0 { 28.0 } else { 16.0 })), 14.0, -0.35 - 0.45 * t, 3.5); }
    }

    // ---- home: the reel --------------------------------------------------------------------------
    fn home(&mut self, ui: &mut Ui, v: &View) {
        let items = { let n = self.lib.newest.clone(); self.resolve(&n) }; let recent = self.recently_played();
        let f = (v.r.height() * 0.36).clamp(230.0, 400.0); let small = f * 0.62; let gap = 34.0; let top = 56.0;
        let picks = self.lib.random.clone(); let list_n = picks.len().min(8); let invite = self.invited().filter(|_| !recent.is_empty()); let y1 = top + f + 176.0; let y2 = y1 + if invite.is_some() { 142.0 } else { 0.0 }; let y3 = y2 + if recent.is_empty() { 0.0 } else { 298.0 };
        let sy = self.scroll(ui, &Page::Home, v.r, y3 + 60.0 + list_n.div_ceil(2) as f32 * 64.0 + 150.0, v.live); let o = -sy; let th = self.th;
        // Said once and then left standing, at most until the hour is over.
        let time = Moment::now(); if self.lib.recalled && self.hello.as_ref().is_none_or(|h| h.0 != time.hour) { let last = if self.dj.fresh() && recent.is_empty() { None } else { Some(recent.first().map_or("", |a| a.name.as_str())) }; let (head, line) = hello(&time, self.mood, last); self.hello = Some((time.hour, head, line)) }
        if !items.is_empty() {
            // Beside the big cover and above the small ones there is always room.
            if let Some((_, head, line)) = self.hello.clone() { let e = self.m.from(Id::unique("hello-in"), 0.0, 1.0, SOFT).clamp(0.0, 1.0); let mut p = v.p.clone(); p.multiply_opacity(e); let x = v.r.left() + f + gap; let most = v.r.right() - x; let room = f - small; let size = (room * 0.36).clamp(28.0, 46.0); let wide = layout(&p, head, size, 840.0, th.text, f32::INFINITY, 1).size().x; let size = size * (most / wide).min(1.0); let y = top + o + (room - size * 1.2 - 34.0).max(0.0) * 0.42 + (1.0 - e) * 14.0;
                let r = text(&p, pos2(x, y), Align2::LEFT_TOP, head, size, 840.0, th.text); text_in(&p, pos2(x + 1.0, r.bottom() + 4.0), Align2::LEFT_TOP, &line, 17.0, 440.0, th.text2, most); if !v.old { say(ui, Id::unique("hello"), Rect::from_min_size(pos2(x, y), vec2(most, size + 30.0)), Role::Label, &format!("{head} {line}")) } }
            let last = (items.len() - 1) as f32; let zone = Rect::from_min_max(pos2(v.r.left() - 60.0, top + o - 10.0), pos2(self.win.right(), top + f + o + 10.0));
            let h = sense(ui, Id::unique("reel"), zone, v.live, TOUCH);
            if v.live {
                let dx = ui.input(|i| i.pointer.delta().x); let vel = ui.input(|i| i.pointer.velocity().x); let step = small + gap;
                if h.start { self.reel_drag = Some((self.reel.x, 0.0)) }
                if let Some((at, moved)) = self.reel_drag { if h.down || h.over && !h.stop { let n = moved - dx / step; self.reel_drag = Some((at, n)); self.reel.x = (at + n).clamp(-0.35, last + 0.35); self.reel.v = 0.0; self.m.moving = true } if h.stop { self.reel_drag = None; let fling = self.reel.x - vel / step * 0.16; self.reel_to = fling.round().clamp(0.0, last); self.reel.v = -vel / step } }
                let side: f32 = ui.input(|i| if i.pointer.hover_pos().is_some_and(|p| zone.contains(p)) { i.events.iter().map(|e| match e { Event::MouseWheel { unit, delta, modifiers, .. } => { let d = if modifiers.shift { delta.x + delta.y } else { delta.x }; if *unit == MouseWheelUnit::Point { d / 160.0 } else { d } } _ => 0.0 }).sum() } else { 0.0 });
                if side != 0.0 { self.reel_to = (self.reel_to - side).clamp(0.0, last) }
            }
            if self.reel_drag.is_none() && v.live { let to = self.reel_to.round().clamp(0.0, last); if self.m.reduce { self.reel = Spring::at(to) } else if self.reel.step(to, FLOW, self.dt) { self.m.moving = true } }
            let pos = self.reel.x; let lean = (self.reel.v * 0.035).clamp(-0.16, 0.16); let cx = v.r.left() + f * 0.5; let floor = top + f + o;
            for pass in 0..2 { for (i, a) in items.iter().enumerate() {
                let d = i as f32 - pos; let near = 1.0 - smooth(0.0, 1.0, d.abs()); let first = d.abs() < 0.5; if (pass == 1) != first { continue }
                let s = small + (f - small) * near; let x = cx + d.signum() * (d.abs().min(1.0) * (f * 0.5 + small * 0.5 + gap) + (d.abs() - 1.0).max(0.0) * (small + gap));
                if x - s * 0.5 > self.win.right() + 40.0 || x + s < 0.0 { continue }
                let e = self.m.enter(self.reel_at.max(v.since), i.abs_diff(pos.round() as usize) * 2); let fade = smooth(-1.25, -0.35, d); if fade * e < 0.01 { continue }
                let r = Rect::from_min_size(pos2(x - s * 0.5 + (1.0 - e) * 90.0, floor - s), Vec2::splat(s)); let id = Id::unique(("reel", &a.id)); let hh = hit(ui, id, r, v.live && fade > 0.5); tag(ui, id, Role::Button, &format!("{} by {}", a.name, a.artist)); if hh.gained && !hh.over { self.reel_to = i as f32 }
                let hv = self.m.flag(id, hh.over, SNAP); let tilt = self.tilt(ui, id, r, hh.over && self.reel_drag.is_none()); let r = r.translate(vec2(0.0, -5.0 * hv)); let rad = 14.0 + 8.0 * near; let skip = self.flying.as_ref() == Some(&a.id) && v.old;
                if skip { continue } // The one in focus is mounted on a raised plate; the rest just rest on the surface.
                let vis = e * fade * v.a; if near > 0.01 { let mut q = v.p.clone(); q.multiply_opacity(e * fade); mould(&q, &th, r.expand(14.0 * near), rad + 14.0 * near, near, 13.0) } cast(&v.p, &th, r, rad, 0.0, (9.0 + 4.0 * hv) * (1.0 - near), vis);
                self.cover(&v.p, &a.cover, Slab { rect: r, radius: rad, rot: 0.0, tilt: tilt + vec2(lean, 0.0) }, if near > 0.5 { Size::L } else { Size::M }, e * fade);
                if hh.click { if first { self.go(Page::Album(a.id.clone()), Some((a.id.clone(), r))) } else { self.reel_to = i as f32 } } if hh.focus { ring(&v.p, &th, r, rad) } if hh.alt { self.open_menu(hh.at.filter(|_| hh.over).unwrap_or(r.center()), Thing::Album(a.clone())) }
            } }
            let i = (self.reel_to.round().max(0.0) as usize).min(items.len() - 1); if i != self.reel_seen { self.reel_seen = i; self.reel_at = self.reel_at.min(self.now - 9.0); self.m.set(Id::unique("reel-text"), 0.0) }
            let a = &items[i]; let t = self.m.from(Id::unique("reel-text"), 0.0, 1.0, SOFT).clamp(0.0, 1.0); let mut p = v.p.clone(); p.multiply_opacity(t); let ty = floor + 40.0 + (1.0 - t) * 14.0;
            let c = pos2(v.r.left() + 34.0, floor + 80.0); if self.big_play(ui, &v.p, Id::unique("reel-play"), c, 68.0, false, v.live) { self.play_page(Page::Album(a.id.clone()), false) }
            let r = text_in(&p, pos2(v.r.left() + 92.0, ty), Align2::LEFT_TOP, &a.name, 54.0, 860.0, th.text, v.r.width() - 100.0); if !v.old { say(ui, Id::unique("page-title"), r, Role::Heading, &a.name) } self.link(ui, &p, pos2(r.left() + 2.0, r.bottom() + 2.0), &a.artist, 18.0, &a.artist_id, v.live, v.r.width() * 0.5);
        } else { text(&v.p, pos2(v.r.left(), 110.0 + o), Align2::LEFT_TOP, "It's a little quiet in here", 56.0, 860.0, th.text); text(&v.p, pos2(v.r.left(), 182.0 + o), Align2::LEFT_TOP, "Add some music to your server and let it scan. I'll have it ready for you right here.", 17.0, 430.0, th.text2); }
        if let Some(year) = invite {
            let e = self.m.enter(v.since, 3); let mut p = v.p.clone(); p.multiply_opacity(e); let r = Rect::from_min_size(pos2(v.r.left() - 6.0, y1 - 8.0 + o + (1.0 - e) * 26.0), vec2(v.r.width() + 12.0, 104.0)); mould(&p, &th, r, 34.0, 0.9, 9.0);
            let n = text(&p, r.left_center() + vec2(32.0, 0.0), Align2::LEFT_CENTER, &year.to_string(), 54.0, 900.0, th.mark); let x = n.right() + 26.0; let head = text(&p, pos2(x, r.center().y - 13.0), Align2::LEFT_CENTER, "Your year in music", 21.0, 760.0, th.text); say(ui, Id::unique("home-year"), head, Role::Heading, &format!("{year}: your year in music")); text(&p, pos2(x, r.center().y + 15.0), Align2::LEFT_CENTER, "All the songs that were there for you.", 15.0, 440.0, th.text2);
            let c = pos2(r.right() - 40.0, r.center().y); let w = pill_w(&p, "", "Look back", 48.0); if pill_btn(ui, &p, &mut self.m, &th, Id::unique("home-look"), pos2(c.x - 30.0 - w, c.y - 24.0), "", "Look back", true, v.live).0.click { self.look_back(year) } if round_btn(ui, &p, &mut self.m, &th, Id::unique("home-look-x"), "Put away", c, 36.0, ic::X, 15.0, th.text2, 0.0, None, v.live).click { self.cfg.past = year; self.cfg.save(); self.note("No problem. It's in Settings whenever you feel like it") }
        }
        if !recent.is_empty() {
            text(&v.p, pos2(v.r.left(), y2 + o), Align2::LEFT_TOP, "Recently played", 24.0, 780.0, th.text); say(ui, Id::unique("home-recent"), Rect::from_min_size(pos2(v.r.left(), y2 + o), vec2(200.0, 28.0)), Role::Heading, "Recently played"); let s = 148.0; let n = ((v.r.width() + 24.0) / (s + 24.0)) as usize;
            for (i, a) in recent.iter().take(n).enumerate() { let e = self.m.enter(v.since, i + 4); let r = Rect::from_min_size(pos2(v.r.left() + i as f32 * (s + 24.0), y2 + o + 50.0 + (1.0 - e) * 26.0), Vec2::splat(s)); self.card(ui, v, &Page::Home, "recent", a, r, e) }
        }
        if list_n > 0 {
            text(&v.p, pos2(v.r.left(), y3 + o), Align2::LEFT_TOP, "Picked for you", 24.0, 780.0, th.text); say(ui, Id::unique("home-random"), Rect::from_min_size(pos2(v.r.left(), y3 + o), vec2(200.0, 28.0)), Role::Heading, "Picked for you"); let w = (v.r.width() - 32.0) * 0.5; let half = list_n.div_ceil(2);
            for (i, s) in picks.iter().take(list_n).enumerate() { let r = Rect::from_min_size(pos2(v.r.left() - 10.0 + (i / half) as f32 * (w + 32.0), y3 + o + 48.0 + (i % half) as f32 * 64.0), vec2(w + 10.0, 60.0)); if self.mini_row(ui, v, "pick", i, s, r) { self.play_all(&picks, i, false) } }
        }
    }
    pub fn tilt(&mut self, ui: &Ui, id: Id, r: Rect, on: bool) -> Vec2 {
        let t = if on { ui.input(|i| i.pointer.hover_pos()).map_or(Vec2::ZERO, |q| (q - r.center()) / r.size() * TILT) } else { Vec2::ZERO }; let s = Spec { k: 170.0, c: 17.0 }; vec2(self.m.to(id.with("tx"), t.x, s), self.m.to(id.with("ty"), t.y, s))
    }
    pub fn big_play(&mut self, ui: &Ui, p: &Painter, id: Id, c: Pos2, d: f32, on: bool, live: bool) -> bool {
        let r = Rect::from_center_size(c, Vec2::splat(d)); let h = hit(ui, id, r, live); tag(ui, id, Role::Button, if on { "Pause" } else { "Play" }); let th = self.th; let o = self.m.flag(id.with("o"), h.over, BOUNCE); let q = self.m.flag(id.with("d"), h.down, SNAP); let t = self.m.flag(id.with("t"), on, SNAP); let lv = self.m.to(id.with("lv"), if h.down { -1.0 } else if h.over { 1.15 } else if on { 0.55 } else { 1.0 }, PRESS).clamp(-1.0, 1.3); let k = d * 0.5 * (1.0 + 0.04 * o - 0.03 * q);
        mould_in(p, &th, Rect::from_center_size(c, Vec2::splat(k * 2.0)), k, lv, d * 0.11, th.accent); if h.focus { ring(p, &th, r, d * 0.5) } play_glyph(p, c, d * 0.30 * (1.0 - 0.06 * q), t, th.on_accent); h.click
    }
    pub fn link(&mut self, ui: &Ui, p: &Painter, at: Pos2, s: &str, size: f32, artist: &str, live: bool, max: f32) -> Rect {
        let g = layout(p, s, size, 460.0, self.th.text2, max, 1); let r = Rect::from_min_size(at, g.size()); let id = Id::unique(("link", s, at.x as i32, size as i32)); let h = hit(ui, id, r, live && !artist.is_empty()); tag(ui, id, Role::Link, &format!("Go to {s}")); let o = self.m.flag(id, h.over, SNAP);
        p.galley_with_override_text_color(at, g, lerp(self.th.text2, self.th.text, o)); if o > 0.01 { p.hline(r.left()..=r.left() + r.width() * o, r.bottom() - 1.0, Stroke::new(1.0, self.th.text)); } if h.click { self.go(Page::Artist(artist.into()), None) } r
    }
    pub fn play_page(&mut self, page: Page, mix: bool) { if let Some(t) = self.tracks(&page) { self.play_whole(&page, &t, mix) } else { self.pending = Some((page, mix)) } }

    // ---- album cards & the grid ------------------------------------------------------------------
    #[allow(clippy::too_many_arguments)]
    pub fn card(&mut self, ui: &Ui, v: &View, page: &Page, key: &str, a: &Arc<Album>, r: Rect, e: f32) {
        let id = Id::unique(("cardh", key, &a.id)); let full = Rect::from_min_max(r.min, pos2(r.right(), r.bottom() + 46.0)); if full.bottom() < -full.height() || full.top() > self.win.bottom() + full.height() { return } let th = self.th;
        let h = hit(ui, id, full, v.live); tag(ui, id, Role::Button, &format!("{} by {}", a.name, a.artist)); self.reveal(page, &h, full); let hv = self.m.flag(id, h.over, SNAP); let q = self.m.flag(id.with("q"), h.down, SNAP); let tilt = self.tilt(ui, id, r, h.over); let b = r.expand(-3.0 * q); let rad = (r.width() * 0.075).clamp(10.0, 18.0);
        // Under the pointer the surface swells into a tile around the whole card, and gives when pressed.
        let lv = self.m.to(id.with("lv"), if h.down { -1.0 } else if hv > 0.5 { 1.0 } else { 0.0 }, PRESS); if lv.abs() > 0.01 { mould(&v.p, &th, Rect::from_min_max(r.min - Vec2::splat(12.0), pos2(r.right() + 12.0, r.bottom() + 58.0)), rad + 12.0, lv, 8.0) }
        if !(self.flying.as_ref() == Some(&a.id) && v.old) { cast(&v.p, &th, b, rad, 0.0, 6.5 * (1.0 - 0.75 * lv.abs().min(1.0)), e * v.a); self.cover(&v.p, &a.cover, Slab { rect: b, radius: rad, rot: 0.0, tilt }, if r.width() > 230.0 { Size::L } else { Size::M }, e) }
        let mut p = v.p.clone(); p.multiply_opacity(e); text_in(&p, pos2(r.left() + 2.0, r.bottom() + 11.0), Align2::LEFT_TOP, &a.name, 15.0, 560.0, th.text, r.width() - 4.0); text_in(&p, pos2(r.left() + 2.0, r.bottom() + 31.0), Align2::LEFT_TOP, &if matches!(key, "more" | "by") && a.year > 0 { a.year.to_string() } else { a.artist.clone() }, 13.5, 430.0, th.text2, r.width() - 4.0);
        // Play button pops in at the corner of the hovered cover.
        let pid = id.with("play"); let k = self.m.to(pid, if h.over || ui.input(|i| i.pointer.hover_pos()).is_some_and(|q| v.live && full.contains(q)) { 1.0 } else { 0.0 }, BOUNCE); let c = b.right_bottom() - vec2(32.0, 32.0); let mut played = false;
        if k > 0.02 { let ph = sense(ui, pid, Rect::from_center_size(c, Vec2::splat(44.0)), v.live && k > 0.5, TOUCH); let po = self.m.flag(pid.with("o"), ph.over, BOUNCE); let s = 23.0 * k.max(0.0) * (1.0 + 0.08 * po); mould_in(&v.p, &th, Rect::from_center_size(c, Vec2::splat(s * 2.0)), s, if ph.down { -0.9 } else { 0.7 }, 4.0, th.accent); play_glyph(&v.p, c, s * 0.56, 0.0, th.on_accent); if ph.click { played = true; self.play_page(Page::Album(a.id.clone()), false) } }
        if h.click && !played { self.go(Page::Album(a.id.clone()), Some((a.id.clone(), b))) } if h.alt { self.open_menu(h.at.filter(|_| h.over).unwrap_or(r.center()), Thing::Album(a.clone())) } if h.focus { ring(&v.p, &th, r, rad) }
    }
    /// Lays albums out in a grid whose cards spring to their slots, so sorting, zooming and resizing
    /// reflow the wall instead of redrawing it. Returns the height used.
    #[allow(clippy::too_many_arguments)]
    pub fn grid(&mut self, ui: &Ui, v: &View, page: &Page, key: &str, items: &[Arc<Album>], y0: f32, sy: f32, want: f32) {
        let (cols, s, rh) = grid_layout(v.r.width(), want);
        let a0 = ((((sy - y0) / rh).floor().max(0.0) as usize) * cols).saturating_sub(cols); let a1 = ((((sy + self.win.height() - y0) / rh).ceil().max(0.0) as usize + 1) * cols).min(items.len());
        let mut last = None;
        for i in a0..a1.max(a0) { let a = &items[i]; let slot = Rect::from_min_size(pos2(v.r.left() + (i % cols) as f32 * (s + GRID_GAP), y0 + (i / cols) as f32 * rh), Vec2::splat(s)); let id = Id::unique(("card", page, &a.id));
            if self.m.peek_rect(id).is_some_and(|r| (r.top() - slot.top()).abs() > self.win.height() * 2.0) { self.m.put_rect(id, slot) } let r = self.m.rect(id, slot, FLOW).translate(vec2(0.0, -sy)); let home = !v.old && self.flying.as_ref() == Some(&a.id) && (r.center() + vec2(0.0, sy) - slot.center()).length() > 1.0;
            let e = if home { 1.0 } else { self.m.enter(v.since, (i - a0) / cols * 2 + i % cols) }; let r = r.translate(vec2(0.0, (1.0 - e) * 34.0)); if home { last = Some((a.clone(), r)) } else { self.card(ui, v, page, key, a, r, e) }
        }
        if let Some((a, r)) = last { self.card(ui, v, page, key, &a, r, 1.0) }
    }
    fn albums(&mut self, ui: &mut Ui, v: &View) {
        let key = (self.sort, self.loved_only, self.lib.albums.len(), self.lib.rev);
        if self.wall_key != key {
            let mut o: Vec<Arc<Album>> = self.lib.albums.iter().filter(|a| !self.loved_only || self.loved(&a.id, a.starred)).cloned().collect(); match self.sort { 0 => o.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| b.year.cmp(&a.year))), 1 => {} 2 => o.sort_by_cached_key(|a| (a.artist.to_lowercase(), a.year)), _ => o.sort_by(|a, b| b.year.cmp(&a.year).then_with(|| a.name.cmp(&b.name))) } self.wall = Arc::new(o); self.wall_key = key
        }
        let items = self.wall.clone(); let (cols, _, rh) = grid_layout(v.r.width(), self.cfg.zoom);
        let hgt = 166.0 + items.len().div_ceil(cols) as f32 * rh + 130.0;
        let sy = self.scroll(ui, &Page::Albums, v.r, hgt, v.live); let th = self.th; let r = self.heading(ui, v, sy, "Albums", &count(items.len(), "album")); let y = 52.0 - sy;
        let tight = v.r.width() < 1000.0; let (pick, sr) = segmented(ui, &v.p, &mut self.m, &th, Id::unique("sort"), pos2(v.r.right(), y + 18.0), &["Newest", "Title", "Artist", "Year"], self.sort, v.live); if let Some(i) = pick { self.sort = i } let hc = pos2(sr.left() - 36.0, y + 40.0); if round_btn(ui, &v.p, &mut self.m, &th, Id::unique("loved-only"), "Only favourites", hc, 44.0, ic::HEART, 19.0, th.text2, 0.86, Some(self.loved_only), v.live).click { self.loved_only = !self.loved_only }
        if !tight { let zr = Rect::from_min_size(pos2(hc.x - 176.0, y + 20.0), vec2(96.0, 40.0)); if zr.left() > r.right() + 150.0 { icon(&v.p, zr.left_center() - vec2(26.0, 0.0), ic::GRID_FOUR, 18.0, th.text2); icon(&v.p, zr.right_center() + vec2(26.0, 0.0), ic::SQUARE, 18.0, th.text2); let k = (self.cfg.zoom - 120.0) / 180.0; let (z, end) = slider(ui, &v.p, &mut self.m, &th, Id::unique("zoom"), "Cover size", &format!("{:.0}%", k * 100.0), zr, k, v.live); if let Some(z) = z { self.cfg.zoom = 120.0 + z * 180.0 } if end { self.cfg.save() } } }
        if items.is_empty() { text(&v.p, pos2(v.r.left(), 186.0), Align2::LEFT_TOP, if self.loved_only { "No favourites yet" } else { "It's a little quiet in here" }, 34.0, 820.0, th.text); text(&v.p, pos2(v.r.left(), 234.0), Align2::LEFT_TOP, if self.loved_only { "Found an album you love? Press its heart and I'll keep it here for you." } else { "Add some music to your server and let it scan. I'll have it ready for you right here." }, 16.0, 430.0, th.text2); }
        self.grid(ui, v, &Page::Albums, "grid", &items, 166.0, sy, self.cfg.zoom);
    }

    // ---- artists: an index you read, not a wall of circles ---------------------------------------
    fn artists(&mut self, ui: &mut Ui, v: &View) {
        let n = self.lib.artists.len(); let rh = 74.0; let y0 = 162.0; let sy = self.scroll(ui, &Page::Artists, v.r, y0 + n as f32 * rh + 140.0, v.live); let th = self.th; self.heading(ui, v, sy, "Artists", &count(n, "artist"));
        let any = v.live && ui.input(|i| i.pointer.hover_pos()).is_some_and(|q| q.x > v.r.left() && q.x < v.r.right() && q.y > y0 - sy && q.y < y0 - sy + n as f32 * rh); let dim = self.m.flag(Id::unique("artists-dim"), any && self.float.is_some(), SNAP);
        let (a0, a1) = ((((sy - y0) / rh).floor().max(0.0) as usize).saturating_sub(1), (((sy + self.win.height() - y0) / rh).ceil().max(0.0) as usize + 1).min(n)); let mut over = None; let mut edge = 0.0f32;
        for i in a0..a1.max(a0) { let a = self.lib.artists[i].clone(); let r = Rect::from_min_size(pos2(v.r.left(), y0 + i as f32 * rh - sy), vec2(v.r.width(), rh)); let id = Id::unique(("artist", &a.id)); let h = hit(ui, id, r, v.live); tag(ui, id, Role::Button, &format!("{}, {}", a.name, count(a.albums as usize, "album"))); self.reveal(&Page::Artists, &h, r); let o = self.m.flag(id, h.over, Spec { k: 260.0, c: 28.0 }); let e = self.m.enter(v.since, i - a0);
            if h.over { over = Some(a.id.clone()) } let mut p = v.p.clone(); p.multiply_opacity(e * (1.0 - 0.45 * dim * (1.0 - o)));
            let g = layout(&p, &a.name, 46.0, 420.0 + 460.0 * o.clamp(0.0, 1.0), th.text, v.r.width() - 160.0, 1); let x = r.left() + 22.0 * o; p.galley(pos2(x, r.center().y - g.size().y * 0.5 + (1.0 - e) * 24.0), g.clone(), th.text);
            if h.over { edge = x + g.size().x + 100.0 } text(&p, pos2(x + g.size().x + 16.0, r.center().y + 8.0), Align2::LEFT_CENTER, &count(a.albums as usize, "album"), 14.0, 430.0, th.text2); if h.focus { ring(&v.p, &th, r.shrink(6.0), 12.0) } if h.click { self.go(Page::Artist(a.id.clone()), None) }
        }
        // The hovered artist's newest cover trails the pointer and leans into its movement.
        if let Some(id) = &over && let Some(c) = self.albums_by(id).max_by_key(|a| a.year).map(|a| a.cover.clone()) && self.float.as_ref().is_none_or(|f| f.0 != c) { self.float = Some((c, self.now)) }
        let fid = Id::unique("float"); let k = self.m.flag(fid.with("a"), over.is_some(), Spec { k: 300.0, c: 26.0 }); if v.live && let Some(q) = ui.input(|i| i.pointer.hover_pos()) { if k < 0.02 { self.m.put_rect(fid, Rect::from_center_size(q + vec2(190.0, 0.0), Vec2::splat(200.0))) }
            let s = 230.0; let to = Rect::from_center_size(pos2((q.x + 200.0).max(edge + s * 0.5).min(self.win.right() - 160.0), q.y.clamp(150.0, self.win.bottom() - 200.0)), Vec2::splat(s)); let r = self.m.rect(fid, to, Spec { k: 130.0, c: 17.0 }); let vx = self.m.rect_vx(fid);
            if k > 0.01 && let Some((c, _)) = self.float.clone() { let r = Rect::from_center_size(r.center(), r.size() * (0.8 + 0.2 * k)); mould(&v.p, &th, r.expand(10.0), 28.0, k, 12.0); self.cover(&v.p, &c, Slab { rect: r, radius: 18.0, rot: (vx * 0.00022).clamp(-0.3, 0.3), tilt: Vec2::ZERO }, Size::M, k) } }
    }
    fn album_and_songs(&mut self, ui: &mut Ui, v: &View, page: &Page) {
        let albums = self.set(page);
        let songs = if v.old { self.lib.tracks.get(page).cloned() } else { self.tracks(page) };
        let hid = Id::unique(("album-and-songs", page));
        let (name, songs_known, duration, menu) = match page {
            Page::Artist(id) => (
                self.lib.visitors.get(id).map(|x| x.0.clone()).filter(|n| !n.is_empty()).or_else(|| albums.first().map(|a| a.artist.clone())).or_else(|| self.lib.artists.iter().find(|a| a.id == *id).map(|a| a.name.clone())).unwrap_or_default(),
                albums.iter().map(|a| a.songs as usize).sum(),
                Some(albums.iter().map(|a| a.secs).sum()),
                None,
            ),
            Page::Genre(name) => {
                let genre = self.lib.genres.iter().find(|g| g.name == *name).cloned()
                    .unwrap_or_else(|| Genre { name: name.clone(), ..Default::default() });
                (name.clone(), genre.songs as usize, None, Some(Thing::Genre(genre)))
            }
            _ => return,
        };
        let n = songs.as_ref().map_or(0, |s| s.len());
        let known = songs.as_ref().map_or(songs_known, |s| s.len());
        // An artist from outside the library may come with songs alone, and albums whose length nobody said.
        let mut more = if albums.is_empty() && songs.is_none() { "Loading…".into() } else if albums.is_empty() { count(known, "song") } else { format!("{}, {}", count(albums.len(), "album"), count(known, "song")) };
        if let Some(secs) = duration.filter(|&s| s > 0) { more.push_str(&format!(", {}", span(secs))) }
        let th = self.th;
        let e = self.m.enter(v.since, 0);
        let title = layout(&v.p, &name, 104.0, ((400.0 + 500.0 * e) / 60.0).round() * 60.0, alpha(th.text, e), v.r.width(), 2);
        let meta_y = 110.0 + title.size().y;
        let album_y = meta_y + 128.0;
        let zoom = self.cfg.zoom.max(200.0);
        let (cols, _, album_h) = grid_layout(v.r.width(), zoom);
        let songs_heading = album_y + albums.len().div_ceil(cols) as f32 * album_h;
        let song_y = songs_heading + 49.0;
        let rh = 64.0;
        let sy = self.scroll(ui, page, v.r, song_y + n.max(1) as f32 * rh + 130.0, v.live);

        let title_pos = pos2(v.r.left(), 96.0 - sy);
        v.p.galley(title_pos - vec2(4.0, 0.0), title.clone(), th.text);
        if !v.old { say(ui, Id::unique("page-title"), Rect::from_min_size(title_pos, title.size()), Role::Heading, &format!("{name}, {more}")) }
        text(&v.p, pos2(v.r.left(), meta_y - sy), Align2::LEFT_TOP, &more, 16.0, 430.0, alpha(th.text2, e));
        self.play_row(ui, v, hid, pos2(v.r.left(), meta_y + 38.0 - sy), page.clone(), menu);
        let album_key = if matches!(page, Page::Artist(_)) { "by" } else { "in" };
        self.grid(ui, v, page, album_key, &albums, album_y, sy, zoom);
        let head = text(&v.p, pos2(v.r.left(), songs_heading - sy), Align2::LEFT_TOP, "Songs", 24.0, 780.0, th.text);
        if !v.old { say(ui, hid.with("songs-heading"), head, Role::Heading, "Songs") }

        let Some(songs) = songs.filter(|s| !s.is_empty()) else {
            let status = if self.lib.tracks.contains_key(page) { "No songs here yet" } else { "Getting your songs…" };
            text(&v.p, pos2(v.r.left(), song_y - sy), Align2::LEFT_TOP, status, 16.0, 430.0, th.text2);
            return;
        };
        let area = Rect::from_min_max(pos2(v.r.left() - 12.0, song_y - sy), pos2(v.r.right() + 12.0, song_y + n as f32 * rh - sy));
        self.glide(ui, v, hid.with("songs"), area, rh, sy);
        let first = (((sy - song_y) / rh).floor().max(0.0) as usize).saturating_sub(1);
        let end = (((sy + v.r.height() - song_y) / rh).ceil().max(0.0) as usize + 1).min(n);
        for (i, s) in songs.iter().enumerate().take(end).skip(first) {
            let r = Rect::from_min_size(area.left_top() + vec2(0.0, i as f32 * rh), vec2(area.width(), rh));
            if self.wide_row(ui, v, page, i, i - first, n, s, r, false).click {
                self.shuffle = false;
                self.play_all(&songs, i, false);
            }
        }
    }

    // ---- songs -------------------------------------------------------------------------------------
    /// The whole library as one list. Only the stretches being looked at are fetched and kept.
    fn songs(&mut self, ui: &mut Ui, v: &View) {
        let total: usize = self.lib.albums.iter().map(|a| a.songs as usize).sum(); let n = if self.lib.songs_end { self.lib.song_n } else { self.lib.song_n.max(total) }; let y0 = 162.0; let rh = 64.0; let sy = self.scroll(ui, &Page::Songs, v.r, y0 + n as f32 * rh + 130.0, v.live); let th = self.th; self.heading(ui, v, sy, "Songs", &count(n, "song"));
        let (a0, a1) = ((((sy - y0) / rh).floor().max(0.0) as usize).saturating_sub(1), (((sy + self.win.height() - y0) / rh).ceil().max(0.0) as usize + 1).min(n)); if a1 <= a0 { return } let still = self.scrolls.get(&Page::Songs).is_none_or(|s| s.y.v.abs() < 9000.0);
        if v.live && still {
            let (k0, k1) = (a0.saturating_sub(40) / CHUNK, (a1 + 60).min(n - 1) / CHUNK);
            for k in k0..=k1 {
                if !self.lib.songs.contains_key(&k) && !self.lib.songs_failed.contains(&k) && self.lib.songs_asked.insert(k) {
                    self.net.go(move |a| Msg::Songs(k, a.songs(k * CHUNK, CHUNK)))
                }
            }
            if self.lib.songs.len() > 40 { self.lib.songs.retain(|k, _| k.abs_diff(k0) < 15) }
        }
        self.glide(ui, v, Id::unique("songs"), Rect::from_min_max(pos2(v.r.left() - 12.0, y0 - sy), pos2(v.r.right() + 12.0, y0 - sy + n as f32 * rh)), rh, sy);
        for i in a0..a1 { let r = Rect::from_min_size(pos2(v.r.left() - 12.0, y0 + i as f32 * rh - sy), vec2(v.r.width() + 24.0, rh)); let k = i / CHUNK; let Some(s) = self.lib.songs.get(&k).and_then(|c| c.get(i % CHUNK)).cloned() else { if !self.lib.songs.contains_key(&k) { let c = r.left_center(); mould(&v.p, &th, Rect::from_center_size(c + vec2(34.0, 0.0), Vec2::splat(44.0)), 9.0, -0.6, 3.0); mould(&v.p, &th, Rect::from_min_size(c + vec2(74.0, -7.0), vec2(170.0 + (i * 53 % 160) as f32, 14.0)), 7.0, -0.6, 2.5) } continue };
            if self.wide_row(ui, v, &Page::Songs, i, i - a0, n, &s, r, false).click { let (mut lo, mut hi) = (k, k); while lo > 0 && self.lib.songs.contains_key(&(lo - 1)) { lo -= 1 } while self.lib.songs.contains_key(&(hi + 1)) { hi += 1 } let all: Vec<_> = (lo..=hi).flat_map(|k| self.lib.songs[&k].iter().cloned()).collect(); self.play_all(&all, i - lo * CHUNK, false) } }
    }
    /// One highlight per list that glides to whichever row is under the pointer.
    pub fn glide(&mut self, ui: &Ui, v: &View, id: Id, area: Rect, rh: f32, sy: f32) {
        let q = ui.input(|i| i.pointer.hover_pos()).filter(|q| v.live && area.contains(*q) && self.hot(*q)); let a = self.m.flag(id.with("a"), q.is_some(), SNAP);
        let to = q.map(|q| area.top() + sy + ((q.y - area.top()) / rh).floor() * rh).or(self.m.peek(id.with("t"))).unwrap_or(area.top() + sy);
        self.m.set(id.with("t"), to);
        if a < 0.03 { self.m.set(id.with("y"), to) }
        let y = self.m.to(id.with("y"), to, Spec { k: 620.0, c: 44.0 }) - sy;
        if a > 0.01 { mould(&v.p, &self.th, Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), rh)).shrink2(vec2(0.0, 2.0)), 20.0, a, 5.5); }
    }
    /// Whether the pointer is over page content rather than the player, queue or dock.
    pub fn hot(&self, q: Pos2) -> bool { !(self.queue_open && q.x > self.win.right() - 420.0) && !self.pill.contains(q) && q.x > 100.0 }

    // ---- playlists -----------------------------------------------------------------------------------
    fn playlists(&mut self, ui: &mut Ui, v: &View) {
        let mut items = vec![Playlist { id: STARRED.into(), name: "Favourites".into(), ..Default::default() }]; items.extend(self.lib.playlists.iter().cloned()); let gap = 40.0; let cols = ((v.r.width() + gap) / (290.0 + gap)).floor().max(1.0) as usize; let w = (v.r.width() - gap * (cols - 1) as f32) / cols as f32; let rh = 308.0; let y0 = 172.0;
        let sy = self.scroll(ui, &Page::Playlists, v.r, y0 + items.len().div_ceil(cols) as f32 * rh + 120.0, v.live); let th = self.th; self.heading(ui, v, sy, "Playlists", ""); let nw = pill_w(&v.p, ic::PLUS, "New playlist", 48.0); if pill_btn(ui, &v.p, &mut self.m, &th, Id::unique("list-new"), pos2(v.r.right() - nw, 68.0 - sy), ic::PLUS, "New playlist", false, v.live).0.click { self.open_sheet(Dialog::New(vec![], String::new()), String::new(), String::new()) }
        for (i, l) in items.iter().enumerate() { let e = self.m.enter(v.since, i * 2); let r = Rect::from_min_size(pos2(v.r.left() + (i % cols) as f32 * (w + gap), y0 + (i / cols) as f32 * rh - sy + (1.0 - e) * 34.0), vec2(w, rh - 30.0)); if r.bottom() < -rh || r.top() > self.win.bottom() + rh { continue }
            let page = Page::List(l.id.clone()); let id = Id::unique(("list", &l.id)); let h = hit(ui, id, r, v.live); tag(ui, id, Role::Button, &format!("{}, {}", l.name, count(l.songs as usize, "song"))); self.reveal(&Page::Playlists, &h, r); if h.alt { self.open_menu(h.at.filter(|_| h.over).unwrap_or(r.center()), Thing::List(l.clone())) } let o = self.m.flag(id, h.over, Spec { k: 200.0, c: 18.0 }); let songs = self.tracks(&page); let covers = self.fan_covers(songs.as_deref()); let mut p = v.p.clone(); p.multiply_opacity(e);
            self.fan(&p, pos2(r.left() + 86.0, r.top() + 104.0), 160.0, &covers, o, e * v.a, l.id == STARRED); text_in(&p, pos2(r.left() + 2.0, r.top() + 212.0), Align2::LEFT_TOP, &l.name, 21.0, 740.0, th.text, w); let n = songs.map_or(l.songs as usize, |s| s.len()); let sub = if n == 0 && l.id == STARRED { "No songs yet".into() } else { count(n, "song") };
            text(&p, pos2(r.left() + 2.0, r.top() + 239.0), Align2::LEFT_TOP, &sub, 14.0, 430.0, th.text2); if h.focus { ring(&v.p, &th, r, 16.0) } if h.click { self.go(page, None) }
        }
    }
    fn fan_covers(&self, s: Option<&Vec<Arc<Song>>>) -> Vec<String> { let mut o: Vec<String> = vec![]; for s in s.into_iter().flatten() { let c = self.art(s); if !o.contains(&c) { o.push(c); if o.len() == 3 { break } } } o }
    /// Three covers held like a hand of cards; `o` spreads them.
    fn fan(&mut self, p: &Painter, c: Pos2, s: f32, covers: &[String], o: f32, a: f32, heart: bool) {
        let th = self.th; let r0 = Rect::from_center_size(c, Vec2::splat(s)); if covers.is_empty() { mould(p, &th, r0, 24.0, -1.0 + 0.4 * o, 9.0); icon(p, c, if heart { ic::HEART } else { ic::MUSIC_NOTES }, s * 0.26, th.text3); return }
        for (i, id) in covers.iter().enumerate().rev() { let k = i as f32; let rot = (k - 0.35) * (0.11 + 0.09 * o); let r = Rect::from_center_size(c + vec2(k * (24.0 + 34.0 * o), k * (2.0 + 5.0 * o) - 4.0 * o * (k == 0.0) as u8 as f32), Vec2::splat(s * (1.0 - 0.07 * k))); cast(p, &th, r, 16.0, rot, 8.0, a); self.cover(p, id, Slab { rect: r, radius: 16.0, rot, tilt: Vec2::ZERO }, Size::M, a.min(1.0)) }
    }

    // ---- one album or playlist -------------------------------------------------------------------------
    fn collection(&mut self, ui: &mut Ui, v: &View, page: &Page) {
        let songs = self.tracks(page); let th = self.th; let al = if let Page::Album(id) = page { self.album(id) } else { None }; let list = if let Page::List(id) = page { self.lib.playlists.iter().find(|p| &p.id == id).cloned() } else { None };
        let short = v.r.height() < 780.0; let s = (v.r.width() * 0.31).clamp(230.0, 400.0).min(v.r.height() * 0.46).min(v.r.height() - 480.0); let top = 104.0; let x1 = v.r.left() + s + 80.0; let n = songs.as_ref().map_or(0, |s| s.len()); let rh = if al.is_some() { 56.0 } else { 64.0 }; let more: Vec<Arc<Album>> = al.iter().filter(|a| !a.artist_id.is_empty()).flat_map(|a| self.albums_by(&a.artist_id).filter(move |b| b.id != a.id)).take(8).cloned().collect(); let sy = self.scroll(ui, page, v.r, top + n as f32 * rh + if more.is_empty() { 150.0 } else { 440.0 }, v.live); let e = self.m.enter(v.since, 1);
        // The left column stays put while the songs scroll. The cover arrives from wherever it was.
        let slot = Rect::from_min_size(pos2(v.r.left(), top), Vec2::splat(s)); let hid = Id::unique(("hero", page)); let fresh = !self.m.peek_rect(hid).is_some_and(|r| r.is_positive()); if fresh { self.m.put_rect(hid, slot.shrink(24.0)) } let hero = self.m.rect(hid, slot, FLOW); if !v.old { self.hero = Some(hero) }
        let from_list = fresh || self.flying.is_none(); let ha = if from_list { e } else { 1.0 }; let covers = self.fan_covers(songs.as_deref()); let mut p = v.p.clone(); p.multiply_opacity(e);
        if let Some(a) = &al { let over = v.live && ui.input(|i| i.pointer.hover_pos()).is_some_and(|q| hero.contains(q)); let tilt = self.tilt(ui, hid, hero, over); if !v.old || self.flying.as_ref() != Some(&a.id) { let vx = self.m.rect_vx(hid); { let mut q = v.p.clone(); q.multiply_opacity(ha); let f = 15.0 * e; mould(&q, &th, hero.expand(f), 22.0 + f, e.max(0.3), 15.0) } self.cover(&v.p, &a.cover, Slab { rect: hero, radius: mix(16.0, 22.0, e), rot: (vx * -0.00005).clamp(-0.08, 0.08), tilt }, Size::L, ha) } }
        else { self.fan(&v.p, slot.center() - vec2(s * 0.12, 0.0), s * 0.72, &covers, e, ha * v.a, page == &Page::List(STARRED.into())) }
        let title = al.as_ref().map(|a| a.name.clone()).or(list.as_ref().map(|l| l.name.clone())).unwrap_or_else(|| "Favourites".into()); let mut y = slot.bottom() + 36.0 + (1.0 - e) * 18.0; let g = layout(&p, &title, if short || title.len() > 22 { 36.0 } else { 46.0 }, 860.0, th.text, s + 30.0, 2); p.galley(pos2(v.r.left() - 1.0, y), g.clone(), th.text); if !v.old { say(ui, Id::unique("page-title"), Rect::from_min_size(pos2(v.r.left(), y), g.size()), Role::Heading, &title) } y += g.size().y + 6.0;
        let secs = songs.as_ref().map_or(0.0, |s| s.iter().map(|s| s.secs).sum::<f32>()) as u32; let mut meta = vec![]; if let Some(a) = &al { let r = self.link(ui, &p, pos2(v.r.left(), y), &a.artist, 18.0, &a.artist_id, v.live, s); y = r.bottom() + 6.0; if a.year > 0 { meta.push(a.year.to_string()) } } if n > 0 { meta.push(count(n, "song")); meta.push(span(secs)) } text(&p, pos2(v.r.left(), y), Align2::LEFT_TOP, &meta.join(", "), 14.5, 430.0, th.text2); y += 36.0;
        if let Some(a) = &al && !self.jellyfin() { let now = self.rating(&a.id, a.rating); if let Some(n) = stars(ui, &p, &mut self.m, &th, hid.with("stars"), pos2(v.r.left() + 11.0, y + 2.0), 20.0, now, v.live) { self.rate(&a.id, n) } y += 26.0 }
        let what = al.clone().map(Thing::Album).or(list.clone().map(Thing::List)); let mut pv = v.clone(); pv.p = p.clone(); if n > 0 { let x = self.play_row(ui, &pv, hid, pos2(v.r.left(), y), page.clone(), what); if let Some(a) = &al { let on = self.loved(&a.id, a.starred); let c = pos2(x + 24.0, y + 24.0); let hb = round_btn(ui, &p, &mut self.m, &th, hid.with("love"), "Favourite album", c, 48.0, "", 20.0, th.text, 0.86, Some(on), v.live); let f = self.m.flag(hid.with("lf"), on, BOUNCE); if f < 0.98 { icon(&p, c, ic::HEART, 21.0, alpha(th.text, 1.0 - f.clamp(0.0, 1.0))) } if f > 0.02 { icon_fill(&p, c, ic::HEART, 21.0 * f.max(0.0), th.mark) } if hb.click { self.love(What::Album, &a.id, a.starred) } }
            // Songs the library doesn't have yet can all be had at once.
            let far = |a: &App| songs.iter().flat_map(|v| v.iter()).filter(|s| a.outside(s)).cloned().collect::<Vec<_>>(); let far = far(self); if !far.is_empty() {
                let left = far.iter().filter(|s| self.coming.contains(&s.id)).count(); let name = if left == 0 { "Download to Library".to_owned() } else { format!("Downloading, {left} to go") }; let live = v.live && left < far.len();
                // Under the other buttons, or in line with them where the player would be in the way.
                let floor = self.win.bottom() - if self.song().is_some() { 108.0 } else { 20.0 }; let click = if y + 106.0 < floor { pill_btn(ui, &p, &mut self.m, &th, hid.with("keep"), pos2(v.r.left(), y + 58.0), ic::CLOUD_ARROW_DOWN, &name, false, live).0.click } else { let c = pos2(x + if al.is_some() { 84.0 } else { 24.0 }, y + 24.0); let h = round_btn(ui, &p, &mut self.m, &th, hid.with("keep"), &name, c, 48.0, ic::CLOUD_ARROW_DOWN, 21.0, th.text, 0.86, None, live); if h.over { tip(ui, Rect::from_center_size(c, Vec2::splat(48.0)), &name) } h.click };
                if click { self.keep(&far, &title) }
            } }
        else if songs.is_some() && list.is_some() { self.play_tools(ui, &pv, hid, pos2(v.r.left(), y), list.clone().unwrap()) }
        let Some(songs) = songs else { for i in 0..8 { let r = Rect::from_min_size(pos2(x1, top + 18.0 + i as f32 * rh), vec2(220.0 + (i * 53 % 130) as f32, 14.0)); mould(&v.p, &th, r.expand(2.0), 9.0, -0.7 * e, 3.0); } self.m.moving = true; return };
        if songs.is_empty() { text(&p, pos2(x1, top + 10.0), Align2::LEFT_TOP, "Room for something good", 34.0, 820.0, th.text); let hint = if page == &Page::List(STARRED.into()) { "When a song gets you, press its heart, or L while it plays. I'll keep it safe here." } else { "Press the dots beside any song, album or genre and bring it here." }; text(&p, pos2(x1, top + 58.0), Align2::LEFT_TOP, hint, 16.0, 430.0, th.text2); return }
        let area = Rect::from_min_max(pos2(x1 - 16.0, top - sy), pos2(v.r.right() + 12.0, top - sy + n as f32 * rh)); if self.moving.is_none() { self.glide(ui, v, hid, area, rh, sy) } let (a0, a1) = ((((sy - top) / rh).floor().max(0.0) as usize).saturating_sub(1), (((sy + self.win.height() - top) / rh).ceil() as usize + 1).min(n)); let mine = list.as_ref().filter(|l| !l.locked).map(|l| l.id.clone()); let mut lifted = None;
        for i in a0..a1.max(a0) { let s = &songs[i]; let held = self.moving.as_ref().is_some_and(|m| m.0 == s.entry); let y = if held { self.moving.as_ref().unwrap().1 } else if mine.is_some() { let id = Id::unique(("at", page, &s.entry)); let to = i as f32 * rh; if self.m.peek(id).is_some_and(|y| (y - to).abs() > rh * 6.0) { self.m.set(id, to) } self.m.to(id, to, FLOW) } else { i as f32 * rh }; let r = Rect::from_min_size(pos2(area.left(), area.top() + y), vec2(area.width(), rh)); if held { lifted = Some((i, r)); continue }
            let h = self.wide_row(ui, v, page, i, i - a0, n, s, r, al.is_some()); if h.start && mine.is_some() { self.moving = Some((s.entry.clone(), i as f32 * rh, i)) } if h.click { self.shuffle = false; self.play_all(&songs, i, false) } }
        // A song being dragged through its playlist floats over the rest, which part to make room.
        if let (Some((i, r)), Some(id)) = (lifted, &mine) { sheet(&v.p, &th, r.shrink2(vec2(0.0, 2.0)), 20.0, 12.0); let still = View { live: false, ..v.clone() }; self.wide_row(ui, &still, page, i, 0, n, &songs[i], r, false); let (dy, down, q) = ui.input(|i| (i.pointer.delta().y, i.pointer.any_down(), i.pointer.hover_pos())); let push = q.map_or(0.0, |q| if q.y < 90.0 { -1.0 } else if q.y > self.win.bottom() - 150.0 { 1.0 } else { 0.0 }) * 620.0 * self.dt; if push != 0.0 && let Some(s) = self.scrolls.get_mut(page) { s.to = (s.to + push).clamp(0.0, s.max) } self.m.moving = true; let m = self.moving.as_mut().unwrap(); m.1 += dy + push; let (y, from) = (m.1, m.2); let to = ((y / rh).round().max(0.0) as usize).min(n - 1); if to != i && let Some(t) = self.lib.tracks.get_mut(page) { let t = Arc::make_mut(t); let s = t.remove(i); t.insert(to, s) } if !down { self.m.set(Id::unique(("at", page, &songs[i].entry)), y); self.moving = None; if to != from { let id = id.clone(); self.send_order(&id, to) } } }
        if let (Some(a), false) = (&al, more.is_empty()) {
            let y = area.bottom() + 54.0; let s = 150.0; let fit = ((v.r.right() - x1 + 24.0) / (s + 24.0)) as usize; let mut p = v.p.clone(); p.multiply_opacity(e);
            text_in(&p, pos2(x1, y), Align2::LEFT_TOP, &format!("More by {}", a.artist), 24.0, 780.0, th.text, v.r.right() - x1);
            for (i, b) in more.iter().take(fit).enumerate() { let e = self.m.enter(v.since, i + 8); let r = Rect::from_min_size(pos2(x1 + i as f32 * (s + 24.0), y + 42.0 + (1.0 - e) * 26.0), Vec2::splat(s)); self.card(ui, v, page, "more", b, r, e) }
        }
    }

    // ---- rows --------------------------------------------------------------------------------------------
    /// Live spectrum in miniature, marking the playing song.
    pub fn bars(&self, p: &Painter, c: Pos2, col: Color32) { for i in 0..4 { let b = if self.playing { self.spec.bands[[2, 7, 13, 20][i]] } else { 0.0 }; let h = 4.0 + 13.0 * b; p.rect_filled(Rect::from_min_size(pos2(c.x - 8.5 + i as f32 * 4.7, c.y + 8.0 - h), vec2(3.0, h)), round(1.5), col); } }
    /// One song in a list of `n`. Dragging is only sensed where songs can be put in order.
    #[allow(clippy::too_many_arguments)]
    pub fn wide_row(&mut self, ui: &Ui, v: &View, page: &Page, i: usize, k: usize, n: usize, s: &Arc<Song>, r: Rect, album: bool) -> Hit {
        let id = Id::unique(("row", page, i, &s.id)); let mine = match page { Page::List(l) => self.lib.playlists.iter().any(|x| &x.id == l && !x.locked), _ => false }; let live = v.live; let h = sense(ui, id, r, live, if mine { Sense::click_and_drag() } else { Sense::click() }); let on = self.song().is_some_and(|x| x.id == s.id); tag(ui, id, Role::ListItem, &format!("{}{} by {}, {}{}", if album { format!("{}, ", s.track.max(1)) } else { String::new() }, s.title, s.artist, time(s.secs), if on { ", playing" } else if self.outside(s) { ", not in your library yet" } else { "" })); self.reveal(page, &h, r); let e = if self.moving.is_some() { 1.0 } else { self.m.enter(v.since, k + 2) }; let inner = ui.memory(|m| m.focused()).is_some_and(|f| f == id.with("h") || f == id.with("d")) || h.over || h.focus || ui.input(|x| x.pointer.hover_pos()).is_some_and(|q| live && r.contains(q) && self.hot(q)); let o = self.m.flag(id, inner, SNAP); let th = self.th; let mut p = v.p.clone(); p.multiply_opacity(e); let r = r.translate(vec2((1.0 - e) * 26.0, 0.0)); let cy = r.center().y; let x = r.left() + 34.0; let well = self.m.flag(id.with("on"), on, SNAP); if well > 0.01 { mould(&p, &th, r.shrink2(vec2(0.0, 3.0)), 20.0, -well, 4.5) }
        if album { if on { self.bars(&p, pos2(x, cy), th.mark) } else { let n = pos2(x, cy); if o < 0.99 { text(&p, n, Align2::CENTER_CENTER, &s.track.max(1).to_string(), 15.0, 460.0, alpha(th.text3, 1.0 - o)); } if o > 0.01 { play_glyph(&p, n, 11.0 * o, 0.0, alpha(th.text, o)) } } }
        else { let c = Rect::from_center_size(pos2(x, cy), Vec2::splat(44.0)); let art = self.art(s); self.cover(&p, &art, Slab::new(c, 9.0), Size::S, e * v.a); if on || o > 0.01 { let a = if on { 1.0 } else { o }; p.rect_filled(c, round(9.0), Color32::from_black_alpha((120.0 * a) as u8)); if on { self.bars(&p, c.center(), Color32::WHITE) } else { play_glyph(&p, c.center(), 11.0, 0.0, alpha(Color32::WHITE, o)) } } }
        let tx = r.left() + if album { 66.0 } else { 74.0 }; let right = r.right() - 20.0; let wide = !album && r.width() > 760.0; let tw = if wide { (right - tx) * 0.52 } else { right - tx - 152.0 }; let col = if on { th.mark } else { th.text };
        if album { text_in(&p, pos2(tx, cy), Align2::LEFT_CENTER, &s.title, 16.0, if on { 600.0 } else { 480.0 }, col, tw); } else { text_in(&p, pos2(tx, cy - 9.0), Align2::LEFT_CENTER, &s.title, 15.5, if on { 600.0 } else { 520.0 }, col, tw); text_in(&p, pos2(tx, cy + 11.0), Align2::LEFT_CENTER, &s.artist, 13.5, 430.0, th.text2, tw); if wide { text_in(&p, pos2(tx + tw + 24.0, cy), Align2::LEFT_CENTER, &s.album, 14.0, 430.0, th.text2, right - tx - tw - 186.0); } }
        clock(&p, pos2(right, cy), Align2::RIGHT_CENTER, s.secs, 14.0, 430.0, th.text2); self.heart(ui, &p, id.with("h"), pos2(right - 62.0, cy), s, 17.0, o, live); let spot = || match page { Page::List(l) if mine => Some((l.clone(), i, n)), _ => None };
        if self.outside(s) { self.cloud(ui, &p, id, s, pos2(right - 131.0, cy), 17.0, live) }
        if o > 0.02 { let c = pos2(right - 96.0, cy); let mut q = p.clone(); q.multiply_opacity(o.clamp(0.0, 1.0)); if round_btn(ui, &q, &mut self.m, &th, id.with("d"), "More", c, 34.0, ic::DOTS_THREE, 19.0, th.text2, 0.0, None, live && o > 0.4).click { self.open_menu(c + vec2(-240.0, 22.0), Thing::Song { song: s.clone(), list: spot(), queue: None }) } }
        if h.alt { self.open_menu(h.at.filter(|_| h.over).unwrap_or(r.center()), Thing::Song { song: s.clone(), list: spot(), queue: None }) } if h.focus { ring(&p, &th, r.shrink(4.0), 12.0) } h
    }
    pub fn heart(&mut self, ui: &Ui, p: &Painter, id: Id, c: Pos2, s: &Arc<Song>, size: f32, show: f32, live: bool) {
        let on = self.starred(s); let f = self.m.flag(id.with("on"), on, BOUNCE); let vis = show.max(f.clamp(0.0, 1.0)); if vis < 0.02 { return } let h = hit(ui, id, Rect::from_center_size(c, Vec2::splat(34.0)), live && vis > 0.4); tag_on(ui, id, Role::Button, "Favourite", on); if h.over { tip(ui, Rect::from_center_size(c, Vec2::splat(34.0)), if on { "Remove from favourites" } else { "Add to favourites" }) } if h.focus { ring(p, &self.th, Rect::from_center_size(c, Vec2::splat(28.0)), 14.0) } let o = self.m.flag(id.with("o"), h.over, SNAP); let k = size * (1.0 + 0.12 * o + 0.35 * (f * (1.0 - f)).max(0.0) * 4.0);
        if f < 0.98 { icon(p, c, ic::HEART, k, alpha(lerp(self.th.text2, self.th.text, o), vis * (1.0 - f.clamp(0.0, 1.0)))) } if f > 0.02 { icon_fill(p, c, ic::HEART, k * f.max(0.0), self.th.mark) } if h.click { let s = s.clone(); self.star(&s) }
    }
    fn mini_row(&mut self, ui: &Ui, v: &View, key: &str, i: usize, s: &Arc<Song>, r: Rect) -> bool {
        let id = Id::unique(("mini", key, i)); let h = hit(ui, id, r, v.live); tag(ui, id, Role::Button, &format!("{} by {}", s.title, s.artist)); self.reveal(&Page::Home, &h, r); let o = self.m.flag(id, h.over || h.focus, SNAP); let e = self.m.enter(v.since, i + 8); let th = self.th; let mut p = v.p.clone(); p.multiply_opacity(e); let on = self.song().is_some_and(|x| x.id == s.id); mould(&p, &th, r.shrink2(vec2(0.0, 1.0)), 20.0, if on { -1.0 } else { o }, 5.0); let c = Rect::from_center_size(r.left_center() + vec2(34.0, 0.0), Vec2::splat(44.0)); let art = self.art(s); self.cover(&p, &art, Slab::new(c, 9.0), Size::S, e * v.a);
        if on || o > 0.01 { p.rect_filled(c, round(9.0), Color32::from_black_alpha((120.0 * if on { 1.0 } else { o }) as u8)); if on { self.bars(&p, c.center(), Color32::WHITE) } else { play_glyph(&p, c.center(), 11.0, 0.0, alpha(Color32::WHITE, o)) } }
        let w = r.width() - 150.0; text_in(&p, pos2(c.right() + 16.0, r.center().y - 9.0), Align2::LEFT_CENTER, &s.title, 15.5, 520.0, if on { th.mark } else { th.text }, w); text_in(&p, pos2(c.right() + 16.0, r.center().y + 11.0), Align2::LEFT_CENTER, &s.artist, 13.5, 430.0, th.text2, w); clock(&p, r.right_center() - vec2(18.0, 0.0), Align2::RIGHT_CENTER, s.secs, 14.0, 430.0, th.text2); if h.focus { ring(&p, &th, r.shrink(4.0), 16.0) } if h.alt { self.open_menu(h.at.filter(|_| h.over).unwrap_or(r.center()), Thing::Song { song: s.clone(), list: None, queue: None }) } h.click
    }
    /// What can be done with a playlist that is still empty.
    fn play_tools(&mut self, ui: &Ui, v: &View, id: Id, at: Pos2, l: Playlist) { if l.locked { return } let th = self.th; let (a, r) = pill_btn(ui, &v.p, &mut self.m, &th, id.with("rn"), at, ic::PENCIL_SIMPLE, "Rename", false, v.live); let (b, _) = pill_btn(ui, &v.p, &mut self.m, &th, id.with("rm"), pos2(r.right() + 12.0, at.y), ic::TRASH, "Delete", false, v.live); if a.click { let n = l.name.clone(); self.open_sheet(Dialog::Rename(l), n, String::new()) } else if b.click { self.open_sheet(Dialog::Drop(l), String::new(), String::new()) } }
}
