//! `AppModel`: the one GPUI entity that connects everything.
//!
//! ```text
//!   button / hotkey thread / HTTP API ──► Store::apply ──► Store (dbd-core, thread-safe)
//!                                                │ subscribe (callback on the changing thread)
//!                                                ▼ async_channel
//!                                       AppModel::on_snapshot (GPUI main thread, no polling)
//!                                                │ cx.notify() → main window + overlay re-render
//!                                                ├─ overlay window: click-through / visible / size
//!                                                ├─ hotkeys changed  → re-register
//!                                                ├─ server settings  → restart server
//!                                                └─ debounced flush (500 ms) → config.toml/stats.json
//! ```
//!
//! The model owns the services (OBS server, hotkey manager) and the Win32 handle of the on-screen
//! overlay. [`AppModel::shutdown`] releases them in a defined order.

use std::collections::BTreeMap;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use dbd_core::watch::overlay_watch;
use dbd_core::{
    Action, Change, LoadIssue, ServerSettings, Snapshot, StatScope, Storage, Store, default_hotkey,
};
use gpui_kit::*;
use hotkeys::{HotkeyManager, KeyCombo};
use overlay_win::OverlayWindow;
use server::{ActionResult, BackgroundServer, ServerConfig};

use crate::convert::to_position;
use crate::overlay::{OverlayId, WindowSpec};
use crate::prefs::Prefs;
use crate::tray::{Tray, TrayCommand};
use crate::winutil;
use crate::texts::{combo_error_message, hotkey_error_message, server_error_message};

/// Actions that exist in the core (HTTP API, undo history) but have no button or hotkey in the
/// app: the streak overlay shows a single set of numbers, so there is no session to reset.
pub fn is_hidden_action(action: Action) -> bool {
    action == Action::ResetSession
}

/// Index (see [`OverlayId::index`]) of the overlay whose page is open in the app. Shared with the
/// hotkey and HTTP threads, which must not touch the lock of an overlay that is not on screen.
type ActiveOverlay = Arc<AtomicUsize>;

/// The overlay whose lock this action toggles, if it is a lock toggle.
fn lock_target(action: Action) -> Option<OverlayId> {
    match action {
        Action::ToggleOverlayLock => Some(OverlayId::Streak),
        Action::ToggleKillerOverlayLock => Some(OverlayId::Killer),
        Action::ToggleDuelOverlayLock => Some(OverlayId::Duel),
        Action::ToggleRandomizerOverlayLock => Some(OverlayId::Randomizer),
        _ => None,
    }
}

/// Applies an action that came from outside the window (hotkey, tray, HTTP API). Unlocking
/// only makes sense for the overlay that is on screen, so the lock toggle of any other overlay is
/// ignored: otherwise it would be found unlocked later, when its page is opened.
fn apply_external(store: &Store, active: &ActiveOverlay, action: Action) {
    if let Some(target) = lock_target(action)
        && target.index() != active.load(Ordering::Relaxed)
    {
        log::debug!("action {action} ignored: {target:?} overlay is not the one on screen");
        return;
    }
    store.apply(action);
}

/// Debounce between the last change and writing the files.
const FLUSH_DELAY: Duration = Duration::from_millis(500);
/// Retry delay after a failed write.
const FLUSH_RETRY: Duration = Duration::from_secs(5);
/// Debounce for saving the overlay position while it is dragged.
const POSITION_DELAY: Duration = Duration::from_millis(400);

#[derive(Clone, Debug, PartialEq)]
pub enum ServerState {
    Running {
        /// Port actually bound (differs from `requested` if the port search moved on).
        port: u16,
        requested: u16,
    },
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum HotkeyStatus {
    Unbound,
    Active(KeyCombo),
    Failed { text: String, message: String },
}

/// State of the "press the new key combination" recorder.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub action: Action,
    /// Last rejected attempt (shown below the recorder).
    pub message: Option<String>,
}

pub struct AppModel {
    pub store: Store,
    storage: Storage,
    /// Latest snapshot that was delivered through the channel (older versions are ignored).
    pub snapshot: Snapshot,
    pub issues: Vec<LoadIssue>,
    pub server: ServerState,
    pub hotkey_status: BTreeMap<Action, HotkeyStatus>,
    /// The hotkey service itself could not start.
    pub hotkey_service_error: Option<String>,
    pub recording: Option<Recording>,
    /// Last error while writing config/stats (cleared by the next successful write).
    pub save_error: Option<String>,
    /// Win32 handles of the on-screen overlays, indexed by [`OverlayId::index`] (set once the
    /// window exists).
    pub overlays: [Option<OverlayWindow>; OverlayId::COUNT],
    /// Win32 handle of the main window.
    pub main_hwnd: Option<isize>,
    pub prefs: Prefs,
    /// Autostart entry present (read from the registry at start, toggled in the settings).
    pub autostart: bool,
    pub autostart_error: Option<String>,
    /// `None` if the tray icon could not be created (then closing the window quits the app).
    pub tray: Option<Tray>,
    pub tray_error: Option<String>,

    server_handle: Option<BackgroundServer>,
    server_sub: Option<dbd_core::Subscription>,
    store_sub: Option<dbd_core::Subscription>,
    manager: Option<HotkeyManager<Action>>,
    applied_hotkeys: Option<BTreeMap<Action, String>>,
    applied_server: Option<ServerSettings>,
    last_version: u64,
    flush_gen: u64,
    /// Per overlay: generation counter of the debounced position save, and "dragged, not saved yet".
    pos_gen: [u64; OverlayId::COUNT],
    pos_pending: [bool; OverlayId::COUNT],
    /// The overlay whose page is open in the app: the only one shown on screen.
    active_overlay: OverlayId,
    /// The same as `active_overlay`, readable from the hotkey and HTTP threads.
    active_shared: ActiveOverlay,
}

impl AppModel {
    pub fn new(store: Store, storage: Storage, issues: Vec<LoadIssue>, cx: &mut Context<Self>) -> Self {
        // The overlay shows one set of numbers (the persistent ones). Older configs may still
        // select the session numbers, which can no longer be changed in the UI.
        if store.settings().overlay.stat_scope != StatScope::Lifetime {
            store.update_settings(|s| s.overlay.stat_scope = StatScope::Lifetime);
        }
        let snapshot = store.snapshot();
        let (tx, rx) = async_channel::unbounded::<(Snapshot, Change)>();
        let store_sub = store.subscribe(move |snap, change| {
            let _ = tx.try_send((snap.clone(), change));
        });
        cx.spawn(async move |this, cx| {
            // sleeps until the store changes; no timer
            while let Ok((snap, change)) = rx.recv().await {
                if this.update(cx, |m, cx| m.on_snapshot(snap, change, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        let data_dir = storage.dir().to_path_buf();
        let initial_overlay = crate::ui::initial_overlay();
        let mut model = Self {
            last_version: snapshot.version,
            store,
            storage,
            snapshot,
            issues,
            server: ServerState::Failed("not started".into()),
            hotkey_status: BTreeMap::new(),
            hotkey_service_error: None,
            recording: None,
            save_error: None,
            overlays: [None; OverlayId::COUNT],
            main_hwnd: None,
            prefs: Prefs::load(&data_dir),
            autostart: winutil::autostart_enabled(),
            autostart_error: None,
            tray: None,
            tray_error: None,
            server_handle: None,
            server_sub: None,
            store_sub: Some(store_sub),
            manager: None,
            applied_hotkeys: None,
            applied_server: None,
            flush_gen: 0,
            pos_gen: [0; OverlayId::COUNT],
            pos_pending: [false; OverlayId::COUNT],
            active_overlay: initial_overlay,
            active_shared: Arc::new(AtomicUsize::new(initial_overlay.index())),
        };
        model.start_server();
        model.start_hotkeys(cx);
        model.start_tray(cx);
        model
    }

    pub fn data_dir(&self) -> &std::path::Path {
        self.storage.dir()
    }

    // ---- actions (buttons, shared with hotkeys/HTTP through the store) ---------------------

    pub fn apply(&self, action: Action) {
        log::debug!("action {action} (button)");
        self.store.apply(action);
    }

    // ---- store -> model ------------------------------------------------------------------------

    fn on_snapshot(&mut self, snap: Snapshot, change: Change, cx: &mut Context<Self>) {
        if snap.version <= self.last_version {
            return; // delivered out of order, a newer one was already applied
        }
        self.last_version = snap.version;
        self.snapshot = snap;
        log::debug!("snapshot v{} {change:?}", self.last_version);
        if change.settings {
            if let Some(t) = &self.tray {
                t.set_locked(self.snapshot.settings.overlay.locked);
                t.set_killer_locked(self.snapshot.settings.killer_overlay.locked);
                t.set_duel_locked(self.snapshot.settings.duel_overlay.locked);
                t.set_randomizer_locked(self.snapshot.settings.randomizer_overlay.locked);
            }
            self.apply_settings(cx);
        }
        if change.stats || change.settings {
            self.schedule_flush(FLUSH_DELAY, cx);
        }
        cx.notify();
    }

    /// Brings window, hotkeys and server in line with the current settings.
    fn apply_settings(&mut self, cx: &mut Context<Self>) {
        self.apply_overlay_windows(cx);
        for id in OverlayId::ALL {
            if self.pos_pending[id.index()] && self.window_spec(id).locked {
                // locked right after dragging: do not wait for the debounce
                self.commit_position(id);
            }
        }
        if self.applied_hotkeys.as_ref() != Some(&self.snapshot.settings.hotkeys) && self.recording.is_none() {
            self.sync_hotkeys();
        }
        if self.applied_server.as_ref() != Some(&self.snapshot.settings.server) {
            log::info!("server settings changed, restarting the OBS server");
            self.start_server();
        }
    }

    // ---- on-screen overlays ------------------------------------------------------------------

    /// What the window of an overlay should look like right now: the settings, but hidden unless
    /// it is the overlay selected in the app.
    pub fn window_spec(&self, id: OverlayId) -> WindowSpec {
        WindowSpec::of(id, &self.snapshot.settings).shown_only_if(id == self.active_overlay)
    }

    /// The overlay page that is open in the app changed: show that overlay on screen (if its
    /// "Show overlay" switch is on) and hide the other one.
    pub fn set_active_overlay(&mut self, id: OverlayId, cx: &mut Context<Self>) {
        if self.active_overlay != id {
            self.active_overlay = id;
            self.active_shared.store(id.index(), Ordering::Relaxed);
            self.apply_overlay_windows(cx);
            // the overlay that appears may have skipped frames while it was hidden
            cx.notify();
        }
    }

    /// Applies lock / visibility / size of the settings to the overlay windows.
    ///
    /// Runs in a separate task on purpose: `SetWindowPos`/`ShowWindow` send window messages that
    /// GPUI handles synchronously, and GPUI needs the `App` for that – inside an entity update
    /// (App already borrowed) it would log "RefCell already borrowed" and lose the event. GPUI
    /// itself defers its own `resize` the same way.
    pub fn apply_overlay_windows(&self, cx: &mut Context<Self>) {
        for id in OverlayId::ALL {
            let Some(ow) = self.overlays[id.index()] else { continue };
            let spec = self.window_spec(id);
            cx.spawn(async move |_, _| crate::overlay::apply_settings_to_window(&ow, id, &spec)).detach();
        }
    }

    /// The window of an overlay moved or was resized (called from the overlay view's bounds
    /// observer). While unlocked this is the user dragging: the new position is saved after a
    /// short pause.
    pub fn note_overlay_bounds_changed(&mut self, id: OverlayId, cx: &mut Context<Self>) {
        let i = id.index();
        if self.window_spec(id).locked || self.overlays[i].is_none() {
            return;
        }
        self.pos_pending[i] = true;
        self.pos_gen[i] += 1;
        let generation = self.pos_gen[i];
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(POSITION_DELAY).await;
            let _ = this.update(cx, |m, _| {
                if m.pos_gen[i] == generation && m.pos_pending[i] {
                    m.commit_position(id);
                }
            });
        })
        .detach();
    }

    /// Writes the current window position of an overlay into the settings.
    fn commit_position(&mut self, id: OverlayId) {
        let i = id.index();
        self.pos_pending[i] = false;
        let Some(ow) = self.overlays[i].filter(|w| w.is_valid()) else { return };
        let pos = to_position(&ow.placement());
        log::info!("{id:?} overlay position saved: {},{} on {:?}", pos.x, pos.y, pos.monitor.as_ref().map(|m| &m.name));
        self.store.update_settings(|s| match id {
            OverlayId::Streak => s.overlay.position = Some(pos),
            OverlayId::Killer => s.killer_overlay.position = Some(pos),
            OverlayId::Duel => s.duel_overlay.position = Some(pos),
            OverlayId::Randomizer => s.randomizer_overlay.position = Some(pos),
        });
    }

    /// Selects the killer shown by the killer streak overlay (slug, see `dbd_core::KILLERS`).
    pub fn select_killer(&self, slug: &str) {
        log::debug!("killer {slug} selected");
        self.store.select_killer(slug);
    }

    /// Takes back the saved 1v1 time of a player (0 or 1); that player is the survivor again.
    pub fn duel_clear_time(&self, player: usize) {
        log::debug!("1v1 time of player {player} cleared (button)");
        self.store.duel_clear_time(player);
    }

    /// Makes a player (0 or 1) the survivor of the 1v1 timer.
    pub fn duel_set_survivor(&self, player: usize) {
        log::debug!("1v1 survivor {player} (button)");
        self.store.duel_set_survivor(player);
    }

    /// 1v1 series score and match history back to 0.
    pub fn duel_reset_scores(&self) {
        log::debug!("1v1 scores reset (button)");
        self.store.duel_reset_scores();
    }

    // ---- persistence -------------------------------------------------------------------------

    fn schedule_flush(&mut self, delay: Duration, cx: &mut Context<Self>) {
        self.flush_gen += 1;
        let generation = self.flush_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |m, cx| {
                if m.flush_gen == generation {
                    m.flush_now(cx);
                }
            });
        })
        .detach();
    }

    fn flush_now(&mut self, cx: &mut Context<Self>) {
        if !self.store.is_dirty() {
            return;
        }
        match self.storage.flush(&self.store) {
            Ok(done) => {
                log::debug!("saved {done:?}");
                if self.save_error.take().is_some() {
                    cx.notify();
                }
            }
            Err(e) => {
                log::error!("saving failed: {e}");
                self.save_error = Some(e.to_string());
                self.schedule_flush(FLUSH_RETRY, cx);
                cx.notify();
            }
        }
    }

    // ---- OBS server ---------------------------------------------------------------------------

    /// (Re)starts the server with the current settings. The old server is dropped first so its
    /// port is free again.
    pub fn start_server(&mut self) {
        self.server_handle = None;
        self.server_sub = None;
        let settings = self.snapshot.settings.server.clone();
        let (rx, sub) = overlay_watch(&self.store);
        let store = self.store.clone();
        let active = self.active_shared.clone();
        let handler: server::ActionHandler = Arc::new(move |name: &str| match Action::from_str(name) {
            Ok(action) => {
                log::debug!("action {action} (HTTP API)");
                apply_external(&store, &active, action);
                ActionResult::Accepted
            }
            Err(_) => ActionResult::Unknown,
        });
        let config = ServerConfig { port: settings.port, port_search: 10, token: settings.token.clone() };
        match BackgroundServer::start(config, rx, handler) {
            Ok(srv) => {
                log::info!("OBS server listening on 127.0.0.1:{}", srv.port());
                self.server = ServerState::Running { port: srv.port(), requested: settings.port };
                self.server_handle = Some(srv);
                self.server_sub = Some(sub);
            }
            Err(e) => {
                log::error!("OBS server failed to start: {e}");
                self.server = ServerState::Failed(server_error_message(&e));
            }
        }
        self.applied_server = Some(settings);
    }

    // ---- hotkeys ------------------------------------------------------------------------------

    fn start_hotkeys(&mut self, cx: &mut Context<Self>) {
        match HotkeyManager::<Action>::start() {
            Ok(mgr) => {
                let events = mgr.events();
                let store = self.store.clone();
                let active = self.active_shared.clone();
                cx.spawn(async move |_, _| {
                    // sleeps until a hotkey arrives; ends when the manager is dropped
                    while let Ok(ev) = events.recv().await {
                        log::debug!("action {} (hotkey {})", ev.action, ev.combo);
                        apply_external(&store, &active, ev.action);
                    }
                })
                .detach();
                self.manager = Some(mgr);
                self.sync_hotkeys();
            }
            Err(e) => {
                log::error!("hotkey service failed: {e}");
                self.hotkey_service_error = Some(hotkey_error_message(&e));
            }
        }
    }

    /// Registers exactly the hotkeys of the settings and records the result per action.
    fn sync_hotkeys(&mut self) {
        let settings = self.store.settings();
        let Some(mgr) = &self.manager else { return };
        let _ = mgr.unregister_all();
        let mut status = BTreeMap::new();
        for action in Action::ALL {
            if is_hidden_action(action) {
                continue;
            }
            let st = match settings.hotkey(action) {
                None => HotkeyStatus::Unbound,
                Some(text) => match text.parse::<KeyCombo>() {
                    Err(e) => HotkeyStatus::Failed { text: text.to_string(), message: combo_error_message(&e) },
                    Ok(combo) => match mgr.register(action, combo) {
                        Ok(()) => HotkeyStatus::Active(combo),
                        Err(e) => HotkeyStatus::Failed { text: combo.to_string(), message: hotkey_error_message(&e) },
                    },
                },
            };
            if let HotkeyStatus::Failed { text, message } = &st {
                log::warn!("hotkey {action} = {text}: {message}");
            }
            status.insert(action, st);
        }
        self.hotkey_status = status;
        self.applied_hotkeys = Some(settings.hotkeys.clone());
    }

    /// Number of actions with an active hotkey / with a problem.
    pub fn hotkey_counts(&self) -> (usize, usize) {
        let active = self.hotkey_status.values().filter(|s| matches!(s, HotkeyStatus::Active(_))).count();
        let failed = self.hotkey_status.values().filter(|s| matches!(s, HotkeyStatus::Failed { .. })).count();
        (active, failed)
    }

    /// Starts the recorder for `action`: all global hotkeys are released so the key presses
    /// reach the window instead of triggering actions.
    pub fn begin_recording(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.manager.is_none() {
            return;
        }
        if self.recording.is_none()
            && let Some(mgr) = &self.manager
                && let Err(e) = mgr.suspend() {
                    log::warn!("suspend failed: {e}");
                }
        self.recording = Some(Recording { action, message: None });
        cx.notify();
    }

    /// Ends the recorder (cancel or after a successful capture) and re-registers everything.
    pub fn end_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording.take().is_none() {
            return;
        }
        if let Some(mgr) = &self.manager {
            match mgr.resume() {
                Ok(failed) => {
                    for (a, e) in failed {
                        log::warn!("hotkey {a} could not be re-registered: {e}");
                    }
                }
                Err(e) => log::warn!("resume failed: {e}"),
            }
        }
        self.sync_hotkeys();
        cx.notify();
    }

    /// A key was pressed while recording. Returns `true` if the event was consumed.
    pub fn record_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(rec) = self.recording.clone() else { return false };
        let m = &keystroke.modifiers;
        if keystroke.key == "escape" && !m.control && !m.alt && !m.shift && !m.platform {
            self.end_recording(cx);
            return true;
        }
        let combo = match KeyCombo::from_gpui_keystroke(keystroke) {
            Ok(c) => c,
            Err(e) => {
                self.set_recording_message(Some(combo_error_message(&e)), cx);
                return true;
            }
        };
        // already used by another action of this app?
        let settings = self.store.settings();
        if let Some(other) = Action::ALL.into_iter().find(|a| {
            *a != rec.action && !is_hidden_action(*a) && settings.hotkey(*a).and_then(|t| t.parse::<KeyCombo>().ok()) == Some(combo)
        }) {
            self.set_recording_message(
                Some(format!("{combo} is already assigned to “{}”.", other.display_name())),
                cx,
            );
            return true;
        }
        // probe against other programs (while suspended `register` only probes)
        if let Some(mgr) = &self.manager
            && let Err(e) = mgr.register(rec.action, combo) {
                self.set_recording_message(Some(hotkey_error_message(&e)), cx);
                return true;
            }
        log::info!("hotkey {} = {combo} (recorded)", rec.action);
        self.store.update_settings(|s| s.set_hotkey(rec.action, Some(combo.to_string())));
        // the snapshot arrives asynchronously; end_recording registers from the store state
        self.end_recording(cx);
        true
    }

    fn set_recording_message(&mut self, message: Option<String>, cx: &mut Context<Self>) {
        if let Some(r) = &mut self.recording {
            r.message = message;
        }
        cx.notify();
    }

    pub fn set_hotkey(&mut self, action: Action, combo: Option<String>) {
        self.store.update_settings(|s| s.set_hotkey(action, combo));
    }

    pub fn reset_hotkey(&mut self, action: Action) {
        self.set_hotkey(action, Some(default_hotkey(action).to_string()));
    }

    pub fn reset_all_hotkeys(&mut self) {
        self.store.update_settings(|s| {
            for a in Action::ALL {
                s.set_hotkey(a, Some(default_hotkey(a).to_string()));
            }
        });
    }

    // ---- shutdown -----------------------------------------------------------------------------

    /// Final flush, then hotkeys and server are released. Idempotent.
    pub fn shutdown(&mut self) {
        log::info!("shutting down");
        for id in OverlayId::ALL {
            if self.pos_pending[id.index()] {
                self.commit_position(id);
            }
        }
        match self.storage.flush(&self.store) {
            Ok(d) => log::info!("final save: {d:?}"),
            Err(e) => log::error!("final save failed: {e}"),
        }
        self.tray = None; // removes the icon from the notification area
        self.store_sub = None;
        self.manager = None; // unregisters all hotkeys, joins the thread
        self.server_sub = None;
        self.server_handle = None; // closes WebSockets, frees the port
    }
}

// ---- tray, close behaviour, autostart ---------------------------------------------------------

impl AppModel {
    fn start_tray(&mut self, cx: &mut Context<Self>) {
        let (tx, rx) = async_channel::unbounded::<TrayCommand>();
        let s = &self.snapshot.settings;
        let locked =
            [s.overlay.locked, s.killer_overlay.locked, s.duel_overlay.locked, s.randomizer_overlay.locked];
        match Tray::new(tx, locked) {
            Ok(t) => {
                log::info!("tray icon created");
                self.tray = Some(t);
            }
            Err(e) => {
                log::warn!("tray icon not available: {e}");
                self.tray_error = Some(e);
                return;
            }
        }
        cx.spawn(async move |this, cx| {
            while let Ok(cmd) = rx.recv().await {
                if this.update(cx, |m, cx| m.on_tray_command(cmd, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn on_tray_command(&mut self, cmd: TrayCommand, cx: &mut Context<Self>) {
        log::debug!("tray command {cmd:?}");
        match cmd {
            TrayCommand::ShowWindow => self.show_main_window(),
            TrayCommand::ToggleLock => apply_external(&self.store, &self.active_shared, Action::ToggleOverlayLock),
            TrayCommand::ToggleKillerLock => {
                apply_external(&self.store, &self.active_shared, Action::ToggleKillerOverlayLock)
            }
            TrayCommand::ToggleDuelLock => {
                apply_external(&self.store, &self.active_shared, Action::ToggleDuelOverlayLock)
            }
            TrayCommand::ToggleRandomizerLock => {
                apply_external(&self.store, &self.active_shared, Action::ToggleRandomizerOverlayLock)
            }
            TrayCommand::Quit => self.quit(cx),
        }
    }

    pub fn show_main_window(&self) {
        if let Some(h) = self.main_hwnd {
            winutil::show_window(h);
        }
    }

    /// Quits the app (the final flush etc. happens in the `on_app_quit` hook).
    pub fn quit(&mut self, cx: &mut Context<Self>) {
        cx.defer(|cx| cx.quit());
    }

    /// The close button hides the window instead of quitting.
    pub fn close_to_tray_active(&self) -> bool {
        self.prefs.close_to_tray && self.tray.is_some()
    }

    pub fn set_close_to_tray(&mut self, on: bool, cx: &mut Context<Self>) {
        self.prefs.close_to_tray = on;
        if let Err(e) = self.prefs.save(self.storage.dir()) {
            log::error!("saving the preferences failed: {e}");
            self.save_error = Some(format!("Settings could not be saved: {e}"));
        }
        cx.notify();
    }

    pub fn set_autostart(&mut self, on: bool, cx: &mut Context<Self>) {
        match winutil::set_autostart(on) {
            Ok(()) => {
                log::info!("autostart {}", if on { "enabled" } else { "disabled" });
                self.autostart_error = None;
            }
            Err(e) => {
                log::error!("autostart change failed: {e}");
                self.autostart_error = Some(format!("Autostart could not be changed: {e}"));
            }
        }
        self.autostart = winutil::autostart_enabled();
        cx.notify();
    }
}
