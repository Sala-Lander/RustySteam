//! Cryptography for Steam's CM channel-encryption handshake.
//!
//! - [`universe_key`]: the fixed, public RSA key every client uses to start
//!   the handshake.
//! - [`session`]: generates and RSA-encrypts the AES session key sent in
//!   `ChannelEncryptResponse`.
//! - [`symmetric`]: the AES scheme used for every message afterwards.
//!
//! None of this is secret or proprietary - it's the same well-documented
//! handshake every open-source Steam client (official or not) performs to
//! talk to Valve's own CM servers.

pub mod session;
pub mod symmetric;
pub mod universe_key;

pub use session::{generate as generate_session_key, SessionKey};
pub use symmetric::{decrypt, encrypt, SymmetricError};
pub use universe_key::public_universe_key;
