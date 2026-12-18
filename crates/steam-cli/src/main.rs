//! A small interactive smoke-test CLI, not a library: logs in against the
//! real Steam network with a username/password/Steam Guard code
//! (`steam-auth` + `steam-session`), prints whatever owned packages come
//! back, fetches one app's PICS info (`steam-content`), optionally
//! installs one of its depots (`steam-install`), and - phase 6 - can then
//! launch the installed app (`steam-launch`): parse its `config.launch`
//! entries, pick the Windows one, and spawn the process.
//!
//! Run it with `cargo run -p steam-cli` and follow the prompts. Everything
//! here is a thin, deliberately unpolished wrapper around the library
//! crates - the point is to exercise them against the live network by
//! hand, not to be a real client UI (that's a later phase).
//!
//! `anyhow` (rather than this workspace's usual per-crate `thiserror`
//! enums) is used throughout on purpose: this is a binary whose only
//! "caller" is a human reading error messages in a terminal, not other
//! code that needs to match on error variants.

use std::io::{self, Write};
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use prost::Message as _;
use steam_auth::{AuthSession, GuardKind, LoginTokens};
use steam_cm::CmConnection;
use steam_content::cdn_directory;
use steam_install::acf::{AcfDepot, AppManifestInfo};
use steam_install::{CdnChunkSource, InstallRequest, InstallState};
use steam_session::{LogOnParams, LoggedOnSession};

#[tokio::main]
async fn main() -> Result<()> {
    println!("=== RustySteam CLI - handmatige smoke test (login, licenses, PICS) ===\n");

    let username = prompt("Steam-gebruikersnaam: ")?;
    let password =
        rpassword::prompt_password("Steam-wachtwoord (niet zichtbaar): ").context("wachtwoord lezen mislukt")?;
    let app_id = prompt_app_id()?;

    println!("\n[1/5] CM-server opzoeken en verbinden...");
    let mut connection = connect_to_cm().await?;
    println!("  verbonden (universe = {})", connection.universe);

    println!("\n[2/5] Inloggen met gebruikersnaam/wachtwoord...");
    let auth_session = steam_auth::begin_auth_session_via_credentials(
        &mut connection,
        &username,
        &password,
        "RustySteam CLI",
        None,
    )
    .await
    .context("BeginAuthSessionViaCredentials is mislukt")?;

    let tokens = if auth_session.needs_no_guard() {
        steam_auth::poll_until_tokens(&mut connection, &auth_session, 30)
            .await
            .context("inloggen zonder Steam Guard is mislukt")?
    } else {
        resolve_steam_guard(&mut connection, &auth_session).await?
    };
    println!(
        "  ingelogd als '{}'.",
        tokens.account_name.as_deref().unwrap_or(&username)
    );

    println!("\n[3/5] CMsgClientLogon versturen...");
    let (mut session, mut licenses) = LoggedOnSession::log_on(
        connection,
        LogOnParams {
            account_name: &username,
            refresh_token: &tokens.refresh_token,
            steam_id: auth_session.steamid,
            cell_id: 0,
            machine_name: "RustySteam CLI",
        },
    )
    .await
    .context("CMsgClientLogon is mislukt")?;
    println!("  ingelogd. SteamID = {}", session.steam_id);

    println!("\n[4/5] Owned packages/licenties...");
    if licenses.is_empty() {
        // The license list isn't guaranteed to arrive bundled with the
        // logon response - give the server a short window to push it
        // separately before giving up.
        licenses = collect_license_list(&mut session, Duration::from_secs(3)).await;
    }
    if licenses.is_empty() {
        println!("  (geen licenties binnengekomen binnen de wachttijd - dat hoeft niets te betekenen)");
    } else {
        println!("  {} package(s):", licenses.len());
        for license in &licenses {
            println!("   - package_id {}", license.package_id.unwrap_or(0));
        }
    }

    println!("\n[5/5] PICS-info voor app {app_id} (installatie en launch volgen optioneel hierna)...");
    let app_info = print_app_info(&mut session, app_id).await;

    if let Some(app_info) = app_info {
        let installed_dir = maybe_install_depot(&mut session, app_id, &app_info).await;
        maybe_launch_app(app_id, &app_info, installed_dir.as_deref());
    }

    println!("\nKlaar.");
    Ok(())
}

fn prompt(label: &str) -> Result<String> {
    print!("{label}");
    io::stdout().flush().context("stdout flushen mislukt")?;
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .context("invoer lezen mislukt")?;
    Ok(line.trim().to_string())
}

fn prompt_app_id() -> Result<u32> {
    const DEFAULT_APP_ID: u32 = 440; // Team Fortress 2 - free, good default for a PICS smoke test.
    let raw = prompt(&format!("App-ID voor PICS-info [{DEFAULT_APP_ID}]: "))?;
    if raw.is_empty() {
        return Ok(DEFAULT_APP_ID);
    }
    raw.parse()
        .with_context(|| format!("'{raw}' is geen geldige App-ID"))
}

/// Connect to a CM server, preferring the websocket gateway and only
/// falling back to plain TCP if every websocket attempt failed. Earlier
/// versions of this CLI only ever tried plain TCP ("netfilter") CM
/// servers; that protocol still works, but hung or failed specifically at
/// `BeginAuthSessionViaCredentials` far more often in practice than it
/// should have, because Valve's netfilter CM fleet has become
/// comparatively unreliable for new, non-official clients at exactly that
/// "no session yet" stage. Websocket CM (`wss://.../cmsocket/`, TLS-secured,
/// no extra handshake - see `steam_cm::connection` module docs) is the path
/// the real Steam client and other independent open-source Rust Steam
/// clients (`steam-vent`, `vapour-protocol`) actually rely on, so it's
/// tried first here.
async fn connect_to_cm() -> Result<CmConnection> {
    match steam_cm::discover_cm_websocket_servers(0).await {
        Ok(urls) => {
            println!("  {} websocket-adres(sen) gevonden, verbinden...", urls.len());
            match connect_to_any_websocket(&urls).await {
                Ok(connection) => return Ok(connection),
                Err(e) => eprintln!("  websocket-verbinding volledig mislukt, probeer TCP als terugval: {e:#}"),
            }
        }
        Err(e) => eprintln!("  websocket-serverlijst ophalen mislukt, probeer TCP als terugval: {e}"),
    }

    let addrs = steam_cm::discover_cm_servers(0)
        .await
        .context("CM-serverlijst ophalen (TCP) is mislukt")?;
    println!("  {} TCP-adres(sen) gevonden, verbinden...", addrs.len());
    connect_to_any_tcp(&addrs).await
}

/// Try every discovered websocket URL in order and connect to the first
/// one that accepts the connection.
async fn connect_to_any_websocket(urls: &[String]) -> Result<CmConnection> {
    let mut last_error = None;
    for url in urls {
        match CmConnection::connect_websocket(url).await {
            Ok(connection) => return Ok(connection),
            Err(e) => {
                eprintln!("  kon niet verbinden met {url}: {e}");
                last_error = Some(e);
            }
        }
    }
    Err(match last_error {
        Some(e) => anyhow!(e).context("geen enkele websocket-CM-server was bereikbaar"),
        None => anyhow!("de websocket-serverlijst was leeg"),
    })
}

/// Try every discovered CM address in order and connect to the first one
/// that accepts the connection - the directory sometimes returns servers
/// that are temporarily unreachable.
async fn connect_to_any_tcp(addrs: &[SocketAddr]) -> Result<CmConnection> {
    let mut last_error = None;
    for addr in addrs {
        match CmConnection::connect(*addr).await {
            Ok(connection) => return Ok(connection),
            Err(e) => {
                eprintln!("  kon niet verbinden met {addr}: {e}");
                last_error = Some(e);
            }
        }
    }
    Err(match last_error {
        Some(e) => anyhow!(e).context("geen enkele CM-server was bereikbaar"),
        None => anyhow!("de serverlijst was leeg"),
    })
}

/// Handle whatever Steam Guard confirmation the account needs, then poll
/// until tokens come back.
async fn resolve_steam_guard(
    connection: &mut CmConnection,
    session: &AuthSession,
) -> Result<LoginTokens> {
    println!("  Steam Guard is vereist. Aangeboden bevestigingen:");
    for confirmation in &session.allowed_confirmations {
        let detail = confirmation
            .message
            .as_deref()
            .map(|m| format!(" ({m})"))
            .unwrap_or_default();
        println!("   - {:?}{detail}", confirmation.kind);
    }

    let typed_code_confirmation = session
        .allowed_confirmations
        .iter()
        .find(|c| matches!(c.kind, GuardKind::EmailCode | GuardKind::DeviceCode));

    match typed_code_confirmation {
        Some(confirmation) => {
            let code = prompt(&format!(
                "Voer de Steam Guard-code in ({:?}): ",
                confirmation.kind
            ))?;
            steam_auth::submit_steam_guard_code(connection, session, &code, confirmation.kind)
                .await
                .context("de Steam Guard-code werd afgewezen")?;
        }
        None => {
            println!(
                "  Bevestig de login via de Steam Mobile app of de e-maillink - er wordt hier automatisch op gepolld..."
            );
        }
    }

    steam_auth::poll_until_tokens(connection, session, 60)
        .await
        .context("wachten op bevestiging is verlopen of mislukt")
}

/// Wait up to `timeout` for the server to push `CMsgClientLicenseList`
/// (EMsg 780) - an unsolicited message, not a request/response pair, so
/// this just drains whatever else shows up in the meantime.
async fn collect_license_list(
    session: &mut LoggedOnSession,
    timeout: Duration,
) -> Vec<steam_protos::c_msg_client_license_list::License> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Vec::new();
        }
        match tokio::time::timeout(remaining, session.recv_message()).await {
            Ok(Ok(msg)) if msg.emsg == steam_cm::emsg::K_EMSG_CLIENT_LICENSE_LIST => {
                if let Ok(list) = steam_protos::CMsgClientLicenseList::decode(msg.body.as_slice()) {
                    return list.licenses;
                }
            }
            Ok(Ok(_other_push)) => continue,
            Ok(Err(_)) | Err(_) => return Vec::new(),
        }
    }
}

/// Fetch and print a short summary of one app's PICS info, returning it so
/// the caller can reuse it (e.g. to look up a depot's manifest gid)
/// without fetching it twice. Errors are printed rather than propagated -
/// a missing/gated app shouldn't abort the whole run, since the point of
/// this command is to be run repeatedly against different app ids while
/// poking at the client.
async fn print_app_info(session: &mut LoggedOnSession, app_id: u32) -> Option<steam_content::AppInfo> {
    let http = reqwest::Client::new();
    let info = match steam_content::get_app_info(&http, session, app_id, None, false).await {
        Ok(info) => info,
        Err(e) => {
            println!("  kon PICS-info niet ophalen: {e}");
            return None;
        }
    };

    let name = info
        .vdf
        .path("common.name")
        .and_then(|v| v.as_str())
        .unwrap_or("?");
    let app_type = info
        .vdf
        .path("common.type")
        .and_then(|v| v.as_str())
        .unwrap_or("?");
    println!("  naam: {name}");
    println!("  type: {app_type}");
    println!("  change_number: {}", info.change_number);

    let Some(depots) = info.vdf.path("depots").and_then(|v| v.as_obj()) else {
        println!("  geen depots gevonden in de app-info.");
        return Some(info);
    };

    println!("  depots:");
    for (key, _) in depots {
        let Ok(depot_id) = key.parse::<u32>() else {
            continue; // "branches", "baselanguages" etc. live alongside depot ids here too
        };
        match steam_content::public_manifest_gid(&info, depot_id) {
            Some(gid) => println!("   - depot {depot_id}: public manifest gid {gid}"),
            None => println!("   - depot {depot_id}: (geen public manifest)"),
        }
    }

    Some(info)
}

/// Offer to actually install one of the app's depots to disk - the first
/// end-to-end exercise of the full phase4+5 pipeline (CDN discovery, depot
/// key, manifest, chunk download, file assembly) from this CLI, against
/// the real network. Always does a fresh/resume install (no diff against
/// an older manifest yet) - that path is already covered by
/// `steam-install`'s own unit tests; wiring up a real previous-manifest
/// diff from the CLI is left for later.
async fn maybe_install_depot(
    session: &mut LoggedOnSession,
    app_id: u32,
    app_info: &steam_content::AppInfo,
) -> Option<std::path::PathBuf> {
    let answer = prompt("\nEen depot downloaden en installeren? (j/N): ").unwrap_or_default();
    if !answer.eq_ignore_ascii_case("j") {
        return None;
    }

    let depot_id: u32 = match prompt("Depot-ID: ").ok().and_then(|s| s.parse().ok()) {
        Some(id) => id,
        None => {
            println!("  ongeldige depot-ID.");
            return None;
        }
    };
    let install_dir = prompt("Installatiemap: ").unwrap_or_default();
    if install_dir.is_empty() {
        println!("  geen map opgegeven, installatie overgeslagen.");
        return None;
    }
    let install_dir = std::path::PathBuf::from(install_dir);

    match install_depot_from_cdn(session, app_id, depot_id, app_info, &install_dir).await {
        Ok(()) => Some(install_dir),
        Err(e) => {
            println!("  installatie mislukt: {e:#}");
            None
        }
    }
}

async fn install_depot_from_cdn(
    session: &mut LoggedOnSession,
    app_id: u32,
    depot_id: u32,
    app_info: &steam_content::AppInfo,
    install_dir: &Path,
) -> Result<()> {
    let manifest_id = steam_content::public_manifest_gid(app_info, depot_id)
        .ok_or_else(|| anyhow!("depot {depot_id} heeft geen public manifest"))?;

    println!("  depot-sleutel ophalen...");
    let depot_key = steam_content::get_depot_decryption_key(session, app_id, depot_id)
        .await
        .context("depot-sleutel ophalen is mislukt")?;

    println!("  CDN-servers opzoeken...");
    let servers = cdn_directory::get_servers_for_steam_pipe(session, 0, None)
        .await
        .context("CDN-serverlijst ophalen is mislukt")?;
    let server = cdn_directory::pick_server(&servers)
        .ok_or_else(|| anyhow!("geen CDN-server beschikbaar"))?
        .clone();

    println!("  manifest-requestcode opvragen...");
    let request_code = cdn_directory::get_manifest_request_code(
        session, app_id, depot_id, manifest_id, "public",
    )
    .await
    .context("manifest-requestcode opvragen is mislukt")?;

    let cdn_auth_token = match cdn_directory::get_cdn_auth_token(
        session,
        app_id,
        depot_id,
        server.host.as_deref().unwrap_or_default(),
    )
    .await
    {
        Ok(resp) => resp.token,
        Err(e) => {
            println!("  (geen CDN auth-token gekregen, ga verder zonder: {e})");
            None
        }
    };

    let content = steam_content::ContentClient::new();
    println!("  manifest downloaden (depot {depot_id}, manifest {manifest_id})...");
    let manifest = content
        .download_manifest(&server, depot_id, manifest_id, Some(request_code), Some(&depot_key))
        .await
        .context("manifest downloaden is mislukt")?;
    println!(
        "  {} bestand(en) in de manifest, downloaden...",
        manifest.payload.mappings.len()
    );

    let state_path = install_dir.join(".rustysteam-state.json");
    let mut state = InstallState::load(&state_path).unwrap_or_default();

    let source = CdnChunkSource {
        content: &content,
        server: &server,
        depot_key: &depot_key,
        cdn_auth_token: cdn_auth_token.as_deref(),
    };

    let stats = steam_install::install_depot(
        &source,
        InstallRequest {
            depot_id,
            app_id,
            manifest: &manifest,
            old_manifest: None,
            install_dir,
        },
        &mut state,
        |filename| println!("   - {filename}"),
    )
    .await
    .map_err(|e| anyhow!("{e}"))?;

    state
        .save(&state_path)
        .context("installatiestatus opslaan is mislukt")?;

    println!(
        "  klaar: {} geschreven, {} ongewijzigd, {} map(pen), {} symlink(s), {} byte(s) gedownload, {} byte(s) hergebruikt",
        stats.files_written,
        stats.files_unchanged,
        stats.directories_created,
        stats.symlinks_created,
        stats.bytes_downloaded,
        stats.bytes_reused
    );
    for warning in &stats.warnings {
        println!("  waarschuwing: {warning}");
    }

    write_acf_manifest(session, app_id, app_info, install_dir, depot_id, manifest_id, &manifest);

    Ok(())
}

/// Best-effort write of a real, Valve-compatible `appmanifest_<app_id>.acf`
/// next to `install_dir` (see `steam_install::acf` module docs for exactly
/// where and why there) - so an ACF-aware tool, including the real Steam
/// client if pointed at the right folder, can recognize this install. A
/// failure here is only ever printed, never propagated: the depot is
/// already fully installed and usable at this point regardless of whether
/// this convenience file could be written.
fn write_acf_manifest(
    session: &LoggedOnSession,
    app_id: u32,
    app_info: &steam_content::AppInfo,
    install_dir: &Path,
    depot_id: u32,
    manifest_id: u64,
    manifest: &steam_content::DepotManifest,
) {
    let name = app_info.vdf.path("common.name").and_then(steam_vdf::Vdf::as_str);
    // Not parsed anywhere else in this project yet (see AppManifestInfo's
    // own doc comment) - best-effort straight from the raw PICS tree.
    let build_id = app_info
        .vdf
        .path("depots.branches.public.buildid")
        .and_then(steam_vdf::Vdf::as_str)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let last_updated = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let depots = [AcfDepot {
        depot_id,
        manifest_id,
        size_bytes: manifest.metadata.cb_disk_original.unwrap_or(0),
    }];
    let info = AppManifestInfo {
        app_id,
        name,
        install_dir,
        build_id,
        last_updated,
        last_owner: Some(session.steam_id),
        depots: &depots,
    };

    match steam_install::acf::write_app_manifest(&info) {
        Ok(path) => println!("  appmanifest geschreven: {}", path.display()),
        Err(e) => println!("  appmanifest schrijven is mislukt (installatie blijft geldig): {e}"),
    }
}

/// Offer to launch the app - phase 6. Parses `config.launch`, picks the
/// default Windows/x64 entry (`steam-launch`'s own selection logic - see
/// that crate's docs for how it chooses among alternates/architectures),
/// and spawns it. `installed_dir_hint` is the directory `maybe_install_depot`
/// just installed to in this same run, if any, offered as the default so
/// the common "install then launch in one go" flow doesn't ask twice; the
/// user can still type a different directory (e.g. launching something
/// installed in an earlier run of this CLI).
///
/// This genuinely spawns a process - on a machine that actually has the
/// game installed at that path, running `steam-cli` with this answered
/// "j" will start the real game. On a dev machine without the game (or on
/// this project's own Linux dev sandbox, where a Windows .exe can't run at
/// all), the spawn will simply fail and print why - that's expected, not
/// a bug in this step.
fn maybe_launch_app(app_id: u32, app_info: &steam_content::AppInfo, installed_dir_hint: Option<&Path>) {
    let answer = prompt("\nDe app launchen? (j/N): ").unwrap_or_default();
    if !answer.eq_ignore_ascii_case("j") {
        return;
    }

    let default_label = installed_dir_hint
        .map(|p| format!(" [{}]", p.display()))
        .unwrap_or_default();
    let typed = prompt(&format!("Installatiemap{default_label}: ")).unwrap_or_default();
    let install_dir = if typed.is_empty() {
        match installed_dir_hint {
            Some(dir) => dir.to_path_buf(),
            None => {
                println!("  geen map opgegeven, launch overgeslagen.");
                return;
            }
        }
    } else {
        std::path::PathBuf::from(typed)
    };

    let plan = match steam_launch::plan_launch(
        app_info,
        &install_dir,
        app_id,
        &steam_launch::Target::WINDOWS_X64,
        true,
    ) {
        Ok(plan) => plan,
        Err(e) => {
            println!("  launch-plan maken is mislukt: {e}");
            return;
        }
    };

    for warning in &plan.warnings {
        println!("  waarschuwing: {warning}");
    }
    println!(
        "  entry {}: {}{}",
        plan.entry.index,
        plan.command.executable_path.display(),
        plan
            .entry
            .description
            .as_deref()
            .map(|d| format!(" ({d})"))
            .unwrap_or_default()
    );
    println!("  werkmap: {}", plan.command.working_dir.display());

    let mut command = plan.command.command;
    match command.spawn() {
        Ok(child) => println!("  gestart (pid {}).", child.id()),
        Err(e) => println!("  starten is mislukt: {e}"),
    }
}
