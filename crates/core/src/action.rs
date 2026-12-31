//! Everything the user (button, hotkey, HTTP API) can trigger is an [`Action`].
//!
//! The names returned by [`Action::as_str`] are **stable**: they are used as keys in
//! `config.toml` (`[hotkeys]`), in `stats.json` (history) and in the local HTTP API
//! (`POST /api/action/{name}`). Never rename them.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::duel::DuelAction;

/// A user-triggerable action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Match survived: streak +1, total +1, escapes +1.
    Escape,
    /// Match lost: streak = 0, total +1.
    Death,
    /// Take back the last stats action completely.
    Undo,
    /// Manual correction: streak +1 (total/escapes unchanged).
    StreakPlus,
    /// Manual correction: streak -1 (not below 0; total/escapes unchanged).
    StreakMinus,
    /// Session statistics back to 0 (lifetime untouched).
    ResetSession,
    /// Lock/unlock the on-screen overlay (click-through <-> movable). Settings only.
    ToggleOverlayLock,
    /// Show/hide the on-screen overlay. Settings only.
    ToggleOverlayVisible,
    /// Killer streak: match with 4 kills on the selected killer (streak +1).
    #[serde(rename = "killer_4k")]
    Killer4K,
    /// Killer streak: match with 3 kills (ends the streak).
    #[serde(rename = "killer_3k")]
    Killer3K,
    /// Killer streak: match with 2 kills (ends the streak).
    #[serde(rename = "killer_2k")]
    Killer2K,
    /// Killer streak: match with 1 kill (ends the streak).
    #[serde(rename = "killer_1k")]
    Killer1K,
    /// Killer streak: match with 0 kills (ends the streak).
    #[serde(rename = "killer_0k")]
    Killer0K,
    /// Killer streak: take back the last killer match.
    KillerUndo,
    /// Lock/unlock the on-screen killer overlay. Settings only.
    ToggleKillerOverlayLock,
    /// Show/hide the on-screen killer overlay. Settings only.
    ToggleKillerOverlayVisible,
    /// 1v1 timer: starts the timer at 00:00.00.
    DuelStart,
    /// 1v1 timer: stops the timer, the time stays on the display.
    DuelStop,
    /// 1v1 timer: saves the time for the current survivor.
    DuelSave,
    /// 1v1 timer: throws the time away without saving it.
    DuelDiscard,
    /// 1v1 timer: the other player becomes the survivor.
    DuelSwap,
    /// 1v1 timer: clears the saved times, back to round 1.
    DuelNewMatch,
    /// Lock/unlock the on-screen 1v1 timer overlay. Settings only.
    ToggleDuelOverlayLock,
    /// Show/hide the on-screen 1v1 timer overlay. Settings only.
    ToggleDuelOverlayVisible,
    /// Killer randomizer: spins the cards to a random killer.
    RandomizerSpin,
    /// Lock/unlock the on-screen killer randomizer overlay. Settings only.
    ToggleRandomizerOverlayLock,
    /// Show/hide the on-screen killer randomizer overlay. Settings only.
    ToggleRandomizerOverlayVisible,
}

/// The overlay an action belongs to (groups the hotkey list).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionGroup {
    Streak,
    Killer,
    Duel,
    Randomizer,
}

impl ActionGroup {
    pub const ALL: [ActionGroup; 4] =
        [ActionGroup::Streak, ActionGroup::Killer, ActionGroup::Duel, ActionGroup::Randomizer];

    pub const fn display_name(self) -> &'static str {
        match self {
            ActionGroup::Streak => "Streak overlay",
            ActionGroup::Killer => "Killer streak overlay",
            ActionGroup::Duel => "1v1 timer overlay",
            ActionGroup::Randomizer => "Killer randomizer overlay",
        }
    }
}

/// The actions that change the **statistics** (and are therefore undoable).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatsAction {
    Escape,
    Death,
    StreakPlus,
    StreakMinus,
    ResetSession,
    /// The numbers were typed in by hand (no [`Action`] behind it, only undo history).
    Edit,
}

/// The actions that only flip a **setting** of the on-screen overlay (not part of undo).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingToggle {
    OverlayLock,
    OverlayVisible,
    KillerOverlayLock,
    KillerOverlayVisible,
    DuelOverlayLock,
    DuelOverlayVisible,
    RandomizerOverlayLock,
    RandomizerOverlayVisible,
}

/// What kind of change an [`Action`] causes. Lets callers handle the families
/// explicitly instead of matching every variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionClass {
    /// Changes the statistics and is pushed to the undo history.
    Stats(StatsAction),
    /// Reverts the last stats action.
    Undo,
    /// Records a killer match with this many kills (0 to 4) on the selected killer.
    KillerMatch(u8),
    /// Reverts the last killer match.
    KillerUndo,
    /// Operates the 1v1 timer.
    Duel(DuelAction),
    /// Spins the killer randomizer.
    RandomizerSpin,
    /// Only changes a setting.
    Setting(SettingToggle),
}

impl Action {
    /// All actions in display order (buttons, hotkey list in the settings).
    pub const ALL: [Action; 27] = [
        Action::Escape,
        Action::Death,
        Action::Undo,
        Action::StreakPlus,
        Action::StreakMinus,
        Action::ResetSession,
        Action::ToggleOverlayLock,
        Action::ToggleOverlayVisible,
        Action::Killer4K,
        Action::Killer3K,
        Action::Killer2K,
        Action::Killer1K,
        Action::Killer0K,
        Action::KillerUndo,
        Action::ToggleKillerOverlayLock,
        Action::ToggleKillerOverlayVisible,
        Action::DuelStart,
        Action::DuelStop,
        Action::DuelSave,
        Action::DuelDiscard,
        Action::DuelSwap,
        Action::DuelNewMatch,
        Action::ToggleDuelOverlayLock,
        Action::ToggleDuelOverlayVisible,
        Action::RandomizerSpin,
        Action::ToggleRandomizerOverlayLock,
        Action::ToggleRandomizerOverlayVisible,
    ];

    /// Stable machine name (`"escape"`, `"streak_plus"`, …).
    pub const fn as_str(self) -> &'static str {
        match self {
            Action::Escape => "escape",
            Action::Death => "death",
            Action::Undo => "undo",
            Action::StreakPlus => "streak_plus",
            Action::StreakMinus => "streak_minus",
            Action::ResetSession => "reset_session",
            Action::ToggleOverlayLock => "toggle_overlay_lock",
            Action::ToggleOverlayVisible => "toggle_overlay_visible",
            Action::Killer4K => "killer_4k",
            Action::Killer3K => "killer_3k",
            Action::Killer2K => "killer_2k",
            Action::Killer1K => "killer_1k",
            Action::Killer0K => "killer_0k",
            Action::KillerUndo => "killer_undo",
            Action::ToggleKillerOverlayLock => "toggle_killer_overlay_lock",
            Action::ToggleKillerOverlayVisible => "toggle_killer_overlay_visible",
            Action::DuelStart => "duel_start",
            Action::DuelStop => "duel_stop",
            Action::DuelSave => "duel_save",
            Action::DuelDiscard => "duel_discard",
            Action::DuelSwap => "duel_swap",
            Action::DuelNewMatch => "duel_new_match",
            Action::ToggleDuelOverlayLock => "toggle_duel_overlay_lock",
            Action::ToggleDuelOverlayVisible => "toggle_duel_overlay_visible",
            Action::RandomizerSpin => "randomizer_spin",
            Action::ToggleRandomizerOverlayLock => "toggle_randomizer_overlay_lock",
            Action::ToggleRandomizerOverlayVisible => "toggle_randomizer_overlay_visible",
        }
    }

    /// Display name for buttons and the hotkey list.
    pub const fn display_name(self) -> &'static str {
        match self {
            Action::Escape => "Escape",
            Action::Death => "Death",
            Action::Undo => "Undo",
            Action::StreakPlus => "Streak +1",
            Action::StreakMinus => "Streak −1",
            Action::ResetSession => "Reset session",
            Action::ToggleOverlayLock => "Lock/unlock overlay",
            Action::ToggleOverlayVisible => "Show/hide overlay",
            Action::Killer4K => "Killer 4K",
            Action::Killer3K => "Killer 3K",
            Action::Killer2K => "Killer 2K",
            Action::Killer1K => "Killer 1K",
            Action::Killer0K => "Killer 0K",
            Action::KillerUndo => "Killer undo",
            Action::ToggleKillerOverlayLock => "Lock/unlock killer overlay",
            Action::ToggleKillerOverlayVisible => "Show/hide killer overlay",
            Action::DuelStart => "Start timer",
            Action::DuelStop => "Stop timer",
            Action::DuelSave => "Save time",
            Action::DuelDiscard => "Discard time",
            Action::DuelSwap => "Switch survivor",
            Action::DuelNewMatch => "New match",
            Action::ToggleDuelOverlayLock => "Lock/unlock 1v1 overlay",
            Action::ToggleDuelOverlayVisible => "Show/hide 1v1 overlay",
            Action::RandomizerSpin => "Spin killer",
            Action::ToggleRandomizerOverlayLock => "Lock/unlock randomizer",
            Action::ToggleRandomizerOverlayVisible => "Show/hide randomizer",
        }
    }

    /// The overlay this action belongs to.
    pub const fn group(self) -> ActionGroup {
        match self {
            Action::Escape
            | Action::Death
            | Action::Undo
            | Action::StreakPlus
            | Action::StreakMinus
            | Action::ResetSession
            | Action::ToggleOverlayLock
            | Action::ToggleOverlayVisible => ActionGroup::Streak,
            Action::Killer4K
            | Action::Killer3K
            | Action::Killer2K
            | Action::Killer1K
            | Action::Killer0K
            | Action::KillerUndo
            | Action::ToggleKillerOverlayLock
            | Action::ToggleKillerOverlayVisible => ActionGroup::Killer,
            Action::DuelStart
            | Action::DuelStop
            | Action::DuelSave
            | Action::DuelDiscard
            | Action::DuelSwap
            | Action::DuelNewMatch
            | Action::ToggleDuelOverlayLock
            | Action::ToggleDuelOverlayVisible => ActionGroup::Duel,
            Action::RandomizerSpin
            | Action::ToggleRandomizerOverlayLock
            | Action::ToggleRandomizerOverlayVisible => ActionGroup::Randomizer,
        }
    }

    /// Classification, see [`ActionClass`].
    pub const fn class(self) -> ActionClass {
        match self {
            Action::Escape => ActionClass::Stats(StatsAction::Escape),
            Action::Death => ActionClass::Stats(StatsAction::Death),
            Action::StreakPlus => ActionClass::Stats(StatsAction::StreakPlus),
            Action::StreakMinus => ActionClass::Stats(StatsAction::StreakMinus),
            Action::ResetSession => ActionClass::Stats(StatsAction::ResetSession),
            Action::Undo => ActionClass::Undo,
            Action::ToggleOverlayLock => ActionClass::Setting(SettingToggle::OverlayLock),
            Action::ToggleOverlayVisible => ActionClass::Setting(SettingToggle::OverlayVisible),
            Action::Killer4K => ActionClass::KillerMatch(4),
            Action::Killer3K => ActionClass::KillerMatch(3),
            Action::Killer2K => ActionClass::KillerMatch(2),
            Action::Killer1K => ActionClass::KillerMatch(1),
            Action::Killer0K => ActionClass::KillerMatch(0),
            Action::KillerUndo => ActionClass::KillerUndo,
            Action::ToggleKillerOverlayLock => ActionClass::Setting(SettingToggle::KillerOverlayLock),
            Action::ToggleKillerOverlayVisible => ActionClass::Setting(SettingToggle::KillerOverlayVisible),
            Action::DuelStart => ActionClass::Duel(DuelAction::Start),
            Action::DuelStop => ActionClass::Duel(DuelAction::Stop),
            Action::DuelSave => ActionClass::Duel(DuelAction::Save),
            Action::DuelDiscard => ActionClass::Duel(DuelAction::Discard),
            Action::DuelSwap => ActionClass::Duel(DuelAction::SwapSurvivor),
            Action::DuelNewMatch => ActionClass::Duel(DuelAction::NewMatch),
            Action::ToggleDuelOverlayLock => ActionClass::Setting(SettingToggle::DuelOverlayLock),
            Action::ToggleDuelOverlayVisible => ActionClass::Setting(SettingToggle::DuelOverlayVisible),
            Action::RandomizerSpin => ActionClass::RandomizerSpin,
            Action::ToggleRandomizerOverlayLock => ActionClass::Setting(SettingToggle::RandomizerOverlayLock),
            Action::ToggleRandomizerOverlayVisible => ActionClass::Setting(SettingToggle::RandomizerOverlayVisible),
        }
    }

    /// The killer action for a match with `kills` kills (0 to 4).
    pub const fn killer_match(kills: u8) -> Option<Action> {
        match kills {
            4 => Some(Action::Killer4K),
            3 => Some(Action::Killer3K),
            2 => Some(Action::Killer2K),
            1 => Some(Action::Killer1K),
            0 => Some(Action::Killer0K),
            _ => None,
        }
    }

    /// `true` for the actions that change statistics (incl. undo and the killer matches).
    pub const fn changes_stats(self) -> bool {
        !matches!(self.class(), ActionClass::Setting(_))
    }
}

impl StatsAction {
    /// The [`Action`] that causes this step; `None` for a manual edit.
    pub const fn as_action(self) -> Option<Action> {
        match self {
            StatsAction::Escape => Some(Action::Escape),
            StatsAction::Death => Some(Action::Death),
            StatsAction::StreakPlus => Some(Action::StreakPlus),
            StatsAction::StreakMinus => Some(Action::StreakMinus),
            StatsAction::ResetSession => Some(Action::ResetSession),
            StatsAction::Edit => None,
        }
    }

    /// Name for the undo tooltip.
    pub const fn display_name(self) -> &'static str {
        match self.as_action() {
            Some(a) => a.display_name(),
            None => "Manual edit",
        }
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Error of [`Action::from_str`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown action: {0:?}")]
pub struct ParseActionError(pub String);

impl FromStr for Action {
    type Err = ParseActionError;

    /// Accepts the stable names, tolerant about case, surrounding blanks and `-` instead
    /// of `_` (`"Streak-Plus"` works, handy for the HTTP API).
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let norm = s.trim().to_ascii_lowercase().replace('-', "_");
        Action::ALL
            .into_iter()
            .find(|a| a.as_str() == norm)
            .ok_or_else(|| ParseActionError(s.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_roundtrip_for_all_actions() {
        for a in Action::ALL {
            assert_eq!(a.as_str().parse::<Action>().unwrap(), a);
            assert_eq!(a.to_string(), a.as_str());
        }
    }

    #[test]
    fn names_are_unique_and_stable() {
        let names: Vec<_> = Action::ALL.iter().map(|a| a.as_str()).collect();
        assert_eq!(
            names,
            [
                "escape",
                "death",
                "undo",
                "streak_plus",
                "streak_minus",
                "reset_session",
                "toggle_overlay_lock",
                "toggle_overlay_visible",
                "killer_4k",
                "killer_3k",
                "killer_2k",
                "killer_1k",
                "killer_0k",
                "killer_undo",
                "toggle_killer_overlay_lock",
                "toggle_killer_overlay_visible",
                "duel_start",
                "duel_stop",
                "duel_save",
                "duel_discard",
                "duel_swap",
                "duel_new_match",
                "toggle_duel_overlay_lock",
                "toggle_duel_overlay_visible",
                "randomizer_spin",
                "toggle_randomizer_overlay_lock",
                "toggle_randomizer_overlay_visible"
            ]
        );
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), Action::ALL.len());
    }

    #[test]
    fn serde_uses_the_same_names() {
        for a in Action::ALL {
            let json = serde_json::to_string(&a).unwrap();
            assert_eq!(json, format!("\"{}\"", a.as_str()));
            assert_eq!(serde_json::from_str::<Action>(&json).unwrap(), a);
        }
    }

    #[test]
    fn parse_is_tolerant_and_rejects_unknown() {
        assert_eq!(" Streak-Plus ".parse::<Action>().unwrap(), Action::StreakPlus);
        assert_eq!("ESCAPE".parse::<Action>().unwrap(), Action::Escape);
        assert!("".parse::<Action>().is_err());
        assert!("hatch".parse::<Action>().is_err());
    }

    #[test]
    fn classification() {
        assert_eq!(Action::Escape.class(), ActionClass::Stats(StatsAction::Escape));
        assert_eq!(Action::Undo.class(), ActionClass::Undo);
        assert_eq!(Action::ToggleOverlayLock.class(), ActionClass::Setting(SettingToggle::OverlayLock));
        assert!(Action::Undo.changes_stats());
        assert!(!Action::ToggleOverlayVisible.changes_stats());
        assert_eq!(StatsAction::Edit.as_action(), None);
        assert_eq!(StatsAction::Edit.display_name(), "Manual edit");
        for a in Action::ALL {
            if let ActionClass::Stats(s) = a.class() {
                assert_eq!(s.as_action(), Some(a));
            }
        }
    }

    #[test]
    fn killer_actions_are_classified() {
        assert_eq!(Action::Killer4K.class(), ActionClass::KillerMatch(4));
        assert_eq!(Action::Killer0K.class(), ActionClass::KillerMatch(0));
        assert_eq!(Action::KillerUndo.class(), ActionClass::KillerUndo);
        assert_eq!(
            Action::ToggleKillerOverlayLock.class(),
            ActionClass::Setting(SettingToggle::KillerOverlayLock)
        );
        for kills in 0..=4 {
            let a = Action::killer_match(kills).expect("an action per kill count");
            assert_eq!(a.class(), ActionClass::KillerMatch(kills));
            assert_eq!(a.group(), ActionGroup::Killer);
        }
        assert_eq!(Action::killer_match(5), None);
        assert_eq!("Killer-4K".parse::<Action>().unwrap(), Action::Killer4K);
    }

    #[test]
    fn groups_split_the_actions_in_blocks() {
        let count = |g: ActionGroup| Action::ALL.iter().filter(|a| a.group() == g).count();
        assert_eq!(ActionGroup::ALL.map(count), [8, 8, 8, 3]);
        // grouped in `ALL`: all streak actions first, then killer, duel, randomizer
        let groups: Vec<_> = Action::ALL.iter().map(|a| a.group()).collect();
        let mut sorted = groups.clone();
        sorted.sort_by_key(|g| ActionGroup::ALL.iter().position(|x| x == g));
        assert_eq!(groups, sorted);
    }

    #[test]
    fn duel_actions_are_classified() {
        assert_eq!(Action::DuelStart.class(), ActionClass::Duel(DuelAction::Start));
        assert_eq!(Action::DuelSwap.class(), ActionClass::Duel(DuelAction::SwapSurvivor));
        assert_eq!(
            Action::ToggleDuelOverlayLock.class(),
            ActionClass::Setting(SettingToggle::DuelOverlayLock)
        );
        assert_eq!("Duel-Save".parse::<Action>().unwrap(), Action::DuelSave);
        assert_eq!(Action::DuelNewMatch.group(), ActionGroup::Duel);
    }

    #[test]
    fn every_action_has_a_display_name() {
        for a in Action::ALL {
            assert!(!a.display_name().is_empty());
        }
    }
}
