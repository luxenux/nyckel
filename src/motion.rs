//! Spring-driven motion. Every animated value in the app goes through here, so everything is
//! interruptible, frame-rate independent, and silent (no repaints) once it has settled.
use egui::{Id, Rect, pos2};
use std::collections::HashMap;

#[derive(Clone, Copy)]
pub struct Spec { pub k: f32, pub c: f32 }
/// Buttons, highlights: quick, no overshoot.
pub const SNAP: Spec = Spec { k: 560.0, c: 44.0 };
/// The material itself: springs back a touch past level when let go.
pub const PRESS: Spec = Spec { k: 480.0, c: 27.0 };
/// Covers and panels travelling across the window: slight overshoot.
pub const FLOW: Spec = Spec { k: 190.0, c: 23.0 };
/// Large surfaces and ambient shifts.
pub const SOFT: Spec = Spec { k: 110.0, c: 20.0 };
/// Small playful things: hearts, play buttons.
pub const BOUNCE: Spec = Spec { k: 420.0, c: 20.0 };

#[derive(Clone, Copy, Default)]
pub struct Spring { pub x: f32, pub v: f32 }

impl Spring {
    pub fn at(x: f32) -> Self { Self { x, v: 0.0 } }
    /// Advances toward `to`. Returns true while still moving.
    pub fn step(&mut self, to: f32, s: Spec, dt: f32) -> bool {
        let scale = to.abs().max(1.0);
        if (self.x - to).abs() < 0.0004 * scale && self.v.abs() < 0.012 * scale {
            self.x = to; self.v = 0.0;
            return false;
        }
        let n = (dt * 240.0).ceil().clamp(1.0, 24.0);
        let h = dt / n;
        for _ in 0..n as usize {
            self.v += (-(self.x - to) * s.k - self.v * s.c) * h;
            self.x += self.v * h;
        }
        true
    }
}

#[derive(Default)]
pub struct Motion {
    pub dt: f32,
    pub now: f64,
    pub frame: u64,
    pub reduce: bool,
    pub moving: bool,
    vals: HashMap<Id, (Spring, u64)>,
    rects: HashMap<Id, ([Spring; 4], u64)>,
}

impl Motion {
    pub fn begin(&mut self, now: f64, dt: f32) {
        self.now = now; self.dt = dt.clamp(0.0, 0.05); self.frame += 1; self.moving = false;
        if self.frame % 240 == 0 {
            let f = self.frame;
            self.vals.retain(|_, v| f - v.1 < 480);
            self.rects.retain(|_, v| f - v.1 < 480);
        }
    }
    /// Spring toward `to`, starting at `to` the first time this id is seen.
    pub fn to(&mut self, id: Id, to: f32, s: Spec) -> f32 { self.from(id, to, to, s) }
    /// Spring toward `to`, starting at `init` the first time this id is seen.
    pub fn from(&mut self, id: Id, init: f32, to: f32, s: Spec) -> f32 {
        let (dt, frame, reduce) = (self.dt, self.frame, self.reduce);
        let e = self.vals.entry(id).or_insert((Spring::at(init), frame.wrapping_sub(1)));
        if e.1 != frame {
            e.1 = frame;
            if reduce { e.0 = Spring::at(to) } else if e.0.step(to, s, dt) { self.moving = true }
        }
        e.0.x
    }
    pub fn flag(&mut self, id: Id, on: bool, s: Spec) -> f32 { self.to(id, on as u8 as f32, s) }
    pub fn set(&mut self, id: Id, x: f32) { let f = self.frame; self.vals.insert(id, (Spring::at(x), f.wrapping_sub(1))); }

    pub fn rect(&mut self, id: Id, to: Rect, s: Spec) -> Rect {
        let (dt, frame, reduce) = (self.dt, self.frame, self.reduce);
        let t = [to.center().x, to.center().y, to.width(), to.height()];
        let e = self.rects.entry(id).or_insert((t.map(Spring::at), frame.wrapping_sub(1)));
        if e.1 != frame {
            e.1 = frame;
            for i in 0..4 {
                if reduce { e.0[i] = Spring::at(t[i]) } else if e.0[i].step(t[i], s, dt) { self.moving = true }
            }
        }
        rect_of(&e.0)
    }
    pub fn put_rect(&mut self, id: Id, r: Rect) {
        let f = self.frame;
        self.rects.insert(id, ([r.center().x, r.center().y, r.width(), r.height()].map(Spring::at), f.wrapping_sub(1)));
    }
    pub fn peek(&self, id: Id) -> Option<f32> { self.vals.get(&id).map(|e| e.0.x) }
    pub fn peek_rect(&self, id: Id) -> Option<Rect> { self.rects.get(&id).map(|e| rect_of(&e.0)) }
    /// Sideways speed in points per second, used to lean objects into their movement.
    pub fn rect_vx(&self, id: Id) -> f32 { self.rects.get(&id).map_or(0.0, |e| e.0[0].v) }

    /// Entrance progress for item `i` of something that appeared at `since`.
    pub fn enter(&mut self, since: f64, i: usize) -> f32 {
        if self.reduce { return 1.0 }
        let t = ((self.now - since) as f32 - i.min(24) as f32 * 0.022) / 0.55;
        if t < 1.0 { self.moving = true }
        ease_out(t)
    }
}

fn rect_of(s: &[Spring; 4]) -> Rect { Rect::from_center_size(pos2(s[0].x, s[1].x), egui::vec2(s[2].x.max(0.0), s[3].x.max(0.0))) }
pub fn ease_out(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); 1.0 - (1.0 - t).powi(4) }
pub fn smooth(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
pub fn mix(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }
pub fn mix_rect(a: Rect, b: Rect, t: f32) -> Rect { Rect::from_min_max(a.min + (b.min - a.min) * t, a.max + (b.max - a.max) * t) }
