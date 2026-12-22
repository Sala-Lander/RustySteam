//! The UI's view of the shared data model: the types the backend bridge
//! speaks in (re-exported so the screens keep importing everything from
//! `crate::data::model`) plus the number/byte formatting helpers.

pub use steam_backend::{Account, AppId, CompletedItem, Game, InstallStatus, LibrarySnapshot, Progress};

use steam_backend::bytes_as_mb;

// -- formatting helpers -------------------------------------------------------

/// Formats a number with `digits` decimals.
pub fn fmt_num(value: f32, digits: usize) -> String {
    format!("{:.*}", digits, value)
}

/// "9420 MB" -> "9.2 GB"; smaller sizes stay in MB.
pub fn fmt_mb(mb: f32) -> String {
    if mb >= 1024.0 {
        format!("{} GB", fmt_num(mb / 1024.0, 1))
    } else {
        format!("{} MB", mb.max(0.0).round() as u64)
    }
}

/// Server/app version of [`fmt_mb`] for byte counts.
pub fn fmt_bytes_mb(bytes: u64) -> String {
    fmt_mb(bytes_as_mb(bytes))
}

/// The metrics line under a download bar, e.g.
/// "8.4 GB of 9.2 GB · 126.7 MB/s · 6 s left".
pub fn metrics_text(progress: &Progress, size_label: &str, paused: bool) -> String {
    if progress.bytes_total == 0 {
        if paused {
            return "Preparing download… · Paused".to_string();
        }
        return "Preparing download…".to_string();
    }
    let done = fmt_bytes_mb(progress.bytes_done);
    if paused {
        return format!("{done} of {size_label} · Paused");
    }
    let speed = bytes_as_mb(progress.bytes_per_sec);
    let remaining_bytes = progress.bytes_total.saturating_sub(progress.bytes_done);
    let remaining_mb = bytes_as_mb(remaining_bytes);
    let rest_secs = if speed > 0.05 { remaining_mb / speed } else { 0.0 };
    let rest = if rest_secs < 60.0 {
        format!("{} s left", (rest_secs.ceil() as u64).max(1))
    } else {
        let total = rest_secs.round() as u64;
        format!("{} min {} s left", total / 60, total % 60)
    };
    format!("{done} of {size_label} · {} MB/s · {rest}", fmt_num(speed, 1))
}
