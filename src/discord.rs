//! Rich Presence: tells the Discord app on this computer what is playing, for one's profile there. All of it is off
//! until someone turns it on, and nothing is looked up unless Discord is open.
//!
//! Discord shows a picture by its web address. The address of a cover on one's own server holds the sign-in, so covers
//! come from the Cover Art Archive instead, by way of ListenBrainz and MusicBrainz. All three are free, public and run by
//! non-profits.
use crate::{find::{core, fold, made_by}, store};
use crossbeam_channel::{Receiver, Sender, after, never, select, unbounded};
use serde_json::{Value, json};
use std::{collections::HashMap, io::{self, Read, Write}, sync::{Arc, Mutex}, time::{Duration, Instant, SystemTime}};

/// What Nyckel is called at Discord. It's public: every copy of a program sends the same one.
const ID: &str = "1585245596715843646";
const ICON: &str = "https://raw.githubusercontent.com/luxenux/nyckel/main/assets/icons/512.png";
/// MusicBrainz asks programs to say who they are and where to find their makers.
const AGENT: &str = concat!("Nyckel/", env!("CARGO_PKG_VERSION"), " ( https://github.com/luxenux/nyckel )");
/// Discord takes five changes in twenty seconds.
const GAP: Duration = Duration::from_millis(4200);
/// Long enough for someone skipping through songs to arrive at one.
const SETTLE: Duration = Duration::from_millis(500);
const WAIT: Duration = Duration::from_millis(2500);
/// MusicBrainz is often too busy for everyone at once. It pays to come back, and a song leaves time for that.
const PATIENCE: Duration = Duration::from_secs(6);
const TRIES: u8 = 15;
const AGAIN: Duration = Duration::from_secs(15);
/// How often it is said again, which is also how a Discord that was closed gets noticed.
const BEAT: Duration = Duration::from_secs(30);

fn id() -> String { std::env::var("NYCKEL_DISCORD_ID").ok().filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).unwrap_or_else(|| ID.into()) }
/// Whether this copy has a name at Discord at all.
pub fn known() -> bool { !id().is_empty() }

/// What is playing. `began` is when the song would have started had it played straight through, in milliseconds, and 0
/// while there is nothing to count: radio, or a song that is still loading. `mbid` is the album's MusicBrainz number. `party` is
/// the room it plays in: its name, how many are there, and the invitation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playing { pub title: String, pub artist: String, pub album: String, pub album_artist: String, pub mbid: String, pub radio: bool, pub began: i64, pub secs: f32, pub party: Option<(String, usize, String)> }
impl Playing {
    /// Whether saying `o` after this would change nothing anyone can see.
    fn like(&self, o: &Playing) -> bool { (self.began == 0) == (o.began == 0) && (self.began - o.began).abs() < 1500 && Playing { began: 0, ..self.clone() } == Playing { began: 0, ..o.clone() } }
}
/// The start of a song that is `pos` seconds in.
pub fn began(pos: f32) -> i64 { SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64) - (pos * 1000.0) as i64 }

/// How things stand with Discord. `Open` says as whom, `Relay` that only a go-between answers, and `Unliked` why a song isn't shown.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Link { Off, #[default] Closed, Open(String), Relay, Refused, Unliked(String) }

/// `joins` has the invitations that were accepted in Discord.
pub struct Discord { tx: Option<Sender<Option<Playing>>>, last: Option<Playing>, link: Arc<Mutex<Link>>, ctx: egui::Context, pub joins: Receiver<String>, join: Sender<String> }
impl Discord {
    pub fn new(ctx: egui::Context) -> Discord { let (join, joins) = unbounded(); Discord { tx: None, last: None, link: Arc::default(), ctx, joins, join } }
    pub fn link(&self) -> Link { if self.tx.is_none() { Link::Off } else { self.link.lock().unwrap().clone() } }
    pub fn update(&mut self, on: bool, now: Option<Playing>) {
        // Letting go of the line ends the thread, and Discord takes the song down when its end closes.
        if !on || !known() { self.tx = None; self.last = None; return }
        let fresh = self.tx.is_none(); let tx = self.tx.get_or_insert_with(|| {
            let (tx, rx) = unbounded(); let (link, ctx) = (Arc::<Mutex<Link>>::default(), self.ctx.clone()); self.link = link.clone();
            let (join, wake) = (self.join.clone(), self.ctx.clone()); let join = move |s| { let _ = join.send(s); wake.request_repaint() }; let say = move |l: Link| { let mut was = link.lock().unwrap(); if *was != l { *was = l; ctx.request_repaint() } };
            std::thread::Builder::new().name("discord".into()).spawn(move || serve(rx, say, join, connect, id())).expect("spawn discord thread"); tx
        });
        let same = match (&self.last, &now) { (Some(a), Some(b)) => a.like(b), (None, None) => true, _ => false }; if same && !fresh { return }
        self.last = now.clone(); let _ = tx.send(now);
    }
}

// ---- the line to Discord --------------------------------------------------------------------------------------

/// `waiting` is whether there is something to read, or nobody left to write to.
trait Wire: Read + Write + Send { fn waiting(&mut self) -> bool; }
#[cfg(unix)]
fn readable(s: &impl std::os::fd::AsRawFd) -> bool { let mut p = libc::pollfd { fd: s.as_raw_fd(), events: libc::POLLIN, revents: 0 }; unsafe { libc::poll(&mut p, 1, 0) > 0 } }
#[cfg(unix)]
impl Wire for std::os::unix::net::UnixStream { fn waiting(&mut self) -> bool { readable(self) } }
#[cfg(windows)]
impl Wire for std::fs::File {
    fn waiting(&mut self) -> bool {
        use std::os::windows::io::{AsRawHandle, RawHandle}; use std::ffi::c_void;
        #[link(name = "kernel32")]
        unsafe extern "system" { fn PeekNamedPipe(h: RawHandle, buf: *mut c_void, size: u32, read: *mut u32, there: *mut u32, left: *mut u32) -> i32; }
        let mut n = 0; let none: *mut u32 = std::ptr::null_mut(); unsafe { PeekNamedPipe(self.as_raw_handle(), none.cast(), 0, none, &mut n, none) == 0 || n > 0 }
    }
}
type Line = Box<dyn Wire>;

/// The Discord app listens on this computer only: on a pipe on Windows, on a socket elsewhere. There can be several, and
/// the first may be a go-between that leads nowhere, so all of them are told. This gives those not in `open` yet.
#[cfg(windows)]
fn connect(open: &[String]) -> Vec<(String, Line)> { (0..10).map(|n| format!(r"\\.\pipe\discord-ipc-{n}")).filter(|p| !open.contains(p)).filter_map(|p| { let f = std::fs::OpenOptions::new().read(true).write(true).open(&p).ok()?; Some((p, Box::new(f) as Line)) }).collect() }
#[cfg(unix)]
fn connect(open: &[String]) -> Vec<(String, Line)> { connect_in(&["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].iter().find_map(|k| std::env::var_os(k).filter(|v| !v.is_empty())).map_or_else(|| "/tmp".into(), std::path::PathBuf::from), open) }
#[cfg(unix)]
fn connect_in(dir: &std::path::Path, open: &[String]) -> Vec<(String, Line)> {
    // Flatpak and Snap keep it in a folder of their own.
    const ROOMS: [&str; 14] = ["", "app/com.discordapp.Discord", "app/com.discordapp.DiscordCanary", "app/com.discordapp.DiscordPTB", "app/dev.vencord.Vesktop", "app/io.github.equicord.equibop", "app/app.legcord.Legcord", ".flatpak/com.discordapp.Discord/xdg-run", ".flatpak/dev.vencord.Vesktop/xdg-run", ".flatpak/io.github.equicord.equibop/xdg-run", ".flatpak/app.legcord.Legcord/xdg-run", "snap.discord", "snap.discord-canary", "snap.discord-ptb"];
    // Some people have a link in one place that leads to the other. It is only followed to tell them apart: a socket's
    // path may be no longer than about 100 letters, and the real one can be longer than the one that leads there.
    let mut seen = open.to_vec(); let mut all: Vec<(String, Line)> = vec![];
    for (r, n) in ROOMS.iter().flat_map(|r| (0..10).map(move |n| (r, n))) {
        let p = dir.join(r).join(format!("discord-ipc-{n}")); let Ok(real) = std::fs::canonicalize(&p) else { continue }; let at = real.to_string_lossy().into_owned(); if seen.contains(&at) { continue } let Ok(s) = std::os::unix::net::UnixStream::connect(&p) else { continue };
        let _ = (s.set_read_timeout(Some(Duration::from_secs(8))), s.set_write_timeout(Some(Duration::from_secs(8)))); seen.push(at.clone()); all.push((at, Box::new(s)))
    } all
}

fn put(w: &mut Line, op: u32, v: &[u8]) -> io::Result<()> { let mut b = op.to_le_bytes().to_vec(); b.extend((v.len() as u32).to_le_bytes()); b.extend(v); w.write_all(&b)?; w.flush() }
fn take(w: &mut Line) -> io::Result<(u32, Vec<u8>)> {
    let mut h = [0; 8]; w.read_exact(&mut h)?; let n = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]); if n(4) > 1 << 20 { return Err(io::ErrorKind::InvalidData.into()) }
    let mut b = vec![0; n(4) as usize]; w.read_exact(&mut b)?; Ok((n(0), b))
}
/// The next answer that isn't Discord checking whether anyone is there. An error of kind `ConnectionRefused` means it won't have us.
fn answer(w: &mut Line) -> io::Result<Value> {
    loop { match take(w)? { (1, b) => return serde_json::from_slice(&b).map_err(Into::into), (2, b) => return Err(if serde_json::from_slice::<Value>(&b).is_ok_and(|v| v["code"] == 4000) { io::ErrorKind::ConnectionRefused } else { io::ErrorKind::ConnectionAborted }.into()), (3, b) => put(w, 4, &b)?, _ => {} } }
}
/// Introduces Nyckel, and gives the name of who is signed in there. arRPC, which passes songs on to other Discord apps, names itself.
fn greet(w: &mut Line, id: &str) -> io::Result<String> { put(w, 0, json!({ "v": 1, "client_id": id }).to_string().as_bytes())?; let v = answer(w)?; let u = &v["data"]["user"]; Ok(u["username"].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(40).collect()) }
/// Shows an activity, or takes it down if it's null. If Discord doesn't like it, this gives the reason.
fn show(w: &mut Line, v: &Value, nonce: u64, asks: &mut Vec<String>) -> io::Result<Option<String>> {
    let nonce = nonce.to_string(); put(w, 1, json!({ "cmd": "SET_ACTIVITY", "args": { "pid": std::process::id(), "activity": v }, "nonce": nonce }).to_string().as_bytes())?;
    loop { let a = answer(w)?; asks.extend(asked(&a)); if a["nonce"] == nonce.as_str() { return Ok((a["evt"] == "ERROR").then(|| a["data"]["message"].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(120).collect())) } }
}

/// Asks to be told when someone here accepts an invitation. The answer says nothing of interest.
fn listen(w: &mut Line) -> io::Result<()> { put(w, 1, json!({ "cmd": "SUBSCRIBE", "evt": "ACTIVITY_JOIN", "nonce": "join" }).to_string().as_bytes()) }
/// The invitation in what Discord says, if it is one.
fn asked(v: &Value) -> Option<String> { if v["evt"] != "ACTIVITY_JOIN" { return None } v["data"]["secret"].as_str().map(|s| s.chars().take(200).collect()) }
/// Discord wants between 2 and 128 letters. A name with one gets another that takes no room.
fn text(s: &str) -> Option<String> {
    let s = s.trim(); let long = |s: &str| s.encode_utf16().count(); if s.is_empty() { return None } if long(s) < 2 { return Some(format!("{s}\u{200b}")) } if long(s) <= 128 { return Some(s.into()) }
    let mut n = 0; Some(s.chars().take_while(|c| { n += c.len_utf16(); n <= 127 }).collect::<String>().trim_end().to_owned() + "…")
}
/// How a song looks to Discord. `plain` leaves out what older versions of it don't know.
fn activity(p: &Playing, cover: Option<&str>, plain: bool, party: bool) -> Value {
    // 2 is "Listening to", and what is shown beside one's name is the song and not the program.
    let mut v = json!({ "type": 2, "details": text(&p.title), "assets": { "large_image": cover.unwrap_or(ICON) } }); if !plain { v["status_display_type"] = 2.into() }
    if let Some(a) = text(&p.artist).or_else(|| p.radio.then(|| "Radio".into())) { v["state"] = a.into() } if let Some(a) = text(&p.album) { v["assets"]["large_text"] = a.into() }
    if p.began > 0 { v["timestamps"] = json!({ "start": p.began, "end": p.began + (p.secs * 1000.0) as i64 }) }
    // The secret is only for those who are asked in or ask to come along.
    if let Some((id, n, code)) = p.party.as_ref().filter(|_| party) { v["party"] = json!({ "id": id, "size": [n, n.max(&32) + 1] }); if !code.is_empty() { v["secrets"] = json!({ "join": code }) } } v
}

/// One of the Discord apps that are open. `plain` is for an older one, `solo` for one that doesn't like rooms, and `up` means a song is on show there.
struct End { at: String, w: Line, who: String, plain: bool, solo: bool, up: bool, no: Option<String> }
impl End {
    /// `false` means it is gone.
    fn tell(&mut self, p: Option<(&Playing, Option<&str>)>, n: &mut u64, asks: &mut Vec<String>) -> bool {
        let mut say = |plain: bool, solo: bool| { *n += 1; show(&mut self.w, &p.map_or(Value::Null, |(p, c)| activity(p, c, plain, !solo)), *n, asks) }; let mut r = say(self.plain, self.solo); let crowd = p.is_some_and(|p| p.0.party.is_some()) && !self.solo;
        for (plain, solo, go) in [(self.plain, true, crowd), (true, self.solo, !self.plain), (true, true, crowd && !self.plain)] { if go && p.is_some() && matches!(r, Ok(Some(_))) { r = say(plain, solo); if matches!(r, Ok(None)) { self.plain = plain; self.solo = solo } } }
        let Ok(no) = r else { return false }; self.up = p.is_some() && no.is_none(); self.no = no.filter(|_| p.is_some()); true
    }
    /// Reads what Discord says without having been asked. `false` means it is gone.
    fn hear(&mut self, asks: &mut Vec<String>) -> bool { while self.w.waiting() { match answer(&mut self.w) { Ok(v) => asks.extend(asked(&v)), Err(_) => return false } } true }
    fn relay(&self) -> bool { self.who.eq_ignore_ascii_case("arrpc") }
}
fn state(all: &[End], refused: bool) -> Link {
    let own = || all.iter().filter(|e| !e.relay()); if all.is_empty() { return if refused { Link::Refused } else { Link::Closed } }
    if all.iter().all(|e| e.no.is_some()) { return Link::Unliked(all[0].no.clone().unwrap()) } own().find(|e| e.no.is_none()).or(own().next()).map_or(Link::Relay, |e| Link::Open(e.who.clone()))
}

/// Keeps Discord up to date until the other end lets go.
fn serve(rx: Receiver<Option<Playing>>, say: impl Fn(Link), join: impl Fn(String), connect: impl Fn(&[String]) -> Vec<(String, Line)>, id: String) {
    let (ask, asked) = unbounded::<Playing>(); let (out, found) = unbounded::<(String, Option<Option<String>>)>();
    std::thread::Builder::new().name("discord covers".into()).spawn(move || { let mut c = Covers::new(); while let Ok(mut p) = asked.recv() { while let Ok(q) = asked.try_recv() { p = q } if out.send((key(&p), c.find(&p))).is_err() { break } } }).expect("spawn cover thread");
    let mut want: Option<Playing> = None; let mut all: Vec<End> = vec![]; let mut covers: HashMap<String, Option<String>> = HashMap::new(); let mut tries: HashMap<String, u8> = HashMap::new(); let mut since = Instant::now();
    // Whoever didn't answer or won't have us is left alone until then.
    let mut shy: HashMap<String, (Instant, bool)> = HashMap::new(); let mut looked: Option<Instant> = None;
    let (mut n, mut busy) = (0u64, false); let long_ago = || Instant::now().checked_sub(GAP).unwrap_or_else(Instant::now); let mut last = long_ago(); let mut due = Some(Instant::now());
    loop {
        let soon = due.map_or_else(never, |t| after(t.saturating_duration_since(Instant::now()))); let ears = if all.iter().any(|e| !e.relay()) { after(Duration::from_millis(500)) } else { never() }; let mut asks = vec![];
        select! {
            recv(rx) -> m => { let Ok(p) = m else { for e in all.iter_mut().filter(|e| e.up) { e.tell(None, &mut n, &mut asks); } return }; let now = Instant::now(); due = Some(if p.is_none() { now.max(last + Duration::from_millis(600)) } else { (now + SETTLE).max(last + GAP) }); if p.as_ref().map(key) != want.as_ref().map(key) { tries.clear() } since = now; want = p; continue }
            recv(found) -> m => { busy = false; if let Ok((k, c)) = m { if c.is_none() { due = Some(due.map_or(Instant::now() + PATIENCE, |t| t.min(Instant::now() + PATIENCE))) } let news = c.as_ref().is_some_and(Option::is_some); if let Some(c) = c { covers.insert(k.clone(), c); } if want.as_ref().is_some_and(|p| news && key(p) == k || key(p) != k && !covers.contains_key(&key(p))) { due = Some((last + GAP).max(Instant::now())) } } continue }
            recv(ears) -> _ => { let was = all.len(); all.retain_mut(|e| e.hear(&mut asks)); asks.drain(..).for_each(&join); if all.len() < was { say(state(&all, false)); due = Some(Instant::now() + Duration::from_secs(2)) } continue }
            recv(soon) -> _ => {}
        }
        // Another Discord may have been opened in the meantime.
        if all.is_empty() || looked.is_none_or(|t| t.elapsed() >= BEAT) {
            let now = Instant::now(); looked = Some(now); shy.retain(|_, s| s.0 > now); let known: Vec<String> = all.iter().map(|e| e.at.clone()).chain(shy.keys().cloned()).collect();
            for (at, mut w) in connect(&known) { match greet(&mut w, &id) { Ok(who) => { let mut e = End { at, w, who, plain: false, solo: false, up: false, no: None }; if e.relay() || listen(&mut e.w).is_ok() { all.push(e) } } Err(e) => { let no = e.kind() == io::ErrorKind::ConnectionRefused; shy.insert(at, (Instant::now() + AGAIN * if no { 20 } else { 1 }, no)); } } }
            say(state(&all, shy.values().any(|s| s.1))); if all.is_empty() { due = Some(Instant::now() + AGAIN); continue }
        }
        let cover = match &want { None => None, Some(p) => {
            let k = key(p); let c = covers.get(&k).cloned(); if c.is_none() && !busy && !k.is_empty() { let t = tries.entry(k).or_default(); if *t < TRIES { *t += 1; busy = true; let _ = ask.send(p.clone()); } }
            // Most covers are here in a moment, and then the song and its cover appear together.
            if c.is_none() && busy && since.elapsed() < WAIT { due = Some(since + WAIT); continue } last = Instant::now(); c.flatten()
        } };
        all.retain_mut(|e| e.tell(want.as_ref().map(|p| (p, cover.as_deref())), &mut n, &mut asks)); asks.drain(..).for_each(&join); say(state(&all, shy.values().any(|s| s.1)));
        due = Some(Instant::now() + if all.is_empty() { Duration::from_secs(2) } else { BEAT });
    }
}

// ---- covers ---------------------------------------------------------------------------------------------------

/// Songs with the same one share a cover.
fn key(p: &Playing) -> String { if p.artist.is_empty() || p.radio && p.title == p.album { return String::new() } if p.album.is_empty() || p.radio { format!("{}|{}|", p.artist, p.title) } else { format!("{}|{}|{}", lead(p), p.album, p.mbid) } }
/// Whose album it is.
fn lead(p: &Playing) -> &str { if p.album_artist.is_empty() || fold(&p.album_artist) == "various artists" { &p.artist } else { &p.album_artist } }

/// Finds covers. What it found is kept on disk, so nobody is asked twice about the same album.
struct Covers { agent: ureq::Agent, listen: String, music: String, archive: String, kept: Value, heard: HashMap<String, Value>, last: Option<Instant>, pause: Duration }
impl Covers {
    fn new() -> Covers {
        // Only for trying things out against a server on this computer.
        let here = std::env::var("NYCKEL_COVERS_FROM").ok().filter(|u| u.strip_prefix("http://127.0.0.1:").is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())));
        Covers::at(here.as_deref().unwrap_or("https://labs.api.listenbrainz.org"), here.as_deref().unwrap_or("https://musicbrainz.org"), here.as_deref().unwrap_or("https://coverartarchive.org"), store::read(&store::cache_dir().join("discord.json")).filter(Value::is_object).unwrap_or_else(|| json!({})), Duration::from_millis(1100))
    }
    fn at(listen: &str, music: &str, archive: &str, kept: Value, pause: Duration) -> Covers {
        let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
        let agent = ureq::Agent::config_builder().tls_config(tls).timeout_connect(Some(Duration::from_secs(8))).timeout_recv_response(Some(Duration::from_secs(15))).timeout_recv_body(Some(Duration::from_secs(15))).max_redirects(0).max_redirects_will_error(false).http_status_as_error(false).user_agent(AGENT).build().new_agent();
        Covers { agent, listen: listen.into(), music: music.into(), archive: archive.into(), kept, heard: HashMap::new(), last: None, pause }
    }
    /// The address of a cover. `Some(None)` means there is none, `None` that nobody could be asked.
    fn find(&mut self, p: &Playing) -> Option<Option<String>> {
        let k = key(p); if let Some(u) = self.kept[&k].as_str() { return Some(Some(u.into())) }
        let u = self.search(p)?; if let Some(u) = &u { if self.kept.as_object().is_some_and(|m| m.len() >= 3000) { self.kept = json!({}) } self.kept[&k] = u.as_str().into(); store::write(&store::cache_dir().join("discord.json"), &self.kept) } Some(u)
    }
    fn search(&mut self, p: &Playing) -> Option<Option<String>> {
        if number(&p.mbid) { let u = self.of("release", &p.mbid); if self.there(&u)? { return Some(Some(u)) } }
        // ListenBrainz knows most songs, answers at once, and names one release for each. It counts if that is the album.
        let loose_song = p.album.is_empty() || p.radio; let songs = self.songs(p);
        for (id, _) in songs.iter().flatten().filter(|s| loose_song || same(&s.1, &p.album)).take(3) { let u = self.of("release", id); if self.there(&u)? { return Some(Some(u)) } }
        let mut ids: Vec<String> = vec![];
        if !loose_song {
            // An album from Japan goes by its Japanese name, and its English one is only on some of its releases.
            let n = quoted(core(&p.album)); let names = format!("(releasegroup:\"{n}\" OR alias:\"{n}\" OR release:\"{n}\")");
            ids = albums(&self.ask("release-group", &format!("{names} AND artist:({})", loose(lead(p))))?, &p.album, |g| by(g, lead(p)));
            // The same goes for people: Kenshi Yonezu is there as 米津玄師.
            if ids.is_empty() {
                let who = lead(p); let q = quoted(who); let v = self.ask("artist", &format!("artist:\"{q}\" OR alias:\"{q}\""))?; let is = |v: &Value| v["name"].as_str().is_some_and(|n| fold(n) == fold(who));
                let artist = v["artists"].as_array().into_iter().flatten().find(|a| is(a) || a["aliases"].as_array().into_iter().flatten().any(is)).and_then(|a| a["id"].as_str()).filter(|id| number(id)).map(str::to_owned);
                if let Some(id) = artist { ids = albums(&self.ask("release-group", &format!("{names} AND arid:{id}"))?, &p.album, |_| true) }
            }
        }
        if let Some(u) = self.first(&ids)? { return Some(Some(u)) }
        // An album nobody knows, or none at all: the song may be on others.
        let v = self.ask("recording", &format!("recording:\"{}\" AND artist:({})", quoted(core(&p.title)), loose(&p.artist)))?; let mut more = vec![];
        for r in v["recordings"].as_array().into_iter().flatten().filter(|r| by(r, &p.artist) && same(r["title"].as_str().unwrap_or(""), &p.title)) { for g in r["releases"].as_array().into_iter().flatten().map(|x| &x["release-group"]) { let (id, extra) = (g["id"].as_str().unwrap_or("").to_owned(), g["secondary-types"].as_array().is_some_and(|t| !t.is_empty())); if number(&id) && !ids.contains(&id) && !more.contains(&(extra, id.clone())) { more.push((extra, id)) } } }
        // Compilations last.
        more.sort_by_key(|x| x.0); if let Some(u) = self.first(&more.into_iter().map(|x| x.1).collect::<Vec<_>>())? { return Some(Some(u)) }
        for (id, _) in songs.as_ref()?.iter().take(3) { let u = self.of("release", id); if self.there(&u)? { return Some(Some(u)) } } Some(None)
    }
    fn of(&self, kind: &str, id: &str) -> String { format!("{}/{kind}/{id}/front-500", self.archive) }
    /// The releases ListenBrainz has this very song on: their numbers and names.
    fn songs(&mut self, p: &Playing) -> Option<Vec<(String, String)>> {
        let v = self.get(&format!("{}/recording-search/json?query={}", self.listen, crate::api::enc(&format!("{} {}", p.artist, core(&p.title)))), 1)?; let s = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_owned();
        Some(v.as_array()?.iter().filter(|r| same(&s(r, "recording_name"), &p.title) && p.artist.split([',', ';', '&', '•']).any(|n| made_by(&s(r, "artist_credit_name"), &fold(n))) || made_by(&p.artist, &fold(&s(r, "artist_credit_name"))) && same(&s(r, "recording_name"), &p.title)).map(|r| (s(r, "release_mbid"), s(r, "release_name"))).filter(|r| number(&r.0)).collect())
    }
    fn first(&mut self, ids: &[String]) -> Option<Option<String>> { for id in ids.iter().take(3) { let u = self.of("release-group", id); if self.there(&u)? { return Some(Some(u)) } } Some(None) }
    /// The archive sends whoever asks for a cover it has on to where the picture is.
    fn there(&self, u: &str) -> Option<bool> { match self.agent.head(u).call().ok()?.status().as_u16() { 200..=399 => Some(true), 400 | 404 => Some(false), _ => None } }
    fn ask(&mut self, kind: &str, q: &str) -> Option<Value> { self.get(&format!("{}/ws/2/{kind}?fmt=json&limit=10&query={}", self.music, crate::api::enc(q)), 4) }
    /// MusicBrainz takes one question a second, and says so when it has too many from everyone together. Answers are kept
    /// for a while, so coming back later goes on from there.
    fn get(&mut self, u: &str, goes: u32) -> Option<Value> {
        if let Some(v) = self.heard.get(u) { return Some(v.clone()) }
        for go in 0..goes {
            if let Some(t) = self.last { std::thread::sleep((self.pause * if go > 0 { 2 } else { 1 }).saturating_sub(t.elapsed())) } let r = self.agent.get(u).call(); self.last = Some(Instant::now());
            if let Ok(mut r) = r { match r.status().as_u16() { 200 => { let v: Value = serde_json::from_slice(&r.body_mut().with_config().limit(4 << 20).read_to_vec().ok()?).ok()?; if self.heard.len() >= 50 { self.heard.clear() } self.heard.insert(u.into(), v.clone()); return Some(v) } 429 | 500.. => {} _ => return None } }
        }
        None
    }
}
/// Whether two names are the same but for what stands in brackets behind them.
fn same(a: &str, b: &str) -> bool { let a = fold(core(a)); !a.is_empty() && a == fold(core(b)) }
/// The numbers of the albums in an answer that go by this name, whichever of their names it is.
fn albums(v: &Value, name: &str, ok: impl Fn(&Value) -> bool) -> Vec<String> {
    let own = |x: &Value, k: &str| x[k].as_str().unwrap_or("").to_owned();
    let all: Vec<(String, String)> = v["release-groups"].as_array().into_iter().flatten().filter(|g| ok(g)).flat_map(|g| { let id = own(g, "id"); let more = g["releases"].as_array().into_iter().chain(g["aliases"].as_array()).flatten().map(|x| if x["title"].is_string() { own(x, "title") } else { own(x, "name") }); std::iter::once(own(g, "title")).chain(more).map(move |t| (t, id.clone())).collect::<Vec<_>>() }).collect();
    pick(all.iter().map(|(t, id)| (t.as_str(), id.as_str())), name)
}
/// Whether this is a MusicBrainz number. Servers fill them in, and they end up in an address.
fn number(s: &str) -> bool { s.len() == 36 && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') }
fn quoted(s: &str) -> String { s.replace('\\', "\\\\").replace('"', "\\\"") }
/// Any of these words, with nothing in them that means something to the search. "AND" does, and "and" doesn't.
fn loose(s: &str) -> String { let s: String = s.to_lowercase().chars().map(|c| if "+-&|!(){}[]^\"~*?:\\/,;".contains(c) { ' ' } else { c }).collect(); s.split_whitespace().collect::<Vec<_>>().join(" ") }
/// Whether what was found is by the people in this line, or some of them.
fn by(v: &Value, line: &str) -> bool {
    let all: Vec<&Value> = v["artist-credit"].as_array().into_iter().flatten().collect(); let whole: String = all.iter().map(|a| format!("{}{}", a["name"].as_str().unwrap_or(""), a["joinphrase"].as_str().unwrap_or(""))).collect();
    fold(&whole) == fold(line) || all.iter().flat_map(|a| [a["name"].as_str(), a["artist"]["name"].as_str()]).flatten().any(|n| { let n = fold(n); !n.is_empty() && made_by(line, &n) })
}
/// The numbers of what goes by this name, exact names before those that only differ in what stands in brackets.
fn pick<'a>(all: impl Iterator<Item = (&'a str, &'a str)>, name: &str) -> Vec<String> {
    let (full, short) = (fold(name), fold(core(name))); let mut v: Vec<(u8, String)> = all.filter(|x| number(x.1)).filter_map(|(t, id)| { let f = fold(t); Some((if f == full { 0 } else if f == short { 1 } else if fold(core(t)) == short { 2 } else { return None }, id.to_owned())) }).collect();
    v.sort_by_key(|x| x.0); let mut out: Vec<String> = vec![]; for (_, id) in v { if !out.contains(&id) { out.push(id) } } out
}

#[cfg(test)]
mod tests {
    use super::*;
    impl Wire for TcpStream { #[cfg(unix)] fn waiting(&mut self) -> bool { readable(self) } #[cfg(windows)] fn waiting(&mut self) -> bool { let _ = self.set_nonblocking(true); let r = self.peek(&mut [0]); let _ = self.set_nonblocking(false); !matches!(r, Err(e) if e.kind() == io::ErrorKind::WouldBlock) } }
    use std::{io::{BufRead, BufReader}, net::{TcpListener, TcpStream}, sync::Mutex};

    fn playing(title: &str, artist: &str, album: &str) -> Playing { Playing { title: title.into(), artist: artist.into(), album: album.into(), began: 1_700_000_000_000, secs: 200.0, ..Default::default() } }
    fn read(s: &mut impl Read) -> Option<(u32, Value)> { let mut h = [0; 8]; s.read_exact(&mut h).ok()?; let mut b = vec![0; u32::from_le_bytes(h[4..].try_into().unwrap()) as usize]; s.read_exact(&mut b).ok()?; Some((u32::from_le_bytes(h[..4].try_into().unwrap()), serde_json::from_slice(&b).unwrap())) }
    fn write(s: &mut impl Write, op: u32, v: Value) { let b = v.to_string(); let mut f = op.to_le_bytes().to_vec(); f.extend((b.len() as u32).to_le_bytes()); f.extend(b.as_bytes()); s.write_all(&f).unwrap(); s.flush().unwrap() }
    /// The other end: takes the greeting, checks that anyone is there, and passes on what it is told to show.
    fn discord(s: impl Read + Write, out: Sender<Value>) { app(s, out, "someone", false) }
    fn app(mut s: impl Read + Write, out: Sender<Value>, who: &str, picky: bool) {
        let (op, hello) = read(&mut s).unwrap(); assert_eq!((op, hello), (0, json!({ "v": 1, "client_id": "42" }))); write(&mut s, 1, json!({ "cmd": "DISPATCH", "evt": "READY", "nonce": null, "data": { "user": { "username": who } } }));
        while let Some((op, v)) = read(&mut s) {
            // Whoever wants to hear of invitations gets one, first by itself and then in the middle of something else.
            if v["cmd"] == "SUBSCRIBE" { assert_eq!(v["evt"], "ACTIVITY_JOIN"); write(&mut s, 1, json!({ "cmd": "SUBSCRIBE", "evt": null, "nonce": v["nonce"], "data": { "evt": "ACTIVITY_JOIN" } })); write(&mut s, 1, json!({ "cmd": "DISPATCH", "evt": "ACTIVITY_JOIN", "nonce": null, "data": { "secret": "nyckel-00001" } })); continue }
            assert_eq!((op, &v["cmd"], &v["args"]["pid"]), (1, &json!("SET_ACTIVITY"), &json!(std::process::id()))); write(&mut s, 3, json!({ "hm": 1 })); assert_eq!(read(&mut s).unwrap(), (4, json!({ "hm": 1 })));
            if picky && !v["args"]["activity"].is_null() { write(&mut s, 1, json!({ "cmd": "SET_ACTIVITY", "evt": "ERROR", "nonce": v["nonce"], "data": { "code": 4000, "message": "no such thing" } })); continue }
            write(&mut s, 1, json!({ "cmd": "SET_ACTIVITY", "evt": null, "nonce": v["nonce"] })); let _ = out.send(v["args"]["activity"].clone());
        }
        let _ = out.send(json!("gone"));
    }

    #[test]
    fn a_song_looks_right() {
        let v = activity(&playing("Lemon", "米津玄師", "STRAY SHEEP"), Some("https://x/front-500"), false, true);
        assert_eq!(v, json!({ "type": 2, "status_display_type": 2, "details": "Lemon", "state": "米津玄師", "assets": { "large_image": "https://x/front-500", "large_text": "STRAY SHEEP" }, "timestamps": { "start": 1_700_000_000_000i64, "end": 1_700_000_200_000i64 } }));
        let v = activity(&Playing { title: "Night Station".into(), album: "Night Station".into(), radio: true, ..Default::default() }, None, true, true); assert_eq!((&v["state"], &v["assets"]["large_image"], &v["timestamps"], &v["status_display_type"]), (&json!("Radio"), &json!(ICON), &Value::Null, &Value::Null));
        // Too short and too long for Discord, also for letters that count twice there.
        assert_eq!(text("7").unwrap().encode_utf16().count(), 2); assert_eq!(text("  "), None); for s in ["é".repeat(300), "🎵".repeat(300)] { let t = text(&s).unwrap(); assert!(t.encode_utf16().count() <= 128 && t.ends_with('…')) } assert_eq!(text(&"a".repeat(128)).unwrap().len(), 128);
    }
    #[test]
    fn a_room_comes_with_an_invitation() {
        let mut p = playing("Lemon", "", ""); p.party = Some(("nyckel 00001".into(), 3, "nyckel-00001".into())); let v = activity(&p, None, false, true); assert_eq!((&v["party"], &v["secrets"]), (&json!({ "id": "nyckel 00001", "size": [3, 33] }), &json!({ "join": "nyckel-00001" })));
        assert_eq!((&activity(&p, None, false, false)["party"], &activity(&p, None, false, false)["secrets"]), (&Value::Null, &Value::Null)); p.party.as_mut().unwrap().2.clear(); assert_eq!(activity(&p, None, false, true)["secrets"], Value::Null);
    }
    #[test]
    fn moving_along_is_no_news_and_jumping_is() {
        let a = playing("A", "B", "C"); let at = |ms: i64| Playing { began: a.began + ms, ..a.clone() }; assert!(a.like(&at(900)) && a.like(&at(-900)) && !a.like(&at(5000)) && !a.like(&at(-a.began)) && !a.like(&playing("A2", "B", "C")));
    }
    #[test]
    fn it_tells_discord_and_takes_it_back() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap(); let at = l.local_addr().unwrap(); let (out, seen) = unbounded(); std::thread::spawn(move || for s in l.incoming() { let out = out.clone(); discord(s.unwrap(), out) });
        let (tx, rx) = unbounded(); let (join, joins) = unbounded(); let states = Arc::new(Mutex::new(vec![])); let s2 = states.clone(); let t = std::thread::spawn(move || serve(rx, move |l| s2.lock().unwrap().push(l), move |s| { let _ = join.send(s); }, move |open| if open.is_empty() { vec![("one".into(), Box::new(TcpStream::connect(at).unwrap()) as Line)] } else { vec![] }, "42".into()));
        let next = || seen.recv_timeout(Duration::from_secs(9)).unwrap(); assert_eq!(next(), Value::Null); assert_eq!(joins.recv_timeout(Duration::from_secs(3)).unwrap(), "nyckel-00001");
        // Nobody to name, so there is no cover to look for. Of songs that were skipped, only the last is told.
        for i in 0..5 { tx.send(Some(playing(&format!("Song {i}"), "", ""))).unwrap() } assert_eq!(next()["details"], "Song 4"); tx.send(None).unwrap(); assert_eq!(next(), Value::Null);
        tx.send(Some(playing("Last", "", ""))).unwrap(); assert_eq!(next()["details"], "Last"); drop(tx); assert_eq!(next(), Value::Null); assert_eq!(next(), "gone"); t.join().unwrap(); let mut s = states.lock().unwrap().clone(); s.dedup(); assert_eq!(s, [Link::Open("someone".into())]);
    }
    #[test]
    fn every_discord_that_is_open_hears_of_it() {
        // A go-between that comes first, a Discord that likes nothing, and the one that counts.
        let open = |who: &'static str, picky: bool| { let l = TcpListener::bind("127.0.0.1:0").unwrap(); let at = l.local_addr().unwrap(); let (out, seen) = unbounded(); std::thread::spawn(move || app(l.accept().unwrap().0, out, who, picky)); (at, seen) }; let next = |r: &Receiver<Value>| r.recv_timeout(Duration::from_secs(9)).unwrap();
        let run = |ends: Vec<std::net::SocketAddr>| { let (tx, rx) = unbounded(); let state = Arc::new(Mutex::new(Link::Off)); let s = state.clone(); std::thread::spawn(move || serve(rx, move |l| *s.lock().unwrap() = l, |_| {}, move |open| ends.iter().filter(|a| !open.contains(&a.to_string())).map(|a| (a.to_string(), Box::new(TcpStream::connect(a).unwrap()) as Line)).collect(), "42".into())); (tx, state) };
        let until = |s: &Arc<Mutex<Link>>, l: Link| { for _ in 0..90 { if *s.lock().unwrap() == l { return } std::thread::sleep(Duration::from_millis(100)) } panic!("{:?} and not {l:?}", s.lock().unwrap()) };
        let ((a, heard_a), (b, _b), (c, heard_c)) = (open("arrpc", false), open("picky", true), open("someone", false)); let (tx, state) = run(vec![a, b, c]); tx.send(Some(playing("Lemon", "", ""))).unwrap();
        for h in [&heard_a, &heard_c] { while next(h)["details"] != "Lemon" {} } until(&state, Link::Open("someone".into())); drop(tx);
        let (a, _a) = open("arrpc", false); let (_tx, state) = run(vec![a]); until(&state, Link::Relay);
        let (b, _b) = open("picky", true); let (tx, state) = run(vec![b]); until(&state, Link::Open("picky".into())); tx.send(Some(playing("Lemon", "", ""))).unwrap(); until(&state, Link::Unliked("no such thing".into()));
    }
    #[cfg(unix)]
    #[test]
    fn sockets_are_found_wherever_they_are() {
        // Not through the environment, which other tests share: a room of its own, with a link in it that leads to the same place.
        let dir = std::env::temp_dir().join(format!("ny-ipc-{}", std::process::id())); let _ = std::fs::remove_dir_all(&dir); std::fs::create_dir_all(dir.join("app/dev.vencord.Vesktop")).unwrap(); let (one, two) = (dir.join("discord-ipc-1"), dir.join("app/dev.vencord.Vesktop/discord-ipc-0"));
        let _l = (std::os::unix::net::UnixListener::bind(&one).unwrap(), std::os::unix::net::UnixListener::bind(&two).unwrap()); std::os::unix::fs::symlink(&two, dir.join("discord-ipc-0")).unwrap(); let all = connect_in(&dir, &[]); assert_eq!(all.len(), 2); assert_eq!(connect_in(&dir, &[all[0].0.clone()]).len(), 1); drop(all);
        // A short way to a place with a long name.
        let deep = dir.join("d".repeat(90)); std::fs::create_dir(&deep).unwrap(); std::fs::rename(&one, deep.join("discord-ipc-1")).unwrap(); let short = dir.join("s"); std::os::unix::fs::symlink(&deep, &short).unwrap(); assert_eq!(connect_in(&short, &[]).len(), 1); let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn being_turned_away_is_noticed() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap(); let at = l.local_addr().unwrap(); std::thread::spawn(move || { let mut s = l.accept().unwrap().0; read(&mut s).unwrap(); write(&mut s, 2, json!({ "code": 4000, "message": "Invalid Client ID" })) });
        let mut w: Line = Box::new(TcpStream::connect(at).unwrap()); assert_eq!(greet(&mut w, "42").unwrap_err().kind(), io::ErrorKind::ConnectionRefused);
    }
    #[cfg(windows)]
    #[test]
    fn the_pipe_on_windows_works() {
        use std::os::windows::io::{FromRawHandle, RawHandle};
        #[link(name = "kernel32")]
        unsafe extern "system" { fn CreateNamedPipeW(name: *const u16, open: u32, mode: u32, most: u32, out: u32, inn: u32, wait: u32, sec: *const std::ffi::c_void) -> RawHandle; fn ConnectNamedPipe(h: RawHandle, o: *mut std::ffi::c_void) -> i32; }
        let name: Vec<u16> = "\\\\.\\pipe\\discord-ipc-7\0".encode_utf16().collect(); let h = unsafe { CreateNamedPipeW(name.as_ptr(), 3, 0, 1, 65536, 65536, 0, std::ptr::null()) }; assert!(h as isize != -1); let h = h as usize; let (out, seen) = unbounded();
        std::thread::spawn(move || { unsafe { ConnectNamedPipe(h as RawHandle, std::ptr::null_mut()) }; discord(unsafe { std::fs::File::from_raw_handle(h as RawHandle) }, out) });
        let mut w = connect(&[]).pop().expect("the pipe").1; assert_eq!(greet(&mut w, "42").unwrap(), "someone"); assert_eq!(show(&mut w, &activity(&playing("Lemon", "", ""), None, false, true), 1, &mut vec![]).unwrap(), None); assert_eq!(seen.recv_timeout(Duration::from_secs(5)).unwrap()["details"], "Lemon"); drop(w); assert_eq!(seen.recv_timeout(Duration::from_secs(5)).unwrap(), "gone");
    }

    /// A pretend MusicBrainz and archive in one. It is busy the first time, as the real one often is.
    fn library(answers: Vec<(&'static str, Value)>, covers: Vec<&'static str>) -> (String, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap(); let at = format!("http://{}", l.local_addr().unwrap()); let log = Arc::new(Mutex::new(vec![])); let seen = log.clone();
        std::thread::spawn(move || { let mut busy = true; for s in l.incoming() {
            let mut s = s.unwrap(); let mut r = BufReader::new(s.try_clone().unwrap()); let mut first = String::new(); r.read_line(&mut first).unwrap(); let mut agent = String::new(); loop { let mut h = String::new(); r.read_line(&mut h).unwrap(); if h.to_lowercase().starts_with("user-agent:") { agent = h.clone() } if h.trim().is_empty() { break } } assert!(agent.contains("https://github.com/luxenux/nyckel"));
            let path = first.split(' ').nth(1).unwrap().to_owned(); seen.lock().unwrap().push(path.clone()); let (code, body) = if path.starts_with("/ws/2/") && std::mem::take(&mut busy) { (503, "{}".into()) } else if path.starts_with("/ws/2/") || path.starts_with("/recording-search/") { (200, answers.iter().find(|a| path.contains(a.0)).map_or(if path.starts_with("/rec") { "[]" } else { "{}" }.into(), |a| a.1.to_string())) } else if covers.iter().any(|c| path.contains(c)) { (307, String::new()) } else { (404, String::new()) };
            let _ = write!(s, "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nLocation: http://127.0.0.1:1/never\r\nConnection: close\r\n\r\n{body}", body.len());
        } }); (at, log)
    }
    const A: &str = "aaaaaaaa-0000-0000-0000-000000000001"; const B: &str = "bbbbbbbb-0000-0000-0000-000000000002"; const C: &str = "cccccccc-0000-0000-0000-000000000003";
    #[test]
    fn covers_are_of_the_right_album() {
        let who = |n: &str| json!([{ "name": n, "artist": { "name": n } }]);
        let groups = json!({ "release-groups": [{ "id": C, "title": "Discovery", "artist-credit": who("Somebody Else") }, { "id": B, "title": "Discovery (Live)", "artist-credit": who("Daft Punk") }, { "id": A, "title": "Discovery", "artist-credit": who("Daft Punk") }] });
        let songs = json!({ "recordings": [{ "title": "Gin & Juice", "artist-credit": who("Snoop Dogg"), "releases": [{ "release-group": { "id": B, "secondary-types": ["Compilation"] } }, { "release-group": { "id": A } }] }] });
        let (at, log) = library(vec![("/release-group", groups), ("/ws/2/recording", songs)], vec![A, B, C]); let mut c = Covers::at(&at, &at, &at, json!({}), Duration::ZERO); let of = |id: &str| Some(Some(format!("{at}/release-group/{id}/front-500")));
        // The exact name by the right people, the first refusal notwithstanding.
        assert_eq!(c.search(&playing("One More Time", "Daft Punk", "Discovery")), of(A)); assert!(log.lock().unwrap()[1].starts_with("/ws/2/release-group?fmt=json&limit=10&query=%28releasegroup%3A%22Discovery%22%20OR%20alias%3A%22Discovery%22%20OR%20release%3A%22Discovery%22%29%20AND%20artist%3A%28daft%20punk%29"));
        // Not on any album it knows by that name, but the song is on one. Compilations come last.
        assert_eq!(c.search(&playing("Gin and Juice (Remastered)", "Snoop Dogg, Daz", "My Mix")), of(A));
        // A number from the server settles it without asking around.
        let n = log.lock().unwrap().len(); assert_eq!(c.search(&Playing { mbid: C.into(), ..playing("x", "y", "z") }), Some(Some(format!("{at}/release/{C}/front-500")))); assert_eq!(log.lock().unwrap().len(), n + 1); assert!(!number("../../../../../../../../etc/passwd-0000"));
        assert_eq!(c.search(&playing("Nothing", "Nobody", "Nowhere")), Some(None)); assert_eq!(Covers::at("http://127.0.0.1:1", "http://127.0.0.1:1", "http://127.0.0.1:1", json!({}), Duration::ZERO).search(&playing("x", "y", "z")), None);
    }
    #[test]
    fn an_album_goes_by_any_of_its_names() {
        let v = json!({ "release-groups": [{ "id": A, "title": "ウタの歌 ONE PIECE FILM RED", "artist-credit": [{ "name": "Ado", "artist": { "name": "Ado" } }], "releases": [{ "title": "Uta’s Songs One Piece Film Red" }, { "title": "UTA'S SONGS ONE PIECE FILM RED" }] }] });
        let (at, _) = library(vec![("/release-group", v)], vec![A]); let mut c = Covers::at(&at, &at, &at, json!({}), Duration::ZERO); let found = Some(Some(format!("{at}/release-group/{A}/front-500")));
        for name in ["UTA'S SONGS ONE PIECE FILM RED", "ウタの歌 ONE PIECE FILM RED"] { assert_eq!(c.search(&playing("Tot Musica", "Ado", name)), found) }
        // And its artist by a name in another script.
        let v = json!({ "release-groups": [{ "id": B, "title": "STRAY SHEEP", "artist-credit": [{ "name": "米津玄師", "artist": { "name": "米津玄師" } }] }] }); let who = json!({ "artists": [{ "id": A, "name": "Somebody" }, { "id": C, "name": "米津玄師", "aliases": [{ "name": "Kenshi Yonezu" }] }] });
        let (at, log) = library(vec![("/ws/2/artist", who), ("/ws/2/release-group", v)], vec![B]); let mut c = Covers::at(&at, &at, &at, json!({}), Duration::ZERO); assert_eq!(c.search(&playing("Lemon", "Kenshi Yonezu", "STRAY SHEEP")), Some(Some(format!("{at}/release-group/{B}/front-500")))); assert!(log.lock().unwrap().iter().any(|p| p.ends_with(&format!("arid%3A{C}"))));
    }
    #[test]
    fn songs_that_are_known_need_one_question() {
        let of = |who: &str, song: &str, on: &str, id: &str| json!({ "artist_credit_name": who, "recording_name": song, "release_name": on, "release_mbid": id });
        let v = json!([of("8-Bit Arcade", "Stranger Than Heaven", "Covers", C), of("Snoop Dogg, Tori Kelly & Ado", "STRANGER THAN HEAVEN", "Live", B), of("Snoop Dogg, Tori Kelly & Ado", "STRANGER THAN HEAVEN", "STRANGER THAN HEAVEN", A)]);
        let (at, log) = library(vec![("/recording-search", v)], vec![A, B, C]); let mut c = Covers::at(&at, &at, &at, json!({}), Duration::ZERO); let of = |id: &str| Some(Some(format!("{at}/release/{id}/front-500")));
        assert_eq!(c.search(&playing("Stranger Than Heaven", "Snoop Dogg, Tori Kelly, Ado", "Stranger than Heaven")), of(A)); assert_eq!(log.lock().unwrap().len(), 2);
        // On an album nobody has heard of, another release of the same song has to do, but never somebody else's.
        assert_eq!(c.search(&playing("Stranger Than Heaven", "Snoop Dogg, Tori Kelly, Ado", "My Mix")), of(B)); assert_eq!(c.search(&playing("Stranger Than Heaven", "Nobody", "My Mix")), Some(None));
    }
    /// `NYCKEL_SONGS="artist|title|album;…" cargo test real_covers -- --ignored --nocapture`
    #[test]
    #[ignore = "asks the real services"]
    fn real_covers() {
        let mut c = Covers::new(); c.kept = json!({});
        for s in std::env::var("NYCKEL_SONGS").unwrap().split(';') { let s: Vec<&str> = s.split('|').collect(); let t = Instant::now(); let mut n = 0; let u = loop { n += 1; let u = c.search(&playing(s[1], s[0], s[2])); if u.is_some() || n == 8 { break u } }; println!("{:5.1}s, {n} goes: {} => {u:?}", t.elapsed().as_secs_f32(), s.join(" | ")) }
    }
    #[test]
    fn names_with_signs_in_them_are_safe_to_ask_for() { assert_eq!(loose("Earth, Wind & Fire AND (AC/DC) + \"x\""), "earth wind fire and ac dc x"); assert_eq!(quoted("a \"b\" \\"), "a \\\"b\\\" \\\\"); }
}
