//! PICS app info: `CMsgClientPICSProductInfoRequest`/`Response`
//! (EMsg 8903/8904, `LoggedOnSession::call_message` - a plain job-correlated
//! pair, not a service method).
//!
//! `app_info.buffer` is **text VDF** (classic quoted-string KeyValues),
//! *not* binary - confirmed by reading SteamKit2's `SteamApps/Callbacks.cs`
//! (`TryReadTextBuffer` calls `KeyValue.ReadAsText`). `package_info.buffer`
//! *is* a binary-prefixed KeyValue format, but packages aren't needed for
//! the core download pipeline and aren't handled here.
//!
//! Out of scope (deliberately, per the phase-4 plan): the HTTP-fallback
//! path for oversized responses (`response_pending` / `http_min_size` /
//! `http_host`) - see [`PicsError::ResponsePending`].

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

#[derive(Debug, Error)]
pub enum PicsError {
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("app {app_id} was not in the response and not in unknown_appids either - server sent neither")]
    NoAnswer { app_id: u32 },
    #[error("app {app_id} is unknown to Steam (PICS returned it in unknown_appids)")]
    UnknownApp { app_id: u32 },
    #[error("app {app_id}'s info requires a (currently unimplemented) access token - missing_token was set")]
    MissingAccessToken { app_id: u32 },
    #[error(
        "response for app {app_id} was too large and deferred to the HTTP fallback \
         (http_host {http_host:?}) - that path isn't implemented, only the inline CM response is"
    )]
    ResponsePending {
        app_id: u32,
        http_host: Option<String>,
    },
    #[error("app {app_id} had no buffer field in the response")]
    MissingBuffer { app_id: u32 },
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
pub async fn get_app_info(
    session: &mut LoggedOnSession,
    app_id: u32,
    access_token: Option<u64>,
) -> Result<AppInfo, PicsError> {
    let request = CMsgClientPicsProductInfoRequest {
        apps: vec![req::AppInfo {
            appid: Some(app_id),
            access_token,
            ..Default::default()
        }],
        ..Default::default()
    };
    let response: CMsgClientPicsProductInfoResponse = session
        .call_message(
            K_EMSG_CLIENT_PICS_PRODUCT_INFO_REQUEST,
            K_EMSG_CLIENT_PICS_PRODUCT_INFO_RESPONSE,
            &request,
        )
        .await?;

    if response.unknown_appids.contains(&app_id) {
        return Err(PicsError::UnknownApp { app_id });
    }
    let app = response
        .apps
        .into_iter()
        .find(|a| a.appid == Some(app_id))
        .ok_or(PicsError::NoAnswer { app_id })?;

    if app.missing_token.unwrap_or(false) {
        return Err(PicsError::MissingAccessToken { app_id });
    }
    if response.response_pending.unwrap_or(false) {
        return Err(PicsError::ResponsePending {
            app_id,
            http_host: response.http_host,
        });
    }

    let buffer = app.buffer.ok_or(PicsError::MissingBuffer { app_id })?;
    // app-info buffers are occasionally NUL-terminated; trim that before
    // treating it as text.
    let trimmed = match buffer.last() {
        Some(0) => &buffer[..buffer.len() - 1],
        _ => &buffer[..],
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
