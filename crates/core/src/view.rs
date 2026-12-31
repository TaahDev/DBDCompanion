//! [`OverlayView`]: the JSON the OBS server pushes to the browser overlay (and the
//! ready-to-render data for the on-screen overlay).
//!
//! The server wraps it as `{"type":"state","data": <OverlayView>}`. Example:
//!
//! ```json
//! {
//!   "title": "Streak",
//!   "accent": "#00FBFF",
//!   "scale": 1.0,
//!   "tile_opacity": 0.85,
//!   "tiles": { "pb": true, "total": true, "er": true },
//!   "scope": "lifetime",
//!   "current": 5, "pb": 5, "total": 12, "escapes": 11, "er": 92
//! }
//! ```
//!
//! `total` is the number of matches, `er` the escape rate in whole percent.

use serde::{Deserialize, Serialize};

use crate::duel::{DuelSnapshot, PLAYERS, TimerPhase, format_margin};
use crate::killer::{KillerSnapshot, KillerStats};
use crate::killers::killer_by_slug;
use crate::randomizer::{RandomizerSnapshot, SPIN_MS};
use crate::settings::{
    DEFAULT_ACCENT, DEFAULT_PORTRAIT_COLOR, DEFAULT_RANDOMIZER_ACCENT, DuelOverlaySettings, DuelTiles,
    KillerOverlaySettings, KillerTiles, OverlaySettings, RandomizerOverlaySettings, VisibleTiles, is_hex_color,
};
use crate::stats::{StatScope, StatsState};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OverlayView {
    pub title: String,
    /// `#RRGGBB`, validated (safe to put into CSS).
    pub accent: String,
    pub scale: f64,
    pub tile_opacity: f64,
    pub tiles: VisibleTiles,
    pub scope: StatScope,
    pub current: u32,
    pub pb: u32,
    pub total: u32,
    pub escapes: u32,
    /// Escape rate, whole percent (0 with no matches).
    pub er: u32,
}

impl OverlayView {
    /// Derives the view for the statistics scope chosen in the overlay settings.
    pub fn new(stats: &StatsState, overlay: &OverlaySettings) -> Self {
        Self::for_scope(stats, overlay, overlay.stat_scope)
    }

    /// Same, but with an explicit scope (e.g. a second overlay with another scope).
    pub fn for_scope(stats: &StatsState, overlay: &OverlaySettings, scope: StatScope) -> Self {
        let s = stats.scope(scope);
        Self {
            title: overlay.title.clone(),
            accent: if is_hex_color(&overlay.accent_color) {
                overlay.accent_color.to_ascii_uppercase()
            } else {
                DEFAULT_ACCENT.to_string()
            },
            scale: overlay.scale,
            tile_opacity: overlay.tile_opacity,
            tiles: overlay.tiles,
            scope,
            current: s.current,
            pb: s.pb,
            total: s.total,
            escapes: s.escapes,
            er: s.er_percent(),
        }
    }
}

impl Default for OverlayView {
    fn default() -> Self {
        Self::new(&StatsState::default(), &OverlaySettings::default())
    }
}

/// The data of the killer streak overlay: its look plus the counters of the selected killer.
///
/// ```json
/// {
///   "title": "4K Streak", "accent": "#00FBFF", "scale": 1.0, "tile_opacity": 0.85,
///   "tiles": { "pb": true, "total": true, "avg": true },
///   "portrait": true, "portrait_frame": true, "portrait_color": "#161214",
///   "name": "The Nurse", "slug": "the-nurse",
///   "current": 2, "pb": 5, "total": 9, "four_k": 6, "kills": 29, "avg": "3.22", "four_k_rate": 67
/// }
/// ```
///
/// `total` is the number of matches, `avg` the average kills per match as text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KillerOverlayView {
    pub title: String,
    /// `#RRGGBB`, validated (safe to put into CSS).
    pub accent: String,
    pub scale: f64,
    pub tile_opacity: f64,
    pub tiles: KillerTiles,
    /// Show the portrait (the setting is on and the killer is known).
    pub portrait: bool,
    pub portrait_frame: bool,
    /// `#RRGGBB`, validated.
    pub portrait_color: String,
    /// Display name of the selected killer.
    pub name: String,
    /// Slug of the selected killer: the portrait is `/assets/killers/<slug>.webp`.
    pub slug: String,
    pub current: u32,
    pub pb: u32,
    pub total: u32,
    pub four_k: u32,
    pub kills: u32,
    /// Average kills per match, e.g. `"3.25"`.
    pub avg: String,
    /// Share of 4K matches, whole percent.
    pub four_k_rate: u32,
}

impl KillerOverlayView {
    pub fn new(killer: &KillerSnapshot, overlay: &KillerOverlaySettings) -> Self {
        let known = killer_by_slug(&killer.selected);
        let s: KillerStats = killer.selected_stats();
        let color = |c: &str, fallback: &str| {
            if is_hex_color(c) { c.to_ascii_uppercase() } else { fallback.to_string() }
        };
        Self {
            title: overlay.title.clone(),
            accent: color(&overlay.accent_color, DEFAULT_ACCENT),
            scale: overlay.scale,
            tile_opacity: overlay.tile_opacity,
            tiles: overlay.tiles,
            portrait: overlay.show_portrait && known.is_some(),
            portrait_frame: overlay.portrait_frame,
            portrait_color: color(&overlay.portrait_color, DEFAULT_PORTRAIT_COLOR),
            name: known.map(|k| k.name.to_string()).unwrap_or_default(),
            slug: known.map(|k| k.slug.to_string()).unwrap_or_default(),
            current: s.current,
            pb: s.pb,
            total: s.total,
            four_k: s.four_k,
            kills: s.kills,
            avg: s.average_label(),
            four_k_rate: s.four_k_percent(),
        }
    }
}

impl Default for KillerOverlayView {
    fn default() -> Self {
        Self::new(&KillerSnapshot::default(), &KillerOverlaySettings::default())
    }
}

/// Which side a player has in the current round of the 1v1 timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DuelRole {
    Survivor,
    Killer,
}

/// One player panel of the 1v1 timer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuelPlayerView {
    /// The typed name (or the default if it is empty).
    pub name: String,
    /// `None` once the match is complete (both have played both roles).
    pub role: Option<DuelRole>,
    /// Saved survivor time in milliseconds.
    pub time_ms: Option<u64>,
    /// Series score, including the current match if it is complete.
    pub wins: u32,
    /// Won the current (complete) match.
    pub winner: bool,
}

/// The data of the 1v1 timer overlay: its look, the two players and the timer.
///
/// ```json
/// {
///   "title": "1v1 Timer", "accent": "#00FBFF", "scale": 1.0, "tile_opacity": 0.85,
///   "tiles": { "role": true, "time": true, "wins": true },
///   "players": [
///     { "name": "You", "role": "killer", "time_ms": 91230, "wins": 1, "winner": false },
///     { "name": "Opponent", "role": "survivor", "time_ms": null, "wins": 0, "winner": false }
///   ],
///   "phase": "running", "base_ms": 0, "started_unix_ms": 1767000000000,
///   "status": "Round 2 · live", "complete": false, "winner": null
/// }
/// ```
///
/// The timer is not sent as a ticking number: while `phase` is `running` the page shows
/// `base_ms + (now - started_unix_ms)`, otherwise `base_ms`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DuelOverlayView {
    pub title: String,
    /// `#RRGGBB`, validated (safe to put into CSS).
    pub accent: String,
    pub scale: f64,
    pub tile_opacity: f64,
    pub tiles: DuelTiles,
    pub players: [DuelPlayerView; PLAYERS],
    pub phase: TimerPhase,
    /// The frozen time (`stopped`) or the time before the running stretch (`running`).
    pub base_ms: u64,
    /// Wall-clock start (ms since 1970) of the running stretch.
    pub started_unix_ms: Option<u64>,
    /// One line under the timer, e.g. `Round 1 · ready` or `You wins by 12.34s`.
    pub status: String,
    /// Both players have a saved time.
    pub complete: bool,
    /// Index (0 or 1) of the player who won the complete match; `null` for a tie or an open match.
    pub winner: Option<usize>,
}

impl DuelOverlayView {
    pub fn new(duel: &DuelSnapshot, overlay: &DuelOverlaySettings) -> Self {
        let complete = duel.is_complete();
        let winner = duel.winner();
        let players = std::array::from_fn(|i| DuelPlayerView {
            name: overlay.player_name(i).to_string(),
            role: if complete {
                None
            } else if i == duel.survivor {
                Some(DuelRole::Survivor)
            } else {
                Some(DuelRole::Killer)
            },
            time_ms: duel.times[i],
            wins: duel.wins[i],
            winner: winner == Some(i),
        });
        let status = match (duel.phase, complete) {
            (TimerPhase::Running, _) => format!("Round {} · live", duel.round()),
            (TimerPhase::Stopped, _) => "Stopped · save the time".to_string(),
            (TimerPhase::Idle, true) => match (winner, duel.margin_ms()) {
                (Some(w), Some(margin)) => {
                    format!("{} wins by {}", overlay.player_name(w), format_margin(margin))
                }
                _ => "It's a tie".to_string(),
            },
            (TimerPhase::Idle, false) => format!("Round {} · ready", duel.round()),
        };
        Self {
            title: overlay.title.clone(),
            accent: if is_hex_color(&overlay.accent_color) {
                overlay.accent_color.to_ascii_uppercase()
            } else {
                DEFAULT_ACCENT.to_string()
            },
            scale: overlay.scale,
            tile_opacity: overlay.tile_opacity,
            tiles: overlay.tiles,
            players,
            phase: duel.phase,
            base_ms: duel.base_ms,
            started_unix_ms: duel.started.map(|c| c.unix_ms),
            status,
            complete,
            winner,
        }
    }
}

impl Default for DuelOverlayView {
    fn default() -> Self {
        Self::new(&DuelSnapshot::default(), &DuelOverlaySettings::default())
    }
}

/// One card of the killer randomizer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RandomizerCard {
    /// The portrait is `/assets/killers/<slug>.webp`.
    pub slug: String,
    /// Name without the leading "The ", e.g. `Nurse`.
    pub name: String,
}

/// The data of the killer randomizer overlay: its look, the cards and the spin.
///
/// ```json
/// {
///   "accent": "#FF2D2D", "scale": 1.0, "tile_opacity": 0.85,
///   "reel": [{ "slug": "the-nurse", "name": "Nurse" }, …],
///   "start": 2, "target": 42, "started_unix_ms": 1767000000000, "spin_ms": 6000
/// }
/// ```
///
/// The page moves the reel by itself from card `start` to card `target` (same curve as
/// `RandomizerModel::position`). `started_unix_ms` is `null` before the first spin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RandomizerOverlayView {
    /// `#RRGGBB`, validated (safe to put into CSS).
    pub accent: String,
    pub scale: f64,
    pub tile_opacity: f64,
    pub reel: Vec<RandomizerCard>,
    pub start: usize,
    pub target: usize,
    pub started_unix_ms: Option<u64>,
    pub spin_ms: u64,
}

impl RandomizerOverlayView {
    pub fn new(randomizer: &RandomizerSnapshot, overlay: &RandomizerOverlaySettings) -> Self {
        Self {
            accent: if is_hex_color(&overlay.accent_color) {
                overlay.accent_color.to_ascii_uppercase()
            } else {
                DEFAULT_RANDOMIZER_ACCENT.to_string()
            },
            scale: overlay.scale,
            tile_opacity: overlay.tile_opacity,
            reel: randomizer
                .reel()
                .iter()
                .map(|k| RandomizerCard { slug: k.slug.to_string(), name: k.short_name().to_string() })
                .collect(),
            start: randomizer.start(),
            target: randomizer.target(),
            started_unix_ms: randomizer.started().map(|c| c.unix_ms),
            spin_ms: SPIN_MS,
        }
    }
}

impl Default for RandomizerOverlayView {
    fn default() -> Self {
        Self::new(&RandomizerSnapshot::default(), &RandomizerOverlaySettings::default())
    }
}

/// What the OBS server pushes: the streak view with the other overlays' views next to it, so every
/// overlay page reads the same message. The streak fields stay at the top level (the streak page
/// does not know about the others), the killer view is the `killer` object, the 1v1 timer the `duel` object,
/// the killer randomizer the `randomizer` object.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AppView {
    #[serde(flatten)]
    pub streak: OverlayView,
    pub killer: KillerOverlayView,
    pub duel: DuelOverlayView,
    pub randomizer: RandomizerOverlayView,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::Stats;

    fn stats() -> StatsState {
        StatsState {
            lifetime: Stats { current: 5, pb: 7, total: 12, escapes: 11 },
            session: Stats { current: 1, pb: 2, total: 3, escapes: 2 },
        }
    }

    #[test]
    fn default_scope_is_lifetime() {
        let v = OverlayView::new(&stats(), &OverlaySettings::default());
        assert_eq!((v.current, v.pb, v.total, v.escapes, v.er), (5, 7, 12, 11, 92));
        assert_eq!(v.scope, StatScope::Lifetime);
    }

    #[test]
    fn session_scope_uses_session_numbers() {
        let o = OverlaySettings { stat_scope: StatScope::Session, ..Default::default() };
        let v = OverlayView::new(&stats(), &o);
        assert_eq!((v.current, v.pb, v.total, v.er), (1, 2, 3, 67));
    }

    #[test]
    fn json_shape_is_stable() {
        let v = OverlayView::new(&stats(), &OverlaySettings::default());
        let json = serde_json::to_value(&v).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "title": "Streak", "accent": "#00FBFF", "scale": 1.0, "tile_opacity": 0.85,
                "tiles": { "pb": true, "total": true, "er": true },
                "scope": "lifetime",
                "current": 5, "pb": 7, "total": 12, "escapes": 11, "er": 92
            })
        );
    }

    #[test]
    fn app_view_keeps_the_streak_fields_at_the_top_level() {
        let view = AppView::default();
        let json = serde_json::to_value(&view).unwrap();
        assert_eq!(json["current"], 0);
        assert_eq!(json["title"], "Streak");
        assert_eq!(json["killer"]["title"], "4K Streak");
        assert_eq!(json["killer"]["slug"], "the-trapper");
        assert!(json["killer"]["tiles"]["avg"].as_bool().unwrap());
        // round trip
        assert_eq!(serde_json::from_value::<AppView>(json).unwrap(), view);
    }

    #[test]
    fn duel_view_describes_the_round() {
        use crate::duel::{Clock, DuelAction, DuelModel};
        let settings = DuelOverlaySettings { player_one: "Taah".into(), player_two: " ".into(), ..Default::default() };
        let mut m = DuelModel::new();
        let v = DuelOverlayView::new(&m.snapshot(), &settings);
        assert_eq!((v.players[0].name.as_str(), v.players[1].name.as_str()), ("Taah", "Opponent"));
        assert_eq!((v.players[0].role, v.players[1].role), (Some(DuelRole::Survivor), Some(DuelRole::Killer)));
        assert_eq!((v.phase, v.status.as_str(), v.complete), (TimerPhase::Idle, "Round 1 · ready", false));
        assert_eq!(v.started_unix_ms, None);

        let clock = Clock::now();
        m.apply(DuelAction::Start, clock);
        let v = DuelOverlayView::new(&m.snapshot(), &settings);
        assert_eq!((v.phase, v.status.as_str(), v.started_unix_ms), (TimerPhase::Running, "Round 1 · live", Some(clock.unix_ms)));

        m.apply(DuelAction::Save, clock);
        let v = DuelOverlayView::new(&m.snapshot(), &settings);
        assert_eq!(v.players[0].time_ms, Some(0));
        assert_eq!((v.players[0].role, v.players[1].role), (Some(DuelRole::Killer), Some(DuelRole::Survivor)));
        assert_eq!(v.status, "Round 2 · ready");

        m.apply(DuelAction::Start, clock);
        m.apply(DuelAction::Stop, Clock { at: clock.at + std::time::Duration::from_millis(5_000), ..clock });
        assert_eq!(DuelOverlayView::new(&m.snapshot(), &settings).status, "Stopped · save the time");
        m.apply(DuelAction::Save, Clock { at: clock.at + std::time::Duration::from_millis(5_000), ..clock });
        let v = DuelOverlayView::new(&m.snapshot(), &settings);
        assert!(v.complete);
        assert_eq!((v.winner, v.players[1].winner, v.players[0].wins, v.players[1].wins), (Some(1), true, 0, 1));
        assert_eq!(v.players[0].role, None);
        assert_eq!(v.status, "Opponent wins by 5.00s");
    }

    #[test]
    fn duel_view_never_carries_invalid_colors() {
        let o = DuelOverlaySettings { accent_color: "red;}</style>".into(), ..Default::default() };
        assert_eq!(DuelOverlayView::new(&DuelSnapshot::default(), &o).accent, DEFAULT_ACCENT);
    }

    #[test]
    fn app_view_carries_the_duel_view() {
        let json = serde_json::to_value(AppView::default()).unwrap();
        assert_eq!(json["duel"]["title"], "1v1 Timer");
        assert_eq!(json["duel"]["phase"], "idle");
        assert_eq!(json["duel"]["players"][0]["role"], "survivor");
        assert_eq!(json["duel"]["players"][1]["role"], "killer");
        assert!(json["duel"]["started_unix_ms"].is_null());
        assert!(json["duel"]["tiles"]["wins"].as_bool().unwrap());
    }

    #[test]
    fn app_view_carries_the_randomizer_view() {
        let json = serde_json::to_value(AppView::default()).unwrap();
        let r = &json["randomizer"];
        assert_eq!(r["accent"], "#FF2D2D");
        assert_eq!(r["reel"][0], serde_json::json!({ "slug": "the-trapper", "name": "Trapper" }));
        assert_eq!((&r["start"], &r["target"]), (&2.into(), &2.into()));
        assert!(r["started_unix_ms"].is_null());
        let o = RandomizerOverlaySettings { accent_color: "red;}</style>".into(), ..Default::default() };
        assert_eq!(RandomizerOverlayView::new(&RandomizerSnapshot::default(), &o).accent, DEFAULT_RANDOMIZER_ACCENT);
    }

    #[test]
    fn killer_view_follows_the_selected_killer() {
        use crate::killer::KillerModel;
        let mut m = KillerModel::new();
        m.record(4);
        m.record(3);
        m.select("the-nurse");
        m.record(4);
        let v = KillerOverlayView::new(&m.snapshot(), &KillerOverlaySettings::default());
        assert_eq!((v.name.as_str(), v.slug.as_str()), ("The Nurse", "the-nurse"));
        assert_eq!((v.current, v.pb, v.total, v.four_k, v.kills), (1, 1, 1, 1, 4));
        assert_eq!((v.avg.as_str(), v.four_k_rate), ("4.0", 100));
        assert!(v.portrait);
        m.select("the-trapper");
        let v = KillerOverlayView::new(&m.snapshot(), &KillerOverlaySettings::default());
        assert_eq!((v.current, v.pb, v.total, v.avg.as_str(), v.four_k_rate), (0, 1, 2, "3.5", 50));
    }

    #[test]
    fn killer_view_never_carries_invalid_colors() {
        let o = KillerOverlaySettings {
            accent_color: "red;}</style>".into(),
            portrait_color: "url(x)".into(),
            show_portrait: false,
            ..Default::default()
        };
        let v = KillerOverlayView::new(&KillerSnapshot::default(), &o);
        assert_eq!(v.accent, DEFAULT_ACCENT);
        assert_eq!(v.portrait_color, DEFAULT_PORTRAIT_COLOR);
        assert!(!v.portrait);
    }

    #[test]
    fn invalid_accent_never_reaches_the_view() {
        let o = OverlaySettings { accent_color: "red;}</style>".into(), ..Default::default() };
        assert_eq!(OverlayView::new(&stats(), &o).accent, DEFAULT_ACCENT);
    }
}
