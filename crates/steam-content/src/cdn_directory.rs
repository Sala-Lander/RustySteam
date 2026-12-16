//! `ContentServerDirectory` - CDN server discovery, manifest request codes,
//! and CDN auth tokens.
//!
//! All three are authenticated "service method" calls over the existing CM
//! connection (`LoggedOnSession::call_service_method`), confirmed against
//! SteamKit2's `SteamContent.cs`: the modern Steam client uses these, over
//! CM, rather than the separate unauthenticated `IContentServerDirectoryService`
//! HTTPS WebAPI (that endpoint exists too, but SteamKit itself prefers the
//! CM path). Proto file: `steammessages_contentsystem.steamclient.proto`,
//! service `ContentServerDirectory`.

use steam_protos::{
    CContentServerDirectoryGetCdnAuthTokenRequest, CContentServerDirectoryGetCdnAuthTokenResponse,
    CContentServerDirectoryGetManifestRequestCodeRequest,
    CContentServerDirectoryGetManifestRequestCodeResponse,
    CContentServerDirectoryGetServersForSteamPipeRequest,
    CContentServerDirectoryGetServersForSteamPipeResponse, CContentServerDirectoryServerInfo,
};
use steam_session::{LoggedOnSession, SessionError};

/// Ask the directory for a batch of CDN/SteamPipe servers near `cell_id`.
///
/// `max_servers` mirrors the field's own protobuf default (20) when `None`.
pub async fn get_servers_for_steam_pipe(
    session: &mut LoggedOnSession,
    cell_id: u32,
    max_servers: Option<u32>,
) -> Result<Vec<CContentServerDirectoryServerInfo>, SessionError> {
    let request = CContentServerDirectoryGetServersForSteamPipeRequest {
        cell_id: Some(cell_id),
        max_servers,
        ..Default::default()
    };
    let response: CContentServerDirectoryGetServersForSteamPipeResponse = session
        .call_service_method("ContentServerDirectory.GetServersForSteamPipe#1", &request)
        .await?;
    Ok(response.servers)
}

/// Fetch the manifest request code for a specific (app, depot, manifest) -
/// required to build an authorized manifest-download URL. `app_branch`
/// defaults to `"public"` when empty, same as the official client.
pub async fn get_manifest_request_code(
    session: &mut LoggedOnSession,
    app_id: u32,
    depot_id: u32,
    manifest_id: u64,
    app_branch: &str,
) -> Result<u64, SessionError> {
    let request = CContentServerDirectoryGetManifestRequestCodeRequest {
        app_id: Some(app_id),
        depot_id: Some(depot_id),
        manifest_id: Some(manifest_id),
        app_branch: Some(app_branch.to_string()),
        ..Default::default()
    };
    let response: CContentServerDirectoryGetManifestRequestCodeResponse = session
        .call_service_method("ContentServerDirectory.GetManifestRequestCode#1", &request)
        .await?;
    Ok(response.manifest_request_code.unwrap_or(0))
}

/// Fetch a CDN auth token scoped to one depot and one CDN host - appended
/// as the query string of manifest/chunk request URLs for that host.
pub async fn get_cdn_auth_token(
    session: &mut LoggedOnSession,
    app_id: u32,
    depot_id: u32,
    host_name: &str,
) -> Result<CContentServerDirectoryGetCdnAuthTokenResponse, SessionError> {
    let request = CContentServerDirectoryGetCdnAuthTokenRequest {
        depot_id: Some(depot_id),
        host_name: Some(host_name.to_string()),
        app_id: Some(app_id),
    };
    session
        .call_service_method("ContentServerDirectory.GetCDNAuthToken#1", &request)
        .await
}

/// Pick a server to download from out of a `GetServersForSteamPipe` batch.
///
/// This is a heuristic, not a hard protocol requirement: prefer servers
/// explicitly typed `"CDN"` (as opposed to ISP `"SteamCache"` proxies or
/// other entries the directory may also return) and, among those, the one
/// reporting the lowest `load`. Falls back to the lowest-load server of any
/// type if no `"CDN"`-typed entry is present.
pub fn pick_server(
    servers: &[CContentServerDirectoryServerInfo],
) -> Option<&CContentServerDirectoryServerInfo> {
    let by_load = |s: &&CContentServerDirectoryServerInfo| s.load.unwrap_or(i32::MAX);

    servers
        .iter()
        .filter(|s| s.r#type.as_deref() == Some("CDN"))
        .min_by_key(by_load)
        .or_else(|| servers.iter().min_by_key(by_load))
}

/// Does this server require HTTPS? (`https_support == "mandatory"`, per
/// SteamKit2's `SteamKit2/Steam/CDN/Client.cs` server-picking logic.)
fn scheme_for(server: &CContentServerDirectoryServerInfo) -> &'static str {
    if server.https_support.as_deref() == Some("mandatory") {
        "https"
    } else {
        "http"
    }
}

/// Build the URL to download a manifest from `server`.
///
/// Path shape confirmed against SteamKit2's `CDN/Client.cs`:
/// `{scheme}://{vhost}/depot/{depot_id}/manifest/{manifest_id}/5[/{request_code}]`.
/// The trailing `5` is a fixed manifest-format-version constant in the
/// official client, not something that varies. `CContentServerDirectory_ServerInfo`
/// carries no explicit port field in this protobuf (unlike the older,
/// now-retired XML content-server-directory service), so the scheme's
/// default port (443/80) applies.
pub fn manifest_url(
    server: &CContentServerDirectoryServerInfo,
    depot_id: u32,
    manifest_id: u64,
    manifest_request_code: Option<u64>,
) -> String {
    let scheme = scheme_for(server);
    let vhost = server.vhost.as_deref().unwrap_or_default();
    let mut url = format!("{scheme}://{vhost}/depot/{depot_id}/manifest/{manifest_id}/5");
    if let Some(code) = manifest_request_code {
        if code != 0 {
            url.push('/');
            url.push_str(&code.to_string());
        }
    }
    url
}

/// Build the URL to download one chunk from `server`. `chunk_sha_hex` must
/// already be lowercase hex (see `chunk::chunk_id_hex`).
///
/// If present, `cdn_auth_token` is appended verbatim as the query string -
/// SteamKit2 appends `CCDNAuthToken.token` directly after a `?`, and the
/// token string itself already contains any `key=value&...` pairs needed.
pub fn chunk_url(
    server: &CContentServerDirectoryServerInfo,
    depot_id: u32,
    chunk_sha_hex: &str,
    cdn_auth_token: Option<&str>,
) -> String {
    let scheme = scheme_for(server);
    let vhost = server.vhost.as_deref().unwrap_or_default();
    let mut url = format!("{scheme}://{vhost}/depot/{depot_id}/chunk/{chunk_sha_hex}");
    if let Some(token) = cdn_auth_token {
        url.push('?');
        url.push_str(token);
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(https_support: &str) -> CContentServerDirectoryServerInfo {
        CContentServerDirectoryServerInfo {
            https_support: Some(https_support.to_string()),
            vhost: Some("example-cdn.steamcontent.com".to_string()),
            ..Default::default()
        }
    }

    #[test]
    fn mandatory_https_picks_https_scheme() {
        let url = manifest_url(&server("mandatory"), 42, 123456789, Some(999));
        assert_eq!(
            url,
            "https://example-cdn.steamcontent.com/depot/42/manifest/123456789/5/999"
        );
    }

    #[test]
    fn non_mandatory_https_falls_back_to_http() {
        let url = manifest_url(&server("optional"), 42, 123456789, None);
        assert_eq!(
            url,
            "http://example-cdn.steamcontent.com/depot/42/manifest/123456789/5"
        );
    }

    #[test]
    fn zero_request_code_is_omitted() {
        let url = manifest_url(&server("mandatory"), 42, 123456789, Some(0));
        assert_eq!(
            url,
            "https://example-cdn.steamcontent.com/depot/42/manifest/123456789/5"
        );
    }

    #[test]
    fn chunk_url_appends_token_as_query_string() {
        let url = chunk_url(&server("mandatory"), 42, "deadbeef", Some("token=abc&expires=1"));
        assert_eq!(
            url,
            "https://example-cdn.steamcontent.com/depot/42/chunk/deadbeef?token=abc&expires=1"
        );
    }

    #[test]
    fn pick_server_prefers_cdn_type_with_lowest_load() {
        let servers = vec![
            CContentServerDirectoryServerInfo {
                r#type: Some("SteamCache".to_string()),
                load: Some(0),
                ..Default::default()
            },
            CContentServerDirectoryServerInfo {
                r#type: Some("CDN".to_string()),
                load: Some(50),
                vhost: Some("b".to_string()),
                ..Default::default()
            },
            CContentServerDirectoryServerInfo {
                r#type: Some("CDN".to_string()),
                load: Some(10),
                vhost: Some("a".to_string()),
                ..Default::default()
            },
        ];
        let picked = pick_server(&servers).unwrap();
        assert_eq!(picked.vhost.as_deref(), Some("a"));
    }

    #[test]
    fn pick_server_falls_back_when_no_cdn_typed_entry() {
        let servers = vec![CContentServerDirectoryServerInfo {
            r#type: Some("SteamCache".to_string()),
            load: Some(5),
            ..Default::default()
        }];
        assert!(pick_server(&servers).is_some());
    }
}
