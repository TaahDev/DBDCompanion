//! Persistence: `config.toml` (settings) and `stats.json` (statistics + undo history) in the
//! data directory.
//!
//! * Location: [`data_dir`] = `%APPDATA%\DBDOverlays`, overridable with the environment
//!   variable `DBD_OVERLAYS_DATA_DIR` (tests, portable mode).
//! * **Atomic writes**: temp file in the same directory, `sync_all`, `rename` over the target.
//!   A crash or power loss leaves either the old or the new file, never half of one.
//! * **Tolerant loading**: missing file -> defaults; unreadable/corrupt file -> defaults, the
//!   broken file is kept as `<name>.bak`, and a [`LoadIssue`] is reported. Loading never
//!   panics and never fails. Missing fields fall back to defaults (serde), unknown fields are
//!   ignored. Single broken history entries are skipped instead of discarding all statistics.
//! * `schema_version` is stored in both files; a file from a *newer* app version is loaded
//!   as far as possible but copied to `.bak` first.
//! * **Debounce is the caller's job**: [`crate::store::Store`] tracks dirty flags; call
//!   [`Storage::flush`] e.g. 500 ms after the last change and once more on exit.
//!   Only dirty files are written. Single-process only (no file locking between two app
//!   instances).

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Deserializer, Serialize};

use crate::app_info::{APP_DIR_NAME, APP_NAME, DATA_DIR_ENV};
use crate::duel::{DuelModel, MatchRecord, PLAYERS};
use crate::killer::{KillerHistoryEntry, KillerModel, KillerStats};
use crate::killers::DEFAULT_KILLER;
use crate::model::{HistoryEntry, Model};
use crate::settings::{SETTINGS_SCHEMA_VERSION, Settings};
use crate::stats::StatsState;
use crate::store::{Dirty, Store};

pub const CONFIG_FILE: &str = "config.toml";
pub const STATS_FILE: &str = "stats.json";
pub const STATS_SCHEMA_VERSION: u32 = 1;

/// Data directory: `$DBD_OVERLAYS_DATA_DIR` if set and non-empty, otherwise
/// `%APPDATA%\DBDOverlays` (fallbacks: `%USERPROFILE%\AppData\Roaming`, `$HOME/.config`,
/// finally the temp directory – never panics).
pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os(DATA_DIR_ENV).filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    let non_empty = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = non_empty("APPDATA")
        .or_else(|| non_empty("USERPROFILE").map(|p| p.join("AppData").join("Roaming")))
        .or_else(|| non_empty("HOME").map(|p| p.join(".config")))
        .unwrap_or_else(std::env::temp_dir);
    base.join(APP_DIR_NAME)
}

/// Content of `stats.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatsFile {
    pub schema_version: u32,
    pub stats: StatsState,
    /// Undo history, oldest first (at most `HISTORY_LIMIT` entries).
    #[serde(deserialize_with = "lenient_history")]
    pub history: Vec<HistoryEntry>,
    /// Killer streak overlay. Missing in files of older versions (then everything starts at 0).
    pub killers: KillerFile,
    /// 1v1 timer: saved times and series score. Missing in files of older versions.
    pub duel: DuelFile,
}

impl Default for StatsFile {
    fn default() -> Self {
        Self {
            schema_version: STATS_SCHEMA_VERSION,
            stats: StatsState::default(),
            history: Vec::new(),
            killers: KillerFile::default(),
            duel: DuelFile::default(),
        }
    }
}

impl StatsFile {
    pub fn from_model(m: &Model) -> Self {
        Self {
            schema_version: STATS_SCHEMA_VERSION,
            stats: *m.stats(),
            history: m.history_vec(),
            killers: KillerFile::from_model(m.killer()),
            duel: DuelFile::from_model(m.duel()),
        }
    }

    /// Restores the model (repairs counters, trims history).
    pub fn into_model(self) -> Model {
        Model::from_parts(self.stats, self.history)
            .with_killer(self.killers.into_model())
            .with_duel(self.duel.into_model())
    }
}

/// The 1v1 timer part of `stats.json`: who is the survivor, the saved times of the current match,
/// the wins of finished matches and those matches. A running timer is never saved.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DuelFile {
    /// Index (0 or 1) of the player who is the survivor.
    pub survivor: usize,
    /// Saved time (milliseconds) of each player in the current match.
    pub times: [Option<u64>; PLAYERS],
    /// Wins of the finished matches.
    pub wins: [u32; PLAYERS],
    #[serde(deserialize_with = "lenient_matches")]
    pub history: Vec<MatchRecord>,
}

impl DuelFile {
    pub fn from_model(m: &DuelModel) -> Self {
        Self {
            survivor: m.survivor(),
            times: m.times(),
            wins: m.archived_wins(),
            history: m.history().copied().collect(),
        }
    }

    /// Restores the model (repairs impossible values; the timer starts idle).
    pub fn into_model(self) -> DuelModel {
        DuelModel::from_parts(self.survivor, self.times, self.wins, self.history)
    }
}

/// Skips finished matches that do not parse.
fn lenient_matches<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<MatchRecord>, D::Error> {
    let raw = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(raw.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect())
}

/// The killer part of `stats.json`: selected killer (slug), counters per killer (slug) and the
/// killer undo history, oldest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KillerFile {
    pub selected: String,
    pub stats: BTreeMap<String, KillerStats>,
    #[serde(deserialize_with = "lenient_killer_history")]
    pub history: Vec<KillerHistoryEntry>,
}

impl Default for KillerFile {
    fn default() -> Self {
        Self { selected: DEFAULT_KILLER.to_string(), stats: BTreeMap::new(), history: Vec::new() }
    }
}

impl KillerFile {
    pub fn from_model(m: &KillerModel) -> Self {
        Self { selected: m.selected().to_string(), stats: m.all_stats().clone(), history: m.history_vec() }
    }

    /// Restores the model (drops unknown killers, repairs counters, trims history).
    pub fn into_model(self) -> KillerModel {
        KillerModel::from_parts(&self.selected, self.stats, self.history)
    }
}

/// Skips killer history entries that do not parse.
fn lenient_killer_history<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<KillerHistoryEntry>, D::Error> {
    let raw = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(raw.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect())
}

/// Skips history entries that do not parse (e.g. an action name from a future version).
fn lenient_history<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<HistoryEntry>, D::Error> {
    let raw = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(raw.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect())
}

/// Something worth telling the user after loading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadIssue {
    pub file: PathBuf,
    pub kind: LoadIssueKind,
    /// Human-readable description (English, technical).
    pub message: String,
    /// Where the unusable original was saved, if that worked.
    pub backup: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadIssueKind {
    /// File exists but could not be parsed; defaults are used, original kept as `.bak`.
    Corrupt,
    /// File exists but could not be read (permissions, locked …); defaults are used.
    Unreadable,
    /// File was written by a newer app version; loaded best-effort, original kept as `.bak`.
    NewerVersion,
}

/// Result of [`Storage::load`].
#[derive(Clone, Debug)]
pub struct Loaded {
    pub settings: Settings,
    pub stats: StatsFile,
    pub issues: Vec<LoadIssue>,
}

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("could not write {path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("could not serialize {what}: {message}")]
    Serialize { what: &'static str, message: String },
}

/// Reads and writes the two files of one data directory.
#[derive(Clone, Debug)]
pub struct Storage {
    dir: PathBuf,
    write_lock: Arc<Mutex<()>>,
}

impl Storage {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into(), write_lock: Arc::new(Mutex::new(())) }
    }

    /// [`data_dir`] (`%APPDATA%\DBDOverlays` or the env override).
    pub fn default_location() -> Self {
        Self::new(data_dir())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn config_path(&self) -> PathBuf {
        self.dir.join(CONFIG_FILE)
    }

    pub fn stats_path(&self) -> PathBuf {
        self.dir.join(STATS_FILE)
    }

    /// Loads both files, see the module documentation. Does not create the directory or
    /// write anything except `.bak` copies of unusable files.
    pub fn load(&self) -> Loaded {
        let mut issues = Vec::new();
        let settings = self.load_settings(&mut issues);
        let stats = self.load_stats(&mut issues);
        Loaded { settings, stats, issues }
    }

    /// Convenience: [`Storage::load`] and build the [`Store`] from it.
    pub fn load_store(&self) -> (Store, Vec<LoadIssue>) {
        let l = self.load();
        (Store::new(l.settings, l.stats.into_model()), l.issues)
    }

    fn load_settings(&self, issues: &mut Vec<LoadIssue>) -> Settings {
        let path = self.config_path();
        let Some(text) = self.read_text(&path, issues) else {
            return Settings::default();
        };
        match toml::from_str::<Settings>(&text) {
            Ok(mut s) => {
                if s.schema_version > SETTINGS_SCHEMA_VERSION {
                    let backup = backup_copy(&path);
                    issues.push(LoadIssue {
                        file: path,
                        kind: LoadIssueKind::NewerVersion,
                        message: format!(
                            "config.toml has schema_version {} but this version of {APP_NAME} knows {}",
                            s.schema_version, SETTINGS_SCHEMA_VERSION
                        ),
                        backup,
                    });
                }
                // The first versions saved the upper-case default title; show the new default instead.
                // Only done when loading, so typing "STREAK" in the app stays possible.
                s.overlay.upgrade_legacy_title();
                s.sanitize();
                s
            }
            Err(e) => {
                issues.push(corrupt(&path, e.to_string()));
                Settings::default()
            }
        }
    }

    fn load_stats(&self, issues: &mut Vec<LoadIssue>) -> StatsFile {
        let path = self.stats_path();
        let Some(text) = self.read_text(&path, issues) else {
            return StatsFile::default();
        };
        match serde_json::from_str::<StatsFile>(&text) {
            Ok(mut f) => {
                if f.schema_version > STATS_SCHEMA_VERSION {
                    let backup = backup_copy(&path);
                    issues.push(LoadIssue {
                        file: path,
                        kind: LoadIssueKind::NewerVersion,
                        message: format!(
                            "stats.json has schema_version {} but this version of {APP_NAME} knows {}",
                            f.schema_version, STATS_SCHEMA_VERSION
                        ),
                        backup,
                    });
                }
                f.schema_version = STATS_SCHEMA_VERSION;
                f.stats.sanitize();
                f.killers = KillerFile::from_model(&f.killers.into_model());
                f.duel = DuelFile::from_model(&f.duel.into_model());
                f
            }
            Err(e) => {
                issues.push(corrupt(&path, e.to_string()));
                StatsFile::default()
            }
        }
    }

    /// `None` = missing / unreadable / not UTF-8 (issue recorded where relevant).
    fn read_text(&self, path: &Path, issues: &mut Vec<LoadIssue>) -> Option<String> {
        match fs::read(path) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(t) => Some(t.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(t)),
                Err(e) => {
                    issues.push(corrupt(path, format!("not valid UTF-8: {e}")));
                    None
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => {
                issues.push(LoadIssue {
                    file: path.to_path_buf(),
                    kind: LoadIssueKind::Unreadable,
                    message: format!("could not read {}: {e}", path.display()),
                    backup: None,
                });
                None
            }
        }
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<(), StorageError> {
        let mut s = settings.clone();
        s.sanitize();
        let body = toml::to_string_pretty(&s)
            .map_err(|e| StorageError::Serialize { what: "settings", message: e.to_string() })?;
        let text = format!(
            "# {APP_NAME} settings. Edit while the app is closed; invalid files are moved to config.toml.bak.\n\n{body}"
        );
        self.write(&self.config_path(), text.as_bytes())
    }

    pub fn save_stats(&self, file: &StatsFile) -> Result<(), StorageError> {
        let text = serde_json::to_string(file)
            .map_err(|e| StorageError::Serialize { what: "stats", message: e.to_string() })?;
        self.write(&self.stats_path(), text.as_bytes())
    }

    /// Writes **both** files from the store's current state and clears its dirty flags.
    pub fn save(&self, store: &Store) -> Result<(), StorageError> {
        store.take_dirty();
        let (settings, stats) = store.persistent_state();
        if let Err(e) = self.save_settings(&settings).and_then(|_| self.save_stats(&stats)) {
            store.mark_dirty(Dirty { settings: true, stats: true });
            return Err(e);
        }
        Ok(())
    }

    /// Writes only the files the store marked dirty and returns which ones were written.
    /// On an error the dirty flags are restored so a later retry writes again.
    ///
    /// Typical use: a 500 ms timer after the last change, plus once on shutdown.
    pub fn flush(&self, store: &Store) -> Result<Dirty, StorageError> {
        let dirty = store.take_dirty();
        if !dirty.any() {
            return Ok(dirty);
        }
        // state is read *after* take_dirty: a change in between just sets the flag again
        let (settings, stats) = store.persistent_state();
        let mut done = Dirty::default();
        let mut result = Ok(());
        if dirty.settings {
            match self.save_settings(&settings) {
                Ok(()) => done.settings = true,
                Err(e) => result = Err(e),
            }
        }
        if dirty.stats && result.is_ok() {
            match self.save_stats(&stats) {
                Ok(()) => done.stats = true,
                Err(e) => result = Err(e),
            }
        }
        match result {
            Ok(()) => Ok(done),
            Err(e) => {
                store.mark_dirty(Dirty {
                    settings: dirty.settings && !done.settings,
                    stats: dirty.stats && !done.stats,
                });
                Err(e)
            }
        }
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
        let _guard = self.write_lock.lock().unwrap_or_else(PoisonError::into_inner);
        write_atomic(path, bytes).map_err(|source| StorageError::Io { path: path.to_path_buf(), source })
    }
}

/// Writes `bytes` to `path` atomically (temp file + rename). Creates parent directories.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let mut tmp_name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    tmp_name.push(".tmp");
    let tmp = path.with_file_name(tmp_name);
    let result = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        // On Windows `rename` replaces an existing destination atomically (MoveFileEx).
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".bak");
    path.with_file_name(name)
}

/// Copy of a file as `<name>.bak` (replaces an older backup).
fn backup_copy(path: &Path) -> Option<PathBuf> {
    let bak = backup_path(path);
    fs::copy(path, &bak).ok().map(|_| bak)
}

/// Moves an unusable file out of the way as `<name>.bak` (falls back to copy).
fn corrupt(path: &Path, message: String) -> LoadIssue {
    let bak = backup_path(path);
    let _ = fs::remove_file(&bak);
    let backup = match fs::rename(path, &bak) {
        Ok(()) => Some(bak),
        Err(_) => backup_copy(path),
    };
    LoadIssue {
        file: path.to_path_buf(),
        kind: LoadIssueKind::Corrupt,
        message: format!("could not parse {}: {message}", path.display()),
        backup,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{Action, StatsAction};
    use crate::stats::{StatScope, Stats};
    use crate::settings::{MonitorHint, OverlayPosition};

    fn storage() -> (tempfile::TempDir, Storage) {
        let dir = tempfile::tempdir().unwrap();
        let st = Storage::new(dir.path().join("nested").join(APP_DIR_NAME));
        (dir, st)
    }

    #[test]
    fn missing_files_give_defaults_without_issues_or_writes() {
        let (_t, st) = storage();
        let l = st.load();
        assert_eq!(l.settings, Settings::default());
        assert_eq!(l.stats, StatsFile::default());
        assert!(l.issues.is_empty());
        assert!(!st.dir().exists(), "loading must not create the directory");
    }

    #[test]
    fn roundtrip_settings_and_stats() {
        let (_t, st) = storage();
        let store = Store::default();
        store.apply(Action::Escape);
        store.apply(Action::Escape);
        store.apply(Action::Death);
        store.apply(Action::ToggleOverlayLock);
        store.update_settings(|s| {
            s.overlay.title = "MY RUN".into();
            s.overlay.accent_color = "#FF00AA".into();
            s.overlay.scale = 1.5;
            s.overlay.tile_opacity = 0.6;
            s.overlay.tiles.pb = false;
            s.overlay.stat_scope = StatScope::Session;
            s.overlay.position = Some(OverlayPosition {
                x: -1800,
                y: 40,
                monitor: Some(MonitorHint { name: r"\\.\DISPLAY2".into(), x: -1920, y: 0, width: 1920, height: 1080 }),
            });
            s.server.port = 50000;
            s.server.token = Some("secret".into());
            s.set_hotkey(Action::Escape, Some("Ctrl+Alt+E".into()));
            s.set_hotkey(Action::Death, None);
        });
        st.save(&store).unwrap();
        assert!(!store.is_dirty());

        let (loaded, issues) = st.load_store();
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(loaded.stats(), store.stats());
        assert_eq!(*loaded.settings(), *store.settings());
        assert_eq!(loaded.settings().hotkey(Action::Escape), Some("Ctrl+Alt+E"));
        assert_eq!(loaded.settings().hotkey(Action::Death), None);
        // the undo history survives the restart
        assert!(loaded.snapshot().can_undo);
        loaded.apply(Action::Undo);
        assert_eq!(loaded.stats().lifetime, Stats { current: 2, pb: 2, total: 2, escapes: 2 });
    }

    #[test]
    fn killer_state_survives_a_restart() {
        let (_t, st) = storage();
        let store = Store::default();
        for a in [Action::Killer4K, Action::Killer4K, Action::Killer1K] {
            store.apply(a);
        }
        store.select_killer("the-nurse");
        store.apply(Action::Killer4K);
        store.update_settings(|s| {
            s.killer_overlay.title = "NURSE".into();
            s.killer_overlay.portrait_color = "#112233".into();
            s.killer_overlay.tiles.avg = false;
            s.killer_overlay.visible = true;
            s.set_hotkey(Action::Killer4K, Some("Ctrl+Alt+K".into()));
        });
        st.save(&store).unwrap();
        let (loaded, issues) = st.load_store();
        assert!(issues.is_empty(), "{issues:?}");
        let (a, b) = (store.snapshot(), loaded.snapshot());
        assert_eq!(a.killer, b.killer);
        assert_eq!(b.killer.selected, "the-nurse");
        assert_eq!(b.killer.stats_of("the-trapper").total, 3);
        assert_eq!(*loaded.settings(), *store.settings());
        assert_eq!(loaded.settings().killer_overlay.portrait_color, "#112233");
        // the killer undo history survives, too
        loaded.apply(Action::KillerUndo);
        assert_eq!(loaded.snapshot().killer.stats_of("the-nurse").total, 0);
    }

    #[test]
    fn duel_state_survives_a_restart_but_a_running_timer_does_not() {
        let (_t, st) = storage();
        let store = Store::default();
        store.apply(Action::DuelStart);
        store.apply(Action::DuelSave);
        store.apply(Action::DuelStart);
        store.apply(Action::DuelSave);
        store.apply(Action::DuelNewMatch);
        store.apply(Action::DuelStart); // left running
        store.update_settings(|s| {
            s.duel_overlay.player_one = "Taah".into();
            s.duel_overlay.player_two = "Friend".into();
            s.duel_overlay.visible = true;
            s.set_hotkey(Action::DuelSave, Some("Ctrl+Alt+S".into()));
        });
        st.save(&store).unwrap();
        let (loaded, issues) = st.load_store();
        assert!(issues.is_empty(), "{issues:?}");
        let (a, b) = (store.snapshot().duel, loaded.snapshot().duel);
        assert!(a.is_running() && !b.is_running(), "the timer starts idle");
        assert_eq!((a.times, a.wins, a.history.clone()), (b.times, b.wins, b.history.clone()));
        assert_eq!(b.history.len(), 1);
        assert_eq!(*loaded.settings(), *store.settings());
        assert_eq!(loaded.settings().duel_overlay.player_two, "Friend");
    }

    #[test]
    fn broken_duel_data_is_repaired_not_fatal() {
        let (_t, st) = storage();
        fs::create_dir_all(st.dir()).unwrap();
        fs::write(
            st.stats_path(),
            r#"{"schema_version":1,"duel":{"survivor":5,"times":[18446744073709551615,null],"wins":[2,1],
               "history":[{"times":[10,20]},{"nonsense":true},{"times":[30]}]}}"#,
        )
        .unwrap();
        let (store, issues) = st.load_store();
        assert!(issues.is_empty(), "{issues:?}");
        let d = store.snapshot().duel;
        assert_eq!(d.survivor, 1);
        assert_eq!(d.times, [Some(crate::duel::MAX_TIME_MS), None]);
        assert_eq!(d.history.len(), 1, "only the valid match is kept");
        assert_eq!(d.wins, [2, 1]);
    }

    #[test]
    fn stats_file_of_an_older_version_loads_without_killers() {
        let (_t, st) = storage();
        fs::create_dir_all(st.dir()).unwrap();
        fs::write(
            st.stats_path(),
            r#"{"schema_version":1,"stats":{"lifetime":{"current":2,"pb":2,"total":3,"escapes":2}},"history":[]}"#,
        )
        .unwrap();
        let l = st.load();
        assert!(l.issues.is_empty(), "{:?}", l.issues);
        assert_eq!(l.stats.stats.lifetime.total, 3);
        assert_eq!(l.stats.killers, KillerFile::default());
        assert_eq!(l.stats.duel, DuelFile::default());
    }

    #[test]
    fn broken_killer_data_is_repaired_not_fatal() {
        let (_t, st) = storage();
        fs::create_dir_all(st.dir()).unwrap();
        fs::write(
            st.stats_path(),
            r#"{"schema_version":1,"killers":{"selected":"nobody",
               "stats":{"the-nurse":{"current":9,"pb":1,"total":2,"four_k":7,"kills":50},"ghost":{"total":4}},
               "history":[{"killer":"the-nurse","kills":4,"before":{}},{"nonsense":true},{"killer":"ghost","kills":1,"before":{}}]}}"#,
        )
        .unwrap();
        let (store, issues) = st.load_store();
        assert!(issues.is_empty(), "{issues:?}");
        let k = store.snapshot().killer;
        assert_eq!(k.selected, DEFAULT_KILLER);
        assert_eq!(k.stats.len(), 1);
        assert_eq!(k.stats_of("the-nurse"), KillerStats { current: 2, pb: 2, total: 2, four_k: 2, kills: 8 });
        store.apply(Action::KillerUndo);
        assert!(store.snapshot().killer.stats_of("the-nurse").total == 0, "the one valid history entry is usable");
    }

    #[test]
    fn written_toml_is_readable_and_stable() {
        let (_t, st) = storage();
        st.save_settings(&Settings::default()).unwrap();
        let text = fs::read_to_string(st.config_path()).unwrap();
        assert!(text.contains("schema_version = 1"));
        assert!(text.contains("[hotkeys]"));
        assert!(text.contains("escape = \"Shift+F5\""));
        assert!(text.contains("scale = 1.0"));
        assert!(text.contains("tile_opacity = 0.85"));
        assert!(text.contains("stat_scope = \"lifetime\""));
        assert!(!text.contains("position"), "None must be omitted: {text}");
    }

    #[test]
    fn corrupt_files_fall_back_to_defaults_and_keep_a_backup() {
        let (_t, st) = storage();
        fs::create_dir_all(st.dir()).unwrap();
        fs::write(st.config_path(), "this is [not toml").unwrap();
        fs::write(st.stats_path(), "{\"stats\": ").unwrap();
        let l = st.load();
        assert_eq!(l.settings, Settings::default());
        assert_eq!(l.stats, StatsFile::default());
        assert_eq!(l.issues.len(), 2);
        assert!(l.issues.iter().all(|i| i.kind == LoadIssueKind::Corrupt && i.backup.is_some()));
        assert_eq!(fs::read_to_string(st.dir().join("config.toml.bak")).unwrap(), "this is [not toml");
        assert_eq!(fs::read_to_string(st.dir().join("stats.json.bak")).unwrap(), "{\"stats\": ");
        assert!(!st.config_path().exists());
        // the next load is clean again
        assert!(st.load().issues.is_empty());
    }

    #[test]
    fn binary_garbage_does_not_panic() {
        let (_t, st) = storage();
        fs::create_dir_all(st.dir()).unwrap();
        fs::write(st.config_path(), [0xff, 0xfe, 0x00, 0x80, 0xc3]).unwrap();
        fs::write(st.stats_path(), []).unwrap();
        let l = st.load();
        assert_eq!(l.settings, Settings::default());
        assert_eq!(l.stats, StatsFile::default());
        assert_eq!(l.issues.len(), 2);
    }

    #[test]
    fn missing_fields_use_defaults_and_unknown_fields_are_ignored() {
        let (_t, st) = storage();
        fs::create_dir_all(st.dir()).unwrap();
        fs::write(
            st.config_path(),
            "future_thing = 1\n[overlay]\ntitle = \"HELLO\"\nscale = 2.0\nunknown = true\n[hotkeys]\nescape = \"F9\"\n",
        )
        .unwrap();
        fs::write(st.stats_path(), r#"{"stats":{"lifetime":{"total":4,"escapes":3}},"extra":1}"#).unwrap();
        let l = st.load();
        assert!(l.issues.is_empty(), "{:?}", l.issues);
        assert_eq!(l.settings.overlay.title, "HELLO");
        assert_eq!(l.settings.overlay.scale, 2.0);
        assert_eq!(l.settings.overlay.accent_color, "#00FBFF"); // default
        assert!(l.settings.overlay.locked);
        assert_eq!(l.settings.server.port, 47823);
        assert_eq!(l.settings.hotkey(Action::Escape), Some("F9"));
        assert_eq!(l.settings.hotkey(Action::Undo), Some("Shift+F7")); // filled in
        assert_eq!(l.stats.stats.lifetime, Stats { current: 0, pb: 0, total: 4, escapes: 3 });
        assert!(l.stats.history.is_empty());
    }

    #[test]
    fn out_of_range_values_are_clamped_on_load() {
        let (_t, st) = storage();
        fs::create_dir_all(st.dir()).unwrap();
        fs::write(st.config_path(), "[overlay]\nscale = 40.0\ntile_opacity = -3.0\naccent_color = \"nope\"\n").unwrap();
        let l = st.load();
        assert_eq!(l.settings.overlay.scale, 3.0);
        assert_eq!(l.settings.overlay.tile_opacity, 0.0);
        assert_eq!(l.settings.overlay.accent_color, "#00FBFF");
    }

    #[test]
    fn bom_is_tolerated() {
        let (_t, st) = storage();
        fs::create_dir_all(st.dir()).unwrap();
        fs::write(st.config_path(), "\u{feff}[overlay]\ntitle = \"BOM\"\n").unwrap();
        let l = st.load();
        assert!(l.issues.is_empty());
        assert_eq!(l.settings.overlay.title, "BOM");
    }

    #[test]
    fn bad_history_entries_are_skipped_not_fatal() {
        let (_t, st) = storage();
        fs::create_dir_all(st.dir()).unwrap();
        let good = r#"{"action":"escape","before":{"lifetime":{"current":0,"pb":0,"total":0,"escapes":0},"session":{}}}"#;
        let bad = r#"{"action":"hatch","before":{}}"#;
        fs::write(
            st.stats_path(),
            format!(r#"{{"stats":{{"lifetime":{{"current":1,"pb":1,"total":1,"escapes":1}}}},"history":[{bad},{good},42]}}"#),
        )
        .unwrap();
        let l = st.load();
        assert!(l.issues.is_empty(), "{:?}", l.issues);
        assert_eq!(l.stats.history.len(), 1);
        assert_eq!(l.stats.stats.lifetime.total, 1);
    }

    #[test]
    fn impossible_stats_are_repaired() {
        let (_t, st) = storage();
        fs::create_dir_all(st.dir()).unwrap();
        fs::write(st.stats_path(), r#"{"stats":{"lifetime":{"current":7,"pb":2,"total":3,"escapes":9}}}"#).unwrap();
        let l = st.load();
        assert_eq!(l.stats.stats.lifetime, Stats { current: 7, pb: 7, total: 3, escapes: 3 });
    }

    #[test]
    fn newer_schema_is_loaded_best_effort_with_backup() {
        let (_t, st) = storage();
        fs::create_dir_all(st.dir()).unwrap();
        fs::write(st.config_path(), "schema_version = 99\n[overlay]\ntitle = \"NEW\"\n").unwrap();
        let l = st.load();
        assert_eq!(l.settings.overlay.title, "NEW");
        assert_eq!(l.issues.len(), 1);
        assert_eq!(l.issues[0].kind, LoadIssueKind::NewerVersion);
        assert!(st.dir().join("config.toml.bak").exists());
        assert!(st.config_path().exists(), "the original stays in place");
    }

    #[test]
    fn flush_writes_only_dirty_files_and_clears_the_flags() {
        let (_t, st) = storage();
        let store = Store::default();
        assert_eq!(st.flush(&store).unwrap(), Dirty::default());
        assert!(!st.dir().exists());

        store.apply(Action::Escape);
        assert_eq!(st.flush(&store).unwrap(), Dirty { settings: false, stats: true });
        assert!(st.stats_path().exists());
        assert!(!st.config_path().exists());
        assert!(!store.is_dirty());

        store.apply(Action::ToggleOverlayVisible);
        assert_eq!(st.flush(&store).unwrap(), Dirty { settings: true, stats: false });
        assert!(st.config_path().exists());
    }

    #[test]
    fn failed_flush_keeps_the_store_dirty() {
        let dir = tempfile::tempdir().unwrap();
        // the "directory" is a file -> create_dir_all fails
        let blocker = dir.path().join("blocker");
        fs::write(&blocker, "x").unwrap();
        let st = Storage::new(blocker.join("data"));
        let store = Store::default();
        store.apply(Action::Escape);
        store.apply(Action::ToggleOverlayLock);
        assert!(st.flush(&store).is_err());
        assert_eq!(store.dirty(), Dirty { settings: true, stats: true });
    }

    #[test]
    fn atomic_write_replaces_and_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a").join("f.json");
        write_atomic(&p, b"one").unwrap();
        write_atomic(&p, b"two").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"two");
        let names: Vec<_> = fs::read_dir(p.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, vec![std::ffi::OsString::from("f.json")]);
    }

    #[test]
    fn history_limit_is_enforced_on_load() {
        let (_t, st) = storage();
        let mut model = Model::with_limit(1000);
        for _ in 0..300 {
            model.apply(StatsAction::Escape);
        }
        st.save_stats(&StatsFile::from_model(&model)).unwrap();
        let (store, _) = st.load_store();
        let mut undos = 0;
        while store.apply(Action::Undo).stats {
            undos += 1;
        }
        assert_eq!(undos, crate::model::HISTORY_LIMIT);
    }

    #[test]
    fn data_dir_honours_the_env_override() {
        // Only this test touches the variable (tests run in parallel threads).
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: no other test in this crate reads or writes this variable concurrently.
        unsafe { std::env::set_var(DATA_DIR_ENV, tmp.path()) };
        assert_eq!(data_dir(), tmp.path());
        assert_eq!(Storage::default_location().dir(), tmp.path());
        unsafe { std::env::remove_var(DATA_DIR_ENV) };
        let d = data_dir();
        assert_eq!(d.file_name().unwrap(), APP_DIR_NAME);
    }
}
