//! Section "OBS" of an overlay page: browser-source URL (copy button), setup steps, HTTP API.
//! Works for every overlay (URL and size come from [`OverlayId`]).

use dbd_core::{Action, ActionGroup, Snapshot};
use gpui_kit::component::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::super::widgets::*;
use super::super::{MainView, reset_copied_later};
use super::OverlayId;
use crate::convert::overlay_obs_url;
use crate::model::ServerState;
use crate::theme::*;

fn step(n: u32, title: &str, detail: String) -> Div {
    div()
        .flex()
        .gap_4()
        .child(
            div()
                .flex_none()
                .size(px(26.))
                .rounded_full()
                .bg(col(ACCENT_SOFT))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .text_color(col(ACCENT_TEXT))
                .child(n.to_string()),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(body(title.to_string()).font_weight(FontWeight::SEMIBOLD))
                .when(!detail.is_empty(), |d| d.child(muted(detail))),
        )
}

impl MainView {
    pub(super) fn render_overlay_obs(&mut self, id: OverlayId, snap: &Snapshot, cx: &mut Context<Self>) -> Div {
        let server = self.model.read(cx).server.clone();
        let token = snap.settings.server.token.clone();
        let scale = id.scale(snap);
        let (bw, bh) = id.base_size();
        // the action names of this overlay (the HTTP API accepts all of them on any URL)
        let group = match id {
            OverlayId::Streak => ActionGroup::Streak,
            OverlayId::Killer => ActionGroup::Killer,
            OverlayId::Duel => ActionGroup::Duel,
            OverlayId::Randomizer => ActionGroup::Randomizer,
        };
        let action_names = Action::ALL
            .into_iter()
            .filter(|a| a.group() == group && !crate::model::is_hidden_action(*a))
            .map(Action::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        let example_action = match id {
            OverlayId::Streak => "escape",
            OverlayId::Killer => "killer_4k",
            OverlayId::Duel => "duel_start",
            OverlayId::Randomizer => "randomizer_spin",
        };
        let w = (f64::from(bw) * scale).round() as u32;
        let h = (f64::from(bh) * scale).round() as u32;

        let status_and_url = match &server {
            ServerState::Running { port, requested } => {
                let url = overlay_obs_url(id.route(), *port, token.as_deref());
                let url_for_copy = url.clone();
                let copied = self.copied;
                let mut c = section("Browser source (URL)", "").child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(code_block(url).flex_1().text_color(col(ACCENT_TEXT)).text_size(px(14.)))
                        .child(
                            Button::new("copy-url")
                                .primary()
                                .icon(if copied { IconName::Check } else { IconName::Copy })
                                .label(if copied { "Copied!" } else { "Copy" })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(url_for_copy.clone()));
                                    this.copied = true;
                                    reset_copied_later(cx);
                                    cx.notify();
                                })),
                        ),
                )
                .child(status_line(SUCCESS, format!("Server running (port {port})")));
                if port != requested {
                    c = c.child(banner(
                        WARN,
                        format!(
                            "The requested port {requested} was in use, so port {port} is being used. The URL in OBS must match – or pick a fixed free port under “Settings”."
                        ),
                    ));
                }
                if token.is_some() {
                    c = c.child(note("An access token is set and included in the URL – do not share the URL."));
                }
                c
            }
            ServerState::Failed(msg) => section("OBS server", "").child(banner(DANGER, msg.clone())),
        };

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(status_and_url)
            .child(
                section("Setup in OBS", "")
                    .child(step(1, "Add a “Browser” source", String::new()))
                    .child(step(2, "Paste the URL into the “URL” field", String::new()))
                    .child(step(3, &format!("Width × height: {w} × {h}"), String::new()))
                    .child(step(4, "Leave “Shutdown source when not visible” OFF", String::new()))
                    .child(step(5, "Keep the background transparent (no custom CSS)", String::new())),
            )
            .child(
                section("HTTP API", "")
                    .child(code_block(format!(
                        "POST http://127.0.0.1:{}/api/action/{example_action}  (Header Content-Type: application/json)",
                        server_port_or_default(&server)
                    )))
                    .child(muted(format!("Action names: {action_names}."))),
            )
    }
}

fn server_port_or_default(s: &ServerState) -> u16 {
    match s {
        ServerState::Running { port, .. } => *port,
        ServerState::Failed(_) => server::DEFAULT_PORT,
    }
}
