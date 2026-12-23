//! Converts a song to the sample rate of the sound card. The usual shortcut, drawing straight lines
//! between samples, dulls high notes and adds false ones. This uses a long windowed sinc instead.
use rodio::{ChannelCount, SampleRate, Source, source::SeekError};
use std::time::Duration;

/// Zero crossings on each side of the filter, and the shape of its window (about 100 dB of rejection).
const REACH: f64 = 64.0;
const BETA: f64 = 10.0;

pub struct Rate<S> { s: S, to: SampleRate, from: u32, ch: usize, up: usize, down: usize, half: usize, table: Vec<f32>, buf: Vec<Vec<f32>>, at: usize, phase: usize, left: Option<usize>, out: Vec<f32>, sent: usize, ready: bool }

impl<S: Source<Item = f32>> Rate<S> {
    pub fn new(s: S, to: SampleRate) -> Self { let mut r = Rate { s, to, from: 0, ch: 1, up: 1, down: 1, half: 1, table: vec![], buf: vec![], at: 0, phase: 0, left: None, out: vec![], sent: 0, ready: false }; r.shape(); r }
    /// Builds the filter for the source's current rate: one row of weights for every position between two samples.
    fn shape(&mut self) {
        self.ch = self.s.channels().get() as usize; self.buf = vec![vec![]; self.ch]; self.ready = false; let from = self.s.sample_rate().get(); if from == self.from { return }
        // A file can claim any rate at all. Beyond what sound is ever stored in, or where the filter would grow to
        // hundreds of megabytes, the nearest round one has to do.
        self.from = from; let to = self.to.get(); let from = from.clamp(1000, 1_536_000); let from = if to / gcd(from, to) > 4000 { (from + 50) / 100 * 100 } else { from }; let g = gcd(from, to); (self.up, self.down) = ((to / g) as usize, (from / g) as usize);
        // The highest note that fits both rates, less room for the filter to fall off.
        let cut = (to as f64 / from as f64).min(1.0) * 0.955; self.half = (REACH / cut).ceil() as usize; let n = self.half * 2; self.table = Vec::with_capacity(self.up * n);
        for p in 0..self.up {
            let f = p as f64 / self.up as f64; let row: Vec<f64> = (0..n).map(|i| { let x = i as f64 - (self.half as f64 - 1.0) - f; let w = x / self.half as f64; if w.abs() >= 1.0 { 0.0 } else { sinc(x * cut) * bessel(BETA * (1.0 - w * w).sqrt()) } }).collect();
            let sum: f64 = row.iter().sum(); self.table.extend(row.iter().map(|x| (x / sum) as f32));
        }
    }
    fn pull(&mut self) {
        let k = self.buf[0].len();
        if self.left.is_none() { for c in 0..self.ch { match self.s.next() { Some(x) => self.buf[c].push(x), None => { for b in &mut self.buf { b.truncate(k) } self.left = Some(k); break } } } }
        // Past the end the wave is mirrored through its last sample, so an album that runs on has no edge to click on.
        if let Some(end) = self.left { for b in &mut self.buf { let x = if end == 0 { 0.0 } else { 2.0 * b[end - 1] - b[(end - 1).saturating_sub(k + 1 - end)] }; b.push(x) } }
    }
    fn begin(&mut self) {
        for b in &mut self.buf { b.clear() } (self.at, self.phase, self.left, self.ready) = (0, 0, None, true); self.out.clear(); self.sent = 0;
        for _ in 0..=self.half { self.pull() } let h = self.half - 1; for b in &mut self.buf { let first = b[0]; let mut v: Vec<f32> = (1..=h).rev().map(|i| 2.0 * first - b[i]).collect(); v.append(b); *b = v } if let Some(l) = &mut self.left { *l += h }
    }
    fn frame(&mut self) -> bool {
        let n = self.half * 2; while self.buf[0].len() < self.at + n { self.pull() } if self.left.is_some_and(|l| self.at + self.half > l) { return false }
        let row = &self.table[self.phase * n..][..n]; self.out.clear(); self.sent = 0; for b in &self.buf { self.out.push(dot(&b[self.at..][..n], row)) }
        self.phase += self.down; while self.phase >= self.up { self.phase -= self.up; self.at += 1 }
        if self.at > 8192 { let k = self.at; for b in &mut self.buf { b.drain(..k); } self.at = 0; if let Some(l) = &mut self.left { *l = l.saturating_sub(k) } } true
    }
}
impl<S: Source<Item = f32>> Iterator for Rate<S> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.sent >= self.out.len() { if !self.ready { self.begin() } if !self.frame() { return None } }
        self.sent += 1; Some(self.out[self.sent - 1])
    }
}
impl<S: Source<Item = f32>> Source for Rate<S> {
    fn current_span_len(&self) -> Option<usize> { None }
    fn channels(&self) -> ChannelCount { self.s.channels() }
    fn sample_rate(&self) -> SampleRate { self.to }
    fn total_duration(&self) -> Option<Duration> { self.s.total_duration() }
    fn try_seek(&mut self, p: Duration) -> Result<(), SeekError> { self.s.try_seek(p)?; self.out.clear(); self.sent = 0; self.shape(); Ok(()) }
}

fn gcd(a: u32, b: u32) -> u32 { if b == 0 { a } else { gcd(b, a % b) } }
fn sinc(x: f64) -> f64 { if x.abs() < 1e-9 { 1.0 } else { let p = std::f64::consts::PI * x; p.sin() / p } }
fn bessel(x: f64) -> f64 { let (mut s, mut t, mut k) = (1.0, 1.0, 1.0); while t > s * 1e-12 { t *= (x / 2.0 / k) * (x / 2.0 / k); s += t; k += 1.0 } s }
/// Eight running sums, so the compiler can use the wide registers.
fn dot(a: &[f32], b: &[f32]) -> f32 { let mut s = [0f32; 8]; let (x, y) = (a.chunks_exact(8), b.chunks_exact(8)); let rest: f32 = x.remainder().iter().zip(y.remainder()).map(|(a, b)| a * b).sum(); for (x, y) in x.zip(y) { for i in 0..8 { s[i] += x[i] * y[i] } } s.iter().sum::<f32>() + rest }

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::{buffer::SamplesBuffer, source::UniformSourceIterator};
    fn tone(hz: f64, rate: u32, n: usize, from: usize) -> SamplesBuffer { SamplesBuffer::new(ChannelCount::new(2).unwrap(), SampleRate::new(rate).unwrap(), (from..from + n).flat_map(|i| { let x = (std::f64::consts::TAU * hz * i as f64 / rate as f64).sin() as f32 * 0.5; [x, x] }).collect::<Vec<_>>()) }
    /// Level of the note itself, and of everything that isn't the note, both in dB against what went in.
    fn judge(v: &[f32], hz: f64, rate: u32) -> (f64, f64) {
        let v: Vec<f64> = v.iter().step_by(2).map(|x| *x as f64).collect(); let v = &v[2000..v.len() - 2000]; let w = std::f64::consts::TAU * hz / rate as f64; let (mut a, mut b, mut cc, mut ss, mut cs) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (i, x) in v.iter().enumerate() { let (s, c) = (w * i as f64).sin_cos(); a += x * c; b += x * s; cc += c * c; ss += s * s; cs += c * s } let d = cc * ss - cs * cs; let (p, q) = ((a * ss - b * cs) / d, (b * cc - a * cs) / d);
        let rest: f64 = v.iter().enumerate().map(|(i, x)| { let (s, c) = (w * i as f64).sin_cos(); (x - p * c - q * s).powi(2) }).sum::<f64>() / v.len() as f64; (20.0 * ((p * p + q * q).sqrt() / 0.5).log10(), 10.0 * (rest / 0.125).log10())
    }
    #[test] fn keeps_notes_clean() {
        for (from, to) in [(44100, 48000), (96000, 48000), (192000, 48000), (48000, 44100), (44100, 96000)] { for hz in [1000.0, 10000.0, 18000.0] {
            let r = SampleRate::new(to).unwrap(); let new: Vec<f32> = Rate::new(tone(hz, from, from as usize, 0), r).collect(); assert_eq!(new.len(), to as usize * 2, "same length"); let (l, n) = judge(&new, hz, to);
            let old: Vec<f32> = UniformSourceIterator::new(tone(hz, from, from as usize, 0), ChannelCount::new(2).unwrap(), r).collect(); let (ol, on) = judge(&old, hz, to);
            println!("{from:6} to {to:5}, {hz:5} Hz: note {l:6.2} dB, noise {n:6.1} dB   (before: note {ol:6.2} dB, noise {on:6.1} dB)"); assert!(l.abs() < 0.05 && n < -90.0);
        } }
    }
    #[test] fn albums_run_on() {
        let r = SampleRate::new(48000).unwrap(); let k = 44100; let mut v: Vec<f32> = Rate::new(tone(441.5, k, k as usize, 0), r).collect(); v.extend(Rate::new(tone(441.5, k, k as usize, k as usize), r)); let (_, n) = judge(&v, 441.5, 48000); println!("across the join: {n:.1} dB"); assert!(n < -70.0 && v.len() == 192000);
    }
    /// A file can claim any rate. The filter stays small, and sound still comes out.
    #[test] fn absurd_rates() { let t = std::time::Instant::now(); for from in [1, 7, 47999, 44101, 767_999, 1_000_003, u32::MAX] { for to in [8000, 44100, 48000, 192_000] { let r = Rate::new(tone(300.0, from, 60_000, 0), SampleRate::new(to).unwrap()); assert!(r.table.len() < 6 << 20, "{from} to {to}: {}", r.table.len()); assert!(r.take(1000).all(|x| x.is_finite())) } } assert!(t.elapsed().as_secs() < 100); }
    #[test] fn odd_input() { let r = SampleRate::new(48000).unwrap(); for n in [0, 1, 2, 30, 200] { assert_eq!(Rate::new(tone(300.0, 44100, n, 0), r).count() / 2, (n * 160).div_ceil(147), "{n}") } let mut x = Rate::new(tone(1000.0, 44100, 44100, 0), r); for _ in 0..9000 { x.next(); } x.try_seek(Duration::from_millis(500)).unwrap(); assert_eq!(x.count() / 2, 24000); }
}
