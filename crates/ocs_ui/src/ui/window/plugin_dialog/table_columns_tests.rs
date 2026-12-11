//! API v63: a plugin table's column widths and display sort.

use super::*;
use crate::ui::dock::Chrome;
use crate::ui::window::plugin_panel::{PluginPanelState, edit_panels};
use iced_test::simulator::Simulator;
use ocs_plugin_api::dialog::{PanelDef, PanelStyle, TableColumnKind};

fn pipes() -> DialogControl {
    DialogControl::TypedTable {
        id: "pipes".to_string(),
        label: None,
        headers: vec!["Mark".to_string(), "Length".to_string()],
        rows: vec![
            vec!["P1".to_string(), "12".to_string()],
            vec!["P2".to_string(), "9.5".to_string()],
            vec!["P3".to_string(), "100".to_string()],
        ],
        allow_add: false,
        allow_delete: false,
        columns: vec![TableColumnKind::ReadOnly, TableColumnKind::Text],
    }
}

fn rows(cells: &[&str]) -> Vec<Vec<String>> {
    cells.iter().map(|c| vec![c.to_string()]).collect()
}

/// Numbers sort by value, text ignoring case; equal cells keep the plugin's
/// order; no sort shows the rows as sent.
#[test]
fn rows_show_sorted_by_value_and_keep_ties_in_order() {
    let numbers = rows(&["12", "9.5", "100"]);
    assert_eq!(display_order(&numbers, None), vec![0, 1, 2]);
    assert_eq!(display_order(&numbers, Some((0, false))), vec![1, 0, 2]);
    assert_eq!(display_order(&numbers, Some((0, true))), vec![2, 0, 1]);
    let names = rows(&["b", "A", "a", "C"]);
    assert_eq!(display_order(&names, Some((0, false))), vec![1, 2, 0, 3]);
    // A column past a short row reads as empty.
    assert_eq!(display_order(&names, Some((5, false))), vec![0, 1, 2, 3]);
}

/// A new column sorts ascending; the same column turns around.
#[test]
fn a_header_click_sorts_then_turns_around() {
    let mut sorts = TableSorts::default();
    sorts.toggle("pipes", 1);
    assert_eq!(sorts.get("pipes"), Some((1, false)));
    sorts.toggle("pipes", 1);
    assert_eq!(sorts.get("pipes"), Some((1, true)));
    sorts.toggle("pipes", 0);
    assert_eq!(sorts.get("pipes"), Some((0, false)));
    assert_eq!(column_width(Some(&vec![1, 3]), 1), Length::FillPortion(3));
    assert_eq!(column_width(Some(&vec![0]), 0), Length::FillPortion(1));
    assert_eq!(column_width(None, 2), Length::FillPortion(1));
}

fn y_of(ui: &mut Simulator<'_, Message>, cell: &str) -> f32 {
    ui.find(cell).expect("the row's mark").bounds().y
}

/// In a dialog, a header click sorts the rows on screen; a row pressed then
/// still reports its index in the rows the plugin sent.
#[test]
fn a_sorted_dialog_table_keeps_the_plugins_row_indices() {
    let def = DialogDef::new("Pipes")
        .with_control(pipes())
        .sortable_table("pipes");
    let mut state = PluginDialogState::new(def);
    let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 500.0), state.view());
    ui.click("Length").expect("the header");
    let sort = ui.into_messages().find_map(|m| match m {
        Message::PluginDialog(msg @ PluginDialogMsg::TableSort(..)) => Some(msg),
        _ => None,
    });
    assert_eq!(
        state.edit(sort.expect("a sort message")).expect("handled"),
        None,
        "a display sort is no plugin event"
    );

    let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 500.0), state.view());
    // 9.5 < 12 < 100: P2, P1, P3.
    assert!(y_of(&mut ui, "P2") < y_of(&mut ui, "P1"));
    assert!(y_of(&mut ui, "P1") < y_of(&mut ui, "P3"));
    ui.click("P3").expect("the third row");
    assert!(ui.into_messages().any(|m| matches!(
        m,
        Message::PluginDialog(PluginDialogMsg::TableRowClick(id, 2)) if id == "pipes"
    )));
}

/// A table not marked sortable ignores header clicks.
#[test]
fn an_unsortable_table_header_sends_nothing() {
    let state = PluginDialogState::new(DialogDef::new("Pipes").with_control(pipes()));
    let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 500.0), state.view());
    ui.click("Length").expect("the header");
    assert!(
        !ui.into_messages()
            .any(|m| matches!(m, Message::PluginDialog(PluginDialogMsg::TableSort(..))))
    );
}

/// A panel's table, in both styles, sorts on screen the same way.
#[test]
fn a_sorted_panel_table_shows_its_rows_sorted() {
    for style in [PanelStyle::Form, PanelStyle::Palette] {
        let def = PanelDef::new("list", "List")
            .with_style(style)
            .with_control(pipes())
            .with_sortable_table("pipes")
            .with_column_widths("pipes", vec![1, 2]);
        let state = PluginPanelState::from_def(def);
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            (700.0, 500.0),
            state.view(1, 320.0, Chrome::default()),
        );
        ui.click("Length").expect("the header");
        let sort = ui.into_messages().find_map(|m| match m {
            Message::PluginPanel(msg @ PluginPanelMsg::TableSort(..)) => Some(msg),
            _ => None,
        });
        let mut panels = std::collections::BTreeMap::from([("list".to_string(), state)]);
        edit_panels(&mut panels, sort.expect("a sort message")).expect("handled");
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            (700.0, 500.0),
            panels["list"].view(1, 320.0, Chrome::default()),
        );
        assert!(y_of(&mut ui, "P2") < y_of(&mut ui, "P1"), "{style:?}");
        assert!(y_of(&mut ui, "P1") < y_of(&mut ui, "P3"), "{style:?}");
    }
}
