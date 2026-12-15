//! Finishing what `steam-auth` starts: taking the refresh/access token it
//! hands back and actually logging on to the CM connection with it
//! (`CMsgClientLogon`), then giving the rest of the client (content system,
//! friends, ...) a logged-on session to send further requests over.

mod multi;
mod session;

pub use session::{
    LogOnError, LogOnParams, LoggedOnSession, RawMessage, SessionError, OS_TYPE_WINDOWS,
};
