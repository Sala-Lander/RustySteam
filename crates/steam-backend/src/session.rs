use super::*;

impl Actor {

    pub(crate) fn apply_pushes(&mut self, pushes: Vec<RawMessage>) -> bool {
        let mut changed = false;
        for message in pushes {
            if self.social.apply(&message) {
                changed = true;
            }
        }
        changed
    }

    pub(crate) fn drain_session_pushes(&mut self) -> bool {
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        let pushes = session.take_unsolicited();
        self.apply_pushes(pushes)
    }

    pub(crate) fn session_busy(&self) -> bool {
        self.refresh_task.is_some()
            || self.updates_task.is_some()
            || self.social_task.is_some()
            || self.chat_task.is_some()
            || self.cloud_task.is_some()
            || self.ach_task.is_some()
            || self.store_cm_task.is_some()
            || self.workshop_cm_task.is_some()
    }

    pub(crate) fn session_held(&self) -> bool {
        self.session_busy() || self.install_run.is_some() || self.launching.is_some()
    }

    pub(crate) fn on_dead_connection(&mut self) {
        self.session = None;
        if self.relogin.is_some()
            && self.login.is_none()
            && self.await_code.is_none()
            && self.after_relogin.is_none()
        {
            self.after_relogin = Some(AfterRelogin::KeepAlive);
            if let Some(connection) = self.connection.take() {
                self.start_silent_relogin(connection);
            } else {
                self.start_connect();
            }
        }
    }

    pub(crate) async fn session_step_done(&mut self) {
        let friends_changed = self.drain_session_pushes();
        if friends_changed {
            self.emit_friends().await;
        }
        self.resume_pending().await;

        self.try_apply_cm_network().await;
    }

    pub(crate) async fn resume_pending(&mut self) {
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

        self.try_apply_cm_network().await;
    }

    pub(crate) fn start_connect(&mut self) {
        if self.connecting.is_some() || self.connection.is_some() || self.session.is_some() {
            return;
        }
        self.connect_retry_at = None;
        self.connection_state = ConnectionState::Connecting;
        self.connecting = Some(Box::pin(connect::connect(
            &self.cm_proxy,
            &self.cm_direct_cidrs,
        )));
    }

    pub(crate) async fn on_connected(
        &mut self,
        result: Result<CmConnection, connect::ConnectFailure>,
    ) {
        self.connecting = None;
        match result {
            Ok(connection) => {
                self.connect_error = None;
                self.connect_retry_at = None;
                self.connect_retry_delay = CONNECT_RETRY;
                self.connection = Some(connection);
                self.connection_state = ConnectionState::Online;
                tracing::info!("connected to Steam");
                self.emit(Event::Connection(ConnectionState::Online)).await;
                match self.connected_next() {
                    ConnectedNext::Relogin => {

                        if let Some(connection) = self.connection.take() {
                            self.start_silent_relogin(connection);
                        }
                    }
                    ConnectedNext::Password { account, password, remember } => {
                        self.pending_login = None;
                        self.begin_login(account, password, remember);
                    }
                    ConnectedNext::Resume { clear_qr } => {
                        if clear_qr {

                            self.pending_qr = None;
                        }
                        self.start_resume().await;
                    }
                    ConnectedNext::Qr { remember } => {
                        self.pending_qr = None;
                        self.begin_qr_login(remember);
                    }
                }
            }
            Err(failure) => {
                self.connection_state = ConnectionState::Offline;
                self.connect_error = Some(failure.message.clone());
                tracing::warn!(message = %failure.message, "connection to Steam failed");
                self.emit(Event::Connection(ConnectionState::Offline)).await;
                self.emit(Event::ConnectionError {
                    message: failure.message.clone(),
                })
                .await;
                if self.pending_login.take().is_some() {
                    self.emit(Event::LoginFailed {
                        kind: LoginErrorKind::Network,
                        message: failure.message.clone(),
                    })
                    .await;
                } else if self.saved.is_none() && self.pending_qr.take().is_some() {

                    self.emit(Event::LoginQrFailed {
                        message: failure.message,
                    })
                    .await;
                }

                self.connect_retry_at = Some(Instant::now() + self.connect_retry_delay);
                self.connect_retry_delay = (self.connect_retry_delay * 2).min(CONNECT_RETRY_MAX);
            }
        }
    }

    pub(crate) fn connected_next(&self) -> ConnectedNext {
        if self.after_relogin.is_some() {
            ConnectedNext::Relogin
        } else if let Some((account, password, remember)) = &self.pending_login {
            ConnectedNext::Password {
                account: account.clone(),
                password: password.clone(),
                remember: *remember,
            }
        } else if self.saved.is_some() {
            ConnectedNext::Resume {
                clear_qr: self.pending_qr.is_some(),
            }
        } else if let Some(remember) = self.pending_qr {
            ConnectedNext::Qr { remember }
        } else {
            ConnectedNext::Resume { clear_qr: false }
        }
    }

    pub(crate) async fn on_login(&mut self, account: String, password: String, remember: bool) {

        if self.session.is_some() || self.await_code.is_some() {
            return;
        }
        if self.login.is_some() {
            if !self.login_is_qr {
                return;
            }

            self.login = None;
            self.login_is_qr = false;
            self.pending_qr = None;
        }

        if let Some(saved) = &self.saved {
            if saved.login.account_name.eq_ignore_ascii_case(&account) {
                if let Some(blob) = &saved.login.guard_data {
                    self.guard_data = Some((saved.login.account_name.to_ascii_lowercase(), blob.clone()));
                }
            }
        }
        self.saved = None;
        self.pending_qr = None;
        match self.connection_state {
            ConnectionState::Online => self.begin_login(account, password, remember),
            ConnectionState::Connecting => {

                self.pending_login = Some((account, password, remember));
            }
            ConnectionState::Offline => {
                let message = self
                    .connect_error
                    .clone()
                    .unwrap_or_else(|| OFFLINE_MESSAGE.to_string());
                self.emit(Event::LoginFailed {
                    kind: LoginErrorKind::Network,
                    message,
                })
                .await;

                self.pending_login = Some((account, password, remember));
                self.start_connect();
            }
        }
    }

    pub(crate) fn begin_login(&mut self, account: String, password: String, remember: bool) {
        let Some(connection) = self.connection.take() else {

            self.pending_login = Some((account, password, remember));
            self.start_connect();
            return;
        };
        self.login_remember = remember;
        self.login_is_auto = false;
        self.login_is_qr = false;
        let guard_data = self
            .guard_data
            .as_ref()
            .filter(|(name, _)| name.eq_ignore_ascii_case(&account))
            .map(|(_, blob)| blob.clone());
        self.login = Some(login::begin_login(
            connection,
            account,
            password,
            guard_data,
            self.events.clone(),
        ));
    }

    pub(crate) async fn on_login_qr(&mut self, remember: bool) {
        if self.session.is_some() {
            return;
        }
        if self.login.is_some() {
            if !self.login_is_qr {

                return;
            }

            self.login = None;
            self.login_is_qr = false;
        }

        self.await_code = None;
        self.pending_login = None;

        if self.saved.is_some() && self.account.is_none() {
            match self.connection_state {
                ConnectionState::Connecting => self.pending_qr = Some(remember),
                ConnectionState::Offline => {
                    self.pending_qr = Some(remember);
                    self.start_connect();
                }
                ConnectionState::Online => self.start_resume().await,
            }
            return;
        }
        match self.connection_state {
            ConnectionState::Online => self.begin_qr_login(remember),
            ConnectionState::Connecting => {
                self.pending_qr = Some(remember);
            }
            ConnectionState::Offline => {
                let message = self
                    .connect_error
                    .clone()
                    .unwrap_or_else(|| OFFLINE_MESSAGE.to_string());
                self.emit(Event::LoginQrFailed { message }).await;
                self.start_connect();
            }
        }
    }

    pub(crate) fn begin_qr_login(&mut self, remember: bool) {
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

    pub(crate) fn on_qr_remember(&mut self, remember: bool) {
        if self.login_is_qr && self.login.is_some() {
            self.login_remember = remember;
        }
        if let Some(pending) = self.pending_qr.as_mut() {
            *pending = remember;
        }
    }

    pub(crate) async fn start_resume(&mut self) {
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

    pub(crate) fn begin_relogin(&mut self, after: AfterRelogin) {
        self.after_relogin = Some(after);
        self.session = None;
        if self.login.is_some() || self.await_code.is_some() {
            return;
        }
        if let Some(connection) = self.connection.take() {
            self.start_silent_relogin(connection);
        } else {
            self.start_connect();
        }
    }

    pub(crate) async fn on_set_cm_network(&mut self, proxy: String, direct_cidrs: String) {
        let proxy = proxy.trim().to_string();
        let direct_cidrs = direct_cidrs.trim().to_string();
        let config = match steam_cm::NetworkConfig::parse(&proxy, &direct_cidrs) {
            Ok(config) => config,
            Err(error) => {
                self.emit(Event::ConnectionSettingsFailed {
                    message: error.to_string(),
                })
                .await;
                return;
            }
        };
        steam_cm::network::set_active_config(config);
        let changed = proxy != self.cm_proxy || direct_cidrs != self.cm_direct_cidrs;
        self.cm_proxy = proxy;
        self.cm_direct_cidrs = direct_cidrs;
        self.save_settings();
        self.emit(Event::ConnectionSettingsSaved).await;
        if changed {
            self.art_http = art::client();
            self.cm_reconnect_pending = true;
            self.try_apply_cm_network().await;
        }
    }

    pub(crate) fn connection_idle(&self) -> bool {
        !self.session_held() && self.login.is_none() && self.await_code.is_none()
    }

    pub(crate) async fn try_apply_cm_network(&mut self) {
        if !self.cm_reconnect_pending || !self.connection_idle() {
            return;
        }
        self.cm_reconnect_pending = false;
        self.connecting = None;
        self.connection = None;
        if self.account.is_some() && self.relogin.is_some() {

            self.session = None;
            if self.after_relogin.is_none() {
                self.after_relogin = Some(AfterRelogin::KeepAlive);
            }
        }
        self.start_connect();
        self.emit(Event::Connection(ConnectionState::Connecting)).await;
    }

    pub(crate) fn start_silent_relogin(&mut self, connection: CmConnection) {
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

    pub(crate) fn save_session(&mut self, remember: bool) -> bool {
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

    pub(crate) async fn on_submit_guard(&mut self, code: String) {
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

    pub(crate) async fn on_cancel_login(&mut self) {
        self.pending_login = None;
        self.pending_qr = None;
        if self.login.take().is_some() && self.connection.is_none() && self.session.is_none() {

            self.start_connect();
        }
        if let Some(waiting) = self.await_code.take() {
            if self.connection.is_none() && self.session.is_none() {
                self.connection = Some(waiting.connection);
                self.connection_state = ConnectionState::Online;
            }
        }
    }

    pub(crate) async fn on_login_end(&mut self, end: LoginEnd) {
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
                owned_ok,
            } => {
                if self.silent_relogin {

                    self.silent_relogin = false;
                    if let Some(blob) = &relogin.guard_data {
                        self.guard_data = Some((relogin.account_name.to_ascii_lowercase(), blob.clone()));
                    }
                    self.session = Some(session);
                    self.relogin = Some(relogin);
                    self.account = Some(account);
                    self.last_library_refresh = Instant::now();

                    if self.session_saved && !self.save_session(true) {
                        self.emit(Event::SessionSaveFailed).await;
                    }
                    self.apply_presence().await;
                    self.social.want_persona = true;
                    self.social.want_status = true;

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
                self.last_library_refresh = Instant::now();
                let remember = self.login_remember;
                self.login_is_auto = false;
                self.saved = None;
                self.pending_qr = None;
                self.owned_retry_pending = false;
                self.details_requested.clear();
                if let Some(blob) = &relogin.guard_data {
                    self.guard_data = Some((relogin.account_name.to_ascii_lowercase(), blob.clone()));
                }
                self.session = Some(session);
                self.relogin = Some(relogin);
                self.account = Some(account.clone());
                self.apply_presence().await;

                self.updates.clear();
                self.install_restore.clear_update();
                self.build_library(&owned, owned_ok);
                if !owned_ok {

                    self.rebuild_library_pending = true;
                }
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

                if remember {
                    let saved = self.save_session(true);
                    self.session_saved = saved;
                    if !saved {
                        self.emit(Event::SessionSaveFailed).await;
                    }
                } else {
                    let _ = self.save_session(false);
                    self.session_saved = false;
                }
                self.emit_library().await;
                self.emit_friends().await;
                tracing::info!(remember, "signed in");
                self.emit(Event::LoggedIn { account, remember }).await;

                self.request_update_check().await;
                self.store_wishlist = StoreWishlist::default();
                self.queue_store_cm(store::StoreCmJob::WishlistLoad);
                self.reset_workshop();

                self.resume_restored_downloads().await;
                if !owned_ok {
                    self.start_rebuild_refresh();
                }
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

                    if matches!(kind, LoginErrorKind::Network | LoginErrorKind::Timeout) {
                        self.after_relogin = Some(after.unwrap_or(AfterRelogin::KeepAlive));
                        return;
                    }

                    let _ = session_store::clear();
                    self.saved = None;
                    self.session_saved = false;
                    self.relogin = None;
                    self.account = None;
                    self.pending_install = None;
                    self.pending_launch = None;
                    self.install_retry = None;
                    self.launch_retry = None;
                    let message = "Your saved session is no longer valid. Sign in again with your password.".to_string();
                    match after {
                        Some(AfterRelogin::Install(id)) => {
                            self.pause_after_prepare = None;
                            self.fail_install(id, message.clone()).await;
                        }
                        Some(AfterRelogin::Launch(id)) => {
                            self.emit(Event::LaunchFailed {
                                app_id: id,
                                message: message.clone(),
                            })
                            .await;
                        }
                        _ => {}
                    }
                    if self.connection.is_none() {
                        self.start_connect();
                    }
                    self.emit(Event::SignedOut).await;
                    self.emit(Event::LoginFailed { kind, message }).await;
                    return;
                }
                let was_auto = self.login_is_auto;
                self.login_is_auto = false;

                if was_auto && kind == LoginErrorKind::Expired {
                    let _ = session_store::clear();
                }
                match connection {
                    Some(connection) => {
                        self.connection = Some(connection);
                        self.connection_state = ConnectionState::Online;
                    }

                    None => self.start_connect(),
                }
                if was_qr {

                    self.emit(Event::LoginQrFailed { message }).await;
                } else {
                    self.emit(Event::LoginFailed { kind, message }).await;
                }
            }
        }
    }

    pub(crate) async fn apply_presence(&mut self) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if let Err(error) = session.set_presence(self.presence.steam_state()).await {
            tracing::warn!(error = %error, "could not send the Steam status");
        }
    }

    pub(crate) async fn on_set_remember(&mut self, value: bool) {
        if self.account.is_none() {
            return;
        }
        let saved = self.save_session(value);
        self.session_saved = value && saved;
        if !saved {
            self.emit(Event::SessionSaveFailed).await;
        }
    }

    pub(crate) async fn on_sign_out(&mut self) {
        self.pending_login = None;
        self.pending_qr = None;

        self.login = None;
        self.await_code = None;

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
        self.art_queue.clear();
        self.art_attempted.clear();
        self.details_task = None;
        self.details_rx = None;
        self.details_requested.clear();
        self.details_tried.clear();
        self.refresh_task = None;
        self.updates_task = None;
        self.updates_pending = false;
        self.updates.clear();
        self.install_restore.clear_update();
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
        self.owned_retry_pending = false;
        self.install_restore.clear_verify();
        self.social.clear();
        self.notifications.clear();
        self.online_friends.clear();
        self.online_initialized = false;
        self.emit_notifications().await;

        self.kill_running();
        self.launching = None;

        if let Some(mut session) = self.session.take() {
            let _ = tokio::time::timeout(Duration::from_secs(3), session.log_off()).await;
        }

        let _ = session_store::clear();
        self.session_saved = false;
        self.saved = None;
        self.guard_data = None;
        self.relogin = None;
        self.account = None;
        if self.presence != PlayerPresence::Online {
            self.presence = PlayerPresence::Online;
            self.save_settings();
        }
        self.rate = None;
        self.games.clear();
        self.queue.clear();
        self.completed.clear();

        self.persist_downloads();
        self.emit_library().await;
        self.emit(Event::SignedOut).await;
        if self.connection.is_none() {

            self.start_connect();
        }
    }
}

pub(crate) type ConnectFuture =
    Pin<Box<dyn Future<Output = Result<CmConnection, connect::ConnectFailure>> + Send>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AfterRelogin {

    Install(AppId),

    Launch(AppId),

    KeepAlive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ConnectedNext {

    Relogin,

    Password { account: String, password: String, remember: bool },

    Resume { clear_qr: bool },

    Qr { remember: bool },
}

pub(crate) struct AwaitCode {
    connection: CmConnection,
    auth: AuthSession,
    code_kind: AuthGuardKind,
    account: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_store::CachedSession;
    use steam_auth::StoredLogin;

    fn cached_session() -> CachedSession {
        CachedSession {
            login: StoredLogin {
                account_name: "tester".to_string(),
                steam_id: 76561197960265728,
                refresh_token: "test-refresh-token".to_string(),
                guard_data: None,
                saved_at: 0,
            },
            persona_name: "Tester".to_string(),
        }
    }

    fn test_actor() -> Actor {
        let (tx, _rx) = mpsc::channel(16);
        Actor::new(tx)
    }

    #[tokio::test]
    async fn startup_qr_request_keeps_saved_session_for_resume() {
        let mut actor = test_actor();
        actor.connection_state = ConnectionState::Connecting;
        actor.saved = Some(cached_session());

        actor.on_login_qr(true).await;

        assert!(actor.saved.is_some(), "startup QR must not erase the saved login before resume");
        assert_eq!(actor.pending_qr, Some(true), "the QR choice stays as fallback");
        assert!(actor.login.is_none());
        assert!(actor.account.is_none());
    }

    #[tokio::test]
    async fn qr_request_without_saved_session_still_waits_for_connection() {
        let mut actor = test_actor();
        actor.connection_state = ConnectionState::Connecting;

        actor.on_login_qr(false).await;

        assert!(actor.saved.is_none());
        assert_eq!(actor.pending_qr, Some(false));
        assert!(actor.login.is_none());
    }

    #[tokio::test]
    async fn connected_with_saved_session_resumes_instead_of_startup_qr() {
        let mut actor = test_actor();
        actor.saved = Some(cached_session());
        actor.pending_qr = Some(true);

        assert_eq!(actor.connected_next(), ConnectedNext::Resume { clear_qr: true });
    }

    #[tokio::test]
    async fn connected_without_saved_session_starts_the_requested_qr() {
        let mut actor = test_actor();
        actor.pending_qr = Some(false);

        assert_eq!(actor.connected_next(), ConnectedNext::Qr { remember: false });
        assert!(actor.saved.is_none());
    }

    #[tokio::test]
    async fn connected_without_saved_session_or_qr_request_stays_on_login() {
        let actor = test_actor();

        assert_eq!(actor.connected_next(), ConnectedNext::Resume { clear_qr: false });
    }

    #[tokio::test]
    async fn dead_connection_relogs_in_and_keeps_the_pending_action() {
        let mut actor = test_actor();
        actor.relogin = Some(Relogin {
            account_name: "tester".to_string(),
            refresh_token: "test-refresh-token".to_string(),
            steam_id: 76561197960265728,
            guard_data: None,
        });

        actor.on_dead_connection();

        assert_eq!(actor.after_relogin, Some(AfterRelogin::KeepAlive));
        assert!(actor.connecting.is_some(), "a new connection is opened for the re-login");
    }

    #[tokio::test]
    async fn timeout_during_silent_relogin_keeps_the_action_for_a_retry() {
        let (tx, _rx) = mpsc::channel(16);
        let mut actor = Actor::new(tx);
        actor.silent_relogin = true;
        actor.after_relogin = Some(AfterRelogin::KeepAlive);
        actor.login = Some(Box::pin(std::future::pending::<LoginEnd>()));

        actor
            .on_login_end(LoginEnd::Failed {
                connection: None,
                kind: LoginErrorKind::Timeout,
                message: "timeout".to_string(),
            })
            .await;

        assert!(actor.login.is_none());
        assert!(!actor.silent_relogin);
        assert_eq!(
            actor.after_relogin,
            Some(AfterRelogin::KeepAlive),
            "the timer retries the re-login with the same pending action"
        );
    }

    #[tokio::test]
    async fn failed_auto_resume_returns_to_retryable_login_state() {
        let (tx, mut rx) = mpsc::channel(16);
        let mut actor = Actor::new(tx);
        actor.login_is_auto = true;
        actor.login = Some(Box::pin(std::future::pending::<LoginEnd>()));

        actor
            .on_login_end(LoginEnd::Failed {
                connection: None,
                kind: LoginErrorKind::Network,
                message: "offline".to_string(),
            })
            .await;

        assert!(actor.login.is_none());
        assert!(!actor.login_is_auto);
        assert!(actor.connecting.is_some(), "a failed resume must open a fresh connection for retry");
        let event = rx.try_recv().expect("a LoginFailed event is sent to the UI");
        assert!(matches!(event, Event::LoginFailed { kind: LoginErrorKind::Network, .. }));
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn failed_startup_connection_schedules_a_background_retry() {
        let (tx, _rx) = mpsc::channel(16);
        let mut actor = Actor::new(tx);
        actor.saved = Some(cached_session());
        actor.pending_qr = Some(true);

        actor
            .on_connected(Err(connect::ConnectFailure::new("offline", 0)))
            .await;

        assert_eq!(actor.connection_state, ConnectionState::Offline);
        assert!(actor.connect_retry_at.is_some(), "a failed connection is retried in the background");
        assert!(actor.saved.is_some(), "the saved session is kept for the retry");
        assert!(actor.next_deadline().is_some());

        actor.connect_retry_at = Some(Instant::now() - Duration::from_millis(1));
        actor.on_timer(Instant::now()).await;
        assert!(actor.connecting.is_some());
        assert_eq!(actor.connection_state, ConnectionState::Connecting);
    }

    #[tokio::test]
    async fn offline_password_sign_in_starts_when_the_connection_returns() {
        let (tx, _rx) = mpsc::channel(16);
        let mut actor = Actor::new(tx);
        actor.connection_state = ConnectionState::Offline;

        actor.on_login("tester".to_string(), "secret".to_string(), true).await;

        assert_eq!(
            actor.pending_login,
            Some(("tester".to_string(), "secret".to_string(), true)),
            "the sign-in waits for the background connection"
        );
        assert!(actor.connecting.is_some());
        assert_eq!(
            actor.connected_next(),
            ConnectedNext::Password {
                account: "tester".to_string(),
                password: "secret".to_string(),
                remember: true,
            }
        );
    }

    #[tokio::test]
    async fn expired_silent_relogin_returns_to_the_login_screen() {
        let (tx, mut rx) = mpsc::channel(16);
        let mut actor = Actor::new(tx);
        actor.relogin = Some(Relogin {
            account_name: "tester".to_string(),
            refresh_token: "test-refresh-token".to_string(),
            steam_id: 76561197960265728,
            guard_data: None,
        });
        actor.account = Some(Account {
            persona_name: "Tester".to_string(),
            steam_id: 76561197960265728,
        });
        actor.session_saved = true;
        actor.silent_relogin = true;
        actor.after_relogin = Some(AfterRelogin::KeepAlive);
        actor.login = Some(Box::pin(std::future::pending::<LoginEnd>()));

        actor
            .on_login_end(LoginEnd::Failed {
                connection: None,
                kind: LoginErrorKind::Expired,
                message: "the session is no longer valid".to_string(),
            })
            .await;

        assert!(actor.login.is_none());
        assert!(!actor.silent_relogin);
        assert!(actor.relogin.is_none(), "the refused token is forgotten");
        assert!(actor.account.is_none());
        assert!(!actor.session_saved, "the saved session is removed from disk");
        assert!(actor.after_relogin.is_none());
        assert!(actor.connecting.is_some(), "a fresh connection is opened for the next sign-in");
        let mut events = Vec::new();
        while let Ok(event) = rx.try_recv() {
            events.push(event);
        }
        assert!(events.iter().any(|event| matches!(event, Event::SignedOut)), "the UI returns to the login screen");
        assert!(events
            .iter()
            .any(|event| matches!(event, Event::LoginFailed { kind: LoginErrorKind::Expired, .. })));
    }

    #[tokio::test]
    async fn transient_silent_relogin_without_an_action_still_retries() {
        let (tx, _rx) = mpsc::channel(16);
        let mut actor = Actor::new(tx);
        actor.silent_relogin = true;
        actor.after_relogin = None;
        actor.login = Some(Box::pin(std::future::pending::<LoginEnd>()));

        actor
            .on_login_end(LoginEnd::Failed {
                connection: None,
                kind: LoginErrorKind::Network,
                message: "offline".to_string(),
            })
            .await;

        assert!(!actor.silent_relogin);
        assert_eq!(
            actor.after_relogin,
            Some(AfterRelogin::KeepAlive),
            "the timer retries even when no action was waiting"
        );
    }
}
