use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use steam_content::DepotManifest;
use steam_protos::content_manifest_payload::{file_mapping::ChunkData, FileMapping};
use thiserror::Error;

use crate::atomic;
use crate::chunk_diff::diff_chunks;
use crate::chunk_verify::chunk_matches_on_disk;
use crate::flags::{is_directory, is_symlink};
use crate::path::{ensure_no_symlinks, sanitize_link_target, sanitize_relative_path, PathError};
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

    pub warnings: Vec<String>,
}

pub struct InstallRequest<'a> {
    pub depot_id: u32,
    pub app_id: u32,
    pub manifest: &'a DepotManifest,

    pub old_manifest: Option<&'a DepotManifest>,
    pub install_dir: &'a Path,
}

pub async fn install_depot<S: ChunkSource>(
    source: &S,
    request: InstallRequest<'_>,
    state: &mut InstallState,
    on_file_done: impl FnMut(&str),
) -> Result<InstallStats, InstallError<S::Error>> {
    install_depot_inner(source, request, state, None, on_file_done).await
}

pub async fn install_depot_staged<S: ChunkSource>(
    source: &S,
    request: InstallRequest<'_>,
    state: &mut InstallState,
    transaction: &mut UpdateTransaction,
    on_file_done: impl FnMut(&str),
) -> Result<InstallStats, InstallError<S::Error>> {
    install_depot_inner(source, request, state, Some(transaction), on_file_done).await
}

async fn install_depot_inner<S: ChunkSource>(
    source: &S,
    request: InstallRequest<'_>,
    state: &mut InstallState,
    mut transaction: Option<&mut UpdateTransaction>,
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

    let mut new_names: HashSet<String> = HashSet::new();

    let mut local_staging = if transaction.is_none() {
        Some(UpdateStaging::new(install_dir))
    } else {
        None
    };
    let stage_all_files = transaction.is_some() || old_manifest.is_some();

    for mapping in &manifest.payload.mappings {
        let Some(filename) = mapping.filename.as_deref() else {
            continue;
        };
        new_names.insert(filename.to_lowercase());
        let flags = mapping.flags.unwrap_or(0);
        let rel = sanitize_relative_path(filename)?;
        let full_path = install_dir.join(&rel);

        if is_directory(flags) {
            ensure_no_symlinks(install_dir, &rel, true)?;
            fs::create_dir_all(&full_path).map_err(|e| io_err(&full_path, e))?;
            stats.directories_created += 1;
            on_file_done(filename);
            continue;
        }

        if is_symlink(flags, mapping.linktarget.as_deref()) {
            let target = mapping.linktarget.as_deref().unwrap_or_default();
            let safe_target = sanitize_link_target(target)?;
            let safe_target = safe_target.to_string_lossy().into_owned();

            ensure_no_symlinks(install_dir, &rel, false)?;
            let created = create_symlink_best_effort(&full_path, &safe_target)
                .map_err(|e| io_err(&full_path, e))?;
            stats.symlinks_created += 1;
            if !created {
                stats.warnings.push(format!(
                    "{filename}: couldn't create a real symlink to {safe_target:?} (likely missing \
                     privilege/Developer Mode on Windows) - used a fallback instead"
                ));
            }
            on_file_done(filename);
            continue;
        }

        ensure_no_symlinks(install_dir, &rel, true)?;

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
        let temp_path = if stage_all_files {
            Some(UpdateStaging::temp_path(&full_path))
        } else {
            None
        };
        let staging = match transaction.as_deref_mut() {
            Some(tx) => Some(&mut tx.staging),
            None => local_staging.as_mut(),
        };
        let (downloaded, reused, changed) = install_one_file(
            source,
            depot_id,
            mapping,
            old_mapping,
            &full_path,
            temp_path.as_deref(),
            staging,
        )
        .await?;
        stats.bytes_downloaded += downloaded;
        stats.bytes_reused += reused;
        if changed {
            stats.files_written += 1;
        } else {
            stats.files_unchanged += 1;
        }
        if let Some(temp) = temp_path {
            let staging = match transaction.as_deref_mut() {
                Some(tx) => &mut tx.staging,
                None => local_staging.as_mut().expect("staging exists without a transaction"),
            };
            if changed {
                staging.stage(temp, full_path.clone());
            } else {
                let _ = fs::remove_file(temp);
            }
        }
        on_file_done(filename);
    }

    if let Some(old) = old_manifest {
        let mut obsolete = Vec::new();
        for old_mapping in &old.payload.mappings {
            let Some(name) = old_mapping.filename.as_deref() else {
                continue;
            };
            if new_names.contains(&name.to_lowercase()) {
                continue;
            }
            if is_directory(old_mapping.flags.unwrap_or(0)) {

                continue;
            }
            let rel = sanitize_relative_path(name)?;
            ensure_no_symlinks(install_dir, &rel, false)?;
            let full_path = install_dir.join(rel);

            if fs::symlink_metadata(&full_path)
                .map(|metadata| metadata.file_type().is_file())
                .unwrap_or(false)
            {
                obsolete.push(full_path);
            }
        }
        match transaction.as_mut() {
            Some(tx) => tx.obsolete.extend(obsolete),
            None => {
                let deleted = local_staging
                    .as_mut()
                    .expect("local staging exists without a transaction")
                    .commit(obsolete)
                    .map_err(|e| io_err(install_dir, e))?;
                stats.files_deleted += deleted as u32;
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

pub struct UpdateTransaction {
    staging: UpdateStaging,
    obsolete: Vec<PathBuf>,
}

impl UpdateTransaction {
    pub fn new(install_dir: &Path) -> Self {
        Self {
            staging: UpdateStaging::new(install_dir),
            obsolete: Vec::new(),
        }
    }

    pub fn commit(&mut self) -> std::io::Result<usize> {
        let obsolete = std::mem::take(&mut self.obsolete);
        self.staging.commit(obsolete)
    }
}

const UPDATE_TEMP_SUFFIX: &str = "rustysteam-new";
const UPDATE_BACKUP_SUFFIX: &str = "rustysteam-old";
const UPDATE_JOURNAL_FILE: &str = ".rustysteam-update.json";
const UPDATE_STAGING_FILE: &str = ".rustysteam-staging";

fn sibling_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let Some(name) = path.file_name() else {
        return path.to_path_buf();
    };
    let mut name = name.to_os_string();
    name.push(format!(".{suffix}"));
    path.with_file_name(name)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct JournalEntry {
    final_path: PathBuf,
    backup_path: PathBuf,
    temp_path: Option<PathBuf>,
    had_original: bool,
}

struct StagedFile {
    temp: PathBuf,
    final_path: PathBuf,
}

struct UpdateStaging {
    install_dir: PathBuf,
    files: Vec<StagedFile>,
    noted: HashSet<PathBuf>,
}

impl UpdateStaging {
    fn new(install_dir: &Path) -> Self {
        let noted = staging_paths(install_dir)
            .into_iter()
            .filter_map(|path| path.strip_prefix(install_dir).ok().map(Path::to_path_buf))
            .collect();
        Self {
            install_dir: install_dir.to_path_buf(),
            files: Vec::new(),
            noted,
        }
    }

    fn temp_path(final_path: &Path) -> PathBuf {
        sibling_with_suffix(final_path, UPDATE_TEMP_SUFFIX)
    }

    fn record_partial(&mut self, temp_path: &Path) {
        let Ok(relative) = temp_path.strip_prefix(&self.install_dir) else {
            return;
        };
        if !self.noted.insert(relative.to_path_buf()) {
            return;
        }
        let line = format!("{}\n", relative.to_string_lossy().replace('\\', "/"));
        let journal = self.install_dir.join(UPDATE_STAGING_FILE);
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&journal) {
            let _ = file.write_all(line.as_bytes());
        }
    }

    fn stage(&mut self, temp: PathBuf, final_path: PathBuf) {
        self.files.push(StagedFile { temp, final_path });
    }

    fn commit(&mut self, obsolete: Vec<PathBuf>) -> std::io::Result<usize> {
        let staging_file = self.install_dir.join(UPDATE_STAGING_FILE);
        if self.files.is_empty() && obsolete.is_empty() {
            let _ = fs::remove_file(&staging_file);
            return Ok(0);
        }
        let mut entries = Vec::new();
        for file in &self.files {
            entries.push(JournalEntry {
                final_path: file.final_path.clone(),
                backup_path: sibling_with_suffix(&file.final_path, UPDATE_BACKUP_SUFFIX),
                temp_path: Some(file.temp.clone()),
                had_original: file.final_path.is_file(),
            });
        }
        let deleted = obsolete.len();
        for path in obsolete {
            entries.push(JournalEntry {
                backup_path: sibling_with_suffix(&path, UPDATE_BACKUP_SUFFIX),
                final_path: path,
                temp_path: None,
                had_original: true,
            });
        }
        let journal_path = self.install_dir.join(UPDATE_JOURNAL_FILE);
        let json = serde_json::to_vec(&entries)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        atomic::write(&journal_path, &json)?;
        if let Err(error) = commit_entries(&entries) {
            rollback_entries(&entries);
            let _ = fs::remove_file(&journal_path);
            let _ = fs::remove_file(&staging_file);
            return Err(error);
        }

        let _ = fs::remove_file(&journal_path);
        let _ = fs::remove_file(&staging_file);
        for entry in &entries {
            if entry.had_original {
                let _ = fs::remove_file(&entry.backup_path);
            }
        }
        Ok(deleted)
    }
}

fn staging_paths(install_dir: &Path) -> Vec<PathBuf> {
    let Ok(text) = fs::read_to_string(install_dir.join(UPDATE_STAGING_FILE)) else {
        return Vec::new();
    };
    let suffix = format!(".{UPDATE_TEMP_SUFFIX}");
    text.lines()
        .filter_map(|line| {
            let rel = sanitize_relative_path(line.trim()).ok()?;
            let name = rel.file_name()?.to_str()?;
            name.ends_with(&suffix).then(|| install_dir.join(rel))
        })
        .collect()
}

pub fn discard_update_staging(install_dir: &Path) {
    for path in staging_paths(install_dir) {
        let _ = fs::remove_file(path);
    }
    let _ = fs::remove_file(install_dir.join(UPDATE_STAGING_FILE));
}

fn commit_entries(entries: &[JournalEntry]) -> std::io::Result<()> {
    for entry in entries {
        if entry.had_original {
            let _ = fs::remove_file(&entry.backup_path);

            if fs::hard_link(&entry.final_path, &entry.backup_path).is_err() {
                fs::rename(&entry.final_path, &entry.backup_path)?;
            }
        }
        match &entry.temp_path {
            Some(temp) => {
                fs::rename(temp, &entry.final_path)?;
            }
            None => {
                if entry.final_path.exists() {
                    fs::remove_file(&entry.final_path)?;
                }
            }
        }
    }
    Ok(())
}

fn rollback_entries(entries: &[JournalEntry]) {
    for entry in entries.iter().rev() {
        if entry.had_original {
            if entry.backup_path.exists() {
                if entry.final_path.exists() {
                    let _ = fs::remove_file(&entry.final_path);
                }
                let _ = fs::rename(&entry.backup_path, &entry.final_path);
            }
        } else if entry.final_path.exists() {
            let _ = fs::remove_file(&entry.final_path);
        }
        if let Some(temp) = &entry.temp_path {
            let _ = fs::remove_file(temp);
        }
    }
}

pub fn recover_update_transaction(install_dir: &Path) {
    let journal_path = install_dir.join(UPDATE_JOURNAL_FILE);
    let Ok(text) = fs::read_to_string(&journal_path) else {
        return;
    };
    if let Ok(entries) = serde_json::from_str::<Vec<JournalEntry>>(&text) {
        rollback_entries(&entries);
    }
    let _ = fs::remove_file(&journal_path);
}

type ChunkKey = (u64, u32, Vec<u8>);

fn chunk_key(chunk: &ChunkData) -> ChunkKey {
    (
        chunk.offset.unwrap_or(0),
        chunk.cb_original.unwrap_or(0),
        chunk.sha.as_deref().unwrap_or(&[]).to_vec(),
    )
}

fn copy_chunk(old: &mut File, new: &mut File, old_offset: u64, new_offset: u64, len: usize) -> std::io::Result<()> {
    let mut buf = vec![0u8; len];
    old.seek(SeekFrom::Start(old_offset))?;
    old.read_exact(&mut buf)?;
    new.seek(SeekFrom::Start(new_offset))?;
    new.write_all(&buf)?;
    Ok(())
}

async fn install_one_file<S: ChunkSource>(
    source: &S,
    depot_id: u32,
    mapping: &FileMapping,
    old_mapping: Option<&FileMapping>,
    full_path: &Path,
    temp_path: Option<&Path>,
    staging: Option<&mut UpdateStaging>,
) -> Result<(u64, u64, bool), InstallError<S::Error>> {
    if let Some(parent) = full_path.parent() {
        fs::create_dir_all(parent).map_err(|e| io_err(full_path, e))?;
    }
    let total_size = mapping.size.unwrap_or(0);

    if let Some(temp) = temp_path {
        return prepare_update_file(source, depot_id, mapping, old_mapping, full_path, temp, staging).await;
    }

    if !full_path.exists() {

        let mut file = File::create(full_path).map_err(|e| io_err(full_path, e))?;
        file.set_len(total_size).map_err(|e| io_err(full_path, e))?;
        let all_chunks: Vec<&ChunkData> = mapping.chunks.iter().collect();
        let downloaded =
            download_and_write(source, depot_id, &mut file, full_path, &all_chunks).await?;
        return Ok((downloaded, 0, true));
    }

    if let Some(old) = old_mapping {

        let temp = sibling_with_suffix(full_path, UPDATE_TEMP_SUFFIX);
        let _ = fs::remove_file(&temp);
        let result = prepare_update_file(source, depot_id, mapping, Some(old), full_path, &temp, None).await;
        match result {
            Ok((downloaded, reused, true)) => {
                if let Err(error) = fs::rename(&temp, full_path) {
                    let _ = fs::remove_file(&temp);
                    return Err(io_err(full_path, error));
                }
                return Ok((downloaded, reused, true));
            }
            Ok((downloaded, reused, false)) => {
                let _ = fs::remove_file(&temp);
                return Ok((downloaded, reused, false));
            }
            Err(error) => {
                let _ = fs::remove_file(&temp);
                return Err(error);
            }
        }
    }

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

async fn prepare_update_file<S: ChunkSource>(
    source: &S,
    depot_id: u32,
    mapping: &FileMapping,
    old_mapping: Option<&FileMapping>,
    full_path: &Path,
    temp_path: &Path,
    staging: Option<&mut UpdateStaging>,
) -> Result<(u64, u64, bool), InstallError<S::Error>> {
    if let Some(parent) = temp_path.parent() {
        fs::create_dir_all(parent).map_err(|e| io_err(temp_path, e))?;
    }
    let total_size = mapping.size.unwrap_or(0);
    if let Some(old) = old_mapping {
        let hash_matches = mapping.sha_content.is_some() && mapping.sha_content == old.sha_content;
        let intact = hash_matches
            && full_path.is_file()
            && full_path.metadata().map(|meta| meta.len()).unwrap_or(u64::MAX) == total_size;
        if intact {
            let _ = fs::remove_file(temp_path);
            if total_size > 0 {
                source.on_reused(depot_id, total_size);
            }
            return Ok((0, 0, false));
        }
    }
    if let Some(staging) = staging {
        staging.record_partial(temp_path);
    }
    let temp_kind = fs::symlink_metadata(temp_path).map(|meta| meta.file_type()).ok();
    let mut new_file = if temp_kind.map(|kind| kind.is_file()).unwrap_or(false) {
        OpenOptions::new()
            .read(true)
            .write(true)
            .open(temp_path)
            .map_err(|e| io_err(temp_path, e))?
    } else {
        if temp_kind.is_some() {
            let _ = fs::remove_file(temp_path);
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .open(temp_path)
            .map_err(|e| io_err(temp_path, e))?;
        file.set_len(total_size).map_err(|e| io_err(temp_path, e))?;
        file
    };
    if new_file.metadata().map(|meta| meta.len()).unwrap_or(u64::MAX) != total_size {
        new_file.set_len(total_size).map_err(|e| io_err(temp_path, e))?;
    }

    let mut staged: HashSet<ChunkKey> = HashSet::new();
    let mut bytes_reused = 0u64;
    for chunk in &mapping.chunks {
        if chunk_matches_on_disk(&mut new_file, chunk).map_err(|e| io_err(temp_path, e))? {
            bytes_reused += chunk.cb_original.unwrap_or(0) as u64;
            staged.insert(chunk_key(chunk));
        }
    }

    let mut needed: Vec<&ChunkData> = Vec::new();
    let mut copies: Vec<(&ChunkData, &ChunkData)> = Vec::new();
    let existing = full_path.is_file();
    if let Some(old) = old_mapping {
        let diff = diff_chunks(&mapping.chunks, &old.chunks);
        for chunk in diff.needed {
            if !staged.contains(&chunk_key(chunk)) {
                needed.push(chunk);
            }
        }
        if existing {
            let mut old_file = File::open(full_path).map_err(|e| io_err(full_path, e))?;
            for (old_chunk, new_chunk) in diff.reuse_candidates {
                if staged.contains(&chunk_key(new_chunk)) {
                    continue;
                }
                if chunk_matches_on_disk(&mut old_file, old_chunk).map_err(|e| io_err(full_path, e))? {
                    copies.push((old_chunk, new_chunk));
                } else {
                    needed.push(new_chunk);
                }
            }
        } else {
            for (_, new_chunk) in diff.reuse_candidates {
                if !staged.contains(&chunk_key(new_chunk)) {
                    needed.push(new_chunk);
                }
            }
        }
    } else if existing {
        let mut old_file = File::open(full_path).map_err(|e| io_err(full_path, e))?;
        for chunk in &mapping.chunks {
            if staged.contains(&chunk_key(chunk)) {
                continue;
            }
            if chunk_matches_on_disk(&mut old_file, chunk).map_err(|e| io_err(full_path, e))? {
                copies.push((chunk, chunk));
            } else {
                needed.push(chunk);
            }
        }
    } else {
        for chunk in &mapping.chunks {
            if !staged.contains(&chunk_key(chunk)) {
                needed.push(chunk);
            }
        }
    }

    if existing {
        let mut old_file = File::open(full_path).map_err(|e| io_err(full_path, e))?;
        for (old_chunk, new_chunk) in &copies {
            let len = old_chunk.cb_original.unwrap_or(0) as usize;
            copy_chunk(
                &mut old_file,
                &mut new_file,
                old_chunk.offset.unwrap_or(0),
                new_chunk.offset.unwrap_or(0),
                len,
            )
            .map_err(|e| io_err(temp_path, e))?;
            bytes_reused += len as u64;
        }
    }
    let downloaded = download_and_write(source, depot_id, &mut new_file, temp_path, &needed).await?;
    new_file.sync_all().map_err(|e| io_err(temp_path, e))?;
    if bytes_reused > 0 {
        source.on_reused(depot_id, bytes_reused);
    }
    Ok((downloaded, bytes_reused, true))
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
            integrity_warnings: Vec::new(),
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

        assert_eq!(stats.bytes_downloaded, 6);
        assert_eq!(stats.bytes_reused, 5);
        let content = fs::read_to_string(&file_path).unwrap();
        assert_eq!(content, "hello world");
    }

    #[tokio::test]
    async fn diff_update_reuses_unchanged_chunk_and_downloads_changed_one() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("data.bin");
        fs::write(&file_path, b"helloOLD!!").unwrap();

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
    async fn matching_whole_file_hash_still_restores_a_damaged_file() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("data.bin");
        fs::write(&file_path, b"short").unwrap();

        let mapping = FileMapping {
            filename: Some("data.bin".to_string()),
            size: Some(10),
            sha_content: Some(b"same-hash".to_vec().into()),
            chunks: vec![make_chunk(b"ZZZZ", b"unchanged!", 0)],
            ..Default::default()
        };
        let old_manifest = manifest_of(vec![mapping.clone()]);
        let new_manifest = manifest_of(vec![mapping]);
        let mut chunks = StdHashMap::new();
        chunks.insert(b"ZZZZ".to_vec(), b"unchanged!".to_vec());
        let source = MockChunkSource { chunks };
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

        assert_eq!(stats.bytes_downloaded, 10);
        assert_eq!(fs::read(&file_path).unwrap(), b"unchanged!");
    }

    #[tokio::test]
    async fn staged_update_without_old_manifest_swaps_only_at_commit() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("data.bin");
        fs::write(&file_path, b"old!").unwrap();

        let mapping = FileMapping {
            filename: Some("data.bin".to_string()),
            size: Some(4),
            sha_content: Some(b"new-hash".to_vec().into()),
            chunks: vec![make_chunk(b"NEWW", b"new!", 0)],
            ..Default::default()
        };
        let manifest = manifest_of(vec![mapping]);
        let mut chunks = StdHashMap::new();
        chunks.insert(b"NEWW".to_vec(), b"new!".to_vec());
        let source = MockChunkSource { chunks };
        let mut state = InstallState::default();
        let mut transaction = UpdateTransaction::new(dir.path());

        install_depot_staged(
            &source,
            InstallRequest {
                depot_id: 1,
                app_id: 1,
                manifest: &manifest,
                old_manifest: None,
                install_dir: dir.path(),
            },
            &mut state,
            &mut transaction,
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(fs::read(&file_path).unwrap(), b"old!");
        transaction.commit().unwrap();
        assert_eq!(fs::read(&file_path).unwrap(), b"new!");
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

    #[tokio::test]
    async fn rejects_absolute_and_traversal_symlink_targets() {
        for target in [
            "/etc/passwd",
            "\\\\server\\share\\file",
            "..\\outside\\file",
            "C:\\Windows\\win.ini",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let manifest = manifest_of(vec![FileMapping {
                filename: Some("link".to_string()),
                flags: Some(crate::flags::FLAG_SYMLINK),
                linktarget: Some(target.to_string()),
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
            assert!(matches!(err, InstallError::Path(_)), "{target:?}: {err:?}");
            assert!(fs::symlink_metadata(dir.path().join("link")).is_err());
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn refuses_to_write_through_an_existing_symlinked_directory() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("sub")).unwrap();
        let manifest = manifest_of(vec![FileMapping {
            filename: Some("sub/evil.txt".to_string()),
            size: Some(4),
            chunks: vec![make_chunk(b"EVIL", b"evil", 0)],
            ..Default::default()
        }]);
        let mut chunks = StdHashMap::new();
        chunks.insert(b"EVIL".to_vec(), b"evil".to_vec());
        let source = MockChunkSource { chunks };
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
        assert!(
            matches!(err, InstallError::Path(PathError::SymlinkInPath(_))),
            "{err:?}"
        );
        assert!(!outside.path().join("evil.txt").exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn refuses_to_overwrite_a_symlinked_file() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let victim = outside.path().join("victim.txt");
        fs::write(&victim, b"safe").unwrap();
        std::os::unix::fs::symlink(&victim, dir.path().join("data.bin")).unwrap();
        let manifest = manifest_of(vec![FileMapping {
            filename: Some("data.bin".to_string()),
            size: Some(4),
            chunks: vec![make_chunk(b"EVIL", b"evil", 0)],
            ..Default::default()
        }]);
        let mut chunks = StdHashMap::new();
        chunks.insert(b"EVIL".to_vec(), b"evil".to_vec());
        let source = MockChunkSource { chunks };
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
        assert!(
            matches!(err, InstallError::Path(PathError::SymlinkInPath(_))),
            "{err:?}"
        );
        assert_eq!(fs::read_to_string(&victim).unwrap(), "safe");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn refuses_entries_under_a_manifest_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let manifest = manifest_of(vec![
            FileMapping {
                filename: Some("alias".to_string()),
                flags: Some(crate::flags::FLAG_SYMLINK),
                linktarget: Some("real".to_string()),
                ..Default::default()
            },
            FileMapping {
                filename: Some("alias/evil.txt".to_string()),
                size: Some(4),
                chunks: vec![make_chunk(b"EVIL", b"evil", 0)],
                ..Default::default()
            },
        ]);
        let mut chunks = StdHashMap::new();
        chunks.insert(b"EVIL".to_vec(), b"evil".to_vec());
        let source = MockChunkSource { chunks };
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
        assert!(
            matches!(err, InstallError::Path(PathError::SymlinkInPath(_))),
            "{err:?}"
        );
        assert!(!dir.path().join("real").join("evil.txt").exists());
        assert!(!dir.path().join("alias").join("evil.txt").exists());
    }

    struct PendingSource;

    impl ChunkSource for PendingSource {
        type Error = MockError;
        async fn fetch_chunk(
            &self,
            _depot_id: u32,
            chunk_sha: &[u8],
            _expected_adler32: u32,
        ) -> Result<Vec<u8>, Self::Error> {
            let _ = chunk_sha;
            std::future::pending::<Result<Vec<u8>, Self::Error>>().await
        }
    }

    fn update_manifests() -> (DepotManifest, DepotManifest) {
        let old = manifest_of(vec![FileMapping {
            filename: Some("data.bin".to_string()),
            size: Some(10),
            sha_content: Some(b"old-hash".to_vec().into()),
            chunks: vec![
                make_chunk(b"AAAA", b"hello", 0),
                make_chunk(b"CCCC", b"OLD!!", 5),
            ],
            ..Default::default()
        }]);
        let new = manifest_of(vec![FileMapping {
            filename: Some("data.bin".to_string()),
            size: Some(11),
            sha_content: Some(b"new-hash".to_vec().into()),
            chunks: vec![
                make_chunk(b"AAAA", b"hello", 0),
                make_chunk(b"DDDD", b"NEW!!!", 5),
            ],
            ..Default::default()
        }]);
        (old, new)
    }

    #[tokio::test]
    async fn failed_update_keeps_the_old_file_and_staged_files_for_resume() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("data.bin");
        fs::write(&file_path, b"helloOLD!!").unwrap();
        let (old_manifest, new_manifest) = update_manifests();

        let source = MockChunkSource {
            chunks: StdHashMap::new(),
        };
        let mut state = InstallState::default();

        let err = install_depot(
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
        .unwrap_err();

        assert!(matches!(err, InstallError::Chunk(_)));
        assert_eq!(fs::read_to_string(&file_path).unwrap(), "helloOLD!!");
        assert!(dir.path().join("data.bin.rustysteam-new").exists());
        assert!(dir.path().join(".rustysteam-staging").exists());
        assert!(!dir.path().join("data.bin.rustysteam-old").exists());
        assert!(!dir.path().join(".rustysteam-update.json").exists());

        discard_update_staging(dir.path());
        assert!(!dir.path().join("data.bin.rustysteam-new").exists());
        assert!(!dir.path().join(".rustysteam-staging").exists());
    }

    #[tokio::test]
    async fn cancelled_update_leaves_the_old_file_intact() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("data.bin");
        fs::write(&file_path, b"helloOLD!!").unwrap();
        let (old_manifest, new_manifest) = update_manifests();
        let source = PendingSource;
        let mut state = InstallState::default();

        let future = install_depot(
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
        );
        let result = tokio::time::timeout(std::time::Duration::from_millis(40), future).await;

        assert!(result.is_err(), "the update is dropped while it waits for a chunk");
        assert_eq!(fs::read_to_string(&file_path).unwrap(), "helloOLD!!");
        assert!(dir.path().join("data.bin.rustysteam-new").is_file());
        assert!(!dir.path().join("data.bin.rustysteam-old").exists());
        assert!(!dir.path().join(".rustysteam-update.json").exists());
    }

    #[test]
    fn crash_journal_rolls_back_to_the_old_files() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("data.bin");
        let backup = sibling_with_suffix(&file_path, UPDATE_BACKUP_SUFFIX);
        let temp = sibling_with_suffix(&file_path, UPDATE_TEMP_SUFFIX);

        fs::write(&file_path, b"helloNEW!!!").unwrap();
        fs::write(&backup, b"helloOLD!!").unwrap();
        fs::write(&temp, b"partial").unwrap();
        let entries = vec![JournalEntry {
            final_path: file_path.clone(),
            backup_path: backup.clone(),
            temp_path: Some(temp.clone()),
            had_original: true,
        }];
        fs::write(
            dir.path().join(UPDATE_JOURNAL_FILE),
            serde_json::to_vec(&entries).unwrap(),
        )
        .unwrap();

        recover_update_transaction(dir.path());

        assert_eq!(fs::read_to_string(&file_path).unwrap(), "helloOLD!!");
        assert!(!backup.exists());
        assert!(!temp.exists());
        assert!(!dir.path().join(UPDATE_JOURNAL_FILE).exists());
    }

    #[tokio::test]
    async fn a_failed_later_depot_keeps_the_old_files_of_the_first_depot() {
        let dir = tempfile::tempdir().unwrap();
        let one = dir.path().join("one.bin");
        let two = dir.path().join("two.bin");
        fs::write(&one, b"old1").unwrap();
        fs::write(&two, b"old2").unwrap();

        let make = |name: &str, old_sha: &[u8], old_bytes: &[u8], new_sha: &[u8], new_bytes: &[u8]| {
            let old = manifest_of(vec![FileMapping {
                filename: Some(name.to_string()),
                size: Some(old_bytes.len() as u64),
                sha_content: Some(b"old".to_vec().into()),
                chunks: vec![make_chunk(old_sha, old_bytes, 0)],
                ..Default::default()
            }]);
            let new = manifest_of(vec![FileMapping {
                filename: Some(name.to_string()),
                size: Some(new_bytes.len() as u64),
                sha_content: Some(b"new".to_vec().into()),
                chunks: vec![make_chunk(new_sha, new_bytes, 0)],
                ..Default::default()
            }]);
            (old, new)
        };
        let (old_one, new_one) = make("one.bin", b"AAAA", b"old1", b"ONE!", b"new1");
        let (old_two, new_two) = make("two.bin", b"BBBB", b"old2", b"MISS", b"new2");

        let mut chunks = StdHashMap::new();
        chunks.insert(b"ONE!".to_vec(), b"new1".to_vec());
        let source = MockChunkSource { chunks };
        let mut state = InstallState::default();
        let mut tx = UpdateTransaction::new(dir.path());

        install_depot_staged(
            &source,
            InstallRequest {
                depot_id: 1,
                app_id: 1,
                manifest: &new_one,
                old_manifest: Some(&old_one),
                install_dir: dir.path(),
            },
            &mut state,
            &mut tx,
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(fs::read_to_string(&one).unwrap(), "old1");

        let err = install_depot_staged(
            &source,
            InstallRequest {
                depot_id: 2,
                app_id: 1,
                manifest: &new_two,
                old_manifest: Some(&old_two),
                install_dir: dir.path(),
            },
            &mut state,
            &mut tx,
            |_| {},
        )
        .await
        .unwrap_err();
        assert!(matches!(err, InstallError::Chunk(_)));
        drop(tx);

        assert_eq!(fs::read_to_string(&one).unwrap(), "old1");
        assert_eq!(fs::read_to_string(&two).unwrap(), "old2");
        assert!(dir.path().join("one.bin.rustysteam-new").is_file());
        assert!(dir.path().join("two.bin.rustysteam-new").is_file());
        assert!(!dir.path().join(UPDATE_JOURNAL_FILE).exists());
        discard_update_staging(dir.path());
        assert!(!dir.path().join("one.bin.rustysteam-new").exists());
        assert!(!dir.path().join("two.bin.rustysteam-new").exists());
    }

    #[tokio::test]
    async fn paused_update_reuses_staged_files_and_downloads_only_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let one = dir.path().join("one.bin");
        let two = dir.path().join("two.bin");
        fs::write(&one, b"old1").unwrap();
        fs::write(&two, b"old2").unwrap();

        let mapping = |name: &str, size: u64, sha: &[u8], chunk_sha: &[u8], bytes: &[u8]| FileMapping {
            filename: Some(name.to_string()),
            size: Some(size),
            sha_content: Some(sha.to_vec().into()),
            chunks: vec![make_chunk(chunk_sha, bytes, 0)],
            ..Default::default()
        };
        let old = manifest_of(vec![
            mapping("one.bin", 4, b"old-one", b"AAAA", b"old1"),
            mapping("two.bin", 4, b"old-two", b"BBBB", b"old2"),
        ]);
        let new = manifest_of(vec![
            mapping("one.bin", 4, b"new-one", b"ONE!", b"new1"),
            mapping("two.bin", 4, b"new-two", b"TWO!", b"new2"),
        ]);

        let mut first_chunks = StdHashMap::new();
        first_chunks.insert(b"ONE!".to_vec(), b"new1".to_vec());
        let first_source = MockChunkSource { chunks: first_chunks };
        let mut state = InstallState::default();
        let mut tx = UpdateTransaction::new(dir.path());
        let error = install_depot_staged(
            &first_source,
            InstallRequest {
                depot_id: 1,
                app_id: 1,
                manifest: &new,
                old_manifest: Some(&old),
                install_dir: dir.path(),
            },
            &mut state,
            &mut tx,
            |_| {},
        )
        .await
        .unwrap_err();
        assert!(matches!(error, InstallError::Chunk(_)));
        drop(tx);
        assert_eq!(fs::read_to_string(&one).unwrap(), "old1");
        assert!(dir.path().join("one.bin.rustysteam-new").is_file());

        let mut second_chunks = StdHashMap::new();
        second_chunks.insert(b"TWO!".to_vec(), b"new2".to_vec());
        let second_source = MockChunkSource { chunks: second_chunks };
        let mut tx = UpdateTransaction::new(dir.path());
        let stats = install_depot_staged(
            &second_source,
            InstallRequest {
                depot_id: 1,
                app_id: 1,
                manifest: &new,
                old_manifest: Some(&old),
                install_dir: dir.path(),
            },
            &mut state,
            &mut tx,
            |_| {},
        )
        .await
        .unwrap();
        assert_eq!(stats.bytes_downloaded, 4, "only the missing chunk is downloaded");
        assert!(stats.bytes_reused >= 4, "the staged file counts as reused");
        tx.commit().unwrap();
        assert_eq!(fs::read_to_string(&one).unwrap(), "new1");
        assert_eq!(fs::read_to_string(&two).unwrap(), "new2");
        assert!(!dir.path().join("one.bin.rustysteam-new").exists());
        assert!(!dir.path().join("two.bin.rustysteam-new").exists());
        assert!(!dir.path().join(UPDATE_STAGING_FILE).exists());
    }
}
