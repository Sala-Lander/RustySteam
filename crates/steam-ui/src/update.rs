//! Check for a newer RustySteam release on GitHub.
//!
//! The check reads the latest release of `Sala-Lander/RustySteam`. It compares
//! the version in the tag (`v0.2.0`) with the version of this build. It never
//! installs anything by itself: the update buttons open the installer or the
//! release page in the default browser.

use serde::Deserialize;

pub const REPO: &str = "Sala-Lander/RustySteam";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_PAGE: &str = "https://github.com/Sala-Lander/RustySteam/releases";
pub const ISSUES_PAGE: &str = "https://github.com/Sala-Lander/RustySteam/issues/new";
const LATEST_API: &str = "https://api.github.com/repos/Sala-Lander/RustySteam/releases/latest";

/// A newer release that the user can install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    /// Version of the release, without a leading `v` (for example `0.2.0`).
    pub version: String,
    /// GitHub release page.
    pub release_url: String,
    /// Direct download of the Windows installer, when the release has one.
    pub installer_url: Option<String>,
    /// File name of the installer.
    pub installer_name: Option<String>,
    /// SHA-256 of the installer, when GitHub reports it.
    pub sha256: Option<String>,
    /// Release notes (the body of the release).
    pub notes: String,
}

/// What the app knows about updates.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum State {
    /// No check was run yet.
    #[default]
    Idle,
    Checking,
    /// This build is the newest release.
    UpToDate,
    /// A newer release is available.
    Available(UpdateInfo),
    /// The check did not work (no internet, GitHub error).
    Failed(String),
}

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
}

/// Ask GitHub for the latest release. `Ok(None)` means this build is current.
/// `Ok(Some(info))` means a newer release can be installed.
pub async fn check() -> Result<Option<UpdateInfo>, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .user_agent(format!("RustySteam/{CURRENT_VERSION}"))
        .build()
        .map_err(|error| format!("Could not start the update check: {error}"))?;
    let response = client
        .get(LATEST_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|error| format!("Could not reach GitHub: {error}"))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        // No release was published yet.
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err(format!("GitHub answered with HTTP {}.", response.status().as_u16()));
    }
    let release: Release = response
        .json()
        .await
        .map_err(|error| format!("The answer of GitHub could not be read: {error}"))?;
    let latest = release.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    if latest.is_empty() || !is_newer(&latest, CURRENT_VERSION) {
        return Ok(None);
    }
    // Prefer the Windows installer of this release.
    let installer = release
        .assets
        .iter()
        .find(|asset| asset.name.to_ascii_lowercase().ends_with(".exe"))
        .or_else(|| {
            release
                .assets
                .iter()
                .find(|asset| asset.name.to_ascii_lowercase().ends_with(".msi"))
        });
    let sha256 = installer.and_then(|asset| {
        asset
            .digest
            .as_deref()
            .and_then(|digest| digest.strip_prefix("sha256:"))
            .map(str::to_string)
    });
    Ok(Some(UpdateInfo {
        version: latest,
        release_url: release.html_url,
        installer_url: installer.map(|asset| asset.browser_download_url.clone()),
        installer_name: installer.map(|asset| asset.name.clone()),
        sha256,
        notes: release.body.unwrap_or_default(),
    }))
}

/// `major.minor.patch` of a version text. A suffix after `-` (pre-release) is
/// ignored, and a missing part counts as zero.
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let core = text.trim().trim_start_matches(['v', 'V']);
    let core = core.split(['-', '+']).next().unwrap_or(core);
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// True when `latest` is a newer version than `current`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

/// URL-safe encoding for the title and body of a new GitHub issue.
fn encode_component(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// Link to a new GitHub issue with the version and system already filled in.
pub fn bug_report_url() -> String {
    let title = "Bug: ";
    let body = format!(
        "**What did you do?**\n\n\n**What happened?**\n\n\n**What did you expect?**\n\n\n**Version:** RustySteam {CURRENT_VERSION} on {} {}\n**Log file:** attach `rustysteam.log` from Settings > About > Open logs folder.\n",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    format!("{ISSUES_PAGE}?title={}&body={}", encode_component(title), encode_component(&body))
}

#[cfg(test)]
mod tests {
    use super::{is_newer, parse_version, bug_report_url};

    #[test]
    fn versions_are_compared_by_number() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(is_newer("0.1.1", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
        assert!(!is_newer("not-a-version", "0.1.0"));
        assert_eq!(parse_version("v0.2.0-beta.1"), Some((0, 2, 0)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
    }

    #[test]
    fn bug_report_link_has_the_version() {
        let url = bug_report_url();
        assert!(url.starts_with("https://github.com/Sala-Lander/RustySteam/issues/new?"));
        assert!(url.contains("Bug%3A%20"));
    }
}
