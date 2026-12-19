//! Killer streak statistics: counters per killer, the selected killer and a bounded undo history.
//!
//! Rules (same as the killer overlay of DBDRanked):
//!
//! * every match is recorded with the number of kills, 0 to 4
//! * a **4K** extends the streak of that killer by one, any other result ends it
//! * every killer has its own counters; a match on another killer neither extends nor breaks the
//!   streak of the first one
//! * `total` is the number of matches, `kills` the sum of all kills (for the average)

use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::killers::{DEFAULT_KILLER, is_killer_slug};

/// Most kills in one match.
pub const MAX_KILLS: u8 = 4;

/// Maximum number of killer undo steps that are kept (and persisted).
pub const KILLER_HISTORY_LIMIT: usize = 200;

/// Counters of one killer.
///
/// * `current` – running streak (4K matches in a row)
/// * `pb` – best streak, always `>= current`
/// * `total` – number of matches
/// * `four_k` – number of 4K matches (`<= total`)
/// * `kills` – sum of the kills of all matches (`<= total * 4`)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KillerStats {
    pub current: u32,
    pub pb: u32,
    pub total: u32,
    pub four_k: u32,
    pub kills: u32,
}

impl KillerStats {
    /// Records one match with `kills` kills (more than 4 counts as 4).
    pub fn record(&mut self, kills: u8) {
        let kills = kills.min(MAX_KILLS);
        self.total = self.total.saturating_add(1);
        self.kills = self.kills.saturating_add(u32::from(kills));
        if kills == MAX_KILLS {
            self.four_k = self.four_k.saturating_add(1);
            self.current = self.current.saturating_add(1);
            self.pb = self.pb.max(self.current);
        } else {
            self.current = 0;
        }
    }

    /// Share of 4K matches in whole percent, rounded half up; 0 matches = 0 %.
    pub fn four_k_percent(&self) -> u32 {
        if self.total == 0 {
            return 0;
        }
        let (n, t) = (u64::from(self.four_k.min(self.total)), u64::from(self.total));
        ((n * 200 + t) / (2 * t)) as u32
    }

    /// Average kills per match in hundredths (3.25 = 325), rounded half up; 0 matches = 0.
    pub fn average_hundredths(&self) -> u32 {
        if self.total == 0 {
            return 0;
        }
        let (k, t) = (u64::from(self.kills), u64::from(self.total));
        ((k * 200 + t) / (2 * t)) as u32
    }

    /// Average kills per match as text: two decimals (`3.25`), one decimal when the second is 0
    /// (`3.2`), `0.0` without matches.
    pub fn average_label(&self) -> String {
        format_hundredths(self.average_hundredths())
    }

    /// Repairs impossible values (hand-edited file).
    pub fn sanitize(&mut self) {
        self.four_k = self.four_k.min(self.total);
        self.kills = self.kills.min(self.total.saturating_mul(u32::from(MAX_KILLS)));
        self.kills = self.kills.max(self.four_k.saturating_mul(u32::from(MAX_KILLS)));
        self.current = self.current.min(self.four_k);
        self.pb = self.pb.max(self.current);
    }
}

/// `325` -> `"3.25"`, `320` -> `"3.2"`, `300` -> `"3.0"`.
pub fn format_hundredths(hundredths: u32) -> String {
    let (whole, frac) = (hundredths / 100, hundredths % 100);
    if frac % 10 == 0 { format!("{whole}.{}", frac / 10) } else { format!("{whole}.{frac:02}") }
}

/// One undoable step: the killer, the kills that were recorded and the complete counters of that
/// killer *before* the step (so undo also restores the best streak).
///
/// A `manual` step is a hand edit of the counters; `kills` means nothing then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KillerHistoryEntry {
    pub killer: String,
    pub kills: u8,
    pub before: KillerStats,
    #[serde(default)]
    pub manual: bool,
}

/// Immutable copy of the killer state at one store version (part of the store `Snapshot`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KillerSnapshot {
    /// Slug of the selected killer.
    pub selected: String,
    /// Counters of every killer that has matches.
    pub stats: BTreeMap<String, KillerStats>,
    /// `true` if `Action::KillerUndo` would do something.
    pub can_undo: bool,
    /// The step `KillerUndo` would take back: killer slug and kills.
    pub last: Option<(String, u8)>,
    /// The step `KillerUndo` would take back is a manual edit of the numbers (`last.1` is void).
    pub last_manual: bool,
}

impl Default for KillerSnapshot {
    fn default() -> Self {
        KillerModel::new().snapshot()
    }
}

impl KillerSnapshot {
    /// Counters of one killer (all zero if it has no matches).
    pub fn stats_of(&self, slug: &str) -> KillerStats {
        self.stats.get(slug).copied().unwrap_or_default()
    }

    /// Counters of the selected killer.
    pub fn selected_stats(&self) -> KillerStats {
        self.stats_of(&self.selected)
    }
}

/// Everything about the killer overlay that is not a setting. Plain data, no locking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KillerModel {
    selected: String,
    stats: BTreeMap<String, KillerStats>,
    history: VecDeque<KillerHistoryEntry>,
    limit: usize,
}

impl Default for KillerModel {
    fn default() -> Self {
        Self::new()
    }
}

impl KillerModel {
    pub fn new() -> Self {
        Self::with_limit(KILLER_HISTORY_LIMIT)
    }

    /// Model with a custom history limit (tests); `limit` is at least 1.
    pub fn with_limit(limit: usize) -> Self {
        Self {
            selected: DEFAULT_KILLER.to_string(),
            stats: BTreeMap::new(),
            history: VecDeque::new(),
            limit: limit.max(1),
        }
    }

    /// Restores a persisted model: unknown killers are dropped, impossible counters repaired, an
    /// unknown selection falls back to the default killer and the history is cut to the limit.
    pub fn from_parts(
        selected: &str,
        mut stats: BTreeMap<String, KillerStats>,
        history: Vec<KillerHistoryEntry>,
    ) -> Self {
        stats.retain(|slug, _| is_killer_slug(slug));
        for s in stats.values_mut() {
            s.sanitize();
        }
        let selected = if is_killer_slug(selected) { selected } else { DEFAULT_KILLER };
        let history: VecDeque<_> = history.into_iter().filter(|e| is_killer_slug(&e.killer)).collect();
        let mut m = Self { selected: selected.to_string(), stats, history, limit: KILLER_HISTORY_LIMIT };
        m.trim();
        m
    }

    /// Slug of the selected killer.
    pub fn selected(&self) -> &str {
        &self.selected
    }

    /// Counters of every killer that has any (killers without matches are not listed).
    pub fn all_stats(&self) -> &BTreeMap<String, KillerStats> {
        &self.stats
    }

    /// Counters of one killer (all zero if it has no matches).
    pub fn stats_of(&self, slug: &str) -> KillerStats {
        self.stats.get(slug).copied().unwrap_or_default()
    }

    /// Counters of the selected killer.
    pub fn selected_stats(&self) -> KillerStats {
        self.stats_of(&self.selected)
    }

    /// Selects a killer. `false` if the slug is unknown or already selected. Not undoable.
    pub fn select(&mut self, slug: &str) -> bool {
        if !is_killer_slug(slug) || self.selected == slug {
            return false;
        }
        self.selected = slug.to_string();
        true
    }

    /// Records one match on the selected killer. Always changes something.
    pub fn record(&mut self, kills: u8) -> bool {
        let before = self.selected_stats();
        let mut next = before;
        next.record(kills);
        self.history.push_back(KillerHistoryEntry {
            killer: self.selected.clone(),
            kills: kills.min(MAX_KILLS),
            before,
            manual: false,
        });
        self.stats.insert(self.selected.clone(), next);
        self.trim();
        true
    }

    /// Replaces the counters of the selected killer by hand-edited ones (sanitized). One undo
    /// step. `false` (and no undo step) if nothing changed.
    pub fn edit_selected(&mut self, mut next: KillerStats) -> bool {
        next.sanitize();
        let before = self.selected_stats();
        if next == before {
            return false;
        }
        self.history.push_back(KillerHistoryEntry { killer: self.selected.clone(), kills: 0, before, manual: true });
        if next == KillerStats::default() {
            self.stats.remove(&self.selected);
        } else {
            self.stats.insert(self.selected.clone(), next);
        }
        self.trim();
        true
    }

    /// Takes back the last match completely (also on a killer that is no longer selected).
    pub fn undo(&mut self) -> Option<KillerHistoryEntry> {
        let entry = self.history.pop_back()?;
        if entry.before == KillerStats::default() {
            self.stats.remove(&entry.killer);
        } else {
            self.stats.insert(entry.killer.clone(), entry.before);
        }
        Some(entry)
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    /// The step [`KillerModel::undo`] would take back (for a tooltip).
    pub fn last(&self) -> Option<&KillerHistoryEntry> {
        self.history.back()
    }

    pub fn history_len(&self) -> usize {
        self.history.len()
    }

    pub fn snapshot(&self) -> KillerSnapshot {
        KillerSnapshot {
            selected: self.selected.clone(),
            stats: self.stats.clone(),
            can_undo: self.can_undo(),
            last: self.last().map(|e| (e.killer.clone(), e.kills)),
            last_manual: self.last().is_some_and(|e| e.manual),
        }
    }

    /// Undo history, oldest first.
    pub(crate) fn history_vec(&self) -> Vec<KillerHistoryEntry> {
        self.history.iter().cloned().collect()
    }

    fn trim(&mut self) {
        while self.history.len() > self.limit {
            self.history.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(current: u32, pb: u32, total: u32, four_k: u32, kills: u32) -> KillerStats {
        KillerStats { current, pb, total, four_k, kills }
    }

    #[test]
    fn only_a_4k_extends_the_streak() {
        let mut st = KillerStats::default();
        st.record(4);
        st.record(4);
        assert_eq!(st, s(2, 2, 2, 2, 8));
        st.record(3);
        assert_eq!(st, s(0, 2, 3, 2, 11));
        st.record(4);
        assert_eq!(st, s(1, 2, 4, 3, 15));
        st.record(0);
        assert_eq!(st.current, 0);
        assert_eq!(st.pb, 2, "the best streak stays");
    }

    #[test]
    fn more_than_four_kills_counts_as_four() {
        let mut st = KillerStats::default();
        st.record(9);
        assert_eq!(st, s(1, 1, 1, 1, 4));
    }

    #[test]
    fn average_formatting_matches_the_web_overlay() {
        assert_eq!(KillerStats::default().average_label(), "0.0");
        assert_eq!(s(0, 0, 4, 0, 13).average_label(), "3.25");
        assert_eq!(s(0, 0, 5, 0, 16).average_label(), "3.2");
        assert_eq!(s(0, 0, 2, 0, 6).average_label(), "3.0");
        assert_eq!(s(0, 0, 3, 0, 8).average_label(), "2.67");
        // 0.285 style halves must round up, not down
        assert_eq!(s(0, 0, 200, 0, 57).average_hundredths(), 29);
        assert_eq!(format_hundredths(5), "0.05");
        assert_eq!(format_hundredths(400), "4.0");
    }

    #[test]
    fn four_k_percent_rounds_half_up() {
        assert_eq!(KillerStats::default().four_k_percent(), 0);
        assert_eq!(s(0, 0, 8, 1, 0).four_k_percent(), 13);
        assert_eq!(s(0, 0, 3, 2, 0).four_k_percent(), 67);
        assert_eq!(s(0, 0, 4, 9, 0).four_k_percent(), 100, "broken data is clamped");
    }

    #[test]
    fn sanitize_repairs_impossible_values() {
        let mut st = s(9, 3, 4, 10, 99);
        st.sanitize();
        assert_eq!(st, s(4, 4, 4, 4, 16));
        let mut st = s(0, 0, 4, 2, 1);
        st.sanitize();
        assert_eq!(st.kills, 8, "two 4K matches are at least eight kills");
    }

    #[test]
    fn killers_have_separate_streaks() {
        let mut m = KillerModel::new();
        m.record(4);
        m.record(4);
        assert!(m.select("the-nurse"));
        m.record(2);
        assert_eq!(m.stats_of("the-trapper"), s(2, 2, 2, 2, 8));
        assert_eq!(m.stats_of("the-nurse"), s(0, 0, 1, 0, 2));
        m.select("the-trapper");
        m.record(4);
        assert_eq!(m.selected_stats().current, 3, "a match on another killer must not break it");
    }

    #[test]
    fn select_ignores_unknown_and_unchanged() {
        let mut m = KillerModel::new();
        assert!(!m.select("the-trapper"), "already selected");
        assert!(!m.select("nobody"));
        assert_eq!(m.selected(), DEFAULT_KILLER);
        assert!(m.select("the-wraith"));
        assert_eq!(m.history_len(), 0, "selecting is not an undo step");
    }

    #[test]
    fn undo_restores_the_killer_it_was_recorded_on() {
        let mut m = KillerModel::new();
        m.record(4);
        m.record(4);
        m.select("the-spirit");
        let last = m.undo().expect("something to undo");
        assert_eq!((last.killer.as_str(), last.kills), ("the-trapper", 4));
        assert_eq!(m.stats_of("the-trapper"), s(1, 1, 1, 1, 4));
        assert_eq!(m.selected(), "the-spirit", "undo does not switch the killer");
        m.undo();
        assert!(m.all_stats().is_empty(), "a killer back at zero is not listed");
        assert_eq!(m.undo(), None);
        assert!(!m.can_undo());
    }

    #[test]
    fn undo_restores_the_best_streak() {
        let mut m = KillerModel::new();
        for _ in 0..3 {
            m.record(4);
        }
        m.record(1);
        m.record(4);
        assert_eq!(m.selected_stats().pb, 3);
        m.undo();
        m.undo();
        assert_eq!(m.selected_stats(), s(3, 3, 3, 3, 12));
    }

    #[test]
    fn history_is_bounded() {
        let mut m = KillerModel::with_limit(3);
        for _ in 0..5 {
            m.record(4);
        }
        assert_eq!(m.history_len(), 3);
        assert_eq!(m.last().map(|e| e.before.total), Some(4));
    }

    #[test]
    fn manual_edit_is_one_undo_step() {
        let mut m = KillerModel::new();
        m.record(4);
        assert!(m.edit_selected(s(7, 3, 2, 9, 99)));
        assert_eq!(m.selected_stats(), s(2, 3, 2, 2, 8), "repaired: 4K and kills fit the matches");
        assert!(m.snapshot().last_manual);
        assert!(!m.edit_selected(m.selected_stats()), "same numbers: no undo step");
        assert_eq!(m.history_len(), 2);
        m.undo();
        assert_eq!(m.selected_stats(), s(1, 1, 1, 1, 4));
        assert!(!m.snapshot().last_manual);
    }

    #[test]
    fn editing_everything_to_zero_unlists_the_killer() {
        let mut m = KillerModel::new();
        m.record(4);
        assert!(m.edit_selected(KillerStats::default()));
        assert!(m.all_stats().is_empty());
        m.undo();
        assert_eq!(m.selected_stats(), s(1, 1, 1, 1, 4));
    }

    #[test]
    fn from_parts_cleans_up() {
        let mut stats = BTreeMap::new();
        stats.insert("the-nurse".to_string(), s(9, 1, 2, 7, 50));
        stats.insert("ghost".to_string(), s(1, 1, 1, 1, 4));
        let history = vec![
            KillerHistoryEntry { killer: "the-nurse".into(), kills: 4, before: KillerStats::default(), manual: false },
            KillerHistoryEntry { killer: "ghost".into(), kills: 4, before: KillerStats::default(), manual: false },
        ];
        let m = KillerModel::from_parts("nobody", stats, history);
        assert_eq!(m.selected(), DEFAULT_KILLER);
        assert_eq!(m.all_stats().len(), 1);
        assert_eq!(m.stats_of("the-nurse"), s(2, 2, 2, 2, 8));
        assert_eq!(m.history_len(), 1);
    }
}
