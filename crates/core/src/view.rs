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

use crate::killer::{KillerSnapshot, KillerStats};
use crate::killers::killer_by_slug;
use crate::settings::{
    DEFAULT_ACCENT, DEFAULT_PORTRAIT_COLOR, KillerOverlaySettings, KillerTiles, OverlaySettings, VisibleTiles,
    is_hex_color,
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

/// What the OBS server pushes: the streak view with the killer view next to it, so every overlay
/// page reads the same message. The streak fields stay at the top level (the streak page does not
/// know about the killer part), the killer view is the `killer` object.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AppView {
    #[serde(flatten)]
    pub streak: OverlayView,
    pub killer: KillerOverlayView,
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
