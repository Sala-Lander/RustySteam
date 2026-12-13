//! The symmetric cipher used for every CM message once the channel-
//! encryption handshake has completed.
//!
//! Steam's scheme is: generate a random 16-byte IV, AES-256-ECB-encrypt
//! *that IV itself* under the session key, prepend the result to an
//! AES-256-CBC(session key, IV) encryption of the actual payload. Decryption
//! reverses this: ECB-decrypt the first 16 bytes to recover the IV, then
//! CBC-decrypt the rest with it. This (unauthenticated - there's no MAC)
//! construction is identical across every independent Steam client
//! implementation, so it's reproduced here rather than invented.

use aes::Aes256;
use cbc::{Decryptor as CbcDecryptor, Encryptor as CbcEncryptor};
use cipher::block_padding::{NoPadding, Pkcs7};
use cipher::{BlockDecryptMut, BlockEncryptMut, KeyInit, KeyIvInit};
use ecb::{Decryptor as EcbDecryptor, Encryptor as EcbEncryptor};
use rand::rngs::OsRng;
use rand::RngCore;
use thiserror::Error;

pub const KEY_LEN: usize = 32;
const IV_LEN: usize = 16;

#[derive(Debug, Error)]
pub enum SymmetricError {
    #[error("ciphertext is shorter than the {IV_LEN}-byte encrypted IV prefix")]
    Truncated,
    #[error("CBC padding was invalid - wrong key, or corrupted/truncated data")]
    BadPadding,
}

/// Encrypt `plaintext` for sending over an established CM channel.
pub fn encrypt(plaintext: &[u8], key: &[u8; KEY_LEN]) -> Vec<u8> {
    let mut iv = [0u8; IV_LEN];
    OsRng.fill_bytes(&mut iv);

    // The IV is exactly one AES block, so no padding is needed when
    // ECB-encrypting it - NoPadding keeps the output at exactly 16 bytes.
    let encrypted_iv = EcbEncryptor::<Aes256>::new(key.into())
        .encrypt_padded_vec_mut::<NoPadding>(&iv);

    let ciphertext = CbcEncryptor::<Aes256>::new(key.into(), &iv.into())
        .encrypt_padded_vec_mut::<Pkcs7>(plaintext);

    let mut out = Vec::with_capacity(encrypted_iv.len() + ciphertext.len());
    out.extend_from_slice(&encrypted_iv);
    out.extend_from_slice(&ciphertext);
    out
}

/// Decrypt a message received over an established CM channel.
pub fn decrypt(ciphertext: &[u8], key: &[u8; KEY_LEN]) -> Result<Vec<u8>, SymmetricError> {
    if ciphertext.len() < IV_LEN {
        return Err(SymmetricError::Truncated);
    }
    let (encrypted_iv, body) = ciphertext.split_at(IV_LEN);

    let iv = EcbDecryptor::<Aes256>::new(key.into())
        .decrypt_padded_vec_mut::<NoPadding>(encrypted_iv)
        .map_err(|_| SymmetricError::BadPadding)?;
    let iv: [u8; IV_LEN] = iv.try_into().map_err(|_| SymmetricError::BadPadding)?;

    CbcDecryptor::<Aes256>::new(key.into(), &iv.into())
        .decrypt_padded_vec_mut::<Pkcs7>(body)
        .map_err(|_| SymmetricError::BadPadding)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_arbitrary_length_payloads() {
        let key = [0x42u8; KEY_LEN];
        for payload in [
            &b""[..],
            b"a",
            b"exactly16bytes!!",
            b"this payload is longer than one 16-byte AES block, on purpose",
        ] {
            let ciphertext = encrypt(payload, &key);
            let decrypted = decrypt(&ciphertext, &key).expect("decrypt should succeed");
            assert_eq!(decrypted, payload);
        }
    }

    #[test]
    fn wrong_key_does_not_panic_and_errors_out() {
        let key_a = [0x11u8; KEY_LEN];
        let key_b = [0x22u8; KEY_LEN];
        let ciphertext = encrypt(b"top secret CMsgClientLogon bytes", &key_a);
        assert!(decrypt(&ciphertext, &key_b).is_err());
    }

    #[test]
    fn truncated_input_is_rejected_cleanly() {
        let key = [0x42u8; KEY_LEN];
        assert!(matches!(decrypt(&[1, 2, 3], &key), Err(SymmetricError::Truncated)));
    }
}
