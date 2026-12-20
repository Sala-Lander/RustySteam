//! The UI's own view of "a game" and "an account" - deliberately shaped
//! like what the real backend crates will eventually hand back (an app id,
//! a name/type straight out of PICS's `common.name`/`common.type`, a depot
//! list, an installed-manifest id matching [`steam_install::InstallState`])
//! so that swapping [`crate::data::mock::MockSource`] for a real
//! [`crate::data::SteamDataSource`] impl in a later phase changes what
//! populates these fields, not their shape.

use std::path::PathBuf;

use super::art::GameArt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AppId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DepotId(pub u32);

/// Where a game stands locally - mirrors the states `steam-install`/the ACF
/// writer can actually report, plus the in-progress ones only the UI needs.
#[derive(Debug, Clone, PartialEq)]
pub enum InstallStatus {
    NotInstalled,
    /// Queued behind another download in the Downloads screen.
    Queued,
    Installing { progress: Progress },
    Installed { install_dir: PathBuf, size_on_disk_bytes: u64 },
    /// An installed game whose depot manifest has changed since - `steam-cli`'s
    /// diff-update path (`InstallRequest::old_manifest`), not yet triggered.
    UpdateAvailable { install_dir: PathBuf },
    Launching,
    Running,
    /// Not produced by this phase's mock flow (nothing here ever fails),
    /// but already handled end-to-end by the library/downloads screens'
    /// status chip and detail panel - the seam a later phase's real
    /// install/launch error handling reports into.
    #[allow(dead_code)]
    Failed { message: String },
}

impl InstallStatus {
    pub fn is_installed_or_better(&self) -> bool {
        matches!(
            self,
            InstallStatus::Installed { .. }
                | InstallStatus::UpdateAvailable { .. }
                | InstallStatus::Launching
                | InstallStatus::Running
        )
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
            (self.bytes_done as f64 / self.bytes_total as f64) as f32
        }
    }
}

/// One entry in the library - what a card/row/hero panel needs to draw
/// itself, independent of where the data actually came from.
#[derive(Debug, Clone, PartialEq)]
pub struct Game {
    pub app_id: AppId,
    pub name: String,
    /// PICS `common.type` (Game/DLC/Application/...), shown as a small tag.
    pub kind: String,
    pub depots: Vec<DepotId>,
    pub status: InstallStatus,
    pub last_played: Option<String>,
    /// A short blurb for the detail panel's description paragraph - mock
    /// content, same spirit as everything else in `data::mock`.
    pub description: String,
    /// Real cover/hero art bundled for this phase's mock library - see
    /// `data::art`'s doc comment for why these are real images rather than
    /// placeholder tiles.
    pub art: GameArt,
}

impl Game {
    pub fn initial(&self) -> String {
        self.name
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "?".to_string())
    }
}

/// The signed-in account, just what the title bar / account corner need.
#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub persona_name: String,
    pub steam_id: u64,
}

impl Account {
    /// The single uppercase letter shown on the account's circular avatar
    /// everywhere a real profile picture isn't fetched yet (nav rail,
    /// settings, login's "welcome back" card).
    pub fn initial(&self) -> String {
        self.persona_name
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "?".to_string())
    }
}
