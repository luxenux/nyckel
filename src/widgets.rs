//! Drawing primitives shared by every screen: type, icons, covers as physical slabs, and controls
//! moulded from the background. One rule throughout: what you point at swells, what is active is
//! pressed in, and the one main action is a raised piece in the accent colour.
use crate::{color::{Theme, alpha, lerp}, gl::{self, Soft}, motion::*, script};
use egui::{epaint::{Mesh, RectShape, Vertex, text::{LayoutJob, TextFormat, TextWrapping, VariationCoords}}, *};
use egui::accesskit::{Action, ActionData, Live, Node, Toggled};
use std::{cell::{Cell, RefCell}, collections::HashSet, sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}}};

pub use egui::Role;
pub use egui_phosphor::regular as ic;
pub const FILL: &str = "fill";

pub const RUBIK: &[u8] = include_bytes!("../assets/Rubik.ttf");
pub fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::empty();
    let mut rubik = FontData::from_static(RUBIK);
    rubik.tweak.coords = VariationCoords::new([(b"wght", 430.0)]);
    f.font_data.insert("rubik".into(), Arc::new(rubik));
    f.font_data.insert("icon".into(), Arc::new(egui_phosphor::Variant::Regular.font_data()));
    f.font_data.insert("fill".into(), Arc::new(egui_phosphor::Variant::Fill.font_data()));
    f.families.insert(FontFamily::Proportional, vec!["rubik".into(), "icon".into()]);
    f.families.insert(FontFamily::Monospace, vec!["rubik".into(), "icon".into()]);
    f.families.insert(FontFamily::Name(FILL.into()), vec!["fill".into()]);
    f
}

/// Text in a given size and variable-font weight, wrapped to `rows` lines and elided with an ellipsis.
pub fn layout(p: &Painter, s: &str, size: f32, weight: f32, color: Color32, max: f32, rows: usize) -> Arc<Galley> {
    let fmt = TextFormat {
        font_id: FontId::new(size, script::face(s, weight)), color, coords: VariationCoords::new([(b"wght", (weight / 20.0).round() * 20.0)]),
        // Large type is set tighter, small type slightly looser.
        extra_letter_spacing: if size > 26.0 { -size * 0.018 } else if size < 14.0 { 0.15 } else { 0.0 },
        line_height: Some(size * if size > 26.0 { 1.08 } else { 1.3 }), ..Default::default()
    };
    let mut j = LayoutJob::single_section(s.to_owned(), fmt);
    j.wrap = TextWrapping { max_width: max.max(8.0), max_rows: rows, break_anywhere: rows == 1, overflow_character: Some('…') };
    p.layout_job(j)
}
pub fn text(p: &Painter, pos: Pos2, a: Align2, s: &str, size: f32, weight: f32, c: Color32) -> Rect { text_in(p, pos, a, s, size, weight, c, f32::INFINITY) }
pub fn text_in(p: &Painter, pos: Pos2, a: Align2, s: &str, size: f32, weight: f32, c: Color32, max: f32) -> Rect {
    let g = layout(p, s, size, weight, c, max, 1); let r = a.anchor_size(pos, g.size()); p.galley(r.min, g, c); r
}
/// Digits in fixed cells, so running times don't jitter.
pub fn clock(p: &Painter, pos: Pos2, a: Align2, secs: f32, size: f32, weight: f32, c: Color32) -> f32 {
    let s = time(secs); let w = |ch: char| if ch == ':' { size * 0.30 } else { size * 0.62 };
    let total: f32 = s.chars().map(w).sum(); let mut x = a.anchor_size(pos, vec2(total, size)).min.x; let y = a.anchor_size(pos, vec2(total, size)).center().y;
    for ch in s.chars() { text(p, pos2(x + w(ch) * 0.5, y), Align2::CENTER_CENTER, ch.encode_utf8(&mut [0; 4]), size, weight, c); x += w(ch) }
    total
}
pub fn time(s: f32) -> String { let s = s.max(0.0) as u32; if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }
pub fn span(s: u32) -> String { let m = (s + 30) / 60; if m >= 60 { format!("{} hr {} min", m / 60, m % 60) } else { format!("{} min", m.max(1)) } }
pub fn figure(n: usize) -> String { let t = n.to_string(); let mut o = String::new(); for (i, c) in t.chars().enumerate() { if i > 0 && (t.len() - i) % 3 == 0 { o.push(',') } o.push(c) } o }
pub fn count(n: usize, one: &str) -> String { format!("{} {one}{}", figure(n), if n == 1 { "" } else { "s" }) }

pub fn icon(p: &Painter, c: Pos2, s: &str, size: f32, col: Color32) { glyph(p, c, s, FontId::proportional(size), col) }
pub fn icon_fill(p: &Painter, c: Pos2, s: &str, size: f32, col: Color32) { glyph(p, c, s, FontId::new(size, FontFamily::Name(FILL.into())), col) }
/// Line boxes don't centre icons, so measure how far off a plain circle lands and correct for it.
fn glyph(p: &Painter, c: Pos2, s: &str, font: FontId, col: Color32) { let g = p.layout_no_wrap(ic::CIRCLE.into(), font.clone(), Color32::PLACEHOLDER); let off = g.mesh_bounds.center() - g.rect.center(); p.text(c - off, Align2::CENTER_CENTER, s, font, col); }
pub fn round(r: f32) -> CornerRadius { CornerRadius::same(r.clamp(0.0, 255.0) as u8) }

/// Shapes the material: `level` 1 is raised, 0 flush, -1 pressed in.
pub fn mould(p: &Painter, th: &Theme, r: Rect, radius: f32, level: f32, depth: f32) { gl::soft(p, th, r, radius, Soft { level, depth, shine: 1.0, fill: Color32::TRANSPARENT, fill_a: 0.0 }) }
/// The same, in a solid colour.
pub fn mould_in(p: &Painter, th: &Theme, r: Rect, radius: f32, level: f32, depth: f32, fill: Color32) { gl::soft(p, th, r, radius, Soft { level, depth, shine: 1.0, fill, fill_a: 1.0 }) }
/// A panel resting above other content: it drops a wide shadow instead of glowing at the lit edge.
pub fn sheet(p: &Painter, th: &Theme, r: Rect, radius: f32, lift: f32) {
    let a = mix(0.22, 0.42, th.dark); p.add(RectShape::filled(r.translate(vec2(lift * 0.35, lift * 0.8)).shrink(lift * 0.3), round(radius), alpha(th.shade, a)).with_blur_width(lift * 3.2));
    gl::soft(p, th, r, radius, Soft { level: 1.0, depth: 7.0, shine: 0.22, fill: Color32::TRANSPARENT, fill_a: 0.0 });
}
/// The pair of shadows under a cover: shade away from the lamp, shine toward it.
pub fn cast(p: &Painter, th: &Theme, r: Rect, radius: f32, rot: f32, depth: f32, a: f32) {
    if a < 0.01 || depth < 0.3 { return } let at = |k: f32, c: Color32, a: f32| RectShape::filled(r.translate(th.lamp * depth * k), round(radius), alpha(c, a)).with_blur_width(depth * 2.6).with_angle(rot);
    p.add(at(0.85, th.shine, th.shine_a * a * mix(0.9, 0.62, th.dark))); p.add(at(-1.0, th.shade, th.shade_a * a));
}
/// A line scored into the surface.
pub fn score(p: &Painter, th: &Theme, x: std::ops::RangeInclusive<f32>, y: f32) { p.hline(x.clone(), y, Stroke::new(1.0, alpha(th.shade, th.shade_a * 0.9))); p.hline(x, y + 1.0, Stroke::new(1.0, alpha(th.shine, th.shine_a * 0.8))); }

/// A cover drawn as a thin rigid slab: rounded, optionally rotated, and tilted in perspective with a
/// little light falloff across the surface. Edges are feathered because the window has no MSAA.
#[derive(Clone, Copy)]
pub struct Slab { pub rect: Rect, pub radius: f32, pub rot: f32, pub tilt: Vec2 }
impl Slab {
    pub fn new(rect: Rect, radius: f32) -> Self { Self { rect, radius, rot: 0.0, tilt: Vec2::ZERO } }
    pub fn paint(&self, p: &Painter, tex: Option<TextureId>, tint: Color32) {
        let (c, h) = (self.rect.center(), self.rect.size() * 0.5); if h.x < 0.5 || h.y < 0.5 { return }
        let r = self.radius.min(h.x).min(h.y); let depth = h.x.max(h.y) * 7.0; let (rs, rc) = self.rot.sin_cos(); let (tx, ty) = (self.tilt.x, self.tilt.y);
        let map = |l: Vec2| { let z = l.x * tx.sin() + l.y * ty.sin(); let k = depth / (depth + z); let q = vec2(l.x * tx.cos(), l.y * ty.cos()) * k; c + vec2(q.x * rc - q.y * rs, q.x * rs + q.y * rc) };
        let shade = |l: Vec2| { let k = 1.0 - ((l.x / h.x * tx + l.y / h.y * ty) * 0.9).clamp(-0.10, 0.22); let f = |v: u8| (v as f32 * k).min(tint.a() as f32) as u8; Color32::from_rgba_premultiplied(f(tint.r()), f(tint.g()), f(tint.b()), tint.a()) };
        let mut m = Mesh::with_texture(tex.unwrap_or_default());
        let uv = |l: Vec2| if tex.is_some() { pos2(((l.x / h.x + 1.0) * 0.5).clamp(0.0, 1.0), ((l.y / h.y + 1.0) * 0.5).clamp(0.0, 1.0)) } else { epaint::WHITE_UV };
        let mut push = |l: Vec2, col: Color32| m.vertices.push(Vertex { pos: map(l), uv: uv(l), color: col });
        push(Vec2::ZERO, shade(Vec2::ZERO));
        const N: usize = 9; let f = 0.6 / p.pixels_per_point().max(1.0);
        for q in 0..4 { let o = vec2(if q == 0 || q == 3 { h.x - r } else { r - h.x }, if q < 2 { h.y - r } else { r - h.y });
            for i in 0..N { let d = Vec2::angled((q as f32 + i as f32 / (N - 1) as f32) * std::f32::consts::FRAC_PI_2); let l = o + d * (r - f); push(l, shade(l)); push(o + d * (r + f), Color32::TRANSPARENT) }
        }
        let n = 4 * N as u32;
        for i in 0..n { let (a, b) = (1 + i * 2, 1 + (i + 1) % n * 2); m.indices.extend([0, a, b, a, a + 1, b, b, a + 1, b + 1]) }
        p.add(Shape::mesh(m));
    }
}

/// `gained` is set in the frame a control gets keyboard or screen reader focus, or is asked to come into view.
#[derive(Clone, Default)]
pub struct Hit { pub over: bool, pub click: bool, pub alt: bool, pub down: bool, pub focus: bool, pub gained: bool, pub start: bool, pub stop: bool, pub at: Option<Pos2> }
pub fn hit(ui: &Ui, id: Id, r: Rect, live: bool) -> Hit { sense(ui, id, r, live, Sense::click()) }
pub fn sense(ui: &Ui, id: Id, r: Rect, live: bool, s: Sense) -> Hit {
    if !live || !r.is_positive() { return Hit::default() }
    if reader() { PLACED.with_borrow_mut(|p| p.insert(id)); } let asked = reader() && ui.input(|i| i.has_accesskit_action_request(id, Action::ScrollIntoView)); let e = ui.interact(r, id, s); if e.hovered() || e.dragged() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand) }
    let menu = e.has_focus() && ui.input(|i| i.modifiers.shift && i.key_pressed(Key::F10));
    let gained = e.gained_focus() || asked; if gained && !e.hovered() { REACHED.set(Some(r)) }
    Hit { over: e.hovered() || e.dragged(), click: e.clicked(), alt: e.secondary_clicked() || menu, down: e.is_pointer_button_down_on(), focus: e.has_focus(), gained, start: e.drag_started(), stop: e.drag_stopped(), at: e.interact_pointer_pos().or(e.hover_pos()) }
}
/// Where the control is that focus just moved to, if it was placed since this was last asked.
pub fn reached() -> Option<Rect> { REACHED.take() }
/// Pointer input that keyboard focus skips: backdrops, drag zones, scroll bars.
pub const TOUCH: Sense = Sense::CLICK.union(Sense::DRAG);
/// Swallows pointer input so things underneath a panel don't react.
pub fn block(ui: &Ui, id: impl std::hash::Hash + std::fmt::Debug, r: Rect) -> bool { let e = ui.interact(r, Id::unique(("block", id)), TOUCH); e.clicked() }

// ---- what a screen reader is told ------------------------------------------------------------------
static READER: AtomicBool = AtomicBool::new(false);
thread_local! {
    /// Controls that take input this frame. The rest are only being drawn, so they aren't mentioned.
    static PLACED: RefCell<HashSet<Id>> = RefCell::default();
    static REACHED: Cell<Option<Rect>> = const { Cell::new(None) };
    static HUSH: Cell<bool> = const { Cell::new(false) };
}
/// Keeps everything drawn from here on to itself, for what a menu or dialog covers.
pub fn hush(on: bool) { HUSH.set(on) }
/// Whether a screen reader or similar tool is connected. Refreshed once a frame.
pub fn reader() -> bool { READER.load(Relaxed) }
pub fn check_reader(ui: &Ui) { PLACED.with_borrow_mut(HashSet::clear); READER.store(ui.ctx().accesskit_node_builder(ui.unique_id(), |_| ()).is_some(), Relaxed) }
/// Describes a control that was just placed with `hit` or `sense`.
pub fn tag(ui: &Ui, id: Id, role: Role, label: &str) { tag_with(ui, id, role, label, |_| ()) }
pub fn tag_on(ui: &Ui, id: Id, role: Role, label: &str, on: bool) { tag_with(ui, id, role, label, |n| n.set_toggled(if on { Toggled::True } else { Toggled::False })) }
pub fn tag_with(ui: &Ui, id: Id, role: Role, label: &str, more: impl FnOnce(&mut Node)) { if reader() && !HUSH.get() && PLACED.with_borrow(|p| p.contains(&id)) { ui.ctx().accesskit_node_builder(id, |n| { n.set_role(role); n.set_label(label.to_owned()); more(n) }); } }
/// Text that isn't a control: headings, notes, errors.
pub fn say(ui: &Ui, id: Id, r: Rect, role: Role, s: &str) { say_with(ui, id, r, role, s, |_| ()) }
/// The same, spoken as soon as it appears.
pub fn announce(ui: &Ui, id: Id, r: Rect, s: &str, now: bool) { say_with(ui, id, r, if now { Role::Alert } else { Role::Status }, s, |n| n.set_live(if now { Live::Assertive } else { Live::Polite })) }
fn say_with(ui: &Ui, id: Id, r: Rect, role: Role, s: &str, more: impl FnOnce(&mut Node)) {
    if !reader() || HUSH.get() || !r.is_positive() { return } ui.interact(r, id, Sense::hover());
    ui.ctx().accesskit_node_builder(id, |n| { n.set_role(role); if role == Role::Label { n.set_value(s.to_owned()) } else { n.set_label(s.to_owned()) } n.set_bounds(accesskit::Rect { x0: r.min.x.into(), y0: r.min.y.into(), x1: r.max.x.into(), y1: r.max.y.into() }); more(n) });
}
/// Describes something with a value between `lo` and `hi`, and returns where keys or a screen reader want it.
#[allow(clippy::too_many_arguments)]
fn range(ui: &Ui, id: Id, h: &Hit, label: &str, said: &str, v: f32, (lo, hi, step): (f32, f32, f32), upright: bool) -> Option<f32> {
    tag_with(ui, id, Role::Slider, label, |n| { n.set_numeric_value(v as f64); n.set_min_numeric_value(lo as f64); n.set_max_numeric_value(hi as f64); n.set_numeric_value_step(step as f64); n.set_value(said.to_owned()); n.add_action(Action::Increment); n.add_action(Action::Decrement); n.add_action(Action::SetValue) });
    let mut to = v; if reader() { ui.input(|i| { to += step * (i.accesskit_action_requests(id, Action::Increment).count() as f32 - i.accesskit_action_requests(id, Action::Decrement).count() as f32); for r in i.accesskit_action_requests(id, Action::SetValue) { if let Some(ActionData::NumericValue(x)) = r.data { to = x as f32 } } }) }
    if h.focus { ui.memory_mut(|m| m.set_focus_lock_filter(id, EventFilter { horizontal_arrows: true, vertical_arrows: upright, ..Default::default() })); ui.input(|i| { let k = |k| i.key_pressed(k) as i32 as f32; to += step * (k(Key::ArrowRight) - k(Key::ArrowLeft)); if upright { to += step * (k(Key::ArrowUp) - k(Key::ArrowDown)) } if k(Key::Home) > 0.0 { to = lo } if k(Key::End) > 0.0 { to = hi } }) }
    if to != v { Some(to.clamp(lo, hi)) } else { None }
}
/// The position in a song, as a slider counted in seconds.
pub fn range_time(ui: &Ui, id: Id, h: &Hit, at: f32, secs: f32) -> Option<f32> { range(ui, id, h, "Position", &format!("{} of {}", time(at), time(secs)), at.round(), (0.0, secs.max(1.0), 5.0), false) }

#[derive(Clone)]
pub struct Tip { pub r: Rect, pub s: String, pub since: f64, pub seen: f64 }
/// Names an icon button after the pointer has rested on it for a moment. Drawn last, by the app.
pub fn tip(ui: &Ui, r: Rect, s: &str) {
    let now = ui.input(|i| i.time); let id = Id::unique("tip");
    ui.data_mut(|d| { let since = d.get_temp::<Tip>(id).filter(|t| t.s == s && now - t.seen < 0.3).map_or(now, |t| t.since); d.insert_temp(id, Tip { r, s: s.into(), since, seen: now }) }); ui.ctx().request_repaint_after_secs(0.25);
}
pub fn ring(p: &Painter, th: &Theme, r: Rect, radius: f32) { p.rect_stroke(r.expand(3.0), round(radius + 3.0), Stroke::new(2.0, th.mark), StrokeKind::Outside); }
/// Where a control sits right now: `rest` when left alone, up under the pointer, in when held or on.
pub fn level(m: &mut Motion, id: Id, h: &Hit, rest: f32, on: bool) -> f32 { let to = if h.down { -1.0 } else if on { if h.over { -0.65 } else { -0.85 } } else if h.over { 1.0 } else { rest }; m.to(id.with("lv"), to, PRESS).clamp(-1.15, 1.3) }

/// Round icon button. `rest` 0 lies flush until pointed at, 1 is always raised; `on` stays pressed.
#[allow(clippy::too_many_arguments)]
pub fn round_btn(ui: &Ui, p: &Painter, m: &mut Motion, th: &Theme, id: Id, name: &str, c: Pos2, d: f32, glyph: &str, size: f32, col: Color32, rest: f32, on: Option<bool>, live: bool) -> Hit {
    let r = Rect::from_center_size(c, Vec2::splat(d)); let h = hit(ui, id, r, live); if let Some(on) = on { tag_on(ui, id, Role::Button, name, on) } else { tag(ui, id, Role::Button, name) } if h.over && !h.down { tip(ui, r, name) } let on = on == Some(true); let lv = level(m, id, &h, rest, on); let o = m.flag(id.with("o"), h.over, SNAP);
    mould(p, th, r, d * 0.5, lv, (d * 0.10).clamp(3.0, 7.0)); if h.focus { ring(p, th, r, d * 0.5) }
    icon(p, c, glyph, size * (1.0 + 0.05 * lv), lerp(col, if on { th.mark } else { th.text }, o)); h
}

/// Play and pause as one shape: two quads that morph between a triangle and two bars.
pub fn play_glyph(p: &Painter, c: Pos2, s: f32, t: f32, col: Color32) {
    let t = t.clamp(0.0, 1.0); let q = |x: f32, y: f32| c + vec2(x, y) * s; let k = |a: [f32; 2], b: [f32; 2]| q(mix(a[0], b[0], t), mix(a[1], b[1], t));
    let l = [k([-0.36, -0.52], [-0.38, -0.46]), k([0.10, -0.26], [-0.19, -0.46]), k([0.10, 0.26], [-0.19, 0.46]), k([-0.36, 0.52], [-0.38, 0.46])];
    let r = [k([0.08, -0.271], [0.19, -0.46]), k([0.56, 0.0], [0.38, -0.46]), k([0.56, 0.0], [0.38, 0.46]), k([0.08, 0.271], [0.19, 0.46])];
    let st = Stroke::new(s * 0.13, col);
    for v in [l, r] { let v = v.to_vec(); p.add(Shape::convex_polygon(v.clone(), col, Stroke::NONE)); p.add(Shape::closed_line(v.clone(), st)); for pt in v { p.circle_filled(pt, s * 0.065, col); } }
}

/// Pill button with a label. `solid` is the accent-coloured main action.
#[allow(clippy::too_many_arguments)]
pub fn pill_btn(ui: &Ui, p: &Painter, m: &mut Motion, th: &Theme, id: Id, at: Pos2, glyph: &str, label: &str, solid: bool, live: bool) -> (Hit, Rect) { big_pill(ui, p, m, th, id, at, glyph, label, 48.0, solid, live) }
#[allow(clippy::too_many_arguments)]
pub fn big_pill(ui: &Ui, p: &Painter, m: &mut Motion, th: &Theme, id: Id, at: Pos2, glyph: &str, label: &str, tall: f32, solid: bool, live: bool) -> (Hit, Rect) {
    let size = 15.0 + (tall - 48.0) * 0.22; let fg = if solid { th.on_accent } else { th.text }; let g = layout(p, label, size, 620.0, fg, 500.0, 1);
    let iw = if glyph.is_empty() { 0.0 } else { size * 1.7 }; let pad = tall * 0.48; let r = Rect::from_min_size(at, vec2(g.size().x + iw + pad * 2.0, tall)); let h = hit(ui, id, r, live); tag(ui, id, Role::Button, label); let lv = level(m, id, &h, 0.86, false);
    if solid { mould_in(p, th, r, tall * 0.5, lv, tall * 0.115, th.accent) } else { mould(p, th, r, tall * 0.5, lv, tall * 0.115) } if h.focus { ring(p, th, r, tall * 0.5) }
    if iw > 0.0 { let c = pos2(r.left() + pad + size * 0.55, r.center().y); if glyph == ic::PLUS { icon(p, c, glyph, size * 1.2, fg) } else { icon_fill(p, c, glyph, size * 1.2, fg) } }
    p.galley(pos2(r.left() + pad + iw, r.center().y - g.size().y * 0.5), g, fg); (h, r)
}

/// How wide `big_pill` will be, for placing one against a right edge.
pub fn pill_w(p: &Painter, glyph: &str, label: &str, tall: f32) -> f32 { let size = 15.0 + (tall - 48.0) * 0.22; layout(p, label, size, 620.0, Color32::PLACEHOLDER, 500.0, 1).size().x + if glyph.is_empty() { 0.0 } else { size * 1.7 } + tall * 0.96 }
/// Five stars from `at`, the centre of the first. Picking the current rating again clears it.
#[allow(clippy::too_many_arguments)]
pub fn stars(ui: &Ui, p: &Painter, m: &mut Motion, th: &Theme, id: Id, at: Pos2, size: f32, now: u8, live: bool) -> Option<u8> {
    let step = size * 1.32; let r = Rect::from_min_size(at - vec2(step * 0.5, size * 0.8), vec2(step * 5.0, size * 1.6)); let h = hit(ui, id, r, live); let under = h.at.filter(|_| h.over).map(|q| (((q.x - r.left()) / step).floor() + 1.0).clamp(1.0, 5.0) as u8); let show = under.unwrap_or(now);
    for i in 0..5u8 { let on = m.flag(id.with(i), i < show, BOUNCE); let c = at + vec2(step * i as f32, 0.0); if on < 0.98 { icon(p, c, ic::STAR, size, alpha(th.text2, 1.0 - on.clamp(0.0, 1.0))) } if on > 0.02 { icon_fill(p, c, ic::STAR, size * on.max(0.0), th.mark) } } if h.focus { ring(p, th, r, 10.0) }
    let said = if now == 0 { "Not rated".to_owned() } else { format!("{now} of 5 stars") }; let key = if live { range(ui, id, &h, "Rating", &said, now as f32, (0.0, 5.0, 1.0), false) } else { None };
    match (h.click, under) { (true, Some(n)) => Some(if n == now { 0 } else { n }), _ => key.map(|k| k.round() as u8) }
}

/// A row of choices in a trough, with a raised key that slides and stretches to the chosen one.
#[allow(clippy::too_many_arguments)]
pub fn segmented(ui: &Ui, p: &Painter, m: &mut Motion, th: &Theme, id: Id, right_top: Pos2, items: &[&str], sel: usize, live: bool) -> (Option<usize>, Rect) {
    let gs: Vec<_> = items.iter().map(|s| layout(p, s, 14.0, 560.0, Color32::PLACEHOLDER, 300.0, 1)).collect(); let w: f32 = gs.iter().map(|g| g.size().x + 30.0).sum::<f32>() + 10.0;
    let r = Rect::from_min_size(right_top - vec2(w, 0.0), vec2(w, 44.0)); mould(p, th, r, 22.0, -1.0, 4.0);
    let (mut x, mut out, mut cells) = (r.left() + 5.0, None, vec![]);
    for g in &gs { let c = Rect::from_min_size(pos2(x, r.top() + 5.0), vec2(g.size().x + 30.0, 34.0)); cells.push(c); x += c.width() }
    let (a, b) = stretch(m, id, cells[sel].left() - r.left(), cells[sel].right() - r.left()); mould(p, th, Rect::from_min_max(pos2(r.left() + a, r.top() + 5.0), pos2(r.left() + b, r.bottom() - 5.0)), 17.0, 1.0, 3.2);
    for (i, (g, c)) in gs.into_iter().zip(cells).enumerate() {
        let h = hit(ui, id.with(i), c, live); tag_on(ui, id.with(i), Role::RadioButton, items[i], i == sel); if h.click { out = Some(i) } let on = m.flag(id.with(("t", i)), i == sel, SNAP); let o = m.flag(id.with(("h", i)), h.over, SNAP);
        if h.focus { ring(p, th, c, 17.0) }
        p.galley_with_override_text_color(c.center() - g.size() * 0.5, g, lerp(lerp(th.text2, th.text, o), th.mark, on));
    }
    (out, r)
}
/// Two edges on different springs: the leading edge arrives first, so the shape stretches as it moves.
pub fn stretch(m: &mut Motion, id: Id, a: f32, b: f32) -> (f32, f32) {
    let (ia, ib) = (id.with("a"), id.with("b")); let (fast, slow) = (Spec { k: 520.0, c: 38.0 }, Spec { k: 190.0, c: 24.0 });
    let down = m.to(id.with("dir"), a, slow) < a; let x = m.to(ia, a, if down { slow } else { fast }); let y = m.to(ib, b, if down { fast } else { slow }); (x.min(y - 2.0), y)
}

/// A groove with a raised thumb.
#[allow(clippy::too_many_arguments)]
pub fn slider(ui: &Ui, p: &Painter, m: &mut Motion, th: &Theme, id: Id, name: &str, said: &str, r: Rect, v: f32, live: bool) -> (Option<f32>, bool) {
    let h = sense(ui, id, r.expand2(vec2(10.0, 12.0)), live, Sense::click_and_drag()); let o = m.flag(id.with("o"), h.over, PRESS);
    let bar = Rect::from_center_size(r.center(), vec2(r.width() + 10.0, 12.0)); let x = mix(r.left(), r.right(), v); mould(p, th, bar, 6.0, -1.0, 3.0);
    p.rect_filled(bar.shrink(3.0).with_max_x(x), round(3.0), th.live); mould(p, th, Rect::from_center_size(pos2(x, r.center().y), Vec2::splat(20.0 + 3.0 * o)), 12.0, 1.0, 3.5);
    if h.focus { ring(p, th, bar, 6.0) }
    let key = if live { range(ui, id, &h, name, said, (v * 100.0).round(), (0.0, 100.0, 5.0), false).map(|k| k / 100.0) } else { None }; (if h.down { h.at.map(|a| ((a.x - r.left()) / r.width()).clamp(0.0, 1.0)) } else { key }, h.stop || h.click || key.is_some())
}
/// An upright slider that rests in the middle, from -`most` to `most`. `r` is the travel of its thumb.
#[allow(clippy::too_many_arguments)]
pub fn fader(ui: &Ui, p: &Painter, m: &mut Motion, th: &Theme, id: Id, name: &str, r: Rect, v: f32, most: f32, live: bool) -> (Option<f32>, bool, f32) {
    let h = sense(ui, id, r.expand2(vec2(18.0, 14.0)), live, Sense::click_and_drag()); let o = m.flag(id.with("o"), h.over, PRESS); let shown = if h.down { m.set(id.with("v"), v); v } else { m.to(id.with("v"), v, SNAP) }; let y = mix(r.center().y, r.top(), shown / most);
    let bar = Rect::from_center_size(r.center(), vec2(12.0, r.height() + 12.0)); mould(p, th, bar, 6.0, -1.0, 3.0); p.rect_filled(Rect::from_x_y_ranges(bar.shrink(3.0).x_range(), Rangef::new(y.min(r.center().y), y.max(r.center().y))), round(3.0), th.live);
    let t = Rect::from_center_size(pos2(r.center().x, y), vec2(34.0 + 3.0 * o, 20.0 + 2.0 * o)); mould(p, th, t, 10.0, 1.0, 3.5); p.hline(t.center().x - 6.0..=t.center().x + 6.0, t.center().y, Stroke::new(2.0, lerp(th.text2, th.mark, o.clamp(0.0, 1.0)))); if h.focus { ring(p, th, bar.expand2(vec2(8.0, 0.0)), 14.0) }
    let key = if live { range(ui, id, &h, name, &format!("{v:+.1} decibels"), v, (-most, most, 1.0), true) } else { None };
    // Half steps, and the middle is easy to find again.
    let at = if h.down { h.at.map(|a| { let x = ((r.center().y - a.y) / (r.height() * 0.5) * most).clamp(-most, most); if x.abs() < 0.7 { 0.0 } else { (x * 2.0).round() * 0.5 } }) } else { key }; (at, h.stop || h.click || key.is_some(), shown)
}
/// A turned knob in a ring-shaped groove. Drag up or right, or scroll over it.
#[allow(clippy::too_many_arguments)]
pub fn knob(ui: &Ui, p: &Painter, m: &mut Motion, th: &Theme, id: Id, c: Pos2, d: f32, v: f32, live: bool) -> (Option<f32>, bool) {
    use std::f32::consts::PI; let r = Rect::from_center_size(c, Vec2::splat(d)); let h = sense(ui, id, r, live, Sense::click_and_drag()); let o = m.flag(id.with("o"), h.over, SNAP); let shown = m.to(id.with("v"), v, SNAP); let at = |t: f32| PI * (0.75 + 1.5 * t);
    mould(p, th, r, d * 0.5, -1.0, 4.5); let rr = d * 0.5 - 5.5; let n = (shown * 48.0).ceil() as usize;
    if shown > 0.004 { let pts: Vec<Pos2> = (0..=n).map(|i| c + Vec2::angled(at(shown * i as f32 / n as f32)) * rr).collect(); let (a, b) = (pts[0], pts[n]); p.add(Shape::line(pts, Stroke::new(5.0, th.live))); p.circle_filled(a, 2.5, th.live); p.circle_filled(b, 2.5, th.live); }
    mould(p, th, Rect::from_center_size(c, Vec2::splat(d - 24.0)), d, 1.0 + 0.15 * o, 5.0); let q = c + Vec2::angled(at(shown)) * (d * 0.5 - 20.0); mould(p, th, Rect::from_center_size(q, Vec2::splat(8.0)), 4.0, -1.0, 1.6); if h.focus { ring(p, th, r, d * 0.5) }
    let pull = if h.down { ui.input(|i| i.pointer.delta().x - i.pointer.delta().y) / 170.0 } else { 0.0 }; let roll: f32 = if h.over { ui.input(|i| i.events.iter().map(|e| match e { Event::MouseWheel { unit, delta, .. } => if *unit == MouseWheelUnit::Point { delta.y / 400.0 } else { delta.y * 0.05 }, _ => 0.0 }).sum()) } else { 0.0 };
    let key = if live { range(ui, id, &h, "Volume", &format!("{:.0}%", v * 100.0), (v * 100.0).round(), (0.0, 100.0, 5.0), true).map(|k| k / 100.0) } else { None }; let by = pull + roll; (if by != 0.0 { Some((v + by).clamp(0.0, 1.0)) } else { key }, h.stop || roll != 0.0 || key.is_some())
}
/// An on/off key in a groove.
#[allow(clippy::too_many_arguments)]
pub fn switch(ui: &Ui, p: &Painter, m: &mut Motion, th: &Theme, id: Id, name: &str, r: Rect, on: bool, live: bool) -> bool {
    let h = hit(ui, id, r.expand(6.0), live); tag_on(ui, id, Role::Switch, name, on); let k = m.flag(id, on, PRESS); gl::soft(p, th, r, r.height() * 0.5, Soft { level: -1.0, depth: 3.5, shine: 1.0, fill: th.accent, fill_a: k.clamp(0.0, 1.0) });
    let s = r.height() - 8.0; mould(p, th, Rect::from_center_size(pos2(mix(r.left() + 4.0 + s * 0.5, r.right() - 4.0 - s * 0.5, k), r.center().y), Vec2::splat(s)), s, 1.0, 2.6); if h.focus { ring(p, th, r, r.height() * 0.5) } h.click
}
/// A single-line text input without any frame of its own.
#[allow(clippy::too_many_arguments)]
pub fn input(ui: &mut Ui, id: Id, name: &str, r: Rect, buf: &mut String, size: f32, weight: f32, th: &Theme, secret: bool) -> Response {
    let r = Rect::from_center_size(r.center(), vec2(r.width(), size * 1.4)); ui.visuals_mut().selection.bg_fill = alpha(th.accent, 0.4); ui.visuals_mut().text_cursor.stroke = Stroke::new((size * 0.08).max(2.0), th.mark); let c = th.text;
    let mut bold = move |ui: &Ui, s: &dyn TextBuffer, _: f32| { let fmt = TextFormat { font_id: FontId::new(size, script::face(s.as_str(), weight)), color: c, coords: VariationCoords::new([(b"wght", weight)]), ..Default::default() }; let mut j = LayoutJob::single_section(s.as_str().to_owned(), fmt); j.wrap.max_width = f32::INFINITY; ui.painter().layout_job(j) };
    let e = TextEdit::singleline(buf).id(id).password(secret).frame(Frame::NONE).margin(Margin::ZERO).font(FontId::proportional(size)).text_color(th.text).desired_width(r.width()).align(Align2::LEFT_CENTER); let e = ui.put(r, if secret { e } else { e.layouter(&mut bold) }); if reader() { ui.ctx().accesskit_node_builder(id, |n| n.set_label(name.to_owned())); } e
}
