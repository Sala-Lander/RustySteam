//! Local install state: which depot is installed where, at which manifest
//! id - a small JSON file, analogous to (much simpler than) DepotDownloader's
//! `DepotConfigStore`. This is our own design (no protocol/wire format to
//! cross-check against a reference client), kept deliberately minimal:
//! enough for [`crate::install::install_depot`] to know whether it's doing
//! a fresh install or an update, and to report what's installed where.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StateError {
    #[error("reading install state from {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("install state at {path} was not valid JSON: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("writing install state to {path}: {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledDepot {
    pub app_id: u32,
    pub manifest_id: u64,
    pub install_dir: PathBuf,
}

/// All depots this client has installed, keyed by depot id.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InstallState {
    #[serde(default)]
    pub depots: HashMap<u32, InstalledDepot>,
}

impl InstallState {
    /// Load state from `path`. A missing file is not an error - it just
    /// means nothing has been installed yet - and returns the default
    /// (empty) state.
    pub fn load(path: &Path) -> Result<Self, StateError> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => {
                return Err(StateError::Read {
                    path: path.to_path_buf(),
                    source,
                })
            }
        };
        serde_json::from_str(&text).map_err(|source| StateError::Parse {
            path: path.to_path_buf(),
            source,
        })
    }

    /// Save state to `path`, atomically: write to a sibling temp file and
    /// rename it over the real path, so a crash mid-write (or a concurrent
    /// reader) never observes a half-written file.
    pub fn save(&self, path: &Path) -> Result<(), StateError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|source| StateError::Write {
                    path: path.to_path_buf(),
                    source,
                })?;
            }
        }

        let tmp_path = path.with_extension("json.tmp");
        let json = serde_json::to_string_pretty(self).expect("InstallState is always serializable");

        let write = |tmp_path: &Path| -> std::io::Result<()> {
            let mut file = std::fs::File::create(tmp_path)?;
            file.write_all(json.as_bytes())?;
            file.sync_all()?;
            std::fs::rename(tmp_path, path)?;
            Ok(())
        };
        write(&tmp_path).map_err(|source| StateError::Write {
            path: path.to_path_buf(),
            source,
        })
    }

    pub fn record_install(&mut self, depot_id: u32, app_id: u32, manifest_id: u64, install_dir: PathBuf) {
        self.depots.insert(
            depot_id,
            InstalledDepot {
                app_id,
                manifest_id,
                install_dir,
            },
        );
    }

    pub fn installed_manifest(&self, depot_id: u32) -> Option<u64> {
        self.depots.get(&depot_id).map(|d| d.manifest_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_loads_as_empty_default() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let state = InstallState::load(&path).unwrap();
        assert!(state.depots.is_empty());
    }

    #[test]
    fn round_trips_through_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("state.json");

        let mut state = InstallState::default();
        state.record_install(440, 440, 12345, PathBuf::from("/games/tf2"));
        state.save(&path).unwrap();

        let loaded = InstallState::load(&path).unwrap();
        assert_eq!(loaded.installed_manifest(440), Some(12345));
        assert_eq!(loaded.depots[&440].app_id, 440);
        assert_eq!(loaded.depots[&440].install_dir, PathBuf::from("/games/tf2"));
    }

    #[test]
    fn save_overwrites_cleanly_and_leaves_no_tmp_file_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");

        let mut state = InstallState::default();
        state.record_install(1, 1, 1, PathBuf::from("a"));
        state.save(&path).unwrap();

        state.record_install(1, 1, 2, PathBuf::from("a"));
        state.save(&path).unwrap();

        let loaded = InstallState::load(&path).unwrap();
        assert_eq!(loaded.installed_manifest(1), Some(2));
        assert!(!path.with_extension("json.tmp").exists());
    }
}
