//! Matching a file's new chunk list against its previous one by content
//! hash (`ChunkData.sha`), so an update only has to download chunks that
//! actually changed.
//!
//! Ported from DepotDownloader's `ContentDownloader.DownloadSteam3AsyncDepotFile`
//! (the `matchingChunks`/`neededChunks` split): for each chunk the *new*
//! manifest wants, if the *old* manifest's file had a chunk with the same
//! `sha`, it's a reuse candidate (its bytes, once verified against the old
//! file on disk, can just be copied to the new chunk's offset instead of
//! re-downloaded); otherwise it must be downloaded. A chunk's `sha` is its
//! content hash, not tied to a particular offset, so this is a pure
//! content match - chunks can (and do) move between offsets across
//! manifest revisions without needing a re-download.

use steam_protos::content_manifest_payload::file_mapping::ChunkData;

/// The result of matching one file's new chunk list against its old one.
pub struct ChunkDiff<'a> {
    /// New chunks with no matching sha in the old file - must be
    /// downloaded.
    pub needed: Vec<&'a ChunkData>,
    /// `(old_chunk, new_chunk)` pairs with matching content hashes - a
    /// *candidate* reuse, still subject to verifying the old chunk's bytes
    /// on disk before trusting it (see `chunk_verify`).
    pub reuse_candidates: Vec<(&'a ChunkData, &'a ChunkData)>,
}

/// Diff `new_chunks` against `old_chunks` by `sha`. A new chunk with no
/// `sha` at all can never be matched and always ends up in `needed`.
pub fn diff_chunks<'a>(
    new_chunks: &'a [ChunkData],
    old_chunks: &'a [ChunkData],
) -> ChunkDiff<'a> {
    let mut needed = Vec::new();
    let mut reuse_candidates = Vec::new();

    for new_chunk in new_chunks {
        let matched = new_chunk.sha.as_deref().and_then(|new_sha| {
            old_chunks
                .iter()
                .find(|old| old.sha.as_deref() == Some(new_sha))
        });
        match matched {
            Some(old_chunk) => reuse_candidates.push((old_chunk, new_chunk)),
            None => needed.push(new_chunk),
        }
    }

    ChunkDiff {
        needed,
        reuse_candidates,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(sha: &[u8], offset: u64) -> ChunkData {
        ChunkData {
            sha: Some(sha.to_vec().into()),
            crc: Some(0),
            offset: Some(offset),
            cb_original: Some(4),
            cb_compressed: Some(4),
        }
    }

    #[test]
    fn matches_by_sha_regardless_of_offset_move() {
        let old = vec![chunk(b"AAAA", 0), chunk(b"BBBB", 4)];
        // In the new manifest, chunk "BBBB" moved to offset 0 and "AAAA" to
        // offset 4 - still a valid reuse for both, matched by content.
        let new = vec![chunk(b"BBBB", 0), chunk(b"AAAA", 4)];

        let diff = diff_chunks(&new, &old);
        assert!(diff.needed.is_empty());
        assert_eq!(diff.reuse_candidates.len(), 2);
    }

    #[test]
    fn unmatched_new_chunk_is_needed() {
        let old = vec![chunk(b"AAAA", 0)];
        let new = vec![chunk(b"AAAA", 0), chunk(b"CCCC", 4)];

        let diff = diff_chunks(&new, &old);
        assert_eq!(diff.needed.len(), 1);
        assert_eq!(diff.needed[0].sha.as_deref(), Some(&b"CCCC"[..]));
        assert_eq!(diff.reuse_candidates.len(), 1);
    }

    #[test]
    fn empty_old_file_means_everything_needed() {
        let new = vec![chunk(b"AAAA", 0), chunk(b"BBBB", 4)];
        let diff = diff_chunks(&new, &[]);
        assert_eq!(diff.needed.len(), 2);
        assert!(diff.reuse_candidates.is_empty());
    }

    #[test]
    fn chunk_with_no_sha_is_never_matched() {
        let old = vec![ChunkData {
            sha: None,
            ..chunk(b"AAAA", 0)
        }];
        let new = vec![ChunkData {
            sha: None,
            ..chunk(b"AAAA", 0)
        }];
        let diff = diff_chunks(&new, &old);
        assert_eq!(diff.needed.len(), 1);
        assert!(diff.reuse_candidates.is_empty());
    }
}
