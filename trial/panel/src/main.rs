#![allow(dead_code)]
#[path = "../../../src/color.rs"] mod color;
#[path = "../../../src/motion.rs"] mod motion;
mod panel;
mod widgets { pub const RUBIK: &[u8] = include_bytes!("../../../assets/Rubik.ttf"); pub fn time(s: f32) -> String { let s = s.max(0.0) as u32; format!("{}:{:02}", s / 60, s % 60) } }
mod audio { pub struct Shared(pub f32); impl Shared { pub fn pos(&self) -> f32 { self.0 } } }
mod app { #[derive(Clone, Copy, PartialEq, Default, Debug)] pub enum Repeat { #[default] Off, All, One } }
mod covers { pub fn colours(f: &std::path::Path) -> Option<crate::color::Palette> { let i = image::open(f).ok()?.thumbnail_exact(128, 128).into_rgba8(); Some(crate::color::Palette::extract(&i, 128, 128)) } }
mod media {
    use crate::app::Repeat;
    #[derive(Clone, Debug)] pub enum Ask { Raise, Quit, Toggle, Next, Prev, Skip(f32), Goto(u64, f32), Shuffle(bool), Loop(Repeat) }
    #[derive(Clone, Default, PartialEq)] pub struct Now { pub uid: u64, pub title: String, pub artist: String, pub album: String, pub art: Option<std::path::PathBuf>, pub secs: f32, pub track: u32, pub playing: bool, pub shuffle: bool, pub repeat: Repeat, pub volume: f32, pub next: bool, pub prev: bool }
}
use media::Now; use std::sync::Arc;
fn main() {
    let m = objc2::MainThreadMarker::new().unwrap(); let _app = objc2_app_kit::NSApplication::sharedApplication(m); let (tx, _rx) = crossbeam_channel::unbounded(); let p = panel::Player::new(m, egui::Context::default(), tx, Arc::new(audio::Shared(0.0)), false);
    let wave: Arc<Vec<f32>> = Arc::new((0..400).map(|i| { let x = i as f32; (0.30 + 0.25 * (x * 0.031).sin() + 0.22 * (x * 0.21).sin() * (x * 0.013).cos() + 0.15 * (x * 1.7).sin()).clamp(0.05, 1.0) }).collect());
    let song = |art: &str, title: &str, by: &str| Now { uid: 1, title: title.into(), artist: by.into(), art: Some(format!("../covers/{art}.jpg").into()), secs: 226.0, playing: true, next: true, prev: true, ..Default::default() };
    let all: Vec<(&str, Now, Option<Arc<Vec<f32>>>, Option<usize>, f64, bool)> = vec![
        ("teal", song("teal", "Harbour Lights", "The Night Ferries"), Some(wave.clone()), None, 81.0, false),
        ("violet", Now { shuffle: true, repeat: app::Repeat::One, playing: false, ..song("violet", "A rather long song title that needs two whole lines and then some more", "Someone With a Long Name & The Very Long Orchestra") }, Some(wave.clone()), Some(3), 140.0, true),
        ("sand", song("sand", "みなごろし 🎧 Ночь", "Ado"), Some(wave.clone()), Some(5), 30.0, false),
        ("grey", song("grey", "Static", "Grey Area"), None, Some(2), 60.0, false),
        ("rose", Now { next: false, repeat: app::Repeat::All, ..song("rose", "Första låten", "Nyckel & Co") }, Some(wave.clone()), Some(6), 200.0, true),
        ("radio", Now { uid: 2, title: "Night Drive".into(), artist: "Radio Paradise".into(), playing: true, next: true, prev: true, ..Default::default() }, None, None, 0.0, false),
        ("none", Now::default(), None, None, 0.0, false)];
    for (name, n, w, over, head, hot) in all { for dark in [false, true] { p.say(&n, Some(dark), w.clone()); p.picture(&format!("../../shot-{name}-{}.png", if dark { "dark" } else { "light" }), over, head, dark, hot) } }
    println!("drawn");
}
