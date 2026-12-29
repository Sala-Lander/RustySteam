use std::collections::HashMap;
use std::path::{Path, PathBuf};

use steam_vdf::Vdf;

#[derive(Debug, Clone, PartialEq)]
pub struct InstalledOnDisk {
    pub install_dir: PathBuf,
    pub size_bytes: u64,

    pub name: String,
}

pub fn acf_path(base_dir: &Path, app_id: u32) -> PathBuf {
    base_dir.join(format!("appmanifest_{app_id}.acf"))
}

fn parse_size(vdf: &Vdf) -> u64 {
    vdf.get("SizeOnDisk")
        .and_then(Vdf::as_str)
        .and_then(|value| value.parse().ok())
        .unwrap_or(0)
}

pub fn read_installed(base_dir: &Path, app_id: u32) -> Option<InstalledOnDisk> {
    let text = std::fs::read_to_string(acf_path(base_dir, app_id)).ok()?;
    let (_, vdf) = steam_vdf::parse(&text).ok()?;
    let dir_name = vdf.get("installdir").and_then(Vdf::as_str)?;
    let install_dir = base_dir.join(dir_name);
    if !install_dir.is_dir() {
        return None;
    }
    let name = vdf.get("name").and_then(Vdf::as_str).unwrap_or("").to_string();
    Some(InstalledOnDisk {
        install_dir,
        size_bytes: parse_size(&vdf),
        name,
    })
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AcfDetails {

    pub build_id: u64,

    pub depots: Vec<(u32, u64)>,
}

pub fn read_acf_details(base_dir: &Path, app_id: u32) -> Option<AcfDetails> {
    let text = std::fs::read_to_string(acf_path(base_dir, app_id)).ok()?;
    let (_, vdf) = steam_vdf::parse(&text).ok()?;
    let build_id = vdf
        .get("buildid")
        .and_then(Vdf::as_str)
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let mut depots = Vec::new();
    if let Some(installed) = vdf.get("InstalledDepots").and_then(Vdf::as_obj) {
        for (key, value) in installed {
            let Ok(depot_id) = key.parse::<u32>() else {
                continue;
            };
            let Some(manifest_id) = value
                .get("manifest")
                .and_then(Vdf::as_str)
                .and_then(|value| value.parse::<u64>().ok())
            else {
                continue;
            };
            depots.push((depot_id, manifest_id));
        }
    }
    Some(AcfDetails { build_id, depots })
}

pub fn scan(base_dir: &Path) -> HashMap<u32, InstalledOnDisk> {
    let mut found = HashMap::new();
    let Ok(entries) = std::fs::read_dir(base_dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("acf") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let Some(id_text) = stem.strip_prefix("appmanifest_") else {
            continue;
        };
        let Ok(app_id) = id_text.parse::<u32>() else {
            continue;
        };
        if let Some(on_disk) = read_installed(base_dir, app_id) {
            found.insert(app_id, on_disk);
        }
    }
    found
}

pub(crate) fn steam_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut push = |path: PathBuf| {
        if path.is_dir() && !roots.iter().any(|existing| existing == &path) {
            roots.push(path);
        }
    };

    #[cfg(windows)]
    {
        if let Some(path) = windows_steam_path() {
            push(path);
        }
        for base in [
            std::env::var_os("ProgramFiles(x86)").map(|dir| PathBuf::from(dir).join("Steam")),
            std::env::var_os("ProgramFiles").map(|dir| PathBuf::from(dir).join("Steam")),
        ]
        .into_iter()
        .flatten()
        {
            push(base);
        }
        push(PathBuf::from(r"C:\Program Files (x86)\Steam"));
        push(PathBuf::from(r"C:\Program Files\Steam"));
    }

    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home = PathBuf::from(home);
        push(home.join(".steam").join("steam"));
        push(home.join(".local").join("share").join("Steam"));
        push(home.join(".var").join("app").join("com.valvesoftware.Steam").join(".local").join("share").join("Steam"));
        push(home.join("Library").join("Application Support").join("Steam"));
    }

    roots
}

#[cfg(windows)]
fn windows_steam_path() -> Option<PathBuf> {
    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(hkey: isize, subkey: *const u16, options: u32, sam: u32, result: *mut isize) -> i32;
        fn RegQueryValueExW(
            hkey: isize,
            value_name: *const u16,
            reserved: *const u32,
            kind: *mut u32,
            data: *mut u8,
            data_size: *mut u32,
        ) -> i32;
        fn RegCloseKey(hkey: isize) -> i32;
    }
    const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    const KEY_READ: u32 = 0x0020_0019;

    let subkey: Vec<u16> = "Software\\Valve\\Steam".encode_utf16().chain(std::iter::once(0)).collect();
    let value_name: Vec<u16> = "SteamPath".encode_utf16().chain(std::iter::once(0)).collect();
    let mut key: isize = 0;

    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return None;
        }
        let mut kind: u32 = 0;
        let mut size: u32 = 0;
        let mut status = RegQueryValueExW(key, value_name.as_ptr(), std::ptr::null(), &mut kind, std::ptr::null_mut(), &mut size);
        if status != 0 || size == 0 {
            RegCloseKey(key);
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2) + 1];
        let mut read = (buf.len() * 2) as u32;
        status = RegQueryValueExW(
            key,
            value_name.as_ptr(),
            std::ptr::null(),
            &mut kind,
            buf.as_mut_ptr() as *mut u8,
            &mut read,
        );
        RegCloseKey(key);
        if status != 0 {
            return None;
        }
        let chars = (read as usize / 2).min(buf.len());
        let end = buf[..chars].iter().position(|c| *c == 0).unwrap_or(chars);
        let text = String::from_utf16_lossy(&buf[..end]);
        let path = PathBuf::from(text.trim());
        if path.as_os_str().is_empty() {
            None
        } else {
            Some(path)
        }
    }
}

fn steam_library_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut push = |path: PathBuf| {
        if path.is_dir() && !dirs.iter().any(|existing| existing == &path) {
            dirs.push(path);
        }
    };
    for root in steam_roots() {
        let steamapps = root.join("steamapps");
        push(steamapps.clone());
        let Ok(text) = std::fs::read_to_string(steamapps.join("libraryfolders.vdf")) else {
            continue;
        };
        let Ok((_, vdf)) = steam_vdf::parse(&text) else {
            continue;
        };
        let Some(entries) = vdf.as_obj() else {
            continue;
        };
        for (_, value) in entries {
            let path = value
                .get("path")
                .and_then(Vdf::as_str)
                .or_else(|| value.as_str());
            let Some(path) = path else {
                continue;
            };
            let path = PathBuf::from(path.trim());
            if !path.as_os_str().is_empty() && path.is_absolute() {
                push(path.join("steamapps"));
            }
        }
    }
    dirs
}

fn read_steam_installed(steamapps: &Path, app_id: u32) -> Option<InstalledOnDisk> {
    let text = std::fs::read_to_string(acf_path(steamapps, app_id)).ok()?;
    let (_, vdf) = steam_vdf::parse(&text).ok()?;
    let flags = vdf
        .get("StateFlags")
        .and_then(Vdf::as_str)
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(4);
    if flags & 4 == 0 {
        return None;
    }
    let dir_name = vdf.get("installdir").and_then(Vdf::as_str)?;
    let install_dir = steamapps.join("common").join(dir_name);
    if !install_dir.is_dir() {
        return None;
    }
    let name = vdf.get("name").and_then(Vdf::as_str).unwrap_or("").to_string();
    Some(InstalledOnDisk {
        install_dir,
        size_bytes: parse_size(&vdf),
        name,
    })
}

pub fn scan_steam_client() -> HashMap<u32, InstalledOnDisk> {
    let mut found = HashMap::new();
    for steamapps in steam_library_dirs() {
        let Ok(entries) = std::fs::read_dir(&steamapps) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("acf") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            let Some(id_text) = stem.strip_prefix("appmanifest_") else {
                continue;
            };
            let Ok(app_id) = id_text.parse::<u32>() else {
                continue;
            };
            if let Some(on_disk) = read_steam_installed(&steamapps, app_id) {
                found.entry(app_id).or_insert(on_disk);
            }
        }
    }
    found
}

pub fn scan_all(base_dir: &Path) -> HashMap<u32, InstalledOnDisk> {
    let mut found = scan(base_dir);
    for (app_id, on_disk) in scan_steam_client() {
        found.entry(app_id).or_insert(on_disk);
    }
    found
}

pub fn uses_steam_api(install_dir: &Path) -> bool {
    fn is_steam_api(name: &str) -> bool {
        name.eq_ignore_ascii_case("steam_api64.dll") || name.eq_ignore_ascii_case("steam_api.dll")
    }
    const MAX_DEPTH: usize = 4;
    const MAX_ENTRIES: usize = 4000;
    let mut stack = vec![(install_dir.to_path_buf(), 0usize)];
    let mut seen = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                return false;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if kind.is_file() && is_steam_api(name) {
                return true;
            }
            if kind.is_dir() && depth < MAX_DEPTH {

                let lower = name.to_ascii_lowercase();
                if matches!(lower.as_str(), "_commonredist" | "redist" | "directx" | "dotnet") {
                    continue;
                }
                stack.push((entry.path(), depth + 1));
            }
        }
    }
    false
}

pub fn steam_installed_in_client(app_id: u32) -> Option<PathBuf> {
    for steamapps in steam_library_dirs() {
        if let Some(on_disk) = read_steam_installed(&steamapps, app_id) {
            return Some(on_disk.install_dir);
        }
    }
    None
}

pub fn is_steam_client_install(app_id: u32, install_dir: &Path) -> bool {
    let Some(steam_dir) = steam_installed_in_client(app_id) else {
        return false;
    };
    if steam_dir == install_dir {
        return true;
    }
    match (steam_dir.canonicalize(), install_dir.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn steam_client_exe() -> Option<PathBuf> {
    for root in steam_roots() {
        for name in ["steam.exe", "steam"] {
            let exe = root.join(name);
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

pub fn launch_via_steam(app_id: u32) -> Result<(), String> {
    let Some(exe) = steam_client_exe() else {
        return Err("The official Steam client is not installed on this PC.".to_string());
    };
    if steam_installed_in_client(app_id).is_none() {
        return Err(
            "Steam does not have this game installed. Install it in Steam first; Steam needs its own copy to play online, use invites and pass anti-cheat."
                .to_string(),
        );
    }
    let mut command = std::process::Command::new(&exe);
    command
        .arg("-applaunch")
        .arg(app_id.to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not start the Steam client: {error}"))
}

pub fn remove_install(base_dir: &Path, app_id: u32, install_dir: Option<&Path>) -> Result<(), String> {
    if let Some(dir) = install_dir {
        match std::fs::remove_dir_all(dir) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("Could not remove {}: {error}", dir.display())),
        }
    }
    let manifest_dir = install_dir.and_then(Path::parent).unwrap_or(base_dir);
    let acf = acf_path(manifest_dir, app_id);
    match std::fs::remove_file(&acf) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("Could not remove {}: {error}", acf.display())),
    }
    Ok(())
}

fn folder_belongs_to(dir: &Path, base_dir: &Path, app_id: u32) -> bool {
    let state = std::fs::read_to_string(dir.join(".rustysteam-state.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
    if let Some(state) = state {
        if let Some(depots) = state.get("depots").and_then(|value| value.as_object()) {
            if depots
                .values()
                .any(|depot| depot.get("app_id").and_then(|id| id.as_u64()) == Some(app_id as u64))
            {
                return true;
            }
        }
    }
    let Some(dir_name) = dir.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    std::fs::read_to_string(acf_path(base_dir, app_id))
        .ok()
        .and_then(|text| steam_vdf::parse(&text).ok())
        .map(|(_, vdf)| {
            vdf.get("installdir")
                .and_then(Vdf::as_str)
                .is_some_and(|installed| installed.eq_ignore_ascii_case(dir_name))
        })
        .unwrap_or(false)
}

pub fn unique_game_dir_name(base_dir: &Path, name: &str, app_id: u32) -> String {
    let plain = game_dir_name(name, app_id);
    let dir = base_dir.join(&plain);
    if !dir.exists() || folder_belongs_to(&dir, base_dir, app_id) {
        return plain;
    }
    format!("{plain} ({app_id})")
}

pub fn game_dir_name(name: &str, app_id: u32) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.').trim();
    if trimmed.is_empty() {
        format!("App {app_id}")
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_game_folder_names() {
        assert_eq!(game_dir_name("Half-Life 2", 220), "Half-Life 2");
        assert_eq!(game_dir_name("A/B:C*?", 10), "A_B_C__");
        assert_eq!(game_dir_name("   ", 10), "App 10");
    }

    #[test]
    fn same_game_name_gets_a_separate_folder_for_another_app() {
        let dir = std::env::temp_dir().join(format!("rustysteam-test-unique-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Duplicate")).unwrap();
        std::fs::write(
            dir.join("Duplicate").join(".rustysteam-state.json"),
            r#"{"depots":{"10":{"app_id":1,"manifest_id":5,"install_dir":"/tmp/x"}}}"#,
        )
        .unwrap();

        assert_eq!(unique_game_dir_name(&dir, "Duplicate", 1), "Duplicate");
        assert_eq!(unique_game_dir_name(&dir, "Duplicate", 2), "Duplicate (2)");
        assert_eq!(unique_game_dir_name(&dir, "Fresh", 3), "Fresh");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scans_manifests_and_ignores_dead_ones() {
        let dir = std::env::temp_dir().join(format!("rustysteam-test-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Helltaker")).unwrap();
        let acf = dir.join("appmanifest_1289310.acf");
        std::fs::write(
            &acf,
            "\"AppState\"\n{\n\t\"appid\"\t\t\"1289310\"\n\t\"installdir\"\t\t\"Helltaker\"\n\t\"SizeOnDisk\"\t\t\"68000000\"\n}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("appmanifest_440.acf"),
            "\"AppState\"\n{\n\t\"appid\"\t\t\"440\"\n\t\"installdir\"\t\t\"TF2\"\n}\n",
        )
        .unwrap();

        let found = scan(&dir);
        assert_eq!(found.len(), 1);
        let entry = &found[&1289310];
        assert_eq!(entry.install_dir, dir.join("Helltaker"));
        assert_eq!(entry.size_bytes, 68_000_000);

        remove_install(&dir, 1289310, Some(&entry.install_dir)).unwrap();
        assert!(!acf.exists());
        assert!(!dir.join("Helltaker").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_build_id_and_installed_depots_from_an_acf() {
        let dir = std::env::temp_dir().join(format!("rustysteam-test-acfdetails-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            acf_path(&dir, 440),
            "\"AppState\"\n{\n\t\"appid\"\t\t\"440\"\n\t\"buildid\"\t\t\"12345\"\n\t\"InstalledDepots\"\n\t{\n\t\t\"441\"\n\t\t{\n\t\t\t\"manifest\"\t\t\"777\"\n\t\t\t\"size\"\t\t\"1000\"\n\t\t}\n\t\t\"442\"\n\t\t{\n\t\t\t\"manifest\"\t\t\"888\"\n\t\t\t\"size\"\t\t\"2000\"\n\t\t}\n\t}\n}\n",
        )
        .unwrap();
        let details = read_acf_details(&dir, 440).unwrap();
        assert_eq!(details.build_id, 12345);
        let mut depots = details.depots.clone();
        depots.sort();
        assert_eq!(depots, vec![(441, 777), (442, 888)]);
        assert!(read_acf_details(&dir, 999).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_steam_api_library_in_a_game_folder() {
        let dir = std::env::temp_dir().join(format!("rustysteam-test-steamapi-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Binaries").join("Win64")).unwrap();
        std::fs::write(dir.join("Binaries").join("Win64").join("steam_api64.dll"), b"x").unwrap();
        assert!(uses_steam_api(&dir));
        let _ = std::fs::remove_dir_all(dir.join("Binaries"));
        std::fs::create_dir_all(dir.join("game")).unwrap();
        std::fs::write(dir.join("game").join("readme.txt"), b"x").unwrap();
        assert!(!uses_steam_api(&dir.join("game")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_an_official_steam_manifest() {
        let steamapps = std::env::temp_dir().join(format!("rustysteam-test-steamapps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&steamapps);
        std::fs::create_dir_all(steamapps.join("common").join("Helltaker")).unwrap();
        std::fs::write(
            acf_path(&steamapps, 1289310),
            "\"AppState\"\n{\n\t\"appid\"\t\t\"1289310\"\n\t\"name\"\t\t\"Helltaker\"\n\t\"installdir\"\t\t\"Helltaker\"\n\t\"StateFlags\"\t\t\"4\"\n\t\"SizeOnDisk\"\t\t\"123456\"\n}\n",
        )
        .unwrap();

        std::fs::create_dir_all(steamapps.join("common").join("Half-Life")).unwrap();
        std::fs::write(
            acf_path(&steamapps, 70),
            "\"AppState\"\n{\n\t\"appid\"\t\t\"70\"\n\t\"name\"\t\t\"Half-Life\"\n\t\"installdir\"\t\t\"Half-Life\"\n\t\"StateFlags\"\t\t\"2\"\n\t\"SizeOnDisk\"\t\t\"1000\"\n}\n",
        )
        .unwrap();

        let found = read_steam_installed(&steamapps, 1289310).unwrap();
        assert_eq!(found.name, "Helltaker");
        assert_eq!(found.install_dir, steamapps.join("common").join("Helltaker"));
        assert_eq!(found.size_bytes, 123_456);
        assert!(read_steam_installed(&steamapps, 70).is_none());
        let _ = std::fs::remove_dir_all(&steamapps);
    }
}
