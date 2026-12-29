use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::logging;

const MAX_LOG_PART: usize = 2 * 1024 * 1024;

pub fn export(state_json: &str) -> Result<PathBuf, String> {
    let path = output_path()?;
    let file = std::fs::File::create(&path).map_err(|error| format!("Could not create the zip: {error}"))?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let info = format!(
        "RustySteam {}\nOS: {} {}\nLogs: {}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        logging::log_files().len()
    );
    write_entry(&mut zip, "info.txt", info.as_bytes(), options)?;
    write_entry(&mut zip, "state.json", state_json.as_bytes(), options)?;

    for log in logging::log_files() {
        let name = log
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "rustysteam.log".to_string());
        let Ok(bytes) = std::fs::read(&log) else {
            continue;
        };

        let part = if bytes.len() > MAX_LOG_PART {
            &bytes[bytes.len() - MAX_LOG_PART..]
        } else {
            &bytes[..]
        };
        write_entry(&mut zip, &format!("logs/{name}"), part, options)?;
    }

    zip.finish().map_err(|error| format!("Could not finish the zip: {error}"))?;
    Ok(path)
}

fn write_entry(
    zip: &mut zip::ZipWriter<std::fs::File>,
    name: &str,
    data: &[u8],
    options: zip::write::SimpleFileOptions,
) -> Result<(), String> {
    zip.start_file(name, options)
        .map_err(|error| format!("Could not add {name} to the zip: {error}"))?;
    zip.write_all(data)
        .map_err(|error| format!("Could not write {name} into the zip: {error}"))
}

fn output_path() -> Result<PathBuf, String> {
    let base = download_dir().unwrap_or_else(|| logging::log_dir().parent().map(Path::to_path_buf).unwrap_or_else(std::env::temp_dir));
    if std::fs::create_dir_all(&base).is_err() && !base.exists() {
        return Err("The diagnostics folder could not be created.".to_string());
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    Ok(base.join(format!("RustySteam-diagnostics-{secs}.zip")))
}

fn download_dir() -> Option<PathBuf> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
        .filter(|value| !value.trim().is_empty())?;
    let dir = PathBuf::from(home).join("Downloads");
    dir.is_dir().then_some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_writes_state_and_info_into_a_zip() {

        let state = r#"{"signed_in":false}"#;
        let path = export(state).expect("export should write a zip");
        let file = std::fs::File::open(&path).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        assert!(archive.by_name("info.txt").is_ok());
        let mut text = String::new();
        std::io::Read::read_to_string(&mut archive.by_name("state.json").unwrap(), &mut text).unwrap();
        assert_eq!(text, state);
        let _ = std::fs::remove_file(&path);
    }
}
