use steam_protos::{
    CContentServerDirectoryGetCdnAuthTokenRequest, CContentServerDirectoryGetCdnAuthTokenResponse,
    CContentServerDirectoryGetManifestRequestCodeRequest,
    CContentServerDirectoryGetManifestRequestCodeResponse,
    CContentServerDirectoryGetServersForSteamPipeRequest,
    CContentServerDirectoryGetServersForSteamPipeResponse, CContentServerDirectoryServerInfo,
};
use steam_session::{LoggedOnSession, SessionError};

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

fn scheme_for() -> &'static str {
    "https"
}

pub fn manifest_url(
    server: &CContentServerDirectoryServerInfo,
    depot_id: u32,
    manifest_id: u64,
    manifest_request_code: Option<u64>,
) -> String {
    let scheme = scheme_for();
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

pub fn chunk_url(
    server: &CContentServerDirectoryServerInfo,
    depot_id: u32,
    chunk_sha_hex: &str,
    cdn_auth_token: Option<&str>,
) -> String {
    let scheme = scheme_for();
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
    fn optional_https_still_uses_https() {
        let url = manifest_url(&server("optional"), 42, 123456789, None);
        assert_eq!(
            url,
            "https://example-cdn.steamcontent.com/depot/42/manifest/123456789/5"
        );
    }

    #[test]
    fn missing_https_support_still_uses_https() {
        let mut info = server("optional");
        info.https_support = None;
        let url = chunk_url(&info, 42, "deadbeef", None);
        assert_eq!(
            url,
            "https://example-cdn.steamcontent.com/depot/42/chunk/deadbeef"
        );
        assert!(!url.starts_with("http://"));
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
