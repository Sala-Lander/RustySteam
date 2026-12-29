use steam_protos::CContentServerDirectoryServerInfo;

pub trait ChunkSource {
    type Error: std::error::Error + Send + Sync + 'static;

    fn fetch_chunk(
        &self,
        depot_id: u32,
        chunk_sha: &[u8],
        expected_adler32: u32,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, Self::Error>> + Send;

    fn on_reused(&self, _depot_id: u32, _bytes: u64) {}
}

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
