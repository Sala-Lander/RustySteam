//! Where [`crate::install::install_depot`] gets a needed chunk's decrypted,
//! decompressed, verified bytes from.
//!
//! This is an abstraction boundary deliberately drawn at exactly what
//! `steam_content::ContentClient::download_chunk` already returns, so the
//! entire file-assembly/diff/resume pipeline in `install.rs` can be
//! exercised in tests with an in-memory [`ChunkSource`] - no network, no
//! real CDN - the same way earlier phases used a fake CM server to test
//! the handshake without the real network.

use steam_protos::CContentServerDirectoryServerInfo;

/// Something that can hand back one depot chunk's final bytes, given its
/// content hash. [`CdnChunkSource`] is the real implementation (over the
/// CDN); tests use an in-memory mock.
pub trait ChunkSource {
    type Error: std::error::Error + Send + Sync + 'static;

    fn fetch_chunk(
        &self,
        depot_id: u32,
        chunk_sha: &[u8],
        expected_adler32: u32,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, Self::Error>> + Send;

    /// Bytes that were already on disk and did not need a download (a
    /// resumed install). Lets a caller show progress that continues from the
    /// previous run instead of starting again at zero.
    fn on_reused(&self, _depot_id: u32, _bytes: u64) {}
}

/// The real [`ChunkSource`]: downloads from a CDN server via
/// [`steam_content::ContentClient`].
pub struct CdnChunkSource<'a> {
    pub content: &'a steam_content::ContentClient,
    pub server: &'a CContentServerDirectoryServerInfo,
    pub depot_key: &'a [u8; steam_crypto::symmetric::KEY_LEN],
    pub cdn_auth_token: Option<&'a str>,
}

impl ChunkSource for CdnChunkSource<'_> {
    type Error = steam_content::ChunkError;

    async fn fetch_chunk(
        &self,
        depot_id: u32,
        chunk_sha: &[u8],
        expected_adler32: u32,
    ) -> Result<Vec<u8>, Self::Error> {
        self.content
            .download_chunk(
                self.server,
                depot_id,
                chunk_sha,
                self.depot_key,
                expected_adler32,
                self.cdn_auth_token,
            )
            .await
    }
}
