//! Friendly error texts for downloads, updates and game launches.
//!
//! Raw errors from the operating system, the CDN client and the launcher are
//! often one line of jargon ("os error 112"). These helpers keep the useful
//! part, explain what happened and say what the user can do.

/// Turn a download, update or file-check error into a clear message.
pub fn download_error(message: &str) -> String {
    let cleaned = message.trim();
    let cleaned = cleaned.strip_prefix("Download failed:").map(str::trim).unwrap_or(cleaned);
    let lower = cleaned.to_ascii_lowercase();
    let has = |needle: &str| lower.contains(needle);

    if has("no space left") || has("os error 112") || has("disk full") || has("not enough space") || has("not enough disk") {
        return "There is not enough free disk space. Free up space on the drive and try again.".to_string();
    }
    if has("os error 5")
        || has("os error 13")
        || has("access is denied")
        || has("access denied")
        || has("permission denied")
        || has("operation not permitted")
    {
        return "Windows denied access to the install folder. Close the game, or pick another install folder in Settings and try again.".to_string();
    }
    if has("os error 32") || has("being used by another process") || has("sharing violation") || has("os error 33") {
        return "A file in the game folder is in use. Close the game and other programs that use it, then try again.".to_string();
    }
    if has("os error 2") || has("os error 3") || has("cannot find the path") || has("cannot find the file") || has("no such file") {
        return "A folder or file of the game is missing. Check the install folder in Settings and try again.".to_string();
    }
    // These already say what is wrong in plain words.
    if has("steam refused")
        || has("no downloadable content")
        || has("no download server")
        || has("could not load the game info")
        || has("not enough free disk space")
    {
        return cleaned.to_string();
    }
    if has("http 403") || has("http 401") || has("http 429") || has("http 500") || has("http 502") || has("http 503") {
        return "The download server refused the request. Wait a moment and try again.".to_string();
    }
    if has("timed out")
        || has("timeout")
        || has("error sending request")
        || has("connection")
        || has("connect")
        || has("dns")
        || has("failed to lookup")
        || has("network")
        || has("unexpected eof")
    {
        return "The connection to the download server failed. Check your internet and try again.".to_string();
    }
    if has("corrupt")
        || has("checksum")
        || has("adler")
        || has("hash mismatch")
        || has("verification failed")
        || has("damaged")
        || has("decompress")
    {
        return "A downloaded file was damaged. Try again; RustySteam fetches the broken part again.".to_string();
    }
    if cleaned.is_empty() {
        return "The download did not finish. Try again.".to_string();
    }
    format!("The download did not finish: {cleaned}")
}

/// Turn a launch error into a clear message.
pub fn launch_error(message: &str) -> String {
    let cleaned = message.trim();
    let cleaned = cleaned
        .strip_prefix("Could not start the game:")
        .map(str::trim)
        .unwrap_or(cleaned);
    let lower = cleaned.to_ascii_lowercase();
    let has = |needle: &str| lower.contains(needle);

    // Friendly messages made by the backend itself stay as they are.
    if has("install the game first") || has("stop the game first") || has("not installed") {
        return cleaned.to_string();
    }
    if has("no config.launch entries") {
        return "This app has no start program. It may be a soundtrack, a tool or a DLC, not a game.".to_string();
    }
    if has("none matched") {
        return "This game has no start program for Windows. It may only run on another system.".to_string();
    }
    if has("is unsafe") || has("outside the game folder") {
        return "The game's start program points outside the game folder. The install may be broken. Check the files or install the game again.".to_string();
    }
    if has("os error 740") || has("elevation") || has("requires administrator") || has("requires elevation") {
        return "This game needs administrator rights. Start RustySteam as administrator, or use Launch via Steam.".to_string();
    }
    if has("os error 5") || has("access is denied") || has("access denied") || has("os error 13") || has("permission denied") {
        return "Windows denied access to the game program. Close other programs or check your antivirus, then try again.".to_string();
    }
    if has("os error 193") || has("not a valid win32 application") || has("exec format error") {
        return "The game program is not a valid Windows program. Check the files or use the official Steam client.".to_string();
    }
    if has("os error 2")
        || has("os error 3")
        || has("os error 267")
        || has("directory name is invalid")
        || has("cannot find the file")
        || has("cannot find the path")
        || has("no such file")
        || has("not found")
    {
        return "The game program could not be found. The install may be incomplete. Check the files or install the game again.".to_string();
    }
    if has("os error 32") || has("being used by another process") || has("sharing violation") {
        return "Another program is using the game program. Close it and try again.".to_string();
    }
    if has("missing dll") || has("dll not found") || has("os error 126") {
        return "A Windows DLL that the game needs is missing. Install the Microsoft Visual C++ Redistributable, or use Launch via Steam.".to_string();
    }
    if cleaned.is_empty() {
        return "The game could not start. Try again.".to_string();
    }
    format!("The game could not start: {cleaned}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_errors_explain_common_problems() {
        assert!(download_error("Download failed: No space left on device (os error 28)").contains("not enough free disk space"));
        assert!(download_error("Could not create the game folder: Access is denied. (os error 5)").contains("denied access"));
        assert!(download_error("Download failed: The process cannot access the file (os error 32)").contains("in use"));
        assert!(download_error("Download failed: error sending request for url").contains("connection"));
        assert!(download_error("Download failed: chunk hash mismatch").contains("damaged"));
        assert_eq!(
            download_error("Steam refused the depot key. Add the game to your library on Steam first, then try again."),
            "Steam refused the depot key. Add the game to your library on Steam first, then try again."
        );
        assert_eq!(download_error(""), "The download did not finish. Try again.");
    }

    #[test]
    fn launch_errors_explain_common_problems() {
        assert!(launch_error("Could not start the game: app 1 has no config.launch entries at all").contains("no start program"));
        assert!(launch_error("Could not start the game: ... but none matched windows").contains("no start program for Windows"));
        assert!(launch_error("Could not start the game: The system cannot find the file specified. (os error 2)").contains("could not be found"));
        assert!(launch_error("Access is denied. (os error 5)").contains("denied access"));
        assert!(launch_error("os error 740: The requested operation requires elevation").contains("administrator"));
        assert!(launch_error("Install the game first.").eq("Install the game first."));
    }
}
