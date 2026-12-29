use super::*;

impl Actor {

    pub(crate) async fn on_command(&mut self, command: Command) {

        if self.read_only {
            if let Some(refusal) = read_only_refusal(&command) {
                tracing::info!("blocked by read-only mode");
                self.emit(refusal).await;
                return;
            }
        }
        tracing::debug!("command received");
        match command {
            Command::Login { account, password, remember } => self.on_login(account, password, remember).await,
            Command::LoginQr { remember } => self.on_login_qr(remember).await,
            Command::QrRemember(remember) => self.on_qr_remember(remember),
            Command::SubmitGuard { code } => self.on_submit_guard(code).await,
            Command::CancelLogin => self.on_cancel_login().await,
            Command::SignOut => self.on_sign_out().await,
            Command::SetRememberSession(value) => self.on_set_remember(value).await,
            Command::RequestDetails { app_id } => self.on_request_details(app_id).await,
            Command::RequestArt { app_ids } => self.on_request_art(app_ids),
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
                self.save_settings();
            }
            Command::SetAccent(accent) => {
                if let Some(key) = settings::accent_key(&accent) {
                    self.accent = key.to_string();
                    self.save_settings();
                }
            }
            Command::SetStoreCountry(country) => {
                if let Some(code) = steam_store::set_country(&country) {
                    self.store_country = code.to_string();
                    self.save_settings();
                    self.pending_store_http.clear();
                    self.store_http_task = None;
                    self.emit(Event::StoreCountryChanged { country: code.to_string() }).await;
                }
            }
            Command::SetSpeedSchedule(schedule) => {
                self.speed_schedule = schedule;
                self.apply_speed_limit();
                self.save_settings();
            }
            Command::SetPresence(presence) => {
                self.presence = presence;
                self.save_settings();
                self.apply_presence().await;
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
            Command::SetReadOnly { enabled } => {
                self.read_only = enabled;
                self.save_settings();
            }
            Command::SetCmNetwork { proxy, direct_cidrs } => {
                self.on_set_cm_network(proxy, direct_cidrs).await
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
            Command::ScreenshotsOverview => {
                let account_id = self
                    .account
                    .as_ref()
                    .map(|account| account_id_from_steam_id(account.steam_id))
                    .unwrap_or(0);
                let known: std::collections::HashSet<u32> = self.games.iter().map(|game| game.app_id.0).collect();
                let items = screenshots::list_overview(&known, account_id);
                self.emit(Event::ScreenshotsOverview(items)).await;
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
}

pub(crate) fn read_only_refusal(command: &Command) -> Option<Event> {
    let message = || READ_ONLY_MESSAGE.to_string();
    match command {
        Command::StoreWishlistAdd { app_id } | Command::StoreWishlistRemove { app_id } => {
            Some(Event::Store(StoreEvent::WishlistFailed {
                app_id: Some(*app_id),
                message: message(),
            }))
        }
        Command::StoreClaimFree { app_id } => Some(Event::Store(StoreEvent::FreeLicense {
            app_id: *app_id,
            granted: false,
            failed: Some(message()),
        })),
        Command::StoreRegisterKey { .. } => Some(Event::Store(StoreEvent::RegisterKey {
            success: false,
            message: message(),
        })),
        Command::WorkshopSubscribe { app_id, item_id } => {
            Some(Event::Workshop(WorkshopEvent::Subscription {
                app_id: app_id.0,
                item_id: *item_id,
                subscribed: false,
                failed: Some(message()),
            }))
        }
        Command::WorkshopUnsubscribe { app_id, item_id } => {
            Some(Event::Workshop(WorkshopEvent::Subscription {
                app_id: app_id.0,
                item_id: *item_id,
                subscribed: true,
                failed: Some(message()),
            }))
        }
        Command::WorkshopCollectionSubscribe { app_id, item_id } => {
            Some(Event::Workshop(WorkshopEvent::CollectionSubscribed {
                app_id: app_id.0,
                item_id: *item_id,
                failed: Some(message()),
            }))
        }
        Command::WorkshopPostComment { item_id, .. } => {
            Some(Event::Workshop(WorkshopEvent::CommentPosted {
                item_id: *item_id,
                failed: Some(message()),
            }))
        }
        Command::WorkshopVote { item_id, vote_up } => Some(Event::Workshop(WorkshopEvent::Voted {
            item_id: *item_id,
            vote_up: *vote_up,
            failed: Some(message()),
        })),

        Command::ChatSend { friend_id, .. } => Some(Event::ChatFailed {
            friend_id: *friend_id,
            message: message(),
        }),
        Command::FriendBlock { friend_id } => Some(Event::Blocked {
            friend_id: *friend_id,
            blocked: false,
            failed: Some(message()),
        }),
        Command::FriendUnblock { friend_id } => Some(Event::Blocked {
            friend_id: *friend_id,
            blocked: true,
            failed: Some(message()),
        }),
        Command::GroupCreate { .. } => Some(Event::GroupFailed {
            group_id: None,
            message: message(),
        }),
        Command::GroupSend { group_id, .. }
        | Command::GroupInvite { group_id, .. }
        | Command::GroupLeave { group_id } => Some(Event::GroupFailed {
            group_id: Some(*group_id),
            message: message(),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_only_refusal_blocks_account_and_social_changes_but_not_reading() {
        let blocked = [
            Command::ChatSend { friend_id: 1, text: "hi".into() },
            Command::FriendBlock { friend_id: 1 },
            Command::FriendUnblock { friend_id: 1 },
            Command::GroupCreate { name: "g".into(), friends: vec![1] },
            Command::GroupSend { group_id: 5, text: "hi".into() },
            Command::GroupInvite { group_id: 5, friend_id: 1 },
            Command::GroupLeave { group_id: 5 },
            Command::StoreWishlistAdd { app_id: 10 },
            Command::StoreClaimFree { app_id: 10 },
            Command::StoreRegisterKey { key: "abc".into() },
            Command::WorkshopSubscribe { app_id: AppId(10), item_id: 20 },
            Command::WorkshopVote { item_id: 20, vote_up: true },
            Command::WorkshopPostComment { item_id: 20, text: "hi".into() },
        ];
        for command in blocked {
            assert!(read_only_refusal(&command).is_some(), "{command:?} must be refused");
        }
        let allowed = [
            Command::PauseAllToggle,
            Command::ChatOpen { friend_id: 1 },
            Command::GroupOpen { group_id: 5 },
            Command::CloudSync { app_id: AppId(10), conflicts: ConflictChoice::KeepNewest },
            Command::SetPresence(PlayerPresence::Away),
            Command::SetSpeedLimit(SpeedLimit::from_mbps(10)),
        ];
        for command in allowed {
            assert!(read_only_refusal(&command).is_none(), "{command:?} must stay allowed");
        }
    }
}
