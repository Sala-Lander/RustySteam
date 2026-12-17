//! The content system: the pipeline that turns a logged-on CM session
//! (`steam-session`) into actual downloaded, verified depot files.
//!
//! Roughly the order a real download goes in:
//! 1. [`pics`] - fetch an app's PICS product info, find a depot's manifest
//!    gid for a branch.
//! 2. [`depot_key`] - fetch that depot's AES decryption key.
//! 3. [`cdn_directory`] - find CDN servers, a manifest request code, and
//!    (if needed) a CDN auth token.
//! 4. [`manifest`] - download and parse the manifest (file list + chunk
//!    hashes), decrypting filenames if required.
//! 5. [`chunk`] - download, decrypt, decompress, and verify each chunk a
//!    file is made of.
//!
//! [`pics::get_app_info`] now also drains multi-response PICS jobs
//! correctly and supports the metadata-only HTTP fallback (see the `pics`
//! module docs for what that does and doesn't cover). Writing the
//! resulting bytes out to actual files on disk lives in the separate
//! `steam-install` crate. Full binary `package_info` parsing remains out
//! of scope.

pub mod adler32;
pub mod cdn_directory;
pub mod chunk;
pub mod depot_key;
pub mod manifest;
pub mod pics;

pub use chunk::{chunk_id_hex, download_chunk, ChunkError};
pub use depot_key::{get_depot_decryption_key, DepotKeyError};
pub use manifest::{download_manifest, DepotManifest, ManifestError};
pub use pics::{get_app_info, public_manifest_gid, AppInfo, PicsError};

/// A thin, reusable HTTP client for the CDN-facing half of this crate
/// (manifest and chunk downloads). CM-facing calls (PICS, depot keys, CDN
/// directory/service-method calls) go straight through the caller's
/// `steam_session::LoggedOnSession` instead, since that's where the
/// authenticated connection already lives.
#[derive(Clone, Default)]
pub struct ContentClient {
    http: reqwest::Client,
}

impl ContentClient {
    pub fn new() -> Self {
        Self::default()
    }

    /// Access the underlying [`reqwest::Client`] directly, e.g. to share it
    /// with other HTTP calls elsewhere in the client.
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    pub async fn download_manifest(
        &self,
        server: &steam_protos::CContentServerDirectoryServerInfo,
        depot_id: u32,
        manifest_id: u64,
        manifest_request_code: Option<u64>,
        depot_key: Option<&[u8; steam_crypto::symmetric::KEY_LEN]>,
    ) -> Result<DepotManifest, ManifestError> {
        manifest::download_manifest(
            &self.http,
            server,
            depot_id,
            manifest_id,
            manifest_request_code,
            depot_key,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn download_chunk(
        &self,
        server: &steam_protos::CContentServerDirectoryServerInfo,
        depot_id: u32,
        chunk_sha: &[u8],
        depot_key: &[u8; steam_crypto::symmetric::KEY_LEN],
        expected_adler32: u32,
        cdn_auth_token: Option<&str>,
    ) -> Result<Vec<u8>, ChunkError> {
        chunk::download_chunk(
            &self.http,
            server,
            depot_id,
            chunk_sha,
            depot_key,
            expected_adler32,
            cdn_auth_token,
        )
        .await
    }
}
