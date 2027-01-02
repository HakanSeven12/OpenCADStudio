// Tests for the plugin host IPC surface.

use super::quad::quad_item_icon;
use super::*;
use crate::app::OpenCADStudio;
use crate::entities::traits::RenderConvertible;
use document::entities::{Line, Point};
use document::xdata::XDataValue;
use ocs_plugin_api::host::DocumentReader;
use crate::ui::properties::PropMsg;
use crate::ui::messages::HistoryMsg;

/// Plugins get the service's rules: an attribute counts as a use, and a
/// rename reaches it, as they do on the command line.
#[test]
fn linetype_operations_follow_the_shared_rules() {
    use ocs_plugin_api::host::TableOperation as Op;
    let create = |name: &str, pattern: &[f64]| Op::LinetypeCreate {
        name: name.to_owned(),
        description: String::new(),
        pattern: pattern.to_vec(),
    };
    let rename = |from: &str, to: &str| Op::LinetypeRename {
        from: from.to_owned(),
        to: to.to_owned(),
    };
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);

    assert!(
        host.linetype_operation(create("Gap First", &[-1.0, 1.0]))
            .is_err()
    );
    assert!(
        host.linetype_operation(create("Comma,Name", &[1.0, -1.0]))
            .is_err()
    );
    assert!(
        host.linetype_operation(create("dashed", &[1.0, -1.0]))
            .is_err(),
        "a standard name is taken"
    );
    let created = host
        .linetype_operation(create("Posts", &[12.0, -3.0, 2.0, -3.0]))
        .unwrap();
    let stored = host.document().line_types.get("Posts").unwrap();
    assert_eq!(stored.handle, created);
    assert_eq!(stored.pattern_length, 20.0);

    assert!(
        host.linetype_operation(rename("Posts", "POSTS")).is_err(),
        "a plugin still cannot change only the case"
    );

    let mut attribute = document::entities::AttributeEntity::new("TAG".into(), "VALUE".into());
    attribute.common.linetype = "Posts".into();
    let mut insert = document::entities::Insert::new("HOLDER", document::Vector3::ZERO);
    insert.attributes.push(attribute);
    let insert = host
        .document_mut()
        .add_entity(EntityType::Insert(Box::new(insert)))
        .unwrap();
    let delete = |name: &str| Op::LinetypeDelete {
        name: name.to_owned(),
    };
    let refusal = host.linetype_operation(delete("Posts")).unwrap_err();
    assert!(refusal.contains("PURGE"), "{refusal}");

    let renamed = host.linetype_operation(rename("Posts", "Rails")).unwrap();
    assert_eq!(renamed, created, "the handle survives");
    let Some(EntityType::Insert(insert)) = host.document().get_entity(insert) else {
        panic!("the insert is gone");
    };
    assert_eq!(insert.attributes[0].common.linetype, "Rails");
}

/// Saves the drawing as DXF, opens the file in a new app and returns the
/// stored size of the paper of layout `name`.
fn reopened_paper(app: &mut OpenCADStudio, name: &str) -> (f64, f64) {
    use document::objects::ObjectType;
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("page.dxf").to_string_lossy().to_string();
    let saved = app.automation_op(&serde_json::json!({"op":"save","path":path}).to_string());
    assert_eq!(saved["ok"], true, "the save reported success: {saved}");
    let mut reopened = OpenCADStudio::new_for_test();
    let opened = reopened.automation_op(&serde_json::json!({"op":"open","path":path}).to_string());
    assert_eq!(opened["ok"], true, "the open reported success: {opened}");
    let i = reopened.active_tab;
    reopened.tabs[i]
        .scene
        .session
        .document
        .objects
        .values()
        .find_map(|object| match object {
            ObjectType::Layout(layout) if layout.name == name => {
                Some((layout.paper_width, layout.paper_height))
            }
            _ => None,
        })
        .expect("the layout is in the file")
}

/// A page set by a plugin on a layout that was never opened is the layout's
/// page from then on: the save does not write the layout back as unopened.
#[test]
fn plugin_page_setup_of_an_unopened_layout_survives_a_save() {
    use ocs_plugin_api::host::TableOperation as Op;
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    assert!(app.tabs[tab].scene.layout_setup.unopened_layouts.contains("Layout1"));
    let mut host = HostSession::new(&mut app, tab);
    host.layout_operation(Op::LayoutSetPage {
        name: "Layout1".to_owned(),
        paper_size: Some([123.0, 77.0]),
        rotation: None,
        scale: None,
    })
    .unwrap();
    drop(host);
    assert_eq!(reopened_paper(&mut app, "Layout1"), (123.0, 77.0), "LayoutSetPage");

    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    let mut host = HostSession::new(&mut app, tab);
    host.layout_operation(Op::LayoutSetPlotSettings {
        name: "Layout1".to_owned(),
        texts: Vec::new(),
        reals: vec![(44, 123.0), (45, 77.0)],
        ints: Vec::new(),
    })
    .unwrap();
    drop(host);
    assert_eq!(reopened_paper(&mut app, "Layout1"), (123.0, 77.0), "LayoutSetPlotSettings");
}

/// A layout read from a DXF file keeps the plot settings groups it was read
/// with, and the writer repeats them for as long as the layout holds them.
#[test]
fn plugin_page_setup_of_a_layout_read_from_dxf_survives_a_dxf_save() {
    use document::objects::ObjectType;
    use ocs_plugin_api::host::TableOperation as Op;
    let dir = tempfile::tempdir().expect("a temporary directory");
    let file = |name: &str| dir.path().join(name).to_string_lossy().to_string();
    let save = |app: &mut OpenCADStudio, path: &str| {
        let saved = app.automation_op(&serde_json::json!({"op":"save","path":path}).to_string());
        assert_eq!(saved["ok"], true, "the save reported success: {saved}");
    };
    let open = |path: &str| {
        let mut app = OpenCADStudio::new_for_test();
        let opened = app.automation_op(&serde_json::json!({"op":"open","path":path}).to_string());
        assert_eq!(opened["ok"], true, "the open reported success: {opened}");
        app
    };
    let sheet = |app: &OpenCADStudio| {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .objects
            .values()
            .find_map(|object| match object {
                ObjectType::Layout(layout) if !layout.name.eq_ignore_ascii_case("Model") => {
                    Some(layout.clone())
                }
                _ => None,
            })
            .expect("a paper-space layout")
    };
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let name = sheet(&app).name.clone();
    // Opening the layout gives it a page setup, so the file has one to repeat.
    let tab = app.active_tab;
    HostSession::new(&mut app, tab)
        .layout_operation(Op::LayoutSetCurrent { name: name.clone() })
        .unwrap();
    save(&mut app, &file("first.dxf"));

    let mut app = open(&file("first.dxf"));
    let tab = app.active_tab;
    let mut host = HostSession::new(&mut app, tab);
    host.layout_operation(Op::LayoutSetPage {
        name: name.clone(),
        paper_size: Some([123.0, 77.0]),
        rotation: None,
        scale: None,
    })
    .unwrap();
    host.layout_operation(Op::LayoutSetPlotSettings {
        name,
        texts: vec![(7, "shop.ctb".to_owned())],
        reals: Vec::new(),
        ints: Vec::new(),
    })
    .unwrap();
    drop(host);
    save(&mut app, &file("second.dxf"));

    let reopened = sheet(&open(&file("second.dxf")));
    assert_eq!((reopened.paper_width, reopened.paper_height), (123.0, 77.0));
    assert_eq!(reopened.plot_style_sheet, "shop.ctb");
}

/// A layout a plugin creates, renames or deletes shows in the layout tab
/// bar at once, as one made from the tab bar does.
#[test]
fn plugin_layout_changes_reach_the_layout_tab_bar() {
    use ocs_plugin_api::host::TableOperation as Op;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let tabs = |app: &OpenCADStudio| app.tabs[0].scene.cached_layout_names().to_vec();
    let before = tabs(&app);
    assert!(!before.iter().any(|n| n == "Plugin Sheet"));

    let mut host = HostSession::new(&mut app, 0);
    host.layout_operation(Op::LayoutCreate {
        name: "Plugin Sheet".to_owned(),
    })
    .unwrap();
    drop(host);
    assert!(
        tabs(&app).iter().any(|n| n == "Plugin Sheet"),
        "the new layout is missing from the tab bar: {:?}",
        tabs(&app)
    );

    let mut host = HostSession::new(&mut app, 0);
    host.layout_operation(Op::LayoutRename {
        from: "Plugin Sheet".to_owned(),
        to: "Renamed Sheet".to_owned(),
    })
    .unwrap();
    drop(host);
    let names = tabs(&app);
    assert!(names.iter().any(|n| n == "Renamed Sheet"), "{names:?}");
    assert!(!names.iter().any(|n| n == "Plugin Sheet"), "{names:?}");

    let mut host = HostSession::new(&mut app, 0);
    host.layout_operation(Op::LayoutDelete {
        name: "Renamed Sheet".to_owned(),
    })
    .unwrap();
    drop(host);
    assert_eq!(tabs(&app), before);
}

/// A plugin sets the drawing's custom properties like DWGPROPS OK: a
/// listed name replaces the value (trimmed, any case) or is appended, the
/// rest stay, a text showing the property updates, and it is one undo step.
#[test]
fn plugin_sets_custom_properties_in_one_undo_step() {
    use document::entities::{EntityType, MText};
    use ocs_plugin_api::host::TableOperation as Op;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let props = |app: &OpenCADStudio| {
        app.tabs[0]
            .scene
            .session.document
            .summary_info
            .custom_properties
            .clone()
    };
    let pairs = |p: &[(&str, &str)]| -> Vec<(String, String)> {
        p.iter()
            .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
            .collect()
    };
    let set = |p: &[(&str, &str)]| Op::CustomPropertiesSet {
        properties: pairs(p),
    };
    let document = &mut app.tabs[0].scene.session.document;
    document.summary_info.custom_properties = pairs(&[("Cost", "12,5"), ("Keep", "k")]);
    let text = document
        .add_entity(EntityType::MText(Box::new(MText::new())))
        .unwrap();
    crate::entities::field::set_text_field(
        document,
        text,
        Some((r"\AcVar CustomDP.cost".to_string(), vec![])),
        "12,5",
    );
    let before = props(&app);

    let mut host = HostSession::new(&mut app, 0);
    assert!(
        host.table_operation(set(&[(" ", "x")])).is_err(),
        "empty name"
    );
    assert!(
        host.table_operation(set(&[("New", "1"), ("new ", "2")]))
            .is_err(),
        "the same name twice"
    );
    drop(host);
    assert_eq!(props(&app), before, "a refused list changes nothing");

    app.finish_pending_history(0);
    let undo_before = app.tabs[0].history.undo_stack.len();
    app.tabs[0].dirty = false;
    let mut host = HostSession::new(&mut app, 0);
    host.table_operation(set(&[("cost ", "99"), ("Added", "a")]))
        .unwrap();
    drop(host);
    app.finish_pending_history(0);
    assert_eq!(
        props(&app),
        pairs(&[("Cost", "99"), ("Keep", "k"), ("Added", "a")])
    );
    assert!(app.tabs[0].dirty);
    let Some(EntityType::MText(shown)) = app.tabs[0].scene.session.document.get_entity(text) else {
        panic!("the text stays");
    };
    assert_eq!(shown.value, "99", "the field shows the new value");
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 1,
        "one undo step"
    );

    let mut host = HostSession::new(&mut app, 0);
    host.table_operation(set(&[("COST", "99")])).unwrap();
    drop(host);
    app.finish_pending_history(0);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 1,
        "no change, no undo step"
    );

    app.undo_steps(1);
    assert_eq!(props(&app), before, "undo puts the old properties back");
}

/// A plugin sets a block's insertion units in one undo step; a code outside
/// 0-24, a missing block or the same value change nothing.
#[test]
fn plugin_sets_block_units_in_one_undo_step() {
    use document::entities::{EntityType, Line};
    use ocs_plugin_api::host::TableOperation as Op;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let line = app.tabs[0]
        .scene
        .session
        .document
        .add_entity(EntityType::Line(Line::default()))
        .unwrap();
    let mut host = HostSession::new(&mut app, 0);
    host.table_operation(Op::BlockCreate {
        name: "Panel".into(),
        entities: vec![line],
        base_point: [0.0; 3],
        erase_originals: false,
        description: None,
    })
    .unwrap();
    drop(host);
    app.finish_pending_history(0);
    let units = |app: &OpenCADStudio| app.tabs[0].scene.session.document.block_records.get("Panel").unwrap().units;
    let set = |name: &str, units: i16| Op::BlockUnitsSet { name: name.into(), units };
    assert_eq!(units(&app), 0);
    let undo_before = app.tabs[0].history.undo_stack.len();

    let mut host = HostSession::new(&mut app, 0);
    assert!(host.table_operation(set("Panel", 25)).is_err(), "not a units code");
    assert!(host.table_operation(set("Missing", 6)).is_err(), "no such block");
    host.table_operation(set(" panel ", 6)).unwrap();
    drop(host);
    app.finish_pending_history(0);
    assert_eq!(units(&app), 6, "metres");
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 1, "one undo step");

    let mut host = HostSession::new(&mut app, 0);
    host.table_operation(set("Panel", 6)).unwrap();
    drop(host);
    app.finish_pending_history(0);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 1, "no change, no undo step");

    app.undo_steps(1);
    assert_eq!(units(&app), 0, "undo puts the old units back");
}

/// A plugin shows a visibility state on one block reference in one undo step.
/// The value reads back, also after a save, and the definition and the other
/// references stay as they are.
#[test]
fn plugin_sets_a_visibility_state_on_one_reference() {
    use crate::scene::block_visibility;
    use document::entities::{EntityType, Insert, Line};
    use document::types::Vector3;
    use ocs_plugin_api::host::TableOperation as Op;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let line = |y: f64| {
        EntityType::Line(Line::from_points(
            Vector3::new(0.0, y, 0.0),
            Vector3::new(5.0, y, 0.0),
        ))
    };
    let scene = &mut app.tabs[0].scene;
    scene.define_block_raw("GATE", Vector3::ZERO, vec![line(0.0), line(1.0)]);
    scene.define_block_raw("PLAIN", Vector3::ZERO, vec![line(0.0)]);
    let doc = &mut scene.session.document;
    let record = doc.block_records.get("GATE").unwrap();
    let (definition, members) = (record.handle, record.entity_handles.clone());
    let parameter = block_visibility::create(doc, definition, Vector3::new(1.0, 2.0, 0.0)).unwrap();
    let shut = block_visibility::add_state(doc, parameter, "Shut", 0).unwrap();
    block_visibility::set_visible(doc, parameter, shut, &[members[0]], false);
    let mut insert = |name: &str, layer: &str| {
        let mut insert = Insert::new(name, Vector3::new(20.0, 0.0, 0.0));
        insert.common.layer = layer.into();
        doc.add_entity(EntityType::Insert(Box::new(insert))).unwrap()
    };
    let (first, second) = (insert("GATE", "0"), insert("GATE", "0"));
    let (plain, locked) = (insert("PLAIN", "0"), insert("GATE", "Locked"));
    let mut layer = document::tables::Layer::new("Locked");
    layer.handle = doc.allocate_handle();
    layer.lock();
    doc.layers.add(layer).unwrap();
    let open = doc.dynamic_visibility_for_insert(first).unwrap().1.states[0]
        .name
        .clone();

    let value = |doc: &document::Document, insert: Handle| {
        let all = doc
            .dynamic_block_properties(definition, Some(insert))
            .unwrap();
        let found = all.into_iter().find(|p| p.type_code == 5).unwrap();
        format!("{:?}", found.value)
    };
    let hidden = |doc: &document::Document, insert: Handle| {
        let Some(EntityType::Insert(i)) = doc.get_entity(insert) else {
            panic!("no reference");
        };
        let record = doc.block_records.get(&i.block_name).unwrap();
        let members = record.entity_handles.iter();
        members
            .filter(|h| doc.get_entity(**h).is_some_and(|e| e.common().invisible))
            .count()
    };
    let set = |app: &mut OpenCADStudio, insert: Handle, state: &str| {
        let mut host = HostSession::new(app, 0);
        let result = host.table_operation(Op::BlockVisibilitySet {
            insert,
            state: state.into(),
        });
        drop(host);
        app.finish_pending_history(0);
        result
    };
    let depth = |app: &OpenCADStudio| app.tabs[0].history.undo_stack.len();
    let before = depth(&app);

    assert!(set(&mut app, first, "Ajar").is_err(), "no such state");
    assert!(set(&mut app, plain, "Shut").is_err(), "no states");
    assert!(
        set(&mut app, members[0], "Shut").is_err(),
        "not a reference"
    );
    assert!(set(&mut app, locked, "Shut").is_err(), "locked layer");
    set(&mut app, first, &open).unwrap();
    assert_eq!(depth(&app), before, "nothing changed, no undo step");

    assert_eq!(set(&mut app, first, "Shut"), Ok(first));
    assert_eq!(depth(&app), before + 1, "one undo step");
    let doc = &app.tabs[0].scene.session.document;
    assert!(value(doc, first).contains("Shut"), "{}", value(doc, first));
    assert!(value(doc, second).contains(&open), "{}", value(doc, second));
    assert_eq!((hidden(doc, first), hidden(doc, second)), (1, 0));
    assert!(
        !doc.get_entity(members[0]).unwrap().common().invisible,
        "definition"
    );
    for extension in ["dwg", "dxf"] {
        let bytes = crate::io::save_to_bytes(doc, extension, doc.version).unwrap();
        let loaded = crate::io::load_bytes(&format!("gate.{extension}"), bytes).unwrap();
        assert!(value(&loaded, first).contains("Shut"), "{extension}");
        assert!(value(&loaded, second).contains(&open), "{extension}");
        assert_eq!(
            (hidden(&loaded, first), hidden(&loaded, second)),
            (1, 0),
            "{extension}"
        );
    }
    set(&mut app, first, "Shut").unwrap();
    assert_eq!(depth(&app), before + 1, "shown already, no undo step");
    set(&mut app, first, &open).unwrap();
    let doc = &app.tabs[0].scene.session.document;
    assert!(value(doc, first).contains(&open));
    assert_eq!(hidden(doc, first), 0);

    app.undo_steps(2);
    let doc = &app.tabs[0].scene.session.document;
    assert!(value(doc, first).contains(&open), "undo");
    assert_eq!(hidden(doc, first), 0, "undo");
}

/// A plugin sets the standard drawing properties and replaces the custom
/// list (removing and renaming) in one undo step, as DWGPROPS OK does.
#[test]
fn plugin_sets_drawing_properties_in_one_undo_step() {
    use ocs_plugin_api::host::TableOperation as Op;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let pairs = |p: &[(&str, &str)]| -> Vec<(String, String)> {
        p.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned())).collect()
    };
    let set = |title: Option<&str>, hyperlink: Option<&str>, custom: Option<&[(&str, &str)]>| {
        Op::DrawingPropertiesSet {
            title: title.map(str::to_owned),
            subject: None,
            author: None,
            keywords: None,
            comments: None,
            revision_number: None,
            hyperlink_base: hyperlink.map(str::to_owned),
            custom: custom.map(pairs),
        }
    };
    let document = &mut app.tabs[0].scene.session.document;
    document.summary_info.author = "A".into();
    document.summary_info.custom_properties = pairs(&[("Cost", "1"), ("Address", "x")]);
    document.header.hyperlink_base = "http://h/".into();
    let before = document.summary_info.clone();
    app.finish_pending_history(0);
    let undo_before = app.tabs[0].history.undo_stack.len();
    let info = |app: &OpenCADStudio| app.tabs[0].scene.session.document.summary_info.clone();

    let mut host = HostSession::new(&mut app, 0);
    assert!(
        host.table_operation(set(None, None, Some(&[("A", "1"), ("a ", "2")]))).is_err(),
        "the same name twice"
    );
    // The hyperlink base only in the header reads as it is shown: no change.
    host.table_operation(set(None, Some("http://h/"), None)).unwrap();
    drop(host);
    app.finish_pending_history(0);
    assert_eq!(info(&app), before);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before, "nothing recorded");

    let mut host = HostSession::new(&mut app, 0);
    host.table_operation(set(Some("Plan"), Some("http://new/"), Some(&[(" Price ", "1")])))
        .unwrap();
    drop(host);
    app.finish_pending_history(0);
    let after = info(&app);
    assert_eq!((after.title.as_str(), after.author.as_str()), ("Plan", "A"), "unlisted values stay");
    assert_eq!(after.custom_properties, pairs(&[("Price", "1")]), "renamed, one removed");
    assert_eq!(after.hyperlink_base, "http://new/");
    assert_eq!(app.tabs[0].scene.session.document.header.hyperlink_base, "http://new/");
    assert!(app.tabs[0].dirty);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 1, "one undo step");

    app.undo_steps(1);
    assert_eq!(info(&app), before, "undo puts the old properties back");
    assert_eq!(app.tabs[0].scene.session.document.header.hyperlink_base, "http://h/");
}

/// A plugin puts the paper-space layout tabs in a new order in one undo
/// step, and a list that is not exactly the paper-space layouts is refused.
#[test]
fn plugin_sets_the_layout_tab_order_in_one_undo_step() {
    use ocs_plugin_api::host::TableOperation as Op;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let tabs = |app: &OpenCADStudio| app.tabs[0].scene.cached_layout_names().to_vec();
    let mut host = HostSession::new(&mut app, 0);
    for name in ["Sheet A", "Sheet B"] {
        host.layout_operation(Op::LayoutCreate {
            name: name.to_owned(),
        })
        .unwrap();
    }
    drop(host);
    let before = tabs(&app);
    let paper: Vec<String> = before.iter().skip(1).cloned().collect();
    assert!(paper.len() >= 3, "{before:?}");
    let mut wanted = paper.clone();
    wanted.reverse();

    let order = |names: &[&str]| Op::LayoutSetTabOrder {
        names: names.iter().map(|n| (*n).to_owned()).collect(),
    };
    let mut host = HostSession::new(&mut app, 0);
    let first = paper[0].as_str();
    assert!(
        host.table_operation(order(&[first])).is_err(),
        "a layout left out"
    );
    assert!(
        host.table_operation(order(&[first, first])).is_err(),
        "a layout listed twice"
    );
    let mut with_model: Vec<&str> = paper.iter().map(String::as_str).collect();
    with_model.push("Model");
    assert!(
        host.table_operation(order(&with_model)).is_err(),
        "Model listed"
    );
    drop(host);
    assert_eq!(tabs(&app), before, "a refused order changes nothing");

    app.finish_pending_history(0);
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let lower: Vec<String> = wanted.iter().map(|n| n.to_lowercase()).collect();
    let lower: Vec<&str> = lower.iter().map(String::as_str).collect();
    host.table_operation(order(&lower)).unwrap();
    drop(host);
    app.finish_pending_history(0);
    let after = tabs(&app);
    assert_eq!(after[0], "Model");
    assert_eq!(after[1..], wanted[..], "the tab bar shows the new order");
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 1,
        "one undo step"
    );
    app.undo_steps(1);
    assert_eq!(tabs(&app), before, "one undo restores the old order");
}

#[test]
fn selection_query_is_live_and_replacement_is_validated() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let a = host.add_entity(EntityType::Point(Point::new()));
    let b = host.add_entity(EntityType::Point(Point::new()));
    assert!(host.selection().is_empty());
    host.set_selection(&[b, a]).unwrap();
    assert_eq!(host.selection(), vec![b, a]);
    assert!(host.set_selection(&[Handle::new(99999)]).is_err());
    assert!(host.set_selection(&[a, a]).is_err());
    assert_eq!(host.selection(), vec![b, a]);
    host.set_selection(&[]).unwrap();
    assert!(host.selection().is_empty());
}

#[test]
fn properties_follow_a_selection_made_by_a_plugin() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let circle = HostSession::new(&mut app, 0)
        .add_entity(EntityType::Circle(document::entities::Circle::new()));
    app.refresh_properties();
    let none = app.tabs[0].properties.title.clone();
    HostSession::new(&mut app, 0).set_selection(&[circle]).unwrap();
    assert_ne!(app.tabs[0].properties.title, none);
    HostSession::new(&mut app, 0).set_selection(&[]).unwrap();
    assert_eq!(app.tabs[0].properties.title, none);
}

#[test]
fn nested_insert_attribute_crud_uses_parent_storage_and_undo() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let (insert_handle, attribute_handle);
    {
        let mut host = HostSession::new(&mut app, 0);
        let next = host.document().next_handle();
        let record_handle = Handle::new(next);
        let block_handle = Handle::new(next + 1);
        let block_end_handle = Handle::new(next + 2);
        let mut record = document::tables::BlockRecord::new("TAGBLOCK");
        record.handle = record_handle;
        record.block_entity_handle = block_handle;
        record.block_end_handle = block_end_handle;
        host.document_mut().block_records.add(record).unwrap();
        let mut block = document::entities::Block::new("TAGBLOCK", document::types::Vector3::ZERO);
        block.common.handle = block_handle;
        block.common.owner_handle = record_handle;
        host.document_mut()
            .add_entity(EntityType::Block(Box::new(block)))
            .unwrap();
        let mut end = document::entities::BlockEnd::new();
        end.common.handle = block_end_handle;
        end.common.owner_handle = record_handle;
        host.document_mut()
            .add_entity(EntityType::BlockEnd(end))
            .unwrap();
        let mut definition = document::entities::AttributeDefinition::new(
            "PART_NO".into(),
            "Part number".into(),
            "PN-001".into(),
        );
        definition.common.owner_handle = record_handle;
        let definition_handle = host
            .document_mut()
            .add_entity(EntityType::AttributeDefinition(Box::new(definition)))
            .unwrap();
        insert_handle = host
            .document_mut()
            .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
                "TAGBLOCK",
                document::types::Vector3::new(10.0, 0.0, 0.0),
            ))))
            .unwrap();

        let mut attribute =
            document::entities::AttributeEntity::new("PART_NO".into(), "PN-101".into());
        attribute.common.owner_handle = insert_handle;
        attribute.attdef_handle = definition_handle;
        attribute.insertion_point = document::types::Vector3::new(10.0, 2.0, 0.0);
        host.push_undo("Create attribute");
        attribute_handle = host.add_entity(EntityType::AttributeEntity(Box::new(attribute)));
        assert!(!attribute_handle.is_null());
        assert!(
            host.document().get_entity(attribute_handle).is_none(),
            "nested attributes must not become orphan flat entities"
        );
        assert!(matches!(host.host_model_entity(attribute_handle),
                Some(EntityType::AttributeEntity(value)) if value.value == "PN-101"));
        let view = ocs_plugin_api::shm::DocumentViewDataV4::from(host.document());
        assert!(
            view.entities
                .iter()
                .any(|entity| entity.handle == attribute_handle.value())
        );

        let mut changed = host.host_model_entity(attribute_handle).unwrap();
        let EntityType::AttributeEntity(value) = &mut changed else {
            unreachable!()
        };
        value.value = "PN-102".into();
        value.insertion_point.x = 12.0;
        host.update_entities_transaction("Edit attribute", vec![changed])
            .unwrap();
        assert!(matches!(host.host_model_entity(attribute_handle),
                Some(EntityType::AttributeEntity(value))
                    if value.value == "PN-102" && value.insertion_point.x == 12.0));

        host.push_undo("Delete attribute");
        assert!(host.remove_entity(attribute_handle));
        assert!(host.host_model_entity(attribute_handle).is_none());
    }
    app.finish_pending_history(0);
    assert_eq!(app.tabs[0].history.undo_stack.len(), 3);
    app.undo_steps(1);
    assert!(
        matches!(app.tabs[0].scene.session.document.get_entity(insert_handle),
            Some(EntityType::Insert(insert)) if insert.attributes.len() == 1
                && insert.attributes[0].value == "PN-102")
    );
    app.undo_steps(1);
    assert!(
        matches!(app.tabs[0].scene.session.document.get_entity(insert_handle),
            Some(EntityType::Insert(insert)) if insert.attributes[0].value == "PN-101")
    );
    app.undo_steps(1);
    assert!(
        matches!(app.tabs[0].scene.session.document.get_entity(insert_handle),
            Some(EntityType::Insert(insert)) if insert.attributes.is_empty())
    );
    app.redo_steps(3);
    assert!(
        matches!(app.tabs[0].scene.session.document.get_entity(insert_handle),
            Some(EntityType::Insert(insert)) if insert.attributes.is_empty())
    );
}

#[test]
fn scripted_selection_does_not_expand_linked_leader_annotation() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let annotation = host.add_entity(EntityType::Text(Box::default()));
    let leader = document::entities::Leader {
        annotation_handle: annotation,
        ..Default::default()
    };
    let leader_handle = host.add_entity(EntityType::Leader(Box::new(leader)));
    host.set_selection(&[leader_handle]).unwrap();
    assert_eq!(host.selection(), vec![leader_handle]);
}

#[test]
fn entity_transaction_validates_before_mutation_and_undoes_as_one_step() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let (first, second);
    {
        let mut host = HostSession::new(&mut app, 0);
        first = host.add_entity(EntityType::Point(Point::at(document::types::Vector3::new(
            1.0, 0.0, 0.0,
        ))));
        second = host.add_entity(EntityType::Point(Point::at(document::types::Vector3::new(
            2.0, 0.0, 0.0,
        ))));
        let mut a = host.document().get_entity(first).unwrap().clone();
        let mut b = host.document().get_entity(second).unwrap().clone();
        if let EntityType::Point(p) = &mut a {
            p.location.x = 10.0;
        }
        if let EntityType::Point(p) = &mut b {
            p.location.x = 20.0;
        }
        let mut invalid = b.clone();
        invalid.common_mut().owner_handle = Handle::new(99999);
        assert!(
            host.update_entities_transaction("Move points", vec![a.clone(), invalid])
                .is_err()
        );
        let mut invalid_geometry = b.clone();
        if let EntityType::Point(p) = &mut invalid_geometry {
            p.location.x = f64::NAN;
        }
        assert!(
            host.update_entities_transaction("Move points", vec![a.clone(), invalid_geometry])
                .unwrap_err()
                .contains("Point.location")
        );
        assert_eq!(host.app.tabs[0].history.undo_stack.len(), 0);
        assert!(
            matches!(host.document().get_entity(first), Some(EntityType::Point(p)) if p.location.x == 1.0)
        );
        host.update_entities_transaction("Move points", vec![a, b])
            .unwrap();
        assert!(
            matches!(host.document().get_entity(first), Some(EntityType::Point(p)) if p.location.x == 10.0)
        );
    }
    app.finish_pending_history(0);
    assert_eq!(app.tabs[0].history.undo_stack.len(), 1);
    app.undo_steps(1);
    assert!(
        matches!(app.tabs[0].scene.session.document.get_entity(first), Some(EntityType::Point(p)) if p.location.x == 1.0)
    );
    assert!(
        matches!(app.tabs[0].scene.session.document.get_entity(second), Some(EntityType::Point(p)) if p.location.x == 2.0)
    );
    app.redo_steps(1);
    assert!(
        matches!(app.tabs[0].scene.session.document.get_entity(first), Some(EntityType::Point(p)) if p.location.x == 10.0)
    );
    assert!(
        matches!(app.tabs[0].scene.session.document.get_entity(second), Some(EntityType::Point(p)) if p.location.x == 20.0)
    );
}

mod interactive_commands;
mod op_commands;
mod op_create;
mod op_reads;
mod op_rollback;
mod op_update;
mod parametric_classes;
mod python_audits;
mod python_lifecycle;
mod undo_groups;
mod center_objects;
mod xrecord;
mod host_tables;

mod staged_entity_lifecycle;

/// Whether a digest matches the expected one, field by field (separated by
/// spaces). An expected field `name*` matches any field that starts with
/// `name`: a value the reader measures with the fonts the machine has.
fn digest_matches(actual: &str, expected: &str) -> bool {
    let (actual, expected): (Vec<&str>, Vec<&str>) =
        (actual.split(' ').collect(), expected.split(' ').collect());
    actual.len() == expected.len()
        && actual.iter().zip(&expected).all(|(actual, expected)| {
            actual == expected
                || expected
                    .strip_suffix('*')
                    .is_some_and(|name| actual.starts_with(name))
        })
}

/// One scripted lifecycle shared by the mesh kinds: create, edit,
/// reject, save/reopen both formats, re-edit, delete, undo/redo.
struct MeshCase {
    create: &'static str,
    edit: &'static str,
    rejects: &'static [(&'static str, &'static str)],
    is_kind: fn(&EntityType) -> bool,
    digest: fn(&EntityType) -> String,
    reedit: fn(&mut EntityType),
    expect_created: &'static str,
    expect_edited: &'static str,
    expect_reedited: &'static str,
    /// Digest a DXF reopen yields when the engine loses a field (empty:
    /// same as DWG). A canary that fails once the engine round-trips it.
    /// A field written `name*` matches any value (see [`digest_matches`]).
    expect_edited_dxf: &'static str,
    expect_reedited_dxf: &'static str,
    /// Same idea for DWG (empty: same as the in-session digest).
    expect_edited_dwg: &'static str,
    expect_reedited_dwg: &'static str,
}

fn run_mesh_lifecycle(case: &MeshCase) {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    let runner_path = std::env::var_os("OCS_PLUGIN_RUNNER_EXE")
        .expect("set OCS_PLUGIN_RUNNER_EXE to the built OpenCADStudio executable");
    assert!(std::path::Path::new(&runner_path).is_file());
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let process = ocs_plugin_api::process::PluginProcess::spawn(
        std::path::Path::new(&plugin_path),
        &mut host,
        crate::plugin::v4_support::notification_handler(),
        None,
        &crate::plugin::external::plugin_kind_check,
        &crate::plugin::external::plugin_field_catalog,
    )
    .unwrap();
    let dispatch = |host: &mut HostSession<'_>, command: &str| {
        assert!(
            process
                .dispatch(host, command, &mut |_| {})
                .expect("Python dispatch")
        );
    };
    let last_output =
        |host: &HostSession<'_>| host.app.command_line.history.last().unwrap().text.clone();
    let run_script = |host: &mut HostSession<'_>, tag: &str, body: &str| {
        // A file of this test's own: several of them run in one process.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("ocs_mesh_{tag}_{}_{n}.py", std::process::id()));
        std::fs::write(&path, format!("def P(x, y, z): return {{'x': x, 'y': y, 'z': z}}\ndoc = ocs.active_document\n{body}")).unwrap();
        dispatch(host, &format!("PY_RUN {}", path.display()));
        let _ = std::fs::remove_file(&path);
    };

    // Substituted into Python string literals: on Windows a backslash path such as
    // `C:\Users\...` is read as escape sequences (`\U` is a unicode escape), and Windows
    // accepts forward slashes, so hand the script a forward-slash path.
    let tmp = std::env::temp_dir().to_string_lossy().replace('\\', "/");
    let mut create_script = case.create.replace("TMPDIR", &tmp);
    // Insert is update-only: the host makes a block and one insert, and the
    // "create" script only has to exist.
    let make_polyline = create_script.contains("MAKEPOLYLINE");
    if make_polyline {
        // The legacy Polyline is update-only: the host makes one to edit.
        let points = [(0.0, 0.0, 0.0), (10.0, 0.0, 2.0), (10.0, 5.0, 4.0)]
            .map(|(x, y, z)| document::types::Vector3::new(x, y, z));
        host.add_entity(EntityType::Polyline(
            document::entities::Polyline::from_points(points.to_vec()),
        ));
    }
    let make_ole = create_script.contains("MAKEOLE");
    if make_ole {
        // An Ole2Frame is update-only: the host embeds a real picture.
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(4, 3, image::Rgba([10, 120, 200, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let picture = crate::io::ole_embed::EmbeddedImage {
            bytes: png.into_inner(),
            pixel_width: 4,
            pixel_height: 3,
            name: "audit.png".into(),
            source: None,
        };
        crate::io::ole_embed::add_embedded_image(
            host.document_mut(),
            &picture,
            document::types::Vector3::new(10.0, 10.0, 0.0),
            20.0,
        )
        .unwrap();
    }
    let update_only = create_script.contains("MAKEINSERT") || make_polyline || make_ole;
    if update_only || create_script.contains("MAKEBLOCK") {
        let next = host.document().next_handle();
        let (record_handle, block_handle, end_handle) = (
            Handle::new(next),
            Handle::new(next + 1),
            Handle::new(next + 2),
        );
        let mut record = document::tables::BlockRecord::new("AUDITBLK");
        record.handle = record_handle;
        record.block_entity_handle = block_handle;
        record.block_end_handle = end_handle;
        host.document_mut().block_records.add(record).unwrap();
        let mut block = document::entities::Block::new("AUDITBLK", document::types::Vector3::ZERO);
        block.common.handle = block_handle;
        block.common.owner_handle = record_handle;
        host.document_mut()
            .add_entity(EntityType::Block(Box::new(block)))
            .unwrap();
        let mut end = document::entities::BlockEnd::new();
        end.common.handle = end_handle;
        end.common.owner_handle = record_handle;
        host.document_mut()
            .add_entity(EntityType::BlockEnd(end))
            .unwrap();
        if update_only {
            let insert = document::entities::Insert::new(
                "AUDITBLK",
                document::types::Vector3::new(1.0, 2.0, 0.0),
            );
            host.add_entity(EntityType::Insert(Box::new(insert)));
        }
        create_script = create_script.replace("BLOCKRECORD", &record_handle.value().to_string());
    }
    let paper = host
        .document()
        .block_records
        .iter()
        .find(|r| r.is_paper_space())
        .map(|r| r.handle.value());
    let layer0 = host
        .document()
        .layers
        .iter()
        .find(|l| l.name == "0")
        .map(|l| l.handle.value());
    if create_script.contains("VIEWPORTHANDLE") || create_script.contains("SCALEHANDLE") {
        // A view border ties to an existing viewport and scale.
        let owner = host
            .document()
            .block_records
            .iter()
            .find(|r| r.is_paper_space())
            .map(|r| r.handle)
            .unwrap();
        let mut viewport = document::entities::Viewport::new();
        viewport.common.owner_handle = owner;
        let viewport_handle = host.add_entity(EntityType::Viewport(Box::new(viewport)));
        let scale_handle = host.document_mut().allocate_handle();
        let mut scale = document::objects::Scale::new("1:1", 1.0, 1.0);
        scale.handle = scale_handle;
        host.document_mut()
            .objects
            .insert(scale_handle, document::objects::ObjectType::Scale(scale));
        create_script = create_script
            .replace("VIEWPORTHANDLE", &viewport_handle.value().to_string())
            .replace("SCALEHANDLE", &scale_handle.value().to_string());
    }
    create_script = create_script
        .replace("PAPERSPACE", &paper.unwrap_or_default().to_string())
        .replace("LAYER0", &layer0.unwrap_or_default().to_string());
    if create_script.contains("DEFHANDLE") {
        // Scripts reference an underlay definition that the drawing owns.
        let handle = host.document_mut().allocate_handle();
        let mut definition = document::objects::UnderlayDefinition::pdf("plan.pdf", "1");
        definition.handle = handle;
        host.document_mut().objects.insert(
            handle,
            document::objects::ObjectType::UnderlayDefinition(definition),
        );
        create_script = create_script.replace("DEFHANDLE", &handle.value().to_string());
    }
    run_script(&mut host, "create", &create_script);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let task = host.app.take_plugin_embed_picture_tasks();
        let _ = host.app.drive_headless_task(task);
    }
    let handle = host
        .document()
        .entities()
        .find(|entity| (case.is_kind)(entity))
        .map(|entity| entity.common().handle)
        .unwrap_or_else(|| panic!("Python did not create the mesh: {}", last_output(&host)));
    let created = host.document().get_entity(handle).unwrap().clone();
    assert_eq!((case.digest)(&created), case.expect_created);
    // A paper-space viewport draws only on its layout tab, so the canvas
    // oracle first activates the layout that owns it.
    if matches!(created, EntityType::Viewport(_)) {
        let owner = created.common().owner_handle;
        let layout = host
            .document()
            .objects
            .values()
            .find_map(|object| match object {
                document::objects::ObjectType::Layout(l) if l.block_record == owner => {
                    Some(l.name.clone())
                }
                _ => None,
            })
            .expect("the viewport's owner is a layout block");
        host.app.tabs[0].scene.set_current_layout(layout);
    }
    let has_wires = true;
    assert!(
        !host.app.tabs[0].scene.wire_models_for(&[handle]).is_empty(),
        "no canvas geometry"
    );

    run_script(
        &mut host,
        "edit",
        &case
            .edit
            .replace("HANDLE", &handle.value().to_string())
            .replace("TMPDIR", &tmp)
            .replace("LAYER0", &layer0.unwrap_or_default().to_string()),
    );
    let expected = host.document().get_entity(handle).unwrap().clone();
    let digest = (case.digest)(&expected);
    assert!(
        digest_matches(&digest, case.expect_edited),
        "edit failed: {digest} != {}: {}",
        case.expect_edited,
        last_output(&host)
    );
    assert_eq!(expected.common(), created.common());
    assert_eq!(host.selection(), vec![handle]);
    if has_wires {
        assert!(!host.app.tabs[0].scene.wire_models_for(&[handle]).is_empty());
    }

    for (patch, message) in case.rejects {
        dispatch(
            &mut host,
            &format!(
                "PY_EVAL ocs.update_many('Reject mesh', [{{'handle':{}, {patch}}}])",
                handle.value()
            ),
        );
        assert_eq!(
            host.document().get_entity(handle),
            Some(&expected),
            "{patch}"
        );
        assert!(
            last_output(&host).contains(message),
            "{patch}: {}",
            last_output(&host)
        );
    }
    let (first_patch, _) = case.rejects[0];
    dispatch(
        &mut host,
        &format!(
            "PY_EVAL ocs.update_many('Atomic', [{{'handle':{h}, 'layer':'Other'}}, {{'handle':{h}, {first_patch}}}])",
            h = handle.value()
        ),
    );
    assert_eq!(host.document().get_entity(handle), Some(&expected));

    let dwg = crate::io::load_bytes(
        "mesh.dwg",
        document::DwgWriter::write_to_vec(host.document()).unwrap(),
    )
    .unwrap();
    let dxf = crate::io::load_bytes(
        "mesh.dxf",
        document::DxfWriter::new(host.document())
            .write_to_vec()
            .unwrap(),
    )
    .unwrap();
    let mut gaps = Vec::new();
    for (format, document) in [("DWG", &dwg), ("DXF", &dxf)] {
        let expected_digest = if format == "DXF" && !case.expect_edited_dxf.is_empty() {
            case.expect_edited_dxf
        } else if format == "DWG" && !case.expect_edited_dwg.is_empty() {
            case.expect_edited_dwg
        } else {
            case.expect_edited
        };
        match document.get_entity(handle) {
            Some(entity) if digest_matches(&(case.digest)(entity), expected_digest) => {}
            Some(entity) => gaps.push(format!("{format}: {}", (case.digest)(entity))),
            None => gaps.push(format!("{format}: entity missing")),
        }
    }
    assert!(
        gaps.is_empty(),
        "persistence gaps (expected {} / DXF {:?}): {gaps:#?}",
        case.expect_edited,
        case.expect_edited_dxf
    );
    for (name, mut document) in [("mesh-reedit.dwg", dwg), ("mesh-reedit.dxf", dxf)] {
        let before = document.get_entity(handle).unwrap().clone();
        let mut after = before.clone();
        (case.reedit)(&mut after);
        ocs_plugin_api::entity_coverage::validate_entity_mutation(&before, &after).unwrap();
        ocs_plugin_api::entity_coverage::validate_canvas_entity_references(&document, &after)
            .unwrap();
        *document.get_entity_mut(handle).unwrap() = after;
        let bytes = if name.ends_with("dwg") {
            document::DwgWriter::write_to_vec(&document).unwrap()
        } else {
            document::DxfWriter::new(&document).write_to_vec().unwrap()
        };
        let reopened = crate::io::load_bytes(name, bytes).unwrap();
        let expected_digest = if name.ends_with("dxf") && !case.expect_reedited_dxf.is_empty() {
            case.expect_reedited_dxf
        } else if name.ends_with("dwg") && !case.expect_reedited_dwg.is_empty() {
            case.expect_reedited_dwg
        } else {
            case.expect_reedited
        };
        let digest = (case.digest)(reopened.get_entity(handle).unwrap());
        assert!(
            digest_matches(&digest, expected_digest),
            "{name}: {digest} != {expected_digest}"
        );
    }

    dispatch(
        &mut host,
        &format!(
            "PY_EVAL ocs.active_document.delete_entity({})",
            handle.value()
        ),
    );
    assert!(host.document().get_entity(handle).is_none());
    for (name, bytes) in [
        (
            "mesh-deleted.dwg",
            document::DwgWriter::write_to_vec(host.document()).unwrap(),
        ),
        (
            "mesh-deleted.dxf",
            document::DxfWriter::new(host.document())
                .write_to_vec()
                .unwrap(),
        ),
    ] {
        assert!(
            crate::io::load_bytes(name, bytes)
                .unwrap()
                .get_entity(handle)
                .is_none()
        );
    }
    drop(process);
    drop(host);
    app.finish_pending_history(0);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        if update_only { 2 } else { 3 }
    );
    app.undo_steps(1);
    assert_eq!(
        app.tabs[0].scene.session.document.get_entity(handle),
        Some(&expected)
    );
    app.undo_steps(1);
    assert_eq!(
        app.tabs[0].scene.session.document.get_entity(handle),
        Some(&created)
    );
    if !update_only {
        app.undo_steps(1);
        assert!(app.tabs[0].scene.session.document.get_entity(handle).is_none());
    }
    app.redo_steps(if update_only { 2 } else { 3 });
    assert!(app.tabs[0].scene.session.document.get_entity(handle).is_none());
}

mod audit_entity_lifecycle;

#[cfg(not(target_arch = "wasm32"))]
mod embed_picture;

mod kernel_boolean_audits;
mod solids_far_from_origin;

mod table_style_block_audits;

#[test]
fn unmapped_canvas_kind_layer_change_undoes() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let handle;
    {
        let mut host = HostSession::new(&mut app, 0);
        handle = host.add_entity(EntityType::MLine(Box::default()));
        let original = host.document().get_entity(handle).unwrap();
        let changed =
            ocs_plugin_api::entity_coverage::patch_canvas_layer(original, "HATCHES").unwrap();
        host.update_entities_transaction("Move hatch layer", vec![changed])
            .unwrap();
        assert_eq!(
            host.document().get_entity(handle).unwrap().common().layer,
            "HATCHES"
        );
    }
    app.finish_pending_history(0);
    assert_eq!(app.tabs[0].history.undo_stack.len(), 1);
    app.undo_steps(1);
    assert_eq!(
        app.tabs[0]
            .scene
            .session.document
            .get_entity(handle)
            .unwrap()
            .common()
            .layer,
        "0"
    );
}

#[test]
fn insert_transform_transaction_undoes_without_changing_block_identity() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let handle;
    {
        let mut host = HostSession::new(&mut app, 0);
        let insert =
            document::entities::Insert::new("DOOR", document::types::Vector3::new(1.0, 2.0, 0.0));
        handle = host.add_entity(EntityType::Insert(Box::new(insert)));
        let mut changed = host.document().get_entity(handle).unwrap().clone();
        if let EntityType::Insert(insert) = &mut changed {
            insert.insert_point.x = 4.0;
            insert.set_x_scale(2.0);
        }
        host.update_entities_transaction("Move block", vec![changed])
            .unwrap();
        assert!(
            matches!(host.document().get_entity(handle), Some(EntityType::Insert(insert))
                if insert.insert_point.x == 4.0 && insert.x_scale() == 2.0 && insert.block_name == "DOOR")
        );
    }
    app.finish_pending_history(0);
    assert_eq!(app.tabs[0].history.undo_stack.len(), 1);
    app.undo_steps(1);
    assert!(
        matches!(app.tabs[0].scene.session.document.get_entity(handle), Some(EntityType::Insert(insert))
            if insert.insert_point.x == 1.0 && insert.x_scale() == 1.0 && insert.block_name == "DOOR")
    );
}

#[test]
fn a_plugin_reads_the_current_model_viewport() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    assert_eq!(
        HostSession::new(&mut app, 0).system_variable("CVPORT"),
        Some(HostSettingValue::Number(2.0))
    );
    let _ = app.run_command_line("-VPORTS 2V");
    let _ = app.run_command_line("CVPORT 3");
    assert_eq!(
        HostSession::new(&mut app, 0).system_variable("cvport"),
        Some(HostSettingValue::Number(3.0))
    );
}

#[test]
fn system_variables_change_without_command_reentry() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    assert_eq!(
        host.system_variable("clayer"),
        Some(HostSettingValue::Text("0".into()))
    );
    assert_eq!(
        host.system_variable("SNAPANG"),
        Some(HostSettingValue::Number(0.0))
    );
    assert!(
        host.set_system_variable("CLAYER", HostSettingValue::Text("Missing".into()))
            .is_err()
    );
    assert_eq!(
        host.system_variable("CLAYER"),
        Some(HostSettingValue::Text("0".into()))
    );

    let mut point = Point::new();
    point.common.layer = "Annotations".into();
    host.add_entity(EntityType::Point(point));
    assert_eq!(
        host.set_system_variable("clayer", HostSettingValue::Text("Annotations".into())),
        Ok(HostSettingValue::Text("Annotations".into()))
    );
    assert_eq!(
        host.system_variable("CLAYER"),
        Some(HostSettingValue::Text("Annotations".into()))
    );
    assert_eq!(host.app.tabs[0].active_layer, "Annotations");
    assert_eq!(host.app.tabs[0].layers.current_layer, "Annotations");
    assert_eq!(host.app.ribbon.active_layer, "Annotations");
    assert!(host.app.tabs[0].dirty);

    assert_eq!(
        host.set_system_variable("snapang", HostSettingValue::Number(450.0)),
        Ok(HostSettingValue::Number(90.0))
    );
    assert_eq!(
        host.system_variable("SNAPANG"),
        Some(HostSettingValue::Number(90.0))
    );
    assert!(
        host.set_system_variable("SNAPANG", HostSettingValue::Number(f64::INFINITY))
            .is_err()
    );
    assert!(
        host.set_system_variable("SNAPANG", HostSettingValue::Number(f64::MAX))
            .is_err()
    );
    assert_eq!(
        host.system_variable("SNAPANG"),
        Some(HostSettingValue::Number(90.0))
    );
}

/// #6470: a reactor sets variables while the user's command runs. The command
/// goes on, nothing is written to the command line, and U has no step for it.
#[test]
fn a_variable_set_while_a_command_runs_leaves_the_command_alone() {
    use HostSettingValue::{Number, Text};
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let _ = app.dispatch_command("CIRCLE");
    let lines = app.command_line.history.len();
    let last = app.tabs[0].last_cmd.clone();
    let mut host = HostSession::new(&mut app, 0);
    for (name, value) in [
        ("CECOLOR", Text("3".into())),
        ("CELTYPE", Text("Continuous".into())),
        ("CELWEIGHT", Number(25.0)),
        ("CETRANSPARENCY", Number(40.0)),
        ("LTSCALE", Number(2.5)),
        ("FILLETRAD", Number(4.0)),
    ] {
        assert!(host.set_system_variable(name, value).is_ok(), "{name}");
    }
    assert!(host.set_system_variable("NOSUCHVAR", Number(1.0)).is_err());
    assert!(host.set_system_variable("CELTYPE", Text("NoSuchLinetype".into())).is_err());
    assert!(host.set_system_variable("SCRIPTCOMMANDS", Number(0.0)).is_err());
    let tab = &app.tabs[0];
    let header = &tab.scene.session.document.header;
    assert_eq!(tab.active_cmd.as_ref().map(|c| c.name()), Some("CIRCLE"));
    assert_eq!(header.current_entity_color, document::types::Color::Index(3));
    assert_eq!(header.current_linetype_name, "Continuous");
    assert_eq!(header.current_line_weight, 25);
    assert_eq!(header.linetype_scale, 2.5);
    assert!(tab.history.undo_stack.is_empty() && tab.history.pending.is_none());
    assert_eq!(tab.last_cmd, last);
    let written: Vec<_> = app.command_line.history[lines..].iter().map(|e| e.text.clone()).collect();
    // Only the refusals are told.
    assert!(!written.iter().any(|line| line.contains("CELWEIGHT") || line.contains("LTSCALE")), "{written:?}");
}

/// A plugin that writes the location hides its marker, in the same undo step
/// as the rest of its work.
#[test]
fn a_plugin_hides_the_geographic_marker_in_one_undo_step() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let shown = |app: &mut OpenCADStudio| HostSession::new(app, 0).read_system_variable("geomarkervisibility");
    assert_eq!(shown(&mut app), Some(HostSettingValue::Number(1.0)));
    let mut host = HostSession::new(&mut app, 0);
    assert_eq!(
        host.set_system_variable("GEOMARKERVISIBILITY", HostSettingValue::Number(0.0)),
        Ok(HostSettingValue::Number(0.0))
    );
    assert!(host
        .set_system_variable("GEOMARKERVISIBILITY", HostSettingValue::Number(2.0))
        .is_err());
    assert_eq!(shown(&mut app), Some(HostSettingValue::Number(0.0)));
    assert_eq!(app.tabs[0].history.undo_stack.len(), 1);
    app.undo_steps(1);
    assert_eq!(shown(&mut app), Some(HostSettingValue::Number(1.0)));
}

#[test]
fn view_system_variables_follow_the_view() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let mut camera = app.tabs[0].scene.view_state.camera.borrow_mut();
        camera.target = glam::DVec3::new(10.0, 20.0, 0.0);
    }
    let height = 2.0 * f64::from(app.tabs[0].scene.view_state.camera.borrow().ortho_size());
    let host = HostSession::new(&mut app, 0);
    assert_eq!(host.system_variable("VIEWSIZE"), Some(HostSettingValue::Number(height)));
    assert_eq!(
        host.system_variable("viewctr"),
        Some(HostSettingValue::Text("10,20,0".into()))
    );
    let direction = |host: &HostSession| -> Vec<f64> {
        let Some(HostSettingValue::Text(direction)) = host.system_variable("VIEWDIR") else {
            panic!("no view direction");
        };
        direction.split(',').map(|value| value.parse().unwrap()).collect()
    };
    let from_above = direction(&host);
    assert!(from_above[0].hypot(from_above[1]) < 1e-3 * from_above[2], "{from_above:?}");
    let perspective = matches!(host.app.tabs[0].scene.view_state.camera.borrow().projection, crate::scene::Projection::Perspective);
    assert_eq!(host.system_variable("PERSPECTIVE"), Some(HostSettingValue::Number(f64::from(u8::from(perspective)))));
    host.app.tabs[0].scene.view_state.camera.borrow_mut().snap_to_direction(glam::Vec3::X, glam::Mat4::IDENTITY);
    let from_the_east = direction(&host);
    assert!(from_the_east[1].hypot(from_the_east[2]) < 1e-3 * from_the_east[0], "{from_the_east:?}");
    // Not drawn yet: no size to give.
    assert_eq!(host.system_variable("SCREENSIZE"), None);
    app.tabs[0].scene.selection.borrow_mut().view.vp_size = (1000.0, 500.0);
    let host = HostSession::new(&mut app, 0);
    assert_eq!(
        host.system_variable("SCREENSIZE"),
        Some(HostSettingValue::Text("1000,500".into()))
    );
}

#[test]
fn xdata_record_round_trips_and_registers_appid() {
    let mut app = OpenCADStudio::new_for_test();
    let mut host = HostSession::new(&mut app, 0);
    let h = host.add_entity(EntityType::Point(Point::new()));

    let mut rec = ExtendedDataRecord::new("DEMO_SURVEY");
    rec.add_value(XDataValue::String("PNT-1".to_string()));
    rec.add_value(XDataValue::Integer32(42));
    assert!(host.write_record(h, rec));

    let got = host.read_record(h, "DEMO_SURVEY").expect("record missing");
    assert_eq!(got.values.len(), 2);
    // APPID registered so the XDATA survives a DWG/DXF round-trip.
    assert!(host.document().app_ids.contains("DEMO_SURVEY"));

    // A second write replaces rather than duplicates the record.
    let mut rec2 = ExtendedDataRecord::new("DEMO_SURVEY");
    rec2.add_value(XDataValue::String("PNT-2".to_string()));
    assert!(host.write_record(h, rec2));
    let got = host.read_record(h, "DEMO_SURVEY").unwrap();
    assert_eq!(got.values.len(), 1);

    // Removal reports whether anything was dropped.
    assert!(host.remove_record(h, "DEMO_SURVEY"));
    assert!(host.read_record(h, "DEMO_SURVEY").is_none());
    assert!(!host.remove_record(h, "DEMO_SURVEY"));
}

#[test]
fn rewriting_a_record_keeps_its_place() {
    let mut app = OpenCADStudio::new_for_test();
    let mut host = HostSession::new(&mut app, 0);
    let h = host.add_entity(EntityType::Point(Point::new()));
    for app_name in ["APP_A", "APP_B", "APP_A", "APP_C"] {
        let mut rec = ExtendedDataRecord::new(app_name);
        rec.add_value(XDataValue::String(app_name.to_lowercase()));
        assert!(host.write_record(h, rec));
    }
    let order: Vec<String> = host
        .document()
        .get_entity(h)
        .unwrap()
        .common()
        .extended_data
        .records()
        .iter()
        .map(|r| r.application_name.clone())
        .collect();
    assert_eq!(order, ["APP_A", "APP_B", "APP_C"]);
}

#[test]
fn plugin_state_round_trips_through_hostapi_trait() {
    use ocs_plugin_api::host::{self, HostApi};
    let mut app = OpenCADStudio::new_for_test();
    let mut session = HostSession::new(&mut app, 0);
    let host: &mut dyn HostApi = &mut session;

    // Absent before first use.
    assert!(host::plugin_state::<u32>(&*host, "opencad.demo").is_none());
    // Insert via ensure, then mutate.
    *host::ensure_plugin_state(host, "opencad.demo", || 7u32).unwrap() += 1;
    assert_eq!(
        *host::plugin_state::<u32>(&*host, "opencad.demo").unwrap(),
        8
    );
    *host::plugin_state_mut::<u32>(host, "opencad.demo").unwrap() = 100;
    assert_eq!(
        *host::plugin_state::<u32>(&*host, "opencad.demo").unwrap(),
        100
    );
}

#[test]
fn ensure_plugin_state_type_mismatch_does_not_panic() {
    use ocs_plugin_api::host::{self, HostApi};
    let mut app = OpenCADStudio::new_for_test();
    let mut session = HostSession::new(&mut app, 0);
    let host: &mut dyn HostApi = &mut session;
    let _ = host::ensure_plugin_state(host, "opencad.demo", || 7u32);
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = host::ensure_plugin_state::<String>(&mut *host, "opencad.demo", || "x".to_string());
    }));
    assert!(
        outcome.is_ok(),
        "type mismatch in ensure_plugin_state must degrade, not panic: {:?}",
        outcome.err()
    );
    assert!(
        host::ensure_plugin_state::<String>(host, "opencad.demo", || "x".to_string()).is_none()
    );
    assert_eq!(
        *host::ensure_plugin_state::<u32>(host, "opencad.demo", || 0).unwrap(),
        7
    );
}

mod host_entity_writes;
mod layout_viewports;
mod record_writes;

#[test]
fn host_document_reader_sees_entities() {
    use ocs_plugin_api::host::ReaderEntityKind;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    host.add_entity(document::EntityType::Point(document::entities::Point::at(
        document::types::Vector3::new(7.0, 8.0, 0.0),
    )));
    let reader = host.document_reader();
    assert_eq!(reader.entity_count(), 1);
    let mut kinds = Vec::new();
    reader.for_each_entity(&mut |e| kinds.push(e.kind));
    assert_eq!(kinds, vec![ReaderEntityKind::Point]);
}

#[test]
fn host_document_view_publish_and_read_shared() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let info = host.document_view().unwrap();
    let reader =
        ocs_plugin_api::shm::SharedDocumentReader::<ocs_plugin_api::shm::DocumentViewData>::open(
            std::path::Path::new(&info.path),
        )
        .unwrap();
    assert_eq!(reader.entity_count(), 0);

    host.add_entity(document::EntityType::Point(document::entities::Point::at(
        document::types::Vector3::new(1.0, 2.0, 0.0),
    )));

    assert_eq!(reader.entity_count(), 1);
}

/// Read an entity handle from the live document, write XDATA for that
/// handle, read it back, and remove it.
#[test]
fn document_reader_to_xdata_roundtrip() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let h = host.add_entity(EntityType::Point(Point::at(document::types::Vector3::new(
        7.0, 8.0, 0.0,
    ))));

    {
        let reader = host.document_reader();
        assert_eq!(reader.entity_count(), 1);
        let mut handles = Vec::new();
        reader.for_each_entity(&mut |e| handles.push(e.handle));
        assert_eq!(handles, vec![h]);
    }

    let mut rec = ExtendedDataRecord::new("ROUNDTRIP");
    rec.add_value(XDataValue::String("from-reader".to_string()));
    assert!(host.write_record(h, rec));

    let got = host.read_record(h, "ROUNDTRIP").expect("record missing");
    assert_eq!(got.values.len(), 1);
    assert!(matches!(got.values[0], XDataValue::String(ref s) if s == "from-reader"));

    assert!(host.remove_record(h, "ROUNDTRIP"));
    assert!(host.read_record(h, "ROUNDTRIP").is_none());
}

/// Publish a shared document view, read the entity handle from shared
/// memory, then write and read-back XDATA through the normal HostApi RPCs.
#[test]
fn shared_document_view_read_then_write_xdata_roundtrip() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let info = host.document_view().unwrap();
    let reader =
        ocs_plugin_api::shm::SharedDocumentReader::<ocs_plugin_api::shm::DocumentViewData>::open(
            std::path::Path::new(&info.path),
        )
        .unwrap();

    let h = host.add_entity(EntityType::Point(Point::at(document::types::Vector3::new(
        1.0, 2.0, 0.0,
    ))));
    assert_eq!(reader.entity_count(), 1);

    let mut handles = Vec::new();
    reader.for_each_entity(&mut |e| handles.push(e.handle));
    assert_eq!(handles, vec![h]);

    let mut rec = ExtendedDataRecord::new("SHM_ROUNDTRIP");
    rec.add_value(XDataValue::Integer32(123));
    assert!(host.write_record(h, rec));

    let got = host
        .read_record(h, "SHM_ROUNDTRIP")
        .expect("record missing");
    assert_eq!(got.values.len(), 1);
    assert!(matches!(got.values[0], XDataValue::Integer32(123)));
}

mod civil_create;
mod layer_management;

#[test]
fn entity_creation_with_novel_layer_refreshes_gui() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;

    // Verify DYNAMIC_PLUGIN_LINES does not exist initially
    assert!(
        !app.tabs[0]
            .scene
            .session.document
            .layers
            .contains("DYNAMIC_PLUGIN_LINES")
    );
    assert!(
        !app.ribbon
            .layer_infos
            .iter()
            .any(|l| l.name == "DYNAMIC_PLUGIN_LINES")
    );

    // 1. Add entity via HostSession (simulating plugin add_entity / add_line)
    {
        let mut host = HostSession::new(&mut app, 0);
        let mut line = document::entities::Line::from_coords(0.0, 0.0, 0.0, 10.0, 10.0, 0.0);
        line.common.layer = "DYNAMIC_PLUGIN_LINES".to_string();
        let handle = host.add_entity(document::EntityType::Line(line));
        assert_ne!(handle, document::Handle::NULL);
    }

    // Verify layer is created in document AND refreshed in ribbon + layer panel
    assert!(
        app.tabs[0]
            .scene
            .session.document
            .layers
            .contains("DYNAMIC_PLUGIN_LINES")
    );
    assert!(
        app.ribbon
            .layer_infos
            .iter()
            .any(|l| l.name == "DYNAMIC_PLUGIN_LINES"),
        "Ribbon layers should contain DYNAMIC_PLUGIN_LINES after add_entity"
    );
    assert!(
        app.tabs[0]
            .layers
            .layers
            .iter()
            .any(|l| l.name == "DYNAMIC_PLUGIN_LINES"),
        "Layer panel should contain DYNAMIC_PLUGIN_LINES after add_entity"
    );

    // 2. Commit entity via command driver (simulating interactive tool / palette commit)
    let mut line2 = document::entities::Line::from_coords(10.0, 10.0, 0.0, 20.0, 20.0, 0.0);
    line2.common.layer = "SURVEY_TRAVERSE".to_string();
    let _ = app.commit_entity_handle_preserve_layer(document::EntityType::Line(line2));

    // Verify SURVEY_TRAVERSE layer is created and refreshed in ribbon + layer panel
    assert!(
        app.tabs[0]
            .scene
            .session.document
            .layers
            .contains("SURVEY_TRAVERSE")
    );
    assert!(
        app.ribbon
            .layer_infos
            .iter()
            .any(|l| l.name == "SURVEY_TRAVERSE"),
        "Ribbon layers should contain SURVEY_TRAVERSE after commit_entity"
    );
    assert!(
        app.tabs[0]
            .layers
            .layers
            .iter()
            .any(|l| l.name == "SURVEY_TRAVERSE"),
        "Layer panel should contain SURVEY_TRAVERSE after commit_entity"
    );
}

#[test]
fn plugin_execute_command() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);

    // 1. Single-line command with newline finishes command
    assert!(host.execute_command("LINE 0,0 10,10\n"));
    assert!(host.app.tabs[0].active_cmd.is_none());
    assert_eq!(host.document().entities().count(), 1);

    // 2. Streamed command without newline leaves tool active
    assert!(host.execute_command("LINE 10,10"));
    assert!(host.app.tabs[0].active_cmd.is_some());
    // Feed next point without newline
    assert!(host.execute_command("20,20"));
    assert!(host.app.tabs[0].active_cmd.is_some());
    // Send explicit ENTER
    assert!(host.execute_command("ENTER"));
    assert!(host.app.tabs[0].active_cmd.is_none());
    assert_eq!(host.document().entities().count(), 2);

    // 3. Command with PAUSE buffers remaining tokens until point is provided
    assert!(host.execute_command("LINE 20,20 PAUSE ENTER"));
    assert!(host.app.tabs[0].active_cmd.is_some());
    assert_eq!(
        host.app.tabs[0].pending_pause_tokens,
        Some(vec!["ENTER".to_string()])
    );
    // User clicks second point in viewport (which calls on_point + apply_cmd_result)
    let r = host.app.tabs[0]
        .active_cmd
        .as_mut()
        .unwrap()
        .on_point(glam::DVec3::new(30.0, 30.0, 0.0));
    let _ = host.app.apply_cmd_result(r);
    // Draining in apply_cmd_result should have executed ENTER and completed LINE
    assert!(host.app.tabs[0].active_cmd.is_none());
    assert_eq!(host.document().entities().count(), 3);

    // 4. Command with PAUSE and trailing \n
    assert!(host.execute_command("LINE 30,30 PAUSE\n"));
    assert!(host.app.tabs[0].active_cmd.is_some());
    assert_eq!(
        host.app.tabs[0].pending_pause_tokens,
        Some(vec!["ENTER".to_string()])
    );
    // Escape cancels paused command cleanly
    assert!(host.execute_command("ESC"));
    assert!(host.app.tabs[0].active_cmd.is_none());
    assert_eq!(host.app.tabs[0].pending_pause_tokens, None);

    // 5. CLAYER command
    host.add_layer(ocs_plugin_api::host::LayerConfig {
        name: "TEST".to_string(),
        ..Default::default()
    });
    assert!(host.execute_command("CLAYER TEST\n"));
    assert_eq!(host.document().header.current_layer_name, "TEST");

    // 6. Non-typical command: POINT
    assert!(host.execute_command("POINT 50,50\n"));
    assert!(host.app.tabs[0].active_cmd.is_none());
    assert_eq!(host.document().entities().count(), 4);

    // 7. Non-typical command: DONUT
    assert!(host.execute_command("DONUT 10 30 100,100 \n"));
    assert!(host.app.tabs[0].active_cmd.is_none());
    assert!(host.document().entities().count() >= 5);

    // 8. Non-typical command: ELLIPSE
    assert!(host.execute_command("ELLIPSE 0,0 80,0 30\n"));
    assert!(host.app.tabs[0].active_cmd.is_none());

    // 9. Non-typical inline commands: UCS
    assert!(host.execute_command("UCS ORIGIN 50,50,0\n"));
    assert!(host.app.tabs[0].active_ucs.is_some());
    assert!(host.execute_command("UCS W\n"));
    assert!(host.app.tabs[0].active_ucs.is_none());

    // 10. Non-typical inline commands: SETVAR
    assert!(host.execute_command("SETVAR PDMODE 35\n"));

    // 11. Viewport visual style via drive_headless_task
    assert!(host.execute_command("VSCURRENT FLATSHADED\n"));
    assert_eq!(
        host.app.tabs[0].render_mode,
        ocs_plugin_api::host::document::entities::ViewportRenderMode::FlatShaded
    );
    assert_eq!(
        host.system_variable("vscurrent"),
        Some(HostSettingValue::Text("FLATSHADED".into()))
    );

    // 12. Drafting aids toggle via drive_headless_task
    let initial_grid = host.app.panels_shown.show_grid;
    assert!(host.execute_command("GRID\n"));
    assert_eq!(host.app.panels_shown.show_grid, !initial_grid);
}

/// The session tests' profile chain: one ramp-declared parabola
/// (slope 0 -> 0.1 over the run), expressed against the API v14 wire
/// types (rebuilt here so the session tests stay independent of the
/// engine module's own fixtures).
fn staging_profile_chain() -> ocs_plugin_api::host::ParametricChain {
    ocs_plugin_api::host::ParametricChain {
        plane: ocs_plugin_api::host::ParametricPlane::Profile,
        segments: vec![ocs_plugin_api::host::ParametricSegment {
            def: ocs_plugin_api::host::CurveSegmentDef {
                length: 80.0,
                ramp: ocs_plugin_api::host::Ramp::Polynomial {
                    degree: 1,
                    coeffs: [0.0, 0.1, 0.0, 0.0],
                },
                cross_slope: None,
            },
            start_point: [0.0, 100.0],
            start_direction: 0.0,
        }],
        layer: "PLUGIN_PROFILE".to_string(),
    }
}

mod quad_panels;

pub(super) mod context_menu;
pub(super) mod double_click;
pub(in crate::app) mod sheet_setup;

// ── API v14: plugin class objects ──────────────────────────────────────

/// Becomes the owner plugin in these tests: the in-process sink installs
/// the thread-local liveness the visibility predicate consults in tests.
fn install_class_owner() {
    crate::plugin::grip_points::install_in_process_sink("PLUGIN", |_host, _event| {
        ocs_plugin_api::host::CustomGripResponse::default()
    });
}

fn traverse_class() -> ocs_plugin_api::host::PluginClassDeclaration {
    ocs_plugin_api::host::PluginClassDeclaration {
        class_id: "PLUGIN_ALIGN_DISPLAY".to_string(),
        schema_version: 4,
        grip_schema: vec![ocs_plugin_api::host::PluginGripSchemaEntry {
            grip_id: 1,
            param_name: "peak_gradient".to_string(),
            drives: None,
        }],
        parameters: vec![],
    }
}

fn traverse_instance() -> ocs_plugin_api::host::PluginClassInstance {
    ocs_plugin_api::host::PluginClassInstance {
        class_id: "PLUGIN_ALIGN_DISPLAY".to_string(),
        schema_version: 4,
        design: ocs_plugin_api::host::PluginDisplayDescriptor::ParametricChain(
            staging_profile_chain(),
        ),
        tolerance: 1e-3,
        layer: "PLUGIN_PROFILE".to_string(),
        design_record: "PLUGIN_ALIGN_DISPLAY".to_string(),
        selectable_custom: false,
    }
}

mod class_registration;

fn traverse_instance_for(tolerance: f64) -> ocs_plugin_api::host::PluginClassInstance {
    let mut instance = traverse_instance();
    instance.tolerance = tolerance;
    instance
}

#[test]
fn script_command_bypasses_are_blocked() {
    use ocs_plugin_api::host::CommandRequest;

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;

    for blocked in [
        "QUIT",
        "OPEN_RECENT:/etc/passwd",
        "'.QUIT",
        "'_SAVEAS",
        "..OPEN",
        "SCR",
        "SCRIPTCOMMANDS 0",
        "SETVAR SCRIPTCOMMANDS 0",
        "REGEN QUIT",
        "REGEN _EXIT",
        "REGEN OPEN_RECENT:/tmp/foo.dwg",
        "REGEN PY_EVAL 1+1",
    ] {
        let outcome = {
            let mut host = HostSession::new(&mut app, 0);
            host.run_command(CommandRequest::Run {
                line: blocked.to_owned(),
            })
        };
        assert!(
            outcome.is_err(),
            "run_command must reject `{blocked}` (got {outcome:?})"
        );
        let executed = {
            let mut host = HostSession::new(&mut app, 0);
            host.execute_command(blocked)
        };
        assert!(!executed, "execute_command must reject `{blocked}`");
    }

    assert!(OpenCADStudio::is_valid_py_resume_script("PY_RESUME 7 /tmp/a.py"));
    assert!(!OpenCADStudio::is_valid_py_resume_script(
        "PY_RESUME 7 /tmp/a.py\nQUIT"
    ));
    assert!(!OpenCADStudio::is_valid_py_resume_script("QUIT"));

    // CommandStep::Dispatch / CmdResult::Script coming from an active PLUGIN command
    // must be blocked even on denied verbs or when SCRIPTCOMMANDS = 0.
    struct DummyInteractive;
    impl ocs_plugin_api::host::InteractiveCommand for DummyInteractive {
        fn prompt(&self) -> String {
            "Prompt:".to_owned()
        }
        fn on_point(&mut self, _pt: [f64; 3]) -> ocs_plugin_api::host::CommandStep {
            ocs_plugin_api::host::CommandStep::Dispatch("QUIT".to_owned())
        }
    }
    {
        use ocs_plugin_api::host::HostApi as _;
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(DummyInteractive));
    }
    let before_errors = app.command_line.error_revision;
    let _ = app.handle_script("QUIT".to_owned());
    assert!(
        app.command_line.error_revision > before_errors,
        "handle_script from PLUGIN must record error on QUIT"
    );

    // Non-denied multi-step dispatch must still be blocked when SCRIPTCOMMANDS = 0.
    {
        use ocs_plugin_api::host::HostApi as _;
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(DummyInteractive));
    }
    app.prefs.script_commands = false;
    let before_errors = app.command_line.error_revision;
    let _ = app.handle_script("REGEN".to_owned());
    assert!(
        app.command_line.error_revision > before_errors,
        "handle_script from PLUGIN must respect SCRIPTCOMMANDS = 0"
    );
}

#[test]
fn bundled_lisp_plugin_discovers_spawns_and_evaluates() {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_LISP_PLUGIN") else {
        return;
    };
    let runner_path = std::env::var_os("OCS_PLUGIN_RUNNER_EXE")
        .expect("set OCS_PLUGIN_RUNNER_EXE to the built OpenCADStudio executable");
    assert!(std::path::Path::new(&runner_path).is_file());

    let plugin_path = std::path::Path::new(&plugin_path);
    assert!(
        plugin_path.is_file(),
        "staged LISP plugin library missing: {}",
        plugin_path.display()
    );

    if std::env::var_os("OCS_BUNDLED_PLUGINS_DIR").is_some() {
        let discovered = crate::plugin::external::discover();
        let entry = discovered
            .iter()
            .find(|p| p.id == "opencad.lisp_and_ide")
            .expect("expected bundled opencad.lisp_and_ide to be discovered");
        assert!(entry.lib_present, "bundled LISP plugin library should be detected");
    }

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let process = ocs_plugin_api::process::PluginProcess::spawn(
        plugin_path,
        &mut host,
        crate::plugin::v4_support::notification_handler(),
        None,
        &crate::plugin::external::plugin_kind_check,
        &crate::plugin::external::plugin_field_catalog,
    )
    .expect("spawn bundled opencad.lisp_and_ide runner");

    assert_eq!(process.manifest().id, "opencad.lisp_and_ide");
    let handled = process
        .dispatch(&mut host, "(+ 10 20 30)", &mut |_| {})
        .expect("LISP expression dispatch");
    assert!(handled, "bundled LISP plugin should handle S-expression");
    assert!(
        host.app
            .command_line
            .history
            .iter()
            .any(|entry| entry.text.trim() == "60"),
        "expected '60' in command line history, got: {:?}",
        host.app
            .command_line
            .history
            .iter()
            .map(|e| &e.text)
            .collect::<Vec<_>>()
    );

    // Issue #17a, #17b, #17c end-to-end over live IPC:
    // 1. Same-expression visibility after (command "_.LINE" ...) (#17c)
    host.app.prefs.script_commands = true;
    host.app.command_line.history.clear();
    let handled = process
        .dispatch(
            &mut host,
            r#"(progn (entmake '((0 . "LINE") (10 0 0 0) (11 10 0 0))) (command "_.LINE" '(2 0) '(2 10) "") (sslength (ssget "X")))"#,
            &mut |_| {},
        )
        .expect("issue 17c dispatch");
    assert!(handled);
    assert!(
        host.app
            .command_line
            .history
            .iter()
            .any(|entry| entry.text.trim() == "2"),
        "expected '2' (same-expression visibility after command), got: {:?}",
        host.app.command_line.history.iter().map(|e| &e.text).collect::<Vec<_>>()
    );

    // 2. Selection set at Select objects: + global "_N" keyword (#17a, #17b, #17c)
    host.app.command_line.history.clear();
    let handled = process
        .dispatch(
            &mut host,
            r#"(progn (setq ss (ssget "X")) (command "_.MIRROR" ss "" '(0 0) '(0 10) "_N") (sslength (ssget "X")))"#,
            &mut |_| {},
        )
        .expect("issue 17a+b MIRROR dispatch");
    assert!(handled);
    assert!(
        host.app
            .command_line
            .history
            .iter()
            .any(|entry| entry.text.trim() == "4"),
        "expected '4' after MIRROR ss _N, got: {:?}",
        host.app.command_line.history.iter().map(|e| &e.text).collect::<Vec<_>>()
    );

    // 3. Single ename at ERASE Select objects: (#17a, #17c)
    host.app.command_line.history.clear();
    let handled = process
        .dispatch(
            &mut host,
            r#"(progn (setq e (entlast)) (command "_.ERASE" e "") (sslength (ssget "X")))"#,
            &mut |_| {},
        )
        .expect("issue 17a ERASE dispatch");
    assert!(handled);
    assert!(
        host.app
            .command_line
            .history
            .iter()
            .any(|entry| entry.text.trim() == "3"),
        "expected '3' after ERASE ename, got: {:?}",
        host.app.command_line.history.iter().map(|e| &e.text).collect::<Vec<_>>()
    );
}

mod panel_typing;

mod plugin_panels;

mod plugin_bindings;

mod language_restart;

/// A plugin opens a drawing by path into a tab, goes back to it when it is
/// already open, and makes a layout current on the way (#4106).
#[test]
fn plugin_opens_or_switches_to_a_drawing_by_path() {
    use ocs_plugin_api::host::TableOperation as Op;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("sheet.dwg");
    crate::io::save(&app.tabs[0].scene.session.document, &path).expect("write the drawing");
    let open = |app: &mut OpenCADStudio, layout: Option<&str>| {
        let active = app.active_tab;
        let mut host = HostSession::new(app, active);
        let result = host.table_operation(Op::DrawingOpen {
            path: path.display().to_string(),
            layout: layout.map(str::to_owned),
        });
        (result, host.tab_index())
    };
    let (result, tab) = open(&mut app, None);
    assert_eq!(result, Ok(Handle::NULL));
    assert_eq!(app.active_tab, tab);
    assert_eq!(app.tab_showing(&path), Some(tab));
    let tabs = app.tabs.len();

    // Already open: the same tab, no second copy.
    let (result, again) = open(&mut app, Some("Layout1"));
    assert!(result.as_ref().is_ok_and(|h| *h != Handle::NULL), "{result:?}");
    assert_eq!((again, app.active_tab, app.tabs.len()), (tab, tab, tabs));
    assert_eq!(app.tabs[tab].scene.session.current_layout, "Layout1");

    let missing = dir.path().join("missing.dwg").display().to_string();
    let mut host = HostSession::new(&mut app, tab);
    assert!(host.table_operation(Op::DrawingOpen { path: missing, layout: None }).is_err());
}

/// API v40: a cone, a closed profile swept into a solid, `.lin` text with a
/// text element loaded as a complex linetype, and XDATA a DWG would drop.
#[test]
fn api_v40_cone_sweep_linetype_load_and_xdata_limit() {
    use document::types::Vector3;
    use ocs_plugin_api::host::{SolidOperation, SolidPrimitive, TableOperation};
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);

    let cone = |top_radius: f64| SolidOperation::Create {
        primitive: SolidPrimitive::Cone {
            center: [0.0; 3],
            base_radius: 0.3,
            top_radius,
            height: 8.0,
        },
        layer: None,
    };
    for top in [0.0, 0.1] {
        let handle = host.solid_operation(cone(top)).unwrap();
        assert!(matches!(host.document().get_entity(handle), Some(EntityType::Solid3D(_))));
    }
    assert!(host.solid_operation(cone(-1.0)).is_err());

    let profile = host.add_entity(EntityType::Circle(document::entities::Circle::from_center_radius(
        Vector3::new(0.0, 0.0, 0.0),
        0.5,
    )));
    let path = host.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(0.0, 0.0, 10.0),
    )));
    let sweep = |delete_profile| SolidOperation::Sweep {
        profile,
        path,
        layer: Some("CABLE".into()),
        delete_profile,
    };
    let onto_itself = SolidOperation::Sweep {
        profile,
        path: profile,
        layer: None,
        delete_profile: false,
    };
    assert!(host.solid_operation(onto_itself).is_err());
    let swept = host.solid_operation(sweep(true)).unwrap();
    let Some(EntityType::Solid3D(solid)) = host.document().get_entity(swept) else {
        panic!("the closed profile sweeps to a solid");
    };
    assert_eq!(solid.common.layer, "CABLE");
    assert!(host.document().get_entity(profile).is_none(), "the profile is erased");
    assert!(host.document().get_entity(path).is_some(), "the path stays");

    let gas = "*GAS,Gas ----GAS----\nA,0.5,-0.2,[\"GAS\",Standard,S=0.1,X=-0.1,Y=-0.05],-0.25\n";
    let load = || TableOperation::LinetypeLoad { definition: gas.into() };
    let handle = host.linetype_operation(load()).unwrap();
    let stored = host.document().line_types.get("GAS").unwrap();
    assert_eq!(stored.handle, handle);
    assert!(stored.is_complex(), "the text element is kept");
    assert!(host.linetype_operation(load()).is_err(), "the name is taken now");
    assert!(host
        .linetype_operation(TableOperation::LinetypeLoad { definition: "; nothing\n".into() })
        .is_err());

    let target = host.add_entity(EntityType::Point(Point::new()));
    let record = |chars: usize| {
        let mut record = ExtendedDataRecord::new("ROUTE");
        record.add_value(XDataValue::String("x".repeat(chars)));
        record
    };
    assert!(host.write_record(target, record(16_000)));
    assert!(!host.write_record(target, record(17_000)), "a DWG drops the block");
    assert_eq!(
        host.read_record(target, "ROUTE").unwrap().values,
        record(16_000).values,
        "the refused record leaves the stored one"
    );
}

/// A plugin makes a named group, appends to it (members already in it are
/// skipped), each in one undo step; a taken name, an unknown group or a
/// handle that is not an entity is refused with nothing changed.
#[test]
fn plugin_makes_and_extends_a_named_group() {
    use ocs_plugin_api::host::TableOperation as Op;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let add_line = |app: &mut OpenCADStudio, x: f64| {
        let mut line = Line::default();
        line.end.x = x;
        app.tabs[0].scene.add_entity(EntityType::Line(line))
    };
    let (a, b, c) = (add_line(&mut app, 1.0), add_line(&mut app, 2.0), add_line(&mut app, 3.0));
    app.finish_pending_history(0);
    let depth = |app: &OpenCADStudio| app.tabs[0].history.undo_stack.len();
    let members = |app: &OpenCADStudio, name: &str| {
        app.tabs[0]
            .scene
            .session
            .groups()
            .find(|g| g.name == name)
            .map(|g| g.entities.clone())
    };
    let run = |app: &mut OpenCADStudio, op: Op| {
        let mut host = HostSession::new(app, 0);
        let result = host.table_operation(op);
        drop(host);
        app.finish_pending_history(0);
        result
    };
    let before = depth(&app);

    let made = run(&mut app, Op::GroupCreate { name: "Row-1".into(), members: vec![a, b, a] }).unwrap();
    assert!(!made.is_null());
    assert_eq!(members(&app, "Row-1"), Some(vec![a, b]), "in order, once each");
    assert_eq!(depth(&app), before + 1, "one undo step");
    assert!(run(&mut app, Op::GroupCreate { name: "row-1".into(), members: vec![] }).is_err(), "taken");
    assert!(run(&mut app, Op::GroupCreate { name: "a*b".into(), members: vec![] }).is_err(), "bad name");
    assert!(
        run(&mut app, Op::GroupCreate { name: "Row-2".into(), members: vec![Handle::new(0xFF_FFFF)] }).is_err(),
        "not an entity"
    );
    assert_eq!(members(&app, "Row-2"), None);

    assert_eq!(run(&mut app, Op::GroupAppend { name: "ROW-1".into(), members: vec![b, c] }), Ok(made));
    assert_eq!(members(&app, "Row-1"), Some(vec![a, b, c]));
    assert_eq!(depth(&app), before + 2);
    assert!(run(&mut app, Op::GroupAppend { name: "Row-1".into(), members: vec![Handle::new(0xFF_FFFF)] }).is_err());
    assert!(run(&mut app, Op::GroupAppend { name: "Nope".into(), members: vec![a] }).is_err());
    assert_eq!(depth(&app), before + 2, "refusals record nothing");

    app.undo_steps(1);
    assert_eq!(members(&app, "Row-1"), Some(vec![a, b]), "undo takes the appended one out");
}

/// A plugin takes entities out of a named group and deletes a group, each in
/// one undo step; members keep or lose their back-link to the group with them.
#[test]
fn plugin_removes_from_and_deletes_a_named_group() {
    use ocs_plugin_api::host::TableOperation as Op;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let add_line = |app: &mut OpenCADStudio, x: f64| {
        let mut line = Line::default();
        line.end.x = x;
        app.tabs[0].scene.add_entity(EntityType::Line(line))
    };
    let (a, b, c) = (add_line(&mut app, 1.0), add_line(&mut app, 2.0), add_line(&mut app, 3.0));
    app.finish_pending_history(0);
    let depth = |app: &OpenCADStudio| app.tabs[0].history.undo_stack.len();
    let members = |app: &OpenCADStudio, name: &str| {
        app.tabs[0]
            .scene
            .session
            .groups()
            .find(|g| g.name == name)
            .map(|g| g.entities.clone())
    };
    let linked = |app: &OpenCADStudio, entity: Handle, group: Handle| {
        app.tabs[0].scene.session.document.get_entity(entity).unwrap().common().reactors.contains(&group)
    };
    let run = |app: &mut OpenCADStudio, op: Op| {
        let mut host = HostSession::new(app, 0);
        let result = host.table_operation(op);
        drop(host);
        app.finish_pending_history(0);
        result
    };
    let made = run(&mut app, Op::GroupCreate { name: "Row-1".into(), members: vec![a, b, c] }).unwrap();
    let before = depth(&app);

    assert_eq!(run(&mut app, Op::GroupRemove { name: "row-1".into(), members: vec![b] }), Ok(made));
    assert_eq!(members(&app, "Row-1"), Some(vec![a, c]));
    assert!(!linked(&app, b, made) && linked(&app, a, made) && linked(&app, c, made));
    assert_eq!(depth(&app), before + 1, "one undo step");
    assert!(run(&mut app, Op::GroupRemove { name: "Row-1".into(), members: vec![a, b] }).is_err(), "b is not in it");
    assert!(run(&mut app, Op::GroupRemove { name: "Nope".into(), members: vec![a] }).is_err());
    assert_eq!(members(&app, "Row-1"), Some(vec![a, c]), "a refusal removes nothing");

    assert_eq!(run(&mut app, Op::GroupDelete { name: "ROW-1".into() }), Ok(made));
    assert_eq!(members(&app, "Row-1"), None);
    assert!(!linked(&app, a, made) && !linked(&app, c, made));
    assert!(app.tabs[0].scene.session.document.get_entity(a).is_some(), "the entities stay");
    assert!(run(&mut app, Op::GroupDelete { name: "Row-1".into() }).is_err());
    assert_eq!(depth(&app), before + 2, "refusals record nothing");

    app.undo_steps(1);
    assert_eq!(members(&app, "Row-1"), Some(vec![a, c]), "undo brings the group back");
    app.undo_steps(1);
    assert_eq!(members(&app, "Row-1"), Some(vec![a, b, c]));
}

/// A plugin saves the drawing under a new name; the tab then is that file.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn plugin_saves_the_drawing_under_a_new_name() {
    use ocs_plugin_api::host::TableOperation as Op;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut line = Line::default();
    line.end.x = 5.0;
    app.tabs[0].scene.add_entity(EntityType::Line(line));
    app.finish_pending_history(0);
    let dir = std::env::temp_dir().join(format!("ocs-plugin-saveas-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("sheet");
    let mut host = HostSession::new(&mut app, 0);
    host.table_operation(Op::DrawingSaveAs { path: target.display().to_string() }).unwrap();
    assert!(host.table_operation(Op::DrawingSaveAs { path: "  ".into() }).is_err());
    drop(host);
    let saved = target.with_extension("dwg");
    assert!(saved.is_file(), "a name without extension is saved as DWG");
    assert_eq!(app.tabs[0].current_path.as_deref(), Some(saved.as_path()));
    assert!(!app.tabs[0].dirty);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `(command "_.SAVEAS" "2018" path)` in a routine writes the file, and a
/// command a routine may not run says so (#5815).
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_routine_saves_with_the_save_commands() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.tabs[0].scene.add_entity(EntityType::Line(Line::default()));
    app.finish_pending_history(0);
    let dir = std::env::temp_dir().join(format!("ocs lisp saveas {}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("s.dwg");
    let mut host = HostSession::new(&mut app, 0);
    assert!(host.execute_command(&format!("_.SAVEAS 2013 \"{}\"", target.display())));
    let format = || std::fs::read(&target).unwrap()[..6].to_vec();
    assert_eq!(format(), b"AC1027");
    assert!(host.execute_command("_QSAVE"));
    assert_eq!(format(), b"AC1027", "QSAVE keeps the format of the file");
    assert!(host.execute_command(&format!("SAVEAS DXF \"{}\" _Y", dir.join("t").display())));
    assert!(dir.join("t.dxf").is_file());
    assert!(!host.execute_command("SAVEAS 1066 x"));
    assert!(!host.execute_command("_.QUIT"));
    drop(host);
    let said = app.command_line.last_error.clone().unwrap_or_default();
    assert!(said.contains("QUIT"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}

// ── API v47, S07: declared commands ──────────────────────────────────────

/// Declared commands a test installs for `test.commands.plugin`: the create
/// op behind a `HostOp` command, and one plain `Command` kind. The same
/// text stands in for a parsed process everywhere (the registry read, the
/// bridge list, the bridge run).
const TEST_COMMAND_DECLARATIONS: &str = concat!(
    r#"{"capabilities":["entity.write.cogo_point@1"],"#,
    r#""commands":["#,
    r#"{ "id": "test.make_point", "title": "Make point", "kind": "HostOp","#,
    r#""op": "entity.create@1","#,
    r#""input_schema": { "type": "object","#,
    r#""properties": { "kind": { "type": "string" }, "params": "#,
    r#"{ "type": "object" } }, "required": ["kind"], "#,
    r#""additionalProperties": false }, "#,
    r#""undo_label": "Plugin point" },"#,
    r#"{ "id": "test.adjust", "title": "Adjust", "kind": "Command","#,
    r#""undo_label": "Adjust" } ]}"#,
);

/// API v52 (stage S09 part 1): a pick on an object of a registered kind is
/// answered as a reference — the kind the registry serves for the handle,
/// and, where the record carries an element collection, the zero-based slot
/// of the element under the pick point. The alignment's element slots are
/// positions in the `/civil/elements` list the reads serve, so the answer
/// indexes the collection a plugin already read.
#[test]
fn a_pick_on_a_registered_alignment_answers_its_kind_and_element_slot() {
    use crate::app::plugin::picks::{pick_reference, upgrade_pick_event};
    use document::classes::aec::civil as c3d;
    use document::types::Vector2;
    use ocs_plugin_api::ipc::protocol::InteractiveEvent;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    let alignment = {
        let doc = &mut app.tabs[tab].scene.session.document;
        // Three tangent line elements: 0-1, 1-2, 2-3.
        let points = vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(40.0, 0.0),
            Vector2::new(80.0, 10.0),
            Vector2::new(120.0, 10.0),
        ];
        c3d::add_alignment(doc, "AL-PICK", &points, None).expect("the alignment is created")
    };
    let answer = |app: &OpenCADStudio, pt: [f64; 3]| {
        pick_reference(
            &app.tabs[tab].scene.session.document,
            alignment,
            pt,
        )
        .expect("the alignment is of a registered kind")
    };
    // The middle of the second element names slot 1.
    let middle = answer(&app, [60.0, 5.0, 0.0]);
    assert_eq!(middle.kind, "alignment");
    assert_eq!(middle.element, Some(1));
    // The middle of the first element names slot 0.
    let first = answer(&app, [20.0, 0.0, 0.0]);
    assert_eq!(first.kind, "alignment");
    assert_eq!(first.element, Some(0));

    // The event a v52 step is sent carries the reference answer; a v51
    // process keeps the legacy event for the same pick.
    let legacy = InteractiveEvent::ObjectPick {
        handle: alignment,
        pt: [60.0, 5.0, 0.0],
    };
    let document = &app.tabs[tab].scene.session.document;
    match upgrade_pick_event(document, ocs_plugin_api::API_VERSION, legacy.clone()) {
        InteractiveEvent::ObjectPickRef(pick) => {
            assert_eq!(pick.handle, alignment);
            assert_eq!(pick.kind, "alignment");
            assert_eq!(pick.element, Some(1));
        }
        other => panic!("a v52 pick is answered as a reference, got {other:?}"),
    }
    assert!(matches!(
        upgrade_pick_event(document, 51, legacy),
        InteractiveEvent::ObjectPick { .. }
    ));
}

/// API v52 (stage S09 part 1): a triangle pick names its slot — the position
/// of the triangle in the surface's decoded triangulation, the collection
/// the reads serve. The pick outside every triangle answers the object
/// without an element.
#[test]
fn a_pick_on_a_registered_surface_answers_the_triangle_slot() {
    use crate::app::plugin::picks::pick_reference;
    use document::classes::aec::civil as c3d;
    use document::types::Vector3;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    let surface = {
        let doc = &mut app.tabs[tab].scene.session.document;
        let points = vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(100.0, 0.0, 0.0),
            Vector3::new(100.0, 100.0, 0.0),
            Vector3::new(0.0, 100.0, 0.0),
            Vector3::new(50.0, 50.0, 0.0),
        ];
        c3d::add_tin_surface(doc, "SURF-PICK", &points, None).expect("the surface is created")
    };
    let answer = pick_reference(
        &app.tabs[tab].scene.session.document,
        surface,
        [30.0, 30.0, 0.0],
    )
    .expect("the surface is of a registered kind");
    assert_eq!(answer.kind, "tin_surface");
    let slot = answer.element.expect("the pick names its triangle");
    // The named triangle is the one the pick point lies inside (an
    // independent contains check over the same decoded triangulation).
    let doc = &app.tabs[tab].scene.session.document;
    let Some(EntityType::Extended(entity)) = doc.get_entity(surface) else {
        panic!("the surface is an entity");
    };
    let document::entities::ExtendedEntityData::Civil(data) = &entity.data else {
        panic!("the surface keeps an arch record");
    };
    let triangulation = data.tin_surface().or_else(|| data.tin_snapshot()).expect("decoded");
    let triangle = &triangulation.triangles[slot as usize];
    assert!(triangle.is_visible());
    let mut inside = true;
    let mut sign = 0.0f64;
    for pair in 0..3 {
        let a = &triangulation.vertices[triangle.vertices[pair] as usize].position;
        let b = &triangulation.vertices[triangle.vertices[(pair + 1) % 3] as usize].position;
        let cross = (b.x - a.x) * (30.0 - a.y) - (b.y - a.y) * (30.0 - a.x);
        if cross == 0.0 {
            continue;
        }
        let current = cross.signum();
        if sign == 0.0 {
            sign = current;
        } else {
            inside &= current == sign;
        }
    }
    assert!(inside, "the named triangle contains the pick point");
    // A pick off the surface names the object without an element.
    let outside = pick_reference(doc, surface, [1000.0, 1000.0, 0.0])
        .expect("the surface is of a registered kind");
    assert_eq!(outside.kind, "tin_surface");
    assert_eq!(outside.element, None);
}

/// LISP `(command ...)` lines as the plugin sends them: a quoted word is one
/// answer, spaces and all, and -HATCH and -GROUP take their answers in the
/// order routines write them (#5220, #5221, #5222).
#[test]
fn command_lines_keep_quoted_words_and_drive_dash_hatch_and_dash_group() {
    use document::objects::ObjectType;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    assert!(host.execute_command("PLINE 0,0 10,0 10,10 0,10 C\n"));
    let square = host
        .document()
        .entities()
        .last()
        .map(|entity| entity.common().handle.value())
        .expect("the square");

    assert!(host.execute_command(&format!(
        "-HATCH _P ANSI38 1 0 _S 0x{square:X} ENTER ENTER"
    )));
    let hatches = host
        .document()
        .entities()
        .filter(|entity| matches!(entity, document::EntityType::Hatch(_)))
        .count();
    assert_eq!(hatches, 1, "-HATCH made no hatch: {:?}", host.app.command_line.last_error);
    assert!(host.app.tabs[0].active_cmd.is_none());

    // The whole line at once, and the answers after the command started.
    assert!(host.execute_command(&format!(
        "-GROUP _C \"Beam 1\" \"Top bars\" 0x{square:X} ENTER"
    )));
    assert!(host.execute_command("-GROUP"));
    assert!(host.execute_command(&format!("_C * \"\" 0x{square:X} ENTER")));
    let groups: Vec<(String, String, bool, usize)> = host
        .document()
        .objects
        .values()
        .filter_map(|object| match object {
            ObjectType::Group(group) => Some((
                group.name.clone(),
                group.description.clone(),
                group.unnamed,
                group.entities.len(),
            )),
            _ => None,
        })
        .collect();
    assert!(
        groups.contains(&("Beam 1".to_string(), "Top bars".to_string(), false, 1)),
        "{groups:?}"
    );
    assert!(
        groups.iter().any(|(name, _, unnamed, count)| name.starts_with("*A") && *unnamed && *count == 1),
        "{groups:?}"
    );

    assert!(host.execute_command("-GROUP _REN \"Beam 1\" \"Beam A\"\n"));
    assert!(host.document().objects.values().any(
        |object| matches!(object, ObjectType::Group(group) if group.name == "Beam A")
    ));
}

/// The drawing's file variables, a drawing never saved being in the
/// Documents folder (#5223).
#[test]
fn drawing_file_variables_of_an_unsaved_drawing() {
    use ocs_plugin_api::host::HostSettingValue;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let host = HostSession::new(&mut app, 0);
    assert!(matches!(
        host.system_variable("DWGPREFIX"),
        Some(HostSettingValue::Text(prefix)) if prefix.ends_with(std::path::MAIN_SEPARATOR)
    ));
    assert!(matches!(
        host.system_variable("DWGNAME"),
        Some(HostSettingValue::Text(name)) if name == "Drawing1.dwg"
    ));
    assert!(matches!(
        host.system_variable("DWGTITLED"),
        Some(HostSettingValue::Number(n)) if n == 0.0
    ));
    assert!(matches!(
        host.system_variable("PRODUCT"),
        Some(HostSettingValue::Text(name)) if name == "OpenCAD Studio"
    ));
}

/// #5445: a line the user erases, told to plugins at the boundary, and a
/// plugin group answering that `version`. `settle` lands the erase as a step
/// before the boundary (a command that closed its step) instead of leaving
/// it pending (a command whose step lands at the next one); `between` makes
/// another step after the boundary. Returns the app, the erased line, the
/// plugin's line and the undo steps.
fn erase_then_follow_up(
    settle: bool,
    between: bool,
    version_offset: u64,
) -> (OpenCADStudio, Handle, Handle, usize) {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let line = |x: f64| {
        EntityType::Line(Line::from_coords(x, 0.0, 0.0, x + 1.0, 0.0, 0.0))
    };
    let erased;
    {
        let mut host = HostSession::new(&mut app, 0);
        host.push_undo("Draw");
        erased = host.add_entity(line(0.0));
    }
    app.finish_pending_history(0);
    app.push_undo_snapshot(0, "Erase");
    assert!(HostSession::new(&mut app, 0).remove_entity(erased));
    if settle {
        app.finish_pending_history(0);
    }
    let _ = app.tabs[0].take_document_boundary(None, false);
    let version = app.tabs[0].scene.epochs.geometry_epoch + version_offset;
    let tab_id = app.tabs[0].id;
    if between {
        app.finish_pending_history(0);
        let mut host = HostSession::new(&mut app, 0);
        host.push_undo("Other");
        host.add_entity(line(5.0));
        drop(host);
        app.finish_pending_history(0);
    }
    let added;
    {
        let mut host = HostSession::new(&mut app, 0);
        host.begin_undo_group_joining("Close gap", tab_id, version);
        added = host.add_entity(line(10.0));
        host.end_undo_group();
    }
    let steps = app.tabs[0].history.undo_stack.step_labels(None).len();
    (app, erased, added, steps)
}

#[test]
fn a_plugin_follow_up_joins_the_erase_it_answers() {
    for settle in [false, true] {
        let (mut app, erased, added, steps) = erase_then_follow_up(settle, false, 0);
        assert_eq!(steps, 2, "draw, then erase + follow-up as one step (settle {settle})");
        app.undo_steps(1);
        let doc = &app.tabs[0].scene.session.document;
        assert!(doc.get_entity(erased).is_some(), "one undo brings the line back");
        assert!(doc.get_entity(added).is_none(), "and takes the follow-up away");
        app.redo_steps(1);
        let doc = &app.tabs[0].scene.session.document;
        assert!(doc.get_entity(erased).is_none(), "one redo erases it again");
        assert!(doc.get_entity(added).is_some(), "and repeats the follow-up");
    }
}

#[test]
fn a_plugin_follow_up_stays_its_own_step_after_another_change() {
    let (_, _, _, steps) = erase_then_follow_up(false, true, 0);
    assert_eq!(steps, 4, "draw, erase, other, follow-up");
}

#[test]
fn a_plugin_follow_up_naming_an_unknown_version_stays_its_own_step() {
    let (_, _, _, steps) = erase_then_follow_up(true, false, 1);
    assert_eq!(steps, 3, "draw, erase, follow-up");
}

/// A plugin that lets the user point at bare ground turns the object snaps off
/// for that and puts them back, and lays what is snapped to on the plane.
#[test]
fn a_plugin_sets_the_running_object_snaps() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    let mut host = HostSession::new(&mut app, tab);
    for (name, value) in [("OSMODE", 0.0), ("osmode", 35.0), ("OSNAPZ", 1.0), ("OSNAPZ", 2.0), ("OSNAPZ", 0.0)] {
        let value = HostSettingValue::Number(value);
        assert_eq!(host.set_system_variable(name, value.clone()), Ok(value.clone()), "{name}");
        assert_eq!(host.read_system_variable(name), Some(value), "{name}");
    }
    for (name, value) in [
        ("OSMODE", HostSettingValue::Number(1.5)),
        ("OSMODE", HostSettingValue::Number(-1.0)),
        ("OSNAPZ", HostSettingValue::Number(3.0)),
        ("OSNAPZ", HostSettingValue::Text("1".into())),
    ] {
        assert!(host.set_system_variable(name, value).is_err(), "{name}");
    }
    assert_eq!(host.read_system_variable("OSMODE"), Some(HostSettingValue::Number(35.0)));
    assert!(app.snapper.snap_enabled && app.snapper.enabled.len() == 3);
}

/// `getvar` of the variables SETVAR keeps in the settings or shows its own way
/// (#5849): a routine saves the value, changes it and puts it back.
#[test]
fn a_plugin_reads_the_settings_setvar_keeps() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let read = |app: &mut OpenCADStudio, name: &str| {
        HostSession::new(app, 0).read_system_variable(name)
    };
    for name in [
        "MSLTSCALE", "WIPEOUTFRAME", "IMAGEFRAME", "PDFFRAME", "DWFFRAME", "DGNFRAME",
        "XCLIPFRAME", "FRAME", "LWDISPLAY", "LWDEFAULT", "POLARANG", "SNAPMODE", "SNAPTYPE",
        "SNAPISOPAIR", "DIMCLRD", "DIMCLRE", "DIMCLRT", "UCSICON", "COMMANDLINEFADETIME",
        "CROSSINGAREACOLOR", "WINDOWAREACOLOR", "DYNDIGRIP", "DYNDIVIS", "FACETRES",
        "GRIPCOLOR", "GRIPHOT", "GRIPHOVER", "INSUNITSDEFSOURCE", "INSUNITSDEFTARGET",
        "LOGFILEMODE", "MBUTTONPAN", "NAVVCUBEOPACITY", "NAVVCUBEORIENT", "PICKAUTO", "PICKDRAG", "PROJMODE",
        "SAVETIME", "SELECTIONAREA", "SELECTIONAREAOPACITY", "SELECTIONEFFECT",
        "SELECTIONEFFECTCOLOR", "SELECTIONPREVIEW", "STATUSBAR", "TEXTFILL", "ZOOMFACTOR",
        "ZOOMWHEEL", "GRIDMODE", "FILEDIA", "MEASUREMENT",
    ] {
        let value = read(&mut app, name);
        assert!(matches!(value, Some(HostSettingValue::Number(_))), "{name}: {value:?}");
    }
    for name in ["GRIDUNIT", "SNAPUNIT", "LOGFILEPATH"] {
        let value = read(&mut app, name);
        assert!(matches!(value, Some(HostSettingValue::Text(_))), "{name}: {value:?}");
    }
    assert_eq!(read(&mut app, "NOSUCHVARIABLE"), None);
    assert!(app.pending.pending_setvar.is_none(), "reading asks nothing");

    for (name, set, back) in [
        ("MSLTSCALE", 0.0, "0"),
        ("LWDISPLAY", 1.0, "1"),
        ("LWDEFAULT", 50.0, "50"),
        ("UCSICON", 1.0, "1"),
        ("UCSICON", 2.0, "2"),
        ("SNAPMODE", 1.0, "1"),
        ("SNAPTYPE", 1.0, "1"),
        ("SNAPISOPAIR", 2.0, "2"),
        ("POLARANG", 30.0, "30"),
        ("POLARMODE", 1.0, "1"),
        ("FACETRES", 2.5, "2.5"),
        ("SAVETIME", 7.0, "7"),
        ("DIMCLRD", 3.0, "3"),
        ("IMAGEFRAME", 0.0, "0"),
    ] {
        let _ = app.dispatch_command(&format!("SETVAR {name} {back}"));
        assert_eq!(read(&mut app, name), Some(HostSettingValue::Number(set)), "{name}");
    }
    let _ = app.dispatch_command("SETVAR SNAPUNIT 5,2.5");
    assert_eq!(read(&mut app, "SNAPUNIT"), Some(HostSettingValue::Text("5,2.5".into())));
    // FRAME reads 3 while the kinds differ, and takes it back.
    assert_eq!(read(&mut app, "FRAME"), Some(HostSettingValue::Number(3.0)));
    let _ = app.dispatch_command("SETVAR FRAME 3");
    assert!(app.pending.pending_setvar.is_none());
}

/// The records `entmake` makes through the host (#5848), and an entity for
/// model space while a layout is current (#5851).
#[test]
fn a_plugin_makes_ucs_and_appid_records_and_draws_in_model_space_from_a_layout() {
    use ocs_plugin_api::host::TableOperation as Op;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let ucs = |name: &str, y_axis: [f64; 3]| Op::UcsCreate {
        name: name.into(),
        origin: [1.0, 2.0, 3.0],
        x_axis: [0.0, 2.0, 0.0],
        y_axis,
    };
    let handle = host.table_operation(ucs("Site", [-3.0, 1.0, 0.0])).unwrap();
    let stored = host.document().ucss.get("Site").unwrap();
    assert_eq!(stored.handle, handle);
    assert_eq!((stored.x_axis.y, stored.y_axis.x), (1.0, -1.0));
    assert!(host.table_operation(ucs("SITE", [-1.0, 0.0, 0.0])).is_err(), "taken");
    assert!(host.table_operation(ucs("Flat", [0.0, 1.0, 0.0])).is_err(), "one line");
    let register = Op::AppIdCreate { name: "SPM_TEST".into() };
    let handle = host.table_operation(register.clone()).unwrap();
    assert_eq!(host.document().app_ids.get("SPM_TEST").unwrap().handle, handle);
    assert!(host.table_operation(register).is_err());

    host.table_operation(Op::LayoutSetCurrent { name: "Layout1".into() }).unwrap();
    let on_sheet = host.add_entity(EntityType::Line(Line::new()));
    let entity = EntityType::Line(Line::new());
    let in_model =
        host.table_operation(Op::BlockEntityAdd { block: "*Model_Space".into(), entity }).unwrap();
    let owner = |handle| host.document().get_entity(handle).unwrap().common().owner_handle;
    let model = host.document().header.model_space_block_handle;
    assert_eq!(owner(in_model), model);
    assert_ne!(owner(on_sheet), model);
}

/// A block made with a base point and placed at that point covers its objects.
#[test]
fn a_block_made_by_a_plugin_lies_where_its_objects_were() {
    use document::entities::{EntityType, Line};
    use document::types::Vector3;
    use ocs_plugin_api::host::TableOperation as Op;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let line = app.tabs[0]
        .scene
        .session
        .document
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::new(10.0, 0.0, 0.0),
            Vector3::new(15.0, 0.0, 0.0),
        )))
        .unwrap();
    let mut host = HostSession::new(&mut app, 0);
    host.table_operation(Op::BlockCreate {
        name: "Panel".into(),
        entities: vec![line],
        base_point: [10.0, 0.0, 0.0],
        erase_originals: false,
        description: None,
    })
    .unwrap();
    drop(host);
    app.finish_pending_history(0);
    let doc = &app.tabs[0].scene.session.document;
    let record = doc.block_records.get("Panel").unwrap();
    let Some(EntityType::Line(member)) = doc.entities_in_block("Panel").find(|e| matches!(e, EntityType::Line(_))) else {
        panic!("the line is in the block")
    };
    // An insert at (10, 0) draws a member at insert + member - base point.
    assert_eq!(10.0 + member.start.x - record.base_point.x, 10.0);
}

#[test]
fn cmdactive_lastpoint_and_arc_pause_loop() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;

    let mut host = HostSession::new(&mut app, 0);
    assert_eq!(host.system_variable("CMDACTIVE"), Some(HostSettingValue::Number(0.0)));
    assert_eq!(host.system_variable("LASTPOINT"), Some(HostSettingValue::Text("0,0,0".into())));
    assert_eq!(host.system_variable("WORLDUCS"), Some(HostSettingValue::Number(1.0)));
    assert_eq!(host.system_variable("UCSORG"), Some(HostSettingValue::Text("0,0,0".into())));
    assert_eq!(host.system_variable("UCSXDIR"), Some(HostSettingValue::Text("1,0,0".into())));
    assert_eq!(host.system_variable("UCSYDIR"), Some(HostSettingValue::Text("0,1,0".into())));

    // Classic LISP interactive pattern:
    // (command "_.arc") (while (= 1 (logand 1 (getvar 'cmdactive))) (command "\\"))
    assert!(host.execute_command("_.arc"));
    assert_eq!(host.system_variable("CMDACTIVE"), Some(HostSettingValue::Number(1.0)));

    for (idx, pt) in [(1, "0,0"), (2, "5,5"), (3, "10,0")] {
        {
            let mut host = HostSession::new(&mut app, 0);
            assert_eq!(host.system_variable("CMDACTIVE"), Some(HostSettingValue::Number(1.0)));
            assert!(host.execute_command("\\"));
            assert!(host.execute_command(&format!("_AFTERPAUSE _LSPRESUME {idx}")));
        }
        assert!(app.tabs[0].after_pause.is_some());
        let task = app.feed_active_cmd(pt);
        let _ = app.drive_headless_task(task);
        assert!(app.tabs[0].after_pause.is_none());
    }

    let host = HostSession::new(&mut app, 0);
    assert_eq!(host.system_variable("CMDACTIVE"), Some(HostSettingValue::Number(0.0)));
    assert_eq!(host.system_variable("LASTPOINT"), Some(HostSettingValue::Text("10,0,0".into())));
    assert!(
        host.document()
            .entities()
            .any(|e| matches!(e, EntityType::Arc(_))),
        "ARC command should have committed an Arc entity"
    );
}

#[test]
fn lastpoint_and_ucs_sysvars_follow_active_ucs() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;

    // Set a shifted and 90-degree Z-rotated UCS: origin (10, 20, 0), X = (0, 1, 0), Y = (-1, 0, 0).
    let mut ucs = document::tables::Ucs::new("CUSTOM");
    ucs.origin = document::types::Vector3::new(10.0, 20.0, 0.0);
    ucs.x_axis = document::types::Vector3::new(0.0, 1.0, 0.0);
    ucs.y_axis = document::types::Vector3::new(-1.0, 0.0, 0.0);
    app.tabs[0].active_ucs = Some(ucs);

    let mut host = HostSession::new(&mut app, 0);
    assert_eq!(host.system_variable("WORLDUCS"), Some(HostSettingValue::Number(0.0)));
    assert_eq!(host.system_variable("UCSORG"), Some(HostSettingValue::Text("10,20,0".into())));
    assert_eq!(host.system_variable("UCSXDIR"), Some(HostSettingValue::Text("0,1,0".into())));
    assert_eq!(host.system_variable("UCSYDIR"), Some(HostSettingValue::Text("-1,0,0".into())));

    // Setting LASTPOINT in UCS stores WCS internally and reads back in UCS.
    assert_eq!(
        host.set_system_variable("LASTPOINT", HostSettingValue::Text("3,4,0".into())),
        Ok(HostSettingValue::Text("3,4,0".into()))
    );
    assert_eq!(host.system_variable("LASTPOINT"), Some(HostSettingValue::Text("3,4,0".into())));
    let wcs = host.app.last_entered_point(0).expect("last_entered_point stored");
    assert!((wcs - glam::DVec3::new(6.0, 23.0, 0.0)).length() < 1e-9, "got {wcs:?}");
}
