//! Main window: sidebar navigation (overlays + general pages) and the page content.
//!
//! Navigation is prepared for several overlays: the sidebar lists every entry of
//! [`overlays::OverlayId::ALL`]; each overlay page has the sections "Control", "Appearance"
//! and "OBS". Hotkeys, Settings and Info apply to the whole app.

mod overlays;
mod page_hotkeys;
mod page_info;
mod page_settings;
pub mod widgets;

use std::sync::Arc;
use std::time::{Duration, Instant};

use dbd_core::app_info;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::InputState;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::model::{AppModel, ServerState};
use crate::theme::*;
use overlays::{DuelControls, KillerControls, LookControls, NumberInputs, OverlayId, OverlaySection, icon_of_overlay};
use widgets::*;

/// Sidebar width (outer, incl. padding) expanded / collapsed, and the length of the transition.
const SIDEBAR_WIDE: f32 = 240.;
const SIDEBAR_NARROW: f32 = 64.;
const SIDEBAR_ANIM: Duration = Duration::from_millis(220);

/// Where the sidebar's "Report on GitHub" link leads.
const GITHUB_ISSUES_URL: &str = "https://github.com/TaahDev/DBDCompanion/issues";

static ICON_ESCAPE_PNG: &[u8] = include_bytes!("../../assets/icon-escape.png");
/// App logo (sidebar title); the same artwork as the exe/tray icon.
static LOGO_PNG: &[u8] = include_bytes!("../../assets/logo.png");

/// What the content area shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Overlay(OverlayId),
    Hotkeys,
    Settings,
    Info,
}

/// General (not overlay specific) pages in the sidebar.
const GENERAL_PAGES: [Page; 3] = [Page::Hotkeys, Page::Settings, Page::Info];

impl Page {
    fn label(self) -> &'static str {
        match self {
            Page::Overlay(id) => id.name(),
            Page::Hotkeys => "Hotkeys",
            Page::Settings => "Settings",
            Page::Info => "Info",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Page::Overlay(_) => IconName::Frame,
            Page::Hotkeys => IconName::SquareTerminal,
            Page::Settings => IconName::Settings,
            Page::Info => IconName::Info,
        }
    }

    /// Start page from `--tab` (see `main.rs`): 0 overlay, 1 obs, 2 hotkeys, 3 settings,
    /// 4 info, 5 appearance, 6 killer overlay, 7 killer appearance, 8 1v1 timer, 9 1v1 appearance,
    /// 10 killer randomizer, 11 randomizer appearance.
    fn from_start_index(i: u8) -> (Page, OverlaySection) {
        let first = Page::Overlay(OverlayId::ALL[0]);
        match i {
            1 => (first, OverlaySection::Obs),
            2 => (Page::Hotkeys, OverlaySection::Control),
            3 => (Page::Settings, OverlaySection::Control),
            4 => (Page::Info, OverlaySection::Control),
            5 => (first, OverlaySection::Appearance),
            6 => (Page::Overlay(OverlayId::Killer), OverlaySection::Control),
            7 => (Page::Overlay(OverlayId::Killer), OverlaySection::Appearance),
            8 => (Page::Overlay(OverlayId::Duel), OverlaySection::Control),
            9 => (Page::Overlay(OverlayId::Duel), OverlaySection::Appearance),
            10 => (Page::Overlay(OverlayId::Randomizer), OverlaySection::Control),
            11 => (Page::Overlay(OverlayId::Randomizer), OverlaySection::Appearance),
            _ => (first, OverlaySection::Control),
        }
    }
}

/// The overlay of the start page (the one shown on screen at start).
pub fn initial_overlay() -> OverlayId {
    match Page::from_start_index(INITIAL_TAB.load(std::sync::atomic::Ordering::Relaxed)).0 {
        Page::Overlay(id) => id,
        _ => OverlayId::ALL[0],
    }
}

/// Tab shown at start (`--tab` for tests/screenshots).
pub static INITIAL_TAB: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub struct MainView {
    pub(super) model: Entity<AppModel>,
    page: Page,
    /// Section of the overlay pages (kept when switching between overlays).
    section: OverlaySection,
    /// Focus target of the hotkey recorder (receives the key presses while recording).
    focus: FocusHandle,
    logo: Arc<Image>,
    brand: Arc<Image>,
    /// Title, colour, scale and opacity inputs of each overlay, indexed by [`OverlayId::index`].
    looks: [LookControls; OverlayId::COUNT],
    /// The inputs only the killer overlay has (portrait colour, killer gallery).
    killer: KillerControls,
    /// The inputs only the 1v1 timer has (player names).
    duel: DuelControls,
    /// A task redraws this window while the 1v1 timer runs and its page is open.
    duel_ticking: bool,
    /// Start of the randomizer spin whose end already has a redraw scheduled.
    spin_awaited: Option<Instant>,
    /// The counters of the "Numbers" cards, typed in by hand.
    numbers: NumberInputs,
    port_input: Entity<InputState>,
    token_input: Entity<InputState>,
    /// Sidebar shows only icons.
    sidebar_collapsed: bool,
    /// The "Quit" button shows its label (only when the sidebar is fully wide).
    sidebar_labels: bool,
    /// Counts toggles; restarts the width animation.
    sidebar_gen: usize,
    server_error: Option<String>,
    copied: bool,
    issues_dismissed: bool,
    _subs: Vec<Subscription>,
}

impl MainView {
    pub fn new(model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let snapshot = model.read(cx).snapshot.clone();
        let settings = snapshot.settings.clone();
        let mut subs: Vec<Subscription> = Vec::new();

        let port_input = cx.new(|cx| {
            InputState::new(window, cx).default_value(settings.server.port.to_string()).placeholder("47823")
        });
        let token_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(settings.server.token.clone().unwrap_or_default())
                .placeholder("(no token)")
        });
        let looks = [
            LookControls::new(OverlayId::Streak, &settings, window, cx, &mut subs),
            LookControls::new(OverlayId::Killer, &settings, window, cx, &mut subs),
            LookControls::new(OverlayId::Duel, &settings, window, cx, &mut subs),
            LookControls::new(OverlayId::Randomizer, &settings, window, cx, &mut subs),
        ];
        let killer = KillerControls::new(&settings, window, cx, &mut subs);
        let duel = DuelControls::new(&settings, window, cx, &mut subs);
        let numbers = NumberInputs::new(&snapshot, window, cx, &mut subs);

        // every change of the store: redraw and show the new numbers in the fields
        subs.push(cx.observe_in(&model, window, |this, _, window, cx| {
            this.sync_numbers(None, window, cx);
            cx.notify();
        }));

        // validate the server fields while typing (applied with the button)
        subs.push(cx.subscribe_in(&port_input, window, |this: &mut Self, _s, ev: &gpui_kit::component::input::InputEvent, _w, cx| {
            if matches!(ev, gpui_kit::component::input::InputEvent::Change) {
                this.server_error = None;
                cx.notify();
            }
        }));

        // the recorder must not keep the global hotkeys suspended when the window loses focus
        subs.push(cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.model.update(cx, |m, cx| m.end_recording(cx));
            }
        }));

        let (page, section) = Page::from_start_index(INITIAL_TAB.load(std::sync::atomic::Ordering::Relaxed));
        Self {
            model,
            page,
            section,
            focus: cx.focus_handle(),
            logo: Arc::new(Image::from_bytes(ImageFormat::Png, ICON_ESCAPE_PNG.to_vec())),
            brand: Arc::new(Image::from_bytes(ImageFormat::Png, LOGO_PNG.to_vec())),
            looks,
            killer,
            duel,
            duel_ticking: false,
            spin_awaited: None,
            numbers,
            port_input,
            token_input,
            sidebar_collapsed: false,
            sidebar_labels: true,
            sidebar_gen: 0,
            server_error: None,
            copied: false,
            issues_dismissed: false,
            _subs: subs,
        }
    }

    fn select_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != page {
            self.model.update(cx, |m, cx| {
                m.end_recording(cx);
                // the Hotkeys / Settings / Info pages keep the overlay that was shown before
                if let Page::Overlay(id) = page {
                    m.set_active_overlay(id, cx);
                }
            });
            self.page = page;
            cx.notify();
        }
    }

    fn select_section(&mut self, section: OverlaySection, cx: &mut Context<Self>) {
        if self.section != section {
            self.section = section;
            cx.notify();
        }
    }

    /// Key presses reach this handler while the recorder is active.
    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let consumed = self.model.update(cx, |m, cx| m.record_key(&ev.keystroke, cx));
        if consumed {
            cx.stop_propagation();
        }
    }

    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
        self.sidebar_gen += 1;
        if self.sidebar_collapsed {
            self.sidebar_labels = false;
        } else {
            // the "Quit" label only fits once the sidebar is wide again
            let gen_now = self.sidebar_gen;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SIDEBAR_ANIM).await;
                let _ = this.update(cx, |v, cx| {
                    if v.sidebar_gen == gen_now && !v.sidebar_collapsed {
                        v.sidebar_labels = true;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn render_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let collapsed = self.sidebar_collapsed;
        let show_quit_label = self.sidebar_labels;
        let model = self.model.read(cx);
        let selected_killer = model.snapshot.killer.selected.clone();
        let (active, failed) = model.hotkey_counts();
        let server = model.server.clone();
        let service_error = model.hotkey_service_error.is_some();
        let save_error = model.save_error.is_some();

        let (server_color, server_text) = match &server {
            ServerState::Running { port, .. } => (SUCCESS, format!("OBS server · port {port}")),
            ServerState::Failed(_) => (DANGER, "OBS server · error".to_string()),
        };
        let (hotkey_color, hotkey_text) = if service_error {
            (DANGER, "Hotkeys · error".to_string())
        } else if failed > 0 {
            (WARN, format!("Hotkeys · {failed} problem(s)"))
        } else {
            (SUCCESS, format!("Hotkeys · {active} active"))
        };

        // Every row has the same layout in both states: a fixed icon cell on the left and a
        // label to its right. Collapsing only narrows the sidebar, which clips the labels, so
        // the icons never move.
        let icon_cell = |w: f32| div().flex_none().w(px(w)).flex().items_center().justify_center();
        // tooltip with the name, only useful while the labels are clipped
        let tip = move |el: Stateful<Div>, text: SharedString| el.when(collapsed, move |d| with_tip(d, text));

        // ---- overlays ----
        let mut overlay_list = div().flex().flex_col().gap_1();
        for id in OverlayId::ALL {
            let page = Page::Overlay(id);
            let selected = self.page == page;
            let item = div()
                .id(SharedString::from(format!("nav-overlay-{}", id.route())))
                .flex()
                .items_center()
                .h(px(44.))
                .rounded(px(RADIUS_MD))
                .cursor_pointer()
                .when(selected, |d| d.bg(col(SURFACE)))
                .when(!selected, |d| d.hover(|d| d.bg(col(SURFACE).opacity(0.6))))
                .on_click(cx.listener(move |this, _, _, cx| this.select_page(page, cx)))
                .child(icon_cell(40.).child(icon_of_overlay(id, &self.logo, &selected_killer, 30.)))
                .child(
                    div()
                        .flex_1()
                        .whitespace_nowrap()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if selected { col(TEXT) } else { col(TEXT_SOFT) })
                        .child(id.name()),
                )
                .when(selected, |d| {
                    d.child(div().flex_none().mr_2().w(px(3.)).h(px(20.)).rounded_full().bg(col(ACCENT)))
                });
            overlay_list = overlay_list.child(tip(item, id.name().into()));
        }
        // placeholder for upcoming overlays
        let placeholder = div()
            .id("nav-add-overlay")
            .flex()
            .items_center()
            .h(px(44.))
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_dashed()
            .border_color(col(LINE))
            .text_color(col(MUTED))
            .overflow_hidden()
            .child(icon_cell(38.).child(Icon::new(IconName::Plus).size_4()))
            .child(
                div()
                    .flex_1()
                    .whitespace_nowrap()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("More overlays coming soon"),
            );
        overlay_list = overlay_list.child(tip(placeholder, "More overlays coming soon".into()));

        // ---- general pages ----
        let mut general = div().flex().flex_col().gap_1();
        for page in GENERAL_PAGES {
            let selected = self.page == page;
            let item = div()
                .id(SharedString::from(format!("nav-{}", page.label())))
                .flex()
                .items_center()
                .h(px(38.))
                .rounded(px(RADIUS_MD))
                .cursor_pointer()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .when(selected, |d| d.bg(col(SURFACE)).text_color(col(TEXT)))
                .when(!selected, |d| {
                    d.text_color(col(MUTED)).hover(|d| d.bg(col(SURFACE).opacity(0.6)).text_color(col(TEXT_SOFT)))
                })
                .on_click(cx.listener(move |this, _, _, cx| this.select_page(page, cx)))
                .child(icon_cell(40.).child(Icon::new(page.icon()).size_4().when(selected, |i| i.text_color(col(ACCENT)))))
                .child(div().flex_1().whitespace_nowrap().child(page.label()));
            general = general.child(tip(item, page.label().into()));
        }

        // ---- header: toggle (never moves) + logo and name ----
        let toggle = Button::new("sidebar-toggle")
            .ghost()
            .icon(if collapsed { IconName::PanelLeftOpen } else { IconName::PanelLeftClose })
            .tooltip(if collapsed { "Expand sidebar" } else { "Collapse sidebar" })
            .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx)));
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .pt_2()
            .child(icon_cell(40.).child(toggle))
            .child(img(self.brand.clone()).flex_none().size(px(34.)))
            .child(
                div()
                    .flex_1()
                    .whitespace_nowrap()
                    .flex()
                    .flex_col()
                    .child(
                        div().text_size(px(15.)).font_weight(FontWeight::BLACK).text_color(col(TEXT)).child("DBDCompanion"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(col(MUTED))
                            .child(format!("Version {}", env!("CARGO_PKG_VERSION"))),
                    ),
            );

        // ---- middle: overlays + general pages ----
        // section heading: text when wide, a thin line when collapsed (same height, no jump)
        let heading = |text: &'static str| {
            div().h(px(16.)).flex().items_center().px_2().child(if collapsed {
                div().w_full().h(px(1.)).bg(col(BORDER)).into_any_element()
            } else {
                div().whitespace_nowrap().child(eyebrow(text).text_color(col(MUTED))).into_any_element()
            })
        };
        let nav = div()
            .flex()
            .flex_col()
            .gap_5()
            .child(div().flex().flex_col().gap_2().child(heading("Overlays")).child(overlay_list))
            .child(div().flex().flex_col().gap_2().child(heading("General")).child(general));

        // ---- bottom: status + quit ----
        let status_row = |id: &'static str, color: u32, text: String| {
            tip(
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .h(px(22.))
                    .child(icon_cell(40.).child(div().size(px(8.)).rounded_full().bg(col(color))))
                    .child(
                        div().flex_1().whitespace_nowrap().text_size(px(12.5)).text_color(col(TEXT_SOFT)).child(text.clone()),
                    ),
                text.into(),
            )
        };
        let quit = Button::new("quit-app")
            .secondary()
            .w_full()
            .icon(IconName::WindowClose)
            .when(show_quit_label, |b| b.label("Quit"))
            .tooltip("Quit DBDCompanion completely (overlays and hotkeys stop)")
            .on_click(cx.listener(|this, _, _, cx| this.model.update(cx, |m, cx| m.quit(cx))));
        let issues_link = tip(
            div()
                .id("link-github-issues")
                .flex()
                .items_center()
                .h(px(30.))
                .mx_1()
                .rounded(px(RADIUS_MD))
                .cursor_pointer()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(col(MUTED))
                .hover(|d| d.bg(col(INSET)).text_color(col(TEXT)))
                .on_click(|_, _, cx| cx.open_url(GITHUB_ISSUES_URL))
                .child(icon_cell(36.).child(Icon::default().path("icons/github.svg").size_4()))
                .child(div().flex_1().whitespace_nowrap().child("Open on GitHub")),
            "Found a bug or have an idea? Open an issue on GitHub".into(),
        );
        let footer = div()
            .flex()
            .flex_col()
            .gap_1()
            .py_2()
            .rounded(px(RADIUS_MD))
            .bg(col(SURFACE))
            .child(status_row("status-server", server_color, server_text))
            .child(status_row("status-hotkeys", hotkey_color, hotkey_text))
            .when(save_error, |d| d.child(status_row("status-save", DANGER, "Save failed".to_string())))
            .child(issues_link)
            .child(div().pt_1().px_1().child(quit));

        // no transition on the first frame
        let (from, to) = if self.sidebar_gen == 0 {
            (SIDEBAR_WIDE, SIDEBAR_WIDE)
        } else if collapsed { (SIDEBAR_WIDE, SIDEBAR_NARROW) } else { (SIDEBAR_NARROW, SIDEBAR_WIDE) };
        div()
            .h_full()
            .flex_none()
            .p_3()
            .bg(col(SIDEBAR))
            .border_r_1()
            .border_color(col(BORDER))
            // the inner box clips the labels to the current width (the padding stays empty)
            .child(
                div()
                    .size_full()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .child(div().flex().flex_col().gap_5().child(header).child(nav))
                    .child(footer),
            )
            .with_animation(
                ("sidebar-width", self.sidebar_gen),
                Animation::new(SIDEBAR_ANIM).with_easing(ease_out_quint()),
                move |el, t| el.w(px(from + (to - from) * t)),
            )
    }

    /// Problems found while loading config/stats, shown on every tab until dismissed.
    fn render_issues(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let m = self.model.read(cx);
        if m.issues.is_empty() || self.issues_dismissed {
            return None;
        }
        let mut lines = div().flex().flex_col().gap_1();
        for i in &m.issues {
            let file = i.file.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            let mut text = format!("{file}: {}", i.message);
            if let Some(b) = &i.backup {
                text.push_str(&format!(" – backup: {}", b.display()));
            }
            lines = lines.child(div().child(text));
        }
        Some(
            banner_box(WARN)
                .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap_4()
                    .w_full()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(
                                "There were problems loading the data – default values are being used:",
                            ))
                            .child(lines),
                    )
                    .child(
                        Button::new("dismiss-issues")
                            .label("Hide")
                            .ghost()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.issues_dismissed = true;
                                cx.notify();
                            })),
                    )
                    )
            .mb_4(),
        )
    }
}

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snap = self.model.read(cx).snapshot.clone();
        let content = match self.page {
            Page::Overlay(id) => self.render_overlay_page(id, &snap, cx).into_any_element(),
            Page::Hotkeys => self.render_hotkeys_page(window, cx).into_any_element(),
            Page::Settings => self.render_settings_page(&snap, cx).into_any_element(),
            Page::Info => self.render_info_page(cx).into_any_element(),
        };
        let sidebar = self.render_sidebar(cx);
        let issues = self.render_issues(cx);

        div()
            .size_full()
            .flex()
            .bg(col(BG))
            .text_color(col(TEXT))
            .font_family("Segoe UI")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(sidebar)
            .child(
                div()
                    .id("content")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .px_8()
                    .py_7()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(880.))
                            .mx_auto()
                            .flex()
                            .flex_col()
                            .gap_5()
                            .when_some(issues, |d, banner| d.child(banner))
                            .child(content),
                    ),
            )
    }
}

/// Adds a tooltip (shown to the right) to a sidebar element.
fn with_tip(el: Stateful<Div>, text: impl Into<SharedString>) -> Stateful<Div> {
    let text: SharedString = text.into();
    el.tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
}

/// Opens the main window; closing it quits the app.
pub fn open_main_window(model: Entity<AppModel>, start_hidden: bool, cx: &mut App) {
    let size = size(px(1080.), px(800.));
    let bounds = Bounds::centered(None, size, cx);
    let task = gpui_kit::open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(gpui_kit::size(px(880.), px(580.))),
            show: !start_hidden,
            titlebar: Some(TitlebarOptions {
                title: Some(app_info::main_window_title().into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        cx,
        move |window, cx| {
            let main_id = window.window_handle().window_id();
            if let Some(h) = overlay_win::hwnd_of(window) {
                model.update(cx, |m, _| m.main_hwnd = Some(h));
            }
            // close button: hide to the tray if enabled (overlay + hotkeys keep running)
            window.on_window_should_close(cx, {
                let model = model.clone();
                move |_, cx| {
                    let m = model.read(cx);
                    if m.close_to_tray_active() {
                        if let Some(h) = m.main_hwnd {
                            log::info!("main window hidden to the tray");
                            crate::winutil::hide_window(h);
                        }
                        false
                    } else {
                        true
                    }
                }
            });
            cx.on_window_closed(move |cx, id| {
                if id == main_id {
                    log::info!("main window closed");
                    cx.quit();
                }
            })
            .detach();
            cx.new(|cx| MainView::new(model.clone(), window, cx))
        },
    );
    cx.spawn(async move |_| {
        if let Err(e) = task.await {
            log::error!("opening the main window failed: {e:#}");
        }
    })
    .detach();
}

/// Helper for "Kopiert!" feedback: resets the flag after two seconds.
pub(super) fn reset_copied_later(cx: &mut Context<MainView>) {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(Duration::from_secs(2)).await;
        let _ = this.update(cx, |v, cx| {
            v.copied = false;
            cx.notify();
        });
    })
    .detach();
}
