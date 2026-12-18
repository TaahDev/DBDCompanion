//! Conversions between the settings types (`dbd-core`) and the window placement types
//! (`overlay-win`), plus small formatting helpers (pure, unit-tested).

use dbd_core::{MonitorHint, OverlayPosition};
use overlay_win::{MonitorRef, Placement, Rect};

pub fn to_placement(p: &OverlayPosition) -> Placement {
    Placement {
        x: p.x,
        y: p.y,
        monitor: p
            .monitor
            .as_ref()
            .map(|m| MonitorRef { name: m.name.clone(), rect: Rect::from_size(m.x, m.y, m.width, m.height) }),
    }
}

pub fn to_position(p: &Placement) -> OverlayPosition {
    OverlayPosition {
        x: p.x,
        y: p.y,
        monitor: p.monitor.as_ref().map(|m| MonitorHint {
            name: m.name.clone(),
            x: m.rect.left,
            y: m.rect.top,
            width: m.rect.width(),
            height: m.rect.height(),
        }),
    }
}

/// `#RRGGBB` -> `0xRRGGBB` (`None` if not a valid colour).
pub fn parse_hex_color(s: &str) -> Option<u32> {
    let t = s.trim();
    if t.len() == 7 && t.starts_with('#') && t[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
        u32::from_str_radix(&t[1..], 16).ok()
    } else {
        None
    }
}

/// Percent-encodes everything except RFC 3986 unreserved characters (for `?token=` in the OBS URL).
pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// URL for the OBS browser source of the streak overlay.
#[cfg(test)]
pub fn obs_url(port: u16, token: Option<&str>) -> String {
    overlay_obs_url("streak", port, token)
}

/// OBS browser-source URL of the overlay served under `/overlay/<route>`.
pub fn overlay_obs_url(route: &str, port: u16, token: Option<&str>) -> String {
    match token {
        Some(t) if !t.is_empty() => format!("http://127.0.0.1:{port}/overlay/{route}?token={}", url_encode(t)),
        _ => format!("http://127.0.0.1:{port}/overlay/{route}"),
    }
}

/// Width/height of the OBS browser source for a scale factor.
#[cfg(test)]
pub fn obs_size(scale: f64) -> (u32, u32) {
    let w = (f64::from(dbd_core::OVERLAY_BASE_WIDTH) * scale).round() as u32;
    let h = (f64::from(dbd_core::OVERLAY_BASE_HEIGHT) * scale).round() as u32;
    (w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_roundtrip_keeps_position_and_monitor() {
        let pos = OverlayPosition {
            x: -1200,
            y: 340,
            monitor: Some(MonitorHint { name: r"\\.\DISPLAY2".into(), x: -1920, y: 0, width: 1920, height: 1080 }),
        };
        assert_eq!(to_position(&to_placement(&pos)), pos);
        let bare = OverlayPosition { x: 5, y: 6, monitor: None };
        assert_eq!(to_position(&to_placement(&bare)), bare);
    }

    #[test]
    fn hex_colors() {
        assert_eq!(parse_hex_color("#00FBFF"), Some(0x00FBFF));
        assert_eq!(parse_hex_color(" #1fe5f2 "), Some(0x1FE5F2));
        assert_eq!(parse_hex_color("00FBFF"), None);
        assert_eq!(parse_hex_color("#GGGGGG"), None);
    }

    #[test]
    fn obs_url_with_and_without_token() {
        assert_eq!(obs_url(47823, None), "http://127.0.0.1:47823/overlay/streak");
        assert_eq!(obs_url(47823, Some("")), "http://127.0.0.1:47823/overlay/streak");
        assert_eq!(obs_url(1, Some("a b&c")), "http://127.0.0.1:1/overlay/streak?token=a%20b%26c");
    }

    #[test]
    fn obs_size_follows_scale() {
        assert_eq!(obs_size(1.0), (640, 110));
        assert_eq!(obs_size(1.5), (960, 165));
        assert_eq!(obs_size(0.5), (320, 55));
    }
}
