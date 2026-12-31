//! Asset source of the app: the Lucide icons of the library plus the badge icons of the
//! overlays (`crates/app/assets/icons`, ISC license, copied from Lucide).

use std::borrow::Cow;

use gpui_kit::*;

const OVERLAY_ICONS: [(&str, &[u8]); 7] = [
    ("icons/flame.svg", include_bytes!("../assets/icons/flame.svg")),
    ("icons/trophy.svg", include_bytes!("../assets/icons/trophy.svg")),
    ("icons/swords.svg", include_bytes!("../assets/icons/swords.svg")),
    ("icons/door-open.svg", include_bytes!("../assets/icons/door-open.svg")),
    ("icons/skull.svg", include_bytes!("../assets/icons/skull.svg")),
    ("icons/timer.svg", include_bytes!("../assets/icons/timer.svg")),
    ("icons/dices.svg", include_bytes!("../assets/icons/dices.svg")),
];

/// Montserrat (SIL OFL 1.1, The Montserrat Project Authors) as two single-weight families, cut from
/// the variable font of the web overlay: ExtraBold (800) and SemiBold (600).
const FONT_HEAVY_TTF: &[u8] = include_bytes!("../assets/fonts/MontserratOverlayHeavy.ttf");
const FONT_SEMI_TTF: &[u8] = include_bytes!("../assets/fonts/MontserratOverlaySemi.ttf");
pub const FONT_HEAVY: &str = "MontserratOverlayHeavy";
pub const FONT_SEMI: &str = "MontserratOverlaySemi";

/// Makes the overlay fonts known to the text system. Call once at start-up.
pub fn register_fonts(cx: &App) {
    if let Err(e) = cx.text_system().add_fonts(vec![Cow::Borrowed(FONT_HEAVY_TTF), Cow::Borrowed(FONT_SEMI_TTF)]) {
        log::warn!("could not load the overlay fonts: {e:#}");
    }
}

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = OVERLAY_ICONS.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(*bytes)));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut all = gpui_kit::assets::Assets.list(path)?;
        all.extend(OVERLAY_ICONS.iter().filter(|(p, _)| p.starts_with(path)).map(|(p, _)| SharedString::from(*p)));
        all.sort();
        all.dedup();
        Ok(all)
    }
}
