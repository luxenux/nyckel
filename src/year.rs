//! A year of listening, told one screen at a time, with a picture to keep at the end.
use crate::{api::{Api, Song}, app::*, audio::Cmd, color::{Palette, Theme, lerp}, covers, diary::{self, History, Moment, Top, Year}, gl::{self, Field, Off}, motion::*, overlay::Dialog, script, store, welcome::{COMMA, DIGIT, Letters, SINK}, widgets::*};
use crossbeam_channel::bounded;
use egui::*;
use std::{collections::HashSet, sync::Arc, time::{Duration, SystemTime, UNIX_EPOCH}};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Card { Hello, Time, Artist, Songs, Album, Sound, Hours, Poster }
/// The year being looked back on. `sum` arrives once the server's play counts are in; until then there is only the first card. `spare` is what was there before
/// a full history was asked for, in case that goes wrong.
pub struct Look { year: i32, sum: Option<Result<Arc<Year>, String>>, cards: Vec<Card>, step: usize, was: Option<usize>, at: f64, saving: bool, listed: bool, spare: Option<Arc<Year>>, music: Music }
/// Who has the floor: the songs that go with the parts, nobody because they were paused, or whatever is in the queue.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Floor { #[default] Clips, Held, Queue }
/// The songs that go with the parts, one for each. `want` was asked for and `now` is heard, since when and under which number. `missed` counts the ones in a row that
/// wouldn't play, and `resume` is whether there was music on before, which comes back at the end. None of it counts as listening.
#[derive(Default)]
struct Music { floor: Floor, songs: Vec<Option<Arc<Song>>>, want: Option<String>, now: Option<(Arc<Song>, f64, u64)>, missed: u8, resume: bool }
/// What every card is drawn with. `gone` runs to 1 while a card makes way for the next one.
struct Scene { p: Painter, x0: f32, x1: f32, h: f32, lamp: Pos2, since: f64, gone: f32, live: bool, th: Theme, year: i32 }
impl Scene { fn y(&self, k: f32) -> f32 { self.h * k } fn wide(&self) -> f32 { self.x1 - self.x0 } }

/// The cards there is something to put on.
fn cards(y: &Year) -> Vec<Card> {
    if y.plays == 0 { return vec![Card::Hello] } let mut v = vec![Card::Hello, Card::Time];
    for (on, c) in [(!y.artists.is_empty(), Card::Artist), (!y.songs.is_empty(), Card::Songs), (!y.albums.is_empty(), Card::Album), (!y.genres.is_empty(), Card::Sound), (y.habits.is_some(), Card::Hours)] { if on { v.push(c) } } v.push(Card::Poster); v
}
/// Picks a song for every card from what the card is about, each a different one while there are enough.
fn accompany(y: &Year, cards: &[Card], ok: impl Fn(&Song) -> bool) -> Vec<Option<Arc<Song>>> {
    let all: Vec<&Arc<Song>> = y.songs.iter().map(|t| &t.song).filter(|s| ok(s)).collect(); let same = |a: &str, b: &str| !a.is_empty() && a.to_lowercase() == b.to_lowercase();
    let like = |t: Option<&Top>, is: &dyn Fn(&Song, &Song) -> bool| -> Vec<Arc<Song>> { let Some(t) = t else { return vec![] }; all.iter().copied().filter(|s| is(s, &t.song)).chain(Some(&t.song).filter(|s| ok(s))).cloned().collect() };
    let by = |a: &Song, b: &Song| if a.artist_id.is_empty() { same(&a.artist, &b.artist) } else { a.artist_id == b.artist_id }; let on = |a: &Song, b: &Song| if a.album_id.is_empty() { same(&a.album, &b.album) } else { a.album_id == b.album_id };
    let mut used: HashSet<String> = HashSet::new(); let mut out = vec![None; cards.len()];
    for c in [Card::Songs, Card::Album, Card::Artist, Card::Sound, Card::Time, Card::Hello, Card::Hours, Card::Poster] {
        let Some(i) = cards.iter().position(|x| *x == c) else { continue };
        let fit = match c { Card::Songs => all.first().map(|s| vec![Arc::clone(s)]).unwrap_or_default(), Card::Album => like(y.albums.first(), &on), Card::Artist => like(y.artists.first(), &by), Card::Time => like(y.artists.get(1), &by), Card::Sound => y.genres.first().map(|g| all.iter().copied().filter(|s| same(&s.genre, &g.0)).cloned().collect()).unwrap_or_default(), _ => vec![] };
        let new = |s: &&Arc<Song>| !used.contains(&s.id); let song = fit.iter().find(new).or(fit.first()).or(all.iter().copied().find(new)).or(all.first().copied()).cloned(); if let Some(s) = &song { used.insert(s.id.clone()); } out[i] = song;
    } out
}
fn long(secs: f64) -> String { let h = (secs / 3600.0).round() as usize; match (h / 24, h % 24) { (0, 0) => "less than an hour".into(), (0, h) => count(h, "hour"), (d, 0) => count(d, "day"), (d, h) => format!("{} and {}", count(d, "day"), count(h, "hour")) } }
fn minutes(y: &Year) -> usize { (y.secs / 60.0).round().max(1.0) as usize }
fn day(month: u32, day: u32) -> String { format!("{day} {}", ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"][(month as usize - 1).min(11)]) }

/// The largest size at which a name fits in `rows` lines without breaking inside a word.
fn fit(p: &Painter, s: &str, most: f32, wide: f32, tall: f32, rows: usize) -> f32 {
    let words: Vec<f32> = s.split_whitespace().map(|w| layout(p, w, 60.0, 860.0, Color32::PLACEHOLDER, f32::INFINITY, 1).size().x / 60.0).collect(); let mut size = most;
    while size > 28.0_f32.min(most * 0.8) {
        let (mut n, mut x, mut ok) = (1, 0.0, true); for w in &words { let w = w * size; if w > wide { ok = false; break } if x > 0.0 && x + size * 0.25 + w > wide { n += 1; x = w } else { x += w + if x > 0.0 { size * 0.25 } else { 0.0 } } }
        if ok && n <= rows && n as f32 * size * 1.1 <= tall { break } size *= 0.95;
    } size
}

/// The summary, in a rectangle of 4 by 5 of any size. It is drawn the same way in the window and in the picture.
fn poster(p: &Painter, th: &Theme, r: Rect, y: &Year, art: &[Option<TextureId>], lamp: Pos2) {
    let k = r.width() / 540.0; let at = |x: f32, y: f32| r.min + vec2(x, y) * k; let line = |x: f32, y: f32, s: &str, size: f32, weight: f32, c: Color32, most: f32| text_in(p, at(x, y), Align2::LEFT_TOP, s, size * k, weight, c, most * k);
    for i in 0..5 {
        let (x, y, s) = match i { 0 => (36.0, 36.0, 228.0), i => (276.0 + 120.0 * ((i - 1) % 2) as f32, 36.0 + 120.0 * ((i - 1) / 2) as f32, 108.0) }; let c = Rect::from_min_size(at(x, y), Vec2::splat(s * k)); let rad = if i == 0 { 20.0 } else { 13.0 } * k;
        if let Some(Some(t)) = art.get(i) { cast(p, th, c, rad, 0.0, 6.0 * k, p.opacity()); Slab::new(c, rad).paint(p, Some(*t), Color32::WHITE) } else { mould(p, th, c, rad, -0.8, 5.0 * k) }
    }
    let big = Rect::from_min_size(at(0.0, 272.0), vec2(540.0, 140.0) * k); gl::relief_mask(p, big); let g = layout(p, &y.year.to_string(), 108.0 * k, 900.0, Color32::from_rgb(255, 255, 255), f32::INFINITY, 1); let w = g.size().x; p.galley(at(32.0, 278.0), g, Color32::WHITE); gl::relief(p, th, big, th.mark, lamp, 9.0 * k);
    let x = 32.0 + w / k + 24.0; let most = 504.0 - x; let n = figure(minutes(y)); let size = fit(p, &n, 42.0 * k, most * k, 99.0 * k, 1) / k; line(x, 302.0 + (42.0 - size), &n, size, 860.0, th.text, most); line(x, 352.0, if minutes(y) == 1 { "minute of music" } else { "minutes of music" }, 15.0, 480.0, th.text2, most);
    for (x, head, v) in [(36.0, "Top artists", &y.artists), (282.0, "Top songs", &y.songs)] {
        line(x, 420.0, head, 14.0, 560.0, th.text2, 220.0); for (i, t) in v.iter().take(5).enumerate() { let y = 447.0 + i as f32 * 27.0; line(x, y, &(i + 1).to_string(), 17.0, 800.0, th.mark, 20.0); line(x + 22.0, y, &t.name, 17.0, 580.0, th.text, 200.0); }
    }
    score(p, th, at(36.0, 0.0).x..=at(504.0, 0.0).x, at(0.0, 596.0).y);
    if let Some((g, _)) = y.genres.first() { line(36.0, 610.0, "Top genre", 14.0, 560.0, th.text2, 220.0); line(36.0, 630.0, g, 21.0, 760.0, th.text, 225.0); }
    text(p, at(504.0, 657.0), Align2::RIGHT_BOTTOM, "Nyckel", 21.0 * k, 860.0, th.mark);
}
const PICTURE: Vec2 = vec2(540.0, 675.0);
/// Lays the summary out for a picture, away from the window. The graphics card then only has to paint it.
fn sketch(api: &Api, y: &Year, art: &[String], mut th: Theme, time: f32) -> Off {
    let c = Context::default(); c.set_fonts(fonts()); c.add_font_provider(script::Fonts::new()); th.lamp = vec2(-0.707, -0.707);
    let tex: Vec<Option<TextureHandle>> = art.iter().map(|id| covers::picture(api, id).map(|i| c.load_texture("cover", i, TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR }))).collect(); let ids: Vec<Option<TextureId>> = tex.iter().map(|t| t.as_ref().map(TextureHandle::id)).collect();
    let mut input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, PICTURE)), max_texture_side: Some(4096), ..Default::default() }; input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(2.0);
    let out = c.run_ui(input, |ui| { let r = Rect::from_min_size(Pos2::ZERO, PICTURE); let p = ui.painter().with_clip_rect(r); gl::field(&p, Field { cols: th.stage, time, energy: 0.0, mouse: [0.5, 0.5, 0.0, 0.0] }); poster(&p, &th, r, y, &ids, pos2(54.0, -236.0)) });
    let scale = out.pixels_per_point; Off { shapes: c.tessellate(out.shapes, scale), tex: out.textures_delta, size: [(PICTURE.x * scale) as u32, (PICTURE.y * scale) as u32], scale }
}

impl App {
    /// The year Home invites to look back on, around the end of it, unless that was put away.
    pub fn invited(&self) -> Option<i32> { self.season.filter(|y| *y != self.cfg.past) }
    pub fn look_back(&mut self, year: i32) {
        let music = self.look.take().map(|l| l.music).unwrap_or(Music { floor: if self.cfg.clips { Floor::Clips } else { Floor::Queue }, ..Default::default() });
        self.search.open = false; self.queue_open = false; self.stage = false; self.menu = None; self.look = Some(Look { year, sum: None, cards: vec![Card::Hello], step: 0, was: None, at: self.now, saving: false, listed: false, spare: None, music }); self.flow += 1.6; self.count_year(year, None)
    }
    /// Has the year added up again from every play the server wrote down. The password is only used for that.
    pub fn read_history(&mut self, year: i32, at: String, pass: String) { let i = self.cfg.active; if let Some(x) = self.cfg.servers.get_mut(i) { x.direct = if at == x.base { String::new() } else { at.clone() }; self.cfg.save() } if let Some(l) = &mut self.look { l.spare = l.sum.take().and_then(Result::ok); l.cards = vec![Card::Hello]; (l.step, l.was, l.at) = (0, None, self.now) } self.count_year(year, Some((at, pass))) }
    fn count_year(&mut self, year: i32, sign_in: Option<(String, String)>) {
        let (key, now, keep) = (self.net.api.server.key(), Moment::now(), self.cfg.diary);
        self.net.aside(move |a| {
            let full = match sign_in.map(|(at, pass)| a.history(&at, &pass)) { None => None, Some(Err(e)) => return Msg::Year(key, year, Err(e)), Some(Ok(v)) => { let t = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64); let mut all = History::years(v, t, year); if keep { for (y, h) in &all { h.save(&key, *y) } } all.remove(&year) } };
            let counts = a.counts(); if keep && let Ok(c) = &counts { diary::note_totals(&key, &now, c) } let r = diary::look_back(&key, year, &now, counts, full).map(|y| Year { more: a.keeps_history(), ..y }); Msg::Year(key, year, r)
        });
    }
    pub fn added_up(&mut self, key: &str, year: i32, r: Result<Year, String>) { if key != self.net.api.server.key() { return } self.years = diary::years(key, &Moment::now()); let Some(l) = self.look.as_mut().filter(|l| l.year == year) else { return };
        let r = match (r, l.spare.take()) { (Ok(y), _) => Ok(Arc::new(y)), (Err(e), Some(y)) => { self.toast = Some((e, self.now)); Ok(y) } (Err(e), None) => Err(e) }; // Songs that would have to be downloaded to the server first are left out.
        if let Ok(y) = &r { l.cards = cards(y); let a = &self.net.api; l.music.songs = accompany(y, &l.cards, |s| s.live.is_empty() && !a.downloads_on_demand(s)) } l.sum = Some(r); self.follow_card()
    }
    /// Goes back to the library. Reloading the fonts drops the very large letters from the glyph atlas.
    pub fn close_year(&mut self) {
        let Some(l) = self.look.take() else { return }; self.since = self.now; self.ctx.set_fonts(fonts()); if l.music.want.is_some() { self.hush_clips() } if l.music.resume && !self.playing { self.toggle() }
    }

    // ---- the music that goes with it -----------------------------------------------------------
    /// Whether the year has the floor, so that the usual controls are about its songs and not the queue.
    pub fn clips(&self) -> bool { self.look.as_ref().is_some_and(|l| match l.music.floor { Floor::Clips => l.music.want.is_some(), Floor::Held => true, Floor::Queue => false }) }
    /// The song that is heard along with the year, since when, and its number for the desktop.
    pub fn sounding(&self) -> Option<(Arc<Song>, f64, u64)> { self.look.as_ref()?.music.now.clone() }
    /// Whether anything is playing, from the queue or along with the year.
    pub fn sounds(&self) -> bool { self.playing || self.look.as_ref().is_some_and(|l| l.music.now.is_some()) }
    /// Ends the clip. If the music was about to make way for it, it stays.
    fn hush_clips(&mut self) { self.audio.send(Cmd::Clip(None)); if self.playing { self.audio.send(Cmd::Play(true)) } }
    /// Has the song of the part on screen played, or none.
    fn follow_card(&mut self) {
        let Some(l) = &mut self.look else { return }; let m = &mut l.music; let song = if m.floor == Floor::Clips { m.songs.get(l.step).cloned().flatten() } else { None }; let id = song.as_ref().map(|s| s.id.clone()); if id == m.want { return }
        m.want = id; if song.is_some() { self.audio.send(Cmd::Clip(song)) } else { m.now = None; self.hush_clips() }
    }
    /// Hears from the player that a clip began, or that it is over or wouldn't play.
    pub fn clip(&mut self, id: &str, on: bool) {
        let now = self.now; let Some(l) = &mut self.look else { return }; let m = &mut l.music;
        if on {
            let there = m.songs.get(l.step).cloned().flatten().filter(|s| s.id == id && m.want.as_deref() == Some(id)); if let Some(s) = there { m.missed = 0; self.uid += 1; if m.now.as_ref().is_none_or(|n| n.0.id != id) { m.now = Some((s, now, self.uid)) } }
            // The music has made way, and waits where it was.
            if self.playing && m.floor == Floor::Clips { m.resume = true; self.playing = false; self.report() } return
        }
        if m.want.as_deref() != Some(id) { return } m.want = None; m.now = None; m.missed += 1; if m.missed > 3 { return }
        // Someone who stays gets the next of their songs.
        let Some(Ok(y)) = &l.sum else { return }; let a = &self.net.api; let v: Vec<&Arc<Song>> = y.songs.iter().map(|t| &t.song).filter(|s| s.live.is_empty() && !a.downloads_on_demand(s)).collect(); let at = v.iter().position(|s| s.id == id).map_or(0, |i| i + 1);
        if let Some(s) = v.get(at).or(v.first()) && let Some(x) = m.songs.get_mut(l.step) { *x = Some(Arc::clone(s)); self.follow_card() }
    }
    /// Pauses the songs of the year, or goes on with them. False if this is about the queue.
    pub fn hold_clips(&mut self) -> bool {
        let playing = self.playing; let Some(l) = &mut self.look else { return false }; let m = &mut l.music;
        match m.floor { Floor::Queue => return false, Floor::Held => m.floor = Floor::Clips, Floor::Clips if m.want.is_none() && !(playing && l.sum.is_none()) => return l.sum.is_none(), Floor::Clips => { m.floor = Floor::Held; m.resume = false } } self.follow_card(); !playing
    }
    /// Leaves the floor to the queue, because something was picked to be played.
    pub fn take_over(&mut self) { if let Some(l) = &mut self.look { l.music.floor = Floor::Queue; l.music.resume = false; self.follow_card() } }
    /// Silences this screen, or has it play its songs. That is kept for the next time, unless it was other music that was silenced. What was on before comes back at the end either way.
    fn switch_clips(&mut self, on: bool) {
        let Some(m) = self.look.as_mut().map(|l| &mut l.music) else { return }; let queue = m.floor == Floor::Queue; m.missed = 0; if on || !queue { self.cfg.clips = on } if on && self.cfg.volume < 0.01 { self.mute() } self.cfg.save();
        if !on && self.playing { if let Some(l) = &mut self.look { l.music.floor = Floor::Queue } self.toggle(); if let Some(l) = &mut self.look { l.music.resume = true } } if let Some(l) = &mut self.look { l.music.floor = if on { Floor::Clips } else { Floor::Held } } self.follow_card()
    }
    /// Plays one of the songs on a card for real, or pauses it if it is already heard.
    fn pick(&mut self, all: &[Arc<Song>], i: usize) { if self.hears(&all[i].id) || self.song().is_some_and(|s| s.id == all[i].id) && !self.clips() { self.toggle() } else { self.shuffle = false; self.play_all(all, i, false) } }
    fn hears(&self, id: &str) -> bool { match self.sounding() { Some(n) => n.0.id == id, None => self.playing && self.song().is_some_and(|s| s.id == id) } }

    pub fn leaf(&mut self, by: i32) { let Some(l) = &mut self.look else { return }; let to = l.step as i32 + by; if to < 0 || to >= l.cards.len() as i32 { return } l.was = Some(l.step); l.step = to as usize; l.at = self.now; if !self.m.reduce { self.flow += 1.6 } self.follow_card() }
    pub fn year_keys(&mut self, ui: &Ui) {
        let (esc, next, prev, enter, space) = ui.input(|i| { let k = |k| i.key_pressed(k) && !i.modifiers.any(); (k(Key::Escape), k(Key::ArrowRight) || k(Key::PageDown), k(Key::ArrowLeft) || k(Key::PageUp) || k(Key::Backspace), k(Key::Enter), k(Key::Space)) }); let focused = ui.memory(|m| m.focused().is_some());
        if esc { if !self.close_menu() && !self.close_sheet() { self.close_year() } return } if self.covered() { return } if next || enter && !focused { self.leaf(1) } if prev { self.leaf(-1) } if space && !focused { self.toggle() }
        let (v, m) = ui.input(|i| { let k = |k| i.key_pressed(k) && i.modifiers.command; (k(Key::ArrowUp) as i32 - k(Key::ArrowDown) as i32, i.key_pressed(Key::M) && !i.modifiers.any()) }); if v != 0 { self.set_volume(self.cfg.volume + v as f32 * 0.05); self.cfg.save() } if m { self.mute() }
    }
    /// Every card is lit by the cover it is about.
    pub fn year_colours(&mut self) -> Option<Palette> {
        let l = self.look.as_ref()?; let first = Some(Palette::onboarding(0)); let Some(Ok(y)) = &l.sum else { return first }; let y = y.clone(); let pick = |v: &[Top], i: usize| v.get(i).or(v.first()).map(|t| t.song.clone());
        let song = match l.cards[l.step] { Card::Hello => return first, Card::Time => pick(&y.artists, 1), Card::Artist => pick(&y.artists, 0), Card::Songs => pick(&y.songs, 0), Card::Album | Card::Poster => pick(&y.albums, 0), Card::Sound => pick(&y.albums, 1), Card::Hours => pick(&y.songs, 1) }?;
        let art = self.art(&song); self.covers.palette(&art)
    }

    pub fn year_ui(&mut self, ui: &mut Ui) {
        let now = self.now; let Some(l) = &self.look else { return }; let w = self.win; let calm = self.m.reduce; let (year, step, n, sum) = (l.year, l.step, l.cards.len(), l.sum.clone()); let t = (self.now - l.at) as f32;
        let old = l.was.filter(|_| t < SINK && !calm); let since = l.at + if l.was.is_some() && !calm { SINK as f64 } else { 0.0 }; let card = l.cards[old.unwrap_or(step)]; let gone = if old.is_some() { self.m.moving = true; smooth(0.0, 1.0, t / SINK) } else { 0.0 };
        let lamp = self.lamp(ui, 0.55); let x0 = (w.width() * 0.075).max(56.0); let s = Scene { p: self.layer(ui, 1.0 - gone), x0, x1: w.right() - x0, h: w.height(), lamp, since, gone, live: old.is_none() && !self.covered(), th: self.th, year }; let th = self.th;
        // A click on nothing in particular turns the page, back on the left edge and on everywhere else.
        let told = matches!(card, Card::Hello | Card::Poster); if block(ui, "year", w) && s.live && !told { let left = ui.input(|i| i.pointer.interact_pos()).is_some_and(|q| q.x < w.width() * 0.25); self.leaf(if left { -1 } else { 1 }) }

        match (&sum, card) {
            (Some(Ok(y)), Card::Time) => self.year_time(ui, &s, y), (Some(Ok(y)), Card::Artist) => self.year_artist(ui, &s, y), (Some(Ok(y)), Card::Songs) => self.year_songs(ui, &s, y), (Some(Ok(y)), Card::Album) => self.year_album(ui, &s, y),
            (Some(Ok(y)), Card::Sound) => self.year_sound(ui, &s, y), (Some(Ok(y)), Card::Hours) => self.year_hours(ui, &s, y), (Some(Ok(y)), Card::Poster) => self.year_poster(ui, &s, y), _ => self.year_hello(ui, &s, &sum),
        }
        if self.look.is_none() { return }

        let p = self.layer(ui, 1.0); let live = !self.covered();
        if n > 1 {
            // How far along this is.
            let (a, b) = (x0, s.x1 - 126.0); let gap = 10.0; let one = (b - a - gap * (n - 1) as f32) / n as f32; say(ui, Id::unique("year-steps"), Rect::from_min_max(pos2(a, 34.0), pos2(b, 46.0)), Role::Label, &format!("Part {} of {n}", step + 1));
            for i in 0..n { let r = Rect::from_min_size(pos2(a + i as f32 * (one + gap), 36.0), vec2(one, 8.0)); mould(&p, &th, r, 4.0, -1.0, 2.0); let k = self.m.flag(Id::unique(("year-step", i)), i <= step, SNAP).clamp(0.0, 1.0); if k > 0.02 { p.rect_filled(r.shrink(2.0).with_max_x(mix(r.left() + 2.0, r.right() - 2.0, k)), round(2.0), th.live); } }
        }
        if round_btn(ui, &p, &mut self.m, &th, Id::unique("year-close"), "Close", pos2(s.x1 - 22.0, 40.0), 44.0, ic::X, 18.0, th.text, 1.0, None, live).click { return self.close_year() }
        if n > 1 {
            let on = (self.playing || self.look.as_ref().is_some_and(|l| l.music.floor == Floor::Clips)) && self.cfg.volume >= 0.01; if round_btn(ui, &p, &mut self.m, &th, Id::unique("year-music"), if on { "Turn the music off" } else { "Turn the music on" }, pos2(s.x1 - 76.0, 40.0), 44.0, if on { ic::SPEAKER_HIGH } else { ic::SPEAKER_SLASH }, 18.0, th.text, 1.0, None, live).click { self.switch_clips(!on) }
            // What is heard right now.
            if let Some((song, at, _)) = self.sounding() && let e = smooth(0.0, 0.6, (now - at) as f32) && let line = if song.artist.is_empty() { song.title.clone() } else { format!("{} by {}", song.title, song.artist) } && e > 0.0 { let q = self.layer(ui, e); let r = text_in(&q, pos2(s.x1, 82.0), Align2::RIGHT_CENTER, &line, 14.5, 500.0, th.text2, s.wide() * 0.42); icon(&q, pos2(r.left() - 15.0, 82.0), ic::MUSIC_NOTE, 15.0, th.mark); say(ui, Id::unique("year-heard"), r, Role::Label, &format!("Playing {line}")) }
        }
        if step > 0 {
            let y = w.bottom() - 58.0; let last = step + 1 == n; let c = pos2(s.x1 - 30.0, y); if round_btn(ui, &p, &mut self.m, &th, Id::unique("year-back"), "Back", if last { c } else { c - vec2(76.0, 0.0) }, 52.0, ic::ARROW_LEFT, 20.0, th.text, 1.0, None, live).click { self.leaf(-1) }
            if !last { let r = Rect::from_center_size(c, Vec2::splat(60.0)); let id = Id::unique("year-next"); let h = hit(ui, id, r, live); tag(ui, id, Role::Button, "Next"); let lv = level(&mut self.m, id, &h, 0.86, false); mould_in(&p, &th, r, 30.0, lv, 7.0, th.accent); if h.focus { ring(&p, &th, r, 30.0) } icon(&p, c, ic::ARROW_RIGHT, 23.0, th.on_accent); if h.click { self.leaf(1) } }
        }
        // The surface drifts a little, so it never looks like a flat fill.
        self.flow = self.flow.max(if calm { 0.0 } else { 0.35 }); if !calm { self.ctx.request_repaint_after_secs(1.0 / 30.0) }
    }

    // ---- what the cards share ------------------------------------------------------------------
    /// How far item `i` has come in, `after` seconds into the card.
    fn comes(&mut self, s: &Scene, after: f64, i: usize) -> f32 { if s.gone > 0.0 { 1.0 } else { self.m.enter(s.since + after, i) } }
    /// The painter for something that comes in, and how far below its place it still is.
    fn rising(&mut self, s: &Scene, after: f64, i: usize) -> (Painter, f32) { let e = self.comes(s, after, i); let mut p = s.p.clone(); p.multiply_opacity(e); (p, (1.0 - e) * 30.0) }
    /// The line a card starts with, and all of it in words for a screen reader.
    fn lead(&mut self, ui: &Ui, s: &Scene, line: &str, told: &str) {
        let (p, up) = self.rising(s, 0.0, 0); let size = (s.wide() * 0.026).clamp(24.0, 38.0); let r = text(&p, pos2(s.x0, s.y(0.115) + up), Align2::LEFT_TOP, line, size, 640.0, s.th.text2);
        if s.gone == 0.0 { say(ui, Id::unique("year-lead"), r, Role::Heading, line); announce(ui, Id::unique(("year-told", line)), Rect::from_min_size(pos2(s.x0, r.bottom()), vec2(s.wide(), 40.0)), told, false) }
    }
    /// A name carved into the surface, up to two lines tall. Returns where it ends.
    #[allow(clippy::too_many_arguments)]
    fn carve(&mut self, ui: &Ui, s: &Scene, key: &str, name: &str, at: Pos2, most: f32, wide: f32, tall: f32) -> f32 {
        let size = fit(&s.p, name, most, wide, tall, 2); let e = self.comes(s, 0.05, 0); let g = layout(&s.p, name, size, 860.0, Color32::WHITE, wide * 1.02, 2); let r = Rect::from_min_size(at, g.size()); let over = s.live && ui.input(|i| i.pointer.hover_pos()).is_some_and(|q| r.contains(q));
        let lv = (self.m.to(Id::unique(("carve", key, name)), if over { -1.0 } else { 1.0 }, Spec { k: 190.0, c: if over { 24.0 } else { 14.0 } }) * e).clamp(-1.0, 1.0); let area = r.expand(size * 0.3).intersect(self.win); gl::relief_mask(&s.p, area);
        let mut o = s.p.clone(); o.multiply_opacity(e); o.galley_with_override_text_color(r.min + vec2(-size * 0.035, (1.0 - e) * size * 0.3), g, Color32::from_rgb(255, ((0.5 + 0.5 * lv) * 255.0) as u8, 255)); gl::relief(&s.p, &s.th, area, s.th.text, s.lamp, (size * 0.09).clamp(4.0, 12.0)); r.bottom()
    }
    /// The cover a card is about, on a raised plate that leans toward the pointer. Returns whether it was clicked.
    fn mounted(&mut self, ui: &Ui, s: &Scene, key: &str, t: &Top, r: Rect, opens: &str) -> bool {
        let (p, up) = self.rising(s, 0.12, 0); let r = r.translate(vec2(0.0, up)); let id = Id::unique(("year-cover", key)); let h = hit(ui, id, r, s.live && !opens.is_empty()); tag(ui, id, Role::Button, opens); let over = s.live && ui.input(|i| i.pointer.hover_pos()).is_some_and(|q| r.contains(q));
        let tilt = self.tilt(ui, id, r, over); mould(&p, &s.th, r.expand(14.0), 36.0, 1.0, 13.0); let art = self.art(&t.song); self.cover(&p, &art, Slab { rect: r, radius: 22.0, rot: 0.0, tilt }, self.fine(r.width()), 1.0); if h.focus { ring(&p, &s.th, r.expand(14.0), 36.0) } h.click
    }
    /// A large answer with what it means below it.
    fn fact(&mut self, s: &Scene, i: usize, at: Pos2, big: &str, small: &str, wide: f32) {
        let (p, up) = self.rising(s, 0.35, i * 4); let size = fit(&p, big, (s.y(0.062)).clamp(34.0, 56.0), wide, 200.0, 1); let r = text_in(&p, at + vec2(0.0, up), Align2::LEFT_TOP, big, size, 860.0, s.th.text, wide); let g = layout(&p, small, 17.0, 460.0, s.th.text2, wide, 2); p.galley(pos2(at.x, r.bottom() + 2.0), g, s.th.text2);
    }
    fn small_print(&mut self, s: &Scene, line: &str) { let (p, _) = self.rising(s, 0.8, 0); let g = layout(&p, line, 14.5, 440.0, s.th.text2, (s.wide() - 190.0).min(780.0), 3); let y = s.h - 34.0 - g.size().y; p.galley(pos2(s.x0, y), g, s.th.text2); }

    // ---- the cards -----------------------------------------------------------------------------
    fn year_hello(&mut self, ui: &Ui, s: &Scene, sum: &Option<Result<Arc<Year>, String>>) {
        let w = self.win; let th = s.th; let p = self.layer(ui, 1.0); let size = (s.wide() / 2.76).min(s.y(0.60)); let name = s.year.to_string(); gl::relief_mask(&p, w); self.lettering(ui, &p, Letters { key: Id::unique(("year-letter", s.year)), lines: &[&name], since: s.since, gone: s.gone, size, at: pos2(s.x0 - size * 0.035, s.y(0.075)), even: false, wave: sum.is_none(), sinks: true }); gl::relief(&p, &th, w, th.accent, s.lamp, 24.0);
        let reading = self.look.as_ref().is_some_and(|l| l.spare.is_some()); let (line, go) = match sum { None if reading => ("Reading your history".to_owned(), ""), None => ("Gathering your memories".to_owned(), ""), Some(Err(e)) => (e.clone(), "Try again"), Some(Ok(y)) if y.plays == 0 => (format!("{} is still a blank page. Let's put some music on it :)", s.year), "Close"), Some(Ok(_)) => ("What a year :) Shall we look back?".into(), "Look back") };
        let (p, up) = self.rising(s, 0.22, 0); let g = layout(&p, &line, (w.width() * 0.024).clamp(22.0, 36.0), 640.0, th.text, s.wide(), 2); let y = s.y(0.71).min(s.h - g.size().y - 208.0) + up; let r = Rect::from_min_size(pos2(s.x0, y), g.size()); p.galley(r.min, g, th.text); say(ui, Id::unique("year-title"), Rect::from_min_size(pos2(s.x0, s.y(0.1)), vec2(size * 2.0, size)), Role::Heading, &format!("{name} in music")); announce(ui, Id::unique("year-line"), r, &line, false);
        if sum.is_none() && self.now - s.since > 5.0 { text(&p, pos2(s.x0, r.bottom() + 12.0), Align2::LEFT_TOP, "I'm asking your server about every song you played. With many songs that takes a moment, thanks for waiting.", 17.0, 450.0, th.text2); }
        if go.is_empty() { return } let (h, b) = big_pill(ui, &p, &mut self.m, &th, Id::unique("year-go"), pos2(s.x0, r.bottom() + 26.0), "", go, 72.0, true, s.live); if h.click { match go { "Try again" => self.look_back(s.year), "Close" => self.close_year(), _ => self.leaf(1) } return }
        let mut x = b.right() + 18.0;
        // A history the server keeps itself beats anything worked out from totals.
        if let Some(Ok(y)) = sum && let Some(here) = y.more && y.plays > 0 {
            let (h, r) = big_pill(ui, &p, &mut self.m, &th, Id::unique("year-history"), pos2(x, b.top()), ic::CLOCK_COUNTER_CLOCKWISE, if y.whole.is_some() { "Update" } else { "Use my full history" }, 72.0, false, s.live); x = r.right() + 18.0; if h.click { let at = self.cfg.server().map(|x| x.direct.clone()).filter(|d| !d.is_empty()).unwrap_or_else(|| if here { self.net.api.server.base.clone() } else { String::new() }); return self.open_sheet(Dialog::History(s.year, here), at, String::new()) }
            let why = if let Some(t) = y.whole { format!("This comes from the history on your server, read on {}.", day(t.month, t.day)) } else if here { "Your server keeps a history of every play. With your password I can read it, so the numbers are exact and include your other devices.".into() } else { "Recent versions of Navidrome keep a history of every play. With it, the numbers are exact and include your other devices.".into() };
            let g = layout(&p, &why, 16.0, 450.0, th.text2, s.wide().min(760.0), 2); let r = Rect::from_min_size(pos2(s.x0 + 2.0, b.bottom() + 18.0), g.size()); say(ui, Id::unique("year-why"), r, Role::Label, &why); p.galley(r.min, g, th.text2);
        }
        for y in self.years.clone().into_iter().filter(|y| *y != s.year) { let (h, r) = big_pill(ui, &p, &mut self.m, &th, Id::unique(("year-other", y)), pos2(x, b.center().y - 25.0), "", &y.to_string(), 50.0, false, s.live); x = r.right() + 12.0; if h.click { return self.look_back(y) } }
    }
    fn year_time(&mut self, ui: &Ui, s: &Scene, y: &Arc<Year>) {
        let n = minutes(y); let unit = if n == 1 { "minute" } else { "minutes" }; let songs = format!("You played {} by {}, {} in all.", count(y.n[0], "song"), count(y.n[1], "artist"), count(y.plays as usize, "play")); let more = if n >= 120 { format!("That is {} of music, and every bit of it was yours.\n{songs}", long(y.secs)) } else { songs };
        self.lead(ui, s, &format!("In {} you listened for", y.year), &format!("{} {unit}. {more}", figure(n)));
        // It counts up as it rises, and every figure keeps to its own place.
        let last = figure(n); let units: f32 = last.chars().map(|c| if c == ',' { COMMA } else { DIGIT }).sum(); let size = s.y(0.44).min(s.wide() / units); let k = if self.m.reduce || s.gone > 0.0 { 1.0 } else { ease_out((self.now - s.since) as f32 / 1.9) }; if k < 1.0 { self.m.moving = true } let shown = figure(((n as f32 * k).round() as usize).clamp(1, n)); let shown = if k > 0.998 { last } else { shown };
        let top = s.y(0.17); let r = Rect::from_min_size(pos2(0.0, top - size * 0.1), vec2(self.win.width(), size * 1.4)).intersect(self.win); gl::relief_mask(&s.p, r); self.lettering(ui, &s.p, Letters { key: Id::unique(("year-minutes", y.year)), lines: &[&shown], since: s.since, gone: s.gone, size, at: pos2(s.x0 - size * 0.02, top), even: true, wave: false, sinks: false }); gl::relief(&s.p, &s.th, r, s.th.mark, s.lamp, 16.0);
        let (p, up) = self.rising(s, 0.2, 0); let u = text(&p, pos2(s.x0, top + size * 1.08 + up), Align2::LEFT_TOP, unit, s.y(0.085).clamp(44.0, 88.0), 860.0, s.th.text); let (p, up) = self.rising(s, 0.5, 0); let g = layout(&p, &more, 21.0, 470.0, s.th.text2, s.wide().min(860.0), 3); p.galley(pos2(s.x0 + 2.0, u.bottom() + 14.0 + up), g, s.th.text2);
        if let Some(d) = y.since { self.small_print(s, &format!("Your server began its history on {}. From before that, only music you added in {} is in here.", day(d.month, d.day), y.year)) } else if !y.exact { let next = if self.cfg.diary { " I write the totals down every January, so the next year will be exact." } else { "" }; self.small_print(s, &format!("Your server keeps one total per song, not one per year. Songs you had before {} are in here with all their plays.{next}", y.year)) }
    }
    fn year_artist(&mut self, ui: &Ui, s: &Scene, y: &Arc<Year>) {
        let t = &y.artists[0]; let of = format!("{} of {}, {} in all", count(t.plays as usize, "play"), if t.songs == 1 { "one song".into() } else { count(t.songs as usize, "different song") }, span(t.secs as u32)); let rest: Vec<&Top> = y.artists.iter().skip(1).take(4).collect();
        let told = if rest.is_empty() { String::new() } else { format!(" After that: {}.", rest.iter().map(|t| format!("{}, {}", t.name, count(t.plays as usize, "play"))).collect::<Vec<_>>().join("; ")) }; self.lead(ui, s, "Your artist of the year", &format!("{}. {of}.{told}", t.name));
        let side = s.y(0.44).min(s.wide() * 0.34); let r = Rect::from_min_size(pos2(s.x1 - side - 14.0, s.y(0.15) + 14.0), Vec2::splat(side)); let opens = if t.id.is_empty() { String::new() } else { format!("Go to {}", t.name) };
        let wide = r.left() - 14.0 - 48.0 - s.x0; let low = self.carve(ui, s, "artist", &t.name, pos2(s.x0, s.y(0.19)), s.y(0.19).min(self.win.width() * 0.12), wide, s.y(0.42)); let (p, up) = self.rising(s, 0.3, 0); let mut g = layout(&p, &of, 21.0, 470.0, s.th.text2, wide, 2); if g.rows.len() > 1 { g = layout(&p, &of.replacen(", ", ",\n", 1), 21.0, 470.0, s.th.text2, wide, 2) } p.galley(pos2(s.x0 + 2.0, low + 14.0 + up), g, s.th.text2);
        if self.mounted(ui, s, "artist", t, r, &opens) { return self.go(Page::Artist(t.id.clone()), None) }
        let col = (s.wide() + 20.0) / rest.len().max(1) as f32; for (i, t) in rest.into_iter().enumerate() {
            let (p, up) = self.rising(s, 0.4, i * 3); let x = s.x0 + i as f32 * col.min(290.0); let y = s.y(0.745) + up; let most = col.min(290.0) - 24.0; text(&p, pos2(x, y), Align2::LEFT_TOP, &(i + 2).to_string(), 19.0, 800.0, s.th.mark);
            let size = fit(&p, &t.name, 21.0, most, 99.0, 1); text_in(&p, pos2(x, y + 27.0), Align2::LEFT_TOP, &t.name, size, 640.0, s.th.text, most); text(&p, pos2(x, y + 56.0), Align2::LEFT_TOP, &count(t.plays as usize, "play"), 15.5, 440.0, s.th.text2);
        }
    }
    fn year_songs(&mut self, ui: &Ui, s: &Scene, y: &Arc<Year>) {
        let t = &y.songs[0]; let all: Vec<_> = y.songs.iter().map(|t| t.song.clone()).collect(); let told: Vec<String> = y.songs.iter().take(5).enumerate().map(|(i, t)| format!("{}: {} by {}, {}", i + 1, t.name, t.song.artist, count(t.plays as usize, "play"))).collect(); self.lead(ui, s, if y.songs.len() == 1 { "Your song of the year" } else { "Your songs of the year" }, &format!("{}.", told.join(". ")));
        let side = s.y(0.42).min(s.wide() * 0.30); let r = Rect::from_min_size(pos2(s.x0 + 14.0, s.y(0.19) + 14.0), Vec2::splat(side)); let on = |a: &App, id: &str| a.hears(id);
        if self.mounted(ui, s, "song", t, r, &format!("Play {}", t.name)) { self.pick(&all, 0) }
        let wide = side + 28.0; let (p, up) = self.rising(s, 0.25, 0); let g = layout(&p, &t.name, 29.0, 820.0, if on(self, &t.song.id) { s.th.mark } else { s.th.text }, wide, 2); let mut low = r.bottom() + 28.0 + up; let tall = g.size().y; p.galley(pos2(s.x0, low), g, s.th.text); low += tall + 4.0; low = self.link(ui, &p, pos2(s.x0, low), &t.song.artist, 17.0, &t.song.artist_id, s.live, wide).bottom(); if self.look.is_none() { return } text(&p, pos2(s.x0, low + 3.0), Align2::LEFT_TOP, &count(t.plays as usize, "play"), 16.0, 460.0, s.th.text2);
        let x = r.right() + 14.0 + 54.0; let tall = ((s.y(0.80) - s.y(0.19)) / 4.0).min(132.0);
        for (i, t) in y.songs.iter().enumerate().skip(1).take(4) {
            let (p, up) = self.rising(s, 0.15, i * 3); let b = Rect::from_min_max(pos2(x, s.y(0.19) + (i - 1) as f32 * tall + up), pos2(s.x1, s.y(0.19) + i as f32 * tall + up - 8.0)); let id = Id::unique(("year-song", i)); let h = hit(ui, id, b, s.live); let now = on(self, &t.song.id); tag_on(ui, id, Role::Button, &format!("Play {} by {}", t.name, t.song.artist), now); let lv = level(&mut self.m, id, &h, 0.0, now); mould(&p, &s.th, b, 26.0, lv, 6.0); if h.focus { ring(&p, &s.th, b, 26.0) }
            let c = Rect::from_center_size(pos2(b.left() + 62.0 + tall * 0.33, b.center().y), Vec2::splat(tall * 0.66)); text(&p, pos2(b.left() + 32.0, b.center().y), Align2::CENTER_CENTER, &(i + 1).to_string(), 26.0, 820.0, s.th.mark); let art = self.art(&t.song); cast(&p, &s.th, c, 12.0, 0.0, 4.0, p.opacity()); self.cover(&p, &art, Slab::new(c, 12.0), self.fine(c.width()), 1.0);
            let n = text(&p, pos2(b.right() - 24.0, b.center().y), Align2::RIGHT_CENTER, &count(t.plays as usize, "play"), 16.0, 480.0, s.th.text2); let most = n.left() - c.right() - 38.0; text_in(&p, pos2(c.right() + 20.0, b.center().y - 12.0), Align2::LEFT_CENTER, &t.name, 21.0, 640.0, if now { s.th.mark } else { s.th.text }, most); text_in(&p, pos2(c.right() + 20.0, b.center().y + 14.0), Align2::LEFT_CENTER, &t.song.artist, 15.5, 440.0, s.th.text2, most);
            if h.click { self.pick(&all, i) }
        }
    }
    fn year_album(&mut self, ui: &Ui, s: &Scene, y: &Arc<Year>) {
        let t = &y.albums[0]; let of = format!("{}, {}", count(t.plays as usize, "play"), span(t.secs as u32)); let rest: Vec<&Top> = y.albums.iter().skip(1).take(4).collect(); let told = if rest.is_empty() { String::new() } else { format!(" After that: {}.", rest.iter().map(|t| t.name.clone()).collect::<Vec<_>>().join("; ")) }; self.lead(ui, s, "Your album of the year", &format!("{} by {}. {of}.{told}", t.name, t.song.artist));
        let side = s.y(0.54).min(s.wide() * 0.40); let r = Rect::from_min_size(pos2(s.x0 + 14.0, s.y(0.20) + 14.0), Vec2::splat(side)); let x = r.right() + 14.0 + 52.0; let wide = s.x1 - x;
        let low = self.carve(ui, s, "album", &t.name, pos2(x, s.y(0.19)), s.y(0.115), wide, s.y(0.27)); let (p, up) = self.rising(s, 0.3, 0); let a = self.link(ui, &p, pos2(x, low + 12.0 + up), &t.song.artist, 21.0, &t.song.artist_id, s.live, wide); if self.look.is_none() { return } let low = text(&p, pos2(x, a.bottom() + 6.0), Align2::LEFT_TOP, &of, 18.0, 460.0, s.th.text2).bottom() - up;
        let opens = if t.id.is_empty() { String::new() } else { format!("Open {}", t.name) }; if self.mounted(ui, s, "album", t, r, &opens) { return self.go(Page::Album(t.id.clone()), None) }
        let gap = 22.0; let one = ((wide - gap * 3.0) / 4.0).min(s.y(0.17)); let top = (r.bottom() - one - 34.0).max(low + 20.0); for (i, t) in rest.into_iter().enumerate() {
            let (p, up) = self.rising(s, 0.4, i * 3); let c = Rect::from_min_size(pos2(x + i as f32 * (one + gap), top + up), Vec2::splat(one)); let id = Id::unique(("year-album", i)); let h = hit(ui, id, c, s.live && !t.id.is_empty()); tag(ui, id, Role::Button, &format!("Open {}", t.name)); let o = self.m.flag(id, h.over, SNAP); let c = c.translate(vec2(0.0, -4.0 * o)); cast(&p, &s.th, c, 14.0, 0.0, 6.0 + 3.0 * o, p.opacity()); let art = self.art(&t.song); self.cover(&p, &art, Slab::new(c, 14.0), self.fine(c.width()), 1.0); if h.focus { ring(&p, &s.th, c, 14.0) }
            text_in(&p, pos2(c.left() + 2.0, top + one + 10.0 + up), Align2::LEFT_TOP, &format!("{}  {}", i + 2, t.name), 14.5, 560.0, s.th.text, one); if h.click { return self.go(Page::Album(t.id.clone()), None) }
        }
    }
    fn year_sound(&mut self, ui: &Ui, s: &Scene, y: &Arc<Year>) {
        let told: Vec<String> = y.genres.iter().map(|(g, k)| format!("{g}, {:.0} percent", k * 100.0)).collect(); let mut facts = vec![]; if let Some(d) = y.decade { facts.push((format!("The {d}s"), "Where most of it comes from")) } if y.fresh > 0 { facts.push((figure(y.fresh as usize), if y.fresh == 1 { "song that was new to your library" } else { "songs that were new to your library" })) } let more: String = facts.iter().map(|(a, b)| format!(" {a}: {b}.")).collect(); self.lead(ui, s, "What it sounded like", &format!("{}.{more}", told.join("; ")));
        let most = y.genres[0].1.max(0.01); let tall = (s.y(0.47) / y.genres.len().max(4) as f32).min(96.0); let col = s.wide() * 0.34;
        for (i, (g, k)) in y.genres.iter().enumerate() {
            let (p, up) = self.rising(s, 0.08, i * 4); let cy = s.y(0.215) + (i as f32 + 0.5) * tall + up; let size = fit(&p, g, [46.0, 38.0, 32.0, 28.0, 25.0][i.min(4)], col - 30.0, 99.0, 1); text_in(&p, pos2(s.x0, cy), Align2::LEFT_CENTER, g, size, 840.0, s.th.text, col - 30.0);
            let bar = Rect::from_min_max(pos2(s.x0 + col, cy - 15.0), pos2(s.x1 - 84.0, cy + 15.0)); mould(&p, &s.th, bar, 15.0, -1.0, 4.0); let e = self.comes(s, 0.25, i * 5); let fill = bar.shrink(5.0); let to = mix(fill.left() + 20.0, fill.right(), (k / most).clamp(0.0, 1.0) * e); mould_in(&p, &s.th, fill.with_max_x(to), 10.0, 0.7, 3.0, s.th.live); text(&p, pos2(s.x1, cy), Align2::RIGHT_CENTER, &format!("{:.0}%", k * 100.0), 20.0, 640.0, s.th.text);
        }
        let mut x = s.x0; for (i, (a, b)) in facts.iter().enumerate() { self.fact(s, i, pos2(x, s.y(0.755)), a, b, 330.0); x += 370.0 }
    }
    fn year_hours(&mut self, ui: &Ui, s: &Scene, y: &Arc<Year>) {
        let Some(h) = &y.habits else { return }; let top = (0..24).max_by(|a, b| h.hours[*a].total_cmp(&h.hours[*b])).unwrap_or(0); let most = h.hours[top].max(1.0); let facts = [(format!("{top:02}:00"), "The hour you listened most".to_owned()), (day(h.best.0, h.best.1), format!("Your longest day, {}", span(h.best.2 as u32))), (count(h.streak as usize, "day"), "The most days in a row with music".into())];
        self.lead(ui, s, "When you listened", &facts.iter().map(|(a, b)| format!("{b}: {a}.")).collect::<Vec<_>>().join(" ")); let (t, b) = (s.y(0.21), s.y(0.62)); let step = s.wide() / 24.0; let wide = (step * 0.56).min(30.0);
        for i in 0..24 {
            let (p, _) = self.rising(s, 0.02, i); let x = s.x0 + (i as f32 + 0.5) * step; let bar = Rect::from_min_max(pos2(x - wide * 0.5, t), pos2(x + wide * 0.5, b)); mould(&p, &s.th, bar, wide * 0.5, -1.0, 3.5); let k = h.hours[i] / most; let e = self.comes(s, 0.2, i);
            if k > 0.004 { let f = bar.shrink(4.0); let tall = (f.height() * k * e).max(f.width()); mould_in(&p, &s.th, f.with_min_y(f.bottom() - tall), f.width() * 0.5, 0.7, 2.5, if i == top { s.th.live } else { lerp(s.th.live, s.th.stage[0].color(), 0.55) }) } if i % 6 == 0 || i == 23 { text(&p, pos2(x, b + 18.0), Align2::CENTER_CENTER, &format!("{i:02}:00"), 14.0, 480.0, s.th.text2); }
        }
        let col = (s.wide() - 60.0) / 3.0; for (i, (a, b)) in facts.iter().enumerate() { self.fact(s, i, pos2(s.x0 + i as f32 * col, s.y(0.70)), a, b, col - 30.0) } if y.whole.is_none() { self.small_print(s, "This part is about what we listened to on this computer.") }
    }
    fn year_poster(&mut self, ui: &Ui, s: &Scene, y: &Arc<Year>) {
        let tall = (s.h - 60.0 - s.y(0.105)).min(s.wide() * 0.62); let (p, up) = self.rising(s, 0.0, 0); let r = Rect::from_min_size(pos2(s.x0, s.y(0.105) + up), vec2(tall * 0.8, tall)); mould(&p, &s.th, r, 34.0, 1.0, 13.0);
        let ids: Vec<String> = y.albums.iter().take(5).map(|a| self.art(&a.song)).collect(); let art: Vec<Option<TextureId>> = ids.iter().enumerate().map(|(i, id)| { let s = self.fine(r.width() / 540.0 * if i == 0 { 228.0 } else { 108.0 }); self.covers.get(id, s).map(|t| t.0) }).collect(); poster(&p, &s.th, r, y, &art, s.lamp);
        let x = r.right() + 60.0; let wide = s.x1 - x; let head = format!("That was your {}", y.year); let (p, up) = self.rising(s, 0.2, 0); let size = fit(&p, &head, 54.0, wide, s.y(0.3), 3); let g = layout(&p, &head, size, 860.0, s.th.text, wide * 1.02, 3); let mut low = s.y(0.20) + up; let hr = Rect::from_min_size(pos2(x, low), g.size()); p.galley(hr.min, g, s.th.text);
        if s.gone == 0.0 { say(ui, Id::unique("year-lead"), hr, Role::Heading, &head); let names = |v: &[Top]| v.iter().take(5).map(|t| t.name.clone()).collect::<Vec<_>>().join("; "); announce(ui, Id::unique("year-told"), r, &format!("{} minutes of music. Top artists: {}. Top songs: {}.", figure(minutes(y)), names(&y.artists), names(&y.songs)), false) } low = hr.bottom() + 34.0;
        let (saving, listed) = self.look.as_ref().map_or((false, false), |l| (l.saving, l.listed)); let (p, up) = self.rising(s, 0.3, 0); let (h, b) = big_pill(ui, &p, &mut self.m, &s.th, Id::unique("year-save"), pos2(x, low + up), ic::IMAGE, if saving { "Saving" } else { "Save as a picture" }, 60.0, true, s.live && !saving);
        if h.click { if let Some(l) = &mut self.look { l.saving = true } let (y, th, time) = (y.clone(), s.th, self.now as f32 * 0.1); self.net.aside(move |a| Msg::Poster(y.year, Box::new(sketch(a, &y, &ids, th, time)))) } low = b.bottom() - up + 18.0;
        // Songs that were only ever fetched from outside the library can't go into a playlist on the server.
        let songs: Vec<_> = y.songs.iter().map(|t| t.song.clone()).collect(); let mine: Vec<String> = songs.iter().filter(|s| !s.id.starts_with("ext-")).map(|s| s.id.clone()).collect();
        if !mine.is_empty() { let (p, up) = self.rising(s, 0.3, 4); let (h, b) = big_pill(ui, &p, &mut self.m, &s.th, Id::unique("year-list"), pos2(x, low + up), ic::PLAYLIST, if listed { "Playlist made" } else { "Make a playlist" }, 60.0, false, s.live && !listed); if h.click { if let Some(l) = &mut self.look { l.listed = true } let name = format!("My top songs of {}", y.year); self.net.edit(move |a| { let r = a.new_playlist(&name, &mine); Msg::Changed(String::new(), false, r, format!("Created {name}")) }) } low = b.bottom() - up + 18.0 }
        let (p, up) = self.rising(s, 0.3, 8); if big_pill(ui, &p, &mut self.m, &s.th, Id::unique("year-play"), pos2(x, low + up), ic::PLAY, "Play my top songs", 60.0, false, s.live).0.click { self.shuffle = false; self.play_list(&songs, false); self.note(format!("Playing your top {}", count(songs.len(), "song"))) }
    }
    /// Has the graphics card paint the picture, and saves it once the pixels are back.
    pub fn develop(&mut self, p: &Painter, year: i32, o: Off) {
        let (tx, rx) = bounded(1); let [w, h] = o.size; gl::off(p, o, move |px| { let _ = tx.send(px); }); if let Some(l) = &mut self.look { l.saving = false } let dir = store::downloads();
        self.net.aside(move |_| Msg::Said((|| {
            let px = rx.recv_timeout(Duration::from_secs(20)).map_err(|_| "I couldn't draw the picture.")?; let rgb: Vec<u8> = px.chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect(); let bad = |e: String| format!("I couldn't save the picture: {e}");
            std::fs::create_dir_all(&dir).map_err(|e| bad(e.to_string()))?; image::save_buffer(dir.join(format!("My {year} in music.png")), &rgb, w, h, image::ColorType::Rgb8).map_err(|e| bad(e.to_string()))?; Ok(format!("Done! Your picture is in your {} folder. Show it off :)", dir.file_name().map_or("Downloads".into(), |f| f.to_string_lossy().into_owned())))
        })()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_shows_what_there_is() {
        let top = Top { name: "Ada".into(), plays: 3, ..Default::default() }; let mut y = Year { year: 2026, ..Default::default() }; assert_eq!(cards(&y), [Card::Hello]);
        y.plays = 3; y.songs = vec![top.clone()]; assert_eq!(cards(&y), [Card::Hello, Card::Time, Card::Songs, Card::Poster]); y.artists = vec![top.clone()]; y.albums = vec![top]; y.genres = vec![("Folk".into(), 1.0)]; assert_eq!(cards(&y).len(), 7);
    }
    #[test]
    fn every_part_has_a_song_of_its_own() {
        let song = |id: &str, by: &str, on: &str, genre: &str| Arc::new(Song { id: id.into(), title: id.into(), artist: by.into(), artist_id: by.into(), album: on.into(), album_id: on.into(), genre: genre.into(), ..Default::default() }); let top = |s: &Arc<Song>| Top { name: s.title.clone(), plays: 3, song: s.clone(), ..Default::default() };
        let v = [song("ext-1", "Ada", "A", "Folk"), song("1", "Ada", "A", "Folk"), song("2", "Ada", "A", "Folk"), song("3", "Ada", "B", "Folk"), song("4", "Bo", "C", "Jazz"), song("5", "Cy", "D", "Pop"), song("6", "Cy", "D", "Pop"), song("7", "Di", "E", "Pop")]; let mine = |s: &Song| !s.id.starts_with("ext-");
        let all = [Card::Hello, Card::Time, Card::Artist, Card::Songs, Card::Album, Card::Sound, Card::Hours, Card::Poster]; let ids = |y: &Year, c: &[Card]| accompany(y, c, mine).into_iter().map(|s| s.map_or(String::new(), |s| s.id.clone())).collect::<Vec<_>>();
        let mut y = Year { songs: v.iter().map(top).collect(), artists: vec![top(&v[0]), top(&v[4])], albums: vec![top(&v[0])], genres: vec![("pop".into(), 0.5)], ..Default::default() }; assert_eq!(ids(&y, &all), ["6", "4", "3", "1", "2", "5", "7", "1"], "the summary has none left, so the song of the year comes back"); assert_eq!(ids(&y, &all[..3]), ["2", "4", "1"]);
        y.songs.truncate(2); assert_eq!(ids(&y, &all[2..5]), ["1", "1", "1"], "too few songs to go round"); y.songs.truncate(1); y.artists.truncate(1); assert_eq!(ids(&y, &all[2..5]), ["", "", ""], "a song that has to be downloaded first isn't played along");
    }
    #[test]
    fn says_how_long_that_is() { for (s, t) in [(600.0, "less than an hour"), (3600.0, "1 hour"), (7300.0, "2 hours"), (86400.0, "1 day"), (90000.0, "1 day and 1 hour"), (752400.0, "8 days and 17 hours")] { assert_eq!(long(s), t) } assert_eq!(day(7, 4), "4 July"); }
}
