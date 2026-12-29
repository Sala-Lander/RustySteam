use serde::Deserialize;
use thiserror::Error;
use tokio::net::lookup_host;

use std::net::SocketAddr;
use std::time::Duration;

use crate::network::NetworkConfig;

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
    #[error("the proxy settings could not be used for the server list request: {0}")]
    Proxy(String),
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

    endpoint: String,
}

pub async fn fetch_cm_server_list(cell_id: u32) -> Result<Vec<SocketAddr>, CmListError> {
    fetch_cm_server_list_with(cell_id, &NetworkConfig::default()).await
}

pub async fn fetch_cm_server_list_with(
    cell_id: u32,
    config: &NetworkConfig,
) -> Result<Vec<SocketAddr>, CmListError> {
    let url = format!(
        "https://api.steampowered.com/ISteamDirectory/GetCMListForConnect/v1/?cellid={cell_id}&cmtype=netfilter&format=json"
    );

    let client = http_client(config).await?;
    let body: DirectoryResponse = client.get(url).send().await?.json().await?;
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

pub async fn discover_cm_servers(cell_id: u32) -> Result<Vec<SocketAddr>, CmListError> {
    discover_cm_servers_with(cell_id, &NetworkConfig::default()).await
}

pub async fn discover_cm_servers_with(
    cell_id: u32,
    config: &NetworkConfig,
) -> Result<Vec<SocketAddr>, CmListError> {
    match fetch_cm_server_list_with(cell_id, config).await {
        Ok(addrs) => Ok(addrs),
        Err(_) => resolve_fallback().await,
    }
}

pub async fn discover_cm_websocket_servers(cell_id: u32) -> Result<Vec<String>, CmListError> {
    discover_cm_websocket_servers_with(cell_id, &NetworkConfig::default()).await
}

pub async fn discover_cm_websocket_servers_with(
    cell_id: u32,
    config: &NetworkConfig,
) -> Result<Vec<String>, CmListError> {
    let url = format!(
        "https://api.steampowered.com/ISteamDirectory/GetCMListForConnect/v1/?cellid={cell_id}&cmtype=websockets&format=json"
    );

    let client = http_client(config).await?;
    let body: DirectoryResponse = client.get(url).send().await?.json().await?;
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

async fn http_client(config: &NetworkConfig) -> Result<reqwest::Client, CmListError> {
    let builder = reqwest::Client::builder().timeout(Duration::from_secs(10));
    let mut effective = NetworkConfig::default();
    if let Some(proxy) = &config.proxy {
        let direct = match crate::network::resolve_for_direct_check("api.steampowered.com", 443).await {
            Some(ips) => ips.iter().any(|ip| config.skips_proxy(*ip)),
            None => false,
        };
        if !direct {
            effective.proxy = Some(proxy.clone());
            effective.direct = config.direct.clone();
        }
    }
    crate::network::apply_http_config(builder, &effective)
        .map_err(|error| CmListError::Proxy(error.to_string()))?
        .build()
        .map_err(|error| CmListError::Proxy(error.to_string()))
}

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
