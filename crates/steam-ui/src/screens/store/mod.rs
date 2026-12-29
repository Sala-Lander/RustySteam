mod api;
mod state;
mod view;

use crate::data::model::StoreBrowseBy;

pub use api::page_url;
pub use state::State;
pub use view::view;

const MAX_SCREENSHOTS: usize = 10;

const WISHLIST_PAGE: usize = 24;

const MAX_STORE_IMAGES: usize = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Browse,
    Detail,
}

pub struct Applied {

    pub image_urls: Vec<String>,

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

    BrowseFilter(StoreBrowseBy),

    BrowseShowMore,

    BrowseRetry,
    Back,
    WishlistToggle(u32),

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

    MediaSelect(usize),
}
