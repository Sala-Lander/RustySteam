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

const DEVICE_NAME: &str = "RustySteam";

const POLL_ATTEMPTS: u32 = 30;

const QR_POLL_ATTEMPTS: u32 = 120;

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

pub struct Relogin {
    pub account_name: String,
    pub refresh_token: String,
    pub steam_id: u64,

    pub guard_data: Option<String>,
}

pub enum LoginEnd {

    NeedCode {
        connection: CmConnection,
        auth: AuthSession,
        code_kind: AuthGuardKind,
        account: String,
        prompt: GuardPrompt,
    },

    CodeRejected {
        connection: CmConnection,
        auth: AuthSession,
        code_kind: AuthGuardKind,
        account: String,
        message: String,
    },

    LoggedIn {
        session: LoggedOnSession,
        relogin: Relogin,
        account: Account,
        owned: Vec<OwnedGame>,

        owned_ok: bool,
    },

    Failed {
        connection: Option<CmConnection>,
        kind: LoginErrorKind,
        message: String,
    },
}

pub fn begin_login(
    connection: CmConnection,
    account: String,
    password: String,
    guard_data: Option<String>,
    events: mpsc::Sender<Event>,
) -> LoginFuture {
    Box::pin(async move {
        emit(&events, Event::LoginStep(LoginStep::CheckingAccount)).await;
        let mut connection = connection;
        let result = tokio::time::timeout(
            CALL_TIMEOUT,
            steam_auth::begin_auth_session_via_credentials(
                &mut connection,
                &account,
                &password,
                DEVICE_NAME,
                guard_data,
            ),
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

        let qr_events = events.clone();
        let polled = steam_auth::poll_qr_until_tokens(&mut connection, &mut auth, QR_POLL_ATTEMPTS, |url| {
            let _ = qr_events.try_send(Event::LoginQr { url: url.to_string() });
        })
        .await;
        match polled {
            Ok(tokens) => {

                auth.steamid = steam_auth::steam_id_from_access_token(&tokens.access_token).unwrap_or(0);
                let account = tokens.account_name.clone().unwrap_or_default();
                log_on(connection, auth, tokens, account, events).await
            }
            Err(error) => qr_poll_failed(error, connection),
        }
    })
}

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

            let _ = session.set_online().await;

            let (owned, owned_ok) = fetch_owned_for_login(&mut session, steam_id).await;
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
                owned_ok,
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
                let (owned, owned_ok) = fetch_owned_for_login(&mut session, steam_id).await;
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
                    owned_ok,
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

async fn fetch_owned_for_login(session: &mut LoggedOnSession, steam_id: u64) -> (Vec<OwnedGame>, bool) {
    match library::fetch_owned(session, steam_id).await {
        Ok(owned) => (owned, true),
        Err(error) => {
            tracing::warn!(error = %error, "could not load owned games during sign-in; saved downloads stay untouched");
            (Vec::new(), false)
        }
    }
}

fn saved_login_failed(error: LogOnError) -> LoginEnd {
    match error {
        LogOnError::Rejected(code) => match code {
            3 | 13 | 20 => LoginEnd::Failed {
                connection: None,
                kind: LoginErrorKind::Network,
                message: OFFLINE_MESSAGE.to_string(),
            },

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

async fn emit(events: &mpsc::Sender<Event>, event: Event) {
    let _ = events.send(event).await;
}

fn guard_kind(kind: AuthGuardKind) -> GuardKind {
    match kind {
        AuthGuardKind::EmailCode => GuardKind::EmailCode,
        _ => GuardKind::DeviceCode,
    }
}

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
