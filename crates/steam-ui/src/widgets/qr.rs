//! Draws a QR code on a canvas. The modules come from the `qrcode` crate;
//! this widget only paints them (dark modules on a white square with a
//! quiet zone), so the login screen can show Steam's QR sign-in link.

use iced::widget::canvas::{self, Canvas, Frame, Geometry};
use iced::{mouse, Color, Element, Length, Point, Rectangle, Renderer, Size, Theme};

use crate::theme;

/// The QR code of one text, ready to draw.
pub struct QrCodeView {
    modules: Vec<bool>,
    side: usize,
    cell: f32,
}

impl QrCodeView {
    /// Build the QR code of `data` that fits in a `size` x `size` square.
    /// Returns `None` when the text is too long for a QR code.
    pub fn new(data: &str, size: f32) -> Option<Self> {
        let code = qrcode::QrCode::new(data.as_bytes()).ok()?;
        let side = code.width();
        let modules = code
            .to_colors()
            .into_iter()
            .map(|color| color == qrcode::Color::Dark)
            .collect();
        // Four light modules on every side, as the QR standard asks.
        let total = (side + 8) as f32;
        Some(Self {
            modules,
            side,
            cell: size / total,
        })
    }

    /// The widget: a square of `size` px.
    pub fn view<'a, M: 'a>(self, size: f32) -> Element<'a, M> {
        Canvas::new(self)
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .into()
    }

    /// Number of modules on one side (without the quiet zone). Used by tests.
    #[cfg(test)]
    pub fn side(&self) -> usize {
        self.side
    }
}

impl<Message> canvas::Program<Message> for QrCodeView {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), Color::WHITE);
        let offset = self.cell * 4.0;
        let dark = theme::hex(0x101014);
        for y in 0..self.side {
            for x in 0..self.side {
                if self.modules.get(y * self.side + x).copied().unwrap_or(false) {
                    // A tiny overlap keeps the modules one solid shape.
                    frame.fill_rectangle(
                        Point::new(offset + x as f32 * self.cell, offset + y as f32 * self.cell),
                        Size::new(self.cell + 0.4, self.cell + 0.4),
                        dark,
                    );
                }
            }
        }
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_a_qr_code_for_a_challenge_url() {
        let view = QrCodeView::new("https://s.team/q/1/1234567890", 240.0).unwrap();
        // Version 1 QR codes have 21 modules on a side.
        assert!(view.side() >= 21);
        assert_eq!(view.modules.len(), view.side() * view.side());
        assert!(view.modules.iter().any(|dark| *dark));
    }

    #[test]
    fn a_different_link_gives_a_different_code() {
        let first = QrCodeView::new("https://s.team/q/1/1111", 240.0).unwrap();
        let second = QrCodeView::new("https://s.team/q/1/2222", 240.0).unwrap();
        assert_ne!(first.modules, second.modules);
    }

    #[test]
    fn rejects_text_that_does_not_fit() {
        let long = "x".repeat(10_000);
        assert!(QrCodeView::new(&long, 240.0).is_none());
    }
}
