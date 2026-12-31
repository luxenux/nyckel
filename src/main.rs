#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod api;
mod app;
mod audio;
mod bend;
mod card;
mod bring;
#[cfg(feature = "capture")]
mod capture;
mod choose;
mod color;
mod covers;
mod diary;
mod direct;
mod discord;
mod dj;
mod eq;
mod find;
mod gl;
mod guard;
mod hello;
mod jellyfin;
mod launch;
#[cfg(test)]
mod live;
mod lyrics;
mod media;
mod motion;
mod overlay;
mod pages;
#[cfg(target_os = "macos")]
mod panel;
mod player;
mod rate;
mod rooms;
mod script;
mod seat;
mod sing;
mod sky;
mod store;
mod thrift;
mod together;
mod tray;
mod update;
mod welcome;
mod widgets;
mod year;

fn main() -> eframe::Result {
    thrift::begin(); guard::install(); update::exe();
    match std::env::args().nth(1).as_deref() { Some("--version") => { println!("Nyckel {}", update::VERSION); return Ok(()) } Some("--update") => std::process::exit(update::now()), _ => {} }
    if !cfg!(feature = "capture") && tray::already() { return Ok(()) }
    let size = std::env::var("NYCKEL_SIZE").ok().and_then(|s| { let (w, h) = s.split_once('x')?; Some([w.parse().ok()?, h.parse().ok()?]) }).unwrap_or([1440.0, 900.0]);
    let ran = seat::run(size);
    #[cfg(windows)] if let Err(e) = &ran { say(&format!("Nyckel couldn't start its graphics. Updating your graphics driver usually fixes this.\n\nDetails: {e}")) }
    if update::AGAIN.load(std::sync::atomic::Ordering::Relaxed) { update::relaunch() }
    ran
}

/// A plain Windows message box. Started from the Start menu there is no console, so an error would otherwise go unseen.
#[cfg(windows)]
fn say(text: &str) {
    #[link(name = "user32")]
    unsafe extern "system" { fn MessageBoxW(owner: *mut std::ffi::c_void, text: *const u16, title: *const u16, kind: u32) -> i32; }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>(); let (text, title) = (wide(text), wide("Nyckel"));
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), 0x10) };
}
