//! Saving a login between runs: the refresh token Steam hands back after a
//! successful login, plus the few extra fields needed to reuse it.
//!
//! Once a login has produced tokens, logging on again later does not need
//! the password or a Steam Guard code at all - `steam-session`'s
//! `CMsgClientLogon` only needs the *refresh token* (see
//! `steam_session::LogOnParams`), so a stored [`StoredLogin`] lets the next
//! run skip straight to the logon step.
//!
//! `guard_data` is slightly different: it is not used for logon. It goes
//! back into `BeginAuthSessionViaCredentials` (its `guard_data` field) when
//! a fresh password login *is* needed, e.g. after the refresh token got
//! revoked - Steam uses it to recognize this device/account pair and skip
//! asking for a Steam Guard code again.
//!
//! # Where and how it is stored
//!
//! Plain JSON in the user's config directory - `session.json` under
//! `%APPDATA%\RustySteam\` on Windows, or under
//! `$XDG_CONFIG_HOME/rustysteam/` (`~/.config/rustysteam/` if that is not
//! set) elsewhere. On Unix-like systems the file is created `0600`.
//!
//! There is no encryption: a refresh token is as good as the account's
//! password for as long as Steam accepts it, so treat `session.json` like
//! a password file and do not share or commit it. (Wrapping it in Windows
//! DPAPI would be a reasonable follow-up for the desktop client.)

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Everything needed to log back on without a password, as saved to
/// `session.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredLogin {
    /// The Steam account name this login belongs to (shown in errors and
    /// passed back to `CMsgClientLogon`).
    pub account_name: String,
    /// The account's 64-bit SteamID, from `AuthSession::steamid`.
    pub steam_id: u64,
    /// The refresh token from `LoginTokens::refresh_token`.
    pub refresh_token: String,
    /// Steam's `new_guard_data` from the login that produced this token -
    /// echo it back on a future password login so Steam may skip Steam
    /// Guard for this device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guard_data: Option<String>,
    /// Unix timestamp (seconds) of when this entry was saved - informational.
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

/// The default per-user location of `session.json`:
/// `%APPDATA%\RustySteam\session.json` on Windows, and
/// `$XDG_CONFIG_HOME/rustysteam/session.json` (falling back to
/// `~/.config/rustysteam/session.json`) elsewhere. `None` if the relevant
/// environment variable is not set.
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

/// Load a previously saved login. `Ok(None)` means "no file there" (never
/// logged in / logged out); a file that exists but cannot be read or parsed
/// is an error, so a corrupt file is visible instead of silently ignored.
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

/// Save `login` to `path`, creating parent directories as needed. Writes to
/// a temporary sibling file first and renames it into place, so an
/// interrupted write never leaves a half-written `session.json`.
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

/// Delete a saved login (e.g. after Steam rejected the stored refresh token,
/// or when the user asks to log out). A missing file is not an error.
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

/// Create/truncate `path` with owner-only permissions on Unix. Windows has
/// no equivalent mode bit here; the file lives in the user's own `%APPDATA%`.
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

        // No stray temp file left behind after the rename.
        assert!(!path.with_extension("json.tmp").exists());

        remove_session(&path).unwrap();
        assert_eq!(load_session(&path).unwrap(), None);
        // Removing an already-missing file is fine too.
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
