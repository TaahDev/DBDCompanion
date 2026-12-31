//! The look controls the overlays share: title, accent colour, scale and background opacity.
//! Every overlay has its own set of inputs ([`LookControls`]); the settings they write to are
//! picked by [`OverlayId`] (`look` / `look_mut`). Everything is applied live through
//! `Store::update_settings`.

use dbd_core::{OverlaySettings, Settings};
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::super::MainView;
use super::super::widgets::*;
use super::OverlayId;
use crate::convert::parse_hex_color;
use crate::theme::*;

/// Accent presets of the overlays (first = default look of the library, orange).
pub(super) const PRESETS: [(u32, &str); 8] = [
    (0xE07A2C, "#E07A2C"),
    (0x00FBFF, "#00FBFF"),
    (0x38D27A, "#38D27A"),
    (0xFFB84D, "#FFB84D"),
    (0xFF5A5A, "#FF5A5A"),
    (0xB388FF, "#B388FF"),
    (0xF472B6, "#F472B6"),
    (0xFFFFFF, "#FFFFFF"),
];

/// The look settings every overlay has, read from the settings.
#[derive(Clone, Debug)]
pub struct Look {
    /// `None`: this overlay has no title.
    pub title: Option<String>,
    pub accent: String,
    pub scale: f64,
    pub opacity: f64,
    pub locked: bool,
    pub visible: bool,
}

/// The same fields, writable.
pub struct LookMut<'a> {
    pub title: Option<&'a mut String>,
    pub accent: &'a mut String,
    pub scale: &'a mut f64,
    pub opacity: &'a mut f64,
}

impl OverlayId {
    pub fn look(self, s: &Settings) -> Look {
        match self {
            OverlayId::Streak => {
                let o = &s.overlay;
                Look {
                    title: Some(o.title.clone()),
                    accent: o.accent_color.clone(),
                    scale: o.scale,
                    opacity: o.tile_opacity,
                    locked: o.locked,
                    visible: o.visible,
                }
            }
            OverlayId::Killer => {
                let o = &s.killer_overlay;
                Look {
                    title: Some(o.title.clone()),
                    accent: o.accent_color.clone(),
                    scale: o.scale,
                    opacity: o.tile_opacity,
                    locked: o.locked,
                    visible: o.visible,
                }
            }
            OverlayId::Duel => {
                let o = &s.duel_overlay;
                Look {
                    title: Some(o.title.clone()),
                    accent: o.accent_color.clone(),
                    scale: o.scale,
                    opacity: o.tile_opacity,
                    locked: o.locked,
                    visible: o.visible,
                }
            }
            OverlayId::Randomizer => {
                let o = &s.randomizer_overlay;
                Look {
                    title: None,
                    accent: o.accent_color.clone(),
                    scale: o.scale,
                    opacity: o.tile_opacity,
                    locked: o.locked,
                    visible: o.visible,
                }
            }
        }
    }

    pub fn look_mut(self, s: &mut Settings) -> LookMut<'_> {
        match self {
            OverlayId::Streak => {
                let o = &mut s.overlay;
                LookMut {
                    title: Some(&mut o.title),
                    accent: &mut o.accent_color,
                    scale: &mut o.scale,
                    opacity: &mut o.tile_opacity,
                }
            }
            OverlayId::Killer => {
                let o = &mut s.killer_overlay;
                LookMut {
                    title: Some(&mut o.title),
                    accent: &mut o.accent_color,
                    scale: &mut o.scale,
                    opacity: &mut o.tile_opacity,
                }
            }
            OverlayId::Duel => {
                let o = &mut s.duel_overlay;
                LookMut {
                    title: Some(&mut o.title),
                    accent: &mut o.accent_color,
                    scale: &mut o.scale,
                    opacity: &mut o.tile_opacity,
                }
            }
            OverlayId::Randomizer => {
                let o = &mut s.randomizer_overlay;
                LookMut {
                    title: None,
                    accent: &mut o.accent_color,
                    scale: &mut o.scale,
                    opacity: &mut o.tile_opacity,
                }
            }
        }
    }

    /// Title a fresh install shows (and the placeholder of the title field).
    pub fn default_title(self) -> &'static str {
        match self {
            OverlayId::Streak => dbd_core::settings::DEFAULT_TITLE,
            OverlayId::Killer => dbd_core::settings::DEFAULT_KILLER_TITLE,
            OverlayId::Duel => dbd_core::settings::DEFAULT_DUEL_TITLE,
            OverlayId::Randomizer => "",
        }
    }

    /// Accent colour a fresh install shows.
    fn default_accent(self) -> &'static str {
        match self {
            OverlayId::Randomizer => dbd_core::settings::DEFAULT_RANDOMIZER_ACCENT,
            _ => dbd_core::settings::DEFAULT_ACCENT,
        }
    }

    /// Writes the default look (title, accent, scale, opacity) into the settings; position, lock
    /// and visibility stay as they are.
    pub fn reset_look(self, s: &mut Settings) {
        let d = OverlaySettings::default();
        let look = self.look_mut(s);
        if let Some(title) = look.title {
            *title = self.default_title().to_string();
        }
        *look.accent = self.default_accent().to_string();
        *look.scale = d.scale;
        *look.opacity = d.tile_opacity;
    }
}

/// The inputs of one overlay's look section.
pub(in super::super) struct LookControls {
    pub title_input: Entity<InputState>,
    pub color_input: Entity<InputState>,
    /// Pop-up colour picker behind the colour swatch (kept in sync with `color_input`).
    pub color_picker: Entity<ColorPickerState>,
    pub scale_slider: Entity<SliderState>,
    pub opacity_slider: Entity<SliderState>,
    pub color_error: Option<String>,
}

impl LookControls {
    /// Creates the inputs and wires them to the settings of `id` (the subscriptions go into `subs`).
    pub fn new(
        id: OverlayId,
        settings: &Settings,
        window: &mut Window,
        cx: &mut Context<MainView>,
        subs: &mut Vec<Subscription>,
    ) -> Self {
        let look = id.look(settings);
        let placeholder = id.default_title();
        let title_input =
            cx.new(|cx| InputState::new(window, cx).default_value(look.title.clone().unwrap_or_default()).placeholder(placeholder));
        let color_input =
            cx.new(|cx| InputState::new(window, cx).default_value(look.accent.clone()).placeholder("#E07A2C"));
        let accent = parse_hex_color(&look.accent).unwrap_or(0x00FBFF);
        let color_picker = cx.new(|cx| ColorPickerState::new(window, cx).default_value(col(accent)));
        let scale_slider = cx.new(|_| SliderState::new().min(0.5).max(3.0).step(0.05).default_value(look.scale as f32));
        let opacity_slider =
            cx.new(|_| SliderState::new().min(0.0).max(1.0).step(0.05).default_value(look.opacity as f32));

        // title -> settings (live)
        subs.push(cx.subscribe_in(&title_input, window, move |this: &mut MainView, state, ev: &InputEvent, _w, cx| {
            if matches!(ev, InputEvent::Change) {
                let text = state.read(cx).value().to_string();
                this.model.read(cx).store.update_settings(|s| {
                    if let Some(title) = id.look_mut(s).title {
                        *title = text;
                    }
                });
            }
        }));
        // accent colour -> settings if it is a valid #RRGGBB
        subs.push(cx.subscribe_in(&color_input, window, move |this: &mut MainView, state, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::Change) {
                let text = state.read(cx).value().trim().to_string();
                if let Some(rgb) = parse_hex_color(&text) {
                    this.looks[id.index()].color_error = None;
                    let hex = text.to_ascii_uppercase();
                    this.model.read(cx).store.update_settings(|s| *id.look_mut(s).accent = hex);
                    this.looks[id.index()].color_picker.update(cx, |p, cx| p.set_value(col(rgb), window, cx));
                } else {
                    this.looks[id.index()].color_error = Some("Format: #RRGGBB, e.g. #E07A2C".into());
                }
                cx.notify();
            }
        }));
        // colour picked in the pop-up -> settings + hex field
        subs.push(cx.subscribe_in(&color_picker, window, move |this: &mut MainView, _p, ev: &ColorPickerEvent, window, cx| {
            let ColorPickerEvent::Change(Some(c)) = ev else { return };
            let hex = hsla_to_hex(*c);
            this.looks[id.index()].color_error = None;
            this.looks[id.index()].color_input.update(cx, |st, cx| st.set_value(hex.clone(), window, cx));
            this.model.read(cx).store.update_settings(|s| *id.look_mut(s).accent = hex);
            cx.notify();
        }));
        subs.push(cx.subscribe_in(&scale_slider, window, move |this: &mut MainView, _s, ev: &SliderEvent, _w, cx| {
            let SliderEvent::Change(v) = ev else { return };
            let v = f64::from(v.start());
            this.model.read(cx).store.update_settings(|s| *id.look_mut(s).scale = (v * 20.0).round() / 20.0);
        }));
        subs.push(cx.subscribe_in(&opacity_slider, window, move |this: &mut MainView, _s, ev: &SliderEvent, _w, cx| {
            let SliderEvent::Change(v) = ev else { return };
            let v = f64::from(v.start());
            this.model.read(cx).store.update_settings(|s| *id.look_mut(s).opacity = (v * 20.0).round() / 20.0);
        }));

        Self { title_input, color_input, color_picker, scale_slider, opacity_slider, color_error: None }
    }
}

/// `#RRGGBB` of a picked colour (alpha is ignored; the overlay colours are always opaque).
pub(in super::super) fn hsla_to_hex(c: Hsla) -> String {
    let rgb: Rgba = c.into();
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    format!("#{:02X}{:02X}{:02X}", byte(rgb.r), byte(rgb.g), byte(rgb.b))
}

/// Row of round colour presets. Clicking one runs `on_pick(hex text)`; the preset that equals
/// `current` is marked.
pub(super) fn swatches(
    presets: &[(u32, &'static str)],
    id_prefix: &'static str,
    current: u32,
    cx: &mut Context<MainView>,
    on_pick: impl Fn(&mut MainView, u32, &'static str, &mut Window, &mut Context<MainView>) + Clone + 'static,
) -> Div {
    let mut row = div().flex().gap_2().items_center();
    for (i, (hex, text)) in presets.iter().copied().enumerate() {
        let selected = hex == current;
        let on_pick = on_pick.clone();
        row = row.child(
            div()
                .id((id_prefix, i))
                .size(px(24.))
                .rounded_full()
                .cursor_pointer()
                .p(px(2.))
                .border_2()
                .border_color(if selected { col(TEXT) } else { col(SURFACE) })
                .hover(|d| d.border_color(col(LINE)))
                .child(div().size_full().rounded_full().bg(col(hex)))
                .on_click(cx.listener(move |this, _, window, cx| on_pick(this, hex, text, window, cx))),
        );
    }
    row
}

impl MainView {
    /// Card "Text and color": title (if the overlay has one) and accent colour of `id`.
    pub(super) fn render_look_text_color(&mut self, id: OverlayId, snap: &dbd_core::Snapshot, cx: &mut Context<Self>) -> Div {
        let look = id.look(&snap.settings);
        let accent = parse_hex_color(&look.accent).unwrap_or(0x00FBFF);
        let ctl = &self.looks[id.index()];

        let presets = swatches(&PRESETS, "preset", accent, cx, move |this, hex, text, window, cx| {
            this.looks[id.index()].color_error = None;
            this.looks[id.index()].color_picker.update(cx, |p, cx| p.set_value(col(hex), window, cx));
            this.looks[id.index()].color_input.update(cx, |st, cx| st.set_value(text, window, cx));
            this.model.read(cx).store.update_settings(|s| *id.look_mut(s).accent = text.to_string());
            cx.notify();
        });
        let ctl_error = ctl.color_error.clone();
        let ctl = &self.looks[id.index()];

        let has_title = look.title.is_some();
        section(if has_title { "Text and color" } else { "Color" }, "")
            .when(has_title, |d| {
                d.child(setting_row(
                    "Title",
                    "Max. 24 characters",
                    div().w(px(260.)).child(Input::new(&ctl.title_input)),
                ))
                .child(divider())
            })
            .child(setting_row(
                "Accent color",
                "",
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(ColorPicker::new(&ctl.color_picker).anchor(Anchor::TopRight))
                            .child(div().w(px(150.)).child(Input::new(&ctl.color_input))),
                    )
                    .child(presets)
                    .when_some(ctl_error, |d, e| d.child(field_message(DANGER, e))),
            ))
    }

    /// Card "Size and badges": scale and background opacity of `id`, plus the overlay specific
    /// badge switches (`badges`, `None` for an overlay without badges).
    pub(super) fn render_look_size(&mut self, id: OverlayId, snap: &dbd_core::Snapshot, badges: Option<Div>) -> Div {
        let look = id.look(&snap.settings);
        let ctl = &self.looks[id.index()];
        section(if badges.is_some() { "Size and badges" } else { "Size" }, "")
            .child(setting_row(
                "Scale",
                &format!("{:.2}×", look.scale),
                div().w(px(260.)).child(Slider::new(&ctl.scale_slider)),
            ))
            .child(divider())
            .child(setting_row(
                "Background opacity",
                &format!("{} %", (look.opacity * 100.0).round()),
                div().w(px(260.)).child(Slider::new(&ctl.opacity_slider)),
            ))
            .when_some(badges, |d, badges| d.child(divider()).child(setting_row("Visible badges", "", badges)))
    }

    /// Puts the values of the settings into the inputs of `id` (after a reset).
    pub(super) fn sync_look_inputs(&mut self, id: OverlayId, settings: &Settings, window: &mut Window, cx: &mut Context<Self>) {
        let look = id.look(settings);
        let accent = parse_hex_color(&look.accent).unwrap_or(0x00FBFF);
        let ctl = &mut self.looks[id.index()];
        ctl.color_error = None;
        ctl.color_picker.update(cx, |p, cx| p.set_value(col(accent), window, cx));
        ctl.title_input.update(cx, |st, cx| st.set_value(look.title.clone().unwrap_or_default(), window, cx));
        ctl.color_input.update(cx, |st, cx| st.set_value(look.accent.clone(), window, cx));
        ctl.scale_slider.update(cx, |st, cx| st.set_value(look.scale as f32, window, cx));
        ctl.opacity_slider.update(cx, |st, cx| st.set_value(look.opacity as f32, window, cx));
    }
}
