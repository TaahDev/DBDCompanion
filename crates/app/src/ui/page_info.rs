//! Page "Info": about, data locations, hints (Easy Anti-Cheat, Borderless), known limits.

use dbd_core::app_info;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::MainView;
use super::widgets::*;


impl MainView {
    pub(super) fn render_info_page(&mut self, cx: &mut Context<Self>) -> Div {
        let dir = self.model.read(cx).data_dir().to_path_buf();
        let dir_for_btn = dir.clone();
        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(page_title(app_info::APP_NAME))
            .child(
                section("About", "")
                    .child(body("Free for non-commercial use (PolyForm Noncommercial License 1.0.0)."))
                    .child(body(
                        "We are not affiliated with Behaviour Interactive. Dead by Daylight is a trademark of Behaviour Interactive Inc.",
                    )),
            )
            .child(
                section("Data", "")
                    .child(body("Settings: config.toml, statistics and undo history: stats.json"))
                    .child(code_block(dir.display().to_string()))
                    .child(div().flex().child(Button::new("open-dir").label("Open data folder").secondary().on_click(
                        move |_, _, cx| cx.reveal_path(&dir_for_btn),
                    ))),
            )
    }
}
