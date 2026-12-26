//! The three channel-encryption messages. Unlike every other CM message,
//! these are **not** protobuf - the channel isn't established yet, so the
//! protocol falls back to plain, fixed-layout binary structs. All integers
//! are little-endian.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("message body too short: got {got} bytes, need at least {need}")]
    TooShort { got: usize, need: usize },
}

/// Sent by the server, unprompted, right after the TCP connection opens.
#[derive(Debug, Clone)]
pub struct ChannelEncryptRequest {
    pub protocol_version: u32,
    pub universe: u32,
    /// Present on protocol_version >= 1 (every server in practice). Kept as
    /// opaque bytes - the handshake doesn't need to interpret it, only the
    /// server does.
    pub nonce: Vec<u8>,
}

impl ChannelEncryptRequest {
    pub fn decode(body: &[u8]) -> Result<Self, DecodeError> {
        if body.len() < 8 {
            return Err(DecodeError::TooShort {
                got: body.len(),
                need: 8,
            });
        }
        Ok(Self {
            protocol_version: u32::from_le_bytes([body[0], body[1], body[2], body[3]]),
            universe: u32::from_le_bytes([body[4], body[5], body[6], body[7]]),
            nonce: body[8..].to_vec(),
        })
    }
}

/// Sent by the client in reply: the AES session key, RSA-encrypted under the
/// universe's public key, plus a CRC-32 of that ciphertext so the server can
/// detect transport corruption before even trying to decrypt it.
pub struct ChannelEncryptResponse<'a> {
    pub protocol_version: u32,
    pub encrypted_key: &'a [u8],
}

impl ChannelEncryptResponse<'_> {
    pub fn encode(&self) -> Vec<u8> {
        let key_crc = crc32fast::hash(self.encrypted_key);

        let mut body = Vec::with_capacity(16 + self.encrypted_key.len());
        body.extend_from_slice(&self.protocol_version.to_le_bytes());
        body.extend_from_slice(&(self.encrypted_key.len() as u32).to_le_bytes());
        body.extend_from_slice(self.encrypted_key);
        body.extend_from_slice(&key_crc.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes()); // trailing reserved field, always zero
        body
    }
}

/// Sent by the server after it has verified and decrypted the session key.
#[derive(Debug, Clone, Copy)]
pub struct ChannelEncryptResult {
    pub result: u32,
}

impl ChannelEncryptResult {
    pub fn decode(body: &[u8]) -> Result<Self, DecodeError> {
        if body.len() < 4 {
            return Err(DecodeError::TooShort {
                got: body.len(),
                need: 4,
            });
        }
        Ok(Self {
            result: u32::from_le_bytes([body[0], body[1], body[2], body[3]]),
        })
    }

    pub fn is_ok(&self) -> bool {
        self.result == crate::emsg::K_ERESULT_OK
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_decodes_protocol_universe_and_nonce() {
        let mut body = Vec::new();
        body.extend_from_slice(&2u32.to_le_bytes()); // protocol_version
        body.extend_from_slice(&1u32.to_le_bytes()); // universe (k_EUniversePublic)
        body.extend_from_slice(&[0xAAu8; 16]); // nonce

        let req = ChannelEncryptRequest::decode(&body).unwrap();
        assert_eq!(req.protocol_version, 2);
        assert_eq!(req.universe, 1);
        assert_eq!(req.nonce, vec![0xAAu8; 16]);
    }

    #[test]
    fn response_encodes_protocol_key_and_matching_crc() {
        let encrypted_key = vec![0x01, 0x02, 0x03, 0x04];
        let response = ChannelEncryptResponse {
            protocol_version: 2,
            encrypted_key: &encrypted_key,
        };
        let body = response.encode();

        // protocol_version(4) + key_len(4) + key(4) + crc(4) + zero(4) = 20
        assert_eq!(body.len(), 20);
        assert_eq!(&body[0..4], &2u32.to_le_bytes());
        assert_eq!(&body[4..8], &4u32.to_le_bytes());
        assert_eq!(&body[8..12], encrypted_key.as_slice());
        assert_eq!(&body[12..16], &crc32fast::hash(&encrypted_key).to_le_bytes());
        assert_eq!(&body[16..20], &0u32.to_le_bytes());
    }

    #[test]
    fn result_ok_is_recognised() {
        let result = ChannelEncryptResult::decode(&1u32.to_le_bytes()).unwrap();
        assert!(result.is_ok());

        let failure = ChannelEncryptResult::decode(&2u32.to_le_bytes()).unwrap();
        assert!(!failure.is_ok());
    }
}
