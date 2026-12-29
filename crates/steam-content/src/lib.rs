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

#[derive(Clone)]
pub struct ContentClient {
    http: reqwest::Client,
    config: steam_cm::network::NetworkConfig,
}

fn build_content_client() -> (reqwest::Client, steam_cm::network::NetworkConfig) {
    let config = steam_cm::network::active_config();
    let builder = steam_cm::network::http_client_builder(&config)
        .unwrap_or_else(|_| reqwest::Client::builder());
    let http = builder
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());
    (http, config)
}

impl Default for ContentClient {
    fn default() -> Self {

        let (http, config) = build_content_client();
        Self { http, config }
    }
}

impl ContentClient {
    pub fn new() -> Self {
        Self::default()
    }

    fn current_http(&self) -> reqwest::Client {
        if self.config == steam_cm::network::active_config() {
            self.http.clone()
        } else {
            build_content_client().0
        }
    }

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
        let http = self.current_http();
        manifest::download_manifest(
            &http,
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
        let http = self.current_http();
        chunk::download_chunk(
            &http,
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
