use super::*;

pub struct RemoteListing {
    pub files: BTreeMap<String, RemoteEntry>,
    pub complete: bool,
}

fn page_ends_listing(page_len: u32, start: u32, total: u32) -> bool {
    page_len == 0 || page_len < PAGE || (total > 0 && start >= total)
}

pub async fn list_remote(session: &mut LoggedOnSession, app_id: u32) -> Result<RemoteListing, CloudError> {
    let mut files = BTreeMap::new();
    let mut complete = false;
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
        if page_ends_listing(page_len, start, total) {
            complete = true;
            break;
        }
    }
    Ok(RemoteListing { files, complete })
}

pub fn build_url(host: &str, path: &str, use_https: bool) -> String {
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
            "{name} is encrypted by the official Steam client. RustySteam cannot read encrypted cloud saves. Turn off Steam Cloud encryption for this game in the official Steam client."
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
        return Err(CloudError::Message(format!(
            "Steam wants to encrypt {name}, which RustySteam does not support. Turn off Steam Cloud encryption for this game in the official Steam client, then try again."
        )));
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncState {
    #[serde(default)]
    pub last_sync: u64,
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

pub fn state_path(steam_id: u64, app_id: u32) -> PathBuf {
    paths::cloud_state_dir().join(format!("{steam_id}-{app_id}.json"))
}

pub fn load_state(steam_id: u64, app_id: u32) -> SyncState {
    let path = state_path(steam_id, app_id);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_state(steam_id: u64, app_id: u32, state: &SyncState) -> bool {
    let path = state_path(steam_id, app_id);
    serde_json::to_string_pretty(state)
        .ok()
        .map(|text| steam_install::atomic::write(&path, text.as_bytes()).is_ok())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listing_ends_only_on_a_short_page_or_the_reported_total() {

        assert!(!page_ends_listing(PAGE, PAGE, 0));
        assert!(!page_ends_listing(PAGE, PAGE, PAGE * 3));

        assert!(page_ends_listing(PAGE, PAGE * 3, PAGE * 3));

        assert!(page_ends_listing(PAGE - 1, PAGE, 0));
        assert!(page_ends_listing(0, PAGE, 0));
    }
}
