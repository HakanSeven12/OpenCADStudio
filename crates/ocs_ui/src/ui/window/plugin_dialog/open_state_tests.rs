//! API v56: the controls a dialog or panel opens disabled, and the hint an
//! empty text-entry control shows.

use super::*;
use crate::ui::dock::Chrome;
use crate::ui::window::plugin_panel::PluginPanelState;
use iced_test::simulator::Simulator;
use ocs_plugin_api::dialog::{PanelDef, PanelStyle};

fn text(id: &str, label: &str, default: &str) -> DialogControl {
    DialogControl::Text {
        id: id.to_string(),
        label: label.to_string(),
        default: default.to_string(),
    }
}

/// Clicks the field showing `shown`, types into it and returns whether a
/// text edit came out.
fn typing_edits(element: Element<'_, Message>, shown: &str) -> bool {
    let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 400.0), element);
    ui.click(shown).expect("the field");
    let _ = ui.typewrite("9");
    ui.into_messages().any(|m| {
        matches!(
            m,
            Message::PluginDialog(PluginDialogMsg::TextChange(..))
                | Message::PluginPanel(PluginPanelMsg::TextChange(..))
        )
    })
}

/// A control named in `disabled` opens disabled and takes no typing, its
/// neighbour does; an `Enabled(true)` update turns it on, and resetting
/// the dialog turns it off again.
#[test]
fn a_dialog_opens_the_named_controls_disabled() {
    let def = DialogDef::new("Pipe")
        .with_control(text("dn", "Sized DN", "DN 25"))
        .with_control(text("length", "Real length", "12.4"))
        .disabled("dn");
    let mut state = PluginDialogState::new(def);
    assert!(state.disabled_controls.contains("dn"));
    assert!(!typing_edits(state.view(), "DN 25"), "disabled");
    assert!(typing_edits(state.view(), "12.4"), "enabled");

    state.update_values(HashMap::from([(
        "dn".to_string(),
        DialogValue::Enabled(true),
    )]));
    assert!(typing_edits(state.view(), "DN 25"), "turned on");
    state.reset_values();
    assert!(
        state.disabled_controls.contains("dn"),
        "opens disabled again"
    );
}

/// An empty field shows its hint; the hint is not its value.
#[test]
fn an_empty_dialog_field_shows_its_hint() {
    let def = DialogDef::new("Pipe")
        .with_control(text("length", "Real length", ""))
        .placeholder("length", "Empty: the drawn length counts");
    let state = PluginDialogState::new(def);
    let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 400.0), state.view());
    ui.find("Empty: the drawn length counts").expect("the hint");
    assert_eq!(
        state.text_values.get("length").map(String::as_str),
        Some("")
    );
}

/// A dock panel, in both styles, opens the named controls disabled and
/// shows the hint of an empty field.
#[test]
fn a_panel_opens_disabled_controls_and_shows_hints() {
    for style in [PanelStyle::Form, PanelStyle::Palette] {
        let def = PanelDef::new("pipe", "Pipe")
            .with_style(style)
            .with_control(text("dn", "Sized DN", "DN 25"))
            .with_control(text("length", "Real length", ""))
            .with_disabled("dn")
            .with_placeholder("length", "Empty: the drawn length counts");
        let state = PluginPanelState::from_def(def);
        assert!(state.disabled_controls.contains("dn"), "{style:?}");
        assert!(
            !typing_edits(state.view(1, 320.0, Chrome::default()), "DN 25"),
            "{style:?}"
        );
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            (700.0, 400.0),
            state.view(1, 320.0, Chrome::default()),
        );
        ui.find("Empty: the drawn length counts").expect("the hint");
    }
}

/// API v59: a control with a tooltip, in a dialog and in both panel styles,
/// still shows and takes typing; its header shows in a table as before.
#[test]
fn a_control_with_a_tooltip_still_shows_and_edits() {
    let def = DialogDef::new("Pipe")
        .with_control(text("length", "Real length", "12.4"))
        .tooltip("length", "Measured on site");
    let state = PluginDialogState::new(def);
    assert!(typing_edits(state.view(), "12.4"));
    for style in [PanelStyle::Form, PanelStyle::Palette] {
        let def = PanelDef::new("pipe", "Pipe")
            .with_style(style)
            .with_control(text("length", "Real length", "12.4"))
            .with_tooltip("length", "Measured on site");
        let state = PluginPanelState::from_def(def);
        assert!(
            typing_edits(state.view(1, 320.0, Chrome::default()), "12.4"),
            "{style:?}"
        );
    }
}
