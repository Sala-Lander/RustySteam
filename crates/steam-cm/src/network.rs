use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::str::FromStr;
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use ipnet::IpNet;
use thiserror::Error;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

pub const MAX_DIRECT_CIDRS: usize = 64;

const PROXY_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

const MAX_PROXY_REPLY: usize = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyKind {

    Http,

    Socks5,

    Socks5h,
}

impl ProxyKind {
    fn scheme(self) -> &'static str {
        match self {
            ProxyKind::Http => "http",
            ProxyKind::Socks5 => "socks5",
            ProxyKind::Socks5h => "socks5h",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proxy {
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
}

impl fmt::Display for Proxy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host.contains(':') {
            write!(f, "{}://[{}]:{}", self.kind.scheme(), self.host, self.port)
        } else {
            write!(f, "{}://{}:{}", self.kind.scheme(), self.host, self.port)
        }
    }
}

impl Proxy {

    pub fn parse(text: &str) -> Result<Self, NetworkError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(NetworkError::Proxy(
                "Type a proxy address, for example http://127.0.0.1:8080.".into(),
            ));
        }
        let (kind, rest) = match text.split_once("://") {
            Some((scheme, rest)) => {
                let kind = match scheme.to_ascii_lowercase().as_str() {
                    "http" => ProxyKind::Http,
                    "socks5" | "socks" => ProxyKind::Socks5,
                    "socks5h" => ProxyKind::Socks5h,
                    other => {
                        return Err(NetworkError::Proxy(format!(
                            "The proxy type \"{other}\" is not supported. Use http://, socks5:// or socks5h://."
                        )))
                    }
                };
                (kind, rest)
            }
            None => (ProxyKind::Http, text),
        };
        let rest = rest.trim_end_matches('/');
        if rest.is_empty() {
            return Err(NetworkError::Proxy(
                "The proxy address is missing a host name, for example http://127.0.0.1:8080.".into(),
            ));
        }
        if rest.contains('@') {
            return Err(NetworkError::Proxy(
                "A proxy that asks for a user name and password is not supported. Use a proxy without a login."
                    .into(),
            ));
        }

        let (host, port_text) = if let Some(after_bracket) = rest.strip_prefix('[') {
            let Some(end) = after_bracket.find(']') else {
                return Err(NetworkError::Proxy(
                    "The IPv6 proxy address is missing a closing bracket: use http://[::1]:8080.".into(),
                ));
            };
            let host = after_bracket[..end].to_string();
            let tail = &after_bracket[end + 1..];
            let port = match tail.strip_prefix(':') {
                Some(port) => Some(port),
                None if tail.is_empty() => None,
                None => {
                    return Err(NetworkError::Proxy(
                        "Use the form http://[::1]:8080 for an IPv6 proxy.".into(),
                    ))
                }
            };
            (host, port)
        } else if let Some((host, port)) = rest.rsplit_once(':') {
            if host.contains(':') {
                return Err(NetworkError::Proxy(
                    "Put brackets around an IPv6 proxy address, for example http://[::1]:8080.".into(),
                ));
            }
            (host.to_string(), Some(port))
        } else {
            (rest.to_string(), None)
        };

        if host.is_empty() || host.chars().any(char::is_whitespace) {
            return Err(NetworkError::Proxy(
                "The proxy address must include a host name, for example http://127.0.0.1:8080.".into(),
            ));
        }
        if host.contains('/') {
            return Err(NetworkError::Proxy(
                "The proxy address must not have a path. Use the form http://host:port.".into(),
            ));
        }
        let port = match port_text {
            Some(text) => text.parse::<u16>().ok().filter(|port| *port != 0).ok_or_else(|| {
                NetworkError::Proxy(format!(
                    "The proxy port \"{text}\" is not valid. Use a number from 1 to 65535, for example http://127.0.0.1:8080."
                ))
            })?,
            None => match kind {
                ProxyKind::Http => 80,
                ProxyKind::Socks5 | ProxyKind::Socks5h => 1080,
            },
        };
        Ok(Self { kind, host, port })
    }

    pub fn url(&self) -> String {
        self.to_string()
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum NetworkError {
    #[error("{0}")]
    Proxy(String),
    #[error("{0}")]
    Cidr(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetworkConfig {

    pub proxy: Option<Proxy>,

    pub direct: Vec<IpNet>,
}

impl NetworkConfig {

    pub fn parse(proxy: &str, direct_cidrs: &str) -> Result<Self, NetworkError> {
        let proxy = if proxy.trim().is_empty() {
            None
        } else {
            Some(Proxy::parse(proxy)?)
        };
        let direct = parse_direct_cidrs(direct_cidrs)?;
        Ok(Self { proxy, direct })
    }

    pub fn skips_proxy(&self, ip: IpAddr) -> bool {
        self.proxy.is_some() && self.direct.iter().any(|net| net.contains(&ip))
    }

    pub fn proxy_for(&self, ip: IpAddr) -> Option<&Proxy> {
        let proxy = self.proxy.as_ref()?;
        if self.direct.iter().any(|net| net.contains(&ip)) {
            None
        } else {
            Some(proxy)
        }
    }
}

static ACTIVE_CONFIG: OnceLock<RwLock<NetworkConfig>> = OnceLock::new();

fn active_cell() -> &'static RwLock<NetworkConfig> {
    ACTIVE_CONFIG.get_or_init(|| RwLock::new(NetworkConfig::default()))
}

pub fn set_active_config(config: NetworkConfig) {
    match active_cell().write() {
        Ok(mut active) => *active = config,
        Err(poisoned) => *poisoned.into_inner() = config,
    }
}

pub fn active_config() -> NetworkConfig {
    match active_cell().read() {
        Ok(active) => active.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

pub fn apply_http_config(
    mut builder: reqwest::ClientBuilder,
    config: &NetworkConfig,
) -> Result<reqwest::ClientBuilder, NetworkError> {
    let Some(proxy) = &config.proxy else {
        return Ok(builder);
    };
    let mut rule = reqwest::Proxy::all(proxy.url())
        .map_err(|error| NetworkError::Proxy(error.to_string()))?;
    if !config.direct.is_empty() {
        let list = config
            .direct
            .iter()
            .map(IpNet::to_string)
            .collect::<Vec<_>>()
            .join(",");
        if let Some(no_proxy) = reqwest::NoProxy::from_string(&list) {
            rule = rule.no_proxy(Some(no_proxy));
        }
    }
    builder = builder.proxy(rule);
    Ok(builder)
}

pub fn http_client_builder(config: &NetworkConfig) -> Result<reqwest::ClientBuilder, NetworkError> {
    apply_http_config(reqwest::Client::builder(), config)
}

pub fn shared_http_builder() -> Result<reqwest::ClientBuilder, NetworkError> {
    http_client_builder(&active_config())
}

pub fn parse_direct_cidrs(text: &str) -> Result<Vec<IpNet>, NetworkError> {
    let mut nets: Vec<IpNet> = Vec::new();
    for token in text.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let net = if let Ok(net) = IpNet::from_str(token) {
            net
        } else if let Ok(ip) = IpAddr::from_str(token) {
            IpNet::from(ip)
        } else {
            return Err(NetworkError::Cidr(format!(
                "\"{token}\" is not a valid IP range. Use CIDR notation such as 192.168.0.0/16."
            )));
        };
        if !nets.contains(&net) {
            if nets.len() >= MAX_DIRECT_CIDRS {
                return Err(NetworkError::Cidr(format!(
                    "Use at most {MAX_DIRECT_CIDRS} direct IP ranges."
                )));
            }
            nets.push(net);
        }
    }
    Ok(nets)
}

#[derive(Debug, Error)]
pub enum DialError {
    #[error("could not look up {host}: {source}")]
    Dns {
        host: String,
        #[source]
        source: std::io::Error,
    },
    #[error("could not reach the proxy {proxy}: {source}")]
    ProxyUnreachable {
        proxy: String,
        #[source]
        source: std::io::Error,
    },
    #[error("the proxy {proxy} did not answer in time")]
    ProxyTimeout { proxy: String },
    #[error("the proxy {proxy} refused the connection to {target}: {reason}")]
    ProxyRefused {
        proxy: String,
        target: String,
        reason: String,
    },
    #[error("the proxy {proxy} asks for a user name and password")]
    ProxyAuthRequired { proxy: String },
    #[error("the proxy {proxy} sent an unexpected reply: {detail}")]
    ProxyBadReply { proxy: String, detail: String },
    #[error("connecting to {target} failed: {source}")]
    Connect {
        target: String,
        #[source]
        source: std::io::Error,
    },
}

fn format_target(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

pub async fn resolve_target(host: &str, port: u16) -> Result<Vec<IpAddr>, DialError> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(vec![ip]);
    }
    let addrs = tokio::net::lookup_host((host, port))
        .await
        .map_err(|source| DialError::Dns {
            host: host.to_string(),
            source,
        })?;
    let ips: Vec<IpAddr> = addrs.map(|addr| addr.ip()).collect();
    if ips.is_empty() {
        return Err(DialError::Dns {
            host: host.to_string(),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "no addresses found"),
        });
    }
    Ok(ips)
}

pub async fn resolve_for_direct_check(host: &str, port: u16) -> Option<Vec<IpAddr>> {
    tokio::time::timeout(Duration::from_secs(2), resolve_target(host, port))
        .await
        .ok()?
        .ok()
}

pub async fn dial_direct(host: &str, port: u16) -> Result<TcpStream, DialError> {
    let target = format_target(host, port);
    let ips = resolve_target(host, port).await?;
    let mut last_error = None;
    for ip in ips {
        match TcpStream::connect(SocketAddr::new(ip, port)).await {
            Ok(stream) => {
                stream.set_nodelay(true).ok();
                return Ok(stream);
            }
            Err(error) => last_error = Some(error),
        }
    }
    Err(DialError::Connect {
        target,
        source: last_error.unwrap_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "no addresses to try")
        }),
    })
}

pub async fn dial_proxy(
    proxy: &Proxy,
    host: &str,
    port: u16,
    resolved: Option<IpAddr>,
) -> Result<TcpStream, DialError> {
    let proxy_label = proxy.to_string();
    let mut stream = TcpStream::connect((proxy.host.as_str(), proxy.port))
        .await
        .map_err(|source| DialError::ProxyUnreachable {
            proxy: proxy_label.clone(),
            source,
        })?;
    stream.set_nodelay(true).ok();
    let target = format_target(host, port);
    let handshake = async {
        match proxy.kind {
            ProxyKind::Http => http_connect(&mut stream, &proxy_label, &target).await?,
            ProxyKind::Socks5 | ProxyKind::Socks5h => {
                socks5_connect(
                    &mut stream,
                    host,
                    port,
                    proxy.kind == ProxyKind::Socks5h,
                    resolved,
                    &proxy_label,
                    &target,
                )
                .await?
            }
        }
        Ok::<(), DialError>(())
    };
    match tokio::time::timeout(PROXY_HANDSHAKE_TIMEOUT, handshake).await {
        Ok(result) => {
            result?;
            Ok(stream)
        }
        Err(_) => Err(DialError::ProxyTimeout { proxy: proxy_label }),
    }
}

fn bad_reply(proxy: &str, detail: impl Into<String>) -> DialError {
    DialError::ProxyBadReply {
        proxy: proxy.to_string(),
        detail: detail.into(),
    }
}

async fn http_connect(stream: &mut TcpStream, proxy: &str, target: &str) -> Result<(), DialError> {
    let request = format!(
        "CONNECT {target} HTTP/1.1\r\nHost: {target}\r\nProxy-Connection: keep-alive\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|error| bad_reply(proxy, format!("writing to the proxy failed: {error}")))?;
    stream
        .flush()
        .await
        .map_err(|error| bad_reply(proxy, format!("writing to the proxy failed: {error}")))?;

    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        if let Some(pos) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..pos]);
            let status = head.lines().next().unwrap_or("").trim();
            let mut parts = status.split_whitespace();
            let version = parts.next().unwrap_or("");
            let code = parts.next().and_then(|value| value.parse::<u16>().ok());
            if !version.starts_with("HTTP/") || code.is_none() {
                return Err(bad_reply(proxy, format!("unexpected answer \"{status}\"")));
            }
            let code = code.unwrap_or(0);
            let reason = parts.collect::<Vec<_>>().join(" ");
            return match code {
                200..=299 => Ok(()),
                407 => Err(DialError::ProxyAuthRequired {
                    proxy: proxy.to_string(),
                }),
                _ => {
                    let reason = if reason.is_empty() {
                        format!("HTTP {code}")
                    } else {
                        format!("HTTP {code} {reason}")
                    };
                    Err(DialError::ProxyRefused {
                        proxy: proxy.to_string(),
                        target: target.to_string(),
                        reason,
                    })
                }
            };
        }
        if buf.len() > MAX_PROXY_REPLY {
            return Err(bad_reply(proxy, "the answer header was too large"));
        }
        let read = stream
            .read(&mut chunk)
            .await
            .map_err(|error| bad_reply(proxy, format!("reading from the proxy failed: {error}")))?;
        if read == 0 {
            return Err(bad_reply(proxy, "the proxy closed the connection"));
        }
        buf.extend_from_slice(&chunk[..read]);
    }
}

fn push_socks_addr(request: &mut Vec<u8>, ip: IpAddr) {
    match ip {
        IpAddr::V4(v4) => {
            request.push(0x01);
            request.extend_from_slice(&v4.octets());
        }
        IpAddr::V6(v6) => {
            request.push(0x04);
            request.extend_from_slice(&v6.octets());
        }
    }
}

async fn socks5_read(
    stream: &mut TcpStream,
    buf: &mut [u8],
    proxy: &str,
) -> Result<(), DialError> {
    stream
        .read_exact(buf)
        .await
        .map(|_| ())
        .map_err(|error| bad_reply(proxy, format!("proxy handshake failed: {error}")))
}

async fn socks5_connect(
    stream: &mut TcpStream,
    host: &str,
    port: u16,
    remote_dns: bool,
    resolved: Option<IpAddr>,
    proxy: &str,
    target: &str,
) -> Result<(), DialError> {
    stream
        .write_all(&[0x05, 0x01, 0x00])
        .await
        .map_err(|error| bad_reply(proxy, format!("writing to the proxy failed: {error}")))?;
    let mut greeting = [0u8; 2];
    socks5_read(stream, &mut greeting, proxy).await?;
    if greeting[0] != 0x05 {
        return Err(bad_reply(proxy, "the proxy is not a SOCKS5 proxy"));
    }
    match greeting[1] {
        0x00 => {}
        0x02 => {
            return Err(DialError::ProxyAuthRequired {
                proxy: proxy.to_string(),
            })
        }
        0xff => {
            return Err(DialError::ProxyRefused {
                proxy: proxy.to_string(),
                target: target.to_string(),
                reason: "no authentication method accepted".into(),
            })
        }
        other => return Err(bad_reply(proxy, format!("unknown greeting method {other}"))),
    }

    let literal = host.parse::<IpAddr>().ok();
    let mut request = vec![0x05, 0x01, 0x00];
    match (literal, remote_dns) {
        (Some(ip), _) => push_socks_addr(&mut request, ip),
        (None, true) => {
            let bytes = host.as_bytes();
            if bytes.is_empty() || bytes.len() > 255 {
                return Err(bad_reply(proxy, "the host name is too long for SOCKS5"));
            }
            request.push(0x03);
            request.push(bytes.len() as u8);
            request.extend_from_slice(bytes);
        }
        (None, false) => {
            let ip = match resolved {
                Some(ip) => ip,
                None => resolve_target(host, port)
                    .await?
                    .into_iter()
                    .next()
                    .ok_or_else(|| DialError::Dns {
                        host: host.to_string(),
                        source: std::io::Error::new(
                            std::io::ErrorKind::NotFound,
                            "no addresses found",
                        ),
                    })?,
            };
            push_socks_addr(&mut request, ip);
        }
    }
    request.extend_from_slice(&port.to_be_bytes());
    stream
        .write_all(&request)
        .await
        .map_err(|error| bad_reply(proxy, format!("writing to the proxy failed: {error}")))?;

    let mut head = [0u8; 4];
    socks5_read(stream, &mut head, proxy).await?;
    if head[0] != 0x05 {
        return Err(bad_reply(proxy, "the proxy is not a SOCKS5 proxy"));
    }
    if head[1] != 0x00 {
        let reason = match head[1] {
            1 => "general SOCKS server failure",
            2 => "connection not allowed by ruleset",
            3 => "network unreachable",
            4 => "host unreachable",
            5 => "connection refused",
            6 => "TTL expired",
            7 => "command not supported",
            8 => "address type not supported",
            _ => "unknown error",
        };
        return Err(DialError::ProxyRefused {
            proxy: proxy.to_string(),
            target: target.to_string(),
            reason: format!("{reason} (SOCKS5 code {})", head[1]),
        });
    }

    match head[3] {
        0x01 => {
            let mut skip = [0u8; 4 + 2];
            socks5_read(stream, &mut skip, proxy).await?;
        }
        0x04 => {
            let mut skip = [0u8; 16 + 2];
            socks5_read(stream, &mut skip, proxy).await?;
        }
        0x03 => {
            let mut len = [0u8; 1];
            socks5_read(stream, &mut len, proxy).await?;
            let mut skip = vec![0u8; len[0] as usize + 2];
            socks5_read(stream, &mut skip, proxy).await?;
        }
        other => return Err(bad_reply(proxy, format!("unknown address type {other}"))),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_http_and_socks_proxies() {
        let http = Proxy::parse("http://127.0.0.1:8080").unwrap();
        assert_eq!(http.kind, ProxyKind::Http);
        assert_eq!(http.host, "127.0.0.1");
        assert_eq!(http.port, 8080);

        let socks = Proxy::parse("socks5://proxy.local:1080").unwrap();
        assert_eq!(socks.kind, ProxyKind::Socks5);
        assert_eq!(socks.port, 1080);

        let remote = Proxy::parse("socks5h://proxy.local").unwrap();
        assert_eq!(remote.kind, ProxyKind::Socks5h);
        assert_eq!(remote.port, 1080);

        let bare = Proxy::parse("proxy.local:3128").unwrap();
        assert_eq!(bare.kind, ProxyKind::Http);
        assert_eq!(bare.port, 3128);
        assert_eq!(bare.url(), "http://proxy.local:3128");
    }

    #[test]
    fn parses_ipv6_proxy_with_brackets() {
        let proxy = Proxy::parse("http://[::1]:8080").unwrap();
        assert_eq!(proxy.host, "::1");
        assert_eq!(proxy.port, 8080);
        assert_eq!(proxy.url(), "http://[::1]:8080");
    }

    #[test]
    fn rejects_bad_proxy_values_with_clear_text() {
        let unsupported = Proxy::parse("https://proxy:443").unwrap_err().to_string();
        assert!(unsupported.contains("not supported"), "{unsupported}");
        let auth = Proxy::parse("http://user:pass@proxy:8080").unwrap_err().to_string();
        assert!(auth.contains("user name and password"), "{auth}");
        let port = Proxy::parse("http://proxy:notaport").unwrap_err().to_string();
        assert!(port.contains("not valid"), "{port}");
        let ipv6 = Proxy::parse("http://::1:8080").unwrap_err().to_string();
        assert!(ipv6.contains("brackets"), "{ipv6}");
    }

    #[test]
    fn parses_cidr_ranges_and_single_hosts() {
        let nets = parse_direct_cidrs("192.168.0.0/16, 10.0.0.1\n172.16.0.0/12;192.168.0.0/16").unwrap();
        assert_eq!(nets.len(), 3);
        assert!(nets[0].contains(&"192.168.4.5".parse::<IpAddr>().unwrap()));
        assert!(nets[1].contains(&"10.0.0.1".parse::<IpAddr>().unwrap()));
        assert!(!nets[1].contains(&"10.0.0.2".parse::<IpAddr>().unwrap()));

        let bad = parse_direct_cidrs("192.168.0.0/33").unwrap_err().to_string();
        assert!(bad.contains("192.168.0.0/33"), "{bad}");
        assert!(bad.contains("CIDR"), "{bad}");

        let empty = parse_direct_cidrs(" , \n ").unwrap();
        assert!(empty.is_empty());
    }

    #[test]
    fn refuses_too_many_direct_ranges() {
        let text: Vec<String> = (0..=MAX_DIRECT_CIDRS).map(|n| format!("10.0.{}.0/24", n % 256)).collect();
        let text = text.join(",");
        let error = parse_direct_cidrs(&text).unwrap_err().to_string();
        assert!(error.contains("at most"), "{error}");
    }

    #[test]
    fn direct_ranges_skip_the_proxy_and_other_addresses_use_it() {
        let config = NetworkConfig::parse("http://127.0.0.1:8080", "10.0.0.0/8").unwrap();
        let local: IpAddr = "10.1.2.3".parse().unwrap();
        let internet: IpAddr = "8.8.8.8".parse().unwrap();
        assert!(config.skips_proxy(local));
        assert!(config.proxy_for(local).is_none());
        assert!(!config.skips_proxy(internet));
        assert_eq!(config.proxy_for(internet).map(Proxy::url), Some("http://127.0.0.1:8080".to_string()));

        let direct = NetworkConfig::parse("", "10.0.0.0/8").unwrap();
        assert!(direct.proxy_for(internet).is_none());
        assert!(!direct.skips_proxy(local), "without a proxy there is nothing to skip");
    }

    #[test]
    fn empty_settings_mean_a_direct_connection() {
        let config = NetworkConfig::parse("  ", "  ").unwrap();
        assert!(config.proxy.is_none());
        assert!(config.direct.is_empty());
    }

    #[tokio::test]
    async fn http_proxy_tunnel_is_used_for_the_target() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (seen_tx, seen_rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 256];
            while !buf.windows(4).any(|window| window == b"\r\n\r\n") {
                let read = socket.read(&mut chunk).await.unwrap();
                if read == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..read]);
            }
            let _ = seen_tx.send(String::from_utf8_lossy(&buf).into_owned());
            socket
                .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
                .await
                .unwrap();
            let mut ping = [0u8; 4];
            socket.read_exact(&mut ping).await.unwrap();
            socket.write_all(&ping).await.unwrap();
        });

        let proxy = Proxy::parse(&format!("http://{}:{}", addr.ip(), addr.port())).unwrap();
        let mut stream = dial_proxy(&proxy, "cm.example.test", 443, None).await.unwrap();
        stream.write_all(b"ping").await.unwrap();
        let mut echo = [0u8; 4];
        stream.read_exact(&mut echo).await.unwrap();
        assert_eq!(&echo, b"ping");
        let request = seen_rx.await.unwrap();
        assert!(request.starts_with("CONNECT cm.example.test:443 HTTP/1.1\r\n"), "{request}");
    }

    #[tokio::test]
    async fn a_blocking_http_proxy_reports_the_status_code() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut chunk = [0u8; 512];
            let _ = socket.read(&mut chunk).await;
            socket
                .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
        });
        let proxy = Proxy::parse(&format!("http://{}:{}", addr.ip(), addr.port())).unwrap();
        let error = dial_proxy(&proxy, "cm.example.test", 443, None).await.unwrap_err();
        match error {
            DialError::ProxyRefused { reason, target, .. } => {
                assert!(reason.contains("403"), "{reason}");
                assert_eq!(target, "cm.example.test:443");
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[tokio::test]
    async fn a_proxy_that_asks_for_a_login_is_reported() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut chunk = [0u8; 512];
            let _ = socket.read(&mut chunk).await;
            socket
                .write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n")
                .await
                .unwrap();
        });
        let proxy = Proxy::parse(&format!("http://{}:{}", addr.ip(), addr.port())).unwrap();
        let error = dial_proxy(&proxy, "cm.example.test", 443, None).await.unwrap_err();
        assert!(matches!(error, DialError::ProxyAuthRequired { .. }), "{error}");
    }

    #[tokio::test]
    async fn socks5_proxy_tunnel_is_used_for_the_target() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (seen_tx, seen_rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut greeting = [0u8; 3];
            socket.read_exact(&mut greeting).await.unwrap();
            assert_eq!(&greeting, &[0x05, 0x01, 0x00]);
            socket.write_all(&[0x05, 0x00]).await.unwrap();
            let mut head = [0u8; 4];
            socket.read_exact(&mut head).await.unwrap();
            assert_eq!(&head[..3], &[0x05, 0x01, 0x00]);
            let mut rest = Vec::new();
            match head[3] {
                0x01 => {
                    let mut tail = [0u8; 6];
                    socket.read_exact(&mut tail).await.unwrap();
                    rest.extend_from_slice(&tail);
                }
                0x03 => {
                    let mut len = [0u8; 1];
                    socket.read_exact(&mut len).await.unwrap();
                    let mut tail = vec![0u8; len[0] as usize + 2];
                    socket.read_exact(&mut tail).await.unwrap();
                    rest.extend_from_slice(&tail);
                }
                other => panic!("unexpected address type {other}"),
            }
            let _ = seen_tx.send((head[3], rest));
            socket
                .write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0])
                .await
                .unwrap();
            let mut ping = [0u8; 4];
            socket.read_exact(&mut ping).await.unwrap();
            socket.write_all(&ping).await.unwrap();
        });

        let proxy = Proxy::parse(&format!("socks5://{}:{}", addr.ip(), addr.port())).unwrap();
        let mut stream = dial_proxy(&proxy, "127.0.0.1", 27017, Some("127.0.0.1".parse().unwrap()))
            .await
            .unwrap();
        stream.write_all(b"ping").await.unwrap();
        let mut echo = [0u8; 4];
        stream.read_exact(&mut echo).await.unwrap();
        assert_eq!(&echo, b"ping");
        let (atyp, rest) = seen_rx.await.unwrap();
        assert_eq!(atyp, 0x01);
        assert_eq!(&rest[..4], &[127, 0, 0, 1]);
        assert_eq!(u16::from_be_bytes([rest[4], rest[5]]), 27017);
    }

    #[tokio::test]
    async fn socks5h_sends_the_host_name_to_the_proxy() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (seen_tx, seen_rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut greeting = [0u8; 3];
            socket.read_exact(&mut greeting).await.unwrap();
            socket.write_all(&[0x05, 0x00]).await.unwrap();
            let mut head = [0u8; 5];
            socket.read_exact(&mut head).await.unwrap();
            let len = head[4] as usize;
            let mut host = vec![0u8; len];
            socket.read_exact(&mut host).await.unwrap();
            let mut port = [0u8; 2];
            socket.read_exact(&mut port).await.unwrap();
            let _ = seen_tx.send((head[3], String::from_utf8(host).unwrap(), u16::from_be_bytes(port)));
            socket
                .write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await
                .unwrap();
        });
        let proxy = Proxy::parse(&format!("socks5h://{}:{}", addr.ip(), addr.port())).unwrap();
        let _stream = dial_proxy(&proxy, "cm.example.test", 443, None).await.unwrap();
        let (atyp, host, port) = seen_rx.await.unwrap();
        assert_eq!(atyp, 0x03);
        assert_eq!(host, "cm.example.test");
        assert_eq!(port, 443);
    }

    #[tokio::test]
    async fn socks5_refusal_is_reported_with_the_reason() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut greeting = [0u8; 3];
            socket.read_exact(&mut greeting).await.unwrap();
            socket.write_all(&[0x05, 0x00]).await.unwrap();
            let mut request = [0u8; 10];
            socket.read_exact(&mut request).await.unwrap();
            socket
                .write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await
                .unwrap();
        });
        let proxy = Proxy::parse(&format!("socks5://{}:{}", addr.ip(), addr.port())).unwrap();
        let error = dial_proxy(&proxy, "127.0.0.1", 27017, Some("127.0.0.1".parse().unwrap()))
            .await
            .unwrap_err();
        match error {
            DialError::ProxyRefused { reason, .. } => assert!(reason.contains("refused"), "{reason}"),
            other => panic!("unexpected error: {other}"),
        }
    }

    async fn read_http_head(socket: &mut tokio::net::TcpStream) -> String {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        while !buf.windows(4).any(|window| window == b"\r\n\r\n") {
            let read = socket.read(&mut chunk).await.unwrap();
            if read == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..read]);
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    #[tokio::test]
    async fn the_shared_factory_sends_http_requests_through_the_proxy() {
        let proxy_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_addr = proxy_listener.local_addr().unwrap();
        let (seen_tx, seen_rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let (mut socket, _) = proxy_listener.accept().await.unwrap();
            let head = read_http_head(&mut socket).await;
            let _ = seen_tx.send(head);
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
                .await
                .unwrap();
        });
        let config = NetworkConfig::parse(&format!("http://{proxy_addr}"), "").unwrap();
        let client = http_client_builder(&config).unwrap().build().unwrap();
        let response = client.get("http://example.test/hello").send().await.unwrap();
        assert_eq!(response.text().await.unwrap(), "ok");
        let head = seen_rx.await.unwrap();
        assert!(
            head.starts_with("GET http://example.test/hello HTTP/1.1"),
            "{head}"
        );
    }

    #[tokio::test]
    async fn direct_cidr_ranges_skip_the_proxy_in_the_shared_factory() {
        let target_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target_addr = target_listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = target_listener.accept().await.unwrap();
            let _ = read_http_head(&mut socket).await;
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\ndirect")
                .await
                .unwrap();
        });
        let proxy_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_addr = proxy_listener.local_addr().unwrap();
        let proxied = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = proxied.clone();
        tokio::spawn(async move {
            let (mut socket, _) = proxy_listener.accept().await.unwrap();
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
            let _ = read_http_head(&mut socket).await;
            let _ = socket
                .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
        });
        let config = NetworkConfig::parse(&format!("http://{proxy_addr}"), "127.0.0.0/8").unwrap();
        let client = http_client_builder(&config).unwrap().build().unwrap();
        let response = client
            .get(format!("http://{target_addr}/direct"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.text().await.unwrap(), "direct");
        assert!(
            !proxied.load(std::sync::atomic::Ordering::SeqCst),
            "a direct CIDR range must skip the proxy"
        );
    }
}
