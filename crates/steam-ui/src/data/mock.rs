//! Placeholder data for this UI-shell phase: a small, realistic-looking
//! library and an account to land on after the mock login flow succeeds.
//!
//! Nothing here touches the network - every app id below is a real,
//! well-known Steam app (so names/ids line up with what `steam-cli` would
//! actually fetch via PICS) but the install state, progress and "last
//! played" strings are invented to exercise every screen state at once.
//! Wiring this up to [`steam_content::get_app_info`] /
//! [`steam_content::public_manifest_gid`] /
//! [`steam_install::InstallState`] for real is the next phase's job; this
//! module is the seam that gets replaced.

use std::path::PathBuf;
use std::time::Duration;

use crate::data::model::{AppId, DepotId, Game, InstallStatus, Progress, TileAccent};

pub const MOCK_PERSONA: &str = "RustySteam Tester";
pub const MOCK_STEAM_ID: u64 = 76561197960287930;

/// How long one simulated network step ("connecting", "signing in", ...)
/// takes - tuned so the loading states are visible without feeling slow.
pub const MOCK_STEP_DELAY: Duration = Duration::from_millis(650);

/// How often an in-progress mock install advances, and by how much.
pub const INSTALL_TICK: Duration = Duration::from_millis(400);
const INSTALL_TICK_FRACTION: f32 = 0.045;

pub fn initial_games() -> Vec<Game> {
    vec![
        Game {
            app_id: AppId(440),
            name: "Team Fortress 2".to_string(),
            kind: "Game".to_string(),
            depots: vec![DepotId(441)],
            status: InstallStatus::Installed {
                install_dir: PathBuf::from("C:/RustySteam/steamapps/common/Team Fortress 2"),
                size_on_disk_bytes: 18_900_000_000,
            },
            last_played: Some("2 dagen geleden".to_string()),
            accent: TileAccent::Primary,
        },
        Game {
            app_id: AppId(730),
            name: "Counter-Strike 2".to_string(),
            kind: "Game".to_string(),
            depots: vec![DepotId(731)],
            status: InstallStatus::UpdateAvailable {
                install_dir: PathBuf::from("C:/RustySteam/steamapps/common/Counter-Strike Global Offensive"),
            },
            last_played: Some("Gisteren".to_string()),
            accent: TileAccent::Warning,
        },
        Game {
            app_id: AppId(570),
            name: "Dota 2".to_string(),
            kind: "Game".to_string(),
            depots: vec![DepotId(571)],
            status: InstallStatus::NotInstalled,
            last_played: None,
            accent: TileAccent::Danger,
        },
        Game {
            app_id: AppId(1172470),
            name: "Apex Legends".to_string(),
            kind: "Game".to_string(),
            depots: vec![DepotId(1172471)],
            status: InstallStatus::NotInstalled,
            last_played: Some("3 weken geleden".to_string()),
            accent: TileAccent::Success,
        },
        Game {
            app_id: AppId(1245620),
            name: "ELDEN RING".to_string(),
            kind: "Game".to_string(),
            depots: vec![DepotId(1245621)],
            status: InstallStatus::NotInstalled,
            last_played: None,
            accent: TileAccent::Primary,
        },
    ]
}

/// Advance one in-progress mock install by one tick. Returns `true` once it
/// reaches 100% (the caller flips the status to `Installed` on that tick).
pub fn advance_install(progress: &mut Progress) -> bool {
    let step = (progress.bytes_total as f32 * INSTALL_TICK_FRACTION) as u64;
    progress.bytes_done = (progress.bytes_done + step.max(1)).min(progress.bytes_total);
    progress.bytes_per_sec = (step as f64 / INSTALL_TICK.as_secs_f64()) as u64;
    progress.bytes_done >= progress.bytes_total
}

pub fn fresh_progress(total_bytes: u64) -> Progress {
    Progress {
        bytes_done: 0,
        bytes_total: total_bytes,
        bytes_per_sec: 0,
    }
}
