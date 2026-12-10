//! API v61: the host's own pickers in plugin windows.

use super::*;
use crate::ui::dock::Chrome;
use crate::ui::window::plugin_panel::{PluginPanelState, edit_panels};
use iced_test::simulator::Simulator;
use ocs_plugin_api::dialog::{CadColor, HostTable, PanelDef, PanelStyle};

fn layer() -> DialogControl {
    DialogControl::HostPicker {
        id: "layer".to_string(),
        label: "Layer".to_string(),
        table: HostTable::Layer,
        default: "0".to_string(),
    }
}

fn color() -> DialogControl {
    DialogControl::CadColorPicker {
        id: "color".to_string(),
        label: "Color".to_string(),
        default: CadColor::ByLayer,
    }
}

/// The colour field shows its colour; a click opens the list.
#[test]
fn a_dialog_colour_field_opens_on_a_click() {
    let state = PluginDialogState::new(DialogDef::new("Pipe").with_control(color()));
    let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 500.0), state.view());
    ui.click("ByLayer").expect("the colour field");
    assert!(ui.into_messages().any(|m| matches!(
        m,
        Message::PluginDialog(PluginDialogMsg::CadColorToggle(id)) if id == "color"
    )));
}

/// The defaults come back as the plugin sent them; a picked colour and a
/// plugin's update replace them, and a pick reports `change`.
#[test]
fn a_dialog_reports_its_picked_name_and_colour() {
    let def = DialogDef::new("Pipe")
        .with_control(layer())
        .with_control(color());
    let mut state = PluginDialogState::new(def);
    let values = state.collect_response_map();
    assert_eq!(
        values.get("layer"),
        Some(&DialogValue::Text("0".to_string()))
    );
    assert_eq!(
        values.get("color"),
        Some(&DialogValue::CadColor(CadColor::ByLayer))
    );

    state
        .edit(PluginDialogMsg::CadColorToggle("color".to_string()))
        .expect("handled");
    assert!(state.host_pickers.color_open("color"));
    let event = state
        .edit(PluginDialogMsg::CadColorPick(
            "color".to_string(),
            CadColor::Index(1),
        ))
        .expect("handled");
    assert_eq!(
        event,
        Some((
            "color".to_string(),
            "change",
            Some(DialogValue::CadColor(CadColor::Index(1)))
        ))
    );
    assert!(!state.host_pickers.color_open("color"));

    state.update_values(HashMap::from([
        ("layer".to_string(), DialogValue::Text("Pipes".to_string())),
        (
            "color".to_string(),
            DialogValue::CadColor(CadColor::Rgb([0, 128, 255])),
        ),
    ]));
    let values = state.collect_response_map();
    assert_eq!(
        values.get("layer"),
        Some(&DialogValue::Text("Pipes".to_string()))
    );
    assert_eq!(
        values.get("color"),
        Some(&DialogValue::CadColor(CadColor::Rgb([0, 128, 255])))
    );
}

/// A panel's pickers, in both styles, draw with the drawing's names filled
/// in; a colour pick reaches the plugin and the snapshot carries both.
#[test]
fn a_panel_reports_its_picked_name_and_colour() {
    for style in [PanelStyle::Form, PanelStyle::Palette] {
        let def = PanelDef::new("pipe", "Pipe")
            .with_style(style)
            .with_control(layer())
            .with_control(color());
        let mut state = PluginPanelState::from_def(def);
        state
            .host_pickers
            .set_names(HostTable::Layer, vec!["0".to_string(), "Pipes".to_string()]);
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            (700.0, 500.0),
            state.view(1, 320.0, Chrome::default()),
        );
        ui.click("ByLayer").expect("the colour field");
        assert!(
            ui.into_messages().any(|m| matches!(
                m,
                Message::PluginPanel(PluginPanelMsg::CadColorToggle(p, id))
                    if p == "pipe" && id == "color"
            )),
            "{style:?}"
        );

        let mut panels = std::collections::BTreeMap::from([("pipe".to_string(), state)]);
        let event = edit_panels(
            &mut panels,
            PluginPanelMsg::CadColorPick(
                "pipe".to_string(),
                "color".to_string(),
                CadColor::ByBlock,
            ),
        )
        .expect("handled")
        .expect("an event");
        assert_eq!(event.action, "change");
        assert_eq!(event.value, Some(DialogValue::CadColor(CadColor::ByBlock)));
        let snapshot = panels["pipe"].snapshot(1);
        assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
        assert_eq!(
            snapshot.values.get("layer"),
            Some(&DialogValue::Text("0".to_string()))
        );
        assert_eq!(
            snapshot.values.get("color"),
            Some(&DialogValue::CadColor(CadColor::ByBlock))
        );
    }
}
