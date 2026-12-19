//! 1v1 timer: two players, two rounds, the longer survivor time wins.
//!
//! Rules of the game:
//!
//! * In a **match** both players play once as survivor (the other one is the killer). The time a
//!   survivor lasts is measured with the timer; whoever lasted **longer** wins the match.
//! * The timer is started, stopped and saved (hotkeys). A stopped time that is not saved is
//!   discarded by the next start. Saving puts the time to the player who is the survivor right now
//!   and switches the roles for the next round.
//! * Both times saved = the match is complete and the winner is known. The next start (or "new
//!   match") files it in the history and begins an empty match. Wins of finished matches add up
//!   to the series score.
//!
//! The model is plain data. Every operation that depends on the time gets a [`Clock`], so tests
//! can drive time by hand. The running state is **not** persisted (a timer never survives a restart),
//! everything else is (see `DuelFile` in `persist`).

use std::collections::VecDeque;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Number of players in a duel.
pub const PLAYERS: usize = 2;

/// Longest time the timer shows: 99:59.99 (a match never takes that long).
pub const MAX_TIME_MS: u64 = (99 * 60 + 59) * 1000 + 990;

/// Finished matches that are kept (and persisted).
pub const DUEL_HISTORY_LIMIT: usize = 50;

/// A moment in time, seen by the monotonic clock (for the elapsed time) and by the wall clock
/// (so a browser page that connects later can continue the running timer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub at: Instant,
    /// Milliseconds since 1970-01-01 UTC.
    pub unix_ms: u64,
}

impl Clock {
    pub fn now() -> Self {
        let unix_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        Self { at: Instant::now(), unix_ms }
    }
}

/// What the timer is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimerPhase {
    /// Nothing running, nothing waiting to be saved (the display shows 00:00.00).
    Idle,
    Running,
    /// Stopped, the time is shown and waits to be saved (or is discarded by the next start).
    Stopped,
}

/// The timer operations a hotkey / button / HTTP call can trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DuelAction {
    /// Starts the timer at 00:00.00.
    Start,
    /// Stops the timer, the time stays on the display.
    Stop,
    /// Saves the time for the current survivor (stops a running timer first).
    Save,
    /// Throws the time away without saving it.
    Discard,
    /// The other player becomes the survivor.
    SwapSurvivor,
    /// Clears the saved times, back to round 1 (a complete match is filed in the history).
    NewMatch,
}

/// A finished match: the survivor time of each player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchRecord {
    pub times: [u64; PLAYERS],
}

impl MatchRecord {
    /// The winner (the longer time); `None` for a tie.
    pub fn winner(&self) -> Option<usize> {
        winner_of(self.times[0], self.times[1])
    }

    /// By how much the winner was longer.
    pub fn margin_ms(&self) -> u64 {
        self.times[0].abs_diff(self.times[1])
    }
}

fn winner_of(a: u64, b: u64) -> Option<usize> {
    match a.cmp(&b) {
        std::cmp::Ordering::Greater => Some(0),
        std::cmp::Ordering::Less => Some(1),
        std::cmp::Ordering::Equal => None,
    }
}

/// `83_450` -> `"01:23.45"` (minutes, seconds, hundredths; the last digit of the milliseconds is cut).
pub fn format_time(ms: u64) -> String {
    let ms = ms.min(MAX_TIME_MS);
    let (minutes, rest) = (ms / 60_000, ms % 60_000);
    format!("{minutes:02}:{:02}.{:02}", rest / 1000, (rest % 1000) / 10)
}

/// The gap between two times: `12_340` -> `"12.34s"`, `62_340` -> `"1:02.34"`.
pub fn format_margin(ms: u64) -> String {
    if ms < 60_000 {
        format!("{}.{:02}s", ms / 1000, (ms % 1000) / 10)
    } else {
        format!("{}:{:02}.{:02}", ms / 60_000, (ms % 60_000) / 1000, (ms % 1000) / 10)
    }
}

/// Immutable copy of the duel state at one store version (part of the store `Snapshot`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuelSnapshot {
    pub phase: TimerPhase,
    /// The frozen time (`Stopped`) or the time before the running stretch began (`Running`).
    pub base_ms: u64,
    /// Start of the running stretch.
    pub started: Option<Clock>,
    /// Index (0 or 1) of the player who is the survivor now.
    pub survivor: usize,
    /// Saved time of each player in the current match.
    pub times: [Option<u64>; PLAYERS],
    /// Wins of finished matches plus the current match, if it is complete and has a winner.
    pub wins: [u32; PLAYERS],
    /// Finished matches, oldest first.
    pub history: Vec<MatchRecord>,
}

impl Default for DuelSnapshot {
    fn default() -> Self {
        DuelModel::new().snapshot()
    }
}

impl DuelSnapshot {
    /// What the display shows `at` the given moment.
    pub fn elapsed_ms(&self, at: Instant) -> u64 {
        elapsed(self.base_ms, self.started, at)
    }

    pub fn is_running(&self) -> bool {
        self.phase == TimerPhase::Running
    }

    /// Both players have a saved time.
    pub fn is_complete(&self) -> bool {
        self.times.iter().all(Option::is_some)
    }

    /// The winner of the current match (only when it is complete and not a tie).
    pub fn winner(&self) -> Option<usize> {
        match self.times {
            [Some(a), Some(b)] => winner_of(a, b),
            _ => None,
        }
    }

    /// By how much the winner of the current match was longer.
    pub fn margin_ms(&self) -> Option<u64> {
        match self.times {
            [Some(a), Some(b)] => Some(a.abs_diff(b)),
            _ => None,
        }
    }

    /// 1 or 2: the round that is played (or about to be). A complete match reports 2.
    pub fn round(&self) -> usize {
        (self.times.iter().filter(|t| t.is_some()).count() + 1).min(PLAYERS)
    }
}

fn elapsed(base_ms: u64, started: Option<Clock>, at: Instant) -> u64 {
    let running = started.map_or(0, |s| at.saturating_duration_since(s.at).as_millis() as u64);
    base_ms.saturating_add(running).min(MAX_TIME_MS)
}

/// Everything about the 1v1 timer that is not a setting. Plain data, no locking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuelModel {
    phase: TimerPhase,
    base_ms: u64,
    started: Option<Clock>,
    survivor: usize,
    times: [Option<u64>; PLAYERS],
    /// Wins of the matches in the history (and of older ones that fell out of it).
    archived_wins: [u32; PLAYERS],
    history: VecDeque<MatchRecord>,
    limit: usize,
}

impl Default for DuelModel {
    fn default() -> Self {
        Self::new()
    }
}

impl DuelModel {
    pub fn new() -> Self {
        Self::with_limit(DUEL_HISTORY_LIMIT)
    }

    /// Model with a custom history limit (tests); `limit` is at least 1.
    pub fn with_limit(limit: usize) -> Self {
        Self {
            phase: TimerPhase::Idle,
            base_ms: 0,
            started: None,
            survivor: 0,
            times: [None; PLAYERS],
            archived_wins: [0; PLAYERS],
            history: VecDeque::new(),
            limit: limit.max(1),
        }
    }

    /// Restores a persisted model (the timer itself starts idle). Impossible values are repaired.
    pub fn from_parts(
        survivor: usize,
        times: [Option<u64>; PLAYERS],
        archived_wins: [u32; PLAYERS],
        history: Vec<MatchRecord>,
    ) -> Self {
        let mut m = Self::new();
        m.survivor = survivor.min(PLAYERS - 1);
        m.times = times.map(|t| t.map(|ms| ms.min(MAX_TIME_MS)));
        m.archived_wins = archived_wins;
        m.history = history
            .into_iter()
            .map(|r| MatchRecord { times: r.times.map(|ms| ms.min(MAX_TIME_MS)) })
            .collect();
        m.trim();
        m
    }

    pub fn snapshot(&self) -> DuelSnapshot {
        DuelSnapshot {
            phase: self.phase,
            base_ms: self.base_ms,
            started: self.started,
            survivor: self.survivor,
            times: self.times,
            wins: self.wins(),
            history: self.history.iter().copied().collect(),
        }
    }

    pub fn phase(&self) -> TimerPhase {
        self.phase
    }

    pub fn survivor(&self) -> usize {
        self.survivor
    }

    pub fn times(&self) -> [Option<u64>; PLAYERS] {
        self.times
    }

    pub fn archived_wins(&self) -> [u32; PLAYERS] {
        self.archived_wins
    }

    pub fn history(&self) -> impl ExactSizeIterator<Item = &MatchRecord> {
        self.history.iter()
    }

    pub fn elapsed_ms(&self, at: Instant) -> u64 {
        elapsed(self.base_ms, self.started, at)
    }

    pub fn is_complete(&self) -> bool {
        self.times.iter().all(Option::is_some)
    }

    /// Series score: finished matches plus the current one if it is complete.
    pub fn wins(&self) -> [u32; PLAYERS] {
        let mut wins = self.archived_wins;
        if let [Some(a), Some(b)] = self.times
            && let Some(w) = winner_of(a, b)
        {
            wins[w] = wins[w].saturating_add(1);
        }
        wins
    }

    /// Applies an operation. `false` (and nothing changed) if it had no effect, e.g. stopping a
    /// timer that is not running.
    pub fn apply(&mut self, action: DuelAction, clock: Clock) -> bool {
        match action {
            DuelAction::Start => self.start(clock),
            DuelAction::Stop => self.stop(clock),
            DuelAction::Save => self.save(clock),
            DuelAction::Discard => self.discard(),
            DuelAction::SwapSurvivor => self.swap_survivor(),
            DuelAction::NewMatch => self.new_match(),
        }
    }

    fn start(&mut self, clock: Clock) -> bool {
        if self.phase == TimerPhase::Running {
            return false;
        }
        if self.is_complete() {
            self.archive_match();
        }
        self.phase = TimerPhase::Running;
        self.base_ms = 0;
        self.started = Some(clock);
        true
    }

    fn stop(&mut self, clock: Clock) -> bool {
        if self.phase != TimerPhase::Running {
            return false;
        }
        self.base_ms = elapsed(self.base_ms, self.started, clock.at);
        self.started = None;
        self.phase = TimerPhase::Stopped;
        true
    }

    fn save(&mut self, clock: Clock) -> bool {
        self.stop(clock);
        if self.phase != TimerPhase::Stopped {
            return false;
        }
        self.times[self.survivor] = Some(self.base_ms);
        self.clear_timer();
        // next round: the other player, unless he already has a time (then the roles stay)
        let other = (self.survivor + 1) % PLAYERS;
        if self.times[other].is_none() {
            self.survivor = other;
        }
        true
    }

    fn discard(&mut self) -> bool {
        if self.phase == TimerPhase::Idle {
            return false;
        }
        self.clear_timer();
        true
    }

    fn swap_survivor(&mut self) -> bool {
        self.survivor = (self.survivor + 1) % PLAYERS;
        true
    }

    fn new_match(&mut self) -> bool {
        let untouched = self.phase == TimerPhase::Idle && self.times == [None; PLAYERS] && self.survivor == 0;
        if untouched {
            return false;
        }
        if self.is_complete() {
            self.archive_match();
        }
        self.times = [None; PLAYERS];
        self.survivor = 0;
        self.clear_timer();
        true
    }

    /// Takes back the saved time of one player; that player is the survivor again.
    pub fn clear_time(&mut self, player: usize) -> bool {
        if player >= PLAYERS || self.times[player].is_none() {
            return false;
        }
        self.times[player] = None;
        self.survivor = player;
        true
    }

    /// Makes `player` the survivor. `false` if he already is.
    pub fn set_survivor(&mut self, player: usize) -> bool {
        if player >= PLAYERS || self.survivor == player {
            return false;
        }
        self.survivor = player;
        true
    }

    /// Series score and history back to 0 (the current match stays).
    pub fn reset_scores(&mut self) -> bool {
        if self.history.is_empty() && self.archived_wins == [0; PLAYERS] {
            return false;
        }
        self.history.clear();
        self.archived_wins = [0; PLAYERS];
        true
    }

    fn clear_timer(&mut self) {
        self.phase = TimerPhase::Idle;
        self.base_ms = 0;
        self.started = None;
    }

    /// Files the (complete) current match in the history and counts its win.
    fn archive_match(&mut self) {
        if let [Some(a), Some(b)] = self.times {
            let record = MatchRecord { times: [a, b] };
            if let Some(w) = record.winner() {
                self.archived_wins[w] = self.archived_wins[w].saturating_add(1);
            }
            self.history.push_back(record);
            self.trim();
        }
        self.times = [None; PLAYERS];
        self.survivor = 0;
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
    use std::time::Duration;

    /// A clock `ms` after `base`.
    fn at(base: Instant, ms: u64) -> Clock {
        Clock { at: base + Duration::from_millis(ms), unix_ms: 1_700_000_000_000 + ms }
    }

    /// Plays one round: start at `t0`, stop `ms` later, save.
    fn round(m: &mut DuelModel, base: Instant, t0: u64, ms: u64) {
        assert!(m.apply(DuelAction::Start, at(base, t0)));
        assert!(m.apply(DuelAction::Stop, at(base, t0 + ms)));
        assert!(m.apply(DuelAction::Save, at(base, t0 + ms)));
    }

    #[test]
    fn time_format() {
        assert_eq!(format_time(0), "00:00.00");
        assert_eq!(format_time(83_450), "01:23.45");
        assert_eq!(format_time(83_459), "01:23.45");
        assert_eq!(format_time(9), "00:00.00");
        assert_eq!(format_time(MAX_TIME_MS), "99:59.99");
        assert_eq!(format_time(u64::MAX), "99:59.99");
    }

    #[test]
    fn margin_format() {
        assert_eq!(format_margin(0), "0.00s");
        assert_eq!(format_margin(12_345), "12.34s");
        assert_eq!(format_margin(59_999), "59.99s");
        assert_eq!(format_margin(62_340), "1:02.34");
    }

    #[test]
    fn the_timer_counts_and_freezes() {
        let base = Instant::now();
        let mut m = DuelModel::new();
        assert_eq!(m.elapsed_ms(at(base, 5000).at), 0);
        assert!(m.apply(DuelAction::Start, at(base, 1000)));
        assert_eq!(m.phase(), TimerPhase::Running);
        assert_eq!(m.elapsed_ms(at(base, 3500).at), 2500);
        assert!(!m.apply(DuelAction::Start, at(base, 2000)), "a running timer cannot be started again");
        assert!(m.apply(DuelAction::Stop, at(base, 4000)));
        assert_eq!(m.phase(), TimerPhase::Stopped);
        assert_eq!(m.elapsed_ms(at(base, 9000).at), 3000, "stopped: the time stays");
        assert!(!m.apply(DuelAction::Stop, at(base, 9000)));
    }

    #[test]
    fn save_gives_the_time_to_the_survivor_and_swaps_the_roles() {
        let base = Instant::now();
        let mut m = DuelModel::new();
        round(&mut m, base, 0, 90_000);
        assert_eq!(m.times(), [Some(90_000), None]);
        assert_eq!(m.survivor(), 1);
        assert_eq!(m.phase(), TimerPhase::Idle);
        assert_eq!(m.elapsed_ms(at(base, 99_999).at), 0, "the display starts over");
        round(&mut m, base, 100_000, 60_000);
        assert_eq!(m.times(), [Some(90_000), Some(60_000)]);
        assert!(m.is_complete());
        assert_eq!(m.snapshot().winner(), Some(0), "the longer survivor time wins");
        assert_eq!(m.snapshot().margin_ms(), Some(30_000));
        assert_eq!(m.wins(), [1, 0]);
    }

    #[test]
    fn save_while_running_stops_and_saves() {
        let base = Instant::now();
        let mut m = DuelModel::new();
        m.apply(DuelAction::Start, at(base, 0));
        assert!(m.apply(DuelAction::Save, at(base, 42_000)));
        assert_eq!(m.times()[0], Some(42_000));
        assert_eq!(m.phase(), TimerPhase::Idle);
    }

    #[test]
    fn save_without_a_time_does_nothing() {
        let base = Instant::now();
        let mut m = DuelModel::new();
        assert!(!m.apply(DuelAction::Save, at(base, 0)));
        assert!(!m.apply(DuelAction::Stop, at(base, 0)));
        assert_eq!(m, DuelModel::new());
    }

    #[test]
    fn an_unsaved_time_is_discarded_by_the_next_start() {
        let base = Instant::now();
        let mut m = DuelModel::new();
        m.apply(DuelAction::Start, at(base, 0));
        m.apply(DuelAction::Stop, at(base, 30_000));
        assert!(m.apply(DuelAction::Start, at(base, 40_000)));
        assert_eq!(m.elapsed_ms(at(base, 45_000).at), 5000, "fresh start from 0");
        assert_eq!(m.times(), [None, None], "nothing was saved");
    }

    #[test]
    fn discard_throws_the_time_away() {
        let base = Instant::now();
        let mut m = DuelModel::new();
        assert!(!m.apply(DuelAction::Discard, at(base, 0)));
        m.apply(DuelAction::Start, at(base, 0));
        assert!(m.apply(DuelAction::Discard, at(base, 10_000)));
        assert_eq!(m.phase(), TimerPhase::Idle);
        assert!(!m.apply(DuelAction::Save, at(base, 11_000)));
    }

    #[test]
    fn swap_survivor_picks_who_goes_first() {
        let base = Instant::now();
        let mut m = DuelModel::new();
        assert!(m.apply(DuelAction::SwapSurvivor, at(base, 0)));
        round(&mut m, base, 0, 20_000);
        assert_eq!(m.times(), [None, Some(20_000)]);
        assert_eq!(m.survivor(), 0, "the other one plays next");
    }

    #[test]
    fn a_saved_time_can_be_replaced() {
        let base = Instant::now();
        let mut m = DuelModel::new();
        round(&mut m, base, 0, 20_000);
        round(&mut m, base, 30_000, 50_000);
        assert!(m.is_complete());
        assert_eq!(m.survivor(), 1, "both have a time: the roles stay");
        assert_eq!(m.wins(), [0, 1]);
        // take the second time back and play the round again
        assert!(m.clear_time(1));
        round(&mut m, base, 100_000, 10_000);
        assert_eq!(m.times(), [Some(20_000), Some(10_000)]);
        assert_eq!(m.wins(), [1, 0], "the result follows the replaced time");
        assert_eq!(m.history().len(), 0, "still the same match");
    }

    #[test]
    fn clear_time_takes_a_time_back() {
        let base = Instant::now();
        let mut m = DuelModel::new();
        round(&mut m, base, 0, 20_000);
        assert!(m.clear_time(0));
        assert_eq!(m.times(), [None, None]);
        assert_eq!(m.survivor(), 0);
        assert!(!m.clear_time(0));
        assert!(!m.clear_time(7));
    }

    #[test]
    fn the_next_start_files_a_complete_match() {
        let base = Instant::now();
        let mut m = DuelModel::new();
        round(&mut m, base, 0, 90_000);
        round(&mut m, base, 100_000, 60_000);
        assert!(m.apply(DuelAction::Start, at(base, 200_000)));
        assert_eq!(m.times(), [None, None]);
        assert_eq!(m.survivor(), 0, "a new match starts with the first player");
        assert_eq!(m.history().len(), 1);
        assert_eq!(m.history().next().unwrap().times, [90_000, 60_000]);
        assert_eq!(m.wins(), [1, 0]);
        assert_eq!(m.archived_wins(), [1, 0]);
    }

    #[test]
    fn new_match_files_a_complete_match_and_drops_an_incomplete_one() {
        let base = Instant::now();
        let mut m = DuelModel::new();
        assert!(!m.apply(DuelAction::NewMatch, at(base, 0)), "nothing to clear");
        round(&mut m, base, 0, 10_000);
        assert!(m.apply(DuelAction::NewMatch, at(base, 20_000)));
        assert_eq!((m.times(), m.history().len(), m.wins()), ([None, None], 0, [0, 0]));
        round(&mut m, base, 30_000, 10_000);
        round(&mut m, base, 50_000, 25_000);
        assert_eq!(m.wins(), [0, 1]);
        assert!(m.apply(DuelAction::NewMatch, at(base, 90_000)));
        assert_eq!((m.history().len(), m.wins()), (1, [0, 1]));
    }

    #[test]
    fn a_tie_has_no_winner() {
        let base = Instant::now();
        let mut m = DuelModel::new();
        round(&mut m, base, 0, 30_000);
        round(&mut m, base, 40_000, 30_000);
        assert_eq!(m.snapshot().winner(), None);
        assert_eq!(m.wins(), [0, 0]);
    }

    #[test]
    fn scores_can_be_reset_and_the_history_is_bounded() {
        let base = Instant::now();
        let mut m = DuelModel::with_limit(2);
        for i in 0..3 {
            round(&mut m, base, i * 1000, 20_000);
            round(&mut m, base, i * 1000 + 100, 10_000);
            m.apply(DuelAction::NewMatch, at(base, 1));
        }
        assert_eq!(m.history().len(), 2);
        assert_eq!(m.archived_wins(), [3, 0], "wins of dropped matches still count");
        assert!(m.reset_scores());
        assert_eq!((m.history().len(), m.wins()), (0, [0, 0]));
        assert!(!m.reset_scores());
    }

    #[test]
    fn the_snapshot_follows_the_model() {
        let base = Instant::now();
        let mut m = DuelModel::new();
        m.apply(DuelAction::Start, at(base, 1000));
        let s = m.snapshot();
        assert!(s.is_running());
        assert_eq!(s.elapsed_ms(at(base, 2500).at), 1500);
        assert_eq!(s.round(), 1);
        assert_eq!(DuelSnapshot::default().phase, TimerPhase::Idle);
        let mut m = DuelModel::new();
        round(&mut m, base, 0, 5000);
        assert_eq!(m.snapshot().round(), 2);
    }

    #[test]
    fn from_parts_repairs_values() {
        let m = DuelModel::from_parts(9, [Some(u64::MAX), None], [1, 2], vec![MatchRecord { times: [u64::MAX, 5] }; 80]);
        assert_eq!(m.survivor(), 1);
        assert_eq!(m.times(), [Some(MAX_TIME_MS), None]);
        assert_eq!(m.history().len(), DUEL_HISTORY_LIMIT);
        assert_eq!(m.history().next().unwrap().times, [MAX_TIME_MS, 5]);
        assert_eq!(m.phase(), TimerPhase::Idle);
    }
}
