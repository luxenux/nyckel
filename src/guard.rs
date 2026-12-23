//! Keeps files that make no sense from taking Nyckel down. Songs and pictures come from anywhere, and the libraries that
//! read them give up on a few broken ones by stopping the whole program. Here only the one file is given up on.
use rodio::{ChannelCount, SampleRate, Source, source::SeekError};
use std::{cell::Cell, io::{Read, Seek, SeekFrom}, panic::{AssertUnwindSafe, catch_unwind}, time::Duration};

thread_local! { static TRYING: Cell<bool> = const { Cell::new(false) }; }
/// Any other mistake still ends the program at once, rather than leaving it half alive.
pub fn install() { let say = std::panic::take_hook(); std::panic::set_hook(Box::new(move |i| { say(i); if !TRYING.get() { std::process::abort() } })) }
/// Does something that may stop halfway. `None` means it did.
pub fn safely<T>(f: impl FnOnce() -> T) -> Option<T> { let was = TRYING.replace(true); let r = catch_unwind(AssertUnwindSafe(f)); TRYING.set(was); r.ok() }

/// A song that ends where its file stops making sense.
pub struct Safe<S> { s: S, over: bool, ch: ChannelCount, rate: SampleRate }
impl<S: Source<Item = f32>> Safe<S> { pub fn new(s: S) -> Safe<S> { Safe { over: false, ch: s.channels(), rate: s.sample_rate(), s } } }
impl<S: Source<Item = f32>> Iterator for Safe<S> { type Item = f32; fn next(&mut self) -> Option<f32> { if self.over { return None } let s = &mut self.s; safely(|| s.next()).unwrap_or_else(|| { self.over = true; None }) } }
impl<S: Source<Item = f32>> Source for Safe<S> {
    fn current_span_len(&self) -> Option<usize> { if self.over { Some(0) } else { self.s.current_span_len() } }
    fn channels(&self) -> ChannelCount { if self.over { self.ch } else { self.s.channels() } }
    fn sample_rate(&self) -> SampleRate { if self.over { self.rate } else { self.s.sample_rate() } }
    fn total_duration(&self) -> Option<Duration> { if self.over { None } else { self.s.total_duration() } }
    fn try_seek(&mut self, p: Duration) -> Result<(), SeekError> { let no = SeekError::NotSupported { underlying_source: "a broken file" }; if self.over { return Err(no) } let s = &mut self.s; safely(|| s.try_seek(p)).unwrap_or_else(|| { self.over = true; Err(no) }) }
}

/// Whether the tables of an MP4 file are as long as they claim. The decoder makes room for them before it reads them, and
/// a damaged file can claim more than any computer has. Other files are fine.
pub fn honest(mut f: impl Read + Seek) -> bool {
    let mut top = vec![]; if f.by_ref().take(64 << 10).read_to_end(&mut top).is_err() { return true } let Some(mut at) = top.windows(4).position(|w| w == b"ftyp").and_then(|p| p.checked_sub(4)).map(|p| p as u64) else { return true };
    for _ in 0..1000 { let Some((kind, body, end)) = atom(&mut f, at) else { return true }; if &kind == b"moov" { return tables(&mut f, body, end, 0) } let Some(end) = end else { return true }; at = end } true
}
/// What an atom is, where its content starts, and where it ends unless it is the last.
fn atom(f: &mut (impl Read + Seek), at: u64) -> Option<([u8; 4], u64, Option<u64>)> {
    f.seek(SeekFrom::Start(at)).ok()?; let mut b = [0; 8]; f.read_exact(&mut b).ok()?; let (n, kind) = (u32::from_be_bytes(b[..4].try_into().unwrap()) as u64, b[4..].try_into().unwrap());
    Some(match n { 0 => (kind, at + 8, None), 1 => { let mut b = [0; 8]; f.read_exact(&mut b).ok()?; (kind, at + 16, Some(at.checked_add(u64::from_be_bytes(b).max(16))?)) } n => (kind, at + 8, Some(at.checked_add(n.max(8))?)) })
}
fn tables<F: Read + Seek>(f: &mut F, from: u64, to: Option<u64>, deep: u8) -> bool {
    let mut at = from; for _ in 0..10_000 {
        if to.is_some_and(|t| at >= t) { return true } let Some((kind, body, end)) = atom(f, at) else { return true }; let end = end.or(to);
        // A number of entries, and how many bytes each takes in the file.
        let each = match &kind { b"stco" => 4, b"co64" | b"stts" => 8, b"stsc" => 12, b"stsz" => 4, _ => 0 };
        if each > 0 { let mut b = [0; 12]; if f.read_exact(&mut b).is_err() { return true } let n = |i: usize| u32::from_be_bytes(b[i..i + 4].try_into().unwrap()) as u64; let (n, head) = if &kind == b"stsz" { (if n(4) == 0 { n(8) } else { 0 }, 12) } else { (n(4), 8) }; if n * each > end.map_or(1 << 30, |e| e.saturating_sub(body + head)) { return false } }
        // Apple Lossless says how long its blocks are, 4096 as a rule, and gets as much room.
        if &kind == b"stsd" { let mut b = vec![]; let n = end.map_or(1 << 16, |e| e.saturating_sub(body).min(1 << 16)); if f.by_ref().take(n).read_to_end(&mut b).is_err() { return true } if b.windows(12).any(|w| &w[..4] == b"alac" && u32::from_be_bytes(w[8..].try_into().unwrap()) > 1 << 16) { return false } }
        // Nothing inside is bigger than what it is in.
        if let (Some(e), Some(t)) = (end, to) && e > t { return false }
        if deep < 6 && [b"trak", b"mdia", b"minf", b"stbl", b"udta", b"ilst"].contains(&&kind) && !tables(f, body, end, deep + 1) { return false } let Some(end) = end else { return true }; at = end
    } false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn wrap(kind: &[u8; 4], body: &[u8]) -> Vec<u8> { let mut v = (body.len() as u32 + 8).to_be_bytes().to_vec(); v.extend(kind); v.extend(body); v }
    fn mp4(table: &[u8]) -> Vec<u8> { let mut v = wrap(b"ftyp", b"M4A \0\0\0\0"); v.extend(wrap(b"free", &[0; 9])); v.extend(wrap(b"moov", &wrap(b"trak", &wrap(b"mdia", &wrap(b"minf", &wrap(b"stbl", table)))))); v }
    fn table(kind: &[u8; 4], n: u32, real: usize) -> Vec<u8> { let mut b = vec![0; 4]; if kind == b"stsz" { b.extend([0; 4]) } b.extend(n.to_be_bytes()); b.extend(vec![1; real]); wrap(kind, &b) }

    #[test]
    fn tables_that_claim_too_much_are_noticed() {
        for (k, each) in [(b"stco", 4), (b"co64", 8), (b"stts", 8), (b"stsc", 12), (b"stsz", 4)] { assert!(honest(Cursor::new(mp4(&table(k, 100, 100 * each))))); assert!(!honest(Cursor::new(mp4(&table(k, 101, 100 * each))))); assert!(!honest(Cursor::new(mp4(&table(k, u32::MAX, 40))))) }
        let mut long = mp4(&table(b"stco", 1, 4)); let i = long.windows(4).position(|w| w == b"stbl").unwrap(); long[i - 4] = 0x7f; assert!(!honest(Cursor::new(long)));
        let alac = |frames: u32| { let mut b = b"alac\0\0\0\0".to_vec(); b.extend(frames.to_be_bytes()); b.extend([0; 24]); mp4(&wrap(b"stsd", &b)) }; assert!(honest(Cursor::new(alac(4096))) && !honest(Cursor::new(alac(0xFF00_1000))));
        for v in [vec![], b"fLaC".to_vec(), b"ftyp".to_vec(), vec![0; 100_000], wrap(b"ftyp", b""), mp4(&[]), mp4(&[0; 7])] { assert!(honest(Cursor::new(v))) }
    }
    /// Goes well for a while, and then doesn't.
    struct Broken(usize);
    impl Iterator for Broken { type Item = f32; fn next(&mut self) -> Option<f32> { self.0 += 1; assert!(self.0 < 100, "broken file"); Some(0.5) } }
    impl Source for Broken { fn current_span_len(&self) -> Option<usize> { None } fn channels(&self) -> ChannelCount { ChannelCount::new(2).unwrap() } fn sample_rate(&self) -> SampleRate { SampleRate::new(44100).unwrap() } fn total_duration(&self) -> Option<Duration> { None } fn try_seek(&mut self, _: Duration) -> Result<(), SeekError> { panic!("broken file") } }
    #[test]
    fn a_broken_song_only_ends() { let mut s = Safe::new(Broken(0)); assert_eq!(s.by_ref().count(), 99); assert_eq!((s.next(), s.channels().get()), (None, 2)); let mut s = Safe::new(Broken(0)); assert!(s.try_seek(Duration::ZERO).is_err()); assert_eq!(s.next(), None); assert!(!TRYING.get()); }
}
