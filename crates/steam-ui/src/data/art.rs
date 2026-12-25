//! Game artwork.
//!
//! Real games get their cover and hero art from `steam-backend`: the
//! backend downloads them from Steam's CDN into a local cache and puts the
//! file paths in [`Game::cover_path`] / [`Game::hero_path`]. While the
//! download is still running (or failed) the UI shows a plain placeholder.
//! There is no bundled demo art.

use std::cell::RefCell;
use std::collections::HashMap;

use iced::widget::image;
use steam_backend::Game;

/// Cached handles for real art files, keyed by path. iced keeps its own
/// image cache keyed by the handle id, so the same handle must be reused on
/// every frame; making a fresh handle each frame would never hit the decoded
/// texture.
#[derive(Debug, Default)]
pub struct ArtCache {
    files: RefCell<HashMap<String, image::Handle>>,
}

impl ArtCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Cached handle for any local image file (achievement icons too).
    pub fn file(&self, path: &str) -> image::Handle {
        if let Some(handle) = self.files.borrow().get(path) {
            return handle.clone();
        }
        let handle = image::Handle::from_path(path);
        self.files.borrow_mut().insert(path.to_string(), handle.clone());
        handle
    }

    /// Drop the cached handle for a file that is no longer shown.
    pub fn forget(&self, path: &str) {
        self.files.borrow_mut().remove(path);
    }

    /// Cover art for a game, when the backend downloaded it.
    pub fn cover(&self, game: &Game) -> Option<image::Handle> {
        game.cover_path.as_deref().map(|path| self.file(path))
    }

    /// Hero art for a game, when the backend downloaded it.
    pub fn hero(&self, game: &Game) -> Option<image::Handle> {
        game.hero_path.as_deref().map(|path| self.file(path))
    }
}

/// The login backdrop: a collage of many game covers cut into slanted
/// parallelograms, pre-rendered and embedded.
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
