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
//!
//! The six titles below (and their AppIDs/depot IDs) match the design
//! reference's own mock-up one for one, since its bundled cover/hero art
//! (see `data::art`) is keyed to exactly these games.

use std::path::PathBuf;
use std::time::Duration;

use crate::data::art;
use crate::data::model::{AppId, DepotId, Game, InstallStatus, Progress};

pub const MOCK_PERSONA: &str = "lander_calcoen";
pub const MOCK_STEAM_ID: u64 = 76561199572191147;

/// How long one simulated network step ("connecting", "signing in", ...)
/// takes - tuned so the loading states are visible without feeling slow.
pub const MOCK_STEP_DELAY: Duration = Duration::from_millis(650);

/// How often an in-progress mock install advances, and by how much.
pub const INSTALL_TICK: Duration = Duration::from_millis(400);
const INSTALL_TICK_FRACTION: f32 = 0.045;

pub fn initial_games() -> Vec<Game> {
    vec![
        Game {
            app_id: AppId(367_520),
            name: "Hollow Knight".to_string(),
            kind: "Game".to_string(),
            depots: vec![DepotId(367_521)],
            status: InstallStatus::Installing {
                progress: {
                    let mut p = fresh_progress(9_200_000_000);
                    p.bytes_done = 8_300_000_000;
                    p.bytes_per_sec = 128_900_000;
                    p
                },
            },
            last_played: None,
            description: "Verken het verlaten koninkrijk Hallownest. Een donkere metroidvania met scherpe gevechten en veel geheimen.".to_string(),
            art: art::hollow_knight(),
        },
        Game {
            app_id: AppId(1_145_360),
            name: "Hades".to_string(),
            kind: "Game".to_string(),
            depots: vec![DepotId(1_145_361)],
            status: InstallStatus::Installed {
                install_dir: PathBuf::from("C:/RustySteam/steamapps/common/Hades"),
                size_on_disk_bytes: 10_500_000_000,
            },
            last_played: Some("2 dagen geleden".to_string()),
            description: "Vecht je uit de onderwereld in deze roguelike van Supergiant Games, met een meeslepend verhaal dat bij elke dood verder gaat.".to_string(),
            art: art::hades(),
        },
        Game {
            app_id: AppId(504_230),
            name: "Celeste".to_string(),
            kind: "Game".to_string(),
            depots: vec![DepotId(504_231)],
            status: InstallStatus::NotInstalled,
            last_played: None,
            description: "Een precieze platformer over een berg beklimmen - en de innerlijke demonen die daarbij naar boven komen.".to_string(),
            art: art::celeste(),
        },
        Game {
            app_id: AppId(413_150),
            name: "Stardew Valley".to_string(),
            kind: "Game".to_string(),
            depots: vec![DepotId(413_151)],
            status: InstallStatus::Installed {
                install_dir: PathBuf::from("C:/RustySteam/steamapps/common/Stardew Valley"),
                size_on_disk_bytes: 512_000_000,
            },
            last_played: None,
            description: "Erf de oude boerderij van je opa en bouw een nieuw leven op - verbouw gewassen, leg vriendschappen en verken de mijnen.".to_string(),
            art: art::stardew_valley(),
        },
        Game {
            app_id: AppId(391_540),
            name: "Undertale".to_string(),
            kind: "Game".to_string(),
            depots: vec![DepotId(391_541)],
            status: InstallStatus::NotInstalled,
            last_played: None,
            description: "Een rollenspel waarin niemand hoeft te sterven - elk gevecht kan ook pratend worden opgelost.".to_string(),
            art: art::undertale(),
        },
        Game {
            app_id: AppId(1_289_310),
            name: "Helltaker".to_string(),
            kind: "Game".to_string(),
            depots: vec![DepotId(1_289_311)],
            status: InstallStatus::NotInstalled,
            last_played: Some("3 weken geleden".to_string()),
            description: "Een kort puzzelavontuur over een man die een harem van demonen wil verzamelen.".to_string(),
            art: art::helltaker(),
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
