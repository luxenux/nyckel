//! Listening together. Whoever opens a room is followed by the others: they hear the same song at the same moment, each
//! from a server of their own or from one they share.
//!
//! On a shared Navidrome the server itself passes on what plays. Players may tell it where a song is, to the thousandth
//! of a second, and it tells everyone who asks where that song is by now. A room is a mark on such a report, too small
//! to change its meaning. The song that comes next is reported as well, so nobody has to wait for it.
//! Without a server in common the two copies of Nyckel talk to each other, which is in `direct`.
use crate::{api::{Api, Entry, Song, random_hex}, app::{App, Msg, QItem, Repeat}, audio::{Aim, Cmd, Shared}, bend::since, color::alpha, direct, motion::*, overlay::{Dialog, Sheet}, store::Server, widgets::*};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TryRecvError, bounded, unbounded};
use egui::*;
use std::{collections::VecDeque, sync::{Arc, atomic::Ordering::Relaxed}, thread, time::{Duration, Instant}};

// ---- rooms -------------------------------------------------------------------------------------------------

/// How far from the usual speed the smallest mark is. All of them together stay under a millionth.
const TICK: f64 = 1.0 / (1u64 << 44) as f64;
const HOST: u32 = 0;
const NEXT: u32 = 1;
const GUEST: u32 = 2;
/// The speed that says which room a report belongs to and what it is there.
fn mark(room: u32, kind: u32) -> f64 { 1.0 + (room << 2 | kind) as f64 * TICK }
/// The room and the kind of a report. Everyone else plays at a speed of exactly 1, or one that is far from it.
fn marked(rate: f64) -> Option<(u32, u32)> { let m = (rate - 1.0) / TICK; if !(4.0..(1u32 << 22) as f64).contains(&m) || (m - m.round()).abs() > 0.01 { return None } let m = m.round() as u32; Some((m >> 2, m & 3)).filter(|r| r.1 <= GUEST) }

/// An invitation: the room, and how to reach whoever opened it directly if that is possible.
#[derive(Clone, PartialEq, Debug)]
pub struct Code { pub room: u32, pub peer: String }
impl Code {
    pub fn new() -> Code { Code { room: u32::from_str_radix(&random_hex(3), 16).unwrap_or(1) % ((1 << 20) - 1) + 1, peer: String::new() } }
    /// Reads one that was pasted, with whatever came along.
    pub fn read(s: &str) -> Option<Code> {
        s.split(|c: char| !c.is_ascii_alphanumeric() && c != '-').find_map(|w| { let (room, peer) = w.strip_prefix("nyckel-")?.split_once('-').unwrap_or((w.strip_prefix("nyckel-")?, "")); let room = (room.len() == 5).then(|| u32::from_str_radix(room, 16).ok())??; (room > 0 && (peer.is_empty() || direct::is_peer(peer))).then(|| Code { room, peer: peer.to_ascii_lowercase() }) })
    }
}
impl std::fmt::Display for Code { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "nyckel-{:05x}", self.room)?; if self.peer.is_empty() { Ok(()) } else { write!(f, "-{}", self.peer) } } }

/// What whoever opened the room plays. `at` counts while it is paused, `lead` is how long songs overlap.
#[derive(Clone, Default, PartialEq)]
pub struct Stand { pub now: Option<Arc<Song>>, pub next: Option<Arc<Song>>, pub playing: bool, pub at: f32, pub lead: f32 }
/// A song in the room, and the same one here if there is one.
#[derive(Clone, Debug, PartialEq)]
pub struct Tune { pub song: Arc<Song>, pub mine: Option<Arc<Song>> }
/// What a guest knows about the room. The song was `pos` seconds in at `at`.
#[derive(Clone, Debug)]
pub struct Told { pub host: String, pub now: Option<Tune>, pub next: Option<Tune>, pub playing: bool, pub at: Instant, pub pos: f64, pub lead: f32, pub guests: Vec<String> }
impl Told { pub fn by(&self, t: Instant) -> f64 { self.pos + if self.playing { since(t, self.at) } else { 0.0 } } }
/// What the threads have to say. `Way` is whether guests can come through the server, `Peer` how they come without it.
pub enum News { Told(Told), Guests(bool, Vec<String>), Way(bool), Peer(Result<String, String>), Gone(String) }
/// A room on the server that is there to be joined.
#[derive(Clone, Debug, PartialEq)]
pub struct Room { pub room: u32, pub host: String, pub song: Arc<Song>, pub guests: usize }

/// Where the song is according to the server. Its answers take a while to arrive, and nobody knows how long each way took.
/// Those that came back fastest are the ones to go by.
#[derive(Default)]
pub struct Gauge { v: VecDeque<(f64, Instant, f64)> }
impl Gauge {
    pub fn add(&mut self, sent: Instant, got: Instant, pos: f64) {
        let trip = since(got, sent); let mid = sent + (got - sent) / 2;
        // An answer can't be off by more than half its trip. If two are further apart, the song was moved in between.
        self.v.retain(|x| (x.2 + since(mid, x.1) - pos).abs() <= (trip + x.0) * 0.5 + 0.002); if self.v.len() >= 12 { self.v.pop_front(); } self.v.push_back((trip, mid, pos));
        // On a slow line a small move hides within that, but not three times in a row.
        let (quick, n) = (self.quick(), self.v.len()); if n > 6 && let Some(p) = self.at(mid) { let last: Vec<f64> = self.v.iter().rev().filter(|x| x.0 <= quick * 1.3 + 0.001).take(3).map(|x| x.2 + since(mid, x.1) - p).collect(); let far = 0.003 + quick * 0.15; if last.len() == 3 && (last.iter().all(|x| *x > far) || last.iter().all(|x| *x < -far)) { self.v.drain(..n - 3); } }
    }
    pub fn quick(&self) -> f64 { self.v.iter().map(|x| x.0).fold(f64::INFINITY, f64::min) }
    pub fn at(&self, t: Instant) -> Option<f64> {
        let most = self.quick() * 1.3 + 0.001; let mut v: Vec<f64> = self.v.iter().filter(|x| x.0 <= most).map(|x| x.2 + since(t, x.1)).collect(); if v.is_empty() { return None } v.sort_by(f64::total_cmp); Some((v[(v.len() - 1) / 2] + v[v.len() / 2]) * 0.5)
    }
}

/// The names of everyone in a room, each once.
fn guests(all: &[Entry], room: u32) -> Vec<String> { let mut v: Vec<String> = all.iter().filter(|e| marked(e.rate) == Some((room, GUEST))).map(|e| e.user.clone()).collect(); v.sort(); v.dedup(); v }
/// The rooms that are open on a server, the newest of each host. One that went away without a word leaves its room behind for a while.
pub fn rooms(all: &[Entry]) -> Vec<Room> { let mut seen: Vec<&str> = vec![]; all.iter().filter(|e| marked(e.rate).is_some_and(|m| m.1 == HOST)).filter(|e| { let new = !seen.contains(&e.user.as_str()); seen.push(&e.user); new }).filter_map(|e| { let (room, HOST) = marked(e.rate)? else { return None }; Some(Room { room, host: e.user.clone(), song: e.song.clone(), guests: guests(all, room).len() }) }).collect() }

// ---- on a shared server ------------------------------------------------------------------------------------

/// How far the server may be off before it is told again.
const CLOSE: f64 = 0.0015;
/// Navidrome forgets a paused song after half an hour.
const FRESH: Duration = Duration::from_secs(20 * 60);

/// Tells the server where the song is for as long as the room is open.
pub fn serve(api: Api, sh: Arc<Shared>, rx: Receiver<Stand>, room: u32, news: impl Fn(News)) {
    let api = api.afresh(); let mut st = Stand::default(); let can = api.passes_on(); news(News::Way(can)); let seat = |k: u32| format!("nyckel-{room:05x}-{k}");
    // What the server was told: which song, whether it plays, where it was then, and how long the way there took.
    let mut told: Option<(String, bool, Instant, f64)> = None; let mut ahead: Option<(String, f32, Instant)> = None; let mut way = 0.0; let mut gauge = Gauge::default(); let mut quiet = Instant::now(); let mut look = Instant::now(); let mut changed = Instant::now(); let mut wait = Instant::now(); let mut lost = 0;
    loop {
        match rx.recv_timeout(Duration::from_millis(if can { 40 } else { 5000 })) {
            Ok(s) => { st = s; while let Ok(s) = rx.try_recv() { st = s } }
            Err(RecvTimeoutError::Timeout) => {}
            Err(_) => { if let Some((id, ..)) = &told { let _ = api.tell(&seat(HOST), id, 0.0, "stopped", mark(room, HOST)); } if let Some((id, ..)) = &ahead { let _ = api.tell(&seat(NEXT), id, 0.0, "stopped", mark(room, NEXT)); } return }
        }
        let now = Instant::now(); if !can || now < wait { continue } let line = sh.heard().filter(|l| st.now.as_ref().is_some_and(|s| s.id == l.id)); if line.is_some() || !st.playing { quiet = now }
        let want = match (&st.now, &line) {
            (None, _) => None, (Some(s), Some(l)) if st.playing => Some((s.id.clone(), true, l.by(now))),
            // It is about to start, or the network is slow. Everyone waits for it, unless it is only a moment.
            (Some(s), _) if st.playing => if now - quiet < Duration::from_millis(150) { continue } else { Some((s.id.clone(), false, sh.pos() as f64)) },
            (Some(s), _) => Some((s.id.clone(), false, st.at as f64)),
        };
        let Some((id, playing, pos)) = want else {
            if let Some((id, ..)) = told.take() { let _ = api.tell(&seat(HOST), &id, 0.0, "stopped", mark(room, HOST)); } if let Some((id, ..)) = ahead.take() { let _ = api.tell(&seat(NEXT), &id, 0.0, "stopped", mark(room, NEXT)); } continue
        };
        let off = if playing { gauge.at(now).filter(|_| gauge.v.len() >= 4).map(|g| g - pos) } else { None }; let moved = told.as_ref().is_none_or(|t| t.0 != id || t.1 != playing || (t.3 + if playing { since(now, t.2) } else { 0.0 } - pos).abs() > if playing { 0.03 } else { 0.05 });
        if moved || told.as_ref().is_none_or(|t| now - t.2 > FRESH) || off.is_some_and(|o| o.abs() > CLOSE.max(gauge.quick() * 0.15)) {
            if let Some(o) = off.filter(|_| !moved) { way -= o } let at = Instant::now(); let pos = if playing { pos + since(at, now) } else { pos };
            match api.tell(&seat(HOST), &id, (pos + if playing { way } else { 0.0 }).max(0.0), if playing { "playing" } else { "paused" }, mark(room, HOST)) {
                Ok(()) => { if way == 0.0 { way = since(Instant::now(), at) * 0.5 } if moved { changed = Instant::now() } told = Some((id.clone(), playing, at, pos)); gauge.v.clear(); look = Instant::now(); lost = 0 }
                Err(_) => { lost += 1; wait = Instant::now() + Duration::from_millis(500 * lost.min(10)); continue }
            }
        }
        let next = st.next.as_ref().map(|s| (s.id.clone(), st.lead)); if next.as_ref().map(|n| (&n.0, n.1)) != ahead.as_ref().map(|a| (&a.0, a.1)) || ahead.as_ref().is_some_and(|a| a.2.elapsed() > FRESH) {
            match (&next, ahead.take()) { (Some((id, lead)), _) => { let _ = api.tell(&seat(NEXT), id, *lead as f64, "paused", mark(room, NEXT)); ahead = Some((id.clone(), *lead, Instant::now())) } (None, Some((id, ..))) => { let _ = api.tell(&seat(NEXT), &id, 0.0, "stopped", mark(room, NEXT)); } _ => {} }
        }
        // Sees how the server took it, and who is there.
        if Instant::now() >= look {
            let settled = changed.elapsed().as_secs() > 8 && gauge.v.len() > 6; look = Instant::now() + Duration::from_millis(if !playing { 3000 } else if settled { 4000 } else if gauge.v.len() < 5 { 120 } else { 500 });
            if let Ok((all, sent, got)) = api.on_now() {
                news(News::Guests(true, guests(&all, room))); let mine = all.iter().find(|e| marked(e.rate) == Some((room, HOST)));
                match mine { Some(e) if playing && e.song.id == id && e.state == "playing" => gauge.add(sent, got, e.pos), Some(_) => {} None => told = None }
            }
        }
    }
}

/// Follows a room on the server. `rx` says what plays here, so whoever opened the room can see that someone listens.
pub fn attend(api: Api, sh: Arc<Shared>, rx: Receiver<Option<(String, bool)>>, room: u32, news: impl Fn(News)) {
    let api = api.afresh(); let mut gauge = Gauge::default(); let mut of = String::new(); let mut host = String::new(); let mut seen = Instant::now(); let mut mine: Option<(String, bool)> = None; let mut told: Option<(String, bool)> = None; let mut again = Instant::now(); let seat = format!("nyckel-{room:05x}-{}", random_hex(4));
    loop {
        let begun = Instant::now(); loop { match rx.try_recv() { Ok(m) => mine = m, Err(e) if e.is_disconnected() => { if let Some((id, _)) = &told { let _ = api.tell(&seat, id, 0.0, "stopped", mark(room, GUEST)); } return } Err(_) => break } }
        match api.on_now() {
            Ok((all, sent, got)) => {
                let by = host.clone(); let is = |k: u32| all.iter().find(|e| marked(e.rate) == Some((room, k)) && (by.is_empty() || e.user == by));
                if let Some(e) = is(HOST) {
                    seen = got; if host.is_empty() { host = e.user.clone() } let playing = e.state == "playing"; if e.song.id != of || !playing { gauge.v.clear(); of = e.song.id.clone() } if playing { gauge.add(sent, got, e.pos) } let next = is(NEXT); let tune = |s: &Arc<Song>| Tune { song: s.clone(), mine: Some(s.clone()) };
                    news(News::Told(Told { host: host.clone(), now: Some(tune(&e.song)), next: next.map(|n| tune(&n.song)), playing, at: got, pos: gauge.at(got).unwrap_or(e.pos), lead: next.map_or(0.0, |n| n.pos as f32), guests: guests(&all, room) }))
                } else if seen.elapsed().as_secs() >= 6 { return news(News::Gone(if host.is_empty() { "That room isn't open any more".into() } else { String::new() })) }
                if told.is_some() && !guests(&all, room).contains(&api.server.user) && again.elapsed().as_secs() > 10 { told = None; again = Instant::now() }
            }
            Err(_) => if seen.elapsed().as_secs() >= 45 { return news(News::Gone("I lost the connection to your server, and the room with it".into())) },
        }
        if mine != told { if let Some((id, playing)) = mine.as_ref().or(told.as_ref()) && api.tell(&seat, id, sh.pos() as f64, if mine.is_none() { "stopped" } else if *playing { "playing" } else { "paused" }, mark(room, GUEST)).is_ok() { told = mine.clone() } }
        thread::sleep(Duration::from_millis(300).saturating_sub(begun.elapsed()));
    }
}

// ---- in the program ----------------------------------------------------------------------------------------

/// Someone's own queue, put aside while they listen along.
struct Aside { queue: Vec<QItem>, qi: usize, shuffle: bool, repeat: Repeat, at: f32 }
/// An open room. `here` are the guests on the same server and `afar` those who came directly. `way` and `peer` say how it can be
/// reached, once that is known.
pub struct Hosting { pub code: Code, lines: Vec<Sender<Stand>>, last: Option<Stand>, here: Vec<String>, afar: Vec<String>, pub way: Option<bool>, pub peer: Option<Result<(), String>> }
impl Hosting {
    pub fn guests(&self) -> Vec<&String> { self.here.iter().chain(&self.afar).collect() }
    /// Whether everything that has to be known before someone can be invited is.
    pub fn set(&self) -> bool { self.way.is_some() && self.peer.is_some() }
}
/// Listening along. `held` means it is paused here only, `turn` since when the songs differ although one of them is about to
/// end, `dry` that this one ended already, and `bad` is a song that won't play here.
pub struct Along { pub code: Code, tx: Sender<Option<(String, bool)>>, pub told: Option<Told>, aside: Option<Aside>, pub held: bool, turn: Option<Instant>, dry: bool, bad: Option<String>, said: Option<(String, bool)>, lead: f32, rest: Option<f64>, pub shared: bool }
#[derive(Default)]
pub enum Part { #[default] Alone, Host(Hosting), Seeking(Code), Guest(Box<Along>) }
#[derive(Default)]
pub struct With { pub role: Part, rx: Option<Receiver<News>>, pub rooms: Option<Vec<Room>>, asked: Option<Instant>, busy: Vec<Receiver<()>> }
impl With {
    /// Has something run by itself, and remembers to wait for it before the program ends.
    fn run(&mut self, name: &str, f: impl FnOnce() + Send + 'static) { let (tx, rx) = bounded(0); self.busy.retain(|b| b.try_recv() == Err(TryRecvError::Empty)); self.busy.push(rx); thread::Builder::new().name(name.into()).spawn(move || { let _tx: Sender<()> = tx; f() }).expect("spawn a room's thread"); }
    /// Gives the others a moment to hear that this is over.
    pub fn farewell(&mut self) { let end = Instant::now() + Duration::from_millis(1500); for b in self.busy.drain(..) { let _ = b.recv_deadline(end); } }
    /// Whether something is going on.
    pub fn on(&self) -> bool { !matches!(self.role, Part::Alone) }
    pub fn along(&self) -> Option<&Along> { if let Part::Guest(a) = &self.role { Some(a) } else { None } }
    pub fn hosting(&self) -> Option<&Hosting> { if let Part::Host(h) = &self.role { Some(h) } else { None } }
    /// For someone's Discord profile: which room, how many are in it, and the invitation if it is theirs to give.
    pub fn party(&self) -> Option<(String, usize, String)> { match &self.role { Part::Host(h) if h.set() => Some((format!("nyckel {:05x}", h.code.room), 1 + h.guests().len(), h.code.to_string())), Part::Guest(a) => a.told.as_ref().map(|t| (format!("nyckel {:05x}", a.code.room), 1 + t.guests.len().max(1), String::new())), _ => None } }
}
/// Names in a row: "Ana", "Ana and Ben", "Ana, Ben and 3 others".
pub fn names(v: &[&String]) -> String { match v { [] => String::new(), [a] => a.to_string(), [a, b] => format!("{a} and {b}"), [a, b, c] => format!("{a}, {b} and {c}"), [a, b, rest @ ..] => format!("{a}, {b} and {} others", rest.len()) } }
/// The account on whose server a room is open, the current one first.
fn way(mut all: Vec<Api>, now: usize, room: u32) -> Option<Server> { if now < all.len() { all.swap(0, now) } let (tx, rx) = unbounded(); let n = all.len(); for (i, a) in all.into_iter().enumerate() { let tx = tx.clone(); thread::spawn(move || { let there = a.on_now().is_ok_and(|(v, ..)| v.iter().any(|e| marked(e.rate) == Some((room, HOST)))); let _ = tx.send((i, there.then_some(a.server))); }); } let end = Instant::now() + Duration::from_secs(8); let mut best: Option<(usize, Server)> = None; for _ in 0..n { let Ok((i, s)) = rx.recv_deadline(end) else { break }; if let Some(s) = s && best.as_ref().is_none_or(|b| i < b.0) { best = Some((i, s)) } if best.as_ref().is_some_and(|b| b.0 == 0) { break } } best.map(|b| b.1) }

impl App {
    fn hear(ctx: &Context) -> (impl Fn(News) + Clone + Send + 'static, Receiver<News>) { let (tx, rx) = unbounded(); let ctx = ctx.clone(); (move |n| { let _ = tx.send(n); ctx.request_repaint() }, rx) }
    /// Lets others listen along from now on.
    pub fn open_room(&mut self) {
        self.part_ways(); let code = Code::new(); let (news, rx) = App::hear(&self.ctx); let mut lines = vec![]; let (api, sh, room) = (self.net.api.clone(), self.audio.sh.clone(), code.room); let mut way = Some(false);
        if !self.jellyfin() { way = None; let (tx, rx) = unbounded(); lines.push(tx); let (api, sh, news) = (api.clone(), sh.clone(), news.clone()); self.with.run("room", move || serve(api, sh, rx, room, news)); }
        let peer = if self.cfg.direct { let (tx, rx) = unbounded(); lines.push(tx); let name = api.server.user.clone(); self.with.run("room door", move || direct::serve(name, sh, rx, room, None, news)); None } else { Some(Err(String::new())) };
        self.with.rx = Some(rx); self.with.role = Part::Host(Hosting { code, lines, last: None, here: vec![], afar: vec![], way, peer }); self.nexted = None;
    }
    /// Ends whatever is done together. Whoever listened along gets their own queue back, as it was.
    pub fn part_ways(&mut self) {
        self.with.rx = None; let Part::Guest(a) = std::mem::take(&mut self.with.role) else { return }; let Some(o) = a.aside else { return };
        self.audio.send(Cmd::Stop); self.stop_note(); self.queue = o.queue; self.qi = o.qi; self.shuffle = o.shuffle; self.repeat = o.repeat; self.playing = false; self.cued = if self.queue.is_empty() { None } else { Some(o.at) }; self.nexted = None; self.told = None; self.dirty = true; self.lyrics = None; self.tune(); self.look_up();
    }
    /// The queue to keep for the next time, and where it was.
    pub fn own_queue(&self) -> (&Vec<QItem>, usize, f32) { match self.with.along().and_then(|a| a.aside.as_ref()) { Some(o) => (&o.queue, o.qi, o.at), None => (&self.queue, self.qi, self.at()) } }
    /// Adds songs to the queue that was put aside.
    pub fn set_aside(&mut self, v: Vec<QItem>) -> bool { if let Part::Guest(a) = &mut self.with.role && let Some(o) = &mut a.aside { o.queue.extend(v); true } else { false } }
    /// Whether someone else chooses the music. Says so to whoever tried to.
    pub fn theirs(&mut self) -> bool { let Some(a) = self.with.along() else { return false }; let who = a.told.as_ref().map_or("They".into(), |t| t.host.clone()); self.note(format!("{who} picks the music here. Leave the room to go your own way")); true }
    /// Goes to a room, through a server both are on if there is one, and directly if not.
    pub fn join(&mut self, code: Code) {
        if self.with.hosting().is_some_and(|h| h.code.room == code.room) { return self.note("That's your own room :)") } if self.with.along().is_some_and(|a| a.code.room == code.room) { return self.note("You're already in there") } self.part_ways(); self.with.role = Part::Seeking(code.clone());
        let all: Vec<Api> = self.cfg.servers.iter().map(|s| Api::new(s.clone(), self.cfg.device.clone(), self.net.api.kbps.clone())).collect(); let now = self.cfg.active; self.net.aside(move |_| { let w = way(all, now, code.room); Msg::Way(code, w) });
    }
    pub fn found_way(&mut self, code: Code, s: Option<Server>) {
        if !matches!(&self.with.role, Part::Seeking(c) if *c == code) { return } let shared = s.is_some();
        if let Some(s) = s { if let Some(i) = self.cfg.servers.iter().position(|x| x.key() == s.key()) && i != self.cfg.active { self.switch(i) } }
        else if code.peer.is_empty() || !self.cfg.direct { self.with.role = Part::Alone; return self.note(if code.peer.is_empty() { "I can't find that room. It may be closed, or on a server you're not signed in to" } else { "You don't share a server with them, and direct connections are off in the settings" }) }
        let (news, rx) = App::hear(&self.ctx); let (tx, mine) = unbounded(); let (api, sh, room) = (self.net.api.clone(), self.audio.sh.clone(), code.room); let to = direct::address(&code.peer);
        self.with.run("along", move || if shared { attend(api, sh, mine, room, news) } else if let Some(to) = to { direct::attend(api, mine, room, to, false, news) });
        self.with.rx = Some(rx); self.with.role = Part::Guest(Box::new(Along { code, tx, told: None, aside: None, held: false, turn: None, dry: false, bad: None, said: None, lead: 0.0, rest: None, shared }));
    }
    /// Asks the server for open rooms, every few seconds for as long as someone looks.
    pub fn look_for_rooms(&mut self) { self.ctx.request_repaint_after_secs(1.0); if self.jellyfin() || self.with.asked.is_some_and(|t| t.elapsed().as_secs() < 3) { return } self.with.asked = Some(Instant::now()); let key = self.net.api.server.key(); self.net.go(move |a| Msg::Rooms(key, a.on_now().map(|(v, ..)| rooms(&v)))) }
    /// How long songs overlap: as long as it is for whoever chooses them.
    pub fn overlap(&self) -> f32 { self.with.along().map_or(self.cfg.fade, |a| a.lead) }
    /// The song is through and nothing follows, or it wouldn't play. The next one comes from the room.
    pub fn ran_dry(&mut self, bad: bool) -> bool { let id = self.song().map(|s| s.id.clone()); let Part::Guest(a) = &mut self.with.role else { return false }; if bad { a.bad = id } else { a.dry = true } true }
    pub fn hold(&mut self, on: bool) { if let Part::Guest(a) = &mut self.with.role { a.held = on } }

    /// Keeps the room informed, or this player in line with it.
    pub fn together(&mut self) {
        // An invitation that was accepted in Discord.
        while let Ok(j) = self.discord.joins.try_recv() { if let Some(c) = Code::read(&j) { self.raise(); self.join(c); self.open_together() } }
        while let Some(Ok(n)) = self.with.rx.as_ref().map(Receiver::try_recv) { self.news(n) }
        let lag = self.cfg.lag; self.audio.sh.lag.store(lag.to_bits(), Relaxed);
        if self.with.hosting().is_some() {
            let now = self.song().filter(|s| s.live.is_empty()); let next = if now.is_none() || self.sleep == Some(crate::app::Sleep::Song) { None } else { self.next_index(false).map(|i| self.queue[i].song.clone()).filter(|s| s.live.is_empty()) }; let st = Stand { playing: self.playing && now.is_some(), at: if self.playing { 0.0 } else { self.at() }, now, next, lead: self.cfg.fade };
            if let Part::Host(h) = &mut self.with.role && h.last.as_ref() != Some(&st) { for l in &h.lines { let _ = l.send(st.clone()); } h.last = Some(st) } return
        }
        self.go_along();
    }
    fn news(&mut self, n: News) {
        match n {
            News::Told(t) => {
                let first = self.with.along().is_some_and(|a| a.aside.is_none()); if first {
                    let o = Aside { at: self.at(), queue: std::mem::take(&mut self.queue), qi: self.qi, shuffle: self.shuffle, repeat: self.repeat }; self.audio.send(Cmd::Stop); self.stop_note(); self.take_over(); self.qi = 0; self.shuffle = false; self.repeat = Repeat::Off; self.playing = false; self.cued = None; self.nexted = None; self.scrub = None; self.lyrics = None; self.note(format!("You're listening along with {} now :)", t.host)); if let Part::Guest(a) = &mut self.with.role { a.aside = Some(o) }
                }
                if let Part::Guest(a) = &mut self.with.role { a.told = Some(t) }
            }
            News::Guests(near, v) => { let Part::Host(h) = &mut self.with.role else { return }; let was: Vec<String> = h.guests().into_iter().cloned().collect(); if near { h.here = v } else { h.afar = v } let new = h.guests().into_iter().find(|g| !was.contains(g)).cloned(); if let Some(g) = new { self.note(format!("{g} is listening along now :)")) } }
            News::Way(on) => if let Part::Host(h) = &mut self.with.role { h.way = Some(on) },
            News::Peer(r) => if let Part::Host(h) = &mut self.with.role { h.peer = Some(r.map(|id| h.code.peer = id)) },
            News::Gone(why) => { let who = self.with.along().and_then(|a| a.told.as_ref()).map(|t| t.host.clone()); self.part_ways(); self.note(match who { _ if !why.is_empty() => why, Some(w) => format!("{w} closed the room. Your own queue is back"), None => "That room isn't open any more".into() }) }
        }
    }
    fn go_along(&mut self) {
        let (song, left, clips) = (self.song(), self.song().map_or(0.0, |s| s.secs - self.audio.sh.pos()), self.clips()); let ahead = self.queue.get(self.qi + 1).map(|q| q.song.id.clone()); let lag = self.cfg.lag as f64;
        let Part::Guest(a) = &mut self.with.role else { return }; let Some(t) = a.told.clone() else { return }; let on = t.playing && !a.held && !clips;
        let Some(mine) = t.now.as_ref().and_then(|n| n.mine.clone()).filter(|m| a.bad.as_ref() != Some(&m.id)) else {
            // A song that isn't here is sat out.
            if let Some(n) = &t.now && n.mine.is_none() && a.bad.as_deref() != Some(&n.song.title) { a.bad = Some(n.song.title.clone()); let s = format!("I can't find \"{}\" in your library, so you'll have to sit this one out", n.song.title); self.note(s) } if self.playing { self.playing = false; self.audio.send(Cmd::Play(false)) } return
        };
        if a.lead != t.lead { a.lead = t.lead; self.tune() } let Part::Guest(a) = &mut self.with.role else { return }; let now = Instant::now();
        if song.as_ref().is_none_or(|s| s.id != mine.id) {
            // Both players come to the end of a song by themselves, and one of them may be a moment ahead.
            let id = song.as_ref().map(|s| &s.id); let early = t.next.as_ref().and_then(|n| n.mine.as_ref()).map(|m| &m.id) == id && id.is_some() && mine.secs as f64 - t.by(now) < t.lead as f64 + 2.0; let late = !a.dry && ahead.as_ref() == Some(&mine.id) && left < t.lead + 2.0;
            if on && (early || late) && a.turn.get_or_insert(now).elapsed() < Duration::from_millis(2200) { return } a.turn = None; a.dry = false; a.rest = None; if a.bad.is_some() { a.bad = None }
            let mut item = self.item(&mine); item.picked = true; self.queue.truncate(self.qi + 1); self.queue.push(item); self.qi = self.queue.len() - 1; self.playing = on; self.nexted = None; self.cued = None; self.dj.rolling = false;
            self.audio.send(Cmd::Aim(on.then(|| Aim { id: mine.id.clone(), at: t.at, pos: t.pos + lag }))); self.audio.send(Cmd::Load { song: mine.clone(), play: on }); self.started();
        } else { a.turn = None; if a.dry && on && t.by(now) < mine.secs as f64 - 3.0 { a.dry = false; self.audio.send(Cmd::Load { song: mine.clone(), play: true }) } }
        let Part::Guest(a) = &mut self.with.role else { return };
        if on { a.rest = None; self.audio.send(Cmd::Aim(Some(Aim { id: mine.id.clone(), at: t.at, pos: t.pos + lag }))) }
        // Paused together means paused in the same place.
        else if !t.playing && a.rest.is_none_or(|r| (r - t.pos).abs() > 0.02) { a.rest = Some(t.pos); self.audio.send(Cmd::Aim(None)); self.audio.send(Cmd::Seek(t.pos as f32)) }
        let said = Some((mine.id.clone(), on)); if a.said != said { let _ = a.tx.send(said.clone()); a.said = said }
        if on != self.playing { self.playing = on; self.audio.send(Cmd::Play(on)); if !on { self.audio.send(Cmd::Aim(None)) } }
        let next = t.next.and_then(|n| n.mine); let q = self.queue.get(self.qi + 1).map(|q| &q.song.id); if q != next.as_ref().map(|s| &s.id) || self.queue.len() > self.qi + 2 { self.queue.truncate(self.qi + 1); if let Some(s) = next { let mut i = self.item(&s); i.picked = true; self.queue.push(i) } self.nexted = None }
    }
}

/// How far the speakers are behind, for the slider in the settings and here.
pub const LATE: &str = "Wireless speakers play a little late. If you hear yourself behind the others, move this to the right until you're in step.";
pub fn late(s: f32) -> String { if s.abs() < 0.003 { "In time".into() } else { format!("{:.0} ms {}", s.abs() * 1000.0, if s > 0.0 { "late" } else { "early" }) } }
pub fn snap(k: f32) -> f32 { ((k - 0.5) / 0.005).round() * 0.005 }

impl App {
    pub fn open_together(&mut self) { self.with.rooms = None; self.with.asked = None; self.open_sheet(Dialog::Together, String::new(), String::new()) }
    /// The dialog for all of this: the rooms to go to, the invitation to one's own, or who chooses the music.
    pub fn together_ui(&mut self, ui: &mut Ui, mut s: Sheet) {
        let th = self.th; let e = if self.m.reduce { 1.0 } else { ease_out((self.now - s.since) as f32 / 0.30) }; if e < 1.0 { self.m.moving = true } self.shade(ui, e); let live = self.menu.is_none(); let away = block(ui, "sheet-bg", self.win); let p = self.layer(ui, e); let w = 540.0; let wide = w - 64.0;
        let alone = matches!(self.with.role, Part::Alone); if alone { self.look_for_rooms() } let here = self.net.api.server.host().to_owned(); let mine = self.net.api.server.user.clone(); let rooms: Vec<Room> = if alone { self.with.rooms.iter().flatten().take(4).cloned().collect() } else { vec![] };
        let (title, note, main) = match &self.with.role {
            Part::Alone => ("Listen together".to_owned(), "Hear the same song at the same moment. Everyone plays it from a library they have, so nobody's music goes anywhere.".to_owned(), if s.a.trim().is_empty() { "Open a room" } else { "Join" }),
            Part::Seeking(_) => ("Listen together".into(), "Looking for the room\u{2026}".into(), "Never mind"),
            Part::Host(h) => { let g = h.guests(); let who = if g.is_empty() { "Nobody is here yet.".into() } else { format!("{} {} listening along.", names(&g), if g.len() == 1 { "is" } else { "are" }) };
                let how = match (h.way, &h.peer) { (Some(true), _) if self.song().is_none_or(|s| !s.live.is_empty()) => "Play a song and the room opens.".into(), (Some(true), Some(Ok(()))) => format!("Everyone on {here} finds you right here. Others need your invitation."), (Some(true), Some(Err(why))) => format!("Everyone on {here} finds you right here. {}", if why.is_empty() { "Others can't join, because direct connections are off." } else { why }), (Some(false), Some(Ok(()))) => "Send your invitation to whoever should listen along.".into(), (Some(false), Some(Err(why))) => format!("Nobody can come in right now. {}", if why.is_empty() { "Your server can't pass on what you play, and direct connections are off." } else { why }), _ => "Opening the doors\u{2026}".into() }; ("Your room".into(), format!("{who} {how}"), "Close the room") }
            Part::Guest(a) => match &a.told { None => ("Listen together".into(), "Going in\u{2026}".into(), "Never mind"), Some(t) => { let others: Vec<&String> = t.guests.iter().filter(|g| **g != mine).collect(); let more = if others.is_empty() { String::new() } else { format!(" {} {} here too.", names(&others), if others.len() == 1 { "is" } else { "are" }) };
                let how = match &t.now { None => format!("{} isn't playing anything right now.", t.host), Some(n) if n.mine.is_none() => format!("\"{}\" isn't in your library, so you're sitting this one out.", n.song.title), _ if a.held => "You've paused. Press play and I'll catch up.".into(), _ if !t.playing => format!("{} has paused.", t.host), _ => if self.audio.sh.off().is_some_and(|o| o.abs() < 0.02) { "You're in step.".into() } else { "Catching up\u{2026}".into() } }; (format!("Listening with {}", t.host), format!("{how}{more}"), "Leave the room") } },
        };
        let slides = matches!(&self.with.role, Part::Host(_)) || self.with.along().is_some_and(|a| a.told.is_some()); let tg = layout(&p, &title, 30.0, 840.0, th.text, wide, 2); let ng = layout(&p, &note, 15.5, 430.0, th.text2, wide, 5); let lg = layout(&p, LATE, 14.0, 430.0, th.text2, wide, 3);
        let h = 28.0 + tg.size().y + ng.size().y + 10.0 + if rooms.is_empty() { 0.0 } else { 44.0 + rooms.len() as f32 * 68.0 } + if alone { 98.0 } else { 0.0 } + if s.error.is_some() { 34.0 } else { 0.0 } + if slides { 76.0 + lg.size().y } else { 0.0 } + 102.0;
        let h = self.m.from(Id::unique("sheet-h").with(s.since.to_bits()), h, h, FLOW); let r = Rect::from_center_size(self.win.center() + vec2(0.0, (1.0 - e) * 22.0), vec2(w, h)); sheet(&p, &th, r, 34.0, 26.0); block(ui, "sheet", r); let x = r.left() + 32.0; let mut y = r.top() + 28.0; let p = p.with_clip_rect(r);
        say(ui, Id::unique("sheet-title"), Rect::from_min_size(pos2(x, y), tg.size()), Role::Heading, &title); let ty = tg.size().y; p.galley(pos2(x, y), tg, th.text); y += ty + 8.0; let nr = Rect::from_min_size(pos2(x, y), ng.size()); p.galley(nr.min, ng, th.text2); announce(ui, Id::unique("sheet-note"), nr, &note, false); y += nr.height() + 2.0;
        let mut go = false; let mut join = None; let mut done = away && live;
        if !rooms.is_empty() {
            text(&p, pos2(x + 4.0, y + 32.0), Align2::LEFT_BOTTOM, &format!("Open on {here}"), 14.0, 600.0, th.text2); y += 42.0;
            for o in &rooms { let b = Rect::from_min_size(pos2(x - 8.0, y), vec2(wide + 16.0, 62.0)); y += 68.0; let id = Id::unique(("room", o.room)); let h = hit(ui, id, b, live); tag(ui, id, Role::Button, &format!("Listen along with {}, who plays {} by {}", o.host, o.song.title, o.song.artist)); let lv = level(&mut self.m, id, &h, 0.6, false); mould(&p, &th, b, 22.0, lv, 5.0); if h.focus { ring(&p, &th, b, 22.0) } let c = Rect::from_center_size(b.left_center() + vec2(33.0, 0.0), Vec2::splat(44.0)); let art = self.art(&o.song); self.cover(&p, &art, Slab { rect: c, radius: 13.0, rot: 0.0, tilt: Vec2::ZERO }, self.fine(44.0), 1.0);
                text_in(&p, b.left_center() + vec2(68.0, -10.0), Align2::LEFT_CENTER, &if o.guests > 0 { format!("{} and {}", o.host, count(o.guests, "listener")) } else { o.host.clone() }, 16.5, 600.0, th.text, wide - 130.0); text_in(&p, b.left_center() + vec2(68.0, 11.0), Align2::LEFT_CENTER, &format!("{} by {}", o.song.title, o.song.artist), 14.0, 430.0, th.text2, wide - 130.0); icon(&p, b.right_center() - vec2(26.0, 0.0), ic::HEADPHONES, 21.0, th.mark); if h.click { join = Some(Code { room: o.room, peer: String::new() }) } } y += 2.0;
        }
        if alone {
            text(&p, pos2(x + 4.0, y + 32.0), Align2::LEFT_BOTTOM, "Got an invitation?", 14.0, 600.0, th.text2); let b = Rect::from_min_size(pos2(x, y + 38.0), vec2(wide, 52.0)); let id = Id::unique(("field", 0usize)); let on = ui.memory(|m| m.has_focus(id)); mould(&p, &th, b, 20.0, -1.0, 4.5); let f = self.m.flag(id.with("f"), on, SNAP); if f > 0.01 { p.rect_stroke(b, round(20.0), Stroke::new(2.0 * f, th.mark), StrokeKind::Inside); }
            let ir = b.shrink2(vec2(20.0, 0.0)); if s.a.is_empty() { text(&p, ir.left_center(), Align2::LEFT_CENTER, "Paste it here", 18.0, 430.0, th.text3); } let f = input(ui, id, "Invitation", ir, &mut s.a, 18.0, 540.0, &th, false); if f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !s.a.trim().is_empty() { go = true } if f.changed() { s.error = None } y += 98.0;
        }
        if let Some(m) = &s.error { icon_fill(&p, pos2(x + 12.0, y + 18.0), ic::WARNING_CIRCLE, 18.0, th.mark); let r = text(&p, pos2(x + 28.0, y + 18.0), Align2::LEFT_CENTER, m, 14.5, 540.0, th.text); announce(ui, Id::unique("sheet-error"), r, m, true); y += 34.0 }
        if slides {
            let said = late(self.cfg.lag); text(&p, pos2(x + 4.0, y + 34.0), Align2::LEFT_BOTTOM, "Speaker delay", 14.0, 600.0, th.text); text(&p, pos2(x + wide - 4.0, y + 34.0), Align2::RIGHT_BOTTOM, &said, 14.0, 560.0, th.text2); let (n, end) = slider(ui, &p, &mut self.m, &th, Id::unique("late"), "Speaker delay", &said, Rect::from_min_size(pos2(x + 4.0, y + 40.0), vec2(wide - 8.0, 24.0)), self.cfg.lag + 0.5, live); if let Some(k) = n { self.cfg.lag = snap(k) } if end { self.cfg.save() } p.galley(pos2(x + 4.0, y + 70.0), lg, alpha(th.text2, 0.85));
        }
        let by = r.bottom() - 26.0 - 48.0; let mut rx = r.right() - 28.0; let id = Id::unique("sheet-go"); let solid = alone || !matches!(self.with.role, Part::Host(_)); if s.fresh { ui.memory_mut(|m| m.request_focus(id)) } let bw = pill_w(&p, "", main, 48.0); if pill_btn(ui, &p, &mut self.m, &th, id, pos2(rx - bw, by), "", main, solid, live).0.click { go = true } rx -= bw + 12.0;
        if let Some(code) = self.with.hosting().filter(|h| h.set()).map(|h| h.code.to_string()) { let bw = pill_w(&p, ic::COPY, "Copy invitation", 48.0); if pill_btn(ui, &p, &mut self.m, &th, Id::unique("room-copy"), pos2(rx - bw, by), ic::COPY, "Copy invitation", true, live).0.click { ui.ctx().copy_text(code); self.note("Copied. Send it to whoever should listen along") } rx -= bw + 12.0 }
        let bw = pill_w(&p, "", "Close", 48.0); if pill_btn(ui, &p, &mut self.m, &th, Id::unique("sheet-no"), pos2(rx - bw, by), "", "Close", false, live).0.click { done = true }
        s.fresh = false;
        if go { if !alone { self.part_ways() } else if s.a.trim().is_empty() { self.open_room() } else { match Code::read(&s.a) { Some(c) => join = Some(c), None => s.error = Some("That doesn't look like an invitation. It starts with \"nyckel-\"".into()) } } }
        if let Some(c) = join { s.a.clear(); self.join(c) }
        let back = s.back; if !done { self.sheet = Some(s) } else if let Some(id) = back { ui.memory_mut(|m| m.request_focus(id)) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entry(user: &str, id: &str, state: &str, rate: f64) -> Entry { Entry { song: Arc::new(Song { id: id.into(), ..Default::default() }), user: user.into(), state: state.into(), pos: 0.0, rate } }

    #[test]
    fn a_small_move_is_noticed_soon() {
        let t0 = Instant::now(); let ms = |x: f64| Duration::from_secs_f64(x / 1000.0);
        // How long the way there and back take, how far the song is moved, and after how many answers that has to be known.
        for (trip, by, soon) in [(2.0, 0.018, 1), (2.0, -0.006, 1), (60.0, 0.018, 4), (60.0, -0.2, 1)] {
            let mut g = Gauge::default(); let mut add = |i: usize, moved: f64| { let sent = t0 + ms(i as f64 * 300.0); let wobble = [0.0, 0.1, 0.05, 0.12][i % 4] * trip; let got = sent + ms(trip + wobble); g.add(sent, got, since(sent + ms(trip * 0.5), t0) + 10.0 + moved); g.at(got).unwrap() - since(got, t0) - 10.0 };
            for i in 0..12 { let e = add(i, 0.0); assert!(e.abs() < 0.004, "{trip} {e}") } let mut e = 0.0; for i in 12..12 + soon { e = add(i, by) - by } assert!(e.abs() < 0.005, "{trip} ms, moved by {by}: {e} off");
        }
    }
    #[test]
    fn a_mark_survives_the_trip_and_nobody_else_has_one() {
        for room in [1, 2, 77, (1 << 20) - 1] { for kind in 0..3 { let v = serde_json::json!(mark(room, kind)).to_string(); assert_eq!(marked(serde_json::from_str::<serde_json::Value>(&v).unwrap().as_f64().unwrap()), Some((room, kind))); assert_eq!(marked(format!("{}", mark(room, kind)).parse().unwrap()), Some((room, kind))); assert!(mark(room, kind) - 1.0 < 1e-6) } }
        for rate in [1.0, 0.5, 1.25, 1.1, 2.0, 0.999, 1.0 + 1e-5, 0.0, f64::NAN] { assert_eq!(marked(rate), None, "{rate}") }
    }
    #[test]
    fn invitations_can_be_read_back() {
        let c = Code::new(); assert_eq!(Code::read(&c.to_string()), Some(c.clone())); let peer = "ae58ff8833241ac82d6ff7611046ed67b5072d142c588d0063e942d9a75502b6"; let c = Code { peer: peer.into(), ..c }; assert_eq!(Code::read(&format!("come over: {c} !")), Some(c.clone())); assert!(c.to_string().len() < 128);
        for bad in ["", "nyckel", "nyckel-", "nyckel-00000", "nyckel-zzzzz", "nyckel-12345-abc", "hello there"] { assert_eq!(Code::read(bad), None, "{bad}") }
    }
    #[test]
    fn only_rooms_that_were_opened_are_listed() {
        let all = [entry("ana", "1", "playing", 1.0), entry("ben", "2", "playing", mark(9, HOST)), entry("ben", "3", "paused", mark(9, NEXT)), entry("cem", "2", "playing", mark(9, GUEST)), entry("cem", "2", "playing", mark(9, GUEST)), entry("dot", "2", "playing", mark(8, GUEST)), entry("ben", "7", "playing", mark(5, HOST))];
        let r = rooms(&all); assert_eq!(r.len(), 1); assert_eq!((r[0].room, r[0].host.as_str(), r[0].song.id.as_str(), r[0].guests), (9, "ben", "2", 1)); assert_eq!(guests(&all, 9), ["cem"]);
    }
    #[test]
    fn slow_answers_dont_count_and_jumps_do() {
        let mut g = Gauge::default(); let t = Instant::now(); let ms = |n: u64| t + Duration::from_millis(n);
        // Answers take 10 ms each way, but some are held up on the way back.
        for i in 0..10u64 { let late = if i % 3 == 0 { 80 } else { 0 }; let at = i * 300; g.add(ms(at), ms(at + 20 + late), 50.0 + (at + 10) as f64 * 1e-3) }
        assert!((g.at(ms(3000)).unwrap() - 53.0).abs() < 1e-6); g.add(ms(3100), ms(3120), 90.0); assert!((g.at(ms(3110)).unwrap() - 90.0).abs() < 1e-6);
    }
    #[test]
    fn names_are_listed_as_one_would_say_them() { let v: Vec<String> = ["Ana", "Ben", "Cem", "Dot", "Eli"].map(String::from).to_vec(); let n = |k: usize| names(&v[..k].iter().collect::<Vec<_>>()); assert_eq!([n(0), n(1), n(2), n(3), n(5)], ["", "Ana", "Ana and Ben", "Ana, Ben and Cem", "Ana, Ben and 3 others"]) }

    /// Two players follow each other through songs, jumps and pauses, on sound cards that don't run equally fast. Gives how far
    /// apart they were at most, once settled.
    fn follow(one: Api, two: Api, near: bool, slow: Duration) {
        use crate::audio::{Audio, Ev}; let songs: Vec<Arc<Song>> = { let mut v = one.search("Song", 0, 10).unwrap().songs; v.sort_by(|a, b| a.title.cmp(&b.title)); v }; assert_eq!(songs.len(), 4);
        let card = |sh: &Arc<Shared>, fast: f64| { let (sh, t) = (sh.clone(), Instant::now()); thread::spawn(move || loop { sh.clock.store(((t.elapsed().as_secs_f64() * fast) as f32).to_bits(), Relaxed); thread::sleep(Duration::from_millis(4)) }); };
        let (a, b) = (Shared::new(), Shared::new()); card(&a, 1.0); card(&b, 1.0002); let ctx = Context::default(); let (pa, pb) = (Audio::start(one.clone(), ctx.clone(), true, a.clone()), Audio::start(two.clone(), ctx, true, b.clone()));
        let room = Code::new().room; let ((stand, stands), (tell, mine), (htx, hrx), (gtx, grx)) = (unbounded(), unbounded(), unbounded(), unbounded()); let sh = a.clone();
        if near { let (tx, rx) = unbounded(); let name = one.server.user.clone(); let api = two.clone(); thread::spawn(move || direct::serve(name, sh, stands, room, Some(tx), move |n| { let _ = htx.send(n); })); let to = rx.recv().unwrap(); thread::spawn(move || direct::attend(api, mine, room, to, true, move |n| { let _ = gtx.send(n); })); }
        else { let (o, t, s) = (one.clone(), two.clone(), b.clone()); thread::spawn(move || serve(o, sh, stands, room, move |n| { let _ = htx.send(n); })); thread::sleep(slow); let _ = s; let s = b.clone(); thread::spawn(move || { thread::sleep(Duration::from_millis(500)); attend(t, s, mine, room, move |n| { let _ = gtx.send(n); }) }); }
        let mut st = Stand { now: Some(songs[3].clone()), next: Some(songs[0].clone()), playing: true, at: 0.0, lead: 0.0 }; stand.send(st.clone()).unwrap(); pa.send(Cmd::Load { song: songs[3].clone(), play: true }); pa.send(Cmd::Next(Some(songs[0].clone())));
        let t = Instant::now(); let mut step = 0; let mut moved = t; let mut on = String::new(); let mut going = false; let mut v: Vec<f64> = vec![]; let mut seen: Vec<String> = vec![]; let mut lined = String::new();
        while t.elapsed().as_secs() < 52 {
            let e = t.elapsed().as_secs_f32(); let mut did = |k: i32, at: f32| if step == k && e > at { step += 1; moved = Instant::now(); if !v.is_empty() { v.sort_by(|a, b| a.abs().total_cmp(&b.abs())); println!("part {k}: {} looks, middle {:.2} ms, at most {:.2} ms", v.len(), v[v.len() / 2] * 1e3, v[v.len() - 1] * 1e3); assert!(v[v.len() * 9 / 10].abs() < 0.012); v.clear() } true } else { false };
            if did(0, 12.0) { pa.send(Cmd::Seek(30.0)) } if did(1, 22.0) { pa.send(Cmd::Play(false)); st.playing = false; st.at = a.pos(); stand.send(st.clone()).unwrap() } if did(2, 24.0) { pa.send(Cmd::Play(true)); st.playing = true; st.at = 0.0; stand.send(st.clone()).unwrap() } if did(3, 32.0) { pa.send(Cmd::Seek(54.0)) }
            while let Ok(ev) = pa.rx.try_recv() { if let Ev::Advanced(_) = ev { st.now = Some(songs[0].clone()); st.next = Some(songs[1].clone()); stand.send(st.clone()).unwrap(); moved = Instant::now() } }
            while let Ok(ev) = pb.rx.try_recv() { if let Ev::Advanced(id) = ev { println!("the guest went on by itself"); on = id } }
            while let Ok(n) = grx.try_recv() { match n { News::Told(x) => {
                let Some(m) = x.now.and_then(|n| n.mine) else { panic!("the song is missing") }; if m.id != on && !(lined == m.id && b.pos() > 57.0) && !(on == songs[0].id) { on = m.id.clone(); println!("{:.2}: starts {}", e, m.title); pb.send(Cmd::Aim(Some(Aim { id: m.id.clone(), at: x.at, pos: x.pos }))); pb.send(Cmd::Load { song: m.clone(), play: x.playing }); going = x.playing } let _ = tell.send(Some((m.id.clone(), x.playing)));
                if x.playing { pb.send(Cmd::Aim(Some(Aim { id: m.id.clone(), at: x.at, pos: x.pos }))) } if going != x.playing { going = x.playing; pb.send(Cmd::Play(going)) } if let Some(n) = x.next.and_then(|n| n.mine) && lined != n.id { lined = n.id.clone(); pb.send(Cmd::Next(Some(n))) } }
                News::Gone(w) => panic!("gone: {w}"), _ => {} } }
            while let Ok(n) = hrx.try_recv() { if let News::Guests(_, g) = n && g != seen { println!("{e:.2}: guests {g:?}"); seen = g } }
            if moved.elapsed().as_secs_f32() > 4.0 && let (Some(x), Some(y)) = (a.line(), b.line()) { assert_eq!(x.id, y.id); let t = Instant::now(); v.push(y.by(t) - x.by(t)) } thread::sleep(Duration::from_millis(20));
        }
        v.sort_by(|a, b| a.abs().total_cmp(&b.abs())); println!("next song: {} looks, middle {:.2} ms, at most {:.2} ms", v.len(), v[v.len() / 2] * 1e3, v[v.len() - 1] * 1e3); assert!(v[v.len() * 9 / 10].abs() < 0.012); assert_eq!(seen, [two.server.user.clone()]);
        drop(stand); let end = Instant::now(); loop { match grx.recv_timeout(Duration::from_secs(12)) { Ok(News::Gone(_)) => break, Ok(_) => assert!(end.elapsed().as_secs() < 12), Err(_) => panic!("the guest wasn't told that the room is closed") } } println!("closed after {:.1} s", end.elapsed().as_secs_f32());
    }
    fn account(user: &str) -> Api { Api::login(&std::env::var("NYCKEL_ROOM_AT").unwrap(), user, "pw", "test".into(), Arc::default()).unwrap() }
    /// Needs a Navidrome with the accounts admin and ben, whose password is "pw", and four songs called "Song 1" to "Song 4", the
    /// last a minute long: `NYCKEL_ROOM_AT=http://127.0.0.1:4533 cargo test real_room -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a server"]
    fn real_room_on_a_server() { follow(account("admin"), account("ben"), false, Duration::from_secs(1)) }
    #[test]
    #[ignore = "needs a server"]
    fn real_room_without_one() { follow(account("admin"), account("ben"), true, Duration::ZERO) }
}
