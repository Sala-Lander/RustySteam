use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::{bytes_as_mb, size_label, AppId, Game, InstallStatus, Progress};
use crate::paths;
use crate::RestoredInstall;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedUpdateBase {
    pub install_dir: PathBuf,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SavedDownloadState {
    Queued,
    Installing {
        bytes_done: u64,
        bytes_total: u64,
    },
    Updating {
        bytes_done: u64,
        bytes_total: u64,
        base: SavedUpdateBase,
    },
    Paused {
        bytes_done: u64,
        bytes_total: u64,
        #[serde(default)]
        update: Option<SavedUpdateBase>,
    },
    Failed {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedDownload {
    pub app_id: u32,
    #[serde(flatten)]
    pub state: SavedDownloadState,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedDownloads {
    #[serde(default)]
    pub queue: Vec<u32>,
    #[serde(default)]
    pub items: Vec<SavedDownload>,
}

fn saved_progress(bytes_done: u64, bytes_total: u64) -> Progress {
    Progress {
        bytes_done: bytes_done.min(bytes_total),
        bytes_total,
        bytes_per_sec: 0,
    }
}

fn apply_size(game: &mut Game, bytes_total: u64) {
    if bytes_total > 0 {
        game.size_label = size_label(bytes_total);
        game.size_mb = bytes_as_mb(bytes_total);
    }
}

impl SavedDownloads {

    pub fn capture(games: &[Game], queue: &[AppId], update_restore: Option<&RestoredInstall>) -> Self {
        let mut items = Vec::new();
        let mut queued = Vec::new();
        for game in games {
            let base = || -> Option<SavedUpdateBase> {
                update_restore
                    .filter(|op| op.app_id == game.app_id)
                    .map(|op| SavedUpdateBase {
                        install_dir: op.install_dir.clone(),
                        size_bytes: op.size_bytes,
                    })
            };
            let state = match &game.status {
                InstallStatus::Queued => {
                    queued.push(game.app_id.0);
                    SavedDownloadState::Queued
                }
                InstallStatus::Installing { progress } => SavedDownloadState::Installing {
                    bytes_done: progress.bytes_done,
                    bytes_total: progress.bytes_total,
                },
                InstallStatus::Updating { progress } => match base() {
                    Some(base) => SavedDownloadState::Updating {
                        bytes_done: progress.bytes_done,
                        bytes_total: progress.bytes_total,
                        base,
                    },

                    None => continue,
                },
                InstallStatus::Paused { progress } => SavedDownloadState::Paused {
                    bytes_done: progress.bytes_done,
                    bytes_total: progress.bytes_total,
                    update: base(),
                },
                InstallStatus::Failed { message } => SavedDownloadState::Failed {
                    message: message.clone(),
                },
                InstallStatus::NotInstalled
                | InstallStatus::Installed { .. }
                | InstallStatus::Verifying { .. }
                | InstallStatus::Launching
                | InstallStatus::Running => continue,
            };
            items.push(SavedDownload {
                app_id: game.app_id.0,
                state,
            });
        }
        let mut ordered = Vec::new();
        for id in queue {
            if queued.contains(&id.0) && !ordered.contains(&id.0) {
                ordered.push(id.0);
            }
        }
        for id in queued {
            if !ordered.contains(&id) {
                ordered.push(id);
            }
        }
        Self {
            queue: ordered,
            items,
        }
    }

    pub fn apply(
        &self,
        games: &mut [Game],
        queue: &mut Vec<AppId>,
        update_restore: &mut Option<RestoredInstall>,
    ) {
        queue.clear();
        *update_restore = None;
        let mut queued = Vec::new();
        let mut seen = HashSet::new();
        for item in &self.items {
            if !seen.insert(item.app_id) {
                continue;
            }
            let app_id = AppId(item.app_id);
            let Some(game) = games.iter_mut().find(|game| game.app_id == app_id) else {
                continue;
            };
            match &item.state {
                SavedDownloadState::Queued => {
                    if matches!(game.status, InstallStatus::NotInstalled) {
                        game.status = InstallStatus::Queued;
                        queued.push(item.app_id);
                    }
                }
                SavedDownloadState::Installing {
                    bytes_done,
                    bytes_total,
                } => {
                    if matches!(game.status, InstallStatus::NotInstalled) {
                        game.status = InstallStatus::Installing {
                            progress: saved_progress(*bytes_done, *bytes_total),
                        };
                        apply_size(game, *bytes_total);
                    }
                }
                SavedDownloadState::Updating {
                    bytes_done,
                    bytes_total,
                    base,
                } => {
                    if let InstallStatus::Installed { install_dir, .. } = &game.status {
                        if *install_dir == base.install_dir {
                            game.status = InstallStatus::Updating {
                                progress: saved_progress(*bytes_done, *bytes_total),
                            };
                            apply_size(game, *bytes_total);
                            *update_restore = Some(RestoredInstall {
                                app_id,
                                install_dir: base.install_dir.clone(),
                                size_bytes: base.size_bytes,
                            });
                        }
                    }
                }
                SavedDownloadState::Paused {
                    bytes_done,
                    bytes_total,
                    update,
                } => {
                    let progress = saved_progress(*bytes_done, *bytes_total);
                    match update {
                        Some(base) => {
                            if let InstallStatus::Installed { install_dir, .. } = &game.status {
                                if *install_dir == base.install_dir {
                                    game.status = InstallStatus::Paused { progress };
                                    apply_size(game, *bytes_total);
                                    *update_restore = Some(RestoredInstall {
                                        app_id,
                                        install_dir: base.install_dir.clone(),
                                        size_bytes: base.size_bytes,
                                    });
                                }
                            }
                        }
                        None => {
                            if matches!(game.status, InstallStatus::NotInstalled) {
                                game.status = InstallStatus::Paused { progress };
                                apply_size(game, *bytes_total);
                            }
                        }
                    }
                }
                SavedDownloadState::Failed { message } => {
                    if matches!(game.status, InstallStatus::NotInstalled) {
                        game.status = InstallStatus::Failed {
                            message: message.clone(),
                        };
                    }
                }
            }
        }
        for id in &self.queue {
            let app_id = AppId(*id);
            if queued.contains(id) && !queue.contains(&app_id) {
                queue.push(app_id);
            }
        }
        for id in queued {
            let app_id = AppId(id);
            if !queue.contains(&app_id) {
                queue.push(app_id);
            }
        }
    }
}

pub fn state_path() -> PathBuf {
    paths::downloads_state_path()
}

pub fn load() -> SavedDownloads {
    load_from(&state_path())
}

pub fn load_from(path: &Path) -> SavedDownloads {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| match serde_json::from_str(&text) {
            Ok(saved) => Some(saved),
            Err(error) => {
                tracing::warn!(path = %path.display(), error = %error, "saved download state is not valid; starting empty");
                None
            }
        })
        .unwrap_or_default()
}

pub fn save(saved: &SavedDownloads) -> bool {
    save_to(&state_path(), saved)
}

pub fn save_to(path: &Path, saved: &SavedDownloads) -> bool {
    let Ok(json) = serde_json::to_string_pretty(saved) else {
        return false;
    };
    match steam_install::atomic::write(path, json.as_bytes()) {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(path = %path.display(), error = %error, "could not save the download state");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installed::InstalledOnDisk;
    use crate::library::{build_games, OwnedGame};
    use std::collections::HashMap;

    fn games_with_installed(ids: &[u32], installed: &[(u32, &str)]) -> Vec<Game> {
        let owned: Vec<OwnedGame> = ids
            .iter()
            .map(|id| OwnedGame {
                app_id: *id,
                name: format!("Game {id}"),
                playtime_minutes: 0,
                last_played_unix: 0,
            })
            .collect();
        let mut on_disk = HashMap::new();
        for (id, dir) in installed {
            on_disk.insert(
                *id,
                InstalledOnDisk {
                    install_dir: PathBuf::from(dir),
                    size_bytes: 1000,
                    name: format!("Game {id}"),
                },
            );
        }
        build_games(&owned, &on_disk, &HashMap::new(), 1_700_000_000)
    }

    #[test]
    fn missing_or_corrupt_file_loads_as_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("downloads.json");
        assert_eq!(load_from(&path), SavedDownloads::default());
        std::fs::write(&path, "{ this is not json").unwrap();
        assert_eq!(load_from(&path), SavedDownloads::default());
    }

    #[test]
    fn round_trips_all_saved_states() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("downloads.json");
        let base = SavedUpdateBase {
            install_dir: PathBuf::from("/games/two"),
            size_bytes: 1000,
        };
        let saved = SavedDownloads {
            queue: vec![3, 7],
            items: vec![
                SavedDownload {
                    app_id: 1,
                    state: SavedDownloadState::Installing {
                        bytes_done: 10,
                        bytes_total: 100,
                    },
                },
                SavedDownload {
                    app_id: 2,
                    state: SavedDownloadState::Updating {
                        bytes_done: 50,
                        bytes_total: 200,
                        base: base.clone(),
                    },
                },
                SavedDownload {
                    app_id: 3,
                    state: SavedDownloadState::Queued,
                },
                SavedDownload {
                    app_id: 4,
                    state: SavedDownloadState::Paused {
                        bytes_done: 20,
                        bytes_total: 80,
                        update: None,
                    },
                },
                SavedDownload {
                    app_id: 5,
                    state: SavedDownloadState::Paused {
                        bytes_done: 30,
                        bytes_total: 90,
                        update: Some(base),
                    },
                },
                SavedDownload {
                    app_id: 6,
                    state: SavedDownloadState::Failed {
                        message: "disk full".to_string(),
                    },
                },
            ],
        };
        assert!(save_to(&path, &saved));
        assert_eq!(load_from(&path), saved);
        assert!(!path.with_extension("json.tmp").exists());
    }

    #[test]
    fn save_overwrites_cleanly_and_leaves_no_tmp_file_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("downloads.json");
        let mut saved = SavedDownloads {
            queue: vec![1],
            items: Vec::new(),
        };
        assert!(save_to(&path, &saved));
        saved.queue = vec![2, 3];
        assert!(save_to(&path, &saved));
        assert_eq!(load_from(&path), saved);
        assert!(!path.with_extension("json.tmp").exists());
    }

    #[test]
    fn apply_restores_queue_order_and_statuses() {
        let saved = SavedDownloads {
            queue: vec![4, 3, 6],
            items: vec![
                SavedDownload {
                    app_id: 1,
                    state: SavedDownloadState::Installing {
                        bytes_done: 40,
                        bytes_total: 100,
                    },
                },
                SavedDownload {
                    app_id: 2,
                    state: SavedDownloadState::Paused {
                        bytes_done: 25,
                        bytes_total: 100,
                        update: None,
                    },
                },
                SavedDownload {
                    app_id: 3,
                    state: SavedDownloadState::Queued,
                },
                SavedDownload {
                    app_id: 4,
                    state: SavedDownloadState::Queued,
                },
                SavedDownload {
                    app_id: 5,
                    state: SavedDownloadState::Failed {
                        message: "disk full".to_string(),
                    },
                },
                SavedDownload {
                    app_id: 6,
                    state: SavedDownloadState::Queued,
                },
            ],
        };
        let mut games = games_with_installed(&[1, 2, 3, 4, 5, 7], &[]);
        let mut queue = vec![AppId(99)];
        let mut update_restore = None;
        saved.apply(&mut games, &mut queue, &mut update_restore);

        assert_eq!(queue, vec![AppId(4), AppId(3)]);
        assert_eq!(
            games.iter().find(|game| game.app_id == AppId(1)).unwrap().status,
            InstallStatus::Installing {
                progress: Progress {
                    bytes_done: 40,
                    bytes_total: 100,
                    bytes_per_sec: 0,
                },
            }
        );
        assert_eq!(
            games.iter().find(|game| game.app_id == AppId(2)).unwrap().status,
            InstallStatus::Paused {
                progress: Progress {
                    bytes_done: 25,
                    bytes_total: 100,
                    bytes_per_sec: 0,
                },
            }
        );
        assert_eq!(games.iter().find(|game| game.app_id == AppId(3)).unwrap().status, InstallStatus::Queued);
        assert_eq!(games.iter().find(|game| game.app_id == AppId(4)).unwrap().status, InstallStatus::Queued);
        assert_eq!(
            games.iter().find(|game| game.app_id == AppId(5)).unwrap().status,
            InstallStatus::Failed {
                message: "disk full".to_string(),
            }
        );
        assert_eq!(games.iter().find(|game| game.app_id == AppId(7)).unwrap().status, InstallStatus::NotInstalled);
        assert!(update_restore.is_none());
    }

    #[test]
    fn apply_restores_updates_only_for_the_same_installed_copy() {
        let base = SavedUpdateBase {
            install_dir: PathBuf::from("/games/one"),
            size_bytes: 1000,
        };
        let saved = SavedDownloads {
            queue: Vec::new(),
            items: vec![
                SavedDownload {
                    app_id: 1,
                    state: SavedDownloadState::Updating {
                        bytes_done: 10,
                        bytes_total: 50,
                        base: base.clone(),
                    },
                },
                SavedDownload {
                    app_id: 2,
                    state: SavedDownloadState::Paused {
                        bytes_done: 20,
                        bytes_total: 60,
                        update: Some(SavedUpdateBase {
                            install_dir: PathBuf::from("/games/two"),
                            size_bytes: 2000,
                        }),
                    },
                },

                SavedDownload {
                    app_id: 3,
                    state: SavedDownloadState::Installing {
                        bytes_done: 10,
                        bytes_total: 20,
                    },
                },

                SavedDownload {
                    app_id: 4,
                    state: SavedDownloadState::Updating {
                        bytes_done: 10,
                        bytes_total: 20,
                        base: SavedUpdateBase {
                            install_dir: PathBuf::from("/elsewhere/four"),
                            size_bytes: 3000,
                        },
                    },
                },
            ],
        };
        let mut games = games_with_installed(
            &[1, 2, 3, 4],
            &[(1, "/games/one"), (2, "/games/two"), (3, "/games/three"), (4, "/games/four")],
        );
        let mut queue = Vec::new();
        let mut update_restore = None;
        saved.apply(&mut games, &mut queue, &mut update_restore);

        assert!(queue.is_empty());
        assert!(matches!(
            games.iter().find(|game| game.app_id == AppId(1)).unwrap().status,
            InstallStatus::Updating { .. }
        ));
        assert!(matches!(
            games.iter().find(|game| game.app_id == AppId(2)).unwrap().status,
            InstallStatus::Paused { .. }
        ));
        assert_eq!(
            update_restore,
            Some(RestoredInstall { app_id: AppId(2), install_dir: PathBuf::from("/games/two"), size_bytes: 2000 })
        );
        assert!(matches!(
            games.iter().find(|game| game.app_id == AppId(3)).unwrap().status,
            InstallStatus::Installed { .. }
        ));
        assert!(matches!(
            games.iter().find(|game| game.app_id == AppId(4)).unwrap().status,
            InstallStatus::Installed { .. }
        ));
    }

    #[test]
    fn capture_keeps_queue_and_unfinished_downloads_only() {
        let mut games = games_with_installed(&[1, 2, 3, 4], &[(4, "/games/four")]);
        games.iter_mut().find(|game| game.app_id == AppId(1)).unwrap().status = InstallStatus::Installing {
            progress: Progress {
                bytes_done: 5,
                bytes_total: 10,
                bytes_per_sec: 1,
            },
        };
        games.iter_mut().find(|game| game.app_id == AppId(2)).unwrap().status = InstallStatus::Queued;
        games.iter_mut().find(|game| game.app_id == AppId(3)).unwrap().status = InstallStatus::Failed {
            message: "boom".to_string(),
        };
        let saved = SavedDownloads::capture(&games, &[AppId(2), AppId(4)], None);
        assert_eq!(saved.queue, vec![2]);
        let ids: Vec<u32> = saved.items.iter().map(|item| item.app_id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
    }
}
