//! The RSA public key for Steam's "Public" universe.
//!
//! This is **not** a secret. It is a fixed, long-lived RSA-1024 public key
//! that every Steam client - official or not - uses to kick off the CM
//! channel-encryption handshake: the client encrypts a freshly generated AES
//! session key with it (see [`crate::session`]) so only Valve's CM server can
//! read it back. Every open-source Steam client reimplementation (SteamKit,
//! ValvePython/steam, node-steam-user, go-steam, ...) embeds this exact same
//! constant for exactly this reason - it's the equivalent of a pinned TLS
//! root certificate, not a credential of any kind.
//!
//! The PEM below was cross-checked against two independent, unrelated
//! open-source implementations and locally verified to decode as a
//! well-formed 1024-bit RSA public key with exponent 17 (0x11) - the known
//! fingerprint of this specific key.

use rsa::pkcs8::DecodePublicKey;
use rsa::RsaPublicKey;

const PUBLIC_UNIVERSE_KEY_PEM: &str = "-----BEGIN PUBLIC KEY-----
MIGdMA0GCSqGSIb3DQEBAQUAA4GLADCBhwKBgQDf7BrWLBBmLBc1OhSwfFkRf53T
2Ct64+AVzRkeRuh7h3SiGEYxqQMUeYKO6UWiSRKpI2hzic9pobFhRr3Bvr/WARvY
gdTckPv+T1JzZsuVcNfFjrocejN1oWI0Rrtgt4Bo+hOneoo3S57G9F1fOpn5nsQ6
6WOiu4gZKODnFMBCiQIBEQ==
-----END PUBLIC KEY-----
";

/// Load the "Public" universe's RSA public key.
///
/// This can only fail if the embedded constant above was corrupted, which
/// would be a bug in this crate - callers can reasonably `expect()` on it.
pub fn public_universe_key() -> Result<RsaPublicKey, rsa::pkcs8::spki::Error> {
    RsaPublicKey::from_public_key_pem(PUBLIC_UNIVERSE_KEY_PEM)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::traits::PublicKeyParts;

    #[test]
    fn parses_to_the_known_1024_bit_exponent_17_key() {
        let key = public_universe_key().expect("embedded PEM must parse");
        assert_eq!(key.size() * 8, 1024);
        assert_eq!(key.e(), &rsa::BigUint::from(17u32));
    }
}
