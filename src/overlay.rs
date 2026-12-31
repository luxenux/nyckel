//! Everything that floats above the pages: dock, search, menus, dialogs, toasts, and what they do.
use crate::{api::*, app::*, color::{alpha, lerp}, motion::*, store, update::{State, VERSION}, widgets::*};
use egui::*;
use std::{sync::Arc, time::{Duration, Instant}};

/// What a menu is about.
#[derive(Clone)]
pub enum Thing {
    /// `list` says which playlist the song was picked from, its place there and how long the list is.
    Song { song: Arc<Song>, list: Option<(String, usize, usize)>, queue: Option<u64> },
    Album(Arc<Album>), List(Playlist), Genre(Genre), Station(Station), Sleep,
}
#[derive(Clone, Copy, PartialEq)]
enum Act { Play, Shuffle, Next, Last, Collect, Love, Similar, Keep, Save, Album, Artist, Up, Down, Drop, Unqueue, Rename, Delete, Edit, Sleep(u64), SleepSong, Awake }
/// `back` is where keyboard focus returns when the menu closes.
pub struct Menu { pub at: Pos2, pub what: Thing, pub since: f64, back: Option<Id>, fresh: bool }

pub enum Dialog { New(Vec<String>, String), Rename(Playlist), Drop(Playlist), Pick(Vec<String>, String), Station(Station), DropStation(Station), Leave(usize), Forget, History(i32, bool), WhatsNew, Together }
pub struct Sheet { what: Dialog, pub since: f64, pub a: String, b: String, pub error: Option<String>, pub fresh: bool, scroll: Scroll, pub back: Option<Id> }

fn songs_of(a: &Api, w: &Thing) -> Result<Vec<Arc<Song>>, String> { match w { Thing::Song { song, .. } => Ok(vec![song.clone()]), Thing::Album(x) => a.album_songs(&x.id), Thing::List(l) if l.id == STARRED => a.starred(), Thing::List(l) => a.playlist_songs(&l.id), Thing::Genre(g) => a.all_genre_songs(&g.name), _ => Ok(vec![]) } }

impl App {
    // ---- dock ----------------------------------------------------------------------------------
    pub fn dock_ui(&mut self, ui: &mut Ui, st: f32) {
        let mut items = vec![(ic::MAGNIFYING_GLASS, "Search", None)]; items.extend(self.places().into_iter().map(|(g, l, p)| (g, l, Some(p)))); items.push((ic::USERS_THREE, "Listen together", None)); items.push((ic::SLIDERS_HORIZONTAL, "Settings", Some(Page::Settings))); let last = items.len() - 1; let th = self.th; let floor = self.win.bottom() - if self.song().is_some() { 122.0 } else { 20.0 }; let cell = ((floor - 54.0) / items.len() as f32).clamp(40.0, 52.0); let h = cell * items.len() as f32 + 44.0; let slide = self.m.from(Id::unique("dock"), 1.0, 0.0, FLOW) + st;
        let r = Rect::from_center_size(pos2(self.win.left() + 56.0 - slide * 120.0, self.win.center().y.min(floor - h * 0.5)), vec2(64.0, h)); if slide > 0.98 { return } let p = self.layer(ui, 1.0); mould(&p, &th, r, 32.0, 1.0, 9.0); block(ui, "dock", r); let live = !self.stage && !self.covered();
        let y = |i: usize| r.top() + 8.0 + cell * i as f32 + if i > 0 { 14.0 } else { 0.0 } + if i == last { 14.0 } else { 0.0 }; let root = self.stack.first().cloned().unwrap_or(Page::Home); let sel = items.iter().position(|x| x.2.as_ref() == Some(&root)).unwrap_or(1);
        for q in [y(1) - 7.0, y(last) - 7.0] { score(&p, &th, r.left() + 20.0..=r.right() - 20.0, q) }
        // The current page is a well that slides along the bar, stretching as it goes.
        let (a, b) = stretch(&mut self.m, Id::unique("blob"), y(sel) + cell * 0.5 - 23.0 - r.top(), y(sel) + cell * 0.5 + 23.0 - r.top()); let squash = ((b - a - 46.0) / 60.0).clamp(0.0, 1.0); mould(&p, &th, Rect::from_min_max(pos2(r.left() + 9.0 + 5.0 * squash, r.top() + a), pos2(r.right() - 9.0 - 5.0 * squash, r.top() + b)), 23.0, -1.0, 4.5);
        for (i, (g, l, to)) in items.into_iter().enumerate() { let c = pos2(r.center().x, y(i) + cell * 0.5); let id = Id::unique(("dock", l)); let h = hit(ui, id, Rect::from_center_size(c, vec2(56.0, cell)), live); if i == sel { tag_on(ui, id, Role::Button, l, true) } else { tag(ui, id, Role::Button, l) } let o = self.m.flag(id, h.over || h.focus, SNAP); let q = self.m.flag(id.with("d"), h.down, SNAP); let on = self.m.flag(id.with("s"), i == sel || i == last - 1 && self.with.on(), SNAP); let size = 22.0 * (1.0 + 0.10 * o - 0.12 * q);
            if on > 0.5 { icon_fill(&p, c, g, size, th.mark) } else { icon(&p, c, g, size, lerp(th.text2, th.text, o)) } if h.focus { ring(&p, &th, Rect::from_center_size(c, Vec2::splat(44.0)), 22.0) }
            if o > 0.02 && st < 0.1 { let t = layout(&p, l, 14.0, 540.0, th.text, 200.0, 1); let b = Rect::from_min_size(pos2(r.right() + 8.0 + 8.0 * o, c.y - 18.0), vec2(t.size().x + 32.0, 36.0)); let mut q = p.clone(); q.multiply_opacity(o.min(1.0)); sheet(&q, &th, b, 18.0, 7.0); q.galley(b.center() - t.size() * 0.5, t, th.text); }
            if h.click { match to { None if i > 0 => self.open_together(), None => self.open_search(), Some(p) => self.root(p) } } }
    }

    pub fn shade(&self, ui: &Ui, a: f32) { ui.painter().with_clip_rect(self.win).rect_filled(self.win, 0.0, alpha(self.th.shade, mix(0.46, 0.58, self.th.dark) * a)); }

    // ---- menus ---------------------------------------------------------------------------------
    pub fn open_menu(&mut self, at: Pos2, what: Thing) { let back = self.ctx.memory(|m| m.focused()); self.menu = Some(Menu { at, what, since: self.now, back, fresh: true }) }
    fn rows(&self, w: &Thing) -> Vec<(&'static str, &'static str, Act)> {
        let mut v = vec![]; let love = |on: bool| (ic::HEART, if on { "Remove from favourites" } else { "Add to favourites" }, Act::Love); let line = [(ic::ARROW_BEND_DOWN_RIGHT, "Play next", Act::Next), (ic::QUEUE, "Add to queue", Act::Last), (ic::MUSIC_NOTES_PLUS, "Add to playlist", Act::Collect)]; let play = [(ic::PLAY, "Play", Act::Play), (ic::SHUFFLE, "Shuffle", Act::Shuffle)];
        match w {
            Thing::Song { song, list, queue } => {
                if !song.live.is_empty() { if queue.is_some() { v.push((ic::MINUS_CIRCLE, "Remove from queue", Act::Unqueue)) } return v }
                v.extend(line); v.push(love(self.starred(song))); v.push((ic::INFINITY, "Play similar songs", Act::Similar)); if self.outside(song) { v.push((ic::CLOUD_ARROW_DOWN, "Download to Library", Act::Keep)) } v.push((ic::DOWNLOAD_SIMPLE, "Save to this computer", Act::Save));
                if !song.album_id.is_empty() && self.page() != Page::Album(song.album_id.clone()) { v.push((ic::VINYL_RECORD, "Go to album", Act::Album)) } if !song.artist_id.is_empty() { v.push((ic::MICROPHONE_STAGE, "Go to artist", Act::Artist)) }
                if let Some((_, i, n)) = list { if *i > 0 { v.push((ic::ARROW_UP, "Move up", Act::Up)) } if i + 1 < *n { v.push((ic::ARROW_DOWN, "Move down", Act::Down)) } v.push((ic::MINUS_CIRCLE, "Remove from this playlist", Act::Drop)) } if queue.is_some() { v.push((ic::MINUS_CIRCLE, "Remove from queue", Act::Unqueue)) }
            }
            Thing::Album(a) => { v.extend(play); v.extend(line); v.push(love(self.loved(&a.id, a.starred))); if self.lib.tracks.get(&Page::Album(a.id.clone())).map_or(outside(&a.id), |v| v.iter().any(|s| self.outside(s))) { v.push((ic::CLOUD_ARROW_DOWN, "Download to Library", Act::Keep)) } v.push((ic::DOWNLOAD_SIMPLE, "Save to this computer", Act::Save)); if !a.artist_id.is_empty() { v.push((ic::MICROPHONE_STAGE, "Go to artist", Act::Artist)) } }
            Thing::List(l) => { v.extend(play); v.extend(&line[..2]); if l.id != STARRED && !l.locked { v.push((ic::PENCIL_SIMPLE, "Rename", Act::Rename)); v.push((ic::TRASH, "Delete", Act::Delete)) } }
            Thing::Genre(_) => { v.extend(play); v.extend(line) }
            Thing::Station(_) => v.extend([(ic::PLAY, "Play", Act::Play), (ic::PENCIL_SIMPLE, "Edit", Act::Edit), (ic::TRASH, "Delete", Act::Delete)]),
            Thing::Sleep => { v.extend([(ic::TIMER, "15 minutes", Act::Sleep(15)), (ic::TIMER, "30 minutes", Act::Sleep(30)), (ic::TIMER, "45 minutes", Act::Sleep(45)), (ic::TIMER, "1 hour", Act::Sleep(60)), (ic::MUSIC_NOTE, "When this song ends", Act::SleepSong)]); if self.sleep.is_some() { v.push((ic::X, "Turn off the timer", Act::Awake)) } }
        } v
    }
    pub fn menu_ui(&mut self, ui: &mut Ui) {
        let Some(m) = &mut self.menu else { return }; let fresh = std::mem::take(&mut m.fresh); let (what, since, at, back) = (m.what.clone(), m.since, m.at, m.back); let rows = self.rows(&what); if rows.is_empty() { self.menu = None; return } let th = self.th; let rated = match &what { Thing::Song { song, .. } if !self.jellyfin() && song.live.is_empty() => Some((song.id.clone(), song.rating)), Thing::Album(a) if !self.jellyfin() => Some((a.id.clone(), a.rating)), _ => None };
        let e = if self.m.reduce { 1.0 } else { ease_out((self.now - since) as f32 / 0.26) }; if e < 1.0 { self.m.moving = true } let top = if rated.is_some() { 52.0 } else { 0.0 }; let size = vec2(262.0, top + rows.len() as f32 * 40.0 + 16.0); let o = pos2(at.x.min(self.win.right() - size.x - 16.0).max(16.0), at.y.min(self.win.bottom() - size.y - 16.0).max(16.0)); let r = Rect::from_min_size(o, vec2(size.x, size.y * mix(0.55, 1.0, e)));
        let out = block(ui, "menu-bg", self.win) || ui.input(|i| i.pointer.secondary_pressed() && self.now - since > 0.1); let p = self.layer(ui, e); sheet(&p, &th, r, 24.0, 14.0); block(ui, "menu", r); let cp = p.with_clip_rect(r); let mut act = None;
        if let Some((id, was)) = rated { let now = self.rating(&id, was); if let Some(n) = stars(ui, &cp, &mut self.m, &th, Id::unique("menu-stars"), o + vec2(28.0, 33.0), 22.0, now, true) { self.rate(&id, n) } score(&cp, &th, r.left() + 18.0..=r.right() - 18.0, o.y + top + 3.0) }
        for (i, (g, l, a)) in rows.iter().enumerate() { let b = Rect::from_min_size(o + vec2(8.0, 8.0 + top + i as f32 * 40.0), vec2(size.x - 16.0, 40.0)); let id = Id::unique(("menu", i)); let h = hit(ui, id, b, true); tag(ui, id, Role::MenuItem, l); if i == 0 && fresh && back.is_some() { ui.memory_mut(|m| m.request_focus(id)) } let f = self.m.flag(id, h.over || h.focus, SNAP); mould(&cp, &th, b.shrink2(vec2(1.0, 2.0)), 16.0, -f, 3.5); icon(&cp, b.left_center() + vec2(22.0, 0.0), g, 18.0, lerp(th.text2, th.text, f)); text(&cp, b.left_center() + vec2(44.0, 0.0), Align2::LEFT_CENTER, l, 14.5, 480.0, th.text); if h.focus { ring(&cp, &th, b.shrink(6.0), 12.0) } if h.click { act = Some(*a) } }
        if act.is_some() || out { self.close_menu(); } if let Some(a) = act { self.act(what, a) }
    }
    /// Closes the menu and gives the keyboard back to whatever opened it.
    pub fn close_menu(&mut self) -> bool { let Some(m) = self.menu.take() else { return false }; if let Some(id) = m.back { self.ctx.memory_mut(|x| x.request_focus(id)) } true }
    fn act(&mut self, w: Thing, a: Act) {
        match a {
            Act::Play | Act::Shuffle => { let mix = a == Act::Shuffle; if let Thing::Station(s) = &w { self.tune_to(s) } else if let Some(p) = match &w { Thing::Album(x) => Some(Page::Album(x.id.clone())), Thing::List(l) => Some(Page::List(l.id.clone())), Thing::Genre(g) => Some(Page::Genre(g.name.clone())), _ => None } { self.play_page(p, mix) } }
            Act::Next | Act::Last => { let next = a == Act::Next; if let Thing::Song { song, .. } = &w { self.enqueue_all(std::slice::from_ref(song), next) } else { self.net.go(move |a| Msg::Line(songs_of(a, &w), next)) } }
            Act::Collect => match &w { Thing::Song { song, .. } => self.pick_list(vec![song.id.clone()], song.title.clone()), _ => { let name = match &w { Thing::Album(x) => x.name.clone(), Thing::Genre(g) => g.name.clone(), _ => String::new() }; self.net.go(move |a| Msg::Pick(songs_of(a, &w), name)) } },
            Act::Love => match &w { Thing::Song { song, .. } => self.star(song), Thing::Album(x) => self.love(What::Album, &x.id, x.starred), _ => {} },
            Act::Similar => if let Thing::Song { song, .. } = w { self.note("Looking for songs that go with it"); self.net.go(move |a| Msg::Mix(a.similar(&song).and_then(|mut v| { v.retain(|x| x.id != song.id); if v.is_empty() { return Err("I couldn't find anything like it. It's one of a kind :)".into()) } v.insert(0, song); Ok(v) }))) },
            Act::Keep => match &w { Thing::Song { song, .. } => self.keep(std::slice::from_ref(song), &song.title), Thing::Album(x) => { let name = x.name.clone(); self.net.go(move |a| Msg::Keep(songs_of(a, &w), name)) } _ => {} },
            Act::Save => { let name = match &w { Thing::Song { song, .. } => song.title.clone(), Thing::Album(x) => x.name.clone(), _ => String::new() }; self.note(format!("Saving {name} for you")); let dir = store::downloads(); self.net.aside(move |a| Msg::Said(songs_of(a, &w).and_then(|v| { for s in &v { a.download(s, &dir)?; } Ok(format!("Done! {name} is in your {} folder", dir.file_name().map_or("Downloads".into(), |f| f.to_string_lossy().into_owned()))) }))) }
            Act::Album => if let Thing::Song { song, .. } = w { self.search.open = false; self.go(Page::Album(song.album_id.clone()), None) }, Act::Artist => { let id = match &w { Thing::Song { song, .. } => &song.artist_id, Thing::Album(x) => &x.artist_id, _ => return }; self.search.open = false; self.go(Page::Artist(id.clone()), None) }
            Act::Up | Act::Down => if let Thing::Song { list: Some((l, i, _)), .. } = &w { self.shift(l, *i, if a == Act::Up { i - 1 } else { i + 1 }) },
            Act::Drop => if let Thing::Song { song, list: Some((l, i, _)), .. } = w { if let Some(t) = self.lib.tracks.get_mut(&Page::List(l.clone())) && t.get(i).is_some_and(|s| s.entry == song.entry) { Arc::make_mut(t).remove(i); self.net.edit(move |a| Msg::Changed(l.clone(), false, a.drop_from_playlist(&l, i, &song), format!("Took out {}", song.title))) } },
            Act::Unqueue => if let Thing::Song { queue: Some(u), .. } = w { self.unqueue(u) },
            Act::Rename => if let Thing::List(l) = w { let n = l.name.clone(); self.open_sheet(Dialog::Rename(l), n, String::new()) },
            Act::Edit => if let Thing::Station(s) = w { let (n, u) = (s.name.clone(), s.url.clone()); self.open_sheet(Dialog::Station(s), n, u) },
            Act::Delete => match w { Thing::List(l) => self.open_sheet(Dialog::Drop(l), String::new(), String::new()), Thing::Station(s) => self.open_sheet(Dialog::DropStation(s), String::new(), String::new()), _ => {} },
            Act::Sleep(m) => { self.sleep = Some(Sleep::At(Instant::now() + Duration::from_secs(m * 60))); self.note(if m == 60 { "One more hour, then I'll let you sleep".into() } else { format!("{m} more minutes, then I'll let you sleep") }) } Act::SleepSong => { self.sleep = Some(Sleep::Song); self.nexted = None; self.note("One last song, then I'll let you sleep") } Act::Awake => { self.sleep = None; self.nexted = None; self.tune(); self.note("Timer off. Let's stay up a little longer") }
        }
    }
    /// Moves a song within a playlist, on screen at once and then on the server.
    pub fn shift(&mut self, list: &str, from: usize, to: usize) { let Some(t) = self.lib.tracks.get_mut(&Page::List(list.into())) else { return }; if from >= t.len() || to >= t.len() || from == to { return } let v = Arc::make_mut(t); let s = v.remove(from); v.insert(to, s); self.send_order(list, to) }
    pub fn send_order(&mut self, list: &str, to: usize) { let Some(after) = self.lib.tracks.get(&Page::List(list.into())).cloned() else { return }; let id = list.to_owned(); self.net.edit(move |a| { let r = a.move_in_playlist(&id, &after, to); Msg::Changed(id, false, r, String::new()) }) }
    pub fn unqueue(&mut self, uid: u64) { if let Some(i) = self.queue.iter().position(|q| q.uid == uid).filter(|i| *i != self.qi) { self.queue.remove(i); if i < self.qi { self.qi -= 1 } self.nexted = None } }
    pub fn tune_to(&mut self, s: &Station) { let song = s.song(); if self.song().is_some_and(|x| x.id == song.id) { self.toggle() } else { self.shuffle = false; self.play_all(&[song], 0, false) } }
    /// Offers the current queue as a new playlist.
    pub fn save_queue(&mut self) { let ids: Vec<String> = self.queue.iter().filter(|q| q.song.live.is_empty()).map(|q| q.song.id.clone()).collect(); if ids.is_empty() { return self.note("There's nothing to save yet") } self.open_sheet(Dialog::New(ids, "the queue".into()), String::new(), String::new()) }
    pub fn pick_list(&mut self, ids: Vec<String>, what: String) { if ids.is_empty() { return self.note("There's nothing to add here yet") } self.open_sheet(Dialog::Pick(ids, what), String::new(), String::new()) }

    // ---- dialogs -------------------------------------------------------------------------------
    pub fn open_sheet(&mut self, what: Dialog, a: String, b: String) { let back = self.ctx.memory(|m| m.focused()); self.sheet = Some(Sheet { what, since: self.now, a, b, error: None, fresh: true, scroll: Scroll::default(), back }) }
    pub fn close_sheet(&mut self) -> bool { let Some(s) = self.sheet.take() else { return false }; if let Some(id) = s.back { self.ctx.memory_mut(|x| x.request_focus(id)) } true }
    pub fn sheet_ui(&mut self, ui: &mut Ui) {
        let Some(mut s) = self.sheet.take() else { return }; if matches!(s.what, Dialog::Together) { return self.together_ui(ui, s) } let th = self.th; let e = if self.m.reduce { 1.0 } else { ease_out((self.now - s.since) as f32 / 0.30) }; if e < 1.0 { self.m.moving = true } self.shade(ui, e); let live = self.menu.is_none(); let away = block(ui, "sheet-bg", self.win); let p = self.layer(ui, e);
        let whats_new = matches!(s.what, Dialog::WhatsNew);
        let w = if whats_new { 620.0_f32.min(self.win.width() - 48.0).max(240.0) } else { 500.0 };
        let (title, note, main) = match &s.what {
            Dialog::New(ids, what) if ids.is_empty() || what.is_empty() => ("New playlist".to_owned(), String::new(), "Create"), Dialog::New(ids, what) => ("New playlist".into(), format!("Starts with {} from {what}.", count(ids.len(), "song")), "Create"),
            Dialog::Rename(_) => ("Rename playlist".into(), String::new(), "Rename"), Dialog::Drop(l) => (format!("Delete {}?", l.name), "It will be gone from your server for good. The songs in it stay, don't worry.".into(), "Delete"), Dialog::Pick(ids, what) => ("Add to playlist".into(), if ids.len() == 1 { what.clone() } else { format!("{} from {what}", count(ids.len(), "song")) }, ""),
            Dialog::Station(x) => (if x.id.is_empty() { "Add a station" } else { "Edit station" }.into(), String::new(), "Save"), Dialog::DropStation(x) => (format!("Delete {}?", x.name), "It will be gone from your server. You can add it again any time.".into(), "Delete"),
            Dialog::Leave(i) => { let x = self.cfg.servers.get(*i); (format!("Sign out of {}?", x.map_or("this server", |x| x.host())), "I'll forget the account and the listening notes on this computer. Your music and playlists stay safe on the server.".into(), "Sign out") }
            Dialog::Forget => ("Delete your listening notes?".into(), "I can't bring them back afterwards. Your server keeps its own play counts.".into(), "Delete"),
            Dialog::History(_, here) => ("Use my full history".into(), if *here { "Navidrome shows every play only after a full sign-in. I use your password for that once and don't keep it." } else { "It isn't at the address I use. If another program sits in between, type Navidrome's own address. I use your password once and don't keep it." }.into(), "Read it"),
            Dialog::WhatsNew => (format!("What's new in Nyckel {VERSION}"), String::new(), "Learn more"), Dialog::Together => return,
        };
        let fields: Vec<(&str, &str)> = match &s.what { Dialog::New(..) | Dialog::Rename(_) => vec![("Name", "")], Dialog::Station(_) => vec![("Name", ""), ("Stream address", "https://")], Dialog::History(..) => vec![("Navidrome's address", "music.example.com"), ("Password", "")], _ => vec![] }; let secret = matches!(s.what, Dialog::History(..)); let picks: Vec<Playlist> = if let Dialog::Pick(..) = &s.what { self.lib.playlists.iter().filter(|l| !l.locked).cloned().collect() } else { vec![] }; let pick = matches!(s.what, Dialog::Pick(..));
        let notes: Vec<_> = if whats_new {
            crate::update::release_changes().map(|line| {
                let bullet = line.strip_prefix("- ");
                let label = layout(&p, bullet.unwrap_or(line), 16.0, 460.0, th.text, w - 104.0, usize::MAX);
                (bullet.is_some(), label)
            }).collect()
        } else { Vec::new() };
        let notes_gap = 10.0;
        let notes_h = notes.iter().map(|(_, label)| label.size().y + notes_gap).sum::<f32>().min(self.win.height() * 0.55);
        let tg = layout(&p, &title, 30.0, 840.0, th.text, w - 64.0, 2); let ng = layout(&p, &note, 15.5, 430.0, th.text2, w - 64.0, 4); let nh = if note.is_empty() { 0.0 } else { ng.size().y + 10.0 }; let rh = 56.0; let lh = if pick { ((picks.len() + 1) as f32 * rh).min(self.win.height() * 0.46) + 12.0 } else { 0.0 }; let err = if s.error.is_some() { 34.0 } else { 0.0 };
        let h = 28.0 + tg.size().y + nh + fields.len() as f32 * 98.0 + err + lh + 28.0 + 48.0 + 26.0 + notes_h + if whats_new { 16.0 } else { 0.0 };
        let h = self.m.from(Id::unique("sheet-h").with(s.since.to_bits()), h, h, FLOW); let r = Rect::from_center_size(self.win.center() + vec2(0.0, (1.0 - e) * 22.0), vec2(w, h)); sheet(&p, &th, r, 34.0, 26.0); block(ui, "sheet", r); let x = r.left() + 32.0; let mut y = r.top() + 28.0; let tr = Rect::from_min_size(pos2(x, y), tg.size()); p.galley(tr.min, tg.clone(), th.text); say(ui, Id::unique("sheet-title"), tr, Role::Heading, &title); y += tg.size().y; if nh > 0.0 { let nr = Rect::from_min_size(pos2(x, y + 8.0), ng.size()); p.galley(nr.min, ng, th.text2); if fields.is_empty() && !pick { announce(ui, Id::unique("sheet-note"), nr, &format!("{title} {note}"), true) } else { say(ui, Id::unique("sheet-note"), nr, Role::Label, &note) } y += nh }
        if whats_new {
            let bounds = Rect::from_min_size(pos2(x, y + 16.0), vec2(w - 64.0, notes_h));
            let mut content = ui.new_child(UiBuilder::new().id_salt(("whats-new-notes", s.since.to_bits())).max_rect(bounds));
            content.set_clip_rect(bounds.intersect(ui.clip_rect()));
            content.set_opacity(e);
            content.spacing_mut().item_spacing.y = notes_gap;
            ScrollArea::vertical().max_height(notes_h).auto_shrink([false, false]).show(&mut content, |ui| {
                for (bullet, label) in notes {
                    if bullet {
                        ui.horizontal_top(|ui| {
                            ui.label(RichText::new("•").size(16.0).color(th.mark));
                            ui.label(label);
                        });
                    } else {
                        ui.label(label);
                    }
                }
            });
        }
        let mut go = false; let mut done = away && live; let one = fields.len() == 1; let mut next = false;
        for (i, (label, hint)) in fields.iter().enumerate() {
            text(&p, pos2(x + 4.0, y + 32.0), Align2::LEFT_BOTTOM, label, 14.0, 600.0, th.text2); let b = Rect::from_min_size(pos2(x, y + 38.0), vec2(w - 64.0, 52.0)); let id = Id::unique(("field", i)); let on = ui.memory(|m| m.has_focus(id)); mould(&p, &th, b, 20.0, -1.0, 4.5); let f = self.m.flag(id.with("f"), on, SNAP); if f > 0.01 { p.rect_stroke(b, round(20.0), Stroke::new(2.0 * f, th.mark), StrokeKind::Inside); }
            let ir = b.shrink2(vec2(20.0, 0.0)); let buf = if i == 0 { &mut s.a } else { &mut s.b }; if buf.is_empty() { text(&p, ir.left_center(), Align2::LEFT_CENTER, hint, 18.0, 430.0, th.text3); } let f = input(ui, id, label, ir, buf, 18.0, 540.0, &th, secret && i == 1); if i == (secret && !s.a.is_empty()) as usize && s.fresh { f.request_focus() } if f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) { if one || i == 1 { go = true } else { next = true } } if f.changed() { s.error = None } y += 98.0;
        }
        if let Some(m) = &s.error { icon_fill(&p, pos2(x + 12.0, y + 18.0), ic::WARNING_CIRCLE, 18.0, th.mark); let r = text(&p, pos2(x + 28.0, y + 18.0), Align2::LEFT_CENTER, m, 14.5, 540.0, th.text); announce(ui, Id::unique("sheet-error"), r, m, true); y += 34.0 }
        // Only now, or the second field would take the same press of Enter and let go again.
        if next { ui.memory_mut(|m| m.request_focus(Id::unique(("field", 1usize)))) }
        let mut chosen = None;
        if pick {
            let list = Rect::from_min_size(pos2(x - 12.0, y + 12.0), vec2(w - 40.0, lh - 12.0)); s.scroll.max = ((picks.len() + 1) as f32 * rh - list.height()).max(0.0); if live { wheel(ui, list, &mut s.scroll, self.now) } s.scroll.to = s.scroll.to.clamp(0.0, s.scroll.max); if s.scroll.y.step(s.scroll.to, Spec { k: 260.0, c: 32.0 }, self.dt) { self.m.moving = true } let sy = s.scroll.y.x; let cp = p.with_clip_rect(list);
            for i in 0..=picks.len() { let b = Rect::from_min_size(pos2(list.left(), list.top() + i as f32 * rh - sy), vec2(list.width(), rh)); if b.bottom() < list.top() || b.top() > list.bottom() { continue } let id = Id::unique(("pick", i)); let h = hit(ui, id, b.intersect(list), live); let (g, name, sub) = if i == 0 { (ic::PLUS, "New playlist".to_owned(), String::new()) } else { let l = &picks[i - 1]; (ic::PLAYLIST, l.name.clone(), count(l.songs as usize, "song")) }; tag(ui, id, Role::Button, &name); if h.gained && !h.over { let by = if b.top() < list.top() { b.top() - list.top() } else { (b.bottom() - list.bottom()).max(0.0) }; s.scroll.to = (s.scroll.to + by).clamp(0.0, s.scroll.max) } if i == 0 && s.fresh && s.back.is_some() { ui.memory_mut(|m| m.request_focus(id)) }
                let lv = level(&mut self.m, id, &h, 0.0, false); let k = b.shrink2(vec2(6.0, 3.0)); mould(&cp, &th, k, 18.0, lv, 4.5); if h.focus { ring(&cp, &th, k.shrink(3.0), 15.0) } icon(&cp, k.left_center() + vec2(26.0, 0.0), g, 20.0, if i == 0 { th.mark } else { th.text2 }); text_in(&cp, k.left_center() + vec2(52.0, 0.0), Align2::LEFT_CENTER, &name, 16.0, 560.0, th.text, k.width() - 150.0); text(&cp, k.right_center() - vec2(16.0, 0.0), Align2::RIGHT_CENTER, &sub, 13.5, 430.0, th.text2); if h.click { chosen = Some(i) } }
        }
        let by = r.bottom() - 26.0 - 48.0; let mut rx = r.right() - 28.0; if !main.is_empty() { let bw = pill_w(&p, "", main, 48.0); if pill_btn(ui, &p, &mut self.m, &th, Id::unique("sheet-go"), pos2(rx - bw, by), "", main, true, live).0.click { go = true } rx -= bw + 12.0 }
        let close = if whats_new { "Close" } else { "Cancel" };
        let bw = pill_w(&p, "", close, 48.0); let cid = Id::unique("sheet-no"); if fields.is_empty() && !pick && s.fresh { ui.memory_mut(|m| m.request_focus(cid)) } if pill_btn(ui, &p, &mut self.m, &th, cid, pos2(rx - bw, by), "", close, false, live).0.click { done = true }
        s.fresh = false; if let Some(i) = chosen { let Dialog::Pick(ids, what) = &s.what else { return }; if i == 0 { let d = Dialog::New(ids.clone(), what.clone()); self.sheet = Some(Sheet { what: d, since: self.now, a: String::new(), b: String::new(), error: None, fresh: true, scroll: Scroll::default(), back: s.back }); return } let (l, ids) = (picks[i - 1].clone(), ids.clone()); let said = format!("Done! {} added to {}", count(ids.len(), "song"), l.name); self.net.edit(move |a| { let r = a.add_to_playlist(&l.id, &ids); Msg::Changed(l.id, true, r, said) }); done = true }
        if go { match self.submit(&s) { Ok(()) => done |= !whats_new, Err(e) => { s.error = Some(e); if !fields.is_empty() { let i = (secret && !s.a.trim().is_empty()) as usize; ui.memory_mut(|m| m.request_focus(Id::unique(("field", i)))) } } } }
        // Signing out or deleting may have replaced this dialog's surroundings, so only put it back if it is still wanted.
        let back = s.back; if !done { self.sheet = Some(s) } else if let Some(id) = back { ui.memory_mut(|m| m.request_focus(id)) }
    }
    fn submit(&mut self, s: &Sheet) -> Result<(), String> {
        let (a, b) = (s.a.trim().to_owned(), s.b.trim().to_owned());
        match &s.what {
            Dialog::New(..) | Dialog::Rename(_) if a.is_empty() => return Err("What should it be called?".into()),
            Dialog::New(ids, _) => { let ids = ids.clone(); self.net.edit(move |x| { let r = x.new_playlist(&a, &ids); Msg::Changed(String::new(), false, r, format!("{a} is ready. Have fun with it :)")) }) }
            Dialog::Rename(l) => { let id = l.id.clone(); if let Some(x) = self.lib.playlists.iter_mut().find(|x| x.id == id) { x.name = a.clone() } self.net.edit(move |x| { let r = x.rename_playlist(&id, &a); Msg::Changed(id, false, r, String::new()) }) }
            Dialog::Drop(l) => { let (id, name) = (l.id.clone(), l.name.clone()); self.lib.playlists.retain(|x| x.id != id); if self.page() == Page::List(id.clone()) { if self.stack.len() > 1 { self.back() } else { self.root(Page::Playlists) } } self.net.edit(move |x| { let r = x.delete_playlist(&id); Msg::Changed(String::new(), false, r, format!("{name} is gone")) }) }
            Dialog::Station(x) => { if a.is_empty() { return Err("What should it be called?".into()) } if !(b.starts_with("http://") || b.starts_with("https://")) || b.len() < 11 { return Err("The address should start with http:// or https://".into()) } let x = Station { id: x.id.clone(), name: a, url: b }; self.net.edit(move |n| Msg::Stations(n.save_station(&x).and_then(|_| n.stations()))) }
            Dialog::DropStation(x) => { let id = x.id.clone(); self.lib.stations.retain(|s| s.id != id); self.net.edit(move |n| Msg::Stations(n.delete_station(&id).and_then(|_| n.stations()))) }
            Dialog::History(..) if a.is_empty() => return Err("I need the address first.".into()), Dialog::History(..) if s.b.is_empty() => return Err("I need your password first.".into()),
            Dialog::History(year, _) => self.read_history(*year, a, s.b.clone()),
            Dialog::Forget => { crate::diary::erase(None); self.date(); self.note("All gone. A clean slate") }
            Dialog::Leave(i) => self.sign_out(*i), Dialog::Pick(..) | Dialog::Together => {}
            Dialog::WhatsNew => crate::update::browse(&crate::update::page(Some(VERSION))),
        } Ok(())
    }

    /// The card in the corner that says there is a new version, and offers the next step.
    pub fn notice_ui(&mut self, ui: &mut Ui) {
        let Some((s, at, till)) = self.notice.clone() else { return }; let left = (till - self.now) as f32; if left < -0.3 { self.notice = None; return } let a = if self.m.reduce { 1.0 } else { ease_out(((self.now - at) as f32 / 0.5).min(1.0)) } * (1.0 + left.min(0.0) / 0.3); if a < 1.0 { self.m.moving = true } else if left.is_finite() { self.ctx.request_repaint_after_secs(left + 0.01) }
        let by_hand = self.up.as_ref().is_some_and(|u| u.by_hand()); let asks = if cfg!(windows) { "Windows will ask for permission." } else { "Your system will ask for your password." }; let (title, more, go) = match &s {
            State::Ready(v) => (format!("Something new is ready :)"), format!("Nyckel {v} opens when you restart, or the next time you start."), "Restart"), State::Updated => (format!("Hi! I'm {VERSION} now :)"), "Want to hear what's new?".into(), "What's new"),
            State::Offer(v) if by_hand => (format!("Nyckel {v} is out"), "I can't swap this copy myself, so please get the new one.".into(), "Get it"), State::Offer(v) => (format!("Nyckel {v} is out"), asks.into(), "Update"),
            State::Fetching(v) => (format!("Getting Nyckel {v} for you"), "The music keeps playing, don't mind me.".into(), ""), State::Failed(Some(v), e) => (format!("Nyckel {v} didn't install"), e.clone(), "Get it"), _ => { self.notice = None; return }
        };
        let p = self.layer(ui, a); let th = self.th; let live = !self.covered() && left > 0.0; let most = 290.0; let tg = layout(&p, &title, 17.0, 760.0, th.text, most, 1); let mg = layout(&p, &more, 14.0, 430.0, th.text2, most, 3); let tw = tg.size().x.max(mg.size().x); let bw = if go.is_empty() { 0.0 } else { pill_w(&p, "", go, 42.0) + 14.0 }; let h = tg.size().y + mg.size().y + 5.0 + 34.0;
        let r = Rect::from_min_size(pos2(self.win.right() - 26.0 - (26.0 + tw + 22.0 + bw + 32.0 + 16.0), 24.0 - 34.0 * (1.0 - a)), vec2(26.0 + tw + 22.0 + bw + 32.0 + 16.0, h.max(74.0))); sheet(&p, &th, r, 28.0, 16.0); block(ui, "notice", r); announce(ui, Id::unique("notice"), Rect::from_min_size(r.min, vec2(tw + 26.0, r.height())), &format!("{title}. {more}"), false);
        let y = r.center().y - (tg.size().y + mg.size().y + 5.0) * 0.5; let x = r.left() + 26.0; let th_y = tg.size().y; p.galley(pos2(x, y), tg, th.text); p.galley(pos2(x, y + th_y + 5.0), mg, th.text2); let id = Id::unique("notice-go"); let c = pos2(r.right() - 16.0 - 16.0, r.center().y);
        let done = !go.is_empty() && big_pill(ui, &p, &mut self.m, &th, id, pos2(c.x - 16.0 - bw, r.center().y - 21.0), "", go, 42.0, true, live).0.click; let shut = round_btn(ui, &p, &mut self.m, &th, id.with("x"), "Close", c, 32.0, ic::X, 15.0, th.text2, 0.0, None, live).click;
        if done {
            match (&s, &self.up) {
                (State::Updated, _) => self.open_sheet(Dialog::WhatsNew, String::new(), String::new()),
                (State::Ready(_), _) => self.restart(),
                (State::Offer(v), Some(u)) if !by_hand => u.install(v.clone()),
                (State::Offer(v) | State::Failed(Some(v), _), _) => crate::update::browse(&crate::update::page(Some(v))),
                _ => {}
            }
        }
        if (done || shut) && let Some(n) = &mut self.notice && n.0 == s { n.2 = self.now }
    }

    pub fn toast_ui(&mut self, ui: &mut Ui) {
        let Some((s, at)) = self.toast.clone() else { return }; let age = (self.now - at) as f32; let hold = 2.2 + s.len() as f32 * 0.03; if age > hold + 0.4 { self.toast = None; return } let a = if age < hold { ease_out(age / 0.4) } else { 1.0 - ((age - hold) / 0.4).min(1.0) }; if age < 0.5 || age > hold { self.m.moving = true } else { self.ctx.request_repaint_after_secs(hold - age + 0.01) }
        let p = self.layer(ui, a); let th = self.th; let g = layout(&p, &s, 15.0, 500.0, th.text, 560.0, 2); let c = pos2(self.win.center().x, 50.0 - 26.0 * (1.0 - a)); let r = Rect::from_center_size(c, g.size() + vec2(44.0, 24.0)); sheet(&p, &th, r, 24.0, 12.0); p.galley(r.center() - g.size() * 0.5, g, th.text); announce(ui, Id::unique("toast"), r, &s, false);
    }
}
