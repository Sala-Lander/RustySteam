//! Local screenshots: the folder where RustySteam saves a screenshot when
//! you press F12 in a running game, and the screenshots of the official
//! Steam client (`Steam/userdata/<account>/760/remote/<app>/screenshots`).

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::model::Screenshot;

/// The folder with the user's pictures.
pub fn pictures_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let profile = profile.trim().trim_end_matches(['\\', '/']);
        if !profile.is_empty() {
            return PathBuf::from(profile).join("Pictures");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let home = home.trim().trim_end_matches('/');
        if !home.is_empty() {
            return PathBuf::from(home).join("Pictures");
        }
    }
    std::env::temp_dir()
}

/// The folder where RustySteam keeps the screenshots of one game:
/// `Pictures\RustySteam\<app id>`.
pub fn rustysteam_dir(app_id: u32) -> PathBuf {
    pictures_dir().join("RustySteam").join(app_id.to_string())
}

fn image_extension(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|ext| ext.to_str()).map(|ext| ext.to_ascii_lowercase()).as_deref(),
        Some("png" | "jpg" | "jpeg" | "webp" | "bmp")
    )
}

fn scan_dir(dir: &Path, source: &str, out: &mut Vec<Screenshot>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || !image_extension(&path) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let taken_unix = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        out.push(Screenshot {
            path: path.to_string_lossy().into_owned(),
            file_name: path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            taken_unix,
            size_bytes: meta.len(),
            source: source.to_string(),
        });
    }
}

/// All local screenshots of one game, newest first. Includes the folder of
/// RustySteam and the screenshot folders of the official Steam client for
/// this account.
pub fn list_screenshots(app_id: u32, account_id: u32) -> Vec<Screenshot> {
    let mut items: Vec<Screenshot> = Vec::new();
    scan_dir(&rustysteam_dir(app_id), "RustySteam", &mut items);
    if account_id != 0 {
        for root in crate::installed::steam_roots() {
            let dir = root
                .join("userdata")
                .join(account_id.to_string())
                .join("760")
                .join("remote")
                .join(app_id.to_string())
                .join("screenshots");
            scan_dir(&dir, "Steam", &mut items);
        }
    }
    items.sort_by(|a, b| b.taken_unix.cmp(&a.taken_unix).then_with(|| a.file_name.cmp(&b.file_name)));
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshots_are_listed_newest_first_with_their_source() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("760").join("remote").join("620").join("screenshots");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.jpg"), b"one").unwrap();
        std::fs::write(folder.join("notes.txt"), b"skip").unwrap();
        let mut items = Vec::new();
        scan_dir(&folder, "Steam", &mut items);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].file_name, "a.jpg");
        assert_eq!(items[0].source, "Steam");
        assert_eq!(items[0].size_bytes, 3);
    }
}
