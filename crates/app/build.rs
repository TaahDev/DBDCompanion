//! Embeds the app icon and version info into the exe (Explorer, taskbar, Alt+Tab).
//! If the resource compiler is not available the build still succeeds (plain exe without icon).

fn main() {
    println!("cargo:rerun-if-changed=assets/app-icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/app-icon.ico");
    res.set("ProductName", "DBD Overlays");
    res.set("FileDescription", "DBD Overlays - Streak counter");
    if let Err(e) = res.compile() {
        println!("cargo:warning=could not embed the exe icon: {e}");
    }
}
