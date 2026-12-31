//! DBDCompanion – GPUI app (binary `dbdcompanion`).
//!
//! * `--log`          verbose log (debug level) echoed to stderr, in addition to the log file
//! * `--quit-after N` quit after N seconds (automated tests)
//! * `--minimized`  start hidden in the tray (used by the autostart entry)
//! * `--tab overlay|obs|hotkeys|settings|info|appearance|killer|killer-appearance|duel|duel-appearance|randomizer|randomizer-appearance`  start on this tab (screenshots)
//!
//! Environment: `DBD_OVERLAYS_DATA_DIR` moves config/stats/log (tests, portable use),
//! `DBD_OVERLAYS_LOG=debug` is the same as `--log` without the stderr echo.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod convert;
mod duel_bar;
mod killer_images;
mod logging;
mod model;
mod overlay;
mod prefs;
mod randomizer_reel;
mod texts;
mod theme;
mod tray;
mod ui;
mod winutil;

use std::time::Duration;

use dbd_core::{Storage, app_info};
use gpui_kit::*;

use model::AppModel;
use winutil::Instance;

#[derive(Default)]
struct Args {
    log: bool,
    quit_after: Option<u64>,
    tab: u8,
    /// Start hidden in the tray (autostart).
    minimized: bool,
}

fn parse_args() -> Args {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--log" => a.log = true,
            "--minimized" => a.minimized = true,
            "--quit-after" => a.quit_after = it.next().and_then(|v| v.parse().ok()),
            "--tab" => {
                a.tab = match it.next().as_deref() {
                    Some("obs") => 1,
                    Some("hotkeys") => 2,
                    Some("settings") => 3,
                    Some("info") => 4,
                    Some("appearance") => 5,
                    Some("killer") => 6,
                    Some("killer-appearance") => 7,
                    Some("duel") => 8,
                    Some("duel-appearance") => 9,
                    Some("randomizer") => 10,
                    Some("randomizer-appearance") => 11,
                    _ => 0,
                }
            }
            other => eprintln!("unknown argument: {other}"),
        }
    }
    a
}

/// Stable key of a data directory for the single-instance mutex (FNV-1a of the lower-cased path).
fn instance_key(dir: &std::path::Path) -> String {
    let s = dir.to_string_lossy().to_lowercase();
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn main() {
    let args = parse_args();
    if args.log {
        winutil::attach_parent_console();
    }
    ui::INITIAL_TAB.store(args.tab, std::sync::atomic::Ordering::Relaxed);
    let storage = Storage::default_location();
    let verbose = args.log || std::env::var("DBD_OVERLAYS_LOG").is_ok_and(|v| v.eq_ignore_ascii_case("debug"));
    logging::init(storage.dir(), verbose, args.log);
    log::info!("{} {} starting, data dir {}", app_info::APP_NAME, env!("CARGO_PKG_VERSION"), storage.dir().display());

    let _instance = match winutil::acquire_instance(&instance_key(storage.dir())) {
        Instance::First(guard) => guard,
        Instance::AlreadyRunning => {
            log::info!("another instance is already running – bringing its window to the front");
            if !winutil::raise_window_by_title(&app_info::main_window_title()) {
                log::warn!("the running instance has no visible main window");
            }
            return;
        }
    };

    let (store, issues) = storage.load_store();
    for i in &issues {
        log::warn!("load issue: {} ({:?}) {}", i.file.display(), i.kind, i.message);
    }

    application().with_assets(assets::AppAssets).run(move |cx: &mut App| {
        gpui_kit::init(cx);
        assets::register_fonts(cx);
        theme::apply(cx);

        let model = cx.new(|cx| AppModel::new(store, storage, issues, cx));
        cx.on_app_quit({
            let model = model.clone();
            move |cx| {
                model.update(cx, |m, _| m.shutdown());
                async {}
            }
        })
        .detach();

        // `--minimized`: only possible with a working tray icon, otherwise nobody could bring the window back
        let start_hidden = args.minimized && model.read(cx).tray.is_some();
        ui::open_main_window(model.clone(), start_hidden, cx);
        for id in overlay::OverlayId::ALL {
            overlay::open_overlay_window(model.clone(), id, cx);
        }

        if let Some(secs) = args.quit_after {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs(secs)).await;
                log::info!("quit after {secs}s");
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
    });
    log::info!("exited");
}
