//! Memory + disk cache for Store images (capsules, headers, screenshots).
//!
//! On Windows the disk folder is `%APPDATA%\RustySteam\cache\store`.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use crate::client;

/// Largest image the Store cache accepts (bytes).
const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
/// Soft size limit for the Store image folder on disk (bytes). When it is
/// exceeded, the oldest files are removed first.
const MAX_CACHE_BYTES: u64 = 512 * 1024 * 1024;

/// Where Store images are cached on disk.
pub fn default_cache_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        let appdata = appdata.trim();
        if !appdata.is_empty() {
            return PathBuf::from(appdata).join("RustySteam").join("cache").join("store");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let home = home.trim();
        if !home.is_empty() {
            return PathBuf::from(home).join(".cache").join("RustySteam").join("store");
        }
    }
    std::env::temp_dir().join("RustySteam-store-cache")
}

/// Process-wide Store image cache.
pub fn global() -> &'static ImageCache {
    static CACHE: OnceLock<ImageCache> = OnceLock::new();
    CACHE.get_or_init(|| ImageCache::new(default_cache_dir()))
}

pub struct ImageCache {
    dir: PathBuf,
    memory: Mutex<HashMap<String, PathBuf>>,
}

impl ImageCache {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            memory: Mutex::new(HashMap::new()),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Return the local file for `url`, downloading it once when needed.
    pub async fn fetch(&self, url: &str) -> Result<PathBuf, String> {
        let url = url.trim();
        if !url.starts_with("https://") {
            return Err("Invalid image address.".to_string());
        }
        if let Some(hit) = self.memory.lock().ok().and_then(|map| map.get(url).cloned()) {
            if tokio::fs::metadata(&hit).await.map(|meta| meta.len() > 0).unwrap_or(false) {
                return Ok(hit);
            }
        }
        let target = self.path_for(url);
        if tokio::fs::metadata(&target).await.map(|meta| meta.len() > 0).unwrap_or(false) {
            if let Ok(mut map) = self.memory.lock() {
                map.insert(url.to_string(), target.clone());
            }
            return Ok(target);
        }
        let mut response = client()
            .get(url)
            .send()
            .await
            .map_err(|_| "Could not download the image. Check your internet.".to_string())?;
        if !response.status().is_success() {
            return Err(format!("Image download failed (HTTP {}).", response.status().as_u16()));
        }
        if response.content_length().map(|length| length > MAX_IMAGE_BYTES).unwrap_or(false) {
            return Err("The image is too large to cache.".to_string());
        }
        let mut bytes: Vec<u8> = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "The image download stopped early.".to_string())?
        {
            if bytes.len() as u64 + chunk.len() as u64 > MAX_IMAGE_BYTES {
                return Err("The image is too large to cache.".to_string());
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.is_empty() {
            return Err("Steam sent an empty image.".to_string());
        }
        let Some(ext) = sniff_image(&bytes) else {
            return Err("Steam sent a file that is not an image.".to_string());
        };
        // Save with the extension of the real file type, not of the URL.
        let target = self.dir.join(format!(
            "{:016x}.{ext}",
            {
                let mut hasher = DefaultHasher::new();
                url.hash(&mut hasher);
                hasher.finish()
            }
        ));
        tokio::fs::create_dir_all(&self.dir)
            .await
            .map_err(|_| "Could not open the Store cache folder.".to_string())?;
        let part = target.with_extension("part");
        tokio::fs::write(&part, &bytes)
            .await
            .map_err(|_| "Could not write the image to the Store cache.".to_string())?;
        // Windows will not replace an existing file with rename.
        let _ = tokio::fs::remove_file(&target).await;
        tokio::fs::rename(&part, &target)
            .await
            .map_err(|_| "Could not save the image in the Store cache.".to_string())?;
        if let Ok(mut map) = self.memory.lock() {
            map.insert(url.to_string(), target.clone());
        }
        prune_disk_cache(&self.dir, &target, MAX_CACHE_BYTES).await;
        Ok(target)
    }

    fn path_for(&self, url: &str) -> PathBuf {
        let mut hasher = DefaultHasher::new();
        url.hash(&mut hasher);
        let hash = format!("{:016x}", hasher.finish());
        let ext = image_extension(url);
        self.dir.join(format!("{hash}.{ext}"))
    }
}

/// Remove the oldest cached images when the folder grows past `max_bytes`.
/// The image that was just saved and unfinished `.part` files are kept.
async fn prune_disk_cache(dir: &Path, keep: &Path, max_bytes: u64) {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
    let mut total = 0u64;
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|ext| ext.to_str()) == Some("part") {
            continue;
        }
        let Ok(meta) = entry.metadata().await else {
            continue;
        };
        let len = meta.len();
        total += len;
        if path != keep {
            files.push((path, len, meta.modified().unwrap_or(std::time::UNIX_EPOCH)));
        }
    }
    if total <= max_bytes {
        return;
    }
    files.sort_by_key(|(_, _, modified)| *modified);
    for (path, len, _) in files {
        if total <= max_bytes {
            break;
        }
        if tokio::fs::remove_file(&path).await.is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

/// Detect the real image type from the file header. Steam sometimes serves a
/// PNG or WebP from a URL that ends in `.jpg`, and iced picks the decoder by
/// the file extension. Returns `None` for anything that is not an image (an
/// HTML error page, for example).
fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < 12 {
        return None;
    }
    if bytes[0] == 0xff && bytes[1] == 0xd8 && bytes[2] == 0xff {
        Some("jpg")
    } else if bytes[0] == 0x89 && bytes[1] == 0x50 && bytes[2] == 0x4e && bytes[3] == 0x47 {
        Some("png")
    } else if &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else if &bytes[0..4] == b"GIF8" {
        Some("gif")
    } else {
        None
    }
}

fn image_extension(url: &str) -> &'static str {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".png") {
        "png"
    } else if lower.ends_with(".webp") {
        "webp"
    } else if lower.ends_with(".gif") {
        "gif"
    } else {
        "jpg"
    }
}

/// Download one image into the global cache and return its local path.
pub async fn fetch_image(url: &str) -> Result<PathBuf, String> {
    global().fetch(url).await
}

/// Remove every cached Store image. Returns the number of bytes freed.
pub async fn clear() -> u64 {
    let dir = default_cache_dir();
    let mut freed = 0u64;
    let Ok(mut entries) = tokio::fs::read_dir(&dir).await else {
        return 0;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        if path.is_file() {
            let size = entry.metadata().await.map(|meta| meta.len()).unwrap_or(0);
            if tokio::fs::remove_file(&path).await.is_ok() {
                freed += size;
            }
        }
    }
    if let Ok(mut map) = global().memory.lock() {
        map.clear();
    }
    freed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_paths_use_the_image_extension() {
        let cache = ImageCache::new(PathBuf::from("/tmp/rustysteam-store-test"));
        let jpg = cache.path_for("https://cdn.example.com/a/b/capsule.jpg?t=123");
        assert_eq!(jpg.extension().and_then(|e| e.to_str()), Some("jpg"));
        let png = cache.path_for("https://cdn.example.com/a/header.PNG");
        assert_eq!(png.extension().and_then(|e| e.to_str()), Some("png"));
        assert_eq!(sniff_image(&[0xff, 0xd8, 0xff, 0xe0, 0, 0, 0, 0, 0, 0, 0, 0]), Some("jpg"));
        assert_eq!(sniff_image(&[0x89, 0x50, 0x4e, 0x47, 13, 10, 26, 10, 0, 0, 0, 0]), Some("png"));
        assert_eq!(sniff_image(b"<html>error</html>"), None);
        assert_eq!(cache.path_for("https://cdn.example.com/a/b?x=1.jpg"), cache.path_for("https://cdn.example.com/a/b?x=1.jpg"));
    }

    #[tokio::test]
    async fn cache_refuses_plain_http_addresses() {
        let cache = ImageCache::new(PathBuf::from("/tmp/rustysteam-store-test"));
        let result = cache.fetch("http://cdn.example.com/a.jpg").await;
        assert!(result.is_err());
    }
}
