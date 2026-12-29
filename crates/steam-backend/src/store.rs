use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use steam_session::{LoggedOnSession, RawMessage, SessionError};
use steam_store::{self, StoreBrowseBy, StoreEvent, StoreWishlist};
use tokio::sync::mpsc;

use crate::library;

pub enum StoreHttpJob {
    Featured,

    Search { query: String, start: usize },

    Browse { filter: StoreBrowseBy, start: usize },
    Details(u32),
    News(u32),
    Reviews(u32),
    MoreLike(u32),
    Guides(u32),

    Listings(Vec<u32>),
}

pub type StoreFuture = Pin<Box<dyn Future<Output = StoreEvent> + Send>>;

const IMAGE_WORKERS: usize = 6;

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

    while let Some(joined) = jobs.join_next().await {
        if let Ok((url, result)) = joined {
            let _ = done.send((url, result));
        }
    }
}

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

#[derive(Debug, Clone)]
pub enum StoreCmJob {
    WishlistLoad,
    WishlistAdd(u32),
    WishlistRemove(u32),
    ClaimFree(u32),
    RegisterKey(String),
}

pub enum StoreCmOutcome {
    Wishlist(StoreWishlist),
    WishlistAdded { app_id: u32 },
    WishlistRemoved { app_id: u32 },

    Failed { app_id: Option<u32>, message: String },
    FreeLicense { app_id: u32, granted: bool, failed: Option<String> },
    RegisterKey { success: bool, message: String },
}

pub struct StoreCmEnd {
    pub session: Option<LoggedOnSession>,
    pub outcome: StoreCmOutcome,
    pub pushes: Vec<RawMessage>,
    pub dead: bool,
}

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

use super::*;

impl Actor {

    pub(crate) fn queue_store_http(&mut self, job: store::StoreHttpJob) {
        if self.pending_store_http.len() >= 512 {
            return;
        }
        self.pending_store_http.push_back(job);
        self.start_store_http();
    }

    pub(crate) fn queue_store_image(&mut self, url: String) {
        if url.trim().is_empty() || self.store_images_requested.contains(&url) {
            return;
        }

        self.store_images_requested.insert(url.clone());
        let _ = self.store_image_tx.send(url);
    }

    pub(crate) fn start_store_http(&mut self) {
        if self.store_http_task.is_some() {
            return;
        }
        let Some(job) = self.pending_store_http.pop_front() else {
            return;
        };
        self.store_http_task = Some(Box::pin(store::run_http(job)));
    }

    pub(crate) async fn on_store_image(&mut self, url: String, result: Result<PathBuf, String>) {
        self.store_images_requested.remove(&url);
        let path = match result {
            Ok(path) => path.to_str().map(|text| text.to_string()),
            Err(_) => None,
        };
        self.emit(Event::Store(StoreEvent::Image { url, path })).await;
    }

    pub(crate) async fn on_store_http_end(&mut self, event: StoreEvent) {
        self.store_http_task = None;
        if let StoreEvent::Listings { result: Ok(cards) } = &event {

            for card in cards {
                if self.store_wishlist.app_ids.contains(&card.app_id)
                    && !self.store_wishlist.cards.iter().any(|existing| existing.app_id == card.app_id)
                {
                    self.store_wishlist.cards.push(card.clone());
                }
            }
        }

        let dlc_ids: Vec<u32> = match &event {
            StoreEvent::Details { result, .. } => match result.as_ref() {
                Ok(details) if !details.dlc.is_empty() => details.dlc.clone(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
        self.emit(Event::Store(event)).await;
        if !dlc_ids.is_empty() {
            self.queue_store_http(store::StoreHttpJob::Listings(dlc_ids));
        }
        self.start_store_http();
    }

    pub(crate) fn queue_store_cm(&mut self, job: store::StoreCmJob) {
        if matches!(job, store::StoreCmJob::WishlistLoad) {
            let already = matches!(self.store_cm_running, Some(store::StoreCmJob::WishlistLoad))
                || self
                    .pending_store_cm
                    .iter()
                    .any(|queued| matches!(queued, store::StoreCmJob::WishlistLoad));
            if already {
                return;
            }
        }
        if self.pending_store_cm.len() >= 32 {
            return;
        }
        self.pending_store_cm.push_back(job);
        self.start_store_cm_job();
    }

    pub(crate) fn start_store_cm_job(&mut self) {
        if self.store_cm_task.is_some() || self.session_held() {
            return;
        }
        let Some(job) = self.pending_store_cm.pop_front() else {
            return;
        };
        let Some(session) = self.session.take() else {
            self.pending_store_cm.push_front(job);
            return;
        };
        let steam_id = self.account.as_ref().map(|account| account.steam_id).unwrap_or(0);
        let refresh_token = self.relogin.as_ref().map(|relogin| relogin.refresh_token.clone());
        self.store_cm_running = Some(job.clone());
        self.store_cm_task = Some(Box::pin(store::run_cm(session, steam_id, refresh_token, job)));
    }

    pub(crate) async fn on_store_cm_end(&mut self, end: store::StoreCmEnd) {
        self.store_cm_task = None;
        self.store_cm_running = None;
        let friends_changed = self.apply_pushes(end.pushes);
        if end.dead || end.session.is_none() {
            self.session = None;
            self.on_dead_connection();
        } else if let Some(session) = end.session {
            self.session = Some(session);
        }
        if friends_changed {
            self.emit_friends().await;
        }
        match end.outcome {
            store::StoreCmOutcome::Wishlist(snapshot) => {

                let first_page: Vec<u32> = snapshot
                    .app_ids
                    .iter()
                    .copied()
                    .take(store::WISHLIST_CARD_LIMIT)
                    .collect();
                self.store_wishlist = snapshot.clone();
                self.emit(Event::Store(StoreEvent::Wishlist(snapshot))).await;
                if !first_page.is_empty() {
                    self.queue_store_http(store::StoreHttpJob::Listings(first_page));
                }
            }
            store::StoreCmOutcome::WishlistAdded { app_id } => {
                if !self.store_wishlist.app_ids.contains(&app_id) {
                    self.store_wishlist.app_ids.push(app_id);
                }
                self.store_wishlist.error = None;
                let snapshot = self.store_wishlist.clone();
                self.emit(Event::Store(StoreEvent::Wishlist(snapshot))).await;

                self.queue_store_http(store::StoreHttpJob::Listings(vec![app_id]));
            }
            store::StoreCmOutcome::WishlistRemoved { app_id } => {
                self.store_wishlist.app_ids.retain(|id| *id != app_id);
                self.store_wishlist.cards.retain(|card| card.app_id != app_id);
                self.store_wishlist.error = None;
                let snapshot = self.store_wishlist.clone();
                self.emit(Event::Store(StoreEvent::Wishlist(snapshot))).await;
            }
            store::StoreCmOutcome::Failed { app_id, message } => {
                if app_id.is_none() {
                    self.store_wishlist.error = Some(message.clone());
                }
                self.emit(Event::Store(StoreEvent::WishlistFailed { app_id, message })).await;
            }
            store::StoreCmOutcome::FreeLicense { app_id, granted, failed } => {
                if granted {
                    self.request_library_rebuild();
                }
                self.emit(Event::Store(StoreEvent::FreeLicense { app_id, granted, failed })).await;
            }
            store::StoreCmOutcome::RegisterKey { success, message } => {
                if success {
                    self.request_library_rebuild();
                }
                self.emit(Event::Store(StoreEvent::RegisterKey { success, message })).await;
            }
        }
        self.resume_pending().await;
    }
}
