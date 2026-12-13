//! Generates the AES-256 session key sent to the CM server during the
//! channel-encryption handshake, RSA-OAEP(SHA-1)-encrypted under the
//! "Public" universe key (see [`crate::universe_key`]).

use rand::rngs::OsRng;
use rand::RngCore;
use rsa::{Oaep, RsaPublicKey};
use sha1::Sha1;

/// A freshly generated session key, in both forms the handshake needs.
pub struct SessionKey {
    /// The raw 32-byte AES-256 key. Kept around to set up the symmetric
    /// channel once the server confirms the handshake succeeded.
    pub plaintext: [u8; 32],
    /// `plaintext`, RSA-OAEP(SHA-1)-encrypted under the universe key. This is
    /// what actually goes over the wire in `ChannelEncryptResponse`.
    pub encrypted: Vec<u8>,
}

/// Generate a new random session key and encrypt it for the given universe
/// public key.
pub fn generate(universe_key: &RsaPublicKey) -> rsa::Result<SessionKey> {
    let mut plaintext = [0u8; 32];
    OsRng.fill_bytes(&mut plaintext);

    let encrypted = universe_key.encrypt(&mut OsRng, Oaep::new::<Sha1>(), &plaintext)?;

    Ok(SessionKey {
        plaintext,
        encrypted,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::universe_key::public_universe_key;

    #[test]
    fn produces_a_128_byte_ciphertext_for_the_1024_bit_key() {
        let key = public_universe_key().unwrap();
        let session = generate(&key).unwrap();
        // RSA-1024 ciphertexts are always exactly 128 bytes.
        assert_eq!(session.encrypted.len(), 128);
    }
}
