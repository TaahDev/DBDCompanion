//! [`Model`]: statistics + undo history. Plain data, no locking, no notifications –
//! the thread-safe wrapper with subscriptions is [`crate::store::Store`].

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::action::StatsAction;
use crate::duel::DuelModel;
use crate::killer::KillerModel;
use crate::randomizer::RandomizerModel;
use crate::stats::{StatsState, reduce};

/// Maximum number of undo steps that are kept (and persisted).
pub const HISTORY_LIMIT: usize = 200;

/// One undoable step: which action it was and the complete state *before* it.
///
/// Storing the whole previous state (two tiny structs) instead of a delta makes undo
/// trivially correct – including the personal best, which a delta could not restore.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub action: StatsAction,
    pub before: StatsState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    stats: StatsState,
    history: VecDeque<HistoryEntry>,
    limit: usize,
    /// Killer streak overlay: per-killer counters, selection and its own undo history.
    killer: KillerModel,
    /// 1v1 timer: saved times, series score and the timer itself.
    duel: DuelModel,
    /// Killer randomizer: the reel and its spin (not persisted).
    randomizer: RandomizerModel,
}

impl Default for Model {
    fn default() -> Self {
        Self::new()
    }
}

impl Model {
    pub fn new() -> Self {
        Self::with_limit(HISTORY_LIMIT)
    }

    /// Model with a custom history limit (tests); `limit` is at least 1.
    pub fn with_limit(limit: usize) -> Self {
        Self {
            stats: StatsState::default(),
            history: VecDeque::new(),
            limit: limit.max(1),
            killer: KillerModel::new(),
            duel: DuelModel::new(),
            randomizer: RandomizerModel::new(),
        }
    }

    /// Restores a persisted model. Repairs impossible counter values and cuts the history
    /// to the limit (oldest entries are dropped).
    pub fn from_parts(mut stats: StatsState, history: Vec<HistoryEntry>) -> Self {
        stats.sanitize();
        let mut m = Self {
            stats,
            history: history.into(),
            limit: HISTORY_LIMIT,
            killer: KillerModel::new(),
            duel: DuelModel::new(),
            randomizer: RandomizerModel::new(),
        };
        m.trim();
        m
    }

    /// Same model with the given killer state (used when loading `stats.json`).
    pub fn with_killer(mut self, killer: KillerModel) -> Self {
        self.killer = killer;
        self
    }

    /// Same model with the given 1v1 timer state (used when loading `stats.json`).
    pub fn with_duel(mut self, duel: DuelModel) -> Self {
        self.duel = duel;
        self
    }

    pub fn stats(&self) -> &StatsState {
        &self.stats
    }

    pub fn killer(&self) -> &KillerModel {
        &self.killer
    }

    pub(crate) fn killer_mut(&mut self) -> &mut KillerModel {
        &mut self.killer
    }

    pub fn duel(&self) -> &DuelModel {
        &self.duel
    }

    pub(crate) fn duel_mut(&mut self) -> &mut DuelModel {
        &mut self.duel
    }

    pub fn randomizer(&self) -> &RandomizerModel {
        &self.randomizer
    }

    pub(crate) fn randomizer_mut(&mut self) -> &mut RandomizerModel {
        &mut self.randomizer
    }

    /// Replaces the counters by hand-edited ones (sanitized). The edit is one undo step; the
    /// killer state is not touched. `false` (and no undo step) if nothing changed.
    pub(crate) fn edit_stats(&mut self, mut stats: StatsState) -> bool {
        stats.sanitize();
        if stats == self.stats {
            return false;
        }
        self.history.push_back(HistoryEntry { action: StatsAction::Edit, before: self.stats });
        self.stats = stats;
        self.trim();
        true
    }

    /// Undo history, oldest first.
    pub fn history(&self) -> impl ExactSizeIterator<Item = &HistoryEntry> {
        self.history.iter()
    }

    pub fn history_len(&self) -> usize {
        self.history.len()
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    /// The action that [`Model::undo`] would take back (for a tooltip "Undo: Escape").
    pub fn last_action(&self) -> Option<StatsAction> {
        self.history.back().map(|e| e.action)
    }

    /// Applies a stats action. Returns `false` (and records nothing) if it changed nothing,
    /// e.g. `StreakMinus` at 0 or `ResetSession` on an empty session – such no-ops must not
    /// eat undo steps.
    pub fn apply(&mut self, action: StatsAction) -> bool {
        let next = reduce(&self.stats, action);
        if next == self.stats {
            return false;
        }
        self.history.push_back(HistoryEntry { action, before: self.stats });
        self.stats = next;
        self.trim();
        true
    }

    /// Takes back the last action completely (counters, pb, session). `None` if the history
    /// is empty. There is no redo.
    pub fn undo(&mut self) -> Option<StatsAction> {
        let entry = self.history.pop_back()?;
        self.stats = entry.before;
        Some(entry.action)
    }

    fn trim(&mut self) {
        while self.history.len() > self.limit {
            self.history.pop_front();
        }
    }

    pub(crate) fn history_vec(&self) -> Vec<HistoryEntry> {
        self.history.iter().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::Stats;

    fn escapes(m: &mut Model, n: usize) {
        for _ in 0..n {
            assert!(m.apply(StatsAction::Escape));
        }
    }

    #[test]
    fn undo_on_empty_history_is_a_noop() {
        let mut m = Model::new();
        assert!(!m.can_undo());
        assert_eq!(m.undo(), None);
        assert_eq!(*m.stats(), StatsState::default());
    }

    #[test]
    fn undo_restores_personal_best() {
        let mut m = Model::new();
        escapes(&mut m, 3);
        assert_eq!(m.stats().lifetime.pb, 3);
        m.apply(StatsAction::Death);
        escapes(&mut m, 1);
        // this escape does not set a pb; the next ones do
        escapes(&mut m, 3);
        assert_eq!(m.stats().lifetime.pb, 4);
        assert_eq!(m.undo(), Some(StatsAction::Escape));
        assert_eq!(m.stats().lifetime.pb, 3, "undo of the escape that set the pb must restore the old pb");
        assert_eq!(m.stats().lifetime.current, 3);
    }

    #[test]
    fn undo_of_death_restores_the_streak() {
        let mut m = Model::new();
        escapes(&mut m, 4);
        m.apply(StatsAction::Death);
        assert_eq!(m.stats().lifetime.current, 0);
        m.undo();
        assert_eq!(m.stats().lifetime, Stats { current: 4, pb: 4, total: 4, escapes: 4 });
    }

    #[test]
    fn multiple_undos_walk_back_to_the_start() {
        let mut m = Model::new();
        let mut states = vec![*m.stats()];
        for a in [
            StatsAction::Escape,
            StatsAction::Escape,
            StatsAction::Death,
            StatsAction::StreakPlus,
            StatsAction::Escape,
            StatsAction::ResetSession,
            StatsAction::Death,
        ] {
            assert!(m.apply(a));
            states.push(*m.stats());
        }
        while states.len() > 1 {
            states.pop();
            assert!(m.undo().is_some());
            assert_eq!(m.stats(), states.last().unwrap());
        }
        assert_eq!(m.undo(), None);
        assert_eq!(*m.stats(), StatsState::default());
    }

    #[test]
    fn session_reset_is_undoable_and_leaves_lifetime() {
        let mut m = Model::new();
        escapes(&mut m, 2);
        m.apply(StatsAction::ResetSession);
        assert_eq!(m.stats().session, Stats::default());
        assert_eq!(m.stats().lifetime.total, 2);
        assert_eq!(m.undo(), Some(StatsAction::ResetSession));
        assert_eq!(m.stats().session.total, 2);
    }

    #[test]
    fn noops_do_not_consume_history() {
        let mut m = Model::new();
        assert!(!m.apply(StatsAction::StreakMinus));
        assert!(!m.apply(StatsAction::ResetSession));
        assert_eq!(m.history_len(), 0);
        escapes(&mut m, 1);
        assert_eq!(m.history_len(), 1);
    }

    #[test]
    fn history_is_bounded_and_drops_the_oldest() {
        let mut m = Model::with_limit(3);
        escapes(&mut m, 5);
        assert_eq!(m.history_len(), 3);
        // three undos possible, then stop at the state before the 3rd-last action
        assert!(m.undo().is_some());
        assert!(m.undo().is_some());
        assert!(m.undo().is_some());
        assert_eq!(m.undo(), None);
        assert_eq!(m.stats().lifetime.total, 2);
    }

    #[test]
    fn default_limit_is_200() {
        let mut m = Model::new();
        escapes(&mut m, 250);
        assert_eq!(m.history_len(), HISTORY_LIMIT);
        assert_eq!(HISTORY_LIMIT, 200);
    }

    #[test]
    fn from_parts_repairs_and_trims() {
        let broken = StatsState {
            lifetime: Stats { current: 5, pb: 1, total: 2, escapes: 9 },
            ..Default::default()
        };
        let entry = HistoryEntry { action: StatsAction::Escape, before: StatsState::default() };
        let m = Model::from_parts(broken, vec![entry; HISTORY_LIMIT + 50]);
        assert_eq!(m.stats().lifetime, Stats { current: 5, pb: 5, total: 2, escapes: 2 });
        assert_eq!(m.history_len(), HISTORY_LIMIT);
    }

    #[test]
    fn edit_stats_is_one_undo_step_and_keeps_the_killer_state() {
        let mut m = Model::new();
        m.apply(StatsAction::Escape);
        m.killer_mut().record(4);
        let edited = StatsState { lifetime: Stats { current: 1, pb: 1, total: 5, escapes: 9 }, ..Default::default() };
        assert!(m.edit_stats(edited));
        assert_eq!(m.stats().lifetime.escapes, 5, "repaired");
        assert_eq!(m.history_len(), 2);
        assert_eq!(m.last_action(), Some(StatsAction::Edit));
        assert_eq!(m.killer().selected_stats().four_k, 1);
        assert!(m.killer().can_undo());
        assert!(!m.edit_stats(*m.stats()), "same numbers: no undo step");
        assert_eq!(m.history_len(), 2);
        assert_eq!(m.undo(), Some(StatsAction::Edit));
        assert_eq!(m.stats().lifetime, Stats { current: 1, pb: 1, total: 1, escapes: 1 });
    }

    #[test]
    fn last_action_reports_what_undo_would_revert() {
        let mut m = Model::new();
        assert_eq!(m.last_action(), None);
        m.apply(StatsAction::Escape);
        m.apply(StatsAction::Death);
        assert_eq!(m.last_action(), Some(StatsAction::Death));
        m.undo();
        assert_eq!(m.last_action(), Some(StatsAction::Escape));
    }
}
