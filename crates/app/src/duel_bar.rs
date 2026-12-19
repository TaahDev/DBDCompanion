//! The bar of the on-screen 1v1 timer: player, big timer, player on the slanted bar of the other
//! overlays (same look as the OBS page `web/overlay-duel`).
//!
//! Each player panel shows the name (with the series wins), a role badge (survivor / killer) and
//! the saved survivor time. The centre shows the title, the timer (every character in a cell of
//! fixed width, so the digits do not jitter) and one status line.

use dbd_core::{DuelOverlayView, DuelPlayerView, DuelRole, TimerPhase, format_time};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::assets::{FONT_HEAVY, FONT_SEMI};
use crate::convert::parse_hex_color;
use crate::overlay::{BADGE_BG, DIVIDER, WHITE, bar_background};

/// Height of the bar (the window is as high).
const BAR_HEIGHT: f32 = 124.0;
const PANEL_WIDTH: f32 = 235.0;
const CENTER_WIDTH: f32 = 260.0;
const TIMER_SIZE: f32 = 52.0;
/// Width of a digit and of a `:` / `.` in the timer, in em.
const DIGIT_EM: f32 = 0.68;
const SEPARATOR_EM: f32 = 0.34;
/// Text and icon on the accent-coloured time badge of the winner.
const ON_ACCENT: u32 = 0x0E0E12;
const IDLE_DOT: u32 = 0x71717A;
const STOPPED_DOT: u32 = 0xFFB84D;
/// Accent at 24 % behind the role badge of the survivor.
const ROLE_ALPHA: u32 = 0x3D;

/// Opacity of the status dot while the timer runs: swells and fades once per 1.1 s.
pub fn pulse(elapsed_ms: u64) -> f32 {
    let phase = (elapsed_ms % 1100) as f32 / 1100.0;
    0.675 + 0.325 * (phase * std::f32::consts::TAU).cos()
}

/// The whole bar. `elapsed_ms` is what the timer shows right now, `pulse` the opacity of the status
/// dot (1.0 when nothing runs), `s` the scale of the overlay.
pub fn card(v: &DuelOverlayView, elapsed_ms: u64, pulse: f32, s: f32) -> Div {
    let accent = parse_hex_color(&v.accent).unwrap_or(0x00FBFF);
    let u = move |x: f32| px(x * s);
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(u(BAR_HEIGHT))
        .pl(u(24.))
        .pr(u(26.))
        .child(bar_background(v.tile_opacity as f32, u(12.)))
        .child(player(v, 0, accent, s))
        .child(separator(s))
        .child(centre(v, elapsed_ms, pulse, accent, s))
        .child(separator(s))
        .child(player(v, 1, accent, s))
}

/// The time as `MM:SS.cc`, every character in a cell of fixed width (the digits do not jitter while
/// the timer runs). `size` is the font size in logical pixels.
pub fn timer_row(elapsed_ms: u64, size: f32, color: u32) -> Div {
    let mut row = div()
        .flex()
        .items_center()
        .justify_center()
        .h(px(size))
        .font_family(FONT_HEAVY)
        .text_size(px(size))
        .line_height(px(size))
        .text_color(rgb(color));
    for ch in format_time(elapsed_ms).chars() {
        let em = if ch.is_ascii_digit() { DIGIT_EM } else { SEPARATOR_EM };
        row = row.child(div().flex_none().w(px(size * em)).flex().justify_center().child(ch.to_string()));
    }
    row
}

fn separator(s: f32) -> Div {
    let u = move |x: f32| px(x * s);
    div().flex_none().w(u(2.)).h(u(72.)).mx(u(13.)).bg(rgba(DIVIDER))
}

/// A pill like the badges of the other overlays: icon + content.
fn pill(s: f32, background: u32) -> Div {
    let u = move |x: f32| px(x * s);
    div().h(u(26.)).px(u(10.)).flex().flex_none().items_center().rounded_full().bg(rgba(background))
}

fn player(v: &DuelOverlayView, index: usize, accent: u32, s: f32) -> Div {
    let p: &DuelPlayerView = &v.players[index];
    let right = index == 1;
    let u = move |x: f32| px(x * s);
    let survivor = p.role == Some(DuelRole::Survivor);
    let killer = p.role == Some(DuelRole::Killer);
    let lost = v.complete && v.winner.is_some() && !p.winner;
    let opacity = if lost {
        0.6
    } else if killer {
        0.78
    } else {
        1.0
    };

    // name, and the wins of the series next to it
    let name = div()
        .min_w_0()
        .truncate()
        .font_family(FONT_HEAVY)
        .text_size(u(20.))
        .line_height(u(24.))
        .text_color(rgb(WHITE))
        .child(p.name.clone());
    let wins = div()
        .flex_none()
        .flex()
        .items_center()
        .when(right, |d| d.mr(u(10.)))
        .when(!right, |d| d.ml(u(10.)))
        .font_family(FONT_HEAVY)
        .text_size(u(15.))
        .line_height(u(18.))
        .text_color(rgb(accent))
        .child(svg().path("icons/trophy.svg").flex_none().size(u(15.)).mr(u(4.)).text_color(rgb(accent)))
        .child(p.wins.to_string());
    let name_row = div()
        .flex()
        .items_center()
        .max_w_full()
        .mb(u(9.))
        .when(right, |d| d.flex_row_reverse())
        .child(name)
        .when(v.tiles.wins, |d| d.child(wins));

    // role badge: only while a round is played, the survivor's one glows in the accent colour
    let role_badge = p.role.map(|role| {
        let (icon, label) = match role {
            DuelRole::Survivor => ("icons/door-open.svg", "Survivor"),
            DuelRole::Killer => ("icons/skull.svg", "Killer"),
        };
        let background = if survivor { (accent << 8) | ROLE_ALPHA } else { BADGE_BG };
        pill(s, background)
            .child(svg().path(icon).flex_none().size(u(17.)).mr(u(6.)).text_color(rgb(accent)))
            .child(
                div()
                    .font_family(FONT_SEMI)
                    .text_size(u(13.))
                    .line_height(u(16.))
                    .text_color(rgb(WHITE))
                    .child(label),
            )
    });

    // saved time; the winner's one is filled with the accent colour
    let (time_text, time_color, icon_color) = match p.time_ms {
        Some(ms) if p.winner => (format_time(ms), ON_ACCENT, ON_ACCENT),
        Some(ms) => (format_time(ms), WHITE, accent),
        None => ("--:--.--".to_string(), 0x66666B, accent),
    };
    let time_badge = pill(s, if p.winner { (accent << 8) | 0xFF } else { BADGE_BG })
        .child(svg().path("icons/timer.svg").flex_none().size(u(17.)).mr(u(6.)).text_color(rgb(icon_color)))
        .child(
            div()
                .font_family(FONT_HEAVY)
                .text_size(u(15.))
                .line_height(u(18.))
                .text_color(rgb(time_color))
                .child(time_text),
        );

    let pills = div()
        .flex()
        .gap(u(8.))
        .when(right, |d| d.flex_row_reverse())
        .when_some(role_badge.filter(|_| v.tiles.role), |d, b| d.child(b))
        .when(v.tiles.time, |d| d.child(time_badge));

    div()
        .flex_none()
        .w(u(PANEL_WIDTH))
        .flex()
        .flex_col()
        .justify_center()
        .when(right, |d| d.items_end())
        .opacity(opacity)
        .child(name_row)
        .child(pills)
}

fn centre(v: &DuelOverlayView, elapsed_ms: u64, pulse: f32, accent: u32, s: f32) -> Div {
    let u = move |x: f32| px(x * s);

    let color = match v.phase {
        TimerPhase::Stopped => accent,
        _ => WHITE,
    };
    let timer = timer_row(elapsed_ms, TIMER_SIZE * s, color).when(v.phase == TimerPhase::Idle, |d| d.opacity(0.5));

    // status line: dot + text
    let (dot_color, dot_opacity) = match v.phase {
        TimerPhase::Running => (accent, pulse),
        TimerPhase::Stopped => (STOPPED_DOT, 1.0),
        TimerPhase::Idle if v.complete => (accent, 1.0),
        TimerPhase::Idle => (IDLE_DOT, 1.0),
    };
    let status_color = if v.complete && v.phase == TimerPhase::Idle { rgb(accent) } else { rgba((WHITE << 8) | 0xB3) };
    let status = div()
        .flex()
        .items_center()
        .max_w_full()
        .mt(u(6.))
        .child(div().flex_none().size(u(8.)).mr(u(7.)).rounded_full().bg(rgb(dot_color)).opacity(dot_opacity))
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_family(FONT_HEAVY)
                .text_size(u(12.))
                .line_height(u(14.))
                .text_color(status_color)
                .child(v.status.to_uppercase()),
        );

    div()
        .flex_none()
        .w(u(CENTER_WIDTH))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .when(!v.title.is_empty(), |d| {
            d.child(
                div()
                    .max_w_full()
                    .mb(u(6.))
                    .truncate()
                    .font_family(FONT_HEAVY)
                    .text_size(u(12.))
                    .line_height(u(14.))
                    .text_color(rgba((WHITE << 8) | 0x99))
                    .child(v.title.to_uppercase()),
            )
        })
        .child(timer)
        .child(status)
}
