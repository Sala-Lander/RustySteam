//! The basic (non-"extended") 20-byte message header Steam uses for every CM
//! packet before a job system / routing is in play - which is exactly the
//! case for the three channel-encryption messages this crate handles.
//! Regular protobuf client messages use a different, longer header; that's
//! out of scope here and lands with the auth/session phase that builds on
//! top of this crate.

pub const HEADER_LEN: usize = 20;

/// No job is associated with a channel-encryption message, so both job ids
/// are always this sentinel.
pub const NO_JOB_ID: u64 = u64::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgHeader {
    pub emsg: u32,
    pub target_job_id: u64,
    pub source_job_id: u64,
}

impl MsgHeader {
    pub fn new(emsg: u32) -> Self {
        Self {
            emsg,
            target_job_id: NO_JOB_ID,
            source_job_id: NO_JOB_ID,
        }
    }

    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut buf = [0u8; HEADER_LEN];
        buf[0..4].copy_from_slice(&self.emsg.to_le_bytes());
        buf[4..12].copy_from_slice(&self.target_job_id.to_le_bytes());
        buf[12..20].copy_from_slice(&self.source_job_id.to_le_bytes());
        buf
    }

    pub fn decode(buf: &[u8]) -> Option<Self> {
        if buf.len() < HEADER_LEN {
            return None;
        }
        Some(Self {
            emsg: u32::from_le_bytes(buf[0..4].try_into().ok()?),
            target_job_id: u64::from_le_bytes(buf[4..12].try_into().ok()?),
            source_job_id: u64::from_le_bytes(buf[12..20].try_into().ok()?),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips() {
        let header = MsgHeader::new(1303);
        let encoded = header.encode();
        assert_eq!(encoded.len(), HEADER_LEN);
        let decoded = MsgHeader::decode(&encoded).unwrap();
        assert_eq!(decoded, header);
        assert_eq!(decoded.target_job_id, NO_JOB_ID);
    }
}
