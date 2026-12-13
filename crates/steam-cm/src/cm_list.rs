//! Finding a CM server to connect to.
//!
//! Mirrors what every Steam client does: ask the public
//! `ISteamDirectory/GetCMListForConnect` Web API for a fresh list, and fall
//! back to a well-known DNS name if that call fails for any reason (no
//! network yet, the API having a bad day, etc).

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
pub async fn discover_cm_servers(cell_id: u32) -> Result<Vec<SocketAddr>, CmListError> {
    match fetch_cm_server_list(cell_id).await {
        Ok(addrs) => Ok(addrs),
        Err(_) => resolve_fallback().await,
    }
}
