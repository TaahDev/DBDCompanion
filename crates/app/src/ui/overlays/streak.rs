//! Streak overlay: section "Control" (big Escape / Death / Undo buttons, corrections, numbers,
//! on-screen switches) and section "Appearance" (title, accent colour, scale, badges).
//! Everything is applied live through `Store::update_settings`.

use dbd_core::{Action, OverlaySettings, Snapshot, StatsAction};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::OverlayId;
use super::super::MainView;
use super::super::widgets::*;
use crate::model::HotkeyStatus;
use crate::theme::*;

fn stats_row(s: &dbd_core::Stats) -> Div {
    div()
        .flex()
        .gap_3()
        .child(stat_card("CURRENT", s.current.to_string(), true))
        .child(stat_card("PERSONAL BEST", s.pb.to_string(), false))
        .child(stat_card("TOTAL", s.total.to_string(), false))
        .child(stat_card("ESCAPE RATE", format!("{}%", s.er_percent()), false))
}

fn last_action_text(a: Option<StatsAction>) -> String {
    match a {
        Some(a) => format!("Undoes: {}", a.as_action().display_name()),
        None => "Nothing to undo".to_string(),
    }
}

impl MainView {
    pub(super) fn render_streak_control(&mut self, snap: &Snapshot, cx: &mut Context<Self>) -> Div {
        let model = self.model.clone();
        let hotkey = |a: Action| -> Option<String> {
            match model.read(cx).hotkey_status.get(&a) {
                Some(HotkeyStatus::Active(c)) => Some(c.to_string()),
                _ => None,
            }
        };
        let act = |a: Action| {
            let m = self.model.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| m.read(cx).apply(a)
        };
        // big action tile: button + hotkey chip underneath
        let big = |id: &'static str, label: &'static str, action: Action, kind: u8, disabled: bool, tip: String| {
            let b = Button::new(id)
                .label(label)
                .large()
                .w_full()
                .h(px(60.))
                .text_size(px(17.))
                .font_weight(FontWeight::BOLD)
                .disabled(disabled)
                .tooltip(tip);
            let b = match kind {
                0 => b.primary(),
                1 => b.danger(),
                _ => b.secondary(),
            };
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .child(b.on_click(act(action)))
                .child(match hotkey(action) {
                    Some(h) => kbd(h),
                    None => div().text_size(px(12.)).text_color(col(MUTED)).child("no hotkey"),
                })
        };
        let small = |id: &'static str, label: &'static str, action: Action| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(Button::new(id).label(label).secondary().on_click(act(action)))
                .child(match hotkey(action) {
                    Some(h) => kbd(h),
                    None => div(),
                })
        };

        let o = &snap.settings.overlay;
        let store = self.model.read(cx).store.clone();
        let store2 = store.clone();

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                section("Record match", "").child(
                    div()
                        .flex()
                        .gap_4()
                        .child(big("escape", "Escape", Action::Escape, 0, false, "Match survived: streak +1, total +1".into()))
                        .child(big("death", "Death", Action::Death, 1, false, "Match lost: streak reset to 0, total +1".into()))
                        .child(big("undo", "Undo", Action::Undo, 2, !snap.can_undo, last_action_text(snap.last_action))),
                ),
            )
            .child(section("Numbers", "").child(stats_row(&snap.stats.lifetime)))
            .child(
                section("Corrections", "Everything except locking/showing the overlay can be undone with “Undo”.").child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x_6()
                        .gap_y_3()
                        .child(small("plus", "Streak +1", Action::StreakPlus))
                        .child(small("minus", "Streak −1", Action::StreakMinus)),
                ),
            )
            .child(
                section("On-screen overlay", "")
                    .child(setting_row(
                        "Show overlay",
                        "",
                        Switch::new("sw-visible").checked(o.visible).on_change(move |v: &bool, _, _| {
                            let v = *v;
                            store.update_settings(|s| s.overlay.visible = v);
                        }),
                    ))
                    .child(divider())
                    .child(setting_row(
                        "Lock overlay",
                        "Locked: click-through and fixed. Unlocked: movable with the mouse (dashed border).",
                        // nothing to lock while the overlay is hidden
                        Switch::new("sw-locked").checked(o.locked).disabled(!o.visible).on_change(move |v: &bool, _, _| {
                            let v = *v;
                            store2.update_settings(|s| s.overlay.locked = v);
                        }),
                    ))
                    .child(note(
                        "The overlay is only visible when Dead by Daylight runs in borderless or windowed mode (not in exclusive fullscreen).",
                    )),
            )
    }

    pub(super) fn render_streak_appearance(&mut self, snap: &Snapshot, cx: &mut Context<Self>) -> Div {
        let o = snap.settings.overlay.clone();
        let store = self.model.read(cx).store.clone();

        let tile_switch = |id: &'static str, label: &'static str, on: bool, which: u8| {
            let store = store.clone();
            Switch::new(id).checked(on).label(label).on_change(move |v: &bool, _, _| {
                let v = *v;
                store.update_settings(|s| match which {
                    0 => s.overlay.tiles.pb = v,
                    1 => s.overlay.tiles.total = v,
                    _ => s.overlay.tiles.er = v,
                });
            })
        };
        let badges = div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap_x_5()
            .gap_y_2()
            .child(tile_switch("t-pb", "Best", o.tiles.pb, 0))
            .child(tile_switch("t-total", "Total", o.tiles.total, 1))
            .child(tile_switch("t-er", "Escape", o.tiles.er, 2));

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.render_look_text_color(OverlayId::Streak, snap, cx))
            .child(self.render_look_size(OverlayId::Streak, snap, badges))
            .child(
                div().flex().child(
                    Button::new("reset-appearance")
                        .label("Reset appearance to defaults")
                        .ghost()
                        .on_click(cx.listener(|this, _, window, cx| this.reset_appearance(window, cx))),
                ),
            )
    }

    /// Appearance back to the defaults (position, lock and visibility stay as they are).
    fn reset_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = OverlaySettings::default();
        let store = self.model.read(cx).store.clone();
        store.update_settings(move |s| {
            OverlayId::Streak.reset_look(s);
            s.overlay.tiles = d.tiles;
        });
        let settings = store.settings();
        self.sync_look_inputs(OverlayId::Streak, &settings, window, cx);
        cx.notify();
    }
}
