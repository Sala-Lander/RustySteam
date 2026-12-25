//! Background jobs for the native Store: public HTTP calls and CM calls
//! (wishlist, free licences, product keys) using `steam-store`.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use steam_session::{LoggedOnSession, RawMessage, SessionError};
use steam_store::{self, StoreBrowseBy, StoreEvent, StoreWishlist};
use tokio::sync::mpsc;

use crate::library;

/// One Store HTTP job. These do not need the Steam session.
pub enum StoreHttpJob {
    Featured,
    /// One page of a Store search, starting at `start`.
    Search { query: String, start: usize },
    /// One page of a browse list (genre, tag or category).
    Browse { filter: StoreBrowseBy, start: usize },
    Details(u32),
    News(u32),
    Reviews(u32),
    MoreLike(u32),
    Guides(u32),
    /// Store cards for a set of apps (a wishlist page or a new wishlist game).
    Listings(Vec<u32>),
}

pub type StoreFuture = Pin<Box<dyn Future<Output = StoreEvent> + Send>>;

/// How many Store / Workshop preview images download at the same time.
const IMAGE_WORKERS: usize = 6;

/// Download preview images for the Store and Workshop screens with a small
/// worker pool, so a grid of previews fills in a few seconds instead of one
/// image at a time. Results go to `done` as `(url, result)`. Runs until the
/// URL channel is closed.
pub async fn image_worker(
    mut urls: mpsc::UnboundedReceiver<String>,
    done: mpsc::UnboundedSender<(String, Result<PathBuf, String>)>,
) {
    let mut jobs = tokio::task::JoinSet::new();
    loop {
        while jobs.len() < IMAGE_WORKERS {
            match urls.try_recv() {
                Ok(url) => {
                    jobs.spawn(async move {
                        let result = steam_store::fetch_image(&url).await;
                        (url, result)
                    });
                }
                Err(_) => break,
            }
        }
        if jobs.is_empty() {
            match urls.recv().await {
                Some(url) => {
                    jobs.spawn(async move {
                        let result = steam_store::fetch_image(&url).await;
                        (url, result)
                    });
                }
                None => break,
            }
            continue;
        }
        tokio::select! {
            joined = jobs.join_next() => {
                if let Some(Ok((url, result))) = joined {
                    let _ = done.send((url, result));
                }
            }
            next = urls.recv() => {
                match next {
                    Some(url) => {
                        jobs.spawn(async move {
                            let result = steam_store::fetch_image(&url).await;
                            (url, result)
                        });
                    }
                    None => break,
                }
            }
        }
    }
    // Let the images that are already downloading finish.
    while let Some(joined) = jobs.join_next().await {
        if let Ok((url, result)) = joined {
            let _ = done.send((url, result));
        }
    }
}

/// Run one HTTP job and turn its result into a [`StoreEvent`].
pub async fn run_http(job: StoreHttpJob) -> StoreEvent {
    match job {
        StoreHttpJob::Featured => StoreEvent::Featured(steam_store::fetch_featured().await),
        StoreHttpJob::Search { query, start } => {
            let result = steam_store::fetch_search_page(&query, start, steam_store::SEARCH_PAGE_SIZE).await;
            StoreEvent::Search { query, start, result }
        }
        StoreHttpJob::Browse { filter, start } => {
            let result = steam_store::fetch_browse_page(&filter, start, steam_store::SEARCH_PAGE_SIZE).await;
            StoreEvent::Browse { filter, start, result }
        }
        StoreHttpJob::Details(app_id) => {
            let result = steam_store::fetch_details(app_id).await;
            StoreEvent::Details { app_id, result: Box::new(result) }
        }
        StoreHttpJob::MoreLike(app_id) => {
            let result = steam_store::fetch_more_like(app_id).await;
            StoreEvent::MoreLike { app_id, result }
        }
        StoreHttpJob::Guides(app_id) => {
            let result = steam_store::fetch_guides(app_id).await;
            StoreEvent::Guides { app_id, result }
        }
        StoreHttpJob::News(app_id) => {
            let result = steam_store::fetch_news(app_id).await;
            StoreEvent::News { app_id, result }
        }
        StoreHttpJob::Reviews(app_id) => {
            let result = steam_store::fetch_reviews(app_id).await;
            StoreEvent::Reviews { app_id, result }
        }
        StoreHttpJob::Listings(app_ids) => {
            let result = steam_store::fetch_listings(&app_ids).await;
            StoreEvent::Listings { result }
        }
    }
}

/// One Store job that uses the CM session.
#[derive(Debug, Clone)]
pub enum StoreCmJob {
    WishlistLoad,
    WishlistAdd(u32),
    WishlistRemove(u32),
    ClaimFree(u32),
    RegisterKey(String),
}

/// What a CM Store job produced.
pub enum StoreCmOutcome {
    Wishlist(StoreWishlist),
    WishlistAdded { app_id: u32 },
    WishlistRemoved { app_id: u32 },
    /// A wishlist action failed. `app_id` is `None` for a full wishlist load.
    Failed { app_id: Option<u32>, message: String },
    FreeLicense { app_id: u32, granted: bool, failed: Option<String> },
    RegisterKey { success: bool, message: String },
}

/// The end of one CM Store job: the session goes back to the actor, with
/// any unsolicited pushes that arrived in the meantime.
pub struct StoreCmEnd {
    pub session: Option<LoggedOnSession>,
    pub outcome: StoreCmOutcome,
    pub pushes: Vec<RawMessage>,
    pub dead: bool,
}

/// How many wishlist cards the backend asks for with the first page.
pub const WISHLIST_CARD_LIMIT: usize = 24;

pub async fn run_cm(
    mut session: LoggedOnSession,
    steam_id: u64,
    refresh_token: Option<String>,
    job: StoreCmJob,
) -> StoreCmEnd {
    let mut dead = false;
    let outcome = match job {
        StoreCmJob::WishlistLoad => {
            let token = refresh_token.as_deref().unwrap_or("");
            match steam_store::fetch_wishlist(&mut session, steam_id, token).await {
                Ok(ids) => StoreCmOutcome::Wishlist(StoreWishlist {
                    app_ids: ids,
                    cards: Vec::new(),
                    error: None,
                }),
                Err(error) => {
                    if let steam_store::WishlistError::Session(error) = &error {
                        dead = library::session_dead(error);
                    }
                    StoreCmOutcome::Failed {
                        app_id: None,
                        message: wishlist_message(&error),
                    }
                }
            }
        }
        StoreCmJob::WishlistAdd(app_id) => match steam_store::add_to_wishlist(&mut session, app_id).await {
            Ok(()) => StoreCmOutcome::WishlistAdded { app_id },
            Err(error) => {
                dead = library::session_dead(&error);
                StoreCmOutcome::Failed {
                    app_id: Some(app_id),
                    message: session_message(&error),
                }
            }
        },
        StoreCmJob::WishlistRemove(app_id) => match steam_store::remove_from_wishlist(&mut session, app_id).await {
            Ok(()) => StoreCmOutcome::WishlistRemoved { app_id },
            Err(error) => {
                dead = library::session_dead(&error);
                StoreCmOutcome::Failed {
                    app_id: Some(app_id),
                    message: session_message(&error),
                }
            }
        },
        StoreCmJob::ClaimFree(app_id) => match steam_store::request_free_license(&mut session, app_id).await {
            Ok(result) => StoreCmOutcome::FreeLicense {
                app_id,
                granted: result.granted,
                failed: result.error,
            },
            Err(error) => {
                dead = library::session_dead(&error);
                StoreCmOutcome::FreeLicense {
                    app_id,
                    granted: false,
                    failed: Some(session_message(&error)),
                }
            }
        },
        StoreCmJob::RegisterKey(key) => match steam_store::register_key(&mut session, &key).await {
            Ok(result) => StoreCmOutcome::RegisterKey {
                success: result.success,
                message: result.message,
            },
            Err(error) => {
                dead = library::session_dead(&error);
                StoreCmOutcome::RegisterKey {
                    success: false,
                    message: session_message(&error),
                }
            }
        },
    };
    let pushes = session.take_unsolicited();
    StoreCmEnd {
        session: if dead { None } else { Some(session) },
        outcome,
        pushes,
        dead,
    }
}

fn wishlist_message(error: &steam_store::WishlistError) -> String {
    match error {
        steam_store::WishlistError::Session(error) => session_message(error),
        steam_store::WishlistError::Message(message) => message.clone(),
    }
}

fn session_message(error: &SessionError) -> String {
    match error {
        SessionError::ServiceMethodFailed { eresult, .. } => {
            format!("Steam refused the request: {} (EResult {eresult}).", steam_store::eresult_text(*eresult))
        }
        SessionError::Timeout => "Steam did not answer in time. Try again.".to_string(),
        SessionError::UnexpectedReply { .. } => "Steam sent an unexpected answer. Try again.".to_string(),
        _ => "Connection to Steam was lost. Try again.".to_string(),
    }
}
