//! Writing a real, Valve-compatible `appmanifest_<appid>.acf` file - the
//! same text-VDF file the official Steam client keeps, one per installed
//! app, in a library's `steamapps/` folder.
//!
//! This is purely additive to [`crate::state::InstallState`] (this
//! project's own minimal JSON file, used internally for resume/diff-update
//! decisions): writing an `.acf` manifest never replaces that, and nothing
//! in this crate reads one back. The point is that an ACF-aware tool - the
//! real Steam client pointed at this folder as a library, a launcher like
//! Lutris/Heroic, a library scanner, anything that already knows how to
//! parse `appmanifest_*.acf` - can recognize what this client installed.
//!
//! **Honest limitation on the directory layout**: the real Steam client
//! expects a whole library folder shaped as
//! `<Library>/steamapps/appmanifest_<appid>.acf` next to
//! `<Library>/steamapps/common/<installdir>/`, with a `libraryfolders.vdf`
//! listing each library. This project's `install_dir` (what the caller
//! passes to [`crate::install_depot`]) is an arbitrary directory with no
//! such structure imposed on it, and this module doesn't change that -
//! restructuring every install into a real `steamapps/common/` layout is a
//! bigger, separate decision this project hasn't made. Instead,
//! [`write_app_manifest`] writes the `.acf` file as a sibling of
//! `install_dir` (i.e. into `install_dir`'s parent), with `installdir` set
//! to `install_dir`'s own final path component - exactly the relationship
//! a real `steamapps/appmanifest_X.acf` has to its matching
//! `steamapps/common/<installdir>/`, just without the surrounding
//! `steamapps`/`common` folder names. A caller that does want the full
//! real layout can simply choose an `install_dir` of
//! `<library>/steamapps/common/<name>` in the first place - this function
//! doesn't care either way.
//!
//! Field names, types, and `StateFlags` bit meanings below are cross-checked
//! against the `steamlocate` crate (`v2.0.1`, `src/app.rs`), an actively
//! maintained, widely used Rust library for *locating and reading* real
//! Steam installs (it credits Lutris's own `steam.rst` docs for the
//! `StateFlags` bit meanings) - not guessed. Exact on-disk formatting (tab
//! indentation, brace placement, trailing newline) is `steam-vdf`'s
//! [`steam_vdf::write`], itself checked byte-for-byte against a real
//! `libraryfolders.vdf` fixture - see that function's docs.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use steam_vdf::Vdf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AcfError {
    #[error("install_dir {0:?} has no final path component to use as the manifest's installdir")]
    NoInstallDirName(PathBuf),
    #[error("writing {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// One depot entry under the manifest's `InstalledDepots` block.
#[derive(Debug, Clone, Copy)]
pub struct AcfDepot {
    pub depot_id: u32,
    pub manifest_id: u64,
    /// The depot's total uncompressed size, in bytes - from the depot
    /// manifest's own metadata (`ContentManifestMetadata.cb_disk_original`,
    /// confirmed authoritative and exact, rather than re-derived from
    /// `InstallStats` which can under-count on a partial resume).
    pub size_bytes: u64,
}

/// Everything [`write_app_manifest`] needs to know about one installed app.
/// Only `app_id` and `install_dir` are truly required by the real format
/// (see `steamlocate`'s field table in this module's docs); everything
/// else is written as `0`/empty when the caller doesn't have it rather
/// than guessed, since a `0` in these particular fields (not, say,
/// `StateFlags`) is itself meaningful to a reader ("unknown"/"none") and
/// not misleading.
pub struct AppManifestInfo<'a> {
    pub app_id: u32,
    /// The app's display name (`AppInfo`'s own `common.name`, if the
    /// caller fetched PICS info) - omitted from the file entirely if not
    /// given, which real Steam itself tolerates (the field is optional).
    pub name: Option<&'a str>,
    /// Where this app is installed - the manifest is written as a sibling
    /// of this directory; see this module's doc comment for why, and for
    /// how `installdir` is derived from it.
    pub install_dir: &'a Path,
    /// The depot/branch build id (`app_info`'s
    /// `depots.branches.public.buildid`, if the caller looked it up - this
    /// project doesn't parse that path anywhere yet) - `0` if unknown.
    pub build_id: u64,
    /// Unix timestamp (seconds) this manifest was written - real Steam
    /// stamps `LastUpdated` the same way.
    pub last_updated: u64,
    /// The SteamID that installed this app (`LoggedOnSession::steam_id`),
    /// if the caller has an active logged-on session - omitted if not.
    pub last_owner: Option<u64>,
    pub depots: &'a [AcfDepot],
}

fn obj(pairs: Vec<(&str, Vdf)>) -> Vdf {
    Vdf::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn s(value: impl ToString) -> Vdf {
    Vdf::Str(value.to_string())
}

/// Build the `AppState` tree for `info`. Split out from
/// [`write_app_manifest`] so the tree itself (which is what actually needs
/// to match the real schema) is unit-testable without touching a
/// filesystem.
fn build_app_state(info: &AppManifestInfo<'_>) -> Vdf {
    let total_size: u64 = info.depots.iter().map(|d| d.size_bytes).sum();

    let mut fields: Vec<(&str, Vdf)> = vec![
        ("appid", s(info.app_id)),
        // The real, public Steam network is the only universe this whole
        // project targets (see steam-crypto's hardcoded "Public" RSA key),
        // so this is always 1 - never anything the caller supplies.
        ("Universe", s(1)),
        (
            "installdir",
            s(info
                .install_dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()),
        ),
        // StateFlags bit 2 (value 4) = FullyInstalled, confirmed against
        // steamlocate's StateFlags::from_bit_offset - this function is
        // only ever called after install_depot finished successfully, so
        // that's the only value it ever writes.
        ("StateFlags", s(4)),
        ("LastUpdated", s(info.last_updated)),
        ("UpdateResult", s(0)),
        ("SizeOnDisk", s(total_size)),
        ("StagingSize", s(0)),
        ("buildid", s(info.build_id)),
        ("TargetBuildID", s(info.build_id)),
        // All four Bytes* fields equal (nothing left to transfer) is what
        // real Steam itself writes once an app is fully installed and
        // idle - not just "0 because unknown".
        ("BytesToDownload", s(total_size)),
        ("BytesDownloaded", s(total_size)),
        ("BytesToStage", s(total_size)),
        ("BytesStaged", s(total_size)),
    ];

    if let Some(name) = info.name {
        fields.push(("name", s(name)));
    }
    if let Some(last_owner) = info.last_owner {
        fields.push(("LastOwner", s(last_owner)));
    }

    let installed_depots = info
        .depots
        .iter()
        .map(|d| {
            (
                d.depot_id.to_string(),
                obj(vec![("manifest", s(d.manifest_id)), ("size", s(d.size_bytes))]),
            )
        })
        .collect();
    fields.push(("InstalledDepots", Vdf::Obj(installed_depots)));

    // Real Steam always writes these two blocks even when empty - some
    // ACF readers assume their presence rather than treating them as
    // optional, so they're included unconditionally rather than skipped.
    fields.push(("UserConfig", obj(vec![])));
    fields.push(("MountedConfig", obj(vec![])));

    obj(fields)
}

/// Write `info` as `appmanifest_<app_id>.acf`, as a sibling of
/// `info.install_dir` - see this module's doc comment for why there, and
/// for the directory-layout limitation that implies.
pub fn write_app_manifest(info: &AppManifestInfo<'_>) -> Result<PathBuf, AcfError> {
    if info.install_dir.file_name().is_none() {
        return Err(AcfError::NoInstallDirName(info.install_dir.to_path_buf()));
    }

    let manifest_dir = info.install_dir.parent().unwrap_or(info.install_dir);
    let manifest_path = manifest_dir.join(format!("appmanifest_{}.acf", info.app_id));

    let tree = build_app_state(info);
    let rendered = steam_vdf::write("AppState", &tree);

    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(manifest_dir)?;
        let mut file = std::fs::File::create(&manifest_path)?;
        file.write_all(rendered.as_bytes())?;
        Ok(())
    };
    write().map_err(|source| AcfError::Io {
        path: manifest_path.clone(),
        source,
    })?;

    Ok(manifest_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_info<'a>(install_dir: &'a Path, depots: &'a [AcfDepot]) -> AppManifestInfo<'a> {
        AppManifestInfo {
            app_id: 440,
            name: Some("Team Fortress 2"),
            install_dir,
            build_id: 12345,
            last_updated: 1_700_000_000,
            last_owner: Some(76561198000000000),
            depots,
        }
    }

    #[test]
    fn builds_the_expected_appstate_tree() {
        let install_dir = Path::new("C:/Games/Team Fortress 2");
        let depots = [AcfDepot {
            depot_id: 441,
            manifest_id: 123456789,
            size_bytes: 1000,
        }];
        let info = sample_info(install_dir, &depots);
        let tree = build_app_state(&info);

        assert_eq!(tree.get("appid").and_then(Vdf::as_str), Some("440"));
        assert_eq!(tree.get("Universe").and_then(Vdf::as_str), Some("1"));
        assert_eq!(
            tree.get("installdir").and_then(Vdf::as_str),
            Some("Team Fortress 2")
        );
        assert_eq!(tree.get("StateFlags").and_then(Vdf::as_str), Some("4"));
        assert_eq!(tree.get("name").and_then(Vdf::as_str), Some("Team Fortress 2"));
        assert_eq!(tree.get("SizeOnDisk").and_then(Vdf::as_str), Some("1000"));
        assert_eq!(tree.get("BytesDownloaded").and_then(Vdf::as_str), Some("1000"));
        assert_eq!(tree.get("buildid").and_then(Vdf::as_str), Some("12345"));
        assert_eq!(
            tree.get("LastOwner").and_then(Vdf::as_str),
            Some("76561198000000000")
        );

        let manifest_gid = tree.path("InstalledDepots.441.manifest").and_then(Vdf::as_str);
        assert_eq!(manifest_gid, Some("123456789"));
        let size = tree.path("InstalledDepots.441.size").and_then(Vdf::as_str);
        assert_eq!(size, Some("1000"));

        assert!(tree.get("UserConfig").and_then(Vdf::as_obj).unwrap().is_empty());
    }

    #[test]
    fn name_and_last_owner_are_omitted_when_not_given() {
        let install_dir = Path::new("C:/Games/Foo");
        let info = AppManifestInfo {
            app_id: 1,
            name: None,
            install_dir,
            build_id: 0,
            last_updated: 0,
            last_owner: None,
            depots: &[],
        };
        let tree = build_app_state(&info);
        assert!(tree.get("name").is_none());
        assert!(tree.get("LastOwner").is_none());
    }

    #[test]
    fn sums_size_on_disk_across_multiple_depots() {
        let install_dir = Path::new("C:/Games/Foo");
        let depots = [
            AcfDepot {
                depot_id: 1,
                manifest_id: 1,
                size_bytes: 300,
            },
            AcfDepot {
                depot_id: 2,
                manifest_id: 2,
                size_bytes: 700,
            },
        ];
        let info = sample_info(install_dir, &depots);
        let tree = build_app_state(&info);
        assert_eq!(tree.get("SizeOnDisk").and_then(Vdf::as_str), Some("1000"));
    }

    #[test]
    fn writes_the_manifest_as_a_sibling_of_install_dir() {
        let root = tempfile::tempdir().unwrap();
        let install_dir = root.path().join("Team Fortress 2");
        std::fs::create_dir_all(&install_dir).unwrap();

        let depots = [AcfDepot {
            depot_id: 441,
            manifest_id: 1,
            size_bytes: 10,
        }];
        let info = sample_info(&install_dir, &depots);
        let manifest_path = write_app_manifest(&info).unwrap();

        assert_eq!(manifest_path, root.path().join("appmanifest_440.acf"));
        let contents = std::fs::read_to_string(&manifest_path).unwrap();
        assert!(contents.starts_with("\"AppState\"\n{\n"));
        assert!(contents.ends_with("}\n"));
        assert!(contents.contains("\"appid\"\t\"440\""));

        // And it round-trips through steam-vdf's own parser.
        let (key, parsed) = steam_vdf::parse(&contents).unwrap();
        assert_eq!(key, "AppState");
        assert_eq!(parsed.path("InstalledDepots.441.manifest").and_then(Vdf::as_str), Some("1"));
    }

    #[test]
    fn rejects_an_install_dir_with_no_final_component() {
        let info = AppManifestInfo {
            app_id: 1,
            name: None,
            install_dir: Path::new("/"),
            build_id: 0,
            last_updated: 0,
            last_owner: None,
            depots: &[],
        };
        assert!(matches!(write_app_manifest(&info), Err(AcfError::NoInstallDirName(_))));
    }
}
