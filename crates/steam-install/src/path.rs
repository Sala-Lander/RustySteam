//! Turning a manifest `filename` (untrusted data from the network) into a
//! safe path underneath an install directory.
//!
//! Neither SteamKit2 nor DepotDownloader bothers with this (DepotDownloader
//! just does `Path.Combine(depot.InstallDir, file.FileName)` and relies on
//! Valve never shipping a malicious manifest) - this is our own addition,
//! not something cross-checked against a reference client, because we'd
//! rather reject a `..`-laden or absolute-looking filename outright than
//! trust every manifest Steam (or a compromised/spoofed CDN response) ever
//! hands us.

use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PathError {
    #[error("manifest filename was empty")]
    Empty,
    #[error("manifest filename looked absolute, which should never happen: {0:?}")]
    Absolute(String),
    #[error("manifest filename contained a '..' path-traversal component: {0:?}")]
    Traversal(String),
    #[error("manifest filename contained a ':' (drive letter or alternate data stream): {0:?}")]
    Unsafe(String),
}

/// Turn a manifest filename (which always uses `\` as its separator on a
/// real Steam depot, but this tolerates `/` too) into a relative
/// [`PathBuf`] safe to join onto an install directory: no `..` components,
/// no leading separator, no `:` in any component.
pub fn sanitize_relative_path(filename: &str) -> Result<PathBuf, PathError> {
    if filename.is_empty() {
        return Err(PathError::Empty);
    }
    if filename.starts_with('/') || filename.starts_with('\\') {
        return Err(PathError::Absolute(filename.to_string()));
    }

    let mut out = PathBuf::new();
    for part in filename.split(['/', '\\']) {
        match part {
            "" | "." => continue, // tolerate a stray doubled separator or a no-op "."
            ".." => return Err(PathError::Traversal(filename.to_string())),
            _ if part.contains(':') => return Err(PathError::Unsafe(filename.to_string())),
            _ => out.push(part),
        }
    }

    if out.as_os_str().is_empty() {
        return Err(PathError::Empty);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_backslash_separated_windows_style_names() {
        let p = sanitize_relative_path("bin\\sub\\game.exe").unwrap();
        assert_eq!(p, PathBuf::from("bin").join("sub").join("game.exe"));
    }

    #[test]
    fn joins_forward_slash_names_too() {
        let p = sanitize_relative_path("bin/sub/game.exe").unwrap();
        assert_eq!(p, PathBuf::from("bin").join("sub").join("game.exe"));
    }

    #[test]
    fn rejects_traversal() {
        assert_eq!(
            sanitize_relative_path("..\\..\\outside.txt").unwrap_err(),
            PathError::Traversal("..\\..\\outside.txt".to_string())
        );
    }

    #[test]
    fn rejects_leading_separator() {
        assert!(matches!(
            sanitize_relative_path("\\etc\\passwd").unwrap_err(),
            PathError::Absolute(_)
        ));
    }

    #[test]
    fn rejects_drive_letter_or_ads() {
        assert!(matches!(
            sanitize_relative_path("C:\\Windows\\system32").unwrap_err(),
            PathError::Unsafe(_)
        ));
        assert!(matches!(
            sanitize_relative_path("file.txt:hidden").unwrap_err(),
            PathError::Unsafe(_)
        ));
    }

    #[test]
    fn rejects_empty() {
        assert_eq!(sanitize_relative_path("").unwrap_err(), PathError::Empty);
        assert_eq!(sanitize_relative_path(".").unwrap_err(), PathError::Empty);
    }

    #[test]
    fn tolerates_doubled_separators() {
        let p = sanitize_relative_path("bin//game.exe").unwrap();
        assert_eq!(p, PathBuf::from("bin").join("game.exe"));
    }
}
