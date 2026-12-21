//! A tiny wrapping row layout (`flex-wrap: wrap` with a gap).
//!
//! iced 0.14 has no flow/wrap widget; the library filter chips and the
//! detail info cells need one so nothing gets clipped when the window is
//! narrow. Children are laid out left-to-right at their natural size and
//! wrap to a new line when they would cross the available width.

use iced::advanced::widget::tree::{self, Tree};
use iced::advanced::{layout, mouse, renderer, widget, Clipboard, Layout, Shell, Widget};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector};

pub struct FlowRow<'a, M> {
    children: Vec<Element<'a, M>>,
    spacing: f32,
    line_spacing: f32,
    width: Length,
    align_x: iced::Alignment,
}

impl<'a, M: 'a> FlowRow<'a, M> {
    pub fn new(children: Vec<Element<'a, M>>, spacing: f32) -> Self {
        Self {
            children,
            spacing,
            line_spacing: spacing,
            width: Length::Fill,
            align_x: iced::Alignment::Start,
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

    pub fn align_x(mut self, align_x: iced::Alignment) -> Self {
        self.align_x = align_x;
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

        // First pass: lay out every child at its natural size.
        let mut laid_out = Vec::with_capacity(self.children.len());
        for (i, child) in self.children.iter_mut().enumerate() {
            let node = child.as_widget_mut().layout(&mut tree.children[i], renderer, &child_limits);
            laid_out.push(node);
        }

        // Second pass: wrap into lines.
        let mut line_widths: Vec<f32> = Vec::new();
        let mut line_starts: Vec<usize> = Vec::new();
        for (i, node) in laid_out.into_iter().enumerate() {
            let size = node.size();
            if x > 0.0 && x + size.width > max_w + 0.5 {
                line_widths.push(x - self.spacing);
                line_starts.push(nodes.len());
                x = 0.0;
                y += line_h + self.line_spacing;
                line_h = 0.0;
            }
            let placed = node.move_to(Point::new(x, y));
            nodes.push(placed);
            x += size.width + self.spacing;
            line_h = line_h.max(size.height);
            used_w = used_w.max(x - self.spacing);
            let _ = i;
        }
        if x > 0.0 {
            line_widths.push(x - self.spacing);
        }

        // Re-centre lines when asked (used by empty-state hints).
        if self.align_x == iced::Alignment::Center {
            let mut line_idx = 0usize;
            let mut start = 0usize;
            let mut current_y: Option<f32> = None;
            for i in 0..nodes.len() {
                let node_y = nodes[i].bounds().y;
                if current_y != Some(node_y) {
                    if line_idx < line_starts.len() {
                        start = line_starts[line_idx];
                    }
                    current_y = Some(node_y);
                    line_idx += 1;
                }
                if let Some(lw) = line_widths.get(line_idx.saturating_sub(1)) {
                    let shift = ((max_w - lw) / 2.0).max(0.0);
                    if shift > 0.01 && i >= start {
                        let b = nodes[i].bounds();
                        nodes[i] = nodes[i].clone().move_to(Point::new(b.x + shift, b.y));
                    }
                }
            }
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
