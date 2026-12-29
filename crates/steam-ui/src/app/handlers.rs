use super::*;

impl App {

    pub(super) fn enter_login_if_ready(&mut self) {
        if self.booted || self.window_id.is_none() {
            return;
        }
        self.login = Some(Box::new(login::State::new()));
        if let Some(message) = self.connection_error.clone() {
            if let Some(state) = self.login.as_mut() {
                state.on_connection_error(message);
            }
        }
        self.screen = ScreenKind::Login;
        self.booted = true;

        self.backend.send(Command::LoginQr { remember: self.remember_me });
    }

    pub(super) fn on_frame(&mut self) {
        let now = Instant::now();

        if let Some(dialog) = &self.dialog {
            if let Some(closing) = dialog.closing_at {
                if now.saturating_duration_since(closing) >= DIALOG_OUT {
                    self.dialog = None;
                }
            }
        }
        if let Some(dialog) = &mut self.dialog {
            if let Some(morph) = &dialog.morph {
                if now.saturating_duration_since(morph.started) >= DIALOG_MORPH {
                    dialog.morph = None;
                }
            }
        }
        if let Some(profile) = &self.profile {
            if let Some(closing) = profile.closing_at {
                if now.saturating_duration_since(closing) >= SNACK_OUT {
                    self.profile = None;
                }
            }
        }
        if let Some(snack) = &mut self.snack {
            if snack.closing_at.is_none() && now.saturating_duration_since(snack.shown_at) >= Duration::from_millis(4000) {
                snack.closing_at = Some(now);
            }
        }
        if let Some(snack) = &self.snack {
            if let Some(closing) = snack.closing_at {
                if now.saturating_duration_since(closing) >= SNACK_OUT {
                    self.snack = None;
                }
            }
        }
        if let Some(vt) = &self.view_transition {
            if now.saturating_duration_since(vt.started) >= VIEW_NAV {
                self.view_transition = None;
            }
        }
        if let Some(transition) = &self.transition {
            if now.saturating_duration_since(transition.started) >= VIEW_TOTAL {
                self.transition = None;
            }
        }

    }

    pub(super) fn handle_title_bar(&mut self, msg: title_bar::Message) -> Task<Message> {
        let Some(id) = self.window_id else {
            return Task::none();
        };
        match msg {
            title_bar::Message::DragStart => iced::window::drag(id),
            title_bar::Message::Minimize => iced::window::minimize(id, true),
            title_bar::Message::ToggleMaximize => {
                self.maximized = !self.maximized;
                iced::window::toggle_maximize(id)
            }
            title_bar::Message::Close => self.hide_or_close(),
        }
    }

    pub(super) fn hide_or_close(&mut self) -> Task<Message> {
        let Some(id) = self.window_id else {
            return Task::none();
        };
        if self.quitting {
            return iced::window::close(id);
        }

        let working = self.library.has_background_work();
        if self.minimize_to_tray || working {
            if !self.tray_installed {
                self.tray_installed = tray::install();
            }
            if self.tray_installed {
                self.hidden_to_tray = true;
                return iced::window::set_mode(id, iced::window::Mode::Hidden);
            }
        }
        iced::window::close(id)
    }

    pub(super) fn handle_tray_poll(&mut self) -> Task<Message> {
        match tray::poll() {
            Some(tray::TrayAction::Open) => {
                self.auto_hidden_game = None;
                self.show_window()
            }
            Some(tray::TrayAction::Quit) => {
                self.quitting = true;
                match self.window_id {
                    Some(id) => iced::window::close(id),
                    None => Task::none(),
                }
            }
            None => Task::none(),
        }
    }

    pub(super) fn hide_for_game(&mut self, app_id: AppId) -> Option<Task<Message>> {
        if self.quitting || self.hidden_to_tray || self.auto_hidden_game.is_some() {
            return None;
        }
        let id = self.window_id?;
        if !self.tray_installed {
            self.tray_installed = tray::install();
        }
        if !self.tray_installed {
            return None;
        }
        self.hidden_to_tray = true;
        self.auto_hidden_game = Some(app_id);
        Some(iced::window::set_mode::<()>(id, iced::window::Mode::Hidden).discard::<Message>())
    }

    pub(super) fn show_window(&mut self) -> Task<Message> {
        if self.quitting {
            return Task::none();
        }
        let Some(id) = self.window_id else {
            return Task::none();
        };
        self.hidden_to_tray = false;
        self.auto_hidden_game = None;
        let big_picture = self.screen == ScreenKind::BigPicture;
        let mode = if big_picture {
            iced::window::Mode::Fullscreen
        } else {
            iced::window::Mode::Windowed
        };
        let show: Task<Message> = iced::window::set_mode::<()>(id, mode).discard::<Message>();
        Task::batch([show, iced::window::gain_focus(id)])
    }

    pub(super) fn select_props_tab(&mut self, tab: PropsTab) {
        self.props_tab = tab;
        let Some(id) = self.dialog.as_ref().and_then(|dialog| match dialog.kind {
            DialogKind::Properties(id) => Some(id),
            _ => None,
        }) else {
            return;
        };
        match tab {
            PropsTab::Cloud => {
                let loaded = self.cloud.selected == Some(id)
                    && self.cloud.snapshot.as_ref().map(|snapshot| snapshot.app_id == id).unwrap_or(false);
                if !loaded {
                    self.cloud.select_game(id);
                    self.cloud.snapshot = None;
                    self.backend.send(Command::CloudInspect { app_id: id });
                }
            }
            PropsTab::Achievements => {
                self.achievements.filter = achievements::Filter::All;
                self.backend.send(Command::AchievementsLoad { app_id: id });
            }
            PropsTab::General | PropsTab::Files => {}
        }
    }

    pub(super) fn save_launch_options(&mut self) {
        let Some(id) = self.dialog.as_ref().and_then(|dialog| match dialog.kind {
            DialogKind::Properties(id) => Some(id),
            _ => None,
        }) else {
            return;
        };
        self.backend.send(Command::SetLaunchOptions {
            app_id: id,
            text: self.launch_input.clone(),
        });
        self.show_snack("Launch options saved", None);
    }

    pub(super) fn finish_login(&mut self, account: Account, remember: bool) {
        self.remember_me = remember;
        self.connection_error = None;
        self.details_for = None;
        self.ach_requested = None;
        self.steam_link_checked = None;
        self.pending_achievement = None;
        let persona = account.persona_name.clone();
        self.account = Some(account);
        self.friends.reset();
        self.reset_avatars();
        self.cloud.reset();
        self.achievements.reset();
        self.store.reset_account();
        self.workshop.reset_account();
        self.screenshots = screenshots::State::new();
        self.notifications.clear();
        self.notifications_open = false;
        self.library.clear_steamworks();
        self.nav = NavDestination::Library;
        self.view_transition = None;
        self.profile = None;
        self.dialog = None;
        self.screen = ScreenKind::Main;
        self.art_requested.clear();
        self.library.clear_art_cache();
        self.transition = Some(Transition { started: Instant::now() });
        self.show_snack(format!("Welcome back, {persona}"), None);
        self.request_art_visible();
        self.request_achievements_for_selected();
        self.request_steam_link_for_selected();
    }

    pub(super) fn handle_backend(&mut self, event: backend::Event) -> Task<Message> {
        Self::log_event(&event);
        let mut window_task = Task::none();
        match event {
            backend::Event::Connection(ConnectionState::Offline) => {
                self.show_snack(steam_backend::OFFLINE_MESSAGE, None);
            }
            backend::Event::Connection(ConnectionState::Online) => {
                self.connection_error = None;
            }
            backend::Event::Connection(ConnectionState::Connecting) => {}
            backend::Event::ConnectionError { message } => {
                self.connection_error = Some(message.clone());
                self.show_snack(message.clone(), None);
                if self.screen == ScreenKind::Login {
                    if let Some(state) = self.login.as_mut() {
                        state.on_connection_error(message);
                    }
                }
            }
            backend::Event::ConnectionSettingsSaved => {
                self.cm_error = None;
                self.show_snack("Connection settings saved.", None);
            }
            backend::Event::ConnectionSettingsFailed { message } => {
                self.cm_error = Some(message.clone());
                self.show_snack(message, None);
            }
            backend::Event::StoreCountryChanged { country } => {
                if self.store_country != country {
                    self.apply_store_country(&country);
                }
            }
            backend::Event::ResumingSession => {
                if self.screen == ScreenKind::Login {
                    if let Some(state) = self.login.as_mut() {
                        state.on_resuming();
                    }
                }
            }
            backend::Event::SessionSaveFailed => {
                self.remember_me = false;
                self.show_snack("Could not save the session. Check access to your AppData folder.", None);
            }
            backend::Event::LoginStep(step) => {
                if self.screen == ScreenKind::Login {
                    if let Some(state) = self.login.as_mut() {
                        state.on_step(step);
                    }
                }
            }
            backend::Event::Guard(prompt) => {
                if self.screen == ScreenKind::Login {
                    if let Some(state) = self.login.as_mut() {
                        state.on_guard(prompt);
                    }
                }
            }
            backend::Event::LoginQr { url } => {
                if self.screen == ScreenKind::Login {
                    if let Some(state) = self.login.as_mut() {
                        state.on_qr(url);
                    }
                }
            }
            backend::Event::LoginQrFailed { message } => {

                if self.screen == ScreenKind::Login {
                    if let Some(state) = self.login.as_mut() {
                        state.on_qr_failed(message);
                    }
                }
            }
            backend::Event::LoggedIn { account, remember } => {
                if self.screen == ScreenKind::Login {

                    if let Some(state) = self.login.as_mut() {
                        let _ = state.on_logged_in();
                    }
                    self.finish_login(account, remember);
                }
            }
            backend::Event::LoginFailed { kind, message } => {
                if self.screen == ScreenKind::Login {
                    if let Some(state) = self.login.as_mut() {

                        if let login::Outcome::Command(command) = state.on_failed(kind, message.clone()) {
                            self.backend.send(command);
                        }
                    }

                    if !matches!(kind, LoginErrorKind::Credentials | LoginErrorKind::GuardCode) {
                        self.show_snack(message, None);
                    }
                }
            }
            backend::Event::Library(snapshot) => {
                self.install_dir = snapshot.install_dir.clone();
                self.library.apply_snapshot(snapshot);
                self.art_requested.clear();
                self.request_art_visible();
                self.request_details_for_selected();
                self.request_achievements_for_selected();
                self.request_steam_link_for_selected();
            }
            backend::Event::InstallProgress { app_id, bytes_done, bytes_total, bytes_per_sec } => {
                self.library.apply_progress(app_id, bytes_done, bytes_total, bytes_per_sec);
            }
            backend::Event::DownloadStarted { app_id } => {
                self.show_snack(format!("Download started: {}", self.game_title(app_id)), None);
            }
            backend::Event::Queued { app_id } => {
                self.show_snack(format!("Added to the queue: {}", self.game_title(app_id)), None);
            }
            backend::Event::DownloadFailed { message, .. } => {
                self.show_snack(message, None);
            }
            backend::Event::DownloadCompleted { app_id } => {
                self.show_snack(
                    format!("{} is installed", self.game_title(app_id)),
                    Some(("Play".into(), SnackAction::PlayCompleted(app_id))),
                );
            }
            backend::Event::DownloadCancelled { app_id, was_active } => {
                let title = self.game_title(app_id);
                if was_active {
                    self.show_snack(format!("Download cancelled: {title}"), None);
                } else {
                    self.show_snack(format!("Removed from the queue: {title}"), None);
                }
            }
            backend::Event::Uninstalled { app_id } => {
                self.show_snack(format!("{} removed", self.game_title(app_id)), None);
            }
            backend::Event::UninstallFailed { app_id, message } => {
                self.show_snack(format!("{}: {message}", self.game_title(app_id)), None);
            }
            backend::Event::Launched { app_id } => {
                self.show_snack(format!("{} started · have fun!", self.game_title(app_id)), None);
                if let Some(task) = self.hide_for_game(app_id) {
                    window_task = task;
                }
            }
            backend::Event::LaunchFailed { message, .. } => {
                self.show_snack(message, None);
            }
            backend::Event::Stopped { app_id } => {
                self.show_snack(format!("{} stopped", self.game_title(app_id)), None);
                if self.auto_hidden_game == Some(app_id) {
                    self.auto_hidden_game = None;
                    window_task = self.show_window();
                }
            }
            backend::Event::SteamLink { app_id, steamworks } => self.library.set_steamworks(app_id, steamworks),
            backend::Event::SteamLaunch { app_id, failed } => {
                let title = self.game_title(app_id);
                match failed {
                    Some(message) => self.show_snack(format!("{title}: {message}"), None),
                    None => self.show_snack(format!("Steam is opening {title}…"), None),
                }
            }
            backend::Event::InstallDirChanged => {
                self.show_snack("Install folder updated", None);
            }
            backend::Event::InstallDirFailed { message } => {
                self.show_snack(message, None);
            }
            backend::Event::Friends(snapshot) => {
                if !snapshot.my_avatar_url.is_empty() {
                    self.my_avatar_url = snapshot.my_avatar_url.clone();
                }
                self.friends.apply(snapshot);
                self.ensure_avatar_images();
            }
            backend::Event::Profile(profile) => {
                if !profile.avatar_url.is_empty() {
                    self.backend.send(Command::StoreImage { url: profile.avatar_url.clone() });
                }
                self.friends.apply_profile(*profile);
            }
            backend::Event::Blocked { friend_id, blocked, failed } => {
                let name = self
                    .friends
                    .snapshot
                    .friends
                    .iter()
                    .find(|friend| friend.steam_id == friend_id)
                    .map(|friend| friend.name.clone())
                    .unwrap_or_else(|| "Friend".to_string());
                match failed {
                    Some(message) => self.show_snack(format!("{name}: {message}"), None),
                    None if blocked => self.show_snack(format!("{name} is blocked on Steam"), None),
                    None => self.show_snack(format!("{name} is unblocked"), None),
                }
            }
            backend::Event::GroupFailed { group_id: _, message } => {
                self.show_snack(message, None);
            }
            backend::Event::Notifications(list) => {
                self.notifications = list;
            }
            backend::Event::Screenshots { app_id, items } => self.screenshots.apply(app_id, items),
            backend::Event::ScreenshotsOverview(items) => {
                let mut found: HashMap<AppId, Vec<crate::data::model::Screenshot>> = items.into_iter().collect();
                let mut cache: HashMap<AppId, Vec<crate::data::model::Screenshot>> = HashMap::new();
                for game in self.library.all_games() {
                    cache.insert(game.app_id, found.remove(&game.app_id).unwrap_or_default());
                }
                cache.extend(found);
                self.screenshots.apply_overview(cache);
            }
            backend::Event::ChatFailed { friend_id, message } => {
                let name = self
                    .friends
                    .snapshot
                    .friends
                    .iter()
                    .find(|friend| friend.steam_id == friend_id)
                    .map(|friend| friend.name.clone());
                let text = match name {
                    Some(name) => format!("Message to {name} failed: {message}"),
                    None => message,
                };
                self.show_snack(text, None);
            }
            backend::Event::Verified { app_id, failed } => {
                let title = self.game_title(app_id);
                match failed {
                    Some(message) => self.show_snack(format!("{title}: {message}"), None),
                    None => self.show_snack(format!("{title}: files checked"), None),
                }
            }
            backend::Event::UpdateEnded { app_id, failed } => {
                let title = self.game_title(app_id);
                match failed {
                    Some(message) => self.show_snack(format!("{title}: {message}"), None),
                    None => self.show_snack(
                        format!("{title} is updated"),
                        Some(("Play".into(), SnackAction::PlayCompleted(app_id))),
                    ),
                }
            }
            backend::Event::CacheCleared { bytes } => {
                self.store.reset_image_cache();
                for url in self.store.sync_images() {
                    self.backend.send(Command::StoreImage { url });
                }
                self.workshop.reset_image_cache();
                for url in self.workshop.sync_images() {
                    self.backend.send(Command::StoreImage { url });
                }
                self.reset_avatar_cache();
                self.ensure_avatar_images();
                self.library.clear_art_cache();
                self.art_requested.clear();
                self.request_art_visible();
                self.show_snack(format!("Cache cleared · {} freed", fmt_disk_bytes(bytes)), None);
            }
            backend::Event::AutostartFailed { message } => {
                self.start_with_windows = false;
                self.show_snack(format!("Could not change the Windows startup entry: {message}"), None);
            }
            backend::Event::Cloud(snapshot) => self.cloud.apply(snapshot),
            backend::Event::Achievements(snapshot) => self.achievements.apply(snapshot),
            backend::Event::AchievementSet { app_id, internal_name, unlocked, failed } => {
                self.achievements.clear_saving(app_id, &internal_name);
                match failed {
                    Some(message) => self.show_snack(format!("Could not save the achievement: {message}"), None),
                    None => {
                        let name = self
                            .achievements
                            .get(app_id)
                            .and_then(|snapshot| {
                                snapshot
                                    .achievements
                                    .iter()
                                    .find(|achievement| achievement.internal_name == internal_name)
                                    .map(|achievement| achievement.name.clone())
                            })
                            .unwrap_or_default();
                        let label = if name.is_empty() {
                            "Achievement".to_string()
                        } else {
                            format!("“{name}”")
                        };
                        if unlocked {
                            self.show_snack(format!("{label} unlocked · saved to Steam"), None);
                        } else {
                            self.show_snack(format!("{label} locked · saved to Steam"), None);
                        }
                    }
                }
            }
            backend::Event::Store(event) => {

                if let steam_backend::StoreEvent::Image { url, path } = &event {
                    self.workshop.on_image(url, path.as_deref());
                    self.friends.on_image(url, path.as_deref());
                    self.on_avatar_image(url, path.as_deref());
                }
                let applied = self.store.on_event(event);
                for url in applied.image_urls {
                    self.backend.send(Command::StoreImage { url });
                }
                if let Some(message) = applied.snackbar {
                    self.show_snack(message, None);
                }
            }
            backend::Event::Workshop(event) => {
                let applied = self.workshop.on_event(event);
                for url in applied.image_urls {
                    self.backend.send(Command::StoreImage { url });
                }
                if !applied.details.is_empty() {
                    self.backend.send(Command::WorkshopDetails { ids: applied.details });
                }
                if let Some(message) = applied.snackbar {
                    self.show_snack(message, None);
                }
            }
            backend::Event::SignedOut => {
                self.apply_signed_out();
                if self.hidden_to_tray && self.auto_hidden_game.take().is_some() {
                    window_task = self.show_window();
                }
            }
        }
        window_task
    }

    pub(super) fn request_details_for_selected(&mut self) {
        let Some(game) = self.library.selected() else {
            return;
        };
        if game.developer.is_empty()
            && game.genre.is_empty()
            && game.description.is_empty()
            && self.details_for != Some(game.app_id)
        {
            self.details_for = Some(game.app_id);
            self.backend.send(Command::RequestDetails { app_id: game.app_id });
        }
    }

    pub(super) fn request_steam_link_for_selected(&mut self) {
        let Some(game) = self.library.selected() else {
            return;
        };
        if !matches!(game.status, InstallStatus::Installed { .. }) {

            self.steam_link_checked = None;
            return;
        }
        if self.steam_link_checked != Some(game.app_id) {
            self.steam_link_checked = Some(game.app_id);
            self.backend.send(Command::SteamLinkCheck { app_id: game.app_id });
        }
    }

    pub(super) fn game_title(&self, id: AppId) -> String {
        self.library.game(id).map(|g| g.name.clone()).unwrap_or_default()
    }

    pub(super) fn apply_signed_out(&mut self) {
        let persona = self.account.as_ref().map(|a| a.persona_name.clone()).unwrap_or_default();
        self.remember_me = false;
        self.details_for = None;
        self.ach_requested = None;
        self.steam_link_checked = None;
        self.pending_achievement = None;
        self.account = None;
        self.friends.reset();
        self.reset_avatars();
        self.art_requested.clear();
        self.library.clear_art_cache();
        self.cloud.reset();
        self.achievements.reset();
        self.store.reset_account();
        self.workshop.reset_account();
        self.screenshots = screenshots::State::new();
        self.notifications.clear();
        self.notifications_open = false;
        self.library.clear_steamworks();
        self.presence = Presence::Online;
        self.dialog = None;
        self.snack = None;
        self.profile = None;
        self.view_transition = None;
        self.login = Some(Box::new(login::State::for_sign_out(persona)));
        self.screen = ScreenKind::Login;
        self.transition = Some(Transition { started: Instant::now() });

        self.backend.send(Command::LoginQr { remember: false });
    }

    pub(super) fn log_event(event: &backend::Event) {
        use backend::Event as E;
        let line = match event {
            E::LoginFailed { message, .. } => format!("login failed: {message}"),
            E::LoginQrFailed { message } => format!("QR sign-in failed: {message}"),
            E::SessionSaveFailed => "saving the session failed".to_string(),
            E::SignedOut => "signed out".to_string(),
            E::LoggedIn { account, .. } => format!("signed in as {}", account.persona_name),
            E::Connection(ConnectionState::Offline) => "connection to Steam lost".to_string(),
            E::ConnectionError { message } => format!("connection to Steam failed: {message}"),
            E::ConnectionSettingsFailed { message } => {
                format!("connection settings rejected: {message}")
            }
            E::DownloadStarted { app_id } => format!("download {} started", app_id.0),
            E::DownloadFailed { app_id, message } => format!("download {} failed: {message}", app_id.0),
            E::DownloadCompleted { app_id } => format!("download {} finished", app_id.0),
            E::DownloadCancelled { app_id, was_active } => {
                format!("download {} cancelled (active={was_active})", app_id.0)
            }
            E::UninstallFailed { app_id, message } => format!("uninstall {} failed: {message}", app_id.0),
            E::Verified { app_id, failed: Some(message) } => format!("file check {} failed: {message}", app_id.0),
            E::UpdateEnded { app_id, failed: Some(message) } => format!("update {} failed: {message}", app_id.0),
            E::LaunchFailed { app_id, message } => format!("launch {} failed: {message}", app_id.0),
            E::Launched { app_id } => format!("game {} started", app_id.0),
            E::SteamLaunch { app_id, failed: Some(message) } => {
                format!("launch via Steam {} failed: {message}", app_id.0)
            }
            E::AchievementSet { app_id, internal_name, unlocked, failed: Some(message) } => format!(
                "achievement {internal_name} on {} (unlocked={unlocked}) failed: {message}",
                app_id.0
            ),
            E::ChatFailed { friend_id, message } => format!("chat with {friend_id} failed: {message}"),
            E::GroupFailed { message, .. } => format!("group chat failed: {message}"),
            E::Blocked { friend_id, blocked, failed: Some(message) } => {
                format!("block {friend_id} (blocked={blocked}) failed: {message}")
            }
            E::AutostartFailed { message } => format!("autostart failed: {message}"),
            _ => return,
        };
        logging::log_line(&line);
    }

}
