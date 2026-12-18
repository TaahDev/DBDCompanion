//! Spike 3 demo for `crates/hotkeys`.
//!
//! ```text
//! hotkeys-demo selftest [--combo "Ctrl+Alt+Shift+F9"] [--combo2 "Ctrl+Alt+Shift+F10"]
//! hotkeys-demo listen <combo>... [--secs N]     print events
//! hotkeys-demo hold <combo> [--secs N]          register, print READY / FAILED <code>, wait
//! hotkeys-demo send <combo>                     inject the combo with SendInput
//! ```
//! The self test injects real key events (SendInput). Use combinations nobody uses.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use hotkeys::{HotkeyError, HotkeyEvent, HotkeyManager, KeyCombo, async_channel, inject::send_combo};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    A,
    B,
    Listen(usize),
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| {
        args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
    };
    let secs: u64 = flag("--secs").and_then(|s| s.parse().ok()).unwrap_or(10);
    let positional: Vec<&String> = {
        let mut v = Vec::new();
        let mut skip = false;
        for a in args.iter().skip(1) {
            if skip {
                skip = false;
                continue;
            }
            if a.starts_with("--") {
                skip = true;
                continue;
            }
            v.push(a);
        }
        v
    };
    let code = match args.first().map(String::as_str) {
        Some("selftest") => selftest(
            &flag("--combo").unwrap_or_else(|| "Ctrl+Alt+Shift+F9".into()),
            &flag("--combo2").unwrap_or_else(|| "Ctrl+Alt+Shift+F10".into()),
        ),
        Some("listen") => listen(&positional, secs),
        Some("hold") => hold(positional.first().map(|s| s.as_str()).unwrap_or(""), secs),
        Some("send") => {
            let c: KeyCombo = positional.first().map(|s| s.as_str()).unwrap_or("").parse().expect("combo");
            println!("sent {} events for {c}", send_combo(&c));
            0
        }
        _ => {
            eprintln!("usage: hotkeys-demo selftest|listen|hold|send …");
            2
        }
    };
    std::process::exit(code);
}

fn listen(combos: &[&String], secs: u64) -> i32 {
    let mgr = HotkeyManager::<Act>::start().expect("start");
    for (i, c) in combos.iter().enumerate() {
        match c.parse::<KeyCombo>() {
            Ok(combo) => match mgr.register(Act::Listen(i), combo) {
                Ok(()) => println!("registered {combo}"),
                Err(e) => println!("register {combo} failed: {e}"),
            },
            Err(e) => println!("invalid `{c}`: {e}"),
        }
    }
    let rx = mgr.events();
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if let Ok(ev) = rx.try_recv() {
            println!("EVENT {:?} {}", ev.action, ev.combo);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    0
}

/// Registers `combo` and keeps it for `secs` (used by the self test as "other process").
fn hold(combo: &str, secs: u64) -> i32 {
    let combo: KeyCombo = match combo.parse() {
        Ok(c) => c,
        Err(e) => {
            println!("INVALID {e}");
            return 3;
        }
    };
    let mgr = HotkeyManager::<Act>::start().expect("start");
    match mgr.register(Act::A, combo) {
        Ok(()) => {
            println!("READY");
            std::thread::sleep(Duration::from_secs(secs));
            0
        }
        Err(e) => {
            println!("FAILED {} {e}", e.win32_code().unwrap_or(0));
            2
        }
    }
}

// ---------------------------------------------------------------------------

struct T {
    failures: u32,
}

impl T {
    fn check(&mut self, ok: bool, what: &str) {
        println!("[{}] {what}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            self.failures += 1;
        }
    }
}

/// Collects events arriving within `window` (test helper; the app itself awaits the channel).
fn collect(rx: &async_channel::Receiver<HotkeyEvent<Act>>, window: Duration) -> Vec<HotkeyEvent<Act>> {
    let end = Instant::now() + window;
    let mut v = Vec::new();
    while Instant::now() < end {
        while let Ok(ev) = rx.try_recv() {
            v.push(ev);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    v
}

fn drain(rx: &async_channel::Receiver<HotkeyEvent<Act>>) {
    while rx.try_recv().is_ok() {}
}

#[cfg(windows)]
fn foreground_info() -> String {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId};
    unsafe {
        let h = GetForegroundWindow();
        let mut buf = [0u16; 256];
        let n = GetWindowTextW(h, &mut buf);
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        format!(
            "hwnd=0x{:X} pid={pid} (own pid={}) title=\"{}\"",
            h.0 as usize,
            std::process::id(),
            String::from_utf16_lossy(&buf[..n.max(0) as usize])
        )
    }
}

fn spawn_hold(combo: &KeyCombo) -> std::process::Child {
    Command::new(std::env::current_exe().expect("exe"))
        .args(["hold", &combo.to_string(), "--secs", "20"])
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn child")
}

fn first_line(child: &mut std::process::Child) -> String {
    use std::io::{BufRead, BufReader};
    let out = child.stdout.take().expect("stdout");
    let mut line = String::new();
    let _ = BufReader::new(out).read_line(&mut line);
    line.trim().to_string()
}

fn selftest(combo: &str, combo2: &str) -> i32 {
    let mut t = T { failures: 0 };
    let c1: KeyCombo = combo.parse().expect("combo");
    let c2: KeyCombo = combo2.parse().expect("combo2");
    let settle = Duration::from_millis(400);
    println!("combo1 = {c1} (vk 0x{:02X}, mods 0x{:X}), combo2 = {c2}", c1.vk(), c1.win32_modifiers());
    #[cfg(windows)]
    println!("foreground window: {}", foreground_info());

    let mgr = HotkeyManager::<Act>::start().expect("start");
    let rx = mgr.events();

    // 1. register + one press -> exactly one event
    t.check(mgr.register(Act::A, c1).is_ok(), "register combo1");
    let n = send_combo(&c1);
    t.check(n > 0, &format!("SendInput injected {n} events"));
    let evs = collect(&rx, settle);
    t.check(
        evs.len() == 1 && evs[0].action == Act::A && evs[0].combo == c1,
        &format!("exactly one event after one press (got {evs:?})"),
    );
    #[cfg(windows)]
    println!("       foreground during press: {}", foreground_info());

    // 2. three presses -> three events (no loss, no MOD_NOREPEAT side effects for separate presses)
    for _ in 0..3 {
        send_combo(&c1);
        std::thread::sleep(Duration::from_millis(30));
    }
    let evs = collect(&rx, settle);
    t.check(evs.len() == 3, &format!("three presses -> three events (got {})", evs.len()));

    // 3. same combo in a second manager (same process, other thread) -> conflict 1409
    {
        let other = HotkeyManager::<Act>::start().expect("start 2");
        let r = other.register(Act::A, c1);
        t.check(
            matches!(r, Err(HotkeyError::AlreadyRegistered { code: 1409, .. })),
            &format!("second manager, same combo -> AlreadyRegistered(1409): {r:?}"),
        );
    }

    // 4. same combo from a second process -> child reports FAILED 1409
    {
        let mut child = spawn_hold(&c1);
        let line = first_line(&mut child);
        let _ = child.kill();
        let _ = child.wait();
        t.check(line.starts_with("FAILED 1409"), &format!("second process, same combo -> `{line}`"));
    }

    // 5. other process owns the combo -> our register fails with 1409
    {
        let mut child = spawn_hold(&c2);
        let line = first_line(&mut child);
        let r = mgr.register(Act::B, c2);
        let _ = child.kill();
        let _ = child.wait();
        t.check(line == "READY", &format!("child process registered combo2 (`{line}`)"));
        t.check(
            matches!(&r, Err(e) if e.win32_code() == Some(1409) && e.is_conflict()),
            &format!("combo2 owned by other process -> our register fails: {r:?}"),
        );
    }

    // 6. duplicate within the manager -> DuplicateBinding
    let r = mgr.register(Act::B, c1);
    t.check(matches!(r, Err(HotkeyError::DuplicateBinding { .. })), &format!("same combo for another action -> {r:?}"));
    t.check(mgr.register(Act::A, c1).is_ok(), "re-register same action + combo is idempotent");

    // 7. suspend -> no event, combo free at OS level
    drain(&rx);
    mgr.suspend().expect("suspend");
    send_combo(&c1);
    let evs = collect(&rx, settle);
    t.check(evs.is_empty(), &format!("suspended: press -> no event (got {})", evs.len()));
    {
        let other = HotkeyManager::<Act>::start().expect("start 3");
        t.check(other.register(Act::A, c1).is_ok(), "suspended: combo is free for others (OS-level unregistered)");
    }
    t.check(mgr.bindings().map(|b| b.len()).unwrap_or(0) == 1, "suspended: binding is kept");

    // 8. resume -> works again
    let failed = mgr.resume().expect("resume");
    t.check(failed.is_empty(), &format!("resume re-registered everything (failed: {failed:?})"));
    send_combo(&c1);
    let evs = collect(&rx, settle);
    t.check(evs.len() == 1, &format!("resumed: press -> one event (got {})", evs.len()));

    // 9. rebinding an action replaces its old combo
    t.check(mgr.register(Act::A, c2).is_ok(), "rebind action A to combo2");
    send_combo(&c1);
    let old = collect(&rx, settle);
    send_combo(&c2);
    let new = collect(&rx, settle);
    t.check(old.is_empty(), &format!("old combo no longer fires (got {})", old.len()));
    t.check(
        new.len() == 1 && new[0].action == Act::A && new[0].combo == c2,
        &format!("new combo fires for A (got {new:?})"),
    );

    // 10. unregister + drop release the OS registration
    t.check(mgr.unregister(Act::A) == Ok(true), "unregister A");
    t.check(mgr.unregister(Act::A) == Ok(false), "unregister A again -> false");
    t.check(mgr.register(Act::A, c1).is_ok(), "register again");
    drop(mgr);
    {
        let mut child = spawn_hold(&c1);
        let line = first_line(&mut child);
        let _ = child.kill();
        let _ = child.wait();
        t.check(line == "READY", &format!("after drop, other process can register combo1 (`{line}`)"));
    }

    println!("\n{} failure(s)", t.failures);
    if t.failures == 0 { 0 } else { 1 }
}
