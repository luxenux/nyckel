//! Keeps a song level with the same song on another computer. No two sound cards run equally fast, so whoever listens
//! along has to be moved a little now and then: by leaping over a moment or waiting one out, or for the last few
//! thousandths of a second by playing slightly faster or slower than anyone can hear. A song that needs none of that goes
//! through untouched.
use rodio::{ChannelCount, SampleRate, Source, source::SeekError};
use std::{collections::VecDeque, f64::consts::PI, sync::{Arc, Mutex, OnceLock, atomic::{AtomicI64, AtomicU32, Ordering::Relaxed}}, time::{Duration, Instant}};

/// Samples on each side that go into one between two others, and how many places there are between two.
const ROOM: usize = 16;
const FINE: usize = 512;
/// The most it plays faster or slower. That is a thirtieth of a semitone.
pub const MOST: f64 = 0.002;
/// How fast it gets back to playing whole samples, once it is where it should be.
const HOME: f64 = 0.0005;
/// How often it looks at the clock, in samples.
const LOOK: u32 = 16;
/// How long the times the sound card asked for more are remembered.
const PAST: Duration = Duration::from_millis(2500);

/// Where a song is and where it should go. Shared between the audio thread and whoever steers.
#[derive(Default)]
pub struct Pace { speed: AtomicU32, hop: AtomicI64, spot: Mutex<Spot> }
/// `marks` says how much had been played each time the sound card asked for more, and when that could be heard. `slip` is how far the song is ahead of
/// what has been played, and `slid` the part of that which didn't come from a jump someone asked for.
#[derive(Default)]
struct Spot { marks: VecDeque<(Instant, f64)>, slip: f64, slid: f64 }
impl Spot {
    /// How much will have been played at `t`. The sound card asks at uneven times, so this takes the middle of many.
    fn played(&self, t: Instant) -> Option<f64> {
        if self.marks.len() < 5 { return None } let mut v: Vec<f64> = self.marks.iter().map(|(at, q)| q + since(t, *at)).collect(); let k = v.len() / 2; Some(*v.select_nth_unstable_by(k, f64::total_cmp).1)
    }
}
/// Seconds from `b` to `a`, which may be negative.
pub fn since(a: Instant, b: Instant) -> f64 { if a >= b { (a - b).as_secs_f64() } else { -(b - a).as_secs_f64() } }

impl Pace {
    /// Where the song is at a moment, in seconds. `None` while it isn't playing, or hasn't been for long enough to tell.
    pub fn at(&self, t: Instant) -> Option<f64> { let s = self.spot.lock().unwrap(); if s.marks.back().is_none_or(|m| since(t, m.0) > 0.5) { return None } Some(s.played(t)? + s.slip) }
    /// How far the song has been moved since the last jump someone asked for.
    pub fn slid(&self) -> f64 { self.spot.lock().unwrap().slid }
    pub fn lean(&self, by: f64) { self.speed.store((by.clamp(-MOST, MOST) as f32).to_bits(), Relaxed) }
    /// Leaps over that many samples, or waits for as many if it is less than none.
    pub fn hop(&self, n: i64) { self.hop.store(n, Relaxed) }
    pub fn hopping(&self) -> bool { self.hop.load(Relaxed) != 0 }
}

/// Weights for a sample at every one of the places between two others.
fn table() -> &'static [f32] {
    static T: OnceLock<Vec<f32>> = OnceLock::new();
    T.get_or_init(|| (0..=FINE).flat_map(|p| {
        let f = p as f64 / FINE as f64; let row: Vec<f64> = (0..ROOM * 2).map(|i| { let x = i as f64 - (ROOM as f64 - 1.0) - f; let w = x / ROOM as f64; if x.abs() < 1e-9 { 1.0 } else if w.abs() >= 1.0 { 0.0 } else { (PI * x).sin() / (PI * x) * (0.42 + 0.5 * (PI * w).cos() + 0.08 * (2.0 * PI * w).cos()) } }).collect();
        let sum: f64 = row.iter().sum(); row.into_iter().map(move |x| (x / sum) as f32)
    }).collect())
}

/// The sound dips for a moment around a leap, so there is no click.
#[derive(Clone, Copy, PartialEq)]
enum Hop { None, Out(u32), Wait(u64), In(u32) }

/// `at` is the frame in `buf` that is played next and `phase` how far beyond it. `end` is where the song ends in there,
/// once that is known. `begun` is where the song was at the last jump, `gone` what was read since then, `sent` and `all`
/// what was played since then and altogether.
pub struct Bend<S> { s: S, pace: Arc<Pace>, ch: usize, rate: u32, buf: Vec<f32>, at: usize, phase: f64, end: Option<usize>, out: Vec<f32>, k: usize, begun: f64, gone: u64, sent: u64, all: u64, look: u32, seen: Option<Instant>, hop: Hop, far: i64 }
impl<S: Source<Item = f32>> Bend<S> {
    pub fn new(s: S, pace: Arc<Pace>) -> Bend<S> {
        table(); *pace.spot.lock().unwrap() = Spot::default(); pace.hop(0); pace.lean(0.0); let (ch, rate) = (s.channels().get() as usize, s.sample_rate().get());
        let mut b = Bend { s, pace, ch, rate, buf: vec![], at: 0, phase: 0.0, end: None, out: vec![0.0; ch], k: ch, begun: 0.0, gone: 0, sent: 0, all: 0, look: 0, seen: None, hop: Hop::None, far: 0 }; b.clear(); b
    }
    fn clear(&mut self) { self.buf.clear(); self.buf.resize((ROOM - 1) * self.ch, 0.0); self.at = ROOM - 1; self.phase = 0.0; self.end = None; self.gone = 0; self.sent = 0 }
    fn dip(&self) -> u32 { (self.rate / 250).max(1) }
    /// Makes sure that there is enough to play the next frame from.
    fn fill(&mut self) {
        if self.at > 4096 { let k = self.at - (ROOM - 1); self.buf.drain(..k * self.ch); self.at -= k; if let Some(e) = &mut self.end { *e = e.saturating_sub(k) } }
        while self.end.is_none() && self.buf.len() < (self.at + ROOM + 1) * self.ch {
            let n = self.buf.len(); for _ in 0..self.ch { match self.s.next() { Some(x) => self.buf.push(x), None => { self.buf.truncate(n); self.end = Some(n / self.ch); return } } }
        }
    }
    /// Notes when the sound card asked for more, and where that found the song.
    fn note(&mut self) {
        let now = Instant::now(); let q = self.all as f64 / self.rate as f64; let song = self.begun + (self.gone as f64 + self.phase) / self.rate as f64; let slid = (self.gone as f64 + self.phase - self.sent as f64) / self.rate as f64;
        let gap = self.seen.map_or(Duration::MAX, |t| now - t); self.seen = Some(now);
        // The audio thread never waits for anyone.
        let Ok(mut s) = self.pace.spot.try_lock() else { return }; s.slip = song - q; s.slid = slid; if gap < Duration::from_micros(500) { return }
        // It was paused, or the computer couldn't keep up: what was known no longer holds.
        if gap > Duration::from_millis(300) { s.marks.clear() }
        while s.marks.front().is_some_and(|m| now - m.0 > PAST) { s.marks.pop_front(); } s.marks.push_back((now + crate::card::late(), q));
        let n = s.marks.len(); if n > 12 && let Some(mid) = s.played(now) { let off = |m: &(Instant, f64)| m.1 + since(now, m.0) - mid; let last: Vec<f64> = s.marks.iter().rev().take(5).map(off).collect(); if last.iter().all(|x| *x > 0.012) || last.iter().all(|x| *x < -0.012) { s.marks.drain(..n - 5); } }
    }
    fn frame(&mut self) -> bool {
        if self.look == 0 { self.note(); self.look = LOOK } self.look -= 1;
        if self.hop == Hop::None { let far = self.pace.hop.load(Relaxed); if far != 0 { self.far = far; self.hop = Hop::Out(self.dip()) } }
        let dip = self.dip(); let mut loud = 1.0;
        match self.hop {
            Hop::None => {}
            Hop::Out(0) => {
                if self.far > 0 { for _ in 0..self.far { self.fill(); if self.end.is_some_and(|e| self.at >= e) { break } self.at += 1; self.gone += 1 } self.hop = Hop::In(dip) } else { self.hop = Hop::Wait(self.far.unsigned_abs()) }
                loud = 0.0
            }
            Hop::Out(n) => { loud = n as f32 / dip as f32; self.hop = Hop::Out(n - 1) }
            Hop::Wait(0) => { self.hop = Hop::In(dip); loud = 0.0 }
            Hop::Wait(n) => { self.hop = Hop::Wait(n - 1); self.out.fill(0.0); self.k = 0; self.all += 1; self.sent += 1; return true }
            Hop::In(n) => { loud = 1.0 - n as f32 / dip as f32; self.hop = if n == 0 { self.look = 0; self.pace.hop(0); Hop::None } else { Hop::In(n - 1) } }
        }
        self.fill(); if self.end.is_some_and(|e| self.at >= e) { return false } let lean = f32::from_bits(self.pace.speed.load(Relaxed)) as f64;
        if lean == 0.0 && self.phase == 0.0 { self.out.copy_from_slice(&self.buf[self.at * self.ch..][..self.ch]); self.at += 1; self.gone += 1 }
        else {
            let x = self.phase * FINE as f64; let (p, f) = (x as usize, x.fract() as f32); let t = table(); let (a, b) = (&t[p * ROOM * 2..][..ROOM * 2], &t[(p + 1).min(FINE) * ROOM * 2..][..ROOM * 2]); let last = self.buf.len() / self.ch - 1; let from = self.at + 1 - ROOM;
            // Past the end the last sample goes on, so a song that runs on into the next has no edge there.
            for c in 0..self.ch { self.out[c] = (0..ROOM * 2).map(|i| self.buf[(from + i).min(last) * self.ch + c] * (a[i] + (b[i] - a[i]) * f)).sum() }
            let step = if lean != 0.0 { lean } else if self.phase > 0.5 { HOME } else { -HOME }; self.phase += 1.0 + step;
            if lean == 0.0 && (self.phase < 1.0 || self.phase >= 2.0) { self.phase = self.phase.round() } while self.phase >= 1.0 { self.phase -= 1.0; self.at += 1; self.gone += 1 }
        }
        if loud < 1.0 { for x in &mut self.out { *x *= loud } } self.k = 0; self.all += 1; self.sent += 1; true
    }
}
impl<S: Source<Item = f32>> Iterator for Bend<S> { type Item = f32; fn next(&mut self) -> Option<f32> { if self.k >= self.ch && !self.frame() { return None } self.k += 1; Some(self.out[self.k - 1]) } }
impl<S: Source<Item = f32>> Source for Bend<S> {
    fn current_span_len(&self) -> Option<usize> { None }
    fn channels(&self) -> ChannelCount { ChannelCount::new(self.ch as u16).unwrap() }
    fn sample_rate(&self) -> SampleRate { SampleRate::new(self.rate).unwrap() }
    fn total_duration(&self) -> Option<Duration> { self.s.total_duration() }
    fn try_seek(&mut self, p: Duration) -> Result<(), SeekError> { self.s.try_seek(p)?; self.clear(); self.begun = p.as_secs_f64(); self.look = 0; self.hop = Hop::None; self.pace.hop(0); Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;
    fn song(n: usize, f: impl Fn(usize) -> f32) -> SamplesBuffer { SamplesBuffer::new(ChannelCount::new(2).unwrap(), SampleRate::new(48000).unwrap(), (0..n).flat_map(|i| [f(i), -f(i)]).collect::<Vec<_>>()) }
    fn noise(i: usize) -> f32 { ((i as u64).wrapping_mul(0x9E3779B97F4A7C15) >> 40) as f32 / 16777216.0 - 0.5 }

    #[test]
    fn a_song_that_is_on_time_is_left_alone() {
        for n in [0, 1, 5, 40, 20_000] { let v: Vec<f32> = Bend::new(song(n, noise), Arc::default()).collect(); assert_eq!(v, song(n, noise).collect::<Vec<_>>(), "{n}") }
    }
    #[test]
    fn a_leap_is_as_long_as_it_says() {
        for far in [4800i64, -4800, 1, -1] {
            let pace = Arc::<Pace>::default(); let mut b = Bend::new(song(48_000, noise), pace.clone()); for _ in 0..2000 { b.next(); } pace.hop(far); let v: Vec<f32> = b.by_ref().collect(); assert!(!pace.hopping()); assert_eq!(v.len() / 2, (47_000 - far) as usize);
            // What comes afterwards is exact again, and nothing is louder than it was.
            let k = (20_000 - 1000) as usize; assert_eq!(v[k * 2], noise((20_000 + far) as usize)); assert!((pace.slid() - far as f64 / 48000.0).abs() < 1e-9, "{}", pace.slid());
        }
    }
    #[test]
    fn leaning_moves_a_song_without_a_trace() {
        let hz = 1000.0; let tone = |i: usize| (2.0 * PI * hz * i as f64 / 48000.0).sin() as f32 * 0.5;
        for lean in [MOST, -MOST] {
            let pace = Arc::<Pace>::default(); let mut b = Bend::new(song(200_000, tone), pace.clone()); pace.lean(lean); let v: Vec<f32> = b.by_ref().take(96_000).collect(); let got = pace.slid(); assert!((got - lean).abs() < 2e-6, "a second of it: {got}");
            for (i, x) in v.iter().step_by(2).enumerate().skip(100) { let want = (2.0 * PI * hz * i as f64 * (1.0 + lean) / 48000.0).sin() * 0.5; assert!((*x as f64 - want).abs() < 2e-4, "{i}: {x} {want}") }
            // Afterwards it finds its way back to whole samples.
            pace.lean(0.0); for _ in 0..4000 { b.next(); } assert_eq!(b.phase, 0.0); let (at, n) = (b.gone as usize, b.next().unwrap()); assert_eq!(n, tone(at));
        }
    }
    #[test]
    fn it_knows_where_the_song_is() {
        // A sound card that asks for 40 ms at a time, not quite evenly.
        let pace = Arc::<Pace>::default(); let mut b = Bend::new(song(480_000, noise), pace.clone()); let t0 = Instant::now(); let mut worst = 0.0f64;
        for i in 0..40u64 { let due = t0 + Duration::from_millis(i * 40 + [0, 2, 1][i as usize % 3]); std::thread::sleep(due.saturating_duration_since(Instant::now())); for _ in 0..1920 * 2 { b.next(); } if i == 12 { assert!(b.try_seek(Duration::from_secs(3)).is_ok()) } if i > 14 { let now = Instant::now(); let want = 3.0 + since(now, t0) - 13.0 * 0.04; worst = worst.max((pace.at(now).unwrap() - want).abs()) } }
        assert!(worst < 0.006, "{worst}");
    }
}
