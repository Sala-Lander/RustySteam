use std::collections::{HashMap, HashSet};

use steam_content::PicsError;
use steam_protos::{CPlayerGetOwnedGamesRequest, CPlayerGetOwnedGamesResponse};
use steam_session::{LoggedOnSession, SessionError};

use crate::installed::InstalledOnDisk;
use crate::model::{size_label, AppId, Game, InstallStatus};

pub fn session_dead(error: &SessionError) -> bool {
    !matches!(error, SessionError::ServiceMethodFailed { .. })
}

pub fn pics_dead(error: &PicsError) -> bool {
    match error {
        PicsError::Session(error) => session_dead(error),
        _ => false,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OwnedGame {
    pub app_id: u32,
    pub name: String,
    pub playtime_minutes: i32,
    pub last_played_unix: u32,
}

pub async fn fetch_owned(session: &mut LoggedOnSession, steam_id: u64) -> Result<Vec<OwnedGame>, SessionError> {
    let request = CPlayerGetOwnedGamesRequest {
        steamid: Some(steam_id),
        include_appinfo: Some(true),

        include_played_free_games: Some(true),
        include_all_free_games: Some(true),
        include_free_sub: Some(true),

        include_family_licenses: Some(true),
        skip_unvetted_apps: Some(false),
        language: Some("english".to_string()),
        include_extended_appinfo: Some(true),
        ..Default::default()
    };
    let response: CPlayerGetOwnedGamesResponse = session.call_service_method("Player.GetOwnedGames#1", &request).await?;

    let mut owned: Vec<OwnedGame> = response
        .games
        .into_iter()
        .filter_map(|game| {
            let app_id = game.appid?;
            if app_id <= 0 {
                return None;
            }
            let name = game
                .name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| format!("App {app_id}"));
            Some(OwnedGame {
                app_id: app_id as u32,
                name: name.trim().to_string(),
                playtime_minutes: game.playtime_forever.unwrap_or(0),
                last_played_unix: game.rtime_last_played.unwrap_or(0),
            })
        })
        .collect();
    owned.sort_by_cached_key(|game| (game.name.to_lowercase(), game.app_id));
    owned.dedup_by_key(|game| game.app_id);
    Ok(owned)
}

pub fn format_playtime(minutes: i32) -> String {
    if minutes <= 0 {
        return "—".to_string();
    }
    if minutes < 60 {
        return format!("{minutes} min");
    }
    let hours = minutes / 60;
    let rest = minutes % 60;
    if rest == 0 {
        format!("{hours} hr")
    } else {
        format!("{hours} hr {rest} min")
    }
}

pub fn format_last_played(unix: u32, now_unix: u64) -> String {
    if unix == 0 {
        return "—".to_string();
    }
    let then = unix as u64;
    if then >= now_unix {
        return "Today".to_string();
    }
    let days = (now_unix - then) / 86_400;
    match days {
        0 => "Today".to_string(),
        1 => "Yesterday".to_string(),
        days => format!("{days} days ago"),
    }
}

fn metadata_time(meta: &std::fs::Metadata) -> u64 {
    meta.created()
        .or_else(|_| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn install_time(dir: &std::path::Path) -> u64 {
    let state = dir.join(".rustysteam-state.json");
    if let Ok(meta) = std::fs::metadata(&state) {
        let time = metadata_time(&meta);
        if time != 0 {
            return time;
        }
    }
    std::fs::metadata(dir).map(|meta| metadata_time(&meta)).unwrap_or(0)
}

pub fn build_games(
    owned: &[OwnedGame],
    installed: &HashMap<u32, InstalledOnDisk>,
    art: &HashMap<u32, (String, String)>,
    now_unix: u64,
) -> Vec<Game> {
    let mut games: Vec<Game> = owned
        .iter()
        .map(|game| {
            let (status, label, installed_unix) = match installed.get(&game.app_id) {
                Some(on_disk) => (
                    InstallStatus::Installed {
                        install_dir: on_disk.install_dir.clone(),
                        size_on_disk_bytes: on_disk.size_bytes,
                    },
                    size_label(on_disk.size_bytes),
                    install_time(&on_disk.install_dir),
                ),
                None => (InstallStatus::NotInstalled, "—".to_string(), 0),
            };
            let (cover_path, hero_path) = match art.get(&game.app_id) {
                Some((cover, hero)) => (Some(cover.clone()), Some(hero.clone())),
                None => (None, None),
            };
            Game {
                app_id: AppId(game.app_id),
                name: game.name.clone(),
                kind: "Game".to_string(),
                developer: String::new(),
                genre: String::new(),
                description: String::new(),
                size_mb: 0.0,
                size_label: label,
                playtime: format_playtime(game.playtime_minutes),
                last_played: format_last_played(game.last_played_unix, now_unix),
                last_played_unix: game.last_played_unix as u64,
                playtime_minutes: game.playtime_minutes,
                installed_unix,
                depots: Vec::new(),
                depots_intro: None,
                cover_path,
                hero_path,
                launch_options: String::new(),
                status,
            }
        })
        .collect();

    let owned_ids: HashSet<u32> = owned.iter().map(|game| game.app_id).collect();
    for (app_id, on_disk) in installed {
        if owned_ids.contains(app_id) {
            continue;
        }
        let name = on_disk.name.trim();
        if name.is_empty() {
            continue;
        }
        let (cover_path, hero_path) = match art.get(app_id) {
            Some((cover, hero)) => (Some(cover.clone()), Some(hero.clone())),
            None => (None, None),
        };
        games.push(Game {
            app_id: AppId(*app_id),
            name: name.to_string(),
            kind: "Game".to_string(),
            developer: String::new(),
            genre: String::new(),
            description: String::new(),
            size_mb: 0.0,
            size_label: size_label(on_disk.size_bytes),
            playtime: "—".to_string(),
            last_played: "—".to_string(),
            last_played_unix: 0,
            playtime_minutes: 0,
            installed_unix: install_time(&on_disk.install_dir),
            depots: Vec::new(),
            depots_intro: None,
            cover_path,
            hero_path,
            launch_options: String::new(),
            status: InstallStatus::Installed {
                install_dir: on_disk.install_dir.clone(),
                size_on_disk_bytes: on_disk.size_bytes,
            },
        });
    }
    games.sort_by_cached_key(|game| (game.name.to_lowercase(), game.app_id.0));
    games
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

use super::*;

impl Actor {

    pub(crate) fn request_library_rebuild(&mut self) {
        self.rebuild_library_pending = true;
        self.start_rebuild_refresh();
    }

    pub(crate) fn start_rebuild_refresh(&mut self) {
        if !self.rebuild_library_pending || self.refresh_task.is_some() || self.session.is_none() {
            return;
        }
        self.rebuild_library_pending = false;
        self.owned_retry_pending = false;
        self.start_refresh_inner(true);
    }

    pub(crate) async fn on_steam_link_check(&mut self, app_id: AppId) {
        let steamworks = match self.game(app_id).map(|game| &game.status) {
            Some(InstallStatus::Installed { install_dir, .. }) => installed::uses_steam_api(install_dir),
            _ => false,
        };
        self.emit(Event::SteamLink { app_id, steamworks }).await;
    }

    pub(crate) async fn on_launch_via_steam(&mut self, app_id: AppId) {
        let failed = match self.game(app_id).map(|game| &game.status) {
            Some(InstallStatus::Installed { .. }) => installed::launch_via_steam(app_id.0).err(),
            Some(InstallStatus::Running | InstallStatus::Launching) => Some("Stop the game first.".to_string()),
            _ => Some("Install the game first.".to_string()),
        };
        self.emit(Event::SteamLaunch { app_id, failed }).await;
    }

    pub(crate) fn build_library(&mut self, owned: &[OwnedGame], owned_complete: bool) {
        let base = PathBuf::from(&self.install_dir);

        for info in installed::scan(&base).values() {
            steam_install::recover_update_transaction(&info.install_dir);
        }
        steam_workshop::recover_content_backups(&base);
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
        self.details_tried.clear();
        for game in &mut self.games {
            if let Some(options) = self.launch_options.get(&game.app_id.0) {
                game.launch_options = options.clone();
            }
        }
        if !owned_complete {
            tracing::warn!("owned-games list unavailable; keeping saved download state untouched");
            return;
        }

        let saved = self.load_saved_downloads();
        let mut restored_update = None;
        saved.apply(&mut self.games, &mut self.queue, &mut restored_update);
        self.install_restore.clear_update();
        if let Some(op) = restored_update {

            self.updates.insert(op.app_id);
            self.install_restore.set_update(op);
        }
        self.persist_downloads();
    }

    pub(crate) fn on_request_art(&mut self, ids: Vec<AppId>) {
        for id in ids {
            if self.art_attempted.contains(&id) || self.art_queue.len() >= 128 {
                continue;
            }
            let Some(game) = self.game(id) else {
                continue;
            };
            if game.cover_path.is_some() && game.hero_path.is_some() {
                continue;
            }
            self.art_attempted.insert(id);
            self.art_queue.push_back(id);
        }
        self.start_art_job();
    }

    pub(crate) fn start_art_job(&mut self) {
        if self.art_task.is_some() {
            return;
        }
        let batch: Vec<AppId> = (0..16).filter_map(|_| self.art_queue.pop_front()).collect();
        if batch.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let cache = paths::art_cache_dir();
        let http = self.art_http.clone();
        self.art_task = Some(Box::pin(async move {
            const ART_WORKERS: usize = 4;
            let mut set = tokio::task::JoinSet::new();
            for app_id in batch {
                if set.len() >= ART_WORKERS {
                    let _ = set.join_next().await;
                }
                let http = http.clone();
                let cache = cache.clone();
                let tx = tx.clone();
                set.spawn(async move {
                    if let Some((cover, hero)) = art::fetch_art(&http, &cache, app_id).await {
                        let _ = tx.send((app_id, cover, hero));
                    }
                });
            }
            while set.join_next().await.is_some() {}
        }));
        self.art_rx = Some(rx);
    }

    pub(crate) async fn on_art(&mut self, message: Option<ArtMsg>) {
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
                self.start_art_job();
            }
        }
    }

    pub(crate) async fn on_request_details(&mut self, id: AppId) {
        let Some(game) = self.game(id) else {
            return;
        };
        if !game.developer.is_empty() || !game.genre.is_empty() || !game.description.is_empty() {
            return;
        }
        if self.details_requested.contains(&id) || self.details_task.is_some() || self.details_tried.contains(&id) {
            return;
        }
        self.details_tried.insert(id);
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
        let http = self.art_http.clone();
        self.details_task = Some(Box::pin(async move {
            let found = details::fetch(&http, &cache, id).await;
            let _ = tx.send((id, found));
        }));
        self.details_rx = Some(rx);
    }

    pub(crate) async fn on_details(&mut self, message: Option<DetailsMsg>) {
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

    pub(crate) fn start_refresh(&mut self) {
        self.start_refresh_inner(false);
    }

    pub(crate) fn start_refresh_inner(&mut self, rebuild: bool) {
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
                    rebuild,
                },
                Err(error) => RefreshEnd {
                    session,
                    owned: None,
                    dead: library::session_dead(&error),
                    rebuild,
                },
            }
        }));
    }

    pub(crate) fn merge_playtime(&mut self, owned: &[OwnedGame]) -> bool {
        let now = library::unix_now();
        let mut changed = false;
        let by_id: HashMap<AppId, &OwnedGame> = owned.iter().map(|item| (AppId(item.app_id), item)).collect();
        for game in &mut self.games {
            let Some(item) = by_id.get(&game.app_id) else {
                continue;
            };
            let playtime = library::format_playtime(item.playtime_minutes);
            let last_played = library::format_last_played(item.last_played_unix, now);
            if game.playtime != playtime
                || game.last_played != last_played
                || game.playtime_minutes != item.playtime_minutes
                || game.last_played_unix != item.last_played_unix as u64
            {
                game.playtime = playtime;
                game.last_played = last_played;
                game.playtime_minutes = item.playtime_minutes;
                game.last_played_unix = item.last_played_unix as u64;
                changed = true;
            }
        }
        changed
    }

    pub(crate) async fn on_refresh(&mut self, end: RefreshEnd) {
        self.refresh_task = None;
        if end.dead {

            if end.rebuild {
                self.rebuild_library_pending = true;
            }
            self.on_dead_connection();
            return;
        }
        self.session = Some(end.session);
        self.last_library_refresh = Instant::now();
        let mut rebuilt = false;
        let library_changed = match end.owned.as_deref() {
            Some(owned) if end.rebuild => {

                self.build_library(owned, true);
                self.owned_retry_pending = false;
                rebuilt = true;
                if let Some(running) = &self.running {
                    if let Some(game) = self.game_mut(running.session.app_id) {
                        game.status = InstallStatus::Running;
                    }
                }
                let keep_updates: Vec<AppId> = self
                    .updates
                    .iter()
                    .copied()
                    .filter(|id| self.update_mark_allowed(*id))
                    .collect();
                self.updates.retain(|id| keep_updates.contains(id));
                true
            }
            Some(owned) => self.merge_playtime(owned),
            None => {
                if end.rebuild {

                    self.owned_retry_pending = true;
                }
                false
            }
        };
        let friends_changed = self.drain_session_pushes();
        if library_changed {
            self.emit_library().await;
        }
        if friends_changed {
            self.emit_friends().await;
        }
        if rebuilt {

            self.resume_restored_downloads().await;
        }

        self.resume_pending().await;
    }

    pub(crate) async fn on_clear_cache(&mut self) {
        let art_dir = paths::art_cache_dir();
        let details_dir = paths::details_cache_dir();
        let icons_dir = paths::achievement_icon_dir();

        self.store_images_requested.clear();
        let store_bytes = steam_store::clear_cache().await;
        let bytes = settings::dir_size(&art_dir) + settings::dir_size(&details_dir) + settings::dir_size(&icons_dir) + store_bytes;
        settings::remove_dir_contents(&art_dir);
        settings::remove_dir_contents(&details_dir);
        settings::remove_dir_contents(&icons_dir);
        self.art_task = None;
        self.art_rx = None;
        self.art_queue.clear();
        self.art_attempted.clear();
        for game in &mut self.games {
            game.cover_path = None;
            game.hero_path = None;
        }
        self.emit_library().await;

        let mut snapshots = Vec::new();
        for snapshot in self.ach_snapshots.values_mut() {
            for achievement in &mut snapshot.achievements {
                achievement.icon_path = None;
                achievement.icon_gray_path = None;
            }
            snapshots.push(snapshot.clone());
        }
        for snapshot in snapshots {
            self.emit(Event::Achievements(snapshot)).await;
        }
        self.emit(Event::CacheCleared { bytes }).await;
    }
}

pub(crate) type ArtFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

pub(crate) type DetailsFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

pub(crate) type RefreshFuture = Pin<Box<dyn Future<Output = RefreshEnd> + Send>>;

pub(crate) type ArtMsg = (AppId, String, String);

pub(crate) type DetailsMsg = (AppId, Option<GameDetails>);

pub(crate) struct RefreshEnd {
    session: LoggedOnSession,
    owned: Option<Vec<OwnedGame>>,

    dead: bool,

    rebuild: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_playtime() {
        assert_eq!(format_playtime(0), "—");
        assert_eq!(format_playtime(45), "45 min");
        assert_eq!(format_playtime(120), "2 hr");
        assert_eq!(format_playtime(200), "3 hr 20 min");
    }

    #[test]
    fn formats_last_played() {
        let now = 1_700_000_000;
        assert_eq!(format_last_played(0, now), "—");
        assert_eq!(format_last_played((now - 100) as u32, now), "Today");
        assert_eq!(format_last_played((now - 86_400 - 10) as u32, now), "Yesterday");
        assert_eq!(format_last_played((now - 3 * 86_400) as u32, now), "3 days ago");
    }

    #[test]
    fn session_timeout_is_a_dead_connection() {
        assert!(session_dead(&SessionError::Timeout));
        assert!(!session_dead(&SessionError::ServiceMethodFailed {
            job_name: "Player.GetOwnedGames#1".to_string(),
            eresult: 2,
            error_message: None,
        }));
    }

    fn owned(id: u32, name: &str) -> OwnedGame {
        OwnedGame {
            app_id: id,
            name: name.to_string(),
            playtime_minutes: 0,
            last_played_unix: 0,
        }
    }

    fn write_manifest(base: &std::path::Path, app_id: u32, folder: &str) {
        std::fs::create_dir_all(base.join(folder)).unwrap();
        let text = format!(
            r#""AppState"
{{
    "appid" "{app_id}"
    "name" "Game {app_id}"
    "installdir" "{folder}"
    "SizeOnDisk" "1000"
    "buildid" "55"
}}
"#
        );
        std::fs::write(installed::acf_path(base, app_id), text).unwrap();
    }

    #[tokio::test]
    async fn failed_owned_fetch_keeps_saved_queue_until_next_success() {
        use crate::download_state::{self, SavedDownload, SavedDownloadState, SavedDownloads};

        let temp = tempfile::tempdir().unwrap();
        let state_path = temp.path().join("downloads.json");
        let saved = SavedDownloads {
            queue: vec![102],
            items: vec![
                SavedDownload {
                    app_id: 101,
                    state: SavedDownloadState::Installing {
                        bytes_done: 10,
                        bytes_total: 100,
                    },
                },
                SavedDownload {
                    app_id: 102,
                    state: SavedDownloadState::Queued,
                },
            ],
        };
        assert!(download_state::save_to(&state_path, &saved));

        let (tx, _rx) = mpsc::channel(16);
        let mut actor = crate::Actor::new(tx);
        actor.install_dir = temp.path().join("games").to_string_lossy().into_owned();
        actor.downloads_state_path = Some(state_path.clone());

        actor.build_library(&[], false);
        assert!(actor.games.is_empty());
        assert_eq!(download_state::load_from(&state_path), saved);

        let owned = [owned(101, "Game 101"), owned(102, "Game 102")];
        actor.build_library(&owned, true);
        assert_eq!(actor.queue, vec![AppId(102)]);
        assert!(matches!(
            actor.game(AppId(101)).map(|game| &game.status),
            Some(InstallStatus::Installing { .. })
        ));
        assert!(matches!(
            actor.game(AppId(102)).map(|game| &game.status),
            Some(InstallStatus::Queued)
        ));
        assert_eq!(download_state::load_from(&state_path), saved);
    }

    #[tokio::test]
    async fn restored_update_keeps_marker_after_update_check() {
        use crate::download_state::{self, SavedDownload, SavedDownloadState, SavedDownloads, SavedUpdateBase};

        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("library");
        write_manifest(&base, 7, "Game7");
        let game_dir = base.join("Game7");
        let state_path = temp.path().join("downloads.json");
        let saved = SavedDownloads {
            queue: Vec::new(),
            items: vec![SavedDownload {
                app_id: 7,
                state: SavedDownloadState::Updating {
                    bytes_done: 50,
                    bytes_total: 100,
                    base: SavedUpdateBase {
                        install_dir: game_dir.clone(),
                        size_bytes: 1000,
                    },
                },
            }],
        };
        assert!(download_state::save_to(&state_path, &saved));

        let (tx, _rx) = mpsc::channel(16);
        let mut actor = crate::Actor::new(tx);
        actor.install_dir = base.to_string_lossy().into_owned();
        actor.downloads_state_path = Some(state_path);
        actor.build_library(&[owned(7, "Game 7")], true);

        assert!(matches!(
            actor.game(AppId(7)).map(|game| &game.status),
            Some(InstallStatus::Updating { .. })
        ));
        assert_eq!(
            actor.install_restore.update(),
            Some(&RestoredInstall { app_id: AppId(7), install_dir: game_dir, size_bytes: 1000 })
        );
        assert!(actor.updates.contains(&AppId(7)));

        let (changed, fresh) = actor.reconcile_update_marks(Vec::new());
        assert!(!changed);
        assert!(fresh.is_empty());
        assert!(actor.updates.contains(&AppId(7)));
    }
}
