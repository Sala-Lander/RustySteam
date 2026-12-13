//! A connection to one CM server: opens the TCP socket, performs the
//! channel-encryption handshake, and afterwards exchanges encrypted,
//! length-framed packets.

use std::net::SocketAddr;

use thiserror::Error;
use tokio::net::TcpStream;

use crate::emsg::{
    K_EMSG_CHANNEL_ENCRYPT_REQUEST, K_EMSG_CHANNEL_ENCRYPT_RESPONSE, K_EMSG_CHANNEL_ENCRYPT_RESULT,
};
use crate::framing::{self, FramingError};
use crate::handshake_messages::{ChannelEncryptRequest, ChannelEncryptResponse, ChannelEncryptResult};
use crate::header::MsgHeader;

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
}

/// An established, encrypted connection to a CM server.
pub struct CmConnection {
    stream: TcpStream,
    session_key: [u8; steam_crypto::symmetric::KEY_LEN],
    /// The universe advertised in the server's ChannelEncryptRequest
    /// (`k_EUniversePublic` for the real Steam network). Callers building
    /// CMsgClientLogon et al. in a later phase need this.
    pub universe: u32,
}

impl std::fmt::Debug for CmConnection {
    // Hand-written so the session key is never accidentally printed/logged.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CmConnection")
            .field("peer_addr", &self.stream.peer_addr().ok())
            .field("universe", &self.universe)
            .field("session_key", &"<redacted>")
            .finish()
    }
}

impl CmConnection {
    /// Connect to `addr` and run the full channel-encryption handshake.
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
            stream,
            session_key: session.plaintext,
            universe: request.universe,
        })
    }

    /// Encrypt `payload` and send it as one framed packet.
    pub async fn send_encrypted(&mut self, payload: &[u8]) -> Result<(), FramingError> {
        let ciphertext = steam_crypto::encrypt(payload, &self.session_key);
        framing::write_packet(&mut self.stream, &ciphertext).await
    }

    /// Receive one framed packet and decrypt it.
    pub async fn recv_decrypted(&mut self) -> Result<Vec<u8>, RecvError> {
        let ciphertext = framing::read_packet(&mut self.stream).await?;
        Ok(steam_crypto::decrypt(&ciphertext, &self.session_key)?)
    }
}

#[derive(Debug, Error)]
pub enum RecvError {
    #[error(transparent)]
    Framing(#[from] FramingError),
    #[error(transparent)]
    Decrypt(#[from] steam_crypto::symmetric::SymmetricError),
}
