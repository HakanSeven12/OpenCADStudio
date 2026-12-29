//! A wrapper that shows its own pointer over its content: while something
//! is dragged, the rows under it show the grabbing hand (or that it can't
//! be let go there) instead of their own hand pointer. A `mouse_area`'s
//! pointer loses to its content's, so it can't do this.

use crate::ui::message::Message;
use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{layout, mouse, overlay, renderer, Layout, Shell, Widget};
use iced::{Element, Event, Length, Rectangle, Size, Theme, Vector};

struct Look<'a> {
    content: Element<'a, Message>,
    look: Option<mouse::Interaction>,
}

/// `content`, showing `look` while the pointer is over it. A part inside
/// that shows `NotAllowed` keeps it, unless `look` is `NotAllowed` too.
/// `None` leaves the content's own pointer: wrap always, so the content
/// keeps its state (a scroll place) when a drag starts or ends.
pub fn pointer_look<'a>(
    content: impl Into<Element<'a, Message>>,
    look: Option<mouse::Interaction>,
) -> Element<'a, Message> {
    Element::new(Look {
        content: content.into(),
        look,
    })
}

/// What shows over a part that shows `inner`, wrapped to show `look`.
fn shown(look: mouse::Interaction, inner: mouse::Interaction) -> mouse::Interaction {
    if inner == mouse::Interaction::NotAllowed {
        inner
    } else {
        look
    }
}

impl Widget<Message, Theme, iced::Renderer> for Look<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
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
        let inner = self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        );
        match self.look {
            Some(look) if cursor.is_over(layout.bounds()) => shown(look, inner),
            _ => inner,
        }
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}
