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
//! * installing, downloading, launching and stopping are still simulated on
//!   the demo library from [`demo`] until the next blocks use real licenses,
//!   `steam-install` and `steam-launch`.
//!
//! The commands, the events and the UI stay the same while the placeholder
//! parts get their real code.

mod connect;
mod demo;
mod login;
mod messages;
mod model;

pub use demo::default_install_dir;
pub use messages::*;
pub use model::*;

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::time::{Duration, Instant};

use steam_auth::{AuthSession, GuardKind as AuthGuardKind};
use steam_cm::CmConnection;
use steam_session::LoggedOnSession;
use tokio::sync::mpsc;
use tokio::time::Instant as TokioInstant;

use crate::login::{LoginEnd, LoginFuture, Relogin};

/// How often an active download updates its progress.
const TICK: Duration = Duration::from_millis(50);

/// How long a launch shows "Starten…" before the game counts as running.
const LAUNCH_DELAY: Duration = Duration::from_millis(900);

/// Friendly text shown when Steam cannot be reached.
pub const OFFLINE_MESSAGE: &str = "Geen verbinding met Steam. Controleer je internet en probeer het opnieuw.";

type ConnectFuture = Pin<Box<dyn Future<Output = Option<CmConnection>> + Send>>;

/// One wake-up of the actor loop: a command, a timer, the connection attempt
/// finishing, or the sign-in flow finishing.
enum Step {
    Command(Option<Command>),
    Timer(Instant),
    Connected(Option<CmConnection>),
    Login(LoginEnd),
}

/// A sign-in that is waiting for the user to type a Steam Guard code. The
/// connection stays with the session until the code (or a cancel) arrives.
struct AwaitCode {
    connection: CmConnection,
    auth: AuthSession,
    code_kind: AuthGuardKind,
    account: String,
}

/// Starts the backend actor. It runs until the UI drops the command channel.
pub async fn run(mut commands: mpsc::Receiver<Command>, events: mpsc::Sender<Event>) {
    let mut actor = Actor::new(events);
    actor.emit(Event::Connection(ConnectionState::Connecting)).await;
    actor.emit_library().await;
    actor.start_connect();

    loop {
        let next = actor.next_deadline();
        // Poll the connection attempt, the sign-in flow, the timer and the
        // command channel together. The borrows of the actor end when the
        // step is produced, so the handlers can use the actor again.
        let step = {
            let connect = &mut actor.connecting;
            let sign_in = &mut actor.login;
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
                let timer = async {
                    match next {
                        Some(deadline) => tokio::time::sleep_until(TokioInstant::from_std(deadline)).await,
                        None => std::future::pending::<()>().await,
                    }
                };
                tokio::select! {
                    result = connection => Step::Connected(result),
                    result = login => Step::Login(result),
                    _ = timer => Step::Timer(Instant::now()),
                    command = commands.recv() => Step::Command(command),
                }
            }
            .await
        };
        match step {
            Step::Connected(connection) => actor.on_connected(connection).await,
            Step::Login(end) => actor.on_login_end(end).await,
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
    /// The refresh token of the signed-on account, kept in memory only for
    /// as long as the app runs (used to reconnect from the next block on).
    relogin: Option<Relogin>,
    /// A sign-in that arrived while the connection attempt was still running.
    pending_login: Option<(String, String)>,
    /// The running sign-in flow, if any.
    login: Option<LoginFuture>,
    /// Steam asked for a typed code for this sign-in.
    await_code: Option<AwaitCode>,
    account: Option<Account>,
    games: Vec<Game>,
    completed: Vec<CompletedItem>,
    install_dir: String,
    speed_limit: SpeedLimit,
    launching: Option<(AppId, Instant)>,
    last_tick: Instant,
}

impl Actor {
    fn new(events: mpsc::Sender<Event>) -> Self {
        let now = Instant::now();
        Self {
            events,
            connection_state: ConnectionState::Connecting,
            connecting: None,
            connection: None,
            session: None,
            relogin: None,
            pending_login: None,
            login: None,
            await_code: None,
            account: None,
            games: demo::initial_games(),
            completed: Vec::new(),
            install_dir: default_install_dir(),
            speed_limit: SpeedLimit::Unlimited,
            launching: None,
            last_tick: now,
        }
    }

    // `&mut self` (not `&self`): the actor stays `Send` as long as no shared
    // reference to it is held across an await point.
    async fn emit(&mut self, event: Event) {
        let _ = self.events.send(event).await;
    }

    async fn emit_library(&mut self) {
        self.emit(Event::Library(LibrarySnapshot {
            games: self.games.clone(),
            completed: self.completed.clone(),
            install_dir: self.install_dir.clone(),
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
                if let Some((account, password)) = self.pending_login.take() {
                    self.begin_login(account, password);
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
            Command::Login { account, password } => self.on_login(account, password).await,
            Command::SubmitGuard { code } => self.on_submit_guard(code).await,
            Command::CancelLogin => self.on_cancel_login().await,
            Command::SignOut => self.on_sign_out().await,
            Command::Install { app_id } => self.on_install(app_id).await,
            Command::PauseToggle { app_id } => {
                if self.toggle_pause(app_id) {
                    self.last_tick = Instant::now();
                    self.emit_library().await;
                }
            }
            Command::PauseAllToggle => {
                if self.toggle_pause_all() {
                    self.last_tick = Instant::now();
                    self.emit_library().await;
                }
            }
            Command::CancelDownload { app_id } => self.on_cancel_download(app_id).await,
            Command::Uninstall { app_id } => self.on_uninstall(app_id).await,
            Command::Launch { app_id } => self.on_launch(app_id).await,
            Command::Stop { app_id } => self.on_stop(app_id).await,
            Command::SetSpeedLimit(limit) => self.speed_limit = limit,
            Command::SetInstallDir(dir) => self.on_set_install_dir(dir).await,
        }
    }

    // -- sign-in (steam-auth + steam-session) -------------------------------

    async fn on_login(&mut self, account: String, password: String) {
        // Already signed in, or a sign-in is still running: nothing to do.
        if self.session.is_some() || self.login.is_some() || self.await_code.is_some() {
            return;
        }
        match self.connection_state {
            ConnectionState::Online => self.begin_login(account, password),
            ConnectionState::Connecting => {
                // The connection attempt is still running; continue with this
                // sign-in as soon as it finishes.
                self.pending_login = Some((account, password));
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

    fn begin_login(&mut self, account: String, password: String) {
        let Some(connection) = self.connection.take() else {
            // No free connection: connect again and keep this sign-in for
            // when the connection is up.
            self.pending_login = Some((account, password));
            self.start_connect();
            return;
        };
        self.login = Some(login::begin_login(connection, account, password, self.events.clone()));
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
            } => {
                self.session = Some(session);
                self.relogin = Some(relogin);
                self.account = Some(account.clone());
                self.emit(Event::LoggedIn { account }).await;
            }
            LoginEnd::Failed {
                connection,
                kind,
                message,
            } => {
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

    async fn on_sign_out(&mut self) {
        self.pending_login = None;
        // Dropping a running sign-in closes the connection it used. The
        // session and the refresh token leave memory here; nothing was
        // ever written to disk.
        self.login = None;
        self.await_code = None;
        self.session = None;
        self.relogin = None;
        self.account = None;
        // A launch that was still starting is cancelled again. Running games
        // and downloads keep their state and continue after the next sign-in,
        // the same way the UI-only library kept them before.
        let mut changed = false;
        if self.launching.take().is_some() {
            let launching_ids: Vec<AppId> = self
                .games
                .iter()
                .filter(|g| g.status == InstallStatus::Launching)
                .map(|g| g.app_id)
                .collect();
            for id in launching_ids {
                let status = self.installed_status(id);
                if let Some(game) = self.game_mut(id) {
                    game.status = status;
                    changed = true;
                }
            }
        }
        if changed {
            self.emit_library().await;
        }
        self.emit(Event::SignedOut).await;
        if self.connection.is_none() {
            // The signed-on connection went away with the session. Open a
            // fresh one so the next sign-in is ready.
            self.start_connect();
        }
    }

    // -- library / downloads / launch (placeholder until blocks 3 and 4) ---

    async fn on_install(&mut self, id: AppId) {
        let Some(game) = self.game(id) else {
            return;
        };
        if game.status.is_installed_or_better() || game.status.is_downloading() || game.status == InstallStatus::Queued {
            return;
        }
        let has_active = self.games.iter().any(|g| g.status.is_downloading());
        if has_active {
            if let Some(game) = self.game_mut(id) {
                game.status = InstallStatus::Queued;
            }
            self.emit_library().await;
            self.emit(Event::Queued { app_id: id }).await;
        } else {
            let progress = self.fresh_progress(id);
            if let Some(game) = self.game_mut(id) {
                game.status = InstallStatus::Installing { progress };
            }
            self.last_tick = Instant::now();
            self.emit_library().await;
            self.emit(Event::DownloadStarted { app_id: id }).await;
        }
    }

    async fn on_cancel_download(&mut self, id: AppId) {
        let Some(game) = self.game(id) else {
            return;
        };
        let was_active = game.status.is_downloading();
        if !(was_active || game.status == InstallStatus::Queued) {
            return;
        }
        if let Some(game) = self.game_mut(id) {
            game.status = InstallStatus::NotInstalled;
        }
        if was_active {
            self.promote_next();
            self.last_tick = Instant::now();
        }
        self.emit_library().await;
        self.emit(Event::DownloadCancelled { app_id: id, was_active }).await;
    }

    async fn on_uninstall(&mut self, id: AppId) {
        let Some(game) = self.game(id) else {
            return;
        };
        if !game.status.is_installed_or_better() {
            return;
        }
        if self.launching.map(|(launching, _)| launching) == Some(id) {
            self.launching = None;
        }
        if let Some(game) = self.game_mut(id) {
            game.status = InstallStatus::NotInstalled;
        }
        self.emit_library().await;
        self.emit(Event::Uninstalled { app_id: id }).await;
    }

    async fn on_launch(&mut self, id: AppId) {
        if self.launching.is_some() {
            return;
        }
        let Some(game) = self.game(id) else {
            return;
        };
        if !matches!(game.status, InstallStatus::Installed { .. }) {
            return;
        }
        if let Some(game) = self.game_mut(id) {
            game.status = InstallStatus::Launching;
        }
        self.launching = Some((id, Instant::now() + LAUNCH_DELAY));
        self.emit_library().await;
    }

    async fn on_stop(&mut self, id: AppId) {
        let launch_pending = self.launching.map(|(launching, _)| launching) == Some(id);
        let is_running = self.game(id).map(|g| g.status == InstallStatus::Running).unwrap_or(false);
        if !launch_pending && !is_running {
            return;
        }
        if launch_pending {
            self.launching = None;
        }
        let status = self.installed_status(id);
        if let Some(game) = self.game_mut(id) {
            game.status = status;
        }
        self.emit_library().await;
        self.emit(Event::Stopped { app_id: id }).await;
    }

    async fn on_set_install_dir(&mut self, dir: String) {
        let dir = dir.trim().to_string();
        if dir.is_empty() {
            return;
        }
        self.install_dir = dir.clone();
        let path = PathBuf::from(&dir);
        for game in &mut self.games {
            if let InstallStatus::Installed { install_dir, .. } = &mut game.status {
                *install_dir = path.clone();
            }
        }
        self.emit_library().await;
        self.emit(Event::InstallDirChanged).await;
    }

    // -- timers -------------------------------------------------------------

    /// The next moment the actor has to wake up for, if any: a download
    /// tick or a launch finishing. When there is nothing to do the actor
    /// sleeps until the next command arrives.
    fn next_deadline(&self) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut consider = |at: Instant| {
            next = Some(match next {
                Some(current) => current.min(at),
                None => at,
            });
        };
        // Downloads and launches only move while signed in, exactly like
        // the UI-only library did (an idle sign-in screen starts no work).
        if self.account.is_some() {
            if self.games.iter().any(|g| matches!(g.status, InstallStatus::Installing { .. })) {
                consider(self.last_tick + TICK);
            }
            if let Some((_, at)) = self.launching {
                consider(at);
            }
        }
        next
    }

    async fn on_timer(&mut self, now: Instant) {
        self.tick_games(now).await;
        self.tick_launch(now).await;
    }

    async fn tick_games(&mut self, now: Instant) {
        if self.account.is_none() {
            return;
        }
        let installing = self.games.iter().any(|g| matches!(g.status, InstallStatus::Installing { .. }));
        if !installing {
            return;
        }
        let dt = now.saturating_duration_since(self.last_tick).as_secs_f32().min(0.15);
        self.last_tick = now;

        let factor = self.speed_limit.factor();
        let mut finished: Option<AppId> = None;
        for game in &mut self.games {
            let speed = mb_to_bytes(game.speed_base * factor);
            if let InstallStatus::Installing { progress } = &mut game.status {
                progress.bytes_per_sec = speed;
                let add = (speed as f64 * dt as f64) as u64;
                progress.bytes_done = progress.bytes_done.saturating_add(add).min(progress.bytes_total);
                if progress.bytes_done >= progress.bytes_total {
                    progress.bytes_done = progress.bytes_total;
                    finished = Some(game.app_id);
                }
            }
        }
        if let Some(id) = finished {
            self.finish_download(id);
            self.emit_library().await;
            self.emit(Event::DownloadCompleted { app_id: id }).await;
        } else {
            self.emit_library().await;
        }
    }

    async fn tick_launch(&mut self, now: Instant) {
        if self.account.is_none() {
            return;
        }
        let Some((id, at)) = self.launching else {
            return;
        };
        if now < at {
            return;
        }
        self.launching = None;
        // Only one game runs at a time.
        let running: Vec<AppId> = self.games.iter().filter(|g| g.is_playing()).map(|g| g.app_id).collect();
        for running_id in running {
            let status = self.installed_status(running_id);
            if let Some(game) = self.game_mut(running_id) {
                game.status = status;
            }
        }
        if let Some(game) = self.game_mut(id) {
            game.status = InstallStatus::Running;
            game.last_played = "vandaag".into();
            if game.playtime == "—" {
                game.playtime = "0 min".into();
            }
        }
        self.emit_library().await;
        self.emit(Event::Launched { app_id: id }).await;
    }

    // -- library helpers ----------------------------------------------------

    fn game(&self, id: AppId) -> Option<&Game> {
        self.games.iter().find(|g| g.app_id == id)
    }

    fn game_mut(&mut self, id: AppId) -> Option<&mut Game> {
        self.games.iter_mut().find(|g| g.app_id == id)
    }

    fn fresh_progress(&self, id: AppId) -> Progress {
        match self.game(id) {
            Some(game) => Progress {
                bytes_done: 0,
                bytes_total: mb_to_bytes(game.size_mb),
                bytes_per_sec: mb_to_bytes(game.speed_base * self.speed_limit.factor()),
            },
            None => Progress { bytes_done: 1, bytes_total: 1, bytes_per_sec: 0 },
        }
    }

    fn installed_status(&self, id: AppId) -> InstallStatus {
        match self.game(id) {
            Some(game) => InstallStatus::Installed {
                install_dir: PathBuf::from(&self.install_dir),
                size_on_disk_bytes: mb_to_bytes(game.size_mb),
            },
            None => InstallStatus::NotInstalled,
        }
    }

    fn promote_next(&mut self) {
        if self.games.iter().any(|g| g.status.is_downloading()) {
            return;
        }
        let Some(id) = self.games.iter().find(|g| g.status == InstallStatus::Queued).map(|g| g.app_id) else {
            return;
        };
        let progress = self.fresh_progress(id);
        if let Some(game) = self.game_mut(id) {
            game.status = InstallStatus::Installing { progress };
        }
    }

    fn finish_download(&mut self, id: AppId) {
        let status = self.installed_status(id);
        if let Some(game) = self.game_mut(id) {
            if game.playtime == "—" {
                game.playtime = "0 min".into();
            }
            game.last_played = "vandaag".into();
            game.status = status;
            let item = CompletedItem { title: game.name.clone(), size_label: game.size_label.clone() };
            self.completed.insert(0, item);
        }
        self.promote_next();
    }

    fn toggle_pause(&mut self, id: AppId) -> bool {
        let Some(game) = self.game_mut(id) else {
            return false;
        };
        match &game.status {
            InstallStatus::Installing { progress } => {
                game.status = InstallStatus::Paused { progress: progress.clone() };
                true
            }
            InstallStatus::Paused { progress } => {
                game.status = InstallStatus::Installing { progress: progress.clone() };
                true
            }
            _ => false,
        }
    }

    fn toggle_pause_all(&mut self) -> bool {
        let any_installing = self.games.iter().any(|g| matches!(g.status, InstallStatus::Installing { .. }));
        let mut changed = false;
        if any_installing {
            for game in &mut self.games {
                if let InstallStatus::Installing { progress } = &game.status {
                    game.status = InstallStatus::Paused { progress: progress.clone() };
                    changed = true;
                }
            }
        } else {
            for game in &mut self.games {
                if let InstallStatus::Paused { progress } = &game.status {
                    game.status = InstallStatus::Installing { progress: progress.clone() };
                    changed = true;
                }
            }
        }
        changed
    }
}
