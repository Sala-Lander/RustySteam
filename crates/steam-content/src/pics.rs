use steam_cm::emsg::{
    K_EMSG_CLIENT_PICS_PRODUCT_INFO_REQUEST, K_EMSG_CLIENT_PICS_PRODUCT_INFO_RESPONSE,
};
use steam_protos::{
    c_msg_client_pics_product_info_request as req, CMsgClientPicsProductInfoRequest,
    CMsgClientPicsProductInfoResponse,
};
use steam_session::{LoggedOnSession, SessionError};
use steam_vdf::Vdf;
use thiserror::Error;
use std::io::Read;

#[derive(Debug, Error)]
pub enum PicsError {
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("app {app_id} was not in any response and not in unknown_appids either - server sent neither")]
    NoAnswer { app_id: u32 },
    #[error("app {app_id} is unknown to Steam (PICS returned it in unknown_appids)")]
    UnknownApp { app_id: u32 },
    #[error("app {app_id}'s info requires a (currently unimplemented) access token - missing_token was set")]
    MissingAccessToken { app_id: u32 },
    #[error("app {app_id} had no buffer field and no usable HTTP fallback (http_host/http_min_size not offered, or app size below the threshold, or meta_data_only wasn't requested)")]
    MissingBuffer { app_id: u32 },
    #[error("HTTP fallback request for app {app_id}'s info failed: {source}")]
    Http {
        #[source]
        source: reqwest::Error,
        app_id: u32,
    },
    #[error("decompressing the gzipped HTTP fallback body for app {app_id} failed: {source}")]
    HttpGzip {
        #[source]
        source: std::io::Error,
        app_id: u32,
    },
    #[error("app {app_id}'s buffer was not valid UTF-8 text VDF: {source}")]
    InvalidUtf8 {
        #[source]
        source: std::str::Utf8Error,
        app_id: u32,
    },
    #[error("app {app_id}'s buffer failed to parse as text VDF: {source}")]
    Vdf {
        #[source]
        source: steam_vdf::VdfError,
        app_id: u32,
    },
}

pub struct AppInfo {
    pub app_id: u32,
    pub change_number: u32,

    pub vdf: Vdf,
}

pub async fn get_app_info(
    http: &reqwest::Client,
    session: &mut LoggedOnSession,
    app_id: u32,
    access_token: Option<u64>,
    meta_data_only: bool,
) -> Result<AppInfo, PicsError> {
    let request = CMsgClientPicsProductInfoRequest {
        apps: vec![req::AppInfo {
            appid: Some(app_id),
            access_token,
            ..Default::default()
        }],
        meta_data_only: Some(meta_data_only),
        ..Default::default()
    };
    let responses: Vec<CMsgClientPicsProductInfoResponse> = session
        .call_message_multi(
            K_EMSG_CLIENT_PICS_PRODUCT_INFO_REQUEST,
            K_EMSG_CLIENT_PICS_PRODUCT_INFO_RESPONSE,
            &request,
            |resp: &CMsgClientPicsProductInfoResponse| resp.response_pending.unwrap_or(false),
        )
        .await?;

    let mut found = None;
    let mut unknown = false;
    let mut http_host = None;
    let mut http_min_size = None;
    for response in &responses {
        if response.unknown_appids.contains(&app_id) {
            unknown = true;
        }
        if let Some(app) = response.apps.iter().find(|a| a.appid == Some(app_id)) {
            found = Some(app.clone());
        }
        if response.http_host.is_some() {
            http_host = response.http_host.clone();
        }
        if response.http_min_size.is_some() {
            http_min_size = response.http_min_size;
        }
    }

    if unknown {
        return Err(PicsError::UnknownApp { app_id });
    }
    let app = found.ok_or(PicsError::NoAnswer { app_id })?;

    if app.missing_token.unwrap_or(false) {
        return Err(PicsError::MissingAccessToken { app_id });
    }

    let text_bytes: Vec<u8> = if let Some(buffer) = app.buffer.filter(|b| !b.is_empty()) {
        buffer.to_vec()
    } else {

        let sha = app.sha.filter(|s| !s.is_empty());
        let use_http = meta_data_only
            && http_min_size.is_some_and(|min| min > 0)
            && sha.is_some()
            && http_host.is_some()
            && app.size.unwrap_or(0) >= http_min_size.unwrap_or(0);

        if !use_http {
            return Err(PicsError::MissingBuffer { app_id });
        }

        let (Some(sha), Some(host)) = (sha, http_host) else {
            return Err(PicsError::MissingBuffer { app_id });
        };
        let sha_hex = hex::encode(sha);
        let url = format!("http://{host}/appinfo/{app_id}/sha/{sha_hex}.txt.gz");
        let gz_bytes = http
            .get(&url)
            .send()
            .await
            .map_err(|source| PicsError::Http { source, app_id })?
            .error_for_status()
            .map_err(|source| PicsError::Http { source, app_id })?
            .bytes()
            .await
            .map_err(|source| PicsError::Http { source, app_id })?;

        let mut out = Vec::new();
        flate2::read::GzDecoder::new(&gz_bytes[..])
            .read_to_end(&mut out)
            .map_err(|source| PicsError::HttpGzip { source, app_id })?;
        out
    };

    let trimmed = match text_bytes.last() {
        Some(0) => &text_bytes[..text_bytes.len() - 1],
        _ => &text_bytes[..],
    };
    let text = std::str::from_utf8(trimmed)
        .map_err(|source| PicsError::InvalidUtf8 { source, app_id })?;
    let (_root_key, vdf) =
        steam_vdf::parse(text).map_err(|source| PicsError::Vdf { source, app_id })?;

    Ok(AppInfo {
        app_id,
        change_number: app.change_number.unwrap_or(0),
        vdf,
    })
}

pub fn public_manifest_gid(app_info: &AppInfo, depot_id: u32) -> Option<u64> {
    app_info
        .vdf
        .path(&format!("depots.{depot_id}.manifests.public.gid"))
        .and_then(Vdf::as_str)
        .and_then(|s| s.parse().ok())
}
