//! Where Workshop files live and Valve's `appworkshop_<app>.acf` record.
//!
//! RustySteam installs a game into `<library root>/<game folder>`. The
//! Workshop folder sits next to the game folders, like in a Steam library:
//!
//! * `<library root>/workshop/content/<app>/<item>/` - the files of one item;
//! * `<library root>/workshop/downloads/rustysteam/<app>_<item>/` - a
//!   download that is still running (also used to resume);
//! * `<library root>/workshop/appworkshop_<app>.acf` - the record of which
//!   items are installed, in the format Valve's client writes.
//!
//! Entries that Valve's client wrote are kept when this module updates the
//! record.

use std::path::{Path, PathBuf};

use steam_vdf::Vdf;

use crate::error::WorkshopError;
use crate::model::InstalledWorkshopItem;

/// `<root>/workshop`.
pub fn workshop_dir(library_root: &Path) -> PathBuf {
    library_root.join("workshop")
}

/// `<root>/workshop/content/<app>`.
pub fn content_root(library_root: &Path, app_id: u32) -> PathBuf {
    workshop_dir(library_root).join("content").join(app_id.to_string())
}

/// `<root>/workshop/content/<app>/<item>`.
pub fn content_dir(library_root: &Path, app_id: u32, item_id: u64) -> PathBuf {
    content_root(library_root, app_id).join(item_id.to_string())
}

/// Staging folder where a download is built before it replaces the item folder.
pub fn staging_dir(library_root: &Path, app_id: u32, item_id: u64) -> PathBuf {
    workshop_dir(library_root)
        .join("downloads")
        .join("rustysteam")
        .join(format!("{app_id}_{item_id}"))
}

/// `<root>/workshop/appworkshop_<app>.acf`.
pub fn record_path(library_root: &Path, app_id: u32) -> PathBuf {
    workshop_dir(library_root).join(format!("appworkshop_{app_id}.acf"))
}

fn default_tree(app_id: u32) -> Vdf {
    Vdf::Obj(vec![
        ("appid".to_string(), Vdf::Str(app_id.to_string())),
        ("SizeOnDisk".to_string(), Vdf::Str("0".to_string())),
        ("NeedsUpdate".to_string(), Vdf::Str("0".to_string())),
        ("TimeLastUpdated".to_string(), Vdf::Str("0".to_string())),
        ("TimeLastAppRan".to_string(), Vdf::Str("0".to_string())),
        ("WorkshopItemsInstalled".to_string(), Vdf::Obj(Vec::new())),
        ("WorkshopItemDetails".to_string(), Vdf::Obj(Vec::new())),
    ])
}

fn load_tree(library_root: &Path, app_id: u32) -> Vdf {
    if let Ok(text) = std::fs::read_to_string(record_path(library_root, app_id)) {
        if let Ok((_root, tree)) = steam_vdf::parse(&text) {
            if matches!(tree, Vdf::Obj(_)) {
                return tree;
            }
        }
    }
    default_tree(app_id)
}

fn write_tree(library_root: &Path, app_id: u32, tree: &Vdf) -> Result<(), WorkshopError> {
    let dir = workshop_dir(library_root);
    std::fs::create_dir_all(&dir).map_err(|error| WorkshopError::Record(format!("creating the workshop folder: {error}")))?;
    let text = steam_vdf::write("AppWorkshop", tree);
    std::fs::write(record_path(library_root, app_id), text)
        .map_err(|error| WorkshopError::Record(format!("writing the workshop record: {error}")))
}

fn get_or_insert_obj<'a>(pairs: &'a mut Vec<(String, Vdf)>, key: &str) -> &'a mut Vec<(String, Vdf)> {
    if let Some(pos) = pairs.iter().position(|(name, _)| name.eq_ignore_ascii_case(key)) {
        if !matches!(pairs[pos].1, Vdf::Obj(_)) {
            pairs[pos].1 = Vdf::Obj(Vec::new());
        }
    } else {
        pairs.push((key.to_string(), Vdf::Obj(Vec::new())));
    }
    let pos = pairs
        .iter()
        .position(|(name, _)| name.eq_ignore_ascii_case(key))
        .unwrap_or(pairs.len() - 1);
    match &mut pairs[pos].1 {
        Vdf::Obj(inner) => inner,
        other => {
            *other = Vdf::Obj(Vec::new());
            match other {
                Vdf::Obj(inner) => inner,
                _ => unreachable!(),
            }
        }
    }
}

fn set_str(pairs: &mut Vec<(String, Vdf)>, key: &str, value: impl Into<String>) {
    let value = Vdf::Str(value.into());
    if let Some(pos) = pairs.iter().position(|(name, _)| name.eq_ignore_ascii_case(key)) {
        pairs[pos].1 = value;
        let mut i = pairs.len();
        while i > pos + 1 {
            i -= 1;
            if pairs[i].0.eq_ignore_ascii_case(key) {
                pairs.remove(i);
            }
        }
    } else {
        pairs.push((key.to_string(), value));
    }
}

fn remove_key(pairs: &mut Vec<(String, Vdf)>, key: &str) {
    pairs.retain(|(name, _)| !name.eq_ignore_ascii_case(key));
}

/// The items on disk for `app_id`, from the Workshop record.
pub fn read_installed(library_root: &Path, app_id: u32) -> Vec<InstalledWorkshopItem> {
    let tree = load_tree(library_root, app_id);
    let mut out = Vec::new();
    if let Some(entries) = tree.path("WorkshopItemsInstalled").and_then(Vdf::as_obj) {
        for (key, value) in entries {
            let Ok(item_id) = key.parse::<u64>() else {
                continue;
            };
            let size = value
                .get("size")
                .and_then(Vdf::as_str)
                .and_then(|text| text.parse().ok())
                .unwrap_or(0);
            let manifest_id = value
                .get("manifest")
                .and_then(Vdf::as_str)
                .and_then(|text| text.parse().ok())
                .unwrap_or(0);
            let time_updated = value
                .get("timeupdated")
                .and_then(Vdf::as_str)
                .and_then(|text| text.parse().ok())
                .unwrap_or(0);
            out.push(InstalledWorkshopItem {
                item_id,
                size,
                manifest_id,
                time_updated,
            });
        }
    }
    out.sort_by_key(|item| item.item_id);
    out
}

/// The manifest id on disk for one item, when it is installed.
pub fn installed_manifest(library_root: &Path, app_id: u32, item_id: u64) -> Option<u64> {
    read_installed(library_root, app_id)
        .into_iter()
        .find(|item| item.item_id == item_id)
        .map(|item| item.manifest_id)
}

fn total_size(pairs: &[(String, Vdf)]) -> u64 {
    pairs
        .iter()
        .filter_map(|(key, value)| {
            key.parse::<u64>().ok()?;
            value
                .get("size")
                .and_then(Vdf::as_str)
                .and_then(|text| text.parse::<u64>().ok())
        })
        .sum()
}

/// Record one finished download in `appworkshop_<app>.acf`.
pub fn record_install(
    library_root: &Path,
    app_id: u32,
    item: &InstalledWorkshopItem,
    account_id: u32,
    now: u32,
) -> Result<(), WorkshopError> {
    let mut tree = load_tree(library_root, app_id);
    let Vdf::Obj(root) = &mut tree else {
        return Err(WorkshopError::Record("the Workshop record is not an object".to_string()));
    };
    set_str(root, "appid", app_id.to_string());
    set_str(root, "TimeLastUpdated", now.to_string());
    let key = item.item_id.to_string();
    {
        let installed = get_or_insert_obj(root, "WorkshopItemsInstalled");
        remove_key(installed, &key);
        installed.push((
            key.clone(),
            Vdf::Obj(vec![
                ("size".to_string(), Vdf::Str(item.size.to_string())),
                ("timeupdated".to_string(), Vdf::Str(item.time_updated.to_string())),
                ("manifest".to_string(), Vdf::Str(item.manifest_id.to_string())),
            ]),
        ));
    }
    {
        let details = get_or_insert_obj(root, "WorkshopItemDetails");
        remove_key(details, &key);
        details.push((
            key,
            Vdf::Obj(vec![
                ("manifest".to_string(), Vdf::Str(item.manifest_id.to_string())),
                ("timeupdated".to_string(), Vdf::Str(item.time_updated.to_string())),
                ("timetouched".to_string(), Vdf::Str(now.to_string())),
                ("subscribedby".to_string(), Vdf::Str(account_id.to_string())),
                ("latest_manifest".to_string(), Vdf::Str(item.manifest_id.to_string())),
            ]),
        ));
    }
    let size = {
        let installed = get_or_insert_obj(root, "WorkshopItemsInstalled");
        total_size(installed)
    };
    set_str(root, "SizeOnDisk", size.to_string());
    write_tree(library_root, app_id, &tree)
}

/// Remove one item from `appworkshop_<app>.acf`.
pub fn record_remove(library_root: &Path, app_id: u32, item_id: u64, now: u32) -> Result<(), WorkshopError> {
    let path = record_path(library_root, app_id);
    if !path.exists() {
        return Ok(());
    }
    let mut tree = load_tree(library_root, app_id);
    let Vdf::Obj(root) = &mut tree else {
        return Err(WorkshopError::Record("the Workshop record is not an object".to_string()));
    };
    let key = item_id.to_string();
    let size = {
        let installed = get_or_insert_obj(root, "WorkshopItemsInstalled");
        remove_key(installed, &key);
        total_size(installed)
    };
    {
        let details = get_or_insert_obj(root, "WorkshopItemDetails");
        remove_key(details, &key);
    }
    set_str(root, "SizeOnDisk", size.to_string());
    set_str(root, "TimeLastUpdated", now.to_string());
    write_tree(library_root, app_id, &tree)
}

/// Remove only an unfinished download (the staging folder). The installed
/// folder and the record stay as they are. A missing folder is not an error.
pub fn remove_staging(library_root: &Path, app_id: u32, item_id: u64) -> Result<(), WorkshopError> {
    let staging = staging_dir(library_root, app_id, item_id);
    match std::fs::remove_dir_all(&staging) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(WorkshopError::Install(format!(
            "removing {}: {error}",
            staging.display()
        ))),
    }
}

/// Remove the downloaded files of one item (the finished folder and any
/// unfinished download). A missing folder is not an error.
pub fn remove_item_files(library_root: &Path, app_id: u32, item_id: u64) -> Result<(), WorkshopError> {
    let final_dir = content_dir(library_root, app_id, item_id);
    let staging = staging_dir(library_root, app_id, item_id);
    for dir in [final_dir, staging] {
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(WorkshopError::Install(format!(
                    "removing {}: {error}",
                    dir.display()
                )))
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rustysteam-workshop-test-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn record_install_and_remove_round_trip() {
        let root = temp_root("record");
        let item = InstalledWorkshopItem {
            item_id: 123456789,
            size: 4096,
            manifest_id: 987654321,
            time_updated: 1700000100,
        };
        record_install(&root, 440, &item, 12345, 1700000200).unwrap();
        let installed = read_installed(&root, 440);
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0], item);
        assert_eq!(installed_manifest(&root, 440, 123456789), Some(987654321));

        let text = std::fs::read_to_string(record_path(&root, 440)).unwrap();
        assert!(text.contains("WorkshopItemsInstalled"));
        assert!(text.contains("WorkshopItemDetails"));
        assert!(text.contains("\"SizeOnDisk\"\t\"4096\""));

        record_remove(&root, 440, 123456789, 1700000300).unwrap();
        assert!(read_installed(&root, 440).is_empty());
        let text = std::fs::read_to_string(record_path(&root, 440)).unwrap();
        assert!(text.contains("\"SizeOnDisk\"\t\"0\""));

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn keeps_foreign_entries_in_the_record() {
        let root = temp_root("foreign");
        std::fs::create_dir_all(workshop_dir(&root)).unwrap();
        let original = "\"AppWorkshop\"\n{\n\t\"appid\"\t\t\"440\"\n\t\"TimeLastAppRan\"\t\t\"111\"\n\t\"WorkshopItemsInstalled\"\n\t{\n\t\t\"555\"\n\t\t{\n\t\t\t\"size\"\t\t\"10\"\n\t\t\t\"timeupdated\"\t\t\"100\"\n\t\t\t\"manifest\"\t\t\"77\"\n\t\t}\n\t}\n}\n";
        std::fs::write(record_path(&root, 440), original).unwrap();
        let item = InstalledWorkshopItem {
            item_id: 999,
            size: 20,
            manifest_id: 88,
            time_updated: 200,
        };
        record_install(&root, 440, &item, 12345, 300).unwrap();
        let installed = read_installed(&root, 440);
        assert_eq!(installed.len(), 2);
        assert_eq!(installed[0].item_id, 555);
        assert_eq!(installed[0].manifest_id, 77);
        assert_eq!(installed[1].item_id, 999);
        let text = std::fs::read_to_string(record_path(&root, 440)).unwrap();
        assert!(text.contains("TimeLastAppRan"));
        assert!(text.contains("\"SizeOnDisk\"\t\"30\""));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn paths_follow_the_steam_layout() {
        let root = Path::new("C:/Games");
        assert_eq!(content_dir(root, 4000, 42), Path::new("C:/Games/workshop/content/4000/42"));
        assert_eq!(record_path(root, 4000), Path::new("C:/Games/workshop/appworkshop_4000.acf"));
        assert_eq!(
            staging_dir(root, 4000, 42),
            Path::new("C:/Games/workshop/downloads/rustysteam/4000_42")
        );
    }
}
