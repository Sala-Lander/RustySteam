use std::collections::{HashMap, HashSet, VecDeque};

use iced::Element;

use steam_backend::Command;

use crate::data::art;
use crate::data::model::{
    fmt_disk_bytes, AppId, Game, InstallStatus, InstalledWorkshopItem, WorkshopComments, WorkshopEvent,
    WorkshopItem, WorkshopSort,
};
use crate::screens::library;
use crate::theme::Tokens;

mod ui;

const MAX_WORKSHOP_IMAGES: usize = 300;
const MAX_DETAIL_PREVIEWS: usize = 6;
const MAX_DESCRIPTION_CHARS: usize = 4000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Browse,
    Subscribed,
    Installed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerFilter {
    All,
    Installed,
    Other,
}

impl PickerFilter {
    pub const ALL: [PickerFilter; 3] = [PickerFilter::All, PickerFilter::Installed, PickerFilter::Other];

    pub fn label(self) -> &'static str {
        match self {
            PickerFilter::All => "All games",
            PickerFilter::Installed => "Installed",
            PickerFilter::Other => "Not installed",
        }
    }
}

struct DownloadUi {
    item_id: u64,
    preparing: bool,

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

#[derive(Debug, Default)]
pub struct Applied {

    pub image_urls: Vec<String>,

    pub snackbar: Option<String>,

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

    GallerySelect(usize),

    Refresh,
    LoadMore,
    Subscribe(u64),
    Unsubscribe(u64),
    Download(u64),
    PauseDownload,
    ResumeDownload,
    CancelDownload,

    OpenGamePicker,
    CloseGamePicker,
    PickerFilter(PickerFilter),
    PickerSearchChanged(String),
    PickerSearchClear,

    ChooseGame(AppId),
    Remove(u64),
    OpenUrl(String),
    RetryList,
    RetrySubscribed,
    RetryDetails(u64),

    LoadComments(u64),
    CommentDraftChanged(String),
    PostComment,

    Vote(u64, bool),

    SubscribeCollection(u64),
}

pub struct State {

    game: Option<AppId>,
    game_name: String,

    picking: bool,
    picker_filter: PickerFilter,
    picker_search: String,
    mode: Mode,

    sort: WorkshopSort,
    search: String,
    submitted_query: Option<String>,
    items: Vec<WorkshopItem>,
    total: u32,
    next_page: u32,
    list_loading: bool,
    list_loading_more: bool,
    list_error: Option<String>,

    subscribed_order: Vec<u64>,
    subscribed_ids: HashSet<u64>,
    subscribed_loaded: bool,
    subscribed_loading: bool,
    subscribed_error: Option<String>,
    installed: Vec<InstalledWorkshopItem>,
    installed_loaded: bool,
    installed_error: Option<String>,

    known: HashMap<u64, WorkshopItem>,
    detail: Option<u64>,

    gallery: usize,
    subscription_busy: Option<u64>,

    downloads: HashMap<u32, DownloadUi>,
    download_error: Option<(u64, String)>,
    removing: Option<u64>,
    details_requested: HashSet<u64>,

    votes: HashMap<u64, bool>,
    voting: Option<u64>,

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
            picker_filter: PickerFilter::All,
            picker_search: String::new(),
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
            gallery: 0,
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

    pub fn reset_account(&mut self) {
        self.game = None;
        self.game_name.clear();
        self.picking = false;
        self.picker_filter = PickerFilter::All;
        self.picker_search.clear();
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

            || !self.images_requested.is_empty()

            || self.downloads.values().any(|download| !download.paused)
    }

    fn current_download(&self) -> Option<&DownloadUi> {
        self.game.and_then(|id| self.downloads.get(&id.0))
    }

    fn any_download(&self) -> Option<&DownloadUi> {
        self.downloads.values().next()
    }

    pub fn has_game(&self) -> bool {
        self.game.is_some()
    }

    pub fn chosen_game(&self) -> Option<(AppId, String)> {
        self.game.map(|id| (id, self.game_name.clone()))
    }

    pub fn items(&self) -> &[WorkshopItem] {
        &self.items
    }

    pub fn sort(&self) -> WorkshopSort {
        self.sort
    }

    pub fn list_loading(&self) -> bool {
        self.list_loading
    }

    pub fn list_error(&self) -> Option<&str> {
        self.list_error.as_deref()
    }

    pub fn game(&self) -> Option<AppId> {
        self.game
    }

    pub fn is_subscribed(&self, item_id: u64) -> bool {
        self.subscribed_ids.contains(&item_id)
    }

    pub fn is_installed(&self, item_id: u64) -> bool {
        self.installed_entry(item_id).is_some()
    }

    pub fn has_item_update(&self, item: &WorkshopItem) -> bool {
        ui::has_update(self, item)
    }

    pub fn counts(&self) -> (usize, usize, usize) {
        let updates = self.items.iter().filter(|item| self.has_item_update(item)).count();
        (self.subscribed_ids.len(), self.installed.len(), updates)
    }

    pub fn image_path(&self, url: &str) -> Option<&str> {
        self.images.get(url).map(String::as_str)
    }

    pub fn image_failed(&self, url: &str) -> bool {
        self.images_failed.contains(url)
    }

    pub fn art(&self) -> &art::ArtCache {
        &self.art
    }

    pub fn sync_big_picture_images(&mut self) -> Vec<String> {
        let urls: Vec<String> = self.items.iter().map(|item| item.preview_url.clone()).collect();
        let needed: HashSet<String> = urls.iter().filter(|url| !url.is_empty()).cloned().collect();
        self.images_failed.retain(|url| needed.contains(url));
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
        for url in &urls {
            self.want_image(url, &mut out);
        }
        out
    }

    pub fn open_game_picker(&mut self) {
        self.picking = true;
        self.detail = None;
    }

    pub fn close_game_picker(&mut self) {
        self.picking = false;
    }

    pub fn is_picking(&self) -> bool {
        self.picking
    }

    pub fn picker_filter(&self) -> PickerFilter {
        self.picker_filter
    }

    pub fn picker_search(&self) -> &str {
        &self.picker_search
    }

    pub fn set_picker_filter(&mut self, filter: PickerFilter) {
        self.picker_filter = filter;
    }

    pub fn picker_search_changed(&mut self, value: String) {
        self.picker_search = value;
    }

    pub fn clear_picker_search(&mut self) {
        self.picker_search.clear();
    }

    fn picker_is_installed(status: &InstallStatus) -> bool {
        matches!(
            status,
            InstallStatus::Installed { .. } | InstallStatus::Launching | InstallStatus::Running
        )
    }

    pub fn picker_counts(&self, library: &library::State) -> (usize, usize) {
        let installed = library
            .games()
            .iter()
            .filter(|game| Self::picker_is_installed(&game.status))
            .count();
        (installed, library.games().len().saturating_sub(installed))
    }

    pub fn picker_groups<'a>(&self, library: &'a library::State) -> (Vec<&'a Game>, Vec<&'a Game>) {
        let query = self.picker_search.trim().to_lowercase();
        let mut installed: Vec<&Game> = Vec::new();
        let mut others: Vec<&Game> = Vec::new();
        for game in library.games() {
            let is_installed = Self::picker_is_installed(&game.status);
            let in_filter = match self.picker_filter {
                PickerFilter::All => true,
                PickerFilter::Installed => is_installed,
                PickerFilter::Other => !is_installed,
            };
            if !in_filter {
                continue;
            }
            if !query.is_empty() && !game.name.to_lowercase().contains(&query) {
                continue;
            }
            if is_installed {
                installed.push(game);
            } else {
                others.push(game);
            }
        }
        installed.sort_by_cached_key(|game| game.name.to_lowercase());
        others.sort_by_cached_key(|game| game.name.to_lowercase());
        (installed, others)
    }

    pub fn picker_art_targets(&self, library: &library::State) -> Vec<AppId> {
        let (installed, others) = self.picker_groups(library);
        installed
            .into_iter()
            .chain(others)
            .filter(|game| library.art().cover(game).is_none() || library.art().hero(game).is_none())
            .take(24)
            .map(|game| game.app_id)
            .collect()
    }

    pub fn choose_game(&mut self, game: Option<(AppId, String)>) -> Vec<Command> {
        self.picking = false;
        self.ensure_loaded(game)
    }

    pub fn ensure_loaded(&mut self, game: Option<(AppId, String)>) -> Vec<Command> {
        let Some((app_id, name)) = game else {
            self.game = None;
            return Vec::new();
        };
        if self.game == Some(app_id) {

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
        self.gallery = 0;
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
        self.gallery = 0;
        self.images_failed.clear();
    }

    pub fn select_gallery(&mut self, index: usize) {
        self.gallery = index;
    }

    pub fn refresh(&mut self) -> Vec<Command> {
        let Some(app_id) = self.game else {
            return Vec::new();
        };
        let mut commands = Vec::new();
        if !self.list_loading {
            self.items.clear();
            self.total = 0;
            self.next_page = 0;
            self.list_loading = true;
            self.list_loading_more = false;
            self.list_error = None;
            let (sort, search) = match &self.submitted_query {
                Some(query) => (WorkshopSort::TextSearch, query.clone()),
                None => (self.sort, String::new()),
            };
            commands.push(Command::WorkshopBrowse { app_id, sort, search });
        }
        if !self.subscribed_loading {
            self.subscribed_loading = true;
            self.subscribed_error = None;
            commands.push(Command::WorkshopSubscribed { app_id });
        }
        commands.push(Command::WorkshopInstalled { app_id });
        commands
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
        self.downloads.insert(
            app_id.0,
            DownloadUi {
                item_id,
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

    fn view_image_urls(&self) -> Vec<String> {
        if let Some(id) = self.detail {
            let Some(item) = self.known.get(&id) else {
                return Vec::new();
            };
            let mut urls = vec![item.preview_url.clone()];
            urls.extend(item.previews.iter().take(MAX_DETAIL_PREVIEWS).cloned());

            for child in &item.children {
                if let Some(child_item) = self.known.get(child) {
                    urls.push(child_item.preview_url.clone());
                }
            }

            urls.extend(self.items.iter().take(8).map(|other| other.preview_url.clone()));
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

    pub fn sync_images(&mut self) -> Vec<String> {
        let urls = self.view_image_urls();
        let needed: HashSet<String> = urls.iter().filter(|url| !url.is_empty()).map(|url| url.to_string()).collect();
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
        self.images_failed.retain(|url| needed.contains(url));
        for url in &urls {
            self.want_image(url, &mut out);
        }
        out
    }

    pub fn reset_image_cache(&mut self) {
        for path in self.images.values() {
            self.art.forget(path);
        }
        self.images.clear();
        self.images_requested.clear();
        self.image_order.clear();
        self.images_failed.clear();
    }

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

    pub fn on_event(&mut self, event: WorkshopEvent) -> Applied {
        let mut images = Vec::new();
        let mut snackbar = None;
        let mut details = Vec::new();
        match event {
            WorkshopEvent::Browse {
                app_id,
                page,
                sort,
                search,
                result,
            } => {
                let expected_sort = if self.submitted_query.is_some() {
                    WorkshopSort::TextSearch
                } else {
                    self.sort
                };
                let expected_search = self.submitted_query.clone().unwrap_or_default();
                if self.game != Some(AppId(app_id)) || sort != expected_sort || search != expected_search {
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
            WorkshopEvent::Preparing { app_id, item_id, .. } => {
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

pub fn view<'a>(state: &'a State, library: &'a library::State, tokens: Tokens) -> Element<'a, Message> {
    ui::view(state, library, tokens)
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
    fn stale_browse_answer_for_an_older_sort_is_ignored() {
        let mut state = State::new();
        state.ensure_loaded(Some((AppId(4000), "Test Game".to_string())));
        assert!(state.choose_sort(WorkshopSort::Recent).is_some());
        state.on_event(WorkshopEvent::Browse {
            app_id: 4000,
            page: 1,
            sort: WorkshopSort::Trend,
            search: String::new(),
            result: Ok(page(2, &[1, 2])),
        });
        assert!(state.items.is_empty());
        assert!(state.list_loading);
        state.on_event(WorkshopEvent::Browse {
            app_id: 4000,
            page: 1,
            sort: WorkshopSort::Recent,
            search: String::new(),
            result: Ok(page(1, &[7])),
        });
        assert_eq!(state.items.len(), 1);
        assert!(!state.list_loading);
    }

    #[test]
    fn browse_pages_append_until_the_total_is_shown() {
        let mut state = State::new();
        state.ensure_loaded(Some((AppId(4000), "Test Game".to_string())));
        let first: Vec<u64> = (1..=30).collect();
        state.on_event(WorkshopEvent::Browse {
            app_id: 4000,
            page: 1,
            sort: WorkshopSort::Trend,
            search: String::new(),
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
            sort: WorkshopSort::Trend,
            search: String::new(),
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
            sort: WorkshopSort::Trend,
            search: String::new(),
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
            sort: WorkshopSort::Trend,
            search: String::new(),
            result: Ok(page(1, &[7])),
        });
        state.download(7).unwrap();
        state.on_event(WorkshopEvent::Progress {
            app_id: 4000,
            item_id: 7,
            bytes_done: 40,
            bytes_total: 100,
        });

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
            sort: WorkshopSort::Trend,
            search: String::new(),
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
        assert!(!ui::has_update(&state, state.known.get(&7).unwrap()));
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

        assert!(state.game.is_none());
        assert!(state.ensure_loaded(None).is_empty());
        assert!(state.chosen_game().is_none());
        let commands = state.choose_game(Some((AppId(620), "Portal 2".to_string())));
        assert_eq!(commands.len(), 3);
        assert!(!state.picking);
        assert_eq!(state.chosen_game(), Some((AppId(620), "Portal 2".to_string())));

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

        let _ = state.resume_download();
        state.on_event(WorkshopEvent::Preparing {
            app_id: 4000,
            item_id: 9,
            title: "Item 9".to_string(),
        });
        let download = state.current_download().expect("download");
        assert!(!download.paused);
    }

    #[test]
    fn a_workshop_download_cannot_be_paused_while_preparing() {
        let mut state = State::new();
        state.choose_game(Some((AppId(4000), "Test Game".to_string())));
        let command = state.download(9);
        assert!(matches!(command, Some(Command::WorkshopDownload { item_id: 9, .. })));
        assert!(state.current_download().unwrap().preparing);

        assert!(state.pause_download().is_none());
        assert!(matches!(state.cancel_download(), Some(Command::WorkshopCancelDownload)));
    }

    #[test]
    fn refresh_reloads_browse_subscribed_and_installed() {
        let mut state = State::new();
        state.ensure_loaded(Some((AppId(4000), "Test Game".to_string())));
        state.on_event(WorkshopEvent::Browse {
            app_id: 4000,
            page: 1,
            sort: WorkshopSort::Trend,
            search: String::new(),
            result: Ok(page(1, &[7])),
        });
        state.on_event(WorkshopEvent::Subscribed {
            app_id: 4000,
            result: Ok(page(0, &[])),
        });
        let commands = state.refresh();
        assert_eq!(commands.len(), 3);
        assert!(matches!(commands[0], Command::WorkshopBrowse { app_id: AppId(4000), .. }));
        assert!(matches!(commands[1], Command::WorkshopSubscribed { app_id: AppId(4000) }));
        assert!(matches!(commands[2], Command::WorkshopInstalled { app_id: AppId(4000) }));

        let again = state.refresh();
        assert_eq!(again.len(), 1);
        assert!(matches!(again[0], Command::WorkshopInstalled { app_id: AppId(4000) }));
    }

    #[test]
    fn the_gallery_starts_at_the_first_preview_of_each_item() {
        let mut state = State::new();
        state.ensure_loaded(Some((AppId(4000), "Test Game".to_string())));
        state.select_gallery(2);
        assert_eq!(state.gallery, 2);
        let _ = state.open_item(7);
        assert_eq!(state.gallery, 0);
        state.select_gallery(1);
        state.back();
        assert_eq!(state.gallery, 0);
    }

    #[test]
    fn a_paused_download_and_pending_previews_drive_the_frame_loop() {
        let mut state = State::new();
        state.ensure_loaded(Some((AppId(4000), "Test Game".to_string())));
        state.on_event(WorkshopEvent::Browse {
            app_id: 4000,
            page: 1,
            sort: WorkshopSort::Trend,
            search: String::new(),
            result: Ok(page(0, &[])),
        });
        state.on_event(WorkshopEvent::Subscribed {
            app_id: 4000,
            result: Ok(page(0, &[])),
        });
        state.on_event(WorkshopEvent::Installed {
            app_id: 4000,
            items: Vec::new(),
            error: None,
        });
        assert!(!state.is_animating());
        state.images_requested.insert("https://cdn.example/preview.jpg".to_string());
        assert!(state.is_animating());
        state.images_requested.clear();
        let _ = state.download(9);
        assert!(state.is_animating());
        state.on_event(WorkshopEvent::Progress {
            app_id: 4000,
            item_id: 9,
            bytes_done: 10,
            bytes_total: 100,
        });
        state.on_event(WorkshopEvent::DownloadPaused {
            app_id: 4000,
            item_id: 9,
            bytes_done: 10,
            bytes_total: 100,
        });
        assert!(!state.is_animating());
    }
}
