use rsa::{Pkcs1v15Sign, RsaPublicKey};
use sha1::{Digest, Sha1};

use crate::universe_key::public_universe_key;

pub fn verify_signature_with_key(key: &RsaPublicKey, data: &[u8], signature: &[u8]) -> bool {
    if data.is_empty() || signature.is_empty() {
        return false;
    }
    let digest = Sha1::digest(data);
    key.verify(Pkcs1v15Sign::new::<Sha1>(), &digest, signature)
        .is_ok()
}

pub fn verify_signature(data: &[u8], signature: &[u8]) -> bool {
    match public_universe_key() {
        Ok(key) => verify_signature_with_key(&key, data, signature),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::OsRng;
    use rsa::RsaPrivateKey;

    #[test]
    fn verifies_a_valid_rsa_sha1_signature_and_rejects_changes() {
        let mut rng = OsRng;
        let private = RsaPrivateKey::new(&mut rng, 1024).unwrap();
        let public = RsaPublicKey::from(&private);
        let data = b"depot manifest payload";
        let digest = Sha1::digest(data);
        let signature = private
            .sign(Pkcs1v15Sign::new::<Sha1>(), &digest)
            .unwrap();

        assert!(verify_signature_with_key(&public, data, &signature));
        assert!(!verify_signature_with_key(&public, b"other payload", &signature));
        assert!(!verify_signature_with_key(&public, data, &signature[..signature.len() - 1]));
        assert!(!verify_signature_with_key(&public, data, &[]));
        assert!(!verify_signature_with_key(&public, &[], &signature));
    }

    #[test]
    fn rejects_a_random_signature_with_the_steam_key() {
        assert!(!verify_signature(b"manifest payload", &[0xAB; 128]));
        assert!(!verify_signature(b"manifest payload", &[]));
    }
}
