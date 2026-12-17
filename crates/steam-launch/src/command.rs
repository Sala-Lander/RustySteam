//! Turning a chosen [`LaunchEntry`] plus an install directory into a
//! ready-to-spawn [`std::process::Command`]: resolving the executable and
//! working-directory paths safely, splitting the free-form `arguments`
//! string, and setting the two environment variables real third-party
//! Steam-game launchers are confirmed to set.
//!
//! - Executable/working-directory path handling reuses
//!   `steam_install::sanitize_relative_path` (reject `..`, absolute paths,
//!   drive letters) - the same defensive treatment already applied to
//!   manifest filenames elsewhere in this project, applied here because a
//!   launch entry's `executable`/`workingdir` strings are exactly as
//!   "network-supplied, Valve wouldn't normally do this but we'd rather
//!   not trust it blindly" as a manifest filename is.
//! - When no `workingdir` is given, the working directory defaults to the
//!   executable's own containing folder (not the depot's install root).
//!   This isn't stated in any reference we found, but it's the only choice
//!   that makes the real-world example in `options` module docs work at
//!   all: AppID 20900's entry 0 (`"system\witcher.exe"`, no `workingdir`)
//!   has to run with its working directory set to `system\`, or the
//!   game's own relative asset paths wouldn't resolve - this is exactly
//!   the "Start in" behavior of a normal Windows shortcut with no
//!   explicit "Start in" field set, which defaults to the target's own
//!   folder.
//! - `SteamAppId`/`SteamGameId` (both set to the app id, as plain decimal
//!   text) are confirmed by an independent open-source Steam-game
//!   launcher (taiidani/hwrc-proton-launcher's `steam.go`,
//!   `getSteamEnvironment`) to be exactly what a launcher sets before
//!   spawning a Steam game's process, alongside a pile of Proton/Wine
//!   plumbing that doesn't apply to native Windows.
//! - `steam_appid.txt` (plain text, just the app id, written into the
//!   working directory) is the well-documented Valve SDK convention a
//!   Steamworks-linked game reads to skip its "was I launched through
//!   Steam?" / self-relaunch check during development
//!   (`SteamAPI_RestartAppIfNecessary`) - see e.g.
//!   <https://www.github.com/sonic2kk/steamtinkerlaunch/wiki/SteamAppID.txt>.
//!   **This is explicitly a partial measure, not real Steamworks support**:
//!   it does not make `SteamAPI_Init()` succeed for a game that actually
//!   needs the Steam client's local IPC server (overlay, friends,
//!   achievements, voice chat, ...) - that's a from-scratch
//!   reimplementation of `steamclient.dll`'s RPC surface, which is a much
//!   bigger, separate effort and explicitly out of scope here. Plenty of
//!   games either don't check at all, or work fine in this degraded mode;
//!   games that hard-require a live Steam client will still fail to
//!   start, and that failure will look like it's this client's fault even
//!   though it's the same wall every from-scratch Steam reimplementation
//!   hits. [`ensure_steam_appid_file`] only ever *creates* the file - it
//!   never overwrites one that's already there, in case the game shipped
//!   its own or a previous run already wrote one with different content.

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

/// A fully-built, ready-to-spawn launch command, plus the resolved paths
/// it was built from (useful for logging/display without re-deriving
/// them, and for tests to assert against without actually spawning a
/// process).
#[derive(Debug)]
pub struct LaunchCommand {
    pub executable_path: PathBuf,
    pub working_dir: PathBuf,
    pub command: Command,
}

/// Build (but don't spawn) the process for `entry`, installed at
/// `install_dir`, for `app_id`.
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

/// Best-effort: write `steam_appid.txt` (just the app id) into `dir` if,
/// and only if, no file of that name is already there. Returns `Ok(true)`
/// if it wrote the file, `Ok(false)` if one already existed and was left
/// alone. I/O errors are returned rather than swallowed - the caller (not
/// this crate) decides whether a failure here should stop the launch or
/// just be logged as a warning, matching how `steam-install` surfaces
/// non-fatal problems as `warnings` rather than deciding for its caller.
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

        // A second call must not overwrite an existing file, even with a
        // different app id.
        std::fs::write(dir.path().join("steam_appid.txt"), "999").unwrap();
        assert!(!ensure_steam_appid_file(dir.path(), 440).unwrap());
        let contents = std::fs::read_to_string(dir.path().join("steam_appid.txt")).unwrap();
        assert_eq!(contents, "999");
    }
}
