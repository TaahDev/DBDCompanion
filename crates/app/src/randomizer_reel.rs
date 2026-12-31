//! The on-screen killer randomizer: five killer cards and an arrow that points at the middle one
//! from above (same look, measurements and movement as the OBS page `web/overlay-randomizer`).

use std::time::Instant;

use dbd_core::{Killer, RandomizerSnapshot, SPIN_MS, VISIBLE_CARDS};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::assets::FONT_HEAVY;
use crate::killer_images;
use crate::overlay::{BAR_RGB, WHITE};

const WIDTH: f32 = 680.0;
const HEIGHT: f32 = 190.0;
const CARD_TOP: f32 = 26.0;
const CARD_WIDTH: f32 = 122.0;
const CARD_HEIGHT: f32 = 156.0;
/// Card width plus the gap to the next card.
const PITCH: f32 = 132.0;
const ROW_WIDTH: f32 = 650.0;
const PORTRAIT: f32 = 112.0;
const SIDE: f32 = (VISIBLE_CARDS / 2) as f32;
/// The other cards dim this long after the reel has stopped …
const SETTLE_MS: u64 = 300;
/// … to this opacity.
const DIMMED: f32 = 0.4;
/// Side length of the small portrait files, in pixels.
const SMALL_PORTRAIT_PX: f32 = 128.0;

/// `true` while the picture still changes (spin plus the dimming after it).
pub fn is_animating(r: &RandomizerSnapshot, now: Instant) -> bool {
    r.elapsed_ms(now).is_some_and(|ms| ms < SPIN_MS + SETTLE_MS)
}

/// The whole overlay at scale `s`; `opacity` is the one of the card backgrounds.
pub fn reel(r: &RandomizerSnapshot, now: Instant, accent: u32, opacity: f32, s: f32, window: &mut Window, cx: &mut App) -> Div {
    let u = move |x: f32| px(x * s);
    let small = PORTRAIT * s * window.scale_factor() <= SMALL_PORTRAIT_PX;
    if r.is_spinning(now) {
        // decode the portraits of the whole reel now, not when their card comes into view
        for k in r.reel() {
            if let Some(image) = killer_images::portrait(k.slug, small) {
                let _ = image.get_render_image(window, cx);
            }
        }
    }

    let pos = r.position(now) as f32;
    let winner = r.result(now).map(|_| r.target());
    let settled = match r.elapsed_ms(now) {
        Some(ms) => (ms.saturating_sub(SPIN_MS) as f32 / SETTLE_MS as f32).min(1.0),
        None => 0.0,
    };

    let mut row = div().absolute().left(u((WIDTH - ROW_WIDTH) / 2.0)).top(u(CARD_TOP)).w(u(ROW_WIDTH)).h(u(CARD_HEIGHT)).overflow_hidden();
    for (i, killer) in r.reel().iter().copied().enumerate() {
        let offset = i as f32 - pos;
        // cards fade in and out at the edges
        let edge = ((SIDE + 0.8 - offset.abs()) / 0.8).clamp(0.0, 1.0);
        if edge <= 0.0 {
            continue;
        }
        let is_winner = winner == Some(i);
        let dim = if is_winner { 1.0 } else { 1.0 - (1.0 - DIMMED) * settled };
        row = row.child(
            card(killer, small, is_winner.then_some(accent), opacity, s)
                .absolute()
                .top_0()
                .left(u((offset + SIDE) * PITCH))
                .opacity(edge * dim),
        );
    }
    div().relative().flex_none().w(u(WIDTH)).h(u(HEIGHT)).child(row).child(arrow(accent, s))
}

/// One card: portrait above the name; the drawn killer gets a frame in the accent colour.
fn card(killer: &Killer, small: bool, frame: Option<u32>, opacity: f32, s: f32) -> Div {
    let u = move |x: f32| px(x * s);
    let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    div()
        .w(u(CARD_WIDTH))
        .h(u(CARD_HEIGHT))
        .rounded(u(12.))
        .bg(rgba((BAR_RGB << 8) | alpha))
        .border(u(3.))
        .border_color(frame.map_or(rgba(0), rgb))
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .flex_none()
                .mt(u(4.))
                .size(u(PORTRAIT))
                .when_some(killer_images::portrait(killer.slug, small), |d, image| {
                    d.child(img(image).size_full().object_fit(ObjectFit::Contain))
                }),
        )
        .child(
            div()
                .mt(u(9.))
                .font_family(FONT_HEAVY)
                .text_size(u(12.))
                .line_height(u(16.))
                .text_color(rgb(WHITE))
                .whitespace_nowrap()
                .child(killer.short_name()),
        )
}

/// The triangle above the middle card, pointing down, with a dark outline.
fn arrow(accent: u32, s: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let at = |x: f32, y: f32| point(bounds.origin.x + px(x * s), bounds.origin.y + px(y * s));
            let triangle = |corners: [(f32, f32); 3], color: Rgba, window: &mut Window| {
                let mut path = PathBuilder::fill();
                path.move_to(at(corners[0].0, corners[0].1));
                path.line_to(at(corners[1].0, corners[1].1));
                path.line_to(at(corners[2].0, corners[2].1));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            };
            triangle([(0.4, 0.4), (39.6, 0.4), (20., 30.4)], rgba((BAR_RGB << 8) | 0xE6), window);
            triangle([(3., 2.), (37., 2.), (20., 28.)], rgb(accent), window);
        },
    )
    .absolute()
    .left(px((WIDTH / 2.0 - 20.0) * s))
    .top(px(2.0 * s))
    .w(px(40.0 * s))
    .h(px(31.0 * s))
}
