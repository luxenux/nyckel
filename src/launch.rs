//! The app's icon, and its place in the app launcher when it runs as an AppImage. Packages and installers
//! see to the launcher themselves; an AppImage is one file that nothing else announces, so it adds its own
//! entry, follows the file when it is moved, and takes the entry away again if asked to.
use std::sync::Arc;

pub fn icon() -> Arc<egui::IconData> {
    // macOS takes the icon from the app bundle, which already has the right shape and margins.
    if cfg!(target_os = "macos") { return Arc::default() }
    let i = image::load_from_memory(include_bytes!("../assets/icons/256.png")).expect("built-in icon").into_rgba8(); Arc::new(egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() })
}

#[cfg(not(target_os = "linux"))]
pub fn appimage() -> Option<std::path::PathBuf> { None }
#[cfg(not(target_os = "linux"))]
pub fn keep(_: bool) -> bool { false }
#[cfg(target_os = "linux")]
pub use linux::{appimage, keep};

#[cfg(target_os = "linux")]
mod linux {
    use std::{env, fs, io, path::{Path, PathBuf}};
    const ENTRY: &str = include_str!("../packaging/linux/nyckel.desktop");
    /// Marks the entry as ours to change. One from a package or made by hand is left alone.
    const MARK: &str = "X-Nyckel-AppImage=true";
    const ICONS: [(&str, &[u8]); 3] = [("scalable/apps/nyckel.svg", include_bytes!("../assets/icons/nyckel.svg")), ("256x256/apps/nyckel.png", include_bytes!("../assets/icons/256.png")), ("48x48/apps/nyckel.png", include_bytes!("../assets/icons/48.png"))];

    /// The AppImage this is running from. Programs started by some other AppImage inherit its variables, so
    /// they only count when this very program sits inside the mounted image.
    pub fn appimage() -> Option<PathBuf> { let (file, dir) = (PathBuf::from(env::var_os("APPIMAGE")?), PathBuf::from(env::var_os("APPDIR")?)); (file.is_absolute() && file.is_file() && env::current_exe().ok()?.starts_with(dir.canonicalize().ok()?)).then_some(file) }
    fn home() -> Option<PathBuf> { env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share"))) }
    /// Adds, refreshes or removes the entry. True if Nyckel is new in the launcher.
    pub fn keep(on: bool) -> bool {
        let (Some(file), Some(data)) = (appimage(), home()) else { return false }; let shared = env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
        if on && shared.split(':').any(|d| Path::new(d).join("applications/nyckel.desktop").is_file()) { return false }
        place(&data, &file, on).unwrap_or_else(|e| { eprintln!("could not update the app launcher: {e}"); false })
    }
    fn place(data: &Path, file: &Path, on: bool) -> io::Result<bool> {
        let to = data.join("applications/nyckel.desktop"); let was = fs::read_to_string(&to).ok(); if was.as_ref().is_some_and(|w| !w.lines().any(|l| l == MARK)) { return Ok(false) }
        let icons = ICONS.map(|(n, b)| (data.join("icons/hicolor").join(n), b));
        if !on { if was.is_some() { fs::remove_file(&to)?; for (p, _) in &icons { let _ = fs::remove_file(p); } } return Ok(false) }
        let want = entry(file); if was.as_ref() == Some(&want) { return Ok(false) }
        for (p, b) in &icons { fs::create_dir_all(p.parent().unwrap_or(data))?; fs::write(p, b)?; } fs::create_dir_all(data.join("applications"))?; let tmp = to.with_extension("new"); fs::write(&tmp, want)?; fs::rename(&tmp, &to)?; Ok(was.is_none())
    }
    fn entry(file: &Path) -> String {
        // A quoted argument: the shell's special characters get a backslash, which the file format doubles, and % is written twice.
        let path = file.to_string_lossy(); let mut q = String::from("\""); for c in path.chars() { match c { '\\' => q.push_str("\\\\\\\\"), '"' | '`' | '$' => { q.push_str("\\\\"); q.push(c) } '%' => q.push_str("%%"), c => q.push(c) } } q.push('"');
        ENTRY.lines().map(|l| match l { "Exec=nyckel" => format!("Exec={q}\n"), "TryExec=nyckel" => format!("TryExec={}\n", path.replace('\\', "\\\\")), l => format!("{l}\n") }).collect::<String>() + MARK + "\n"
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn adds_follows_and_removes_only_its_own_entry() {
            let d = env::temp_dir().join(format!("nyckel-launch-{}", std::process::id())); let _ = fs::remove_dir_all(&d); let f = d.join("applications/nyckel.desktop"); let read = || fs::read_to_string(&f).unwrap();
            assert!(place(&d, Path::new("/opt/My Apps/100% $new.AppImage"), true).unwrap()); assert!(read().contains("\nExec=\"/opt/My Apps/100%% \\\\$new.AppImage\"\n"), "{}", read()); assert!(read().contains("\nTryExec=/opt/My Apps/100% $new.AppImage\n")); assert!(d.join("icons/hicolor/256x256/apps/nyckel.png").is_file());
            assert!(!place(&d, Path::new("/opt/moved.AppImage"), true).unwrap()); assert!(read().contains("\nExec=\"/opt/moved.AppImage\"\n"));
            place(&d, Path::new("/opt/moved.AppImage"), false).unwrap(); assert!(!f.exists() && !d.join("icons/hicolor/256x256/apps/nyckel.png").exists());
            fs::write(&f, "[Desktop Entry]\nExec=mine\n").unwrap(); for on in [true, false] { assert!(!place(&d, Path::new("/opt/x.AppImage"), on).unwrap()); assert!(read().contains("Exec=mine")) } fs::remove_dir_all(&d).unwrap();
        }
    }
}
