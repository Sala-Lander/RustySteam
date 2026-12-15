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

/// Used for every protobuf message sent after the channel is secured: a
/// generic "call this service method, not logged in yet" envelope, the
/// mechanism the auth flow rides on. (`ServiceMethodCallFromClient`, the
/// authenticated sibling used once we have a session, isn't needed yet.)
pub const K_EMSG_SERVICE_METHOD_CALL_FROM_CLIENT_NON_AUTHED: u32 = 9804;
/// The server's reply to a service-method call, correlated back to the
/// request via `jobid_target == jobid_source`.
pub const K_EMSG_SERVICE_METHOD_RESPONSE: u32 = 147;
/// A batch of other messages gzipped together. Not yet handled by this
/// crate - `proto_envelope::decode` errors out cleanly if it ever shows up,
/// rather than silently misinterpreting it as something else.
pub const K_EMSG_MULTI: u32 = 1;

/// High bit of the message-type field: set on every message once the
/// channel is encrypted, to mark it as using the protobuf header.
pub const PROTO_MASK: u32 = 0x8000_0000;

/// `k_EResultOK`. Only this one value is needed to check the handshake's
/// outcome; the rest of `EResult` arrives with the auth phase.
pub const K_ERESULT_OK: u32 = 1;
