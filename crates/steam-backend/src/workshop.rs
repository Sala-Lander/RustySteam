//! Background jobs for Steam Workshop: CM calls (browse, search, subscribed
//! items, subscribe/unsubscribe, download preparation) and the download
//! itself, using `steam-workshop`. The actor methods that drive them live
//! here too.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use steam_session::{LoggedOnSession, RawMessage};
use steam_workshop as ws;
use tokio::sync::mpsc;

use crate::library;
use crate::model::{account_id_from_steam_id, AppId};
use crate::{Actor, Event};

/// "The game is not installed yet" message for Workshop downloads.
pub const INSTALL_FIRST: &str = "Install the game first. Workshop items go into the game's library folder.";
/// "One download at a time" message for Workshop downloads.
pub const ONE_AT_A_TIME: &str = "Another Workshop item is downloading. Wait for it to finish.";

/// One Workshop job that uses the CM session.
#[derive(Debug, Clone)]
pub enum WorkshopCmJob {
    /// Browse or search the Workshop of one app, one page.
    Browse { app_id: AppId, sort: ws::WorkshopSort, search: String, page: u32 },
    /// The account's subscribed items for one app.
    Subscribed { app_id: AppId },
    /// Details of some item ids.
    Details { ids: Vec<u64> },
    /// Subscribe to one item.
    Subscribe { app_id: AppId, item_id: u64 },
    /// Remove one item from the subscriptions.
    Unsubscribe { app_id: AppId, item_id: u64 },
    /// Get the depot key, manifest and server for one download.
    PrepareDownload { app_id: AppId, item: ws::WorkshopItem },
}

/// What a CM Workshop job produced.
pub enum WorkshopCmOutcome {
    Browse { app_id: AppId, page: u32, result: Result<ws::WorkshopPage, String> },
    Subscribed { app_id: AppId, result: Result<ws::WorkshopPage, String> },
    Details { result: Result<Vec<ws::WorkshopItem>, String> },
    Subscription { app_id: AppId, item_id: u64, subscribed: bool, failed: Option<String> },
    DownloadReady { app_id: AppId, item_id: u64, plan: Result<ws::DownloadPlan, String> },
}

/// The end of one CM Workshop job: the session goes back to the actor, with
/// any unsolicited pushes that arrived in the meantime.
pub struct WorkshopCmEnd {
    pub session: Option<LoggedOnSession>,
    pub outcome: WorkshopCmOutcome,
    pub pushes: Vec<RawMessage>,
    pub dead: bool,
}

fn fail(error: ws::WorkshopError, dead: &mut bool) -> String {
    if let ws::WorkshopError::Session(session_error) = &error {
        *dead = library::session_dead(session_error);
    }
    error.user_message()
}

/// Run one CM Workshop job and hand the session back when it is done.
pub async fn run_cm(
    mut session: LoggedOnSession,
    steam_id: u64,
    http: reqwest::Client,
    job: WorkshopCmJob,
) -> WorkshopCmEnd {
    let mut dead = false;
    let outcome = match job {
        WorkshopCmJob::Browse { app_id, sort, search, page } => {
            let result = ws::query_files(&mut session, app_id.0, sort, &search, page)
                .await
                .map_err(|error| fail(error, &mut dead));
            WorkshopCmOutcome::Browse { app_id, page, result }
        }
        WorkshopCmJob::Subscribed { app_id } => {
            let result = ws::fetch_subscribed(&mut session, steam_id, app_id.0)
                .await
                .map_err(|error| fail(error, &mut dead));
            WorkshopCmOutcome::Subscribed { app_id, result }
        }
        WorkshopCmJob::Details { ids } => {
            let result = ws::get_details(&mut session, &ids)
                .await
                .map_err(|error| fail(error, &mut dead));
            WorkshopCmOutcome::Details { result }
        }
        WorkshopCmJob::Subscribe { app_id, item_id } => match ws::subscribe(&mut session, app_id.0, item_id).await {
            Ok(()) => WorkshopCmOutcome::Subscription {
                app_id,
                item_id,
                subscribed: true,
                failed: None,
            },
            Err(error) => WorkshopCmOutcome::Subscription {
                app_id,
                item_id,
                subscribed: true,
                failed: Some(fail(error, &mut dead)),
            },
        },
        WorkshopCmJob::Unsubscribe { app_id, item_id } => {
            match ws::unsubscribe(&mut session, app_id.0, item_id).await {
                Ok(()) => WorkshopCmOutcome::Subscription {
                    app_id,
                    item_id,
                    subscribed: false,
                    failed: None,
                },
                Err(error) => WorkshopCmOutcome::Subscription {
                    app_id,
                    item_id,
                    subscribed: false,
                    failed: Some(fail(error, &mut dead)),
                },
            }
        }
        WorkshopCmJob::PrepareDownload { app_id, item } => {
            let item_id = item.id;
            let plan = ws::prepare(&mut session, &http, app_id.0, &item)
                .await
                .map_err(|error| fail(error, &mut dead));
            WorkshopCmOutcome::DownloadReady { app_id, item_id, plan }
        }
    };
    let pushes = session.take_unsolicited();
    WorkshopCmEnd {
        session: if dead { None } else { Some(session) },
        outcome,
        pushes,
        dead,
    }
}

pub type WorkshopDownloadFuture = Pin<Box<dyn Future<Output = WorkshopDownloadEnd> + Send>>;

/// The end of one Workshop download.
pub struct WorkshopDownloadEnd {
    pub app_id: AppId,
    pub item_id: u64,
    pub title: String,
    pub result: Result<ws::Downloaded, String>,
}

/// Run one prepared download (no session needed) and report the result.
pub async fn run_download(
    plan: ws::DownloadPlan,
    library_root: PathBuf,
    account_id: u32,
    progress: mpsc::UnboundedSender<ws::DownloadProgress>,
) -> WorkshopDownloadEnd {
    let app_id = AppId(plan.app_id());
    let item_id = plan.item_id();
    let title = plan.title().to_string();
    let result = ws::run_download(plan, &library_root, account_id, progress)
        .await
        .map_err(|error| error.user_message());
    WorkshopDownloadEnd {
        app_id,
        item_id,
        title,
        result,
    }
}

/// Unix time in seconds (for the Workshop record).
pub fn now_unix() -> u32 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs().min(u32::MAX as u64) as u32)
        .unwrap_or(0)
}

/// The folder that holds a game folder, and with it the `workshop` folder.
/// RustySteam installs games at `<library>/<game folder>`. A game that the
/// Steam client installed sits at `<library>/steamapps/common/<game folder>`;
/// its `workshop` folder is `<library>/steamapps/workshop`.
fn library_root_for(install_dir: &std::path::Path) -> Option<PathBuf> {
    let parent = install_dir.parent()?;
    let named = |path: &std::path::Path, name: &str| {
        path.file_name()
            .map(|part| part.to_string_lossy().eq_ignore_ascii_case(name))
            .unwrap_or(false)
    };
    if named(parent, "common") {
        if let Some(steamapps) = parent.parent() {
            if named(steamapps, "steamapps") {
                return Some(steamapps.to_path_buf());
            }
        }
    }
    Some(parent.to_path_buf())
}

/// The Workshop download that is running or about to run.
pub struct WorkshopDownloadInfo {
    pub app_id: AppId,
    pub item_id: u64,
    /// The library root that holds the game folder.
    pub root: PathBuf,
}

impl Actor {
    // -- Steam Workshop -----------------------------------------------------

    /// Clear all Workshop work (sign-out, new sign-in).
    pub(crate) fn reset_workshop(&mut self) {
        self.workshop_cm_task = None;
        self.workshop_cm_running = None;
        self.pending_workshop_cm.clear();
        self.workshop_download_task = None;
        self.workshop_download_info = None;
        self.workshop_cancel_prepare = false;
        self.workshop_items.clear();
    }

    /// The library folder of a game: the folder that holds its game folder.
    /// Workshop files go next to the game folder, like in Steam.
    fn library_root_of(&self, app_id: AppId) -> Option<PathBuf> {
        library_root_for(&self.installed_dir(app_id)?)
    }

    /// Keep the items of a list for later details and downloads.
    fn remember_workshop_items(&mut self, items: &[ws::WorkshopItem]) {
        if self.workshop_items.len() > 8192 {
            self.workshop_items.clear();
        }
        for item in items {
            self.workshop_items.insert(item.id, item.clone());
        }
    }

    fn queue_workshop_cm(&mut self, job: WorkshopCmJob) {
        if self.pending_workshop_cm.len() >= 64 {
            return;
        }
        self.pending_workshop_cm.push_back(job);
        self.start_workshop_cm_job();
    }

    pub(crate) fn start_workshop_cm_job(&mut self) {
        if self.workshop_cm_task.is_some() || self.session_held() {
            return;
        }
        let Some(job) = self.pending_workshop_cm.pop_front() else {
            return;
        };
        let Some(session) = self.session.take() else {
            self.pending_workshop_cm.push_front(job);
            return;
        };
        let steam_id = self.account.as_ref().map(|account| account.steam_id).unwrap_or(0);
        let http = reqwest::Client::new();
        self.workshop_cm_running = Some(job.clone());
        self.workshop_cm_task = Some(Box::pin(run_cm(session, steam_id, http, job)));
    }

    pub(crate) async fn on_workshop_cm_end(&mut self, end: WorkshopCmEnd) {
        self.workshop_cm_task = None;
        self.workshop_cm_running = None;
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
            WorkshopCmOutcome::Browse { app_id, page, result } => {
                if let Ok(list) = &result {
                    self.remember_workshop_items(&list.items);
                }
                self.emit(Event::Workshop(ws::WorkshopEvent::Browse {
                    app_id: app_id.0,
                    page,
                    result,
                }))
                .await;
            }
            WorkshopCmOutcome::Subscribed { app_id, result } => {
                if let Ok(list) = &result {
                    self.remember_workshop_items(&list.items);
                }
                self.emit(Event::Workshop(ws::WorkshopEvent::Subscribed {
                    app_id: app_id.0,
                    result,
                }))
                .await;
                self.emit_workshop_installed(app_id).await;
            }
            WorkshopCmOutcome::Details { result } => {
                if let Ok(items) = &result {
                    self.remember_workshop_items(items);
                }
                self.emit(Event::Workshop(ws::WorkshopEvent::Details { result })).await;
            }
            WorkshopCmOutcome::Subscription {
                app_id,
                item_id,
                subscribed,
                failed,
            } => {
                self.emit(Event::Workshop(ws::WorkshopEvent::Subscription {
                    app_id: app_id.0,
                    item_id,
                    subscribed,
                    failed,
                }))
                .await;
            }
            WorkshopCmOutcome::DownloadReady { app_id, item_id, plan } => {
                let cancelled = std::mem::take(&mut self.workshop_cancel_prepare);
                if cancelled {
                    self.emit(Event::Workshop(ws::WorkshopEvent::DownloadCancelled {
                        app_id: app_id.0,
                        item_id,
                    }))
                    .await;
                } else {
                    match plan {
                        Ok(plan) => match self.library_root_of(app_id) {
                            Some(root) => {
                                let account_id = self
                                    .account
                                    .as_ref()
                                    .map(|account| account_id_from_steam_id(account.steam_id))
                                    .unwrap_or(0);
                                self.workshop_download_info = Some(WorkshopDownloadInfo {
                                    app_id,
                                    item_id,
                                    root: root.clone(),
                                });
                                self.workshop_download_task = Some(Box::pin(run_download(
                                    plan,
                                    root,
                                    account_id,
                                    self.workshop_progress_tx.clone(),
                                )));
                            }
                            None => {
                                self.emit(Event::Workshop(ws::WorkshopEvent::DownloadFailed {
                                    app_id: app_id.0,
                                    item_id,
                                    message: INSTALL_FIRST.to_string(),
                                }))
                                .await;
                            }
                        },
                        Err(message) => {
                            self.emit(Event::Workshop(ws::WorkshopEvent::DownloadFailed {
                                app_id: app_id.0,
                                item_id,
                                message,
                            }))
                            .await;
                        }
                    }
                }
            }
        }
        self.resume_pending().await;
    }

    pub(crate) async fn on_workshop_download_end(&mut self, end: WorkshopDownloadEnd) {
        self.workshop_download_task = None;
        let info = self.workshop_download_info.take();
        match end.result {
            Ok(downloaded) => {
                let installed = info
                    .as_ref()
                    .map(|info| ws::read_installed(&info.root, end.app_id.0))
                    .unwrap_or_default();
                let item = installed
                    .iter()
                    .find(|entry| entry.item_id == end.item_id)
                    .cloned()
                    .unwrap_or(ws::InstalledWorkshopItem {
                        item_id: end.item_id,
                        size: downloaded.size_bytes,
                        manifest_id: downloaded.manifest_id,
                        time_updated: 0,
                    });
                self.emit(Event::Workshop(ws::WorkshopEvent::InstalledItem {
                    app_id: end.app_id.0,
                    item_id: end.item_id,
                    title: end.title,
                    item,
                }))
                .await;
                if let Some(info) = info {
                    let items = ws::read_installed(&info.root, info.app_id.0);
                    self.emit(Event::Workshop(ws::WorkshopEvent::Installed {
                        app_id: info.app_id.0,
                        items,
                        error: None,
                    }))
                    .await;
                }
            }
            Err(message) => {
                self.emit(Event::Workshop(ws::WorkshopEvent::DownloadFailed {
                    app_id: end.app_id.0,
                    item_id: end.item_id,
                    message,
                }))
                .await;
            }
        }
    }

    pub(crate) async fn on_workshop_progress(&mut self, progress: ws::DownloadProgress) {
        self.emit(Event::Workshop(ws::WorkshopEvent::Progress {
            app_id: progress.app_id,
            item_id: progress.item_id,
            bytes_done: progress.bytes_done,
            bytes_total: progress.bytes_total,
        }))
        .await;
    }

    /// Send the installed items from the Workshop record of one game.
    async fn emit_workshop_installed(&mut self, app_id: AppId) {
        let items = self
            .library_root_of(app_id)
            .map(|root| ws::read_installed(&root, app_id.0))
            .unwrap_or_default();
        self.emit(Event::Workshop(ws::WorkshopEvent::Installed {
            app_id: app_id.0,
            items,
            error: None,
        }))
        .await;
    }

    pub(crate) async fn on_workshop_browse(&mut self, app_id: AppId, sort: ws::WorkshopSort, search: String, page: u32) {
        let search = search.trim().to_string();
        self.queue_workshop_cm(WorkshopCmJob::Browse {
            app_id,
            sort,
            search,
            page: page.max(1),
        });
    }

    pub(crate) async fn on_workshop_subscribed(&mut self, app_id: AppId) {
        self.queue_workshop_cm(WorkshopCmJob::Subscribed { app_id });
    }

    pub(crate) async fn on_workshop_installed(&mut self, app_id: AppId) {
        self.emit_workshop_installed(app_id).await;
    }

    pub(crate) async fn on_workshop_details(&mut self, ids: Vec<u64>) {
        let ids: Vec<u64> = ids.into_iter().take(100).collect();
        if !ids.is_empty() {
            self.queue_workshop_cm(WorkshopCmJob::Details { ids });
        }
    }

    pub(crate) async fn on_workshop_subscribe(&mut self, app_id: AppId, item_id: u64) {
        self.queue_workshop_cm(WorkshopCmJob::Subscribe { app_id, item_id });
    }

    pub(crate) async fn on_workshop_unsubscribe(&mut self, app_id: AppId, item_id: u64) {
        self.queue_workshop_cm(WorkshopCmJob::Unsubscribe { app_id, item_id });
    }

    pub(crate) async fn on_workshop_download(&mut self, app_id: AppId, item_id: u64) {
        let preparing = matches!(self.workshop_cm_running, Some(WorkshopCmJob::PrepareDownload { .. }))
            || self
                .pending_workshop_cm
                .iter()
                .any(|job| matches!(job, WorkshopCmJob::PrepareDownload { .. }));
        if self.workshop_download_info.is_some() || preparing {
            self.emit(Event::Workshop(ws::WorkshopEvent::DownloadFailed {
                app_id: app_id.0,
                item_id,
                message: ONE_AT_A_TIME.to_string(),
            }))
            .await;
            return;
        }
        if self.library_root_of(app_id).is_none() {
            self.emit(Event::Workshop(ws::WorkshopEvent::DownloadFailed {
                app_id: app_id.0,
                item_id,
                message: INSTALL_FIRST.to_string(),
            }))
            .await;
            return;
        }
        let Some(item) = self.workshop_items.get(&item_id).cloned() else {
            // Ask Steam for the details; the user can press Download again.
            self.queue_workshop_cm(WorkshopCmJob::Details { ids: vec![item_id] });
            self.emit(Event::Workshop(ws::WorkshopEvent::DownloadFailed {
                app_id: app_id.0,
                item_id,
                message: "The details of this item are not loaded yet. Try again in a moment.".to_string(),
            }))
            .await;
            return;
        };
        self.emit(Event::Workshop(ws::WorkshopEvent::Preparing {
            app_id: app_id.0,
            item_id,
            title: item.title.clone(),
        }))
        .await;
        self.queue_workshop_cm(WorkshopCmJob::PrepareDownload { app_id, item });
    }

    pub(crate) async fn on_workshop_cancel_download(&mut self) {
        if let Some(info) = self.workshop_download_info.take() {
            self.workshop_download_task = None;
            let _ = ws::remove_staging(&info.root, info.app_id.0, info.item_id);
            self.emit(Event::Workshop(ws::WorkshopEvent::DownloadCancelled {
                app_id: info.app_id.0,
                item_id: info.item_id,
            }))
            .await;
            return;
        }
        // Still asking Steam for the key and manifest: drop that work.
        let mut queued_cancelled: Vec<(u32, u64)> = Vec::new();
        self.pending_workshop_cm.retain(|job| match job {
            WorkshopCmJob::PrepareDownload { app_id, item } => {
                queued_cancelled.push((app_id.0, item.id));
                false
            }
            _ => true,
        });
        for (app_id, item_id) in queued_cancelled {
            self.emit(Event::Workshop(ws::WorkshopEvent::DownloadCancelled { app_id, item_id }))
                .await;
        }
        if let Some(WorkshopCmJob::PrepareDownload { app_id, item }) = &self.workshop_cm_running {
            let app_id = app_id.0;
            let item_id = item.id;
            self.workshop_cancel_prepare = true;
            self.emit(Event::Workshop(ws::WorkshopEvent::DownloadCancelled { app_id, item_id }))
                .await;
        }
    }

    pub(crate) async fn on_workshop_remove(&mut self, app_id: AppId, item_id: u64) {
        let Some(root) = self.library_root_of(app_id) else {
            self.emit(Event::Workshop(ws::WorkshopEvent::Removed {
                app_id: app_id.0,
                item_id,
                failed: Some(INSTALL_FIRST.to_string()),
            }))
            .await;
            return;
        };
        // Stop a running download of this item before its folders are removed.
        if self
            .workshop_download_info
            .as_ref()
            .map(|info| info.app_id == app_id && info.item_id == item_id)
            .unwrap_or(false)
        {
            self.workshop_download_task = None;
            self.workshop_download_info = None;
        }
        // Also stop a prepare of this item that is still running or queued.
        if let Some(WorkshopCmJob::PrepareDownload { app_id: run_app, item }) = &self.workshop_cm_running {
            if run_app.0 == app_id.0 && item.id == item_id {
                self.workshop_cancel_prepare = true;
            }
        }
        self.pending_workshop_cm.retain(|job| {
            !matches!(job, WorkshopCmJob::PrepareDownload { app_id: queued_app, item } if queued_app.0 == app_id.0 && item.id == item_id)
        });
        let result = ws::remove_item_files(&root, app_id.0, item_id)
            .and_then(|()| ws::record_remove(&root, app_id.0, item_id, now_unix()));
        match result {
            Ok(()) => {
                self.emit(Event::Workshop(ws::WorkshopEvent::Removed {
                    app_id: app_id.0,
                    item_id,
                    failed: None,
                }))
                .await;
                self.emit_workshop_installed(app_id).await;
            }
            Err(error) => {
                self.emit(Event::Workshop(ws::WorkshopEvent::Removed {
                    app_id: app_id.0,
                    item_id,
                    failed: Some(error.user_message()),
                }))
                .await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::library_root_for;
    use std::path::{Path, PathBuf};

    #[test]
    fn library_root_follows_both_game_layouts() {
        // Installed by RustySteam: <library>/<game folder>.
        assert_eq!(
            library_root_for(Path::new("C:/Games/Helltaker")),
            Some(PathBuf::from("C:/Games"))
        );
        // Installed by the Steam client: <library>/steamapps/common/<game>.
        assert_eq!(
            library_root_for(Path::new("D:/SteamLibrary/steamapps/common/Half-Life")),
            Some(PathBuf::from("D:/SteamLibrary/steamapps"))
        );
        assert_eq!(
            library_root_for(Path::new("D:/SteamLibrary/steamapps/common/Half-Life 2")),
            Some(PathBuf::from("D:/SteamLibrary/steamapps"))
        );
        // A folder named common that is not in steamapps keeps its parent.
        assert_eq!(
            library_root_for(Path::new("C:/Games/common/Game")),
            Some(PathBuf::from("C:/Games/common"))
        );
    }
}
