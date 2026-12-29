use crate::options::LaunchEntry;

#[derive(Debug, Clone, Copy)]
pub struct Target {

    pub os: &'static str,

    pub arch_preference: &'static [&'static str],
}

impl Target {

    pub const WINDOWS_X64: Target = Target {
        os: "windows",
        arch_preference: &["64", "32"],
    };
}

fn matches_os(entry: &LaunchEntry, os: &str) -> bool {
    match &entry.oslist {
        None => true,
        Some(list) => list.iter().any(|o| o == os),
    }
}

fn is_primary_type(entry: &LaunchEntry) -> bool {
    match entry.launch_type.as_deref() {
        None => true,
        Some(t) => t.eq_ignore_ascii_case("default") || t.eq_ignore_ascii_case("none"),
    }
}

fn applies_to_current_branch(entry: &LaunchEntry) -> bool {
    entry.betakey.is_none()
}

fn arch_rank(entry: &LaunchEntry, preference: &[&str]) -> usize {
    match entry.osarch.as_deref() {
        None => 1,
        Some(arch) => {
            if preference.first() == Some(&arch) {
                0
            } else if preference.get(1) == Some(&arch) {
                2
            } else {

                3
            }
        }
    }
}

pub fn select_default_entry<'a>(
    entries: &'a [LaunchEntry],
    target: &Target,
) -> Option<&'a LaunchEntry> {
    entries
        .iter()
        .filter(|e| matches_os(e, target.os) && is_primary_type(e) && applies_to_current_branch(e))
        .min_by_key(|e| (arch_rank(e, target.arch_preference), e.index))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(index: u32, oslist: Option<&[&str]>, osarch: Option<&str>, launch_type: Option<&str>, betakey: Option<&str>) -> LaunchEntry {
        LaunchEntry {
            index,
            executable: format!("game{index}.exe"),
            arguments: None,
            workingdir: None,
            launch_type: launch_type.map(str::to_string),
            description: None,
            oslist: oslist.map(|l| l.iter().map(|s| s.to_string()).collect()),
            osarch: osarch.map(str::to_string),
            betakey: betakey.map(str::to_string),
        }
    }

    #[test]
    fn picks_the_only_windows_entry_among_several_platforms() {
        let entries = vec![
            entry(0, Some(&["windows"]), None, None, None),
            entry(1, Some(&["macos"]), None, None, None),
            entry(2, Some(&["linux"]), None, None, None),
        ];
        let picked = select_default_entry(&entries, &Target::WINDOWS_X64).unwrap();
        assert_eq!(picked.index, 0);
    }

    #[test]
    fn prefers_64_bit_over_unspecified_over_32_bit() {
        let entries = vec![
            entry(0, Some(&["windows"]), Some("32"), None, None),
            entry(1, Some(&["windows"]), None, None, None),
            entry(2, Some(&["windows"]), Some("64"), None, None),
        ];
        let picked = select_default_entry(&entries, &Target::WINDOWS_X64).unwrap();
        assert_eq!(picked.index, 2, "a 64-bit-tagged entry should win");

        let entries_no_64 = vec![
            entry(0, Some(&["windows"]), Some("32"), None, None),
            entry(1, Some(&["windows"]), None, None, None),
        ];
        let picked = select_default_entry(&entries_no_64, &Target::WINDOWS_X64).unwrap();
        assert_eq!(picked.index, 1, "arch-unspecified should beat an explicit 32-bit entry");
    }

    #[test]
    fn ignores_alternate_launch_types() {
        let entries = vec![
            entry(0, Some(&["windows"]), None, Some("option1"), None),
            entry(1, Some(&["windows"]), None, Some("server"), None),
        ];
        assert!(select_default_entry(&entries, &Target::WINDOWS_X64).is_none());
    }

    #[test]
    fn ignores_betakey_gated_entries() {
        let entries = vec![entry(0, Some(&["windows"]), None, None, Some("experimental"))];
        assert!(select_default_entry(&entries, &Target::WINDOWS_X64).is_none());
    }

    #[test]
    fn entry_with_no_oslist_at_all_is_treated_as_universal() {
        let entries = vec![entry(0, None, None, None, None)];
        let picked = select_default_entry(&entries, &Target::WINDOWS_X64).unwrap();
        assert_eq!(picked.index, 0);
    }

    #[test]
    fn lowest_index_wins_a_tie() {
        let entries = vec![
            entry(3, Some(&["windows"]), None, None, None),
            entry(1, Some(&["windows"]), None, None, None),
        ];
        let picked = select_default_entry(&entries, &Target::WINDOWS_X64).unwrap();
        assert_eq!(picked.index, 1);
    }

    #[test]
    fn no_candidates_returns_none() {
        let entries = vec![entry(0, Some(&["macos"]), None, None, None)];
        assert!(select_default_entry(&entries, &Target::WINDOWS_X64).is_none());
    }
}
