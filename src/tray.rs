//! Keeps Nyckel within reach while its window is closed: an icon by the clock on Windows and on Linux desktops that have
//! a place for one, and in the menu bar on a Mac. It also makes sure there is only one Nyckel to find.
use crate::media::{Ask, Now};
use crossbeam_channel::Sender;
use egui::Context;
use std::sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}};

/// `can`: this desktop has a place for the icon. `up`: the icon is in it.
#[derive(Default)]
struct Has { can: AtomicBool, up: AtomicBool }
/// What the icon and its menu say.
#[derive(Clone, Default, PartialEq)]
struct Says { line: String, playing: bool, loaded: bool }

pub struct Tray { has: Arc<Has>, icon: Option<sys::Icon>, says: Says }
impl Tray {
    pub fn start(ctx: Context, ask: Sender<Ask>, on: bool) -> Tray { let has = Arc::<Has>::default(); let icon = sys::Icon::start(ctx, ask, has.clone()); let t = Tray { has, icon, says: Says { line: "Nyckel".into(), ..Default::default() } }; t.show(on); t }
    pub fn show(&self, on: bool) { if let Some(i) = &self.icon { i.show(on, &self.says) } }
    pub fn update(&mut self, n: &Now) {
        let s = Says { line: if n.uid == 0 { "Nyckel".into() } else if n.artist.is_empty() { n.title.clone() } else { format!("{} by {}", n.title, n.artist) }, playing: n.playing, loaded: n.uid > 0 };
        if s != self.says { self.says = s; if let Some(i) = &self.icon { i.say(&self.says) } }
    }
    /// Whether closing to the tray is on offer here.
    pub fn can(&self) -> bool { self.icon.is_some() && self.has.can.load(Relaxed) }
    /// Whether something is there right now to bring a closed window back with.
    pub fn there(&self) -> bool { self.can() && self.has.up.load(Relaxed) }
    /// Points out where Nyckel went, for whoever closes its window for the first time.
    pub fn hint(&self) { if let Some(i) = &self.icon { i.hint() } }
    pub fn stop(&mut self) { if let Some(i) = self.icon.take() { i.stop() } }
}
pub use sys::{already, hide};

/// The menu, in order. `None` is a line between two groups.
fn menu(s: &Says) -> [Option<(&'static str, Ask, bool)>; 7] { [Some(("Open Nyckel", Ask::Raise, true)), None, Some((if s.playing { "Pause" } else { "Play" }, Ask::Toggle, s.loaded)), Some(("Next", Ask::Next, s.loaded)), Some(("Previous", Ask::Prev, s.loaded)), None, Some(("Quit Nyckel", Ask::Quit, true))] }

#[cfg(windows)]
mod sys {
    use super::*;
    use std::{cell::OnceCell, ptr::{null, null_mut}, sync::Mutex, thread};
    use windows_sys::Win32::{Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM}, System::LibraryLoader::GetModuleHandleW, UI::{Shell::*, WindowsAndMessaging::*}};

    /// The uninstaller looks for this name too.
    const CLASS: &str = "NyckelTray";
    /// The icon was touched, it has something new to say, it should point itself out, it has to go, another Nyckel was started.
    const TOUCHED: u32 = WM_APP; const CHANGED: u32 = WM_APP + 1; const HINT: u32 = WM_APP + 2; const GO: u32 = WM_APP + 3; const OPEN: u32 = WM_APP + 4;
    fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
    /// Fills one of the fixed fields, which end with a zero, without cutting a character in half.
    fn fill(to: &mut [u16], s: &str) { let mut at = 0; for c in s.chars() { let n = c.len_utf16(); if at + n >= to.len() { break } c.encode_utf16(&mut to[at..]); at += n } to[at] = 0 }
    /// One Nyckel for each settings folder.
    fn name() -> Vec<u16> { wide(&crate::store::config_dir().to_string_lossy()) }

    /// Brings up the Nyckel that is already open with these settings, if there is one.
    pub fn already() -> bool {
        unsafe {
            let w = FindWindowW(wide(CLASS).as_ptr(), name().as_ptr()); if w.is_null() { return false }
            // Only the program the person just started may put a window in front, so it hands that on.
            let mut id = 0; GetWindowThreadProcessId(w, &mut id); AllowSetForegroundWindow(id);
            let mut heard = 0; SendMessageTimeoutW(w, OPEN, 0, 0, SMTO_ABORTIFHUNG, 2000, &mut heard) != 0 && heard == 1
        }
    }
    pub fn hide() {}

    type Told = Arc<Mutex<(bool, Says)>>;
    /// A window nobody sees, on its own thread. Windows sends it what happens to the icon.
    pub struct Icon { at: usize, told: Told, thread: thread::JoinHandle<()> }
    impl Icon {
        pub fn start(ctx: Context, ask: Sender<Ask>, has: Arc<Has>) -> Option<Icon> {
            let told = Told::default(); let (tx, rx) = crossbeam_channel::bounded(1); let mine = told.clone(); has.can.store(true, Relaxed);
            let thread = thread::Builder::new().name("tray".into()).spawn(move || unsafe {
                let (class, me) = (wide(CLASS), GetModuleHandleW(null())); let icon = LoadImageW(me, 1 as *const u16, IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), 0); let icon = if icon.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { icon };
                let _ = HERE.with(|h| h.set(Here { ctx, ask, has, told: mine, icon, reborn: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) }));
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(hear), hInstance: me, lpszClassName: class.as_ptr(), ..std::mem::zeroed() });
                let w = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), name().as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), me, null()); let _ = tx.send(w as usize); if w.is_null() { return }
                let mut m = std::mem::zeroed(); while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { TranslateMessage(&m); DispatchMessageW(&m); }
            }).ok()?;
            let at = rx.recv().ok().filter(|w| *w != 0)?; Some(Icon { at, told, thread })
        }
        fn post(&self, m: u32) { unsafe { PostMessageW(self.at as HWND, m, 0, 0); } }
        pub fn show(&self, on: bool, s: &Says) { *self.told.lock().unwrap() = (on, s.clone()); self.post(CHANGED) }
        pub fn say(&self, s: &Says) { self.told.lock().unwrap().1 = s.clone(); self.post(CHANGED) }
        pub fn hint(&self) { self.post(HINT) }
        pub fn stop(self) { self.post(GO); let _ = self.thread.join(); }
    }

    struct Here { ctx: Context, ask: Sender<Ask>, has: Arc<Has>, told: Told, icon: HICON, reborn: u32 }
    thread_local! { static HERE: OnceCell<Here> = const { OnceCell::new() } }
    impl Here {
        fn ask(&self, a: Ask) { let _ = self.ask.send(a); self.ctx.request_repaint() }
        fn data(&self, w: HWND, flags: u32) -> NOTIFYICONDATAW { NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: w, uID: 1, uFlags: flags, ..Default::default() } }
        fn draw(&self, w: HWND) {
            let (on, s) = self.told.lock().unwrap().clone(); let up = self.has.up.load(Relaxed); if !on { return self.erase(w) }
            let mut d = self.data(w, NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP); d.uCallbackMessage = TOUCHED; d.hIcon = self.icon; fill(&mut d.szTip, &s.line);
            unsafe { if up { Shell_NotifyIconW(NIM_MODIFY, &d); } else if Shell_NotifyIconW(NIM_ADD, &d) != 0 { d.Anonymous.uVersion = NOTIFYICON_VERSION_4; Shell_NotifyIconW(NIM_SETVERSION, &d); self.has.up.store(true, Relaxed) } }
        }
        fn erase(&self, w: HWND) { if self.has.up.swap(false, Relaxed) { unsafe { Shell_NotifyIconW(NIM_DELETE, &self.data(w, 0)); } } }
        fn hint(&self, w: HWND) { let mut d = self.data(w, NIF_INFO); d.dwInfoFlags = NIIF_USER; fill(&mut d.szInfoTitle, "I'm still here :)"); fill(&mut d.szInfo, "The music keeps playing. Click my icon here to bring me back, or right-click it to quit. Settings has a switch for this."); unsafe { Shell_NotifyIconW(NIM_MODIFY, &d); } }
        fn menu(&self, w: HWND) {
            let mut all = super::menu(&self.told.lock().unwrap().1).map(Some); let mut at = POINT { x: 0, y: 0 };
            let n = unsafe {
                let m = CreatePopupMenu(); for (i, x) in all.iter().flatten().enumerate() { match x { Some((s, _, on)) => AppendMenuW(m, if *on { MF_STRING } else { MF_STRING | MF_GRAYED }, i + 1, wide(s).as_ptr()), None => AppendMenuW(m, MF_SEPARATOR, 0, null()) }; }
                // In front, or the menu would stay open when the person clicks elsewhere.
                SetMenuDefaultItem(m, 1, 0); GetCursorPos(&mut at); SetForegroundWindow(w); let n = TrackPopupMenuEx(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, w, null()); PostMessageW(w, WM_NULL, 0, 0); DestroyMenu(m); n
            };
            if n > 0 && let Some(Some((_, a, _))) = all[n as usize - 1].take() { self.ask(a) }
        }
    }
    unsafe extern "system" fn hear(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
        HERE.with(|h| {
            let other = || unsafe { DefWindowProcW(w, m, a, b) }; let Some(h) = h.get() else { return other() };
            match m {
                TOUCHED => match b as u32 & 0xffff { NIN_SELECT | NIN_KEYSELECT | NIN_BALLOONUSERCLICK => h.ask(Ask::Raise), WM_CONTEXTMENU => h.menu(w), _ => {} },
                CHANGED => h.draw(w), HINT => h.hint(w), OPEN => { h.ask(Ask::Raise); return 1 }
                // Not the person at the window, who gets the tray, but an installer that has to replace Nyckel, or Windows shutting down.
                WM_CLOSE => h.ask(Ask::Quit), WM_ENDSESSION if a != 0 => h.ask(Ask::Quit),
                GO => unsafe { DestroyWindow(w); }, WM_DESTROY => { h.erase(w); unsafe { PostQuitMessage(0) } }
                // Explorer started over, and its icons with it.
                m if m == h.reborn => { h.has.up.store(false, Relaxed); h.draw(w) } _ => return other(),
            } 0
        })
    }
    const NIN_KEYSELECT: u32 = NIN_SELECT + 1;
    const NIN_BALLOONUSERCLICK: u32 = WM_USER + 5;
}

#[cfg(target_os = "linux")]
mod sys {
    use super::*;
    use crossbeam_channel::{Receiver, unbounded};
    use ksni::{MenuItem, ToolTip, blocking::{Handle, TrayMethods}, menu::StandardItem};
    use std::{thread, time::Duration};
    use zbus::blocking::{Proxy, connection::Builder};

    /// Brings up the Nyckel that is already open with these settings, if there is one and its window can be brought up.
    pub fn already() -> bool {
        let find = || -> zbus::Result<bool> { let c = Builder::session()?.method_timeout(Duration::from_secs(2)).build()?; c.call_method(Some(crate::media::NAME), crate::media::DOOR, Some("app.nyckel.Window"), "Open", &crate::store::config_dir().to_string_lossy().as_ref())?.body().deserialize() };
        find().unwrap_or(false)
    }
    pub fn hide() {}

    enum Do { Show(bool, Says), Say(Says), Hint, Stop }
    pub struct Icon { tx: Sender<Do>, thread: thread::JoinHandle<()> }
    impl Icon {
        pub fn start(ctx: Context, ask: Sender<Ask>, has: Arc<Has>) -> Option<Icon> { let (tx, rx) = unbounded(); let thread = thread::Builder::new().name("tray".into()).spawn(move || run(ctx, ask, has, rx)).ok()?; Some(Icon { tx, thread }) }
        pub fn show(&self, on: bool, s: &Says) { let _ = self.tx.send(Do::Show(on, s.clone())); }
        pub fn say(&self, s: &Says) { let _ = self.tx.send(Do::Say(s.clone())); }
        pub fn hint(&self) { let _ = self.tx.send(Do::Hint); }
        pub fn stop(self) { let _ = self.tx.send(Do::Stop); let _ = self.thread.join(); }
    }
    /// Whether the desktop has a tray. GNOME only does with an extension.
    fn host() -> zbus::Result<bool> { let c = Builder::session()?.method_timeout(Duration::from_secs(5)).build()?; Proxy::new(&c, "org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher", "org.kde.StatusNotifierWatcher")?.get_property("IsStatusNotifierHostRegistered") }
    fn tell(tray: bool) -> zbus::Result<()> {
        let c = Builder::session()?.method_timeout(Duration::from_secs(5)).build()?; let more = std::collections::HashMap::from([("desktop-entry", zbus::zvariant::Value::from("nyckel"))]);
        let how = if tray { "The music keeps playing. Click my icon in the tray to bring me back, or right-click it to quit. Settings has a switch for this." } else { "The music keeps playing. Open Nyckel again to bring me back. Settings has a switch for this." };
        c.call_method(Some("org.freedesktop.Notifications"), "/org/freedesktop/Notifications", Some("org.freedesktop.Notifications"), "Notify", &("Nyckel", 0u32, "nyckel", "I'm still here :)", how, Vec::<&str>::new(), more, -1i32)).map(drop)
    }
    fn run(ctx: Context, ask: Sender<Ask>, has: Arc<Has>, rx: Receiver<Do>) {
        has.can.store(host().unwrap_or(false), Relaxed); let mut item: Option<Handle<Item>> = None;
        for d in rx {
            match d {
                // It waits for a tray that isn't there yet, as when Nyckel starts together with the desktop.
                Do::Show(true, says) if item.is_none() => { item = Item { ctx: ctx.clone(), ask: ask.clone(), has: has.clone(), says }.assume_sni_available(true).spawn().map_err(|e| eprintln!("no tray icon: {e}")).ok(); has.up.store(item.is_some(), Relaxed) }
                Do::Show(true, says) | Do::Say(says) => if let Some(i) = &item { i.update(|t| t.says = says); },
                Do::Hint => if let Err(e) = tell(item.is_some() && has.can.load(Relaxed)) { eprintln!("no notifications: {e}") },
                Do::Show(false, _) | Do::Stop => { has.up.store(false, Relaxed); if let Some(i) = item.take() { i.shutdown().wait() } if matches!(d, Do::Stop) { return } }
            }
        }
    }
    struct Item { ctx: Context, ask: Sender<Ask>, has: Arc<Has>, says: Says }
    impl Item { fn ask(&self, a: Ask) { let _ = self.ask.send(a); self.ctx.request_repaint() } }
    impl ksni::Tray for Item {
        fn id(&self) -> String { "nyckel".into() }
        fn title(&self) -> String { "Nyckel".into() }
        fn category(&self) -> ksni::Category { ksni::Category::ApplicationStatus }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            const SIZES: [&[u8]; 4] = [include_bytes!("../assets/icons/24.png"), include_bytes!("../assets/icons/32.png"), include_bytes!("../assets/icons/48.png"), include_bytes!("../assets/icons/64.png")];
            SIZES.iter().map(|b| { let i = image::load_from_memory(b).expect("built-in icon").into_rgba8(); let (width, height) = (i.width() as i32, i.height() as i32); let mut data = i.into_raw(); for p in data.chunks_exact_mut(4) { p.rotate_right(1) } ksni::Icon { width, height, data } }).collect()
        }
        fn tool_tip(&self) -> ToolTip { ToolTip { title: self.says.line.clone(), ..Default::default() } }
        fn activate(&mut self, _: i32, _: i32) { self.ask(Ask::Raise) }
        fn secondary_activate(&mut self, _: i32, _: i32) { if self.says.loaded { self.ask(Ask::Toggle) } }
        fn menu(&self) -> Vec<MenuItem<Self>> { super::menu(&self.says).into_iter().map(|x| match x { Some((s, a, on)) => StandardItem { label: s.into(), enabled: on, activate: Box::new(move |t: &mut Self| t.ask(a.clone())), ..Default::default() }.into(), None => MenuItem::Separator }).collect() }
        fn watcher_online(&self) { self.has.can.store(true, Relaxed) }
        /// The panel is gone, and a closed window may not go with it.
        fn watcher_offline(&self, _: ksni::OfflineReason) -> bool { self.has.can.store(false, Relaxed); self.ask(Ask::Lost); true }
    }
}

/// A Mac keeps a program in the Dock when its window closes, and a click there brings it back. The icon in the menu bar
/// does so too, and has the same menu as everywhere else.
#[cfg(target_os = "macos")]
mod sys {
    use super::*;
    use objc2::{AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::NSObject, sel};
    use objc2_app_kit::{NSApplication, NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength};
    use objc2_foundation::{NSData, NSSize, NSString};
    use std::cell::RefCell;

    pub fn already() -> bool { false }
    pub fn hide() { if let Some(m) = MainThreadMarker::new() { NSApplication::sharedApplication(m).hide(None) } }

    struct Ears { ctx: Context, ask: Sender<Ask> }
    define_class!(
        // SAFETY: NSObject asks nothing of its subclasses, and this one has no Drop.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "NyckelMenu"]
        #[ivars = Ears]
        struct Target;

        impl Target {
            #[unsafe(method(picked:))]
            fn picked(&self, x: &NSMenuItem) {
                let Some(Some((_, a, _))) = super::menu(&Says::default()).into_iter().nth(x.tag() as usize) else { return };
                // A window of a hidden program can't come to the front by itself.
                if matches!(a, Ask::Raise) { NSApplication::sharedApplication(self.mtm()).unhide(None) } let e = self.ivars(); let _ = e.ask.send(a); e.ctx.request_repaint()
            }
        }
    );
    impl Target { fn new(m: MainThreadMarker, e: Ears) -> Retained<Self> { let this = Self::alloc(m).set_ivars(e); unsafe { msg_send![super(this), init] } } }

    pub struct Icon { m: MainThreadMarker, ears: Retained<Target>, menu: Retained<NSMenu>, item: RefCell<Option<Retained<NSStatusItem>>> }
    impl Icon {
        /// The Dock is there whether or not the icon is.
        pub fn start(ctx: Context, ask: Sender<Ask>, has: Arc<Has>) -> Option<Icon> { let m = MainThreadMarker::new()?; has.can.store(true, Relaxed); has.up.store(true, Relaxed); let menu = NSMenu::new(m); menu.setAutoenablesItems(false); Some(Icon { m, ears: Target::new(m, Ears { ctx, ask }), menu, item: RefCell::default() }) }
        pub fn show(&self, on: bool, s: &Says) {
            let mut item = self.item.borrow_mut(); if !on { return if let Some(i) = item.take() { NSStatusBar::systemStatusBar().removeStatusItem(&i) } }
            if item.is_none() {
                let i = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength); i.setMenu(Some(&self.menu));
                // Only its shape counts: the system draws it dark or light to go with the menu bar.
                if let (Some(b), Some(p)) = (i.button(self.m), NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(include_bytes!("../assets/icons/menubar.png")))) { p.setSize(NSSize::new(21.0, 18.0)); p.setTemplate(true); b.setImage(Some(&p)) } *item = Some(i)
            }
            drop(item); self.say(s)
        }
        pub fn say(&self, s: &Says) {
            let item = self.item.borrow(); let Some(i) = &*item else { return }; if let Some(b) = i.button(self.m) { b.setToolTip(Some(&NSString::from_str(&s.line))) } self.menu.removeAllItems();
            for (n, x) in super::menu(s).into_iter().enumerate() {
                let Some((name, _, on)) = x else { self.menu.addItem(&NSMenuItem::separatorItem(self.m)); continue };
                // SAFETY: `picked:` takes a menu item, and the target lives as long as the menu does.
                let x = unsafe { let x = NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(self.m), &NSString::from_str(name), Some(sel!(picked:)), &NSString::from_str("")); x.setTarget(Some(&self.ears)); x }; x.setTag(n as isize); x.setEnabled(on); self.menu.addItem(&x)
            }
        }
        pub fn hint(&self) {} pub fn stop(self) { self.show(false, &Says::default()) }
    }
}
