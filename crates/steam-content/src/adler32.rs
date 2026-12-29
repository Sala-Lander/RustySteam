const MOD_ADLER: u32 = 65521;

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

        assert_eq!(adler32(&[]), 0);
    }

    #[test]
    fn single_byte_matches_hand_computation() {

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
