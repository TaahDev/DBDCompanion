//! Win32 helpers for the on-screen overlay window.
//!
//! GPUI (0.3.0) has no API for "always on top", click-through or
//! "never activate", so these are applied directly to the HWND that GPUI
//! created. Later this module moves to `crates/overlay-win`.

#![allow(unsafe_code)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, GA_ROOT, GWL_EXSTYLE, GWL_STYLE, GWLP_WNDPROC, WS_BORDER, WS_CAPTION,
    WS_POPUP, WS_SYSMENU, WS_THICKFRAME, GetAncestor, GetForegroundWindow,
    GetWindowLongPtrW, GetWindowRect, HWND_TOPMOST, LWA_ALPHA, MA_NOACTIVATE,
    GetClientRect, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetLayeredWindowAttributes,
    SetWindowLongPtrW, SetWindowPos, WINDOW_EX_STYLE, WM_ACTIVATE, WM_APP, WM_ENTERSIZEMOVE,
    WM_EXITSIZEMOVE, WM_LBUTTONDOWN, WM_MOUSEACTIVATE, WM_NCHITTEST, WM_NCLBUTTONDOWN, WNDPROC,
    WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WindowFromPoint,
};

/// HWND as plain integer, so it can live in GPUI entities / statics (HWND is !Send).
pub type RawHwnd = isize;

fn hwnd(raw: RawHwnd) -> HWND {
    HWND(raw as *mut core::ffi::c_void)
}

/// Extracts the Win32 HWND of any window that implements `HasWindowHandle`
/// (GPUI's `Window` does).
pub fn hwnd_of(window: &impl HasWindowHandle) -> Option<RawHwnd> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

pub fn ex_style(raw: RawHwnd) -> u32 {
    unsafe { GetWindowLongPtrW(hwnd(raw), GWL_EXSTYLE) as u32 }
}

fn set_ex_style(raw: RawHwnd, style: u32) {
    unsafe {
        SetWindowLongPtrW(hwnd(raw), GWL_EXSTYLE, style as isize);
    }
}

/// Human readable list of the interesting extended styles.
pub fn describe_ex_style(style: u32) -> String {
    const FLAGS: &[(WINDOW_EX_STYLE, &str)] = &[
        (WS_EX_TOPMOST, "TOPMOST"),
        (WS_EX_TOOLWINDOW, "TOOLWINDOW"),
        (WS_EX_NOACTIVATE, "NOACTIVATE"),
        (WS_EX_LAYERED, "LAYERED"),
        (WS_EX_TRANSPARENT, "TRANSPARENT"),
        (WS_EX_APPWINDOW, "APPWINDOW"),
        (WS_EX_NOREDIRECTIONBITMAP, "NOREDIRECTIONBITMAP"),
    ];
    let names: Vec<&str> = FLAGS
        .iter()
        .filter(|(f, _)| style & f.0 != 0)
        .map(|(_, n)| *n)
        .collect();
    format!("0x{style:08X} [{}]", names.join("|"))
}

pub fn style(raw: RawHwnd) -> u32 {
    unsafe { GetWindowLongPtrW(hwnd(raw), GWL_STYLE) as u32 }
}

/// Base overlay setup: topmost, tool window (no taskbar / Alt-Tab), never activates.
///
/// `popup_frame`: GPUI creates `WindowKind::PopUp` with style 0 (= WS_OVERLAPPED, which
/// Windows turns into WS_CAPTION). That leaves an invisible resize frame around the
/// client area, which DWM draws as a drop shadow plus a 1 px top line. Replacing the
/// style with plain WS_POPUP removes both.
pub fn make_overlay(raw: RawHwnd, popup_frame: bool) {
    let mut style = ex_style(raw);
    style |= WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0;
    style &= !WS_EX_APPWINDOW.0;
    set_ex_style(raw, style);
    if popup_frame {
        let s = (self::style(raw) & !(WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0 | WS_BORDER.0))
            | WS_POPUP.0;
        unsafe {
            // keep the client area exactly where/how big it was
            let mut client = RECT::default();
            let _ = GetClientRect(hwnd(raw), &mut client);
            let mut origin = POINT::default();
            let _ = ClientToScreen(hwnd(raw), &mut origin);
            SetWindowLongPtrW(hwnd(raw), GWL_STYLE, s as isize);
            let _ = SetWindowPos(
                hwnd(raw),
                None,
                origin.x,
                origin.y,
                client.right - client.left,
                client.bottom - client.top,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
    reassert_topmost(raw);
    install_subclass(raw);
}

/// `SetWindowPos(HWND_TOPMOST)` – call again whenever another topmost window may have covered us.
pub fn reassert_topmost(raw: RawHwnd) {
    unsafe {
        let _ = SetWindowPos(
            hwnd(raw),
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// Locked = click-through (`WS_EX_LAYERED | WS_EX_TRANSPARENT`).
/// Unlocked = `WS_EX_TRANSPARENT` removed (and `WS_EX_LAYERED` too unless `keep_layered`).
pub fn set_click_through(raw: RawHwnd, locked: bool, keep_layered: bool) {
    let mut style = ex_style(raw);
    if locked {
        style |= WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0;
    } else {
        style &= !WS_EX_TRANSPARENT.0;
        if !keep_layered {
            style &= !WS_EX_LAYERED.0;
        }
    }
    set_ex_style(raw, style);
    if style & WS_EX_LAYERED.0 != 0 {
        // A layered window stays invisible until its attributes are set once.
        unsafe {
            let _ = SetLayeredWindowAttributes(hwnd(raw), COLORREF(0), 255, LWA_ALPHA);
        }
    }
    reassert_topmost(raw);
}

pub fn window_rect(raw: RawHwnd) -> (i32, i32, i32, i32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd(raw), &mut r);
    }
    (r.left, r.top, r.right, r.bottom)
}

pub fn foreground_window() -> RawHwnd {
    unsafe { GetForegroundWindow().0 as RawHwnd }
}

/// Top-level window that would receive a click at the given physical screen point.
pub fn window_from_point(x: i32, y: i32) -> RawHwnd {
    unsafe {
        let h = WindowFromPoint(POINT { x, y });
        GetAncestor(h, GA_ROOT).0 as RawHwnd
    }
}

// ---------------------------------------------------------------------------
// Window subclass
//
// * GPUI answers WM_MOUSEACTIVATE with MA_ACTIVATE unconditionally, which would
//   override WS_EX_NOACTIVATE and steal focus from the game when the unlocked
//   overlay is dragged. We answer MA_NOACTIVATE instead (switchable for testing).
// * WM_APP+1/+2/+3 are a tiny remote control for automated tests
//   (lock / unlock / quit), polled by the GPUI side via `take_command`.
// ---------------------------------------------------------------------------

pub static NOACTIVATE_FIX: AtomicBool = AtomicBool::new(true);
static PENDING_CMD: AtomicU32 = AtomicU32::new(0);
static OLD_PROCS: Mutex<Vec<(RawHwnd, isize)>> = Mutex::new(Vec::new());

pub const CMD_LOCK: u32 = 1;
pub const CMD_UNLOCK: u32 = 2;
pub const CMD_QUIT: u32 = 3;

pub fn take_command() -> u32 {
    PENDING_CMD.swap(0, Ordering::SeqCst)
}

fn install_subclass(raw: RawHwnd) {
    let mut procs = OLD_PROCS.lock().unwrap();
    if procs.iter().any(|(h, _)| *h == raw) {
        return;
    }
    let old = unsafe { SetWindowLongPtrW(hwnd(raw), GWLP_WNDPROC, subclass_proc as *const () as isize) };
    procs.push((raw, old));
}

unsafe extern "system" fn subclass_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_MOUSEACTIVATE && NOACTIVATE_FIX.load(Ordering::Relaxed) {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    if (WM_APP + 1..=WM_APP + 3).contains(&msg) {
        PENDING_CMD.store(msg - WM_APP, Ordering::SeqCst);
        return LRESULT(0);
    }
    let old = OLD_PROCS
        .lock()
        .unwrap()
        .iter()
        .find(|(raw, _)| *raw == h.0 as RawHwnd)
        .map(|(_, p)| *p)
        .unwrap_or(0);
    // SAFETY: `old` is the WNDPROC GPUI registered for this HWND.
    let result = unsafe {
        let old: WNDPROC = std::mem::transmute::<isize, WNDPROC>(old);
        CallWindowProcW(old, h, msg, wp, lp)
    };
    if TRACE.load(Ordering::Relaxed) {
        match msg {
            WM_NCHITTEST => println!("[trace] WM_NCHITTEST -> {}", result.0),
            WM_NCLBUTTONDOWN => println!("[trace] WM_NCLBUTTONDOWN ht={} -> {}", wp.0, result.0),
            WM_LBUTTONDOWN => println!("[trace] WM_LBUTTONDOWN -> {}", result.0),
            WM_ENTERSIZEMOVE => println!("[trace] WM_ENTERSIZEMOVE"),
            WM_EXITSIZEMOVE => println!("[trace] WM_EXITSIZEMOVE"),
            WM_ACTIVATE => println!("[trace] WM_ACTIVATE wp={}", wp.0),
            _ => {}
        }
    }
    result
}

/// Log selected window messages of the overlay (env `SPIKE_TRACE=1`).
pub static TRACE: AtomicBool = AtomicBool::new(false);
