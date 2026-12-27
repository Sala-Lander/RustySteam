//! Renders a Steam QR sign-in URL into an RGBA image Iced can display.
//!
//! The `qrcode` crate only builds the light/dark module matrix; the pixel
//! buffer below is rasterized by hand (each module as a solid block, with a
//! quiet-zone border) instead of pulling in the crate's own `image` feature,
//! which would need to agree with the `image` crate version already pinned
//! for screenshot capture (`screenshots.rs`).

use iced::widget::image::Handle;
use qrcode::types::Color as Module;
use qrcode::QrCode;

/// Pixels per QR module.
const MODULE_SIZE: u32 = 8;
/// Quiet zone around the code, in modules - the spec asks for at least 4.
const QUIET_ZONE: u32 = 4;

/// Render `url` as a QR code image, or `None` if it is too long or otherwise
/// invalid to encode (the login screen falls back to showing the raw link).
pub fn render(url: &str) -> Option<Handle> {
    let code = QrCode::new(url.as_bytes()).ok()?;
    let modules = code.width() as u32;
    let colors = code.to_colors();

    let side_modules = modules + QUIET_ZONE * 2;
    let side = side_modules * MODULE_SIZE;
    let mut buffer = vec![0xFFu8; (side * side * 4) as usize];

    for y in 0..modules {
        for x in 0..modules {
            if colors[(y * modules + x) as usize] == Module::Dark {
                let px = (x + QUIET_ZONE) * MODULE_SIZE;
                let py = (y + QUIET_ZONE) * MODULE_SIZE;
                for dy in 0..MODULE_SIZE {
                    for dx in 0..MODULE_SIZE {
                        let offset = (((py + dy) * side + (px + dx)) * 4) as usize;
                        buffer[offset] = 0;
                        buffer[offset + 1] = 0;
                        buffer[offset + 2] = 0;
                        buffer[offset + 3] = 255;
                    }
                }
            }
        }
    }

    Some(Handle::from_rgba(side, side, buffer))
}
