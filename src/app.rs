//! Application state: library, navigation, queue, and the per-frame loop that ties them together.
use crate::{api::*, audio::{self, Audio, Cmd, Shared, Spectrum}, choose::sung, color::{Lab, Palette, Theme, alpha}, covers::{Covers, Size}, diary::{self, Listen, Moment, Year}, discord::{self, Discord, Playing}, dj::Dj, gl::{self, Field}, lyrics::Lyrics, media::{Ask, Media, Now}, find::{Hunt, Search}, motion::*, overlay::{Menu, Sheet}, script, seat::Shape, sky::Sky, store::{self, Config, Session, Tone}, thrift::Letters, together::{self, With}, tray::Tray, update::{State, Updater, VERSION, newer}, welcome::Step, widgets::*, year::Look};
use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use egui::*;
use std::{collections::{HashMap, HashSet}, sync::{Arc, atomic::{AtomicU32, Ordering::Relaxed}}, thread, time::{Duration, Instant}};

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Page { Home, Albums, Artists, Songs, Genres, Playlists, Radio, Settings, Album(String), Artist(String), Genre(String), List(String), Found(String) }
pub const STARRED: &str = "*starred";
/// Songs per request on the Songs page.
pub const CHUNK: usize = 200;

type Res<T> = Result<T, String>;
pub enum Msg {
    In(Res<Api>), Albums(Res<Vec<Arc<Album>>>), Artists(Res<Option<Vec<Artist>>>), Genres(Res<Option<Vec<Genre>>>), Stations(Res<Vec<Station>>), Playlists(Res<Vec<Playlist>>), Newest(Vec<String>), Recent(Res<Vec<String>>), Random(Vec<Arc<Song>>), Tracks(Page, Res<Vec<Arc<Song>>>), Songs(usize, Res<Vec<Arc<Song>>>), Found(u64, Res<Found>), Hits(String, usize, Res<Found>), Visit(String, Res<Visitor>), Lyrics(String, Lyrics), Done(Res<()>),
    /// A year of an account, added up.
    Year(String, i32, Res<Year>),
    /// The summary of a year, ready to be drawn into a picture.
    Poster(i32, Box<gl::Off>),
    /// The server has added a song to its library, or couldn't. And songs it should add.
    Kept(String, Res<()>), Keep(Res<Vec<Arc<Song>>>, String),
    /// The library's albums once more, after some were added.
    Fresh(Vec<Arc<Album>>),
    /// The rooms that are open on a server, and on which of the accounts' servers a certain one is.
    Rooms(String, Res<Vec<together::Room>>), Way(together::Code, Option<store::Server>),
    /// Something finished that is worth a line on screen.
    Said(Res<String>),
    /// What the DJ found for the end of the queue.
    Dj(u64, Res<Vec<Arc<Song>>>),
    /// Songs to start playing.
    Mix(Res<Vec<Arc<Song>>>),
    /// Songs to put in the queue, next or last.
    Line(Res<Vec<Arc<Song>>>, bool),
    /// Songs whose ids should go into a playlist.
    Pick(Res<Vec<Arc<Song>>>, String),
    /// A playlist changed on the server: which one, whether to load its songs again, and what to say.
    Changed(String, bool, Res<()>, String),
}
type Job = Box<dyn FnOnce(&Api) -> Msg + Send>;

pub struct Net { tx: Sender<Job>, edits: Sender<Job>, keeps: Sender<Job>, pub rx: Receiver<Msg>, out: Sender<Msg>, pub api: Api, ctx: Context, pub open: usize }
impl Net {
    pub fn new(api: Api, ctx: Context) -> Net {
        let ((tx, jobs), (edits, order), (keeps, kept), (out, rx)) = (unbounded::<Job>(), unbounded::<Job>(), unbounded::<Job>(), unbounded());
        for jobs in [jobs.clone(), jobs.clone(), jobs, order, kept] { let (api, out, ctx) = (api.clone(), out.clone(), ctx.clone()); thread::Builder::new().name("net".into()).spawn(move || for j in jobs { if out.send(j(&api)).is_err() { break } ctx.request_repaint() }).expect("spawn net thread"); }
        Net { tx, edits, keeps, rx, out, api, ctx, open: 0 }
    }
    pub fn go(&mut self, f: impl FnOnce(&Api) -> Msg + Send + 'static) { self.open += 1; let _ = self.tx.send(Box::new(f)); }
    /// For changes. They run one at a time, in the order they were made.
    pub fn edit(&mut self, f: impl FnOnce(&Api) -> Msg + Send + 'static) { self.open += 1; let _ = self.edits.send(Box::new(f)); }
    /// For songs the server should download. One at a time, which is all most sources put up with.
    pub fn keep(&mut self, s: Arc<Song>) { self.open += 1; let _ = self.keeps.send(Box::new(move |a| Msg::Kept(s.id.clone(), a.keep(&s)))); }
    /// For long jobs, which get a thread of their own so browsing never waits for them.
    pub fn aside(&mut self, f: impl FnOnce(&Api) -> Msg + Send + 'static) { self.open += 1; let (api, out, ctx) = (self.api.clone(), self.out.clone(), self.ctx.clone()); thread::spawn(move || { let _ = out.send(f(&api)); ctx.request_repaint() }); }
}

#[derive(Default)]
pub struct Lib {
    /// Whether the server has said what was played recently.
    pub recalled: bool,
    recent_here: Vec<Arc<Album>>,
    /// Albums and artists from outside the library that were come across, and the searches that have a page open.
    pub guests: HashMap<String, Arc<Album>>, pub visitors: HashMap<String, (String, Vec<Arc<Album>>)>, pub hunts: HashMap<String, Hunt>,
    seen_pages: HashSet<Page>,
    pub songs_failed: HashSet<usize>,
    pub ready: bool, pub error: Option<String>, pub albums: Vec<Arc<Album>>, pub by_id: HashMap<String, usize>, pub by_artist: HashMap<String, Vec<u32>>, pub sets: HashMap<Page, Arc<Vec<Arc<Album>>>>, pub genre_art: HashMap<String, String>, pub artists: Vec<Artist>, pub genres: Vec<Genre>, pub stations: Vec<Station>, pub stations_in: bool, pub playlists: Vec<Playlist>, pub newest: Vec<String>, pub recent: Vec<String>, pub random: Arc<Vec<Arc<Song>>>, pub tracks: HashMap<Page, Arc<Vec<Arc<Song>>>>,
    pub songs: HashMap<usize, Vec<Arc<Song>>>, pub songs_asked: HashSet<usize>, pub song_n: usize, pub songs_end: bool, pub stars: HashMap<String, bool>, pub ratings: HashMap<String, u8>, pub asked: HashSet<Page>, pub rev: usize, own_artists: bool, own_genres: bool,
}

/// Whether two albums are one record under two ids. An outside copy made from a song carries that song's artists,
/// so the album's own artist only has to be one of them.
fn same_record(a: &Album, b: &Album) -> bool {
    if a.id == b.id { return true }
    let (x, y) = (a.artist.to_lowercase(), b.artist.to_lowercase());
    let among = |all: &str, one: &str| !one.is_empty() && all.split([',', ';', '/', '&', '•']).flat_map(|p| p.split(" feat. ")).any(|p| p.trim() == one.trim());
    !a.name.is_empty() && a.name.trim().to_lowercase() == b.name.trim().to_lowercase() && (x.trim() == y.trim() || among(&x, &y) || among(&y, &x))
}

impl Lib {
    fn album(&self, id: &str) -> Option<Arc<Album>> { self.by_id.get(id).map(|&i| self.albums[i].clone()).or_else(|| self.recent_here.iter().find(|a| a.id == id).or(self.guests.get(id)).cloned()) }
    /// The library's own copy of an album played from outside it. With several of that name, such as an artist's
    /// self-titled albums, there is no telling which one it is.
    fn own(&self, a: &Album) -> Option<Arc<Album>> {
        if let Some(&i) = self.by_id.get(&a.id) { return Some(self.albums[i].clone()) }
        let mut like = self.albums.iter().filter(|b| same_record(a, b)); like.next().filter(|_| like.next().is_none()).cloned()
    }
    /// Puts an album first in "Recently played", moving it there if it was on the list already.
    fn heard(&mut self, a: Arc<Album>) {
        let a = self.own(&a).unwrap_or(a); let mine = |id: &str| self.by_id.contains_key(id);
        // Two albums that are both in the library are two albums, whatever they are called.
        self.recent_here.retain(|b| b.id != a.id && (mine(&a.id) && mine(&b.id) || !same_record(&a, b)));
        self.recent_here.insert(0, a); self.recent_here.truncate(16);
    }
    /// Outside copies give way to the library's own once it has them, for example after a download.
    fn settle_recent(&mut self) { for a in std::mem::take(&mut self.recent_here).into_iter().rev() { self.heard(a) } }
    fn recently_played(&self) -> Vec<Arc<Album>> {
        // Include this session's plays immediately, even if the server is still indexing them.
        let mut seen = HashSet::new();
        self.recent_here.iter().map(|a| &a.id).chain(&self.recent)
            .filter(|id| seen.insert(*id)).filter_map(|id| self.album(id)).take(16).collect()
    }
}

/// The songs on their way to the library: how many were asked for, how many didn't make it and why, and the name of what was asked for last.
#[derive(Default)]
struct Batch { all: usize, bad: usize, why: String, name: String }

/// `picked` marks a song that was asked for: put here or started by hand, or part of an album that was. `dj` marks what the
/// DJ added.
#[derive(Clone)]
pub struct QItem { pub uid: u64, pub song: Arc<Song>, pub picked: bool, pub dj: bool }
/// The place in a queue of `n` that comes after place `i`. Nyckel never moves on by itself to a song that isn't `ready`,
/// one the server would first have to download. Asked for the next song it skips those too, unless there is nothing else.
fn after(i: usize, n: usize, repeat: Repeat, by_hand: bool, ready: impl Fn(usize) -> bool) -> Option<usize> {
    if n == 0 { return None } if repeat == Repeat::One && !by_hand { return Some(i) }
    let mut ahead = (i + 1..n).chain(0..if repeat == Repeat::Off { 0 } else { i + 1 });
    ahead.clone().find(|&k| ready(k)).or_else(|| ahead.next().filter(|_| by_hand))
}
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Repeat { #[default] Off, All, One }
#[derive(Clone, Copy, PartialEq)]
pub enum Sleep { At(Instant), Song }
#[derive(Default)]
pub struct Scroll { pub y: Spring, pub to: f32, pub max: f32, pub seen: f64 }
/// `adding` means another account is being added while one is already signed in.
#[derive(Default)]
pub struct Login { pub url: String, pub user: String, pub pass: String, pub busy: bool, pub busy_at: f64, pub error: Option<String>, pub step: Step, pub was: Option<Step>, pub at: f64, pub focus: bool, pub first: bool, pub adding: bool }
/// Where and how a page is being drawn this frame. `live` means it takes input; `old` means it is the
/// page being left. A page under an open menu is neither.
#[derive(Clone)]
pub struct View { pub r: Rect, pub a: f32, pub live: bool, pub old: bool, pub since: f64, pub p: Painter }

pub struct App {
    pub ctx: Context, pub cfg: Config, pub m: Motion, pub now: f64, pub dt: f32, pub pal: Palette, pub th: Theme, pub win: Rect,
    pub signed_in: bool, pub welcome: bool, pub login: Login, pub net: Net, pub covers: Covers, pub audio: Audio, pub media: Media, pub discord: Discord, pub tray: Tray, sky: Sky, asks: Receiver<Ask>, pub lib: Lib, sh: Arc<Shared>, kbps: Arc<AtomicU32>,
    pub stack: Vec<Page>, pub since: f64, pub prev: Option<(Page, f64, f64)>, pub scrolls: HashMap<Page, Scroll>, pub flying: Option<String>, pub hero: Option<Rect>,
    pub sort: usize, pub loved_only: bool, pub wall: Arc<Vec<Arc<Album>>>, pub wall_key: (usize, bool, usize, usize), pub reel: Spring, pub reel_to: f32, pub reel_drag: Option<(f32, f32)>, pub reel_seen: usize, pub reel_at: f64,
    /// Chooses what Nyckel says today.
    pub mood: u32, pub hello: Option<(u32, &'static str, String)>, pub queue: Vec<QItem>, pub dj: Dj, pub qi: usize, pub uid: u64, pub playing: bool, pub shuffle: bool, pub repeat: Repeat, pub nexted: Option<String>, pub told: Option<String>, pub scrub: Option<f32>, pub cued: Option<f32>, pub sleep: Option<Sleep>, pub on_air: Option<(String, String)>, pub peaks: HashMap<String, (Arc<Vec<f32>>, f64)>, pub lyrics: Option<(String, Arc<Lyrics>)>, pub sing: bool, pub sing_y: Scroll, pub sing_free: Option<f64>, pub sing_was: f32, pub beat_t: f32, pub beat_n: u64, pub left_secs: (usize, usize, f32, usize), pub got: HashSet<String>, pub coming: HashSet<String>, batch: Batch, pub spec: Spectrum,
    /// The year on screen, the one Home invites to look back on, and the ones there is something to say about.
    pub look: Option<Look>, pub season: Option<i32>, pub years: Vec<i32>, dated: Instant, listen: Option<Listen>, poster: Option<(i32, Box<gl::Off>)>,
    /// Who listens along, or who is listened along with.
    pub with: With,
    heard: Option<(String, f32)>, beat: Instant, saved: Instant, pub dirty: bool, title: String,
    /// The window is closed to the tray, and the next close is meant for good.
    away: bool, quitting: bool,
    /// Whether the window has to close for real to be gone, and to open anew to come to the front. `again` is for the second.
    parts: bool, again: bool, pub shape: Shape, windows: u32, base: f64, letters: Letters,
    pub stage: bool, pub stage_at: f64, pub queue_open: bool, pub queue_y: Scroll, pub drag: Option<(u64, f32)>, pub moving: Option<(String, f32, usize)>, pub search: Search, pub menu: Option<Menu>, pub sheet: Option<Sheet>, pub toast: Option<(String, f64)>,
    pub flow: f32, pub mouse: [f32; 4], pub float: Option<(String, f64)>, pub pending: Option<(Page, bool)>, pub pill: Rect, pub shown: Option<String>, pub left: Option<String>, pub muted: f32, silent: bool,
    /// Looks after updates, what it said last, and what is being shown about it since when and until when.
    pub up: Option<Updater>, pub up_was: State, pub notice: Option<(State, f64, f64)>,
    #[cfg(feature = "capture")] pub cap: crate::capture::Capture,
}

/// Whether a program can take its own window off the screen and put it back. Wayland has no way to do either.
#[cfg(target_os = "linux")]
fn hides(cc: &eframe::CreationContext<'_>) -> bool { use raw_window_handle::{HasDisplayHandle, RawDisplayHandle}; !cc.display_handle().is_ok_and(|d| matches!(d.as_raw(), RawDisplayHandle::Wayland(_))) }
#[cfg(not(target_os = "linux"))]
fn hides(_: &eframe::CreationContext<'_>) -> bool { true }

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> App {
        let ctx = cc.egui_ctx.clone(); ctx.set_fonts(fonts()); ctx.add_font_provider(script::Fonts::new()); ctx.options_mut(|o| o.zoom_with_keyboard = true);
        let cfg = Config::load(); let silent = std::env::var_os("NYCKEL_SILENT").is_some(); let pal = Palette::default(); let server = cfg.server().cloned(); let signed_in = server.is_some();
        let kbps = Arc::new(AtomicU32::new(cfg.kbps)); let api = Api::new(server.unwrap_or_default(), cfg.device.clone(), kbps.clone()); let sh = Shared::new(); let mut m = Motion::default(); m.reduce = cfg.reduce; let t = Instant::now(); let (ask, asks) = unbounded(); let parts = !hides(cc);
        let mut a = App { net: Net::new(api.clone(), ctx.clone()), covers: Covers::new(api.clone(), ctx.clone()), audio: Audio::start(api.clone(), ctx.clone(), silent, sh.clone()), media: Media::start(cc, sh.clone(), ask.clone()), discord: Discord::new(ctx.clone()), tray: { let t = Tray::start(ctx.clone(), ask, sh.clone(), cfg.tray); t.lock(cfg.lock); t }, sky: Sky::start(ctx.clone()), asks, away: false, quitting: false, parts, again: false, shape: Shape { size: [1440.0, 900.0], max: false, full: false }, windows: 1, base: 0.0, letters: Letters::new(), sh, kbps, th: Theme::new(&pal, 1.0), pal, m, now: 0.0, dt: 0.0, win: Rect::ZERO, signed_in, welcome: !signed_in, login: Login { first: !signed_in, ..Default::default() }, lib: Lib::default(), stack: vec![Page::Home], since: 0.0, prev: None, scrolls: HashMap::new(), flying: None, hero: None, sort: 0, loved_only: false, wall: Arc::default(), wall_key: (9, false, 0, 0), reel: Spring::at(0.0), reel_to: 0.0, reel_drag: None, reel_seen: 0, reel_at: 0.0, mood: u32::from_str_radix(&random_hex(3), 16).unwrap_or(0), hello: None, queue: vec![], dj: Dj::default(), qi: 0, uid: 0, playing: false, shuffle: false, repeat: Repeat::Off, nexted: None, told: None, scrub: None, cued: None, sleep: None, on_air: None, peaks: HashMap::new(), lyrics: None, sing: false, sing_y: Scroll::default(), sing_free: None, sing_was: 0.0, beat_t: 0.0, beat_n: 0, left_secs: (0, 0, 0.0, 0), got: HashSet::new(), coming: HashSet::new(), batch: Batch::default(), spec: Spectrum::default(), look: None, season: None, years: vec![], dated: t, listen: None, poster: None, with: With::default(), heard: None, beat: t, saved: t, dirty: false, title: String::new(), stage: false, stage_at: 0.0, queue_open: false, queue_y: Scroll::default(), drag: None, moving: None, search: Search::default(), menu: None, sheet: None, toast: None, flow: 0.0, mouse: [0.5, 0.5, 0.0, 0.0], float: None, pending: None, pill: Rect::NOTHING, shown: None, left: None, muted: 0.6, silent, up: Updater::start(ctx.clone(), cfg.fresh), up_was: State::Idle, notice: None, cfg, ctx,
            #[cfg(feature = "capture")] cap: crate::capture::Capture::from_env() };
        if crate::launch::keep(a.cfg.listed) { a.note("I've moved in next to your other apps :)") } if signed_in { a.connect(api) }
        if a.cfg.seen != VERSION { if a.up.is_some() && newer(VERSION, if a.cfg.seen.is_empty() { "0.0.0" } else { &a.cfg.seen }) { a.tell(State::Updated) } a.cfg.seen = VERSION.into(); a.cfg.save() } a
    }

    // ---- accounts ------------------------------------------------------------------------------
    pub fn tune(&mut self) { self.audio.send(Cmd::Tune { fade: self.overlap(), level: self.cfg.level, eq: self.cfg.eq_on.then_some(self.cfg.eq) }); self.audio.send(Cmd::Volume(volume(self.cfg.volume))); self.kbps.store(self.cfg.kbps, Relaxed) }
    /// Starts using an account: fresh threads, its library, and the queue it was left with.
    fn connect(&mut self, api: Api) {
        let key = api.server.key(); self.net = Net::new(api.clone(), self.ctx.clone()); self.covers = Covers::new(api.clone(), self.ctx.clone()); self.audio = Audio::start(api, self.ctx.clone(), self.silent, self.sh.clone()); self.tune(); self.lib.recent_here.clear(); self.refresh();
        let s = Session::load(&key); self.queue = s.songs.iter().map(|s| self.item(s)).collect(); self.qi = s.at; self.cued = if self.queue.is_empty() { None } else { Some(s.pos) }; self.signed_in = true; self.date(); self.look_up(); if !self.queue.is_empty() { self.tracks(&Page::List(STARRED.into())); }
    }
    /// A saved queue can be days old. Brings its hearts and ratings in line with songs the server just sent.
    pub fn freshen(&mut self, v: &[Arc<Song>], all_starred: bool) {
        let by: HashMap<&str, &Arc<Song>> = v.iter().map(|s| (s.id.as_str(), s)).collect();
        for q in &mut self.queue { let (star, stars) = match by.get(q.song.id.as_str()) { Some(n) => (n.starred, n.rating), None if all_starred => (false, q.song.rating), None => continue }; if (star, stars) != (q.song.starred, q.song.rating) { let s = Arc::make_mut(&mut q.song); s.starred = star; s.rating = stars } }
    }
    /// Leaves the current account tidily: what was playing is reported, the queue is kept for next time.
    fn leave(&mut self) {
        self.save_session(true); self.part_ways(); self.with.rooms = None; self.jot(); self.look = None; if let Some((id, at)) = self.heard.take() { let (tx, rx) = bounded(1); self.net.edit(move |a| { let _ = a.stopped(&id, at); let _ = tx.send(()); Msg::Done(Ok(())) }); let _ = rx.recv_timeout(Duration::from_millis(1200)); }
        self.audio.send(Cmd::Stop); self.hello = None; self.queue.clear(); self.got.clear(); self.coming.clear(); self.batch = Batch::default(); self.qi = 0; self.playing = false; self.cued = None; self.lyrics = None; self.stage = false; self.queue_open = false; self.sheet = None; self.menu = None; self.sleep = None; self.lib = Lib::default(); self.wall = Arc::default(); self.scrolls.clear(); self.prev = None; self.reel = Spring::at(0.0); self.reel_to = 0.0;
    }
    pub fn switch(&mut self, i: usize) { if i == self.cfg.active || i >= self.cfg.servers.len() { return } self.leave(); self.cfg.active = i; self.cfg.save(); self.stack = vec![Page::Home]; self.since = self.now; self.reel_at = self.now; self.connect(Api::new(self.cfg.servers[i].clone(), self.cfg.device.clone(), self.kbps.clone())) }
    pub fn add_server(&mut self) { self.login = Login { adding: self.signed_in, first: false, step: Step::Server, at: self.now, focus: true, ..Default::default() }; self.welcome = true }
    /// Forgets an account on this computer. Music and playlists stay on the server.
    pub fn sign_out(&mut self, i: usize) {
        if i >= self.cfg.servers.len() { return } let current = i == self.cfg.active; if current { self.leave() } let gone = self.cfg.servers.remove(i); let _ = std::fs::remove_file(store::config_dir().join(format!("queue-{}.json", gone.key()))); diary::erase(Some(&gone.key())); if i < self.cfg.active { self.cfg.active -= 1 }
        if current { self.cfg.active = 0; self.stack = vec![Page::Home]; self.since = self.now; if let Some(s) = self.cfg.server().cloned() { self.connect(Api::new(s, self.cfg.device.clone(), self.kbps.clone())) } else { self.signed_in = false; self.login.url = gone.base; self.login.user = gone.user; self.login.adding = false; self.add_server() } } self.cfg.save();
    }
    pub fn sign_in(&mut self) {
        let (u, n, p, d, k) = (self.login.url.clone(), self.login.user.clone(), self.login.pass.clone(), self.cfg.device.clone(), self.kbps.clone());
        self.login.busy = true; self.login.busy_at = self.now; self.login.error = None; self.net.go(move |_| Msg::In(Api::login(&u, &n, &p, d, k)));
    }
    fn save_session(&mut self, now: bool) {
        self.dirty = false; self.saved = Instant::now(); if !self.signed_in { return } let (queue, qi, pos) = self.own_queue(); let from = qi.saturating_sub(250); let at = qi - from.min(qi); let key = self.net.api.server.key();
        let songs: Vec<Arc<Song>> = queue.iter().skip(from).take(1000).map(|q| { let art = self.art(&q.song); if art == q.song.cover { q.song.clone() } else { Arc::new(Song { cover: art, ..(*q.song).clone() }) } }).collect(); let run = move || Session::save(&key, &songs, at, pos); if now { run() } else { thread::spawn(run); }
    }

    // ---- library -------------------------------------------------------------------------------
    pub fn refresh(&mut self) {
        let recent_here = std::mem::take(&mut self.lib.recent_here);
        self.lib = Lib { recent_here, ..Default::default() }; self.wall_key.0 = 9;
        self.net.go(|a| Msg::Albums(a.all_albums())); self.net.go(|a| Msg::Newest(a.album_ids("newest", 24).unwrap_or_default()));
        self.refresh_recent(); self.net.go(|a| Msg::Random(a.random(24).unwrap_or_default()));
        self.net.go(|a| Msg::Artists(a.artists())); self.net.go(|a| Msg::Playlists(a.playlists())); self.net.go(|a| Msg::Genres(a.genres())); if self.has_radio() { self.net.go(|a| Msg::Stations(a.stations())) }
    }
    fn refresh_recent(&mut self) { self.net.go(|a| Msg::Recent(a.album_ids("recent", 16))) }
    pub fn jellyfin(&self) -> bool { self.net.api.server.kind == Kind::Jellyfin }
    pub fn has_radio(&self) -> bool { !self.jellyfin() }
    /// Indexes the albums, and works out artists and genres from them where the server leaves that to us.
    fn index(&mut self) {
        let l = &mut self.lib; l.sets.clear(); l.by_id = l.albums.iter().enumerate().map(|(i, a)| (a.id.clone(), i)).collect(); l.by_artist.clear(); for (i, a) in l.albums.iter().enumerate() { l.by_artist.entry(a.artist_id.clone()).or_default().push(i as u32) } for v in l.by_artist.values_mut() { v.sort_by_key(|&i| std::cmp::Reverse(l.albums[i as usize].year)) }
        l.song_n = l.albums.iter().map(|a| a.songs as usize).sum();
        if l.own_artists { l.artists = l.by_artist.iter().filter(|(k, _)| !k.is_empty()).map(|(k, v)| Artist { id: k.clone(), name: l.albums[v[0] as usize].artist.clone(), albums: v.len() as u32, ..Default::default() }).collect(); l.artists.sort_by_cached_key(|a| a.name.to_lowercase()) }
        if l.own_genres { let mut g: HashMap<&str, Genre> = HashMap::new(); for a in &l.albums { for n in &a.genres { let e = g.entry(n).or_insert_with(|| Genre { name: n.clone(), ..Default::default() }); e.albums += 1; e.songs += a.songs } } l.genres = g.into_values().collect() }
        l.genres.sort_by(|a, b| b.songs.cmp(&a.songs).then_with(|| a.name.cmp(&b.name)));
        // Each genre gets a cover of its own where it can.
        let mut by: HashMap<&str, Vec<&str>> = HashMap::new(); for a in l.albums.iter().filter(|a| !a.cover.is_empty()) { for g in &a.genres { let v = by.entry(g).or_default(); if v.len() < 24 { v.push(&a.cover) } } } let mut used = HashSet::new();
        l.genre_art = l.genres.iter().rev().filter_map(|g| { let v = by.get(g.name.as_str())?; let c = v.iter().find(|c| !used.contains(**c)).unwrap_or(&v[0]); used.insert(*c); Some((g.name.clone(), c.to_string())) }).collect();
    }
    pub fn tracks(&mut self, page: &Page) -> Option<Arc<Vec<Arc<Song>>>> {
        if let Some(t) = self.lib.tracks.get(page) { return Some(t.clone()) }
        if self.lib.asked.insert(page.clone()) {
            let artist_albums = match page {
                Page::Artist(id) => self.albums_by(id).map(|a| a.id.clone()).collect::<Vec<_>>(),
                _ => Vec::new(),
            };
            if let Page::Artist(id) = page && artist_albums.is_empty() { let id = id.clone(); self.net.go(move |a| { let r = a.visit(&id); Msg::Visit(id, r) }); return None }
            let page = page.clone();
            self.net.go(move |a| {
                let r = match &page {
                    Page::Album(id) => a.album_songs(id),
                    Page::List(id) if id == STARRED => a.starred(),
                    Page::List(id) => a.playlist_songs(id),
                    Page::Genre(genre) => a.all_genre_songs(genre),
                    Page::Artist(_) => {
                        let mut songs = Vec::new();
                        artist_albums.iter().try_for_each(|id| a.album_songs(id).map(|album| songs.extend(album))).map(|()| songs)
                    }
                    _ => Ok(vec![]),
                };
                Msg::Tracks(page, r)
            });
        }
        None
    }
    /// Keeps the songs of a page, and starts them if that is what they were fetched for.
    pub fn arrived(&mut self, p: Page, v: Arc<Vec<Arc<Song>>>) { self.lib.tracks.insert(p.clone(), v.clone()); if self.pending.as_ref().is_some_and(|q| q.0 == p) { let mix = self.pending.take().unwrap().1; if !mix { self.shuffle = false } self.play_whole(&p, &v, mix) } }
    fn forget(&mut self, p: &Page) { self.lib.tracks.remove(p); self.lib.asked.remove(p); }
    fn poll(&mut self) {
        while let Ok(x) = self.net.rx.try_recv() {
            self.net.open = self.net.open.saturating_sub(1);
            match x {
                Msg::In(Ok(api)) => {
                    if self.signed_in { self.leave() } self.cfg.adopt(api.server.clone()); self.login.pass.clear(); self.login.busy = false; if self.login.first { self.ask(Step::Look) } else { self.stack = vec![Page::Home]; self.enter_library() } self.connect(api);
                }
                // Go back to the question whose answer was wrong.
                Msg::In(Err(e)) => { self.login.busy = false; self.ask(if e == WRONG { Step::Pass } else { Step::Server }); self.login.error = Some(e); self.login.focus = true }
                Msg::Albums(Ok(v)) => { self.lib.albums = v; self.index(); self.lib.settle_recent(); self.lib.ready = true; self.lib.rev += 1; self.since = self.now; self.reel_at = self.now }
                Msg::Albums(Err(e)) => self.lib.error = Some(e),
                Msg::Artists(r) => match r { Ok(Some(v)) => self.lib.artists = v, Ok(None) => { self.lib.own_artists = true; self.index() } Err(e) => self.note(e) }, Msg::Genres(r) => match r { Ok(Some(v)) => { self.lib.genres = v; self.index() } Ok(None) => { self.lib.own_genres = true; self.index() } Err(e) => self.note(e) },
                Msg::Playlists(r) => match r { Ok(v) => self.lib.playlists = v, Err(e) => self.note(e) }, Msg::Stations(r) => { self.lib.stations_in = true; match r { Ok(v) => self.lib.stations = v, Err(e) => self.note(e) } }
                Msg::Newest(v) => self.lib.newest = v, Msg::Recent(r) => { self.lib.recalled = true; if let Ok(v) = r { self.lib.recent = v } } Msg::Random(v) => self.lib.random = Arc::new(v),
                Msg::Tracks(p, Ok(mut v)) => {
                    // Every place in a playlist needs a name of its own, so rows can be told apart while they move.
                    if matches!(p, Page::List(_)) { for (i, s) in v.iter_mut().enumerate() { if s.entry.is_empty() { Arc::make_mut(s).entry = format!("at{i}") } } }
                    if let (Page::Album(id), Some(s)) = (&p, v.first()) && self.album(id).is_none() { self.lib.guests.insert(id.clone(), Arc::new(Album { id: id.clone(), name: s.album.clone(), artist: s.artist.clone(), artist_id: s.artist_id.clone(), cover: s.cover.clone(), ..Default::default() })); }
                    self.freshen(&v, p == Page::List(STARRED.into())); self.arrived(p, Arc::new(v))
                }
                Msg::Tracks(p, Err(e)) => { self.lib.asked.remove(&p); self.lib.tracks.insert(p, Arc::default()); self.note(e) }
                Msg::Songs(k, r) => {
                    self.lib.songs_asked.remove(&k);
                    match r {
                        Ok(v) => { let end = k * CHUNK + v.len(); if v.len() < CHUNK { self.lib.song_n = if self.lib.songs_end { self.lib.song_n.min(end) } else { end }; self.lib.songs_end = true } else if !self.lib.songs_end { self.lib.song_n = self.lib.song_n.max(end + 1) } self.lib.songs.insert(k, v); }
                        Err(e) => { self.lib.songs_failed.insert(k); self.note(e) }
                    }
                }
                Msg::Found(serial, r) => self.answered(serial, r), Msg::Hits(q, from, r) => self.hunted(q, from, r), Msg::Visit(id, r) => self.visited(id, r),
                Msg::Lyrics(id, l) => if self.song().is_some_and(|s| s.id == id) { self.lyrics = Some((id, Arc::new(l))) }, Msg::Done(Ok(())) => {} Msg::Done(Err(e)) => self.note(e), Msg::Year(key, year, r) => self.added_up(&key, year, r), Msg::Poster(year, o) => self.poster = Some((year, o)), Msg::Said(r) => self.note(r.unwrap_or_else(|e| e)), Msg::Kept(id, r) => self.kept(id, r), Msg::Keep(r, name) => match r { Ok(v) => self.keep(&v, &name), Err(e) => self.note(e) },
                Msg::Fresh(v) => if !v.is_empty() && (v.len() != self.lib.albums.len() || v.iter().zip(&self.lib.albums).any(|(a, b)| (&a.id, a.songs) != (&b.id, b.songs))) { self.lib.albums = v; self.index(); self.lib.settle_recent(); self.lib.rev += 1 },
                Msg::Dj(uid, r) => self.dj_found(uid, r), Msg::Way(code, s) => self.found_way(code, s), Msg::Rooms(key, r) => if key == self.net.api.server.key() && let Ok(v) = r { self.with.rooms = Some(v) },
                Msg::Mix(r) => match r { Ok(v) => { self.shuffle = false; self.play_all(&v, 0, false) } Err(e) => self.note(e) }, Msg::Line(r, next) => match r { Ok(v) => self.enqueue_all(&v, next), Err(e) => self.note(e) }, Msg::Pick(r, what) => match r { Ok(v) => self.pick_list(v.iter().map(|s| s.id.clone()).collect(), what), Err(e) => self.note(e) },
                Msg::Changed(id, again, r, text) => { match r { Ok(()) => { if again { self.forget(&Page::List(id)) } if !text.is_empty() { self.note(text) } } Err(e) => { self.note(e); self.forget(&Page::List(id)) } } self.net.go(|a| Msg::Playlists(a.playlists())) }
            }
        }
        while let Ok(e) = self.audio.rx.try_recv() { match e {
            audio::Ev::Advanced(id) => { self.nexted = None; if let Some(i) = self.next_index(false) { self.qi = i } if self.song().is_some_and(|s| s.id != id) && let Some(i) = self.queue.iter().position(|q| q.song.id == id) { self.qi = i } self.started(); self.dj.rolling = true }
            audio::Ev::Heard(id) => self.heard_song(id),
            audio::Ev::Ended => { self.nexted = None; if self.with.along().is_some() { if self.sleep == Some(Sleep::Song) { self.sleep = None; self.hold(true) } self.ran_dry(false); } else if self.sleep == Some(Sleep::Song) { self.sleep = None; self.playing = false; self.cued = Some(0.0); if let Some(i) = (self.qi + 1..self.queue.len()).find(|&i| self.ready(i)) { self.qi = i } } else { match self.next_index(false) { Some(i) => { self.start(i); self.dj.rolling = true } None => self.run_out() } } }
            audio::Ev::Peaks(id, p) => { if self.peaks.len() > 12 { let keep: HashSet<_> = self.song().map(|s| s.id.clone()).into_iter().collect(); self.peaks.retain(|k, _| keep.contains(k)) } self.peaks.insert(id, (p, self.now)); }
            audio::Ev::Title(id, t) => self.on_air = Some((id, t)),
            audio::Ev::Clip(id, on) => self.clip(&id, on),
            audio::Ev::Failed(m) => self.failed(m),
        } }
    }
    pub fn album(&self, id: &str) -> Option<Arc<Album>> { self.lib.album(id) }
    pub fn recently_played(&self) -> Vec<Arc<Album>> { self.lib.recently_played() }
    pub fn resolve(&self, v: &[String]) -> Vec<Arc<Album>> { v.iter().filter_map(|a| self.album(a)).collect() }
    /// An artist's albums, newest first.
    pub fn albums_by(&self, id: &str) -> impl Iterator<Item = &Arc<Album>> { self.lib.by_artist.get(id).into_iter().flatten().map(|&i| &self.lib.albums[i as usize]) }
    /// The albums behind an artist or genre page, worked out once.
    pub fn set(&mut self, page: &Page) -> Arc<Vec<Arc<Album>>> {
        if let Some(v) = self.lib.sets.get(page) { return v.clone() }
        let v = Arc::new(match page { Page::Artist(id) => match self.lib.visitors.get(id) { Some(x) if self.albums_by(id).next().is_none() => x.1.clone(), _ => self.albums_by(id).cloned().collect() }, Page::Genre(g) => { let mut v: Vec<_> = self.lib.albums.iter().filter(|a| a.genres.contains(g)).cloned().collect(); v.sort_by(|a, b| b.created.cmp(&a.created)); v } _ => vec![] }); self.lib.sets.insert(page.clone(), v.clone()); v
    }
    /// Song art, shared with the album's so it isn't fetched twice.
    pub fn art(&self, s: &Song) -> String { self.lib.by_id.get(&s.album_id).map(|&i| &self.lib.albums[i].cover).filter(|c| !c.is_empty()).unwrap_or(&s.cover).clone() }
    /// Puts up a notice about updates. The ones that need nothing leave by themselves.
    pub fn tell(&mut self, s: State) { let hold = match s { State::Ready(_) => 30.0, State::Updated => 14.0, _ => f64::INFINITY }; self.notice = Some((s, self.now, self.now + hold)) }
    /// Passes on what the updater did. What it does by itself stays quiet until it is done.
    fn heed(&mut self) { let Some(u) = &self.up else { return }; let s = u.state(); if s == self.up_was { return } let tell = match &s { State::Ready(_) | State::Offer(_) | State::Failed(Some(_), _) => true, State::Fetching(_) => !u.quiet(), _ => false }; self.up_was = s.clone(); if tell { self.tell(s) } }
    /// Closes Nyckel the usual way, and opens it again as the new version.
    pub fn restart(&mut self) { crate::update::AGAIN.store(true, Relaxed); self.quit() }
    fn quit(&mut self) { self.quitting = true; self.ctx.send_viewport_cmd(ViewportCommand::Close) }
    /// Takes the window off the screen and keeps playing. A second close, with nothing on the screen to close, is for good.
    fn closing(&mut self) {
        if self.quitting || self.away || !if self.tray.can() { self.cfg.tray && self.tray.there() } else { self.cfg.linger && self.media.door() } { return } self.close_year();
        if self.parts { self.part() } else { self.ctx.send_viewport_cmd(ViewportCommand::CancelClose); if cfg!(target_os = "macos") { crate::tray::hide() } else { self.away = true; self.ctx.send_viewport_cmd(ViewportCommand::Visible(false)) } }
        if !self.cfg.hinted { self.cfg.hinted = true; self.tray.hint() } self.save_session(true); self.cfg.save()
    }
    /// Gets ready for the window to go while Nyckel stays.
    fn part(&mut self) { self.away = true; let s = self.win.size(); if s.min_elem() > 0.0 { let (max, full) = self.ctx.input(|i| (i.viewport().maximized == Some(true), i.viewport().fullscreen == Some(true))); if !max && !full { self.shape.size = s.into() } (self.shape.max, self.shape.full) = (max, full) } }
    /// Whether only the window has closed, and not Nyckel.
    pub fn gone(&self) -> bool { self.away && self.parts && !self.quitting }
    /// While there is no window: whether to open one, or to quit. `None` is neither.
    pub fn wanted(&mut self) -> Option<bool> { if self.quitting { return Some(false) } if std::mem::take(&mut self.again) { self.away = false } (!self.away).then_some(true) }
    /// Moves into a new window. Nothing that was drawn for the last one is there any more, and its clock starts over.
    pub fn settle_in(&mut self) {
        self.windows += 1; self.base = self.now + 0.02; self.covers.let_go(); gl::let_go(); self.title.clear();
        // The letters are only sent once more if the fonts change, so something harmless in them does.
        let mut f = fonts(); let all = f.families[&FontFamily::Proportional].clone(); f.families.insert(FontFamily::Name(format!("window {}", self.windows).into()), all); self.ctx.set_fonts(f);
    }
    pub fn end(&mut self) { self.tray.stop(); self.leave(); self.with.farewell(); self.cfg.save() }
    #[cfg(feature = "capture")]
    fn feed(&mut self, raw: &mut RawInput) { let quiet = self.net.open == 0 && self.covers.busy == 0; self.cap.feed(raw, quiet) }
    /// What has to be done whether or not anything is on screen.
    pub fn work(&mut self, ctx: &Context) { self.now = ctx.input(|i| i.time); if ctx.input(|i| i.viewport().close_requested()) { self.closing() } self.poll(); self.together(); self.follow(); self.desk(); if self.dated.elapsed().as_secs() > 3600 { self.date() } if self.sounds() { ctx.request_repaint_after_secs(1.0) } else if self.dirty { ctx.request_repaint_after_secs(2.5) } }
    pub fn raise(&mut self) {
        // The desktop decides what is in front, but it does put a new window there.
        if self.parts { if self.again { return } if std::mem::take(&mut self.away) || self.ctx.input(|i| i.raw.focused) { return } self.close_year(); self.part(); self.again = true; return self.ctx.send_viewport_cmd(ViewportCommand::Close) }
        if std::mem::take(&mut self.away) { self.ctx.send_viewport_cmd(ViewportCommand::Visible(true)) } self.ctx.send_viewport_cmd(ViewportCommand::Minimized(false)); self.ctx.send_viewport_cmd(ViewportCommand::Focus) }
    pub fn note(&mut self, s: impl Into<String>) { self.toast = Some((s.into(), self.now)) }
    pub fn loved(&self, id: &str, was: bool) -> bool { self.lib.stars.get(id).copied().unwrap_or(was) }
    pub fn starred(&self, s: &Song) -> bool { self.loved(&s.id, s.starred) }
    pub fn love(&mut self, what: What, id: &str, was: bool) { let on = !self.loved(id, was); self.lib.stars.insert(id.to_owned(), on); self.lib.rev += 1; if what == What::Song { self.forget(&Page::List(STARRED.into())) } let id = id.to_owned(); self.net.edit(move |a| Msg::Done(a.star(what, &id, on))) }
    pub fn star(&mut self, s: &Song) { if s.live.is_empty() { self.love(What::Song, &s.id, s.starred) } }
    pub fn rating(&self, id: &str, was: u8) -> u8 { self.lib.ratings.get(id).copied().unwrap_or(was) }
    pub fn rate(&mut self, id: &str, stars: u8) { self.lib.ratings.insert(id.to_owned(), stars); let id = id.to_owned(); self.net.edit(move |a| Msg::Done(a.rate(&id, stars))) }

    // ---- navigation ----------------------------------------------------------------------------
    pub fn page(&self) -> Page { self.stack.last().cloned().unwrap_or(Page::Home) }
    fn turn(&mut self, old: Page) {
        let page = self.page(); self.close_year();
        if self.lib.ready { self.lib.seen_pages.insert(old.clone()); }
        let seen = self.lib.seen_pages.contains(&page);
        self.lib.songs_failed.clear();
        self.moving = None;
        self.float = None;
        self.prev = (!seen && !self.m.reduce).then_some((old, self.since, self.now));
        self.since = if seen { self.now - 2.0 } else { self.now };
        self.flow += 1.6;
        if page == Page::Home { self.refresh_recent() }
    }
    pub fn root(&mut self, p: Page) { let old = self.page(); self.stage = false; if old == p { if let Some(s) = self.scrolls.get_mut(&p) { s.to = 0.0 } return } self.flying = None; self.stack = vec![p]; self.turn(old) }
    pub fn go(&mut self, p: Page, from: Option<(String, Rect)>) {
        let old = self.page(); self.stage = false; if old == p { return self.close_year() }
        self.scrolls.remove(&p); self.flying = from.as_ref().map(|f| f.0.clone());
        let id = Id::unique(("hero", &p)); match from { Some((_, r)) => self.m.put_rect(id, r), None => self.m.put_rect(id, Rect::NOTHING) }
        self.stack.push(p); self.turn(old);
    }
    pub fn back(&mut self) {
        if self.stack.len() < 2 { return }
        let old = self.stack.pop().unwrap(); let to = self.page();
        // Hand the cover back to the card it came from, in that page's scroll space.
        self.flying = None;
        if let (Page::Album(id), Some(r)) = (&old, self.hero) { let y = self.scrolls.get(&to).map_or(0.0, |s| s.y.x); self.m.put_rect(Id::unique(("card", &to, id)), r.translate(vec2(0.0, y))); self.flying = Some(id.clone()) }
        self.turn(old);
    }

    // ---- playback ------------------------------------------------------------------------------
    pub fn song(&self) -> Option<Arc<Song>> { self.queue.get(self.qi).map(|q| q.song.clone()) }
    /// Whether the current item is a radio station.
    pub fn live(&self) -> bool { self.queue.get(self.qi).is_some_and(|q| !q.song.live.is_empty()) }
    /// Where the current song is, including a pending drag and a restored queue that hasn't started yet.
    pub fn at(&self) -> f32 { self.scrub.or(self.cued).unwrap_or_else(|| self.audio.sh.pos()) }
    pub fn item(&mut self, song: &Arc<Song>) -> QItem { self.uid += 1; QItem { uid: self.uid, song: song.clone(), picked: false, dj: false } }
    /// Has the server download songs to its library, one after the other. Those it has are left out.
    pub fn keep(&mut self, v: &[Arc<Song>], name: &str) {
        let v: Vec<_> = v.iter().filter(|s| self.outside(s) && !self.coming.contains(&s.id)).cloned().collect(); if v.is_empty() { return self.note(if self.coming.is_empty() { format!("{name} is already yours :)") } else { "Already on it, it's on its way".into() }) }
        self.batch.all += v.len(); self.batch.name = name.into(); self.note(format!("On it! Bringing {name} home to your library")); for s in v { if self.coming.insert(s.id.clone()) { self.net.keep(s) } }
    }
    fn kept(&mut self, id: String, r: Res<()>) {
        if !self.coming.remove(&id) { return } match r { Ok(()) => { self.got.insert(id); } Err(e) => { self.batch.bad += 1; self.batch.why = e } } if !self.coming.is_empty() { return }
        let b = std::mem::take(&mut self.batch); let n = b.all - b.bad.min(b.all); self.note(if n == 0 { b.why } else if b.bad > 0 { format!("I got {n} of {} songs for you. {}", b.all, b.why) } else { format!("{} in your library now. Enjoy :)", if b.all == 1 { format!("{} is", b.name) } else { format!("{} are", count(b.all, "song")) }) });
        // The server lists them once it has read its folders again.
        if n > 0 { self.net.aside(|a| { std::thread::sleep(Duration::from_secs(8)); Msg::Fresh(a.all_albums().unwrap_or_default()) }) }
    }
    /// Whether the server would first have to download this song. One that has played is there from then on.
    pub fn outside(&self, s: &Song) -> bool { self.net.api.downloads_on_demand(s) && !self.got.contains(&s.id) }
    /// Whether a place in the queue may start by itself.
    pub fn ready(&self, i: usize) -> bool { let q = &self.queue[i]; q.picked || !self.outside(&q.song) }
    /// Plays a whole list from the top, or mixed. It opens with a song the library has, if there is one.
    pub fn play_list(&mut self, v: &[Arc<Song>], mix: bool) { let at = v.iter().position(|s| !self.outside(s)).unwrap_or(0); self.play_all(v, at, mix) }
    /// Plays one of the songs a search found. The others from outside the library stay out of the queue.
    pub fn play_found(&mut self, v: &[Arc<Song>], i: usize) { let v: Vec<_> = v.iter().enumerate().filter(|(k, s)| *k == i || !self.outside(s)).collect(); let at = v.iter().position(|x| x.0 == i).unwrap_or(0); let v: Vec<_> = v.into_iter().map(|x| x.1.clone()).collect(); self.play_all(&v, at, false) }
    pub fn play_all(&mut self, v: &[Arc<Song>], at: usize, mix: bool) {
        if v.is_empty() { return self.note("There's nothing to play here yet") } if self.with.hosting().is_none() { self.part_ways() } self.take_over();
        let mut q: Vec<QItem> = v.iter().map(|s| self.item(s)).collect(); let mut at = at.min(q.len() - 1);
        if mix { self.shuffle = true; let mut here: Vec<usize> = (0..q.len()).filter(|&i| !self.outside(&q[i].song)).collect(); if here.is_empty() { here = (0..q.len()).collect() } at = here[(self.rand() * here.len() as f32) as usize % here.len()] }
        if self.shuffle { let first = q.remove(at); for i in (1..q.len()).rev() { let j = (self.rand() * (i + 1) as f32) as usize % (i + 1); q.swap(i, j) } q.insert(0, first); at = 0 }
        self.queue = q; self.queue_y = Scroll::default(); self.start(at);
    }
    pub fn rand(&mut self) -> f32 { self.uid = self.uid.wrapping_add(1); let mut x = self.uid.wrapping_mul(0x9E3779B97F4A7C15) ^ self.now.to_bits(); x ^= x >> 31; x = x.wrapping_mul(0xBF58476D1CE4E5B9); x ^= x >> 29; (x % 100_000) as f32 / 100_000.0 }
    pub fn start(&mut self, i: usize) { if self.theirs() { return } self.qi = i; let Some(song) = self.song() else { return }; self.queue[i].picked = true; self.playing = true; self.nexted = None; self.cued = None; self.dj.waits = false; self.dj.rolling = false; self.audio.send(Cmd::Load { song, play: true }); self.started() }
    pub fn started(&mut self) { self.stop_note(); self.told = None; self.scrub = None; self.dirty = true; self.beat = Instant::now(); self.look_up() }
    /// The song that was on is over, for the notes and for the server.
    pub fn stop_note(&mut self) { self.jot(); if let Some((id, at)) = self.heard.take() { self.net.edit(move |a| { let _ = a.stopped(&id, at); Msg::Done(Ok(())) }) } }
    fn heard_song(&mut self, id: String) {
        let Some(song) = self.song().filter(|s| s.id == id) else { return };
        self.dj_note(&id); if outside(&id) { self.got.insert(id.clone()); } self.heard = Some((id.clone(), 0.0)); if self.cfg.diary && song.live.is_empty() { self.listen = Some(Listen::new(song.clone(), self.audio.sh.pos())) }
        // In a room the server is told about the song already, in more detail.
        if !self.with.hosting().is_some_and(|h| h.way == Some(true)) && !self.with.along().is_some_and(|a| a.shared) { self.net.edit(move |a| Msg::Done(a.playing(&id))) }
        if song.album_id.is_empty() { return }
        let album = self.album(&song.album_id).unwrap_or_else(|| Arc::new(Album {
            id: song.album_id.clone(), name: song.album.clone(), artist: song.artist.clone(),
            artist_id: song.artist_id.clone(), cover: song.cover.clone(), ..Default::default()
        }));
        self.lib.heard(album);
    }
    /// Notes the song that is ending, if enough of it was heard.
    fn jot(&mut self) { if let Some(l) = self.listen.take() { l.note(&self.net.api.server.key()) } }
    /// What depends on today's date: the year to look back on, and in January the server's totals, which this year is measured against.
    pub fn date(&mut self) {
        self.dated = Instant::now(); if !self.signed_in { return } let (now, key) = (Moment::now(), self.net.api.server.key()); self.season = now.season(); self.years = diary::years(&key, &now);
        if self.cfg.diary && diary::due(&key, &now) { self.net.aside(move |a| { if let Ok(c) = a.counts() { diary::note_totals(&key, &now, &c) } Msg::Done(Ok(())) }) }
    }
    /// Fetches the current song's lyrics: the server's own first, then lrclib.net if that is switched on
    /// and it has better timing.
    pub fn look_up(&mut self) {
        let Some(s) = self.song().filter(|s| s.live.is_empty()) else { return }; if self.lyrics.as_ref().is_some_and(|l| l.0 == s.id) { return } let web = self.cfg.online; self.sing_free = None; self.sing_y = Scroll::default();
        self.net.go(move |a| { let mut l = a.lyrics(&s.id).unwrap_or_default(); let good = sung(&l, s.secs); if web && !(good && l.rich()) && let Some(o) = a.lyrics_online(&s, &l) { l = o } else if l.synced && !good { l = l.still() } script::one_text(l.lines.iter().map(|x| x.text.as_str()), &[&s.title, &s.artist]); script::one_text(l.lines.iter().map(|x| x.means.as_str()), &[]); Msg::Lyrics(s.id.clone(), l) })
    }
    /// Switches the public lyrics library on or off, and looks the current song up again.
    pub fn go_online(&mut self, on: bool) { self.cfg.online = on; self.cfg.save(); self.lyrics = None; self.look_up() }
    pub fn next_index(&self, by_hand: bool) -> Option<usize> { after(self.qi, self.queue.len(), self.repeat, by_hand, |i| self.ready(i)) }
    pub fn next(&mut self) { if self.theirs() { return } if let Some(i) = self.next_index(true) { self.start(i) } else { self.dj_more() } }
    pub fn prev(&mut self) { if self.theirs() || self.queue.is_empty() { return } if self.at() > 4.0 && !self.live() || self.qi == 0 { self.seek(0.0) } else { let i = (0..self.qi).rev().find(|&i| self.ready(i)).unwrap_or(self.qi - 1); self.start(i) } }
    pub fn toggle(&mut self) {
        if self.hold_clips() || self.song().is_none() { return }
        // Paused here only. The others play on, and it picks up where they are by then.
        if let Some(t) = self.with.along().map(|a| a.told.clone()) { let held = self.playing; self.hold(held); if !held && let Some(t) = t.filter(|t| !t.playing) { self.note(format!("{} has paused. I'll go on when they do", t.host)) } return self.together() }
        if !self.playing && let Some(t) = self.cued { self.start(self.qi); if t > 1.0 { self.seek(t) } return }
        self.playing = !self.playing; self.audio.send(Cmd::Play(self.playing)); self.report(); if !self.playing { self.dirty = true }
    }
    pub fn seek(&mut self, t: f32) { if self.theirs() { return } let Some(s) = self.song().filter(|s| s.live.is_empty()) else { return }; let t = t.clamp(0.0, (s.secs - 0.5).max(0.0)); if self.cued.is_some() { self.cued = Some(t) } else { self.audio.send(Cmd::Seek(t)); if let Some(h) = &mut self.heard { h.1 = t } self.report() } self.media.jumped(t) }
    pub fn report(&mut self) { self.beat = Instant::now(); if self.jellyfin() && let Some((id, at)) = self.heard.clone() { let paused = !self.playing; self.net.edit(move |a| Msg::Done(a.progress(&id, at, paused))) } }
    pub fn enqueue_all(&mut self, v: &[Arc<Song>], next: bool) {
        if v.is_empty() { return self.note("There's nothing to add here yet") } let mut items: Vec<QItem> = v.iter().map(|s| self.item(s)).collect(); let n = items.len(); if n == 1 { items[0].picked = true } if self.set_aside(items.clone()) { return self.note("Got it. It's in your own queue, for when you leave the room") } let late = v.iter().filter(|s| n > 1 && self.outside(s)).count(); self.dirty = true; self.nexted = None; if self.queue.is_empty() { self.queue = items; let at = (0..n).find(|&i| self.ready(i)).unwrap_or(0); return self.start(at) }
        let at = if next { self.qi + 1 } else { (self.qi + 1..self.queue.len()).find(|&i| self.queue[i].dj).unwrap_or(self.queue.len()) }; // what someone chose comes before the DJ's songs
         self.queue.splice(at..at, items); self.note(match (n, next) { (1, true) => "Good pick. It's up next".into(), (1, false) => "Got it, it's in the queue".into(), (n, true) => format!("Good picks. {} up next", count(n, "song")), (n, false) => format!("Got it, {} added to the queue", count(n, "song")) });
        if late > 0 { self.note(format!("{} added. {late} of them aren't in your library yet, so they wait until you pick them", count(n, "song"))) }
    }
    pub fn toggle_shuffle(&mut self) {
        if self.theirs() { return }
        if self.queue.is_empty() { self.shuffle = !self.shuffle; return }
        self.shuffle = !self.shuffle; self.nexted = None; self.dirty = true; if self.shuffle { let k = self.qi + 1; for i in (k + 1..self.queue.len()).rev() { let j = k + (self.rand() * (i - k + 1) as f32) as usize % (i - k + 1); self.queue.swap(i, j) } }
        else { let now = self.queue[self.qi].uid; self.queue.sort_by_key(|q| q.uid); self.qi = self.queue.iter().position(|q| q.uid == now).unwrap_or(0) }
    }
    pub fn turn_repeat(&mut self) { if self.theirs() { return } self.repeat = match self.repeat { Repeat::Off => Repeat::All, Repeat::All => Repeat::One, Repeat::One => Repeat::Off }; self.nexted = None }
    pub fn set_volume(&mut self, v: f32) { self.cfg.volume = v.clamp(0.0, 1.0); self.audio.send(Cmd::Volume(volume(self.cfg.volume))) }
    pub fn mute(&mut self) { let v = self.cfg.volume; let n = if v > 0.01 { self.muted = v; 0.0 } else { self.muted.max(0.3) }; self.set_volume(n); self.cfg.save() }
    fn follow(&mut self) {
        if self.dirty && self.saved.elapsed().as_secs() > 2 { self.save_session(false) } let Some(s) = self.song() else { return };
        match self.sleep {
            Some(Sleep::At(t)) => { let left = t.saturating_duration_since(Instant::now()).as_secs_f32(); if left <= 0.0 { self.sleep = None; if self.sounds() { self.toggle() } self.audio.send(Cmd::Volume(volume(self.cfg.volume))); self.note("Sleep well. I've turned the music off") } else if left < 20.0 && self.sounds() { self.audio.send(Cmd::Volume(volume(self.cfg.volume) * left / 20.0)); self.ctx.request_repaint_after_secs(0.2) } }
            _ => {}
        }
        if !s.live.is_empty() || self.cued.is_some() { return } let pos = self.audio.sh.pos(); let going = !self.audio.sh.buffering.load(Relaxed); if going && let Some(h) = &mut self.heard { h.1 = pos } if let Some(l) = &mut self.listen { if self.playing && going { l.follow(pos) } else { l.rest(pos) } }
        let nx = if self.sleep == Some(Sleep::Song) { None } else { self.next_index(false).map(|i| self.queue[i].song.clone()) };
        // "Nothing" has to be said too, or a song that was already lined up would still play.
        let nid = Some(nx.as_ref().map(|s| s.id.clone()).unwrap_or_default());
        if self.playing && self.nexted != nid && (pos > 8.0 || s.secs - pos < 40.0) { self.nexted = nid; if nx.is_none() && self.sleep != Some(Sleep::Song) { self.dj_ask() } self.audio.send(Cmd::Next(nx)) }
        if self.playing && self.heard.is_some() && self.told.is_none() && s.secs > 20.0 && pos > (s.secs * 0.5).min(240.0) { self.told = Some(s.id.clone()); let id = s.id.clone(); self.net.edit(move |a| Msg::Done(a.played(&id))) }
        if self.playing && self.beat.elapsed().as_secs() >= 10 { self.report() }
    }
    /// Listens to the desktop's media controls and keeps them up to date.
    fn desk(&mut self) {
        if let Some(t) = self.cued { self.audio.sh.park(t) }
        while let Ok(a) = self.asks.try_recv() {
            match a {
                Ask::Raise => self.raise(), Ask::Lost => if self.away && !self.cfg.linger { self.raise() }, Ask::Quit => self.quit(),
                // A year that brings its own music turns its pages instead.
                Ask::Next if self.clips() => self.leaf(1), Ask::Prev if self.clips() => self.leaf(-1), Ask::Stop if self.clips() => if self.sounds() { self.toggle() }, Ask::Skip(_) if self.clips() => {}
                Ask::Play => if !self.sounds() { self.toggle() }, Ask::Pause => if self.sounds() { self.toggle() }, Ask::Toggle => self.toggle(), Ask::Stop => { if self.playing { self.toggle() } if self.with.along().is_none() { self.seek(0.0) } } Ask::Next => self.next(), Ask::Prev => self.prev(),
                Ask::Skip(d) => { let t = self.at() + d; if self.song().is_some_and(|s| s.live.is_empty() && t >= s.secs) { self.next() } else { self.seek(t) } } Ask::Goto(u, t) => if self.queue.get(self.qi).is_some_and(|q| q.uid == u && t >= 0.0 && t <= q.song.secs) { self.seek(t) },
                Ask::Volume(v) => { self.set_volume(v); self.cfg.save() } Ask::Shuffle(on) => if on != self.shuffle { self.toggle_shuffle() }, Ask::Loop(r) => if !self.theirs() { self.repeat = r; self.nexted = None }
            }
        }
        let mut n = Now { shuffle: self.shuffle, repeat: self.repeat, volume: self.cfg.volume, playing: self.playing, ..Default::default() };
        let q = self.sounding().map(|(s, _, uid)| (QItem { uid, song: s, picked: false, dj: false }, true)).or_else(|| self.queue.get(self.qi).filter(|_| !self.welcome || self.signed_in).map(|q| (q.clone(), false)));
        if let Some((q, clip)) = &q {
            let s = &q.song; let art = self.art(s); let air = self.on_air.as_ref().filter(|a| a.0 == s.id && !a.1.is_empty()); n.uid = q.uid; n.secs = if s.live.is_empty() { s.secs } else { 0.0 }; n.track = s.track; n.next = *clip || self.next_index(true).is_some(); n.prev = true; n.album = s.album.clone(); if *clip { n.playing = true; n.secs = 0.0 }
            if !art.is_empty() {
                let key = self.net.api.server.key();
                let mut at = [Size::M, Size::L, Size::S].map(|s| store::cover_path(&key, &art, s.px())).into_iter(); n.art = at.by_ref().take(2).find(|f| f.exists());
                // The small one is meant for lists, but better than nothing until a larger one is there.
                self.covers.keep(&art, n.art.is_some()); if n.art.is_none() { n.art = at.last().filter(|f| f.exists()) }
            }
            // Stations send "Artist - Title" as one string.
            (n.title, n.artist) = match air { Some((_, t)) => { n.album = s.title.clone(); t.split_once(" - ").map_or_else(|| (t.clone(), s.title.clone()), |(a, t)| (t.trim().to_owned(), a.trim().to_owned())) } None => (s.title.clone(), s.artist.clone()) };
        }
        let title = if n.uid > 0 && n.playing { format!("{} by {}", n.title, n.artist) } else { "Nyckel".into() }; if title != self.title { self.title = title.clone(); self.ctx.send_viewport_cmd(ViewportCommand::Title(title)) } let dark = match self.cfg.tone { Tone::Dark => Some(true), Tone::Light => Some(false), Tone::System => None }; let wave = q.as_ref().and_then(|(q, _)| self.peaks.get(&q.song.id)).map(|p| p.0.clone()); self.tray.update(&n, dark, wave);
        // The songs of a year that is being looked back on aren't what someone is listening to.
        let now = q.filter(|(_, clip)| !clip && n.playing && self.cfg.discord).map(|(q, _)| {
            let s = q.song; let radio = !s.live.is_empty(); let a = if radio { None } else { self.album(&s.album_id) }; let still = radio || self.cued.is_some() || self.audio.sh.buffering.load(Relaxed);
            Playing { title: n.title.clone(), artist: if radio && n.title == s.title { String::new() } else { n.artist.clone() }, album: n.album.clone(), album_artist: a.as_ref().map_or(String::new(), |a| a.artist.clone()), mbid: a.map_or(String::new(), |a| a.mbid.clone()), radio, party: self.with.party(), began: if still { 0 } else { discord::began(self.audio.sh.pos()) }, secs: s.secs }
        });
        self.discord.update(self.cfg.discord, now); self.media.update(n);
    }

    // ---- frame ---------------------------------------------------------------------------------
    pub fn layer(&self, ui: &Ui, a: f32) -> Painter { let mut p = ui.painter().with_clip_rect(self.win); p.multiply_opacity(a.clamp(0.0, 1.0)); p }
    /// Smooth scrolling with a soft bump at the ends. Returns the current offset.
    pub fn scroll(&mut self, ui: &Ui, page: &Page, r: Rect, content: f32, live: bool) -> f32 {
        let (dt, now, reduce) = (self.dt, self.now, self.m.reduce); let s = self.scrolls.entry(page.clone()).or_default(); s.max = (content - r.height()).max(0.0);
        if live { wheel(ui, r, s, now); leaf_through(ui, r, s, now) } s.to = s.to.clamp(0.0, s.max); if reduce { s.y = Spring::at(s.to) } else if s.y.step(s.to, Spec { k: 260.0, c: 32.0 }, dt) { self.m.moving = true } s.y.x
    }
    pub fn scrollbar(&mut self, ui: &Ui, page: &Page, v: &View) {
        let Some(s) = self.scrolls.get(page) else { return }; if s.max < 2.0 || !v.live { return } let (y, max, seen) = (s.y.x, s.max, s.seen); let id = Id::unique(("bar", page));
        let tr = Rect::from_min_max(pos2(self.win.right() - 14.0, self.win.top() + 90.0), pos2(self.win.right() - 4.0, self.win.bottom() - 120.0)); let h = (tr.height() * v.r.height() / (max + v.r.height())).max(40.0);
        let hit = sense(ui, id, tr, true, TOUCH); let on = self.m.flag(id, hit.over || self.now - seen < 0.9, SNAP); let w = self.m.to(id.with("w"), if hit.over { 7.0 } else { 4.0 }, SNAP);
        if self.now - seen < 1.0 { self.ctx.request_repaint_after_secs(0.3) }
        if hit.down && let Some(a) = hit.at { let s = self.scrolls.get_mut(page).unwrap(); s.to = ((a.y - tr.top() - h * 0.5) / (tr.height() - h)).clamp(0.0, 1.0) * max }
        let t = Rect::from_min_size(pos2(tr.right() - w, tr.top() + (tr.height() - h) * (y / max).clamp(0.0, 1.0)), vec2(w, h)); v.p.rect_filled(t, round(w * 0.5), alpha(self.th.text, 0.34 * on));
    }
    /// Scrolls just enough to bring a focused control clear of the edges and the player.
    pub fn reveal(&mut self, page: &Page, h: &Hit, r: Rect) { if !h.gained || h.over { return } let (top, low) = (100.0, self.win.bottom() - 150.0); if let Some(s) = self.scrolls.get_mut(page) { let by = if r.top() < top { r.top() - top } else if r.bottom() > low { (r.bottom() - low).min(r.top() - top) } else { return }; s.to = (s.y.x + by).clamp(0.0, s.max) } }
    /// Whether something modal is open, so what is underneath takes no input.
    pub fn covered(&self) -> bool { self.search.open || self.menu.is_some() || self.sheet.is_some() }
    /// The size a cover needs to be sharp at this width.
    pub fn fine(&self, wide: f32) -> Size { Size::fit(wide * self.ctx.pixels_per_point()) }
    pub fn cover(&mut self, p: &Painter, id: &str, slab: Slab, want: Size, a: f32) {
        if id.is_empty() { let mut q = p.clone(); q.multiply_opacity(a); let th = self.th; mould(&q, &th, slab.rect, slab.radius, -0.9, (slab.rect.width() * 0.04).clamp(2.0, 9.0)); icon(&q, slab.rect.center(), if self.live() { ic::RADIO } else { ic::MUSIC_NOTE }, slab.rect.width() * 0.34, th.text3); return }
        let t = self.covers.get(id, want); let age = t.map_or(0.0, |t| (t.1 / 0.35).min(1.0)); if t.is_some() && age < 1.0 { self.m.moving = true }
        if age < 1.0 { slab.paint(p, None, alpha(self.th.shade, 0.35 * a)) } if let Some((tex, _)) = t { slab.paint(p, Some(tex), Color32::from_white_alpha((a.clamp(0.0, 1.0) * ease_out(age) * 255.0) as u8)) }
    }
    fn focus(&self) -> Option<String> {
        if self.stage && let Some(s) = self.song() { return Some(self.art(&s)) }
        match self.page() {
            Page::Album(id) => return self.album(&id).map(|a| a.cover.clone()),
            Page::Artist(id) => return self.albums_by(&id).next().map(|a| a.cover.clone()), Page::Genre(g) => if let Some(c) = self.lib.genre_art.get(&g) { return Some(c.clone()) },
            Page::Home => { let i = self.reel_to.round().max(0.0) as usize; if let Some(a) = self.lib.newest.get(i).and_then(|a| self.album(a)) { return Some(a.cover.clone()) } }
            _ => {}
        }
        self.song().map(|s| self.art(&s))
    }
    fn keys(&mut self, ui: &Ui) {
        let typing = ui.ctx().text_edit_focused(); let focused = ui.memory(|m| m.focused().is_some());
        let (mut k, mut esc, mut set) = (false, false, false); ui.input_mut(|i| { k = i.consume_key(Modifiers::COMMAND, Key::K) || i.consume_key(Modifiers::COMMAND, Key::F); set = i.consume_key(Modifiers::COMMAND, Key::Comma); esc = i.key_pressed(Key::Escape) });
        if k && self.sheet.is_none() { if self.search.open { self.search.open = false } else { self.open_search() } } if set && !self.covered() { self.root(Page::Settings) }
        if esc { if self.close_menu() || self.close_sheet() {} else if self.search.open { self.search.open = false } else if self.queue_open { self.queue_open = false } else if self.stage && self.sing { self.sing = false } else if self.stage { self.stage = false } else { self.back() } }
        if typing || self.covered() { return }
        let key = |k| ui.input(|i| i.key_pressed(k) && !i.modifiers.any()); let side = |k| ui.input(|i| i.key_pressed(k) && i.modifiers.command); let pos = self.at();
        if key(Key::Space) && !focused { self.toggle() } if side(Key::ArrowRight) { self.next() } if side(Key::ArrowLeft) { self.prev() } if key(Key::Backspace) { self.back() } let v = side(Key::ArrowUp) as i32 - side(Key::ArrowDown) as i32; if v != 0 { self.set_volume(self.cfg.volume + v as f32 * 0.05); self.cfg.save() }
        if key(Key::F) && self.song().is_some() { self.stage = !self.stage; self.stage_at = self.now } if key(Key::W) && self.song().is_some_and(|s| s.live.is_empty()) { self.sing = !(self.stage && self.sing); if self.sing && !self.stage { self.stage = true; self.stage_at = self.now } } if key(Key::Q) { self.queue_open = !self.queue_open } if key(Key::L) && let Some(s) = self.song() { self.star(&s) } if key(Key::S) && !self.theirs() { self.toggle_shuffle(); self.note(if self.shuffle { "Shuffle is on. Let's be surprised" } else { "Shuffle is off. Back in order" }) } if key(Key::R) && !self.theirs() { self.turn_repeat(); self.note(match self.repeat { Repeat::Off => "Repeat is off", Repeat::All => "Repeating the queue", Repeat::One => "This one again? Good choice :)" }) } if key(Key::M) { self.mute() } if key(Key::T) { self.open_together() }
        if !focused { let step = key(Key::ArrowRight) as i32 - key(Key::ArrowLeft) as i32; if step != 0 { if self.page() == Page::Home && !self.stage { self.reel_to = (self.reel_to + step as f32).clamp(0.0, self.lib.newest.len().saturating_sub(1) as f32) } else if self.song().is_some() { self.seek((pos + step as f32 * 5.0).max(0.0)) } } }
        for (k, p) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7].into_iter().zip(self.places()) { if key(k) { self.root(p.2) } }
    }
    /// The pages on the dock, in order.
    pub fn places(&self) -> Vec<(&'static str, &'static str, Page)> { let mut v = vec![(ic::HOUSE, "Home", Page::Home), (ic::VINYL_RECORD, "Albums", Page::Albums), (ic::MICROPHONE_STAGE, "Artists", Page::Artists), (ic::MUSIC_NOTES, "Songs", Page::Songs), (ic::PIANO_KEYS, "Genres", Page::Genres), (ic::PLAYLIST, "Playlists", Page::Playlists)]; if self.has_radio() { v.push((ic::RADIO, "Radio", Page::Radio)) } v }
    /// The name of whichever icon button the pointer has rested on.
    fn tip_ui(&mut self, ui: &Ui) {
        let Some(t) = ui.data(|d| d.get_temp::<Tip>(Id::unique("tip"))) else { return }; let on = self.now - t.seen < 0.05 && self.now - t.since > 0.55 && self.menu.is_none(); let a = self.m.flag(Id::unique("tip-a"), on, SNAP).clamp(0.0, 1.0); if a < 0.02 || self.now - t.seen > 0.6 { return }
        let p = self.layer(ui, a); let th = self.th; let g = layout(&p, &t.s, 13.5, 540.0, th.text, 260.0, 1); let s = g.size() + vec2(26.0, 14.0); let above = t.r.top() - s.y - 10.0; let c = pos2(t.r.center().x.clamp(self.win.left() + s.x * 0.5 + 10.0, self.win.right() - s.x * 0.5 - 10.0), if above > 8.0 { above + s.y * 0.5 } else { t.r.bottom() + 10.0 + s.y * 0.5 }); let b = Rect::from_center_size(c, s); sheet(&p, &th, b, 16.0, 6.0); p.galley(b.center() - g.size() * 0.5, g, th.text);
    }
}

/// Perceptual volume: the slider feels even instead of doing nothing until the last bit.
fn volume(v: f32) -> f32 { v.powf(2.2) }

pub fn wheel(ui: &Ui, r: Rect, s: &mut Scroll, now: f64) {
    if !ui.input(|i| i.pointer.hover_pos().is_some_and(|p| r.contains(p))) { return }
    let evs: Vec<_> = ui.input(|i| i.events.iter().filter_map(|e| match e { Event::MouseWheel { unit, delta, modifiers, .. } if !modifiers.command && !modifiers.shift => Some((*unit, delta.y)), _ => None }).collect());
    for (u, d) in evs {
        if d == 0.0 { continue } s.seen = now;
        // Notched wheels glide to a target; touchpads already send smooth pixels, so follow them 1:1.
        let px = match u { MouseWheelUnit::Line => d * 104.0, MouseWheelUnit::Page => d * r.height(), MouseWheelUnit::Point => d }; let want = s.to - px;
        if want < 0.0 || want > s.max { s.y.v -= px.clamp(-60.0, 60.0) * 5.0 } else if u == MouseWheelUnit::Point { s.y.x -= px } s.to = want.clamp(0.0, s.max);
    }
}

/// Page Up and Down, Home and End.
fn leaf_through(ui: &Ui, r: Rect, s: &mut Scroll, now: f64) {
    if ui.ctx().text_edit_focused() { return }
    let to = ui.input(|i| { let hit = |k| i.key_pressed(k) && !i.modifiers.any(); let step = r.height() * 0.8; if hit(Key::PageDown) { Some(s.to + step) } else if hit(Key::PageUp) { Some(s.to - step) } else if hit(Key::Home) { Some(0.0) } else if hit(Key::End) { Some(s.max) } else { None } });
    if let Some(y) = to { s.to = y; s.seen = now }
}

impl eframe::App for App {
    fn clear_color(&self, _: &Visuals) -> [f32; 4] { [0.05, 0.05, 0.06, 1.0] }
    fn persist_egui_memory(&self) -> bool { false }
    fn raw_input_hook(&mut self, _: &Context, raw: &mut RawInput) { if let Some(t) = &mut raw.time { *t += self.base } raw.max_texture_side = Some(self.letters.side(raw.max_texture_side, self.ctx.pixels_per_point(), self.now)); #[cfg(feature = "capture")] self.feed(raw) }

    /// Runs before every frame, and keeps running while the window is hidden, so the queue moves on and
    /// media keys work with the window minimised or closed to the tray.
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) { self.work(ctx) }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let (now, dt, focused) = ui.input(|i| (i.time, i.stable_dt, i.focused)); self.now = now; self.dt = dt.min(0.05); self.win = ui.ctx().viewport_rect(); ui.set_clip_rect(self.win);
        self.m.begin(now, self.dt); self.covers.begin(now); self.audio.sh.clock.store((now as f32).to_bits(), Relaxed); check_reader(ui); if self.look.is_some() { self.year_keys(ui) } else if !self.welcome { self.keys(ui) }

        // Colour: ease toward the palette of whatever is in focus.
        let goal = if self.welcome { Some(Palette::onboarding(self.login.step as usize)) } else if self.look.is_some() { self.year_colours() } else { self.focus().and_then(|c| self.covers.palette(&c)) }; if let Some(g) = goal { let k = if self.m.reduce { 1.0 } else { 1.0 - (-self.dt * 4.2).exp() }; if self.pal.approach(&g, k) { self.m.moving = true } }
        let dark = match self.cfg.tone { Tone::Dark => true, Tone::Light => false, Tone::System => self.sky.dark(ui.ctx()) };
        let dk = self.m.flag(Id::unique("dark"), dark, SOFT); self.th = Theme::new(&self.pal, dk);

        // The field drifts while music plays, swirls a little on navigation and under the pointer.
        let sounds = self.sounds(); let audible = self.spec.update(&self.audio.sh, sounds && focused, self.dt); let calm = self.m.reduce;
        self.flow = mix(self.flow, if sounds && !calm { 0.55 + self.spec.bass * 0.9 } else { 0.0 }, 1.0 - (-self.dt * 1.8).exp()); let was = self.mouse;
        if let Some(q) = ui.input(|i| i.pointer.hover_pos()) { let (x, y) = (q.x / self.win.width(), 1.0 - q.y / self.win.height()); let d = [(x - was[0]).clamp(-0.1, 0.1), (y - was[1]).clamp(-0.1, 0.1)]; let g = if calm { 0.0 } else { 1.0 }; self.mouse = [x, y, was[2] + d[0] * 0.55 * g, was[3] + d[1] * 0.55 * g] }
        let e = (-self.dt * 2.6).exp(); self.mouse[2] = (self.mouse[2] * e).clamp(-0.22, 0.22); self.mouse[3] = (self.mouse[3] * e).clamp(-0.22, 0.22); let stirred = self.mouse[2].hypot(self.mouse[3]) > 0.002 || (self.flow > 0.02 && !sounds); if stirred { self.m.moving = true }
        let sid = Id::unique("stage"); let st = self.m.flag(sid, self.stage && self.signed_in && self.song().is_some(), FLOW).clamp(0.0, 1.0); let t = self.m.now as f32 * 0.0 + self.drift(); let cols: [Lab; 4] = std::array::from_fn(|i| self.th.bg[i].mix(self.th.stage[i], st));
        let p = ui.painter().with_clip_rect(self.win); gl::field(&p, Field { cols, time: t, energy: if calm { 0.0 } else { self.spec.bass * mix(0.5, 1.0, st) }, mouse: self.mouse });

        if self.welcome {
            if self.sheet.is_some() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) { self.close_sheet(); }
            hush(self.sheet.is_some());
            self.welcome_ui(ui);
            hush(false);
            self.sheet_ui(ui);
        } else if self.look.is_some() {
            let (menu, sheet) = (self.menu.is_some(), self.sheet.is_some()); hush(menu || sheet); self.year_ui(ui); hush(menu); self.sheet_ui(ui); hush(false); self.menu_ui(ui); self.tip_ui(ui)
        } else {
            // Whatever is covered by something else keeps quiet for screen readers.
            let (menu, sheet, over) = (self.menu.is_some(), self.sheet.is_some(), self.covered()); hush(over || self.stage); self.pages_ui(ui, st); self.dock_ui(ui, st); self.queue_ui(ui); hush(over); self.player_ui(ui, st); if self.stage { self.queue_panel(ui) }
            hush(menu || sheet); self.search_ui(ui); hush(menu); self.sheet_ui(ui); hush(false); self.menu_ui(ui); self.tip_ui(ui)
        } self.heed(); self.notice_ui(ui); self.toast_ui(ui);
        if self.prev.as_ref().is_some_and(|q| now - q.2 > 0.25) { self.prev = None }
        // Last, because it borrows the surface everything else is drawn from.
        if let Some((year, o)) = self.poster.take() { let p = ui.painter().with_clip_rect(self.win); self.develop(&p, year, *o) }

        self.letters.full = ui.ctx().fonts(|f| f.font_atlas_fill_ratio());
        #[cfg(feature = "capture")] { let p = ui.painter().with_clip_rect(self.win); self.cap.finish(&p); ui.ctx().request_repaint(); }
        // Draw continuously only while something moves. Ambient drift runs at 30 fps, and an idle,
        // paused or unfocused window doesn't draw at all (bar a slow tick for the clock).
        if self.m.moving || self.prev.is_some() { ui.ctx().request_repaint() } else if sounds && focused || audible { ui.ctx().request_repaint_after_secs(if self.stage { 1.0 / 60.0 } else { 1.0 / 30.0 }) } else if sounds { ui.ctx().request_repaint_after_secs(1.0) }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) { if !self.gone() { self.end() } }
}
impl App { fn drift(&mut self) -> f32 { let id = Id::unique("drift"); let x = self.ctx.data_mut(|d| { let t = d.get_temp_mut_or(id, 7.0f32); *t += self.dt * self.flow; *t }); x } }

#[cfg(test)]
mod tests {
    use super::*;
    fn album(id: &str, name: &str, artist: &str) -> Arc<Album> { Arc::new(Album { id: id.into(), name: name.into(), artist: artist.into(), ..Default::default() }) }
    fn library(v: &[Arc<Album>], recent: &[&str]) -> Lib { Lib { albums: v.to_vec(), by_id: v.iter().enumerate().map(|(i, a)| (a.id.clone(), i)).collect(), recent: recent.iter().map(|s| s.to_string()).collect(), ..Default::default() } }
    fn shown(l: &Lib) -> Vec<String> { l.recently_played().iter().map(|a| a.id.clone()).collect() }

    #[test]
    fn only_songs_that_are_here_follow_by_themselves() {
        use Repeat::*; let here = [true, false, false, true, false]; let next = |i, r, hand| after(i, 5, r, hand, |k| here[k]);
        assert_eq!((next(0, Off, false), next(0, Off, true)), (Some(3), Some(3)), "two that would have to be downloaded are passed over");
        assert_eq!((next(3, Off, false), next(3, Off, true)), (None, Some(4)), "the music stops, unless asked to go on");
        assert_eq!((next(3, All, false), next(4, All, false), next(0, One, false), next(0, One, true)), (Some(0), Some(0), Some(0), Some(3)));
        let none = |i, r, hand| after(i, 3, r, hand, |_| false); assert_eq!((none(0, Off, false), none(0, All, false), none(0, Off, true), none(2, All, true), none(2, Off, true)), (None, None, Some(1), Some(0), None));
        let all = |i, r, hand| after(i, 3, r, hand, |_| true); assert_eq!((all(0, Off, false), all(2, Off, false), all(2, All, false), all(1, One, false), all(2, One, true)), (Some(1), None, Some(0), Some(1), Some(0))); assert_eq!(after(0, 0, All, true, |_| true), None);
    }
    #[test]
    fn playing_an_album_again_moves_it_to_the_front() {
        let mut l = library(&[album("a", "Americana", "The Offspring"), album("q", "?", "XXXTENTACION"), album("y", "2093", "Yeat")], &["y", "q", "a"]);
        l.heard(l.album("a").unwrap()); assert_eq!(shown(&l), ["a", "y", "q"]);
        l.heard(l.album("q").unwrap()); assert_eq!(shown(&l), ["q", "a", "y"]);
        l.heard(l.album("a").unwrap()); assert_eq!(shown(&l), ["a", "q", "y"]);
    }
    #[test]
    fn an_outside_copy_counts_as_the_library_album() {
        let mut l = library(&[album("a", "Americana", "The Offspring"), album("q", "?", "XXXTENTACION"), album("y", "2093", "Yeat")], &["a", "q", "y"]);
        l.heard(album("ext-deezer-album-1", "?", "XXXTENTACION, Joey Bada$$")); l.heard(album("ext-deezer-album-2", "americana", "the offspring"));
        assert_eq!(shown(&l), ["a", "q", "y"]);
        // An album that isn't in the library keeps its card, once, whoever is featured on the song.
        l.heard(album("ext-deezer-album-3", "That Go!", "Young Thug, Meek Mill")); l.heard(album("ext-qobuz-album-9", "That Go!", "Young Thug"));
        assert_eq!(shown(&l), ["ext-qobuz-album-9", "a", "q", "y"]);
    }
    #[test]
    fn a_downloaded_album_replaces_its_outside_copy() {
        let mut l = library(&[album("y", "2093", "Yeat")], &["y"]); l.heard(album("ext-deezer-album-2", "Americana", "The Offspring")); l.heard(l.album("y").unwrap());
        assert_eq!(shown(&l), ["y", "ext-deezer-album-2"]);
        let here = std::mem::take(&mut l.recent_here); let mut l = Lib { recent_here: here, ..library(&[album("y", "2093", "Yeat"), album("a", "Americana", "The Offspring")], &["a", "y"]) }; l.settle_recent();
        assert_eq!(shown(&l), ["y", "a"]);
    }
    #[test]
    fn albums_that_only_share_a_name_stay_apart() {
        let mut l = library(&[album("blue", "Weezer", "Weezer"), album("green", "Weezer", "Weezer"), album("hits", "Greatest Hits", "Queen")], &[]);
        l.heard(l.album("blue").unwrap()); l.heard(l.album("green").unwrap()); assert_eq!(shown(&l), ["green", "blue"]);
        l.heard(l.album("hits").unwrap()); l.heard(album("ext-deezer-album-4", "Greatest Hits", "Queen Latifah")); assert_eq!(shown(&l), ["ext-deezer-album-4", "hits", "green", "blue"]);
    }
}
