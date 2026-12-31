//! Whether the system is light or dark right now, and when that changes, as it does by itself for whoever has it
//! switch at sunset. The window library knows on Windows and on a Mac, but not on Linux, so there the desktop is asked.
use egui::{Context, Theme};

pub struct Sky { #[cfg(target_os = "linux")] says: std::sync::Arc<std::sync::atomic::AtomicU8> }
impl Sky {
    #[cfg(not(target_os = "linux"))]
    pub fn start(_: Context) -> Sky { Sky {} }
    #[cfg(target_os = "linux")]
    pub fn start(ctx: Context) -> Sky {
        let says = std::sync::Arc::new(std::sync::atomic::AtomicU8::new(desktop::SILENT)); let s = says.clone(); let (tx, rx) = crossbeam_channel::bounded(1);
        let _ = std::thread::Builder::new().name("sky".into()).spawn(move || if let Err(e) = desktop::listen(&s, tx, || ctx.request_repaint()) { eprintln!("no light or dark from the desktop: {e}") });
        // Mostly there within a few milliseconds, and otherwise a light desktop would see a dark window first.
        let _ = rx.recv_timeout(std::time::Duration::from_millis(250)); Sky { says }
    }
    /// Dark if nobody knows.
    pub fn dark(&self, ctx: &Context) -> bool {
        #[cfg(target_os = "linux")] let t = desktop::theme(self.says.load(std::sync::atomic::Ordering::Relaxed)).or(ctx.system_theme()); #[cfg(not(target_os = "linux"))] let t = ctx.system_theme();
        t != Some(Theme::Light)
    }
}

/// The settings portal, which GNOME, KDE and most others share.
#[cfg(target_os = "linux")]
mod desktop {
    use super::Theme;
    use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
    use zbus::{blocking::{Connection, Proxy}, zvariant::{OwnedValue, Value}};

    /// Nothing was heard yet, or there is no portal.
    pub const SILENT: u8 = u8::MAX;
    const SPACE: &str = "org.freedesktop.appearance"; const KEY: &str = "color-scheme";

    /// 1 asks for dark and 2 for light. 0 is no preference, which is what GNOME says whenever it isn't dark.
    pub fn theme(n: u8) -> Option<Theme> { match n { SILENT => None, 1 => Some(Theme::Dark), _ => Some(Theme::Light) } }
    /// `Read` wraps its answer twice, the signal once.
    pub fn number(v: &Value) -> Option<u8> { match v { Value::Value(v) => number(v), Value::U32(n) => Some(if *n > 2 { 0 } else { *n as u8 }), _ => None } }

    pub fn listen(says: &AtomicU8, asked: crossbeam_channel::Sender<()>, wake: impl Fn()) -> zbus::Result<()> {
        let c = Connection::session()?; let p = Proxy::new(&c, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Settings")?;
        let hear = |v: &Value| if let Some(n) = number(v) && says.swap(n, Relaxed) != n { wake() };
        // Listening comes first, so a change right after the question isn't missed.
        let changes = p.receive_signal_with_args("SettingChanged", &[(0, SPACE), (1, KEY)])?;
        match p.call::<_, _, OwnedValue>("Read", &(SPACE, KEY)) { Ok(v) => hear(&v), Err(e) => eprintln!("no light or dark from the desktop yet: {e}") }
        let _ = asked.send(());
        for m in changes { if let Ok((_, _, v)) = m.body().deserialize::<(String, String, Value)>() { hear(&v) } } Ok(())
    }

    #[test]
    fn reads_what_desktops_say() {
        let wrapped = |n: u32| Value::Value(Box::new(Value::U32(n))); let read = |v: Value| number(&v).and_then(theme);
        assert_eq!(read(wrapped(1)), Some(Theme::Dark)); assert_eq!(read(Value::U32(1)), Some(Theme::Dark)); assert_eq!(read(Value::U32(2)), Some(Theme::Light));
        assert_eq!(read(Value::U32(0)), Some(Theme::Light), "GNOME in light mode"); assert_eq!(read(Value::U32(255)), Some(Theme::Light), "unknown is no preference"); assert_eq!(read("dark".into()), None); assert_eq!(theme(SILENT), None);
    }
}
