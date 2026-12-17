//! Top-level orchestration: parse -> select -> build, in one call, plus
//! the [`LaunchError`] that ties together what each stage can fail with.

use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::command::{self, CommandError, LaunchCommand};
use crate::options::{self, LaunchEntry};
use crate::select::{self, Target};

#[derive(Debug, Error)]
pub enum LaunchError {
    #[error("app {app_id} has no config.launch entries at all - it may not be a launchable game (a DLC, tool, or soundtrack)")]
    NoLaunchEntries { app_id: u32 },
    #[error("app {app_id} has {entry_count} launch entry/entries, but none matched {os} - every entry may be for another platform, an alternate (non-default) launch type, or gated behind a beta key")]
    NoMatchingEntry {
        app_id: u32,
        entry_count: usize,
        os: &'static str,
    },
    #[error(transparent)]
    Command(#[from] CommandError),
}

/// The outcome of [`plan_launch`]: the entry that was picked, the
/// ready-to-spawn command built from it, and any non-fatal warnings along
/// the way (currently just a failed best-effort `steam_appid.txt` write -
/// see `command` module docs on why that file is only ever a convenience,
/// never a requirement).
#[derive(Debug)]
pub struct LaunchPlan {
    pub entry: LaunchEntry,
    pub command: LaunchCommand,
    pub warnings: Vec<String>,
}

/// Parse `app_info`'s launch entries, pick the one to run for `target`,
/// and build its command - all three steps in one call, since that's
/// virtually always what a caller wants (see `options`/`select`/`command`
/// modules individually if finer control is needed, e.g. a UI that wants
/// to list every entry and let the user pick an alternate one instead of
/// always auto-selecting the default).
///
/// `install_dir` must be the directory the app's primary depot was
/// installed to (i.e. what the caller passed as `install_dir` to
/// `steam_install::install_depot`, or `InstallState::installed_manifest`'s
/// matching `InstalledDepot::install_dir` - see steam-install's `state`
/// module). `create_steam_appid_file` controls whether a best-effort
/// `steam_appid.txt` convenience file is written into the chosen working
/// directory (see `command` module docs for exactly what that does and
/// doesn't help with) - a failure to write it is recorded as a warning,
/// not an error, since it never blocks the actual launch.
pub fn plan_launch(
    app_info: &steam_content::AppInfo,
    install_dir: &Path,
    app_id: u32,
    target: &Target,
    create_steam_appid_file: bool,
) -> Result<LaunchPlan, LaunchError> {
    let entries = options::parse_launch_entries(app_info);
    if entries.is_empty() {
        return Err(LaunchError::NoLaunchEntries { app_id });
    }

    let entry_count = entries.len();
    let entry = select::select_default_entry(&entries, target)
        .ok_or(LaunchError::NoMatchingEntry {
            app_id,
            entry_count,
            os: target.os,
        })?
        .clone();

    let built = command::build_command(install_dir, &entry, app_id)?;

    let mut warnings = Vec::new();
    if create_steam_appid_file {
        if let Err(e) = command::ensure_steam_appid_file(&built.working_dir, app_id) {
            warnings.push(format!(
                "kon steam_appid.txt niet schrijven in {}: {e}",
                built.working_dir.display()
            ));
        }
    }

    Ok(LaunchPlan {
        entry,
        command: built,
        warnings,
    })
}

/// Convenience accessor: where `plan_launch` would actually run the
/// chosen executable from, without building the full command (e.g. for a
/// UI that wants to show "will launch: <path>" before the user confirms).
pub fn executable_path(install_dir: &Path, entry: &LaunchEntry) -> Option<PathBuf> {
    steam_install::sanitize_relative_path(&entry.executable)
        .ok()
        .map(|rel| install_dir.join(rel))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_info_with_windows_entry() -> steam_content::AppInfo {
        let (_root_key, vdf) = steam_vdf::parse(
            r#""appinfo" { "config" { "launch" { "0" {
                "executable" "game.exe"
                "config" { "oslist" "windows" }
            } } } }"#,
        )
        .unwrap();
        steam_content::AppInfo {
            app_id: 440,
            change_number: 1,
            vdf,
        }
    }

    #[test]
    fn plans_a_launch_end_to_end() {
        let app_info = app_info_with_windows_entry();
        let install_dir = Path::new("C:/Games/Foo");
        let plan = plan_launch(&app_info, install_dir, 440, &Target::WINDOWS_X64, false).unwrap();
        assert_eq!(plan.entry.executable, "game.exe");
        assert_eq!(plan.command.executable_path, install_dir.join("game.exe"));
        assert!(plan.warnings.is_empty());
    }

    #[test]
    fn errors_when_app_has_no_launch_section() {
        let (_root_key, vdf) = steam_vdf::parse(r#""appinfo" { "common" { "name" "DLC" } }"#).unwrap();
        let app_info = steam_content::AppInfo {
            app_id: 1,
            change_number: 0,
            vdf,
        };
        let err = plan_launch(&app_info, Path::new("C:/x"), 1, &Target::WINDOWS_X64, false).unwrap_err();
        assert!(matches!(err, LaunchError::NoLaunchEntries { app_id: 1 }));
    }

    #[test]
    fn errors_when_no_entry_matches_the_target_os() {
        let (_root_key, vdf) = steam_vdf::parse(
            r#""appinfo" { "config" { "launch" { "0" {
                "executable" "game"
                "config" { "oslist" "macos" }
            } } } }"#,
        )
        .unwrap();
        let app_info = steam_content::AppInfo {
            app_id: 2,
            change_number: 0,
            vdf,
        };
        let err = plan_launch(&app_info, Path::new("C:/x"), 2, &Target::WINDOWS_X64, false).unwrap_err();
        assert!(matches!(err, LaunchError::NoMatchingEntry { app_id: 2, entry_count: 1, .. }));
    }

    #[test]
    fn create_steam_appid_file_writes_into_the_resolved_working_dir() {
        let app_info = app_info_with_windows_entry();
        let dir = tempfile::tempdir().unwrap();
        let plan = plan_launch(&app_info, dir.path(), 440, &Target::WINDOWS_X64, true).unwrap();
        assert!(plan.warnings.is_empty());
        let contents = std::fs::read_to_string(plan.command.working_dir.join("steam_appid.txt")).unwrap();
        assert_eq!(contents, "440");
    }
}
