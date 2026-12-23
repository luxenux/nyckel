//! Picks lyrics whose times can be trusted. Anyone can add to a public library, so one song has many entries there. Most
//! agree with each other. Some run a second late, some belong to another recording, and some were never finished.
use crate::{api::Song, find::fold, lyrics::{Lyrics, lrclib}};
use serde_json::Value;

/// How far two entries may be apart and still mean the same moment, in seconds.
const SAME: f32 = 0.35;
/// How much longer or shorter the recording of an entry may be.
const NEAR: f32 = 2.5;

struct Entry { from: Option<(usize, &'static str)>, l: Lyrics, weight: f32, gap: f32 }

fn key(t: &str) -> String { t.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect() }
/// When the lines that both have are sung, in one and in the other.
fn shared(a: &Lyrics, b: &Lyrics) -> Vec<(f32, f32)> {
    let keys = |l: &Lyrics| l.lines.iter().map(|x| (x.at, key(&x.text))).filter(|x| !x.1.is_empty()).collect::<Vec<_>>(); let (a, b) = (keys(a), keys(b)); let (mut out, mut from) = (vec![], 0);
    for (t, k) in &a { if let Some(i) = b.iter().enumerate().skip(from).take(6).find(|(_, x)| x.1 == *k).map(|x| x.0) { out.push((*t, b[i].0)); from = i + 1 } }
    if out.len() < 4.max(a.len().min(b.len()) * 2 / 5) { out.clear() } out
}
/// The share of lines that are at the same moment once `b` is moved by `by`.
fn alike(s: &[(f32, f32)], by: f32, within: f32) -> f32 { if s.is_empty() { 0.0 } else { s.iter().filter(|(a, b)| (a - b - by).abs() < within).count() as f32 / s.len() as f32 } }
fn agree(a: &Lyrics, b: &Lyrics) -> bool { alike(&shared(a, b), 0.0, SAME) >= 0.7 }
/// How much of a vote one entry has for another. The closer they are, the more.
fn vote(a: &Lyrics, b: &Lyrics) -> f32 { let s = shared(a, b); if alike(&s, 0.0, SAME) >= 0.7 { 0.5 + 0.5 * alike(&s, 0.0, 0.12) } else { 0.0 } }
/// How far `b` has to move to fit `a`, if all of it is off by the same.
fn off(a: &Lyrics, b: &Lyrics) -> Option<f32> { let s = shared(a, b); let mut d: Vec<f32> = s.iter().map(|(a, b)| a - b).collect(); if d.is_empty() { return None } d.sort_by(f32::total_cmp); let m = d[d.len() / 2]; (m.abs() < 6.0 && alike(&s, m, SAME) >= 0.8).then_some(m) }

fn without(v: &Value, k: &str) -> Value { let mut v = v.clone(); if let Some(o) = v.as_object_mut() { o.remove(k); } v }

/// Whether someone could sing it like that, and within the song.
pub fn sung(l: &Lyrics, secs: f32) -> bool {
    if !l.synced { return false } let mut at: Vec<(f32, f32)> = vec![];
    // Lines at the same moment are two voices, or a translation. The longest counts, and a character says more than a letter.
    for x in l.lines.iter().filter(|x| !x.rest) { let n = x.text.chars().filter(|c| c.is_alphanumeric()).map(|c| if c as u32 >= 0x2E80 { 2.5 } else { 1.0 }).sum::<f32>(); match at.last_mut() { Some(p) if x.at - p.0 < 0.1 => p.1 = p.1.max(n), _ => at.push((x.at, n)) } }
    let fast = at.windows(2).filter(|w| w[0].1 >= 8.0 && w[0].1 / (w[1].0 - w[0].0) > 38.0).count(); let late = at.iter().filter(|x| secs > 0.0 && x.0 > secs + 2.0).count();
    !at.is_empty() && fast * 8 <= at.len() && late * 10 <= at.len()
}

/// The entry of the public library to use, with `shift` written into it if its times have to move by that many seconds.
/// `None` means the server's own lyrics are the better ones, or that there are none. `got` is the entry for the very
/// album, and `own` is what the server has.
pub fn choose(song: &Song, got: Option<&Value>, all: &[Value], own: &Lyrics) -> Option<Value> {
    let mut vs: Vec<&Value> = got.into_iter().collect(); vs.extend(all.iter().filter(|v| got.is_none_or(|g| g["id"] != v["id"]))); let title = fold(&song.title); let mut es: Vec<Entry> = vec![];
    if sung(own, song.secs) { es.push(Entry { from: None, l: own.clone(), weight: 2.0, gap: 0.0 }) }
    for (i, v) in vs.iter().enumerate() {
        let gap = (v["duration"].as_f64().unwrap_or(-99.0) as f32 - song.secs).abs(); if gap > NEAR { continue }
        let same = fold(v["trackName"].as_str().unwrap_or_default()) == title; let weight = (if gap <= 1.0 { 1.0 } else { 0.6 }) * if same { 1.0 } else { 0.5 } + if i == 0 && got.is_some() { 0.5 } else { 0.0 };
        // One entry can hold the song twice, by word and by line, and only one of them may be right.
        for other in ["syncedLyrics", "lyricsfile"] { let l = lrclib(&without(v, other)); if sung(&l, song.secs) { es.push(Entry { from: Some((i, other)), l, weight, gap }) } }
    }
    // Copies of one entry have little more than one vote between them, and so do both versions in one entry.
    let mut kinds: Vec<(usize, f32)> = vec![]; let mut kind = vec![0; es.len()];
    for i in 0..es.len() { let k = kinds.iter().position(|(j, _)| { let s = shared(&es[*j].l, &es[i].l); alike(&s, 0.0, 0.03) > 0.9 }); let twin = i > 0 && es[i].from.is_some() && es[i].from.map(|f| f.0) == es[i - 1].from.map(|f| f.0) && agree(&es[i].l, &es[i - 1].l);
        kind[i] = k.unwrap_or(kinds.len()); match k { Some(k) if !twin => kinds[k].1 = kinds[k].1.max(es[i].weight) + 0.15, Some(_) => {} None => kinds.push((i, es[i].weight * if twin { 0.3 } else { 1.0 })) } }
    let votes: Vec<f32> = (0..es.len()).map(|i| kinds.iter().enumerate().map(|(k, (j, w))| w * if k == kind[i] { 1.0 } else { vote(&es[i].l, &es[*j].l) }).sum()).collect();
    let better = |a: &usize, b: &usize| votes[*a].total_cmp(&votes[*b]).then(es[*a].weight.total_cmp(&es[*b].weight)).then(es[*b].gap.total_cmp(&es[*a].gap)).then(b.cmp(a));
    let Some(top) = (0..es.len()).max_by(better) else {
        // Nothing with times that make sense. The words alone are still worth having, unless the server has them.
        if own.lines.iter().any(|l| !l.rest) { return None } let same = |v: &&&Value| fold(v["trackName"].as_str().unwrap_or_default()) == title && v["plainLyrics"].as_str().is_some_and(|t| !t.trim().is_empty());
        return vs.iter().find(same).map(|v| without(&without(v, "syncedLyrics"), "lyricsfile"))
    };
    let give = |i: usize, by: f32| { let (n, other) = es[i].from?; let mut v = without(vs[n], other); if by != 0.0 { v["shift"] = by.into() } Some(v) };
    // Where the middle of all that agree is, seen from one of them. Less than this nobody notices.
    let middle = |i: usize| { let mut d: Vec<(f32, f32)> = kinds.iter().enumerate().filter_map(|(k, (j, w))| if k == kind[i] { Some((0.0, *w)) } else if agree(&es[top].l, &es[*j].l) { off(&es[*j].l, &es[i].l).map(|o| (o, *w)) } else { None }).collect(); d.sort_by(|a, b| a.0.total_cmp(&b.0)); let half = d.iter().map(|x| x.1).sum::<f32>() / 2.0; let mut sum = 0.0; let m = d.iter().find(|x| { sum += x.1; sum >= half }).map_or(0.0, |x| x.0); if d.len() > 2 && m.abs() >= 0.12 { m } else { 0.0 } };
    if es[top].l.rich() { return give(top, middle(top)) }
    // Word times are worth having too, if their lines are where most have them, or can be moved there.
    let rich: Vec<usize> = (0..es.len()).filter(|&i| es[i].l.rich()).collect();
    if let Some(i) = rich.iter().copied().filter(|&i| agree(&es[top].l, &es[i].l)).max_by(better) { return give(i, middle(i)) }
    if let Some((i, by)) = rich.iter().filter_map(|&i| Some((i, off(&es[top].l, &es[i].l)?))).max_by(|a, b| better(&a.0, &b.0)) { return give(i, by) } give(top, middle(top))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const WORDS: [&str; 10] = ["the first line of a song", "and here goes the second", "then a third comes along", "with the fourth right after", "number five is in the middle", "six is what comes after that", "seven lines and still going", "eight of them by this point", "nine is nearly at the end", "ten and that was all of it"];
    /// An entry whose lines start at `at(i)`.
    fn entry(id: u32, secs: f32, words: bool, at: impl Fn(usize) -> f32) -> Value {
        let stamp = |t: f32| format!("{:02}:{:05.2}", (t / 60.0) as u32, t % 60.0); let lrc: String = WORDS.iter().enumerate().map(|(i, w)| if words { let (a, b) = w.split_at(4); format!("[{}]<{}>{a}<{}>{b}\n", stamp(at(i)), stamp(at(i)), stamp(at(i) + 0.8)) } else { format!("[{}]{w}\n", stamp(at(i))) }).collect();
        json!({ "id": id, "trackName": "Song", "duration": secs, "syncedLyrics": lrc, "plainLyrics": WORDS.join("\n") })
    }
    fn song() -> Song { Song { title: "Song".into(), secs: 60.0, ..Default::default() } }
    fn id(v: Option<Value>) -> u64 { v.map_or(0, |v| v["id"].as_u64().unwrap()) }
    fn right(i: usize) -> f32 { 5.0 + i as f32 * 5.0 }

    #[test]
    fn what_nobody_could_sing_is_left_out() {
        // Right at first, and then a line each half second, as someone in a hurry left it.
        let hurried = entry(1, 60.0, true, |i| if i < 4 { right(i) } else { 20.0 + i as f32 * 0.5 }); let good = entry(2, 60.0, false, right); let none = Lyrics::default();
        assert_eq!(id(choose(&song(), Some(&hurried), std::slice::from_ref(&good), &none)), 2); assert!(!sung(&lrclib(&hurried), 60.0)); assert!(sung(&lrclib(&good), 60.0)); assert!(!sung(&lrclib(&good), 30.0), "it goes on after the end");
        let only = choose(&song(), Some(&hurried), &[], &none).unwrap(); let l = lrclib(&only); assert!(!l.synced && l.lines.len() == 10, "the words are still there");
    }
    #[test]
    fn one_entry_can_be_half_right() {
        // By line it is right. By word it is what someone in a hurry left, and every entry of the song has it.
        let hurried = |i: usize| if i < 4 { 11.0 + right(i) } else { 30.0 + i as f32 * 0.5 }; let lines: String = WORDS.iter().enumerate().map(|(i, w)| { let t = (hurried(i) * 1000.0) as u32; format!("- text: {w}\n  start_ms: {t}\n  words:\n  - text: '{} '\n    start_ms: {t}\n  - text: {}\n    start_ms: {}\n", &w[..4].trim(), &w[4..].trim(), t + 100) }).collect();
        let mut v = entry(1, 60.0, false, right); v["lyricsfile"] = format!("version: '1.0'\nlines:\n{lines}").into(); assert!(lrclib(&v).rich() && !sung(&lrclib(&v), 60.0));
        let l = lrclib(&choose(&song(), Some(&v), &[], &Lyrics::default()).unwrap()); assert!(l.synced && !l.rich()); assert_eq!(l.lines.iter().find(|l| !l.rest).unwrap().at, 5.0);
    }
    #[test]
    fn most_votes_win_and_copies_have_one() {
        let late = |i: usize| right(i) + 1.0; let none = Lyrics::default(); let all = [entry(2, 60.0, false, |i| right(i) + 0.1), entry(3, 60.0, false, |i| right(i) - 0.1), entry(4, 60.0, false, right)]; assert_ne!(id(choose(&song(), Some(&entry(1, 60.0, false, late)), &all, &none)), 1);
        let copies = [entry(2, 60.0, false, late), entry(3, 60.0, false, late), entry(4, 60.0, false, late), entry(5, 60.0, false, late)]; assert_eq!(id(choose(&song(), Some(&entry(1, 60.0, false, right)), &copies, &none)), 1);
        assert_eq!(id(choose(&song(), None, &[entry(7, 80.0, false, right)], &lrclib(&entry(0, 60.0, false, right)))), 0, "another recording has no say");
    }
    #[test]
    fn word_times_move_to_where_the_lines_are() {
        let all = [entry(1, 60.0, true, |i| right(i) + 1.0), entry(2, 60.0, false, right), entry(3, 60.0, false, |i| right(i) + 0.1), entry(4, 60.0, false, |i| right(i) - 0.1)]; let v = choose(&song(), None, &all, &Lyrics::default()).unwrap(); assert_eq!(v["id"], 1);
        let l = lrclib(&v); assert!(l.rich()); let first = l.lines.iter().find(|l| !l.rest).unwrap(); assert!((first.at - 5.0).abs() < 0.15 && (first.words[1].at - 5.8).abs() < 0.15, "{first:?}");
        let near = [entry(1, 60.0, true, |i| right(i) + 0.2), entry(2, 60.0, false, right)]; let v = choose(&song(), None, &near, &Lyrics::default()).unwrap(); assert_eq!((v["id"].as_u64(), v["shift"].is_null()), (Some(1), true));
        // The server's own say more than one stranger's, and gain word times that fit.
        let own = lrclib(&entry(0, 60.0, false, right)); assert_eq!(id(choose(&song(), None, &[entry(5, 60.0, false, |i| right(i) + 2.0)], &own)), 0); assert_eq!(id(choose(&song(), None, &near, &own)), 1);
    }
    #[test] #[ignore] fn survey() {
        let all: Value = serde_json::from_slice(&std::fs::read(std::env::var("SURVEY").unwrap()).unwrap()).unwrap();
        for e in all.as_array().unwrap() { let p: Vec<&str> = e[0].as_str().unwrap().split('|').collect(); let s = Song { artist: p[0].into(), title: p[1].into(), album: p[2].into(), secs: p[3].parse().unwrap(), ..Default::default() }; let list = e[2].as_array().unwrap(); let got = Some(&e[1]).filter(|g| g.is_object());
            let near: Vec<&Value> = list.iter().filter(|v| (v["duration"].as_f64().unwrap_or(-99.0) as f32 - s.secs).abs() <= NEAR).collect(); let forms = |v: &Value| [lrclib(&without(v, "syncedLyrics")), lrclib(&without(v, "lyricsfile"))]; let bad = near.iter().flat_map(|v| forms(v)).filter(|l| l.synced && !sung(l, s.secs)).count();
            match choose(&s, got, list, &Lyrics::default()) { None => println!("{:<16.16} nothing", s.title), Some(v) => { let l = lrclib(&v); let mut d: Vec<f32> = near.iter().filter(|o| o["id"] != v["id"]).flat_map(|o| forms(o)).filter(|o| sung(o, s.secs)).filter_map(|o| off(&o, &l)).collect(); d.sort_by(f32::total_cmp); println!("{:<16.16} {} {:<9} timed {} words {} shift {:?} thrown out {bad}, others are off by {:?}", s.title, if got.is_some_and(|g| g["id"] == v["id"]) { "album" } else { "other" }, v["id"], l.synced, l.rich(), v["shift"].as_f64(), d.iter().map(|x| (x * 10.0).round() / 10.0).collect::<Vec<_>>()) } }
        }
    }
}
