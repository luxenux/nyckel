#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod api;
mod app;
mod audio;
#[cfg(feature = "capture")]
mod capture;
mod color;
mod covers;
mod eq;
mod gl;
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
mod sing;
mod store;
mod welcome;
mod widgets;

fn main() -> eframe::Result {
    let size = std::env::var("NYCKEL_SIZE").ok().and_then(|s| { let (w, h) = s.split_once('x')?; Some([w.parse().ok()?, h.parse().ok()?]) }).unwrap_or([1440.0, 900.0]);
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Nyckel").with_app_id("nyckel").with_icon(launch::icon()).with_inner_size(size).with_min_inner_size([980.0, 660.0]).with_clamp_size_to_monitor_size(!cfg!(feature = "capture")),
        renderer: eframe::Renderer::Glow,
        multisampling: 0,
        depth_buffer: 0,
        stencil_buffer: 0,
        // Rubik covers Latin, Cyrillic and Hebrew; anything else comes from the system's own fonts.
        system_font_fallback: true,
        ..Default::default()
    };
    eframe::run_native("nyckel", opts, Box::new(|cc| { #[cfg(feature = "capture")] if let Some(z) = std::env::var("NYCKEL_ZOOM").ok().and_then(|z| z.parse().ok()) { cc.egui_ctx.set_zoom_factor(z) } Ok(Box::new(app::App::new(cc))) }))
}
