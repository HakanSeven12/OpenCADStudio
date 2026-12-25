//! A text field that takes Ctrl+Z and Ctrl+Y for its own text.

use crate::ui::message::Message;
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::operation::{Focusable, Operation};
use iced::advanced::widget::{self, tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Shell};
use iced::keyboard::{self, Modifiers};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector};

/// Set when an [`undoing`] field took an undo or redo key for its own text.
static TOOK_KEY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether an [`undoing`] field took the last undo or redo key, and clear it.
/// Another field that captures the key (one that types it as a letter) has no
/// undo of its own, so the drawing's still runs.
pub fn take_undo_captured() -> bool {
    TOOK_KEY.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// `field`, showing `shown`. While it has the focus, Ctrl+Z takes back what
/// was typed in it and Ctrl+Y (or Ctrl+Shift+Z) brings that back, through
/// `on_change`; with nothing to take back the key ends here too. A field that
/// takes no text (`on_change` `None`) is left as it is.
pub fn undoing<'a>(
    field: impl Into<Element<'a, Message>>,
    shown: &str,
    on_change: Option<impl Fn(String) -> Message + 'a>,
) -> Element<'a, Message> {
    let Some(on_change) = on_change else {
        return field.into();
    };
    Element::new(Undoing {
        field: field.into(),
        shown: shown.to_string(),
        on_change: Box::new(on_change),
        escape_empties: false,
    })
}

/// An [`undoing`] field to search with: Escape empties it, and is only passed
/// on when there is nothing in it.
pub fn searching<'a>(
    field: impl Into<Element<'a, Message>>,
    shown: &str,
    on_change: Option<impl Fn(String) -> Message + 'a>,
) -> Element<'a, Message> {
    let Some(on_change) = on_change else {
        return field.into();
    };
    Element::new(Undoing {
        field: field.into(),
        shown: shown.to_string(),
        on_change: Box::new(on_change),
        escape_empties: true,
    })
}

struct Undoing<'a> {
    field: Element<'a, Message>,
    shown: String,
    on_change: Box<dyn Fn(String) -> Message + 'a>,
    escape_empties: bool,
}

impl Undoing<'_> {
    fn has_focus(&mut self, tree: &mut widget::Tree, layout: Layout<'_>, renderer: &Renderer) -> bool {
        let mut focus = HasFocus::default();
        self.field.as_widget_mut().operate(&mut tree.children[0], layout, renderer, &mut focus);
        focus.0
    }
}

#[derive(Default)]
struct Steps {
    shown: String,
    earlier: Vec<String>,
    later: Vec<String>,
    /// The field changed its text itself since the last look at it.
    typed: bool,
    /// The last change typed one character: the next one joins its step.
    typing: bool,
}

impl Steps {
    /// The field shows `now`. A text the field did not type itself belongs to
    /// something else, and what was typed before it is no longer taken back.
    fn see(&mut self, now: &str) {
        if self.shown == now {
            return;
        }
        if std::mem::take(&mut self.typed) {
            let one_more = now.chars().count() == self.shown.chars().count() + 1;
            if !(one_more && self.typing) {
                self.earlier.push(self.shown.clone());
            }
            self.typing = one_more;
        } else {
            self.earlier.clear();
            self.typing = false;
        }
        self.later.clear();
        self.shown = now.to_string();
    }

    fn step(&mut self, back: bool) -> Option<String> {
        let (from, to) = if back {
            (&mut self.earlier, &mut self.later)
        } else {
            (&mut self.later, &mut self.earlier)
        };
        let text = from.pop()?;
        to.push(std::mem::replace(&mut self.shown, text.clone()));
        self.typing = false;
        self.typed = false;
        Some(text)
    }
}

/// Whether the key is undo (`true`) or redo (`false`). A field that takes it
/// for its own text captures it, and then the drawing leaves it alone.
pub fn undo_or_redo(
    key: &keyboard::Key,
    physical_key: keyboard::key::Physical,
    modifiers: Modifiers,
) -> Option<bool> {
    if !modifiers.command() || modifiers.alt() {
        return None;
    }
    match (key.to_latin(physical_key)?, modifiers.contains(Modifiers::SHIFT)) {
        ('z', shift) => Some(!shift),
        ('y', false) => Some(false),
        _ => None,
    }
}

#[derive(Default)]
struct HasFocus(bool);

impl Operation for HasFocus {
    fn focusable(&mut self, _: Option<&widget::Id>, _: Rectangle, state: &mut dyn Focusable) {
        self.0 |= state.is_focused();
    }

    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

impl Widget<Message, Theme, Renderer> for Undoing<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Steps>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Steps { shown: self.shown.clone(), ..Steps::default() })
    }

    fn diff(&mut self, tree: &mut widget::Tree) {
        tree.state.downcast_mut::<Steps>().see(&self.shown);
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
        let step = match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key, physical_key, modifiers, .. }) => {
                undo_or_redo(key, *physical_key, *modifiers)
            }
            _ => None,
        };
        if let Some(back) = step {
            if self.has_focus(tree, layout, renderer) {
                if let Some(text) = tree.state.downcast_mut::<Steps>().step(back) {
                    shell.publish((self.on_change)(text));
                }
                TOOK_KEY.store(true, std::sync::atomic::Ordering::Relaxed);
                shell.capture_event();
            }
            return;
        }
        let escape = matches!(
            event,
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            })
        );
        if escape
            && self.escape_empties
            && !self.shown.is_empty()
            && self.has_focus(tree, layout, renderer)
        {
            tree.state.downcast_mut::<Steps>().typed = true;
            shell.publish((self.on_change)(String::new()));
            crate::ui::dropdown_list::mark_dropdown_escape_captured();
            shell.capture_event();
            return;
        }
        // The field's own messages apart: other controls publish on a key too.
        let mut messages = Vec::new();
        let mut own = shell.local(&mut messages);
        self.field.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            &mut own,
            viewport,
        );
        let edits = matches!(
            event,
            Event::Keyboard(_)
                | Event::Clipboard(_)
                | Event::InputMethod(_)
                | Event::Mouse(mouse::Event::WheelScrolled { .. })
        );
        if edits && !own.is_empty() {
            tree.state.downcast_mut::<Steps>().typed = true;
        }
        shell.merge(own, std::convert::identity);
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

    fn type_in(steps: &mut Steps, text: &str) {
        steps.typed = true;
        steps.see(text);
    }

    #[test]
    fn a_typed_run_goes_back_in_one_step_and_comes_again() {
        let mut steps = Steps::default();
        for text in ["r", "ro", "roa", "road"] {
            type_in(&mut steps, text);
        }
        type_in(&mut steps, "");
        assert_eq!(steps.step(true).as_deref(), Some("road"));
        assert_eq!(steps.step(true).as_deref(), Some(""));
        assert_eq!(steps.step(true), None);
        assert_eq!(steps.step(false).as_deref(), Some("road"));
        type_in(&mut steps, "roads");
        assert_eq!(steps.step(false), None, "typing ends what could come again");
    }

    #[test]
    fn a_text_from_elsewhere_is_not_taken_back() {
        let mut steps = Steps::default();
        type_in(&mut steps, "a");
        steps.see("Dordrecht");
        assert_eq!(steps.step(true), None);
    }

    #[test]
    fn the_undo_keys_are_ctrl_z_and_ctrl_y() {
        let press = |letter: &str, modifiers| {
            let physical =
                keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified);
            undo_or_redo(&keyboard::Key::Character(letter.into()), physical, modifiers)
        };
        assert_eq!(press("z", Modifiers::COMMAND), Some(true));
        assert_eq!(press("z", Modifiers::COMMAND | Modifiers::SHIFT), Some(false));
        assert_eq!(press("y", Modifiers::COMMAND), Some(false));
        assert_eq!(press("z", Modifiers::empty()), None);
        assert_eq!(press("a", Modifiers::COMMAND), None);
    }
}
