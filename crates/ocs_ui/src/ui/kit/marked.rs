//! A control with a mark drawn over it: a list's arrow, a search field's
//! magnifier.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{mouse, overlay, renderer, Renderer as _, Shell, Widget};
use iced::{Element, Event, Length, Rectangle, Size, Theme, Vector};

/// `control` with `mark` drawn over it, which takes no input.
///
/// Not a `stack!`: a stack gives its layers nothing once an event is
/// captured, also by a widget elsewhere. A field in one does not hear the
/// press that goes to another field, so it keeps the focus and its list
/// stays open beside the other's (#6233).
pub fn marked<'a, M: 'a>(
    control: impl Into<Element<'a, M>>,
    mark: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    Element::new(Marked {
        layers: [control.into(), mark.into()],
    })
}

struct Marked<'a, M> {
    layers: [Element<'a, M>; 2],
}

impl<M> Widget<M, Theme, iced::Renderer> for Marked<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(&mut self.layers);
    }

    fn size(&self) -> Size<Length> {
        self.layers[0].as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let [control, mark] = &mut self.layers;
        let control = control
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let size = control.size();
        let mark = mark.as_widget_mut().layout(
            &mut tree.children[1],
            renderer,
            &layout::Limits::new(Size::ZERO, size),
        );
        layout::Node::with_children(size, vec![control, mark])
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        self.layers[0].as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout.child(0),
            cursor,
            renderer,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.layers[0].as_widget().mouse_interaction(
            &tree.children[0],
            layout.child(0),
            cursor,
            viewport,
            renderer,
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.layers[0].as_widget_mut().operate(
            &mut tree.children[0],
            layout.child(0),
            renderer,
            operation,
        );
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.layers[0].as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout.child(0),
            cursor,
            viewport,
        );
        if let Some(seen) = layout.bounds().intersection(viewport) {
            renderer.with_layer(seen, |renderer| {
                self.layers[1].as_widget().draw(
                    &tree.children[1],
                    renderer,
                    theme,
                    style,
                    layout.child(1),
                    mouse::Cursor::Unavailable,
                    viewport,
                );
            });
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, iced::Renderer>> {
        self.layers[0].as_widget_mut().overlay(
            &mut tree.children[0],
            layout.child(0),
            renderer,
            viewport,
            translation,
        )
    }
}
