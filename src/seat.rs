//! The window Nyckel sits in, and Nyckel without one. Wayland doesn't let a program hide its window or bring it to the
//! front. So there the window really closes, the music and everything else go on without it, and a new one opens later.
use crate::{app::App, launch};
use crossbeam_channel::{RecvTimeoutError, unbounded};
use egui::{Context, RawInput, Visuals};
use std::{cell::RefCell, rc::Rc, time::{Duration, Instant}};

/// The size of a window, and whether it fills the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape { pub size: [f32; 2], pub max: bool, pub full: bool }

/// Lends the app to a window, which would keep it otherwise.
struct Seat(Rc<RefCell<App>>);
impl eframe::App for Seat {
    fn clear_color(&self, v: &Visuals) -> [f32; 4] { self.0.borrow().clear_color(v) }
    fn persist_egui_memory(&self) -> bool { self.0.borrow().persist_egui_memory() }
    fn raw_input_hook(&mut self, c: &Context, raw: &mut RawInput) { self.0.borrow_mut().raw_input_hook(c, raw) }
    fn logic(&mut self, c: &Context, f: &mut eframe::Frame) { self.0.borrow_mut().logic(c, f) }
    fn ui(&mut self, ui: &mut egui::Ui, f: &mut eframe::Frame) { self.0.borrow_mut().ui(ui, f) }
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) { self.0.borrow_mut().on_exit(gl) }
}

fn options(s: Shape) -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Nyckel").with_app_id("nyckel").with_icon(launch::icon()).with_inner_size(s.size).with_min_inner_size([980.0, 660.0]).with_clamp_size_to_monitor_size(!cfg!(feature = "capture")).with_maximized(s.max).with_fullscreen(s.full),
        renderer: eframe::Renderer::Glow,
        multisampling: 0,
        depth_buffer: 0,
        stencil_buffer: 0,
        // `script` does this, with one font per line instead of one per letter.
        system_font_fallback: false,
        ..Default::default()
    }
}

/// Runs Nyckel until it is told to quit, in as many windows as that takes.
pub fn run(size: [f32; 2]) -> eframe::Result {
    let mut kept: Option<Rc<RefCell<App>>> = None; let mut shape = Shape { size, max: false, full: false };
    loop {
        let ctx = kept.as_ref().map(|a| a.borrow().ctx.clone());
        let ran = eframe::run_native_ext("nyckel", options(shape), ctx, Box::new(|cc| {
            #[cfg(feature = "capture")] if let Some(z) = std::env::var("NYCKEL_ZOOM").ok().and_then(|z| z.parse().ok()) { cc.egui_ctx.set_zoom_factor(z) }
            if let Some(a) = &kept { a.borrow_mut().settle_in() } Ok(Box::new(Seat(kept.get_or_insert_with(|| Rc::new(RefCell::new(App::new(cc)))).clone())))
        }));
        let Some(a) = &kept else { return ran }; let mut a = a.borrow_mut();
        // A window that can't be opened again would leave music that nobody can stop.
        if ran.is_err() { a.end(); return ran } if !a.gone() { return ran }
        shape = a.shape; if !alone(&mut a) { a.end(); return ran }
    }
}

/// Goes on without a window. `false` means it is time to quit, and otherwise a window is wanted.
fn alone(a: &mut App) -> bool {
    let (tx, rx) = unbounded(); let ctx = a.ctx.clone(); ctx.set_request_repaint_callback(move |i| { let _ = tx.send(Instant::now() + i.delay.min(Duration::from_secs(3600))); }); let mut due = Some(Instant::now());
    loop {
        if let Some(open) = a.wanted() { return open }
        // Whatever asks for a frame gets the work done that goes with one, only without the picture.
        while due.is_none_or(|t| t > Instant::now()) {
            let r = match due { Some(t) => rx.recv_deadline(t), None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected) };
            match r { Ok(t) => due = Some(due.map_or(t, |d| d.min(t))), Err(RecvTimeoutError::Timeout) => break, Err(RecvTimeoutError::Disconnected) => return false }
        }
        while rx.try_recv().is_ok() {} due = None; let _ = ctx.run_logic(&RawInput::default(), |c| a.work(c)); std::thread::sleep(Duration::from_millis(5));
    }
}
