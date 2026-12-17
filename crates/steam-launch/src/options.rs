//! Parsing an app's `config.launch` entries out of its already-fetched
//! `steam_content::AppInfo` (i.e. `steam_vdf::Vdf`, the parsed text-VDF
//! `app_info.buffer` - see steam-content's `pics` module).
//!
//! Ground truth for the field names below (no official schema exists -
//! this is reverse-engineered appinfo, same situation as every other
//! undocumented part of this project):
//!
//! - The `vapour-protocol` crate's `src/pics.rs` (a from-scratch Rust PICS
//!   parser, published on crates.io/docs.rs) builds a `LaunchEntry` by
//!   reading `"executable"`, `"arguments"`, `"workingdir"`, `"type"`
//!   (-> its `launch_type` field) directly off each numbered entry, and
//!   `"oslist"`, `"osarch"`, `"betakey"` off that entry's nested `"config"`
//!   object. An entry with no (non-empty) `"executable"` is skipped
//!   entirely - confirmed by that crate's own unit test, which expects an
//!   entry containing only a `"description"` key to be dropped.
//! - A real captured appinfo console dump for AppID 20900 (The Witcher:
//!   Enhanced Edition - <https://gist.github.com/John-Gee/ab5f85d6bf8dc48174fcb9eb31d42397>)
//!   shows the concrete shape: numbered entries `"0"`.."4"`, each with an
//!   `"executable"` and a `"config"."oslist"` (a single value here, e.g.
//!   `"windows"` or `"macos"` - not every entry bothers with the
//!   comma-separated form), and most with a `"description"`. No entry in
//!   that dump has `"workingdir"`, `"type"`, `"osarch"`, or `"betakey"`,
//!   confirming all of those are optional.
//! - SteamDB's own (publicly viewable, no login required) "Config" tab for
//!   a modern app (Rocket League, AppID 252950 -
//!   <https://steamdb.info/app/252950/config>) shows entries with explicit
//!   `"workingdir"` and a 64-bit-only `osarch`, plus a non-default entry
//!   whose type SteamDB renders as "Play %%description%% (option1)" -
//!   confirming `"type"` values beyond the default include at least
//!   `"option1"`, used for an alternate, user-chosen launch (e.g. "launch
//!   without anti-cheat") rather than the primary "Play" button.
//! - `steamctl`'s (ValvePython/steamctl) depot `config` filter
//!   (`steamctl/commands/depot/gcmds.py`) treats `oslist` as a
//!   comma-separated list (`config['oslist'].split(',')`) and `osarch` as
//!   a bare `"32"`/`"64"` string - the same two fields, same shapes, one
//!   level up (depot-level `config`, not launch-level), which is why we
//!   parse them the same way here.
//!
//! None of the above is a reference *client* actually picking a launch
//! entry and spawning a process - nothing open-source we could find does
//! that from live PICS data (DepotDownloader and steamctl only ever
//! download; they never launch). [`crate::select`] is this project's own
//! design, clearly flagged as such there.

use steam_content::AppInfo;
use steam_vdf::Vdf;

/// One parsed entry from `config.launch.<N>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchEntry {
    /// The entry's own key (`"0"`, `"4"`, ...), parsed as a number. Real
    /// appinfo is not guaranteed to start at 0 or be contiguous (Rocket
    /// League's own config has entries 0, 1, 2, 4 - no 3), so this is kept
    /// only for stable ordering/logging, never assumed to be a count or an
    /// array index.
    pub index: u32,
    pub executable: String,
    pub arguments: Option<String>,
    pub workingdir: Option<String>,
    /// The raw `"type"` field. `None` and the literal values `"default"`/
    /// `"none"` all mean "this is the primary Play entry" - see
    /// [`crate::select`]. Anything else (`"option1"`, `"othervr"`,
    /// `"server"`, ...) is an alternate entry a real client would offer as
    /// a separate, explicitly chosen launch option.
    pub launch_type: Option<String>,
    pub description: Option<String>,
    /// Lower-cased, comma-split `config.oslist` (e.g. `["windows"]`).
    /// `None` means the entry didn't restrict by OS at all.
    pub oslist: Option<Vec<String>>,
    /// `config.osarch` verbatim (observed values: `"32"`, `"64"`). `None`
    /// means the entry doesn't care about architecture.
    pub osarch: Option<String>,
    /// `config.betakey`: if set, this entry only applies on that beta
    /// branch. This project doesn't track which branch is "current" yet
    /// (see steam-content's `pics` module - branch selection beyond
    /// `"public"` isn't implemented), so [`crate::select`] always treats a
    /// `betakey`-gated entry as not applicable.
    pub betakey: Option<String>,
}

fn non_empty(v: Option<&Vdf>) -> Option<String> {
    v.and_then(Vdf::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Parse every entry under `config.launch` in an already-fetched
/// [`AppInfo`]. Returns an empty `Vec` if the app has no `config.launch`
/// section at all (e.g. a DLC or a tool with no directly launchable
/// binary), never an error - that's a normal, expected shape for plenty of
/// legitimate apps.
pub fn parse_launch_entries(app_info: &AppInfo) -> Vec<LaunchEntry> {
    let Some(launch) = app_info.vdf.path("config.launch").and_then(Vdf::as_obj) else {
        return Vec::new();
    };

    let mut entries = Vec::new();
    for (key, value) in launch {
        // Keys that aren't a plain non-negative integer aren't a launch
        // entry (shouldn't happen for this particular node in practice,
        // but steam-cli's own depot-listing loop hits the same "not every
        // sibling key is numeric" situation elsewhere in appinfo, so the
        // same defensive `continue` is used here).
        let Ok(index) = key.parse::<u32>() else {
            continue;
        };

        let Some(executable) = non_empty(value.get("executable")) else {
            continue; // no executable - not a real launch entry, skip it
        };

        let config = value.get("config");
        let oslist = config
            .and_then(|c| non_empty(c.get("oslist")))
            .map(|s| {
                s.split(',')
                    .map(|part| part.trim().to_ascii_lowercase())
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
            })
            .filter(|list| !list.is_empty());

        entries.push(LaunchEntry {
            index,
            executable,
            arguments: non_empty(value.get("arguments")),
            workingdir: non_empty(value.get("workingdir")),
            launch_type: non_empty(value.get("type")),
            description: non_empty(value.get("description")),
            oslist,
            osarch: config.and_then(|c| non_empty(c.get("osarch"))),
            betakey: config.and_then(|c| non_empty(c.get("betakey"))),
        });
    }

    entries.sort_by_key(|e| e.index);
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_info_from_vdf(text: &str) -> AppInfo {
        let (_root_key, vdf) = steam_vdf::parse(text).unwrap();
        AppInfo {
            app_id: 1,
            change_number: 0,
            vdf,
        }
    }

    #[test]
    fn parses_a_realistic_multi_platform_entry_set() {
        // Shaped after the real AppID 20900 dump cited in the module docs,
        // plus a Rocket-League-style osarch/workingdir/option1 entry.
        let info = app_info_from_vdf(
            r#""appinfo" {
                "config" {
                    "launch" {
                        "0" {
                            "executable" "system\\witcher.exe"
                            "config" { "oslist" "windows" }
                        }
                        "1" {
                            "executable" "Binaries/Win64/Game.exe"
                            "workingdir" "Binaries/Win64"
                            "description" "Play without anti-cheat"
                            "type" "option1"
                            "config" { "oslist" "windows" "osarch" "64" }
                        }
                        "2" {
                            "executable" "The Witcher.app"
                            "config" { "oslist" "macos" }
                        }
                        "noexe" {
                            "description" "has no executable, must be skipped"
                        }
                    }
                }
            }"#,
        );

        let entries = parse_launch_entries(&info);
        assert_eq!(entries.len(), 3);

        assert_eq!(entries[0].index, 0);
        assert_eq!(entries[0].executable, "system\\witcher.exe");
        assert_eq!(entries[0].oslist.as_deref(), Some(["windows".to_string()].as_slice()));
        assert_eq!(entries[0].launch_type, None);
        assert_eq!(entries[0].osarch, None);

        assert_eq!(entries[1].index, 1);
        assert_eq!(entries[1].workingdir.as_deref(), Some("Binaries/Win64"));
        assert_eq!(entries[1].launch_type.as_deref(), Some("option1"));
        assert_eq!(entries[1].osarch.as_deref(), Some("64"));

        assert_eq!(entries[2].index, 2);
        assert_eq!(entries[2].oslist.as_deref(), Some(["macos".to_string()].as_slice()));
    }

    #[test]
    fn missing_launch_section_yields_empty_vec() {
        let info = app_info_from_vdf(r#""appinfo" { "common" { "name" "Foo" } }"#);
        assert!(parse_launch_entries(&info).is_empty());
    }

    #[test]
    fn comma_separated_oslist_is_split_and_lowercased() {
        let info = app_info_from_vdf(
            r#""appinfo" { "config" { "launch" { "0" {
                "executable" "game"
                "config" { "oslist" "Windows, Linux" }
            } } } }"#,
        );
        let entries = parse_launch_entries(&info);
        assert_eq!(
            entries[0].oslist.as_deref(),
            Some(["windows".to_string(), "linux".to_string()].as_slice())
        );
    }

    #[test]
    fn entries_are_sorted_by_index_even_if_the_vdf_wasnt() {
        let info = app_info_from_vdf(
            r#""appinfo" { "config" { "launch" {
                "4" { "executable" "d" }
                "0" { "executable" "a" }
                "2" { "executable" "c" }
            } } }"#,
        );
        let entries = parse_launch_entries(&info);
        let indices: Vec<u32> = entries.iter().map(|e| e.index).collect();
        assert_eq!(indices, vec![0, 2, 4]);
    }
}
