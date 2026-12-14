//! Tab and Shift+Tab move the keyboard focus between the text fields of the
//! dialog that has the keyboard, and never into another open dialog.

use super::Message;
use crate::app::{ModalKind, OpenCADStudio};
use crate::ui::messages::ViewportMsg;
use crate::ui::window::shortcuts::ShortcutMsg;
use iced::advanced::widget::operation::{Operation, Outcome};
use iced::futures::StreamExt;
use iced::Rectangle;

type Paragraph = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph;
type Field = iced::widget::text_input::State<Paragraph>;

/// Three text fields: one in another open dialog (Text Style), two in the
/// Dimension Style Manager. The tree has the shape the view gives it: each
/// dialog's content is a container with that dialog's focus id.
struct Fields {
    beneath: Field,
    first: Field,
    second: Field,
}

impl Fields {
    fn new() -> Self {
        Self {
            beneath: Field::new(),
            first: Field::new(),
            second: Field::new(),
        }
    }

    fn walk(&mut self, operation: &mut dyn Operation<()>) {
        let other = crate::ui::modal::dialog_focus_id(ModalKind::TextStyle);
        let dialog = crate::ui::modal::dialog_focus_id(ModalKind::DimStyle);
        let bounds = Rectangle::default();
        operation.container(None, bounds);
        operation.traverse(&mut |operation| {
            operation.container(Some(&other), bounds);
            operation.traverse(&mut |operation| {
                operation.focusable(None, bounds, &mut self.beneath);
            });
            operation.container(Some(&dialog), bounds);
            operation.traverse(&mut |operation| {
                operation.focusable(None, bounds, &mut self.first);
                operation.focusable(None, bounds, &mut self.second);
            });
        });
    }

    /// Which field has the focus: "beneath", "first", "second" or "none".
    fn focused(&self) -> &'static str {
        match (
            self.beneath.is_focused(),
            self.first.is_focused(),
            self.second.is_focused(),
        ) {
            (true, false, false) => "beneath",
            (false, true, false) => "first",
            (false, false, true) => "second",
            (false, false, false) => "none",
            _ => "more than one",
        }
    }
}

/// Send `key` to the app and run the widget operations it gives back on
/// `fields`.
fn press(app: &mut OpenCADStudio, key: &str, fields: &mut Fields) {
    let task = app.update_root(Message::Shortcut(ShortcutMsg::Pressed(key.into())));
    run(task, fields);
}

/// Run the widget operations of `task` on `fields`.
fn run(task: iced::Task<Message>, fields: &mut Fields) {
    let Some(mut stream) = iced_runtime::task::into_stream(task) else {
        return;
    };
    while let Some(action) = iced::futures::executor::block_on(stream.next()) {
        if let iced_runtime::Action::Widget(mut operation) = action {
            loop {
                fields.walk(operation.as_mut());
                match operation.finish() {
                    Outcome::Chain(next) => operation = next,
                    _ => break,
                }
            }
        }
    }
}

/// An app with the Dimension Style Manager open: it parks as a tool dialog
/// and has the keyboard, as a dialog that just opened does.
fn with_dialog_open() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.active_modal = Some(ModalKind::DimStyle);
    let _ = app.update_root(Message::Noop);
    assert_eq!(app.windows.keyboard_tool, Some(ModalKind::DimStyle));
    app
}

#[test]
fn tab_steps_through_the_fields_of_the_dialog_on_top() {
    let mut app = with_dialog_open();
    let mut fields = Fields::new();
    fields.first.focus();

    press(&mut app, "TAB", &mut fields);
    assert_eq!(fields.focused(), "second");
    // From the last field, Tab goes back to the first field of the same
    // dialog, not to the field of the other dialog.
    press(&mut app, "TAB", &mut fields);
    assert_eq!(fields.focused(), "first");
    press(&mut app, "SHIFT+TAB", &mut fields);
    assert_eq!(fields.focused(), "second");
    press(&mut app, "SHIFT+TAB", &mut fields);
    assert_eq!(fields.focused(), "first");
}

#[test]
fn tab_with_no_field_focused_goes_to_the_first_field() {
    let mut app = with_dialog_open();
    let mut fields = Fields::new();
    press(&mut app, "TAB", &mut fields);
    assert_eq!(fields.focused(), "first");
}

#[test]
fn tab_without_a_dialog_is_not_a_dialog_step() {
    // With no dialog open, Tab stays the dynamic input key.
    let mut app = OpenCADStudio::new_for_test();
    let mut fields = Fields::new();
    fields.first.focus();
    press(&mut app, "TAB", &mut fields);
    assert_ne!(fields.focused(), "second");
}

#[test]
fn tab_after_a_click_on_the_drawing_is_not_a_dialog_step() {
    // A press on the drawing gives the keyboard back to it.
    let mut app = with_dialog_open();
    let _ = app.update_root(Message::Viewport(ViewportMsg::LeftPress));
    let mut fields = Fields::new();
    fields.first.focus();
    press(&mut app, "TAB", &mut fields);
    assert_ne!(fields.focused(), "second");
}

/// Whether the main window, as it is drawn now, has the focus id of the
/// Dimension Style Manager.
fn draws_focus_id(app: &OpenCADStudio) -> bool {
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        iced::Size::new(1280.0, 800.0),
        app.view_main(),
    );
    ui.find(crate::ui::modal::dialog_focus_id(ModalKind::DimStyle))
        .is_ok()
}

#[test]
fn an_open_dialog_carries_its_focus_id() {
    let mut app = OpenCADStudio::new_for_test();
    assert!(!draws_focus_id(&app), "no dialog is open");
    app = with_dialog_open();
    assert!(draws_focus_id(&app), "the open dialog has its focus id");
}

/// A dialog in a window of its own (the desktop default) passes Tab and
/// Shift+Tab to the dialog; a text editor that took the key keeps it.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_dialog_window_passes_tab_to_its_dialog() {
    use crate::ui::messages::OsWindowMsg;
    use iced::event::Status;
    use iced::keyboard::Modifiers;
    use iced::keyboard::{key::Named, key::NativeCode, key::Physical, Event, Key, Location};
    let tab = |modifiers| {
        iced::Event::Keyboard(Event::KeyPressed {
            key: Key::Named(Named::Tab),
            modified_key: Key::Named(Named::Tab),
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location: Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        })
    };
    let id = iced::window::Id::unique();
    for (modifiers, name) in [(Modifiers::empty(), "TAB"), (Modifiers::SHIFT, "SHIFT+TAB")] {
        let message =
            crate::app::view::window_event_with_context(tab(modifiers), Status::Ignored, id, false);
        assert!(
            matches!(&message, Some(Message::OsWindow(OsWindowMsg::Key(window, key)))
                if *window == id && key == name),
            "{name}"
        );
    }
    let captured = crate::app::view::window_event_with_context(
        tab(Modifiers::empty()),
        Status::Captured,
        id,
        false,
    );
    assert!(captured.is_none(), "a text editor keeps Tab");
}

/// Tab in the window of its own of a dialog steps through that dialog's
/// fields.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn tab_in_a_dialog_window_steps_through_its_fields() {
    use crate::ui::messages::{ModalMsg, OsWindowMsg};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.windows.main_window = Some(iced::window::Id::unique());
    app.active_modal = Some(ModalKind::DimStyle);
    let _ = app.update_root(Message::Noop);
    let _ = app.update_root(Message::ToolWindow(
        ModalKind::DimStyle,
        Box::new(Message::Modal(ModalMsg::ContentResized(iced::Size::new(
            980.0, 660.0,
        )))),
    ));
    let window = app
        .windows
        .os_windows
        .first()
        .copied()
        .expect("its own window");
    let mut fields = Fields::new();
    fields.first.focus();
    let task = app.update_root(Message::OsWindow(OsWindowMsg::Key(window.id, "TAB".into())));
    run(task, &mut fields);
    assert_eq!(fields.focused(), "second");
    let task = app.update_root(Message::OsWindow(OsWindowMsg::Key(
        window.id,
        "SHIFT+TAB".into(),
    )));
    run(task, &mut fields);
    assert_eq!(fields.focused(), "first");
    // The window shows the dialog with its focus id.
    let view = app.os_window_view(window.id).expect("the dialog's window");
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        iced::Size::new(980.0, 660.0),
        view,
    );
    assert!(ui
        .find(crate::ui::modal::dialog_focus_id(ModalKind::DimStyle))
        .is_ok());
}
