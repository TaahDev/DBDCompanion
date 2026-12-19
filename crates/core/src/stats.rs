//! Statistics types and the pure reducer.

use serde::{Deserialize, Serialize};

use crate::action::StatsAction;

/// Counters of one scope (lifetime or session).
///
/// * `current` – running streak (escapes in a row)
/// * `pb` – personal best streak, always `>= current`
/// * `total` – number of **matches** (escapes + deaths)
/// * `escapes` – number of escapes (`<= total`)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    pub current: u32,
    pub pb: u32,
    pub total: u32,
    pub escapes: u32,
}

impl Stats {
    /// Escape rate in whole percent: `escapes / total`, rounded half up; 0 matches = 0 %.
    pub fn er_percent(&self) -> u32 {
        if self.total == 0 {
            return 0;
        }
        let (e, t) = (u64::from(self.escapes.min(self.total)), u64::from(self.total));
        // round(e * 100 / t) with half-up, in integers
        ((e * 200 + t) / (2 * t)) as u32
    }

    /// Repairs impossible values (hand-edited file): `escapes <= total`, `pb >= current`.
    pub fn sanitize(&mut self) {
        self.escapes = self.escapes.min(self.total);
        self.pb = self.pb.max(self.current);
    }

    fn escape(&mut self) {
        self.current = self.current.saturating_add(1);
        self.total = self.total.saturating_add(1);
        self.escapes = self.escapes.saturating_add(1);
        self.pb = self.pb.max(self.current);
    }

    fn death(&mut self) {
        self.current = 0;
        self.total = self.total.saturating_add(1);
    }

    fn streak_plus(&mut self) {
        self.current = self.current.saturating_add(1);
        self.pb = self.pb.max(self.current);
    }

    fn streak_minus(&mut self) {
        self.current = self.current.saturating_sub(1);
    }
}

/// Both scopes. Lifetime is never reset by the app; the session is reset by
/// [`StatsAction::ResetSession`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatsState {
    pub lifetime: Stats,
    pub session: Stats,
}

impl StatsState {
    pub fn scope(&self, scope: StatScope) -> &Stats {
        match scope {
            StatScope::Lifetime => &self.lifetime,
            StatScope::Session => &self.session,
        }
    }

    pub fn sanitize(&mut self) {
        self.lifetime.sanitize();
        self.session.sanitize();
    }
}

/// Which statistics an overlay shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatScope {
    #[default]
    Lifetime,
    Session,
}

impl StatScope {
    pub const ALL: [StatScope; 2] = [StatScope::Lifetime, StatScope::Session];

    pub const fn display_name(self) -> &'static str {
        match self {
            StatScope::Lifetime => "Lifetime",
            StatScope::Session => "Session",
        }
    }
}

/// Pure reducer: next state for a stats action.
///
/// * Escape: `current+1, total+1, escapes+1, pb=max(pb,current)` (both scopes)
/// * Death: `current=0, total+1`
/// * StreakPlus: `current+1`, `pb=max(pb,current)`; total/escapes unchanged
/// * StreakMinus: `current-1`, not below 0; pb/total/escapes unchanged
/// * ResetSession: `session = default`, lifetime untouched
/// * Edit: no change (manual edits go through `Model::edit_stats`, only the history knows them)
///
/// Both scopes are updated independently with the same rule (so `StreakMinus` at
/// session `current == 0` leaves the session at 0 while lifetime may still decrease).
pub fn reduce(state: &StatsState, action: StatsAction) -> StatsState {
    let mut next = *state;
    match action {
        StatsAction::Escape => {
            next.lifetime.escape();
            next.session.escape();
        }
        StatsAction::Death => {
            next.lifetime.death();
            next.session.death();
        }
        StatsAction::StreakPlus => {
            next.lifetime.streak_plus();
            next.session.streak_plus();
        }
        StatsAction::StreakMinus => {
            next.lifetime.streak_minus();
            next.session.streak_minus();
        }
        StatsAction::ResetSession => next.session = Stats::default(),
        StatsAction::Edit => {}
    }
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(current: u32, pb: u32, total: u32, escapes: u32) -> Stats {
        Stats { current, pb, total, escapes }
    }

    #[test]
    fn er_rounding() {
        assert_eq!(Stats::default().er_percent(), 0);
        assert_eq!(s(0, 0, 12, 11).er_percent(), 92); // 91.67
        assert_eq!(s(0, 0, 13, 12).er_percent(), 92); // 92.31
        assert_eq!(s(0, 0, 3, 1).er_percent(), 33); // 33.33
        assert_eq!(s(0, 0, 3, 2).er_percent(), 67); // 66.67
        assert_eq!(s(0, 0, 8, 1).er_percent(), 13); // 12.5 rounds half up
        assert_eq!(s(0, 0, 8, 3).er_percent(), 38); // 37.5
        assert_eq!(s(0, 0, 5, 5).er_percent(), 100);
        assert_eq!(s(0, 0, 5, 0).er_percent(), 0);
        assert_eq!(s(0, 0, 200, 1).er_percent(), 1); // 0.5 -> 1
        assert_eq!(s(0, 0, 201, 1).er_percent(), 0); // 0.497
    }

    #[test]
    fn er_does_not_overflow_or_exceed_100() {
        assert_eq!(s(0, 0, u32::MAX, u32::MAX).er_percent(), 100);
        assert_eq!(s(0, 0, 4, 9).er_percent(), 100); // broken data is clamped
    }

    #[test]
    fn escape_and_death() {
        let st = StatsState::default();
        let st = reduce(&st, StatsAction::Escape);
        assert_eq!(st.lifetime, s(1, 1, 1, 1));
        assert_eq!(st.session, s(1, 1, 1, 1));
        let st = reduce(&st, StatsAction::Escape);
        let st = reduce(&st, StatsAction::Death);
        assert_eq!(st.lifetime, s(0, 2, 3, 2));
        let st = reduce(&st, StatsAction::Escape);
        assert_eq!(st.lifetime, s(1, 2, 4, 3)); // pb stays
    }

    #[test]
    fn manual_streak_changes_keep_total_and_escapes() {
        let st = StatsState { lifetime: s(2, 4, 10, 7), session: s(2, 3, 5, 4) };
        let up = reduce(&st, StatsAction::StreakPlus);
        assert_eq!(up.lifetime, s(3, 4, 10, 7));
        assert_eq!(up.session, s(3, 3, 5, 4));
        let up = reduce(&reduce(&up, StatsAction::StreakPlus), StatsAction::StreakPlus);
        assert_eq!(up.lifetime.pb, 5); // pb follows a manual +1 above the old pb
        let down = reduce(&st, StatsAction::StreakMinus);
        assert_eq!(down.lifetime, s(1, 4, 10, 7)); // pb unchanged
    }

    #[test]
    fn streak_minus_never_below_zero() {
        let st = StatsState::default();
        assert_eq!(reduce(&st, StatsAction::StreakMinus), st);
    }

    #[test]
    fn session_reset_leaves_lifetime_alone() {
        let st = StatsState { lifetime: s(5, 7, 20, 15), session: s(2, 2, 3, 2) };
        let st = reduce(&st, StatsAction::ResetSession);
        assert_eq!(st.lifetime, s(5, 7, 20, 15));
        assert_eq!(st.session, Stats::default());
    }

    #[test]
    fn counters_saturate() {
        let st = StatsState { lifetime: s(u32::MAX, u32::MAX, u32::MAX, u32::MAX), ..Default::default() };
        let st = reduce(&st, StatsAction::Escape);
        assert_eq!(st.lifetime.total, u32::MAX);
    }

    #[test]
    fn sanitize_repairs_impossible_values() {
        let mut x = s(9, 3, 4, 10);
        x.sanitize();
        assert_eq!(x, s(9, 9, 4, 4));
    }
}
