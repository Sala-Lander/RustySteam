//! A TCP connection to a Steam CM (Connection Manager) server: packet
//! framing, server discovery, and the channel-encryption handshake that
//! every other CM message depends on.

pub mod cm_list;
pub mod connection;
pub mod emsg;
pub mod framing;
pub mod handshake_messages;
pub mod header;
pub mod proto_envelope;

pub use cm_list::discover_cm_servers;
pub use connection::{CmConnection, ConnectError, RecvError, ServiceMethodError};
