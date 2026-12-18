//! Design tokens: `web/tokens.json` is the single source of truth (also meant for
//! the GPUI renderer). The server turns it into CSS custom properties
//! (`GET /assets/tokens.css`).
//!
//! Rules: nested keys are joined with `-` and camelCase becomes kebab-case
//! (`color.tileOpacity` -> `--color-tile-opacity`). Numbers in the groups
//! `radius`, `space`, `fontSize`, `size`, `letterSpacing` get a `px` unit, numbers in
//! `motion` get `ms`. Six-digit hex colours
//! additionally get an `-rgb` triplet (`--color-tile-rgb: 26, 26, 26`) so CSS
//! can use `rgba(var(--color-tile-rgb), var(--color-tile-opacity))` without
//! newer colour functions (OBS ships an older Chromium).

use serde_json::Value;

const PX_GROUPS: &[&str] = &["radius", "space", "fontSize", "size", "letterSpacing"];

fn kebab(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for (i, ch) in s.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if i > 0 {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
        } else if ch == '_' || ch == '.' {
            out.push('-');
        } else {
            out.push(ch);
        }
    }
    out
}

fn hex_rgb(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

fn walk(prefix: &str, group: &str, v: &Value, out: &mut Vec<(String, String)>) {
    match v {
        Value::Object(map) => {
            for (k, child) in map {
                if k.starts_with('$') {
                    continue; // comments / metadata like "$description"
                }
                let name = if prefix.is_empty() { kebab(k) } else { format!("{prefix}-{}", kebab(k)) };
                let g = if prefix.is_empty() { k.as_str() } else { group };
                walk(&name, g, child, out);
            }
        }
        Value::Number(n) => {
            let unit = if PX_GROUPS.contains(&group) {
                "px"
            } else if group == "motion" {
                "ms"
            } else {
                ""
            };
            out.push((prefix.to_string(), format!("{n}{unit}")));
        }
        Value::String(s) => {
            out.push((prefix.to_string(), s.clone()));
            if let Some((r, g, b)) = hex_rgb(s) {
                out.push((format!("{prefix}-rgb"), format!("{r}, {g}, {b}")));
            }
        }
        Value::Bool(b) => out.push((prefix.to_string(), b.to_string())),
        Value::Array(_) | Value::Null => {}
    }
}

/// Converts the token JSON into a `:root { … }` CSS block.
pub fn css_from_json(json: &str) -> Result<String, serde_json::Error> {
    let v: Value = serde_json::from_str(json)?;
    let mut vars = Vec::new();
    walk("", "", &v, &mut vars);
    let mut css = String::from("/* generated from web/tokens.json - do not edit */\n:root {\n");
    for (k, v) in vars {
        css.push_str(&format!("  --{k}: {v};\n"));
    }
    css.push_str("}\n");
    Ok(css)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_groups_units_and_rgb() {
        let css = css_from_json(
            r##"{"$description":"x","color":{"accent":"#1FE5F2","tileOpacity":0.85},
                "radius":{"tile":12},"fontSize":{"currentValue":80},"fontWeight":{"value":900},
                "font":{"family":"'Poppins', sans-serif"}}"##,
        )
        .unwrap();
        assert!(css.contains("--color-accent: #1FE5F2;"));
        assert!(css.contains("--color-accent-rgb: 31, 229, 242;"));
        assert!(css.contains("--color-tile-opacity: 0.85;"));
        assert!(css.contains("--radius-tile: 12px;"));
        assert!(css.contains("--font-size-current-value: 80px;"));
        assert!(css.contains("--font-weight-value: 900;"));
        assert!(css.contains("--font-family: 'Poppins', sans-serif;"));
        assert!(!css.contains("description"));
    }

    #[test]
    fn real_token_file_is_valid() {
        let json = include_str!("../../../web/tokens.json");
        let css = css_from_json(json).unwrap();
        assert!(css.contains("--color-accent:"));
    }
}
