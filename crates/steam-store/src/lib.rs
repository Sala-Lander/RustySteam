//! Native Steam Store logic for RustySteam.
//!
//! This crate owns everything the Store needs that is not UI:
//! * public Store JSON endpoints (search, browse by genre/tag/category,
//!   featured categories, app details, "More like this", news, reviews and
//!   Community guides) in [`api`];
//! * a memory + disk image cache in [`cache`] (`%APPDATA%\RustySteam\cache\store`
//!   on Windows);
//! * cleaning BBCode/HTML into readable text in [`clean`];
//! * the wishlist (Web API + unified protobuf service `Wishlist`) in [`wishlist`];
//! * free licences and Steam key activation over the CM connection in [`licenses`].

mod api;
mod cache;
mod clean;
mod licenses;
mod model;
mod wishlist;

use std::sync::OnceLock;
use std::time::Duration;

pub use api::{
    browse_params, fetch_browse_page, fetch_details, fetch_featured, fetch_guides, fetch_listings, fetch_more_like,
    fetch_news, fetch_reviews, fetch_search, fetch_search_page, format_money, parse_guides, parse_more_like_ids,
    SEARCH_PAGE_SIZE,
};
pub use cache::{clear as clear_cache, default_cache_dir, fetch_image, ImageCache};
pub use clean::{clean_text, truncate_chars};
pub use licenses::{
    eresult_text, purchase_result_text, register_key, request_free_license, FreeLicenseOutcome, KeyOutcome,
};
pub use model::*;
pub use wishlist::{add_to_wishlist, fetch_wishlist, remove_from_wishlist, WishlistError};

/// Shared HTTP client for all Store requests.
pub fn client() -> reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) RustySteam/0.1")
                .timeout(Duration::from_secs(15))
                .connect_timeout(Duration::from_secs(8))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new())
        })
        .clone()
}

/// The Store page of an app in the default browser.
pub fn store_page_url(app_id: u32) -> String {
    format!("https://store.steampowered.com/app/{app_id}/")
}
