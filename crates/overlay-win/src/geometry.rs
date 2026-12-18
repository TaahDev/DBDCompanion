//! Pure placement logic (no Win32 calls, testable everywhere): where should the overlay
//! window go, given a saved position and the monitors that exist *now*?
//!
//! All numbers are **physical pixels** in the virtual screen (the coordinates of
//! `SetWindowPos` / `GetWindowRect` in a per-monitor-DPI-aware process, which GPUI is).

/// Rectangle (`right`/`bottom` exclusive), like Win32 `RECT`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { left, top, right, bottom }
    }

    pub const fn from_size(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self { left: x, top: y, right: x + width, bottom: y + height }
    }

    pub const fn width(&self) -> i32 {
        self.right - self.left
    }

    pub const fn height(&self) -> i32 {
        self.bottom - self.top
    }

    /// Overlapping width and height with `other` (both 0 if they do not overlap).
    pub fn overlap(&self, other: &Rect) -> (i32, i32) {
        let w = (self.right.min(other.right) - self.left.max(other.left)).max(0);
        let h = (self.bottom.min(other.bottom) - self.top.max(other.top)).max(0);
        if w == 0 || h == 0 { (0, 0) } else { (w, h) }
    }

    /// Squared distance from a point to the rectangle (0 if inside).
    fn dist2_to_point(&self, x: i32, y: i32) -> i64 {
        let dx = i64::from((self.left - x).max(0).max(x - (self.right - 1)));
        let dy = i64::from((self.top - y).max(0).max(y - (self.bottom - 1)));
        dx * dx + dy * dy
    }
}

/// One display, as reported by `monitors()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorInfo {
    /// Win32 device name, e.g. `\\.\DISPLAY2` (stable across reboots unless the setup changes).
    pub device_name: String,
    /// Full monitor area.
    pub rect: Rect,
    /// Area without taskbar.
    pub work_rect: Rect,
    /// Effective DPI (96 = 100 %).
    pub dpi: u32,
    pub primary: bool,
}

impl MonitorInfo {
    /// Scale factor (1.0 = 100 %, 1.25 = 125 %).
    pub fn scale(&self) -> f64 {
        f64::from(self.dpi) / 96.0
    }

    pub fn to_ref(&self) -> MonitorRef {
        MonitorRef { name: self.device_name.clone(), rect: self.rect }
    }
}

/// Identity + geometry of the monitor a window was on when its position was saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorRef {
    pub name: String,
    pub rect: Rect,
}

/// A saved window position (top-left corner) plus the monitor it was on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub monitor: Option<MonitorRef>,
}

/// Minimum part of the window (per axis, in pixels) that has to stay on a monitor for a
/// position to count as "visible".
pub const MIN_VISIBLE: i32 = 48;

/// Distance of the default position from the work-area corner.
pub const DEFAULT_MARGIN: i32 = 40;

/// Default spot for a never-placed overlay: top-left of the primary monitor's work area
/// with a margin (top-left of the first monitor if none is marked primary; `(0, 0)`
/// without any monitor information).
pub fn default_position(size: (i32, i32), monitors: &[MonitorInfo]) -> (i32, i32) {
    let Some(m) = monitors.iter().find(|m| m.primary).or_else(|| monitors.first()) else {
        return (0, 0);
    };
    clamp_into(m.work_rect.left + DEFAULT_MARGIN, m.work_rect.top + DEFAULT_MARGIN, size, &m.work_rect)
}

/// Position to use for a saved placement:
///
/// 1. No saved placement -> [`default_position`].
/// 2. The saved monitor still exists (matched by device name): if its rectangle changed
///    (resolution / arrangement), keep the offset *relative to the monitor*.
/// 3. The saved monitor is gone: keep the relative offset on the primary monitor.
/// 4. Finally [`clamp_to_visible`]: a window that would be (almost) off-screen is pulled
///    onto the nearest monitor.
pub fn resolve_placement(
    saved: Option<&Placement>,
    size: (i32, i32),
    monitors: &[MonitorInfo],
) -> (i32, i32) {
    let Some(p) = saved else {
        return default_position(size, monitors);
    };
    let (mut x, mut y) = (p.x, p.y);
    if let Some(hint) = &p.monitor {
        let target = monitors
            .iter()
            .find(|m| m.device_name == hint.name)
            .or_else(|| monitors.iter().find(|m| m.primary).or_else(|| monitors.first()));
        if let Some(m) = target
            && m.rect != hint.rect
        {
            x = m.rect.left + (p.x - hint.rect.left);
            y = m.rect.top + (p.y - hint.rect.top);
        }
    }
    clamp_to_visible(x, y, size, monitors)
}

/// Keeps `(x, y)` if at least [`MIN_VISIBLE`] pixels (per axis, or the whole window if it is
/// smaller) overlap some monitor; otherwise moves the window fully into the work area of the
/// nearest monitor. Without monitor information the input is returned unchanged.
pub fn clamp_to_visible(x: i32, y: i32, size: (i32, i32), monitors: &[MonitorInfo]) -> (i32, i32) {
    if monitors.is_empty() {
        return (x, y);
    }
    let win = Rect::from_size(x, y, size.0, size.1);
    let need_w = MIN_VISIBLE.min(size.0.max(1));
    let need_h = MIN_VISIBLE.min(size.1.max(1));
    if monitors.iter().any(|m| {
        let (w, h) = win.overlap(&m.rect);
        w >= need_w && h >= need_h
    }) {
        return (x, y);
    }
    let (cx, cy) = (x + size.0 / 2, y + size.1 / 2);
    let nearest = monitors
        .iter()
        .min_by_key(|m| m.rect.dist2_to_point(cx, cy))
        .expect("monitors is not empty");
    clamp_into(x, y, size, &nearest.work_rect)
}

/// Moves a window of `size` into `area` (top-left wins if the window is larger).
fn clamp_into(x: i32, y: i32, size: (i32, i32), area: &Rect) -> (i32, i32) {
    let max_x = (area.right - size.0).max(area.left);
    let max_y = (area.bottom - size.1).max(area.top);
    (x.clamp(area.left, max_x), y.clamp(area.top, max_y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(name: &str, x: i32, y: i32, w: i32, h: i32, primary: bool) -> MonitorInfo {
        let rect = Rect::from_size(x, y, w, h);
        // 40 px taskbar at the bottom
        let work_rect = Rect::new(rect.left, rect.top, rect.right, rect.bottom - 40);
        MonitorInfo { device_name: name.into(), rect, work_rect, dpi: 96, primary }
    }

    /// The test machine of the spikes: 2560x1440 primary + two 1080p monitors.
    fn three() -> Vec<MonitorInfo> {
        vec![
            mon(r"\\.\DISPLAY1", 0, 0, 2560, 1440, true),
            mon(r"\\.\DISPLAY2", -1920, 0, 1920, 1080, false),
            mon(r"\\.\DISPLAY3", 2560, 0, 1920, 1080, false),
        ]
    }

    const SIZE: (i32, i32) = (340, 250);

    #[test]
    fn rect_basics() {
        let r = Rect::from_size(10, 20, 100, 50);
        assert_eq!((r.width(), r.height()), (100, 50));
        assert_eq!(r.overlap(&Rect::new(60, 0, 200, 30)), (50, 10));
        assert_eq!(r.overlap(&Rect::new(110, 0, 200, 30)), (0, 0)); // touching edge
        assert_eq!(r.overlap(&Rect::new(500, 500, 600, 600)), (0, 0));
    }

    #[test]
    fn no_saved_position_uses_the_primary_work_area_corner() {
        assert_eq!(default_position(SIZE, &three()), (DEFAULT_MARGIN, DEFAULT_MARGIN));
        // primary is not first in the list
        let mut ms = three();
        ms.swap(0, 1);
        assert_eq!(default_position(SIZE, &ms), (DEFAULT_MARGIN, DEFAULT_MARGIN));
        assert_eq!(resolve_placement(None, SIZE, &three()), (40, 40));
    }

    #[test]
    fn no_monitor_info_leaves_things_alone() {
        assert_eq!(default_position(SIZE, &[]), (0, 0));
        assert_eq!(clamp_to_visible(-9999, 77, SIZE, &[]), (-9999, 77));
        let p = Placement { x: 5, y: 6, monitor: None };
        assert_eq!(resolve_placement(Some(&p), SIZE, &[]), (5, 6));
    }

    #[test]
    fn visible_positions_are_kept_even_on_negative_monitors() {
        let ms = three();
        assert_eq!(clamp_to_visible(100, 100, SIZE, &ms), (100, 100));
        assert_eq!(clamp_to_visible(-1800, 40, SIZE, &ms), (-1800, 40)); // DISPLAY2
        assert_eq!(clamp_to_visible(3000, 900, SIZE, &ms), (3000, 900)); // DISPLAY3
    }

    #[test]
    fn partially_off_screen_is_kept_while_enough_remains_visible() {
        let ms = three();
        // 100 px of the window still on DISPLAY1 (left edge of the desktop is DISPLAY2, so use top)
        assert_eq!(clamp_to_visible(100, -200, SIZE, &ms), (100, -200)); // 50 px visible vertically
        // only 10 px visible vertically -> pulled in
        assert_eq!(clamp_to_visible(100, -240, SIZE, &ms), (100, 0));
    }

    #[test]
    fn position_on_a_vanished_monitor_is_pulled_to_the_nearest_one() {
        // DISPLAY3 (right) was unplugged; window was at x=3000
        let ms = &three()[..2];
        // nearest is DISPLAY1 (primary), fully inside its work area
        assert_eq!(clamp_to_visible(3000, 900, SIZE, ms), (2560 - 340, 900));
        // below the work area
        assert_eq!(clamp_to_visible(100, 5000, SIZE, ms), (100, 1400 - 250));
    }

    #[test]
    fn window_far_away_is_clamped_into_the_work_area_not_the_taskbar() {
        let ms = vec![mon(r"\\.\DISPLAY1", 0, 0, 1920, 1080, true)];
        assert_eq!(clamp_to_visible(-5000, -5000, SIZE, &ms), (0, 0));
        assert_eq!(clamp_to_visible(5000, 5000, SIZE, &ms), (1920 - 340, 1040 - 250));
    }

    #[test]
    fn oversized_window_sticks_to_the_top_left_of_the_work_area() {
        let ms = vec![mon(r"\\.\DISPLAY1", 0, 0, 300, 200, true)];
        assert_eq!(clamp_to_visible(-4000, -4000, (500, 400), &ms), (0, 0));
    }

    #[test]
    fn tiny_windows_need_to_be_fully_visible_only() {
        let ms = vec![mon(r"\\.\DISPLAY1", 0, 0, 1920, 1080, true)];
        // 20x20 window whose 20x20 area is on screen -> fine although smaller than MIN_VISIBLE
        assert_eq!(clamp_to_visible(10, 10, (20, 20), &ms), (10, 10));
    }

    #[test]
    fn saved_monitor_present_with_same_geometry_keeps_the_position() {
        let ms = three();
        let p = Placement { x: -1800, y: 40, monitor: Some(ms[1].to_ref()) };
        assert_eq!(resolve_placement(Some(&p), SIZE, &ms), (-1800, 40));
    }

    #[test]
    fn monitor_moved_in_the_arrangement_keeps_the_relative_offset() {
        // DISPLAY2 used to be left of the primary at x=-1920, now it is on the right at x=2560
        let hint = MonitorRef { name: r"\\.\DISPLAY2".into(), rect: Rect::from_size(-1920, 0, 1920, 1080) };
        let p = Placement { x: -1800, y: 40, monitor: Some(hint) };
        let now = vec![
            mon(r"\\.\DISPLAY1", 0, 0, 2560, 1440, true),
            mon(r"\\.\DISPLAY2", 2560, 0, 1920, 1080, false),
        ];
        assert_eq!(resolve_placement(Some(&p), SIZE, &now), (2560 + 120, 40));
    }

    #[test]
    fn monitor_resolution_change_keeps_the_relative_offset_and_stays_visible() {
        let hint = MonitorRef { name: r"\\.\DISPLAY1".into(), rect: Rect::from_size(0, 0, 2560, 1440) };
        let p = Placement { x: 2200, y: 1300, monitor: Some(hint) };
        let now = vec![mon(r"\\.\DISPLAY1", 0, 0, 1920, 1080, true)];
        // 2200 > monitor width -> pulled inside
        assert_eq!(resolve_placement(Some(&p), SIZE, &now), (1920 - 340, 1040 - 250));
    }

    #[test]
    fn saved_monitor_gone_falls_back_to_primary_with_relative_offset() {
        let hint = MonitorRef { name: r"\\.\DISPLAY3".into(), rect: Rect::from_size(2560, 0, 1920, 1080) };
        let p = Placement { x: 3000, y: 500, monitor: Some(hint) };
        let now = vec![mon(r"\\.\DISPLAY1", 0, 0, 2560, 1440, true)];
        // offset (440, 500) relative to the old monitor -> same offset on the primary
        assert_eq!(resolve_placement(Some(&p), SIZE, &now), (440, 500));
    }

    #[test]
    fn placement_without_hint_is_just_clamped() {
        let ms = three();
        let p = Placement { x: 8000, y: 100, monitor: None };
        let (x, y) = resolve_placement(Some(&p), SIZE, &ms);
        assert_eq!(y, 100);
        assert_eq!(x, 4480 - 340); // right edge of DISPLAY3
    }

    #[test]
    fn monitor_scale() {
        let mut m = mon("x", 0, 0, 100, 100, true);
        m.dpi = 120;
        assert!((m.scale() - 1.25).abs() < 1e-9);
    }
}
