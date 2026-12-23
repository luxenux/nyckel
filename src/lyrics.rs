//! Lyrics as every source is turned into them: lines, the timing of each word or syllable, a second
//! singer, backing vocals, translations, and the rests between lines.
use serde_json::Value;
use yaml_rust2::{Yaml, YamlLoader, parser::{Event, Parser}};

/// A word or syllable: when it is sung, and which bytes of the line it covers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Word { pub at: f32, pub end: f32, pub from: usize, pub to: usize }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub at: f32, pub end: f32, pub text: String, pub words: Vec<Word>,
    /// Sung by a second voice, and set against the right edge.
    pub far: bool, pub back: Option<Box<Line>>, pub said: String, pub means: String,
    /// An instrumental stretch between lines. It has no text.
    pub rest: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics { pub synced: bool, pub lines: Vec<Line>, pub online: bool }

/// Pauses shorter than this aren't worth marking.
const REST: f32 = 4.0;

// Anyone can write what a public library or a music file holds. These are far more than any song needs.
const LINES: usize = 5000;
const LETTERS: usize = 2000;
const HOURS: f32 = 360_000.0;
fn cut(t: &str) -> &str { &t[..t.floor_char_boundary(LETTERS)] }
/// Whether some YAML is only as big as it looks. Its references let a few hundred bytes stand for gigabytes, and
/// reading it deeper than this could use up the stack. Lyrics need neither.
fn plain_yaml(t: &str) -> bool {
    let (mut p, mut deep) = (Parser::new_from_str(t), 0); if t.len() > 1 << 20 { return false }
    loop { match p.next_token() { Err(_) | Ok((Event::Alias(..), _)) => return false, Ok((Event::StreamEnd, _)) => return true, Ok((Event::SequenceStart(..) | Event::MappingStart(..), _)) => { deep += 1; if deep > 8 { return false } } Ok((Event::SequenceEnd | Event::MappingEnd, _)) => deep -= 1, _ => {} } }
}

impl Lyrics {
    /// Whether single words are timed, not just lines.
    pub fn rich(&self) -> bool { self.lines.iter().any(|l| l.words.len() > 1) }
    /// Whether any line carries a translation or a pronunciation.
    pub fn glossed(&self) -> bool { self.lines.iter().any(|l| !l.said.is_empty() || !l.means.is_empty()) }
    pub fn plain(t: &str) -> Lyrics { Lyrics { lines: t.trim().lines().take(LINES).map(|l| Line { text: cut(l.trim()).to_owned(), ..Default::default() }).collect(), ..Default::default() } }
    /// The same words without their times, for when those make no sense.
    pub fn still(self) -> Lyrics { Lyrics { synced: false, lines: self.lines.into_iter().filter(|l| !l.rest).map(|l| Line { at: 0.0, end: 0.0, words: vec![], back: l.back.map(|b| Box::new(Line { at: 0.0, end: 0.0, words: vec![], ..*b })), ..l }).collect(), online: self.online } }
    /// Puts lines in order, fills in the ends that sources leave out, and marks the rests.
    pub fn settle(mut self) -> Lyrics {
        fn sane(l: &mut Line) { for t in [&mut l.at, &mut l.end].into_iter().chain(l.words.iter_mut().flat_map(|w| [&mut w.at, &mut w.end])) { *t = if t.is_finite() { t.clamp(0.0, HOURS) } else { 0.0 } } 
            // Words are in the order of the line, and inside it.
            let (mut at, text) = (0, &l.text); l.words.retain(|w| { let ok = w.from >= at && w.from < w.to && text.get(w.from..w.to).is_some(); if ok { at = w.to } ok }); if let Some(b) = &mut l.back { sane(b) }
        }
        self.lines.truncate(LINES); for l in &mut self.lines { sane(l) }
        if !self.synced { while self.lines.last().is_some_and(|l| l.text.is_empty()) { self.lines.pop(); } return self }
        self.lines.sort_by(|a, b| a.at.total_cmp(&b.at)); let starts: Vec<f32> = self.lines.iter().map(|l| l.at).collect();
        for (i, l) in self.lines.iter_mut().enumerate() {
            let next = starts[i + 1..].iter().copied().find(|t| *t > l.at + 0.01); let known = l.end > l.at;
            if let Some(w) = l.words.last_mut() && w.end <= w.at { w.end = if known { l.end.max(w.at + 0.1) } else { next.map_or(w.at + 0.7, |n| n.min(w.at + 0.7)).max(w.at + 0.1) } }
            tidy(&mut l.words); if let Some(b) = &mut l.back { if let Some(w) = b.words.last_mut() && w.end <= w.at { w.end = w.at + 0.7 } tidy(&mut b.words); if b.end <= b.at { b.end = b.words.last().map_or(l.at + 2.0, |w| w.end) } }
            // Without a stated end, a line lasts until the next one, unless that is far longer than it takes to sing.
            if !known { let sung = l.words.last().map_or(l.at + 2.2 + l.text.chars().count() as f32 * 0.09, |w| w.end); l.end = match next { Some(n) if n - sung < REST => n, _ => sung } }
        }
        self.lines.retain(|l| !l.text.is_empty()); let mut out: Vec<Line> = Vec::with_capacity(self.lines.len() + 4); let mut quiet = 0.0f32;
        for l in self.lines { if l.at - quiet >= REST { out.push(Line { at: quiet, end: l.at, rest: true, ..Default::default() }) } quiet = quiet.max(l.end).max(l.back.as_ref().map_or(0.0, |b| b.end)); out.push(l) }
        self.lines = out; self
    }
    /// Which lines are being sung at `t`, and which one the view should rest on.
    pub fn active(&self, t: f32) -> (Vec<usize>, Option<usize>) {
        let n = self.lines.partition_point(|l| l.at <= t); let on: Vec<usize> = (n.saturating_sub(8)..n).filter(|&i| t < self.lines[i].end).collect(); let at = on.first().copied().or(n.checked_sub(1)); (on, at)
    }
}
/// Word ends run up to the next word at most, and never backwards.
fn tidy(w: &mut Vec<Word>) { for i in 0..w.len() { if let Some(n) = w.get(i + 1).map(|n| n.at) { let x = &mut w[i]; if x.end <= x.at { x.end = n } x.end = x.end.min(n.max(x.at)) } let x = &mut w[i]; x.end = x.end.max(x.at + 0.03) } }
/// Finds each piece of a line in turn, so differences in spacing don't throw the rest off.
fn place(text: &str, parts: impl Iterator<Item = (f32, f32, String)>) -> Vec<Word> {
    let (mut at, mut out) = (0, vec![]); for (a, e, s) in parts { let s = s.trim(); if s.is_empty() { continue } let Some(k) = text[at..].find(s) else { continue }; let from = at + k; at = from + s.len(); out.push(Word { at: a, end: e, from, to: at }) } out
}
fn stamp(t: &str) -> Option<f32> { let (m, s) = t.split_once(':')?; let (m, s): (f32, f32) = (m.trim().parse().ok()?, s.trim().replace(':', ".").parse().ok()?); Some(m * 60.0 + s).filter(|t| m >= 0.0 && s >= 0.0 && *t < HOURS) }
/// Reads word times written inside a line, as in "<00:12.04>Hello <00:12.50>world<00:13.10>".
fn inline(t: &str) -> Option<(String, Vec<Word>)> {
    if !t.contains('<') { return None } let (mut text, mut parts, mut rest, mut at) = (String::new(), vec![], t, None::<f32>);
    while let Some(i) = rest.find('<') { let Some(j) = rest[i..].find('>').map(|j| i + j) else { break }; let Some(s) = stamp(&rest[i + 1..j]) else { return None }; let bit = &rest[..i]; text.push_str(bit); if let Some(a) = at { parts.push((a, s, bit.to_owned())) } at = Some(s); rest = &rest[j + 1..] }
    let a = at?; text.push_str(rest); if !rest.trim().is_empty() { parts.push((a, 0.0, rest.to_owned())) } let text = text.split_whitespace().collect::<Vec<_>>().join(" "); let words = place(&text, parts.into_iter()); Some((text, words))
}
/// A line of text that may have word times written into it.
fn line(at: f32, end: f32, t: &str) -> Line { let t = cut(t); match inline(t) { Some((text, words)) => Line { at, end, text, words, ..Default::default() }, None => Line { at, end, text: t.trim().to_owned(), ..Default::default() } } }

/// Reads the "[01:23.45] words" format, with or without word times.
pub fn lrc(t: &str) -> Lyrics {
    let mut lines = vec![]; let mut early = 0.0;
    for l in t.lines() {
        let mut rest = l.trim(); let mut at = vec![]; if let Some(v) = rest.strip_prefix("[offset:").and_then(|r| r.strip_suffix(']')) { early = v.trim().parse::<f32>().unwrap_or(0.0) / 1000.0; continue }
        while let Some((tag, r)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) { let Some(s) = stamp(tag) else { break }; at.push(s); rest = r }
        for a in at { if lines.len() < LINES { lines.push(line(a, 0.0, rest)) } }
    }
    if early != 0.0 { for l in &mut lines { shift(l, early) } } Lyrics { synced: !lines.is_empty(), lines, online: false }.settle()
}
fn shift(l: &mut Line, early: f32) { let f = |t: &mut f32| if *t > 0.0 { *t = (*t - early).max(0.0) }; f(&mut l.at); f(&mut l.end); for w in &mut l.words { f(&mut w.at); f(&mut w.end) } if let Some(b) = &mut l.back { shift(b, early) } }

/// Reads OpenSubsonic's `lyricsList`: plain or timed lines, and from version 2 on also word times,
/// singers, translations and pronunciations.
pub fn subsonic(v: &Value) -> Lyrics {
    let list = |v: &Value, k: &str| v[k].as_array().cloned().unwrap_or_default(); let s = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_owned(); let ms = |v: &Value, k: &str| v[k].as_f64().unwrap_or(0.0) as f32 / 1000.0;
    let all = list(v, "structuredLyrics"); let kind = |l: &Value| l["kind"].as_str().unwrap_or("main").to_owned();
    let Some(m) = all.iter().filter(|l| kind(l) == "main").max_by_key(|l| (l["synced"] == true) as u8 * 2 + !list(l, "cueLine").is_empty() as u8) else { return Lyrics::default() };
    let synced = m["synced"] == true; let mut lines: Vec<Line> = list(m, "line").iter().take(LINES).map(|l| line(ms(l, "start"), ms(l, "end"), &s(l, "value"))).collect();
    let agents = list(m, "agents"); let role = |id: &str| agents.iter().find(|a| s(a, "id") == id).map_or("main".to_owned(), |a| s(a, "role")); let mut extra = vec![]; let mut told = vec![false; lines.len()];
    for c in list(m, "cueLine").into_iter().take(LINES) {
        let i = c["index"].as_u64().unwrap_or(u64::MAX) as usize; let Some(own) = lines.get(i) else { continue }; let raw = s(&c, "value"); let text = cut(raw.trim_end()).to_owned();
        // Offsets are bytes of the value, and the last one is included.
        let words: Vec<Word> = list(&c, "cue").iter().take(LETTERS).filter_map(|q| { let from = q["byteStart"].as_u64()? as usize; let to = (q["byteEnd"].as_u64()? as usize).saturating_add(1).min(text.len()); let t = text.get(from..to)?; let (a, b) = (t.len() - t.trim_start().len(), t.trim_end().len()); (a < b).then(|| Word { at: ms(q, "start"), end: ms(q, "end"), from: from + a, to: from + b }) }).collect();
        let at = if c["start"].is_number() { ms(&c, "start") } else { words.first().map_or(own.at, |w| w.at) }; let r = role(c["agentId"].as_str().unwrap_or("")); let l = Line { at, end: ms(&c, "end"), text, words, far: r == "voice", ..Default::default() };
        if r == "bg" { lines[i].back = Some(Box::new(l)) } else if told[i] { extra.push(l) } else { told[i] = true; let back = lines[i].back.take(); lines[i] = Line { back, ..l } }
    }
    // Some sources repeat the backing vocals inside the line itself. They are only shown once.
    for l in &mut lines { if let Some(b) = &l.back && l.words.is_empty() && l.text == b.text { let b = l.back.take().unwrap(); *l = *b } }
    lines.extend(extra); let early = ms(m, "offset"); if early != 0.0 { for l in &mut lines { shift(l, early) } }
    for o in all.iter().filter(|l| ["translation", "pronunciation"].contains(&kind(l).as_str())) {
        let said = kind(o) == "pronunciation"; let early = ms(o, "offset"); let other = list(o, "line"); let same = other.len() == lines.len();
        for (i, x) in other.iter().take(LINES).enumerate() { let t = (ms(x, "start") - early).max(0.0); let to = if o["synced"] == true && synced { lines.iter_mut().min_by(|a, b| (a.at - t).abs().total_cmp(&(b.at - t).abs())).filter(|l| (l.at - t).abs() < 0.8) } else if same { lines.get_mut(i) } else { None }; if let Some(l) = to { let f = if said { &mut l.said } else { &mut l.means }; if f.is_empty() { *f = cut(s(x, "value").trim()).to_owned(); if *f == l.text { f.clear() } } } }
    }
    Lyrics { synced, lines, online: false }.settle()
}

/// Reads Jellyfin's `LyricDto`. Its times are ticks of 100 nanoseconds. Its cues count UTF-16 units,
/// though some compatible servers count bytes.
pub fn jellyfin(v: &Value) -> Lyrics {
    let tick = |v: &Value| v.as_f64().unwrap_or(0.0) as f32 / 1e7; let all = v["Lyrics"].as_array().cloned().unwrap_or_default(); let synced = all.iter().any(|l| l["Start"].as_f64().is_some_and(|t| t > 0.0));
    let lines = all.iter().take(LINES).map(|l| {
        let t = cut(l["Text"].as_str().unwrap_or_default()); let mut o = line(tick(&l["Start"]), 0.0, t); let mut cues = l["Cues"].as_array().cloned().unwrap_or_default(); cues.truncate(LETTERS); if cues.is_empty() || !o.words.is_empty() { return o }
        let text = t.trim_end(); let units = text.encode_utf16().count() as u64; let last = cues.iter().filter_map(|c| c["EndPosition"].as_u64()).max().unwrap_or(0); let bytes = last > units || (last.saturating_add(1) >= text.len() as u64 && last.saturating_add(1) != units && last != units);
        let byte = |n: u64| { if bytes { return (n as usize).min(text.len()) } let mut u = 0; for (i, c) in text.char_indices() { if u >= n { return i } u += c.len_utf16() as u64 } text.len() }; let from: Vec<usize> = cues.iter().map(|c| byte(c["Position"].as_u64().unwrap_or(0))).collect();
        let mut words: Vec<Word> = cues.iter().enumerate().filter_map(|(i, c)| { let a = from[i]; let b = from.get(i + 1).copied().unwrap_or(text.len()); let t = text.get(a..b)?; let (x, y) = (t.len() - t.trim_start().len(), t.trim_end().len()); (x < y).then(|| Word { at: tick(&c["Start"]), end: tick(&c["End"]), from: a + x, to: a + y }) }).collect(); o.text = text.to_owned();
        // A word that starts well before the last one ends is a second voice, written on after the first.
        if let Some(k) = (1..words.len()).find(|&i| words[i].at < words[i - 1].end.min(words[i - 1].at + 9.0) - 0.25 || words[i].at < words[i - 1].at) { let cut = words[k].from; let mut w = words.split_off(k); w.retain(|w| w.from >= cut); for w in &mut w { w.from -= cut; w.to -= cut } o.back = Some(Box::new(Line { at: w.first().map_or(o.at, |w| w.at), text: text[cut..].to_owned(), words: w, ..Default::default() })); o.text = text[..cut].trim_end().to_owned() } o.words = words; o
    }).collect();
    let early = tick(&v["Metadata"]["Offset"]); let mut l = Lyrics { synced, lines, online: false }; if early != 0.0 { for x in &mut l.lines { shift(x, early) } } l.settle()
}

/// Reads LRCLIB's lyricsfile, which is YAML with times in milliseconds.
pub fn lyricsfile(t: &str) -> Lyrics {
    let Some(y) = Some(t).filter(|t| plain_yaml(t)).and_then(|t| YamlLoader::load_from_str(t).ok()).and_then(|v| v.into_iter().next()) else { return Lyrics::default() }; let ms = |y: &Yaml| y.as_f64().or(y.as_i64().map(|i| i as f64)).unwrap_or(0.0) as f32 / 1000.0; let s = |y: &Yaml| match y { Yaml::String(s) | Yaml::Real(s) => s.clone(), Yaml::Integer(i) => i.to_string(), Yaml::Boolean(b) => b.to_string(), _ => String::new() };
    let lines: Vec<Line> = y["lines"].as_vec().into_iter().flatten().take(LINES).map(|l| { let text = cut(s(&l["text"]).trim()).to_owned(); let words = place(&text, l["words"].as_vec().into_iter().flatten().take(LETTERS).map(|w| (ms(&w["start_ms"]), ms(&w["end_ms"]), s(&w["text"])))); Line { at: ms(&l["start_ms"]), end: ms(&l["end_ms"]), words, text, ..Default::default() } }).collect();
    if lines.iter().any(|l| l.at > 0.0) { Lyrics { synced: true, lines, online: true }.settle() } else { Lyrics { online: true, ..Lyrics::plain(&s(&y["plain"])) } }
}
/// Turns one LRCLIB record into the richest lyrics it holds.
pub fn lrclib(v: &Value) -> Lyrics {
    let s = |k: &str| v[k].as_str().unwrap_or_default(); let mut l = lyricsfile(s("lyricsfile")); if l.lines.is_empty() || !l.synced { let t = lrc(s("syncedLyrics")); if t.synced { l = t } } if l.lines.is_empty() { l = Lyrics::plain(s("plainLyrics")) } l.lines.retain(|x| l.synced || !x.text.is_empty() || x.at == 0.0); l.online = true;
    // Written there by `choose`.
    if let Some(by) = v["shift"].as_f64() { for x in &mut l.lines { shift(x, -by as f32) } } l
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn cut(l: &Line) -> Vec<&str> { l.words.iter().map(|w| &l.text[w.from..w.to]).collect() }

    #[test] fn reads_word_times_in_lrc() {
        let l = lrc("[ar:x]\n[00:01.00]<00:01.00>Slow <00:01.50>light<00:02.40>\n[00:03.00]Plain line\n[00:20.00] <00:20.10> one <00:20.60> two"); assert!(l.synced && l.rich());
        assert_eq!(cut(&l.lines[0]), ["Slow", "light"]); assert_eq!((l.lines[0].words[0].end, l.lines[0].words[1].end), (1.5, 2.4)); assert!(l.lines[1].words.is_empty()); assert!(l.lines[2].rest, "a long gap is marked"); assert_eq!(l.lines[3].text, "one two"); assert!(l.lines[3].words[1].end > 20.6);
    }
    #[test] fn reads_opensubsonic_words_voices_and_translations() {
        let v = json!({ "structuredLyrics": [{ "kind": "main", "synced": true, "offset": 100, "line": [{ "start": 1100, "end": 3100, "value": "눈 hello" }, { "start": 3100, "end": 5100, "value": "Answer" }], "agents": [{ "id": "a", "role": "main" }, { "id": "b", "role": "voice" }, { "id": "c", "role": "bg" }],
            "cueLine": [{ "index": 0, "agentId": "a", "start": 1100, "end": 3100, "value": "눈 hello", "cue": [{ "start": 1100, "end": 1600, "byteStart": 0, "byteEnd": 2 }, { "start": 1600, "end": 3100, "byteStart": 4, "byteEnd": 8 }] }, { "index": 0, "agentId": "c", "start": 2100, "end": 3100, "value": "ooh", "cue": [{ "start": 2100, "end": 3100, "byteStart": 0, "byteEnd": 2 }] }, { "index": 1, "agentId": "b", "start": 3100, "end": 5100, "value": "Answer", "cue": [{ "start": 3100, "end": 5100, "byteStart": 0, "byteEnd": 5 }] }] },
            { "kind": "translation", "synced": true, "line": [{ "start": 1000, "value": "Snow, hello" }, { "start": 3000, "value": "Reply" }] }] });
        let l = subsonic(&v); assert_eq!(cut(&l.lines[0]), ["눈", "hello"]); assert!((l.lines[0].at - 1.0).abs() < 1e-4); assert_eq!(l.lines[0].back.as_ref().unwrap().text, "ooh"); assert!(!l.lines[0].far && l.lines[1].far); assert_eq!((l.lines[0].means.as_str(), l.lines[1].means.as_str()), ("Snow, hello", "Reply"));
    }
    #[test] fn reads_jellyfin_cues() { let v = json!({ "Lyrics": [{ "Text": "Hey 🎻 you", "Start": 10000000, "Cues": [{ "Position": 0, "EndPosition": 4, "Start": 10000000, "End": 15000000 }, { "Position": 4, "EndPosition": 7, "Start": 15000000, "End": 20000000 }, { "Position": 7, "EndPosition": 10, "Start": 20000000 }] }] }); let l = jellyfin(&v); assert_eq!(cut(&l.lines[0]), ["Hey", "🎻", "you"]); assert_eq!(l.lines[0].words[1].at, 1.5);
        // As Navidrome sends it: byte offsets, and backing vocals run on behind the line.
        let v = json!({ "Lyrics": [{ "Text": "月が 光る ooh", "Start": 10000000, "Cues": [{ "Position": 0, "EndPosition": 5, "Start": 10000000, "End": 15000000 }, { "Position": 7, "EndPosition": 12, "Start": 15000000, "End": 30000000 }, { "Position": 14, "EndPosition": 16, "Start": 14000000, "End": 30000000 }] }] }); let l = jellyfin(&v); assert_eq!(cut(&l.lines[0]), ["月が", "光る"]); assert_eq!(l.lines[0].words[1].end, 3.0); let b = l.lines[0].back.as_ref().unwrap(); assert_eq!((b.text.as_str(), cut(b)), ("ooh", vec!["ooh"])); }
    #[test] fn reads_lyricsfile() { let l = lyricsfile("version: '1.0'\nlines:\n- text: Hold on\n  start_ms: 1000\n  end_ms: 2500\n  words:\n  - text: 'Hold '\n    start_ms: 1000\n  - text: 'on'\n    start_ms: 1800\n- text: 1999\n  start_ms: 3000\n"); assert!(l.rich()); assert_eq!(cut(&l.lines[0]), ["Hold", "on"]); assert_eq!((l.lines[0].words[0].end, l.lines[0].words[1].end), (1.8, 2.5)); assert_eq!(l.lines[1].text, "1999"); }
    #[test] fn survives_rubbish() { for t in ["", "[", "[00:", "<>", "[00:01.00]<00:xx>a", "[99:99.99]<1:2>é<", "a: [b", "lines: 3"] { lrc(t); lyricsfile(t); } subsonic(&json!({ "structuredLyrics": [{ "synced": true, "line": [{ "start": 5, "value": "é" }], "cueLine": [{ "index": 0, "value": "é", "cue": [{ "start": 1, "byteStart": 1, "byteEnd": 900 }] }, { "index": 9 }] }] })); jellyfin(&json!({ "Lyrics": [{ "Text": null, "Cues": [{}] }] })); }
    /// What strangers can send may be nonsense, but never more than Nyckel can hold.
    #[test] fn hostile_lyrics_do_no_harm() {
        let mut bomb = String::from("lines: &a0 [x,x,x,x,x,x,x,x,x]\n"); for i in 1..12 { bomb += &format!("a{i}: &a{i} [{}]\n", vec![format!("*a{}", i - 1); 9].join(",")) } for t in [bomb, "- ".repeat(100_000) + "x", "[".repeat(100_000), format!("plain: {}", "x".repeat(2 << 20))] { assert!(lyricsfile(&t).lines.is_empty()) }
        let l = lrc(&format!("{}{}", "[00:01.00]".repeat(50_000), "é".repeat(500_000))); assert!(l.lines.len() <= LINES && l.lines.iter().all(|l| l.text.len() <= LETTERS)); assert!(lrc(&"[00:01.00]a\n".repeat(200_000)).lines.len() <= LINES); assert!(Lyrics::plain(&"a\n".repeat(200_000)).lines.len() <= LINES);
        let many = vec![json!({ "Position": u64::MAX, "EndPosition": u64::MAX, "Start": 1e99 }); 50_000]; let cue = json!({ "byteStart": 0, "byteEnd": u64::MAX, "start": 1e99, "end": -1e99 });
        for l in [lrc("[inf:00]a\n[1e30:00]b\n[00:01]<inf:2>c <00:03>d"), lyricsfile("lines:\n- text: a\n  start_ms: .inf\n- text: b\n  start_ms: 1e99\n- text: c\n  start_ms: 5"), jellyfin(&json!({ "Lyrics": [{ "Text": "é".repeat(50_000), "Start": 1e99, "Cues": many }] })), subsonic(&json!({ "structuredLyrics": [{ "synced": true, "offset": 1e99, "line": [{ "start": 1e99, "value": "é" }], "cueLine": [{ "index": 0, "value": "é", "cue": [cue] }] }] }))] {
            assert!(!l.lines.is_empty()); for l in &l.lines { assert!((0.0..=HOURS + 10_000.0).contains(&l.at) && l.end.is_finite()); for w in &l.words { assert!(w.at.is_finite() && w.end.is_finite() && !l.text[w.from..w.to].is_empty()) } }
        }
    }
    #[test] fn overlapping_singers_are_both_active() { let l = Lyrics { synced: true, lines: vec![Line { at: 1.0, end: 4.0, text: "a".into(), ..Default::default() }, Line { at: 2.0, end: 3.0, text: "b".into(), far: true, ..Default::default() }, Line { at: 5.0, end: 6.0, text: "c".into(), ..Default::default() }], online: false }.settle(); assert_eq!(l.active(2.5), (vec![0, 1], Some(0))); assert_eq!(l.active(4.5), (vec![], Some(1))); assert_eq!(l.active(0.2), (vec![], None)); }
}
