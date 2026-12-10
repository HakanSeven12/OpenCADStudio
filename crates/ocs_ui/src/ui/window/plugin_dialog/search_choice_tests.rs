//! API v60: a dropdown the user filters by typing.

use super::*;
use crate::ui::dock::Chrome;
use crate::ui::window::plugin_panel::PluginPanelState;
use iced_test::simulator::Simulator;
use ocs_plugin_api::dialog::{PanelDef, PanelStyle};

fn sizes() -> DialogControl {
    DialogControl::Choice {
        id: "dn".to_string(),
        label: "Size".to_string(),
        options: ["DN15", "DN20", "DN25", "DN32"].map(String::from).to_vec(),
        default_index: 0,
    }
}

/// Where the field sits: under its label in a form, beside it in a palette.
#[derive(Clone, Copy)]
enum Field {
    Below,
    Beside,
}

/// Typing narrows the list; picking its first match selects that option's
/// index in the full list. The field draws its text itself, out of the
/// simulator's reach, so it is clicked by its place next to its label.
fn typing_picks_dn32(view: Element<'_, Message>, field: Field) -> Vec<Message> {
    use iced::Point;
    let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 500.0), view);
    let label = ui.find("Size").expect("the dropdown's label").bounds();
    let at = match field {
        Field::Below => Point::new(label.x + 20.0, label.y + label.height + 12.0),
        Field::Beside => Point::new(260.0, label.center_y()),
    };
    ui.point_at(at);
    ui.simulate(iced_test::simulator::click());
    ui.typewrite("32");
    // Enter picks the first match of the narrowed list.
    ui.tap_key(iced::keyboard::key::Named::Enter);
    ui.into_messages().collect()
}

#[test]
fn a_searchable_dialog_dropdown_picks_a_typed_match() {
    let def = DialogDef::new("Pipe")
        .with_control(sizes())
        .searchable("dn");
    let state = PluginDialogState::new(def);
    let messages = typing_picks_dn32(state.view(), Field::Below);
    assert!(
        messages.iter().any(|m| matches!(
            m,
            Message::PluginDialog(PluginDialogMsg::ChoiceSelect(id, 3)) if id == "dn"
        )),
        "{messages:?}"
    );
}

#[test]
fn a_searchable_panel_dropdown_picks_a_typed_match() {
    for style in [PanelStyle::Form, PanelStyle::Palette] {
        let def = PanelDef::new("pipe", "Pipe")
            .with_style(style)
            .with_control(sizes())
            .with_searchable("dn");
        let state = PluginPanelState::from_def(def);
        let field = match style {
            PanelStyle::Palette => Field::Beside,
            _ => Field::Below,
        };
        let messages = typing_picks_dn32(state.view(1, 320.0, Chrome::default()), field);
        assert!(
            messages.iter().any(|m| matches!(
                m,
                Message::PluginPanel(PluginPanelMsg::ChoiceSelect(p, id, 3, _))
                    if p == "pipe" && id == "dn"
            )),
            "{style:?}: {messages:?}"
        );
    }
}

/// A plugin's new option list rebuilds the dropdown's list; an unchanged
/// one keeps it, with whatever the user typed.
#[test]
fn new_options_rebuild_only_the_changed_dropdown() {
    let controls = vec![sizes()];
    let ids = vec!["dn".to_string()];
    let mut choices = SearchChoices::build([controls.as_slice()], &ids, &HashMap::new());
    let before = choices.clone();
    choices.refresh([controls.as_slice()], &ids, &HashMap::new());
    assert_eq!(choices, before);
    let dynamic = HashMap::from([("dn".to_string(), vec!["DN40".to_string()])]);
    choices.refresh([controls.as_slice()], &ids, &dynamic);
    assert_ne!(choices, before);
    assert!(choices.get("dn").is_some());
    assert!(choices.get("other").is_none());
}
