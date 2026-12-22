//! Real game artwork for the mock library, embedded straight into the
//! binary via `include_bytes!` so the UI never depends on files existing
//! next to the executable at runtime.
//!
//! These six JPEGs (public Steam store/library art for six real, publicly
//! listed AppIDs) are the same assets used by the design reference (a
//! Material 3 HTML/CSS mock-up the user supplied to pin down this phase's
//! look) - using the exact same images keeps the native UI a faithful
//! match rather than an approximation with different art. A later phase
//! fetching real header art live from Steam's CDN (exactly what the
//! official client does) is what eventually replaces this module, the
//! same seam `data::mock` already documents for every other field.

use iced::widget::image;

/// One game's two pieces of mock art: a portrait "cover" for list
/// rows/thumbnails, and a wide "hero" for the library detail panel's
/// banner.
#[derive(Debug, Clone)]
pub struct GameArt {
    pub cover: image::Handle,
    pub hero: image::Handle,
}

// `Game` derives `PartialEq` for its tests/update-diffing, but this mock
// phase's art never changes at runtime once a `Game` is constructed - so
// rather than lean on `image::Handle`'s own (id-based) equality, every
// `GameArt` simply compares equal to every other, the same way two
// `Game`s that otherwise match are the "same" game regardless of which
// `image::Handle` instance happens to be holding their bytes.
impl PartialEq for GameArt {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

macro_rules! art {
    ($cover:literal, $hero:literal) => {
        GameArt {
            cover: image::Handle::from_bytes(include_bytes!($cover).as_slice()),
            hero: image::Handle::from_bytes(include_bytes!($hero).as_slice()),
        }
    };
}

pub fn hollow_knight() -> GameArt {
    art!("../../assets/art/hollowknight-cover.jpg", "../../assets/art/hollowknight-hero.jpg")
}

pub fn hades() -> GameArt {
    art!("../../assets/art/hades-cover.jpg", "../../assets/art/hades-hero.jpg")
}

pub fn celeste() -> GameArt {
    art!("../../assets/art/celeste-cover.jpg", "../../assets/art/celeste-hero.jpg")
}

pub fn stardew_valley() -> GameArt {
    art!("../../assets/art/stardew-cover.jpg", "../../assets/art/stardew-hero.jpg")
}

pub fn undertale() -> GameArt {
    art!("../../assets/art/undertale-cover.jpg", "../../assets/art/undertale-hero.jpg")
}

pub fn helltaker() -> GameArt {
    art!("../../assets/art/helltaker-cover.jpg", "../../assets/art/helltaker-hero.jpg")
}

/// The login backdrop: a collage of many game covers cut into slanted
/// parallelograms, pre-rendered and embedded like the other art.
pub fn login_collage() -> image::Handle {
    use std::sync::OnceLock;
    // Keep one handle for the whole run: iced's image cache is keyed by the
    // handle id, and a fresh id every frame would never hit the decoded
    // texture (the image would stay invisible).
    static COLLAGE: OnceLock<image::Handle> = OnceLock::new();
    COLLAGE
        .get_or_init(|| image::Handle::from_bytes(include_bytes!("../../assets/login-collage.jpg").as_slice()))
        .clone()
}
