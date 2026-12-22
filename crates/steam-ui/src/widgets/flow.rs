//! A tiny wrapping row layout (`flex-wrap: wrap` with a gap).
//!
//! iced 0.14 has no flow/wrap widget; the library filter chips, the detail
//! info cells and the accent swatches need one so nothing gets clipped when
//! the window is narrow. Children are laid out left-to-right at their
//! natural size and wrap to a new line when they would cross the available
//! width.

use iced::advanced::widget::tree::{self, Tree};
use iced::advanced::{layout, mouse, renderer, widget, Clipboard, Layout, Shell, Widget};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector};

pub struct FlowRow<'a, M> {
    children: Vec<Element<'a, M>>,
    spacing: f32,
    line_spacing: f32,
    width: Length,
}

impl<'a, M: 'a> FlowRow<'a, M> {
    pub fn new(children: Vec<Element<'a, M>>, spacing: f32) -> Self {
        Self {
            children,
            spacing,
            line_spacing: spacing,
            width: Length::Fill,
        }
    }

    pub fn line_spacing(mut self, value: f32) -> Self {
        self.line_spacing = value;
        self
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }
}

impl<'a, M: 'a> Widget<M, Theme, Renderer> for FlowRow<'a, M> {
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
        Size { width: self.width, height: Length::Shrink }
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let max_w = limits.max().width;
        let max_w = if max_w.is_finite() { max_w } else { 100_000.0 };
        let child_limits = layout::Limits::new(Size::ZERO, Size::new(max_w, f32::INFINITY));

        let mut nodes = Vec::with_capacity(self.children.len());
        let mut x = 0.0_f32;
        let mut y = 0.0_f32;
        let mut line_h = 0.0_f32;
        let mut used_w = 0.0_f32;

        for (child, state) in self.children.iter_mut().zip(tree.children.iter_mut()) {
            let node = child.as_widget_mut().layout(state, renderer, &child_limits);
            let size = node.size();
            if x > 0.0 && x + size.width > max_w + 0.5 {
                x = 0.0;
                y += line_h + self.line_spacing;
                line_h = 0.0;
            }
            nodes.push(node.move_to(Point::new(x, y)));
            x += size.width + self.spacing;
            line_h = line_h.max(size.height);
            used_w = used_w.max(x - self.spacing);
        }

        let total_h = y + line_h;
        let width = match self.width {
            Length::Fill | Length::FillPortion(_) => max_w,
            Length::Shrink => used_w,
            _ => limits.resolve(self.width, Length::Shrink, Size::new(used_w, total_h)).width,
        };
        layout::Node::with_children(Size::new(width, total_h), nodes)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn widget::Operation) {
        for ((child, state), child_layout) in self
            .children
            .iter_mut()
            .zip(tree.children.iter_mut())
            .zip(layout.children())
        {
            child.as_widget_mut().operate(state, child_layout, renderer, operation);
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
        for ((child, state), child_layout) in self
            .children
            .iter_mut()
            .zip(tree.children.iter_mut())
            .zip(layout.children())
        {
            child.as_widget_mut().update(state, event, child_layout, cursor, renderer, clipboard, shell, viewport);
            if shell.is_event_captured() {
                return;
            }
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
        for ((child, state), child_layout) in self
            .children
            .iter()
            .zip(tree.children.iter())
            .zip(layout.children())
        {
            child.as_widget().draw(state, renderer, theme, style, child_layout, cursor, viewport);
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
        for ((child, state), child_layout) in self
            .children
            .iter()
            .zip(tree.children.iter())
            .zip(layout.children())
        {
            let interaction = child.as_widget().mouse_interaction(state, child_layout, cursor, viewport, renderer);
            if interaction != mouse::Interaction::default() {
                return interaction;
            }
        }
        mouse::Interaction::default()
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

impl<'a, M: 'a> From<FlowRow<'a, M>> for Element<'a, M> {
    fn from(flow: FlowRow<'a, M>) -> Self {
        Self::new(flow)
    }
}
