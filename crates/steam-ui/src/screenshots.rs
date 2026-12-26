//! F12 screenshot capture of the screen while a game runs. Windows only.
//!
//! On other systems [`maybe_capture`] does nothing, so the app compiles and
//! runs everywhere; the capture itself uses the Win32 GDI calls.

/// Check the F12 key and, when it was just pressed during a running game,
/// save a PNG of the screen in `Pictures\RustySteam\<app id>`. Returns the
/// app id and the path of the new file.
#[cfg(windows)]
pub fn maybe_capture(app_id: Option<u32>) -> Option<(u32, String)> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F12};

    static WAS_DOWN: AtomicBool = AtomicBool::new(false);

    let down = unsafe { GetAsyncKeyState(VK_F12 as i32) } < 0;
    let was = WAS_DOWN.swap(down, Ordering::Relaxed);
    if !down || was {
        return None;
    }
    let app_id = app_id?;
    capture_screen(app_id).map(|path| (app_id, path))
}

#[cfg(not(windows))]
pub fn maybe_capture(_app_id: Option<u32>) -> Option<(u32, String)> {
    None
}

#[cfg(windows)]
fn capture_screen(app_id: u32) -> Option<String> {
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC,
        SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, SRCCOPY,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    };

    // The virtual screen covers every monitor, not just the primary one
    // (SM_CXSCREEN/SM_CYSCREEN), so a fullscreen game on a secondary
    // monitor is captured instead of silently grabbing the wrong screen.
    // Its origin can be negative when a monitor sits left of or above the
    // primary one, so that origin is the BitBlt source point below, not (0, 0).
    let origin_x = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let origin_y = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let width = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
    let height = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };
    if width <= 0 || height <= 0 {
        return None;
    }
    let mut pixels = vec![0u8; (width as usize) * (height as usize) * 4];
    unsafe {
        let screen_dc = GetDC(std::ptr::null_mut());
        if screen_dc.is_null() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_null() {
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return None;
        }
        let bitmap = CreateCompatibleBitmap(screen_dc, width, height);
        if bitmap.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return None;
        }
        // A failed SelectObject returns NULL; only bit-blit when it worked.
        let old = SelectObject(mem_dc, bitmap);
        let copied = if old.is_null() {
            0
        } else {
            BitBlt(mem_dc, 0, 0, width, height, screen_dc, origin_x, origin_y, SRCCOPY | CAPTUREBLT)
        };
        // GetDIBits must not see the bitmap selected into a device context,
        // so put the old bitmap back first.
        if !old.is_null() {
            SelectObject(mem_dc, old);
        }
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let scanlines = if copied != 0 {
            GetDIBits(
                mem_dc,
                bitmap,
                0,
                height as u32,
                pixels.as_mut_ptr() as *mut _,
                &mut info,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };
        DeleteObject(bitmap);
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), screen_dc);
        if scanlines == 0 {
            return None;
        }
    }
    // GDI hands out BGRA; PNG wants RGBA.
    for chunk in pixels.chunks_exact_mut(4) {
        chunk.swap(0, 2);
        chunk[3] = 255;
    }
    let dir = steam_backend::screenshots_dir(app_id);
    std::fs::create_dir_all(&dir).ok()?;
    let since_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    // Milliseconds keep two captures in the same second apart.
    let path = dir.join(format!("screenshot_{}.png", since_epoch.as_millis()));
    let picture = image::RgbaImage::from_raw(width as u32, height as u32, pixels)?;
    picture.save_with_format(&path, image::ImageFormat::Png).ok()?;
    Some(path.to_string_lossy().into_owned())
}
