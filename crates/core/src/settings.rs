//! Settings (`config.toml`): hotkeys, server, overlay appearance/placement.
//!
//! All structs use `#[serde(default)]`: missing fields (older file, hand-edited file) fall
//! back to the defaults, unknown fields are ignored. Call [`Settings::sanitize`] after
//! loading or editing – it clamps values into valid ranges.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::action::Action;
use crate::killers::{KILLERS, Killer, is_killer_slug};
use crate::stats::StatScope;

/// Version of the `config.toml` layout. Bump on incompatible changes and add a migration
/// step in `Storage`.
pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

/// Size of the overlay window at scale 1.0 in physical-independent "design pixels". The bar
/// itself is only as wide as its content (the streak number grows with its digits; 640 px leave
/// room for a 3-digit streak and 4-digit totals); the rest stays transparent (and click-through).
pub const OVERLAY_BASE_WIDTH: u32 = 640;
pub const OVERLAY_BASE_HEIGHT: u32 = 110;

/// Size of the killer overlay window at scale 1.0: the streak bar plus the killer portrait.
pub const KILLER_OVERLAY_BASE_WIDTH: u32 = 740;
pub const KILLER_OVERLAY_BASE_HEIGHT: u32 = 110;

/// Size of the 1v1 timer overlay window at scale 1.0: player, timer, player side by side.
pub const DUEL_OVERLAY_BASE_WIDTH: u32 = 860;
pub const DUEL_OVERLAY_BASE_HEIGHT: u32 = 124;

/// Size of the killer randomizer window at scale 1.0: five killer cards with the arrow above them.
pub const RANDOMIZER_OVERLAY_BASE_WIDTH: u32 = 680;
pub const RANDOMIZER_OVERLAY_BASE_HEIGHT: u32 = 190;

pub const DEFAULT_ACCENT: &str = "#00FBFF";
pub const DEFAULT_TITLE: &str = "Streak";
/// Default colour of the killer randomizer's arrow (and of the frame around the drawn killer).
pub const DEFAULT_RANDOMIZER_ACCENT: &str = "#FF2D2D";
/// Default title of the killer overlay: its streak counts 4K matches.
pub const DEFAULT_KILLER_TITLE: &str = "4K Streak";
/// Fill behind the killer portrait when it sits in a circle (same as DBDRanked).
pub const DEFAULT_PORTRAIT_COLOR: &str = "#161214";
/// Default title of the first versions (always upper-case), see [`OverlaySettings::upgrade_legacy_title`].
const LEGACY_DEFAULT_TITLE: &str = "STREAK";
/// Default title of the 1v1 timer overlay.
pub const DEFAULT_DUEL_TITLE: &str = "1v1 Timer";
/// Default player names of the 1v1 timer overlay.
pub const DEFAULT_PLAYER_ONE: &str = "You";
pub const DEFAULT_PLAYER_TWO: &str = "Opponent";
pub const MAX_TITLE_CHARS: usize = 24;
/// Longest player name (the overlay has room for about this many wide letters).
pub const MAX_NAME_CHARS: usize = 16;
pub const MIN_SCALE: f64 = 0.5;
pub const MAX_SCALE: f64 = 3.0;
/// Default port of the OBS server (same as `server::DEFAULT_PORT`).
pub const DEFAULT_SERVER_PORT: u16 = 47823;

/// Default hotkey of an action as `KeyCombo` string (`""` = none).
///
/// Chosen not to collide with DBD's default keys (WASD, Shift, Ctrl, Space, E, Q, F, 1-4 …)
/// and avoid combos with Windows meaning (Shift+F10 = context menu): Shift+F5…F9 for the
/// counter actions, Shift+F11/F12 for the overlay, Ctrl+Shift+F5 for the (undoable but
/// "bigger") session reset. The killer streak overlay uses the same keys with another
/// modifier: Ctrl+Alt+F5…F9 for 4K…0K, Ctrl+Alt+F10 for its undo and Ctrl+Shift+F11/F12
/// for its overlay. The 1v1 timer is the exception for the two keys pressed most often: plain F5 (start) and
/// F6 (stop). Save, discard, switch survivor, new match, lock and show use Alt+Shift+F7…F12.
/// The killer randomizer has Ctrl+Shift+F7 (spin), F8 (lock) and F9 (show). They are only strings here – the app validates them with
/// `hotkeys::KeyCombo` and reports conflicts.
pub const fn default_hotkey(action: Action) -> &'static str {
    match action {
        Action::Escape => "Shift+F5",
        Action::Death => "Shift+F6",
        Action::Undo => "Shift+F7",
        Action::StreakPlus => "Shift+F8",
        Action::StreakMinus => "Shift+F9",
        Action::ResetSession => "Ctrl+Shift+F5",
        Action::ToggleOverlayLock => "Shift+F11",
        Action::ToggleOverlayVisible => "Shift+F12",
        Action::Killer4K => "Ctrl+Alt+F5",
        Action::Killer3K => "Ctrl+Alt+F6",
        Action::Killer2K => "Ctrl+Alt+F7",
        Action::Killer1K => "Ctrl+Alt+F8",
        Action::Killer0K => "Ctrl+Alt+F9",
        Action::KillerUndo => "Ctrl+Alt+F10",
        Action::ToggleKillerOverlayLock => "Ctrl+Shift+F11",
        Action::ToggleKillerOverlayVisible => "Ctrl+Shift+F12",
        Action::DuelStart => "F5",
        Action::DuelStop => "F6",
        Action::DuelSave => "Alt+Shift+F7",
        Action::DuelDiscard => "Alt+Shift+F8",
        Action::DuelSwap => "Alt+Shift+F9",
        Action::DuelNewMatch => "Alt+Shift+F10",
        Action::ToggleDuelOverlayLock => "Alt+Shift+F11",
        Action::ToggleDuelOverlayVisible => "Alt+Shift+F12",
        Action::RandomizerSpin => "Ctrl+Shift+F7",
        Action::ToggleRandomizerOverlayLock => "Ctrl+Shift+F8",
        Action::ToggleRandomizerOverlayVisible => "Ctrl+Shift+F9",
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema_version: u32,
    /// Action -> key combo string. Missing actions get their default on `sanitize`;
    /// an empty string means "no hotkey".
    pub hotkeys: BTreeMap<Action, String>,
    pub server: ServerSettings,
    pub overlay: OverlaySettings,
    /// The killer streak overlay (own look, position, lock and visibility).
    pub killer_overlay: KillerOverlaySettings,
    /// The 1v1 timer overlay (player names, own look, position, lock and visibility).
    pub duel_overlay: DuelOverlaySettings,
    /// The killer randomizer overlay (own look, position, lock and visibility).
    pub randomizer_overlay: RandomizerOverlaySettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            hotkeys: Action::ALL.into_iter().map(|a| (a, default_hotkey(a).to_string())).collect(),
            server: ServerSettings::default(),
            overlay: OverlaySettings::default(),
            killer_overlay: KillerOverlaySettings::default(),
            duel_overlay: DuelOverlaySettings::default(),
            randomizer_overlay: RandomizerOverlaySettings::default(),
        }
    }
}

impl Settings {
    /// The configured combo string of an action; `None` if unbound (empty).
    pub fn hotkey(&self, action: Action) -> Option<&str> {
        self.hotkeys.get(&action).map(|s| s.trim()).filter(|s| !s.is_empty())
    }

    /// Binds (or, with `None`, unbinds) an action.
    pub fn set_hotkey(&mut self, action: Action, combo: Option<String>) {
        self.hotkeys.insert(action, combo.unwrap_or_default());
    }

    /// All bound actions with their combo strings, in `Action::ALL` order.
    pub fn bound_hotkeys(&self) -> Vec<(Action, &str)> {
        Action::ALL.into_iter().filter_map(|a| self.hotkey(a).map(|c| (a, c))).collect()
    }

    /// Clamps everything into valid ranges and fills in missing hotkey entries.
    pub fn sanitize(&mut self) {
        self.schema_version = SETTINGS_SCHEMA_VERSION;
        for a in Action::ALL {
            self.hotkeys.entry(a).or_insert_with(|| default_hotkey(a).to_string());
        }
        for v in self.hotkeys.values_mut() {
            *v = v.trim().to_string();
        }
        self.server.sanitize();
        self.overlay.sanitize();
        self.killer_overlay.sanitize();
        self.duel_overlay.sanitize();
        self.randomizer_overlay.sanitize();
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerSettings {
    pub port: u16,
    /// Optional access token for `/ws` and `/api/*` (see `server::Security`).
    pub token: Option<String>,
}

impl Default for ServerSettings {
    fn default() -> Self {
        Self { port: DEFAULT_SERVER_PORT, token: None }
    }
}

impl ServerSettings {
    fn sanitize(&mut self) {
        if self.port == 0 {
            self.port = DEFAULT_SERVER_PORT;
        }
        if self.token.as_deref().is_some_and(|t| t.trim().is_empty()) {
            self.token = None;
        }
    }
}

/// Which badges (pills) next to the big streak number are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VisibleTiles {
    pub pb: bool,
    pub total: bool,
    pub er: bool,
}

impl Default for VisibleTiles {
    fn default() -> Self {
        Self { pb: true, total: true, er: true }
    }
}

/// Where the on-screen overlay sits. Coordinates are **physical pixels** in the virtual
/// screen (what `SetWindowPos`/`GetWindowRect` use), top-left of the window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayPosition {
    pub x: i32,
    pub y: i32,
    /// The monitor the window was on when saved. Lets the app restore the window to the same
    /// monitor even if monitor positions changed, and fall back sensibly if it is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor: Option<MonitorHint>,
}

/// Identity and geometry of a monitor at save time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorHint {
    /// Win32 device name, e.g. `\\.\DISPLAY2`.
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlaySettings {
    /// Title above the badges, shown exactly as typed.
    pub title: String,
    /// Accent colour as `#RRGGBB`.
    pub accent_color: String,
    /// Scale factor, 0.5 … 3.0 (applies to the web overlay and the on-screen window).
    pub scale: f64,
    /// Opacity of the slanted bar behind number, title and badges, 0.0 … 1.0.
    pub tile_opacity: f64,
    pub tiles: VisibleTiles,
    /// Which statistics are shown (default: lifetime).
    pub stat_scope: StatScope,
    /// Saved window position of the on-screen overlay; `None` = never moved (use default spot).
    pub position: Option<OverlayPosition>,
    /// Locked = click-through and fixed, unlocked = movable.
    pub locked: bool,
    /// On-screen overlay shown. (Does not affect the OBS browser source.)
    pub visible: bool,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        Self {
            title: DEFAULT_TITLE.to_string(),
            accent_color: DEFAULT_ACCENT.to_string(),
            scale: 1.0,
            tile_opacity: 0.85,
            tiles: VisibleTiles::default(),
            stat_scope: StatScope::Lifetime,
            position: None,
            locked: true,
            visible: true,
        }
    }
}

impl OverlaySettings {
    /// Window size in physical pixels for the current scale at `dpi_scale`
    /// (1.0 = 96 dpi, 1.25 = 125 %), rounded up.
    pub fn window_size_px(&self, dpi_scale: f64) -> (u32, u32) {
        let f = self.scale * dpi_scale.max(0.1);
        (
            (f64::from(OVERLAY_BASE_WIDTH) * f).ceil() as u32,
            (f64::from(OVERLAY_BASE_HEIGHT) * f).ceil() as u32,
        )
    }

    /// Replaces the old upper-case default title with [`DEFAULT_TITLE`] (call when loading a file).
    pub fn upgrade_legacy_title(&mut self) {
        if self.title.trim() == LEGACY_DEFAULT_TITLE {
            self.title = DEFAULT_TITLE.to_string();
        }
    }

    pub fn sanitize(&mut self) {
        let t: String = self.title.trim().chars().filter(|c| !c.is_control()).take(MAX_TITLE_CHARS).collect();
        self.title = t;
        if !is_hex_color(&self.accent_color) {
            self.accent_color = DEFAULT_ACCENT.to_string();
        } else {
            self.accent_color = self.accent_color.to_ascii_uppercase();
        }
        self.scale = clamp_finite(self.scale, MIN_SCALE, MAX_SCALE, 1.0);
        self.tile_opacity = clamp_finite(self.tile_opacity, 0.0, 1.0, 0.85);
    }
}

/// Which badges next to the big killer streak number are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KillerTiles {
    /// Best streak.
    pub pb: bool,
    /// Number of matches.
    pub total: bool,
    /// Average kills per match.
    pub avg: bool,
}

impl Default for KillerTiles {
    fn default() -> Self {
        Self { pb: true, total: true, avg: true }
    }
}

/// Look and placement of the killer streak overlay. Same bar as the streak overlay, plus the
/// portrait of the selected killer on the right.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KillerOverlaySettings {
    /// Title above the badges, shown exactly as typed.
    pub title: String,
    /// Accent colour as `#RRGGBB`.
    pub accent_color: String,
    /// Scale factor, 0.5 … 3.0 (applies to the web overlay and the on-screen window).
    pub scale: f64,
    /// Opacity of the slanted bar, 0.0 … 1.0.
    pub tile_opacity: f64,
    pub tiles: KillerTiles,
    /// Show the portrait of the selected killer.
    pub show_portrait: bool,
    /// Portrait sits in a circle with a fill colour and a thin border (off: the bare portrait).
    pub portrait_frame: bool,
    /// Fill behind the portrait when the circle is on, as `#RRGGBB`.
    pub portrait_color: String,
    /// Saved window position of the on-screen overlay; `None` = never moved (use default spot).
    pub position: Option<OverlayPosition>,
    /// Locked = click-through and fixed, unlocked = movable.
    pub locked: bool,
    /// On-screen overlay shown. (Does not affect the OBS browser source.)
    pub visible: bool,
}

impl Default for KillerOverlaySettings {
    fn default() -> Self {
        Self {
            title: DEFAULT_KILLER_TITLE.to_string(),
            accent_color: DEFAULT_ACCENT.to_string(),
            scale: 1.0,
            tile_opacity: 0.85,
            tiles: KillerTiles::default(),
            show_portrait: true,
            portrait_frame: true,
            portrait_color: DEFAULT_PORTRAIT_COLOR.to_string(),
            position: None,
            locked: true,
            // Off until the user turns it on: a second bar must not appear on top of the streak
            // overlay of an existing installation after an update.
            visible: false,
        }
    }
}

impl KillerOverlaySettings {
    /// Window size in physical pixels for the current scale at `dpi_scale`, rounded up.
    pub fn window_size_px(&self, dpi_scale: f64) -> (u32, u32) {
        let f = self.scale * dpi_scale.max(0.1);
        (
            (f64::from(KILLER_OVERLAY_BASE_WIDTH) * f).ceil() as u32,
            (f64::from(KILLER_OVERLAY_BASE_HEIGHT) * f).ceil() as u32,
        )
    }

    pub fn sanitize(&mut self) {
        let t: String = self.title.trim().chars().filter(|c| !c.is_control()).take(MAX_TITLE_CHARS).collect();
        self.title = t;
        self.accent_color = normalized_hex(&self.accent_color, DEFAULT_ACCENT);
        self.portrait_color = normalized_hex(&self.portrait_color, DEFAULT_PORTRAIT_COLOR);
        self.scale = clamp_finite(self.scale, MIN_SCALE, MAX_SCALE, 1.0);
        self.tile_opacity = clamp_finite(self.tile_opacity, 0.0, 1.0, 0.85);
    }
}

/// Which badges of the player panels of the 1v1 timer are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DuelTiles {
    /// "Survivor" / "Killer" next to the name.
    pub role: bool,
    /// The saved survivor time.
    pub time: bool,
    /// Wins of the series, next to the name.
    pub wins: bool,
}

impl Default for DuelTiles {
    fn default() -> Self {
        Self { role: true, time: true, wins: true }
    }
}

/// Look, player names and placement of the 1v1 timer overlay: player, big timer, player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DuelOverlaySettings {
    /// Small heading above the timer, shown exactly as typed.
    pub title: String,
    /// Name of the first player (you).
    pub player_one: String,
    /// Name of the second player (the opponent).
    pub player_two: String,
    /// Accent colour as `#RRGGBB`.
    pub accent_color: String,
    /// Scale factor, 0.5 … 3.0 (applies to the web overlay and the on-screen window).
    pub scale: f64,
    /// Opacity of the slanted bar, 0.0 … 1.0.
    pub tile_opacity: f64,
    pub tiles: DuelTiles,
    /// Saved window position of the on-screen overlay; `None` = never moved (use default spot).
    pub position: Option<OverlayPosition>,
    /// Locked = click-through and fixed, unlocked = movable.
    pub locked: bool,
    /// On-screen overlay shown. (Does not affect the OBS browser source.)
    pub visible: bool,
}

impl Default for DuelOverlaySettings {
    fn default() -> Self {
        Self {
            title: DEFAULT_DUEL_TITLE.to_string(),
            player_one: DEFAULT_PLAYER_ONE.to_string(),
            player_two: DEFAULT_PLAYER_TWO.to_string(),
            accent_color: DEFAULT_ACCENT.to_string(),
            scale: 1.0,
            tile_opacity: 0.85,
            tiles: DuelTiles::default(),
            position: None,
            locked: true,
            // Off until the user turns it on: a new bar must not appear on top of the other
            // overlays of an existing installation after an update.
            visible: false,
        }
    }
}

impl DuelOverlaySettings {
    /// Window size in physical pixels for the current scale at `dpi_scale`, rounded up.
    pub fn window_size_px(&self, dpi_scale: f64) -> (u32, u32) {
        let f = self.scale * dpi_scale.max(0.1);
        (
            (f64::from(DUEL_OVERLAY_BASE_WIDTH) * f).ceil() as u32,
            (f64::from(DUEL_OVERLAY_BASE_HEIGHT) * f).ceil() as u32,
        )
    }

    /// Name of player `index` (0 or 1) as shown: the typed name, or the default if it is empty.
    pub fn player_name(&self, index: usize) -> &str {
        let (typed, default) = if index == 0 {
            (&self.player_one, DEFAULT_PLAYER_ONE)
        } else {
            (&self.player_two, DEFAULT_PLAYER_TWO)
        };
        if typed.trim().is_empty() { default } else { typed }
    }

    pub fn sanitize(&mut self) {
        let clean = |s: &str, max: usize| -> String {
            s.trim().chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_string()
        };
        self.title = clean(&self.title, MAX_TITLE_CHARS);
        self.player_one = clean(&self.player_one, MAX_NAME_CHARS);
        self.player_two = clean(&self.player_two, MAX_NAME_CHARS);
        self.accent_color = normalized_hex(&self.accent_color, DEFAULT_ACCENT);
        self.scale = clamp_finite(self.scale, MIN_SCALE, MAX_SCALE, 1.0);
        self.tile_opacity = clamp_finite(self.tile_opacity, 0.0, 1.0, 0.85);
    }
}

/// Look and placement of the killer randomizer overlay: five killer cards under an arrow.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RandomizerOverlaySettings {
    /// Colour of the arrow and of the frame around the drawn killer, as `#RRGGBB`.
    pub accent_color: String,
    /// Scale factor, 0.5 … 3.0 (applies to the web overlay and the on-screen window).
    pub scale: f64,
    /// Opacity of the card backgrounds, 0.0 … 1.0.
    pub tile_opacity: f64,
    /// Killers (slugs) that are switched off: never drawn. A killer added by an update is on.
    pub disabled_killers: BTreeSet<String>,
    /// Saved window position of the on-screen overlay; `None` = never moved (use default spot).
    pub position: Option<OverlayPosition>,
    /// Locked = click-through and fixed, unlocked = movable.
    pub locked: bool,
    /// On-screen overlay shown. (Does not affect the OBS browser source.)
    pub visible: bool,
}

impl Default for RandomizerOverlaySettings {
    fn default() -> Self {
        Self {
            accent_color: DEFAULT_RANDOMIZER_ACCENT.to_string(),
            scale: 1.0,
            tile_opacity: 0.85,
            disabled_killers: BTreeSet::new(),
            position: None,
            locked: true,
            // Off until the user turns it on, like the other overlays that came with an update.
            visible: false,
        }
    }
}

impl RandomizerOverlaySettings {
    pub fn is_killer_enabled(&self, slug: &str) -> bool {
        !self.disabled_killers.contains(slug)
    }

    pub fn toggle_killer(&mut self, slug: &str) {
        if !self.disabled_killers.remove(slug) {
            self.disabled_killers.insert(slug.to_string());
        }
    }

    pub fn set_all_killers(&mut self, enabled: bool) {
        self.disabled_killers =
            if enabled { BTreeSet::new() } else { KILLERS.iter().map(|k| k.slug.to_string()).collect() };
    }

    /// The killers a spin can land on.
    pub fn enabled_killers(&self) -> Vec<&'static Killer> {
        KILLERS.iter().filter(|k| self.is_killer_enabled(k.slug)).collect()
    }

    pub fn sanitize(&mut self) {
        self.accent_color = normalized_hex(&self.accent_color, DEFAULT_RANDOMIZER_ACCENT);
        self.disabled_killers.retain(|slug| is_killer_slug(slug));
        self.scale = clamp_finite(self.scale, MIN_SCALE, MAX_SCALE, 1.0);
        self.tile_opacity = clamp_finite(self.tile_opacity, 0.0, 1.0, 0.85);
    }
}

/// `#RRGGBB` in upper case, or `fallback` if `s` is not a valid colour.
fn normalized_hex(s: &str, fallback: &str) -> String {
    if is_hex_color(s) { s.to_ascii_uppercase() } else { fallback.to_string() }
}

fn clamp_finite(v: f64, min: f64, max: f64, fallback: f64) -> f64 {
    if v.is_finite() { v.clamp(min, max) } else { fallback }
}

/// `#RRGGBB` (exactly six hex digits).
pub fn is_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn killer_overlay_defaults_and_sanitize() {
        let mut k = KillerOverlaySettings::default();
        assert_eq!(k.title, "4K Streak");
        assert!(k.show_portrait && k.portrait_frame && k.locked);
        assert_eq!(k.window_size_px(1.0), (740, 110));
        k.scale = f64::INFINITY;
        k.tile_opacity = 5.0;
        k.accent_color = "javascript:alert(1)".into();
        k.portrait_color = "#abcdef".into();
        k.title = format!("  {}\n", "x".repeat(100));
        k.sanitize();
        assert_eq!(k.scale, 1.0);
        assert_eq!(k.tile_opacity, 1.0);
        assert_eq!(k.accent_color, DEFAULT_ACCENT);
        assert_eq!(k.portrait_color, "#ABCDEF");
        assert_eq!(k.title.chars().count(), MAX_TITLE_CHARS);
    }

    #[test]
    fn duel_overlay_defaults_and_sanitize() {
        let mut d = DuelOverlaySettings::default();
        assert_eq!((d.title.as_str(), d.player_one.as_str(), d.player_two.as_str()), ("1v1 Timer", "You", "Opponent"));
        assert!(d.locked && !d.visible, "hidden until the user turns it on");
        assert_eq!(d.window_size_px(1.0), (860, 124));
        d.scale = f64::NAN;
        d.accent_color = "url(x)".into();
        d.player_one = format!("  {}\n", "x".repeat(60));
        d.player_two = "   ".into();
        d.sanitize();
        assert_eq!(d.scale, 1.0);
        assert_eq!(d.accent_color, DEFAULT_ACCENT);
        assert_eq!(d.player_one.chars().count(), MAX_NAME_CHARS);
        assert_eq!(d.player_two, "");
        assert_eq!(d.player_name(1), "Opponent", "an empty name falls back to the default");
        assert_eq!(d.player_name(0).chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn randomizer_overlay_defaults_and_sanitize() {
        let s: Settings = toml::from_str("[overlay]\ntitle = \"RUN\"\n").unwrap();
        let mut r = s.randomizer_overlay;
        assert_eq!(r, RandomizerOverlaySettings::default());
        assert!(r.locked && !r.visible, "an update must not pop up a new overlay");
        r.scale = f64::NAN;
        r.tile_opacity = -1.0;
        r.accent_color = "url(x)".into();
        r.sanitize();
        assert_eq!((r.scale, r.tile_opacity, r.accent_color.as_str()), (1.0, 0.0, "#FF2D2D"));
    }

    #[test]
    fn randomizer_killers_can_be_switched_off() {
        let mut s = Settings::default();
        let r = &mut s.randomizer_overlay;
        assert_eq!(r.enabled_killers().len(), KILLERS.len(), "all on by default");
        r.toggle_killer("the-nurse");
        r.disabled_killers.insert("nobody".into());
        r.sanitize();
        assert!(!r.is_killer_enabled("the-nurse") && r.is_killer_enabled("the-trapper"));
        assert_eq!(r.disabled_killers.len(), 1, "unknown killers are dropped");
        // survives config.toml, also next to a saved window position
        s.randomizer_overlay.position = Some(OverlayPosition { x: 1, y: 2, monitor: None });
        let back: Settings = toml::from_str(&toml::to_string_pretty(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        let r = &mut s.randomizer_overlay;
        r.toggle_killer("the-nurse");
        assert!(r.is_killer_enabled("the-nurse"));
        r.set_all_killers(false);
        assert!(r.enabled_killers().is_empty());
        r.set_all_killers(true);
        assert_eq!(r.enabled_killers().len(), KILLERS.len());
    }

    #[test]
    fn old_config_without_a_duel_section_gets_the_defaults() {
        let s: Settings = toml::from_str("[overlay]\ntitle = \"RUN\"\n").unwrap();
        assert_eq!(s.duel_overlay, DuelOverlaySettings::default());
        assert!(!s.duel_overlay.visible, "an update must not pop up a new overlay");
    }

    #[test]
    fn old_config_without_a_killer_section_gets_the_defaults() {
        let s: Settings = toml::from_str("[overlay]\ntitle = \"RUN\"\n").unwrap();
        assert_eq!(s.overlay.title, "RUN");
        assert_eq!(s.killer_overlay, KillerOverlaySettings::default());
        assert!(!s.killer_overlay.visible, "an update must not pop up a second overlay");
    }

    #[test]
    fn defaults_have_a_hotkey_for_every_action_and_no_duplicates() {
        let s = Settings::default();
        let mut seen = std::collections::HashSet::new();
        for a in Action::ALL {
            let c = s.hotkey(a).expect("default hotkey");
            assert!(seen.insert(c.to_string()), "duplicate default hotkey {c}");
        }
    }

    #[test]
    fn default_hotkeys_do_not_use_plain_game_keys() {
        for a in Action::ALL {
            let c = default_hotkey(a);
            // The 1v1 timer's start and stop are plain F-keys on purpose; everything else needs a modifier.
            let plain_f_key = matches!(a, Action::DuelStart | Action::DuelStop) && c.starts_with('F');
            assert!(c.contains("+F") || plain_f_key, "{c} should be a modifier + F-key combination");
        }
    }

    #[test]
    fn sanitize_clamps_and_repairs() {
        let mut s = Settings::default();
        s.overlay.scale = 99.0;
        s.overlay.tile_opacity = f64::NAN;
        s.overlay.accent_color = "red; background:url(x)".into();
        s.overlay.title = format!("  {}\n", "x".repeat(100));
        s.server.port = 0;
        s.server.token = Some("   ".into());
        s.hotkeys.remove(&Action::Undo);
        s.hotkeys.insert(Action::Escape, "  Shift+F1 ".into());
        s.sanitize();
        assert_eq!(s.overlay.scale, MAX_SCALE);
        assert_eq!(s.overlay.tile_opacity, 0.85);
        assert_eq!(s.overlay.accent_color, DEFAULT_ACCENT);
        assert_eq!(s.overlay.title.chars().count(), MAX_TITLE_CHARS);
        assert_eq!(s.server.port, DEFAULT_SERVER_PORT);
        assert_eq!(s.server.token, None);
        assert_eq!(s.hotkey(Action::Undo), Some("Shift+F7"));
        assert_eq!(s.hotkey(Action::Escape), Some("Shift+F1"));
    }

    #[test]
    fn empty_hotkey_means_unbound() {
        let mut s = Settings::default();
        s.set_hotkey(Action::Death, None);
        s.sanitize();
        assert_eq!(s.hotkey(Action::Death), None, "sanitize must not resurrect an explicit unbind");
        assert_eq!(s.bound_hotkeys().len(), Action::ALL.len() - 1);
    }

    #[test]
    fn legacy_upper_case_default_title_is_upgraded() {
        let mut o = OverlaySettings { title: "STREAK".into(), ..Default::default() };
        o.sanitize();
        assert_eq!(o.title, "STREAK", "typing it in the app must stay possible");
        o.upgrade_legacy_title();
        assert_eq!(o.title, "Streak");
        o.title = "STREAK RUN".into();
        o.upgrade_legacy_title();
        assert_eq!(o.title, "STREAK RUN");
    }

    #[test]
    fn hex_color_check() {
        assert!(is_hex_color("#00fbff"));
        assert!(is_hex_color("#00FBFF"));
        assert!(!is_hex_color("00FBFF"));
        assert!(!is_hex_color("#00FBF"));
        assert!(!is_hex_color("#00FBFG"));
        assert!(!is_hex_color("#ÄÄÄ"));
    }

    #[test]
    fn accent_is_normalized_to_upper_case() {
        let mut o = OverlaySettings { accent_color: "#1fe5f2".into(), ..Default::default() };
        o.sanitize();
        assert_eq!(o.accent_color, "#1FE5F2");
    }

    #[test]
    fn window_size_follows_scale_and_dpi() {
        let mut o = OverlaySettings::default();
        assert_eq!(o.window_size_px(1.0), (640, 110));
        assert_eq!(o.window_size_px(1.25), (800, 138)); // 137.5 rounded up
        o.scale = 2.0;
        assert_eq!(o.window_size_px(1.0), (1280, 220));
    }
}
