//! Keeps Nyckel up to date. The official downloads ask GitHub for the newest release when they start, and once a
//! day while they stay open. A newer one is fetched in the background, checked against the release's own list of
//! checksums and put in place of the old one. What is running carries on; the new version is there next time.
//!
//! How that is done depends on how Nyckel got here. Files that belong to the system's package manager are left
//! to it, which takes a password, so there Nyckel only says that a new version is out until it is told to go on.
//! Builds without the `updates` feature never look.
use crate::api::R;
use crossbeam_channel::{RecvTimeoutError, Sender, unbounded};
use sha2::{Digest, Sha256};
use std::{env, fs, io::{Read, Write}, path::{Path, PathBuf}, process::Command, sync::{Arc, Mutex, OnceLock, atomic::{AtomicBool, Ordering::Relaxed}}, thread, time::{Duration, SystemTime}};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ON: bool = cfg!(feature = "updates");
const REPO: &str = "https://github.com/luxenux/nyckel";
const HOUR: Duration = Duration::from_secs(60 * 60);
/// Set when Nyckel should open again after it closed.
pub static AGAIN: AtomicBool = AtomicBool::new(false);

#[derive(Clone, PartialEq, Debug, Default)]
pub enum State {
    #[default] Idle, Looking,
    /// Nothing newer.
    Current,
    Fetching(String),
    /// Installed. It runs from the next start on.
    Ready(String),
    /// Out, but it needs a yes first.
    Offer(String),
    /// With the version it was about, unless GitHub couldn't even be asked.
    Failed(Option<String>, String),
    /// Never a state to be in, only something to tell: this is the first start of a new version.
    Updated,
}

/// How this copy was installed, with the file or folder an update has to replace.
#[derive(Clone, PartialEq, Debug)]
enum How { AppImage(PathBuf), Home, Package(Pack), Setup(PathBuf), Folder(PathBuf), Bundle(PathBuf), Hand }
#[derive(Clone, Copy, PartialEq, Debug)]
enum Pack { Deb, Rpm, Arch }

/// Where this program is. Asked once, early: after an update Linux would answer with the deleted file.
pub fn exe() -> &'static Path { static AT: OnceLock<PathBuf> = OnceLock::new(); AT.get_or_init(|| env::current_exe().and_then(|p| if cfg!(windows) { Ok(p) } else { p.canonicalize().or(Ok(p)) }).unwrap_or_default()) }
fn writable(dir: &Path) -> bool { let t = dir.join(format!(".nyckel-{}", std::process::id())); let ok = fs::write(&t, b"").is_ok(); let _ = fs::remove_file(t); ok }

impl How {
    fn find() -> How {
        let exe = exe(); let dir = exe.parent().unwrap_or(exe);
        if let Some(f) = crate::launch::appimage().and_then(|f| f.canonicalize().ok()) { return if f.parent().is_some_and(writable) { How::AppImage(f) } else { How::Hand } }
        if cfg!(windows) { return if dir.join("unins000.exe").is_file() { How::Setup(exe.into()) } else if writable(dir) { How::Folder(exe.into()) } else { How::Hand } }
        if cfg!(target_os = "macos") {
            // A freshly downloaded app that was never moved runs from a read-only shadow copy, which can't be replaced.
            let app = exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|e| e == "app") && !a.to_string_lossy().contains("/AppTranslocation/")); return app.filter(|a| a.parent().is_some_and(writable)).map_or(How::Hand, |a| How::Bundle(a.into()))
        }
        if env::var_os("HOME").and_then(|h| PathBuf::from(h).join(".local/bin/nyckel").canonicalize().ok()).is_some_and(|p| p == exe) { return How::Home }
        let owned = |c: &str, a: &str| Command::new(c).arg(a).arg(exe).output().is_ok_and(|o| o.status.success());
        if !exe.starts_with("/usr") { How::Hand } else if owned("dpkg-query", "-S") { How::Package(Pack::Deb) } else if owned("pacman", "-Qo") { How::Package(Pack::Arch) } else if owned("rpm", "-qf") { How::Package(Pack::Rpm) } else { How::Hand }
    }
    /// Whether it can happen without asking anyone.
    fn quiet(&self) -> bool { match self { How::Package(_) | How::Hand => false, How::Setup(exe) => exe.parent().is_some_and(writable), _ => true } }
    /// The download that replaces this copy.
    fn file(&self) -> Option<String> {
        let (arch, deb) = if cfg!(target_arch = "aarch64") { ("aarch64", "arm64") } else { ("x86_64", "amd64") };
        Some(match self { How::AppImage(_) => format!("Nyckel-{arch}.AppImage"), How::Home => format!("nyckel-linux-{arch}.tar.gz"), How::Package(Pack::Deb) => format!("nyckel_{deb}.deb"), How::Package(Pack::Rpm) => format!("nyckel.{arch}.rpm"), How::Package(Pack::Arch) => format!("nyckel-{arch}.pkg.tar.zst"), How::Setup(_) => "Nyckel-Setup.exe".into(), How::Folder(_) => "Nyckel-windows-portable.zip".into(), How::Bundle(_) => "Nyckel.dmg".into(), How::Hand => return None })
    }
}

fn number(v: &str) -> Option<[u32; 3]> { let mut p = v.split('.').map(|n| n.parse().ok()); let n = [p.next()??, p.next()??, p.next()??]; p.next().is_none().then_some(n) }
pub fn newer(a: &str, b: &str) -> bool { number(a).zip(number(b)).is_some_and(|(a, b)| a > b) }
/// The checksum of one file, from a list in the format of `sha256sum`.
fn sum<'a>(list: &'a str, name: &str) -> Option<&'a str> { list.lines().filter_map(|l| l.split_once(' ')).find(|(h, n)| n.trim_start_matches([' ', '*']) == name && h.len() == 64).map(|x| x.0) }

/// Runs a program to its end without a console window. An error is the last thing it said.
fn run(c: &mut Command) -> R<()> {
    #[cfg(windows)] { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
    let o = c.stdin(std::process::Stdio::null()).output().map_err(|e| format!("{} didn't start: {e}", c.get_program().to_string_lossy()))?; if o.status.success() { return Ok(()) }
    let said = |b: &[u8]| String::from_utf8_lossy(b).lines().rev().map(str::trim).find(|l| !l.is_empty()).map(str::to_owned); Err(said(&o.stderr).or_else(|| said(&o.stdout)).unwrap_or_else(|| format!("{} stopped with {}", c.get_program().to_string_lossy(), o.status)))
}
fn disk(e: std::io::Error) -> String { format!("I couldn't write the new version: {e}") }
/// Moves a running Windows program out of the way. It can't be overwritten while it runs, but it can be renamed.
fn aside(exe: &Path) -> R<PathBuf> { let t = SystemTime::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis()); let old = exe.with_extension(format!("old-{t}.exe")); fs::rename(exe, &old).map_err(disk)?; Ok(old) }
/// Puts `new` where `at` is, in one step, so there is never half a program.
fn swap(new: &Path, at: &Path) -> R<()> {
    let next = at.with_file_name(format!(".{}.new", at.file_name().unwrap_or_default().to_string_lossy())); let go = || -> std::io::Result<()> { fs::copy(new, &next)?; fs::set_permissions(&next, fs::metadata(at)?.permissions())?; fs::File::options().append(true).open(&next)?.sync_all() };
    if let Err(e) = go() { let _ = fs::remove_file(&next); return Err(disk(e)) }
    let old = if cfg!(windows) { Some(aside(at)?) } else { None }; fs::rename(&next, at).map_err(|e| { if let Some(o) = &old { let _ = fs::rename(o, at); } let _ = fs::remove_file(&next); disk(e) })
}
/// Puts the folder `new` where `at` is. The one that was there waits at `old`, and comes back if that fails.
fn trade(new: &Path, at: &Path, old: &Path) -> R<()> { fs::rename(at, old).map_err(disk)?; fs::rename(new, at).map_err(|e| { let _ = fs::rename(old, at); disk(e) }) }
/// Deletes a folder. The system may still be looking through an app that has just moved, so it gets a few tries.
fn clear(dir: &Path) { for left in (0..5).rev() { match fs::remove_dir_all(dir) { Err(e) if e.kind() != std::io::ErrorKind::NotFound => if left == 0 { eprintln!("could not delete {}: {e}", dir.display()) } else { thread::sleep(Duration::from_millis(200)) }, _ => return } } }
/// Where an update of a Mac app keeps the new copy until it is complete, and the old one until it can go.
fn beside(app: &Path) -> (PathBuf, PathBuf) { (app.with_file_name(".Nyckel-new.app"), app.with_file_name(".Nyckel-old.app")) }
/// A program that comes with the system, by its full path. By name alone, Windows would first look beside Nyckel itself.
fn tool(name: &str) -> PathBuf { if cfg!(windows) { env::var_os("SystemRoot").map_or("C:/Windows".into(), PathBuf::from).join("System32").join(name) } else { let dirs: &[&str] = if cfg!(target_os = "macos") { &["/usr/bin", "/bin"] } else { &[] }; dirs.iter().map(|d| Path::new(d).join(name)).find(|p| p.is_file()).unwrap_or(name.into()) } }
fn unpack(file: &Path, dir: &Path) -> R<()> { let tar = tool(if cfg!(windows) { "tar.exe" } else { "tar" }); run(Command::new(tar).arg("-xf").arg(file).arg("-C").arg(dir)) }
#[cfg(unix)]
fn root() -> bool { use std::os::unix::fs::MetadataExt; fs::metadata("/proc/self").is_ok_and(|m| m.uid() == 0) }
#[cfg(not(unix))]
fn root() -> bool { false }

struct Job { base: String, agent: ureq::Agent, how: How, have: String, dir: PathBuf, set: Box<dyn Fn(State) + Send> }
impl Job {
    fn new(set: impl Fn(State) + Send + 'static) -> Job {
        // Trials use a pretend GitHub, which can only be on this very computer.
        let base = env::var("NYCKEL_UPDATE_FROM").ok().filter(|u| u.strip_prefix("http://127.0.0.1:").is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))).unwrap_or_else(|| REPO.into());
        Job::from(base, How::find(), crate::store::cache_dir().join("updates").join(std::process::id().to_string()), set)
    }
    fn from(base: String, how: How, dir: PathBuf, set: impl Fn(State) + Send + 'static) -> Job {
        let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
        let agent = ureq::Agent::config_builder().tls_config(tls).https_only(base.starts_with("https://")).timeout_connect(Some(Duration::from_secs(10))).timeout_recv_response(Some(Duration::from_secs(20))).timeout_recv_body(Some(Duration::from_secs(900))).user_agent(concat!("Nyckel/", env!("CARGO_PKG_VERSION"))).build().new_agent();
        Job { base, agent, how, have: VERSION.into(), dir, set: Box::new(set) }
    }
    fn trouble(e: ureq::Error) -> String { match e { ureq::Error::StatusCode(c) => format!("GitHub answered with error {c}."), _ => "I can't reach GitHub right now.".into() } }
    /// GitHub's "latest release" address leads to that release's own page, whose address holds the version.
    fn latest(&self) -> R<String> {
        let mut at = format!("{}/releases/latest", self.base);
        for _ in 0..5 { let r = self.agent.head(&at).config().max_redirects(0).build().call().map_err(Self::trouble)?; let Some(to) = r.headers().get("location").and_then(|l| l.to_str().ok()) else { break }; if let Some((_, v)) = to.split_once("/releases/tag/v") && number(v).is_some() { return Ok(v.into()) } at = to.into() }
        Err("GitHub didn't say which version is the newest.".into())
    }
    fn get(&self, version: &str, name: &str) -> R<ureq::http::Response<ureq::Body>> { self.agent.get(format!("{}/releases/download/v{version}/{name}", self.base)).call().map_err(Self::trouble) }
    fn sums(&self, version: &str) -> R<String> { self.get(version, "SHA256SUMS")?.body_mut().with_config().limit(1 << 16).read_to_string().map_err(Self::trouble) }
    /// A version to move to. One that isn't out for this system yet doesn't count.
    fn find(&self) -> R<Option<String>> { let v = self.latest()?; if !newer(&v, &self.have) { return Ok(None) } Ok(match self.how.file() { Some(f) => sum(&self.sums(&v)?, &f).map(|_| v), None => Some(v) }) }
    /// Downloads this system's file and checks it. It comes with a hold on it: as long as that lasts, Windows lets nobody
    /// change the file, so what gets installed is what was checked.
    fn fetch(&self, version: &str) -> R<(PathBuf, fs::File)> {
        let name = self.how.file().ok_or("I can't swap this copy myself.")?; let sums = self.sums(version)?; let want = sum(&sums, &name).ok_or("This version isn't out for your system yet.")?;
        fs::create_dir_all(&self.dir).map_err(disk)?; let to = self.dir.join(&name); let mut f = fs::File::create(&to).map_err(disk)?; let mut r = self.get(version, &name)?; let mut body = r.body_mut().with_config().limit(256 << 20).reader(); let mut b = vec![0u8; 1 << 16];
        loop { let n = body.read(&mut b).map_err(|_| "The download was cut off.".to_string())?; if n == 0 { break } f.write_all(&b[..n]).map_err(disk)? } f.sync_all().map_err(disk)?; drop(f);
        let mut o = fs::File::options(); o.read(true); #[cfg(windows)] { use std::os::windows::fs::OpenOptionsExt; o.share_mode(1); } let mut f = o.open(&to).map_err(disk)?; let mut hash = Sha256::new(); loop { let n = f.read(&mut b).map_err(disk)?; if n == 0 { break } hash.update(&b[..n]) }
        let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect(); if !got.eq_ignore_ascii_case(want) { return Err("The download was damaged, so it wasn't used.".into()) } Ok((to, f))
    }
    /// Puts a fetched version in place. False means that whoever was asked for a password said no.
    fn place(&self, file: &Path) -> R<bool> {
        match &self.how {
            How::AppImage(at) => swap(file, at)?,
            How::Home => { unpack(file, &self.dir)?; run(Command::new("sh").arg(self.dir.join("nyckel/install.sh")))? }
            How::Folder(exe) => { unpack(file, &self.dir)?; swap(&self.dir.join("Nyckel/Nyckel.exe"), exe)? }
            How::Setup(exe) if self.how.quiet() => { let old = aside(exe)?; let r = run(Command::new(file).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/NOCLOSEAPPLICATIONS"])); if !exe.is_file() { fs::rename(&old, exe).map_err(disk)?; return Err(r.err().unwrap_or("The installer didn't finish.".into())) } r? }
            // Installed for everyone, so Windows asks first. The installer closes this window and opens the new version.
            How::Setup(_) => run(Command::new(file).args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/FORCECLOSEAPPLICATIONS", "/relaunch=1"]))?,
            How::Bundle(app) => {
                let (disk_at, (new, old)) = (self.dir.join("disk"), beside(app)); for d in [&new, &old] { clear(d) } fs::create_dir_all(&disk_at).map_err(disk)?;
                run(Command::new(tool("hdiutil")).args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"]).arg(&disk_at).arg(file))?;
                let copied = run(Command::new(tool("ditto")).arg(disk_at.join("Nyckel.app")).arg(&new)).and_then(|_| run(Command::new(tool("codesign")).args(["--verify", "--strict"]).arg(&new)));
                // The disk image can take its time to go, so it goes before the swap. After that, only quick things are left.
                let _ = run(Command::new(tool("hdiutil")).args(["detach", "-force"]).arg(&disk_at)); let r = copied.and_then(|_| trade(&new, app, &old)); for d in [&new, &old] { clear(d) } r?;
                // A Mac finds apps by name in a list of its own. Left to itself, it can take a moment to notice the new one.
                if let Err(e) = run(Command::new("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister").arg("-f").arg(app)) { eprintln!("could not tell macOS about the new version: {e}") }
            }
            How::Package(p) => {
                let zypper = Path::new("/usr/bin/zypper").exists(); let with: &[&str] = match p { Pack::Deb => &["apt-get", "install", "-y"], Pack::Arch => &["pacman", "-U", "--noconfirm"], Pack::Rpm if zypper => &["zypper", "--non-interactive", "install", "--allow-unsigned-rpm"], Pack::Rpm => &["dnf", "install", "-y"] };
                let mut c = if root() { Command::new(with[0]) } else { let mut c = Command::new("pkexec"); c.arg(with[0]); c }; c.args(&with[1..]).arg(file);
                // pkexec answers 126 when the password window is closed.
                let refused = std::cell::Cell::new(false); let r = c.stdin(std::process::Stdio::null()).output().map_err(|e| format!("Couldn't ask for your password: {e}")).and_then(|o| { refused.set(o.status.code() == Some(126) && !root()); if o.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&o.stderr).lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("The package manager stopped.").trim().to_owned()) } });
                if refused.get() { return Ok(false) } r?
            }
            How::Hand => return Err("I can't swap this copy myself.".into()),
        } Ok(true)
    }
    fn look(&mut self) { (self.set)(State::Looking); match self.find() { Err(e) => { eprintln!("could not look for updates: {e}"); (self.set)(State::Failed(None, e)) } Ok(None) => (self.set)(if self.have == VERSION { State::Current } else { State::Ready(self.have.clone()) }), Ok(Some(v)) if self.how.quiet() => self.install(v), Ok(Some(v)) => (self.set)(State::Offer(v)) } }
    fn install(&mut self, v: String) {
        (self.set)(State::Fetching(v.clone())); let r = self.fetch(&v).and_then(|(f, _hold)| self.place(&f)); let _ = fs::remove_dir_all(&self.dir);
        (self.set)(match r { Ok(true) => { self.have = v.clone(); State::Ready(v) } Ok(false) => State::Offer(v), Err(e) => { eprintln!("could not update to {v}: {e}"); State::Failed(Some(v), e) } })
    }
    /// Clears away what earlier updates left: old programs that were still running then, and downloads that were cut short.
    fn sweep(&self) {
        let each = |d: &Path, f: &dyn Fn(&Path)| for e in fs::read_dir(d).into_iter().flatten().flatten() { f(&e.path()) };
        if cfg!(windows) && matches!(self.how, How::Setup(_) | How::Folder(_)) && let Some(d) = exe().parent() { let old = format!("{}.old-", exe().file_stem().unwrap_or_default().to_string_lossy()); each(d, &|p| if p.file_name().is_some_and(|n| { let n = n.to_string_lossy(); n.starts_with(&old) && n.ends_with(".exe") }) { let _ = fs::remove_file(p); }) }
        // Only with the app itself in its place: halfway through a swap, the old copy is the only one there is.
        if let How::Bundle(app) = &self.how { let (_, old) = beside(app); if old.is_dir() && app.is_dir() { clear(&old) } }
        if let Some(d) = self.dir.parent() { each(d, &|p| if fs::metadata(p).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|a| a > HOUR)) { let _ = fs::remove_dir_all(p); }) }
    }
}

enum Ask { Look, Install(String) }
pub struct Updater { state: Arc<Mutex<State>>, tx: Sender<Ask>, auto: Arc<AtomicBool>, way: Arc<OnceLock<(bool, bool)>> }
impl Updater {
    /// `None` in builds that leave updates to someone else.
    pub fn start(ctx: egui::Context, auto: bool) -> Option<Updater> {
        if !ON { return None } let (state, auto) = (Arc::new(Mutex::new(State::Idle)), Arc::new(AtomicBool::new(auto))); let (tx, rx) = unbounded(); let way = Arc::new(OnceLock::new()); let (s, a, w) = (state.clone(), auto.clone(), way.clone());
        thread::Builder::new().name("update".into()).spawn(move || {
            let now = s.clone(); let mut job = Job::new(move |n| { *s.lock().unwrap() = n; ctx.request_repaint() }); let _ = w.set((job.how.quiet(), job.how == How::Hand)); job.sweep();
            let mut wait = Duration::from_secs(3); // Starting up comes first.
            loop {
                match rx.recv_timeout(wait) { Ok(Ask::Look) => job.look(), Ok(Ask::Install(v)) => job.install(v), Err(RecvTimeoutError::Timeout) => if a.load(Relaxed) { job.look() }, Err(RecvTimeoutError::Disconnected) => return }
                wait = if matches!(*now.lock().unwrap(), State::Failed(None, _)) { HOUR } else { HOUR * 24 } // No connection yet? Then sooner.
            }
        }).ok()?;
        Some(Updater { state, tx, auto, way })
    }
    /// Whether updates install without asking.
    pub fn quiet(&self) -> bool { self.way.get().is_none_or(|w| w.0) }
    /// Whether an update has to be downloaded by the user.
    pub fn by_hand(&self) -> bool { self.way.get().is_some_and(|w| w.1) }
    pub fn state(&self) -> State { self.state.lock().unwrap().clone() }
    pub fn look(&self) { let _ = self.tx.send(Ask::Look); }
    pub fn install(&self, v: String) { let _ = self.tx.send(Ask::Install(v)); }
    pub fn auto(&self, on: bool) { self.auto.store(on, Relaxed); if on { self.look() } }
}

/// `nyckel --update`: looks and installs right away, without a window. Returns the exit code.
pub fn now() -> i32 {
    if !ON { eprintln!("This build of Nyckel doesn't update itself."); return 1 } let mut job = Job::new(|_| ()); job.sweep();
    match job.find() { Err(e) => { eprintln!("{e}"); 1 } Ok(None) => { println!("Nyckel {VERSION} is the newest version."); 0 } Ok(Some(v)) => { println!("Updating Nyckel {VERSION} to {v}"); job.set = Box::new(|s| match s { State::Ready(v) => println!("Nyckel {v} is installed."), State::Failed(_, e) => eprintln!("{e}"), _ => () }); job.install(v.clone()); i32::from(job.have != v) } }
}
/// Opens Nyckel again, once this one is about to close.
pub fn relaunch() {
    let how = How::find(); let mut c = match &how { How::AppImage(f) => Command::new(f), How::Bundle(b) => { let mut c = Command::new(tool("open")); c.arg("-n").arg(b); c } _ => Command::new(exe()) }; for v in ["APPIMAGE", "APPDIR", "ARGV0", "OWD"] { c.env_remove(v); }
    #[cfg(unix)] { use std::os::unix::process::CommandExt; c.process_group(0); } let _ = c.stdin(std::process::Stdio::null()).spawn();
}
/// The page of one version, or of the newest.
pub fn page(version: Option<&str>) -> String { version.map_or(format!("{REPO}/releases/latest"), |v| format!("{REPO}/releases/tag/v{v}")) }
/// The complete changes for this build, also used in the published release notes.
pub fn release_changes() -> impl Iterator<Item = &'static str> {
    const NOTES: &str = include_str!("../packaging/release-notes.md");
    let mut lines = NOTES.lines();
    let has_section = lines.by_ref().any(|line| line.trim() == "## What's new");
    if !has_section { lines = NOTES.lines(); }
    lines.map(str::trim).take_while(move |line| !has_section || !line.starts_with("## ")).filter(|line| !line.is_empty())
}
/// Opens a page in the browser.
pub fn browse(url: &str) { let mut c = if cfg!(windows) { let mut c = Command::new(tool("rundll32.exe")); c.arg("url.dll,FileProtocolHandler"); c } else { Command::new(tool(if cfg!(target_os = "macos") { "open" } else { "xdg-open" })) }; c.arg(url); thread::spawn(move || { let _ = run(&mut c); }); }

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};

    #[test]
    fn only_moves_forward() { assert!(newer("0.3.0", "0.2.9") && newer("0.10.0", "0.9.9") && newer("1.0.0", "0.99.99")); for v in ["0.2.1", "0.2.0", "", "1", "1.2", "1.2.3.4", "9.9.9-beta", "../../x"] { assert!(!newer(v, "0.2.1"), "{v}") } }
    #[test]
    fn reads_checksums() { let a = "a".repeat(64); let l = format!("{a}  Nyckel-Setup.exe\n{} *Nyckel.dmg\nshort  x\n", "b".repeat(64)); assert_eq!(sum(&l, "Nyckel-Setup.exe"), Some(a.as_str())); assert!(sum(&l, "Nyckel.dmg").is_some_and(|s| s.starts_with('b'))); for n in ["x", "Setup.exe", ""] { assert_eq!(sum(&l, n), None) } }

    /// A GitHub with one release. `bad` damages the file on its way.
    fn hub(version: &'static str, name: String, body: &'static [u8], bad: bool) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); let at = format!("http://{}", l.local_addr().unwrap()); let me = at.clone(); let sha: String = Sha256::digest(body).iter().map(|b| format!("{b:02x}")).collect();
        thread::spawn(move || for c in l.incoming() {
            let mut c = c.unwrap(); let mut head = BufReader::new(c.try_clone().unwrap()).lines().map_while(Result::ok); let first = head.next().unwrap_or_default(); head.find(|l| l.is_empty()); let path = first.split(' ').nth(1).unwrap_or("").to_owned();
            let (code, more, out): (u16, String, Vec<u8>) = if path == "/releases/latest" { (302, format!("Location: {me}/moved/releases/latest\r\n"), vec![]) } else if path == "/moved/releases/latest" { (302, format!("Location: {me}/releases/tag/v{version}\r\n"), vec![]) } else if path == format!("/releases/download/v{version}/SHA256SUMS") { (200, String::new(), format!("{sha}  {name}\n").into_bytes()) } else if path == format!("/releases/download/v{version}/{name}") { (200, String::new(), if bad { b"something else".to_vec() } else { body.to_vec() }) } else { (404, String::new(), vec![]) };
            let _ = write!(c, "HTTP/1.1 {code} x\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n", out.len()); let _ = c.write_all(&out);
        }); at
    }
    fn trial(tag: &str, version: &'static str, bad: bool, other: bool) -> (State, Vec<u8>, State) {
        let d = env::temp_dir().join(format!("nyckel-update-{tag}-{}", std::process::id())); let _ = fs::remove_dir_all(&d); fs::create_dir_all(&d).unwrap(); let app = d.join("My Nyckel.AppImage"); fs::write(&app, b"old").unwrap(); #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; fs::set_permissions(&app, fs::Permissions::from_mode(0o755)).unwrap(); }
        let how = How::AppImage(app.clone()); let file = if other { "Nyckel.dmg".into() } else { how.file().unwrap() }; let last = Arc::new(Mutex::new(State::Idle)); let l = last.clone(); let mut j = Job::from(hub(version, file, b"new and better", bad), how, d.join("tmp"), move |s| *l.lock().unwrap() = s);
        j.look(); let first = last.lock().unwrap().clone(); let now = fs::read(&app).unwrap(); #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; assert_eq!(fs::metadata(&app).unwrap().permissions().mode() & 0o777, 0o755, "still a program"); }
        j.look(); let again = last.lock().unwrap().clone(); if !cfg!(windows) { assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "nothing left behind") } fs::remove_dir_all(&d).unwrap(); (first, now, again)
    }
    #[test]
    fn replaces_itself() { let r = || State::Ready("99.0.0".into()); assert_eq!(trial("good", "99.0.0", false, false), (r(), b"new and better".to_vec(), r())); }
    #[test]
    fn refuses_a_damaged_download() { let (s, now, _) = trial("bad", "99.0.0", true, false); assert!(matches!(s, State::Failed(Some(_), _)), "{s:?}"); assert_eq!(now, b"old"); }
    #[test]
    fn stays_put_otherwise() { for (tag, v, other) in [("same", VERSION, false), ("older", "0.0.1", false), ("elsewhere", "99.0.0", true)] { assert_eq!(trial(tag, v, false, other), (State::Current, b"old".to_vec(), State::Current), "{tag}") } }
    #[test]
    fn swaps_a_mac_app() {
        let d = env::temp_dir().join(format!("nyckel-update-mac-{}", std::process::id())); let _ = fs::remove_dir_all(&d); let app = d.join("Nyckel.app"); let (new, old) = beside(&app);
        let make = |at: &Path, what: &str| { fs::create_dir_all(at.join("Contents")).unwrap(); fs::write(at.join("Contents/what"), what).unwrap() }; let is = |at: &Path| fs::read_to_string(at.join("Contents/what")).ok(); let some = |s: &str| Some(s.to_owned());
        make(&app, "one"); assert!(trade(&new, &app, &old).is_err()); assert_eq!((is(&app), is(&old)), (some("one"), None), "no new one, so the old one stays");
        make(&new, "two"); trade(&new, &app, &old).unwrap(); assert_eq!((is(&app), is(&new), is(&old)), (some("two"), None, some("one")));
        // Whatever an update couldn't delete goes at the next start, unless it is the only copy.
        let j = Job::from("http://127.0.0.1:9".into(), How::Bundle(app.clone()), d.join("cache/updates/1"), |_| ()); let away = d.join("away.app");
        fs::rename(&app, &away).unwrap(); j.sweep(); assert_eq!(is(&old), some("one")); fs::rename(&away, &app).unwrap(); j.sweep(); assert_eq!((is(&app), old.exists()), (some("two"), false));
        clear(&old); fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn says_when_github_is_away() { let last = Arc::new(Mutex::new(State::Idle)); let l = last.clone(); Job::from("http://127.0.0.1:9".into(), How::Hand, env::temp_dir().join("nyckel-none"), move |s| *l.lock().unwrap() = s).look(); assert_eq!(*last.lock().unwrap(), State::Failed(None, "I can't reach GitHub right now.".into())); }
}
