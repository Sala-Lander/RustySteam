//! Example data for the UI-only phase. Everything here is mock content that
//! mirrors the design reference one to one; a later phase swaps this module
//! for the real backend crates without changing the model.

use std::path::PathBuf;

use super::art;
use super::model::{mb_to_bytes, Account, AppId, DepotInfo, Game, InstallStatus, Progress};

pub fn default_install_dir() -> String {
    "C:\\Users\\Lander Calcoen\\Downloads\\Games".to_string()
}

pub fn default_persona() -> &'static str {
    "lander_calcoen"
}

pub fn account_for(persona_name: String) -> Account {
    Account { persona_name, steam_id: 76_561_199_572_191_147 }
}

pub fn initial_games() -> Vec<Game> {
    let dir = PathBuf::from(default_install_dir());

    let hollow_total = mb_to_bytes(9420.0);
    let hollow_progress = Progress {
        bytes_done: (hollow_total as f64 * 0.874) as u64,
        bytes_total: hollow_total,
        bytes_per_sec: mb_to_bytes(128.9),
    };

    vec![
        Game {
            app_id: AppId(1289310),
            name: "Helltaker".into(),
            kind: "Game".into(),
            developer: "vanripper".into(),
            genre: "Puzzelavontuur".into(),
            description: "Helltaker is een korte puzzelgame over een man die wakker wordt in de hel. Hij wil een harem van demonenmeisjes verzamelen. Duw stenen, ontwijk spijkers en verover hun hart.".into(),
            size_mb: 65.0,
            size_label: "65 MB".into(),
            playtime: "0 min".into(),
            last_played: "vandaag".into(),
            depots: vec![
                DepotInfo { id: 1289311, name: "Windows 64-bit".into(), note: "spelbestanden, met Helltaker.exe".into() },
                DepotInfo { id: 1289315, name: "Lokaal".into(), note: "taalbestanden (JSON)".into() },
            ],
            depots_intro: Some("Alleen depot 1289311 bevat Helltaker.exe. Depot 1289315 bevat alleen de taalbestanden in local\\ en localHM\\.".into()),
            speed_base: 50.0,
            status: InstallStatus::Installed { install_dir: dir.clone(), size_on_disk_bytes: mb_to_bytes(65.0) },
            art: art::helltaker(),
        },
        Game {
            app_id: AppId(504230),
            name: "Celeste".into(),
            kind: "Game".into(),
            developer: "Maddy Makes Games".into(),
            genre: "Platformer".into(),
            description: "Help Madeline om de berg Celeste te beklimmen. Een strakke platformer over moed, angst en heel veel vallen en opstaan.".into(),
            size_mb: 1250.0,
            size_label: "1,2 GB".into(),
            playtime: "—".into(),
            last_played: "—".into(),
            depots: Vec::new(),
            depots_intro: None,
            speed_base: 78.0,
            status: InstallStatus::NotInstalled,
            art: art::celeste(),
        },
        Game {
            app_id: AppId(1145360),
            name: "Hades".into(),
            kind: "Game".into(),
            developer: "Supergiant Games".into(),
            genre: "Roguelike-actie".into(),
            description: "Baan je een weg uit de onderwereld als prins Zagreus. Elke poging maakt je sterker, met hulp van de goden van de Olympus.".into(),
            size_mb: 10800.0,
            size_label: "10,5 GB".into(),
            playtime: "22 uur".into(),
            last_played: "gisteren".into(),
            depots: Vec::new(),
            depots_intro: None,
            speed_base: 140.0,
            status: InstallStatus::Installed { install_dir: dir.clone(), size_on_disk_bytes: mb_to_bytes(10800.0) },
            art: art::hades(),
        },
        Game {
            app_id: AppId(367520),
            name: "Hollow Knight".into(),
            kind: "Game".into(),
            developer: "Team Cherry".into(),
            genre: "Metroidvania".into(),
            description: "Verken het verlaten koninkrijk Hallownest. Een donkere metroidvania met scherpe gevechten en veel geheimen.".into(),
            size_mb: 9420.0,
            size_label: "9,2 GB".into(),
            playtime: "—".into(),
            last_played: "—".into(),
            depots: Vec::new(),
            depots_intro: None,
            speed_base: 128.0,
            status: InstallStatus::Installing { progress: hollow_progress },
            art: art::hollow_knight(),
        },
        Game {
            app_id: AppId(413150),
            name: "Stardew Valley".into(),
            kind: "Game".into(),
            developer: "ConcernedApe".into(),
            genre: "Boerderij-sim".into(),
            description: "Erf je opa's oude boerderij en bouw een nieuw leven op. Verbouw gewassen, verzorg dieren en leer de dorpelingen kennen.".into(),
            size_mb: 512.0,
            size_label: "512 MB".into(),
            playtime: "48 uur".into(),
            last_played: "3 dagen geleden".into(),
            depots: Vec::new(),
            depots_intro: None,
            speed_base: 64.0,
            status: InstallStatus::Installed { install_dir: dir.clone(), size_on_disk_bytes: mb_to_bytes(512.0) },
            art: art::stardew_valley(),
        },
        Game {
            app_id: AppId(391540),
            name: "Undertale".into(),
            kind: "Game".into(),
            developer: "tobyfox".into(),
            genre: "RPG".into(),
            description: "Een RPG waarin je geen enkele vijand hoeft te verslaan. Elke keuze telt.".into(),
            size_mb: 205.0,
            size_label: "205 MB".into(),
            playtime: "—".into(),
            last_played: "—".into(),
            depots: Vec::new(),
            depots_intro: None,
            speed_base: 68.0,
            status: InstallStatus::NotInstalled,
            art: art::undertale(),
        },
    ]
}
