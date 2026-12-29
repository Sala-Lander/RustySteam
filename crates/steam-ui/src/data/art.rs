use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};

use iced::widget::image;
use steam_backend::Game;

const DEFAULT_LIMIT: usize = 512;

#[derive(Debug)]
pub struct ArtCache {
    files: RefCell<HashMap<String, image::Handle>>,
    order: RefCell<VecDeque<String>>,
    limit: usize,
}

impl Default for ArtCache {
    fn default() -> Self {
        Self::with_limit(DEFAULT_LIMIT)
    }
}

impl ArtCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_limit(limit: usize) -> Self {
        Self {
            files: RefCell::new(HashMap::new()),
            order: RefCell::new(VecDeque::new()),
            limit: limit.max(1),
        }
    }

    pub fn file(&self, path: &str) -> image::Handle {
        if let Some(handle) = self.files.borrow().get(path) {
            return handle.clone();
        }
        let handle = image::Handle::from_path(path);
        let mut files = self.files.borrow_mut();
        let mut order = self.order.borrow_mut();
        if !files.contains_key(path) {
            files.insert(path.to_string(), handle.clone());
            order.push_back(path.to_string());
            while files.len() > self.limit {
                let Some(oldest) = order.pop_front() else {
                    break;
                };
                if oldest == path {
                    order.push_back(oldest);
                    continue;
                }
                files.remove(&oldest);
            }
        }
        handle
    }

    pub fn forget(&self, path: &str) {
        self.files.borrow_mut().remove(path);
        self.order.borrow_mut().retain(|queued| queued != path);
    }

    pub fn clear(&self) {
        self.files.borrow_mut().clear();
        self.order.borrow_mut().clear();
    }

    pub fn cover(&self, game: &Game) -> Option<image::Handle> {
        game.cover_path.as_deref().map(|path| self.file(path))
    }

    pub fn hero(&self, game: &Game) -> Option<image::Handle> {
        game.hero_path.as_deref().map(|path| self.file(path))
    }
}

pub fn login_collage() -> image::Handle {
    use std::sync::OnceLock;

    static COLLAGE: OnceLock<image::Handle> = OnceLock::new();
    COLLAGE
        .get_or_init(|| image::Handle::from_bytes(include_bytes!("../../assets/login-collage.jpg").as_slice()))
        .clone()
}
