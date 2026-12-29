mod api;
mod cache;
mod clean;
mod country;
mod licenses;
mod model;
mod wishlist;

use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use steam_cm::network::{self, NetworkConfig};

pub use api::{
    browse_params, browse_params_for, fetch_browse_page, fetch_details, fetch_featured, fetch_guides, fetch_listings,
    fetch_more_like, fetch_news, fetch_reviews, fetch_search, fetch_search_page, format_money, parse_guides,
    parse_more_like_ids, SEARCH_PAGE_SIZE,
};
pub use cache::{clear as clear_cache, default_cache_dir, fetch_image, ImageCache};
pub use clean::{clean_text, truncate_chars};
pub use country::{
    country, currency, currency_of, default_country, find_country, normalize_country, set_country, store_countries,
    StoreCountry,
};
pub use licenses::{
    eresult_text, purchase_result_text, register_key, request_free_license, FreeLicenseOutcome, KeyOutcome,
};
pub use model::*;
pub use wishlist::{add_to_wishlist, fetch_wishlist, remove_from_wishlist, WishlistError};

fn build_store_client(config: &NetworkConfig) -> reqwest::Client {
    let builder = match network::apply_http_config(reqwest::Client::builder(), config) {
        Ok(builder) => builder,
        Err(_) => reqwest::Client::builder(),
    };
    builder
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) RustySteam/0.1")
        .timeout(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(8))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

pub fn client() -> reqwest::Client {
    static CLIENT: OnceLock<RwLock<(NetworkConfig, reqwest::Client)>> = OnceLock::new();
    let config = network::active_config();
    let cell = CLIENT.get_or_init(|| {
        let initial = build_store_client(&config);
        RwLock::new((config.clone(), initial))
    });
    if let Ok(guard) = cell.read() {
        if guard.0 == config {
            return guard.1.clone();
        }
    }
    let client = build_store_client(&config);
    match cell.write() {
        Ok(mut guard) => *guard = (config, client.clone()),
        Err(poisoned) => *poisoned.into_inner() = (config, client.clone()),
    }
    client
}

pub fn store_page_url(app_id: u32) -> String {
    format!("https://store.steampowered.com/app/{app_id}/")
}
