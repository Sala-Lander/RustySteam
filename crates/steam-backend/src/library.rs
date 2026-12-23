//! The real game library: the games the signed-in account owns, straight
//! from Steam (`Player.GetOwnedGames`), combined with what is installed on
//! disk and the cover art that is already cached.

use std::collections::{HashMap, HashSet};

use steam_content::PicsError;
use steam_protos::{CPlayerGetOwnedGamesRequest, CPlayerGetOwnedGamesResponse};
use steam_session::{LoggedOnSession, SessionError};

use crate::installed::InstalledOnDisk;
use crate::model::{size_label, AppId, Game, InstallStatus};

/// True when a session error means the CM connection is gone (not just a
/// service call Steam answered with an error).
pub fn session_dead(error: &SessionError) -> bool {
    !matches!(error, SessionError::ServiceMethodFailed { .. })
}

/// True when a PICS failure was caused by a dead CM connection.
pub fn pics_dead(error: &PicsError) -> bool {
    match error {
        PicsError::Session(error) => session_dead(error),
        _ => false,
    }
}

/// One owned game as Steam reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnedGame {
    pub app_id: u32,
    pub name: String,
    pub playtime_minutes: i32,
    pub last_played_unix: u32,
}

/// Ask Steam which games this account owns. The list is sorted by name.
pub async fn fetch_owned(session: &mut LoggedOnSession, steam_id: u64) -> Result<Vec<OwnedGame>, SessionError> {
    let request = CPlayerGetOwnedGamesRequest {
        steamid: Some(steam_id),
        include_appinfo: Some(true),
        // `include_played_free_games` alone only returns free games the
        // account has actually launched before - a free game that was
        // claimed but never played (for example Helltaker) is missing
        // without `include_all_free_games` too (confirmed against the
        // proto's own field doc order: these are two separate gates, not
        // aliases of each other).
        include_played_free_games: Some(true),
        include_all_free_games: Some(true),
        include_free_sub: Some(true),
        // Games available through Family Library Sharing weren't being
        // requested at all before this - they'd silently never appear.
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
    owned.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.app_id.cmp(&b.app_id)));
    owned.dedup_by_key(|game| game.app_id);
    Ok(owned)
}

/// "0 min", "45 min", "3 hr", "3 hr 20 min", or "—" when never played.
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

/// "Today", "Yesterday", "12 days ago", or "—" when never played.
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

/// When a game folder was created on this PC (Unix seconds), from the
/// install state file or the folder itself. 0 when it cannot be read.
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

/// Turn the owned list into the games the UI shows: installed games come
/// from the files on disk, cached art paths attach the cover and hero.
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

    // Games installed through the official Steam client can be missing from
    // the owned list (tools, free packages, family games). Show them too so
    // every installed game is visible and can be started.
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
    games.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.app_id.0.cmp(&b.app_id.0)));
    games
}

/// Current Unix time in seconds.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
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
}
