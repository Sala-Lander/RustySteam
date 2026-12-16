//! Valve's Adler-32 variant used to verify decompressed depot chunks
//! against the `crc` field of their `ContentManifestPayload::ChunkData`
//! entry (the field is misleadingly named - confirmed, by reading
//! SteamKit2's `Util/Adler32.cs`, to actually be this Adler-32 checksum).
//!
//! This is **not** the standard RFC 1950 Adler-32: Valve's variant starts
//! both running sums at `0` instead of the standard seed of `1`. A generic
//! `adler32` crate using the standard seed would make every chunk fail
//! verification, so this is hand-written rather than pulled from one.

const MOD_ADLER: u32 = 65521;

/// Compute Valve's Adler-32 (seed 0) checksum of `data`.
pub fn adler32(data: &[u8]) -> u32 {
    let mut a: u32 = 0;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + byte as u32) % MOD_ADLER;
        b = (b + a) % MOD_ADLER;
    }
    (b << 16) | a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_input_is_zero() {
        // With the seed-0 variant (unlike the standard seed-1 adler32),
        // an empty input leaves both running sums at zero.
        assert_eq!(adler32(&[]), 0);
    }

    #[test]
    fn single_byte_matches_hand_computation() {
        // seed-0: a = (0 + 5) % MOD_ADLER = 5; b = (0 + 5) % MOD_ADLER = 5
        // -> (5 << 16) | 5
        assert_eq!(adler32(&[5]), (5u32 << 16) | 5);
    }

    #[test]
    fn differs_from_the_standard_seed_1_variant() {
        fn standard_adler32(data: &[u8]) -> u32 {
            let mut a: u32 = 1;
            let mut b: u32 = 0;
            for &byte in data {
                a = (a + byte as u32) % MOD_ADLER;
                b = (b + a) % MOD_ADLER;
            }
            (b << 16) | a
        }

        let data = b"wikipedia";
        assert_ne!(adler32(data), standard_adler32(data));
    }
}
