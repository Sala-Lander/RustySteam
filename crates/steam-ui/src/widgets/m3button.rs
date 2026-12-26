//! An animated Material 3 button.
//!
//! It behaves like iced's own `button` (layout, press/release, cursor), but
//! adds the motion from the design reference:
//!
//! * the hover/pressed state layer fades in and out with the fast effects
//!   spring (150 ms), instead of snapping;
//! * a press throws a soft ripple that expands with the expressive fast
//!   spatial spring (350 ms) and fades out;
//! * a filled button's hover elevation shadow fades in;
//! * optionally the whole button scales slightly on hover (accent swatches).
//!
//! Animation clocks live in the widget's `Tree` state and read `Instant::now()`
//! while drawing. The button requests a redraw itself while one of its
//! animations is still running, so an idle window does not redraw at all.

use std::time::Instant;

use iced::advanced::widget::tree::{self, Tree};
use iced::advanced::{layout, mouse, renderer, widget, Clipboard, Layout, Shell, Widget};
use iced::advanced::Renderer as _;
use iced::widget::button;
use iced::{Background, Border, Color, Element, Event, Length, Padding, Point, Rectangle, Renderer, Size, Theme, Transformation};

use crate::motion::{self, Anim, Curve, HOVER, PRESS, RIPPLE};

#[derive(Debug, Clone, Copy)]
struct State {
    hovered: bool,
    pressed: bool,
    hover: Anim,
    press: Anim,
    ripple: Option<(Instant, Point)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            hovered: false,
            pressed: false,
            hover: Anim::new(0.0),
            press: Anim::new(0.0),
            ripple: None,
        }
    }
}

impl State {
    fn is_animating(&self, now: Instant) -> bool {
        self.hover.running(now)
            || self.press.running(now)
            || self.ripple.is_some_and(|(start, _)| now.saturating_duration_since(start) < RIPPLE)
    }
}

/// Button style callback: gets the theme and the button state.
type StyleFn<'a> = dyn Fn(&Theme, button::Status) -> button::Style + 'a;

pub struct AnimatedButton<'a, M> {
    content: Element<'a, M>,
    on_press: Option<M>,
    disabled: bool,
    width: Length,
    height: Length,
    padding: Padding,
    clip_radius: iced::border::Radius,
    hover_scale: f32,
    hover_fill: Option<(Color, Color)>,
    style: Box<StyleFn<'a>>,
}

impl<'a, M: 'a> AnimatedButton<'a, M> {
    pub fn new(content: impl Into<Element<'a, M>>) -> Self {
        Self {
            content: content.into(),
            on_press: None,
            disabled: false,
            width: Length::Shrink,
            height: Length::Shrink,
            padding: Padding::ZERO,
            clip_radius: 12.0.into(),
            hover_scale: 1.0,
            hover_fill: None,
            style: Box::new(|_theme, _status| button::Style::default()),
        }
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }

    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    /// Corner radius used to clip the ripple/state layer (not the paint
    /// style itself – that comes from the style closure's border).
    pub fn clip_radius(mut self, radius: impl Into<iced::border::Radius>) -> Self {
        self.clip_radius = radius.into();
        self
    }

    /// Extra hover scale for the whole button (1.0 = none).
    pub fn hover_scale(mut self, scale: f32) -> Self {
        self.hover_scale = scale;
        self
    }

    /// Blends the whole button surface to `fill` and the label to `text`
    /// while hovered (the red close button of the title bar).
    pub fn hover_fill(mut self, fill: Color, text: Color) -> Self {
        self.hover_fill = Some((fill, text));
        self
    }

    pub fn on_press(mut self, message: M) -> Self {
        self.on_press = Some(message);
        self
    }

    pub fn on_press_maybe(mut self, message: Option<M>) -> Self {
        self.on_press = message;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn style(mut self, style: impl Fn(&Theme, button::Status) -> button::Style + 'a) -> Self {
        self.style = Box::new(style);
        self
    }
}

impl<'a, M: 'a + Clone> Widget<M, Theme, Renderer> for AnimatedButton<'a, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size { width: self.width, height: self.height }
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::positioned(
            limits,
            self.width,
            self.height,
            self.padding,
            |limits| self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits),
            |content, size| content.align(iced::Alignment::Center, iced::Alignment::Center, size),
        )
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn widget::Operation) {
        let Some(content_layout) = layout.children().next() else {
            return;
        };
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], content_layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let Some(content_layout) = layout.children().next() else {
            return;
        };
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            content_layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );

        if shell.is_event_captured() {
            return;
        }

        let bounds = layout.bounds();
        let enabled = self.on_press.is_some() && !self.disabled;
        let state = tree.state.downcast_mut::<State>();
        let now = Instant::now();

        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let over = cursor.is_over(bounds);
                if over != state.hovered {
                    state.hovered = over;
                    state
                        .hover
                        .set(if over { 1.0 } else { 0.0 }, now, HOVER, Curve::EffectsFast);
                }
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                if state.hovered {
                    state.hovered = false;
                    state.hover.set(0.0, now, HOVER, Curve::EffectsFast);
                }
                if state.pressed {
                    state.pressed = false;
                    state.press.set(0.0, now, PRESS, Curve::EffectsFast);
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if enabled && cursor.is_over(bounds) {
                    state.pressed = true;
                    state.press.set(1.0, now, PRESS, Curve::EffectsFast);
                    let origin = cursor.position().unwrap_or_else(|| bounds.center());
                    state.ripple = Some((now, origin));
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.pressed => {
                state.pressed = false;
                state.press.set(0.0, now, PRESS, Curve::EffectsFast);
                if enabled && cursor.is_over(bounds) {
                    if let Some(message) = &self.on_press {
                        shell.publish(message.clone());
                    }
                }
                shell.capture_event();
            }
            _ => {}
        }

        // Keep frames coming while a hover/press/ripple animation runs; a
        // redraw request from an event starts the loop, the RedrawRequested
        // event itself keeps it alive until the animation settles.
        if state.is_animating(now) {
            shell.request_redraw();
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let content_layout = layout.children().next().unwrap_or(layout);
        let state = tree.state.downcast_ref::<State>();
        let now = Instant::now();

        let disabled = self.disabled || self.on_press.is_none();
        let hover = if disabled { 0.0 } else { state.hover.at(now).clamp(0.0, 1.0) };
        let press = if disabled { 0.0 } else { state.press.at(now).clamp(0.0, 1.0) };

        let base = (self.style)(theme, if disabled { button::Status::Disabled } else { button::Status::Active });
        let hover_style = (self.style)(theme, button::Status::Hovered);

        let mut shadow = base.shadow;
        if hover > 0.001 && hover_style.shadow.color.a > 0.0 {
            shadow = iced::Shadow {
                color: Color { a: hover_style.shadow.color.a * hover + base.shadow.color.a, ..hover_style.shadow.color },
                offset: hover_style.shadow.offset,
                blur_radius: hover_style.shadow.blur_radius * hover + base.shadow.blur_radius,
            };
        }

        let scale = 1.0 + (self.hover_scale - 1.0) * hover;
        let needs_transform = (scale - 1.0).abs() > 0.0005;
        let text_color = match self.hover_fill {
            Some((_, fg)) => motion::lerp_color(base.text_color, fg, hover),
            None => base.text_color,
        };

        let draw_all = |renderer: &mut Renderer| {
            if base.background.is_some() || base.border.width > 0.0 || shadow.color.a > 0.001 {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds,
                        border: base.border,
                        shadow,
                        snap: true,
                    },
                    base.background.unwrap_or(Background::Color(Color::TRANSPARENT)),
                );
            }
            if let Some((fill, _)) = self.hover_fill {
                if hover > 0.001 {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds,
                            border: Border { radius: self.clip_radius, ..Border::default() },
                            ..renderer::Quad::default()
                        },
                        Background::Color(Color { a: hover, ..fill }),
                    );
                }
            }

            // iced does not intersect a nested layer's bounds with its parent
            // layer, so clip the content layer to the visible viewport too.
            // Without this the content escapes an outer `Clip` / clipped
            // container (for example a partly scrolled library row).
            let layer_bounds = bounds
                .intersection(viewport)
                .unwrap_or(Rectangle::new(Point::new(0.0, 0.0), Size::ZERO));
            renderer.with_layer(layer_bounds, |renderer| {
                self.content.as_widget().draw(
                    &tree.children[0],
                    renderer,
                    theme,
                    &renderer::Style { text_color },
                    content_layout,
                    cursor,
                    viewport,
                );

                if !disabled {
                    // M3 state layer: 8% hover, 12% pressed, in the label colour.
                    let layer_alpha = 0.08 * hover + 0.12 * press;
                    if layer_alpha > 0.002 && self.hover_fill.is_none() {
                        renderer.fill_quad(
                            renderer::Quad {
                                bounds,
                                border: Border { radius: self.clip_radius, ..Border::default() },
                                ..renderer::Quad::default()
                            },
                            Background::Color(Color { a: layer_alpha, ..base.text_color }),
                        );
                    }

                    // Press ripple with the expressive fast spatial spring.
                    // The ripple grows as a rounded rectangle that uses the
                    // button's own corner radii and expands from an origin
                    // clamped inside the shape, so it fills the button without
                    // ever leaking square corners past a rounded outline.
                    if let Some((start, origin)) = state.ripple {
                        let t = motion::progress(start, RIPPLE, now);
                        if t < 1.0 {
                            let reach = Curve::SpatialFast.eval(t).clamp(0.0, 1.0);
                            let radii = self.clip_radius;
                            let limit = (bounds.width.min(bounds.height) / 2.0).max(0.0);
                            let rl = radii.top_left.max(radii.bottom_left).min(limit);
                            let rr = radii.top_right.max(radii.bottom_right).min(limit);
                            let rt = radii.top_left.max(radii.top_right).min(limit);
                            let rb = radii.bottom_left.max(radii.bottom_right).min(limit);
                            let min_x = bounds.x + rl;
                            let max_x = (bounds.x + bounds.width - rr).max(min_x);
                            let min_y = bounds.y + rt;
                            let max_y = (bounds.y + bounds.height - rb).max(min_y);
                            let ox = origin.x.clamp(min_x, max_x);
                            let oy = origin.y.clamp(min_y, max_y);
                            let x0 = motion::lerp(ox, bounds.x, reach);
                            let y0 = motion::lerp(oy, bounds.y, reach);
                            let x1 = motion::lerp(ox, bounds.x + bounds.width, reach);
                            let y1 = motion::lerp(oy, bounds.y + bounds.height, reach);
                            let a = 0.16 * (1.0 - t) * (1.0 - t);
                            renderer.fill_quad(
                                renderer::Quad {
                                    bounds: Rectangle { x: x0, y: y0, width: (x1 - x0).max(0.0), height: (y1 - y0).max(0.0) },
                                    border: Border { radius: radii, ..Border::default() },
                                    ..renderer::Quad::default()
                                },
                                Background::Color(Color { a, ..text_color }),
                            );
                        }
                    }
                }
            });
        };

        if needs_transform {
            let center = bounds.center();
            let transformation = Transformation::translate(center.x, center.y)
                * Transformation::scale(scale)
                * Transformation::translate(-center.x, -center.y);
            renderer.with_transformation(transformation, |renderer| draw_all(renderer));
        } else {
            draw_all(renderer);
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) && self.on_press.is_some() && !self.disabled {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: iced::Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, M, Theme, Renderer>> {
        let content_layout = layout.children().next()?;
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            content_layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, M: 'a + Clone> From<AnimatedButton<'a, M>> for Element<'a, M> {
    fn from(button: AnimatedButton<'a, M>) -> Self {
        Self::new(button)
    }
}
