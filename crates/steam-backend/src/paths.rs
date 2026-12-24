//! Where the backend keeps things on disk: the default game folder and the
//! folder for downloaded cover art.

use std::path::PathBuf;

/// Default install folder: the user's Downloads folder, or C:\Games when no
/// home folder can be found.
pub fn default_install_dir() -> String {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let profile = profile.trim().trim_end_matches(['\\', '/']);
        if !profile.is_empty() {
            return format!("{profile}\\Downloads\\Games");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let home = home.trim().trim_end_matches('/');
        if !home.is_empty() {
            return format!("{home}/Downloads/Games");
        }
    }
    "C:\\Games".to_string()
}

/// Folder with the app's own files (settings, cache):
/// `%LOCALAPPDATA%\RustySteam` on Windows, `~/.cache/RustySteam` elsewhere.
pub fn config_dir() -> PathBuf {
    art_cache_dir()
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| art_cache_dir().join(".."))
}

/// Cache folder for cover and hero images: `%LOCALAPPDATA%\RustySteam\art`
/// on Windows, `~/.cache/RustySteam/art` elsewhere.
pub fn art_cache_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .filter(|value| !value.trim().is_empty())
                .map(|home| PathBuf::from(home).join(".cache"))
        })
        .unwrap_or_else(std::env::temp_dir);
    base.join("RustySteam").join("art")
}

/// Cache folder for store details (developer, genre, description).
pub fn details_cache_dir() -> PathBuf {
    art_cache_dir()
        .parent()
        .map(|parent| parent.join("details"))
        .unwrap_or_else(|| art_cache_dir().join("details"))
}

/// Cache folder for achievement icons:
/// `%LOCALAPPDATA%\RustySteam\achievements` on Windows,
/// `~/.cache/RustySteam/achievements` elsewhere.
pub fn achievement_icon_dir() -> PathBuf {
    art_cache_dir()
        .parent()
        .map(|parent| parent.join("achievements"))
        .unwrap_or_else(|| art_cache_dir().join("achievements"))
}

/// Folder with the cloud-save sync state (last synced file hashes), one
/// JSON file per account and game: `%LOCALAPPDATA%\RustySteam\cloud`.
pub fn cloud_state_dir() -> PathBuf {
    art_cache_dir()
        .parent()
        .map(|parent| parent.join("cloud"))
        .unwrap_or_else(|| art_cache_dir().join("cloud"))
}
