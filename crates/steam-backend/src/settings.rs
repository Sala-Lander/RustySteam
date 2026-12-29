use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::{Game, InstallStatus, PlayerPresence, SpeedLimit, SpeedSchedule};
use crate::paths;

fn read_only_by_default() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {

    #[serde(default)]
    pub minimize_to_tray: bool,

    #[serde(default)]
    pub start_with_windows: bool,

    #[serde(default)]
    pub developer_mode: bool,

    #[serde(default = "read_only_by_default")]
    pub read_only: bool,

    #[serde(default)]
    pub launch_options: BTreeMap<u32, String>,

    #[serde(default)]
    pub speed_schedule: SpeedSchedule,

    #[serde(default)]
    pub cm_proxy: String,

    #[serde(default)]
    pub cm_direct_cidrs: String,

    #[serde(default)]
    pub install_dir: String,

    #[serde(default)]
    pub speed_limit: SpeedLimit,

    #[serde(default)]
    pub presence: PlayerPresence,

    #[serde(default)]
    pub accent: String,

    #[serde(default = "default_store_country")]
    pub store_country: String,
}

fn default_store_country() -> String {
    steam_store::default_country().to_string()
}

impl Default for AppSettings {

    fn default() -> Self {
        Self {
            minimize_to_tray: false,
            start_with_windows: false,
            developer_mode: false,
            read_only: read_only_by_default(),
            launch_options: BTreeMap::new(),
            speed_schedule: SpeedSchedule::default(),
            cm_proxy: String::new(),
            cm_direct_cidrs: String::new(),
            install_dir: String::new(),
            speed_limit: SpeedLimit::UNLIMITED,
            presence: PlayerPresence::Online,
            accent: String::new(),
            store_country: default_store_country(),
        }
    }
}

pub const ACCENT_KEYS: [&str; 5] = ["blue", "green", "amber", "violet", "pink"];

pub fn install_dir_or_default(saved: &str) -> String {
    let trimmed = saved.trim();
    if !trimmed.is_empty() && Path::new(trimmed).is_absolute() {
        trimmed.to_string()
    } else {
        paths::default_install_dir()
    }
}

pub fn accent_key(value: &str) -> Option<&'static str> {
    let trimmed = value.trim().to_ascii_lowercase();
    ACCENT_KEYS.iter().copied().find(|key| *key == trimmed)
}

const MIN_FREE_BYTES: u64 = 8 * 1024 * 1024;

pub fn validate_install_dir(input: &str, games: &[Game]) -> Result<String, String> {
    let dir = input.trim();
    if dir.is_empty() {
        return Err("Enter a folder.".to_string());
    }
    let path = PathBuf::from(dir);
    if !path.is_absolute() {
        return Err("Use a full folder path, for example C:\\Games.".to_string());
    }
    if let Some(game) = games.iter().find_map(|game| match &game.status {
        InstallStatus::Installed { install_dir, .. }
            if path == *install_dir || path.starts_with(install_dir) =>
        {
            Some(game.name.clone())
        }
        _ => None,
    }) {
        return Err(format!("That folder is inside {game}. Choose a separate games folder."));
    }
    if path.exists() {
        if !path.is_dir() {
            return Err("That path is a file, not a folder.".to_string());
        }
    } else {
        std::fs::create_dir_all(&path)
            .map_err(|error| format!("Could not create the folder: {error}"))?;
    }
    let probe = path.join(format!(".rustysteam-write-test-{}", std::process::id()));
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
        }
        Err(error) => return Err(format!("RustySteam cannot write to that folder: {error}")),
    }
    if let Some(space) = crate::disk::space_for(dir) {
        if space.free_bytes < MIN_FREE_BYTES {
            return Err("There is not enough free space on that drive.".to_string());
        }
    }
    Ok(dir.to_string())
}

fn settings_path() -> PathBuf {
    paths::config_dir().join("settings.json")
}

pub fn load() -> AppSettings {
    load_from(&settings_path())
}

pub fn load_from(path: &Path) -> AppSettings {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save(settings: &AppSettings) -> bool {
    save_to(&settings_path(), settings)
}

pub fn save_to(path: &Path, settings: &AppSettings) -> bool {
    let Ok(text) = serde_json::to_string_pretty(settings) else {
        return false;
    };
    steam_install::atomic::write(path, text.as_bytes()).is_ok()
}

#[cfg(windows)]
pub fn apply_autostart(enabled: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE: &str = "RustySteam";
    let mut command = std::process::Command::new("reg");
    if enabled {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let quoted = format!("\"{}\"", exe.display());
        command.args(["add", RUN_KEY, "/v", VALUE, "/t", "REG_SZ", "/d", &quoted, "/f"]);
    } else {
        command.args(["delete", RUN_KEY, "/v", VALUE, "/f"]);
    }
    let output = command.creation_flags(CREATE_NO_WINDOW).output().map_err(|error| error.to_string())?;
    if output.status.success() || !enabled {

        Ok(())
    } else {
        let reason = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if reason.is_empty() { "The Windows registry could not be changed.".to_string() } else { reason })
    }
}

#[cfg(not(windows))]
pub fn apply_autostart(_enabled: bool) -> Result<(), String> {
    Ok(())
}

pub(crate) fn dir_size(dir: &std::path::Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => total += dir_size(&path),
            Ok(kind) if kind.is_file() => total += entry.metadata().map(|meta| meta.len()).unwrap_or(0),
            _ => {}
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_from_before_the_connection_fields_still_load() {
        let json = r#"{"minimize_to_tray":true}"#;
        let settings: AppSettings = serde_json::from_str(json).unwrap();
        assert!(settings.minimize_to_tray);
        assert!(settings.cm_proxy.is_empty());
        assert!(settings.cm_direct_cidrs.is_empty());
        assert!(settings.install_dir.is_empty());
        assert_eq!(settings.speed_limit, SpeedLimit::UNLIMITED);
        assert_eq!(settings.presence, PlayerPresence::Online);
        assert!(settings.accent.is_empty());
        assert_eq!(settings.store_country, "BE");
        assert!(settings.read_only, "read-only stays on by default");
    }

    #[test]
    fn old_saved_speed_names_still_load() {
        let json = r#"{"speed_limit":"Five","speed_schedule":{"enabled":true,"start_hour":22,"end_hour":6,"limit":"Ten"}}"#;
        let settings: AppSettings = serde_json::from_str(json).unwrap();
        assert_eq!(settings.speed_limit.mbps(), 5);
        assert_eq!(settings.speed_schedule.limit.mbps(), 10);
    }

    #[test]
    fn every_user_setting_round_trips_through_the_saved_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("settings.json");
        let mut settings = AppSettings::default();
        settings.install_dir = "/games/custom".to_string();
        settings.speed_limit = SpeedLimit::from_mbps(7);
        settings.presence = PlayerPresence::Away;
        settings.accent = "violet".to_string();
        settings.store_country = "US".to_string();
        settings.speed_schedule = SpeedSchedule {
            enabled: true,
            start_hour: 23,
            end_hour: 7,
            limit: SpeedLimit::from_mbps(10),
        };
        assert!(save_to(&path, &settings));

        let loaded = load_from(&path);
        assert_eq!(loaded.install_dir, "/games/custom");
        assert_eq!(loaded.speed_limit, SpeedLimit::from_mbps(7));
        assert_eq!(loaded.presence, PlayerPresence::Away);
        assert_eq!(loaded.accent, "violet");
        assert_eq!(loaded.store_country, "US");
        assert_eq!(loaded.speed_schedule, settings.speed_schedule);
        assert!(!path.with_file_name("settings.json.rustysteam-tmp").exists());
    }

    #[test]
    fn install_dir_validation_rejects_relative_and_conflicting_paths() {
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("Games");
        let good_text = good.to_string_lossy().into_owned();
        assert_eq!(validate_install_dir(&good_text, &[]).unwrap(), good_text);
        assert!(good.is_dir());

        assert!(validate_install_dir("relative\\Games", &[]).is_err());

        let file = dir.path().join("a-file");
        std::fs::write(&file, b"x").unwrap();
        assert!(validate_install_dir(&file.to_string_lossy(), &[]).is_err());

        let game_dir = good.join("Game 1");
        std::fs::create_dir_all(&game_dir).unwrap();
        let mut game = Game {
            app_id: crate::model::AppId(1),
            name: "Game 1".to_string(),
            kind: "Game".to_string(),
            developer: String::new(),
            genre: String::new(),
            description: String::new(),
            size_mb: 0.0,
            size_label: String::new(),
            playtime: String::new(),
            last_played: String::new(),
            last_played_unix: 0,
            playtime_minutes: 0,
            installed_unix: 0,
            depots: Vec::new(),
            depots_intro: None,
            cover_path: None,
            hero_path: None,
            launch_options: String::new(),
            status: InstallStatus::Installed {
                install_dir: game_dir.clone(),
                size_on_disk_bytes: 1,
            },
        };
        let nested = game_dir.join("nested");
        assert!(validate_install_dir(&nested.to_string_lossy(), &[game.clone()]).is_err());
        assert!(validate_install_dir(&game_dir.to_string_lossy(), &[game.clone()]).is_err());
        game.status = InstallStatus::NotInstalled;
        assert!(validate_install_dir(&game_dir.to_string_lossy(), &[game]).is_ok());
    }
}

pub(crate) fn remove_dir_contents(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => {
                let _ = std::fs::remove_dir_all(&path);
            }
            Ok(kind) if kind.is_file() => {
                let _ = std::fs::remove_file(&path);
            }
            _ => {}
        }
    }
}
