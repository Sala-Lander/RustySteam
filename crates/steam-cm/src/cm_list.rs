//! Finding a CM server to connect to.
//!
//! Mirrors what every Steam client does: ask the public
//! `ISteamDirectory/GetCMListForConnect` Web API for a fresh list, and fall
//! back to a well-known DNS name if that call fails for any reason (no
//! network yet, the API having a bad day, etc).
//!
//! Two completely different kinds of CM server come out of this one Web
//! API, selected by its `cmtype` parameter: `netfilter` (plain TCP, with
//! this crate's own channel-encryption handshake - see `connection.rs`)
//! and `websockets` (a `wss://` endpoint, TLS-secured, no extra
//! application-level encryption needed on top - see
//! `CmConnection::connect_websocket`). **The websocket kind is the one to
//! prefer**: cross-checked against two independent, actively maintained
//! open-source Rust Steam clients (the `steam-vent` crate - its
//! `ServerList::pick_ws()` in `serverlist.rs`, and the `vapour-protocol`
//! crate, formerly published as `steam-cm-protocol` and used by the
//! `LargeModGames/steamie` client - its `CmServer::websocket_url()` in
//! `serverlist.rs`), both default to `cmtype=websockets` and build a
//! `wss://{endpoint}/cmsocket/` URL from each entry's `endpoint` field -
//! neither one uses `netfilter` as its primary path. The plain-TCP
//! `netfilter` list this module already fetched for phases 1-5 still
//! works as a protocol, but Valve's netfilter CM fleet has shrunk and
//! become comparatively unreliable for new, non-official clients
//! specifically at the "no session yet" stage (DNS-discovered or
//! directory-returned addresses that accept the initial TCP+handshake
//! fine, as our phase-2 tests confirmed against a fake server, but then
//! silently never reply to the first *unauthenticated service-method*
//! call - `BeginAuthSessionViaCredentials` - which is exactly the hang
//! this project hit): websocket CM is the path the real Steam client and
//! both reference crates above actually rely on today.

use serde::Deserialize;
use thiserror::Error;
use tokio::net::lookup_host;

use std::net::SocketAddr;

/// `cm0.steampowered.com:27017` - the documented last-resort fallback used
/// by reference Steam clients when the directory Web API can't be reached.
pub const FALLBACK_CM_HOST: &str = "cm0.steampowered.com:27017";

#[derive(Debug, Error)]
pub enum CmListError {
    #[error("fetching the CM list failed: {0}")]
    Request(#[from] reqwest::Error),
    #[error("GetCMListForConnect reported success=false")]
    ApiReportedFailure,
    #[error("GetCMListForConnect returned an empty server list")]
    EmptyList,
    #[error("resolving {host} failed: {source}")]
    Dns {
        host: String,
        #[source]
        source: std::io::Error,
    },
    #[error("resolving {host} returned no addresses")]
    NoAddresses { host: String },
}

#[derive(Debug, Deserialize)]
struct DirectoryResponse {
    response: DirectoryResponseBody,
}

#[derive(Debug, Deserialize)]
struct DirectoryResponseBody {
    success: bool,
    #[serde(default)]
    serverlist: Vec<DirectoryServerEntry>,
}

#[derive(Debug, Deserialize)]
struct DirectoryServerEntry {
    /// "ip:port" for the plain TCP ("netfilter") listener we want here.
    endpoint: String,
}

/// Ask Valve's directory API for a fresh list of CM servers that accept
/// plain TCP ("netfilter") connections, closest to the given Steam cell id
/// (`0` is a reasonable default if you don't know your cell).
pub async fn fetch_cm_server_list(cell_id: u32) -> Result<Vec<SocketAddr>, CmListError> {
    let url = format!(
        "https://api.steampowered.com/ISteamDirectory/GetCMListForConnect/v1/?cellid={cell_id}&cmtype=netfilter&format=json"
    );

    let body: DirectoryResponse = reqwest::get(url).await?.json().await?;
    if !body.response.success {
        return Err(CmListError::ApiReportedFailure);
    }
    if body.response.serverlist.is_empty() {
        return Err(CmListError::EmptyList);
    }

    let addrs = body
        .response
        .serverlist
        .into_iter()
        .filter_map(|entry| entry.endpoint.parse::<SocketAddr>().ok())
        .collect::<Vec<_>>();

    if addrs.is_empty() {
        return Err(CmListError::EmptyList);
    }
    Ok(addrs)
}

/// Resolve the hardcoded DNS fallback.
pub async fn resolve_fallback() -> Result<Vec<SocketAddr>, CmListError> {
    let addrs: Vec<SocketAddr> = lookup_host(FALLBACK_CM_HOST)
        .await
        .map_err(|source| CmListError::Dns {
            host: FALLBACK_CM_HOST.to_string(),
            source,
        })?
        .collect();

    if addrs.is_empty() {
        return Err(CmListError::NoAddresses {
            host: FALLBACK_CM_HOST.to_string(),
        });
    }
    Ok(addrs)
}

/// The list every real client actually uses: try the Web API first, and
/// only fall back to DNS if that didn't work.
///
/// Kept for completeness and for anything that specifically wants a raw TCP
/// connection, but [`discover_cm_websocket_servers`] is the one new code
/// should reach for - see this module's own doc comment for why.
pub async fn discover_cm_servers(cell_id: u32) -> Result<Vec<SocketAddr>, CmListError> {
    match fetch_cm_server_list(cell_id).await {
        Ok(addrs) => Ok(addrs),
        Err(_) => resolve_fallback().await,
    }
}

/// Ask Valve's directory API for a fresh list of CM servers that accept
/// WebSocket connections (`cmtype=websockets`), returning each one's
/// `wss://.../cmsocket/` URL, pre-built and ready to hand to
/// [`crate::CmConnection::connect_websocket`].
///
/// There is no DNS-name fallback here the way [`resolve_fallback`] gives
/// `netfilter` connections one: `cm0.steampowered.com:27017` is
/// specifically a plain-TCP ("netfilter") listener (its very port number,
/// 27017, is the classic netfilter CM port), not a websocket endpoint, and
/// no equivalent well-known hostname:port for the websocket gateway is
/// documented anywhere we could find - both reference crates cited in this
/// module's doc comment only ever get their server list from this same Web
/// API call, with no hardcoded fallback of their own either. So a failure
/// here is returned as-is; a caller that wants one more fallback has
/// `discover_cm_servers` + `CmConnection::connect` (plain TCP) available to
/// fall back to instead - see `steam-cli` for exactly that two-level
/// fallback.
pub async fn discover_cm_websocket_servers(cell_id: u32) -> Result<Vec<String>, CmListError> {
    let url = format!(
        "https://api.steampowered.com/ISteamDirectory/GetCMListForConnect/v1/?cellid={cell_id}&cmtype=websockets&format=json"
    );

    let body: DirectoryResponse = reqwest::get(url).await?.json().await?;
    if !body.response.success {
        return Err(CmListError::ApiReportedFailure);
    }
    if body.response.serverlist.is_empty() {
        return Err(CmListError::EmptyList);
    }

    let urls = body
        .response
        .serverlist
        .into_iter()
        .map(|entry| websocket_url(&entry.endpoint))
        .collect::<Vec<_>>();
    Ok(urls)
}

/// `"host:port"` -> `"wss://host:port/cmsocket/"` - split out so the URL
/// shape (confirmed against `steam-vent`'s `pick_ws()` and
/// `vapour-protocol`'s `CmServer::websocket_url()`, both cited in this
/// module's doc comment) is unit-testable without a live directory
/// response.
fn websocket_url(endpoint: &str) -> String {
    format!("wss://{endpoint}/cmsocket/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn websocket_url_matches_the_shape_both_reference_crates_use() {
        assert_eq!(
            websocket_url("ignifera.cm.steampowered.com:27021"),
            "wss://ignifera.cm.steampowered.com:27021/cmsocket/"
        );
    }

    #[test]
    fn websocket_url_passes_a_bare_ip_port_through_unchanged() {
        assert_eq!(websocket_url("162.254.197.42:27019"), "wss://162.254.197.42:27019/cmsocket/");
    }
}
