//! Settings and the last queue, on disk. Passwords are never written: Subsonic servers get a salted
//! token, Jellyfin a session key.
use crate::{api::{Kind, Song, random_hex}, eq::{Gains, MOST, N}};
use serde_json::{Value, json};
use std::{fs, io::Write, path::{Path, PathBuf}, sync::Arc};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone { System, Light, Dark }
/// Whether loudness is evened out song by song, album by album, or not at all.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Level { Off, Song, Album }
/// `direct` is where Navidrome itself answers, when a program such as Octo-Fiesta sits in between and that had to be asked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Server { pub kind: Kind, pub base: String, pub user: String, pub token: String, pub salt: String, pub uid: String, pub direct: String }
impl Server {
    pub fn host(&self) -> &str { self.base.split("://").last().unwrap_or("") }
    /// A short name for this account's own files.
    pub fn key(&self) -> String { use md5::{Digest, Md5}; Md5::digest(format!("{}|{}", self.base, self.user).as_bytes()).iter().take(6).map(|b| format!("{b:02x}")).collect() }
}
/// `listed` keeps an AppImage in the app launcher. `tray` keeps Nyckel running when its window is closed, `linger` does so on a desktop that has no tray, and `hinted` is whether it has said so. `lock` puts a player on a Mac's lock screen. `fresh` looks for new versions; `seen` is the version that ran last. `diary` notes what was played and when, and `past` is the last year whose invitation to look back was put away. `octo` means there is no need to suggest Octo-Fiesta any more. `discord` shows what is playing on one's Discord profile. `dj` adds songs when the queue runs out. `direct` lets people on other servers listen along, and `lag` is how late the speakers are, in seconds. `eq` is what the equalizer is set to; `own` is the last curve made by hand, kept while a ready-made one is on.
#[derive(Clone)]
pub struct Config { pub servers: Vec<Server>, pub active: usize, pub device: String, pub tone: Tone, pub reduce: bool, pub volume: f32, pub zoom: f32, pub fade: f32, pub level: Level, pub kbps: u32, pub online: bool, pub gloss: bool, pub nudge: f32, pub eq_on: bool, pub eq: Gains, pub own: Gains, pub listed: bool, pub tray: bool, pub linger: bool, pub lock: bool, pub hinted: bool, pub fresh: bool, pub seen: String, pub diary: bool, pub past: i32, pub clips: bool, pub octo: bool, pub discord: bool, pub dj: bool, pub direct: bool, pub lag: f32 }
impl Default for Config { fn default() -> Self { Self { servers: vec![], active: 0, device: random_hex(16), tone: Tone::System, reduce: false, volume: 0.8, zoom: 190.0, fade: 0.0, level: Level::Album, kbps: 0, online: false, gloss: true, nudge: 0.0, eq_on: false, eq: [0.0; N], own: [0.0; N], listed: true, tray: true, linger: false, lock: true, hinted: false, fresh: true, seen: crate::update::VERSION.into(), diary: true, past: 0, clips: true, octo: false, discord: false, dj: true, direct: true, lag: 0.0 } } }

/// A folder of ours: the one asked for in `ours`, or inside the system's own place for such things. `sys` names that place, `home` is where it normally is.
fn base(ours: &str, sys: &str, home: &str, name: &str) -> PathBuf {
    if let Some(p) = std::env::var_os(ours) { return p.into() }
    std::env::var_os(sys).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").or(std::env::var_os("USERPROFILE")).unwrap_or_default()).join(home)).join(name)
}
#[cfg(windows)]
mod place { pub const CONFIG: [&str; 3] = ["APPDATA", "AppData/Roaming", "Nyckel"]; pub const CACHE: [&str; 3] = ["LOCALAPPDATA", "AppData/Local", "Nyckel/Cache"]; }
#[cfg(target_os = "macos")]
mod place { pub const CONFIG: [&str; 3] = ["XDG_CONFIG_HOME", "Library/Application Support", "Nyckel"]; pub const CACHE: [&str; 3] = ["XDG_CACHE_HOME", "Library/Caches", "Nyckel"]; }
#[cfg(not(any(windows, target_os = "macos")))]
mod place { pub const CONFIG: [&str; 3] = ["XDG_CONFIG_HOME", ".config", "nyckel"]; pub const CACHE: [&str; 3] = ["XDG_CACHE_HOME", ".cache", "nyckel"]; }
pub fn config_dir() -> PathBuf { let [a, b, c] = place::CONFIG; base("NYCKEL_CONFIG_DIR", a, b, c) }
pub fn cache_dir() -> PathBuf { let [a, b, c] = place::CACHE; base("NYCKEL_CACHE_DIR", a, b, c) }
pub fn cover_path(key: &str, id: &str, size: u32) -> PathBuf { let safe: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect(); cache_dir().join("covers").join(key).join(format!("{safe}-{size}")) }
/// Where downloads go: the desktop's own Downloads folder, in a folder of ours.
pub fn downloads() -> PathBuf {
    if let Some(p) = std::env::var_os("NYCKEL_DOWNLOAD_DIR") { return p.into() } let home = PathBuf::from(std::env::var_os("HOME").or(std::env::var_os("USERPROFILE")).unwrap_or_default());
    let conf = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config")).join("user-dirs.dirs"); let named = fs::read_to_string(conf).ok().and_then(|t| t.lines().find_map(|l| l.trim().strip_prefix("XDG_DOWNLOAD_DIR=").map(|v| v.trim_matches('"').replace("$HOME", &home.to_string_lossy()))));
    named.map(PathBuf::from).unwrap_or_else(|| home.join("Downloads")).join("Nyckel")
}
/// Replaces a file in one step, readable by its owner only.
pub fn write(path: &Path, v: &Value) {
    let tmp = path.with_extension("new"); if let Some(d) = path.parent() { let _ = fs::create_dir_all(d); }
    let mut o = fs::OpenOptions::new(); o.write(true).create(true).truncate(true);
    #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; o.mode(0o600); }
    if o.open(&tmp).and_then(|mut f| f.write_all(serde_json::to_string_pretty(v).unwrap().as_bytes())).is_ok() { let _ = fs::rename(&tmp, path); }
}
pub fn read(path: &Path) -> Option<Value> { serde_json::from_slice(&fs::read(path).ok()?).ok() }

fn gains(v: &Value) -> Gains { std::array::from_fn(|i| v[i].as_f64().map_or(0.0, |x| x as f32).clamp(-MOST, MOST)) }

impl Config {
    pub fn load() -> Config {
        let d = Config::default(); let Some(v) = read(&config_dir().join("config.json")) else { return d }; let f = |k: &str, or: f32| v[k].as_f64().map_or(or, |x| x as f32);
        let servers: Vec<Server> = v["servers"].as_array().into_iter().flatten().map(|v| { let s = |k: &str| v[k].as_str().unwrap_or_default().to_owned(); Server { kind: if v["kind"] == "jellyfin" { Kind::Jellyfin } else { Kind::Subsonic }, base: s("base"), user: s("user"), token: s("token"), salt: s("salt"), uid: s("uid"), direct: s("direct") } }).filter(|s| !s.base.is_empty()).collect();
        Config {
            active: (v["active"].as_u64().unwrap_or(0) as usize).min(servers.len().saturating_sub(1)), servers, device: v["device"].as_str().filter(|s| s.len() >= 16).map_or(d.device, str::to_owned), tone: match v["tone"].as_str() { Some("light") => Tone::Light, Some("dark") => Tone::Dark, _ => Tone::System }, reduce: v["reduce_motion"] == true,
            volume: f("volume", d.volume).clamp(0.0, 1.0), zoom: f("zoom", d.zoom).clamp(120.0, 300.0), fade: f("crossfade", 0.0).clamp(0.0, 12.0), level: match v["level"].as_str() { Some("off") => Level::Off, Some("song") => Level::Song, _ => Level::Album }, kbps: v["kbps"].as_u64().unwrap_or(0) as u32, online: v["online_lyrics"] == true, gloss: v["lyrics_translation"] != false, nudge: f("lyrics_offset", 0.0).clamp(-3.0, 3.0), eq_on: v["equalizer"]["on"] == true, eq: gains(&v["equalizer"]["bands"]), own: gains(&v["equalizer"]["own"]), listed: v["app_launcher"] != false, tray: v["close_to_tray"] != false, linger: v["keep_playing"] == true, lock: v["lock_screen"] != false, hinted: v["tray_hint"] == true, fresh: v["updates"] != false, seen: v["version"].as_str().unwrap_or_default().into(), diary: v["listening_notes"] != false, past: v["year_put_away"].as_i64().unwrap_or(0) as i32, clips: v["year_music"] != false, octo: v["octo_fiesta"] == true, discord: v["discord"] == true, dj: v["smart_dj"] != false, direct: v["direct_connections"] != false, lag: f("speaker_delay", 0.0).clamp(-0.5, 0.5),
        }
    }
    pub fn save(&self) {
        let servers: Vec<Value> = self.servers.iter().map(|s| json!({ "kind": if s.kind == Kind::Jellyfin { "jellyfin" } else { "subsonic" }, "base": s.base, "user": s.user, "token": s.token, "salt": s.salt, "uid": s.uid, "direct": s.direct })).collect();
        write(&config_dir().join("config.json"), &json!({ "servers": servers, "active": self.active, "device": self.device, "tone": match self.tone { Tone::System => "system", Tone::Light => "light", Tone::Dark => "dark" }, "reduce_motion": self.reduce, "volume": self.volume, "zoom": self.zoom, "crossfade": self.fade, "level": match self.level { Level::Off => "off", Level::Song => "song", Level::Album => "album" }, "kbps": self.kbps, "online_lyrics": self.online, "lyrics_translation": self.gloss, "lyrics_offset": self.nudge, "equalizer": { "on": self.eq_on, "bands": self.eq, "own": self.own }, "app_launcher": self.listed, "close_to_tray": self.tray, "keep_playing": self.linger, "lock_screen": self.lock, "tray_hint": self.hinted, "updates": self.fresh, "version": self.seen, "listening_notes": self.diary, "year_put_away": self.past, "year_music": self.clips, "octo_fiesta": self.octo, "discord": self.discord, "smart_dj": self.dj, "direct_connections": self.direct, "speaker_delay": self.lag }));
    }
    pub fn server(&self) -> Option<&Server> { self.servers.get(self.active) }
    /// Adds an account, or refreshes it if it is already known, and makes it the current one.
    pub fn adopt(&mut self, s: Server) { let i = self.servers.iter().position(|x| x.base == s.base && x.user == s.user); self.active = match i { Some(i) => { let direct = std::mem::take(&mut self.servers[i].direct); self.servers[i] = Server { direct, ..s }; i } None => { self.servers.push(s); self.servers.len() - 1 } }; self.save() }
}

/// The queue as it was left, so the next launch picks up where this one stopped.
#[derive(Default)]
pub struct Session { pub songs: Vec<Arc<Song>>, pub at: usize, pub pos: f32 }
/// Longer queues are saved around the current song only.
const KEEP: usize = 1000;
impl Session {
    pub fn load(key: &str) -> Session { let Some(v) = read(&config_dir().join(format!("queue-{key}.json"))) else { return Session::default() }; let songs: Vec<_> = v["songs"].as_array().into_iter().flatten().map(Song::from_json).filter(|s| !s.id.is_empty()).collect(); Session { at: (v["at"].as_u64().unwrap_or(0) as usize).min(songs.len().saturating_sub(1)), songs, pos: v["pos"].as_f64().unwrap_or(0.0) as f32 } }
    pub fn save(key: &str, songs: &[Arc<Song>], at: usize, pos: f32) { let from = at.saturating_sub(KEEP / 4); let part: Vec<Value> = songs.iter().skip(from).take(KEEP).map(|s| s.to_json()).collect(); write(&config_dir().join(format!("queue-{key}.json")), &json!({ "songs": part, "at": at - from.min(at), "pos": pos })) }
}
