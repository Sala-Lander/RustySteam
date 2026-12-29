use steam_content::AppInfo;
use steam_vdf::Vdf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchEntry {

    pub index: u32,
    pub executable: String,
    pub arguments: Option<String>,
    pub workingdir: Option<String>,

    pub launch_type: Option<String>,
    pub description: Option<String>,

    pub oslist: Option<Vec<String>>,

    pub osarch: Option<String>,

    pub betakey: Option<String>,
}

fn non_empty(v: Option<&Vdf>) -> Option<String> {
    v.and_then(Vdf::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub fn parse_launch_entries(app_info: &AppInfo) -> Vec<LaunchEntry> {
    let Some(launch) = app_info.vdf.path("config.launch").and_then(Vdf::as_obj) else {
        return Vec::new();
    };

    let mut entries = Vec::new();
    for (key, value) in launch {

        let Ok(index) = key.parse::<u32>() else {
            continue;
        };

        let Some(executable) = non_empty(value.get("executable")) else {
            continue;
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
