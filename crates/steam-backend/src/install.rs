//! Real game installs with `steam-content` + `steam-install`:
//!
//! * [`prepare`] talks to Steam (PICS app info, depot keys, CDN directory,
//!   manifests) and returns everything the download needs;
//! * [`download`] writes the files, reports progress, respects the speed
//!   limit and writes the manifest files; it needs no Steam connection.
//!
//! Pausing or cancelling drops the running download future. Files already
//! written stay on disk, and `steam-install` verifies and reuses them when
//! the download starts again.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use steam_content::cdn_directory;
use steam_content::{get_app_info, get_depot_decryption_key, public_manifest_gid, ContentClient, DepotKeyError, DepotManifest};
use steam_install::{install_depot, AcfDepot, AppManifestInfo, InstallRequest, InstallState};
use steam_protos::CContentServerDirectoryServerInfo;
use steam_session::{LoggedOnSession, SessionError};
use steam_vdf::Vdf;
use tokio::sync::mpsc;

use crate::installed::{acf_path, game_dir_name};
use crate::library::unix_now;
use crate::model::{size_label, AppId, DepotInfo};

/// One depot that is ready to download.
pub struct PreparedDepot {
    depot_id: u32,
    manifest_id: u64,
    manifest: DepotManifest,
    depot_key: [u8; steam_crypto::symmetric::KEY_LEN],
    server: CContentServerDirectoryServerInfo,
    cdn_auth_token: Option<String>,
    size_bytes: u64,
    /// The manifest of the version on disk (only for an update). Files
    /// that did not change between the two versions are kept, and files
    /// that the new version no longer has are removed.
    old_manifest: Option<DepotManifest>,
}

/// An installed copy of a game that an update can change in place.
pub struct ExistingInstall {
    pub install_dir: PathBuf,
    /// `(depot id, manifest id)` pairs of the version on disk.
    pub depots: Vec<(u32, u64)>,
}

/// One installed game whose build is compared with Steam.
pub struct UpdateCandidate {
    pub app_id: AppId,
    pub build_id: u64,
    pub depots: Vec<(u32, u64)>,
}

/// Everything a download needs, collected before it starts.
pub struct PreparedInstall {
    app_id: u32,
    app_name: String,
    build_id: u64,
    pub install_dir: PathBuf,
    last_owner: u64,
    depots: Vec<PreparedDepot>,
    pub total_bytes: u64,
    /// Depot rows shown on the library screen.
    pub depots_info: Vec<DepotInfo>,
}

/// How [`prepare`] ends.
pub enum PrepareEnd {
    Ready { session: LoggedOnSession, plan: PreparedInstall },
    Failed { session: Option<LoggedOnSession>, message: String },
}

/// How [`download`] ends.
pub enum DownloadEnd {
    Done { install_dir: PathBuf, size_bytes: u64 },
    Failed { message: String },
}

/// Progress of the running download.
#[derive(Debug, Clone, Copy)]
pub struct DownloadProgress {
    pub app_id: u32,
    pub bytes: u64,
    pub total: u64,
}

pub type PrepareFuture = Pin<Box<dyn Future<Output = PrepareEnd> + Send>>;
pub type DownloadFuture = Pin<Box<dyn Future<Output = DownloadEnd> + Send>>;

/// Error type for the chunk source used by the download.
#[derive(Debug)]
pub struct SourceError(String);

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SourceError {}

/// Look up the app, its Windows depots and their manifests with the
/// logged-on Steam session. The session comes back with the result.
/// `existing` is set for an update: the new files go into that folder and
/// the old manifests are fetched so unchanged files can be kept.
pub fn prepare(
    session: LoggedOnSession,
    app_id: AppId,
    game_name: String,
    base_dir: PathBuf,
    steam_id: u64,
    existing: Option<ExistingInstall>,
) -> PrepareFuture {
    Box::pin(async move {
        let mut session = session;
        match prepare_inner(&mut session, app_id.0, &game_name, &base_dir, steam_id, existing.as_ref()).await {
            Ok(plan) => PrepareEnd::Ready { session, plan },
            Err((message, keep_session)) => PrepareEnd::Failed {
                session: if keep_session { Some(session) } else { None },
                message,
            },
        }
    })
}

/// A session error that Steam answered (so the connection is still fine).
fn keep_session(error: &SessionError) -> bool {
    matches!(error, SessionError::ServiceMethodFailed { .. })
}

async fn prepare_inner(
    session: &mut LoggedOnSession,
    app_id: u32,
    game_name: &str,
    base_dir: &std::path::Path,
    steam_id: u64,
    existing: Option<&ExistingInstall>,
) -> Result<PreparedInstall, (String, bool)> {
    // For an update: the manifest id of each depot that is on disk now.
    let installed_manifests: std::collections::HashMap<u32, u64> = existing
        .map(|copy| copy.depots.iter().copied().collect())
        .unwrap_or_default();
    let http = reqwest::Client::new();
    let app_info = get_app_info(&http, session, app_id, None, false)
        .await
        .map_err(|error| (format!("Could not load the game info from Steam: {error}"), !crate::library::pics_dead(&error)))?;

    let name = app_info
        .vdf
        .path("common.name")
        .and_then(Vdf::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| game_name.to_string());
    let build_id = app_info
        .vdf
        .path("depots.branches.public.buildid")
        .and_then(Vdf::as_str)
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);

    let mut depot_ids: Vec<u32> = Vec::new();
    if let Some(depots) = app_info.vdf.path("depots").and_then(Vdf::as_obj) {
        for (key, _) in depots {
            let Ok(depot_id) = key.parse::<u32>() else {
                continue;
            };
            if public_manifest_gid(&app_info, depot_id).is_none() {
                continue;
            }
            let oslist = app_info
                .vdf
                .path(&format!("depots.{depot_id}.config.oslist"))
                .and_then(Vdf::as_str)
                .unwrap_or("")
                .to_lowercase();
            if !oslist.is_empty() && !oslist.contains("windows") && oslist != "shared" {
                continue;
            }
            depot_ids.push(depot_id);
        }
    }
    if depot_ids.is_empty() {
        return Err(("This game has no downloadable content for Windows.".to_string(), true));
    }

    let servers = cdn_directory::get_servers_for_steam_pipe(session, 0, None)
        .await
        .map_err(|error| (format!("Could not get the download server list from Steam: {error}"), keep_session(&error)))?;
    let server = cdn_directory::pick_server(&servers)
        .cloned()
        .ok_or_else(|| ("No download server is available right now. Try again.".to_string(), true))?;

    let content = ContentClient::new();
    let mut depots = Vec::new();
    let mut depots_info = Vec::new();
    let mut total_bytes: u64 = 0;
    // Some apps list depots we cannot use next to the real game content:
    // DLC, shared depots from another app, or depots Steam refuses a key for.
    // Skip those and keep the depots that do work, instead of failing the
    // whole install on the first bad depot.
    let mut first_error: Option<String> = None;

    for depot_id in depot_ids {
        let Some(manifest_id) = public_manifest_gid(&app_info, depot_id) else {
            continue;
        };
        let depot_key = match get_depot_decryption_key(session, app_id, depot_id).await {
            Ok(key) => key,
            Err(DepotKeyError::Rejected(15)) => {
                first_error.get_or_insert_with(|| {
                    "Steam refused the depot key. Add the game to your library on Steam first, then try again.".to_string()
                });
                continue;
            }
            Err(error) => {
                first_error.get_or_insert_with(|| format!("Could not get the depot key from Steam: {error}"));
                continue;
            }
        };
        let request_code = match cdn_directory::get_manifest_request_code(session, app_id, depot_id, manifest_id, "public").await {
            Ok(code) => code,
            Err(error) => {
                let keep = keep_session(&error);
                first_error.get_or_insert_with(|| format!("Could not get the manifest code from Steam: {error}"));
                if !keep {
                    return Err((format!("Could not get the manifest code from Steam: {error}"), false));
                }
                continue;
            }
        };

        // Try the picked server first, then the other servers from the
        // directory, so one bad CDN node does not fail the install.
        let mut manifest = None;
        let mut used_server = server.clone();
        let mut manifest_error = None;
        let alternatives = std::iter::once(&server)
            .chain(servers.iter().filter(|candidate| candidate.host != server.host));
        for candidate in alternatives {
            match content
                .download_manifest(candidate, depot_id, manifest_id, Some(request_code), Some(&depot_key))
                .await
            {
                Ok(found) => {
                    manifest = Some(found);
                    used_server = candidate.clone();
                    break;
                }
                Err(error) => manifest_error = Some(error),
            }
        }
        let Some(manifest) = manifest else {
            let detail = manifest_error
                .map(|error| format!(": {error}"))
                .unwrap_or_default();
            first_error.get_or_insert_with(|| format!("Could not download the depot manifest{detail}"));
            continue;
        };

        let cdn_auth_token = match cdn_directory::get_cdn_auth_token(session, app_id, depot_id, used_server.host.as_deref().unwrap_or_default()).await {
            Ok(response) => response.token,
            Err(_) => None,
        };
        // Prefer the manifest metadata size; fall back to summing the file
        // sizes when a depot omits it, so the UI always shows a real size.
        let size_bytes = manifest
            .metadata
            .cb_disk_original
            .filter(|size| *size > 0)
            .unwrap_or_else(|| manifest.payload.mappings.iter().filter_map(|mapping| mapping.size).sum());
        total_bytes += size_bytes;

        // For an update: fetch the manifest of the version on disk. When
        // Steam no longer gives it, the update still works, but files that
        // the new version dropped stay behind.
        let mut old_manifest = None;
        if let Some(&old_id) = installed_manifests.get(&depot_id) {
            if old_id != 0 && old_id != manifest_id {
                old_manifest = fetch_old_manifest(
                    session,
                    &content,
                    &servers,
                    &used_server,
                    app_id,
                    depot_id,
                    old_id,
                    &depot_key,
                )
                .await;
            }
        }

        let depot_name = app_info
            .vdf
            .path(&format!("depots.{depot_id}.name"))
            .and_then(Vdf::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("Depot {depot_id}"));
        depots_info.push(DepotInfo {
            id: depot_id,
            name: depot_name,
            note: size_label(size_bytes),
        });
        depots.push(PreparedDepot {
            depot_id,
            manifest_id,
            manifest,
            depot_key,
            server: used_server,
            cdn_auth_token,
            size_bytes,
            old_manifest,
        });
    }
    if depots.is_empty() {
        let message = first_error
            .unwrap_or_else(|| "This game has no downloadable content for Windows.".to_string());
        return Err((message, true));
    }

    let install_dir = existing
        .map(|copy| copy.install_dir.clone())
        .unwrap_or_else(|| base_dir.join(game_dir_name(&name, app_id)));
    Ok(PreparedInstall {
        app_id,
        app_name: name.clone(),
        build_id,
        install_dir,
        last_owner: steam_id,
        depots,
        total_bytes,
        depots_info,
    })
}

/// Fetch the manifest of an older build from the CDN. Best effort: `None`
/// when Steam does not give a request code for it or no server has it.
#[allow(clippy::too_many_arguments)] // a helper that takes the pieces of one manifest request.
async fn fetch_old_manifest(
    session: &mut LoggedOnSession,
    content: &ContentClient,
    servers: &[CContentServerDirectoryServerInfo],
    preferred: &CContentServerDirectoryServerInfo,
    app_id: u32,
    depot_id: u32,
    manifest_id: u64,
    depot_key: &[u8; steam_crypto::symmetric::KEY_LEN],
) -> Option<DepotManifest> {
    let code = cdn_directory::get_manifest_request_code(session, app_id, depot_id, manifest_id, "public")
        .await
        .ok()?;
    let alternatives = std::iter::once(preferred)
        .chain(servers.iter().filter(|candidate| candidate.host != preferred.host));
    for candidate in alternatives {
        if let Ok(found) = content
            .download_manifest(candidate, depot_id, manifest_id, Some(code), Some(depot_key))
            .await
        {
            return Some(found);
        }
    }
    None
}

/// Ask Steam (PICS) which of these installed games have a newer public
/// build. Returns the app ids with an update, and whether the connection
/// to Steam died (so the caller can sign in again and retry).
pub async fn check_updates(session: &mut LoggedOnSession, candidates: &[UpdateCandidate]) -> (Vec<AppId>, bool) {
    let http = reqwest::Client::new();
    let mut updates = Vec::new();
    for candidate in candidates {
        let app_info = match get_app_info(&http, session, candidate.app_id.0, None, false).await {
            Ok(info) => info,
            Err(error) => {
                if crate::library::pics_dead(&error) {
                    return (updates, true);
                }
                // A game that Steam will not describe is skipped, not an error.
                continue;
            }
        };
        let current_build = app_info
            .vdf
            .path("depots.branches.public.buildid")
            .and_then(Vdf::as_str)
            .and_then(|value| value.parse::<u64>().ok());
        let mut newer = match (candidate.build_id, current_build) {
            (installed, Some(current)) if installed > 0 => current != installed,
            _ => false,
        };
        if !newer {
            for (depot_id, installed_manifest) in &candidate.depots {
                if let Some(current) = public_manifest_gid(&app_info, *depot_id) {
                    if current != *installed_manifest {
                        newer = true;
                        break;
                    }
                }
            }
        }
        if newer {
            updates.push(candidate.app_id);
        }
    }
    (updates, false)
}

/// Download and write all depots of a prepared install. Needs no Steam
/// connection: it only talks to the CDN over HTTP.
pub fn download(
    plan: PreparedInstall,
    progress: mpsc::UnboundedSender<DownloadProgress>,
    speed_limit: std::sync::Arc<AtomicU64>,
) -> DownloadFuture {
    Box::pin(async move {
        let install_dir = plan.install_dir.clone();
        match download_inner(plan, progress, speed_limit).await {
            Ok(size_bytes) => DownloadEnd::Done { install_dir, size_bytes },
            Err(message) => DownloadEnd::Failed { message },
        }
    })
}

async fn download_inner(
    plan: PreparedInstall,
    progress: mpsc::UnboundedSender<DownloadProgress>,
    speed_limit: std::sync::Arc<AtomicU64>,
) -> Result<u64, String> {
    let content = ContentClient::new();
    std::fs::create_dir_all(&plan.install_dir).map_err(|error| format!("Could not create the game folder: {error}"))?;
    let state_path = plan.install_dir.join(".rustysteam-state.json");
    let mut state = InstallState::load(&state_path).unwrap_or_default();
    let fetched = AtomicU64::new(0);

    for depot in &plan.depots {
        let source = ThrottledSource {
            content: &content,
            server: &depot.server,
            depot_key: &depot.depot_key,
            cdn_auth_token: depot.cdn_auth_token.as_deref(),
            app_id: plan.app_id,
            total_bytes: plan.total_bytes,
            speed_limit: &speed_limit,
            fetched: &fetched,
            progress: &progress,
        };
        install_depot(
            &source,
            InstallRequest {
                depot_id: depot.depot_id,
                app_id: plan.app_id,
                manifest: &depot.manifest,
                old_manifest: depot.old_manifest.as_ref(),
                install_dir: &plan.install_dir,
            },
            &mut state,
            |_filename| {},
        )
        .await
        .map_err(|error| format!("Download failed: {error}"))?;
    }

    state
        .save(&state_path)
        .map_err(|error| format!("Could not save the install state: {error}"))?;

    // Best-effort Valve-compatible manifest next to the game folder, like
    // the CLI does: the install is complete even when this fails.
    let acf_depots: Vec<AcfDepot> = plan
        .depots
        .iter()
        .map(|depot| AcfDepot {
            depot_id: depot.depot_id,
            manifest_id: depot.manifest_id,
            size_bytes: depot.size_bytes,
        })
        .collect();
    let info = AppManifestInfo {
        app_id: plan.app_id,
        name: Some(&plan.app_name),
        install_dir: &plan.install_dir,
        build_id: plan.build_id,
        last_updated: unix_now(),
        last_owner: Some(plan.last_owner),
        depots: &acf_depots,
    };
    let _ = steam_install::acf::write_app_manifest(&info);
    let _ = acf_path;
    let _ = progress.send(DownloadProgress {
        app_id: plan.app_id,
        bytes: plan.total_bytes,
        total: plan.total_bytes,
    });
    Ok(plan.total_bytes)
}

/// Chunk source that counts the downloaded bytes, reports progress and
/// slows down to respect the speed limit.
struct ThrottledSource<'a> {
    content: &'a ContentClient,
    server: &'a CContentServerDirectoryServerInfo,
    depot_key: &'a [u8; steam_crypto::symmetric::KEY_LEN],
    cdn_auth_token: Option<&'a str>,
    app_id: u32,
    total_bytes: u64,
    speed_limit: &'a AtomicU64,
    fetched: &'a AtomicU64,
    progress: &'a mpsc::UnboundedSender<DownloadProgress>,
}

impl ThrottledSource<'_> {
    fn report(&self, bytes: u64) {
        let done = self.fetched.fetch_add(bytes, Ordering::Relaxed) + bytes;
        let _ = self.progress.send(DownloadProgress {
            app_id: self.app_id,
            bytes: done.min(self.total_bytes.max(done)),
            total: self.total_bytes.max(done),
        });
    }
}

impl steam_install::ChunkSource for ThrottledSource<'_> {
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
        let limit = self.speed_limit.load(Ordering::Relaxed);
        if limit > 0 {
            // Spread the chunk's bytes over the time the limit allows.
            let delay = Duration::from_secs_f64(bytes.len() as f64 / limit as f64);
            tokio::time::sleep(delay).await;
        }
        Ok(bytes)
    }
}
