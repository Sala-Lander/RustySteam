use rsa::pkcs8::DecodePublicKey;
use rsa::RsaPublicKey;

const PUBLIC_UNIVERSE_KEY_PEM: &str = "-----BEGIN PUBLIC KEY-----
MIGdMA0GCSqGSIb3DQEBAQUAA4GLADCBhwKBgQDf7BrWLBBmLBc1OhSwfFkRf53T
2Ct64+AVzRkeRuh7h3SiGEYxqQMUeYKO6UWiSRKpI2hzic9pobFhRr3Bvr/WARvY
gdTckPv+T1JzZsuVcNfFjrocejN1oWI0Rrtgt4Bo+hOneoo3S57G9F1fOpn5nsQ6
6WOiu4gZKODnFMBCiQIBEQ==
-----END PUBLIC KEY-----
";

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
