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

mod art;
mod connect;
mod details;
mod disk;
mod install;
mod installed;
mod library;
mod login;
mod messages;
mod model;
mod paths;
mod session_store;

pub use messages::*;
pub use model::*;
pub use paths::default_install_dir;

use std::collections::HashMap;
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
use steam_session::LoggedOnSession;
use tokio::sync::mpsc;
use tokio::time::Instant as TokioInstant;

use crate::details::GameDetails;
use crate::install::{DownloadProgress, PrepareEnd};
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

/// Friendly text shown when Steam cannot be reached.
pub const OFFLINE_MESSAGE: &str = "No connection to Steam. Check your internet and try again.";

type ConnectFuture = Pin<Box<dyn Future<Output = Option<CmConnection>> + Send>>;
type InstallFuture = Pin<Box<dyn Future<Output = InstallEnd> + Send>>;
type ArtFuture = Pin<Box<dyn Future<Output = ()> + Send>>;
type LaunchFuture = Pin<Box<dyn Future<Output = LaunchEnd> + Send>>;
type DetailsFuture = Pin<Box<dyn Future<Output = ()> + Send>>;
type RefreshFuture = Pin<Box<dyn Future<Output = RefreshEnd> + Send>>;

/// One artwork update from the background art download.
type ArtMsg = (AppId, String, String);

/// One store-details update from the background details download.
type DetailsMsg = (AppId, Option<GameDetails>);

/// The end of a library refresh from Steam.
struct RefreshEnd {
    session: LoggedOnSession,
    owned: Option<Vec<OwnedGame>>,
    /// True when the CM connection was closed and must be opened again.
    dead: bool,
}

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
    /// A sign-in that arrived while the connection attempt was still running.
    pending_login: Option<(String, String, bool)>,
    /// The running sign-in flow, if any.
    login: Option<LoginFuture>,
    /// Steam asked for a typed code for this sign-in.
    await_code: Option<AwaitCode>,
    account: Option<Account>,
    games: Vec<Game>,
    completed: Vec<CompletedItem>,
    install_dir: String,
    speed_limit: SpeedLimit,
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
}

impl Actor {
    fn new(events: mpsc::Sender<Event>) -> Self {
        let (progress_tx, progress_rx) = mpsc::unbounded_channel();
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
            pending_login: None,
            login: None,
            await_code: None,
            account: None,
            games: Vec::new(),
            completed: Vec::new(),
            install_dir: default_install_dir(),
            speed_limit: SpeedLimit::Unlimited,
            speed_limit_bytes: Arc::new(AtomicU64::new(0)),
            progress_tx,
            progress_rx,
            rate: None,
            last_progress_emit: Instant::now(),
            install_run: None,
            pause_after_prepare: None,
            cancel_after_prepare: None,
            art_task: None,
            art_rx: None,
            details_task: None,
            details_rx: None,
            details_requested: Vec::new(),
            refresh_task: None,
            launching: None,
            running: None,
            silent_relogin: false,
            after_relogin: None,
            install_retry: None,
            launch_retry: None,
            pending_install: None,
            pending_launch: None,
            last_session_ping: Instant::now(),
        }
    }

    // `&mut self` (not `&self`): the actor stays `Send` as long as no shared
    // reference to it is held across an await point.
    async fn emit(&mut self, event: Event) {
        let _ = self.events.send(event).await;
    }

    async fn emit_library(&mut self) {
        let space = disk::space_for(&self.install_dir);
        self.emit(Event::Library(LibrarySnapshot {
            games: self.games.clone(),
            completed: self.completed.clone(),
            install_dir: self.install_dir.clone(),
            disk_free_bytes: space.as_ref().map(|s| s.free_bytes).unwrap_or(0),
            disk_total_bytes: space.as_ref().map(|s| s.total_bytes).unwrap_or(0),
            disk_used_bytes: space.as_ref().map(|s| s.used_bytes).unwrap_or(0),
            disk_label: space.map(|s| s.label).unwrap_or_default(),
        }))
        .await;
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
                }
            }
        }
    }

    // -- commands -----------------------------------------------------------

    async fn on_command(&mut self, command: Command) {
        match command {
            Command::Login { account, password, remember } => self.on_login(account, password, remember).await,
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
                self.speed_limit_bytes.store(limit.bytes_per_sec().unwrap_or(0), Ordering::Relaxed);
            }
            Command::SetInstallDir(dir) => self.on_set_install_dir(dir).await,
        }
    }

    // -- sign-in (steam-auth + steam-session) -------------------------------

    async fn on_login(&mut self, account: String, password: String, remember: bool) {
        // Already signed in, or a sign-in is still running: nothing to do.
        if self.session.is_some() || self.login.is_some() || self.await_code.is_some() {
            return;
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
        self.login = Some(login::begin_login(connection, account, password, self.events.clone()));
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
                    let _ = self.merge_playtime(&owned);
                    let after = self.after_relogin.take();
                    self.emit_library().await;
                    match after {
                        Some(AfterRelogin::Install(id)) => {
                            let wanted = matches!(
                                self.game(id).map(|game| &game.status),
                                Some(InstallStatus::Installing { .. }) | Some(InstallStatus::Paused { .. })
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
                        if matches!(self.game(id).map(|game| &game.status), Some(InstallStatus::Installing { .. })) {
                            Box::pin(self.start_install(id)).await;
                        }
                    }
                    if let Some(id) = self.pending_launch.take() {
                        if matches!(self.game(id).map(|game| &game.status), Some(InstallStatus::Installed { .. })) {
                            self.on_launch(id).await;
                        }
                    }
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
                self.emit_library().await;
                self.emit(Event::LoggedIn { account, remember }).await;
                self.start_art_job();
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
                self.emit(Event::LoginFailed { kind, message }).await;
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
            let http = art::client();
            for app_id in missing {
                if let Some((cover, hero)) = art::fetch_art(&http, &cache, app_id).await {
                    if tx.send((app_id, cover, hero)).is_err() {
                        break;
                    }
                }
            }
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
                },
                Err(error) => RefreshEnd {
                    session,
                    owned: None,
                    dead: library::session_dead(&error),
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
                if game.playtime != playtime || game.last_played != last_played {
                    game.playtime = playtime;
                    game.last_played = last_played;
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
            return;
        }
        self.session = Some(end.session);
        self.last_session_ping = Instant::now();
        let changed = match end.owned.as_deref() {
            Some(owned) => self.merge_playtime(owned),
            None => false,
        };
        // A command that arrived while the refresh held the session.
        if let Some(id) = self.pending_install.take() {
            if matches!(self.game(id).map(|game| &game.status), Some(InstallStatus::Installing { .. })) {
                self.start_install(id).await;
            }
        }
        if let Some(id) = self.pending_launch.take() {
            if matches!(self.game(id).map(|game| &game.status), Some(InstallStatus::Installed { .. })) {
                self.on_launch(id).await;
            }
        }
        if changed {
            self.emit_library().await;
        }
    }

    async fn on_sign_out(&mut self) {
        self.pending_login = None;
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
        if game.status.is_installed_or_better() || game.status.is_downloading() || game.status == InstallStatus::Queued {
            return;
        }
        let has_active = self.games.iter().any(|game| game.status.is_downloading());
        if has_active {
            if let Some(game) = self.game_mut(id) {
                game.status = InstallStatus::Queued;
            }
            self.emit_library().await;
            self.emit(Event::Queued { app_id: id }).await;
        } else if self.start_install(id).await {
            self.emit(Event::DownloadStarted { app_id: id }).await;
        }
    }

    /// Start (or resume) the install of a game: ask Steam for the plan in
    /// the background. Returns false when it could not start at all.
    async fn start_install(&mut self, id: AppId) -> bool {
        let Some(name) = self.game(id).map(|game| game.name.clone()) else {
            return false;
        };
        let fresh = !matches!(self.game(id).map(|game| &game.status), Some(InstallStatus::Installing { .. }));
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
            if self.refresh_task.is_some() && self.account.is_some() {
                // A background refresh holds the session for a moment:
                // start the install as soon as it comes back.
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
        self.emit_library().await;

        let base_dir = PathBuf::from(&self.install_dir);
        let steam_id = self.account.as_ref().map(|account| account.steam_id).unwrap_or(0);
        let prepare = install::prepare(session, id, name, base_dir, steam_id);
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
                            if let InstallStatus::Installing { progress } = &mut game.status {
                                // Keep bytes_done so a resumed download continues
                                // from the shown percentage instead of 0%.
                                progress.bytes_total = total_bytes;
                                progress.bytes_per_sec = 0;
                            }
                        }
                        if self.cancel_after_prepare == Some(app_id) {
                            self.cancel_after_prepare = None;
                            self.pause_after_prepare = None;
                            self.remove_partial(app_id, Some(&game_dir)).await;
                            return;
                        }
                        self.emit_library().await;
                        if self.pause_after_prepare == Some(app_id) {
                            self.pause_after_prepare = None;
                            if let Some(game) = self.game_mut(app_id) {
                                if let InstallStatus::Installing { progress } = &game.status {
                                    game.status = InstallStatus::Paused {
                                        progress: progress.clone(),
                                    };
                                }
                            }
                            self.emit_library().await;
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
                            let base = PathBuf::from(&self.install_dir);
                            let game_dir = self.game(app_id).map(|game| base.join(installed::game_dir_name(&game.name, app_id.0)));
                            self.remove_partial(app_id, game_dir.as_deref()).await;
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
                        self.fail_install(app_id, message).await;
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
                        self.fail_install(app_id, message).await;
                    }
                }
            }
        }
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
            if let InstallStatus::Installing { progress: shown } = &mut game.status {
                shown.bytes_total = progress.total.max(bytes);
                shown.bytes_done = bytes;
                shown.bytes_per_sec = rate.max(0.0) as u64;
            }
        }
        if now.saturating_duration_since(self.last_progress_emit) >= Duration::from_millis(120) {
            self.last_progress_emit = now;
            self.emit_library().await;
        }
    }

    async fn finish_install(&mut self, app_id: AppId, install_dir: PathBuf, size_bytes: u64) {
        self.rate = None;
        let label = size_label(size_bytes);
        let mut completed = None;
        if let Some(game) = self.game_mut(app_id) {
            game.status = InstallStatus::Installed {
                install_dir,
                size_on_disk_bytes: size_bytes,
            };
            game.size_mb = bytes_as_mb(size_bytes);
            game.size_label = label.clone();
            game.last_played = "Today".to_string();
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
        self.promote_next().await;
    }

    async fn fail_install(&mut self, app_id: AppId, message: String) {
        self.rate = None;
        if let Some(game) = self.game_mut(app_id) {
            game.status = InstallStatus::Failed { message: message.clone() };
        }
        self.emit_library().await;
        self.emit(Event::DownloadFailed { app_id, message }).await;
        self.promote_next().await;
    }

    /// Start the first queued game when nothing is downloading.
    async fn promote_next(&mut self) {
        if self.install_run.is_some() || self.games.iter().any(|game| game.status.is_downloading()) {
            return;
        }
        let Some(id) = self.games.iter().find(|game| game.status == InstallStatus::Queued).map(|game| game.app_id) else {
            return;
        };
        if Box::pin(self.start_install(id)).await {
            self.emit(Event::DownloadStarted { app_id: id }).await;
        }
    }

    async fn on_pause_toggle(&mut self, id: AppId) {
        let Some(game) = self.game(id) else {
            return;
        };
        match &game.status {
            InstallStatus::Installing { .. } => {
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
                if let Some(game) = self.game_mut(id) {
                    if let InstallStatus::Installing { progress } = &game.status {
                        game.status = InstallStatus::Paused {
                            progress: progress.clone(),
                        };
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
                if let Some(game) = self.game_mut(id) {
                    game.status = InstallStatus::Installing { progress };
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
            .filter(|game| matches!(game.status, InstallStatus::Installing { .. }))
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
        match &game.status {
            InstallStatus::Queued => {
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
        if self.running.as_ref().map(|running| running.session.app_id) == Some(id) {
            self.stop_running_process();
        }
        let _ = installed::remove_install(&base, id.0, dir.as_deref());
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
        let Some(mut session) = self.session.take() else {
            if self.refresh_task.is_some() && self.account.is_some() {
                // A background refresh holds the session for a moment:
                // launch as soon as it comes back.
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
                if let Some(entry) = self.game_mut(id) {
                    entry.status = InstallStatus::Running;
                    entry.last_played = "Today".to_string();
                    if entry.playtime == "—" {
                        entry.playtime = "0 min".to_string();
                    }
                }
                self.running = Some(RunningGame { session: game, child });
                self.emit_library().await;
                self.emit(Event::Launched { app_id: id }).await;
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
                self.emit(Event::LaunchFailed { app_id, message }).await;
            }
        }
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
            game.status = InstallStatus::Installed {
                install_dir: session.install_dir,
                size_on_disk_bytes: session.size_bytes,
            };
            game.last_played = "Today".to_string();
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
                        game.size_label = size_label(on_disk.size_bytes);
                        game.size_mb = bytes_as_mb(on_disk.size_bytes);
                    }
                    None => {
                        game.status = InstallStatus::NotInstalled;
                        game.size_label = "—".to_string();
                        game.size_mb = 0.0;
                    }
                }
            }
        }
        self.emit_library().await;
        self.emit(Event::InstallDirChanged).await;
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
