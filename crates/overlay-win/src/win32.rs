//! Win32 side of the overlay: everything GPUI 0.3.0 cannot do itself (see
//! `docs/PLAN.md` section 11 for the findings behind each workaround).
//!
//! # Threading
//! All functions that take a window must be called **on the thread that owns the window**
//! (for GPUI: the main/UI thread). [`OverlayWindow`] is `Copy + Send` only because it is an
//! integer; do not use it from other threads.
//!
//! # Safety model
//! `unsafe` is confined to FFI calls into `user32`/`gdi32`/`shcore` with
//! * a window handle that is either valid or not (all calls tolerate invalid handles and
//!   report failure through their return value, which we ignore or turn into `None`/defaults),
//! * out-pointers to locals that live for the duration of the call,
//! * the subclass procedure, whose contract is documented at [`subclass_proc`].

#![allow(unsafe_code)]

use std::sync::Mutex;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST,
    MONITORINFOEXW, MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GA_ROOT, GWL_EXSTYLE, GWL_STYLE, GWLP_WNDPROC, GetAncestor,
    GetClientRect, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, HWND_TOPMOST, IsWindow,
    IsWindowVisible, LWA_ALPHA, MA_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetLayeredWindowAttributes,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, WINDOW_EX_STYLE, WM_MOUSEACTIVATE, WM_NCDESTROY,
    WNDPROC, WS_BORDER, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    WS_SYSMENU, WS_THICKFRAME, WindowFromPoint,
};

use crate::geometry::{MonitorInfo, MonitorRef, Placement, Rect, resolve_placement};

/// HWND as a plain integer (HWND itself is `!Send`; GPUI entities and closures want `Send`).
pub type RawHwnd = isize;

fn hwnd(raw: RawHwnd) -> HWND {
    HWND(raw as *mut core::ffi::c_void)
}

/// Extracts the Win32 HWND of any window that implements `HasWindowHandle`
/// (GPUI's `Window` does; `raw-window-handle` must be 0.6, same as GPUI).
pub fn hwnd_of(window: &impl HasWindowHandle) -> Option<RawHwnd> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// How [`OverlayWindow::setup`] prepares the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlayOptions {
    /// Replace the window style by plain `WS_POPUP`. GPUI creates `WindowKind::PopUp`
    /// windows with style 0 (= `WS_OVERLAPPED`, which Windows turns into `WS_CAPTION`); DWM
    /// then draws an invisible resize frame as drop shadow plus a 1 px line around the
    /// transparent overlay. Leave `true` for GPUI windows.
    pub popup_frame: bool,
}

impl Default for OverlayOptions {
    fn default() -> Self {
        Self { popup_frame: true }
    }
}

/// A native overlay window (wrapper around its HWND).
///
/// Typical use with GPUI:
/// ```ignore
/// cx.open_window(options, |window, cx| {
///     if let Some(w) = overlay_win::OverlayWindow::from_window(window) {
///         w.setup(OverlayOptions::default());                 // topmost, no-activate, no frame
///         w.set_click_through(settings.overlay.locked);       // locked = click-through
///         let (x, y) = w.restore_placement(saved.as_ref(), (width_px, height_px));
///     }
///     /* … build the view … */
/// }).detach();
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OverlayWindow(RawHwnd);

impl OverlayWindow {
    pub fn from_raw(raw: RawHwnd) -> Self {
        Self(raw)
    }

    /// From a GPUI `Window` (or anything with a window handle).
    pub fn from_window(window: &impl HasWindowHandle) -> Option<Self> {
        hwnd_of(window).map(Self)
    }

    pub fn raw(&self) -> RawHwnd {
        self.0
    }

    /// `true` while the window still exists.
    pub fn is_valid(&self) -> bool {
        // SAFETY: IsWindow accepts any handle value and just answers false for invalid ones.
        unsafe { IsWindow(Some(hwnd(self.0))).as_bool() }
    }

    // ---- styles ------------------------------------------------------------------

    pub fn style(&self) -> u32 {
        // SAFETY: plain query on a window handle; invalid handle -> 0.
        unsafe { GetWindowLongPtrW(hwnd(self.0), GWL_STYLE) as u32 }
    }

    pub fn ex_style(&self) -> u32 {
        // SAFETY: as above.
        unsafe { GetWindowLongPtrW(hwnd(self.0), GWL_EXSTYLE) as u32 }
    }

    fn set_ex_style(&self, style: u32) {
        // SAFETY: only called with a style derived from the window's current style.
        unsafe {
            SetWindowLongPtrW(hwnd(self.0), GWL_EXSTYLE, style as isize);
        }
    }

    /// Base overlay setup, to be called once right after the window was created:
    ///
    /// * `WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`, no `WS_EX_APPWINDOW`
    ///   (always on top, not in taskbar/Alt-Tab, never takes focus),
    /// * optionally the frame removal described at [`OverlayOptions::popup_frame`]
    ///   (the client area keeps its exact position and size),
    /// * a window subclass that answers `WM_MOUSEACTIVATE` with `MA_NOACTIVATE`. GPUI answers
    ///   `MA_ACTIVATE` unconditionally, which overrides `WS_EX_NOACTIVATE`: without the
    ///   subclass a click on the unlocked overlay activates it and steals the game's focus,
    ///   and dragging did not work at all in our tests.
    pub fn setup(&self, options: OverlayOptions) {
        let mut ex = self.ex_style();
        ex |= WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0;
        ex &= !WS_EX_APPWINDOW.0;
        self.set_ex_style(ex);
        if options.popup_frame {
            self.make_popup_frame();
        }
        self.reassert_topmost();
        install_subclass(self.0);
    }

    fn make_popup_frame(&self) {
        let style = (self.style() & !(WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0 | WS_BORDER.0)) | WS_POPUP.0;
        let mut client = RECT::default();
        let mut origin = POINT::default();
        // SAFETY: out-pointers reference locals; the calls only read window geometry, then
        // the style is replaced and the frame recalculated while the client area is pinned
        // to its previous screen rectangle.
        unsafe {
            let _ = GetClientRect(hwnd(self.0), &mut client);
            let _ = ClientToScreen(hwnd(self.0), &mut origin);
            SetWindowLongPtrW(hwnd(self.0), GWL_STYLE, style as isize);
            let _ = SetWindowPos(
                hwnd(self.0),
                None,
                origin.x,
                origin.y,
                client.right - client.left,
                client.bottom - client.top,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    /// `SetWindowPos(HWND_TOPMOST)` – call again whenever another topmost window may have
    /// covered the overlay (after showing, after lock changes, optionally periodically).
    pub fn reassert_topmost(&self) {
        // SAFETY: no pointers; flags keep position/size and do not activate.
        unsafe {
            let _ = SetWindowPos(
                hwnd(self.0),
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        // On a window that is not shown yet, SetWindowPos leaves WS_EX_TOPMOST unset (found by
        // the unit test); set the flag directly so the window is topmost when it appears.
        let ex = self.ex_style();
        if ex & WS_EX_TOPMOST.0 == 0 && !self.is_visible() {
            self.set_ex_style(ex | WS_EX_TOPMOST.0);
        }
    }

    // ---- click-through -----------------------------------------------------------

    /// `true` = **locked**: click-through (`WS_EX_LAYERED | WS_EX_TRANSPARENT`), clicks go to the
    /// window below. `false` = **unlocked**: `WS_EX_TRANSPARENT` and `WS_EX_LAYERED` removed, the
    /// window receives mouse input (drag via GPUI's `WindowControlArea::Drag`).
    ///
    /// Per-pixel alpha of the GPUI/DirectComposition surface is preserved (verified in the
    /// spike). Re-asserts topmost.
    pub fn set_click_through(&self, locked: bool) {
        self.set_click_through_with(locked, false);
    }

    /// Like [`set_click_through`](Self::set_click_through); with `keep_layered` the unlocked
    /// window keeps `WS_EX_LAYERED` (only `WS_EX_TRANSPARENT` is removed).
    pub fn set_click_through_with(&self, locked: bool, keep_layered: bool) {
        let mut ex = self.ex_style();
        if locked {
            ex |= WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0;
        } else {
            ex &= !WS_EX_TRANSPARENT.0;
            if !keep_layered {
                ex &= !WS_EX_LAYERED.0;
            }
        }
        self.set_ex_style(ex);
        if ex & WS_EX_LAYERED.0 != 0 {
            // A layered window stays invisible until its attributes were set once.
            // SAFETY: no pointers; alpha 255 = fully opaque, per-pixel alpha still applies.
            unsafe {
                let _ = SetLayeredWindowAttributes(hwnd(self.0), COLORREF(0), 255, LWA_ALPHA);
            }
        }
        self.reassert_topmost();
    }

    /// `true` if mouse clicks currently pass through the window.
    pub fn is_click_through(&self) -> bool {
        self.ex_style() & WS_EX_TRANSPARENT.0 != 0
    }

    // ---- visibility --------------------------------------------------------------

    /// Shows (without activating) or hides the window. **Not verified with a running GPUI
    /// render loop** – if hiding misbehaves, close/re-open the GPUI window instead.
    pub fn set_visible(&self, visible: bool) {
        // SAFETY: plain ShowWindow call.
        unsafe {
            let _ = ShowWindow(hwnd(self.0), if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
        if visible {
            self.reassert_topmost();
        }
    }

    pub fn is_visible(&self) -> bool {
        // SAFETY: plain query.
        unsafe { IsWindowVisible(hwnd(self.0)).as_bool() }
    }

    // ---- geometry ----------------------------------------------------------------

    /// Window rectangle in physical screen pixels (for a `WS_POPUP` window = client area).
    pub fn rect(&self) -> Rect {
        let mut r = RECT::default();
        // SAFETY: out-pointer to a local.
        unsafe {
            let _ = GetWindowRect(hwnd(self.0), &mut r);
        }
        Rect::new(r.left, r.top, r.right, r.bottom)
    }

    /// Moves the window (top-left, physical pixels). Does not activate or change z-order.
    pub fn set_position(&self, x: i32, y: i32) {
        // SAFETY: no pointers.
        unsafe {
            let _ = SetWindowPos(hwnd(self.0), None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    /// Resizes the window (physical pixels), keeping the top-left corner.
    pub fn set_size(&self, width: i32, height: i32) {
        // SAFETY: no pointers.
        unsafe {
            let _ = SetWindowPos(hwnd(self.0), None, 0, 0, width, height, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    /// Moves and resizes in one step (physical pixels).
    pub fn set_rect(&self, rect: Rect) {
        // SAFETY: no pointers.
        unsafe {
            let _ = SetWindowPos(
                hwnd(self.0),
                None,
                rect.left,
                rect.top,
                rect.width(),
                rect.height(),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    /// DPI of the monitor the window is on (96 = 100 %; 96 if the process is not DPI aware).
    pub fn dpi(&self) -> u32 {
        // SAFETY: plain query; returns 0 for an invalid window.
        match unsafe { GetDpiForWindow(hwnd(self.0)) } {
            0 => 96,
            d => d,
        }
    }

    /// `dpi() / 96`.
    pub fn scale_factor(&self) -> f64 {
        f64::from(self.dpi()) / 96.0
    }

    // ---- monitors / placement ------------------------------------------------------

    /// The monitor that contains most of the window (nearest one if it is off-screen).
    pub fn monitor(&self) -> Option<MonitorInfo> {
        // SAFETY: MonitorFromWindow with DEFAULTTONEAREST always returns a monitor handle (or null).
        let h = unsafe { MonitorFromWindow(hwnd(self.0), MONITOR_DEFAULTTONEAREST) };
        monitor_info(h)
    }

    /// Current position + monitor, ready to be saved in the settings.
    pub fn placement(&self) -> Placement {
        let r = self.rect();
        Placement { x: r.left, y: r.top, monitor: self.monitor().map(|m| m.to_ref()) }
    }

    /// Computes (via [`resolve_placement`] against the monitors that exist *now*) where a
    /// saved placement should go and moves the window there. Returns the position used.
    /// With `None` the default spot (primary monitor, top-left with margin) is used.
    ///
    /// `size` is the window size in physical pixels (needed to keep it on screen); it does not
    /// resize the window.
    pub fn restore_placement(&self, saved: Option<&Placement>, size: (i32, i32)) -> (i32, i32) {
        let (x, y) = resolve_placement(saved, size, &monitors());
        self.set_position(x, y);
        (x, y)
    }
}

// ---------------------------------------------------------------------------------------
// Monitors and misc queries (free functions)
// ---------------------------------------------------------------------------------------

fn monitor_info(h: HMONITOR) -> Option<MonitorInfo> {
    if h.is_invalid() {
        return None;
    }
    let mut mi = MONITORINFOEXW::default();
    mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: `mi` is a properly sized MONITORINFOEXW with cbSize set, as the API requires.
    let ok = unsafe { GetMonitorInfoW(h, &mut mi as *mut MONITORINFOEXW as *mut _).as_bool() };
    if !ok {
        return None;
    }
    let len = mi.szDevice.iter().position(|&c| c == 0).unwrap_or(mi.szDevice.len());
    let device_name = String::from_utf16_lossy(&mi.szDevice[..len]);
    let (mut dx, mut dy) = (0u32, 0u32);
    // SAFETY: out-pointers to locals. Failure (e.g. unsupported) leaves 0 -> default 96.
    let dpi = unsafe { GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) }
        .ok()
        .filter(|_| dx != 0)
        .map_or(96, |_| dx);
    let r = mi.monitorInfo.rcMonitor;
    let w = mi.monitorInfo.rcWork;
    Some(MonitorInfo {
        device_name,
        rect: Rect::new(r.left, r.top, r.right, r.bottom),
        work_rect: Rect::new(w.left, w.top, w.right, w.bottom),
        dpi,
        primary: mi.monitorInfo.dwFlags & 1 != 0, // MONITORINFOF_PRIMARY
    })
}

unsafe extern "system" fn enum_monitor(h: HMONITOR, _hdc: HDC, _rc: *mut RECT, data: LPARAM) -> windows::core::BOOL {
    // SAFETY: `data` is the address of the `Vec<MonitorInfo>` owned by `monitors()`, which
    // outlives the synchronous EnumDisplayMonitors call.
    let out = unsafe { &mut *(data.0 as *mut Vec<MonitorInfo>) };
    if let Some(m) = monitor_info(h) {
        out.push(m);
    }
    windows::core::BOOL(1)
}

/// All monitors currently attached (primary first). Empty only if the query fails.
pub fn monitors() -> Vec<MonitorInfo> {
    let mut out: Vec<MonitorInfo> = Vec::new();
    // SAFETY: the callback receives a pointer to `out`, which stays alive for the whole
    // (synchronous) enumeration.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(enum_monitor), LPARAM(&mut out as *mut _ as isize));
    }
    out.sort_by_key(|m| !m.primary);
    out
}

/// Which monitor (by saved reference) is currently attached, if any.
pub fn find_monitor(r: &MonitorRef) -> Option<MonitorInfo> {
    monitors().into_iter().find(|m| m.device_name == r.name)
}

/// The window that currently has the foreground (focus) – handy to verify that the overlay
/// does not steal it.
pub fn foreground_window() -> RawHwnd {
    // SAFETY: plain query.
    unsafe { GetForegroundWindow().0 as RawHwnd }
}

/// Top-level window that would receive a click at the given physical screen point.
pub fn window_from_point(x: i32, y: i32) -> RawHwnd {
    // SAFETY: plain queries.
    unsafe {
        let h = WindowFromPoint(POINT { x, y });
        GetAncestor(h, GA_ROOT).0 as RawHwnd
    }
}

/// Human-readable list of the interesting extended styles (logging).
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
    let names: Vec<&str> = FLAGS.iter().filter(|(f, _)| style & f.0 != 0).map(|(_, n)| *n).collect();
    format!("0x{style:08X} [{}]", names.join("|"))
}

// ---------------------------------------------------------------------------------------
// Window subclass (WM_MOUSEACTIVATE -> MA_NOACTIVATE)
// ---------------------------------------------------------------------------------------

/// (hwnd, original window procedure) of every subclassed window. A handful of entries at
/// most (one per overlay), so a Vec behind a mutex is plenty.
static SUBCLASSED: Mutex<Vec<(RawHwnd, isize)>> = Mutex::new(Vec::new());

fn subclassed() -> std::sync::MutexGuard<'static, Vec<(RawHwnd, isize)>> {
    SUBCLASSED.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn install_subclass(raw: RawHwnd) {
    let mut procs = subclassed();
    if procs.iter().any(|(h, _)| *h == raw) {
        return; // already installed (setup called twice)
    }
    // SAFETY: replaces the window procedure of a window owned by this thread with
    // `subclass_proc`, which forwards everything else to the previous procedure that is
    // stored in `SUBCLASSED` *before* any message can reach it (we hold the lock, and the
    // window thread is the caller, so it cannot be processing messages concurrently).
    let old = unsafe { SetWindowLongPtrW(hwnd(raw), GWLP_WNDPROC, subclass_proc as *const () as isize) };
    if old != 0 {
        procs.push((raw, old));
    }
}

/// Is the window currently subclassed by us? (tests, diagnostics)
pub fn is_subclassed(raw: RawHwnd) -> bool {
    subclassed().iter().any(|(h, _)| *h == raw)
}

/// Window procedure that sits in front of GPUI's.
///
/// # Contract
/// * Installed only by [`install_subclass`], which records the previous procedure for the
///   same HWND before returning; `subclass_proc` looks it up by HWND on every message.
/// * `WM_MOUSEACTIVATE` -> `MA_NOACTIVATE`; everything else is forwarded unchanged.
/// * On `WM_NCDESTROY` (last message of a window) the registry entry is removed after
///   forwarding, so a recycled HWND value is never confused with the dead window.
unsafe extern "system" fn subclass_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    let raw = h.0 as RawHwnd;
    let old = subclassed().iter().find(|(r, _)| *r == raw).map(|(_, p)| *p).unwrap_or(0);
    // SAFETY: `old` is the WNDPROC that was installed for this HWND before we replaced it
    // (non-zero, checked at registration), so transmuting it back into a WNDPROC is sound.
    let result = unsafe {
        if old == 0 {
            DefWindowProcW(h, msg, wp, lp)
        } else {
            let old: WNDPROC = std::mem::transmute::<isize, WNDPROC>(old);
            CallWindowProcW(old, h, msg, wp, lp)
        }
    };
    if msg == WM_NCDESTROY {
        subclassed().retain(|(r, _)| *r != raw);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Once;
    use windows::Win32::Foundation::HINSTANCE;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, RegisterClassExW, SendMessageW, WNDCLASSEXW, WS_OVERLAPPEDWINDOW,
    };
    use windows::core::w;

    /// Own top-level test window (hidden), destroyed on drop. Uses `DefWindowProcW` like a
    /// plain window; the subclass must therefore be what makes `WM_MOUSEACTIVATE` answer
    /// `MA_NOACTIVATE`.
    struct TestWindow(HWND);

    unsafe extern "system" fn test_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        // SAFETY: forwards the message untouched to the default procedure.
        unsafe { DefWindowProcW(h, msg, wp, lp) }
    }

    impl TestWindow {
        fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
            static REGISTER: Once = Once::new();
            REGISTER.call_once(|| {
                // SAFETY: registers a window class with a valid procedure and static name.
                unsafe {
                    let inst: HINSTANCE = GetModuleHandleW(None).unwrap().into();
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(test_proc),
                        hInstance: inst,
                        lpszClassName: w!("OverlayWinTestWindow"),
                        ..Default::default()
                    };
                    RegisterClassExW(&wc);
                }
            });
            // SAFETY: creates a hidden top-level window on this thread.
            let hwnd = unsafe {
                let inst: HINSTANCE = GetModuleHandleW(None).unwrap().into();
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("OverlayWinTestWindow"),
                    w!("overlay-win test"),
                    WS_OVERLAPPEDWINDOW,
                    x,
                    y,
                    w,
                    h,
                    None,
                    None,
                    Some(inst),
                    None,
                )
                .expect("create test window")
            };
            TestWindow(hwnd)
        }

        fn ow(&self) -> OverlayWindow {
            OverlayWindow::from_raw(self.0.0 as RawHwnd)
        }

        fn mouse_activate(&self) -> isize {
            // SAFETY: same-thread SendMessage straight into the window procedure.
            unsafe { SendMessageW(self.0, WM_MOUSEACTIVATE, Some(WPARAM(0)), Some(LPARAM(0))).0 }
        }
    }

    impl Drop for TestWindow {
        fn drop(&mut self) {
            // SAFETY: destroying our own window on its creating thread.
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }

    const MA_ACTIVATE: isize = 1;

    #[test]
    fn setup_sets_topmost_toolwindow_noactivate() {
        let t = TestWindow::new(100, 100, 340, 250);
        let w = t.ow();
        w.setup(OverlayOptions::default());
        let ex = w.ex_style();
        assert_ne!(ex & WS_EX_TOPMOST.0, 0, "{}", describe_ex_style(ex));
        assert_ne!(ex & WS_EX_TOOLWINDOW.0, 0);
        assert_ne!(ex & WS_EX_NOACTIVATE.0, 0);
        assert_eq!(ex & WS_EX_APPWINDOW.0, 0);
        assert!(w.is_valid());
    }

    #[test]
    fn topmost_also_holds_for_a_visible_window_and_after_show() {
        let t = TestWindow::new(30000, 30000, 340, 250);
        let w = t.ow();
        w.setup(OverlayOptions::default());
        w.set_visible(true); // SW_SHOWNOACTIVATE + reassert
        assert!(w.is_visible());
        assert_ne!(w.ex_style() & WS_EX_TOPMOST.0, 0, "{}", describe_ex_style(w.ex_style()));
        w.reassert_topmost();
        assert_ne!(w.ex_style() & WS_EX_TOPMOST.0, 0);
        w.set_visible(false);
    }

    #[test]
    fn popup_frame_removes_caption_and_keeps_the_client_area_in_place() {
        let t = TestWindow::new(200, 150, 340, 250);
        let w = t.ow();
        let mut client = RECT::default();
        let mut origin = POINT::default();
        // SAFETY: out-pointers to locals.
        unsafe {
            GetClientRect(t.0, &mut client).unwrap();
            let _ = ClientToScreen(t.0, &mut origin);
        }
        assert_ne!(w.style() & WS_CAPTION.0, 0, "test window starts with a caption");
        w.setup(OverlayOptions { popup_frame: true });
        assert_eq!(w.style() & (WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0), 0);
        assert_ne!(w.style() & WS_POPUP.0, 0);
        assert_eq!(
            w.rect(),
            Rect::from_size(origin.x, origin.y, client.right - client.left, client.bottom - client.top)
        );
    }

    #[test]
    fn popup_frame_can_be_skipped() {
        let t = TestWindow::new(0, 0, 300, 200);
        let w = t.ow();
        let before = w.style();
        w.setup(OverlayOptions { popup_frame: false });
        assert_eq!(w.style(), before);
    }

    #[test]
    fn subclass_refuses_mouse_activation_and_forwards_the_rest() {
        let t = TestWindow::new(0, 0, 300, 200);
        let w = t.ow();
        assert_eq!(t.mouse_activate(), MA_ACTIVATE, "plain window activates on click");
        assert!(!is_subclassed(w.raw()));
        w.setup(OverlayOptions::default());
        assert!(is_subclassed(w.raw()));
        assert_eq!(t.mouse_activate(), MA_NOACTIVATE as isize);
        // other messages still reach the original procedure (WM_GETTEXTLENGTH of the title)
        // SAFETY: same-thread SendMessage.
        let len = unsafe {
            SendMessageW(t.0, windows::Win32::UI::WindowsAndMessaging::WM_GETTEXTLENGTH, None, None).0
        };
        assert_eq!(len as usize, "overlay-win test".len());
    }

    #[test]
    fn setup_twice_installs_one_subclass_only() {
        let t = TestWindow::new(0, 0, 300, 200);
        let w = t.ow();
        w.setup(OverlayOptions::default());
        w.setup(OverlayOptions::default());
        assert_eq!(subclassed().iter().filter(|(h, _)| *h == w.raw()).count(), 1);
        assert_eq!(t.mouse_activate(), MA_NOACTIVATE as isize);
    }

    #[test]
    fn subclass_entry_is_removed_when_the_window_is_destroyed() {
        let raw;
        {
            let t = TestWindow::new(0, 0, 300, 200);
            raw = t.ow().raw();
            t.ow().setup(OverlayOptions::default());
            assert!(is_subclassed(raw));
        }
        assert!(!is_subclassed(raw));
    }

    #[test]
    fn click_through_toggles_the_style_flags() {
        let t = TestWindow::new(0, 0, 300, 200);
        let w = t.ow();
        w.setup(OverlayOptions::default());
        assert!(!w.is_click_through());
        w.set_click_through(true);
        assert!(w.is_click_through());
        assert_ne!(w.ex_style() & WS_EX_LAYERED.0, 0);
        w.set_click_through(false);
        assert!(!w.is_click_through());
        assert_eq!(w.ex_style() & WS_EX_LAYERED.0, 0, "default unlock removes LAYERED");
        // still topmost / no-activate after toggling
        assert_ne!(w.ex_style() & WS_EX_TOPMOST.0, 0);
        assert_ne!(w.ex_style() & WS_EX_NOACTIVATE.0, 0);
        w.set_click_through(true);
        w.set_click_through_with(false, true);
        assert!(!w.is_click_through());
        assert_ne!(w.ex_style() & WS_EX_LAYERED.0, 0, "keep_layered keeps LAYERED");
    }

    #[test]
    fn position_and_size_roundtrip() {
        let t = TestWindow::new(0, 0, 300, 200);
        let w = t.ow();
        w.setup(OverlayOptions::default()); // popup: rect == client area
        w.set_rect(Rect::from_size(321, 123, 340, 250));
        assert_eq!(w.rect(), Rect::from_size(321, 123, 340, 250));
        w.set_position(-50, 77);
        assert_eq!(w.rect(), Rect::from_size(-50, 77, 340, 250));
        w.set_size(425, 313);
        assert_eq!(w.rect(), Rect::from_size(-50, 77, 425, 313));
    }

    #[test]
    fn visibility_toggle() {
        let t = TestWindow::new(30000, 30000, 300, 200); // far off-screen: no flicker while testing
        let w = t.ow();
        w.setup(OverlayOptions::default());
        assert!(!w.is_visible());
        w.set_visible(true);
        assert!(w.is_visible());
        w.set_visible(false);
        assert!(!w.is_visible());
    }

    #[test]
    fn monitors_are_reported_with_sane_values() {
        let ms = monitors();
        assert!(!ms.is_empty());
        assert!(ms[0].primary, "primary monitor comes first");
        assert_eq!(ms.iter().filter(|m| m.primary).count(), 1);
        for m in &ms {
            assert!(m.device_name.starts_with(r"\\.\"), "{}", m.device_name);
            assert!(m.rect.width() > 0 && m.rect.height() > 0);
            assert!(m.work_rect.width() > 0);
            assert!(m.dpi >= 96, "dpi {}", m.dpi);
        }
    }

    #[test]
    fn placement_capture_and_restore_roundtrip_on_this_machine() {
        let t = TestWindow::new(0, 0, 300, 200);
        let w = t.ow();
        w.setup(OverlayOptions::default());
        let primary = monitors().remove(0);
        let (x, y) = (primary.work_rect.left + 120, primary.work_rect.top + 90);
        w.set_rect(Rect::from_size(x, y, 340, 250));
        let saved = w.placement();
        assert_eq!((saved.x, saved.y), (x, y));
        assert_eq!(saved.monitor.as_ref().map(|m| m.name.as_str()), Some(primary.device_name.as_str()));
        w.set_position(0, 0);
        assert_eq!(w.restore_placement(Some(&saved), (340, 250)), (x, y));
        assert_eq!(w.rect().left, x);
        // never placed -> default spot on the primary work area
        let (dx, dy) = w.restore_placement(None, (340, 250));
        assert_eq!((dx, dy), (primary.work_rect.left + 40, primary.work_rect.top + 40));
    }

    #[test]
    fn a_position_on_a_missing_monitor_ends_up_on_screen() {
        let t = TestWindow::new(0, 0, 300, 200);
        let w = t.ow();
        w.setup(OverlayOptions::default());
        w.set_size(340, 250);
        let saved = Placement {
            x: 200_000,
            y: 150_000,
            monitor: Some(MonitorRef { name: r"\\.\DISPLAY99".into(), rect: Rect::from_size(199_000, 149_000, 1920, 1080) }),
        };
        w.restore_placement(Some(&saved), (340, 250));
        let r = w.rect();
        let ms = monitors();
        assert!(
            ms.iter().any(|m| {
                let (ow, oh) = r.overlap(&m.rect);
                ow >= 48 && oh >= 48
            }),
            "window at {r:?} is not on any of {ms:?}"
        );
    }
}
