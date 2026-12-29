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
use steam_session::{LogOnError, LogOnParams, LoggedOnSession};

#[tokio::main]
async fn main() -> Result<()> {
    println!("=== RustySteam CLI - handmatige smoke test (login, licenses, PICS) ===\n");

    let session_path = steam_auth::default_session_path();
    let stored = match session_path.as_deref() {
        Some(path) => match steam_auth::load_session(path) {
            Ok(login) => login,
            Err(e) => {
                eprintln!("  opgeslagen login lezen is mislukt (negeren): {e}");
                None
            }
        },
        None => None,
    };

    let reuse_stored = match &stored {
        Some(login) => {
            let place = session_path
                .as_deref()
                .map(|p| format!(" ({})", p.display()))
                .unwrap_or_default();
            println!("Opgeslagen login gevonden voor '{}'{place}.", login.account_name);
            confirm("Doorgaan met de opgeslagen login (geen wachtwoord nodig)?", true)
        }
        None => false,
    };

    let mut credentials: Option<(String, String)> = None;
    if !reuse_stored {
        let username = prompt("Steam-accountnaam (niet je e-mailadres): ")?;
        let password = rpassword::prompt_password("Steam-wachtwoord (niet zichtbaar): ")
            .context("wachtwoord lezen mislukt")?;

        println!("  wachtwoord ontvangen: {} tekens.", password.chars().count());
        credentials = Some((username, password));
    }
    let app_id = prompt_app_id()?;

    println!("\n[1/5] CM-server opzoeken en verbinden...");
    let mut connection = connect_to_cm().await?;
    println!("  verbonden (universe = {})", connection.universe);

    let relogin: Relogin;

    let (mut session, mut licenses) = if reuse_stored {
        let login = match stored.as_ref() {
            Some(login) => login,
            None => return Err(anyhow!("interne fout: opgeslagen login ontbreekt")),
        };
        println!("\n[2/5] Inloggen met het opgeslagen token (geen wachtwoord nodig)...");
        let info = Relogin {
            account_name: login.account_name.clone(),
            refresh_token: login.refresh_token.clone(),
            steam_id: login.steam_id,
        };
        let mut attempt = log_on_with_token(connection, &info).await;

        if let Err(e) = &attempt {
            if !matches!(e, LogOnError::Rejected(_)) {
                println!(
                    "  verbinding viel weg tijdens het inloggen ({e}); nieuwe verbinding proberen..."
                );
                match connect_to_cm().await {
                    Ok(fresh_connection) => {
                        attempt = log_on_with_token(fresh_connection, &info).await;
                    }
                    Err(connect_error) => {
                        eprintln!("  nieuwe verbinding maken is mislukt: {connect_error:#}");
                    }
                }
            }
        }
        match attempt {
            Ok((session, licenses)) => {
                println!(
                    "  ingelogd als '{}'. SteamID = {}",
                    login.account_name, session.steam_id
                );
                println!("\n[3/5] CMsgClientLogon versturen... (overgeslagen: token werkte direct)");
                relogin = info;
                (session, licenses)
            }
            Err(e) => {

                let token_rejected = matches!(
                    &e,
                    LogOnError::Rejected(code)
                        if matches!(*code, 5 | 8 | 12 | 15 | 18 | 26 | 27)
                );
                if token_rejected {
                    if let Some(path) = session_path.as_deref() {
                        let _ = steam_auth::remove_session(path);
                    }
                    return Err(anyhow::Error::new(e).context(
                        "Steam accepteert de opgeslagen login niet meer; de opgeslagen login is verwijderd - start opnieuw en log in met je wachtwoord",
                    ));
                }
                return Err(anyhow::Error::new(e).context(
                    "inloggen met de opgeslagen login is mislukt (Steam heeft niet geweigerd); de opgeslagen login blijft bewaard - start opnieuw en probeer het nog eens",
                ));
            }
        }
    } else {
        let (username, password) = match credentials {
            Some(pair) => pair,
            None => return Err(anyhow!("interne fout: geen wachtwoord gevraagd")),
        };

        let saved_guard_data = stored
            .as_ref()
            .filter(|login| login.account_name.eq_ignore_ascii_case(&username))
            .and_then(|login| login.guard_data.clone());

        println!("\n[2/5] Inloggen met accountnaam/wachtwoord...");
        let auth_session = match steam_auth::begin_auth_session_via_credentials(
            &mut connection,
            &username,
            &password,
            "RustySteam CLI",
            saved_guard_data,
        )
        .await
        {
            Ok(session) => session,
            Err(e) => {
                report_invalid_password_hint(&e, &username);
                return Err(anyhow::Error::new(e)
                    .context("BeginAuthSessionViaCredentials is mislukt"));
            }
        };

        let tokens = if auth_session.needs_no_guard() {
            steam_auth::poll_until_tokens(&mut connection, &auth_session, 30)
                .await
                .context("inloggen zonder Steam Guard is mislukt")?
        } else {
            resolve_steam_guard(&mut connection, &auth_session).await?
        };
        let account_name = tokens.account_name.clone().unwrap_or_else(|| username.clone());
        println!("  ingelogd als '{account_name}'.");

        println!("\n[3/5] CMsgClientLogon versturen...");
        let (session, licenses) = LoggedOnSession::log_on(
            connection,
            LogOnParams {
                account_name: &account_name,
                refresh_token: &tokens.refresh_token,
                steam_id: auth_session.steamid,
                cell_id: 0,
                machine_name: "RustySteam CLI",
            },
        )
        .await
        .context("CMsgClientLogon is mislukt")?;
        println!("  ingelogd. SteamID = {}", session.steam_id);

        if let Some(path) = session_path.as_deref() {
            let login = steam_auth::StoredLogin {
                account_name: account_name.clone(),
                steam_id: auth_session.steamid,
                refresh_token: tokens.refresh_token.clone(),
                guard_data: tokens.new_guard_data.clone(),
                saved_at: unix_now(),
            };
            match steam_auth::save_session(path, &login) {
                Ok(()) => println!(
                    "  login opgeslagen in {} - de volgende keer is geen wachtwoord nodig.",
                    path.display()
                ),
                Err(e) => println!("  login opslaan is mislukt (inloggen werkt verder wel): {e}"),
            }
        }
        relogin = Relogin {
            account_name: account_name.clone(),
            refresh_token: tokens.refresh_token.clone(),
            steam_id: auth_session.steamid,
        };
        (session, licenses)
    };

    println!("\n[4/5] Owned packages/licenties...");
    if licenses.is_empty() {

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
        let installed_dir = maybe_install_depot(&mut session, app_id, &app_info, &relogin).await;
        maybe_launch_app(app_id, &app_info, installed_dir.as_deref());
    }

    println!("\nKlaar.");
    Ok(())
}

struct Relogin {
    account_name: String,
    refresh_token: String,
    steam_id: u64,
}

async fn log_on_with_token(
    connection: CmConnection,
    relogin: &Relogin,
) -> Result<(LoggedOnSession, Vec<steam_protos::c_msg_client_license_list::License>), LogOnError> {
    LoggedOnSession::log_on(
        connection,
        LogOnParams {
            account_name: &relogin.account_name,
            refresh_token: &relogin.refresh_token,
            steam_id: relogin.steam_id,
            cell_id: 0,
            machine_name: "RustySteam CLI",
        },
    )
    .await
}

async fn reconnect(relogin: &Relogin) -> Result<LoggedOnSession> {
    let connection = connect_to_cm().await?;
    let (session, _licenses) = log_on_with_token(connection, relogin)
        .await
        .context("opnieuw inloggen met het token is mislukt")?;
    Ok(session)
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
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

fn confirm(question: &str, default_yes: bool) -> bool {
    let choices = if default_yes { "(J/n)" } else { "(j/N)" };
    let answer = prompt(&format!("\n{question} {choices}: ")).unwrap_or_default();
    if answer.is_empty() {
        return default_yes;
    }
    matches!(answer.to_lowercase().as_str(), "j" | "ja" | "y" | "yes")
}

fn report_invalid_password_hint(error: &steam_auth::AuthError, username: &str) {
    let is_invalid_password = matches!(
        error,
        steam_auth::AuthError::ServiceMethod(steam_cm::ServiceMethodError::Failed {
            eresult: 5,
            ..
        })
    );
    if !is_invalid_password {
        return;
    }

    eprintln!("\n  Steam zei: EResult 5 (InvalidPassword) = accountnaam of wachtwoord onjuist.");
    if username.contains('@') {
        eprintln!(
            "  Je vulde een e-mailadres in bij de accountnaam. Steam verwacht de accountnaam waarmee je inlogt, niet je e-mailadres."
        );
    } else {
        eprintln!(
            "  Controleer de accountnaam (niet je e-mailadres) en typ of plak het wachtwoord opnieuw. Let ook op Caps Lock."
        );
    }
}

fn prompt_app_id() -> Result<u32> {

    const DEFAULT_APP_ID: u32 = 1289310;
    let raw = prompt(&format!("App-ID voor PICS-info [{DEFAULT_APP_ID}]: "))?;
    if raw.is_empty() {
        return Ok(DEFAULT_APP_ID);
    }
    raw.parse()
        .with_context(|| format!("'{raw}' is geen geldige App-ID"))
}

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

async fn print_app_info(session: &mut LoggedOnSession, app_id: u32) -> Option<steam_content::AppInfo> {
    let http = steam_cm::network::shared_http_builder()
        .unwrap_or_else(|_| reqwest::Client::builder())
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());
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
            continue;
        };
        let depot_name = info
            .vdf
            .path(&format!("depots.{depot_id}.name"))
            .and_then(|v| v.as_str())
            .map(|name| format!(" ({name})"))
            .unwrap_or_default();
        match steam_content::public_manifest_gid(&info, depot_id) {
            Some(gid) => println!("   - depot {depot_id}{depot_name}: public manifest gid {gid}"),
            None => println!("   - depot {depot_id}{depot_name}: (geen public manifest)"),
        }
    }

    Some(info)
}

async fn maybe_install_depot(
    session: &mut LoggedOnSession,
    app_id: u32,
    app_info: &steam_content::AppInfo,
    relogin: &Relogin,
) -> Option<std::path::PathBuf> {
    if !confirm("Een depot downloaden en installeren?", false) {
        return None;
    }

    let raw = prompt("Depot-ID('s), gescheiden door komma's (bv. 1289311,1289315): ")
        .unwrap_or_default();
    let mut depot_ids: Vec<u32> = Vec::new();
    for part in raw.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
        if part.is_empty() {
            continue;
        }
        match part.parse::<u32>() {
            Ok(id) => {
                if !depot_ids.contains(&id) {
                    depot_ids.push(id);
                }
            }
            Err(_) => {
                println!("  '{part}' is geen geldige depot-ID; installatie overgeslagen.");
                return None;
            }
        }
    }
    if depot_ids.is_empty() {
        println!("  geen depot-ID opgegeven, installatie overgeslagen.");
        return None;
    }
    let install_dir = prompt("Installatiemap: ").unwrap_or_default();
    if install_dir.is_empty() {
        println!("  geen map opgegeven, installatie overgeslagen.");
        return None;
    }
    let install_dir = std::path::PathBuf::from(install_dir);

    let mut installed_dir = None;
    let mut acf_depots: Vec<AcfDepot> = Vec::new();
    for depot_id in depot_ids {
        println!("\n  === depot {depot_id} ===");

        println!("  opnieuw verbinden met Steam voor de installatie...");
        match reconnect(relogin).await {
            Ok(fresh_session) => *session = fresh_session,
            Err(e) => println!(
                "  waarschuwing: opnieuw verbinden is mislukt ({e:#}); probeer de bestaande verbinding"
            ),
        }

        match install_depot_from_cdn(session, app_id, depot_id, app_info, &install_dir).await {
            Ok(depot) => {
                installed_dir = Some(install_dir.clone());
                acf_depots.push(depot);
            }
            Err(e) => println!("  installatie van depot {depot_id} mislukt: {e:#}"),
        }
    }
    if installed_dir.is_some() && !acf_depots.is_empty() {

        write_acf_manifest(session, app_id, app_info, &install_dir, &acf_depots);
    }
    installed_dir
}

async fn install_depot_from_cdn(
    session: &mut LoggedOnSession,
    app_id: u32,
    depot_id: u32,
    app_info: &steam_content::AppInfo,
    install_dir: &Path,
) -> Result<AcfDepot> {
    let manifest_id = steam_content::public_manifest_gid(app_info, depot_id)
        .ok_or_else(|| anyhow!("depot {depot_id} heeft geen public manifest"))?;

    println!("  depot-sleutel ophalen...");
    let depot_key = match steam_content::get_depot_decryption_key(session, app_id, depot_id).await {
        Ok(key) => key,

        Err(steam_content::DepotKeyError::Rejected(15)) => {
            return Err(anyhow!(
                "depot-sleutel ophalen is mislukt: Steam weigert de sleutel voor depot {depot_id} (EResult 15 = AccessDenied). Je account heeft waarschijnlijk geen licentie voor app {app_id}. Voeg het spel eerst (gratis) toe aan je bibliotheek op store.steampowered.com met hetzelfde account en probeer het opnieuw."
            ));
        }
        Err(e) => return Err(anyhow::Error::new(e).context("depot-sleutel ophalen is mislukt")),
    };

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

    Ok(AcfDepot {
        depot_id,
        manifest_id,
        size_bytes: manifest.metadata.cb_disk_original.unwrap_or(0),
    })
}

fn write_acf_manifest(
    session: &LoggedOnSession,
    app_id: u32,
    app_info: &steam_content::AppInfo,
    install_dir: &Path,
    depots: &[AcfDepot],
) {
    let name = app_info.vdf.path("common.name").and_then(steam_vdf::Vdf::as_str);

    let build_id = app_info
        .vdf
        .path("depots.branches.public.buildid")
        .and_then(steam_vdf::Vdf::as_str)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let last_updated = unix_now();

    let info = AppManifestInfo {
        app_id,
        name,
        install_dir,
        build_id,
        last_updated,
        last_owner: Some(session.steam_id),
        depots,
    };

    match steam_install::acf::write_app_manifest(&info) {
        Ok(path) => println!("  appmanifest geschreven: {}", path.display()),
        Err(e) => println!("  appmanifest schrijven is mislukt (installatie blijft geldig): {e}"),
    }
}

fn maybe_launch_app(app_id: u32, app_info: &steam_content::AppInfo, installed_dir_hint: Option<&Path>) {
    if !confirm("De app launchen?", false) {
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
        plan.entry
            .description
            .as_deref()
            .map(|d| format!(" ({d})"))
            .unwrap_or_default()
    );
    println!("  werkmap: {}", plan.command.working_dir.display());

    if !plan.command.executable_path.exists() {
        println!(
            "  let op: het spelbestand {} bestaat niet in deze map. Is de juiste depot geinstalleerd? Voor Helltaker bevat alleen depot 1289311 (Windows 64-bit) Helltaker.exe; 1289315 bevat alleen lokale taalbestanden.",
            plan.command.executable_path.display()
        );
    }

    let mut command = plan.command.command;
    match command.spawn() {
        Ok(child) => println!("  gestart (pid {}).", child.id()),
        Err(e) => println!("  starten is mislukt: {e}"),
    }
}
