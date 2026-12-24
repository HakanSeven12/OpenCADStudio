//! API v92: a press on a part of a plugin's list row reports that part
//! alone, in a dialog and in both dock panel styles.

use super::*;
use crate::ui::dock::Chrome;
use crate::ui::window::plugin_panel::PluginPanelState;
use crate::ui::style::kit_metrics as km;
use iced_test::simulator::{Simulator, click};
use ocs_plugin_api::dialog::{ListTreeRow, PanelDef, PanelStyle, RowIcon, RowMark};

fn roads(mark: RowMark) -> DialogControl {
    DialogControl::ListRow {
        id: "roads".to_string(),
        title: "Roads".to_string(),
        detail: Some("City register".to_string()),
        detail_style: TextStyle::Muted,
        mark: Some(mark),
        note: Some("three".to_string()),
        button: Some("Add".to_string()),
        icon: None,
        tree: ListTreeRow { depth: 0, expanded: Some(false) },
        heads_group: false,
    }
}

fn panel(style: PanelStyle, mark: RowMark, disabled: bool) -> PluginPanelState {
    let mut def = PanelDef::new("map", "Map")
        .with_style(style)
        .with_control(roads(mark));
    if disabled {
        def.disabled.push("roads".to_string());
    }
    PluginPanelState::from_def(def)
}

/// The messages a click on each part of the row sends: its title, detail,
/// note, triangle, mark and button.
fn clicks<'a>(view: impl Fn() -> Element<'a, Message>) -> [Vec<String>; 6] {
    let press = |part: &str, left_of_title: Option<f32>| {
        let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 400.0), view());
        let at = ui.find(part).expect(part).visible_bounds().expect(part);
        ui.point_at(match left_of_title {
            Some(offset) => iced::Point::new(at.x - offset, at.center_y()),
            None => iced::Point::new(at.x + 2.0, at.center_y()),
        });
        ui.simulate(click());
        ui.into_messages().map(|m| format!("{m:?}")).collect()
    };
    [
        press("Roads", None),
        press("City register", None),
        press("three", None),
        press("Roads", Some(27.0)),
        press("Roads", Some(12.0)),
        press("Add", None),
    ]
}

#[test]
fn a_press_on_a_panel_row_reports_the_pressed_part_once() {
    for style in [PanelStyle::Form, PanelStyle::Palette] {
        for mark in [RowMark::Check(true), RowMark::Eye(true)] {
            let state = panel(style, mark, false);
            let row = vec![r#"PluginPanel(ButtonClick("map", "roads", None))"#.to_string()];
            assert_eq!(
                clicks(|| state.view(1, 320.0, Chrome::default())),
                [
                    row.clone(),
                    row.clone(),
                    row,
                    vec![r#"PluginPanel(RowPart("map", "roads", "toggle"))"#.to_string()],
                    vec![r#"PluginPanel(BoolToggle("map", "roads", false))"#.to_string()],
                    vec![r#"PluginPanel(RowPart("map", "roads", "button"))"#.to_string()],
                ],
                "{style:?} {mark:?}"
            );
        }
    }
}

#[test]
fn a_press_on_a_dialog_row_reports_the_pressed_part_once() {
    let dialog = DialogDef::new("Map").with_control(roads(RowMark::Check(false)));
    let state = PluginDialogState::new(dialog);
    let row = vec![r#"PluginDialog(ButtonClick("roads", None))"#.to_string()];
    assert_eq!(
        clicks(|| state.view()),
        [
            row.clone(),
            row.clone(),
            row,
            vec![r#"PluginDialog(ControlEvent("roads", "toggle", None))"#.to_string()],
            vec![r#"PluginDialog(RowMark("roads", true))"#.to_string()],
            vec![r#"PluginDialog(ControlEvent("roads", "button", None))"#.to_string()],
        ]
    );
    assert_eq!(
        state.collect_response_map().get("roads"),
        Some(&DialogValue::Bool(false))
    );
}

#[test]
fn only_the_triangle_of_a_disabled_row_reports() {
    for style in [PanelStyle::Form, PanelStyle::Palette] {
        let state = panel(style, RowMark::Eye(true), true);
        let sent = clicks(|| state.view(1, 320.0, Chrome::default())).concat();
        assert_eq!(sent, [r#"PluginPanel(RowPart("map", "roads", "toggle"))"#], "{style:?}");
    }
}

/// The mark is the row's value: read into the snapshot, set by an update;
/// a row without one has no value.
#[test]
fn the_mark_is_the_value_of_the_row() {
    let mut state = panel(PanelStyle::Palette, RowMark::Eye(true), false);
    let value = |state: &PluginPanelState| {
        let snapshot = state.snapshot(1);
        assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
        snapshot.values.get("roads").cloned()
    };
    assert_eq!(value(&state), Some(DialogValue::Bool(true)));
    state.update_values(HashMap::from([(
        "roads".to_string(),
        DialogValue::Bool(false),
    )]));
    assert_eq!(value(&state), Some(DialogValue::Bool(false)));

    let mut plain = roads(RowMark::Eye(true));
    if let DialogControl::ListRow { mark, .. } = &mut plain {
        *mark = None;
    }
    let state = PluginPanelState::from_def(PanelDef::new("map", "Map").with_control(plain));
    assert_eq!(value(&state), None);
}

/// A row two levels in starts further from the edge; its button stays in the
/// column of the buttons.
#[test]
fn a_deeper_row_keeps_its_button_in_the_column() {
    let at = |depth: u16, part: &str| {
        let mut row = roads(RowMark::Eye(true));
        if let DialogControl::ListRow { tree, .. } = &mut row {
            tree.depth = depth;
        }
        let def = PanelDef::new("map", "Map").with_style(PanelStyle::Palette).with_control(row);
        let state = PluginPanelState::from_def(def);
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            (320.0, 400.0),
            state.view(1, 320.0, Chrome::default()),
        );
        ui.find(part).expect(part).visible_bounds().expect(part)
    };
    let indent = km::INDENT;
    assert_eq!(at(2, "Roads").x - at(0, "Roads").x, 2.0 * indent);
    assert_eq!(at(2, "Add").x, at(0, "Add").x);
}

/// The button of a row with an icon shows no caption and still reports as
/// the button, beside every line of a title that wraps.
#[test]
fn an_icon_button_reports_beside_a_wrapped_title() {
    let mut row = roads(RowMark::Eye(true));
    if let DialogControl::ListRow { title, note, icon, .. } = &mut row {
        *icon = Some(RowIcon::Add);
        *title = "Roads and paths of the municipality, with their pavement and year".to_string();
        *note = None;
    }
    let def = PanelDef::new("map", "Map").with_style(PanelStyle::Palette).with_control(row);
    let state = PluginPanelState::from_def(def);
    let view = state.view(1, 320.0, Chrome::default());
    let mut ui = Simulator::with_size(iced::Settings::default(), (320.0, 400.0), view);
    assert!(ui.find("Add").is_err());
    let detail = ui.find("City register").expect("detail").visible_bounds().expect("detail");
    let title = ui
        .find("Roads and paths of the municipality, with their pavement and year")
        .expect("title")
        .visible_bounds()
        .expect("title");
    assert!(title.height > 1.5 * detail.height, "{title:?} {detail:?}");
    let button = km::ROW_ACTION;
    ui.point_at(iced::Point::new(320.0 - button, (title.y + detail.y + detail.height) / 2.0));
    ui.simulate(click());
    let sent: Vec<_> = ui.into_messages().map(|m| format!("{m:?}")).collect();
    assert_eq!(sent, [r#"PluginPanel(RowPart("map", "roads", "button"))"#]);
}
