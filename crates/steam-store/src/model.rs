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

/// One trailer of a game page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreMovie {
    pub name: String,
    pub thumbnail: String,
    /// A video file the browser can play (mp4 or webm). Empty when Steam
    /// only gives a stream link; the app then opens the Store page.
    pub video_url: String,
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
    /// Large background image for the top of the game page.
    pub hero_image: String,
    pub screenshots: Vec<StoreScreenshot>,
    /// Trailers, in Steam's order (the first one is shown first).
    pub movies: Vec<StoreMovie>,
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

/// Result of one page of a Store search or browse list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoreSearch {
    /// Total number of results Steam reports for the search.
    pub total: u32,
    pub items: Vec<StoreListing>,
    /// Start index of the next page. Equal to `total` when there is no next page.
    pub next_start: usize,
}

/// Browse the Store by genre, tag or category instead of a search term.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreBrowseBy {
    Genre(String),
    Tag { id: u32, name: String },
    Category { id: u32, name: String },
}

impl StoreBrowseBy {
    pub fn genre(name: &str) -> Self {
        StoreBrowseBy::Genre(name.to_string())
    }

    pub fn tag(id: u32, name: &str) -> Self {
        StoreBrowseBy::Tag { id, name: name.to_string() }
    }

    pub fn category(id: u32, name: &str) -> Self {
        StoreBrowseBy::Category { id, name: name.to_string() }
    }

    /// Text shown on the heading and on the browse chip.
    pub fn label(&self) -> String {
        match self {
            StoreBrowseBy::Genre(name) | StoreBrowseBy::Tag { name, .. } | StoreBrowseBy::Category { name, .. } => {
                name.clone()
            }
        }
    }

    /// The Steam `search/results` query parameter for this choice.
    pub fn query_param(&self) -> (&'static str, String) {
        match self {
            StoreBrowseBy::Genre(name) => ("genre", name.clone()),
            StoreBrowseBy::Tag { id, .. } => ("tags", id.to_string()),
            StoreBrowseBy::Category { id, .. } => ("category2", id.to_string()),
        }
    }
}

/// Store genres offered on the browse panel (Steam's `genre` names).
pub const STORE_GENRES: &[&str] = &[
    "Action",
    "Adventure",
    "Casual",
    "Indie",
    "Massively Multiplayer",
    "Racing",
    "RPG",
    "Simulation",
    "Sports",
    "Strategy",
    "Early Access",
    "Free to Play",
];

/// Popular Store tags (Steam tag ids).
pub const STORE_TAGS: &[(u32, &str)] = &[
    (492, "Indie"),
    (19, "Action"),
    (21, "Adventure"),
    (597, "Casual"),
    (4182, "Singleplayer"),
    (599, "Simulation"),
    (9, "Strategy"),
    (122, "RPG"),
    (3871, "2D"),
    (493, "Early Access"),
    (1742, "Story Rich"),
    (3859, "Multiplayer"),
    (113, "Free to Play"),
    (1684, "Fantasy"),
    (3964, "Pixel Graphics"),
    (3839, "First-Person"),
];

/// Feature categories offered on the browse panel (Steam `category2` ids).
pub const STORE_CATEGORIES: &[(u32, &str)] = &[
    (2, "Single-player"),
    (1, "Multi-player"),
    (9, "Co-op"),
    (38, "Online Co-op"),
    (22, "Steam Achievements"),
];

/// One Steam Community guide of a game.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoreGuide {
    pub title: String,
    pub url: String,
    pub author: String,
    pub image_url: String,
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
        // Boxed: the details are much larger than the other events.
        result: Box<Result<StoreGameDetails, String>>,
    },
    News {
        app_id: u32,
        result: Result<Vec<StoreNewsItem>, String>,
    },
    Reviews {
        app_id: u32,
        result: Result<StoreReviews, String>,
    },
    /// One page of a browse list (genre, tag or category).
    Browse {
        filter: StoreBrowseBy,
        start: usize,
        result: Result<StoreSearch, String>,
    },
    /// Games Steam recommends to players of this game ("More like this").
    MoreLike {
        app_id: u32,
        result: Result<Vec<StoreListing>, String>,
    },
    /// Steam Community guides of a game.
    Guides {
        app_id: u32,
        result: Result<Vec<StoreGuide>, String>,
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
