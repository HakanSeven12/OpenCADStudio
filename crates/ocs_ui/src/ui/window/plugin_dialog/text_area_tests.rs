//! API v62: a plugin's text field of several lines.

use super::*;
use crate::ui::dock::Chrome;
use crate::ui::window::plugin_panel::{PluginPanelState, edit_panels};
use iced::Point;
use iced_test::simulator::Simulator;
use ocs_plugin_api::dialog::{PanelDef, PanelStyle};

fn note() -> DialogControl {
    DialogControl::TextArea {
        id: "note".to_string(),
        label: "Note".to_string(),
        default: "Riser A".to_string(),
        lines: 3,
    }
}

/// Typing into the area under its label; the editor draws its text
/// itself, out of the simulator's reach, so it is clicked by its place.
fn type_into_note(view: Element<'_, Message>, text: &str) -> Vec<Message> {
    let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 500.0), view);
    let label = ui.find("Note").expect("the area's label").bounds();
    ui.point_at(Point::new(label.x + 20.0, label.y + label.height + 14.0));
    ui.simulate(iced_test::simulator::click());
    ui.typewrite(text);
    ui.into_messages().collect()
}

/// The user's typing reaches the plugin as `change` with the whole text;
/// a plugin's update replaces it; the response carries it.
#[test]
fn a_dialog_text_area_reports_what_the_user_types() {
    let mut state = PluginDialogState::new(DialogDef::new("Riser").with_control(note()));
    let messages = type_into_note(state.view(), "!");
    let mut last = None;
    for message in messages {
        if let Message::PluginDialog(msg @ PluginDialogMsg::TextAreaAction(..)) = message {
            if let Some(event) = state.edit(msg).expect("handled") {
                last = Some(event);
            }
        }
    }
    let (id, action, value) = last.expect("an edit reached the plugin");
    assert_eq!((id.as_str(), action), ("note", "change"));
    let Some(DialogValue::Text(text)) = value else {
        panic!("a text value");
    };
    // The click put the cursor somewhere in the default text.
    assert_eq!(text.replacen('!', "", 1), "Riser A", "{text:?}");

    state.update_values(HashMap::from([(
        "note".to_string(),
        DialogValue::Text("Line 1\nLine 2".to_string()),
    )]));
    assert_eq!(
        state.collect_response_map().get("note"),
        Some(&DialogValue::Text("Line 1\nLine 2".to_string()))
    );
}

/// A panel's area, in both styles, takes typing; the edit reaches the
/// plugin and the snapshot carries the text.
#[test]
fn a_panel_text_area_reports_what_the_user_types() {
    for style in [PanelStyle::Form, PanelStyle::Palette] {
        let def = PanelDef::new("riser", "Riser")
            .with_style(style)
            .with_control(note());
        let state = PluginPanelState::from_def(def);
        let messages = type_into_note(state.view(1, 320.0, Chrome::default()), "!");
        let mut panels = std::collections::BTreeMap::from([("riser".to_string(), state)]);
        let mut changed = false;
        for message in messages {
            if let Message::PluginPanel(msg @ PluginPanelMsg::TextAreaAction(..)) = message {
                changed |= edit_panels(&mut panels, msg).expect("handled").is_some();
            }
        }
        assert!(changed, "{style:?}");
        let snapshot = panels["riser"].snapshot(1);
        assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
        let Some(DialogValue::Text(text)) = snapshot.values.get("note") else {
            panic!("{style:?}: a text value");
        };
        assert!(text.contains('!'), "{style:?}: {text:?}");
    }
}
