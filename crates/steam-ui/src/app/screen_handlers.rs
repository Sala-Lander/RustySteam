use super::*;

impl App {
    pub(super) fn handle_library(&mut self, msg: library::Message) {
        match msg {
            library::Message::PrimaryAction(id) => self.primary_action(id),
            library::Message::PauseToggled(id) => self.backend.send(Command::PauseToggle { app_id: id }),
            library::Message::CancelRequested(id) => self.open_dialog(DialogKind::CancelDownload(id)),
            library::Message::PropertiesRequested(id) => {
                self.props_tab = PropsTab::General;
                self.launch_input = self.library.game(id).map(|game| game.launch_options.clone()).unwrap_or_default();
                self.open_dialog(DialogKind::Properties(id));
            }
            library::Message::GameSelected(id) => {
                self.library.update(library::Message::GameSelected(id));
                self.request_details_for_selected();
                self.request_achievements_for_selected();
                self.request_steam_link_for_selected();
            }
            library::Message::LaunchViaSteam(id) => {
                self.backend.send(Command::LaunchViaSteam { app_id: id });
            }
            library::Message::OpenWorkshop(id) => {
                self.library.update(library::Message::GameSelected(id));
                self.go_nav(NavDestination::Workshop);

                let game = self.library.game(id).map(|game| (id, game.name.clone()));
                for command in self.workshop.choose_game(game) {
                    self.backend.send(command);
                }
            }
            library::Message::Achievements(msg) => self.handle_achievements(msg),
            other => self.library.update(other),
        }
    }

    pub(super) fn primary_action(&mut self, id: AppId) {
        let Some(game) = self.library.game(id) else {
            return;
        };
        match game.status {
            InstallStatus::Installing { .. }
            | InstallStatus::Paused { .. }
            | InstallStatus::Updating { .. }
            | InstallStatus::Queued => {
                self.go_nav(NavDestination::Downloads);
            }
            InstallStatus::Running => self.backend.send(Command::Stop { app_id: id }),
            InstallStatus::NotInstalled | InstallStatus::Failed { .. } => {
                self.open_dialog(DialogKind::Install(id));
            }
            InstallStatus::Installed { .. } => {
                if self.library.has_update(id) {
                    self.backend.send(Command::Update { app_id: id });
                } else {
                    self.backend.send(Command::Launch { app_id: id });
                }
            }
            InstallStatus::Verifying { .. } => {
                self.props_tab = PropsTab::Files;
                self.open_dialog(DialogKind::Properties(id));
            }
            InstallStatus::Launching => {}
        }
    }

    pub(super) fn handle_friends(&mut self, msg: friends::Message) {

        if self.read_only
            && matches!(
                msg,
                friends::Message::Send
                    | friends::Message::Block(..)
                    | friends::Message::GroupSend
                    | friends::Message::GroupCreateSubmit
                    | friends::Message::GroupLeave(..)
                    | friends::Message::GroupInvite(..)
            )
        {
            self.show_snack(
                "Read-only mode is on. Turn it off in Settings to change your Steam account or send messages.",
                None,
            );
            return;
        }
        match msg {
            friends::Message::FriendSelected(id) => {
                if self.friends.selected != Some(id) {
                    self.friends.select(id);
                    self.backend.send(Command::ChatOpen { friend_id: id });
                }
            }
            friends::Message::DraftChanged(text) => self.friends.draft = text,
            friends::Message::Send => {
                if let Some((friend_id, text)) = self.friends.take_draft() {
                    self.backend.send(Command::ChatSend { friend_id, text });
                }
            }
            friends::Message::SortChanged(sort) => self.friends.set_sort(sort),
            friends::Message::ToggleSortMenu => self.friends.toggle_sort_menu(),
            friends::Message::TabSelected(tab) => {
                self.friends.select_tab(tab);
                if tab == friends::FriendsTab::Groups {
                    self.backend.send(Command::GroupList);
                }
            }
            friends::Message::LoadProfile(id) => {
                self.friends.profile_for = Some(id);
                self.friends.profile_loading = true;
                self.friends.profile = None;
                self.friends.avatar_path = None;
                self.backend.send(Command::FriendProfile { friend_id: id });
            }
            friends::Message::CloseProfile => {
                self.friends.profile = None;
                self.friends.profile_for = None;
                self.friends.profile_loading = false;
            }
            friends::Message::Block(id, block) => {
                self.backend.send(if block {
                    Command::FriendBlock { friend_id: id }
                } else {
                    Command::FriendUnblock { friend_id: id }
                });
            }
            friends::Message::GroupSelected(id) => {
                self.friends.group_invite_open = false;
                self.friends.group_create_open = false;
                self.backend.send(Command::GroupOpen { group_id: id });
            }
            friends::Message::GroupDraftChanged(text) => self.friends.group_draft = text,
            friends::Message::GroupSend => {
                if let Some((group_id, text)) = self.friends.take_group_draft() {
                    self.backend.send(Command::GroupSend { group_id, text });
                }
            }
            friends::Message::GroupCreateToggle => {
                self.friends.group_create_open = !self.friends.group_create_open;
                self.friends.group_invite_open = false;
                if self.friends.group_create_open {
                    self.friends.group_create_name.clear();
                    self.friends.group_create_friends.clear();
                }
            }
            friends::Message::GroupCreateName(value) => self.friends.group_create_name = value,
            friends::Message::GroupCreateFriend(id) => {
                if let Some(pos) = self.friends.group_create_friends.iter().position(|friend| *friend == id) {
                    self.friends.group_create_friends.remove(pos);
                } else {
                    self.friends.group_create_friends.push(id);
                }
            }
            friends::Message::GroupCreateSubmit => {
                let name = self.friends.group_create_name.trim().to_string();
                if !name.is_empty() {
                    let friends = self.friends.group_create_friends.clone();
                    self.backend.send(Command::GroupCreate { name, friends });
                    self.friends.group_create_open = false;
                    self.friends.group_create_name.clear();
                    self.friends.group_create_friends.clear();
                }
            }
            friends::Message::GroupLeave(id) => {
                self.backend.send(Command::GroupLeave { group_id: id });
            }
            friends::Message::GroupInviteToggle => {
                self.friends.group_invite_open = !self.friends.group_invite_open;
            }
            friends::Message::GroupInvite(id) => {
                let group_id = self.friends.snapshot.open_group;
                if group_id != 0 {
                    self.backend.send(Command::GroupInvite { group_id, friend_id: id });
                }
                self.friends.group_invite_open = false;
            }
            friends::Message::GroupReload => self.backend.send(Command::GroupList),
        }
    }

    pub(super) fn handle_screenshots(&mut self, msg: screenshots::Message) {
        match msg {
            screenshots::Message::ChooseGame(app_id) => {
                self.screenshots.open_game(app_id);
                self.backend.send(Command::ScreenshotsList { app_id });
            }
            screenshots::Message::ChooseShot(app_id, index) => {
                self.screenshots.open_game_at(app_id, index);
                self.backend.send(Command::ScreenshotsList { app_id });
            }
            screenshots::Message::ChooseAll => {
                if self.screenshots.overview_loaded {

                    self.screenshots.show_all();
                } else {
                    self.load_all_screenshots();
                }
            }
            screenshots::Message::ShowMoreOverview => self.screenshots.show_more_overview(),
            screenshots::Message::QueryChanged(query) => self.screenshots.query = query,
            screenshots::Message::Refresh => match self.screenshots.game {
                Some(app_id) => {
                    self.screenshots.loading = true;
                    self.backend.send(Command::ScreenshotsList { app_id });
                }
                None => self.load_all_screenshots(),
            },
            screenshots::Message::Select(index) => self.screenshots.selected = index,
            screenshots::Message::Prev => self.screenshots.step(-1),
            screenshots::Message::Next => self.screenshots.step(1),
            screenshots::Message::OpenFolder => {
                if let Some(app_id) = self.screenshots.game {
                    let dir = steam_backend::screenshots_dir(app_id.0);
                    let _ = std::fs::create_dir_all(&dir);
                    open_folder(&dir.to_string_lossy());
                }
            }
            screenshots::Message::ShowInFolder => {
                let folder = self
                    .screenshots
                    .current()
                    .and_then(|shot| std::path::Path::new(&shot.path).parent().map(|parent| parent.to_string_lossy().into_owned()));
                if let Some(folder) = folder {
                    open_folder(&folder);
                }
            }
            screenshots::Message::OpenScreenshot => {
                let path = self.screenshots.current().map(|shot| shot.path.clone());
                if let Some(path) = path {
                    open_file(&path);
                }
            }
        }
    }

    pub(super) fn load_all_screenshots(&mut self) {
        self.screenshots.show_all();
        self.screenshots.pending.clear();
        let ids: Vec<AppId> = self.library.all_games().iter().map(|game| game.app_id).collect();
        for app_id in ids {
            self.screenshots.pending.insert(app_id);
        }
        if self.screenshots.pending.is_empty() {
            self.screenshots.overview_loaded = true;
        } else {
            self.backend.send(Command::ScreenshotsOverview);
        }
    }

    pub(super) fn refresh_overview_on_enter(&mut self) {
        if !self.screenshots.overview_loaded {
            self.load_all_screenshots();
            return;
        }
        let ids: Vec<AppId> = self
            .screenshots
            .cache
            .iter()
            .filter(|(_, items)| !items.is_empty())
            .map(|(app_id, _)| *app_id)
            .collect();
        for app_id in ids {
            self.screenshots.pending.insert(app_id);
            self.backend.send(Command::ScreenshotsList { app_id });
        }
    }

    pub(super) fn handle_cloud(&mut self, msg: cloud::Message) {
        match msg {
            cloud::Message::Refresh => {
                if let Some(app_id) = self.cloud.selected {
                    self.cloud.snapshot = None;
                    self.backend.send(Command::CloudInspect { app_id });
                }
            }
            cloud::Message::SyncNow => {
                if let Some(snapshot) = self.cloud.current() {
                    if snapshot.enabled && !snapshot.phase.is_busy() && snapshot.pending() > 0 {
                        let app_id = snapshot.app_id;
                        let conflicts = self.cloud.choice;
                        self.backend.send(Command::CloudSync { app_id, conflicts });
                    }
                }
            }
            cloud::Message::ChoiceChanged(choice) => self.cloud.choice = choice,
            cloud::Message::FileAction { raw_name, action } => {
                if let Some(app_id) = self.cloud.selected {
                    self.backend.send(Command::CloudSyncFile { app_id, name: raw_name, action });
                }
            }
            cloud::Message::OpenFolder(path) => open_folder(&path),
        }
    }

    pub(super) fn request_achievements_for_selected(&mut self) {
        let Some(game) = self.library.selected() else {
            return;
        };
        if self.ach_requested != Some(game.app_id) {
            self.ach_requested = Some(game.app_id);
            self.backend.send(Command::AchievementsLoad { app_id: game.app_id });
        }
    }

    pub(super) fn handle_achievements(&mut self, msg: achievements::Message) {
        match msg {
            achievements::Message::FilterChanged(filter) => self.achievements.filter = filter,
            achievements::Message::Refresh(app_id) => {
                self.backend.send(Command::AchievementsLoad { app_id });
            }
            achievements::Message::Toggle { app_id, internal_name, unlocked } => {

                let display_name = self
                    .achievements
                    .get(app_id)
                    .and_then(|snapshot| {
                        snapshot
                            .achievements
                            .iter()
                            .find(|achievement| achievement.internal_name == internal_name)
                            .map(|achievement| achievement.name.clone())
                    })
                    .unwrap_or_else(|| internal_name.clone());
                self.pending_achievement = Some((app_id, internal_name, display_name, unlocked));
                self.open_dialog(DialogKind::AchievementConfirm);
            }
            achievements::Message::OpenAll(app_id) => {
                self.props_tab = PropsTab::Achievements;
                self.achievements.filter = achievements::Filter::All;
                if let Some(game) = self.library.game(app_id) {
                    self.launch_input = game.launch_options.clone();
                }
                self.open_dialog(DialogKind::Properties(app_id));
                self.backend.send(Command::AchievementsLoad { app_id });
            }
        }
    }

    pub(super) fn handle_downloads(&mut self, msg: downloads::Message) {
        match msg {
            downloads::Message::PauseAllToggled => self.backend.send(Command::PauseAllToggle),
            downloads::Message::PauseToggled(id) => self.backend.send(Command::PauseToggle { app_id: id }),
            downloads::Message::CancelRequested(id) => self.open_dialog(DialogKind::CancelDownload(id)),
            downloads::Message::QueueRemove(id) => self.backend.send(Command::CancelDownload { app_id: id }),
            downloads::Message::QueueMoveUp(id) => self.backend.send(Command::QueueMoveUp { app_id: id }),
            downloads::Message::QueueMoveDown(id) => self.backend.send(Command::QueueMoveDown { app_id: id }),
            downloads::Message::GoLibrary => self.go_nav(NavDestination::Library),
        }
    }

    pub(super) fn handle_settings(&mut self, msg: settings::Message) {
        match msg {
            settings::Message::RememberToggled(value) => {
                self.remember_me = value;
                self.backend.send(Command::SetRememberSession(value));
            }
            settings::Message::SignOutRequested => {
                self.close_profile();
                self.open_dialog(DialogKind::SignOut);
            }
            settings::Message::AccentChanged(accent) => {
                self.accent = accent;
                self.backend.send(Command::SetAccent(accent.key().to_string()));
            }
            settings::Message::SpeedLimitChanged(_) => {}
            settings::Message::StoreCountryToggled => {
                self.store_country_open = !self.store_country_open;
            }
            settings::Message::StoreCountrySelected(country) => {
                if let Some(normalized) = steam_backend::normalize_store_country(&country) {
                    self.backend.send(Command::SetStoreCountry(normalized.to_string()));
                    self.apply_store_country(normalized);
                }
            }
            settings::Message::SpeedScheduleChanged(schedule) => {
                self.speed_schedule = schedule;
                self.backend.send(Command::SetSpeedSchedule(schedule));
            }
            settings::Message::CmProxyChanged(value) => {
                self.cm_proxy = value;
                self.cm_error = None;
            }
            settings::Message::CmDirectCidrsChanged(value) => {
                self.cm_direct_cidrs = value;
                self.cm_error = None;
            }
            settings::Message::CmNetworkSave => {
                self.cm_error = None;
                self.backend.send(Command::SetCmNetwork {
                    proxy: self.cm_proxy.clone(),
                    direct_cidrs: self.cm_direct_cidrs.clone(),
                });
            }
            settings::Message::DirEditRequested => {
                self.dir_input = self.install_dir.clone();
                self.open_dialog(DialogKind::DirEdit);
            }
            settings::Message::MinimizeToTrayToggled(value) => {
                self.minimize_to_tray = value;
                if value {
                    self.tray_installed = tray::install();
                    if !self.tray_installed {
                        self.minimize_to_tray = false;
                        self.show_snack("The tray icon is only available on Windows.", None);
                    }
                }
                self.backend.send(Command::SetMinimizeToTray { enabled: self.minimize_to_tray });
            }
            settings::Message::StartWithWindowsToggled(value) => {
                self.start_with_windows = value;
                self.backend.send(Command::SetAutostart { enabled: value });
            }
            settings::Message::ReadOnlyToggled(value) => {
                self.read_only = value;
                self.backend.send(Command::SetReadOnly { enabled: value });
                if value {
                    self.show_snack("Read-only mode is on. Nothing changes your Steam account.", None);
                } else {
                    self.show_snack("Read-only mode is off. Actions can now change your Steam account.", None);
                }
            }
            settings::Message::DeveloperModeToggled(value) => {
                if value {

                    self.open_dialog(DialogKind::DevConfirm);
                } else {
                    self.developer_mode = false;
                    self.backend.send(Command::SetDeveloperMode { enabled: false });
                }
            }
            settings::Message::AdvancedToggled(value) => {
                self.advanced_settings = value;
            }
            settings::Message::OpenProfileRequested => {
                open_browser("https://github.com/Sala-Lander");
            }
            settings::Message::ExportDiagnosticsRequested => {
                self.export_diagnostics();
            }
            settings::Message::ClearCacheRequested => self.backend.send(Command::ClearCache),
            settings::Message::CheckUpdateRequested => {

            }
            settings::Message::InstallUpdateRequested => match &self.update {
                update::State::Available(info) => {
                    let url = info.installer_url.clone().unwrap_or_else(|| info.release_url.clone());
                    open_browser(&url);
                }
                _ => open_browser(update::RELEASES_PAGE),
            },
            settings::Message::OpenReleasesRequested => open_browser(update::RELEASES_PAGE),
            settings::Message::ReportBugRequested => open_browser(&update::bug_report_url()),
            settings::Message::OpenLogsRequested => {
                let dir = logging::log_dir();
                let _ = std::fs::create_dir_all(&dir);
                open_folder(&dir.to_string_lossy());
            }
        }
    }

    pub(super) fn on_update_checked(&mut self, result: Result<Option<update::UpdateInfo>, String>) {
        let manual = self.update_manual;
        match result {
            Ok(Some(info)) => {
                logging::log_line(&format!("update available: {}", info.version));
                let version = info.version.clone();
                self.update = update::State::Available(info);
                self.show_snack(format!("RustySteam {version} is available. See Settings > About."), None);
            }
            Ok(None) => {
                self.update = update::State::UpToDate;
                if manual {
                    self.show_snack(format!("RustySteam {} is the newest version.", update::CURRENT_VERSION), None);
                }
            }
            Err(error) => {
                logging::log_line(&format!("update check failed: {error}"));
                self.update = update::State::Failed(error.clone());
                if manual {
                    self.show_snack(format!("Update check failed: {error}"), None);
                }
            }
        }
    }

    pub(super) fn handle_store(&mut self, msg: store::Message) {

        if self.read_only
            && matches!(
                msg,
                store::Message::ClaimFree(_)
                    | store::Message::WishlistToggle(_)
                    | store::Message::ActivateSubmit
            )
        {
            self.show_snack(
                "Read-only mode is on. Turn it off in Settings to change your Steam account.",
                None,
            );
            return;
        }
        let skip_images = matches!(&msg, store::Message::SearchChanged(_) | store::Message::ActivateInput(_));
        match msg {
            store::Message::SearchChanged(value) => self.store.search_changed(value),
            store::Message::SearchSubmit => {
                if let Some(command) = self.store.begin_search() {
                    self.backend.send(command);
                }
            }
            store::Message::SearchShowMore => {
                if let Some(command) = self.store.show_more_search() {
                    self.backend.send(command);
                }
            }
            store::Message::SearchClear => self.store.clear_search(),
            store::Message::OpenBrowse => self.store.open_browse(),
            store::Message::BrowseFilter(filter) => {
                if let Some(command) = self.store.select_browse_filter(filter) {
                    self.backend.send(command);
                }
            }
            store::Message::BrowseShowMore => {
                if let Some(command) = self.store.show_more_browse() {
                    self.backend.send(command);
                }
            }
            store::Message::BrowseRetry => {
                if let Some(command) = self.store.retry_browse() {
                    self.backend.send(command);
                }
            }
            store::Message::OpenWishlist => {
                for command in self.store.open_wishlist() {
                    self.backend.send(command);
                }
            }
            store::Message::OpenGame(id) => {
                for command in self.store.open_game(id) {
                    self.backend.send(command);
                }
            }
            store::Message::Back => {
                self.store.back();
            }
            store::Message::WishlistToggle(id) => {
                if let Some(command) = self.store.toggle_wishlist(id) {
                    self.backend.send(command);
                }
            }
            store::Message::WishlistShowMore => {
                if let Some(command) = self.store.show_more_wishlist() {
                    self.backend.send(command);
                }
            }
            store::Message::ClaimFree(id) => {
                if let Some(command) = self.store.claim_free(id) {
                    self.backend.send(command);
                }
            }
            store::Message::BuyOnSteam(id) => open_browser(&store::page_url(id)),
            store::Message::OpenUrl(url) => open_browser(&url),
            store::Message::ActivateOpen => self.store.activate_open(),
            store::Message::ActivateClose => self.store.activate_close(),
            store::Message::ActivateInput(value) => self.store.activate_input(value),
            store::Message::ActivateSubmit => {
                if let Some(command) = self.store.activate_submit() {
                    self.backend.send(command);
                }
            }
            store::Message::RetryFeatured => {
                if let Some(command) = self.store.retry_featured() {
                    self.backend.send(command);
                }
            }
            store::Message::RetryDetail => {
                for command in self.store.retry_detail() {
                    self.backend.send(command);
                }
            }
            store::Message::RetryWishlist => {
                if let Some(command) = self.store.retry_wishlist() {
                    self.backend.send(command);
                }
            }
            store::Message::MediaSelect(index) => self.store.media_select(index),
        }

        if !skip_images {
            for url in self.store.sync_images() {
                self.backend.send(Command::StoreImage { url });
            }
        }
    }

    pub(super) fn handle_workshop(&mut self, msg: workshop::Message) {

        if self.read_only
            && matches!(
                msg,
                workshop::Message::Subscribe(_)
                    | workshop::Message::Unsubscribe(_)
                    | workshop::Message::SubscribeCollection(_)
                    | workshop::Message::Vote(..)
                    | workshop::Message::PostComment
            )
        {
            self.show_snack(
                "Read-only mode is on. Turn it off in Settings to change your Steam account.",
                None,
            );
            return;
        }
        let skip_images = matches!(
            &msg,
            workshop::Message::SearchChanged(_)
                | workshop::Message::CommentDraftChanged(_)
                | workshop::Message::PickerSearchChanged(_)
        );
        let mut command: Option<Command> = None;
        match msg {
            workshop::Message::SortChosen(sort) => command = self.workshop.choose_sort(sort),
            workshop::Message::SearchChanged(value) => self.workshop.search_changed(value),
            workshop::Message::SearchSubmit => command = self.workshop.begin_search(),
            workshop::Message::SearchClear => command = self.workshop.clear_search(),
            workshop::Message::OpenBrowse => command = self.workshop.open_browse(),
            workshop::Message::OpenSubscribed => command = self.workshop.open_subscribed(),
            workshop::Message::OpenInstalled => command = self.workshop.open_installed(),
            workshop::Message::OpenItem(id) => {
                for extra in self.workshop.open_item(id) {
                    self.backend.send(extra);
                }
            }
            workshop::Message::Back => {
                self.workshop.back();
            }
            workshop::Message::GallerySelect(index) => self.workshop.select_gallery(index),
            workshop::Message::Refresh => {
                for extra in self.workshop.refresh() {
                    self.backend.send(extra);
                }
            }
            workshop::Message::LoadMore => command = self.workshop.load_more(),
            workshop::Message::Subscribe(id) | workshop::Message::Unsubscribe(id) => {
                command = self.workshop.toggle_subscription(id)
            }
            workshop::Message::Download(id) => command = self.workshop.download(id),
            workshop::Message::PauseDownload => command = self.workshop.pause_download(),
            workshop::Message::ResumeDownload => command = self.workshop.resume_download(),
            workshop::Message::CancelDownload => command = self.workshop.cancel_download(),
            workshop::Message::OpenGamePicker => self.workshop.open_game_picker(),
            workshop::Message::CloseGamePicker => self.workshop.close_game_picker(),
            workshop::Message::PickerFilter(filter) => self.workshop.set_picker_filter(filter),
            workshop::Message::PickerSearchChanged(value) => self.workshop.picker_search_changed(value),
            workshop::Message::PickerSearchClear => self.workshop.clear_picker_search(),
            workshop::Message::ChooseGame(app_id) => {
                let game = self
                    .library
                    .game(app_id)
                    .map(|game| (app_id, game.name.clone()));
                for chosen in self.workshop.choose_game(game) {
                    self.backend.send(chosen);
                }
            }
            workshop::Message::Remove(id) => command = self.workshop.remove(id),
            workshop::Message::OpenUrl(url) => open_browser(&url),
            workshop::Message::RetryList => command = self.workshop.retry_list(),
            workshop::Message::RetrySubscribed => command = self.workshop.retry_subscribed(),
            workshop::Message::RetryDetails(id) => command = self.workshop.retry_details(id),
            workshop::Message::LoadComments(id) => command = self.workshop.load_comments(id),
            workshop::Message::CommentDraftChanged(value) => self.workshop.comment_draft_changed(value),
            workshop::Message::PostComment => command = self.workshop.post_comment(),
            workshop::Message::Vote(id, vote_up) => command = self.workshop.vote(id, vote_up),
            workshop::Message::SubscribeCollection(id) => command = self.workshop.subscribe_collection(id),
        }
        if let Some(command) = command {
            self.backend.send(command);
        }

        if !skip_images {
            for url in self.workshop.sync_images() {
                self.backend.send(Command::StoreImage { url });
            }
        }
    }
}
