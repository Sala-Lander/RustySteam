//! PICS app info: `CMsgClientPICSProductInfoRequest`/`Response`
//! (EMsg 8903/8904, over `LoggedOnSession::call_message_multi`).
//!
//! `app_info.buffer` is **text VDF** (classic quoted-string KeyValues),
//! *not* binary - confirmed by reading SteamKit2's `SteamApps/Callbacks.cs`
//! (`TryReadTextBuffer` calls `KeyValue.ReadAsText`). `package_info.buffer`
//! *is* a binary-prefixed KeyValue format, but packages aren't needed for
//! the core download pipeline and aren't handled here.
//!
//! Two things that earlier research got wrong/incomplete, corrected here
//! after reading SteamKit2's `SteamApps.cs`/`Callbacks.cs` and
//! DepotDownloader's `Steam3Session.cs` directly:
//!
//! 1. `response_pending` is **not** "this app's data is on HTTP instead" -
//!    it means "there is at least one more `CMsgClientPICSProductInfoResponse`
//!    coming for this same job id". SteamKit's `PICSGetProductInfo` wraps
//!    the call in an `AsyncJobMultiple` that keeps receiving responses for
//!    the job until one arrives with `response_pending == false`, merging
//!    `apps`/`unknown_appids` across all of them (even DepotDownloader,
//!    which only ever requests a single app at a time, goes through this
//!    same multi-response collection - see `Steam3Session.RequestAppInfo`).
//!    A request for one app can still legitimately span more than one
//!    response. [`get_app_info`] now drains the job the same way via
//!    [`steam_session::LoggedOnSession::call_message_multi`].
//! 2. The *actual* HTTP fallback (`http_host`/`http_min_size`, this
//!    module's [`PicsError::ResponsePending`] previously bailed on it) only
//!    ever applies to a **metadata-only** request (`meta_data_only = true`
//!    on the request): in that mode the server may omit `buffer` for large
//!    apps and expect the client to separately `GET
//!    http://{http_host}/appinfo/{appid}/sha/{sha_hex}.txt.gz` and gunzip
//!    it - confirmed in `Callbacks.cs`'s `PICSProductInfo` constructor
//!    (`UseHttp`/`HttpUri`). DepotDownloader itself never uses
//!    `meta_data_only` at all (it always wants the full buffer inline), so
//!    this path has no reference client to cross-check against beyond that
//!    constructor - it's implemented here as an optional mode
//!    ([`get_app_info`]'s `meta_data_only` parameter) for completeness,
//!    not because the core download pipeline needs it.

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

/// One app's parsed PICS info.
pub struct AppInfo {
    pub app_id: u32,
    pub change_number: u32,
    /// The parsed `app_info.buffer`. The root key is conventionally the
    /// app id as a string, or `"appinfo"`, depending on which Steam
    /// component last wrote it - callers should navigate from this value
    /// directly (e.g. via [`Vdf::path`]) rather than assuming the root key.
    pub vdf: Vdf,
}

/// Fetch and parse one app's PICS product info.
///
/// `access_token` is the app-specific PICS access token, when the app
/// requires one (obtained elsewhere, e.g. from a licenses/package info
/// flow not yet implemented) - pass `None` for apps that don't need one.
///
/// `meta_data_only` requests Steam's lighter-weight metadata-only mode; for
/// apps whose info is large, this can come back with the buffer omitted
/// and must instead be fetched over plain HTTP (handled transparently
/// here) - see the module docs. Passing `false` matches this function's
/// previous behavior (always get the full buffer inline over CM) and is
/// the right choice unless you specifically want the HTTP-offload path.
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

    // Merge across every response in the job (see module docs): later
    // responses win if an appid were ever repeated, and any response
    // marking it unknown is authoritative.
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
        // No inline buffer - per Callbacks.cs's PICSProductInfo.UseHttp,
        // that's only expected (and only recoverable) in metadata-only mode,
        // with a nonzero http_min_size, a real sha, and the app's own
        // reported size meeting that threshold.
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

    // app-info buffers are occasionally NUL-terminated; trim that before
    // treating it as text.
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

/// Convenience lookup: the `public`-branch manifest gid for one depot, from
/// an already-fetched [`AppInfo`] - i.e.
/// `depots.<depot_id>.manifests.public.gid`.
///
/// Returns `None` if the app has no such depot, or the depot has no public
/// manifest (common for depots that are Windows/Mac/Linux-exclusive and
/// gated behind a `[$OS]` conditional on a different key, or DLC-only
/// depots with no manifests at all).
pub fn public_manifest_gid(app_info: &AppInfo, depot_id: u32) -> Option<u64> {
    app_info
        .vdf
        .path(&format!("depots.{depot_id}.manifests.public.gid"))
        .and_then(Vdf::as_str)
        .and_then(|s| s.parse().ok())
}
