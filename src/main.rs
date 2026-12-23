#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod api;
mod app;
mod audio;
#[cfg(feature = "capture")]
mod capture;
mod color;
mod covers;
mod diary;
mod discord;
mod eq;
mod find;
mod gl;
mod guard;
mod jellyfin;
mod launch;
#[cfg(test)]
mod live;
mod lyrics;
mod media;
mod motion;
mod overlay;
mod pages;
mod player;
mod rate;
mod rooms;
mod script;
mod sing;
mod store;
mod tray;
mod update;
mod welcome;
mod widgets;
mod year;

fn main() -> eframe::Result {
    guard::install(); update::exe();
    match std::env::args().nth(1).as_deref() { Some("--version") => { println!("Nyckel {}", update::VERSION); return Ok(()) } Some("--update") => std::process::exit(update::now()), _ => {} }
    if !cfg!(feature = "capture") && tray::already() { return Ok(()) }
    let size = std::env::var("NYCKEL_SIZE").ok().and_then(|s| { let (w, h) = s.split_once('x')?; Some([w.parse().ok()?, h.parse().ok()?]) }).unwrap_or([1440.0, 900.0]);
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Nyckel").with_app_id("nyckel").with_icon(launch::icon()).with_inner_size(size).with_min_inner_size([980.0, 660.0]).with_clamp_size_to_monitor_size(!cfg!(feature = "capture")),
        renderer: eframe::Renderer::Glow,
        multisampling: 0,
        depth_buffer: 0,
        stencil_buffer: 0,
        // `script` does this, with one font per line instead of one per letter.
        system_font_fallback: false,
        ..Default::default()
    };
    let ran = eframe::run_native("nyckel", opts, Box::new(|cc| { #[cfg(feature = "capture")] if let Some(z) = std::env::var("NYCKEL_ZOOM").ok().and_then(|z| z.parse().ok()) { cc.egui_ctx.set_zoom_factor(z) } Ok(Box::new(app::App::new(cc))) }));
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
