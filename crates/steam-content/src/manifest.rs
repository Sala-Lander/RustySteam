//! Downloading and parsing depot manifests.
//!
//! A manifest is fetched over HTTP from a CDN server as a **zip file with a
//! single entry**; that entry's bytes are the actual manifest, framed as a
//! sequence of `[u32 LE magic][i32 LE length][that many bytes of a protobuf
//! message]` sections, terminated by an end-of-manifest magic with no
//! length/body after it. Magic values and this framing are confirmed
//! against SteamKit2's `Types/DepotManifest.cs`.

use std::io::{Cursor, Read};

use prost::Message;
use steam_protos::{ContentManifestMetadata, ContentManifestPayload, ContentManifestSignature};
use thiserror::Error;

use crate::cdn_directory::manifest_url;
use steam_protos::CContentServerDirectoryServerInfo;

/// `ContentManifestPayload` - the file/chunk list.
const MAGIC_PAYLOAD: u32 = 0x71F6_17D0;
/// `ContentManifestMetadata` - depot id, manifest gid, sizes, whether
/// filenames are encrypted, etc.
const MAGIC_METADATA: u32 = 0x1F48_12BE;
/// `ContentManifestSignature` - may be present but empty; the section
/// itself is never omitted even when there's no signature to carry.
const MAGIC_SIGNATURE: u32 = 0x1B81_B817;
/// Marks the end of the manifest; critically, unlike the other sections,
/// nothing (no length, no body) follows this magic.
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
    #[error("manifest ended without a terminating end-of-manifest marker")]
    MissingEndMarker,
}

/// A fully parsed depot manifest: file list, metadata, and signature.
/// Filenames are already decrypted (if the manifest required it) by the
/// time this is returned.
#[derive(Debug)]
pub struct DepotManifest {
    pub payload: ContentManifestPayload,
    pub metadata: ContentManifestMetadata,
    pub signature: ContentManifestSignature,
}

/// Download, unzip, and parse a depot manifest from `server`.
///
/// `depot_key` is required whenever the manifest turns out to have
/// `filenames_encrypted` set (which is the common case) - fetch it first
/// with [`crate::depot_key::get_depot_decryption_key`] if you don't already
/// have it cached from a previous manifest of the same depot.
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
    let mut entry = archive.by_index(0)?;
    let mut out = Vec::with_capacity(entry.size() as usize);
    entry.read_to_end(&mut out).map_err(|e| {
        // read_to_end on a zip entry can fail mid-stream (corrupt/truncated
        // deflate data); surface it the same way other truncation does.
        let _ = e;
        ManifestError::Truncated {
            context: "reading the unzipped manifest entry",
        }
    })?;
    Ok(out)
}

fn parse_sections(data: &[u8]) -> Result<DepotManifest, ManifestError> {
    let mut payload = None;
    let mut metadata = None;
    let mut signature = None;

    let mut cursor = 0usize;
    loop {
        let magic = read_u32_le(data, &mut cursor, "reading a section magic")?;
        if magic == MAGIC_END {
            break;
        }
        let length = read_u32_le(data, &mut cursor, "reading a section length")? as usize;
        if cursor + length > data.len() {
            return Err(ManifestError::Truncated {
                context: "reading a section body",
            });
        }
        let body = &data[cursor..cursor + length];
        cursor += length;

        match magic {
            MAGIC_PAYLOAD => {
                payload = Some(ContentManifestPayload::decode(body).map_err(|source| {
                    ManifestError::Decode {
                        source,
                        section: "ContentManifestPayload",
                    }
                })?);
            }
            MAGIC_METADATA => {
                metadata = Some(ContentManifestMetadata::decode(body).map_err(|source| {
                    ManifestError::Decode {
                        source,
                        section: "ContentManifestMetadata",
                    }
                })?);
            }
            MAGIC_SIGNATURE => {
                signature = Some(ContentManifestSignature::decode(body).map_err(|source| {
                    ManifestError::Decode {
                        source,
                        section: "ContentManifestSignature",
                    }
                })?);
            }
            _ => {
                // Unknown section from a future manifest format revision -
                // we've already consumed its length-prefixed body above,
                // so just skip it and keep looking for sections we do know
                // (and, eventually, the end marker).
            }
        }
    }

    // The signature section is documented as always present (even if
    // empty), unlike payload/metadata which we still require explicitly -
    // but we don't hard-fail just because a future/odd manifest omits it.
    Ok(DepotManifest {
        payload: payload.ok_or(ManifestError::Truncated {
            context: "manifest had no ContentManifestPayload section",
        })?,
        metadata: metadata.ok_or(ManifestError::Truncated {
            context: "manifest had no ContentManifestMetadata section",
        })?,
        signature: signature.unwrap_or_default(),
    })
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
        // Symlink targets are encrypted the same way as the filenames.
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

/// Decrypt one base64-encoded, encrypted manifest string (filename or
/// linktarget): Steam wraps the base64 text with newlines (seen live at 72
/// characters), which strict base64 decoding rejects, so all whitespace is
/// dropped first. The bytes are then the same ECB-encrypted-IV + CBC-PKCS7
/// scheme `steam_crypto::decrypt` uses everywhere else, with a trailing NUL
/// terminator after the UTF-8 name.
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
    }

    #[test]
    fn missing_end_marker_but_complete_sections_is_fine() {
        // We don't require trailing garbage after a well-formed body, but
        // we do require payload+metadata to actually be present.
        let payload = ContentManifestPayload::default();
        let metadata = ContentManifestMetadata::default();
        let mut data = Vec::new();
        data.extend(section(MAGIC_PAYLOAD, &payload.encode_to_vec()));
        data.extend(section(MAGIC_METADATA, &metadata.encode_to_vec()));
        // Deliberately omit the end marker and signature.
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
        // Steam wraps the base64 in newlines; decoding must ignore them.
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
