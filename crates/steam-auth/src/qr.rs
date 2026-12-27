//! QR-code sign-in: `BeginAuthSessionViaQR`, then polling
//! `PollAuthSessionStatus` for tokens.
//!
//! Unlike the credentials flow there is no `steamid` known up front - Steam
//! only reveals it once `LoggedOnSession::log_on` finishes - and the
//! `client_id`/`challenge_url` Steam first hands out can be replaced mid-poll
//! when the QR code is rotated before it gets scanned. So this is
//! deliberately a single-step poll (unlike `poll_until_tokens`, which loops
//! internally and hides intermediate state): the caller drives it in a loop
//! and redraws the QR code whenever `challenge_url_changed` comes back true.

use std::time::Duration;

use steam_cm::CmConnection;
use steam_protos::{
    CAuthenticationBeginAuthSessionViaQrRequest, CAuthenticationBeginAuthSessionViaQrResponse,
    CAuthenticationDeviceDetails, CAuthenticationPollAuthSessionStatusRequest,
    CAuthenticationPollAuthSessionStatusResponse, EAuthTokenPlatformType,
};

use crate::flow::{AllowedConfirmation, AuthError, LoginTokens};

/// A QR sign-in session started by `BeginAuthSessionViaQR`, not yet resolved
/// into tokens. `challenge_url` (and the internal ids) can change in place as
/// `poll_qr_session` is called - Steam rotates the QR code periodically until
/// it is scanned - unlike the credentials-flow `AuthSession`, whose fields
/// are fixed for the life of the session.
pub struct QrSession {
    client_id: u64,
    request_id: Vec<u8>,
    poll_interval: Duration,
    /// The URL to encode as a QR image (e.g. `https://s.team/q/...`).
    /// Replaced in place by `poll_qr_session` when Steam sends a new one.
    pub challenge_url: String,
    pub allowed_confirmations: Vec<AllowedConfirmation>,
}

impl QrSession {
    /// The server-suggested wait between polls.
    pub fn poll_interval(&self) -> Duration {
        self.poll_interval
    }
}

/// One `PollAuthSessionStatus` result for a QR session.
pub enum QrPoll {
    /// Not confirmed yet. `challenge_url_changed` is true when Steam rotated
    /// the QR code (`session.challenge_url` already holds the new one by the
    /// time this is returned) and the caller must redraw/regenerate the QR
    /// image shown to the user.
    Pending { challenge_url_changed: bool },
    /// The phone confirmed the sign-in; tokens are ready.
    Done(LoginTokens),
}

/// Start a QR sign-in. The caller encodes `session.challenge_url` as a QR
/// image and shows it, then calls [`poll_qr_session`] in a loop until it
/// returns `QrPoll::Done`.
///
/// `device_friendly_name` is shown to the user in Steam's "devices using
/// your account" list, same as the credentials flow.
pub async fn begin_auth_session_via_qr(
    connection: &mut CmConnection,
    device_friendly_name: &str,
) -> Result<QrSession, AuthError> {
    let request = CAuthenticationBeginAuthSessionViaQrRequest {
        device_friendly_name: Some(device_friendly_name.to_string()),
        platform_type: Some(EAuthTokenPlatformType::KEAuthTokenPlatformTypeSteamClient as i32),
        device_details: Some(CAuthenticationDeviceDetails {
            device_friendly_name: Some(device_friendly_name.to_string()),
            platform_type: Some(EAuthTokenPlatformType::KEAuthTokenPlatformTypeSteamClient as i32),
            os_type: None,
            gaming_device_type: None,
            client_count: None,
            machine_id: None,
            app_type: None,
        }),
        website_id: Some("Client".to_string()),
    };

    let response: CAuthenticationBeginAuthSessionViaQrResponse = connection
        .call_service_method_unauthed("Authentication.BeginAuthSessionViaQR#1", &request)
        .await?;

    let poll_interval = Duration::from_secs_f32(response.interval.unwrap_or(5.0).max(1.0));

    Ok(QrSession {
        client_id: response.client_id.unwrap_or_default(),
        request_id: response.request_id.map(|b| b.to_vec()).unwrap_or_default(),
        poll_interval,
        challenge_url: response.challenge_url.unwrap_or_default(),
        allowed_confirmations: response
            .allowed_confirmations
            .into_iter()
            .map(AllowedConfirmation::from)
            .collect(),
    })
}

/// One `PollAuthSessionStatus` call. Updates `session`'s `client_id` and
/// `challenge_url` in place when Steam sends replacements, and reports
/// whether the QR image needs redrawing.
pub async fn poll_qr_session(
    connection: &mut CmConnection,
    session: &mut QrSession,
) -> Result<QrPoll, AuthError> {
    let request = CAuthenticationPollAuthSessionStatusRequest {
        client_id: Some(session.client_id),
        request_id: Some(session.request_id.clone().into()),
        token_to_revoke: None,
    };

    let response: CAuthenticationPollAuthSessionStatusResponse = connection
        .call_service_method_unauthed("Authentication.PollAuthSessionStatus#1", &request)
        .await?;

    // `request_id` stays the same for the whole session; `client_id` and
    // `challenge_url` are only replaced when Steam actually sends a new one.
    if let Some(new_client_id) = response.new_client_id {
        session.client_id = new_client_id;
    }
    let mut challenge_url_changed = false;
    if let Some(new_url) = response.new_challenge_url {
        if new_url != session.challenge_url {
            challenge_url_changed = true;
        }
        session.challenge_url = new_url;
    }

    if let (Some(refresh_token), Some(access_token)) = (response.refresh_token, response.access_token) {
        return Ok(QrPoll::Done(LoginTokens {
            refresh_token,
            access_token,
            account_name: response.account_name,
            new_guard_data: response.new_guard_data,
        }));
    }

    Ok(QrPoll::Pending { challenge_url_changed })
}
