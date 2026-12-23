//! The equalizer: ten bands, one filter for everything that plays, right before the sound card. That way it
//! carries on across gapless joins and crossfades. Switched off or flat, it passes the sound on untouched.
use rodio::{ChannelCount, SampleRate, Source, source::SeekError};
use std::{f64::consts::{PI, SQRT_2, TAU}, sync::{Arc, Mutex, atomic::{AtomicU32, Ordering::Relaxed}}, time::Duration};

pub const N: usize = 10;
/// The middle of each band, an octave apart, and how far a band goes up or down in decibels.
pub const HZ: [f32; N] = [31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
pub const NAMES: [&str; N] = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
pub const MOST: f32 = 12.0;
pub type Gains = [f32; N];
pub const PRESETS: [(&str, Gains); 5] = [
    ("Flat", [0.0; N]), ("Bass", [6.0, 5.5, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), ("Warm", [2.0, 3.0, 3.0, 2.0, 1.0, 0.0, -1.0, -2.0, -2.5, -3.0]),
    ("Voice", [-5.0, -4.0, -2.0, 0.0, 2.0, 3.0, 3.5, 2.0, 0.0, -1.0]), ("Bright", [-1.0, -1.0, 0.0, 0.0, 0.0, 1.0, 2.0, 3.5, 4.5, 5.0]),
];
pub fn flat(g: &Gains) -> bool { g.iter().all(|x| x.abs() < 0.05) }

/// Filters for one setting of the sliders at one sample rate.
pub struct Curve { f: [[f64; 5]; N], rate: f64, pre: f64 }
impl Curve {
    pub fn new(rate: u32, want: &Gains) -> Curve {
        let rate = rate as f64; let mut c = Curve { f: [[1.0, 0.0, 0.0, 0.0, 0.0]; N], rate, pre: 1.0 }; let mut g = want.map(f64::from);
        // Neighbouring bands reach into each other. Turn each one until the sum is what the sliders say.
        for _ in 0..40 { for i in 0..N { c.f[i] = band(rate, i, g[i]) } let mut off = 0.0f64; for i in 0..N { if fits(rate, i) { let e = want[i] as f64 - c.db(HZ[i] as f64); off = off.max(e.abs()); g[i] = (g[i] + 0.7 * e).clamp(-30.0, 30.0) } } if off < 0.005 { break } }
        // Whatever the loudest spot gains is taken off the whole, so a boost can't distort.
        let top = (0..=240).map(|i| 16.0 * 2f64.powf(i as f64 / 23.0)).filter(|f| *f < rate * 0.499).map(|f| c.db(f)).fold(0.0, f64::max); c.pre = 10f64.powf(-top / 20.0); c
    }
    /// How much the filters add at `hz`, in decibels, before the overall level is lowered.
    pub fn db(&self, hz: f64) -> f64 {
        let w = TAU * hz / self.rate; let (s1, c1) = w.sin_cos(); let (s2, c2) = (2.0 * w).sin_cos();
        self.f.iter().map(|[b0, b1, b2, a1, a2]| { let p = |x: f64, y: f64, z: f64| (x + y * c1 + z * c2).powi(2) + (y * s1 + z * s2).powi(2); 10.0 * (p(*b0, *b1, *b2) / p(1.0, *a1, *a2)).log10() }).sum()
    }
}
fn fits(rate: f64, i: usize) -> bool { (HZ[i] as f64) < rate * 0.45 }
/// One band as a second-order filter: a bell, or for the highest band a shelf that holds up to the top.
fn band(rate: f64, i: usize, db: f64) -> [f64; 5] {
    if !fits(rate, i) || db.abs() < 1e-4 { return [1.0, 0.0, 0.0, 0.0, 0.0] } let a = 10f64.powf(db / 40.0);
    let (b, d) = if i < N - 1 { let w = TAU * HZ[i] as f64 / rate; let q = w.sin() / (2.0 * 1.1); let k = -2.0 * w.cos(); ([1.0 + q * a, k, 1.0 - q * a], [1.0 + q / a, k, 1.0 - q / a]) } else {
        let w = 2.0 * PI * (HZ[i] as f64 / SQRT_2) / rate; let c = w.cos(); let t = 2.0 * a.sqrt() * w.sin() / SQRT_2; let (p, m) = (a + 1.0, a - 1.0);
        ([a * (p + m * c + t), -2.0 * a * (m + p * c), a * (p + m * c - t)], [p - m * c + t, 2.0 * (m - p * c), p - m * c - t])
    };
    [b[0] / d[0], b[1] / d[0], b[2] / d[0], d[1] / d[0], d[2] / d[0]]
}

/// Where the sliders leave a new curve for the sound to pick up.
#[derive(Default)]
pub struct Desk { set: Mutex<Option<Arc<Curve>>>, turn: AtomicU32 }
impl Desk { pub fn put(&self, c: Option<Curve>) { *self.set.lock().unwrap() = c.map(Arc::new); self.turn.fetch_add(1, Relaxed); } }

const WIDE: usize = 8;
/// A curve at work: the filters, and what they remember of each channel.
#[derive(Clone)]
struct Bank { c: Option<Arc<Curve>>, mem: [[[f64; 2]; N]; WIDE] }
impl Bank {
    fn run(&mut self, ch: usize, x: f32) -> f32 {
        let Some(c) = &self.c else { return x }; let Some(mem) = self.mem.get_mut(ch) else { return x }; let mut x = x as f64 * c.pre;
        for ([b0, b1, b2, a1, a2], m) in c.f.iter().zip(mem) { let y = b0 * x + m[0]; m[0] = b1 * x - a1 * y + m[1]; m[1] = b2 * x - a2 * y; x = y } x as f32
    }
}

pub struct Eq<S> { s: S, desk: Arc<Desk>, seen: u32, now: Bank, next: Option<(Bank, f32)>, step: f32, over: f32, still: f32, out: Vec<f32>, sent: usize }
impl<S: Source<Item = f32>> Eq<S> {
    pub fn new(s: S, desk: Arc<Desk>) -> Self { let now = Bank { c: desk.set.lock().unwrap().clone(), mem: [[[0.0; 2]; N]; WIDE] }; let (seen, step, ch) = (desk.turn.load(Relaxed), 50.0 / s.sample_rate().get() as f32, s.channels().get() as usize); Eq { s, desk, seen, now, next: None, step, over: 1.0, still: 0.0, out: vec![0.0; ch], sent: ch } }
    fn frame(&mut self) {
        // With nothing playing there is no sound to pass on, but the line to the sound card stays open.
        self.sent = 0; for o in &mut self.out { *o = self.s.next().unwrap_or(0.0) }
        // A new curve fades in over a fiftieth of a second. Moving a slider makes no click.
        if self.next.is_none() { let t = self.desk.turn.load(Relaxed); if t != self.seen && let Ok(c) = self.desk.set.try_lock() { self.seen = t; self.next = Some((Bank { c: c.clone(), mem: self.now.mem }, 0.0)) } }
        if self.now.c.is_none() && self.next.is_none() { return } let mut top = 0f32;
        // After three seconds of nothing at all, the filters have died away and can rest until there is sound again.
        self.still = if self.out.iter().all(|x| *x == 0.0) { (self.still + self.step).min(200.0) } else { 0.0 }; if self.still > 150.0 && self.next.is_none() { self.now.mem = [[[0.0; 2]; N]; WIDE]; return }
        if let Some((b, k)) = &mut self.next { *k += self.step; for (i, o) in self.out.iter_mut().enumerate() { let (x, y) = (self.now.run(i, *o), b.run(i, *o)); *o = x + (y - x) * k.min(1.0); top = top.max(o.abs()) } if *k >= 1.0 { let (b, _) = self.next.take().unwrap(); self.now = b; if self.now.c.is_none() { self.now.mem = [[[0.0; 2]; N]; WIDE] } } }
        else { for (i, o) in self.out.iter_mut().enumerate() { *o = self.now.run(i, *o); top = top.max(o.abs()) } }
        // Very loud masters can still peak a little past full scale. Ease those down instead of clipping them.
        self.over = top.max(1.0 + (self.over - 1.0) * (1.0 - self.step * 0.2)); if self.over > 1.0 { for o in &mut self.out { *o /= self.over } }
    }
}
impl<S: Source<Item = f32>> Iterator for Eq<S> { type Item = f32; fn next(&mut self) -> Option<f32> { if self.sent >= self.out.len() { self.frame() } self.sent += 1; Some(self.out[self.sent - 1]) } }
impl<S: Source<Item = f32>> Source for Eq<S> {
    fn current_span_len(&self) -> Option<usize> { None }
    fn channels(&self) -> ChannelCount { self.s.channels() }
    fn sample_rate(&self) -> SampleRate { self.s.sample_rate() }
    fn total_duration(&self) -> Option<Duration> { None }
    fn try_seek(&mut self, _: Duration) -> Result<(), SeekError> { Err(SeekError::NotSupported { underlying_source: "Eq" }) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;
    fn sound(v: Vec<f32>, rate: u32) -> SamplesBuffer { SamplesBuffer::new(ChannelCount::new(2).unwrap(), SampleRate::new(rate).unwrap(), v) }
    fn tone(hz: f64, rate: u32, n: usize, a: f64) -> Vec<f32> { (0..n).flat_map(|i| { let x = ((TAU * hz * i as f64 / rate as f64).sin() * a) as f32; [x, x] }).collect() }
    fn desk(rate: u32, g: &Gains) -> Arc<Desk> { let d = Desk::default(); d.put(Some(Curve::new(rate, g))); Arc::new(d) }
    /// Level of a tone in what came out, in dB against what went in, once the filters have settled.
    fn level(hz: f64, rate: u32, g: &Gains) -> f64 { let n = rate as usize; let v: Vec<f32> = Eq::new(sound(tone(hz, rate, n, 0.25), rate), desk(rate, g)).take(n * 2).collect(); let (mut a, mut b) = (0.0, 0.0); let from = n / 2; let whole = ((n - from) as f64 * hz / rate as f64).floor() / hz * rate as f64; for i in 0..whole as usize { let (s, c) = (TAU * hz * (i + from) as f64 / rate as f64).sin_cos(); let x = v[(i + from) * 2] as f64; a += x * s; b += x * c } 20.0 * ((a * a + b * b).sqrt() * 2.0 / whole / 0.25).log10() }
    #[test] fn sounds_like_the_sliders_say() {
        let odd: Gains = [12.0, -6.0, 3.0, 0.0, -12.0, 5.0, 9.0, -3.0, 6.0, -8.0]; let all = PRESETS.iter().map(|p| p.1).chain([odd, [12.0; N], [-12.0; N]]); let mut worst = 0f64;
        for g in all { for rate in [44100, 48000, 96000, 192000] { let pre = 20.0 * Curve::new(rate, &g).pre.log10(); for i in 0..N { let off = level(HZ[i] as f64, rate, &g) - pre - g[i] as f64; worst = worst.max(off.abs()); assert!(off.abs() < 0.1, "{} Hz at {rate}: off by {off:.2} dB with {g:?}", HZ[i]) } } }
        println!("largest error at any slider: {worst:.3} dB");
    }
    #[test] fn never_louder_than_the_original() { for g in PRESETS.iter().map(|p| p.1).chain([[12.0; N]]) { for i in 0..60 { let hz = 20.0 * 2f64.powf(i as f64 / 6.02); let l = level(hz, 48000, &g); assert!(l < 0.05, "{hz:.0} Hz came out {l:.2} dB louder") } } }
    #[test] fn nothing_past_full_scale() { let mut s = 1u32; let v: Vec<f32> = (0..192000).map(|_| { s ^= s << 13; s ^= s >> 17; s ^= s << 5; if s & 1 == 0 { 1.0 } else { -1.0 } }).collect(); for g in PRESETS.iter().map(|p| p.1) { let top = Eq::new(sound(v.clone(), 48000), desk(48000, &g)).take(192000).fold(0f32, |a, x| a.max(x.abs())); assert!(top <= 1.0, "{top}") } }
    #[test] fn off_changes_nothing() { let v = tone(997.0, 48000, 48000, 0.9); let e = Eq::new(sound(v.clone(), 48000), Arc::new(Desk::default())); assert!(e.take(v.len()).zip(&v).all(|(a, b)| a.to_bits() == b.to_bits())); let d = desk(48000, &PRESETS[1].1); let mut e = Eq::new(sound(tone(997.0, 48000, 96000, 0.9), 48000), d.clone()); for _ in 0..20000 { e.next(); } d.put(None); let after: Vec<f32> = e.skip(4000).take(v.len()).collect(); assert!(after.iter().zip(&tone(997.0, 48000, 96000, 0.9)[24000..]).all(|(a, b)| a.to_bits() == b.to_bits())) }
    /// Moves every slider while a low note plays. A click would show as a jump the note itself never makes.
    #[test] fn moving_makes_no_click() {
        let d = desk(48000, &[0.0; N]); let mut e = Eq::new(sound(tone(110.0, 48000, 96000, 0.5), 48000), d.clone()); let mut v = vec![]; for k in 0..60 { let x = (k as f32 * 0.7).sin() * 12.0; d.put(if k % 9 == 8 { None } else { Some(Curve::new(48000, &[x, -x, x, 0.0, x, -x, 0.0, x, -x, x])) }); for _ in 0..1500 { v.push(e.next().unwrap()); e.next(); } }
        let bend = v.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).fold(0f32, f32::max); let own = 0.5 * (std::f32::consts::TAU * 110.0 / 48000.0).powi(2); println!("sharpest bend {bend:.6}, the note's own {own:.6}"); assert!(bend < own * 8.0);
    }
    #[test] fn wakes_up_after_a_silence() { let t = tone(440.0, 48000, 9600, 0.5); let mut v = t.clone(); v.extend(vec![0.0; 48000 * 2 * 5]); v.extend(&t); let g = PRESETS[1].1; let o: Vec<f32> = Eq::new(sound(v.clone(), 48000), desk(48000, &g)).take(v.len()).collect(); let again = v.len() - t.len(); assert!(o[..t.len()] == o[again..] && o[again - 9600..again].iter().all(|x| *x == 0.0)) }
    #[test] fn silence_when_nothing_plays() { let (_m, src) = rodio::mixer::mixer(ChannelCount::new(2).unwrap(), SampleRate::new(48000).unwrap()); assert!(Eq::new(src, desk(48000, &PRESETS[1].1)).take(5000).all(|x| x == 0.0)) }
}
