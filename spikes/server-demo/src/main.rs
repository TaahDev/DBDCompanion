//! Demo of the OBS server on top of the real `dbd-core` store (in memory, nothing is
//! written to disk unless `--persist` is given).
//!
//! ```text
//! cargo run -p server-demo -- [--port 47823] [--token SECRET] [--hotkeys] [--secs N]
//!                             [--persist] [--empty] [--title TXT] [--accent #RRGGBB]
//!                             [--scale 1.5] [--opacity 0.6] [--hide pb,total,er]
//!                             [--scope session]
//! ```
//! * `POST /api/action/{escape|death|undo|streak_plus|streak_minus|reset_session|
//!   toggle_overlay_lock|toggle_overlay_visible}` changes the store
//! * `--hotkeys`: Ctrl+Alt+Shift+F9 = escape, F10 = death, F11 = undo (spike 3 + 4)
//! * `--persist`: load/save the **real** data directory (`%APPDATA%\DBDOverlays` or
//!   `DBD_OVERLAYS_DATA_DIR`) – off by default so the demo never touches real stats
//! * default state is the reference image (5 / 5 / 12 / 11); `--empty` starts at zero
//!
//! This is also the reference wiring for the real app: Store -> `overlay_watch` -> server,
//! HTTP action / hotkey -> `Store::apply`.

use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use dbd_core::{Action, Model, Settings, Stats, StatsState, Storage, Store, StatScope, watch::overlay_watch};
use hotkeys::{HotkeyManager, KeyCombo};
use server::{ActionResult, BackgroundServer, ServerConfig};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).cloned();
    let has = |n: &str| args.iter().any(|a| a == n);
    let port: u16 = flag("--port").and_then(|p| p.parse().ok()).unwrap_or(server::DEFAULT_PORT);
    let token = flag("--token");
    let secs: Option<u64> = flag("--secs").and_then(|s| s.parse().ok());

    let storage = has("--persist").then(Storage::default_location);
    let store = match &storage {
        Some(st) => {
            let (store, issues) = st.load_store();
            for i in issues {
                println!("[demo] load issue: {} ({:?})", i.message, i.kind);
            }
            println!("[demo] persisting to {}", st.dir().display());
            store
        }
        None => {
            let mut model = Model::new();
            if !has("--empty") {
                let lifetime = Stats { current: 5, pb: 5, total: 12, escapes: 11 };
                model = Model::from_parts(StatsState { lifetime, session: lifetime }, Vec::new());
            }
            Store::new(Settings::default(), model)
        }
    };

    store.update_settings(|s| {
        if let Some(t) = flag("--title") {
            s.overlay.title = t;
        }
        if let Some(a) = flag("--accent") {
            s.overlay.accent_color = a;
        }
        if let Some(v) = flag("--scale").and_then(|v| v.parse().ok()) {
            s.overlay.scale = v;
        }
        if let Some(v) = flag("--opacity").and_then(|v| v.parse().ok()) {
            s.overlay.tile_opacity = v;
        }
        if let Some(h) = flag("--hide") {
            s.overlay.tiles.pb &= !h.contains("pb");
            s.overlay.tiles.total &= !h.contains("total");
            s.overlay.tiles.er &= !h.contains("er");
        }
        if flag("--scope").as_deref() == Some("session") {
            s.overlay.stat_scope = StatScope::Session;
        }
    });

    // Store -> watch -> server (keep `_view_sub` alive as long as the server runs)
    let (rx, _view_sub) = overlay_watch(&store);
    let handler: server::ActionHandler = {
        let store = store.clone();
        Arc::new(move |name: &str| match Action::from_str(name) {
            Ok(a) => {
                store.apply(a);
                ActionResult::Accepted
            }
            Err(_) => ActionResult::Unknown,
        })
    };

    let srv = match BackgroundServer::start(ServerConfig { port, port_search: 10, token }, rx, handler) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[demo] server start failed: {e}");
            std::process::exit(1);
        }
    };
    println!("[demo] listening on port {}", srv.port());
    println!("[demo] overlay: {}", srv.overlay_url("streak"));
    println!("[demo] checker: http://127.0.0.1:{}/assets/dev/checker.html", srv.port());

    store
        .subscribe(|snap, change| {
            println!("[demo] v{} {change:?} -> {:?}", snap.version, snap.overlay_view());
        })
        .detach();

    // Spike 3 + 4 integration: hotkey -> Action -> Store -> watch -> WebSocket
    let _hotkeys = if has("--hotkeys") {
        store.update_settings(|s| {
            s.set_hotkey(Action::Escape, Some("Ctrl+Alt+Shift+F9".into()));
            s.set_hotkey(Action::Death, Some("Ctrl+Alt+Shift+F10".into()));
            s.set_hotkey(Action::Undo, Some("Ctrl+Alt+Shift+F11".into()));
            // not registered in the demo (they would collide with the other apps' keys)
            for a in [Action::StreakPlus, Action::StreakMinus, Action::ResetSession, Action::ToggleOverlayLock, Action::ToggleOverlayVisible] {
                s.set_hotkey(a, None);
            }
        });
        let mgr = HotkeyManager::<Action>::start().expect("hotkey thread");
        for (a, c) in store.settings().bound_hotkeys() {
            let combo: KeyCombo = c.parse().expect("combo");
            match mgr.register(a, combo) {
                Ok(()) => println!("[demo] hotkey {combo} -> {a}"),
                Err(e) => println!("[demo] hotkey {combo} failed: {e}"),
            }
        }
        let events = mgr.events();
        let store = store.clone();
        std::thread::spawn(move || {
            // blocking receive in a plain thread (GPUI would `recv().await` in cx.spawn)
            while let Ok(ev) = events.recv_blocking() {
                println!("[demo] hotkey event {} -> {}", ev.combo, ev.action);
                store.apply(ev.action);
            }
        });
        Some(mgr)
    } else {
        None
    };

    // `--persist`: debounced flush loop like the real app would do it
    let flusher = storage.clone().map(|st| {
        let store = store.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(500));
                if let Err(e) = st.flush(&store) {
                    eprintln!("[demo] save failed: {e}");
                }
            }
        })
    });
    let _ = flusher;

    match secs {
        Some(s) => std::thread::sleep(Duration::from_secs(s)),
        None => loop {
            std::thread::sleep(Duration::from_secs(3600));
        },
    }
    println!("[demo] stopping");
    if let Some(st) = &storage {
        let _ = st.flush(&store);
    }
    drop(srv);
}
