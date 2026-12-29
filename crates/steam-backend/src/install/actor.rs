use super::*;

impl Actor {

    pub(crate) fn effective_speed_limit(&self) -> u64 {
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

    pub(crate) fn apply_speed_limit(&mut self) {
        self.speed_limit_bytes.store(self.effective_speed_limit(), Ordering::Relaxed);
    }

    pub(crate) fn load_saved_downloads(&self) -> download_state::SavedDownloads {
        match &self.downloads_state_path {
            Some(path) => download_state::load_from(path),
            None => download_state::load(),
        }
    }

    pub(crate) fn persist_downloads(&self) {
        let saved = download_state::SavedDownloads::capture(&self.games, &self.queue, self.install_restore.update());
        let _ = match &self.downloads_state_path {
            Some(path) => download_state::save_to(path, &saved),
            None => download_state::save(&saved),
        };
    }

    pub(crate) async fn resume_restored_downloads(&mut self) {
        if self.account.is_none()
            || self.install_run.is_some()
            || (self.session.is_none() && !self.session_busy())
        {
            return;
        }
        let active = self
            .games
            .iter()
            .find(|game| matches!(game.status, InstallStatus::Installing { .. } | InstallStatus::Updating { .. }))
            .map(|game| game.app_id);
        if let Some(id) = active {
            if self.start_install(id).await {
                self.emit(Event::DownloadStarted { app_id: id }).await;
            }
        } else {
            self.promote_next().await;
        }
    }

    pub(crate) async fn on_install(&mut self, id: AppId) {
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
            self.persist_downloads();
            self.emit_library().await;
            self.emit(Event::Queued { app_id: id }).await;
        } else if self.start_install(id).await {
            self.emit(Event::DownloadStarted { app_id: id }).await;
        }
    }

    pub(crate) async fn on_verify(&mut self, id: AppId) {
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

            self.emit(Event::Verified {
                app_id: id,
                failed: Some("This game is installed by the official Steam client. Check its files in Steam.".to_string()),
            })
            .await;
            return;
        }
        self.install_restore.set_verify(RestoredInstall {
            app_id: id,
            install_dir,
            size_bytes: size_on_disk_bytes,
        });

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

    pub(crate) async fn on_update(&mut self, id: AppId) {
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

        if installed::is_steam_client_install(id.0, &install_dir) {
            return;
        }
        self.install_restore.set_update(RestoredInstall {
            app_id: id,
            install_dir,
            size_bytes: size_on_disk_bytes,
        });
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

    pub(crate) fn restore_verify(&mut self, app_id: AppId) -> bool {
        let Some(restored) = self.install_restore.take_verify_for(app_id) else {
            return false;
        };
        if let Some(game) = self.game_mut(app_id) {
            game.status = InstallStatus::Installed {
                install_dir: restored.install_dir,
                size_on_disk_bytes: restored.size_bytes,
            };
        }
        true
    }

    pub(crate) fn restore_update(&mut self, app_id: AppId) -> bool {
        let Some(restored) = self.install_restore.take_update_for(app_id) else {
            return false;
        };
        let RestoredInstall { install_dir, size_bytes: size_on_disk_bytes, .. } = restored;
        steam_install::discard_update_staging(&install_dir);
        if let Some(game) = self.game_mut(app_id) {
            game.status = InstallStatus::Installed {
                install_dir,
                size_on_disk_bytes,
            };
            game.size_label = size_label(size_on_disk_bytes);
            game.size_mb = bytes_as_mb(size_on_disk_bytes);
        }
        self.persist_downloads();
        true
    }

    pub(crate) async fn request_update_check(&mut self) {
        if self.account.is_none() {
            return;
        }
        self.updates_pending = true;
        self.start_update_check().await;
    }

    pub(crate) async fn start_update_check(&mut self) {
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

            if installed::is_steam_client_install(game.app_id.0, install_dir) {
                continue;
            }

            let acf_base = install_dir.parent().unwrap_or(&base);
            let Some(details) = installed::read_acf_details(acf_base, game.app_id.0) else {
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
            let (changed, _) = self.reconcile_update_marks(Vec::new());
            if changed {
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

    pub(crate) fn update_mark_allowed(&self, id: AppId) -> bool {
        matches!(self.game(id).map(|game| &game.status), Some(InstallStatus::Installed { .. }))
            || self.is_restored_update(id)
    }

    fn is_restored_update(&self, id: AppId) -> bool {
        self.install_restore.update_for(id)
            && matches!(
                self.game(id).map(|game| &game.status),
                Some(InstallStatus::Updating { .. } | InstallStatus::Paused { .. })
            )
    }

    pub(crate) fn reconcile_update_marks(&mut self, found: Vec<AppId>) -> (bool, Vec<AppId>) {
        let mut updates: HashSet<AppId> = found.into_iter().collect();
        if let Some(op) = self.install_restore.update() {
            let id = op.app_id;
            if self.is_restored_update(id) {
                updates.insert(id);
            }
        }
        updates.retain(|id| self.update_mark_allowed(*id));
        if updates == self.updates {
            return (false, Vec::new());
        }
        let fresh: Vec<AppId> = updates
            .iter()
            .copied()
            .filter(|id| !self.updates.contains(id))
            .collect();
        self.updates = updates;
        (true, fresh)
    }

    pub(crate) async fn on_update_check_end(&mut self, end: UpdateCheckEnd) {
        self.updates_task = None;
        if end.dead || end.session.is_none() {

            self.session = None;
            self.updates_pending = true;
            self.on_dead_connection();
            return;
        }
        self.session = end.session;
        let (changed, fresh) = self.reconcile_update_marks(end.updates);
        if changed {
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

    pub(crate) async fn on_queue_move(&mut self, id: AppId, up: bool) {
        let Some(pos) = self.queue.iter().position(|queued| *queued == id) else {
            return;
        };
        let target = if up { pos.checked_sub(1) } else { Some(pos + 1).filter(|next| *next < self.queue.len()) };
        let Some(target) = target else {
            return;
        };
        self.queue.swap(pos, target);
        self.persist_downloads();
        self.emit_library().await;
    }

    pub(crate) async fn on_set_launch_options(&mut self, id: AppId, text: String) {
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

    pub(crate) fn existing_install_for(&self, id: AppId) -> Option<ExistingInstall> {
        let install_dir = self.install_restore.dir_for(id)?;
        let acf_base = install_dir.parent().unwrap_or(install_dir.as_path());
        let depots = installed::read_acf_details(acf_base, id.0)
            .map(|details| details.depots)
            .unwrap_or_default();
        Some(ExistingInstall { install_dir, depots })
    }

    pub(crate) async fn start_install(&mut self, id: AppId) -> bool {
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

                self.pending_install = Some(id);
                self.persist_downloads();
                self.emit_library().await;
                return true;
            }

            self.fail_install(id, "No connection to Steam. Sign in again and try again.".to_string()).await;
            return false;
        };
        self.rate = None;
        self.last_progress_emit = Instant::now();
        self.apply_speed_limit();
        self.persist_downloads();
        self.emit_library().await;

        let base_dir = PathBuf::from(&self.install_dir);
        let steam_id = self.account.as_ref().map(|account| account.steam_id).unwrap_or(0);

        let existing = self.existing_install_for(id);
        let trace = format!("dl-{}", NEXT_TRACE.fetch_add(1, Ordering::Relaxed));
        self.install_trace = Some(trace.clone());
        tracing::info!(trace = %trace, app_id = id.0, "preparing install");
        let prepare = install::prepare(session, id, name, base_dir, steam_id, existing, trace);
        let future: InstallFuture = Box::pin(async move {
            InstallEnd::Prepared {
                app_id: id,
                result: Box::new(prepare.await),
            }
        });
        self.install_run = Some(InstallRun::Preparing { app_id: id, future });
        true
    }

    pub(crate) async fn on_install_end(&mut self, end: InstallEnd) {
        match end {
            InstallEnd::Prepared { app_id, result } => {
                self.install_run = None;
                match *result {
                    PrepareEnd::Ready { session, plan } => {
                        self.session = Some(session);
                        self.install_retry = None;
                        let game_dir = plan.install_dir.clone();
                        let total_bytes = plan.total_bytes;
                        tracing::info!(
                            trace = plan.trace_id.as_str(),
                            app_id = app_id.0,
                            bytes = total_bytes,
                            "install plan ready"
                        );
                        if let Some(game) = self.game_mut(app_id) {
                            game.depots = plan.depots_info.clone();
                            game.size_label = size_label(total_bytes);
                            game.size_mb = bytes_as_mb(total_bytes);
                            match &mut game.status {
                                InstallStatus::Installing { progress }
                                | InstallStatus::Verifying { progress }
                                | InstallStatus::Updating { progress } => {

                                    progress.bytes_total = total_bytes;
                                    progress.bytes_per_sec = 0;
                                }
                                _ => {}
                            }
                        }
                        self.persist_downloads();
                        if self.cancel_after_prepare == Some(app_id) {
                            self.cancel_after_prepare = None;
                            self.pause_after_prepare = None;

                            if self.restore_verify(app_id) {
                                self.emit_library().await;
                                self.emit(Event::Verified {
                                    app_id,
                                    failed: Some("The file check was cancelled.".to_string()),
                                })
                                .await;
                                self.session_step_done().await;
                                return;
                            }

                            if self.restore_update(app_id) {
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
                            self.persist_downloads();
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
                        self.install_run = Some(InstallRun::Downloading {
                            app_id,
                            future,
                            install_dir: game_dir,
                        });
                    }
                    PrepareEnd::Failed { session, message } => {
                        tracing::warn!(
                            trace = self.install_trace.as_deref().unwrap_or("-"),
                            app_id = app_id.0,
                            error = %message,
                            "install plan failed"
                        );
                        self.session = session;
                        let cancelled = self.cancel_after_prepare == Some(app_id);
                        self.cancel_after_prepare = None;
                        if cancelled {
                            self.pause_after_prepare = None;

                            if self.restore_verify(app_id) {
                                self.emit_library().await;
                                self.emit(Event::Verified {
                                    app_id,
                                    failed: Some("The file check was cancelled.".to_string()),
                                })
                                .await;
                                self.session_step_done().await;
                                return;
                            }

                            if self.restore_update(app_id) {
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
                        tracing::info!(trace = self.install_trace.as_deref().unwrap_or("-"), app_id = app_id.0, bytes = size_bytes, "download finished");
                        self.finish_install(app_id, install_dir, size_bytes).await;
                    }
                    install::DownloadEnd::Failed { message } => {
                        tracing::warn!(trace = self.install_trace.as_deref().unwrap_or("-"), app_id = app_id.0, error = %message, "download failed");
                        self.fail_install(app_id, errors::download_error(&message)).await;
                    }
                }
            }
        }
        self.install_trace = None;
        self.session_step_done().await;
    }

    pub(crate) async fn on_progress(&mut self, progress: DownloadProgress) {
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
        let total = progress.total.max(bytes);
        let speed = rate.max(0.0) as u64;
        if let Some(game) = self.game_mut(AppId(progress.app_id)) {
            match &mut game.status {
                InstallStatus::Installing { progress: shown } | InstallStatus::Updating { progress: shown } => {
                    shown.bytes_total = total;
                    shown.bytes_done = bytes;
                    shown.bytes_per_sec = speed;
                }
                InstallStatus::Verifying { progress: shown } => {
                    shown.bytes_total = total;
                    shown.bytes_done = bytes;
                }
                _ => {}
            }
        }
        let save_due = now.saturating_duration_since(self.last_download_state_save) >= DOWNLOAD_STATE_SAVE_INTERVAL;
        if save_due {
            self.last_download_state_save = now;
            self.last_progress_emit = now;
            self.persist_downloads();
            self.emit_library().await;
        } else if now.saturating_duration_since(self.last_progress_emit) >= Duration::from_millis(120) {
            self.last_progress_emit = now;
            self.emit(Event::InstallProgress {
                app_id: AppId(progress.app_id),
                bytes_done: bytes,
                bytes_total: total,
                bytes_per_sec: speed,
            })
            .await;
        }
    }

    pub(crate) async fn finish_install(&mut self, app_id: AppId, install_dir: PathBuf, size_bytes: u64) {
        self.rate = None;
        if self.install_restore.update_for(app_id) {

            self.install_restore.clear_update();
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
            self.persist_downloads();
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
        if self.install_restore.verify_for(app_id) {

            self.install_restore.clear_verify();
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
            self.persist_downloads();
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
            completed = Some(CompletedItem {
                title: game.name.clone(),
                size_label: label,
            });
        }
        if let Some(item) = completed {
            self.completed.insert(0, item);
        }
        self.persist_downloads();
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

    pub(crate) async fn fail_install(&mut self, app_id: AppId, message: String) {
        self.rate = None;
        if self.restore_verify(app_id) {

            self.emit_library().await;
            self.emit(Event::Verified { app_id, failed: Some(message) }).await;
            self.promote_next().await;
            return;
        }
        if self.restore_update(app_id) {

            self.emit_library().await;
            self.emit(Event::UpdateEnded { app_id, failed: Some(message) }).await;
            self.promote_next().await;
            return;
        }
        if let Some(game) = self.game_mut(app_id) {
            game.status = InstallStatus::Failed { message: message.clone() };
        }
        self.persist_downloads();
        self.emit_library().await;
        self.emit(Event::DownloadFailed { app_id, message }).await;
        self.promote_next().await;
    }

    pub(crate) async fn promote_next(&mut self) {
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
        self.persist_downloads();
        if Box::pin(self.start_install(id)).await {
            self.emit(Event::DownloadStarted { app_id: id }).await;
        }
    }

    pub(crate) async fn on_pause_toggle(&mut self, id: AppId) {
        let Some(game) = self.game(id) else {
            return;
        };
        match &game.status {
            InstallStatus::Installing { .. } | InstallStatus::Updating { .. } => {
                let preparing = matches!(&self.install_run, Some(run) if run.app_id() == id && matches!(run, InstallRun::Preparing { .. }));
                if preparing {

                    self.pause_after_prepare = Some(id);
                    return;
                }
                if matches!(&self.install_run, Some(run) if run.app_id() == id) {

                    self.install_run = None;
                }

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
                self.persist_downloads();
                self.emit_library().await;
            }
            InstallStatus::Paused { progress } => {

                if self.install_run.is_some() || self.games.iter().any(|other| other.status.is_downloading() && other.app_id != id) {
                    return;
                }
                let progress = progress.clone();
                let is_update = self.install_restore.update_for(id);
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

    pub(crate) async fn on_pause_all(&mut self) {
        let installing: Vec<AppId> = self
            .games
            .iter()
            .filter(|game| matches!(game.status, InstallStatus::Installing { .. } | InstallStatus::Updating { .. }))
            .map(|game| game.app_id)
            .collect();
        if !installing.is_empty() {
            for id in installing {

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

    pub(crate) async fn on_cancel_download(&mut self, id: AppId) {
        let Some(game) = self.game(id) else {
            return;
        };
        if self.install_restore.verify_for(id) {

            let preparing = matches!(&self.install_run, Some(run) if run.app_id() == id && matches!(run, InstallRun::Preparing { .. }));
            if preparing {
                self.cancel_after_prepare = Some(id);
                return;
            }
            if matches!(&self.install_run, Some(run) if run.app_id() == id) {
                self.install_run = None;
            }
            self.rate = None;
            self.restore_verify(id);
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
            && self.install_restore.update_for(id);
        if matches!(&game.status, InstallStatus::Updating { .. }) || paused_update {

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
                self.persist_downloads();
                self.emit_library().await;
                self.emit(Event::DownloadCancelled { app_id: id, was_active: false }).await;
            }
            InstallStatus::Paused { .. } => {
                let dir = self.partial_dir_for(id);
                self.remove_partial(id, dir.as_deref()).await;
            }
            InstallStatus::Installing { .. } => {
                let preparing = matches!(&self.install_run, Some(run) if run.app_id() == id && matches!(run, InstallRun::Preparing { .. }));
                if preparing {

                    self.cancel_after_prepare = Some(id);
                    return;
                }
                let game_dir = self.partial_dir_for(id);
                if matches!(&self.install_run, Some(run) if run.app_id() == id) {
                    self.install_run = None;
                }
                self.remove_partial(id, game_dir.as_deref()).await;
            }
            _ => {}
        }
    }

    pub(crate) fn partial_dir_for(&self, id: AppId) -> Option<PathBuf> {
        if let Some(InstallRun::Downloading { app_id, install_dir, .. }) = &self.install_run {
            if *app_id == id {
                return Some(install_dir.clone());
            }
        }
        let base = std::path::Path::new(&self.install_dir);
        if let Ok(entries) = std::fs::read_dir(base) {
            for entry in entries.flatten() {
                let dir = entry.path();
                if !dir.is_dir() {
                    continue;
                }
                let state = InstallState::load(&dir.join(".rustysteam-state.json")).unwrap_or_default();
                if state.depots.values().any(|depot| depot.app_id == id.0) {
                    return Some(dir);
                }
            }
        }
        self.game(id)
            .map(|game| base.join(installed::game_dir_name(&game.name, id.0)))
    }

    pub(crate) async fn remove_partial(&mut self, id: AppId, game_dir: Option<&Path>) {
        self.rate = None;
        let base = PathBuf::from(&self.install_dir);
        let dir = game_dir
            .map(Path::to_path_buf)
            .or_else(|| self.partial_dir_for(id));
        let _ = installed::remove_install(&base, id.0, dir.as_deref());
        if let Some(game) = self.game_mut(id) {
            game.status = InstallStatus::NotInstalled;
            game.size_label = "—".to_string();
        }
        self.persist_downloads();
        self.emit_library().await;
        self.emit(Event::DownloadCancelled { app_id: id, was_active: true }).await;
        self.promote_next().await;
    }

    pub(crate) async fn on_uninstall(&mut self, id: AppId) {
        let Some(game) = self.game(id) else {
            return;
        };
        if !game.status.is_installed_or_better() {
            return;
        }

        if self.launching.is_some() {
            return;
        }
        let base = PathBuf::from(&self.install_dir);
        let dir = match &game.status {
            InstallStatus::Installed { install_dir, .. } => Some(install_dir.clone()),
            _ => self.running.as_ref().map(|running| running.session.install_dir.clone()),
        };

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
        self.persist_downloads();
        self.emit_library().await;
        self.emit(Event::Uninstalled { app_id: id }).await;
    }

    pub(crate) async fn on_launch(&mut self, id: AppId) {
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

                self.pending_launch = Some(id);
                return;
            }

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

        let info = game_session.clone();
        let future: LaunchFuture = Box::pin(async move {
            let http = crate::http_client();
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

    pub(crate) async fn on_launch_end(&mut self, end: LaunchEnd) {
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

    pub(crate) async fn on_stop(&mut self, id: AppId) {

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

    pub(crate) fn stop_running_process(&mut self) {
        let Some(mut running) = self.running.take() else {
            return;
        };
        let _ = running.child.kill();
        let _ = running.child.wait();
        self.restore_installed(running.session);
    }

    pub(crate) fn kill_running(&mut self) {
        if let Some(mut running) = self.running.take() {
            let _ = running.child.kill();
            let _ = running.child.wait();
        }
    }

    pub(crate) fn restore_installed(&mut self, session: GameSession) {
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

    pub(crate) async fn on_set_install_dir(&mut self, dir: String) {
        if self.install_run.is_some()
            || self.games.iter().any(|game| {
                game.status.is_downloading() || game.status.is_verifying()
            })
        {
            self.emit(Event::InstallDirFailed {
                message: "Finish or cancel active downloads before changing the install folder.".to_string(),
            })
            .await;
            return;
        }
        let dir = match settings::validate_install_dir(&dir, &self.games) {
            Ok(dir) => dir,
            Err(message) => {
                self.emit(Event::InstallDirFailed { message }).await;
                return;
            }
        };
        self.install_dir = dir.clone();
        self.save_settings();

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
        self.persist_downloads();
        self.updates.clear();
        self.emit_library().await;
        self.emit(Event::InstallDirChanged).await;
        self.request_update_check().await;
    }

    pub(crate) async fn tick_running(&mut self) {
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
}
