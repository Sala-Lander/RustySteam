use std::net::SocketAddr;
use std::time::Duration;

use steam_cm::cm_list::CmListError;
use steam_cm::network::{DialError, NetworkConfig, NetworkError};
use steam_cm::{CmConnection, ConnectError};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectFailure {
    pub message: String,

    rank: u8,
}

impl ConnectFailure {
    pub(crate) fn new(message: impl Into<String>, rank: u8) -> Self {
        Self {
            message: message.into(),
            rank,
        }
    }
}

pub fn connect(
    proxy: &str,
    direct_cidrs: &str,
) -> impl std::future::Future<Output = Result<CmConnection, ConnectFailure>> + Send + 'static {
    let config = NetworkConfig::parse(proxy, direct_cidrs);
    async move {
        let config = match config {
            Ok(config) => config,
            Err(error) => return Err(ConnectFailure::new(settings_message(&error), 10)),
        };
        match tokio::time::timeout(CONNECT_TIMEOUT, connect_with_fallback(&config)).await {
            Ok(result) => result,
            Err(_) => Err(timeout_failure(&config)),
        }
    }
}

#[derive(Default)]
struct Failures {
    best: Option<ConnectFailure>,
}

impl Failures {
    fn record(&mut self, failure: ConnectFailure) {
        if self
            .best
            .as_ref()
            .map_or(true, |current| failure.rank > current.rank)
        {
            self.best = Some(failure);
        }
    }
}

async fn connect_with_fallback(config: &NetworkConfig) -> Result<CmConnection, ConnectFailure> {
    let mut failures = Failures::default();

    match steam_cm::discover_cm_websocket_servers_with(0, config).await {
        Ok(urls) => {
            for url in &urls {
                match CmConnection::connect_websocket_with(url, config).await {
                    Ok(connection) => return Ok(connection),
                    Err(error) => {
                        tracing::debug!(url, error = %error, "websocket CM connect failed");
                        failures.record(failure_for_websocket(url, &error, config));
                    }
                }
            }
        }
        Err(error) => {
            tracing::debug!(error = %error, "websocket CM server discovery failed");
            failures.record(failure_for_discovery(&error, config));
        }
    }

    match steam_cm::discover_cm_servers_with(0, config).await {
        Ok(addrs) => {
            for addr in &addrs {
                match CmConnection::connect_with(*addr, config).await {
                    Ok(connection) => return Ok(connection),
                    Err(error) => {
                        tracing::debug!(%addr, error = %error, "TCP CM connect failed");
                        failures.record(failure_for_tcp(*addr, &error, config));
                    }
                }
            }
        }
        Err(error) => {
            tracing::debug!(error = %error, "TCP CM server discovery failed");
            failures.record(failure_for_discovery(&error, config));
        }
    }

    Err(failures
        .best
        .unwrap_or_else(|| ConnectFailure::new(crate::OFFLINE_MESSAGE, 0)))
}

fn settings_message(error: &NetworkError) -> String {
    format!("The connection settings are not valid: {error} Fix them in Settings > Connection.")
}

fn timeout_failure(config: &NetworkConfig) -> ConnectFailure {
    match &config.proxy {
        Some(proxy) => ConnectFailure::new(
            format!(
                "The connection to Steam through the proxy {proxy} took too long. Your network or the proxy may block Steam. Check the proxy in Settings > Connection."
            ),
            8,
        ),
        None => ConnectFailure::new(
            "The connection to Steam took too long. Your network may block Steam. If you are on a school or work network, set a proxy in Settings > Connection.",
            7,
        ),
    }
}

fn dns_failure(host: &str, config: &NetworkConfig) -> ConnectFailure {
    if config.proxy.is_some() {
        ConnectFailure::new(
            format!(
                "Could not look up {host}. Your network may block DNS. A socks5h:// or http:// proxy lets the proxy look it up; check the proxy in Settings > Connection."
            ),
            7,
        )
    } else {
        ConnectFailure::new(
            format!(
                "Could not look up {host}. Your network may block DNS. If you are on a school or work network, set a proxy in Settings > Connection."
            ),
            6,
        )
    }
}

fn direct_connect_failure(target: &str, config: &NetworkConfig) -> ConnectFailure {
    if config.proxy.is_some() {
        ConnectFailure::new(
            format!(
                "Your network blocked the direct connection to {target}. This address is in your direct IP ranges, so the proxy is skipped. Change or remove that range in Settings > Connection."
            ),
            8,
        )
    } else {
        ConnectFailure::new(
            format!(
                "Your network blocked the connection to the Steam server {target}. If you are on a school or work network, set a proxy in Settings > Connection."
            ),
            7,
        )
    }
}

fn blocked_connection_failure(target: Option<&str>, config: &NetworkConfig) -> ConnectFailure {
    match (&config.proxy, target) {
        (Some(proxy), Some(target)) => ConnectFailure::new(
            format!(
                "The connection to the Steam server {target} through the proxy {proxy} was cut off. Your network or the proxy may block Steam. Check the proxy in Settings > Connection."
            ),
            8,
        ),
        (Some(proxy), None) => ConnectFailure::new(
            format!(
                "The connection to Steam through the proxy {proxy} was cut off. Your network or the proxy may block Steam. Check the proxy in Settings > Connection."
            ),
            8,
        ),
        (None, Some(target)) => ConnectFailure::new(
            format!(
                "Your network blocked the connection to the Steam server {target}. If you are on a school or work network, set a proxy in Settings > Connection."
            ),
            7,
        ),
        (None, None) => ConnectFailure::new(
            "Your network blocked the connection to Steam. If you are on a school or work network, set a proxy in Settings > Connection.",
            7,
        ),
    }
}

fn dial_failure(error: &DialError, config: &NetworkConfig) -> ConnectFailure {
    match error {
        DialError::ProxyUnreachable { proxy, .. } => ConnectFailure::new(
            format!(
                "Cannot reach the proxy {proxy}. Check that the proxy is running and that your network allows it. Change the proxy in Settings > Connection."
            ),
            9,
        ),
        DialError::ProxyTimeout { proxy } => ConnectFailure::new(
            format!(
                "The proxy {proxy} did not answer. Check that it is running and that your network allows it, or change the proxy in Settings > Connection."
            ),
            9,
        ),
        DialError::ProxyAuthRequired { proxy } => ConnectFailure::new(
            format!(
                "The proxy {proxy} asks for a user name and password. RustySteam cannot use a proxy that needs a login. Use another proxy in Settings > Connection or ask your network administrator."
            ),
            8,
        ),
        DialError::ProxyRefused { proxy, target, reason } => ConnectFailure::new(
            format!(
                "The proxy {proxy} refused the connection to {target} ({reason}). Your network or the proxy may block Steam. Check the proxy in Settings > Connection."
            ),
            9,
        ),
        DialError::ProxyBadReply { proxy, detail } => ConnectFailure::new(
            format!(
                "The proxy {proxy} did not answer like an HTTP or SOCKS5 proxy ({detail}). Check the proxy address and type in Settings > Connection."
            ),
            7,
        ),
        DialError::Dns { host, .. } => dns_failure(host, config),
        DialError::Connect { target, .. } => direct_connect_failure(target, config),
    }
}

fn failure_for_discovery(error: &CmListError, config: &NetworkConfig) -> ConnectFailure {
    match error {
        CmListError::Request(_) => match &config.proxy {
            Some(proxy) => ConnectFailure::new(
                format!(
                    "Steam's server list is not reachable through the proxy {proxy}. The proxy may be down, or your network may block it. Check the proxy in Settings > Connection."
                ),
                8,
            ),
            None => ConnectFailure::new(
                "Steam's server list is not reachable. Your network may block Steam or DNS. If you are on a school or work network, set a proxy in Settings > Connection.",
                6,
            ),
        },
        CmListError::Dns { host, .. } | CmListError::NoAddresses { host } => dns_failure(host, config),
        CmListError::Proxy(detail) => ConnectFailure::new(
            format!("The connection settings could not be used: {detail} Fix them in Settings > Connection."),
            5,
        ),
        CmListError::ApiReportedFailure | CmListError::EmptyList => ConnectFailure::new(
            "Steam's server list is not available right now. Try again in a moment.",
            1,
        ),
    }
}

fn failure_for_websocket(url: &str, error: &ConnectError, config: &NetworkConfig) -> ConnectFailure {
    match error {
        ConnectError::Dial(dial) => dial_failure(dial, config),
        ConnectError::WebSocket(error) => ws_error_failure(url, error, config),
        ConnectError::Io(_) => blocked_connection_failure(None, config),
        ConnectError::Rejected(code) => ConnectFailure::new(
            format!("Steam refused the CM connection (EResult {code}). Try again in a moment."),
            2,
        ),
        ConnectError::BadUrl(_) => {
            ConnectFailure::new(format!("The CM server address {url} is not valid."), 1)
        }
        _ => ConnectFailure::new(
            "The connection to Steam failed while setting up the connection. Try again in a moment.",
            3,
        ),
    }
}

fn ws_error_failure(
    url: &str,
    error: &steam_cm::tungstenite::Error,
    config: &NetworkConfig,
) -> ConnectFailure {
    use steam_cm::tungstenite::Error as WsError;
    match error {
        WsError::Io(_) => blocked_connection_failure(None, config),
        WsError::Tls(_) => match &config.proxy {
            Some(proxy) => ConnectFailure::new(
                format!(
                    "The secure connection to Steam through the proxy {proxy} failed. Your network or the proxy may block or inspect encrypted traffic. Check the proxy in Settings > Connection."
                ),
                8,
            ),
            None => ConnectFailure::new(
                "The secure connection to Steam failed. Your network may block Steam. If you are on a school or work network, set a proxy in Settings > Connection.",
                7,
            ),
        },
        WsError::Http(response) => {
            let status = response.status().as_u16();
            ConnectFailure::new(
                format!(
                    "The websocket connection to Steam was refused with HTTP {status}. Your network or a proxy may block Steam. Check the proxy in Settings > Connection."
                ),
                8,
            )
        }
        WsError::Url(_) => ConnectFailure::new(format!("The CM server address {url} is not valid."), 1),
        _ => ConnectFailure::new(
            format!("The connection to {url} failed while setting up the websocket. Try again in a moment."),
            3,
        ),
    }
}

fn failure_for_tcp(addr: SocketAddr, error: &ConnectError, config: &NetworkConfig) -> ConnectFailure {
    match error {
        ConnectError::Dial(dial) => dial_failure(dial, config),
        ConnectError::Io(_) => {
            if config.skips_proxy(addr.ip()) {
                direct_connect_failure(&addr.to_string(), config)
            } else {
                blocked_connection_failure(Some(&addr.to_string()), config)
            }
        }
        ConnectError::Rejected(code) => ConnectFailure::new(
            format!("Steam refused the CM connection (EResult {code}). Try again in a moment."),
            2,
        ),
        _ => ConnectFailure::new(
            format!("The connection to the Steam server {addr} failed while setting up encryption. Try again in a moment."),
            3,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> NetworkConfig {
        NetworkConfig::parse("http://127.0.0.1:8080", "10.0.0.0/8").unwrap()
    }

    #[test]
    fn invalid_proxy_text_names_the_setting_screen() {
        let error = NetworkConfig::parse("ftp://proxy:21", "").unwrap_err();
        let message = settings_message(&error);
        assert!(message.contains("not supported"), "{message}");
        assert!(message.contains("Settings > Connection"), "{message}");
    }

    #[test]
    fn a_blocked_direct_range_explains_that_the_proxy_is_skipped() {
        let failure = direct_connect_failure("10.1.2.3:27017", &config());
        assert!(failure.message.contains("direct IP ranges"), "{}", failure.message);
        assert!(failure.message.contains("10.1.2.3:27017"), "{}", failure.message);
        assert!(failure.message.contains("Settings > Connection"), "{}", failure.message);
        assert!(failure.rank >= 7);
    }

    #[test]
    fn a_blocked_tcp_range_connect_uses_the_direct_range_text() {
        let addr: SocketAddr = "10.1.2.3:27017".parse().unwrap();
        let io = std::io::Error::new(std::io::ErrorKind::ConnectionRefused, "refused");
        let failure = failure_for_tcp(addr, &ConnectError::Io(io), &config());
        assert!(failure.message.contains("direct IP ranges"), "{}", failure.message);
    }

    #[test]
    fn a_refused_proxy_connection_mentions_proxy_and_status() {
        let dial = DialError::ProxyRefused {
            proxy: "http://127.0.0.1:8080".into(),
            target: "cm.example.test:443".into(),
            reason: "HTTP 403 Forbidden".into(),
        };
        let failure = dial_failure(&dial, &config());
        assert!(failure.message.contains("HTTP 403 Forbidden"), "{}", failure.message);
        assert!(failure.message.contains("proxy"), "{}", failure.message);
        assert!(failure.message.contains("Settings > Connection"), "{}", failure.message);
    }

    #[test]
    fn an_unreachable_proxy_is_told_apart_from_a_blocked_target() {
        let dial = DialError::ProxyUnreachable {
            proxy: "http://127.0.0.1:8080".into(),
            source: std::io::Error::new(std::io::ErrorKind::ConnectionRefused, "refused"),
        };
        let failure = dial_failure(&dial, &config());
        assert!(failure.message.contains("Cannot reach the proxy"), "{}", failure.message);
    }

    #[test]
    fn discovery_without_a_proxy_suggests_the_proxy_setting() {
        let config = NetworkConfig::default();
        let error = CmListError::ApiReportedFailure;
        let failure = failure_for_discovery(&error, &config);
        assert!(failure.message.contains("not available right now"), "{}", failure.message);
    }

    #[test]
    fn dns_failure_with_a_proxy_points_at_the_remote_dns_option() {
        let failure = dns_failure("api.steampowered.com", &config());
        assert!(failure.message.contains("socks5h://"), "{}", failure.message);
        assert!(failure.message.contains("DNS"), "{}", failure.message);
    }

    #[tokio::test]
    async fn invalid_settings_fail_before_any_network_call() {
        let failure = connect("ftp://proxy:21", "").await.unwrap_err();
        assert!(failure.message.contains("not supported"), "{}", failure.message);
        assert!(failure.message.contains("Settings > Connection"), "{}", failure.message);

        let bad_cidr = connect("", "not-a-range").await.unwrap_err();
        assert!(bad_cidr.message.contains("CIDR"), "{}", bad_cidr.message);
    }
}
