use super::*;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogValue};

/// A right-click opens the menu. Only choosing its action fills the column.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn table_fill_requires_an_explicit_menu_choice() {
    use iced::{Event, Point, mouse};
    use iced_test::simulator::{Simulator, click};

    let _guard = crate::ui::headless_ui_lock();
    let run = |kind, disabled: bool, dismiss, choose| {
        let edit = |value| {
            Message::PluginDialog(PluginDialogMsg::TableCellChange("pipes".into(), 2, 1, value))
        };
        let field = iced::widget::text_input("", "DN80").on_input_maybe((!disabled).then_some(edit));
        let cell = typed_table_cell(
            kind,
            "DN80",
            field.into(),
            disabled,
            12.0,
            edit,
            Message::PluginDialog(PluginDialogMsg::TableFillColumn("pipes".into(), 2, 1)),
        );
        let mut ui = Simulator::with_size(iced::Settings::default(), (500.0, 200.0), cell);
        ui.point_at(Point::new(12.0, 10.0));
        ui.simulate([
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Right)),
        ]);
        if dismiss {
            ui.tap_key(iced::keyboard::key::Named::Escape);
        }
        if choose {
            // The first menu row sits just below and to the right of the press.
            ui.point_at(Point::new(48.0, 21.0));
            ui.simulate(click());
        }
        ui.into_messages().collect::<Vec<_>>()
    };

    let text = Some(&TableColumnKind::Text);
    assert!(run(text, false, false, false).is_empty());
    assert!(run(text, false, true, true).is_empty());
    assert!(run(text, true, false, true).is_empty());
    assert!(run(Some(&TableColumnKind::ReadOnly), false, false, true).is_empty());
    let choice = TableColumnKind::Choice { options: vec!["DN50".into(), "DN80".into()] };
    for kind in [None, text, Some(&choice)] {
        assert!(matches!(
            run(kind, false, false, true).as_slice(),
            [Message::PluginDialog(PluginDialogMsg::TableFillColumn(id, 2, 1))] if id == "pipes"
        ));
    }
}

/// Filling copies the source cell down its column and skips missing cells.
#[test]
fn fill_table_column_copies_one_cell_down_its_column() {
    let mut rows = vec![
        vec!["P1".to_string(), "DN50".to_string()],
        vec!["P2".to_string(), "DN80".to_string()],
        vec!["P3".to_string()],
    ];
    fill_table_column(&mut rows, 1, 1);
    assert_eq!(rows[0][1], "DN80");
    assert_eq!(rows[1][1], "DN80");
    assert_eq!(rows[2], vec!["P3".to_string()]);
    let before = rows.clone();
    fill_table_column(&mut rows, 2, 1);
    assert_eq!(rows, before);
}

#[test]
fn dialog_state_update_values_inplace() {
    let def = DialogDef::new("Test Dialog")
        .with_control(DialogControl::Text {
            id: "status".to_string(),
            label: "Status:".to_string(),
            default: "Initial".to_string(),
        })
        .with_control(DialogControl::Table {
            id: "scripts".to_string(),
            label: Some("Startup Scripts".to_string()),
            headers: vec!["Path".to_string()],
            rows: vec![],
            allow_add: true,
            allow_delete: true,
        })
        .with_control(DialogControl::Choice {
            id: "category".to_string(),
            label: "Category:".to_string(),
            options: vec!["Cat 1".to_string(), "Cat 2".to_string()],
            default_index: 0,
        })
        .with_control(DialogControl::Fields {
            id: "nested_group".to_string(),
            title: Some("Group".to_string()),
            controls: vec![DialogControl::Choice {
                id: "nested_choice".to_string(),
                label: "Nested:".to_string(),
                options: vec!["Static A".to_string(), "Static B".to_string()],
                default_index: 0,
            }],
            collapsed: false,
        })
        .with_control(DialogControl::Button {
            id: "apply_btn".to_string(),
            label: "Apply".to_string(),
            action: Some("apply".to_string()),
            align_h: None,
            width: None,
        });

    let mut state = PluginDialogState::new(def);
    assert_eq!(state.text_values.get("status").unwrap(), "Initial");
    assert_eq!(state.table_values.get("scripts").unwrap().len(), 0);
    assert_eq!(*state.choice_values.get("category").unwrap(), 0);
    assert!(!state.disabled_controls.contains("apply_btn"));
    assert_eq!(state.choice_option_text("category", 1), "Cat 2");
    assert_eq!(state.choice_option_text("nested_choice", 1), "Static B");

    let mut updates = HashMap::new();
    updates.insert(
        "status".to_string(),
        DialogValue::Text("Updated Status".to_string()),
    );
    updates.insert(
        "scripts".to_string(),
        DialogValue::Table(vec![vec!["C:/path/script1.lsp".to_string()]]),
    );
    updates.insert(
        "category".to_string(),
        DialogValue::ChoiceOptions {
            options: vec![
                "Opt A".to_string(),
                "Opt B".to_string(),
                "Opt C".to_string(),
            ],
            selected_index: 2,
        },
    );
    updates.insert("apply_btn".to_string(), DialogValue::Enabled(false));
    updates.insert("scripts:visible".to_string(), DialogValue::Visible(true));
    updates.insert("advanced_section".to_string(), DialogValue::Visible(false));

    state.update_values(updates);

    assert_eq!(state.text_values.get("status").unwrap(), "Updated Status");
    let table = state.table_values.get("scripts").unwrap();
    assert_eq!(table.len(), 1);
    assert_eq!(table[0][0], "C:/path/script1.lsp");
    assert_eq!(*state.choice_values.get("category").unwrap(), 2);
    assert_eq!(
        state.dynamic_choice_options.get("category").unwrap(),
        &vec![
            "Opt A".to_string(),
            "Opt B".to_string(),
            "Opt C".to_string()
        ]
    );
    assert_eq!(state.choice_option_text("category", 2), "Opt C");
    assert!(state.disabled_controls.contains("apply_btn"));
    assert!(!state.hidden_controls.contains("scripts"));
    assert!(state.hidden_controls.contains("advanced_section"));

    let res_map = state.collect_response_map();
    assert_eq!(
        res_map.get("status"),
        Some(&DialogValue::Text("Updated Status".to_string()))
    );
    assert_eq!(
        res_map.get("category"),
        Some(&DialogValue::Choice {
            index: 2,
            text: "Opt C".to_string()
        })
    );
}

#[test]
fn panel_state_shares_update_values_and_choice_lookup() {
    use crate::ui::window::plugin_panel::PluginPanelState;
    use ocs_plugin_api::dialog::PanelDef;

    let def = PanelDef::new("my_panel", "My Panel").with_control(DialogControl::Fields {
        id: "sec1".to_string(),
        title: Some("Section".to_string()),
        controls: vec![
            DialogControl::Choice {
                id: "p_choice".to_string(),
                label: "Choice".to_string(),
                options: vec!["One".to_string(), "Two".to_string()],
                default_index: 0,
            },
            DialogControl::Button {
                id: "p_btn".to_string(),
                label: "Click".to_string(),
                action: None,
                align_h: None,
                width: None,
            },
        ],
        collapsed: false,
    });

    let mut panel = PluginPanelState::from_def(def);
    assert_eq!(panel.choice_option_text("p_choice", 1), "Two");
    assert!(!panel.disabled_controls.contains("p_btn"));
    assert!(!panel.hidden_controls.contains("p_choice"));

    let mut updates = HashMap::new();
    updates.insert(
        "p_choice".to_string(),
        DialogValue::ChoiceOptions {
            options: vec!["Alpha".to_string(), "Beta".to_string()],
            selected_index: 1,
        },
    );
    updates.insert("p_btn:enabled".to_string(), DialogValue::Enabled(false));
    updates.insert("p_choice:visible".to_string(), DialogValue::Visible(false));
    panel.update_values(updates);

    assert_eq!(panel.choice_option_text("p_choice", 1), "Beta");
    assert!(panel.disabled_controls.contains("p_btn"));
    assert!(panel.hidden_controls.contains("p_choice"));
}

/// A folder field (API v32) holds its path like a file field and
/// answers it as a `FilePath`; its Browse button picks a folder, found
/// inside rows and field groups too.
#[test]
fn a_folder_picker_holds_its_path_and_picks_a_folder() {
    let folder = DialogControl::FolderPicker {
        id: "out".to_string(),
        label: "Folder".to_string(),
        default_path: "/plots".to_string(),
    };
    let file = DialogControl::FilePicker {
        id: "src".to_string(),
        label: "File".to_string(),
        default_path: String::new(),
        filter_name: "Drawings".to_string(),
        extensions: vec!["dwg".to_string()],
        save: true,
    };
    let row = DialogControl::row(vec![file, folder]);
    let mut state = PluginDialogState::new(DialogDef::new("Export").with_control(row.clone()));
    assert_eq!(state.file_values.get("out").unwrap(), "/plots");
    state
        .file_values
        .insert("out".to_string(), "/plots/2026".to_string());
    assert_eq!(
        state.collect_response_map().get("out"),
        Some(&DialogValue::FilePath("/plots/2026".to_string()))
    );

    let controls = [DialogControl::Fields {
        id: "paths".to_string(),
        title: None,
        controls: vec![row],
        collapsed: false,
    }];
    assert_eq!(pick_target(&controls, "out"), Some(PickTarget::Folder));
    assert_eq!(
        pick_target(&controls, "src"),
        Some(PickTarget::File {
            save: true,
            filter_name: "Drawings".to_string(),
            extensions: vec!["dwg".to_string()],
        })
    );
    assert_eq!(pick_target(&controls, "paths"), None);
}

/// Browse opens where the path in the field points: in its folder, with its
/// file name. A name alone keeps the folder the system chooses.
#[test]
fn browse_starts_from_the_path_in_the_field() {
    let folder = std::env::temp_dir();
    let name = Some("site plan.ifc".to_string());
    let path = folder.join("site plan.ifc");
    assert_eq!(folder_and_name(&path), (Some(folder.as_path()), name.clone()));
    assert_eq!(folder_and_name(&folder), (Some(folder.as_path()), None));
    let bare = std::path::Path::new("site plan.ifc");
    assert_eq!(folder_and_name(bare), (None, name.clone()));
    let gone = folder.join("no such folder here").join("site plan.ifc");
    assert_eq!(folder_and_name(&gone), (None, name));
    assert_eq!(folder_and_name(std::path::Path::new("")), (None, None));
}

/// A dialog draws a folder field like a file field – its label, the
/// path and a Browse button – and Browse asks to pick for that field.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_folder_picker_shows_its_path_and_a_browse_button() {
    use iced_test::simulator::Simulator;
    let state = PluginDialogState::new(DialogDef::new("Export").with_control(
        DialogControl::FolderPicker {
            id: "out".to_string(),
            label: "Output folder".to_string(),
            default_path: "/plots".to_string(),
        },
    ));
    let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 400.0), state.view());
    ui.find("Output folder").expect("the label");
    ui.find("/plots").expect("the path");
    ui.click("Browse...").expect("the Browse button");
    let messages: Vec<_> = ui.into_messages().collect();
    assert!(
        messages
            .iter()
            .any(|m| matches!(m, Message::PluginDialog(PluginDialogMsg::FilePick(id)) if id == "out")),
        "{messages:?}"
    );
}

/// A date field's open calendar shows its month, the weekdays and the
/// days; a click on a day asks to pick it in the field's format.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_date_fields_calendar_shows_its_month_and_picks_a_day() {
    use crate::ui::window::date_field::DateMsg;
    use iced_test::simulator::Simulator;
    let mut state =
        PluginDialogState::new(DialogDef::new("Sheet").with_control(DialogControl::Date {
            id: "issued".to_string(),
            label: "Issued".to_string(),
            default: "26.11.2026".to_string(),
            format: "DD.MM.YYYY".to_string(),
        }));
    let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 500.0), state.view());
    ui.find("26.11.2026").expect("the field");
    assert!(ui.find("November 2026").is_err(), "closed until asked");
    drop(ui);
    state.open_calendar = Some(("issued".to_string(), 2026, 11));
    let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 500.0), state.view());
    ui.find("November 2026").expect("the month");
    ui.find("Mo").expect("the weekdays");
    ui.find("30").expect("the last day");
    assert!(ui.find("31").is_err(), "November has 30 days");
    ui.click("3").expect("a day");
    let messages: Vec<_> = ui.into_messages().collect();
    assert!(
        messages.iter().any(|m| matches!(
            m,
            Message::PluginDialog(PluginDialogMsg::Date(id, DateMsg::Pick(text)))
                if id == "issued" && text == "03.11.2026"
        )),
        "{messages:?}"
    );
}

/// API v36: a row of buttons as tabs, the selected one in the primary
/// style; every one of them clicks as a plain button does.
#[test]
fn a_styled_button_clicks_as_a_button() {
    use iced_test::simulator::Simulator;
    let tab = |id: &str, label: &str, style: ButtonStyle| DialogControl::StyledButton {
        id: id.to_string(),
        label: label.to_string(),
        style,
        action: None,
        align_h: None,
        width: Some(120.0),
    };
    let state =
        PluginDialogState::new(DialogDef::new("Tabs").with_control(DialogControl::row(vec![
            tab("page_files", "Files", ButtonStyle::Normal),
            tab("page_text", "Text", ButtonStyle::Primary),
            tab("page_layers", "Layers", ButtonStyle::Normal),
        ])));
    for (label, id) in [("Text", "page_text"), ("Layers", "page_layers")] {
        let mut ui =
            Simulator::with_size(iced::Settings::default(), (700.0, 300.0), state.view());
        ui.click(label).expect("the tab");
        let messages: Vec<_> = ui.into_messages().collect();
        assert!(
            messages.iter().any(|m| matches!(
                m,
                Message::PluginDialog(PluginDialogMsg::ButtonClick(cid, None)) if cid == id
            )),
            "{messages:?}"
        );
    }
}

/// A `Fields` section containing nested `Row`/`Column` containers must collect
/// every descendant control's value into its `DialogValue::Fields` map.
#[test]
fn fields_with_nested_row_collects_all_child_values() {
    let def = DialogDef::new("Nested").with_control(DialogControl::Fields {
        id: "sec_dims".to_string(),
        title: Some("Dimensions".to_string()),
        collapsed: false,
        controls: vec![
            DialogControl::row(vec![
                DialogControl::Number {
                    id: "eb_width".to_string(),
                    label: "Width".to_string(),
                    default: 250.0,
                    min: None,
                    max: None,
                    step: None,
                },
                DialogControl::Number {
                    id: "eb_height".to_string(),
                    label: "Height".to_string(),
                    default: 400.0,
                    min: None,
                    max: None,
                    step: None,
                },
            ]),
            DialogControl::Slider {
                id: "sl_opacity".to_string(),
                label: "Opacity".to_string(),
                default: 75.0,
                min: 0.0,
                max: 100.0,
                step: Some(5.0),
            },
        ],
    });
    let state = PluginDialogState::new(def);
    let map = state.collect_response_map();
    let Some(DialogValue::Fields(sec)) = map.get("sec_dims") else {
        panic!("expected DialogValue::Fields for sec_dims, got {map:?}");
    };
    assert_eq!(sec.get("eb_width"), Some(&DialogValue::Number(250.0)));
    assert_eq!(sec.get("eb_height"), Some(&DialogValue::Number(400.0)));
    assert_eq!(sec.get("sl_opacity"), Some(&DialogValue::Number(75.0)));
}
