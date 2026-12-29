use prost::Message;
use steam_protos::CMsgProtoBufHeader;
use thiserror::Error;

use crate::emsg::PROTO_MASK;

const PREFIX_LEN: usize = 8;

#[derive(Debug, Error)]
pub enum EnvelopeError {
    #[error("message is only {got} bytes, need at least the {PREFIX_LEN}-byte prefix")]
    TooShortForPrefix { got: usize },
    #[error("message type 0x{kind:08x} does not have the protobuf flag (0x{PROTO_MASK:08x}) set")]
    NotProtobuf { kind: u32 },
    #[error("header_len {header_len} exceeds the message's remaining {remaining} bytes")]
    HeaderOverrun { header_len: usize, remaining: usize },
    #[error("decoding CMsgProtoBufHeader failed: {0}")]
    HeaderDecode(#[from] prost::DecodeError),
}

pub fn encode(emsg: u32, header: &CMsgProtoBufHeader, body: &[u8]) -> Vec<u8> {
    let header_bytes = header.encode_to_vec();
    let kind = emsg | PROTO_MASK;

    let mut out = Vec::with_capacity(PREFIX_LEN + header_bytes.len() + body.len());
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(&(header_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&header_bytes);
    out.extend_from_slice(body);
    out
}

#[derive(Debug)]
pub struct DecodedEnvelope<'a> {
    pub emsg: u32,
    pub header: CMsgProtoBufHeader,
    pub body: &'a [u8],
}

pub fn decode(payload: &[u8]) -> Result<DecodedEnvelope<'_>, EnvelopeError> {
    if payload.len() < PREFIX_LEN {
        return Err(EnvelopeError::TooShortForPrefix { got: payload.len() });
    }
    let kind = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
    if kind & PROTO_MASK == 0 {
        return Err(EnvelopeError::NotProtobuf { kind });
    }
    let emsg = kind & !PROTO_MASK;

    let header_len = u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]) as usize;
    let remaining = payload.len() - PREFIX_LEN;
    if header_len > remaining {
        return Err(EnvelopeError::HeaderOverrun { header_len, remaining });
    }

    let header_bytes = &payload[PREFIX_LEN..PREFIX_LEN + header_len];
    let header = CMsgProtoBufHeader::decode(header_bytes)?;
    let body = &payload[PREFIX_LEN + header_len..];

    Ok(DecodedEnvelope { emsg, header, body })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_header_and_body() {
        let header = CMsgProtoBufHeader {
            jobid_source: Some(42),
            target_job_name: Some("Authentication.BeginAuthSessionViaCredentials#1".into()),
            ..Default::default()
        };

        let body = b"pretend this is a serialized request".to_vec();
        let packet = encode(crate::emsg::K_EMSG_SERVICE_METHOD_CALL_FROM_CLIENT_NON_AUTHED, &header, &body);

        let decoded = decode(&packet).unwrap();
        assert_eq!(
            decoded.emsg,
            crate::emsg::K_EMSG_SERVICE_METHOD_CALL_FROM_CLIENT_NON_AUTHED
        );
        assert_eq!(decoded.header.jobid_source, Some(42));
        assert_eq!(
            decoded.header.target_job_name.as_deref(),
            Some("Authentication.BeginAuthSessionViaCredentials#1")
        );
        assert_eq!(decoded.body, body.as_slice());
    }

    #[test]
    fn rejects_non_protobuf_kind() {
        let mut packet = vec![0u8; 8];
        packet[0..4].copy_from_slice(&crate::emsg::K_EMSG_CHANNEL_ENCRYPT_REQUEST.to_le_bytes());
        let err = decode(&packet).unwrap_err();
        assert!(matches!(err, EnvelopeError::NotProtobuf { .. }));
    }
}

#[cfg(test)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn encode_then_decode_gives_the_same_message(
            emsg in any::<u32>(),
            job in any::<Option<u64>>(),
            target in any::<Option<String>>(),
            body in prop::collection::vec(any::<u8>(), 0..256),
        ) {
            let emsg = emsg & !PROTO_MASK;
            let header = CMsgProtoBufHeader {
                jobid_source: job,
                target_job_name: target.clone(),
                ..Default::default()
            };
            let packet = encode(emsg, &header, &body);
            let decoded = decode(&packet).unwrap();
            prop_assert_eq!(decoded.emsg, emsg);
            prop_assert_eq!(decoded.header.jobid_source, job);
            prop_assert_eq!(decoded.header.target_job_name, target);
            prop_assert_eq!(decoded.body, body.as_slice());
        }

        #[test]
        fn decode_never_panics(packet in prop::collection::vec(any::<u8>(), 0..512)) {
            let _ = decode(&packet);
        }
    }
}
