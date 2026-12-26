//! Downloading the content of one Workshop item.
//!
//! A current item is one manifest (`hcontent_file`) of the game's Workshop
//! depot: the same depot key, manifest request code, content servers and
//! chunk pipeline that game installs use. An old item without a manifest is
//! one file at a Steam URL (`file_url`).
//!
//! The download is built in a staging folder and moved over the item folder
//! only when it is complete. A new version replaces the old folder.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use steam_content::{cdn_directory, get_app_info, get_depot_decryption_key, ContentClient, DepotManifest};
use steam_crypto::symmetric::KEY_LEN;
use steam_install::{install_depot, ChunkSource, InstallRequest, InstallState};
use steam_protos::CContentServerDirectoryServerInfo;
use steam_session::LoggedOnSession;
use steam_vdf::Vdf;
use tokio::sync::mpsc;

use crate::error::WorkshopError;
use crate::local;
use crate::model::{InstalledWorkshopItem, WorkshopItem};

/// How much of one item is downloaded right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownloadProgress {
    pub app_id: u32,
    pub item_id: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
}

/// A finished download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Downloaded {
    pub app_id: u32,
    pub item_id: u64,
    pub size_bytes: u64,
    pub manifest_id: u64,
}

/// Everything a Workshop download needs, collected with the Steam session.
pub enum DownloadPlan {
    // Boxed: a manifest plan is much larger than a legacy plan.
    Manifest(Box<ManifestPlan>),
    Legacy(LegacyPlan),
}

pub struct ManifestPlan {
    pub app_id: u32,
    pub item_id: u64,
    pub title: String,
    pub depot_id: u32,
    pub manifest_id: u64,
    pub manifest: DepotManifest,
    pub depot_key: [u8; KEY_LEN],
    pub server: CContentServerDirectoryServerInfo,
    pub cdn_auth_token: Option<String>,
    pub size_bytes: u64,
}

pub struct LegacyPlan {
    pub app_id: u32,
    pub item_id: u64,
    pub title: String,
    pub url: String,
    pub filename: String,
    pub size_bytes: u64,
}

impl DownloadPlan {
    pub fn app_id(&self) -> u32 {
        match self {
            DownloadPlan::Manifest(plan) => plan.app_id,
            DownloadPlan::Legacy(plan) => plan.app_id,
        }
    }

    pub fn item_id(&self) -> u64 {
        match self {
            DownloadPlan::Manifest(plan) => plan.item_id,
            DownloadPlan::Legacy(plan) => plan.item_id,
        }
    }

    pub fn title(&self) -> &str {
        match self {
            DownloadPlan::Manifest(plan) => &plan.title,
            DownloadPlan::Legacy(plan) => &plan.title,
        }
    }

    pub fn size_bytes(&self) -> u64 {
        match self {
            DownloadPlan::Manifest(plan) => plan.size_bytes,
            DownloadPlan::Legacy(plan) => plan.size_bytes,
        }
    }
}

/// Ask Steam for everything the download of `item` needs. Uses the session,
/// which is free again when this returns. No files are written yet.
pub async fn prepare(
    session: &mut LoggedOnSession,
    http: &reqwest::Client,
    app_id: u32,
    item: &WorkshopItem,
) -> Result<DownloadPlan, WorkshopError> {
    if item.manifest_id != 0 {
        prepare_manifest(session, http, app_id, item).await
    } else if !item.legacy_url.trim().is_empty() {
        prepare_legacy(app_id, item)
    } else {
        Err(WorkshopError::NoContent)
    }
}

async fn prepare_manifest(
    session: &mut LoggedOnSession,
    http: &reqwest::Client,
    app_id: u32,
    item: &WorkshopItem,
) -> Result<DownloadPlan, WorkshopError> {
    let app_info = get_app_info(http, session, app_id, None, false)
        .await
        .map_err(|error| WorkshopError::AppInfo(error.to_string()))?;
    // Steam lists the Workshop depot under `depots.workshopdepot`; a few
    // games use their own app id as the depot.
    let depot_id = app_info
        .vdf
        .path("depots.workshopdepot")
        .and_then(Vdf::as_str)
        .and_then(|text| text.trim().parse::<u32>().ok())
        .filter(|id| *id != 0)
        .unwrap_or(app_id);
    let depot_key = get_depot_decryption_key(session, app_id, depot_id)
        .await
        .map_err(|error| WorkshopError::DepotKey(error.to_string()))?;
    let request_code = cdn_directory::get_manifest_request_code(session, app_id, depot_id, item.manifest_id, "public")
        .await?;
    let servers = cdn_directory::get_servers_for_steam_pipe(session, 0, None).await?;
    let preferred = cdn_directory::pick_server(&servers)
        .cloned()
        .ok_or(WorkshopError::NoManifest)?;
    let content = ContentClient::new();
    let mut manifest: Option<DepotManifest> = None;
    let mut used_server = preferred.clone();
    for candidate in std::iter::once(&preferred).chain(servers.iter().filter(|server| server.host != preferred.host)) {
        match content
            .download_manifest(candidate, depot_id, item.manifest_id, Some(request_code), Some(&depot_key))
            .await
        {
            Ok(found) => {
                manifest = Some(found);
                used_server = candidate.clone();
                break;
            }
            Err(_) => continue,
        }
    }
    let manifest = manifest.ok_or(WorkshopError::NoManifest)?;
    let cdn_auth_token = cdn_directory::get_cdn_auth_token(
        session,
        app_id,
        depot_id,
        used_server.host.as_deref().unwrap_or_default(),
    )
    .await
    .ok()
    .and_then(|response| response.token);
    let size_bytes = manifest
        .metadata
        .cb_disk_original
        .filter(|size| *size > 0)
        .unwrap_or_else(|| manifest.payload.mappings.iter().filter_map(|mapping| mapping.size).sum());
    Ok(DownloadPlan::Manifest(Box::new(ManifestPlan {
        app_id,
        item_id: item.id,
        title: item.title.clone(),
        depot_id,
        manifest_id: item.manifest_id,
        manifest,
        depot_key,
        server: used_server,
        cdn_auth_token,
        size_bytes,
    })))
}

fn prepare_legacy(app_id: u32, item: &WorkshopItem) -> Result<DownloadPlan, WorkshopError> {
    let url = item.legacy_url.trim().to_string();
    if !is_steam_url(&url) {
        return Err(WorkshopError::BadUrl);
    }
    Ok(DownloadPlan::Legacy(LegacyPlan {
        app_id,
        item_id: item.id,
        title: item.title.clone(),
        url,
        filename: legacy_filename(&item.filename, item.id),
        size_bytes: item.file_size,
    }))
}

/// Only Steam's own download hosts are used for old single-file items.
fn is_steam_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    // `user@host` would send the request to `host`, not to the text before `@`.
    if authority.contains('@') {
        return false;
    }
    let host = authority.split(':').next().unwrap_or("").to_ascii_lowercase();
    const HOSTS: [&str; 6] = [
        "steamcontent.com",
        "steamstatic.com",
        "steamusercontent.com",
        "akamaihd.net",
        "steampowered.com",
        "steamserver.net",
    ];
    HOSTS
        .iter()
        .any(|suffix| host == *suffix || host.ends_with(&format!(".{suffix}")))
}

fn legacy_filename(raw: &str, item_id: u64) -> String {
    let cleaned = raw.trim().replace('\\', "/");
    let last = cleaned.rsplit('/').next().unwrap_or("").trim();
    match steam_install::sanitize_relative_path(last) {
        Ok(path) if !path.as_os_str().is_empty() => path.to_string_lossy().replace('\\', "/"),
        _ => format!("{item_id}_legacy.bin"),
    }
}

/// Download the item, put its files in place and record it in the Workshop
/// record of the app. Needs no Steam connection. Returns the installed item.
pub async fn run_download(
    plan: DownloadPlan,
    library_root: &Path,
    account_id: u32,
    progress: mpsc::UnboundedSender<DownloadProgress>,
) -> Result<Downloaded, WorkshopError> {
    let app_id = plan.app_id();
    let item_id = plan.item_id();
    let final_dir = local::content_dir(library_root, app_id, item_id);
    let staging = local::staging_dir(library_root, app_id, item_id);
    std::fs::create_dir_all(&staging)
        .map_err(|error| WorkshopError::Install(format!("creating the download folder: {error}")))?;

    let (size_bytes, manifest_id) = match plan {
        DownloadPlan::Manifest(plan) => {
            let content = ContentClient::new();
            let fetched = AtomicU64::new(0);
            let source = ProgressSource {
                content: &content,
                server: &plan.server,
                depot_key: &plan.depot_key,
                cdn_auth_token: plan.cdn_auth_token.as_deref(),
                app_id,
                item_id,
                total_bytes: plan.size_bytes,
                fetched: &fetched,
                progress: &progress,
            };
            let state_path = staging.join(".rustysteam-state.json");
            let mut state = InstallState::load(&state_path).unwrap_or_default();
            install_depot(
                &source,
                InstallRequest {
                    depot_id: plan.depot_id,
                    app_id,
                    manifest: &plan.manifest,
                    old_manifest: None,
                    install_dir: &staging,
                },
                &mut state,
                |_| {},
            )
            .await
            .map_err(|error| WorkshopError::Install(error.to_string()))?;
            state
                .save(&state_path)
                .map_err(|error| WorkshopError::Install(error.to_string()))?;
            (plan.size_bytes, plan.manifest_id)
        }
        DownloadPlan::Legacy(plan) => {
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(300))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new());
            let mut response = client
                .get(&plan.url)
                .send()
                .await
                .map_err(|error| WorkshopError::Http(error.to_string()))?;
            if !response.status().is_success() {
                return Err(WorkshopError::HttpStatus(response.status().as_u16()));
            }
            let dest = staging.join(&plan.filename);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| WorkshopError::Install(format!("creating a folder: {error}")))?;
            }
            // Write the file in pieces, so a large item does not sit in memory
            // and the progress bar moves while it downloads.
            let mut file = tokio::fs::File::create(&dest)
                .await
                .map_err(|error| WorkshopError::Install(format!("writing the item file: {error}")))?;
            let expected = response.content_length().unwrap_or(plan.size_bytes);
            let mut len = 0u64;
            while let Some(piece) = response
                .chunk()
                .await
                .map_err(|error| WorkshopError::Http(error.to_string()))?
            {
                tokio::io::AsyncWriteExt::write_all(&mut file, &piece)
                    .await
                    .map_err(|error| WorkshopError::Install(format!("writing the item file: {error}")))?;
                len += piece.len() as u64;
                let total = expected.max(len);
                let _ = progress.send(DownloadProgress {
                    app_id,
                    item_id,
                    bytes_done: len,
                    bytes_total: total,
                });
            }
            tokio::io::AsyncWriteExt::flush(&mut file)
                .await
                .map_err(|error| WorkshopError::Install(format!("writing the item file: {error}")))?;
            drop(file);
            (len, 0)
        }
    };

    // Replace the old item folder with the finished download.
    if final_dir.exists() {
        std::fs::remove_dir_all(&final_dir)
            .map_err(|error| WorkshopError::Install(format!("replacing the old item folder: {error}")))?;
    }
    if let Some(parent) = final_dir.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| WorkshopError::Install(format!("creating the item folder: {error}")))?;
    }
    std::fs::rename(&staging, &final_dir)
        .map_err(|error| WorkshopError::Install(format!("moving the download into place: {error}")))?;
    // The installer's state file is ours, not part of the item.
    let _ = std::fs::remove_file(final_dir.join(".rustysteam-state.json"));

    let now = unix_now();
    let record = InstalledWorkshopItem {
        item_id,
        size: size_bytes,
        manifest_id,
        time_updated: now,
    };
    local::record_install(library_root, app_id, &record, account_id, now)?;
    let _ = progress.send(DownloadProgress {
        app_id,
        item_id,
        bytes_done: size_bytes,
        bytes_total: size_bytes,
    });
    Ok(Downloaded {
        app_id,
        item_id,
        size_bytes,
        manifest_id,
    })
}

fn unix_now() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs().min(u32::MAX as u64) as u32)
        .unwrap_or(0)
}

struct ProgressSource<'a> {
    content: &'a ContentClient,
    server: &'a CContentServerDirectoryServerInfo,
    depot_key: &'a [u8; KEY_LEN],
    cdn_auth_token: Option<&'a str>,
    app_id: u32,
    item_id: u64,
    total_bytes: u64,
    fetched: &'a AtomicU64,
    progress: &'a mpsc::UnboundedSender<DownloadProgress>,
}

impl ProgressSource<'_> {
    fn report(&self, bytes: u64) {
        let done = self.fetched.fetch_add(bytes, Ordering::Relaxed) + bytes;
        let total = self.total_bytes.max(done);
        let _ = self.progress.send(DownloadProgress {
            app_id: self.app_id,
            item_id: self.item_id,
            bytes_done: done.min(total),
            bytes_total: total,
        });
    }
}

#[derive(Debug)]
struct SourceError(String);

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SourceError {}

impl ChunkSource for ProgressSource<'_> {
    type Error = SourceError;

    fn on_reused(&self, _depot_id: u32, bytes: u64) {
        if bytes > 0 {
            self.report(bytes);
        }
    }

    async fn fetch_chunk(&self, depot_id: u32, chunk_sha: &[u8], expected_adler32: u32) -> Result<Vec<u8>, Self::Error> {
        let bytes = self
            .content
            .download_chunk(
                self.server,
                depot_id,
                chunk_sha,
                self.depot_key,
                expected_adler32,
                self.cdn_auth_token,
            )
            .await
            .map_err(|error| SourceError(error.to_string()))?;
        self.report(bytes.len() as u64);
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_steam_download_hosts() {
        assert!(is_steam_url("https://steamcontent.example.steamcontent.com/file.bin"));
        assert!(is_steam_url("https://cdn.akamaihd.net/steam/file.bin"));
        assert!(is_steam_url("https://files.steamusercontent.com/ugc/123"));
        assert!(!is_steam_url("http://files.steamcontent.com/file.bin"));
        assert!(!is_steam_url("https://example.com/file.bin"));
        assert!(!is_steam_url("https://steamcontent.com.evil.example/file.bin"));
        // User info must not hide the real host after the `@`.
        assert!(!is_steam_url("https://steamcontent.com@evil.example/file.bin"));
        assert!(!is_steam_url("https://steamcontent.com:443@evil.example/file.bin"));
    }

    #[test]
    fn legacy_file_names_are_safe() {
        assert_eq!(legacy_filename("addon.vpk", 42), "addon.vpk");
        assert_eq!(legacy_filename("../../evil.bin", 42), "evil.bin");
        assert_eq!(legacy_filename("..", 42), "42_legacy.bin");
        assert_eq!(legacy_filename("folder/mod.zip", 42), "mod.zip");
        assert_eq!(legacy_filename("", 42), "42_legacy.bin");
    }
}
