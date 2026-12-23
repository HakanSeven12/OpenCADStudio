//! Typing in a plugin panel that the plugin keeps registering again.

use super::*;
use crate::app::Message;
use crate::ui::window::plugin_panel::PluginPanelMsg;
use iced::keyboard::{Key, Modifiers, key::Named};
use iced_test::runtime::user_interface::{Cache, UserInterface};
use ocs_plugin_api::dialog::{DialogControl, PanelDef};

const PANEL: &str = "search";
const FIELD: &str = "place";

fn text_field(default: &str) -> DialogControl {
    DialogControl::Text { id: FIELD.into(), label: "Place".into(), default: default.into() }
}

fn text_area(default: &str) -> DialogControl {
    DialogControl::TextArea {
        id: FIELD.into(),
        label: "Place".into(),
        default: default.into(),
        lines: 3,
    }
}

/// The user at the panel, and the plugin that registers it again.
struct Session {
    app: OpenCADStudio,
    field: fn(&str) -> DialogControl,
    found: usize,
    cache: Option<Cache>,
    renderer: iced::Renderer,
}

impl Session {
    /// The panel as it first opens, the cursor in its field.
    fn start(field: fn(&str) -> DialogControl, default: &str) -> Self {
        use iced_test::core::renderer::Headless;
        use iced_test::core::widget::operation::{Operation, Outcome, focusable};

        let mut app = OpenCADStudio::new_for_test();
        app.tabs[0].is_start = false;
        let renderer = iced::futures::executor::block_on(iced::Renderer::new(
            Default::default(),
            Some("tiny-skia"),
        ))
        .expect("headless renderer");
        let mut session = Self { app, field, found: 0, cache: None, renderer };
        session.register(default);
        // Tells the plugins which drawing and selection they start with.
        session.send(PluginPanelMsg::SectionToggle(PANEL.into(), "none".into()));
        let view = session.app.plugin_panels[PANEL].view(1, 300.0, Default::default());
        let mut ui = UserInterface::build(view, SIZE, Cache::default(), &mut session.renderer);
        let mut step: Box<dyn Operation> = Box::new(focusable::focus_next());
        loop {
            ui.operate(&session.renderer, step.as_mut());
            let Outcome::Chain(next) = step.finish() else { break };
            step = next;
        }
        session.cache = Some(ui.into_cache());
        session
    }

    /// The plugin registers the panel with `text` in the field and another
    /// result count than before.
    fn register(&mut self, text: &str) {
        self.found += 1;
        let panel = PanelDef::new(PANEL, "Search").with_control((self.field)(text)).with_control(
            DialogControl::Label {
                id: "found".into(),
                text: format!("{} found", self.found),
                align_h: None,
            },
        );
        assert!(HostSession::new(&mut self.app, 0).register_panel_for_plugin("OWNER", panel));
    }

    fn send(&mut self, msg: PluginPanelMsg) {
        let _ = self.app.update(Message::PluginPanel(msg));
    }

    fn press(&mut self, key: Key, modifiers: Modifiers) {
        use iced_test::core::{shell, window};

        let view = self.app.plugin_panels[PANEL].view(1, 300.0, Default::default());
        let cache = self.cache.take().expect("the panel is shown");
        let mut ui = UserInterface::build(view, SIZE, cache, &mut self.renderer);
        let text = match &key {
            Key::Character(text) => Some(text.clone()),
            _ => None,
        };
        let held = iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(modifiers));
        let pressed = iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            text,
            key: key.clone(),
            modified_key: key,
            physical_key: iced::keyboard::key::Physical::Unidentified(
                iced::keyboard::key::NativeCode::Unidentified,
            ),
            location: iced::keyboard::Location::Standard,
            modifiers,
            repeat: false,
        });
        let mut messages = Vec::new();
        let _ = ui.update(
            &window::Headless,
            &shell::Waker::noop(),
            &[held, pressed],
            iced::mouse::Cursor::Unavailable,
            &mut self.renderer,
            &mut messages,
        );
        self.cache = Some(ui.into_cache());
        for message in messages {
            let _ = self.app.update(message);
        }
    }

    fn type_text(&mut self, text: &str) {
        for letter in text.chars() {
            self.press(Key::Character(letter.to_string().into()), Modifiers::empty());
        }
    }

    fn shown(&self) -> &str {
        &self.app.plugin_panels[PANEL].text_values[FIELD]
    }
}

const SIZE: iced::Size = iced::Size::new(300.0, 400.0);

/// The plugin is one key behind all the time. No letter is lost, the cursor
/// stays where the user put it and what they selected stays selected.
#[test]
fn typing_goes_on_while_the_plugin_registers_the_panel_again() {
    let _one = crate::headless_ui_lock();
    for field in [text_field, text_area] {
        let mut session = Session::start(field, "");
        for (letter, heard) in [("w", ""), ("t", "w"), ("e", "wt"), ("r", "wte")] {
            session.type_text(letter);
            session.register(heard);
        }
        assert_eq!(session.shown(), "wter");

        for _ in 0..3 {
            session.press(Key::Named(Named::ArrowLeft), Modifiers::empty());
        }
        session.register("wte");
        session.type_text("a");
        assert_eq!(session.shown(), "water", "the cursor moved");

        session.press(Key::Named(Named::ArrowLeft), Modifiers::SHIFT);
        session.register("wter");
        session.type_text("A");
        assert_eq!(session.shown(), "wAter", "the selection was lost");

        // The plugin has heard everything; what it shows next is its own.
        session.register("wAter");
        session.register("Wateringen");
        assert_eq!(session.shown(), "Wateringen");
        session.register("");
        assert_eq!(session.shown(), "");
    }
}

/// A button ends the typing: the plugin may then show the text the field
/// started with.
#[test]
fn a_plugin_empties_a_field_after_a_button() {
    let _one = crate::headless_ui_lock();
    let mut session = Session::start(text_field, "");
    session.type_text("wa");
    session.register("w");
    assert_eq!(session.shown(), "wa");

    session.send(PluginPanelMsg::ButtonClick(PANEL.into(), "clear_place".into(), None));
    session.register("");
    assert_eq!(session.shown(), "");
}

/// A text typed for one object does not stay behind on the next one, also
/// when that object has the value the field started with.
#[test]
fn a_field_shows_the_value_of_the_object_picked_next() {
    let _one = crate::headless_ui_lock();
    let mut session = Session::start(text_field, "0.00");
    session.type_text("5");
    assert_ne!(session.shown(), "0.00");

    let line = document::entities::Line::from_points(
        document::types::Vector3::new(0.0, 0.0, 0.0),
        document::types::Vector3::new(1.0, 0.0, 0.0),
    );
    let picked = session.app.tabs[0].scene.add_entity(EntityType::Line(line));
    session.app.tabs[0].scene.replace_selection_exact(&[picked]);
    session.app.notify_plugins_selection_changed();
    session.register("0.00");
    assert_eq!(session.shown(), "0.00");
}
