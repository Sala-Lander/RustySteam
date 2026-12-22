//! Game artwork embedded straight into the binary via `include_bytes!` so
//! the UI never depends on files existing next to the executable at run
//! time.
//!
//! These six JPEGs (public Steam store/library art for six real, publicly
//! listed AppIDs) are the same assets used by the design reference (a
//! Material 3 HTML/CSS mock-up the user supplied to pin down this phase's
//! look). They belong to the demo games the backend serves until the real
//! library lands; a later phase fetching real header art live from Steam's
//! CDN replaces this lookup, the same seam `steam-backend` documents for
//! every other piece of demo data.

use iced::widget::image;
use steam_backend::AppId;

/// One game's two pieces of art: a portrait "cover" for list
/// rows/thumbnails, and a wide "hero" for the library detail panel's
/// banner.
#[derive(Debug, Clone)]
pub struct GameArt {
    pub cover: image::Handle,
    pub hero: image::Handle,
}

// `GameArt` compares equal to every other one: the art never changes at
// runtime once a game is constructed, so two games that otherwise match
// are the "same" game regardless of which `image::Handle` instance happens
// to be holding their bytes.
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

/// The art for a game, if this build bundles any: the six demo games have
/// their own cover and hero, anything else gets the UI's plain placeholder.
pub fn for_app(app_id: AppId) -> Option<GameArt> {
    match app_id.0 {
        1289310 => Some(helltaker()),
        504230 => Some(celeste()),
        1145360 => Some(hades()),
        367520 => Some(hollow_knight()),
        413150 => Some(stardew_valley()),
        391540 => Some(undertale()),
        _ => None,
    }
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
