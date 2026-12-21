//! Material 3 motion helpers.
//!
//! The mock-up this UI follows expresses M3 motion with CSS transitions and
//! springs. iced has no CSS engine, so the same curves and timings live here
//! as small pure functions, and every animated widget computes its values
//! from a `start: Instant` plus the current time (the app requests a redraw
//! on every frame).
//!
//! M3 Expressive is the default scheme: *spatial* springs move things and may
//! overshoot slightly, *effects* springs animate colour/opacity and never
//! overshoot. Whole-screen transitions keep the legacy easing/duration
//! system (top-level = fade-through, enter/exit = expand/collapse along one
//! axis).

use std::time::{Duration, Instant};

use iced::Color;

pub fn clamp01(t: f32) -> f32 {
    t.clamp(0.0, 1.0)
}

fn bez(s: f32, a: f32, b: f32) -> f32 {
    let u = 1.0 - s;
    3.0 * u * u * s * a + 3.0 * u * s * s * b + s * s * s
}

fn bez_d(s: f32, a: f32, b: f32) -> f32 {
    3.0 * (1.0 - s) * (1.0 - s) * a + 6.0 * (1.0 - s) * s * (b - a) + 3.0 * s * s * (1.0 - b)
}

/// Evaluates a CSS-style cubic bezier `cubic-bezier(x1, y1, x2, y2)` at
/// progress `t` in `0..=1`. The y-axis is deliberately not clamped, so
/// spring curves may overshoot past 1.0 (and dip below 0.0).
pub fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let mut s = t;
    for _ in 0..10 {
        let x = bez(s, x1, x2);
        let dx = bez_d(s, x1, x2);
        if dx.abs() < 1e-6 {
            break;
        }
        s = (s + (t - x) / dx).clamp(0.0, 1.0);
    }
    bez(s, y1, y2)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Curve {
    Linear,
    /// Legacy "standard" (and the CSS fallback used for "emphasized").
    Standard,
    EmphDecel,
    EmphAccel,
    /// M3 Expressive fast spatial: small components, position/size, bounce.
    SpatialFast,
    SpatialDefault,
    SpatialSlow,
    /// Fast effects: colour and opacity, no bounce.
    EffectsFast,
    EffectsDefault,
    EffectsSlow,
}

impl Curve {
    pub fn eval(self, t: f32) -> f32 {
        match self {
            Curve::Linear => clamp01(t),
            Curve::Standard => bezier(0.2, 0.0, 0.0, 1.0, t),
            Curve::EmphDecel => bezier(0.05, 0.7, 0.1, 1.0, t),
            Curve::EmphAccel => bezier(0.3, 0.0, 0.8, 0.15, t),
            // Web conversions of the M3 Expressive spring tokens.
            Curve::SpatialFast => bezier(0.42, 1.67, 0.21, 0.90, t),
            Curve::SpatialDefault => bezier(0.38, 1.21, 0.22, 1.00, t),
            Curve::SpatialSlow => bezier(0.39, 1.29, 0.35, 0.98, t),
            Curve::EffectsFast => bezier(0.31, 0.94, 0.34, 1.00, t),
            Curve::EffectsDefault => bezier(0.34, 0.80, 0.34, 1.00, t),
            Curve::EffectsSlow => bezier(0.34, 0.88, 0.34, 1.00, t),
        }
    }
}

// -- durations ---------------------------------------------------------------

pub const HOVER: Duration = Duration::from_millis(150);
pub const PRESS: Duration = Duration::from_millis(150);
pub const RIPPLE: Duration = Duration::from_millis(350);
pub const POP: Duration = Duration::from_millis(350);

pub const VIEW_OUT: Duration = Duration::from_millis(90);
pub const VIEW_DELAY: Duration = Duration::from_millis(90);
pub const VIEW_IN: Duration = Duration::from_millis(210);

// Short aliases used by the app-level transitions.
pub const ANIM_VIEW_OUT: Duration = VIEW_OUT;
pub const ANIM_VIEW_DELAY: Duration = VIEW_DELAY;
pub const ANIM_VIEW_IN: Duration = VIEW_IN;

pub const DIALOG_IN: Duration = Duration::from_millis(400);
pub const DIALOG_OUT: Duration = Duration::from_millis(200);
pub const SCRIM_OUT: Duration = Duration::from_millis(200);

pub const SNACK_IN: Duration = Duration::from_millis(300);
pub const SNACK_OUT: Duration = Duration::from_millis(200);

pub const SWITCH_MOVE: Duration = Duration::from_millis(350);
pub const SWITCH_COLOR: Duration = Duration::from_millis(150);
pub const STAGE: Duration = Duration::from_millis(320);

/// Fade-through of the main views (no outgoing page redraw, only the new
/// page fades/scales in).
pub const VIEW_NAV: Duration = Duration::from_millis(260);
/// Fade of the library detail pane when the selected game (or its state)
/// changes.
pub const DETAIL_FADE: Duration = Duration::from_millis(280);
/// Duration of the height morph + cross-fade between two dialog bodies.
pub const DIALOG_MORPH: Duration = Duration::from_millis(320);

// -- helpers -----------------------------------------------------------------

/// Linear progress of an animation in `0..=1`.
pub fn progress(start: Instant, duration: Duration, now: Instant) -> f32 {
    let d = duration.as_secs_f32().max(0.0001);
    clamp01(now.saturating_duration_since(start).as_secs_f32() / d)
}

/// Eased progress of an animation using an M3 curve. Curves that overshoot
/// may return values slightly outside `0..=1`.
pub fn eased(start: Instant, duration: Duration, curve: Curve, now: Instant) -> f32 {
    let t = progress(start, duration, now);
    if t >= 1.0 {
        1.0
    } else {
        curve.eval(t)
    }
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Smooth 0→1 ramp between `edge0` and `edge1`.
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color {
        r: lerp(a.r, b.r, t),
        g: lerp(a.g, b.g, t),
        b: lerp(a.b, b.b, t),
        a: lerp(a.a, b.a, t),
    }
}

pub fn alpha(color: Color, a: f32) -> Color {
    Color { a: a.clamp(0.0, 1.0), ..color }
}

pub fn transparent(color: Color) -> Color {
    Color { a: 0.0, ..color }
}

/// A tiny time-based value animation: moves from wherever it currently is to
/// a new target with a chosen M3 curve. Widgets keep one of these in their
/// state and retarget it whenever the pointer/state changes.
#[derive(Debug, Clone, Copy)]
pub struct Anim {
    pub value: f32,
    pub from: f32,
    pub target: f32,
    pub start: Instant,
    pub duration: Duration,
    pub curve: Curve,
    pub active: bool,
}

impl Anim {
    pub fn new(value: f32) -> Self {
        Self {
            value,
            from: value,
            target: value,
            start: Instant::now(),
            duration: HOVER,
            curve: Curve::EffectsFast,
            active: false,
        }
    }

    pub fn at(&self, now: Instant) -> f32 {
        if !self.active {
            return self.target;
        }
        let t = progress(self.start, self.duration, now);
        if t >= 1.0 {
            return self.target;
        }
        self.from + (self.target - self.from) * self.curve.eval(t)
    }

    pub fn set(&mut self, target: f32, now: Instant, duration: Duration, curve: Curve) {
        if (self.target - target).abs() < 0.0001 && (self.at(now) - target).abs() < 0.0001 {
            return;
        }
        self.from = self.at(now);
        self.target = target;
        self.start = now;
        self.duration = duration;
        self.curve = curve;
        self.active = true;
    }
}
