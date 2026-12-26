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
/// The authenticated sibling of [`K_EMSG_SERVICE_METHOD_CALL_FROM_CLIENT_NON_AUTHED`],
/// used once a CM session is logged on (steam-session).
pub const K_EMSG_SERVICE_METHOD_CALL_FROM_CLIENT: u32 = 151;
/// A batch of other messages gzipped (or just concatenated) together.
/// Unwrapped by steam-session, not by this crate.
pub const K_EMSG_MULTI: u32 = 1;
/// The first message a client sends on a websocket CM connection (no
/// channel-encryption handshake runs there, so this takes its place as the
/// server's cue that a real client is on the other end) - confirmed against
/// `enums_clientserver.proto`'s `k_EMsgClientHello = 9805` and against
/// `steam-vent`'s `connection/raw.rs`, which sends it immediately after the
/// websocket connects, before anything else.
pub const K_EMSG_CLIENT_HELLO: u32 = 9805;
/// Log on to an existing CM connection with a Steam account (steam-session).
pub const K_EMSG_CLIENT_LOGON: u32 = 5514;
/// The server's reply to [`K_EMSG_CLIENT_LOGON`].
pub const K_EMSG_CLIENT_LOGON_RESPONSE: u32 = 751;
/// Sent by the server after a successful logon, listing owned packages.
pub const K_EMSG_CLIENT_LICENSE_LIST: u32 = 780;
/// Request/response pair for fetching a depot's AES decryption key.
pub const K_EMSG_CLIENT_GET_DEPOT_DECRYPTION_KEY: u32 = 5438;
pub const K_EMSG_CLIENT_GET_DEPOT_DECRYPTION_KEY_RESPONSE: u32 = 5439;
/// Request/response pair for fetching app/package metadata (PICS).
pub const K_EMSG_CLIENT_PICS_PRODUCT_INFO_REQUEST: u32 = 8903;
pub const K_EMSG_CLIENT_PICS_PRODUCT_INFO_RESPONSE: u32 = 8904;
/// Sent to end a logged-on CM session (sign out).
pub const K_EMSG_CLIENT_LOG_OFF: u32 = 706;
/// The server's reply to [`K_EMSG_CLIENT_LOG_OFF`].
pub const K_EMSG_CLIENT_LOGGED_OFF: u32 = 757;

/// Friends and chat (classic CM messages, see
/// `steammessages_clientserver_friends.proto`). Sent one-way by the client;
/// their answers arrive as unsolicited pushes (`PersonaState`,
/// `FriendsList`, `FriendMsgIncoming`).
///
/// `ChangeStatus` (716) tells Steam the client's online/away/busy state
/// (`persona_state`) - without this, the account never shows as Online to
/// friends/the Steam app even though the CM session itself is fully logged
/// on.
pub const K_EMSG_CLIENT_CHANGE_STATUS: u32 = 716;
/// Tells Steam which game the client is in (an empty list: none). Steam
/// only serves an account's own user stats while the game is "played".
pub const K_EMSG_CLIENT_GAMES_PLAYED: u32 = 742;
/// User stats (stats and achievement unlock bits) request/response pair.
pub const K_EMSG_CLIENT_GET_USER_STATS: u32 = 818;
pub const K_EMSG_CLIENT_GET_USER_STATS_RESPONSE: u32 = 819;
/// Stores new stats (and so achievement unlocks) for the account.
pub const K_EMSG_CLIENT_STORE_USER_STATS2: u32 = 5466;
pub const K_EMSG_CLIENT_STORE_USER_STATS_RESPONSE: u32 = 821;
pub const K_EMSG_CLIENT_FRIEND_MSG: u32 = 718;
pub const K_EMSG_CLIENT_PERSONA_STATE: u32 = 766;
pub const K_EMSG_CLIENT_FRIENDS_LIST: u32 = 767;
pub const K_EMSG_CLIENT_REQUEST_FRIEND_DATA: u32 = 815;
pub const K_EMSG_CLIENT_FRIEND_MSG_INCOMING: u32 = 5427;
pub const K_EMSG_CLIENT_FRIEND_MSG_ECHO_TO_SENDER: u32 = 5578;
pub const K_EMSG_CLIENT_PERSONA_CHANGE_RESPONSE: u32 = 5584;

/// High bit of the message-type field: set on every message once the
/// channel is encrypted, to mark it as using the protobuf header.
pub const PROTO_MASK: u32 = 0x8000_0000;

/// `k_EResultOK`. Only this one value is needed to check the handshake's
/// outcome; the rest of `EResult` arrives with the auth phase.
pub const K_ERESULT_OK: u32 = 1;
