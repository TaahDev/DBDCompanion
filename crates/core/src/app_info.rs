//! The one place where the app's name is defined.
//!
//! Renaming the app = change these three constants (plus the package/bin name in the
//! `Cargo.toml` of `crates/app`). Config path, window titles and the like derive from them.

/// Display name (window titles, tray, texts).
pub const APP_NAME: &str = "DBDCompanion";

/// Folder name below `%APPDATA%` (no spaces, stable across display-name changes).
/// Changing it means the user's existing config/stats are no longer found.
pub const APP_DIR_NAME: &str = "DBDOverlays";

/// Binary / file name.
pub const BIN_NAME: &str = "dbdcompanion";

/// Name of the environment variable that overrides the data directory (tests, portable use).
pub const DATA_DIR_ENV: &str = "DBD_OVERLAYS_DATA_DIR";

/// Title of the main window.
pub fn main_window_title() -> String {
    APP_NAME.to_string()
}

/// Title of the on-screen overlay window (never visible, but shown in tools like Spy++/OBS
/// window capture lists).
pub fn overlay_window_title() -> String {
    format!("{APP_NAME} - Overlay")
}

/// Title of the on-screen killer streak overlay window.
pub fn killer_overlay_window_title() -> String {
    format!("{APP_NAME} - Killer Overlay")
}

/// Title of the on-screen 1v1 timer overlay window.
pub fn duel_overlay_window_title() -> String {
    format!("{APP_NAME} - 1v1 Timer Overlay")
}

/// Title of the on-screen killer randomizer overlay window.
pub fn randomizer_overlay_window_title() -> String {
    format!("{APP_NAME} - Killer Randomizer Overlay")
}
