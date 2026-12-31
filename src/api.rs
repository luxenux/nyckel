//! One interface over two kinds of music server: Subsonic (Navidrome and friends) and Jellyfin.
//! Blocking, called from worker threads only.
use crate::{choose, jellyfin, lyrics::{self, Lyrics}, script, store::{self, Server}};
use md5::{Digest, Md5};
use serde_json::{Value, json};
use std::{io::Write, net::{Ipv4Addr, Ipv6Addr}, path::PathBuf, sync::{Arc, atomic::{AtomicU32, Ordering::Relaxed}}, time::{Duration, Instant}};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind { #[default] Subsonic, Jellyfin }
/// What a favourite or a rating is attached to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What { Song, Album }

#[derive(Clone, Debug, Default)]
pub struct Album { pub id: String, pub name: String, pub artist: String, pub artist_id: String, pub cover: String, pub year: u32, pub songs: u32, pub secs: u32, pub created: String, pub genres: Vec<String>, pub starred: bool, pub rating: u8, pub mbid: String }
/// `entry` identifies a song's place in a Jellyfin playlist; `live` is set for radio, to the stream's address.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song { pub id: String, pub title: String, pub artist: String, pub artist_id: String, pub album: String, pub album_id: String, pub cover: String, pub secs: f32, pub track: u32, pub starred: bool, pub suffix: String, pub gain: f32, pub album_gain: f32, pub rating: u8, pub genre: String, pub entry: String, pub live: String }
#[derive(Clone, Debug, Default)]
pub struct Artist { pub id: String, pub name: String, pub albums: u32, pub cover: String }
#[derive(Clone, Debug, Default)]
pub struct Playlist { pub id: String, pub name: String, pub songs: u32, pub locked: bool }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Genre { pub name: String, pub albums: u32, pub songs: u32 }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Station { pub id: String, pub name: String, pub url: String }
/// A song and what the server knows about its plays: how many ever, when the last one was, and when the song came. `by` is its first artist alone.
#[derive(Clone, Debug, Default)]
pub struct Count { pub song: Arc<Song>, pub by: String, pub year: u32, pub plays: u32, pub last: String, pub added: String }
/// What someone on the server plays: who, whether it is "playing" or "paused", where it is, and how fast it goes.
pub struct Entry { pub song: Arc<Song>, pub user: String, pub state: String, pub pos: f64, pub rate: f64 }
/// What a search found. `more` says for which of songs, albums and artists the server has further ones.
#[derive(Clone, Debug, Default)]
pub struct Found { pub artists: Vec<Artist>, pub albums: Vec<Arc<Album>>, pub songs: Vec<Arc<Song>>, pub more: [bool; 3] }
/// An artist the library has no albums by: the name, the albums to be had, and some songs.
pub type Visitor = (String, Vec<Arc<Album>>, Vec<Arc<Song>>);
/// Octo-Fiesta gives everything that isn't in the library yet an id of its own kind.
pub fn outside(id: &str) -> bool { id.strip_prefix("ext-").is_some_and(|id| id.split_once('-').is_some_and(|(provider, id)| !provider.is_empty() && !id.is_empty())) }

/// What a server said about an album or a song. Its names belong together, which helps to choose their font.
impl Album { pub fn known(self) -> Arc<Album> { script::together(&[&self.name, &self.artist]); Arc::new(self) } }
impl Song {
    pub fn known(mut self) -> Arc<Song> { self.secs = self.secs.clamp(0.0, 1e6); script::together(&[&self.title, &self.artist, &self.album]); Arc::new(self) }
    pub fn to_json(&self) -> Value { json!({ "id": self.id, "title": self.title, "artist": self.artist, "artistId": self.artist_id, "album": self.album, "albumId": self.album_id, "coverArt": self.cover, "duration": self.secs, "track": self.track, "suffix": self.suffix, "genre": self.genre, "userRating": self.rating, "starred": if self.starred { json!("yes") } else { Value::Null }, "replayGain": { "trackGain": self.gain, "albumGain": self.album_gain }, "live": self.live }) }
    pub fn from_json(v: &Value) -> Arc<Song> { let mut x = Arc::unwrap_or_clone(song(v)); x.live = s(v, "live"); Arc::new(x) }
}
impl Station { pub fn song(&self) -> Arc<Song> { Arc::new(Song { id: format!("radio-{}", self.id), title: self.name.clone(), artist: "Radio".into(), live: self.url.clone(), ..Default::default() }) } }

#[derive(Clone)]
pub struct Api { pub server: Server, pub device: String, pub kbps: Arc<AtomicU32>, agent: ureq::Agent }

pub(crate) fn s(v: &Value, k: &str) -> String { v[k].as_str().unwrap_or_default().to_owned() }
pub(crate) fn n(v: &Value, k: &str) -> u32 { v[k].as_u64().unwrap_or(0) as u32 }
pub(crate) fn list<'a>(v: &'a Value, k: &str) -> impl Iterator<Item = &'a Value> { v[k].as_array().into_iter().flatten() }
fn album(v: &Value) -> Arc<Album> {
    let mut genres: Vec<String> = list(v, "genres").map(|g| s(g, "name")).filter(|g| !g.is_empty()).collect(); if genres.is_empty() && v["genre"].is_string() { genres.push(s(v, "genre")) }
    Album { id: s(v, "id"), name: s(v, "name"), artist: s(v, "artist").trim_start_matches("🎵 ").into(), artist_id: s(v, "artistId"), cover: s(v, "coverArt"), year: n(v, "year"), songs: n(v, "songCount"), secs: n(v, "duration"), created: s(v, "created"), genres, starred: v["starred"].is_string(), rating: n(v, "userRating").min(5) as u8, mbid: s(v, "musicBrainzId") }.known()
}
fn song(v: &Value) -> Arc<Song> { let gain = |k: &str| v["replayGain"][k].as_f64().unwrap_or(0.0) as f32; Song { id: s(v, "id"), title: s(v, "title"), artist: s(v, "artist"), artist_id: s(v, "artistId"), album: s(v, "album"), album_id: s(v, "albumId"), cover: s(v, "coverArt"), secs: v["duration"].as_f64().unwrap_or(0.0) as f32, track: n(v, "track"), starred: v["starred"].is_string(), suffix: s(v, "suffix"), gain: gain("trackGain"), album_gain: gain("albumGain"), rating: n(v, "userRating").min(5) as u8, genre: s(v, "genre"), ..Default::default() }.known() }
fn counted(v: &Value) -> Count { let by = list(v, "artists").next().map(|a| s(a, "name")).filter(|n| !n.is_empty()).unwrap_or_else(|| s(v, "artist")); Count { song: song(v), by, year: n(v, "year"), plays: n(v, "playCount"), last: s(v, "played"), added: s(v, "created") } }
fn artist(v: &Value) -> Artist { Artist { id: s(v, "id"), name: s(v, "name"), albums: n(v, "albumCount"), cover: s(v, "coverArt") } }
pub fn enc(t: &str) -> String { t.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }
pub fn random_hex(bytes: usize) -> String {
    let mut seed = vec![0u8; bytes]; getrandom::fill(&mut seed).expect("the system has random numbers");
    seed.iter().map(|b| format!("{b:02x}")).collect()
}
/// Addresses that can only be on your own network, where plain http is normal.
fn at_home(host: &str) -> bool {
    // Only whole numbers count as such: 192.168.1.5.example.com can be anywhere.
    let near = |a: Ipv4Addr| a.is_loopback() || a.is_private() || a.is_link_local() || matches!(a.octets(), [100, 64..=127, ..]);
    let h = host.split('/').next().unwrap_or("").to_ascii_lowercase(); if h.contains('@') { return false }
    if let Some(a) = h.strip_prefix('[').and_then(|h| h.split(']').next()) { return a.parse::<Ipv6Addr>().is_ok_and(|a| a.to_ipv4_mapped().map_or(a.is_loopback() || a.is_unique_local() || a.is_unicast_link_local(), near)) }
    let h = h.split(':').next().unwrap_or(""); if let Ok(a) = h.parse() { return near(a) }
    !h.contains('.') || [".local", ".lan", ".home", ".home.arpa", ".internal"].iter().any(|t| h.ends_with(t))
}
/// The full addresses to try for one that was typed in. Only a server at home is tried without encryption.
fn ways(base: &str) -> Vec<String> { let base = base.trim().trim_end_matches('/'); if base.contains("://") { vec![base.into()] } else if at_home(base) { vec![format!("https://{base}"), format!("http://{base}")] } else { vec![format!("https://{base}")] } }
/// Formats the built-in decoder reads. Everything else is asked for as MP3.
pub fn native(suffix: &str) -> bool { ["mp3", "flac", "m4a", "aac", "ogg", "wav", "aiff", "aif", "mp4", "alac"].contains(&suffix.to_ascii_lowercase().as_str()) }

pub type R<T> = Result<T, String>;
pub const WRONG: &str = "That username and password don't go together. Want to try again?";

impl Api {
    pub fn new(server: Server, device: String, kbps: Arc<AtomicU32>) -> Api {
        // The system certificate store, so a home CA that the OS trusts works here too.
        let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
        let agent = ureq::Agent::config_builder().tls_config(tls).timeout_connect(Some(Duration::from_secs(8))).timeout_recv_response(Some(Duration::from_secs(20))).user_agent(concat!("Nyckel/", env!("CARGO_PKG_VERSION"))).http_status_as_error(false).build().new_agent();
        Api { server, device, kbps, agent }
    }
    fn jf(&self) -> bool { self.server.kind == Kind::Jellyfin }

    /// Works out what kind of server answers at an address, then signs in. The password is only sent once that is known.
    pub fn login(base: &str, user: &str, pass: &str, device: String, kbps: Arc<AtomicU32>) -> R<Api> {
        let mut api = Api::new(Server::default(), device, kbps); let mut last = Err(String::new());
        for t in ways(base) { last = api.probe(&t).map(|k| (t, k)); if last.is_ok() { break } }
        let (base, kind) = last?; api.server = Server { kind, base, user: user.into(), ..Default::default() };
        if api.jf() { jellyfin::sign_in(&mut api, pass)? } else {
            api.server.salt = random_hex(12); api.server.token = Md5::digest(format!("{pass}{}", api.server.salt).as_bytes()).iter().map(|b| format!("{b:02x}")).collect(); api.get("ping", "")?;
        }
        Ok(api)
    }
    fn probe(&self, base: &str) -> R<Kind> {
        // Some servers refuse this first question with a 401, because nobody has signed in yet. The answer itself still says what they are.
        let json = |u: String| -> R<(u16, Value)> { let mut r = self.agent.get(&u).call().map_err(friendly)?; let b = r.body_mut().with_config().limit(1 << 20).read_to_vec().map_err(friendly)?; Ok((r.status().as_u16(), serde_json::from_slice(&b).unwrap_or_default())) };
        let j = json(format!("{base}/System/Info/Public")); if j.as_ref().is_ok_and(|(_, v)| v["Version"].is_string() && v["Id"].is_string()) { return Ok(Kind::Jellyfin) }
        let (code, v) = json(format!("{base}/rest/ping?v=1.16.1&c=Nyckel&f=json"))?; if v["subsonic-response"].is_object() { return Ok(Kind::Subsonic) }
        Err(match code { 401 | 403 | 407 => "Something in front of that server is keeping me out, such as a sign-in page.".into(), 429 | 500.. => friendly(ureq::Error::StatusCode(code)), _ => "Somebody answered there, but not like a music server. Is the address right?".into() })
    }

    // ---- transport ---------------------------------------------------------------------------------
    pub fn url(&self, method: &str, args: &str) -> String { format!("{}/rest/{method}?{}{args}", self.server.base, self.auth()) }
    fn auth(&self) -> String { format!("u={}&t={}&s={}&v=1.16.1&c=Nyckel&f=json", enc(&self.server.user), self.server.token, self.server.salt) }
    /// Whether an address is on the server itself, and not on one whose name merely starts the same.
    fn ours(&self, url: &str) -> bool { url.strip_prefix(&self.server.base).is_some_and(|r| r.is_empty() || r.starts_with(['/', '?'])) }
    /// Credentials only ever travel to the server they belong to.
    pub fn send(&self, method: &str, url: &str, head: &[(&str, &str)], body: Option<String>) -> R<ureq::http::Response<ureq::Body>> {
        let mut r = ureq::http::Request::builder().method(method).uri(url); for (k, v) in head { r = r.header(*k, *v) }
        if self.jf() && self.ours(url) { r = r.header("Authorization", jellyfin::identity(self)) }
        let bad = |_| "That address doesn't look right.".to_string();
        match body { Some(b) => self.agent.run(r.body(b).map_err(bad)?), None => self.agent.run(r.body(()).map_err(bad)?) }.map_err(friendly).and_then(settle)
    }
    pub fn open(&self, url: &str) -> R<ureq::http::Response<ureq::Body>> { self.send("GET", url, &[], None) }
    /// Octo-Fiesta's external IDs can trigger a provider download before it sends any audio.
    pub fn downloads_on_demand(&self, song: &Song) -> bool {
        !self.jf() && outside(&song.id)
    }
    /// Asks for a song and takes the answer as it is, music or not.
    pub fn ask(&self, url: &str, downloads_on_demand: bool) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        let mut r = self.agent.get(url); if self.jf() && self.ours(url) { r = r.header("Authorization", jellyfin::identity(self)) }
        if !downloads_on_demand { return r.call() }
        r.config().timeout_recv_response(Some(Duration::from_secs(180))).timeout_recv_body(Some(Duration::from_secs(600))).build().call()
    }
    /// Whether the server is reading through its music folder right now.
    pub fn scanning(&self) -> bool { !self.jf() && self.get("getScanStatus", "").is_ok_and(|v| v["scanStatus"]["scanning"] == true) }
    fn read(&self, r: R<ureq::http::Response<ureq::Body>>) -> R<Value> {
        let body = r?.body_mut().with_config().limit(256 << 20).read_to_vec().map_err(friendly)?; let mut v: Value = serde_json::from_slice(&body).map_err(|_| "Somebody answered there, but not like a Subsonic server.".to_string())?; drop(body);
        let v = v.get_mut("subsonic-response").map(Value::take).unwrap_or_default(); if v["status"] == "ok" { return Ok(v) }
        Err(refusal(&v))
    }
    fn get(&self, method: &str, args: &str) -> R<Value> { self.read(self.open(&self.url(method, args))) }
    /// For calls that can carry thousands of ids, which don't fit in an address.
    fn post(&self, method: &str, args: &str) -> R<Value> { self.read(self.send("POST", &format!("{}/rest/{method}", self.server.base), &[("Content-Type", "application/x-www-form-urlencoded")], Some(format!("{}{args}", self.auth())))) }

    // ---- library -------------------------------------------------------------------------------------
    pub fn all_albums(&self) -> R<Vec<Arc<Album>>> {
        if self.jf() { return jellyfin::all_albums(self) }
        collect(|x: &Album| &x.id, |at, n| Ok(list(&self.get("getAlbumList2", &format!("&type=alphabeticalByName&size={n}&offset={at}"))?["albumList2"], "album").map(album).collect()))
    }
    pub fn album_ids(&self, kind: &str, size: u32) -> R<Vec<String>> { if self.jf() { return jellyfin::album_ids(self, kind, size) } Ok(list(&self.get("getAlbumList2", &format!("&type={kind}&size={size}"))?["albumList2"], "album").map(|v| s(v, "id")).collect()) }
    pub fn album_songs(&self, id: &str) -> R<Vec<Arc<Song>>> {
        if self.jf() { return jellyfin::album_songs(self, id) }
        // Octo-Fiesta fills the gaps in an album with songs from elsewhere, and those name the album they have there.
        Ok(list(&self.get("getAlbum", &format!("&id={}", enc(id)))?["album"], "song").map(song).map(|mut s| { if s.album_id != id { Arc::make_mut(&mut s).album_id = id.into() } s }).collect())
    }
    /// `None` means the artists should be read off the albums, which is all Jellyfin needs.
    pub fn artists(&self) -> R<Option<Vec<Artist>>> { if self.jf() { return Ok(None) } Ok(Some(list(&self.get("getArtists", "")?["artists"], "index").flat_map(|i| list(i, "artist").map(artist)).filter(|a| a.albums > 0).collect())) }
    pub fn genres(&self) -> R<Option<Vec<Genre>>> { if self.jf() { return Ok(None) } Ok(Some(list(&self.get("getGenres", "")?["genres"], "genre").map(|v| Genre { name: s(v, "value"), albums: n(v, "albumCount"), songs: n(v, "songCount") }).filter(|g| !g.name.is_empty() && g.songs > 0).collect())) }
    pub fn genre_songs(&self, name: &str, k: u32) -> R<Vec<Arc<Song>>> {
        if self.jf() { return jellyfin::genre_songs(self, name, k) }
        self.genre_page(name, 0, k)
    }
    fn genre_page(&self, name: &str, offset: usize, count: u32) -> R<Vec<Arc<Song>>> {
        Ok(list(&self.get("getSongsByGenre", &format!("&genre={}&count={count}&offset={offset}", enc(name)))?["songsByGenre"], "song").map(song).collect())
    }
    pub fn all_genre_songs(&self, name: &str) -> R<Vec<Arc<Song>>> {
        if self.jf() { return jellyfin::all_genre_songs(self, name) }
        collect_songs(|offset, count| self.genre_page(name, offset, count))
    }
    pub fn starred(&self) -> R<Vec<Arc<Song>>> { if self.jf() { return jellyfin::starred(self) } Ok(list(&self.get("getStarred2", "")?["starred2"], "song").map(song).collect()) }
    pub fn random(&self, k: u32) -> R<Vec<Arc<Song>>> { if self.jf() { return jellyfin::random(self, k) } Ok(list(&self.get("getRandomSongs", &format!("&size={k}"))?["randomSongs"], "song").map(song).collect()) }
    pub fn songs(&self, offset: usize, k: usize) -> R<Vec<Arc<Song>>> { if self.jf() { return jellyfin::songs(self, offset, k) } Ok(list(&self.get("search3", &format!("&query=&artistCount=0&albumCount=0&songCount={k}&songOffset={offset}"))?["searchResult3"], "song").map(song).collect()) }
    /// Every song that was ever played. There is no way to ask for just those, so this reads through all of them.
    pub fn counts(&self) -> R<Vec<Count>> {
        if self.jf() { return jellyfin::counts(self) }
        collect_counts(|at, k| Ok(list(&self.get("search3", &format!("&query=&artistCount=0&albumCount=0&songCount={k}&songOffset={at}"))?["searchResult3"], "song").map(counted).collect()))
    }
    /// Whether this is a Navidrome, and if so whether the history it keeps is at the address Nyckel uses. An older one has none, and something in between may not pass it on.
    pub fn keeps_history(&self) -> Option<bool> {
        if self.jf() || self.get("ping", "").ok()?["type"] != "navidrome" { return None }
        self.history_at(&self.server.base).ok()
    }
    /// Whether a history answers at an address. It turns away anyone who isn't signed in, in its own words.
    fn history_at(&self, base: &str) -> R<bool> {
        let mut r = self.agent.get(format!("{base}/api/scrobble?_start=0&_end=1")).call().map_err(friendly)?; let v: Value = r.body_mut().with_config().limit(1 << 16).read_to_vec().ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default(); Ok(r.status() == 401 && v["error"].is_string())
    }
    /// Every play Navidrome wrote down for this account, oldest first: the song and the time. It shows them only to someone signed in the way
    /// its own website does, which takes the password. That is only sent once a history is known to be there, and not kept.
    pub fn history(&self, base: &str, pass: &str) -> R<Vec<(String, i64)>> {
        const NONE: &str = "I found no play history at that address. It takes a recent version of Navidrome."; let json = |mut r: ureq::http::Response<ureq::Body>| -> R<(u16, Value)> { let b = r.body_mut().with_config().limit(64 << 20).read_to_vec().map_err(friendly)?; Ok((r.status().as_u16(), serde_json::from_slice(&b).unwrap_or_default())) };
        let mut last = Err(NONE.to_owned()); for t in ways(base) { last = self.history_at(&t).map(|here| (t, here)); if last.is_ok() { break } }
        let (base, here) = last?; if !here { return Err(NONE.into()) } let who = serde_json::json!({ "username": self.server.user, "password": pass }).to_string();
        let (code, v) = self.agent.post(format!("{base}/auth/login")).header("Content-Type", "application/json").send(&who).map_err(friendly).and_then(json)?; let Some(key) = v["token"].as_str() else { return Err(match code { 401 if v["error"].is_string() => WRONG.into(), 429 | 500.. => friendly(ureq::Error::StatusCode(code)), _ => NONE.into() }) }; let mut out: Vec<(String, i64)> = vec![]; let mut seen = 0;
        loop {
            let (code, v) = json(self.agent.get(format!("{base}/api/scrobble?_start={}&_end={}&_sort=submissionTime&_order=ASC", out.len(), out.len() + 5000)).header("X-ND-Authorization", format!("Bearer {key}")).call().map_err(friendly)?)?; let Some(rows) = v.as_array().filter(|_| code < 400) else { return Err(if code == 429 || code >= 500 { friendly(ureq::Error::StatusCode(code)) } else { NONE.into() }) };
            out.extend(rows.iter().map(|r| (s(r, "mediaFileId"), r["submissionTime"].as_i64().unwrap_or(0)))); if rows.len() < 5000 || out.len() == seen { return Ok(out) } seen = out.len();
        }
    }
    /// Up to `k` songs, albums and artists each, from the `from`th on. This only ever lists: a server that fetches music
    /// from elsewhere does so when a song is played. Songs from elsewhere all come with the first page, and again with
    /// every other, so whoever puts pages together has to leave out what they have.
    pub fn search(&self, q: &str, from: usize, k: usize) -> R<Found> {
        if self.jf() { return jellyfin::search(self, q, from, k) }
        let v = self.get("search3", &format!("&query={}&artistCount={k}&albumCount={k}&songCount={k}&artistOffset={from}&albumOffset={from}&songOffset={from}", enc(q)))?;
        let v = &v["searchResult3"]; let full = |kind: &str| list(v, kind).filter(|x| x["id"].as_str().is_some_and(|id| !outside(id))).count() >= k;
        Ok(Found { artists: list(v, "artist").map(artist).collect(), albums: list(v, "album").map(album).collect(), songs: list(v, "song").map(song).collect(), more: [full("song"), full("album"), full("artist")] })
    }
    pub fn visit(&self, id: &str) -> R<Visitor> {
        if self.jf() { return jellyfin::visit(self, id) }
        let v = self.get("getArtist", &format!("&id={}", enc(id)))?; let v = &v["artist"]; let name = s(v, "name"); let mut albums: Vec<_> = list(v, "album").map(album).collect(); albums.sort_by_key(|a| std::cmp::Reverse(a.year));
        let mut songs: Vec<_> = self.get("getTopSongs", &format!("&count=50&artist={}", enc(&name))).map(|v| list(&v["topSongs"], "song").map(song).collect()).unwrap_or_default();
        if songs.is_empty() { for a in albums.iter().take(6) { songs.extend(self.album_songs(&a.id).unwrap_or_default().into_iter().filter(|s| s.artist.contains(&name))) } }
        Ok((name, albums, songs))
    }
    /// Songs that go well with this one. Servers without a recommender fall back to the same genre.
    pub fn similar(&self, x: &Song) -> R<Vec<Arc<Song>>> {
        let mut v = if self.jf() { jellyfin::similar(self, &x.id)? } else { self.get("getSimilarSongs", &format!("&id={}&count=50", enc(&x.id))).map(|v| list(&v["similarSongs"], "song").map(song).collect()).unwrap_or_default() };
        v.retain(|y| y.id != x.id && !self.downloads_on_demand(y)); if v.len() < 5 && !x.genre.is_empty() { v = self.genre_songs(&x.genre, 200)?; v.retain(|y| y.id != x.id); if v.len() > 50 { let step = v.len() / 50; v = v.into_iter().step_by(step.max(1)).take(50).collect() } }
        if v.len() < 5 { v = self.random(50)?; v.retain(|y| y.id != x.id) } v.insert(0, Arc::new(x.clone())); Ok(v)
    }
    pub fn star(&self, what: What, id: &str, on: bool) -> R<()> { if self.jf() { return jellyfin::star(self, id, on) } let k = match what { What::Song => "id", What::Album => "albumId" }; self.get(if on { "star" } else { "unstar" }, &format!("&{k}={}", enc(id))).map(drop) }
    pub fn rate(&self, id: &str, stars: u8) -> R<()> { self.get("setRating", &format!("&id={}&rating={stars}", enc(id))).map(drop) }

    // ---- playlists -------------------------------------------------------------------------------------
    pub fn playlists(&self) -> R<Vec<Playlist>> { if self.jf() { return jellyfin::playlists(self) } Ok(list(&self.get("getPlaylists", "")?["playlists"], "playlist").map(|v| Playlist { id: s(v, "id"), name: s(v, "name"), songs: n(v, "songCount"), locked: v["readonly"] == true || v["owner"].as_str().is_some_and(|o| !o.eq_ignore_ascii_case(&self.server.user)) }).collect()) }
    pub fn playlist_songs(&self, id: &str) -> R<Vec<Arc<Song>>> { if self.jf() { return jellyfin::playlist_songs(self, id) } Ok(list(&self.get("getPlaylist", &format!("&id={}", enc(id)))?["playlist"], "entry").map(song).collect()) }
    pub fn new_playlist(&self, name: &str, ids: &[String]) -> R<()> { if self.jf() { return jellyfin::new_playlist(self, name, ids) } self.post("createPlaylist", &format!("&name={}{}", enc(name), many("songId", ids))).map(drop) }
    pub fn rename_playlist(&self, id: &str, name: &str) -> R<()> { if self.jf() { return jellyfin::rename_playlist(self, id, name) } self.post("updatePlaylist", &format!("&playlistId={}&name={}", enc(id), enc(name))).map(drop) }
    pub fn delete_playlist(&self, id: &str) -> R<()> { if self.jf() { return jellyfin::delete_playlist(self, id) } self.get("deletePlaylist", &format!("&id={}", enc(id))).map(drop) }
    pub fn add_to_playlist(&self, id: &str, ids: &[String]) -> R<()> { if self.jf() { return jellyfin::add_to_playlist(self, id, ids) } self.post("updatePlaylist", &format!("&playlistId={}{}", enc(id), many("songIdToAdd", ids))).map(drop) }
    pub fn drop_from_playlist(&self, id: &str, at: usize, x: &Song) -> R<()> { if self.jf() { return jellyfin::drop_from_playlist(self, id, x) } self.post("updatePlaylist", &format!("&playlistId={}&songIndexToRemove={at}", enc(id))).map(drop) }
    /// `after` is the whole playlist in its new order, `to` where the moved song ended up.
    pub fn move_in_playlist(&self, id: &str, after: &[Arc<Song>], to: usize) -> R<()> { if self.jf() { return jellyfin::move_in_playlist(self, id, &after[to], to) } let ids: Vec<String> = after.iter().map(|s| s.id.clone()).collect(); self.post("createPlaylist", &format!("&playlistId={}{}", enc(id), many("songId", &ids))).map(drop) }

    // ---- radio (Subsonic servers only) -------------------------------------------------------------------
    pub fn stations(&self) -> R<Vec<Station>> { if self.jf() { return Ok(vec![]) } Ok(list(&self.get("getInternetRadioStations", "")?["internetRadioStations"], "internetRadioStation").map(|v| Station { id: s(v, "id"), name: s(v, "name"), url: s(v, "streamUrl") }).collect()) }
    pub fn save_station(&self, x: &Station) -> R<()> { let a = format!("&streamUrl={}&name={}", enc(&x.url), enc(&x.name)); if x.id.is_empty() { self.get("createInternetRadioStation", &a) } else { self.get("updateInternetRadioStation", &format!("&id={}{a}", enc(&x.id))) }.map(drop) }
    pub fn delete_station(&self, id: &str) -> R<()> { self.get("deleteInternetRadioStation", &format!("&id={}", enc(id))).map(drop) }

    // ---- playing --------------------------------------------------------------------------------------------
    /// Whether the server passes on where a song is, and not only which one plays.
    pub fn passes_on(&self) -> bool { !self.jf() && self.get("getOpenSubsonicExtensions", "").is_ok_and(|v| list(&v, "openSubsonicExtensions").any(|x| x["name"] == "playbackReport")) }
    /// Tells the server where a song is. Every `seat` has one of its own, and none of this counts as a play.
    pub fn tell(&self, seat: &str, id: &str, pos: f64, state: &str, rate: f64) -> R<()> {
        let u = self.url("reportPlayback", &format!("&mediaId={}&mediaType=song&positionMs={}&state={state}&playbackRate={rate}&ignoreScrobble=true", enc(id), (pos * 1000.0).round().max(0.0) as u64)); self.read(self.send("GET", &u, &[("X-ND-Client-Unique-Id", seat)], None)).map(drop)
    }
    /// What everyone on the server plays, and when it was asked and answered.
    pub fn on_now(&self) -> R<(Vec<Entry>, Instant, Instant)> {
        let u = self.url("getNowPlaying", ""); let sent = Instant::now(); let r = self.open(&u); let got = Instant::now();
        // The server rounds down to whole thousandths.
        Ok((list(&self.read(r)?["nowPlaying"], "entry").map(|v| Entry { song: song(v), user: s(v, "username"), state: s(v, "state"), pos: v["positionMs"].as_f64().unwrap_or(0.0) / 1000.0 + 0.0005, rate: v["playbackRate"].as_f64().unwrap_or(1.0) }).collect(), sent, got))
    }
    /// The same account over connections of its own, so nothing else is in the way.
    pub fn afresh(&self) -> Api { Api::new(self.server.clone(), self.device.clone(), self.kbps.clone()) }
    pub fn playing(&self, id: &str) -> R<()> { if self.jf() { return jellyfin::report(self, "", id, 0.0, false) } self.get("scrobble", &format!("&id={}&submission=false", enc(id))).map(drop) }
    pub fn played(&self, id: &str) -> R<()> { if self.jf() { return Ok(()) } self.get("scrobble", &format!("&id={}&submission=true", enc(id))).map(drop) }
    pub fn progress(&self, id: &str, at: f32, paused: bool) -> R<()> { if self.jf() { return jellyfin::report(self, "/Progress", id, at, paused) } Ok(()) }
    /// Jellyfin counts a play from where it stopped; Subsonic was told halfway through.
    pub fn stopped(&self, id: &str, at: f32) -> R<()> { if self.jf() { return jellyfin::report(self, "/Stopped", id, at, true) } Ok(()) }
    pub fn lyrics(&self, id: &str) -> R<Lyrics> { if self.jf() { jellyfin::lyrics(self, id) } else { Ok(lyrics::subsonic(&self.get("getLyricsBySongId", &format!("&id={}&enhanced=true", enc(id)))?["lyricsList"])) } }
    /// Asks lrclib.net, a free public lyrics library, for timed lyrics that can be trusted, if it has better ones than
    /// `own` from the server. Only used when switched on, because it tells that site what is playing. Answers are kept
    /// on disk for a month, as people keep adding to it.
    pub fn lyrics_online(&self, x: &Song, own: &Lyrics) -> Option<Lyrics> {
        let dir = store::cache_dir(); let _ = std::fs::remove_dir_all(dir.join("lyrics")); // from before 0.6.1, which took what came first
        let file = dir.join("words").join(format!("{}.json", Md5::digest(format!("{}|{}|{}|{}|{}|{}", x.artist, x.title, x.album, x.secs.round(), own.synced, own.lines.len()).as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>())); let old = store::read(&file);
        let fresh = std::fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() < 30 * 86_400);
        let v = match old { Some(v) if fresh => v, old => {
            let ask = |path: &str, more: String| -> R<Value> { let u = format!("https://lrclib.net/api/{path}?artist_name={}&track_name={}{more}", enc(&x.artist), enc(&x.title)); serde_json::from_slice(&self.open(&u)?.body_mut().with_config().limit(8 << 20).read_to_vec().map_err(friendly)?).map_err(|e| e.to_string()) };
            let got = ask("get", format!("&album_name={}&duration={}", enc(&x.album), x.secs.round() as u32)).ok(); let all = ask("search", String::new());
            let v = choose::choose(x, got.as_ref(), all.as_ref().ok().and_then(|a| a.as_array()).map_or(&[], |a| a), own);
            // Without the others there was nothing to compare with, so that isn't kept. `null` stands for the server's own.
            if all.is_ok() && (v.is_some() || own.synced) { store::write(&file, v.as_ref().unwrap_or(&Value::Null)) } if all.is_ok() || old.is_none() { v.unwrap_or_default() } else { old? }
        } };
        v.is_object().then(|| lyrics::lrclib(&v))
    }
    pub fn cover(&self, id: &str, size: u32) -> R<Vec<u8>> { let u = if self.jf() { jellyfin::cover(self, id, size) } else { self.url("getCoverArt", &format!("&id={}&size={size}", enc(id))) }; self.open(&u)?.body_mut().with_config().limit(32 << 20).read_to_vec().map_err(friendly) }
    /// Where a song streams from, and the bit rate if the server has to convert it. `mp3` forces that.
    pub fn stream(&self, x: &Song, mp3: bool) -> (String, Option<u32>) {
        let want = self.kbps.load(Relaxed); let rate = if mp3 || want > 0 || !native(&x.suffix) { Some(if want > 0 { want } else { 320 }) } else { None };
        (if self.jf() { jellyfin::stream(self, &x.id, rate) } else { self.url("stream", &format!("&id={}{}", enc(&x.id), rate.map_or("&format=raw".into(), |r| format!("&format=mp3&maxBitRate={r}")))) }, rate)
    }
    /// Saves the original file and says where it went.
    pub fn download(&self, x: &Song, dir: &std::path::Path) -> R<PathBuf> {
        let u = if self.jf() { format!("{}/Items/{}/Download", self.server.base, enc(&x.id)) } else { self.url("download", &format!("&id={}", enc(&x.id))) };
        let dir = dir.join(tidy(&x.artist)).join(tidy(&x.album)); let to = dir.join(format!("{:02} {}.{}", x.track, tidy(&x.title), ending(&x.suffix))); if to.exists() { return Ok(to) }
        let disk = |e: std::io::Error| format!("I couldn't save the file: {e}"); std::fs::create_dir_all(&dir).map_err(disk)?; let part = to.with_extension("part"); let mut r = Api::no_file(self.ask(&u, self.downloads_on_demand(x)).map_err(friendly)?, &x.title)?;
        let mut go = || -> std::io::Result<()> { let mut f = std::fs::File::create(&part)?; std::io::copy(&mut r.body_mut().with_config().limit(BIGGEST).reader(), &mut f)?; f.flush()?; std::fs::rename(&part, &to) }; if let Err(e) = go() { let _ = std::fs::remove_file(&part); return Err(disk(e)) } Ok(to)
    }
}

/// No song is bigger than this, so nothing a server sends can fill up the disk.
pub const BIGGEST: u64 = 8 << 30;
/// A name from the server as the name of a file or folder: nothing in it leads elsewhere, on any system.
fn tidy(t: &str) -> String {
    let t: String = t.chars().filter(|c| !matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')).map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    // Most disks take 255 bytes. Windows drops dots and spaces at the end, and keeps a few names for itself.
    let t = t.trim().trim_start_matches('.'); let t = t[..t.floor_char_boundary(180)].trim_end_matches(['.', ' ']).trim_start(); if t.is_empty() { return "Unknown".into() }
    let first = t.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase(); let taken = ["CON", "PRN", "AUX", "NUL"].contains(&&*first) || first.strip_prefix("COM").or(first.strip_prefix("LPT")).is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n)); if taken { format!("_{t}") } else { t.into() }
}
/// How a downloaded song may end. The server names the format, and a file that isn't music must not pass for a program.
fn ending(suffix: &str) -> String {
    const MUSIC: [&str; 45] = ["mp3", "flac", "m4a", "aac", "ogg", "oga", "opus", "wav", "wave", "aiff", "aif", "aifc", "alac", "mp4", "m4b", "m4r", "mov", "mp2", "mp1", "mpa", "wma", "asf", "ape", "wv", "tta", "tak", "mpc", "mka", "webm", "weba", "dsf", "dff", "ac3", "eac3", "ec3", "dts", "caf", "amr", "au", "spx", "shn", "ofr", "mid", "midi", "3gp"];
    let s = suffix.to_ascii_lowercase(); if s.is_empty() { "mp3".into() } else if MUSIC.contains(&&*s) { s } else { "audio".into() }
}

/// All pages of a list. A server may repeat a page if it ignores offsets, so this stops once one adds nothing new.
pub(crate) fn collect<T>(id: impl Fn(&T) -> &String, mut page: impl FnMut(usize, u32) -> R<Vec<Arc<T>>>) -> R<Vec<Arc<T>>> {
    const COUNT: u32 = 500; let (mut all, mut seen, mut offset) = (Vec::new(), std::collections::HashSet::new(), 0);
    loop { let rows = page(offset, COUNT)?; let (count, before) = (rows.len(), all.len()); all.extend(rows.into_iter().filter(|x| seen.insert(id(x).clone()))); if count < COUNT as usize || all.len() == before { return Ok(all) } offset += count }
}
pub(crate) fn collect_songs(page: impl FnMut(usize, u32) -> R<Vec<Arc<Song>>>) -> R<Vec<Arc<Song>>> { collect(|x: &Song| &x.id, page) }
pub(crate) fn collect_counts(mut page: impl FnMut(usize, usize) -> R<Vec<Count>>) -> R<Vec<Count>> {
    let (mut out, mut seen, mut at) = (vec![], std::collections::HashSet::new(), 0);
    loop { let rows = page(at, 500)?; let (n, was) = (rows.len(), seen.len()); out.extend(rows.into_iter().filter(|c| seen.insert(c.song.id.clone()) && c.plays > 0)); if n < 500 || seen.len() == was { return Ok(out) } at += n }
}
fn many(k: &str, ids: &[String]) -> String { ids.iter().map(|i| format!("&{k}={}", enc(i))).collect() }


/// What a Subsonic server gave as its reason for saying no.
fn refusal(v: &Value) -> String { match v["error"]["code"].as_i64() { Some(40) => WRONG.into(), Some(50) => "Your account on this server isn't allowed to do that.".into(), _ => v["error"]["message"].as_str().unwrap_or("Your server ran into an error.").to_owned() } }
/// Turns a failed answer into an error. The server's own reason comes first; the bare status code is only a fallback.
fn settle(mut r: ureq::http::Response<ureq::Body>) -> R<ureq::http::Response<ureq::Body>> {
    let code = r.status().as_u16(); if code < 400 { return Ok(r) }
    let v: Value = r.body_mut().with_config().limit(1 << 20).read_to_vec().ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default(); let v = &v["subsonic-response"];
    Err(if v["error"].is_object() { refusal(v) } else { friendly(ureq::Error::StatusCode(code)) })
}
pub fn friendly(e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(401) => "Your sign-in has run out. Sign out in Settings, then sign in again.".into(),
        ureq::Error::StatusCode(403) => "Your account on this server isn't allowed to do that.".into(),
        ureq::Error::StatusCode(404) => "I found nothing at that address.".into(),
        ureq::Error::StatusCode(429) => "That was a few tries too many. Give it half a minute, then try again.".into(),
        ureq::Error::StatusCode(c) => format!("Your server answered with error {c}."),
        ureq::Error::HostNotFound => "I can't find that server. Is the address right?".into(),
        ureq::Error::Timeout(_) => "Your server is taking its time. Try again in a moment.".into(),
        ureq::Error::Io(_) | ureq::Error::ConnectionFailed => "I can't get through. Is your server running?".into(),
        e => format!("Connection problem: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn collects_a_genre_past_the_first_page() {
        let get = |i| Arc::new(Song { id: format!("song-{i}"), ..Default::default() });
        let songs = collect_songs(|offset, size| Ok((offset..(offset + size as usize).min(501)).map(get).collect())).unwrap();
        assert_eq!(songs.len(), 501);
        assert_eq!(songs[500].id, "song-500");
        let page = (0..500).map(get).collect::<Vec<_>>();
        let mut trips = 0;
        let songs = collect_songs(|_, _| {
            trips += 1;
            assert!(trips <= 2);
            Ok(page.clone())
        }).unwrap();
        assert_eq!(songs.len(), 500);
    }
    #[test]
    fn plain_http_only_at_home() { for h in ["localhost:4533", "LOCALHOST", "Music.Local:80", "[::1]:4533", "[fe80::1]", "[fd12:3456::1]:80/music", "[::ffff:192.168.1.4]", "169.254.3.4", "192.168.1.4", "10.0.0.2:80/music", "nas", "music.local", "172.20.1.1", "100.101.1.2"] { assert!(at_home(h), "{h}") } for h in ["music.example.com", "8.8.8.8", "172.32.0.1", "192.169.1.1", "local.example.org:4533", "192.168.1.5.example.com", "10.0.0.1.nip.io:4533", "127.0.0.1.example.com", "[2001:db8::1]:4533", "[::ffff:8.8.8.8]", "localhost:80@example.com", "10.0.0.1@example.com"] { assert!(!at_home(h), "{h}") } }
    #[test]
    fn a_sign_in_goes_to_its_own_server_only() { let mut a = Api::new(Server::default(), "x".into(), Arc::default()); a.server.base = "https://music.example.com".into(); for u in ["https://music.example.com", "https://music.example.com/Items?a=b", "https://music.example.com?x"] { assert!(a.ours(u), "{u}") } for u in ["https://music.example.com.evil.test/x", "https://music.example.com:8443/x", "https://music.example.com@evil.test/", "http://music.example.com/x", "https://evil.test/https://music.example.com/"] { assert!(!a.ours(u), "{u}") } }
    /// A server can call a song and its format anything. The file stays in its folder, and can't be a program.
    #[test]
    fn downloads_stay_where_they_belong() {
        for (is, t) in [("Slow Water", "Slow Water"), ("AC/DC", "AC_DC"), ("..", "Unknown"), ("../../x", "_.._x"), ("..\\..\\x", "_.._x"), ("C:\\x", "C__x"), ("a\0b\nc", "a_b_c"), ("", "Unknown"), ("x. .", "x"), ("CON", "_CON"), ("nul.txt", "_nul.txt"), ("Com1", "_Com1"), ("Concert", "Concert"), ("COM", "COM"), ("...And Justice", "And Justice"), ("a\u{202E}3pm.exe", "a3pm.exe"), ("影の縁", "影の縁")] { assert_eq!(tidy(is), t, "{is:?}") } assert!(tidy(&"影".repeat(500)).len() <= 180);
        for (is, e) in [("mp3", "mp3"), ("FLAC", "flac"), ("", "mp3"), ("opus", "opus"), ("exe", "audio"), ("lnk", "audio"), ("desktop", "audio"), ("mp3/../../x", "audio"), ("\\..\\..\\Startup\\x.bat", "audio"), ("mp3 ", "audio"), ("mp3:x", "audio")] { assert_eq!(ending(is), e, "{is:?}") }
    }
    #[test]
    fn a_server_that_repeats_itself_is_not_asked_forever() { let row = |i: usize| Arc::new(Album { id: format!("a{i}"), ..Default::default() }); let mut trips = 0; let l = collect(|x: &Album| &x.id, |_, n| { trips += 1; assert!(trips < 4); Ok((0..n as usize).map(row).collect()) }).unwrap(); assert_eq!((l.len(), trips), (500, 2)); }
    #[test]
    fn random_numbers_are_random() { let v: std::collections::HashSet<String> = (0..200).map(|_| random_hex(12)).collect(); assert!(v.len() == 200 && v.iter().all(|x| x.len() == 24)); }
    /// A server that answers each request with whatever `say` returns for its first line.
    /// Reads all it is sent before it answers. Hanging up on something unread can cut the answer short too.
    fn pretend(say: fn(&str) -> (u16, &'static str)) -> String {
        use std::io::{BufRead, BufReader, Read}; let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); let at = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || for c in l.incoming() {
            let mut c = c.unwrap(); let mut r = BufReader::new(c.try_clone().unwrap()); let head: Vec<String> = r.by_ref().lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
            let sent = head.iter().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:")?.trim().parse().ok()).unwrap_or(0); let _ = r.read_exact(&mut vec![0; sent]);
            let (code, body) = say(head.first().map_or("", String::as_str)); let _ = write!(c, "HTTP/1.1 {code} x\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        });
        at
    }
    #[test]
    fn reads_the_history_navidrome_keeps() {
        let ask = |at: String, pass: &str| { let api = Api::new(Server { user: "me".into(), base: at.clone(), ..Default::default() }, String::new(), Default::default()); (api.keeps_history(), api.history(&at, pass)) };
        const PING: (u16, &str) = (200, r#"{"subsonic-response":{"status":"ok","version":"1.16.1","type":"navidrome"}}"#);
        let new = pretend(|l| if l.contains("/rest/ping") { PING } else if l.contains("/auth/login") { (200, r#"{"token":"t"}"#) } else if l.contains("_end=1 ") { (401, r#"{"error":"Not authenticated"}"#) } else if l.contains("/api/scrobble?_start=0&") { (200, r#"[{"id":1,"mediaFileId":"a","submissionTime":5},{"id":2,"mediaFileId":"b","submissionTime":9}]"#) } else { (404, "") });
        assert_eq!(ask(new, "x"), (Some(true), Ok(vec![("a".into(), 5), ("b".into(), 9)])));
        let shut = pretend(|l| if l.contains("/rest/ping") { PING } else { (401, r#"{"error":"Invalid username or password"}"#) }); assert_eq!(ask(shut, "x"), (Some(true), Err(WRONG.into())));
        // An older version has nothing there, and a program in between may not pass it on.
        // Nothing there gets to see the password.
        let old = pretend(|l| { assert!(!l.contains("/auth/login")); if l.contains("/rest/ping") { PING } else { (404, "") } }); let (here, r) = ask(old, "x"); assert_eq!(here, Some(false)); assert!(r.unwrap_err().contains("no play history"));
        assert_eq!(ask(pretend(|l| if l.contains("/rest/ping") { (200, r#"{"subsonic-response":{"status":"ok","type":"gonic"}}"#) } else { (404, "") }), "x").0, None);
    }
    #[test]
    fn reads_the_answer_behind_a_401() {
        const NO: &str = r#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":40,"message":"Missing authentication parameters"}}}"#;
        let login = |at: &str, user: &str| Api::login(at, user, "x", String::new(), Default::default()).map(|a| a.server.kind == Kind::Subsonic);
        let strict = pretend(|l| if l.contains("/rest/ping?u=friend&") { (200, r#"{"subsonic-response":{"status":"ok","version":"1.16.1"}}"#) } else if l.contains("/rest/") { (401, NO) } else { (404, "") });
        assert_eq!(login(&strict, "friend"), Ok(true)); assert_eq!(login(&strict, "stranger"), Err(WRONG.into()));
        assert_eq!(login(&pretend(|_| (401, "<html>")), "friend"), Err("Something in front of that server is keeping me out, such as a sign-in page.".into()));
        assert_eq!(login(&pretend(|_| (404, "")), "friend"), Err("Somebody answered there, but not like a music server. Is the address right?".into()));
        assert_eq!(login(&pretend(|_| (503, "")), "friend"), Err("Your server answered with error 503.".into()));
    }
    #[test]
    fn searching_only_lists() {
        // The first page is full of the library's own songs; what comes from elsewhere doesn't count, as it all comes at once.
        let at = pretend(|l| (200, if l.contains("/rest/stream") || l.contains("/rest/download") || l.contains("/rest/star") { panic!("{l}") } else if l.contains("songCount=2&") && l.contains("songOffset=0") {
            r#"{"subsonic-response":{"status":"ok","version":"1.16.1","searchResult3":{"song":[{"id":"1","title":"A"},{"id":"2","title":"B"},{"id":"ext-deezer-song-3","title":"C"}],"album":[{"id":"ext-deezer-album-1","name":"D"},{"id":"ext-deezer-album-2","name":"E"}],"artist":[{"id":"ext-deezer-artist-1","name":"F","albumCount":0,"coverArt":"ext-deezer-artist-1"}]}}}"#
        } else { r#"{"subsonic-response":{"status":"ok","version":"1.16.1","searchResult3":{}}}"# }));
        let a = Api::login(&at, "friend", "x", String::new(), Default::default()).unwrap(); let f = a.search("a b", 0, 2).unwrap(); assert_eq!((f.songs.len(), f.albums.len(), f.artists.len(), f.more), (3, 2, 1, [true, false, false])); assert_eq!(f.artists[0].cover, "ext-deezer-artist-1");
        let f = a.search("a b", 2, 2).unwrap(); assert!(f.songs.is_empty() && f.more == [false; 3]);
        assert!(outside("ext-deezer-song-3") && !["ext-", "ext-deezer", "ext--3", "1", "text-a-b"].iter().any(|i| outside(i)));
    }
    #[test]
    fn songs_filled_in_from_elsewhere_stay_on_their_album() {
        let at = pretend(|l| (200, if l.contains("/rest/getAlbum?") { r#"{"subsonic-response":{"status":"ok","version":"1.16.1","album":{"id":"a1","song":[{"id":"s1","title":"Have You Ever","album":"Americana","albumId":"a1"},{"id":"ext-deezer-song-7","title":"Staring at the Sun","album":"Americana","albumId":"ext-deezer-album-3"}]}}}"# } else { r#"{"subsonic-response":{"status":"ok","version":"1.16.1"}}"# }));
        let a = Api::login(&at, "friend", "x", String::new(), Default::default()).unwrap(); let songs = a.album_songs("a1").unwrap();
        assert!(songs.len() == 2 && songs.iter().all(|s| s.album_id == "a1"), "{songs:?}"); assert!(a.downloads_on_demand(&songs[1]), "still fetched from where it is");
    }
    /// NYCKEL_ADDRESS=music.example.com cargo test finds_a_real_server -- --ignored
    #[test] #[ignore]
    fn finds_a_real_server() { let a = std::env::var("NYCKEL_ADDRESS").expect("NYCKEL_ADDRESS"); Api::new(Server::default(), String::new(), Default::default()).probe(&format!("https://{a}")).map(|k| println!("{a}: {}", if k == Kind::Subsonic { "Subsonic" } else { "Jellyfin" })).unwrap() }
    #[test]
    fn songs_survive_saving() { let s = Song { id: "a".into(), title: "T".into(), secs: 12.5, rating: 4, starred: true, gain: -6.5, album_gain: -7.0, genre: "Jazz".into(), track: 3, live: "http://x".into(), ..Default::default() }; assert_eq!(*Song::from_json(&s.to_json()), s); }
}
