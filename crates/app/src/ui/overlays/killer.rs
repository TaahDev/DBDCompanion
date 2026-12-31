//! Killer streak overlay: section "Control" (selected killer and killer gallery, 4K / 3K / 2K / 1K /
//! 0K buttons, numbers of the killer, on-screen switches) and section "Appearance" (the look
//! controls of the streak overlay plus badges and the killer portrait).
//! Everything is applied live through `Store::update_settings`.

use dbd_core::{Action, KILLERS, KillerOverlaySettings, KillerStats, Snapshot, killer_by_slug};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::super::MainView;
use super::super::widgets::*;
use super::OverlayId;
use super::numbers::Field;
use super::look::{hsla_to_hex, swatches};
use crate::convert::parse_hex_color;
use crate::killer_images;
use crate::model::HotkeyStatus;
use crate::theme::*;

/// Fill presets for the circle behind the portrait (first = default).
const PORTRAIT_PRESETS: [(u32, &str); 6] = [
    (0x161214, "#161214"),
    (0x000000, "#000000"),
    (0x27272A, "#27272A"),
    (0x1E293B, "#1E293B"),
    (0x3B0764, "#3B0764"),
    (0x7F1D1D, "#7F1D1D"),
];

/// The inputs that only the killer overlay has.
pub(in crate::ui) struct KillerControls {
    pub portrait_input: Entity<InputState>,
    pub portrait_picker: Entity<ColorPickerState>,
    pub portrait_error: Option<String>,
    /// The killer gallery under the selected killer is open.
    pub gallery_open: bool,
}

impl KillerControls {
    pub fn new(
        settings: &dbd_core::Settings,
        window: &mut Window,
        cx: &mut Context<MainView>,
        subs: &mut Vec<Subscription>,
    ) -> Self {
        let color = settings.killer_overlay.portrait_color.clone();
        let portrait_input =
            cx.new(|cx| InputState::new(window, cx).default_value(color.clone()).placeholder("#161214"));
        let rgb = parse_hex_color(&color).unwrap_or(0x161214);
        let portrait_picker = cx.new(|cx| ColorPickerState::new(window, cx).default_value(col(rgb)));

        // portrait colour -> settings if it is a valid #RRGGBB
        subs.push(cx.subscribe_in(&portrait_input, window, |this: &mut MainView, state, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::Change) {
                let text = state.read(cx).value().trim().to_string();
                if let Some(rgb) = parse_hex_color(&text) {
                    this.killer.portrait_error = None;
                    let hex = text.to_ascii_uppercase();
                    this.model.read(cx).store.update_settings(|s| s.killer_overlay.portrait_color = hex);
                    this.killer.portrait_picker.update(cx, |p, cx| p.set_value(col(rgb), window, cx));
                } else {
                    this.killer.portrait_error = Some("Format: #RRGGBB, e.g. #161214".into());
                }
                cx.notify();
            }
        }));
        // colour picked in the pop-up -> settings + hex field
        subs.push(cx.subscribe_in(&portrait_picker, window, |this: &mut MainView, _p, ev: &ColorPickerEvent, window, cx| {
            let ColorPickerEvent::Change(Some(c)) = ev else { return };
            let hex = hsla_to_hex(*c);
            this.killer.portrait_error = None;
            this.killer.portrait_input.update(cx, |st, cx| st.set_value(hex.clone(), window, cx));
            this.model.read(cx).store.update_settings(|s| s.killer_overlay.portrait_color = hex);
            cx.notify();
        }));

        Self { portrait_input, portrait_picker, portrait_error: None, gallery_open: false }
    }
}

fn last_action_text(snap: &Snapshot) -> String {
    match &snap.killer.last {
        Some((slug, kills)) => {
            let name = killer_by_slug(slug).map_or("a killer", |k| k.name);
            if snap.killer.last_manual {
                format!("Undoes: manual edit on {name}")
            } else {
                format!("Undoes: {kills}K on {name}")
            }
        }
        None => "Nothing to undo".to_string(),
    }
}

/// "Streak 3 · Best 5 · 12 matches" under the killer's name.
fn summary_text(s: &KillerStats) -> String {
    let matches = if s.total == 1 { "1 match".to_string() } else { format!("{} matches", s.total) };
    format!("Streak {} · Best {} · {matches}", s.current, s.pb)
}

impl MainView {
    pub(super) fn render_killer_control(&mut self, snap: &Snapshot, cx: &mut Context<Self>) -> Div {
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

        let selected = killer_by_slug(&snap.killer.selected).unwrap_or(&KILLERS[0]);
        let stats = snap.killer.selected_stats();
        let o = &snap.settings.killer_overlay;
        let store = self.model.read(cx).store.clone();
        let store2 = store.clone();
        let gallery_open = self.killer.gallery_open;

        // ---- the selected killer + gallery ----
        let portrait = match killer_images::portrait(selected.slug, true) {
            Some(image) => div().flex_none().size(px(64.)).child(img(image).size(px(64.)).object_fit(ObjectFit::Contain)),
            None => div().flex_none().size(px(64.)),
        };
        let current = div()
            .flex()
            .items_center()
            .gap_4()
            .child(portrait)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(20.))
                            .line_height(px(26.))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_color(col(TEXT))
                            .child(selected.name),
                    )
                    .child(muted(summary_text(&stats))),
            )
            .child(
                Button::new("killer-gallery-toggle")
                    .label(if gallery_open { "Close" } else { "Switch killer" })
                    .secondary()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.killer.gallery_open = !this.killer.gallery_open;
                        cx.notify();
                    })),
            );

        let mut killer_card = section("Killer", "").child(current);
        if gallery_open {
            let mut grid = div().flex().flex_wrap().gap_2().pt_2();
            for (i, k) in KILLERS.iter().enumerate() {
                let is_selected = k.slug == snap.killer.selected;
                let ks = snap.killer.stats_of(k.slug);
                let slug = k.slug;
                let thumb = match killer_images::portrait(k.slug, true) {
                    Some(image) => div().flex_none().size(px(64.)).child(img(image).size(px(64.)).object_fit(ObjectFit::Contain)),
                    None => div().flex_none().size(px(64.)),
                };
                grid = grid.child(
                    div()
                        .id(("killer-card", i))
                        .relative()
                        .w(px(96.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_1()
                        .px_1()
                        .pt_2()
                        .pb_1()
                        .rounded(px(RADIUS_MD))
                        .bg(if is_selected { col(ACCENT_SOFT) } else { col(INSET) })
                        .cursor_pointer()
                        .when(!is_selected, |d| d.hover(|d| d.bg(col(HOVER))))
                        .tooltip({
                            let text: SharedString = if ks.total == 0 {
                                format!("{} – no matches yet", k.name).into()
                            } else {
                                format!("{} – {}", k.name, summary_text(&ks)).into()
                            };
                            move |window, cx| gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.model.read(cx).select_killer(slug);
                            this.killer.gallery_open = false;
                            cx.notify();
                        }))
                        .child(thumb)
                        .child(
                            div()
                                .h(px(28.))
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_center()
                                .text_size(px(11.5))
                                .line_height(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if is_selected { col(TEXT) } else { col(TEXT_SOFT) })
                                .child(k.name),
                        )
                        .when(ks.current > 0, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .top(px(4.))
                                    .right(px(4.))
                                    .child(badge(ACCENT_TEXT, ACCENT_SOFT, ks.current.to_string())),
                            )
                        }),
                );
            }
            killer_card = killer_card.child(grid);
        }

        // ---- record a match ----
        let kill_tile = |kills: u8| {
            let action = Action::killer_match(kills).expect("0 to 4 kills");
            let label = format!("{kills}K");
            let tip = if kills == 4 {
                "4 kills: the streak of this killer goes up by 1".to_string()
            } else {
                format!("{kills} kills: the streak of this killer ends")
            };
            let b = Button::new(("kill", usize::from(kills)))
                .label(label)
                .large()
                .w_full()
                .h(px(60.))
                .text_size(px(20.))
                .font_weight(FontWeight::BOLD)
                .tooltip(tip);
            let b = if kills == 4 { b.primary() } else { b.secondary() };
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .child(b.on_click(act(action)))
                .child(match hotkey(action) {
                    Some(h) => kbd(h),
                    None => div().text_size(px(12.)).text_color(col(MUTED)).child("no hotkey"),
                })
        };
        let mut kill_row = div().flex().gap_4();
        for kills in [4u8, 3, 2, 1, 0] {
            kill_row = kill_row.child(kill_tile(kills));
        }
        let undo = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                Button::new("killer-undo")
                    .label("Undo")
                    .secondary()
                    .disabled(!snap.killer.can_undo)
                    .on_click(act(Action::KillerUndo)),
            )
            .child(match hotkey(Action::KillerUndo) {
                Some(h) => kbd(h),
                None => div(),
            })
            .child(muted(last_action_text(snap)));

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(killer_card)
            .child(
                section("Record match", "")
                .child(kill_row)
                .child(divider())
                .child(undo),
            )
            .child(
                section("Numbers", "")
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(self.number_tile("CURRENT", Field::KillerCurrent, true))
                            .child(self.number_tile("BEST STREAK", Field::KillerBest, false))
                            .child(self.number_tile("MATCHES", Field::KillerMatches, false))
                            .child(self.number_tile("4K MATCHES", Field::KillerFourK, false))
                            .child(self.number_tile("TOTAL KILLS", Field::KillerKills, false)),
                    )
                    .child(muted(format!(
                        "Average {} kills per match · 4K rate {}%",
                        stats.average_label(),
                        stats.four_k_percent()
                    ))),
            )
            .child(
                section("On-screen overlay", "")
                    .child(setting_row(
                        "Show overlay",
                        "",
                        Switch::new("sw-killer-visible").checked(o.visible).on_change(move |v: &bool, _, _| {
                            let v = *v;
                            store.update_settings(|s| s.killer_overlay.visible = v);
                        }),
                    ))
                    .child(divider())
                    .child(setting_row(
                        "Lock overlay",
                        "",
                        // nothing to lock while the overlay is hidden
                        Switch::new("sw-killer-locked").checked(o.locked).disabled(!o.visible).on_change(
                            move |v: &bool, _, _| {
                                let v = *v;
                                store2.update_settings(|s| s.killer_overlay.locked = v);
                            },
                        ),
                    ))
                    .child(note(
                        "The overlay is only visible when Dead by Daylight runs in borderless or windowed mode (not in exclusive fullscreen).",
                    )),
            )
    }

    pub(super) fn render_killer_appearance(&mut self, snap: &Snapshot, cx: &mut Context<Self>) -> Div {
        let o = snap.settings.killer_overlay.clone();
        let store = self.model.read(cx).store.clone();

        let tile_switch = |id: &'static str, label: &'static str, on: bool, which: u8| {
            let store = store.clone();
            Switch::new(id).checked(on).label(label).on_change(move |v: &bool, _, _| {
                let v = *v;
                store.update_settings(|s| match which {
                    0 => s.killer_overlay.tiles.pb = v,
                    1 => s.killer_overlay.tiles.total = v,
                    _ => s.killer_overlay.tiles.avg = v,
                });
            })
        };
        let badges = div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap_x_5()
            .gap_y_2()
            .child(tile_switch("kt-pb", "Best", o.tiles.pb, 0))
            .child(tile_switch("kt-total", "Total", o.tiles.total, 1))
            .child(tile_switch("kt-avg", "Avg kills", o.tiles.avg, 2));

        // ---- portrait ----
        let portrait_rgb = parse_hex_color(&o.portrait_color).unwrap_or(0x161214);
        let circle_on = o.show_portrait && o.portrait_frame;
        let color_presets = swatches(&PORTRAIT_PRESETS, "portrait-preset", portrait_rgb, cx, |this, hex, text, window, cx| {
            this.killer.portrait_error = None;
            this.killer.portrait_picker.update(cx, |p, cx| p.set_value(col(hex), window, cx));
            this.killer.portrait_input.update(cx, |st, cx| st.set_value(text, window, cx));
            this.model.read(cx).store.update_settings(|s| s.killer_overlay.portrait_color = text.to_string());
            cx.notify();
        });
        let store_a = store.clone();
        let store_b = store.clone();
        let portrait = section("Killer portrait", "")
        .child(setting_row(
            "Show portrait",
            "",
            Switch::new("kp-show").checked(o.show_portrait).on_change(move |v: &bool, _, _| {
                let v = *v;
                store_a.update_settings(|s| s.killer_overlay.show_portrait = v);
            }),
        ))
        .child(divider())
        .child(setting_row(
            "Portrait circle",
            "",
            Switch::new("kp-frame").checked(o.portrait_frame).disabled(!o.show_portrait).on_change(
                move |v: &bool, _, _| {
                    let v = *v;
                    store_b.update_settings(|s| s.killer_overlay.portrait_frame = v);
                },
            ),
        ))
        .child(divider())
        .child(
            setting_row(
                "Circle color",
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
                            .child(ColorPicker::new(&self.killer.portrait_picker).anchor(Anchor::TopRight))
                            .child(div().w(px(150.)).child(Input::new(&self.killer.portrait_input))),
                    )
                    .child(color_presets)
                    .when_some(self.killer.portrait_error.clone(), |d, e| d.child(field_message(DANGER, e))),
            )
            .when(!circle_on, |d| d.opacity(0.45)),
        );

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.render_look_text_color(OverlayId::Killer, snap, cx))
            .child(self.render_look_size(OverlayId::Killer, snap, Some(badges)))
            .child(portrait)
            .child(
                div().flex().child(
                    Button::new("reset-killer-appearance")
                        .label("Reset appearance to defaults")
                        .ghost()
                        .on_click(cx.listener(|this, _, window, cx| this.reset_killer_appearance(window, cx))),
                ),
            )
    }

    /// Appearance back to the defaults (position, lock and visibility stay as they are).
    fn reset_killer_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = KillerOverlaySettings::default();
        let store = self.model.read(cx).store.clone();
        store.update_settings(|s| {
            OverlayId::Killer.reset_look(s);
            s.killer_overlay.tiles = d.tiles;
            s.killer_overlay.show_portrait = d.show_portrait;
            s.killer_overlay.portrait_frame = d.portrait_frame;
            s.killer_overlay.portrait_color = d.portrait_color.clone();
        });
        let settings = store.settings();
        self.sync_look_inputs(OverlayId::Killer, &settings, window, cx);
        self.killer.portrait_error = None;
        let rgb = parse_hex_color(&d.portrait_color).unwrap_or(0x161214);
        self.killer.portrait_picker.update(cx, |p, cx| p.set_value(col(rgb), window, cx));
        self.killer.portrait_input.update(cx, |st, cx| st.set_value(d.portrait_color.clone(), window, cx));
        cx.notify();
    }
}
