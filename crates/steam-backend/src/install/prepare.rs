use super::*;
use crate::installed::unique_game_dir_name;

pub struct PreparedDepot {
    pub depot_id: u32,
    pub manifest_id: u64,
    pub manifest: DepotManifest,
    pub depot_key: [u8; steam_crypto::symmetric::KEY_LEN],
    pub server: CContentServerDirectoryServerInfo,
    pub cdn_auth_token: Option<String>,
    pub size_bytes: u64,

    pub old_manifest: Option<DepotManifest>,
}

pub struct ExistingInstall {
    pub install_dir: PathBuf,

    pub depots: Vec<(u32, u64)>,
}

pub struct UpdateCandidate {
    pub app_id: AppId,
    pub build_id: u64,
    pub depots: Vec<(u32, u64)>,
}

pub struct PreparedInstall {
    pub app_id: u32,
    pub app_name: String,
    pub build_id: u64,

    pub trace_id: String,
    pub install_dir: PathBuf,
    pub last_owner: u64,
    pub depots: Vec<PreparedDepot>,
    pub total_bytes: u64,

    pub depots_info: Vec<DepotInfo>,

    pub is_update: bool,
}

pub enum PrepareEnd {
    Ready { session: LoggedOnSession, plan: PreparedInstall },
    Failed { session: Option<LoggedOnSession>, message: String },
}

pub enum DownloadEnd {
    Done { install_dir: PathBuf, size_bytes: u64 },
    Failed { message: String },
}

#[derive(Debug, Clone, Copy)]
pub struct DownloadProgress {
    pub app_id: u32,
    pub bytes: u64,
    pub total: u64,
}

pub type PrepareFuture = Pin<Box<dyn Future<Output = PrepareEnd> + Send>>;
pub type DownloadFuture = Pin<Box<dyn Future<Output = DownloadEnd> + Send>>;

#[derive(Debug)]
pub struct SourceError(pub String);

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SourceError {}

pub fn prepare(
    session: LoggedOnSession,
    app_id: AppId,
    game_name: String,
    base_dir: PathBuf,
    steam_id: u64,
    existing: Option<ExistingInstall>,
    trace: String,
) -> PrepareFuture {
    Box::pin(async move {
        let mut session = session;
        match prepare_inner(&mut session, app_id.0, &game_name, &base_dir, steam_id, existing.as_ref(), &trace).await {
            Ok(plan) => PrepareEnd::Ready { session, plan },
            Err((message, keep_session)) => PrepareEnd::Failed {
                session: if keep_session { Some(session) } else { None },
                message,
            },
        }
    })
}

pub fn keep_session(error: &SessionError) -> bool {
    matches!(error, SessionError::ServiceMethodFailed { .. })
}

pub async fn prepare_inner(
    session: &mut LoggedOnSession,
    app_id: u32,
    game_name: &str,
    base_dir: &std::path::Path,
    steam_id: u64,
    existing: Option<&ExistingInstall>,
    trace: &str,
) -> Result<PreparedInstall, (String, bool)> {
    tracing::info!(trace, app_id, "asking Steam for the app info");

    let installed_manifests: std::collections::HashMap<u32, u64> = existing
        .map(|copy| copy.depots.iter().copied().collect())
        .unwrap_or_default();
    let http = crate::http_client();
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
    tracing::debug!(trace, app_id, host = server.host.as_deref().unwrap_or("-"), "picked a download server");

    let content = ContentClient::new();
    let mut depots = Vec::new();
    let mut depots_info = Vec::new();
    let mut total_bytes: u64 = 0;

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

        let size_bytes = manifest
            .metadata
            .cb_disk_original
            .filter(|size| *size > 0)
            .unwrap_or_else(|| manifest.payload.mappings.iter().filter_map(|mapping| mapping.size).sum());
        total_bytes += size_bytes;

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
        tracing::info!(trace, app_id, depot_id, manifest_id, size_bytes, "depot ready");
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
        .unwrap_or_else(|| base_dir.join(unique_game_dir_name(base_dir, &name, app_id)));
    Ok(PreparedInstall {
        app_id,
        app_name: name.clone(),
        build_id,
        trace_id: trace.to_string(),
        install_dir,
        last_owner: steam_id,
        depots,
        total_bytes,
        depots_info,
        is_update: existing.is_some(),
    })
}

#[allow(clippy::too_many_arguments)]
pub async fn fetch_old_manifest(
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

pub async fn check_updates(session: &mut LoggedOnSession, candidates: &[UpdateCandidate]) -> (Vec<AppId>, bool) {
    let http = crate::http_client();
    let mut updates = Vec::new();
    for candidate in candidates {
        let app_info = match get_app_info(&http, session, candidate.app_id.0, None, false).await {
            Ok(info) => info,
            Err(error) => {
                if crate::library::pics_dead(&error) {
                    return (updates, true);
                }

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
