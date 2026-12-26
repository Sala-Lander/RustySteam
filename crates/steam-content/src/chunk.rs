//! Downloading, decrypting, decompressing, and verifying one depot chunk.
//!
//! Order confirmed against SteamKit2's `Steam/CDN/DepotChunk.cs`:
//! 1. decrypt with the depot's AES key (same ECB-IV-prepend + CBC-PKCS7
//!    scheme as everywhere else in this client - `steam_crypto::decrypt`);
//! 2. decompress, based on the first bytes' magic;
//! 3. verify against the manifest's chunk `crc` field - which, despite the
//!    name, is actually this crate's [`crate::adler32`] (Valve's seed-0
//!    variant), not a CRC32.

use std::io::{Cursor, Read};

use thiserror::Error;

use crate::adler32;
use crate::cdn_directory;
use steam_protos::CContentServerDirectoryServerInfo;

#[derive(Debug, Error)]
pub enum ChunkError {
    #[error("HTTP request for the chunk failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("failed to decrypt the chunk: {0}")]
    Decrypt(#[from] steam_crypto::SymmetricError),
    #[error("chunk data was too short to contain a {context}")]
    Truncated { context: &'static str },
    #[error("chunk claimed to be VZip (\"VZ\" magic) but its footer magic was not \"zv\"")]
    BadVzipFooterMagic,
    #[error("chunk's raw LZMA (VZip) decode failed: {0}")]
    Lzma(#[from] lzma_rs::error::Error),
    #[error("chunk's embedded zip entry was not valid: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("chunk's embedded zip archive had no entries")]
    EmptyZip,
    #[error("chunk's zstd (VSZa) decode failed: {0}")]
    Zstd(#[source] std::io::Error),
    #[error(
        "chunk data did not start with a recognized compression magic \
         (VZip \"VZ\", zip \"PK\\x03\\x04\", or zstd \"VSZa\")"
    )]
    UnknownCompressionMagic,
    #[error("checksum mismatch after decompression: expected Adler-32 {expected:#010x}, got {actual:#010x}")]
    ChecksumMismatch { expected: u32, actual: u32 },
}

/// Lowercase-hex chunk id, as used in chunk download URLs - the manifest's
/// `FileMapping.ChunkData.sha` field, formatted the way every CDN URL
/// expects it.
pub fn chunk_id_hex(chunk_sha: &[u8]) -> String {
    hex::encode(chunk_sha)
}

/// Download one chunk from `server`, decrypt it with `depot_key`,
/// decompress it, and verify it against `expected_adler32` (the
/// manifest's `ChunkData::crc` field for this chunk).
pub async fn download_chunk(
    http: &reqwest::Client,
    server: &CContentServerDirectoryServerInfo,
    depot_id: u32,
    chunk_sha: &[u8],
    depot_key: &[u8; steam_crypto::symmetric::KEY_LEN],
    expected_adler32: u32,
    cdn_auth_token: Option<&str>,
) -> Result<Vec<u8>, ChunkError> {
    let chunk_hex = chunk_id_hex(chunk_sha);
    let url = cdn_directory::chunk_url(server, depot_id, &chunk_hex, cdn_auth_token);

    let encrypted = http
        .get(&url)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;

    let compressed = steam_crypto::decrypt(&encrypted, depot_key)?;
    let decompressed = decompress(&compressed)?;

    let actual = adler32::adler32(&decompressed);
    if actual != expected_adler32 {
        return Err(ChunkError::ChecksumMismatch {
            expected: expected_adler32,
            actual,
        });
    }
    Ok(decompressed)
}

fn decompress(data: &[u8]) -> Result<Vec<u8>, ChunkError> {
    if data.starts_with(b"VZ") {
        vzip_decompress(data)
    } else if data.starts_with(b"PK\x03\x04") {
        unzip_single_entry(data)
    } else if data.starts_with(b"VSZa") {
        // Lower-confidence path: unlike VZip and the plain-zip case (both
        // cross-verified against SteamKit2's DepotChunk.cs/ZipUtil.cs),
        // this has not been thoroughly cross-checked - newer depots using
        // zstd-compressed chunks are less common and this is a best effort
        // based on the observed 4-byte "VSZa" prefix before a zstd frame.
        zstd::stream::decode_all(&data[4..]).map_err(ChunkError::Zstd)
    } else {
        Err(ChunkError::UnknownCompressionMagic)
    }
}

/// VZip: `"VZ"` + version byte + 4 unused bytes (7-byte header), then a
/// standard 5-byte LZMA SDK properties header (1 props byte + 4-byte LE
/// dictionary size), then the raw LZMA stream, then a 10-byte footer:
/// CRC32 (4 bytes, ignored - we verify with the manifest's Adler-32
/// instead), decompressed size (4 bytes LE), and the `"zv"` end magic.
fn vzip_decompress(data: &[u8]) -> Result<Vec<u8>, ChunkError> {
    const HEADER_LEN: usize = 7;
    const FOOTER_LEN: usize = 10;

    if data.len() < HEADER_LEN + FOOTER_LEN {
        return Err(ChunkError::Truncated {
            context: "VZip header and footer",
        });
    }
    let footer = &data[data.len() - FOOTER_LEN..];
    if &footer[8..10] != b"zv" {
        return Err(ChunkError::BadVzipFooterMagic);
    }
    let decompressed_size = u32::from_le_bytes([footer[4], footer[5], footer[6], footer[7]]);

    // The LZMA properties header (5 bytes) immediately follows the 7-byte
    // VZip header; everything up to the footer is the raw LZMA stream.
    let mut lzma_stream = &data[HEADER_LEN..data.len() - FOOTER_LEN];

    let options = lzma_rs::decompress::Options {
        unpacked_size: lzma_rs::decompress::UnpackedSize::UseProvided(Some(
            decompressed_size as u64,
        )),
        ..Default::default()
    };
    let mut out = Vec::with_capacity(decompressed_size as usize);
    lzma_rs::lzma_decompress_with_options(&mut lzma_stream, &mut out, &options)?;
    Ok(out)
}

/// A chunk whose plaintext turned out to be a zip file with a single
/// entry (the `"PK\x03\x04"` case) - same shape as a downloaded manifest,
/// see `manifest::unzip_single_entry`, duplicated here rather than shared
/// because the two produce differently-typed errors.
fn unzip_single_entry(zip_bytes: &[u8]) -> Result<Vec<u8>, ChunkError> {
    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes))?;
    if archive.is_empty() {
        return Err(ChunkError::EmptyZip);
    }
    let mut entry = archive.by_index(0)?;
    let mut out = Vec::with_capacity(entry.size() as usize);
    entry.read_to_end(&mut out).map_err(|_| ChunkError::Truncated {
        context: "the unzipped chunk entry",
    })?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_id_hex_is_lowercase() {
        assert_eq!(chunk_id_hex(&[0xDE, 0xAD, 0xBE, 0xEF]), "deadbeef");
    }

    #[test]
    fn vzip_roundtrip_against_hand_built_stream() {
        // Build a VZip buffer the same way the real CDN would, using
        // lzma-rs's own (raw, header-only) encoder so this test doesn't
        // depend on an external `xz`/`7z` binary being installed, then
        // confirm our decoder recovers the original bytes.
        let plaintext = b"the quick brown fox jumps over the lazy dog".to_vec();

        let mut compressed = Vec::new();
        lzma_rs::lzma_compress(&mut &plaintext[..], &mut compressed)
            .expect("lzma_compress should succeed");
        // lzma_compress writes the standard 13-byte header (5-byte props +
        // 8-byte size) followed by the stream; VZip only ever has the
        // first 5 of those header bytes, so strip the 8-byte size field
        // back out to build a realistic VZip body.
        let props_and_dict = &compressed[0..5];
        let lzma_payload = &compressed[13..];

        let mut vzip = Vec::new();
        vzip.extend_from_slice(b"VZ");
        vzip.push(b'a');
        vzip.extend_from_slice(&[0u8; 4]); // unused
        vzip.extend_from_slice(props_and_dict);
        vzip.extend_from_slice(lzma_payload);
        vzip.extend_from_slice(&0u32.to_le_bytes()); // crc32, ignored
        vzip.extend_from_slice(&(plaintext.len() as u32).to_le_bytes());
        vzip.extend_from_slice(b"zv");

        let decompressed = vzip_decompress(&vzip).expect("vzip_decompress should succeed");
        assert_eq!(decompressed, plaintext);
    }

    #[test]
    fn unknown_magic_is_rejected() {
        assert!(matches!(
            decompress(b"????not a real magic"),
            Err(ChunkError::UnknownCompressionMagic)
        ));
    }
}
