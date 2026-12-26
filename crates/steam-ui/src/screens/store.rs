//! Native Steam Store screen: browse the featured categories, search the
//! Store, open a game page with news and reviews, manage the wishlist, claim
//! free games and activate product keys. Everything is drawn with the same
//! dark Material cards, chips and buttons as the rest of the app; data comes
//! from the backend over the bridge and images from the local image cache.

use std::collections::{HashMap, HashSet, VecDeque};

use iced::widget::{column, container, grid, image, mouse_area, responsive, row, scrollable, stack, text, text_input};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Length, Theme};

use steam_backend::Command;

use crate::data::art;
use crate::data::model::{
    AppId, StoreBrowseBy, StoreEvent, StoreFeatured, StoreGameDetails, StoreGuide, StoreListing, StoreMovie, StoreNewsItem,
    StorePrice, StoreReview, StoreReviewSummary, StoreReviews, StoreSearch, StoreScreenshot, STORE_CATEGORIES, STORE_GENRES,
    STORE_TAGS,
};
use crate::icons::{self, icon};
use crate::screens::library;
use crate::theme::{self, Tokens};
use crate::widgets::flow::FlowRow;
use crate::widgets::m3button::AnimatedButton;
use crate::widgets::spinner::Spinner;

const MAX_SCREENSHOTS: usize = 10;
/// How many wishlist games one extra page loads.
const WISHLIST_PAGE: usize = 24;
/// How many loaded images the Store screen keeps at once. Older images that
/// the current view does not show are dropped first; they load again from the
/// disk cache when the user goes back to them.
const MAX_STORE_IMAGES: usize = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Browse,
    Detail,
}

/// What the Store screen wants the app to do after a message or an event.
pub struct Applied {
    /// Image URLs the backend still has to download into the cache.
    pub image_urls: Vec<String>,
    /// Text for the snackbar, if any.
    pub snackbar: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    SearchChanged(String),
    SearchSubmit,
    SearchShowMore,
    SearchClear,
    OpenBrowse,
    OpenWishlist,
    OpenGame(u32),
    /// Browse by a genre, tag or category.
    BrowseFilter(StoreBrowseBy),
    /// Load the next page of the browse list.
    BrowseShowMore,
    /// Try the browse list again after an error.
    BrowseRetry,
    Back,
    WishlistToggle(u32),
    /// Load the next page of wishlist games with cards.
    WishlistShowMore,
    ClaimFree(u32),
    BuyOnSteam(u32),
    OpenUrl(String),
    ActivateOpen,
    ActivateClose,
    ActivateInput(String),
    ActivateSubmit,
    RetryFeatured,
    RetryDetail,
    RetryWishlist,
    /// Show the trailer or screenshot at this index.
    MediaSelect(usize),
}

pub fn page_url(app_id: u32) -> String {
    format!("https://store.steampowered.com/app/{app_id}/")
}

pub struct State {
    view: View,
    search: String,
    submitted_query: Option<String>,
    search_loading: bool,
    search_result: Option<StoreSearch>,
    search_error: Option<String>,
    /// Start index of the next page of search results.
    search_next_start: usize,
    search_more_loading: bool,
    /// Browse list (genre, tag or category) shown instead of the home page.
    browse_filter: Option<StoreBrowseBy>,
    browse_result: Option<StoreSearch>,
    browse_loading: bool,
    browse_error: Option<String>,
    browse_next_start: usize,
    browse_more_loading: bool,
    /// "More like this" games of the open game page.
    more_like: Vec<StoreListing>,
    more_like_loading: bool,
    more_like_error: Option<String>,
    /// Steam Community guides of the open game page.
    guides: Vec<StoreGuide>,
    guides_loading: bool,
    guides_error: Option<String>,
    featured: Option<StoreFeatured>,
    featured_loading: bool,
    featured_error: Option<String>,
    wishlist_only: bool,
    detail_app: Option<u32>,
    detail: Option<StoreGameDetails>,
    detail_loading: bool,
    detail_error: Option<String>,
    /// Index in the media bar of the game page: trailers first, then screenshots.
    media: usize,
    news: Vec<StoreNewsItem>,
    news_loading: bool,
    news_error: Option<String>,
    reviews: Option<StoreReviews>,
    reviews_loading: bool,
    reviews_error: Option<String>,
    wishlist: HashSet<u32>,
    /// The wishlist ids in Steam's order.
    wishlist_order: Vec<u32>,
    wishlist_cards: Vec<StoreListing>,
    /// Index in `wishlist_order` where the next page starts.
    wishlist_next_start: usize,
    wishlist_cards_loading: bool,
    wishlist_loaded: bool,
    wishlist_loading: bool,
    wishlist_error: Option<String>,
    wishlist_busy: Option<u32>,
    /// DLC cards (name, price) of the game page that is open.
    dlc_cards: HashMap<u32, StoreListing>,
    claiming: Option<u32>,
    images: HashMap<String, String>,
    images_requested: HashSet<String>,
    image_order: VecDeque<String>,
    images_failed: HashSet<String>,
    art: art::ArtCache,
    activate_open: bool,
    activate_key: String,
    activate_busy: bool,
    activate_feedback: Option<(bool, String)>,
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

    /// Clear everything that belongs to the signed-in account.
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

    /// True while something on the Store screen still loads or animates.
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
            || self.activate_busy
            || self.wishlist_busy.is_some()
            || self.claiming.is_some()
    }

    /// Load the Store home and the wishlist the first time the tab opens.
    pub fn ensure_loaded(&mut self) -> Vec<Command> {
        let mut commands = Vec::new();
        if self.featured.is_none() && !self.featured_loading && self.featured_error.is_none() {
            self.featured_loading = true;
            commands.push(Command::StoreFeatured);
        }
        if !self.wishlist_loaded && !self.wishlist_loading {
            self.wishlist_loading = true;
            commands.push(Command::StoreWishlistLoad);
        }
        commands
    }

    pub fn search_changed(&mut self, value: String) {
        self.search = value;
    }

    pub fn clear_search(&mut self) {
        self.search.clear();
        self.submitted_query = None;
        self.search_result = None;
        self.search_error = None;
        self.search_next_start = 0;
        self.search_more_loading = false;
        self.search_loading = false;
        self.browse_filter = None;
        self.browse_result = None;
        self.browse_error = None;
        self.browse_loading = false;
        self.view = View::Browse;
    }

    pub fn begin_search(&mut self) -> Option<Command> {
        let query = self.search.trim().to_string();
        if query.is_empty() {
            self.clear_search();
            return None;
        }
        self.submitted_query = Some(query.clone());
        self.search_loading = true;
        self.search_error = None;
        self.search_result = None;
        self.search_next_start = 0;
        self.search_more_loading = false;
        self.wishlist_only = false;
        self.view = View::Browse;
        Some(Command::StoreSearch { query })
    }

    /// Ask for the next page of search results.
    pub fn show_more_search(&mut self) -> Option<Command> {
        let query = self.submitted_query.clone()?;
        if self.search_loading || self.search_more_loading {
            return None;
        }
        let result = self.search_result.as_ref()?;
        if self.search_next_start >= result.total as usize {
            return None;
        }
        let start = self.search_next_start;
        self.search_more_loading = true;
        Some(Command::StoreSearchMore { query, start })
    }

    pub fn open_browse(&mut self) {
        self.view = View::Browse;
        self.wishlist_only = false;
        self.submitted_query = None;
        self.browse_filter = None;
        self.browse_result = None;
        self.browse_error = None;
        self.browse_loading = false;
        self.browse_more_loading = false;
    }

    /// Show the Store list of one genre, tag or category.
    pub fn select_browse_filter(&mut self, filter: StoreBrowseBy) -> Option<Command> {
        self.view = View::Browse;
        self.wishlist_only = false;
        self.submitted_query = None;
        self.search.clear();
        self.browse_filter = Some(filter.clone());
        self.browse_result = None;
        self.browse_error = None;
        self.browse_loading = true;
        self.browse_next_start = 0;
        self.browse_more_loading = false;
        Some(Command::StoreBrowse { filter, start: 0 })
    }

    pub fn show_more_browse(&mut self) -> Option<Command> {
        let filter = self.browse_filter.clone()?;
        if self.browse_loading || self.browse_more_loading {
            return None;
        }
        let result = self.browse_result.as_ref()?;
        if self.browse_next_start >= result.total as usize {
            return None;
        }
        let start = self.browse_next_start;
        self.browse_more_loading = true;
        Some(Command::StoreBrowse { filter, start })
    }

    pub fn retry_browse(&mut self) -> Option<Command> {
        let filter = self.browse_filter.clone()?;
        self.browse_loading = true;
        self.browse_error = None;
        self.browse_result = None;
        self.browse_next_start = 0;
        Some(Command::StoreBrowse { filter, start: 0 })
    }

    pub fn open_wishlist(&mut self) -> Vec<Command> {
        self.view = View::Browse;
        self.wishlist_only = true;
        self.submitted_query = None;
        let mut commands = Vec::new();
        if !self.wishlist_loaded && !self.wishlist_loading {
            self.wishlist_loading = true;
            self.wishlist_error = None;
            commands.push(Command::StoreWishlistLoad);
        }
        commands
    }

    pub fn open_game(&mut self, app_id: u32) -> Vec<Command> {
        self.view = View::Detail;
        self.detail_app = Some(app_id);
        self.detail = None;
        self.detail_loading = true;
        self.detail_error = None;
        self.media = 0;
        self.dlc_cards.clear();
        self.news.clear();
        self.news_loading = true;
        self.news_error = None;
        self.reviews = None;
        self.reviews_loading = true;
        self.reviews_error = None;
        self.more_like.clear();
        self.more_like_loading = true;
        self.more_like_error = None;
        self.guides.clear();
        self.guides_loading = true;
        self.guides_error = None;
        self.activate_open = false;
        vec![
            Command::StoreDetails { app_id },
            Command::StoreNews { app_id },
            Command::StoreReviews { app_id },
            Command::StoreMoreLike { app_id },
            Command::StoreGuides { app_id },
        ]
    }

    pub fn retry_detail(&mut self) -> Vec<Command> {
        let Some(app_id) = self.detail_app else {
            return Vec::new();
        };
        self.detail_loading = true;
        self.detail_error = None;
        self.news_loading = true;
        self.news_error = None;
        self.reviews_loading = true;
        self.reviews_error = None;
        vec![
            Command::StoreDetails { app_id },
            Command::StoreNews { app_id },
            Command::StoreReviews { app_id },
        ]
    }

    pub fn back(&mut self) {
        self.view = View::Browse;
        self.detail_app = None;
        self.media = 0;
    }

    /// Number of trailers and screenshots on the open game page.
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

    pub fn toggle_wishlist(&mut self, app_id: u32) -> Option<Command> {
        if self.wishlist_busy == Some(app_id) {
            return None;
        }
        self.wishlist_busy = Some(app_id);
        if self.wishlist.contains(&app_id) {
            Some(Command::StoreWishlistRemove { app_id })
        } else {
            Some(Command::StoreWishlistAdd { app_id })
        }
    }

    pub fn claim_free(&mut self, app_id: u32) -> Option<Command> {
        if self.claiming.is_some() {
            return None;
        }
        self.claiming = Some(app_id);
        Some(Command::StoreClaimFree { app_id })
    }

    pub fn activate_open(&mut self) {
        self.activate_open = true;
        self.activate_key.clear();
        self.activate_busy = false;
        self.activate_feedback = None;
    }

    pub fn activate_close(&mut self) {
        self.activate_open = false;
        self.activate_key.clear();
        self.activate_busy = false;
        self.activate_feedback = None;
    }

    pub fn activate_input(&mut self, value: String) {
        self.activate_key = value;
        if self.activate_feedback.is_some() && !self.activate_busy {
            self.activate_feedback = None;
        }
    }

    pub fn activate_submit(&mut self) -> Option<Command> {
        let key = self.activate_key.trim().to_string();
        if key.is_empty() || self.activate_busy {
            return None;
        }
        self.activate_busy = true;
        self.activate_feedback = None;
        Some(Command::StoreRegisterKey { key })
    }

    pub fn retry_featured(&mut self) -> Option<Command> {
        if self.featured_loading {
            return None;
        }
        self.featured_loading = true;
        self.featured_error = None;
        Some(Command::StoreFeatured)
    }

    pub fn retry_wishlist(&mut self) -> Option<Command> {
        if self.wishlist_loading {
            return None;
        }
        self.wishlist_loading = true;
        self.wishlist_error = None;
        Some(Command::StoreWishlistLoad)
    }

    /// Ask for the next page of wishlist cards.
    pub fn show_more_wishlist(&mut self) -> Option<Command> {
        if self.wishlist_cards_loading || self.wishlist_next_start >= self.wishlist_order.len() {
            return None;
        }
        let start = self.wishlist_next_start;
        let end = (start + WISHLIST_PAGE).min(self.wishlist_order.len());
        let app_ids: Vec<u32> = self.wishlist_order[start..end].to_vec();
        if app_ids.is_empty() {
            return None;
        }
        self.wishlist_next_start = end;
        self.wishlist_cards_loading = true;
        Some(Command::StoreWishlistMore { app_ids })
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

    /// Image URLs of the data the current view shows.
    fn view_image_urls(&self) -> Vec<String> {
        let mut urls: Vec<String> = Vec::new();
        if self.view == View::Detail {
            if let Some(detail) = &self.detail {
                if self.detail_app == Some(detail.app_id) {
                    // Header capsule, the media thumbnails and the big image of
                    // the trailer or screenshot that is shown now.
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

    /// Keep the loaded-image window small and make sure the current view has
    /// its images. Returns URLs the app still has to ask the backend for.
    pub fn sync_images(&mut self) -> Vec<String> {
        let needed: HashSet<String> = self.view_image_urls().into_iter().filter(|url| !url.is_empty()).collect();
        // Over the window size: forget images that the current view does not show.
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
        for url in self.view_image_urls() {
            self.want_image(&url, &mut out);
        }
        out
    }

    /// Forget every loaded Store image (after Settings > Clear cache).
    pub fn reset_image_cache(&mut self) {
        for path in self.images.values() {
            self.art.forget(path);
        }
        self.images.clear();
        self.images_requested.clear();
        self.image_order.clear();
        self.images_failed.clear();
    }

    /// Apply an update from the backend and return the follow-up work for
    /// the app (image downloads and an optional snackbar text).
    pub fn on_event(&mut self, event: StoreEvent) -> Applied {
        let mut images = Vec::new();
        let mut snackbar = None;
        if !matches!(&event, StoreEvent::Image { .. }) {
            // New Store data: give images that failed earlier a new chance.
            self.images_failed.clear();
        }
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
                        // The first media item is a trailer when there is one;
                        // otherwise it is the first screenshot (big image).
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
                    // Remember the miss so the same URL is not asked for in a loop.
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
                // The backend sends the cards in a separate HTTP job, so a
                // fresh list shows a spinner until that page arrives.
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
                self.wishlist_cards_loading = false;
                match result {
                    Ok(cards) => {
                        let dlc_ids: Vec<u32> = self.detail.as_ref().map(|detail| detail.dlc.clone()).unwrap_or_default();
                        for card in cards {
                            if self.wishlist.contains(&card.app_id) {
                                if !self.wishlist_cards.iter().any(|existing| existing.app_id == card.app_id) {
                                    self.want_image(&card.image_url, &mut images);
                                    self.wishlist_cards.push(card);
                                }
                            } else if dlc_ids.contains(&card.app_id) {
                                // A card of the DLC list on the open game page.
                                self.dlc_cards.insert(card.app_id, card);
                            }
                        }
                    }
                    Err(_) => snackbar = Some("Could not load more wishlist games. Try again.".to_string()),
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

// -- view ---------------------------------------------------------------------

pub fn view<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let subtitle = match (&state.view, state.wishlist_only) {
        (View::Detail, _) => state
            .detail
            .as_ref()
            .map(|detail| detail.name.clone())
            .unwrap_or_else(|| "Game page".to_string()),
        (View::Browse, true) => "Your Steam wishlist".to_string(),
        (View::Browse, false) => "Search and browse Steam".to_string(),
    };

    let wishlist_active = state.view == View::Browse && state.wishlist_only;
    let wishlist_color = if wishlist_active { tokens.primary() } else { theme::ON_SURFACE_VARIANT };
    let wishlist_btn = AnimatedButton::new(icon(
        if wishlist_active { icons::HEART_FILLED } else { icons::HEART },
        20.0,
        move |_t: &Theme| wishlist_color,
    ))
    .width(Length::Fixed(40.0))
    .height(Length::Fixed(40.0))
    .padding(0)
    .clip_radius(theme::PILL)
    .on_press(Message::OpenWishlist)
    .style(theme::button_style::icon);
    let activate_btn = AnimatedButton::new(
        row![
            icon(icons::STORE, 16.0, move |_t| tokens.on_secondary_container()),
            text("Activate a Product").size(13).font(medium()),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(9.0, 16.0, 9.0, 16.0))
    .clip_radius(theme::PILL)
    .on_press(Message::ActivateOpen)
    .style(theme::button_style::tonal(tokens));

    let title_col = column![
        text("Store").size(28).font(medium()),
        text(subtitle).size(13).style(text_color(theme::ON_SURFACE_VARIANT)),
    ]
    .spacing(2)
    .width(Length::Shrink);
    let search_slot = container(container(search_field(state, tokens)).width(Length::Fill).max_width(520.0))
        .width(Length::Fill)
        .align_x(Alignment::Center);
    let header = container(
        row![
            title_col,
            search_slot,
            row![wishlist_btn, activate_btn].spacing(8).align_y(Alignment::Center),
        ]
        .spacing(16)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(20.0, 28.0, 12.0, 28.0));

    let body: Element<'a, Message> = if state.view == View::Detail {
        detail_view(state, library, tokens)
    } else {
        browse_view(state, library, tokens)
    };
    let scroll = scrollable(
        container(container(body).width(Length::Fill).max_width(1700.0))
            .width(Length::Fill)
            .padding(theme::padding4(8.0, 38.0, 32.0, 28.0))
            .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::scrollable_style);

    let base: Element<'a, Message> = column![header, scroll].width(Length::Fill).height(Length::Fill).into();
    if !state.activate_open {
        return base;
    }
    let dialog = container(activate_dialog(state, tokens))
        .width(Length::Fixed(440.0))
        .padding(26)
        .style(theme::surface::dialog);
    let dialog_layer: Element<'a, Message> = container(dialog)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .into();
    let scrim: Element<'a, Message> = container(theme::space(Length::Fill, Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(Color { a: 0.66, ..Color::BLACK })),
            ..container::Style::default()
        })
        .into();
    let overlay: Element<'a, Message> = stack(vec![scrim, dialog_layer]).width(Length::Fill).height(Length::Fill).into();
    stack(vec![base, overlay]).width(Length::Fill).height(Length::Fill).into()
}

fn browse_view<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = vec![store_chips(state, tokens)];
    if let Some(query) = &state.submitted_query {
        children.push(search_results(state, library, query, tokens));
    } else if state.wishlist_only {
        children.push(wishlist_view(state, library, tokens));
    } else if state.browse_filter.is_some() {
        children.push(browse_results(state, library, tokens));
    } else {
        children.push(featured_view(state, library, tokens));
    }
    column(children).spacing(20).width(Length::Fill).into()
}

fn search_field<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let input = text_input("Search the Steam Store…", &state.search)
        .on_input(Message::SearchChanged)
        .on_submit(Message::SearchSubmit)
        .padding(theme::padding4(12.0, 42.0, 12.0, 42.0))
        .size(14)
        .style(theme::input_style::search(tokens));
    let search_icon = container(icon(icons::SEARCH, 17.0, theme::color::muted))
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(theme::padding4(0.0, 0.0, 0.0, 15.0))
        .align_y(Alignment::Center)
        .align_x(Alignment::Start);
    let mut layers: Vec<Element<'a, Message>> = vec![input.into(), search_icon.into()];
    if !state.search.is_empty() {
        let clear = AnimatedButton::new(icon(icons::CLOSE, 15.0, theme::color::muted))
            .width(Length::Fixed(30.0))
            .height(Length::Fixed(30.0))
            .padding(0)
            .clip_radius(theme::PILL)
            .on_press(Message::SearchClear)
            .style(theme::button_style::icon);
        layers.push(
            container(container(clear).padding(theme::padding4(0.0, 6.0, 0.0, 0.0)))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::End)
                .align_y(Alignment::Center)
                .into(),
        );
    }
    stack(layers).width(Length::Fill).into()
}

/// Category chips above the Store content, like a Material 3 chip row.
fn store_chips<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let home_selected = state.view == View::Browse
        && !state.wishlist_only
        && state.submitted_query.is_none()
        && state.browse_filter.is_none();
    let wishlist_selected = state.view == View::Browse
        && state.wishlist_only
        && state.submitted_query.is_none();
    let mut chips: Vec<Element<'a, Message>> = vec![
        store_chip("Featured", home_selected, Message::OpenBrowse, tokens),
        store_chip("Wishlist", wishlist_selected, Message::OpenWishlist, tokens),
    ];
    let filters: [(&str, StoreBrowseBy); 7] = [
        ("Strategy", StoreBrowseBy::genre("Strategy")),
        ("Action", StoreBrowseBy::genre("Action")),
        ("RPG", StoreBrowseBy::genre("RPG")),
        ("Indie", StoreBrowseBy::genre("Indie")),
        ("Co-op", StoreBrowseBy::category(9, "Co-op")),
        ("Single-player", StoreBrowseBy::category(2, "Single-player")),
        ("Free to Play", StoreBrowseBy::tag(113, "Free to Play")),
    ];
    for (label, filter) in filters {
        let selected = state.submitted_query.is_none() && state.browse_filter.as_ref() == Some(&filter);
        chips.push(store_chip(label, selected, Message::BrowseFilter(filter), tokens));
    }
    FlowRow::new(chips, 8.0).line_spacing(8.0).width(Length::Fill).into()
}

fn store_chip<'a>(label: &'a str, selected: bool, on_press: Message, tokens: Tokens) -> Element<'a, Message> {
    AnimatedButton::new(text(label).size(13).font(medium()))
        .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
        .clip_radius(16.0)
        .on_press(on_press)
        .style(move |t: &Theme, status| store_chip_style(selected, tokens, t, status))
        .into()
}

fn store_chip_style(
    selected: bool,
    tokens: Tokens,
    _theme: &Theme,
    _status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    use iced::widget::button;
    if selected {
        button::Style {
            background: Some(Background::Color(tokens.secondary_container())),
            text_color: tokens.on_secondary_container(),
            border: Border { radius: 16.0.into(), ..Border::default() },
            ..button::Style::default()
        }
    } else {
        button::Style {
            background: Some(Background::Color(theme::SURFACE_HIGH)),
            text_color: theme::ON_SURFACE_VARIANT,
            border: Border { radius: 16.0.into(), ..Border::default() },
            ..button::Style::default()
        }
    }
}

fn search_results<'a>(
    state: &'a State,
    library: &'a library::State,
    query: &str,
    tokens: Tokens,
) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    let shown = state.search_result.as_ref().map(|result| result.items.len()).unwrap_or(0);
    let total = state
        .search_result
        .as_ref()
        .map(|result| result.total)
        .unwrap_or(0)
        .max(shown as u32);
    let count_label = if state.search_loading {
        String::new()
    } else if total > shown as u32 {
        format!("Showing {shown} of {total} games")
    } else {
        format!("{shown} games")
    };
    let heading = row![
        text(format!("Results for “{query}”")).size(22).font(medium()),
        text(count_label)
            .size(12)
            .style(text_color(theme::ON_SURFACE_VARIANT)),
        theme::space(Length::Fill, Length::Shrink),
        AnimatedButton::new(text("Clear").size(13))
            .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
            .clip_radius(theme::PILL)
            .on_press(Message::SearchClear)
            .style(theme::button_style::text(tokens)),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    children.push(heading.into());

    if state.search_loading {
        children.push(loading("Searching the Store…", tokens));
    } else if let Some(error) = &state.search_error {
        children.push(error_box(error, "Try again", Message::SearchSubmit, tokens));
    } else if let Some(result) = &state.search_result {
        if result.items.is_empty() {
            children.push(empty_note("No games found. Try another name.", tokens));
        } else {
            let cards: Vec<Element<'a, Message>> = result
                .items
                .iter()
                .map(|listing| listing_card(state, library, listing, tokens))
                .collect();
            children.push(listing_grid(cards));
            if (shown as u32) < total {
                let note = text(format!("Showing {shown} of {total} games."))
                    .size(12)
                    .style(text_color(theme::ON_SURFACE_VARIANT));
                let more_content: Element<'a, Message> = if state.search_more_loading {
                    row![
                        Spinner::new(15.0, tokens.on_secondary_container())
                            .track_visible(false)
                            .thickness(2.0)
                            .view(),
                        text("Loading more…").size(13),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .into()
                } else {
                    text("Show more").size(13).into()
                };
                let more = AnimatedButton::new(more_content)
                    .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
                    .clip_radius(theme::PILL)
                    .on_press_maybe(if state.search_more_loading {
                        None
                    } else {
                        Some(Message::SearchShowMore)
                    })
                    .disabled(state.search_more_loading)
                    .style(theme::button_style::tonal(tokens));
                children.push(
                    row![note, theme::space(Length::Fill, Length::Shrink), more]
                        .spacing(10)
                        .align_y(Alignment::Center)
                        .into(),
                );
            }
        }
    }
    column(children).spacing(12).width(Length::Fill).into()
}

fn wishlist_view<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    let refresh = AnimatedButton::new(
        row![
            icon(icons::SYNC, 16.0, move |_t| tokens.on_secondary_container()),
            text("Refresh").size(13),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(8.0, 14.0, 8.0, 14.0))
    .clip_radius(theme::PILL)
    .on_press_maybe(if state.wishlist_loading {
        None
    } else {
        Some(Message::RetryWishlist)
    })
    .disabled(state.wishlist_loading)
    .style(theme::button_style::tonal(tokens));
    let heading = row![
        text("Wishlist").size(22).font(medium()),
        text(if state.wishlist_loaded {
            format!("{} games", state.wishlist.len())
        } else {
            String::new()
        })
        .size(12)
        .style(text_color(theme::ON_SURFACE_VARIANT)),
        theme::space(Length::Fill, Length::Shrink),
        refresh,
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    children.push(heading.into());

    if let Some(error) = &state.wishlist_error {
        children.push(error_box(error, "Try again", Message::RetryWishlist, tokens));
    } else if (state.wishlist_loading || state.wishlist_cards_loading) && state.wishlist_cards.is_empty() {
        children.push(loading("Loading your wishlist…", tokens));
    } else if state.wishlist_cards.is_empty() {
        let note = if state.wishlist.is_empty() {
            "Your wishlist is empty. Click the heart on a game to add it."
        } else {
            "The wishlist games could not be loaded. Press Refresh to try again."
        };
        children.push(empty_note(note, tokens));
    } else {
        let cards: Vec<Element<'a, Message>> = state
            .wishlist_cards
            .iter()
            .map(|listing| listing_card(state, library, listing, tokens))
            .collect();
        let shown = state.wishlist_cards.len();
        let total = state.wishlist_order.len().max(state.wishlist.len());
        children.push(listing_grid(cards));
        if shown < total {
            let note = text(format!("Showing {shown} of {total} games on your wishlist."))
                .size(12)
                .style(text_color(theme::ON_SURFACE_VARIANT));
            if state.wishlist_next_start < state.wishlist_order.len() {
                let more_content: Element<'a, Message> = if state.wishlist_cards_loading {
                    row![
                        Spinner::new(15.0, tokens.on_secondary_container())
                            .track_visible(false)
                            .thickness(2.0)
                            .view(),
                        text("Loading more…").size(13),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .into()
                } else {
                    text("Show more").size(13).into()
                };
                let more = AnimatedButton::new(more_content)
                    .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
                    .clip_radius(theme::PILL)
                    .on_press_maybe(if state.wishlist_cards_loading {
                        None
                    } else {
                        Some(Message::WishlistShowMore)
                    })
                    .disabled(state.wishlist_cards_loading)
                    .style(theme::button_style::tonal(tokens));
                children.push(
                    row![note, theme::space(Length::Fill, Length::Shrink), more]
                        .spacing(10)
                        .align_y(Alignment::Center)
                        .into(),
                );
            } else {
                children.push(note.into());
            }
        }
    }
    column(children).spacing(12).width(Length::Fill).into()
}

fn featured_view<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    if state.featured_loading && state.featured.is_none() {
        return loading("Loading the Store…", tokens);
    }
    if let Some(error) = &state.featured_error {
        if state.featured.is_none() {
            return error_box(error, "Try again", Message::RetryFeatured, tokens);
        }
    }
    let Some(featured) = &state.featured else {
        return loading("Loading the Store…", tokens);
    };
    let mut children: Vec<Element<'a, Message>> = Vec::new();

    // Hero card: the first featured game, with big artwork on the left and
    // the details on the right.
    let hero = featured
        .specials
        .first()
        .or_else(|| featured.top_sellers.first())
        .or_else(|| featured.new_releases.first())
        .or_else(|| featured.coming_soon.first());
    if let Some(listing) = hero {
        children.push(
            responsive(move |size| hero_card(state, library, listing, tokens, size.width))
                .width(Length::Fill)
                .into(),
        );
    }

    let sections: [(&str, &Vec<StoreListing>, &str); 4] = [
        ("Discounts & Events", &featured.specials, "https://store.steampowered.com/specials/"),
        ("Top sellers", &featured.top_sellers, "https://store.steampowered.com/search/?filter=topsellers"),
        ("New releases", &featured.new_releases, "https://store.steampowered.com/explore/new/"),
        ("Coming soon", &featured.coming_soon, "https://store.steampowered.com/explore/upcoming/"),
    ];
    for (title, items, url) in sections {
        if items.is_empty() {
            continue;
        }
        let cards: Vec<Element<'a, Message>> = items
            .iter()
            .take(8)
            .map(|listing| listing_card(state, library, listing, tokens))
            .collect();
        children.push(
            column![
                section_header(title, Some(("See all", Message::OpenUrl(url.to_string()))), tokens),
                listing_grid(cards),
            ]
            .spacing(12)
            .width(Length::Fill)
            .into(),
        );
    }
    if !state.wishlist_cards.is_empty() {
        let cards: Vec<Element<'a, Message>> = state
            .wishlist_cards
            .iter()
            .take(8)
            .map(|listing| listing_card(state, library, listing, tokens))
            .collect();
        children.push(
            column![
                section_header("Your wishlist", Some(("See all", Message::OpenWishlist)), tokens),
                listing_grid(cards),
            ]
            .spacing(12)
            .width(Length::Fill)
            .into(),
        );
    }
    if children.is_empty() {
        children.push(empty_note("Nothing to show right now.", tokens));
    }
    children.push(browse_chips(state, tokens));
    column(children).spacing(28).width(Length::Fill).into()
}

/// One big featured card: artwork on the left, details and buttons on the right.
fn hero_card<'a>(
    state: &'a State,
    library: &'a library::State,
    listing: &'a StoreListing,
    tokens: Tokens,
    avail_width: f32,
) -> Element<'a, Message> {
    // Keep the key art close to its own 2.14:1 shape, so it does not crop
    // heavily on a wide (maximized) window.
    let art_width = (avail_width - 380.0).max(320.0);
    let height = (art_width / 2.1).clamp(320.0, 580.0);
    let art_radius = iced::border::Radius {
        top_left: 28.0,
        bottom_left: 28.0,
        ..iced::border::Radius::default()
    };
    let art: Element<'a, Message> = match state.images.get(&listing.image_url).map(|path| state.art.file(path)) {
        Some(handle) => image(handle)
            .width(Length::Fill)
            .height(Length::Fixed(height))
            .content_fit(ContentFit::Cover)
            .border_radius(art_radius)
            .into(),
        None => container(Spinner::new(20.0, tokens.primary()).track_visible(false).thickness(2.0).view())
            .width(Length::Fill)
            .height(Length::Fixed(height))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_t: &Theme| container::Style {
                background: Some(Background::Color(theme::SURFACE_HIGH)),
                border: Border { radius: art_radius, ..Border::default() },
                ..container::Style::default()
            })
            .into(),
    };
    let owned = library.game(AppId(listing.app_id)).is_some();
    let mut details: Vec<Element<'a, Message>> = Vec::new();
    details.push(chip("FEATURED & RECOMMENDED", theme::Role::Accent, tokens));
    details.push(text(listing.name.clone()).size(24).font(medium()).width(Length::Fill).into());
    if owned {
        details.push(chip("In Library", theme::Role::Success, tokens));
    }
    details.push(theme::space(Length::Shrink, Length::Fill).into());
    details.push(price_block(listing.price.as_ref(), listing.is_free(), 24.0, tokens));

    let wishlisted = state.wishlist.contains(&listing.app_id);
    let busy = state.wishlist_busy == Some(listing.app_id);
    let heart_color = if wishlisted { theme::hex(0xff8fa3) } else { tokens.on_secondary_container() };
    let view_btn = AnimatedButton::new(
        container(
            row![
                text("View page").size(14).font(medium()),
                icon(icons::CHEVRON_RIGHT, 17.0, move |_t| tokens.on_primary()),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(11.0, 16.0, 11.0, 16.0))
    .clip_radius(theme::PILL)
    .on_press(Message::OpenGame(listing.app_id))
    .style(theme::button_style::filled(tokens));
    let wish_btn = AnimatedButton::new(
        container(
            row![
                icon(
                    if wishlisted { icons::HEART_FILLED } else { icons::HEART },
                    17.0,
                    move |_t| heart_color,
                ),
                text(if wishlisted { "On Wishlist" } else { "Wishlist" }).size(14),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(11.0, 16.0, 11.0, 16.0))
    .clip_radius(theme::PILL)
    .on_press_maybe(if busy { None } else { Some(Message::WishlistToggle(listing.app_id)) })
    .disabled(busy)
    .style(theme::button_style::tonal(tokens));
    details.push(row![view_btn, wish_btn].spacing(10).width(Length::Fill).into());

    let panel = container(column(details).spacing(12).width(Length::Fill))
        .width(Length::Fixed(380.0))
        .height(Length::Fixed(height))
        .padding(24);
    container(
        row![container(art).width(Length::Fill).clip(true), panel]
            .width(Length::Fill)
            .align_y(Alignment::Start),
    )
    .width(Length::Fill)
    .clip(true)
    .style(surface_style(28.0))
    .into()
}

fn listing_card<'a>(
    state: &'a State,
    library: &'a library::State,
    listing: &'a StoreListing,
    tokens: Tokens,
) -> Element<'a, Message> {
    let art_radius = iced::border::Radius {
        top_left: 20.0,
        top_right: 20.0,
        ..iced::border::Radius::default()
    };
    let art: Element<'a, Message> = match state.images.get(&listing.image_url).map(|path| state.art.file(path)) {
        Some(handle) => image(handle)
            .width(Length::Fill)
            .height(Length::Fixed(140.0))
            .content_fit(ContentFit::Cover)
            .border_radius(art_radius)
            .into(),
        None => art_placeholder(140.0, art_radius),
    };
    let owned = library.game(AppId(listing.app_id)).is_some();
    let mut art_layers: Vec<Element<'a, Message>> = vec![art];
    if owned {
        art_layers.push(
            container(chip("In Library", theme::Role::Success, tokens))
                .width(Length::Fill)
                .height(Length::Fixed(140.0))
                .align_x(Alignment::Start)
                .align_y(Alignment::Start)
                .padding(8)
                .into(),
        );
    }
    let art_stack: Element<'a, Message> = mouse_area(
        stack(art_layers)
            .width(Length::Fill)
            .height(Length::Fixed(140.0)),
    )
    .on_press(Message::OpenGame(listing.app_id))
    .into();

    let wishlisted = state.wishlist.contains(&listing.app_id);
    let heart_color = if wishlisted { theme::hex(0xff8fa3) } else { theme::ON_SURFACE_VARIANT };
    let busy = state.wishlist_busy == Some(listing.app_id);
    let heart = AnimatedButton::new(icon(
        if wishlisted { icons::HEART_FILLED } else { icons::HEART },
        17.0,
        move |_t| heart_color,
    ))
    .width(Length::Fixed(32.0))
    .height(Length::Fixed(32.0))
    .padding(0)
    .clip_radius(theme::PILL)
    .on_press_maybe(if busy { None } else { Some(Message::WishlistToggle(listing.app_id)) })
    .disabled(busy)
    .style(theme::button_style::icon);

    let title = mouse_area(
        text(listing.name.clone())
            .size(14)
            .font(medium())
            .width(Length::Fill),
    )
    .on_press(Message::OpenGame(listing.app_id));
    let info = container(
        column![
            row![
                price_block(listing.price.as_ref(), listing.is_free(), 14.0, tokens),
                theme::space(Length::Fill, Length::Shrink),
                heart,
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .width(Length::Fill),
            title,
        ]
        .spacing(8)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(12.0, 14.0, 16.0, 14.0));

    container(column![art_stack, info].width(Length::Fill))
        .width(Length::Fill)
        .clip(true)
        .style(surface_style(20.0))
        .into()
}

/// A responsive grid of Store cards (4 columns at a normal window width).
fn listing_grid<'a>(cards: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    grid(cards)
        .fluid(340.0)
        .spacing(16)
        .height(Length::Shrink)
        .into()
}

/// Section heading with an optional "See all" action on the right.
fn section_header<'a>(
    title: impl Into<String>,
    action: Option<(&'static str, Message)>,
    tokens: Tokens,
) -> Element<'a, Message> {
    let mut items: Vec<Element<'a, Message>> = vec![
        text(title.into()).size(22).font(medium()).into(),
        theme::space(Length::Fill, Length::Shrink).into(),
    ];
    if let Some((label, on_press)) = action {
        items.push(
            AnimatedButton::new(
                row![
                    text(label).size(13).font(medium()),
                    icon(icons::CHEVRON_RIGHT, 16.0, move |_t| tokens.primary()),
                ]
                .spacing(2)
                .align_y(Alignment::Center),
            )
            .padding(theme::padding4(6.0, 8.0, 6.0, 12.0))
            .clip_radius(theme::PILL)
            .on_press(on_press)
            .style(theme::button_style::text(tokens))
            .into(),
        );
    }
    row(items).spacing(8).align_y(Alignment::Center).width(Length::Fill).into()
}

/// Rounded surface without a border, the M3 filled card of the new Store look.
fn surface_style(radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_t| container::Style {
        background: Some(Background::Color(theme::SURFACE_CONTAINER)),
        text_color: Some(theme::ON_SURFACE),
        border: Border { radius: radius.into(), ..Border::default() },
        ..container::Style::default()
    }
}

/// Price with a green discount badge and the old price next to it.
fn price_block<'a>(price: Option<&StorePrice>, is_free: bool, size: f32, tokens: Tokens) -> Element<'a, Message> {
    if is_free || price.map(StorePrice::is_free).unwrap_or(false) {
        return text("Free")
            .size(size)
            .font(medium())
            .style(text_color(tokens.primary()))
            .into();
    }
    let Some(price) = price else {
        return theme::space(Length::Shrink, Length::Shrink).into();
    };
    let mut parts: Vec<Element<'a, Message>> = Vec::new();
    if price.discount_percent > 0 {
        parts.push(discount_badge(price.discount_percent));
    }
    parts.push(text(price.final_formatted.clone()).size(size).font(medium()).into());
    if price.discount_percent > 0 && price.initial_formatted != price.final_formatted {
        parts.push(
            text(price.initial_formatted.clone())
                .size(12)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .into(),
        );
    }
    row(parts).spacing(8).align_y(Alignment::Center).into()
}

fn discount_badge<'a>(percent: u32) -> Element<'a, Message> {
    container(
        text(format!("-{percent}%"))
            .size(12)
            .font(medium())
            .style(text_color(theme::SUCCESS)),
    )
    .padding(theme::padding4(3.0, 8.0, 3.0, 8.0))
    .style(|_t: &Theme| container::Style {
        background: Some(Background::Color(theme::with_alpha(theme::SUCCESS, 0.16))),
        border: Border { radius: 8.0.into(), ..Border::default() },
        ..container::Style::default()
    })
    .into()
}

fn art_placeholder<'a>(height: f32, radius: iced::border::Radius) -> Element<'a, Message> {
    container(theme::space(Length::Fill, Length::Fixed(height)))
        .width(Length::Fill)
        .height(Length::Fixed(height))
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(theme::SURFACE_HIGH)),
            border: Border { radius, ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

fn detail_view<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let back = AnimatedButton::new(icon(icons::BACK, 19.0, theme::color::muted))
        .width(Length::Fixed(38.0))
        .height(Length::Fixed(38.0))
        .padding(0)
        .clip_radius(theme::PILL)
        .on_press(Message::Back)
        .style(theme::button_style::icon);

    if state.detail.is_none() {
        let body: Element<'a, Message> = if state.detail_loading {
            loading("Loading the game page…", tokens)
        } else if let Some(error) = &state.detail_error {
            error_box(error, "Try again", Message::RetryDetail, tokens)
        } else {
            empty_note("Pick a game in the Store to see its page.", tokens)
        };
        return column![back, body].spacing(16).width(Length::Fill).into();
    }
    let Some(detail) = &state.detail else {
        return column![back].width(Length::Fill).into();
    };

    let owned = library.game(AppId(detail.app_id)).is_some();
    let breadcrumb = match detail.genres.first() {
        Some(genre) => format!("Store  /  {genre}  /  {}", detail.name),
        None => format!("Store  /  {}", detail.name),
    };
    let community = AnimatedButton::new(
        row![
            icon(icons::FRIENDS, 16.0, move |_t| tokens.on_secondary_container()),
            text("Community hub").size(13).font(medium()),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
    .clip_radius(theme::PILL)
    .on_press(Message::OpenUrl(format!("https://steamcommunity.com/app/{}/", detail.app_id)))
    .style(theme::button_style::tonal(tokens));
    let top_row = row![
        back,
        text(breadcrumb).size(13).style(text_color(theme::ON_SURFACE_VARIANT)),
        theme::space(Length::Fill, Length::Shrink),
        community,
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let subtitle = if detail.genres.is_empty() {
        detail.developers.join(" · ")
    } else {
        detail.genres.join(" · ")
    };
    let mut title_parts: Vec<Element<'a, Message>> = vec![text(detail.name.clone()).size(34).font(medium()).into()];
    if !subtitle.is_empty() {
        title_parts.push(
            text(subtitle)
                .size(14)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .into(),
        );
    }

    // Left column: media viewer, thumbnail strip and "About this game".
    let movies: Vec<&StoreMovie> = detail.movies.iter().take(MAX_SCREENSHOTS).collect();
    let shots: Vec<&StoreScreenshot> = detail.screenshots.iter().take(MAX_SCREENSHOTS).collect();
    let total_media = movies.len() + shots.len();
    let media_index = state.media.min(total_media.saturating_sub(1));

    let mut left: Vec<Element<'a, Message>> = Vec::new();
    if total_media > 0 {
        // The viewer follows a 16:9 shape based on the room it gets, so on a
        // maximized window the screenshots and posters stay large and whole.
        left.push(
            responsive(move |size| {
                let height = (size.width * 9.0 / 16.0).clamp(280.0, 720.0);
                let mut parts: Vec<Element<'a, Message>> = Vec::new();
                if media_index < movies.len() {
                    parts.push(movie_viewer(state, movies[media_index], detail.app_id, tokens, height));
                } else {
                    parts.push(screenshot_viewer(state, shots[media_index - movies.len()], tokens, height));
                }
                let mut thumbs: Vec<Element<'a, Message>> = Vec::new();
                for (index, movie) in movies.iter().enumerate() {
                    thumbs.push(media_thumb(state, &movie.thumbnail, index, index == media_index, true, tokens));
                }
                for (offset, shot) in shots.iter().enumerate() {
                    let index = movies.len() + offset;
                    thumbs.push(media_thumb(state, &shot.thumbnail, index, index == media_index, false, tokens));
                }
                parts.push(FlowRow::new(thumbs, 10.0).line_spacing(10.0).width(Length::Fill).into());
                let caption = if media_index < movies.len() {
                    let name = movies[media_index].name.trim();
                    if name.is_empty() {
                        "Trailer · opens in your browser".to_string()
                    } else {
                        format!("Trailer · {name} · opens in your browser")
                    }
                } else {
                    format!("Screenshot {} of {}", media_index - movies.len() + 1, shots.len())
                };
                parts.push(text(caption).size(12).style(text_color(theme::ON_SURFACE_VARIANT)).into());
                column(parts).spacing(14).width(Length::Fill).into()
            })
            .width(Length::Fill)
            .into(),
        );
    }
    if !detail.description.is_empty() {
        left.push(section_card("About this game", description_view(&detail.description), tokens));
    }
    let left_col = column(left).spacing(14).width(Length::Fill);

    let info_card = buy_box(state, detail, owned, tokens);
    let mut children: Vec<Element<'a, Message>> = vec![
        top_row.into(),
        column(title_parts).spacing(4).width(Length::Fill).into(),
        row![left_col, info_card]
            .spacing(24)
            .align_y(Alignment::Start)
            .width(Length::Fill)
            .into(),
    ];

    // System requirements as clean label / value rows.
    if !detail.requirements_minimum.is_empty() || !detail.requirements_recommended.is_empty() {
        let mut req: Vec<Element<'a, Message>> = Vec::new();
        if !detail.requirements_minimum.is_empty() {
            req.push(text("Minimum").size(13).font(medium()).into());
            req.push(requirements_view(&detail.requirements_minimum));
        }
        if !detail.requirements_recommended.is_empty() {
            if !detail.requirements_minimum.is_empty() {
                req.push(divider());
            }
            req.push(text("Recommended").size(13).font(medium()).into());
            req.push(requirements_view(&detail.requirements_recommended));
        }
        children.push(section_card(
            "System requirements",
            column(req).spacing(8).width(Length::Fill).into(),
            tokens,
        ));
    }

    // DLC list: cards with the name and price of every DLC.
    if !detail.dlc.is_empty() {
        let cards: Vec<Element<'a, Message>> = detail
            .dlc
            .iter()
            .map(|id| {
                let card = state.dlc_cards.get(id);
                let name = card
                    .map(|card| card.name.clone())
                    .unwrap_or_else(|| format!("DLC · App {id}"));
                let price = card
                    .and_then(|card| card.price.as_ref())
                    .map(|price| {
                        if price.is_free() {
                            "Free".to_string()
                        } else {
                            price.final_formatted.clone()
                        }
                    })
                    .unwrap_or_default();
                let content = column![
                    text(name).size(13).font(medium()).width(Length::Fixed(210.0)),
                    text(price).size(12).style(text_color(theme::ON_SURFACE_VARIANT)),
                ]
                .spacing(2);
                AnimatedButton::new(content)
                    .padding(theme::padding4(10.0, 12.0, 10.0, 12.0))
                    .clip_radius(20.0)
                    .on_press(Message::OpenGame(*id))
                    .style(theme::button_style::card)
                    .into()
            })
            .collect();
        children.push(section_card(
            format!("Downloadable Content ({})", detail.dlc.len()),
            FlowRow::new(cards, 10.0).line_spacing(10.0).width(Length::Fill).into(),
            tokens,
        ));
    }

    // Games Steam recommends to players of this game.
    children.push(section_card("More like this", more_like_block(state, library, tokens), tokens));

    // Steam Community guides.
    children.push(section_card("Community guides", guides_block(state, tokens), tokens));

    // News and patch notes.
    children.push(section_card("News & patch notes", news_block(state, tokens), tokens));

    // Reviews.
    children.push(section_card("Reviews", reviews_block(state, tokens), tokens));

    column(children).spacing(16).width(Length::Fill).into()
}

/// The buy box on the right of the game page: cover, review score, facts,
/// tags, price and the actions, like the Material 3 card of the new look.
fn buy_box<'a>(
    state: &'a State,
    detail: &'a StoreGameDetails,
    owned: bool,
    tokens: Tokens,
) -> Element<'a, Message> {
    let mut items: Vec<Element<'a, Message>> = Vec::new();
    items.push(capsule_img(state, &detail.header_image, tokens));

    let mut badges: Vec<Element<'a, Message>> = Vec::new();
    if owned {
        badges.push(chip("In Library", theme::Role::Success, tokens));
    }
    if detail.is_free_now() {
        badges.push(chip("Free", theme::Role::Accent, tokens));
    }
    if detail.coming_soon {
        badges.push(chip("Coming soon", theme::Role::Warning, tokens));
    }
    if !badges.is_empty() {
        items.push(FlowRow::new(badges, 6.0).line_spacing(6.0).width(Length::Fill).into());
    }

    match (&state.reviews, state.reviews_loading) {
        (Some(reviews), _) => {
            if let Some(summary) = &reviews.summary {
                items.push(fact_row(
                    "Recent reviews",
                    format!("{} ({})", summary.score_desc, summary.total_reviews),
                    true,
                    tokens,
                ));
                items.push(fact_row(
                    "Positive",
                    format!("{}% of {} reviews", summary.positive_percent(), summary.total_reviews),
                    false,
                    tokens,
                ));
            }
        }
        (None, true) => items.push(fact_row("Recent reviews", "Loading…".to_string(), false, tokens)),
        _ => {}
    }

    let mut facts: Vec<Element<'a, Message>> = Vec::new();
    if !detail.release_date.trim().is_empty() {
        facts.push(fact_row(
            "Release date",
            detail.release_date.trim().to_string(),
            false,
            tokens,
        ));
    }
    if !detail.developers.is_empty() {
        facts.push(fact_row("Developer", detail.developers.join(", "), true, tokens));
    }
    if !detail.publishers.is_empty() {
        facts.push(fact_row("Publisher", detail.publishers.join(", "), true, tokens));
    }
    if !facts.is_empty() {
        items.push(divider());
        items.push(column(facts).spacing(8).width(Length::Fill).into());
    }

    let mut tags: Vec<Element<'a, Message>> = Vec::new();
    for genre in &detail.genres {
        tags.push(tag_chip(genre.clone()));
    }
    if detail.platforms.windows {
        tags.push(tag_chip("Windows".to_string()));
    }
    if detail.platforms.mac {
        tags.push(tag_chip("macOS".to_string()));
    }
    if detail.platforms.linux {
        tags.push(tag_chip("Linux".to_string()));
    }
    if !tags.is_empty() {
        items.push(divider());
        items.push(
            column![
                text("POPULAR TAGS")
                    .size(11)
                    .font(medium())
                    .style(text_color(theme::ON_SURFACE_VARIANT)),
                FlowRow::new(tags, 8.0).line_spacing(8.0).width(Length::Fill),
            ]
            .spacing(8)
            .width(Length::Fill)
            .into(),
        );
    }

    if let Some(price) = &detail.price {
        if !price.is_free() {
            items.push(price_block(Some(price), false, 24.0, tokens));
        }
    }
    if detail.is_free_now() {
        items.push(price_block(None, true, 24.0, tokens));
    }

    // Primary action: claim a free game or open Steam to buy it.
    if detail.is_free_now() && !owned {
        let claiming_this = state.claiming == Some(detail.app_id);
        let content: Element<'a, Message> = if claiming_this {
            row![
                Spinner::new(15.0, tokens.on_primary()).track_visible(false).thickness(2.0).view(),
                text("Adding…").size(14).font(medium()),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        } else {
            text("Add to Library").size(14).font(medium()).into()
        };
        let claim_btn = AnimatedButton::new(container(content).width(Length::Fill).align_x(Alignment::Center))
            .width(Length::Fill)
            .padding(theme::padding4(11.0, 20.0, 11.0, 20.0))
            .clip_radius(theme::PILL)
            .on_press_maybe(if claiming_this || state.claiming.is_some() {
                None
            } else {
                Some(Message::ClaimFree(detail.app_id))
            })
            .disabled(claiming_this || state.claiming.is_some())
            .style(theme::button_style::filled(tokens));
        items.push(claim_btn.into());
    } else if let Some(price) = &detail.price {
        if !price.is_free() && !owned {
            let buy_btn = AnimatedButton::new(
                container(
                    row![
                        icon(icons::EXTERNAL, 16.0, move |_t| tokens.on_primary()),
                        text(format!("Buy on Steam · {}", price.final_formatted)).size(14).font(medium()),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .align_x(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(theme::padding4(11.0, 20.0, 11.0, 20.0))
            .clip_radius(theme::PILL)
            .on_press(Message::BuyOnSteam(detail.app_id))
            .style(theme::button_style::filled(tokens));
            items.push(buy_btn.into());
        }
    }

    let wishlisted = state.wishlist.contains(&detail.app_id);
    let busy_wish = state.wishlist_busy == Some(detail.app_id);
    let heart_color = if wishlisted {
        theme::hex(0xff8fa3)
    } else {
        tokens.on_secondary_container()
    };
    let wishlist_btn = AnimatedButton::new(
        container(
            row![
                icon(
                    if wishlisted { icons::HEART_FILLED } else { icons::HEART },
                    17.0,
                    move |_t| heart_color,
                ),
                text(if wishlisted { "On Wishlist" } else { "Add to Wishlist" }).size(14),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(11.0, 20.0, 11.0, 20.0))
    .clip_radius(theme::PILL)
    .on_press_maybe(if busy_wish { None } else { Some(Message::WishlistToggle(detail.app_id)) })
    .disabled(busy_wish)
    .style(theme::button_style::tonal(tokens));
    items.push(wishlist_btn.into());

    let open_btn = AnimatedButton::new(
        container(
            row![
                icon(icons::EXTERNAL, 16.0, theme::color::muted),
                text("Open in browser").size(13).font(medium()),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
    .clip_radius(theme::PILL)
    .on_press(Message::OpenUrl(page_url(detail.app_id)))
    .style(theme::button_style::text(tokens));
    items.push(open_btn.into());

    container(column(items).spacing(12).width(Length::Fill))
        .width(Length::Fixed(380.0))
        .padding(24)
        .style(surface_style(24.0))
        .into()
}

/// One label / value row in the buy box, aligned to both edges.
fn fact_row<'a>(label: &'static str, value: String, accent: bool, tokens: Tokens) -> Element<'a, Message> {
    let color = if accent { tokens.primary() } else { theme::ON_SURFACE };
    row![
        text(label).size(13).style(text_color(theme::ON_SURFACE_VARIANT)),
        theme::space(Length::Fill, Length::Shrink),
        text(value).size(13).style(text_color(color)),
    ]
    .spacing(10)
    .align_y(Alignment::Start)
    .width(Length::Fill)
    .into()
}

/// Small tonal tag chip in the buy box.
fn tag_chip<'a>(label: String) -> Element<'a, Message> {
    container(
        text(label)
            .size(12)
            .font(medium())
            .style(text_color(theme::ON_SURFACE_VARIANT)),
    )
    .padding(theme::padding4(5.0, 12.0, 5.0, 12.0))
    .style(|_t: &Theme| container::Style {
        background: Some(Background::Color(theme::SURFACE_HIGH)),
        border: Border { radius: 8.0.into(), ..Border::default() },
        ..container::Style::default()
    })
    .into()
}

/// Chips to browse the Store by genre, tag or category.
fn browse_chips<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let mut groups: Vec<Element<'a, Message>> = Vec::new();
    let mut make = |title: &'static str, chips: Vec<(&'static str, StoreBrowseBy)>| {
        let mut items: Vec<Element<'a, Message>> = Vec::new();
        for (label, filter) in chips {
            let selected = state.browse_filter.as_ref() == Some(&filter);
            items.push(
                AnimatedButton::new(
                    text(label)
                        .size(12)
                        .font(iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }),
                )
                .padding(theme::padding4(6.0, 11.0, 6.0, 11.0))
                .clip_radius(theme::PILL)
                .on_press(Message::BrowseFilter(filter.clone()))
                .style(theme::button_style::filter_chip(selected, tokens))
                .into(),
            );
        }
        groups.push(
            column![
                text(title).size(13).font(medium()),
                FlowRow::new(items, 6.0).line_spacing(6.0).width(Length::Fill),
            ]
            .spacing(7)
            .width(Length::Fill)
            .into(),
        );
    };
    make(
        "Genres",
        STORE_GENRES.iter().map(|name| (*name, StoreBrowseBy::genre(name))).collect(),
    );
    make(
        "Popular tags",
        STORE_TAGS.iter().map(|(id, name)| (*name, StoreBrowseBy::tag(*id, name))).collect(),
    );
    make(
        "Features",
        STORE_CATEGORIES
            .iter()
            .map(|(id, name)| (*name, StoreBrowseBy::category(*id, name)))
            .collect(),
    );
    section_card("Browse by genre, tag or feature", column(groups).spacing(12).width(Length::Fill).into(), tokens)
}

/// The result list of a genre, tag or category browse choice.
fn browse_results<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    let label = state
        .browse_filter
        .as_ref()
        .map(|filter| filter.label())
        .unwrap_or_default();
    let shown = state.browse_result.as_ref().map(|result| result.items.len()).unwrap_or(0);
    let total = state
        .browse_result
        .as_ref()
        .map(|result| result.total)
        .unwrap_or(0)
        .max(shown as u32);
    let count_label = if state.browse_loading {
        String::new()
    } else if total > shown as u32 {
        format!("Showing {shown} of {total} games")
    } else {
        format!("{shown} games")
    };
    let heading = row![
        text(label).size(22).font(medium()),
        text(count_label).size(13).style(text_color(theme::ON_SURFACE_VARIANT)),
        theme::space(Length::Fill, Length::Shrink),
        AnimatedButton::new(text("Clear filter").size(13))
            .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
            .clip_radius(theme::PILL)
            .on_press(Message::OpenBrowse)
            .style(theme::button_style::text(tokens)),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    children.push(heading.into());
    if state.browse_loading {
        children.push(loading("Loading games…", tokens));
    } else if let Some(error) = &state.browse_error {
        children.push(error_box(error, "Try again", Message::BrowseRetry, tokens));
    } else if let Some(result) = &state.browse_result {
        if result.items.is_empty() {
            children.push(empty_note("No games found for this filter.", tokens));
        } else {
            let cards: Vec<Element<'a, Message>> = result
                .items
                .iter()
                .map(|listing| listing_card(state, library, listing, tokens))
                .collect();
            children.push(listing_grid(cards));
            if (shown as u32) < total {
                let more_content: Element<'a, Message> = if state.browse_more_loading {
                    row![
                        Spinner::new(15.0, tokens.on_secondary_container())
                            .track_visible(false)
                            .thickness(2.0)
                            .view(),
                        text("Loading more…").size(13),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .into()
                } else {
                    text("Show more").size(13).into()
                };
                let more = AnimatedButton::new(more_content)
                    .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
                    .clip_radius(theme::PILL)
                    .on_press_maybe(if state.browse_more_loading {
                        None
                    } else {
                        Some(Message::BrowseShowMore)
                    })
                    .disabled(state.browse_more_loading)
                    .style(theme::button_style::tonal(tokens));
                children.push(
                    row![
                        text(format!("Showing {shown} of {total} games."))
                            .size(12)
                            .style(text_color(theme::ON_SURFACE_VARIANT)),
                        theme::space(Length::Fill, Length::Shrink),
                        more,
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center)
                    .into(),
                );
            }
        }
    }
    column(children).spacing(12).width(Length::Fill).into()
}

fn more_like_block<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    if state.more_like_loading && state.more_like.is_empty() {
        return loading("Looking for similar games…", tokens);
    }
    if let Some(error) = &state.more_like_error {
        if state.more_like.is_empty() {
            return text(error.clone()).size(12).style(text_color(theme::ON_SURFACE_VARIANT)).into();
        }
    }
    if state.more_like.is_empty() {
        return text("No similar games found.").size(12).style(text_color(theme::ON_SURFACE_VARIANT)).into();
    }
    let cards: Vec<Element<'a, Message>> = state
        .more_like
        .iter()
        .map(|listing| listing_card(state, library, listing, tokens))
        .collect();
    listing_grid(cards)
}

fn guides_block<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    if state.guides_loading && state.guides.is_empty() {
        return loading("Loading guides…", tokens);
    }
    if let Some(error) = &state.guides_error {
        if state.guides.is_empty() {
            return text(error.clone()).size(12).style(text_color(theme::ON_SURFACE_VARIANT)).into();
        }
    }
    if state.guides.is_empty() {
        return text("No guides yet for this game.").size(12).style(text_color(theme::ON_SURFACE_VARIANT)).into();
    }
    let cards: Vec<Element<'a, Message>> = state
        .guides
        .iter()
        .map(|guide| {
            let image_el: Element<'a, Message> = match state.images.get(&guide.image_url).map(|path| state.art.file(path)) {
                Some(handle) => image(handle)
                    .width(Length::Fill)
                    .height(Length::Fixed(100.0))
                    .content_fit(ContentFit::Cover)
                    .border_radius(10.0)
                    .into(),
                None => placeholder(Length::Fill, 100.0),
            };
            let content = column![
                image_el,
                text(guide.title.clone()).size(13).font(medium()).width(Length::Fill),
                text(format!("by {}", guide.author))
                    .size(11)
                    .style(text_color(theme::ON_SURFACE_VARIANT)),
            ]
            .spacing(6)
            .width(Length::Fill);
            AnimatedButton::new(content)
                .width(Length::Fill)
                .padding(10)
                .clip_radius(20.0)
                .on_press(Message::OpenUrl(guide.url.clone()))
                .style(theme::button_style::card)
                .into()
        })
        .collect();
    listing_grid(cards)
}

fn news_block<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let mut body: Vec<Element<'a, Message>> = Vec::new();
    if state.news_loading && state.news.is_empty() {
        body.push(loading("Loading news…", tokens));
    } else if let Some(error) = &state.news_error {
        body.push(text(error.clone()).size(13).style(text_color(theme::ERROR)).width(Length::Fill).into());
    } else if state.news.is_empty() {
        body.push(text("No news yet.").size(13).style(text_color(theme::ON_SURFACE_VARIANT)).into());
    } else {
        for (index, item) in state.news.iter().enumerate() {
            if index > 0 {
                body.push(divider());
            }
            let mut post: Vec<Element<'a, Message>> = vec![
                text(item.title.clone()).size(14).font(medium()).width(Length::Fill).into(),
            ];
            let mut meta_parts: Vec<String> = Vec::new();
            if !item.author.trim().is_empty() {
                meta_parts.push(item.author.trim().to_string());
            }
            let date = format_date(item.date_unix);
            if !date.is_empty() {
                meta_parts.push(date);
            }
            if !meta_parts.is_empty() {
                post.push(
                    text(meta_parts.join(" · "))
                        .size(11)
                        .style(text_color(theme::ON_SURFACE_VARIANT))
                        .into(),
                );
            }
            let contents = shorten(&item.contents, 700);
            if !contents.is_empty() {
                post.push(text(contents).size(13).width(Length::Fill).into());
            }
            if !item.url.is_empty() {
                post.push(
                    AnimatedButton::new(text("Read more").size(13))
                        .padding(theme::padding4(4.0, 6.0, 4.0, 6.0))
                        .clip_radius(theme::PILL)
                        .on_press(Message::OpenUrl(item.url.clone()))
                        .style(theme::button_style::text(tokens))
                        .into(),
                );
            }
            body.push(column(post).spacing(5).width(Length::Fill).into());
        }
    }
    column(body).spacing(10).width(Length::Fill).into()
}

fn reviews_block<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let mut body: Vec<Element<'a, Message>> = Vec::new();
    if state.reviews_loading && state.reviews.is_none() {
        body.push(loading("Loading reviews…", tokens));
    } else if let Some(error) = &state.reviews_error {
        body.push(text(error.clone()).size(13).style(text_color(theme::ERROR)).width(Length::Fill).into());
    } else if let Some(reviews) = &state.reviews {
        if let Some(summary) = &reviews.summary {
            body.push(summary_row(summary, tokens));
        }
        if reviews.reviews.is_empty() {
            body.push(
                text("This game has no written reviews yet.")
                    .size(13)
                    .style(text_color(theme::ON_SURFACE_VARIANT))
                    .into(),
            );
        }
        for (index, review) in reviews.reviews.iter().enumerate() {
            if index > 0 {
                body.push(divider());
            }
            body.push(review_item(review));
        }
    }
    column(body).spacing(10).width(Length::Fill).into()
}

fn summary_row<'a>(summary: &StoreReviewSummary, tokens: Tokens) -> Element<'a, Message> {
    row![
        column![
            text(summary.score_desc.clone()).size(18).font(medium()),
            text(format!(
                "{} of {} reviews are positive",
                summary.total_positive, summary.total_reviews
            ))
            .size(12)
            .style(text_color(theme::ON_SURFACE_VARIANT)),
        ]
        .spacing(2)
        .width(Length::Fill),
        chip(format!("{}% positive", summary.positive_percent()), theme::Role::Success, tokens),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into()
}

fn review_item<'a>(review: &StoreReview) -> Element<'a, Message> {
    let (thumb, color, label) = if review.recommended {
        (icons::THUMB_UP, theme::SUCCESS, "Recommended")
    } else {
        (icons::THUMB_DOWN, theme::ERROR, "Not recommended")
    };
    let badge = container(icon(thumb, 18.0, move |_t| color))
        .width(Length::Fixed(36.0))
        .height(Length::Fixed(36.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_t: &Theme| container::Style {
            background: Some(Background::Color(theme::with_alpha(color, 0.14))),
            border: Border { radius: 18.0.into(), ..Border::default() },
            ..container::Style::default()
        });
    let mut lines: Vec<Element<'a, Message>> = Vec::new();
    lines.push(
        text(format!("{label} · {}", playtime_text(review.playtime_minutes)))
            .size(12)
            .font(medium())
            .style(text_color(color))
            .into(),
    );
    if !review.text.is_empty() {
        let review_text = shorten(&review.text, 900);
        lines.push(text(review_text).size(13).width(Length::Fill).into());
    }
    let mut footer: Vec<String> = Vec::new();
    if review.votes_up > 0 {
        footer.push(format!("{} people found this helpful", review.votes_up));
    }
    let date = format_date(review.timestamp);
    if !date.is_empty() {
        footer.push(date);
    }
    if !footer.is_empty() {
        lines.push(
            text(footer.join(" · "))
                .size(11)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .into(),
        );
    }
    row![badge, column(lines).spacing(5).width(Length::Fill)]
        .spacing(12)
        .align_y(Alignment::Start)
        .width(Length::Fill)
        .into()
}

fn capsule_img<'a>(state: &'a State, url: &str, tokens: Tokens) -> Element<'a, Message> {
    match state.images.get(url).map(|path| state.art.file(path)) {
        Some(handle) => image(handle)
            .width(Length::Fill)
            .height(Length::Fixed(150.0))
            .content_fit(ContentFit::Cover)
            .border_radius(16.0)
            .into(),
        // A download that failed (Steam has no image, or it is not an image)
        // gets a clear tile instead of a spinner that never stops.
        None if state.images_failed.contains(url) || url.trim().is_empty() => container(icon(
            icons::STORE,
            26.0,
            move |_t| theme::ON_SURFACE_VARIANT,
        ))
        .width(Length::Fill)
        .height(Length::Fixed(150.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .clip(true)
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(theme::SURFACE_HIGH)),
            border: Border {
                radius: 16.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into(),
        None => loading_box(Length::Fill, 150.0, tokens),
    }
}

fn loading_box<'a>(width: Length, height: f32, tokens: Tokens) -> Element<'a, Message> {
    container(Spinner::new(20.0, tokens.primary()).track_visible(false).thickness(2.0).view())
        .width(width)
        .height(Length::Fixed(height))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .clip(true)
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(theme::SURFACE_HIGH)),
            border: Border { radius: 16.0.into(), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

/// The big trailer tile: Steam's poster image with a play button. The video
/// opens in the browser (Steam gives no file that the app can play itself).
fn movie_viewer<'a>(
    state: &'a State,
    movie: &'a StoreMovie,
    app_id: u32,
    _tokens: Tokens,
    height: f32,
) -> Element<'a, Message> {
    let target = if movie.video_url.trim().is_empty() {
        page_url(app_id)
    } else {
        movie.video_url.clone()
    };
    let poster: Element<'a, Message> = match state.images.get(&movie.thumbnail).map(|path| state.art.file(path)) {
        Some(handle) => image(handle)
            .width(Length::Fill)
            .height(Length::Fill)
            .content_fit(ContentFit::Cover)
            .into(),
        None => container(theme::space(Length::Fill, Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_t: &Theme| container::Style {
                background: Some(Background::Color(theme::SURFACE_HIGH)),
                ..container::Style::default()
            })
            .into(),
    };
    let play = container(icon(icons::PLAY, 30.0, move |_t| Color::WHITE))
        .width(Length::Fixed(72.0))
        .height(Length::Fixed(72.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(theme::with_alpha(Color::BLACK, 0.62))),
            border: Border { radius: 36.0.into(), ..Border::default() },
            ..container::Style::default()
        });
    let caption = if movie.name.trim().is_empty() {
        "Watch trailer".to_string()
    } else {
        movie.name.trim().to_string()
    };
    let overlay = container(
        column![
            play,
            container(
                text(caption)
                    .size(14)
                    .font(medium())
                    .style(move |_t: &Theme| iced::widget::text::Style { color: Some(Color::WHITE) }),
            )
            .padding(theme::padding4(4.0, 12.0, 4.0, 12.0))
            .style(|_t: &Theme| container::Style {
                background: Some(Background::Color(theme::with_alpha(Color::BLACK, 0.55))),
                border: Border { radius: 10.0.into(), ..Border::default() },
                ..container::Style::default()
            }),
            text("Opens in your browser")
                .size(11)
                .style(move |_t: &Theme| iced::widget::text::Style {
                    color: Some(theme::with_alpha(Color::WHITE, 0.8)),
                }),
        ]
        .spacing(8)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(Alignment::Center)
    .align_y(Alignment::Center);
    let frame = container(stack(vec![poster, overlay.into()]))
        .width(Length::Fill)
        .height(Length::Fixed(height))
        .clip(true)
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(theme::SURFACE_HIGH)),
            border: Border { radius: 24.0.into(), ..Border::default() },
            ..container::Style::default()
        });
    mouse_area(frame).on_press(Message::OpenUrl(target)).into()
}

fn screenshot_viewer<'a>(state: &'a State, shot: &'a StoreScreenshot, tokens: Tokens, height: f32) -> Element<'a, Message> {
    match state.images.get(&shot.full).map(|path| state.art.file(path)) {
        Some(handle) => container(
            image(handle)
                .width(Length::Fill)
                .height(Length::Fixed(height))
                .content_fit(ContentFit::Cover),
        )
        .width(Length::Fill)
        .clip(true)
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(theme::SURFACE_HIGH)),
            border: Border { radius: 24.0.into(), ..Border::default() },
            ..container::Style::default()
        })
        .into(),
        None => loading_box(Length::Fill, height, tokens),
    }
}

fn media_thumb<'a>(
    state: &'a State,
    url: &str,
    index: usize,
    selected: bool,
    is_movie: bool,
    tokens: Tokens,
) -> Element<'a, Message> {
    let thumb: Element<'a, Message> = match state.images.get(url).map(|path| state.art.file(path)) {
        Some(handle) => image(handle)
            .width(Length::Fixed(132.0))
            .height(Length::Fixed(74.0))
            .content_fit(ContentFit::Cover)
            .border_radius(10.0)
            .into(),
        None => container(theme::space(Length::Fixed(132.0), Length::Fixed(74.0)))
            .style(|_t: &Theme| container::Style {
                background: Some(Background::Color(theme::SURFACE_HIGH)),
                border: Border { radius: 10.0.into(), ..Border::default() },
                ..container::Style::default()
            })
            .into(),
    };
    let content: Element<'a, Message> = if is_movie {
        stack(vec![
            thumb,
            container(icon(icons::PLAY, 24.0, move |_t| Color::WHITE))
                .width(Length::Fixed(132.0))
                .height(Length::Fixed(74.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .into(),
        ])
        .into()
    } else {
        thumb
    };
    let border_color = if selected { tokens.primary() } else { Color::TRANSPARENT };
    container(mouse_area(content).on_press(Message::MediaSelect(index)))
        .padding(2)
        .style(move |_t: &Theme| container::Style {
            border: Border {
                color: border_color,
                width: 2.0,
                radius: 14.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

/// The description as clean blocks: headings, paragraphs and one neat bullet
/// per item. Empty lines and lone bullets are skipped.
fn description_view<'a>(description: &str) -> Element<'a, Message> {
    let mut blocks: Vec<Element<'a, Message>> = Vec::new();
    for raw_line in description.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line == "•" {
            continue;
        }
        if let Some(item) = line.strip_prefix('•') {
            let item = item.trim();
            if item.is_empty() {
                continue;
            }
            blocks.push(
                row![
                    text("•").size(13).width(Length::Fixed(10.0)).style(text_color(theme::ON_SURFACE_VARIANT)),
                    text(item.to_string()).size(13).width(Length::Fill),
                ]
                .spacing(4)
                .align_y(Alignment::Start)
                .width(Length::Fill)
                .into(),
            );
        } else if line.ends_with(':') && line.chars().count() <= 64 {
            blocks.push(text(line.to_string()).size(14).font(medium()).into());
        } else {
            blocks.push(text(line.to_string()).size(13).width(Length::Fill).into());
        }
    }
    column(blocks).spacing(9).width(Length::Fill).into()
}

/// System requirements as clean rows: the label (OS, Memory, …) on the left
/// and the value on the right.
fn requirements_view<'a>(requirements: &str) -> Element<'a, Message> {
    let mut rows: Vec<Element<'a, Message>> = Vec::new();
    for raw_line in requirements.lines() {
        let line = raw_line.trim().trim_start_matches('•').trim();
        if line.is_empty() {
            continue;
        }
        if let Some((label, value)) = line.split_once(':') {
            let label = label.trim();
            let value = value.trim();
            if !label.is_empty() && !value.is_empty() && label.chars().count() <= 26 {
                rows.push(
                    row![
                        text(label.to_string())
                            .size(12)
                            .style(text_color(theme::ON_SURFACE_VARIANT))
                            .width(Length::Fixed(140.0)),
                        text(value.to_string()).size(13).width(Length::Fill),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Start)
                    .width(Length::Fill)
                    .into(),
                );
                continue;
            }
        }
        rows.push(text(line.to_string()).size(13).width(Length::Fill).into());
    }
    column(rows).spacing(6).width(Length::Fill).into()
}

fn activate_dialog<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let close = AnimatedButton::new(icon(icons::CLOSE, 18.0, theme::color::muted))
        .width(Length::Fixed(36.0))
        .height(Length::Fixed(36.0))
        .padding(0)
        .clip_radius(theme::PILL)
        .on_press(Message::ActivateClose)
        .style(theme::button_style::icon);
    let title_row = row![
        column![
            text("Activate a Product on Steam").size(20).font(medium()),
            text("Enter your Steam product key (CD key).").size(12).style(text_color(theme::ON_SURFACE_VARIANT)),
        ]
        .spacing(3)
        .width(Length::Fill),
        close,
    ]
    .spacing(10)
    .align_y(Alignment::Start);

    let input = text_input("XXXXX-XXXXX-XXXXX-XXXXX", &state.activate_key)
        .on_input(Message::ActivateInput)
        .on_submit(Message::ActivateSubmit)
        .padding(theme::padding4(13.0, 14.0, 13.0, 14.0))
        .size(14)
        .width(Length::Fill)
        .style(theme::input_style::normal(tokens));

    let mut children: Vec<Element<'a, Message>> = vec![title_row.into(), input.into()];
    if let Some((ok, message)) = &state.activate_feedback {
        let color = if *ok { theme::SUCCESS } else { theme::ERROR };
        children.push(
            container(
                text(message.clone())
                    .size(12)
                    .style(text_color(color))
                    .width(Length::Fill),
            )
            .width(Length::Fill)
            .padding(theme::padding4(10.0, 12.0, 10.0, 12.0))
            .style(move |_t: &Theme| container::Style {
                background: Some(Background::Color(theme::with_alpha(color, 0.12))),
                border: Border { radius: 12.0.into(), ..Border::default() },
                ..container::Style::default()
            })
            .into(),
        );
    }

    let can_submit = !state.activate_key.trim().is_empty() && !state.activate_busy;
    let activate_content: Element<'a, Message> = if state.activate_busy {
        row![
            Spinner::new(15.0, tokens.on_primary()).track_visible(false).thickness(2.0).view(),
            text("Activating…").size(14),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    } else {
        text("Activate").size(14).font(medium()).into()
    };
    let activate_btn = AnimatedButton::new(activate_content)
        .padding(theme::padding4(10.0, 22.0, 10.0, 22.0))
        .clip_radius(theme::PILL)
        .on_press_maybe(if can_submit { Some(Message::ActivateSubmit) } else { None })
        .disabled(!can_submit)
        .style(theme::button_style::filled(tokens));
    let cancel_btn = AnimatedButton::new(text("Cancel").size(14))
        .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
        .clip_radius(theme::PILL)
        .on_press(Message::ActivateClose)
        .style(theme::button_style::tonal(tokens));
    children.push(
        row![theme::space(Length::Fill, Length::Shrink), cancel_btn, activate_btn]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
    );
    column(children).spacing(14).width(Length::Fill).into()
}

// -- small view helpers -------------------------------------------------------

fn medium() -> iced::Font {
    iced::Font { weight: iced::font::Weight::Medium, ..iced::Font::DEFAULT }
}

fn text_color(color: Color) -> impl Fn(&Theme) -> iced::widget::text::Style {
    move |_t: &Theme| iced::widget::text::Style { color: Some(color) }
}

fn chip<'a>(label: impl Into<String>, role: theme::Role, tokens: Tokens) -> Element<'a, Message> {
    let style = theme::chip_style(role, tokens);
    container(text(label.into()).size(11).font(medium()))
        .height(Length::Fixed(22.0))
        .padding([0, 8])
        .align_y(Alignment::Center)
        .style(move |t: &Theme| style(t))
        .into()
}

fn placeholder<'a>(width: Length, height: f32) -> Element<'a, Message> {
    container(theme::space(width, Length::Fixed(height)))
        .clip(true)
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(theme::SURFACE_HIGH)),
            border: Border { radius: 10.0.into(), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

fn loading<'a>(label: &'static str, tokens: Tokens) -> Element<'a, Message> {
    container(
        row![
            Spinner::new(20.0, tokens.primary()).view(),
            text(label).size(13).style(text_color(theme::ON_SURFACE_VARIANT)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(36.0, 0.0, 36.0, 0.0))
    .align_x(Alignment::Center)
    .into()
}

fn empty_note<'a>(message: &str, tokens: Tokens) -> Element<'a, Message> {
    let icon_color = tokens.primary();
    container(
        column![
            icon(icons::STORE, 30.0, move |_t| icon_color),
            text(message.to_string())
                .size(13)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .width(Length::Fill)
                .align_x(Alignment::Center),
        ]
        .spacing(10)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(38.0, 20.0, 38.0, 20.0))
    .align_x(Alignment::Center)
    .style(theme::surface::card)
    .into()
}

fn error_box<'a>(message: &str, action: &'static str, on_press: Message, tokens: Tokens) -> Element<'a, Message> {
    let retry = AnimatedButton::new(text(action).size(13))
        .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
        .clip_radius(theme::PILL)
        .on_press(on_press)
        .style(theme::button_style::tonal(tokens));
    container(
        column![
            text(message.to_string())
                .size(13)
                .style(text_color(theme::ERROR))
                .width(Length::Fill),
            container(retry).width(Length::Fill).align_x(Alignment::End),
        ]
        .spacing(10)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(16.0, 18.0, 16.0, 18.0))
    .style(theme::surface::card)
    .into()
}

fn section_card<'a>(title: impl Into<String>, body: Element<'a, Message>, _tokens: Tokens) -> Element<'a, Message> {
    container(
        column![
            text(title.into()).size(18).font(medium()),
            body,
        ]
        .spacing(12)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(20.0, 22.0, 22.0, 22.0))
    .style(surface_style(24.0))
    .into()
}

fn divider<'a>() -> Element<'a, Message> {
    container(theme::space(Length::Fill, Length::Fixed(1.0)))
        .width(Length::Fill)
        .style(theme::surface::divider)
        .into()
}

fn playtime_text(minutes: u32) -> String {
    if minutes == 0 {
        "No playtime recorded".to_string()
    } else if minutes < 60 {
        format!("{minutes} min on record")
    } else {
        format!("{:.1} hrs on record", minutes as f32 / 60.0)
    }
}

fn format_date(unix: u64) -> String {
    if unix == 0 {
        return String::new();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    if now <= unix {
        return "Today".to_string();
    }
    let days = (now - unix) / 86_400;
    match days {
        0 => "Today".to_string(),
        1 => "Yesterday".to_string(),
        days if days < 30 => format!("{days} days ago"),
        days if days < 365 => format!("{} months ago", days / 30),
        days => format!("{} years ago", days / 365),
    }
}

fn shorten(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(max_chars).collect();
    if let Some(pos) = cut.rfind(' ') {
        if pos > max_chars / 2 {
            cut.truncate(pos);
        }
    }
    cut.push('…');
    cut
}
