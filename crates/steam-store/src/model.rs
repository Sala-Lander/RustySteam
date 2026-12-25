//! Shared Store types that cross the backend/UI bridge.

/// A price as the Steam Store reports it. Amounts are in cents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorePrice {
    pub currency: String,
    pub initial: u32,
    pub final_price: u32,
    pub discount_percent: u32,
    pub initial_formatted: String,
    pub final_formatted: String,
}

impl StorePrice {
    pub fn is_free(&self) -> bool {
        self.final_price == 0
    }
}

/// Which platforms a game supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StorePlatforms {
    pub windows: bool,
    pub mac: bool,
    pub linux: bool,
}

/// A game as it appears on a Store card (search, featured, wishlist).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreListing {
    pub app_id: u32,
    pub name: String,
    pub image_url: String,
    pub price: Option<StorePrice>,
}

impl StoreListing {
    pub fn is_free(&self) -> bool {
        self.price.as_ref().map(StorePrice::is_free).unwrap_or(false)
    }
}

/// One screenshot of a game page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreScreenshot {
    pub thumbnail: String,
    pub full: String,
}

/// The full native game page data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreGameDetails {
    pub app_id: u32,
    pub name: String,
    pub is_free: bool,
    pub short_description: String,
    pub description: String,
    pub developers: Vec<String>,
    pub publishers: Vec<String>,
    pub header_image: String,
    pub screenshots: Vec<StoreScreenshot>,
    pub platforms: StorePlatforms,
    pub requirements_minimum: String,
    pub requirements_recommended: String,
    pub price: Option<StorePrice>,
    pub dlc: Vec<u32>,
    pub release_date: String,
    pub coming_soon: bool,
    pub genres: Vec<String>,
}

impl StoreGameDetails {
    pub fn is_free_now(&self) -> bool {
        self.is_free || self.price.as_ref().map(StorePrice::is_free).unwrap_or(false)
    }

    pub fn listing(&self) -> StoreListing {
        StoreListing {
            app_id: self.app_id,
            name: self.name.clone(),
            image_url: self.header_image.clone(),
            price: self.price.clone(),
        }
    }
}

/// Result of one page of a Store search.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoreSearch {
    /// Total number of results Steam reports for the search.
    pub total: u32,
    pub items: Vec<StoreListing>,
    /// Start index of the next page. Equal to `total` when there is no next page.
    pub next_start: usize,
}

/// The featured categories of the Store home page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoreFeatured {
    pub specials: Vec<StoreListing>,
    pub top_sellers: Vec<StoreListing>,
    pub new_releases: Vec<StoreListing>,
    pub coming_soon: Vec<StoreListing>,
}

impl StoreFeatured {
    pub fn is_empty(&self) -> bool {
        self.specials.is_empty() && self.top_sellers.is_empty() && self.new_releases.is_empty() && self.coming_soon.is_empty()
    }
}

/// One news or patch-notes post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreNewsItem {
    pub title: String,
    pub url: String,
    pub author: String,
    pub date_unix: u64,
    pub contents: String,
}

/// Overall review score of a game.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoreReviewSummary {
    pub score_desc: String,
    pub total_positive: u32,
    pub total_negative: u32,
    pub total_reviews: u32,
    pub review_score: u32,
}

impl StoreReviewSummary {
    /// Share of positive reviews as a whole percentage (0..=100).
    pub fn positive_percent(&self) -> u32 {
        let total = self.total_positive.saturating_add(self.total_negative);
        if total == 0 {
            return 0;
        }
        ((self.total_positive as u64 * 100 + total as u64 / 2) / total as u64) as u32
    }
}

/// One user review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreReview {
    pub recommended: bool,
    pub playtime_minutes: u32,
    pub text: String,
    pub timestamp: u64,
    pub votes_up: u32,
    pub votes_down: u32,
}

/// Review score plus the top reviews of a game.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoreReviews {
    pub summary: Option<StoreReviewSummary>,
    pub reviews: Vec<StoreReview>,
}

/// The wishlist of the signed-in account.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoreWishlist {
    pub app_ids: Vec<u32>,
    pub cards: Vec<StoreListing>,
    pub error: Option<String>,
}

/// News from the backend about Store work.
#[derive(Debug, Clone, PartialEq)]
pub enum StoreEvent {
    Featured(Result<StoreFeatured, String>),
    Search {
        query: String,
        start: usize,
        result: Result<StoreSearch, String>,
    },
    Details {
        app_id: u32,
        result: Result<StoreGameDetails, String>,
    },
    News {
        app_id: u32,
        result: Result<Vec<StoreNewsItem>, String>,
    },
    Reviews {
        app_id: u32,
        result: Result<StoreReviews, String>,
    },
    Image {
        url: String,
        path: Option<String>,
    },
    /// Store cards for more wishlist games.
    Listings {
        result: Result<Vec<StoreListing>, String>,
    },
    Wishlist(StoreWishlist),
    WishlistFailed {
        app_id: Option<u32>,
        message: String,
    },
    FreeLicense {
        app_id: u32,
        granted: bool,
        failed: Option<String>,
    },
    RegisterKey {
        success: bool,
        message: String,
    },
}
