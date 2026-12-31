//! Killer randomizer overlay: section "Control" (the spin button with the drawn killer, on-screen
//! switches, the killers that can be drawn) and section "Appearance" (the shared look controls).

use std::time::{Duration, Instant};

use dbd_core::{Action, KILLERS, SPIN_MS, Snapshot};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::super::MainView;
use super::super::widgets::*;
use super::OverlayId;
use crate::killer_images;
use crate::model::HotkeyStatus;
use crate::theme::*;

impl MainView {
    /// Redraws this window once when the running spin ends (the store does not change then).
    fn redraw_after_spin(&mut self, snap: &Snapshot, cx: &mut Context<Self>) {
        let started = snap.randomizer.started().map(|c| c.at);
        if self.spin_awaited == started {
            return;
        }
        self.spin_awaited = started;
        let left = SPIN_MS.saturating_sub(snap.randomizer.elapsed_ms(Instant::now()).unwrap_or(SPIN_MS));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(left + 20)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    pub(super) fn render_randomizer_control(&mut self, snap: &Snapshot, cx: &mut Context<Self>) -> Div {
        self.redraw_after_spin(snap, cx);
        let now = Instant::now();
        let spinning = snap.randomizer.is_spinning(now);
        let result = snap.randomizer.result(now);
        let hotkey = match self.model.read(cx).hotkey_status.get(&Action::RandomizerSpin) {
            Some(HotkeyStatus::Active(c)) => kbd(c.to_string()),
            _ => div().text_size(px(12.)).text_color(col(MUTED)).child("no hotkey"),
        };
        let o = &snap.settings.randomizer_overlay;
        let store = self.model.read(cx).store.clone();
        let store2 = store.clone();
        let enabled = o.enabled_killers().len();

        let portrait = div()
            .flex_none()
            .size(px(96.))
            .rounded(px(RADIUS_MD))
            .bg(col(INSET))
            .flex()
            .items_center()
            .justify_center()
            .child(match result.and_then(|k| killer_images::portrait(k.slug, true)) {
                Some(image) => img(image).size(px(88.)).object_fit(ObjectFit::Contain).into_any_element(),
                None => svg().path("icons/dices.svg").size(px(40.)).text_color(col(MUTED)).into_any_element(),
            });
        let text = match result {
            _ if enabled == 0 && !spinning => "No killers enabled",
            Some(k) => k.name,
            None if spinning => "Spinning …",
            None => "No killer yet",
        };
        let killer = section("Killer", "").child(
            div()
                .flex()
                .items_center()
                .gap_5()
                .child(portrait)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(22.))
                        .line_height(px(28.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(col(if result.is_some() && enabled > 0 { TEXT } else { MUTED }))
                        .child(text),
                )
                .child(
                    div()
                        .w(px(180.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("randomizer-spin")
                                .label("Spin")
                                .primary()
                                .large()
                                .w_full()
                                .h(px(60.))
                                .text_size(px(20.))
                                .font_weight(FontWeight::BOLD)
                                .disabled(spinning || enabled == 0)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.model.read(cx).apply(Action::RandomizerSpin);
                                })),
                        )
                        .child(hotkey),
                ),
        );

        let on_screen = section("On-screen overlay", "")
            .child(setting_row(
                "Show overlay",
                "",
                Switch::new("sw-randomizer-visible").checked(o.visible).on_change(move |v: &bool, _, _| {
                    let v = *v;
                    store.update_settings(|s| s.randomizer_overlay.visible = v);
                }),
            ))
            .child(divider())
            .child(setting_row(
                "Lock overlay",
                "",
                // nothing to lock while the overlay is hidden
                Switch::new("sw-randomizer-locked").checked(o.locked).disabled(!o.visible).on_change(
                    move |v: &bool, _, _| {
                        let v = *v;
                        store2.update_settings(|s| s.randomizer_overlay.locked = v);
                    },
                ),
            ))
            .child(note(
                "The overlay is only visible when Dead by Daylight runs in borderless or windowed mode (not in exclusive fullscreen).",
            ));

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(killer)
            .child(on_screen)
            .child(self.render_randomizer_pool(snap, enabled, cx))
    }

    /// Card "Enabled killers": every killer as a tile, a click switches it on or off.
    fn render_randomizer_pool(&self, snap: &Snapshot, enabled: usize, cx: &mut Context<Self>) -> Div {
        let o = &snap.settings.randomizer_overlay;
        let all_button = |id: &'static str, label: &'static str, on: bool, disabled: bool| {
            let store = self.model.read(cx).store.clone();
            Button::new(id).label(label).secondary().disabled(disabled).on_click(move |_, _, _| {
                store.update_settings(|s| s.randomizer_overlay.set_all_killers(on));
            })
        };
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1().child(body(format!("{enabled} of {}", KILLERS.len())).font_weight(FontWeight::SEMIBOLD)))
            .child(all_button("randomizer-all-on", "Enable all", true, enabled == KILLERS.len()))
            .child(all_button("randomizer-all-off", "Disable all", false, enabled == 0));

        let mut grid = div().flex().flex_wrap().gap_2();
        for (i, k) in KILLERS.iter().enumerate() {
            let on = o.is_killer_enabled(k.slug);
            let slug = k.slug;
            let thumb = div().flex_none().size(px(64.)).when_some(killer_images::portrait(slug, true), |d, image| {
                d.child(img(image).size(px(64.)).object_fit(ObjectFit::Contain).grayscale(!on))
            });
            grid = grid.child(
                div()
                    .id(("randomizer-killer", i))
                    .w(px(96.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .px_1()
                    .pt_2()
                    .pb_1()
                    .rounded(px(RADIUS_MD))
                    .border_1()
                    .border_color(if on { col(ACCENT) } else { col(BORDER) })
                    .bg(col(INSET))
                    .cursor_pointer()
                    .hover(|d| d.bg(col(HOVER)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.model.read(cx).store.update_settings(|s| s.randomizer_overlay.toggle_killer(slug));
                    }))
                    .child(thumb.when(!on, |d| d.opacity(0.35)))
                    .child(
                        div()
                            .h(px(28.))
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_center()
                            .text_size(px(11.5))
                            .line_height(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if on { col(TEXT) } else { col(MUTED) })
                            .child(k.name),
                    ),
            );
        }
        section("Enabled killers", "").child(header).child(grid)
    }

    pub(super) fn render_randomizer_appearance(&mut self, snap: &Snapshot, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.render_look_text_color(OverlayId::Randomizer, snap, cx))
            .child(self.render_look_size(OverlayId::Randomizer, snap, None))
            .child(
                div().flex().child(
                    Button::new("reset-randomizer-appearance")
                        .label("Reset appearance to defaults")
                        .ghost()
                        .on_click(cx.listener(|this, _, window, cx| {
                            let store = this.model.read(cx).store.clone();
                            store.update_settings(|s| OverlayId::Randomizer.reset_look(s));
                            this.sync_look_inputs(OverlayId::Randomizer, &store.settings(), window, cx);
                            cx.notify();
                        })),
                ),
            )
    }
}
