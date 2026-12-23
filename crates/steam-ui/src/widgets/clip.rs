//! A hard clip band for a fixed-height child: it hides `offset` pixels at
//! the top of the child and takes only `height` pixels of layout space. The
//! child is laid out at its natural (full) height and moved up, then drawn
//! inside a clip layer, so scrolling rows slide away in part instead of
//! popping in or out. Used by the library list to cut the top row at the
//! viewport edge without a renderer translation.

use iced::advanced::widget::tree::{self, Tree};
use iced::advanced::Renderer as _;
use iced::advanced::{layout, mouse, renderer, Clipboard, Layout, Shell, Widget};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector};

pub struct Clip<'a, M> {
    content: Element<'a, M>,
    offset: f32,
    height: f32,
}

impl<'a, M: 'a> Clip<'a, M> {
    pub fn new(content: impl Into<Element<'a, M>>) -> Self {
        Self {
            content: content.into(),
            offset: 0.0,
            height: 0.0,
        }
    }

    /// How many pixels at the top of the child are hidden.
    pub fn offset(mut self, offset: f32) -> Self {
        self.offset = offset.max(0.0);
        self
    }

    /// Height of the visible band in the layout.
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.max(0.0);
        self
    }
}

impl<'a, M: 'a> Widget<M, Theme, Renderer> for Clip<'a, M> {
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
        Size {
            width: self.content.as_widget().size().width,
            height: Length::Fixed(self.height),
        }
    }

    fn size_hint(&self) -> Size<Length> {
        self.size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let max_w = limits.max().width;
        let child_limits = layout::Limits::new(Size::ZERO, Size::new(max_w, f32::INFINITY));
        let child = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, &child_limits);
        let size = child.size();
        let height = self.height.min(size.height);
        let offset = self.offset.min(size.height);
        layout::Node::with_children(
            Size::new(size.width, height),
            vec![child.move_to(Point::new(0.0, -offset))],
        )
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn iced::advanced::widget::Operation) {
        let Some(child_layout) = layout.children().next() else {
            return;
        };
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], child_layout, renderer, operation);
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
        let Some(child_layout) = layout.children().next() else {
            return;
        };
        let bounds = layout.bounds();
        // Pointer input over the hidden part must not reach the child (it
        // would hover or click a row that is not visible there). Other
        // events (redraw ticks, keys) always pass through so ripples and
        // other motion keep running.
        if matches!(event, Event::Mouse(_) | Event::Touch(_)) {
            let inside = cursor.position().is_some_and(|p| bounds.contains(p));
            if !inside {
                return;
            }
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            child_layout,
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
        let bounds = layout.bounds();
        if bounds.height <= 0.5 {
            return;
        }
        let Some(child_layout) = layout.children().next() else {
            return;
        };
        // Clip to the visible band and pass that band down as the viewport.
        // Nested widgets that open their own layer (buttons, motion) intersect
        // their layer with the viewport, so they stay inside this clip too -
        // iced does not intersect nested layer bounds with the parent layer.
        let Some(clipped) = bounds.intersection(viewport) else {
            return;
        };
        renderer.with_layer(clipped, |renderer| {
            self.content
                .as_widget()
                .draw(&tree.children[0], renderer, theme, style, child_layout, cursor, &clipped);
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
        let bounds = layout.bounds();
        if !cursor.position().is_some_and(|p| bounds.contains(p)) {
            return mouse::Interaction::default();
        }
        let Some(child_layout) = layout.children().next() else {
            return mouse::Interaction::default();
        };
        self.content
            .as_widget()
            .mouse_interaction(&tree.children[0], child_layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, M, Theme, Renderer>> {
        let bounds = layout.bounds();
        let Some(child_layout) = layout.children().next() else {
            return None;
        };
        if child_layout.bounds().height > bounds.height + 0.01 {
            return None;
        }
        self.content
            .as_widget_mut()
            .overlay(&mut tree.children[0], child_layout, renderer, viewport, translation)
    }
}

impl<'a, M: 'a> From<Clip<'a, M>> for Element<'a, M> {
    fn from(widget: Clip<'a, M>) -> Self {
        Self::new(widget)
    }
}
