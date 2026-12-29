use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use rsa::{BigUint, Pkcs1v15Encrypt, RsaPublicKey};
use steam_cm::{CmConnection, ServiceMethodError};
use steam_protos::{
    CAuthenticationGetPasswordRsaPublicKeyRequest, CAuthenticationGetPasswordRsaPublicKeyResponse,
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PasswordEncryptError {
    #[error(transparent)]
    ServiceMethod(#[from] ServiceMethodError),
    #[error("server did not return a public key modulus/exponent")]
    MissingKeyParts,
    #[error("decoding the hex-encoded modulus/exponent failed: {0}")]
    Hex(#[from] hex::FromHexError),
    #[error("building the RSA key from the server's modulus/exponent failed: {0}")]
    Key(#[from] rsa::Error),
}

pub struct EncryptedPassword {

    pub encrypted_password_b64: String,

    pub timestamp: u64,
}

pub async fn encrypt_password(
    connection: &mut CmConnection,
    account_name: &str,
    password: &str,
) -> Result<EncryptedPassword, PasswordEncryptError> {
    let request = CAuthenticationGetPasswordRsaPublicKeyRequest {
        account_name: Some(account_name.to_string()),
    };
    let response: CAuthenticationGetPasswordRsaPublicKeyResponse = connection
        .call_service_method_unauthed("Authentication.GetPasswordRSAPublicKey#1", &request)
        .await?;

    let modulus_hex = response.publickey_mod.ok_or(PasswordEncryptError::MissingKeyParts)?;
    let exponent_hex = response.publickey_exp.ok_or(PasswordEncryptError::MissingKeyParts)?;
    let timestamp = response.timestamp.ok_or(PasswordEncryptError::MissingKeyParts)?;

    let encrypted_password_b64 = encrypt_with_hex_key(&modulus_hex, &exponent_hex, password)?;

    Ok(EncryptedPassword {
        encrypted_password_b64,
        timestamp,
    })
}

fn encrypt_with_hex_key(
    modulus_hex: &str,
    exponent_hex: &str,
    password: &str,
) -> Result<String, PasswordEncryptError> {
    let n = BigUint::from_bytes_be(&hex::decode(modulus_hex)?);
    let e = BigUint::from_bytes_be(&hex::decode(exponent_hex)?);
    let key = RsaPublicKey::new(n, e)?;

    let mut rng = rand::rngs::OsRng;
    let ciphertext = key.encrypt(&mut rng, Pkcs1v15Encrypt, password.as_bytes())?;

    Ok(BASE64.encode(ciphertext))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::traits::PublicKeyParts;
    use rsa::{Pkcs1v15Encrypt as Pkcs1v15Decrypt, RsaPrivateKey};

    #[test]
    fn encrypts_with_hex_encoded_key_and_round_trips() {
        let mut rng = rand::rngs::OsRng;
        let private_key = RsaPrivateKey::new(&mut rng, 1024).expect("key generation");
        let public_key = RsaPublicKey::from(&private_key);

        let modulus_hex = hex::encode(public_key.n().to_bytes_be());
        let exponent_hex = hex::encode(public_key.e().to_bytes_be());

        let encrypted_b64 =
            encrypt_with_hex_key(&modulus_hex, &exponent_hex, "hunter2").expect("encrypt");

        let ciphertext = BASE64.decode(encrypted_b64).expect("valid base64");
        let decrypted = private_key
            .decrypt(Pkcs1v15Decrypt, &ciphertext)
            .expect("decrypt");

        assert_eq!(decrypted, b"hunter2");
    }

    #[test]
    fn rejects_non_hex_modulus() {
        let err = encrypt_with_hex_key("not hex", "11", "hunter2").unwrap_err();
        assert!(matches!(err, PasswordEncryptError::Hex(_)));
    }
}
