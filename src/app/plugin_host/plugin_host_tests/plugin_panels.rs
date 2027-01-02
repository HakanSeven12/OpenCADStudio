use super::*;
use crate::ui::window::plugin_panel::PluginPanelMsg;
use crate::ui::messages::PanelsMsg;

fn api16_text_panel() -> ocs_plugin_api::dialog::PanelDef {
    use ocs_plugin_api::dialog::{DialogControl, PanelDef};

    PanelDef::new("panel", "Panel")
        .with_control(DialogControl::Text {
            id: "length".into(),
            label: "Length".into(),
            default: "1.0".into(),
        })
        .with_control(DialogControl::Button {
            id: "submit".into(),
            label: "Submit".into(),
            action: Some("PANEL_SUBMIT".into()),
            align_h: None,
            width: None,
        })
}

fn api16_number_panel() -> ocs_plugin_api::dialog::PanelDef {
    let mut panel = api16_text_panel();
    panel.controls[0] = ocs_plugin_api::dialog::DialogControl::Number {
        id: "length".into(),
        label: "Length".into(),
        default: 1.0,
        min: None,
        max: None,
        step: None,
    };
    panel
}

#[test]
fn api16_panel_registration_is_idempotent_and_owner_authenticated() {
    use ocs_plugin_api::dialog::DialogValue;

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let tab_id = app.tabs[0].id;
    let mut host = HostSession::new(&mut app, 0);

    assert!(host.register_panel_for_plugin("OWNER", api16_text_panel()));
    assert!(host.update_panel_for_plugin(
        "OWNER",
        "panel",
        std::collections::HashMap::from([(
            "length".to_string(),
            DialogValue::Text("2.5".to_string()),
        )]),
    ));
    assert!(
        host.register_panel_for_plugin("OWNER", api16_text_panel()),
        "unchanged re-registration must not reset the live draft"
    );
    let before = host.app.plugin_panels["panel"].clone();

    let mut foreign_panel = api16_text_panel();
    foreign_panel.title = "Foreign replacement".into();
    assert!(!host.register_panel_for_plugin("OTHER", foreign_panel));
    assert!(!host.update_panel_for_plugin(
        "OTHER",
        "panel",
        std::collections::HashMap::from([(
            "length".to_string(),
            DialogValue::Text("99.0".to_string()),
        )]),
    ));
    assert!(!host.toggle_panel_for_plugin("OTHER", "panel", Some(true)));
    assert!(host.panel_snapshot_for_plugin("OTHER", "panel").is_err());
    assert_eq!(host.app.plugin_panels.get("panel"), Some(&before));

    let snapshot = host.panel_snapshot_for_plugin("OWNER", "panel").unwrap();
    assert_eq!(snapshot.plugin_id, "OWNER");
    assert_eq!(snapshot.panel_id, "panel");
    assert_eq!(snapshot.tab_id, tab_id);
    assert_eq!(snapshot.values.len(), 1);
    assert_eq!(
        snapshot.values.get("length"),
        Some(&DialogValue::Text("2.5".to_string()))
    );
    assert_eq!(snapshot.raw_text.len(), 1);
    assert_eq!(
        snapshot.raw_text.get("length").map(String::as_str),
        Some("2.5")
    );
    assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
    let direct = host
        .panel_snapshot("PANEL")
        .expect("ordinary HostApi command read-back works");
    assert_eq!(direct.tab_id, tab_id);
    assert_eq!(direct.values.get("length"), snapshot.values.get("length"));
    assert!(!host.app.plugin_panels["panel"].visible);
    assert_eq!(host.app.plugin_panels.get("panel"), Some(&before));
}

#[test]
fn api16_panel_snapshot_uses_the_real_session_tab_without_document_writes() {
    use ocs_plugin_api::dialog::DialogValue;

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let first_tab_id = app.tabs[0].id;
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(host.register_panel_for_plugin("OWNER", api16_text_panel()));
    }
    let second_tab_id = app.push_test_document();
    assert_eq!(second_tab_id, app.tabs[1].id);
    assert_ne!(first_tab_id, second_tab_id);
    assert_eq!(app.active_tab, 0);

    let first_document = app.tabs[0].scene.session.document.clone();
    let second_document = app.tabs[1].scene.session.document.clone();
    let first = HostSession::new(&mut app, 0)
        .panel_snapshot_for_plugin("OWNER", "panel")
        .unwrap();
    let second = HostSession::new(&mut app, 1)
        .panel_snapshot_for_plugin("OWNER", "panel")
        .unwrap();

    assert_eq!(first.tab_id, first_tab_id);
    assert_eq!(second.tab_id, second_tab_id);
    assert_ne!(first.tab_id, second.tab_id);
    for snapshot in [&first, &second] {
        assert_eq!(snapshot.plugin_id, "OWNER");
        assert_eq!(snapshot.panel_id, "panel");
        assert_eq!(snapshot.values.len(), 1);
        assert_eq!(
            snapshot.values.get("length"),
            Some(&DialogValue::Text("1.0".to_string()))
        );
        assert_eq!(snapshot.raw_text.len(), 1);
        assert_eq!(
            snapshot.raw_text.get("length").map(String::as_str),
            Some("1.0")
        );
        assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
    }
    assert_eq!(app.tabs[0].scene.session.document, first_document);
    assert_eq!(app.tabs[1].scene.session.document, second_document);
    assert_eq!(app.active_tab, 0);
    assert!(app.tabs[0].history.pending.is_none());
    assert!(app.tabs[1].history.pending.is_none());
}

#[test]
fn api16_panel_snapshot_rejects_malformed_and_missing_panels_without_writes() {
    use ocs_plugin_api::dialog::DialogValue;

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let document_before = app.tabs[0].scene.session.document.clone();
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    assert!(host.register_panel_for_plugin("OWNER", api16_number_panel()));
    assert!(host.update_panel_for_plugin(
        "OWNER",
        "panel",
        std::collections::HashMap::from([(
            "length".to_string(),
            DialogValue::Text("-".to_string()),
        )]),
    ));
    let snapshot = host.panel_snapshot_for_plugin("OWNER", "panel").unwrap();

    assert_eq!(
        snapshot.raw_text.get("length").map(String::as_str),
        Some("-")
    );
    assert!(!snapshot.values.contains_key("length"));
    assert!(
        snapshot.errors.iter().any(|error| {
            error.contains("invalid finite number")
                && error.contains("'length'")
                && error.contains("'-'")
        }),
        "{:?}",
        snapshot.errors
    );

    let error = host
        .panel_snapshot_for_plugin("OWNER", "missing")
        .unwrap_err();
    assert!(error.contains("not registered"), "{error}");
    assert_eq!(host.document(), &document_before);
    assert_eq!(host.app.tabs[0].history.undo_stack.len(), undo_before);
    assert!(host.app.tabs[0].history.pending.is_none());
}

#[test]
fn api17_panel_reset_preserves_owner_and_aliases_remain_authenticated() {
    use crate::app::Message;
    use ocs_plugin_api::dialog::DialogValue;

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(host.register_panel_for_plugin("OWNER", api16_text_panel()));
        assert!(host.update_panel_for_plugin(
            "OWNER",
            "panel",
            std::collections::HashMap::from([(
                "length".to_string(),
                DialogValue::Text("2.5".to_string()),
            )]),
        ));
    }

    // The built-in reset path must retain the authenticated owner and
    // restore the declaration's defaults, not brick subsequent access.
    let _ = app.update(Message::PluginPanel(PluginPanelMsg::ButtonClick(
        "panel".to_string(),
        "reset".to_string(),
        Some("reset".to_string()),
    )));
    let mut host = HostSession::new(&mut app, 0);
    let snapshot = host
        .panel_snapshot_for_plugin("OWNER", "panel")
        .expect("owner remains able to read after reset");
    assert_eq!(
        snapshot.values.get("length"),
        Some(&DialogValue::Text("1.0".into()))
    );
    assert!(host.register_panel_for_plugin("OWNER", api16_text_panel()));
    assert!(host.update_panel_for_plugin(
        "OWNER",
        "PANEL",
        std::collections::HashMap::from([(
            "length".to_string(),
            DialogValue::Text("3.0".to_string()),
        )]),
    ));
    assert!(host.toggle_panel_for_plugin("OWNER", "Panel", Some(true)));
    assert!(!host.update_panel_for_plugin("OTHER", "panel", std::collections::HashMap::new(),));
    assert!(host.panel_snapshot_for_plugin("OTHER", "Panel").is_err());
}

#[test]
fn api17_explicit_plugin_panel_reopens_in_clean_screen_without_document_writes() {
    use ocs_plugin_api::dialog::{DialogControl, PanelDef};

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.clean_screen_saved.clean_screen = true;
    let mut host = HostSession::new(&mut app, 0);
    for id in ["cvifc.ifc_h_properties", "cvifc.ifc_v_properties"] {
        let panel = PanelDef::new(id, "IFC Alignment Segment")
            .with_command(format!(
                "CVI_IFC_{}_PANEL",
                if id.ends_with("h_properties") {
                    "H"
                } else {
                    "V"
                }
            ))
            .with_control(DialogControl::Text {
                id: "source_record".into(),
                label: "Source record".into(),
                default: "Alignment-Axis-h-seg-001".into(),
            })
            .with_control(DialogControl::Button {
                id: "apply".into(),
                label: "Apply".into(),
                action: Some("CVI_IFC_PANEL_APPLY".into()),
                align_h: None,
                width: None,
            });
        assert!(host.register_panel_for_plugin("opencad.civil_ifc", panel));
    }
    let panel_id = crate::ui::dock::PanelId::Plugin(1);
    let other_id = crate::ui::dock::PanelId::Plugin(2);
    assert!(!host.app.dock_panel_visible(panel_id));
    assert!(host.toggle_panel_for_plugin(
        "opencad.civil_ifc",
        "cvifc.ifc_h_properties",
        Some(true),
    ));
    assert!(host.app.dock_panel_visible(panel_id));
    assert!(
        matches!(
            host.app.dock_ui.dock.location(panel_id),
            Some((crate::app::config::DockSide::Left, _))
        ),
        "an explicit show places a new panel on the edge with Properties"
    );
    assert!(host.app.dock_panel_on_screen(panel_id));
    assert!(!host.app.dock_panel_visible(other_id));
    assert!(host.app.plugin_panels["cvifc.ifc_h_properties"].visible);
    assert!(!host.app.plugin_panels["cvifc.ifc_v_properties"].visible);
    assert_eq!(host.app.tabs[0].history.undo_stack.len(), 0);
    assert!(host.app.tabs[0].history.pending.is_none());
}

/// An app with the default layout and a drawing open.
fn panel_place_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.dock_ui.dock = Default::default();
    app.dock_ui.dock.ensure_settings();
    app.tabs[0].is_start = false;
    app
}

fn register(app: &mut OpenCADStudio, panel: &str) {
    use ocs_plugin_api::dialog::PanelDef;
    let mut host = HostSession::new(app, 0);
    assert!(host.register_panel_for_plugin("acme", PanelDef::new(panel, panel)));
}

fn open(app: &mut OpenCADStudio, panel: &str) {
    let mut host = HostSession::new(app, 0);
    assert!(host.toggle_panel_for_plugin("acme", panel, Some(true)));
}

fn place(app: &OpenCADStudio, panel: &str) -> Option<crate::app::config::DockSide> {
    let id = crate::ui::dock::PanelId::Plugin(app.plugins.plugin_panel_ids[panel]);
    app.dock_ui.dock.location(id).map(|(side, _)| side)
}

fn restarted(app: &OpenCADStudio, edit: impl FnOnce(&mut serde_json::Value)) -> OpenCADStudio {
    let mut saved = serde_json::to_value(app.current_config()).unwrap();
    edit(&mut saved);
    let mut again = panel_place_app();
    again.apply_config(serde_json::from_value(saved).unwrap());
    again
}

#[test]
fn a_plugin_panel_first_opens_on_the_edge_with_properties() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{FloatPanel, PanelId};

    let mut app = panel_place_app();
    app.dock_ui.dock.set_folded(DockSide::Left, true);
    let before = app.dock_ui.dock.clone();
    register(&mut app, "tree");
    assert_eq!(app.dock_ui.dock, before, "registering moves nothing");
    open(&mut app, "tree");
    assert_eq!(place(&app, "tree"), Some(DockSide::Left));
    assert_eq!(app.dock_ui.dock.location(PanelId::Properties), Some((DockSide::Left, 0)));

    let mut app = panel_place_app();
    app.dock_ui.dock.dock(PanelId::Properties, DockSide::Right, 0);
    register(&mut app, "tree");
    open(&mut app, "tree");
    assert_eq!(place(&app, "tree"), Some(DockSide::Right));

    let mut app = panel_place_app();
    app.dock_ui.dock.float(FloatPanel::new(PanelId::Properties, 100.0, 100.0, 300.0, 400.0));
    register(&mut app, "tree");
    open(&mut app, "tree");
    assert_eq!(place(&app, "tree"), Some(DockSide::Right));
}

#[test]
fn a_plugin_panel_comes_back_in_its_own_place() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{FloatPanel, PanelId};

    let mut app = panel_place_app();
    for panel in ["tree", "table", "list"] {
        register(&mut app, panel);
        open(&mut app, panel);
    }
    let number = |app: &OpenCADStudio, panel: &str| PanelId::Plugin(app.plugins.plugin_panel_ids[panel]);
    let table = number(&app, "table");
    app.dock_ui.dock.dock(table, DockSide::Right, 0);
    let list = number(&app, "list");
    app.dock_ui.dock.float(FloatPanel::new(list, 200.0, 150.0, 320.0, 420.0));

    // The next version of the plugin has one more panel, registered first.
    let mut again = restarted(&app, |_| {});
    for panel in ["new", "list", "table", "tree"] {
        register(&mut again, panel);
    }
    assert_eq!(place(&again, "new"), None);
    assert_eq!(place(&again, "table"), Some(DockSide::Right));
    assert_eq!(place(&again, "tree"), Some(DockSide::Left));
    open(&mut again, "list");
    let float = again.dock_ui.dock.float_rect(number(&again, "list")).expect("still floats");
    assert_eq!((float.x, float.y, float.w, float.h), (200.0, 150.0, 320.0, 420.0));

    // A panel whose plugin did not load this time keeps its place too.
    let third = restarted(&restarted(&app, |_| {}), |_| {});
    assert_eq!(third.dock_ui.dock.location(table), Some((DockSide::Right, 0)));

    // Settings from before the panels had names go by order one more time.
    let mut older = restarted(&app, |saved| {
        saved["dock"].as_object_mut().unwrap().remove("plugin_panels");
    });
    for panel in ["tree", "table", "list"] {
        register(&mut older, panel);
    }
    assert_eq!(place(&older, "tree"), Some(DockSide::Left));
    assert_eq!(place(&older, "table"), Some(DockSide::Right));
}

#[test]
fn plugin_panels_toggle_like_graphic_attributes_including_clean_screen() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.clean_screen_saved.clean_screen = true;
    let graphic_id = crate::ui::dock::PanelId::GraphicAttributes;
    assert!(!app.dock_panel_visible(graphic_id));
    let _ = app.update(crate::app::Message::Panels(PanelsMsg::ToggleGraphicAttributes));
    assert!(app.panels_shown.show_graphic_attributes);
    assert!(!app.dock_panel_visible(graphic_id));
    let _ = app.update(crate::app::Message::Panels(PanelsMsg::ToggleGraphicAttributes));
    assert!(!app.panels_shown.show_graphic_attributes);
    assert!(!app.dock_panel_visible(graphic_id));
    let _ = app.update(crate::app::Message::Panels(PanelsMsg::ToggleGraphicAttributes));
    assert!(app.panels_shown.show_graphic_attributes);
    assert!(!app.dock_panel_visible(graphic_id));

    let mut host = HostSession::new(&mut app, 0);
    let panel_id = crate::ui::dock::PanelId::Plugin(1);
    assert!(host.register_panel_for_plugin("opencad.civil_ifc", api16_text_panel()));
    // Like Graphic Attributes, the panel stays hidden in Clean Screen;
    // opening it still binds its values without a document edit.
    app.clean_screen_saved.clean_screen = false;
    let mut host = HostSession::new(&mut app, 0);
    assert!(!host.app.dock_panel_visible(panel_id));
    assert!(host.toggle_panel_for_plugin("opencad.civil_ifc", "panel", None));
    assert!(host.app.dock_panel_visible(panel_id));
    assert!(host.app.dock_panel_on_screen(panel_id));
    assert!(host.toggle_panel_for_plugin("opencad.civil_ifc", "panel", None));
    assert!(!host.app.dock_panel_visible(panel_id));
    assert!(!host.app.plugin_panels["panel"].visible);
    assert!(host.toggle_panel_for_plugin("opencad.civil_ifc", "panel", None));
    assert!(host.app.dock_panel_visible(panel_id));
    assert!(host.app.plugin_panels["panel"].visible);
    assert_eq!(host.app.tabs[0].history.undo_stack.len(), 0);
    assert!(host.app.tabs[0].history.pending.is_none());
}

/// A plugin's rows show for the selection they were given for, end with it,
/// and never reach the drawing (API v86).
#[test]
fn a_plugin_shows_rows_in_properties_for_the_selection_it_was_told_about() {
    use ocs_plugin_api::host::{PropertyRow, PropertySection};

    fn rows(value: &str) -> Vec<PropertySection> {
        vec![PropertySection {
            title: "Manhole".into(),
            rows: vec![PropertyRow { label: "Cover level".into(), value: value.into() }],
        }]
    }
    fn shown(app: &OpenCADStudio) -> Vec<String> {
        let sections = &app.tabs[0].properties.sections;
        let manhole = sections.iter().filter(|section| section.title == "Manhole");
        manhole
            .flat_map(|section| &section.props)
            .map(|row| match &row.value {
                crate::scene::model::object::PropValue::ReadOnly(value) => value.clone(),
                other => panic!("a plugin's row is read-only: {other:?}"),
            })
            .collect()
    }
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let tab_id = app.tabs[0].id;
    let mut line = || {
        let line = document::entities::Line::from_points(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(1.0, 0.0, 0.0),
        );
        app.tabs[0].scene.add_entity(EntityType::Line(line))
    };
    let (first, second) = (line(), line());
    let select = |app: &mut OpenCADStudio, handles: &[Handle]| {
        app.tabs[0].scene.replace_selection_exact(handles);
        app.refresh_properties();
        app.notify_plugins_selection_changed();
        app.selection_revision(tab_id)
    };
    let give = |app: &mut OpenCADStudio, plugin: &str, revision, sections| {
        HostSession::new(app, 0).set_selection_properties_for_plugin(plugin, tab_id, revision, sections)
    };

    let revision = select(&mut app, &[first]);
    assert!(give(&mut app, "acme", revision, rows("0.42")));
    assert_eq!(shown(&app), ["0.42"]);
    assert!(give(&mut app, "acme", revision, rows("0.43")));
    assert!(give(&mut app, "other", revision, rows("1.00")));
    assert_eq!(shown(&app), ["0.43", "1.00"], "each plugin's own rows, once");
    app.refresh_properties();
    assert_eq!(shown(&app), ["0.43", "1.00"], "a rebuild of the panel keeps them");

    let next = select(&mut app, &[second]);
    assert!(shown(&app).is_empty(), "another object, no rows of the last one");
    assert!(!give(&mut app, "acme", revision, rows("0.42")), "too late");
    assert!(shown(&app).is_empty());
    let again = select(&mut app, &[first]);
    assert!(again > next && shown(&app).is_empty(), "the same object again asks again");

    let many = vec![PropertySection { rows: vec![rows("x")[0].rows[0].clone(); 201], ..rows("x")[0].clone() }];
    assert!(!give(&mut app, "acme", again, many));
    assert!(give(&mut app, "acme", again, rows("0.42")));
    assert!(give(&mut app, "acme", again, Vec::new()), "no sections takes them away");
    assert!(shown(&app).is_empty());
    assert!(app.tabs[0].scene.session.document.get_entity(first).unwrap().common().extended_data.is_empty());

    let none = select(&mut app, &[]);
    assert!(!give(&mut app, "acme", none, rows("0.42")), "nothing is selected");
}

/// A plugin puts its sections above General and names the attributes it shows
/// itself; folded sections come back after a restart (API v122, #6557).
#[test]
fn a_plugin_says_where_its_rows_stand_and_which_attributes_they_cover() {
    use crate::app::Message;
    use crate::ui::properties::PropMsg;
    use ocs_plugin_api::host::{PropertyRow, PropertySection, SectionPlacement, SelectionPropertiesLayout};

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let tab_id = app.tabs[0].id;
    let mut mark = |block: &str| {
        let mut insert = document::entities::Insert::new(block, document::types::Vector3::new(0.0, 0.0, 0.0));
        for tag in ["NUMBER", "REMARK"] {
            insert.attributes.push(document::entities::AttributeEntity::new(tag.into(), "1".into()));
        }
        app.tabs[0].scene.add_entity(EntityType::Insert(Box::new(insert)))
    };
    let (a, b) = (mark("A"), mark("A"));
    let select = |app: &mut OpenCADStudio, handles: &[Handle]| {
        app.tabs[0].scene.replace_selection_exact(handles);
        app.refresh_properties();
        app.notify_plugins_selection_changed();
        app.selection_revision(tab_id)
    };
    let give = |app: &mut OpenCADStudio, plugin: &str, revision| {
        let sections = vec![PropertySection {
            title: format!("Position {plugin}"),
            rows: vec![PropertyRow { label: "Number".into(), value: "1".into() }],
        }];
        HostSession::new(app, 0).set_selection_properties_for_plugin(plugin, tab_id, revision, sections)
    };
    let place = |app: &mut OpenCADStudio, plugin: &str, revision, covered_attributes| {
        let layout = SelectionPropertiesLayout { placement: SectionPlacement::Top, covered_attributes };
        HostSession::new(app, 0).set_selection_properties_layout_for_plugin(plugin, tab_id, revision, layout)
    };
    let number = || vec!["number".to_string()];
    let titles = |app: &OpenCADStudio| {
        app.tabs[0].properties.sections.iter().map(|section| section.title.clone()).collect::<Vec<_>>()
    };
    let covered = |app: &OpenCADStudio| {
        let mut tags: Vec<_> = app.tabs[0].properties.covered_attributes.iter().cloned().collect();
        tags.sort();
        tags
    };

    let revision = select(&mut app, &[a]);
    let plain = titles(&app);
    assert!(!place(&mut app, "b", revision, vec![(b, number())]), "an object that is not selected");
    assert!(place(&mut app, "b", revision, vec![(a, number())]));
    assert!(covered(&app).is_empty(), "no section of its own, nothing to fold away");
    assert!(give(&mut app, "b", revision) && give(&mut app, "a", revision) && give(&mut app, "c", revision));
    assert!(place(&mut app, "a", revision, Vec::new()));
    let mut expected = vec!["Position a".to_string(), "Position b".into()];
    expected.extend(plain);
    expected.push("Position c".into());
    assert_eq!(titles(&app), expected);
    assert_eq!(covered(&app), ["NUMBER"]);
    app.refresh_properties();
    assert_eq!(titles(&app), expected, "a rebuild keeps the order");
    let tags_on_tab = |app: &OpenCADStudio| {
        let panel = &app.tabs[0].properties;
        let keys = panel.tab_order();
        ["NUMBER", "REMARK"].map(|tag| keys.contains(&crate::ui::properties::FieldKey::Attr(tag.into(), 0)))
    };
    assert_eq!(tags_on_tab(&app), [false, true]);

    let next = select(&mut app, &[a, b]);
    assert!(!place(&mut app, "b", revision, Vec::new()), "too late");
    assert!(covered(&app).is_empty());
    assert!(give(&mut app, "b", next) && place(&mut app, "b", next, vec![(a, number())]));
    assert!(covered(&app).is_empty(), "the row stands for both objects");
    assert!(place(&mut app, "b", next, vec![(a, number()), (b, vec!["NUMBER".into(), "REMARK".into()])]));
    assert_eq!(covered(&app), ["NUMBER"]);

    // Folding the attributes of one block folds those of every block.
    let block = app.tabs[0].properties.sections.iter().find(|s| s.title.ends_with(":A")).unwrap().clone();
    let key = app.tabs[0].properties.fold_key(&block);
    let _ = app.update(Message::Prop(PropMsg::SectionToggle(key.clone())));
    let other = crate::scene::model::object::PropSection { title: "Block:B".into(), ..block };
    assert!(app.tabs[0].properties.is_folded(&other));
    let saved = app.current_settings();
    assert_eq!(saved.collapsed_property_sections, [key]);
}

/// A plugin's editable rows show for the objects they stand for; an edit is
/// checked against the row and the selection and goes to that plugin as one
/// event for the changed row only (API v88, #5646).
#[test]
fn a_plugin_edits_its_rows_in_properties_for_part_of_the_selection() {
    use crate::app::Message;
    use crate::scene::model::object::PropValue;
    use crate::ui::properties::PropMsg;
    use ocs_plugin_api::host::{
        EditablePropertyRow, EditablePropertySection, PropertyEditor, PropertyValue,
    };

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let tab_id = app.tabs[0].id;
    let mut line = || {
        let line = document::entities::Line::from_points(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(1.0, 0.0, 0.0),
        );
        app.tabs[0].scene.add_entity(EntityType::Line(line))
    };
    let (a, b, c) = (line(), line(), line());
    app.tabs[0].scene.replace_selection_exact(&[a, b, c]);
    app.refresh_properties();
    app.notify_plugins_selection_changed();
    let revision = app.selection_revision(tab_id);
    let section = |targets: Vec<Handle>| EditablePropertySection {
        id: "marks".into(),
        title: "Elevation marks".into(),
        targets,
        rows: vec![
            EditablePropertyRow {
                id: "height".into(),
                label: "Text height".into(),
                value: PropertyValue::Mixed,
                display: String::new(),
                editor: PropertyEditor::Number { min: Some(0.0), max: None },
            },
            EditablePropertyRow {
                id: "position".into(),
                label: "Label position".into(),
                value: PropertyValue::Text("Above".into()),
                display: String::new(),
                editor: PropertyEditor::Choice(vec!["Above".into(), "Below".into()]),
            },
        ],
    };
    let give = |app: &mut OpenCADStudio, sections| {
        HostSession::new(app, 0)
            .set_editable_selection_properties_for_plugin("acme", tab_id, revision, sections)
    };
    let stray = Handle::new(0xFFFF);
    assert!(!give(&mut app, vec![section(vec![a, stray])]), "a target that is not selected");
    let mut twice = section(vec![a]);
    twice.rows[1].id = "height".into();
    assert!(!give(&mut app, vec![twice]), "a repeated row id");
    assert!(give(&mut app, vec![section(vec![a, b])]));

    let shown = app.tabs[0]
        .properties
        .sections
        .iter()
        .find(|section| section.title == "Elevation marks (2/3)")
        .expect("the section, with how many of the selection it stands for")
        .props
        .clone();
    let key = match &shown[0].value {
        PropValue::PluginEdit { key, mixed: true, options, .. } if options.is_empty() => key.clone(),
        other => panic!("a mixed number row: {other:?}"),
    };
    assert!(matches!(&shown[1].value, PropValue::PluginEdit { options, mixed: false, .. } if options.len() == 2));

    // Only the edits: the message boundary announces other things as well.
    let edits = || {
        let log = crate::plugin::v4_support::take_test_dispatch_log();
        log.into_iter().filter(|entry| entry.starts_with("SelectionPropertyEdited")).collect::<Vec<_>>()
    };
    edits();
    let commit = |app: &mut OpenCADStudio, value: &str| {
        let _ = app.update(Message::Prop(PropMsg::PluginEditInput { key: key.clone(), value: value.into() }));
        let _ = app.update(Message::Prop(PropMsg::PluginEditCommit(key.clone())));
        edits()
    };
    assert!(commit(&mut app, "abc").is_empty(), "not a number");
    assert!(commit(&mut app, "-1").is_empty(), "below the minimum");
    let _ = app.update(Message::Prop(PropMsg::PluginEditCommit(key.clone())));
    assert!(edits().is_empty(), "nothing typed, nothing sent");
    assert_eq!(
        commit(&mut app, " 3.5 "),
        [format!("SelectionPropertyEdited({tab_id}, marks, height, 2 targets, Number(3.5))")]
    );
    // Clicked into, typed in and left for another field or the drawing (#6509).
    let field = crate::ui::properties::FieldKey::PluginEdit(key.clone()).widget_id();
    for (pressed, typed) in [(false, "4.5"), (true, "5.5")] {
        let _ = app.update(Message::Prop(PropMsg::SyncActive(Some(field.clone()))));
        let _ = app.update(Message::Prop(PropMsg::PluginEditInput { key: key.clone(), value: typed.into() }));
        let _ = if pressed {
            // What a press in the drawing does before it picks.
            app.commit_active_prop_field()
        } else {
            app.update(Message::Prop(PropMsg::SyncActive(None)))
        };
        assert_eq!(
            edits(),
            [format!("SelectionPropertyEdited({tab_id}, marks, height, 2 targets, Number({typed}))")]
        );
    }
    let position = match &shown[1].value {
        PropValue::PluginEdit { key, .. } => key.clone(),
        _ => unreachable!(),
    };
    let _ = app.update(Message::Prop(PropMsg::PluginEditPick { key: position.clone(), value: "Above".into() }));
    assert!(edits().is_empty(), "the value it already has");
    let _ = app.update(Message::Prop(PropMsg::PluginEditPick { key: position, value: "Below".into() }));
    assert_eq!(edits().len(), 1);

    app.tabs[0].scene.replace_selection_exact(&[a]);
    app.refresh_properties();
    app.notify_plugins_selection_changed();
    assert!(commit(&mut app, "4").is_empty(), "rows of another selection send nothing");
    assert!(!app.tabs[0].properties.sections.iter().any(|section| section.title.starts_with("Elevation marks")));
}

#[test]
fn api17_update_panel_for_plugin_allows_owned_modal_dialog() {
    use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogValue};

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let dlg = DialogDef::new("Test Dialog").with_control(DialogControl::Text {
        id: "field1".into(),
        label: "Field 1".into(),
        default: "initial".into(),
    });
    app.open_plugin_dialog_on_tab(0, dlg, Some("MY_PLUGIN".to_string()));

    let mut host = HostSession::new(&mut app, 0);

    // Foreign plugin cannot update the dialog
    assert!(!host.update_panel_for_plugin(
        "OTHER_PLUGIN",
        "Test Dialog",
        std::collections::HashMap::from([("field1".into(), DialogValue::Text("hacked".into()))]),
    ));

    // Owner plugin can update by title
    assert!(host.update_panel_for_plugin(
        "MY_PLUGIN",
        "Test Dialog",
        std::collections::HashMap::from([("field1".into(), DialogValue::Text("updated".into()))]),
    ));
    let field1 = |host: &HostSession| {
        host.app
            .plugins.plugin_dialog_state
            .as_ref()
            .unwrap()
            .text_values
            .get("field1")
            .cloned()
    };
    assert_eq!(field1(&host).as_deref(), Some("updated"));

    // Owner plugin can also update with empty panel_id (active dialog convention)
    assert!(host.update_panel_for_plugin(
        "MY_PLUGIN",
        "",
        std::collections::HashMap::from([(
            "field1".into(),
            DialogValue::Text("empty_id_update".into())
        )]),
    ));
    assert_eq!(field1(&host).as_deref(), Some("empty_id_update"));
}

/// A plugin that registers its open panel again with new labels (a plugin
/// started again in another language does) keeps it open.
#[test]
fn reregistering_a_changed_panel_keeps_it_open() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    assert!(host.register_panel_for_plugin("OWNER", api16_text_panel()));
    assert!(host.toggle_panel_for_plugin("OWNER", "panel", Some(true)));

    let mut translated = api16_text_panel();
    translated.title = "Tablero".into();
    assert!(host.register_panel_for_plugin("OWNER", translated));

    let panel = &host.app.plugin_panels["panel"];
    assert_eq!(panel.def.title, "Tablero");
    assert!(
        panel.visible,
        "the open panel closed when its plugin registered it again"
    );
}

/// Asks for a text, then shows a dialog, then asks for a point.
#[derive(Default)]
struct AsksThenShowsDialog {
    step: u32,
}

impl ocs_plugin_api::host::InteractiveCommand for AsksThenShowsDialog {
    fn prompt(&self) -> String {
        if self.step < 2 { "How many: " } else { "Base point: " }.to_owned()
    }
    fn on_point(&mut self, _pt: [f64; 3]) -> ocs_plugin_api::host::CommandStep {
        ocs_plugin_api::host::CommandStep::Done
    }
    fn on_enter(&mut self) -> ocs_plugin_api::host::CommandStep {
        if self.step == 0 {
            self.step = 1;
        }
        ocs_plugin_api::host::CommandStep::NeedPoint
    }
    fn modal_dialog(&self) -> Option<ocs_plugin_api::dialog::DialogDef> {
        (self.step == 1).then(|| ocs_plugin_api::dialog::DialogDef::new("Settings"))
    }
    fn on_dialog_response(
        &mut self,
        _response: ocs_plugin_api::dialog::DialogResponse,
    ) -> ocs_plugin_api::host::CommandStep {
        self.step = 2;
        ocs_plugin_api::host::CommandStep::NeedPoint
    }
}

/// A dialog a plugin command shows after one of its prompts opens, and the
/// answered prompt is not printed again.
#[test]
fn a_dialog_shown_after_a_prompt_opens() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    HostSession::new(&mut app, 0).start_interactive(Box::new(AsksThenShowsDialog::default()));
    assert!(!app.dialog_open(crate::app::ModalKind::PluginDialog));
    let asked = |app: &OpenCADStudio, prompt: &str| {
        app.command_line.history.iter().filter(|e| e.text.contains(prompt)).count()
    };
    let before = asked(&app, "How many");

    let step = app.tabs[0].active_cmd.as_mut().unwrap().on_enter();
    let _ = app.apply_cmd_result(step);
    assert!(app.dialog_open(crate::app::ModalKind::PluginDialog), "the dialog did not open");
    assert_eq!(
        app.plugins.plugin_dialog_state.as_ref().unwrap().def.title,
        "Settings"
    );
    assert_eq!(asked(&app, "How many"), before);

    let _ = app.on_plugin_dialog_submit();
    assert!(!app.dialog_open(crate::app::ModalKind::PluginDialog));
    assert!(app.tabs[0].active_cmd.is_some());
    assert_eq!(asked(&app, "Base point"), 1);
}

/// Enter in a text field of a plugin's panel stays in the field. The program
/// gives a key no widget takes to the command line, where Enter repeats the
/// last command. The plugin hears `submit` after the `change` of the last key;
/// a table cell reports its edits only.
#[test]
fn enter_in_a_text_field_of_a_panel_goes_to_the_plugin_only() {
    use iced::event::Status;
    use iced::keyboard::key::Named;
    use ocs_plugin_api::dialog::{DialogControl, PanelDef, PanelStyle};

    let (id, label) = (|| "field".to_string(), || "Field".to_string());
    let fields = [
        DialogControl::Text { id: id(), label: label(), default: "1".into() },
        DialogControl::Number { id: id(), label: label(), default: 1.0, min: None, max: None, step: None },
        DialogControl::Password { id: id(), label: label(), default: "1".into() },
        DialogControl::Date { id: id(), label: label(), default: "2026-01-01".into(), format: String::new() },
        DialogControl::Table {
            id: id(),
            label: None,
            headers: vec!["Name".into(), "Width".into()],
            rows: vec![vec!["a".into(), "1".into()]],
            allow_add: false,
            allow_delete: false,
        },
    ];

    let _one = crate::headless_ui_lock();
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    for style in [PanelStyle::Palette, PanelStyle::Form] {
        for field in &fields {
            let panel = PanelDef::new("panel", "Panel").with_control(field.clone()).with_style(style);
            assert!(HostSession::new(&mut app, 0).register_panel_for_plugin("OWNER", panel));
            let view = app.plugin_panels["panel"].view(1, 300.0, Default::default());
            let mut ui =
                iced_test::Simulator::with_size(iced::Settings::default(), (300.0, 200.0), view);
            // Down the panel until a click lands in a field that takes typing.
            let typed = (0..50).any(|step| {
                ui.point_at(iced::Point::new(220.0, 4.0 * step as f32));
                ui.simulate(iced_test::simulator::click());
                ui.typewrite("2") == Status::Captured
            });
            assert!(typed, "no field to type in: {style:?} {field:?}");
            assert_eq!(ui.tap_key(Named::Enter), Status::Captured, "{style:?} {field:?}");
            let messages: Vec<_> = ui.into_messages().collect();
            crate::plugin::v4_support::take_test_dispatch_log();
            for message in messages {
                let _ = app.update(message);
            }
            let mut heard = crate::plugin::v4_support::take_test_dispatch_log();
            heard.retain(|notification| notification.starts_with("PanelAction"));
            let expected: &[&str] = match field {
                DialogControl::Table { .. } => &["PanelAction(panel.field, cell_change)"],
                _ => &["PanelAction(panel.field, change)", "PanelAction(panel.field, submit)"],
            };
            assert_eq!(heard, expected, "{style:?} {field:?}");
        }
    }
}

#[test]
fn a_panel_opens_by_its_name_but_never_takes_a_command_over() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    for (id, title) in [("acme.save", "Save as"), ("acme.data", "Map data")] {
        let mut panel = api16_text_panel();
        (panel.id, panel.title) = (id.into(), title.into());
        assert!(HostSession::new(&mut app, 0).register_panel_for_plugin("OWNER", panel));
    }

    let _ = app.dispatch_command("SAVEAS");
    let _ = app.dispatch_command("MAPDATA");

    assert!(!app.plugin_panels["acme.save"].visible, "SAVEAS saves the drawing");
    assert!(app.plugin_panels["acme.data"].visible);
}
