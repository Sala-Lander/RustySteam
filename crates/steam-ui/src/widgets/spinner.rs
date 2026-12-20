//! A small continuously-rotating indicator, for the login screen's
//! "Verbinden met Steam..." step and any other "busy, no known progress"
//! moment - the mock-up's own `.spinner` (a CSS `@keyframes spin` ring
//! with one brighter arc chasing around it). Same `theme::elapsed()`-driven
//! canvas approach as `wave_progress`; see that module's doc comment for
//! why there's no `Cache` reuse across frames.
//!
//! Drawn as a faint full ring plus a short comet-trail of dots (rather
//! than a true stroked arc) so it only needs `Path::circle` - no
//! dependency on the canvas crate's arc-segment path-builder shape.

use iced::widget::canvas::{self, Canvas, Path, Stroke};
use iced::{mouse, Color, Element, Length, Point, Rectangle, Renderer, Theme};

use crate::theme;

#[derive(Debug, Clone, Copy)]
pub struct Spinner {
    size: f32,
    color: Color,
}

impl Spinner {
    pub fn new(size: f32, color: Color) -> Self {
        Self { size, color }
    }

    pub fn view<'a, M: 'a>(self) -> Element<'a, M> {
        Canvas::new(self).width(Length::Fixed(self.size)).height(Length::Fixed(self.size)).into()
    }
}

impl<M> canvas::Program<M> for Spinner {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let cache = canvas::Cache::new();
        let geometry = cache.draw(renderer, bounds.size(), |frame| {
            let center = frame.center();
            let radius = self.size / 2.0 - 3.0;
            let ring_width = (self.size * 0.1).max(1.5);

            frame.stroke(
                &Path::circle(center, radius),
                Stroke::default().with_width(ring_width).with_color(theme::OUTLINE_VARIANT),
            );

            let head = theme::elapsed().as_secs_f32() * 2.0 * std::f32::consts::TAU / 1.4;
            const TRAIL: usize = 10;
            for i in 0..TRAIL {
                let fraction_back = i as f32 / TRAIL as f32;
                let angle = head - fraction_back * std::f32::consts::TAU * 0.55;
                let point = Point::new(center.x + radius * angle.cos(), center.y + radius * angle.sin());
                let alpha = (1.0 - fraction_back).powf(1.6);
                let dot_radius = ring_width * (0.5 + 0.5 * (1.0 - fraction_back));
                frame.fill(&Path::circle(point, dot_radius), Color { a: alpha, ..self.color });
            }
        });

        vec![geometry]
    }
}
