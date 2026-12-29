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
    #[error("refusing to follow a symlink inside the install folder: {0}")]
    SymlinkInPath(PathBuf),
}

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
            "" | "." => continue,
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

pub fn sanitize_link_target(target: &str) -> Result<PathBuf, PathError> {
    sanitize_relative_path(target)
}

pub fn ensure_no_symlinks(
    root: &std::path::Path,
    relative: &std::path::Path,
    include_final: bool,
) -> Result<(), PathError> {
    use std::path::Component;

    let components: Vec<Component<'_>> = relative.components().collect();
    let mut current = root.to_path_buf();
    for (index, component) in components.iter().enumerate() {
        let Component::Normal(part) = component else {

            return Err(PathError::SymlinkInPath(relative.to_path_buf()));
        };
        let is_final = index + 1 == components.len();
        if is_final && !include_final {
            break;
        }
        current.push(part);
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(PathError::SymlinkInPath(current));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {

                break;
            }
            Err(_) => {

                break;
            }
        }
    }
    Ok(())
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

    #[test]
    fn link_target_must_stay_relative_and_inside_the_install_folder() {
        assert_eq!(
            sanitize_link_target("bin\\real.dll").unwrap(),
            PathBuf::from("bin").join("real.dll")
        );
        assert!(matches!(
            sanitize_link_target("../outside.txt").unwrap_err(),
            PathError::Traversal(_)
        ));
        assert!(matches!(
            sanitize_link_target("bin/../../outside.txt").unwrap_err(),
            PathError::Traversal(_)
        ));
        assert!(matches!(
            sanitize_link_target("/etc/passwd").unwrap_err(),
            PathError::Absolute(_)
        ));
        assert!(matches!(
            sanitize_link_target("\\\\server\\share\\file").unwrap_err(),
            PathError::Absolute(_)
        ));
        assert!(matches!(
            sanitize_link_target("C:\\Windows\\win.ini").unwrap_err(),
            PathError::Unsafe(_)
        ));
        assert!(matches!(
            sanitize_link_target("").unwrap_err(),
            PathError::Empty
        ));
    }

    #[cfg(unix)]
    #[test]
    fn symlink_check_rejects_parent_and_final_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("sub")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("x"), dir.path().join("file")).unwrap();

        assert!(matches!(
            ensure_no_symlinks(dir.path(), &PathBuf::from("sub").join("file"), false),
            Err(PathError::SymlinkInPath(_))
        ));
        assert!(matches!(
            ensure_no_symlinks(dir.path(), &PathBuf::from("file"), true),
            Err(PathError::SymlinkInPath(_))
        ));
        assert!(ensure_no_symlinks(dir.path(), &PathBuf::from("file"), false).is_ok());
        assert!(ensure_no_symlinks(dir.path(), &PathBuf::from("new").join("dir"), true).is_ok());
    }
}
