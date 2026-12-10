//! API v58: a press on a plugin table row reports the row.

use super::*;
use crate::ui::dock::Chrome;
use crate::ui::window::plugin_panel::PluginPanelState;
use iced_test::simulator::Simulator;
use ocs_plugin_api::dialog::{PanelDef, PanelStyle, TableColumnKind};

fn pipes() -> DialogControl {
    DialogControl::TypedTable {
        id: "pipes".to_string(),
        label: None,
        headers: vec!["#".to_string(), "DN".to_string()],
        rows: vec![
            vec!["P1".to_string(), "DN25".to_string()],
            vec!["P2".to_string(), "DN20".to_string()],
        ],
        allow_add: false,
        allow_delete: false,
        columns: vec![TableColumnKind::ReadOnly, TableColumnKind::Text],
    }
}

/// A press on a row's read-only cell names the row by its index.
#[test]
fn a_dialog_table_row_press_names_its_row() {
    let state = PluginDialogState::new(DialogDef::new("Pipes").with_control(pipes()));
    let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 400.0), state.view());
    ui.click("P2").expect("the second row");
    let messages: Vec<_> = ui.into_messages().collect();
    assert!(
        messages.iter().any(|m| matches!(
            m,
            Message::PluginDialog(PluginDialogMsg::TableRowClick(id, 1)) if id == "pipes"
        )),
        "{messages:?}"
    );
}

/// A dock panel's table rows, in both styles, report presses the same way.
#[test]
fn a_panel_table_row_press_names_its_row() {
    for style in [PanelStyle::Form, PanelStyle::Palette] {
        let def = PanelDef::new("list", "List")
            .with_style(style)
            .with_control(pipes());
        let state = PluginPanelState::from_def(def);
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            (700.0, 400.0),
            state.view(1, 320.0, Chrome::default()),
        );
        ui.click("P2").expect("the second row");
        assert!(
            ui.into_messages().any(|m| matches!(
                m,
                Message::PluginPanel(PluginPanelMsg::TableRowClick(panel, id, 1))
                    if panel == "list" && id == "pipes"
            )),
            "{style:?}"
        );
    }
}

/// The reported value: the row's index and its first cell; nothing for a
/// row that is not there.
#[test]
fn a_row_press_reports_the_rows_index_and_first_cell() {
    let rows = vec![vec!["P1".to_string()], vec![]];
    assert_eq!(
        table_row_value(Some(&rows), 0),
        Some(DialogValue::Choice {
            index: 0,
            text: "P1".to_string()
        })
    );
    assert_eq!(
        table_row_value(Some(&rows), 1),
        Some(DialogValue::Choice {
            index: 1,
            text: String::new()
        })
    );
    assert_eq!(table_row_value(Some(&rows), 2), None);
    assert_eq!(table_row_value(None, 0), None);
}
