//! Small motion building blocks used across the UI:
//!
//! * [`Zoom`] – draws its content scaled/translated/faded (used for M3
//!   fade-through transitions and subtle enter motion).
//! * [`Clip`] – clips its content vertically or reveals it from an edge.
//! * [`Reveal`] – expands/collapses along y *and* changes its layout height,
//!   so a rounded card around it grows/shrinks with corners and shadow
//!   intact (dialog enter/exit).
//! * [`Morph`] – morphs the height between two bodies while cross-fading
//!   them (dialog changes kind, e.g. properties → uninstall).
//! * [`Pop`] – scales a child from 0 → 1 with the expressive fast spatial
//!   spring whenever `active` turns true (chip checks, status dots, ...).

use std::time::Instant;

use iced::advanced::widget::tree::{self, Tree};
use iced::advanced::{layout, mouse, renderer, widget, Clipboard, Layout, Shell, Widget};
use iced::advanced::Renderer as _;
use iced::{Background, Border, Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Transformation, Vector};

use crate::motion::{self, Curve, POP};

// ---------------------------------------------------------------------------
// Zoom: scale + translate + fade-to-background
// ---------------------------------------------------------------------------

pub struct Zoom<'a, M> {
    content: Element<'a, M>,
    scale: f32,
    opacity: f32,
    shift: Vector,
    bg: Color,
    clip_pad: f32,
    overlay_radius: iced::border::Radius,
}

impl<'a, M: 'a> Zoom<'a, M> {
    pub fn new(content: impl Into<Element<'a, M>>) -> Self {
        Self {
            content: content.into(),
            scale: 1.0,
            opacity: 1.0,
            shift: Vector::ZERO,
            bg: Color::BLACK,
            clip_pad: 2.0,
            overlay_radius: iced::border::Radius::from(0.0),
        }
    }

    /// Extra space around the content bounds kept inside the animation
    /// layer (so shadows and small slides are never cut off by a hard clip).
    pub fn clip_pad(mut self, pad: f32) -> Self {
        self.clip_pad = pad.max(0.0);
        self
    }

    /// Corner radius of the fade-to-background overlay, so the overlay
    /// matches a rounded surface instead of showing a square box.
    pub fn overlay_radius(mut self, radius: impl Into<iced::border::Radius>) -> Self {
        self.overlay_radius = radius.into();
        self
    }

    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    /// Fades by painting the background colour over the content: at
    /// `opacity == 0` the content is indistinguishable from `bg`.
    pub fn fade(mut self, opacity: f32, bg: Color) -> Self {
        self.opacity = opacity;
        self.bg = bg;
        self
    }

    pub fn shift(mut self, x: f32, y: f32) -> Self {
        self.shift = Vector::new(x, y);
        self
    }
}

impl<'a, M: 'a> Widget<M, Theme, Renderer> for Zoom<'a, M> {
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn widget::Operation) {
        self.content.as_widget_mut().operate(tree, layout, renderer, operation);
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
        self.content.as_widget_mut().update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let identity = (self.scale - 1.0).abs() < 0.0005
            && self.opacity >= 0.999
            && self.shift.x.abs() < 0.001
            && self.shift.y.abs() < 0.001;

        if identity {
            self.content.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
            return;
        }

        let center = bounds.center();
        let transformation = Transformation::translate(center.x + self.shift.x, center.y + self.shift.y)
            * Transformation::scale(self.scale.max(0.01))
            * Transformation::translate(-center.x, -center.y);

        let pad = self.clip_pad;
        let clip = Rectangle {
            x: bounds.x - pad,
            y: bounds.y - pad,
            width: bounds.width + pad * 2.0,
            height: bounds.height + pad * 2.0,
        };

        renderer.with_layer(clip, |renderer| {
            renderer.with_transformation(transformation, |renderer| {
                self.content.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);

                // The fade layer lives inside the same transformation so it
                // always covers exactly the transformed content bounds.
                if self.opacity < 0.999 {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds,
                            border: Border { radius: self.overlay_radius, ..Border::default() },
                            ..renderer::Quad::default()
                        },
                        Background::Color(Color { a: 1.0 - self.opacity.clamp(0.0, 1.0), ..self.bg }),
                    );
                }
            });
        });
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, M, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(tree, layout, renderer, viewport, translation)
    }
}

// ---------------------------------------------------------------------------
// Clip: reveal / collapse along the y axis
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub enum ClipMode {
    /// Visible slice grows symmetrically from the vertical centre; `inset`
    /// is the hidden fraction at the top and bottom (0.24 = M3 dialog start).
    Center { inset: f32 },
    /// Reveals from the bottom edge upward: `reveal` 0..1 (snackbar/menu).
    Up { reveal: f32 },
}

pub struct Clip<'a, M> {
    content: Element<'a, M>,
    mode: ClipMode,
    shift: Vector,
}

impl<'a, M: 'a> Clip<'a, M> {
    pub fn new(content: impl Into<Element<'a, M>>, mode: ClipMode) -> Self {
        Self { content: content.into(), mode, shift: Vector::ZERO }
    }

    pub fn shift(mut self, x: f32, y: f32) -> Self {
        self.shift = Vector::new(x, y);
        self
    }
}

impl<'a, M: 'a> Widget<M, Theme, Renderer> for Clip<'a, M> {
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn widget::Operation) {
        self.content.as_widget_mut().operate(tree, layout, renderer, operation);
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
        self.content.as_widget_mut().update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let clip = match self.mode {
            ClipMode::Center { inset } => {
                if inset <= 0.0005 {
                    None
                } else {
                    let cut = bounds.height * inset.clamp(0.0, 0.5);
                    Some(Rectangle {
                        x: bounds.x,
                        y: bounds.y + cut,
                        width: bounds.width,
                        height: (bounds.height - cut * 2.0).max(0.0),
                    })
                }
            }
            ClipMode::Up { reveal } => {
                let reveal = reveal.clamp(0.0, 1.0);
                if reveal >= 0.9995 {
                    None
                } else {
                    let visible = bounds.height * reveal;
                    Some(Rectangle {
                        x: bounds.x,
                        y: bounds.y + bounds.height - visible,
                        width: bounds.width,
                        height: visible,
                    })
                }
            }
        };

        let shifted = Rectangle {
            x: bounds.x + self.shift.x,
            y: bounds.y + self.shift.y,
            width: bounds.width,
            height: bounds.height,
        };

        if let Some(mut clip) = clip {
            clip.x += self.shift.x;
            clip.y += self.shift.y;
            if clip.height <= 0.5 {
                return;
            }
            renderer.with_layer(clip, |renderer| {
                renderer.with_translation(self.shift, |renderer| {
                    self.content.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
                });
            });
        } else if self.shift != Vector::ZERO {
            let _ = shifted;
            renderer.with_layer(Rectangle { x: bounds.x - 64.0, y: bounds.y - 64.0, width: bounds.width + 128.0, height: bounds.height + 128.0 }, |renderer| {
                renderer.with_translation(self.shift, |renderer| {
                    self.content.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
                });
            });
        } else {
            self.content.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, M, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(tree, layout, renderer, viewport, translation)
    }
}

// ---------------------------------------------------------------------------
// Reveal: expand / collapse along y while the parent keeps rounded corners
// ---------------------------------------------------------------------------

/// Clips its content to a centred horizontal band and shrinks/grows the
/// layout height by the same amount. A rounded card wrapped around this
/// widget (dialog surface, shadow) therefore grows and shrinks as a whole
/// instead of showing a hard rectangular clip slice.
pub struct Reveal<'a, M> {
    content: Element<'a, M>,
    inset: f32,
}

impl<'a, M: 'a> Reveal<'a, M> {
    pub fn new(content: impl Into<Element<'a, M>>) -> Self {
        Self { content: content.into(), inset: 0.0 }
    }

    /// Hidden fraction at the top and bottom of the content (0 = fully
    /// visible, 0.5 = collapsed to nothing).
    pub fn inset(mut self, inset: f32) -> Self {
        self.inset = inset.clamp(0.0, 0.5);
        self
    }
}

impl<'a, M: 'a> Widget<M, Theme, Renderer> for Reveal<'a, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn state(&self) -> tree::State {
        tree::State::None
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size { width: self.content.as_widget().size().width, height: Length::Shrink }
    }

    fn size_hint(&self) -> Size<Length> {
        self.size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        if self.inset <= 0.0005 {
            return self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        }
        let max_w = limits.max().width;
        let child_limits = layout::Limits::new(Size::ZERO, Size::new(max_w, f32::INFINITY));
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, &child_limits);
        let size = child.size();
        let node_h = (size.height * (1.0 - 2.0 * self.inset)).max(0.0);
        let y = (node_h - size.height) / 2.0;
        layout::Node::with_children(
            Size::new(size.width, node_h),
            vec![child.move_to(Point::new(0.0, y))],
        )
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn widget::Operation) {
        if self.inset > 0.0005 {
            return;
        }
        self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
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
        if self.inset > 0.0005 {
            return;
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if self.inset <= 0.0005 {
            self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
            return;
        }
        let bounds = layout.bounds();
        if bounds.height <= 0.5 {
            return;
        }
        let Some(child_layout) = layout.children().next() else {
            return;
        };
        renderer.with_layer(bounds, |renderer| {
            self.content.as_widget().draw(&tree.children[0], renderer, theme, style, child_layout, cursor, viewport);
        });
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        if self.inset > 0.0005 {
            return mouse::Interaction::default();
        }
        self.content.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, M, Theme, Renderer>> {
        if self.inset > 0.0005 {
            return None;
        }
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }
}

// ---------------------------------------------------------------------------
// Morph: height morph + cross-fade between two bodies (dialog changes kind)
// ---------------------------------------------------------------------------

/// Lays out both `from` (index 0) and `to` (index 1) at their natural size,
/// animates the widget height between them and cross-fades the two bodies
/// over `bg` (the card surface colour).
pub struct Morph<'a, M> {
    children: Vec<Element<'a, M>>,
    progress: f32,
    bg: Color,
}

impl<'a, M: 'a> Morph<'a, M> {
    pub fn new(
        from: impl Into<Element<'a, M>>,
        to: impl Into<Element<'a, M>>,
        progress: f32,
        bg: Color,
    ) -> Self {
        Self {
            children: vec![from.into(), to.into()],
            progress: progress.clamp(0.0, 1.0),
            bg,
        }
    }
}

impl<'a, M: 'a> Widget<M, Theme, Renderer> for Morph<'a, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn state(&self) -> tree::State {
        tree::State::None
    }

    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }

    fn size(&self) -> Size<Length> {
        Size { width: self.children[1].as_widget().size().width, height: Length::Shrink }
    }

    fn size_hint(&self) -> Size<Length> {
        self.size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let max_w = limits.max().width;
        let child_limits = layout::Limits::new(Size::ZERO, Size::new(max_w, f32::INFINITY));
        let from_node = self.children[0].as_widget_mut().layout(&mut tree.children[0], renderer, &child_limits);
        let to_node = self.children[1].as_widget_mut().layout(&mut tree.children[1], renderer, &child_limits);
        let h_from = from_node.size().height;
        let h_to = to_node.size().height;
        let w = from_node.size().width.max(to_node.size().width);
        let t = Curve::EmphDecel.eval(self.progress).clamp(0.0, 1.0);
        let h = (h_from + (h_to - h_from) * t).max(0.0);
        layout::Node::with_children(Size::new(w, h), vec![from_node, to_node])
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn widget::Operation) {
        if self.progress < 0.999 {
            return;
        }
        if let Some(child_layout) = layout.children().nth(1) {
            self.children[1]
                .as_widget_mut()
                .operate(&mut tree.children[1], child_layout, renderer, operation);
        }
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
        if self.progress < 0.999 {
            return;
        }
        if let Some(child_layout) = layout.children().nth(1) {
            self.children[1].as_widget_mut().update(
                &mut tree.children[1],
                event,
                child_layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let mut layouts = layout.children();
        let (Some(from_layout), Some(to_layout)) = (layouts.next(), layouts.next()) else {
            return;
        };
        let to_alpha = motion::smoothstep(0.25, 0.85, self.progress);
        let from_alpha = 1.0 - motion::smoothstep(0.0, 0.45, self.progress);
        renderer.with_layer(bounds, |renderer| {
            self.children[1]
                .as_widget()
                .draw(&tree.children[1], renderer, theme, style, to_layout, cursor, viewport);
            if to_alpha < 0.999 {
                renderer.fill_quad(
                    renderer::Quad { bounds: to_layout.bounds(), ..renderer::Quad::default() },
                    Background::Color(Color { a: 1.0 - to_alpha, ..self.bg }),
                );
            }
            self.children[0]
                .as_widget()
                .draw(&tree.children[0], renderer, theme, style, from_layout, cursor, viewport);
            if from_alpha < 0.999 {
                renderer.fill_quad(
                    renderer::Quad { bounds: from_layout.bounds(), ..renderer::Quad::default() },
                    Background::Color(Color { a: 1.0 - from_alpha, ..self.bg }),
                );
            }
        });
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        if self.progress < 0.999 {
            return mouse::Interaction::default();
        }
        if let Some(child_layout) = layout.children().nth(1) {
            self.children[1]
                .as_widget()
                .mouse_interaction(&tree.children[1], child_layout, cursor, viewport, renderer)
        } else {
            mouse::Interaction::default()
        }
    }

    fn overlay<'b>(
        &'b mut self,
        _tree: &'b mut Tree,
        _layout: Layout<'b>,
        _renderer: &Renderer,
        _viewport: &Rectangle,
        _translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, M, Theme, Renderer>> {
        None
    }
}

// ---------------------------------------------------------------------------
// Pop: spring scale-in when `active` becomes true
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct PopState {
    active: bool,
    start: Instant,
    from: f32,
}

pub struct Pop<'a, M> {
    content: Element<'a, M>,
    active: bool,
}

impl<'a, M: 'a> Pop<'a, M> {
    pub fn new(content: impl Into<Element<'a, M>>, active: bool) -> Self {
        Self { content: content.into(), active }
    }
}

impl<'a, M: 'a> Widget<M, Theme, Renderer> for Pop<'a, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<PopState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(PopState {
            active: self.active,
            start: Instant::now() - std::time::Duration::from_secs(5),
            from: if self.active { 1.0 } else { 0.0 },
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
        let state = tree.state.downcast_mut::<PopState>();
        if state.active != self.active {
            let now = Instant::now();
            state.from = current_scale(state, now);
            state.active = self.active;
            state.start = now;
        }
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn widget::Operation) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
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
        self.content.as_widget_mut().update(&mut tree.children[0], event, layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<PopState>();
        let scale = current_scale(state, Instant::now());
        if scale <= 0.001 {
            return;
        }
        if (scale - 1.0).abs() < 0.001 {
            self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
            return;
        }
        let bounds = layout.bounds();
        let center = bounds.center();
        let transformation = Transformation::translate(center.x, center.y)
            * Transformation::scale(scale)
            * Transformation::translate(-center.x, -center.y);
        renderer.with_layer(Rectangle { x: bounds.x - 8.0, y: bounds.y - 8.0, width: bounds.width + 16.0, height: bounds.height + 16.0 }, |renderer| {
            renderer.with_transformation(transformation, |renderer| {
                self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
            });
        });
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, M, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }
}

fn current_scale(state: &PopState, now: Instant) -> f32 {
    if !state.active {
        return 0.0;
    }
    let t = motion::progress(state.start, POP, now);
    if t >= 1.0 {
        return 1.0;
    }
    let spring = Curve::SpatialFast.eval(t);
    (state.from + (1.0 - state.from) * spring).max(0.0)
}

impl<'a, M: 'a> From<Zoom<'a, M>> for Element<'a, M> {
    fn from(widget: Zoom<'a, M>) -> Self {
        Self::new(widget)
    }
}

impl<'a, M: 'a> From<Clip<'a, M>> for Element<'a, M> {
    fn from(widget: Clip<'a, M>) -> Self {
        Self::new(widget)
    }
}

impl<'a, M: 'a> From<Pop<'a, M>> for Element<'a, M> {
    fn from(widget: Pop<'a, M>) -> Self {
        Self::new(widget)
    }
}

impl<'a, M: 'a> From<Reveal<'a, M>> for Element<'a, M> {
    fn from(widget: Reveal<'a, M>) -> Self {
        Self::new(widget)
    }
}

impl<'a, M: 'a> From<Morph<'a, M>> for Element<'a, M> {
    fn from(widget: Morph<'a, M>) -> Self {
        Self::new(widget)
    }
}
