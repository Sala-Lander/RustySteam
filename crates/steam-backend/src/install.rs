use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use steam_content::cdn_directory;
use steam_content::{get_app_info, get_depot_decryption_key, public_manifest_gid, ContentClient, DepotKeyError, DepotManifest};
use steam_install::{
    install_depot, install_depot_staged, AcfDepot, AppManifestInfo, InstallRequest, InstallState,
    UpdateTransaction,
};
use steam_protos::CContentServerDirectoryServerInfo;
use steam_session::{LoggedOnSession, SessionError};
use steam_vdf::Vdf;
use tokio::sync::mpsc;

use crate::download_state;
use crate::library::unix_now;
use crate::model::{size_label, AppId, DepotInfo};

const DOWNLOAD_STATE_SAVE_INTERVAL: Duration = Duration::from_secs(2);

mod actor;
mod download;
mod prepare;

pub use download::*;
pub use prepare::*;

use super::*;

pub(crate) type InstallFuture = Pin<Box<dyn Future<Output = InstallEnd> + Send>>;

pub(crate) type LaunchFuture = Pin<Box<dyn Future<Output = LaunchEnd> + Send>>;

pub(crate) type UpdateCheckFuture = Pin<Box<dyn Future<Output = UpdateCheckEnd> + Send>>;

pub(crate) struct UpdateCheckEnd {
    session: Option<LoggedOnSession>,
    updates: Vec<AppId>,
    dead: bool,
}

pub(crate) enum InstallEnd {
    Prepared { app_id: AppId, result: Box<PrepareEnd> },
    Downloaded { app_id: AppId, result: install::DownloadEnd },
}

pub(crate) enum LaunchEnd {
    Started {
        session: LoggedOnSession,
        game: GameSession,
        child: Child,
    },
    Failed {
        app_id: AppId,
        game: Option<GameSession>,
        session: Option<LoggedOnSession>,
        message: String,
    },
}

pub(crate) struct RunningGame {
    pub(crate) session: GameSession,
    pub(crate) child: Child,
}

pub(crate) enum InstallRun {
    Preparing {
        app_id: AppId,
        future: InstallFuture,
    },
    Downloading {
        app_id: AppId,
        future: InstallFuture,

        install_dir: PathBuf,
    },
}

impl InstallRun {
    pub(crate) fn app_id(&self) -> AppId {
        match self {
            InstallRun::Preparing { app_id, .. } | InstallRun::Downloading { app_id, .. } => *app_id,
        }
    }

    pub(crate) fn future_mut(&mut self) -> &mut InstallFuture {
        match self {
            InstallRun::Preparing { future, .. } | InstallRun::Downloading { future, .. } => future,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct GameSession {
    pub(crate) app_id: AppId,
    pub(crate) install_dir: PathBuf,
    pub(crate) size_bytes: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Game, InstallStatus, Progress, SpeedLimit};

    fn write_manifest(base: &Path, app_id: u32, folder: &str, depots: &[(u32, u64)]) {
        std::fs::create_dir_all(base.join(folder)).unwrap();
        let mut text = format!(
            "\"AppState\"\n{{\n    \"appid\" \"{app_id}\"\n    \"name\" \"Game {app_id}\"\n    \"installdir\" \"{folder}\"\n    \"SizeOnDisk\" \"1000\"\n    \"buildid\" \"55\"\n    \"InstalledDepots\"\n    {{\n"
        );
        for (depot, manifest) in depots {
            text.push_str(&format!(
                "        \"{depot}\"\n        {{\n            \"manifest\" \"{manifest}\"\n            \"size\" \"100\"\n        }}\n"
            ));
        }
        text.push_str("    }\n}\n");
        std::fs::write(installed::acf_path(base, app_id), text).unwrap();
    }

    fn test_actor() -> Actor {
        let (tx, _rx) = mpsc::channel(16);
        Actor::new(tx)
    }

    fn game(id: u32, status: InstallStatus) -> Game {
        Game {
            app_id: AppId(id),
            name: format!("Game {id}"),
            kind: "Game".to_string(),
            developer: String::new(),
            genre: String::new(),
            description: String::new(),
            size_mb: 0.0,
            size_label: "—".to_string(),
            playtime: "—".to_string(),
            last_played: "—".to_string(),
            last_played_unix: 0,
            playtime_minutes: 0,
            installed_unix: 0,
            depots: Vec::new(),
            depots_intro: None,
            cover_path: None,
            hero_path: None,
            launch_options: String::new(),
            status,
        }
    }

    #[tokio::test]
    async fn verify_uses_existing_dir_and_the_acf_next_to_it() {
        let temp = tempfile::tempdir().unwrap();
        let wrong_base = temp.path().join("wrong");
        std::fs::create_dir_all(&wrong_base).unwrap();
        let custom_base = temp.path().join("custom");
        write_manifest(&custom_base, 123, "Game123", &[(10, 777)]);
        let game_dir = custom_base.join("Game123");

        let mut actor = test_actor();
        actor.install_dir = wrong_base.to_string_lossy().into_owned();
        actor.games.push(game(
            123,
            InstallStatus::Verifying {
                progress: Progress {
                    bytes_done: 0,
                    bytes_total: 100,
                    bytes_per_sec: 0,
                },
            },
        ));
        actor.install_restore.set_verify(RestoredInstall {
            app_id: AppId(123),
            install_dir: game_dir.clone(),
            size_bytes: 1000,
        });

        let existing = actor.existing_install_for(AppId(123)).expect("verify must reuse the installed copy");
        assert_eq!(existing.install_dir, game_dir);
        assert_eq!(existing.depots, vec![(10, 777)]);
    }

    #[tokio::test]
    async fn update_uses_existing_dir_and_the_acf_next_to_it() {
        let temp = tempfile::tempdir().unwrap();
        let wrong_base = temp.path().join("wrong");
        std::fs::create_dir_all(&wrong_base).unwrap();
        let custom_base = temp.path().join("custom");
        write_manifest(&custom_base, 456, "Game456", &[(20, 888)]);
        let game_dir = custom_base.join("Game456");

        let mut actor = test_actor();
        actor.install_dir = wrong_base.to_string_lossy().into_owned();
        actor.install_restore.set_update(RestoredInstall {
            app_id: AppId(456),
            install_dir: game_dir.clone(),
            size_bytes: 1000,
        });

        let existing = actor.existing_install_for(AppId(456)).expect("update must reuse the installed copy");
        assert_eq!(existing.install_dir, game_dir);
        assert_eq!(existing.depots, vec![(20, 888)]);
    }

    #[tokio::test]
    async fn cancel_finds_a_partial_folder_through_its_state_file() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();

        let partial = base.join("Steam Name");
        std::fs::create_dir_all(&partial).unwrap();
        let mut state = InstallState::default();
        state.record_install(10, 77, 5, partial.clone());
        state.save(&partial.join(".rustysteam-state.json")).unwrap();

        let mut actor = test_actor();
        actor.install_dir = base.to_string_lossy().into_owned();
        actor.games.push(game(77, InstallStatus::NotInstalled));
        assert_eq!(actor.partial_dir_for(AppId(77)), Some(partial));

        assert_eq!(
            actor.partial_dir_for(AppId(78)),
            None
        );
        actor.games.push(game(78, InstallStatus::NotInstalled));
        assert_eq!(
            actor.partial_dir_for(AppId(78)),
            Some(base.join("Game 78"))
        );
    }

    #[tokio::test]
    async fn restored_paused_update_keeps_marker_until_update_ends() {
        let mut actor = test_actor();
        let install_dir = PathBuf::from("/games/Game7");
        actor.games.push(game(
            7,
            InstallStatus::Paused {
                progress: Progress {
                    bytes_done: 25,
                    bytes_total: 100,
                    bytes_per_sec: 0,
                },
            },
        ));
        actor.install_restore.set_update(RestoredInstall {
            app_id: AppId(7),
            install_dir: install_dir.clone(),
            size_bytes: 1000,
        });
        actor.updates.insert(AppId(7));

        let (changed, fresh) = actor.reconcile_update_marks(Vec::new());
        assert!(!changed);
        assert!(fresh.is_empty());
        assert!(actor.updates.contains(&AppId(7)));

        actor.install_restore.clear_update();
        if let Some(game) = actor.game_mut(AppId(7)) {
            game.status = InstallStatus::Installed {
                install_dir,
                size_on_disk_bytes: 1000,
            };
        }
        let (changed, _) = actor.reconcile_update_marks(Vec::new());
        assert!(changed);
        assert!(!actor.updates.contains(&AppId(7)));
    }

    #[tokio::test]
    async fn chosen_install_dir_survives_a_restart_and_bad_folders_are_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let settings_path = temp.path().join("settings.json");
        let state_path = temp.path().join("downloads.json");
        let games_dir = temp.path().join("My Games");
        let games_dir_text = games_dir.to_string_lossy().into_owned();

        let (tx, mut rx) = mpsc::channel(16);
        let mut actor = Actor::new_with_settings(tx, settings::AppSettings::default());
        actor.settings_path = Some(settings_path.clone());
        actor.downloads_state_path = Some(state_path.clone());
        actor.on_set_install_dir(games_dir_text.clone()).await;

        assert_eq!(actor.install_dir, games_dir_text);
        assert_eq!(settings::load_from(&settings_path).install_dir, games_dir_text);
        while rx.try_recv().is_ok() {}

        actor.on_set_install_dir("relative\\Games".to_string()).await;
        assert_eq!(actor.install_dir, games_dir_text);
        assert!(matches!(
            rx.try_recv(),
            Ok(Event::InstallDirFailed { .. })
        ));

        write_manifest(&games_dir, 9, "Game9", &[]);
        let saved = settings::load_from(&settings_path);
        let (tx2, _rx2) = mpsc::channel(16);
        let mut reloaded = Actor::new_with_settings(tx2, saved);
        reloaded.downloads_state_path = Some(state_path);
        assert_eq!(reloaded.install_dir, games_dir_text);
        reloaded.build_library(&[], true);
        let game = reloaded.game(AppId(9)).expect("the installed game is found in the saved folder");
        assert_eq!(game.status, InstallStatus::Installed {
            install_dir: games_dir.join("Game9"),
            size_on_disk_bytes: 1000,
        });
    }

    #[tokio::test]
    async fn speed_limit_and_accent_survive_a_restart() {
        let temp = tempfile::tempdir().unwrap();
        let settings_path = temp.path().join("settings.json");

        let (tx, _rx) = mpsc::channel(16);
        let mut actor = Actor::new_with_settings(tx, settings::AppSettings::default());
        actor.settings_path = Some(settings_path.clone());
        actor.on_command(Command::SetSpeedLimit(SpeedLimit::from_mbps(10))).await;
        actor.on_command(Command::SetAccent("violet".to_string())).await;

        let saved = settings::load_from(&settings_path);
        assert_eq!(saved.speed_limit, SpeedLimit::from_mbps(10));
        assert_eq!(saved.accent, "violet");

        let (tx2, _rx2) = mpsc::channel(16);
        let reloaded = Actor::new_with_settings(tx2, saved);
        assert_eq!(reloaded.speed_limit, SpeedLimit::from_mbps(10));
        assert_eq!(reloaded.accent, "violet");
    }

    #[tokio::test]
    async fn restored_install_requests_resume_and_waits_for_a_busy_session() {
        use crate::download_state::{self, SavedDownload, SavedDownloadState, SavedDownloads};
        use crate::library::OwnedGame;

        let temp = tempfile::tempdir().unwrap();
        let state_path = temp.path().join("downloads.json");
        let saved = SavedDownloads {
            queue: Vec::new(),
            items: vec![SavedDownload {
                app_id: 21,
                state: SavedDownloadState::Installing {
                    bytes_done: 40,
                    bytes_total: 100,
                },
            }],
        };
        assert!(download_state::save_to(&state_path, &saved));

        let (tx, mut rx) = mpsc::channel(64);
        let mut actor = crate::Actor::new(tx);
        actor.install_dir = temp.path().join("games").to_string_lossy().into_owned();
        actor.downloads_state_path = Some(state_path);
        let owned = OwnedGame {
            app_id: 21,
            name: "Game 21".to_string(),
            playtime_minutes: 0,
            last_played_unix: 0,
        };
        actor.build_library(&[owned], true);
        assert!(matches!(
            actor.game(AppId(21)).map(|game| &game.status),
            Some(InstallStatus::Installing { .. })
        ));
        while rx.try_recv().is_ok() {}

        actor.account = Some(Account {
            persona_name: "Tester".to_string(),
            steam_id: 76561197960265728,
        });
        actor.updates_task = Some(Box::pin(std::future::pending::<UpdateCheckEnd>()));
        actor.resume_restored_downloads().await;

        assert_eq!(actor.pending_install, Some(AppId(21)));
        let mut started = false;
        while let Ok(event) = rx.try_recv() {
            if matches!(event, Event::DownloadStarted { app_id } if app_id == AppId(21)) {
                started = true;
            }
        }
        assert!(started, "the restored download reports that it started");
    }
}
