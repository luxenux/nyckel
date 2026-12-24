//! The desktop's media controls: media keys, the lock screen, panel widgets, `playerctl`. On Linux that
//! is MPRIS over D-Bus, on Windows its media controls and on a Mac Now Playing. Other systems get an empty stand-in.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]
use crate::{app::Repeat, audio::Shared};
use crossbeam_channel::{Receiver, Sender, unbounded};
use std::{path::PathBuf, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}}};

/// Something the desktop asked for. `Lost` means the tray is gone, and with it the way back to a closed window.
#[derive(Clone, Debug)]
pub enum Ask { Raise, Lost, Quit, Play, Pause, Toggle, Stop, Next, Prev, Skip(f32), Goto(u64, f32), Volume(f32), Shuffle(bool), Loop(Repeat) }
/// What the desktop is told. `secs` is 0 for radio.
#[derive(Clone, Default, PartialEq)]
pub struct Now { pub uid: u64, pub title: String, pub artist: String, pub album: String, pub art: Option<PathBuf>, pub secs: f32, pub track: u32, pub playing: bool, pub shuffle: bool, pub repeat: Repeat, pub volume: f32, pub next: bool, pub prev: bool }
enum Tell { Now(Box<Now>), Jumped(f32) }
/// What the desktop's side holds on to.
#[derive(Clone)]
struct Link { now: Arc<Mutex<Now>>, ask: Sender<Ask>, ctx: egui::Context, sh: Arc<Shared> }
impl Link {
    fn ask(&self, a: Ask) { let _ = self.ask.send(a); self.ctx.request_repaint() }
    fn read<T>(&self, f: impl FnOnce(&Now) -> T) -> T { f(&self.now.lock().unwrap()) }
}

#[cfg(target_os = "linux")]
pub use linux::{DOOR, NAME};

pub struct Media { tx: Sender<Tell>, last: Now, door: Arc<AtomicBool> }
impl Media {
    pub fn start(cc: &eframe::CreationContext<'_>, sh: Arc<Shared>, ask: Sender<Ask>) -> Media {
        let (tx, told) = unbounded(); let door = Arc::<AtomicBool>::default(); let link = Link { now: Default::default(), ask, ctx: cc.egui_ctx.clone(), sh };
        #[cfg(target_os = "linux")] let run = { let door = door.clone(); move || linux::serve(link, told, door) };
        #[cfg(windows)] let run = { let window = system::window(cc); move || system::serve(window, link, told) };
        #[cfg(target_os = "macos")] let run = move || system::serve(link, told);
        #[cfg(any(target_os = "linux", windows, target_os = "macos"))]
        std::thread::Builder::new().name("media".into()).spawn(move || if let Err(e) = run() { eprintln!("desktop media controls unavailable: {e}") }).expect("spawn media thread");
        #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
        let _ = (link, told);
        Media { tx, last: Now { uid: u64::MAX, ..Default::default() }, door }
    }
    /// Whether starting Nyckel once more brings this one up.
    pub fn door(&self) -> bool { self.door.load(Relaxed) }
    pub fn update(&mut self, n: Now) { if n != self.last { self.last = n.clone(); let _ = self.tx.send(Tell::Now(Box::new(n))); } }
    pub fn jumped(&self, to: f32) { let _ = self.tx.send(Tell::Jumped(to)); }
}

/// Keeps up with the music for the systems that don't ask where a song is, but have to be told. `say` gets what was
/// there, what is there now and where the song is.
#[cfg(any(windows, target_os = "macos", test))]
fn follow(link: &Link, rx: Receiver<Tell>, mut say: impl FnMut(&Now, &Now, f32)) {
    use crossbeam_channel::RecvTimeoutError::{Disconnected, Timeout}; use std::time::Duration; let mut soon = false;
    loop {
        // They count on by themselves, so saying it again now and then is enough. Right after a change, it may still be loading.
        let old = link.read(Now::clone); let t = if old.playing && (soon || old.secs > 0.0) { rx.recv_timeout(Duration::from_secs(if soon { 1 } else { 5 })) } else { rx.recv().map_err(|_| Disconnected) };
        soon = t.is_ok() || link.sh.buffering.load(Relaxed);
        match t { Ok(Tell::Now(n)) => { *link.now.lock().unwrap() = (*n).clone(); say(&old, &n, link.sh.pos()) } Ok(Tell::Jumped(to)) => say(&old, &old, to), Err(Timeout) => say(&old, &old, link.sh.pos()), Err(Disconnected) => return }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::collections::HashMap;
    use zbus::{blocking::connection::Builder, interface, object_server::SignalEmitter, zvariant::{ObjectPath, Value}};

    pub const NAME: &str = "org.mpris.MediaPlayer2.nyckel";
    /// Where a Nyckel that was just started asks for the one that is already open.
    pub const DOOR: &str = "/app/nyckel/window";
    const PATH: &str = "/org/mpris/MediaPlayer2";
    const NONE: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";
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

    pub fn serve(link: Link, rx: Receiver<Tell>, door: Arc<AtomicBool>) -> zbus::Result<()> {
        let name = NAME.to_owned(); let make = |n: String| Builder::session()?.serve_at(PATH, Root(link.clone()))?.serve_at(PATH, Player(link.clone()))?.serve_at(DOOR, Door(link.clone()))?.name(n)?.build();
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

#[cfg(windows)]
mod system {
    use super::*;
    use std::path::Path;
    use windows::{Foundation::{TimeSpan, TypedEventHandler}, Media::{AutoRepeatModeChangeRequestedEventArgs, MediaPlaybackAutoRepeatMode as Again, MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs, ShuffleEnabledChangeRequestedEventArgs, SystemMediaTransportControls as Controls, SystemMediaTransportControlsButton as Button, SystemMediaTransportControlsButtonPressedEventArgs, SystemMediaTransportControlsTimelineProperties}, Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference}, Win32::{Foundation::HWND, System::WinRT::ISystemMediaTransportControlsInterop}, core::{HSTRING, Ref, Result, factory}};

    /// Windows gives every window its own controls.
    pub fn window(cc: &eframe::CreationContext<'_>) -> isize { use raw_window_handle::{HasWindowHandle, RawWindowHandle}; match cc.window_handle().map(|h| h.as_raw()) { Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(), _ => 0 } }
    fn span(s: f32) -> TimeSpan { TimeSpan { Duration: (s.max(0.0) as f64 * 1e7) as i64 } }
    fn picture(at: &Path) -> Result<RandomAccessStreamReference> {
        // Not every Windows can read WebP, which is what some servers send.
        let mut b = std::fs::read(at)?; if image::guess_format(&b).is_ok_and(|f| f == image::ImageFormat::WebP) && let Ok(i) = image::load_from_memory(&b) { let mut c = std::io::Cursor::new(vec![]); if i.write_to(&mut c, image::ImageFormat::Png).is_ok() { b = c.into_inner() } }
        let s = InMemoryRandomAccessStream::new()?; let w = DataWriter::CreateDataWriter(&s)?; w.WriteBytes(&b)?; w.StoreAsync()?.join()?; w.DetachStream()?; s.Seek(0)?; RandomAccessStreamReference::CreateFromStream(&s)
    }

    pub fn serve(window: isize, link: Link, rx: Receiver<Tell>) -> Result<()> {
        // SAFETY: the window is ours, and it is there until Nyckel closes.
        let c: Controls = unsafe { factory::<Controls, ISystemMediaTransportControlsInterop>()?.GetForWindow(HWND(window as _))? };
        for on in [Controls::SetIsPlayEnabled, Controls::SetIsPauseEnabled, Controls::SetIsStopEnabled] { on(&c, true)? }
        let l = link.clone(); c.ButtonPressed(&TypedEventHandler::new(move |_: Ref<Controls>, e: Ref<SystemMediaTransportControlsButtonPressedEventArgs>| { l.ask(match e.ok()?.Button()? { Button::Play => Ask::Play, Button::Pause => Ask::Pause, Button::Stop => Ask::Stop, Button::Next => Ask::Next, Button::Previous => Ask::Prev, _ => return Ok(()) }); Ok(()) }))?;
        let l = link.clone(); c.PlaybackPositionChangeRequested(&TypedEventHandler::new(move |_: Ref<Controls>, e: Ref<PlaybackPositionChangeRequestedEventArgs>| { let to = e.ok()?.RequestedPlaybackPosition()?.Duration; l.ask(Ask::Goto(l.read(|n| n.uid), (to as f64 / 1e7) as f32)); Ok(()) }))?;
        let l = link.clone(); c.ShuffleEnabledChangeRequested(&TypedEventHandler::new(move |_: Ref<Controls>, e: Ref<ShuffleEnabledChangeRequestedEventArgs>| { l.ask(Ask::Shuffle(e.ok()?.RequestedShuffleEnabled()?)); Ok(()) }))?;
        let l = link.clone(); c.AutoRepeatModeChangeRequested(&TypedEventHandler::new(move |_: Ref<Controls>, e: Ref<AutoRepeatModeChangeRequestedEventArgs>| { l.ask(Ask::Loop(match e.ok()?.RequestedAutoRepeatMode()? { Again::Track => Repeat::One, Again::List => Repeat::All, _ => Repeat::Off })); Ok(()) }))?;
        follow(&link, rx, |o, n, at| if let Err(e) = tell(&c, o, n, at) { eprintln!("desktop media controls: {e}") }); Ok(())
    }
    fn tell(c: &Controls, o: &Now, n: &Now, at: f32) -> Result<()> {
        if o != n {
            let d = c.DisplayUpdater()?; c.SetIsEnabled(n.uid > 0)?; if n.uid == 0 { d.ClearAll()?; d.Update()?; return c.SetPlaybackStatus(MediaPlaybackStatus::Closed) }
            if (o.uid, &o.title, &o.artist, &o.album, &o.art) != (n.uid, &n.title, &n.artist, &n.album, &n.art) {
                // Starts from nothing, or a song without a cover would keep the one before it.
                d.ClearAll()?; d.SetType(MediaPlaybackType::Music)?; let m = d.MusicProperties()?; m.SetTitle(&HSTRING::from(&n.title))?; m.SetArtist(&HSTRING::from(&n.artist))?; m.SetAlbumTitle(&HSTRING::from(&n.album))?; m.SetTrackNumber(n.track)?;
                if let Some(p) = n.art.as_deref().and_then(|a| picture(a).ok()) { d.SetThumbnail(&p)? } d.Update()?
            }
            c.SetIsNextEnabled(n.next)?; c.SetIsPreviousEnabled(n.prev)?; c.SetPlaybackStatus(if n.playing { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused })?;
            c.SetShuffleEnabled(n.shuffle)?; c.SetAutoRepeatMode(match n.repeat { Repeat::Off => Again::None, Repeat::All => Again::List, Repeat::One => Again::Track })?
        }
        let t = SystemMediaTransportControlsTimelineProperties::new()?; t.SetEndTime(span(n.secs))?; t.SetMaxSeekTime(span(n.secs))?; t.SetPosition(span(at.min(n.secs)))?; c.UpdateTimelineProperties(&t)
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use block2::RcBlock;
    use objc2::{AnyThread, rc::{Retained, autoreleasepool}, runtime::AnyObject};
    use objc2_app_kit::NSImage;
    use objc2_foundation::{NSData, NSMutableDictionary, NSNumber, NSSize, NSString};
    use objc2_media_player::*;
    use std::{convert::Infallible, io::Cursor, path::Path, ptr::NonNull};

    /// A cover stays packed until the Mac asks to see it, and goes when the song does.
    fn picture(at: &Path) -> Option<Retained<MPMediaItemArtwork>> {
        let data = std::fs::read(at).ok()?; let (w, h) = image::ImageReader::new(Cursor::new(&data)).with_guessed_format().ok()?.into_dimensions().ok()?;
        let show = RcBlock::new(move |_: NSSize| { let i = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&data)).unwrap_or_else(NSImage::new); NonNull::new(Retained::autorelease_ptr(i)).expect("an image") });
        // SAFETY: `show` always gives an image, and the Mac holds on to it for as long as it needs it.
        Some(unsafe { MPMediaItemArtwork::initWithBoundsSize_requestHandler(MPMediaItemArtwork::alloc(), NSSize::new(w.into(), h.into()), &show) })
    }
    /// Has a button of the Mac ask for something.
    fn hear(link: &Link, c: &MPRemoteCommand, what: impl Fn(&Link, &MPRemoteCommandEvent) -> Option<Ask> + 'static) {
        let l = link.clone(); let go = RcBlock::new(move |e: NonNull<MPRemoteCommandEvent>| match what(&l, unsafe { e.as_ref() }) { Some(a) => { l.ask(a); MPRemoteCommandHandlerStatus::Success } None => MPRemoteCommandHandlerStatus::CommandFailed });
        // SAFETY: the event is there for as long as the call lasts. The Mac keeps the block, and may call it from its main thread.
        unsafe { c.setEnabled(true); c.addTargetWithHandler(&go); }
    }

    pub fn serve(link: Link, rx: Receiver<Tell>) -> Result<(), Infallible> {
        // SAFETY: everything gets the kinds of values Apple's documentation asks for. These two can be used from any thread.
        let (c, info) = autoreleasepool(|_| unsafe {
            let c = MPRemoteCommandCenter::sharedCommandCenter(); let plain = |c: &MPRemoteCommand, a: Ask| hear(&link, c, move |_, _| Some(a.clone()));
            plain(&c.playCommand(), Ask::Play); plain(&c.pauseCommand(), Ask::Pause); plain(&c.togglePlayPauseCommand(), Ask::Toggle); plain(&c.stopCommand(), Ask::Stop); plain(&c.nextTrackCommand(), Ask::Next); plain(&c.previousTrackCommand(), Ask::Prev);
            hear(&link, &c.changePlaybackPositionCommand(), |l, e| e.downcast_ref::<MPChangePlaybackPositionCommandEvent>().map(|e| Ask::Goto(l.read(|n| n.uid), e.positionTime() as f32)));
            hear(&link, &c.changeShuffleModeCommand(), |_, e| e.downcast_ref::<MPChangeShuffleModeCommandEvent>().map(|e| Ask::Shuffle(e.shuffleType() != MPShuffleType::Off)));
            hear(&link, &c.changeRepeatModeCommand(), |_, e| e.downcast_ref::<MPChangeRepeatModeCommandEvent>().map(|e| Ask::Loop(match e.repeatType() { MPRepeatType::One => Repeat::One, MPRepeatType::All => Repeat::All, _ => Repeat::Off })));
            (c, MPNowPlayingInfoCenter::defaultCenter())
        });
        let mut art = None;
        follow(&link, rx, |o, n, at| autoreleasepool(|_| unsafe {
            if n.uid == 0 { art = None; info.setNowPlayingInfo(None); return info.setPlaybackState(MPNowPlayingPlaybackState::Stopped) }
            if o.art != n.art { art = n.art.as_deref().and_then(picture) }
            let d = NSMutableDictionary::<NSString, AnyObject>::new(); let text = |k: &NSString, v: &str| if !v.is_empty() { d.insert(k, &*NSString::from_str(v)) }; let number = |k: &NSString, v: f64| d.insert(k, &*NSNumber::new_f64(v));
            text(MPMediaItemPropertyTitle, &n.title); text(MPMediaItemPropertyArtist, &n.artist); text(MPMediaItemPropertyAlbumTitle, &n.album); if let Some(a) = &art { d.insert(MPMediaItemPropertyArtwork, a) }
            if n.secs > 0.0 { number(MPMediaItemPropertyPlaybackDuration, n.secs.into()); number(MPNowPlayingInfoPropertyElapsedPlaybackTime, at.clamp(0.0, n.secs).into()) } else { d.insert(MPNowPlayingInfoPropertyIsLiveStream, &*NSNumber::new_bool(true)) }
            // A song that is still loading stands still.
            number(MPNowPlayingInfoPropertyPlaybackRate, if n.playing && !link.sh.buffering.load(Relaxed) { 1.0 } else { 0.0 }); info.setNowPlayingInfo(Some(&d));
            if o != n {
                info.setPlaybackState(if n.playing { MPNowPlayingPlaybackState::Playing } else { MPNowPlayingPlaybackState::Paused }); c.nextTrackCommand().setEnabled(n.next); c.previousTrackCommand().setEnabled(n.prev); c.changePlaybackPositionCommand().setEnabled(n.secs > 0.0);
                c.changeShuffleModeCommand().setCurrentShuffleType(if n.shuffle { MPShuffleType::Items } else { MPShuffleType::Off }); c.changeRepeatModeCommand().setCurrentRepeatType(match n.repeat { Repeat::Off => MPRepeatType::Off, Repeat::All => MPRepeatType::All, Repeat::One => MPRepeatType::One })
            }
        }));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_where_a_song_is() {
        let sh = Shared::new(); let link = Link { now: Default::default(), ask: unbounded().0, ctx: Default::default(), sh: sh.clone() }; let (tx, rx) = unbounded(); let _ = tx.send(Tell::Now(Box::new(Now { uid: 7, playing: true, secs: 100.0, ..Default::default() })));
        let (mut tx, mut said) = (Some(tx), vec![]);
        follow(&link, rx, |o, n, at| {
            said.push((o.uid, n.uid, at));
            match said.len() { 1 => sh.park(1.5), 2 => { let _ = tx.as_ref().unwrap().send(Tell::Jumped(40.0)); } _ => tx = None }
        });
        assert_eq!(said, [(0, 7, 0.0), (7, 7, 1.5), (7, 7, 40.0)], "the new song, once more when it has loaded, and the jump");
    }
}
