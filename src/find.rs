//! Search: what makes a good match, the window that answers while you type, and the page with everything that was found.
//! Looking only ever lists. A server that fetches music from elsewhere does so for a song that is played, never here.
use crate::{api::*, app::*, color::{alpha, lerp}, covers::Size, motion::*, overlay::Thing, widgets::*};
use egui::*;
use std::{cmp::Reverse, collections::HashSet, sync::{Arc, atomic::{AtomicU64, Ordering::Relaxed}}};

/// Results per request, while typing and on the page.
const FEW: usize = 24;
const MANY: usize = 100;
const OCTO: &str = "https://github.com/V1ck3s/octo-fiesta";

// ---- matching ------------------------------------------------------------------------------------

/// Lowercase, without accents and punctuation, so "beyonce" finds "Beyoncé" and "dont" finds "Don't".
pub fn fold(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => o.push('a'), 'æ' => o.push_str("ae"), 'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => o.push('c'), 'ď' | 'đ' | 'ð' => o.push('d'),
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => o.push('e'), 'ĝ' | 'ğ' | 'ġ' | 'ģ' => o.push('g'), 'ĥ' | 'ħ' => o.push('h'), 'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => o.push('i'),
            'ĵ' => o.push('j'), 'ķ' => o.push('k'), 'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => o.push('l'), 'ñ' | 'ń' | 'ņ' | 'ň' => o.push('n'), 'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => o.push('o'), 'œ' => o.push_str("oe"),
            'ŕ' | 'ŗ' | 'ř' => o.push('r'), 'ś' | 'ŝ' | 'ş' | 'š' | 'ș' | '$' => o.push('s'), 'ß' => o.push_str("ss"), 'ţ' | 'ť' | 'ŧ' | 'ț' => o.push('t'), 'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => o.push('u'),
            'ŵ' => o.push('w'), 'ý' | 'ÿ' | 'ŷ' => o.push('y'), 'ź' | 'ż' | 'ž' => o.push('z'), 'ё' => o.push('е'),
            '\u{300}'..='\u{36f}' | '\'' | '’' | '‘' | '`' | '´' | '.' => {}
            '&' | '+' => o.push_str(" and "),
            c if c.is_alphanumeric() => o.push(c),
            _ => o.push(' '),
        }
    }
    let mut out = String::with_capacity(o.len());
    for w in o.split_whitespace() { if !out.is_empty() { out.push(' ') } out.push_str(w) }
    out
}
/// A name without what is only said about it: "Song (feat. Somebody)" and "Song - 2011 Remaster" are "Song".
pub fn core(name: &str) -> &str {
    let low = name.to_ascii_lowercase();
    let cut = [" (", " [", " - ", " feat. ", " feat ", " ft. "].iter().filter_map(|m| low.find(m)).filter(|&i| i > 0).min();
    cut.map_or(name, |i| &name[..i])
}
fn bare(s: &str) -> &str { s.strip_prefix("the ").unwrap_or(s) }
/// Whether two words are one but for a slip of the finger: a letter wrong, missing, extra, or two swapped.
fn near(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let slips = match a.len() { 0..=3 => return a == b, 4..=7 => 1, _ => 2 };
    if a.len().abs_diff(b.len()) > slips { return false }
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, r) in d.iter_mut().enumerate() { r[0] = i }
    for (j, x) in d[0].iter_mut().enumerate() { *x = j }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let mut x = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + (a[i - 1] != b[j - 1]) as usize);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] { x = x.min(d[i - 2][j - 2] + 1) }
            d[i][j] = x;
        }
    }
    d[a.len()][b.len()] <= slips
}

/// What was typed, and the name of the artist it means, if it means one. Marks run from 0 to about 100.
struct Taste { whole: String, words: Vec<String>, star: String }
impl Taste {
    fn new(q: &str, f: &Found) -> Taste {
        let whole = fold(q); let mut t = Taste { words: whole.split(' ').filter(|w| !w.is_empty()).map(str::to_owned).collect(), whole, star: String::new() };
        // "Queen" means the band when what was found is mostly theirs. A song's title that is also some band's name doesn't.
        let star = f.artists.iter().filter(|a| t.fit(&a.name) >= 96).find(|a| {
            let n = fold(&a.name); let by = f.songs.iter().filter(|s| made_by(&s.artist, &n)).count(); let titled = f.songs.iter().filter(|s| t.fit(&s.title) >= 96 && !made_by(&s.artist, &n)).count();
            by >= 2 && by >= titled || titled == 0 && a.albums > 0
        }).map(|a| fold(&a.name));
        t.star = star.unwrap_or_default(); t
    }
    /// How well a name alone answers.
    fn fit(&self, name: &str) -> u32 {
        let f = fold(name); if f.is_empty() || self.whole.is_empty() { return 0 } let (f, w) = (bare(&f), bare(&self.whole));
        if f == w { return 100 } if bare(&fold(core(name))) == w || f.replace(' ', "") == w.replace(' ', "") { return 96 }
        if let Some(rest) = f.strip_prefix(w) { return if rest.starts_with(' ') { 84 } else { 80 } }
        // Some scripts put no spaces between words.
        if f.contains(&format!(" {w}")) || w.chars().any(|c| c as u32 >= 0x2e80) && f.contains(w) { return 72 }
        let names: Vec<&str> = f.split(' ').collect(); let all = |ok: &dyn Fn(&str, &str) -> bool| self.words.iter().all(|q| names.iter().any(|n| ok(q, n)));
        if all(&|q, n| n.starts_with(q)) { 64 } else if all(&|q, n| n.starts_with(q) || near(q, n)) { 56 } else if f.contains(w) { 44 } else { 0 }
    }
    /// How well a name and its artist answer together, as in "stranger than heaven ado".
    fn pair(&self, name: &str, artist: &str) -> u32 {
        let (n, a, c) = (fold(name), fold(artist), fold(core(name))); let has = |v: &str, q: &str| v.split(' ').any(|x| x.starts_with(q)); let close = |v: &str, q: &str| v.split(' ').any(|x| near(q, x));
        let named = self.words.iter().filter(|q| has(&n, q)).count(); if named == self.words.len() { return 0 }
        if named > 0 && self.words.iter().all(|q| has(&n, q) || has(&a, q)) { return if c.split(' ').all(|x| self.words.iter().any(|q| x == q)) { 94 } else { 78 } }
        if self.words.iter().any(|q| has(&n, q) || close(&n, q)) && self.words.iter().all(|q| has(&n, q) || has(&a, q) || close(&n, q) || close(&a, q)) { 52 } else { 0 }
    }
    fn by_star(&self, artist: &str) -> bool { !self.star.is_empty() && made_by(artist, &self.star) }
    fn song(&self, s: &Song) -> u32 {
        let t = self.fit(&s.title); if t >= 96 { return t } if self.by_star(&s.artist) { return 95 }
        t.max(self.pair(&s.title, &s.artist)).max(if self.fit(&s.artist) >= 80 { 58 } else { 0 }).max(if self.fit(&s.album) >= 80 { 50 } else { 0 })
    }
    fn album(&self, a: &Album) -> u32 {
        let t = self.fit(&a.name).max(self.pair(&a.name, &a.artist)).max(if self.by_star(&a.artist) { 95 } else if self.fit(&a.artist) >= 80 { 50 } else { 0 });
        t.saturating_sub(if playlist(a) { 17 } else { 5 })
    }
    /// Artists have only their name to go by, so one that doesn't answer is worth nothing.
    fn artist(&self, a: &Artist) -> u32 { let t = self.fit(&a.name); if t < 56 { 0 } else if t >= 96 && fold(&a.name) == self.star { 101 } else { t - if a.albums == 0 { 20 } else { 4 } } }
}
/// Whether an artist line names somebody, alone or among others.
pub fn made_by(line: &str, who: &str) -> bool { fold(line) == who || line.split([',', ';', '/', '&', '•']).flat_map(|p| p.split(" feat. ")).any(|p| fold(p) == who) }
/// Octo-Fiesta lists playlists among the albums.
fn playlist(a: &Album) -> bool { a.genres.len() == 1 && a.genres[0] == "Playlist" }

/// Leaves out what has no name and artists that have nothing to do with the question, and puts the best first.
/// What is equally good stays in the server's order, which has the library before anything from outside it.
fn sift(q: &str, f: &mut Found) {
    f.songs.retain(|s| !s.title.trim().is_empty()); f.albums.retain(|a| !a.name.trim().is_empty());
    let t = Taste::new(q, f); f.artists.retain(|a| t.artist(a) > 0);
    f.songs.sort_by_cached_key(|s| Reverse(t.song(s))); f.albums.sort_by_cached_key(|a| Reverse(t.album(a))); f.artists.sort_by_cached_key(|a| Reverse(t.artist(a)));
}
/// Asks the server, and once more with a single word if it finds nothing: most servers want every word exactly right.
/// Stops asking once nobody `wants` the answer any more.
fn look(a: &Api, q: &str, from: usize, k: usize, wants: impl Fn() -> bool) -> R<Found> {
    if !wants() { return Ok(Found::default()) }
    let mut f = a.search(q, from, k)?; let none = |f: &Found| f.songs.is_empty() && f.albums.is_empty() && f.artists.is_empty();
    if from == 0 && none(&f) && wants() {
        let mut words: Vec<&str> = q.split_whitespace().collect(); words.sort_by_key(|w| Reverse(w.chars().count()));
        if words.len() > 1 { for w in words.into_iter().take(2).filter(|w| w.chars().count() > 2) {
            if !wants() { break }
            let mut g = a.search(w, 0, MANY)?; g.more = [false; 3]; let t = Taste::new(q, &g); g.songs.retain(|s| t.song(s) >= 52); g.albums.retain(|a| t.album(a) >= 47); g.artists.retain(|a| t.artist(a) > 0);
            if !none(&g) { f = g; break }
        } }
    }
    sift(q, &mut f); Ok(f)
}

/// The dozen best of a list, of those worth at least `least`.
fn top<T>(all: &[T], mark: impl Fn(&T) -> u32, least: u32) -> impl Iterator<Item = &T> { let mut v: Vec<_> = all.iter().map(|x| (mark(x), x)).filter(|x| x.0 >= least).collect(); v.sort_by_key(|x| Reverse(x.0)); v.into_iter().take(12).map(|x| x.1) }
/// One line in the search window: a place among the songs, albums or artists found.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Row { Song(usize), Album(usize), Artist(usize) }
/// The best `n` of everything. Songs come first unless something else is clearly meant, and a few albums and an artist
/// always get a place if they answer at all.
fn best(q: &str, f: &Found, n: usize) -> Vec<Row> {
    let t = Taste::new(q, f); let mut seen = HashSet::new();
    let songs: Vec<_> = f.songs.iter().enumerate().filter(|(_, s)| seen.insert((fold(&s.title), fold(&s.artist)))).map(|(i, s)| (t.song(s), Row::Song(i))).collect();
    let albums: Vec<_> = f.albums.iter().enumerate().map(|(i, a)| (t.album(a), Row::Album(i))).filter(|x| x.0 >= 45).collect(); let artists: Vec<_> = f.artists.iter().enumerate().map(|(i, a)| (t.artist(a), Row::Artist(i))).collect();
    let (ka, kb) = (artists.len().min(1), albums.len().min(2)); let ks = songs.len().min(n.saturating_sub(ka + kb));
    let mut rows: Vec<_> = songs[..ks].iter().chain(&albums[..kb]).chain(&artists[..ka]).copied().collect();
    let mut rest: Vec<_> = songs[ks..].iter().chain(&albums[kb..]).chain(&artists[ka..]).copied().collect(); rest.sort_by_key(|x| Reverse(x.0));
    rows.extend(rest.into_iter().take(n.saturating_sub(rows.len()))); rows.sort_by_key(|x| Reverse(x.0)); rows.truncate(n); rows.into_iter().map(|x| x.1).collect()
}

// ---- state ---------------------------------------------------------------------------------------

struct Answer { q: String, found: Found, rows: Vec<Row> }
/// The search window. `sent` is the question the server has, `sel` the line that is lit, and `aimed` whether the keyboard
/// chose it: only then does Enter take it, so resting the pointer somewhere never starts a song.
#[derive(Default)]
pub struct Search { pub open: bool, fresh: bool, q: String, sent: String, typed: f64, serial: u64, latest: Arc<AtomicU64>, result: Option<Result<Answer, String>>, sel: Option<usize>, aimed: bool }
/// A search with a page of its own. `next` is where the next request starts, and `tab` which kind is shown.
#[derive(Default)]
pub struct Hunt { songs: Arc<Vec<Arc<Song>>>, albums: Arc<Vec<Arc<Album>>>, artists: Arc<Vec<Artist>>, next: usize, more: [bool; 3], busy: bool, error: Option<String>, tab: usize }

impl Search {
    /// How long typing has to rest before the server is asked. Every question it still has makes that longer, so a slow
    /// server isn't sent each half-typed word.
    fn rest(&self) -> f64 { 0.12 + 0.25 * (Arc::strong_count(&self.latest) - 1).min(3) as f64 }
    /// Sends a question, on a thread of its own: older ones that a slow server still works on must not hold it up.
    /// They keep hold of `latest` until they are through, which is how `rest` knows about them.
    fn send(&mut self, net: &mut Net, q: String) {
        self.sent = q.clone(); self.serial += 1; let (serial, latest) = (self.serial, self.latest.clone()); latest.store(serial, Relaxed);
        net.aside(move |a| Msg::Found(serial, look(a, &q, 0, FEW, || latest.load(Relaxed) == serial)))
    }
}
impl App {
    pub fn open_search(&mut self) {
        let q = if let Page::Found(q) = self.page() { q } else { String::new() };
        self.search = Search { open: true, fresh: !q.is_empty(), q, serial: self.search.serial + 1, latest: self.search.latest.clone(), ..Default::default() }
    }
    /// How many lines the search window has room for.
    fn lines(&self) -> usize { ((self.win.height() * 0.70 - 62.0) / 58.0).clamp(3.0, 8.0) as usize }
    /// Remembers albums from outside the library, so their pages have a name, and that there is such music at all.
    fn meet(&mut self, f: &Found) {
        for a in &f.albums { if !self.lib.by_id.contains_key(&a.id) { self.lib.guests.insert(a.id.clone(), a.clone()); } }
        if !self.cfg.octo && !self.jellyfin() && (f.songs.iter().any(|s| outside(&s.id)) || f.albums.iter().any(|a| outside(&a.id)) || f.artists.iter().any(|a| outside(&a.id))) { self.cfg.octo = true; self.cfg.save() }
    }
    /// Adds artists and albums that servers miss: names spelled a little differently, and very short ones such as "U2".
    fn recall(&self, q: &str, f: &mut Found) {
        let t = Taste::new(q, f); let was = (f.artists.len(), f.albums.len());
        if !f.artists.iter().any(|a| t.fit(&a.name) >= 64) { f.artists.extend(top(&self.lib.artists, |a| t.artist(a), 1).filter(|a| !f.artists.iter().any(|b| b.id == a.id)).cloned().collect::<Vec<_>>()) }
        if !f.albums.iter().any(|a| t.album(a) >= 59) { f.albums.extend(top(&self.lib.albums, |a| t.album(a), 51).filter(|a| !f.albums.iter().any(|b| b.id == a.id)).cloned().collect::<Vec<_>>()) }
        if was != (f.artists.len(), f.albums.len()) { sift(q, f) }
    }
    pub fn answered(&mut self, serial: u64, r: R<Found>) {
        if !self.search.open || serial != self.search.serial { return }
        let q = self.search.sent.clone(); let r = r.map(|mut found| { self.meet(&found); self.recall(&q, &mut found); let rows = best(&q, &found, self.lines()); Answer { q, found, rows } });
        let s = &mut self.search; s.result = Some(r); s.sel = None; s.aimed = false;
    }
    /// Opens the page with everything there is for what was typed.
    fn search_all(&mut self) {
        let q = self.search.q.trim().to_owned(); if q.is_empty() { return } self.search.open = false;
        let open: Vec<Page> = self.stack.iter().cloned().chain(self.prev.iter().map(|p| p.0.clone())).collect(); self.lib.hunts.retain(|k, _| open.contains(&Page::Found(k.clone())));
        let mut h = Hunt::default(); if let Some(Ok(a)) = self.search.result.take() && a.q == q { let f = a.found; (h.songs, h.albums, h.artists) = (Arc::new(f.songs), Arc::new(f.albums), Arc::new(f.artists)) }
        self.lib.hunts.insert(q.clone(), h); self.hunt(&q); self.go(Page::Found(q), None)
    }
    fn hunt(&mut self, q: &str) {
        let h = self.lib.hunts.entry(q.to_owned()).or_default(); if h.busy { return } h.busy = true; h.error = None;
        let (q, from) = (q.to_owned(), h.next); self.net.aside(move |a| { let r = look(a, &q, from, MANY, || true); Msg::Hits(q, from, r) })
    }
    pub fn hunted(&mut self, q: String, from: usize, r: R<Found>) {
        let r = r.map(|mut f| { self.meet(&f); if from == 0 { self.recall(&q, &mut f) } f }); let mut sad = None;
        let Some(h) = self.lib.hunts.get_mut(&q) else { return }; h.busy = false;
        match r {
            Ok(f) if from == 0 => { let first = h.next == 0; *h = Hunt { songs: Arc::new(f.songs), albums: Arc::new(f.albums), artists: Arc::new(f.artists), next: MANY, more: f.more, tab: h.tab, ..Default::default() }; if first && h.songs.is_empty() { h.tab = if !h.albums.is_empty() { 1 } else if !h.artists.is_empty() { 2 } else { h.tab } } }
            Ok(f) => {
                let was = [h.songs.len(), h.albums.len(), h.artists.len()]; h.next = from + MANY;
                let have: HashSet<String> = h.songs.iter().map(|s| s.id.clone()).collect(); Arc::make_mut(&mut h.songs).extend(f.songs.into_iter().filter(|s| !have.contains(&s.id)));
                let have: HashSet<String> = h.albums.iter().map(|a| a.id.clone()).collect(); Arc::make_mut(&mut h.albums).extend(f.albums.into_iter().filter(|a| !have.contains(&a.id)));
                let have: HashSet<String> = h.artists.iter().map(|a| a.id.clone()).collect(); Arc::make_mut(&mut h.artists).extend(f.artists.into_iter().filter(|a| !have.contains(&a.id)));
                // A server that can't page answers the same again, and that is the end of it.
                let now = [h.songs.len(), h.albums.len(), h.artists.len()]; h.more = std::array::from_fn(|i| f.more[i] && now[i] > was[i])
            }
            Err(e) => { h.more = [false; 3]; if from == 0 { h.error = Some(e) } else { sad = Some(e) } }
        }
        if let Some(e) = sad { self.note(e) }
    }
    /// An artist the library has no albums by has arrived.
    pub fn visited(&mut self, id: String, r: R<Visitor>) {
        let page = Page::Artist(id.clone());
        match r {
            Ok((name, albums, songs)) => {
                for a in &albums { if !self.lib.by_id.contains_key(&a.id) { self.lib.guests.insert(a.id.clone(), a.clone()); } }
                self.lib.visitors.insert(id, (name, albums)); self.lib.sets.remove(&page); self.freshen(&songs, false); self.arrived(page, Arc::new(songs))
            }
            Err(e) => { self.lib.asked.remove(&page); self.lib.tracks.insert(page, Arc::default()); self.note(e) }
        }
    }
    fn open_artist(&mut self, a: &Artist) {
        if self.albums_by(&a.id).next().is_none() && !self.lib.visitors.contains_key(&a.id) { self.lib.visitors.insert(a.id.clone(), (a.name.clone(), vec![])); }
        self.go(Page::Artist(a.id.clone()), None)
    }
    /// An artist's picture, and what to say below the name. Counts the server doesn't know are left out.
    fn about(&self, a: &Artist) -> (String, String) {
        let art = self.albums_by(&a.id).next().map(|x| x.cover.clone()).unwrap_or_else(|| a.cover.clone());
        (art, if outside(&a.id) { "Not in your library".into() } else if a.albums > 0 { count(a.albums as usize, "album") } else { match self.albums_by(&a.id).count() { 0 => "On songs in your library".into(), n => count(n, "album") } })
    }
    /// Marks a song the server would first have to download.
    pub fn cloud(&mut self, ui: &Ui, p: &Painter, id: Id, s: &Arc<Song>, c: Pos2, size: f32, live: bool) {
        let id = id.with("cloud"); let r = Rect::from_center_size(c, Vec2::splat(30.0)); let on = self.coming.contains(&s.id); let name = if on { "Downloading" } else { "Download to Library" }; let h = hit(ui, id, r, live); tag(ui, id, Role::Button, name); let o = self.m.flag(id, h.over || h.focus, SNAP);
        let a = if !on { 1.0 } else if self.m.reduce { 0.7 } else { self.m.moving = true; 0.6 + 0.4 * (self.now as f32 * 4.0).sin() }; icon(p, c, ic::CLOUD_ARROW_DOWN, size * (1.0 + 0.12 * o), if on { alpha(self.th.mark, a) } else { lerp(self.th.text2, self.th.text, o) });
        if h.over { tip(ui, r, name) } if h.focus { ring(p, &self.th, r.shrink(2.0), 13.0) } if h.click && !on { self.keep(std::slice::from_ref(s), &s.title) }
    }

    // ---- the window ------------------------------------------------------------------------------
    pub fn search_ui(&mut self, ui: &mut Ui) {
        let t = self.m.flag(Id::unique("search"), self.search.open, Spec { k: 320.0, c: 30.0 });
        if t < 0.01 { return }
        let (th, w, a) = (self.th, self.win, t.clamp(0.0, 1.0));
        let p = self.layer(ui, a);
        let live = self.menu.is_none() && self.sheet.is_none();
        self.shade(ui, a);
        if self.search.open && block(ui, "search-bg", w) && live { self.search.open = false }

        const ROW: f32 = 58.0;
        let n = match &self.search.result { Some(Ok(a)) => a.rows.len(), _ => 0 };
        let typed = !self.search.q.trim().is_empty();
        let body = if n > 0 { n as f32 * ROW + 66.0 } else if typed { 68.0 } else { 0.0 };
        let hh = self.m.to(Id::unique("search-h"), 84.0 + body, FLOW);
        let r = Rect::from_min_size(pos2(w.center().x - 330.0, w.height() * 0.12 - 18.0 * (1.0 - t)), vec2(660.0, hh));
        sheet(&p, &th, r, 34.0, 26.0);
        if self.search.open { block(ui, "search", r); }
        mould(&p, &th, Rect::from_min_size(r.min + vec2(12.0, 12.0), vec2(r.width() - 24.0, 60.0)), 24.0, -1.0, 5.0);
        icon(&p, pos2(r.left() + 42.0, r.top() + 42.0), ic::MAGNIFYING_GLASS, 22.0, th.text2);
        let id = Id::unique("search-in");
        let ir = Rect::from_min_size(pos2(r.left() + 70.0, r.top() + 22.0), vec2(r.width() - 196.0, 40.0));
        if !self.search.open { text(&p, ir.left_center(), Align2::LEFT_CENTER, &self.search.q, 21.0, 560.0, th.text); return }
        if self.search.q.is_empty() { text(&p, ir.left_center(), Align2::LEFT_CENTER, "Songs, albums, artists", 21.0, 430.0, th.text3); }
        let key = |k| live && ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let (up, down, enter) = (key(Key::ArrowUp), key(Key::ArrowDown), key(Key::Enter));
        if live {
            let e = input(ui, id, "Search your library", ir, &mut self.search.q, 21.0, 560.0, &th, false);
            if !e.has_focus() { e.request_focus() }
            if e.changed() { self.search.typed = self.now; self.ctx.request_repaint() }
            // Coming from a page of results, typing replaces the old question.
            if std::mem::take(&mut self.search.fresh) {
                let mut s = TextEdit::load_state(ui, id).unwrap_or_default();
                s.cursor.set_char_range(Some(text::CCursorRange::select_all_str(&self.search.q)));
                TextEdit::store_state(ui, id, s);
            }
        } else {
            text(&p, ir.left_center(), Align2::LEFT_CENTER, &self.search.q, 21.0, 560.0, th.text);
        }

        let s = &mut self.search;
        let q = s.q.trim().to_owned();
        if q != s.sent {
            // The last answer stays until there is a new one, so the list doesn't blink with every letter.
            s.sent.clear(); s.sel = None; s.aimed = false;
            if q.is_empty() || matches!(s.result, Some(Err(_))) { s.result = None }
            if q.is_empty() {
            } else if self.now - s.typed >= s.rest() {
                s.send(&mut self.net, q.clone())
            } else {
                self.ctx.request_repaint_after_secs(0.05)
            }
        }
        let current = matches!(&self.search.result, Some(Ok(a)) if a.q == q);
        if n > 0 && !current && self.now - self.search.typed > 0.4 { text(&p, pos2(r.right() - 34.0, r.top() + 42.0), Align2::RIGHT_CENTER, "Searching…", 13.5, 430.0, th.text3); }

        let list = Rect::from_min_max(pos2(r.left(), r.top() + 76.0), r.max - vec2(0.0, 8.0));
        let cp = p.with_clip_rect(list);
        if n == 0 {
            if enter { self.search_all() } else if typed {
                let status = match &self.search.result {
                    Some(Ok(_)) if current => "Hmm, I couldn't find that. Maybe a typo? Fewer words can help too.",
                    Some(Err(e)) => e,
                    _ => "Searching…",
                };
                let label = text_in(&cp, pos2(r.left() + 36.0, r.top() + 110.0), Align2::LEFT_CENTER, status, 16.0, 430.0, th.text2, r.width() - 72.0);
                announce(ui, Id::unique("search-status"), label, status, false);
            }
            return;
        }

        // The last line leads to everything, and is where Enter goes unless the arrows chose another.
        let all = n;
        if down || up {
            let s = &mut self.search; s.aimed = true;
            s.sel = Some(match s.sel { None if down => 0, None => all, Some(i) if down => (i + 1) % (all + 1), Some(i) => (i + all) % (all + 1) })
        }
        let sel = self.search.sel;
        let mut activate = if enter { Some(sel.filter(|_| self.search.aimed).unwrap_or(all)) } else { None };
        let y0 = r.top() + 84.0;
        let gy = self.m.to(Id::unique("search-sel"), sel.unwrap_or(0) as f32 * ROW, Spec { k: 620.0, c: 44.0 });
        if sel.is_some() { mould(&cp, &th, Rect::from_min_size(pos2(r.left() + 14.0, y0 + gy), vec2(r.width() - 28.0, 56.0)), 20.0, 1.0, 4.5) }
        let moved = ui.input(|i| i.pointer.is_moving());
        let place = |i: usize| Rect::from_min_size(pos2(r.left() + 12.0, y0 + i as f32 * ROW), vec2(r.width() - 24.0, 56.0));
        for i in 0..n {
            let Some(Ok(answer)) = &self.search.result else { return };
            let (row, f) = (place(i), &answer.found);
            if !row.intersects(list) { continue }
            let (kind, title, sub, more, art, far, thing) = match answer.rows[i] {
                Row::Artist(k) => { let x = &f.artists[k]; let (art, sub) = self.about(x); ("Artist", x.name.clone(), sub, String::new(), art, false, None) }
                Row::Album(k) => { let x = &f.albums[k]; (if playlist(x) { "Playlist" } else { "Album" }, x.name.clone(), x.artist.clone(), if x.year > 0 { x.year.to_string() } else { String::new() }, x.cover.clone(), false, Some(Thing::Album(x.clone()))) }
                Row::Song(k) => { let x = &f.songs[k]; ("Song", x.title.clone(), x.artist.clone(), if fold(&x.album) == fold(&x.title) { String::new() } else { x.album.clone() }, self.art(x), self.outside(x), Some(Thing::Song { song: x.clone(), list: None, queue: None })) }
            };
            let away = if let Row::Song(k) = answer.rows[i] { far.then(|| f.songs[k].clone()) } else { None };
            let id = Id::unique(("found", i));
            let h = hit(ui, id, row.intersect(list), live);
            if h.over && moved && self.search.sel != Some(i) { self.search.sel = Some(i); self.search.aimed = false }
            if h.click { activate = Some(i) }
            let label = format!("{kind}, {title}, {sub}{}", if far { ", not in your library yet" } else { "" });
            tag(ui, id, Role::Button, &label);
            if sel == Some(i) { announce(ui, Id::unique("search-now"), Rect::from_min_size(row.min, Vec2::splat(1.0)), &format!("{label}, {} of {n}", i + 1), false) }
            let cover = Rect::from_center_size(row.left_center() + vec2(34.0, 0.0), Vec2::splat(42.0));
            self.cover(&cp, &art, Slab::new(cover, if kind == "Artist" { 21.0 } else { 9.0 }), Size::S, a);
            let x = cover.right() + 16.0;
            text_in(&cp, pos2(x, row.center().y - 9.0), Align2::LEFT_CENTER, &title, 15.5, 540.0, th.text, 440.0);
            let s = text_in(&cp, pos2(x, row.center().y + 11.0), Align2::LEFT_CENTER, &sub, 13.5, 430.0, th.text2, if more.is_empty() { 440.0 } else { 270.0 });
            if !more.is_empty() { text_in(&cp, pos2(s.right() + 12.0, row.center().y + 11.0), Align2::LEFT_CENTER, &more, 13.5, 430.0, th.text3, x + 440.0 - s.right() - 12.0); }
            let k = text(&cp, row.right_center() - vec2(18.0, 0.0), Align2::RIGHT_CENTER, kind, 13.0, 430.0, th.text2);
            if let Some(s) = away { self.cloud(ui, &cp, id, &s, pos2(k.left() - 18.0, row.center().y), 16.0, live) }
            if h.alt && let Some(what) = thing { self.open_menu(h.at.unwrap_or(row.center()), what) }
        }
        let row = place(all);
        let id = Id::unique("found-all");
        let h = hit(ui, id, row.intersect(list), live);
        if h.over && moved { self.search.sel = Some(all); self.search.aimed = false }
        if h.click { activate = Some(all) }
        let label = format!("See everything for “{}”", self.search.q.trim());
        tag(ui, id, Role::Button, &label);
        if sel == Some(all) { announce(ui, Id::unique("search-now"), Rect::from_min_size(row.min, Vec2::splat(1.0)), &label, false) }
        icon(&cp, row.left_center() + vec2(34.0, 0.0), ic::LIST_MAGNIFYING_GLASS, 20.0, th.text2);
        text_in(&cp, row.left_center() + vec2(71.0, 0.0), Align2::LEFT_CENTER, &label, 15.0, 540.0, th.text, 440.0);
        if !self.search.aimed || sel == Some(all) {
            let cap = Rect::from_center_size(row.right_center() - vec2(44.0, 0.0), vec2(56.0, 28.0));
            mould(&cp, &th, cap, 9.0, 0.9, 3.0); text(&cp, cap.center(), Align2::CENTER_CENTER, "Enter", 12.5, 560.0, th.text2);
        }

        let Some(i) = activate else { return };
        if i == all { return self.search_all() }
        let Some(Ok(answer)) = &self.search.result else { return };
        self.search.open = false;
        match answer.rows[i] {
            Row::Artist(k) => { let x = answer.found.artists[k].clone(); self.open_artist(&x) }
            Row::Album(k) => { let id = answer.found.albums[k].id.clone(); self.go(Page::Album(id.clone()), Some((id, Rect::from_center_size(place(i).left_center() + vec2(34.0, 0.0), Vec2::splat(42.0))))) }
            Row::Song(k) => { let songs = answer.found.songs.clone(); self.play_found(&songs, k) }
        }
    }

    // ---- the page --------------------------------------------------------------------------------
    pub fn found(&mut self, ui: &mut Ui, v: &View, q: &str) {
        let page = Page::Found(q.to_owned());
        if !self.lib.hunts.contains_key(q) { if v.old { return } self.hunt(q) }
        let h = &self.lib.hunts[q];
        let (songs, albums, artists, tab, busy, more, error) = (h.songs.clone(), h.albums.clone(), h.artists.clone(), h.tab, h.busy, h.more, h.error.clone());
        let th = self.th;
        let e = self.m.enter(v.since, 0);
        let ns = [songs.len(), albums.len(), artists.len()];
        let n = ns[tab];
        const TOP: f32 = 212.0;
        let (rh, rows) = if tab == 1 { let (cols, _, tall) = crate::pages::grid_layout(v.r.width(), self.cfg.zoom); (tall, n.div_ceil(cols)) } else { (64.0, n) };
        let end = TOP + if n > 0 { rows as f32 * rh } else { 120.0 };
        let tell = !busy && !more[tab] && error.is_none() && !self.cfg.octo && !self.jellyfin();
        let sy = self.scroll(ui, &page, v.r, end + if tell { 160.0 } else { 0.0 } + 130.0, v.live);

        // The question, large, with the three kinds beside it.
        let names: Vec<String> = ["Songs", "Albums", "Artists"].iter().zip(ns).zip(more).map(|((s, n), more)| if n == 0 { (*s).into() } else { format!("{s} {}{}", figure(n), if more { "+" } else { "" }) }).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let (pick, tabs) = segmented(ui, &v.p, &mut self.m, &th, Id::unique("found-tab"), pos2(v.r.right(), 96.0 - sy), &names, tab, v.live);
        let c = pos2(tabs.left() - 36.0, 118.0 - sy);
        if round_btn(ui, &v.p, &mut self.m, &th, Id::unique("found-again"), "Change the search", c, 44.0, ic::MAGNIFYING_GLASS, 19.0, th.text2, 0.86, None, v.live).click { self.open_search() }
        let (name, room) = (format!("“{q}”"), c.x - 44.0 - v.r.left());
        let wide = layout(&v.p, &name, 54.0, 880.0, th.text, f32::INFINITY, 1).size().x;
        let title = layout(&v.p, &name, (54.0 * room / wide).clamp(28.0, 54.0).floor(), 880.0, alpha(th.text, e), room, 1);
        let tr = Rect::from_min_size(pos2(v.r.left() - 2.0, 118.0 - title.size().y * 0.5 - sy), title.size());
        v.p.galley(tr.min, title, th.text);
        let line = pos2(v.r.left(), 170.0 - sy);
        let far = tab == 0 && songs.iter().any(|s| self.outside(s));
        let status = if busy && ns == [0; 3] { "Searching…".to_owned() } else if far { "marks songs that aren't in your library yet. Playing one downloads that song only, and so does a click on its cloud.".into() } else { String::new() };
        if far { icon(&v.p, line + vec2(9.0, 0.0), ic::CLOUD_ARROW_DOWN, 17.0, alpha(th.text2, e)); }
        text(&v.p, line + vec2(if far { 26.0 } else { 0.0 }, 0.0), Align2::LEFT_CENTER, &status, 14.5, 430.0, alpha(th.text2, e));
        if !v.old { say(ui, Id::unique("page-title"), tr, Role::Heading, &format!("Results for {q}, {}, {}, {}", count(ns[0], "song"), count(ns[1], "album"), count(ns[2], "artist"))) }
        if let Some(i) = pick {
            if let Some(h) = self.lib.hunts.get_mut(q) { h.tab = i }
            if let Some(s) = self.scrolls.get_mut(&page) { s.to = 0.0; s.y = Spring::at(0.0) }
            return self.ctx.request_repaint();
        }

        if n == 0 {
            let at = pos2(v.r.left(), TOP + 6.0 - sy);
            if let Some(why) = &error {
                text(&v.p, at, Align2::LEFT_TOP, "That search didn't work", 34.0, 820.0, th.text);
                text(&v.p, at + vec2(0.0, 48.0), Align2::LEFT_TOP, why, 16.0, 430.0, th.text2);
                announce(ui, Id::unique("found-trouble"), Rect::from_min_size(at, vec2(600.0, 70.0)), why, true);
                if pill_btn(ui, &v.p, &mut self.m, &th, Id::unique("found-retry"), at + vec2(0.0, 90.0), "", "Try again", true, v.live).0.click { self.hunt(q) }
            } else if busy {
                for i in 0..6 { let c = pos2(v.r.left(), TOP + (i as f32 + 0.5) * 64.0 - sy); mould(&v.p, &th, Rect::from_center_size(c + vec2(22.0, 0.0), Vec2::splat(44.0)), 9.0, -0.6, 3.0); mould(&v.p, &th, Rect::from_min_size(c + vec2(62.0, -7.0), vec2(170.0 + (i * 53 % 160) as f32, 14.0)), 7.0, -0.6, 2.5) }
            } else {
                let what = if ns == [0; 3] { "Hmm, nothing here" } else { ["No songs found", "No albums found", "No artists found"][tab] };
                text(&v.p, at, Align2::LEFT_TOP, what, 34.0, 820.0, th.text);
                text(&v.p, at + vec2(0.0, 48.0), Align2::LEFT_TOP, "Maybe a typo? Fewer words can help too.", 16.0, 430.0, th.text2);
                if !v.old { announce(ui, Id::unique("found-none"), Rect::from_min_size(at, vec2(400.0, 70.0)), what, false) }
            }
        }
        let first = (((sy - TOP) / rh).floor().max(0.0) as usize).saturating_sub(1);
        let last = (((sy + self.win.height() - TOP) / rh).ceil().max(0.0) as usize + 1).min(rows);
        let row = |i: usize| Rect::from_min_size(pos2(v.r.left() - 12.0, TOP + i as f32 * rh - sy), vec2(v.r.width() + 24.0, rh));
        if tab != 1 && n > 0 {
            self.step(ui, v, first..last, n, sy, TOP, rh, |i| if tab == 0 { Id::unique(("row", &page, i, &songs[i].id)) } else { Id::unique(("found-artist", &artists[i].id)) });
            self.glide(ui, v, Id::unique(("found-glide", tab)), Rect::from_min_max(row(0).min, row(n - 1).max), rh, sy);
        }
        match tab {
            0 => for i in first..last.max(first) { if self.wide_row(ui, v, &page, i, i - first, n, &songs[i], row(i), false).click { self.play_found(&songs, i) } }
            1 => self.grid(ui, v, &page, "found", &albums, TOP, sy, self.cfg.zoom),
            _ => for i in first..last.max(first) { self.artist_row(ui, v, &page, &artists[i], row(i), i - first) }
        }
        if n > 0 && busy { text(&v.p, pos2(v.r.left(), end + 26.0 - sy), Align2::LEFT_CENTER, if more[tab] { "Loading more…" } else { "" }, 15.0, 430.0, th.text2); }
        if v.live && more[tab] && !busy && sy + self.win.height() > end - 1400.0 { self.hunt(q) }
        if tell { self.suggest(ui, v, pos2(v.r.left() - 6.0, end + 28.0 - sy)) }
    }
    fn artist_row(&mut self, ui: &Ui, v: &View, page: &Page, a: &Artist, r: Rect, k: usize) {
        let th = self.th; let id = Id::unique(("found-artist", &a.id)); let h = hit(ui, id, r, v.live); let (art, sub) = self.about(a); tag(ui, id, Role::Button, &format!("{}, {sub}", a.name)); self.reveal(page, &h, r);
        let e = self.m.enter(v.since, k + 2); let mut p = v.p.clone(); p.multiply_opacity(e); let c = Rect::from_center_size(pos2(r.left() + 34.0 + (1.0 - e) * 26.0, r.center().y), Vec2::splat(46.0));
        self.cover(&p, &art, Slab::new(c, 23.0), Size::S, e * v.a); text_in(&p, pos2(c.right() + 17.0, c.center().y - 9.0), Align2::LEFT_CENTER, &a.name, 16.0, 540.0, th.text, r.width() - 140.0); text_in(&p, pos2(c.right() + 17.0, c.center().y + 11.0), Align2::LEFT_CENTER, &sub, 13.5, 430.0, th.text2, r.width() - 140.0);
        if h.focus { ring(&p, &th, r.shrink(4.0), 12.0) } if h.click { self.open_artist(a) }
    }
    /// Up and Down walk through a list: from the line that has the keyboard, or from the first one in view.
    #[allow(clippy::too_many_arguments)]
    fn step(&mut self, ui: &Ui, v: &View, seen: std::ops::Range<usize>, n: usize, sy: f32, top: f32, rh: f32, id: impl Fn(usize) -> Id) {
        if !v.live { return } let by = ui.input(|i| { let hit = |k| (i.key_pressed(k) && !i.modifiers.any()) as i32; hit(Key::ArrowDown) - hit(Key::ArrowUp) }); if by == 0 { return }
        let held = ui.memory(|m| m.focused()); let at = seen.clone().find(|&i| held == Some(id(i))); if held.is_some() && at.is_none() { return }
        let to = match at { Some(i) => (i as i32 + by).clamp(0, n as i32 - 1) as usize, None => (((sy + 60.0 - top) / rh).ceil().max(0.0) as usize).min(n - 1) };
        ui.memory_mut(|m| { m.request_focus(id(to)); m.move_focus(FocusDirection::None) })
    }
    /// Says once, to people who only search their own library, that there is a way to search beyond it.
    fn suggest(&mut self, ui: &Ui, v: &View, at: Pos2) {
        let e = self.m.enter(v.since, 6); let th = self.th; let mut p = v.p.clone(); p.multiply_opacity(e); let r = Rect::from_min_size(at + vec2(0.0, (1.0 - e) * 26.0), vec2(v.r.width() + 12.0, 104.0)); mould(&p, &th, r, 34.0, 0.9, 9.0);
        let x = r.left() + 32.0; let c = pos2(r.right() - 40.0, r.center().y); let w = pill_w(&p, "", "About Octo-Fiesta", 48.0); let room = c.x - 60.0 - w - x; let why = "Octo-Fiesta brings a whole streaming catalogue to this search.";
        let head = text_in(&p, pos2(x, r.center().y - 13.0), Align2::LEFT_CENTER, "Is there a song you're missing?", 21.0, 760.0, th.text, room); text_in(&p, pos2(x, r.center().y + 15.0), Align2::LEFT_CENTER, why, 15.0, 440.0, th.text2, room);
        if !v.old { say(ui, Id::unique("octo"), head, Role::Heading, &format!("Is there a song you're missing? {why}")) }
        if pill_btn(ui, &p, &mut self.m, &th, Id::unique("octo-go"), pos2(c.x - 30.0 - w, c.y - 24.0), "", "About Octo-Fiesta", true, v.live).0.click { crate::update::browse(OCTO) }
        if round_btn(ui, &p, &mut self.m, &th, Id::unique("octo-x"), "Don't show this again", c, 36.0, ic::X, 15.0, th.text2, 0.0, None, v.live).click { self.cfg.octo = true; self.cfg.save() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn song(id: &str, title: &str, artist: &str, album: &str) -> Arc<Song> { Arc::new(Song { id: id.into(), title: title.into(), artist: artist.into(), album: album.into(), ..Default::default() }) }
    fn album(id: &str, name: &str, artist: &str) -> Arc<Album> { Arc::new(Album { id: id.into(), name: name.into(), artist: artist.into(), ..Default::default() }) }
    fn artist(id: &str, name: &str, albums: u32) -> Artist { Artist { id: id.into(), name: name.into(), albums, ..Default::default() } }
    /// The lines of the search window, as "Song 0".
    fn lines(q: &str, mut f: Found, n: usize) -> Vec<String> {
        sift(q, &mut f); best(q, &f, n).into_iter().map(|r| match r { Row::Song(i) => format!("song {}", f.songs[i].id), Row::Album(i) => format!("album {}", f.albums[i].id), Row::Artist(i) => format!("artist {}", f.artists[i].id) }).collect()
    }
    fn fit(q: &str, name: &str) -> u32 { Taste::new(q, &Found::default()).fit(name) }

    /// A server that needs four seconds for every word but "ready", and what it was asked.
    fn slow() -> (Net, Arc<std::sync::Mutex<Vec<String>>>) {
        use std::{io::{BufRead, BufReader, Write}, net::TcpListener, sync::Mutex, thread, time::Duration};
        let l = TcpListener::bind("127.0.0.1:0").unwrap(); let base = format!("http://{}", l.local_addr().unwrap()); let log = Arc::new(Mutex::new(vec![])); let seen = log.clone();
        thread::spawn(move || for s in l.incoming() { let (mut s, seen) = (s.unwrap(), seen.clone()); thread::spawn(move || {
            let mut r = BufReader::new(s.try_clone().unwrap()); let mut first = String::new(); r.read_line(&mut first).unwrap(); loop { let mut h = String::new(); r.read_line(&mut h).unwrap(); if h.trim().is_empty() { break } }
            let q = first.split("&query=").nth(1).unwrap().split('&').next().unwrap().to_owned(); seen.lock().unwrap().push(q.clone()); if q != "ready" { thread::sleep(Duration::from_secs(4)) }
            let body = if q == "ready" { r#"{"subsonic-response":{"status":"ok","searchResult3":{"song":[{"id":"1","title":"Ready","artist":"Somebody"}]}}}"# } else { r#"{"subsonic-response":{"status":"ok","searchResult3":{}}}"# };
            let _ = write!(s, "HTTP/1.1 200 X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }); });
        (Net::new(Api::new(crate::store::Server { base, user: "u".into(), ..Default::default() }, String::new(), Default::default()), Context::default()), log)
    }

    /// Words that were typed over still keep a slow server busy, but not the search someone is waiting for.
    #[test]
    fn an_old_search_never_holds_up_a_new_one() {
        use std::time::{Duration, Instant};
        let (mut net, log) = slow(); let mut s = Search::default(); assert_eq!(s.rest(), 0.12); let start = Instant::now();
        for q in ["one word", "two words", "three words", "four words", "ready"] { s.send(&mut net, q.into()); std::thread::sleep(Duration::from_millis(60)) }
        assert!(s.rest() > 0.8, "four are still out, so typing has to rest longer");
        let Msg::Found(serial, Ok(f)) = net.rx.recv_timeout(Duration::from_secs(3)).expect("an answer before the old ones") else { panic!("not an answer") };
        assert_eq!((serial, f.songs.len()), (s.serial, 1)); assert!(start.elapsed() < Duration::from_secs(3));
        // The old ones found nothing, and don't try again with a single word.
        for _ in 0..4 { let Msg::Found(n, Ok(f)) = net.rx.recv_timeout(Duration::from_secs(8)).unwrap() else { panic!("not an answer") }; assert!(n < serial && f.songs.is_empty()) }
        assert_eq!(log.lock().unwrap().len(), 5); assert_eq!(s.rest(), 0.12)
    }
    #[test]
    fn the_song_that_was_asked_for_comes_first() {
        // What a search through Octo-Fiesta really answered, in its order.
        let f = Found {
            artists: vec![artist("ext-youtubemusic-artist-1", "Pageless", 0), artist("ext-youtubemusic-artist-2", "Stranger Than Paradise", 0)],
            albums: vec![album("b1", "Stranger Than Fiction", "Bad Religion"), album("b2", "STRANGER THAN HEAVEN", "Snoop Dogg"), album("b3", "", "Nobody"), album("b4", "Heaven", "Someone")],
            songs: vec![song("1", "Sutra to Ancestors", "Stranger Than Paradise", "On Your Mark"), song("2", "", "", ""), song("3", "Stranger", "Anyone", "Heaven Than"), song("4", "STRANGER THAN HEAVEN", "Snoop Dogg, Tori Kelly, Satoshi Fujihara, Ado", "STRANGER THAN HEAVEN"), song("5", "Stranger Than Heaven (Instrumental)", "Snoop Dogg", "STRANGER THAN HEAVEN")],
            ..Default::default()
        };
        assert_eq!(lines("STRANGER THAN HEAVEN", f.clone(), 8)[..3], ["song 4", "song 5", "album b2"]);
        let all = lines("stranger than heaven", f.clone(), 8); assert!(!all.iter().any(|l| ["artist ext-youtubemusic-artist-1", "song 2", "album b3"].contains(&l.as_str())), "nothing blank, and nobody who has nothing to do with it: {all:?}");
        assert_eq!(lines("stranger than heaven ado", f, 8)[0], "song 4", "with the artist typed after it");
    }
    #[test]
    fn a_band_is_meant_when_its_songs_are_found() {
        let queen = || Found { artists: vec![artist("q", "Queen", 15), artist("l", "Queen Latifah", 3)], albums: vec![album("a", "Queen II", "Queen"), album("b", "Killer", "Somebody")], songs: vec![song("1", "Queen", "Janelle", "X"), song("2", "Bohemian Rhapsody", "Queen", "Y"), song("3", "Somebody to Love", "Queen", "Y"), song("4", "Under Pressure", "Queen & David Bowie", "Y")], ..Default::default() };
        assert_eq!(lines("queen", queen(), 8)[..4], ["artist q", "song 1", "song 2", "song 3"]);
        // A song that shares its name with a band nobody asked about.
        let f = Found { artists: vec![artist("h", "Hello", 1)], songs: vec![song("1", "Hello", "Adele", "25"), song("2", "Hello", "Lionel Richie", "Z")], ..Default::default() };
        assert_eq!(lines("hello", f, 8), ["song 1", "song 2", "artist h"]);
    }
    #[test]
    fn songs_never_push_albums_out_or_the_other_way_round() {
        let f = Found { songs: (0..20).map(|i| song(&format!("{i}"), &format!("Love {i}"), &format!("A{i}"), "")).collect(), albums: (0..20).map(|i| album(&format!("{i}"), "Love", "B")).collect(), ..Default::default() };
        let l = lines("love", f, 8); assert_eq!((l.len(), l.iter().filter(|l| l.starts_with("song")).count()), (8, 6), "{l:?}");
        let f = Found { albums: (0..20).map(|i| album(&format!("{i}"), "Love", "B")).collect(), ..Default::default() }; assert_eq!(lines("love", f, 8).len(), 8, "albums alone may fill the window");
        let twice = Found { songs: vec![song("ext-deezer-song-1", "One", "U2", "Best Of"), song("2", "One", "U2", "Achtung Baby"), song("3", "One", "Metallica", "")], ..Default::default() }; assert_eq!(lines("one", twice, 8).len(), 2, "the same song by the same people once");
    }
    #[test]
    fn spelling_is_forgiven() {
        assert_eq!(["beyonce", "dont", "acdc", "asap rocky", "beatles", "florence and the machine", "rem"].iter().zip(["Beyoncé", "Don't", "AC/DC", "A$AP Rocky", "The Beatles", "Florence + The Machine", "R.E.M."]).map(|(q, n)| fit(q, n)).filter(|&f| f >= 96).count(), 7);
        assert_eq!((fit("beatels", "The Beatles"), fit("stranger thn heavn", "Stranger Than Heaven"), fit("cat", "Car")), (56, 0, 0), "short words have to be right");
        assert!(fit("strangr than heavn", "STRANGER THAN HEAVEN") == 56 && fit("stranger than hea", "Stranger Than Heaven") == 80 && fit("heaven", "Stranger Than Heaven") == 72 && fit("駆ける", "夜に駆ける") == 72);
        assert_eq!((fit("bohemian rhapsody", "Bohemian Rhapsody - 2011 Remaster"), fit("hello", "Hello (feat. Nobody) [Live]"), fit("???", "Anything"), fit("satisfaction", "(I Can't Get No) Satisfaction")), (96, 96, 0, 72));
        assert_eq!((core("ÀÀ (x)"), core("(x)"), core("İ - y")), ("ÀÀ", "(x)", "İ"));
    }
}
