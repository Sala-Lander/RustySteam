//! Store details for a game: developer, genre and a short description,
//! from Steam's public store API (`store.steampowered.com/api/appdetails`),
//! cached on disk so each game is fetched only once.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::model::AppId;

/// The extra game info shown on the library and properties screens.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GameDetails {
    pub developer: String,
    pub genre: String,
    pub description: String,
}

impl GameDetails {
    pub fn is_empty(&self) -> bool {
        self.developer.is_empty() && self.genre.is_empty() && self.description.is_empty()
    }
}

fn cache_file(cache_dir: &Path, app_id: AppId) -> std::path::PathBuf {
    cache_dir.join(format!("{}.json", app_id.0))
}

/// Details from the local cache, if this game was fetched before.
pub fn cached(cache_dir: &Path, app_id: AppId) -> Option<GameDetails> {
    let bytes = std::fs::read(cache_file(cache_dir, app_id)).ok()?;
    let details: GameDetails = serde_json::from_slice(&bytes).ok()?;
    if details.is_empty() {
        None
    } else {
        Some(details)
    }
}

/// Fetch the details from the store API (or the cache) and save them to the
/// cache. Returns `None` when Steam does not answer or has no data.
pub async fn fetch(http: &reqwest::Client, cache_dir: &Path, app_id: AppId) -> Option<GameDetails> {
    if let Some(hit) = cached(cache_dir, app_id) {
        return Some(hit);
    }
    let url = format!("https://store.steampowered.com/api/appdetails?appids={}&l=english", app_id.0);
    let response = http.get(&url).timeout(Duration::from_secs(15)).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let bytes = response.bytes().await.ok()?;
    let details = parse_details(app_id, &bytes)?;
    if std::fs::create_dir_all(cache_dir).is_ok() {
        if let Ok(json) = serde_json::to_vec(&details) {
            let _ = std::fs::write(cache_file(cache_dir, app_id), json);
        }
    }
    Some(details)
}

/// Pull developer, genre and short description out of the store API reply.
pub fn parse_details(app_id: AppId, bytes: &[u8]) -> Option<GameDetails> {
    let root: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let entry = root.get(app_id.0.to_string())?;
    if entry.get("success").and_then(serde_json::Value::as_bool) != Some(true) {
        return None;
    }
    let data = entry.get("data")?;

    let developers: Vec<&str> = data
        .get("developers")
        .and_then(serde_json::Value::as_array)
        .map(|list| list.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    let genres: Vec<&str> = data
        .get("genres")
        .and_then(serde_json::Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|genre| genre.get("description").and_then(serde_json::Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    let description = data
        .get("short_description")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    let details = GameDetails {
        developer: developers.join(", "),
        genre: genres.join(", "),
        description,
    };
    if details.is_empty() {
        None
    } else {
        Some(details)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_store_details() {
        let body = br#"{
            "440": {
                "success": true,
                "data": {
                    "developers": ["Valve"],
                    "genres": [{"description": "Action"}, {"description": "Free to Play"}],
                    "short_description": "A team shooter."
                }
            }
        }"#;
        let details = parse_details(AppId(440), body).expect("details should parse");
        assert_eq!(details.developer, "Valve");
        assert_eq!(details.genre, "Action, Free to Play");
        assert_eq!(details.description, "A team shooter.");
    }

    #[test]
    fn returns_none_when_store_has_no_data() {
        let body = br#"{"999": {"success": false}}"#;
        assert!(parse_details(AppId(999), body).is_none());
    }
}
