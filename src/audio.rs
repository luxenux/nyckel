//! Playback. A dedicated thread owns the output device; tracks stream into an unlinked temp file
//! (so large FLACs don't sit in memory). On-demand downloads finish before playback. Radio never touches
//! the disk: it is decoded ahead on its own thread, and a stall plays silence instead of blocking.
use crate::{api::{Api, Song}, store::Level};
use crossbeam_channel::{Receiver, Sender, TryRecvError, bounded, unbounded};
use crate::{eq::{Curve, Desk, Eq, Gains, flat}, rate::Rate};
use rodio::{ChannelCount, Decoder, Player, SampleRate, Source, mixer::Mixer, source::SeekError};
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    sync::{Arc, Condvar, Mutex, atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed}},
    thread,
    time::{Duration, Instant},
};

pub enum Cmd { Load { song: Arc<Song>, play: bool }, Next(Option<Arc<Song>>), Play(bool), Seek(f32), Volume(f32), Tune { fade: f32, level: Level, eq: Option<Gains> }, Stop }
pub enum Ev { Advanced(String), Heard(String), Ended, Peaks(String, Arc<Vec<f32>>), Failed(String), Title(String, String) }

const RING: usize = 4096;
/// Enough data to start playing without waiting for the whole file.
const HEAD: u64 = 384 << 10;

pub struct Shared { pos: AtomicU32, pub buffering: AtomicBool, ring: Vec<AtomicU32>, head: AtomicUsize, rate: AtomicU32, pub clock: AtomicU32, load: Mutex<Option<(String, Arc<Spool>)>> }
impl Shared {
    pub fn new() -> Arc<Shared> { Arc::new(Shared { pos: 0.into(), buffering: false.into(), ring: (0..RING).map(|_| AtomicU32::new(0)).collect(), head: 0.into(), rate: 44100.into(), clock: 0.into(), load: Mutex::default() }) }
    /// Where the next play will begin, while nothing is loaded.
    pub fn park(&self, at: f32) { self.pos.store(at.to_bits(), Relaxed) }
    pub fn pos(&self) -> f32 { f32::from_bits(self.pos.load(Relaxed)) }
    /// How much of a song has arrived, from 0 to 1. It is 0 while the server hasn't said how much there will be.
    pub fn loaded(&self, id: &str) -> f32 { self.load.lock().unwrap().as_ref().filter(|l| l.0 == id).map_or(0.0, |l| l.1.loaded()) }
    /// Copies the most recent `out.len()` mono samples and returns their sample rate.
    pub fn tail(&self, out: &mut [f32]) -> f32 {
        let (h, n) = (self.head.load(Relaxed), out.len());
        for (i, o) in out.iter_mut().enumerate() { *o = f32::from_bits(self.ring[(h + RING - n + i) % RING].load(Relaxed)) }
        self.rate.load(Relaxed) as f32
    }
}

#[derive(Default)]
struct Fill { written: u64, done: bool, len: Option<u64>, error: Option<String> }
impl Fill {
    fn ready(&self, wait_for_download: bool) -> bool {
        self.error.is_none() && (self.done || (!wait_for_download && self.len.is_some_and(|l| self.written > HEAD.min(l / 4))))
    }
}
struct Spool { file: File, st: Mutex<Fill>, cv: Condvar, cancel: AtomicBool, wait_for_download: bool }
impl Spool {
    /// The length of a converted song is a guess, so only the end of the download counts as all of it.
    fn loaded(&self) -> f32 { let s = self.st.lock().unwrap(); if s.done { 1.0 } else { s.len.map_or(0.0, |l| (s.written as f32 / l.max(1) as f32).min(0.98)) } }
}
struct Reader { s: Arc<Spool>, pos: u64 }

#[cfg(unix)] fn read_at(f: &File, b: &mut [u8], at: u64) -> io::Result<usize> { std::os::unix::fs::FileExt::read_at(f, b, at) }
#[cfg(windows)] fn read_at(f: &File, b: &mut [u8], at: u64) -> io::Result<usize> { std::os::windows::fs::FileExt::seek_read(f, b, at) }
/// Writes at a fixed place. Reading moves the file's own position on Windows, so a plain write would land wherever the song is being played.
#[cfg(unix)] fn write_at(f: &File, b: &[u8], at: u64) -> io::Result<()> { std::os::unix::fs::FileExt::write_all_at(f, b, at) }
#[cfg(windows)] fn write_at(f: &File, mut b: &[u8], mut at: u64) -> io::Result<()> { while !b.is_empty() { let n = std::os::windows::fs::FileExt::seek_write(f, b, at)?; if n == 0 { return Err(io::ErrorKind::WriteZero.into()) } b = &b[n..]; at += n as u64 } Ok(()) }

impl Read for Reader {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let mut st = self.s.st.lock().unwrap();
        while self.pos >= st.written && !st.done {
            if self.s.cancel.load(Relaxed) { return Ok(0) }
            st = self.s.cv.wait_timeout(st, Duration::from_millis(200)).unwrap().0;
        }
        let n = b.len().min(st.written.saturating_sub(self.pos) as usize);
        drop(st);
        let n = read_at(&self.s.file, &mut b[..n], self.pos)?;
        self.pos += n as u64;
        Ok(n)
    }
}
impl Seek for Reader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let p = match to {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::Current(d) => self.pos as i64 + d,
            SeekFrom::End(d) => { let st = self.s.st.lock().unwrap(); st.len.unwrap_or(st.written) as i64 + d }
        };
        if p < 0 { return Err(io::ErrorKind::InvalidInput.into()) }
        self.pos = p as u64;
        Ok(self.pos)
    }
}

fn temp() -> io::Result<File> {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = crate::store::cache_dir();
    std::fs::create_dir_all(&dir)?;
    let p = dir.join(format!("stream-{}-{}", std::process::id(), N.fetch_add(1, Relaxed)));
    let f = File::options().read(true).write(true).create(true).truncate(true).open(&p)?;
    let _ = std::fs::remove_file(&p); // stays readable until closed, then the OS reclaims it
    Ok(f)
}

enum Feed { File(Arc<Spool>), Live(Arc<Live>) }
struct Track { song: Arc<Song>, feed: Feed, gain: Arc<AtomicU32>, tapped: Arc<AtomicBool>, mp3: bool, hint: String }
impl Drop for Track { fn drop(&mut self) { match &self.feed { Feed::File(s) => s.cancel.store(true, Relaxed), Feed::Live(l) => l.cancel.store(true, Relaxed) } } }
impl Track {
    fn state(&self) -> (bool, Option<String>) { match &self.feed { Feed::File(s) => { let st = s.st.lock().unwrap(); (st.ready(s.wait_for_download), st.error.clone()) } Feed::Live(l) => (l.fmt.lock().unwrap().is_some() && l.rx.len() > 6, l.error.lock().unwrap().clone()) } }
    /// Whether second `t` has arrived yet.
    fn has(&self, t: f32) -> bool { match &self.feed { Feed::File(s) => { let s = s.st.lock().unwrap(); s.done || s.len.is_some_and(|l| s.written as f32 > l as f32 * (t / self.song.secs.max(1.0) + 0.02)) } Feed::Live(_) => false } }
}

fn fetch(api: Api, song: Arc<Song>, mp3: bool, ev: Sender<Ev>, wake: egui::Context) -> io::Result<Track> {
    let track = |feed, hint: &str| Track { song: song.clone(), feed, gain: Arc::new(1f32.to_bits().into()), tapped: Arc::new(true.into()), mp3, hint: hint.into() };
    if !song.live.is_empty() { return Ok(track(Feed::Live(tune_in(api, &song, ev, wake)?), "")) }
    let (url, rate) = api.stream(&song, mp3);
    let spool = Arc::new(Spool { file: temp()?, st: Default::default(), cv: Condvar::new(), cancel: AtomicBool::new(false), wait_for_download: api.downloads_on_demand(&song) });
    let (s, g) = (spool.clone(), song.clone()); let hint = if rate.is_some() { "mp3".to_owned() } else { song.suffix.to_ascii_lowercase() }; let kind = hint.clone();
    thread::Builder::new().name("fetch".into()).spawn(move || {
        let run = || -> Result<(), String> {
            let mut r = api.open_stream(&url, s.wait_for_download)?;
            let head = |k: &str| r.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
            let (kind, len) = (head("content-type"), head("content-length"));
            if kind.contains("json") || kind.contains("xml") { return Err(format!("The server refused to stream \"{}\".", g.title)) }
            // A converted stream has no known length, but its bit rate gives a close guess.
            s.st.lock().unwrap().len = len.parse().ok().or(rate.map(|k| (k as f32 * 125.0 * g.secs.max(1.0)) as u64));
            let (mut body, mut buf, mut at) = (r.body_mut().as_reader(), vec![0u8; 64 << 10], 0u64);
            loop {
                if s.cancel.load(Relaxed) { return Ok(()) }
                let n = body.read(&mut buf).map_err(|_| "The connection dropped while streaming.".to_string())?;
                if n == 0 {
                    return if s.st.lock().unwrap().written == 0 { Err("The server sent an empty audio stream.".into()) } else { Ok(()) };
                }
                write_at(&s.file, &buf[..n], at).map_err(|e| format!("Couldn't write the stream cache: {e}"))?; at += n as u64;
                s.st.lock().unwrap().written = at;
                s.cv.notify_all();
            }
        };
        let e = run().err();
        let ok = e.is_none();
        { let mut st = s.st.lock().unwrap(); st.done = true; st.error = e; st.len = Some(st.written) }
        s.cv.notify_all();
        if ok && let Some(p) = peaks(&s, &g, &kind) { let _ = ev.send(Ev::Peaks(g.id.clone(), Arc::new(p))); wake.request_repaint() }
    })?;
    Ok(track(Feed::File(spool), &hint))
}

// ---- radio -------------------------------------------------------------------------------------------
struct Live { fmt: Mutex<Option<(ChannelCount, SampleRate)>>, rx: Receiver<Vec<f32>>, error: Mutex<Option<String>>, cancel: AtomicBool }
/// Network bytes on their way to the decoder.
struct Pipe { q: Mutex<(VecDeque<u8>, bool)>, cv: Condvar, live: Arc<Live> }
struct Tail(Arc<Pipe>, u64);
impl Read for Tail {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let mut q = self.0.q.lock().unwrap();
        while q.0.is_empty() { if q.1 || self.0.live.cancel.load(Relaxed) { return Ok(0) } q = self.0.cv.wait_timeout(q, Duration::from_millis(200)).unwrap().0 }
        let n = b.len().min(q.0.len()); for (o, x) in b.iter_mut().zip(q.0.drain(..n)) { *o = x } self.1 += n as u64; self.0.cv.notify_all(); Ok(n)
    }
}
impl Seek for Tail { fn seek(&mut self, to: SeekFrom) -> io::Result<u64> { if to == SeekFrom::Current(0) { Ok(self.1) } else { Err(io::ErrorKind::Unsupported.into()) } } }

/// First stream address in an .m3u or .pls station file.
fn station_file(t: &str) -> Option<String> { t.lines().map(|l| l.trim()).find_map(|l| if l.starts_with("http") { Some(l) } else { l.split_once('=').filter(|(k, v)| k.to_ascii_lowercase().starts_with("file") && v.starts_with("http")).map(|x| x.1) }).map(str::to_owned) }
/// Song title out of a Shoutcast metadata block: `StreamTitle='...';`.
fn stream_title(b: &[u8]) -> Option<String> { let t = String::from_utf8_lossy(b); let t = t.split_once("StreamTitle='")?.1; Some(t.split_once("';").map_or(t.trim_end_matches(['\0', '\'']), |x| x.0).trim().to_owned()) }

fn tune_in(api: Api, song: &Arc<Song>, ev: Sender<Ev>, wake: egui::Context) -> io::Result<Arc<Live>> {
    let (tx, rx) = bounded::<Vec<f32>>(48); let live = Arc::new(Live { fmt: Mutex::default(), rx, error: Mutex::default(), cancel: false.into() });
    let pipe = Arc::new(Pipe { q: Mutex::default(), cv: Condvar::new(), live: live.clone() }); let (p, song) = (pipe.clone(), song.clone());
    let fail = |l: &Live, e: String| { l.error.lock().unwrap().get_or_insert(e); };
    thread::Builder::new().name("radio".into()).spawn(move || {
        let run = || -> Result<(), String> {
            let mut url = song.live.clone();
            for _ in 0..3 {
                let mut r = api.send("GET", &url, &[("Icy-MetaData", "1")], None)?; let head = |k: &str| r.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase(); let (kind, every) = (head("content-type"), head("icy-metaint").parse::<usize>().unwrap_or(0));
                if kind.contains("mpegurl") || kind.contains("scpls") || [".m3u", ".pls", ".m3u8"].iter().any(|x| url.ends_with(x)) {
                    let t = r.body_mut().with_config().limit(64 << 10).read_to_string().map_err(|_| "Couldn't read the station's file.".to_string())?; if t.contains("#EXT-X-") { return Err("This station uses a stream format Nyckel can't play.".into()) }
                    url = station_file(&t).ok_or("The station's file doesn't list a stream.")?; continue
                }
                let (mut body, mut buf, mut left) = (r.body_mut().as_reader(), vec![0u8; 8 << 10], every);
                loop {
                    if p.live.cancel.load(Relaxed) { return Ok(()) } let want = if every > 0 { left.min(buf.len()) } else { buf.len() };
                    let gone = |_| "The station stopped sending.".to_string(); let n = body.read(&mut buf[..want]).map_err(gone)?; if n == 0 { return Err("The station stopped sending.".into()) }
                    { let mut q = p.q.lock().unwrap(); while q.0.len() > 1 << 20 && !p.live.cancel.load(Relaxed) { q = p.cv.wait_timeout(q, Duration::from_millis(200)).unwrap().0 } q.0.extend(&buf[..n]) } p.cv.notify_all();
                    if every > 0 { left -= n; if left == 0 { left = every; let mut k = [0u8]; body.read_exact(&mut k).map_err(gone)?; if k[0] > 0 { let mut m = vec![0u8; k[0] as usize * 16]; body.read_exact(&mut m).map_err(gone)?; if let Some(t) = stream_title(&m) { let _ = ev.send(Ev::Title(song.id.clone(), t)); wake.request_repaint() } } } }
                }
            }
            Err("The station's address keeps pointing somewhere else.".into())
        };
        if let Err(e) = run() { fail(&p.live, e) } p.q.lock().unwrap().1 = true; p.cv.notify_all();
    })?;
    let l = live.clone();
    thread::Builder::new().name("radio-decode".into()).spawn(move || {
        let Ok(mut d) = Decoder::builder().with_data(Tail(pipe, 0)).with_seekable(false).with_gapless(false).build() else { fail(&l, "This station uses a stream format Nyckel can't play.".into()); return };
        *l.fmt.lock().unwrap() = Some((d.channels(), d.sample_rate()));
        loop { let b: Vec<f32> = d.by_ref().take(4096).collect(); if b.is_empty() { return } let mut b = Some(b); while let Some(x) = b.take() { if l.cancel.load(Relaxed) { return } if let Err(e) = tx.send_timeout(x, Duration::from_millis(200)) { if e.is_disconnected() { return } b = Some(e.into_inner()) } } }
    })?;
    Ok(live)
}
/// Decoded radio. Runs dry as silence, ends when the decoder does.
struct Air { rx: Receiver<Vec<f32>>, buf: std::vec::IntoIter<f32>, ch: ChannelCount, rate: SampleRate }
impl Iterator for Air { type Item = f32; fn next(&mut self) -> Option<f32> { if let Some(x) = self.buf.next() { return Some(x) } match self.rx.try_recv() { Ok(b) => { self.buf = b.into_iter(); self.buf.next() } Err(TryRecvError::Empty) => { self.buf = vec![0.0; self.ch.get() as usize * 512].into_iter(); self.buf.next() } Err(TryRecvError::Disconnected) => None } } }
impl Source for Air { fn current_span_len(&self) -> Option<usize> { None } fn channels(&self) -> ChannelCount { self.ch } fn sample_rate(&self) -> SampleRate { self.rate } fn total_duration(&self) -> Option<Duration> { None } }

pub const BINS: usize = 360;
/// Loudness outline of a whole track, for the scrubber.
fn peaks(s: &Arc<Spool>, song: &Song, hint: &str) -> Option<Vec<f32>> {
    if s.cancel.load(Relaxed) { return None }
    let d = open(s, song, hint).ok()?;
    let (ch, rate) = (d.channels().get() as usize, d.sample_rate().get() as f32);
    let total = ((song.secs.max(1.0) * rate) as usize * ch).max(1);
    let (mut sum, mut cnt) = (vec![0f32; BINS], vec![0u32; BINS]);
    for (i, x) in d.enumerate() {
        let b = (i * BINS / total).min(BINS - 1);
        sum[b] += x * x; cnt[b] += 1;
        if i % (1 << 18) == 0 && s.cancel.load(Relaxed) { return None }
    }
    let mut v: Vec<f32> = sum.iter().zip(&cnt).map(|(s, c)| (s / (*c).max(1) as f32).sqrt()).collect();
    // Scale between the quiet and loud parts of this track, so heavily compressed music still has a shape.
    let mut o = v.clone();
    o.sort_by(f32::total_cmp);
    let (low, top) = (o[BINS / 12] * 0.72, o[BINS * 98 / 100].max(1e-4));
    for x in &mut v { *x = 0.06 + 0.94 * ((*x - low) / (top - low).max(1e-4)).clamp(0.0, 1.0).powf(1.25) }
    Some(v)
}

fn open(s: &Arc<Spool>, song: &Song, hint: &str) -> Result<Decoder<Reader>, String> {
    let len = s.st.lock().unwrap().len;
    let mut b = Decoder::builder().with_data(Reader { s: s.clone(), pos: 0 }).with_gapless(true).with_seekable(true).with_coarse_seek(true);
    if let Some(l) = len { b = b.with_byte_len(l) }
    if ["mp3", "flac", "ogg", "m4a", "wav", "aac"].contains(&hint) { b = b.with_hint(hint) }
    b.build().map_err(|_| format!("Couldn't decode \"{}\".", song.title))
}

/// Passes audio through untouched while copying a mono mix into a lock-free ring for the visuals.
/// Also applies the track's levelling gain, which can change while it plays.
struct Tap<S> { s: S, sh: Arc<Shared>, on: Arc<AtomicBool>, gain: Arc<AtomicU32>, g: f32, acc: f32, ch: u16 }
impl<S: Source<Item = f32>> Iterator for Tap<S> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let x = self.s.next()?;
        self.acc += x; self.ch += 1;
        let n = self.s.channels().get();
        if self.ch >= n && !self.on.load(Relaxed) { self.acc = 0.0; self.ch = 0 }
        if self.ch >= n {
            self.g += (f32::from_bits(self.gain.load(Relaxed)) - self.g) * 0.002;
            let h = self.sh.head.load(Relaxed);
            self.sh.ring[h % RING].store((self.acc / n as f32).to_bits(), Relaxed);
            self.sh.head.store((h + 1) % RING, Relaxed);
            self.sh.rate.store(self.s.sample_rate().get(), Relaxed);
            self.acc = 0.0; self.ch = 0;
        }
        Some(x * self.g)
    }
}
impl<S: Source<Item = f32>> Source for Tap<S> {
    fn current_span_len(&self) -> Option<usize> { self.s.current_span_len() }
    fn channels(&self) -> ChannelCount { self.s.channels() }
    fn sample_rate(&self) -> SampleRate { self.s.sample_rate() }
    fn total_duration(&self) -> Option<Duration> { self.s.total_duration() }
    fn try_seek(&mut self, p: Duration) -> Result<(), SeekError> { self.s.try_seek(p) }
}

pub struct Audio { tx: Sender<Cmd>, pub rx: Receiver<Ev>, pub sh: Arc<Shared> }

impl Audio {
    /// `silent` renders without opening a sound device, paced by `Shared::clock`.
    pub fn start(api: Api, ctx: egui::Context, silent: bool, sh: Arc<Shared>) -> Audio {
        let ((tx, crx), (etx, rx)) = (unbounded(), unbounded()); sh.pos.store(0, Relaxed); sh.buffering.store(false, Relaxed);
        let mut e = Engine { api, ctx, silent, sh: sh.clone(), ev: etx, device: None, mixer: None, rate: 44100, cur: None, next: None, joined: None, fading: vec![], parked: None, vol: 0.8, want: false, fade: 0.0, level: Level::Off, eq: None, desk: Arc::default() };
        thread::Builder::new().name("audio".into()).spawn(move || e.run(crx)).expect("spawn audio thread");
        Audio { tx, rx, sh }
    }
    pub fn send(&self, c: Cmd) { let _ = self.tx.send(c); }
}

/// `rise` runs from 0 to 1 over `over` seconds while this track fades in under the last one.
struct Current { track: Track, player: Player, live: bool, heard: bool, seek: Option<f32>, rise: f32, over: f32 }
struct Engine {
    api: Api, ctx: egui::Context, silent: bool, sh: Arc<Shared>, ev: Sender<Ev>,
    device: Option<rodio::MixerDeviceSink>, mixer: Option<Mixer>, rate: u32,
    cur: Option<Current>, next: Option<Track>, joined: Option<Track>, fading: Vec<(Player, f32, f32)>, parked: Option<Arc<Song>>, vol: f32, want: bool, fade: f32, level: Level, eq: Option<Gains>, desk: Arc<Desk>,
}
/// Two songs fading along this curve keep the same total power.
fn curve(t: f32) -> f32 { (t.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2).sin() }

impl Engine {
    fn tell(&self, e: Ev) { let _ = self.ev.send(e); self.ctx.request_repaint() }
    fn give_up(&mut self, m: String) { self.cur = None; self.sh.buffering.store(false, Relaxed); self.tell(Ev::Failed(m)) }
    fn get(&self, song: Arc<Song>, mp3: bool) -> io::Result<Track> { fetch(self.api.clone(), song, mp3, self.ev.clone(), self.ctx.clone()) }
    fn gain(&self, s: &Song) -> f32 { let db = match self.level { Level::Off => 0.0, Level::Song => s.gain, Level::Album => if s.album_gain != 0.0 { s.album_gain } else { s.gain } }; 10f32.powf(db.clamp(-18.0, 6.0) / 20.0) }
    fn shape(&self) { self.desk.put(self.eq.map(|g| Curve::new(self.rate, &g))) }
    /// Songs already at the sound card's rate go through untouched.
    fn fit<S: Source<Item = f32> + Send + 'static>(&self, s: S) -> Box<dyn Source<Item = f32> + Send> { match SampleRate::new(self.rate) { Some(r) if r != s.sample_rate() => Box::new(Rate::new(s, r)), _ => Box::new(s) } }
    fn source(&self, t: &Track) -> Result<Box<dyn Source<Item = f32> + Send>, String> {
        let g = self.gain(&t.song); t.gain.store(g.to_bits(), Relaxed); let (sh, on, gain) = (self.sh.clone(), t.tapped.clone(), t.gain.clone());
        Ok(match &t.feed {
            Feed::File(s) => self.fit(Tap { s: open(s, &t.song, &t.hint)?, sh, on, gain, g, acc: 0.0, ch: 0 }),
            Feed::Live(l) => { let (ch, rate) = l.fmt.lock().unwrap().ok_or("The station isn't ready.")?; self.fit(Tap { s: Air { rx: l.rx.clone(), buf: vec![].into_iter(), ch, rate }, sh, on, gain, g, acc: 0.0, ch: 0 }) }
        })
    }

    fn run(&mut self, rx: Receiver<Cmd>) {
        let mut last = Instant::now();
        loop {
            // Poll quickly only while something is in flight; otherwise sleep.
            let busy = !self.fading.is_empty() || self.cur.as_ref().is_some_and(|c| !c.live || c.seek.is_some() || c.rise < 1.0);
            let wait = if busy { 12 } else if self.want && self.cur.is_some() { 40 } else { 3000 };
            let cmd = match rx.recv_timeout(Duration::from_millis(wait)) { Ok(c) => Some(c), Err(e) if e.is_timeout() => None, Err(_) => return };
            let dt = last.elapsed().as_secs_f32();
            last = Instant::now();
            if let Some(c) = cmd { self.handle(c) }
            let vol = self.vol;
            self.fading.retain_mut(|(p, g, over)| { *g -= dt / *over; p.set_volume(vol * curve(*g)); *g > 0.0 });
            if self.want && let Some(c) = self.cur.as_mut().filter(|c| c.live && c.rise < 1.0) { c.rise = (c.rise + dt / c.over).min(1.0); c.player.set_volume(vol * curve(c.rise)) }
            self.tick();
            let now = self.cur.as_ref().and_then(|c| match &c.track.feed { Feed::File(s) => Some((&c.track.song.id, s)), Feed::Live(_) => None }); let mut was = self.sh.load.lock().unwrap();
            if now.map(|n| Arc::as_ptr(n.1)) != was.as_ref().map(|w| Arc::as_ptr(&w.1)) { *was = now.map(|(id, s)| (id.clone(), s.clone())) }
        }
    }

    fn handle(&mut self, c: Cmd) {
        match c {
            Cmd::Load { song, play } => {
                if self.mixer.is_none() {
                    if self.silent { self.mixer = Some(dummy(self.sh.clone())) } else {
                        match rodio::DeviceSinkBuilder::open_default_sink() {
                            Ok(mut d) => { d.log_on_drop(false); let (ch, rate) = (d.config().channel_count(), d.config().sample_rate()); self.rate = rate.get(); self.shape(); let (m, out) = rodio::mixer::mixer(ch, rate); d.mixer().add(Eq::new(out, self.desk.clone())); self.mixer = Some(m); self.device = Some(d) }
                            Err(e) => return self.give_up(format!("No audio output: {e}")),
                        }
                    }
                }
                self.want = play; self.joined = None; self.parked = None;
                // Skipping fades the old track out quickly instead of cutting it.
                if let Some(c) = self.cur.take() && c.live { c.track.tapped.store(false, Relaxed); self.fading.push((c.player, c.rise.min(1.0), 0.22)) }
                let track = match self.next.take() { Some(t) if t.song.id == song.id && t.song.live.is_empty() => Ok(t), _ => self.get(song, false) };
                match track { Ok(track) => self.load(track), Err(e) => self.give_up(format!("Couldn't start streaming: {e}")) }
            }
            Cmd::Next(song) => if self.joined.is_none() && song.as_ref().map(|s| &s.id) != self.next.as_ref().map(|t| &t.song.id) { self.next = song.filter(|s| s.live.is_empty()).and_then(|s| self.get(s, false).ok()) },
            Cmd::Play(p) => {
                self.want = p; if !p { self.fading.clear() }
                // Pausing a station hangs up; it is live, so playing again tunes back in.
                if !p && self.cur.as_ref().is_some_and(|c| !c.track.song.live.is_empty()) { self.parked = self.cur.take().map(|c| c.track.song.clone()); self.sh.buffering.store(false, Relaxed) }
                if p && self.cur.is_none() && let Some(s) = self.parked.take() { return self.handle(Cmd::Load { song: s, play: true }) }
                if let Some(c) = &self.cur { if p { c.player.play() } else { c.player.pause() } }
            }
            Cmd::Seek(t) => if let Some(c) = self.cur.as_mut().filter(|c| c.track.song.live.is_empty()) { c.seek = Some(t); self.sh.pos.store(t.to_bits(), Relaxed) },
            Cmd::Volume(v) => { self.vol = v; if let Some(c) = &self.cur { c.player.set_volume(v * curve(c.rise)) } }
            Cmd::Tune { fade, level, eq } => { self.fade = fade; self.level = level; let eq = eq.filter(|g| !flat(g)); if eq != self.eq { self.eq = eq; self.shape() } for t in self.cur.iter().map(|c| &c.track).chain(&self.next).chain(&self.joined) { t.gain.store(self.gain(&t.song).to_bits(), Relaxed) } }
            Cmd::Stop => { self.cur = None; self.next = None; self.joined = None; self.parked = None; self.fading.clear(); self.want = false; self.mixer = None; self.device = None; self.sh.pos.store(0, Relaxed); self.sh.buffering.store(false, Relaxed) }
        }
    }
    fn load(&mut self, track: Track) {
        let player = Player::connect_new(self.mixer.as_ref().unwrap()); player.set_volume(self.vol); if !self.want { player.pause() }
        self.sh.pos.store(0, Relaxed); self.sh.buffering.store(true, Relaxed); self.cur = Some(Current { track, player, live: false, heard: false, seek: None, rise: 1.0, over: 1.0 });
    }

    fn tick(&mut self) {
        let Some(mut c) = self.cur.take() else { return }; let air = !c.track.song.live.is_empty();
        if !c.live {
            let (ready, error) = c.track.state();
            if let Some(e) = error { return self.give_up(e) }
            if ready {
                match self.source(&c.track) {
                    Ok(s) => { c.player.append(s); c.live = true; self.sh.buffering.store(false, Relaxed); self.ctx.request_repaint() }
                    // Something about the file defeats the decoder, so let the server convert it.
                    Err(_) if !c.track.mp3 && !air => { let seek = c.seek; match self.get(c.track.song.clone(), true) { Ok(t) => { self.load(t); if let Some(n) = &mut self.cur { n.seek = seek } return } Err(e) => return self.give_up(e.to_string()) } }
                    Err(e) => return self.give_up(e),
                }
            }
        } else if !air && let Some(e) = c.track.state().1 { return self.give_up(e) }
        if c.live {
            if let Some(t) = c.seek {
                // Only jump to parts that have already arrived; until then the seek stays pending.
                let there = c.track.has(t); self.sh.buffering.store(!there, Relaxed);
                if there { let _ = c.player.try_seek(Duration::from_secs_f32(t.max(0.0))); c.seek = None }
            } else { self.sh.pos.store(c.player.get_pos().as_secs_f32().to_bits(), Relaxed) }
            let left = c.track.song.secs - self.sh.pos();
            if self.want && c.seek.is_none() && !air && self.joined.is_none() && self.next.as_ref().is_some_and(|n| n.state().0) {
                // Songs that follow each other on an album always run on; anything else may overlap.
                let n = self.next.as_ref().unwrap(); let run_on = n.song.album_id == c.track.song.album_id && n.song.track == c.track.song.track + 1; let blend = self.fade > 0.2 && !run_on && c.track.song.secs > 1.0; let over = self.fade.min(c.track.song.secs * 0.4).min(left.max(0.3));
                if if blend { left < self.fade.min(c.track.song.secs * 0.4) } else { left < 2.0 } {
                    let n = self.next.take().unwrap();
                    match self.source(&n) {
                        Ok(s) if blend => {
                            let player = Player::connect_new(self.mixer.as_ref().unwrap()); player.set_volume(0.0); player.append(s); c.track.tapped.store(false, Relaxed); self.fading.push((c.player, c.rise, over)); let id = n.song.id.clone();
                            self.sh.pos.store(0, Relaxed); self.cur = Some(Current { track: n, player, live: true, heard: false, seek: None, rise: 0.0, over }); return self.tell(Ev::Advanced(id))
                        }
                        Ok(s) => { c.player.append(s); self.joined = Some(n) }
                        Err(_) if !n.mp3 => self.next = self.get(n.song.clone(), true).ok(),
                        Err(e) => {
                            // A bad prefetched song should fail only when it reaches the front of the queue.
                            if let Feed::File(s) = &n.feed { s.st.lock().unwrap().error = Some(e) }
                            self.next = Some(n);
                        }
                    }
                }
            }
            if self.joined.is_some() && c.player.len() <= 1 {
                c.track = self.joined.take().unwrap();
                c.heard = false;
                self.sh.pos.store(0, Relaxed);
                self.tell(Ev::Advanced(c.track.song.id.clone()));
            } else {
                if !air && !c.heard && !c.player.get_pos().is_zero() {
                    c.heard = true;
                    self.tell(Ev::Heard(c.track.song.id.clone()));
                }
                if c.player.empty() { self.want = false; let why = c.track.state().1.filter(|_| air); return self.tell(why.map_or(Ev::Ended, Ev::Failed)) }
            }
        }
        self.cur = Some(c);
    }
}

fn dummy(sh: Arc<Shared>) -> Mixer {
    let (m, mut src) = rodio::mixer::mixer(ChannelCount::new(2).unwrap(), SampleRate::new(44100).unwrap());
    thread::spawn(move || {
        let mut t = f32::from_bits(sh.clock.load(Relaxed));
        loop {
            let c = f32::from_bits(sh.clock.load(Relaxed));
            for _ in 0..((c - t).clamp(0.0, 1.0) * 88200.0) as usize & !1 { src.next(); }
            t = c;
            thread::sleep(Duration::from_millis(4));
        }
    });
    m
}

/// Turns the ring into a handful of log-spaced bands with fast attack and slow release.
pub struct Spectrum { pub bands: [f32; 32], pub bass: f32 }
impl Default for Spectrum { fn default() -> Self { Self { bands: [0.0; 32], bass: 0.0 } } }
impl Spectrum {
    pub fn update(&mut self, sh: &Shared, playing: bool, dt: f32) -> bool {
        const N: usize = 2048;
        let mut raw = [0f32; 32];
        if playing {
            let (mut re, mut im) = ([0f32; N], [0f32; N]);
            let rate = sh.tail(&mut re).max(8000.0);
            for (i, x) in re.iter_mut().enumerate() { *x *= 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos() }
            fft(&mut re, &mut im);
            let bin = |b: f32| (45.0 * 260f32.powf(b / 32.0) * N as f32 / rate) as usize;
            for (b, o) in raw.iter_mut().enumerate() {
                let lo = bin(b as f32).min(N / 2 - 1);
                let hi = bin(b as f32 + 1.0).max(lo + 1).min(N / 2);
                let m = (lo..hi).map(|k| re[k].hypot(im[k])).fold(0.0, f32::max) / (N as f32 * 0.25);
                *o = ((20.0 * m.max(1e-6).log10() + 58.0 + b as f32 * 0.55) / 50.0).clamp(0.0, 1.0);
            }
        }
        for (s, r) in self.bands.iter_mut().zip(raw) { *s += (r - *s) * (1.0 - (-dt * if r > *s { 26.0 } else { 7.0 }).exp()) }
        self.bass += (raw[..7].iter().sum::<f32>() / 7.0 - self.bass) * (1.0 - (-dt * 6.0).exp());
        self.bands.iter().any(|b| *b > 0.004)
    }
}

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 { j ^= bit; bit >>= 1 }
        j ^= bit;
        if i < j { re.swap(i, j); im.swap(i, j) }
    }
    let mut len = 2;
    while len <= n {
        let (ws, wc) = (-std::f32::consts::TAU / len as f32).sin_cos();
        for s in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (s + k, s + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr; im[b] = im[a] - ti;
                re[a] += tr; im[a] += ti;
                (cr, ci) = (cr * wc - ci * ws, cr * ws + ci * wc);
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::{BufRead, BufReader, Write}, net::TcpListener};

    fn wait_for(mut condition: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !condition() {
            assert!(Instant::now() < deadline, "timed out waiting for audio download");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn on_demand_audio_waits_for_the_whole_response() {
        // Eight seconds of mono 16-bit PCM, with enough data in the first half to start a regular stream.
        let samples = 44_100 * 8u32;
        let bytes = samples * 2;
        let mut wav = Vec::new();
        wav.extend(b"RIFF");
        wav.extend((36 + bytes).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(44_100u32.to_le_bytes());
        wav.extend(88_200u32.to_le_bytes());
        wav.extend(2u16.to_le_bytes());
        wav.extend(16u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend(bytes.to_le_bytes());
        wav.resize(44 + bytes as usize, 0);

        for (id, finish, early) in [
            ("ext-deezer-song-42", true, false),
            ("ext-deezer-42", false, false),
            ("local-42", true, true),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let server = crate::store::Server { base: format!("http://{}", listener.local_addr().unwrap()), ..Default::default() };
            let (send_rest, wait) = bounded(1);
            let half = wav.len() / 2;
            let wav = wav.clone();
            let peer = thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut request = BufReader::new(&mut stream).lines();
                assert!(request.next().unwrap().unwrap().starts_with("GET /rest/stream?"));
                for line in request { if line.unwrap().is_empty() { break } }
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", wav.len()).unwrap();
                stream.write_all(&wav[..half]).unwrap();
                if wait.recv_timeout(Duration::from_secs(5)).is_ok() && finish {
                    stream.write_all(&wav[half..]).unwrap();
                }
            });
            let api = Api::new(server, "test".into(), Arc::default());
            let song = Arc::new(Song { id: id.into(), suffix: "wav".into(), secs: 8.0, ..Default::default() });
            let (ev, _events) = unbounded();
            let track = fetch(api, song.clone(), false, ev, egui::Context::default()).unwrap();
            let Feed::File(spool) = &track.feed else { panic!("expected a file download") };
            wait_for(|| spool.st.lock().unwrap().written >= half as u64);
            assert_eq!(track.state(), (early, None));
            send_rest.send(()).unwrap();
            peer.join().unwrap();
            wait_for(|| spool.st.lock().unwrap().done);
            let (ready, error) = track.state();
            assert_eq!(ready, finish);
            if finish {
                assert_eq!(open(spool, &song, "wav").unwrap().count(), samples as usize);
            } else {
                assert_eq!(error.as_deref(), Some("The connection dropped while streaming."));
            }
        }
    }

    /// Playing starts before the rest has arrived, and what is read by then may not change where the rest goes.
    #[test]
    fn a_song_that_is_still_arriving_keeps_its_order() {
        let whole: Vec<u8> = (0..1u32 << 18).flat_map(u32::to_le_bytes).collect(); let half = whole.len() / 2;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap(); let base = format!("http://{}", listener.local_addr().unwrap());
        let (send_rest, wait) = bounded::<()>(1); let sent = whole.clone();
        let peer = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            for line in BufReader::new(&mut stream).lines() { if line.unwrap().is_empty() { break } }
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: audio/flac\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", sent.len()).unwrap();
            stream.write_all(&sent[..half]).unwrap(); wait.recv_timeout(Duration::from_secs(5)).unwrap(); stream.write_all(&sent[half..]).unwrap();
        });
        let api = Api::new(crate::store::Server { base, ..Default::default() }, "test".into(), Arc::default());
        let song = Arc::new(Song { id: "local-42".into(), suffix: "flac".into(), secs: 8.0, ..Default::default() });
        let track = fetch(api, song, false, unbounded().0, egui::Context::default()).unwrap(); let Feed::File(s) = &track.feed else { panic!("expected a file download") };
        wait_for(|| s.st.lock().unwrap().written >= half as u64);
        let mut player = Reader { s: s.clone(), pos: 0 }; let mut heard = vec![0; 4096]; player.read_exact(&mut heard).unwrap();
        send_rest.send(()).unwrap(); peer.join().unwrap(); wait_for(|| s.st.lock().unwrap().done);
        player.read_to_end(&mut heard).unwrap();
        let wrong = heard.iter().zip(&whole).position(|(a, b)| a != b);
        assert!(wrong.is_none() && heard.len() == whole.len(), "byte {wrong:?} of {} is not the song's, {} came", whole.len(), heard.len());
    }

    #[test]
    fn reads_station_files_and_titles() {
        assert_eq!(super::station_file("#EXTM3U\n#EXTINF:-1,Radio\nhttp://a/b").as_deref(), Some("http://a/b")); assert_eq!(super::station_file("[playlist]\nFile1=https://c/d\nTitle1=x").as_deref(), Some("https://c/d")); assert_eq!(super::station_file("nothing"), None);
        assert_eq!(super::stream_title(b"StreamTitle='It's a song';StreamUrl='';\0\0").as_deref(), Some("It's a song")); assert_eq!(super::stream_title(b"\0\0"), None);
    }
    #[test]
    fn crossfade_keeps_its_power() { for i in 0..=10 { let t = i as f32 / 10.0; let p = super::curve(t).powi(2) + super::curve(1.0 - t).powi(2); assert!((p - 1.0).abs() < 1e-4) } }
    #[test]
    fn fft_finds_a_tone() {
        let mut re: Vec<f32> = (0..2048).map(|i| (std::f32::consts::TAU * 64.0 * i as f32 / 2048.0).sin()).collect();
        let mut im = vec![0.0; 2048];
        super::fft(&mut re, &mut im);
        let top = (0..1024).max_by(|&a, &b| re[a].hypot(im[a]).total_cmp(&re[b].hypot(im[b]))).unwrap();
        assert_eq!(top, 64);
    }
}
