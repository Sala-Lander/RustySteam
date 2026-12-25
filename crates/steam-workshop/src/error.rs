//! Errors of the Workshop crate, with text ready for the user.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum WorkshopError {
    #[error(transparent)]
    Session(#[from] steam_session::SessionError),
    #[error("Could not load the game info: {0}")]
    AppInfo(String),
    #[error("Could not get the Workshop depot key: {0}")]
    DepotKey(String),
    #[error("This Workshop item has no downloadable content.")]
    NoContent,
    #[error("The download URL is not a Steam host.")]
    BadUrl,
    #[error("Could not reach the download server: {0}")]
    Http(String),
    #[error("The download server refused the request (HTTP {0}).")]
    HttpStatus(u16),
    #[error("The content of this Workshop item could not be downloaded from Steam.")]
    NoManifest,
    #[error("Writing the Workshop files failed: {0}")]
    Install(String),
    #[error("Writing the Workshop record failed: {0}")]
    Record(String),
}

impl WorkshopError {
    /// Text ready for the user. Connection errors get the same wording as
    /// the rest of the app.
    pub fn user_message(&self) -> String {
        match self {
            WorkshopError::Session(error) => session_message(error),
            other => other.to_string(),
        }
    }
}

/// Friendly text for one session error.
pub fn session_message(error: &steam_session::SessionError) -> String {
    match error {
        steam_session::SessionError::ServiceMethodFailed { eresult, .. } => format!(
            "Steam refused the request: {} (EResult {eresult}).",
            steam_store::eresult_text(*eresult)
        ),
        steam_session::SessionError::Timeout => "Steam did not answer in time. Try again.".to_string(),
        steam_session::SessionError::UnexpectedReply { .. } => {
            "Steam sent an unexpected answer. Try again.".to_string()
        }
        _ => "Connection to Steam was lost. Try again.".to_string(),
    }
}
