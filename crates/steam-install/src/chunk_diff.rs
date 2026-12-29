use steam_protos::content_manifest_payload::file_mapping::ChunkData;

pub struct ChunkDiff<'a> {

    pub needed: Vec<&'a ChunkData>,

    pub reuse_candidates: Vec<(&'a ChunkData, &'a ChunkData)>,
}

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
