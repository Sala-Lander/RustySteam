//! A connection to one CM server, over either of two completely different
//! transports - see `cm_list` module docs for why the websocket one is the
//! one to prefer:
//!
//! - **Plain TCP** (`connect`): opens a raw socket and performs this
//!   crate's own channel-encryption handshake (RSA-wrapped AES session
//!   key), then exchanges encrypted, `VT01`-length-framed packets
//!   ([`crate::framing`]).
//! - **WebSocket** (`connect_websocket`): opens a `wss://` connection
//!   (TLS via `tokio-tungstenite`) and sends/receives each message as one
//!   whole binary WebSocket frame - **no** channel-encryption handshake
//!   and **no** `VT01` framing on top, since the WebSocket frame boundary
//!   already delimits one message and TLS already secures the transport.
//!   Confirmed against two independent, actively maintained open-source
//!   Rust Steam clients - `steam-vent`'s `transport/websocket.rs` (its own
//!   doc comment: outgoing data is wrapped as `WsMessage::binary(msg)`
//!   *unchanged*, no length prefix, no magic bytes) and its
//!   `connection/raw.rs` (the very first message it sends after the
//!   websocket connects is `CMsgClientHello`, with no RSA/AES step
//!   anywhere in between) - and `vapour-protocol`'s `connection.rs` (its
//!   websocket path never touches `steam_crypto`-equivalent code at all).
//!
//! Both produce the same [`CmConnection`], and every method above the
//! transport layer (`send_encrypted`, `recv_decrypted`,
//! `call_service_method_unauthed`, and everything steam-session/steam-auth
//! build on top) works identically regardless of which one was used to
//! connect - callers don't need to know or care which transport they got,
//! other than picking which `connect*` function to call in the first
//! place.

use std::net::SocketAddr;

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
use crate::proto_envelope::{self, EnvelopeError};

/// The universe this connection reported it's in. Over plain TCP this comes
/// from the server's own `ChannelEncryptRequest`; the websocket gateway
/// skips that handshake entirely (see module docs), so a websocket
/// connection always reports this value instead - `k_EUniversePublic`, the
/// only universe the real, public Steam network uses (and the only one
/// this whole project targets - see steam-crypto's hardcoded "Public"
/// universe RSA key from phase 2).
pub const K_EUNIVERSE_PUBLIC_ASSUMED_FOR_WEBSOCKET: u32 = 1;

/// `CMsgClientHello.protocol_version` / `CMsgClientLogon.protocol_version` -
/// the same fixed protocol constant (SteamKit's `MsgClientLogon.CurrentProtocol`).
/// Duplicated here (steam-session has its own copy for the logon message)
/// because this crate can't depend on steam-session.
const CLIENT_PROTOCOL_VERSION: u32 = 65580;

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
}

/// The underlying transport a [`CmConnection`] was opened over - see this
/// module's doc comment for how the two differ.
enum Transport {
    Tcp(TcpStream),
    // Boxed: a WebSocketStream is ~1.4KB, more than 30x TcpStream's size,
    // which would otherwise make every CmConnection pay for the websocket
    // case's size even over plain TCP (clippy::large_enum_variant).
    WebSocket(Box<WebSocketStream<MaybeTlsStream<TcpStream>>>),
}

/// An established connection to a CM server, over either transport.
pub struct CmConnection {
    transport: Transport,
    /// `Some` for a TCP connection (the AES session key from the
    /// channel-encryption handshake); `None` for a websocket connection,
    /// which never performs that handshake and relies on the websocket's
    /// own TLS instead - see module docs.
    session_key: Option<[u8; steam_crypto::symmetric::KEY_LEN]>,
    /// The universe this connection is in - from the server's
    /// `ChannelEncryptRequest` for TCP, or
    /// [`K_EUNIVERSE_PUBLIC_ASSUMED_FOR_WEBSOCKET`] for websocket (see that
    /// constant's docs). Callers building CMsgClientLogon et al. need this.
    pub universe: u32,
    next_job_id: u64,
}

impl std::fmt::Debug for CmConnection {
    // Hand-written so the session key is never accidentally printed/logged.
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
    /// Connect to `addr` over plain TCP and run the full channel-encryption
    /// handshake. Still works as a protocol, but
    /// [`connect_websocket`](Self::connect_websocket) is the one to prefer
    /// for a real login attempt - see this module's and `cm_list`'s doc
    /// comments for why.
    pub async fn connect(addr: SocketAddr) -> Result<Self, ConnectError> {
        let mut stream = TcpStream::connect(addr).await?;
        stream.set_nodelay(true).ok();

        // 1. The server opens with ChannelEncryptRequest, unprompted.
        let packet = framing::read_packet(&mut stream).await?;
        let header =
            MsgHeader::decode(&packet).ok_or(ConnectError::TruncatedHeader)?;
        if header.emsg != K_EMSG_CHANNEL_ENCRYPT_REQUEST {
            return Err(ConnectError::UnexpectedFirstMessage { got: header.emsg });
        }
        let request = ChannelEncryptRequest::decode(&packet[crate::header::HEADER_LEN..])?;

        // 2. Generate a session key, RSA-encrypt it under the universe's
        //    public key, and send it back.
        let universe_key = steam_crypto::public_universe_key()?;
        let session = steam_crypto::generate_session_key(&universe_key)?;

        let response = ChannelEncryptResponse {
            protocol_version: request.protocol_version,
            encrypted_key: &session.encrypted,
        };
        let mut response_packet = MsgHeader::new(K_EMSG_CHANNEL_ENCRYPT_RESPONSE).encode().to_vec();
        response_packet.extend_from_slice(&response.encode());
        framing::write_packet(&mut stream, &response_packet).await?;

        // 3. The server confirms (or rejects) the handshake.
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

    /// Connect to a CM websocket gateway at `url` (a `wss://.../cmsocket/`
    /// URL, as returned by [`crate::cm_list::discover_cm_websocket_servers`]).
    /// No channel-encryption handshake runs - see this module's doc comment
    /// for why that's correct, not a gap. `CMsgClientHello` is sent right
    /// away instead, before the connection is handed back to the caller.
    pub async fn connect_websocket(url: &str) -> Result<Self, ConnectError> {
        let (ws_stream, _response) = tokio_tungstenite::connect_async(url).await?;
        let mut connection = Self {
            transport: Transport::WebSocket(Box::new(ws_stream)),
            session_key: None,
            universe: K_EUNIVERSE_PUBLIC_ASSUMED_FOR_WEBSOCKET,
            next_job_id: 1,
        };

        // Confirmed against steam-vent's connection/raw.rs (see module docs):
        // a websocket CM connection has no channel-encryption handshake to
        // mark the start of a real client session, so CMsgClientHello takes
        // its place - sent immediately, before any service-method call.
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

    /// Hand out a fresh job id, unique for the lifetime of this connection.
    /// Used by callers (steam-session) that need to correlate requests and
    /// replies for message pairs this crate doesn't know about itself.
    pub fn next_job_id(&mut self) -> u64 {
        let id = self.next_job_id;
        self.next_job_id += 1;
        id
    }

    /// Send `payload` as one message - AES-encrypted and `VT01`-framed over
    /// TCP, or as one raw binary websocket frame (already TLS-secured)
    /// over websocket. Despite the name (kept for API stability - every
    /// caller above this crate uses it unchanged regardless of transport),
    /// "encrypted" only literally applies to the TCP case; see module docs.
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

    /// Receive one message - decrypted from a `VT01`-framed TCP packet, or
    /// read as one binary websocket frame. See [`send_encrypted`](Self::send_encrypted)
    /// for why the name still applies to both.
    pub async fn recv_decrypted(&mut self) -> Result<Vec<u8>, RecvError> {
        match (&mut self.transport, &self.session_key) {
            (Transport::Tcp(stream), Some(key)) => {
                let ciphertext = framing::read_packet(stream).await?;
                Ok(steam_crypto::decrypt(&ciphertext, key)?)
            }
            (Transport::WebSocket(ws), _) => loop {
                match ws.next().await {
                    Some(Ok(WsMessage::Binary(bytes))) => return Ok(bytes),
                    // Control frames and stray text frames carry no CM
                    // message - tungstenite already answers Ping with Pong
                    // internally, so these just mean "nothing for us yet".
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

    /// Call a "service method" that doesn't require an established login
    /// session - the mechanism the whole credentials/Steam Guard auth flow
    /// rides on (`job_name` looks like `"Authentication.BeginAuthSessionViaCredentials#1"`,
    /// matching the `service`/`rpc` names in the relevant `.proto` file).
    ///
    /// Blocks until the matching reply arrives, identified by `jobid_target`
    /// echoing back the job id this call sent. Replies can arrive wrapped in
    /// a `CMsgMulti` (seen live on unauthenticated auth calls); those are
    /// unwrapped and each sub-message is checked in turn. Any other message
    /// received in the meantime is currently dropped - fine while all we're
    /// doing is this call-and-wait-for-one-reply pattern, but a client
    /// juggling several concurrent jobs or unsolicited server pushes will
    /// need a proper dispatcher in a later phase.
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

        // Same header shape `steam-cm-protocol` (the crate steamie uses)
        // sends: job id, jobid_target = NO_JOB_ID (u64::MAX), and the method
        // name. realm/steamid stay unset for an unauthenticated call.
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
        self.send_encrypted(&packet).await?;

        // Sub-packets unwrapped from a CMsgMulti go to the front of this
        // queue and are checked before reading the next wire message; a
        // Multi can even contain another Multi.
        let mut unwrapped: std::collections::VecDeque<Vec<u8>> = std::collections::VecDeque::new();

        loop {
            let payload = match unwrapped.pop_front() {
                Some(payload) => payload,
                None => self.recv_decrypted().await?,
            };
            let envelope = match proto_envelope::decode(&payload) {
                Ok(envelope) => envelope,
                // Old struct-format pushes (no protobuf flag) are not
                // replies to this call - skip them rather than aborting.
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
                // Not our reply (or a message with no job id at all) - keep
                // waiting for the one we're actually after.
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
    }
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
}
