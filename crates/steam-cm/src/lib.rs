//! A connection to a Steam CM (Connection Manager) server, over plain TCP
//! or over the websocket gateway - server discovery, packet framing, and
//! (TCP only) the channel-encryption handshake that every other CM message
//! depends on there. See `connection` and `cm_list` module docs for why
//! websocket is the transport new code should prefer.

pub mod cm_list;
pub mod connection;
pub mod emsg;
pub mod framing;
pub mod handshake_messages;
pub mod header;
pub mod multi;
pub mod proto_envelope;

pub use cm_list::{discover_cm_servers, discover_cm_websocket_servers};
pub use connection::{CmConnection, ConnectError, RecvError, ServiceMethodError};
