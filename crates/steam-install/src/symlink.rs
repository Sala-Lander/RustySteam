//! Creating the symlink a manifest's `linktarget` describes.
//!
//! Neither SteamKit2 nor DepotDownloader implements this at all (verified:
//! no `LinkTarget`/`Symlink` handling anywhere in either repo's source) -
//! so, unlike the rest of this crate, there is no reference behavior to
//! port here. This is our own addition, kept deliberately best-effort: a
//! symlink entry is rare, and failing an entire install over one
//! un-creatable symlink would be worse than leaving a warning behind.
//!
//! On the target platform (Windows), creating a symlink requires either
//! administrator privileges or Developer Mode enabled
//! (`SeCreateSymbolicLinkPrivilege`) - a real, common failure mode for a
//! normal user account. When creation fails, we fall back to a plain copy
//! of the target file's current bytes if it's already present on disk
//! under the same install dir, or - if the target isn't available yet
//! (install order isn't guaranteed) - a small `<name>.steamlink` marker
//! file recording the intended target, and report a warning rather than
//! failing the whole install.

use std::fs;
use std::io;
use std::path::Path;

/// Create `link_path` as a symlink pointing at `target` (a path relative
/// to `link_path`'s own directory, matching how Steam's `linktarget` field
/// is written). Returns `Ok(true)` if a real symlink was created,
/// `Ok(false)` if the fallback was used instead (caller should surface
/// this as a warning), or `Err` only for I/O failure in the fallback path
/// itself.
pub fn create_symlink_best_effort(link_path: &Path, target: &str) -> io::Result<bool> {
    if let Some(parent) = link_path.parent() {
        fs::create_dir_all(parent)?;
    }
    // A previous run (interrupted install, or this file existing under a
    // different type before) might have left something at this path.
    match fs::symlink_metadata(link_path) {
        Ok(_) => fs::remove_file(link_path)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }

    if platform_symlink(target, link_path).is_ok() {
        return Ok(true);
    }

    // Fallback: copy the resolved target's bytes if we can find them
    // already on disk (relative to the link's own directory, matching
    // what `linktarget` means), otherwise drop a marker file so the
    // intent isn't silently lost.
    let resolved_target = link_path
        .parent()
        .map(|dir| dir.join(target))
        .unwrap_or_else(|| Path::new(target).to_path_buf());

    if resolved_target.is_file() {
        fs::copy(&resolved_target, link_path)?;
    } else {
        let marker_path = {
            let mut p = link_path.as_os_str().to_owned();
            p.push(".steamlink");
            std::path::PathBuf::from(p)
        };
        fs::write(&marker_path, target)?;
    }
    Ok(false)
}

#[cfg(windows)]
fn platform_symlink(target: &str, link_path: &Path) -> io::Result<()> {
    std::os::windows::fs::symlink_file(target, link_path)
}

#[cfg(unix)]
fn platform_symlink(target: &str, link_path: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link_path)
}

#[cfg(not(any(windows, unix)))]
fn platform_symlink(_target: &str, _link_path: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "symlinks are not supported on this platform",
    ))
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;

    #[test]
    fn creates_a_real_symlink_when_possible() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("shortcut.txt");

        let created = create_symlink_best_effort(&link, "real.txt").unwrap();
        assert!(created);
        assert_eq!(
            fs::read_link(&link).unwrap(),
            std::path::PathBuf::from("real.txt")
        );
    }

    #[test]
    fn replaces_whatever_was_already_at_the_link_path() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("shortcut.txt");
        fs::write(&link, b"stale regular file").unwrap();

        let created = create_symlink_best_effort(&link, "real.txt").unwrap();
        assert!(created);
        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
    }
}
