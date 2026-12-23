//! Steam Cloud saves: the sync protocol for save files.
//!
//! For one game the sync works in four steps:
//! 1. Read the game's Steam Cloud configuration from PICS (the `cloud`
//!    section of the app info: which folders under which Windows root hold
//!    save files, and with which file patterns).
//! 2. List the local save files (with SHA-1) and the cloud files
//!    (`Cloud.EnumerateUserFiles#1`).
//! 3. Compare both sides with the last synced state (a small JSON file per
//!    account and game) and plan what to do per file: upload, download,
//!    delete, or conflict.
//! 4. Apply the plan: uploads go through `Cloud.BeginAppUploadBatch#1` +
//!    `Cloud.ClientBeginFileUpload#1` (HTTP PUT of the file blocks) +
//!    `Cloud.ClientCommitFileUpload#1`; downloads go through
//!    `Cloud.ClientFileDownload#1` and the returned HTTP URL.
//!
//! Conflicts (a file changed on both sides since the last sync) are never
//! guessed at: the planner leaves them as [`FileAction::Conflict`], the UI
//! asks the user, and [`ConflictChoice`] picks the copy that wins.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use steam_cm::emsg::K_ERESULT_OK;
use steam_content::{get_app_info, AppInfo, PicsError};
use steam_protos::{
    CCloudBeginAppUploadBatchRequest, CCloudBeginAppUploadBatchResponse, CCloudClientBeginFileUploadRequest,
    CCloudClientBeginFileUploadResponse, CCloudClientCommitFileUploadRequest, CCloudClientCommitFileUploadResponse,
    CCloudClientDeleteFileRequest, CCloudClientDeleteFileResponse, CCloudClientFileDownloadRequest, CCloudClientFileDownloadResponse,
    CCloudCompleteAppUploadBatchRequest, CCloudCompleteAppUploadBatchResponse, CCloudEnumerateUserFilesRequest,
    CCloudEnumerateUserFilesResponse,
};
use steam_session::{LoggedOnSession, SessionError};
use steam_vdf::Vdf;

use crate::library::session_dead;
use crate::model::{AppId, CloudFile, CloudFileAction, CloudFileState, CloudPhase, CloudSnapshot, ConflictChoice};
use crate::paths;

/// `k_EResultOK`, used as `batch_eresult` on a successful upload batch.
const BATCH_OK: u32 = K_ERESULT_OK;

/// Name Steam shows for this device in the cloud change list.
const MACHINE_NAME: &str = "RustySteam";

/// Maximum number of files one `EnumerateUserFiles` call asks for.
const PAGE: u32 = 1000;

// -- errors -------------------------------------------------------------------

#[derive(Debug)]
pub enum CloudError {
    /// A Steam service call failed.
    Session(SessionError),
    /// An HTTP transfer failed or returned the wrong bytes.
    Http(String),
    /// The app info could not be read from PICS.
    Pics(PicsError),
    /// The cloud config or a transfer was not usable.
    Message(String),
}

impl CloudError {
    /// True when the session connection itself is gone.
    pub fn is_dead(&self) -> bool {
        matches!(self, CloudError::Session(error) if session_dead(error))
    }

    /// A short friendly text for the UI.
    pub fn friendly(&self) -> String {
        match self {
            CloudError::Session(error) => format!("Steam Cloud did not answer: {error}"),
            CloudError::Http(message) => format!("Could not transfer the save file: {message}"),
            CloudError::Pics(error) => format!("Could not read the game info from Steam: {error}"),
            CloudError::Message(message) => message.clone(),
        }
    }
}

impl fmt::Display for CloudError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.friendly())
    }
}

impl From<SessionError> for CloudError {
    fn from(error: SessionError) -> Self {
        CloudError::Session(error)
    }
}

impl From<PicsError> for CloudError {
    fn from(error: PicsError) -> Self {
        CloudError::Pics(error)
    }
}

// -- cloud config from PICS ---------------------------------------------------

/// One entry of the game's `cloud.savefiles` list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveFileRule {
    /// Steam root name, e.g. `WinAppDataLocal` or `WinDocuments`.
    pub root: String,
    /// Sub-folder under that root (may be empty, may use backslashes).
    pub path: String,
    /// One or more comma-separated file patterns, e.g. `*.sav` or `*.sav,*.bak`.
    pub pattern: String,
    /// Whether sub-folders of `path` are included.
    pub recursive: bool,
}

/// What a game's cloud config in PICS says. `ufs` is Steam's name for it;
/// an empty `savefiles` list with a quota means the game uses the Steam
/// Cloud API itself and keeps its files in `Steam/userdata/<account>/<app>/remote`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CloudConfig {
    /// A cloud section (`ufs`/`cloud`) exists at all.
    pub configured: bool,
    pub enabled: bool,
    pub savefiles: Vec<SaveFileRule>,
}

/// Parse the `cloud` section of an app's PICS app info.
pub fn parse_cloud_config(info: &AppInfo) -> CloudConfig {
    parse_cloud_vdf(&info.vdf)
}

pub fn parse_cloud_vdf(vdf: &Vdf) -> CloudConfig {
    // PICS app info carries the Auto-Cloud config in the `ufs` section
    // (`savefiles`, `quota`, ...). Some older dumps call the same section
    // `cloud`; accept both.
    let Some(section) = vdf.get("ufs").or_else(|| vdf.get("cloud")) else {
        return CloudConfig::default();
    };
    let enabled_value = section.get("enabled").and_then(Vdf::as_str).unwrap_or("");
    let flag = !matches!(enabled_value.trim(), "0" | "false" | "");
    let mut savefiles = Vec::new();
    if let Some(list) = section.get("savefiles").and_then(Vdf::as_obj) {
        for (_key, entry) in list {
            // A rule may name the platforms it applies to (MacOS, Linux, ...).
            // Only Windows rules matter here; no list means every platform.
            if !rule_for_windows(entry) {
                continue;
            }
            let Some(rule) = parse_rule(entry) else {
                continue;
            };
            savefiles.push(rule);
        }
    }
    // A cloud section with a quota (or save file rules) means the game uses
    // Steam Cloud, also when it has no Auto-Cloud savefiles and writes via
    // the Steam Cloud API. An explicit `enabled 0` turns it off.
    let has_quota = section.get("quota").is_some() || section.get("maxnumfiles").is_some();
    let enabled = if enabled_value.trim().is_empty() {
        !savefiles.is_empty() || has_quota || section.get("savefiles").is_some()
    } else {
        flag
    };
    CloudConfig {
        configured: true,
        enabled,
        savefiles,
    }
}

fn rule_for_windows(entry: &Vdf) -> bool {
    let Some(platforms) = entry.get("platforms") else {
        return true;
    };
    let values: Vec<String> = match platforms {
        Vdf::Str(value) => vec![value.clone()],
        Vdf::Obj(pairs) => pairs.iter().filter_map(|(_, value)| value.as_str().map(str::to_string)).collect(),
    };
    values.is_empty()
        || values
            .iter()
            .any(|value| value.trim().eq_ignore_ascii_case("windows") || value.trim().eq_ignore_ascii_case("all"))
}

/// Steam's spelling of a save root, as it appears in cloud file names
/// (`%GameInstall%`, `%WinAppDataLocal%`, ...).
fn canonical_root(root: &str) -> String {
    let name = root.trim();
    let canonical = match name.to_ascii_lowercase().as_str() {
        "gameinstall" | "gameinstallonly" => "GameInstall",
        "winmydocuments" | "windocuments" => "WinMyDocuments",
        "winappdatalocal" => "WinAppDataLocal",
        "winappdatalocallow" => "WinAppDataLocalLow",
        "winappdataroaming" | "winroamingappdata" => "WinAppDataRoaming",
        "winsavedgames" => "WinSavedGames",
        "winprogramdata" => "WinProgramData",
        "winpublic" => "WinPublic",
        "winuserprofile" => "WinUserProfile",
        _ => return name.to_string(),
    };
    canonical.to_string()
}

/// Expand Steam path tokens such as `{64BitSteamID}`.
fn expand_tokens(text: &str, steam_id: u64) -> String {
    text.replace("{64BitSteamID}", &steam_id.to_string())
        .replace("{64bitsteamid}", &steam_id.to_string())
}

fn parse_rule(entry: &Vdf) -> Option<SaveFileRule> {
    let root = entry.get("root").and_then(Vdf::as_str)?.trim().to_string();
    if root.is_empty() {
        return None;
    }
    let path = entry.get("path").and_then(Vdf::as_str).unwrap_or("").trim().to_string();
    let pattern = entry
        .get("pattern")
        .and_then(Vdf::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("*")
        .to_string();
    let recursive = matches!(
        entry.get("recursive").and_then(Vdf::as_str).map(str::trim),
        Some("1") | Some("true") | Some("True")
    );
    Some(SaveFileRule {
        root,
        path,
        pattern,
        recursive,
    })
}

// -- local folders and files --------------------------------------------------

/// One resolved save location on this PC.
#[derive(Debug, Clone)]
pub struct CloudTarget {
    pub base_dir: PathBuf,
    pub patterns: Vec<String>,
    pub recursive: bool,
    /// Prefix Steam puts in front of the cloud file name for this rule, for
    /// example `%GameInstall%Saves/`.
    pub cloud_prefix: String,
}

/// One local save file found on disk.
#[derive(Debug, Clone)]
pub struct LocalEntry {
    pub path: PathBuf,
    pub size: u64,
    pub modified: u64,
    pub sha1: String,
}

/// One cloud save file as Steam lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteEntry {
    pub name: String,
    pub size: u64,
    pub modified: u64,
    pub sha1: String,
}

/// Turn a Steam cloud root name into a folder on this PC.
fn root_dir(root: &str) -> Option<PathBuf> {
    let env_dir = |key: &str| {
        std::env::var(key)
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map(PathBuf::from)
    };
    let home = || env_dir("USERPROFILE").or_else(|| env_dir("HOME"));
    let name = root.trim().to_ascii_lowercase();
    match name.as_str() {
        "winappdataroaming" | "winroamingappdata" => env_dir("APPDATA").or_else(|| home().map(|h| h.join(".config"))),
        "winappdatalocal" => env_dir("LOCALAPPDATA").or_else(|| home().map(|h| h.join(".local/share"))),
        "winappdatalocallow" => home().map(|h| h.join("AppData").join("LocalLow")),
        "windocuments" | "winmydocuments" => home().map(|h| h.join("Documents")),
        "winsavedgames" => home().map(|h| h.join("Saved Games")),
        "winprogramdata" => env_dir("PROGRAMDATA").or_else(home),
        "winpublic" => env_dir("PUBLIC").or_else(home),
        "winuserprofile" => home(),
        _ => None,
    }
}

/// Resolve the configured save rules to real folders. `install_dir` is the
/// game's install folder (for `gameinstall` roots); `steam_id` fills tokens
/// such as `{64BitSteamID}` in the configured path and pattern.
pub fn resolve_targets(config: &CloudConfig, install_dir: Option<&Path>, steam_id: u64) -> Vec<CloudTarget> {
    let mut targets = Vec::new();
    for rule in &config.savefiles {
        let base_root = if rule.root.eq_ignore_ascii_case("gameinstall") || rule.root.eq_ignore_ascii_case("gameinstallonly") {
            install_dir.map(Path::to_path_buf)
        } else {
            root_dir(&rule.root)
        };
        let Some(root) = base_root else {
            continue;
        };
        let configured_path = expand_tokens(&rule.path, steam_id);
        // Sub-folders in the config use Windows separators; reject any
        // that try to walk out of the root.
        let mut base = root.clone();
        let mut safe = true;
        let mut parts: Vec<&str> = Vec::new();
        for part in configured_path.split(['\\', '/']) {
            if part.is_empty() || part == "." {
                continue;
            }
            let path = Path::new(part);
            if part == ".." || path.is_absolute() || path.components().any(|c| !matches!(c, Component::Normal(_))) {
                safe = false;
                break;
            }
            base.push(part);
            parts.push(part);
        }
        if !safe {
            continue;
        }
        let patterns: Vec<String> = expand_tokens(&rule.pattern, steam_id)
            .split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        if patterns.is_empty() {
            continue;
        }
        let root_token = canonical_root(&rule.root);
        let cloud_prefix = if parts.is_empty() {
            format!("%{root_token}%")
        } else {
            format!("%{root_token}%{}/", parts.join("/"))
        };
        targets.push(CloudTarget {
            base_dir: base,
            patterns,
            recursive: rule.recursive,
            cloud_prefix,
        });
    }
    targets
}

fn is_dir(path: &Path) -> bool {
    std::fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false)
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some((pi, ti));
            pi += 1;
        } else if let Some((sp, st)) = star {
            pi = sp + 1;
            ti = st + 1;
            if let Some((_, st)) = star.as_mut() {
                *st = ti;
            }
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn matches_patterns(patterns: &[String], relative: &str, file_name: &str) -> bool {
    let rel = relative.to_lowercase();
    let name = file_name.to_lowercase();
    patterns.iter().any(|pattern| {
        let pat = pattern.replace('\\', "/").to_lowercase();
        wildcard_match(&pat, &rel) || wildcard_match(&pat, &name)
    })
}

fn sha1_hex(bytes: &[u8]) -> String {
    hex::encode(Sha1::digest(bytes))
}

fn modified_secs(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn timestamp_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Scan every target folder for save files. The key of a file is the name
/// Steam Cloud uses for it: the rule's `%Root%` token and save path, then the
/// path relative to the save folder with `/` separators (for example
/// `%GameInstall%Saves/0.celeste`).
pub fn scan_local(targets: &[CloudTarget]) -> BTreeMap<String, LocalEntry> {
    let mut found = BTreeMap::new();
    for target in targets {
        if !is_dir(&target.base_dir) {
            continue;
        }
        // Each stack entry carries its own nesting depth, so a folder with
        // many sibling subfolders is not mistaken for one nested 32 levels
        // deep (a single counter popped once per visited directory would
        // hit the cap after 32 *siblings*, silently truncating the scan).
        let mut dirs = vec![(target.base_dir.clone(), 0u32)];
        while let Some((dir, depth)) = dirs.pop() {
            if depth > 32 {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(file_type) = entry.file_type() else {
                    continue;
                };
                if file_type.is_dir() {
                    if target.recursive {
                        dirs.push((path, depth + 1));
                    }
                    continue;
                }
                if !file_type.is_file() {
                    continue;
                }
                let Ok(relative) = path.strip_prefix(&target.base_dir) else {
                    continue;
                };
                let relative: String = relative
                    .components()
                    .filter_map(|c| match c {
                        Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("/");
                let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if !matches_patterns(&target.patterns, &relative, &file_name) {
                    continue;
                }
                let cloud_name = format!("{}{relative}", target.cloud_prefix);
                if found.contains_key(&cloud_name) {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                let Ok(bytes) = std::fs::read(&path) else {
                    continue;
                };
                found.insert(
                    cloud_name,
                    LocalEntry {
                        path,
                        size: bytes.len() as u64,
                        modified: modified_secs(&meta),
                        sha1: sha1_hex(&bytes),
                    },
                );
            }
        }
    }
    found
}

/// The save folder of a game that uses the Steam Cloud API itself:
/// `<Steam>/userdata/<account id>/<app id>/remote`. Picks the Steam root
/// that holds this account (the install folder's Steam root first, then
/// every Steam root found on this machine).
fn userdata_targets(install_dir: Option<&Path>, steam_id: u64, app_id: u32) -> Vec<CloudTarget> {
    let account = crate::model::account_id_from_steam_id(steam_id).to_string();
    let derived = install_dir.and_then(|dir| {
        dir.ancestors()
            .find(|ancestor| {
                ancestor
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case("steamapps"))
            })
            .and_then(Path::parent)
            .map(Path::to_path_buf)
    });
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(root) = &derived {
        candidates.push(root.clone());
    }
    for root in crate::installed::steam_roots() {
        if !candidates.contains(&root) {
            candidates.push(root);
        }
    }
    let with_account = candidates
        .iter()
        .find(|root| root.join("userdata").join(&account).is_dir())
        .cloned();
    let root = with_account
        .or_else(|| derived.filter(|root| root.join("steamapps").is_dir()))
        .or_else(|| candidates.into_iter().next());
    let Some(root) = root else {
        return Vec::new();
    };
    let base_dir = root
        .join("userdata")
        .join(account)
        .join(app_id.to_string())
        .join("remote");
    vec![CloudTarget {
        base_dir,
        patterns: vec!["*".to_string()],
        recursive: false,
        cloud_prefix: String::new(),
    }]
}

/// Where a cloud file with this name belongs on disk, based on the game's
/// save rules. Steam names Auto-Cloud files as `%Root%path/file`; a legacy
/// file written through the Steam Cloud API has no root token and is stored
/// under the rule's save folder as-is.
fn local_path_for(targets: &[CloudTarget], name: &str) -> Option<PathBuf> {
    let has_token = name.starts_with('%') && name[1..].contains('%');
    for target in targets {
        let Some(rest) = strip_prefix_ignore_case(name, &target.cloud_prefix) else {
            continue;
        };
        if rest.is_empty() {
            continue;
        }
        let rest_name = rest.rsplit('/').next().unwrap_or(rest);
        if !matches_patterns(&target.patterns, rest, rest_name) {
            continue;
        }
        if let Some(path) = join_under(&target.base_dir, rest) {
            return Some(path);
        }
    }
    if has_token {
        return None;
    }
    let file_name = name.rsplit('/').next().unwrap_or(name);
    for target in targets {
        if !matches_patterns(&target.patterns, name, file_name) {
            continue;
        }
        if let Some(path) = join_under(&target.base_dir, name) {
            return Some(path);
        }
    }
    None
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        Some(&text[prefix.len()..])
    } else {
        None
    }
}

fn join_under(base: &Path, relative: &str) -> Option<PathBuf> {
    let mut path = base.to_path_buf();
    for part in relative.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains('\\') {
            return None;
        }
        path.push(part);
    }
    if path.starts_with(base) {
        Some(path)
    } else {
        None
    }
}

// -- Steam Cloud service calls ------------------------------------------------

/// List all cloud files of one game (`Cloud.EnumerateUserFiles#1`).
pub async fn list_remote(session: &mut LoggedOnSession, app_id: u32) -> Result<BTreeMap<String, RemoteEntry>, CloudError> {
    let mut files = BTreeMap::new();
    let mut start = 0u32;
    for _ in 0..32 {
        let request = CCloudEnumerateUserFilesRequest {
            appid: Some(app_id),
            extended_details: Some(true),
            count: Some(PAGE),
            start_index: Some(start),
        };
        let response: CCloudEnumerateUserFilesResponse = session.call_service_method("Cloud.EnumerateUserFiles#1", &request).await?;
        let page_len = response.files.len() as u32;
        for file in response.files {
            let Some(name) = file.filename.filter(|name| !name.trim().is_empty()) else {
                continue;
            };
            files.insert(
                name.clone(),
                RemoteEntry {
                    name,
                    size: file.file_size.unwrap_or(0) as u64,
                    modified: file.timestamp.unwrap_or(0),
                    sha1: file.file_sha.unwrap_or_default().trim().to_ascii_lowercase(),
                },
            );
        }
        let total = response.total_files.unwrap_or(0);
        start = start.saturating_add(page_len);
        if page_len == 0 || start >= total {
            break;
        }
    }
    Ok(files)
}

fn build_url(host: &str, path: &str, use_https: bool) -> String {
    let base = if host.starts_with("http://") || host.starts_with("https://") {
        host.trim_end_matches('/').to_string()
    } else {
        format!("{}://{}", if use_https { "https" } else { "http" }, host.trim_end_matches('/'))
    };
    if path.starts_with('/') {
        format!("{base}{path}")
    } else {
        format!("{base}/{path}")
    }
}

/// Download one cloud save file (`Cloud.ClientFileDownload#1` + the HTTP URL
/// it returns).
pub async fn download_file(
    session: &mut LoggedOnSession,
    http: &reqwest::Client,
    app_id: u32,
    name: &str,
) -> Result<Vec<u8>, CloudError> {
    let request = CCloudClientFileDownloadRequest {
        appid: Some(app_id),
        filename: Some(name.to_string()),
        realm: Some(1),
        force_proxy: Some(false),
    };
    let response: CCloudClientFileDownloadResponse = session.call_service_method("Cloud.ClientFileDownload#1", &request).await?;
    if response.is_explicit_delete.unwrap_or(false) {
        return Err(CloudError::Message(format!("{name} was deleted in the cloud.")));
    }
    if response.encrypted.unwrap_or(false) {
        return Err(CloudError::Message(format!(
            "{name} is encrypted by the official Steam client. RustySteam cannot read it."
        )));
    }
    let host = response.url_host.unwrap_or_default();
    let path = response.url_path.unwrap_or_default();
    if host.is_empty() {
        return Err(CloudError::Message(format!("Steam gave no download address for {name}.")));
    }
    let url = build_url(&host, &path, response.use_https.unwrap_or(true));
    let mut builder = http.get(&url);
    for header in response.request_headers {
        let (Some(key), Some(value)) = (header.name, header.value) else {
            continue;
        };
        let Ok(key) = reqwest::header::HeaderName::from_bytes(key.as_bytes()) else {
            continue;
        };
        let Ok(value) = reqwest::header::HeaderValue::from_str(&value) else {
            continue;
        };
        builder = builder.header(key, value);
    }
    let answer = builder.send().await.map_err(|error| CloudError::Http(error.to_string()))?;
    if !answer.status().is_success() {
        return Err(CloudError::Http(format!("Steam answered HTTP {}", answer.status().as_u16())));
    }
    let bytes = answer
        .bytes()
        .await
        .map_err(|error| CloudError::Http(error.to_string()))?
        .to_vec();
    if let Some(expected) = response.sha_file.as_ref().filter(|sha| !sha.is_empty()) {
        if Sha1::digest(&bytes)[..] != expected[..] {
            return Err(CloudError::Http(format!("{name} arrived damaged (checksum mismatch).")));
        }
    }
    Ok(bytes)
}

/// Start an upload batch (`Cloud.BeginAppUploadBatch#1`) and return its id.
pub async fn begin_batch(session: &mut LoggedOnSession, app_id: u32, upload: &[String], delete: &[String]) -> Result<u64, CloudError> {
    if upload.is_empty() && delete.is_empty() {
        return Ok(0);
    }
    let request = CCloudBeginAppUploadBatchRequest {
        appid: Some(app_id),
        machine_name: Some(MACHINE_NAME.to_string()),
        files_to_upload: upload.to_vec(),
        files_to_delete: delete.to_vec(),
        client_id: Some(0),
        app_build_id: Some(0),
    };
    let response: CCloudBeginAppUploadBatchResponse = session.call_service_method("Cloud.BeginAppUploadBatch#1", &request).await?;
    Ok(response.batch_id.unwrap_or(0))
}

/// Finish an upload batch (`Cloud.CompleteAppUploadBatchBlocking#1`).
pub async fn complete_batch(session: &mut LoggedOnSession, app_id: u32, batch_id: u64, success: bool) -> Result<(), CloudError> {
    if batch_id == 0 {
        return Ok(());
    }
    let request = CCloudCompleteAppUploadBatchRequest {
        appid: Some(app_id),
        batch_id: Some(batch_id),
        batch_eresult: Some(if success { BATCH_OK } else { 2 }),
    };
    let _: CCloudCompleteAppUploadBatchResponse = session
        .call_service_method("Cloud.CompleteAppUploadBatchBlocking#1", &request)
        .await?;
    Ok(())
}

/// Upload one save file: ask for upload blocks (`Cloud.ClientBeginFileUpload#1`),
/// send each block with its HTTP method, then commit the file
/// (`Cloud.ClientCommitFileUpload#1`).
#[allow(clippy::too_many_arguments)]
pub async fn upload_file(
    session: &mut LoggedOnSession,
    http: &reqwest::Client,
    app_id: u32,
    batch_id: u64,
    name: &str,
    bytes: &[u8],
    modified: u64,
) -> Result<(), CloudError> {
    let size = u32::try_from(bytes.len()).map_err(|_| CloudError::Message(format!("{name} is too large for Steam Cloud.")))?;
    let sha: Vec<u8> = Sha1::digest(bytes).to_vec();
    let request = CCloudClientBeginFileUploadRequest {
        appid: Some(app_id),
        file_size: Some(size),
        raw_file_size: Some(size),
        file_sha: Some(sha.clone().into()),
        time_stamp: Some(modified),
        filename: Some(name.to_string()),
        platforms_to_sync: Some(u32::MAX),
        cell_id: Some(0),
        can_encrypt: Some(false),
        is_shared_file: Some(false),
        upload_batch_id: Some(batch_id),
        ..Default::default()
    };
    let response: CCloudClientBeginFileUploadResponse = session.call_service_method("Cloud.ClientBeginFileUpload#1", &request).await?;
    if response.encrypt_file.unwrap_or(false) {
        return Err(CloudError::Message(format!("Steam asked to encrypt {name}; RustySteam does not support that.")));
    }
    for block in response.block_requests {
        let offset = block.block_offset.unwrap_or(0) as usize;
        let length = block.block_length.unwrap_or(0) as usize;
        let body: Vec<u8> = match block.explicit_body_data {
            Some(data) => data.to_vec(),
            None => {
                let end = offset.saturating_add(length).min(bytes.len());
                if offset >= end {
                    Vec::new()
                } else {
                    bytes[offset..end].to_vec()
                }
            }
        };
        let host = block.url_host.unwrap_or_default();
        let path = block.url_path.unwrap_or_default();
        if host.is_empty() {
            return Err(CloudError::Message(format!("Steam gave no upload address for {name}.")));
        }
        let url = build_url(&host, &path, block.use_https.unwrap_or(true));
        // Steam's EHTTPMethod enum: 1 GET, 2 HEAD, 3 POST, 4 PUT, 5 DELETE.
        let method = match block.http_method.unwrap_or(4) {
            3 => reqwest::Method::POST,
            1 => reqwest::Method::GET,
            _ => reqwest::Method::PUT,
        };
        let mut builder = http.request(method, &url).header(reqwest::header::CONTENT_LENGTH, body.len());
        for header in block.request_headers {
            let (Some(key), Some(value)) = (header.name, header.value) else {
                continue;
            };
            let Ok(key) = reqwest::header::HeaderName::from_bytes(key.as_bytes()) else {
                continue;
            };
            let Ok(value) = reqwest::header::HeaderValue::from_str(&value) else {
                continue;
            };
            builder = builder.header(key, value);
        }
        let answer = builder
            .body(body)
            .send()
            .await
            .map_err(|error| CloudError::Http(error.to_string()))?;
        if !answer.status().is_success() {
            return Err(CloudError::Http(format!("Upload of {name} failed with HTTP {}.", answer.status().as_u16())));
        }
    }
    let commit = CCloudClientCommitFileUploadRequest {
        transfer_succeeded: Some(true),
        appid: Some(app_id),
        file_sha: Some(sha.into()),
        filename: Some(name.to_string()),
    };
    let committed: CCloudClientCommitFileUploadResponse = session
        .call_service_method("Cloud.ClientCommitFileUpload#1", &commit)
        .await?;
    if !committed.file_committed.unwrap_or(false) {
        return Err(CloudError::Message(format!("Steam did not keep the uploaded file {name}.")));
    }
    Ok(())
}

/// Delete one cloud save file (`Cloud.ClientDeleteFile#1`).
pub async fn delete_remote(session: &mut LoggedOnSession, app_id: u32, name: &str, batch_id: Option<u64>) -> Result<(), CloudError> {
    let request = CCloudClientDeleteFileRequest {
        appid: Some(app_id),
        filename: Some(name.to_string()),
        is_explicit_delete: Some(true),
        upload_batch_id: batch_id,
    };
    let _: CCloudClientDeleteFileResponse = session.call_service_method("Cloud.ClientDeleteFile#1", &request).await?;
    Ok(())
}

// -- sync state on disk -------------------------------------------------------

/// The last synced state of one game: the SHA-1 every file had after the
/// last successful sync, plus when that was.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SyncState {
    #[serde(default)]
    last_sync: u64,
    #[serde(default)]
    files: BTreeMap<String, String>,
}

fn state_path(steam_id: u64, app_id: u32) -> PathBuf {
    paths::cloud_state_dir().join(format!("{steam_id}-{app_id}.json"))
}

fn load_state(steam_id: u64, app_id: u32) -> SyncState {
    let path = state_path(steam_id, app_id);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_state(steam_id: u64, app_id: u32, state: &SyncState) -> bool {
    let path = state_path(steam_id, app_id);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    serde_json::to_string_pretty(state)
        .ok()
        .map(|text| std::fs::write(&path, text).is_ok())
        .unwrap_or(false)
}

// -- planning -----------------------------------------------------------------

/// What to do with one save file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileAction {
    Upload(String),
    Download(String),
    DeleteRemote(String),
    DeleteLocal(String),
    Conflict(String),
}

impl FileAction {
    pub fn name(&self) -> &str {
        match self {
            FileAction::Upload(name)
            | FileAction::Download(name)
            | FileAction::DeleteRemote(name)
            | FileAction::DeleteLocal(name)
            | FileAction::Conflict(name) => name,
        }
    }
}

/// Compare local files, cloud files and the last synced state.
///
/// Rules, per file:
/// - both sides equal -> nothing;
/// - only local changed since the last sync -> upload;
/// - only cloud changed -> download;
/// - a new file on one side -> copy it to the other side;
/// - one side deleted and the other did not change -> delete on the other side;
/// - both changed, or both exist differently with no common base -> conflict.
pub fn plan(
    local: &BTreeMap<String, LocalEntry>,
    remote: &BTreeMap<String, RemoteEntry>,
    base: &BTreeMap<String, String>,
) -> Vec<FileAction> {
    let mut names: BTreeSet<&String> = BTreeSet::new();
    names.extend(local.keys());
    names.extend(remote.keys());
    let mut actions = Vec::new();
    for name in names {
        let local_sha = local.get(name).map(|entry| entry.sha1.as_str());
        let remote_sha = remote.get(name).map(|entry| entry.sha1.as_str());
        let base_sha = base.get(name).map(String::as_str);
        if local_sha == remote_sha {
            continue;
        }
        let action = match (local_sha, remote_sha) {
            (Some(local_sha), Some(remote_sha)) => {
                if base_sha == Some(local_sha) && base_sha != Some(remote_sha) {
                    Some(FileAction::Download(name.clone()))
                } else if base_sha == Some(remote_sha) && base_sha != Some(local_sha) {
                    Some(FileAction::Upload(name.clone()))
                } else {
                    // Both sides changed, or they differ with no base at all.
                    Some(FileAction::Conflict(name.clone()))
                }
            }
            (Some(local_sha), None) => match base_sha {
                None => Some(FileAction::Upload(name.clone())),
                Some(sha) if sha == local_sha => Some(FileAction::DeleteLocal(name.clone())),
                Some(_) => Some(FileAction::Conflict(name.clone())),
            },
            (None, Some(remote_sha)) => match base_sha {
                None => Some(FileAction::Download(name.clone())),
                Some(sha) if sha == remote_sha => Some(FileAction::DeleteRemote(name.clone())),
                Some(_) => Some(FileAction::Conflict(name.clone())),
            },
            (None, None) => None,
        };
        if let Some(action) = action {
            actions.push(action);
        }
    }
    actions
}

/// The concrete action a conflict turns into once the user chooses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedAction {
    Upload(String),
    Download(String),
    DeleteRemote(String),
    DeleteLocal(String),
}

impl ResolvedAction {
    pub fn name(&self) -> &str {
        match self {
            ResolvedAction::Upload(name)
            | ResolvedAction::Download(name)
            | ResolvedAction::DeleteRemote(name)
            | ResolvedAction::DeleteLocal(name) => name,
        }
    }
}

/// Turn the planner output into concrete actions, resolving conflicts with
/// the user's choice.
pub fn resolve(
    actions: Vec<FileAction>,
    local: &BTreeMap<String, LocalEntry>,
    remote: &BTreeMap<String, RemoteEntry>,
    choice: ConflictChoice,
) -> Vec<ResolvedAction> {
    let mut resolved = Vec::new();
    for action in actions {
        match action {
            FileAction::Upload(name) => resolved.push(ResolvedAction::Upload(name)),
            FileAction::Download(name) => resolved.push(ResolvedAction::Download(name)),
            FileAction::DeleteRemote(name) => resolved.push(ResolvedAction::DeleteRemote(name)),
            FileAction::DeleteLocal(name) => resolved.push(ResolvedAction::DeleteLocal(name)),
            FileAction::Conflict(name) => {
                let local_entry = local.get(&name);
                let remote_entry = remote.get(&name);
                let keep_local = match choice {
                    ConflictChoice::KeepLocal => true,
                    ConflictChoice::KeepRemote => false,
                    ConflictChoice::KeepNewest => {
                        let local_time = local_entry.map(|entry| entry.modified).unwrap_or(0);
                        let remote_time = remote_entry.map(|entry| entry.modified).unwrap_or(0);
                        if local_time != remote_time {
                            local_time > remote_time
                        } else {
                            // No usable time on one side: keep the file that
                            // still exists so nothing is lost.
                            local_entry.is_some() || remote_entry.is_none()
                        }
                    }
                };
                if keep_local {
                    if local_entry.is_some() {
                        resolved.push(ResolvedAction::Upload(name));
                    } else {
                        resolved.push(ResolvedAction::DeleteRemote(name));
                    }
                } else if remote_entry.is_some() {
                    resolved.push(ResolvedAction::Download(name));
                } else {
                    resolved.push(ResolvedAction::DeleteLocal(name));
                }
            }
        }
    }
    resolved
}

/// Drop the leading `%Root%` token from a cloud file name for the UI.
fn display_cloud_name(name: &str) -> String {
    if let Some(rest) = name.strip_prefix('%') {
        if let Some(end) = rest.find('%') {
            let tail = rest[end + 1..].trim_start_matches('/');
            if !tail.is_empty() {
                return tail.to_string();
            }
        }
    }
    name.to_string()
}

fn state_of(action: Option<&FileAction>) -> CloudFileState {
    match action {
        Some(FileAction::Upload(_)) => CloudFileState::Upload,
        Some(FileAction::Download(_)) => CloudFileState::Download,
        Some(FileAction::DeleteRemote(_)) => CloudFileState::DeleteRemote,
        Some(FileAction::DeleteLocal(_)) => CloudFileState::DeleteLocal,
        Some(FileAction::Conflict(_)) => CloudFileState::Conflict,
        None => CloudFileState::Synced,
    }
}

fn build_files(
    local: &BTreeMap<String, LocalEntry>,
    remote: &BTreeMap<String, RemoteEntry>,
    actions: &[FileAction],
) -> Vec<CloudFile> {
    let mut names: BTreeSet<&String> = BTreeSet::new();
    names.extend(local.keys());
    names.extend(remote.keys());
    names
        .into_iter()
        .map(|name| {
            let action = actions.iter().find(|action| action.name() == name.as_str());
            let l = local.get(name);
            let r = remote.get(name);
            CloudFile {
                name: display_cloud_name(name),
                raw_name: name.clone(),
                local_size: l.map(|entry| entry.size).unwrap_or(0),
                remote_size: r.map(|entry| entry.size).unwrap_or(0),
                local_modified: l.map(|entry| entry.modified).unwrap_or(0),
                remote_modified: r.map(|entry| entry.modified).unwrap_or(0),
                state: state_of(action),
            }
        })
        .collect()
}

// -- high-level inspect and sync ----------------------------------------------

struct Collected {
    enabled: bool,
    note: String,
    folders: Vec<String>,
    targets: Vec<CloudTarget>,
    local: BTreeMap<String, LocalEntry>,
    remote: BTreeMap<String, RemoteEntry>,
    base: BTreeMap<String, String>,
    last_sync: u64,
}

async fn collect(
    session: &mut LoggedOnSession,
    http: &reqwest::Client,
    steam_id: u64,
    app_id: AppId,
    install_dir: Option<&Path>,
) -> Result<Collected, CloudError> {
    let info = get_app_info(http, session, app_id.0, None, false).await?;
    let config = parse_cloud_config(&info);
    let mut collected = Collected {
        enabled: false,
        note: String::new(),
        folders: Vec::new(),
        targets: Vec::new(),
        local: BTreeMap::new(),
        remote: BTreeMap::new(),
        base: BTreeMap::new(),
        last_sync: 0,
    };
    let mut prefetched_remote = None;
    let targets = if config.enabled && !config.savefiles.is_empty() {
        resolve_targets(&config, install_dir, steam_id)
    } else if config.configured && !config.enabled {
        collected.note = "Steam Cloud is turned off for this game.".to_string();
        return Ok(collected);
    } else if config.enabled {
        // A cloud section with a quota but no save files: the game uses the
        // Steam Cloud API and stores its files under Steam/userdata.
        userdata_targets(install_dir, steam_id, app_id.0)
    } else {
        // No Auto-Cloud config at all. The game may still use the Steam
        // Cloud API; check whether it has files locally or in the cloud.
        let candidate = userdata_targets(install_dir, steam_id, app_id.0);
        let remote = list_remote(session, app_id.0).await?;
        if remote.is_empty() && scan_local(&candidate).is_empty() {
            collected.note = "This game does not use Steam Cloud.".to_string();
            return Ok(collected);
        }
        prefetched_remote = Some(remote);
        candidate
    };
    if targets.is_empty() {
        // No local save folder yet (the game is not installed, or the save
        // folder only lives inside the install folder). Still show what
        // Steam Cloud holds; syncing stays off until there is a folder.
        collected.note = if install_dir.is_none() {
            "This game is not installed on this PC. Steam Cloud files are shown; install the game to sync them."
                .to_string()
        } else {
            "RustySteam does not know where this game keeps its save files on this PC.".to_string()
        };
        collected.remote = match prefetched_remote {
            Some(remote) => remote,
            None => list_remote(session, app_id.0).await?,
        };
        let state = load_state(steam_id, app_id.0);
        collected.base = state.files;
        collected.last_sync = state.last_sync;
        return Ok(collected);
    }
    collected.folders = {
        let mut seen = BTreeSet::new();
        for target in &targets {
            let mut label = target.base_dir.display().to_string();
            label = label.replace('\\', "/");
            seen.insert(label);
        }
        seen.into_iter().collect()
    };
    collected.local = scan_local(&targets);
    collected.remote = match prefetched_remote {
        Some(remote) => remote,
        None => list_remote(session, app_id.0).await?,
    };
    let state = load_state(steam_id, app_id.0);
    collected.base = state.files;
    collected.last_sync = state.last_sync;
    collected.targets = targets;
    collected.enabled = true;
    Ok(collected)
}

fn snapshot_from(
    collected: &Collected,
    app_id: AppId,
    app_name: &str,
    phase: CloudPhase,
    actions: &[FileAction],
) -> CloudSnapshot {
    CloudSnapshot {
        app_id,
        app_name: app_name.to_string(),
        enabled: collected.enabled,
        note: collected.note.clone(),
        folders: collected.folders.clone(),
        files: build_files(&collected.local, &collected.remote, actions),
        phase,
        last_sync_unix: collected.last_sync,
    }
}

/// The result of one cloud job: the new snapshot, plus whether the CM
/// connection itself died (so the backend can sign in again).
pub struct CloudOutcome {
    pub snapshot: CloudSnapshot,
    pub dead: bool,
}

/// Look at one game's cloud saves without changing anything.
pub async fn inspect(
    session: &mut LoggedOnSession,
    http: &reqwest::Client,
    steam_id: u64,
    app_id: AppId,
    app_name: &str,
    install_dir: Option<&Path>,
) -> CloudOutcome {
    match collect(session, http, steam_id, app_id, install_dir).await {
        Ok(collected) => {
            let actions = plan(&collected.local, &collected.remote, &collected.base);
            CloudOutcome {
                snapshot: snapshot_from(&collected, app_id, app_name, CloudPhase::Ready, &actions),
                dead: false,
            }
        }
        Err(error) => {
            let dead = error.is_dead();
            CloudOutcome {
                snapshot: failed_snapshot(app_id, app_name, &error),
                dead,
            }
        }
    }
}

fn failed_snapshot(app_id: AppId, app_name: &str, error: &CloudError) -> CloudSnapshot {
    CloudSnapshot {
        app_id,
        app_name: app_name.to_string(),
        enabled: false,
        note: String::new(),
        folders: Vec::new(),
        files: Vec::new(),
        phase: CloudPhase::Failed(error.friendly()),
        last_sync_unix: 0,
    }
}

/// Sync one game's cloud saves: uploads and cloud deletions go in one upload
/// batch, downloads are written to the save folder. Conflicts are resolved
/// with `choice`. Returns the new snapshot (with what is left to do, if an
/// error stopped the sync halfway).
pub async fn sync(
    session: &mut LoggedOnSession,
    http: &reqwest::Client,
    steam_id: u64,
    app_id: AppId,
    app_name: &str,
    install_dir: Option<&Path>,
    choice: ConflictChoice,
) -> CloudOutcome {
    let collected = match collect(session, http, steam_id, app_id, install_dir).await {
        Ok(collected) => collected,
        Err(error) => {
            let dead = error.is_dead();
            return CloudOutcome {
                snapshot: failed_snapshot(app_id, app_name, &error),
                dead,
            };
        }
    };
    if !collected.enabled || collected.targets.is_empty() {
        let actions = plan(&collected.local, &collected.remote, &collected.base);
        return CloudOutcome {
            snapshot: snapshot_from(&collected, app_id, app_name, CloudPhase::Ready, &actions),
            dead: false,
        };
    }
    let actions = plan(&collected.local, &collected.remote, &collected.base);
    let resolved = resolve(actions, &collected.local, &collected.remote, choice);
    let mut state = SyncState {
        last_sync: collected.last_sync,
        files: collected.base.clone(),
    };
    let mut uploaded = 0u32;
    let mut downloaded = 0u32;
    let mut deleted = 0u32;

    let uploads: Vec<&ResolvedAction> = resolved
        .iter()
        .filter(|action| matches!(action, ResolvedAction::Upload(_)))
        .collect();
    let deletes_remote: Vec<&ResolvedAction> = resolved
        .iter()
        .filter(|action| matches!(action, ResolvedAction::DeleteRemote(_)))
        .collect();

    let mut failure: Option<CloudError> = None;
    if !uploads.is_empty() || !deletes_remote.is_empty() {
        let upload_names: Vec<String> = uploads.iter().map(|action| action.name().to_string()).collect();
        let delete_names: Vec<String> = deletes_remote.iter().map(|action| action.name().to_string()).collect();
        let batch = match begin_batch(session, app_id.0, &upload_names, &delete_names).await {
            Ok(batch) => batch,
            Err(error) => {
                failure = Some(error);
                0
            }
        };
        if failure.is_none() {
            for action in &uploads {
                let name = action.name();
                let Some(entry) = collected.local.get(name) else {
                    continue;
                };
                let Ok(bytes) = std::fs::read(&entry.path) else {
                    failure = Some(CloudError::Message(format!("Could not read {name} on disk.")));
                    break;
                };
                if let Err(error) = upload_file(session, http, app_id.0, batch, name, &bytes, entry.modified).await {
                    failure = Some(error);
                    break;
                }
                state.files.insert(name.to_string(), entry.sha1.clone());
                uploaded += 1;
            }
        }
        if failure.is_none() {
            for action in &deletes_remote {
                let name = action.name();
                if let Err(error) = delete_remote(session, app_id.0, name, Some(batch)).await {
                    failure = Some(error);
                    break;
                }
                state.files.remove(name);
                deleted += 1;
            }
        }
        let ok = failure.is_none();
        if let Err(error) = complete_batch(session, app_id.0, batch, ok).await {
            if failure.is_none() {
                failure = Some(error);
            }
        }
    }

    if failure.is_none() {
        for action in &resolved {
            match action {
                ResolvedAction::Download(name) => {
                    let Some(entry) = collected.remote.get(name) else {
                        continue;
                    };
                    let Some(dest) = local_path_for(&collected.targets, name) else {
                        failure = Some(CloudError::Message(format!("No local save folder for {name}.")));
                        break;
                    };
                    match download_file(session, http, app_id.0, name).await {
                        Ok(bytes) => {
                            if let Some(parent) = dest.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            let temp = dest.with_extension("rustysteam-tmp");
                            let written = std::fs::write(&temp, &bytes)
                                .map_err(|error| error.to_string())
                                .and_then(|_| {
                                    if dest.exists() {
                                        let _ = std::fs::remove_file(&dest);
                                    }
                                    std::fs::rename(&temp, &dest).map_err(|error| error.to_string())
                                });
                            match written {
                                Ok(()) => {
                                    if entry.modified > 0 {
                                        if let Ok(file) = std::fs::File::options().write(true).open(&dest) {
                                            let _ = file.set_modified(UNIX_EPOCH + Duration::from_secs(entry.modified));
                                        }
                                    }
                                    state.files.insert(name.to_string(), entry.sha1.clone());
                                    downloaded += 1;
                                }
                                Err(message) => {
                                    failure = Some(CloudError::Message(format!("Could not save {name}: {message}")));
                                    break;
                                }
                            }
                        }
                        Err(error) => {
                            failure = Some(error);
                            break;
                        }
                    }
                }
                ResolvedAction::DeleteLocal(name) => {
                    if let Some(entry) = collected.local.get(name) {
                        if std::fs::remove_file(&entry.path).is_err() {
                            failure = Some(CloudError::Message(format!("Could not delete {name} on disk.")));
                            break;
                        }
                    }
                    state.files.remove(name);
                    deleted += 1;
                }
                ResolvedAction::Upload(_) | ResolvedAction::DeleteRemote(_) => {}
            }
        }
    }

    state.last_sync = timestamp_secs();
    let _ = save_state(steam_id, app_id.0, &state);

    if let Some(error) = failure {
        // Report what is left after the error, with the failure on top.
        let dead = error.is_dead();
        let mut after = collected;
        after.base = state.files;
        after.last_sync = state.last_sync;
        after.local = scan_local(&after.targets);
        let actions = plan(&after.local, &after.remote, &after.base);
        let mut snapshot = snapshot_from(&after, app_id, app_name, CloudPhase::Failed(error.friendly()), &actions);
        snapshot.last_sync_unix = state.last_sync;
        return CloudOutcome { snapshot, dead };
    }

    // Refresh both sides so the screen shows the real result.
    let mut after = collected;
    after.base = state.files;
    after.last_sync = state.last_sync;
    after.local = scan_local(&after.targets);
    if let Ok(remote) = list_remote(session, app_id.0).await {
        after.remote = remote;
    }
    let remaining = plan(&after.local, &after.remote, &after.base);
    CloudOutcome {
        snapshot: snapshot_from(
            &after,
            app_id,
            app_name,
            CloudPhase::Done {
                uploaded,
                downloaded,
                deleted,
            },
            &remaining,
        ),
        dead: false,
    }
}

/// Sync one save file: upload the local copy, download the cloud copy, or
/// delete the copy in Steam Cloud. Returns the new snapshot of the game.
pub async fn sync_file(
    session: &mut LoggedOnSession,
    http: &reqwest::Client,
    steam_id: u64,
    app_id: AppId,
    app_name: &str,
    install_dir: Option<&Path>,
    raw_name: &str,
    action: CloudFileAction,
) -> CloudOutcome {
    let collected = match collect(session, http, steam_id, app_id, install_dir).await {
        Ok(collected) => collected,
        Err(error) => {
            let dead = error.is_dead();
            return CloudOutcome {
                snapshot: failed_snapshot(app_id, app_name, &error),
                dead,
            };
        }
    };
    if !collected.enabled || collected.targets.is_empty() {
        let actions = plan(&collected.local, &collected.remote, &collected.base);
        return CloudOutcome {
            snapshot: snapshot_from(&collected, app_id, app_name, CloudPhase::Ready, &actions),
            dead: false,
        };
    }

    let mut state = SyncState {
        last_sync: collected.last_sync,
        files: collected.base.clone(),
    };
    let mut uploaded = 0u32;
    let mut downloaded = 0u32;
    let mut deleted = 0u32;

    let result: Result<(), CloudError> = async {
        match action {
            CloudFileAction::Upload => {
                let entry = collected
                    .local
                    .get(raw_name)
                    .ok_or_else(|| CloudError::Message(format!("{raw_name} is not on this PC.")))?;
                let bytes = std::fs::read(&entry.path)
                    .map_err(|_| CloudError::Message(format!("Could not read {raw_name} on disk.")))?;
                let batch = begin_batch(session, app_id.0, &[raw_name.to_string()], &[]).await?;
                let sent = upload_file(session, http, app_id.0, batch, raw_name, &bytes, entry.modified).await;
                let ok = sent.is_ok();
                let completed = complete_batch(session, app_id.0, batch, ok).await;
                sent?;
                completed?;
                state.files.insert(raw_name.to_string(), entry.sha1.clone());
                uploaded = 1;
            }
            CloudFileAction::Download => {
                let entry = collected
                    .remote
                    .get(raw_name)
                    .ok_or_else(|| CloudError::Message(format!("{raw_name} is not in Steam Cloud.")))?;
                let dest = local_path_for(&collected.targets, raw_name)
                    .ok_or_else(|| CloudError::Message(format!("No local save folder for {raw_name}.")))?;
                let bytes = download_file(session, http, app_id.0, raw_name).await?;
                if let Some(parent) = dest.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let temp = dest.with_extension("rustysteam-tmp");
                let written = std::fs::write(&temp, &bytes)
                    .map_err(|error| CloudError::Message(format!("Could not save {raw_name}: {error}")))
                    .and_then(|_| {
                        if dest.exists() {
                            let _ = std::fs::remove_file(&dest);
                        }
                        std::fs::rename(&temp, &dest).map_err(|error| CloudError::Message(format!("Could not save {raw_name}: {error}")))
                    });
                written?;
                if entry.modified > 0 {
                    if let Ok(file) = std::fs::File::options().write(true).open(&dest) {
                        let _ = file.set_modified(UNIX_EPOCH + Duration::from_secs(entry.modified));
                    }
                }
                state.files.insert(raw_name.to_string(), entry.sha1.clone());
                downloaded = 1;
            }
            CloudFileAction::DeleteRemote => {
                if collected.remote.contains_key(raw_name) {
                    let batch = begin_batch(session, app_id.0, &[], &[raw_name.to_string()]).await?;
                    let removed = delete_remote(session, app_id.0, raw_name, Some(batch)).await;
                    let ok = removed.is_ok();
                    let completed = complete_batch(session, app_id.0, batch, ok).await;
                    removed?;
                    completed?;
                    deleted = 1;
                }
                state.files.remove(raw_name);
            }
        }
        Ok(())
    }
    .await;

    state.last_sync = timestamp_secs();
    let _ = save_state(steam_id, app_id.0, &state);

    // Refresh both sides so the result is real.
    let mut after = collected;
    after.base = state.files;
    after.last_sync = state.last_sync;
    after.local = scan_local(&after.targets);
    if let Ok(remote) = list_remote(session, app_id.0).await {
        after.remote = remote;
    }
    let remaining = plan(&after.local, &after.remote, &after.base);
    match result {
        Ok(()) => CloudOutcome {
            snapshot: snapshot_from(
                &after,
                app_id,
                app_name,
                CloudPhase::Done {
                    uploaded,
                    downloaded,
                    deleted,
                },
                &remaining,
            ),
            dead: false,
        },
        Err(error) => {
            let dead = error.is_dead();
            CloudOutcome {
                snapshot: snapshot_from(&after, app_id, app_name, CloudPhase::Failed(error.friendly()), &remaining),
                dead,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local_entry(name: &str, sha: &str, modified: u64) -> LocalEntry {
        LocalEntry {
            path: PathBuf::from(format!("/tmp/{name}")),
            size: 10,
            modified,
            sha1: sha.to_string(),
        }
    }

    fn remote_entry(name: &str, sha: &str, modified: u64) -> RemoteEntry {
        RemoteEntry {
            name: name.to_string(),
            size: 10,
            modified,
            sha1: sha.to_string(),
        }
    }

    #[test]
    fn parses_cloud_section() {
        let (_, vdf) = steam_vdf::parse(
            r#"
            "appinfo" {
                "cloud" {
                    "enabled" "1"
                    "savefiles" {
                        "0" { "root" "WinAppDataLocal" "path" "Helltaker" "pattern" "*.sav" "recursive" "1" }
                        "1" { "root" "WinDocuments" "path" "My Game" "pattern" "*.dat,*.bak" }
                    }
                }
            }
            "#,
        )
        .unwrap();
        let config = parse_cloud_vdf(&vdf);
        assert!(config.enabled);
        assert_eq!(config.savefiles.len(), 2);
        assert_eq!(config.savefiles[0].root, "WinAppDataLocal");
        assert!(config.savefiles[0].recursive);
        assert_eq!(config.savefiles[1].pattern, "*.dat,*.bak");
        assert!(!config.savefiles[1].recursive);
    }

    #[test]
    fn parses_ufs_section_and_cloud_names() {
        let (_, vdf) = steam_vdf::parse(
            r#"
            "appinfo" {
                "ufs" {
                    "quota" "1000000"
                    "savefiles" {
                        "0" { "root" "gameinstall" "path" "Saves" "pattern" "*.celeste" }
                        "1" { "root" "WinAppDataLocal" "path" "Game/{64BitSteamID}" "pattern" "*.sav" "recursive" "1" }
                        "2" { "root" "MacAppSupport" "path" "Game" "pattern" "*" "platforms" { "1" "MacOS" } }
                    }
                }
            }
            "#,
        )
        .unwrap();
        let config = parse_cloud_vdf(&vdf);
        assert!(config.enabled);
        assert_eq!(config.savefiles.len(), 2, "the MacOS-only rule is skipped");
        let steam_id = 76_561_197_960_265_728;
        let targets = resolve_targets(&config, Some(Path::new("/games/Celeste")), steam_id);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].cloud_prefix, "%GameInstall%Saves/");
        assert_eq!(targets[1].cloud_prefix, "%WinAppDataLocal%Game/76561197960265728/");
        assert_eq!(
            local_path_for(&targets, "%GameInstall%Saves/0.celeste"),
            Some(PathBuf::from("/games/Celeste/Saves/0.celeste"))
        );
        assert_eq!(local_path_for(&targets, "%GameInstall%Other/0.celeste"), None);
        assert_eq!(display_cloud_name("%GameInstall%Saves/0.celeste"), "Saves/0.celeste");
    }

    #[test]
    fn ufs_with_quota_only_is_cloud_api_game() {
        let (_, vdf) = steam_vdf::parse(
            r#"
            "appinfo" {
                "ufs" {
                    "quota" "10485760"
                    "maxnumfiles" "100"
                }
            }
            "#,
        )
        .unwrap();
        let config = parse_cloud_vdf(&vdf);
        assert!(config.configured);
        assert!(config.enabled);
        assert!(config.savefiles.is_empty());
        let (_, none) = steam_vdf::parse(r#""appinfo" { "common" { "name" "No Cloud" } }"#).unwrap();
        let config = parse_cloud_vdf(&none);
        assert!(!config.configured);
        assert!(!config.enabled);
    }

    #[test]
    fn wildcards_match_names() {
        assert!(wildcard_match("*.sav", "save.sav"));
        assert!(wildcard_match("save*", "savegame"));
        assert!(wildcard_match("user?.dat", "user1.dat"));
        assert!(!wildcard_match("*.sav", "save.txt"));
        assert!(matches_patterns(&["*.sav".into()], "sub/save.sav", "save.sav"));
    }

    #[test]
    fn plan_new_files_and_unchanged() {
        let mut local = BTreeMap::new();
        let mut remote = BTreeMap::new();
        local.insert("new.sav".into(), local_entry("new.sav", "aaa", 100));
        remote.insert("cloud.sav".into(), remote_entry("cloud.sav", "bbb", 100));
        remote.insert("same.sav".into(), remote_entry("same.sav", "ccc", 100));
        local.insert("same.sav".into(), local_entry("same.sav", "ccc", 100));
        let actions = plan(&local, &remote, &BTreeMap::new());
        assert_eq!(
            actions,
            vec![FileAction::Download("cloud.sav".into()), FileAction::Upload("new.sav".into())]
        );
    }

    #[test]
    fn plan_uses_last_synced_state() {
        let mut local = BTreeMap::new();
        let mut remote = BTreeMap::new();
        let mut base = BTreeMap::new();
        // Local changed, cloud unchanged -> upload.
        local.insert("a.sav".into(), local_entry("a.sav", "L2", 200));
        remote.insert("a.sav".into(), remote_entry("a.sav", "A1", 100));
        base.insert("a.sav".to_string(), "A1".to_string());
        // Cloud changed, local unchanged -> download.
        local.insert("b.sav".into(), local_entry("b.sav", "B1", 100));
        remote.insert("b.sav".into(), remote_entry("b.sav", "B2", 200));
        base.insert("b.sav".to_string(), "B1".to_string());
        // Local deleted, cloud unchanged -> delete cloud.
        remote.insert("c.sav".into(), remote_entry("c.sav", "C1", 100));
        base.insert("c.sav".to_string(), "C1".to_string());
        let actions = plan(&local, &remote, &base);
        assert_eq!(
            actions,
            vec![
                FileAction::Upload("a.sav".into()),
                FileAction::Download("b.sav".into()),
                FileAction::DeleteRemote("c.sav".into()),
            ]
        );
    }

    #[test]
    fn plan_marks_conflicts_and_resolves_them() {
        let mut local = BTreeMap::new();
        let mut remote = BTreeMap::new();
        let mut base = BTreeMap::new();
        local.insert("a.sav".into(), local_entry("a.sav", "L", 300));
        remote.insert("a.sav".into(), remote_entry("a.sav", "R", 200));
        base.insert("a.sav".to_string(), "O".to_string());
        let actions = plan(&local, &remote, &base);
        assert_eq!(actions, vec![FileAction::Conflict("a.sav".into())]);
        assert_eq!(
            resolve(actions.clone(), &local, &remote, ConflictChoice::KeepNewest),
            vec![ResolvedAction::Upload("a.sav".into())]
        );
        assert_eq!(
            resolve(actions.clone(), &local, &remote, ConflictChoice::KeepRemote),
            vec![ResolvedAction::Download("a.sav".into())]
        );
        assert_eq!(
            resolve(actions, &local, &remote, ConflictChoice::KeepLocal),
            vec![ResolvedAction::Upload("a.sav".into())]
        );
    }

    #[test]
    fn conflict_with_deleted_side_keeps_existing_file_by_default() {
        // Local deleted, cloud changed -> conflict. KeepNewest keeps the cloud
        // copy because the local one is gone.
        let mut local = BTreeMap::new();
        local.insert("other.sav".into(), local_entry("other.sav", "X", 1));
        let mut remote = BTreeMap::new();
        remote.insert("a.sav".into(), remote_entry("a.sav", "R2", 200));
        let mut base = BTreeMap::new();
        base.insert("a.sav".to_string(), "R1".to_string());
        let actions = plan(&local, &remote, &base);
        // `a.sav` conflicts (local gone, cloud changed); `other.sav` is a new
        // local file and goes up on sync.
        assert_eq!(
            actions,
            vec![
                FileAction::Conflict("a.sav".into()),
                FileAction::Upload("other.sav".into())
            ]
        );
        assert_eq!(
            resolve(actions, &local, &remote, ConflictChoice::KeepNewest),
            vec![
                ResolvedAction::Download("a.sav".into()),
                ResolvedAction::Upload("other.sav".into())
            ]
        );
    }
}
