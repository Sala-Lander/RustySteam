use std::path::{Path, PathBuf};
use std::process::Command;

use thiserror::Error;

use crate::options::LaunchEntry;

#[derive(Debug, Error)]
pub enum CommandError {
    #[error("launch entry's executable path {executable:?} is unsafe: {source}")]
    BadExecutable {
        executable: String,
        #[source]
        source: steam_install::PathError,
    },
    #[error("launch entry's workingdir {workingdir:?} is unsafe: {source}")]
    BadWorkingDir {
        workingdir: String,
        #[source]
        source: steam_install::PathError,
    },
    #[error("launch entry's arguments {arguments:?} couldn't be split into words (unbalanced quotes?)")]
    BadArguments { arguments: String },
}

#[derive(Debug)]
pub struct LaunchCommand {
    pub executable_path: PathBuf,
    pub working_dir: PathBuf,
    pub command: Command,
}

pub fn build_command(
    install_dir: &Path,
    entry: &LaunchEntry,
    app_id: u32,
) -> Result<LaunchCommand, CommandError> {
    let exe_rel = steam_install::sanitize_relative_path(&entry.executable).map_err(|source| {
        CommandError::BadExecutable {
            executable: entry.executable.clone(),
            source,
        }
    })?;
    let executable_path = install_dir.join(&exe_rel);

    let working_dir = match entry.workingdir.as_deref() {
        Some(workingdir) => {
            let wd_rel = steam_install::sanitize_relative_path(workingdir).map_err(|source| {
                CommandError::BadWorkingDir {
                    workingdir: workingdir.to_string(),
                    source,
                }
            })?;
            install_dir.join(wd_rel)
        }
        None => executable_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| install_dir.to_path_buf()),
    };

    let args = match entry.arguments.as_deref() {
        Some(arguments) => shlex::split(arguments).ok_or_else(|| CommandError::BadArguments {
            arguments: arguments.to_string(),
        })?,
        None => Vec::new(),
    };

    let mut command = Command::new(&executable_path);
    command.args(&args);
    command.current_dir(&working_dir);
    command.env("SteamAppId", app_id.to_string());
    command.env("SteamGameId", app_id.to_string());

    Ok(LaunchCommand {
        executable_path,
        working_dir,
        command,
    })
}

pub fn ensure_steam_appid_file(dir: &Path, app_id: u32) -> std::io::Result<bool> {
    let path = dir.join("steam_appid.txt");
    if path.exists() {
        return Ok(false);
    }
    std::fs::write(path, app_id.to_string())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::LaunchEntry;

    fn entry(executable: &str, workingdir: Option<&str>, arguments: Option<&str>) -> LaunchEntry {
        LaunchEntry {
            index: 0,
            executable: executable.to_string(),
            arguments: arguments.map(str::to_string),
            workingdir: workingdir.map(str::to_string),
            launch_type: None,
            description: None,
            oslist: None,
            osarch: None,
            betakey: None,
        }
    }

    #[test]
    fn defaults_working_dir_to_the_executables_own_folder() {
        let install_dir = Path::new("C:/Games/Witcher");
        let e = entry("system\\witcher.exe", None, None);
        let built = build_command(install_dir, &e, 20900).unwrap();
        assert_eq!(built.executable_path, install_dir.join("system").join("witcher.exe"));
        assert_eq!(built.working_dir, install_dir.join("system"));
    }

    #[test]
    fn explicit_working_dir_is_honored() {
        let install_dir = Path::new("C:/Games/RocketLeague");
        let e = entry("Binaries/Win64/RocketLeague.exe", Some("Binaries/Win64"), None);
        let built = build_command(install_dir, &e, 252950).unwrap();
        assert_eq!(built.working_dir, install_dir.join("Binaries").join("Win64"));
    }

    #[test]
    fn arguments_with_quoted_spaces_are_split_correctly() {
        let install_dir = Path::new("C:/Games/Foo");
        let e = entry("foo.exe", None, Some(r#"-config "my config.cfg" -windowed"#));
        let built = build_command(install_dir, &e, 1).unwrap();
        let args: Vec<&std::ffi::OsStr> = built.command.get_args().collect();
        assert_eq!(args, vec!["-config", "my config.cfg", "-windowed"]);
    }

    #[test]
    fn sets_steamappid_and_steamgameid_env_vars() {
        let install_dir = Path::new("C:/Games/Foo");
        let e = entry("foo.exe", None, None);
        let built = build_command(install_dir, &e, 440).unwrap();
        let envs: Vec<_> = built.command.get_envs().collect();
        assert!(envs.contains(&(std::ffi::OsStr::new("SteamAppId"), Some(std::ffi::OsStr::new("440")))));
        assert!(envs.contains(&(std::ffi::OsStr::new("SteamGameId"), Some(std::ffi::OsStr::new("440")))));
    }

    #[test]
    fn rejects_path_traversal_in_executable() {
        let install_dir = Path::new("C:/Games/Foo");
        let e = entry("..\\..\\evil.exe", None, None);
        assert!(build_command(install_dir, &e, 1).is_err());
    }

    #[test]
    fn rejects_path_traversal_in_working_dir() {
        let install_dir = Path::new("C:/Games/Foo");
        let e = entry("foo.exe", Some("..\\.."), None);
        assert!(build_command(install_dir, &e, 1).is_err());
    }

    #[test]
    fn ensure_steam_appid_file_creates_once_and_leaves_existing_alone() {
        let dir = tempfile::tempdir().unwrap();
        assert!(ensure_steam_appid_file(dir.path(), 440).unwrap());
        let contents = std::fs::read_to_string(dir.path().join("steam_appid.txt")).unwrap();
        assert_eq!(contents, "440");

        std::fs::write(dir.path().join("steam_appid.txt"), "999").unwrap();
        assert!(!ensure_steam_appid_file(dir.path(), 440).unwrap());
        let contents = std::fs::read_to_string(dir.path().join("steam_appid.txt")).unwrap();
        assert_eq!(contents, "999");
    }
}
