//! A small indeterminate arc spinner (rotating, with round caps).
//!
//! Used on buttons while launching/starting, in the connecting step list and
//! on "Verbinden met Steam…". Rotation is driven by `time` in seconds, so it
//! freezes automatically when the UI is not redrawing.

use std::f32::consts::TAU;

use iced::widget::canvas::{self, Canvas, Frame, Geometry, LineCap, LineJoin, Path, Stroke};
use iced::{mouse, Color, Element, Length, Point, Rectangle, Renderer, Theme};

use crate::theme;

pub struct Spinner {
    size: f32,
    color: Color,
    track: Color,
    time: f32,
    thickness: f32,
    sweep: f32,
}

impl Spinner {
    pub fn new(size: f32, color: Color) -> Self {
        Self {
            size,
            color,
            track: theme::OUTLINE_VARIANT,
            time: theme::elapsed().as_secs_f32(),
            thickness: (size * 0.11).clamp(1.8, 3.4),
            sweep: 0.72,
        }
    }

    /// Explicit clock in seconds (defaults to the shared app clock).
    pub fn at(mut self, seconds: f32) -> Self {
        self.time = seconds;
        self
    }

    pub fn track(mut self, color: Color) -> Self {
        self.track = color;
        self
    }

    pub fn track_visible(mut self, visible: bool) -> Self {
        if !visible {
            self.track = Color::TRANSPARENT;
        }
        self
    }

    pub fn thickness(mut self, thickness: f32) -> Self {
        self.thickness = thickness;
        self
    }

    pub fn view<'a, M: 'a>(self) -> Element<'a, M> {
        let size = self.size;
        iced::widget::container(Canvas::new(self).width(Length::Fixed(size)).height(Length::Fixed(size))).into()
    }
}

impl<Message> canvas::Program<Message> for Spinner {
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
        let radius = (bounds.width.min(bounds.height) - self.thickness) / 2.0;
        let center = Point::new(bounds.width / 2.0, bounds.height / 2.0);

        if self.track.a > 0.01 {
            let circle = Path::circle(center, radius);
            frame.stroke(
                &circle,
                Stroke::default().with_width(self.thickness * 0.7).with_color(self.track),
            );
        }

        // Head rotates a little slower than one turn per second (M3-ish).
        let start = self.time * TAU * 0.85;
        let span = self.sweep * TAU;
        let steps = 44;
        let arc = Path::new(|builder| {
            for i in 0..=steps {
                let a = start + span * (i as f32 / steps as f32);
                let p = Point::new(center.x + radius * a.cos(), center.y + radius * a.sin());
                if i == 0 {
                    builder.move_to(p);
                } else {
                    builder.line_to(p);
                }
            }
        });
        frame.stroke(
            &arc,
            Stroke::default()
                .with_width(self.thickness)
                .with_color(self.color)
                .with_line_cap(LineCap::Round)
                .with_line_join(LineJoin::Round),
        );

        vec![frame.into_geometry()]
    }
}
