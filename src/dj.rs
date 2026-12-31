//! Keeps the music going. When the queue runs out it adds songs from the library that go well with what just played.
use crate::{api::{Api, Song}, app::{App, Msg, Page, QItem, Repeat}, find::fold};
use std::{collections::{HashMap, HashSet, VecDeque}, sync::Arc};

/// How many songs it adds at a time.
const SET: usize = 8;
/// `asked` is the place in the queue it last looked for songs from, `busy` while it does, and `waits` when they should
/// start as soon as they are there. `past` is what has played lately. `rolling` means Nyckel moved on to the song by itself.
#[derive(Default)]
pub struct Dj { asked: u64, busy: bool, pub waits: bool, past: VecDeque<String>, pub rolling: bool }

/// Different releases of a song are still the same song.
fn same(s: &Song) -> String { format!("{}|{}", fold(&s.artist), fold(s.title.split(['(', '[']).next().unwrap_or(&s.title))) }
/// Chooses from `found`, which starts with what fits best. `liked` says how fond someone is of a song, `heard` holds
/// what was on lately, oldest first, and `rand` gives numbers from 0 to 1.
fn pick(from: &Song, found: &[Arc<Song>], heard: &[String], queued: &[Arc<Song>], liked: impl Fn(&Song) -> f32, mut rand: impl FnMut() -> f32) -> Vec<Arc<Song>> {
    let mut known: HashSet<String> = queued.iter().map(|s| same(s)).collect(); known.insert(same(from)); let late: HashMap<&String, usize> = heard.iter().rev().enumerate().map(|(i, s)| (s, i)).collect();
    let mut left: Vec<(f32, Arc<Song>)> = vec![]; let n = found.len().max(1) as f32;
    for (i, s) in found.iter().enumerate() {
        // Skits and hour-long mixes break the flow.
        if !s.live.is_empty() || s.secs > 0.0 && !(45.0..=1200.0).contains(&s.secs) || !known.insert(same(s)) { continue }
        let again = late.get(&s.id).map_or(0.0, |&k| 6.0 - 4.0 * k as f32 / heard.len() as f32); let genre = if !s.genre.is_empty() && fold(&s.genre) == fold(&from.genre) { 0.25 } else { 0.0 };
        left.push((1.0 - i as f32 / n + genre + liked(s) + rand() * 0.5 - again, s.clone()));
    }
    left.sort_by(|a, b| b.0.total_cmp(&a.0)); let mut out: Vec<Arc<Song>> = vec![];
    // An artist comes twice at most and never twice in a row, as long as there are others.
    for most in [2, usize::MAX] { while out.len() < SET {
        let last = out.last().map_or(&from.artist, |s| &s.artist).clone(); let ok = |s: &Song| s.artist != last && out.iter().filter(|o| o.artist == s.artist).count() < most;
        let Some(i) = left.iter().position(|x| ok(&x.1)).or_else(|| if most > 2 && !left.is_empty() { Some(0) } else { None }) else { break }; let s = left.remove(i).1; out.push(s);
    } }
    out
}
/// Songs from the library that go with this one, the best first.
fn look(a: &Api, from: &Song) -> Result<Vec<Arc<Song>>, String> {
    let mut v = a.similar(from)?; v.retain(|s| s.id != from.id && !a.downloads_on_demand(s));
    if v.len() < SET * 3 { v.extend(a.random(50).unwrap_or_default()); v.retain(|s| !a.downloads_on_demand(s)) } Ok(v)
}

impl Dj { /// Whether nothing has played yet.
    pub fn fresh(&self) -> bool { self.past.is_empty() } }
impl App {
    /// Whether the DJ takes over once the queue is through.
    fn dj_on(&self) -> bool { self.cfg.dj && self.with.along().is_none() && self.repeat == Repeat::Off && !self.live() }
    /// Looks for more songs, once for every song the queue ends with.
    pub fn dj_ask(&mut self) {
        let Some(q) = self.queue.get(self.qi).filter(|_| self.dj_on()) else { return }; if self.dj.busy || self.dj.asked == q.uid { return } self.dj.asked = q.uid; self.dj.busy = true;
        // It builds on what someone chose, so it doesn't drift away from that with every set.
        let uid = q.uid; let own = self.queue[..=self.qi].iter().rev().find(|q| !q.dj).map(|q| q.song.clone()).filter(|_| self.rand() < 0.5); let from = own.unwrap_or_else(|| q_song(&self.queue[self.qi])); self.net.aside(move |a| Msg::Dj(uid, look(a, &from)));
    }
    pub fn dj_found(&mut self, uid: u64, r: Result<Vec<Arc<Song>>, String>) {
        self.dj.busy = false; let waits = std::mem::take(&mut self.dj.waits); let Some(now) = self.queue.get(self.qi).filter(|_| self.dj_on()).cloned() else { return };
        if now.uid != uid { self.dj.waits = waits; return self.dj_ask() } if self.next_index(false).is_some() { return }
        let found = r.unwrap_or_default(); let mut heard: Vec<String> = self.queue[..self.qi].iter().map(|q| q.song.id.clone()).filter(|x| !self.dj.past.contains(x)).collect(); heard.extend(self.dj.past.iter().cloned()); let queued: Vec<_> = self.queue.iter().skip(self.qi).map(|q| q.song.clone()).collect(); let mut dice: Vec<f32> = found.iter().map(|_| self.rand()).collect();
        let v = pick(&now.song, &found, &heard, &queued, |s| if self.starred(s) { 0.4 } else { 0.0 } + match s.rating { 0 => 0.0, r => (r as f32 - 3.0) * 0.2 }, || dice.pop().unwrap_or(0.5));
        if v.is_empty() { if waits { self.note("That's all the music I could find. What a run :)") } return }
        for s in &v { let mut q = self.item(s); q.dj = true; self.queue.push(q) } self.nexted = None; self.dirty = true;
        if waits && let Some(i) = self.next_index(false) { self.start(i); self.dj.rolling = true }
    }
    /// Asked for the next song at the end of the queue.
    pub fn dj_more(&mut self) { if self.song().is_none() { return } self.dj_ask(); self.dj.waits = self.dj.busy && self.dj_on() }
    /// Remembers a song so it doesn't come back too soon.
    pub fn dj_note(&mut self, id: &str) { self.dj.past.retain(|x| x != id); self.dj.past.push_back(id.into()); if self.dj.past.len() > 100 { self.dj.past.pop_front(); } }
    /// The queue is through. The DJ goes on from here, now or as soon as it has found something.
    pub fn run_out(&mut self) {
        self.playing = false; self.cued = Some(0.0); self.dj_ask(); if self.dj.busy && self.dj_on() { self.dj.waits = true; return }
        if self.qi + 1 < self.queue.len() { self.note("The next songs aren't in your library yet. Pick one and I'll get it for you") }
    }
    pub fn set_dj(&mut self, on: bool) {
        self.cfg.dj = on; self.cfg.save(); self.dj.asked = 0; self.dj.waits = false; self.nexted = None; if on { return self.note("Smart DJ is on. I'll keep the music going :)") }
        let mut i = 0; let now = self.qi; self.queue.retain(|q| { i += 1; i - 1 <= now || !q.dj }); self.dirty = true; self.note("Smart DJ is off. The music stops when your queue does");
    }
    /// Plays everything on a page. An album is wanted as a whole, so its missing songs are fetched as their turn comes.
    pub fn play_whole(&mut self, page: &Page, v: &[Arc<Song>], mix: bool) {
        if !matches!(page, Page::Album(_)) { return self.play_list(v, mix) } self.play_all(v, 0, mix); for q in &mut self.queue { q.picked = true }
    }
    /// A song that didn't come. If Nyckel had moved on to it by itself, it moves on once more.
    pub fn failed(&mut self, why: String) {
        let Some(s) = self.song() else { return }; if self.ran_dry(true) { return self.note(why) } if !(self.dj.rolling && self.outside(&s)) { self.playing = false; self.cued = Some(self.at()); return self.note(why) }
        self.queue[self.qi].picked = false; self.note(format!("I had to skip \"{}\". {why}", s.title)); match self.next_index(false) { Some(i) => { self.start(i); self.dj.rolling = true } None => self.run_out() }
    }
}
fn q_song(q: &QItem) -> Arc<Song> { q.song.clone() }

#[cfg(test)]
mod tests {
    use super::*;
    fn song(id: usize, artist: &str, title: &str) -> Arc<Song> { Arc::new(Song { id: id.to_string(), artist: artist.into(), title: title.into(), secs: 200.0, genre: "Rock".into(), ..Default::default() }) }

    #[test]
    fn a_set_is_varied_and_fresh() {
        let from = song(0, "A", "Start"); let mut found: Vec<_> = (1..40).map(|i| song(i, ["A", "B", "C", "D", "E", "F"][i % 6], &format!("Song {i}"))).collect(); found.insert(0, song(90, "A", "start (Live)")); found.insert(1, Arc::new(Song { secs: 12.0, ..(*song(91, "B", "Skit")).clone() }));
        let heard: Vec<String> = (1..10).map(|i| i.to_string()).collect(); let queued = vec![song(10, "E", "Song 10")]; let v = pick(&from, &found, &heard, &queued, |_| 0.0, || 0.5); assert_eq!(v.len(), SET);
        let mut last = "A".to_owned(); for s in &v { assert_ne!(s.artist, last); last = s.artist.clone(); let id: usize = s.id.parse().unwrap(); assert!((11..90).contains(&id), "{} was on lately, is a skit or the same song", s.title); assert!(v.iter().filter(|x| x.artist == s.artist).count() <= 2) }
    }
    #[test]
    fn a_small_library_still_plays_on() {
        let from = song(0, "A", "Start"); let found: Vec<_> = (0..4).map(|i| song(i, "A", if i == 0 { "Start" } else { ["", "One", "Two", "Three"][i] })).collect(); let heard: Vec<String> = ["2", "3", "1", "0"].map(String::from).to_vec();
        let v = pick(&from, &found, &heard, &[], |_| 0.0, || 0.5); assert_eq!(v.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["2", "3", "1"], "what was on longest ago comes first"); assert!(pick(&from, &found[..1], &heard, &[], |_| 0.0, || 0.5).is_empty());
    }
    #[test]
    fn favourites_come_sooner() {
        let from = song(0, "A", "Start"); let found: Vec<_> = (1..30).map(|i| song(i, &format!("Artist {i}"), "Song")).collect(); let v = pick(&from, &found, &[], &[], |s| if s.id == "20" { 0.9 } else { 0.0 }, || 0.5); assert_eq!(v[0].id, "20");
    }
}
