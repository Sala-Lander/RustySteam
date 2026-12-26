//! Settings that survive a restart: window behavior, autostart and the
//! extra launch options per game. Stored in `%LOCALAPPDATA%\RustySteam\settings.json`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::model::SpeedSchedule;
use crate::paths;

/// Everything kept between runs of the app.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AppSettings {
    /// The close button hides the window to the tray instead of quitting.
    #[serde(default)]
    pub minimize_to_tray: bool,
    /// RustySteam starts when the user signs in to Windows.
    #[serde(default)]
    pub start_with_windows: bool,
    /// Developer mode: allows changing achievements (unlock / lock).
    #[serde(default)]
    pub developer_mode: bool,
    /// Extra launch arguments per app id.
    #[serde(default)]
    pub launch_options: BTreeMap<u32, String>,
    /// A lower download speed limit during a time window.
    #[serde(default)]
    pub speed_schedule: SpeedSchedule,
}

fn settings_path() -> std::path::PathBuf {
    paths::config_dir().join("settings.json")
}

/// Read the saved settings; defaults when there is no file yet.
pub fn load() -> AppSettings {
    std::fs::read_to_string(settings_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Write the settings back to disk.
pub fn save(settings: &AppSettings) -> bool {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    serde_json::to_string_pretty(settings)
        .ok()
        .map(|text| std::fs::write(&path, text).is_ok())
        .unwrap_or(false)
}

/// Add or remove the RustySteam entry in the Windows "Run" registry key
/// (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`).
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
        // Deleting an entry that does not exist is not an error.
        Ok(())
    } else {
        let reason = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if reason.is_empty() { "The Windows registry could not be changed.".to_string() } else { reason })
    }
}

/// Autostart is a Windows feature; other systems report success without
/// changing anything.
#[cfg(not(windows))]
pub fn apply_autostart(_enabled: bool) -> Result<(), String> {
    Ok(())
}

/// Total size of the files in a folder, used for the "cache cleared" message.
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

/// Remove a cache folder and everything in it.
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
