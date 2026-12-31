//! UI-free core of DBDCompanion (package `dbd-core`, library `dbd_core`).
//!
//! No dependency on GPUI, axum, windows or tokio (tokio only with the optional feature
//! `tokio-watch`). Everything is plain data + functions and is unit-tested.
//!
//! | Module | Content |
//! |---|---|
//! | [`app_info`] | `APP_NAME`, `APP_DIR_NAME`, `BIN_NAME` – the one place for the app name |
//! | [`action`] | [`Action`] (+ stable names, German display names, classification) |
//! | [`stats`] | [`Stats`], [`StatsState`] (lifetime + session), pure [`reduce`]r, [`StatScope`] |
//! | [`model`] | [`Model`]: stats + bounded undo history (200 steps) |
//! | [`store`] | [`Store`]: shared, thread-safe state with version counter, dirty flags, `subscribe` |
//! | [`settings`] | [`Settings`] (hotkeys as strings, server, overlay) with serde defaults |
//! | [`killers`], [`killer`] | killer catalog, per-killer streak counters + their own undo history |
//! | [`duel`] | 1v1 timer: [`DuelModel`] (timer, saved times, series score) |
//! | [`randomizer`] | killer randomizer: [`RandomizerModel`] (reel of killer cards, spin) |
//! | [`view`] | [`OverlayView`], [`KillerOverlayView`], [`DuelOverlayView`], [`RandomizerOverlayView`] and [`AppView`]: the JSON pushed to the OBS pages |
//! | [`persist`] | [`Storage`]: atomic, tolerant `config.toml` / `stats.json` |
//! | `watch` (feature `tokio-watch`) | `overlay_watch(&Store)` -> `watch::Receiver<AppView>` |
//!
//! # Rules of the game
//!
//! * `total` = number of **matches** (escapes + deaths). `ER = escapes / total`, whole percent
//!   (half up), 0 % without matches.
//! * Escape: `current+1, total+1, escapes+1, pb=max(pb,current)`. Death: `current=0, total+1`.
//! * Manual streak ±1 only touches `current` (+1 may raise `pb`; −1 stops at 0).
//! * Every stats action is undoable (including PB and session reset); lifetime and session
//!   are tracked in parallel, `ResetSession` only clears the session.
//! * `ToggleOverlayLock` / `ToggleOverlayVisible` change settings only (not undoable).
//! * 1v1 timer: both players play once as survivor, the longer survivor time wins the match;
//!   the timer is started, stopped and saved by hotkey (see [`duel`]).
//! * Killer streak: every killer has its own counters. A 4K extends that killer's streak, any
//!   other result (0K to 3K) ends it. The killer overlay has its own undo (`KillerUndo`).

pub mod action;
pub mod app_info;
pub mod duel;
pub mod killer;
pub mod killers;
pub mod model;
pub mod persist;
pub mod randomizer;
pub mod settings;
pub mod stats;
pub mod store;
pub mod view;
#[cfg(feature = "tokio-watch")]
pub mod watch;

pub use action::{Action, ActionClass, ActionGroup, ParseActionError, SettingToggle, StatsAction};
pub use app_info::{APP_DIR_NAME, APP_NAME, BIN_NAME};
pub use duel::{Clock, DuelAction, DuelModel, DuelSnapshot, MatchRecord, TimerPhase, format_margin, format_time};
pub use killer::{KillerHistoryEntry, KillerModel, KillerSnapshot, KillerStats, MAX_KILLS};
pub use killers::{DEFAULT_KILLER, KILLER_COUNT, KILLERS, Killer, killer_by_slug};
pub use model::{HISTORY_LIMIT, HistoryEntry, Model};
pub use persist::{DuelFile, KillerFile, LoadIssue, LoadIssueKind, Loaded, Storage, StorageError, StatsFile, data_dir};
pub use randomizer::{RandomizerModel, RandomizerSnapshot, SPIN_MS, VISIBLE_CARDS};
pub use settings::{
    DUEL_OVERLAY_BASE_HEIGHT, DUEL_OVERLAY_BASE_WIDTH, DuelOverlaySettings, DuelTiles,
    KILLER_OVERLAY_BASE_HEIGHT, KILLER_OVERLAY_BASE_WIDTH, KillerOverlaySettings, KillerTiles, MonitorHint,
    OVERLAY_BASE_HEIGHT, OVERLAY_BASE_WIDTH, OverlayPosition, OverlaySettings, RANDOMIZER_OVERLAY_BASE_HEIGHT,
    RANDOMIZER_OVERLAY_BASE_WIDTH, RandomizerOverlaySettings, ServerSettings, Settings, VisibleTiles, default_hotkey,
};
pub use stats::{StatScope, Stats, StatsState, reduce};
pub use store::{Change, Dirty, Snapshot, Store, Subscription};
pub use view::{AppView, DuelOverlayView, DuelPlayerView, DuelRole, KillerOverlayView, OverlayView, RandomizerCard, RandomizerOverlayView};
