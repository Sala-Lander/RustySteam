pub const FLAG_USER_CONFIG: u32 = 1;
pub const FLAG_VERSIONED_USER_CONFIG: u32 = 2;
pub const FLAG_ENCRYPTED: u32 = 4;
pub const FLAG_READ_ONLY: u32 = 8;
pub const FLAG_HIDDEN: u32 = 16;
pub const FLAG_EXECUTABLE: u32 = 32;
pub const FLAG_DIRECTORY: u32 = 64;
pub const FLAG_CUSTOM_EXECUTABLE: u32 = 128;
pub const FLAG_INSTALL_SCRIPT: u32 = 256;

pub const FLAG_SYMLINK: u32 = 512;

pub fn is_directory(flags: u32) -> bool {
    flags & FLAG_DIRECTORY != 0
}

pub fn is_symlink(flags: u32, linktarget: Option<&str>) -> bool {
    flags & FLAG_SYMLINK != 0 || linktarget.is_some_and(|t| !t.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_flag_detected() {
        assert!(is_directory(FLAG_DIRECTORY));
        assert!(is_directory(FLAG_DIRECTORY | FLAG_HIDDEN));
        assert!(!is_directory(FLAG_HIDDEN));
    }

    #[test]
    fn symlink_detected_via_flag_or_linktarget() {
        assert!(is_symlink(FLAG_SYMLINK, None));
        assert!(is_symlink(0, Some("bin/real.dll")));
        assert!(!is_symlink(0, None));
        assert!(!is_symlink(0, Some("")));
    }
}
