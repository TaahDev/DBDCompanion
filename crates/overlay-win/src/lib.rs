//! Win32 helpers for the on-screen overlay window of DBDCompanion.
//!
//! * [`geometry`] – pure, platform-independent placement logic (`resolve_placement`,
//!   `clamp_to_visible`, `default_position`) and the types `Rect`, `MonitorInfo`, `Placement`.
//! * [`win32`] (Windows only) – [`OverlayWindow`]: topmost, no-activate subclass, frame
//!   removal, click-through on/off, position/size, DPI, monitor lookup, placement
//!   capture/restore; free functions `monitors()`, `foreground_window()`, `window_from_point()`.
//!
//! The crate does not depend on GPUI or on `dbd-core`: the app maps `OverlayWindow::placement()`
//! to/from `OverlayPosition` of the settings (x, y, monitor name + rectangle).
//!
//! Origin of the workarounds and their verification: `docs/PLAN.md`, sections 4 and 11
//! (spike 1/2). The spike `spikes/overlay-window` keeps its own copy of this code
//! (`src/win32.rs`, with test remote-control additions) and is intentionally unchanged.

pub mod geometry;
#[cfg(windows)]
pub mod win32;

pub use geometry::{
    DEFAULT_MARGIN, MIN_VISIBLE, MonitorInfo, MonitorRef, Placement, Rect, clamp_to_visible,
    default_position, resolve_placement,
};
#[cfg(windows)]
pub use win32::{
    OverlayOptions, OverlayWindow, RawHwnd, describe_ex_style, find_monitor, foreground_window,
    hwnd_of, monitors, window_from_point,
};
