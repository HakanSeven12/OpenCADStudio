//! A text field whose number the wheel changes.

use crate::ui::message::Message;
use iced::advanced::layout::{self, Layout};
use iced::advanced::text::Renderer as TextRenderer;
use iced::advanced::widget::{self, tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Shell};
use iced::widget::text_input;
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector};

/// What a touchpad scrolls in the place of one notch of a wheel.
const PIXELS_PER_NOTCH: f32 = 40.0;

/// Wheel notches in a scroll, up positive.
pub fn notches(delta: mouse::ScrollDelta) -> f32 {
    match delta {
        mouse::ScrollDelta::Lines { y, .. } => y,
        mouse::ScrollDelta::Pixels { y, .. } => y / PIXELS_PER_NOTCH,
    }
}

/// `field`, showing `shown`, with a wheel that walks over `steps`: numbers
/// from small to large, as they are to be written. Turned over the field
/// while it has the focus, each notch takes the next larger (up) or smaller
/// (down) step and sends it through `on_step`; the list around the field then
/// stays where it is. A field without focus lets the wheel pass, and so does
/// one that takes no text (`on_step` `None`).
pub fn stepped<'a>(
    field: text_input::TextInput<'a, Message>,
    shown: &'a str,
    steps: &'a [String],
    on_step: Option<impl Fn(String) -> Message + 'a>,
) -> Element<'a, Message> {
    let Some(on_step) = on_step.filter(|_| !steps.is_empty()) else {
        return field.into();
    };
    Element::new(Stepped { field: field.into(), shown, steps, on_step: Box::new(on_step) })
}

struct Stepped<'a> {
    field: Element<'a, Message>,
    shown: &'a str,
    steps: &'a [String],
    on_step: Box<dyn Fn(String) -> Message + 'a>,
}

#[derive(Default)]
struct Turning {
    /// The part of a notch a touchpad scrolled so far.
    part: f32,
    /// The text the field showed when the wheel turned, and the step taken
    /// since: turns can follow one another before the field shows them.
    since: Option<(String, String)>,
}

/// The step `by` places above (or below) the number `from`, no further than
/// the last one; `None` when there is none that way.
fn step_from<'a>(from: &str, steps: &'a [String], by: i32) -> Option<&'a String> {
    use crate::ui::window::plugin_dialog::plugin_number as number;
    let at = number(from)?;
    let clear = at.abs() * 1e-6;
    let beyond = |step: &&String| {
        number(step).is_some_and(|step| if by > 0 { step > at + clear } else { step < at - clear })
    };
    let places = by.unsigned_abs() as usize;
    if by > 0 {
        steps.iter().filter(beyond).take(places).last()
    } else {
        steps.iter().rev().filter(beyond).take(places).last()
    }
}

impl Widget<Message, Theme, Renderer> for Stepped<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Turning>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Turning::default())
    }

    fn diff(&mut self, tree: &mut widget::Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.field));
    }

    fn size(&self) -> Size<Length> {
        self.field.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.field.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let field = &mut tree.children[0];
        self.field.as_widget_mut().update(field, event, layout, cursor, renderer, shell, viewport);
        let Event::Mouse(mouse::Event::WheelScrolled { delta }) = event else { return };
        let focused = field
            .state
            .downcast_ref::<text_input::State<<Renderer as TextRenderer>::Paragraph>>()
            .is_focused();
        let turning = tree.state.downcast_mut::<Turning>();
        if !focused || !cursor.is_over(layout.bounds()) {
            turning.part = 0.0;
            return;
        }
        shell.capture_event();
        let by = notches(*delta);
        if by * turning.part < 0.0 {
            turning.part = 0.0;
        }
        turning.part += by;
        let whole = turning.part.trunc();
        if whole == 0.0 {
            return;
        }
        turning.part -= whole;
        let now = match &turning.since {
            Some((shown, taken)) if shown == self.shown => taken,
            _ => self.shown,
        };
        if let Some(step) = step_from(now, self.steps, whole as i32) {
            turning.since = Some((self.shown.to_owned(), step.clone()));
            shell.publish((self.on_step)(step.clone()));
        }
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.field.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.field.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.field.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut widget::Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.field.as_widget_mut().overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_scrolling_counts_in_notches() {
        assert_eq!(notches(mouse::ScrollDelta::Lines { x: 0.0, y: -2.0 }), -2.0);
        assert_eq!(notches(mouse::ScrollDelta::Pixels { x: 0.0, y: 80.0 }), 2.0);
    }

    #[test]
    fn a_step_is_the_next_one_and_stops_at_the_last() {
        let steps: Vec<String> = ["0,08", "0,1", "0,25", "0,5"].map(String::from).to_vec();
        let from = |text: &str, by: i32| step_from(text, &steps, by).map(String::as_str);
        assert_eq!(from("0,08", 1), Some("0,1"));
        assert_eq!(from("0.3", 1), Some("0,5"));
        assert_eq!(from("0,3", -1), Some("0,25"));
        assert_eq!(from("0,08", 2), Some("0,25"));
        assert_eq!(from("0,25", 9), Some("0,5"));
        assert_eq!(from("0,5", 1), None);
        assert_eq!(from("0,01", -1), None);
        assert_eq!(from("", 1), None);
    }
}
