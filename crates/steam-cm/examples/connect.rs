//! Connects to a real Steam CM server, runs the channel-encryption
//! handshake, and prints the result. Needs real internet access, so it
//! won't run inside a sandboxed build environment - try it from your own
//! machine:
//!
//! ```text
//! cargo run -p steam-cm --example connect
//! ```

#[tokio::main]
async fn main() {
    println!("Looking up a CM server...");
    let servers = steam_cm::discover_cm_servers(0)
        .await
        .expect("could not get a CM server list (web API and DNS fallback both failed)");
    println!("Got {} candidate server(s); trying the first one.", servers.len());

    let addr = servers[0];
    println!("Connecting to {addr}...");

    match steam_cm::CmConnection::connect(addr).await {
        Ok(connection) => {
            println!("Channel secured! {connection:?}");
        }
        Err(err) => {
            eprintln!("Handshake failed: {err}");
            std::process::exit(1);
        }
    }
}
