//! Turning a parsed [`steam_content::DepotManifest`] into real files on
//! disk: pre-allocating and writing chunks at their offsets, directory and
//! symlink entries, and - when an `old_manifest` is given - reusing
//! whatever bytes of a previous install are still valid instead of
//! re-downloading everything.
//!
//! The write/diff/resume algorithm is ported from DepotDownloader's
//! `ContentDownloader.DownloadSteam3AsyncDepotFile` (three branches: brand
//! new file, resuming the *same* manifest's install, or diffing against an
//! *older* manifest) - see that method for the original; the comments
//! below call out where each branch corresponds to it.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use steam_content::DepotManifest;
use steam_protos::content_manifest_payload::{file_mapping::ChunkData, FileMapping};
use thiserror::Error;

use crate::chunk_diff::diff_chunks;
use crate::chunk_verify::chunk_matches_on_disk;
use crate::flags::{is_directory, is_symlink};
use crate::path::{sanitize_relative_path, PathError};
use crate::source::ChunkSource;
use crate::state::InstallState;
use crate::symlink::create_symlink_best_effort;

#[derive(Debug, Error)]
pub enum InstallError<E: std::error::Error + Send + Sync + 'static> {
    #[error(transparent)]
    Path(#[from] PathError),
    #[error("I/O error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("downloading a chunk failed: {0}")]
    Chunk(#[source] E),
}

fn io_err<E: std::error::Error + Send + Sync + 'static>(
    path: &Path,
    source: std::io::Error,
) -> InstallError<E> {
    InstallError::Io {
        path: path.to_path_buf(),
        source,
    }
}

#[derive(Debug, Default, Clone)]
pub struct InstallStats {
    pub files_written: u32,
    pub files_unchanged: u32,
    pub files_deleted: u32,
    pub directories_created: u32,
    pub symlinks_created: u32,
    pub bytes_downloaded: u64,
    pub bytes_reused: u64,
    /// Non-fatal problems worth surfacing (e.g. a symlink that needed its
    /// fallback) - an install with warnings still fully succeeded.
    pub warnings: Vec<String>,
}

/// What to install and where - grouped into one struct purely to keep
/// [`install_depot`]'s argument count sane.
pub struct InstallRequest<'a> {
    pub depot_id: u32,
    pub app_id: u32,
    pub manifest: &'a DepotManifest,
    /// When given, files unchanged between the two manifests are left
    /// alone, files present in the old manifest but not in `manifest` are
    /// deleted, and matching chunks are reused by copying bytes already on
    /// disk instead of re-downloading them.
    pub old_manifest: Option<&'a DepotManifest>,
    pub install_dir: &'a Path,
}

/// Install a depot, downloading needed chunks through `source`. If
/// `request.install_dir` already holds an install of *this exact*
/// `request.manifest` (e.g. a previous run was interrupted) and no
/// `old_manifest` is given, already-correct chunks are detected and
/// skipped in place.
///
/// On success, records the install in `state` (keyed by depot id) -
/// callers are responsible for persisting `state` afterward (e.g. via
/// [`crate::state::InstallState::save`]); this function only mutates it in
/// memory so a caller can batch several depots into one save.
pub async fn install_depot<S: ChunkSource>(
    source: &S,
    request: InstallRequest<'_>,
    state: &mut InstallState,
    mut on_file_done: impl FnMut(&str),
) -> Result<InstallStats, InstallError<S::Error>> {
    let InstallRequest {
        depot_id,
        app_id,
        manifest,
        old_manifest,
        install_dir,
    } = request;
    let mut stats = InstallStats::default();

    let old_by_name: HashMap<&str, &FileMapping> = old_manifest
        .map(|m| {
            m.payload
                .mappings
                .iter()
                .filter_map(|f| f.filename.as_deref().map(|name| (name, f)))
                .collect()
        })
        .unwrap_or_default();

    let mut new_names: HashSet<&str> = HashSet::new();

    for mapping in &manifest.payload.mappings {
        let Some(filename) = mapping.filename.as_deref() else {
            continue; // malformed entry; nothing sane to do with it
        };
        new_names.insert(filename);
        let flags = mapping.flags.unwrap_or(0);
        let rel = sanitize_relative_path(filename)?;
        let full_path = install_dir.join(&rel);

        if is_directory(flags) {
            fs::create_dir_all(&full_path).map_err(|e| io_err(&full_path, e))?;
            stats.directories_created += 1;
            on_file_done(filename);
            continue;
        }

        if is_symlink(flags, mapping.linktarget.as_deref()) {
            let target = mapping.linktarget.as_deref().unwrap_or_default();
            let created =
                create_symlink_best_effort(&full_path, target).map_err(|e| io_err(&full_path, e))?;
            stats.symlinks_created += 1;
            if !created {
                stats.warnings.push(format!(
                    "{filename}: couldn't create a real symlink to {target:?} (likely missing \
                     privilege/Developer Mode on Windows) - used a fallback instead"
                ));
            }
            on_file_done(filename);
            continue;
        }

        if full_path.is_dir() {
            return Err(io_err(
                &full_path,
                std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    "a directory already exists where this manifest expects a file",
                ),
            ));
        }

        let old_mapping = old_by_name.get(filename).copied();
        let (downloaded, reused, changed) =
            install_one_file(source, depot_id, mapping, old_mapping, &full_path).await?;
        stats.bytes_downloaded += downloaded;
        stats.bytes_reused += reused;
        if changed {
            stats.files_written += 1;
        } else {
            stats.files_unchanged += 1;
        }
        on_file_done(filename);
    }

    if let Some(old) = old_manifest {
        for old_mapping in &old.payload.mappings {
            let Some(name) = old_mapping.filename.as_deref() else {
                continue;
            };
            if new_names.contains(name) {
                continue;
            }
            if is_directory(old_mapping.flags.unwrap_or(0)) {
                // Leaving now-unused directories in place (rather than
                // trying to decide whether they're safe to remove) matches
                // DepotDownloader's behavior in practice: it only ever
                // calls File.Delete on names from the old manifest, which
                // is a no-op for a directory path.
                continue;
            }
            let rel = sanitize_relative_path(name)?;
            let full_path = install_dir.join(rel);
            if full_path.is_file() {
                fs::remove_file(&full_path).map_err(|e| io_err(&full_path, e))?;
                stats.files_deleted += 1;
            }
        }
    }

    state.record_install(
        depot_id,
        app_id,
        manifest.metadata.gid_manifest.unwrap_or(0),
        install_dir.to_path_buf(),
    );

    Ok(stats)
}

/// Install one regular (non-directory, non-symlink) file. Returns
/// `(bytes_downloaded, bytes_reused, changed)` - `changed` is `false` only
/// for the "already fully correct, nothing touched" case.
async fn install_one_file<S: ChunkSource>(
    source: &S,
    depot_id: u32,
    mapping: &FileMapping,
    old_mapping: Option<&FileMapping>,
    full_path: &Path,
) -> Result<(u64, u64, bool), InstallError<S::Error>> {
    if let Some(parent) = full_path.parent() {
        fs::create_dir_all(parent).map_err(|e| io_err(full_path, e))?;
    }
    let total_size = mapping.size.unwrap_or(0);

    if !full_path.exists() {
        // Branch 1 (DepotDownloader: "create new file. need all chunks"):
        // nothing on disk yet, so every chunk is needed.
        let mut file = File::create(full_path).map_err(|e| io_err(full_path, e))?;
        file.set_len(total_size).map_err(|e| io_err(full_path, e))?;
        let all_chunks: Vec<&ChunkData> = mapping.chunks.iter().collect();
        let downloaded =
            download_and_write(source, depot_id, &mut file, full_path, &all_chunks).await?;
        return Ok((downloaded, 0, true));
    }

    if let Some(old) = old_mapping {
        // Branch 2 (DepotDownloader: has an old-manifest entry for this
        // file - diff against it).
        let hash_matches = mapping.sha_content.is_some() && mapping.sha_content == old.sha_content;
        if hash_matches {
            // Whole-file hash already matches the target - assume the
            // existing bytes are correct and leave the file untouched.
            if total_size > 0 {
                source.on_reused(depot_id, total_size);
            }
            return Ok((0, 0, false));
        }

        let diff = diff_chunks(&mapping.chunks, &old.chunks);
        let mut needed: Vec<&ChunkData> = diff.needed;
        let mut confirmed_reuse: Vec<(&ChunkData, &ChunkData)> = Vec::new();
        {
            let mut old_file = File::open(full_path).map_err(|e| io_err(full_path, e))?;
            for (old_chunk, new_chunk) in diff.reuse_candidates {
                let matches = chunk_matches_on_disk(&mut old_file, old_chunk)
                    .map_err(|e| io_err(full_path, e))?;
                if matches {
                    confirmed_reuse.push((old_chunk, new_chunk));
                } else {
                    needed.push(new_chunk);
                }
            }
        }

        let staging_path = full_path.with_extension(append_ext(full_path, "steaminstall-staging"));
        fs::rename(full_path, &staging_path).map_err(|e| io_err(full_path, e))?;

        let mut new_file = File::create(full_path).map_err(|e| io_err(full_path, e))?;
        new_file.set_len(total_size).map_err(|e| io_err(full_path, e))?;

        let mut bytes_reused = 0u64;
        {
            let mut staging_file = File::open(&staging_path).map_err(|e| io_err(&staging_path, e))?;
            for (old_chunk, new_chunk) in &confirmed_reuse {
                let len = old_chunk.cb_original.unwrap_or(0) as usize;
                let mut buf = vec![0u8; len];
                staging_file
                    .seek(SeekFrom::Start(old_chunk.offset.unwrap_or(0)))
                    .map_err(|e| io_err(&staging_path, e))?;
                staging_file
                    .read_exact(&mut buf)
                    .map_err(|e| io_err(&staging_path, e))?;
                new_file
                    .seek(SeekFrom::Start(new_chunk.offset.unwrap_or(0)))
                    .map_err(|e| io_err(full_path, e))?;
                new_file
                    .write_all(&buf)
                    .map_err(|e| io_err(full_path, e))?;
                bytes_reused += len as u64;
            }
        }
        fs::remove_file(&staging_path).map_err(|e| io_err(&staging_path, e))?;
        if bytes_reused > 0 {
            source.on_reused(depot_id, bytes_reused);
        }

        let downloaded =
            download_and_write(source, depot_id, &mut new_file, full_path, &needed).await?;
        return Ok((downloaded, bytes_reused, true));
    }

    // Branch 3 (DepotDownloader: "No old manifest or file not in old
    // manifest. We must validate.") - resuming an install of this *same*
    // manifest: whatever's on disk might already be (partially) correct.
    if full_path.metadata().map(|m| m.len()).unwrap_or(0) != total_size {
        let file = OpenOptions::new()
            .write(true)
            .open(full_path)
            .map_err(|e| io_err(full_path, e))?;
        file.set_len(total_size).map_err(|e| io_err(full_path, e))?;
    }

    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(full_path)
        .map_err(|e| io_err(full_path, e))?;

    let mut needed = Vec::new();
    let mut bytes_already_valid = 0u64;
    for chunk in &mapping.chunks {
        if chunk_matches_on_disk(&mut file, chunk).map_err(|e| io_err(full_path, e))? {
            bytes_already_valid += chunk.cb_original.unwrap_or(0) as u64;
        } else {
            needed.push(chunk);
        }
    }

    if bytes_already_valid > 0 {
        source.on_reused(depot_id, bytes_already_valid);
    }
    if needed.is_empty() {
        return Ok((0, bytes_already_valid, false));
    }

    let downloaded = download_and_write(source, depot_id, &mut file, full_path, &needed).await?;
    Ok((downloaded, bytes_already_valid, true))
}

async fn download_and_write<S: ChunkSource>(
    source: &S,
    depot_id: u32,
    file: &mut File,
    path: &Path,
    chunks: &[&ChunkData],
) -> Result<u64, InstallError<S::Error>> {
    let mut total = 0u64;
    for chunk in chunks {
        let sha = chunk.sha.as_deref().unwrap_or(&[]);
        let expected_adler32 = chunk.crc.unwrap_or(0);
        let bytes = source
            .fetch_chunk(depot_id, sha, expected_adler32)
            .await
            .map_err(InstallError::Chunk)?;
        file.seek(SeekFrom::Start(chunk.offset.unwrap_or(0)))
            .map_err(|e| io_err(path, e))?;
        file.write_all(&bytes).map_err(|e| io_err(path, e))?;
        total += bytes.len() as u64;
    }
    Ok(total)
}

/// `Path::with_extension` replaces the *last* extension rather than
/// appending; for a staging-file suffix we want to append to whatever
/// extension (if any) the real filename already has, so build the new
/// extension string by hand instead.
fn append_ext(path: &Path, suffix: &str) -> String {
    match path.extension().and_then(|e| e.to_str()) {
        Some(existing) => format!("{existing}.{suffix}"),
        None => suffix.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap as StdHashMap;
    use steam_content::adler32;
    use steam_protos::{content_manifest_payload::FileMapping, ContentManifestMetadata, ContentManifestPayload, ContentManifestSignature};

    #[derive(Debug, thiserror::Error)]
    #[error("mock chunk {0:?} not found")]
    struct MockError(Vec<u8>);

    struct MockChunkSource {
        chunks: StdHashMap<Vec<u8>, Vec<u8>>,
    }

    impl ChunkSource for MockChunkSource {
        type Error = MockError;
        async fn fetch_chunk(
            &self,
            _depot_id: u32,
            chunk_sha: &[u8],
            _expected_adler32: u32,
        ) -> Result<Vec<u8>, Self::Error> {
            self.chunks
                .get(chunk_sha)
                .cloned()
                .ok_or_else(|| MockError(chunk_sha.to_vec()))
        }
    }

    fn make_chunk(sha: &[u8], bytes: &[u8], offset: u64) -> ChunkData {
        ChunkData {
            sha: Some(sha.to_vec().into()),
            crc: Some(adler32::adler32(bytes)),
            offset: Some(offset),
            cb_original: Some(bytes.len() as u32),
            cb_compressed: Some(bytes.len() as u32),
        }
    }

    fn manifest_of(mappings: Vec<FileMapping>) -> DepotManifest {
        DepotManifest {
            payload: ContentManifestPayload { mappings },
            metadata: ContentManifestMetadata {
                gid_manifest: Some(1),
                ..Default::default()
            },
            signature: ContentManifestSignature::default(),
        }
    }

    #[tokio::test]
    async fn fresh_install_writes_directory_file_and_chunks_at_offsets() {
        let dir = tempfile::tempdir().unwrap();

        let mut mock = StdHashMap::new();
        mock.insert(b"AAAA".to_vec(), b"hello".to_vec());
        mock.insert(b"BBBB".to_vec(), b" world".to_vec());
        let source = MockChunkSource { chunks: mock };

        let mappings = vec![
            FileMapping {
                filename: Some("bin".to_string()),
                flags: Some(crate::flags::FLAG_DIRECTORY),
                ..Default::default()
            },
            FileMapping {
                filename: Some("bin\\greeting.txt".to_string()),
                size: Some(11),
                sha_content: Some(b"wholefilehash".to_vec().into()),
                chunks: vec![
                    make_chunk(b"AAAA", b"hello", 0),
                    make_chunk(b"BBBB", b" world", 5),
                ],
                ..Default::default()
            },
        ];
        let manifest = manifest_of(mappings);
        let mut state = InstallState::default();

        let stats = install_depot(
            &source,
            InstallRequest {
                depot_id: 440,
                app_id: 440,
                manifest: &manifest,
                old_manifest: None,
                install_dir: dir.path(),
            },
            &mut state,
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(stats.directories_created, 1);
        assert_eq!(stats.files_written, 1);
        assert_eq!(stats.bytes_downloaded, 11);
        assert!(dir.path().join("bin").is_dir());
        let content = fs::read_to_string(dir.path().join("bin").join("greeting.txt")).unwrap();
        assert_eq!(content, "hello world");
        assert_eq!(state.installed_manifest(440), Some(1));
    }

    #[tokio::test]
    async fn resume_same_manifest_only_downloads_the_corrupt_chunk() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("data.bin");
        // Pre-existing file: first chunk already correct, second chunk is
        // garbage (simulating an interrupted previous run).
        fs::write(&file_path, b"helloXXXXXX").unwrap();

        let mut mock = StdHashMap::new();
        mock.insert(b"BBBB".to_vec(), b" world".to_vec());
        let source = MockChunkSource { chunks: mock };

        let mappings = vec![FileMapping {
            filename: Some("data.bin".to_string()),
            size: Some(11),
            chunks: vec![
                make_chunk(b"AAAA", b"hello", 0),
                make_chunk(b"BBBB", b" world", 5),
            ],
            ..Default::default()
        }];
        let manifest = manifest_of(mappings);
        let mut state = InstallState::default();

        let stats = install_depot(
            &source,
            InstallRequest {
                depot_id: 1,
                app_id: 1,
                manifest: &manifest,
                old_manifest: None,
                install_dir: dir.path(),
            },
            &mut state,
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(stats.bytes_downloaded, 6); // only " world"
        assert_eq!(stats.bytes_reused, 5); // "hello" was already valid
        let content = fs::read_to_string(&file_path).unwrap();
        assert_eq!(content, "hello world");
    }

    #[tokio::test]
    async fn diff_update_reuses_unchanged_chunk_and_downloads_changed_one() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("data.bin");
        fs::write(&file_path, b"helloOLD!!").unwrap(); // old: "hello" + "OLD!!"

        let old_mappings = vec![FileMapping {
            filename: Some("data.bin".to_string()),
            size: Some(10),
            sha_content: Some(b"old-hash".to_vec().into()),
            chunks: vec![
                make_chunk(b"AAAA", b"hello", 0),
                make_chunk(b"CCCC", b"OLD!!", 5),
            ],
            ..Default::default()
        }];
        let old_manifest = manifest_of(old_mappings);

        let mut mock = StdHashMap::new();
        mock.insert(b"DDDD".to_vec(), b"NEW!!!".to_vec());
        let source = MockChunkSource { chunks: mock };

        // New manifest: "hello" chunk unchanged (reused), "OLD!!" replaced
        // by "NEW!!!" (downloaded), and the file grew by one byte.
        let new_mappings = vec![FileMapping {
            filename: Some("data.bin".to_string()),
            size: Some(11),
            sha_content: Some(b"new-hash".to_vec().into()),
            chunks: vec![
                make_chunk(b"AAAA", b"hello", 0),
                make_chunk(b"DDDD", b"NEW!!!", 5),
            ],
            ..Default::default()
        }];
        let new_manifest = manifest_of(new_mappings);
        let mut state = InstallState::default();

        let stats = install_depot(
            &source,
            InstallRequest {
                depot_id: 1,
                app_id: 1,
                manifest: &new_manifest,
                old_manifest: Some(&old_manifest),
                install_dir: dir.path(),
            },
            &mut state,
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(stats.bytes_reused, 5);
        assert_eq!(stats.bytes_downloaded, 6);
        let content = fs::read_to_string(&file_path).unwrap();
        assert_eq!(content, "helloNEW!!!");
    }

    #[tokio::test]
    async fn matching_whole_file_hash_skips_the_file_entirely() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("data.bin");
        fs::write(&file_path, b"unchanged!").unwrap();

        let mapping = FileMapping {
            filename: Some("data.bin".to_string()),
            size: Some(10),
            sha_content: Some(b"same-hash".to_vec().into()),
            chunks: vec![make_chunk(b"ZZZZ", b"unchanged!", 0)],
            ..Default::default()
        };
        let old_manifest = manifest_of(vec![mapping.clone()]);
        let new_manifest = manifest_of(vec![mapping]);

        // No chunks registered in the mock source - if this tried to
        // download anything, it would fail.
        let source = MockChunkSource {
            chunks: StdHashMap::new(),
        };
        let mut state = InstallState::default();

        let stats = install_depot(
            &source,
            InstallRequest {
                depot_id: 1,
                app_id: 1,
                manifest: &new_manifest,
                old_manifest: Some(&old_manifest),
                install_dir: dir.path(),
            },
            &mut state,
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(stats.bytes_downloaded, 0);
        assert_eq!(stats.files_unchanged, 1);
    }

    #[tokio::test]
    async fn files_removed_from_the_new_manifest_are_deleted() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("obsolete.txt"), b"bye").unwrap();

        let old_manifest = manifest_of(vec![FileMapping {
            filename: Some("obsolete.txt".to_string()),
            size: Some(3),
            chunks: vec![make_chunk(b"EEEE", b"bye", 0)],
            ..Default::default()
        }]);
        let new_manifest = manifest_of(vec![]);
        let source = MockChunkSource {
            chunks: StdHashMap::new(),
        };
        let mut state = InstallState::default();

        let stats = install_depot(
            &source,
            InstallRequest {
                depot_id: 1,
                app_id: 1,
                manifest: &new_manifest,
                old_manifest: Some(&old_manifest),
                install_dir: dir.path(),
            },
            &mut state,
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(stats.files_deleted, 1);
        assert!(!dir.path().join("obsolete.txt").exists());
    }

    #[tokio::test]
    async fn rejects_path_traversal_in_manifest_filename() {
        let dir = tempfile::tempdir().unwrap();
        let manifest = manifest_of(vec![FileMapping {
            filename: Some("..\\..\\evil.txt".to_string()),
            size: Some(0),
            ..Default::default()
        }]);
        let source = MockChunkSource {
            chunks: StdHashMap::new(),
        };
        let mut state = InstallState::default();

        let err = install_depot(
            &source,
            InstallRequest {
                depot_id: 1,
                app_id: 1,
                manifest: &manifest,
                old_manifest: None,
                install_dir: dir.path(),
            },
            &mut state,
            |_| {},
        )
        .await
        .unwrap_err();
        assert!(matches!(err, InstallError::Path(_)));
    }
}
