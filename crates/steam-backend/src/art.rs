//! Game artwork from Steam's public image CDN, stored in a local cache so
//! the UI can show it. Falls back to the wide `header.jpg` when the tall
//! cover or the wide hero is missing.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::model::AppId;

const CDN: &str = "https://cdn.cloudflare.steamstatic.com/steam/apps";
const COVER_FILE: &str = "library_600x900.jpg";
const HERO_FILE: &str = "library_hero.jpg";
const FALLBACK_FILE: &str = "header.jpg";

/// One HTTP client for all art downloads.
pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

/// Paths of the two cached files for one app.
pub fn paths_for(cache_dir: &Path, app_id: AppId) -> (PathBuf, PathBuf) {
    (
        cache_dir.join(format!("{}-cover.jpg", app_id.0)),
        cache_dir.join(format!("{}-hero.jpg", app_id.0)),
    )
}

/// The cached art paths, when both files already exist.
pub fn cached(cache_dir: &Path, app_id: AppId) -> Option<(String, String)> {
    let (cover, hero) = paths_for(cache_dir, app_id);
    if cover.is_file() && hero.is_file() {
        Some((cover.to_string_lossy().into_owned(), hero.to_string_lossy().into_owned()))
    } else {
        None
    }
}

async fn fetch(http: &reqwest::Client, url: &str) -> Option<Vec<u8>> {
    let response = http.get(url).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let bytes = response.bytes().await.ok()?;
    if bytes.is_empty() {
        None
    } else {
        Some(bytes.to_vec())
    }
}

/// Download the cover and hero for one app into the cache folder. The
/// cover falls back to `header.jpg`; the hero falls back to the cover.
pub async fn fetch_art(http: &reqwest::Client, cache_dir: &Path, app_id: AppId) -> Option<(String, String)> {
    if let Some(hit) = cached(cache_dir, app_id) {
        return Some(hit);
    }
    std::fs::create_dir_all(cache_dir).ok()?;
    let base = format!("{CDN}/{}/", app_id.0);
    let fallback = fetch(http, &format!("{base}{FALLBACK_FILE}")).await;
    let cover = match fetch(http, &format!("{base}{COVER_FILE}")).await {
        Some(bytes) => Some(bytes),
        None => fallback.clone(),
    };
    let hero = match fetch(http, &format!("{base}{HERO_FILE}")).await {
        Some(bytes) => Some(bytes),
        None => fallback,
    };
    let cover = cover?;
    let hero = hero.unwrap_or_else(|| cover.clone());
    let (cover_path, hero_path) = paths_for(cache_dir, app_id);
    std::fs::write(&cover_path, &cover).ok()?;
    std::fs::write(&hero_path, &hero).ok()?;
    Some((cover_path.to_string_lossy().into_owned(), hero_path.to_string_lossy().into_owned()))
}
