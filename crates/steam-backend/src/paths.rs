use std::path::PathBuf;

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

pub fn config_dir() -> PathBuf {
    art_cache_dir()
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| art_cache_dir().join(".."))
}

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

pub fn details_cache_dir() -> PathBuf {
    art_cache_dir()
        .parent()
        .map(|parent| parent.join("details"))
        .unwrap_or_else(|| art_cache_dir().join("details"))
}

pub fn achievement_icon_dir() -> PathBuf {
    art_cache_dir()
        .parent()
        .map(|parent| parent.join("achievements"))
        .unwrap_or_else(|| art_cache_dir().join("achievements"))
}

pub fn downloads_state_path() -> PathBuf {
    config_dir().join("downloads.json")
}

pub fn cloud_state_dir() -> PathBuf {
    art_cache_dir()
        .parent()
        .map(|parent| parent.join("cloud"))
        .unwrap_or_else(|| art_cache_dir().join("cloud"))
}
