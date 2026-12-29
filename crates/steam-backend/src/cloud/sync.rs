use super::*;

pub struct Collected {
    enabled: bool,
    note: String,
    folders: Vec<String>,
    targets: Vec<CloudTarget>,
    local: BTreeMap<String, LocalEntry>,

    local_complete: bool,
    remote: BTreeMap<String, RemoteEntry>,

    remote_complete: bool,
    base: BTreeMap<String, String>,
    last_sync: u64,
}

pub const INCOMPLETE_SCAN_NOTE: &str =
    "Some save files could not be fully scanned; deletions are skipped for safety.";

pub fn apply_local_scan(collected: &mut Collected, scan: LocalScan) {
    collected.local = scan.files;
    collected.local_complete = scan.complete;
    if !scan.complete {
        collected.note = INCOMPLETE_SCAN_NOTE.to_string();
    } else if collected.note == INCOMPLETE_SCAN_NOTE {
        collected.note.clear();
    }
}

pub async fn collect(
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
        local_complete: true,
        remote: BTreeMap::new(),
        remote_complete: true,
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

        userdata_targets(install_dir, steam_id, app_id.0)
    } else {

        let candidate = userdata_targets(install_dir, steam_id, app_id.0);
        let listing = list_remote(session, app_id.0).await?;
        if listing.files.is_empty() && scan_local_detailed(&candidate).files.is_empty() {
            collected.note = "This game does not use Steam Cloud.".to_string();
            return Ok(collected);
        }
        prefetched_remote = Some(listing);
        candidate
    };
    if targets.is_empty() {

        collected.note = if install_dir.is_none() {
            "This game is not installed on this PC. Steam Cloud files are shown; install the game to sync them."
                .to_string()
        } else {
            "RustySteam does not know where this game keeps its save files on this PC.".to_string()
        };
        let listing = match prefetched_remote {
            Some(listing) => listing,
            None => list_remote(session, app_id.0).await?,
        };
        collected.remote_complete = listing.complete;
        collected.remote = listing.files;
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
    let local_scan = scan_local_detailed(&targets);
    apply_local_scan(&mut collected, local_scan);
    let listing = match prefetched_remote {
        Some(listing) => listing,
        None => list_remote(session, app_id.0).await?,
    };
    collected.remote_complete = listing.complete;
    collected.remote = listing.files;
    if !listing.complete {
        collected.note = INCOMPLETE_SCAN_NOTE.to_string();
    }
    let state = load_state(steam_id, app_id.0);
    collected.base = state.files;
    collected.last_sync = state.last_sync;
    collected.targets = targets;
    collected.enabled = true;
    Ok(collected)
}

pub fn snapshot_from(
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

pub struct CloudOutcome {
    pub snapshot: CloudSnapshot,
    pub dead: bool,
}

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
            let actions = plan_for_both(
                &collected.local,
                &collected.remote,
                &collected.base,
                collected.local_complete,
                collected.remote_complete,
            );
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

pub fn failed_snapshot(app_id: AppId, app_name: &str, error: &CloudError) -> CloudSnapshot {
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
        let actions = plan_for_both(
            &collected.local,
            &collected.remote,
            &collected.base,
            collected.local_complete,
            collected.remote_complete,
        );
        return CloudOutcome {
            snapshot: snapshot_from(&collected, app_id, app_name, CloudPhase::Ready, &actions),
            dead: false,
        };
    }
    let resolved = resolve_for_both(
        &collected.local,
        &collected.remote,
        &collected.base,
        choice,
        collected.local_complete,
        collected.remote_complete,
    );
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
                            let written = steam_install::atomic::write(&dest, &bytes)
                                .map_err(|error| error.to_string());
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

        let dead = error.is_dead();
        let mut after = collected;
        after.base = state.files;
        after.last_sync = state.last_sync;
        let scan = scan_local_detailed(&after.targets);
        apply_local_scan(&mut after, scan);
        let actions = plan_for_both(
            &after.local,
            &after.remote,
            &after.base,
            after.local_complete,
            after.remote_complete,
        );
        let mut snapshot = snapshot_from(&after, app_id, app_name, CloudPhase::Failed(error.friendly()), &actions);
        snapshot.last_sync_unix = state.last_sync;
        return CloudOutcome { snapshot, dead };
    }

    let mut after = collected;
    after.base = state.files;
    after.last_sync = state.last_sync;
    let scan = scan_local_detailed(&after.targets);
    apply_local_scan(&mut after, scan);
    let mut dead = false;
    match list_remote(session, app_id.0).await {
        Ok(listing) => {
            after.remote_complete = listing.complete;
            after.remote = listing.files;
        }
        Err(error) => {
            dead = error.is_dead();
            after.remote_complete = false;
        }
    }
    if !after.remote_complete {
        after.note = INCOMPLETE_SCAN_NOTE.to_string();
    }
    let remaining = plan_for_both(
        &after.local,
        &after.remote,
        &after.base,
        after.local_complete,
        after.remote_complete,
    );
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
        dead,
    }
}

#[allow(clippy::too_many_arguments)]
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
        let actions = plan_for_both(
            &collected.local,
            &collected.remote,
            &collected.base,
            collected.local_complete,
            collected.remote_complete,
        );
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
                steam_install::atomic::write(&dest, &bytes)
                    .map_err(|error| CloudError::Message(format!("Could not save {raw_name}: {error}")))?;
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
                    state.files.remove(raw_name);
                    deleted = 1;
                }
            }
        }
        Ok(())
    }
    .await;

    state.last_sync = timestamp_secs();
    let _ = save_state(steam_id, app_id.0, &state);

    let mut after = collected;
    after.base = state.files;
    after.last_sync = state.last_sync;
    let scan = scan_local_detailed(&after.targets);
    apply_local_scan(&mut after, scan);
    let mut dead = false;
    match list_remote(session, app_id.0).await {
        Ok(listing) => {
            after.remote_complete = listing.complete;
            after.remote = listing.files;
        }
        Err(error) => {
            dead = error.is_dead();
            after.remote_complete = false;
        }
    }
    if !after.remote_complete {
        after.note = INCOMPLETE_SCAN_NOTE.to_string();
    }
    let remaining = plan_for_both(
        &after.local,
        &after.remote,
        &after.base,
        after.local_complete,
        after.remote_complete,
    );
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
            dead,
        },
        Err(error) => {
            let dead = dead || error.is_dead();
            CloudOutcome {
                snapshot: snapshot_from(&after, app_id, app_name, CloudPhase::Failed(error.friendly()), &remaining),
                dead,
            }
        }
    }
}
