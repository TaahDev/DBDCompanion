//! App-level preferences that are not part of the core settings (they do not affect the
//! overlays): tiny `key=value` text file `app-prefs.txt` in the data directory.

use std::path::{Path, PathBuf};

pub const FILE_NAME: &str = "app-prefs.txt";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prefs {
    /// Closing the main window keeps the app running in the tray (needs a working tray icon).
    pub close_to_tray: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { close_to_tray: false }
    }
}

impl Prefs {
    pub fn parse(text: &str) -> Self {
        let mut p = Self::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            if k.trim() == "close_to_tray" {
                p.close_to_tray = matches!(v.trim(), "true" | "1" | "yes" | "on");
            }
        }
        p
    }

    pub fn to_text(&self) -> String {
        format!("# DBD Overlays - app preferences\nclose_to_tray={}\n", self.close_to_tray)
    }

    pub fn path(dir: &Path) -> PathBuf {
        dir.join(FILE_NAME)
    }

    /// Missing or unreadable file -> defaults.
    pub fn load(dir: &Path) -> Self {
        std::fs::read_to_string(Self::path(dir)).map(|t| Self::parse(&t)).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(Self::path(dir), self.to_text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_roundtrip() {
        assert!(!Prefs::default().close_to_tray);
        assert!(!Prefs::parse("").close_to_tray);
        let on = Prefs { close_to_tray: true };
        assert_eq!(Prefs::parse(&on.to_text()), on);
        assert!(!Prefs::parse("close_to_tray = false\n").close_to_tray);
        assert!(Prefs::parse("garbage\nclose_to_tray=true").close_to_tray);
    }
}
