use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

fn sibling_with_suffix(path: &Path, suffix: &str) -> io::Result<PathBuf> {
    let Some(name) = path.file_name() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path has no file name",
        ));
    };
    let mut name = name.to_os_string();
    name.push(format!(".{suffix}"));
    Ok(path.with_file_name(name))
}

fn sync_parent(path: &Path) {
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        if let Ok(dir) = File::open(parent) {
            let _ = dir.sync_all();
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_with(path, |file| file.write_all(bytes))
}

pub fn write_with<T>(path: &Path, write: impl FnOnce(&mut File) -> io::Result<T>) -> io::Result<T> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let tmp_path = sibling_with_suffix(path, "rustysteam-tmp")?;
    let result = (|| -> io::Result<T> {
        let mut file = File::create(&tmp_path)?;
        let value = write(&mut file)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp_path, path)?;
        sync_parent(path);
        Ok(value)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    result
}

fn backup_path(dir: &Path) -> io::Result<PathBuf> {
    sibling_with_suffix(dir, "rustysteam-old")
}

pub fn replace_dir(staging: &Path, final_dir: &Path) -> io::Result<()> {
    recover_dir(final_dir)?;
    if let Some(parent) = final_dir.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let backup = backup_path(final_dir)?;
    let had_old = final_dir.exists();
    if had_old {
        fs::rename(final_dir, &backup)?;
    }
    if let Err(error) = fs::rename(staging, final_dir) {
        if had_old {
            let _ = fs::rename(&backup, final_dir);
        }
        return Err(error);
    }
    if had_old {
        let _ = fs::remove_dir_all(&backup);
    }
    sync_parent(final_dir);
    Ok(())
}

pub fn recover_dir(final_dir: &Path) -> io::Result<()> {
    let Ok(backup) = backup_path(final_dir) else {
        return Ok(());
    };
    if !backup.exists() {
        return Ok(());
    }
    if final_dir.exists() {
        match fs::remove_dir_all(&backup) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    } else {
        fs::rename(&backup, final_dir)?;
        sync_parent(final_dir);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_replaces_a_file_and_leaves_no_temp_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("settings.json");
        write(&path, b"one").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "one");

        write(&path, b"two").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "two");
        assert!(!sibling_with_suffix(&path, "rustysteam-tmp").unwrap().exists());
    }

    #[test]
    fn a_failed_write_leaves_the_old_file_intact() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.bin");
        write(&path, b"old-session").unwrap();

        let failed = write_with(&path, |file| {
            file.write_all(b"partial")?;
            Err::<(), _>(io::Error::new(io::ErrorKind::Other, "injected crash"))
        });
        assert!(failed.is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "old-session");
        assert!(!sibling_with_suffix(&path, "rustysteam-tmp").unwrap().exists());
    }

    #[test]
    fn replace_dir_swaps_folders_and_removes_the_backup() {
        let dir = tempfile::tempdir().unwrap();
        let final_dir = dir.path().join("content").join("42");
        let staging = dir.path().join("staging");
        fs::create_dir_all(&final_dir).unwrap();
        fs::write(final_dir.join("file.txt"), b"old").unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("file.txt"), b"new").unwrap();

        replace_dir(&staging, &final_dir).unwrap();

        assert_eq!(fs::read_to_string(final_dir.join("file.txt")).unwrap(), "new");
        assert!(!staging.exists());
        assert!(!backup_path(&final_dir).unwrap().exists());
    }

    #[test]
    fn a_failed_replace_dir_restores_the_old_folder() {
        let dir = tempfile::tempdir().unwrap();
        let final_dir = dir.path().join("content").join("42");
        fs::create_dir_all(&final_dir).unwrap();
        fs::write(final_dir.join("file.txt"), b"old").unwrap();

        let missing_staging = dir.path().join("missing-staging");

        assert!(replace_dir(&missing_staging, &final_dir).is_err());
        assert_eq!(fs::read_to_string(final_dir.join("file.txt")).unwrap(), "old");
        assert!(!backup_path(&final_dir).unwrap().exists());
    }

    #[test]
    fn recover_dir_restores_a_backup_left_by_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let final_dir = dir.path().join("content").join("42");
        let backup = backup_path(&final_dir).unwrap();
        fs::create_dir_all(&backup).unwrap();
        fs::write(backup.join("file.txt"), b"old").unwrap();

        recover_dir(&final_dir).unwrap();

        assert_eq!(fs::read_to_string(final_dir.join("file.txt")).unwrap(), "old");
        assert!(!backup.exists());
    }
}
