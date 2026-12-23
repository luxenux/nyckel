// Windows shows the icon, name and version that are stored inside the program itself.
fn main() {
    println!("cargo:rerun-if-changed=packaging/windows/nyckel.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new(); r.set_icon("packaging/windows/nyckel.ico"); r.set("ProductName", "Nyckel"); r.set("FileDescription", "Nyckel"); r.set("LegalCopyright", "GPL-3.0-or-later"); r.set("CompanyName", "luxenux"); r.set("OriginalFilename", "nyckel.exe"); r.compile().expect("add the icon and version to the program");
        // The libraries it names are all part of Windows. One of the same name lying beside it, say in Downloads, is not for us.
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") { println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800") }
    }
}
