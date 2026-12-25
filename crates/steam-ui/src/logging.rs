//! Error log of the app: `%LOCALAPPDATA%\RustySteam\logs\rustysteam.log`
//! (on other systems `~/.cache/RustySteam/logs/rustysteam.log`).
//!
//! A crash (panic) writes the message, the place in the code and a backtrace
//! to this file, so a user can attach it to a bug report. The log is rotated
//! to `rustysteam.old.log` when it grows past 2 MB.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;
static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Folder with the app's own files: `%LOCALAPPDATA%\RustySteam` on Windows,
/// `~/.cache/RustySteam` elsewhere.
fn config_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .filter(|value| !value.trim().is_empty())
                .map(|home| PathBuf::from(home).join(".cache"))
        })
        .unwrap_or_else(std::env::temp_dir);
    base.join("RustySteam")
}

/// Folder of the log files.
pub fn log_dir() -> PathBuf {
    config_dir().join("logs")
}

/// Path of the current log file.
pub fn log_file() -> PathBuf {
    log_dir().join("rustysteam.log")
}

/// Write one line (or a block of lines) to the log file. Never fails the app:
/// when the file cannot be written, the line is dropped.
pub fn log_line(message: &str) {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let dir = log_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = log_file();
    if std::fs::metadata(&path).map(|meta| meta.len() > MAX_LOG_BYTES).unwrap_or(false) {
        let old = dir.join("rustysteam.old.log");
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(&path, &old);
    }
    let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else {
        return;
    };
    for line in message.lines() {
        let _ = writeln!(file, "{} {line}", timestamp());
    }
    let _ = file.flush();
}

/// Install the crash hook and write the first line of the log.
pub fn init() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .map(|text| text.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic".to_string());
        let place = info
            .location()
            .map(|location| format!("{}:{}:{}", location.file(), location.line(), location.column()))
            .unwrap_or_else(|| "unknown place".to_string());
        let backtrace = std::backtrace::Backtrace::force_capture();
        log_line(&format!("PANIC at {place}: {payload}\n{backtrace}"));
        previous(info);
    }));
    log_line(&format!(
        "RustySteam {} started on {} {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
}

fn timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Days since 1970-01-01 as a UTC date (year, month, day).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::civil_from_days;

    #[test]
    fn dates_are_utc_calendar_days() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        // 2026-12-25 is day 20812 since 1970-01-01.
        assert_eq!(civil_from_days(20_812), (2026, 12, 25));
    }
}
