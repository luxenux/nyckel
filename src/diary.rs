//! What was played and when, noted on this computer only, and the year in music that comes out of it.
//! A server keeps one total per song and the date of the last play, which can't tell this year's plays from older
//! ones. So the totals are noted each January, and a year is what was added to them since. That also counts what
//! was played on a phone. The notes made here say what the totals can't: when, and for how long. Navidrome also keeps
//! a history of every play. It takes a password to read, so that is only used when someone asks for it.
use crate::{api::{Count, Song}, store};
use serde_json::{Value, json};
use std::{collections::{BTreeMap, BTreeSet, HashMap}, fs, io::Write, path::PathBuf, sync::Arc, time::{Instant, SystemTime, UNIX_EPOCH}};

/// A moment on this computer's clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct Moment { pub year: i32, pub month: u32, pub day: u32, pub hour: u32, pub min: u32 }
impl Moment {
    pub fn now() -> Moment { Moment::at(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)) }
    /// A time in seconds since 1970, as the clock here showed it.
    #[cfg(unix)]
    pub fn at(secs: i64) -> Moment {
        let mut t: libc::tm = unsafe { std::mem::zeroed() }; let secs = secs as libc::time_t; unsafe { libc::localtime_r(&secs, &mut t); }
        Moment { year: t.tm_year + 1900, month: t.tm_mon as u32 + 1, day: t.tm_mday as u32, hour: t.tm_hour as u32, min: t.tm_min as u32 }
    }
    #[cfg(windows)]
    pub fn at(secs: i64) -> Moment {
        use windows_sys::Win32::{Foundation::FILETIME, System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime}};
        let n = ((secs + 11_644_473_600).max(0) as u64) * 10_000_000; let f = FILETIME { dwLowDateTime: n as u32, dwHighDateTime: (n >> 32) as u32 }; let (mut u, mut t) = unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
        unsafe { FileTimeToSystemTime(&f, &mut u); SystemTimeToTzSpecificLocalTime(std::ptr::null(), &u, &mut t); }
        Moment { year: t.wYear.into(), month: t.wMonth.into(), day: t.wDay.into(), hour: t.wHour.into(), min: t.wMinute.into() }
    }
    fn read(s: &str) -> Option<Moment> { let n = |a: usize, b: usize| s.get(a..b)?.parse::<u32>().ok(); Some(Moment { year: n(0, 4)? as i32, month: n(5, 7).filter(|m| (1..=12).contains(m))?, day: n(8, 10).filter(|d| (1..=31).contains(d))?, hour: n(11, 13).filter(|h| *h < 24)?, min: n(14, 16)? }) }
    fn write(&self) -> String { format!("{:04}-{:02}-{:02} {:02}:{:02}", self.year, self.month, self.day, self.hour, self.min) }
    /// Days since a fixed one long ago, so neighbouring days are one apart.
    fn number(&self) -> i32 { let (y, m) = if self.month > 2 { (self.year, self.month as i32 - 3) } else { (self.year - 1, self.month as i32 + 9) }; y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (m * 153 + 2) / 5 + self.day as i32 }
    /// The year to look back on: this one in December, the last one in January.
    pub fn season(&self) -> Option<i32> { match self.month { 12 => Some(self.year), 1 => Some(self.year - 1), _ => None } }
}

/// The song that is on, and how much of it was really heard. Jumping ahead in it doesn't count.
pub struct Listen { song: Arc<Song>, at: Moment, secs: f32, pos: f32, seen: Instant }
impl Listen {
    pub fn new(song: Arc<Song>, pos: f32) -> Listen { Listen { song, at: Moment::now(), secs: 0.0, pos, seen: Instant::now() } }
    /// Paused, or somewhere else in the song all of a sudden.
    pub fn rest(&mut self, pos: f32) { self.pos = pos; self.seen = Instant::now() }
    pub fn follow(&mut self, pos: f32) { let (went, took) = (pos - self.pos, self.seen.elapsed().as_secs_f32()); if went > 0.0 && went < took + 1.5 { self.secs += went } self.rest(pos) }
    /// Half a minute counts as a play, or half of a song shorter than a minute.
    fn counts(&self) -> bool { self.secs >= 30.0_f32.min(self.song.secs * 0.5).max(5.0) }
    pub fn note(&self, key: &str) {
        if !self.counts() { return } let mut v = self.song.to_json(); let o = v.as_object_mut().unwrap(); o.retain(|k, v| ["id", "title", "artist", "artistId", "album", "albumId", "coverArt", "duration", "suffix", "genre"].contains(&k.as_str()) && v != "");
        o.insert("at".into(), self.at.write().into()); o.insert("heard".into(), (self.secs.round() as u32).into());
        let path = plays_file(key, self.at.year); if let Some(d) = path.parent() { let _ = fs::create_dir_all(d); }
        let mut f = fs::OpenOptions::new(); f.append(true).create(true); #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; f.mode(0o600); }
        // The line goes out in one piece, so two notes can't end up inside each other.
        if let Ok(mut f) = f.open(path) { let _ = f.write_all(format!("{v}\n").as_bytes()); }
    }
}

/// One line of the notes.
pub struct Play { pub at: Moment, pub song: Arc<Song>, pub secs: f32 }
fn plays_file(key: &str, year: i32) -> PathBuf { store::config_dir().join(format!("plays-{key}-{year}.jsonl")) }
fn totals_file(key: &str, year: i32) -> PathBuf { store::config_dir().join(format!("counts-{key}-{year}.json")) }
fn parse(text: &str) -> Vec<Play> { text.lines().filter_map(|l| { let v: Value = serde_json::from_str(l).ok()?; let song = Song::from_json(&v); if song.id.is_empty() { return None } Some(Play { at: Moment::read(v["at"].as_str()?)?, secs: v["heard"].as_f64()? as f32, song }) }).collect() }

/// Every song's total as a year began: how many plays, and the date of the last one.
#[derive(Default)]
pub struct Totals(HashMap<String, (u32, String)>);
impl Totals {
    fn of(now: &[Count]) -> Totals { Totals(now.iter().map(|c| (c.song.id.clone(), (c.plays, c.last.clone()))).collect()) }
    fn load(key: &str, year: i32) -> Option<Totals> { let v = store::read(&totals_file(key, year))?; Some(Totals(v["songs"].as_object()?.iter().map(|(k, v)| (k.clone(), (v[0].as_u64().unwrap_or(0) as u32, v[1].as_str().unwrap_or_default().to_owned()))).collect())) }
    fn save(key: &str, year: i32, now: &[Count]) { let songs: serde_json::Map<String, Value> = now.iter().map(|c| (c.song.id.clone(), json!([c.plays, c.last]))).collect(); store::write(&totals_file(key, year), &json!({ "songs": songs })) }
    /// After moving to another server, or an update that gives every song a new id, old totals say nothing.
    fn fits(&self, now: &[Count]) -> bool { let there = now.iter().filter(|c| self.0.contains_key(&c.song.id)).count(); there * 2 >= self.0.len() }
}
/// Plays a server wrote down itself, by song and time, oldest first. `from` is when it began to, `until` when it was asked.
pub struct History { from: i64, until: i64, plays: Vec<(String, i64)> }
impl History {
    /// Splits everything a server has into years. The one that was asked about is there even if nothing was played in it.
    pub fn years(all: Vec<(String, i64)>, until: i64, year: i32) -> BTreeMap<i32, History> { let from = all.iter().map(|p| p.1).min().unwrap_or(until); let mut m: BTreeMap<i32, History> = BTreeMap::new(); let none = || History { from, until, plays: vec![] }; m.insert(year, none()); for p in all { m.entry(Moment::at(p.1).year).or_insert_with(none).plays.push(p) } m }
    fn file(key: &str, year: i32) -> PathBuf { store::config_dir().join(format!("history-{key}-{year}.json")) }
    pub fn save(&self, key: &str, year: i32) { let plays: Vec<Value> = self.plays.iter().map(|p| json!([p.0, p.1])).collect(); store::write(&History::file(key, year), &json!({ "from": self.from, "until": self.until, "plays": plays })) }
    fn load(key: &str, year: i32) -> Option<History> { let v = store::read(&History::file(key, year))?; Some(History { from: v["from"].as_i64()?, until: v["until"].as_i64()?, plays: v["plays"].as_array()?.iter().filter_map(|p| Some((p[0].as_str()?.to_owned(), p[1].as_i64()?))).collect() }) }
    /// The first few days of January are close enough to the whole of it.
    fn covers(&self, year: i32) -> bool { let m = Moment::at(self.from); m.year < year || m.year == year && m.month == 1 && m.day < 4 }
}
/// Whether this January's totals still have to be noted.
pub fn due(key: &str, now: &Moment) -> bool { now.month == 1 && !totals_file(key, now.year).exists() }
/// An empty answer isn't noted. A server that is still reading its music would make every old play look new.
pub fn note_totals(key: &str, now: &Moment, all: &[Count]) { if !all.is_empty() && due(key, now) { Totals::save(key, now.year, all) } }
fn ours() -> impl Iterator<Item = (PathBuf, String)> { fs::read_dir(store::config_dir()).into_iter().flatten().flatten().filter_map(|f| { let n = f.file_name().into_string().ok()?; ((n.starts_with("plays-") && n.ends_with(".jsonl")) || (n.starts_with("counts-") || n.starts_with("history-")) && n.ends_with(".json")).then(|| (f.path(), n)) }) }
/// The years there is something to say about, newest first.
pub fn years(key: &str, now: &Moment) -> Vec<i32> {
    let mut v: BTreeSet<i32> = ours().filter_map(|(_, n)| { let (a, b) = n.split_once(&format!("-{key}-"))?; if a == "counts" { return None } b.split('.').next()?.parse().ok() }).collect(); v.insert(now.season().unwrap_or(now.year)); v.into_iter().rev().take(4).collect()
}
/// Forgets what was noted here, for one account or for all of them.
pub fn erase(key: Option<&str>) { for (f, n) in ours() { if key.is_none_or(|k| n.contains(&format!("-{k}-"))) { let _ = fs::remove_file(f); } } }

/// An artist, album or song and how often it was played. `song` is the one played most.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Top { pub name: String, pub id: String, pub plays: u32, pub secs: f32, pub songs: u32, pub song: Arc<Song> }
/// When there was music. Only known for what was played here.
#[derive(Clone, Debug, PartialEq)]
pub struct Habits { pub hours: [f32; 24], pub streak: u32, pub best: (u32, u32, f32), pub days: u32 }
/// `exact` is false when some plays may be from before the year, and `since` is set when plays before that day are missing instead.
/// `whole` is when a history was fetched, in which case the habits cover every device too, and `more` whether the server has a history of its own: false if it isn't at the address Nyckel uses.
/// `fresh` counts songs that were added during the year.
#[derive(Clone, Debug, Default)]
pub struct Year { pub year: i32, pub exact: bool, pub since: Option<Moment>, pub whole: Option<Moment>, pub more: Option<bool>, pub secs: f64, pub plays: u32, pub fresh: u32, pub n: [usize; 3], pub songs: Vec<Top>, pub artists: Vec<Top>, pub albums: Vec<Top>, pub genres: Vec<(String, f32)>, pub decade: Option<u32>, pub habits: Option<Habits> }

struct Row { song: Arc<Song>, by: String, year: u32, plays: u32, secs: f32, fresh: bool }
fn alike(title: &str, by: &str) -> (String, String) { (title.trim().to_lowercase(), by.trim().to_lowercase()) }

/// Adds a year up. `start` and `end` are the totals from either side of it, where there are any; `now` are today's.
fn add_up(year: i32, running: bool, now: &[Count], start: Option<&Totals>, end: Option<&Totals>, plays: &[Play], full: Option<&History>) -> Year {
    let from = format!("{year:04}"); let start = start.filter(|t| t.fits(now)); let full = full.filter(|f| f.covers(year) || start.is_none()); let covers = full.is_some_and(|f| f.covers(year)); let mut dated: HashMap<&str, u32> = HashMap::new(); for p in full.iter().flat_map(|f| &f.plays) { *dated.entry(&p.0).or_default() += 1 } let mut exact = true; let mut rows: Vec<Row> = vec![]; let mut at: HashMap<String, usize> = HashMap::new();
    for c in now {
        let fresh = c.added.get(..4).is_some_and(|y| y == from);
        // Dated plays need no working out. Before the server began to write them down, only the total of a new song is certain.
        if full.is_some() { let n = dated.get(c.song.id.as_str()).copied().unwrap_or(0); let plays = if fresh && running && !covers { n.max(c.plays) } else { n }; if plays > 0 { at.insert(c.song.id.clone(), rows.len()); rows.push(Row { song: c.song.clone(), by: c.by.clone(), year: c.year, plays, secs: plays as f32 * c.song.secs, fresh }) } continue }
        // Once a year is over, only the totals noted right after it still tell what belongs to it.
        let (total, last) = if running { (c.plays, c.last.as_str()) } else if let Some(t) = end.and_then(|t| t.0.get(&c.song.id)) { (t.0, t.1.as_str()) } else { continue };
        let later = c.added.get(..4).is_some_and(|y| y > from.as_str()); if later || if last.is_empty() { !fresh && start.is_none() } else { last.get(..4).is_none_or(|y| y < from.as_str()) } { continue }
        let plays = total.saturating_sub(start.and_then(|t| t.0.get(&c.song.id)).map_or(0, |t| t.0)); if plays == 0 { continue } if start.is_none() && !fresh { exact = false }
        at.insert(c.song.id.clone(), rows.len()); rows.push(Row { song: c.song.clone(), by: c.by.clone(), year: c.year, plays, secs: plays as f32 * c.song.secs, fresh });
    }
    // A song that was fetched from elsewhere the first time has another id there, so go by its name as well.
    let names: HashMap<_, usize> = rows.iter().enumerate().flat_map(|(i, r)| [(alike(&r.song.title, &r.by), i), (alike(&r.song.title, &r.song.artist), i)]).collect(); let mut here: BTreeMap<usize, (u32, f32, u32)> = BTreeMap::new(); let asked = full.map(|f| Moment::at(f.until));
    for p in plays { let i = *at.entry(p.song.id.clone()).or_insert_with(|| names.get(&alike(&p.song.title, &p.song.artist)).copied().unwrap_or_else(|| { rows.push(Row { song: p.song.clone(), by: p.song.artist.clone(), year: 0, plays: 0, secs: 0.0, fresh: false }); rows.len() - 1 })); let e = here.entry(i).or_default(); e.0 += 1; e.1 += p.secs; if asked.is_some_and(|t| p.at > t) { e.2 += 1 } }
    // What was played here is usually in the server's total too, so take whichever knows more instead of both. Only what came after a history was fetched isn't in that.
    for (i, (n, secs, later)) in here { let r = &mut rows[i]; r.plays = (r.plays + later).max(n); r.secs += later as f32 * r.song.secs; r.secs = r.secs.max(secs) }

    let total: u32 = rows.iter().map(|r| r.plays).sum();
    let group = |key: &dyn Fn(&Row) -> (String, String, String)| {
        let mut m: HashMap<String, (Top, u32)> = HashMap::new(); for r in &rows { let (k, id, name) = key(r); if name.is_empty() { continue } let (t, most) = m.entry(k).or_default(); t.plays += r.plays; t.secs += r.secs; t.songs += 1; if r.plays > *most { *most = r.plays; t.song = r.song.clone(); t.name = name; t.id = id } }
        let mut v: Vec<Top> = m.into_values().map(|t| t.0).collect(); v.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| b.secs.total_cmp(&a.secs)).then_with(|| a.name.cmp(&b.name))); v
    };
    let or = |a: &str, b: &str| if a.is_empty() { b.to_lowercase() } else { a.to_owned() };
    let mut songs = group(&|r| (r.song.id.clone(), r.song.id.clone(), r.song.title.clone())); let mut artists = group(&|r| (or(&r.song.artist_id, &r.by), r.song.artist_id.clone(), r.by.clone())); let mut albums = group(&|r| (or(&r.song.album_id, &r.song.album), r.song.album_id.clone(), r.song.album.clone())); let n = [songs.len(), artists.len(), albums.len()];
    songs.truncate(100); artists.truncate(5); albums.truncate(5);
    let genres = group(&|r| (r.song.genre.to_lowercase(), String::new(), r.song.genre.clone())); let of: u32 = genres.iter().map(|g| g.plays).sum(); let genres = genres.into_iter().take(5).map(|g| (g.name, g.plays as f32 / of.max(1) as f32)).collect();
    let mut tens: BTreeMap<u32, u32> = BTreeMap::new(); for r in rows.iter().filter(|r| r.year > 1900) { *tens.entry(r.year / 10 * 10).or_default() += r.plays } let dated: u32 = tens.values().sum(); let decade = tens.into_iter().max_by_key(|&(y, n)| (n, y)).filter(|_| dated * 2 >= total).map(|t| t.0);
    let known: HashMap<&str, &Arc<Song>> = now.iter().map(|c| (c.song.id.as_str(), &c.song)).collect(); let whole = asked; let habits = if let Some(f) = full { habits(&f.plays.iter().filter_map(|p| { let s = *known.get(p.0.as_str())?; Some(Play { at: Moment::at(p.1), secs: s.secs, song: s.clone() }) }).collect::<Vec<_>>()) } else { habits(plays) };
    let since = full.filter(|_| !covers && now.iter().any(|c| c.plays > 0 && c.added.get(..4).is_none_or(|y| y < from.as_str()))).map(|f| Moment::at(f.from));
    Year { year, exact, since, whole, more: None, secs: rows.iter().map(|r| r.secs as f64).sum(), plays: total, fresh: rows.iter().filter(|r| r.fresh).count() as u32, n, songs, artists, albums, genres, decade, habits }
}

/// Nothing to say before there are two weeks of notes.
fn habits(plays: &[Play]) -> Option<Habits> {
    let mut hours = [0.0; 24]; let mut days: BTreeMap<i32, (f32, Moment)> = BTreeMap::new(); for p in plays { hours[p.at.hour as usize] += p.secs; days.entry(p.at.number()).or_insert((0.0, p.at)).0 += p.secs } if days.len() < 14 { return None }
    let (mut streak, mut run, mut was) = (0, 0, i32::MIN); for &d in days.keys() { run = if d == was.wrapping_add(1) { run + 1 } else { 1 }; streak = streak.max(run); was = d }
    let best = days.values().max_by(|a, b| a.0.total_cmp(&b.0)).map(|(s, m)| (m.month, m.day, *s))?; Some(Habits { hours, streak, best, days: days.len() as u32 })
}

/// The whole job: today's totals from the server, the notes from here, and the sum of the two. Without the server the notes have to do.
/// `full` is a history that was fetched just now. Otherwise the one from last time serves.
pub fn look_back(key: &str, year: i32, now: &Moment, counts: Result<Vec<Count>, String>, full: Option<History>) -> Result<Year, String> {
    let plays = fs::read_to_string(plays_file(key, year)).map(|t| parse(&t)).unwrap_or_default();
    let counts = match counts { Ok(c) => c, Err(e) if plays.is_empty() => return Err(e), Err(_) => vec![] };
    // In January, today's totals are as good as any from the end of the year before.
    let end = Totals::load(key, year + 1).or_else(|| (now.month == 1 && now.year == year + 1).then(|| Totals::of(&counts)));
    Ok(add_up(year, year == now.year, &counts, Totals::load(key, year).as_ref(), end.as_ref(), &plays, full.or_else(|| History::load(key, year)).as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn song(id: &str, title: &str, by: &str) -> Arc<Song> { Arc::new(Song { id: id.into(), title: title.into(), artist: by.into(), artist_id: format!("by-{by}"), album: format!("{by} LP"), album_id: format!("lp-{by}"), genre: "Folk".into(), secs: 200.0, ..Default::default() }) }
    fn count(id: &str, by: &str, plays: u32, last: &str, added: &str) -> Count { Count { song: song(id, &format!("Song {id}"), by), by: by.into(), year: 2014, plays, last: format!("{last}T10:00:00Z"), added: format!("{added}T10:00:00Z") } }
    fn play(s: &Arc<Song>, at: &str, secs: f32) -> Play { Play { at: Moment::read(at).unwrap(), song: s.clone(), secs } }
    fn totals(v: &[(&str, u32, &str)]) -> Totals { Totals(v.iter().map(|(i, n, d)| (i.to_string(), (*n, d.to_string()))).collect()) }
    fn tops(v: &[Top]) -> Vec<(&str, u32)> { v.iter().map(|t| (t.name.as_str(), t.plays)).collect() }

    #[test]
    fn a_first_year_says_when_it_may_include_older_plays() {
        let new = count("1", "Ada", 4, "2026-05-01", "2026-02-01"); let y = add_up(2026, true, std::slice::from_ref(&new), None, None, &[], None); assert!(y.exact && y.plays == 4 && y.fresh == 1 && y.secs == 800.0);
        let now = [new, count("2", "Bo", 9, "2026-06-01", "2021-01-01"), count("3", "Cy", 50, "2025-12-30", "2021-01-01")];
        let y = add_up(2026, true, &now, None, None, &[], None); assert!(!y.exact); assert_eq!(tops(&y.artists), [("Bo", 9), ("Ada", 4)], "a song last played before the year isn't in it"); assert_eq!((y.fresh, y.decade), (1, Some(2010)));
    }
    #[test]
    fn a_year_is_what_was_added_since_january() {
        let start = totals(&[("1", 10, "2026-12-30"), ("2", 3, "2026-01-01")]); let now = [count("1", "Ada", 12, "2027-03-01", "2020-01-01"), count("2", "Bo", 3, "2026-01-01", "2020-01-01"), count("4", "Di", 7, "2027-08-01", "2027-07-01")];
        let y = add_up(2027, true, &now, Some(&start), None, &[], None); assert!(y.exact); assert_eq!(tops(&y.artists), [("Di", 7), ("Ada", 2)]);
        // A server whose songs all have new ids can't be measured against the old ones.
        let y = add_up(2027, true, &[count("x", "Ada", 12, "2027-03-01", "2020-01-01")], Some(&start), None, &[], None); assert!(!y.exact && y.plays == 12);
    }
    #[test]
    fn a_year_that_is_over_stays_as_it_was() {
        let (start, end) = (totals(&[("1", 10, "2025-12-30")]), totals(&[("1", 15, "2026-11-01"), ("2", 6, "2025-02-01")])); let now = [count("1", "Ada", 99, "2027-03-01", "2020-01-01"), count("2", "Bo", 70, "2027-03-01", "2020-01-01"), count("5", "Ed", 40, "2027-03-01", "2027-01-02")];
        assert_eq!(tops(&add_up(2026, false, &now, Some(&start), Some(&end), &[], None).artists), [("Ada", 5)]);
        // Without totals from the end of it, only what was noted here is certain.
        let s = song("1", "Song 1", "Ada"); assert_eq!(tops(&add_up(2026, false, &now, Some(&start), None, &[play(&s, "2026-05-01 10:00", 200.0)], None).artists), [("Ada", 1)]);
    }
    #[test]
    fn a_play_noted_here_and_on_the_server_counts_once() {
        let now = [count("1", "Ada", 3, "2026-05-01", "2026-02-01")]; let s = song("1", "Song 1", "Ada");
        let y = add_up(2026, true, &now, None, None, &[play(&s, "2026-05-01 10:00", 200.0), play(&s, "2026-05-02 10:00", 90.0)], None); assert_eq!((y.plays, y.secs, y.n[0]), (3, 600.0, 1));
        // Octo-Fiesta gives a song another id until it has been downloaded.
        let ext = song("ext-deezer-song-7", "song 1", "Ada"); let y = add_up(2026, true, &now, None, None, &[play(&ext, "2026-05-01 10:00", 200.0)], None); assert_eq!((y.plays, y.n[0]), (3, 1));
        // One the server never counted is still in there.
        let other = song("9", "Elsewhere", "Fay"); let y = add_up(2026, true, &now, None, None, &[play(&other, "2026-05-01 10:00", 200.0)], None); assert_eq!(tops(&y.songs), [("Song 1", 3), ("Elsewhere", 1)]);
    }
    #[test]
    fn a_history_dates_every_play() {
        let t = |m, d| { let mut lo = 1_767_000_000i64; while (Moment::at(lo).year, Moment::at(lo).month, Moment::at(lo).day) != (2026, m, d) { lo += 43_200 } lo }; let old = Moment::at(1_748_736_000); assert_eq!((old.year, old.month), (2025, if old.day == 31 { 5 } else { 6 }));
        let now = [count("1", "Ada", 40, "2026-05-01", "2020-01-01"), count("2", "Bo", 6, "2026-06-01", "2026-02-01"), count("3", "Cy", 9, "2025-06-01", "2020-01-01")]; let p = |id: &str, at: i64| (id.to_owned(), at);
        let all = vec![p("3", 1_748_736_000), p("1", t(2, 1)), p("1", t(5, 1)), p("2", t(6, 1)), p("gone", t(6, 2))]; let m = History::years(all.clone(), t(7, 1), 2026); assert_eq!(m.keys().copied().collect::<Vec<_>>(), [2025, 2026]); let y = add_up(2026, true, &now, None, None, &[], Some(&m[&2026])); assert!(y.exact && y.whole.is_some() && y.since.is_none()); assert_eq!(tops(&y.artists), [("Ada", 2), ("Bo", 1)]);
        // A play here after the history was fetched is new. One before that is in it already.
        let s = song("1", "Song 1", "Ada"); let y = add_up(2026, true, &now, None, None, &[play(&s, "2026-05-01 10:00", 200.0), play(&s, "2026-08-01 10:00", 200.0)], Some(&m[&2026])); assert_eq!((tops(&y.artists)[0], y.secs), (("Ada", 3), 800.0));
        // One that began in May can't date older plays, but a song that came this year has nothing older.
        let m = History::years(all[2..].to_vec(), t(7, 1), 2026); let y = add_up(2026, true, &now, None, None, &[], Some(&m[&2026])); assert_eq!(tops(&y.artists), [("Bo", 6), ("Ada", 1)]); assert_eq!(y.since.map(|m| (m.month, m.day)), Some((5, 1)));
        // Totals from January know more than half a history does.
        let start = totals(&[("1", 30, "2025-12-30"), ("3", 9, "2025-06-01")]); let y = add_up(2026, true, &now, Some(&start), None, &[], Some(&m[&2026])); assert_eq!((tops(&y.artists), y.exact, y.whole), (vec![("Ada", 10), ("Bo", 6)], true, None));
    }
    #[test]
    fn habits_come_from_the_notes() {
        let s = song("1", "Song 1", "Ada"); let mut v: Vec<Play> = (1..=9).map(|d| play(&s, &format!("2026-03-{d:02} 21:10"), 100.0)).collect(); assert!(habits(&v).is_none());
        // Straight through the end of a leap February.
        v.extend(["2028-02-27", "2028-02-28", "2028-02-29", "2028-03-01"].map(|d| play(&s, &format!("{d} 08:00"), 60.0))); v.push(play(&s, "2026-07-04 08:00", 4000.0));
        let h = habits(&v).unwrap(); assert_eq!((h.days, h.streak, h.best), (14, 9, (7, 4, 4000.0))); assert_eq!(h.hours[21], 900.0); let n = |s: &str| Moment::read(&format!("{s} 00:00")).unwrap().number(); assert_eq!((n("2028-03-01") - n("2028-02-28"), n("2027-01-01") - n("2026-12-31"), n("2100-03-01") - n("2100-02-28")), (2, 1, 1));
    }
    #[test]
    fn notes_survive_saving() {
        let mut l = Listen::new(song("1", "Quote \" and\nbreak", "Ada"), 0.0); l.at = Moment { year: 2026, month: 2, day: 3, hour: 4, min: 5 }; assert_eq!(Moment::read(&l.at.write()), Some(l.at)); l.follow(0.9); assert!((l.secs - 0.9).abs() < 0.01); l.follow(150.0); assert!(l.secs < 1.0, "a jump isn't listening"); assert!(!l.counts()); l.secs = 31.0; assert!(l.counts());
        let mut v = l.song.to_json(); v["at"] = l.at.write().into(); v["heard"] = 31.into(); let p = parse(&format!("{v}\nhalf a li")); assert!(p.len() == 1 && p[0].at == l.at && p[0].song.title == l.song.title && p[0].secs == 31.0);
    }
    #[test]
    fn looks_back_around_new_year() { let on = |year, month| Moment { year, month, day: 9, hour: 0, min: 0 }.season(); assert_eq!((on(2026, 11), on(2026, 12), on(2027, 1), on(2027, 2)), (None, Some(2026), Some(2026), None)); }
}
