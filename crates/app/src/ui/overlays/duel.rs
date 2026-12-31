//! 1v1 timer overlay: section "Control" (player names, the timer with its Start / Stop / Save /
//! Discard buttons, the match with both saved times, the history, on-screen switches) and section
//! "Appearance" (the shared look controls plus the badges of the player panels).
//! Everything is applied live through `Store::update_settings`.

use std::time::{Duration, Instant};

use dbd_core::{Action, DuelOverlayView, DuelOverlaySettings, MatchRecord, Snapshot, TimerPhase, format_time};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::super::widgets::*;
use super::super::{MainView, Page};
use super::{OverlayId, OverlaySection};
use crate::duel_bar;
use crate::model::HotkeyStatus;
use crate::theme::*;

/// Redraw interval of the clock on this page while the timer runs.
const CLOCK_TICK: Duration = Duration::from_millis(50);
/// Finished matches listed on the page (newest first).
const HISTORY_ROWS: usize = 8;

/// The inputs that only the 1v1 timer has.
pub(in crate::ui) struct DuelControls {
    pub player_one: Entity<InputState>,
    pub player_two: Entity<InputState>,
}

impl DuelControls {
    pub fn new(
        settings: &dbd_core::Settings,
        window: &mut Window,
        cx: &mut Context<MainView>,
        subs: &mut Vec<Subscription>,
    ) -> Self {
        let o = &settings.duel_overlay;
        let player_one = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(o.player_one.clone())
                .placeholder(dbd_core::settings::DEFAULT_PLAYER_ONE)
        });
        let player_two = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(o.player_two.clone())
                .placeholder(dbd_core::settings::DEFAULT_PLAYER_TWO)
        });
        // names -> settings (live)
        for (index, input) in [(0usize, &player_one), (1, &player_two)] {
            subs.push(cx.subscribe_in(input, window, move |this: &mut MainView, state, ev: &InputEvent, _w, cx| {
                if matches!(ev, InputEvent::Change) {
                    let text = state.read(cx).value().to_string();
                    this.model.read(cx).store.update_settings(|s| {
                        if index == 0 {
                            s.duel_overlay.player_one = text;
                        } else {
                            s.duel_overlay.player_two = text;
                        }
                    });
                }
            }));
        }
        Self { player_one, player_two }
    }
}

/// "Round 1 · ready", "You wins by 12.34s", … (the line under the timer of the overlay).
fn status_text(snap: &Snapshot) -> String {
    DuelOverlayView::new(&snap.duel, &snap.settings.duel_overlay).status
}

impl MainView {
    /// Redraws this window every [`CLOCK_TICK`] while the timer runs, so the clock on the page
    /// moves. Ends by itself when the timer stops (an idle window redraws on changes only).
    fn ensure_duel_ticker(&mut self, cx: &mut Context<Self>) {
        if self.duel_ticking {
            return;
        }
        self.duel_ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CLOCK_TICK).await;
                let keep = this.update(cx, |this, cx| {
                    let running = this.model.read(cx).snapshot.duel.is_running();
                    let on_page =
                        this.page == Page::Overlay(OverlayId::Duel) && this.section == OverlaySection::Control;
                    if !running {
                        this.duel_ticking = false;
                    }
                    if running && on_page {
                        cx.notify();
                    }
                    running
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn render_duel_control(&mut self, snap: &Snapshot, cx: &mut Context<Self>) -> Div {
        if snap.duel.is_running() {
            self.ensure_duel_ticker(cx);
        }
        // the two player tiles need `cx` mutably: build them before the closures below borrow it
        let mut tiles = div().flex().gap_3();
        for i in 0..2usize {
            tiles = tiles.child(self.duel_player_tile(i, snap, cx));
        }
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
        let chip = |a: Action| match hotkey(a) {
            Some(h) => kbd(h),
            None => div().text_size(px(12.)).text_color(col(MUTED)).child("no hotkey"),
        };

        let o = &snap.settings.duel_overlay;
        let duel = &snap.duel;
        let phase = duel.phase;
        let running = duel.is_running();
        let store = self.model.read(cx).store.clone();
        let store2 = store.clone();
        let accent = ACCENT;

        // ---- players ----
        let players = section("Players", "").child(
            div()
                .flex()
                .gap_4()
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(muted("You"))
                        .child(Input::new(&self.duel.player_one)),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(muted("Opponent"))
                        .child(Input::new(&self.duel.player_two)),
                ),
        );

        // ---- the timer ----
        let elapsed = duel.elapsed_ms(Instant::now());
        let (clock_color, dot_color) = match phase {
            TimerPhase::Running => (TEXT, SUCCESS),
            TimerPhase::Stopped => (accent, WARN),
            TimerPhase::Idle if duel.is_complete() => (TEXT_SOFT, accent),
            TimerPhase::Idle => (TEXT_SOFT, MUTED),
        };
        let survivor_name = o.player_name(duel.survivor).to_string();
        let clock = div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .py_4()
            .rounded(px(RADIUS_MD))
            .bg(col(INSET))
            .child(duel_bar::timer_row(elapsed, 64., clock_color))
            .child(status_line(dot_color, status_text(snap)))
            .when(!duel.is_complete(), |d| d.child(muted(format!("{survivor_name} plays survivor"))));

        let big = |id: &'static str, label: &'static str, action: Action, kind: u8, disabled: bool, tip: &'static str| {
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
                .child(chip(action))
        };
        let idle = phase == TimerPhase::Idle;
        let buttons = div()
            .flex()
            .gap_4()
            .child(big("duel-start", "Start", Action::DuelStart, 0, running, "Start the timer at 00:00.00"))
            .child(big("duel-stop", "Stop", Action::DuelStop, 1, !running, "Stop the timer, the time stays on the display"))
            .child(big(
                "duel-save",
                "Save",
                Action::DuelSave,
                0,
                idle,
                "Save the time for the survivor (also stops a running timer)",
            ))
            .child(big("duel-discard", "Discard", Action::DuelDiscard, 2, idle, "Throw the time away without saving it"));
        let timer = section("Timer", "").child(clock).child(buttons);

        // ---- the match ----
        let record = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                Button::new("duel-swap")
                    .label("Switch survivor")
                    .secondary()
                    .tooltip("The other player becomes the survivor")
                    .on_click(act(Action::DuelSwap)),
            )
            .child(chip(Action::DuelSwap))
            .child(div().flex_1())
            .child(
                Button::new("duel-new-match")
                    .label("New match")
                    .secondary()
                    .tooltip("Clear both saved times and start again at round 1")
                    .on_click(act(Action::DuelNewMatch)),
            )
            .child(chip(Action::DuelNewMatch));
        let wins = duel.wins;
        let matches_card = section("Match", "")
            .child(tiles)
            .child(record)
            .child(muted(format!(
                "Series {} {} – {} {}",
                o.player_name(0),
                wins[0],
                wins[1],
                o.player_name(1)
            )));

        // ---- history ----
        let mut history = section("History", "");
        if duel.history.is_empty() {
            history = history.child(muted("Finished matches show up here."));
        } else {
            let mut rows = div().flex().flex_col();
            for (n, rec) in duel.history.iter().rev().take(HISTORY_ROWS).enumerate() {
                rows = rows.child(history_row(n, rec, o));
            }
            history = history.child(rows).child(
                div().flex().child(
                    Button::new("duel-reset-scores")
                        .label("Reset series and history")
                        .ghost()
                        .tooltip("Series score and history back to 0 (the current match stays)")
                        .on_click(cx.listener(|this, _, _, cx| this.model.read(cx).duel_reset_scores())),
                ),
            );
        }

        let on_screen = section("On-screen overlay", "")
            .child(setting_row(
                "Show overlay",
                "",
                Switch::new("sw-duel-visible").checked(o.visible).on_change(move |v: &bool, _, _| {
                    let v = *v;
                    store.update_settings(|s| s.duel_overlay.visible = v);
                }),
            ))
            .child(divider())
            .child(setting_row(
                "Lock overlay",
                "",
                // nothing to lock while the overlay is hidden
                Switch::new("sw-duel-locked").checked(o.locked).disabled(!o.visible).on_change(move |v: &bool, _, _| {
                    let v = *v;
                    store2.update_settings(|s| s.duel_overlay.locked = v);
                }),
            ))
            .child(note(
                "The overlay is only visible when Dead by Daylight runs in borderless or windowed mode (not in exclusive fullscreen).",
            ));

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(players)
            .child(timer)
            .child(matches_card)
            .child(history)
            .child(on_screen)
    }

    /// One player of the match: name, wins, role, saved time and the button that takes the time back.
    fn duel_player_tile(&self, i: usize, snap: &Snapshot, cx: &mut Context<Self>) -> Div {
        let o = &snap.settings.duel_overlay;
        let duel = &snap.duel;
        let view = DuelOverlayView::new(duel, o);
        let p = &view.players[i];
        let role = match (p.role, duel.is_complete()) {
            (_, true) => None,
            (Some(dbd_core::DuelRole::Survivor), _) => Some(badge(ACCENT_TEXT, ACCENT_SOFT, "Survivor")),
            (Some(dbd_core::DuelRole::Killer), _) => Some(badge(TEXT_SOFT, HOVER, "Killer")),
            (None, _) => None,
        };
        let time = match p.time_ms {
            Some(ms) => div()
                .text_size(px(26.))
                .font_weight(FontWeight::BLACK)
                .text_color(col(if p.winner { ACCENT_TEXT } else { TEXT }))
                .child(format_time(ms)),
            None => div().text_size(px(26.)).font_weight(FontWeight::BLACK).text_color(col(MUTED)).child("--:--.--"),
        };
        let can_select = p.role == Some(dbd_core::DuelRole::Killer) && !duel.is_complete();
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .px_4()
            .py_3()
            .rounded(px(RADIUS_MD))
            .bg(col(if p.winner { ACCENT_SOFT } else { INSET }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(15.))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_color(col(TEXT))
                            .child(p.name.clone()),
                    )
                    .when(p.winner, |d| d.child(badge(ACCENT_TEXT, ACCENT_SOFT, "Winner")))
                    .when_some(role, |d, r| d.child(r))
                    .child(badge(TEXT_SOFT, HOVER, format!("{} win{}", p.wins, if p.wins == 1 { "" } else { "s" }))),
            )
            .child(time)
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new(("duel-clear", i))
                            .label("Clear time")
                            .ghost()
                            .disabled(p.time_ms.is_none())
                            .tooltip("Take the saved time back; this player is the survivor again")
                            .on_click(cx.listener(move |this, _, _, cx| this.model.read(cx).duel_clear_time(i))),
                    )
                    .when(can_select, |d| {
                        d.child(
                            Button::new(("duel-survivor", i))
                                .label("Plays survivor")
                                .ghost()
                                .tooltip("Make this player the survivor")
                                .on_click(cx.listener(move |this, _, _, cx| this.model.read(cx).duel_set_survivor(i))),
                        )
                    }),
            )
    }

    pub(super) fn render_duel_appearance(&mut self, snap: &Snapshot, cx: &mut Context<Self>) -> Div {
        let o = snap.settings.duel_overlay.clone();
        let store = self.model.read(cx).store.clone();

        let tile_switch = |id: &'static str, label: &'static str, on: bool, which: u8| {
            let store = store.clone();
            Switch::new(id).checked(on).label(label).on_change(move |v: &bool, _, _| {
                let v = *v;
                store.update_settings(|s| match which {
                    0 => s.duel_overlay.tiles.role = v,
                    1 => s.duel_overlay.tiles.time = v,
                    _ => s.duel_overlay.tiles.wins = v,
                });
            })
        };
        let badges = div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap_x_5()
            .gap_y_2()
            .child(tile_switch("dt-role", "Role", o.tiles.role, 0))
            .child(tile_switch("dt-time", "Saved time", o.tiles.time, 1))
            .child(tile_switch("dt-wins", "Wins", o.tiles.wins, 2));

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.render_look_text_color(OverlayId::Duel, snap, cx))
            .child(self.render_look_size(OverlayId::Duel, snap, Some(badges)))
            .child(
                div().flex().child(
                    Button::new("reset-duel-appearance")
                        .label("Reset appearance to defaults")
                        .ghost()
                        .on_click(cx.listener(|this, _, window, cx| this.reset_duel_appearance(window, cx))),
                ),
            )
    }

    /// Appearance back to the defaults (names, position, lock and visibility stay as they are).
    fn reset_duel_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = DuelOverlaySettings::default();
        let store = self.model.read(cx).store.clone();
        store.update_settings(|s| {
            OverlayId::Duel.reset_look(s);
            s.duel_overlay.tiles = d.tiles;
        });
        let settings = store.settings();
        self.sync_look_inputs(OverlayId::Duel, &settings, window, cx);
        cx.notify();
    }
}

/// One finished match: both players with their times, the winner's one highlighted, and the result.
fn history_row(n: usize, rec: &MatchRecord, o: &DuelOverlaySettings) -> Div {
    let winner = rec.winner();
    let side = |i: usize| {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .child(div().min_w_0().truncate().text_size(px(14.)).text_color(col(TEXT)).child(o.player_name(i).to_string()))
            .child(
                div()
                    .flex_none()
                    .font_family(MONO)
                    .text_size(px(13.))
                    .font_weight(if winner == Some(i) { FontWeight::BOLD } else { FontWeight::NORMAL })
                    .text_color(col(if winner == Some(i) { ACCENT_TEXT } else { TEXT_SOFT }))
                    .child(format_time(rec.times[i])),
            )
    };
    let result = match winner {
        Some(w) => badge(ACCENT_TEXT, ACCENT_SOFT, format!("{} +{}", o.player_name(w), dbd_core::format_margin(rec.margin_ms()))),
        None => badge(TEXT_SOFT, HOVER, "Tie"),
    };
    div()
        .flex()
        .items_center()
        .gap_4()
        .py_2()
        .when(n > 0, |d| d.border_t_1().border_color(col(BORDER)))
        .child(side(0))
        .child(side(1))
        .child(div().flex_none().child(result))
}
