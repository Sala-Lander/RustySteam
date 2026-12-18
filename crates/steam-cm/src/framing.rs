//! Wire framing for every CM packet, from the handshake onward: a 4-byte
//! little-endian length, a 4-byte `VT01` magic marker, then that many bytes
//! of payload (which, once the channel is encrypted, is itself the
//! AES-encrypted blob - framing never changes, only the payload's
//! encryption status does).

use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const MAGIC: &[u8; 4] = b"VT01";

/// Sanity cap so a corrupted or malicious length prefix can't make us try to
/// allocate an unbounded buffer. Real CM payloads are nowhere near this.
const MAX_PACKET_LEN: u32 = 64 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum FramingError {
    #[error("i/o error reading or writing a framed packet: {0}")]
    Io(#[from] std::io::Error),
    #[error("packet magic was {found:?}, expected {MAGIC:?}")]
    BadMagic { found: [u8; 4] },
    #[error("packet length {0} exceeds the {MAX_PACKET_LEN}-byte sanity limit")]
    TooLarge(u32),
    /// A websocket connection's equivalent of the two errors above - this
    /// type otherwise only applies to TCP framing, but is reused here
    /// (rather than introducing a second, near-identical error type) since
    /// every caller above `steam-cm` already matches on `FramingError`
    /// through `#[from]` and doesn't need to care which transport produced
    /// the failure.
    #[error("websocket error sending/receiving a CM message: {0}")]
    WebSocket(#[from] tokio_tungstenite::tungstenite::Error),
}

/// Read one framed packet's payload from `stream`.
pub async fn read_packet<S: AsyncRead + Unpin>(stream: &mut S) -> Result<Vec<u8>, FramingError> {
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf).await?;
    let len = u32::from_le_bytes(len_buf);
    if len > MAX_PACKET_LEN {
        return Err(FramingError::TooLarge(len));
    }

    let mut magic_buf = [0u8; 4];
    stream.read_exact(&mut magic_buf).await?;
    if &magic_buf != MAGIC {
        return Err(FramingError::BadMagic { found: magic_buf });
    }

    let mut payload = vec![0u8; len as usize];
    stream.read_exact(&mut payload).await?;
    Ok(payload)
}

/// Write one framed packet containing `payload` to `stream`.
pub async fn write_packet<S: AsyncWrite + Unpin>(
    stream: &mut S,
    payload: &[u8],
) -> Result<(), FramingError> {
    let len = u32::try_from(payload.len()).map_err(|_| FramingError::TooLarge(u32::MAX))?;
    stream.write_all(&len.to_le_bytes()).await?;
    stream.write_all(MAGIC).await?;
    stream.write_all(payload).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn roundtrips_over_a_duplex_stream() {
        let (mut a, mut b) = tokio::io::duplex(1024);

        write_packet(&mut a, b"hello CM").await.unwrap();
        let received = read_packet(&mut b).await.unwrap();
        assert_eq!(received, b"hello CM");
    }

    #[tokio::test]
    async fn rejects_wrong_magic() {
        let (mut a, mut b) = tokio::io::duplex(1024);
        // Hand-roll a frame with a bad magic value.
        a.write_all(&8u32.to_le_bytes()).await.unwrap();
        a.write_all(b"XXXXdata").await.unwrap();

        let err = read_packet(&mut b).await.unwrap_err();
        assert!(matches!(err, FramingError::BadMagic { .. }));
    }
}
