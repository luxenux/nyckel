//! The desktop's media controls: media keys, the lock screen, panel widgets, `playerctl`. On Linux that
//! is MPRIS over D-Bus. Other systems get an empty stand-in.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]
use crate::{app::Repeat, audio::Shared};
use crossbeam_channel::{Sender, unbounded};
use std::{path::PathBuf, sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}}};

/// Something the desktop asked for. `Lost` means the tray is gone, and with it the way back to a closed window.
#[derive(Clone, Debug)]
pub enum Ask { Raise, Lost, Quit, Play, Pause, Toggle, Stop, Next, Prev, Skip(f32), Goto(u64, f32), Volume(f32), Shuffle(bool), Loop(Repeat) }
/// What the desktop is told. `secs` is 0 for radio.
#[derive(Clone, Default, PartialEq)]
pub struct Now { pub uid: u64, pub title: String, pub artist: String, pub album: String, pub art: Option<PathBuf>, pub secs: f32, pub track: u32, pub playing: bool, pub shuffle: bool, pub repeat: Repeat, pub volume: f32, pub next: bool, pub prev: bool }
enum Tell { Now(Box<Now>), Jumped(f32) }

#[cfg(target_os = "linux")]
pub use linux::{DOOR, NAME};

pub struct Media { tx: Sender<Tell>, last: Now, door: Arc<AtomicBool> }
impl Media {
    pub fn start(ctx: egui::Context, sh: Arc<Shared>, ask: Sender<Ask>) -> Media {
        let (tx, told) = unbounded(); let door = Arc::<AtomicBool>::default();
        #[cfg(target_os = "linux")]
        std::thread::Builder::new().name("media".into()).spawn({ let door = door.clone(); move || if let Err(e) = linux::serve(ctx, sh, told, ask, door) { eprintln!("desktop media controls unavailable: {e}") } }).expect("spawn media thread");
        #[cfg(not(target_os = "linux"))]
        let _ = (ctx, sh, told, ask);
        Media { tx, last: Now { uid: u64::MAX, ..Default::default() }, door }
    }
    /// Whether starting Nyckel once more brings this one up.
    pub fn door(&self) -> bool { self.door.load(Relaxed) }
    pub fn update(&mut self, n: Now) { if n != self.last { self.last = n.clone(); let _ = self.tx.send(Tell::Now(Box::new(n))); } }
    pub fn jumped(&self, to: f32) { let _ = self.tx.send(Tell::Jumped(to)); }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crossbeam_channel::Receiver;
    use std::{collections::HashMap, sync::Mutex};
    use zbus::{blocking::connection::Builder, interface, object_server::SignalEmitter, zvariant::{ObjectPath, Value}};

    pub const NAME: &str = "org.mpris.MediaPlayer2.nyckel";
    /// Where a Nyckel that was just started asks for the one that is already open.
    pub const DOOR: &str = "/app/nyckel/window";
    const PATH: &str = "/org/mpris/MediaPlayer2";
    const NONE: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";
    #[derive(Clone)]
    struct Link { now: Arc<Mutex<Now>>, ask: Sender<Ask>, ctx: egui::Context, sh: Arc<Shared> }
    impl Link {
        fn ask(&self, a: Ask) { let _ = self.ask.send(a); self.ctx.request_repaint() }
        fn read<T>(&self, f: impl FnOnce(&Now) -> T) -> T { f(&self.now.lock().unwrap()) }
    }
    fn us(s: f32) -> i64 { (s.max(0.0) as f64 * 1e6) as i64 }
    fn path(uid: u64) -> String { if uid == 0 { NONE.into() } else { format!("/app/nyckel/track/{uid}") } }

    struct Root(Link);
    #[interface(name = "org.mpris.MediaPlayer2")]
    impl Root {
        fn raise(&self) { self.0.ask(Ask::Raise) }
        fn quit(&self) { self.0.ask(Ask::Quit) }
        #[zbus(property)] fn can_quit(&self) -> bool { true }
        #[zbus(property)] fn can_raise(&self) -> bool { true }
        #[zbus(property)] fn has_track_list(&self) -> bool { false }
        #[zbus(property)] fn identity(&self) -> &str { "Nyckel" }
        #[zbus(property)] fn desktop_entry(&self) -> &str { "nyckel" }
        #[zbus(property)] fn supported_uri_schemes(&self) -> Vec<String> { vec![] }
        #[zbus(property)] fn supported_mime_types(&self) -> Vec<String> { vec![] }
    }

    struct Door(Link);
    #[interface(name = "app.nyckel.Window")]
    impl Door {
        /// Brings up the window if it uses this settings folder. False if it doesn't.
        fn open(&self, home: String) -> bool { let ours = home == crate::store::config_dir().to_string_lossy(); if ours { self.0.ask(Ask::Raise) } ours }
    }

    struct Player(Link);
    #[interface(name = "org.mpris.MediaPlayer2.Player")]
    impl Player {
        fn play(&self) { self.0.ask(Ask::Play) }
        fn pause(&self) { self.0.ask(Ask::Pause) }
        fn play_pause(&self) { self.0.ask(Ask::Toggle) }
        fn stop(&self) { self.0.ask(Ask::Stop) }
        fn next(&self) { self.0.ask(Ask::Next) }
        fn previous(&self) { self.0.ask(Ask::Prev) }
        fn seek(&self, offset: i64) { self.0.ask(Ask::Skip((offset as f64 / 1e6) as f32)) }
        fn set_position(&self, track_id: ObjectPath<'_>, position: i64) { if let Some(u) = track_id.as_str().rsplit('/').next().and_then(|t| t.parse().ok()) { self.0.ask(Ask::Goto(u, (position as f64 / 1e6) as f32)) } }
        fn open_uri(&self, _uri: String) -> zbus::fdo::Result<()> { Err(zbus::fdo::Error::NotSupported("Nyckel only plays from its own library".into())) }
        #[zbus(signal)] async fn seeked(e: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;

        #[zbus(property)] fn playback_status(&self) -> String { self.0.read(|n| if n.uid == 0 { "Stopped" } else if n.playing { "Playing" } else { "Paused" }.into()) }
        #[zbus(property)] fn loop_status(&self) -> String { self.0.read(|n| match n.repeat { Repeat::Off => "None", Repeat::All => "Playlist", Repeat::One => "Track" }.into()) }
        #[zbus(property)] fn set_loop_status(&self, v: String) { self.0.ask(Ask::Loop(match v.as_str() { "Track" => Repeat::One, "Playlist" => Repeat::All, _ => Repeat::Off })) }
        #[zbus(property)] fn shuffle(&self) -> bool { self.0.read(|n| n.shuffle) }
        #[zbus(property)] fn set_shuffle(&self, v: bool) { self.0.ask(Ask::Shuffle(v)) }
        #[zbus(property)] fn volume(&self) -> f64 { self.0.read(|n| n.volume as f64) }
        #[zbus(property)] fn set_volume(&self, v: f64) { self.0.ask(Ask::Volume(v.clamp(0.0, 1.0) as f32)) }
        #[zbus(property(emits_changed_signal = "false"))] fn position(&self) -> i64 { us(self.0.sh.pos()) }
        #[zbus(property)] fn rate(&self) -> f64 { 1.0 }
        #[zbus(property)] fn set_rate(&self, _v: f64) {}
        #[zbus(property)] fn minimum_rate(&self) -> f64 { 1.0 }
        #[zbus(property)] fn maximum_rate(&self) -> f64 { 1.0 }
        #[zbus(property)] fn can_go_next(&self) -> bool { self.0.read(|n| n.next) }
        #[zbus(property)] fn can_go_previous(&self) -> bool { self.0.read(|n| n.prev) }
        #[zbus(property)] fn can_play(&self) -> bool { self.0.read(|n| n.uid > 0) }
        #[zbus(property)] fn can_pause(&self) -> bool { self.0.read(|n| n.uid > 0) }
        #[zbus(property)] fn can_seek(&self) -> bool { self.0.read(|n| n.secs > 0.0) }
        #[zbus(property(emits_changed_signal = "const"))] fn can_control(&self) -> bool { true }
        /// Never carries a server address: those hold the sign-in. Art is the cached file on disk.
        #[zbus(property)]
        fn metadata(&self) -> HashMap<String, Value<'static>> {
            self.0.read(|n| {
                let mut m = HashMap::from([("mpris:trackid".to_owned(), Value::from(ObjectPath::try_from(path(n.uid)).unwrap()))]); if n.uid == 0 { return m }
                m.insert("xesam:title".into(), n.title.clone().into()); if !n.artist.is_empty() { m.insert("xesam:artist".into(), vec![n.artist.clone()].into()); } if !n.album.is_empty() { m.insert("xesam:album".into(), n.album.clone().into()); }
                if n.secs > 0.0 { m.insert("mpris:length".into(), us(n.secs).into()); } if n.track > 0 { m.insert("xesam:trackNumber".into(), (n.track as i32).into()); } if let Some(a) = &n.art { m.insert("mpris:artUrl".into(), format!("file://{}", a.to_string_lossy().split('/').map(crate::api::enc).collect::<Vec<_>>().join("/")).into()); } m
            })
        }
    }

    pub fn serve(ctx: egui::Context, sh: Arc<Shared>, rx: Receiver<Tell>, ask: Sender<Ask>, door: Arc<AtomicBool>) -> zbus::Result<()> {
        let link = Link { now: Default::default(), ask, ctx, sh }; let name = NAME.to_owned(); let make = |n: String| Builder::session()?.serve_at(PATH, Root(link.clone()))?.serve_at(PATH, Player(link.clone()))?.serve_at(DOOR, Door(link.clone()))?.name(n)?.build();
        // A second window takes the numbered name the specification sets aside for that.
        let conn = match make(name.clone()).inspect(|_| door.store(true, Relaxed)) { Err(zbus::Error::NameTaken) => make(format!("{name}.instance{}", std::process::id())), r => r }?;
        let p = conn.object_server().interface::<_, Player>(PATH)?; let e = p.signal_emitter();
        for t in rx {
            let n = match t { Tell::Jumped(s) => { zbus::block_on(Player::seeked(e, us(s)))?; continue } Tell::Now(n) => *n }; let o = std::mem::replace(&mut *link.now.lock().unwrap(), n.clone()); let i = p.get();
            zbus::block_on(async {
                if (o.uid, &o.title, &o.artist, &o.album, &o.art) != (n.uid, &n.title, &n.artist, &n.album, &n.art) || o.secs != n.secs { i.metadata_changed(e).await? } if (o.uid == 0, o.playing) != (n.uid == 0, n.playing) { i.playback_status_changed(e).await? }
                if (o.uid == 0) != (n.uid == 0) { i.can_play_changed(e).await?; i.can_pause_changed(e).await? } if (o.secs > 0.0) != (n.secs > 0.0) { i.can_seek_changed(e).await? } if o.next != n.next { i.can_go_next_changed(e).await? } if o.prev != n.prev { i.can_go_previous_changed(e).await? }
                if o.shuffle != n.shuffle { i.shuffle_changed(e).await? } if o.repeat != n.repeat { i.loop_status_changed(e).await? } if o.volume != n.volume { i.volume_changed(e).await? } zbus::Result::Ok(())
            })?;
        }
        Ok(())
    }
}
