//! Real sign-in: account name and password through `steam-auth`, Steam Guard
//! (typed code, or approval in the Steam app / by e-mail link), then the
//! signed-on CM session through `steam-session`.
//!
//! Every step is a plain future that runs inside the backend actor loop. The
//! connection is moved into the future and comes back with the result. The
//! refresh token is only kept in memory by the actor for as long as the app
//! runs; nothing is read from or written to disk.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use steam_auth::{AuthError, AuthSession, GuardKind as AuthGuardKind, LoginTokens, PasswordEncryptError};
use steam_cm::{CmConnection, ServiceMethodError};
use steam_session::{LogOnError, LogOnParams, LoggedOnSession};
use tokio::sync::mpsc;

use crate::library::{self, OwnedGame};
use crate::messages::{Event, GuardKind, GuardPrompt, LoginErrorKind, LoginStep};
use crate::model::Account;
use crate::OFFLINE_MESSAGE;

/// Name Steam shows in the account's list of signed-in devices.
const DEVICE_NAME: &str = "RustySteam";

/// How often `PollAuthSessionStatus` is tried (the server suggests about
/// five seconds between tries).
const POLL_ATTEMPTS: u32 = 30;

/// QR sign-in waits on the user to find a phone and approve the sign-in, so
/// it gets a longer budget than a typed-code confirmation.
const QR_POLL_ATTEMPTS: u32 = 120;

/// Time limit for one call that must answer (start and logon).
const CALL_TIMEOUT: Duration = Duration::from_secs(30);

const WRONG_CREDENTIALS: &str =
    "Account name or password is wrong. Check your account name and password.";
const WRONG_CREDENTIALS_EMAIL: &str =
    "Account name or password is wrong. Enter your account name, not your e-mail address.";
const WRONG_CODE: &str = "The Steam Guard code is wrong. Check the code and try again.";
const EXPIRED_CODE: &str = "The Steam Guard code has expired. Try again.";
const TOO_MANY_ATTEMPTS: &str = "Too many attempts. Wait a moment and try again.";
const TIMED_OUT: &str = "Steam is not responding in time. Try again.";
const NOT_CONFIRMED: &str = "The sign-in was not confirmed in time. Try again.";
const EXPIRED: &str = "The sign-in has expired. Try again.";
const REJECTED: &str = "Steam refused the sign-in. Try again.";
const FAILED: &str = "Sign-in failed. Try again.";
const SAVED_EXPIRED: &str = "Your saved session is no longer valid. Sign in again with your password.";
const QR_EXPIRED: &str = "The QR code has expired. Press Refresh for a new code.";

pub type LoginFuture = Pin<Box<dyn Future<Output = LoginEnd> + Send>>;

/// The login pieces of the signed-in account: kept in memory while the app
/// runs and, when "Remember session" is on, saved encrypted to disk by
/// `session_store`.
pub struct Relogin {
    pub account_name: String,
    pub refresh_token: String,
    pub steam_id: u64,
    /// Steam's `new_guard_data`, echoed back on a later password login.
    pub guard_data: Option<String>,
}

/// How a sign-in flow ends, plus whatever it still owns at that point.
pub enum LoginEnd {
    /// Steam wants a typed Steam Guard code.
    NeedCode {
        connection: CmConnection,
        auth: AuthSession,
        code_kind: AuthGuardKind,
        account: String,
        prompt: GuardPrompt,
    },
    /// The code was not accepted; the same session waits for another try.
    CodeRejected {
        connection: CmConnection,
        auth: AuthSession,
        code_kind: AuthGuardKind,
        account: String,
        message: String,
    },
    /// Signed in: the session, the in-memory relogin pieces and the owned
    /// games of the account.
    LoggedIn {
        session: LoggedOnSession,
        relogin: Relogin,
        account: Account,
        owned: Vec<OwnedGame>,
    },
    /// Signing in failed. `connection` is `None` when the flow lost it.
    Failed {
        connection: Option<CmConnection>,
        kind: LoginErrorKind,
        message: String,
    },
}

/// Start signing in with an account name and password. Ends with a Steam
/// Guard code prompt, a failed sign-in, or (when Steam needs no typed code)
/// the signed-in session.
pub fn begin_login(
    connection: CmConnection,
    account: String,
    password: String,
    events: mpsc::Sender<Event>,
) -> LoginFuture {
    Box::pin(async move {
        emit(&events, Event::LoginStep(LoginStep::CheckingAccount)).await;
        let mut connection = connection;
        let result = tokio::time::timeout(
            CALL_TIMEOUT,
            steam_auth::begin_auth_session_via_credentials(&mut connection, &account, &password, DEVICE_NAME, None),
        )
        .await;
        let auth = match result {
            Ok(Ok(auth)) => auth,
            Ok(Err(error)) => return begin_failed(&error, &account, connection),
            Err(_) => {
                return LoginEnd::Failed {
                    connection: None,
                    kind: LoginErrorKind::Timeout,
                    message: TIMED_OUT.to_string(),
                }
            }
        };

        // A typed code is preferred when Steam offers one. Without it the
        // sign-in is approved in the Steam app or through an e-mail link,
        // which only needs polling while the connecting screen stays up.
        let typed = auth.allowed_confirmations.iter().find_map(|confirmation| match confirmation.kind {
            AuthGuardKind::EmailCode | AuthGuardKind::DeviceCode => {
                Some((confirmation.kind, confirmation.message.clone()))
            }
            _ => None,
        });
        if let Some((code_kind, hint)) = typed {
            return LoginEnd::NeedCode {
                connection,
                code_kind,
                account,
                prompt: GuardPrompt::Code {
                    kind: guard_kind(code_kind),
                    hint,
                },
                auth,
            };
        }
        confirm_and_log_on(connection, auth, account, events).await
    })
}

/// Start signing in with a QR code. The backend sends `Event::LoginQr`
/// with the link for the QR code, then polls until the user approves the
/// sign-in in the Steam mobile app and the app can log on.
pub fn begin_qr_login(connection: CmConnection, events: mpsc::Sender<Event>) -> LoginFuture {
    Box::pin(async move {
        emit(&events, Event::LoginStep(LoginStep::CheckingAccount)).await;
        let mut connection = connection;
        let result = tokio::time::timeout(
            CALL_TIMEOUT,
            steam_auth::begin_auth_session_via_qr(&mut connection, DEVICE_NAME),
        )
        .await;
        let mut auth = match result {
            Ok(Ok(auth)) => auth,
            Ok(Err(error)) => return begin_failed(&error, "", connection),
            Err(_) => {
                return LoginEnd::Failed {
                    connection: None,
                    kind: LoginErrorKind::Timeout,
                    message: TIMED_OUT.to_string(),
                }
            }
        };
        let Some(url) = auth.qr_challenge_url().map(str::to_string) else {
            return LoginEnd::Failed {
                connection: Some(connection),
                kind: LoginErrorKind::Other,
                message: FAILED.to_string(),
            };
        };
        emit(&events, Event::LoginQr { url }).await;
        emit(&events, Event::LoginStep(LoginStep::CheckingGuard)).await;
        // Steam may rotate the QR link while it waits for the phone. Send
        // every new link to the screen, so the QR code stays valid.
        let qr_events = events.clone();
        let polled = steam_auth::poll_qr_until_tokens(&mut connection, &mut auth, QR_POLL_ATTEMPTS, |url| {
            let _ = qr_events.try_send(Event::LoginQr { url: url.to_string() });
        })
        .await;
        match polled {
            Ok(tokens) => {
                // Steam does not send the SteamID with the tokens of a QR
                // sign-in. Read it from the access token when it is there;
                // with 0, `log_on` uses the SteamID from its logon answer.
                auth.steamid = steam_auth::steam_id_from_access_token(&tokens.access_token).unwrap_or(0);
                let account = tokens.account_name.clone().unwrap_or_default();
                log_on(connection, auth, tokens, account, events).await
            }
            Err(error) => qr_poll_failed(error, connection),
        }
    })
}

/// Send the typed Steam Guard code, poll for the tokens and log on.
pub fn submit_code(
    connection: CmConnection,
    auth: AuthSession,
    code: String,
    code_kind: AuthGuardKind,
    account: String,
    events: mpsc::Sender<Event>,
) -> LoginFuture {
    Box::pin(async move {
        emit(&events, Event::LoginStep(LoginStep::CheckingGuard)).await;
        let mut connection = connection;
        if let Err(error) = steam_auth::submit_steam_guard_code(&mut connection, &auth, &code, code_kind).await {
            return code_failed(error, connection, auth, code_kind, account);
        }
        match steam_auth::poll_until_tokens(&mut connection, &auth, POLL_ATTEMPTS).await {
            Ok(tokens) => log_on(connection, auth, tokens, account, events).await,
            Err(error) => code_poll_failed(error, connection, auth, code_kind, account),
        }
    })
}

/// Poll for the tokens when no typed code is needed (no Steam Guard, or
/// approval in the Steam app / by e-mail link), then log on.
async fn confirm_and_log_on(
    mut connection: CmConnection,
    auth: AuthSession,
    account: String,
    events: mpsc::Sender<Event>,
) -> LoginEnd {
    emit(&events, Event::LoginStep(LoginStep::CheckingGuard)).await;
    match steam_auth::poll_until_tokens(&mut connection, &auth, POLL_ATTEMPTS).await {
        Ok(tokens) => log_on(connection, auth, tokens, account, events).await,
        Err(error) => confirm_poll_failed(error, connection),
    }
}

/// Send the real `CMsgClientLogon` with the refresh token and hand back the
/// signed-on session.
async fn log_on(
    connection: CmConnection,
    auth: AuthSession,
    tokens: LoginTokens,
    fallback_account: String,
    events: mpsc::Sender<Event>,
) -> LoginEnd {
    let account_name = tokens
        .account_name
        .clone()
        .filter(|name| !name.is_empty())
        .unwrap_or(fallback_account);
    emit(&events, Event::LoginStep(LoginStep::LoadingLibrary)).await;
    let auth_steam_id = auth.steamid;
    let params = LogOnParams {
        account_name: &account_name,
        refresh_token: &tokens.refresh_token,
        steam_id: auth_steam_id,
        cell_id: 0,
        machine_name: DEVICE_NAME,
    };
    let guard_data = tokens.new_guard_data.clone();
    match tokio::time::timeout(CALL_TIMEOUT, LoggedOnSession::log_on(connection, params)).await {
        Ok(Ok((mut session, _licenses))) => {
            let steam_id = if session.steam_id != 0 {
                session.steam_id
            } else {
                auth_steam_id
            };
            // Tell Steam the account is online - without this, friends/the
            // Steam app keep showing it as Offline even though the CM
            // session is fully logged on. Non-fatal: the rest of the app
            // still works if this one fire-and-forget send fails.
            let _ = session.set_online().await;
            // The real library: the games this account owns. A failure here
            // still leaves a signed-in session, just with an empty library.
            let owned = library::fetch_owned(&mut session, steam_id).await.unwrap_or_default();
            LoginEnd::LoggedIn {
                session,
                account: Account {
                    persona_name: account_name.clone(),
                    steam_id,
                },
                relogin: Relogin {
                    account_name,
                    refresh_token: tokens.refresh_token,
                    steam_id,
                    guard_data,
                },
                owned,
            }
        }
        Ok(Err(error)) => log_on_failed(error),
        Err(_) => LoginEnd::Failed {
            connection: None,
            kind: LoginErrorKind::Timeout,
            message: TIMED_OUT.to_string(),
        },
    }
}

/// Sign in with a saved session token (no password, no Steam Guard).
pub fn resume_login(
    connection: CmConnection,
    login: steam_auth::StoredLogin,
    persona_name: String,
    events: mpsc::Sender<Event>,
) -> LoginFuture {
    Box::pin(async move {
        emit(&events, Event::LoginStep(LoginStep::CheckingAccount)).await;
        let params = LogOnParams {
            account_name: &login.account_name,
            refresh_token: &login.refresh_token,
            steam_id: login.steam_id,
            cell_id: 0,
            machine_name: DEVICE_NAME,
        };
        match tokio::time::timeout(CALL_TIMEOUT, LoggedOnSession::log_on(connection, params)).await {
            Ok(Ok((mut session, _licenses))) => {
                let steam_id = if session.steam_id != 0 {
                    session.steam_id
                } else {
                    login.steam_id
                };
                let _ = session.set_online().await;
                emit(&events, Event::LoginStep(LoginStep::LoadingLibrary)).await;
                let owned = library::fetch_owned(&mut session, steam_id).await.unwrap_or_default();
                let account_name = login.account_name.clone();
                let persona = if persona_name.trim().is_empty() {
                    account_name.clone()
                } else {
                    persona_name
                };
                LoginEnd::LoggedIn {
                    session,
                    account: Account {
                        persona_name: persona,
                        steam_id,
                    },
                    relogin: Relogin {
                        account_name,
                        refresh_token: login.refresh_token,
                        steam_id,
                        guard_data: login.guard_data,
                    },
                    owned,
                }
            }
            Ok(Err(error)) => saved_login_failed(error),
            Err(_) => LoginEnd::Failed {
                connection: None,
                kind: LoginErrorKind::Timeout,
                message: TIMED_OUT.to_string(),
            },
        }
    })
}

fn saved_login_failed(error: LogOnError) -> LoginEnd {
    match error {
        LogOnError::Rejected(code) => match code {
            3 | 13 | 20 => LoginEnd::Failed {
                connection: None,
                kind: LoginErrorKind::Network,
                message: OFFLINE_MESSAGE.to_string(),
            },
            // Steam no longer accepts the saved token: the caller removes
            // the saved session file.
            5 | 8 | 12 | 15 | 18 | 26 | 27 => LoginEnd::Failed {
                connection: None,
                kind: LoginErrorKind::Expired,
                message: SAVED_EXPIRED.to_string(),
            },
            _ => LoginEnd::Failed {
                connection: None,
                kind: LoginErrorKind::Other,
                message: FAILED.to_string(),
            },
        },
        _ => LoginEnd::Failed {
            connection: None,
            kind: LoginErrorKind::Network,
            message: OFFLINE_MESSAGE.to_string(),
        },
    }
}

// -- error classification ----------------------------------------------------

async fn emit(events: &mpsc::Sender<Event>, event: Event) {
    let _ = events.send(event).await;
}

fn guard_kind(kind: AuthGuardKind) -> GuardKind {
    match kind {
        AuthGuardKind::EmailCode => GuardKind::EmailCode,
        _ => GuardKind::DeviceCode,
    }
}

/// The Steam `EResult` of an auth error, if Steam answered with one.
fn eresult_of(error: &AuthError) -> Option<i32> {
    match error {
        AuthError::ServiceMethod(ServiceMethodError::Failed { eresult, .. }) => Some(*eresult),
        AuthError::PasswordEncrypt(PasswordEncryptError::ServiceMethod(ServiceMethodError::Failed {
            eresult,
            ..
        })) => Some(*eresult),
        _ => None,
    }
}

fn begin_failed(error: &AuthError, account: &str, connection: CmConnection) -> LoginEnd {
    match eresult_of(error) {
        // Steam did not accept the account name / password pair.
        Some(5) => {
            let message = if account.contains('@') {
                WRONG_CREDENTIALS_EMAIL
            } else {
                WRONG_CREDENTIALS
            };
            LoginEnd::Failed {
                connection: Some(connection),
                kind: LoginErrorKind::Credentials,
                message: message.to_string(),
            }
        }
        Some(84) => LoginEnd::Failed {
            connection: Some(connection),
            kind: LoginErrorKind::Other,
            message: TOO_MANY_ATTEMPTS.to_string(),
        },
        Some(3 | 13 | 20) => LoginEnd::Failed {
            connection: None,
            kind: LoginErrorKind::Network,
            message: OFFLINE_MESSAGE.to_string(),
        },
        Some(_) => LoginEnd::Failed {
            connection: Some(connection),
            kind: LoginErrorKind::Other,
            message: FAILED.to_string(),
        },
        None => match error {
            AuthError::TimedOut => LoginEnd::Failed {
                connection: None,
                kind: LoginErrorKind::Timeout,
                message: TIMED_OUT.to_string(),
            },
            // A malformed RSA key from Steam is not a network problem, but
            // the answer still did not work: keep the connection for a retry.
            AuthError::PasswordEncrypt(error) if !matches!(error, PasswordEncryptError::ServiceMethod(_)) => {
                LoginEnd::Failed {
                    connection: Some(connection),
                    kind: LoginErrorKind::Other,
                    message: FAILED.to_string(),
                }
            }
            _ => LoginEnd::Failed {
                connection: None,
                kind: LoginErrorKind::Network,
                message: OFFLINE_MESSAGE.to_string(),
            },
        },
    }
}

fn code_failed(
    error: AuthError,
    connection: CmConnection,
    auth: AuthSession,
    code_kind: AuthGuardKind,
    account: String,
) -> LoginEnd {
    match eresult_of(&error) {
        Some(5 | 2 | 88) => LoginEnd::CodeRejected {
            connection,
            auth,
            code_kind,
            account,
            message: WRONG_CODE.to_string(),
        },
        Some(65 | 27) => LoginEnd::CodeRejected {
            connection,
            auth,
            code_kind,
            account,
            message: EXPIRED_CODE.to_string(),
        },
        // Too many tries: keep the prompt up so the user can wait and retry.
        Some(84) => LoginEnd::CodeRejected {
            connection,
            auth,
            code_kind,
            account,
            message: TOO_MANY_ATTEMPTS.to_string(),
        },
        Some(3 | 13 | 20) => LoginEnd::Failed {
            connection: None,
            kind: LoginErrorKind::Network,
            message: OFFLINE_MESSAGE.to_string(),
        },
        Some(_) => LoginEnd::Failed {
            connection: Some(connection),
            kind: LoginErrorKind::Other,
            message: FAILED.to_string(),
        },
        None => LoginEnd::Failed {
            connection: None,
            kind: LoginErrorKind::Network,
            message: OFFLINE_MESSAGE.to_string(),
        },
    }
}

fn code_poll_failed(
    error: AuthError,
    connection: CmConnection,
    auth: AuthSession,
    code_kind: AuthGuardKind,
    account: String,
) -> LoginEnd {
    if let AuthError::TimedOut = error {
        return LoginEnd::Failed {
            connection: Some(connection),
            kind: LoginErrorKind::Timeout,
            message: NOT_CONFIRMED.to_string(),
        };
    }
    match eresult_of(&error) {
        Some(5 | 2 | 65 | 27 | 88) => LoginEnd::CodeRejected {
            connection,
            auth,
            code_kind,
            account,
            message: WRONG_CODE.to_string(),
        },
        Some(84) => LoginEnd::CodeRejected {
            connection,
            auth,
            code_kind,
            account,
            message: TOO_MANY_ATTEMPTS.to_string(),
        },
        Some(3 | 13 | 20) => LoginEnd::Failed {
            connection: None,
            kind: LoginErrorKind::Network,
            message: OFFLINE_MESSAGE.to_string(),
        },
        Some(_) => LoginEnd::Failed {
            connection: Some(connection),
            kind: LoginErrorKind::Other,
            message: FAILED.to_string(),
        },
        None => LoginEnd::Failed {
            connection: None,
            kind: LoginErrorKind::Network,
            message: OFFLINE_MESSAGE.to_string(),
        },
    }
}

fn confirm_poll_failed(error: AuthError, connection: CmConnection) -> LoginEnd {
    if let AuthError::TimedOut = error {
        return LoginEnd::Failed {
            connection: Some(connection),
            kind: LoginErrorKind::Timeout,
            message: NOT_CONFIRMED.to_string(),
        };
    }
    match eresult_of(&error) {
        Some(5 | 2 | 27 | 65) => LoginEnd::Failed {
            connection: Some(connection),
            kind: LoginErrorKind::Expired,
            message: EXPIRED.to_string(),
        },
        Some(84) => LoginEnd::Failed {
            connection: Some(connection),
            kind: LoginErrorKind::Other,
            message: TOO_MANY_ATTEMPTS.to_string(),
        },
        Some(3 | 13 | 20) => LoginEnd::Failed {
            connection: None,
            kind: LoginErrorKind::Network,
            message: OFFLINE_MESSAGE.to_string(),
        },
        Some(_) => LoginEnd::Failed {
            connection: Some(connection),
            kind: LoginErrorKind::Other,
            message: FAILED.to_string(),
        },
        None => LoginEnd::Failed {
            connection: None,
            kind: LoginErrorKind::Network,
            message: OFFLINE_MESSAGE.to_string(),
        },
    }
}

/// A QR poll or its time budget failed. An expired or cancelled QR session
/// gets its own text, because starting again is the only fix.
fn qr_poll_failed(error: AuthError, connection: CmConnection) -> LoginEnd {
    if let AuthError::TimedOut = error {
        return LoginEnd::Failed {
            connection: Some(connection),
            kind: LoginErrorKind::Timeout,
            message: NOT_CONFIRMED.to_string(),
        };
    }
    match eresult_of(&error) {
        Some(5 | 27 | 65) => LoginEnd::Failed {
            connection: Some(connection),
            kind: LoginErrorKind::Expired,
            message: QR_EXPIRED.to_string(),
        },
        Some(84) => LoginEnd::Failed {
            connection: Some(connection),
            kind: LoginErrorKind::Other,
            message: TOO_MANY_ATTEMPTS.to_string(),
        },
        Some(3 | 13 | 20) => LoginEnd::Failed {
            connection: None,
            kind: LoginErrorKind::Network,
            message: OFFLINE_MESSAGE.to_string(),
        },
        Some(_) => LoginEnd::Failed {
            connection: Some(connection),
            kind: LoginErrorKind::Other,
            message: FAILED.to_string(),
        },
        None => LoginEnd::Failed {
            connection: None,
            kind: LoginErrorKind::Network,
            message: OFFLINE_MESSAGE.to_string(),
        },
    }
}

fn log_on_failed(error: LogOnError) -> LoginEnd {
    match error {
        LogOnError::Rejected(code) => match code {
            3 | 13 | 20 => LoginEnd::Failed {
                connection: None,
                kind: LoginErrorKind::Network,
                message: OFFLINE_MESSAGE.to_string(),
            },
            5 | 8 | 12 | 15 | 18 | 26 | 27 => LoginEnd::Failed {
                connection: None,
                kind: LoginErrorKind::Rejected,
                message: REJECTED.to_string(),
            },
            _ => LoginEnd::Failed {
                connection: None,
                kind: LoginErrorKind::Other,
                message: FAILED.to_string(),
            },
        },
        _ => LoginEnd::Failed {
            connection: None,
            kind: LoginErrorKind::Network,
            message: OFFLINE_MESSAGE.to_string(),
        },
    }
}
