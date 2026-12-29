use thiserror::Error;

#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("message body too short: got {got} bytes, need at least {need}")]
    TooShort { got: usize, need: usize },
}

#[derive(Debug, Clone)]
pub struct ChannelEncryptRequest {
    pub protocol_version: u32,
    pub universe: u32,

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
        body.extend_from_slice(&0u32.to_le_bytes());
        body
    }
}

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
        body.extend_from_slice(&2u32.to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes());
        body.extend_from_slice(&[0xAAu8; 16]);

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
