use std::io::Read;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum MultiError {
    #[error("decompressing the gzipped Multi body failed: {0}")]
    Gzip(#[from] std::io::Error),
    #[error("Multi body was truncated (expected a 4-byte length prefix)")]
    TruncatedLength,
    #[error("Multi body was truncated (declared sub-message length {declared}, only {available} bytes left)")]
    TruncatedSubMessage { declared: u32, available: usize },

    #[error("Multi body decompresses past the size limit")]
    TooLarge,
}

const MAX_UNZIPPED: usize = 64 * 1024 * 1024;

pub fn unwrap(message_body: &[u8], size_unzipped: u32) -> Result<Vec<Vec<u8>>, MultiError> {
    let decompressed;
    let data: &[u8] = if size_unzipped > 0 {

        if size_unzipped as usize > MAX_UNZIPPED {
            return Err(MultiError::TooLarge);
        }
        let mut out = Vec::with_capacity((size_unzipped as usize).min(256 * 1024));
        let mut limited = flate2::read::GzDecoder::new(message_body).take(MAX_UNZIPPED as u64 + 1);
        limited.read_to_end(&mut out)?;
        if out.len() > MAX_UNZIPPED {
            return Err(MultiError::TooLarge);
        }
        decompressed = out;
        &decompressed
    } else {
        message_body
    };

    let mut messages = Vec::new();
    let mut offset = 0usize;
    while offset < data.len() {
        let remaining = &data[offset..];
        if remaining.len() < 4 {
            return Err(MultiError::TruncatedLength);
        }
        let len = u32::from_le_bytes([remaining[0], remaining[1], remaining[2], remaining[3]]);
        let body_start = offset + 4;
        let Some(body_end) = body_start.checked_add(len as usize) else {
            return Err(MultiError::TruncatedSubMessage {
                declared: len,
                available: data.len() - body_start,
            });
        };
        if body_end > data.len() {
            return Err(MultiError::TruncatedSubMessage {
                declared: len,
                available: data.len() - body_start,
            });
        }
        messages.push(data[body_start..body_end].to_vec());
        offset = body_end;
    }

    Ok(messages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn frame(messages: &[&[u8]]) -> Vec<u8> {
        let mut buf = Vec::new();
        for m in messages {
            buf.extend_from_slice(&(m.len() as u32).to_le_bytes());
            buf.extend_from_slice(m);
        }
        buf
    }

    #[test]
    fn unwraps_uncompressed_submessages() {
        let body = frame(&[b"hello", b"world!"]);
        let out = unwrap(&body, 0).unwrap();
        assert_eq!(out, vec![b"hello".to_vec(), b"world!".to_vec()]);
    }

    #[test]
    fn unwraps_gzip_compressed_submessages() {
        let plain = frame(&[b"a", b"bb", b"ccc"]);
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&plain).unwrap();
        let compressed = encoder.finish().unwrap();

        let out = unwrap(&compressed, plain.len() as u32).unwrap();
        assert_eq!(out, vec![b"a".to_vec(), b"bb".to_vec(), b"ccc".to_vec()]);
    }

    #[test]
    fn rejects_truncated_submessage() {
        let mut body = frame(&[b"hello"]);
        body.truncate(body.len() - 1);
        assert!(matches!(
            unwrap(&body, 0),
            Err(MultiError::TruncatedSubMessage { .. })
        ));
    }
}

#[cfg(test)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn unwrap_never_panics(body in prop::collection::vec(any::<u8>(), 0..256)) {
            let _ = unwrap(&body, 0);
            let _ = unwrap(&body, 1024);
        }

        #[test]
        fn a_huge_declared_size_is_refused_before_allocating(size in (MAX_UNZIPPED as u32 + 1)..=u32::MAX) {
            let body = [0u8; 8];
            prop_assert!(matches!(unwrap(&body, size), Err(MultiError::TooLarge)));
        }
    }
}
