//! The handful of EMsg values this crate needs. These three are a verified,
//! cross-checked constant of the protocol (confirmed against an independent
//! open-source Rust implementation), not a guess - a wrong value here would
//! make the handshake silently fail against every real CM server.
//!
//! The full EMsg enum (hundreds of values) belongs to a later phase once
//! we're dispatching actual protobuf client messages; channel encryption
//! only ever needs these three.

pub const K_EMSG_CHANNEL_ENCRYPT_REQUEST: u32 = 1303;
pub const K_EMSG_CHANNEL_ENCRYPT_RESPONSE: u32 = 1304;
pub const K_EMSG_CHANNEL_ENCRYPT_RESULT: u32 = 1305;

/// `k_EResultOK`. Only this one value is needed to check the handshake's
/// outcome; the rest of `EResult` arrives with the auth phase.
pub const K_ERESULT_OK: u32 = 1;
