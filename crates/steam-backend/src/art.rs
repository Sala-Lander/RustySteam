//! Game artwork from Steam's public image CDNs, stored in a local cache so
//! the UI can show it.
//!
//! Newer apps only have art on the `shared.akamai.steamstatic.com` host with
//! the `store_item_assets` path, while older apps use the Cloudflare host.
//! Try both hosts and several file names, and use the store API's
//! `header_image` / `background` as a last fallback, so a missing file on one
//! host never leaves a game without art.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::model::AppId;

/// Base URLs that serve Steam game art, in the order we try them.
const HOSTS: [&str; 2] = [
    "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps",
    "https://cdn.cloudflare.steamstatic.com/steam/apps",
];
/// Portrait cover files, then wide fallbacks (the UI crops them).
const COVER_FILES: [&str; 5] = [
    "library_600x900.jpg",
    "library_600x900_2x.jpg",
    "library_capsule.jpg",
    "header.jpg",
    "capsule_616x353.jpg",
];
/// Wide hero files, then wide fallbacks.
const HERO_FILES: [&str; 4] = [
    "library_hero.jpg",
    "library_hero_2x.jpg",
    "header.jpg",
    "capsule_616x353.jpg",
];

/// One HTTP client for all art downloads. Steam's image hosts expect a
/// browser-like User-Agent; some of them refuse requests without one.
pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) RustySteam/0.1")
        .timeout(Duration::from_secs(30))
        .connect_timeout(Duration::from_secs(8))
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

/// A small sanity check so an HTML error page is never saved as art.
fn looks_like_image(bytes: &[u8]) -> bool {
    if bytes.len() < 12 {
        return false;
    }
    let jpeg = bytes[0] == 0xff && bytes[1] == 0xd8 && bytes[2] == 0xff;
    let png = bytes[0] == 0x89 && bytes[1] == 0x50 && bytes[2] == 0x4e && bytes[3] == 0x47;
    let webp = &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP";
    let gif = &bytes[0..4] == b"GIF8";
    jpeg || png || webp || gif
}

fn read_existing(path: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    if looks_like_image(&bytes) {
        Some(bytes)
    } else {
        None
    }
}

pub(crate) async fn fetch(http: &reqwest::Client, url: &str) -> Option<Vec<u8>> {
    let response = http.get(url).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let bytes = response.bytes().await.ok()?;
    if looks_like_image(&bytes) {
        Some(bytes.to_vec())
    } else {
        None
    }
}

/// Try every host and file name for one kind of art.
async fn fetch_candidates(http: &reqwest::Client, app_id: AppId, files: &[&str]) -> Option<Vec<u8>> {
    for host in HOSTS {
        for file in files {
            let url = format!("{host}/{}/{file}", app_id.0);
            if let Some(bytes) = fetch(http, &url).await {
                return Some(bytes);
            }
        }
    }
    None
}

/// Pull the `header_image` and a wide background URL out of a store API
/// reply. Used as a last fallback when every CDN file name failed.
fn parse_store_assets(app_id: AppId, bytes: &[u8]) -> (Option<String>, Option<String>) {
    let Ok(root) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return (None, None);
    };
    let Some(data) = root
        .get(app_id.0.to_string())
        .and_then(|entry| entry.get("data"))
    else {
        return (None, None);
    };
    let text = |key: &str| {
        data.get(key)
            .and_then(serde_json::Value::as_str)
            .filter(|value| value.starts_with("https://"))
            .map(str::to_string)
    };
    let header = text("header_image").or_else(|| text("capsule_image"));
    let wide = text("background_raw")
        .or_else(|| text("background"))
        .or_else(|| header.clone());
    (header, wide)
}

async fn store_assets(http: &reqwest::Client, app_id: AppId) -> (Option<String>, Option<String>) {
    let url = format!("https://store.steampowered.com/api/appdetails?appids={}&l=english", app_id.0);
    let Ok(response) = http.get(&url).timeout(Duration::from_secs(15)).send().await else {
        return (None, None);
    };
    if !response.status().is_success() {
        return (None, None);
    }
    let Ok(bytes) = response.bytes().await else {
        return (None, None);
    };
    parse_store_assets(app_id, &bytes)
}

/// Download the cover and hero for one app into the cache folder. A missing
/// file is fetched again; existing valid files are reused. The hero falls
/// back to the cover, and the cover falls back to the store API's header.
pub async fn fetch_art(http: &reqwest::Client, cache_dir: &Path, app_id: AppId) -> Option<(String, String)> {
    let (cover_path, hero_path) = paths_for(cache_dir, app_id);
    let mut cover = read_existing(&cover_path);
    let mut hero = read_existing(&hero_path);
    if cover.is_some() && hero.is_some() {
        return Some((cover_path.to_string_lossy().into_owned(), hero_path.to_string_lossy().into_owned()));
    }

    if std::fs::create_dir_all(cache_dir).is_err() {
        return None;
    }

    if cover.is_none() {
        cover = fetch_candidates(http, app_id, &COVER_FILES).await;
    }
    if hero.is_none() {
        hero = fetch_candidates(http, app_id, &HERO_FILES).await;
    }

    if cover.is_none() || hero.is_none() {
        let (store_cover, store_hero) = store_assets(http, app_id).await;
        if cover.is_none() {
            if let Some(url) = store_cover.as_deref() {
                cover = fetch(http, url).await;
            }
        }
        if hero.is_none() {
            if let Some(url) = store_hero.as_deref().or(store_cover.as_deref()) {
                hero = fetch(http, url).await;
            }
        }
    }

    // When only one of the two was found, use it for both so the game still
    // gets artwork.
    if cover.is_none() && hero.is_none() {
        return None;
    }
    let cover = cover.or_else(|| hero.clone())?;
    let hero = hero.unwrap_or_else(|| cover.clone());
    if !cover_path.is_file() {
        std::fs::write(&cover_path, &cover).ok()?;
    }
    if !hero_path.is_file() {
        std::fs::write(&hero_path, &hero).ok()?;
    }
    Some((cover_path.to_string_lossy().into_owned(), hero_path.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_store_header_and_background() {
        let body = br#"{
            "2242700": {
                "success": true,
                "data": {
                    "header_image": "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/2242700/header.jpg",
                    "background_raw": "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/2242700/page_bg_raw.jpg"
                }
            }
        }"#;
        let (header, wide) = parse_store_assets(AppId(2242700), body);
        assert!(header.as_deref().unwrap_or("").ends_with("/header.jpg"));
        assert!(wide.as_deref().unwrap_or("").ends_with("/page_bg_raw.jpg"));
    }

    #[test]
    fn rejects_non_image_bytes() {
        assert!(!looks_like_image(b"<html>not found</html>"));
        assert!(looks_like_image(&[0xff, 0xd8, 0xff, 0xe0, 0, 0, 0, 0, 0, 0, 0, 0]));
    }
}
