//! The small player a Mac gets, in the same material and colours as the window: under the icon in the menu bar, and on the
//! lock screen. It has to work while the window is hidden, and without bringing Nyckel to the front. A window of egui's
//! can't, so the system draws this one.
use crate::{audio::Shared, color::{Lab, Palette, Theme, lerp}, covers, media::{Ask, Now}, motion::{self, Spec, Spring, mix}, widgets::{RUBIK, time}};
use crate::app::Repeat;
use block2::RcBlock;
use crossbeam_channel::Sender;
use egui::{Color32, Context};
use egui_phosphor::regular as ic;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::AnyObject, sel};
use objc2_app_kit::*;
use objc2_core_foundation::{CFData, CFNumber, CFRetained};
use objc2_core_graphics::{CGDisplayIsAsleep, CGMainDisplayID};
use objc2_core_text::{CTFont, CTFontDescriptor, CTFontManagerCreateFontDescriptorFromData};
use objc2_foundation::{NSAffineTransform, NSArray, NSAttributedString, NSDate, NSDictionary, NSDistributedNotificationCenter, NSNotificationSuspensionBehavior, NSPoint, NSRect, NSRunLoop, NSRunLoopCommonModes, NSSize, NSString, NSTimer};
use std::{cell::{Cell, OnceCell, RefCell}, path::PathBuf, ptr::NonNull, rc::Rc, sync::Arc, time::Instant};

/// The lock screen gets less of it: nothing there can open Nyckel, and nobody should quit it from there.
const WIDE: f64 = 336.0; const TALL: f64 = 322.0; const LOCKED: f64 = 252.0; const ROUND: f64 = 26.0;
/// The trough the song lies in, and the bars in it.
const TROUGH: NSRect = rect(20.0, 116.0, 296.0, 44.0); const WAVE: NSRect = rect(37.0, 123.0, 262.0, 30.0); const BAR: f64 = 2.5; const GAP: f64 = 2.5;
const COVER: NSRect = rect(20.0, 20.0, 80.0, 80.0); const WORDS: NSRect = rect(116.0, 18.0, 200.0, 84.0); const KEYS: f64 = 208.0;

const fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect { NSRect::new(NSPoint::new(x, y), NSSize::new(w, h)) }
fn around(x: f64, y: f64, w: f64, h: f64) -> NSRect { rect(x - w * 0.5, y - h * 0.5, w, h) }
fn grow(r: NSRect, d: f64) -> NSRect { rect(r.origin.x - d, r.origin.y - d, r.size.width + d * 2.0, r.size.height + d * 2.0) }
fn mid(r: NSRect) -> (f64, f64) { (r.origin.x + r.size.width * 0.5, r.origin.y + r.size.height * 0.5) }
fn holds(r: NSRect, p: NSPoint) -> bool { p.x >= r.origin.x && p.y >= r.origin.y && p.x < r.origin.x + r.size.width && p.y < r.origin.y + r.size.height }
fn ns(c: Color32, a: f32) -> Retained<NSColor> { let f = |v: u8| v as f64 / 255.0; NSColor::colorWithSRGBRed_green_blue_alpha(f(c.r()), f(c.g()), f(c.b()), a.clamp(0.0, 1.0) as f64) }
fn oval(r: NSRect, radius: f64) -> Retained<NSBezierPath> { let k = radius.min(r.size.width * 0.5).min(r.size.height * 0.5); NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, k, k) }
/// Draws something and then puts back whatever it changed about how things are drawn.
fn apart(f: impl FnOnce()) { NSGraphicsContext::saveGraphicsState_class(); f(); NSGraphicsContext::restoreGraphicsState_class() }

/// What can be pressed.
#[derive(Clone, Copy, PartialEq)]
enum What { Shuffle, Prev, Play, Next, Repeat, Open, Quit }
/// How far something stands out of the material, and whether the pointer is on it.
struct Key { what: What, at: NSRect, button: Retained<NSButton>, level: Spring, over: Spring }

struct Fonts { rubik: CFRetained<CTFontDescriptor>, line: Retained<NSFont>, fill: Retained<NSFont> }
impl Fonts {
    /// Both players share them, and they are only read once one of the two opens.
    fn get() -> Option<Rc<Fonts>> { thread_local! { static FONTS: OnceCell<Option<Rc<Fonts>>> = const { OnceCell::new() } } FONTS.with(|f| f.get_or_init(|| Fonts::load().map(Rc::new)).clone()) }
    fn load() -> Option<Fonts> {
        // SAFETY: all of this is plain font data that is built in.
        let open = |b: &'static [u8]| unsafe { CTFontManagerCreateFontDescriptorFromData(&CFData::from_static_bytes(b)) }; let plain = |v: egui_phosphor::Variant| open(v.font_bytes()).map(|d| font(&d, 100.0));
        Some(Fonts { rubik: open(RUBIK)?, line: plain(egui_phosphor::Variant::Regular)?, fill: plain(egui_phosphor::Variant::Fill)? })
    }
    fn rubik(&self, size: f64, weight: f64) -> Retained<NSFont> { const WGHT: i32 = i32::from_be_bytes(*b"wght"); let d = unsafe { self.rubik.copy_with_variation(&CFNumber::new_i32(WGHT), weight) }; font(&d, size) }
}
/// To the system, its two kinds of fonts are one and the same.
fn font(d: &CTFontDescriptor, size: f64) -> Retained<NSFont> { unsafe { let f = CTFont::with_font_descriptor(d, size, std::ptr::null()); Retained::retain(CFRetained::as_ptr(&f).as_ptr().cast::<NSFont>()).expect("a font") } }

/// The outline of an icon, with the middle of its box at zero, 100 points large.
fn outline(f: &NSFont, s: &str) -> Retained<NSBezierPath> {
    let p = NSBezierPath::bezierPath(); let mut u = [0u16; 2]; let n = s.encode_utf16().count().min(2); for (a, b) in u.iter_mut().zip(s.encode_utf16()) { *a = b } let mut g = [0u16; 2];
    // SAFETY: both have room for `n`.
    unsafe { let c = &*std::ptr::from_ref(f).cast::<CTFont>(); c.glyphs_for_characters(NonNull::from(&mut u).cast(), NonNull::from(&mut g).cast(), n as isize); }
    p.moveToPoint(NSPoint::ZERO); p.appendBezierPathWithCGGlyph_inFont(g[0], f); p
}

struct State {
    now: Now, dark: Option<bool>, calm: bool, wave: Option<Arc<Vec<f32>>>, art: Option<PathBuf>, cover: Option<Retained<NSImage>>, before: Option<Retained<NSImage>>,
    goal: Palette, pal: Palette, dk: Spring, swap: Spring, open: Spring, glyph: Spring, hot: Spring, rise: Spring, keys: Vec<Key>, last: Instant, head: f64, been_key: bool, drag: bool, moved: Instant, sent: Option<(Instant, f64)>,
}
pub struct Inside { lock: bool, locked: Cell<bool>, allowed: Cell<bool>, ctx: Context, ask: Sender<Ask>, sh: Arc<Shared>, seek: Retained<NSSlider>, words: Retained<NSTextField>, window: RefCell<Option<Retained<Window>>>, timer: RefCell<Option<Retained<NSTimer>>>, watch: RefCell<Option<Retained<AnyObject>>>, icon: RefCell<Option<Retained<NSStatusBarButton>>>, shut_at: Cell<Option<Instant>>, home: Cell<NSPoint>, s: RefCell<State> }

define_class!(
    // SAFETY: a panel asks nothing of its subclasses, and this one has no Drop.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "NyckelPanel"]
    #[ivars = bool]
    pub struct Window;

    impl Window {
        /// Without a title bar it would get no keys otherwise. On the lock screen they are for the password.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_be_key(&self) -> bool { *self.ivars() }
        /// Escape.
        #[unsafe(method(cancelOperation:))]
        fn cancel(&self, _: Option<&AnyObject>) { self.orderOut(None) }
    }
);

define_class!(
    // SAFETY: a view asks nothing of its subclasses, and this one has no Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "NyckelPlayer"]
    #[ivars = Inside]
    pub struct Player;

    impl Player {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool { true }
        #[unsafe(method(acceptsFirstResponder))]
        fn takes_keys(&self) -> bool { true }
        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _: Option<&NSEvent>) -> bool { true }
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) { self.paint() }
        /// The icon in the menu bar.
        #[unsafe(method(pressed:))]
        fn pressed(&self, _: Option<&AnyObject>) { self.toggle() }
        #[unsafe(method(picked:))]
        fn picked(&self, b: &NSButton) { let k = b.tag() as usize; let what = self.ivars().s.borrow().keys.get(k).map(|k| k.what); if let Some(w) = what { self.does(w) } }
        #[unsafe(method(sought:))]
        fn sought(&self, x: &NSSlider) {
            // A busy slider can be behind when the button is let go, so what counts is where that was. Keys have no such place.
            let up = NSApplication::sharedApplication(self.mtm()).currentEvent().filter(|e| e.r#type() == NSEventType::LeftMouseUp).map(|e| self.convertPoint_fromView(e.locationInWindow(), None).x);
            let (uid, to) = { let mut s = self.ivars().s.borrow_mut(); let to = up.map_or(x.doubleValue(), |at| ((at - WAVE.origin.x) / WAVE.size.width).clamp(0.0, 1.0) * s.now.secs.max(1.0) as f64); s.sent = Some((Instant::now(), to)); (s.now.uid, to) }; self.asks(Ask::Goto(uid, to as f32))
        }
        #[unsafe(method(tick:))]
        fn tick(&self, _: &NSTimer) { self.step() }
        #[unsafe(method(screenLocked:))]
        fn screen_locked(&self, _: Option<&AnyObject>) { self.ivars().locked.set(true); self.greet() }
        #[unsafe(method(screenUnlocked:))]
        fn screen_unlocked(&self, _: Option<&AnyObject>) { self.ivars().locked.set(false); self.shut() }
        #[unsafe(method(keyDown:))]
        fn key(&self, e: &NSEvent) { match e.keyCode() { 49 => self.does(What::Play), 53 => self.shut(), 123 => self.asks(Ask::Skip(-5.0)), 124 => self.asks(Ask::Skip(5.0)), _ => {} } }
    }
);

impl Player {
    /// `lock` makes the one for the lock screen, which comes and goes by itself.
    pub fn new(m: MainThreadMarker, ctx: Context, ask: Sender<Ask>, sh: Arc<Shared>, lock: bool) -> Retained<Player> {
        // SAFETY: the targets are set below, once there is something to aim at.
        let seek = unsafe { NSSlider::sliderWithValue_minValue_maxValue_target_action(0.0, 0.0, 1.0, None, None, m) }; let words = NSTextField::labelWithString(&NSString::from_str(""), m); let still = Spring::default();
        let s = State { now: Now::default(), dark: None, calm: false, wave: None, art: None, cover: None, before: None, goal: Palette::default(), pal: Palette::default(), dk: still, swap: Spring::at(1.0), open: still, glyph: still, hot: still, rise: still, keys: vec![], last: Instant::now(), head: 0.0, been_key: false, drag: false, moved: Instant::now(), sent: None };
        let i = Inside { lock, locked: Cell::new(false), allowed: Cell::new(!lock), ctx, ask, sh, seek, words, window: RefCell::default(), timer: RefCell::default(), watch: RefCell::default(), icon: RefCell::default(), shut_at: Cell::new(None), home: Cell::new(NSPoint::ZERO), s: RefCell::new(s) };
        let this = Self::alloc(m).set_ivars(i); let v: Retained<Player> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, WIDE, if lock { LOCKED } else { TALL })] }; if !lock { return v }
        // There is no call to ask about the lock screen, but this is said to whoever listens.
        let c = NSDistributedNotificationCenter::defaultCenter(); for (name, what) in [("com.apple.screenIsLocked", sel!(screenLocked:)), ("com.apple.screenIsUnlocked", sel!(screenUnlocked:))] { unsafe { c.addObserver_selector_name_object_suspensionBehavior(&v, what, Some(&NSString::from_str(name)), None, NSNotificationSuspensionBehavior::DeliverImmediately) } } v
    }
    /// It won't be needed any more.
    pub fn end(&self) { self.allow(false); unsafe { NSDistributedNotificationCenter::defaultCenter().removeObserver(self) } }
    fn tall(&self) -> f64 { if self.ivars().lock { LOCKED } else { TALL } }
    /// The system's own buttons and slider lie unseen on top of what is drawn. They bring the keyboard, the screen reader and the feel along.
    fn furnish(&self, m: MainThreadMarker) {
        let i = self.ivars(); let x = WIDE * 0.5; let (open, quit) = (self.pill(What::Open), self.pill(What::Quit)); let y = TALL - 20.0 - 40.0;
        let all = [(What::Shuffle, around(x - 116.0, KEYS, 40.0, 40.0)), (What::Prev, around(x - 62.0, KEYS, 42.0, 42.0)), (What::Play, around(x, KEYS, 56.0, 56.0)), (What::Next, around(x + 62.0, KEYS, 42.0, 42.0)), (What::Repeat, around(x + 116.0, KEYS, 40.0, 40.0)), (What::Open, rect(20.0, y, open, 40.0)), (What::Quit, rect(WIDE - 20.0 - quit, y, quit, 40.0))];
        i.words.setFrame(WORDS); i.words.setAlphaValue(0.0); self.addSubview(&i.words);
        // A slider's value moves by half its handle less at either end. This puts the handle's middle where the song is.
        let knob = 20.0; i.seek.setFrame(rect(WAVE.origin.x - knob * 0.5, TROUGH.origin.y, WAVE.size.width + knob, TROUGH.size.height)); i.seek.setAlphaValue(0.0); i.seek.setContinuous(false); i.seek.setAccessibilityLabel(Some(&NSString::from_str("Position")));
        // SAFETY: `sought:` takes a slider and `picked:` a button, and the view outlives what lies in it.
        unsafe { i.seek.setTarget(Some(self)); i.seek.setAction(Some(sel!(sought:))) }
        let keys = all.into_iter().filter(|(w, _)| !i.lock || !matches!(w, What::Open | What::Quit)).enumerate().map(|(n, (what, at))| {
            let b = unsafe { NSButton::buttonWithTitle_target_action(&NSString::from_str(""), Some(self), Some(sel!(picked:)), m) }; b.setTransparent(true); b.setBordered(false); b.setTag(n as isize); b.setFrame(at); self.addSubview(&b);
            Key { what, at, button: b, level: Spring::default(), over: Spring::default() }
        }).collect(); self.addSubview(&i.seek); i.s.borrow_mut().keys = keys
    }
    fn asks(&self, a: Ask) { let i = self.ivars(); let _ = i.ask.send(a); i.ctx.request_repaint() }
    fn does(&self, w: What) {
        let (n, loaded) = { let s = self.ivars().s.borrow(); (s.now.clone(), s.now.uid > 0) }; if !loaded && !matches!(w, What::Open | What::Quit) { return }
        match w {
            What::Shuffle => self.asks(Ask::Shuffle(!n.shuffle)), What::Prev => self.asks(Ask::Prev), What::Play => self.asks(Ask::Toggle), What::Next => self.asks(Ask::Next),
            What::Repeat => self.asks(Ask::Loop(match n.repeat { Repeat::Off => Repeat::All, Repeat::All => Repeat::One, Repeat::One => Repeat::Off })),
            // A window of a hidden program can't come to the front by itself.
            What::Open => { self.shut(); NSApplication::sharedApplication(self.mtm()).unhide(None); self.asks(Ask::Raise) }
            What::Quit => { self.shut(); self.asks(Ask::Quit) }
        }
    }
    /// What each button is called, and which of them there is a use for.
    fn name(&self) {
        let i = self.ivars(); let s = i.s.borrow(); let n = &s.now; let loaded = n.uid > 0;
        for k in &s.keys {
            let (name, on) = match k.what { What::Shuffle => (if n.shuffle { "Shuffle, on" } else { "Shuffle" }, loaded), What::Prev => ("Previous", loaded && n.prev), What::Play => (if n.playing { "Pause" } else { "Play" }, loaded), What::Next => ("Next", loaded && n.next), What::Repeat => (match n.repeat { Repeat::Off => "Repeat", Repeat::All => "Repeating the queue", Repeat::One => "Repeating this song" }, loaded), What::Open => ("Open Nyckel", true), What::Quit => ("Quit Nyckel", true) };
            let name = NSString::from_str(name); k.button.setAccessibilityLabel(Some(&name)); k.button.setEnabled(on); if !matches!(k.what, What::Open | What::Play) { k.button.setToolTip(Some(&name)) }
        }
        let (title, by) = said(n); let all = if by.is_empty() { title } else { format!("{title}, {by}") }; let all = NSString::from_str(&all); i.words.setStringValue(&all); i.words.setToolTip(Some(&all)); i.seek.setHidden(!loaded || n.secs <= 0.0); i.seek.setMaxValue(n.secs.max(1.0) as f64)
    }

    /// `dark` is `None` when that is up to the system. `wave` is how loud the song is along the way, once that is known.
    pub fn say(&self, n: &Now, dark: Option<bool>, wave: Option<Arc<Vec<f32>>>) {
        let i = self.ivars(); let mut s = i.s.borrow_mut(); let same = s.now == *n && s.dark == dark && s.wave.as_ref().map(Arc::as_ptr) == wave.as_ref().map(Arc::as_ptr); if same { return }
        if s.now.uid != n.uid || s.wave.is_none() { s.rise = Spring::default() } s.now = n.clone(); s.dark = dark; s.wave = wave; s.moved = Instant::now(); drop(s); if self.is_open() { self.dress(); self.name(); self.setNeedsDisplay(true); if let Some(t) = &*i.timer.borrow() { t.setFireDate(&NSDate::now()) } } if i.locked.get() { self.greet() }
    }
    /// Gets the cover and its colours. Only while someone is looking, so a closed panel costs nothing.
    fn dress(&self) {
        let mut s = self.ivars().s.borrow_mut(); if s.art == s.now.art { return } s.art = s.now.art.clone(); s.before = s.cover.take(); s.swap = Spring::default();
        if let Some(f) = s.art.clone() { s.cover = NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(&f.to_string_lossy())); if let Some(p) = covers::colours(&f) { s.goal = p } }
    }

    fn is_open(&self) -> bool { self.ivars().timer.borrow().is_some() }
    pub fn icon(&self, b: Option<Retained<NSStatusBarButton>>) { if b.is_none() { self.shut() } *self.ivars().icon.borrow_mut() = b }
    fn toggle(&self) {
        if self.is_open() { return self.shut() }
        // The click that closed it by landing outside may have been on the icon, and shouldn't open it again.
        if self.ivars().shut_at.get().is_some_and(|t| t.elapsed().as_millis() < 250) { return } self.open()
    }
    pub fn allow(&self, on: bool) { let i = self.ivars(); i.allowed.set(on); if !on { self.shut() } else if i.locked.get() { self.greet() } }
    /// Comes up on the lock screen if there is music, and then stays until there is nothing left to control.
    fn greet(&self) {
        let i = self.ivars(); let (on, plays) = { let s = i.s.borrow(); (s.now.uid > 0, s.now.playing) }; if self.is_open() { return if !on { self.shut() } } if !plays || !i.allowed.get() { return } let m = self.mtm(); let Some(screen) = NSScreen::screens(m).firstObject() else { return };
        let w = i.window.borrow_mut().get_or_insert_with(|| self.frame_it(m)).clone(); let r = screen.frame(); i.home.set(NSPoint::new(r.origin.x + (r.size.width - WIDE) * 0.5, r.origin.y + (r.size.height - LOCKED) * 0.5)); self.come(&w);
        if !sky::raise(&w) { eprintln!("no player on this Mac's lock screen"); self.shut(); i.allowed.set(false) }
    }
    fn open(&self) {
        let i = self.ivars(); let m = self.mtm(); let Some(b) = i.icon.borrow().clone() else { return }; let Some(bar) = b.window() else { return };
        let w = i.window.borrow_mut().get_or_insert_with(|| self.frame_it(m)).clone();
        // Under the middle of the icon, but never off the screen.
        let at = bar.convertRectToScreen(b.convertRect_toView(b.bounds(), None)); let room = bar.screen().or_else(|| NSScreen::mainScreen(m)).map_or(rect(0.0, 0.0, 1e4, 1e4), |s| s.frame());
        let x = (at.origin.x + at.size.width * 0.5 - WIDE * 0.5).min(room.origin.x + room.size.width - WIDE - 10.0).max(room.origin.x + 10.0); i.home.set(NSPoint::new(x, at.origin.y - 8.0 - TALL));
        self.come(&w); w.makeKeyWindow(); w.makeFirstResponder(Some(self)); b.highlight(true);
        let me = self.retain(); let away = RcBlock::new(move |_: NonNull<NSEvent>| me.shut()); *i.watch.borrow_mut() = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown, &away)
    }
    /// Comes in, and keeps up with the music from then on.
    fn come(&self, w: &Window) {
        let i = self.ivars(); let calm = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion(); if i.s.borrow().keys.is_empty() { self.furnish(self.mtm()) } self.dress(); self.name();
        { let mut s = i.s.borrow_mut(); s.calm = calm; s.pal = s.goal; s.dk = Spring::at(self.dark(&s) as u8 as f32); s.swap = Spring::at(1.0); s.before = None; s.open = Spring::at(if calm { 1.0 } else { 0.0 }); s.glyph = Spring::at(s.now.playing as u8 as f32); s.last = Instant::now(); s.moved = s.last; s.been_key = false; for k in &mut s.keys { k.level = Spring::at(rest(k.what)); k.over = Spring::default() } }
        self.place(w); w.orderFrontRegardless(); w.invalidateShadow();
        // SAFETY: `tick:` takes a timer, and closing the panel ends it.
        let t = unsafe { NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(1.0 / 60.0, self, sel!(tick:), None, true) }; unsafe { NSRunLoop::currentRunLoop().addTimer_forMode(&t, NSRunLoopCommonModes) } *i.timer.borrow_mut() = Some(t)
    }
    fn retain(&self) -> Retained<Player> { unsafe { Retained::retain(std::ptr::from_ref(self).cast_mut()) }.expect("still here") }
    pub fn shut(&self) {
        let i = self.ivars(); let Some(t) = i.timer.borrow_mut().take() else { return }; t.invalidate(); i.shut_at.set(Some(Instant::now()));
        // SAFETY: it came from the call that starts one, and goes only once.
        if let Some(w) = i.watch.borrow_mut().take() { unsafe { NSEvent::removeMonitor(&w) } } if let Some(w) = &*i.window.borrow() { w.orderOut(None) } if let Some(b) = &*i.icon.borrow() { b.highlight(false) }
    }
    fn frame_it(&self, m: MainThreadMarker) -> Retained<Window> {
        // A panel like this takes keys and clicks without its program coming to the front, and so without the hidden window.
        let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel; let w = Window::alloc(m).set_ivars(!self.ivars().lock); let w: Retained<Window> = unsafe { msg_send![super(w), initWithContentRect: rect(0.0, 0.0, WIDE, self.tall()), styleMask: style, backing: NSBackingStoreType::Buffered, defer: true] };
        // SAFETY: it belongs to this side, which lets go of it by itself.
        unsafe { w.setReleasedWhenClosed(false) } w.setTitle(&NSString::from_str("Nyckel")); w.setOpaque(false); w.setBackgroundColor(Some(&NSColor::clearColor())); w.setHasShadow(true); w.setLevel(NSPopUpMenuWindowLevel); w.setCanHide(false); w.setHidesOnDeactivate(false); w.setAnimationBehavior(NSWindowAnimationBehavior::None);
        w.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary | NSWindowCollectionBehavior::IgnoresCycle); w.setContentView(Some(self)); w
    }
    fn place(&self, w: &Window) { let i = self.ivars(); let (o, h) = (i.s.borrow().open.x.clamp(0.0, 1.0) as f64, i.home.get()); w.setAlphaValue(o); w.setFrameOrigin(NSPoint::new(h.x, h.y + (1.0 - o) * 8.0)) }
    fn dark(&self, s: &State) -> bool {
        s.dark.unwrap_or_else(|| { let (l, d) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) }; NSApplication::sharedApplication(self.mtm()).effectiveAppearance().bestMatchFromAppearancesWithNames(&NSArray::from_slice(&[l, d])).is_some_and(|n| *n == *d) })
    }

    /// One sixtieth of a second. Only draws if something looks different.
    fn step(&self) {
        let i = self.ivars(); let Some(w) = i.window.borrow().clone() else { return }; let key = w.isKeyWindow(); let gone = { let mut s = i.s.borrow_mut(); s.been_key |= key; s.been_key && !key }; if gone || !w.isVisible() { return self.shut() }
        // The system turns it off again after a click.
        if let Some(b) = &*i.icon.borrow() && !b.isHighlighted() { b.highlight(true) }
        let at = self.convertPoint_fromView(w.mouseLocationOutsideOfEventStream(), None); let (opening, moved, passed) = self.follow(at); if opening { self.place(&w) } if moved || passed { self.setNeedsDisplay(true) } if moved { i.s.borrow_mut().moved = Instant::now() }
        // Looks less often once nothing is going on, and hardly at all while the screen is off. A Mac can stay locked for days.
        let still = i.s.borrow().moved.elapsed().as_millis() > 400; let next = if i.lock && CGDisplayIsAsleep(CGMainDisplayID()) { 2.0 } else if still { if i.lock { 0.15 } else { 0.05 } } else { 0.0 }; if next > 0.0 && let Some(t) = &*i.timer.borrow() { t.setFireDate(&NSDate::dateWithTimeIntervalSinceNow(next)) }
    }
    /// Moves everything on by one step. Tells whether the panel is still coming in, whether anything else is on the move, and whether the song has got any further.
    fn follow(&self, at: NSPoint) -> (bool, bool, bool) {
        let i = self.ivars(); let held = NSEvent::pressedMouseButtons() & 1 == 1; let pos = i.sh.pos() as f64; let mut s = i.s.borrow_mut(); let s = &mut *s; let dt = s.last.elapsed().as_secs_f32().min(0.05); s.last = Instant::now(); let calm = s.calm; let moved = Cell::new(false);
        let go = |x: &mut Spring, to: f32, by: Spec| { let more = if calm { let m = x.x != to; *x = Spring::at(to); m } else { x.step(to, by, dt) }; moved.set(moved.get() | more) };
        for k in &mut s.keys {
            let on = k.button.isEnabled(); let over = on && holds(k.at, at); let down = on && k.button.isHighlighted(); let sunk = match k.what { What::Shuffle => s.now.shuffle, What::Repeat => s.now.repeat != Repeat::Off, _ => false };
            let to = if down { -1.0 } else if sunk { if over { -0.65 } else { -0.85 } } else if over { 1.15 } else if k.what == What::Play && s.now.playing { 0.55 } else { rest(k.what) }; go(&mut k.level, to, motion::PRESS); go(&mut k.over, over as u8 as f32, motion::SNAP)
        }
        let live = !i.seek.isHidden(); let near = live && holds(TROUGH, at); s.drag = live && held && (s.drag || near); go(&mut s.hot, (near || s.drag) as u8 as f32, motion::SNAP); go(&mut s.glyph, s.now.playing as u8 as f32, motion::SNAP); go(&mut s.swap, 1.0, motion::SOFT); go(&mut s.rise, s.wave.is_some() as u8 as f32, motion::SOFT);
        let was = s.open.x; go(&mut s.open, 1.0, motion::SNAP); let dark = self.dark(s); go(&mut s.dk, dark as u8 as f32, motion::SOFT); let goal = s.goal; if s.pal.approach(&goal, if calm { 1.0 } else { 1.0 - (-dt * 4.2).exp() }) { moved.set(true) } if s.swap.x > 0.995 { s.before = None }
        // While it is being dragged the slider knows best, and otherwise the music does, once it has got to where it was sent.
        let secs = s.now.secs.max(1.0) as f64; if s.sent.is_some_and(|(t, to)| t.elapsed().as_millis() > 1500 || (pos - to).abs() < 1.0) { s.sent = None }
        let head = if s.drag { i.seek.doubleValue() } else { s.sent.map_or(pos, |x| x.1) }.clamp(0.0, secs); if !s.drag { i.seek.setDoubleValue(head) }
        let passed = head as u32 != s.head as u32 || (!i.lock || s.drag) && (head - s.head).abs() / secs * WAVE.size.width * 2.0 > 1.0; if passed { s.head = head; i.seek.setAccessibilityValueDescription(Some(&NSString::from_str(&format!("{} of {}", time(head as f32), time(secs as f32))))) }
        (was != s.open.x, moved.get(), passed)
    }

    // ---- looks -----------------------------------------------------------------------------------
    fn style(&self, size: f64, weight: f64, c: &NSColor, align: NSTextAlignment, rows: usize) -> Retained<NSDictionary<NSString, AnyObject>> {
        let f = Fonts::get().map_or_else(|| NSFont::systemFontOfSize(size), |f| f.rubik(size, weight)); let p = NSMutableParagraphStyle::new(); p.setAlignment(align); p.setLineBreakMode(if rows == 1 { NSLineBreakMode::ByTruncatingTail } else { NSLineBreakMode::ByWordWrapping });
        // SAFETY: these are the kinds of values that go with these names.
        unsafe { NSDictionary::from_slices::<NSString>(&[NSFontAttributeName, NSForegroundColorAttributeName, NSParagraphStyleAttributeName], &[&*f as &AnyObject, c as &AnyObject, &**p as &AnyObject]) }
    }
    /// How large a text is in `wide` points and at most `rows` lines.
    fn measure(&self, s: &str, size: f64, weight: f64, wide: f64, rows: usize) -> NSSize {
        let a = unsafe { NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &NSString::from_str(s), Some(&self.style(size, weight, &NSColor::blackColor(), NSTextAlignment::Left, rows))) }; let r = a.boundingRectWithSize_options_context(NSSize::new(wide, size * 1.3 * rows as f64 + 1.0), HOW, None); NSSize::new(r.size.width.ceil(), r.size.height.ceil())
    }
    #[allow(clippy::too_many_arguments)]
    fn text(&self, s: &str, r: NSRect, size: f64, weight: f64, c: &NSColor, align: NSTextAlignment, rows: usize) {
        let a = unsafe { NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &NSString::from_str(s), Some(&self.style(size, weight, c, align, rows))) }; a.drawWithRect_options_context(r, HOW, None)
    }
    /// Digits in fixed cells, so running times don't jitter. `right` puts the end of it at `x`.
    fn clock(&self, secs: f32, x: f64, y: f64, right: bool, c: &NSColor) {
        let (size, s) = (12.0, time(secs)); let w = |c: char| if c == ':' { size * 0.30 } else { size * 0.62 }; let all: f64 = s.chars().map(w).sum(); let mut x = if right { x - all } else { x };
        for ch in s.chars() { self.text(ch.encode_utf8(&mut [0; 4]), rect(x - 4.0, y - size * 0.65, w(ch) + 8.0, size * 1.3), size, 460.0, c, NSTextAlignment::Center, 1); x += w(ch) }
    }
    fn icon_at(&self, s: &str, (x, y): (f64, f64), size: f64, c: &NSColor, fill: bool) {
        let Some(f) = Fonts::get() else { return }; let f = if fill { &f.fill } else { &f.line }; let (cx, cy) = mid(outline(f, ic::CIRCLE).bounds()); let p = outline(f, s); let t = NSAffineTransform::transform(); t.translateXBy_yBy(x, y); t.scaleXBy_yBy(size / 100.0, -size / 100.0); t.translateXBy_yBy(-cx, -cy); p.transformUsingAffineTransform(&t); c.setFill(); p.fill()
    }
    fn pill(&self, w: What) -> f64 { let (_, s) = label(w); (self.measure(s, 13.5, 620.0, 300.0, 1).width + 20.0 + 32.0).ceil() }

    /// A shape in the material, as in the window: raised it casts a shadow and catches light, pressed in it is the other way round.
    #[allow(clippy::too_many_arguments)]
    fn mould(&self, th: &Theme, r: NSRect, radius: f64, level: f32, depth: f64, fill: Option<Color32>, a: f32) {
        let (up, dn) = (level.max(0.0), (-level).max(0.0)); let shape = oval(r, radius); let face = fill.unwrap_or_else(|| self.face(th, mid(r))); let far = grow(r, 60.0);
        let cast = |c: Color32, a: f32, d: f64, blur: f64, p: &NSBezierPath| { let s = NSShadow::new(); s.setShadowColor(Some(&ns(c, a))); s.setShadowOffset(NSSize::new(d, -d)); s.setShadowBlurRadius(blur); s.set(); ns(face, 1.0).setFill(); p.fill() };
        if up > 0.01 { let e = depth * up as f64; let k = (up * 1.5).min(1.0) * a; apart(|| { let hole = NSBezierPath::bezierPathWithRect(far); hole.appendBezierPath(&shape); hole.setWindingRule(NSWindingRule::EvenOdd); hole.addClip(); cast(th.shade, th.shade_a * k, e * 0.707, e * 1.9 + 0.6, &shape); cast(th.shine, th.shine_a * k, -e * 0.707, e * 1.9 + 0.6, &shape) }) }
        if let Some(c) = fill { ns(c, a).setFill(); shape.fill() }
        // The face leans toward the light a little, and its edge catches it.
        if up > 0.01 { let k = up * a * if fill.is_some() { 0.16 } else { 0.10 }; if let Some(g) = NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &ns(Color32::WHITE, k), &ns(Color32::WHITE, 0.0)) { g.drawInBezierPath_angle(&shape, 45.0) } apart(|| { shape.addClip(); let rim = oval(rect(r.origin.x + 0.8, r.origin.y + 0.8, r.size.width, r.size.height), radius); rim.appendBezierPath(&shape); rim.setWindingRule(NSWindingRule::EvenOdd); ns(Color32::WHITE, up * a * mix(0.55, 0.16, th.dark)).setFill(); rim.fill() }) }
        if dn > 0.01 { let q = depth * dn as f64; let k = (dn * 1.4).min(1.0) * a; let deep = fill.map_or(th.shade, |f| f.gamma_multiply(0.45).to_opaque()); apart(|| { shape.addClip(); ns(deep, 0.10 * k).setFill(); shape.fill(); let hole = NSBezierPath::bezierPathWithRect(far); hole.appendBezierPath(&shape); hole.setWindingRule(NSWindingRule::EvenOdd); cast(deep, if fill.is_some() { 0.55 } else { th.shade_a } * k, q * 0.707, q * 1.9 + 0.6, &hole); if fill.is_none() { cast(th.shine, th.shine_a * 0.85 * k, -q * 0.707, q * 1.9 + 0.6, &hole) } }) }
    }
    /// The colour of the material somewhere on the panel.
    fn face(&self, th: &Theme, (x, y): (f64, f64)) -> Color32 { let t = ((x / WIDE + y / self.tall()) * 0.5) as f32; ground(th, 0).mix(ground(th, 1), t).color() }

    fn paint(&self) {
        let i = self.ivars(); let s = i.s.borrow(); let th = Theme::new(&s.pal, s.dk.x.clamp(0.0, 1.0)); let th = &th; let n = &s.now; let loaded = n.uid > 0; let (ink, ink2, ink3) = (ns(th.text, 1.0), ns(th.text2, 1.0), ns(th.text3, 1.0));
        let all = rect(0.0, 0.0, WIDE, self.tall()); let card = oval(all, ROUND); card.addClip();
        if let Some(g) = NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &ns(ground(th, 0).color(), 1.0), &ns(ground(th, 1).color(), 1.0)) { g.drawInBezierPath_angle(&card, 45.0) }
        let edge = oval(grow(all, -0.5), ROUND - 0.5); edge.setLineWidth(1.0); ns(th.shine, mix(0.8, 0.55, th.dark)).setStroke(); edge.stroke();

        // The cover, with the last one going away underneath.
        self.mould(th, COVER, 18.0, 1.0, 7.0, None, 1.0); let k = s.swap.x.clamp(0.0, 1.0);
        apart(|| { oval(COVER, 18.0).addClip(); let show = |x: &Option<Retained<NSImage>>, a: f32| match x {
            Some(p) => { let z = p.size(); let w = z.width.min(z.height); unsafe { p.drawInRect_fromRect_operation_fraction_respectFlipped_hints(COVER, rect((z.width - w) * 0.5, (z.height - w) * 0.5, w, w), NSCompositingOperation::SourceOver, a as f64, true, None) } }
            None => { ns(th.stage[1].color(), a).setFill(); NSBezierPath::fillRect(COVER); self.icon_at(ic::MUSIC_NOTE, mid(COVER), 32.0, &ns(th.text3, a * 0.8), true) }
        }; if k < 1.0 { show(&s.before, 1.0) } show(&s.cover, k) });

        let (title, by) = said(n); let (tw, th1) = (WORDS.size.width, 17.0); let t = self.measure(&title, th1, 640.0, tw, 2); let b = if by.is_empty() { NSSize::ZERO } else { self.measure(&by, 13.5, 440.0, tw, if loaded { 1 } else { 2 }) }; let y = mid(COVER).1 - (t.height + 3.0 + b.height) * 0.5;
        self.text(&title, rect(WORDS.origin.x, y, tw, t.height), th1, 640.0, &ink, NSTextAlignment::Left, 2); if !by.is_empty() { self.text(&by, rect(WORDS.origin.x, y + t.height + 3.0, tw, b.height), 13.5, 440.0, &ink2, NSTextAlignment::Left, if loaded { 1 } else { 2 }) }

        // The song.
        self.mould(th, TROUGH, 22.0, -1.0, 4.5, None, 1.0); let radio = loaded && n.secs <= 0.0; let hot = s.hot.x.clamp(0.0, 1.0); let (l, w, cy) = (WAVE.origin.x, WAVE.size.width, mid(WAVE).1); let secs = n.secs.max(1.0) as f64; let head = if loaded && !radio { (s.head / secs).clamp(0.0, 1.0) * w } else { 0.0 };
        let bars = ((w + GAP) / (BAR + GAP)) as usize; let rise = s.rise.x.clamp(0.0, 1.0); let quiet = ns(th.text, 0.24 + 0.10 * hot); let done = ns(th.live, 1.0);
        for j in 0..bars {
            let x = j as f64 * (BAR + GAP); let v = s.wave.as_ref().filter(|v| !v.is_empty()).map_or(0.0, |v| { let (a, b) = (j * v.len() / bars, ((j + 1) * v.len() / bars).max(j * v.len() / bars + 1).min(v.len())); v[a.min(b - 1)..b].iter().sum::<f32>() / (b - a.min(b - 1)) as f32 }) * rise; let h = (WAVE.size.height * v.clamp(0.0, 1.0) as f64).max(3.0);
            if x < head { &done } else { &quiet }.setFill(); oval(rect(l + x, cy - h * 0.5, BAR, h), BAR * 0.5).fill()
        }
        if hot > 0.01 && !radio { let d = 12.0 * hot as f64; self.mould(th, around(l + head, cy, d, d), d, hot, 2.5, Some(th.accent), hot) }
        if radio { self.text("Live", rect(20.0, 165.0, 296.0, 16.0), 12.0, 580.0, &ns(th.mark, 1.0), NSTextAlignment::Center, 1) } else if loaded { let bold = if s.drag { &ink } else { &ink2 }; self.clock(s.head as f32, 26.0, 172.0, false, bold); self.clock((secs - s.head) as f32, WIDE - 26.0, 172.0, true, &ink3) }

        for k in &s.keys {
            let on = k.button.isEnabled(); let a = if on { 1.0 } else { 0.38 }; let (lv, o) = (k.level.x.clamp(-1.15, 1.3), k.over.x.clamp(0.0, 1.0)); let c = mid(k.at); let r = k.at.size.height * 0.5; let sunk = match k.what { What::Shuffle => n.shuffle, What::Repeat => n.repeat != Repeat::Off, _ => false };
            let col = ns(lerp(th.text2, th.text, o), a); let col = if sunk { ns(th.mark, a) } else { col };
            match k.what {
                // Its two halves overlap, so what is out of use pales by its colour rather than by letting things through.
                What::Play => { let d = 56.0 * (1.0 + 0.04 * o as f64); let body = lerp(self.face(th, c), th.accent, a); self.mould(th, around(c.0, c.1, d, d), d * 0.5, if on { lv } else { 0.4 }, 6.2, Some(body), 1.0); play(c, 16.8, s.glyph.x.clamp(0.0, 1.0) as f64, &ns(lerp(body, th.on_accent, a), 1.0)) }
                What::Open | What::Quit => { let (g, name) = label(k.what); self.mould(th, k.at, r, lv, 4.6, None, 1.0); let x = k.at.origin.x + 16.0; self.icon_at(g, (x + 7.0, c.1), 16.0, &col, false); self.text(name, rect(x + 20.0, c.1 - 9.0, k.at.size.width - 32.0, 18.0), 13.5, 620.0, &col, NSTextAlignment::Left, 1) }
                _ => { let (g, size) = match k.what { What::Shuffle => (ic::SHUFFLE, 18.0), What::Prev => (ic::SKIP_BACK, 20.0), What::Next => (ic::SKIP_FORWARD, 20.0), _ => (if n.repeat == Repeat::One { ic::REPEAT_ONCE } else { ic::REPEAT }, 18.0) }; self.mould(th, k.at, r, lv, 4.2, None, a); self.icon_at(g, c, size * (1.0 + 0.05 * lv as f64), &col, false) }
            }
            // The keyboard is on it.
            if self.window().and_then(|w| w.firstResponder()).is_some_and(|f| std::ptr::addr_eq(&*f, &*k.button)) { let p = oval(grow(k.at, 3.0), r + 3.0); p.setLineWidth(2.0); ns(th.mark, 1.0).setStroke(); p.stroke() }
        }
        // A groove between the music and Nyckel itself.
        if i.lock { return }
        let y = TALL - 20.0 - 40.0 - 14.0; let line = |y: f64, c: Color32, a: f32| { ns(c, a).setFill(); NSBezierPath::fillRect(rect(20.0, y, WIDE - 40.0, 1.0)) }; line(y, th.shade, th.shade_a * 0.55); line(y + 1.0, th.shine, th.shine_a * 0.7)
    }
}
/// Puts a window on the lock screen. macOS shows no music there, and has no official way for a program to add it. So
/// this looks up what the system's own notifications use there. If that is ever gone, there is just no player.
mod sky {
    use super::Window;
    use objc2_foundation::{NSArray, NSNumber, NSProcessInfo};
    use std::{cell::Cell, ffi::{CStr, c_char, c_int, c_void}};
    unsafe extern "C" { fn dlopen(path: *const c_char, how: c_int) -> *mut c_void; fn dlsym(from: *mut c_void, name: *const c_char) -> *mut c_void; }
    type Numbers = *const NSArray<NSNumber>;
    /// Where notifications go while the screen is locked: just in front of it.
    const LEVEL: c_int = 400;

    thread_local! { static SPACE: Cell<u64> = const { Cell::new(0) } }

    pub fn raise(w: &Window) -> bool {
        // Before macOS 14 the password sat in the middle, where this goes.
        if NSProcessInfo::processInfo().operatingSystemVersion().majorVersion < 14 { return false }
        // SAFETY: these have looked like this for as long as they have been around, and nothing is called that isn't there. Only the
        // first two answer: what the others seem to return is left over from something else on some Macs.
        unsafe {
            let lib = dlopen(c"/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight".as_ptr(), 1); if lib.is_null() { return false } let get = |n: &CStr| { let f = dlsym(lib, n.as_ptr()); (!f.is_null()).then_some(f) };
            let (Some(me), Some(make), Some(lift), Some(show), Some(add)) = (get(c"SLSMainConnectionID"), get(c"SLSSpaceCreate"), get(c"SLSSpaceSetAbsoluteLevel"), get(c"SLSShowSpaces"), get(c"SLSSpaceAddWindowsAndRemoveFromSpaces")) else { return false };
            let me: extern "C" fn() -> c_int = std::mem::transmute(me); let make: extern "C" fn(c_int, c_int, c_int) -> u64 = std::mem::transmute(make); let lift: extern "C" fn(c_int, u64, c_int) = std::mem::transmute(lift); let show: extern "C" fn(c_int, Numbers) = std::mem::transmute(show); let add: extern "C" fn(c_int, u64, Numbers, c_int) = std::mem::transmute(add);
            let me = me(); let one = |n: i64| NSArray::from_retained_slice(&[NSNumber::new_i64(n)]);
            // One layer in front of the lock screen is enough for every time it is locked.
            if SPACE.get() == 0 { let s = make(me, 1, 0); if s == 0 { return false } lift(me, s, LEVEL); show(me, &*one(s as i64)); SPACE.set(s) } add(me, SPACE.get(), &*one(w.windowNumber() as i64), 7); true
        }
    }
}
const HOW: NSStringDrawingOptions = NSStringDrawingOptions(NSStringDrawingOptions::UsesLineFragmentOrigin.0 | NSStringDrawingOptions::TruncatesLastVisibleLine.0);
/// Its two ends, from the light one to the one in the shade.
fn ground(th: &Theme, end: usize) -> Lab { if end == 0 { th.bg[2].mix(th.bg[0], 0.35) } else { th.bg[1].mix(th.stage[1], 0.45) } }
/// How far out of the material something stands when nobody touches it.
fn rest(w: What) -> f32 { match w { What::Play => 1.0, What::Open | What::Quit => 0.86, _ => 0.0 } }
fn label(w: What) -> (&'static str, &'static str) { if w == What::Open { (ic::ARROW_SQUARE_OUT, "Open Nyckel") } else { (ic::POWER, "Quit") } }
fn said(n: &Now) -> (String, String) { if n.uid == 0 { ("Nothing playing yet".into(), "Pick a song and I'll keep it here for you.".into()) } else { (n.title.clone(), n.artist.clone()) } }
/// Play and pause as one shape, as everywhere in Nyckel.
fn play((x, y): (f64, f64), s: f64, t: f64, c: &NSColor) {
    let q = |a: [f64; 2], b: [f64; 2]| NSPoint::new(x + (a[0] + (b[0] - a[0]) * t) * s, y + (a[1] + (b[1] - a[1]) * t) * s); c.setFill(); c.setStroke();
    let l = [q([-0.36, -0.52], [-0.38, -0.46]), q([0.10, -0.26], [-0.19, -0.46]), q([0.10, 0.26], [-0.19, 0.46]), q([-0.36, 0.52], [-0.38, 0.46])]; let r = [q([0.08, -0.271], [0.19, -0.46]), q([0.56, 0.0], [0.38, -0.46]), q([0.56, 0.0], [0.38, 0.46]), q([0.08, 0.271], [0.19, 0.46])];
    for v in [l, r] { let p = NSBezierPath::bezierPath(); p.moveToPoint(v[0]); for z in &v[1..] { p.lineToPoint(*z) } p.closePath(); p.setLineWidth(s * 0.13); p.setLineJoinStyle(NSLineJoinStyle::Round); p.fill(); p.stroke() }
}
