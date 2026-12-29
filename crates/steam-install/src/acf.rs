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

#[derive(Debug, Clone, Copy)]
pub struct AcfDepot {
    pub depot_id: u32,
    pub manifest_id: u64,

    pub size_bytes: u64,
}

pub struct AppManifestInfo<'a> {
    pub app_id: u32,

    pub name: Option<&'a str>,

    pub install_dir: &'a Path,

    pub build_id: u64,

    pub last_updated: u64,

    pub last_owner: Option<u64>,
    pub depots: &'a [AcfDepot],
}

fn obj(pairs: Vec<(&str, Vdf)>) -> Vdf {
    Vdf::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn s(value: impl ToString) -> Vdf {
    Vdf::Str(value.to_string())
}

fn build_app_state(info: &AppManifestInfo<'_>) -> Vdf {
    let total_size: u64 = info.depots.iter().map(|d| d.size_bytes).sum();

    let mut fields: Vec<(&str, Vdf)> = vec![
        ("appid", s(info.app_id)),

        ("Universe", s(1)),
        (
            "installdir",
            s(info
                .install_dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()),
        ),

        ("StateFlags", s(4)),
        ("LastUpdated", s(info.last_updated)),
        ("UpdateResult", s(0)),
        ("SizeOnDisk", s(total_size)),
        ("StagingSize", s(0)),
        ("buildid", s(info.build_id)),
        ("TargetBuildID", s(info.build_id)),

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

    fields.push(("UserConfig", obj(vec![])));
    fields.push(("MountedConfig", obj(vec![])));

    obj(fields)
}

pub fn write_app_manifest(info: &AppManifestInfo<'_>) -> Result<PathBuf, AcfError> {
    if info.install_dir.file_name().is_none() {
        return Err(AcfError::NoInstallDirName(info.install_dir.to_path_buf()));
    }

    let manifest_dir = info.install_dir.parent().unwrap_or(info.install_dir);
    let manifest_path = manifest_dir.join(format!("appmanifest_{}.acf", info.app_id));

    let tree = build_app_state(info);
    let rendered = steam_vdf::write("AppState", &tree);

    let write = || -> std::io::Result<()> {
        crate::atomic::write(&manifest_path, rendered.as_bytes())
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
