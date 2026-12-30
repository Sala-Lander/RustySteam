#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskSpace {
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub used_bytes: u64,

    pub label: String,
}

pub fn space_for(path: &str) -> Option<DiskSpace> {
    let mut probe = std::path::PathBuf::from(path.trim());
    if probe.as_os_str().is_empty() {
        return None;
    }
    while !probe.exists() {
        if !probe.pop() {
            break;
        }
    }
    let target = if probe.exists() {
        probe
    } else {

        return root_space_for(path);
    };
    raw_space(&target)
}

fn root_space_for(path: &str) -> Option<DiskSpace> {
    #[cfg(windows)]
    {
        let trimmed = path.trim();
        let bytes = trimmed.as_bytes();
        if bytes.len() >= 2 && bytes[1] == b':' {
            let root = format!("{}\\", &trimmed[..2]);
            return raw_space(std::path::Path::new(&root));
        }
        None
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        raw_space(std::path::Path::new("/"))
    }
}

fn label_for(path: &std::path::Path) -> String {
    let text = path.to_string_lossy();
    #[cfg(windows)]
    {
        let bytes = text.as_bytes();
        if bytes.len() >= 2 && bytes[1] == b':' {
            return text[..2].to_string();
        }
        if let Some(rest) = text.strip_prefix("\\\\") {

            let mut parts = rest.split('\\');
            if let (Some(server), Some(share)) = (parts.next(), parts.next()) {
                return format!("\\\\{server}\\{share}");
            }
        }
        text.into_owned()
    }
    #[cfg(not(windows))]
    {
        text.into_owned()
    }
}

#[cfg(windows)]
fn raw_space(path: &std::path::Path) -> Option<DiskSpace> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(
            directory_name: *const u16,
            free_bytes_available: *mut u64,
            total_number_of_bytes: *mut u64,
            total_number_of_free_bytes: *mut u64,
        ) -> i32;
    }

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut available: u64 = 0;
    let mut total: u64 = 0;
    let mut free: u64 = 0;

    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut available, &mut total, &mut free) };
    if ok == 0 || total == 0 {
        return None;
    }
    Some(DiskSpace {
        free_bytes: available,
        total_bytes: total,
        used_bytes: total.saturating_sub(free),
        label: label_for(path),
    })
}

#[cfg(unix)]
fn raw_space(path: &std::path::Path) -> Option<DiskSpace> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `raw` is zero-initialized and `libc::statvfs` fills it in; the
    // buffer and its layout come from the `libc` crate, which is correct for
    // whatever platform we're compiling for (the previous hand-rolled
    // `extern "C"` binding hardcoded `*const i8` for the path, which doesn't
    // even compile on targets where `c_char` is unsigned, like aarch64 Linux,
    // and reinterpreted the struct as a flat `[u64; 64]`, which only happened
    // to line up with glibc's x86_64/aarch64 field layout).
    let mut raw: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut raw) };
    if rc != 0 {
        return None;
    }
    let frsize = if raw.f_frsize > 0 {
        raw.f_frsize as u64
    } else {
        raw.f_bsize as u64
    };
    let total = (raw.f_blocks as u64).saturating_mul(frsize);
    let free = (raw.f_bavail as u64).saturating_mul(frsize);
    if total == 0 {
        return None;
    }
    Some(DiskSpace {
        free_bytes: free,
        total_bytes: total,
        used_bytes: total.saturating_sub((raw.f_bfree as u64).saturating_mul(frsize)),
        label: label_for(path),
    })
}

#[cfg(not(any(windows, unix)))]
fn raw_space(_path: &std::path::Path) -> Option<DiskSpace> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_space_for_existing_folder() {
        let space = space_for(".").expect("current folder should report disk space");
        assert!(space.total_bytes > 0);
        assert!(space.free_bytes <= space.total_bytes);
        assert!(space.used_bytes <= space.total_bytes);
    }
}
