//! Game artwork.
//!
//! Real games get their cover and hero art from `steam-backend`: the
//! backend downloads them from Steam's CDN into a local cache and puts the
//! file paths in [`Game::cover_path`] / [`Game::hero_path`]. When the
//! download is still running (or failed) the UI falls back to the bundled
//! art below (`for_app`) and then to the plain placeholder.
//!
//! The six bundled artworks (public Steam store/library art for six real,
//! publicly listed AppIDs) are the same assets used by the design
//! reference. They are embedded with `include_bytes!` so the binary never
//! depends on files next to the executable.

use std::cell::RefCell;
use std::collections::HashMap;

use iced::widget::image;
use steam_backend::{AppId, Game};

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

/// The bundled art for a game, if this build has any: six games have their
/// own cover and hero, anything else has none.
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

/// Cached handles for real art files, keyed by "path|cover/hero". iced keeps
/// its own image cache keyed by the handle id, so the same handle must be
/// reused on every frame; making a fresh handle each frame would never hit
/// the decoded texture.
#[derive(Debug, Default)]
pub struct ArtCache {
    files: RefCell<HashMap<String, image::Handle>>,
    bundled: RefCell<HashMap<u32, Option<GameArt>>>,
}

impl ArtCache {
    pub fn new() -> Self {
        Self::default()
    }

    fn file(&self, path: &str) -> image::Handle {
        if let Some(handle) = self.files.borrow().get(path) {
            return handle.clone();
        }
        let handle = image::Handle::from_path(path);
        self.files.borrow_mut().insert(path.to_string(), handle.clone());
        handle
    }

    fn bundled(&self, app_id: AppId) -> Option<GameArt> {
        if let Some(found) = self.bundled.borrow().get(&app_id.0) {
            return found.clone();
        }
        let found = for_app(app_id);
        self.bundled.borrow_mut().insert(app_id.0, found.clone());
        found
    }

    /// Cover art for a game: the downloaded cover, else the bundled cover.
    pub fn cover(&self, game: &Game) -> Option<image::Handle> {
        if let Some(path) = game.cover_path.as_deref() {
            return Some(self.file(path));
        }
        self.bundled(game.app_id).map(|art| art.cover)
    }

    /// Hero art for a game: the downloaded hero, else the bundled hero.
    pub fn hero(&self, game: &Game) -> Option<image::Handle> {
        if let Some(path) = game.hero_path.as_deref() {
            return Some(self.file(path));
        }
        self.bundled(game.app_id).map(|art| art.hero)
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
