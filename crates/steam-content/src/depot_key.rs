//! Fetching a depot's AES decryption key: `CMsgClientGetDepotDecryptionKey`
//! request/response, a plain job-correlated message pair (not a service
//! method) - `LoggedOnSession::call_message`, EMsg 5438/5439.
//!
//! The key comes back already plaintext: the CM channel itself is already
//! encrypted end-to-end, so no additional wrapping is applied to the key
//! in transit.

use steam_cm::emsg::{
    K_EMSG_CLIENT_GET_DEPOT_DECRYPTION_KEY, K_EMSG_CLIENT_GET_DEPOT_DECRYPTION_KEY_RESPONSE,
    K_ERESULT_OK,
};
use steam_crypto::symmetric::KEY_LEN;
use steam_protos::{CMsgClientGetDepotDecryptionKey, CMsgClientGetDepotDecryptionKeyResponse};
use steam_session::{LoggedOnSession, SessionError};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DepotKeyError {
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("server rejected the depot key request: EResult {0}")]
    Rejected(i32),
    #[error("server returned no depot_encryption_key field")]
    MissingKey,
    #[error("depot_encryption_key was {got} bytes, expected {KEY_LEN}")]
    WrongKeyLength { got: usize },
}

/// Fetch and return the 32-byte AES depot key for `depot_id` (owned under
/// `app_id`), used to decrypt that depot's manifest filenames and chunks.
pub async fn get_depot_decryption_key(
    session: &mut LoggedOnSession,
    app_id: u32,
    depot_id: u32,
) -> Result<[u8; KEY_LEN], DepotKeyError> {
    let request = CMsgClientGetDepotDecryptionKey {
        depot_id: Some(depot_id),
        app_id: Some(app_id),
    };
    let response: CMsgClientGetDepotDecryptionKeyResponse = session
        .call_message(
            K_EMSG_CLIENT_GET_DEPOT_DECRYPTION_KEY,
            K_EMSG_CLIENT_GET_DEPOT_DECRYPTION_KEY_RESPONSE,
            &request,
        )
        .await?;

    let eresult = response.eresult.unwrap_or(0);
    if eresult != K_ERESULT_OK as i32 {
        return Err(DepotKeyError::Rejected(eresult));
    }
    let key_bytes = response
        .depot_encryption_key
        .ok_or(DepotKeyError::MissingKey)?;
    let got = key_bytes.len();
    key_bytes
        .as_ref()
        .try_into()
        .map_err(|_| DepotKeyError::WrongKeyLength { got })
}
