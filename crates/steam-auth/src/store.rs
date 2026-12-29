use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredLogin {

    pub account_name: String,

    pub steam_id: u64,

    pub refresh_token: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guard_data: Option<String>,

    #[serde(default)]
    pub saved_at: u64,
}

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("reading stored login {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("writing stored login {path}: {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("stored login {path} is corrupt: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
}

pub fn default_session_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA")
            .map(|dir| PathBuf::from(dir).join("RustySteam").join("session.json"))
    }
    #[cfg(not(windows))]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
        Some(base.join("rustysteam").join("session.json"))
    }
}

pub fn load_session(path: &Path) -> Result<Option<StoredLogin>, StoreError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(StoreError::Read {
                path: path.to_path_buf(),
                source,
            })
        }
    };
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|source| StoreError::Parse {
            path: path.to_path_buf(),
            source,
        })
}

pub fn save_session(path: &Path, login: &StoredLogin) -> Result<(), StoreError> {
    let json = serde_json::to_string_pretty(login).expect("StoredLogin always serializes");
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|source| StoreError::Write {
                path: path.to_path_buf(),
                source,
            })?;
        }
    }

    let tmp_path = path.with_extension("json.tmp");
    write_private(&tmp_path, json.as_bytes()).map_err(|source| StoreError::Write {
        path: path.to_path_buf(),
        source,
    })?;
    std::fs::rename(&tmp_path, path).map_err(|source| {
        let _ = std::fs::remove_file(&tmp_path);
        StoreError::Write {
            path: path.to_path_buf(),
            source,
        }
    })?;
    Ok(())
}

pub fn remove_session(path: &Path) -> Result<(), StoreError> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(StoreError::Write {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_session_path(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir()
            .join(format!("rustysteam-store-test-{tag}-{}-{nanos}", std::process::id()))
            .join("session.json")
    }

    fn sample_login() -> StoredLogin {
        StoredLogin {
            account_name: "sala_lander".to_string(),
            steam_id: 76561198000000000,
            refresh_token: "not-a-real-token".to_string(),
            guard_data: Some("guard-blob".to_string()),
            saved_at: 1_700_000_000,
        }
    }

    #[test]
    fn saves_loads_and_removes_a_login() {
        let path = temp_session_path("roundtrip");
        assert_eq!(load_session(&path).unwrap(), None);

        let login = sample_login();
        save_session(&path, &login).unwrap();
        assert_eq!(load_session(&path).unwrap(), Some(login));

        assert!(!path.with_extension("json.tmp").exists());

        remove_session(&path).unwrap();
        assert_eq!(load_session(&path).unwrap(), None);

        remove_session(&path).unwrap();

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn optional_fields_may_be_absent_in_the_file() {
        let path = temp_session_path("minimal");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            r#"{ "account_name": "a", "steam_id": 1, "refresh_token": "t" }"#,
        )
        .unwrap();

        let login = load_session(&path).unwrap().expect("should load");
        assert_eq!(login.guard_data, None);
        assert_eq!(login.saved_at, 0);

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_corrupt_file_is_an_error_not_none() {
        let path = temp_session_path("corrupt");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "not json").unwrap();

        let err = load_session(&path).unwrap_err();
        assert!(matches!(err, StoreError::Parse { .. }));

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
