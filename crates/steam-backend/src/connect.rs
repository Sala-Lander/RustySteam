//! Finding a Steam CM server and opening a connection - the same path
//! `steam-cli` uses: the websocket gateway first, plain TCP as the fallback,
//! under one overall time limit so the UI is never left waiting forever.

use std::time::Duration;

use steam_cm::CmConnection;

/// How long the startup connection attempt may take, including server
/// discovery and every connect attempt.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// Try to open a real connection to Steam. Returns `None` when Steam cannot
/// be reached in time; the caller turns that into a friendly message.
pub async fn connect() -> Option<CmConnection> {
    tokio::time::timeout(CONNECT_TIMEOUT, connect_with_fallback()).await.ok().flatten()
}

async fn connect_with_fallback() -> Option<CmConnection> {
    if let Ok(urls) = steam_cm::discover_cm_websocket_servers(0).await {
        for url in &urls {
            if let Ok(connection) = CmConnection::connect_websocket(url).await {
                return Some(connection);
            }
        }
    }
    let addrs = steam_cm::discover_cm_servers(0).await.ok()?;
    for addr in &addrs {
        if let Ok(connection) = CmConnection::connect(*addr).await {
            return Some(connection);
        }
    }
    None
}
