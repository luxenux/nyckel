//! Scripted runs for screenshots and visual checks: synthetic input, a fixed 60 Hz clock, PNG and
//! video output. Only compiled with `--features capture`; reads NYCKEL_SCRIPT, writes to NYCKEL_OUT.
use crate::gl;
use egui::*;
use std::{io::Write, path::PathBuf, process::{Child, Command, Stdio}, sync::{Arc, Mutex}, time::{Duration, Instant}};

#[derive(Default)]
pub struct Capture { steps: Vec<Vec<String>>, at: usize, frame: u64, hold: f64, from: Option<Pos2>, pos: Pos2, t0: f64, out: PathBuf, shot: Option<String>, video: Arc<Mutex<Option<Child>>>, last: Option<Instant>, quiet: u32, waited: u32, pressed: bool, begun: Option<Instant>, costs: Option<Vec<f32>>, went: Option<Instant> }

impl Capture {
    pub fn from_env() -> Capture {
        let steps = std::env::var("NYCKEL_SCRIPT").ok().and_then(|p| std::fs::read_to_string(p).ok()).map(|s| s.lines().map(|l| l.split_whitespace().map(str::to_owned).collect::<Vec<_>>()).filter(|l| l.first().is_some_and(|w| !w.starts_with('#'))).collect()).unwrap_or_default();
        Capture { steps, out: std::env::var_os("NYCKEL_OUT").map(PathBuf::from).unwrap_or_else(|| ".".into()), pos: pos2(720.0, 20.0), ..Default::default() }
    }
    pub fn feed(&mut self, raw: &mut RawInput, idle: bool) {
        if self.steps.is_empty() { return }
        if let (Some(b), Some(v)) = (self.begun, &mut self.costs) { v.push(b.elapsed().as_secs_f32() * 1000.0) }
        if let Some(l) = self.last { let e = l.elapsed(); if e < Duration::from_millis(16) { std::thread::sleep(Duration::from_millis(16) - e) } } self.last = Some(Instant::now()); self.begun = self.last;
        self.frame += 1; let t = self.frame as f64 / 60.0; raw.time = Some(t); raw.predicted_dt = 1.0 / 60.0; raw.focused = true; raw.events.clear(); let m = Modifiers::default();
        let button = |pos, pressed, button| Event::PointerButton { pos, button, pressed, modifiers: m };
        loop {
            let Some(s) = self.steps.get(self.at).cloned() else { std::process::exit(self.close()) }; let f = |i: usize| s.get(i).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0); let mut done = true;
            match s[0].as_str() {
                "wait" => { self.hold += 1.0 / 60.0; done = self.hold >= f(1) as f64 }
                "settle" => { self.waited += 1; self.quiet = if idle { self.quiet + 1 } else { 0 }; done = self.quiet > 20 || self.waited > 600; if self.waited > 600 { eprintln!("settle: timed out") } }
                "move" | "drag" => { let a = *self.from.get_or_insert(self.pos); let d = f(3).max(0.017) as f64; if self.hold == 0.0 { self.t0 = t } self.hold = t - self.t0 + 1.0 / 60.0; let k = (self.hold / d).min(1.0) as f32; let k = k * k * (3.0 - 2.0 * k); self.pos = a + (pos2(f(1), f(2)) - a) * k; raw.events.push(Event::PointerMoved(self.pos)); done = k >= 1.0 }
                "down" => raw.events.push(button(self.pos, true, PointerButton::Primary)), "up" => raw.events.push(button(self.pos, false, PointerButton::Primary)),
                "click" | "rclick" => { let b = if s[0] == "click" { PointerButton::Primary } else { PointerButton::Secondary }; self.pressed = !self.pressed; raw.events.push(button(self.pos, self.pressed, b)); done = !self.pressed }
                "wheel" => raw.events.push(Event::MouseWheel { unit: MouseWheelUnit::Line, delta: vec2(f(2), f(1)), phase: TouchPhase::Move, source: MouseWheelSource::Wheel, modifiers: m }),
                "key" => { let mut md = m; let mut k = s[1].as_str(); if let Some(r) = k.strip_prefix("ctrl+") { md.ctrl = true; md.command = true; k = r } let key = Key::from_name(k).expect("key name"); self.pressed = !self.pressed; raw.modifiers_set(md); raw.events.push(Event::Key { key, physical_key: None, pressed: self.pressed, repeat: false, modifiers: md }); done = !self.pressed }
                "text" => raw.events.push(Event::Text(s[1..].join(" "))),
                "shot" => self.shot = Some(s[1].clone()),
                "rec" => { let v = self.out.join(format!("{}.mp4", s[1])); let c = Command::new("ffmpeg").args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &s[2], "-r", "60", "-i", "-", "-vf", "vflip", "-c:v", "libx264", "-preset", "veryfast", "-crf", "11", "-pix_fmt", "yuv420p", "-movflags", "+faststart"]).arg(v).stdin(Stdio::piped()).spawn().expect("ffmpeg"); *self.video.lock().unwrap() = Some(c) }
                // Times whole frames between `time` and `stat NAME`, graphics card included.
                "time" => { self.costs = Some(vec![]); self.went = Some(Instant::now()) }
                "stat" => if let Some(mut v) = self.costs.take() { v.sort_by(f32::total_cmp); let n = v.len(); let at = |q: f32| v[((n - 1) as f32 * q) as usize]; eprintln!("{:<22} {n:4} frames, {:5.1} a second, cost ms: middle {:5.2}  95% {:5.2}  worst {:5.2}", s[1], n as f32 / self.went.unwrap().elapsed().as_secs_f32(), at(0.5), at(0.95), at(1.0)) },
                "stop" => { self.close(); }
                "size" | "" => {} x => panic!("unknown step {x}"),
            }
            if done { self.at += 1; self.hold = 0.0; self.from = None; self.waited = 0; self.quiet = 0 }
            if !done || !matches!(s[0].as_str(), "rec" | "stop") { break }
        }
    }
    fn close(&self) -> i32 { if let Some(mut c) = self.video.lock().unwrap().take() { drop(c.stdin.take()); let _ = c.wait(); } 0 }
    pub fn finish(&mut self, p: &Painter) {
        if self.costs.is_some() { gl::finish(p) }
        let rec = self.video.lock().unwrap().is_some(); let shot = self.shot.take(); if !rec && shot.is_none() { return }
        if rec && std::env::var_os("NYCKEL_NO_DOT").is_none() { p.circle(self.pos, 7.0, Color32::from_white_alpha(230), Stroke::new(1.5, Color32::from_black_alpha(150))); }
        let (v, out) = (self.video.clone(), self.out.clone());
        gl::grab(p, move |px, w, h| {
            if let Some(n) = &shot { let mut o = Vec::with_capacity((w * h * 3) as usize); for y in (0..h as usize).rev() { for x in 0..w as usize { let i = (y * w as usize + x) * 4; o.extend(&px[i..i + 3]) } } image::save_buffer(out.join(format!("{n}.png")), &o, w, h, image::ColorType::Rgb8).expect("save png") }
            if let Some(i) = v.lock().unwrap().as_mut().and_then(|c| c.stdin.as_mut()) { let _ = i.write_all(&px); }
        });
    }
}
trait Mods { fn modifiers_set(&mut self, m: Modifiers); }
impl Mods for RawInput { fn modifiers_set(&mut self, m: Modifiers) { self.events.push(Event::ModifiersChanged(m)) } }
