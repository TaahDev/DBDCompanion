//! Spike 1 + 2: transparent, topmost, click-through GPUI overlay window
//! plus a normal gpui-component main window in the same process.
//!
//! CLI flags (all optional):
//!   --start-unlocked        start in unlocked (movable) mode
//!   --auto-toggle <secs>    toggle lock state periodically
//!   --quit-after <secs>     quit automatically
//!   --keep-layered          keep WS_EX_LAYERED while unlocked (only toggle WS_EX_TRANSPARENT)
//!   --no-activate-fix       do not override GPUI's WM_MOUSEACTIVATE=MA_ACTIVATE
//!   --no-main               only open the overlay window
//!   --gpui-frame            keep GPUI's window style (WS_OVERLAPPED frame -> shadow + 1px line)
//!   --hotkeys               Spike 3: global hotkeys Ctrl+Alt+Shift+F9 = escape, +F10 = death
//!                           (event -> async channel -> cx.spawn -> Entity update, no polling)
//!
//! The main window also logs every key press converted with
//! `KeyCombo::from_gpui_keystroke` ("[spike] recorder: …") – basis for the hotkey recorder.
//!
//! Remote control for tests: PostMessage(overlay_hwnd, WM_APP+1 = lock, +2 = unlock, +3 = quit).

mod overlay;
mod win32;

use std::time::Duration;

use gpui_kit::component::ActiveTheme;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::label::Label;
use gpui_kit::*;

use overlay::{OverlayView, StreakState};

#[derive(Clone, Debug, Default)]
pub struct Args {
    pub start_unlocked: bool,
    pub auto_toggle: Option<u64>,
    pub quit_after: Option<u64>,
    pub keep_layered: bool,
    pub no_activate_fix: bool,
    pub no_main: bool,
    pub gpui_frame: bool,
    pub hotkeys: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HotkeyAction {
    Escape,
    Death,
}

fn parse_args() -> Args {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--start-unlocked" => a.start_unlocked = true,
            "--auto-toggle" => a.auto_toggle = it.next().and_then(|v| v.parse().ok()),
            "--quit-after" => a.quit_after = it.next().and_then(|v| v.parse().ok()),
            "--keep-layered" => a.keep_layered = true,
            "--no-activate-fix" => a.no_activate_fix = true,
            "--no-main" => a.no_main = true,
            "--gpui-frame" => a.gpui_frame = true,
            "--hotkeys" => a.hotkeys = true,
            other => eprintln!("[spike] unknown arg {other}"),
        }
    }
    a
}

/// Applies the lock state to the overlay HWND and logs the resulting styles.
pub fn apply_lock(state: &Entity<StreakState>, locked: bool, cx: &mut App) {
    let keep_layered = state.read(cx).keep_layered;
    state.update(cx, |s, cx| {
        s.locked = locked;
        cx.notify();
    });
    if let Some(h) = state.read(cx).overlay_hwnd {
        win32::set_click_through(h, locked, keep_layered);
        log_styles(h, if locked { "locked" } else { "unlocked" });
    }
}

pub fn log_styles(h: win32::RawHwnd, what: &str) {
    let (l, t, r, b) = win32::window_rect(h);
    let hit = win32::window_from_point((l + r) / 2, (t + b) / 2);
    println!(
        "[spike] {what}: hwnd=0x{h:X} style=0x{:08X} exstyle={} rect=({l},{t},{r},{b}) foreground=0x{:X} \
         WindowFromPoint(center)=0x{hit:X} ({})",
        win32::style(h),
        win32::describe_ex_style(win32::ex_style(h)),
        win32::foreground_window(),
        if hit == h { "OVERLAY" } else { "other window" }
    );
}

struct MainWindow {
    state: Entity<StreakState>,
    focus: FocusHandle,
    last_recorded: Option<String>,
}

impl MainWindow {
    /// Recorder proof: GPUI key event -> hotkeys::KeyCombo.
    fn on_key(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let result = match hotkeys::KeyCombo::from_gpui_keystroke(ks) {
            Ok(c) => format!("{c}"),
            Err(e) => format!("ERR {e}"),
        };
        println!(
            "[spike] recorder: key={:?} ctrl={} alt={} shift={} win={} -> {result}",
            ks.key, ks.modifiers.control, ks.modifiers.alt, ks.modifiers.shift, ks.modifiers.platform
        );
        self.last_recorded = Some(result);
        cx.notify();
    }
}

impl Render for MainWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let recorded = format!(
            "Recorder (Taste im Fenster drücken): {}",
            self.last_recorded.as_deref().unwrap_or("–")
        );
        let s = self.state.read(cx);
        let locked = s.locked;
        let styles = s
            .overlay_hwnd
            .map(|h| win32::describe_ex_style(win32::ex_style(h)))
            .unwrap_or_else(|| "-".into());
        let summary = format!(
            "current {} · pb {} · total {} · escapes {}",
            s.current, s.pb, s.total, s.escapes
        );
        let theme = cx.theme();

        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(Label::new("DBD Overlays – Spike 2 (gpui-component)").text_lg())
            .child(Label::new(summary))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(Button::new("escape").primary().label("Escape").on_click({
                        let st = self.state.clone();
                        move |_, _, cx| st.update(cx, |s, cx| s.record(true, cx))
                    }))
                    .child(Button::new("death").danger().label("Tod").on_click({
                        let st = self.state.clone();
                        move |_, _, cx| st.update(cx, |s, cx| s.record(false, cx))
                    }))
                    .child(
                        Button::new("lock")
                            .label(if locked { "Entsperren" } else { "Sperren" })
                            .on_click({
                                let st = self.state.clone();
                                move |_, _, cx| {
                                    let locked = st.read(cx).locked;
                                    apply_lock(&st, !locked, cx);
                                }
                            }),
                    ),
            )
            .child(Label::new(format!("Overlay ExStyle: {styles}")).text_sm())
            .child(Label::new(recorded).text_sm())
    }
}

fn main() {
    let args = parse_args();
    win32::NOACTIVATE_FIX.store(!args.no_activate_fix, std::sync::atomic::Ordering::Relaxed);
    win32::TRACE.store(
        std::env::var("SPIKE_TRACE").is_ok_and(|v| v == "1"),
        std::sync::atomic::Ordering::Relaxed,
    );
    println!("[spike] args: {args:?}");

    application().run(move |cx: &mut App| {
        gpui_kit::init(cx);
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, cx);

        let state = cx.new(|_| StreakState::demo(!args.start_unlocked, args.keep_layered));

        // ---- Overlay window -------------------------------------------------
        let overlay_bounds = Bounds::new(point(px(120.), px(120.)), size(px(340.), px(250.)));
        let st = state.clone();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(overlay_bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("DBD Overlay Spike".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                focus: false,
                show: true,
                kind: WindowKind::PopUp,
                is_movable: true,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                // overlay is never active -> GPUI would cap it at ~30 fps otherwise
                inactive_frame_interval: None,
                ..Default::default()
            },
            move |window, cx| {
                let h = win32::hwnd_of(window);
                if let Some(h) = h {
                    log_styles(h, "created (gpui defaults)");
                    win32::make_overlay(h, !args.gpui_frame);
                    let locked = st.read(cx).locked;
                    let keep = st.read(cx).keep_layered;
                    win32::set_click_through(h, locked, keep);
                    log_styles(h, if locked { "initial locked" } else { "initial unlocked" });
                } else {
                    eprintln!("[spike] could not get HWND of overlay window");
                }
                st.update(cx, |s, _| s.overlay_hwnd = h);
                cx.new(|cx| OverlayView::new(st.clone(), cx))
            },
        )
        .detach_and_log_err(cx);

        // ---- Main window (gpui-component) ------------------------------------
        if !args.no_main {
            let st = state.clone();
            let main_bounds = Bounds::new(point(px(520.), px(120.)), size(px(560.), px(260.)));
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(main_bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("DBD Overlays Spike – Hauptfenster".into()),
                        ..Default::default()
                    }),
                    focus: false,
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    if let Some(h) = win32::hwnd_of(window) {
                        let (l, t, r, b) = win32::window_rect(h);
                        println!("[spike] main window: hwnd=0x{h:X} rect=({l},{t},{r},{b})");
                    }
                    let view = cx.new(|cx| MainWindow {
                        state: st.clone(),
                        focus: cx.focus_handle(),
                        last_recorded: None,
                    });
                    let focus = view.read(cx).focus.clone();
                    window.focus(&focus, cx);
                    let v = view.clone();
                    cx.observe(&st, move |_, cx| v.update(cx, |_, cx| cx.notify()))
                        .detach();
                    view
                },
            )
            .detach_and_log_err(cx);
        }

        // ---- Spike 3: global hotkeys -> async channel -> GPUI entity ------------
        if args.hotkeys {
            match hotkeys::HotkeyManager::<HotkeyAction>::start() {
                Ok(mgr) => {
                    for (action, combo) in [
                        (HotkeyAction::Escape, "Ctrl+Alt+Shift+F9"),
                        (HotkeyAction::Death, "Ctrl+Alt+Shift+F10"),
                    ] {
                        let combo: hotkeys::KeyCombo = combo.parse().expect("valid combo");
                        match mgr.register(action, combo) {
                            Ok(()) => println!("[spike] hotkey registered: {combo} -> {action:?}"),
                            Err(e) => println!("[spike] hotkey {combo} failed: {e}"),
                        }
                    }
                    let events = mgr.events();
                    let st = state.clone();
                    cx.spawn(async move |cx| {
                        let _mgr = mgr; // keep the hotkey thread alive as long as this task
                        // awaits the channel: the task sleeps until a hotkey arrives (no timer/poll)
                        while let Ok(ev) = events.recv().await {
                            let summary = cx.update(|cx| {
                                st.update(cx, |s, cx| s.record(ev.action == HotkeyAction::Escape, cx));
                                let s = st.read(cx);
                                format!("current={} pb={} total={} escapes={}", s.current, s.pb, s.total, s.escapes)
                            });
                            println!(
                                "[spike] hotkey event {} -> {:?} -> state {summary} (thread {:?})",
                                ev.combo,
                                ev.action,
                                std::thread::current().name()
                            );
                        }
                    })
                    .detach();
                }
                Err(e) => println!("[spike] hotkey manager failed: {e}"),
            }
        }

        // ---- Timers: remote commands, auto toggle, auto quit ------------------
        let st = state.clone();
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let cmd = win32::take_command();
                let quit = cx.update(|cx| match cmd {
                    win32::CMD_LOCK => {
                        apply_lock(&st, true, cx);
                        false
                    }
                    win32::CMD_UNLOCK => {
                        apply_lock(&st, false, cx);
                        false
                    }
                    win32::CMD_QUIT => true,
                    _ => false,
                });
                if quit {
                    println!("[spike] quit via WM_APP+3");
                    cx.update(|cx| cx.quit());
                    break;
                }
            }
        })
        .detach();

        if let Some(secs) = args.auto_toggle {
            let st = state.clone();
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(secs)).await;
                    cx.update(|cx| {
                        let locked = st.read(cx).locked;
                        apply_lock(&st, !locked, cx);
                    });
                }
            })
            .detach();
        }
        if let Some(secs) = args.quit_after {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs(secs)).await;
                println!("[spike] quit after {secs}s");
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
    });
}
