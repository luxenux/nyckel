//! Which font a line of text is set in. Rubik, the font Nyckel brings along, has Latin, Cyrillic, Hebrew and Arabic.
//! Everything else is set in a font of the computer, chosen for the line as a whole and in the line's own weight, so
//! that neighbouring letters always match. Chinese characters are drawn differently in Japan, China and Taiwan, and
//! the words alone often don't say which is meant. Then the names a line belongs with decide: its artist, its album.
use egui::{FontFamily, epaint::text::{FallbackRequest, FontData, FontInsert, FontProvider}};
use fontique::{Attributes, Collection, CollectionOptions, FallbackKey, FamilyId, FontWeight, GenericFamily, Language, QueryFamily, QueryFont, QueryStatus, Script, SourceCache};
use skrifa::{FontRef, MetadataProvider};
use std::{cell::RefCell, collections::{HashMap, HashSet, hash_map::DefaultHasher}, hash::{Hash, Hasher}, sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError, atomic::{AtomicU32, Ordering::Relaxed}}};
use unicode_script::{Script as Letters, UnicodeScript};

/// The four ways to draw a Chinese character, in the order they are tried when nothing speaks for one of them.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Tongue { Japanese, Simplified, Traditional, Korean }
use Tongue::*;
const TONGUES: [Tongue; 4] = [Japanese, Simplified, Traditional, Korean];
/// How badly each of the four fits. 0 is a good fit.
type Fit = [f32; 4];

/// What a line needs beyond Rubik.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Need {
    /// Nothing, or only signs like ♪ and ★ that belong to no script. Those are looked up one by one.
    None,
    East(Tongue),
    /// Another script. `mixed` if Rubik has some of the line's letters in it but not all, as in Vietnamese and Urdu.
    Of(Script, bool),
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(PoisonError::into_inner) }
fn key(s: &str) -> u64 { let mut h = DefaultHasher::new(); s.hash(&mut h); h.finish() }

// ---- letters ---------------------------------------------------------------------------------------
static OURS: LazyLock<HashSet<u32>> = LazyLock::new(|| FontRef::new(crate::widgets::RUBIK).map(|f| f.charmap().mappings().map(|m| m.0).collect()).unwrap_or_default());
/// Whether Rubik lacks something that is there to be seen. The private letters are our icons.
fn lacks(c: char) -> bool { !c.is_ascii() && !c.is_control() && !c.is_whitespace() && !matches!(c as u32, 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xE000..=0xF8FF | 0xFE00..=0xFE0F | 0xFEFF | 0xE0000..) && !OURS.contains(&(c as u32)) }
/// Letters and signs only the fonts of East Asia have.
fn eastern(c: char) -> bool { c >= '\u{1100}' && (matches!(c as u32, 0x2E80..=0x33FF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF) || matches!(c.script(), Letters::Han | Letters::Hiragana | Letters::Katakana | Letters::Hangul | Letters::Bopomofo)) }
fn script(c: char) -> Option<Script> { match c.script() { Letters::Common | Letters::Inherited | Letters::Unknown => None, s => Script::parse(s.short_name()).ok() } }
fn need(s: &str) -> Need {
    let missing = || s.chars().filter(|c| lacks(*c)); if missing().any(eastern) { return Need::East(tongue(s)) }
    // An accent that Rubik lacks belongs to the letters around it.
    let of = missing().find_map(script).or_else(|| missing().any(|c| c.script() == Letters::Inherited).then(|| s.chars().find_map(script)).flatten());
    of.map_or(Need::None, |x| Need::Of(x, s.chars().any(|c| !lacks(c) && script(c) == Some(x))))
}

/// How well one Chinese character fits, by the official character sets: whether it is in them, and among the common ones.
fn fit_of(c: char) -> Fit {
    let mut buf = [0; 4]; let s = &*c.encode_utf8(&mut buf); let code = |e: &'static encoding_rs::Encoding| { let (b, _, bad) = e.encode(s); (!bad && b.len() == 2).then(|| u16::from_be_bytes([b[0], b[1]])) };
    const NO: f32 = -6.0;
    [match code(encoding_rs::SHIFT_JIS) { Some(..=0x9872) => 0.0, Some(0x989F..=0xEAA4) => -1.0, Some(_) => -2.0, None => NO },
     match code(encoding_rs::GBK) { Some(b) if b & 0xFF < 0xA1 => NO, Some(0xB0A1..=0xD7FE) => 0.0, Some(0xD8A1..=0xF7FE) => -1.0, _ => NO },
     match code(encoding_rs::BIG5) { Some(0xA440..=0xC67E) => 0.0, Some(0xC940..=0xF9FE) => -1.0, _ => NO },
     match code(encoding_rs::EUC_KR) { Some(0xCAA1..=0xFDFE) => 0.0, _ => NO }]
}
/// How well the words themselves fit. Hangul and kana settle it, though a single の is popular in China too.
fn fit(s: &str) -> Fit {
    let mut f: Fit = [0.0; 4]; let mut han = false;
    for c in s.chars() { let more = match c.script() { Letters::Hiragana | Letters::Katakana => [0.0, -5.0, -5.0, -8.0], Letters::Hangul => [-8.0, -8.0, -8.0, 0.0], Letters::Bopomofo => [-8.0, -8.0, 0.0, -8.0], Letters::Han if c != '々' => { han = true; fit_of(c) } _ => continue }; for (a, b) in f.iter_mut().zip(more) { *a += b } }
    if han { f[3] -= 1.0 } f
}
/// The same, as evidence for the words next to it: only the differences count, and no line counts for too much.
fn say(f: Fit) -> Fit { let best = f.iter().copied().fold(f32::MIN, f32::max); f.map(|x| (x - best).max(-6.0)) }

// ---- names that belong together --------------------------------------------------------------------
struct Name { fit: Fit, near: Vec<u64> }
#[derive(Default)]
struct Names { all: HashMap<u64, Name>, sum: Fit }
static NAMES: LazyLock<Mutex<Names>> = LazyLock::new(Mutex::default);
/// Goes up whenever there is something new to go by.
static ROUND: AtomicU32 = AtomicU32::new(0);

impl Names {
    fn add(&mut self, s: &str) -> u64 { let k = key(s); if !self.all.contains_key(&k) { let f = fit(s); for (a, b) in self.sum.iter_mut().zip(say(f)) { *a += b } self.all.insert(k, Name { fit: f, near: vec![] }); } k }
    fn tie(&mut self, a: u64, b: u64) -> bool { a != b && self.all.get_mut(&a).is_some_and(|n| { let new = n.near.len() < 48 && !n.near.contains(&b); if new { n.near.push(b) } new }) }
    fn mean<'a>(&self, of: impl Iterator<Item = &'a u64>) -> Fit { let (mut f, mut n): (Fit, f32) = ([0.0; 4], 0.0); for x in of.filter_map(|k| self.all.get(k)) { for (a, b) in f.iter_mut().zip(say(x.fit)) { *a += b } n += 1.0 } f.map(|x| x / n.max(1.0)) }
}
/// Remembers names that belong together: a song, its artist and its album.
pub fn together(names: &[&str]) {
    if names.iter().all(|s| !s.chars().any(eastern)) { return } let mut n = lock(&NAMES); let keys: Vec<u64> = names.iter().filter(|s| s.chars().any(eastern)).map(|s| n.add(s)).collect();
    let mut new = false; for a in &keys { for b in &keys { new |= n.tie(*a, *b) } } if new { ROUND.fetch_add(1, Relaxed); }
}
/// Remembers that these lines are one text, which is about the given names.
pub fn one_text<'a>(lines: impl Iterator<Item = &'a str> + Clone, names: &[&str]) {
    if !lines.clone().any(|s| s.chars().any(eastern)) { return } let whole = lines.clone().collect::<Vec<_>>().join("\n"); let mut n = lock(&NAMES); let w = n.add(&whole);
    for s in names.iter().filter(|s| s.chars().any(eastern)) { let k = n.add(s); n.tie(w, k); } for s in lines.filter(|s| s.chars().any(eastern)) { let k = n.add(s); n.tie(k, w); } ROUND.fetch_add(1, Relaxed);
}
/// Which of the four a line is in: by its own characters first, then by the names around it and the names around
/// those, then by the rest of the library, then by the language of the computer.
fn tongue(s: &str) -> Tongue {
    let n = lock(&NAMES); let (mut f, k) = (fit(s), key(s)); let mut add = |by: f32, more: Fit| for (a, b) in f.iter_mut().zip(more) { *a += b * by };
    // A line put together from several names, like "Go to 直線", goes by those.
    let near: Vec<u64> = match n.all.get(&k) { Some(x) => x.near.clone(), None => s.split(|c: char| c.is_ascii_graphic() || matches!(c, '·' | '•' | '–' | '—')).map(|x| key(x.trim())).filter(|k| n.all.contains_key(k)).collect() };
    add(1.0, n.mean(near.iter())); add(0.5, n.mean(near.iter().filter_map(|k| n.all.get(k)).flat_map(|x| &x.near).filter(|x| **x != k)));
    add(0.25, n.sum.map(|x| x / n.all.len().max(1) as f32)); if let Some(i) = home().and_then(|t| TONGUES.iter().position(|x| *x == t)) { let mut l = [-1.0; 4]; l[i] = 0.0; add(0.1, l) }
    let mut best = 0; for i in 1..4 { if f[i] > f[best] { best = i } } TONGUES[best]
}

// ---- the computer's fonts --------------------------------------------------------------------------
static LOCALE: LazyLock<Option<Language>> = LazyLock::new(|| Language::parse(&sys_locale::get_locale()?).ok());
fn home() -> Option<Tongue> { let l = LOCALE.as_ref()?; match l.language() { "ja" => Some(Japanese), "ko" => Some(Korean), "zh" if l.script() == Some("Hant") || matches!(l.region(), Some("TW" | "HK" | "MO")) => Some(Traditional), "zh" => Some(Simplified), _ => None } }

struct System { all: Collection, files: SourceCache, tried: HashMap<Need, Vec<FamilyId>> }
static SYSTEM: OnceLock<Mutex<System>> = OnceLock::new();
/// Looking through all the fonts takes a moment, so `start` has it done ahead of time. Whoever needs one earlier waits.
fn system() -> MutexGuard<'static, System> { lock(SYSTEM.get_or_init(|| Mutex::new(System { all: Collection::new(CollectionOptions { shared: false, system_fonts: true }), files: SourceCache::default(), tried: HashMap::new() }))) }
pub fn start() { let _ = std::thread::Builder::new().name("fonts".into()).spawn(|| drop(system())); }

impl Tongue {
    /// The fonts Windows and macOS set their own menus in. Linux knows best itself.
    fn names(self) -> &'static [&'static str] { match self { Japanese => &["Yu Gothic UI", "Meiryo UI", "Hiragino Sans"], Simplified => &["Microsoft YaHei UI", "Microsoft YaHei", "PingFang SC", "Hiragino Sans GB"], Traditional => &["Microsoft JhengHei UI", "Microsoft JhengHei", "PingFang TC"], Korean => &["Malgun Gothic", "Apple SD Gothic Neo"] } }
    /// Script and language to ask the system for. It takes plain `zh` for "any", so Singapore stands for China.
    fn ask(self) -> (&'static [u8; 4], &'static str) { match self { Japanese => (b"Hani", "ja"), Simplified => (b"Hani", "zh-SG"), Traditional => (b"Hani", "zh-TW"), Korean => (b"Hang", "ko") } }
}
/// Whether there is something to draw for a letter: an outline, a picture, or layers of colour.
fn draws(f: &QueryFont, c: char) -> bool {
    let Some(g) = f.charmap().and_then(|m| m.map(c)).filter(|g| *g != 0).map(skrifa::GlyphId::new) else { return false }; let Ok(r) = FontRef::from_index(f.blob.as_ref(), f.index) else { return false };
    r.outline_glyphs().get(g).is_some() || r.color_glyphs().get(g).is_some() || r.bitmap_strikes().glyph_for_size(skrifa::instance::Size::unscaled(), g).is_some()
}
impl System {
    fn generic(&mut self, g: &[GenericFamily], out: &mut Vec<FamilyId>) { for g in g { out.extend(self.all.generic_families(*g)) } }
    fn fallback(&mut self, script: Script, l: Option<&Language>, out: &mut Vec<FamilyId>) { out.extend(self.all.fallback_families(FallbackKey::new(script, l))) }
    /// Every font to consider, the best first.
    fn families(&mut self, need: Need) -> Vec<FamilyId> {
        if let Some(v) = self.tried.get(&need) { return v.clone() } use GenericFamily::*; let mut v = vec![];
        match need {
            Need::East(t) => { for t in std::iter::once(t).chain(TONGUES.into_iter().filter(|x| *x != t)) { v.extend(t.names().iter().filter_map(|n| self.all.family_id(n))); let (s, l) = t.ask(); self.fallback(Script::from_bytes(*s), Language::parse(l).ok().as_ref(), &mut v) } self.generic(&[SansSerif], &mut v) }
            Need::Of(s, _) => { self.generic(&[SystemUi, SansSerif], &mut v); self.fallback(s, LOCALE.as_ref(), &mut v) }
            Need::None => { self.generic(&[SystemUi, SansSerif], &mut v); v.extend(["Segoe UI Symbol", "Apple Symbols"].iter().filter_map(|n| self.all.family_id(n))); self.generic(&[Emoji, Math, Serif, Monospace], &mut v); v.extend(self.families(Need::East(home().unwrap_or(Japanese)))) }
        }
        let mut seen = HashSet::new(); v.retain(|x| seen.insert(*x)); self.tried.insert(need, v.clone()); v
    }
    /// The fonts of a family that come closest to a weight. Some split their letters over several files.
    fn fonts(&mut self, id: FamilyId, weight: f32) -> Vec<QueryFont> { let mut out = vec![]; let mut q = self.all.query(&mut self.files); q.set_families([QueryFamily::Id(id)]); q.set_attributes(Attributes { weight: FontWeight::new(weight), ..Default::default() }); q.matches_with(|f| { out.push(f.clone()); QueryStatus::Continue }); out }
    /// The first family that has every one of these letters, or else the one that has the most.
    fn pick(&mut self, need: Need, weight: f32, letters: &[char]) -> Option<FamilyId> {
        let mut best = (0, None); for id in self.families(need) { let f = self.fonts(id, weight); let n = letters.iter().filter(|c| f.iter().any(|f| draws(f, **c))).count(); if n > best.0 { best = (n, Some(id)) } if n == letters.len() { break } } best.1
    }
    fn insert(&mut self, f: QueryFont) -> FontInsert { let name = format!("system:{}:{}:{}", self.all.family_name(f.family.0).unwrap_or_default(), f.family.1, f.index); let (blob, _) = f.blob.into_raw_parts(); FontInsert { name, data: FontData::from_blob(blob, f.index), families: vec![] } }
}

// ---- choosing --------------------------------------------------------------------------------------
/// The font for a line of text in a given weight. It is made up of a sign for whether Rubik or the other font goes
/// first, the weight, and the name of the other font. `Fonts` reads it back.
pub fn face(s: &str, weight: f32) -> FontFamily {
    thread_local! { static SEEN: RefCell<(u32, HashMap<(u64, u16), FontFamily>)> = RefCell::default(); }
    if s.is_ascii() { return FontFamily::Proportional } let round = ROUND.load(Relaxed); let w = (weight / 100.0).round().clamp(1.0, 9.0) as u16 * 100; let k = (key(s), w);
    if let Some(f) = SEEN.with_borrow_mut(|c| { if c.0 != round || c.1.len() > 4000 { *c = (round, HashMap::new()) } c.1.get(&k).cloned() }) { return f }
    let need = need(s); let f = if need == Need::None { None } else {
        let first = matches!(need, Need::Of(_, true)); let mut all: Vec<char> = s.chars().filter(|c| lacks(*c) || first && c.is_alphabetic()).collect(); all.sort_unstable(); all.dedup();
        let mut sys = system(); sys.pick(need, w.into(), &all).and_then(|id| Some(format!("{}{w}/{}", if first { '+' } else { '=' }, sys.all.family_name(id)?)))
    }.map_or(FontFamily::Proportional, |n| FontFamily::Name(n.into()));
    SEEN.with_borrow_mut(|c| c.1.insert(k, f.clone())); f
}
/// Whether the other font goes first, the weight, and its name.
fn read(f: &FontFamily) -> Option<(bool, f32, &str)> { let FontFamily::Name(n) = f else { return None }; let first = match n.chars().next()? { '+' => true, '=' => false, _ => return None }; let (w, name) = n[1..].split_once('/')?; Some((first, w.parse().ok()?, name)) }

/// Hands the fonts chosen by `face` to the window library, and finds one for any letter that is still missing.
pub struct Fonts;
impl Fonts { pub fn new() -> Arc<Self> { start(); Arc::new(Self) } }
impl FontProvider for Fonts {
    fn fonts_for_family(&self, family: &FontFamily) -> Vec<FontInsert> {
        let Some((first, weight, name)) = read(family) else { return vec![] }; let ours = crate::widgets::fonts().fonts_for_family(&FontFamily::Proportional);
        let mut sys = system(); let theirs: Vec<QueryFont> = sys.all.family_id(name).map(|id| sys.fonts(id, weight)).unwrap_or_default(); let theirs: Vec<FontInsert> = theirs.into_iter().map(|f| sys.insert(f)).collect();
        if first { theirs.into_iter().chain(ours).collect() } else { ours.into_iter().chain(theirs).collect() }
    }
    fn font_for(&self, r: &FallbackRequest<'_>) -> Option<FontInsert> {
        let c = r.cluster.chars().next()?; let weight = read(r.family).map_or(400.0, |x| x.1); let need = if eastern(c) { Need::East(tongue(r.cluster)) } else { script(c).map_or(Need::None, |s| Need::Of(s, false)) };
        let mut sys = system(); let id = sys.pick(need, weight, &[c]).or_else(|| sys.pick(Need::None, weight, &[c]))?; let f = sys.fonts(id, weight).into_iter().find(|f| draws(f, c))?; Some(sys.insert(f))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn of(b: &[u8; 4], mixed: bool) -> Need { Need::Of(Script::from_bytes(*b), mixed) }

    #[test]
    fn rubik_is_enough_for_what_it_has() { for s in ["Slow Water", "Beyoncé – Déjà Vu…", "Утренний Поезд", "Zażółć gęślą jaźń", "רכבת הבוקר", "أضواء البحر", "İstanbul", "Love ♡ ♪", ""] { assert_eq!(need(s), Need::None, "{s}"); } }
    #[test]
    fn other_scripts_are_noticed() {
        for (s, n) in [("Πρωινό τρένο", of(b"Grek", false)), ("รถไฟเที่ยวแรก", of(b"Thai", false)), ("पहली ट्रेन", of(b"Deva", false)), ("ზღვის შუქი", of(b"Geor", false))] { assert_eq!(need(s), n, "{s}"); }
        // Rubik has most of these letters. Set in two fonts, words would fall apart.
        for (s, n) in [("Ánh đèn biển", of(b"Latn", true)), ("Bie\u{309}n", of(b"Latn", true)), ("صبح کی ٹرین", of(b"Arab", true)), ("Ṣọlá", of(b"Latn", true))] { assert_eq!(need(s), n, "{s}"); }
    }
    #[test]
    fn words_say_what_they_are_in() {
        for (s, t) in [("影の縁", Japanese), ("カーテンコール", Japanese), ("地図", Japanese), ("让我说完", Simplified), ("城南旧站", Simplified), ("讓我說完", Traditional), ("海邊的圖書館", Traditional), ("港灣唱片", Traditional), ("새벽 기차", Korean), ("风の诗", Simplified), ("ＦＬＯＷＥＲ", home().unwrap_or(Japanese))] { assert_eq!(need(s), Need::East(t), "{s}"); }
    }
    #[test]
    fn names_around_a_line_decide_the_rest() {
        together(&["直線距離", "月の庭", "夜行電車"]); together(&["石化", "令月", "夜行電車"]); together(&["直到天明", "云边的灯火", "小城"]); together(&["這一時刻", "雲邊的燈火", "大港"]); together(&["美人", "첫눈이 오면", "하늘"]);
        for (s, t) in [("直線距離", Japanese), ("夜行電車", Japanese), ("石化", Japanese), ("直到天明", Simplified), ("小城", Simplified), ("這一時刻", Traditional), ("美人", Korean), ("Go to 直到天明", Simplified), ("這一時刻 by 大港", Traditional)] { assert_eq!(tongue(s), t, "{s}"); }
        one_text(["海へ行く", "天地無用", "人生"].into_iter(), &["人生"]); assert_eq!(tongue("天地無用"), Japanese); one_text(["让我说", "天地人"].into_iter(), &[]); assert_eq!(tongue("天地人"), Simplified);
    }
    /// Whatever fonts there are: one font has the whole line, if any has, and it doesn't matter what was drawn before.
    #[test]
    fn a_line_is_set_in_one_font() {
        for s in ["影の縁", "云边的灯", "海邊的圖書館", "새벽 기차", "Πρωινό τρένο", "รถไฟเที่ยวแรก", "Ánh đèn biển", "صبح کی ٹرین"] { for w in [430.0, 640.0, 860.0] {
            let f = face(s, w); assert_eq!(f, face(s, w)); let Some((first, weight, name)) = read(&f) else { continue }; assert!((weight - w).abs() <= 50.0); assert_eq!(first, matches!(need(s), Need::Of(_, true)));
            let set = Fonts.fonts_for_family(&f); assert!(set.len() > 2 && set[if first { 0 } else { set.len() - 1 }].name.contains(name)); let mut sys = system(); let id = sys.all.family_id(name).unwrap(); let fonts = sys.fonts(id, weight);
            let has = |f: &[QueryFont]| s.chars().filter(|c| lacks(*c)).all(|c| f.iter().any(|f| draws(f, c))); if !has(&fonts) { for id in sys.families(need(s)) { let f = sys.fonts(id, weight); assert!(!has(&f), "{s}") } }
        } }
    }
}
