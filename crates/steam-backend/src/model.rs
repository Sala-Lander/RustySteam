//! The data the UI and the backend talk about: games, downloads, accounts
//! and settings. Plain Rust types with no UI toolkit in them, so the
//! backend stays independent of iced.

use std::path::PathBuf;

pub const MB: f64 = 1024.0 * 1024.0;

pub fn mb_to_bytes(mb: f32) -> u64 {
    (mb.max(0.0) as f64 * MB) as u64
}

pub fn bytes_as_mb(bytes: u64) -> f32 {
    (bytes as f64 / MB) as f32
}

/// "9420" MB -> "9.2 GB"; smaller sizes stay in MB.
pub fn size_label(bytes: u64) -> String {
    let mb = bytes_as_mb(bytes);
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{} MB", mb.max(0.0).round() as u64)
    }
}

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
    /// "0 min", "22 hr", or "—" when never played.
    pub playtime: String,
    /// "Today", "Yesterday", "3 days ago", or "—".
    pub last_played: String,
    pub depots: Vec<DepotInfo>,
    /// Extra explanation above the depot table.
    pub depots_intro: Option<String>,
    /// Local cover image, when the backend downloaded it.
    pub cover_path: Option<String>,
    /// Local wide hero image, when the backend downloaded it.
    pub hero_path: Option<String>,
    pub status: InstallStatus,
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

/// A download that finished in this session, shown on the Downloads screen.
#[derive(Debug, Clone, PartialEq)]
pub struct CompletedItem {
    pub title: String,
    pub size_label: String,
}

/// Download speed cap chosen in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpeedLimit {
    #[default]
    Unlimited,
    Ten,
    Five,
}

impl SpeedLimit {
    pub const ALL: [SpeedLimit; 3] = [SpeedLimit::Unlimited, SpeedLimit::Ten, SpeedLimit::Five];

    pub fn label(self) -> &'static str {
        match self {
            SpeedLimit::Unlimited => "Unlimited",
            SpeedLimit::Ten => "10 MB/s",
            SpeedLimit::Five => "5 MB/s",
        }
    }

    /// The cap in bytes per second; `None` means no cap.
    pub fn bytes_per_sec(self) -> Option<u64> {
        match self {
            SpeedLimit::Unlimited => None,
            SpeedLimit::Ten => Some(mb_to_bytes(10.0)),
            SpeedLimit::Five => Some(mb_to_bytes(5.0)),
        }
    }
}

/// The whole library as the backend sees it at one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct LibrarySnapshot {
    pub games: Vec<Game>,
    pub completed: Vec<CompletedItem>,
    pub install_dir: String,
    /// Real disk space of the drive that holds the install folder (0 when
    /// the drive could not be read).
    pub disk_free_bytes: u64,
    pub disk_total_bytes: u64,
    pub disk_used_bytes: u64,
    /// Drive label, e.g. "C:" on Windows or "/" elsewhere.
    pub disk_label: String,
}
