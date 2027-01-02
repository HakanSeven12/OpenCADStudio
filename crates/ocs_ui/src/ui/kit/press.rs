//! A wrapper that sends a message when its content is pressed, before the
//! content sees the press. A `mouse_area` hears a press only when nothing
//! inside captured it; a text field or a context menu always captures, so
//! a grid row's value cell (select the row) or a list row under a context
//! menu (select it before the menu opens) uses this instead.

use crate::ui::message::Message;
use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{layout, mouse, overlay, renderer, Layout, Shell, Widget};
use iced::{Element, Event, Length, Rectangle, Size, Theme, Vector};

struct PressFirst<'a> {
    content: Element<'a, Message>,
    /// The button it hears; `None` for the left and the right one.
    button: Option<mouse::Button>,
    message: Sent<'a>,
}

/// What a press sends: a message, or one made from where it was.
enum Sent<'a> {
    Fixed(Box<Message>),
    /// Not on a press: when the left button is let go, wherever that is.
    Release(Box<Message>),
    At(Box<dyn Fn(iced::Point, Size) -> Message + 'a>),
}

/// `content`, sending `message` when `button` is pressed over it, before
/// `content` handles the press.
pub fn press_first<'a>(
    content: impl Into<Element<'a, Message>>,
    button: mouse::Button,
    message: Message,
) -> Element<'a, Message> {
    Element::new(PressFirst {
        content: content.into(),
        button: Some(button),
        message: Sent::Fixed(Box::new(message)),
    })
}

/// `content`, sending `at(point, size)` on a left or right press over it,
/// before `content` handles the press: the point inside `content` and its
/// size, for a menu that `content` opens over itself.
pub fn press_at<'a>(
    content: impl Into<Element<'a, Message>>,
    at: impl Fn(iced::Point, Size) -> Message + 'a,
) -> Element<'a, Message> {
    Element::new(PressFirst {
        content: content.into(),
        button: None,
        message: Sent::At(Box::new(at)),
    })
}

/// `content`, sending `message` when the left button is let go, after
/// `content` handled that: over it, next to it or outside the window. It
/// always hears it: one that only listens once a press is handled misses
/// a click that ends before the window is drawn again.
pub fn released<'a>(
    content: impl Into<Element<'a, Message>>,
    message: Message,
) -> Element<'a, Message> {
    Element::new(PressFirst {
        content: content.into(),
        button: None,
        message: Sent::Release(Box::new(message)),
    })
}

impl Widget<Message, Theme, iced::Renderer> for PressFirst<'_> {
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
        if let Event::Mouse(mouse::Event::ButtonPressed(button)) = event {
            let bounds = layout.bounds();
            let heard = match self.button {
                Some(heard) => *button == heard,
                None => matches!(button, mouse::Button::Left | mouse::Button::Right),
            } && !matches!(self.message, Sent::Release(_));
            if let Some(p) = cursor.position_over(bounds).filter(|_| heard) {
                shell.publish(match &self.message {
                    Sent::Fixed(message) | Sent::Release(message) => message.as_ref().clone(),
                    Sent::At(at) => at(
                        iced::Point::new(p.x - bounds.x, p.y - bounds.y),
                        bounds.size(),
                    ),
                });
            }
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            shell,
            viewport,
        );
        if let Sent::Release(message) = &self.message {
            if matches!(
                event,
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                    | Event::Touch(iced::touch::Event::FingerLifted { .. })
            ) {
                shell.publish(message.as_ref().clone());
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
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

#[cfg(test)]
mod tests {
    use crate::ui::message::Message;
    use crate::ui::properties::PropMsg;
    use crate::ui::style::kit_metrics as km;

    /// A press in a grid row's value field selects the row, although the
    /// field captures the press (a `mouse_area` would never hear it).
    #[test]
    fn a_press_in_the_value_field_selects_the_row() {
        let row = crate::ui::kit::row_view(
            crate::ui::kit::name_text("Hyperlink"),
            crate::ui::kit::read_only_field("https://example.org"),
            false,
            Some(Message::Prop(PropMsg::RowSelect("Misc/Hyperlink".into()))),
        );
        let mut ui = iced_test::simulator(row);
        let name = ui.find("Hyperlink").expect("name cell present");
        let bounds = name.visible_bounds().expect("name visible");
        ui.point_at(iced::Point::new(
            bounds.x + km::NAME_COL_W + 2.0 * km::INDENT,
            bounds.center_y(),
        ));
        ui.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
            iced::mouse::Button::Left,
        ))]);
        let selected = ui.into_messages().any(
            |m| matches!(m, Message::Prop(PropMsg::RowSelect(ref key)) if key == "Misc/Hyperlink"),
        );
        assert!(selected, "the row is selected");
    }

    /// A click that ends before the window is drawn again is heard, also
    /// where the pointer went off the content meanwhile.
    #[test]
    fn letting_go_is_always_heard() {
        use iced::mouse::{Button, Event};
        let held = super::released(crate::ui::kit::name_text("Hyperlink"), Message::Noop);
        let mut ui = iced_test::simulator(held);
        ui.point_at(iced::Point::new(2.0, 2.0));
        ui.simulate([iced::Event::Mouse(Event::ButtonPressed(Button::Left))]);
        ui.point_at(iced::Point::new(-50.0, -50.0));
        ui.simulate([iced::Event::Mouse(Event::ButtonReleased(Button::Left))]);
        let heard = ui.into_messages().filter(|m| matches!(m, Message::Noop));
        assert_eq!(heard.count(), 1);
    }
}
