use std::collections::{HashMap, HashSet, VecDeque};

use crate::data::art;
use crate::data::model::{
    StoreBrowseBy, StoreEvent, StoreFeatured, StoreGameDetails, StoreGuide, StoreListing, StoreMovie, StoreNewsItem,
    StoreReviews, StoreSearch, StoreScreenshot,
};

use super::*;

pub struct State {
    pub(super) view: View,
    pub(super) search: String,
    pub(super) submitted_query: Option<String>,
    pub(super) search_loading: bool,
    pub(super) search_result: Option<StoreSearch>,
    pub(super) search_error: Option<String>,

    pub(super) search_next_start: usize,
    pub(super) search_more_loading: bool,

    pub(super) browse_filter: Option<StoreBrowseBy>,
    pub(super) browse_result: Option<StoreSearch>,
    pub(super) browse_loading: bool,
    pub(super) browse_error: Option<String>,
    pub(super) browse_next_start: usize,
    pub(super) browse_more_loading: bool,

    pub(super) more_like: Vec<StoreListing>,
    pub(super) more_like_loading: bool,
    pub(super) more_like_error: Option<String>,

    pub(super) guides: Vec<StoreGuide>,
    pub(super) guides_loading: bool,
    pub(super) guides_error: Option<String>,
    pub(super) featured: Option<StoreFeatured>,
    pub(super) featured_loading: bool,
    pub(super) featured_error: Option<String>,
    pub(super) wishlist_only: bool,
    pub(super) detail_app: Option<u32>,
    pub(super) detail: Option<StoreGameDetails>,
    pub(super) detail_loading: bool,
    pub(super) detail_error: Option<String>,

    pub(super) media: usize,
    pub(super) news: Vec<StoreNewsItem>,
    pub(super) news_loading: bool,
    pub(super) news_error: Option<String>,
    pub(super) reviews: Option<StoreReviews>,
    pub(super) reviews_loading: bool,
    pub(super) reviews_error: Option<String>,
    pub(super) wishlist: HashSet<u32>,

    pub(super) wishlist_order: Vec<u32>,
    pub(super) wishlist_cards: Vec<StoreListing>,

    pub(super) wishlist_next_start: usize,

    pub(super) wishlist_pending: Option<(usize, usize)>,
    pub(super) wishlist_cards_loading: bool,
    pub(super) wishlist_loaded: bool,
    pub(super) wishlist_loading: bool,
    pub(super) wishlist_error: Option<String>,
    pub(super) wishlist_busy: Option<u32>,

    pub(super) dlc_cards: HashMap<u32, StoreListing>,
    pub(super) claiming: Option<u32>,
    pub(super) images: HashMap<String, String>,
    pub(super) images_requested: HashSet<String>,
    pub(super) image_order: VecDeque<String>,
    pub(super) images_failed: HashSet<String>,
    pub(super) art: art::ArtCache,
    pub(super) activate_open: bool,
    pub(super) activate_key: String,
    pub(super) activate_busy: bool,
    pub(super) activate_feedback: Option<(bool, String)>,
}

impl State {
    pub fn new() -> Self {
        Self {
            view: View::Browse,
            search: String::new(),
            submitted_query: None,
            search_loading: false,
            search_result: None,
            search_error: None,
            search_next_start: 0,
            search_more_loading: false,
            browse_filter: None,
            browse_result: None,
            browse_loading: false,
            browse_error: None,
            browse_next_start: 0,
            browse_more_loading: false,
            more_like: Vec::new(),
            more_like_loading: false,
            more_like_error: None,
            guides: Vec::new(),
            guides_loading: false,
            guides_error: None,
            featured: None,
            featured_loading: false,
            featured_error: None,
            wishlist_only: false,
            detail_app: None,
            detail: None,
            detail_loading: false,
            detail_error: None,
            media: 0,
            news: Vec::new(),
            news_loading: false,
            news_error: None,
            reviews: None,
            reviews_loading: false,
            reviews_error: None,
            wishlist: HashSet::new(),
            wishlist_order: Vec::new(),
            wishlist_cards: Vec::new(),
            wishlist_next_start: 0,
            wishlist_pending: None,
            wishlist_cards_loading: false,
            wishlist_loaded: false,
            wishlist_loading: false,
            wishlist_error: None,
            wishlist_busy: None,
            dlc_cards: HashMap::new(),
            claiming: None,
            images: HashMap::new(),
            images_requested: HashSet::new(),
            image_order: VecDeque::new(),
            images_failed: HashSet::new(),
            art: art::ArtCache::new(),
            activate_open: false,
            activate_key: String::new(),
            activate_busy: false,
            activate_feedback: None,
        }
    }

    pub fn reset_account(&mut self) {
        self.view = View::Browse;
        self.search.clear();
        self.submitted_query = None;
        self.search_loading = false;
        self.search_result = None;
        self.search_error = None;
        self.search_next_start = 0;
        self.search_more_loading = false;
        self.browse_filter = None;
        self.browse_result = None;
        self.browse_loading = false;
        self.browse_error = None;
        self.browse_next_start = 0;
        self.browse_more_loading = false;
        self.more_like.clear();
        self.more_like_loading = false;
        self.more_like_error = None;
        self.guides.clear();
        self.guides_loading = false;
        self.guides_error = None;
        self.wishlist_only = false;
        self.detail_app = None;
        self.detail = None;
        self.detail_loading = false;
        self.detail_error = None;
        self.media = 0;
        self.dlc_cards.clear();
        self.news.clear();
        self.news_loading = false;
        self.news_error = None;
        self.reviews = None;
        self.reviews_loading = false;
        self.reviews_error = None;
        self.wishlist.clear();
        self.wishlist_order.clear();
        self.wishlist_cards.clear();
        self.wishlist_next_start = 0;
        self.wishlist_pending = None;
        self.wishlist_cards_loading = false;
        self.wishlist_loaded = false;
        self.wishlist_loading = false;
        self.wishlist_error = None;
        self.wishlist_busy = None;
        self.claiming = None;
        self.images_failed.clear();
        self.activate_open = false;
        self.activate_key.clear();
        self.activate_busy = false;
        self.activate_feedback = None;
    }

    pub fn is_animating(&self) -> bool {
        self.featured_loading
            || self.search_loading
            || self.search_more_loading
            || self.browse_loading
            || self.browse_more_loading
            || self.detail_loading
            || self.news_loading
            || self.reviews_loading
            || self.wishlist_loading
            || self.wishlist_cards_loading
            || self.more_like_loading
            || self.guides_loading
            || !self.images_requested.is_empty()
            || self.activate_busy
            || self.wishlist_busy.is_some()
            || self.claiming.is_some()
    }

    fn media_count(&self) -> usize {
        self.detail
            .as_ref()
            .map(|detail| {
                detail.movies.len().min(MAX_SCREENSHOTS) + detail.screenshots.len().min(MAX_SCREENSHOTS)
            })
            .unwrap_or(0)
    }

    pub fn media_select(&mut self, index: usize) {
        self.media = index.min(self.media_count().saturating_sub(1));
    }

    fn want_image(&mut self, url: &str, out: &mut Vec<String>) {
        if url.is_empty()
            || self.images.contains_key(url)
            || self.images_requested.contains(url)
            || self.images_failed.contains(url)
        {
            return;
        }
        self.images_requested.insert(url.to_string());
        out.push(url.to_string());
    }

    fn want_listing_images<'b>(&mut self, listings: impl IntoIterator<Item = &'b StoreListing>, out: &mut Vec<String>) {
        for listing in listings {
            self.want_image(&listing.image_url, out);
        }
    }

    fn view_image_urls(&self) -> Vec<String> {
        let mut urls: Vec<String> = Vec::new();
        if self.view == View::Detail {
            if let Some(detail) = &self.detail {
                if self.detail_app == Some(detail.app_id) {

                    urls.push(detail.header_image.clone());
                    let movies: Vec<&StoreMovie> = detail.movies.iter().take(MAX_SCREENSHOTS).collect();
                    urls.extend(movies.iter().map(|movie| movie.thumbnail.clone()));
                    let shots: Vec<&StoreScreenshot> = detail.screenshots.iter().take(MAX_SCREENSHOTS).collect();
                    urls.extend(shots.iter().map(|shot| shot.thumbnail.clone()));
                    if self.media >= movies.len() {
                        if let Some(shot) = shots.get(self.media - movies.len()) {
                            urls.push(shot.full.clone());
                        }
                    }
                }
            }
            urls.extend(self.more_like.iter().map(|listing| listing.image_url.clone()));
            urls.extend(self.guides.iter().map(|guide| guide.image_url.clone()));
            return urls;
        }
        if self.browse_filter.is_some() {
            if let Some(result) = &self.browse_result {
                urls.extend(result.items.iter().map(|listing| listing.image_url.clone()));
            }
            return urls;
        }
        if self.submitted_query.is_some() {
            if let Some(search) = &self.search_result {
                urls.extend(search.items.iter().map(|listing| listing.image_url.clone()));
            }
        } else if self.wishlist_only {
            urls.extend(self.wishlist_cards.iter().map(|listing| listing.image_url.clone()));
        } else if let Some(featured) = &self.featured {
            for category in [&featured.specials, &featured.top_sellers, &featured.new_releases, &featured.coming_soon] {
                urls.extend(category.iter().map(|listing| listing.image_url.clone()));
            }
        }
        urls
    }

    pub fn sync_images(&mut self) -> Vec<String> {
        let urls = self.view_image_urls();
        let needed: HashSet<String> = urls.iter().filter(|url| !url.is_empty()).map(|url| url.to_string()).collect();
        self.images_failed.retain(|url| needed.contains(url));

        while self.images.len() > MAX_STORE_IMAGES {
            let Some(url) = self.image_order.iter().find(|url| !needed.contains(*url)).cloned() else {
                break;
            };
            self.image_order.retain(|queued| queued != &url);
            if let Some(path) = self.images.remove(&url) {
                self.art.forget(&path);
            }
        }
        let mut out = Vec::new();
        for url in &urls {
            self.want_image(url, &mut out);
        }
        out
    }

    pub fn reset_image_cache(&mut self) {
        for path in self.images.values() {
            self.art.forget(path);
        }
        self.images.clear();
        self.images_requested.clear();
        self.image_order.clear();
        self.images_failed.clear();
    }

    pub fn on_event(&mut self, event: StoreEvent) -> Applied {
        let mut images = Vec::new();
        let mut snackbar = None;
        match event {
            StoreEvent::Featured(result) => {
                self.featured_loading = false;
                match result {
                    Ok(featured) => {
                        self.want_listing_images(&featured.specials, &mut images);
                        self.want_listing_images(&featured.top_sellers, &mut images);
                        self.want_listing_images(&featured.new_releases, &mut images);
                        self.want_listing_images(&featured.coming_soon, &mut images);
                        self.featured = Some(featured);
                        self.featured_error = None;
                    }
                    Err(error) => self.featured_error = Some(error),
                }
            }
            StoreEvent::Search { query, start, result } => {
                if self.submitted_query.as_deref() != Some(query.as_str()) {
                    return Applied { image_urls: Vec::new(), snackbar: None };
                }
                if start == 0 {
                    self.search_loading = false;
                    self.search_more_loading = false;
                    match result {
                        Ok(search) => {
                            self.want_listing_images(search.items.iter(), &mut images);
                            self.search_next_start = search.next_start;
                            self.search_result = Some(search);
                            self.search_error = None;
                        }
                        Err(error) => self.search_error = Some(error),
                    }
                } else {
                    self.search_more_loading = false;
                    match result {
                        Ok(page) => {
                            let Some(current) = self.search_result.as_mut() else {
                                return Applied { image_urls: Vec::new(), snackbar: None };
                            };
                            let mut fresh: Vec<StoreListing> = Vec::new();
                            for item in page.items {
                                if !current.items.iter().any(|existing| existing.app_id == item.app_id) {
                                    fresh.push(item);
                                }
                            }
                            current.total = current.total.max(page.total);
                            current.items.extend(fresh.iter().cloned());
                            let next_start = page.next_start.max(start).min(current.total as usize);
                            self.search_next_start = next_start;
                            self.want_listing_images(fresh.iter(), &mut images);
                        }
                        Err(_) => snackbar = Some("Could not load more search results. Try again.".to_string()),
                    }
                }
            }
            StoreEvent::Browse { filter, start, result } => {
                if self.browse_filter.as_ref() != Some(&filter) {
                    return Applied { image_urls: Vec::new(), snackbar: None };
                }
                if start == 0 {
                    self.browse_loading = false;
                    self.browse_more_loading = false;
                    match result {
                        Ok(page) => {
                            self.want_listing_images(page.items.iter(), &mut images);
                            self.browse_next_start = page.next_start;
                            self.browse_result = Some(page);
                            self.browse_error = None;
                        }
                        Err(error) => self.browse_error = Some(error),
                    }
                } else {
                    self.browse_more_loading = false;
                    match result {
                        Ok(page) => {
                            let Some(current) = self.browse_result.as_mut() else {
                                return Applied { image_urls: Vec::new(), snackbar: None };
                            };
                            let mut fresh: Vec<StoreListing> = Vec::new();
                            for item in page.items {
                                if !current.items.iter().any(|existing| existing.app_id == item.app_id) {
                                    fresh.push(item);
                                }
                            }
                            current.total = current.total.max(page.total);
                            current.items.extend(fresh.iter().cloned());
                            self.browse_next_start = page.next_start.max(start).min(current.total as usize);
                            self.want_listing_images(fresh.iter(), &mut images);
                        }
                        Err(_) => snackbar = Some("Could not load more games. Try again.".to_string()),
                    }
                }
            }
            StoreEvent::MoreLike { app_id, result } => {
                if self.detail_app == Some(app_id) {
                    self.more_like_loading = false;
                    match result {
                        Ok(list) => {
                            self.want_listing_images(list.iter(), &mut images);
                            self.more_like = list;
                            self.more_like_error = None;
                        }
                        Err(error) => self.more_like_error = Some(error),
                    }
                }
            }
            StoreEvent::Guides { app_id, result } => {
                if self.detail_app == Some(app_id) {
                    self.guides_loading = false;
                    match result {
                        Ok(list) => {
                            for guide in &list {
                                self.want_image(&guide.image_url, &mut images);
                            }
                            self.guides = list;
                            self.guides_error = None;
                        }
                        Err(error) => self.guides_error = Some(error),
                    }
                }
            }
            StoreEvent::Details { app_id, result } => {
                if self.detail_app != Some(app_id) {
                    return Applied { image_urls: Vec::new(), snackbar: None };
                }
                self.detail_loading = false;
                match *result {
                    Ok(details) => {
                        self.media = 0;
                        self.want_image(&details.header_image, &mut images);
                        for movie in details.movies.iter().take(MAX_SCREENSHOTS) {
                            self.want_image(&movie.thumbnail, &mut images);
                        }
                        for shot in details.screenshots.iter().take(MAX_SCREENSHOTS) {
                            self.want_image(&shot.thumbnail, &mut images);
                        }

                        if details.movies.is_empty() {
                            if let Some(first) = details.screenshots.first() {
                                self.want_image(&first.full, &mut images);
                            }
                        }
                        self.detail = Some(details);
                        self.detail_error = None;
                    }
                    Err(error) => self.detail_error = Some(error),
                }
            }
            StoreEvent::News { app_id, result } => {
                if self.detail_app != Some(app_id) {
                    return Applied { image_urls: Vec::new(), snackbar: None };
                }
                self.news_loading = false;
                match result {
                    Ok(news) => {
                        self.news = news;
                        self.news_error = None;
                    }
                    Err(error) => self.news_error = Some(error),
                }
            }
            StoreEvent::Reviews { app_id, result } => {
                if self.detail_app != Some(app_id) {
                    return Applied { image_urls: Vec::new(), snackbar: None };
                }
                self.reviews_loading = false;
                match result {
                    Ok(reviews) => {
                        self.reviews = Some(reviews);
                        self.reviews_error = None;
                    }
                    Err(error) => self.reviews_error = Some(error),
                }
            }
            StoreEvent::Image { url, path } => {
                self.images_requested.remove(&url);
                if let Some(path) = path {
                    if !self.images.contains_key(&url) {
                        self.image_order.push_back(url.clone());
                    }
                    self.images.insert(url, path);
                } else {

                    self.images_failed.insert(url);
                }
            }
            StoreEvent::Wishlist(wishlist) => {
                self.wishlist = wishlist.app_ids.iter().copied().collect();
                self.wishlist_order = wishlist.app_ids;
                let len = self.wishlist_order.len();
                let first_page = WISHLIST_PAGE.min(len);
                self.wishlist_next_start = if wishlist.cards.is_empty() {
                    first_page
                } else {
                    wishlist.cards.len().max(first_page).min(len)
                };

                self.wishlist_pending = None;
                self.wishlist_cards_loading = len > 0 && wishlist.cards.is_empty();
                self.want_listing_images(wishlist.cards.iter(), &mut images);
                self.wishlist_cards = wishlist.cards;
                self.wishlist_loading = false;
                self.wishlist_busy = None;
                match wishlist.error {
                    Some(error) => {
                        self.wishlist_error = Some(error.clone());
                        snackbar = Some(error);
                    }
                    None => {
                        self.wishlist_loaded = true;
                        self.wishlist_error = None;
                    }
                }
            }
            StoreEvent::Listings { result } => {

                match result {
                    Ok(cards) => {
                        let wishlist_response = (self.wishlist_pending.is_some() || self.wishlist_cards_loading)
                            && (cards.is_empty() || cards.iter().any(|card| self.wishlist.contains(&card.app_id)));
                        let dlc_ids: Vec<u32> = self.detail.as_ref().map(|detail| detail.dlc.clone()).unwrap_or_default();
                        for card in cards {
                            if self.wishlist.contains(&card.app_id) {
                                if !self.wishlist_cards.iter().any(|existing| existing.app_id == card.app_id) {
                                    self.want_image(&card.image_url, &mut images);
                                    self.wishlist_cards.push(card);
                                }
                            } else if dlc_ids.contains(&card.app_id) {

                                self.dlc_cards.insert(card.app_id, card);
                            }
                        }
                        if wishlist_response {
                            if let Some((_, end)) = self.wishlist_pending.take() {
                                self.wishlist_next_start = end.min(self.wishlist_order.len());
                            }
                            self.wishlist_cards_loading = false;
                        }
                    }
                    Err(_) => {
                        if let Some((start, _)) = self.wishlist_pending.take() {

                            self.wishlist_next_start = start;
                            self.wishlist_cards_loading = false;
                            snackbar = Some("Could not load more wishlist games. Try again.".to_string());
                        } else if self.wishlist_cards_loading {

                            self.wishlist_cards_loading = false;
                            snackbar = Some("Could not load the wishlist games. Try again.".to_string());
                        }
                    }
                }
            }
            StoreEvent::WishlistFailed { app_id, message } => {
                match app_id {
                    Some(id) => {
                        if self.wishlist_busy == Some(id) {
                            self.wishlist_busy = None;
                        }
                    }
                    None => {
                        self.wishlist_loading = false;
                        self.wishlist_error = Some(message.clone());
                    }
                }
                snackbar = Some(message);
            }
            StoreEvent::FreeLicense { app_id, granted, failed } => {
                if self.claiming == Some(app_id) {
                    self.claiming = None;
                }
                snackbar = Some(match (failed, granted) {
                    (Some(error), _) => error,
                    (None, true) => "Added to your Library.".to_string(),
                    (None, false) => "Steam did not add this game.".to_string(),
                });
            }
            StoreEvent::RegisterKey { success, message } => {
                self.activate_busy = false;
                self.activate_feedback = Some((success, message.clone()));
                if success {
                    self.activate_key.clear();
                }
                snackbar = Some(message);
            }
        }
        images.extend(self.sync_images());
        Applied { image_urls: images, snackbar }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use steam_backend::Command;

    fn listing(app_id: u32) -> StoreListing {
        StoreListing {
            app_id,
            name: format!("Game {app_id}"),
            image_url: format!("https://cdn.example/{app_id}.jpg"),
            price: None,
        }
    }

    fn state_with_wishlist() -> State {
        let mut state = State::new();
        state.wishlist = (1..=30).collect();
        state.wishlist_order = (1..=30).collect();
        state.wishlist_loaded = true;
        state
    }

    #[test]
    fn open_wishlist_clears_the_browse_filter() {
        let mut state = State::new();
        state.select_browse_filter(StoreBrowseBy::tag(113, "Free to Play"));
        let _ = state.open_wishlist();
        assert!(state.wishlist_only);
        assert!(state.browse_filter.is_none());
        assert!(state.browse_result.is_none());
        assert!(!state.browse_loading);
        assert!(!state.browse_more_loading);
    }

    #[test]
    fn a_search_clears_the_browse_filter() {
        let mut state = State::new();
        state.select_browse_filter(StoreBrowseBy::genre("Strategy"));
        state.search_changed("portal".to_string());
        assert!(state.begin_search().is_some());
        assert!(state.browse_filter.is_none());
        assert!(!state.browse_loading);
    }

    #[test]
    fn a_failed_wishlist_page_is_retried_from_the_same_start() {
        let mut state = state_with_wishlist();
        let command = state.show_more_wishlist().expect("first page");
        assert!(matches!(command, Command::StoreWishlistMore { app_ids } if app_ids.len() == WISHLIST_PAGE));
        assert_eq!(state.wishlist_next_start, 0);
        assert_eq!(state.wishlist_pending, Some((0, WISHLIST_PAGE)));
        assert!(state.wishlist_cards_loading);

        let applied = state.on_event(StoreEvent::Listings {
            result: Err("Steam did not answer".to_string()),
        });
        assert!(applied.snackbar.is_some());
        assert_eq!(state.wishlist_next_start, 0);
        assert!(state.wishlist_pending.is_none());
        assert!(!state.wishlist_cards_loading);

        let again = state.show_more_wishlist().expect("retry");
        assert!(matches!(again, Command::StoreWishlistMore { app_ids } if app_ids.first() == Some(&1)));
    }

    #[test]
    fn a_wishlist_page_advances_only_when_its_cards_arrive() {
        let mut state = state_with_wishlist();
        let _ = state.show_more_wishlist();

        let _ = state.on_event(StoreEvent::Listings {
            result: Ok(vec![listing(900)]),
        });
        assert!(state.wishlist_cards_loading);
        assert_eq!(state.wishlist_next_start, 0);

        let _ = state.on_event(StoreEvent::Listings {
            result: Ok(vec![listing(1), listing(2)]),
        });
        assert_eq!(state.wishlist_next_start, WISHLIST_PAGE);
        assert!(!state.wishlist_cards_loading);
        assert_eq!(state.wishlist_cards.len(), 2);
    }

    #[test]
    fn the_first_page_of_wishlist_cards_stops_the_spinner_even_after_an_error() {
        let mut state = State::new();
        let _ = state.on_event(StoreEvent::Wishlist(steam_backend::StoreWishlist {
            app_ids: vec![1, 2],
            cards: Vec::new(),
            error: None,
        }));
        assert!(state.wishlist_cards_loading);
        let _ = state.on_event(StoreEvent::Listings {
            result: Err("timeout".to_string()),
        });
        assert!(!state.wishlist_cards_loading);

        let mut state = State::new();
        let _ = state.on_event(StoreEvent::Wishlist(steam_backend::StoreWishlist {
            app_ids: vec![1, 2],
            cards: Vec::new(),
            error: None,
        }));
        let _ = state.on_event(StoreEvent::Listings {
            result: Ok(vec![listing(1), listing(2)]),
        });
        assert!(!state.wishlist_cards_loading);
        assert_eq!(state.wishlist_cards.len(), 2);
    }

    #[test]
    fn is_animating_covers_the_detail_section_spinners() {
        let mut state = State::new();
        assert!(!state.is_animating());
        state.more_like_loading = true;
        assert!(state.is_animating());
        state.more_like_loading = false;
        state.guides_loading = true;
        assert!(state.is_animating());
        state.guides_loading = false;
        state.images_requested.insert("https://cdn.example/a.jpg".to_string());
        assert!(state.is_animating());
    }

    #[test]
    fn retry_detail_retries_the_failed_sections_only() {
        let mut state = State::new();
        state.detail_app = Some(10);
        state.detail_loading = false;
        state.news_loading = false;
        state.reviews_loading = false;
        state.more_like_error = Some("failed".to_string());
        state.guides_error = Some("failed".to_string());
        let commands = state.retry_detail();
        assert!(commands.iter().any(|c| matches!(c, Command::StoreDetails { app_id: 10 })));
        assert!(commands.iter().any(|c| matches!(c, Command::StoreNews { app_id: 10 })));
        assert!(commands.iter().any(|c| matches!(c, Command::StoreReviews { app_id: 10 })));
        assert!(commands.iter().any(|c| matches!(c, Command::StoreMoreLike { app_id: 10 })));
        assert!(commands.iter().any(|c| matches!(c, Command::StoreGuides { app_id: 10 })));
        assert!(state.more_like_loading && state.guides_loading);

        state.more_like_loading = false;
        state.guides_loading = false;
        let commands = state.retry_detail();
        assert_eq!(commands.len(), 3);
        assert!(!commands.iter().any(|c| matches!(c, Command::StoreMoreLike { .. } | Command::StoreGuides { .. })));
    }
}
