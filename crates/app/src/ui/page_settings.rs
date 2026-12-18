//! Page "Einstellungen": settings that apply to the whole app and to all overlays (OBS server,
//! tray behaviour, autostart). Overlay appearance lives on each overlay's page.

use dbd_core::Snapshot;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::Disableable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::MainView;
use super::widgets::*;
use crate::model::ServerState;
use crate::theme::*;

impl MainView {
    pub(super) fn render_settings_page(&mut self, snap: &Snapshot, cx: &mut Context<Self>) -> Div {
        let store = self.model.read(cx).store.clone();
        let server_state = self.model.read(cx).server.clone();
        let server_settings = snap.settings.server.clone();
        let port_state = self.port_input.clone();
        let token_state = self.token_input.clone();

        let status = match &server_state {
            ServerState::Running { port, .. } => dot_badge(SUCCESS, SUCCESS_SOFT, format!("Running on port {port}")),
            ServerState::Failed(_) => dot_badge(DANGER, DANGER_SOFT, "Error"),
        };

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(page_title("Settings"))
            .child(
                card()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(eyebrow("OBS server"))
                                    .child(muted("Serves all overlays as browser sources to OBS (local only, 127.0.0.1).")),
                            )
                            .child(status),
                    )
                    .when_some(
                        match &server_state {
                            ServerState::Failed(msg) => Some(msg.clone()),
                            _ => None,
                        },
                        |d, msg| d.child(banner(DANGER, msg)),
                    )
                    .child(setting_row(
                        "Port",
                        "",
                        div().w(px(150.)).child(Input::new(&self.port_input)),
                    ))
                    .child(divider())
                    .child(setting_row(
                        "Access token",
                        "Optional. If set, the OBS URL needs ?token=… (it then appears in the OBS section of each overlay).",
                        div().w(px(260.)).child(Input::new(&self.token_input)),
                    ))
                    .when_some(self.server_error.clone(), |d, e| d.child(field_message(DANGER, e)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(muted(format!(
                                "Currently saved: port {}{}.",
                                server_settings.port,
                                if server_settings.token.is_some() { ", token set" } else { ", no token" }
                            )))
                            .child(
                                Button::new("apply-server")
                                    .label("Apply")
                                    .primary()
                                    .disabled(false)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let port_text = port_state.read(cx).value().trim().to_string();
                                        let token_text = token_state.read(cx).value().trim().to_string();
                                        let Ok(port) = port_text.parse::<u16>() else {
                                            this.server_error = Some("Port: please enter a number from 1 to 65535.".into());
                                            cx.notify();
                                            return;
                                        };
                                        if port < 1024 {
                                            this.server_error =
                                                Some("Port: ports below 1024 are reserved – please choose a higher one.".into());
                                            cx.notify();
                                            return;
                                        }
                                        this.server_error = None;
                                        let token = (!token_text.is_empty()).then_some(token_text);
                                        store.update_settings(|s| {
                                            s.server.port = port;
                                            s.server.token = token;
                                        });
                                        // the model restarts the server when the settings change; if
                                        // nothing changed (e.g. server failed earlier) restart explicitly
                                        let failed = matches!(this.model.read(cx).server, ServerState::Failed(_));
                                        if failed {
                                            this.model.update(cx, |m, cx| {
                                                m.start_server();
                                                cx.notify();
                                            });
                                        }
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(self.render_program_card(cx))
    }

    /// Card "Programm": tray behaviour and autostart.
    fn render_program_card(&mut self, cx: &mut Context<Self>) -> Div {
        let m = self.model.read(cx);
        let tray_ok = m.tray.is_some();
        let close_to_tray = m.prefs.close_to_tray;
        let autostart = m.autostart;
        let tray_error = m.tray_error.clone();
        let autostart_error = m.autostart_error.clone();
        let model_close = self.model.clone();
        let model_auto = self.model.clone();
        section("Application", "")
            .child(setting_row(
                "Keep running in the tray when closed",
                "",
                Switch::new("close-to-tray").checked(close_to_tray && tray_ok).disabled(!tray_ok).on_change(
                    move |v: &bool, _, cx| {
                        let v = *v;
                        model_close.update(cx, |m, cx| m.set_close_to_tray(v, cx));
                    },
                ),
            ))
            .child(divider())
            .child(setting_row(
                "Start with Windows",
                "",
                Switch::new("autostart").checked(autostart).on_change(move |v: &bool, _, cx| {
                    let v = *v;
                    model_auto.update(cx, |m, cx| m.set_autostart(v, cx));
                }),
            ))
            .when_some(tray_error, |d, e| d.child(field_message(WARN, format!("Tray icon: {e}"))))
            .when_some(autostart_error, |d, e| d.child(field_message(DANGER, e)))
    }
}
