//! The on-screen overlays: GPUI views (same look as the OBS pages, `web/overlay-streak` and
//! `web/overlay-killer-streak`, measurements from `web/tokens.json`) and the creation of their
//! transparent, click-through windows. One per overlay, see [`OverlayId`].
//!
//! Look (taken from the "banner" overlay of DBDRanked): a dark bar with a gradient whose left and
//! right edges are slanted by 9°, the current streak as a big number on the left and, beside it, the
//! editable title in heavy Montserrat above a row of pill badges – Best, Total, Escape – each with an
//! accent-coloured icon, the number and a small label. The killer streak overlay is the same bar
//! with the portrait of the selected killer on the right and "Avg" instead of "Escape". The 1v1
//! timer is drawn by `duel_bar` on the same bar, the killer cards of the randomizer by `randomizer_reel`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use dbd_core::{
    DUEL_OVERLAY_BASE_HEIGHT, DUEL_OVERLAY_BASE_WIDTH, DuelOverlayView, KILLER_OVERLAY_BASE_HEIGHT,
    KILLER_OVERLAY_BASE_WIDTH, KillerOverlayView, OVERLAY_BASE_HEIGHT, OVERLAY_BASE_WIDTH, OverlayPosition,
    OverlayView, RANDOMIZER_OVERLAY_BASE_HEIGHT, RANDOMIZER_OVERLAY_BASE_WIDTH, Settings, app_info,
};
use gpui_kit::prelude::*;
use gpui_kit::*;
use overlay_win::{OverlayOptions, OverlayWindow};

use crate::assets::{FONT_HEAVY, FONT_SEMI};
use crate::convert::{parse_hex_color, to_placement};
use crate::duel_bar;
use crate::killer_images;
use crate::model::AppModel;
use crate::randomizer_reel;

/// The overlays the app knows. Each one has its own window, look, position, lock and visibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OverlayId {
    Streak,
    Killer,
    Duel,
    Randomizer,
}

impl OverlayId {
    pub const ALL: [OverlayId; 4] = [OverlayId::Streak, OverlayId::Killer, OverlayId::Duel, OverlayId::Randomizer];

    /// Number of overlays (length of the per-overlay arrays).
    pub const COUNT: usize = Self::ALL.len();

    /// Position in per-overlay arrays.
    pub const fn index(self) -> usize {
        match self {
            OverlayId::Streak => 0,
            OverlayId::Killer => 1,
            OverlayId::Duel => 2,
            OverlayId::Randomizer => 3,
        }
    }

    fn window_title(self) -> String {
        match self {
            OverlayId::Streak => app_info::overlay_window_title(),
            OverlayId::Killer => app_info::killer_overlay_window_title(),
            OverlayId::Duel => app_info::duel_overlay_window_title(),
            OverlayId::Randomizer => app_info::randomizer_overlay_window_title(),
        }
    }
}

/// What the window of an overlay needs from the settings: size, saved position, lock, visibility.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowSpec {
    base: (u32, u32),
    scale: f64,
    pub position: Option<OverlayPosition>,
    pub locked: bool,
    pub visible: bool,
}

impl WindowSpec {
    /// Only the overlay whose page is open in the app is shown on screen: every other one is
    /// hidden, whatever its "Show overlay" switch says.
    pub fn shown_only_if(mut self, active: bool) -> Self {
        self.visible &= active;
        self
    }

    pub fn of(id: OverlayId, s: &Settings) -> Self {
        match id {
            OverlayId::Streak => Self {
                base: (OVERLAY_BASE_WIDTH, OVERLAY_BASE_HEIGHT),
                scale: s.overlay.scale,
                position: s.overlay.position.clone(),
                locked: s.overlay.locked,
                visible: s.overlay.visible,
            },
            OverlayId::Killer => Self {
                base: (KILLER_OVERLAY_BASE_WIDTH, KILLER_OVERLAY_BASE_HEIGHT),
                scale: s.killer_overlay.scale,
                position: s.killer_overlay.position.clone(),
                locked: s.killer_overlay.locked,
                visible: s.killer_overlay.visible,
            },
            OverlayId::Duel => Self {
                base: (DUEL_OVERLAY_BASE_WIDTH, DUEL_OVERLAY_BASE_HEIGHT),
                scale: s.duel_overlay.scale,
                position: s.duel_overlay.position.clone(),
                locked: s.duel_overlay.locked,
                visible: s.duel_overlay.visible,
            },
            OverlayId::Randomizer => Self {
                base: (RANDOMIZER_OVERLAY_BASE_WIDTH, RANDOMIZER_OVERLAY_BASE_HEIGHT),
                scale: s.randomizer_overlay.scale,
                position: s.randomizer_overlay.position.clone(),
                locked: s.randomizer_overlay.locked,
                visible: s.randomizer_overlay.visible,
            },
        }
    }

    /// Window size in physical pixels at `dpi_scale` (1.0 = 96 dpi), rounded up.
    pub fn size_px(&self, dpi_scale: f64) -> (u32, u32) {
        let f = self.scale * dpi_scale.max(0.1);
        ((f64::from(self.base.0) * f).ceil() as u32, (f64::from(self.base.1) * f).ceil() as u32)
    }
}

pub(crate) const BAR_RGB: u32 = 0x0E0E12;
pub(crate) const WHITE: u32 = 0xFFFFFF;
/// Badge background: white at 10 %.
pub(crate) const BADGE_BG: u32 = 0xFFFFFF1A;
/// Thin line between the streak number and the rest: white at 18 %.
pub(crate) const DIVIDER: u32 = 0xFFFFFF2E;
/// Badge label: white at 60 %.
const LABEL_COLOR: u32 = 0xFFFFFF99;
/// Opacity setting at which the bar has exactly the gradient of the design (0.94 → 0.70).
const DESIGN_OPACITY: f32 = 0.85;
/// Slant of the left and right edge.
const SKEW_DEG: f32 = 9.0;

/// Redraw interval of the 1v1 timer while it runs (about 25 frames per second).
const TIMER_TICK: Duration = Duration::from_millis(40);

pub struct OverlayRoot {
    model: Entity<AppModel>,
    id: OverlayId,
    /// A task redraws the overlay while the 1v1 timer runs (idle overlays redraw on changes only).
    ticking: bool,
    _subs: Vec<Subscription>,
}

impl OverlayRoot {
    pub fn new(model: Entity<AppModel>, id: OverlayId, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut subs = vec![cx.observe(&model, |_, _, cx| cx.notify())];
        // dragging (unlocked) moves the window: let the model save the position
        subs.push(cx.observe_window_bounds(window, move |this, _, cx| {
            this.model.update(cx, |m, cx| m.note_overlay_bounds_changed(id, cx));
        }));
        Self { model, id, ticking: false, _subs: subs }
    }

    /// Starts the task that redraws the overlay every [`TIMER_TICK`] for as long as the 1v1 timer
    /// runs. It ends by itself when the timer stops, so an idle overlay costs nothing.
    fn ensure_ticker(&mut self, cx: &mut Context<Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TIMER_TICK).await;
                let keep = this.update(cx, |this, cx| {
                    let m = this.model.read(cx);
                    let running = m.snapshot.duel.is_running();
                    // a hidden window needs no frames
                    let visible = m.window_spec(this.id).visible;
                    if !running {
                        this.ticking = false;
                    }
                    if running && visible {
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

    /// The bar of the 1v1 timer (plus scale, lock and accent colour for the frame around it).
    fn duel_card(&mut self, cx: &mut Context<Self>) -> (Div, f32, bool, u32) {
        let (duel, settings) = {
            let snap = &self.model.read(cx).snapshot;
            (snap.duel.clone(), snap.settings.clone())
        };
        let o = &settings.duel_overlay;
        let view = DuelOverlayView::new(&duel, o);
        let running = duel.is_running();
        if running {
            self.ensure_ticker(cx);
        }
        let elapsed = duel.elapsed_ms(Instant::now());
        let pulse = if running { duel_bar::pulse(elapsed) } else { 1.0 };
        let scale = o.scale as f32;
        let accent = parse_hex_color(&view.accent).unwrap_or(0x00FBFF);
        (duel_bar::card(&view, elapsed, pulse, scale), scale, o.locked, accent)
    }

    /// The cards of the killer randomizer. Asks for the next frame while they move; a hidden window
    /// needs none (showing it changes the model, which redraws it).
    fn randomizer_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (Div, f32, bool, u32) {
        let (randomizer, settings, visible) = {
            let m = self.model.read(cx);
            (m.snapshot.randomizer.clone(), m.snapshot.settings.clone(), m.window_spec(self.id).visible)
        };
        let o = &settings.randomizer_overlay;
        let now = Instant::now();
        if visible && randomizer_reel::is_animating(&randomizer, now) {
            window.request_animation_frame();
        }
        let scale = o.scale as f32;
        let accent = parse_hex_color(&o.accent_color).unwrap_or(0xFF2D2D);
        let card = randomizer_reel::reel(&randomizer, now, accent, o.tile_opacity as f32, scale, window, cx);
        (card, scale, o.locked, accent)
    }
}

/// Size of the killer portrait at scale 1.0 (the bar is 68 px high inside its padding).
const PORTRAIT_SIZE: f32 = 64.0;
/// Thin light ring around the circular portrait: white at 28 %.
const PORTRAIT_RING: u32 = 0xFFFFFF47;

/// The killer portrait on the right of the bar.
struct Portrait {
    image: Arc<Image>,
    /// In a circle with a fill and a thin ring (off: the bare portrait).
    framed: bool,
    /// Fill of the circle, `0xRRGGBB`.
    fill: u32,
}

/// Everything one bar shows. Built from the streak view or from the killer view.
struct Bar {
    title: String,
    accent: u32,
    opacity: f32,
    number: u32,
    /// (icon, value, label) per visible badge.
    badges: Vec<(&'static str, String, &'static str)>,
    portrait: Option<Portrait>,
}

impl Bar {
    fn streak(v: &OverlayView) -> Self {
        let mut badges = Vec::new();
        if v.tiles.pb {
            badges.push(("icons/trophy.svg", v.pb.to_string(), "Best"));
        }
        if v.tiles.total {
            badges.push(("icons/swords.svg", v.total.to_string(), "Total"));
        }
        if v.tiles.er {
            badges.push(("icons/door-open.svg", format!("{}%", v.er), "Escape"));
        }
        Self {
            title: v.title.clone(),
            accent: parse_hex_color(&v.accent).unwrap_or(0x00FBFF),
            opacity: v.tile_opacity as f32,
            number: v.current,
            badges,
            portrait: None,
        }
    }

    fn killer(v: &KillerOverlayView) -> Self {
        let mut badges = Vec::new();
        if v.tiles.pb {
            badges.push(("icons/trophy.svg", v.pb.to_string(), "Best"));
        }
        if v.tiles.total {
            badges.push(("icons/swords.svg", v.total.to_string(), "Total"));
        }
        if v.tiles.avg {
            badges.push(("icons/skull.svg", format!("{}K", v.avg), "Avg"));
        }
        let portrait = if v.portrait {
            killer_images::portrait(&v.slug, false).map(|image| Portrait {
                image,
                framed: v.portrait_frame,
                fill: parse_hex_color(&v.portrait_color).unwrap_or(0x161214),
            })
        } else {
            None
        };
        Self {
            title: v.title.clone(),
            accent: parse_hex_color(&v.accent).unwrap_or(0x00FBFF),
            opacity: v.tile_opacity as f32,
            number: v.current,
            badges,
            portrait,
        }
    }
}

/// The killer portrait: a circle with a fill and a thin ring, the portrait cropped to it – or the
/// bare portrait (like the banner overlay of DBDRanked).
fn portrait_element(s: f32, p: Portrait) -> Div {
    let u = move |v: f32| px(v * s);
    let slot = div().flex_none().size(u(PORTRAIT_SIZE)).ml(u(18.)).flex().items_center().justify_center();
    if p.framed {
        slot.rounded_full()
            .overflow_hidden()
            .bg(rgb(p.fill))
            .border_1()
            .border_color(rgba(PORTRAIT_RING))
            .child(img(p.image).size_full().rounded_full().object_fit(ObjectFit::Cover))
    } else {
        slot.child(img(p.image).size_full().object_fit(ObjectFit::Contain))
    }
}

/// The slanted, gradient bar behind title and badges: a parallelogram that fills the card and
/// sticks out by `tan(9°) * height / 2` (≈ 7 px) on both sides (like `skewX(-9deg)` in CSS).
pub(crate) fn bar_background(opacity: f32, bleed: Pixels) -> impl IntoElement {
    let k = opacity.clamp(0., 1.) / DESIGN_OPACITY;
    let alpha = move |a: f32| (a * k).min(1.0);
    let color = move |a: f32| rgba((BAR_RGB << 8) | (alpha(a) * 255.0).round() as u32);
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            // the canvas is `bleed` wider than the card on both sides (room for the slanted corners)
            let (x, y, w, h) = (bounds.origin.x + bleed, bounds.origin.y, bounds.size.width - bleed * 2.0, bounds.size.height);
            let d = h * (SKEW_DEG.to_radians().tan() / 2.0);
            let mut path = PathBuilder::fill();
            path.move_to(point(x + d, y));
            path.line_to(point(x + w + d, y));
            path.line_to(point(x + w - d, y + h));
            path.line_to(point(x - d, y + h));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, linear_gradient(100., linear_color_stop(color(0.94), 0.4), linear_color_stop(color(0.70), 1.0)));
            }
        },
    )
    .absolute()
    .top_0()
    .bottom_0()
    .left(-bleed)
    .right(-bleed)
}

/// One pill: accent icon, value, small label (e.g. trophy · 12 · Best).
fn badge(s: f32, icon: &'static str, value: String, label: &'static str, accent: u32) -> Div {
    let u = move |v: f32| px(v * s);
    div()
        .h(u(26.))
        .px(u(10.))
        .flex()
        .flex_none()
        .items_center()
        .rounded_full()
        .bg(rgba(BADGE_BG))
        .child(svg().path(icon).flex_none().size(u(17.)).mr(u(6.)).text_color(rgb(accent)))
        .child(
            div()
                .font_family(FONT_HEAVY)
                .text_size(u(16.))
                .line_height(u(20.))
                .text_color(rgb(WHITE))
                .child(value),
        )
        .child(
            div()
                .ml(u(6.))
                .font_family(FONT_SEMI)
                .text_size(u(12.))
                .line_height(u(16.))
                .text_color(rgba(LABEL_COLOR))
                .child(label),
        )
}

/// The card of the streak and killer streak overlays: big number, title, badges, portrait.
fn bar_card(bar: Bar, s: f32) -> Div {
    let u = move |x: f32| px(x * s);
    let accent = bar.accent;

    let mut badges = div().flex().gap(u(10.));
    for (icon, value, label) in &bar.badges {
        badges = badges.child(badge(s, *icon, value.clone(), *label, accent));
    }
    let has_badges = !bar.badges.is_empty();

    // right of the number: title above the badges
    let side = div()
        .flex()
        .flex_col()
        .flex_none()
        .when(!bar.title.is_empty(), |d| {
            d.child(
                div()
                    .when(has_badges, |t| t.mb(u(7.)))
                    .font_family(FONT_HEAVY)
                    .text_size(u(22.))
                    .line_height(u(24.))
                    .text_color(rgb(WHITE))
                    .whitespace_nowrap()
                    .child(bar.title.clone()),
            )
        })
        .when(has_badges, |d| d.child(badges));

    // big streak number with a thin divider line on its right
    let number = div()
        .flex()
        .flex_none()
        .justify_center()
        .min_w(u(40.))
        .mr(u(18.))
        .pr(u(18.))
        .border_r_2()
        .border_color(rgba(DIVIDER))
        .font_family(FONT_HEAVY)
        .text_size(u(64.))
        .line_height(u(68.))
        .text_color(rgb(WHITE))
        .child(bar.number.to_string());

    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .py(u(12.))
        .pl(u(32.))
        .pr(u(34.))
        .child(bar_background(bar.opacity, u(12.)))
        .child(number)
        .child(side)
        .when_some(bar.portrait, |d, p| d.child(portrait_element(s, p)))
}

impl Render for OverlayRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (card, s, locked, accent) = match self.id {
            OverlayId::Streak | OverlayId::Killer => {
                let snap = &self.model.read(cx).snapshot;
                let (bar, scale, locked) = if self.id == OverlayId::Streak {
                    let o = &snap.settings.overlay;
                    (Bar::streak(&snap.overlay_view()), o.scale as f32, o.locked)
                } else {
                    let o = &snap.settings.killer_overlay;
                    (Bar::killer(&snap.killer_view()), o.scale as f32, o.locked)
                };
                let accent = bar.accent;
                (bar_card(bar, scale), scale, locked, accent)
            }
            OverlayId::Duel => self.duel_card(cx),
            OverlayId::Randomizer => self.randomizer_card(window, cx),
        };
        let u = move |x: f32| px(x * s);

        // left margin: the slanted corners of the bar stick out to the left (the taller 1v1 bar by
        // ~10 px, so it needs a bit more and a narrower card to keep its right corners inside)
        let margin = match self.id {
            OverlayId::Streak | OverlayId::Killer => 8.,
            OverlayId::Duel => 12.,
            OverlayId::Randomizer => 0.,
        };
        let content = div().size_full().flex().items_start().pl(u(margin)).child(card);

        let root = div()
            .id("overlay-root")
            .size_full()
            .rounded(u(8.));

        if locked {
            root.child(content)
        } else {
            // Unlocked: visible dashed frame + hint; the whole surface drags the window (HTCAPTION).
            root.border_2()
                .border_dashed()
                .border_color(rgb(accent))
                .bg(rgba(0x00000066))
                .window_control_area(WindowControlArea::Drag)
                .cursor_move()
                .child(content)
                .child(
                    div()
                        .absolute()
                        .bottom(u(4.))
                        .left(u(12.))
                        .font_family(FONT_SEMI)
                        .text_size(u(11.))
                        .text_color(rgb(accent))
                        .child("UNLOCKED – drag to move"),
                )
        }
    }
}

/// Places the window according to the saved position and sizes it for the current DPI. The
/// DPI can change by moving the window to another monitor, so size and position are settled
/// in two rounds. Must not run inside an `App` borrow (see `AppModel::apply_overlay_window`).
pub fn place_and_size(ow: &OverlayWindow, id: OverlayId, spec: &WindowSpec) {
    let saved = spec.position.as_ref().map(to_placement);
    let size = |ow: &OverlayWindow| {
        let (w, h) = spec.size_px(ow.scale_factor());
        (w as i32, h as i32)
    };
    // A never-moved overlay goes to the default spot (top left), the same for every overlay: only
    // the one whose page is open is shown, so they do not need to avoid each other.
    let place = |ow: &OverlayWindow, size: (i32, i32)| {
        ow.restore_placement(saved.as_ref(), size);
    };
    let first = size(ow);
    ow.set_size(first.0, first.1);
    place(ow, first);
    let second = size(ow);
    if second != first {
        ow.set_size(second.0, second.1);
        place(ow, second);
    }
    let r = ow.rect();
    log::info!(
        "{id:?} overlay window at {},{} size {}x{} (dpi {}, saved position: {})",
        r.left,
        r.top,
        r.width(),
        r.height(),
        ow.dpi(),
        saved.is_some()
    );
}

/// Brings an existing overlay window in line with the settings (lock, visibility, size).
/// Must not run inside an `App` borrow.
pub fn apply_settings_to_window(ow: &OverlayWindow, id: OverlayId, spec: &WindowSpec) {
    if !ow.is_valid() {
        return;
    }
    if ow.is_click_through() != spec.locked {
        ow.set_click_through(spec.locked);
        log::info!("{id:?} overlay {}", if spec.locked { "locked (click-through)" } else { "unlocked (movable)" });
    }
    let (w, h) = spec.size_px(ow.scale_factor());
    let r = ow.rect();
    if r.width() != w as i32 || r.height() != h as i32 {
        log::debug!("{id:?} overlay resize {}x{} -> {w}x{h}", r.width(), r.height());
        ow.set_size(w as i32, h as i32);
    }
    if ow.is_visible() != spec.visible {
        ow.set_visible(spec.visible);
        log::info!("{id:?} overlay {}", if spec.visible { "shown" } else { "hidden" });
    }
}


/// Opens the window of one overlay. Errors of the async window creation are logged.
pub fn open_overlay_window(model: Entity<AppModel>, id: OverlayId, cx: &mut App) {
    let model_for_task = model.clone();
    let spec = model.read(cx).window_spec(id);
    let (base_w, base_h) = spec.base;
    let size = size(px(base_w as f32 * spec.scale as f32), px(base_h as f32 * spec.scale as f32));
    // the two overlays start at different spots; the real position is set once the window exists
    let origin = point(px(120.), px(120. + 140. * id.index() as f32));
    let bounds = Bounds::new(origin, size);
    let task = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(id.window_title().into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            focus: false,
            show: false,
            kind: WindowKind::PopUp,
            is_movable: true,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            // the overlay is never active; GPUI would cap an inactive window at ~30 fps
            inactive_frame_interval: None,
            ..Default::default()
        },
        {
            let locked = spec.locked;
            move |window, cx| {
                match OverlayWindow::from_window(window) {
                    Some(ow) => {
                        ow.setup(OverlayOptions::default());
                        ow.set_click_through(locked);
                        model.update(cx, |m, _| m.overlays[id.index()] = Some(ow));
                    }
                    None => log::error!("could not get the HWND of the {id:?} overlay window"),
                }
                cx.new(|cx| OverlayRoot::new(model.clone(), id, window, cx))
            }
        },
    );
    let model = model_for_task;
    cx.spawn(async move |cx| {
        if let Err(e) = task.await {
            log::error!("opening the {id:?} overlay window failed: {e:#}");
            return;
        }
        // window exists now: move + size it outside of any App borrow, then show it
        let ow = cx.update(|cx| model.read(cx).overlays[id.index()]);
        if let Some(ow) = ow {
            place_and_size(&ow, id, &spec);
            // Every window is shown once, even if it should stay hidden: a GPUI window that was
            // never shown keeps requesting frames and pins the main thread at ~100% of a core.
            // Show + hide in the same message-loop turn, so nothing reaches the screen.
            ow.set_visible(true);
            if !spec.visible {
                ow.set_visible(false);
            }
            log::info!("{id:?} overlay window ready (visible: {}, locked: {})", spec.visible, spec.locked);
        }
    })
    .detach();
}
