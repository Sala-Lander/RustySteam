mod achievements;
mod art;
mod chatroom;
mod cloud;
mod commands;
mod connect;
mod details;
mod disk;
mod download_state;
mod errors;
mod friends;
mod install;
mod installed;
mod library;
mod login;
mod messages;
mod model;
mod paths;
mod profile;
pub mod settings;
mod session;
mod session_store;
mod screenshots;
mod social;
mod store;
mod workshop;

pub use errors::{download_error, launch_error};
pub use messages::*;
pub use model::*;
pub use paths::default_install_dir;
pub use screenshots::rustysteam_dir as screenshots_dir;
pub use steam_store::{
    default_country as default_store_country, find_country as find_store_country, normalize_country as normalize_store_country,
    store_countries, StoreBrowseBy, StoreCountry, StoreEvent, StoreFeatured, StoreGameDetails, StoreGuide, StoreListing,
    StoreMovie, StoreNewsItem, StorePlatforms, StorePrice, StoreReview, StoreReviewSummary, StoreReviews, StoreScreenshot,
    StoreSearch, StoreWishlist, STORE_CATEGORIES, STORE_GENRES, STORE_TAGS,
};
pub use steam_workshop::{
    InstalledWorkshopItem, WorkshopComment, WorkshopComments, WorkshopEvent, WorkshopItem, WorkshopPage, WorkshopSort,
};

use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Child;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::{Duration, Instant};

use steam_auth::{AuthSession, GuardKind as AuthGuardKind};
use steam_cm::CmConnection;
use steam_launch::{plan_launch, Target};
use steam_session::{LoggedOnSession, RawMessage, SessionError};
use tokio::sync::mpsc;
use tokio::time::Instant as TokioInstant;

use crate::details::GameDetails;
use crate::friends::ActiveSession;
use crate::friends::SocialState;
use crate::install::DownloadProgress;
use crate::login::{LoginEnd, LoginFuture, Relogin};
use crate::session_store::CachedSession;
use crate::achievements::{AchEnd, AchFuture, AchIconMsg, AchIconsFuture, AchJob};
use crate::cloud::{CloudEnd, CloudFuture, CloudJob};
use crate::install::{
    GameSession, InstallEnd, InstallRun, LaunchEnd, LaunchFuture, RunningGame, UpdateCheckEnd, UpdateCheckFuture,
};
use crate::library::{ArtFuture, ArtMsg, DetailsFuture, DetailsMsg, RefreshEnd, RefreshFuture};
use crate::session::{AfterRelogin, AwaitCode, ConnectFuture};
use crate::social::{ChatEnd, ChatFuture, ChatJob, SocialEnd, SocialFuture};

const RUNNING_POLL: Duration = Duration::from_millis(500);

const LIBRARY_REFRESH_INTERVAL: Duration = Duration::from_secs(300);

const RELOGIN_RETRY: Duration = Duration::from_secs(5);

const CONNECT_RETRY: Duration = Duration::from_secs(5);
const CONNECT_RETRY_MAX: Duration = Duration::from_secs(60);

const NETWORK_APPLY_POLL: Duration = Duration::from_secs(5);

const SOCIAL_POLL_INTERVAL: Duration = Duration::from_secs(3);

pub const OFFLINE_MESSAGE: &str = "No connection to Steam. Check your internet and try again.";

pub(crate) fn network_client_builder() -> reqwest::ClientBuilder {
    steam_cm::network::shared_http_builder().unwrap_or_else(|_| reqwest::Client::builder())
}

pub fn http_client() -> reqwest::Client {
    network_client_builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(60))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

static NEXT_TRACE: AtomicU64 = AtomicU64::new(1);

enum Step {
    Command(Option<Command>),
    Timer(Instant),
    Connected(Result<CmConnection, connect::ConnectFailure>),
    Login(LoginEnd),
    Install(InstallEnd),
    Launch(LaunchEnd),
    Progress(Option<DownloadProgress>),
    Art(Option<ArtMsg>),
    ArtJob,
    Details(Option<DetailsMsg>),
    DetailsJob,
    Refresh(RefreshEnd),
    Updates(UpdateCheckEnd),
    Social(SocialEnd),
    Chat(ChatEnd),
    Cloud(CloudEnd),
    Ach(AchEnd),
    AchIcons(Option<AchIconMsg>),
    AchIconsJob,
    StoreHttp(StoreEvent),
    StoreImage(Option<(String, Result<PathBuf, String>)>),
    StoreCm(store::StoreCmEnd),
    WorkshopCm(workshop::WorkshopCmEnd),
    WorkshopDownload(workshop::WorkshopDownloadEnd),
    WorkshopProgress(Option<steam_workshop::DownloadProgress>),
}

pub async fn run(mut commands: mpsc::Receiver<Command>, events: mpsc::Sender<Event>) {
    let mut actor = Actor::new(events);
    actor.saved = session_store::load().ok().flatten();

    actor.session_saved = actor.saved.is_some();
    if let Some(saved) = &actor.saved {
        if let Some(blob) = &saved.login.guard_data {
            actor.guard_data = Some((saved.login.account_name.to_ascii_lowercase(), blob.clone()));
        }
    }
    actor.emit(Event::Connection(ConnectionState::Connecting)).await;
    actor.emit_library().await;
    actor.start_connect();

    loop {
        let next = actor.next_deadline();

        let step = {
            let connect = &mut actor.connecting;
            let sign_in = &mut actor.login;
            let install_run = &mut actor.install_run;
            let launch_task = &mut actor.launching;
            let art_rx = &mut actor.art_rx;
            let art_task = &mut actor.art_task;
            let details_rx = &mut actor.details_rx;
            let details_task = &mut actor.details_task;
            let refresh_task = &mut actor.refresh_task;
            let updates_task = &mut actor.updates_task;
            let social_task = &mut actor.social_task;
            let chat_task = &mut actor.chat_task;
            let cloud_task = &mut actor.cloud_task;
            let ach_task = &mut actor.ach_task;
            let ach_icons_task = &mut actor.ach_icons_task;
            let ach_icons_rx = &mut actor.ach_icons_rx;
            let store_http_task = &mut actor.store_http_task;
            let store_image_done_rx = &mut actor.store_image_done_rx;
            let store_cm_task = &mut actor.store_cm_task;
            let workshop_cm_task = &mut actor.workshop_cm_task;
            let workshop_download_task = &mut actor.workshop_download_task;
            let workshop_progress_rx = &mut actor.workshop_progress_rx;
            let progress_rx = &mut actor.progress_rx;
            let commands = &mut commands;
            async move {
                let connection = async {
                    match connect.as_mut() {
                        Some(future) => future.await,
                        None => {
                            std::future::pending::<Result<CmConnection, connect::ConnectFailure>>().await
                        }
                    }
                };
                let login = async {
                    match sign_in.as_mut() {
                        Some(future) => future.await,
                        None => std::future::pending::<LoginEnd>().await,
                    }
                };
                let install = async {
                    match install_run.as_mut() {
                        Some(run) => run.future_mut().await,
                        None => std::future::pending::<InstallEnd>().await,
                    }
                };
                let launch = async {
                    match launch_task.as_mut() {
                        Some((_, _, future)) => future.await,
                        None => std::future::pending::<LaunchEnd>().await,
                    }
                };
                let art_message = async {
                    match art_rx.as_mut() {
                        Some(rx) => rx.recv().await,
                        None => std::future::pending::<Option<ArtMsg>>().await,
                    }
                };
                let art_job = async {
                    match art_task.as_mut() {
                        Some(job) => job.await,
                        None => std::future::pending::<()>().await,
                    }
                };
                let details_message = async {
                    match details_rx.as_mut() {
                        Some(rx) => rx.recv().await,
                        None => std::future::pending::<Option<DetailsMsg>>().await,
                    }
                };
                let details_job = async {
                    match details_task.as_mut() {
                        Some(job) => job.await,
                        None => std::future::pending::<()>().await,
                    }
                };
                let refresh = async {
                    match refresh_task.as_mut() {
                        Some(future) => future.await,
                        None => std::future::pending::<RefreshEnd>().await,
                    }
                };
                let updates = async {
                    match updates_task.as_mut() {
                        Some(future) => future.await,
                        None => std::future::pending::<UpdateCheckEnd>().await,
                    }
                };
                let social = async {
                    match social_task.as_mut() {
                        Some(future) => future.await,
                        None => std::future::pending::<SocialEnd>().await,
                    }
                };
                let chat = async {
                    match chat_task.as_mut() {
                        Some(future) => future.await,
                        None => std::future::pending::<ChatEnd>().await,
                    }
                };
                let cloud = async {
                    match cloud_task.as_mut() {
                        Some(future) => future.await,
                        None => std::future::pending::<CloudEnd>().await,
                    }
                };
                let ach = async {
                    match ach_task.as_mut() {
                        Some(future) => future.await,
                        None => std::future::pending::<AchEnd>().await,
                    }
                };
                let ach_icon_message = async {
                    match ach_icons_rx.as_mut() {
                        Some(rx) => rx.recv().await,
                        None => std::future::pending::<Option<AchIconMsg>>().await,
                    }
                };
                let ach_icons_job = async {
                    match ach_icons_task.as_mut() {
                        Some(job) => job.await,
                        None => std::future::pending::<()>().await,
                    }
                };
                let store_http = async {
                    match store_http_task.as_mut() {
                        Some(job) => job.await,
                        None => std::future::pending::<StoreEvent>().await,
                    }
                };
                let store_image_done = store_image_done_rx.recv();
                let store_cm = async {
                    match store_cm_task.as_mut() {
                        Some(job) => job.await,
                        None => std::future::pending::<store::StoreCmEnd>().await,
                    }
                };
                let workshop_cm = async {
                    match workshop_cm_task.as_mut() {
                        Some(job) => job.await,
                        None => std::future::pending::<workshop::WorkshopCmEnd>().await,
                    }
                };
                let workshop_download = async {
                    match workshop_download_task.as_mut() {
                        Some(job) => job.await,
                        None => std::future::pending::<workshop::WorkshopDownloadEnd>().await,
                    }
                };
                let workshop_progress = workshop_progress_rx.recv();
                let progress = progress_rx.recv();
                let timer = async {
                    match next {
                        Some(deadline) => tokio::time::sleep_until(TokioInstant::from_std(deadline)).await,
                        None => std::future::pending::<()>().await,
                    }
                };
                tokio::select! {
                    result = connection => Step::Connected(result),
                    result = login => Step::Login(result),
                    result = install => Step::Install(result),
                    result = launch => Step::Launch(result),
                    message = art_message => Step::Art(message),
                    _ = art_job => Step::ArtJob,
                    message = details_message => Step::Details(message),
                    _ = details_job => Step::DetailsJob,
                    end = refresh => Step::Refresh(end),
                    end = updates => Step::Updates(end),
                    end = social => Step::Social(end),
                    end = chat => Step::Chat(end),
                    end = cloud => Step::Cloud(end),
                    end = ach => Step::Ach(end),
                    message = ach_icon_message => Step::AchIcons(message),
                    _ = ach_icons_job => Step::AchIconsJob,
                    event = store_http => Step::StoreHttp(event),
                    image = store_image_done => Step::StoreImage(image),
                    end = store_cm => Step::StoreCm(end),
                    end = workshop_cm => Step::WorkshopCm(end),
                    end = workshop_download => Step::WorkshopDownload(end),
                    progress = workshop_progress => Step::WorkshopProgress(progress),
                    message = progress => Step::Progress(message),
                    _ = timer => Step::Timer(Instant::now()),
                    command = commands.recv() => Step::Command(command),
                }
            }
            .await
        };
        match step {
            Step::Connected(connection) => actor.on_connected(connection).await,
            Step::Login(end) => actor.on_login_end(end).await,
            Step::Install(end) => actor.on_install_end(end).await,
            Step::Launch(end) => actor.on_launch_end(end).await,
            Step::Art(message) => actor.on_art(message).await,
            Step::ArtJob => {
                actor.art_task = None;
            }
            Step::Details(message) => actor.on_details(message).await,
            Step::DetailsJob => {
                actor.details_task = None;
            }
            Step::Refresh(end) => actor.on_refresh(end).await,
            Step::Updates(end) => actor.on_update_check_end(end).await,
            Step::Social(end) => actor.on_social_end(end).await,
            Step::Chat(end) => actor.on_chat_end(end).await,
            Step::Cloud(end) => actor.on_cloud_end(end).await,
            Step::Ach(end) => actor.on_ach_end(end).await,
            Step::AchIcons(message) => actor.on_ach_icons(message).await,
            Step::AchIconsJob => actor.on_ach_icons_job().await,
            Step::StoreHttp(event) => actor.on_store_http_end(event).await,
            Step::StoreImage(Some((url, result))) => actor.on_store_image(url, result).await,
            Step::StoreImage(None) => {}
            Step::StoreCm(end) => actor.on_store_cm_end(end).await,
            Step::WorkshopCm(end) => actor.on_workshop_cm_end(end).await,
            Step::WorkshopDownload(end) => actor.on_workshop_download_end(end).await,
            Step::WorkshopProgress(Some(progress)) => actor.on_workshop_progress(progress).await,
            Step::WorkshopProgress(None) => {}
            Step::Progress(Some(progress)) => actor.on_progress(progress).await,
            Step::Progress(None) => {}
            Step::Timer(now) => actor.on_timer(now).await,
            Step::Command(Some(command)) => actor.on_command(command).await,

            Step::Command(None) => break,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RestoredInstall {
    pub(crate) app_id: AppId,
    pub(crate) install_dir: PathBuf,
    pub(crate) size_bytes: u64,
}

#[derive(Debug, Default)]
pub(crate) struct InstallRestore {
    verify: Option<RestoredInstall>,
    update: Option<RestoredInstall>,
}

impl InstallRestore {
    pub(crate) fn update(&self) -> Option<&RestoredInstall> {
        self.update.as_ref()
    }

    pub(crate) fn verify_for(&self, id: AppId) -> bool {
        self.verify.as_ref().is_some_and(|op| op.app_id == id)
    }

    pub(crate) fn update_for(&self, id: AppId) -> bool {
        self.update.as_ref().is_some_and(|op| op.app_id == id)
    }

    pub(crate) fn dir_for(&self, id: AppId) -> Option<PathBuf> {
        self.verify
            .as_ref()
            .filter(|op| op.app_id == id)
            .or_else(|| self.update.as_ref().filter(|op| op.app_id == id))
            .map(|op| op.install_dir.clone())
    }

    pub(crate) fn set_verify(&mut self, op: RestoredInstall) {
        self.verify = Some(op);
    }

    pub(crate) fn set_update(&mut self, op: RestoredInstall) {
        self.update = Some(op);
    }

    pub(crate) fn take_verify_for(&mut self, id: AppId) -> Option<RestoredInstall> {
        if self.verify_for(id) {
            self.verify.take()
        } else {
            None
        }
    }

    pub(crate) fn take_update_for(&mut self, id: AppId) -> Option<RestoredInstall> {
        if self.update_for(id) {
            self.update.take()
        } else {
            None
        }
    }

    pub(crate) fn clear_verify(&mut self) {
        self.verify = None;
    }

    pub(crate) fn clear_update(&mut self) {
        self.update = None;
    }
}

struct Actor {
    events: mpsc::Sender<Event>,
    connection_state: ConnectionState,

    connecting: Option<ConnectFuture>,

    connect_retry_at: Option<Instant>,

    connect_retry_delay: Duration,

    connection: Option<CmConnection>,

    session: Option<LoggedOnSession>,

    relogin: Option<Relogin>,

    saved: Option<CachedSession>,

    login_remember: bool,

    session_saved: bool,

    login_is_auto: bool,

    login_is_qr: bool,

    pending_login: Option<(String, String, bool)>,

    pending_qr: Option<bool>,

    login: Option<LoginFuture>,

    await_code: Option<AwaitCode>,
    account: Option<Account>,
    games: Vec<Game>,

    queue: Vec<AppId>,

    last_download_state_save: Instant,

    downloads_state_path: Option<PathBuf>,

    settings_path: Option<PathBuf>,
    completed: Vec<CompletedItem>,
    install_dir: String,
    speed_limit: SpeedLimit,

    accent: String,

    store_country: String,

    speed_schedule: SpeedSchedule,

    minimize_to_tray: bool,
    start_with_windows: bool,

    developer_mode: bool,

    read_only: bool,

    presence: PlayerPresence,

    guard_data: Option<(String, String)>,

    cm_proxy: String,
    cm_direct_cidrs: String,

    cm_reconnect_pending: bool,

    connect_error: Option<String>,
    launch_options: std::collections::BTreeMap<u32, String>,

    speed_limit_bytes: Arc<AtomicU64>,

    progress_tx: mpsc::UnboundedSender<DownloadProgress>,
    progress_rx: mpsc::UnboundedReceiver<DownloadProgress>,

    rate: Option<(u64, Instant, f32)>,
    last_progress_emit: Instant,

    install_run: Option<InstallRun>,

    install_trace: Option<String>,

    install_restore: InstallRestore,

    pause_after_prepare: Option<AppId>,

    cancel_after_prepare: Option<AppId>,

    art_http: reqwest::Client,
    art_task: Option<ArtFuture>,
    art_rx: Option<mpsc::UnboundedReceiver<ArtMsg>>,
    art_queue: VecDeque<AppId>,
    art_attempted: HashSet<AppId>,

    details_task: Option<DetailsFuture>,
    details_rx: Option<mpsc::UnboundedReceiver<DetailsMsg>>,

    details_requested: Vec<AppId>,
    details_tried: HashSet<AppId>,

    refresh_task: Option<RefreshFuture>,

    updates_task: Option<UpdateCheckFuture>,

    updates_pending: bool,

    updates: HashSet<AppId>,

    social: SocialState,

    social_task: Option<SocialFuture>,

    last_social_poll: Instant,

    chat_task: Option<ChatFuture>,
    pending_chat: VecDeque<ChatJob>,

    cloud_task: Option<CloudFuture>,
    pending_cloud: Option<CloudJob>,

    pending_auto_cloud: VecDeque<CloudJob>,

    ach_task: Option<AchFuture>,
    ach_running: Option<AchJob>,
    pending_ach: VecDeque<AchJob>,

    ach_snapshots: HashMap<AppId, AchievementsSnapshot>,

    ach_icons_task: Option<AchIconsFuture>,
    ach_icons_rx: Option<mpsc::UnboundedReceiver<AchIconMsg>>,
    ach_icons_wanted: Option<AppId>,

    store_http_task: Option<store::StoreFuture>,

    pending_store_http: VecDeque<store::StoreHttpJob>,

    store_image_tx: mpsc::UnboundedSender<String>,

    store_image_done_rx: mpsc::UnboundedReceiver<(String, Result<PathBuf, String>)>,

    store_images_requested: HashSet<String>,

    store_cm_task: Option<Pin<Box<dyn Future<Output = store::StoreCmEnd> + Send>>>,
    store_cm_running: Option<store::StoreCmJob>,
    pending_store_cm: VecDeque<store::StoreCmJob>,

    store_wishlist: StoreWishlist,

    workshop_cm_task: Option<Pin<Box<dyn Future<Output = workshop::WorkshopCmEnd> + Send>>>,
    workshop_cm_running: Option<workshop::WorkshopCmJob>,
    pending_workshop_cm: VecDeque<workshop::WorkshopCmJob>,

    workshop_items: HashMap<u64, steam_workshop::WorkshopItem>,

    workshop_progress_tx: mpsc::UnboundedSender<steam_workshop::DownloadProgress>,
    workshop_progress_rx: mpsc::UnboundedReceiver<steam_workshop::DownloadProgress>,

    workshop_download_task: Option<workshop::WorkshopDownloadFuture>,
    workshop_download_info: Option<workshop::WorkshopDownloadInfo>,

    workshop_cancel_prepare: bool,

    workshop_download_paused: bool,

    workshop_progress: Option<steam_workshop::DownloadProgress>,

    rebuild_library_pending: bool,

    owned_retry_pending: bool,

    cloud_snapshot: Option<CloudSnapshot>,

    cloud_wanted: Option<AppId>,

    launching: Option<(AppId, GameSession, LaunchFuture)>,

    running: Option<RunningGame>,

    silent_relogin: bool,

    after_relogin: Option<AfterRelogin>,

    install_retry: Option<AppId>,
    launch_retry: Option<AppId>,

    pending_install: Option<AppId>,
    pending_launch: Option<AppId>,

    last_library_refresh: Instant,

    notifications: Vec<Notification>,
    next_notification_id: u64,

    online_friends: HashSet<u64>,

    online_initialized: bool,
}

impl Actor {
    fn new(events: mpsc::Sender<Event>) -> Self {
        Self::new_with_settings(events, settings::load())
    }

    pub(crate) fn new_with_settings(events: mpsc::Sender<Event>, saved: settings::AppSettings) -> Self {

        let network = match steam_cm::NetworkConfig::parse(&saved.cm_proxy, &saved.cm_direct_cidrs) {
            Ok(config) => config,
            Err(error) => {
                tracing::warn!(%error, "saved proxy settings are not valid; connecting directly");
                steam_cm::NetworkConfig::default()
            }
        };
        steam_cm::network::set_active_config(network);
        let store_country = steam_store::set_country(&saved.store_country)
            .unwrap_or(steam_store::default_country());
        let (progress_tx, progress_rx) = mpsc::unbounded_channel();
        let (workshop_progress_tx, workshop_progress_rx) = mpsc::unbounded_channel();
        let (store_image_tx, store_image_rx) = mpsc::unbounded_channel();
        let (store_image_done_tx, store_image_done_rx) = mpsc::unbounded_channel();

        tokio::spawn(store::image_worker(store_image_rx, store_image_done_tx));
        let mut actor = Self {
            events,
            connection_state: ConnectionState::Connecting,
            connecting: None,
            connect_retry_at: None,
            connect_retry_delay: CONNECT_RETRY,
            connection: None,
            session: None,
            relogin: None,
            saved: None,
            login_remember: false,
            session_saved: false,
            login_is_auto: false,
            login_is_qr: false,
            pending_login: None,
            pending_qr: None,
            login: None,
            await_code: None,
            account: None,
            games: Vec::new(),
            queue: Vec::new(),
            last_download_state_save: Instant::now(),
            downloads_state_path: None,
            settings_path: None,
            completed: Vec::new(),
            install_dir: settings::install_dir_or_default(&saved.install_dir),
            speed_limit: saved.speed_limit,
            accent: settings::accent_key(&saved.accent).unwrap_or("blue").to_string(),
            store_country: store_country.to_string(),
            speed_schedule: saved.speed_schedule,
            minimize_to_tray: saved.minimize_to_tray,
            start_with_windows: saved.start_with_windows,
            developer_mode: saved.developer_mode,
            read_only: saved.read_only,
            presence: saved.presence,
            guard_data: None,
            cm_proxy: saved.cm_proxy,
            cm_direct_cidrs: saved.cm_direct_cidrs,
            cm_reconnect_pending: false,
            connect_error: None,
            launch_options: saved.launch_options,
            speed_limit_bytes: Arc::new(AtomicU64::new(0)),
            progress_tx,
            progress_rx,
            rate: None,
            last_progress_emit: Instant::now(),
            install_run: None,
            install_trace: None,
            install_restore: InstallRestore::default(),
            pause_after_prepare: None,
            cancel_after_prepare: None,
            art_http: art::client(),
            art_task: None,
            art_rx: None,
            art_queue: VecDeque::new(),
            art_attempted: HashSet::new(),
            details_task: None,
            details_rx: None,
            details_requested: Vec::new(),
            details_tried: HashSet::new(),
            refresh_task: None,
            updates_task: None,
            updates_pending: false,
            updates: HashSet::new(),
            social: SocialState::new(),
            social_task: None,
            last_social_poll: Instant::now(),
            chat_task: None,
            pending_chat: VecDeque::new(),
            cloud_task: None,
            ach_task: None,
            ach_running: None,
            pending_ach: VecDeque::new(),
            ach_snapshots: HashMap::new(),
            ach_icons_task: None,
            ach_icons_rx: None,
            ach_icons_wanted: None,
            store_http_task: None,
            pending_store_http: VecDeque::new(),
            store_image_tx,
            store_image_done_rx,
            store_images_requested: HashSet::new(),
            store_cm_task: None,
            store_cm_running: None,
            pending_store_cm: VecDeque::new(),
            store_wishlist: StoreWishlist::default(),
            workshop_cm_task: None,
            workshop_cm_running: None,
            pending_workshop_cm: VecDeque::new(),
            workshop_items: HashMap::new(),
            workshop_progress_tx,
            workshop_progress_rx,
            workshop_download_task: None,
            workshop_download_info: None,
            workshop_cancel_prepare: false,
            workshop_download_paused: false,
            workshop_progress: None,
            rebuild_library_pending: false,
            owned_retry_pending: false,
            pending_cloud: None,
            pending_auto_cloud: VecDeque::new(),
            cloud_snapshot: None,
            cloud_wanted: None,
            launching: None,
            running: None,
            silent_relogin: false,
            after_relogin: None,
            install_retry: None,
            launch_retry: None,
            pending_install: None,
            pending_launch: None,
            last_library_refresh: Instant::now(),
            notifications: Vec::new(),
            next_notification_id: 1,
            online_friends: HashSet::new(),
            online_initialized: false,
        };
        actor.apply_speed_limit();
        actor
    }

    async fn emit(&mut self, event: Event) {
        let _ = self.events.send(event).await;
    }

    async fn emit_library(&mut self) {
        let space = disk::space_for(&self.install_dir);
        let queue: Vec<AppId> = self
            .queue
            .iter()
            .copied()
            .filter(|id| self.game(*id).map(|game| game.status == InstallStatus::Queued).unwrap_or(false))
            .collect();
        let mut updates: Vec<AppId> = self.updates.iter().copied().collect();
        updates.sort();
        self.emit(Event::Library(LibrarySnapshot {
            games: self.games.clone(),
            updates,
            queue,
            completed: self.completed.clone(),
            install_dir: self.install_dir.clone(),
            disk_free_bytes: space.as_ref().map(|s| s.free_bytes).unwrap_or(0),
            disk_total_bytes: space.as_ref().map(|s| s.total_bytes).unwrap_or(0),
            disk_used_bytes: space.as_ref().map(|s| s.used_bytes).unwrap_or(0),
            disk_label: space.map(|s| s.label).unwrap_or_default(),
        }))
        .await;
    }

    async fn emit_friends(&mut self) {
        let snapshot = self.social.snapshot();
        let online: HashSet<u64> = snapshot
            .friends
            .iter()
            .filter(|friend| friend.presence.is_online())
            .map(|friend| friend.steam_id)
            .collect();
        if snapshot.loaded && self.online_initialized {
            let fresh: Vec<String> = snapshot
                .friends
                .iter()
                .filter(|friend| friend.presence.is_online() && !self.online_friends.contains(&friend.steam_id))
                .map(|friend| friend.name.clone())
                .collect();
            self.online_friends = online;
            self.emit(Event::Friends(snapshot)).await;
            for name in fresh {
                self.notify(
                    NotificationKind::FriendOnline,
                    format!("{name} is online"),
                    format!("{name} just signed in to Steam."),
                )
                .await;
            }
            return;
        }
        if snapshot.loaded && !self.online_initialized {
            self.online_initialized = true;
            self.online_friends = online;
        }
        self.emit(Event::Friends(snapshot)).await;
    }

    async fn emit_notifications(&mut self) {
        let list = self.notifications.clone();
        self.emit(Event::Notifications(list)).await;
    }

    async fn notify(&mut self, kind: NotificationKind, title: impl Into<String>, body: impl Into<String>) {
        let id = self.next_notification_id;
        self.next_notification_id += 1;
        self.notifications.insert(
            0,
            Notification {
                id,
                kind,
                title: title.into(),
                body: body.into(),
                time_unix: library::unix_now() as u32,
                read: false,
            },
        );
        if self.notifications.len() > 50 {
            self.notifications.truncate(50);
        }
        self.emit_notifications().await;
    }

    fn game_name(&self, app_id: AppId) -> String {
        self.game(app_id)
            .map(|game| game.name.clone())
            .unwrap_or_else(|| format!("App {}", app_id.0))
    }

    fn installed_dir(&self, app_id: AppId) -> Option<std::path::PathBuf> {
        match self.game(app_id).map(|game| &game.status) {
            Some(InstallStatus::Installed { install_dir, .. }) => Some(install_dir.clone()),
            _ => None,
        }
    }

    fn save_settings(&self) {
        let saved = settings::AppSettings {
            minimize_to_tray: self.minimize_to_tray,
            start_with_windows: self.start_with_windows,
            developer_mode: self.developer_mode,
            read_only: self.read_only,
            cm_proxy: self.cm_proxy.clone(),
            cm_direct_cidrs: self.cm_direct_cidrs.clone(),
            launch_options: self.launch_options.clone(),
            speed_schedule: self.speed_schedule,
            install_dir: self.install_dir.clone(),
            speed_limit: self.speed_limit,
            presence: self.presence,
            accent: self.accent.clone(),
            store_country: self.store_country.clone(),
        };
        match &self.settings_path {
            Some(path) => {
                settings::save_to(path, &saved);
            }
            None => {
                settings::save(&saved);
            }
        }
    }

    async fn on_set_autostart(&mut self, enabled: bool) {
        let before = self.start_with_windows;
        self.start_with_windows = enabled;
        self.save_settings();
        if let Err(message) = settings::apply_autostart(enabled) {
            self.start_with_windows = before;
            self.save_settings();
            self.emit(Event::AutostartFailed { message }).await;
        }
    }

    fn next_deadline(&self) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut consider = |deadline: Instant| {
            next = Some(next.map_or(deadline, |current| current.min(deadline)));
        };
        if self.account.is_some() && self.running.is_some() {
            consider(Instant::now() + RUNNING_POLL);
        }
        if self.session.is_some() && self.refresh_task.is_none() {
            consider(self.last_library_refresh + LIBRARY_REFRESH_INTERVAL);
            if self.social_task.is_none() {
                consider(self.last_social_poll + SOCIAL_POLL_INTERVAL);
            }
        }
        if self.after_relogin.is_some()
            && self.session.is_none()
            && self.login.is_none()
            && self.await_code.is_none()
            && self.connecting.is_none()
        {
            consider(Instant::now() + RELOGIN_RETRY);
        }
        if let Some(at) = self.connect_retry_at {
            consider(at);
        }
        if self.cm_reconnect_pending {

            let wait = if self.connection_idle() {
                Duration::from_millis(250)
            } else {
                NETWORK_APPLY_POLL
            };
            consider(Instant::now() + wait);
        }
        next
    }

    async fn on_timer(&mut self, _now: Instant) {

        if self.connecting.is_none() && self.connection.is_none() && self.session.is_none() {
            if let Some(at) = self.connect_retry_at {
                if Instant::now() >= at {
                    self.connect_retry_at = None;
                    self.start_connect();
                }
            }
        }

        self.try_apply_cm_network().await;

        self.apply_speed_limit();
        self.tick_running().await;

        if self.after_relogin.is_some()
            && self.session.is_none()
            && self.login.is_none()
            && self.await_code.is_none()
            && self.connecting.is_none()
        {
            if let Some(connection) = self.connection.take() {
                self.start_silent_relogin(connection);
            } else {
                self.start_connect();
            }
        }

        if self.session.is_some()
            && self.refresh_task.is_none()
            && Instant::now().saturating_duration_since(self.last_library_refresh) >= LIBRARY_REFRESH_INTERVAL
        {
            self.last_library_refresh = Instant::now();
            if self.rebuild_library_pending || self.owned_retry_pending {
                self.rebuild_library_pending = true;
                self.start_rebuild_refresh();
            } else {
                self.start_refresh();
            }
        }

        if self.session.is_some()
            && !self.session_held()
            && Instant::now().saturating_duration_since(self.last_social_poll) >= SOCIAL_POLL_INTERVAL
        {
            self.start_social_poll();
        }
    }

    fn game(&self, id: AppId) -> Option<&Game> {
        self.games.iter().find(|game| game.app_id == id)
    }

    fn game_mut(&mut self, id: AppId) -> Option<&mut Game> {
        self.games.iter_mut().find(|game| game.app_id == id)
    }
}
