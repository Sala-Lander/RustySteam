use super::*;

impl App {

    pub(super) fn apply_store_country(&mut self, code: &str) {
        let Some(normalized) = steam_backend::normalize_store_country(code) else {
            return;
        };
        self.store_country = normalized.to_string();
        self.store_country_open = false;
        for command in self.store.reset_for_region() {
            self.backend.send(command);
        }
        let label = steam_backend::find_store_country(normalized)
            .map(|country| format!("{} ({})", country.name, country.currency))
            .unwrap_or_else(|| normalized.to_string());
        self.show_snack(format!("Store region set to {label}"), None);
    }

    pub(super) fn request_art(&mut self, ids: Vec<AppId>) {
        let fresh: Vec<AppId> = ids.into_iter().filter(|id| self.art_requested.insert(*id)).collect();
        if !fresh.is_empty() {
            self.backend.send(Command::RequestArt { app_ids: fresh });
        }
    }

    pub(super) fn request_art_visible(&mut self) {
        match self.screen {
            ScreenKind::Main if self.nav == NavDestination::Library => {
                let ids = self.library.art_targets();
                self.request_art(ids);
            }
            ScreenKind::Main if self.nav == NavDestination::Workshop => {
                if self.workshop.is_picking() || !self.workshop.has_game() {
                    let ids = self.workshop.picker_art_targets(&self.library);
                    self.request_art(ids);
                }
            }
            ScreenKind::BigPicture => {
                let ids = self.big_picture.art_targets(&self.library, self.workshop.has_game());
                self.request_art(ids);
            }
            _ => {}
        }
    }

    pub(super) fn reset_avatars(&mut self) {
        self.my_avatar_url.clear();
        self.avatar_paths.clear();
        self.avatars_requested.clear();
        self.avatars_failed.clear();
    }

    pub(super) fn reset_avatar_cache(&mut self) {
        self.avatar_paths.clear();
        self.avatars_requested.clear();
        self.avatars_failed.clear();
    }

    pub(super) fn ensure_avatar_images(&mut self) {
        let mut urls: Vec<String> = Vec::new();
        if !self.my_avatar_url.is_empty() {
            urls.push(self.my_avatar_url.clone());
        }
        for friend in &self.friends.snapshot.friends {
            if !friend.avatar_url.is_empty() {
                urls.push(friend.avatar_url.clone());
            }
        }
        for url in urls {
            if self.avatar_paths.contains_key(&url)
                || self.avatars_requested.contains(&url)
                || self.avatars_failed.contains(&url)
            {
                continue;
            }
            self.avatars_requested.insert(url.clone());
            self.backend.send(Command::StoreImage { url });
        }
    }

    pub(super) fn on_avatar_image(&mut self, url: &str, path: Option<&str>) {
        if !self.avatars_requested.remove(url) {
            return;
        }
        match path {
            Some(path) => {
                self.avatar_paths.insert(url.to_string(), PathBuf::from(path));
            }
            None => {
                self.avatars_failed.insert(url.to_string());
            }
        }
    }

    pub(super) fn open_dialog(&mut self, kind: DialogKind) {
        let now = Instant::now();
        if let Some(dialog) = self.dialog.as_mut() {
            if dialog.closing_at.is_none() {
                if dialog.kind != kind {
                    let from = dialog.kind.clone();
                    dialog.kind = kind;
                    dialog.morph = Some(DialogMorph { from, started: now });
                }
                return;
            }
        }
        self.dialog = Some(DialogState { kind, opened_at: now, closing_at: None, morph: None });
    }

    pub(super) fn close_dialog(&mut self) {
        if let Some(dialog) = &mut self.dialog {
            if dialog.closing_at.is_none() {
                dialog.closing_at = Some(Instant::now());
            }
        }
    }

    pub(super) fn confirm_install(&mut self, id: AppId) {
        self.close_dialog();
        self.go_nav(NavDestination::Downloads);
        self.backend.send(Command::Install { app_id: id });
    }

    pub(super) fn confirm_cancel(&mut self, id: AppId) {
        self.close_dialog();
        self.backend.send(Command::CancelDownload { app_id: id });
    }

    pub(super) fn confirm_uninstall(&mut self, id: AppId) {
        self.close_dialog();
        self.backend.send(Command::Uninstall { app_id: id });
    }

    pub(super) fn save_dir(&mut self) {
        let value = self.dir_input.trim().to_string();
        self.close_dialog();
        if !value.is_empty() {
            self.backend.send(Command::SetInstallDir(value));
        }
    }

    pub(super) fn confirm_sign_out(&mut self) {
        self.close_dialog();
        self.backend.send(Command::SignOut);
    }

    pub(super) fn toggle_profile(&mut self) {
        let now = Instant::now();
        match &mut self.profile {
            None => self.profile = Some(ProfileState { opened_at: now, closing_at: None }),
            Some(profile) if profile.closing_at.is_some() => {
                profile.opened_at = now;
                profile.closing_at = None;
            }
            Some(profile) => profile.closing_at = Some(now),
        }
    }

    pub(super) fn close_profile(&mut self) {
        if let Some(profile) = &mut self.profile {
            if profile.closing_at.is_none() {
                profile.closing_at = Some(Instant::now());
            }
        }
    }

    pub(super) fn confirm_developer_mode(&mut self) {
        self.developer_mode = true;
        self.backend.send(Command::SetDeveloperMode { enabled: true });
        self.close_dialog();
        logging::log_line("developer mode turned on");
        self.show_snack("Developer mode is on. Achievement changes now reach your Steam account.", None);
    }

    pub(super) fn export_diagnostics(&mut self) {
        use serde_json::json;
        let games = self.library.games();
        let installed = games
            .iter()
            .filter(|game| matches!(game.status, InstallStatus::Installed { .. }))
            .count();
        let state = json!({
            "app_version": update::CURRENT_VERSION,
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "signed_in": self.account.is_some(),
            "read_only": self.read_only,
            "developer_mode": self.developer_mode,
            "minimize_to_tray": self.minimize_to_tray,
            "start_with_windows": self.start_with_windows,
            "remember_session": self.remember_me,
            "cm_proxy_configured": !self.cm_proxy.trim().is_empty(),
            "cm_direct_ranges": self
                .cm_direct_cidrs
                .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
                .filter(|part| !part.trim().is_empty())
                .count(),
            "big_picture": matches!(self.screen, ScreenKind::BigPicture),
            "games": games.len(),
            "installed": installed,
            "downloads_active": self.library.downloading_count(),
            "update_state": match &self.update {
                update::State::Idle => "idle",
                update::State::Checking => "checking",
                update::State::UpToDate => "up_to_date",
                update::State::Available(_) => "available",
                update::State::Failed(_) => "failed",
            },
        });
        match crate::diagnostics::export(&state.to_string()) {
            Ok(path) => self.show_snack(format!("Diagnostics saved to {}", path.display()), None),
            Err(error) => self.show_snack(format!("Export failed: {error}"), None),
        }
    }

    pub(super) fn show_snack(&mut self, message: impl Into<String>, action: Option<(String, SnackAction)>) {
        self.snack = Some(Snack { message: message.into(), action, shown_at: Instant::now(), closing_at: None });
    }

    pub(super) fn run_snack_action(&mut self) {
        let Some(snack) = self.snack.take() else {
            return;
        };
        if let Some((_, SnackAction::PlayCompleted(id))) = snack.action {
            self.library.update(library::Message::GameSelected(id));
            self.go_nav(NavDestination::Library);
            self.backend.send(Command::Launch { app_id: id });
        }
    }
}
