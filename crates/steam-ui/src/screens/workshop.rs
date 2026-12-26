//! Steam Workshop screen: browse and search the Workshop of the game selected
//! in the Library, manage subscriptions, download or update items into the
//! game's library folder, and remove installed items. Data comes from the
//! backend over the bridge; preview images come from the local image cache
//! (the same cache the Store uses).

use std::collections::{HashMap, HashSet, VecDeque};

use iced::widget::{column, container, image, mouse_area, progress_bar, row, scrollable, stack, text, text_input};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Length, Theme};

use steam_backend::Command;

use crate::data::art;
use crate::data::model::{
    fmt_disk_bytes, AppId, InstallStatus, InstalledWorkshopItem, WorkshopComments, WorkshopEvent, WorkshopItem,
    WorkshopSort,
};
use crate::icons::{self, icon};
use crate::screens::library;
use crate::theme::{self, Tokens};
use crate::widgets::flow::FlowRow;
use crate::widgets::m3button::AnimatedButton;
use crate::widgets::spinner::Spinner;

const CARD_WIDTH: f32 = 240.0;
/// How many loaded preview images the screen keeps at once.
const MAX_WORKSHOP_IMAGES: usize = 300;
const MAX_DETAIL_PREVIEWS: usize = 6;
const MAX_DESCRIPTION_CHARS: usize = 4000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Browse,
    Subscribed,
    Installed,
}

/// The running (or starting) Workshop download.
struct DownloadUi {
    item_id: u64,
    title: String,
    preparing: bool,
    /// The user paused the download; the files stay on disk.
    paused: bool,
    bytes_done: u64,
    bytes_total: u64,
}

impl DownloadUi {
    fn fraction(&self) -> f32 {
        if self.bytes_total == 0 {
            0.0
        } else {
            (self.bytes_done as f64 / self.bytes_total as f64).clamp(0.0, 1.0) as f32
        }
    }
}

/// What the Workshop screen wants the app to do after a message or an event.
#[derive(Debug, Default)]
pub struct Applied {
    /// Preview image URLs the backend still has to download into the cache.
    pub image_urls: Vec<String>,
    /// Text for the snackbar, if any.
    pub snackbar: Option<String>,
    /// Item ids whose details the backend should ask Steam for.
    pub details: Vec<u64>,
}

#[derive(Debug, Clone)]
pub enum Message {
    SortChosen(WorkshopSort),
    SearchChanged(String),
    SearchSubmit,
    SearchClear,
    OpenBrowse,
    OpenSubscribed,
    OpenInstalled,
    OpenItem(u64),
    Back,
    LoadMore,
    Subscribe(u64),
    Unsubscribe(u64),
    Download(u64),
    PauseDownload,
    ResumeDownload,
    CancelDownload,
    /// Go back to the list of games.
    OpenGamePicker,
    /// Open the Workshop of one game from the list.
    ChooseGame(AppId),
    Remove(u64),
    OpenUrl(String),
    RetryList,
    RetrySubscribed,
    RetryDetails(u64),
    /// Load the comment thread of the open item.
    LoadComments(u64),
    CommentDraftChanged(String),
    PostComment,
    /// Vote up on an item, or take the vote back when `true` is sent again.
    Vote(u64, bool),
    /// Subscribe to every item in a collection.
    SubscribeCollection(u64),
}

pub struct State {
    /// The game whose Workshop is shown.
    game: Option<AppId>,
    game_name: String,
    /// True while the user picks a game from their library.
    picking: bool,
    mode: Mode,
    /// Sort order of the browse list (not of search results).
    sort: WorkshopSort,
    search: String,
    submitted_query: Option<String>,
    items: Vec<WorkshopItem>,
    total: u32,
    next_page: u32,
    list_loading: bool,
    list_loading_more: bool,
    list_error: Option<String>,
    /// Subscribed items in Steam's order (newest updated first).
    subscribed_order: Vec<u64>,
    subscribed_ids: HashSet<u64>,
    subscribed_loaded: bool,
    subscribed_loading: bool,
    subscribed_error: Option<String>,
    installed: Vec<InstalledWorkshopItem>,
    installed_loaded: bool,
    installed_error: Option<String>,
    /// Item details of every item seen so far.
    known: HashMap<u64, WorkshopItem>,
    detail: Option<u64>,
    subscription_busy: Option<u64>,
    /// Running or starting downloads, one per game. They stay in this map
    /// when the user opens the Workshop of another game.
    downloads: HashMap<u32, DownloadUi>,
    download_error: Option<(u64, String)>,
    removing: Option<u64>,
    details_requested: HashSet<u64>,
    /// The account's votes: item id -> voted up.
    votes: HashMap<u64, bool>,
    voting: Option<u64>,
    /// Comment thread of the item whose page is open.
    comments_for: Option<u64>,
    comments: Option<WorkshopComments>,
    comments_loading: bool,
    comments_error: Option<String>,
    pub comment_draft: String,
    comment_posting: bool,
    collection_busy: bool,
    images: HashMap<String, String>,
    images_requested: HashSet<String>,
    image_order: VecDeque<String>,
    images_failed: HashSet<String>,
    art: art::ArtCache,
}

impl State {
    pub fn new() -> Self {
        Self {
            game: None,
            game_name: String::new(),
            picking: false,
            mode: Mode::Browse,
            sort: WorkshopSort::Trend,
            search: String::new(),
            submitted_query: None,
            items: Vec::new(),
            total: 0,
            next_page: 0,
            list_loading: false,
            list_loading_more: false,
            list_error: None,
            subscribed_order: Vec::new(),
            subscribed_ids: HashSet::new(),
            subscribed_loaded: false,
            subscribed_loading: false,
            subscribed_error: None,
            installed: Vec::new(),
            installed_loaded: false,
            installed_error: None,
            known: HashMap::new(),
            detail: None,
            subscription_busy: None,
            downloads: HashMap::new(),
            download_error: None,
            removing: None,
            details_requested: HashSet::new(),
            votes: HashMap::new(),
            voting: None,
            comments_for: None,
            comments: None,
            comments_loading: false,
            comments_error: None,
            comment_draft: String::new(),
            comment_posting: false,
            collection_busy: false,
            images: HashMap::new(),
            images_requested: HashSet::new(),
            image_order: VecDeque::new(),
            images_failed: HashSet::new(),
            art: art::ArtCache::new(),
        }
    }

    /// Clear everything that belongs to the signed-in account.
    pub fn reset_account(&mut self) {
        self.game = None;
        self.game_name.clear();
        self.picking = false;
        self.mode = Mode::Browse;
        self.sort = WorkshopSort::Trend;
        self.search.clear();
        self.submitted_query = None;
        self.detail = None;
        self.downloads.clear();
        self.download_error = None;
        self.removing = None;
        self.subscription_busy = None;
        self.items.clear();
        self.total = 0;
        self.next_page = 0;
        self.list_loading = false;
        self.list_loading_more = false;
        self.list_error = None;
        self.subscribed_order.clear();
        self.subscribed_ids.clear();
        self.subscribed_loaded = false;
        self.subscribed_loading = false;
        self.subscribed_error = None;
        self.installed.clear();
        self.installed_loaded = false;
        self.installed_error = None;
        self.known.clear();
        self.details_requested.clear();
        self.votes.clear();
        self.voting = None;
        self.comments_for = None;
        self.comments = None;
        self.comments_loading = false;
        self.comments_error = None;
        self.comment_draft.clear();
        self.comment_posting = false;
        self.collection_busy = false;
        self.images_failed.clear();
    }

    /// True while something on the screen loads or a download runs.
    pub fn is_animating(&self) -> bool {
        self.list_loading
            || self.list_loading_more
            || self.subscribed_loading
            || self.subscription_busy.is_some()
            || self.removing.is_some()
            || self.voting.is_some()
            || self.comments_loading
            || self.comment_posting
            || self.collection_busy
            || !self.downloads.is_empty()
    }

    /// The download of the game whose Workshop is shown, if any.
    fn current_download(&self) -> Option<&DownloadUi> {
        self.game.and_then(|id| self.downloads.get(&id.0))
    }

    /// The download that runs anywhere, if any.
    fn any_download(&self) -> Option<&DownloadUi> {
        self.downloads.values().next()
    }

    /// True when the Workshop already has a chosen game.
    pub fn has_game(&self) -> bool {
        self.game.is_some()
    }

    /// The chosen game and its name, for a refresh.
    pub fn chosen_game(&self) -> Option<(AppId, String)> {
        self.game.map(|id| (id, self.game_name.clone()))
    }

    /// Go back to the list with the games of the library.
    pub fn open_game_picker(&mut self) {
        self.picking = true;
        self.detail = None;
    }

    /// Open the Workshop of one game from the game list. Loads the first
    /// browse page, the subscribed items and the installed items of that game.
    pub fn choose_game(&mut self, game: Option<(AppId, String)>) -> Vec<Command> {
        self.picking = false;
        self.ensure_loaded(game)
    }

    /// Open the Workshop of the game selected in the Library. Loads the first
    /// browse page, the subscribed items and the installed items of that game.
    pub fn ensure_loaded(&mut self, game: Option<(AppId, String)>) -> Vec<Command> {
        let Some((app_id, name)) = game else {
            self.game = None;
            return Vec::new();
        };
        if self.game == Some(app_id) {
            // Same game: refresh the subscriptions and installed items. A
            // download or a fresh install may have finished in the meantime.
            return vec![
                Command::WorkshopSubscribed { app_id },
                Command::WorkshopInstalled { app_id },
            ];
        }
        self.reset_game(app_id, name);
        self.load_game()
    }

    fn reset_game(&mut self, app_id: AppId, name: String) {
        self.game = Some(app_id);
        self.game_name = name;
        self.picking = false;
        self.mode = Mode::Browse;
        self.search.clear();
        self.submitted_query = None;
        self.detail = None;
        self.download_error = None;
        self.removing = None;
        self.subscription_busy = None;
        self.items.clear();
        self.total = 0;
        self.next_page = 0;
        self.list_loading = false;
        self.list_loading_more = false;
        self.list_error = None;
        self.subscribed_order.clear();
        self.subscribed_ids.clear();
        self.subscribed_loaded = false;
        self.subscribed_loading = false;
        self.subscribed_error = None;
        self.installed.clear();
        self.installed_loaded = false;
        self.installed_error = None;
        self.known.clear();
        self.details_requested.clear();
        self.votes.clear();
        self.voting = None;
        self.comments_for = None;
        self.comments = None;
        self.comments_loading = false;
        self.comments_error = None;
        self.comment_draft.clear();
        self.comment_posting = false;
        self.collection_busy = false;
        self.images_failed.clear();
    }

    fn load_game(&mut self) -> Vec<Command> {
        let Some(app_id) = self.game else {
            return Vec::new();
        };
        self.list_loading = true;
        self.list_error = None;
        self.subscribed_loading = true;
        self.subscribed_error = None;
        vec![
            Command::WorkshopBrowse {
                app_id,
                sort: self.sort,
                search: String::new(),
            },
            Command::WorkshopSubscribed { app_id },
            Command::WorkshopInstalled { app_id },
        ]
    }

    /// Start a browse page again. A search uses `WorkshopSort::TextSearch`
    /// with the submitted query; any other sort clears the search.
    fn reload_browse(&mut self, sort: WorkshopSort) -> Option<Command> {
        let app_id = self.game?;
        let query = if sort == WorkshopSort::TextSearch {
            self.submitted_query.clone().unwrap_or_default()
        } else {
            self.submitted_query = None;
            String::new()
        };
        self.mode = Mode::Browse;
        self.items.clear();
        self.total = 0;
        self.next_page = 0;
        self.list_loading = true;
        self.list_loading_more = false;
        self.list_error = None;
        self.detail = None;
        self.images_failed.clear();
        Some(Command::WorkshopBrowse { app_id, sort, search: query })
    }

    pub fn choose_sort(&mut self, sort: WorkshopSort) -> Option<Command> {
        if sort == WorkshopSort::TextSearch {
            return self.begin_search();
        }
        self.sort = sort;
        self.reload_browse(sort)
    }

    pub fn search_changed(&mut self, value: String) {
        self.search = value;
    }

    pub fn begin_search(&mut self) -> Option<Command> {
        let query = self.search.trim().to_string();
        if query.is_empty() {
            return self.clear_search();
        }
        if self.submitted_query.as_deref() == Some(query.as_str()) && !self.items.is_empty() {
            return None;
        }
        self.submitted_query = Some(query);
        self.reload_browse(WorkshopSort::TextSearch)
    }

    pub fn clear_search(&mut self) -> Option<Command> {
        self.search.clear();
        if self.submitted_query.take().is_some() {
            let sort = if self.sort == WorkshopSort::TextSearch { WorkshopSort::Trend } else { self.sort };
            return self.reload_browse(sort);
        }
        None
    }

    pub fn open_browse(&mut self) -> Option<Command> {
        self.detail = None;
        let searching = self.submitted_query.is_some();
        if searching {
            return self.clear_search();
        }
        self.mode = Mode::Browse;
        if self.items.is_empty() && !self.list_loading {
            let sort = self.sort;
            return self.reload_browse(sort);
        }
        None
    }

    pub fn open_subscribed(&mut self) -> Option<Command> {
        self.mode = Mode::Subscribed;
        self.detail = None;
        let app_id = self.game?;
        if !self.subscribed_loaded && !self.subscribed_loading {
            self.subscribed_loading = true;
            self.subscribed_error = None;
            return Some(Command::WorkshopSubscribed { app_id });
        }
        None
    }

    pub fn open_installed(&mut self) -> Option<Command> {
        self.mode = Mode::Installed;
        self.detail = None;
        self.game.map(|app_id| Command::WorkshopInstalled { app_id })
    }

    pub fn open_item(&mut self, item_id: u64) -> Vec<Command> {
        self.detail = Some(item_id);
        self.images_failed.clear();
        let mut commands = Vec::new();
        if self.download_error.as_ref().map(|(id, _)| *id != item_id).unwrap_or(false) {
            self.download_error = None;
        }
        if !self.known.contains_key(&item_id) && self.installed.iter().any(|entry| entry.item_id == item_id) {
            if let Some(command) = self.request_details(item_id) {
                commands.push(command);
            }
        }
        self.comments_for = Some(item_id);
        self.comments = None;
        self.comments_error = None;
        self.comments_loading = true;
        self.comment_draft.clear();
        self.comment_posting = false;
        commands.push(Command::WorkshopComments { item_id });
        commands
    }

    pub fn load_comments(&mut self, item_id: u64) -> Option<Command> {
        if self.comments_loading {
            return None;
        }
        self.comments_for = Some(item_id);
        self.comments_loading = true;
        self.comments_error = None;
        Some(Command::WorkshopComments { item_id })
    }

    pub fn comment_draft_changed(&mut self, value: String) {
        self.comment_draft = value;
    }

    pub fn post_comment(&mut self) -> Option<Command> {
        let item_id = self.comments_for?;
        let text = self.comment_draft.trim().to_string();
        if text.is_empty() || self.comment_posting {
            return None;
        }
        self.comment_posting = true;
        self.comment_draft.clear();
        Some(Command::WorkshopPostComment { item_id, text })
    }

    /// Vote up on an item; when the account already voted up, take the vote back.
    pub fn vote(&mut self, item_id: u64, vote_up: bool) -> Option<Command> {
        if self.voting.is_some() {
            return None;
        }
        let already_up = self.votes.get(&item_id).copied().unwrap_or(false);
        let target = vote_up && !already_up;
        self.voting = Some(item_id);
        Some(Command::WorkshopVote { item_id, vote_up: target })
    }

    pub fn subscribe_collection(&mut self, item_id: u64) -> Option<Command> {
        let app_id = self.game?;
        if self.collection_busy {
            return None;
        }
        self.collection_busy = true;
        Some(Command::WorkshopCollectionSubscribe { app_id, item_id })
    }

    fn request_details(&mut self, item_id: u64) -> Option<Command> {
        if self.details_requested.contains(&item_id) || self.details_requested.len() >= 100 {
            return None;
        }
        self.details_requested.insert(item_id);
        Some(Command::WorkshopDetails { ids: vec![item_id] })
    }

    pub fn retry_details(&mut self, item_id: u64) -> Option<Command> {
        self.details_requested.remove(&item_id);
        self.request_details(item_id)
    }

    pub fn back(&mut self) {
        self.detail = None;
        self.images_failed.clear();
    }

    pub fn retry_list(&mut self) -> Option<Command> {
        let app_id = self.game?;
        if self.list_loading {
            return None;
        }
        self.items.clear();
        self.total = 0;
        self.next_page = 0;
        self.list_loading = true;
        self.list_error = None;
        let (sort, search) = match &self.submitted_query {
            Some(query) => (WorkshopSort::TextSearch, query.clone()),
            None => (self.sort, String::new()),
        };
        Some(Command::WorkshopBrowse { app_id, sort, search })
    }

    pub fn retry_subscribed(&mut self) -> Option<Command> {
        let app_id = self.game?;
        if self.subscribed_loading {
            return None;
        }
        self.subscribed_loading = true;
        self.subscribed_error = None;
        Some(Command::WorkshopSubscribed { app_id })
    }

    /// Ask for the next page of the browse or search list.
    pub fn load_more(&mut self) -> Option<Command> {
        let app_id = self.game?;
        if self.mode != Mode::Browse || self.list_loading || self.list_loading_more || self.next_page < 2 {
            return None;
        }
        if (self.items.len() as u32) >= self.total {
            return None;
        }
        let page = self.next_page;
        self.list_loading_more = true;
        let (sort, search) = match &self.submitted_query {
            Some(query) => (WorkshopSort::TextSearch, query.clone()),
            None => (self.sort, String::new()),
        };
        Some(Command::WorkshopMore {
            app_id,
            sort,
            search,
            page,
        })
    }

    pub fn toggle_subscription(&mut self, item_id: u64) -> Option<Command> {
        let app_id = self.game?;
        if self.subscription_busy.is_some() {
            return None;
        }
        self.subscription_busy = Some(item_id);
        if self.subscribed_ids.contains(&item_id) {
            Some(Command::WorkshopUnsubscribe { app_id, item_id })
        } else {
            Some(Command::WorkshopSubscribe { app_id, item_id })
        }
    }

    pub fn download(&mut self, item_id: u64) -> Option<Command> {
        let app_id = self.game?;
        if self.any_download().is_some() {
            return None;
        }
        if self.download_error.as_ref().map(|(id, _)| *id != item_id).unwrap_or(false) {
            self.download_error = None;
        }
        let title = self
            .known
            .get(&item_id)
            .map(|item| item.title.clone())
            .unwrap_or_else(|| format!("Workshop item {item_id}"));
        self.downloads.insert(
            app_id.0,
            DownloadUi {
                item_id,
                title,
                preparing: true,
                paused: false,
                bytes_done: 0,
                bytes_total: 0,
            },
        );
        Some(Command::WorkshopDownload { app_id, item_id })
    }

    pub fn pause_download(&mut self) -> Option<Command> {
        let download = self.current_download()?;
        if download.paused || download.preparing {
            return None;
        }
        Some(Command::WorkshopPauseDownload)
    }

    pub fn resume_download(&mut self) -> Option<Command> {
        let download = self.current_download()?;
        if !download.paused {
            return None;
        }
        Some(Command::WorkshopResumeDownload)
    }

    pub fn cancel_download(&mut self) -> Option<Command> {
        self.current_download()?;
        Some(Command::WorkshopCancelDownload)
    }

    pub fn remove(&mut self, item_id: u64) -> Option<Command> {
        let app_id = self.game?;
        if self.removing.is_some() {
            return None;
        }
        self.removing = Some(item_id);
        Some(Command::WorkshopRemove { app_id, item_id })
    }

    fn installed_entry(&self, item_id: u64) -> Option<&InstalledWorkshopItem> {
        self.installed.iter().find(|entry| entry.item_id == item_id)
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

    /// Preview image URLs of the data the current view shows.
    fn view_image_urls(&self) -> Vec<String> {
        if let Some(id) = self.detail {
            let Some(item) = self.known.get(&id) else {
                return Vec::new();
            };
            let mut urls = vec![item.preview_url.clone()];
            urls.extend(item.previews.iter().take(MAX_DETAIL_PREVIEWS).cloned());
            return urls;
        }
        match self.mode {
            Mode::Browse => self.items.iter().map(|item| item.preview_url.clone()).collect(),
            Mode::Subscribed => self
                .subscribed_order
                .iter()
                .filter_map(|id| self.known.get(id))
                .map(|item| item.preview_url.clone())
                .collect(),
            Mode::Installed => self
                .installed
                .iter()
                .filter_map(|entry| self.known.get(&entry.item_id))
                .map(|item| item.preview_url.clone())
                .collect(),
        }
    }

    /// Keep the loaded-image window small and make sure the current view has
    /// its previews. Returns URLs the app still has to ask the backend for.
    pub fn sync_images(&mut self) -> Vec<String> {
        let needed: HashSet<String> = self.view_image_urls().into_iter().filter(|url| !url.is_empty()).collect();
        while self.images.len() > MAX_WORKSHOP_IMAGES {
            let Some(url) = self.image_order.iter().find(|url| !needed.contains(*url)).cloned() else {
                break;
            };
            self.image_order.retain(|queued| queued != &url);
            if let Some(path) = self.images.remove(&url) {
                self.art.forget(&path);
            }
        }
        let mut out = Vec::new();
        // A preview that failed once gets a new try when the user moves
        // around (for example switches between Browse and Subscribed).
        self.images_failed.retain(|url| self.images_requested.contains(url));
        for url in self.view_image_urls() {
            self.want_image(&url, &mut out);
        }
        out
    }

    /// Forget every loaded preview (after Settings > Clear cache).
    pub fn reset_image_cache(&mut self) {
        for path in self.images.values() {
            self.art.forget(path);
        }
        self.images.clear();
        self.images_requested.clear();
        self.image_order.clear();
        self.images_failed.clear();
    }

    /// A Store image download finished; take it when it is a preview this
    /// screen asked for.
    pub fn on_image(&mut self, url: &str, path: Option<&str>) {
        if !self.images_requested.remove(url) {
            return;
        }
        match path {
            Some(path) => {
                if !self.images.contains_key(url) {
                    self.image_order.push_back(url.to_string());
                }
                self.images.insert(url.to_string(), path.to_string());
            }
            None => {
                self.images_failed.insert(url.to_string());
            }
        }
    }

    /// Apply an update from the backend and return the follow-up work.
    pub fn on_event(&mut self, event: WorkshopEvent) -> Applied {
        let mut images = Vec::new();
        let mut snackbar = None;
        let mut details = Vec::new();
        match event {
            WorkshopEvent::Browse { app_id, page, result } => {
                if self.game != Some(AppId(app_id)) {
                    return Applied::default();
                }
                if page <= 1 {
                    self.list_loading = false;
                } else {
                    self.list_loading_more = false;
                }
                match result {
                    Ok(list) => {
                        self.total = list.total.max(list.items.len() as u32);
                        for item in &list.items {
                            self.known.insert(item.id, item.clone());
                        }
                        if page <= 1 {
                            self.items = list.items;
                            self.next_page = 2;
                            self.list_error = None;
                        } else {
                            let present: HashSet<u64> = self.items.iter().map(|item| item.id).collect();
                            for item in list.items {
                                if !present.contains(&item.id) {
                                    self.items.push(item);
                                }
                            }
                            self.next_page = page + 1;
                        }
                    }
                    Err(error) => {
                        if page <= 1 {
                            self.list_error = Some(error.clone());
                        }
                        snackbar = Some(error);
                    }
                }
            }
            WorkshopEvent::Subscribed { app_id, result } => {
                if self.game != Some(AppId(app_id)) {
                    return Applied::default();
                }
                self.subscribed_loading = false;
                match result {
                    Ok(list) => {
                        self.subscribed_loaded = true;
                        self.subscribed_error = None;
                        self.subscribed_order = list.items.iter().map(|item| item.id).collect();
                        self.subscribed_ids = self.subscribed_order.iter().copied().collect();
                        for item in list.items {
                            self.known.insert(item.id, item);
                        }
                    }
                    Err(error) => {
                        self.subscribed_error = Some(error.clone());
                        snackbar = Some(error);
                    }
                }
            }
            WorkshopEvent::Details { ids, result } => {
                for id in ids {
                    self.details_requested.remove(&id);
                }
                match result {
                    Ok(items) => {
                        let mut child_ids: Vec<u64> = Vec::new();
                        for item in items {
                            if item.file_type == 2 {
                                for child in &item.children {
                                    if !self.known.contains_key(child) && !child_ids.contains(child) {
                                        child_ids.push(*child);
                                    }
                                }
                            }
                            self.known.insert(item.id, item);
                        }
                        for id in child_ids {
                            if let Some(Command::WorkshopDetails { ids }) = self.request_details(id) {
                                details.extend(ids);
                            }
                        }
                    }
                    Err(error) => snackbar = Some(error),
                }
            }
            WorkshopEvent::Votes { votes } => {
                for (item_id, voted_up) in votes {
                    if voted_up {
                        self.votes.insert(item_id, true);
                    } else {
                        self.votes.remove(&item_id);
                    }
                }
            }
            WorkshopEvent::Voted { item_id, vote_up, failed } => {
                if self.voting == Some(item_id) {
                    self.voting = None;
                }
                match failed {
                    Some(error) => snackbar = Some(error),
                    None => {
                        let was_up = self.votes.get(&item_id).copied().unwrap_or(false);
                        if vote_up {
                            self.votes.insert(item_id, true);
                        } else {
                            self.votes.remove(&item_id);
                        }
                        if let Some(item) = self.known.get_mut(&item_id) {
                            if vote_up && !was_up {
                                item.votes_up = item.votes_up.saturating_add(1);
                            } else if !vote_up && was_up {
                                item.votes_up = item.votes_up.saturating_sub(1);
                            }
                        }
                    }
                }
            }
            WorkshopEvent::Comments { item_id, result } => {
                if self.comments_for == Some(item_id) {
                    self.comments_loading = false;
                    match result {
                        Ok(comments) => {
                            self.comments = Some(comments);
                            self.comments_error = None;
                        }
                        Err(error) => {
                            self.comments_error = Some(error.clone());
                            snackbar = Some(error);
                        }
                    }
                }
            }
            WorkshopEvent::CommentPosted { item_id, failed } => {
                if self.comments_for == Some(item_id) {
                    self.comment_posting = false;
                }
                match failed {
                    Some(error) => snackbar = Some(error),
                    None => snackbar = Some("Comment posted".to_string()),
                }
            }
            WorkshopEvent::CollectionSubscribed { app_id, item_id: _, failed } => {
                self.collection_busy = false;
                match failed {
                    Some(error) => snackbar = Some(error),
                    None => {
                        if self.game == Some(AppId(app_id)) {
                            // Subscriptions changed: reload them next time.
                            self.subscribed_loaded = false;
                        }
                        snackbar = Some("Subscribed to every item in this collection".to_string());
                    }
                }
            }
            WorkshopEvent::Subscription {
                app_id,
                item_id,
                subscribed,
                failed,
            } => {
                if self.game != Some(AppId(app_id)) {
                    return Applied::default();
                }
                if self.subscription_busy == Some(item_id) {
                    self.subscription_busy = None;
                }
                match failed {
                    Some(error) => snackbar = Some(error),
                    None => {
                        let title = self
                            .known
                            .get(&item_id)
                            .map(|item| item.title.clone())
                            .unwrap_or_else(|| format!("Workshop item {item_id}"));
                        if subscribed {
                            self.subscribed_ids.insert(item_id);
                            if !self.subscribed_order.contains(&item_id) {
                                self.subscribed_order.push(item_id);
                            }
                            self.subscribed_loaded = true;
                            snackbar = Some(format!("Subscribed to “{title}”"));
                        } else {
                            self.subscribed_ids.remove(&item_id);
                            self.subscribed_order.retain(|id| *id != item_id);
                            snackbar = Some(format!("Removed “{title}” from your subscriptions"));
                        }
                    }
                }
            }
            WorkshopEvent::Installed { app_id, items, error } => {
                if self.game != Some(AppId(app_id)) {
                    return Applied::default();
                }
                self.installed_loaded = true;
                self.installed_error = error.clone();
                self.installed = items;
                if let Some(error) = error {
                    snackbar = Some(error);
                }
                let missing: Vec<u64> = self
                    .installed
                    .iter()
                    .map(|entry| entry.item_id)
                    .filter(|id| !self.known.contains_key(id))
                    .collect();
                for id in missing {
                    if let Some(Command::WorkshopDetails { ids }) = self.request_details(id) {
                        details.extend(ids);
                    }
                }
            }
            WorkshopEvent::Preparing { app_id, item_id, title } => {
                if let Some(download) = self.downloads.get_mut(&app_id) {
                    if download.item_id == item_id {
                        download.preparing = true;
                        download.paused = false;
                        return Applied::default();
                    }
                }
                self.downloads.insert(
                    app_id,
                    DownloadUi {
                        item_id,
                        title,
                        preparing: true,
                        paused: false,
                        bytes_done: 0,
                        bytes_total: 0,
                    },
                );
            }
            WorkshopEvent::Progress {
                app_id,
                item_id,
                bytes_done,
                bytes_total,
            } => {
                // Keep progress for every game, also when another game is shown.
                if let Some(download) = self.downloads.get_mut(&app_id) {
                    if download.item_id == item_id {
                        download.preparing = false;
                        download.paused = false;
                        download.bytes_done = bytes_done;
                        download.bytes_total = bytes_total;
                    }
                }
            }
            WorkshopEvent::DownloadPaused {
                app_id,
                item_id,
                bytes_done,
                bytes_total,
            } => {
                if let Some(download) = self.downloads.get_mut(&app_id) {
                    if download.item_id == item_id {
                        download.preparing = false;
                        download.paused = true;
                        download.bytes_done = bytes_done;
                        download.bytes_total = bytes_total;
                    }
                }
                if self.game == Some(AppId(app_id)) {
                    snackbar = Some("Workshop download paused".to_string());
                }
            }
            WorkshopEvent::InstalledItem {
                app_id,
                item_id,
                title,
                item,
            } => {
                if self.downloads.get(&app_id).map(|d| d.item_id == item_id).unwrap_or(false) {
                    self.downloads.remove(&app_id);
                }
                if self.game != Some(AppId(app_id)) {
                    return Applied::default();
                }
                self.download_error = None;
                snackbar = Some(format!("Installed “{title}” · {}", fmt_disk_bytes(item.size)));
            }
            WorkshopEvent::DownloadFailed {
                app_id,
                item_id,
                message,
            } => {
                if self.downloads.get(&app_id).map(|d| d.item_id == item_id).unwrap_or(false) {
                    self.downloads.remove(&app_id);
                }
                if self.game != Some(AppId(app_id)) {
                    return Applied::default();
                }
                self.download_error = Some((item_id, message.clone()));
                snackbar = Some(message);
            }
            WorkshopEvent::DownloadCancelled { app_id, item_id } => {
                if self.downloads.get(&app_id).map(|d| d.item_id == item_id).unwrap_or(false) {
                    self.downloads.remove(&app_id);
                }
                if self.game == Some(AppId(app_id)) {
                    snackbar = Some("Workshop download cancelled".to_string());
                }
            }
            WorkshopEvent::Removed {
                app_id,
                item_id,
                failed,
            } => {
                if self.game != Some(AppId(app_id)) {
                    return Applied::default();
                }
                if self.removing == Some(item_id) {
                    self.removing = None;
                }
                match failed {
                    Some(error) => snackbar = Some(error),
                    None => {
                        self.installed.retain(|entry| entry.item_id != item_id);
                        if self.downloads.get(&app_id).map(|d| d.item_id == item_id).unwrap_or(false) {
                            self.downloads.remove(&app_id);
                        }
                        let title = self
                            .known
                            .get(&item_id)
                            .map(|item| format!("“{}”", item.title))
                            .unwrap_or_else(|| format!("Workshop item {item_id}"));
                        snackbar = Some(format!("Removed {title}"));
                    }
                }
            }
        }
        images.extend(self.sync_images());
        Applied {
            image_urls: images,
            snackbar,
            details,
        }
    }
}

// -- view ---------------------------------------------------------------------

pub fn view<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let game = state.game.and_then(|id| library.game(id));
    let game_title = game
        .map(|game| game.name.clone())
        .unwrap_or_else(|| state.game_name.clone());
    let show_picker = state.game.is_none() || state.picking;
    let subtitle = if show_picker {
        "Choose a game".to_string()
    } else {
        format!("{game_title} · Steam Workshop")
    };

    let browse_active = state.detail.is_none() && state.mode == Mode::Browse;
    let browse_btn = mode_button("Browse", browse_active, Message::OpenBrowse, tokens);
    let subscribed_label = if state.subscribed_loaded {
        format!("Subscribed ({})", state.subscribed_ids.len())
    } else {
        "Subscribed".to_string()
    };
    let subscribed_active = state.detail.is_none() && state.mode == Mode::Subscribed;
    let subscribed_btn = mode_button(&subscribed_label, subscribed_active, Message::OpenSubscribed, tokens);
    let installed_label = if state.installed_loaded {
        format!("Installed ({})", state.installed.len())
    } else {
        "Installed".to_string()
    };
    let installed_active = state.detail.is_none() && state.mode == Mode::Installed;
    let installed_btn = mode_button(&installed_label, installed_active, Message::OpenInstalled, tokens);

    let title_col = column![
        text("Workshop").size(24).font(medium()),
        text(subtitle).size(13).style(text_color(theme::ON_SURFACE_VARIANT)),
    ]
    .spacing(3)
    .width(Length::Fill);
    let mut header_actions: Vec<Element<'a, Message>> = Vec::new();
    if !show_picker {
        let games_btn = AnimatedButton::new(
            row![
                icon(icons::BACK, 16.0, move |_t| tokens.on_secondary_container()),
                text("Games").size(13).font(medium()),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(theme::padding4(8.0, 14.0, 8.0, 14.0))
        .clip_radius(8.0)
        .on_press(Message::OpenGamePicker)
        .style(theme::button_style::tonal(tokens));
        header_actions.push(games_btn.into());
        header_actions.push(browse_btn);
        header_actions.push(subscribed_btn);
        header_actions.push(installed_btn);
    }
    let header = container(
        row![title_col, row(header_actions).spacing(8).align_y(Alignment::Center)]
            .spacing(14)
            .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(theme::padding4(24.0, 28.0, 12.0, 28.0));

    let body: Element<'a, Message> = if show_picker {
        game_picker(library, state.game, tokens)
    } else if let Some(item_id) = state.detail {
        detail_view(state, library, item_id, tokens)
    } else {
        match state.mode {
            Mode::Browse => browse_view(state, library, tokens),
            Mode::Subscribed => subscribed_view(state, library, tokens),
            Mode::Installed => installed_view(state, library, tokens),
        }
    };
    let scroll = scrollable(
        container(body)
            .width(Length::Fill)
            .padding(theme::padding4(8.0, 38.0, 32.0, 28.0)),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::scrollable_style);

    column![header, scroll].width(Length::Fill).height(Length::Fill).into()
}

fn mode_button<'a>(label: &str, active: bool, message: Message, tokens: Tokens) -> Element<'a, Message> {
    AnimatedButton::new(text(label.to_string()).size(13).font(medium()))
        .padding(theme::padding4(8.0, 14.0, 8.0, 14.0))
        .clip_radius(8.0)
        .on_press(message)
        .style(theme::button_style::filter_chip(active, tokens))
        .into()
}

fn browse_view<'a>(state: &'a State, _library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    children.push(search_bar(state, tokens));

    // Sort chips.
    let searching = state.submitted_query.is_some();
    let mut sort_chips: Vec<Element<'a, Message>> = Vec::new();
    for (sort, label) in [
        (WorkshopSort::Trend, "Popular"),
        (WorkshopSort::MostSubscribed, "Most subscribed"),
        (WorkshopSort::Recent, "Newest"),
        (WorkshopSort::Collections, "Collections"),
    ] {
        let active = !searching && state.sort == sort;
        sort_chips.push(
            AnimatedButton::new(text(label).size(13).font(medium()))
                .padding(theme::padding4(7.0, 13.0, 7.0, 13.0))
                .clip_radius(8.0)
                .on_press(Message::SortChosen(sort))
                .style(theme::button_style::filter_chip(active, tokens))
                .into(),
        );
    }
    children.push(
        row![
            text("Sort").size(12).style(text_color(theme::ON_SURFACE_VARIANT)),
            row(sort_chips).spacing(6).align_y(Alignment::Center),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into(),
    );

    // Heading with the count Steam reported.
    let heading_title = match &state.submitted_query {
        Some(query) => format!("Results for “{query}”"),
        None => match state.sort {
            WorkshopSort::MostSubscribed => "Most subscribed items".to_string(),
            WorkshopSort::Recent => "Newest items".to_string(),
            WorkshopSort::Collections => "Collections".to_string(),
            _ => "Popular items".to_string(),
        },
    };
    let shown = state.items.len();
    let total = state.total.max(shown as u32);
    let count_label = if state.list_loading {
        String::new()
    } else if total > shown as u32 {
        format!("Showing {shown} of {total} items")
    } else if shown == 1 {
        "1 item".to_string()
    } else {
        format!("{shown} items")
    };
    let mut heading: Vec<Element<'a, Message>> = vec![
        text(heading_title).size(17).font(medium()).into(),
        text(count_label)
            .size(12)
            .style(text_color(theme::ON_SURFACE_VARIANT))
            .into(),
    ];
    heading.push(theme::space(Length::Fill, Length::Shrink).into());
    if searching {
        heading.push(
            AnimatedButton::new(text("Clear search").size(13))
                .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
                .clip_radius(theme::PILL)
                .on_press(Message::SearchClear)
                .style(theme::button_style::text(tokens))
                .into(),
        );
    } else {
        heading.push(
            AnimatedButton::new(
                row![
                    icon(icons::SYNC, 15.0, move |_t| tokens.on_secondary_container()),
                    text("Refresh").size(13),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
            .clip_radius(theme::PILL)
            .on_press(Message::RetryList)
            .style(theme::button_style::tonal(tokens))
            .into(),
        );
    }
    children.push(row(heading).spacing(10).align_y(Alignment::Center).into());

    if state.list_loading && state.items.is_empty() {
        children.push(loading("Loading the Workshop…", tokens));
    } else if let Some(error) = &state.list_error {
        children.push(error_box(error, "Try again", Message::RetryList, tokens));
    } else if state.items.is_empty() {
        let note = if searching {
            "No Workshop items match your search. Try another word."
        } else {
            "This game has no Workshop items to show."
        };
        children.push(empty_note(note, tokens));
    } else {
        let cards: Vec<Element<'a, Message>> = state
            .items
            .iter()
            .map(|item| item_card(state, item, tokens))
            .collect();
        children.push(FlowRow::new(cards, 14.0).line_spacing(14.0).width(Length::Fill).into());
        if shown < total as usize {
            let more_content: Element<'a, Message> = if state.list_loading_more {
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
                text("Load more").size(13).into()
            };
            let more = AnimatedButton::new(more_content)
                .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
                .clip_radius(theme::PILL)
                .on_press_maybe(if state.list_loading_more { None } else { Some(Message::LoadMore) })
                .disabled(state.list_loading_more)
                .style(theme::button_style::tonal(tokens));
            children.push(
                container(more)
                    .width(Length::Fill)
                    .align_x(Alignment::Center)
                    .into(),
            );
        }
    }
    column(children).spacing(14).width(Length::Fill).into()
}

fn subscribed_view<'a>(state: &'a State, _library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    let count = state.subscribed_ids.len();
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
    .on_press_maybe(if state.subscribed_loading {
        None
    } else {
        Some(Message::RetrySubscribed)
    })
    .disabled(state.subscribed_loading)
    .style(theme::button_style::tonal(tokens));
    children.push(
        row![
            text("Subscribed items").size(17).font(medium()),
            text(if state.subscribed_loaded {
                format!("{count} items")
            } else {
                String::new()
            })
            .size(12)
            .style(text_color(theme::ON_SURFACE_VARIANT)),
            theme::space(Length::Fill, Length::Shrink),
            refresh,
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into(),
    );

    if let Some(error) = &state.subscribed_error {
        children.push(error_box(error, "Try again", Message::RetrySubscribed, tokens));
    } else if state.subscribed_loading && !state.subscribed_loaded {
        children.push(loading("Loading your subscriptions…", tokens));
    } else {
        let items: Vec<&WorkshopItem> = state
            .subscribed_order
            .iter()
            .filter_map(|id| state.known.get(id))
            .collect();
        if items.is_empty() {
            children.push(empty_note(
                "You are not subscribed to any Workshop items for this game. Press Subscribe on an item to add it here.",
                tokens,
            ));
        } else {
            let cards: Vec<Element<'a, Message>> = items
                .iter()
                .map(|item| item_card(state, item, tokens))
                .collect();
            children.push(FlowRow::new(cards, 14.0).line_spacing(14.0).width(Length::Fill).into());
        }
    }
    column(children).spacing(12).width(Length::Fill).into()
}

fn installed_view<'a>(state: &'a State, _library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    let app_label = state.game.map(|id| id.0.to_string()).unwrap_or_default();
    children.push(
        row![
            text("Installed items").size(17).font(medium()),
            text(if state.installed_loaded {
                format!("{} items", state.installed.len())
            } else {
                String::new()
            })
            .size(12)
            .style(text_color(theme::ON_SURFACE_VARIANT)),
            theme::space(Length::Fill, Length::Shrink),
            text(format!("workshop/content/{app_label}/<item>"))
                .size(11)
                .style(text_color(theme::ON_SURFACE_VARIANT)),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into(),
    );
    if let Some(error) = &state.installed_error {
        children.push(text(error.clone()).size(13).style(text_color(theme::ERROR)).into());
    }
    if !state.installed_loaded {
        children.push(loading("Reading the installed items…", tokens));
    } else if state.installed.is_empty() {
        children.push(empty_note(
            "No Workshop items are installed for this game yet. Open an item and press Download to install it.",
            tokens,
        ));
    } else {
        let cards: Vec<Element<'a, Message>> = state
            .installed
            .iter()
            .map(|entry| installed_card(state, entry, tokens))
            .collect();
        children.push(FlowRow::new(cards, 14.0).line_spacing(14.0).width(Length::Fill).into());
    }
    column(children).spacing(12).width(Length::Fill).into()
}

fn installed_card<'a>(state: &'a State, entry: &'a InstalledWorkshopItem, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    if let Some(item) = state.known.get(&entry.item_id) {
        let image_el: Element<'a, Message> = preview_slot(state, &item.preview_url, Length::Fill, 104.0, tokens);
        let open = mouse_area(
            column![
                image_el,
                text(item.title.clone()).size(13).font(medium()).width(Length::Fill),
            ]
            .spacing(7)
            .width(Length::Fill),
        )
        .on_press(Message::OpenItem(item.id));
        children.push(open.into());
        if has_update(state, item) {
            children.push(row![chip("Update available", theme::Role::Warning, tokens)].into());
        }
    } else {
        children.push(
            text(format!("Workshop item {}", entry.item_id))
                .size(13)
                .font(medium())
                .width(Length::Fill)
                .into(),
        );
    }
    children.push(
        text(format!("{} on disk", fmt_disk_bytes(entry.size)))
            .size(11)
            .style(text_color(theme::ON_SURFACE_VARIANT))
            .into(),
    );
    let removing = state.removing == Some(entry.item_id);
    let remove_content: Element<'a, Message> = if removing {
        row![
            Spinner::new(13.0, tokens.on_secondary_container())
                .track_visible(false)
                .thickness(2.0)
                .view(),
            text("Removing…").size(12),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into()
    } else {
        text("Remove").size(12).font(medium()).into()
    };
    let remove = AnimatedButton::new(remove_content)
        .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
        .clip_radius(theme::PILL)
        .on_press_maybe(if removing { None } else { Some(Message::Remove(entry.item_id)) })
        .disabled(removing)
        .style(theme::button_style::tonal(tokens));
    children.push(
        row![
            AnimatedButton::new(text("Details").size(12).font(medium()))
                .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
                .clip_radius(theme::PILL)
                .on_press(Message::OpenItem(entry.item_id))
                .style(theme::button_style::tonal(tokens)),
            theme::space(Length::Fill, Length::Shrink),
            remove,
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into(),
    );
    container(column(children).spacing(8).width(Length::Fill))
        .width(Length::Fixed(CARD_WIDTH))
        .padding(10)
        .style(theme::surface::card)
        .into()
}

fn detail_view<'a>(
    state: &'a State,
    library: &'a library::State,
    item_id: u64,
    tokens: Tokens,
) -> Element<'a, Message> {
    let back = AnimatedButton::new(
        row![
            icon(icons::BACK, 17.0, move |_t| tokens.on_secondary_container()),
            text("Back to Workshop").size(13),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(8.0, 14.0, 8.0, 14.0))
    .clip_radius(theme::PILL)
    .on_press(Message::Back)
    .style(theme::button_style::tonal(tokens));
    let mut children: Vec<Element<'a, Message>> = vec![container(back).into()];

    let Some(item) = state.known.get(&item_id) else {
        let installed_entry = state.installed_entry(item_id);
        match installed_entry {
            Some(entry) => {
                children.push(section_card(
                    format!("Workshop item {item_id}"),
                    text(format!(
                        "Installed · {} on disk. The description is not loaded yet.",
                        fmt_disk_bytes(entry.size)
                    ))
                    .size(13)
                    .into(),
                    tokens,
                ));
                children.push(
                    row![
                        AnimatedButton::new(text("Load details").size(14).font(medium()))
                            .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
                            .clip_radius(theme::PILL)
                            .on_press(Message::RetryDetails(item_id))
                            .style(theme::button_style::tonal(tokens)),
                        remove_button(state, item_id, tokens),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .into(),
                );
            }
            None => {
                if state.details_requested.contains(&item_id) {
                    children.push(loading("Loading the Workshop item…", tokens));
                } else {
                    children.push(empty_note(
                        "The details of this item could not be loaded. Press Load details to try again.",
                        tokens,
                    ));
                    children.push(
                        AnimatedButton::new(text("Load details").size(14).font(medium()))
                            .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
                            .clip_radius(theme::PILL)
                            .on_press(Message::RetryDetails(item_id))
                            .style(theme::button_style::tonal(tokens))
                            .into(),
                    );
                }
            }
        }
        return column(children).spacing(14).width(Length::Fill).into();
    };

    // Hero preview image.
    children.push(preview_slot(state, &item.preview_url, Length::Fill, 240.0, tokens));

    let app_id = state.game.unwrap_or(AppId(item.app_id));
    let installed_entry = state.installed_entry(item.id);
    let subscribed = state.subscribed_ids.contains(&item.id);
    let mut badges: Vec<Element<'a, Message>> = Vec::new();
    if installed_entry.is_some() {
        badges.push(chip("Installed", theme::Role::Success, tokens));
    }
    if has_update(state, item) {
        badges.push(chip("Update available", theme::Role::Warning, tokens));
    }
    if subscribed {
        badges.push(chip("Subscribed", theme::Role::Accent, tokens));
    }
    for tag in item.tags.iter().take(4) {
        badges.push(chip(tag.clone(), theme::Role::Neutral, tokens));
    }
    let mut title_children: Vec<Element<'a, Message>> = vec![
        text(item.title.clone()).size(26).font(medium()).width(Length::Fill).into(),
    ];
    if !badges.is_empty() {
        title_children.push(FlowRow::new(badges, 6.0).line_spacing(6.0).width(Length::Fill).into());
    }
    let mut meta_parts: Vec<String> = Vec::new();
    meta_parts.push(format!("{} subscribers", item.subscriptions));
    if item.favorited > 0 {
        meta_parts.push(format!("{} favorites", item.favorited));
    }
    if item.file_size > 0 {
        meta_parts.push(fmt_disk_bytes(item.file_size));
    }
    let updated = format_date(item.time_updated);
    if !updated.is_empty() {
        meta_parts.push(format!("Updated {updated}"));
    }
    title_children.push(
        text(meta_parts.join(" · "))
            .size(12)
            .style(text_color(theme::ON_SURFACE_VARIANT))
            .width(Length::Fill)
            .into(),
    );
    children.push(column(title_children).spacing(8).width(Length::Fill).into());

    // Action buttons.
    let busy_sub = state.subscription_busy == Some(item.id);
    let sub_btn = AnimatedButton::new(
        row![
            icon(
                if subscribed { icons::HEART_FILLED } else { icons::HEART },
                17.0,
                move |_t| if subscribed { theme::hex(0xff8fa3) } else { tokens.on_secondary_container() },
            ),
            text(if subscribed { "Subscribed" } else { "Subscribe" }).size(14),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
    .clip_radius(theme::PILL)
    .on_press_maybe(if busy_sub {
        None
    } else {
        Some(if subscribed {
            Message::Unsubscribe(item.id)
        } else {
            Message::Subscribe(item.id)
        })
    })
    .disabled(busy_sub)
    .style(theme::button_style::tonal(tokens));
    let mut actions: Vec<Element<'a, Message>> = vec![sub_btn.into()];

    let game_installed = game_installed(library, app_id);
    let current_download = state.current_download().filter(|download| download.item_id == item.id);
    let downloadable = item.manifest_id != 0 || !item.legacy_url.trim().is_empty();
    if let Some(download) = current_download {
        if download.paused {
            let resume = AnimatedButton::new(
                row![
                    icon(icons::PLAY, 17.0, move |_t| tokens.on_primary()),
                    text("Resume download").size(14).font(medium()),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
            .clip_radius(theme::PILL)
            .on_press(Message::ResumeDownload)
            .style(theme::button_style::filled(tokens));
            actions.push(resume.into());
        } else if !download.preparing {
            let pause = AnimatedButton::new(
                row![
                    icon(icons::PAUSE, 17.0, move |_t| tokens.on_secondary_container()),
                    text("Pause download").size(14).font(medium()),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
            .clip_radius(theme::PILL)
            .on_press(Message::PauseDownload)
            .style(theme::button_style::tonal(tokens));
            actions.push(pause.into());
        }
        let cancel = AnimatedButton::new(text("Cancel download").size(14).font(medium()))
            .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
            .clip_radius(theme::PILL)
            .on_press(Message::CancelDownload)
            .style(theme::button_style::tonal(tokens));
        actions.push(cancel.into());
    } else if game_installed && downloadable {
        let label = match installed_entry {
            Some(entry) if item.manifest_id != 0 && entry.manifest_id != item.manifest_id => "Update",
            Some(_) => "Reinstall",
            None => "Download",
        };
        let disabled = state.any_download().is_some();
        let download_btn = AnimatedButton::new(
            row![
                icon(icons::DOWNLOADS, 17.0, move |_t| tokens.on_primary()),
                text(label).size(14).font(medium()),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(theme::padding4(10.0, 22.0, 10.0, 22.0))
        .clip_radius(theme::PILL)
        .on_press_maybe(if disabled { None } else { Some(Message::Download(item.id)) })
        .disabled(disabled)
        .style(theme::button_style::filled(tokens));
        actions.push(download_btn.into());
    }
    if installed_entry.is_some() {
        actions.push(remove_button(state, item.id, tokens));
    }
    // Vote up (a second click takes the vote back).
    let voted_up = state.votes.get(&item.id).copied().unwrap_or(false);
    let voting = state.voting == Some(item.id);
    let vote_btn = AnimatedButton::new(
        row![
            icon(
                icons::THUMB_UP,
                17.0,
                move |_t| if voted_up { tokens.on_secondary_container() } else { theme::ON_SURFACE_VARIANT },
            ),
            text(if voted_up {
                format!("Voted up · {}", item.votes_up)
            } else {
                format!("Vote up · {}", item.votes_up)
            })
            .size(14),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(10.0, 18.0, 10.0, 18.0))
    .clip_radius(theme::PILL)
    .on_press_maybe(if voting { None } else { Some(Message::Vote(item.id, true)) })
    .disabled(voting)
    .style(theme::button_style::tonal(tokens));
    actions.push(vote_btn.into());
    // A collection can be subscribed to at once.
    if item.file_type == 2 && !item.children.is_empty() {
        let busy = state.collection_busy;
        let label = format!("Subscribe to all ({})", item.children.len());
        let collection_btn = AnimatedButton::new(text(label).size(14))
            .padding(theme::padding4(10.0, 18.0, 10.0, 18.0))
            .clip_radius(theme::PILL)
            .on_press_maybe(if busy { None } else { Some(Message::SubscribeCollection(item.id)) })
            .disabled(busy)
            .style(theme::button_style::filled(tokens));
        actions.push(collection_btn.into());
    }
    let open_btn = AnimatedButton::new(
        row![
            icon(icons::EXTERNAL, 17.0, move |_t| tokens.on_secondary_container()),
            text("Open in Browser").size(14),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
    .clip_radius(theme::PILL)
    .on_press(Message::OpenUrl(item.page_url()))
    .style(theme::button_style::tonal(tokens));
    actions.push(open_btn.into());
    children.push(FlowRow::new(actions, 8.0).line_spacing(8.0).width(Length::Fill).into());

    // Download state of this item.
    if let Some(download) = state.current_download().filter(|download| download.item_id == item.id) {
        let mut progress_children: Vec<Element<'a, Message>> = Vec::new();
        let line = if download.paused {
            format!(
                "Paused “{}” · {} of {} · {}%",
                download.title,
                fmt_disk_bytes(download.bytes_done),
                fmt_disk_bytes(download.bytes_total),
                (download.fraction() * 100.0).floor() as u32
            )
        } else if download.preparing || download.bytes_total == 0 {
            format!("Preparing “{}”…", download.title)
        } else {
            format!(
                "Downloading “{}” · {} of {} · {}%",
                download.title,
                fmt_disk_bytes(download.bytes_done),
                fmt_disk_bytes(download.bytes_total),
                (download.fraction() * 100.0).floor() as u32
            )
        };
        progress_children.push(text(line).size(13).width(Length::Fill).into());
        progress_children.push(
            progress_bar(0.0..=1.0, download.fraction())
                .length(Length::Fill)
                .girth(6.0)
                .into(),
        );
        children.push(
            container(column(progress_children).spacing(8).width(Length::Fill))
                .width(Length::Fill)
                .padding(theme::padding4(14.0, 18.0, 14.0, 18.0))
                .style(theme::surface::card)
                .into(),
        );
    }
    if let Some((_, error)) = state.download_error.as_ref().filter(|(id, _)| *id == item.id) {
        children.push(
            container(
                text(error.clone())
                    .size(13)
                    .style(text_color(theme::ERROR))
                    .width(Length::Fill),
            )
            .width(Length::Fill)
            .padding(theme::padding4(12.0, 16.0, 12.0, 16.0))
            .style(theme::surface::card)
            .into(),
        );
    }
    if !game_installed {
        let game_title = library
            .game(app_id)
            .map(|game| game.name.clone())
            .unwrap_or_else(|| "this game".to_string());
        let note = match library.game(app_id).map(|game| &game.status) {
            Some(InstallStatus::Running) | Some(InstallStatus::Launching) => {
                "Stop the game first. Workshop items are downloaded while the game is not running.".to_string()
            }
            Some(InstallStatus::Installing { .. })
            | Some(InstallStatus::Paused { .. })
            | Some(InstallStatus::Updating { .. })
            | Some(InstallStatus::Verifying { .. })
            | Some(InstallStatus::Queued) => {
                "Wait until the game is fully installed. Then you can download Workshop items for it.".to_string()
            }
            _ => format!(
                "Install {game_title} first. Workshop items go into the game's library folder."
            ),
        };
        children.push(
            text(note)
                .size(12)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .into(),
        );
    } else if !downloadable {
        children.push(
            text("This Workshop item has no downloadable content.")
                .size(12)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .into(),
        );
    }

    // Description.
    if item.description.is_empty() {
        children.push(empty_note("This item has no description.", tokens));
    } else {
        let description = shorten(&item.description, MAX_DESCRIPTION_CHARS);
        children.push(section_card(
            "Description",
            text(description).size(13).width(Length::Fill).into(),
            tokens,
        ));
    }

    // Items of a collection: compact cards that open the item.
    if item.file_type == 2 && !item.children.is_empty() {
        let cards: Vec<Element<'a, Message>> = item
            .children
            .iter()
            .map(|child| {
                let child_item = state.known.get(child);
                let title = child_item
                    .map(|known| known.title.clone())
                    .unwrap_or_else(|| format!("Workshop item {child}"));
                let meta = child_item
                    .map(|known| format!("{} subscribers", known.subscriptions))
                    .unwrap_or_default();
                let content = column![
                    text(title).size(13).font(medium()).width(Length::Fixed(220.0)),
                    text(meta).size(11).style(text_color(theme::ON_SURFACE_VARIANT)),
                ]
                .spacing(2);
                AnimatedButton::new(content)
                    .padding(theme::padding4(10.0, 12.0, 10.0, 12.0))
                    .clip_radius(20.0)
                    .on_press(Message::OpenItem(*child))
                    .style(theme::button_style::card)
                    .into()
            })
            .collect();
        children.push(section_card(
            format!("Items in this collection ({})", item.children.len()),
            FlowRow::new(cards, 10.0).line_spacing(10.0).width(Length::Fill).into(),
            tokens,
        ));
    }

    // Extra preview images.
    let previews: Vec<&String> = item
        .previews
        .iter()
        .filter(|url| !url.trim().is_empty() && **url != item.preview_url)
        .take(MAX_DETAIL_PREVIEWS)
        .collect();
    if !previews.is_empty() {
        let shots: Vec<Element<'a, Message>> = previews
            .iter()
            .map(|url| preview_img(state, url, tokens))
            .collect();
        children.push(section_card(
            "Preview images",
            FlowRow::new(shots, 10.0).line_spacing(10.0).width(Length::Fill).into(),
            tokens,
        ));
    }

    // Comments from the Steam Community.
    children.push(section_card(
        "Comments",
        comments_block(state, item, tokens),
        tokens,
    ));

    column(children).spacing(14).width(Length::Fill).into()
}

fn comments_block<'a>(state: &'a State, item: &'a WorkshopItem, tokens: Tokens) -> Element<'a, Message> {
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    if state.comments_loading && state.comments.is_none() {
        return loading("Loading comments…", tokens);
    }
    if let Some(error) = &state.comments_error {
        if state.comments.is_none() {
            children.push(error_box(error, "Try again", Message::LoadComments(item.id), tokens));
            return column(children).spacing(10).width(Length::Fill).into();
        }
    }
    let Some(comments) = state.comments.as_ref() else {
        return AnimatedButton::new(text("Load comments").size(13))
            .padding(theme::padding4(8.0, 16.0, 8.0, 16.0))
            .clip_radius(theme::PILL)
            .on_press(Message::LoadComments(item.id))
            .style(theme::button_style::tonal(tokens))
            .into();
    };
    let count = comments.total.max(comments.comments.len() as u32);
    children.push(
        text(format!("{count} comments")).size(12).style(text_color(theme::ON_SURFACE_VARIANT)).into(),
    );
    if comments.can_post {
        let can_post = !state.comment_draft.trim().is_empty() && !state.comment_posting;
        let input = text_input("Write a comment…", &state.comment_draft)
            .on_input(Message::CommentDraftChanged)
            .on_submit(Message::PostComment)
            .padding(theme::padding4(10.0, 14.0, 10.0, 14.0))
            .size(13)
            .width(Length::Fill)
            .style(theme::input_style::normal(tokens));
        let post = AnimatedButton::new(text(if state.comment_posting { "Posting…" } else { "Post" }).size(13))
            .padding(theme::padding4(9.0, 18.0, 9.0, 18.0))
            .clip_radius(theme::PILL)
            .on_press_maybe(if can_post { Some(Message::PostComment) } else { None })
            .disabled(!can_post)
            .style(theme::button_style::filled(tokens));
        children.push(row![input, post].spacing(8).align_y(Alignment::Center).width(Length::Fill).into());
    } else {
        children.push(
            text("You cannot post comments on this item.")
                .size(12)
                .style(text_color(theme::ON_SURFACE_VARIANT))
                .into(),
        );
    }
    if comments.comments.is_empty() {
        children.push(text("No comments yet.").size(13).style(text_color(theme::ON_SURFACE_VARIANT)).into());
    } else {
        for comment in &comments.comments {
            let mut header: Vec<Element<'a, Message>> = vec![
                text(format!("Steam user {}", comment.author)).size(12).font(medium()).into(),
                text(format_date(comment.timestamp))
                    .size(11)
                    .style(text_color(theme::ON_SURFACE_VARIANT))
                    .into(),
            ];
            if comment.upvotes != 0 {
                header.push(
                    text(format!("+{}", comment.upvotes))
                        .size(11)
                        .style(text_color(theme::ON_SURFACE_VARIANT))
                        .into(),
                );
            }
            children.push(
                container(theme::space(Length::Fill, Length::Fixed(1.0)))
                    .width(Length::Fill)
                    .style(theme::surface::divider)
                    .into(),
            );
            children.push(row(header).spacing(10).align_y(Alignment::Center).into());
            children.push(text(comment.text.clone()).size(13).width(Length::Fill).into());
        }
    }
    column(children).spacing(8).width(Length::Fill).into()
}

fn remove_button<'a>(state: &'a State, item_id: u64, tokens: Tokens) -> Element<'a, Message> {
    let removing = state.removing == Some(item_id);
    let content: Element<'a, Message> = if removing {
        row![
            Spinner::new(15.0, tokens.on_secondary_container())
                .track_visible(false)
                .thickness(2.0)
                .view(),
            text("Removing…").size(14),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    } else {
        row![
            icon(icons::TRASH, 17.0, move |_t| tokens.on_secondary_container()),
            text("Remove").size(14),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    };
    AnimatedButton::new(content)
        .padding(theme::padding4(10.0, 20.0, 10.0, 20.0))
        .clip_radius(theme::PILL)
        .on_press_maybe(if removing { None } else { Some(Message::Remove(item_id)) })
        .disabled(removing || state.removing.is_some())
        .style(theme::button_style::tonal(tokens))
        .into()
}

/// A preview image: the loaded picture, a spinner while it downloads, or a
/// clear "No preview" tile when Steam has no image or the download failed.
fn preview_slot<'a>(state: &'a State, url: &str, width: Length, height: f32, tokens: Tokens) -> Element<'a, Message> {
    if let Some(handle) = state.images.get(url).map(|path| state.art.file(path)) {
        return image(handle)
            .width(width)
            .height(Length::Fixed(height))
            .content_fit(ContentFit::Cover)
            .border_radius(10.0)
            .into();
    }
    let failed = url.trim().is_empty() || state.images_failed.contains(url);
    let body: Element<'a, Message> = if failed {
        column![
            icon(icons::INFO, 20.0, move |_t| theme::ON_SURFACE_VARIANT),
            text("No preview").size(11).style(text_color(theme::ON_SURFACE_VARIANT)),
        ]
        .spacing(4)
        .align_x(Alignment::Center)
        .into()
    } else {
        column![
            Spinner::new(18.0, tokens.primary()).track_visible(false).thickness(2.0).view(),
            text("Loading preview…").size(11).style(text_color(theme::ON_SURFACE_VARIANT)),
        ]
        .spacing(4)
        .align_x(Alignment::Center)
        .into()
    };
    container(body)
        .width(width)
        .height(Length::Fixed(height))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .clip(true)
        .style(|_t: &Theme| container::Style {
            background: Some(Background::Color(theme::SURFACE_HIGH)),
            border: Border { radius: 10.0.into(), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}

fn item_card<'a>(state: &'a State, item: &'a WorkshopItem, tokens: Tokens) -> Element<'a, Message> {
    let image_el: Element<'a, Message> = preview_slot(state, &item.preview_url, Length::Fill, 104.0, tokens);
    let open = mouse_area(
        column![
            image_el,
            text(item.title.clone()).size(13).font(medium()).width(Length::Fill),
        ]
        .spacing(7)
        .width(Length::Fill),
    )
    .on_press(Message::OpenItem(item.id));
    let mut children: Vec<Element<'a, Message>> = vec![open.into()];

    let mut badges: Vec<Element<'a, Message>> = Vec::new();
    if state.installed_entry(item.id).is_some() {
        badges.push(chip("Installed", theme::Role::Success, tokens));
    }
    if state.subscribed_ids.contains(&item.id) {
        badges.push(chip("Subscribed", theme::Role::Accent, tokens));
    }
    if has_update(state, item) {
        badges.push(chip("Update", theme::Role::Warning, tokens));
    }
    if !badges.is_empty() {
        children.push(row(badges).spacing(5).align_y(Alignment::Center).into());
    }

    let mut meta_parts: Vec<String> = vec![format!("{} subscribers", item.subscriptions)];
    if item.file_size > 0 {
        meta_parts.push(fmt_disk_bytes(item.file_size));
    }
    children.push(
        text(meta_parts.join(" · "))
            .size(11)
            .style(text_color(theme::ON_SURFACE_VARIANT))
            .into(),
    );

    let subscribed = state.subscribed_ids.contains(&item.id);
    let busy = state.subscription_busy == Some(item.id);
    let sub_label = if busy {
        "…".to_string()
    } else if subscribed {
        "Unsubscribe".to_string()
    } else {
        "Subscribe".to_string()
    };
    let mut sub_button = AnimatedButton::new(text(sub_label).size(12).font(medium()))
        .padding(theme::padding4(6.0, 12.0, 6.0, 12.0))
        .clip_radius(theme::PILL)
        .on_press_maybe(if busy {
            None
        } else {
            Some(if subscribed {
                Message::Unsubscribe(item.id)
            } else {
                Message::Subscribe(item.id)
            })
        })
        .disabled(busy);
    sub_button = if subscribed {
        sub_button.style(theme::button_style::tonal(tokens))
    } else {
        sub_button.style(theme::button_style::filled(tokens))
    };
    let downloading = state
        .current_download()
        .map(|download| download.item_id == item.id)
        .unwrap_or(false);
    let mut footer: Vec<Element<'a, Message>> = vec![sub_button.into()];
    if downloading {
        footer.push(chip("Downloading…", theme::Role::Warning, tokens));
    }
    children.push(row(footer).spacing(6).align_y(Alignment::Center).into());

    container(column(children).spacing(8).width(Length::Fill))
        .width(Length::Fixed(CARD_WIDTH))
        .padding(10)
        .style(theme::surface::card)
        .into()
}

fn search_bar<'a>(state: &'a State, tokens: Tokens) -> Element<'a, Message> {
    let input = text_input("Search this game's Workshop…", &state.search)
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
    let search_btn = AnimatedButton::new(text("Search").size(14).font(medium()))
        .padding(theme::padding4(11.0, 22.0, 11.0, 22.0))
        .clip_radius(theme::PILL)
        .on_press(Message::SearchSubmit)
        .style(theme::button_style::tonal(tokens));
    row![stack(layers).width(Length::Fill), search_btn]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
}

fn preview_img<'a>(state: &'a State, url: &str, tokens: Tokens) -> Element<'a, Message> {
    preview_slot(state, url, Length::Fixed(236.0), 133.0, tokens)
}

/// The list of games in the library, installed games first.
fn game_picker<'a>(library: &'a library::State, current: Option<AppId>, tokens: Tokens) -> Element<'a, Message> {
    let mut installed: Vec<&crate::data::model::Game> = Vec::new();
    let mut others: Vec<&crate::data::model::Game> = Vec::new();
    for game in library.games() {
        match game.status {
            InstallStatus::Installed { .. } | InstallStatus::Launching | InstallStatus::Running => installed.push(game),
            _ => others.push(game),
        }
    }
    let by_name = |a: &&crate::data::model::Game, b: &&crate::data::model::Game| a.name.to_lowercase().cmp(&b.name.to_lowercase());
    installed.sort_by(by_name);
    others.sort_by(by_name);
    let mut children: Vec<Element<'a, Message>> = Vec::new();
    children.push(
        text("Choose a game to open its Steam Workshop. Installed games are listed first.")
            .size(13)
            .style(text_color(theme::ON_SURFACE_VARIANT))
            .into(),
    );
    if installed.is_empty() && others.is_empty() {
        children.push(empty_note("Your library is empty. Sign in and load your games first.", tokens));
        return column(children).spacing(14).width(Length::Fill).into();
    }
    if !installed.is_empty() {
        children.push(game_picker_section("Installed games", &installed, current, tokens));
    }
    if !others.is_empty() {
        children.push(game_picker_section("Other games in your library", &others, current, tokens));
    }
    column(children).spacing(14).width(Length::Fill).into()
}

fn game_picker_section<'a>(
    title: &'static str,
    games: &[&'a crate::data::model::Game],
    current: Option<AppId>,
    tokens: Tokens,
) -> Element<'a, Message> {
    let rows: Vec<Element<'a, Message>> = games
        .iter()
        .map(|game| {
            let status = match &game.status {
                InstallStatus::Installed { .. } => "Installed",
                InstallStatus::Running | InstallStatus::Launching => "Running",
                InstallStatus::Installing { .. } | InstallStatus::Paused { .. } | InstallStatus::Updating { .. } => {
                    "Installing"
                }
                InstallStatus::Verifying { .. } => "Checking files",
                InstallStatus::Queued => "Queued",
                InstallStatus::NotInstalled | InstallStatus::Failed { .. } => "Not installed",
            };
            let selected = current == Some(game.app_id);
            let content = row![
                text(game.name.clone()).size(14).font(medium()),
                theme::space(Length::Fill, Length::Shrink),
                text(if selected { format!("{status} · Open now") } else { status.to_string() })
                    .size(11)
                    .style(text_color(theme::ON_SURFACE_VARIANT)),
            ]
            .align_y(Alignment::Center)
            .width(Length::Fill);
            AnimatedButton::new(content)
                .width(Length::Fill)
                .padding(theme::padding4(10.0, 16.0, 10.0, 16.0))
                .clip_radius(10.0)
                .on_press(Message::ChooseGame(game.app_id))
                .style(theme::button_style::tonal(tokens))
                .into()
        })
        .collect();
    section_card(title, column(rows).spacing(6).width(Length::Fill).into(), tokens)
}

// -- small helpers ------------------------------------------------------------

fn game_installed(library: &library::State, app_id: AppId) -> bool {
    matches!(
        library.game(app_id).map(|game| &game.status),
        Some(InstallStatus::Installed { .. })
    )
}

fn has_update(state: &State, item: &WorkshopItem) -> bool {
    item.manifest_id != 0
        && state
            .installed_entry(item.id)
            .map(|entry| entry.manifest_id != item.manifest_id)
            .unwrap_or(false)
}

fn medium() -> iced::Font {
    iced::Font {
        weight: iced::font::Weight::Medium,
        ..iced::Font::DEFAULT
    }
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
            border: Border {
                radius: 10.0.into(),
                ..Border::default()
            },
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
            icon(icons::WORKSHOP, 30.0, move |_t| icon_color),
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
        column![text(title.into()).size(16).font(medium()), body]
            .spacing(10)
            .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding(theme::padding4(18.0, 20.0, 18.0, 20.0))
    .style(theme::surface::card)
    .into()
}

fn format_date(unix: u32) -> String {
    if unix == 0 {
        return String::new();
    }
    let unix = unix as u64;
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

#[cfg(test)]
mod tests {
    use super::*;
    use steam_backend::WorkshopPage;

    fn item(id: u64) -> WorkshopItem {
        WorkshopItem {
            id,
            app_id: 4000,
            title: format!("Item {id}"),
            manifest_id: 1000 + id,
            ..WorkshopItem::default()
        }
    }

    fn page(total: u32, ids: &[u64]) -> WorkshopPage {
        WorkshopPage {
            total,
            items: ids.iter().map(|id| item(*id)).collect(),
        }
    }

    #[test]
    fn opening_a_game_loads_browse_subscribed_and_installed() {
        let mut state = State::new();
        let commands = state.ensure_loaded(Some((AppId(4000), "Test Game".to_string())));
        assert_eq!(commands.len(), 3);
        assert!(matches!(
            commands[0],
            Command::WorkshopBrowse {
                app_id: AppId(4000),
                sort: WorkshopSort::Trend,
                ..
            }
        ));
        assert!(matches!(commands[1], Command::WorkshopSubscribed { app_id: AppId(4000) }));
        assert!(matches!(commands[2], Command::WorkshopInstalled { app_id: AppId(4000) }));
        assert!(state.is_animating());
    }

    #[test]
    fn browse_pages_append_until_the_total_is_shown() {
        let mut state = State::new();
        state.ensure_loaded(Some((AppId(4000), "Test Game".to_string())));
        let first: Vec<u64> = (1..=30).collect();
        state.on_event(WorkshopEvent::Browse {
            app_id: 4000,
            page: 1,
            result: Ok(page(45, &first)),
        });
        assert_eq!(state.items.len(), 30);
        assert!(!state.list_loading);
        let more = state.load_more().unwrap();
        assert!(matches!(more, Command::WorkshopMore { page: 2, .. }));
        let second: Vec<u64> = (31..=45).collect();
        state.on_event(WorkshopEvent::Browse {
            app_id: 4000,
            page: 2,
            result: Ok(page(45, &second)),
        });
        assert_eq!(state.items.len(), 45);
        assert!(state.load_more().is_none());
    }

    #[test]
    fn subscribe_and_unsubscribe_update_the_subscribed_list() {
        let mut state = State::new();
        state.ensure_loaded(Some((AppId(4000), "Test Game".to_string())));
        state.on_event(WorkshopEvent::Browse {
            app_id: 4000,
            page: 1,
            result: Ok(page(1, &[7])),
        });
        state.on_event(WorkshopEvent::Subscribed {
            app_id: 4000,
            result: Ok(page(0, &[])),
        });
        let command = state.toggle_subscription(7).unwrap();
        assert!(matches!(command, Command::WorkshopSubscribe { item_id: 7, .. }));
        state.on_event(WorkshopEvent::Subscription {
            app_id: 4000,
            item_id: 7,
            subscribed: true,
            failed: None,
        });
        assert!(state.subscribed_ids.contains(&7));
        assert_eq!(state.subscribed_order, vec![7]);
        let command = state.toggle_subscription(7).unwrap();
        assert!(matches!(command, Command::WorkshopUnsubscribe { item_id: 7, .. }));
        state.on_event(WorkshopEvent::Subscription {
            app_id: 4000,
            item_id: 7,
            subscribed: false,
            failed: None,
        });
        assert!(state.subscribed_ids.is_empty());
    }

    #[test]
    fn progress_survives_switching_to_another_game() {
        let mut state = State::new();
        state.ensure_loaded(Some((AppId(4000), "Test Game".to_string())));
        state.on_event(WorkshopEvent::Browse {
            app_id: 4000,
            page: 1,
            result: Ok(page(1, &[7])),
        });
        state.download(7).unwrap();
        state.on_event(WorkshopEvent::Progress {
            app_id: 4000,
            item_id: 7,
            bytes_done: 40,
            bytes_total: 100,
        });
        // Open the Workshop of another game, then come back.
        state.ensure_loaded(Some((AppId(5000), "Other Game".to_string())));
        assert!(state.current_download().is_none());
        state.on_event(WorkshopEvent::Progress {
            app_id: 4000,
            item_id: 7,
            bytes_done: 75,
            bytes_total: 100,
        });
        state.ensure_loaded(Some((AppId(4000), "Test Game".to_string())));
        let download = state.current_download().unwrap();
        assert_eq!(download.bytes_done, 75);
        assert_eq!(download.fraction(), 0.75);
        assert!(state.any_download().is_some());
    }

    #[test]
    fn a_details_answer_only_clears_its_own_request() {
        let mut state = State::new();
        state.ensure_loaded(Some((AppId(4000), "Test Game".to_string())));
        state.request_details(7).unwrap();
        state.request_details(8).unwrap();
        state.on_event(WorkshopEvent::Details {
            ids: vec![7],
            result: Ok(Vec::new()),
        });
        assert!(!state.details_requested.contains(&7));
        assert!(state.details_requested.contains(&8));
    }

    #[test]
    fn download_and_remove_change_the_installed_list() {
        let mut state = State::new();
        state.ensure_loaded(Some((AppId(4000), "Test Game".to_string())));
        state.on_event(WorkshopEvent::Browse {
            app_id: 4000,
            page: 1,
            result: Ok(page(1, &[7])),
        });
        let command = state.download(7).unwrap();
        assert!(matches!(command, Command::WorkshopDownload { item_id: 7, .. }));
        assert!(state.current_download().is_some());
        state.on_event(WorkshopEvent::Progress {
            app_id: 4000,
            item_id: 7,
            bytes_done: 50,
            bytes_total: 100,
        });
        let download = state.current_download().unwrap();
        assert!(!download.preparing);
        assert_eq!(download.fraction(), 0.5);
        let entry = InstalledWorkshopItem {
            item_id: 7,
            size: 100,
            manifest_id: 1007,
            time_updated: 1,
        };
        state.on_event(WorkshopEvent::InstalledItem {
            app_id: 4000,
            item_id: 7,
            title: "Item 7".to_string(),
            item: entry.clone(),
        });
        assert!(state.current_download().is_none());
        state.on_event(WorkshopEvent::Installed {
            app_id: 4000,
            items: vec![entry],
            error: None,
        });
        assert!(state.installed_entry(7).is_some());
        assert!(!has_update(&state, state.known.get(&7).unwrap()));
        let command = state.remove(7).unwrap();
        assert!(matches!(command, Command::WorkshopRemove { item_id: 7, .. }));
        state.on_event(WorkshopEvent::Removed {
            app_id: 4000,
            item_id: 7,
            failed: None,
        });
        assert!(state.installed_entry(7).is_none());
    }

    #[test]
    fn the_workshop_starts_with_the_game_list() {
        let mut state = State::new();
        // No game chosen yet: the view shows the list of games.
        assert!(state.game.is_none());
        assert!(state.ensure_loaded(None).is_empty());
        assert!(state.chosen_game().is_none());
        let commands = state.choose_game(Some((AppId(620), "Portal 2".to_string())));
        assert_eq!(commands.len(), 3);
        assert!(!state.picking);
        assert_eq!(state.chosen_game(), Some((AppId(620), "Portal 2".to_string())));
        // Going back to the list keeps the game choice for a refresh.
        state.open_game_picker();
        assert!(state.picking);
        assert_eq!(state.chosen_game(), Some((AppId(620), "Portal 2".to_string())));
    }

    #[test]
    fn a_workshop_download_shows_its_paused_state() {
        let mut state = State::new();
        state.choose_game(Some((AppId(4000), "Test Game".to_string())));
        let _ = state.download(9);
        state.on_event(WorkshopEvent::Preparing {
            app_id: 4000,
            item_id: 9,
            title: "Item 9".to_string(),
        });
        state.on_event(WorkshopEvent::Progress {
            app_id: 4000,
            item_id: 9,
            bytes_done: 400,
            bytes_total: 1000,
        });
        state.on_event(WorkshopEvent::DownloadPaused {
            app_id: 4000,
            item_id: 9,
            bytes_done: 400,
            bytes_total: 1000,
        });
        let download = state.current_download().expect("download");
        assert!(download.paused);
        assert_eq!(download.bytes_done, 400);
        // Resume re-uses the same entry and clears the paused flag.
        let _ = state.resume_download();
        state.on_event(WorkshopEvent::Preparing {
            app_id: 4000,
            item_id: 9,
            title: "Item 9".to_string(),
        });
        let download = state.current_download().expect("download");
        assert!(!download.paused);
    }
}
