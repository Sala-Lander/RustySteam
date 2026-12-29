use std::fs;
use std::io;
use std::path::Path;

pub fn create_symlink_best_effort(link_path: &Path, target: &str) -> io::Result<bool> {

    if crate::path::sanitize_link_target(target).is_err() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("unsafe symlink target: {target:?}"),
        ));
    }
    if let Some(parent) = link_path.parent() {
        fs::create_dir_all(parent)?;
    }

    match fs::symlink_metadata(link_path) {
        Ok(_) => fs::remove_file(link_path)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }

    if platform_symlink(target, link_path).is_ok() {
        return Ok(true);
    }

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

        match fs::symlink_metadata(&marker_path) {
            Ok(_) => fs::remove_file(&marker_path)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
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

    #[test]
    fn rejects_absolute_and_traversal_targets() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("shortcut.txt");
        for target in ["../outside.txt", "/etc/passwd", "C:\\Windows\\win.ini"] {
            let error = create_symlink_best_effort(&link, target).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{target:?}");
            assert!(fs::symlink_metadata(&link).is_err());
        }
    }
}
