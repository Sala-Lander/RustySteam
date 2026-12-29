use super::*;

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

#[allow(dead_code)]
pub fn plan_for(
    local: &BTreeMap<String, LocalEntry>,
    remote: &BTreeMap<String, RemoteEntry>,
    base: &BTreeMap<String, String>,
    local_complete: bool,
) -> Vec<FileAction> {
    plan_for_both(local, remote, base, local_complete, true)
}

pub fn plan_for_both(
    local: &BTreeMap<String, LocalEntry>,
    remote: &BTreeMap<String, RemoteEntry>,
    base: &BTreeMap<String, String>,
    local_complete: bool,
    remote_complete: bool,
) -> Vec<FileAction> {
    let actions = plan(local, remote, base);
    if local_complete && remote_complete {
        actions
    } else {
        actions
            .into_iter()
            .filter(|action| !matches!(action, FileAction::DeleteRemote(_) | FileAction::DeleteLocal(_)))
            .collect()
    }
}

#[allow(dead_code)]
pub fn resolve_for(
    local: &BTreeMap<String, LocalEntry>,
    remote: &BTreeMap<String, RemoteEntry>,
    base: &BTreeMap<String, String>,
    choice: ConflictChoice,
    local_complete: bool,
) -> Vec<ResolvedAction> {
    resolve_for_both(local, remote, base, choice, local_complete, true)
}

pub fn resolve_for_both(
    local: &BTreeMap<String, LocalEntry>,
    remote: &BTreeMap<String, RemoteEntry>,
    base: &BTreeMap<String, String>,
    choice: ConflictChoice,
    local_complete: bool,
    remote_complete: bool,
) -> Vec<ResolvedAction> {
    let actions = plan_for_both(local, remote, base, local_complete, remote_complete);
    let mut resolved = resolve(actions, local, remote, choice);
    if !local_complete || !remote_complete {
        resolved.retain(|action| {
            !matches!(action, ResolvedAction::DeleteRemote(_) | ResolvedAction::DeleteLocal(_))
        });
    }
    resolved
}

pub fn display_cloud_name(name: &str) -> String {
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

pub fn state_of(action: Option<&FileAction>) -> CloudFileState {
    match action {
        Some(FileAction::Upload(_)) => CloudFileState::Upload,
        Some(FileAction::Download(_)) => CloudFileState::Download,
        Some(FileAction::DeleteRemote(_)) => CloudFileState::DeleteRemote,
        Some(FileAction::DeleteLocal(_)) => CloudFileState::DeleteLocal,
        Some(FileAction::Conflict(_)) => CloudFileState::Conflict,
        None => CloudFileState::Synced,
    }
}

pub fn build_files(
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

#[cfg(test)]
mod tests {
    use super::*;

    fn local_entry(name: &str, sha: &str) -> LocalEntry {
        LocalEntry {
            path: std::path::PathBuf::from(format!("/tmp/{name}")),
            size: 10,
            modified: 100,
            sha1: sha.to_string(),
        }
    }

    fn remote_entry(name: &str, sha: &str) -> RemoteEntry {
        RemoteEntry {
            name: name.to_string(),
            size: 10,
            modified: 100,
            sha1: sha.to_string(),
        }
    }

    #[test]
    fn incomplete_remote_list_never_plans_or_resolves_deletions() {
        let mut local = BTreeMap::new();
        let mut remote = BTreeMap::new();
        let mut base = BTreeMap::new();

        local.insert("local.sav".into(), local_entry("local.sav", "L1"));
        base.insert("local.sav".to_string(), "L1".to_string());

        remote.insert("cloud.sav".into(), remote_entry("cloud.sav", "C1"));
        base.insert("cloud.sav".to_string(), "C1".to_string());

        let actions = plan_for_both(&local, &remote, &base, true, false);
        assert!(actions.iter().all(|action| !matches!(
            action,
            FileAction::DeleteRemote(_) | FileAction::DeleteLocal(_)
        )));
        let resolved = resolve_for_both(&local, &remote, &base, ConflictChoice::KeepLocal, true, false);
        assert!(resolved.iter().all(|action| !matches!(
            action,
            ResolvedAction::DeleteRemote(_) | ResolvedAction::DeleteLocal(_)
        )));

        let actions = plan_for_both(&local, &remote, &base, true, true);
        assert!(actions.iter().any(|action| matches!(action, FileAction::DeleteRemote(_))));
        assert!(actions.iter().any(|action| matches!(action, FileAction::DeleteLocal(_))));
    }
}
