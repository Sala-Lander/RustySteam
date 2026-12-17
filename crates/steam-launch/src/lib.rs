//! Game launching: turning an app's PICS `config.launch` entries (already
//! fetched via `steam_content::get_app_info`) into a real, running
//! process - the "click Play" step that phases 1-5 (login, CM/auth
//! session, PICS, CDN downloads, local install) were all building towards.
//!
//! - [`options`] - parsing every `config.launch.<N>` entry into a
//!   [`options::LaunchEntry`].
//! - [`select`] - picking the one entry to auto-launch for a given
//!   OS/arch [`select::Target`] (our own design - see that module's docs
//!   for why no reference client's selection logic exists to check
//!   against).
//! - [`command`] - turning a chosen entry plus an install directory into a
//!   ready-to-spawn [`std::process::Command`]: safe path resolution,
//!   argument splitting, `SteamAppId`/`SteamGameId` env vars, and the
//!   optional `steam_appid.txt` convenience file (see that module's docs
//!   for the honest limits of what that file does and doesn't fix).
//! - [`launch`] - [`launch::plan_launch`], the one-call version of
//!   parse -> select -> build that most callers want.
//!
//! This crate only *builds* the command - it deliberately doesn't spawn or
//! supervise the child process itself (no "wait for exit", no "is the
//! game still running" tracking), since that's a policy decision for
//! whatever calls this (a CLI that just fires-and-forgets vs. a future UI
//! that wants to show the game as "running" in the library). Call
//! `.spawn()` on [`command::LaunchCommand::command`] yourself.

pub mod command;
pub mod launch;
pub mod options;
pub mod select;

pub use command::{build_command, ensure_steam_appid_file, CommandError, LaunchCommand};
pub use launch::{plan_launch, LaunchError, LaunchPlan};
pub use options::{parse_launch_entries, LaunchEntry};
pub use select::{select_default_entry, Target};
