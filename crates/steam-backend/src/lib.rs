//! `steam-backend`: the bridge (middle layer) between the native UI and the
//! real Steam code in this workspace.
//!
//! The UI never calls a Steam crate directly. It sends [`Command`]s on one
//! channel and receives [`Event`]s on another. [`run`] is the background
//! task that owns all the state and does the real work:
//!
//! * at startup it opens a real connection to a Steam CM server (the same
//!   code path as `steam-cli`), and reports [`ConnectionState`];
//! * signing in ([`Command::Login`], [`Command::SubmitGuard`]) is real:
//!   `steam-auth` checks the account name and password, asks for the Steam
//!   Guard code (or waits for approval in the Steam app / by e-mail), polls
//!   for the tokens and `steam-session` sends the real logon. The refresh
//!   token stays in memory only, for as long as the app runs;
//! * after signing in the library comes from Steam (`Player.GetOwnedGames`),
//!   installed games come from the manifests on disk, and cover/hero art is
//!   downloaded into a local cache;
//! * installing, pausing, resuming, cancelling and uninstalling are real:
//!   `steam-content` + `steam-install` download the depots and write the
//!   files;
//! * launching, stopping and signing out are real too: `steam-launch`
//!   builds and starts the game process from the app's PICS launch entries,
//!   the backend watches the process until it exits, and signing out sends
//!   the real `CMsgClientLogOff` to Steam;
//! * "Remember session" saves the session token (DPAPI-encrypted on
//!   Windows, see `session_store`) and the next launch signs in with it
//!   without a password. The library playtime refreshes from Steam when a
//!   game stops, the store details load on demand, and the disk meter reads
//!   the real drive.

mod achievements;
mod art;
mod chatroom;
mod cloud;
mod connect;
mod details;
mod disk;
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
mod session_store;
mod screenshots;
mod store;
mod workshop;

pub use errors::{download_error, launch_error};
pub use messages::*;
pub use model::*;
pub use paths::default_install_dir;
pub use screenshots::rustysteam_dir as screenshots_dir;
pub use steam_store::{
    StoreBrowseBy, StoreEvent, StoreFeatured, StoreGameDetails, StoreGuide, StoreListing, StoreMovie, StoreNewsItem, StorePlatforms,
    StorePrice, StoreReview, StoreReviewSummary, StoreReviews, StoreScreenshot, StoreSearch, StoreWishlist, STORE_CATEGORIES,
    STORE_GENRES, STORE_TAGS,
};
pub use steam_workshop::{
    InstalledWorkshopItem, WorkshopComment, WorkshopComments, WorkshopEvent, WorkshopItem, WorkshopPage, WorkshopSort,
};

use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Child;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use steam_auth::{AuthSession, GuardKind as AuthGuardKind};
use steam_cm::CmConnection;
use steam_content::get_app_info;
use steam_launch::{plan_launch, Target};
use steam_session::{LoggedOnSession, RawMessage, SessionError};
use tokio::sync::mpsc;
use tokio::time::Instant as TokioInstant;

use crate::details::GameDetails;
use crate::friends::ActiveSession;
use crate::friends::SocialState;
use crate::install::{DownloadProgress, ExistingInstall, PrepareEnd, UpdateCandidate};
use crate::library::OwnedGame;
use crate::login::{LoginEnd, LoginFuture, Relogin};
use crate::session_store::CachedSession;

/// How often the backend checks whether the running game is still alive.
const RUNNING_POLL: Duration = Duration::from_millis(500);

/// How often the backend makes a small Steam call while signed in. This
/// also answers Steam's websocket keep-alive pings, so an idle connection
/// does not get closed by the server.
const SESSION_PING_INTERVAL: Duration = Duration::from_secs(30);

/// How long to wait before trying to sign in again after a lost connection.
const RELOGIN_RETRY: Duration = Duration::from_secs(5);

/// How often the backend asks Steam for chat sessions, unread counts and
/// any friends/presence pushes while signed in.
const SOCIAL_POLL_INTERVAL: Duration = Duration::from_secs(3);

/// Friendly text shown when Steam cannot be reached.
pub const OFFLINE_MESSAGE: &str = "No connection to Steam. Check your internet and try again.";

type ConnectFuture = Pin<Box<dyn Future<Output = Option<CmConnection>> + Send>>;
type InstallFuture = Pin<Box<dyn Future<Output = InstallEnd> + Send>>;
type ArtFuture = Pin<Box<dyn Future<Output = ()> + Send>>;
type LaunchFuture = Pin<Box<dyn Future<Output = LaunchEnd> + Send>>;
type DetailsFuture = Pin<Box<dyn Future<Output = ()> + Send>>;
type RefreshFuture = Pin<Box<dyn Future<Output = RefreshEnd> + Send>>;
type UpdateCheckFuture = Pin<Box<dyn Future<Output = UpdateCheckEnd> + Send>>;

/// One artwork update from the background art download.
type ArtMsg = (AppId, String, String);

/// One store-details update from the background details download.
type DetailsMsg = (AppId, Option<GameDetails>);

/// The end of an update check: which installed games have a newer build.
struct UpdateCheckEnd {
    session: Option<LoggedOnSession>,
    updates: Vec<AppId>,
    dead: bool,
}

/// The end of a library refresh from Steam.
struct RefreshEnd {
    session: LoggedOnSession,
    owned: Option<Vec<OwnedGame>>,
    /// True when the CM connection was closed and must be opened again.
    dead: bool,
    /// Rebuild the whole library (a free licence or key was added) instead
    /// of only merging playtime.
    rebuild: bool,
}

type SocialFuture = Pin<Box<dyn Future<Output = SocialEnd> + Send>>;
type ChatFuture = Pin<Box<dyn Future<Output = ChatEnd> + Send>>;
type CloudFuture = Pin<Box<dyn Future<Output = CloudEnd> + Send>>;
type AchFuture = Pin<Box<dyn Future<Output = AchEnd> + Send>>;
type AchIconsFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

/// The end of one social poll (chat sessions + pending pushes).
struct SocialEnd {
    session: Option<LoggedOnSession>,
    result: Result<Vec<ActiveSession>, SessionError>,
    pushes: Vec<RawMessage>,
    want_status: bool,
    want_persona: bool,
    status_sent: bool,
    persona_sent: bool,
}

/// One chat job: a friend conversation, a profile, a block, or a group chat.
enum ChatJob {
    Open(u64),
    Send(u64, String),
    Profile(u64),
    Block { friend_id: u64, unblock: bool },
    GroupList,
    GroupCreate { name: String, friends: Vec<u64> },
    GroupOpen(u64),
    GroupSend { group_id: u64, chat_id: u64, text: String },
    GroupInvite { group_id: u64, friend_id: u64 },
    GroupLeave(u64),
}

enum ChatOutcome {
    Opened { friend_id: u64, messages: Vec<ChatMessage> },
    Sent { friend_id: u64, message: ChatMessage },
    Failed { friend_id: u64, message: String },
    Profile(Box<FriendProfile>),
    Blocked { friend_id: u64, blocked: bool, failed: Option<String> },
    Groups(Vec<GroupChat>),
    GroupOpened(Box<GroupChat>),
    GroupSent { group_id: u64, message: GroupChatMessage },
    GroupInvited { group_id: u64, failed: Option<String> },
    GroupLeft { group_id: u64, failed: Option<String> },
    GroupFailed { group_id: Option<u64>, message: String },
}

/// The end of one chat job.
struct ChatEnd {
    session: Option<LoggedOnSession>,
    outcome: ChatOutcome,
    pushes: Vec<RawMessage>,
    dead: bool,
}

/// One cloud job: inspect a game's saves or sync them.
enum CloudJob {
    Inspect(AppId),
    Sync(AppId, ConflictChoice),
    /// Sync without the Cloud saves screen: before a game starts and after
    /// it stops. Newer files win, like the official client.
    AutoSync(AppId),
    /// Sync one save file: upload it, download it, or delete the cloud copy.
    File { app_id: AppId, name: String, action: CloudFileAction },
}

impl CloudJob {
    fn app_id(&self) -> AppId {
        match self {
            CloudJob::Inspect(app_id) | CloudJob::Sync(app_id, _) | CloudJob::AutoSync(app_id) => *app_id,
            CloudJob::File { app_id, .. } => *app_id,
        }
    }
}

/// The end of one cloud job.
struct CloudEnd {
    session: Option<LoggedOnSession>,
    outcome: cloud::CloudOutcome,
    pushes: Vec<RawMessage>,
    dead: bool,
}

/// One achievement job: read a game's achievements, save one change, or
/// tell Steam which game is being played.
#[derive(Debug, Clone)]
enum AchJob {
    Load(AppId),
    Set {
        app_id: AppId,
        internal_name: String,
        unlocked: bool,
        running: Option<achievements::PlayingGame>,
    },
    Presence { game: Option<achievements::PlayingGame> },
}

/// The end of one achievement job.
struct AchEnd {
    session: Option<LoggedOnSession>,
    outcome: AchOutcome,
    pushes: Vec<RawMessage>,
    dead: bool,
}

enum AchOutcome {
    Loaded {
        app_id: AppId,
        result: Result<Vec<Achievement>, SessionError>,
    },
    Saved {
        app_id: AppId,
        internal_name: String,
        unlocked: bool,
        unlock_time: u64,
    },
    SaveFailed {
        app_id: AppId,
        internal_name: String,
        unlocked: bool,
        message: String,
    },
    /// A "playing" update was sent; there is nothing for the UI to show.
    Presence,
}

/// One finished icon download: the cached paths of one achievement's icons.
type AchIconMsg = (AppId, String, Option<String>, Option<String>);

/// What to continue with after a silent re-login (the saved refresh token
/// signs in again without asking the user for a password).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AfterRelogin {
    /// Retry the install preparation of this game.
    Install(AppId),
    /// Retry the launch of this game.
    Launch(AppId),
    /// Only restore the session (after a failed background refresh).
    KeepAlive,
}

/// One wake-up of the actor loop: a command, a timer, a connection attempt,
/// the sign-in flow, the install flow, the art job, a download progress
/// report, or the UI going away.
enum Step {
    Command(Option<Command>),
    Timer(Instant),
    Connected(Option<CmConnection>),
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

/// A sign-in that is waiting for the user to type a Steam Guard code. The
/// connection stays with the session until the code (or a cancel) arrives.
struct AwaitCode {
    connection: CmConnection,
    auth: AuthSession,
    code_kind: AuthGuardKind,
    account: String,
}

/// The end of one install step (preparing or downloading).
enum InstallEnd {
    Prepared { app_id: AppId, result: Box<PrepareEnd> },
    Downloaded { app_id: AppId, result: install::DownloadEnd },
}

/// The end of a launch: the real game process, or why it could not start.
enum LaunchEnd {
    Started {
        session: LoggedOnSession,
        game: GameSession,
        child: Child,
    },
    Failed {
        app_id: AppId,
        game: Option<GameSession>,
        session: Option<LoggedOnSession>,
        message: String,
    },
}

/// The real game process that is running right now.
struct RunningGame {
    session: GameSession,
    child: Child,
}

/// The install that is being prepared or downloaded right now.
enum InstallRun {
    Preparing { app_id: AppId, future: InstallFuture },
    Downloading { app_id: AppId, future: InstallFuture },
}

impl InstallRun {
    fn app_id(&self) -> AppId {
        match self {
            InstallRun::Preparing { app_id, .. } | InstallRun::Downloading { app_id, .. } => *app_id,
        }
    }

    fn future_mut(&mut self) -> &mut InstallFuture {
        match self {
            InstallRun::Preparing { future, .. } | InstallRun::Downloading { future, .. } => future,
        }
    }
}

/// The install folder of a game that is starting or running (the status
/// value alone has no room for it once the game leaves `Installed`).
#[derive(Debug, Clone)]
struct GameSession {
    app_id: AppId,
    install_dir: PathBuf,
    size_bytes: u64,
}

/// Starts the backend actor. It runs until the UI drops the command channel.
pub async fn run(mut commands: mpsc::Receiver<Command>, events: mpsc::Sender<Event>) {
    let mut actor = Actor::new(events);
    actor.saved = session_store::load().ok().flatten();
    actor.emit(Event::Connection(ConnectionState::Connecting)).await;
    actor.emit_library().await;
    actor.start_connect();

    loop {
        let next = actor.next_deadline();
        // Poll everything the actor waits on together: connection attempt,
        // sign-in flow, install flow, art job, progress channel, timer and
        // commands. The borrows of the actor end when the step is produced,
        // so the handlers can use the actor again.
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
                        None => std::future::pending::<Option<CmConnection>>().await,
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
            // The UI is gone: there is nobody left to send updates to.
            Step::Command(None) => break,
        }
    }
}

struct Actor {
    events: mpsc::Sender<Event>,
    connection_state: ConnectionState,
    /// The running connection attempt, if any.
    connecting: Option<ConnectFuture>,
    /// An open connection that is not bound to a session or a sign-in.
    connection: Option<CmConnection>,
    /// The signed-on session; owns its connection.
    session: Option<LoggedOnSession>,
    /// The refresh token and account pieces of the signed-on account.
    relogin: Option<Relogin>,
    /// A saved login loaded from disk at startup, waiting for the first
    /// connection so it can sign in without a password.
    saved: Option<CachedSession>,
    /// Whether the current manual sign-in should save the session.
    login_remember: bool,
    /// Whether the running sign-in uses a saved session token.
    login_is_auto: bool,
    /// Whether the running sign-in is the QR sign-in.
    login_is_qr: bool,
    /// A sign-in that arrived while the connection attempt was still running.
    pending_login: Option<(String, String, bool)>,
    /// A QR sign-in that arrived while the connection attempt was still running.
    pending_qr: Option<bool>,
    /// The running sign-in flow, if any.
    login: Option<LoginFuture>,
    /// Steam asked for a typed code for this sign-in.
    await_code: Option<AwaitCode>,
    account: Option<Account>,
    games: Vec<Game>,
    /// Queued downloads in the order they start.
    queue: Vec<AppId>,
    completed: Vec<CompletedItem>,
    install_dir: String,
    speed_limit: SpeedLimit,
    /// A lower speed limit during a time window (Settings > Downloads).
    speed_schedule: SpeedSchedule,
    /// Settings kept between runs (see `settings.rs`).
    minimize_to_tray: bool,
    start_with_windows: bool,
    /// Developer mode: allows changing achievements (unlock / lock).
    developer_mode: bool,
    launch_options: std::collections::BTreeMap<u32, String>,
    /// The speed cap shared with the running download (0 = no cap).
    speed_limit_bytes: Arc<AtomicU64>,
    /// Progress reports from the running download.
    progress_tx: mpsc::UnboundedSender<DownloadProgress>,
    progress_rx: mpsc::UnboundedReceiver<DownloadProgress>,
    /// Smoothed download speed: last byte count, time and bytes per second.
    rate: Option<(u64, Instant, f32)>,
    last_progress_emit: Instant,
    /// The install that is being prepared or downloaded right now.
    install_run: Option<InstallRun>,
    /// The game whose files are being checked, plus its install state to go
    /// back to when the check ends or is cancelled.
    verify_app: Option<AppId>,
    verify_restore: Option<(AppId, PathBuf, u64)>,
    /// A pause asked for while the install is still preparing.
    pause_after_prepare: Option<AppId>,
    /// A cancel asked for while the install is still preparing.
    cancel_after_prepare: Option<AppId>,
    /// Background cover/hero downloads.
    art_task: Option<ArtFuture>,
    art_rx: Option<mpsc::UnboundedReceiver<ArtMsg>>,
    /// Background store-details downloads (developer, genre, description).
    details_task: Option<DetailsFuture>,
    details_rx: Option<mpsc::UnboundedReceiver<DetailsMsg>>,
    /// Games whose details were already requested this session.
    details_requested: Vec<AppId>,
    /// Background refresh of playtime and last played from Steam.
    refresh_task: Option<RefreshFuture>,
    /// Background check of installed games for a newer build on Steam.
    updates_task: Option<UpdateCheckFuture>,
    /// A check of installed games for updates was asked and still has to run.
    updates_pending: bool,
    /// Installed games (own installs only) with a newer build on Steam.
    updates: HashSet<AppId>,
    /// The installed game whose update is running, with the folder and size
    /// to go back to when the update stops or fails.
    update_restore: Option<(AppId, PathBuf, u64)>,
    /// Friends list, presence and chat state of the signed-in account.
    social: SocialState,
    /// The social poll that holds the session for a moment (every few seconds).
    social_task: Option<SocialFuture>,
    /// Last time a social poll started.
    last_social_poll: Instant,
    /// The chat job that holds the session right now, and the queue behind it.
    chat_task: Option<ChatFuture>,
    pending_chat: VecDeque<ChatJob>,
    /// The cloud job that holds the session right now, plus the next one.
    cloud_task: Option<CloudFuture>,
    pending_cloud: Option<CloudJob>,
    /// Silent cloud syncs that run when the session is free (after a game stops).
    pending_auto_cloud: VecDeque<CloudJob>,
    /// The achievement job that holds the session right now, plus the queue.
    ach_task: Option<AchFuture>,
    ach_running: Option<AchJob>,
    pending_ach: VecDeque<AchJob>,
    /// Achievements of each game loaded this session.
    ach_snapshots: HashMap<AppId, AchievementsSnapshot>,
    /// Background achievement icon downloads.
    ach_icons_task: Option<AchIconsFuture>,
    ach_icons_rx: Option<mpsc::UnboundedReceiver<AchIconMsg>>,
    ach_icons_wanted: Option<AppId>,
    /// Native Store HTTP work (public endpoints and images).
    store_http_task: Option<store::StoreFuture>,
    /// Store API calls waiting (they go before waiting images).
    pending_store_http: VecDeque<store::StoreHttpJob>,
    /// Preview image URLs go to a small worker pool in the background.
    store_image_tx: mpsc::UnboundedSender<String>,
    /// Finished image downloads come back here.
    store_image_done_rx: mpsc::UnboundedReceiver<(String, Result<PathBuf, String>)>,
    /// Image URLs that are queued or downloading right now (one download per URL).
    store_images_requested: HashSet<String>,
    /// Native Store CM work (wishlist, free licences, product keys).
    store_cm_task: Option<Pin<Box<dyn Future<Output = store::StoreCmEnd> + Send>>>,
    store_cm_running: Option<store::StoreCmJob>,
    pending_store_cm: VecDeque<store::StoreCmJob>,
    /// The wishlist as last loaded from Steam.
    store_wishlist: StoreWishlist,
    /// Steam Workshop CM work (browse, subscribed list, subscribe, prepare).
    workshop_cm_task: Option<Pin<Box<dyn Future<Output = workshop::WorkshopCmEnd> + Send>>>,
    workshop_cm_running: Option<workshop::WorkshopCmJob>,
    pending_workshop_cm: VecDeque<workshop::WorkshopCmJob>,
    /// Workshop items seen in lists, kept for details and downloads.
    workshop_items: HashMap<u64, steam_workshop::WorkshopItem>,
    /// Progress reports from the running Workshop download.
    workshop_progress_tx: mpsc::UnboundedSender<steam_workshop::DownloadProgress>,
    workshop_progress_rx: mpsc::UnboundedReceiver<steam_workshop::DownloadProgress>,
    /// The Workshop download running right now, and what it is.
    workshop_download_task: Option<workshop::WorkshopDownloadFuture>,
    workshop_download_info: Option<workshop::WorkshopDownloadInfo>,
    /// A cancel arrived while Steam was still preparing the download.
    workshop_cancel_prepare: bool,
    /// The Workshop download is paused; its files stay on disk.
    workshop_download_paused: bool,
    /// The last progress report of the Workshop download (for a pause).
    workshop_progress: Option<steam_workshop::DownloadProgress>,
    /// A new licence was added: rebuild the library from Steam.
    rebuild_library_pending: bool,
    /// The cloud snapshot of the game the Cloud saves screen shows.
    cloud_snapshot: Option<CloudSnapshot>,
    /// The game the Cloud saves screen is looking at now (results for another
    /// game are dropped).
    cloud_wanted: Option<AppId>,
    /// A launch that is still starting (asking Steam for the game info and
    /// spawning the process).
    launching: Option<(AppId, GameSession, LaunchFuture)>,
    /// The real game process that is running right now.
    running: Option<RunningGame>,
    /// A silent re-login with the refresh token is running.
    silent_relogin: bool,
    /// The action to continue with once the silent re-login succeeds.
    after_relogin: Option<AfterRelogin>,
    /// Install / launch of this game already used its one retry after a
    /// dropped connection (prevents a retry loop when Steam keeps closing).
    install_retry: Option<AppId>,
    launch_retry: Option<AppId>,
    /// Start these when a background refresh gives the session back.
    pending_install: Option<AppId>,
    pending_launch: Option<AppId>,
    /// Last time the backend made a call on the session (keep-alive).
    last_session_ping: Instant,
    /// In-app notifications, newest first.
    notifications: Vec<Notification>,
    next_notification_id: u64,
    /// Friends that were online at the last snapshot (for "is online" notices).
    online_friends: HashSet<u64>,
    /// False until the first full friends list was seen (no notice storm).
    online_initialized: bool,
}

impl Actor {
    fn new(events: mpsc::Sender<Event>) -> Self {
        let (progress_tx, progress_rx) = mpsc::unbounded_channel();
        let (workshop_progress_tx, workshop_progress_rx) = mpsc::unbounded_channel();
        let (store_image_tx, store_image_rx) = mpsc::unbounded_channel();
        let (store_image_done_tx, store_image_done_rx) = mpsc::unbounded_channel();
        // The worker pool runs on the tokio runtime of the actor.
        tokio::spawn(store::image_worker(store_image_rx, store_image_done_tx));
        let saved = settings::load();
        Self {
            events,
            connection_state: ConnectionState::Connecting,
            connecting: None,
            connection: None,
            session: None,
            relogin: None,
            saved: None,
            login_remember: false,
            login_is_auto: false,
            login_is_qr: false,
            pending_login: None,
            pending_qr: None,
            login: None,
            await_code: None,
            account: None,
            games: Vec::new(),
            queue: Vec::new(),
            completed: Vec::new(),
            install_dir: default_install_dir(),
            speed_limit: SpeedLimit::Unlimited,
            speed_schedule: saved.speed_schedule,
            minimize_to_tray: saved.minimize_to_tray,
            start_with_windows: saved.start_with_windows,
            developer_mode: saved.developer_mode,
            launch_options: saved.launch_options,
            speed_limit_bytes: Arc::new(AtomicU64::new(0)),
            progress_tx,
            progress_rx,
            rate: None,
            last_progress_emit: Instant::now(),
            install_run: None,
            verify_app: None,
            verify_restore: None,
            pause_after_prepare: None,
            cancel_after_prepare: None,
            art_task: None,
            art_rx: None,
            details_task: None,
            details_rx: None,
            details_requested: Vec::new(),
            refresh_task: None,
            updates_task: None,
            updates_pending: false,
            updates: HashSet::new(),
            update_restore: None,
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
            last_session_ping: Instant::now(),
            notifications: Vec::new(),
            next_notification_id: 1,
            online_friends: HashSet::new(),
            online_initialized: false,
        }
    }

    // `&mut self` (not `&self`): the actor stays `Send` as long as no shared
    // reference to it is held across an await point.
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

    /// Add one notification at the top of the list and tell the UI.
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

    // -- friends & chat -----------------------------------------------------

    fn apply_pushes(&mut self, pushes: Vec<RawMessage>) -> bool {
        let mut changed = false;
        for message in pushes {
            if self.social.apply(&message) {
                changed = true;
            }
        }
        changed
    }

    /// Apply friend/chat pushes that arrived while the session was held by
    /// a request.
    fn drain_session_pushes(&mut self) -> bool {
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        let pushes = session.take_unsolicited();
        self.apply_pushes(pushes)
    }

    /// True when a background task holds the session right now.
    fn session_busy(&self) -> bool {
        self.refresh_task.is_some()
            || self.updates_task.is_some()
            || self.social_task.is_some()
            || self.chat_task.is_some()
            || self.cloud_task.is_some()
            || self.ach_task.is_some()
            || self.store_cm_task.is_some()
            || self.workshop_cm_task.is_some()
    }

    /// True when a background task or an install/launch holds the session.
    fn session_held(&self) -> bool {
        self.session_busy() || self.install_run.is_some() || self.launching.is_some()
    }

    /// Sign in again after the CM connection died during a background task.
    fn on_dead_connection(&mut self) {
        self.session = None;
        if self.relogin.is_some()
            && self.login.is_none()
            && self.await_code.is_none()
            && self.after_relogin.is_none()
        {
            self.after_relogin = Some(AfterRelogin::KeepAlive);
            if let Some(connection) = self.connection.take() {
                self.start_silent_relogin(connection);
            } else if self.connecting.is_none() {
                self.connection_state = ConnectionState::Connecting;
                self.connecting = Some(Box::pin(connect::connect()));
            }
        }
    }

    /// After a session comes back: drain pushes, tell the UI, then continue
    /// with anything that was waiting.
    async fn session_step_done(&mut self) {
        let friends_changed = self.drain_session_pushes();
        if friends_changed {
            self.emit_friends().await;
        }
        self.resume_pending().await;
    }

    /// Run commands that waited while a background task held the session.
    async fn resume_pending(&mut self) {
        if self.session.is_none() || self.session_held() {
            return;
        }
        if let Some(id) = self.pending_install.take() {
            if matches!(
                self.game(id).map(|game| &game.status),
                Some(
                    InstallStatus::Installing { .. }
                        | InstallStatus::Verifying { .. }
                        | InstallStatus::Updating { .. }
                )
            ) {
                Box::pin(self.start_install(id)).await;
            }
        }
        if self.session.is_none() || self.session_held() {
            return;
        }
        if let Some(id) = self.pending_launch.take() {
            if matches!(self.game(id).map(|game| &game.status), Some(InstallStatus::Installed { .. })) {
                Box::pin(self.on_launch(id)).await;
            }
        }
        self.start_next_chat();
        self.start_cloud_job();
        self.start_ach_job();
        self.start_update_check().await;
        self.start_store_cm_job();
        self.start_workshop_cm_job();
        self.start_rebuild_refresh();
    }

    fn start_next_chat(&mut self) {
        if self.chat_task.is_some() || self.pending_chat.is_empty() || self.session_held() {
            return;
        }
        let Some(session) = self.session.take() else {
            return;
        };
        let Some(job) = self.pending_chat.pop_front() else {
            self.session = Some(session);
            return;
        };
        let my_id = self.account.as_ref().map(|account| account.steam_id).unwrap_or(0);
        self.chat_task = Some(Box::pin(run_chat_job(session, my_id, job)));
    }

    async fn on_chat_open(&mut self, friend_id: u64) {
        let mut changed = self.social.open(friend_id);
        if self.pending_chat.iter().any(|job| matches!(job, ChatJob::Open(id) if *id == friend_id)) {
            changed = false;
        } else {
            if self.pending_chat.len() < 64 {
                self.pending_chat.push_back(ChatJob::Open(friend_id));
            }
        }
        if changed {
            self.emit_friends().await;
        }
        self.start_next_chat();
    }

    async fn on_chat_send(&mut self, friend_id: u64, text: String) {
        let text = text.trim().to_string();
        if text.is_empty() || self.pending_chat.len() >= 64 {
            return;
        }
        self.pending_chat.push_back(ChatJob::Send(friend_id, text));
        self.start_next_chat();
    }

    async fn on_chat_end(&mut self, end: ChatEnd) {
        self.chat_task = None;
        self.apply_pushes(end.pushes);
        if end.dead || end.session.is_none() {
            self.session = None;
            self.on_dead_connection();
        } else if let Some(session) = end.session {
            self.session = Some(session);
        }
        match end.outcome {
            ChatOutcome::Opened { friend_id, messages } => self.social.set_history(friend_id, messages),
            ChatOutcome::Sent { friend_id, message } => self.social.add_outgoing(friend_id, message),
            ChatOutcome::Failed { friend_id, message } => {
                self.emit(Event::ChatFailed { friend_id, message }).await;
            }
            ChatOutcome::Profile(profile) => self.emit(Event::Profile(profile)).await,
            ChatOutcome::Blocked { friend_id, blocked, failed } => {
                if failed.is_none() {
                    self.social.mark_blocked(friend_id, blocked, None);
                }
                self.emit(Event::Blocked { friend_id, blocked, failed }).await;
            }
            ChatOutcome::Groups(groups) => {
                self.social.set_groups(groups);
            }
            ChatOutcome::GroupOpened(group) => {
                let group_id = group.id;
                self.social.open_group(group_id);
                self.social.apply_group(*group);
            }
            ChatOutcome::GroupSent { group_id, message } => {
                self.social.add_group_message(group_id, message);
            }
            ChatOutcome::GroupInvited { group_id, failed } => {
                if let Some(message) = failed {
                    self.emit(Event::GroupFailed { group_id: Some(group_id), message }).await;
                }
            }
            ChatOutcome::GroupLeft { group_id, failed } => {
                match failed {
                    Some(message) => {
                        self.emit(Event::GroupFailed { group_id: Some(group_id), message }).await;
                    }
                    None => {
                        self.social.remove_group(group_id);
                    }
                }
            }
            ChatOutcome::GroupFailed { group_id, message } => {
                self.emit(Event::GroupFailed { group_id, message }).await;
            }
        }
        self.emit_friends().await;
        self.resume_pending().await;
    }

    /// Put one chat, profile, block or group job on the queue.
    fn queue_chat_job(&mut self, job: ChatJob) {
        if self.pending_chat.len() < 64 {
            self.pending_chat.push_back(job);
        }
        self.start_next_chat();
    }

    /// The speed limit right now: the chosen limit, lowered by the schedule
    /// when its time window is active.
    fn effective_speed_limit(&self) -> u64 {
        let normal = self.speed_limit.bytes_per_sec();
        let scheduled = if self.speed_schedule.active_now() {
            self.speed_schedule.limit.bytes_per_sec()
        } else {
            None
        };
        match (normal, scheduled) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => 0,
        }
    }

    fn apply_speed_limit(&mut self) {
        self.speed_limit_bytes.store(self.effective_speed_limit(), Ordering::Relaxed);
    }

    /// Ask Steam for chat sessions, unread counts and pending pushes.
    fn start_social_poll(&mut self) {
        if self.social_task.is_some() || self.session_held() {
            return;
        }
        let Some(session) = self.session.take() else {
            return;
        };
        self.last_social_poll = Instant::now();
        let name = self.account.as_ref().map(|account| account.persona_name.clone()).unwrap_or_default();
        let want_status = self.social.want_status;
        let want_persona = self.social.want_persona;
        let friend_ids = self.social.friend_ids();
        self.social.want_status = false;
        self.social.want_persona = false;
        self.social_task = Some(Box::pin(run_social_poll(session, name, want_status, want_persona, friend_ids)));
    }

    async fn on_social_end(&mut self, end: SocialEnd) {
        self.social_task = None;
        self.last_social_poll = Instant::now();
        let mut changed = self.apply_pushes(end.pushes);
        if let Ok(sessions) = &end.result {
            if self.social.apply_active_sessions(sessions) {
                changed = true;
            }
        }
        if end.want_status && !end.status_sent {
            self.social.want_status = true;
        }
        if end.want_persona && !end.persona_sent {
            self.social.want_persona = true;
        }
        match end.session {
            Some(session) => self.session = Some(session),
            None => self.on_dead_connection(),
        }
        if changed {
            self.emit_friends().await;
        }
        self.resume_pending().await;
    }

    // -- cloud saves --------------------------------------------------------

    fn game_name(&self, app_id: AppId) -> String {
        self.game(app_id)
            .map(|game| game.name.clone())
            .unwrap_or_else(|| format!("App {}", app_id.0))
    }

    /// Local install folder of a game, if it is fully installed.
    fn installed_dir(&self, app_id: AppId) -> Option<std::path::PathBuf> {
        match self.game(app_id).map(|game| &game.status) {
            Some(InstallStatus::Installed { install_dir, .. }) => Some(install_dir.clone()),
            _ => None,
        }
    }

    fn loading_cloud_snapshot(&self, app_id: AppId) -> CloudSnapshot {
        CloudSnapshot {
            app_id,
            app_name: self.game_name(app_id),
            enabled: false,
            note: String::new(),
            folders: Vec::new(),
            files: Vec::new(),
            phase: CloudPhase::Loading,
            last_sync_unix: 0,
        }
    }

    async fn on_cloud_inspect(&mut self, app_id: AppId) {
        self.cloud_wanted = Some(app_id);
        let snapshot = self.loading_cloud_snapshot(app_id);
        self.cloud_snapshot = Some(snapshot.clone());
        self.emit(Event::Cloud(snapshot)).await;
        self.pending_cloud = Some(CloudJob::Inspect(app_id));
        self.start_cloud_job();
    }

    async fn on_cloud_sync(&mut self, app_id: AppId, conflicts: ConflictChoice) {
        self.cloud_wanted = Some(app_id);
        let mut snapshot = match self.cloud_snapshot.take() {
            Some(snapshot) if snapshot.app_id == app_id => snapshot,
            _ => self.loading_cloud_snapshot(app_id),
        };
        snapshot.phase = CloudPhase::Syncing;
        self.cloud_snapshot = Some(snapshot.clone());
        self.emit(Event::Cloud(snapshot)).await;
        self.pending_cloud = Some(CloudJob::Sync(app_id, conflicts));
        self.start_cloud_job();
    }

    async fn on_cloud_sync_file(&mut self, app_id: AppId, name: String, action: CloudFileAction) {
        self.cloud_wanted = Some(app_id);
        let mut snapshot = match self.cloud_snapshot.take() {
            Some(snapshot) if snapshot.app_id == app_id => snapshot,
            _ => self.loading_cloud_snapshot(app_id),
        };
        snapshot.phase = CloudPhase::Syncing;
        self.cloud_snapshot = Some(snapshot.clone());
        self.emit(Event::Cloud(snapshot)).await;
        self.pending_cloud = Some(CloudJob::File { app_id, name, action });
        self.start_cloud_job();
    }

    fn start_cloud_job(&mut self) {
        if self.cloud_task.is_some() || self.session_held() {
            return;
        }
        let Some(job) = self.pending_cloud.take().or_else(|| self.pending_auto_cloud.pop_front()) else {
            return;
        };
        let Some(session) = self.session.take() else {
            self.pending_cloud = Some(job);
            return;
        };
        let app_id = job.app_id();
        let name = self.game_name(app_id);
        let install_dir = self.installed_dir(app_id);
        let steam_id = self.account.as_ref().map(|account| account.steam_id).unwrap_or(0);
        self.cloud_task = Some(Box::pin(run_cloud_job(session, steam_id, app_id, name, install_dir, job)));
    }

    async fn on_cloud_end(&mut self, end: CloudEnd) {
        self.cloud_task = None;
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
        let snapshot = end.outcome.snapshot;
        if self.cloud_wanted == Some(snapshot.app_id) {
            self.cloud_snapshot = Some(snapshot.clone());
            self.emit(Event::Cloud(snapshot)).await;
        }
        self.resume_pending().await;
    }

    // -- achievements -------------------------------------------------------

    async fn on_achievements_load(&mut self, app_id: AppId) {
        let snapshot = match self.ach_snapshots.get(&app_id) {
            Some(existing) => {
                let mut copy = existing.clone();
                copy.loading = true;
                copy.error = None;
                copy
            }
            None => AchievementsSnapshot {
                app_id,
                loading: true,
                error: None,
                achievements: Vec::new(),
                updated_unix: 0,
            },
        };
        self.ach_snapshots.insert(app_id, snapshot.clone());
        self.emit(Event::Achievements(snapshot)).await;
        let running_this = matches!(&self.ach_running, Some(AchJob::Load(id)) if *id == app_id);
        // Only the newest game the user looked at still needs a queued load.
        self.pending_ach.retain(|job| match job {
            AchJob::Load(id) => *id == app_id,
            AchJob::Set { .. } | AchJob::Presence { .. } => true,
        });
        let queued = self
            .pending_ach
            .iter()
            .any(|job| matches!(job, AchJob::Load(id) if *id == app_id));
        if !queued && !running_this {
            self.pending_ach.push_back(AchJob::Load(app_id));
            self.start_ach_job();
        }
    }

    async fn on_achievement_set(&mut self, app_id: AppId, internal_name: String, unlocked: bool) {
        if self.account.is_none() {
            return;
        }
        // Changing achievements writes to the real Steam account. Only do
        // that when the user turned on Developer mode in Settings.
        if !self.developer_mode {
            self.emit(Event::AchievementSet {
                app_id,
                internal_name,
                unlocked,
                failed: Some("Developer mode is off. Turn it on in Settings to change achievements.".to_string()),
            })
            .await;
            return;
        }
        if self.pending_ach.len() >= 64 {
            self.emit(Event::AchievementSet {
                app_id,
                internal_name,
                unlocked,
                failed: Some("Too many changes are waiting. Try again in a moment.".to_string()),
            })
            .await;
            return;
        }
        let running_same = matches!(
            &self.ach_running,
            Some(AchJob::Set { app_id: running_app, internal_name: running_name, .. })
                if *running_app == app_id && running_name == &internal_name
        );
        let queued_same = self.pending_ach.iter().any(|job| {
            matches!(
                job,
                AchJob::Set { app_id: id, internal_name: name, .. } if *id == app_id && name == &internal_name
            )
        });
        if running_same || queued_same {
            return;
        }
        let running = self.running_presence();
        self.pending_ach.push_back(AchJob::Set { app_id, internal_name, unlocked, running });
        self.start_ach_job();
    }

    /// What Steam should show as "playing" right now: the running game, if any.
    fn running_presence(&self) -> Option<achievements::PlayingGame> {
        let running = self.running.as_ref()?;
        Some(achievements::PlayingGame {
            game_id: running.session.app_id.0 as u64,
            name: self.game_name(running.session.app_id),
            process_id: Some(running.child.id()),
        })
    }

    /// Queue a "playing" update for Steam. `None` tells Steam that no game
    /// is being played any more.
    fn enqueue_presence(&mut self, game: Option<achievements::PlayingGame>) {
        if self.account.is_none() {
            return;
        }
        self.pending_ach.push_back(AchJob::Presence { game });
    }

    fn queue_presence(&mut self, game: Option<achievements::PlayingGame>) {
        self.enqueue_presence(game);
        self.start_ach_job();
    }

    fn start_ach_job(&mut self) {
        if self.ach_task.is_some() || self.session_held() {
            return;
        }
        let Some(job) = self.pending_ach.pop_front() else {
            return;
        };
        let Some(session) = self.session.take() else {
            self.pending_ach.push_front(job);
            return;
        };
        let steam_id = self.account.as_ref().map(|account| account.steam_id).unwrap_or(0);
        self.ach_running = Some(job.clone());
        self.ach_task = Some(Box::pin(run_ach_job(session, steam_id, job)));
    }

    async fn on_ach_end(&mut self, end: AchEnd) {
        self.ach_task = None;
        self.ach_running = None;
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
            AchOutcome::Loaded { app_id, result } => {
                let mut start_icons = false;
                let snapshot = self
                    .ach_snapshots
                    .entry(app_id)
                    .or_insert_with(|| AchievementsSnapshot {
                        app_id,
                        loading: false,
                        error: None,
                        achievements: Vec::new(),
                        updated_unix: 0,
                    });
                snapshot.loading = false;
                let had_snapshot = snapshot.updated_unix != 0 && !snapshot.achievements.is_empty();
                let before: Vec<String> = snapshot
                    .achievements
                    .iter()
                    .filter(|achievement| achievement.unlocked)
                    .map(|achievement| achievement.internal_name.clone())
                    .collect();
                let mut fresh_achievements: Vec<String> = Vec::new();
                match result {
                    Ok(list) => {
                        start_icons = !list.is_empty();
                        if had_snapshot {
                            fresh_achievements = list
                                .iter()
                                .filter(|achievement| achievement.unlocked && !before.contains(&achievement.internal_name))
                                .map(|achievement| achievement.name.clone())
                                .collect();
                        }
                        snapshot.achievements = list;
                        snapshot.error = None;
                        snapshot.updated_unix = library::unix_now();
                    }
                    Err(error) => snapshot.error = Some(achievements::load_error(&error)),
                }
                let snapshot = snapshot.clone();
                self.emit(Event::Achievements(snapshot)).await;
                for name in fresh_achievements {
                    let game = self.game_name(app_id);
                    self.notify(
                        NotificationKind::Achievement,
                        format!("Achievement unlocked: {name}"),
                        format!("{game} · {name}"),
                    )
                    .await;
                }
                if start_icons {
                    self.start_ach_icons(app_id);
                }
            }
            AchOutcome::Saved { app_id, internal_name, unlocked, unlock_time } => {
                let mut updated = None;
                if let Some(snapshot) = self.ach_snapshots.get_mut(&app_id) {
                    if let Some(achievement) = snapshot
                        .achievements
                        .iter_mut()
                        .find(|achievement| achievement.internal_name == internal_name)
                    {
                        achievement.unlocked = unlocked;
                        achievement.unlock_time = unlock_time;
                        snapshot.updated_unix = library::unix_now();
                    }
                    updated = Some(snapshot.clone());
                }
                if let Some(snapshot) = updated {
                    self.emit(Event::Achievements(snapshot)).await;
                }
                self.emit(Event::AchievementSet {
                    app_id,
                    internal_name: internal_name.clone(),
                    unlocked,
                    failed: None,
                })
                .await;
                if unlocked {
                    let name = self
                        .ach_snapshots
                        .get(&app_id)
                        .and_then(|snapshot| {
                            snapshot
                                .achievements
                                .iter()
                                .find(|achievement| achievement.internal_name == internal_name)
                                .map(|achievement| achievement.name.clone())
                        })
                        .unwrap_or_else(|| internal_name.clone());
                    let game = self.game_name(app_id);
                    self.notify(
                        NotificationKind::Achievement,
                        format!("Achievement unlocked: {name}"),
                        format!("{game} · {name}"),
                    )
                    .await;
                }
            }
            AchOutcome::SaveFailed { app_id, internal_name, unlocked, message } => {
                self.emit(Event::AchievementSet {
                    app_id,
                    internal_name,
                    unlocked,
                    failed: Some(message),
                })
                .await;
            }
            AchOutcome::Presence => {}
        }
        self.resume_pending().await;
    }

    /// Start downloading the icons that are still missing for one game.
    fn start_ach_icons(&mut self, app_id: AppId) {
        if self.ach_icons_task.is_some() {
            self.ach_icons_wanted = Some(app_id);
            return;
        }
        let Some(snapshot) = self.ach_snapshots.get(&app_id) else {
            return;
        };
        let tasks = achievements::plan_icons(&paths::achievement_icon_dir(), app_id, &snapshot.achievements);
        if tasks.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::unbounded_channel();
        self.ach_icons_task = Some(Box::pin(async move {
            let http = art::client();
            for task in tasks {
                let mut color = task.color_path;
                if let Some((url, path)) = task.color_download {
                    color = achievements::download_icon(&http, &url, &path).await;
                }
                let mut gray = task.gray_path;
                if let Some((url, path)) = task.gray_download {
                    gray = achievements::download_icon(&http, &url, &path).await;
                }
                if tx.send((app_id, task.internal_name, color, gray)).is_err() {
                    break;
                }
            }
        }));
        self.ach_icons_rx = Some(rx);
    }

    async fn apply_ach_icon(&mut self, message: AchIconMsg) {
        let (app_id, internal_name, icon_path, icon_gray_path) = message;
        let mut updated = None;
        if let Some(snapshot) = self.ach_snapshots.get_mut(&app_id) {
            if let Some(achievement) = snapshot
                .achievements
                .iter_mut()
                .find(|achievement| achievement.internal_name == internal_name)
            {
                achievement.icon_path = icon_path;
                achievement.icon_gray_path = icon_gray_path;
                updated = Some(snapshot.clone());
            }
        }
        if let Some(snapshot) = updated {
            self.emit(Event::Achievements(snapshot)).await;
        }
    }

    async fn on_ach_icons(&mut self, message: Option<AchIconMsg>) {
        match message {
            Some(message) => self.apply_ach_icon(message).await,
            None => {
                self.ach_icons_task = None;
                self.ach_icons_rx = None;
                if let Some(next) = self.ach_icons_wanted.take() {
                    self.start_ach_icons(next);
                }
            }
        }
    }

    async fn on_ach_icons_job(&mut self) {
        // Keep the updates that were still in the channel when the task ended.
        let mut pending = Vec::new();
        if let Some(rx) = self.ach_icons_rx.as_mut() {
            while let Ok(message) = rx.try_recv() {
                pending.push(message);
            }
        }
        self.ach_icons_task = None;
        self.ach_icons_rx = None;
        for message in pending {
            self.apply_ach_icon(message).await;
        }
        if let Some(next) = self.ach_icons_wanted.take() {
            self.start_ach_icons(next);
        }
    }

    /// Read the achievements of a game again after it stopped, so newly
    /// unlocked ones show up in the library.
    fn queue_achievements_refresh(&mut self, app_id: AppId) {
        if self.account.is_none() || !self.ach_snapshots.contains_key(&app_id) {
            return;
        }
        let queued = self
            .pending_ach
            .iter()
            .any(|job| matches!(job, AchJob::Load(id) if *id == app_id));
        if !queued {
            self.pending_ach.push_back(AchJob::Load(app_id));
        }
        self.start_ach_job();
    }

    // -- connection ---------------------------------------------------------

    /// Open a new connection attempt when none is running and none is open.
    fn start_connect(&mut self) {
        if self.connecting.is_some() || self.connection.is_some() || self.session.is_some() {
            return;
        }
        self.connection_state = ConnectionState::Connecting;
        self.connecting = Some(Box::pin(connect::connect()));
    }

    async fn on_connected(&mut self, connection: Option<CmConnection>) {
        self.connecting = None;
        match connection {
            Some(connection) => {
                self.connection = Some(connection);
                self.connection_state = ConnectionState::Online;
                self.emit(Event::Connection(ConnectionState::Online)).await;
                if self.after_relogin.is_some() {
                    // Reconnect after a dropped connection: sign in again
                    // with the refresh token, then continue the action.
                    if let Some(connection) = self.connection.take() {
                        self.start_silent_relogin(connection);
                    }
                } else if let Some((account, password, remember)) = self.pending_login.take() {
                    self.begin_login(account, password, remember);
                } else if self.saved.is_some() {
                    // A saved session signs in first; a QR code that was asked
                    // for at startup is not needed.
                    self.pending_qr = None;
                    self.start_resume().await;
                } else if let Some(remember) = self.pending_qr.take() {
                    self.begin_qr_login(remember);
                } else {
                    self.start_resume().await;
                }
            }
            None => {
                self.connection_state = ConnectionState::Offline;
                self.emit(Event::Connection(ConnectionState::Offline)).await;
                if self.pending_login.take().is_some() {
                    self.emit(Event::LoginFailed {
                        kind: LoginErrorKind::Network,
                        message: OFFLINE_MESSAGE.to_string(),
                    })
                    .await;
                } else if self.pending_qr.take().is_some() {
                    // The QR panel shows the message and a Refresh button.
                    self.emit(Event::LoginQrFailed {
                        message: OFFLINE_MESSAGE.to_string(),
                    })
                    .await;
                }
            }
        }
    }

    // -- commands -----------------------------------------------------------

    async fn on_command(&mut self, command: Command) {
        match command {
            Command::Login { account, password, remember } => self.on_login(account, password, remember).await,
            Command::LoginQr { remember } => self.on_login_qr(remember).await,
            Command::QrRemember(remember) => self.on_qr_remember(remember),
            Command::SubmitGuard { code } => self.on_submit_guard(code).await,
            Command::CancelLogin => self.on_cancel_login().await,
            Command::SignOut => self.on_sign_out().await,
            Command::SetRememberSession(value) => self.on_set_remember(value).await,
            Command::RequestDetails { app_id } => self.on_request_details(app_id).await,
            Command::Install { app_id } => self.on_install(app_id).await,
            Command::PauseToggle { app_id } => self.on_pause_toggle(app_id).await,
            Command::PauseAllToggle => self.on_pause_all().await,
            Command::CancelDownload { app_id } => self.on_cancel_download(app_id).await,
            Command::Uninstall { app_id } => self.on_uninstall(app_id).await,
            Command::Launch { app_id } => self.on_launch(app_id).await,
            Command::Stop { app_id } => self.on_stop(app_id).await,
            Command::SetSpeedLimit(limit) => {
                self.speed_limit = limit;
                self.apply_speed_limit();
            }
            Command::SetSpeedSchedule(schedule) => {
                self.speed_schedule = schedule;
                self.apply_speed_limit();
                self.save_settings();
            }
            Command::SetInstallDir(dir) => self.on_set_install_dir(dir).await,
            Command::Verify { app_id } => self.on_verify(app_id).await,
            Command::Update { app_id } => self.on_update(app_id).await,
            Command::SetLaunchOptions { app_id, text } => self.on_set_launch_options(app_id, text).await,
            Command::QueueMoveUp { app_id } => self.on_queue_move(app_id, true).await,
            Command::QueueMoveDown { app_id } => self.on_queue_move(app_id, false).await,
            Command::SetMinimizeToTray { enabled } => {
                self.minimize_to_tray = enabled;
                self.save_settings();
            }
            Command::SetAutostart { enabled } => self.on_set_autostart(enabled).await,
            Command::SetDeveloperMode { enabled } => {
                self.developer_mode = enabled;
                self.save_settings();
            }
            Command::ClearCache => self.on_clear_cache().await,
            Command::ChatOpen { friend_id } => self.on_chat_open(friend_id).await,
            Command::ChatSend { friend_id, text } => self.on_chat_send(friend_id, text).await,
            Command::FriendProfile { friend_id } => self.queue_chat_job(ChatJob::Profile(friend_id)),
            Command::FriendBlock { friend_id } => self.queue_chat_job(ChatJob::Block { friend_id, unblock: false }),
            Command::FriendUnblock { friend_id } => self.queue_chat_job(ChatJob::Block { friend_id, unblock: true }),
            Command::GroupList => self.queue_chat_job(ChatJob::GroupList),
            Command::GroupCreate { name, friends } => {
                let name = name.trim().to_string();
                if !name.is_empty() {
                    let friends: Vec<u64> = friends.into_iter().take(32).collect();
                    self.queue_chat_job(ChatJob::GroupCreate { name, friends });
                }
            }
            Command::GroupOpen { group_id } => {
                if group_id != 0 {
                    if self.social.open_group(group_id) {
                        self.emit_friends().await;
                    }
                    self.queue_chat_job(ChatJob::GroupOpen(group_id));
                }
            }
            Command::GroupSend { group_id, text } => {
                let text = text.trim().to_string();
                if !text.is_empty() && group_id != 0 {
                    let chat_id = self.social.group_chat_id(group_id);
                    self.queue_chat_job(ChatJob::GroupSend { group_id, chat_id, text });
                }
            }
            Command::GroupInvite { group_id, friend_id } => {
                if group_id != 0 && friend_id != 0 {
                    self.queue_chat_job(ChatJob::GroupInvite { group_id, friend_id });
                }
            }
            Command::GroupLeave { group_id } => {
                if group_id != 0 {
                    self.queue_chat_job(ChatJob::GroupLeave(group_id));
                }
            }
            Command::NotificationsMarkRead => {
                let mut changed = false;
                for item in &mut self.notifications {
                    if !item.read {
                        item.read = true;
                        changed = true;
                    }
                }
                if changed {
                    self.emit_notifications().await;
                }
            }
            Command::NotificationsClear { id } => {
                match id {
                    Some(id) => self.notifications.retain(|item| item.id != id),
                    None => self.notifications.clear(),
                }
                self.emit_notifications().await;
            }
            Command::ScreenshotsList { app_id } => {
                let account_id = self
                    .account
                    .as_ref()
                    .map(|account| account_id_from_steam_id(account.steam_id))
                    .unwrap_or(0);
                let items = screenshots::list_screenshots(app_id.0, account_id);
                self.emit(Event::Screenshots { app_id, items }).await;
            }
            Command::CloudInspect { app_id } => self.on_cloud_inspect(app_id).await,
            Command::CloudSync { app_id, conflicts } => self.on_cloud_sync(app_id, conflicts).await,
            Command::CloudSyncFile { app_id, name, action } => self.on_cloud_sync_file(app_id, name, action).await,
            Command::AchievementsLoad { app_id } => self.on_achievements_load(app_id).await,
            Command::AchievementSet { app_id, internal_name, unlocked } => {
                self.on_achievement_set(app_id, internal_name, unlocked).await
            }
            Command::SteamLinkCheck { app_id } => self.on_steam_link_check(app_id).await,
            Command::LaunchViaSteam { app_id } => self.on_launch_via_steam(app_id).await,
            Command::StoreFeatured => self.queue_store_http(store::StoreHttpJob::Featured),
            Command::StoreSearch { query } => {
                let query = query.trim().to_string();
                if !query.is_empty() {
                    self.queue_store_http(store::StoreHttpJob::Search { query, start: 0 });
                }
            }
            Command::StoreSearchMore { query, start } => {
                let query = query.trim().to_string();
                if !query.is_empty() {
                    self.queue_store_http(store::StoreHttpJob::Search { query, start });
                }
            }
            Command::StoreBrowse { filter, start } => self.queue_store_http(store::StoreHttpJob::Browse { filter, start }),
            Command::StoreDetails { app_id } => self.queue_store_http(store::StoreHttpJob::Details(app_id)),
            Command::StoreNews { app_id } => self.queue_store_http(store::StoreHttpJob::News(app_id)),
            Command::StoreReviews { app_id } => self.queue_store_http(store::StoreHttpJob::Reviews(app_id)),
            Command::StoreMoreLike { app_id } => self.queue_store_http(store::StoreHttpJob::MoreLike(app_id)),
            Command::StoreGuides { app_id } => self.queue_store_http(store::StoreHttpJob::Guides(app_id)),
            Command::StoreImage { url } => self.queue_store_image(url),
            Command::StoreWishlistLoad => self.queue_store_cm(store::StoreCmJob::WishlistLoad),
            Command::StoreWishlistAdd { app_id } => self.queue_store_cm(store::StoreCmJob::WishlistAdd(app_id)),
            Command::StoreWishlistRemove { app_id } => {
                self.queue_store_cm(store::StoreCmJob::WishlistRemove(app_id))
            }
            Command::StoreWishlistMore { app_ids } => {
                let app_ids: Vec<u32> = app_ids.into_iter().take(48).collect();
                if !app_ids.is_empty() {
                    self.queue_store_http(store::StoreHttpJob::Listings(app_ids));
                }
            }
            Command::StoreClaimFree { app_id } => self.queue_store_cm(store::StoreCmJob::ClaimFree(app_id)),
            Command::StoreRegisterKey { key } => {
                let key = key.trim().to_string();
                if !key.is_empty() {
                    self.queue_store_cm(store::StoreCmJob::RegisterKey(key));
                }
            }
            Command::WorkshopBrowse { app_id, sort, search } => self.on_workshop_browse(app_id, sort, search, 1).await,
            Command::WorkshopMore { app_id, sort, search, page } => {
                self.on_workshop_browse(app_id, sort, search, page.max(2)).await
            }
            Command::WorkshopSubscribed { app_id } => self.on_workshop_subscribed(app_id).await,
            Command::WorkshopInstalled { app_id } => self.on_workshop_installed(app_id).await,
            Command::WorkshopDetails { ids } => self.on_workshop_details(ids).await,
            Command::WorkshopSubscribe { app_id, item_id } => self.on_workshop_subscribe(app_id, item_id).await,
            Command::WorkshopUnsubscribe { app_id, item_id } => self.on_workshop_unsubscribe(app_id, item_id).await,
            Command::WorkshopDownload { app_id, item_id } => self.on_workshop_download(app_id, item_id).await,
            Command::WorkshopPauseDownload => self.on_workshop_pause_download().await,
            Command::WorkshopResumeDownload => self.on_workshop_resume_download().await,
            Command::WorkshopCancelDownload => self.on_workshop_cancel_download().await,
            Command::WorkshopRemove { app_id, item_id } => self.on_workshop_remove(app_id, item_id).await,
            Command::WorkshopComments { item_id } => self.on_workshop_comments(item_id).await,
            Command::WorkshopPostComment { item_id, text } => self.on_workshop_post_comment(item_id, text).await,
            Command::WorkshopVote { item_id, vote_up } => self.on_workshop_vote(item_id, vote_up).await,
            Command::WorkshopCollectionSubscribe { app_id, item_id } => {
                self.on_workshop_collection_subscribe(app_id, item_id).await
            }
        }
    }

    // -- native Store -------------------------------------------------------

    fn queue_store_http(&mut self, job: store::StoreHttpJob) {
        if self.pending_store_http.len() >= 512 {
            return;
        }
        self.pending_store_http.push_back(job);
        self.start_store_http();
    }

    fn queue_store_image(&mut self, url: String) {
        if url.trim().is_empty() || self.store_images_requested.contains(&url) {
            return;
        }
        // Up to six images download at the same time in the worker pool. API
        // calls (search, game page) use their own queue, so images never
        // delay them.
        self.store_images_requested.insert(url.clone());
        let _ = self.store_image_tx.send(url);
    }

    fn start_store_http(&mut self) {
        if self.store_http_task.is_some() {
            return;
        }
        let Some(job) = self.pending_store_http.pop_front() else {
            return;
        };
        self.store_http_task = Some(Box::pin(store::run_http(job)));
    }

    /// One preview image finished (or failed) in the worker pool.
    async fn on_store_image(&mut self, url: String, result: Result<PathBuf, String>) {
        self.store_images_requested.remove(&url);
        let path = match result {
            Ok(path) => path.to_str().map(|text| text.to_string()),
            Err(_) => None,
        };
        self.emit(Event::Store(StoreEvent::Image { url, path })).await;
    }

    async fn on_store_http_end(&mut self, event: StoreEvent) {
        self.store_http_task = None;
        if let StoreEvent::Image { url, .. } = &event {
            // The URL is no longer on its way; a later request may load it again.
            self.store_images_requested.remove(url);
        }
        if let StoreEvent::Listings { result: Ok(cards) } = &event {
            // Keep the backend wishlist in step with the cards the UI asked
            // for. Skip games that were removed from the wishlist meanwhile.
            for card in cards {
                if self.store_wishlist.app_ids.contains(&card.app_id)
                    && !self.store_wishlist.cards.iter().any(|existing| existing.app_id == card.app_id)
                {
                    self.store_wishlist.cards.push(card.clone());
                }
            }
        }
        // A game page with DLC gets cards (name, price) for its DLC list too.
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

    fn queue_store_cm(&mut self, job: store::StoreCmJob) {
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

    fn start_store_cm_job(&mut self) {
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

    async fn on_store_cm_end(&mut self, end: store::StoreCmEnd) {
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
                // Cards come over HTTP in a separate job, so the CM session is
                // free again straight away.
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
                // Fetch the card of the new game over HTTP, not while the
                // CM session is held.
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

    /// A new licence was added: ask Steam for the owned games and rebuild
    /// the library so the new game appears with its "In Library" badge.
    fn request_library_rebuild(&mut self) {
        self.rebuild_library_pending = true;
        self.start_rebuild_refresh();
    }

    fn start_rebuild_refresh(&mut self) {
        if !self.rebuild_library_pending || self.refresh_task.is_some() || self.session.is_none() {
            return;
        }
        self.rebuild_library_pending = false;
        self.start_refresh_inner(true);
    }

    // -- official Steam client ----------------------------------------------

    /// Report whether an installed game depends on the official Steam client
    /// (it ships `steam_api64.dll` or `steam_api.dll`).
    async fn on_steam_link_check(&mut self, app_id: AppId) {
        let steamworks = match self.game(app_id).map(|game| &game.status) {
            Some(InstallStatus::Installed { install_dir, .. }) => installed::uses_steam_api(install_dir),
            _ => false,
        };
        self.emit(Event::SteamLink { app_id, steamworks }).await;
    }

    /// Ask the official Steam client on this PC to start the game. Online
    /// play, invites and anti-cheat only work when the real Steam client runs
    /// the game, so this hands the launch over to it.
    async fn on_launch_via_steam(&mut self, app_id: AppId) {
        let failed = match self.game(app_id).map(|game| &game.status) {
            Some(InstallStatus::Installed { .. }) => installed::launch_via_steam(app_id.0).err(),
            Some(InstallStatus::Running | InstallStatus::Launching) => Some("Stop the game first.".to_string()),
            _ => Some("Install the game first.".to_string()),
        };
        self.emit(Event::SteamLaunch { app_id, failed }).await;
    }

    // -- sign-in (steam-auth + steam-session) -------------------------------

    async fn on_login(&mut self, account: String, password: String, remember: bool) {
        // Already signed in, or a password sign-in is still running: nothing
        // to do.
        if self.session.is_some() || self.await_code.is_some() {
            return;
        }
        if self.login.is_some() {
            if !self.login_is_qr {
                return;
            }
            // The form and the QR code share one screen: typing a password
            // replaces the QR sign-in that is still waiting for a phone.
            self.login = None;
            self.login_is_qr = false;
            self.pending_qr = None;
        }
        // A manual sign-in replaces any saved login that is still waiting.
        self.saved = None;
        match self.connection_state {
            ConnectionState::Online => self.begin_login(account, password, remember),
            ConnectionState::Connecting => {
                // The connection attempt is still running; continue with this
                // sign-in as soon as it finishes.
                self.pending_login = Some((account, password, remember));
            }
            ConnectionState::Offline => {
                self.emit(Event::LoginFailed {
                    kind: LoginErrorKind::Network,
                    message: OFFLINE_MESSAGE.to_string(),
                })
                .await;
                // Try again in the background, so a retry works when the
                // network is back.
                self.start_connect();
            }
        }
    }

    fn begin_login(&mut self, account: String, password: String, remember: bool) {
        let Some(connection) = self.connection.take() else {
            // No free connection: connect again and keep this sign-in for
            // when the connection is up.
            self.pending_login = Some((account, password, remember));
            self.start_connect();
            return;
        };
        self.login_remember = remember;
        self.login_is_auto = false;
        self.login_is_qr = false;
        self.login = Some(login::begin_login(connection, account, password, self.events.clone()));
    }

    /// Start a QR sign-in. The Steam mobile app scans the code and approves
    /// the sign-in; no password or Steam Guard code is typed.
    async fn on_login_qr(&mut self, remember: bool) {
        if self.session.is_some() {
            return;
        }
        if self.login.is_some() {
            if !self.login_is_qr {
                // A password sign-in is still running; keep it.
                return;
            }
            // Ask for a fresh QR code: drop the old QR sign-in (this closes
            // its connection, so `begin_qr_login` opens a new one).
            self.login = None;
            self.login_is_qr = false;
        }
        // A QR code started from the Steam Guard prompt drops that prompt.
        self.await_code = None;
        self.pending_login = None;
        // A manual sign-in replaces any saved login that is still waiting.
        self.saved = None;
        match self.connection_state {
            ConnectionState::Online => self.begin_qr_login(remember),
            ConnectionState::Connecting => {
                self.pending_qr = Some(remember);
            }
            ConnectionState::Offline => {
                self.emit(Event::LoginQrFailed {
                    message: OFFLINE_MESSAGE.to_string(),
                })
                .await;
                self.start_connect();
            }
        }
    }

    fn begin_qr_login(&mut self, remember: bool) {
        let Some(connection) = self.connection.take() else {
            self.pending_qr = Some(remember);
            self.start_connect();
            return;
        };
        self.login_remember = remember;
        self.login_is_auto = false;
        self.login_is_qr = true;
        self.login = Some(login::begin_qr_login(connection, self.events.clone()));
    }

    /// Keep "Remember session" in step with the switch while the QR code is
    /// on screen and its sign-in is already running.
    fn on_qr_remember(&mut self, remember: bool) {
        if self.login_is_qr && self.login.is_some() {
            self.login_remember = remember;
        }
        if let Some(pending) = self.pending_qr.as_mut() {
            *pending = remember;
        }
    }

    /// Sign in with the saved session token after the first connection is
    /// up. Does nothing when there is no saved login.
    async fn start_resume(&mut self) {
        if self.account.is_some() || self.login.is_some() || self.await_code.is_some() {
            return;
        }
        let Some(saved) = self.saved.take() else {
            return;
        };
        let Some(connection) = self.connection.take() else {
            self.saved = Some(saved);
            return;
        };
        self.login_remember = true;
        self.login_is_auto = true;
        self.login_is_qr = false;
        self.emit(Event::ResumingSession).await;
        self.login = Some(login::resume_login(
            connection,
            saved.login,
            saved.persona_name,
            self.events.clone(),
        ));
    }

    /// Sign in again without showing the login screen, then continue with
    /// `after`. The old session (if any) is dropped first.
    fn begin_relogin(&mut self, after: AfterRelogin) {
        self.after_relogin = Some(after);
        self.session = None;
        if self.login.is_some() || self.await_code.is_some() {
            return;
        }
        if let Some(connection) = self.connection.take() {
            self.start_silent_relogin(connection);
        } else if self.connecting.is_none() {
            self.connection_state = ConnectionState::Connecting;
            self.connecting = Some(Box::pin(connect::connect()));
        }
    }

    fn start_silent_relogin(&mut self, connection: CmConnection) {
        let Some(relogin) = self.relogin.as_ref() else {
            self.connection = Some(connection);
            self.after_relogin = None;
            return;
        };
        let stored = steam_auth::StoredLogin {
            account_name: relogin.account_name.clone(),
            steam_id: relogin.steam_id,
            refresh_token: relogin.refresh_token.clone(),
            guard_data: relogin.guard_data.clone(),
            saved_at: library::unix_now(),
        };
        let persona = self.account.as_ref().map(|account| account.persona_name.clone()).unwrap_or_default();
        self.silent_relogin = true;
        self.login_is_auto = false;
        self.login_is_qr = false;
        self.login = Some(login::resume_login(connection, stored, persona, self.events.clone()));
    }

    /// Save the signed-in account's token, or forget it.
    fn save_session(&mut self, remember: bool) -> bool {
        if remember {
            let (Some(relogin), Some(account)) = (self.relogin.as_ref(), self.account.as_ref()) else {
                return false;
            };
            let session = CachedSession {
                login: steam_auth::StoredLogin {
                    account_name: relogin.account_name.clone(),
                    steam_id: relogin.steam_id,
                    refresh_token: relogin.refresh_token.clone(),
                    guard_data: relogin.guard_data.clone(),
                    saved_at: library::unix_now(),
                },
                persona_name: account.persona_name.clone(),
            };
            session_store::save(&session).is_ok()
        } else {
            session_store::clear().is_ok()
        }
    }

    async fn on_submit_guard(&mut self, code: String) {
        if self.login.is_some() {
            return;
        }
        let Some(waiting) = self.await_code.take() else {
            return;
        };
        self.login = Some(login::submit_code(
            waiting.connection,
            waiting.auth,
            code,
            waiting.code_kind,
            waiting.account,
            self.events.clone(),
        ));
    }

    async fn on_cancel_login(&mut self) {
        self.pending_login = None;
        self.pending_qr = None;
        if self.login.take().is_some() && self.connection.is_none() && self.session.is_none() {
            // The running flow owned the connection; dropping it closed the
            // connection. Open a fresh one so the next sign-in is ready.
            self.start_connect();
        }
        if let Some(waiting) = self.await_code.take() {
            if self.connection.is_none() && self.session.is_none() {
                self.connection = Some(waiting.connection);
                self.connection_state = ConnectionState::Online;
            }
        }
    }

    async fn on_login_end(&mut self, end: LoginEnd) {
        self.login = None;
        let was_qr = self.login_is_qr;
        self.login_is_qr = false;
        match end {
            LoginEnd::NeedCode {
                connection,
                auth,
                code_kind,
                account,
                prompt,
            } => {
                self.await_code = Some(AwaitCode {
                    connection,
                    auth,
                    code_kind,
                    account,
                });
                self.emit(Event::Guard(prompt)).await;
            }
            LoginEnd::CodeRejected {
                connection,
                auth,
                code_kind,
                account,
                message,
            } => {
                self.await_code = Some(AwaitCode {
                    connection,
                    auth,
                    code_kind,
                    account,
                });
                self.emit(Event::LoginFailed {
                    kind: LoginErrorKind::GuardCode,
                    message,
                })
                .await;
            }
            LoginEnd::LoggedIn {
                session,
                relogin,
                account,
                owned,
            } => {
                if self.silent_relogin {
                    // Reconnected in the background: keep the current library
                    // (and any running download or game) and continue.
                    self.silent_relogin = false;
                    self.session = Some(session);
                    self.relogin = Some(relogin);
                    self.account = Some(account);
                    self.last_session_ping = Instant::now();
                    self.social.want_persona = true;
                    self.social.want_status = true;
                    // Steam forgot the played game when the connection dropped.
                    if let Some(presence) = self.running_presence() {
                        self.enqueue_presence(Some(presence));
                    }
                    let _ = self.merge_playtime(&owned);
                    let friends_changed = self.drain_session_pushes();
                    let after = self.after_relogin.take();
                    self.emit_library().await;
                    if friends_changed {
                        self.emit_friends().await;
                    }
                    match after {
                        Some(AfterRelogin::Install(id)) => {
                            let wanted = matches!(
                                self.game(id).map(|game| &game.status),
                                Some(InstallStatus::Installing { .. })
                                    | Some(InstallStatus::Paused { .. })
                                    | Some(InstallStatus::Updating { .. })
                            );
                            if wanted {
                                Box::pin(self.start_install(id)).await;
                            }
                        }
                        Some(AfterRelogin::Launch(id)) => {
                            self.on_launch(id).await;
                        }
                        _ => {}
                    }
                    if let Some(id) = self.pending_install.take() {
                        if matches!(
                            self.game(id).map(|game| &game.status),
                            Some(InstallStatus::Installing { .. } | InstallStatus::Updating { .. })
                        ) {
                            Box::pin(self.start_install(id)).await;
                        }
                    }
                    if let Some(id) = self.pending_launch.take() {
                        if matches!(self.game(id).map(|game| &game.status), Some(InstallStatus::Installed { .. })) {
                            self.on_launch(id).await;
                        }
                    }
                    self.resume_pending().await;
                    return;
                }
                self.last_session_ping = Instant::now();
                let remember = self.login_remember;
                self.login_is_auto = false;
                self.saved = None;
                self.details_requested.clear();
                self.session = Some(session);
                self.relogin = Some(relogin);
                self.account = Some(account.clone());
                self.build_library(&owned);
                self.social.reset(account.steam_id, &account.persona_name);
                self.pending_chat.clear();
                self.pending_cloud = None;
                self.cloud_snapshot = None;
                self.cloud_wanted = None;
                self.last_social_poll = Instant::now();
                let _ = self.drain_session_pushes();
                self.launching = None;
                self.kill_running();
                self.completed.clear();
                // Save or forget the session token after a real sign-in.
                if remember {
                    if !self.save_session(true) {
                        self.emit(Event::SessionSaveFailed).await;
                    }
                } else {
                    let _ = self.save_session(false);
                }
                self.updates.clear();
                self.update_restore = None;
                self.emit_library().await;
                self.emit_friends().await;
                self.emit(Event::LoggedIn { account, remember }).await;
                // Check the installed games for a newer build on Steam.
                self.request_update_check().await;
                self.start_art_job();
                self.store_wishlist = StoreWishlist::default();
                self.queue_store_cm(store::StoreCmJob::WishlistLoad);
                self.reset_workshop();
            }
            LoginEnd::Failed {
                connection,
                kind,
                message,
            } => {
                if self.silent_relogin {
                    self.silent_relogin = false;
                    self.login_is_auto = false;
                    let after = self.after_relogin.take();
                    if let Some(connection) = connection {
                        self.connection = Some(connection);
                        self.connection_state = ConnectionState::Online;
                    }
                    // A network problem is worth another try from the timer.
                    if matches!(kind, LoginErrorKind::Network | LoginErrorKind::Timeout) {
                        if let Some(after) = after {
                            self.after_relogin = Some(after);
                            return;
                        }
                    }
                    match after {
                        Some(AfterRelogin::Install(id)) => {
                            self.install_retry = None;
                            self.pause_after_prepare = None;
                            self.fail_install(id, "Lost the connection to Steam. Check your internet and try again.".to_string()).await;
                        }
                        Some(AfterRelogin::Launch(id)) => {
                            self.launch_retry = None;
                            self.emit(Event::LaunchFailed {
                                app_id: id,
                                message: "Lost the connection to Steam. Check your internet and try again.".to_string(),
                            })
                            .await;
                        }
                        _ => {}
                    }
                    return;
                }
                let was_auto = self.login_is_auto;
                self.login_is_auto = false;
                // The saved token was rejected: remove the saved login.
                if was_auto && kind == LoginErrorKind::Expired {
                    let _ = session_store::clear();
                }
                match connection {
                    Some(connection) => {
                        self.connection = Some(connection);
                        self.connection_state = ConnectionState::Online;
                    }
                    // The flow lost its connection: open a fresh one so a
                    // retry works.
                    None => self.start_connect(),
                }
                if was_qr {
                    // The QR panel shows this and offers a refresh button; the
                    // password form stays as the user left it.
                    self.emit(Event::LoginQrFailed { message }).await;
                } else {
                    self.emit(Event::LoginFailed { kind, message }).await;
                }
            }
        }
    }

    /// Build the library from the owned games, the manifests on disk and
    /// the cached cover art.
    fn build_library(&mut self, owned: &[OwnedGame]) {
        let base = PathBuf::from(&self.install_dir);
        let on_disk = installed::scan_all(&base);
        let cache = paths::art_cache_dir();
        let mut art_hits = HashMap::new();
        for app_id in owned.iter().map(|game| game.app_id).chain(on_disk.keys().copied()) {
            let id = AppId(app_id);
            if let Some(found) = art::cached(&cache, id) {
                art_hits.insert(app_id, found);
            }
        }
        self.games = library::build_games(owned, &on_disk, &art_hits, library::unix_now());
        for game in &mut self.games {
            if let Some(options) = self.launch_options.get(&game.app_id.0) {
                game.launch_options = options.clone();
            }
        }
    }

    /// Download cover and hero for every game that has none yet.
    fn start_art_job(&mut self) {
        let missing: Vec<AppId> = self
            .games
            .iter()
            .filter(|game| game.cover_path.is_none())
            .map(|game| game.app_id)
            .collect();
        if missing.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let cache = paths::art_cache_dir();
        self.art_task = Some(Box::pin(async move {
            // Several games at the same time, so a big library fills in a few
            // seconds instead of waiting for every game one by one.
            const ART_WORKERS: usize = 6;
            let http = art::client();
            let mut set = tokio::task::JoinSet::new();
            for app_id in missing {
                if set.len() >= ART_WORKERS {
                    let _ = set.join_next().await;
                }
                let http = http.clone();
                let cache = cache.clone();
                let tx = tx.clone();
                set.spawn(async move {
                    if let Some((cover, hero)) = art::fetch_art(&http, &cache, app_id).await {
                        let _ = tx.send((app_id, cover, hero));
                    }
                });
            }
            while set.join_next().await.is_some() {}
        }));
        self.art_rx = Some(rx);
    }

    async fn on_art(&mut self, message: Option<ArtMsg>) {
        match message {
            Some((app_id, cover, hero)) => {
                if let Some(game) = self.game_mut(app_id) {
                    game.cover_path = Some(cover);
                    game.hero_path = Some(hero);
                }
                self.emit_library().await;
            }
            None => {
                self.art_task = None;
                self.art_rx = None;
            }
        }
    }

    /// Remember session turned on (save the token now) or off (forget it).
    async fn on_set_remember(&mut self, value: bool) {
        if self.account.is_none() {
            return;
        }
        if !self.save_session(value) {
            self.emit(Event::SessionSaveFailed).await;
        }
    }

    /// Ask for the store details of one game (developer, genre, description).
    async fn on_request_details(&mut self, id: AppId) {
        let Some(game) = self.game(id) else {
            return;
        };
        if !game.developer.is_empty() || !game.genre.is_empty() || !game.description.is_empty() {
            return;
        }
        if self.details_requested.contains(&id) || self.details_task.is_some() {
            return;
        }
        self.details_requested.push(id);
        let cache = paths::details_cache_dir();
        if let Some(hit) = details::cached(&cache, id) {
            if let Some(game) = self.game_mut(id) {
                game.developer = hit.developer;
                game.genre = hit.genre;
                game.description = hit.description;
            }
            self.details_requested.retain(|pending| *pending != id);
            self.emit_library().await;
            return;
        }
        let (tx, rx) = mpsc::unbounded_channel();
        self.details_task = Some(Box::pin(async move {
            let http = art::client();
            let found = details::fetch(&http, &cache, id).await;
            let _ = tx.send((id, found));
        }));
        self.details_rx = Some(rx);
    }

    async fn on_details(&mut self, message: Option<DetailsMsg>) {
        match message {
            Some((id, found)) => {
                self.details_requested.retain(|pending| *pending != id);
                if let Some(found) = found {
                    if let Some(game) = self.game_mut(id) {
                        game.developer = found.developer;
                        game.genre = found.genre;
                        game.description = found.description;
                    }
                    self.emit_library().await;
                }
            }
            None => {
                self.details_task = None;
                self.details_rx = None;
            }
        }
    }

    /// Refresh playtime and last played from Steam (after a game stops) and
    /// keep the session alive while the app is idle.
    fn start_refresh(&mut self) {
        self.start_refresh_inner(false);
    }

    fn start_refresh_inner(&mut self, rebuild: bool) {
        if self.refresh_task.is_some() {
            return;
        }
        let Some(mut session) = self.session.take() else {
            return;
        };
        let steam_id = session.steam_id;
        self.refresh_task = Some(Box::pin(async move {
            match library::fetch_owned(&mut session, steam_id).await {
                Ok(owned) => RefreshEnd {
                    session,
                    owned: Some(owned),
                    dead: false,
                    rebuild,
                },
                Err(error) => RefreshEnd {
                    session,
                    owned: None,
                    dead: library::session_dead(&error),
                    rebuild,
                },
            }
        }));
    }

    /// Copy playtime and last played from a fresh owned list into the games.
    fn merge_playtime(&mut self, owned: &[OwnedGame]) -> bool {
        let now = library::unix_now();
        let mut changed = false;
        for item in owned {
            if let Some(game) = self.game_mut(AppId(item.app_id)) {
                let playtime = library::format_playtime(item.playtime_minutes);
                let last_played = library::format_last_played(item.last_played_unix, now);
                if game.playtime != playtime
                    || game.last_played != last_played
                    || game.playtime_minutes != item.playtime_minutes
                    || game.last_played_unix != item.last_played_unix as u64
                {
                    game.playtime = playtime;
                    game.last_played = last_played;
                    game.playtime_minutes = item.playtime_minutes;
                    game.last_played_unix = item.last_played_unix as u64;
                    changed = true;
                }
            }
        }
        changed
    }

    async fn on_refresh(&mut self, end: RefreshEnd) {
        self.refresh_task = None;
        if end.dead {
            // The CM connection was closed (for example while idle). Sign in
            // again with the refresh token so the next action still works.
            if end.rebuild {
                self.rebuild_library_pending = true;
            }
            self.on_dead_connection();
            return;
        }
        self.session = Some(end.session);
        self.last_session_ping = Instant::now();
        let library_changed = match end.owned.as_deref() {
            Some(owned) if end.rebuild => {
                // A free licence or product key was added: rebuild the whole
                // library so the new game shows up. Keep a running game as
                // Running and drop update marks for games that are gone.
                self.build_library(owned);
                if let Some(running) = &self.running {
                    if let Some(game) = self.game_mut(running.session.app_id) {
                        game.status = InstallStatus::Running;
                    }
                }
                let still_here: HashSet<AppId> = self
                    .games
                    .iter()
                    .filter(|game| game.status.is_installed_or_better())
                    .map(|game| game.app_id)
                    .collect();
                self.updates.retain(|id| still_here.contains(id));
                self.start_art_job();
                true
            }
            Some(owned) => self.merge_playtime(owned),
            None => false,
        };
        let friends_changed = self.drain_session_pushes();
        if library_changed {
            self.emit_library().await;
        }
        if friends_changed {
            self.emit_friends().await;
        }
        // Commands that arrived while the refresh held the session.
        self.resume_pending().await;
    }

    async fn on_sign_out(&mut self) {
        self.pending_login = None;
        self.pending_qr = None;
        // Dropping a running sign-in closes the connection it used.
        self.login = None;
        self.await_code = None;
        // A running install stops; partial files stay on disk for next time.
        self.install_run = None;
        self.pause_after_prepare = None;
        self.cancel_after_prepare = None;
        self.silent_relogin = false;
        self.after_relogin = None;
        self.install_retry = None;
        self.launch_retry = None;
        self.pending_install = None;
        self.pending_launch = None;
        self.art_task = None;
        self.art_rx = None;
        self.details_task = None;
        self.details_rx = None;
        self.details_requested.clear();
        self.refresh_task = None;
        self.updates_task = None;
        self.updates_pending = false;
        self.updates.clear();
        self.update_restore = None;
        self.social_task = None;
        self.chat_task = None;
        self.pending_chat.clear();
        self.cloud_task = None;
        self.pending_cloud = None;
        self.pending_auto_cloud.clear();
        self.cloud_snapshot = None;
        self.cloud_wanted = None;
        self.ach_task = None;
        self.ach_running = None;
        self.pending_ach.clear();
        self.ach_snapshots.clear();
        self.ach_icons_task = None;
        self.ach_icons_rx = None;
        self.ach_icons_wanted = None;
        self.store_http_task = None;
        self.pending_store_http.clear();
        self.store_images_requested.clear();
        self.store_cm_task = None;
        self.store_cm_running = None;
        self.pending_store_cm.clear();
        self.store_wishlist = StoreWishlist::default();
        self.reset_workshop();
        self.rebuild_library_pending = false;
        self.verify_app = None;
        self.verify_restore = None;
        self.social.clear();
        self.notifications.clear();
        self.online_friends.clear();
        self.online_initialized = false;
        self.emit_notifications().await;
        // Stop the real game process that is still running, if any.
        self.kill_running();
        self.launching = None;
        // Real sign-out: send CMsgClientLogOff to Steam, then drop the
        // session.
        if let Some(mut session) = self.session.take() {
            let _ = tokio::time::timeout(Duration::from_secs(3), session.log_off()).await;
        }
        // Signing out forgets the saved session too.
        let _ = session_store::clear();
        self.saved = None;
        self.relogin = None;
        self.account = None;
        self.rate = None;
        self.games.clear();
        self.queue.clear();
        self.completed.clear();
        self.emit_library().await;
        self.emit(Event::SignedOut).await;
        if self.connection.is_none() {
            // The signed-on connection went away with the session. Open a
            // fresh one so the next sign-in is ready.
            self.start_connect();
        }
    }

    // -- library / installs / launch ----------------------------------------

    async fn on_install(&mut self, id: AppId) {
        let Some(game) = self.game(id) else {
            return;
        };
        if game.status.is_installed_or_better()
            || game.status.is_downloading()
            || game.status.is_verifying()
            || game.status == InstallStatus::Queued
        {
            return;
        }
        let has_active = self.games.iter().any(|game| game.status.is_downloading() || game.status.is_verifying());
        if has_active {
            if let Some(game) = self.game_mut(id) {
                game.status = InstallStatus::Queued;
            }
            if !self.queue.contains(&id) {
                self.queue.push(id);
            }
            self.emit_library().await;
            self.emit(Event::Queued { app_id: id }).await;
        } else if self.start_install(id).await {
            self.emit(Event::DownloadStarted { app_id: id }).await;
        }
    }

    /// Check the files of an installed game: broken or missing files are
    /// downloaded again, good files stay where they are.
    async fn on_verify(&mut self, id: AppId) {
        if self.install_run.is_some()
            || self
                .games
                .iter()
                .any(|game| game.status.is_downloading() || game.status.is_verifying())
        {
            return;
        }
        if self.launching.is_some() || self.running.is_some() {
            return;
        }
        let Some(game) = self.game(id) else {
            return;
        };
        let InstallStatus::Installed { install_dir, size_on_disk_bytes } = &game.status else {
            return;
        };
        let install_dir = install_dir.clone();
        let size_on_disk_bytes = *size_on_disk_bytes;
        if installed::is_steam_client_install(id.0, &install_dir) {
            // The files belong to the official Steam client. A check here
            // would download a second copy into RustySteam's own folder.
            self.emit(Event::Verified {
                app_id: id,
                failed: Some("This game is installed by the official Steam client. Check its files in Steam.".to_string()),
            })
            .await;
            return;
        }
        let restore = (id, install_dir, size_on_disk_bytes);
        self.verify_app = Some(id);
        self.verify_restore = Some(restore);
        // A file check has its own status and progress, separate from downloads.
        if let Some(game) = self.game_mut(id) {
            game.status = InstallStatus::Verifying {
                progress: Progress {
                    bytes_done: 0,
                    bytes_total: 0,
                    bytes_per_sec: 0,
                },
            };
        }
        Box::pin(self.start_install(id)).await;
    }

    /// Start the update of an installed game to the newer build Steam has.
    async fn on_update(&mut self, id: AppId) {
        if self.install_run.is_some()
            || self
                .games
                .iter()
                .any(|game| game.status.is_downloading() || game.status.is_verifying())
            || self.launching.is_some()
            || self.running.is_some()
        {
            return;
        }
        if !self.updates.contains(&id) {
            return;
        }
        let Some(game) = self.game(id) else {
            return;
        };
        let InstallStatus::Installed { install_dir, size_on_disk_bytes } = &game.status else {
            return;
        };
        let install_dir = install_dir.clone();
        let size_on_disk_bytes = *size_on_disk_bytes;
        // The copy in the official Steam client's library belongs to Steam.
        if installed::is_steam_client_install(id.0, &install_dir) {
            return;
        }
        self.update_restore = Some((id, install_dir, size_on_disk_bytes));
        if let Some(game) = self.game_mut(id) {
            game.status = InstallStatus::Updating {
                progress: Progress {
                    bytes_done: 0,
                    bytes_total: 0,
                    bytes_per_sec: 0,
                },
            };
        }
        Box::pin(self.start_install(id)).await;
    }

    /// Put a game whose update stopped back to Installed. The files stay
    /// where they are; the old manifest makes the next update pick up from
    /// them again.
    fn restore_update(&mut self, app_id: AppId) {
        let Some((_, install_dir, size_on_disk_bytes)) = self.update_restore.take() else {
            return;
        };
        if let Some(game) = self.game_mut(app_id) {
            game.status = InstallStatus::Installed {
                install_dir,
                size_on_disk_bytes,
            };
            game.size_label = size_label(size_on_disk_bytes);
            game.size_mb = bytes_as_mb(size_on_disk_bytes);
        }
    }

    /// Ask for a new check of installed games for updates, and start it
    /// when the Steam session is free.
    async fn request_update_check(&mut self) {
        if self.account.is_none() {
            return;
        }
        self.updates_pending = true;
        self.start_update_check().await;
    }

    async fn start_update_check(&mut self) {
        if !self.updates_pending || self.updates_task.is_some() || self.session_held() {
            return;
        }
        let Some(mut session) = self.session.take() else {
            return;
        };
        let base = PathBuf::from(&self.install_dir);
        let mut candidates = Vec::new();
        for game in &self.games {
            let InstallStatus::Installed { install_dir, .. } = &game.status else {
                continue;
            };
            // Games installed by the official Steam client are updated by Steam.
            if installed::is_steam_client_install(game.app_id.0, install_dir) {
                continue;
            }
            let Some(details) = installed::read_acf_details(&base, game.app_id.0) else {
                continue;
            };
            if details.build_id == 0 && details.depots.is_empty() {
                continue;
            }
            candidates.push(UpdateCandidate {
                app_id: game.app_id,
                build_id: details.build_id,
                depots: details.depots,
            });
        }
        if candidates.is_empty() {
            self.updates_pending = false;
            self.session = Some(session);
            if !self.updates.is_empty() {
                self.updates.clear();
                self.emit_library().await;
            }
            return;
        }
        self.updates_pending = false;
        self.updates_task = Some(Box::pin(async move {
            let (updates, dead) = install::check_updates(&mut session, &candidates).await;
            UpdateCheckEnd {
                session: if dead { None } else { Some(session) },
                updates,
                dead,
            }
        }));
    }

    async fn on_update_check_end(&mut self, end: UpdateCheckEnd) {
        self.updates_task = None;
        if end.dead || end.session.is_none() {
            // The connection dropped during the check: sign in again and
            // run the check once more when the session is back.
            self.session = None;
            self.updates_pending = true;
            self.on_dead_connection();
            return;
        }
        self.session = end.session;
        let mut updates: HashSet<AppId> = end.updates.into_iter().collect();
        // Only a game that is installed (and not being updated) can have an update.
        updates.retain(|id| matches!(self.game(*id).map(|game| &game.status), Some(InstallStatus::Installed { .. })));
        if updates != self.updates {
            let fresh: Vec<AppId> = updates
                .iter()
                .copied()
                .filter(|id| !self.updates.contains(id))
                .collect();
            self.updates = updates;
            self.emit_library().await;
            for id in fresh {
                let name = self.game_name(id);
                self.notify(
                    NotificationKind::GameUpdate,
                    format!("Update available for {name}"),
                    format!("A newer version of {name} is ready on Steam. Open the game page to update."),
                )
                .await;
            }
        }
        self.resume_pending().await;
    }

    async fn on_queue_move(&mut self, id: AppId, up: bool) {
        let Some(pos) = self.queue.iter().position(|queued| *queued == id) else {
            return;
        };
        let target = if up { pos.checked_sub(1) } else { Some(pos + 1).filter(|next| *next < self.queue.len()) };
        let Some(target) = target else {
            return;
        };
        self.queue.swap(pos, target);
        self.emit_library().await;
    }

    fn save_settings(&self) {
        let saved = settings::AppSettings {
            minimize_to_tray: self.minimize_to_tray,
            start_with_windows: self.start_with_windows,
            developer_mode: self.developer_mode,
            launch_options: self.launch_options.clone(),
            speed_schedule: self.speed_schedule,
        };
        settings::save(&saved);
    }

    async fn on_set_launch_options(&mut self, id: AppId, text: String) {
        let text = text.trim().to_string();
        if text.is_empty() {
            self.launch_options.remove(&id.0);
        } else {
            self.launch_options.insert(id.0, text.clone());
        }
        self.save_settings();
        if let Some(game) = self.game_mut(id) {
            game.launch_options = text;
        }
        self.emit_library().await;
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

    async fn on_clear_cache(&mut self) {
        let art_dir = paths::art_cache_dir();
        let details_dir = paths::details_cache_dir();
        let icons_dir = paths::achievement_icon_dir();
        // Drop waiting images too; the UI asks for the visible ones again
        // when it hears that the cache is empty.
        self.store_images_requested.clear();
        let store_bytes = steam_store::clear_cache().await;
        let bytes = settings::dir_size(&art_dir) + settings::dir_size(&details_dir) + settings::dir_size(&icons_dir) + store_bytes;
        settings::remove_dir_contents(&art_dir);
        settings::remove_dir_contents(&details_dir);
        settings::remove_dir_contents(&icons_dir);
        // Forget the cached icon paths so the UI falls back cleanly.
        let mut snapshots = Vec::new();
        for snapshot in self.ach_snapshots.values_mut() {
            for achievement in &mut snapshot.achievements {
                achievement.icon_path = None;
                achievement.icon_gray_path = None;
            }
            snapshots.push(snapshot.clone());
        }
        for snapshot in snapshots {
            self.emit(Event::Achievements(snapshot)).await;
        }
        self.emit(Event::CacheCleared { bytes }).await;
    }

    fn queue_auto_cloud_sync(&mut self, id: AppId) {
        // Upload newer saves after a game stops, like the official client.
        if self.account.is_some() {
            self.pending_auto_cloud.push_back(CloudJob::AutoSync(id));
        }
    }

    /// Start (or resume) the install of a game: ask Steam for the plan in
    /// the background. Returns false when it could not start at all.
    async fn start_install(&mut self, id: AppId) -> bool {
        let Some(name) = self.game(id).map(|game| game.name.clone()) else {
            return false;
        };
        let fresh = !matches!(
            self.game(id).map(|game| &game.status),
            Some(InstallStatus::Installing { .. } | InstallStatus::Verifying { .. } | InstallStatus::Updating { .. })
        );
        if let Some(game) = self.game_mut(id) {
            if fresh {
                game.status = InstallStatus::Installing {
                    progress: Progress {
                        bytes_done: 0,
                        bytes_total: 0,
                        bytes_per_sec: 0,
                    },
                };
            }
        }
        let Some(session) = self.session.take() else {
            if self.session_busy() && self.account.is_some() {
                // A background task (refresh, social poll, chat or cloud)
                // holds the session for a moment: start the install as soon
                // as it comes back.
                self.pending_install = Some(id);
                self.emit_library().await;
                return true;
            }
            // Not signed in / session lost.
            self.fail_install(id, "No connection to Steam. Sign in again and try again.".to_string()).await;
            return false;
        };
        self.rate = None;
        self.last_progress_emit = Instant::now();
        self.apply_speed_limit();
        self.emit_library().await;

        let base_dir = PathBuf::from(&self.install_dir);
        let steam_id = self.account.as_ref().map(|account| account.steam_id).unwrap_or(0);
        // An update changes the installed copy in place and reuses the
        // files that did not change.
        let existing = self
            .update_restore
            .as_ref()
            .filter(|(app_id, ..)| *app_id == id)
            .map(|(_, install_dir, _)| ExistingInstall {
                install_dir: install_dir.clone(),
                depots: installed::read_acf_details(&base_dir, id.0)
                    .map(|details| details.depots)
                    .unwrap_or_default(),
            });
        let prepare = install::prepare(session, id, name, base_dir, steam_id, existing);
        let future: InstallFuture = Box::pin(async move {
            InstallEnd::Prepared {
                app_id: id,
                result: Box::new(prepare.await),
            }
        });
        self.install_run = Some(InstallRun::Preparing { app_id: id, future });
        true
    }

    async fn on_install_end(&mut self, end: InstallEnd) {
        match end {
            InstallEnd::Prepared { app_id, result } => {
                self.install_run = None;
                match *result {
                    PrepareEnd::Ready { session, plan } => {
                        self.session = Some(session);
                        self.install_retry = None;
                        let game_dir = plan.install_dir.clone();
                        let total_bytes = plan.total_bytes;
                        if let Some(game) = self.game_mut(app_id) {
                            game.depots = plan.depots_info.clone();
                            game.size_label = size_label(total_bytes);
                            game.size_mb = bytes_as_mb(total_bytes);
                            match &mut game.status {
                                InstallStatus::Installing { progress }
                                | InstallStatus::Verifying { progress }
                                | InstallStatus::Updating { progress } => {
                                    // Keep bytes_done so a resumed download continues
                                    // from the shown percentage instead of 0%.
                                    progress.bytes_total = total_bytes;
                                    progress.bytes_per_sec = 0;
                                }
                                _ => {}
                            }
                        }
                        if self.cancel_after_prepare == Some(app_id) {
                            self.cancel_after_prepare = None;
                            self.pause_after_prepare = None;
                            if self.verify_app == Some(app_id) {
                                // Cancelling a file check keeps the game.
                                self.verify_app = None;
                                if let Some((_, dir, size)) = self.verify_restore.take() {
                                    if let Some(game) = self.game_mut(app_id) {
                                        game.status = InstallStatus::Installed {
                                            install_dir: dir,
                                            size_on_disk_bytes: size,
                                        };
                                    }
                                }
                                self.emit_library().await;
                                self.emit(Event::Verified {
                                    app_id,
                                    failed: Some("The file check was cancelled.".to_string()),
                                })
                                .await;
                                self.session_step_done().await;
                                return;
                            }
                            if self.update_restore.as_ref().is_some_and(|(app, ..)| *app == app_id) {
                                // Stopping an update keeps the game installed.
                                self.restore_update(app_id);
                                self.emit_library().await;
                                self.emit(Event::UpdateEnded {
                                    app_id,
                                    failed: Some("The update was cancelled. Start the update again to finish it.".to_string()),
                                })
                                .await;
                                self.session_step_done().await;
                                return;
                            }
                            self.remove_partial(app_id, Some(&game_dir)).await;
                            self.session_step_done().await;
                            return;
                        }
                        self.emit_library().await;
                        if self.pause_after_prepare == Some(app_id) {
                            self.pause_after_prepare = None;
                            if let Some(game) = self.game_mut(app_id) {
                                match &game.status {
                                    InstallStatus::Installing { progress } | InstallStatus::Updating { progress } => {
                                        game.status = InstallStatus::Paused {
                                            progress: progress.clone(),
                                        };
                                    }
                                    _ => {}
                                }
                            }
                            self.emit_library().await;
                            self.session_step_done().await;
                            return;
                        }
                        let download = install::download(plan, self.progress_tx.clone(), self.speed_limit_bytes.clone());
                        let future: InstallFuture = Box::pin(async move {
                            InstallEnd::Downloaded {
                                app_id,
                                result: download.await,
                            }
                        });
                        self.install_run = Some(InstallRun::Downloading { app_id, future });
                    }
                    PrepareEnd::Failed { session, message } => {
                        self.session = session;
                        let cancelled = self.cancel_after_prepare == Some(app_id);
                        self.cancel_after_prepare = None;
                        if cancelled {
                            self.pause_after_prepare = None;
                            if self.verify_app == Some(app_id) {
                                // Cancelling a file check keeps the game.
                                self.verify_app = None;
                                if let Some((_, dir, size)) = self.verify_restore.take() {
                                    if let Some(game) = self.game_mut(app_id) {
                                        game.status = InstallStatus::Installed {
                                            install_dir: dir,
                                            size_on_disk_bytes: size,
                                        };
                                    }
                                }
                                self.emit_library().await;
                                self.emit(Event::Verified {
                                    app_id,
                                    failed: Some("The file check was cancelled.".to_string()),
                                })
                                .await;
                                self.session_step_done().await;
                                return;
                            }
                            if self.update_restore.as_ref().is_some_and(|(app, ..)| *app == app_id) {
                                // Stopping an update keeps the game installed.
                                self.restore_update(app_id);
                                self.emit_library().await;
                                self.emit(Event::UpdateEnded {
                                    app_id,
                                    failed: Some("The update was cancelled. Start the update again to finish it.".to_string()),
                                })
                                .await;
                                self.session_step_done().await;
                                return;
                            }
                            let base = PathBuf::from(&self.install_dir);
                            let game_dir = self.game(app_id).map(|game| base.join(installed::game_dir_name(&game.name, app_id.0)));
                            self.remove_partial(app_id, game_dir.as_deref()).await;
                            self.session_step_done().await;
                            return;
                        }
                        // The connection dropped while Steam was asked for the
                        // plan: reconnect and try once more before failing.
                        if self.session.is_none() && self.relogin.is_some() && self.install_retry != Some(app_id) {
                            self.install_retry = Some(app_id);
                            self.begin_relogin(AfterRelogin::Install(app_id));
                            return;
                        }
                        self.install_retry = None;
                        self.pause_after_prepare = None;
                        self.fail_install(app_id, errors::download_error(&message)).await;
                    }
                }
            }
            InstallEnd::Downloaded { app_id, result } => {
                self.install_run = None;
                match result {
                    install::DownloadEnd::Done { install_dir, size_bytes } => {
                        self.finish_install(app_id, install_dir, size_bytes).await;
                    }
                    install::DownloadEnd::Failed { message } => {
                        self.fail_install(app_id, errors::download_error(&message)).await;
                    }
                }
            }
        }
        self.session_step_done().await;
    }

    async fn on_progress(&mut self, progress: DownloadProgress) {
        let active = matches!(
            &self.install_run,
            Some(InstallRun::Downloading { app_id, .. }) if app_id.0 == progress.app_id
        );
        if !active {
            return;
        }
        let now = Instant::now();
        let bytes = progress.bytes;
        let rate = match self.rate {
            Some((last_bytes, last_time, smoothed)) if bytes >= last_bytes => {
                let dt = now.saturating_duration_since(last_time).as_secs_f32().max(0.001);
                let instant = (bytes - last_bytes) as f32 / dt;
                smoothed * 0.65 + instant * 0.35
            }
            _ => 0.0,
        };
        self.rate = Some((bytes, now, rate));
        if let Some(game) = self.game_mut(AppId(progress.app_id)) {
            match &mut game.status {
                InstallStatus::Installing { progress: shown } | InstallStatus::Updating { progress: shown } => {
                    shown.bytes_total = progress.total.max(bytes);
                    shown.bytes_done = bytes;
                    shown.bytes_per_sec = rate.max(0.0) as u64;
                }
                InstallStatus::Verifying { progress: shown } => {
                    shown.bytes_total = progress.total.max(bytes);
                    shown.bytes_done = bytes;
                }
                _ => {}
            }
        }
        if now.saturating_duration_since(self.last_progress_emit) >= Duration::from_millis(120) {
            self.last_progress_emit = now;
            self.emit_library().await;
        }
    }

    async fn finish_install(&mut self, app_id: AppId, install_dir: PathBuf, size_bytes: u64) {
        self.rate = None;
        if self.update_restore.as_ref().is_some_and(|(app, ..)| *app == app_id) {
            // An update finished: the game stays installed with the new build.
            self.update_restore = None;
            self.updates.remove(&app_id);
            let label = size_label(size_bytes);
            if let Some(game) = self.game_mut(app_id) {
                let installed_unix = library::install_time(&install_dir);
                game.status = InstallStatus::Installed {
                    install_dir,
                    size_on_disk_bytes: size_bytes,
                };
                game.installed_unix = installed_unix;
                game.size_mb = bytes_as_mb(size_bytes);
                game.size_label = label;
            }
            self.emit_library().await;
            self.emit(Event::UpdateEnded { app_id, failed: None }).await;
            let name = self.game_name(app_id);
            self.notify(
                NotificationKind::GameUpdate,
                format!("{name} is updated"),
                format!("{name} now has the newest version."),
            )
            .await;
            self.promote_next().await;
            return;
        }
        if self.verify_app == Some(app_id) {
            // A file check finished: the game stays installed, it is not a
            // new download.
            self.verify_app = None;
            self.verify_restore = None;
            let label = size_label(size_bytes);
            if let Some(game) = self.game_mut(app_id) {
                let installed_unix = library::install_time(&install_dir);
                game.status = InstallStatus::Installed {
                    install_dir,
                    size_on_disk_bytes: size_bytes,
                };
                game.installed_unix = installed_unix;
                game.size_mb = bytes_as_mb(size_bytes);
                game.size_label = label;
            }
            self.emit_library().await;
            self.emit(Event::Verified { app_id, failed: None }).await;
            self.promote_next().await;
            return;
        }
        let label = size_label(size_bytes);
        self.queue.retain(|queued| *queued != app_id);
        let mut completed = None;
        if let Some(game) = self.game_mut(app_id) {
            let installed_unix = library::install_time(&install_dir);
            game.status = InstallStatus::Installed {
                install_dir,
                size_on_disk_bytes: size_bytes,
            };
            game.installed_unix = installed_unix;
            game.size_mb = bytes_as_mb(size_bytes);
            game.size_label = label.clone();
            game.last_played = "Today".to_string();
            game.last_played_unix = library::unix_now();
            completed = Some(CompletedItem {
                title: game.name.clone(),
                size_label: label,
            });
        }
        if let Some(item) = completed {
            self.completed.insert(0, item);
        }
        self.emit_library().await;
        self.emit(Event::DownloadCompleted { app_id }).await;
        let name = self.game_name(app_id);
        self.notify(
            NotificationKind::DownloadDone,
            format!("{name} is ready to play"),
            format!("{name} finished downloading."),
        )
        .await;
        self.promote_next().await;
    }

    async fn fail_install(&mut self, app_id: AppId, message: String) {
        self.rate = None;
        if self.verify_app == Some(app_id) {
            // The check failed: put the game back to installed.
            self.verify_app = None;
            if let Some((_, dir, size)) = self.verify_restore.take() {
                if let Some(game) = self.game_mut(app_id) {
                    game.status = InstallStatus::Installed {
                        install_dir: dir,
                        size_on_disk_bytes: size,
                    };
                }
            }
            self.emit_library().await;
            self.emit(Event::Verified { app_id, failed: Some(message) }).await;
            self.promote_next().await;
            return;
        }
        if self.update_restore.as_ref().is_some_and(|(app, ..)| *app == app_id) {
            // A failed update keeps the game at its old build.
            self.restore_update(app_id);
            self.emit_library().await;
            self.emit(Event::UpdateEnded { app_id, failed: Some(message) }).await;
            self.promote_next().await;
            return;
        }
        if let Some(game) = self.game_mut(app_id) {
            game.status = InstallStatus::Failed { message: message.clone() };
        }
        self.emit_library().await;
        self.emit(Event::DownloadFailed { app_id, message }).await;
        self.promote_next().await;
    }

    /// Start the first queued game when nothing is downloading.
    async fn promote_next(&mut self) {
        if self.install_run.is_some()
            || self
                .games
                .iter()
                .any(|game| game.status.is_downloading() || game.status.is_verifying())
        {
            return;
        }
        let listed = self
            .queue
            .iter()
            .copied()
            .find(|id| self.game(*id).map(|game| game.status == InstallStatus::Queued).unwrap_or(false));
        let id = match listed.or_else(|| self.games.iter().find(|game| game.status == InstallStatus::Queued).map(|game| game.app_id)) {
            Some(id) => id,
            None => return,
        };
        self.queue.retain(|queued| *queued != id);
        if Box::pin(self.start_install(id)).await {
            self.emit(Event::DownloadStarted { app_id: id }).await;
        }
    }

    async fn on_pause_toggle(&mut self, id: AppId) {
        let Some(game) = self.game(id) else {
            return;
        };
        match &game.status {
            InstallStatus::Installing { .. } | InstallStatus::Updating { .. } => {
                let preparing = matches!(&self.install_run, Some(run) if run.app_id() == id && matches!(run, InstallRun::Preparing { .. }));
                if preparing {
                    // The plan is still being fetched: pause as soon as it is ready.
                    self.pause_after_prepare = Some(id);
                    return;
                }
                if matches!(&self.install_run, Some(run) if run.app_id() == id) {
                    // Dropping the future stops the download. Files already
                    // written stay on disk and are reused on resume.
                    self.install_run = None;
                }
                // An update keeps its `update_restore`: the game stays at the
                // old build until the update finishes, and a resume continues
                // it as an update.
                if let Some(game) = self.game_mut(id) {
                    match &game.status {
                        InstallStatus::Installing { progress } | InstallStatus::Updating { progress } => {
                            game.status = InstallStatus::Paused {
                                progress: progress.clone(),
                            };
                        }
                        _ => {}
                    }
                }
                self.rate = None;
                self.emit_library().await;
            }
            InstallStatus::Paused { progress } => {
                // Resume: only when nothing else is running.
                if self.install_run.is_some() || self.games.iter().any(|other| other.status.is_downloading() && other.app_id != id) {
                    return;
                }
                let progress = progress.clone();
                let is_update = self.update_restore.as_ref().is_some_and(|(app, ..)| *app == id);
                if let Some(game) = self.game_mut(id) {
                    game.status = if is_update {
                        InstallStatus::Updating { progress }
                    } else {
                        InstallStatus::Installing { progress }
                    };
                }
                self.start_install(id).await;
            }
            _ => {}
        }
    }

    async fn on_pause_all(&mut self) {
        let installing: Vec<AppId> = self
            .games
            .iter()
            .filter(|game| matches!(game.status, InstallStatus::Installing { .. } | InstallStatus::Updating { .. }))
            .map(|game| game.app_id)
            .collect();
        if !installing.is_empty() {
            for id in installing {
                // Boxed: `on_pause_all` and `on_pause_toggle` call each other.
                Box::pin(self.on_pause_toggle(id)).await;
            }
            return;
        }
        if let Some(id) = self
            .games
            .iter()
            .find(|game| matches!(game.status, InstallStatus::Paused { .. }))
            .map(|game| game.app_id)
        {
            Box::pin(self.on_pause_toggle(id)).await;
        }
    }

    async fn on_cancel_download(&mut self, id: AppId) {
        let Some(game) = self.game(id) else {
            return;
        };
        if self.verify_app == Some(id) {
            // Cancelling a file check only stops the check; the game stays.
            let preparing = matches!(&self.install_run, Some(run) if run.app_id() == id && matches!(run, InstallRun::Preparing { .. }));
            if preparing {
                self.cancel_after_prepare = Some(id);
                return;
            }
            if matches!(&self.install_run, Some(run) if run.app_id() == id) {
                self.install_run = None;
            }
            self.rate = None;
            self.verify_app = None;
            if let Some((_, dir, size)) = self.verify_restore.take() {
                if let Some(game) = self.game_mut(id) {
                    game.status = InstallStatus::Installed {
                        install_dir: dir,
                        size_on_disk_bytes: size,
                    };
                }
            }
            self.emit_library().await;
            self.emit(Event::Verified {
                app_id: id,
                failed: Some("The file check was cancelled.".to_string()),
            })
            .await;
            self.promote_next().await;
            return;
        }
        let paused_update = matches!(&game.status, InstallStatus::Paused { .. })
            && self.update_restore.as_ref().is_some_and(|(app, ..)| *app == id);
        if matches!(&game.status, InstallStatus::Updating { .. }) || paused_update {
            // Stopping an update keeps the game installed.
            let preparing = matches!(&self.install_run, Some(run) if run.app_id() == id && matches!(run, InstallRun::Preparing { .. }));
            if preparing {
                self.cancel_after_prepare = Some(id);
                return;
            }
            if matches!(&self.install_run, Some(run) if run.app_id() == id) {
                self.install_run = None;
            }
            self.rate = None;
            self.restore_update(id);
            self.emit_library().await;
            self.emit(Event::UpdateEnded {
                app_id: id,
                failed: Some("The update was cancelled. Start the update again to finish it.".to_string()),
            })
            .await;
            self.promote_next().await;
            return;
        }
        match &game.status {
            InstallStatus::Queued => {
                self.queue.retain(|queued| *queued != id);
                if let Some(game) = self.game_mut(id) {
                    game.status = InstallStatus::NotInstalled;
                }
                self.emit_library().await;
                self.emit(Event::DownloadCancelled { app_id: id, was_active: false }).await;
            }
            InstallStatus::Paused { .. } => {
                self.remove_partial(id, None).await;
            }
            InstallStatus::Installing { .. } => {
                let preparing = matches!(&self.install_run, Some(run) if run.app_id() == id && matches!(run, InstallRun::Preparing { .. }));
                if preparing {
                    // Wait for the plan to come back, then remove everything.
                    self.cancel_after_prepare = Some(id);
                    return;
                }
                let game_dir = self.game(id).map(|game| PathBuf::from(&self.install_dir).join(installed::game_dir_name(&game.name, id.0)));
                if matches!(&self.install_run, Some(run) if run.app_id() == id) {
                    self.install_run = None;
                }
                self.remove_partial(id, game_dir.as_deref()).await;
            }
            _ => {}
        }
    }

    /// Remove a cancelled or paused-download folder and its manifest.
    async fn remove_partial(&mut self, id: AppId, game_dir: Option<&Path>) {
        self.rate = None;
        let base = PathBuf::from(&self.install_dir);
        let fallback = self.game(id).map(|game| base.join(installed::game_dir_name(&game.name, id.0)));
        let dir = game_dir.map(Path::to_path_buf).or(fallback);
        let _ = installed::remove_install(&base, id.0, dir.as_deref());
        if let Some(game) = self.game_mut(id) {
            game.status = InstallStatus::NotInstalled;
            game.size_label = "—".to_string();
        }
        self.emit_library().await;
        self.emit(Event::DownloadCancelled { app_id: id, was_active: true }).await;
        self.promote_next().await;
    }

    async fn on_uninstall(&mut self, id: AppId) {
        let Some(game) = self.game(id) else {
            return;
        };
        if !game.status.is_installed_or_better() {
            return;
        }
        // A launch that is still starting uses the Steam session; wait for
        // it to finish before an uninstall can run.
        if self.launching.is_some() {
            return;
        }
        let base = PathBuf::from(&self.install_dir);
        let dir = match &game.status {
            InstallStatus::Installed { install_dir, .. } => Some(install_dir.clone()),
            _ => self.running.as_ref().map(|running| running.session.install_dir.clone()),
        };
        // The copy in the official Steam client's library belongs to Steam:
        // removing it here would break Steam's own installation.
        if dir.as_deref().is_some_and(|dir| installed::is_steam_client_install(id.0, dir)) {
            self.emit(Event::UninstallFailed {
                app_id: id,
                message: "This game is installed by the official Steam client. Uninstall it in Steam.".to_string(),
            })
            .await;
            return;
        }
        if self.running.as_ref().map(|running| running.session.app_id) == Some(id) {
            self.stop_running_process();
            self.queue_presence(None);
        }
        let _ = installed::remove_install(&base, id.0, dir.as_deref());
        self.updates.remove(&id);
        if let Some(game) = self.game_mut(id) {
            game.status = InstallStatus::NotInstalled;
            game.size_label = "—".to_string();
            game.size_mb = 0.0;
        }
        self.emit_library().await;
        self.emit(Event::Uninstalled { app_id: id }).await;
    }

    async fn on_launch(&mut self, id: AppId) {
        if self.launching.is_some() || self.running.is_some() {
            return;
        }
        let Some(game) = self.game(id) else {
            return;
        };
        let InstallStatus::Installed {
            install_dir,
            size_on_disk_bytes,
        } = &game.status
        else {
            return;
        };
        let game_session = GameSession {
            app_id: id,
            install_dir: install_dir.clone(),
            size_bytes: *size_on_disk_bytes,
        };
        let game_name = game.name.clone();
        let launch_args = game.launch_options.clone();
        let steam_id = self.account.as_ref().map(|account| account.steam_id).unwrap_or(0);
        let Some(mut session) = self.session.take() else {
            if self.session_busy() && self.account.is_some() {
                // A background task holds the session for a moment: launch
                // as soon as it comes back.
                self.pending_launch = Some(id);
                return;
            }
            // Not signed in / session lost: the game cannot start.
            self.restore_installed(game_session);
            self.emit_library().await;
            self.emit(Event::LaunchFailed {
                app_id: id,
                message: "No connection to Steam. Sign in again and try again.".to_string(),
            })
            .await;
            return;
        };
        if let Some(game) = self.game_mut(id) {
            game.status = InstallStatus::Launching;
        }
        self.emit_library().await;

        // The real launch: read the app's launch entries from Steam (PICS),
        // pick the Windows x64 entry and start the executable.
        let info = game_session.clone();
        let future: LaunchFuture = Box::pin(async move {
            let http = reqwest::Client::new();
            let app_info = match get_app_info(&http, &mut session, id.0, None, false).await {
                Ok(found) => found,
                Err(error) => {
                    let dead = library::pics_dead(&error);
                    return LaunchEnd::Failed {
                        app_id: id,
                        game: Some(info),
                        session: if dead { None } else { Some(session) },
                        message: format!("Could not load the game info from Steam: {error}"),
                    };
                }
            };
            // Pull newer cloud saves down before the game starts, like the
            // official client. A cloud problem does not stop the launch.
            let cloud_result = cloud::sync(
                &mut session,
                &http,
                steam_id,
                id,
                &game_name,
                Some(&info.install_dir),
                ConflictChoice::KeepNewest,
            )
            .await;
            if cloud_result.dead {
                return LaunchEnd::Failed {
                    app_id: id,
                    game: Some(info),
                    session: None,
                    message: "Lost the connection to Steam. Check your internet.".to_string(),
                };
            }
            let plan = match plan_launch(&app_info, &info.install_dir, id.0, &Target::WINDOWS_X64, true) {
                Ok(plan) => plan,
                Err(error) => {
                    return LaunchEnd::Failed {
                        app_id: id,
                        game: Some(info),
                        session: Some(session),
                        message: format!("Could not start the game: {error}"),
                    }
                }
            };
            let mut command = plan.command.command;
            let extra_args = launch_args.trim();
            if !extra_args.is_empty() {
                // On Windows the game receives the options exactly as typed,
                // like Steam passes them. On other systems the shell rules
                // split the text into arguments.
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    command.raw_arg(format!(" {extra_args}"));
                }
                #[cfg(not(windows))]
                {
                    match shlex::split(extra_args) {
                        Some(extra) => {
                            command.args(extra);
                        }
                        None => {
                            return LaunchEnd::Failed {
                                app_id: id,
                                game: Some(info),
                                session: Some(session),
                                message: "The launch options have an unbalanced quote.".to_string(),
                            }
                        }
                    }
                }
            }
            match command.spawn() {
                Ok(child) => LaunchEnd::Started {
                    session,
                    game: info,
                    child,
                },
                Err(error) => LaunchEnd::Failed {
                    app_id: id,
                    game: Some(info),
                    session: Some(session),
                    message: format!("Could not start the game: {error}"),
                },
            }
        });
        self.launching = Some((id, game_session, future));
    }

    async fn on_launch_end(&mut self, end: LaunchEnd) {
        self.launching = None;
        match end {
            LaunchEnd::Started {
                session: steam_session,
                game,
                child,
            } => {
                self.session = Some(steam_session);
                self.launch_retry = None;
                let id = game.app_id;
                let pid = child.id();
                if let Some(entry) = self.game_mut(id) {
                    entry.status = InstallStatus::Running;
                    entry.last_played = "Today".to_string();
                    entry.last_played_unix = library::unix_now();
                    if entry.playtime == "—" {
                        entry.playtime = "0 min".to_string();
                    }
                }
                self.running = Some(RunningGame { session: game, child });
                self.emit_library().await;
                self.emit(Event::Launched { app_id: id }).await;
                // Let Steam and friends see which game is being played.
                self.queue_presence(Some(achievements::PlayingGame {
                    game_id: id.0 as u64,
                    name: self.game_name(id),
                    process_id: Some(pid),
                }));
            }
            LaunchEnd::Failed {
                app_id,
                game,
                session,
                message,
            } => {
                if let Some(session) = session {
                    self.session = Some(session);
                }
                if let Some(game) = game {
                    self.restore_installed(game);
                }
                self.emit_library().await;
                // Session lost while starting: reconnect and launch once more.
                if self.session.is_none() && self.relogin.is_some() && self.launch_retry != Some(app_id) {
                    self.launch_retry = Some(app_id);
                    self.begin_relogin(AfterRelogin::Launch(app_id));
                    return;
                }
                self.launch_retry = None;
                let message = errors::launch_error(&message);
                self.emit(Event::LaunchFailed { app_id, message }).await;
            }
        }
        self.session_step_done().await;
    }

    async fn on_stop(&mut self, id: AppId) {
        // A launch that is still starting uses the Steam session; let it
        // finish first.
        if self.launching.is_some() {
            return;
        }
        if self.running.as_ref().map(|running| running.session.app_id) != Some(id) {
            return;
        }
        self.stop_running_process();
        self.emit_library().await;
        self.emit(Event::Stopped { app_id: id }).await;
        self.queue_auto_cloud_sync(id);
        self.queue_presence(None);
        self.queue_achievements_refresh(id);
        self.start_refresh();
    }

    /// End the real game process (kill and wait) and put the game back to
    /// Installed. Does not send events.
    fn stop_running_process(&mut self) {
        let Some(mut running) = self.running.take() else {
            return;
        };
        let _ = running.child.kill();
        let _ = running.child.wait();
        self.restore_installed(running.session);
    }

    /// Kill the running game process without restoring any game state
    /// (used when the library is cleared on sign-out or a new sign-in).
    fn kill_running(&mut self) {
        if let Some(mut running) = self.running.take() {
            let _ = running.child.kill();
            let _ = running.child.wait();
        }
    }

    fn restore_installed(&mut self, session: GameSession) {
        if let Some(game) = self.game_mut(session.app_id) {
            let installed_unix = library::install_time(&session.install_dir);
            game.status = InstallStatus::Installed {
                install_dir: session.install_dir,
                size_on_disk_bytes: session.size_bytes,
            };
            game.installed_unix = installed_unix;
            game.last_played = "Today".to_string();
            game.last_played_unix = library::unix_now();
            if game.playtime == "—" {
                game.playtime = "0 min".to_string();
            }
        }
    }

    async fn on_set_install_dir(&mut self, dir: String) {
        let dir = dir.trim().to_string();
        if dir.is_empty() {
            return;
        }
        self.install_dir = dir.clone();
        // The manifests in the new folder and in the official Steam client
        // libraries are the truth for installed games.
        let found = installed::scan_all(Path::new(&dir));
        for game in &mut self.games {
            if matches!(game.status, InstallStatus::Installed { .. } | InstallStatus::NotInstalled) {
                match found.get(&game.app_id.0) {
                    Some(on_disk) => {
                        game.status = InstallStatus::Installed {
                            install_dir: on_disk.install_dir.clone(),
                            size_on_disk_bytes: on_disk.size_bytes,
                        };
                        game.installed_unix = library::install_time(&on_disk.install_dir);
                        game.size_label = size_label(on_disk.size_bytes);
                        game.size_mb = bytes_as_mb(on_disk.size_bytes);
                    }
                    None => {
                        game.status = InstallStatus::NotInstalled;
                        game.installed_unix = 0;
                        game.size_label = "—".to_string();
                        game.size_mb = 0.0;
                    }
                }
            }
        }
        self.updates.clear();
        self.emit_library().await;
        self.emit(Event::InstallDirChanged).await;
        self.request_update_check().await;
    }

    // -- timers -------------------------------------------------------------

    /// The next moment the actor has to wake up for, if any: checking
    /// whether the running game process is still alive, keeping the Steam
    /// session alive, or retrying a silent re-login. When there is nothing to
    /// do the actor sleeps until the next command or event.
    fn next_deadline(&self) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut consider = |deadline: Instant| {
            next = Some(next.map_or(deadline, |current| current.min(deadline)));
        };
        if self.account.is_some() && self.running.is_some() {
            consider(Instant::now() + RUNNING_POLL);
        }
        if self.session.is_some() && self.refresh_task.is_none() {
            consider(self.last_session_ping + SESSION_PING_INTERVAL);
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
        next
    }

    async fn on_timer(&mut self, _now: Instant) {
        // The speed schedule follows the clock while a download runs.
        self.apply_speed_limit();
        self.tick_running().await;
        // Retry a silent re-login that could not reach Steam yet.
        if self.after_relogin.is_some()
            && self.session.is_none()
            && self.login.is_none()
            && self.await_code.is_none()
            && self.connecting.is_none()
        {
            if let Some(connection) = self.connection.take() {
                self.start_silent_relogin(connection);
            } else {
                self.connection_state = ConnectionState::Connecting;
                self.connecting = Some(Box::pin(connect::connect()));
            }
        }
        // Keep the CM connection alive while the app sits idle.
        if self.session.is_some()
            && self.refresh_task.is_none()
            && Instant::now().saturating_duration_since(self.last_session_ping) >= SESSION_PING_INTERVAL
        {
            self.last_session_ping = Instant::now();
            self.start_refresh();
        }
        // Friends and chat: poll for pushes, unread counts and our status.
        if self.session.is_some()
            && !self.session_held()
            && Instant::now().saturating_duration_since(self.last_social_poll) >= SOCIAL_POLL_INTERVAL
        {
            self.start_social_poll();
        }
    }

    /// The game closed by itself: put it back to Installed and tell the UI.
    async fn tick_running(&mut self) {
        let Some(running) = self.running.as_mut() else {
            return;
        };
        match running.child.try_wait() {
            Ok(Some(_)) | Err(_) => {}
            Ok(None) => return,
        }
        let Some(running) = self.running.take() else {
            return;
        };
        let id = running.session.app_id;
        self.restore_installed(running.session);
        self.emit_library().await;
        self.emit(Event::Stopped { app_id: id }).await;
        self.queue_auto_cloud_sync(id);
        self.queue_presence(None);
        self.queue_achievements_refresh(id);
        self.start_refresh();
    }

    // -- helpers ------------------------------------------------------------

    fn game(&self, id: AppId) -> Option<&Game> {
        self.games.iter().find(|game| game.app_id == id)
    }

    fn game_mut(&mut self, id: AppId) -> Option<&mut Game> {
        self.games.iter_mut().find(|game| game.app_id == id)
    }
}

// -- background jobs --------------------------------------------------------

/// One social poll: set our status, fetch chat sessions and (when the
/// friends list just changed) ask for fresh presence. Pushes that arrive in
/// the meantime are handed back to the actor.
async fn run_social_poll(
    mut session: LoggedOnSession,
    name: String,
    want_status: bool,
    want_persona: bool,
    friend_ids: Vec<u64>,
) -> SocialEnd {
    let mut result: Result<Vec<ActiveSession>, SessionError> = Ok(Vec::new());
    let mut status_sent = false;
    let mut persona_sent = false;
    if want_status {
        match friends::set_online(&mut session, &name).await {
            Ok(()) => status_sent = true,
            Err(error) => result = Err(error),
        }
    }
    if result.is_ok() {
        match friends::fetch_active_sessions(&mut session).await {
            Ok(sessions) => result = Ok(sessions),
            Err(error) => result = Err(error),
        }
    }
    if result.is_ok() && want_persona {
        match friends::request_friend_data(&mut session, &friend_ids).await {
            Ok(()) => persona_sent = true,
            Err(error) => result = Err(error),
        }
    }
    let dead = matches!(&result, Err(error) if library::session_dead(error));
    let pushes = session.take_unsolicited();
    SocialEnd {
        session: if dead { None } else { Some(session) },
        result,
        pushes,
        want_status,
        want_persona,
        status_sent,
        persona_sent,
    }
}

/// The outcome for a job that failed at the Steam call itself.
fn chat_failed(job: &ChatJob, message: String) -> ChatOutcome {
    match job {
        ChatJob::Open(friend_id) | ChatJob::Send(friend_id, _) | ChatJob::Profile(friend_id) => {
            ChatOutcome::Failed { friend_id: *friend_id, message }
        }
        ChatJob::Block { friend_id, unblock } => ChatOutcome::Blocked {
            friend_id: *friend_id,
            blocked: !*unblock,
            failed: Some(message),
        },
        ChatJob::GroupList => ChatOutcome::GroupFailed { group_id: None, message },
        ChatJob::GroupCreate { .. } => ChatOutcome::GroupFailed { group_id: None, message },
        ChatJob::GroupOpen(group_id) => ChatOutcome::GroupFailed { group_id: Some(*group_id), message },
        ChatJob::GroupSend { group_id, .. } => ChatOutcome::GroupFailed { group_id: Some(*group_id), message },
        ChatJob::GroupInvite { group_id, .. } => ChatOutcome::GroupInvited {
            group_id: *group_id,
            failed: Some(message),
        },
        ChatJob::GroupLeave(group_id) => ChatOutcome::GroupLeft { group_id: *group_id, failed: Some(message) },
    }
}

/// One chat job: a friend conversation, profile, block, or group chat.
async fn run_chat_job(mut session: LoggedOnSession, my_id: u64, job: ChatJob) -> ChatEnd {
    let mut dead = false;
    let outcome = match &job {
        ChatJob::Open(friend_id) => match friends::load_recent_messages(&mut session, my_id, *friend_id).await {
            Ok(messages) => ChatOutcome::Opened { friend_id: *friend_id, messages },
            Err(error) => {
                dead = library::session_dead(&error);
                chat_failed(&job, chat_error(&error))
            }
        },
        ChatJob::Send(friend_id, text) => match friends::send_message(&mut session, *friend_id, text).await {
            Ok(message) => ChatOutcome::Sent { friend_id: *friend_id, message },
            Err(error) => {
                dead = library::session_dead(&error);
                chat_failed(&job, chat_error(&error))
            }
        },
        ChatJob::Profile(friend_id) => {
            let (profile, profile_dead) = profile::fetch_profile(&mut session, *friend_id).await;
            dead = profile_dead;
            ChatOutcome::Profile(Box::new(profile))
        }
        ChatJob::Block { friend_id, unblock } => match friends::ignore_friend(&mut session, *friend_id, *unblock).await {
            Ok(()) => ChatOutcome::Blocked { friend_id: *friend_id, blocked: !*unblock, failed: None },
            Err(error) => {
                dead = library::session_dead(&error);
                chat_failed(&job, chat_error(&error))
            }
        },
        ChatJob::GroupList => match chatroom::fetch_my_groups(&mut session).await {
            Ok(groups) => ChatOutcome::Groups(groups),
            Err(error) => {
                dead = library::session_dead(&error);
                chat_failed(&job, chat_error(&error))
            }
        },
        ChatJob::GroupCreate { name, friends } => match chatroom::create_group(&mut session, name, friends).await {
            Ok(group) => ChatOutcome::GroupOpened(Box::new(group)),
            Err(error) => {
                dead = library::session_dead(&error);
                chat_failed(&job, chat_error(&error))
            }
        },
        ChatJob::GroupOpen(group_id) => match chatroom::open_group(&mut session, my_id, *group_id).await {
            Ok(group) => ChatOutcome::GroupOpened(Box::new(group)),
            Err(error) => {
                dead = library::session_dead(&error);
                chat_failed(&job, chat_error(&error))
            }
        },
        ChatJob::GroupSend { group_id, chat_id, text } => {
            let chat = if *chat_id != 0 { *chat_id } else { *group_id };
            match chatroom::send_group_message(&mut session, my_id, *group_id, chat, text).await {
                Ok(message) => ChatOutcome::GroupSent { group_id: *group_id, message },
                Err(error) => {
                    dead = library::session_dead(&error);
                    chat_failed(&job, chat_error(&error))
                }
            }
        }
        ChatJob::GroupInvite { group_id, friend_id } => {
            match chatroom::invite_friend(&mut session, *group_id, *friend_id).await {
                Ok(()) => ChatOutcome::GroupInvited { group_id: *group_id, failed: None },
                Err(error) => {
                    dead = library::session_dead(&error);
                    chat_failed(&job, chat_error(&error))
                }
            }
        }
        ChatJob::GroupLeave(group_id) => match chatroom::leave_group(&mut session, *group_id).await {
            Ok(()) => ChatOutcome::GroupLeft { group_id: *group_id, failed: None },
            Err(error) => {
                dead = library::session_dead(&error);
                chat_failed(&job, chat_error(&error))
            }
        },
    };
    let pushes = session.take_unsolicited();
    ChatEnd {
        session: if dead { None } else { Some(session) },
        outcome,
        pushes,
        dead,
    }
}

fn chat_error(error: &SessionError) -> String {
    match error {
        SessionError::ServiceMethodFailed { eresult, .. } => match eresult {
            15 | 21 => "Steam blocked this message. The friend may only accept messages from friends.".to_string(),
            _ => format!("Steam could not handle this chat message (error {eresult})."),
        },
        _ => "Lost the connection to Steam. Check your internet.".to_string(),
    }
}

/// One cloud job: inspect a game's cloud saves, or sync them.
async fn run_cloud_job(
    mut session: LoggedOnSession,
    steam_id: u64,
    app_id: AppId,
    name: String,
    install_dir: Option<std::path::PathBuf>,
    job: CloudJob,
) -> CloudEnd {
    let http = reqwest::Client::new();
    let outcome = match job {
        CloudJob::Inspect(_) => {
            cloud::inspect(&mut session, &http, steam_id, app_id, &name, install_dir.as_deref()).await
        }
        CloudJob::Sync(_, choice) => {
            cloud::sync(&mut session, &http, steam_id, app_id, &name, install_dir.as_deref(), choice).await
        }
        CloudJob::AutoSync(_) => {
            cloud::sync(&mut session, &http, steam_id, app_id, &name, install_dir.as_deref(), ConflictChoice::KeepNewest).await
        }
        CloudJob::File { name: file_name, action, .. } => {
            cloud::sync_file(&mut session, &http, steam_id, app_id, &name, install_dir.as_deref(), &file_name, action).await
        }
    };
    let dead = outcome.dead;
    let pushes = session.take_unsolicited();
    CloudEnd {
        session: if dead { None } else { Some(session) },
        outcome,
        pushes,
        dead,
    }
}

/// One achievement job: read a game's achievements, or save one change.
async fn run_ach_job(mut session: LoggedOnSession, steam_id: u64, job: AchJob) -> AchEnd {
    match job {
        AchJob::Load(app_id) => {
            let result = achievements::fetch(&mut session, steam_id, app_id).await;
            let dead = matches!(&result, Err(error) if library::session_dead(error));
            let pushes = session.take_unsolicited();
            AchEnd {
                session: if dead { None } else { Some(session) },
                outcome: AchOutcome::Loaded { app_id, result },
                pushes,
                dead,
            }
        }
        AchJob::Set { app_id, internal_name, unlocked, running } => {
            let result = achievements::set_unlocked(
                &mut session,
                steam_id,
                app_id,
                &internal_name,
                unlocked,
                running.as_ref(),
            )
            .await;
            let dead = matches!(&result, Err(error) if error.dead());
            let pushes = session.take_unsolicited();
            let outcome = match result {
                Ok(unlock_time) => AchOutcome::Saved { app_id, internal_name, unlocked, unlock_time },
                Err(error) => AchOutcome::SaveFailed { app_id, internal_name, unlocked, message: error.message() },
            };
            AchEnd {
                session: if dead { None } else { Some(session) },
                outcome,
                pushes,
                dead,
            }
        }
        AchJob::Presence { game } => {
            let result = achievements::send_presence(&mut session, game.as_ref()).await;
            let dead = matches!(&result, Err(error) if library::session_dead(error));
            let pushes = session.take_unsolicited();
            AchEnd {
                session: if dead { None } else { Some(session) },
                outcome: AchOutcome::Presence,
                pushes,
                dead,
            }
        }
    }
}
