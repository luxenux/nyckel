//! Lyrics as every source is turned into them: lines, the timing of each word or syllable, a second
//! singer, backing vocals, translations, and the rests between lines.
use serde_json::Value;
use yaml_rust2::{Yaml, YamlLoader};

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
pub struct Lyrics {
    pub synced: bool, pub lines: Vec<Line>, pub online: bool,
    /// The word times are worked out from the line times, not measured.
    pub guessed: bool,
}

/// Pauses shorter than this aren't worth marking.
const REST: f32 = 4.0;

impl Lyrics {
    /// Whether single words are timed, not just lines.
    pub fn rich(&self) -> bool { self.lines.iter().any(|l| l.words.len() > 1) }
    /// Whether any line carries a translation or a pronunciation.
    pub fn glossed(&self) -> bool { self.lines.iter().any(|l| !l.said.is_empty() || !l.means.is_empty()) }
    pub fn plain(t: &str) -> Lyrics { Lyrics { lines: t.trim().lines().map(|l| Line { text: l.trim().to_owned(), ..Default::default() }).collect(), ..Default::default() } }
    /// Puts lines in order, fills in the ends that sources leave out, and marks the rests.
    pub fn settle(mut self) -> Lyrics {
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
    /// Gives every line word times when only the lines are timed, so all songs light up word by word.
    /// Times that were measured are never touched.
    pub fn guess(mut self) -> Lyrics {
        if !self.synced || self.rich() { return self }
        for l in &mut self.lines { l.words = pace(&l.text, l.at, l.end); if let Some(b) = &mut l.back { b.words = pace(&b.text, b.at, b.end) } } self.guessed = true; self
    }
    /// Which lines are being sung at `t`, and which one the view should rest on.
    pub fn active(&self, t: f32) -> (Vec<usize>, Option<usize>) {
        let n = self.lines.partition_point(|l| l.at <= t); let on: Vec<usize> = (n.saturating_sub(8)..n).filter(|&i| t < self.lines[i].end).collect(); let at = on.first().copied().or(n.checked_sub(1)); (on, at)
    }
}
/// Scripts written without spaces, where every character is about one syllable.
fn dense(c: char) -> bool { matches!(c as u32, 0x3040..=0x30FF | 0x3400..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF) }
/// About how many syllables a word takes to sing.
fn syllables(w: &str) -> f32 {
    let (mut n, mut other, mut was) = (0.0f32, 0, false); let low = w.to_lowercase();
    for c in low.chars() {
        // Small kana and the long vowel mark belong to the sound before them.
        if dense(c) { n += if "ゃゅょぁぃぅぇぉャュョァィゥェォ".contains(c) { 0.0 } else { 1.0 }; was = false; continue }
        if c.is_ascii_digit() { n += 1.3; was = false; continue }
        let v = "aeiouyàáâãäåæèéêëìíîïòóôõöøœùúûüýÿąęıőűůāēīōūаеёиоуыэюяіїєαεηιουωάέήίόύώ".contains(c); if v && !was { n += 1.0 } was = v; other += (c.is_alphabetic() && !v) as u32;
    }
    // A silent e, as in "time", but not in "the" or "little".
    let bare = low.trim_end_matches(|c: char| !c.is_alphabetic()); if n > 1.0 && bare.is_ascii() && bare.ends_with('e') && !bare.ends_with("le") && !bare.ends_with("ee") { n -= 1.0 }
    if n == 0.0 { (other as f32 * 0.4).max(1.0) } else { n }
}
/// Shares a line's time out over its words: by syllables, with a breath at commas and a longer last word.
fn pace(text: &str, at: f32, end: f32) -> Vec<Word> {
    let mut bits: Vec<(usize, usize)> = vec![]; let mut from = None;
    for (i, c) in text.char_indices() {
        let to = i + c.len_utf8(); if c.is_whitespace() { from = None; continue }
        // Signs stay with the letter before them, or lead into the one after.
        let glue = !c.is_alphanumeric(); match from { Some(d) if glue || !(d || dense(c)) => bits.last_mut().unwrap().1 = to, Some(_) if bits.last().is_some_and(|b| !text[b.0..b.1].contains(char::is_alphanumeric)) => bits.last_mut().unwrap().1 = to, _ => bits.push((i, to)) } if !glue || from.is_none() { from = Some(dense(c)) }
    }
    let n = bits.len(); if n == 0 || end <= at { return vec![] }
    let parts: Vec<(f32, f32)> = bits.iter().enumerate().map(|(i, b)| { let w = &text[b.0..b.1]; let last = i + 1 == n; (syllables(w) + if last { 0.8 } else { 0.0 }, if !last && w.ends_with([',', '.', ';', ':', '?', '!', '…', '、', '。', '，', '！', '？', '—']) { 0.7 } else { 0.0 }) }).collect();
    // Nobody stretches a few words over a long gap, so the pace has a limit. Against 91 songs with measured word
    // times, these limits put half of all words within 0.2 seconds, and two in three within 0.3.
    let each = ((end - at) * 0.94 / parts.iter().map(|p| p.0 + p.1).sum::<f32>()).min(if text.contains(dense) { 0.46 } else { 0.32 }); let mut t = at;
    bits.iter().zip(parts).map(|(b, (long, wait))| { let w = Word { at: t, end: t + long * each, from: b.0, to: b.1 }; t = w.end + wait * each; w }).collect()
}
/// Word ends run up to the next word at most, and never backwards.
fn tidy(w: &mut Vec<Word>) { for i in 0..w.len() { if let Some(n) = w.get(i + 1).map(|n| n.at) { let x = &mut w[i]; if x.end <= x.at { x.end = n } x.end = x.end.min(n.max(x.at)) } let x = &mut w[i]; x.end = x.end.max(x.at + 0.03) } }
/// Finds each piece of a line in turn, so differences in spacing don't throw the rest off.
fn place(text: &str, parts: impl Iterator<Item = (f32, f32, String)>) -> Vec<Word> {
    let (mut at, mut out) = (0, vec![]); for (a, e, s) in parts { let s = s.trim(); if s.is_empty() { continue } let Some(k) = text[at..].find(s) else { continue }; let from = at + k; at = from + s.len(); out.push(Word { at: a, end: e, from, to: at }) } out
}
fn stamp(t: &str) -> Option<f32> { let (m, s) = t.split_once(':')?; let (m, s): (f32, f32) = (m.trim().parse().ok()?, s.trim().replace(':', ".").parse().ok()?); (m >= 0.0 && s >= 0.0).then_some(m * 60.0 + s) }
/// Reads word times written inside a line, as in "<00:12.04>Hello <00:12.50>world<00:13.10>".
fn inline(t: &str) -> Option<(String, Vec<Word>)> {
    if !t.contains('<') { return None } let (mut text, mut parts, mut rest, mut at) = (String::new(), vec![], t, None::<f32>);
    while let Some(i) = rest.find('<') { let Some(j) = rest[i..].find('>').map(|j| i + j) else { break }; let Some(s) = stamp(&rest[i + 1..j]) else { return None }; let bit = &rest[..i]; text.push_str(bit); if let Some(a) = at { parts.push((a, s, bit.to_owned())) } at = Some(s); rest = &rest[j + 1..] }
    let a = at?; text.push_str(rest); if !rest.trim().is_empty() { parts.push((a, 0.0, rest.to_owned())) } let text = text.split_whitespace().collect::<Vec<_>>().join(" "); let words = place(&text, parts.into_iter()); Some((text, words))
}
/// A line of text that may have word times written into it.
fn line(at: f32, end: f32, t: &str) -> Line { match inline(t) { Some((text, words)) => Line { at, end, text, words, ..Default::default() }, None => Line { at, end, text: t.trim().to_owned(), ..Default::default() } } }

/// Reads the "[01:23.45] words" format, with or without word times.
pub fn lrc(t: &str) -> Lyrics {
    let mut lines = vec![]; let mut early = 0.0;
    for l in t.lines() {
        let mut rest = l.trim(); let mut at = vec![]; if let Some(v) = rest.strip_prefix("[offset:").and_then(|r| r.strip_suffix(']')) { early = v.trim().parse::<f32>().unwrap_or(0.0) / 1000.0; continue }
        while let Some((tag, r)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) { let Some(s) = stamp(tag) else { break }; at.push(s); rest = r }
        for a in at { lines.push(line(a, 0.0, rest)) }
    }
    if early != 0.0 { for l in &mut lines { shift(l, early) } } Lyrics { synced: !lines.is_empty(), lines, online: false, guessed: false }.settle()
}
fn shift(l: &mut Line, early: f32) { let f = |t: &mut f32| if *t > 0.0 { *t = (*t - early).max(0.0) }; f(&mut l.at); f(&mut l.end); for w in &mut l.words { f(&mut w.at); f(&mut w.end) } if let Some(b) = &mut l.back { shift(b, early) } }

/// Reads OpenSubsonic's `lyricsList`: plain or timed lines, and from version 2 on also word times,
/// singers, translations and pronunciations.
pub fn subsonic(v: &Value) -> Lyrics {
    let list = |v: &Value, k: &str| v[k].as_array().cloned().unwrap_or_default(); let s = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_owned(); let ms = |v: &Value, k: &str| v[k].as_f64().unwrap_or(0.0) as f32 / 1000.0;
    let all = list(v, "structuredLyrics"); let kind = |l: &Value| l["kind"].as_str().unwrap_or("main").to_owned();
    let Some(m) = all.iter().filter(|l| kind(l) == "main").max_by_key(|l| (l["synced"] == true) as u8 * 2 + !list(l, "cueLine").is_empty() as u8) else { return Lyrics::default() };
    let synced = m["synced"] == true; let mut lines: Vec<Line> = list(m, "line").iter().map(|l| line(ms(l, "start"), ms(l, "end"), &s(l, "value"))).collect();
    let agents = list(m, "agents"); let role = |id: &str| agents.iter().find(|a| s(a, "id") == id).map_or("main".to_owned(), |a| s(a, "role")); let mut extra = vec![]; let mut told = vec![false; lines.len()];
    for c in list(m, "cueLine") {
        let i = c["index"].as_u64().unwrap_or(u64::MAX) as usize; let Some(own) = lines.get(i) else { continue }; let raw = s(&c, "value"); let text = raw.trim_end().to_owned();
        // Offsets are bytes of the value, and the last one is included.
        let words: Vec<Word> = list(&c, "cue").iter().filter_map(|q| { let from = q["byteStart"].as_u64()? as usize; let to = (q["byteEnd"].as_u64()? as usize + 1).min(text.len()); let t = text.get(from..to)?; let (a, b) = (t.len() - t.trim_start().len(), t.trim_end().len()); (a < b).then(|| Word { at: ms(q, "start"), end: ms(q, "end"), from: from + a, to: from + b }) }).collect();
        let at = if c["start"].is_number() { ms(&c, "start") } else { words.first().map_or(own.at, |w| w.at) }; let r = role(c["agentId"].as_str().unwrap_or("")); let l = Line { at, end: ms(&c, "end"), text, words, far: r == "voice", ..Default::default() };
        if r == "bg" { lines[i].back = Some(Box::new(l)) } else if told[i] { extra.push(l) } else { told[i] = true; let back = lines[i].back.take(); lines[i] = Line { back, ..l } }
    }
    // Some sources repeat the backing vocals inside the line itself. They are only shown once.
    for l in &mut lines { if let Some(b) = &l.back && l.words.is_empty() && l.text == b.text { let b = l.back.take().unwrap(); *l = *b } }
    lines.extend(extra); let early = ms(m, "offset"); if early != 0.0 { for l in &mut lines { shift(l, early) } }
    for o in all.iter().filter(|l| ["translation", "pronunciation"].contains(&kind(l).as_str())) {
        let said = kind(o) == "pronunciation"; let early = ms(o, "offset"); let other = list(o, "line"); let same = other.len() == lines.len();
        for (i, x) in other.iter().enumerate() { let t = (ms(x, "start") - early).max(0.0); let to = if o["synced"] == true && synced { lines.iter_mut().min_by(|a, b| (a.at - t).abs().total_cmp(&(b.at - t).abs())).filter(|l| (l.at - t).abs() < 0.8) } else if same { lines.get_mut(i) } else { None }; if let Some(l) = to { let f = if said { &mut l.said } else { &mut l.means }; if f.is_empty() { *f = s(x, "value").trim().to_owned(); if *f == l.text { f.clear() } } } }
    }
    Lyrics { synced, lines, online: false, guessed: false }.settle()
}

/// Reads Jellyfin's `LyricDto`. Its times are ticks of 100 nanoseconds. Its cues count UTF-16 units,
/// though some compatible servers count bytes.
pub fn jellyfin(v: &Value) -> Lyrics {
    let tick = |v: &Value| v.as_f64().unwrap_or(0.0) as f32 / 1e7; let all = v["Lyrics"].as_array().cloned().unwrap_or_default(); let synced = all.iter().any(|l| l["Start"].as_f64().is_some_and(|t| t > 0.0));
    let lines = all.iter().map(|l| {
        let t = l["Text"].as_str().unwrap_or_default(); let mut o = line(tick(&l["Start"]), 0.0, t); let cues = l["Cues"].as_array().cloned().unwrap_or_default(); if cues.is_empty() || !o.words.is_empty() { return o }
        let text = t.trim_end(); let units = text.encode_utf16().count() as u64; let last = cues.iter().filter_map(|c| c["EndPosition"].as_u64()).max().unwrap_or(0); let bytes = last > units || (last + 1 >= text.len() as u64 && last + 1 != units && last != units);
        let byte = |n: u64| { if bytes { return (n as usize).min(text.len()) } let mut u = 0; for (i, c) in text.char_indices() { if u >= n { return i } u += c.len_utf16() as u64 } text.len() }; let from: Vec<usize> = cues.iter().map(|c| byte(c["Position"].as_u64().unwrap_or(0))).collect();
        let mut words: Vec<Word> = cues.iter().enumerate().filter_map(|(i, c)| { let a = from[i]; let b = from.get(i + 1).copied().unwrap_or(text.len()); let t = text.get(a..b)?; let (x, y) = (t.len() - t.trim_start().len(), t.trim_end().len()); (x < y).then(|| Word { at: tick(&c["Start"]), end: tick(&c["End"]), from: a + x, to: a + y }) }).collect(); o.text = text.to_owned();
        // A word that starts well before the last one ends is a second voice, written on after the first.
        if let Some(k) = (1..words.len()).find(|&i| words[i].at < words[i - 1].end.min(words[i - 1].at + 9.0) - 0.25 || words[i].at < words[i - 1].at) { let cut = words[k].from; let mut w = words.split_off(k); for w in &mut w { w.from -= cut; w.to -= cut } o.back = Some(Box::new(Line { at: w[0].at, text: text[cut..].to_owned(), words: w, ..Default::default() })); o.text = text[..cut].trim_end().to_owned() } o.words = words; o
    }).collect();
    let early = tick(&v["Metadata"]["Offset"]); let mut l = Lyrics { synced, lines, online: false, guessed: false }; if early != 0.0 { for x in &mut l.lines { shift(x, early) } } l.settle()
}

/// Reads LRCLIB's lyricsfile, which is YAML with times in milliseconds.
pub fn lyricsfile(t: &str) -> Lyrics {
    let Some(y) = YamlLoader::load_from_str(t).ok().and_then(|v| v.into_iter().next()) else { return Lyrics::default() }; let ms = |y: &Yaml| y.as_f64().or(y.as_i64().map(|i| i as f64)).unwrap_or(0.0) as f32 / 1000.0; let s = |y: &Yaml| match y { Yaml::String(s) | Yaml::Real(s) => s.clone(), Yaml::Integer(i) => i.to_string(), Yaml::Boolean(b) => b.to_string(), _ => String::new() };
    let lines: Vec<Line> = y["lines"].as_vec().into_iter().flatten().map(|l| { let text = s(&l["text"]).trim().to_owned(); let words = place(&text, l["words"].as_vec().into_iter().flatten().map(|w| (ms(&w["start_ms"]), ms(&w["end_ms"]), s(&w["text"])))); Line { at: ms(&l["start_ms"]), end: ms(&l["end_ms"]), words, text, ..Default::default() } }).collect();
    if lines.iter().any(|l| l.at > 0.0) { Lyrics { synced: true, lines, online: true, guessed: false }.settle() } else { Lyrics { online: true, ..Lyrics::plain(&s(&y["plain"])) } }
}
/// Turns one LRCLIB record into the richest lyrics it holds.
pub fn lrclib(v: &Value) -> Lyrics {
    let s = |k: &str| v[k].as_str().unwrap_or_default(); let mut l = lyricsfile(s("lyricsfile")); if l.lines.is_empty() || !l.synced { let t = lrc(s("syncedLyrics")); if t.synced { l = t } } if l.lines.is_empty() { l = Lyrics::plain(s("plainLyrics")) } l.lines.retain(|x| l.synced || !x.text.is_empty() || x.at == 0.0); l.online = true; l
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
    #[test] fn guesses_words_from_lines() {
        let l = lrc("[00:10.00]Hold on, little lantern\n[00:14.00]月が光る。\n[00:18.00]...\n[00:20.00](ooh) « ah »\n[00:23.00]שלום עולם\n[00:40.00]Go").guess(); assert!(l.guessed && l.rich());
        let text = |i: usize| { let x = l.lines.iter().filter(|l| !l.rest).nth(i).unwrap(); x.words.iter().map(|w| &x.text[w.from..w.to]).collect::<Vec<_>>() };
        assert_eq!(text(0), ["Hold", "on,", "little", "lantern"]); assert_eq!(text(1), ["月", "が", "光", "る。"]); assert_eq!(text(3), ["(ooh)", "«", "ah", "»"]); assert_eq!(text(4).len(), 2);
        for x in l.lines.iter().filter(|l| !l.rest) { assert!(x.words[0].at == x.at && x.words.last().unwrap().end <= x.end + 0.01, "{x:?}"); for w in x.words.windows(2) { assert!(w[0].end <= w[1].at + 1e-4 && w[0].end > w[0].at) } }
        let hold = &l.lines.iter().find(|l| l.text.starts_with("Hold")).unwrap().words; assert!(hold[2].at > hold[1].end + 0.1 && hold[2].end - hold[2].at > hold[0].end - hold[0].at);
    }
    #[test] fn never_guesses_over_real_times() { let l = lrc("[00:01.00]<00:01.00>one <00:02.50>two<00:03.00>\n[00:04.00]three four"); assert_eq!(l.clone().guess(), l); let p = Lyrics::plain("one two"); assert_eq!(p.clone().guess(), p) }
    #[test] fn counts_syllables() { for (w, n) in [("time", 1.0), ("the", 1.0), ("little", 2.0), ("gradually", 3.0), ("rhythm", 1.0), ("brr", 1.2), ("きょう", 2.0), ("사랑", 2.0), ("луна", 2.0)] { assert!((syllables(w) - n).abs() < 0.21, "{w}: {}", syllables(w)) } }
    #[test] fn survives_rubbish() { for t in ["", "[", "[00:", "<>", "[00:01.00]<00:xx>a", "[99:99.99]<1:2>é<", "a: [b", "lines: 3"] { lrc(t); lyricsfile(t); } subsonic(&json!({ "structuredLyrics": [{ "synced": true, "line": [{ "start": 5, "value": "é" }], "cueLine": [{ "index": 0, "value": "é", "cue": [{ "start": 1, "byteStart": 1, "byteEnd": 900 }] }, { "index": 9 }] }] })); jellyfin(&json!({ "Lyrics": [{ "Text": null, "Cues": [{}] }] })); }
    #[test] fn overlapping_singers_are_both_active() { let l = Lyrics { synced: true, lines: vec![Line { at: 1.0, end: 4.0, text: "a".into(), ..Default::default() }, Line { at: 2.0, end: 3.0, text: "b".into(), far: true, ..Default::default() }, Line { at: 5.0, end: 6.0, text: "c".into(), ..Default::default() }], online: false, guessed: false }.settle(); assert_eq!(l.active(2.5), (vec![0, 1], Some(0))); assert_eq!(l.active(4.5), (vec![], Some(1))); assert_eq!(l.active(0.2), (vec![], None)); }
}
