//! Dark theme in the look of the TaahAce component library: zinc greys, ember-orange accent
//! (`#E07A2C`), borderless buttons, layered surfaces. Applied on top of gpui-component's default
//! dark theme; every colour of our own widgets comes from here, too.
//!
//! Layering (darkest to lightest): `BG` (window) < `SIDEBAR` < `INSET` (controls, tiles inside a
//! card) < `SURFACE` (cards) < `HOVER` (hover / pressed) — like `paper` / `paper-deep` /
//! `surface-muted` / `mist` in the library's `tokens.css`.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

// ---- zinc greys (Tailwind zinc scale) ----
pub const BG: u32 = 0x09090B; // zinc-950
pub const SIDEBAR: u32 = 0x0F0F11;
pub const INSET: u32 = 0x111113;
pub const SURFACE: u32 = 0x18181B; // zinc-900
pub const HOVER: u32 = 0x27272A; // zinc-800
pub const BORDER: u32 = 0x27272A; // zinc-800, hairlines and dividers
pub const LINE: u32 = 0x3F3F46; // zinc-700, input borders
pub const TEXT: u32 = 0xF4F4F5; // zinc-100
pub const TEXT_SOFT: u32 = 0xA1A1AA; // zinc-400
pub const MUTED: u32 = 0x71717A; // zinc-500

// ---- accent (ember orange, same values as the component library) ----
pub const ACCENT: u32 = 0xE07A2C;
pub const ACCENT_HOT: u32 = 0xC96A22;
pub const ON_ACCENT: u32 = 0x1A120C;
pub const ACCENT_TEXT: u32 = 0xF0B27A;
/// Tinted background for selected items / soft accent badges (22 % accent over the surface).
pub const ACCENT_SOFT: u32 = 0x3B2618;

// ---- status ----
pub const DANGER: u32 = 0xF07171;
pub const DANGER_SOFT: u32 = 0x3A1A1C;
pub const SUCCESS: u32 = 0x6FD39A;
pub const SUCCESS_SOFT: u32 = 0x163A28;
pub const WARN: u32 = 0xE8B15A;
pub const WARN_SOFT: u32 = 0x3A2A16;

// ---- radii (library: sm 8 / md 12 / lg 16) ----
pub const RADIUS_SM: f32 = 8.;
pub const RADIUS_MD: f32 = 12.;
pub const RADIUS_LG: f32 = 16.;

pub fn col(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn apply(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |t| {
        t.radius = px(RADIUS_MD);
        t.radius_lg = px(RADIUS_LG);
        t.background = col(BG);
        t.foreground = col(TEXT);
        t.border = col(BORDER);
        t.input = col(LINE);
        t.muted = col(HOVER);
        t.muted_foreground = col(MUTED);
        t.accent = col(HOVER);
        t.accent_foreground = col(TEXT);

        t.primary = col(ACCENT);
        t.primary_hover = col(ACCENT_HOT);
        t.primary_active = col(ACCENT_HOT);
        t.primary_foreground = col(ON_ACCENT);
        t.button_primary = col(ACCENT);
        t.button_primary_hover = col(ACCENT_HOT);
        t.button_primary_active = col(ACCENT_HOT);
        t.button_primary_foreground = col(ON_ACCENT);

        // "secondary" = the library's default dark button: filled, no visible border
        t.secondary = col(HOVER);
        t.secondary_hover = col(LINE);
        t.secondary_active = col(LINE);
        t.secondary_foreground = col(TEXT);
        t.button_secondary = col(HOVER);
        t.button_secondary_hover = col(LINE);
        t.button_secondary_active = col(LINE);
        t.button_secondary_foreground = col(TEXT);

        // default buttons (e.g. inside gpui-component widgets)
        t.button = col(HOVER);
        t.button_hover = col(LINE);
        t.button_active = col(LINE);
        t.button_foreground = col(TEXT);

        // "danger" = soft red (library: danger button), solid red stays for nothing destructive
        t.danger = col(DANGER);
        t.danger_hover = col(0xD45656);
        t.danger_active = col(0xD45656);
        t.danger_foreground = col(ON_ACCENT);
        t.button_danger = col(DANGER_SOFT);
        t.button_danger_hover = col(0x4A2023);
        t.button_danger_active = col(0x4A2023);
        t.button_danger_foreground = col(DANGER);

        t.success = col(SUCCESS);
        t.warning = col(WARN);

        t.ring = col(ACCENT);
        t.caret = col(ACCENT);
        t.selection = col(ACCENT).opacity(0.35);
        t.link = col(ACCENT_TEXT);
        t.link_hover = col(ACCENT);
        t.slider_bar = col(ACCENT);
        t.slider_thumb = col(0xFFFFFF);
        t.switch = col(LINE);
        t.switch_thumb = col(0xFFFFFF);
        t.popover = col(SURFACE);
        t.popover_foreground = col(TEXT);
        t.scrollbar = col(BG).opacity(0.);
        t.scrollbar_thumb = col(0x52525B);
        t.scrollbar_thumb_hover = col(MUTED);
        t.sidebar = col(SIDEBAR);
        t.sidebar_border = col(BORDER);
        t.tab_active_foreground = col(TEXT);
        t.tab_foreground = col(MUTED);
    });
}
