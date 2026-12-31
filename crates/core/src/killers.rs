//! The killers of the game, in gallery order (same list and order as the DBDRanked overlay).
//!
//! The `slug` is the stable id: it is the key of the per-killer statistics in `stats.json`, the
//! name of the portrait file (`web/killers/<slug>.webp`) and part of the OBS state. Never rename
//! one; only append new killers.

/// One killer: display name and stable id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Killer {
    pub name: &'static str,
    pub slug: &'static str,
}

impl Killer {
    /// Name without the leading "The " (narrow labels).
    pub fn short_name(&self) -> &'static str {
        self.name.strip_prefix("The ").unwrap_or(self.name)
    }
}

/// Number of killers in [`KILLERS`].
pub const KILLER_COUNT: usize = 45;

/// Every killer. The first one is the default pick.
pub const KILLERS: [Killer; KILLER_COUNT] = [
    Killer { name: "The Trapper", slug: "the-trapper" },
    Killer { name: "The Wraith", slug: "the-wraith" },
    Killer { name: "The Hillbilly", slug: "the-hillbilly" },
    Killer { name: "The Nurse", slug: "the-nurse" },
    Killer { name: "The Shape", slug: "the-shape" },
    Killer { name: "The Hag", slug: "the-hag" },
    Killer { name: "The Doctor", slug: "the-doctor" },
    Killer { name: "The Huntress", slug: "the-huntress" },
    Killer { name: "The Cannibal", slug: "the-cannibal" },
    Killer { name: "The Nightmare", slug: "the-nightmare" },
    Killer { name: "The Pig", slug: "the-pig" },
    Killer { name: "The Clown", slug: "the-clown" },
    Killer { name: "The Spirit", slug: "the-spirit" },
    Killer { name: "The Legion", slug: "the-legion" },
    Killer { name: "The Plague", slug: "the-plague" },
    Killer { name: "The Ghost Face", slug: "the-ghost-face" },
    Killer { name: "The Demogorgon", slug: "the-demogorgon" },
    Killer { name: "The Oni", slug: "the-oni" },
    Killer { name: "The Deathslinger", slug: "the-deathslinger" },
    Killer { name: "The Executioner", slug: "the-executioner" },
    Killer { name: "The Blight", slug: "the-blight" },
    Killer { name: "The Twins", slug: "the-twins" },
    Killer { name: "The Trickster", slug: "the-trickster" },
    Killer { name: "The Nemesis", slug: "the-nemesis" },
    Killer { name: "The Cenobite", slug: "the-cenobite" },
    Killer { name: "The Artist", slug: "the-artist" },
    Killer { name: "The Onryō", slug: "the-onryo" },
    Killer { name: "The Dredge", slug: "the-dredge" },
    Killer { name: "The Mastermind", slug: "the-mastermind" },
    Killer { name: "The Knight", slug: "the-knight" },
    Killer { name: "The Skull Merchant", slug: "the-skull-merchant" },
    Killer { name: "The Singularity", slug: "the-singularity" },
    Killer { name: "The Xenomorph", slug: "the-xenomorph" },
    Killer { name: "The Good Guy", slug: "the-good-guy" },
    Killer { name: "The Unknown", slug: "the-unknown" },
    Killer { name: "The Lich", slug: "the-lich" },
    Killer { name: "The Dark Lord", slug: "the-dark-lord" },
    Killer { name: "The Houndmaster", slug: "the-houndmaster" },
    Killer { name: "The Ghoul", slug: "the-ghoul" },
    Killer { name: "The Animatronic", slug: "the-animatronic" },
    Killer { name: "The Krasue", slug: "the-krasue" },
    Killer { name: "The First", slug: "the-first" },
    Killer { name: "The Slasher", slug: "the-slasher" },
    Killer { name: "The Judgment", slug: "the-judgment" },
    Killer { name: "The Terrifier", slug: "the-terrifier" },
];

/// Slug of the killer that is selected on a fresh install.
pub const DEFAULT_KILLER: &str = KILLERS[0].slug;

/// The killer with this slug.
pub fn killer_by_slug(slug: &str) -> Option<&'static Killer> {
    KILLERS.iter().find(|k| k.slug == slug)
}

/// `true` if `slug` belongs to a known killer.
pub fn is_killer_slug(slug: &str) -> bool {
    killer_by_slug(slug).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_unique_and_url_safe() {
        let mut seen = std::collections::HashSet::new();
        for k in KILLERS {
            assert!(seen.insert(k.slug), "duplicate slug {}", k.slug);
            assert!(k.slug.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'), "{}", k.slug);
            assert!(!k.name.is_empty());
        }
    }

    #[test]
    fn lookup_by_slug() {
        assert_eq!(killer_by_slug("the-nurse").map(|k| k.name), Some("The Nurse"));
        assert_eq!(killer_by_slug("the-onryo").map(|k| k.name), Some("The Onryō"));
        assert!(killer_by_slug("nobody").is_none());
        assert_eq!(DEFAULT_KILLER, "the-trapper");
    }
}
