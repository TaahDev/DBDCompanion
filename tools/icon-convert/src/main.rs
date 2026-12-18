//! One-off asset conversion (run manually, results are checked into the repo):
//!
//! ```text
//! cargo run -p icon-convert
//! ```
//!
//! * `assets/icons/Escape.webp` (white-ish line art, semi-transparent dark fill) is converted 1:1 into
//!   `crates/app/assets/icon-escape.png`: PNG decoding is the most robust path in GPUI.
//! * `crates/app/assets/app-icon.ico`: simple app/tray icon (cyan rounded square with the
//!   white door) generated from the same source, used for the exe resource and the tray.
//!
//! The icons of the other project in `assets/icons` (Owalay, pfpOwa, unknown-user, twitch) are
//! never used.

use image::{Rgba, RgbaImage, imageops};

fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let src = root.join("assets/icons/Escape.webp");
    let out_dir = root.join("crates/app/assets");
    std::fs::create_dir_all(&out_dir).expect("create assets dir");

    let img = image::open(&src).expect("open Escape.webp").to_rgba8();
    let light = img;
    let png = out_dir.join("icon-escape.png");
    light.save(&png).expect("write png");
    println!("wrote {} ({}x{})", png.display(), light.width(), light.height());

    // app icon: dark rounded square, cyan ring, white door in the middle
    let size = 256u32;
    let mut icon = RgbaImage::from_pixel(size, size, Rgba([0, 0, 0, 0]));
    let radius = 52.0f32;
    for y in 0..size {
        for x in 0..size {
            if inside_rounded(x as f32 + 0.5, y as f32 + 0.5, size as f32, radius) {
                let border = !inside_rounded_inset(x as f32 + 0.5, y as f32 + 0.5, size as f32, radius, 12.0);
                icon.put_pixel(x, y, if border { Rgba([0x00, 0xFB, 0xFF, 255]) } else { Rgba([0x14, 0x14, 0x16, 255]) });
            }
        }
    }
    let door = imageops::resize(&light, 176, 176, imageops::FilterType::Lanczos3);
    imageops::overlay(&mut icon, &door, 40, 40);
    let ico = out_dir.join("app-icon.ico");
    icon.save_with_format(&ico, image::ImageFormat::Ico).expect("write ico");
    println!("wrote {}", ico.display());
}

fn inside_rounded(x: f32, y: f32, size: f32, r: f32) -> bool {
    inside_rounded_inset(x, y, size, r, 0.0)
}

fn inside_rounded_inset(x: f32, y: f32, size: f32, r: f32, inset: f32) -> bool {
    let (lo, hi) = (inset, size - inset);
    let r = (r - inset).max(0.0);
    if x < lo || x > hi || y < lo || y > hi {
        return false;
    }
    let cx = x.clamp(lo + r, hi - r);
    let cy = y.clamp(lo + r, hi - r);
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}
