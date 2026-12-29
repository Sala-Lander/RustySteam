use iced::widget::image::Handle;
use qrcode::types::Color as Module;
use qrcode::QrCode;

const MODULE_SIZE: u32 = 8;

const QUIET_ZONE: u32 = 4;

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
