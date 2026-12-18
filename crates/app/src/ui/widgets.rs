//! Small styled building blocks shared by the pages (plain GPUI elements, colours from `theme`).
//! Modelled on the TaahAce component library: borderless layered surfaces, eyebrow headings,
//! soft tinted badges and alerts.

use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::theme::*;

pub const MONO: &str = "Consolas";

/// Rounded surface panel (library: `.ta-card`).
pub fn card() -> Div {
    div().flex().flex_col().gap_4().p_5().rounded(px(RADIUS_LG)).bg(col(SURFACE))
}

/// Card with an eyebrow heading and an optional one-line description under it.
pub fn section(title: &str, description: &str) -> Div {
    card().child(
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(eyebrow(title))
            .when(!description.is_empty(), |d| d.child(muted(description.to_string()))),
    )
}

/// Page header: big title.
pub fn page_title(title: &str) -> Div {
    div().flex().flex_col().child(
        div()
            .text_size(px(26.))
            .line_height(px(32.))
            .font_weight(FontWeight::EXTRA_BOLD)
            .text_color(col(TEXT))
            .child(title.to_string()),
    )
}

/// Small upper-case heading (library: `.ta-eyebrow`).
pub fn eyebrow(title: &str) -> Div {
    div()
        .text_size(px(11.5))
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_color(col(TEXT_SOFT))
        .child(title.to_uppercase())
}

pub fn muted(text: impl Into<SharedString>) -> Div {
    div().text_size(px(13.)).line_height(px(19.)).text_color(col(MUTED)).child(text.into())
}

pub fn body(text: impl Into<SharedString>) -> Div {
    div().text_size(px(14.)).line_height(px(21.)).text_color(col(TEXT)).child(text.into())
}

/// Big number with a label (statistics). `accent` paints the number orange.
pub fn stat_card(label: &str, value: String, accent: bool) -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .gap_1()
        .px_4()
        .py_3()
        .rounded(px(RADIUS_MD))
        .bg(col(INSET))
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(col(MUTED))
                .child(label.to_string()),
        )
        .child(
            div()
                .text_size(px(28.))
                .line_height(px(32.))
                .font_weight(FontWeight::BLACK)
                .text_color(if accent { col(ACCENT) } else { col(TEXT) })
                .child(value),
        )
}

/// Keyboard key chip ("Shift+F5"), library: `.ta-kbd` (thicker bottom border).
pub fn kbd(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .px_2()
        .py(px(3.))
        .rounded(px(6.))
        .bg(col(INSET))
        .border_1()
        .border_b_2()
        .border_color(col(LINE))
        .font_family(MONO)
        .text_size(px(12.5))
        .text_color(col(TEXT_SOFT))
        .child(text.into())
}

/// Monospace text block (URLs, paths).
pub fn code_block(text: impl Into<SharedString>) -> Div {
    div()
        .px_3()
        .py_2()
        .rounded(px(RADIUS_MD))
        .bg(col(INSET))
        .border_1()
        .border_color(col(BORDER))
        .font_family(MONO)
        .text_size(px(13.))
        .text_color(col(TEXT_SOFT))
        .child(text.into())
}

/// Coloured status dot + text.
pub fn status_line(color: u32, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(div().flex_none().size(px(7.)).rounded_full().bg(col(color)))
        .child(div().text_size(px(12.5)).text_color(col(TEXT_SOFT)).child(text.into()))
}

/// Pill badge with a soft tinted background (library: `.ta-badge`).
pub fn badge(fg: u32, bg: u32, text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap_1()
        .px_2()
        .py(px(2.))
        .rounded_full()
        .bg(col(bg))
        .text_size(px(11.5))
        .font_weight(FontWeight::BOLD)
        .text_color(col(fg))
        .child(text.into())
}

/// Badge with a leading status dot.
pub fn dot_badge(fg: u32, bg: u32, text: impl Into<SharedString>) -> Div {
    badge(fg, bg, "").child(div().size(px(6.)).rounded_full().bg(col(fg))).child(text.into())
}

/// The soft background that goes with a status colour.
fn soft_of(color: u32) -> u32 {
    match color {
        DANGER => DANGER_SOFT,
        WARN => WARN_SOFT,
        SUCCESS => SUCCESS_SOFT,
        ACCENT => ACCENT_SOFT,
        _ => HOVER,
    }
}

fn icon_of(color: u32) -> IconName {
    match color {
        DANGER => IconName::CircleX,
        WARN => IconName::TriangleAlert,
        SUCCESS => IconName::CircleCheck,
        _ => IconName::Info,
    }
}

/// Neutral grey note with an info icon.
pub fn note(text: impl Into<SharedString>) -> Div {
    banner(TEXT_SOFT, text).font_weight(FontWeight::NORMAL)
}

/// Full-width message box (info / warning / error) with text (library: `.ta-alert`).
pub fn banner(color: u32, text: impl Into<SharedString>) -> Div {
    banner_box(color).child(div().flex_1().min_w_0().child(text.into()))
}

/// The box of a banner (icon included); add children yourself.
pub fn banner_box(color: u32) -> Div {
    // neutral notes (any colour without a soft variant) get grey text
    let fg = if soft_of(color) == HOVER { TEXT_SOFT } else { color };
    div()
        .flex()
        .items_start()
        .gap_3()
        .px_4()
        .py_3()
        .rounded(px(RADIUS_MD))
        .bg(col(soft_of(color)))
        .text_size(px(13.))
        .line_height(px(19.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(col(fg))
        .child(div().flex_none().pt(px(2.)).child(Icon::new(icon_of(color)).size_4()))
}

/// Label on the left, control on the right.
pub fn setting_row(label: &str, hint: &str, control: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_6()
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(col(TEXT))
                        .child(label.to_string()),
                )
                .when(!hint.is_empty(), |d| d.child(muted(hint.to_string()))),
        )
        .child(div().flex_none().child(control))
}

/// Thin divider line between rows inside a card.
pub fn divider() -> Div {
    div().h(px(1.)).w_full().bg(col(BORDER))
}

/// Error / warning text under a control.
pub fn field_message(color: u32, text: impl Into<SharedString>) -> Div {
    div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(col(color)).child(text.into())
}
