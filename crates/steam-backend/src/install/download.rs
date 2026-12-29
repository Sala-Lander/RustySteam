use super::*;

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

pub async fn download_inner(
    plan: PreparedInstall,
    progress: mpsc::UnboundedSender<DownloadProgress>,
    speed_limit: std::sync::Arc<AtomicU64>,
) -> Result<u64, String> {
    let content = ContentClient::new();
    let trace = plan.trace_id.as_str();
    tracing::info!(trace, app_id = plan.app_id, depots = plan.depots.len(), bytes = plan.total_bytes, "download starts");
    std::fs::create_dir_all(&plan.install_dir).map_err(|error| format!("Could not create the game folder: {error}"))?;

    steam_install::recover_update_transaction(&plan.install_dir);
    let state_path = plan.install_dir.join(".rustysteam-state.json");
    let mut state = InstallState::load(&state_path).unwrap_or_default();
    let fetched = AtomicU64::new(0);

    let mut transaction = if plan.is_update {
        Some(UpdateTransaction::new(&plan.install_dir))
    } else {
        None
    };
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
        let request = InstallRequest {
            depot_id: depot.depot_id,
            app_id: plan.app_id,
            manifest: &depot.manifest,
            old_manifest: depot.old_manifest.as_ref(),
            install_dir: &plan.install_dir,
        };
        if let Some(tx) = transaction.as_mut() {
            install_depot_staged(&source, request, &mut state, tx, |_filename| {})
                .await
                .map_err(|error| format!("Download failed: {error}"))?;
        } else {
            install_depot(&source, request, &mut state, |_filename| {})
                .await
                .map_err(|error| format!("Download failed: {error}"))?;
            state
                .save(&state_path)
                .map_err(|error| format!("Could not save the install state: {error}"))?;
        }
        tracing::info!(trace, depot_id = depot.depot_id, "depot written");
    }
    if let Some(mut tx) = transaction {
        tx.commit()
            .map_err(|error| format!("Could not finish the update: {error}"))?;
        state
            .save(&state_path)
            .map_err(|error| format!("Could not save the install state: {error}"))?;
    }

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
    let _ = progress.send(DownloadProgress {
        app_id: plan.app_id,
        bytes: plan.total_bytes,
        total: plan.total_bytes,
    });
    Ok(plan.total_bytes)
}

pub struct ThrottledSource<'a> {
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

            let delay = Duration::from_secs_f64(bytes.len() as f64 / limit as f64);
            tokio::time::sleep(delay).await;
        }
        Ok(bytes)
    }
}
