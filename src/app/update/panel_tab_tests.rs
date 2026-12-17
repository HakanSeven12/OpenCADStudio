//! Tab and Shift+Tab after a press in a panel step through the controls of that
//! panel; without one, Tab stays the key of the drawing.

use super::Message;
use crate::app::OpenCADStudio;
use crate::ui::dock::{DockMsg, PanelId};
use crate::ui::messages::ViewportMsg;
use crate::ui::panel_focus::panel_focus_id;
use crate::ui::properties::PropMsg;
use crate::ui::window::shortcuts::ShortcutMsg;
use iced::advanced::widget::operation::{Operation, Outcome};
use iced::futures::StreamExt;
use iced::Rectangle;

type Paragraph = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph;
type Field = iced::widget::text_input::State<Paragraph>;

const PANEL: PanelId = PanelId::NamedSelections;

/// The command line, two fields in [`PANEL`] and one in another panel, in
/// the shape the view gives the tree: each panel's content is a container
/// with that panel's focus id.
struct Fields {
    command_line: Field,
    first: Field,
    second: Field,
    other: Field,
}

impl Fields {
    fn new() -> Self {
        Self {
            command_line: Field::new(),
            first: Field::new(),
            second: Field::new(),
            other: Field::new(),
        }
    }

    fn walk(&mut self, operation: &mut dyn Operation<()>) {
        let (panel, other) = (panel_focus_id(PANEL), panel_focus_id(PanelId::Files));
        let bounds = Rectangle::default();
        operation.container(None, bounds);
        operation.traverse(&mut |operation| {
            operation.container(Some(&panel), bounds);
            operation.traverse(&mut |operation| {
                // A row in the panel: its fields are still in the panel.
                operation.container(None, bounds);
                operation.traverse(&mut |operation| {
                    operation.focusable(None, bounds, &mut self.first);
                });
                operation.focusable(None, bounds, &mut self.second);
            });
            operation.container(Some(&other), bounds);
            operation.traverse(&mut |operation| {
                operation.focusable(None, bounds, &mut self.other);
            });
            operation.focusable(None, bounds, &mut self.command_line);
        });
    }

    fn focused(&self) -> Vec<&'static str> {
        [
            ("command line", &self.command_line),
            ("first", &self.first),
            ("second", &self.second),
            ("other", &self.other),
        ]
        .into_iter()
        .filter(|(_, field)| field.is_focused())
        .map(|(name, _)| name)
        .collect()
    }
}

/// Runs `task`: its widget operations on `fields`, its messages in the app.
/// Returns whether a field the focus left was told to apply its text.
fn run(app: &mut OpenCADStudio, task: iced::Task<Message>, fields: &mut Fields) -> bool {
    let mut applied = false;
    let mut tasks = vec![task];
    while let Some(task) = tasks.pop() {
        let Some(mut stream) = iced_runtime::task::into_stream(task) else {
            continue;
        };
        while let Some(action) = iced::futures::executor::block_on(stream.next()) {
            match action {
                iced_runtime::Action::Widget(mut operation) => loop {
                    fields.walk(operation.as_mut());
                    match operation.finish() {
                        Outcome::Chain(next) => operation = next,
                        _ => break,
                    }
                },
                iced_runtime::Action::Output(message) => {
                    applied |= matches!(message, Message::Prop(PropMsg::FocusMoved));
                    // Only the answer about the focus matters here.
                    if matches!(message, Message::Dock(DockMsg::PanelTab { .. })) {
                        tasks.push(app.update_root(message));
                    }
                }
                _ => {}
            }
        }
    }
    applied
}

fn press(app: &mut OpenCADStudio, key: &str, fields: &mut Fields) -> bool {
    let task = app.update_root(Message::Shortcut(ShortcutMsg::Pressed(key.into())));
    run(app, task, fields)
}

/// An app with [`PANEL`] open and pressed.
fn with_panel_pressed() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.dock_set_open(PANEL, true);
    assert!(app.dock_panel_on_screen(PANEL));
    let _ = app.update_root(Message::Dock(DockMsg::PanelPressed(PANEL)));
    app
}

#[test]
fn tab_steps_through_the_fields_of_the_panel_pressed() {
    let mut app = with_panel_pressed();
    let mut fields = Fields::new();
    fields.first.focus();

    assert!(
        press(&mut app, "TAB", &mut fields),
        "the field it left applies its text"
    );
    assert_eq!(fields.focused(), ["second"]);
    press(&mut app, "TAB", &mut fields);
    assert_eq!(fields.focused(), ["first"], "not into the other panel");
    press(&mut app, "SHIFT+TAB", &mut fields);
    assert_eq!(fields.focused(), ["second"]);
}

#[test]
fn tab_after_a_press_on_no_field_goes_to_the_first() {
    let mut app = with_panel_pressed();
    let mut fields = Fields::new();
    press(&mut app, "TAB", &mut fields);
    assert_eq!(fields.focused(), ["first"]);
}

#[test]
fn tab_without_a_press_in_a_panel_stays_with_the_drawing() {
    let mut app = with_panel_pressed();
    let _ = app.update_root(Message::Viewport(ViewportMsg::LeftPress));
    let mut fields = Fields::new();
    fields.first.focus();
    assert!(!press(&mut app, "TAB", &mut fields));
    assert_ne!(fields.focused(), ["second"]);
}

#[test]
fn tab_goes_to_the_drawing_once_the_command_line_has_the_focus() {
    let mut app = with_panel_pressed();
    let mut fields = Fields::new();
    fields.command_line.focus();
    press(&mut app, "TAB", &mut fields);
    assert!(!fields.first.is_focused());
    assert_eq!(
        app.windows.keyboard_panel, None,
        "the panel gave the key up"
    );
}

#[test]
fn a_running_command_keeps_tab_unless_a_field_of_the_panel_has_the_cursor() {
    let mut app = with_panel_pressed();
    app.automation_op(r#"{"op":"run","cmd":"LINE"}"#);
    assert!(app.tabs[app.active_tab].active_cmd.is_some());
    let _ = app.update_root(Message::Dock(DockMsg::PanelPressed(PANEL)));
    let mut fields = Fields::new();
    fields.first.focus();
    press(&mut app, "TAB", &mut fields);
    assert_eq!(fields.focused(), ["second"]);

    let mut fields = Fields::new();
    press(&mut app, "TAB", &mut fields);
    assert!(!fields.first.is_focused());
}

#[test]
fn a_closed_panel_gives_tab_up() {
    let mut app = with_panel_pressed();
    let _ = app.dock_set_open(PANEL, false);
    assert_eq!(app.windows.keyboard_panel, None);
}

/// A press on a text field of the panel as it is drawn, which takes the
/// press for itself, still tells the app which panel it is in.
#[test]
fn a_press_in_the_panel_as_drawn_names_it() {
    let app = with_panel_pressed();
    let tab = &app.tabs[app.active_tab];
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        iced::Size::new(320.0, 600.0),
        app.panel_body(PanelId::QuickCalc, 320.0, false, tab),
    );
    assert!(ui.find(panel_focus_id(PanelId::QuickCalc)).is_ok());
    let field = ui
        .find(
            |candidate: iced_test::selector::Candidate<'_>| match candidate {
                iced_test::selector::Candidate::TextInput { visible_bounds, .. } => visible_bounds,
                _ => None,
            },
        )
        .expect("QuickCalc has an input field");
    ui.point_at(field.center());
    let _ = ui.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
        iced::mouse::Button::Left,
    ))]);
    assert!(ui.into_messages().any(|message| matches!(
        message,
        Message::Dock(DockMsg::PanelPressed(PanelId::QuickCalc))
    )));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn tab_in_a_panels_own_window_steps_through_it() {
    use crate::ui::messages::OsWindowMsg;
    let mut app = with_panel_pressed();
    app.windows.main_window = Some(iced::window::Id::unique());
    let _ = app.detach_panel(PANEL);
    let _ = app.update_root(Message::Noop);
    let window = app.windows.os_windows.first().expect("its own window").id;
    let mut fields = Fields::new();
    fields.first.focus();
    let task = app.update_root(Message::OsWindow(OsWindowMsg::Key(window, "TAB".into())));
    assert!(run(&mut app, task, &mut fields));
    assert_eq!(fields.focused(), ["second"]);

    // A press there does not give the panel the main window's Tab.
    app.windows.keyboard_panel = None;
    let _ = app.update_root(Message::Dock(DockMsg::PanelPressed(PANEL)));
    assert_eq!(app.windows.keyboard_panel, None);
}

/// The stops of `panel` as it is drawn, in the order of Tab: the bounds of
/// each, and whether it is a text field.
fn stops(app: &OpenCADStudio, panel: PanelId) -> Vec<(Rectangle, bool)> {
    use iced_test::selector::Candidate;
    use std::sync::{Arc, Mutex};
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        iced::Size::new(420.0, 900.0),
        app.panel_body(panel, 420.0, false, &app.tabs[app.active_tab]),
    );
    let found = Arc::new(Mutex::new((Vec::new(), Vec::new())));
    let seen = Arc::clone(&found);
    // Finds nothing, so the search goes through the whole panel.
    let _ = ui.find(move |candidate: Candidate<'_>| -> Option<Rectangle> {
        let mut seen = seen.lock().unwrap();
        match candidate {
            Candidate::Focusable { bounds, .. } => seen.0.push(bounds),
            Candidate::TextInput { bounds, .. } => seen.1.push(bounds),
            _ => {}
        }
        None
    });
    let (stops, fields) = &*found.lock().unwrap();
    stops
        .iter()
        .map(|bounds| (*bounds, fields.contains(bounds)))
        .collect()
}

/// The Layer Manager's stops that are no text field, with `layers` layers
/// beside layer 0.
fn layer_manager_buttons(layers: usize) -> usize {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    for n in 0..layers {
        let mut layer = document::tables::Layer::new(format!("L{n}"));
        layer.handle = doc.allocate_handle();
        let _ = doc.layers.add(layer);
    }
    let _ = app.dock_set_open(PanelId::Layers, true);
    app.sync_layer_panel(i);
    assert_eq!(app.tabs[i].layers.layers.len(), layers + 1);
    let stops = stops(&app, PanelId::Layers);
    stops.iter().filter(|(_, field)| !field).count()
}

#[test]
fn more_layers_add_no_buttons_to_the_stops_of_the_layer_manager() {
    let few = layer_manager_buttons(1);
    assert!(few > 0, "the toolbar is reached");
    assert_eq!(layer_manager_buttons(11), few);
}

#[test]
fn tab_passes_over_the_title_bar_and_the_keys_of_the_calculator() {
    let mut app = with_panel_pressed();
    let _ = app.dock_set_open(PanelId::QuickCalc, true);
    let stops = stops(&app, PanelId::QuickCalc);
    let title_bar = crate::ui::style::kit_metrics::TITLE_BUTTON;
    assert!(stops.iter().all(|(bounds, _)| bounds.y > title_bar));
    let input = stops.iter().position(|(_, field)| *field).unwrap();
    assert_eq!(
        stops.len() - input - 1,
        3,
        "only the memory buttons follow the input"
    );
}

#[test]
fn tab_goes_from_field_to_field_in_a_row_of_the_traverse_editor() {
    let mut app = with_panel_pressed();
    let _ = app.dock_set_open(PanelId::TraverseEditor, true);
    let stops = stops(&app, PanelId::TraverseEditor);
    let first = stops.iter().position(|(_, field)| *field).unwrap();
    let last = stops.iter().rposition(|(_, field)| *field).unwrap();
    assert!(last > first);
    assert!(stops[first..=last].iter().all(|(_, field)| *field));
}

/// Space on a button of a panel that has the focus presses the button, and
/// does not run the last command again: the drawing gets only the keys that
/// no widget took.
#[test]
fn space_on_a_focused_button_of_a_panel_is_no_key_of_the_drawing() {
    use iced::event::Status;
    use iced_test::core::{renderer::Headless, shell, window};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    let mut app = with_panel_pressed();
    let _ = app.dock_set_open(PanelId::QuickCalc, true);
    let mut renderer = iced::futures::executor::block_on(iced::Renderer::new(
        iced_test::core::renderer::Settings::default(),
        Some("tiny-skia"),
    ))
    .expect("headless renderer");
    let panel = app.panel_body(PanelId::QuickCalc, 320.0, false, &app.tabs[app.active_tab]);
    let size = iced::Size::new(320.0, 600.0);
    let mut ui = UserInterface::build(panel, size, Cache::default(), &mut renderer);
    let space =
        iced_test::simulator::press_key(iced::keyboard::key::Named::Space, Some(" ".into()));
    let press = |ui: &mut UserInterface<'_, Message, iced::Theme, iced::Renderer>,
                 renderer: &mut iced::Renderer| {
        let mut messages = Vec::new();
        let (_, statuses) = ui.update(
            &window::Headless,
            &shell::Waker::noop(),
            std::slice::from_ref(&space),
            iced::mouse::Cursor::Unavailable,
            renderer,
            &mut messages,
        );
        (messages.len(), statuses[0])
    };
    assert_eq!(
        press(&mut ui, &mut renderer),
        (0, Status::Ignored),
        "no focus yet"
    );

    let step = app.panel_focus_step(PanelId::QuickCalc, true);
    let mut actions = iced_runtime::task::into_stream(step).expect("a focus step");
    while let Some(action) = iced::futures::executor::block_on(actions.next()) {
        if let iced_runtime::Action::Widget(mut operation) = action {
            loop {
                ui.operate(&renderer, operation.as_mut());
                match operation.finish() {
                    Outcome::Chain(next) => operation = next,
                    _ => break,
                }
            }
        }
    }
    assert_eq!(press(&mut ui, &mut renderer), (1, Status::Captured));
}
