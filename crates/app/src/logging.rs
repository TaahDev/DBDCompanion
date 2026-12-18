//! Tiny file logger (GPUI errors are invisible without a logger: `cx.open_window` is async and
//! failures only show up as `log::error!`).
//!
//! * Log file: `<data dir>/dbd-overlays.log` (the previous one is kept as `.old` once it grows
//!   beyond 1 MiB).
//! * Level: `Info` for our crates, `Warn` for everything else (gpui, wgpu/d3d, …); `--log` /
//!   `DBD_OVERLAYS_LOG=debug` raise our crates to `Debug` and everything else to `Info` and echo to
//!   stderr (a release build is a GUI-subsystem exe; the console of the parent shell is attached).

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use log::{Level, LevelFilter, Log, Metadata, Record};

const OUR_TARGETS: &[&str] = &["dbd_overlays", "dbd_core", "hotkeys", "server", "overlay_win"];
const MAX_LOG_BYTES: u64 = 1024 * 1024;

struct Logger {
    file: Mutex<Option<File>>,
    echo: bool,
    verbose: bool,
}

impl Logger {
    fn is_ours(target: &str) -> bool {
        OUR_TARGETS.iter().any(|t| target == *t || target.starts_with(&format!("{t}::")))
    }

    fn limit(&self, target: &str) -> Level {
        match (Self::is_ours(target), self.verbose) {
            (true, true) => Level::Debug,
            (true, false) => Level::Info,
            (false, true) => Level::Info,
            (false, false) => Level::Warn,
        }
    }
}

impl Log for Logger {
    fn enabled(&self, m: &Metadata) -> bool {
        m.level() <= self.limit(m.target())
    }

    fn log(&self, r: &Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let line = format!("{} {:5} {} - {}\n", timestamp(), r.level(), r.target(), r.args());
        if self.echo {
            let _ = std::io::stderr().write_all(line.as_bytes());
        }
        if let Ok(mut f) = self.file.lock()
            && let Some(f) = f.as_mut() {
                let _ = f.write_all(line.as_bytes());
            }
    }

    fn flush(&self) {
        if let Ok(mut f) = self.file.lock()
            && let Some(f) = f.as_mut() {
                let _ = f.flush();
            }
    }
}

/// `HH:MM:SS.mmm` (UTC; good enough to correlate entries).
fn timestamp() -> String {
    let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = d.as_secs() % 86_400;
    format!("{:02}:{:02}:{:02}.{:03}", secs / 3600, (secs / 60) % 60, secs % 60, d.subsec_millis())
}

/// Path of the log file inside the data directory.
pub fn log_path(data_dir: &Path) -> PathBuf {
    data_dir.join("dbd-overlays.log")
}

/// Installs the logger and a panic hook that writes the panic into the log. Never fails
/// (without a writable log file only stderr output remains).
pub fn init(data_dir: &Path, verbose: bool, echo: bool) {
    let path = log_path(data_dir);
    let _ = fs::create_dir_all(data_dir);
    if fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
        let _ = fs::rename(&path, path.with_extension("log.old"));
    }
    let file = OpenOptions::new().create(true).append(true).open(&path).ok();
    let logger = Box::leak(Box::new(Logger { file: Mutex::new(file), echo, verbose }));
    if log::set_logger(logger).is_ok() {
        log::set_max_level(LevelFilter::Debug);
    }
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!(target: "dbd_overlays", "PANIC: {info}");
        log::logger().flush();
        default_hook(info);
    }));
}
