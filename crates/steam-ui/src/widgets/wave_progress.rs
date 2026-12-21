//! The M3 Expressive "wave" progress indicator - the one animation the
//! design reference leans on hardest (its own CSS calls these "M3
//! Expressive golf-progressbalken": a sine-wave track and a thicker
//! sine-wave fill that keeps scrolling while work is in progress, going
//! flat the moment it either pauses or completes).
//!
//! iced has no CSS-style mask-image/animation to lean on, so this is a
//! small `canvas::Program` instead: every redraw it samples a sine curve
//! at the current moment (`theme::elapsed()`) and strokes it directly,
//! which is a more direct way to draw "a wave that moves" than trying to
//! fake the CSS's scrolling-mask trick in a retained-mode toolkit. Redraws
//! only happen while something is actually subscribed to
//! `iced::window::frames()` (see `screens::library::State::subscription`),
//! so this costs nothing when nothing is installing.

use iced::widget::canvas::{self, Canvas, Path, Stroke};
use iced::widget::container;
use iced::{mouse, Color, Element, Length, Point, Rectangle, Renderer, Theme};

use crate::theme::{self, Tokens};

#[derive(Debug, Clone, Copy)]
pub struct WaveProgress {
    /// 0.0..=1.0 - how much of the bar is "done".
    fraction: f32,
    /// Frozen mid-wave and recolored grey, same as the mock-up's
    /// `.paused` state.
    paused: bool,
    /// The list-row-sized variant (`.progress.mini`): shorter, thinner
    /// wave, no head/stop dots.
    mini: bool,
    primary: Color,
    track: Color,
    muted: Color,
}

impl WaveProgress {
    pub fn new(fraction: f32, tokens: Tokens) -> Self {
        Self {
            fraction: fraction.clamp(0.0, 1.0),
            paused: false,
            mini: false,
            primary: tokens.primary(),
            track: tokens.secondary_container(),
            muted: theme::OUTLINE,
        }
    }

    pub fn paused(mut self, paused: bool) -> Self {
        self.paused = paused;
        self
    }

    pub fn mini(mut self) -> Self {
        self.mini = true;
        self
    }

    fn height(&self) -> f32 {
        if self.mini {
            10.0
        } else {
            16.0
        }
    }

    pub fn view<'a, M: 'a>(self) -> Element<'a, M> {
        // Mini is a fixed-width list-row ornament (the reference's
        // `.progress.mini { width: 56px }`), not a bar that stretches to
        // fill whatever space is left next to it.
        let width = if self.mini { Length::Fixed(56.0) } else { Length::Fill };
        container(Canvas::new(self).width(width).height(Length::Fixed(self.height())))
            .width(width)
            .height(Length::Fixed(self.height()))
            .into()
    }
}

/// Builds a horizontal sine-wave path across `[0, width]` at vertical
/// center `mid`, `amplitude` tall and `wavelength` wide per crest, shifted
/// by `phase` pixels (so successive frames read as the wave scrolling).
fn wave_path(width: f32, mid: f32, amplitude: f32, wavelength: f32, phase: f32) -> Path {
    const STEP: f32 = 3.0;
    Path::new(|b| {
        let mut x = 0.0_f32;
        let y = |x: f32| mid + amplitude * ((x + phase) / wavelength * std::f32::consts::TAU).sin();
        b.move_to(Point::new(0.0, y(0.0)));
        while x < width {
            x = (x + STEP).min(width);
            b.line_to(Point::new(x, y(x)));
        }
    })
}

impl<M> canvas::Program<M> for WaveProgress {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        // A `Cache` built fresh every call (never stored across frames) -
        // this bar is meant to be recomputed every redraw, not memoized,
        // so there's no point keeping one around between calls.
        let cache = canvas::Cache::new();
        let geometry = cache.draw(renderer, bounds.size(), |frame| {
            let width = bounds.width - if self.mini { 0.0 } else { 10.0 };
            let mid = bounds.height / 2.0;
            let (track_amp, fill_amp, wavelength) = if self.mini { (0.9, 1.7, 18.0) } else { (1.4, 2.6, 26.0) };
            let (track_width, fill_width) = if self.mini { (1.8, 3.4) } else { (2.4, 4.6) };

            let phase = if self.paused { 0.0 } else { -theme::elapsed().as_secs_f32() * 46.0 };
            let (track_color, fill_color) = if self.paused {
                (self.muted, self.muted)
            } else {
                (self.track, self.primary)
            };

            frame.stroke(
                &wave_path(width, mid, track_amp, wavelength, phase * 0.6),
                Stroke::default().with_width(track_width).with_color(track_color),
            );

            let fill_extent = width * self.fraction;
            if fill_extent > 0.5 {
                frame.stroke(
                    &wave_path(fill_extent, mid, fill_amp, wavelength, phase),
                    Stroke::default().with_width(fill_width).with_color(fill_color),
                );
            }

            if !self.mini {
                let head_x = fill_extent.max(4.0);
                frame.fill(&Path::circle(Point::new(head_x, mid), 4.0), fill_color);
                frame.fill(&Path::circle(Point::new(bounds.width - 3.0, mid), 3.0), fill_color);
            }
        });

        vec![geometry]
    }
}
