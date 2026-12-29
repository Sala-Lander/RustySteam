use super::*;

#[derive(Debug)]
pub enum CloudError {

    Session(SessionError),

    Http(String),

    Pics(PicsError),

    Message(String),
}

impl CloudError {

    pub fn is_dead(&self) -> bool {
        matches!(self, CloudError::Session(error) if session_dead(error))
    }

    pub fn friendly(&self) -> String {
        match self {
            CloudError::Session(error) => format!("Steam Cloud did not answer: {error}"),
            CloudError::Http(message) => format!("Could not transfer the save file: {message}"),
            CloudError::Pics(PicsError::Session(_)) => "Steam did not answer while reading the game info.".to_string(),
            CloudError::Pics(_) => "Could not read the game info from Steam.".to_string(),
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveFileRule {

    pub root: String,

    pub path: String,

    pub pattern: String,

    pub recursive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CloudConfig {

    pub configured: bool,
    pub enabled: bool,
    pub savefiles: Vec<SaveFileRule>,
}

pub fn parse_cloud_config(info: &AppInfo) -> CloudConfig {
    parse_cloud_vdf(&info.vdf)
}

pub fn parse_cloud_vdf(vdf: &Vdf) -> CloudConfig {

    let Some(section) = vdf.get("ufs").or_else(|| vdf.get("cloud")) else {
        return CloudConfig::default();
    };
    let enabled_value = section.get("enabled").and_then(Vdf::as_str).unwrap_or("");
    let flag = !matches!(enabled_value.trim(), "0" | "false" | "");
    let mut savefiles = Vec::new();
    if let Some(list) = section.get("savefiles").and_then(Vdf::as_obj) {
        for (_key, entry) in list {

            if !rule_for_windows(entry) {
                continue;
            }
            let Some(rule) = parse_rule(entry) else {
                continue;
            };
            savefiles.push(rule);
        }
    }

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

pub fn rule_for_windows(entry: &Vdf) -> bool {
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

pub fn canonical_root(root: &str) -> String {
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

pub fn expand_tokens(text: &str, steam_id: u64) -> String {
    text.replace("{64BitSteamID}", &steam_id.to_string())
        .replace("{64bitsteamid}", &steam_id.to_string())
}

pub fn parse_rule(entry: &Vdf) -> Option<SaveFileRule> {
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

#[derive(Debug, Clone)]
pub struct CloudTarget {
    pub base_dir: PathBuf,
    pub patterns: Vec<String>,
    pub recursive: bool,

    pub cloud_prefix: String,
}

#[derive(Debug, Clone)]
pub struct LocalEntry {
    pub path: PathBuf,
    pub size: u64,
    pub modified: u64,
    pub sha1: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RemoteEntry {
    pub name: String,
    pub size: u64,
    pub modified: u64,
    pub sha1: String,
}

pub fn root_dir(root: &str) -> Option<PathBuf> {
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
        "winprogramdata" => env_dir("PROGRAMDATA"),
        "winpublic" => env_dir("PUBLIC"),
        "winuserprofile" => home(),
        _ => None,
    }
}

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

pub fn is_dir(path: &Path) -> bool {
    std::fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false)
}

pub fn wildcard_match(pattern: &str, text: &str) -> bool {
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

pub fn matches_patterns(patterns: &[String], relative: &str, file_name: &str) -> bool {
    let rel = relative.to_lowercase();
    let name = file_name.to_lowercase();
    patterns.iter().any(|pattern| {
        let pat = pattern.replace('\\', "/").to_lowercase();
        wildcard_match(&pat, &rel) || wildcard_match(&pat, &name)
    })
}

pub fn sha1_hex(bytes: &[u8]) -> String {
    hex::encode(Sha1::digest(bytes))
}

pub fn modified_secs(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn timestamp_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub const MAX_SCAN_DEPTH: usize = 32;

#[derive(Debug, Clone, Default)]
pub struct LocalScan {
    pub files: BTreeMap<String, LocalEntry>,

    pub complete: bool,
}

pub fn scan_local_detailed(targets: &[CloudTarget]) -> LocalScan {
    let mut found = BTreeMap::new();
    let mut complete = true;
    for target in targets {
        if !is_dir(&target.base_dir) {
            continue;
        }
        let mut dirs: Vec<(PathBuf, usize)> = vec![(target.base_dir.clone(), 0)];
        while let Some((dir, depth)) = dirs.pop() {
            let entries = match std::fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(_) => {
                    complete = false;
                    continue;
                }
            };
            for entry in entries {
                let Ok(entry) = entry else {
                    complete = false;
                    continue;
                };
                let path = entry.path();
                let Ok(file_type) = entry.file_type() else {
                    complete = false;
                    continue;
                };
                if file_type.is_dir() {
                    if target.recursive {
                        if depth >= MAX_SCAN_DEPTH {
                            complete = false;
                        } else {
                            dirs.push((path, depth + 1));
                        }
                    }
                    continue;
                }
                if !file_type.is_file() {
                    continue;
                }
                let Ok(relative) = path.strip_prefix(&target.base_dir) else {
                    complete = false;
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
                    complete = false;
                    continue;
                };
                let Ok(bytes) = std::fs::read(&path) else {
                    complete = false;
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
    LocalScan { files: found, complete }
}

pub fn userdata_targets(install_dir: Option<&Path>, steam_id: u64, app_id: u32) -> Vec<CloudTarget> {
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

pub fn local_path_for(targets: &[CloudTarget], name: &str) -> Option<PathBuf> {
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

pub fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        Some(&text[prefix.len()..])
    } else {
        None
    }
}

pub fn join_under(base: &Path, relative: &str) -> Option<PathBuf> {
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
