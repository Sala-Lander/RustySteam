//! What is installed on disk: read back from the `appmanifest_*.acf` files
//! this client writes next to each game folder, and removed again on
//! uninstall or a cancelled download.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use steam_vdf::Vdf;

/// One installed game found on disk.
#[derive(Debug, Clone, PartialEq)]
pub struct InstalledOnDisk {
    pub install_dir: PathBuf,
    pub size_bytes: u64,
}

/// Where the manifest of an app lives: next to its game folder.
pub fn acf_path(base_dir: &Path, app_id: u32) -> PathBuf {
    base_dir.join(format!("appmanifest_{app_id}.acf"))
}

/// Read the game folder for one app from its manifest.
pub fn read_installed(base_dir: &Path, app_id: u32) -> Option<InstalledOnDisk> {
    let text = std::fs::read_to_string(acf_path(base_dir, app_id)).ok()?;
    let (_, vdf) = steam_vdf::parse(&text).ok()?;
    let dir_name = vdf.get("installdir").and_then(Vdf::as_str)?;
    let install_dir = base_dir.join(dir_name);
    if !install_dir.is_dir() {
        return None;
    }
    let size_bytes = vdf
        .get("SizeOnDisk")
        .and_then(Vdf::as_str)
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    Some(InstalledOnDisk { install_dir, size_bytes })
}

/// Scan `base_dir` for installed games. The manifests are the truth: a
/// manifest whose game folder is gone does not count.
pub fn scan(base_dir: &Path) -> HashMap<u32, InstalledOnDisk> {
    let mut found = HashMap::new();
    let Ok(entries) = std::fs::read_dir(base_dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("acf") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let Some(id_text) = stem.strip_prefix("appmanifest_") else {
            continue;
        };
        let Ok(app_id) = id_text.parse::<u32>() else {
            continue;
        };
        if let Some(on_disk) = read_installed(base_dir, app_id) {
            found.insert(app_id, on_disk);
        }
    }
    found
}

/// Remove a game folder and its manifest. Missing files are fine.
pub fn remove_install(base_dir: &Path, app_id: u32, install_dir: Option<&Path>) -> Result<(), String> {
    if let Some(dir) = install_dir {
        match std::fs::remove_dir_all(dir) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("Could not remove {}: {error}", dir.display())),
        }
    }
    let manifest_dir = install_dir.and_then(Path::parent).unwrap_or(base_dir);
    let acf = acf_path(manifest_dir, app_id);
    match std::fs::remove_file(&acf) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("Could not remove {}: {error}", acf.display())),
    }
    Ok(())
}

/// Turn a game name into a folder name that is safe on Windows.
pub fn game_dir_name(name: &str, app_id: u32) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.').trim();
    if trimmed.is_empty() {
        format!("App {app_id}")
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_game_folder_names() {
        assert_eq!(game_dir_name("Half-Life 2", 220), "Half-Life 2");
        assert_eq!(game_dir_name("A/B:C*?", 10), "A_B_C__");
        assert_eq!(game_dir_name("   ", 10), "App 10");
    }

    #[test]
    fn scans_manifests_and_ignores_dead_ones() {
        let dir = std::env::temp_dir().join(format!("rustysteam-test-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Helltaker")).unwrap();
        let acf = dir.join("appmanifest_1289310.acf");
        std::fs::write(
            &acf,
            "\"AppState\"\n{\n\t\"appid\"\t\t\"1289310\"\n\t\"installdir\"\t\t\"Helltaker\"\n\t\"SizeOnDisk\"\t\t\"68000000\"\n}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("appmanifest_440.acf"),
            "\"AppState\"\n{\n\t\"appid\"\t\t\"440\"\n\t\"installdir\"\t\t\"TF2\"\n}\n",
        )
        .unwrap();

        let found = scan(&dir);
        assert_eq!(found.len(), 1);
        let entry = &found[&1289310];
        assert_eq!(entry.install_dir, dir.join("Helltaker"));
        assert_eq!(entry.size_bytes, 68_000_000);

        remove_install(&dir, 1289310, Some(&entry.install_dir)).unwrap();
        assert!(!acf.exists());
        assert!(!dir.join("Helltaker").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
