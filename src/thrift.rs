//! Giving memory back. On most Linux systems the C library holds on to what a program has finished with, in case it
//! wants it again. Every cover that gets decoded leaves a few megabytes behind that way, and hundreds of them add up
//! to far more than Nyckel is really using. Windows and macOS see to this themselves.

/// Has large blocks go straight back to the system when they are done with. Comes before anything else, while there is only one thread.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn begin() {
    // Left to itself, the size that counts as large grows to 32 MB the first time something that big is freed.
    // Threads get a pool each, up to eight for every core, and none of them give theirs to another.
    unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, 256 << 10); libc::mallopt(libc::M_TRIM_THRESHOLD, 1 << 20); libc::mallopt(libc::M_ARENA_MAX, 4); }
}
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn begin() {}

/// The picture that every letter is drawn into once, and copied from after that. Left alone it is as wide as the graphics
/// card can take, and starts over only when it is nearly as tall. On a good card that is a gigabyte, and again as much in memory.
pub struct Letters { side: usize, most: usize, since: f64, /** How much of it was used after the last frame. */ pub full: f32 }
impl Letters {
    pub fn new() -> Letters { Letters { side: 0, most: 2048, since: 0.0, full: 0.0 } }
    /// How wide it should be for the next frame, on a screen of this scale. `card` is the most the graphics card can take, which it says only once.
    pub fn side(&mut self, card: Option<usize>, scale: f32, now: f64) -> usize {
        self.most = card.unwrap_or(self.most); let least = if scale > 1.25 { 3072 } else { 2048 };
        // egui starts it over once it is four fifths full. When that happens again soon after, what is on screen
        // needs more room than there is, and drawing the same letters over and over would be slow.
        let full = std::mem::take(&mut self.full); if full > 0.8 { self.side = if full >= 1.0 || now - self.since < 60.0 { self.side * 2 } else { least }; self.since = now }
        self.side = self.side.max(least).min(self.most); self.side
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_get_more_room_only_when_they_need_it() {
        let mut s = Letters::new(); let mut at = |full, scale, now| { s.full = full; s.side((now == 0.0).then_some(16384), scale, now) };
        assert_eq!(at(0.0, 1.0, 0.0), 2048); assert_eq!(at(0.5, 1.0, 300.0), 2048);
        // Once in a while it just starts over. Twice in a row, it grows.
        assert_eq!(at(0.81, 1.0, 400.0), 2048); assert_eq!(at(0.81, 1.0, 401.0), 4096); assert_eq!(at(0.4, 1.0, 402.0), 4096); assert_eq!(at(0.9, 1.0, 900.0), 2048);
        // More than fits at all can't wait for a second time.
        assert_eq!(at(1.0, 1.0, 2000.0), 4096); assert_eq!(at(0.1, 2.0, 2001.0), 4096);
        for i in 0..9 { at(1.0, 1.0, 2002.0 + i as f64); } assert_eq!(at(0.0, 1.0, 2100.0), 16384);
        let mut s = Letters::new(); assert_eq!(s.side(Some(8192), 2.0, 0.0), 3072); assert_eq!(s.side(None, 2.0, 0.1), 3072); let mut s = Letters::new(); assert_eq!(s.side(Some(1024), 1.0, 0.0), 1024);
    }
}
