use super::*;

impl App {

    pub(super) fn enter_big_picture(&mut self) -> Task<Message> {
        if self.profile.is_some() {
            self.close_profile();
        }
        self.notifications_open = false;
        self.screen = ScreenKind::BigPicture;
        self.gamepad_nav.reset();
        self.big_picture_restore_maximized = self.maximized;
        {
            let workshop = &self.workshop;
            let ctx = big_picture::Ctx {
                library: &self.library,
                workshop,
                friends: &self.friends.snapshot.friends,
                account: self.account.as_ref(),
            };
            self.big_picture.enter(&ctx);
        }
        self.request_art_visible();
        match self.window_id {
            Some(id) => iced::window::set_mode(id, iced::window::Mode::Fullscreen),
            None => Task::none(),
        }
    }

    pub(super) fn exit_big_picture(&mut self) -> Task<Message> {
        self.screen = ScreenKind::Main;
        self.request_art_visible();
        let was_maximized = std::mem::take(&mut self.big_picture_restore_maximized);
        match self.window_id {
            Some(id) => {
                let windowed = iced::window::set_mode(id, iced::window::Mode::Windowed);
                if was_maximized {

                    windowed.then(move |()| iced::window::toggle_maximize::<Message>(id))
                } else {
                    windowed.discard()
                }
            }
            None => Task::none(),
        }
    }

    pub(super) fn bp_ctx(&self) -> big_picture::Ctx<'_> {
        big_picture::Ctx {
            library: &self.library,
            workshop: &self.workshop,
            friends: &self.friends.snapshot.friends,
            account: self.account.as_ref(),
        }
    }

    pub(super) fn bp_action(&mut self, action: big_picture::UiAction) -> Task<Message> {
        let result = {
            let ctx = big_picture::Ctx {
                library: &self.library,
                workshop: &self.workshop,
                friends: &self.friends.snapshot.friends,
                account: self.account.as_ref(),
            };
            self.big_picture.handle(action, &ctx)
        };
        let task = self.apply_bp_action(result);
        self.request_art_visible();
        task
    }

    pub(super) fn apply_bp_action(&mut self, action: Option<big_picture::Action>) -> Task<Message> {
        use big_picture::{Action, Tab};
        let Some(action) = action else {
            return Task::none();
        };
        match action {
            Action::Exit => self.exit_big_picture(),
            Action::Tab(tab) => {
                if tab == Tab::Workshop {
                    self.bp_workshop_ensure();
                }
                {
                    let ctx = big_picture::Ctx {
                        library: &self.library,
                        workshop: &self.workshop,
                        friends: &self.friends.snapshot.friends,
                        account: self.account.as_ref(),
                    };
                    self.big_picture.clamp(&ctx);
                }
                Task::none()
            }
            Action::Primary(id) => {
                let Some(game) = self.library.game(id) else {
                    return Task::none();
                };
                match game.status {
                    InstallStatus::Running => self.backend.send(Command::Stop { app_id: id }),
                    InstallStatus::Launching => {}
                    InstallStatus::Installed { .. } => {
                        if self.library.has_update(id) {
                            self.backend.send(Command::Update { app_id: id });
                        } else {
                            self.backend.send(Command::Launch { app_id: id });
                        }
                    }
                    InstallStatus::NotInstalled | InstallStatus::Failed { .. } => {

                        self.backend.send(Command::Install { app_id: id });
                    }
                    InstallStatus::Queued
                    | InstallStatus::Installing { .. }
                    | InstallStatus::Updating { .. }
                    | InstallStatus::Paused { .. } => {

                        let ctx = big_picture::Ctx {
                            library: &self.library,
                            workshop: &self.workshop,
                            friends: &self.friends.snapshot.friends,
                            account: self.account.as_ref(),
                        };
                        self.big_picture.open_tab(Tab::Downloads, &ctx);
                    }
                    InstallStatus::Verifying { .. } => {}
                }
                Task::none()
            }
            Action::OpenStore(id) => {
                let task = self.exit_big_picture();
                self.go_nav(NavDestination::Store);
                self.handle_store(store::Message::OpenGame(id.0));
                task
            }
            Action::OpenScreenshots(id) => {
                let task = self.exit_big_picture();
                self.screenshots.open_game(id);
                self.go_nav(NavDestination::Screenshots);

                self.screenshots.loading = true;
                self.backend.send(Command::ScreenshotsList { app_id: id });
                task
            }
            Action::WorkshopFor(id) => {
                self.bp_workshop_ensure_for(Some(id));
                Task::none()
            }
            Action::PauseAll => {
                self.backend.send(Command::PauseAllToggle);
                Task::none()
            }
            Action::PauseToggle(id) => {
                self.backend.send(Command::PauseToggle { app_id: id });
                Task::none()
            }
            Action::Cancel(id) => {

                self.backend.send(Command::CancelDownload { app_id: id });
                Task::none()
            }
            Action::WorkshopRefresh => {
                self.handle_workshop(workshop::Message::Refresh);
                Task::none()
            }
            Action::WorkshopSort(sort) => {
                self.handle_workshop(workshop::Message::SortChosen(sort));
                Task::none()
            }
            Action::WorkshopToggleSubscribe(item_id) => {
                if self.workshop.is_subscribed(item_id) {
                    self.handle_workshop(workshop::Message::Unsubscribe(item_id));
                } else {
                    self.handle_workshop(workshop::Message::Subscribe(item_id));
                }
                Task::none()
            }
            Action::WorkshopDownload(item_id) => {
                self.handle_workshop(workshop::Message::Download(item_id));
                Task::none()
            }
        }
    }

    pub(super) fn bp_workshop_ensure(&mut self) {
        let current = self.workshop.game().filter(|id| self.library.game(*id).is_some());
        self.bp_workshop_ensure_for(current);
    }

    pub(super) fn bp_workshop_ensure_for(&mut self, id: Option<AppId>) {
        let chosen = id.and_then(|id| self.library.game(id).map(|game| (id, game.name.clone())));
        for command in self.workshop.ensure_loaded(chosen) {
            self.backend.send(command);
        }
        for url in self.workshop.sync_big_picture_images() {
            self.backend.send(Command::StoreImage { url });
        }
        {
            let workshop = &self.workshop;
            let ctx = big_picture::Ctx {
                library: &self.library,
                workshop,
                friends: &self.friends.snapshot.friends,
                account: self.account.as_ref(),
            };
            self.big_picture.clamp(&ctx);
        }
    }

    pub(super) fn go_nav(&mut self, dest: NavDestination) {
        if self.profile.is_some() {
            self.close_profile();
        }
        self.notifications_open = false;
        if self.nav == dest {
            return;
        }
        self.view_transition = Some(ViewTransition { started: Instant::now() });
        self.nav = dest;
        if dest == NavDestination::Library || dest == NavDestination::Workshop {
            self.request_art_visible();
        }
        if dest == NavDestination::Screenshots {
            match self.screenshots.game {
                Some(app_id) => {
                    self.screenshots.loading = true;
                    self.backend.send(Command::ScreenshotsList { app_id });
                }
                None => self.refresh_overview_on_enter(),
            }
        }
        if dest == NavDestination::Store {
            for command in self.store.ensure_loaded() {
                self.backend.send(command);
            }
        }
        if dest == NavDestination::Workshop && self.workshop.has_game() {

            if let Some((app_id, name)) = self.workshop.chosen_game() {
                for command in self.workshop.ensure_loaded(Some((app_id, name))) {
                    self.backend.send(command);
                }
            }
        }
    }
}
