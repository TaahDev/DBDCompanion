//! Page "Hotkeys": list of all actions with their key combination, recorder, remove, defaults.

use dbd_core::{Action, ActionGroup, default_hotkey};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::Disableable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::MainView;
use super::widgets::*;
use crate::model::HotkeyStatus;
use crate::theme::*;

fn action_hint(a: Action) -> &'static str {
    match a {
        Action::Escape => "Match survived: streak +1",
        Action::Death => "Match lost: streak reset to 0",
        Action::Undo => "Undo last action",
        Action::StreakPlus => "Increase streak by 1 manually",
        Action::StreakMinus => "Decrease streak by 1 manually",
        Action::ResetSession => "Reset session counter to 0",
        Action::ToggleOverlayLock => "Click-through ⇄ movable",
        Action::ToggleOverlayVisible => "Show/hide on-screen overlay",
        Action::Killer4K => "4 kills with the selected killer: streak +1",
        Action::Killer3K => "3 kills: ends the streak of the selected killer",
        Action::Killer2K => "2 kills: ends the streak of the selected killer",
        Action::Killer1K => "1 kill: ends the streak of the selected killer",
        Action::Killer0K => "0 kills: ends the streak of the selected killer",
        Action::KillerUndo => "Undo last killer match",
        Action::ToggleKillerOverlayLock => "Click-through ⇄ movable",
        Action::ToggleKillerOverlayVisible => "Show/hide on-screen killer overlay",
        Action::DuelStart => "Start the timer at 00:00.00",
        Action::DuelStop => "Stop the timer, the time stays on the display",
        Action::DuelSave => "Save the time for the survivor (stops a running timer)",
        Action::DuelDiscard => "Throw the time away without saving it",
        Action::DuelSwap => "The other player becomes the survivor",
        Action::DuelNewMatch => "Clear both saved times, back to round 1",
        Action::ToggleDuelOverlayLock => "Click-through ⇄ movable",
        Action::ToggleDuelOverlayVisible => "Show/hide on-screen 1v1 timer overlay",
        Action::RandomizerSpin => "Spin to a random killer",
        Action::ToggleRandomizerOverlayLock => "Click-through ⇄ movable",
        Action::ToggleRandomizerOverlayVisible => "Show/hide on-screen killer randomizer",
    }
}

impl MainView {
    pub(super) fn render_hotkeys_page(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Div {
        let m = self.model.read(cx);
        let status = m.hotkey_status.clone();
        let recording = m.recording.clone();
        let service_error = m.hotkey_service_error.clone();
        let settings = m.snapshot.settings.clone();

        let mut groups = Vec::new();
        let mut index = 0usize; // unique element ids across all groups
        for group in ActionGroup::ALL {
        let mut list = card().gap_0().py_2();
        let visible_actions =
            Action::ALL.into_iter().filter(|a| a.group() == group && !crate::model::is_hidden_action(*a));
        for (row_in_group, action) in visible_actions.enumerate() {
            let i = index;
            index += 1;
            let recording_this = recording.as_ref().is_some_and(|r| r.action == action);
            let configured = settings.hotkey(action).map(str::to_string);
            let st = status.get(&action).cloned().unwrap_or(HotkeyStatus::Unbound);
            let is_default = configured.as_deref() == Some(default_hotkey(action));

            let combo_el = if recording_this {
                div()
                    .px_3()
                    .py_1()
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(col(ACCENT))
                    .bg(col(ACCENT_SOFT))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(col(ACCENT_TEXT))
                    .child("Press key combination … (Esc = cancel)")
            } else {
                match (&configured, &st) {
                    (None, _) => div().text_size(px(13.)).text_color(col(MUTED)).child("not assigned"),
                    (Some(text), HotkeyStatus::Failed { .. }) => kbd(text.clone()).text_color(col(DANGER)).border_color(col(DANGER).opacity(0.6)),
                    (Some(text), _) => kbd(text.clone()),
                }
            };

            let buttons = if recording_this {
                div().flex().gap_2().child(Button::new(("cancel", i)).label("Cancel").secondary().on_click(
                    cx.listener(|this, _, _, cx| this.model.update(cx, |m, cx| m.end_recording(cx))),
                ))
            } else {
                div()
                    .flex()
                    .gap_2()
                    .child(Button::new(("change", i)).label("Change").secondary().on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.model.update(cx, |m, cx| m.begin_recording(action, cx));
                            window.focus(&this.focus, cx);
                        },
                    )))
                    .child(
                        Button::new(("remove", i))
                            .label("Remove")
                            .ghost()
                            .disabled(configured.is_none())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.model.update(cx, |m, _| m.set_hotkey(action, None));
                            })),
                    )
                    .child(
                        Button::new(("default", i))
                            .label("Default")
                            .ghost()
                            .tooltip(format!("Default: {}", default_hotkey(action)))
                            .disabled(is_default)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.model.update(cx, |m, _| m.reset_hotkey(action));
                            })),
                    )
            };

            let mut row = div()
                .flex()
                .flex_col()
                .gap_1()
                .py_3()
                .when(row_in_group > 0, |d| d.border_t_1().border_color(col(BORDER)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_4()
                        .child(
                            div()
                                .w(px(230.))
                                .flex()
                                .flex_col()
                                .child(body(action.display_name()).font_weight(FontWeight::MEDIUM))
                                .child(muted(action_hint(action)).text_size(px(12.))),
                        )
                        .child(div().flex_1().flex().child(combo_el))
                        .child(buttons),
                );
            if let HotkeyStatus::Failed { message, .. } = &st
                && !recording_this {
                    row = row.child(field_message(DANGER, message.clone()));
                }
            if let Some(msg) = recording.as_ref().filter(|r| r.action == action).and_then(|r| r.message.clone()) {
                row = row.child(field_message(WARN, msg));
            }
            list = list.child(row);
        }
        groups.push(div().flex().flex_col().gap_3().child(eyebrow(group.display_name())).child(list));
        }

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(page_title("Hotkeys"))
            .when_some(service_error, |d, e| d.child(banner(DANGER, e)))
            .children(groups)
            .child(
                div().flex().child(
                    Button::new("reset-all-hotkeys")
                        .label("Reset all to default")
                        .secondary()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.model.update(cx, |m, _| m.reset_all_hotkeys());
                        })),
                ),
            )
    }
}
