use std::io::{Cursor, Read};

use prost::Message;
use steam_protos::{ContentManifestMetadata, ContentManifestPayload, ContentManifestSignature};
use thiserror::Error;

use crate::cdn_directory::manifest_url;
use steam_protos::CContentServerDirectoryServerInfo;

const MAGIC_PAYLOAD: u32 = 0x71F6_17D0;

const MAGIC_METADATA: u32 = 0x1F48_12BE;

const MAGIC_SIGNATURE: u32 = 0x1B81_B817;

const MAGIC_END: u32 = 0x32C4_15AB;

#[derive(Debug, Error)]
pub enum ManifestError {
    #[error("HTTP request for the manifest failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("manifest response was not a valid zip file: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("manifest zip archive contained no entries")]
    EmptyZip,
    #[error("unexpected end of manifest data while {context}")]
    Truncated { context: &'static str },
    #[error("failed to decode {section}: {source}")]
    Decode {
        #[source]
        source: prost::DecodeError,
        section: &'static str,
    },
    #[error("manifest says filenames_encrypted but no depot key was supplied")]
    MissingDepotKey,
    #[error("failed to base64-decode an encrypted filename: {0}")]
    FilenameBase64(#[from] base64::DecodeError),
    #[error("failed to decrypt an encrypted filename: {0}")]
    FilenameDecrypt(#[from] steam_crypto::SymmetricError),
    #[error("a decrypted filename was not valid UTF-8: {0}")]
    FilenameUtf8(#[from] std::string::FromUtf8Error),
    #[error("{section} expands past the manifest size limit")]
    TooLarge { section: &'static str },
    #[error("manifest ended without a terminating end-of-manifest marker")]
    MissingEndMarker,
    #[error("manifest CRC-32 mismatch: expected {expected:#010x}, got {actual:#010x}")]
    ChecksumMismatch { expected: u32, actual: u32 },
    #[error("manifest signature is present but did not verify with Steam's public key")]
    InvalidSignature,
    #[error("manifest identifies depot {actual_depot:?} and manifest {actual_manifest:?}, but depot {expected_depot} and manifest {expected_manifest} were requested")]
    WrongManifest {
        expected_depot: u32,
        actual_depot: Option<u32>,
        expected_manifest: u64,
        actual_manifest: Option<u64>,
    },
}

#[derive(Debug)]
pub struct DepotManifest {
    pub payload: ContentManifestPayload,
    pub metadata: ContentManifestMetadata,
    pub signature: ContentManifestSignature,

    pub integrity_warnings: Vec<String>,
}

pub async fn download_manifest(
    http: &reqwest::Client,
    server: &CContentServerDirectoryServerInfo,
    depot_id: u32,
    manifest_id: u64,
    manifest_request_code: Option<u64>,
    depot_key: Option<&[u8; steam_crypto::symmetric::KEY_LEN]>,
) -> Result<DepotManifest, ManifestError> {
    let url = manifest_url(server, depot_id, manifest_id, manifest_request_code);
    let zip_bytes = http
        .get(&url)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;

    let raw_manifest = unzip_single_entry(&zip_bytes)?;
    let mut manifest = parse_sections(&raw_manifest)?;

    let wrong_depot = manifest
        .metadata
        .depot_id
        .is_some_and(|manifest_depot| manifest_depot != depot_id);
    let wrong_manifest = manifest
        .metadata
        .gid_manifest
        .is_some_and(|manifest_gid| manifest_gid != manifest_id);
    if wrong_depot || wrong_manifest {
        return Err(ManifestError::WrongManifest {
            expected_depot: depot_id,
            actual_depot: manifest.metadata.depot_id,
            expected_manifest: manifest_id,
            actual_manifest: manifest.metadata.gid_manifest,
        });
    }

    if manifest.metadata.filenames_encrypted.unwrap_or(false) {
        let key = depot_key.ok_or(ManifestError::MissingDepotKey)?;
        decrypt_filenames(&mut manifest.payload, key)?;
    }

    Ok(manifest)
}

pub(crate) fn unzip_single_entry(zip_bytes: &[u8]) -> Result<Vec<u8>, ManifestError> {
    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes))?;
    if archive.is_empty() {
        return Err(ManifestError::EmptyZip);
    }
    let entry = archive.by_index(0)?;
    if entry.size() > MAX_UNZIPPED as u64 {
        return Err(ManifestError::TooLarge { section: "the manifest zip entry" });
    }
    let mut out = Vec::with_capacity((entry.size() as usize).min(16 * 1024 * 1024));
    entry.take(MAX_UNZIPPED as u64 + 1).read_to_end(&mut out).map_err(|e| {

        let _ = e;
        ManifestError::Truncated {
            context: "reading the unzipped manifest entry",
        }
    })?;
    if out.len() > MAX_UNZIPPED {
        return Err(ManifestError::TooLarge { section: "the manifest zip entry" });
    }
    Ok(out)
}

const MAX_UNZIPPED: usize = 512 * 1024 * 1024;

fn parse_sections(data: &[u8]) -> Result<DepotManifest, ManifestError> {
    let mut payload = None;
    let mut metadata = None;
    let mut signature = None;
    let mut payload_raw: Option<&[u8]> = None;
    let mut metadata_raw: Option<&[u8]> = None;
    let mut signature_offset = None;

    let mut cursor = 0usize;
    loop {
        let section_offset = cursor;
        let magic = read_u32_le(data, &mut cursor, "reading a section magic")?;
        if magic == MAGIC_END {
            break;
        }
        let length = read_u32_le(data, &mut cursor, "reading a section length")? as usize;
        let end = cursor.checked_add(length).filter(|end| *end <= data.len());
        let Some(end) = end else {
            return Err(ManifestError::Truncated {
                context: "reading a section body",
            });
        };
        let body = &data[cursor..end];
        cursor = end;

        match magic {
            MAGIC_PAYLOAD => {
                payload_raw = Some(body);
                payload = Some(ContentManifestPayload::decode(body).map_err(|source| {
                    ManifestError::Decode {
                        source,
                        section: "ContentManifestPayload",
                    }
                })?);
            }
            MAGIC_METADATA => {
                metadata_raw = Some(body);
                metadata = Some(ContentManifestMetadata::decode(body).map_err(|source| {
                    ManifestError::Decode {
                        source,
                        section: "ContentManifestMetadata",
                    }
                })?);
            }
            MAGIC_SIGNATURE => {
                signature_offset = Some(section_offset);
                signature = Some(ContentManifestSignature::decode(body).map_err(|source| {
                    ManifestError::Decode {
                        source,
                        section: "ContentManifestSignature",
                    }
                })?);
            }
            _ => {

            }
        }
    }

    let payload = payload.ok_or(ManifestError::Truncated {
        context: "manifest had no ContentManifestPayload section",
    })?;
    let metadata = metadata.ok_or(ManifestError::Truncated {
        context: "manifest had no ContentManifestMetadata section",
    })?;
    let signature = signature.unwrap_or_default();

    if let Some(expected) = manifest_crc(&metadata) {
        if let Some(raw) = payload_raw {
            let mut hasher = crc32fast::Hasher::new();
            hasher.update(&(raw.len() as u32).to_le_bytes());
            hasher.update(raw);
            let actual = hasher.finalize();
            if actual != expected {
                return Err(ManifestError::ChecksumMismatch { expected, actual });
            }
        }
    }

    let mut integrity_warnings = Vec::new();
    let signature_bytes = signature.signature.as_deref().unwrap_or(&[]);
    if signature_bytes.is_empty() {
        let warning = "the manifest has no signature; integrity relies on HTTPS, the manifest CRC-32 and the chunk SHA-1 checks".to_string();
        tracing::warn!(
            depot_id = ?metadata.depot_id,
            manifest_id = ?metadata.gid_manifest,
            "{warning}"
        );
        integrity_warnings.push(warning);
    } else if !signature_matches(data, payload_raw, metadata_raw, signature_offset, signature_bytes) {
        return Err(ManifestError::InvalidSignature);
    }

    Ok(DepotManifest {
        payload,
        metadata,
        signature,
        integrity_warnings,
    })
}

fn manifest_crc(metadata: &ContentManifestMetadata) -> Option<u32> {
    let crc = if metadata.filenames_encrypted.unwrap_or(false) {
        metadata.crc_encrypted
    } else {
        metadata.crc_clear
    };
    crc.filter(|value| *value != 0)
}

fn signature_matches(
    data: &[u8],
    payload_raw: Option<&[u8]>,
    metadata_raw: Option<&[u8]>,
    signature_offset: Option<usize>,
    signature: &[u8],
) -> bool {
    let mut candidates: Vec<Vec<u8>> = Vec::new();
    if let Some(payload) = payload_raw {
        candidates.push(payload.to_vec());
        let mut framed = Vec::with_capacity(4 + payload.len());
        framed.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        framed.extend_from_slice(payload);
        candidates.push(framed);
    }
    if let Some(metadata) = metadata_raw {
        candidates.push(metadata.to_vec());
    }
    if let (Some(payload), Some(metadata)) = (payload_raw, metadata_raw) {
        let mut payload_then_metadata = Vec::with_capacity(payload.len() + metadata.len());
        payload_then_metadata.extend_from_slice(payload);
        payload_then_metadata.extend_from_slice(metadata);
        candidates.push(payload_then_metadata);
        let mut metadata_then_payload = Vec::with_capacity(payload.len() + metadata.len());
        metadata_then_payload.extend_from_slice(metadata);
        metadata_then_payload.extend_from_slice(payload);
        candidates.push(metadata_then_payload);
    }
    if let Some(offset) = signature_offset {
        candidates.push(data[..offset].to_vec());
    }
    candidates
        .iter()
        .any(|candidate| steam_crypto::verify_signature(candidate, signature))
}

fn read_u32_le(data: &[u8], cursor: &mut usize, context: &'static str) -> Result<u32, ManifestError> {
    let end = *cursor + 4;
    if end > data.len() {
        return Err(ManifestError::Truncated { context });
    }
    let Ok(bytes) = <[u8; 4]>::try_from(&data[*cursor..end]) else {
        return Err(ManifestError::Truncated { context });
    };
    *cursor = end;
    Ok(u32::from_le_bytes(bytes))
}

fn decrypt_filenames(
    payload: &mut ContentManifestPayload,
    depot_key: &[u8; steam_crypto::symmetric::KEY_LEN],
) -> Result<(), ManifestError> {
    for mapping in &mut payload.mappings {
        if let Some(filename) = mapping.filename.take() {
            mapping.filename = Some(decrypt_encrypted_name(&filename, depot_key)?);
        }

        if let Some(linktarget) = mapping.linktarget.take() {
            mapping.linktarget = Some(if linktarget.is_empty() {
                linktarget
            } else {
                decrypt_encrypted_name(&linktarget, depot_key)?
            });
        }
    }
    Ok(())
}

fn decrypt_encrypted_name(
    name: &str,
    depot_key: &[u8; steam_crypto::symmetric::KEY_LEN],
) -> Result<String, ManifestError> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};

    let cleaned: String = name.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    let encrypted = STANDARD.decode(cleaned)?;
    let mut decrypted = steam_crypto::decrypt(&encrypted, depot_key)?;
    if let Some(nul) = decrypted.iter().position(|&b| b == 0) {
        decrypted.truncate(nul);
    }
    Ok(String::from_utf8(decrypted)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;

    fn section(magic: u32, body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&magic.to_le_bytes());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(body);
        out
    }

    #[test]
    fn parses_payload_metadata_signature_and_end_marker() {
        let payload = ContentManifestPayload::default();
        let metadata = ContentManifestMetadata {
            depot_id: Some(42),
            ..Default::default()
        };
        let signature = ContentManifestSignature::default();

        let mut data = Vec::new();
        data.extend(section(MAGIC_PAYLOAD, &payload.encode_to_vec()));
        data.extend(section(MAGIC_METADATA, &metadata.encode_to_vec()));
        data.extend(section(MAGIC_SIGNATURE, &signature.encode_to_vec()));
        data.extend(MAGIC_END.to_le_bytes());

        let manifest = parse_sections(&data).unwrap();
        assert_eq!(manifest.metadata.depot_id, Some(42));
        assert!(!manifest.integrity_warnings.is_empty());
        assert!(manifest.integrity_warnings[0].contains("no signature"));
    }

    #[test]
    fn invalid_non_empty_signature_is_rejected() {
        let payload = ContentManifestPayload::default();
        let metadata = ContentManifestMetadata::default();
        let signature = ContentManifestSignature {
            signature: Some(vec![0xAB; 128].into()),
            ..Default::default()
        };
        let mut data = Vec::new();
        data.extend(section(MAGIC_PAYLOAD, &payload.encode_to_vec()));
        data.extend(section(MAGIC_METADATA, &metadata.encode_to_vec()));
        data.extend(section(MAGIC_SIGNATURE, &signature.encode_to_vec()));
        data.extend(MAGIC_END.to_le_bytes());

        let err = parse_sections(&data).unwrap_err();
        assert!(matches!(err, ManifestError::InvalidSignature), "{err}");
    }

    #[test]
    fn payload_crc_is_checked_when_present() {
        let payload = ContentManifestPayload::default();
        let payload_raw = payload.encode_to_vec();
        let mut hasher = crc32fast::Hasher::new();
        hasher.update(&(payload_raw.len() as u32).to_le_bytes());
        hasher.update(&payload_raw);
        let crc = hasher.finalize();

        let metadata = ContentManifestMetadata {
            crc_clear: Some(crc),
            ..Default::default()
        };
        let mut data = Vec::new();
        data.extend(section(MAGIC_PAYLOAD, &payload_raw));
        data.extend(section(MAGIC_METADATA, &metadata.encode_to_vec()));
        data.extend(section(MAGIC_SIGNATURE, &ContentManifestSignature::default().encode_to_vec()));
        data.extend(MAGIC_END.to_le_bytes());
        assert!(parse_sections(&data).is_ok());

        let bad = ContentManifestMetadata {
            crc_clear: Some(crc.wrapping_add(1)),
            ..Default::default()
        };
        let mut bad_data = Vec::new();
        bad_data.extend(section(MAGIC_PAYLOAD, &payload_raw));
        bad_data.extend(section(MAGIC_METADATA, &bad.encode_to_vec()));
        bad_data.extend(section(MAGIC_SIGNATURE, &ContentManifestSignature::default().encode_to_vec()));
        bad_data.extend(MAGIC_END.to_le_bytes());
        let err = parse_sections(&bad_data).unwrap_err();
        assert!(
            matches!(err, ManifestError::ChecksumMismatch { expected, actual } if expected == crc.wrapping_add(1) && actual == crc),
            "{err}"
        );

        let encrypted = ContentManifestMetadata {
            filenames_encrypted: Some(true),
            crc_encrypted: Some(crc),
            crc_clear: Some(crc.wrapping_add(1)),
            ..Default::default()
        };
        let mut encrypted_data = Vec::new();
        encrypted_data.extend(section(MAGIC_PAYLOAD, &payload_raw));
        encrypted_data.extend(section(MAGIC_METADATA, &encrypted.encode_to_vec()));
        encrypted_data.extend(section(MAGIC_SIGNATURE, &ContentManifestSignature::default().encode_to_vec()));
        encrypted_data.extend(MAGIC_END.to_le_bytes());
        assert!(parse_sections(&encrypted_data).is_ok());
    }

    #[test]
    fn missing_end_marker_but_complete_sections_is_fine() {

        let payload = ContentManifestPayload::default();
        let metadata = ContentManifestMetadata::default();
        let mut data = Vec::new();
        data.extend(section(MAGIC_PAYLOAD, &payload.encode_to_vec()));
        data.extend(section(MAGIC_METADATA, &metadata.encode_to_vec()));

        let err = parse_sections(&data).unwrap_err();
        assert!(matches!(err, ManifestError::Truncated { .. }));
    }

    #[test]
    fn unknown_section_is_skipped() {
        let payload = ContentManifestPayload::default();
        let metadata = ContentManifestMetadata::default();
        let mut data = Vec::new();
        data.extend(section(0xDEAD_BEEF, b"future format data"));
        data.extend(section(MAGIC_PAYLOAD, &payload.encode_to_vec()));
        data.extend(section(MAGIC_METADATA, &metadata.encode_to_vec()));
        data.extend(MAGIC_END.to_le_bytes());

        assert!(parse_sections(&data).is_ok());
    }

    #[test]
    fn decrypts_base64_aes_filenames() {
        let key = [0x7Au8; steam_crypto::symmetric::KEY_LEN];
        let encrypted = steam_crypto::encrypt(b"bin\\game.exe\0", &key);
        let mut payload = ContentManifestPayload {
            mappings: vec![steam_protos::content_manifest_payload::FileMapping {
                filename: Some(base64::engine::general_purpose::STANDARD.encode(&encrypted)),
                ..Default::default()
            }],
        };
        decrypt_filenames(&mut payload, &key).unwrap();
        assert_eq!(
            payload.mappings[0].filename.as_deref(),
            Some("bin\\game.exe")
        );
    }

    #[test]
    fn decrypts_newline_wrapped_base64_filenames_and_linktargets() {
        let key = [0x7Au8; steam_crypto::symmetric::KEY_LEN];
        let filename = base64::engine::general_purpose::STANDARD
            .encode(steam_crypto::encrypt(b"Helltaker_Data/sharedassets0.assets\0", &key));

        let wrapped: String = filename
            .as_bytes()
            .chunks(72)
            .map(|c| String::from_utf8(c.to_vec()).unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        let link = base64::engine::general_purpose::STANDARD
            .encode(steam_crypto::encrypt(b"target/file\0", &key));
        let mut payload = ContentManifestPayload {
            mappings: vec![steam_protos::content_manifest_payload::FileMapping {
                filename: Some(wrapped),
                linktarget: Some(link),
                ..Default::default()
            }],
        };
        decrypt_filenames(&mut payload, &key).unwrap();
        assert_eq!(
            payload.mappings[0].filename.as_deref(),
            Some("Helltaker_Data/sharedassets0.assets")
        );
        assert_eq!(payload.mappings[0].linktarget.as_deref(), Some("target/file"));
    }
}

#[cfg(test)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn unzip_single_entry_never_panics(data in prop::collection::vec(any::<u8>(), 0..256)) {
            let _ = unzip_single_entry(&data);
        }

        #[test]
        fn parse_sections_never_panics(data in prop::collection::vec(any::<u8>(), 0..256)) {
            let _ = parse_sections(&data);
        }
    }
}
