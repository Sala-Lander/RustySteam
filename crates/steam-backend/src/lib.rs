//! `steam-backend`: the bridge (middle layer) between the native UI and the
//! real Steam code in this workspace.
//!
//! The UI never calls a Steam crate directly. It sends [`Command`]s on one
//! channel and receives [`Event`]s on another. [`run`] is the background
//! task that owns all the state and does the real work:
//!
//! * at startup it opens a real connection to a Steam CM server (the same
//!   code path as `steam-cli`), and reports [`ConnectionState`];
//! * signing in ([`Command::Login`], [`Command::SubmitGuard`]) runs as a
//!   small state machine that reports each step, the Steam Guard prompt and
//!   the final account;
//! * installing, downloading, launching and stopping are simulated on the
//!   demo library from [`demo`], ticking at the same speed logic the UI
//!   used before, so every screen keeps working with or without a
//!   connection.
//!
//! The sign-in flow and the demo library are placeholders: the next blocks
//! replace their bodies with `steam-auth`/`steam-session`, real licenses and
//! `steam-install`/`steam-launch`. The commands, the events and the UI stay
//! as they are.

mod connect;
mod demo;
mod messages;
mod model;

pub use demo::default_install_dir;
pub use messages::*;
pub use model::*;

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::time::{Duration, Instant};

use steam_cm::CmConnection;
use tokio::sync::mpsc;
use tokio::time::Instant as TokioInstant;

use crate::demo::demo_account;

/// How often an active download updates its progress.
const TICK: Duration = Duration::from_millis(50);

/// Time between the demo sign-in steps (stand-in for the real network
/// calls `steam-auth` will make in the next block).
const DEMO_STEP: Duration = Duration::from_millis(450);

/// How long a launch shows "Starten…" before the game counts as running.
const LAUNCH_DELAY: Duration = Duration::from_millis(900);

/// Friendly text shown when Steam cannot be reached.
pub const OFFLINE_MESSAGE: &str = "Geen verbinding met Steam. Controleer je internet en probeer het opnieuw.";

type ConnectFuture = Pin<Box<dyn Future<Output = Option<CmConnection>> + Send>>;

/// What the demo sign-in is waiting for.
enum LoginWait {
    /// The user is typing a Steam Guard code.
    Code { account_name: String },
}

/// A scheduled follow-up of the demo sign-in.
enum LoginTimer {
    /// Show the "Bibliotheek laden" step.
    LoadingLibrary { account_name: String },
    /// Finish signing in as this account.
    Finish { account_name: String },
}

/// Starts the backend actor. It runs until the UI drops the command channel.
pub async fn run(mut commands: mpsc::Receiver<Command>, events: mpsc::Sender<Event>) {
    let mut actor = Actor::new(events);
    actor.emit(Event::Connection(ConnectionState::Connecting)).await;
    actor.emit_library().await;

    let mut connect_fut: ConnectFuture = Box::pin(connect::connect());
    let mut connect_done = false;

    loop {
        let next = actor.next_deadline();
        let timer = async {
            match next {
                Some(deadline) => tokio::time::sleep_until(TokioInstant::from_std(deadline)).await,
                None => std::future::pending::<()>().await,
            }
        };
        tokio::select! {
            result = &mut connect_fut, if !connect_done => {
                connect_done = true;
                actor.on_connected(result).await;
            }
            _ = timer => {
                actor.on_timer(Instant::now()).await;
            }
            command = commands.recv() => {
                match command {
                    Some(command) => actor.on_command(command).await,
                    // The UI is gone: there is nobody left to send updates to.
                    None => break,
                }
            }
        }
    }
}

struct Actor {
    events: mpsc::Sender<Event>,
    connection: ConnectionState,
    /// The open CM connection, kept alive for the real sign-in flow in the
    /// next block.
    _connection: Option<CmConnection>,
    /// A sign-in request that arrived while the startup connection attempt
    /// was still running.
    waiting_for_connect: Option<String>,
    login: Option<LoginWait>,
    login_timer: Option<(Instant, LoginTimer)>,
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
            connection: ConnectionState::Connecting,
            _connection: None,
            waiting_for_connect: None,
            login: None,
            login_timer: None,
            account: None,
            games: demo::initial_games(),
            completed: Vec::new(),
            install_dir: default_install_dir(),
            speed_limit: SpeedLimit::Unlimited,
            launching: None,
            last_tick: now,
        }
    }

    async fn emit(&self, event: Event) {
        let _ = self.events.send(event).await;
    }

    async fn emit_library(&self) {
        self.emit(Event::Library(LibrarySnapshot {
            games: self.games.clone(),
            completed: self.completed.clone(),
            install_dir: self.install_dir.clone(),
        }))
        .await;
    }

    // -- connection ---------------------------------------------------------

    async fn on_connected(&mut self, connection: Option<CmConnection>) {
        match connection {
            Some(connection) => {
                self._connection = Some(connection);
                self.connection = ConnectionState::Online;
                self.emit(Event::Connection(ConnectionState::Online)).await;
                if let Some(account_name) = self.waiting_for_connect.take() {
                    self.start_login(account_name).await;
                }
            }
            None => {
                self.connection = ConnectionState::Offline;
                self.emit(Event::Connection(ConnectionState::Offline)).await;
                if self.waiting_for_connect.take().is_some() {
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
            // The password and code are only checked for emptiness by the
            // UI in this block; `steam-auth` takes them over in block 2.
            Command::Login { account, .. } => self.on_login(account).await,
            Command::SubmitGuard { .. } => self.on_submit_guard().await,
            Command::CancelLogin => {
                self.waiting_for_connect = None;
                self.login = None;
                self.login_timer = None;
            }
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

    // -- sign-in (placeholder until the steam-auth block) -------------------

    async fn on_login(&mut self, account_name: String) {
        // A new attempt replaces anything left from an earlier one.
        self.login = None;
        self.login_timer = None;
        match self.connection {
            ConnectionState::Online => self.start_login(account_name).await,
            ConnectionState::Connecting => {
                // The startup connection attempt is still running; continue
                // with this sign-in as soon as it finishes.
                self.waiting_for_connect = Some(account_name);
            }
            ConnectionState::Offline => {
                self.emit(Event::LoginFailed {
                    kind: LoginErrorKind::Network,
                    message: OFFLINE_MESSAGE.to_string(),
                })
                .await;
            }
        }
    }

    async fn start_login(&mut self, account_name: String) {
        self.emit(Event::LoginStep(LoginStep::CheckingAccount)).await;
        self.login = Some(LoginWait::Code { account_name });
        self.emit(Event::Guard(GuardPrompt::Code { kind: GuardKind::DeviceCode, hint: None })).await;
    }

    async fn on_submit_guard(&mut self) {
        // Placeholder check: the demo accepts every code; the real Steam
        // Guard check in `steam-auth` replaces this in the next block.
        let Some(LoginWait::Code { account_name }) = self.login.take() else {
            return;
        };
        self.emit(Event::LoginStep(LoginStep::CheckingGuard)).await;
        self.login_timer = Some((Instant::now() + DEMO_STEP, LoginTimer::LoadingLibrary { account_name }));
    }

    async fn tick_login(&mut self, now: Instant) {
        let Some((at, _)) = &self.login_timer else {
            return;
        };
        if now < *at {
            return;
        }
        let Some((_, timer)) = self.login_timer.take() else {
            return;
        };
        match timer {
            LoginTimer::LoadingLibrary { account_name } => {
                self.emit(Event::LoginStep(LoginStep::LoadingLibrary)).await;
                self.login_timer = Some((now + DEMO_STEP, LoginTimer::Finish { account_name }));
            }
            LoginTimer::Finish { account_name } => {
                let account = demo_account(account_name);
                self.account = Some(account.clone());
                self.emit(Event::LoggedIn { account }).await;
            }
        }
    }

    async fn on_sign_out(&mut self) {
        self.waiting_for_connect = None;
        self.login = None;
        self.login_timer = None;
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
    /// tick, a launch finishing, or a demo sign-in step. When there is
    /// nothing to do the actor sleeps until the next command arrives.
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
        if let Some((at, _)) = &self.login_timer {
            consider(*at);
        }
        next
    }

    async fn on_timer(&mut self, now: Instant) {
        self.tick_games(now).await;
        self.tick_launch(now).await;
        self.tick_login(now).await;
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
