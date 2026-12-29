use std::io::{self, Read, Seek, SeekFrom};

use steam_protos::content_manifest_payload::file_mapping::ChunkData;

pub fn chunk_matches_on_disk<F: Read + Seek>(
    file: &mut F,
    chunk: &ChunkData,
) -> io::Result<bool> {
    let offset = chunk.offset.unwrap_or(0);
    let len = chunk.cb_original.unwrap_or(0) as usize;
    let expected = chunk.crc.unwrap_or(0);

    file.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0u8; len];
    match file.read_exact(&mut buf) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(false),
        Err(e) => return Err(e),
    }

    Ok(steam_content::adler32::adler32(&buf) == expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn chunk(crc: u32, offset: u64, len: u32) -> ChunkData {
        ChunkData {
            sha: Some(Vec::new().into()),
            crc: Some(crc),
            offset: Some(offset),
            cb_original: Some(len),
            cb_compressed: Some(len),
        }
    }

    #[test]
    fn matches_when_bytes_and_checksum_agree() {
        let data = b"hello world!".to_vec();
        let expected = steam_content::adler32::adler32(&data[0..5]);
        let mut cursor = Cursor::new(data);
        let c = chunk(expected, 0, 5);
        assert!(chunk_matches_on_disk(&mut cursor, &c).unwrap());
    }

    #[test]
    fn does_not_match_when_checksum_disagrees() {
        let data = b"hello world!".to_vec();
        let mut cursor = Cursor::new(data);
        let c = chunk(0xDEADBEEF, 0, 5);
        assert!(!chunk_matches_on_disk(&mut cursor, &c).unwrap());
    }

    #[test]
    fn short_file_is_treated_as_no_match_not_an_error() {
        let data = b"hi".to_vec();
        let mut cursor = Cursor::new(data);
        let c = chunk(123, 0, 100);
        assert!(!chunk_matches_on_disk(&mut cursor, &c).unwrap());
    }

    #[test]
    fn checks_bytes_at_the_given_offset() {
        let data = b"XXXXXhello".to_vec();
        let expected = steam_content::adler32::adler32(b"hello");
        let mut cursor = Cursor::new(data);
        let c = chunk(expected, 5, 5);
        assert!(chunk_matches_on_disk(&mut cursor, &c).unwrap());
    }
}
