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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StorePlatforms {
    pub windows: bool,
    pub mac: bool,
    pub linux: bool,
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreScreenshot {
    pub thumbnail: String,
    pub full: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreMovie {
    pub name: String,
    pub thumbnail: String,

    pub video_url: String,
}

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

    pub hero_image: String,
    pub screenshots: Vec<StoreScreenshot>,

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

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoreSearch {

    pub total: u32,
    pub items: Vec<StoreListing>,

    pub next_start: usize,
}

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

    pub fn label(&self) -> String {
        match self {
            StoreBrowseBy::Genre(name) | StoreBrowseBy::Tag { name, .. } | StoreBrowseBy::Category { name, .. } => {
                name.clone()
            }
        }
    }

    pub fn query_param(&self) -> (&'static str, String) {
        match self {
            StoreBrowseBy::Genre(name) => ("genre", name.clone()),
            StoreBrowseBy::Tag { id, .. } => ("tags", id.to_string()),
            StoreBrowseBy::Category { id, .. } => ("category2", id.to_string()),
        }
    }
}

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

pub const STORE_CATEGORIES: &[(u32, &str)] = &[
    (2, "Single-player"),
    (1, "Multi-player"),
    (9, "Co-op"),
    (38, "Online Co-op"),
    (22, "Steam Achievements"),
];

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoreGuide {
    pub title: String,
    pub url: String,
    pub author: String,
    pub image_url: String,
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreNewsItem {
    pub title: String,
    pub url: String,
    pub author: String,
    pub date_unix: u64,
    pub contents: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoreReviewSummary {
    pub score_desc: String,
    pub total_positive: u32,
    pub total_negative: u32,
    pub total_reviews: u32,
    pub review_score: u32,
}

impl StoreReviewSummary {

    pub fn positive_percent(&self) -> u32 {
        let total = self.total_positive.saturating_add(self.total_negative);
        if total == 0 {
            return 0;
        }
        ((self.total_positive as u64 * 100 + total as u64 / 2) / total as u64) as u32
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreReview {
    pub recommended: bool,
    pub playtime_minutes: u32,
    pub text: String,
    pub timestamp: u64,
    pub votes_up: u32,
    pub votes_down: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoreReviews {
    pub summary: Option<StoreReviewSummary>,
    pub reviews: Vec<StoreReview>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoreWishlist {
    pub app_ids: Vec<u32>,
    pub cards: Vec<StoreListing>,
    pub error: Option<String>,
}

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

    Browse {
        filter: StoreBrowseBy,
        start: usize,
        result: Result<StoreSearch, String>,
    },

    MoreLike {
        app_id: u32,
        result: Result<Vec<StoreListing>, String>,
    },

    Guides {
        app_id: u32,
        result: Result<Vec<StoreGuide>, String>,
    },
    Image {
        url: String,
        path: Option<String>,
    },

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
