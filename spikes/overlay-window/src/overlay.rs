//! Rough GPUI rebuild of docs/reference/streak-overlay.png.

use gpui_kit::*;

use crate::win32::RawHwnd;

pub const CYAN: u32 = 0x1FE5F2;
const TILE_BG: u32 = 0x1A1A1A;

pub struct StreakState {
    pub current: u32,
    pub pb: u32,
    pub total: u32,
    pub escapes: u32,
    pub locked: bool,
    pub keep_layered: bool,
    pub overlay_hwnd: Option<RawHwnd>,
}

impl StreakState {
    pub fn demo(locked: bool, keep_layered: bool) -> Self {
        Self {
            current: 5,
            pb: 5,
            total: 12,
            escapes: 11,
            locked,
            keep_layered,
            overlay_hwnd: None,
        }
    }

    pub fn record(&mut self, escaped: bool, cx: &mut Context<Self>) {
        self.total += 1;
        if escaped {
            self.escapes += 1;
            self.current += 1;
            self.pb = self.pb.max(self.current);
        } else {
            self.current = 0;
        }
        cx.notify();
    }

    pub fn escape_rate(&self) -> u32 {
        if self.total == 0 {
            0
        } else {
            ((self.escapes as f32 / self.total as f32) * 100.0).round() as u32
        }
    }
}

pub struct OverlayView {
    state: Entity<StreakState>,
}

impl OverlayView {
    pub fn new(state: Entity<StreakState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self { state }
    }
}

fn tile(value: String, label: &'static str) -> Div {
    div()
        .w(px(140.))
        .h(px(46.))
        .px_4()
        .flex()
        .items_center()
        .justify_between()
        .rounded(px(12.))
        .bg(rgba((TILE_BG << 8) | 0xD9)) // ~85 % opacity
        .child(
            div()
                .text_size(px(22.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(0xFFFFFF))
                .child(value),
        )
        .child(
            div()
                .text_size(px(17.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(CYAN))
                .child(label),
        )
}

impl Render for OverlayView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        let locked = s.locked;

        let content = div()
            .flex()
            .flex_col()
            .gap_2()
            .font_family("Segoe UI")
            // header: icon + title
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(
                        // stand-in for the exit-gate icon
                        div()
                            .w(px(14.))
                            .h(px(20.))
                            .border_2()
                            .border_color(rgb(0xFFFFFF))
                            .rounded(px(2.)),
                    )
                    .child(
                        div()
                            .text_size(px(26.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(CYAN))
                            .child("STREAK"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_4()
                    // left: current
                    .child(
                        div()
                            .w(px(150.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(
                                div()
                                    .text_size(px(72.))
                                    .line_height(px(80.))
                                    .font_weight(FontWeight::BLACK)
                                    .text_color(rgb(0xFFFFFF))
                                    .child(s.current.to_string()),
                            )
                            .child(
                                div()
                                    .text_size(px(19.))
                                    .font_weight(FontWeight::BLACK)
                                    .text_color(rgb(CYAN))
                                    .child("CURRENT"),
                            ),
                    )
                    // right: tiles
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(tile(s.pb.to_string(), "PB"))
                            .child(tile(s.total.to_string(), "TOTAL"))
                            .child(tile(format!("{}%", s.escape_rate()), "ER")),
                    ),
            );

        let root = div()
            .id("overlay-root")
            .size_full()
            .p_3()
            .rounded(px(14.))
            .child(content);

        if locked {
            root
        } else {
            // Unlocked: visible frame + hint, whole surface drags the window (HTCAPTION).
            root.border_2()
                .border_dashed()
                .border_color(rgb(CYAN))
                .bg(rgba(0x00000055))
                .window_control_area(WindowControlArea::Drag)
                .cursor_move()
                .child(
                    div()
                        .absolute()
                        .bottom(px(4.))
                        .left(px(10.))
                        .text_size(px(11.))
                        .text_color(rgb(CYAN))
                        .child("ENTSPERRT – ziehen zum Verschieben"),
                )
        }
    }
}
