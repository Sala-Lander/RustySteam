//! Steam login: password encryption, Steam Guard, polling for tokens, and
//! (optionally) saving the resulting refresh token for the next run.
//!
//! Built directly on `steam-cm`'s `CmConnection` - the whole flow
//! (`Authentication.GetPasswordRSAPublicKey`, `BeginAuthSessionViaCredentials`,
//! `UpdateAuthSessionWithSteamGuardCode`, `PollAuthSessionStatus`) is a
//! sequence of service-method calls over the same encrypted CM channel used
//! to reach the rest of Steam, not a separate HTTPS API.
//!
//! Typical flow:
//!
//! ```no_run
//! # async fn example(connection: &mut steam_cm::CmConnection) -> Result<(), Box<dyn std::error::Error>> {
//! use steam_auth::{begin_auth_session_via_credentials, poll_until_tokens};
//!
//! let session = begin_auth_session_via_credentials(
//!     connection,
//!     "my_account",
//!     "my_password",
//!     "RustySteam",
//!     None,
//! )
//! .await?;
//!
//! if session.needs_no_guard() {
//!     let tokens = poll_until_tokens(connection, &session, 30).await?;
//!     println!("logged in, refresh token len = {}", tokens.refresh_token.len());
//! } else {
//!     // Inspect `session.allowed_confirmations`, ask the user for a code
//!     // (or just wait, for device/email confirmation), then either call
//!     // `submit_steam_guard_code` or go straight to `poll_until_tokens`.
//! }
//! # Ok(())
//! # }
//! ```
//!
//! To skip the password/Steam Guard next time, save the tokens with
//! [`save_session`] (see the `store` module docs for what is stored, where,
//! and the caveats) and reuse the refresh token on the next logon.

mod flow;
mod password;
mod qr;
mod store;

pub use flow::{
    begin_auth_session_via_credentials, poll_until_tokens, submit_steam_guard_code, AllowedConfirmation,
    AuthError, AuthSession, GuardKind, LoginTokens,
};
pub use password::{encrypt_password, EncryptedPassword, PasswordEncryptError};
pub use qr::{begin_auth_session_via_qr, poll_qr_session, QrPoll, QrSession};
pub use store::{
    default_session_path, load_session, remove_session, save_session, StoredLogin, StoreError,
};
