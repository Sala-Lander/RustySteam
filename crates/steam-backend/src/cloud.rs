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

const BATCH_OK: u32 = K_ERESULT_OK;

const MACHINE_NAME: &str = "RustySteam";

const PAGE: u32 = 1000;

mod model;
mod plan;
mod remote;
mod sync;

pub use model::*;
pub use plan::*;
pub use remote::*;
pub use sync::*;

use super::*;

impl Actor {
    pub(crate) fn loading_cloud_snapshot(&self, app_id: AppId) -> CloudSnapshot {
        CloudSnapshot {
            app_id,
            app_name: self.game_name(app_id),
            enabled: false,
            note: String::new(),
            folders: Vec::new(),
            files: Vec::new(),
            phase: CloudPhase::Loading,
            last_sync_unix: 0,
        }
    }

    pub(crate) async fn on_cloud_inspect(&mut self, app_id: AppId) {
        self.cloud_wanted = Some(app_id);
        let snapshot = self.loading_cloud_snapshot(app_id);
        self.cloud_snapshot = Some(snapshot.clone());
        self.emit(Event::Cloud(snapshot)).await;
        self.pending_cloud = Some(CloudJob::Inspect(app_id));
        self.start_cloud_job();
    }

    pub(crate) async fn on_cloud_sync(&mut self, app_id: AppId, conflicts: ConflictChoice) {
        self.cloud_wanted = Some(app_id);
        let mut snapshot = match self.cloud_snapshot.take() {
            Some(snapshot) if snapshot.app_id == app_id => snapshot,
            _ => self.loading_cloud_snapshot(app_id),
        };
        snapshot.phase = CloudPhase::Syncing;
        self.cloud_snapshot = Some(snapshot.clone());
        self.emit(Event::Cloud(snapshot)).await;
        self.pending_cloud = Some(CloudJob::Sync(app_id, conflicts));
        self.start_cloud_job();
    }

    pub(crate) async fn on_cloud_sync_file(&mut self, app_id: AppId, name: String, action: CloudFileAction) {
        self.cloud_wanted = Some(app_id);
        let mut snapshot = match self.cloud_snapshot.take() {
            Some(snapshot) if snapshot.app_id == app_id => snapshot,
            _ => self.loading_cloud_snapshot(app_id),
        };
        snapshot.phase = CloudPhase::Syncing;
        self.cloud_snapshot = Some(snapshot.clone());
        self.emit(Event::Cloud(snapshot)).await;
        self.pending_cloud = Some(CloudJob::File { app_id, name, action });
        self.start_cloud_job();
    }

    pub(crate) fn start_cloud_job(&mut self) {
        if self.cloud_task.is_some() || self.session_held() {
            return;
        }
        let Some(job) = self.pending_cloud.take().or_else(|| self.pending_auto_cloud.pop_front()) else {
            return;
        };
        let Some(session) = self.session.take() else {
            self.pending_cloud = Some(job);
            return;
        };
        let app_id = job.app_id();
        let name = self.game_name(app_id);
        let install_dir = self.installed_dir(app_id);
        let steam_id = self.account.as_ref().map(|account| account.steam_id).unwrap_or(0);
        self.cloud_task = Some(Box::pin(run_cloud_job(session, steam_id, app_id, name, install_dir, job)));
    }

    pub(crate) async fn on_cloud_end(&mut self, end: CloudEnd) {
        self.cloud_task = None;
        let friends_changed = self.apply_pushes(end.pushes);
        if end.dead || end.session.is_none() {
            self.session = None;
            self.on_dead_connection();
        } else if let Some(session) = end.session {
            self.session = Some(session);
        }
        if friends_changed {
            self.emit_friends().await;
        }
        let snapshot = end.outcome.snapshot;
        if self.cloud_wanted == Some(snapshot.app_id) {
            self.cloud_snapshot = Some(snapshot.clone());
            self.emit(Event::Cloud(snapshot)).await;
        }
        self.resume_pending().await;
    }

    pub(crate) fn queue_auto_cloud_sync(&mut self, id: AppId) {

        if self.account.is_some() {
            self.pending_auto_cloud.push_back(CloudJob::AutoSync(id));
        }
    }
}

pub(crate) type CloudFuture = Pin<Box<dyn Future<Output = CloudEnd> + Send>>;

pub(crate) enum CloudJob {
    Inspect(AppId),
    Sync(AppId, ConflictChoice),

    AutoSync(AppId),

    File { app_id: AppId, name: String, action: CloudFileAction },
}

impl CloudJob {
    pub(crate) fn app_id(&self) -> AppId {
        match self {
            CloudJob::Inspect(app_id) | CloudJob::Sync(app_id, _) | CloudJob::AutoSync(app_id) => *app_id,
            CloudJob::File { app_id, .. } => *app_id,
        }
    }
}

pub(crate) struct CloudEnd {
    session: Option<LoggedOnSession>,
    outcome: CloudOutcome,
    pushes: Vec<RawMessage>,
    dead: bool,
}

pub(crate) async fn run_cloud_job(
    mut session: LoggedOnSession,
    steam_id: u64,
    app_id: AppId,
    name: String,
    install_dir: Option<std::path::PathBuf>,
    job: CloudJob,
) -> CloudEnd {
    let http = crate::http_client();
    let outcome = match job {
        CloudJob::Inspect(_) => {
            cloud::inspect(&mut session, &http, steam_id, app_id, &name, install_dir.as_deref()).await
        }
        CloudJob::Sync(_, choice) => {
            cloud::sync(&mut session, &http, steam_id, app_id, &name, install_dir.as_deref(), choice).await
        }
        CloudJob::AutoSync(_) => {
            cloud::sync(&mut session, &http, steam_id, app_id, &name, install_dir.as_deref(), ConflictChoice::KeepNewest).await
        }
        CloudJob::File { name: file_name, action, .. } => {
            cloud::sync_file(&mut session, &http, steam_id, app_id, &name, install_dir.as_deref(), &file_name, action).await
        }
    };
    let dead = outcome.dead;
    let pushes = session.take_unsolicited();
    CloudEnd {
        session: if dead { None } else { Some(session) },
        outcome,
        pushes,
        dead,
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

        local.insert("a.sav".into(), local_entry("a.sav", "L2", 200));
        remote.insert("a.sav".into(), remote_entry("a.sav", "A1", 100));
        base.insert("a.sav".to_string(), "A1".to_string());

        local.insert("b.sav".into(), local_entry("b.sav", "B1", 100));
        remote.insert("b.sav".into(), remote_entry("b.sav", "B2", 200));
        base.insert("b.sav".to_string(), "B1".to_string());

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

        let mut local = BTreeMap::new();
        local.insert("other.sav".into(), local_entry("other.sav", "X", 1));
        let mut remote = BTreeMap::new();
        remote.insert("a.sav".into(), remote_entry("a.sav", "R2", 200));
        let mut base = BTreeMap::new();
        base.insert("a.sav".to_string(), "R1".to_string());
        let actions = plan(&local, &remote, &base);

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

    fn recursive_target(dir: &Path) -> CloudTarget {
        CloudTarget {
            base_dir: dir.to_path_buf(),
            patterns: vec!["*.sav".into()],
            recursive: true,
            cloud_prefix: "%Test%".into(),
        }
    }

    #[test]
    fn scan_visits_more_than_32_folders_across_branches() {
        let dir = tempfile::tempdir().unwrap();
        for index in 0..40 {
            let slot = dir.path().join(format!("slot{index:02}"));
            std::fs::create_dir_all(&slot).unwrap();
            std::fs::write(slot.join("save.sav"), b"data").unwrap();
        }
        let scan = scan_local_detailed(&[recursive_target(dir.path())]);
        assert!(scan.complete, "a wide tree must not hit the depth limit");
        assert_eq!(scan.files.len(), 40);
    }

    #[test]
    fn scan_marks_a_too_deep_branch_incomplete() {
        let dir = tempfile::tempdir().unwrap();
        let mut deep = dir.path().to_path_buf();
        for level in 0..=MAX_SCAN_DEPTH {
            deep = deep.join(format!("d{level}"));
        }
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("deep.sav"), b"data").unwrap();
        let scan = scan_local_detailed(&[recursive_target(dir.path())]);
        assert!(!scan.complete);
        assert!(scan.files.is_empty());
    }

    #[test]
    fn incomplete_scan_never_plans_or_resolves_deletions() {
        let mut local = BTreeMap::new();
        let mut remote = BTreeMap::new();
        let mut base = BTreeMap::new();

        local.insert("local.sav".into(), local_entry("local.sav", "L1", 100));
        base.insert("local.sav".to_string(), "L1".to_string());

        remote.insert("cloud.sav".into(), remote_entry("cloud.sav", "C1", 100));
        base.insert("cloud.sav".to_string(), "C1".to_string());

        remote.insert("conflict.sav".into(), remote_entry("conflict.sav", "R2", 200));
        base.insert("conflict.sav".to_string(), "R1".to_string());

        let actions = plan_for(&local, &remote, &base, false);
        assert!(actions.iter().all(|action| !matches!(
            action,
            FileAction::DeleteRemote(_) | FileAction::DeleteLocal(_)
        )));
        let resolved = resolve_for(&local, &remote, &base, ConflictChoice::KeepLocal, false);
        assert!(resolved.iter().all(|action| !matches!(
            action,
            ResolvedAction::DeleteRemote(_) | ResolvedAction::DeleteLocal(_)
        )));

        let actions = plan_for(&local, &remote, &base, true);
        assert!(actions.iter().any(|action| matches!(action, FileAction::DeleteRemote(_))));
        assert!(actions.iter().any(|action| matches!(action, FileAction::DeleteLocal(_))));
        let resolved = resolve_for(&local, &remote, &base, ConflictChoice::KeepLocal, true);
        assert!(resolved.iter().any(|action| matches!(action, ResolvedAction::DeleteRemote(_))));
    }
}
