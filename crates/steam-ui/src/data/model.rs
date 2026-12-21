//! The UI's own view of "a game" and "an account" - shaped like what the
//! real backend crates will eventually hand back.

use std::path::PathBuf;

use super::art::GameArt;

pub const MB: f64 = 1024.0 * 1024.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AppId(pub u32);

#[derive(Debug, Clone, PartialEq)]
pub struct DepotInfo {
    pub id: u32,
    pub name: String,
    pub note: String,
}

/// Where a game stands locally.
#[derive(Debug, Clone, PartialEq)]
pub enum InstallStatus {
    NotInstalled,
    /// Queued behind another download.
    Queued,
    Installing { progress: Progress },
    /// Download paused by the user (keeps its progress; the wave freezes).
    Paused { progress: Progress },
    Installed { install_dir: PathBuf, size_on_disk_bytes: u64 },
    Launching,
    Running,
    Failed { message: String },
}

impl InstallStatus {
    pub fn is_installed_or_better(&self) -> bool {
        matches!(self, InstallStatus::Installed { .. } | InstallStatus::Launching | InstallStatus::Running)
    }

    pub fn progress(&self) -> Option<&Progress> {
        match self {
            InstallStatus::Installing { progress } | InstallStatus::Paused { progress } => Some(progress),
            _ => None,
        }
    }

    pub fn is_downloading(&self) -> bool {
        matches!(self, InstallStatus::Installing { .. } | InstallStatus::Paused { .. })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub bytes_per_sec: u64,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        if self.bytes_total == 0 {
            0.0
        } else {
            (self.bytes_done as f64 / self.bytes_total as f64).clamp(0.0, 1.0) as f32
        }
    }

    pub fn percent_floor(&self) -> u32 {
        (self.fraction() * 100.0).floor() as u32
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Game {
    pub app_id: AppId,
    pub name: String,
    /// PICS `common.type` (Game/DLC/...); kept for the data model.
    pub kind: String,
    pub developer: String,
    pub genre: String,
    pub description: String,
    pub size_mb: f32,
    pub size_label: String,
    /// "0 min", "22 uur", or "—" when never played.
    pub playtime: String,
    /// "vandaag", "gisteren", ... or "—".
    pub last_played: String,
    pub depots: Vec<DepotInfo>,
    /// Extra explanation above the depot table (only Helltaker in the mock).
    pub depots_intro: Option<String>,
    /// Base download speed in MB/s for this game.
    pub speed_base: f32,
    pub status: InstallStatus,
    pub art: GameArt,
}

impl Game {
    pub fn is_playing(&self) -> bool {
        self.status == InstallStatus::Running
    }
}

/// The signed-in account.
#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub persona_name: String,
    pub steam_id: u64,
}

impl Account {
    pub fn initial(&self) -> String {
        self.persona_name
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "?".to_string())
    }

    pub fn steam_id_label(&self) -> String {
        format!("SteamID {}", self.steam_id)
    }
}

// -- formatting helpers (Dutch decimal comma) ---------------------------------

pub fn mb_to_bytes(mb: f32) -> u64 {
    (mb.max(0.0) as f64 * MB) as u64
}

pub fn bytes_as_mb(bytes: u64) -> f32 {
    (bytes as f64 / MB) as f32
}

/// Formats a number with a Dutch decimal comma and `digits` decimals.
pub fn fmt_num(value: f32, digits: usize) -> String {
    format!("{:.*}", digits, value).replace('.', ",")
}

/// "9420 MB" -> "9,2 GB"; smaller sizes stay in MB.
pub fn fmt_mb(mb: f32) -> String {
    if mb >= 1024.0 {
        format!("{} GB", fmt_num(mb / 1024.0, 1))
    } else {
        format!("{} MB", mb.max(0.0).round() as u64)
    }
}

/// Server/app version of [`fmt_mb`] for byte counts.
pub fn fmt_bytes_mb(bytes: u64) -> String {
    fmt_mb(bytes_as_mb(bytes))
}

/// The metrics line under a download bar, e.g.
/// "8,4 GB van 9,2 GB · 126,7 MB/s · nog 6 s".
pub fn metrics_text(progress: &Progress, size_label: &str, paused: bool) -> String {
    let done = fmt_bytes_mb(progress.bytes_done);
    if paused {
        return format!("{done} van {size_label} · Gepauzeerd");
    }
    let speed = bytes_as_mb(progress.bytes_per_sec);
    let remaining_bytes = progress.bytes_total.saturating_sub(progress.bytes_done);
    let remaining_mb = bytes_as_mb(remaining_bytes);
    let rest_secs = if speed > 0.05 { remaining_mb / speed } else { 0.0 };
    let rest = if rest_secs < 60.0 {
        format!("nog {} s", (rest_secs.ceil() as u64).max(1))
    } else {
        let total = rest_secs.round() as u64;
        format!("nog {} min {} s", total / 60, total % 60)
    };
    format!("{done} van {size_label} · {} MB/s · {rest}", fmt_num(speed, 1))
}
