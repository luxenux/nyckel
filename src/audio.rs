//! Playback. A dedicated thread owns the output device; tracks stream into an unlinked temp file
//! (so large FLACs don't sit in memory). On-demand downloads finish before playback. Radio never touches
//! the disk: it is decoded ahead on its own thread, and a stall plays silence instead of blocking.
//! A clip is a song that only accompanies what is on screen. It plays in place of the music, which waits where it was.
use crate::{api::{Api, Song}, store::Level};
use crossbeam_channel::{Receiver, Sender, TryRecvError, bounded, unbounded};
use crate::{bend::{Bend, Pace, since}, eq::{Curve, Desk, Eq, Gains, flat}, guard::{Safe, honest, safely}, rate::Rate};
use rodio::{ChannelCount, Decoder, Player, SampleRate, Source, mixer::Mixer, source::SeekError};
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    sync::{Arc, Condvar, Mutex, atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed}},
    thread,
    time::{Duration, Instant},
};

pub enum Cmd { Load { song: Arc<Song>, play: bool }, Next(Option<Arc<Song>>), Clip(Option<Arc<Song>>), Play(bool), Seek(f32), Volume(f32), Tune { fade: f32, level: Level, eq: Option<Gains> }, Aim(Option<Aim>), Stop }
/// Where a song is at a moment. `Aim` is where it should be, for someone who listens along, and is only heeded while that
/// song plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Aim { pub id: String, pub at: Instant, pub pos: f64 }
impl Aim { pub fn by(&self, t: Instant) -> f64 { self.pos + since(t, self.at) } }
/// `Clip` says whether that clip sounds now, or is over or couldn't be played.
pub enum Ev { Advanced(String), Heard(String), Ended, Peaks(String, Arc<Vec<f32>>), Failed(String), Title(String, String), Clip(String, bool) }

const RING: usize = 4096;
/// Enough data to start playing without waiting for the whole file.
const HEAD: u64 = 384 << 10;

pub struct Shared { pos: AtomicU32, pub buffering: AtomicBool, ring: Vec<AtomicU32>, head: AtomicUsize, rate: AtomicU32, pub clock: AtomicU32, load: Mutex<Option<(String, Arc<Spool>)>>, line: Mutex<Option<Aim>>, off: AtomicU32, pub lag: AtomicU32, late: Arc<AtomicU32>, #[cfg(test)] card: Mutex<Option<(Instant, f64)>> }
impl Shared {
    pub fn new() -> Arc<Shared> { Arc::new(Shared { pos: 0.into(), buffering: false.into(), ring: (0..RING).map(|_| AtomicU32::new(0)).collect(), head: 0.into(), rate: 44100.into(), clock: 0.into(), load: Mutex::default(), line: Mutex::default(), off: f32::NAN.to_bits().into(), lag: 0.into(), late: Arc::default(), #[cfg(test)] card: Mutex::default() }) }
    /// Where the next play will begin, while nothing is loaded.
    pub fn park(&self, at: f32) { self.pos.store(at.to_bits(), Relaxed) }
    pub fn pos(&self) -> f32 { f32::from_bits(self.pos.load(Relaxed)) }
    /// Exactly where the song that plays is. `None` while nothing sounds, or it has only just begun.
    pub fn line(&self) -> Option<Aim> { self.line.lock().unwrap().clone() }
    /// The same, but as it can be heard: speakers may be late by `lag` seconds.
    pub fn heard(&self) -> Option<Aim> { let l = self.line()?; Some(Aim { pos: l.pos - f32::from_bits(self.lag.load(Relaxed)) as f64, ..l }) }
    /// When something that is played now can be heard.
    fn soon(&self) -> Instant { Instant::now() + Duration::from_secs_f32(f32::from_bits(self.late.load(Relaxed))) }
    /// How many seconds the song is away from where it should be, for someone who listens along.
    pub fn off(&self) -> Option<f32> { Some(f32::from_bits(self.off.load(Relaxed))).filter(|x| x.is_finite()) }
    /// How much of a song has arrived, from 0 to 1. It is 0 while the server hasn't said how much there will be.
    pub fn loaded(&self, id: &str) -> f32 { self.load.lock().unwrap().as_ref().filter(|l| l.0 == id).map_or(0.0, |l| l.1.loaded()) }
    /// Since when nothing has come of a song that was asked for, whether the server downloads it first, and whether it said that the song isn't ready.
    pub fn awaited(&self, id: &str) -> Option<(Duration, bool, bool)> { let l = self.load.lock().unwrap(); let s = &l.as_ref().filter(|l| l.0 == id)?.1; let st = s.st.lock().unwrap(); (st.written == 0 && !st.done).then(|| (s.asked.elapsed(), s.wait_for_download, s.late.load(Relaxed))) }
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
struct Spool { file: File, st: Mutex<Fill>, cv: Condvar, cancel: AtomicBool, wait_for_download: bool, late: AtomicBool, asked: Instant }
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
    // Always a new file of our own, which nobody else can read.
    let _ = std::fs::remove_file(&p); let mut o = File::options(); o.read(true).write(true).create_new(true); #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; o.mode(0o600); } let f = o.open(&p)?;
    let _ = std::fs::remove_file(&p); // stays readable until closed, then the OS reclaims it
    Ok(f)
}

enum Feed { File(Arc<Spool>), Live(Arc<Live>) }
struct Track { song: Arc<Song>, feed: Feed, gain: Arc<AtomicU32>, tapped: Arc<AtomicBool>, mp3: bool, hint: String, pace: Arc<Pace> }
impl Drop for Track { fn drop(&mut self) { match &self.feed { Feed::File(s) => s.cancel.store(true, Relaxed), Feed::Live(l) => l.cancel.store(true, Relaxed) } } }
impl Track {
    fn state(&self) -> (bool, Option<String>) { match &self.feed { Feed::File(s) => { let st = s.st.lock().unwrap(); (st.ready(s.wait_for_download), st.error.clone()) } Feed::Live(l) => (l.fmt.lock().unwrap().is_some() && l.rx.len() > 6, l.error.lock().unwrap().clone()) } }
    /// Whether second `t` has arrived yet.
    /// Seconds aren't all the same size in an MP3, so there it takes some more to be sure.
    fn has(&self, t: f32) -> bool { match &self.feed { Feed::File(s) => { let s = s.st.lock().unwrap(); s.done || s.len.is_some_and(|l| s.written as f32 > l as f32 * (t / self.song.secs.max(1.0) + if self.hint == "mp3" { 0.12 } else { 0.02 })) } Feed::Live(_) => false } }
}

/// `brief` is for a song that is only wanted right now, and not waited for.
fn fetch(api: Api, song: Arc<Song>, mp3: bool, brief: bool, ev: Sender<Ev>, wake: egui::Context) -> io::Result<Track> {
    let track = |feed, hint: &str| Track { song: song.clone(), feed, gain: Arc::new(1f32.to_bits().into()), tapped: Arc::new(true.into()), mp3, hint: hint.into(), pace: Arc::default() };
    if !song.live.is_empty() { return Ok(track(Feed::Live(tune_in(api, &song, ev, wake)?), "")) }
    let rate = api.stream(&song, mp3).1;
    let spool = Arc::new(Spool { file: temp()?, st: Default::default(), cv: Condvar::new(), cancel: AtomicBool::new(false), wait_for_download: api.downloads_on_demand(&song), late: false.into(), asked: Instant::now() });
    let (s, g, again) = (spool.clone(), song.clone(), wake.clone()); let hint = if rate.is_some() { "mp3".to_owned() } else { song.suffix.to_ascii_lowercase() }; let kind = hint.clone();
    thread::Builder::new().name("fetch".into()).spawn(move || {
        let run = || -> Result<(), String> {
            let mut r = api.bring(&g, mp3, &|| { s.late.store(true, Relaxed); again.request_repaint() }, &|| brief || s.cancel.load(Relaxed))?.0;
            let head = |k: &str| r.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
            let len = head("content-length");
            // A converted stream has no known length, but its bit rate gives a close guess.
            s.st.lock().unwrap().len = len.parse().ok().or(rate.map(|k| (k as f32 * 125.0 * g.secs.max(1.0)) as u64));
            let (mut body, mut buf, mut at) = (r.body_mut().with_config().limit(crate::api::BIGGEST).reader(), vec![0u8; 64 << 10], 0u64);
            loop {
                if s.cancel.load(Relaxed) { return Ok(()) }
                let n = body.read(&mut buf).map_err(|_| "I lost the connection in the middle of the song. Press play to try again.".to_string())?;
                if n == 0 {
                    return if s.st.lock().unwrap().written == 0 { Err("Your server sent me an empty song.".into()) } else { Ok(()) };
                }
                write_at(&s.file, &buf[..n], at).map_err(|e| format!("I couldn't write to this computer's disk: {e}"))?; at += n as u64;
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
                    let t = r.body_mut().with_config().limit(64 << 10).read_to_string().map_err(|_| "I couldn't read the station's file.".to_string())?; if t.contains("#EXT-X-") { return Err("This station uses a format I can't play. Sorry about that.".into()) }
                    url = station_file(&t).ok_or("The station's file doesn't list a stream.")?; continue
                }
                let (mut body, mut buf, mut left) = (r.body_mut().as_reader(), vec![0u8; 8 << 10], every);
                loop {
                    if p.live.cancel.load(Relaxed) { return Ok(()) } let want = if every > 0 { left.min(buf.len()) } else { buf.len() };
                    let gone = |_| "The station went quiet.".to_string(); let n = body.read(&mut buf[..want]).map_err(gone)?; if n == 0 { return Err("The station went quiet.".into()) }
                    { let mut q = p.q.lock().unwrap(); while q.0.len() > 1 << 20 && !p.live.cancel.load(Relaxed) { q = p.cv.wait_timeout(q, Duration::from_millis(200)).unwrap().0 } q.0.extend(&buf[..n]) } p.cv.notify_all();
                    if every > 0 { left -= n; if left == 0 { left = every; let mut k = [0u8]; body.read_exact(&mut k).map_err(gone)?; if k[0] > 0 { let mut m = vec![0u8; k[0] as usize * 16]; body.read_exact(&mut m).map_err(gone)?; if let Some(t) = stream_title(&m) { let _ = ev.send(Ev::Title(song.id.clone(), t)); wake.request_repaint() } } } }
                }
            }
            Err("The station's address keeps sending me somewhere else.".into())
        };
        if let Err(e) = run() { fail(&p.live, e) } p.q.lock().unwrap().1 = true; p.cv.notify_all();
    })?;
    let l = live.clone();
    thread::Builder::new().name("radio-decode".into()).spawn(move || {
        let Some(mut d) = safely(|| Decoder::builder().with_data(Tail(pipe, 0)).with_seekable(false).with_gapless(false).build().ok().map(Safe::new)).flatten() else { fail(&l, "This station uses a format I can't play. Sorry about that.".into()); return };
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

/// Every MP3 begins with a moment of silence that comes from how it is made. Files say how long, and the decoder leaves it
/// out. A server that converts a song on the way doesn't know yet when it writes the start, so this goes by what is usual.
const HUSH: u32 = 1105;
fn hushed(mut r: impl Read + Seek) -> bool {
    let mut b = [0; 10]; if r.read_exact(&mut b).is_err() { return false } let at = if &b[..3] == b"ID3" { 10 + b[6..].iter().fold(0, |n, x| n << 7 | (*x & 127) as u64) } else { 0 };
    let mut f = vec![]; if r.seek(SeekFrom::Start(at)).is_err() || r.take(200).read_to_end(&mut f).is_err() || f.len() < 200 || f[0] != 255 || f[1] & 0xe0 != 0xe0 { return false }
    // What comes before the label depends on the version and on mono or stereo. Where in it the maker's name is depends on what else it says.
    let (one, mono) = (f[1] & 8 != 0, f[3] >> 6 == 3); let at = 4 + match (one, mono) { (true, false) => 32, (true, true) | (false, false) => 17, _ => 9 }; if ![b"Info", b"Xing"].iter().any(|t| f[at..].starts_with(*t)) { return true }
    let has = f[at + 7]; let at = at + 8 + [(1, 4), (2, 4), (4, 100), (8, 4)].iter().filter(|x| has & x.0 != 0).map(|x| x.1).sum::<usize>(); ![b"LAME", b"Lavf", b"Lavc"].iter().any(|t| f[at..].starts_with(*t))
}
/// Leaves out so many frames at the start.
struct Trim<S> { s: S, skip: u32, lead: Duration }
impl<S: Source<Item = f32>> Trim<S> { fn new(s: S, n: u32) -> Trim<S> { Trim { skip: n * s.channels().get() as u32, lead: Duration::from_secs_f64(n as f64 / s.sample_rate().get() as f64), s } } }
impl<S: Source<Item = f32>> Iterator for Trim<S> { type Item = f32; fn next(&mut self) -> Option<f32> { while self.skip > 0 { self.skip -= 1; self.s.next()?; } self.s.next() } }
impl<S: Source<Item = f32>> Source for Trim<S> {
    fn current_span_len(&self) -> Option<usize> { if self.skip > 0 { None } else { self.s.current_span_len() } } fn channels(&self) -> ChannelCount { self.s.channels() } fn sample_rate(&self) -> SampleRate { self.s.sample_rate() } fn total_duration(&self) -> Option<Duration> { self.s.total_duration().map(|d| d.saturating_sub(self.lead)) }
    fn try_seek(&mut self, p: Duration) -> Result<(), SeekError> { self.s.try_seek(p + self.lead)?; self.skip = 0; Ok(()) }
}

fn open(s: &Arc<Spool>, song: &Song, hint: &str) -> Result<Trim<Safe<Decoder<Reader>>>, String> {
    let len = s.st.lock().unwrap().len; let bad = || format!("I can't make sense of the file for \"{}\". Sorry about that.", song.title); if !honest(Reader { s: s.clone(), pos: 0 }) { return Err(bad()) }
    let mut b = Decoder::builder().with_data(Reader { s: s.clone(), pos: 0 }).with_gapless(true).with_seekable(true).with_coarse_seek(false);
    if let Some(l) = len { b = b.with_byte_len(l) }
    if ["mp3", "flac", "ogg", "m4a", "wav", "aac"].contains(&hint) { b = b.with_hint(hint) }
    let n = if hint == "mp3" && hushed(Reader { s: s.clone(), pos: 0 }) { HUSH } else { 0 }; safely(|| b.build().ok().map(Safe::new)).flatten().map(|d| Trim::new(d, n)).ok_or_else(bad)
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
        let mut e = Engine { api, ctx, silent, sh: sh.clone(), ev: etx, device: None, mixer: None, rate: 44100, cur: None, next: None, joined: None, fading: vec![], parked: None, clip: None, coming: None, ebb: None, vol: 0.8, want: false, fade: 0.0, level: Level::Off, eq: None, desk: Arc::default(), aim: None, calm: Instant::now() };
        thread::Builder::new().name("audio".into()).spawn(move || e.run(crx)).expect("spawn audio thread");
        Audio { tx, rx, sh }
    }
    pub fn send(&self, c: Cmd) { let _ = self.tx.send(c); }
}

/// How far a song may be from where it should be, in seconds, before it jumps, and before it leaps over the difference.
/// Anything less is made up for by playing a little faster or slower.
/// After it was moved it takes `CALM` until its place is known again.
const CALM: Duration = Duration::from_millis(300);
const FAR: f64 = 0.35;
const NEAR: f64 = 0.010;
/// `rise` runs from 0 to 1 over `over` seconds while this track fades in under the last one.
struct Current { track: Track, player: Player, live: bool, heard: bool, seek: Option<f32>, rise: f32, over: f32, lean: bool }
struct Clip { track: Track, player: Player, rise: f32 }
/// How long one clip takes to turn into the next, and the music into the first one and back.
const BLEND: f32 = 0.9;
struct Engine {
    api: Api, ctx: egui::Context, silent: bool, sh: Arc<Shared>, ev: Sender<Ev>,
    device: Option<crate::card::Card>, mixer: Option<Mixer>, rate: u32,
    cur: Option<Current>, next: Option<Track>, joined: Option<Track>, fading: Vec<(Player, f32, f32)>, parked: Option<Arc<Song>>,
    /// The clip that sounds, the one on its way, and how much is left of the music while it makes way for the first.
    clip: Option<Clip>, coming: Option<Track>, ebb: Option<f32>, vol: f32, want: bool, fade: f32, level: Level, eq: Option<Gains>, desk: Arc<Desk>,
    /// Where the song should be, for someone who listens along, and until when to leave it alone after moving it.
    aim: Option<Aim>, calm: Instant,
}
/// Two songs fading along this curve keep the same total power.
fn curve(t: f32) -> f32 { (t.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2).sin() }

impl Engine {
    fn tell(&self, e: Ev) { let _ = self.ev.send(e); self.ctx.request_repaint() }
    fn give_up(&mut self, m: String) { self.cur = None; self.sh.buffering.store(false, Relaxed); self.tell(Ev::Failed(m)) }
    fn get(&self, song: Arc<Song>, mp3: bool) -> io::Result<Track> { fetch(self.api.clone(), song, mp3, false, self.ev.clone(), self.ctx.clone()) }
    fn clip(&self, song: Arc<Song>, mp3: bool) -> io::Result<Track> { fetch(self.api.clone(), song, mp3, true, self.ev.clone(), self.ctx.clone()) }
    fn gain(&self, s: &Song) -> f32 { let db = match self.level { Level::Off => 0.0, Level::Song => s.gain, Level::Album => if s.album_gain != 0.0 { s.album_gain } else { s.gain } }; 10f32.powf(db.clamp(-18.0, 6.0) / 20.0) }
    fn shape(&self) { self.desk.put(self.eq.map(|g| Curve::new(self.rate, &g))) }
    /// Songs already at the sound card's rate go through untouched.
    fn fit<S: Source<Item = f32> + Send + 'static>(&self, s: S) -> Box<dyn Source<Item = f32> + Send> { match SampleRate::new(self.rate) { Some(r) if r != s.sample_rate() => Box::new(Rate::new(s, r)), _ => Box::new(s) } }
    fn source(&self, t: &Track) -> Result<Box<dyn Source<Item = f32> + Send>, String> {
        let g = self.gain(&t.song); t.gain.store(g.to_bits(), Relaxed); let (sh, on, gain) = (self.sh.clone(), t.tapped.clone(), t.gain.clone());
        let s = match &t.feed {
            Feed::File(s) => self.fit(Tap { s: open(s, &t.song, &t.hint)?, sh, on, gain, g, acc: 0.0, ch: 0 }),
            Feed::Live(l) => { let (ch, rate) = l.fmt.lock().unwrap().ok_or("The station isn't ready yet.")?; self.fit(Tap { s: Air { rx: l.rx.clone(), buf: vec![].into_iter(), ch, rate }, sh, on, gain, g, acc: 0.0, ch: 0 }) }
        }; Ok(Box::new(Bend::new(s, t.pace.clone())))
    }

    fn run(&mut self, rx: Receiver<Cmd>) {
        let mut last = Instant::now();
        loop {
            // Poll quickly only while something is in flight; otherwise sleep.
            let busy = !self.fading.is_empty() || self.coming.is_some() || self.ebb.is_some() || self.clip.as_ref().is_some_and(|c| c.rise < 1.0) || self.cur.as_ref().is_some_and(|c| !c.live || c.seek.is_some() || self.want && c.rise < 1.0);
            let wait = if busy { 12 } else if self.want && self.cur.is_some() || self.clip.is_some() { 40 } else { 3000 };
            let cmd = match rx.recv_timeout(Duration::from_millis(wait)) { Ok(c) => Some(c), Err(e) if e.is_timeout() => None, Err(_) => return };
            let dt = last.elapsed().as_secs_f32();
            last = Instant::now();
            if let Some(c) = cmd { self.handle(c) }
            let vol = self.vol;
            self.fading.retain_mut(|(p, g, over)| { *g -= dt / *over; p.set_volume(vol * curve(*g)); *g > 0.0 });
            if self.want && let Some(c) = self.cur.as_mut().filter(|c| c.live && c.rise < 1.0) { c.rise = (c.rise + dt / c.over).min(1.0); c.player.set_volume(vol * curve(c.rise)) }
            self.accompany(dt); self.tick();
            let now = self.cur.as_ref().and_then(|c| match &c.track.feed { Feed::File(s) => Some((&c.track.song.id, s)), Feed::Live(_) => None }); let mut was = self.sh.load.lock().unwrap();
            if now.map(|n| Arc::as_ptr(n.1)) != was.as_ref().map(|w| Arc::as_ptr(&w.1)) { *was = now.map(|(id, s)| (id.clone(), s.clone())) }
        }
    }

    fn handle(&mut self, c: Cmd) {
        match c {
            Cmd::Load { song, play } => {
                if let Err(e) = self.open() { return self.give_up(e) }
                // A clip that sounds keeps the floor until it is told to stop.
                let play = play && self.clip.is_none(); let ebb = self.ebb.take().unwrap_or(1.0);
                self.want = play; self.joined = None; self.parked = None;
                // Skipping fades the old track out quickly instead of cutting it.
                if let Some(c) = self.cur.take() && c.live { c.track.tapped.store(false, Relaxed); self.fading.push((c.player, c.rise.min(ebb), 0.22)) }
                let track = match self.next.take() { Some(t) if t.song.id == song.id && t.song.live.is_empty() => Ok(t), _ => self.get(song, false) };
                match track { Ok(track) => self.load(track), Err(e) => self.give_up(format!("I couldn't start the music: {e}")) }
            }
            Cmd::Next(song) => if self.joined.is_none() && song.as_ref().map(|s| &s.id) != self.next.as_ref().map(|t| &t.song.id) { self.next = song.filter(|s| s.live.is_empty()).and_then(|s| self.get(s, false).ok()) },
            Cmd::Play(true) => {
                if self.clip.is_some() { return } self.want = true;
                if self.cur.is_none() && let Some(s) = self.parked.take() { return self.handle(Cmd::Load { song: s, play: true }) }
                if let Some(c) = &self.cur { c.player.play() }
            }
            Cmd::Play(false) => { self.fading.clear(); self.rest() }
            Cmd::Clip(Some(song)) => {
                let id = song.id.clone(); self.coming = None; if self.clip.as_ref().is_some_and(|c| c.track.song.id == id) { return self.tell(Ev::Clip(id, true)) }
                match self.open().and_then(|_| self.clip(song, false).map_err(|e| e.to_string())) { Ok(t) => self.coming = Some(t), Err(_) => self.tell(Ev::Clip(id, false)) }
            }
            Cmd::Clip(None) => {
                self.coming = None; self.end_clip(); if self.ebb.is_some() { self.rest() }
                // The music comes back the way it left.
                if !self.want && let Some(c) = &mut self.cur { c.track.tapped.store(true, Relaxed); if c.live { c.rise = 0.0; c.over = BLEND; c.player.set_volume(0.0) } }
            }
            Cmd::Seek(t) => if let Some(c) = self.cur.as_mut().filter(|c| c.track.song.live.is_empty()) { c.seek = Some(t); self.sh.pos.store(t.to_bits(), Relaxed) },
            Cmd::Volume(v) => { self.vol = v; if let Some(c) = &self.cur { c.player.set_volume(v * curve(c.rise) * curve(self.ebb.unwrap_or(1.0))) } if let Some(c) = &self.clip { c.player.set_volume(v * curve(c.rise)) } }
            Cmd::Tune { fade, level, eq } => { self.fade = fade; self.level = level; let eq = eq.filter(|g| !flat(g)); if eq != self.eq { self.eq = eq; self.shape() } for t in self.cur.iter().map(|c| &c.track).chain(&self.next).chain(&self.joined).chain(self.clip.iter().map(|c| &c.track)).chain(&self.coming) { t.gain.store(self.gain(&t.song).to_bits(), Relaxed) } }
            Cmd::Aim(a) => {
                // Whoever stops listening along goes on at the usual speed from wherever that is.
                if a.is_none() { self.sh.off.store(f32::NAN.to_bits(), Relaxed); if let Some(c) = &self.cur { c.track.pace.lean(0.0) } }
                // A song that hasn't started yet starts in the right place.
                if let (Some(a), Some(c)) = (&a, &mut self.cur) && a.id == c.track.song.id && !c.live && c.seek.is_none() && a.by(self.sh.soon()) > 0.05 { c.seek = Some(a.by(self.sh.soon()) as f32) } self.aim = a
            }
            Cmd::Stop => { self.aim = None; self.clip = None; self.coming = None; self.ebb = None; self.cur = None; self.next = None; self.joined = None; self.parked = None; self.fading.clear(); self.want = false; self.mixer = None; self.device = None; self.sh.pos.store(0, Relaxed); self.sh.buffering.store(false, Relaxed) }
        }
    }
    /// Opens the sound card, unless that has been done.
    fn open(&mut self) -> Result<(), String> {
        if self.mixer.is_some() { return Ok(()) } if self.silent { self.mixer = Some(dummy(self.sh.clone())); return Ok(()) }
        let d = crate::card::open(self.sh.late.clone())?; self.rate = d.rate.get(); self.shape();
        let (m, out) = rodio::mixer::mixer(d.ch, d.rate); d.mixer.add(Eq::new(out, self.desk.clone())); self.mixer = Some(m); self.device = Some(d); Ok(())
    }
    /// Pauses the music. Pausing a station hangs up; it is live, so playing again tunes back in.
    fn rest(&mut self) {
        self.want = false; self.ebb = None;
        if self.cur.as_ref().is_some_and(|c| !c.track.song.live.is_empty()) { self.parked = self.cur.take().map(|c| c.track.song.clone()); self.sh.buffering.store(false, Relaxed) }
        if let Some(c) = &self.cur { c.player.pause() }
    }
    fn end_clip(&mut self) { if let Some(c) = self.clip.take() { c.track.tapped.store(false, Relaxed); self.fading.push((c.player, c.rise, BLEND)) } }
    /// Looks after the clips. Whatever sounds goes on until the next one is ready, so a slow server leaves no gap.
    fn accompany(&mut self, dt: f32) {
        if let Some(e) = self.ebb { let e = e - dt / BLEND; if e <= 0.0 { self.rest() } else { self.ebb = Some(e); if let Some(c) = &self.cur { c.player.set_volume(self.vol * curve(c.rise) * curve(e)) } } }
        if let Some(c) = &mut self.clip {
            if c.rise < 1.0 { c.rise = (c.rise + dt / BLEND).min(1.0); c.player.set_volume(self.vol * curve(c.rise)) }
            if c.player.empty() { let id = c.track.song.id.clone(); self.clip = None; self.tell(Ev::Clip(id, false)) }
        }
        let Some(t) = self.coming.take() else { return }; let id = t.song.id.clone(); let (ready, error) = t.state();
        let source = if error.is_some() { None } else if !ready { self.coming = Some(t); return } else { match self.source(&t) { Ok(s) => Some(s), Err(_) if !t.mp3 => { if let Ok(t) = self.clip(t.song.clone(), true) { self.coming = Some(t); return } None } Err(_) => None } };
        self.end_clip(); let Some(s) = source else { return self.tell(Ev::Clip(id, false)) };
        if self.want {
            // A station, or a song in its last moments, has nothing to fade.
            let left = |c: &Current| c.track.song.secs - self.sh.pos(); if self.joined.is_none() && let Some(c) = self.cur.as_ref().filter(|c| c.live && c.seek.is_none() && c.track.song.live.is_empty() && left(c) > BLEND * 2.0) { c.track.tapped.store(false, Relaxed); self.want = false; self.ebb = Some(1.0) } else { self.rest() }
        }
        let player = Player::connect_new(self.mixer.as_ref().unwrap()); player.set_volume(0.0); player.append(s); self.clip = Some(Clip { track: t, player, rise: 0.0 }); self.tell(Ev::Clip(id, true))
    }
    fn load(&mut self, track: Track) {
        let player = Player::connect_new(self.mixer.as_ref().unwrap()); player.set_volume(self.vol); if !self.want { player.pause() }
        self.sh.pos.store(0, Relaxed); self.sh.buffering.store(true, Relaxed); self.cur = Some(Current { track, player, live: false, heard: false, seek: None, rise: 1.0, over: 1.0, lean: false });
        if let (Some(a), Some(c)) = (&self.aim, &mut self.cur) && a.id == c.track.song.id && a.by(self.sh.soon()) > 0.05 { c.seek = Some(a.by(self.sh.soon()) as f32); c.player.set_volume(0.0) }
    }

    /// Notes where the song is, and moves it to where it should be if someone listens along.
    fn steer(&mut self, c: &mut Current) {
        let now = Instant::now(); let id = &c.track.song.id; let here = c.track.pace.at(now).filter(|_| self.want); *self.sh.line.lock().unwrap() = here.map(|pos| Aim { id: id.clone(), at: now, pos });
        let Some(a) = self.aim.as_ref().filter(|a| &a.id == id && self.want) else { return }; let want = a.by(now); if want < 0.0 || want > c.track.song.secs as f64 - 0.4 || now < self.calm || c.track.pace.hopping() { return }
        let Some(here) = here else { if (want - self.sh.pos() as f64).abs() > 1.0 { c.seek = Some(want as f32) } return }; let off = want - here; self.sh.off.store((off as f32).to_bits(), Relaxed); let pace = &c.track.pace;
        if off.abs() > FAR { pace.lean(0.0); c.seek = Some(want as f32) }
        else if off.abs() > NEAR { pace.lean(0.0); pace.hop((off * self.rate as f64) as i64); self.calm = now + CALM }
        else { c.lean = if off.abs() > if c.lean { 0.0003 } else { 0.0012 } { pace.lean(off / 1.5); true } else { pace.lean(0.0); false } }
    }

    fn tick(&mut self) {
        let Some(mut c) = self.cur.take() else { *self.sh.line.lock().unwrap() = None; return }; let air = !c.track.song.live.is_empty();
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
                // Whoever listens along jumps to where the others are by then.
                let now = Instant::now(); let soon = self.sh.soon(); let aim = self.aim.as_ref().filter(|a| a.id == c.track.song.id).map(|a| a.by(soon)); let t = aim.map_or(t, |a| a as f32);
                let there = c.track.has(t) || aim.is_some_and(|a| a > c.track.song.secs as f64); self.sh.buffering.store(!there, Relaxed); if aim.is_some() && !there { c.player.set_volume(0.0) }
                if there { if let Ok(t) = Duration::try_from_secs_f64(aim.unwrap_or(t as f64).max(0.0)) { let _ = c.player.try_seek(t); } c.seek = None; if aim.is_some() { c.player.set_volume(0.0); c.rise = 0.0; c.over = 0.25; self.calm = now + CALM } }
            } else { self.sh.pos.store(((c.player.get_pos().as_secs_f64() + c.track.pace.slid()).max(0.0) as f32).to_bits(), Relaxed); self.steer(&mut c) }
            let left = c.track.song.secs - self.sh.pos();
            if self.want && c.seek.is_none() && !air && self.joined.is_none() && self.next.as_ref().is_some_and(|n| n.state().0) {
                // Songs that follow each other on an album always run on; anything else may overlap.
                let n = self.next.as_ref().unwrap(); let run_on = n.song.album_id == c.track.song.album_id && n.song.track == c.track.song.track + 1; let blend = self.fade > 0.2 && !run_on && c.track.song.secs > 1.0; let over = self.fade.min(c.track.song.secs * 0.4).min(left.max(0.3));
                if if blend { left < self.fade.min(c.track.song.secs * 0.4) } else { left < 2.0 } {
                    let n = self.next.take().unwrap();
                    match self.source(&n) {
                        Ok(s) if blend => {
                            let player = Player::connect_new(self.mixer.as_ref().unwrap()); player.set_volume(0.0); player.append(s); c.track.tapped.store(false, Relaxed); self.fading.push((c.player, c.rise, over)); let id = n.song.id.clone();
                            self.sh.pos.store(0, Relaxed); self.cur = Some(Current { track: n, player, live: true, heard: false, seek: None, rise: 0.0, over, lean: false }); return self.tell(Ev::Advanced(id))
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
            #[cfg(test)] if let Some((t0, fast)) = *sh.card.lock().unwrap() { crate::card::due(t0 + Duration::from_secs_f64(t as f64 / fast)) }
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

    /// Ten seconds of near silence and four full of sound, so its seconds are of very different sizes. The rest of the
    /// song after a jump has to be as long as the shown time says, or the lyrics run along beside it.
    /// The start of a converted song as Navidrome sends it has an empty label.
    #[test]
    fn the_silence_before_an_mp3_is_left_out() {
        let frame = |flags: u8, name: &[u8]| { let mut f = vec![0xff, 0xfb, 0x90, 0xc4]; f.extend([0; 17]); f[3] = 0xc4; f.extend(b"Info"); f.extend([0, 0, 0, flags]); f.extend(vec![0; if flags == 15 { 112 } else { 0 }]); f.extend(name); f.resize(417, 0); f }; let id3 = |f: Vec<u8>| { let mut v = b"ID3\x04\0\0\0\0\x01\x05".to_vec(); v.extend([7; 133]); v.extend(f); v }; let c = |v: Vec<u8>| std::io::Cursor::new(v);
        for name in [b"LAME3.100", b"Lavc60.31"] { assert!(!hushed(c(frame(15, name))) && !hushed(c(id3(frame(15, name)))) && !hushed(c(frame(0, name)))) } assert!(hushed(c(frame(15, &[0; 9]))) && hushed(c(id3(frame(15, &[0; 9]))))); let mut bare = frame(15, b""); bare[21] = 0; assert!(hushed(c(bare))); assert!(!hushed(c(b"fLaC".repeat(99))) && !hushed(c(vec![])));
        let s = || rodio::buffer::SamplesBuffer::new(ChannelCount::new(2).unwrap(), SampleRate::new(1000).unwrap(), (0..4000).map(|x| x as f32).collect::<Vec<_>>()); let mut t = Trim::new(s(), 105); assert_eq!((t.next(), t.next()), (Some(210.0), Some(211.0))); t.try_seek(Duration::from_secs(1)).unwrap(); assert_eq!(t.next(), Some(2210.0)); assert_eq!(Trim::new(s(), 105).count(), 3790);
    }
    #[test]
    fn a_jump_lands_where_it_says() {
        let data = include_bytes!("../assets/test/uneven.mp3"); let n = data.len() as u64; let song = Song { secs: 14.0, ..Default::default() };
        let file = temp().unwrap(); write_at(&file, data, 0).unwrap();
        let spool = Arc::new(Spool { file, st: Mutex::new(Fill { written: n, len: Some(n), done: true, ..Default::default() }), cv: Condvar::new(), cancel: false.into(), wait_for_download: false, late: false.into(), asked: Instant::now() });
        let rest = |to: Option<f32>| { let mut d = open(&spool, &song, "mp3").unwrap(); if let Some(t) = to { d.try_seek(Duration::from_secs_f32(t)).unwrap() } let r = d.sample_rate().get() as f32 * d.channels().get() as f32; d.count() as f32 / r };
        let all = rest(None); assert!((all - 14.0).abs() < 0.2, "{all}"); for t in [3.0, 8.0, 11.0, 13.0] { let left = rest(Some(t)); assert!((all - t - left).abs() < 0.06, "after a jump to {t} s there are {left} s left of {all} s") }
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
            let track = fetch(api, song.clone(), false, false, ev, egui::Context::default()).unwrap();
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
                assert_eq!(error.as_deref(), Some("I lost the connection in the middle of the song. Press play to try again."));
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
        let track = fetch(api, song, false, false, unbounded().0, egui::Context::default()).unwrap(); let Feed::File(s) = &track.feed else { panic!("expected a file download") };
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

    /// A clip has to leave the music exactly as it found it, and must never pass for listening.
    #[test]
    fn a_clip_borrows_the_floor() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap(); let base = format!("http://{}", listener.local_addr().unwrap());
        thread::spawn(move || for s in listener.incoming() { let mut s = s.unwrap(); thread::spawn(move || {
            let mut request = BufReader::new(&mut s).lines(); let gone = request.next().unwrap().unwrap().contains("id=gone"); for line in request { if line.unwrap().is_empty() { break } }
            if gone { let _ = write!(s, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"); return } let n = 44_100u32 * 2 * 20; let mut wav = b"RIFF".to_vec(); wav.extend((36 + n).to_le_bytes()); wav.extend(b"WAVEfmt "); wav.extend(16u32.to_le_bytes()); wav.extend([1, 0, 1, 0]); wav.extend(44_100u32.to_le_bytes()); wav.extend(88_200u32.to_le_bytes()); wav.extend([2, 0, 16, 0]); wav.extend(b"data"); wav.extend(n.to_le_bytes()); wav.resize(44 + n as usize, 9);
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", wav.len()); let _ = s.write_all(&wav);
        }); });
        let sh = Shared::new(); let api = Api::new(crate::store::Server { base, ..Default::default() }, "test".into(), Arc::default()); let a = Audio::start(api, egui::Context::default(), true, sh.clone());
        let clock = sh.clone(); thread::spawn(move || { let t = Instant::now(); loop { clock.clock.store(t.elapsed().as_secs_f32().to_bits(), Relaxed); thread::sleep(Duration::from_millis(4)) } });
        let song = |id: &str| Arc::new(Song { id: id.into(), suffix: "wav".into(), secs: 20.0, ..Default::default() }); let mut said: Vec<String> = vec![];
        let mut until = |what: &str| wait_for(|| { while let Ok(e) = a.rx.try_recv() { said.push(match e { Ev::Clip(id, on) => format!("clip {id} {on}"), Ev::Heard(id) => format!("heard {id}"), Ev::Peaks(..) => continue, Ev::Ended => "ended".into(), Ev::Failed(m) => m, Ev::Advanced(id) | Ev::Title(id, _) => id }) } said.last().is_some_and(|s| s == what) });

        a.send(Cmd::Load { song: song("mine"), play: true }); until("heard mine"); wait_for(|| sh.pos() > 0.3);
        a.send(Cmd::Clip(Some(song("one")))); until("clip one true");
        // It fades out first, which takes a slow computer longer. Then it has to stand still.
        let mut was = (sh.pos(), Instant::now()); thread::sleep(Duration::from_millis(900)); wait_for(|| { let p = sh.pos(); if p != was.0 { was = (p, Instant::now()) } was.1.elapsed().as_millis() > 400 }); let at = sh.pos(); assert!(at > 0.3 && at < 3.0, "it fades out first: {at}");
        a.send(Cmd::Clip(Some(song("two")))); until("clip two true"); a.send(Cmd::Play(true)); a.send(Cmd::Clip(Some(song("gone")))); until("clip gone false"); assert_eq!(sh.pos(), at, "the music waits, whatever happens to the clips");
        a.send(Cmd::Clip(None)); thread::sleep(Duration::from_millis(200)); assert_eq!(sh.pos(), at); a.send(Cmd::Play(true)); wait_for(|| sh.pos() > at + 0.3); assert!(sh.pos() < at + 1.5, "and goes on from there"); thread::sleep(Duration::from_millis(100)); until("clip gone false");
        assert_eq!(said, ["heard mine", "clip one true", "clip two true", "clip gone false"], "nothing else is reported");
    }

    /// A server that sends the same twenty minutes of sound to everyone, as fast as it can.
    fn long_song() -> (Api, Arc<Song>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap(); let base = format!("http://{}", listener.local_addr().unwrap()); let n = 44_100u32 * 2 * 300; let mut wav = b"RIFF".to_vec(); wav.extend((36 + n).to_le_bytes()); wav.extend(b"WAVEfmt "); wav.extend(16u32.to_le_bytes()); wav.extend([1, 0, 1, 0]); wav.extend(44_100u32.to_le_bytes()); wav.extend(88_200u32.to_le_bytes()); wav.extend([2, 0, 16, 0]); wav.extend(b"data"); wav.extend(n.to_le_bytes()); wav.resize(44 + n as usize, 9); let wav = Arc::new(wav);
        thread::spawn(move || for s in listener.incoming() { let (mut s, wav) = (s.unwrap(), wav.clone()); thread::spawn(move || { for line in BufReader::new(&mut s).lines() { if line.is_ok_and(|l| l.is_empty()) { break } } let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", wav.len()); let _ = s.write_all(&wav); }); });
        (Api::new(crate::store::Server { base, ..Default::default() }, "test".into(), Arc::default()), Arc::new(Song { id: "long".into(), suffix: "wav".into(), secs: 300.0, ..Default::default() }))
    }
    /// A sound card that runs `fast` times as fast as it should.
    fn card(sh: &Arc<Shared>, fast: f64) { let sh = sh.clone(); let t = Instant::now(); *sh.card.lock().unwrap() = Some((t, fast)); thread::spawn(move || loop { sh.clock.store(((t.elapsed().as_secs_f64() * fast) as f32).to_bits(), Relaxed); thread::sleep(Duration::from_millis(4)) }); }

    /// Someone joins in the middle, on a computer whose sound card runs a little fast, and stays level from then on, also
    /// when the other one jumps.
    #[test]
    fn listening_along_stays_level() {
        let (api, song) = long_song(); let (one, two) = (Shared::new(), Shared::new()); card(&one, 1.0); card(&two, 1.0003); let start = |sh: &Arc<Shared>| Audio::start(api.clone(), egui::Context::default(), true, sh.clone()); let (a, b) = (start(&one), start(&two));
        a.send(Cmd::Load { song: song.clone(), play: true }); a.send(Cmd::Seek(20.0)); wait_for(|| one.line().is_some_and(|l| l.pos > 20.5));
        let apart = || { let (x, y) = (one.line()?, two.line()?); let t = Instant::now(); Some(y.by(t) - x.by(t)) };
        let follow = |secs: f32, from: f32| { let (t, mut worst, mut last) = (Instant::now(), 0f64, 0.0); while t.elapsed().as_secs_f32() < secs { b.send(Cmd::Aim(one.line())); thread::sleep(Duration::from_millis(100)); if let Some(d) = apart() { last = d; if t.elapsed().as_secs_f32() > from { worst = worst.max(d.abs()) } } } println!("at most {:.2} ms apart, {:.2} ms at the end", worst * 1000.0, last * 1000.0); worst };
        b.send(Cmd::Aim(one.line())); b.send(Cmd::Load { song, play: true }); let w = follow(9.0, 5.0); assert!(w < 0.004, "{w}");
        a.send(Cmd::Seek(150.0)); let w = follow(8.0, 5.0); assert!(w < 0.004, "{w}");
        // What they show is as old as their last turn, and a busy computer may have skipped one.
        wait_for(|| two.pos() > 150.0 && (two.pos() - one.pos()).abs() < 0.1);
    }
}
