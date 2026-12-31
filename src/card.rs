//! Opens the sound card. rodio can do that too, but it doesn't say how long the sound takes from here to the speakers.
//! That is a few hundredths of a second, differs from one computer to the next, and is more for wireless headphones.
//! Two people who listen together would hear it.
use rodio::{ChannelCount, SampleRate, Source, cpal::{self, BufferSize, FromSample, SizedSample, StreamConfig, traits::{DeviceTrait, HostTrait, StreamTrait}}, mixer::Mixer};
use std::{cell::Cell, sync::{Arc, atomic::{AtomicU32, Ordering::Relaxed}}, time::{Duration, Instant}};

thread_local! { static LATE: Cell<Duration> = const { Cell::new(Duration::ZERO) }; }
/// How long it takes until what the sound card is asking for right now can be heard. Only its own thread knows.
pub fn late() -> Duration { LATE.get() }
/// When the sound card asked for more. Tests have no sound card, and what stands in for one may wake up late on a busy
/// computer. It says when it should have asked, like a real one, which knows when its sound will be heard.
pub fn asked() -> Instant { #[cfg(test)] if let Some(t) = DUE.get() { return t } Instant::now() }
#[cfg(test)]
thread_local! { static DUE: Cell<Option<Instant>> = const { Cell::new(None) }; }
#[cfg(test)]
pub fn due(t: Instant) { DUE.set(Some(t)) }
/// Nothing sensible takes longer than this.
const MOST: Duration = Duration::from_secs(3);

enum Line { Own { _s: cpal::Stream }, Theirs { _s: rodio::MixerDeviceSink } }
pub struct Card { pub mixer: Mixer, pub ch: ChannelCount, pub rate: SampleRate, _line: Line }

/// The computer's usual sound card, or any other that works. `after` gets the delay in seconds, for those on other threads.
pub fn open(after: Arc<AtomicU32>) -> Result<Card, String> {
    after.store(0, Relaxed); if let Some(c) = own(after) { return Ok(c) }
    let mut d = rodio::DeviceSinkBuilder::open_default_sink().map_err(|e| format!("I can't find anything to play sound on: {e}"))?; d.log_on_drop(false); Ok(Card { mixer: d.mixer().clone(), ch: d.config().channel_count(), rate: d.config().sample_rate(), _line: Line::Theirs { _s: d } })
}
fn own(after: Arc<AtomicU32>) -> Option<Card> {
    let d = cpal::default_host().default_output_device()?; let c = d.default_output_config().ok()?; let (ch, rate) = (ChannelCount::new(c.channels())?, SampleRate::new(c.sample_rate())?);
    let (mixer, src) = rodio::mixer::mixer(ch, rate); let to = StreamConfig { channels: ch.get(), sample_rate: rate.get(), buffer_size: BufferSize::Fixed(block(rate.get())) };
    macro_rules! any { ($($f:ident $t:ty),+) => { match c.sample_format() { $(cpal::SampleFormat::$f => run::<$t>(&d, to, src, after),)+ _ => None } } }
    let s = any!(F32 f32, F64 f64, I8 i8, I16 i16, I24 cpal::I24, I32 i32, I64 i64, U8 u8, U16 u16, U24 cpal::U24, U32 u32, U64 u64)?; s.play().ok()?; Some(Card { mixer, ch, rate, _line: Line::Own { _s: s } })
}
/// About 50 ms, as a power of two.
fn block(rate: u32) -> u32 { let n = (rate / 20).max(1); let up = n.next_power_of_two(); if up - n > n - up / 2 { up / 2 } else { up } }
fn run<T: SizedSample + FromSample<f32>>(d: &cpal::Device, c: StreamConfig, mut src: impl Source<Item = f32> + Send + 'static, after: Arc<AtomicU32>) -> Option<cpal::Stream> {
    // A sound card that went away says so hundreds of times.
    let mut said = String::new(); let grumble = move |e: cpal::Error| { let e = e.to_string(); if e != said { eprintln!("audio stream error: {e}"); said = e } };
    d.build_output_stream::<T, _, _>(c, move |out, i| {
        let t = i.timestamp(); let late = t.playback.saturating_duration_since(t.callback).min(MOST); LATE.set(late); after.store(late.as_secs_f32().to_bits(), Relaxed);
        for x in out { *x = src.next().map_or(T::EQUILIBRIUM, T::from_sample) }
    }, grumble, None).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocks_are_about_50_ms() { for (r, n) in [(44_100, 2048), (48_000, 2048), (96_000, 4096), (192_000, 8192), (8_000, 512)] { assert_eq!(block(r), n, "{r}") } }
}
