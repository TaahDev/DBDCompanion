//! Overlays: the registry of all overlay types and the shared page shell around them
//! (header with status, section tabs "Control / Appearance / OBS").
//!
//! Adding an overlay later means:
//! 1. a variant in [`OverlayId`] (`crate::overlay`) + its entries in the `match`es below,
//! 2. a module next to `streak.rs` / `killer.rs` that renders its "Control" and "Appearance"
//!    sections (the shared look controls live in `look.rs`),
//! 3. its web page under `web/overlay-<route>/` (the server serves `/overlay/<route>`).
//!
//! The sidebar, the header, the section tabs and the OBS section work for every overlay.

mod duel;
mod killer;
mod look;
mod numbers;
mod obs;
mod randomizer;
mod streak;

use std::sync::Arc;

use dbd_core::{
    DUEL_OVERLAY_BASE_HEIGHT, DUEL_OVERLAY_BASE_WIDTH, KILLER_OVERLAY_BASE_HEIGHT, KILLER_OVERLAY_BASE_WIDTH,
    RANDOMIZER_OVERLAY_BASE_HEIGHT, RANDOMIZER_OVERLAY_BASE_WIDTH, Snapshot,
};
use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::MainView;
use super::widgets::*;
use crate::killer_images;
use crate::theme::*;

pub use crate::overlay::OverlayId;
pub(super) use duel::DuelControls;
pub(super) use killer::KillerControls;
pub(super) use look::LookControls;
pub(super) use numbers::NumberInputs;

impl OverlayId {
    pub fn name(self) -> &'static str {
        match self {
            OverlayId::Streak => "Streak",
            OverlayId::Killer => "Killer Streak",
            OverlayId::Duel => "1v1 Timer",
            OverlayId::Randomizer => "Killer Randomizer",
        }
    }

    /// Path segment of the OBS page: `/overlay/<route>`.
    pub fn route(self) -> &'static str {
        match self {
            OverlayId::Streak => "streak",
            OverlayId::Killer => "killer-streak",
            OverlayId::Duel => "duel",
            OverlayId::Randomizer => "randomizer",
        }
    }

    /// Size of the overlay at scale 1.0 (OBS browser source).
    pub fn base_size(self) -> (u32, u32) {
        match self {
            OverlayId::Streak => (dbd_core::OVERLAY_BASE_WIDTH, dbd_core::OVERLAY_BASE_HEIGHT),
            OverlayId::Killer => (KILLER_OVERLAY_BASE_WIDTH, KILLER_OVERLAY_BASE_HEIGHT),
            OverlayId::Duel => (DUEL_OVERLAY_BASE_WIDTH, DUEL_OVERLAY_BASE_HEIGHT),
            OverlayId::Randomizer => (RANDOMIZER_OVERLAY_BASE_WIDTH, RANDOMIZER_OVERLAY_BASE_HEIGHT),
        }
    }

    /// Current scale of this overlay.
    pub fn scale(self, snap: &Snapshot) -> f64 {
        self.look(&snap.settings).scale
    }

    /// (visible on screen, locked) of this overlay.
    pub fn screen_state(self, snap: &Snapshot) -> (bool, bool) {
        let look = self.look(&snap.settings);
        (look.visible, look.locked)
    }
}

/// The sections every overlay page has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlaySection {
    Control,
    Appearance,
    Obs,
}

impl OverlaySection {
    pub const ALL: [OverlaySection; 3] = [OverlaySection::Control, OverlaySection::Appearance, OverlaySection::Obs];

    fn label(self) -> &'static str {
        match self {
            OverlaySection::Control => "Control",
            OverlaySection::Appearance => "Appearance",
            OverlaySection::Obs => "OBS",
        }
    }

    fn icon(self) -> IconName {
        match self {
            OverlaySection::Control => IconName::LayoutDashboard,
            OverlaySection::Appearance => IconName::Palette,
            OverlaySection::Obs => IconName::Globe,
        }
    }
}

/// Plain icon of an overlay (sidebar, header), without a background tile.
pub fn overlay_icon(logo: &Arc<Image>, size: f32) -> Div {
    div().flex_none().size(px(size)).flex().items_center().justify_center().child(img(logo.clone()).size(px(size)))
}

/// Icon of an overlay for the sidebar and the page header: the app logo for the streak overlay,
/// the portrait of the selected killer for the killer overlay, a stopwatch for the 1v1 timer,
/// dice for the killer randomizer.
pub fn icon_of_overlay(id: OverlayId, logo: &Arc<Image>, settings_killer: &str, size: f32) -> Div {
    match id {
        OverlayId::Streak => overlay_icon(logo, size),
        OverlayId::Killer => match killer_images::portrait(settings_killer, true) {
            Some(portrait) => overlay_icon(&portrait, size),
            None => overlay_icon(logo, size),
        },
        OverlayId::Duel => svg_icon("icons/timer.svg", size),
        OverlayId::Randomizer => svg_icon("icons/dices.svg", size),
    }
}

fn svg_icon(path: &'static str, size: f32) -> Div {
    div()
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .child(svg().path(path).flex_none().size(px(size * 0.7)).text_color(col(0xFFFFFF)))
}

impl MainView {
    pub(super) fn render_overlay_page(&mut self, id: OverlayId, snap: &Snapshot, cx: &mut Context<Self>) -> Div {
        let content = match (id, self.section) {
            (OverlayId::Streak, OverlaySection::Control) => self.render_streak_control(snap, cx),
            (OverlayId::Streak, OverlaySection::Appearance) => self.render_streak_appearance(snap, cx),
            (OverlayId::Killer, OverlaySection::Control) => self.render_killer_control(snap, cx),
            (OverlayId::Killer, OverlaySection::Appearance) => self.render_killer_appearance(snap, cx),
            (OverlayId::Duel, OverlaySection::Control) => self.render_duel_control(snap, cx),
            (OverlayId::Duel, OverlaySection::Appearance) => self.render_duel_appearance(snap, cx),
            (OverlayId::Randomizer, OverlaySection::Control) => self.render_randomizer_control(snap, cx),
            (OverlayId::Randomizer, OverlaySection::Appearance) => self.render_randomizer_appearance(snap, cx),
            (_, OverlaySection::Obs) => self.render_overlay_obs(id, snap, cx),
        };
        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(self.render_overlay_header(id, snap))
            .child(self.render_section_tabs(cx))
            .child(content)
    }

    fn render_overlay_header(&self, id: OverlayId, snap: &Snapshot) -> Div {
        let (visible, locked) = id.screen_state(snap);
        div()
            .flex()
            .items_center()
            .gap_4()
            .child(icon_of_overlay(id, &self.logo, &snap.killer.selected, 48.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(26.))
                            .line_height(px(32.))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child(format!("{} overlay", id.name())),
                    )
                    .child(if visible {
                        dot_badge(SUCCESS, SUCCESS_SOFT, "On screen")
                    } else {
                        dot_badge(TEXT_SOFT, HOVER, "Hidden")
                    })
                    .when(visible, |d| {
                        d.child(if locked {
                            badge(TEXT_SOFT, HOVER, "Locked")
                        } else {
                            badge(ACCENT_TEXT, ACCENT_SOFT, "Movable")
                        })
                    }),
            )
    }

    /// Underlined tab bar (library: `.ta-tabs`).
    fn render_section_tabs(&self, cx: &mut Context<Self>) -> Div {
        let mut bar = div().flex().items_end().gap_1().border_b_1().border_color(col(BORDER));
        for s in OverlaySection::ALL {
            let selected = self.section == s;
            bar = bar.child(
                div()
                    .id(SharedString::from(format!("section-{}", s.label())))
                    .flex()
                    .flex_col()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.select_section(s, cx)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .pt_1()
                            .pb(px(10.))
                            .text_size(px(14.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if selected { col(TEXT) } else { col(MUTED) })
                            .when(!selected, |d| d.hover(|d| d.text_color(col(TEXT_SOFT))))
                            .child(Icon::new(s.icon()).size_4())
                            .child(s.label()),
                    )
                    .child(
                        div()
                            .h(px(2.))
                            .mb(px(-1.))
                            .rounded_full()
                            .bg(if selected { col(ACCENT) } else { col(BG).opacity(0.) }),
                    ),
            );
        }
        bar
    }
}
