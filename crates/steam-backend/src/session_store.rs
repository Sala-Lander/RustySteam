use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use steam_auth::StoredLogin;
use thiserror::Error;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CachedSession {
    pub login: StoredLogin,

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
    steam_install::atomic::write(path, &on_disk).map_err(|e| io_err(path, e))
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

    unsafe fn take_owned(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        let slice = std::slice::from_raw_parts(out.pbData, out.cbData as usize);
        let owned = slice.to_vec();
        let _ = LocalFree(windows::Win32::Foundation::HLOCAL(out.pbData as *mut _));
        owned
    }

    pub fn protect(plaintext: &[u8]) -> Result<Vec<u8>, u32> {
        let input = blob_of(plaintext);
        let mut output = CRYPT_INTEGER_BLOB::default();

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
