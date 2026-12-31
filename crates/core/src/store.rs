//! [`Store`]: the single shared application state (statistics + undo history + settings).
//!
//! * `Clone` is cheap (an `Arc`), `Send + Sync`: hand one clone to the GPUI app, the hotkey
//!   forwarder, the HTTP action callback …
//! * Every change goes through [`Store::apply`] (an [`Action`]) or
//!   [`Store::update_settings`] / [`Store::edit_stats`]. Each real change bumps a
//!   monotonically increasing `version`, marks the affected files dirty and notifies the
//!   subscribers.
//! * **Subscribers** ([`Store::subscribe`]) are called synchronously on the thread that made
//!   the change, *after* the internal lock was released, with an immutable [`Snapshot`].
//!   They may read the store (`snapshot()`) but should stay short: forward into a channel
//!   (`async_channel`, `watch`) instead of doing work. Because notification happens outside
//!   the lock, two threads changing the store at the same time can deliver snapshots in
//!   swapped order – compare [`Snapshot::version`] and ignore older ones (the provided
//!   `watch::overlay_watch` adapter does).
//!
//! # Wiring (for the GPUI app)
//!
//! ```ignore
//! // startup
//! let storage = Storage::default_location();
//! let (store, issues) = storage.load_store();            // never fails; issues -> show a hint
//! // hotkey / button / HTTP API: all the same call
//! store.apply(Action::Escape);
//! // OBS server (feature `tokio-watch`)
//! let (rx, _sub) = dbd_core::watch::overlay_watch(&store);
//! let server = BackgroundServer::start(cfg, rx, handler)?;   // keep `_sub` alive!
//! // GPUI: store.subscribe(move |snap, change| tx.try_send((snap.clone(), change)).ok());
//! //       cx.spawn(async move { while let Ok((snap, change)) = rx.recv().await { ... } })
//! // persistence (debounce ~500 ms after a change, plus once on exit)
//! storage.flush(&store)?;
//! ```

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use crate::action::{Action, ActionClass, SettingToggle, StatsAction};
use crate::duel::{Clock, DuelModel, DuelSnapshot};
use crate::killer::{KillerSnapshot, KillerStats};
use crate::model::Model;
use crate::persist::StatsFile;
use crate::randomizer::{RandomizerSnapshot, Rng};
use crate::settings::Settings;
use crate::stats::StatsState;
use crate::view::{AppView, DuelOverlayView, KillerOverlayView, OverlayView, RandomizerOverlayView};

/// What a call changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// Statistics or undo history changed.
    pub stats: bool,
    /// Settings changed (including the lock/visible toggles).
    pub settings: bool,
}

impl Change {
    pub const NONE: Change = Change { stats: false, settings: false };

    /// `true` if nothing changed (e.g. `Undo` with empty history, `StreakMinus` at 0).
    pub fn is_none(self) -> bool {
        !self.stats && !self.settings
    }
}

/// Which files need to be written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dirty {
    pub settings: bool,
    pub stats: bool,
}

impl Dirty {
    pub fn any(self) -> bool {
        self.settings || self.stats
    }
}

/// Immutable copy of the state at one version.
#[derive(Clone, Debug)]
pub struct Snapshot {
    /// Increases with every change; starts at 0 for a freshly created store.
    pub version: u64,
    pub stats: StatsState,
    pub settings: Arc<Settings>,
    /// `true` if `Action::Undo` would do something.
    pub can_undo: bool,
    /// The action `Undo` would take back.
    pub last_action: Option<StatsAction>,
    /// Killer streak overlay: selected killer, counters per killer, killer undo.
    pub killer: KillerSnapshot,
    /// 1v1 timer: the timer, the saved times and the series score.
    pub duel: DuelSnapshot,
    /// Killer randomizer: the cards and the spin.
    pub randomizer: RandomizerSnapshot,
}

impl Snapshot {
    /// The data for the OBS page / on-screen overlay according to the overlay settings.
    pub fn overlay_view(&self) -> OverlayView {
        OverlayView::new(&self.stats, &self.settings.overlay)
    }

    /// The data of the killer streak overlay (selected killer + its look).
    pub fn killer_view(&self) -> KillerOverlayView {
        KillerOverlayView::new(&self.killer, &self.settings.killer_overlay)
    }

    /// The data of the 1v1 timer overlay (player names, timer, saved times + its look).
    pub fn duel_view(&self) -> DuelOverlayView {
        DuelOverlayView::new(&self.duel, &self.settings.duel_overlay)
    }

    /// The data of the killer randomizer overlay (cards, spin + its look).
    pub fn randomizer_view(&self) -> RandomizerOverlayView {
        RandomizerOverlayView::new(&self.randomizer, &self.settings.randomizer_overlay)
    }

    /// What the OBS server pushes: all views in one message.
    pub fn app_view(&self) -> AppView {
        AppView {
            streak: self.overlay_view(),
            killer: self.killer_view(),
            duel: self.duel_view(),
            randomizer: self.randomizer_view(),
        }
    }
}

type Listener = Arc<dyn Fn(&Snapshot, Change) + Send + Sync>;

struct State {
    model: Model,
    settings: Arc<Settings>,
    version: u64,
    dirty: Dirty,
}

impl State {
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            version: self.version,
            stats: *self.model.stats(),
            settings: self.settings.clone(),
            can_undo: self.model.can_undo(),
            last_action: self.model.last_action(),
            killer: self.model.killer().snapshot(),
            duel: self.model.duel().snapshot(),
            randomizer: self.model.randomizer().clone(),
        }
    }

    /// Bumps the version and dirty flags for a real change.
    fn committed(&mut self, change: Change) -> Snapshot {
        self.version += 1;
        self.dirty.stats |= change.stats;
        self.dirty.settings |= change.settings;
        self.snapshot()
    }
}

struct Inner {
    state: Mutex<State>,
    listeners: Mutex<Vec<(u64, Listener)>>,
    next_listener: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panicking subscriber must not brick the app; the data itself is always consistent.
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Shared application state, see the module documentation.
#[derive(Clone)]
pub struct Store {
    inner: Arc<Inner>,
}

impl Default for Store {
    fn default() -> Self {
        Self::new(Settings::default(), Model::new())
    }
}

impl Store {
    pub fn new(mut settings: Settings, model: Model) -> Self {
        settings.sanitize();
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(State {
                    model,
                    settings: Arc::new(settings),
                    version: 0,
                    dirty: Dirty::default(),
                }),
                listeners: Mutex::new(Vec::new()),
                next_listener: AtomicU64::new(1),
            }),
        }
    }

    /// Current state.
    pub fn snapshot(&self) -> Snapshot {
        lock(&self.inner.state).snapshot()
    }

    pub fn settings(&self) -> Arc<Settings> {
        lock(&self.inner.state).settings.clone()
    }

    pub fn stats(&self) -> StatsState {
        *lock(&self.inner.state).model.stats()
    }

    /// Applies an action (button, hotkey, HTTP API). Returns what changed; a no-op action
    /// (undo with empty history, streak −1 at 0, …) returns [`Change::NONE`] and notifies
    /// nobody.
    ///
    /// * stats actions and `Undo` change the statistics,
    /// * `ToggleOverlayLock` / `ToggleOverlayVisible` flip `settings.overlay.locked` /
    ///   `.visible` and are **not** part of the undo history.
    pub fn apply(&self, action: Action) -> Change {
        let committed = {
            let mut st = lock(&self.inner.state);
            let change = match action.class() {
                ActionClass::Stats(a) => Change { stats: st.model.apply(a), settings: false },
                ActionClass::Undo => Change { stats: st.model.undo().is_some(), settings: false },
                ActionClass::KillerMatch(kills) => {
                    Change { stats: st.model.killer_mut().record(kills), settings: false }
                }
                ActionClass::KillerUndo => {
                    Change { stats: st.model.killer_mut().undo().is_some(), settings: false }
                }
                ActionClass::Duel(a) => {
                    Change { stats: st.model.duel_mut().apply(a, Clock::now()), settings: false }
                }
                ActionClass::RandomizerSpin => {
                    let pool = st.settings.randomizer_overlay.enabled_killers();
                    let spun = st.model.randomizer_mut().spin(Clock::now(), &pool, &mut Rng::from_entropy());
                    Change { stats: spun, settings: false }
                }
                ActionClass::Setting(t) => {
                    let mut s = (*st.settings).clone();
                    match t {
                        SettingToggle::OverlayLock => s.overlay.locked = !s.overlay.locked,
                        SettingToggle::OverlayVisible => s.overlay.visible = !s.overlay.visible,
                        SettingToggle::KillerOverlayLock => {
                            s.killer_overlay.locked = !s.killer_overlay.locked;
                        }
                        SettingToggle::KillerOverlayVisible => {
                            s.killer_overlay.visible = !s.killer_overlay.visible;
                        }
                        SettingToggle::DuelOverlayLock => s.duel_overlay.locked = !s.duel_overlay.locked,
                        SettingToggle::DuelOverlayVisible => s.duel_overlay.visible = !s.duel_overlay.visible,
                        SettingToggle::RandomizerOverlayLock => {
                            s.randomizer_overlay.locked = !s.randomizer_overlay.locked;
                        }
                        SettingToggle::RandomizerOverlayVisible => {
                            s.randomizer_overlay.visible = !s.randomizer_overlay.visible;
                        }
                    }
                    st.settings = Arc::new(s);
                    Change { stats: false, settings: true }
                }
            };
            if change.is_none() { None } else { Some((st.committed(change), change)) }
        };
        match committed {
            Some((snap, change)) => {
                self.notify(&snap, change);
                change
            }
            None => Change::NONE,
        }
    }

    /// Selects the killer whose counters the killer overlay shows (`slug`, see
    /// `killers::KILLERS`). Not part of the undo history. An unknown slug or the killer that is
    /// already selected changes nothing.
    pub fn select_killer(&self, slug: &str) -> Change {
        let committed = {
            let mut st = lock(&self.inner.state);
            if st.model.killer_mut().select(slug) {
                let change = Change { stats: true, settings: false };
                Some((st.committed(change), change))
            } else {
                None
            }
        };
        match committed {
            Some((snap, change)) => {
                self.notify(&snap, change);
                change
            }
            None => Change::NONE,
        }
    }

    /// Takes back the saved 1v1 time of `player` (0 or 1); that player is the survivor again.
    pub fn duel_clear_time(&self, player: usize) -> Change {
        self.edit_duel(|d| d.clear_time(player))
    }

    /// Makes `player` (0 or 1) the survivor of the 1v1 timer.
    pub fn duel_set_survivor(&self, player: usize) -> Change {
        self.edit_duel(|d| d.set_survivor(player))
    }

    /// 1v1 series score and match history back to 0 (the current match stays).
    pub fn duel_reset_scores(&self) -> Change {
        self.edit_duel(DuelModel::reset_scores)
    }

    fn edit_duel(&self, f: impl FnOnce(&mut DuelModel) -> bool) -> Change {
        let committed = {
            let mut st = lock(&self.inner.state);
            if f(st.model.duel_mut()) {
                let change = Change { stats: true, settings: false };
                Some((st.committed(change), change))
            } else {
                None
            }
        };
        match committed {
            Some((snap, change)) => {
                self.notify(&snap, change);
                change
            }
            None => Change::NONE,
        }
    }

    /// Changes settings. The result is sanitized (`Settings::sanitize`); if nothing differs
    /// afterwards, nothing happens.
    pub fn update_settings(&self, f: impl FnOnce(&mut Settings)) -> Change {
        let committed = {
            let mut st = lock(&self.inner.state);
            let mut next = (*st.settings).clone();
            f(&mut next);
            next.sanitize();
            if next == *st.settings {
                None
            } else {
                st.settings = Arc::new(next);
                let change = Change { stats: false, settings: true };
                Some((st.committed(change), change))
            }
        };
        match committed {
            Some((snap, change)) => {
                self.notify(&snap, change);
                change
            }
            None => Change::NONE,
        }
    }

    /// Manual edit of the counters (typed into the app). The values are sanitized
    /// (`pb >= current`, `escapes <= total`). The edit is one step of the undo history
    /// ([`StatsAction::Edit`]); the same numbers again change nothing.
    pub fn edit_stats(&self, f: impl FnOnce(&mut StatsState)) -> Change {
        let committed = {
            let mut st = lock(&self.inner.state);
            let mut next = *st.model.stats();
            f(&mut next);
            next.sanitize();
            if next == *st.model.stats() {
                None
            } else {
                st.model.edit_stats(next);
                let change = Change { stats: true, settings: false };
                Some((st.committed(change), change))
            }
        };
        match committed {
            Some((snap, change)) => {
                self.notify(&snap, change);
                change
            }
            None => Change::NONE,
        }
    }

    /// Manual edit of the counters of the **selected killer**. Sanitized like
    /// `KillerStats::sanitize`, one step of the killer undo history.
    pub fn edit_killer_stats(&self, f: impl FnOnce(&mut KillerStats)) -> Change {
        let committed = {
            let mut st = lock(&self.inner.state);
            let mut next = st.model.killer().selected_stats();
            f(&mut next);
            if st.model.killer_mut().edit_selected(next) {
                let change = Change { stats: true, settings: false };
                Some((st.committed(change), change))
            } else {
                None
            }
        };
        match committed {
            Some((snap, change)) => {
                self.notify(&snap, change);
                change
            }
            None => Change::NONE,
        }
    }

    /// Registers a callback for every change, see the module documentation for the threading
    /// rules. Dropping the returned [`Subscription`] unsubscribes; [`Subscription::detach`]
    /// keeps the callback for the lifetime of the store.
    ///
    /// Do not capture a `Store` clone in the callback and keep the subscription inside that
    /// same store's lifetime without `detach`/drop discipline – that is a reference cycle.
    pub fn subscribe(&self, f: impl Fn(&Snapshot, Change) + Send + Sync + 'static) -> Subscription {
        let id = self.inner.next_listener.fetch_add(1, Ordering::Relaxed);
        lock(&self.inner.listeners).push((id, Arc::new(f)));
        Subscription { inner: Arc::downgrade(&self.inner), id }
    }

    /// Which files must be written (non-destructive).
    pub fn dirty(&self) -> Dirty {
        lock(&self.inner.state).dirty
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty().any()
    }

    /// Returns the dirty flags and clears them (used by `Storage::flush`). If writing fails,
    /// give them back with [`Store::mark_dirty`].
    pub fn take_dirty(&self) -> Dirty {
        std::mem::take(&mut lock(&self.inner.state).dirty)
    }

    pub fn mark_dirty(&self, d: Dirty) {
        let mut st = lock(&self.inner.state);
        st.dirty.settings |= d.settings;
        st.dirty.stats |= d.stats;
    }

    /// Consistent copy of everything that is persisted.
    pub(crate) fn persistent_state(&self) -> (Settings, StatsFile) {
        let st = lock(&self.inner.state);
        ((*st.settings).clone(), StatsFile::from_model(&st.model))
    }

    fn notify(&self, snap: &Snapshot, change: Change) {
        let listeners: Vec<Listener> = lock(&self.inner.listeners).iter().map(|(_, l)| l.clone()).collect();
        for l in listeners {
            l(snap, change);
        }
    }
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let st = lock(&self.inner.state);
        f.debug_struct("Store")
            .field("version", &st.version)
            .field("stats", st.model.stats())
            .field("dirty", &st.dirty)
            .finish_non_exhaustive()
    }
}

/// Handle of a registered callback; unsubscribes on drop.
#[must_use = "dropping a Subscription unsubscribes the callback; use detach() to keep it forever"]
pub struct Subscription {
    inner: Weak<Inner>,
    id: u64,
}

impl Subscription {
    /// Keeps the callback registered until the store is dropped.
    pub fn detach(mut self) {
        self.inner = Weak::new();
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.upgrade() {
            lock(&inner.listeners).retain(|(id, _)| *id != self.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::Stats;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn apply_changes_state_and_reports_it() {
        let s = Store::default();
        assert_eq!(s.apply(Action::Escape), Change { stats: true, settings: false });
        assert_eq!(s.apply(Action::Escape), Change { stats: true, settings: false });
        assert_eq!(s.stats().lifetime, Stats { current: 2, pb: 2, total: 2, escapes: 2 });
        let snap = s.snapshot();
        assert_eq!(snap.version, 2);
        assert!(snap.can_undo);
        assert_eq!(snap.last_action, Some(StatsAction::Escape));
    }

    #[test]
    fn noop_actions_do_not_notify_or_bump_version() {
        let s = Store::default();
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        s.subscribe(move |_, _| {
            c.fetch_add(1, Ordering::SeqCst);
        })
        .detach();
        assert!(s.apply(Action::Undo).is_none());
        assert!(s.apply(Action::StreakMinus).is_none());
        assert!(s.apply(Action::ResetSession).is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(s.snapshot().version, 0);
        assert!(!s.is_dirty());
    }

    #[test]
    fn toggles_change_settings_only_and_are_not_undoable() {
        let s = Store::default();
        s.apply(Action::Escape);
        assert!(s.settings().overlay.locked);
        let c = s.apply(Action::ToggleOverlayLock);
        assert_eq!(c, Change { stats: false, settings: true });
        assert!(!s.settings().overlay.locked);
        s.apply(Action::ToggleOverlayVisible);
        assert!(!s.settings().overlay.visible);
        // undo still reverts the escape, not the toggles
        assert!(s.apply(Action::Undo).stats);
        assert_eq!(s.stats().lifetime.total, 0);
        assert!(!s.settings().overlay.locked);
        s.apply(Action::ToggleOverlayLock);
        assert!(s.settings().overlay.locked);
    }

    #[test]
    fn undo_roundtrip_through_the_store() {
        let s = Store::default();
        for a in [Action::Escape, Action::Escape, Action::Death] {
            s.apply(a);
        }
        s.apply(Action::Undo);
        assert_eq!(s.stats().lifetime.current, 2);
        s.apply(Action::Undo);
        s.apply(Action::Undo);
        assert_eq!(s.stats(), StatsState::default());
        assert!(!s.snapshot().can_undo);
    }

    #[test]
    fn subscribers_get_snapshot_and_change() {
        let s = Store::default();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sc = seen.clone();
        let sub = s.subscribe(move |snap, change| sc.lock().unwrap().push((snap.version, snap.stats.lifetime.current, change)));
        s.apply(Action::Escape);
        s.apply(Action::ToggleOverlayLock);
        drop(sub);
        s.apply(Action::Escape); // no longer delivered
        let seen = seen.lock().unwrap();
        assert_eq!(
            *seen,
            vec![
                (1, 1, Change { stats: true, settings: false }),
                (2, 1, Change { stats: false, settings: true })
            ]
        );
    }

    #[test]
    fn subscriber_may_read_and_even_apply_without_deadlock() {
        let s = Store::default();
        let s2 = s.clone();
        let sub = s.subscribe(move |snap, _| {
            let _ = s2.snapshot();
            if snap.version == 1 {
                s2.apply(Action::Death); // re-entrant change
            }
        });
        s.apply(Action::Escape);
        assert_eq!(s.stats().lifetime.total, 2);
        drop(sub); // break the Store -> listener -> Store cycle
    }

    #[test]
    fn dirty_flags_track_what_changed() {
        let s = Store::default();
        assert_eq!(s.dirty(), Dirty::default());
        s.apply(Action::Escape);
        assert_eq!(s.dirty(), Dirty { settings: false, stats: true });
        s.apply(Action::ToggleOverlayLock);
        assert_eq!(s.dirty(), Dirty { settings: true, stats: true });
        assert_eq!(s.take_dirty(), Dirty { settings: true, stats: true });
        assert!(!s.is_dirty());
        s.mark_dirty(Dirty { settings: false, stats: true });
        assert!(s.is_dirty());
    }

    #[test]
    fn update_settings_sanitizes_and_ignores_equal_values() {
        let s = Store::default();
        let c = s.update_settings(|st| st.overlay.scale = 50.0);
        assert!(c.settings);
        assert_eq!(s.settings().overlay.scale, 3.0);
        let v = s.snapshot().version;
        assert!(s.update_settings(|st| st.overlay.scale = 3.0).is_none());
        assert!(s.update_settings(|_| {}).is_none());
        assert_eq!(s.snapshot().version, v);
    }

    #[test]
    fn edit_stats_sanitizes_and_is_undoable() {
        let s = Store::default();
        s.apply(Action::Escape);
        assert!(s.edit_stats(|st| st.lifetime = Stats { current: 5, pb: 1, total: 12, escapes: 11 }).stats);
        assert_eq!(s.stats().lifetime, Stats { current: 5, pb: 5, total: 12, escapes: 11 });
        assert_eq!(s.snapshot().last_action, Some(StatsAction::Edit));
        assert!(s.edit_stats(|st| st.lifetime.total = 12).is_none(), "same numbers: nothing happens");
        assert!(s.apply(Action::Undo).stats);
        assert_eq!(s.stats().lifetime, Stats { current: 1, pb: 1, total: 1, escapes: 1 });
    }

    #[test]
    fn edit_killer_stats_edits_the_selected_killer_and_is_undoable() {
        let s = Store::default();
        s.apply(Action::Killer4K);
        s.select_killer("the-nurse");
        assert!(s.edit_killer_stats(|k| k.total = 3).stats);
        assert_eq!(s.snapshot().killer.stats_of("the-nurse").total, 3);
        assert_eq!(s.snapshot().killer.stats_of("the-trapper").total, 1, "the other killer is untouched");
        assert!(s.snapshot().killer.last_manual);
        assert!(s.edit_killer_stats(|k| k.total = 3).is_none());
        assert!(s.apply(Action::KillerUndo).stats);
        assert_eq!(s.snapshot().killer.stats_of("the-nurse").total, 0);
        assert_eq!(s.snapshot().killer.stats_of("the-trapper").total, 1);
    }

    #[test]
    fn killer_actions_record_on_the_selected_killer_and_undo() {
        let s = Store::default();
        assert_eq!(s.apply(Action::Killer4K), Change { stats: true, settings: false });
        s.apply(Action::Killer4K);
        s.apply(Action::Killer2K);
        s.apply(Action::Killer4K);
        let snap = s.snapshot();
        let st = snap.killer.selected_stats();
        assert_eq!((st.current, st.pb, st.total, st.kills), (1, 2, 4, 14));
        assert!(snap.killer.can_undo);
        assert_eq!(snap.killer.last, Some(("the-trapper".to_string(), 4)));
        assert!(!snap.can_undo, "the streak overlay has its own history");
        assert!(s.apply(Action::KillerUndo).stats);
        assert_eq!(s.snapshot().killer.selected_stats().current, 0);
        for _ in 0..3 {
            s.apply(Action::KillerUndo);
        }
        assert!(s.apply(Action::KillerUndo).is_none(), "nothing left to undo");
        assert_eq!(s.snapshot().killer.selected_stats(), Default::default());
    }

    #[test]
    fn killer_and_streak_do_not_touch_each_other() {
        let s = Store::default();
        s.apply(Action::Escape);
        s.apply(Action::Killer4K);
        assert_eq!(s.stats().lifetime.total, 1);
        s.apply(Action::Undo);
        assert_eq!(s.stats().lifetime.total, 0);
        assert_eq!(s.snapshot().killer.selected_stats().total, 1, "the streak undo leaves killers alone");
        s.edit_stats(|st| st.lifetime.total = 7);
        assert_eq!(s.snapshot().killer.selected_stats().total, 1, "editing the streak numbers too");
        assert!(s.snapshot().killer.can_undo);
    }

    #[test]
    fn select_killer_changes_the_view_and_is_not_undoable() {
        let s = Store::default();
        s.apply(Action::Killer4K);
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        s.subscribe(move |_, _| {
            c.fetch_add(1, Ordering::SeqCst);
        })
        .detach();
        assert_eq!(s.select_killer("the-nurse"), Change { stats: true, settings: false });
        assert!(s.select_killer("the-nurse").is_none(), "already selected");
        assert!(s.select_killer("nobody").is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let v = s.snapshot().killer_view();
        assert_eq!((v.slug.as_str(), v.total), ("the-nurse", 0));
        s.apply(Action::KillerUndo);
        assert_eq!(s.snapshot().killer.stats_of("the-trapper").total, 0, "undo reaches the older killer");
        assert_eq!(s.snapshot().killer.selected, "the-nurse");
        assert!(s.is_dirty());
    }

    #[test]
    fn killer_toggles_flip_only_their_own_overlay() {
        let s = Store::default();
        assert!(s.settings().killer_overlay.locked && !s.settings().killer_overlay.visible);
        assert_eq!(s.apply(Action::ToggleKillerOverlayLock), Change { stats: false, settings: true });
        s.apply(Action::ToggleKillerOverlayVisible);
        let st = s.settings();
        assert!(!st.killer_overlay.locked && st.killer_overlay.visible);
        assert!(st.overlay.locked && st.overlay.visible, "the streak overlay is untouched");
    }

    #[test]
    fn duel_actions_run_the_timer_and_keep_the_other_overlays_alone() {
        let s = Store::default();
        s.apply(Action::Escape);
        assert!(s.apply(Action::DuelStop).is_none(), "nothing runs");
        assert!(s.apply(Action::DuelSave).is_none(), "nothing to save");
        assert_eq!(s.apply(Action::DuelStart), Change { stats: true, settings: false });
        assert!(s.snapshot().duel.is_running());
        assert!(s.apply(Action::DuelStart).is_none(), "already running");
        assert!(s.apply(Action::DuelSave).stats);
        let d = s.snapshot().duel;
        assert!(d.times[0].is_some() && d.times[1].is_none());
        assert_eq!(d.survivor, 1);
        assert_eq!(s.stats().lifetime.total, 1, "the streak overlay is untouched");
        assert!(s.snapshot().can_undo, "the streak undo history is still the streak's own");
    }

    #[test]
    fn duel_edits_through_the_store() {
        let s = Store::default();
        s.apply(Action::DuelStart);
        s.apply(Action::DuelSave);
        assert!(s.duel_set_survivor(0).stats);
        assert!(s.duel_set_survivor(0).is_none());
        assert!(s.duel_clear_time(0).stats);
        assert_eq!(s.snapshot().duel.times, [None, None]);
        assert!(s.duel_clear_time(0).is_none());
        assert!(s.duel_reset_scores().is_none());
        assert!(s.is_dirty());
    }

    #[test]
    fn duel_toggles_flip_only_their_own_overlay() {
        let s = Store::default();
        assert!(s.settings().duel_overlay.locked && !s.settings().duel_overlay.visible);
        assert_eq!(s.apply(Action::ToggleDuelOverlayLock), Change { stats: false, settings: true });
        s.apply(Action::ToggleDuelOverlayVisible);
        let st = s.settings();
        assert!(!st.duel_overlay.locked && st.duel_overlay.visible);
        assert!(st.overlay.locked && st.killer_overlay.locked, "the other overlays are untouched");
    }

    #[test]
    fn randomizer_spins_once_at_a_time() {
        let s = Store::default();
        assert_eq!(s.apply(Action::RandomizerSpin), Change { stats: true, settings: false });
        assert!(s.apply(Action::RandomizerSpin).is_none(), "already spinning");
        let snap = s.snapshot();
        assert!(snap.randomizer.is_spinning(std::time::Instant::now()));
        assert_eq!(snap.killer.selected, "the-trapper", "the killer streak overlay is untouched");
        s.apply(Action::ToggleRandomizerOverlayLock);
        s.apply(Action::ToggleRandomizerOverlayVisible);
        let st = s.settings();
        assert!(!st.randomizer_overlay.locked && st.randomizer_overlay.visible);
        assert!(st.duel_overlay.locked && !st.duel_overlay.visible);
    }

    #[test]
    fn randomizer_spins_only_to_enabled_killers() {
        let s = Store::default();
        s.update_settings(|st| st.randomizer_overlay.set_all_killers(false));
        assert!(s.apply(Action::RandomizerSpin).is_none(), "nothing to draw from");
        s.update_settings(|st| st.randomizer_overlay.toggle_killer("the-nurse"));
        assert!(s.apply(Action::RandomizerSpin).stats);
        let r = s.snapshot().randomizer;
        assert_eq!(r.reel()[r.target()].slug, "the-nurse");
    }

    #[test]
    fn overlay_view_from_snapshot_follows_scope_setting() {
        let s = Store::default();
        s.apply(Action::Escape);
        s.apply(Action::ResetSession);
        assert_eq!(s.snapshot().overlay_view().total, 1);
        s.update_settings(|st| st.overlay.stat_scope = crate::stats::StatScope::Session);
        assert_eq!(s.snapshot().overlay_view().total, 0);
    }

    #[test]
    fn store_is_send_and_sync_and_works_across_threads() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Store>();
        let s = Store::default();
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let s = s.clone();
                std::thread::spawn(move || {
                    for _ in 0..50 {
                        s.apply(Action::Escape);
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(s.stats().lifetime.total, 200);
        assert_eq!(s.snapshot().version, 200);
    }
}
