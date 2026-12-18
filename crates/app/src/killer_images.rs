//! Killer portraits for the GPUI views: the same webp files the OBS page uses
//! (`web/killers/<slug>.webp`, 384 px, and `web/killers/small/<slug>.webp`, 128 px for lists),
//! read from the files embedded by the `server` crate and decoded lazily, once per image.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use gpui_kit::*;

type Cache = Mutex<HashMap<(String, bool), Option<Arc<Image>>>>;

fn cache() -> &'static Cache {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Path of a portrait inside the embedded `web/` folder.
pub fn asset_path(slug: &str, small: bool) -> String {
    if small { format!("killers/small/{slug}.webp") } else { format!("killers/{slug}.webp") }
}

/// The portrait of a killer; `small` selects the 128 px copy (gallery, sidebar). `None` for an
/// unknown slug.
pub fn portrait(slug: &str, small: bool) -> Option<Arc<Image>> {
    let mut cache = cache().lock().unwrap_or_else(PoisonError::into_inner);
    cache
        .entry((slug.to_string(), small))
        .or_insert_with(|| {
            let bytes = server::web_asset(&asset_path(slug, small))?;
            Some(Arc::new(Image::from_bytes(ImageFormat::Webp, bytes.into_owned())))
        })
        .clone()
}

#[cfg(test)]
mod tests {
    // not `use super::*`: that would pull in the `test` attribute macro of `gpui_kit::*`
    use super::{asset_path, portrait};

    #[test]
    fn every_killer_has_both_portraits_embedded() {
        for k in dbd_core::KILLERS {
            for small in [false, true] {
                let path = asset_path(k.slug, small);
                let bytes = server::web_asset(&path).unwrap_or_else(|| panic!("{path} is not embedded"));
                assert!(bytes.starts_with(b"RIFF") && bytes[8..12] == *b"WEBP", "{path} is not a webp file");
            }
        }
    }

    #[test]
    fn unknown_killers_have_no_portrait() {
        assert!(portrait("nobody", false).is_none());
        assert!(portrait("nobody", true).is_none());
    }
}
