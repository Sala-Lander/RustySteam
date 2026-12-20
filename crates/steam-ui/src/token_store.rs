//! Caching the login session so the user isn't asked for their password and
//! Steam Guard code on every launch - the thing the login screen's
//! "Onthoud mij" checkbox turns on.
//!
//! The cached shape is [`steam_auth::StoredLogin`] itself (account
//! name, SteamID, refresh token, `guard_data`) plus a UI-only
//! `persona_name` so the "welcome back" card has something to show before
//! a fresh profile fetch comes back. Reusing that type - rather than
//! inventing a second "saved session" struct - means a later phase that
//! wires this screen to the real `steam_auth`/`steam_session` login flow
//! fills in exactly the struct this module already persists; nothing here
//! needs to change shape, only where the value comes from.
//!
//! `steam_auth::store` itself already saves this as plain JSON (see its own
//! doc comment, which explicitly flags Windows DPAPI as "a reasonable
//! follow-up for the desktop client") at
//! `%APPDATA%\RustySteam\session.json`. This module is that follow-up: on
//! Windows it DPAPI-encrypts (`CryptProtectData`/`CryptUnprotectData`,
//! user-scope, no extra entropy - the same mechanism Windows itself uses
//! for saved Wi-Fi passwords and Credential Manager entries) the same
//! struct into a sibling `ui_session.bin`, via the `windows` crate, pulled
//! in only as a `cfg(windows)` target dependency (see `Cargo.toml`) so it's
//! entirely absent from - and can't be mis-tried on - any other target.
//! The two files stay side by side rather than one replacing the other
//! because this UI phase runs on mock data and never calls `steam_auth`
//! itself yet (see `data/mock.rs`); once it does, the natural follow-up is
//! for the real login flow to write only this encrypted copy and retire
//! the CLI's plaintext one.
//!
//! This project is Windows-only (see the project notes), but this sandbox
//! and most CI runners are Linux, so there's a second, explicitly
//! *unencrypted* code path behind `cfg(not(windows))` purely so the rest of
//! this module (path handling, JSON shape, the save/load/clear contract)
//! can be built and unit-tested here. It is never what a real build ships -
//! it does not exist in a `cfg(windows)` binary at all.
//!
//! [DPAPI]: https://learn.microsoft.com/en-us/windows/win32/seccrypto/cryptprotectdata

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use steam_auth::StoredLogin;
use thiserror::Error;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CachedSession {
    pub login: StoredLogin,
    /// UI-only convenience, not part of the login flow itself - shown on
    /// the "welcome back" card before any profile data has been fetched.
    pub persona_name: String,
}

#[derive(Debug, Error)]
pub enum TokenStoreError {
    #[error("I/O error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not read {path} as a cached session: {source}")]
    Decode {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("could not serialize the session to save it: {0}")]
    Encode(#[source] serde_json::Error),
    #[cfg(windows)]
    #[error("Windows DPAPI encryption failed (CryptProtectData, error {0:#x})")]
    DpapiEncrypt(u32),
    #[cfg(windows)]
    #[error("Windows DPAPI decryption failed (CryptUnprotectData, error {0:#x}) - the cached session may belong to a different Windows user account and can't be decrypted")]
    DpapiDecrypt(u32),
    #[error("no home/config directory could be determined for this user")]
    NoHomeDir,
}

fn io_err(path: &Path, source: io::Error) -> TokenStoreError {
    TokenStoreError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// A sibling of `steam_auth::store::default_session_path()`'s
/// `session.json` - same per-user config directory
/// (`%APPDATA%\RustySteam\` on Windows), different file
/// (`ui_session.bin`) so this encrypted cache never collides with the
/// CLI's plaintext one. Falls back to a dev-only path on other platforms
/// (see module docs) purely so this builds outside Windows.
pub fn default_session_path() -> Result<PathBuf, TokenStoreError> {
    #[cfg(windows)]
    {
        let dir = steam_auth::default_session_path()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .ok_or(TokenStoreError::NoHomeDir)?;
        Ok(dir.join("ui_session.bin"))
    }
    #[cfg(not(windows))]
    {
        let home = std::env::var_os("HOME").ok_or(TokenStoreError::NoHomeDir)?;
        Ok(PathBuf::from(home)
            .join(".local/share/rustysteam")
            .join("ui_session.dev-unencrypted.json"))
    }
}

pub fn save(session: &CachedSession) -> Result<(), TokenStoreError> {
    save_to(&default_session_path()?, session)
}

pub fn load() -> Result<Option<CachedSession>, TokenStoreError> {
    load_from(&default_session_path()?)
}

pub fn clear() -> Result<(), TokenStoreError> {
    clear_at(&default_session_path()?)
}

pub fn save_to(path: &Path, session: &CachedSession) -> Result<(), TokenStoreError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
    }
    let json = serde_json::to_vec(session).map_err(TokenStoreError::Encode)?;
    let on_disk = encrypt(&json)?;
    std::fs::write(path, on_disk).map_err(|e| io_err(path, e))
}

pub fn load_from(path: &Path) -> Result<Option<CachedSession>, TokenStoreError> {
    let on_disk = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_err(path, e)),
    };
    let json = decrypt(&on_disk)?;
    let session = serde_json::from_slice(&json)
        .map_err(|source| TokenStoreError::Decode { path: path.to_path_buf(), source })?;
    Ok(Some(session))
}

pub fn clear_at(path: &Path) -> Result<(), TokenStoreError> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io_err(path, e)),
    }
}

#[cfg(windows)]
fn encrypt(plaintext: &[u8]) -> Result<Vec<u8>, TokenStoreError> {
    dpapi::protect(plaintext).map_err(TokenStoreError::DpapiEncrypt)
}

#[cfg(windows)]
fn decrypt(ciphertext: &[u8]) -> Result<Vec<u8>, TokenStoreError> {
    dpapi::unprotect(ciphertext).map_err(TokenStoreError::DpapiDecrypt)
}

#[cfg(not(windows))]
fn encrypt(plaintext: &[u8]) -> Result<Vec<u8>, TokenStoreError> {
    Ok(plaintext.to_vec())
}

#[cfg(not(windows))]
fn decrypt(ciphertext: &[u8]) -> Result<Vec<u8>, TokenStoreError> {
    Ok(ciphertext.to_vec())
}

/// The actual DPAPI FFI, isolated in its own tiny module so the one unsafe
/// boundary in this crate is easy to find and audit. User-scope protection
/// (no `CRYPTPROTECT_LOCAL_MACHINE`), no extra entropy, no prompt - matches
/// `CryptUnprotectData`'s own "just give me back what I protected for this
/// user" use case.
///
/// Not buildable or testable in this sandbox (no Windows target available
/// here - see the workspace notes on cross-compilation) - written directly
/// against Microsoft's documented `CryptProtectData`/`CryptUnprotectData`
/// contract (a `CRYPT_INTEGER_BLOB { cbData, pbData }` in, one out,
/// `LocalFree`'d after copying it into an owned `Vec`) and the `windows`
/// crate's standard generated signatures for them, but flagged here as
/// unverified by a compiler until it's built on an actual Windows machine.
#[cfg(windows)]
mod dpapi {
    use windows::Win32::Foundation::LocalFree;
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB,
    };
    use windows::core::PWSTR;

    fn blob_of(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: bytes.len() as u32,
            pbData: bytes.as_ptr() as *mut u8,
        }
    }

    /// Copies `out.pbData[..out.cbData]` into an owned `Vec`, then
    /// `LocalFree`s the buffer Windows allocated for it - every successful
    /// `CryptProtectData`/`CryptUnprotectData` call hands back memory the
    /// caller is responsible for freeing this way, per their documented
    /// contract.
    unsafe fn take_owned(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        let slice = std::slice::from_raw_parts(out.pbData, out.cbData as usize);
        let owned = slice.to_vec();
        let _ = LocalFree(Some(windows::Win32::Foundation::HLOCAL(out.pbData as *mut _)));
        owned
    }

    pub fn protect(plaintext: &[u8]) -> Result<Vec<u8>, u32> {
        let input = blob_of(plaintext);
        let mut output = CRYPT_INTEGER_BLOB::default();
        // SAFETY: `input` borrows `plaintext` for the duration of this call
        // only; `output` is zero-initialized and only ever written to by
        // the API, never read before the call succeeds.
        let ok = unsafe {
            CryptProtectData(
                &input,
                PWSTR::null(),
                None,
                None,
                None,
                0,
                &mut output,
            )
        };
        match ok {
            Ok(()) => Ok(unsafe { take_owned(output) }),
            Err(e) => Err(e.code().0 as u32),
        }
    }

    pub fn unprotect(ciphertext: &[u8]) -> Result<Vec<u8>, u32> {
        let input = blob_of(ciphertext);
        let mut output = CRYPT_INTEGER_BLOB::default();
        // SAFETY: same reasoning as `protect` - `input` only borrows
        // `ciphertext` for the call, `output` is write-only until success.
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                None,
                None,
                None,
                None,
                0,
                &mut output,
            )
        };
        match ok {
            Ok(()) => Ok(unsafe { take_owned(output) }),
            Err(e) => Err(e.code().0 as u32),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> CachedSession {
        CachedSession {
            login: StoredLogin {
                account_name: "tester".to_string(),
                steam_id: 76561197960287930,
                refresh_token: "eyJ.fake.refresh".to_string(),
                guard_data: None,
                saved_at: 1_700_000_000,
            },
            persona_name: "RustySteam Tester".to_string(),
        }
    }

    #[test]
    fn save_then_load_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("session.bin");
        save_to(&path, &sample()).unwrap();

        let loaded = load_from(&path).unwrap();
        assert_eq!(loaded, Some(sample()));
    }

    #[test]
    fn load_missing_file_is_none_not_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("does-not-exist.bin");
        assert_eq!(load_from(&path).unwrap(), None);
    }

    #[test]
    fn clear_removes_the_file_and_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.bin");
        save_to(&path, &sample()).unwrap();
        assert!(path.exists());

        clear_at(&path).unwrap();
        assert!(!path.exists());
        // Clearing an already-cleared session is a no-op, not an error -
        // "log out" should never fail just because there was nothing to
        // log out of.
        clear_at(&path).unwrap();
    }

    #[test]
    fn a_tampered_or_foreign_file_fails_to_decode_rather_than_panicking() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.bin");
        std::fs::write(&path, b"not a valid session blob at all").unwrap();
        assert!(load_from(&path).is_err());
    }
}
