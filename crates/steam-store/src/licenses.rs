//! Free licences and Steam key activation over the CM connection.
//!
//! Both use plain job-correlated CM messages (not unified service methods):
//! * `CMsgClientRequestFreeLicense` (5572) -> `CMsgClientRequestFreeLicenseResponse` (5573)
//! * `CMsgClientRegisterKey` (743) -> `CMsgClientPurchaseResponse` (763)

use std::time::Duration;

use steam_protos::{
    CMsgClientPurchaseResponse, CMsgClientRegisterKey, CMsgClientRequestFreeLicense,
    CMsgClientRequestFreeLicenseResponse,
};
use steam_session::{LoggedOnSession, SessionError};

const EMSG_CLIENT_REGISTER_KEY: u32 = 743;
const EMSG_CLIENT_PURCHASE_RESPONSE: u32 = 763;
const EMSG_CLIENT_REQUEST_FREE_LICENSE: u32 = 5572;
const EMSG_CLIENT_REQUEST_FREE_LICENSE_RESPONSE: u32 = 5573;
const ERESULT_OK: i32 = 1;
const CALL_TIMEOUT: Duration = Duration::from_secs(20);

/// Result of asking Steam for the free licence of one app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreeLicenseOutcome {
    pub granted: bool,
    pub error: Option<String>,
}

/// Result of activating a product key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyOutcome {
    pub success: bool,
    pub message: String,
}

/// Ask Steam to add the free licence of `app_id` to the account.
pub async fn request_free_license(
    session: &mut LoggedOnSession,
    app_id: u32,
) -> Result<FreeLicenseOutcome, SessionError> {
    let request = CMsgClientRequestFreeLicense {
        appids: vec![app_id],
    };
    let response: CMsgClientRequestFreeLicenseResponse = match tokio::time::timeout(
        CALL_TIMEOUT,
        session.call_message(
            EMSG_CLIENT_REQUEST_FREE_LICENSE,
            EMSG_CLIENT_REQUEST_FREE_LICENSE_RESPONSE,
            &request,
        ),
    )
    .await
    {
        Ok(result) => result?,
        Err(_) => return Err(SessionError::Timeout),
    };
    let eresult = response.eresult.unwrap_or(2) as i32;
    if eresult != ERESULT_OK {
        return Ok(FreeLicenseOutcome {
            granted: false,
            error: Some(format!("Steam could not add this game: {} (EResult {eresult}).", eresult_text(eresult))),
        });
    }
    let granted = response.granted_appids.contains(&app_id)
        || !response.granted_appids.is_empty()
        || !response.granted_packageids.is_empty();
    if granted {
        Ok(FreeLicenseOutcome { granted: true, error: None })
    } else {
        Ok(FreeLicenseOutcome {
            granted: false,
            error: Some("Steam did not add a licence. The game may not be free in your region, or you already own it.".to_string()),
        })
    }
}

/// Activate a Steam product key (CD key) on the signed-on account.
pub async fn register_key(session: &mut LoggedOnSession, key: &str) -> Result<KeyOutcome, SessionError> {
    let key = key.trim();
    let request = CMsgClientRegisterKey {
        key: Some(key.to_string()),
    };
    let response: CMsgClientPurchaseResponse = match tokio::time::timeout(
        CALL_TIMEOUT,
        session.call_message(EMSG_CLIENT_REGISTER_KEY, EMSG_CLIENT_PURCHASE_RESPONSE, &request),
    )
    .await
    {
        Ok(result) => result?,
        Err(_) => return Err(SessionError::Timeout),
    };
    let eresult = response.eresult.unwrap_or(2);
    if eresult == ERESULT_OK {
        Ok(KeyOutcome {
            success: true,
            message: "Product activated and added to your Library.".to_string(),
        })
    } else {
        // For a bad key Steam sends EResult 2 (Fail) and puts the real reason
        // in `purchase_result_details` (for example 14 = bad activation code).
        let detail = response.purchase_result_details.unwrap_or(0);
        let reason = purchase_result_text(detail).unwrap_or_else(|| eresult_text(eresult));
        Ok(KeyOutcome {
            success: false,
            message: format!("Could not activate this key: {reason} (EResult {eresult}, detail {detail})."),
        })
    }
}

/// Clear text for `purchase_result_details` in a key activation answer.
/// Returns `None` when the code has no text here.
pub fn purchase_result_text(detail: i32) -> Option<&'static str> {
    match detail {
        5 => Some("The key has no product that can be activated."),
        9 => Some("You already own this product on your account."),
        13 => Some("This product key is locked to another country or region."),
        14 => Some("This product key is not valid. Check the key and try again."),
        15 => Some("This product key was already redeemed on a Steam account."),
        19 => Some("This product is not available in your region."),
        20 | 44 => Some("Your Steam account is blocked."),
        21 | 32 => Some("Your Steam account is not verified. Check your e-mail first."),
        24 => Some("You must own the base game before you can activate this key."),
        46 => Some("This would exceed the Steam account limit."),
        50 => Some("This key cannot be redeemed from the Steam client."),
        53 => Some("Too many attempts. Wait 30 minutes and try again."),
        54 => Some("You own a product that cannot be combined with this key."),
        _ => None,
    }
}

/// Human text for the EResult values a product key can return.
pub fn eresult_text(code: i32) -> &'static str {
    match code {
        1 => "OK",
        2 => "Fail",
        3 => "No connection",
        8 => "Invalid parameter",
        9 => "File not found",
        10 => "Busy",
        14 => "Duplicate request",
        15 => "Access denied",
        16 => "Timeout",
        17 => "Banned",
        21 => "Not logged on",
        24 => "Insufficient privilege",
        25 => "Limit exceeded",
        26 => "Revoked",
        27 => "Expired",
        28 => "Already redeemed",
        29 => "Duplicate request",
        30 => "Already owned",
        36 => "Bad response",
        40 => "Blocked",
        50 => "Already logged in elsewhere",
        53 => "Data corruption",
        56 => "Password unset",
        57 => "External account unlinked",
        65 => "Invalid login auth code",
        73 => "Account locked down",
        83 => "Region locked",
        84 => "Rate limit exceeded",
        88 => "Bad activation code",
        93 => "Duplicate activation code",
        97 => "Refunded to wallet",
        98 => "E-mail send failed",
        100 => "Need captcha",
        101 => "Invalid activation code",
        _ => "Unknown Steam error",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_key_errors_have_clear_text() {
        assert!(eresult_text(28).contains("Already redeemed"));
        assert!(eresult_text(30).contains("Already owned"));
        assert!(eresult_text(88).contains("Bad activation code"));
        assert!(eresult_text(83).contains("Region locked"));
    }

    #[test]
    fn key_result_details_explain_the_real_reason() {
        assert!(purchase_result_text(14).unwrap().contains("not valid"));
        assert!(purchase_result_text(15).unwrap().contains("already redeemed"));
        assert!(purchase_result_text(9).unwrap().contains("already own"));
        assert!(purchase_result_text(13).unwrap().contains("region"));
        assert!(purchase_result_text(24).unwrap().contains("base game"));
        assert!(purchase_result_text(53).unwrap().contains("30 minutes"));
        assert!(purchase_result_text(0).is_none());
    }
}
