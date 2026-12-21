//! Material 3 wavy progress indicator.
//!
//! The iced app draws its own instead of using a stock bar so it can match
//! the M3 spec and the mock-up:
//!
//! * the track is a **straight, thin** line (`secondary-container`);
//! * only the active indicator is **thick and wavy** (3 dp amplitude, 40 dp
//!   wavelength, round caps, 4.6 dp stroke);
//! * the wave moves one wavelength per second, the crests travel forward;
//! * the amplitude flattens to zero at 0% and 100% (stop indicator);
//! * a gap and a small stop dot trail the active head;
//! * `paused` freezes the wave at the supplied `at(seconds)` time and greys
//!   it out;
//! * `indeterminate` shows two wavy bars chasing each other along the
//!   straight track (used while connecting to Steam);
//! * `mini` is the compact version for cards (25 dp wavelength).
//!
//! All motion is a pure function of `time`; the app advances it every frame.

use std::f32::consts::TAU;

use iced::widget::canvas::{self, Canvas, Frame, Geometry, LineCap, LineJoin, Path, Stroke};
use iced::{mouse, Color, Element, Length, Point, Rectangle, Renderer, Theme};

use crate::motion::{self, Curve};
use crate::theme::{self, Tokens};

#[derive(Debug, Clone, Copy)]
pub struct WaveSpec {
    pub stroke: f32,
    pub track: f32,
    pub amplitude: f32,
    pub wavelength: f32,
    pub gap: f32,
    pub stop_radius: f32,
    pub inset: f32,
}

impl WaveSpec {
    pub const fn normal() -> Self {
        Self { stroke: 4.6, track: 2.4, amplitude: 3.0, wavelength: 40.0, gap: 8.0, stop_radius: 2.5, inset: 2.4 }
    }
    pub const fn mini() -> Self {
        Self { stroke: 3.2, track: 1.8, amplitude: 2.0, wavelength: 25.0, gap: 5.0, stop_radius: 0.0, inset: 1.7 }
    }
}

pub struct WaveProgress {
    fraction: f32,
    time: f32,
    paused: bool,
    mini: bool,
    indeterminate: bool,
    primary: Color,
    track: Color,
    muted: Color,
}

impl WaveProgress {
    /// A determinate progress bar; `fraction` in `0..=1`.
    pub fn new(fraction: f32) -> Self {
        Self {
            fraction: fraction.clamp(0.0, 1.0),
            time: theme::elapsed().as_secs_f32(),
            paused: false,
            mini: false,
            indeterminate: false,
            primary: Tokens::default().primary(),
            track: Tokens::default().secondary_container(),
            muted: theme::OUTLINE,
        }
    }

    /// Two wavy bars chasing each other (connecting to Steam).
    pub fn indeterminate() -> Self {
        Self { indeterminate: true, ..Self::new(0.0) }
    }

    pub fn mini(mut self) -> Self {
        self.mini = true;
        self
    }

    pub fn paused(mut self, paused: bool) -> Self {
        self.paused = paused;
        self
    }

    /// Explicit clock in seconds. Pass a frozen value when paused.
    pub fn at(mut self, seconds: f32) -> Self {
        self.time = seconds;
        self
    }

    pub fn primary(mut self, color: Color) -> Self {
        self.primary = color;
        self
    }

    pub fn track(mut self, color: Color) -> Self {
        self.track = color;
        self
    }

    pub fn muted(mut self, color: Color) -> Self {
        self.muted = color;
        self
    }

    pub fn height(&self) -> f32 {
        if self.mini { 10.0 } else { 16.0 }
    }

    pub fn view<'a, M: 'a>(self, width: Length, height: Option<f32>) -> Element<'a, M> {
        let h = height.unwrap_or_else(|| self.height());
        iced::widget::container(Canvas::new(self).width(width).height(Length::Fixed(h))).into()
    }

    fn spec(&self) -> WaveSpec {
        if self.mini { WaveSpec::mini() } else { WaveSpec::normal() }
    }

    fn active_color(&self) -> Color {
        if self.paused { self.muted } else { self.primary }
    }

    fn track_color(&self) -> Color {
        if self.paused { Color { a: 0.45, ..self.muted } } else { self.track }
    }

    fn wave_path(&self, x0: f32, x1: f32, mid: f32, spec: &WaveSpec, amplitude: f32, speed: f32) -> Path {
        let step = 1.25_f32;
        let len = (x1 - x0).max(0.0);
        let n = ((len / step).ceil() as usize).max(1);
        Path::new(|builder| {
            for i in 0..=n {
                let x = x0 + len * (i as f32 / n as f32);
                let y = mid + amplitude * (TAU * (x / spec.wavelength - speed * self.time)).sin();
                let p = Point::new(x, y);
                if i == 0 {
                    builder.move_to(p);
                } else {
                    builder.line_to(p);
                }
            }
        })
    }

    fn draw_bar(&self, frame: &mut Frame, w: f32, h: f32) {
        let spec = self.spec();
        let mid = h / 2.0;

        if self.indeterminate {
            self.draw_indeterminate(frame, w, mid, &spec);
            return;
        }

        let frac = self.fraction.clamp(0.0, 1.0);
        let active = self.active_color();
        let track = self.track_color();

        let left = spec.inset;
        let right = if spec.stop_radius > 0.0 {
            w - spec.stop_radius * 2.0 - 2.0
        } else {
            w - spec.inset
        };
        if right <= left + 1.0 {
            return;
        }

        // 100%: flat, full-width active line and no stop indicator.
        if frac >= 0.999 {
            let path = Path::line(Point::new(left, mid), Point::new(w - left, mid));
            frame.stroke(
                &path,
                Stroke::default().with_width(spec.stroke).with_color(active).with_line_cap(LineCap::Round),
            );
            return;
        }

        let head_x = left + frac * (right - left);
        let amp_factor = motion::smoothstep(0.0, 0.08, frac) * (1.0 - motion::smoothstep(0.92, 1.0, frac));

        // Straight thin track, starting after the gap behind the active head.
        let track_start = if frac <= 0.001 {
            left + spec.gap * 0.5
        } else {
            head_x + spec.gap
        };
        if track_start < right - 0.5 {
            let path = Path::line(Point::new(track_start, mid), Point::new(right, mid));
            frame.stroke(
                &path,
                Stroke::default().with_width(spec.track).with_color(track).with_line_cap(LineCap::Round),
            );
        }

        // Active indicator: dot at 0%, wavy line in between (flattening at
        // both ends).
        let active_len = head_x - left;
        if active_len <= spec.stroke * 0.55 {
            frame.fill(&Path::circle(Point::new(left + spec.stroke * 0.25, mid), spec.stroke * 0.5), active);
        } else {
            let path = self.wave_path(left, head_x, mid, &spec, spec.amplitude * amp_factor, 1.0);
            frame.stroke(
                &path,
                Stroke::default()
                    .with_width(spec.stroke)
                    .with_color(active)
                    .with_line_cap(LineCap::Round)
                    .with_line_join(LineJoin::Round),
            );
        }

        // Stop indicator at the end of the track; shrinks away as the bar
        // fills.
        if spec.stop_radius > 0.0 {
            let shrink = 1.0 - motion::smoothstep(0.94, 1.0, frac);
            let r = spec.stop_radius * shrink;
            if r > 0.2 {
                frame.fill(&Path::circle(Point::new(w - spec.stop_radius - 1.0, mid), r), self.active_color());
            }
        }
    }

    fn draw_indeterminate(&self, frame: &mut Frame, w: f32, mid: f32, spec: &WaveSpec) {
        let left = spec.inset;
        let right = w - spec.inset;
        if right <= left + 2.0 {
            return;
        }
        let track_color = self.track;
        let track = Path::line(Point::new(left, mid), Point::new(right, mid));
        frame.stroke(
            &track,
            Stroke::default().with_width(spec.track).with_color(track_color).with_line_cap(LineCap::Round),
        );

        let color = self.primary;
        let period = 1.8_f32; // seconds per cycle, one bar starts half-way
        for i in 0..2 {
            let local = ((self.time + i as f32 * 0.9) % period) / period;
            let (tail, head) = if local < 0.6 {
                let p = Curve::Standard.eval(local / 0.6);
                (motion::lerp(-0.35, 1.0, p), motion::lerp(0.0, 1.75, p))
            } else {
                (1.0, 1.75)
            };
            let t0 = tail.max(0.0);
            let t1 = head.min(1.0);
            if t1 <= t0 {
                continue;
            }
            let x0 = left + t0 * (right - left);
            let x1 = left + t1 * (right - left);
            if x1 - x0 < spec.stroke * 0.6 {
                frame.fill(&Path::circle(Point::new((x0 + x1) / 2.0, mid), spec.stroke * 0.5), color);
                continue;
            }
            let path = self.wave_path(x0, x1, mid, spec, spec.amplitude, 1.0);
            frame.stroke(
                &path,
                Stroke::default()
                    .with_width(spec.stroke)
                    .with_color(color)
                    .with_line_cap(LineCap::Round)
                    .with_line_join(LineJoin::Round),
            );
        }
    }
}

impl<Message> canvas::Program<Message> for WaveProgress {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let frame = Frame::new(renderer, bounds.size());
        let mut frame = frame;
        self.draw_bar(&mut frame, bounds.width, bounds.height);
        vec![frame.into_geometry()]
    }
}
