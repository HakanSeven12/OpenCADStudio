use super::*;

/// A value cell of a host-paged table: the served value shows until the
/// user types in the cell, then the typed text.
#[test]
fn a_value_cell_shows_the_served_value_until_it_is_typed_in() {
    let mut drafts = HashMap::new();
    assert_eq!(cell_shown(&drafts, "1:0", "100.000"), "100.000");
    assert_eq!(cell_shown(&drafts, "1:0", ""), "");
    drafts.insert("1:0".to_string(), "2".to_string());
    assert_eq!(cell_shown(&drafts, "1:0", "100.000"), "2");
    assert_eq!(cell_shown(&drafts, "2:0", "200.000"), "200.000");
}

fn text_control(id: &str, default: &str) -> DialogControl {
    DialogControl::Text {
        id: id.to_string(),
        label: id.to_string(),
        default: default.to_string(),
    }
}

fn number_control(id: &str, default: f64) -> DialogControl {
    DialogControl::Number {
        id: id.to_string(),
        label: id.to_string(),
        default,
        min: None,
        max: None,
        step: None,
    }
}

fn choice_control(id: &str, options: &[&str]) -> DialogControl {
    DialogControl::Choice {
        id: id.to_string(),
        label: id.to_string(),
        options: options.iter().map(|option| option.to_string()).collect(),
        default_index: 0,
    }
}

fn file_control(id: &str, default_path: &str) -> DialogControl {
    DialogControl::FilePicker {
        id: id.to_string(),
        label: id.to_string(),
        default_path: default_path.to_string(),
        filter_name: "Drawings".to_string(),
        extensions: vec!["dwg".to_string()],
        save: false,
    }
}

fn table_control(id: &str) -> DialogControl {
    DialogControl::Table {
        id: id.to_string(),
        label: Some(id.to_string()),
        headers: vec!["Name".to_string(), "Value".to_string()],
        rows: vec![vec!["default".to_string(), "1".to_string()]],
        allow_add: true,
        allow_delete: true,
    }
}

fn panel_state(controls: Vec<DialogControl>) -> PluginPanelState {
    let mut def = PanelDef::new("test_panel", "Test Panel");
    def.controls = controls;
    PluginPanelState::from_def(def)
}

#[test]
fn snapshot_captures_nested_rows_columns_collapsed_fields_and_current_values() {
    let mut state = panel_state(vec![
        DialogControl::InfoText {
            text: "Information only".to_string(),
            align_h: None,
        },
        DialogControl::Button {
            id: "action".to_string(),
            label: "Action".to_string(),
            action: None,
            align_h: None,
            width: None,
        },
        DialogControl::Fields {
            id: "outer".to_string(),
            title: Some("Outer".to_string()),
            collapsed: true,
            controls: vec![
                text_control("name", "default name"),
                number_control("count", 1.0),
                DialogControl::Checkbox {
                    id: "enabled".to_string(),
                    label: "Enabled".to_string(),
                    default: false,
                },
                DialogControl::row(vec![
                    choice_control("mode", &["First", "Second"]),
                    DialogControl::Color {
                        id: "accent".to_string(),
                        label: "Accent".to_string(),
                        default: [1, 2, 3],
                    },
                    DialogControl::column(vec![
                        file_control("path", "default.dwg"),
                        DialogControl::Fields {
                            id: "inner".to_string(),
                            title: Some("Inner".to_string()),
                            collapsed: true,
                            controls: vec![table_control("grid")],
                        },
                    ]),
                ]),
            ],
        },
    ]);
    state
        .text_values
        .insert("name".to_string(), "  current name\t".to_string());
    state
        .text_values
        .insert("count".to_string(), " 0042.500 ".to_string());
    state.bool_values.insert("enabled".to_string(), true);
    state.choice_values.insert("mode".to_string(), 1);
    state.color_values.insert("accent".to_string(), [9, 8, 7]);
    state
        .file_values
        .insert("path".to_string(), r" C:\drafts\site plan.dwg ".to_string());
    state.table_values.insert(
        "grid".to_string(),
        vec![
            vec!["edited".to_string(), "2e".to_string()],
            vec![String::new(), "  raw  ".to_string()],
        ],
    );
    let before = state.clone();

    let snapshot = state.snapshot(73);

    assert_eq!(state, before, "snapshot must be read-only");
    assert_eq!(snapshot.panel_id, "test_panel");
    assert_eq!(snapshot.tab_id, 73);
    assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
    assert_eq!(snapshot.values.len(), 1);
    assert!(!snapshot.values.contains_key("action"));
    assert_eq!(snapshot.raw_text.len(), 3);
    assert_eq!(
        snapshot.raw_text.get("name").map(String::as_str),
        Some("  current name\t")
    );
    assert_eq!(
        snapshot.raw_text.get("count").map(String::as_str),
        Some(" 0042.500 ")
    );
    assert_eq!(
        snapshot.raw_text.get("path").map(String::as_str),
        Some(r" C:\drafts\site plan.dwg ")
    );

    let Some(DialogValue::Fields(outer)) = snapshot.values.get("outer") else {
        panic!("outer fields missing: {:?}", snapshot.values);
    };
    assert_eq!(outer.len(), 7);
    assert_eq!(
        outer.get("name"),
        Some(&DialogValue::Text("  current name\t".to_string()))
    );
    assert_eq!(outer.get("count"), Some(&DialogValue::Number(42.5)));
    assert_eq!(outer.get("enabled"), Some(&DialogValue::Bool(true)));
    assert_eq!(
        outer.get("mode"),
        Some(&DialogValue::Choice {
            index: 1,
            text: "Second".to_string(),
        })
    );
    assert_eq!(outer.get("accent"), Some(&DialogValue::Color([9, 8, 7])));
    assert_eq!(
        outer.get("path"),
        Some(&DialogValue::FilePath(
            r" C:\drafts\site plan.dwg ".to_string()
        ))
    );

    let Some(DialogValue::Fields(inner)) = outer.get("inner") else {
        panic!("inner fields missing: {outer:?}");
    };
    assert_eq!(
        inner.get("grid"),
        Some(&DialogValue::Table(vec![
            vec!["edited".to_string(), "2e".to_string()],
            vec![String::new(), "  raw  ".to_string()],
        ]))
    );
}

#[test]
fn snapshot_preserves_invalid_number_drafts_and_rejects_non_finite_values() {
    let mut state = panel_state(
        ["blank", "partial", "sign", "nan", "infinite", "valid"]
            .iter()
            .map(|id| number_control(id, 99.0))
            .collect(),
    );
    for (id, raw) in [
        ("blank", ""),
        ("partial", "1e+"),
        ("sign", "-"),
        ("nan", "NaN"),
        ("infinite", "inf"),
        ("valid", "-0.0250"),
    ] {
        state.text_values.insert(id.to_string(), raw.to_string());
    }

    let snapshot = state.snapshot(4);

    assert_eq!(snapshot.errors.len(), 5, "{:?}", snapshot.errors);
    assert!(snapshot.errors.windows(2).all(|pair| pair[0] <= pair[1]));
    for id in ["blank", "partial", "sign", "nan", "infinite"] {
        assert!(
            !snapshot.values.contains_key(id),
            "unexpected value for {id}"
        );
        assert!(
            snapshot
                .errors
                .iter()
                .any(|error| error.contains(&format!("control id '{id}'")))
        );
    }
    assert_eq!(
        snapshot.values.get("valid"),
        Some(&DialogValue::Number(-0.025))
    );
    assert_eq!(snapshot.raw_text.len(), 6);
    for (id, raw) in [
        ("blank", ""),
        ("partial", "1e+"),
        ("sign", "-"),
        ("nan", "NaN"),
        ("infinite", "inf"),
        ("valid", "-0.0250"),
    ] {
        assert_eq!(snapshot.raw_text.get(id).map(String::as_str), Some(raw));
    }
}

#[test]
fn title_updates_preserve_live_form_values_and_control_schema() {
    let mut state = panel_state(vec![text_control("length", "1.0")]);
    let original_controls = state.def.controls.clone();
    state.update_values(HashMap::from([
        (
            "title".to_string(),
            DialogValue::Text("IFC properties - Alignment-Axis-h-seg-001".to_string()),
        ),
        ("length".to_string(), DialogValue::Text("2.5".to_string())),
    ]));
    assert_eq!(state.def.title, "IFC properties - Alignment-Axis-h-seg-001");
    assert_eq!(state.def.controls, original_controls);
    assert_eq!(
        state.text_values.get("length").map(String::as_str),
        Some("2.5")
    );
    assert!(!state.text_values.contains_key("title"));
}

#[test]
fn styled_text_and_svg_are_presentation_only_and_parse_once() {
    // API v19: the SVG handle is built at registration (nested in a
    // collapsed card), and neither control contributes a form value.
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\">\
               <rect width=\"10\" height=\"10\" fill=\"#fff\"/></svg>";
    let state = panel_state(vec![
        DialogControl::StyledText {
            text: "Check passed".to_string(),
            style: ocs_plugin_api::dialog::TextStyle::Success,
            align_h: None,
        },
        DialogControl::Fields {
            id: "card".to_string(),
            title: Some("Card".to_string()),
            collapsed: true,
            controls: vec![DialogControl::Svg {
                id: "chart".to_string(),
                svg: svg.to_string(),
                height: Some(120.0),
            }],
        },
    ]);
    assert_eq!(
        state.svg_handles.get("chart"),
        Some(&iced::widget::svg::Handle::from_memory(
            svg.as_bytes().to_vec()
        ))
    );
    let snapshot = state.snapshot(0);
    assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
    assert!(!snapshot.values.contains_key("chart"));
    // Re-registering an updated definition rebuilds the handle.
    let mut def = state.def.clone();
    if let DialogControl::Fields { controls, .. } = &mut def.controls[1] {
        controls[0] = DialogControl::Svg {
            id: "chart".to_string(),
            svg: svg.replace("#fff", "#000"),
            height: None,
        };
    }
    let updated = PluginPanelState::from_def(def);
    assert_ne!(
        updated.svg_handles.get("chart"),
        state.svg_handles.get("chart")
    );
}

#[test]
fn snapshot_reports_duplicate_and_missing_ids_deterministically() {
    let mut state = panel_state(vec![DialogControl::Fields {
        id: "group".to_string(),
        title: None,
        collapsed: false,
        controls: vec![
            text_control("duplicate", "first"),
            DialogControl::column(vec![
                number_control("duplicate", 2.0),
                DialogControl::Button {
                    id: "duplicate".to_string(),
                    label: "Duplicate".to_string(),
                    action: None,
                    align_h: None,
                    width: None,
                },
            ]),
            text_control("", "unnamed"),
        ],
    }]);
    state
        .text_values
        .insert(String::new(), "current unnamed".to_string());

    let first = state.snapshot(0);
    let second = state.snapshot(0);

    assert_eq!(first.errors, second.errors);
    assert!(first.errors.windows(2).all(|pair| pair[0] <= pair[1]));
    assert!(
        first
            .errors
            .iter()
            .any(|error| error == "duplicate control id 'duplicate'")
    );
    assert!(
        first
            .errors
            .iter()
            .any(|error| error == "control has a missing id")
    );
    assert_eq!(
        first.raw_text.get("").map(String::as_str),
        Some("current unnamed")
    );
}

#[test]
fn snapshot_rejects_missing_values_invalid_choices_and_stale_state_keys() {
    let mut state = panel_state(vec![
        text_control("known", "current"),
        number_control("missing", 12.0),
        choice_control("mode", &["Only"]),
        DialogControl::Fields {
            id: "group".to_string(),
            title: None,
            collapsed: false,
            controls: vec![table_control("grid")],
        },
    ]);
    state.text_values.remove("missing");
    state.choice_values.insert("mode".to_string(), 9);
    state.bool_values.insert("known".to_string(), true);
    state.bool_values.insert("missing".to_string(), true);
    state
        .file_values
        .insert("known".to_string(), "wrong".to_string());
    state.table_values.insert("ghost".to_string(), Vec::new());
    state
        .text_values
        .insert("ghost_text".to_string(), "stale".to_string());
    state.collapsed_sections.insert("known".to_string());
    state.collapsed_sections.insert("ghost_section".to_string());

    let snapshot = state.snapshot(8);

    assert!(!snapshot.values.contains_key("missing"));
    assert!(!snapshot.values.contains_key("mode"));
    assert!(!snapshot.raw_text.contains_key("missing"));
    assert!(snapshot.errors.windows(2).all(|pair| pair[0] <= pair[1]));
    for expected in [
        "missing number value for control id 'missing'",
        "invalid choice index 9 for control id 'mode'",
        "invalid bool_values state type for control id 'known'",
        "invalid bool_values state type for control id 'missing'",
        "invalid file_values state type for control id 'known'",
        "unknown or stale table_values state id 'ghost'",
        "unknown or stale text_values state id 'ghost_text'",
        "invalid collapsed_sections state type for control id 'known'",
        "unknown or stale collapsed_sections state id 'ghost_section'",
    ] {
        assert!(
            snapshot.errors.iter().any(|error| error.contains(expected)),
            "missing {expected:?} in {:?}",
            snapshot.errors
        );
    }
}

#[test]
fn form_and_palette_styles_render_controls_and_preserve_snapshots() {
    const TEST_PANEL_W: f32 = 280.0;
    let controls = vec![
        DialogControl::sized(
            ocs_plugin_api::dialog::ControlWidth::Fill(1),
            vec![text_control("name", "Beam")],
        ),
        number_control("len", 10.0),
        choice_control("kind", &["Line", "Circle"]),
        DialogControl::Checkbox {
            id: "active".to_string(),
            label: "Active".to_string(),
            default: true,
        },
        DialogControl::Fields {
            id: "sec".to_string(),
            title: Some("Section".to_string()),
            collapsed: false,
            controls: vec![text_control("sub", "v")],
        },
        table_control("pts"),
        DialogControl::Button {
            id: "run".to_string(),
            label: "Run".to_string(),
            action: Some("(c:run)".to_string()),
            align_h: None,
            width: None,
        },
    ];

    let mut form_def = PanelDef::new("form_panel", "Form Panel").with_style(PanelStyle::Form);
    form_def.controls = controls.clone();
    let form_state = PluginPanelState::from_def(form_def);
    let _ = form_state.view(1, TEST_PANEL_W, Chrome::default());

    let mut palette_def =
        PanelDef::new("palette_panel", "Palette Panel").with_style(PanelStyle::Palette);
    palette_def.controls = controls;
    let palette_state = PluginPanelState::from_def(palette_def);
    let _ = palette_state.view(2, TEST_PANEL_W, Chrome::default());

    assert_eq!(
        form_state.snapshot(1).values,
        palette_state.snapshot(1).values
    );
}

/// A panel's folder field (API v32) reads back like a file field: its
/// path as a `FilePath` value and its exact text.
#[test]
fn a_folder_picker_reads_back_like_a_file_field() {
    let mut state = panel_state(vec![DialogControl::FolderPicker {
        id: "out".to_string(),
        label: "Folder".to_string(),
        default_path: "/plots".to_string(),
    }]);
    state
        .file_values
        .insert("out".to_string(), " /plots/2026 ".to_string());
    let snapshot = state.snapshot(5);
    assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
    assert_eq!(
        snapshot.values.get("out"),
        Some(&DialogValue::FilePath(" /plots/2026 ".to_string()))
    );
    assert_eq!(
        snapshot.raw_text.get("out").map(String::as_str),
        Some(" /plots/2026 ")
    );
}

/// A panel's date field (API v33) reads back as its text.
#[test]
fn a_date_field_reads_back_as_its_text() {
    let mut state = panel_state(vec![DialogControl::Date {
        id: "issued".to_string(),
        label: "Issued".to_string(),
        default: "2026-11-26".to_string(),
        format: String::new(),
    }]);
    assert_eq!(state.text_values.get("issued").unwrap(), "2026-11-26");
    state
        .text_values
        .insert("issued".to_string(), "2026-12-0".to_string());
    let snapshot = state.snapshot(5);
    assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
    assert_eq!(
        snapshot.values.get("issued"),
        Some(&DialogValue::Text("2026-12-0".to_string()))
    );
    assert_eq!(
        snapshot.raw_text.get("issued").map(String::as_str),
        Some("2026-12-0")
    );
}

/// API v37 controls (Slider, RadioGroup, single & multi ListBox, Password,
/// ImageButton) snapshot cleanly before and after MultiChoice / ChoiceOptions updates.
#[test]
fn api_v37_controls_and_multichoice_updates_keep_snapshots_valid() {
    let mut state = panel_state(vec![
        DialogControl::Slider {
            id: "sl".to_string(),
            label: "Opacity".to_string(),
            default: 50.0,
            min: 0.0,
            max: 100.0,
            step: Some(5.0),
        },
        DialogControl::RadioGroup {
            id: "rg".to_string(),
            label: "Material".to_string(),
            options: vec!["Steel".into(), "Timber".into()],
            default_index: 1,
            horizontal: true,
        },
        DialogControl::ListBox {
            id: "lb_single".to_string(),
            label: "Layer".to_string(),
            options: vec!["0".into(), "WALLS".into()],
            default_selected: vec![0],
            multi_select: false,
            height: Some(100.0),
        },
        DialogControl::ListBox {
            id: "lb_multi".to_string(),
            label: "Layers".to_string(),
            options: vec!["0".into(), "WALLS".into(), "DIMS".into()],
            default_selected: vec![0, 2],
            multi_select: true,
            height: Some(120.0),
        },
        DialogControl::Password {
            id: "pw".to_string(),
            label: "Token".to_string(),
            default: "init".to_string(),
        },
        DialogControl::ImageButton {
            id: "ib".to_string(),
            label: Some("Pick".to_string()),
            svg: "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"/>".to_string(),
            height: Some(24.0),
            action: None,
        },
    ]);

    let snap0 = state.snapshot(7);
    assert!(snap0.errors.is_empty(), "{:?}", snap0.errors);
    assert_eq!(snap0.values.get("sl"), Some(&DialogValue::Number(50.0)));
    assert_eq!(
        snap0.values.get("rg"),
        Some(&DialogValue::Choice {
            index: 1,
            text: "Timber".into(),
        })
    );
    assert_eq!(
        snap0.values.get("lb_multi"),
        Some(&DialogValue::MultiChoice {
            indices: vec![0, 2],
            texts: vec!["0".into(), "DIMS".into()],
        })
    );
    assert_eq!(snap0.values.get("pw"), Some(&DialogValue::Text("init".into())));

    // Updating MultiChoice and ChoiceOptions on multi-select ListBox must not leak
    // stale keys into `choice_values`.
    let mut updates = HashMap::new();
    updates.insert(
        "lb_multi".to_string(),
        DialogValue::MultiChoice {
            indices: vec![1],
            texts: Vec::new(),
        },
    );
    state.update_values(updates);
    let snap1 = state.snapshot(7);
    assert!(snap1.errors.is_empty(), "{:?}", snap1.errors);
    assert_eq!(
        snap1.values.get("lb_multi"),
        Some(&DialogValue::MultiChoice {
            indices: vec![1],
            texts: vec!["WALLS".into()],
        })
    );

    let mut opt_updates = HashMap::new();
    opt_updates.insert(
        "lb_multi".to_string(),
        DialogValue::ChoiceOptions {
            options: vec!["A".into(), "B".into()],
            selected_index: 1,
        },
    );
    state.update_values(opt_updates);
    let snap2 = state.snapshot(7);
    assert!(snap2.errors.is_empty(), "{:?}", snap2.errors);
    assert_eq!(
        snap2.values.get("lb_multi"),
        Some(&DialogValue::MultiChoice {
            indices: vec![1],
            texts: vec!["B".into()],
        })
    );
}

/// API v79: a popup opens closed, its content's values are in the snapshot
/// with its own open state, and opening one popup closes the other.
#[test]
fn popups_open_one_at_a_time_and_snapshot_their_content() {
    let popup = |id: &str, list: &str| DialogControl::Popup {
        id: id.to_string(),
        controls: vec![
            DialogControl::Button {
                id: format!("{id}_button"),
                label: id.to_string(),
                action: None,
                align_h: None,
                width: None,
            },
            choice_control(list, &["A", "B"]),
        ],
        width: None,
    };
    let mut panels = std::collections::BTreeMap::new();
    panels.insert(
        "test_panel".to_string(),
        panel_state(vec![DialogControl::row(vec![
            popup("objects", "object"),
            popup("layers", "layer"),
        ])]),
    );
    let open = |panels: &std::collections::BTreeMap<String, PluginPanelState>, id: &str| {
        panels["test_panel"].bool_values.get(id).copied()
    };
    assert_eq!(open(&panels, "objects"), Some(false));
    let toggle = |id: &str, on| PluginPanelMsg::BoolToggle("test_panel".into(), id.into(), on);
    let event = edit_panels(&mut panels, toggle("objects", true)).unwrap().unwrap();
    assert_eq!(event.value, Some(DialogValue::Bool(true)));
    edit_panels(&mut panels, toggle("layers", true)).unwrap();
    assert_eq!(open(&panels, "objects"), Some(false));
    assert_eq!(open(&panels, "layers"), Some(true));
    let snapshot = panels["test_panel"].snapshot(1);
    assert_eq!(snapshot.values.get("layers"), Some(&DialogValue::Bool(true)));
    assert!(snapshot.values.contains_key("object"));
    assert!(snapshot.values.contains_key("layer"));
}

/// API v109: a scrolled column is as tall as its shown controls, up to its
/// own height, and its controls are part of the panel.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_scrolled_column_stops_at_its_height() {
    use iced::advanced::{layout::Limits, renderer::Headless, widget::Tree};

    let _guard = crate::ui::headless_ui_lock();
    let renderer = iced::futures::executor::block_on(iced::Renderer::new(
        Default::default(),
        std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
    ))
    .expect("headless renderer");
    let mut state = panel_state(vec![DialogControl::scroll(
        120.0,
        (0..30).map(|n| text_control(&format!("t{n}"), "T")).collect(),
    )]);
    assert_eq!(state.snapshot(1).values.len(), 30);
    let height = |state: &PluginPanelState| {
        let mut view = state.view_control_inner(&state.def.controls[0], false);
        let mut tree = Tree::empty();
        tree.diff(view.as_widget_mut());
        let limits = Limits::new(iced::Size::ZERO, iced::Size::new(240.0, 2000.0));
        view.as_widget_mut().layout(&mut tree, &renderer, &limits).size().height
    };
    assert_eq!(height(&state), 120.0);
    state.hidden_controls = (1..30).map(|n| format!("t{n}")).collect();
    let one = height(&state);
    assert!(one > 10.0 && one < 80.0, "one control left: {one}");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn sized_columns_share_only_the_width_left_after_fixed_controls_and_gaps() {
    use iced::advanced::{layout::Limits, renderer::Headless, widget::Tree};
    use ocs_plugin_api::dialog::ControlWidth;

    let _guard = crate::ui::headless_ui_lock();
    let renderer = iced::futures::executor::block_on(iced::Renderer::new(
        Default::default(),
        std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
    ))
    .expect("headless renderer");
    let widths = |fixed, weight| {
        let state = panel_state(vec![DialogControl::row(vec![
            DialogControl::sized(ControlWidth::Fixed(fixed), vec![text_control("a", "A")]),
            DialogControl::sized(ControlWidth::Fill(weight), vec![text_control("b", "B")]),
            DialogControl::sized(ControlWidth::Fill(2), vec![text_control("c", "C")]),
        ])]);
        let snapshot = state.snapshot(1);
        assert!(snapshot.errors.is_empty());
        assert_eq!(snapshot.values.len(), 3);
        let mut row = state.view_control_inner(&state.def.controls[0], false);
        let mut tree = Tree::empty();
        tree.diff(row.as_widget_mut());
        let size = iced::Size::new(480.0 + 2.0 * km::TOOL_GAP, 100.0);
        let node = row.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &Limits::new(iced::Size::ZERO, size),
        );
        node.children()
            .iter()
            .map(|n| n.size().width)
            .collect::<Vec<_>>()
    };
    assert_eq!(widths(180.0, 1), [180.0, 100.0, 200.0]);
    assert_eq!(widths(120.0, 1), [120.0, 120.0, 240.0]);
    assert_eq!(widths(120.0, 0), widths(120.0, 1));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_table_menu_fills_only_the_requested_panel_column() {
    use iced::{Event, mouse};
    use iced_test::simulator::Simulator;
    use ocs_plugin_api::dialog::TableColumnKind;

    let _guard = crate::ui::headless_ui_lock();
    for style in [PanelStyle::Palette, PanelStyle::Form] {
        let table = DialogControl::TypedTable {
            id: "pipes".into(),
            label: Some("Pipe schedule".into()),
            headers: vec!["Pipe".into(), "Diameter".into(), "Length (m)".into()],
            rows: [["P-101", "DN50", "6.50"], ["P-102", "DN80", "4.25"], ["P-103", "DN100", "8.00"]]
                .map(|r| r.map(String::from).to_vec()).to_vec(),
            allow_add: false,
            allow_delete: false,
            columns: vec![TableColumnKind::ReadOnly, TableColumnKind::Text, TableColumnKind::Text],
        };
        let def = PanelDef::new("network", "Network").with_style(style).with_control(table);
        let state = PluginPanelState::from_def(def);
        let mut ui = Simulator::with_size(iced::Settings::default(), (500.0, 205.0),
            state.view(1, 500.0, Chrome::default()));
        let pos = ui.find("DN80").unwrap().visible_bounds().unwrap().center();
        ui.point_at(pos);
        ui.simulate([
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Right)),
        ]);
        ui.point_at(iced::Point::new(pos.x + 36.0, pos.y + 11.0));
        ui.simulate(iced_test::simulator::click());
        let messages: Vec<_> = ui.into_messages().collect();
        assert!(matches!(messages.as_slice(),
            [Message::PluginPanel(PluginPanelMsg::TableFillColumn(panel, table, 1, 1))]
                if panel == "network" && table == "pipes"
        ));
    }
}

/// A list that fills is as long as the panel allows, and the footer stands at
/// the bottom edge; in a low panel the list keeps its least height.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_filling_list_takes_the_height_left_above_the_footer() {
    use iced_test::simulator::Simulator;

    let _guard = crate::ui::headless_ui_lock();
    for style in [PanelStyle::Palette, PanelStyle::Form] {
        let list = DialogControl::ListBox {
            id: "tree".into(),
            label: String::new(),
            options: (0..60).map(|n| format!("Row {n}")).collect(),
            default_selected: vec![],
            multi_select: false,
            height: None,
        };
        let info = |text: &str| DialogControl::InfoText { text: text.to_string(), align_h: None };
        let def = PanelDef::new("tree", "Tree")
            .with_style(style)
            .with_control(info("Above"))
            .with_control(list)
            .with_control(info("Below"))
            .with_footer(info("Pinned"))
            .with_fill_height("tree", 100.0);
        let state = PluginPanelState::from_def(def);
        let places = |height: f32| {
            let mut ui = Simulator::with_size(iced::Settings::default(), (300.0, height),
                state.view(1, 300.0, Chrome::default()));
            ["Above", "Below", "Pinned"].map(|name| ui.find(name).unwrap().bounds())
        };
        let [_, below, pinned] = places(700.0);
        assert!(pinned.y + pinned.height > 680.0 && pinned.y + pinned.height <= 700.0, "{style:?}: {pinned:?}");
        assert!(below.y > pinned.y - 50.0 && below.y + below.height <= pinned.y, "{style:?}: {below:?}");
        let [above, below, pinned] = places(120.0);
        assert!(pinned.y + pinned.height <= 120.0, "{style:?}: {pinned:?}");
        assert!(below.y - (above.y + above.height) >= 100.0, "{style:?}: {below:?}");
    }
}

/// Ctrl+Z in a field takes back what was typed in it and says so, so that the
/// drawing does not undo a step as well.
#[test]
fn a_field_with_the_focus_keeps_the_undo_key() {
    use iced::keyboard::{self, Modifiers};
    use iced_test::simulator::{press_key, Simulator};

    fn ctrl(letter: &str) -> [iced::Event; 2] {
        let mut event = press_key(keyboard::Key::Character(letter.into()), None);
        if let iced::Event::Keyboard(keyboard::Event::KeyPressed { modifiers, .. }) = &mut event {
            *modifiers = Modifiers::COMMAND;
        }
        [iced::Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::COMMAND)), event]
    }

    for style in [PanelStyle::Palette, PanelStyle::Form] {
        let mut state = panel_state(vec![text_control("name", "")]);
        state.def.style = style;
        let chrome = Chrome { auto_collapse: false, floating: false, title_hovered: false };
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            (320.0, 400.0),
            state.view(0, 320.0, chrome),
        );
        assert_eq!(
            ui.simulate(ctrl("z")).last(),
            Some(&iced::event::Status::Ignored),
            "{style:?}: the drawing's key without a focus"
        );

        let field = ui
            .find(|candidate: iced_test::selector::Candidate<'_>| match candidate {
                iced_test::selector::Candidate::TextInput { visible_bounds, .. } => visible_bounds,
                _ => None,
            })
            .expect("a text field");
        ui.point_at(field.center());
        let _ = ui.simulate(iced_test::simulator::click());
        for letter in ["z", "y", "a", "c", "x"] {
            assert_eq!(
                ui.simulate(ctrl(letter)).last(),
                Some(&iced::event::Status::Captured),
                "{style:?} {letter}"
            );
        }
        assert_eq!(ui.tap_key(keyboard::key::Named::Delete), iced::event::Status::Captured, "{style:?}");
    }
}

/// Escape empties a search field, a field without a label, and is passed on
/// once there is nothing in it. A field with a label keeps its text.
#[test]
fn escape_empties_a_search_field() {
    use iced_test::simulator::Simulator;

    for (label, text, empties) in [("", "road", true), ("", "", false), ("Name", "road", false)] {
        let field = DialogControl::Text { id: "search".into(), label: label.into(), default: text.into() };
        let state = panel_state(vec![field]);
        let chrome = Chrome { auto_collapse: false, floating: false, title_hovered: false };
        let mut ui = Simulator::with_size(iced::Settings::default(), (320.0, 400.0), state.view(0, 320.0, chrome));
        let field = ui
            .find(|candidate: iced_test::selector::Candidate<'_>| match candidate {
                iced_test::selector::Candidate::TextInput { visible_bounds, .. } => visible_bounds,
                _ => None,
            })
            .expect("a text field");
        ui.point_at(field.center());
        let _ = ui.simulate(iced_test::simulator::click());
        let _ = ui.tap_key(iced::keyboard::key::Named::Escape);
        let emptied = ui.into_messages().any(|message| {
            matches!(message, Message::PluginPanel(PluginPanelMsg::TextChange(_, id, now)) if id == "search" && now.is_empty())
        });
        assert_eq!(emptied, empties, "{label:?} {text:?}");
    }
}

/// API v103: a row asked for with `ScrollToRow` is found in its list, also in
/// one that fills the panel, and the list is scrolled once for each request.
#[test]
fn a_row_asked_for_is_brought_into_view_once() {
    let options: Vec<String> = (0..200).map(|n| format!("Object {n}")).collect();
    let list = DialogControl::ListBox {
        id: "tree".into(),
        label: String::new(),
        options: vec!["Object".into()],
        default_selected: vec![0],
        multi_select: false,
        height: None,
    };
    let panel = PanelDef::new("objects", "Objects").with_control(list);
    for def in [panel.clone(), panel.with_fill_height("tree", 120.0)] {
        let mut state = PluginPanelState::from_def(def);
        state.update_values(HashMap::from([
            (
                "tree".to_string(),
                DialogValue::ChoiceOptions { options: options.clone(), selected_index: 150 },
            ),
            ("tree:scroll".to_string(), DialogValue::ScrollToRow(150)),
        ]));
        assert_eq!(state.choice_values["tree"], 150);
        assert_eq!(state.marks.scroll_lists::<()>("objects").units(), 1);
        assert_eq!(state.marks.scroll_lists::<()>("objects").units(), 0);

        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(300.0, 400.0),
            state.view(0, 300.0, Chrome::default()),
        );
        let mut bounds = |id: &str| {
            ui.find(iced::widget::Id::from(id.to_string())).expect("drawn").bounds()
        };
        let list = bounds("plugin-list-objects-tree");
        let row = bounds("plugin-list-row-objects-tree");
        assert!(row.y - list.y > list.height, "{row:?} is below the view of {list:?}");
    }
}

/// API v103: the mark of a field comes and goes and leaves its value alone.
#[test]
fn a_field_is_marked_invalid_until_the_plugin_takes_it_off() {
    let mut state =
        PluginPanelState::from_def(PanelDef::new("p", "P").with_control(text_control("size", "")));
    state.update_values(HashMap::from([
        ("size".to_string(), DialogValue::Text("x".into())),
        ("size:invalid".to_string(), DialogValue::Invalid(true)),
    ]));
    assert!(state.marks.is_invalid("size"));
    assert_eq!(state.text_values["size"], "x");
    state.update_values(HashMap::from([("size".to_string(), DialogValue::Invalid(false))]));
    assert!(!state.marks.is_invalid("size"));
    assert_eq!(state.text_values["size"], "x");
}
