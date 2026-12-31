//! Two copies of Nyckel that talk to each other without a server in common. They find each other and get through their
//! routers with the help of iroh, whose public relays also carry the few words between them where nothing else gets
//! through. What they say is encrypted, and never music: only which song plays and where it is. Whoever listens along
//! needs that song in a library of their own.
use crate::{api::{Api, Song}, audio::Shared, bend::since, find::{core, fold, made_by}, together::{Gauge, News, Stand, Told, Tune}};
use crossbeam_channel::{Receiver, TryRecvError};
use iroh::{Endpoint, EndpointAddr, EndpointId, endpoint::{Connection, RecvStream, presets}};
use serde_json::{Value, json};
use std::{collections::{BTreeMap, HashMap}, sync::{Arc, Mutex}, time::{Duration, Instant}};
use tokio::{sync::{mpsc, watch}, time::{sleep, timeout}};

const WORD: &[u8] = b"nyckel/together/1";
/// How many can listen along, and how long a line may be. Nobody needs more.
const SEATS: usize = 32;
const LONG: usize = 32 << 10;
/// Said when a room is closed on purpose, when there is no such room, and when it is full.
const OVER: u32 = 1;
const NONE: u32 = 2;
const FULL: u32 = 3;

pub fn is_peer(s: &str) -> bool { s.len() == 64 && s.parse::<EndpointId>().is_ok() }
/// A name from elsewhere, fit to be shown.
fn tidy(s: &str) -> String { s.chars().filter(|c| !c.is_control()).take(300).collect() }
fn runtime() -> tokio::runtime::Runtime { tokio::runtime::Builder::new_current_thread().enable_all().build().expect("start the runtime") }
/// `near` keeps to this network and asks nobody for help, which is for tests.
async fn open(near: bool) -> Result<Endpoint, String> {
    let b = if near { Endpoint::builder(presets::Minimal).relay_mode(iroh::RelayMode::Disabled) } else { Endpoint::builder(presets::N0).proxy_from_env() };
    b.alpns(vec![WORD.to_vec()]).bind().await.map_err(|e| format!("I couldn't open a way in for others: {e}"))
}

/// A song as it is described to someone with another library. The numbers it has on this server mean nothing there.
fn wrap(s: &Song) -> Value { json!({ "title": s.title, "artist": s.artist, "album": s.album, "secs": s.secs, "track": s.track }) }
fn unwrap(v: &Value) -> Option<Arc<Song>> {
    let s = |k: &str| tidy(v[k].as_str().unwrap_or("")); let title = s("title"); if title.is_empty() { return None }
    Some(Song { title, artist: s("artist"), album: s("album"), secs: v["secs"].as_f64().filter(|x| x.is_finite()).unwrap_or(0.0) as f32, track: v["track"].as_u64().unwrap_or(0) as u32, ..Default::default() }.known())
}

/// Whether `b` is the recording `a` describes. Another version of a song has another length.
fn same(a: &Song, b: &Song) -> bool { let (x, y) = (fold(&a.title), fold(&b.title)); (x == y || fold(core(&a.title)) == fold(core(&b.title)) && (x.starts_with(&y) || y.starts_with(&x))) && (a.secs - b.secs).abs() <= 1.6 && (fold(&a.artist) == fold(&b.artist) || made_by(&a.artist, &fold(&b.artist)) || made_by(&b.artist, &fold(&a.artist))) }
/// Looks for a song in this library. Songs the server would have to download first don't count.
fn find(api: &Api, s: &Song) -> Result<Option<Arc<Song>>, String> {
    for q in [s.title.clone(), core(&s.title).to_owned(), format!("{} {}", core(&s.title), s.artist)] {
        let mut v: Vec<Arc<Song>> = api.search(&q, 0, 60)?.songs.into_iter().filter(|x| !api.downloads_on_demand(x) && same(s, x)).collect();
        v.sort_by(|a, b| (fold(&a.title) != fold(&s.title), fold(&a.album) != fold(&s.album)).cmp(&(fold(&b.title) != fold(&s.title), fold(&b.album) != fold(&s.album))).then((a.secs - s.secs).abs().total_cmp(&(b.secs - s.secs).abs()))); if let Some(x) = v.into_iter().next() { return Ok(Some(x)) }
    }
    Ok(None)
}

/// Reads line by line until the other end has nothing more to say.
async fn lines(mut r: RecvStream, tx: mpsc::Sender<Value>) {
    let mut buf: Vec<u8> = vec![]; let mut part = [0; 4096];
    while let Ok(Some(n)) = r.read(&mut part).await {
        buf.extend(&part[..n]); while let Some(i) = buf.iter().position(|b| *b == b'\n') { let l: Vec<u8> = buf.drain(..=i).collect(); if let Ok(v) = serde_json::from_slice(&l) && tx.send(v).await.is_err() { return } } if buf.len() > LONG { return }
    }
}

type Seats = Arc<Mutex<BTreeMap<u64, String>>>;
/// Tells one guest what plays, and what time it is here.
async fn host_one(c: Connection, mut word: watch::Receiver<String>, seats: Seats, room: u32, no: u64, epoch: Instant) {
    let Ok(Ok((mut tx, rx))) = timeout(Duration::from_secs(15), c.accept_bi()).await else { return }; let (say, mut said) = mpsc::channel(4); tokio::spawn(lines(rx, say));
    let Ok(Some(hello)) = timeout(Duration::from_secs(10), said.recv()).await else { return }; if hello["room"] != room { return c.close(NONE.into(), b"") }
    { let mut s = seats.lock().unwrap(); if s.len() >= SEATS { return c.close(FULL.into(), b"") } s.insert(no, tidy(hello["name"].as_str().unwrap_or("")).chars().take(60).collect()); } word.mark_changed();
    loop {
        tokio::select! {
            r = word.changed() => { let l = word.borrow_and_update().clone(); if r.is_err() { c.close(OVER.into(), b""); break } if !l.is_empty() && !matches!(timeout(Duration::from_secs(20), tx.write_all(l.as_bytes())).await, Ok(Ok(()))) { break } }
            d = c.read_datagram() => { let Ok(d) = d else { break }; if d.len() == 8 { let mut a = d.to_vec(); a.extend((epoch.elapsed().as_nanos() as u64).to_le_bytes()); let _ = c.send_datagram(a.into()); } }
        }
    }
    seats.lock().unwrap().remove(&no);
}

/// Keeps the door open for as long as the room is. `name` is who the others see.
pub fn serve(name: String, sh: Arc<Shared>, rx: Receiver<Stand>, room: u32, near: Option<crossbeam_channel::Sender<EndpointAddr>>, news: impl Fn(News)) {
    runtime().block_on(async {
        let ep = match open(near.is_some()).await { Ok(ep) => ep, Err(e) => return news(News::Peer(Err(e))) }; if let Some(tx) = &near { let _ = tx.send(ep.addr()); }
        let epoch = Instant::now(); let seats = Seats::default(); let (tell, word) = watch::channel(String::new());
        let door = tokio::spawn({ let (ep, seats) = (ep.clone(), seats.clone()); async move { let mut no = 0; while let Some(i) = ep.accept().await { no += 1; let (word, seats) = (word.clone(), seats.clone()); tokio::spawn(async move { if let Ok(Ok(c)) = timeout(Duration::from_secs(15), async { i.await }).await { host_one(c, word, seats, room, no, epoch).await } }); } } });
        let (up, mut ready) = mpsc::channel(1); if near.is_some() { news(News::Peer(Ok(ep.id().to_string()))) } else { let ep = ep.clone(); tokio::spawn(async move { ep.online().await; let _ = up.send(()).await; }); }
        let mut st = Stand::default(); let mut last: Option<(Stand, bool, Instant, f64, Vec<String>)> = None; let mut quiet = Instant::now(); let mut late = near.is_none().then(|| Instant::now() + Duration::from_secs(20));
        loop {
            sleep(Duration::from_millis(20)).await; loop { match rx.try_recv() { Ok(s) => st = s, Err(TryRecvError::Empty) => break, Err(_) => { drop(tell); door.abort(); sleep(Duration::from_millis(150)).await; let _ = timeout(Duration::from_secs(2), ep.close()).await; return } } }
            if ready.try_recv().is_ok() { late = None; news(News::Peer(Ok(ep.id().to_string()))) } if late.is_some_and(|t| Instant::now() > t) { late = None; news(News::Peer(Err("I can't reach the relays that help people find each other.".into()))) }
            let now = Instant::now(); let line = sh.heard().filter(|l| st.now.as_ref().is_some_and(|s| s.id == l.id)); if line.is_some() || !st.playing { quiet = now }
            let (playing, pos) = match &line { Some(l) if st.playing => (true, l.by(now)), _ if st.playing => if now - quiet < Duration::from_millis(150) { continue } else { (false, sh.pos() as f64) }, _ => (false, st.at as f64) };
            let who: Vec<String> = seats.lock().unwrap().values().cloned().collect(); if last.as_ref().is_none_or(|l| l.4 != who) { news(News::Guests(false, who.clone())) }
            if last.as_ref().is_some_and(|(s, p, t, at, w)| *s == st && *p == playing && *w == who && now - *t < Duration::from_secs(5) && (at + if playing { since(now, *t) } else { 0.0 } - pos).abs() < 0.0015) { continue }
            let song = |s: &Option<Arc<Song>>| s.as_ref().map_or(Value::Null, |s| wrap(s)); let _ = tell.send(format!("{}\n", json!({ "host": name, "now": song(&st.now), "next": song(&st.next), "playing": playing, "at": since(now, epoch), "pos": pos, "lead": st.lead, "guests": who }))); last = Some((st.clone(), playing, now, pos, who));
        }
    })
}

/// What a guest was told last, the clock on the other side, and which songs were looked for here.
struct Ear { api: Api, said: Option<Value>, clock: Gauge, known: HashMap<String, Option<Arc<Song>>>, asked: Option<String>, found: mpsc::Sender<(String, Result<Option<Arc<Song>>, String>)>, again: Instant }
impl Ear {
    fn key(s: &Song) -> String { format!("{}|{}|{}|{}", s.title, s.artist, s.album, s.secs) }
    /// The song here that goes with one over there, once that is known. One search at a time.
    fn here(&mut self, s: &Arc<Song>) -> Option<Tune> {
        let k = Ear::key(s); if let Some(m) = self.known.get(&k) { return Some(Tune { song: s.clone(), mine: m.clone() }) }
        if self.asked.is_none() && Instant::now() >= self.again { self.asked = Some(k.clone()); let (api, s, tx) = (self.api.clone(), s.clone(), self.found.clone()); std::thread::spawn(move || { let r = find(&api, &s); let _ = tx.blocking_send((k, r)); }); } None
    }
    fn told(&mut self) -> Option<Told> {
        let v = self.said.clone()?; let at = Instant::now(); let playing = v["playing"] == true; let num = |k: &str| v[k].as_f64().filter(|x| x.is_finite()).unwrap_or(0.0); let pos = (num("pos") + if playing { self.clock.at(at)? - num("at") } else { 0.0 }).clamp(0.0, 1e6);
        let now = match unwrap(&v["now"]) { None => None, Some(s) => Some(self.here(&s)?) }; let next = unwrap(&v["next"]).and_then(|s| self.here(&s)).filter(|t| t.mine.is_some());
        Some(Told { host: tidy(v["host"].as_str().unwrap_or("")), now, next, playing, at, pos, lead: num("lead").clamp(0.0, 12.0) as f32, guests: v["guests"].as_array().into_iter().flatten().take(SEATS).filter_map(|g| g.as_str().map(tidy)).collect() })
    }
}
/// Listens along with someone directly. Letting go of `rx` leaves.
pub fn attend(api: Api, rx: Receiver<Option<(String, bool)>>, room: u32, to: EndpointAddr, near: bool, news: impl Fn(News)) {
    let left = || loop { match rx.try_recv() { Ok(_) => {} Err(e) => break e.is_disconnected() } };
    runtime().block_on(async {
        let ep = match open(near).await { Ok(ep) => ep, Err(e) => return news(News::Gone(e)) }; let epoch = Instant::now(); let (found, mut finds) = mpsc::channel(4); let name = api.server.user.clone();
        let mut ear = Ear { api, said: None, clock: Gauge::default(), known: HashMap::new(), asked: None, found, again: epoch }; let mut seen = epoch; let mut met = false;
        'on: loop {
            // Someone who was there is given a while to come back, with their music playing on.
            let c = { let go = timeout(Duration::from_secs(20), ep.connect(to.clone(), WORD)); tokio::pin!(go); loop { tokio::select! { r = &mut go => break r.ok().and_then(Result::ok), _ = sleep(Duration::from_millis(200)) => if left() { break 'on } } } };
            let Some(c) = c else { if seen.elapsed().as_secs() >= if met { 45 } else { 25 } { news(News::Gone(if met { "The connection is gone and didn't come back." } else { "I can't reach them. Maybe their room is closed, or one of your networks won't let us through." }.into())); break } sleep(Duration::from_secs(1)).await; continue };
            let Ok((mut tx, r)) = c.open_bi().await else { continue }; if tx.write_all(format!("{}\n", json!({ "room": room, "name": name })).as_bytes()).await.is_err() { continue } let (say, mut said) = mpsc::channel(8); tokio::spawn(lines(r, say)); ear.clock = Gauge::default(); let mut ping = tokio::time::interval(Duration::from_millis(200)); let mut n = 0u32;
            loop {
                tokio::select! {
                    v = said.recv() => { let Some(v) = v else { let e = timeout(Duration::from_secs(3), c.closed()).await; if let Ok(iroh::endpoint::ConnectionError::ApplicationClosed(a)) = e { let code = u64::from(a.error_code); if let Some(why) = [(OVER, ""), (NONE, "That room isn't open any more."), (FULL, "That room is full.")].iter().find(|w| w.0 as u64 == code) { news(News::Gone(why.1.into())); break 'on } } c.close(0u32.into(), b""); break }; seen = Instant::now(); met = true; ear.said = Some(v) }
                    d = c.read_datagram() => { let got = Instant::now(); let Ok(d) = d else { sleep(Duration::from_millis(50)).await; continue }; if let Some((a, b)) = d.split_first_chunk::<8>() && let Ok(b) = <[u8; 8]>::try_from(b) { let sent = epoch + Duration::from_nanos(u64::from_le_bytes(*a)); if sent <= got && got - sent < Duration::from_secs(5) { ear.clock.add(sent, got, u64::from_le_bytes(b) as f64 * 1e-9) } } }
                    f = finds.recv() => { if let Some((k, r)) = f { ear.asked = None; match r { Ok(m) => { if ear.known.len() > 200 { ear.known.clear() } ear.known.insert(k, m); } Err(_) => ear.again = Instant::now() + Duration::from_secs(3) } } }
                    // Often at first, to know the time quickly, and then to keep up with it.
                    _ = ping.tick() => { if left() { c.close(0u32.into(), b""); break 'on } n += 1; if n < 15 || n % 5 == 0 { let _ = c.send_datagram((epoch.elapsed().as_nanos() as u64).to_le_bytes().to_vec().into()); } if n < 15 || n % 5 != 1 { continue } }
                }
                if let Some(t) = ear.told() { news(News::Told(t)) }
            }
        }
        let _ = timeout(Duration::from_secs(2), ep.close()).await;
    })
}
/// The address behind an invitation. Other ways of finding someone are left to iroh.
pub fn address(peer: &str) -> Option<EndpointAddr> { peer.parse::<EndpointId>().ok().map(EndpointAddr::new) }
