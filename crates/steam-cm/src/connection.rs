use std::net::SocketAddr;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use prost::Message;
use steam_protos::{CMsgClientHello, CMsgMulti, CMsgProtoBufHeader};
use thiserror::Error;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::emsg::{
    K_EMSG_CHANNEL_ENCRYPT_REQUEST, K_EMSG_CHANNEL_ENCRYPT_RESPONSE, K_EMSG_CHANNEL_ENCRYPT_RESULT,
    K_EMSG_CLIENT_HELLO, K_EMSG_MULTI, K_EMSG_SERVICE_METHOD_CALL_FROM_CLIENT_NON_AUTHED,
    K_EMSG_SERVICE_METHOD_RESPONSE,
};
use crate::framing::{self, FramingError};
use crate::handshake_messages::{ChannelEncryptRequest, ChannelEncryptResponse, ChannelEncryptResult};
use crate::header::MsgHeader;
use crate::network::{self, DialError, NetworkConfig};
use crate::proto_envelope::{self, EnvelopeError};

pub const K_EUNIVERSE_PUBLIC_ASSUMED_FOR_WEBSOCKET: u32 = 1;

const CLIENT_PROTOCOL_VERSION: u32 = 65580;

const SERVICE_METHOD_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Error)]
pub enum ConnectError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Framing(#[from] FramingError),
    #[error("server's first packet was EMsg {got}, expected ChannelEncryptRequest ({K_EMSG_CHANNEL_ENCRYPT_REQUEST})")]
    UnexpectedFirstMessage { got: u32 },
    #[error("malformed ChannelEncryptRequest: {0}")]
    BadRequest(#[from] crate::handshake_messages::DecodeError),
    #[error("packet header was truncated")]
    TruncatedHeader,
    #[error("generating/encrypting the session key failed: {0}")]
    Crypto(#[from] rsa::Error),
    #[error("loading the universe public key failed: {0}")]
    UniverseKey(#[from] rsa::pkcs8::spki::Error),
    #[error("server's reply to ChannelEncryptResponse was EMsg {got}, expected ChannelEncryptResult ({K_EMSG_CHANNEL_ENCRYPT_RESULT})")]
    UnexpectedSecondMessage { got: u32 },
    #[error("server rejected the handshake: EResult {0}")]
    Rejected(u32),
    #[error("connecting the websocket failed: {0}")]
    WebSocket(#[from] tokio_tungstenite::tungstenite::Error),
    #[error(transparent)]
    Dial(#[from] DialError),
    #[error("the CM server address is not a valid websocket URL: {0}")]
    BadUrl(String),
}

enum Transport {
    Tcp(TcpStream),

    WebSocket(Box<WebSocketStream<MaybeTlsStream<TcpStream>>>),
}

pub struct CmConnection {
    transport: Transport,

    session_key: Option<[u8; steam_crypto::symmetric::KEY_LEN]>,

    pub universe: u32,
    next_job_id: u64,
}

impl std::fmt::Debug for CmConnection {

    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let transport = match &self.transport {
            Transport::Tcp(stream) => format!("Tcp({:?})", stream.peer_addr().ok()),
            Transport::WebSocket(_) => "WebSocket".to_string(),
        };
        f.debug_struct("CmConnection")
            .field("transport", &transport)
            .field("universe", &self.universe)
            .field("session_key", &self.session_key.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

impl CmConnection {

    pub async fn connect(addr: SocketAddr) -> Result<Self, ConnectError> {
        Self::connect_with(addr, &NetworkConfig::default()).await
    }

    pub async fn connect_with(addr: SocketAddr, config: &NetworkConfig) -> Result<Self, ConnectError> {
        tracing::debug!(%addr, "connecting to CM over TCP");
        let stream = match config.proxy_for(addr.ip()) {
            Some(proxy) => {
                network::dial_proxy(proxy, &addr.ip().to_string(), addr.port(), Some(addr.ip())).await?
            }
            None => {
                let stream = TcpStream::connect(addr).await?;
                stream.set_nodelay(true).ok();
                stream
            }
        };
        Self::handshake_tcp(stream).await
    }

    async fn handshake_tcp(mut stream: TcpStream) -> Result<Self, ConnectError> {

        let packet = framing::read_packet(&mut stream).await?;
        let header =
            MsgHeader::decode(&packet).ok_or(ConnectError::TruncatedHeader)?;
        if header.emsg != K_EMSG_CHANNEL_ENCRYPT_REQUEST {
            return Err(ConnectError::UnexpectedFirstMessage { got: header.emsg });
        }
        let request = ChannelEncryptRequest::decode(&packet[crate::header::HEADER_LEN..])?;

        let universe_key = steam_crypto::public_universe_key()?;
        let session = steam_crypto::generate_session_key(&universe_key)?;

        let response = ChannelEncryptResponse {
            protocol_version: request.protocol_version,
            encrypted_key: &session.encrypted,
        };
        let mut response_packet = MsgHeader::new(K_EMSG_CHANNEL_ENCRYPT_RESPONSE).encode().to_vec();
        response_packet.extend_from_slice(&response.encode());
        framing::write_packet(&mut stream, &response_packet).await?;

        let packet = framing::read_packet(&mut stream).await?;
        let header =
            MsgHeader::decode(&packet).ok_or(ConnectError::TruncatedHeader)?;
        if header.emsg != K_EMSG_CHANNEL_ENCRYPT_RESULT {
            return Err(ConnectError::UnexpectedSecondMessage { got: header.emsg });
        }
        let result = ChannelEncryptResult::decode(&packet[crate::header::HEADER_LEN..])?;
        if !result.is_ok() {
            return Err(ConnectError::Rejected(result.result));
        }

        Ok(Self {
            transport: Transport::Tcp(stream),
            session_key: Some(session.plaintext),
            universe: request.universe,
            next_job_id: 1,
        })
    }

    pub async fn connect_websocket(url: &str) -> Result<Self, ConnectError> {
        Self::connect_websocket_with(url, &NetworkConfig::default()).await
    }

    pub async fn connect_websocket_with(url: &str, config: &NetworkConfig) -> Result<Self, ConnectError> {
        tracing::debug!(url, "connecting to CM over websocket");
        let ws_stream = open_websocket(url, config).await?;
        let mut connection = Self {
            transport: Transport::WebSocket(Box::new(ws_stream)),
            session_key: None,
            universe: K_EUNIVERSE_PUBLIC_ASSUMED_FOR_WEBSOCKET,
            next_job_id: 1,
        };

        let hello = CMsgClientHello {
            protocol_version: Some(CLIENT_PROTOCOL_VERSION),
        };
        let packet = proto_envelope::encode(
            K_EMSG_CLIENT_HELLO,
            &CMsgProtoBufHeader::default(),
            &hello.encode_to_vec(),
        );
        connection.send_encrypted(&packet).await?;

        Ok(connection)
    }

    pub fn next_job_id(&mut self) -> u64 {
        let id = self.next_job_id;
        self.next_job_id += 1;
        id
    }

    pub async fn send_encrypted(&mut self, payload: &[u8]) -> Result<(), FramingError> {
        match (&mut self.transport, &self.session_key) {
            (Transport::Tcp(stream), Some(key)) => {
                let ciphertext = steam_crypto::encrypt(payload, key);
                framing::write_packet(stream, &ciphertext).await
            }
            (Transport::WebSocket(ws), _) => ws
                .send(WsMessage::Binary(payload.to_vec()))
                .await
                .map_err(FramingError::WebSocket),
            (Transport::Tcp(_), None) => {
                unreachable!("a Tcp transport always has a session key - set together in connect()")
            }
        }
    }

    pub async fn recv_decrypted(&mut self) -> Result<Vec<u8>, RecvError> {
        match (&mut self.transport, &self.session_key) {
            (Transport::Tcp(stream), Some(key)) => {
                let ciphertext = framing::read_packet(stream).await?;
                Ok(steam_crypto::decrypt(&ciphertext, key)?)
            }
            (Transport::WebSocket(ws), _) => loop {
                match ws.next().await {
                    Some(Ok(WsMessage::Binary(bytes))) => return Ok(bytes),

                    Some(Ok(WsMessage::Ping(_) | WsMessage::Pong(_) | WsMessage::Text(_) | WsMessage::Frame(_))) => {
                        continue
                    }
                    Some(Ok(WsMessage::Close(frame))) => {
                        return Err(RecvError::WebSocketClosed {
                            reason: frame.map(|f| f.to_string()),
                        })
                    }
                    Some(Err(e)) => return Err(RecvError::WebSocket(e)),
                    None => return Err(RecvError::WebSocketClosed { reason: None }),
                }
            },
            (Transport::Tcp(_), None) => {
                unreachable!("a Tcp transport always has a session key - set together in connect()")
            }
        }
    }

    pub async fn call_service_method_unauthed<Req, Resp>(
        &mut self,
        job_name: &str,
        request: &Req,
    ) -> Result<Resp, ServiceMethodError>
    where
        Req: Message,
        Resp: Message + Default,
    {
        let job_id = self.next_job_id;
        self.next_job_id += 1;

        let header = CMsgProtoBufHeader {
            jobid_source: Some(job_id),
            jobid_target: Some(u64::MAX),
            target_job_name: Some(job_name.to_string()),
            ..Default::default()
        };

        let body = request.encode_to_vec();
        let packet = proto_envelope::encode(
            K_EMSG_SERVICE_METHOD_CALL_FROM_CLIENT_NON_AUTHED,
            &header,
            &body,
        );
        let wait = async {
            self.send_encrypted(&packet).await?;

            let mut unwrapped: std::collections::VecDeque<Vec<u8>> = std::collections::VecDeque::new();

            loop {
                let payload = match unwrapped.pop_front() {
                    Some(payload) => payload,
                    None => self.recv_decrypted().await?,
                };
                let envelope = match proto_envelope::decode(&payload) {
                    Ok(envelope) => envelope,

                    Err(EnvelopeError::NotProtobuf { .. }) => continue,
                    Err(e) => return Err(e.into()),
                };

                if envelope.emsg == K_EMSG_MULTI {
                    let multi_msg = CMsgMulti::decode(envelope.body)?;
                    let sub_packets = crate::multi::unwrap(
                        &multi_msg.message_body.unwrap_or_default(),
                        multi_msg.size_unzipped.unwrap_or(0),
                    )?;
                    for sub in sub_packets.into_iter().rev() {
                        unwrapped.push_front(sub);
                    }
                    continue;
                }

                if envelope.header.jobid_target != Some(job_id) {

                    continue;
                }
                if envelope.emsg != K_EMSG_SERVICE_METHOD_RESPONSE {
                    return Err(ServiceMethodError::UnexpectedReply { got: envelope.emsg });
                }

                let eresult = envelope.header.eresult.unwrap_or(crate::emsg::K_ERESULT_OK as i32);
                if eresult != crate::emsg::K_ERESULT_OK as i32 {
                    return Err(ServiceMethodError::Failed {
                        job_name: job_name.to_string(),
                        eresult,
                        error_message: envelope.header.error_message.clone(),
                    });
                }

                return Ok(Resp::decode(envelope.body)?);
            }
        };
        match tokio::time::timeout(SERVICE_METHOD_TIMEOUT, wait).await {
            Ok(result) => result,
            Err(_) => Err(ServiceMethodError::Timeout),
        }
    }
}

async fn open_websocket(
    url: &str,
    config: &NetworkConfig,
) -> Result<WebSocketStream<MaybeTlsStream<TcpStream>>, ConnectError> {
    let Some(proxy) = config.proxy.as_ref() else {
        let (stream, _response) = tokio_tungstenite::connect_async(url).await?;
        return Ok(stream);
    };
    let (host, port) = split_ws_url(url).ok_or_else(|| ConnectError::BadUrl(url.to_string()))?;

    let resolved = network::resolve_for_direct_check(&host, port).await;
    let direct_ip = resolved
        .as_ref()
        .and_then(|ips| ips.iter().copied().find(|ip| config.skips_proxy(*ip)));
    let stream = match direct_ip {
        Some(ip) => {
            let target = if host.contains(':') {
                format!("[{host}]:{port}")
            } else {
                format!("{host}:{port}")
            };
            let stream = TcpStream::connect(SocketAddr::new(ip, port))
                .await
                .map_err(|source| DialError::Connect { target, source })?;
            stream.set_nodelay(true).ok();
            stream
        }
        None => {
            let first = resolved.as_ref().and_then(|ips| ips.first().copied());
            network::dial_proxy(proxy, &host, port, first).await?
        }
    };
    let (stream, _response) =
        tokio_tungstenite::client_async_tls_with_config(url, stream, None, None).await?;
    Ok(stream)
}

fn split_ws_url(url: &str) -> Option<(String, u16)> {
    let (scheme, rest) = url.split_once("://")?;
    let default_port = match scheme.to_ascii_lowercase().as_str() {
        "wss" => 443,
        "ws" => 80,
        _ => return None,
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    let (host, port) = if let Some(after_bracket) = authority.strip_prefix('[') {
        let end = after_bracket.find(']')?;
        let host = &after_bracket[..end];
        let tail = &after_bracket[end + 1..];
        let port = match tail.strip_prefix(':') {
            Some(port) => port.parse().ok()?,
            None if tail.is_empty() => default_port,
            None => return None,
        };
        (host.to_string(), port)
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if host.contains(':') {
            return None;
        }
        (host.to_string(), port.parse().ok()?)
    } else {
        (authority.to_string(), default_port)
    };
    if host.is_empty() {
        return None;
    }
    Some((host, port))
}

#[derive(Debug, Error)]
pub enum RecvError {
    #[error(transparent)]
    Framing(#[from] FramingError),
    #[error(transparent)]
    Decrypt(#[from] steam_crypto::symmetric::SymmetricError),
    #[error(transparent)]
    WebSocket(#[from] tokio_tungstenite::tungstenite::Error),
    #[error("the websocket connection closed{}", reason.as_deref().map(|r| format!(": {r}")).unwrap_or_default())]
    WebSocketClosed { reason: Option<String> },
}

#[derive(Debug, Error)]
pub enum ServiceMethodError {
    #[error(transparent)]
    Send(#[from] FramingError),
    #[error(transparent)]
    Recv(#[from] RecvError),
    #[error(transparent)]
    Envelope(#[from] EnvelopeError),
    #[error("server replied with EMsg {got}, expected ServiceMethodResponse ({K_EMSG_SERVICE_METHOD_RESPONSE})")]
    UnexpectedReply { got: u32 },
    #[error(transparent)]
    Multi(#[from] crate::multi::MultiError),
    #[error("{job_name} failed: EResult {eresult}{}", error_message.as_deref().map(|m| format!(" ({m})")).unwrap_or_default())]
    Failed {
        job_name: String,
        eresult: i32,
        error_message: Option<String>,
    },
    #[error("decoding the response failed: {0}")]
    Decode(#[from] prost::DecodeError),
    #[error("Steam did not answer in time")]
    Timeout,
}
