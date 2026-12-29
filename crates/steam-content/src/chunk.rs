use std::io::{Cursor, Read};

use sha1::{Digest, Sha1};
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
    #[error("chunk manifest hash is {got} bytes, expected a 20-byte SHA-1")]
    InvalidChunkHash { got: usize },
    #[error("chunk SHA-1 mismatch after decompression: expected {expected}, got {actual}")]
    Sha1Mismatch { expected: String, actual: String },

    #[error("chunk expands past the size limit")]
    TooLarge,

    #[error("chunk response is larger than the size limit")]
    ResponseTooLarge,
}

const MAX_DECOMPRESSED: usize = 512 * 1024 * 1024;

const MAX_CHUNK_RESPONSE: u64 = MAX_DECOMPRESSED as u64 + 64 * 1024 * 1024;

const PREALLOC_CAP: usize = 16 * 1024 * 1024;

pub fn chunk_id_hex(chunk_sha: &[u8]) -> String {
    hex::encode(chunk_sha)
}

pub async fn download_chunk(
    http: &reqwest::Client,
    server: &CContentServerDirectoryServerInfo,
    depot_id: u32,
    chunk_sha: &[u8],
    depot_key: &[u8; steam_crypto::symmetric::KEY_LEN],
    expected_adler32: u32,
    cdn_auth_token: Option<&str>,
) -> Result<Vec<u8>, ChunkError> {
    if chunk_sha.len() != 20 {
        return Err(ChunkError::InvalidChunkHash { got: chunk_sha.len() });
    }
    let chunk_hex = chunk_id_hex(chunk_sha);
    let url = cdn_directory::chunk_url(server, depot_id, &chunk_hex, cdn_auth_token);

    let response = http.get(&url).send().await?.error_for_status()?;
    if response
        .content_length()
        .is_some_and(|length| length > MAX_CHUNK_RESPONSE)
    {
        return Err(ChunkError::ResponseTooLarge);
    }
    let encrypted = response.bytes().await?;
    if encrypted.len() as u64 > MAX_CHUNK_RESPONSE {
        return Err(ChunkError::ResponseTooLarge);
    }

    let compressed = steam_crypto::decrypt(&encrypted, depot_key)?;
    let decompressed = decompress(&compressed)?;
    verify_chunk_plaintext(&decompressed, chunk_sha, expected_adler32)?;
    Ok(decompressed)
}

fn verify_chunk_plaintext(
    plaintext: &[u8],
    chunk_sha: &[u8],
    expected_adler32: u32,
) -> Result<(), ChunkError> {
    let actual_sha = Sha1::digest(plaintext);
    if actual_sha.as_slice() != chunk_sha {
        return Err(ChunkError::Sha1Mismatch {
            expected: hex::encode(chunk_sha),
            actual: hex::encode(actual_sha),
        });
    }
    let actual = adler32::adler32(plaintext);
    if actual != expected_adler32 {
        return Err(ChunkError::ChecksumMismatch {
            expected: expected_adler32,
            actual,
        });
    }
    Ok(())
}

fn decompress(data: &[u8]) -> Result<Vec<u8>, ChunkError> {
    if data.starts_with(b"VZ") {
        vzip_decompress(data)
    } else if data.starts_with(b"PK\x03\x04") {
        unzip_single_entry(data)
    } else if data.starts_with(b"VSZa") {

        let mut out = Vec::new();
        let decoder = zstd::stream::read::Decoder::new(&data[4..]).map_err(ChunkError::Zstd)?;
        decoder.take(MAX_DECOMPRESSED as u64 + 1).read_to_end(&mut out).map_err(ChunkError::Zstd)?;
        if out.len() > MAX_DECOMPRESSED {
            return Err(ChunkError::TooLarge);
        }
        Ok(out)
    } else {
        Err(ChunkError::UnknownCompressionMagic)
    }
}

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
    if decompressed_size as usize > MAX_DECOMPRESSED {
        return Err(ChunkError::TooLarge);
    }

    let mut lzma_stream = &data[HEADER_LEN..data.len() - FOOTER_LEN];

    let options = lzma_rs::decompress::Options {
        unpacked_size: lzma_rs::decompress::UnpackedSize::UseProvided(Some(
            decompressed_size as u64,
        )),
        ..Default::default()
    };
    let mut out = Vec::with_capacity((decompressed_size as usize).min(PREALLOC_CAP));
    lzma_rs::lzma_decompress_with_options(&mut lzma_stream, &mut out, &options)?;
    Ok(out)
}

fn unzip_single_entry(zip_bytes: &[u8]) -> Result<Vec<u8>, ChunkError> {
    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes))?;
    if archive.is_empty() {
        return Err(ChunkError::EmptyZip);
    }
    let mut entry = archive.by_index(0)?;
    if entry.size() > MAX_DECOMPRESSED as u64 {
        return Err(ChunkError::TooLarge);
    }
    let mut out = Vec::with_capacity((entry.size() as usize).min(PREALLOC_CAP));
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

        let plaintext = b"the quick brown fox jumps over the lazy dog".to_vec();

        let mut compressed = Vec::new();
        lzma_rs::lzma_compress(&mut &plaintext[..], &mut compressed)
            .expect("lzma_compress should succeed");

        let props_and_dict = &compressed[0..5];
        let lzma_payload = &compressed[13..];

        let mut vzip = Vec::new();
        vzip.extend_from_slice(b"VZ");
        vzip.push(b'a');
        vzip.extend_from_slice(&[0u8; 4]);
        vzip.extend_from_slice(props_and_dict);
        vzip.extend_from_slice(lzma_payload);
        vzip.extend_from_slice(&0u32.to_le_bytes());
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

    #[test]
    fn chunk_verification_checks_sha1_and_adler32() {
        let plaintext = b"the quick brown fox";
        let sha = Sha1::digest(plaintext);
        let adler = adler32::adler32(plaintext);
        assert!(verify_chunk_plaintext(plaintext, sha.as_slice(), adler).is_ok());

        let wrong_sha = Sha1::digest(b"other content");
        let err = verify_chunk_plaintext(plaintext, wrong_sha.as_slice(), adler).unwrap_err();
        assert!(matches!(err, ChunkError::Sha1Mismatch { .. }), "{err}");

        let err = verify_chunk_plaintext(plaintext, sha.as_slice(), adler ^ 1).unwrap_err();
        assert!(matches!(err, ChunkError::ChecksumMismatch { .. }), "{err}");
    }

    #[tokio::test]
    async fn download_chunk_rejects_a_hash_that_is_not_sha1_sized() {
        let server = CContentServerDirectoryServerInfo::default();
        let err = download_chunk(
            &reqwest::Client::new(),
            &server,
            1,
            &[1, 2, 3, 4],
            &[0u8; steam_crypto::symmetric::KEY_LEN],
            0,
            None,
        )
        .await
        .unwrap_err();
        assert!(matches!(err, ChunkError::InvalidChunkHash { got: 4 }), "{err}");
    }
}

#[cfg(test)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn decompress_never_panics(data in prop::collection::vec(any::<u8>(), 0..256)) {
            let _ = decompress(&data);
        }

        #[test]
        fn decompress_with_vzip_magic_never_panics(
            data in prop::collection::vec(any::<u8>(), 0..256)
        ) {
            let mut input = b"VZ".to_vec();
            input.extend_from_slice(&data);
            let _ = decompress(&input);
        }
    }
}
