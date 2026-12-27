//! The modern Steam login flow: `BeginAuthSessionViaCredentials`, optional
//! Steam Guard confirmation, then `PollAuthSessionStatus` until a refresh
//! token comes back.
//!
//! All of this rides on the CM connection established by `steam-cm`
//! (`CmConnection::call_service_method_unauthed`) - there is no separate
//! HTTPS call involved once the CM channel is up.

use std::time::Duration;

use steam_cm::{CmConnection, ServiceMethodError};
use steam_protos::{
    CAuthenticationAllowedConfirmation, CAuthenticationBeginAuthSessionViaCredentialsRequest,
    CAuthenticationBeginAuthSessionViaCredentialsResponse, CAuthenticationBeginAuthSessionViaQrRequest,
    CAuthenticationBeginAuthSessionViaQrResponse, CAuthenticationDeviceDetails,
    CAuthenticationPollAuthSessionStatusRequest, CAuthenticationPollAuthSessionStatusResponse,
    CAuthenticationUpdateAuthSessionWithSteamGuardCodeRequest,
    CAuthenticationUpdateAuthSessionWithSteamGuardCodeResponse, EAuthSessionGuardType,
    EAuthTokenPlatformType,
};
use thiserror::Error;

use crate::password::{encrypt_password, PasswordEncryptError};

#[derive(Debug, Error)]
pub enum AuthError {
    #[error(transparent)]
    PasswordEncrypt(#[from] PasswordEncryptError),
    #[error(transparent)]
    ServiceMethod(#[from] ServiceMethodError),
    #[error("logging in timed out waiting for Steam Guard confirmation")]
    TimedOut,
    #[error("Steam did not return a QR code")]
    QrCode,
}

/// What Steam is asking for before it will hand out tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardKind {
    /// No second factor needed - `PollAuthSessionStatus` alone will succeed.
    None,
    /// A code mailed to the account's recovery email.
    EmailCode,
    /// A code from the Steam Mobile Authenticator app.
    DeviceCode,
    /// Approve the login from the Steam Mobile app instead of typing a code.
    DeviceConfirmation,
    /// Confirm via a link in an email instead of typing a code.
    EmailConfirmation,
    /// Some other / future confirmation kind the server listed; the raw
    /// `EAuthSessionGuardType` value is kept for callers that want it.
    Other(i32),
}

impl GuardKind {
    fn from_proto(value: i32) -> Self {
        match EAuthSessionGuardType::try_from(value) {
            Ok(EAuthSessionGuardType::KEAuthSessionGuardTypeNone) => GuardKind::None,
            Ok(EAuthSessionGuardType::KEAuthSessionGuardTypeEmailCode) => GuardKind::EmailCode,
            Ok(EAuthSessionGuardType::KEAuthSessionGuardTypeDeviceCode) => GuardKind::DeviceCode,
            Ok(EAuthSessionGuardType::KEAuthSessionGuardTypeDeviceConfirmation) => {
                GuardKind::DeviceConfirmation
            }
            Ok(EAuthSessionGuardType::KEAuthSessionGuardTypeEmailConfirmation) => {
                GuardKind::EmailConfirmation
            }
            _ => GuardKind::Other(value),
        }
    }
}

/// One entry from `allowed_confirmations`: a way the server is willing to
/// accept confirmation of this login.
#[derive(Debug, Clone)]
pub struct AllowedConfirmation {
    pub kind: GuardKind,
    /// Human-readable detail Steam sent along (e.g. a masked email address).
    pub message: Option<String>,
}

impl From<CAuthenticationAllowedConfirmation> for AllowedConfirmation {
    fn from(value: CAuthenticationAllowedConfirmation) -> Self {
        AllowedConfirmation {
            kind: GuardKind::from_proto(value.confirmation_type.unwrap_or(0)),
            message: value.associated_message,
        }
    }
}

/// A session started by `BeginAuthSessionViaCredentials`, not yet resolved
/// into tokens.
pub struct AuthSession {
    client_id: u64,
    request_id: Vec<u8>,
    poll_interval: Duration,
    pub steamid: u64,
    pub allowed_confirmations: Vec<AllowedConfirmation>,
    /// The `s.team` link to show as a QR code. Only set for a QR sign-in.
    challenge_url: Option<String>,
}

impl AuthSession {
    /// The link the QR code must contain, when this is a QR sign-in.
    pub fn qr_challenge_url(&self) -> Option<&str> {
        self.challenge_url.as_deref()
    }

    /// True if Steam will approve this login without any further
    /// confirmation (`PollAuthSessionStatus` alone is enough).
    pub fn needs_no_guard(&self) -> bool {
        self.allowed_confirmations
            .iter()
            .any(|c| c.kind == GuardKind::None)
    }
}

/// Tokens handed back once a login session is fully confirmed.
#[derive(Debug, Clone)]
pub struct LoginTokens {
    pub refresh_token: String,
    pub access_token: String,
    pub account_name: Option<String>,
    /// Opaque blob Steam wants echoed back on the *next* login from this
    /// device/account pair (via `guard_data` on the begin-session request)
    /// so it can skip asking for Steam Guard again.
    pub new_guard_data: Option<String>,
}

/// Start a login with account name + password.
///
/// `device_friendly_name` is shown to the user in Steam's "devices using
/// your account" list; `guard_data` is the value a previous successful
/// login returned as `new_guard_data`, if you have one saved for this
/// account (passing it can let Steam skip asking for Steam Guard again).
pub async fn begin_auth_session_via_credentials(
    connection: &mut CmConnection,
    account_name: &str,
    password: &str,
    device_friendly_name: &str,
    guard_data: Option<String>,
) -> Result<AuthSession, AuthError> {
    let encrypted = encrypt_password(connection, account_name, password).await?;

    let request = CAuthenticationBeginAuthSessionViaCredentialsRequest {
        device_friendly_name: Some(device_friendly_name.to_string()),
        account_name: Some(account_name.to_string()),
        encrypted_password: Some(encrypted.encrypted_password_b64),
        encryption_timestamp: Some(encrypted.timestamp),
        remember_login: Some(true),
        platform_type: Some(EAuthTokenPlatformType::KEAuthTokenPlatformTypeSteamClient as i32),
        persistence: None,
        website_id: Some("Client".to_string()),
        device_details: Some(CAuthenticationDeviceDetails {
            device_friendly_name: Some(device_friendly_name.to_string()),
            platform_type: Some(EAuthTokenPlatformType::KEAuthTokenPlatformTypeSteamClient as i32),
            os_type: None,
            gaming_device_type: None,
            client_count: None,
            machine_id: None,
            app_type: None,
        }),
        guard_data,
        language: None,
        qos_level: None,
    };

    let response: CAuthenticationBeginAuthSessionViaCredentialsResponse = connection
        .call_service_method_unauthed("Authentication.BeginAuthSessionViaCredentials#1", &request)
        .await?;

    let poll_interval = Duration::from_secs_f32(response.interval.unwrap_or(5.0).max(1.0));

    Ok(AuthSession {
        client_id: response.client_id.unwrap_or_default(),
        request_id: response.request_id.map(|b| b.to_vec()).unwrap_or_default(),
        poll_interval,
        steamid: response.steamid.unwrap_or_default(),
        allowed_confirmations: response
            .allowed_confirmations
            .into_iter()
            .map(AllowedConfirmation::from)
            .collect(),
        challenge_url: None,
    })
}

/// Start a sign-in with a QR code. The Steam mobile app scans the link in
/// `AuthSession::qr_challenge_url()` and approves the sign-in on the phone;
/// `poll_until_tokens` then waits for the tokens, like a Steam Guard
/// confirmation. There is no account name or password in this flow.
pub async fn begin_auth_session_via_qr(
    connection: &mut CmConnection,
    device_friendly_name: &str,
) -> Result<AuthSession, AuthError> {
    let platform = EAuthTokenPlatformType::KEAuthTokenPlatformTypeSteamClient as i32;
    let request = CAuthenticationBeginAuthSessionViaQrRequest {
        device_friendly_name: Some(device_friendly_name.to_string()),
        platform_type: Some(platform),
        device_details: Some(CAuthenticationDeviceDetails {
            device_friendly_name: Some(device_friendly_name.to_string()),
            platform_type: Some(platform),
            // EOSType::Windows10, the same value the CM logon sends.
            os_type: Some(16),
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

    let challenge_url = response.challenge_url.unwrap_or_default();
    if challenge_url.is_empty() {
        return Err(AuthError::QrCode);
    }
    let poll_interval = Duration::from_secs_f32(response.interval.unwrap_or(5.0).clamp(1.0, 10.0));

    Ok(AuthSession {
        client_id: response.client_id.unwrap_or_default(),
        request_id: response.request_id.map(|b| b.to_vec()).unwrap_or_default(),
        poll_interval,
        steamid: 0,
        allowed_confirmations: response
            .allowed_confirmations
            .into_iter()
            .map(AllowedConfirmation::from)
            .collect(),
        challenge_url: Some(challenge_url),
    })
}

/// Submit a Steam Guard code (email or mobile-authenticator) for a pending
/// session. Not needed when `AuthSession::needs_no_guard()` is true, or when
/// the chosen confirmation kind is `DeviceConfirmation`/`EmailConfirmation`
/// (those are approved out-of-band and just need polling).
pub async fn submit_steam_guard_code(
    connection: &mut CmConnection,
    session: &AuthSession,
    code: &str,
    code_kind: GuardKind,
) -> Result<(), AuthError> {
    let code_type = match code_kind {
        GuardKind::EmailCode => EAuthSessionGuardType::KEAuthSessionGuardTypeEmailCode,
        GuardKind::DeviceCode => EAuthSessionGuardType::KEAuthSessionGuardTypeDeviceCode,
        GuardKind::DeviceConfirmation => {
            EAuthSessionGuardType::KEAuthSessionGuardTypeDeviceConfirmation
        }
        GuardKind::EmailConfirmation => {
            EAuthSessionGuardType::KEAuthSessionGuardTypeEmailConfirmation
        }
        GuardKind::None => EAuthSessionGuardType::KEAuthSessionGuardTypeNone,
        GuardKind::Other(v) => EAuthSessionGuardType::try_from(v)
            .unwrap_or(EAuthSessionGuardType::KEAuthSessionGuardTypeUnknown),
    };

    let request = CAuthenticationUpdateAuthSessionWithSteamGuardCodeRequest {
        client_id: Some(session.client_id),
        steamid: Some(session.steamid),
        code: Some(code.to_string()),
        code_type: Some(code_type as i32),
    };

    let _response: CAuthenticationUpdateAuthSessionWithSteamGuardCodeResponse = connection
        .call_service_method_unauthed(
            "Authentication.UpdateAuthSessionWithSteamGuardCode#1",
            &request,
        )
        .await?;

    Ok(())
}

/// Poll `PollAuthSessionStatus` until Steam hands back tokens, sleeping for
/// the server-suggested interval between attempts. Stops after
/// `max_attempts` polls with `AuthError::TimedOut` rather than looping
/// forever (device/email confirmation can go unanswered indefinitely).
pub async fn poll_until_tokens(
    connection: &mut CmConnection,
    session: &AuthSession,
    max_attempts: u32,
) -> Result<LoginTokens, AuthError> {
    let request = CAuthenticationPollAuthSessionStatusRequest {
        client_id: Some(session.client_id),
        request_id: Some(session.request_id.clone().into()),
        token_to_revoke: None,
    };

    for _ in 0..max_attempts {
        let response: CAuthenticationPollAuthSessionStatusResponse = connection
            .call_service_method_unauthed("Authentication.PollAuthSessionStatus#1", &request)
            .await?;

        if let (Some(refresh_token), Some(access_token)) =
            (response.refresh_token, response.access_token)
        {
            return Ok(LoginTokens {
                refresh_token,
                access_token,
                account_name: response.account_name,
                new_guard_data: response.new_guard_data,
            });
        }

        tokio::time::sleep(session.poll_interval).await;
    }

    Err(AuthError::TimedOut)
}

/// Like [`poll_until_tokens`], for a QR sign-in. Steam can hand out a new
/// challenge link while it waits (the QR code then changes); every new link
/// goes to `on_challenge` so the screen can draw the new code. The session
/// keeps the newest link and client id for the next poll.
pub async fn poll_qr_until_tokens(
    connection: &mut CmConnection,
    session: &mut AuthSession,
    max_attempts: u32,
    mut on_challenge: impl FnMut(&str),
) -> Result<LoginTokens, AuthError> {
    for _ in 0..max_attempts {
        let request = CAuthenticationPollAuthSessionStatusRequest {
            client_id: Some(session.client_id),
            request_id: Some(session.request_id.clone().into()),
            token_to_revoke: None,
        };
        let response: CAuthenticationPollAuthSessionStatusResponse = connection
            .call_service_method_unauthed("Authentication.PollAuthSessionStatus#1", &request)
            .await?;

        if let (Some(refresh_token), Some(access_token)) = (response.refresh_token, response.access_token) {
            return Ok(LoginTokens {
                refresh_token,
                access_token,
                account_name: response.account_name,
                new_guard_data: response.new_guard_data,
            });
        }

        if let Some(client_id) = response.new_client_id.filter(|id| *id != 0) {
            session.client_id = client_id;
        }
        if let Some(url) = response.new_challenge_url.filter(|url| !url.is_empty()) {
            session.challenge_url = Some(url.clone());
            on_challenge(&url);
        }

        tokio::time::sleep(session.poll_interval).await;
    }

    Err(AuthError::TimedOut)
}

/// The SteamID of a QR sign-in. Steam does not send it with the tokens, so
/// read the `sub` claim of the access token. Steam access tokens are JWTs:
/// three base64url parts separated by dots, with a JSON payload in the
/// second part.
pub fn steam_id_from_access_token(access_token: &str) -> Option<u64> {
    use base64::Engine as _;

    let payload = access_token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let subject = match json.get("sub")? {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Number(number) => number.to_string(),
        _ => return None,
    };
    subject.parse::<u64>().ok().filter(|id| *id != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_steam_id_from_an_access_token() {
        use base64::Engine as _;
        let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let header = engine.encode(br#"{"alg":"EdDSA","typ":"JWT","kid":"k"}"#);
        let payload = engine.encode(br#"{"iss":"steam","sub":"76561198000000000","aud":["client"],"exp":1800000000}"#);
        let token = format!("{header}.{payload}.signature");
        assert_eq!(steam_id_from_access_token(&token), Some(76561198000000000));
    }

    #[test]
    fn rejects_tokens_without_a_steam_id() {
        assert_eq!(steam_id_from_access_token("not-a-token"), None);
        assert_eq!(steam_id_from_access_token("a.b.c"), None);
        assert_eq!(steam_id_from_access_token(""), None);
    }
}
