//! The animated Material 3 switch.
//!
//! * the knob position/size moves with the expressive fast spatial spring
//!   (350 ms, a slight overshoot when turning on);
//! * the track and knob colours cross-fade with the fast effects spring
//!   (150 ms, no overshoot);
//! * pressing stretches the knob like the M3 spec (16 → 28 dp wide).

use std::time::Instant;

use iced::advanced::widget::tree::{self, Tree};
use iced::advanced::{layout, mouse, renderer, Clipboard, Layout, Shell, Widget};
use iced::advanced::Renderer as _;
use iced::{Border, Color, Element, Event, Length, Rectangle, Renderer, Size, Theme};

use crate::motion::{self, Anim, Curve, HOVER, PRESS, SWITCH_MOVE};
use crate::theme::{self, Tokens};

const TRACK_W: f32 = 52.0;
const TRACK_H: f32 = 32.0;
const KNOB_OFF: f32 = 16.0;
const KNOB_ON: f32 = 24.0;

#[derive(Debug, Clone, Copy)]
struct State {
    value: bool,
    pressed: bool,
    /// 0 = off, 1 = on; animated with the spatial spring.
    toggle: Anim,
    /// 0 = off colour, 1 = on colour; animated with the effects spring.
    color: Anim,
    /// 0..1 while the pointer is held down.
    hold: Anim,
    hovered: bool,
    hover: Anim,
}

impl State {
    fn is_animating(&self, now: Instant) -> bool {
        self.toggle.running(now) || self.color.running(now) || self.hold.running(now) || self.hover.running(now)
    }

    fn new(value: bool) -> Self {
        let v = if value { 1.0 } else { 0.0 };
        Self {
            value,
            pressed: false,
            toggle: Anim::new(v),
            color: Anim::new(v),
            hold: Anim::new(0.0),
            hovered: false,
            hover: Anim::new(0.0),
        }
    }
}

pub struct Switch<M> {
    value: bool,
    on_toggle: Option<M>,
    tokens: Tokens,
}

impl<M> Switch<M> {
    pub fn new(value: bool, tokens: Tokens) -> Self {
        Self { value, on_toggle: None, tokens }
    }

    pub fn on_toggle(mut self, message: M) -> Self {
        self.on_toggle = Some(message);
        self
    }
}

impl<M: Clone> Widget<M, Theme, Renderer> for Switch<M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::new(self.value))
    }

    fn children(&self) -> Vec<Tree> {
        Vec::new()
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.value != self.value {
            let now = Instant::now();
            state.value = self.value;
            let target = if self.value { 1.0 } else { 0.0 };
            state.toggle.set(target, now, SWITCH_MOVE, Curve::SpatialFast);
            state.color.set(target, now, motion::SWITCH_COLOR, Curve::EffectsFast);
        }
    }

    fn size(&self) -> Size<Length> {
        Size { width: Length::Fixed(TRACK_W), height: Length::Fixed(TRACK_H) }
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Length::Fixed(TRACK_W), Length::Fixed(TRACK_H))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        _viewport: &Rectangle,
    ) {
        if shell.is_event_captured() {
            return;
        }
        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<State>();
        let now = Instant::now();
        let enabled = self.on_toggle.is_some();

        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let over = cursor.is_over(bounds);
                if over != state.hovered {
                    state.hovered = over;
                    state.hover.set(if over { 1.0 } else { 0.0 }, now, HOVER, Curve::EffectsFast);
                }
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                state.hovered = false;
                state.hover.set(0.0, now, HOVER, Curve::EffectsFast);
                state.pressed = false;
                state.hold.set(0.0, now, PRESS, Curve::EffectsFast);
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if enabled && cursor.is_over(bounds) {
                    state.pressed = true;
                    state.hold.set(1.0, now, PRESS, Curve::SpatialFast);
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if state.pressed {
                    state.pressed = false;
                    state.hold.set(0.0, now, PRESS, Curve::EffectsFast);
                    if cursor.is_over(bounds) {
                        if let Some(msg) = &self.on_toggle {
                            shell.publish(msg.clone());
                        }
                    }
                    shell.capture_event();
                }
            }
            _ => {}
        }

        if state.is_animating(now) {
            shell.request_redraw();
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let state = tree.state.downcast_ref::<State>();
        let now = Instant::now();

        let spring = state.toggle.at(now);
        let color_t = state.color.at(now).clamp(0.0, 1.0);
        let hold = state.hold.at(now).clamp(0.0, 1.0);
        let hover = state.hover.at(now).clamp(0.0, 1.0);
        let tokens = self.tokens;

        // Track (52 × 32 pill, 2 px border as in the mock-up).
        let track_bg = motion::lerp_color(theme::SURFACE_HIGHEST, tokens.primary(), color_t);
        let track_border = motion::lerp_color(theme::OUTLINE, tokens.primary(), color_t);
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: Border { color: track_border, width: 2.0, radius: 16.0.into() },
                ..renderer::Quad::default()
            },
            track_bg,
        );

        // Hover/held state layer over the track.
        let layer = 0.07 * hover + 0.08 * hold;
        if layer > 0.002 {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: Border { radius: 16.0.into(), ..Border::default() },
                    ..renderer::Quad::default()
                },
                Color { a: layer, ..Color::WHITE },
            );
        }

        // Knob: centre travels 14 → 34 (px) with the spring; the spring's
        // overshoot lets it bounce a little past both ends.
        let centre_from = 13.5;
        let centre_to = 33.5;
        let mut centre = motion::lerp(centre_from, centre_to, spring);
        let mut knob = motion::lerp(KNOB_OFF, KNOB_ON, spring.clamp(0.0, 1.2));
        // Pressed: stretch to 28 wide, growing toward the centre of the track.
        if hold > 0.001 {
            let grown = motion::lerp(knob, 28.0, hold.min(1.0));
            let target_centre = motion::lerp(18.0, 30.0, spring.clamp(0.0, 1.0));
            centre = motion::lerp(centre, target_centre, hold * 0.6);
            knob = grown;
        }
        knob = knob.clamp(12.0, 30.0);
        let knob_color = motion::lerp_color(theme::OUTLINE, tokens.on_primary(), color_t);
        let knob_bounds = Rectangle {
            x: bounds.x + centre - knob / 2.0,
            y: bounds.y + (TRACK_H - knob) / 2.0,
            width: knob,
            height: knob,
        };
        renderer.fill_quad(
            renderer::Quad {
                bounds: knob_bounds,
                border: Border { radius: (knob / 2.0).into(), ..Border::default() },
                ..renderer::Quad::default()
            },
            knob_color,
        );
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) && self.on_toggle.is_some() {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

impl<'a, M: 'a + Clone> From<Switch<M>> for Element<'a, M> {
    fn from(switch: Switch<M>) -> Self {
        Self::new(switch)
    }
}
