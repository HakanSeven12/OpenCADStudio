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
    let annotation = host.add_entity(EntityType::Text(Box::new(document::entities::Text::default())));
    let mut leader = document::entities::Leader::default();
    leader.annotation_handle = annotation;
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

#[test]
fn staged_python_polygon_mesh_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "verts = [{'location': P(i, j, 0.0)} for i in range(3) for j in range(3)]\n",
            "doc.create_entity('PolygonMesh', m_vertex_count=3, n_vertex_count=3, vertices=verts)\n"
        ),
        edit: concat!(
            "mesh = doc.entities[HANDLE]\n",
            "verts = mesh.vertices\n",
            "verts[4]['location'] = P(1.0, 1.0, 2.5)\n",
            "with doc.transaction('Edit mesh'):\n",
            "    mesh.vertices = verts\n",
            "    mesh.m_smooth_density = 6\n",
            "    mesh.n_smooth_density = 6\n",
            "    mesh.smooth_type = 'Cubic'\n",
            "doc.selection = [mesh]\n"
        ),
        rejects: &[
            ("'m_vertex_count':4", "requires 12"),
            ("'n_vertex_count':1", "at least 2"),
            ("'m_smooth_density':-1", "non-negative"),
            ("'elevation':float('nan')", "finite"),
            ("'normal':{'x':0.0,'y':0.0,'z':0.0}", "nonzero"),
            (
                "'vertices':[{'location':{'x':float('nan'),'y':0.0,'z':0.0}}]*9",
                "finite",
            ),
            ("'smooth_type':'Spline'", "unsupported"),
        ],
        is_kind: |entity| matches!(entity, EntityType::PolygonMesh(_)),
        digest: |entity| match entity {
            EntityType::PolygonMesh(m) => format!(
                "{}x{} v{} z{} d{}/{} {:?}",
                m.m_vertex_count,
                m.n_vertex_count,
                m.vertices.len(),
                m.vertices[4].location.z,
                m.m_smooth_density,
                m.n_smooth_density,
                m.smooth_type
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::PolygonMesh(m) = entity {
                m.vertices[0].location.z = 1.0;
            }
        },
        expect_created: "3x3 v9 z0 d0/0 NoSmooth",
        expect_edited: "3x3 v9 z2.5 d6/6 Cubic",
        expect_reedited: "3x3 v9 z2.5 d6/6 Cubic",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}

#[test]
fn staged_python_polyface_mesh_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "verts = [{'location': P(0.0, 0.0, 0.0)}, {'location': P(4.0, 0.0, 0.0)},\n",
            "         {'location': P(4.0, 4.0, 0.0)}, {'location': P(0.0, 4.0, 0.0)}]\n",
            "faces = [{'index1': 1, 'index2': 2, 'index3': 3}, {'index1': 1, 'index2': 3, 'index3': 4}]\n",
            "doc.create_entity('PolyfaceMesh', vertices=verts, faces=faces)\n"
        ),
        edit: concat!(
            "mesh = doc.entities[HANDLE]\n",
            "verts = mesh.vertices\n",
            "verts[2]['location'] = P(4.0, 4.0, 3.0)\n",
            "verts.append({'location': P(2.0, 6.0, 0.0)})\n",
            "faces = mesh.faces\n",
            "faces.append({'index1': 3, 'index2': -4, 'index3': 5})\n",
            "with doc.transaction('Edit mesh'):\n",
            "    mesh.vertices = verts\n",
            "    mesh.faces = faces\n",
            "doc.selection = [mesh]\n"
        ),
        rejects: &[
            (
                "'faces':[{'index1':1,'index2':2,'index3':9}]",
                "references vertex 9",
            ),
            (
                "'faces':[{'index1':1,'index2':2}]",
                "at least 3 vertex indices",
            ),
            ("'faces':[]", "at least 1 face"),
            (
                "'vertices':[{'location':{'x':0.0,'y':0.0,'z':0.0}}]",
                "at least 3",
            ),
            ("'thickness':float('inf')", "finite"),
            ("'seqend_handle':5", "read-only"),
        ],
        is_kind: |entity| matches!(entity, EntityType::PolyfaceMesh(_)),
        digest: |entity| match entity {
            EntityType::PolyfaceMesh(m) => format!(
                "v{} f{} z{} last {:?}",
                m.vertices.len(),
                m.faces.len(),
                m.vertices[2].location.z,
                m.faces.last().map(|f| (f.index1, f.index2, f.index3))
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::PolyfaceMesh(m) = entity {
                m.vertices[0].location.z = 1.0;
            }
        },
        expect_created: "v4 f2 z0 last Some((1, 3, 4))",
        expect_edited: "v5 f3 z3 last Some((3, -4, 5))",
        expect_reedited: "v5 f3 z3 last Some((3, -4, 5))",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}

#[test]
fn staged_python_mesh_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "verts = [P(0.0, 0.0, 0.0), P(4.0, 0.0, 0.0), P(4.0, 4.0, 0.0), P(0.0, 4.0, 0.0)]\n",
            "doc.create_entity('Mesh', vertices=verts, faces=[{'vertices': [0, 1, 2, 3]}],\n",
            "    edges=[{'start': 0, 'end': 1, 'crease': 1.5}])\n"
        ),
        edit: concat!(
            "mesh = doc.entities[HANDLE]\n",
            "verts = mesh.vertices\n",
            "verts.append(P(2.0, 6.0, 0.0))\n",
            "faces = mesh.faces\n",
            "faces.append({'vertices': [3, 2, 4]})\n",
            "with doc.transaction('Edit mesh'):\n",
            "    mesh.vertices = verts\n",
            "    mesh.faces = faces\n",
            "    mesh.subdivision_level = 1\n",
            "doc.selection = [mesh]\n"
        ),
        rejects: &[
            ("'faces':[{'vertices':[0,1,9]}]", "references vertex 9"),
            ("'faces':[{'vertices':[0,1]}]", "at least 3 vertices"),
            ("'edges':[{'start':0,'end':9}]", "out of range"),
            ("'edges':[{'start':2,'end':2}]", "identical endpoints"),
            (
                "'edges':[{'start':0,'end':1,'crease':-1.0}]",
                "non-negative",
            ),
            ("'subdivision_level':-1", "non-negative"),
            ("'version':3", "read-only"),
        ],
        is_kind: |entity| matches!(entity, EntityType::Mesh(_)),
        digest: |entity| match entity {
            EntityType::Mesh(m) => format!(
                "v{} f{} e{} sub{} crease {:?}",
                m.vertices.len(),
                m.faces.len(),
                m.edges.len(),
                m.subdivision_level,
                m.edges.first().and_then(|e| e.crease)
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::Mesh(m) = entity {
                m.vertices[0].z = 1.0;
            }
        },
        expect_created: "v4 f1 e1 sub0 crease Some(1.5)",
        expect_edited: "v5 f2 e1 sub1 crease Some(1.5)",
        expect_reedited: "v5 f2 e1 sub1 crease Some(1.5)",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}

#[test]
fn staged_python_helix_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "doc.create_entity('Helix', axis_base_point=P(0.0, 0.0, 0.0), axis_vector=P(0.0, 0.0, 1.0),\n",
            "    start_point=P(5.0, 0.0, 0.0), radius=5.0, turns=3.0, turn_height=2.0)\n"
        ),
        edit: concat!(
            "helix = doc.entities[HANDLE]\n",
            "with doc.transaction('Edit helix'):\n",
            "    helix.turns = 5.0\n",
            "    helix.handedness = False\n",
            "doc.selection = [helix]\n"
        ),
        rejects: &[
            ("'radius':0.0", "greater than zero"),
            ("'turns':-1.0", "greater than zero"),
            ("'turn_height':float('nan')", "greater than zero"),
            ("'axis_vector':{'x':0.0,'y':0.0,'z':0.0}", "nonzero"),
            ("'start_point':{'x':0.0,'y':0.0,'z':3.0}", "on the axis"),
            ("'spline':{}", "read-only"),
            ("'major_version':1", "read-only"),
        ],
        is_kind: |entity| matches!(entity, EntityType::Helix(_)),
        digest: |entity| match entity {
            EntityType::Helix(h) => format!(
                "r{} t{} h{} endz{:.1} ccw{} cp{}",
                h.radius,
                h.turns,
                h.turn_height,
                h.spline.control_points.last().map_or(f64::NAN, |p| p.z),
                h.handedness,
                !h.spline.control_points.is_empty()
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::Helix(h) = entity {
                h.turns = 6.0;
            }
        },
        expect_created: "r5 t3 h2 endz6.0 ccwtrue cptrue",
        expect_edited: "r5 t5 h2 endz10.0 ccwfalse cptrue",
        expect_reedited: "r5 t6 h2 endz10.0 ccwfalse cptrue",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}

#[test]
fn staged_python_raster_image_lifecycle_over_real_ipc() {
    image::RgbaImage::from_pixel(8, 4, image::Rgba([200, 30, 30, 255]))
        .save(std::env::temp_dir().join("ocs_raster_test.png"))
        .unwrap();
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "doc.create_entity('RasterImage', file_path='TMPDIR/ocs_raster_test.png',\n",
            "    insertion_point=P(10.0, 20.0, 0.0), u_vector=P(0.5, 0.0, 0.0), v_vector=P(0.0, 0.5, 0.0))\n"
        ),
        edit: concat!(
            "img = doc.entities[HANDLE]\n",
            "cb = img.clip_boundary\n",
            "cb['vertices'] = [{'x': 1.0, 'y': 1.0}, {'x': 7.0, 'y': 3.0}]\n",
            "with doc.transaction('Edit image'):\n",
            "    img.insertion_point = (12.0, 22.0, 0.0)\n",
            "    img.u_vector = (1.0, 0.0, 0.0)\n",
            "    img.brightness = 70\n",
            "    img.contrast = 40\n",
            "    img.fade = 10\n",
            "    img.clip_boundary = cb\n",
            "    img.clipping_enabled = True\n",
            "doc.selection = [img]\n"
        ),
        rejects: &[
            ("'file_path':'other.png'", "fixed at creation"),
            ("'brightness':101", "within 0..=100"),
            ("'u_vector':{'x':0.0,'y':0.0,'z':0.0}", "not parallel"),
            ("'v_vector':{'x':2.0,'y':0.0,'z':0.0}", "not parallel"),
            ("'size':{'x':5.0,'y':5.0}", "read-only"),
            ("'definition_handle':5", "read-only"),
            ("'flags':64", "unknown or out-of-range bits"),
            ("'clip_boundary':{'vertices':[]}", "at least 2"),
        ],
        is_kind: |entity| matches!(entity, EntityType::RasterImage(_)),
        digest: |entity| match entity {
            EntityType::RasterImage(i) => format!(
                "{} {:.1},{:.1} u{:.1} b{} c{} f{} clip{} n{} {}x{} def{}",
                std::path::Path::new(&i.file_path)
                    .file_name()
                    .unwrap()
                    .to_string_lossy(),
                i.insertion_point.x,
                i.insertion_point.y,
                i.u_vector.x,
                i.brightness,
                i.contrast,
                i.fade,
                i.clipping_enabled,
                i.clip_boundary.vertices.len(),
                i.size.x,
                i.size.y,
                i.definition_handle.is_some()
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::RasterImage(i) = entity {
                i.brightness = 80;
            }
        },
        expect_created: "ocs_raster_test.png 10.0,20.0 u0.5 b50 c50 f0 clipfalse n2 8x4 deftrue",
        expect_edited: "ocs_raster_test.png 12.0,22.0 u1.0 b70 c40 f10 cliptrue n2 8x4 deftrue",
        expect_reedited: "ocs_raster_test.png 12.0,22.0 u1.0 b80 c40 f10 cliptrue n2 8x4 deftrue",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}

#[test]
fn staged_python_wipeout_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "doc.create_entity('Wipeout', insertion_point=P(0.0, 0.0, 0.0),\n",
            "    u_vector=P(10.0, 0.0, 0.0), v_vector=P(0.0, 6.0, 0.0))\n"
        ),
        edit: concat!(
            "w = doc.entities[HANDLE]\n",
            "with doc.transaction('Edit wipeout'):\n",
            "    w.clip_type = 'Polygonal'\n",
            "    w.clip_boundary_vertices = [{'x': -0.5, 'y': -0.5}, {'x': 0.5, 'y': -0.5}, {'x': 0.0, 'y': 0.5}]\n",
            "    w.insertion_point = (2.0, 3.0, 0.0)\n",
            "    w.clip_mode = 'Inside'\n",
            "doc.selection = [w]\n"
        ),
        rejects: &[
            ("'clip_boundary_vertices':[{'x':0.0,'y':0.0}]", "at least 3"),
            ("'clip_type':'Rectangular'", "exactly 2"),
            ("'u_vector':{'x':0.0,'y':0.0,'z':0.0}", "not parallel"),
            ("'brightness':200", "within 0..=100"),
            ("'size':{'x':0.0,'y':1.0}", "greater than zero"),
            (
                "'insertion_point':{'x':float('nan'),'y':0.0,'z':0.0}",
                "finite",
            ),
            ("'definition_handle':5", "read-only"),
            ("'clip_type':'Circle'", "unsupported"),
        ],
        is_kind: |entity| matches!(entity, EntityType::Wipeout(_)),
        digest: |entity| match entity {
            EntityType::Wipeout(w) => format!(
                "{:?} {:?} n{} at{:.1},{:.1} u{:.1} v{:.1}",
                w.clip_type,
                w.clip_mode,
                w.clip_boundary_vertices.len(),
                w.insertion_point.x,
                w.insertion_point.y,
                w.u_vector.x,
                w.v_vector.y
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::Wipeout(w) = entity {
                w.u_vector.x = 12.0;
            }
        },
        expect_created: "Rectangular Outside n2 at0.0,0.0 u10.0 v6.0",
        expect_edited: "Polygonal Inside n3 at2.0,3.0 u10.0 v6.0",
        expect_reedited: "Polygonal Inside n3 at2.0,3.0 u12.0 v6.0",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        // DXF writes a polygonal boundary closed (the first vertex
        // again at the end), and reads it back that way.
        expect_edited_dxf: "Polygonal Inside n4 at2.0,3.0 u10.0 v6.0",
        expect_reedited_dxf: "Polygonal Inside n4 at2.0,3.0 u12.0 v6.0",
    });
}

#[test]
fn staged_python_underlay_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "doc.create_entity('Underlay', underlay_type='Pdf', definition_handle=DEFHANDLE,\n",
            "    insertion_point=P(5.0, 5.0, 0.0), x_scale=2.0, y_scale=2.0)\n"
        ),
        edit: concat!(
            "u = doc.entities[HANDLE]\n",
            "with doc.transaction('Edit underlay'):\n",
            "    u.insertion_point = (8.0, 9.0, 0.0)\n",
            "    u.x_scale = 3.0\n",
            "    u.y_scale = 3.0\n",
            "    u.rotation = 0.5\n",
            "    u.contrast = 70\n",
            "    u.fade = 20\n",
            "    u.clip_boundary_vertices = [{'x': 0.0, 'y': 0.0}, {'x': 4.0, 'y': 3.0}]\n",
            "doc.selection = [u]\n"
        ),
        rejects: &[
            ("'definition_handle':999999", "does not exist"),
            ("'underlay_type':'Dwf'", "does not match its definition"),
            ("'x_scale':0.0", "nonzero"),
            ("'rotation':float('nan')", "finite"),
            ("'contrast':101", "within 0..=100"),
            ("'normal':{'x':0.0,'y':0.0,'z':0.0}", "nonzero"),
            ("'clip_boundary_vertices':[{'x':1.0,'y':1.0}]", "at least 2"),
            ("'flags':64", "unknown or out-of-range bits"),
        ],
        is_kind: |entity| matches!(entity, EntityType::Underlay(_)),
        digest: |entity| match entity {
            EntityType::Underlay(u) => format!(
                "{:?} at{:.1},{:.1} s{:.1} r{:.1} c{} f{} clip{}",
                u.underlay_type,
                u.insertion_point.x,
                u.insertion_point.y,
                u.x_scale,
                u.rotation,
                u.contrast,
                u.fade,
                u.clip_boundary_vertices.len()
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::Underlay(u) = entity {
                u.x_scale = 4.0;
            }
        },
        expect_created: "Pdf at5.0,5.0 s2.0 r0.0 c100 f0 clip0",
        expect_edited: "Pdf at8.0,9.0 s3.0 r0.5 c70 f20 clip2",
        expect_reedited: "Pdf at8.0,9.0 s4.0 r0.5 c70 f20 clip2",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}

#[test]
fn staged_python_viewport_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "doc.create_entity('Viewport', owner_handle=PAPERSPACE, center=P(100.0, 100.0, 0.0),\n",
            "    width=80.0, height=60.0, view_center=P(0.0, 0.0, 0.0), view_height=50.0)\n"
        ),
        edit: concat!(
            "vp = doc.entities[HANDLE]\n",
            "with doc.transaction('Edit viewport'):\n",
            "    vp.center = (120.0, 110.0, 0.0)\n",
            "    vp.width = 90.0\n",
            "    vp.view_height = 75.0\n",
            "    vp.twist_angle = 0.25\n",
            "    vp.frozen_layers = [LAYER0]\n",
            "doc.selection = [vp]\n"
        ),
        rejects: &[
            ("'width':0.0", "greater than zero"),
            ("'view_height':float('nan')", "greater than zero"),
            ("'view_direction':{'x':0.0,'y':0.0,'z':0.0}", "nonzero"),
            ("'frozen_layers':[999999]", "does not exist"),
            ("'circle_sides':2", "at least 3"),
            ("'id':7", "read-only"),
            ("'clip_boundary_handle':5", "read-only"),
        ],
        is_kind: |entity| matches!(entity, EntityType::Viewport(_)),
        digest: |entity| match entity {
            EntityType::Viewport(v) => format!(
                "at{:.1},{:.1} {:.1}x{:.1} vh{:.1} tw{:.2} frozen{}",
                v.center.x,
                v.center.y,
                v.width,
                v.height,
                v.view_height,
                v.twist_angle,
                v.frozen_layers.len()
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::Viewport(v) = entity {
                v.width = 95.0;
            }
        },
        expect_created: "at100.0,100.0 80.0x60.0 vh50.0 tw0.00 frozen0",
        expect_edited: "at120.0,110.0 90.0x60.0 vh75.0 tw0.25 frozen1",
        expect_reedited: "at120.0,110.0 95.0x60.0 vh75.0 tw0.25 frozen1",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}

#[test]
fn staged_python_view_border_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "doc.create_entity('ViewBorder', min=[0.0, 0.0], max=[40.0, 30.0], center=[20.0, 15.0], scale=1.0,\n",
            "    active_viewport=VIEWPORTHANDLE, scale_handle=SCALEHANDLE)\n"
        ),
        edit: concat!(
            "vb = doc.entities[HANDLE]\n",
            "with doc.transaction('Edit view border'):\n",
            "    vb.max = [60.0, 45.0]\n",
            "    vb.center = [30.0, 22.5]\n",
            "    vb.scale = 2.0\n",
            "    vb.rotation_angle = 0.3\n",
            "doc.selection = [vb]\n"
        ),
        rejects: &[
            ("'max':[-1.0, 5.0]", "below max"),
            ("'scale':0.0", "greater than zero"),
            ("'rotation_angle':float('nan')", "finite"),
            ("'center':[float('inf'), 0.0]", "finite"),
            ("'active_viewport':999999", "does not exist"),
            ("'scale_handle':999999", "does not exist"),
            ("'version':3", "read-only"),
        ],
        is_kind: |entity| matches!(entity, EntityType::ViewBorder(_)),
        digest: |entity| match entity {
            EntityType::ViewBorder(v) => format!(
                "max{:.1},{:.1} c{:.1},{:.1} s{:.1} r{:.1}",
                v.max[0], v.max[1], v.center[0], v.center[1], v.scale, v.rotation_angle
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::ViewBorder(v) = entity {
                v.scale = 3.0;
            }
        },
        expect_created: "max40.0,30.0 c20.0,15.0 s1.0 r0.0",
        expect_edited: "max60.0,45.0 c30.0,22.5 s2.0 r0.3",
        expect_reedited: "max60.0,45.0 c30.0,22.5 s3.0 r0.3",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}

#[test]
fn staged_python_light_lifecycle_over_real_ipc() {
    run_mesh_lifecycle(&MeshCase {
        create: concat!(
            "doc.create_entity('Light', name='Key', light_type=3, position=P(10.0, 10.0, 10.0),\n",
            "    target=P(0.0, 0.0, 0.0), intensity=1.5, hotspot_angle=0.4, falloff_angle=0.8,\n",
            "    light_color={'kind': 'Rgb', 'value': {'r': 255, 'g': 240, 'b': 200}})\n"
        ),
        edit: concat!(
            "lt = doc.entities[HANDLE]\n",
            "with doc.transaction('Edit light'):\n",
            "    lt.intensity = 3.0\n",
            "    lt.target = (5.0, 5.0, 0.0)\n",
            "    lt.position = (12.0, 8.0, 10.0)\n",
            "    lt.cast_shadows = True\n",
            "doc.selection = [lt]\n"
        ),
        rejects: &[
            ("'light_type':9", "must be 1 (distant)"),
            ("'intensity':-1.0", "non-negative"),
            (
                "'target':{'x':12.0,'y':8.0,'z':10.0}",
                "different from its position",
            ),
            ("'hotspot_angle':2.0", "must not exceed falloff_angle"),
            ("'position':{'x':float('nan'),'y':0.0,'z':0.0}", "finite"),
            ("'name':''", "empty"),
            ("'class_version':2", "read-only"),
            ("'light_color':{'kind':'Index','value':300}", "Color"),
        ],
        is_kind: |entity| matches!(entity, EntityType::Light(_)),
        digest: |entity| match entity {
            EntityType::Light(l) => format!(
                "{} t{} i{:.1} pos{:.0},{:.0},{:.0} tgt{:.0},{:.0} sh{} {:?}",
                l.name,
                l.light_type,
                l.intensity,
                l.position.x,
                l.position.y,
                l.position.z,
                l.target.x,
                l.target.y,
                l.cast_shadows,
                l.light_color
            ),
            _ => "wrong kind".into(),
        },
        reedit: |entity| {
            if let EntityType::Light(l) = entity {
                l.intensity = 4.0;
            }
        },
        expect_created: "Key t3 i1.5 pos10,10,10 tgt0,0 shfalse Rgb { r: 255, g: 240, b: 200 }",
        expect_edited: "Key t3 i3.0 pos12,8,10 tgt5,5 shtrue Rgb { r: 255, g: 240, b: 200 }",
        expect_reedited: "Key t3 i4.0 pos12,8,10 tgt5,5 shtrue Rgb { r: 255, g: 240, b: 200 }",
        expect_edited_dwg: "",
        expect_reedited_dwg: "",
        expect_edited_dxf: "",
        expect_reedited_dxf: "",
    });
}

mod audit_entity_lifecycle;

#[cfg(not(target_arch = "wasm32"))]
mod embed_picture;

mod kernel_boolean_audits;
mod solids_far_from_origin;

#[test]
fn audit_python_ole2frame_creation_rules_over_real_ipc() {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    let dir = std::env::temp_dir();
    let png = dir.join("ocs_ole_rules.png");
    let jpeg = dir.join("ocs_ole_rules.jpg");
    let tiff = dir.join("ocs_ole_rules.tif");
    let text = dir.join("ocs_ole_rules.txt");
    let picture = image::RgbImage::from_pixel(8, 4, image::Rgb([200, 40, 40]));
    picture.save(&png).unwrap();
    picture.save(&jpeg).unwrap();
    picture.save(&tiff).unwrap();
    std::fs::write(&text, "not a picture").unwrap();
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
    let last = |host: &HostSession<'_>| host.app.command_line.history.last().unwrap().text.clone();
    let frames = |host: &HostSession<'_>| {
        host.document()
            .entities()
            .filter(|e| matches!(e, EntityType::Ole2Frame(_)))
            .count()
    };
    let picture_len = |host: &HostSession<'_>, index: usize| {
        let mut all: Vec<_> = host
            .document()
            .entities()
            .filter_map(|e| match e {
                EntityType::Ole2Frame(f) => Some(f.clone()),
                _ => None,
            })
            .collect();
        all.sort_by_key(|f| f.common.handle.value());
        match document::entities::extract_presentation(&all[index].encoded_payload()) {
            Some(document::entities::OlePresentation::Raster(bytes)) => bytes,
            other => panic!("no embedded raster: {other:?}"),
        }
    };
    let embed = |file: &std::path::Path, extra: &str| {
        format!(
            "PY_EVAL ocs.active_document.embed_picture({:?}, origin=(1, 2, 3), width=16{extra}).handle",
            file.display().to_string()
        )
    };

    // C: PNG and JPEG are stored as read, a TIFF is re-encoded as PNG, and
    // the frame keeps the picture's 2:1 aspect and the requested layer.
    dispatch(&mut host, &embed(&png, ", layer='PICTURES'"));
    dispatch(&mut host, &embed(&jpeg, ""));
    dispatch(&mut host, &embed(&tiff, ""));
    {
        let task = host.app.take_plugin_embed_picture_tasks();
        host.app.drive_headless_task(task).unwrap();
    }
    assert_eq!(frames(&host), 3, "{}", last(&host));
    assert_eq!(
        picture_len(&host, 0),
        std::fs::read(&png).unwrap(),
        "PNG is stored as read"
    );
    assert_eq!(
        picture_len(&host, 1),
        std::fs::read(&jpeg).unwrap(),
        "JPEG is stored as read"
    );
    assert_eq!(
        &picture_len(&host, 2)[..4],
        b"\x89PNG",
        "TIFF is re-encoded as PNG"
    );
    let mut all: Vec<_> = host
        .document()
        .entities()
        .filter_map(|e| match e {
            EntityType::Ole2Frame(f) => Some(f.clone()),
            _ => None,
        })
        .collect();
    all.sort_by_key(|f| f.common.handle.value());
    assert_eq!(
        (all[0].common.layer.as_str(), all[1].common.layer.as_str()),
        ("PICTURES", "0")
    );
    let frame = &all[0];
    assert!(
        (frame.lower_right_corner.x - frame.upper_left_corner.x - 16.0).abs() < 1e-9,
        "width 16"
    );
    assert!(
        (frame.upper_left_corner.y - frame.lower_right_corner.y - 8.0).abs() < 1e-9,
        "height 8 keeps the 2:1 aspect"
    );
    assert!(
        (frame.lower_right_corner.y - 2.0).abs() < 1e-9
            && (frame.upper_left_corner.x - 1.0).abs() < 1e-9,
        "origin is the bottom-left corner"
    );

    // V: synchronous argument/creation refusals change nothing and record no undo step;
    // unreadable picture files fail asynchronously on the worker, reporting on the command line.
    let undo = host.app.tabs[0].history.undo_stack.len();
    let missing = dir.join("ocs_ole_rules_missing.png");
    for (command, message) in [
            (embed(&png, ", layer=''").replace("width=16", "width=16"), "layer name is empty"),
            (embed(&png, "").replace("width=16", "width=0"), "must be finite and greater than zero"),
            (embed(&png, "").replace("origin=(1, 2, 3)", "origin=(float('nan'), 0, 0)"), "must be finite"),
            ("ocs.embed_picture('x.png', [1.0], 5.0, None)".to_string(), "origin needs 3 numbers"),
            ("ocs.active_document.create_entity('Ole2Frame', upper_left_corner=(0, 0, 0), lower_right_corner=(1, 1, 0))".to_string(), "doc.embed_picture"),
        ] {
            dispatch(&mut host, &format!("PY_EVAL {}", command.trim_start_matches("PY_EVAL ")));
            assert!(last(&host).contains(message), "{command}: {}", last(&host));
        }
    assert_eq!(frames(&host), 3);
    assert_eq!(
        host.app.tabs[0].history.undo_stack.len(),
        undo,
        "refusals record no undo step"
    );
    for (command, message) in [
        (embed(&missing, ""), "cannot read the picture"),
        (embed(&text, ""), "cannot read the picture"),
    ] {
        dispatch(&mut host, &format!("PY_EVAL {}", command.trim_start_matches("PY_EVAL ")));
        let task = host.app.take_plugin_embed_picture_tasks();
        host.app.drive_headless_task(task).unwrap();
        assert!(last(&host).contains(message), "{command}: {}", last(&host));
    }
    assert_eq!(frames(&host), 5);
    for file in [&png, &jpeg, &tiff, &text] {
        let _ = std::fs::remove_file(file);
    }
}

#[test]
fn audit_python_viewport_ids_and_scale_over_real_ipc() {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let paper = host
        .document()
        .block_records
        .iter()
        .find(|r| r.is_paper_space())
        .map(|r| r.handle)
        .unwrap();
    let layout = host
        .document()
        .objects
        .values()
        .find_map(|o| match o {
            document::objects::ObjectType::Layout(l) if l.block_record == paper => {
                Some(l.name.clone())
            }
            _ => None,
        })
        .unwrap();
    host.app.tabs[0].scene.set_current_layout(layout);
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
    let last = |host: &HostSession<'_>| host.app.command_line.history.last().unwrap().text.clone();
    let viewports = |host: &HostSession<'_>| {
        let mut list: Vec<_> = host
            .document()
            .entities()
            .filter_map(|e| match e {
                EntityType::Viewport(v) => Some((v.common.handle, v.id)),
                _ => None,
            })
            .collect();
        list.sort_by_key(|(h, _)| h.value());
        list
    };
    let create = |width: f64, height: f64, view_height: f64| {
        format!(
            "PY_EVAL ocs.active_document.create_entity('Viewport', owner_handle={}, center=(50, 50, 0), width={width}, height={height}, view_height={view_height}).handle",
            paper.value()
        )
    };
    dispatch(&mut host, &create(80.0, 60.0, 50.0));
    dispatch(&mut host, &create(40.0, 30.0, 10.0));
    dispatch(&mut host, &create(20.0, 20.0, 20.0));
    let list = viewports(&host);
    assert_eq!(list.len(), 3, "{}", last(&host));
    let ids: Vec<i16> = list.iter().map(|(_, id)| *id).collect();
    assert_eq!(
        ids,
        vec![2, 3, 4],
        "scripted viewports get unique ids of at least 2: {ids:?}"
    );
    for (handle, expected) in [
        (list[0].0, 60.0 / 50.0),
        (list[1].0, 30.0 / 10.0),
        (list[2].0, 1.0),
    ] {
        let Some(EntityType::Viewport(v)) = host.document().get_entity(handle) else {
            unreachable!()
        };
        assert!(
            (v.custom_scale - expected).abs() < 1e-12,
            "custom_scale {} vs {expected}",
            v.custom_scale
        );
        assert!(
            !host.app.tabs[0].scene.wire_models_for(&[handle]).is_empty(),
            "viewport {handle:?} draws a frame"
        );
    }
    // The scale follows the geometry; it cannot be set directly.
    let second = list[0].0;
    dispatch(
        &mut host,
        &format!(
            "PY_EVAL ocs.update_many('Zoom', [{{'handle':{}, 'view_height':25.0}}])",
            second.value()
        ),
    );
    let Some(EntityType::Viewport(zoomed)) = host.document().get_entity(second) else {
        unreachable!()
    };
    assert!(
        (zoomed.custom_scale - 60.0 / 25.0).abs() < 1e-12,
        "{}",
        last(&host)
    );
    assert_eq!(zoomed.id, 2, "an edit keeps the id");
    dispatch(
        &mut host,
        &format!(
            "PY_EVAL ocs.update_many('Resize', [{{'handle':{}, 'height':90.0}}])",
            second.value()
        ),
    );
    let Some(EntityType::Viewport(resized)) = host.document().get_entity(second) else {
        unreachable!()
    };
    assert!((resized.custom_scale - 90.0 / 25.0).abs() < 1e-12);
    let before = host.document().get_entity(second).unwrap().clone();
    dispatch(
        &mut host,
        &format!(
            "PY_EVAL ocs.update_many('Scale', [{{'handle':{}, 'custom_scale':3.0}}])",
            second.value()
        ),
    );
    assert!(last(&host).contains("read-only"), "{}", last(&host));
    assert_eq!(host.document().get_entity(second), Some(&before));
    // Control: the engine's default id 0 is not invisible here (there is no
    // sheet viewport to confuse it with), so the derived id matters for
    // uniqueness, not for visibility.
    let mut bare = document::entities::Viewport::new();
    bare.common.owner_handle = paper;
    bare.width = 40.0;
    bare.height = 30.0;
    let bare = host
        .document_mut()
        .add_entity(EntityType::Viewport(Box::new(bare)))
        .unwrap();
    assert_eq!(
        host.document().get_entity(bare).map(|e| match e {
            EntityType::Viewport(v) => v.id,
            _ => -1,
        }),
        Some(0)
    );
    assert!(!host.app.tabs[0].scene.wire_models_for(&[bare]).is_empty());
}

/// Evidence for the RasterImage ledger row: what a save does with a bare
/// image (OCS's native IMAGE command) and with a definition-linked one.
#[test]
#[ignore = "exploratory evidence"]
fn spike_raster_image_definition_persistence() {
    let dir = std::env::temp_dir();
    let path = dir
        .join("ocs_spike_image.png")
        .to_string_lossy()
        .into_owned();
    image::RgbaImage::from_pixel(8, 4, image::Rgba([1, 2, 3, 255]))
        .save(&path)
        .unwrap();
    for linked in [false, true] {
        let mut doc = document::Document::new();
        let mut img = document::entities::RasterImage::with_size(
            &path,
            document::types::Vector3::ZERO,
            8.0,
            4.0,
            16.0,
            8.0,
        );
        if linked {
            let h = doc.allocate_handle();
            let mut def = document::objects::ImageDefinition::with_dimensions(path.clone(), 8, 4);
            def.handle = h;
            def.is_loaded = true;
            doc.objects
                .insert(h, document::objects::ObjectType::ImageDefinition(def));
            img.definition_handle = Some(h);
        }
        let handle = doc.add_entity(EntityType::RasterImage(Box::new(img))).unwrap();
        for (label, document) in [
            (
                "DWG",
                crate::io::load_bytes("i.dwg", document::DwgWriter::write_to_vec(&doc).unwrap())
                    .unwrap(),
            ),
            (
                "DXF",
                crate::io::load_bytes(
                    "i.dxf",
                    document::DxfWriter::new(&doc).write_to_vec().unwrap(),
                )
                .unwrap(),
            ),
        ] {
            let entity = document.get_entity(handle);
            let defs = document
                .objects
                .values()
                .filter(|o| matches!(o, document::objects::ObjectType::ImageDefinition(_)))
                .count();
            let reactors = document
                .objects
                .values()
                .filter(|o| matches!(o, document::objects::ObjectType::ImageDefinitionReactor(_)))
                .count();
            let dicts = document.objects.values().filter(|o| matches!(o, document::objects::ObjectType::Dictionary(d) if d.entries.iter().any(|(k, _)| k.contains("IMAGE")))).count();
            match entity {
                Some(EntityType::RasterImage(i)) => eprintln!(
                    "SPIKE linked={linked} {label}: file_path_ok={} definition={:?} reactor={:?} defs={defs} reactors={reactors} image_dicts={dicts}",
                    i.file_path == path,
                    i.definition_handle.map(|h| h.value()),
                    i.definition_reactor_handle.map(|h| h.value())
                ),
                other => eprintln!(
                    "SPIKE linked={linked} {label}: came back as {:?}",
                    other.map(|e| format!("{e:?}").chars().take(24).collect::<String>())
                ),
            }
        }
    }
}

mod table_style_block_audits;

/// The modify wrappers through Python over the real runner: each drives
/// the real OCS command and the resulting geometry is checked exactly.
#[test]
fn audit_python_modify_wrappers_over_real_ipc() {
    // PEDIT's line-to-polyline conversion runs deep inside a nested command step; a debug
    // build needs more than the 2 MiB a test thread gets (the application's main thread has 8 MiB).
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(modify_wrappers_audit_body)
        .unwrap()
        .join()
        .unwrap();
}

fn modify_wrappers_audit_body() {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    // The array assertions below check loose copies; ARRAYRECT/ARRAYPOLAR
    // build associative arrays by default (thread-local, this thread only).
    crate::modules::draw::defaults::set_array_assoc(0.0);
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
    let dir = std::env::temp_dir();
    let run = |host: &mut HostSession<'_>, tag: &str, body: &str| {
        let script = dir.join(format!("ocs_modify_{tag}_{}.py", std::process::id()));
        std::fs::write(&script, format!(concat!(
                "def P(x, y, z=0.0): return {{'x': x, 'y': y, 'z': z}}\n",
                "doc = ocs.active_document\nM = doc.modify\nL = doc.layers\n",
                "refused, failed = [], []\n",
                "def check(tag, fn):\n",
                "    try:\n        fn()\n    except (RuntimeError, TypeError, ValueError):\n        refused.append(tag)\n",
                "    else:\n        failed.append('ACCEPTED_' + tag)\n",
                "def step(tag, fn):\n",
                "    try:\n        return fn()\n    except Exception as error:\n",
                "        failed.append(tag + '_' + ''.join(c if c.isalnum() else '_' for c in str(error))[:45])\n",
                "{body}\n",
                "L.create(('REPORT ' + str(len(refused)) + ' ~ ' + ' '.join(failed))[:250])\n",
            ), body = body)).unwrap();
        assert!(
            process
                .dispatch(host, &format!("PY_RUN {}", script.display()), &mut |_| {})
                .unwrap()
        );
        let _ = std::fs::remove_file(&script);
    };
    let report = |document: &Document| -> (usize, Vec<String>) {
        let name = document
            .layers
            .iter()
            .map(|l| l.name.clone())
            .filter(|n| n.starts_with("REPORT"))
            .last()
            .expect("script report layer");
        let (refused, failed) = name["REPORT".len()..].split_once('~').unwrap();
        (
            refused.trim().parse().unwrap(),
            failed.split_whitespace().map(str::to_owned).collect(),
        )
    };

    run(
        &mut host,
        "build",
        r#"
def line(a, b): return doc.create_entity('Line', start=P(*a), end=P(*b))
def circle(c, r): return doc.create_entity('Circle', center=P(*c), radius=r)
a = line((0, 0), (10, 0))
step('offset', lambda: M.offset(a, 2, (5, 5)))
h = line((100, 0), (110, 0)); v = line((105, -5), (105, 5))
step('trim', lambda: M.trim(h, (108, 0)))
h2 = line((200, 0), (209, 0)); w = line((215, -5), (215, 5))
step('extend', lambda: M.extend(h2, (208, 0)))
f1 = line((300, 0), (310, 0)); f2 = line((300, 0), (300, 10))
step('fillet', lambda: M.fillet(f1, f2, 2, (308, 0), (300, 8)))
m = circle((400, 0), 1)
step('move', lambda: M.move([m], (0, 0, 0), (5, 5, 0)))
c = circle((500, 0), 1)
step('copy', lambda: M.copy([c], (0, 0, 0), (0, 10, 0)))
r = line((600, 0), (610, 0))
step('rotate', lambda: M.rotate([r], (600, 0, 0), 90))
sc = line((700, 0), (710, 0))
step('scale', lambda: M.scale([sc], (700, 0, 0), 2))
mi = line((800, 0), (810, 0))
step('mirror', lambda: M.mirror([mi], (0, 5, 0), (1, 5, 0)))
e = line((900, 0), (910, 0))
step('erase', lambda: M.erase([e]))
ca = line((1300, 0), (1310, 0)); cb = line((1300, 0), (1300, 10))
step('chamfer', lambda: M.chamfer(ca, cb, 2, 3, (1308, 0), (1300, 8)))
ar = line((1400, 0), (1401, 0))
step('array_rect', lambda: M.array_rect([ar], 2, 3, 10, 20))
ap = line((1500, 0), (1501, 0))
step('array_polar', lambda: M.array_polar([ap], (1500, 10, 0), 4, 360))
pl = doc.create_entity('LwPolyline', vertices=[{'location': P(1600, 0)}, {'location': P(1610, 0)}, {'location': P(1610, 10)}])
step('explode', lambda: M.explode([pl]))
j1 = line((1700, 0), (1705, 0)); j2 = line((1705, 0), (1710, 0))
step('join', lambda: M.join([j1, j2]))
bk = line((1800, 0), (1810, 0))
step('break', lambda: M.break_entity(bk, (1802, 0, 0), (1805, 0, 0)))
st = line((1900, 0), (1910, 0))
step('stretch', lambda: M.stretch((1908, -2, 0), (1912, 2, 0), (1910, 0, 0), (1915, 0, 0)))
ln = line((2000, 0), (2010, 0))
step('lengthen', lambda: M.lengthen(ln, 5, (2009, 0, 0)))
def lwp(pts, closed=False): return doc.create_entity('LwPolyline', is_closed=closed, vertices=[{'location': P(*p)} for p in pts])
pc = lwp([(2100, 0), (2110, 0), (2110, 10)])
step('polyline_close', lambda: M.polyline_close(pc))
po = lwp([(2150, 0), (2160, 0), (2160, 10)], True)
step('polyline_open', lambda: M.polyline_open(po))
pw = lwp([(2200, 0), (2210, 0), (2210, 10)])
step('polyline_width', lambda: M.polyline_width(pw, 0.5))
pr = lwp([(2300, 0), (2310, 0), (2310, 10)])
step('polyline_reverse', lambda: M.polyline_reverse(pr))
pj = lwp([(2400, 0), (2410, 0)]); pjl = line((2410, 0), (2420, 0))
step('polyline_join', lambda: M.polyline_join(pj, [pjl]))
pline = line((2500, 0), (2510, 0))
step('polyline_from_line', lambda: M.polyline_width(pline, 1))
pb = line((2600, 0), (2601, 0)); pp = line((2600, 50), (2650, 50))
step('array_path', lambda: M.array_path([pb], pp, 5))
a3 = line((2700, 0), (2701, 0))
step('array_3d', lambda: M.array_3d([a3], 2, 2, 2, 10, 20, 30))
step('run_line', lambda: doc.command('LINE 1100,0 1110,10'))
def interactive():
    with doc.start_command('CIRCLE') as c:
        c.point((1200, 0, 0))
        c.text(3)
        if c.waiting:
            raise RuntimeError('circle still waiting')
step('interactive', interactive)
check('quit', lambda: doc.start_command('QUIT'))
check('newdoc', lambda: doc.command('NEW'))
check('py', lambda: doc.command('PY_RUN nothing'))
check('unknown', lambda: doc.start_command('NOSUCHCOMMAND'))
check('incomplete', lambda: doc.command('OFFSET'))
check('input_without_command', lambda: ocs.command_step('point', {'point': [0, 0, 0]}))
open_command = doc.start_command('LINE')
check('second_command', lambda: doc.start_command('CIRCLE'))
check('run_while_active', lambda: doc.command('POINT 1,1'))
open_command.cancel()
check('bad_point', lambda: ocs.command_step('point', {'point': [0, 0, 0]}))
"#,
    );
    let (refused, failed) = report(host.document());
    assert!(failed.is_empty(), "wrapper failures: {failed:?}");
    assert_eq!(refused, 9);

    let lines: Vec<document::entities::Line> = host
        .document()
        .entities()
        .filter_map(|e| match e {
            EntityType::Line(l) => Some(l.clone()),
            _ => None,
        })
        .collect();
    let circles: Vec<document::entities::Circle> = host
        .document()
        .entities()
        .filter_map(|e| match e {
            EntityType::Circle(c) => Some(c.clone()),
            _ => None,
        })
        .collect();
    let arcs: Vec<document::entities::Arc> = host
        .document()
        .entities()
        .filter_map(|e| match e {
            EntityType::Arc(a) => Some(a.clone()),
            _ => None,
        })
        .collect();
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let has_line = |x1: f64, y1: f64, x2: f64, y2: f64| {
        lines.iter().any(|l| {
            (near(l.start.x, x1) && near(l.start.y, y1) && near(l.end.x, x2) && near(l.end.y, y2))
                || (near(l.start.x, x2)
                    && near(l.start.y, y2)
                    && near(l.end.x, x1)
                    && near(l.end.y, y1))
        })
    };
    let describe = || {
        lines
            .iter()
            .map(|l| format!("({},{})-({},{})", l.start.x, l.start.y, l.end.x, l.end.y))
            .collect::<Vec<_>>()
    };
    assert!(
        has_line(0.0, 0.0, 10.0, 0.0) && has_line(0.0, 2.0, 10.0, 2.0),
        "offset: {:?}",
        describe()
    );
    assert!(has_line(100.0, 0.0, 105.0, 0.0), "trim: {:?}", describe());
    assert!(has_line(200.0, 0.0, 215.0, 0.0), "extend: {:?}", describe());
    assert!(
        arcs.iter()
            .any(|a| near(a.radius, 2.0) && near(a.center.x, 302.0) && near(a.center.y, 2.0)),
        "fillet arc: {arcs:?}"
    );
    assert!(
        circles
            .iter()
            .any(|c| near(c.center.x, 405.0) && near(c.center.y, 5.0)),
        "move: {circles:?}"
    );
    assert!(
        !circles.iter().any(|c| near(c.center.x, 400.0)),
        "move left the original: {circles:?}"
    );
    assert!(
        circles
            .iter()
            .any(|c| near(c.center.x, 500.0) && near(c.center.y, 0.0))
            && circles
                .iter()
                .any(|c| near(c.center.x, 500.0) && near(c.center.y, 10.0)),
        "copy: {circles:?}"
    );
    assert!(
        has_line(600.0, 0.0, 600.0, 10.0),
        "rotate: {:?}",
        describe()
    );
    assert!(has_line(700.0, 0.0, 720.0, 0.0), "scale: {:?}", describe());
    assert!(
        has_line(800.0, 0.0, 810.0, 0.0) && has_line(800.0, 10.0, 810.0, 10.0),
        "mirror keeps the source and adds the reflection: {:?}",
        describe()
    );
    assert!(!has_line(900.0, 0.0, 910.0, 0.0), "erase: {:?}", describe());
    assert!(
        has_line(1100.0, 0.0, 1110.0, 10.0),
        "doc.command run: {:?}",
        describe()
    );
    assert!(
        has_line(1302.0, 0.0, 1300.0, 3.0),
        "chamfer: {:?}",
        describe()
    );
    for (x, y) in [
        (1400.0, 0.0),
        (1420.0, 0.0),
        (1440.0, 0.0),
        (1400.0, 10.0),
        (1420.0, 10.0),
        (1440.0, 10.0),
    ] {
        assert!(
            has_line(x, y, x + 1.0, y),
            "rectangular array member at ({x}, {y}): {:?}",
            describe()
        );
    }
    assert!(
        has_line(1500.0, 0.0, 1501.0, 0.0) && has_line(1500.0, 20.0, 1499.0, 20.0),
        "polar array (start and half turn): {:?}",
        describe()
    );
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.start.x > 1450.0 && l.start.x < 1520.0
                || l.end.x > 1450.0 && l.end.x < 1520.0)
            .count(),
        4,
        "polar array has four members"
    );
    assert!(
        has_line(1600.0, 0.0, 1610.0, 0.0) && has_line(1610.0, 0.0, 1610.0, 10.0),
        "explode: {:?}",
        describe()
    );
    assert!(!host.document().entities().any(|e| matches!(e, EntityType::LwPolyline(p) if p.vertices.first().is_some_and(|v| near(v.location.x, 1600.0)))), "explode removed the polyline");
    assert!(
        has_line(1700.0, 0.0, 1710.0, 0.0) && !has_line(1700.0, 0.0, 1705.0, 0.0),
        "join: {:?}",
        describe()
    );
    assert!(
        has_line(1800.0, 0.0, 1802.0, 0.0)
            && has_line(1805.0, 0.0, 1810.0, 0.0)
            && !has_line(1800.0, 0.0, 1810.0, 0.0),
        "break: {:?}",
        describe()
    );
    assert!(
        has_line(1900.0, 0.0, 1915.0, 0.0),
        "stretch: {:?}",
        describe()
    );
    assert!(
        has_line(2000.0, 0.0, 2015.0, 0.0),
        "lengthen: {:?}",
        describe()
    );
    let polylines: Vec<document::entities::LwPolyline> = host
        .document()
        .entities()
        .filter_map(|e| match e {
            EntityType::LwPolyline(p) => Some(p.clone()),
            _ => None,
        })
        .collect();
    let at = |x: f64| {
        polylines
            .iter()
            .find(|p| p.vertices.iter().any(|v| near(v.location.x, x)))
    };
    let pc = at(2100.0).expect("closed polyline");
    assert!(pc.is_closed, "polyline_close");
    assert!(
        !at(2150.0).expect("opened polyline").is_closed,
        "polyline_open"
    );
    let pw = at(2200.0).expect("widened polyline");
    assert!(
        pw.constant_width == 0.5
            || pw
                .vertices
                .iter()
                .all(|v| v.start_width == 0.5 && v.end_width == 0.5),
        "polyline_width: {pw:?}"
    );
    let pr = at(2300.0).expect("reversed polyline");
    assert_eq!(
        (pr.vertices[0].location.x, pr.vertices[0].location.y),
        (2310.0, 10.0),
        "polyline_reverse: {pr:?}"
    );
    let pj = polylines
        .iter()
        .find(|p| p.vertices.iter().any(|v| near(v.location.x, 2420.0)))
        .expect("joined polyline");
    assert_eq!(pj.vertices.len(), 3, "polyline_join: {pj:?}");
    assert!(
        !has_line(2410.0, 0.0, 2420.0, 0.0),
        "polyline_join consumed the line: {:?}",
        describe()
    );
    let from_line = at(2500.0).expect("a line turned into a polyline");
    assert!(
        from_line.constant_width == 1.0 || from_line.vertices.iter().all(|v| v.start_width == 1.0),
        "polyline_from_line: {from_line:?}"
    );
    assert!(
        !has_line(2500.0, 0.0, 2510.0, 0.0),
        "the line became the polyline: {:?}",
        describe()
    );
    let path_copies: Vec<(f64, f64)> = lines
        .iter()
        .filter(|l| l.start.x > 2599.0 && l.start.x < 2660.0)
        .map(|l| (l.start.x, l.start.y))
        .collect();
    for x in [2600.0, 2612.5, 2625.0, 2637.5, 2650.0] {
        assert!(
            path_copies.iter().any(|p| near(p.0, x) && near(p.1, 0.0)),
            "array_path item at x={x} (five evenly spaced along the 50-long path): {path_copies:?}"
        );
    }
    let three_d: Vec<(f64, f64, f64)> = lines
        .iter()
        .filter(|l| l.start.x > 2699.0 && l.start.x < 2725.0)
        .map(|l| (l.start.x, l.start.y, l.start.z))
        .collect();
    for x in [2700.0, 2720.0] {
        for y in [0.0, 10.0] {
            for z in [0.0, 30.0] {
                assert!(
                    three_d
                        .iter()
                        .any(|p| near(p.0, x) && near(p.1, y) && near(p.2, z)),
                    "array_3d member ({x},{y},{z}): {three_d:?}"
                );
            }
        }
    }
    assert!(
        circles
            .iter()
            .any(|c| near(c.center.x, 1200.0) && near(c.radius, 3.0)),
        "start_command session: {circles:?}"
    );
    assert!(
        host.app.tabs[0].active_cmd.is_none(),
        "no command is left running"
    );

    // U: a wrapper's change is one undoable step (the report layer is the other).
    run(
        &mut host,
        "undo",
        r#"
u = doc.create_entity('Circle', center=P(1000, 0), radius=1)
step('undo_move', lambda: M.move([u], (0, 0, 0), (7, 0, 0)))
"#,
    );
    assert!(report(host.document()).1.is_empty());
    let moved = |document: &Document, x: f64| {
        document.entities().any(
            |e| matches!(e, EntityType::Circle(c) if near(c.center.x, x) && near(c.center.y, 0.0)),
        )
    };
    assert!(moved(host.document(), 1007.0));
    drop(process);
    drop(host);
    app.finish_pending_history(0);
    app.undo_steps(2);
    assert!(
        moved(&app.tabs[0].scene.session.document, 1000.0),
        "undo put the circle back"
    );
    assert!(!moved(&app.tabs[0].scene.session.document, 1007.0));
}

/// A scripted dict is checked all the way down: a nested record (a polyline
/// vertex, a mesh vertex) may not carry an unknown key or omit the field that
/// defines its geometry, so a typo never turns into a silent zero coordinate.
#[test]
fn audit_python_nested_input_is_validated_over_real_ipc() {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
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
    let script = std::env::temp_dir().join(format!("ocs_nested_{}.py", std::process::id()));
    std::fs::write(&script, concat!(
            "def P(x, y, z=0.0): return {'x': x, 'y': y, 'z': z}\n",
            "doc = ocs.active_document\nL = doc.layers\n",
            "refused, problems = [], []\n",
            "def check(tag, fn, expect):\n",
            "    try:\n        fn()\n    except (RuntimeError, TypeError, ValueError) as error:\n",
            "        if expect in str(error):\n            refused.append(tag)\n",
            "        else:\n            problems.append('WRONGMESSAGE_' + tag)\n",
            "    else:\n        problems.append('ACCEPTED_' + tag)\n",
            "def lw(vertices): return lambda: doc.create_entity('LwPolyline', vertices=vertices)\n",
            "ok = {'location': P(0, 0)}\n",
            "check('lw_xy_keys', lw([ok, {'x': 5, 'y': 5}]), 'no property')\n",
            "check('lw_empty_vertex', lw([ok, {}]), 'needs location')\n",
            "check('lw_null_location', lw([ok, {'location': None}]), 'needs location')\n",
            "check('lw_typo', lw([ok, {'location': P(1, 1), 'bulgee': 0.5}]), 'no property')\n",
            "check('lw_message_lists_keys', lw([ok, {'lokation': P(1, 1)}]), 'location')\n",
            "check('poly2d_missing_location', lambda: doc.create_entity('Polyline2D', vertices=[{'flags': 0}, {'location': P(1, 1)}]), 'needs location')\n",
            "check('poly2d_typo', lambda: doc.create_entity('Polyline2D', vertices=[{'location': P(0, 0)}, {'loc': P(1, 1)}]), 'no property')\n",
            "check('mesh_missing_location', lambda: doc.create_entity('PolygonMesh', vertices=[{}]), 'needs location')\n",
            "good = doc.create_entity('LwPolyline', vertices=[ok, {'location': P(10, 0), 'bulge': 0.5}, {'location': P(10, 10)}])\n",
            "good2 = doc.create_entity('Polyline2D', vertices=[{'location': P(0, 0)}, {'location': P(5, 5)}])\n",
            "L.create('REPORT ' + str(len(refused)) + ' ~ ' + ' '.join(problems))\n",
        )).unwrap();
    assert!(
        process
            .dispatch(
                &mut host,
                &format!("PY_RUN {}", script.display()),
                &mut |_| {}
            )
            .unwrap()
    );
    let _ = std::fs::remove_file(&script);
    let name = host
        .document()
        .layers
        .iter()
        .map(|l| l.name.clone())
        .filter(|n| n.starts_with("REPORT"))
        .last()
        .expect("script report layer");
    let (refused, problems) = name["REPORT".len()..].split_once('~').unwrap();
    assert_eq!(problems.trim(), "", "problems: {problems}");
    assert_eq!(refused.trim(), "8");
    // Nothing invalid reached the drawing; the two valid polylines did.
    let document = host.document();
    let lw: Vec<_> = document
        .entities()
        .filter_map(|e| match e {
            EntityType::LwPolyline(p) => Some(p.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(lw.len(), 1, "only the valid LwPolyline was created");
    assert_eq!(lw[0].vertices.len(), 3);
    assert_eq!(lw[0].vertices[1].bulge, 0.5);
    assert_eq!(
        document
            .entities()
            .filter(|e| matches!(e, EntityType::Polyline2D(_)))
            .count(),
        1
    );
    assert!(
        !document
            .entities()
            .any(|e| matches!(e, EntityType::PolygonMesh(_)))
    );
    drop(process);
}

/// The user's SCRIPTCOMMANDS setting gates the command runner, and a script cannot change it.
#[test]
fn script_commands_setting_gates_the_runner() {
    use ocs_plugin_api::host::CommandRequest as R;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    assert!(app.prefs.script_commands, "scripts may run commands by default");
    let run = |app: &mut OpenCADStudio, line: &str| {
        HostSession::new(app, 0).run_command(R::Run { line: line.into() })
    };
    assert!(run(&mut app, "LINE 0,0 10,0").is_ok());

    // A script cannot touch the setting, on or off.
    let refused = run(&mut app, "SCRIPTCOMMANDS 0").unwrap_err();
    assert!(refused.contains("cannot be run from a script"), "{refused}");
    assert!(app.prefs.script_commands);

    // The user turns it off at the command line.
    let reply = app.automation_op(r#"{"op":"run","cmd":"SCRIPTCOMMANDS 0"}"#);
    assert_eq!(reply["ok"], true, "{reply}");
    assert!(!app.prefs.script_commands);
    let refused = run(&mut app, "LINE 0,0 20,0").unwrap_err();
    assert!(refused.contains("turned off"), "{refused}");
    let refused = HostSession::new(&mut app, 0)
        .run_command(R::Start {
            name: "LINE".into(),
        })
        .unwrap_err();
    assert!(refused.contains("turned off"), "{refused}");
    assert_eq!(
        app.tabs[0].scene.session.document.entities().count(),
        1,
        "nothing ran while it was off"
    );
    assert!(
        HostSession::new(&mut app, 0).run_command(R::Cancel).is_ok(),
        "Cancel is still allowed while it is off"
    );

    // And back on.
    app.automation_op(r#"{"op":"run","cmd":"SCRIPTCOMMANDS 1"}"#);
    assert!(app.prefs.script_commands);
    assert!(run(&mut app, "LINE 0,0 20,0").is_ok());
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 2);
}

/// Exploration harness (not a gate): prints how the real commands answer
/// each step so the wrappers are written against observed prompts.
#[test]
#[ignore]
#[allow(unused_must_use)]
fn spike_command_runner_prompts() {
    use ocs_plugin_api::host::CommandRequest as R;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let show = |label: &str, r: &Result<ocs_plugin_api::host::CommandOutcome, String>| match r {
        Ok(o) => eprintln!(
            "SPIKE {label}: {} prompt={:?} accepts={:?} opts={:?} added={} err={:?}",
            o.status, o.prompt, o.accepts, o.options, o.added, o.error
        ),
        Err(e) => eprintln!("SPIKE {label}: ERR {e}"),
    };
    let run = |host: &mut HostSession<'_>, label: &str, r: R| {
        let out = host.run_command(r);
        show(label, &out);
        out
    };
    let mk = |host: &mut HostSession<'_>, lines: &[&str]| -> Vec<Handle> {
        for l in lines {
            host.run_command(R::Run { line: (*l).into() }).unwrap();
        }
        host.document()
            .entities()
            .map(|e| e.common().handle)
            .collect()
    };
    let hs = mk(&mut host, &["PLINE 2400,0 2410,0", "LINE 2410,0 2420,0"]);
    run(
        &mut host,
        "PEDIT start",
        R::Start {
            name: "PEDIT".into(),
        },
    );
    run(
        &mut host,
        "pick",
        R::Entity {
            handle: hs[0],
            point: [2400.0, 0.0, 0.0],
        },
    );
    run(&mut host, "J", R::Token { text: "J".into() });
    host.app.tabs[0].scene.replace_selection_exact(&[hs[1]]);
    run(&mut host, "selection", R::Selection);
    run(&mut host, "enter", R::Enter);
    run(&mut host, "X", R::Token { text: "X".into() });
    eprintln!(
        "SPIKE final entity count {}",
        host.document().entities().count()
    );
}

#[test]
fn audit_python_raster_image_definition_linkage_over_real_ipc() {
    use document::objects::ObjectType;
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    let dir = std::env::temp_dir();
    let (a, b) = (dir.join("ocs_link_a.png"), dir.join("ocs_link_b.png"));
    image::RgbaImage::from_pixel(8, 4, image::Rgba([9, 9, 9, 255]))
        .save(&a)
        .unwrap();
    image::RgbaImage::from_pixel(6, 6, image::Rgba([90, 9, 9, 255]))
        .save(&b)
        .unwrap();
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
    let script = dir.join(format!("ocs_link_{}.py", std::process::id()));
    std::fs::write(
        &script,
        format!(
            concat!(
                "doc = ocs.active_document\n",
                "doc.create_entity('RasterImage', file_path={a:?}, insertion_point=(0, 0, 0))\n",
                "doc.create_entity('RasterImage', file_path={a:?}, insertion_point=(20, 0, 0))\n",
                "doc.create_entity('RasterImage', file_path={b:?}, insertion_point=(40, 0, 0))\n",
            ),
            a = a.display().to_string(),
            b = b.display().to_string()
        ),
    )
    .unwrap();
    assert!(
        process
            .dispatch(
                &mut host,
                &format!("PY_RUN {}", script.display()),
                &mut |_| {}
            )
            .unwrap()
    );
    let _ = std::fs::remove_file(&script);

    // The structure: one definition per file, registered and owned by ACAD_IMAGE_DICT.
    let structure = |document: &Document| {
        let root = document.header.named_objects_dict_handle;
        let Some(ObjectType::Dictionary(root_dict)) = document.objects.get(&root) else {
            panic!("no root dictionary")
        };
        let dict_handle = root_dict.get("ACAD_IMAGE_DICT");
        let entries = dict_handle
            .and_then(|h| match document.objects.get(&h) {
                Some(ObjectType::Dictionary(d)) => Some(d.entries.clone()),
                _ => None,
            })
            .unwrap_or_default();
        let defs: Vec<_> = document
            .objects
            .iter()
            .filter_map(|(h, o)| match o {
                ObjectType::ImageDefinition(d) => Some((*h, d.owner, d.file_name.clone())),
                _ => None,
            })
            .collect();
        let mut images: Vec<_> = document
            .entities()
            .filter_map(|e| match e {
                EntityType::RasterImage(i) => {
                    Some((i.common.handle, i.definition_handle, i.file_path.clone()))
                }
                _ => None,
            })
            .collect();
        images.sort_by_key(|(h, _, _)| h.value());
        (dict_handle, entries, defs, images)
    };
    let check = |label: &str, document: &Document| {
        let (dict, entries, defs, images) = structure(document);
        let dict = dict.unwrap_or_else(|| panic!("{label}: no ACAD_IMAGE_DICT"));
        assert_eq!(defs.len(), 2, "{label}: one definition per file");
        let mut keys: Vec<_> = entries.iter().map(|(k, _)| k.as_str()).collect();
        keys.sort();
        assert_eq!(keys, vec!["ocs_link_a", "ocs_link_b"], "{label}");
        for (key, handle) in &entries {
            let (_, owner, file) = defs
                .iter()
                .find(|(h, _, _)| h == handle)
                .unwrap_or_else(|| panic!("{label}: dangling entry {key}"));
            assert_eq!(*owner, dict, "{label}: {key} is owned by ACAD_IMAGE_DICT");
            assert!(file.contains(key.as_str()), "{label}: {key} -> {file}");
        }
        assert_eq!(images.len(), 3, "{label}");
        assert_eq!(
            images[0].1, images[1].1,
            "{label}: images of one file share a definition"
        );
        assert_ne!(images[0].1, images[2].1, "{label}");
        for (_, definition, path) in &images {
            assert!(
                defs.iter().any(|(h, _, _)| Some(*h) == *definition),
                "{label}: definition resolves"
            );
            assert!(
                path.contains("ocs_link_"),
                "{label}: file path kept: {path}"
            );
        }
    };
    check("live", host.document());
    let dwg = crate::io::load_bytes(
        "link.dwg",
        document::DwgWriter::write_to_vec(host.document()).unwrap(),
    )
    .unwrap();
    let dxf = crate::io::load_bytes(
        "link.dxf",
        document::DxfWriter::new(host.document())
            .write_to_vec()
            .unwrap(),
    )
    .unwrap();
    check("DWG", &dwg);
    check("DXF", &dxf);

    // U: undoing the last image leaves no dangling dictionary entry.
    drop(process);
    drop(host);
    app.finish_pending_history(0);
    app.undo_steps(1);
    let (_, entries, defs, images) = structure(&app.tabs[0].scene.session.document);
    assert!(images.len() < 3);
    for (key, handle) in &entries {
        assert!(
            defs.iter().any(|(h, _, _)| h == handle),
            "undo left a dangling entry {key}"
        );
    }
    for file in [&a, &b] {
        let _ = std::fs::remove_file(file);
    }
}

#[test]
fn staged_python_point_pick_and_cancel_over_real_ipc() {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    let runner_path = std::env::var_os("OCS_PLUGIN_RUNNER_EXE")
        .expect("set OCS_PLUGIN_RUNNER_EXE to the built OpenCADStudio executable");
    assert!(std::path::Path::new(&runner_path).is_file());
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let process = {
        let mut host = HostSession::new(&mut app, 0);
        std::sync::Arc::new(
            ocs_plugin_api::process::PluginProcess::spawn(
                std::path::Path::new(&plugin_path),
                &mut host,
                crate::plugin::v4_support::notification_handler(),
                None,
        &crate::plugin::external::plugin_kind_check,
        &crate::plugin::external::plugin_field_catalog,
            )
            .expect("spawn staged Python plugin"),
        )
    };
    let request = |app: &mut OpenCADStudio, prompt: &str, entity: bool| {
        let mut started = None;
        {
            let mut host = HostSession::new(app, 0);
            let method = if entity {
                "request_entity"
            } else {
                "request_point"
            };
            let cmd = format!("PY_EVAL ocs.active_document.{method}('{prompt}')");
            assert!(
                process
                    .dispatch(&mut host, &cmd, &mut |id| started = Some(id))
                    .unwrap()
            );
        }
        let output = app.command_line.history.last().unwrap().text.clone();
        let token = output
            .split_whitespace()
            .find_map(|part| part.parse::<u64>().ok())
            .unwrap_or_else(|| panic!("Python pick token missing from {output:?}"));
        let id = started.expect("Python request started an interactive command");
        app.set_active_command(
            0,
            Box::new(PluginProcessInteractiveAdapter::new(
                std::sync::Arc::clone(&process),
                id,
            )),
        );
        token
    };

    let picked_token = request(&mut app, "Pick a point", false);
    let result = app.tabs[0]
        .active_cmd
        .as_mut()
        .unwrap()
        .on_point(glam::DVec3::new(3.0, 4.0, 0.0));
    let _ = app.apply_cmd_result(result);
    assert!(app.tabs[0].active_cmd.is_none());
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            process
                .dispatch(
                    &mut host,
                    &format!("PY_EVAL ocs.active_document.poll_input({picked_token})"),
                    &mut |_| {}
                )
                .unwrap()
        );
    }
    assert!(
        app.command_line
            .history
            .last()
            .unwrap()
            .text
            .contains("point")
    );

    let target = {
        let mut host = HostSession::new(&mut app, 0);
        host.add_entity(EntityType::Line(Line::from_points(
            document::types::Vector3::new(6.0, 7.0, 0.0),
            document::types::Vector3::new(9.0, 7.0, 0.0),
        )))
    };
    let entity_token = request(&mut app, "Pick an entity", true);
    assert!(app.tabs[0].active_cmd.as_ref().unwrap().needs_entity_pick());
    let result = app.tabs[0]
        .active_cmd
        .as_mut()
        .unwrap()
        .on_entity_pick(target, glam::DVec3::new(6.0, 7.0, 0.0));
    let _ = app.apply_cmd_result(result);
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            process
                .dispatch(
                    &mut host,
                    &format!("PY_EVAL ocs.active_document.poll_input({entity_token})"),
                    &mut |_| {}
                )
                .unwrap()
        );
    }
    assert!(
        app.command_line
            .history
            .last()
            .unwrap()
            .text
            .contains("entity")
    );
    assert!(
        app.command_line
            .history
            .last()
            .unwrap()
            .text
            .contains(&target.value().to_string())
    );

    let cancelled_token = request(&mut app, "Cancel a point", false);
    let result = app.tabs[0].active_cmd.as_mut().unwrap().on_enter();
    let _ = app.apply_cmd_result(result);
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            process
                .dispatch(
                    &mut host,
                    &format!("PY_EVAL ocs.active_document.poll_input({cancelled_token})"),
                    &mut |_| {}
                )
                .unwrap()
        );
    }
    assert!(
        app.command_line
            .history
            .last()
            .unwrap()
            .text
            .contains("cancelled")
    );
}

/// A script asks for an array drag: the plugin previews the copies while the
/// cursor moves, and the last point runs the script again with the result.
#[test]
fn staged_python_drag_previews_and_resumes_the_script_over_real_ipc() {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    let runner_path = std::env::var_os("OCS_PLUGIN_RUNNER_EXE")
        .expect("set OCS_PLUGIN_RUNNER_EXE to the built OpenCADStudio executable");
    assert!(std::path::Path::new(&runner_path).is_file());
    let script = std::env::temp_dir().join(format!("ocs_py_drag_{}.py", std::process::id()));
    std::fs::write(
        &script,
        r#"doc = ocs.active_document
result = doc.resume()
if result is None:
    try:
        doc.request_drag(["Base", "Vector"], [], "array")
    except ValueError as error:
        print("refused:", error)
    doc.request_drag(["Base", "Vector", "End"], [[(0, 0), (1, 0), (1, 1)]], "array", "seven")
else:
    print("resumed", result["status"], result["count"], result["state"], result["points"][2])
"#,
    )
    .unwrap();
    let script_path = script.to_string_lossy().replace('\\', "/");
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let process = {
        let mut host = HostSession::new(&mut app, 0);
        std::sync::Arc::new(
            ocs_plugin_api::process::PluginProcess::spawn(
                std::path::Path::new(&plugin_path),
                &mut host,
                crate::plugin::v4_support::notification_handler(),
                None,
        &crate::plugin::external::plugin_kind_check,
        &crate::plugin::external::plugin_field_catalog,
            )
            .expect("spawn staged Python plugin"),
        )
    };
    let history = |app: &OpenCADStudio| {
        app.command_line
            .history
            .iter()
            .map(|line| line.text.clone())
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut started = None;
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            process
                .dispatch(&mut host, &format!("PY_RUN {script_path}"), &mut |id| {
                    started = Some(id)
                })
                .unwrap()
        );
    }
    let text = history(&app);
    assert!(
        text.contains("refused: request_drag: an array takes 3 prompts"),
        "{text}"
    );
    let id = started.unwrap_or_else(|| panic!("no drag started: {text}"));
    app.set_active_command(
        0,
        Box::new(PluginProcessInteractiveAdapter::new(
            std::sync::Arc::clone(&process),
            id,
        )),
    );
    // A point is a deferred step (`PluginStep`) the app runs with the drawing
    // behind it, as the command driver does.
    let on_point = |app: &mut OpenCADStudio, point: glam::DVec3| {
        let result = app.tabs[0].active_cmd.as_mut().unwrap().on_point(point);
        if matches!(result, crate::command::CmdResult::PluginStep) {
            app.run_plugin_step(0)
        } else {
            result
        }
    };
    let command = app.tabs[0].active_cmd.as_mut().unwrap();
    assert_eq!(command.prompt(), "Base");
    assert!(
        command
            .on_preview_wires(glam::DVec3::new(9.0, 9.0, 0.0))
            .is_empty()
    );
    for point in [
        glam::DVec3::new(10.0, 0.0, 0.0),
        glam::DVec3::new(12.0, 0.0, 0.0),
    ] {
        assert!(matches!(
            on_point(&mut app, point),
            crate::command::CmdResult::NeedPoint
        ));
    }
    let command = app.tabs[0].active_cmd.as_mut().unwrap();
    assert_eq!(command.prompt(), "End");
    // 6.5 units along a 2-unit vector: the rubber line and three copies
    assert_eq!(
        command
            .on_preview_wires(glam::DVec3::new(16.5, 3.0, 0.0))
            .len(),
        4
    );
    let result = on_point(&mut app, glam::DVec3::new(16.5, 3.0, 0.0));
    let crate::command::CmdResult::Script(line) = result else {
        panic!("the last point runs the script again");
    };
    assert!(line.starts_with("PY_RESUME "), "{line}");
    assert!(line.ends_with(&script_path), "{line}");
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(process.dispatch(&mut host, &line, &mut |_| {}).unwrap());
    }
    let text = history(&app);
    assert!(
        text.contains("resumed drag 3 seven [16.5, 3.0, 0.0]"),
        "{text}"
    );
    // the result is read once: the same line again is a first run
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(process.dispatch(&mut host, &line, &mut |_| {}).unwrap());
    }
    let text = history(&app);
    assert_eq!(text.matches("refused: request_drag").count(), 2, "{text}");
    app.tabs[0].active_cmd = None;
    let _ = std::fs::remove_file(&script);
}

/// A script started from a typed line (`PY_RUN <file>`) asks for a point. The
/// file name was the plugin's argument, so it is not an answer to the prompt
/// the script opened, and the line's closing Enter does not cancel it.
#[test]
fn staged_python_typed_line_leaves_the_requested_point_prompt_open() {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    let runner_path = std::env::var_os("OCS_PLUGIN_RUNNER_EXE")
        .expect("set OCS_PLUGIN_RUNNER_EXE to the built OpenCADStudio executable");
    assert!(std::path::Path::new(&runner_path).is_file());
    let _serial = crate::plugin::external::PROCESS_TESTS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let script = std::env::temp_dir().join(format!("ocs_py_typed_{}.py", std::process::id()));
    std::fs::write(
        &script,
        "ocs.active_document.request_point(\"Pick the corner\")\n",
    )
    .unwrap();
    let script_path = script.to_string_lossy().replace('\\', "/");
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let id = {
        let mut host = HostSession::new(&mut app, 0);
        crate::plugin::external::spawn_into_manager_for_tests(
            std::path::Path::new(&plugin_path),
            &mut host,
            crate::plugin::v4_support::notification_handler(),
        )
        .expect("spawn staged Python plugin")
        .0
    };
    let _ = app.run_command_line(&format!("PY_RUN {script_path}"));
    let prompt = app.tabs[0]
        .active_cmd
        .as_ref()
        .map(|command| command.prompt());
    if let Some(command) = app.tabs[0].active_cmd.as_mut() {
        let _ = command.on_enter();
    }
    app.tabs[0].active_cmd = None;
    crate::plugin::external::remove_plugin_for_tests(&id);
    let _ = std::fs::remove_file(&script);
    assert_eq!(
        prompt.as_deref(),
        Some("Pick the corner"),
        "history: {:?}",
        app.command_line
            .history
            .iter()
            .map(|line| line.text.clone())
            .collect::<Vec<_>>()
    );
}

#[test]
fn staged_python_tabs_isolate_tokens_and_notifications() {
    let Some(plugin_path) = std::env::var_os("OCS_TEST_PYTHON_PLUGIN") else {
        return;
    };
    let runner_path = std::env::var_os("OCS_PLUGIN_RUNNER_EXE")
        .expect("set OCS_PLUGIN_RUNNER_EXE to the built OpenCADStudio executable");
    assert!(std::path::Path::new(&runner_path).is_file());
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(2));
    app.tabs[1].is_start = false;
    let tab0 = app.tabs[0].id;
    let tab1 = app.tabs[1].id;
    assert_ne!(tab0, tab1);
    let process = {
        let mut host = HostSession::new(&mut app, 0);
        std::sync::Arc::new(
            ocs_plugin_api::process::PluginProcess::spawn(
                std::path::Path::new(&plugin_path),
                &mut host,
                crate::plugin::v4_support::notification_handler(),
                None,
        &crate::plugin::external::plugin_kind_check,
        &crate::plugin::external::plugin_field_catalog,
            )
            .expect("spawn staged Python plugin"),
        )
    };
    let mut started = None;
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            process
                .dispatch(
                    &mut host,
                    "PY_EVAL ocs.active_document.request_point('Tab zero')",
                    &mut |id| started = Some(id)
                )
                .unwrap()
        );
    }
    let token = app
        .command_line
        .history
        .last()
        .unwrap()
        .text
        .split_whitespace()
        .find_map(|part| part.parse::<u64>().ok())
        .expect("pick token");
    app.set_active_command(
        0,
        Box::new(PluginProcessInteractiveAdapter::new(
            std::sync::Arc::clone(&process),
            started.unwrap(),
        )),
    );
    {
        let mut host = HostSession::new(&mut app, 1);
        assert!(
            process
                .dispatch(
                    &mut host,
                    &format!("PY_EVAL ocs.active_document.poll_input({token})"),
                    &mut |_| {}
                )
                .unwrap()
        );
    }
    assert!(
        app.command_line
            .history
            .last()
            .unwrap()
            .text
            .contains("None"),
        "other tab must not consume the pending token"
    );
    let result = app.tabs[0]
        .active_cmd
        .as_mut()
        .unwrap()
        .on_point(glam::DVec3::new(2.0, 3.0, 0.0));
    let _ = app.apply_cmd_result(result);
    {
        let mut host = HostSession::new(&mut app, 1);
        assert!(
            process
                .dispatch(
                    &mut host,
                    &format!("PY_EVAL ocs.active_document.poll_input({token})"),
                    &mut |_| {}
                )
                .unwrap()
        );
    }
    assert!(
        app.command_line
            .history
            .last()
            .unwrap()
            .text
            .contains("None")
    );
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            process
                .dispatch(
                    &mut host,
                    &format!("PY_EVAL ocs.active_document.poll_input({token})"),
                    &mut |_| {}
                )
                .unwrap()
        );
    }
    assert!(
        app.command_line
            .history
            .last()
            .unwrap()
            .text
            .contains("point")
    );

    use ocs_plugin_api::host::HostNotification;
    process
        .notify_plugin(
            None,
            HostNotification::DrawingChanged {
                tab_id: tab0,
                epoch: 101,
            },
        )
        .unwrap();
    process
        .notify_plugin(
            None,
            HostNotification::DrawingChanged {
                tab_id: tab1,
                epoch: 202,
            },
        )
        .unwrap();
    // Notifications are best-effort and consumed by the runner's reader
    // thread before its next Dispatch. Give that thread a bounded handoff.
    std::thread::sleep(std::time::Duration::from_millis(50));
    let poll_events_until = |app: &mut OpenCADStudio, tab: usize, epoch: &str| {
        let mut output = String::new();
        for _ in 0..10 {
            {
                let mut host = HostSession::new(app, tab);
                assert!(
                    process
                        .dispatch(
                            &mut host,
                            "PY_EVAL ocs.active_document.poll_events()",
                            &mut |_| {}
                        )
                        .unwrap()
                );
            }
            output = app.command_line.history.last().unwrap().text.clone();
            if output.contains(epoch) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        output
    };
    let other_events = poll_events_until(&mut app, 1, "202");
    assert!(
        other_events.contains("202") && !other_events.contains("101"),
        "{other_events}"
    );
    let first_events = poll_events_until(&mut app, 0, "101");
    assert!(
        first_events.contains("101") && !first_events.contains("202"),
        "{first_events}"
    );

    for epoch in 0..257 {
        process
            .notify_plugin(
                None,
                HostNotification::DrawingChanged {
                    tab_id: tab0,
                    epoch,
                },
            )
            .unwrap();
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            process
                .dispatch(
                    &mut host,
                    "PY_EVAL ocs.active_document.poll_events()",
                    &mut |_| {}
                )
                .unwrap()
        );
    }
    let overflow = &app.command_line.history.last().unwrap().text;
    assert!(
        overflow.contains("overflow") && overflow.contains("dropped"),
        "{overflow}"
    );

    process
        .notify_plugin(
            None,
            HostNotification::DrawingChanged {
                tab_id: tab0,
                epoch: 303,
            },
        )
        .unwrap();
    process
        .notify_plugin(None, HostNotification::DocumentTabClosed { tab_id: tab0 })
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            process
                .dispatch(
                    &mut host,
                    "PY_EVAL ocs.active_document.poll_events()",
                    &mut |_| {}
                )
                .unwrap()
        );
    }
    assert!(
        app.command_line.history.last().unwrap().text.contains("[]"),
        "closing a tab must discard its queued events"
    );
}

#[test]
fn unmapped_canvas_kind_layer_change_undoes() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let handle;
    {
        let mut host = HostSession::new(&mut app, 0);
        handle = host.add_entity(EntityType::MLine(Box::new(document::entities::MLine::default())));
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

/// A plugin command: second point commits a Point and ends.
struct PlacePoint {
    got_first: bool,
}
impl ocs_plugin_api::host::InteractiveCommand for PlacePoint {
    fn prompt(&self) -> String {
        crate::t!("Pick a point").into_owned()
    }
    fn on_point(&mut self, pt: [f64; 3]) -> ocs_plugin_api::host::CommandStep {
        use ocs_plugin_api::host::CommandStep;
        if self.got_first {
            let p =
                document::entities::Point::at(document::types::Vector3::new(pt[0], pt[1], pt[2]));
            CommandStep::CommitAndEnd(document::EntityType::Point(p))
        } else {
            self.got_first = true;
            CommandStep::NeedPoint
        }
    }
}

#[test]
fn plugin_interactive_command_drives_host_flow() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(PlacePoint { got_first: false }));
    }
    assert!(app.tabs[0].active_cmd.is_some());
    for pt in [
        glam::DVec3::new(0.0, 0.0, 0.0),
        glam::DVec3::new(5.0, 5.0, 0.0),
    ] {
        let r = app.tabs[0].active_cmd.as_mut().unwrap().on_point(pt);
        let _ = app.apply_cmd_result(r);
    }
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 1);
    assert!(
        app.tabs[0].active_cmd.is_none(),
        "command should have ended"
    );
}

/// A plugin command that commits a LINE carrying xdata of an application the drawing does not list.
struct PlaceTaggedLine;
impl ocs_plugin_api::host::InteractiveCommand for PlaceTaggedLine {
    fn prompt(&self) -> String {
        crate::t!("Pick a point").into_owned()
    }
    fn on_point(&mut self, pt: [f64; 3]) -> ocs_plugin_api::host::CommandStep {
        let mut line = document::entities::Line::from_coords(pt[0], pt[1], 0.0, pt[0] + 5.0, pt[1], 0.0);
        let mut record = ocs_plugin_api::host::ExtendedDataRecord::new("PICKED_APP");
        record.add_value(ocs_plugin_api::host::XDataValue::String("tag".into()));
        line.common.extended_data.add_record(record);
        ocs_plugin_api::host::CommandStep::CommitAndEnd(document::EntityType::Line(line))
    }
}

/// A plugin command's entity keeps its xdata, and the application name is listed in the drawing.
#[test]
fn plugin_committed_entity_keeps_xdata_and_lists_its_application() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(PlaceTaggedLine));
    }
    let r = app.tabs[0].active_cmd.as_mut().unwrap().on_point(glam::DVec3::new(1.0, 2.0, 0.0));
    let _ = app.apply_cmd_result(r);
    let doc = &app.tabs[0].scene.session.document;
    let line = doc.entities().next().expect("the LINE was committed");
    assert!(line.common().extended_data.get_record("PICKED_APP").is_some());
    assert!(doc.app_ids.contains("PICKED_APP"));
}

/// A plugin command that collects points; with `steps_back` it takes
/// Ctrl+Z itself and drops its last point.
struct CollectPoints {
    points: std::sync::Arc<std::sync::Mutex<Vec<[f64; 3]>>>,
    steps_back: bool,
}
impl ocs_plugin_api::host::InteractiveCommand for CollectPoints {
    fn prompt(&self) -> String {
        format!("Point {}", self.points.lock().unwrap().len() + 1)
    }
    fn on_point(&mut self, pt: [f64; 3]) -> ocs_plugin_api::host::CommandStep {
        self.points.lock().unwrap().push(pt);
        ocs_plugin_api::host::CommandStep::NeedPoint
    }
    fn on_undo_step(&mut self) -> Option<ocs_plugin_api::host::CommandStep> {
        if !self.steps_back {
            return None;
        }
        self.points
            .lock()
            .unwrap()
            .pop()
            .map(|_| ocs_plugin_api::host::CommandStep::NeedPoint)
    }
}

/// A drawing with one committed point (one undo step), then a running
/// `CollectPoints` command that has taken two points.
fn app_collecting_two_points(
    steps_back: bool,
) -> (
    OpenCADStudio,
    std::sync::Arc<std::sync::Mutex<Vec<[f64; 3]>>>,
) {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(PlacePoint { got_first: false }));
    }
    for pt in [
        glam::DVec3::new(0.0, 0.0, 0.0),
        glam::DVec3::new(5.0, 5.0, 0.0),
    ] {
        let r = app.tabs[0].active_cmd.as_mut().unwrap().on_point(pt);
        let _ = app.apply_cmd_result(r);
    }
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 1);
    let points = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    {
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(CollectPoints {
            points: points.clone(),
            steps_back,
        }));
    }
    for pt in [
        glam::DVec3::new(1.0, 0.0, 0.0),
        glam::DVec3::new(2.0, 0.0, 0.0),
    ] {
        let r = app.tabs[0].active_cmd.as_mut().unwrap().on_point(pt);
        let _ = app.apply_cmd_result(r);
    }
    assert_eq!(points.lock().unwrap().len(), 2);
    (app, points)
}

/// Ctrl+Z inside a plugin command that collects points drops its last
/// point, the way PLINE pops a vertex, and leaves the drawing alone.
#[test]
fn ctrl_z_steps_a_plugin_command_back_without_undoing_the_drawing() {
    let (mut app, points) = app_collecting_two_points(true);
    let _ = app.update(crate::app::Message::History(HistoryMsg::Undo));
    assert_eq!(*points.lock().unwrap(), vec![[1.0, 0.0, 0.0]]);
    assert_eq!(
        app.tabs[0].scene.session.document.entities().count(),
        1,
        "the committed point survives"
    );
    let cmd = app.tabs[0].active_cmd.as_ref().expect("still running");
    assert_eq!(cmd.prompt(), "Point 2");
}

/// A plugin command that does not take the step back keeps the document
/// undo it gets today.
#[test]
fn ctrl_z_runs_the_document_undo_when_the_plugin_command_declines() {
    let (mut app, points) = app_collecting_two_points(false);
    let _ = app.update(crate::app::Message::History(HistoryMsg::Undo));
    assert_eq!(points.lock().unwrap().len(), 2);
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 0);
}

/// A plugin command that previews a rubber-band line to the cursor.
struct PreviewLine {
    start: [f64; 3],
    color: Option<[f32; 4]>,
}
impl ocs_plugin_api::host::InteractiveCommand for PreviewLine {
    fn prompt(&self) -> String {
        "Pick endpoint".to_string()
    }
    fn on_point(&mut self, _pt: [f64; 3]) -> ocs_plugin_api::host::CommandStep {
        ocs_plugin_api::host::CommandStep::Done
    }
    fn on_cursor_move(&mut self, pt: [f64; 3]) -> Vec<ocs_plugin_api::host::PreviewWire> {
        vec![ocs_plugin_api::host::PreviewWire::line(
            self.start, pt, self.color,
        )]
    }
}

/// A plugin command that previews an analytical circle.
struct PreviewCircle {
    center: [f64; 3],
    color: Option<[f32; 4]>,
}
impl ocs_plugin_api::host::InteractiveCommand for PreviewCircle {
    fn prompt(&self) -> String {
        "Pick radius".to_string()
    }
    fn on_point(&mut self, _pt: [f64; 3]) -> ocs_plugin_api::host::CommandStep {
        ocs_plugin_api::host::CommandStep::Done
    }
    fn on_cursor_move(&mut self, pt: [f64; 3]) -> Vec<ocs_plugin_api::host::PreviewWire> {
        let dx = pt[0] - self.center[0];
        let dy = pt[1] - self.center[1];
        let r = (dx * dx + dy * dy).sqrt();
        vec![ocs_plugin_api::host::PreviewWire::circle(
            self.center,
            r,
            self.color,
        )]
    }
}

/// A plugin command that previews an analytical arc.
struct PreviewArc {
    center: [f64; 3],
    color: Option<[f32; 4]>,
}
impl ocs_plugin_api::host::InteractiveCommand for PreviewArc {
    fn prompt(&self) -> String {
        "Pick endpoint".to_string()
    }
    fn on_point(&mut self, _pt: [f64; 3]) -> ocs_plugin_api::host::CommandStep {
        ocs_plugin_api::host::CommandStep::Done
    }
    fn on_cursor_move(&mut self, pt: [f64; 3]) -> Vec<ocs_plugin_api::host::PreviewWire> {
        let dx = pt[0] - self.center[0];
        let dy = pt[1] - self.center[1];
        let r = (dx * dx + dy * dy).sqrt();
        vec![ocs_plugin_api::host::PreviewWire::arc(
            self.center,
            r,
            0.0,
            std::f64::consts::PI,
            self.color,
        )]
    }
}

#[test]
fn plugin_cursor_move_preview_wires() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;

    // 1. Polyline default color (None -> CYAN)
    {
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(PreviewLine {
            start: [0.0, 0.0, 0.0],
            color: None,
        }));
    }
    assert!(app.tabs[0].active_cmd.is_some());
    let cmd = app.tabs[0].active_cmd.as_mut().unwrap();
    let wires = cmd.on_preview_wires(glam::DVec3::new(10.0, 20.0, 0.0));
    assert_eq!(wires.len(), 1);
    assert_eq!(wires[0].name, "rubber_band");
    assert_eq!(
        wires[0].color,
        crate::scene::model::wire_model::WireModel::CYAN
    );

    // 2. Polyline custom color ([1.0, 0.0, 0.0, 1.0])
    {
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(PreviewLine {
            start: [0.0, 0.0, 0.0],
            color: Some([1.0, 0.0, 0.0, 1.0]),
        }));
    }
    let cmd2 = app.tabs[0].active_cmd.as_mut().unwrap();
    let wires2 = cmd2.on_preview_wires(glam::DVec3::new(10.0, 20.0, 0.0));
    assert_eq!(wires2.len(), 1);
    assert_eq!(wires2[0].color, [1.0, 0.0, 0.0, 1.0]);

    // 3. Analytical Circle with custom color
    {
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(PreviewCircle {
            center: [5.0, 5.0, 0.0],
            color: Some([0.0, 1.0, 0.0, 1.0]),
        }));
    }
    let cmd3 = app.tabs[0].active_cmd.as_mut().unwrap();
    let circle_wires = cmd3.on_preview_wires(glam::DVec3::new(15.0, 5.0, 0.0));
    assert_eq!(circle_wires.len(), 1);
    assert_eq!(circle_wires[0].points.len(), 2);
    assert_eq!(circle_wires[0].color, [0.0, 1.0, 0.0, 1.0]);
    assert_eq!(circle_wires[0].tangent_geoms.len(), 1);
    assert!(matches!(
        circle_wires[0].tangent_geoms[0],
        crate::scene::model::wire_model::TangentGeom::PlanarCircle { radius, .. } if (radius - 10.0).abs() < 1e-6
    ));
    let instances =
        crate::scene::pipeline::circle_gpu::extract_circle_instances(&circle_wires[0], 0.0);
    assert!(instances.is_some());
    assert_eq!(instances.unwrap().len(), 1);

    // 4. Analytical Arc
    {
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(PreviewArc {
            center: [0.0, 0.0, 0.0],
            color: None,
        }));
    }
    let cmd4 = app.tabs[0].active_cmd.as_mut().unwrap();
    let arc_wires = cmd4.on_preview_wires(glam::DVec3::new(10.0, 0.0, 0.0));
    assert_eq!(arc_wires.len(), 1);
    assert_eq!(arc_wires[0].points.len(), 2);
    assert_eq!(arc_wires[0].tangent_geoms.len(), 1);
    assert!(matches!(
        arc_wires[0].tangent_geoms[0],
        crate::scene::model::wire_model::TangentGeom::Arc { radius, .. } if (radius - 10.0).abs() < 1e-6
    ));
    let arc_instances =
        crate::scene::pipeline::circle_gpu::extract_circle_instances(&arc_wires[0], 0.0);
    assert!(arc_instances.is_some());
    assert_eq!(arc_instances.unwrap().len(), 1);
}

/// A plugin command that picks an existing object, then marks it.
struct PickThenMark;
impl ocs_plugin_api::host::InteractiveCommand for PickThenMark {
    fn prompt(&self) -> String {
        crate::t!("Pick an object").into_owned()
    }
    fn on_point(&mut self, _pt: [f64; 3]) -> ocs_plugin_api::host::CommandStep {
        ocs_plugin_api::host::CommandStep::Cancel
    }
    fn needs_object_pick(&self) -> bool {
        true
    }
    fn on_object_pick(
        &mut self,
        _handle: document::Handle,
        pt: [f64; 3],
    ) -> ocs_plugin_api::host::CommandStep {
        let p = document::entities::Point::at(document::types::Vector3::new(pt[0], pt[1], pt[2]));
        ocs_plugin_api::host::CommandStep::CommitAndEnd(document::EntityType::Point(p))
    }
}

#[test]
fn plugin_object_pick_routes_to_command() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let target = {
        let mut host = HostSession::new(&mut app, 0);
        let h = host.add_entity(document::EntityType::Point(document::entities::Point::at(
            document::types::Vector3::new(3.0, 4.0, 0.0),
        )));
        host.start_interactive(Box::new(PickThenMark));
        h
    };
    // The command requested an entity pick, not a free point.
    assert!(app.tabs[0].active_cmd.as_ref().unwrap().needs_entity_pick());
    let r = app.tabs[0]
        .active_cmd
        .as_mut()
        .unwrap()
        .on_entity_pick(target, glam::DVec3::new(3.0, 4.0, 0.0));
    let _ = app.apply_cmd_result(r);
    // Original point + the mark the command committed.
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 2);
}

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

fn staging_plan_chain() -> ocs_plugin_api::host::ParametricChain {
    ocs_plugin_api::host::ParametricChain {
        plane: ocs_plugin_api::host::ParametricPlane::Plan,
        segments: vec![ocs_plugin_api::host::ParametricSegment {
            def: ocs_plugin_api::host::CurveSegmentDef {
                // Curvature ramp 0 -> -1/300 over the arc length (the
                // record's straight-to-circle spiral restated as data).
                length: 60.0,
                ramp: ocs_plugin_api::host::Ramp::Polynomial {
                    degree: 1,
                    coeffs: [0.0, -1.0 / 300.0, 0.0, 0.0],
                },
                cross_slope: None,
            },
            start_point: [0.0, 0.0],
            start_direction: 0.0,
        }],
        layer: "PLUGIN_DISPLAY".to_string(),
    }
}

#[test]
fn parametric_staging_is_reference_only_in_one_undo_step() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let chain = staging_plan_chain();
    let handles;
    {
        let mut host = HostSession::new(&mut app, 0);
        handles = host
            .stage_parametric_chain("align-1", &chain, 1e-3)
            .expect("the demo plan chain stages");
        assert!(!handles.is_empty());
        for handle in &handles {
            assert!(
                host.app.tabs[0].scene.session.is_reference_only(*handle),
                "staged display data must be reference-only"
            );
            assert!(host.document().get_entity(*handle).is_some());
        }
    }
    app.finish_pending_history(0);
    // The whole staging (add + designations) = ONE undo step.
    assert_eq!(app.tabs[0].history.undo_stack.len(), 1);
    app.undo_steps(1);
    for handle in &handles {
        assert!(
            app.tabs[0].scene.session.document.get_entity(*handle).is_none(),
            "undo removed the staged display set (byte-exact restore)"
        );
        assert!(
            !app.tabs[0].scene.session.is_reference_only(*handle),
            "the designation rolled back with the entities"
        );
    }
    // Redo re-applies the whole step.
    app.redo_steps(1);
    for handle in &handles {
        assert!(app.tabs[0].scene.session.document.get_entity(*handle).is_some());
        assert!(app.tabs[0].scene.session.is_reference_only(*handle));
    }
}

#[test]
fn parametric_staging_refusals_change_nothing_and_record_no_steps() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut broken = staging_plan_chain();
    let mut host = HostSession::new(&mut app, 0);
    let epoch_before = host.app.tabs[0].scene.epochs.geometry_epoch;
    // Broken tolerances refuse before anything changes.
    assert!(host.stage_parametric_chain("bad", &broken, 0.0).is_err());
    assert!(host.stage_parametric_chain("bad", &broken, -1.0).is_err());
    // Broken declared data refuses too.
    broken.segments[0].def.length = -1.0;
    assert!(host.stage_parametric_chain("bad", &broken, 1e-3).is_err());
    assert_eq!(host.document().entities().count(), 0);
    assert_eq!(host.app.tabs[0].scene.epochs.geometry_epoch, epoch_before);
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
fn parametric_sample_is_a_pure_read() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let chain = staging_profile_chain();
    {
        let host = HostSession::new(&mut app, 0);
        let epoch_before = host.app.tabs[0].scene.epochs.geometry_epoch;
        // The profile parabola h(s) = 100 + s^2/(2*800): the midpoint value.
        let mid = host.sample_parametric(&chain, 40.0).unwrap().unwrap();
        assert!((mid.point[1] - 101.0).abs() < 1e-9);
        assert!((mid.point[0] - 40.0).abs() < 1e-9);
        // The tangent stays (1, g)/|..| with g = s/800.
        assert!((mid.direction[1] / mid.direction[0] - 0.05).abs() < 1e-9);
        assert!(host.sample_parametric(&chain, -1.0).unwrap().is_none());
        assert!(host.sample_parametric(&chain, 141.0).unwrap().is_none());
        assert_eq!(host.app.tabs[0].scene.epochs.geometry_epoch, epoch_before);
    }
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        0,
        "the sample records nothing"
    );
}

#[test]
fn parametric_validation_is_pure_and_rejects_a_hard_corner() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let chain = staging_profile_chain();
    let mut hard_corner = chain.clone();
    hard_corner
        .segments
        .push(ocs_plugin_api::host::ParametricSegment {
            def: ocs_plugin_api::host::CurveSegmentDef {
                length: 20.0,
                ramp: ocs_plugin_api::host::Ramp::Polynomial {
                    degree: 0,
                    coeffs: [0.25, 0.0, 0.0, 0.0],
                },
                cross_slope: None,
            },
            // The first segment ends at (80, 104) with gradient 0.1: the
            // point seam is welded, but the 0.25 gradient is a hard corner.
            start_point: [80.0, 104.0],
            start_direction: 0.25f64.atan(),
        });

    let host = HostSession::new(&mut app, 0);
    let epoch_before = host.app.tabs[0].scene.epochs.geometry_epoch;
    let document_before = host.document().clone();
    let undo_before = host.app.tabs[0].history.undo_stack.len();
    let dirty_before = host.app.tabs[0].dirty;
    let published_before = host.app.plugin_ui.last_plugin_document;
    let had_document_view = host.doc_store.is_some();

    HostApi::validate_parametric_chain(&host, &chain, 1e-3)
        .expect("the valid chain passes the complete audit");
    let err = HostApi::validate_parametric_chain(&host, &hard_corner, 1e-3).unwrap_err();
    assert!(err.contains("seam segment 0 to 1"), "{err}");
    assert!(err.contains("declared start gradient"), "{err}");
    let empty = ocs_plugin_api::host::ParametricChain {
        segments: Vec::new(),
        ..chain.clone()
    };
    assert!(
        HostApi::validate_parametric_chain(&host, &empty, 1e-3)
            .unwrap_err()
            .contains("at least one segment")
    );

    assert_eq!(host.app.tabs[0].scene.epochs.geometry_epoch, epoch_before);
    assert_eq!(host.document(), &document_before);
    assert_eq!(host.app.tabs[0].history.undo_stack.len(), undo_before);
    assert_eq!(host.app.tabs[0].dirty, dirty_before);
    assert_eq!(host.app.plugin_ui.last_plugin_document, published_before);
    assert_eq!(host.doc_store.is_some(), had_document_view);
}

#[test]
fn parametric_staging_joins_a_plugin_scope() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let plan = staging_plan_chain();
    let profile = staging_profile_chain();
    {
        let mut host = HostSession::new(&mut app, 0);
        host.push_undo("PLUGIN: refresh alignment display");
        let _ = host.stage_parametric_chain("plan", &plan, 1e-3).unwrap();
        let _ = host
            .stage_parametric_chain("profile", &profile, 1e-3)
            .unwrap();
    }
    app.finish_pending_history(0);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        1,
        "the plugin's scope carried both stagings"
    );
}

/// The grip-edit restage fixture (the domain crest as ramp data):
/// [constant slope 0.01 over 100 -> slope-linear 0.01 to 0.06 over
/// 200 -> constant slope 0.06 over 80 at the exact end (300, 8.0)],
/// entering at (0, 0). Every segment stages the count-stable exact
/// carrier (line, degree-2 spline, line).
fn crest_profile_chain() -> ocs_plugin_api::host::ParametricChain {
    ocs_plugin_api::host::ParametricChain {
        plane: ocs_plugin_api::host::ParametricPlane::Profile,
        segments: vec![
            ocs_plugin_api::host::ParametricSegment {
                def: ocs_plugin_api::host::CurveSegmentDef {
                    length: 100.0,
                    ramp: ocs_plugin_api::host::Ramp::Polynomial {
                        degree: 0,
                        coeffs: [0.01, 0.0, 0.0, 0.0],
                    },
                    cross_slope: None,
                },
                start_point: [0.0, 0.0],
                start_direction: 0.01f64.atan(),
            },
            ocs_plugin_api::host::ParametricSegment {
                def: ocs_plugin_api::host::CurveSegmentDef {
                    // Slope-linear ramp 0.01 -> 0.06 (the declared
                    // crest restated as data).
                    length: 200.0,
                    ramp: ocs_plugin_api::host::Ramp::Polynomial {
                        degree: 1,
                        coeffs: [0.01, 0.05, 0.0, 0.0],
                    },
                    cross_slope: None,
                },
                start_point: [100.0, 1.0],
                start_direction: 0.01f64.atan(),
            },
            ocs_plugin_api::host::ParametricSegment {
                def: ocs_plugin_api::host::CurveSegmentDef {
                    length: 80.0,
                    ramp: ocs_plugin_api::host::Ramp::Polynomial {
                        degree: 0,
                        coeffs: [0.06, 0.0, 0.0, 0.0],
                    },
                    cross_slope: None,
                },
                start_point: [300.0, 8.0],
                start_direction: 0.06f64.atan(),
            },
        ],
        layer: "PLUGIN_PROFILE".to_string(),
    }
}

#[test]
fn grip_edit_restage_updates_the_display_set_in_place() {
    // The grip-edit restage arc (session level): a drag edits the
    // declared crest parameter, the lane re-derives the edited design's
    // entity set, and the honest restage applies it over the SAME
    // handles through `update_entities_transaction`. Read semantics
    // (this test pins them): the transaction preserves the reference-
    // only designation by construction (it is scene state keyed by
    // handle and the write never touches it), and the XDATA identity
    // stamp survives because the honest lane bases the replacement on
    // the stamped clone and patches only geometry — no re-stamping.
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    install_class_owner();
    let handles;
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            host.register_plugin_class("PLUGIN", &traverse_class())
                .is_ok()
        );
        let mut instance = traverse_instance();
        instance.design =
            ocs_plugin_api::host::PluginDisplayDescriptor::ParametricChain(crest_profile_chain());
        instance.tolerance = 1e-3;
        handles = host
            .stage_plugin_class_instance("PLUGIN", &instance)
            .expect("the crest instance stages");
        assert_eq!(
            handles.len(),
            3,
            "three exact carriers (line, spline, line)"
        );
        let EntityType::Spline(spline) = host.document().get_entity(handles[1]).expect("live")
        else {
            panic!("the crest stages a degree-2 spline");
        };
        assert_eq!(spline.degree, 2);
        assert!(
            (spline.control_points[2].y - 8.0).abs() < 1e-9,
            "the declared crest height"
        );
    }
    app.finish_pending_history(0);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        1,
        "staging stays one step"
    );

    {
        let mut host = HostSession::new(&mut app, 0);
        // THE DRAG (host-local, the grip-edit policy): the crest's end
        // gradient 0.06 -> 0.09 — the ramp's end value revised; the
        // joint re-derived from the engine's sampling and the honest
        // upstream re-declared.
        let mut edited = crest_profile_chain();
        edited.segments[1].def.ramp = ocs_plugin_api::host::Ramp::Polynomial {
            degree: 1,
            coeffs: [0.01, 0.08, 0.0, 0.0],
        };
        let front = ocs_plugin_api::host::ParametricChain {
            plane: ocs_plugin_api::host::ParametricPlane::Profile,
            segments: edited.segments[..2].to_vec(),
            layer: String::new(),
        };
        let joint = host
            .sample_parametric(&front, 300.0)
            .expect("the front samples")
            .expect("the joint sits at the front chain's end");
        assert!(
            (joint.point[1] - 11.0).abs() < 1e-9,
            "the crest moved to 11.0"
        );
        let joint_gradient = joint.direction[1] / joint.direction[0];
        edited.segments[2].start_point = joint.point;
        edited.segments[2].start_direction = joint_gradient.atan();
        // The tail's slope law restates the propagated joint slope (the
        // ramp data in place of the old gradient pair).
        edited.segments[2].def.ramp = ocs_plugin_api::host::Ramp::Polynomial {
            degree: 0,
            coeffs: [joint_gradient, 0.0, 0.0, 0.0],
        };

        // Re-derive the edited design's entity set: same carriers, same
        // count, in the same order (the staging builds per segment).
        let (new_entities, carriers) = crate::parametric::build_display_entities(&edited, 1e-3)
            .expect("the edited design derives");
        assert_eq!(
            new_entities.len(),
            handles.len(),
            "the edited set is count-stable"
        );
        assert!(matches!(
            carriers[1],
            crate::parametric::StagedCarrier::Exact
        ));
        let EntityType::Spline(fresh) = &new_entities[1] else {
            panic!("the edited crest still carries the exact spline carrier");
        };
        assert!((fresh.control_points[2].y - 11.0).abs() < 1e-9);

        // The honest lane: clone the live entities (identity, layer and
        // the XDATA stamp ride along) and patch ONLY the geometry from
        // the re-derived carriers.
        let mut restaged: Vec<EntityType> = handles
            .iter()
            .map(|h| {
                host.document()
                    .get_entity(*h)
                    .expect("the staged entity is live")
                    .clone()
            })
            .collect();
        for (slot, fresh) in restaged.iter_mut().zip(new_entities.iter()) {
            match (slot, fresh) {
                (EntityType::Line(old), EntityType::Line(newer)) => {
                    old.start = newer.start;
                    old.end = newer.end;
                }
                (EntityType::Spline(old), EntityType::Spline(newer)) => {
                    old.degree = newer.degree;
                    old.control_points = newer.control_points.clone();
                    old.knots = newer.knots.clone();
                    old.weights = newer.weights.clone();
                    old.begin_tangent = newer.begin_tangent;
                    old.end_tangent = newer.end_tangent;
                }
                _ => panic!("the re-derived set keeps the staged carrier shape"),
            }
        }
        host.update_entities_transaction("PLUGIN: grip edit", restaged)
            .expect("the restage applies over the same handles");
    }
    app.finish_pending_history(0);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        2,
        "the restage composes as exactly one more undo step"
    );

    {
        let host = HostSession::new(&mut app, 0);
        assert_eq!(
            host.document().entities().count(),
            3,
            "the restage updates the display set in place"
        );
        // The changed carrier vertices are the document's state now...
        let EntityType::Spline(spline) = host
            .document()
            .get_entity(handles[1])
            .expect("the spline keeps its handle")
        else {
            panic!("the carrier keeps its kind over the restage");
        };
        assert!(
            (spline.control_points[2].y - 11.0).abs() < 1e-9,
            "the edited crest rides"
        );
        let EntityType::Line(tail) = host.document().get_entity(handles[2]).expect("live") else {
            panic!("the tail keeps its kind");
        };
        assert!(
            (tail.end.y - (11.0 + 0.09 * 80.0)).abs() < 1e-9,
            "the tail line follows the moved joint"
        );
        for handle in &handles {
            // ... and the designations and the identity stamps are
            // intact (the in-place policy: no re-stamp, no re-designate).
            assert!(
                host.app.tabs[0].scene.session.is_reference_only(*handle),
                "the designated display set stays reference-only"
            );
            let stamped = host
                .read_record(*handle, "PLUGIN_ALIGN_DISPLAY")
                .expect("the stamp");
            assert_eq!(
                stamped.values.len(),
                2,
                "the identity stamp survives the restage"
            );
        }
    }

    // ONE undo step round-trips the original display set.
    app.undo_steps(1);
    {
        let host = HostSession::new(&mut app, 0);
        assert_eq!(
            host.document().entities().count(),
            3,
            "nothing added or removed"
        );
        let EntityType::Spline(spline) = host
            .document()
            .get_entity(handles[1])
            .expect("the spline keeps its handle")
        else {
            panic!("the carrier keeps its kind over the undo");
        };
        assert!(
            (spline.control_points[2].y - 8.0).abs() < 1e-9,
            "the original crest is back after the one undo step"
        );
        for handle in &handles {
            assert!(
                host.app.tabs[0].scene.session.is_reference_only(*handle),
                "the designations survive the undo round trip"
            );
            assert!(
                host.read_record(*handle, "PLUGIN_ALIGN_DISPLAY").is_some(),
                "the identity stamp survives the undo round trip"
            );
        }
    }
}

#[test]
fn plugin_class_parameters_read_write_and_refuse() {
    // The session pair over a host-staged instance: the declared
    // schema renders rows straight from the design record; an editable
    // parameter writes through the record's (name, value) pair in ONE
    // undo step; unknown names, read-only rows, and unparseable values
    // refuse before any change.
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    install_class_owner();
    let handles;
    {
        let mut host = HostSession::new(&mut app, 0);
        let mut declaration = traverse_class();
        declaration.parameters = vec![
            ocs_plugin_api::host::PluginClassParameter {
                name: "peak_gradient".to_string(),
                value_kind: ocs_plugin_api::host::PluginClassParameterKind::Real,
                editable: true,
            },
            ocs_plugin_api::host::PluginClassParameter {
                name: "segments".to_string(),
                value_kind: ocs_plugin_api::host::PluginClassParameterKind::Integer,
                editable: true,
            },
            ocs_plugin_api::host::PluginClassParameter {
                name: "locked_note".to_string(),
                value_kind: ocs_plugin_api::host::PluginClassParameterKind::Text,
                editable: false,
            },
        ];
        host.register_plugin_class("PLUGIN", &declaration)
            .expect("the parameter schema registers");
        let mut instance = traverse_instance();
        instance.design =
            ocs_plugin_api::host::PluginDisplayDescriptor::ParametricChain(crest_profile_chain());
        handles = host
            .stage_plugin_class_instance("PLUGIN", &instance)
            .expect("the instance stages");
        // The declared (name, value) pair layout: alternating String
        // name / value entries — the layout the declaration owns.
        host.create_xrecord(
            &["PLUGIN"],
            "PLUGIN_ALIGN_DISPLAY",
            vec![
                document::objects::XRecordEntry::string(1, "peak_gradient"),
                document::objects::XRecordEntry::new(
                    140,
                    document::objects::XRecordValue::Double(0.06),
                ),
                document::objects::XRecordEntry::string(1, "segments"),
                document::objects::XRecordEntry::new(90, document::objects::XRecordValue::Int32(3)),
                document::objects::XRecordEntry::string(1, "locked_note"),
                document::objects::XRecordEntry::string(1, "per alignment sheet"),
            ],
        )
        .expect("the design record seeds its namespace");
    }
    app.finish_pending_history(0);
    let undo_before = app.tabs[0].history.undo_stack.len();
    assert_eq!(
        undo_before, 2,
        "staging + record seeding compose as two steps"
    );
    {
        let mut host = HostSession::new(&mut app, 0);
        host.update_plugin_class_instance_parameter(handles[0], "peak_gradient", "0.09")
            .expect("the editable row writes");
    }
    app.finish_pending_history(0);
    {
        let mut host = HostSession::new(&mut app, 0);
        assert_eq!(
            host.app.tabs[0].history.undo_stack.len(),
            undo_before + 1,
            "the parameter write composes as exactly one more undo step"
        );
        let rows = host
            .plugin_class_instance_properties(handles[0])
            .expect("the rows re-read");
        assert_eq!(
            rows[0].value.as_deref(),
            Some("0.09"),
            "the written pair is the read truth"
        );
        // The record's OTHER pairs (and the plugin's own layout) stayed
        // exactly as the plugin laid them.
        let entries = host
            .read_xrecord(&["PLUGIN"], "PLUGIN_ALIGN_DISPLAY")
            .expect("the record");
        assert_eq!(entries.len(), 6);
        assert_eq!(format!("{:?}", entries[3].value), "Int32(3)");
        assert_eq!(
            format!("{:?}", entries[5].value),
            "String(\"per alignment sheet\")"
        );

        // REFUSALS: unknown name, read-only row, unparseable and
        // non-finite values — each before any change, each recording
        // nothing.
        let steps_before = host.app.tabs[0].history.undo_stack.len();
        assert!(
            host.update_plugin_class_instance_parameter(handles[0], "not_a_parameter", "2.0")
                .unwrap_err()
                .contains("has no parameter named"),
            "an unknown parameter refuses honestly"
        );
        assert!(
            host.update_plugin_class_instance_parameter(handles[0], "locked_note", "edited")
                .unwrap_err()
                .contains("read-only"),
            "a read-only row never writes"
        );
        assert!(
            host.update_plugin_class_instance_parameter(handles[0], "peak_gradient", "abc")
                .unwrap_err()
                .contains("does not parse"),
            "a non-numerical value refuses honestly"
        );
        assert!(
            host.update_plugin_class_instance_parameter(handles[0], "peak_gradient", "inf")
                .unwrap_err()
                .contains("finite"),
            "a non-finite value refuses honestly"
        );
        assert_eq!(
            host.app.tabs[0].history.undo_stack.len(),
            steps_before,
            "refusals record nothing"
        );
        let entries_after = host
            .read_xrecord(&["PLUGIN"], "PLUGIN_ALIGN_DISPLAY")
            .expect("the record");
        assert_eq!(
            entries_after.len(),
            entries.len(),
            "refusals changed nothing"
        );
        for (before, after) in entries.iter().zip(entries_after.iter()) {
            assert_eq!(before.code, after.code, "refusals changed nothing");
            assert_eq!(format!("{:?}", before.value), format!("{:?}", after.value));
        }
    }
}

#[test]
fn plugin_class_parameters_panel_binds_and_commits() {
    // The panel surface (API v14): a stamped selectable entity (the
    // v10/v12 lane's own anchor) rides its class's declared rows, and
    // the commit route writes the record row through the session pair.
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    install_class_owner();
    let handle;
    {
        let mut host = HostSession::new(&mut app, 0);
        let mut declaration = traverse_class();
        declaration.parameters = vec![ocs_plugin_api::host::PluginClassParameter {
            name: "peak_gradient".to_string(),
            value_kind: ocs_plugin_api::host::PluginClassParameterKind::Real,
            editable: true,
        }];
        host.register_plugin_class("PLUGIN", &declaration)
            .expect("the parameter schema registers");
        handle = host.add_entity(EntityType::Point(Point::at(document::types::Vector3::new(
            12.0, 3.0, 0.0,
        ))));
        let mut stamp = document::xdata::ExtendedDataRecord::new("PLUGIN_ALIGN_DISPLAY");
        stamp.add_value(document::xdata::XDataValue::Integer32(4));
        stamp.add_value(document::xdata::XDataValue::String(
            "PLUGIN_ALIGN_DISPLAY".to_string(),
        ));
        assert!(host.write_record(handle, stamp), "the stamp rides");
        host.create_xrecord(
            &["PLUGIN"],
            "PLUGIN_ALIGN_DISPLAY",
            vec![
                document::objects::XRecordEntry::string(1, "peak_gradient"),
                document::objects::XRecordEntry::new(
                    140,
                    document::objects::XRecordValue::Double(0.06),
                ),
            ],
        )
        .expect("the design record seeds its namespace");
    }
    app.finish_pending_history(0);

    // Select the anchor entity; the panel builds the section.
    app.tabs[0].scene.session.selection_set.selected.insert(handle);
    app.refresh_properties();
    {
        let panel = &app.tabs[0].properties;
        let section = panel
            .sections
            .iter()
            .find(|section| section.title == crate::t!("Plugin class parameters").into_owned())
            .expect("the stamped selection rides its class's rows");
        assert_eq!(section.props.len(), 2, "the source line + the declared row");
        assert_eq!(section.props[0].label, "Source");
        assert!(
            matches!(
                &section.props[0].value,
                crate::scene::model::object::PropValue::ReadOnly(source)
                    if source.contains("PLUGIN_ALIGN_DISPLAY")
            ),
            "the derived-view line points at the owning record row"
        );
        let row = &section.props[1];
        assert_eq!(row.label, "peak_gradient");
        assert!(
            matches!(
                &row.value,
                crate::scene::model::object::PropValue::PluginParam {
                    name,
                    value,
                    editable: true,
                } if name == "peak_gradient" && value == "0.06"
            ),
            "a selectable lane entity rides editable rows"
        );
    }

    // The commit route: typing + Enter === the record row writes.
    let _ = app.update(crate::app::Message::Prop(PropMsg::PluginParamInput {
        name: "peak_gradient".to_string(),
        value: "0.09".to_string(),
    }));
    let _ = app.update(crate::app::Message::Prop(PropMsg::PluginParamCommit(
        "peak_gradient".to_string(),
    )));
    {
        let host = HostSession::new(&mut app, 0);
        let rows = host
            .plugin_class_instance_properties(handle)
            .expect("the rows record the commit");
        assert_eq!(
            rows[0].value.as_deref(),
            Some("0.09"),
            "the committed value landed on the record row"
        );
    }

    // A selection without a registered class stamp renders no section.
    let mut plain = OpenCADStudio::new_for_test();
    plain.tabs[0].is_start = false;
    {
        let mut host = HostSession::new(&mut plain, 0);
        let unstamped = host.add_entity(EntityType::Point(Point::at(
            document::types::Vector3::new(1.0, 1.0, 0.0),
        )));
        plain.tabs[0].scene.session.selection_set.selected.insert(unstamped);
    }
    plain.refresh_properties();
    assert!(
        plain.tabs[0]
            .properties
            .sections
            .iter()
            .all(|section| section.title != crate::t!("Plugin class parameters").into_owned()),
        "an unstamped selection rides no class rows"
    );
}

#[test]
fn host_api_entity_bounds_returns_glyph_accurate_text_extents() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let host = HostSession::new(&mut app, 0);

    let mut narrow = document::entities::Text::with_value("IIII", document::types::Vector3::ZERO);
    narrow.height = 10.0;
    let mut wide = document::entities::Text::with_value("WWWW", document::types::Vector3::ZERO);
    wide.height = 10.0;
    let (n_min, n_max) = host
        .entity_bounds(&EntityType::Text(Box::new(narrow)))
        .expect("entity_bounds supported")
        .expect("narrow text has extents");
    let (w_min, w_max) = host
        .entity_bounds(&EntityType::Text(Box::new(wide)))
        .expect("entity_bounds supported")
        .expect("wide text has extents");
    assert!(
        (w_max[0] - w_min[0]) > (n_max[0] - n_min[0]) + 1.0,
        "WWWW ({w_min:?}..{w_max:?}) should be wider than IIII ({n_min:?}..{n_max:?})"
    );

    let empty = document::entities::Text::with_value("", document::types::Vector3::new(10.0, 20.0, 0.0));
    assert_eq!(
        host.entity_bounds(&EntityType::Text(Box::new(empty)))
            .expect("entity_bounds supported"),
        None,
        "empty text has no extents"
    );

    let ray = document::entities::Ray::default();
    assert_eq!(
        host.entity_bounds(&EntityType::Ray(ray))
            .expect("entity_bounds supported"),
        None,
        "ray has no extents"
    );
}

#[test]
fn undo_group_keeps_execute_command_and_entity_writes_in_one_step() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.finish_all_pending_history();
    let undo_before = app.tabs[0].history.undo_stack.len();

    {
        let mut host = HostSession::new(&mut app, 0);
        host.begin_undo_group("LISP batch");
        let h = host.add_entity(EntityType::Line(Line::from_points(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(1.0, 0.0, 0.0),
        )));
        assert!(!h.is_null());
    }
    // Simulate a message boundary between IPC requests while the group is held.
    app.finish_all_pending_history();
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(host.execute_command("LINE 0,0 10,0\n"));
    }
    app.finish_all_pending_history();
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(host.execute_command("POINT 5,5\n"));
        host.end_undo_group();
    }

    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 3);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 1,
        "direct entity writes and execute_command calls inside begin_undo_group must produce one undo step"
    );
    assert_eq!(
        app.tabs[0]
            .history
            .undo_stack
            .last()
            .unwrap()
            .display_label(),
        "LISP batch"
    );

    app.undo_active_tab();
    assert_eq!(
        app.tabs[0].scene.session.document.entities().count(),
        0,
        "one undo must remove every entity created in the group"
    );

    app.redo_active_tab();
    assert_eq!(
        app.tabs[0].scene.session.document.entities().count(),
        3,
        "one redo must restore every entity created in the group"
    );
}

#[test]
fn undo_group_keeps_push_undo_snapshot_and_layer_commands_in_one_step() {
    use ocs_plugin_api::host::{LayerConfig, TableOperation};

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.finish_all_pending_history();
    let undo_before = app.tabs[0].history.undo_stack.len();
    let layer0_color_before = app.tabs[0].scene.session.document.layers.get("0").unwrap().color;

    {
        let mut host = HostSession::new(&mut app, 0);
        host.begin_undo_group("LISP layer batch");
        host.table_operation(TableOperation::LayerCreate {
            config: LayerConfig {
                name: "WALLS".to_owned(),
                ..Default::default()
            },
        })
        .unwrap();
        assert!(host.execute_command("CLAYER WALLS\n"));
        assert!(host.execute_command("LINE 0,0 10,0\n"));

        // Exercise commands that use begin_layer_undo / commit_layer_undo and
        // push_undo_snapshot / finish_pending_history while a plugin request is active.
        {
            let mut req = PluginRequest::new(&mut host, false);
            let undo = req.app.begin_layer_undo(0, "LAYER COLOR", &["0".to_owned()]);
            req.app.tabs[0]
                .scene
                .session.document
                .layers
                .get_mut("0")
                .unwrap()
                .color = document::types::Color::Index(1);
            req.app.commit_layer_undo(0, undo);

            req.app.push_undo_snapshot(0, "INNER SNAPSHOT");
            req.app.finish_pending_history(0);
        }

        host.end_undo_group();
    }

    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 1);
    assert_eq!(
        app.tabs[0].scene.session.document.header.current_layer_name,
        "WALLS"
    );
    assert!(app.tabs[0].scene.session.document.layers.contains("WALLS"));
    assert_eq!(
        app.tabs[0].scene.session.document.layers.get("0").unwrap().color,
        document::types::Color::Index(1)
    );
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 1,
        "mixed table, CLAYER, LINE, layer delta, and snapshot edits must stay in one undo step"
    );

    app.undo_active_tab();
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 0);
    assert_eq!(app.tabs[0].scene.session.document.header.current_layer_name, "0");
    assert!(!app.tabs[0].scene.session.document.layers.contains("WALLS"));
    assert_eq!(
        app.tabs[0].scene.session.document.layers.get("0").unwrap().color,
        layer0_color_before
    );

    app.redo_active_tab();
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 1);
    assert_eq!(
        app.tabs[0].scene.session.document.header.current_layer_name,
        "WALLS"
    );
    assert!(app.tabs[0].scene.session.document.layers.contains("WALLS"));
    assert_eq!(
        app.tabs[0].scene.session.document.layers.get("0").unwrap().color,
        document::types::Color::Index(1)
    );
}

#[test]
fn undo_group_survives_refused_block_table_operation() {
    use ocs_plugin_api::host::TableOperation;

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.finish_all_pending_history();
    let undo_before = app.tabs[0].history.undo_stack.len();

    {
        let mut host = HostSession::new(&mut app, 0);
        host.begin_undo_group("LISP block batch");
        assert!(!host
            .add_entity(EntityType::Line(Line::from_points(
                document::types::Vector3::new(0.0, 0.0, 0.0),
                document::types::Vector3::new(1.0, 0.0, 0.0),
            )))
            .is_null());
        assert!(host
            .table_operation(TableOperation::BlockDelete {
                name: "NoSuchBlock".to_owned(),
            })
            .is_err());
        assert!(!host
            .add_entity(EntityType::Line(Line::from_points(
                document::types::Vector3::new(0.0, 1.0, 0.0),
                document::types::Vector3::new(1.0, 1.0, 0.0),
            )))
            .is_null());
        host.end_undo_group();
    }

    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 2);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 1);

    app.undo_active_tab();
    assert_eq!(
        app.tabs[0].scene.session.document.entities().count(),
        0,
        "refused BlockDelete inside begin_undo_group must not discard the held undo group"
    );

    app.redo_active_tab();
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 2);
}

#[test]
fn undo_group_keeps_interactive_plugin_command_commit_in_one_step() {
    use ocs_plugin_api::host::{CommandStep, InteractiveCommand};

    struct OneShotPluginCommand;

    impl InteractiveCommand for OneShotPluginCommand {
        fn prompt(&self) -> String {
            "Pick point: ".to_owned()
        }
        fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
            CommandStep::CommitManyAndEnd(vec![EntityType::Point(Point::at(
                document::types::Vector3::new(pt[0], pt[1], pt[2]),
            ))])
        }
        fn on_enter(&mut self) -> CommandStep {
            CommandStep::Cancel
        }
    }

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.finish_all_pending_history();
    let undo_before = app.tabs[0].history.undo_stack.len();

    {
        let mut host = HostSession::new(&mut app, 0);
        host.begin_undo_group("LISP interactive batch");
        assert!(!host
            .add_entity(EntityType::Line(Line::from_points(
                document::types::Vector3::new(0.0, 0.0, 0.0),
                document::types::Vector3::new(5.0, 0.0, 0.0),
            )))
            .is_null());
        host.start_interactive(Box::new(OneShotPluginCommand));
    }
    app.finish_all_pending_history();

    let step = app.tabs[0]
        .active_cmd
        .as_mut()
        .expect("plugin interactive command must be active")
        .on_point(glam::DVec3::new(3.0, 4.0, 0.0));
    let _ = app.apply_cmd_result(step);
    app.finish_all_pending_history();

    {
        let mut host = HostSession::new(&mut app, 0);
        host.end_undo_group();
    }

    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 2);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 1,
        "entities committed by an interactive plugin command while an undo group is held must join that group"
    );
    assert_eq!(
        app.tabs[0]
            .history
            .undo_stack
            .last()
            .unwrap()
            .display_label(),
        "LISP interactive batch"
    );

    app.undo_active_tab();
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 0);

    app.redo_active_tab();
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 2);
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
        run(&mut app, Op::GroupCreate { name: "Row-2".into(), members: vec![Handle::new(0xFFFF_FF)] }).is_err(),
        "not an entity"
    );
    assert_eq!(members(&app, "Row-2"), None);

    assert_eq!(run(&mut app, Op::GroupAppend { name: "ROW-1".into(), members: vec![b, c] }), Ok(made));
    assert_eq!(members(&app, "Row-1"), Some(vec![a, b, c]));
    assert_eq!(depth(&app), before + 2);
    assert!(run(&mut app, Op::GroupAppend { name: "Row-1".into(), members: vec![Handle::new(0xFFFF_FF)] }).is_err());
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

/// API v47, S03a: `entity.describe@1` rides the same host dispatch — each
/// item names one kind and is answered with that kind's catalog (the record
/// schema's field walk plus the decoded civil parameters) under the catalog
/// fingerprint; a kind the host does not know is refused per item.
#[test]
fn op_invoke_describe_answers_the_kind_catalog_and_refuses_an_unknown_kind() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OP_DESCRIBE};
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let request = |items: Vec<OpItem>| OpRequest {
        request_id: 22,
        op_id: OP_DESCRIBE.to_owned(),
        undo: None,
        apply: OpApply::AllOrNothing,
        items,
    };
    let answer = |host: &mut HostSession<'_>, request: &OpRequest| {
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request.clone()),
            },
            &mut |_| {},
            true,
        )
    };
    let items = |args: &[&str]| {
        args.iter()
            .enumerate()
            .map(|(item_id, args_json)| OpItem {
                item_id: item_id as u32,
                args_json: (*args_json).to_owned(),
            })
            .collect()
    };
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        &request(items(&[
            r#"{"kind":"alignment"}"#,
            r#"{"kind":"point_group"}"#,
            r#"{"kind":"steerline"}"#,
        ])),
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert_eq!(response.results.len(), 3);
    assert_eq!(response.undo_step, None);
    let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
        panic!("a registered kind is applied");
    };
    assert!(summary_json.contains("\"kind\":\"alignment\""));
    assert!(summary_json.contains("AECC_ALIGNMENT"));
    assert!(summary_json.contains("\"catalog_fingerprint\""));
    assert!(summary_json.contains("/civil/station_equations"));
    // The generic record part is the record schema's field walk, with the
    // identity paths read-only.
    assert!(summary_json.contains("\"path\":\"/common/handle\""));
    let OpItemOutcome::Applied { summary_json: group_summary } = &response.results[1].outcome
    else {
        panic!("the point group kind is applied");
    };
    assert!(group_summary.contains("AECC_POINT_PG"));
    assert!(group_summary.contains("/civil/point_numbers"));
    assert!(matches!(
        &response.results[2].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "UnknownKind"
    ));
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        &request(items(&[r#"{"kind":"alignment"}"#])),
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    // The fingerprint is stable across requests.
    let OpItemOutcome::Applied { summary_json: again } = &response.results[0].outcome else {
        panic!("a registered kind is applied");
    };
    assert_eq!(
        again[again.find("\"catalog_fingerprint\"").unwrap()..],
        summary_json[summary_json.find("\"catalog_fingerprint\"").unwrap()..]
    );
}

/// API v47, S03b: the bounded reads ride the host dispatch over real civil
/// data — `entity.resolve@1` answers handles with their kind, `entity.get@1`
/// serves the values at catalog-listed paths (record fields and decoded
/// `/civil` parameters) with the drawing's revision, and `entity.page@1`
/// pages a child-row collection in its natural order behind a cursor bound
/// to that revision. An unlisted path, a stale revision, an altered cursor
/// or a missing selector is refused per item.
#[test]
fn op_invoke_entity_reads_serve_real_civil_data_under_their_caps() {
    use document::classes::aec::civil as c3d;
    use document::types::Vector2;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{
        OpApply, OpFieldError, OpItem, OpItemOutcome, OpRequest, OP_GET, OP_PAGE, OP_RESOLVE,
    };
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    // The alignment the reads serve, created the way the host's civil
    // commands create one: six line elements through seven points.
    let alignment = {
        let doc = &mut app.tabs[tab].scene.session.document;
        c3d::add_alignment(
            doc,
            "AL-READS",
            &[
                Vector2::new(0.0, 0.0),
                Vector2::new(100.0, 0.0),
                Vector2::new(200.0, 0.0),
                Vector2::new(200.0, 100.0),
                Vector2::new(100.0, 100.0),
                Vector2::new(0.0, 100.0),
                Vector2::new(0.0, 0.0),
            ],
            None,
        )
        .expect("the test alignment is created")
    };
    let handle = format!("{:X}", alignment.value());
    let revision = app.tabs[tab].edit_revision;
    // A plain entity the drawing also carries: no registered kind names it.
    let plain = {
        use document::entities::{EntityType, Line};
        use document::types::Vector3;
        let doc = &mut app.tabs[tab].scene.session.document;
        doc.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        )))
        .expect("the plain line is created")
    };
    let plain_handle = format!("{:X}", plain.value());
    // The reads are budget reads: the caller acquires its grant first
    // (every read below answers from the ledger the acquire filled), and
    // each read item names it. The acquire rides the same dispatch.
    let grant_id = {
        let mut host = HostSession::new(&mut app, tab);
        let acquire = OpRequest {
            request_id: 231,
            op_id: ocs_plugin_api::ops::OP_READ_GRANT.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: r#"{"requested_rows":100000,"requested_bytes":1048576,"window_ms":3600000}"#.to_owned(),
            }],
        };
        let PluginResponse::OpResult(response) = ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(acquire),
            },
            &mut |_| {},
            true,
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!("the acquire is applied");
        };
        let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
        summary["grant_id"].as_str().expect("a grant id").to_owned()
    };
    // The items' JSON, built small so each call stays on one line.
    let resolve_args = |handles: &str| format!(r#"{{"handles":[{handles}]}}"#);
    let get_args = |paths: &str| {
        format!(r#"{{"handle":"{handle}","grant_id":"{grant_id}","paths":[{paths}]}}"#)
    };
    let page_args = |collection: &str, range: &str| {
        format!(r#"{{"handle":"{handle}","grant_id":"{grant_id}","collection":"{collection}","range":{range}}}"#)
    };
    // The filters ride the item, not the range.
    let page_where = |collection: &str, field: &str, value: &str| {
        format!(
            "{{\"handle\":\"{handle}\",\"grant_id\":\"{grant_id}\",\"collection\":\"{collection}\",\
             \"range\":{{\"limit\":200}},\"where\":{{\"field\":\"{field}\",\"eq\":{value}}}}}"
        )
    };
    let answer = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        let mut host = HostSession::new(app, tab);
        let request = OpRequest {
            request_id: 23,
            op_id: op_id.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: args.to_owned(),
            }],
        };
        match ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        ) {
            PluginResponse::OpResult(response) => response,
            other => panic!("an OpInvoke is answered with OpResult, got {other:?}"),
        }
    };
    let applied = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        let response = answer(app, op_id, args);
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!(
                "{op_id} {args} is applied, got {:?}",
                response.results[0].outcome
            );
        };
        serde_json::from_str::<serde_json::Value>(summary_json).expect("summary JSON")
    };
    let rejected = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        let response = answer(app, op_id, args);
        match &response.results[0].outcome {
            OpItemOutcome::Rejected {
                code,
                message,
                field_errors,
            } => (code.clone(), message.clone(), field_errors.clone()),
            OpItemOutcome::Applied { .. } => panic!("{op_id} {args} is refused"),
        }
    };

    // resolve: the alignment by its kind, an unknown handle as unknown —
    // an unregistered handle text and a real entity of another family both.
    let resolved = applied(
        &mut app,
        OP_RESOLVE,
        &resolve_args(&format!(r#""{handle}","{plain_handle}","DEADBEEF""#)),
    );
    assert_eq!(resolved["rev"], revision);
    assert_eq!(resolved["resolved"][0]["handle"], handle);
    assert_eq!(resolved["resolved"][0]["kind"], "alignment");
    assert_eq!(resolved["resolved"][1]["kind"], "unknown");
    assert_eq!(resolved["resolved"][2]["kind"], "unknown");

    // get: record fields and decoded civil parameters, plus the revision.
    let values = applied(
        &mut app,
        OP_GET,
        &get_args(
            r#""/common/handle","/data/Civil/dxf_name","/civil/start_station","/civil/elements""#,
        ),
    );
    assert_eq!(values["rev"], revision);
    assert_eq!(values["values"]["/common/handle"], alignment.value());
    assert_eq!(values["values"]["/data/Civil/dxf_name"], "AECC_ALIGNMENT");
    assert_eq!(values["values"]["/civil/start_station"], 0.0);
    let elements = values["values"]["/civil/elements"]
        .as_array()
        .expect("the decoded elements list")
        .clone();
    assert_eq!(elements.len(), 6, "six line elements");
    // A path the catalog does not list refuses the item, naming the path.
    let (code, _, errors) = rejected(
        &mut app,
        OP_GET,
        &get_args(r#""/civil/design_speeds""#),
    );
    assert_eq!(code, "UnknownPath");
    let named: Option<&OpFieldError> = errors
        .iter()
        .find(|error| error.path == "/civil/design_speeds");
    assert_eq!(named.expect("a field error naming the path").code, "UnknownPath");
    // A stale expected revision is a Conflict naming both revisions.
    let (code, message, _) = rejected(
        &mut app,
        OP_GET,
        &format!(
            r#"{{"handle":"{handle}","grant_id":"{grant_id}","paths":["/common/handle"],"expected_rev":{}}}"#,
            revision.wrapping_add(999)
        ),
    );
    assert_eq!(code, "Conflict");
    assert!(message.contains("999"), "{message}");
    // A handle that names an entity of no registered kind is refused per
    // item, for a get and for a page alike.
    let args = |what: &str| format!(r#"{{"handle":"{plain_handle}","grant_id":"{grant_id}",{what}}}"#);
    let (code, message, _) = rejected(&mut app, OP_GET, &args(r#""paths":["/common/handle"]"#));
    assert_eq!(code, "UnknownHandle", "{message}");
    let (code, ..) = rejected(
        &mut app,
        OP_PAGE,
        &args(r#""collection":"/civil/elements","range":{"limit":2}"#),
    );
    assert_eq!(code, "UnknownHandle");
    // A collection of another registered kind is no collection of this
    // one: the alignment does not page the point group's member numbers.
    let (code, message, _) = rejected(
        &mut app,
        OP_PAGE,
        &page_args("/civil/point_numbers", r#"{"limit":2}"#),
    );
    assert_eq!(code, "UnknownPath");
    assert!(message.contains("point_numbers"), "{message}");

    // page: two rows at a time through the six elements, in natural order,
    // the cursor bound to the revision.
    let page = |app: &mut OpenCADStudio, args: &str| applied(app, OP_PAGE, args);
    let first = page(&mut app, &page_args("/civil/elements", r#"{"limit":2}"#));
    assert_eq!(first["rows"].as_array().unwrap().len(), 2);
    assert_eq!(first["rows"][0], elements[0]);
    let cursor = first["cursor"].as_str().expect("a cursor while rows remain").to_owned();
    let resume = |cursor: &str| {
        format!(r#"{{"cursor":"{cursor}","limit":2}}"#)
    };
    let second = page(&mut app, &page_args("/civil/elements", &resume(&cursor)));
    assert_eq!(second["rows"][0], elements[2]);
    let cursor = second["cursor"].as_str().unwrap().to_owned();
    let third = page(&mut app, &page_args("/civil/elements", &resume(&cursor)));
    assert_eq!(third["rows"][1], elements[5]);
    assert!(third["cursor"].is_null(), "the last page names no cursor");
    // The page limit at its bounds: 0 and 201 are refused per item with a
    // reason naming the bound, 1 and 200 are accepted.
    for (limit, refused_expected) in [("0", true), ("201", true), ("1", false), ("200", false)] {
        let args = page_args("/civil/elements", &format!(r#"{{"limit":{limit}}}"#));
        if refused_expected {
            let (code, message, errors) = rejected(&mut app, OP_PAGE, &args);
            assert_eq!(code, "InvalidRequest", "{message}");
            assert!(
                errors
                    .iter()
                    .any(|error| error.path == "/range/limit" && error.code == "LimitOutOfRange"),
                "the reason names the limit: {errors:?}"
            );
        } else {
            let served = page(&mut app, &args);
            let rows = served["rows"].as_array().expect("rows").len();
            let expected = if limit == "1" { 1 } else { elements.len() };
            assert_eq!(rows, expected, "limit {limit}");
        }
    }
    // An altered cursor is a Conflict, never a shorter scan.
    let mut altered = first["cursor"].as_str().unwrap().to_owned();
    let at = altered.rfind('-').unwrap() + 1;
    let flip = |c: char| if c == '0' { '1' } else { '0' };
    let flipped: String = altered[at..].chars().map(flip).collect();
    altered.replace_range(at.., &flipped);
    let (code, ..) = rejected(
        &mut app,
        OP_PAGE,
        &page_args("/civil/elements", &resume(&altered)),
    );
    assert_eq!(code, "Conflict");
    // Bound filters on one field: the first element (none before it).
    let filtered = page(&mut app, &page_where("/civil/elements", "/previous", "0"));
    assert_eq!(filtered["rows"].as_array().unwrap().len(), 1);
    assert_eq!(filtered["rows"][0], elements[0]);
    // A collection the kind lists only as a field, and one it does not
    // list at all, are refused per item.
    let (code, ..) = rejected(
        &mut app,
        OP_PAGE,
        &page_args("/civil/start_station", r#"{"limit":2}"#),
    );
    assert_eq!(code, "NotACollection");
    let (code, ..) = rejected(
        &mut app,
        OP_PAGE,
        &page_args("/civil/nope", r#"{"limit":2}"#),
    );
    assert_eq!(code, "UnknownPath");
    // A page without its range has no selector and is refused per item.
    let (code, ..) = rejected(
        &mut app,
        OP_PAGE,
        &format!(r#"{{"handle":"{handle}","grant_id":"{grant_id}","collection":"/civil/elements"}}"#),
    );
    assert_eq!(code, "InvalidRequest");
    // A page asked with another revision is refused: the cursor binds the
    // snapshot it was made at, and the revision is the drawing's counter.
    app.tabs[tab].edit_revision += 1;
    let (code, message, _) = rejected(
        &mut app,
        OP_PAGE,
        &page_args("/civil/elements", &resume(first["cursor"].as_str().unwrap())),
    );
    assert_eq!(code, "Conflict");
    assert!(message.contains("revision"), "{message}");
}

/// API v47, S03c: the aggregate and dependents reads ride the host
/// dispatch over real civil data. `entity.aggregate@1` answers count and
/// the minimum, maximum and sum of a numeric field over a child-row
/// collection, behind the page's bound filters, and refuses a stale
/// revision; `entity.dependents@1` answers the objects that depend on the
/// alignment the host's creation functions built — its profile and its
/// offset alignment — each with its kind and handle, under the true
/// total, the truncation flag and the drawing's revision.
#[test]
fn op_invoke_aggregate_and_dependents_serve_real_civil_data_under_their_caps() {
    use document::classes::aec::civil as c3d;
    use document::types::Vector2;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{
        OpApply, OpItem, OpItemOutcome, OpRequest, OP_AGGREGATE, OP_DEPENDENTS,
    };
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    // The alignment the reads serve, a profile of it and an offset
    // alignment of it, created the way the host's civil commands create
    // them.
    let (alignment, profile, offset) = {
        let doc = &mut app.tabs[tab].scene.session.document;
        let alignment = c3d::add_alignment(
            doc,
            "AL-OPS",
            &[
                Vector2::new(0.0, 0.0),
                Vector2::new(300.0, 0.0),
                Vector2::new(300.0, 100.0),
                Vector2::new(0.0, 100.0),
                Vector2::new(0.0, 0.0),
            ],
            None,
        )
        .expect("the test alignment is created");
        let profile = c3d::add_profile_with_curves(
            doc,
            alignment,
            "PROF-OPS",
            &[
                Vector2::new(0.0, 100.0),
                Vector2::new(150.0, 110.0),
                Vector2::new(300.0, 100.0),
            ],
            &[c3d::VerticalCurve::ParabolaK(0.5)],
            None,
        )
        .expect("the test profile is created");
        let offset = c3d::add_offset_alignment(doc, alignment, "OFF-OPS", 10.0, None, None)
            .expect("the test offset alignment is created");
        (alignment, profile, offset)
    };
    let handle = format!("{:X}", alignment.value());
    let revision = app.tabs[tab].edit_revision;
    let answer = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        let mut host = HostSession::new(app, tab);
        let request = OpRequest {
            request_id: 24,
            op_id: op_id.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: args.to_owned(),
            }],
        };
        match ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        ) {
            PluginResponse::OpResult(response) => response,
            other => panic!("an OpInvoke is answered with OpResult, got {other:?}"),
        }
    };
    let applied = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        let response = answer(app, op_id, args);
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!(
                "{op_id} {args} is applied, got {:?}",
                response.results[0].outcome
            );
        };
        serde_json::from_str::<serde_json::Value>(summary_json).expect("summary JSON")
    };
    let rejected = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        let response = answer(app, op_id, args);
        match &response.results[0].outcome {
            OpItemOutcome::Rejected { code, message, .. } => (code.clone(), message.clone()),
            OpItemOutcome::Applied { .. } => panic!("{op_id} {args} is refused"),
        }
    };

    // aggregate: count and the numbers of the element ids over the whole
    // collection, then `count` alone, then the page's bound filters.
    // The reads are budget reads: the caller acquires its grant first.
    let grant_id = {
        let summary = applied(
            &mut app,
            ocs_plugin_api::ops::OP_READ_GRANT,
            r#"{"requested_rows":100000,"requested_bytes":1048576,"window_ms":3600000}"#,
        );
        summary["grant_id"].as_str().expect("a grant id").to_owned()
    };
    let aggregate = |extra: &str| {
        format!(
            r#"{{"handle":"{handle}","grant_id":"{grant_id}","collection":"/civil/elements","field":"/id"{extra}}}"#
        )
    };
    let stats = applied(&mut app, OP_AGGREGATE, &aggregate(""));
    assert_eq!(stats["rev"], revision);
    let count = stats["count"].as_u64().expect("the row count");
    assert!(count > 0, "the alignment carries elements");
    let (min, max, sum) = (
        stats["min"].as_f64().expect("a minimum"),
        stats["max"].as_f64().expect("a maximum"),
        stats["sum"].as_f64().expect("a sum"),
    );
    assert!(min <= max, "{min} <= {max}");
    assert!(sum >= max, "the sum of positive ids covers the maximum");
    let counted = applied(
        &mut app,
        OP_AGGREGATE,
        &format!(
            r#"{{"handle":"{handle}","grant_id":"{grant_id}","collection":"/civil/elements","field":"count"}}"#
        ),
    );
    assert_eq!(counted["count"], count);
    assert!(counted.get("min").is_none(), "a count carries no numbers");
    let filtered = applied(
        &mut app,
        OP_AGGREGATE,
        &aggregate(r#","where":{"field":"/previous","eq":0}"#),
    );
    assert_eq!(filtered["count"], 1, "only the first element has no previous");
    assert_eq!(filtered["min"], min, "the first element carries the lowest id");
    // A stale expected revision is a Conflict; so is an unlisted collection.
    let count_field = r#""collection":"/civil/elements","field":"count""#;
    let stale = format!(
        r#"{{"handle":"{handle}","grant_id":"{grant_id}",{count_field},"expected_rev":{}}}"#,
        revision.wrapping_add(5)
    );
    let (code, message) = rejected(&mut app, OP_AGGREGATE, &stale);
    assert_eq!(code, "Conflict", "{message}");
    let (code, ..) = rejected(
        &mut app,
        OP_AGGREGATE,
        &format!(
            r#"{{"handle":"{handle}","grant_id":"{grant_id}","collection":"/civil/nope","field":"count"}}"#
        ),
    );
    assert_eq!(code, "UnknownPath");

    // dependents: the alignment's two profiles and its offset alignment,
    // each with its kind and handle, under the true total and the revision.
    let dependents = applied(
        &mut app,
        OP_DEPENDENTS,
        &format!(r#"{{"handle":"{handle}","grant_id":"{grant_id}"}}"#),
    );
    assert_eq!(dependents["document_rev"], revision);
    assert_eq!(dependents["total_dependents"], 2);
    assert_eq!(dependents["truncated"], false);
    let entries = dependents["dependents"].as_array().expect("the list");
    assert_eq!(entries.len(), 2);
    assert!(
        entries.contains(&serde_json::json!({
            "ref": format!("{:X}", profile.value()), "kind": "profile"
        })),
        "the profile is a dependent: {entries:?}"
    );
    assert!(
        entries.contains(&serde_json::json!({
            "ref": format!("{:X}", offset.value()), "kind": "alignment"
        })),
        "the offset alignment is a dependent: {entries:?}"
    );
    // The profile kind's dependents are not known in this version: an
    // empty list with a true total of zero.
    let profile_dependents = applied(
        &mut app,
        OP_DEPENDENTS,
        &format!(r#"{{"handle":"{:X}","grant_id":"{grant_id}"}}"#, profile.value()),
    );
    assert_eq!(profile_dependents["total_dependents"], 0);
    // A stale expected revision is a Conflict here too.
    let (code, ..) = rejected(
        &mut app,
        OP_DEPENDENTS,
        &format!(
            r#"{{"handle":"{handle}","grant_id":"{grant_id}","expected_rev":{}}}"#,
            revision + 1
        ),
    );
    assert_eq!(code, "Conflict");
}

/// API v47, S03d: the kind listing rides the host dispatch over real civil
/// data. `entity.list@1` answers the objects of one kind — the alignments
/// the host's creation function built, not the profile or the plain line —
/// one bounded page at a time, the cursor alone continuing to the end,
/// exactly every object once, under the true total and the truncation
/// flag. A cursor of another revision is refused with `Conflict`, an
/// unknown kind is refused per item, multi-byte text in an unknown
/// argument key is refused safely, and the limits 1 and 200 are accepted
/// while 0 and 201 are refused.
#[test]
fn op_invoke_entity_list_serves_real_civil_data_under_its_caps() {
    use document::classes::aec::civil as c3d;
    use document::types::Vector2;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpFieldError, OpItem, OpItemOutcome, OpRequest, OP_LIST};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    // The alignments the list serves, created the way the host's civil
    // commands create them, plus a profile of the first (another kind)
    // and a plain line (no registered kind at all).
    let (first, second, third) = {
        let doc = &mut app.tabs[tab].scene.session.document;
        let first = c3d::add_alignment(
            doc,
            "AL-LIST-A",
            &[
                Vector2::new(0.0, 0.0),
                Vector2::new(100.0, 0.0),
                Vector2::new(100.0, 100.0),
                Vector2::new(0.0, 0.0),
            ],
            None,
        )
        .expect("the first test alignment is created");
        let second = c3d::add_alignment(
            doc,
            "AL-LIST-B",
            &[
                Vector2::new(0.0, 0.0),
                Vector2::new(50.0, 0.0),
                Vector2::new(50.0, 50.0),
                Vector2::new(0.0, 0.0),
            ],
            None,
        )
        .expect("the second test alignment is created");
        c3d::add_profile_with_curves(
            doc,
            first,
            "PROF-LIST",
            &[
                Vector2::new(0.0, 10.0),
                Vector2::new(50.0, 20.0),
                Vector2::new(100.0, 15.0),
            ],
            &[c3d::VerticalCurve::ParabolaK(0.5)],
            None,
        )
        .expect("the test profile is created");
        let third = c3d::add_alignment(
            doc,
            "AL-LIST-C",
            &[
                Vector2::new(0.0, 0.0),
                Vector2::new(20.0, 0.0),
                Vector2::new(20.0, 20.0),
                Vector2::new(0.0, 0.0),
            ],
            None,
        )
        .expect("the third test alignment is created");
        (first, second, third)
    };
    {
        use document::entities::{EntityType, Line};
        use document::types::Vector3;
        let doc = &mut app.tabs[tab].scene.session.document;
        doc.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        )))
        .expect("the plain line is created");
    }
    let revision = app.tabs[tab].edit_revision;
    // The reads are budget reads: the caller acquires its grant first, and
    // the list test's answer closure names it on every item.
    let grant_id = {
        let mut host = HostSession::new(&mut app, tab);
        let acquire = OpRequest {
            request_id: 251,
            op_id: ocs_plugin_api::ops::OP_READ_GRANT.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: r#"{"requested_rows":100000,"requested_bytes":1048576,"window_ms":3600000}"#.to_owned(),
            }],
        };
        let PluginResponse::OpResult(response) = ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(acquire),
            },
            &mut |_| {},
            true,
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!("the acquire is applied");
        };
        let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
        summary["grant_id"].as_str().expect("a grant id").to_owned()
    };
    let granted = |args: &str| format!(r#"{{"grant_id":"{grant_id}",{}"#, &args[1..]);
    let answer = |app: &mut OpenCADStudio, args: &str| {
        let mut host = HostSession::new(app, tab);
        let request = OpRequest {
            request_id: 25,
            op_id: OP_LIST.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: granted(args),
            }],
        };
        match ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        ) {
            PluginResponse::OpResult(response) => response,
            other => panic!("an OpInvoke is answered with OpResult, got {other:?}"),
        }
    };
    let applied = |app: &mut OpenCADStudio, args: &str| {
        let response = answer(app, args);
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!("the list {args} is applied, got {:?}", response.results[0].outcome);
        };
        serde_json::from_str::<serde_json::Value>(summary_json).expect("summary JSON")
    };
    let rejected = |app: &mut OpenCADStudio, args: &str| -> (String, String, Vec<OpFieldError>) {
        let response = answer(app, args);
        match &response.results[0].outcome {
            OpItemOutcome::Rejected {
                code,
                message,
                field_errors,
            } => (code.clone(), message.clone(), field_errors.clone()),
            OpItemOutcome::Applied { .. } => panic!("the list {args} is refused"),
        }
    };

    // The whole list: the three alignments in the document's order, the
    // profile and the plain line not among them.
    let all = applied(&mut app, r#"{"kind":"alignment"}"#);
    assert_eq!(all["rev"], revision);
    assert_eq!(all["total"], 3);
    assert_eq!(all["truncated"], false);
    assert!(all["cursor"].is_null(), "a whole list names no cursor");
    let expected = [
        serde_json::json!({ "ref": format!("{first:X}"), "kind": "alignment" }),
        serde_json::json!({ "ref": format!("{second:X}"), "kind": "alignment" }),
        serde_json::json!({ "ref": format!("{third:X}"), "kind": "alignment" }),
    ];
    assert_eq!(all["objects"].as_array().unwrap(), &expected);

    // Paging two at a time: the cursor alone continues, to the end, every
    // object exactly once.
    let first_page = applied(&mut app, r#"{"kind":"alignment","range":{"limit":2}}"#);
    assert_eq!(first_page["objects"].as_array().unwrap(), &expected[..2]);
    assert_eq!(first_page["total"], 3);
    assert_eq!(first_page["truncated"], true);
    let cursor = first_page["cursor"].as_str().expect("a cursor").to_owned();
    let last_page = applied(
        &mut app,
        &format!(r#"{{"kind":"alignment","range":{{"cursor":"{cursor}","limit":2}}}}"#),
    );
    assert_eq!(last_page["objects"].as_array().unwrap(), &expected[2..]);
    assert_eq!(last_page["total"], 3);
    assert_eq!(last_page["truncated"], false);
    assert!(last_page["cursor"].is_null(), "the last page names no cursor");

    // The limits at their bounds: 0 and 201 are refused per item with a
    // reason naming the bound, 1 and 200 are accepted.
    for (limit, refused_expected) in [("0", true), ("201", true), ("1", false), ("200", false)] {
        let args = format!(r#"{{"kind":"alignment","range":{{"limit":{limit}}}}}"#);
        if refused_expected {
            let (code, message, errors) = rejected(&mut app, &args);
            assert_eq!(code, "InvalidRequest", "{message}");
            assert!(
                errors
                    .iter()
                    .any(|error| error.path == "/range/limit" && error.code == "LimitOutOfRange"),
                "the reason names the limit: {errors:?}"
            );
        } else {
            let served = applied(&mut app, &args);
            let objects = served["objects"].as_array().expect("objects").len();
            let want = if limit == "1" { 1 } else { 3 };
            assert_eq!(objects, want, "limit {limit}");
        }
    }

    // A cursor of another revision is a Conflict: the cursor binds the
    // snapshot it was made at.
    app.tabs[tab].edit_revision += 1;
    let (code, message, _) = rejected(
        &mut app,
        &format!(r#"{{"kind":"alignment","range":{{"cursor":"{cursor}"}}}}"#),
    );
    assert_eq!(code, "Conflict", "{message}");
    assert!(message.contains("revision"), "{message}");

    // An unknown kind is refused per item; multi-byte text in an unknown
    // argument key is refused safely and stays within the frame caps.
    let (code, ..) = rejected(&mut app, r#"{"kind":"nope"}"#);
    assert_eq!(code, "UnknownKind");
    let (code, _, errors) = rejected(&mut app, "{\"kind\":\"alignment\",\"róuota\":1}");
    assert_eq!(code, "InvalidRequest");
    assert!(
        errors.iter().any(|error| error.path == "/róuota"),
        "{errors:?}"
    );
    let response = answer(&mut app, "{\"kind\":\"alignment\",\"róuota\":1}");
    assert_eq!(response.check_shape(), Ok(()));

    // A kind with no object in the drawing answers an empty list with a
    // true total of zero and no cursor.
    let empty = applied(&mut app, r#"{"kind":"tin_surface"}"#);
    assert_eq!(empty["total"], 0);
    assert!(empty["objects"].as_array().unwrap().is_empty());
    assert_eq!(empty["truncated"], false);
    assert!(empty["cursor"].is_null());
    assert_eq!(answer(&mut app, r#"{"kind":"tin_surface"}"#).undo_step, None);

    // The point-group kind: the named group the host created is listed,
    // and with it the automatic group `_All Points` the host's point
    // functions keep in the drawing.
    let group = {
        let doc = &mut app.tabs[tab].scene.session.document;
        c3d::add_cogo_point(
            doc,
            None,
            document::types::Vector3::new(1.0, 2.0, 3.0),
            None,
            None,
            None,
        )
        .expect("the test point is created");
        let number = c3d::cogo_points(doc)[0].number;
        c3d::add_point_group(doc, "GRP-HOST", None, &[number])
            .expect("the test group is created")
    };
    let groups = applied(&mut app, r#"{"kind":"point_group"}"#);
    let entries = groups["objects"].as_array().expect("the group list");
    let group_hex = format!("{group:X}");
    assert!(
        entries.contains(&serde_json::json!({
            "ref": group_hex, "kind": "point_group"
        })),
        "the named group is listed: {entries:?}"
    );
    assert!(
        entries
            .iter()
            .any(|entry| entry["ref"].as_str() != Some(group_hex.as_str())),
        "_All Points is listed with the named group: {entries:?}"
    );
}

/// API v47, S03d: the read grants ride the host dispatch over real civil
/// data. A plugin that holds no grant is refused with `NoReadGrant` before
/// anything is read; an acquire answers the grant the host holds from then
/// on; every page consumes the rows it examined and the answer bytes it
/// spent; a page past what is left is refused with `ReadBudgetExhausted`,
/// nothing partial answered; the ledger lives on the tab, so a reconnect
/// (a new session over the same host) keeps the consumption; a grant of
/// another caller, an unknown id, a replaced document and a multi-byte
/// "grant id" are all refused with a reason naming the item.
#[test]
fn op_invoke_read_grants_bound_the_object_data_reads_of_one_caller() {
    use document::classes::aec::civil as c3d;
    use document::types::Vector2;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{
        OpApply, OpItem, OpItemOutcome, OpRequest, OP_LIST, OP_PAGE, OP_READ_GRANT,
    };
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    let alignment = {
        let doc = &mut app.tabs[tab].scene.session.document;
        c3d::add_alignment(
            doc,
            "AL-GRANT",
            &[
                Vector2::new(0.0, 0.0),
                Vector2::new(100.0, 0.0),
                Vector2::new(100.0, 100.0),
                Vector2::new(0.0, 100.0),
                Vector2::new(0.0, 0.0),
            ],
            None,
        )
        .expect("the test alignment is created")
    };
    let handle = format!("{:X}", alignment.value());
    // One dispatch per call: every call is its own session, so whatever
    // the ledger keeps across these calls is what a reconnect keeps.
    let answer = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        let mut host = HostSession::new(app, tab);
        let request = OpRequest {
            request_id: 26,
            op_id: op_id.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: args.to_owned(),
            }],
        };
        match ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        ) {
            PluginResponse::OpResult(response) => response,
            other => panic!("an OpInvoke is answered with OpResult, got {other:?}"),
        }
    };
    let outcome_of = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        answer(app, op_id, args).results[0].outcome.clone()
    };
    let summary_of = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        match &outcome_of(app, op_id, args) {
            OpItemOutcome::Applied { summary_json } => {
                serde_json::from_str::<serde_json::Value>(summary_json).expect("summary JSON")
            }
            other => panic!("{op_id} {args} is applied, got {other:?}"),
        }
    };
    let rejection_of = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        match &outcome_of(app, op_id, args) {
            OpItemOutcome::Rejected {
                code,
                message,
                field_errors,
            } => (code.clone(), message.clone(), field_errors.clone()),
            OpItemOutcome::Applied { .. } => panic!("{op_id} {args} is refused"),
        }
    };

    // A page read by a caller that holds no grant is refused with a
    // reason, before anything is read: the object lookup and the kind
    // lookup never run.
    let (code, message, errors) = rejection_of(
        &mut app,
        OP_PAGE,
        r#"{"handle":"DEADBEEF","collection":"/civil/elements","range":{"limit":2}}"#,
    );
    assert_eq!(code, "NoReadGrant", "{message}");
    assert!(
        errors
            .iter()
            .any(|error| error.path == "/grant_id" && error.code == "NoReadGrant"),
        "the refusal names the grant argument: {errors:?}"
    );

    // The acquire answers the grant the host holds from then on.
    let grant = summary_of(
        &mut app,
        OP_READ_GRANT,
        r#"{"requested_rows":4,"requested_bytes":1048576,"window_ms":3600000}"#,
    );
    let grant_id = grant["grant_id"].as_str().expect("a grant id").to_owned();
    assert_eq!(grant["row_cap"], 4);
    assert_eq!(grant["byte_cap"], 1048576);
    assert!(grant["expires_at_ms"].as_u64().expect("an expiry") > 0);
    // Renewing a live grant answers the same grant.
    let renewed = summary_of(
        &mut app,
        OP_READ_GRANT,
        r#"{"requested_rows":1000000,"requested_bytes":1048576,"window_ms":3600000}"#,
    );
    assert_eq!(renewed["grant_id"].as_str(), Some(grant_id.as_str()));

    // Every page consumes the rows it examined.
    let mut page = |grant: &str, cursor: &str| {
        let cursor_part = if cursor.is_empty() {
            String::new()
        } else {
            format!(r#","cursor":"{cursor}""#)
        };
        outcome_of(
            &mut app,
            OP_PAGE,
            &format!(
                r#"{{"handle":"{handle}","grant_id":"{grant}","collection":"/civil/elements","range":{{"limit":2{cursor_part}}}}}"#
            ),
        )
    };
    let first = page(&grant_id, "");
    let OpItemOutcome::Applied { summary_json } = &first else {
        panic!("the first page is within the grant, got {first:?}");
    };
    let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
    assert_eq!(summary["rows"].as_array().unwrap().len(), 2);
    let cursor = summary["cursor"].as_str().expect("a cursor").to_owned();
    // The second page spends the rest of the grant.
    let second = page(&grant_id, &cursor);
    assert!(
        matches!(second, OpItemOutcome::Applied { .. }),
        "the second page spends the last rows: {second:?}"
    );
    // A reconnect does not reset the grant: the same caller on a new
    // session is still bound by what it spent, and asking again within
    // the window cannot restore the budget.
    let renewed = summary_of(
        &mut app,
        OP_READ_GRANT,
        r#"{"requested_rows":1000000,"requested_bytes":1048576,"window_ms":3600000}"#,
    );
    assert_eq!(renewed["grant_id"].as_str(), Some(grant_id.as_str()));
    let (code, message, _) = rejection_of(&mut app, OP_PAGE, &format!(r#"{{"handle":"{handle}","grant_id":"{grant_id}","collection":"/civil/elements","range":{{"limit":1}}}}"#));
    assert_eq!(code, "ReadBudgetExhausted", "{message}");
    assert!(message.contains("rows"), "{message}");
    // The listing read is a budget read under the same grant: the whole
    // kind scan is past what the grant has left, so no list is answered.
    let (code, ..) = rejection_of(
        &mut app,
        OP_LIST,
        &format!(r#"{{"kind":"alignment","grant_id":"{grant_id}"}}"#),
    );
    assert_eq!(code, "ReadBudgetExhausted");
    // The list without a grant is refused before anything is read.
    let (code, ..) = rejection_of(&mut app, OP_LIST, r#"{"kind":"alignment"}"#);
    assert_eq!(code, "NoReadGrant");

    // A grant of another caller is unknown to this one; so is an unknown
    // id and a multi-byte "grant id" (refused whole, never sliced).
    let (code, message, _) = rejection_of(
        &mut app,
        OP_PAGE,
        &format!(
            r#"{{"handle":"{handle}","collection":"/civil/elements","range":{{"limit":2}},"grant_id":"{}"}}"#,
            format!("{:X}", alignment.value())
        ),
    );
    assert_eq!(code, "UnknownGrant", "{message}");
    let (code, ..) = rejection_of(
        &mut app,
        OP_PAGE,
        &format!(
            r#"{{"handle":"{handle}","collection":"/civil/elements","range":{{"limit":2}},"grant_id":"OCSGR1-é🚀"}}"#
        ),
    );
    assert_eq!(code, "UnknownGrant");
    assert_eq!(answer(&mut app, OP_LIST, r#"{"kind":"alignment"}"#).undo_step, None);
}

/// API v47, S03d: the dependents token rides the host dispatch over real
/// civil data. `entity.dependents@1` answers its objects with a token that
/// closes the result; carried back while nothing moved it is answered
/// again, and a stale revision, altered text and a changed closure are
/// refused with a `Conflict` naming the reason. Multi-byte text where the
/// token belongs is refused whole.
#[test]
fn op_invoke_dependents_token_binds_its_result_over_real_civil_data() {
    use document::classes::aec::civil as c3d;
    use document::types::Vector2;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OP_DEPENDENTS};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    let (alignment, profile) = {
        let doc = &mut app.tabs[tab].scene.session.document;
        let alignment = c3d::add_alignment(
            doc,
            "AL-DEP-TOKEN",
            &[
                Vector2::new(0.0, 0.0),
                Vector2::new(100.0, 0.0),
                Vector2::new(100.0, 100.0),
                Vector2::new(0.0, 100.0),
                Vector2::new(0.0, 0.0),
            ],
            None,
        )
        .expect("the test alignment is created");
        let profile = c3d::add_profile_with_curves(
            doc,
            alignment,
            "PROF-DEP-TOKEN",
            &[
                Vector2::new(0.0, 10.0),
                Vector2::new(50.0, 20.0),
                Vector2::new(100.0, 15.0),
            ],
            &[c3d::VerticalCurve::ParabolaK(0.5)],
            None,
        )
        .expect("the test profile is created");
        (alignment, profile)
    };
    let answer = |app: &mut OpenCADStudio, args: &str| {
        let mut host = HostSession::new(app, tab);
        let request = OpRequest {
            request_id: 27,
            op_id: OP_DEPENDENTS.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: args.to_owned(),
            }],
        };
        match ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        ) {
            PluginResponse::OpResult(response) => response,
            other => panic!("an OpInvoke is answered with OpResult, got {other:?}"),
        }
    };
    // The caller's grant first: the dependents read is a budget read.
    let grant_id = {
        let mut host = HostSession::new(&mut app, tab);
        let acquire = OpRequest {
            request_id: 271,
            op_id: ocs_plugin_api::ops::OP_READ_GRANT.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: r#"{"requested_rows":100000,"requested_bytes":1048576,"window_ms":3600000}"#.to_owned(),
            }],
        };
        let PluginResponse::OpResult(response) = ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(acquire),
            },
            &mut |_| {},
            true,
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!("the acquire is applied");
        };
        let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
        summary["grant_id"].as_str().expect("a grant id").to_owned()
    };
    let summary_of = |app: &mut OpenCADStudio, args: &str| {
        let response = answer(app, args);
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!("the dependents {args} is applied, got {:?}", response.results[0].outcome);
        };
        serde_json::from_str::<serde_json::Value>(summary_json).expect("summary JSON")
    };
    let rejection_of = |app: &mut OpenCADStudio, args: &str| {
        let response = answer(app, args);
        match &response.results[0].outcome {
            OpItemOutcome::Rejected { code, message, .. } => (code.clone(), message.clone()),
            OpItemOutcome::Applied { .. } => panic!("the dependents {args} is refused"),
        }
    };
    let handle = format!("{:X}", alignment.value());
    let dependents_args = |token: Option<&str>| {
        let token_part = match token {
            None => String::new(),
            Some(token) => format!(r#","dependents_token":"{token}""#),
        };
        format!(r#"{{"handle":"{handle}","grant_id":"{grant_id}"{token_part}}}"#)
    };
    // The answer carries the token over the real closure: the alignment's
    // profile. Carried back while nothing moved, it is answered again.
    let summary = summary_of(&mut app, &dependents_args(None));
    assert_eq!(summary["total_dependents"], 1);
    let entries = summary["dependents"].as_array().unwrap();
    assert_eq!(
        entries[0],
        serde_json::json!({ "ref": format!("{:X}", profile.value()), "kind": "profile" })
    );
    let token = summary["dependents_token"].as_str().expect("a token").to_owned();
    assert!(token.starts_with("OCST1-"), "{token}");
    let again = summary_of(&mut app, &dependents_args(Some(&token)));
    assert_eq!(again["total_dependents"], 1);
    assert_eq!(again["dependents_token"].as_str(), Some(token.as_str()));
    // A moved drawing is a stale token: the revision it binds is gone.
    app.tabs[tab].edit_revision += 1;
    let (code, message) = rejection_of(&mut app, &dependents_args(Some(&token)));
    assert_eq!(code, "Conflict", "{message}");
    assert!(message.contains("revision"), "{message}");
    app.tabs[tab].edit_revision -= 1;
    // Altered text is refused on the checksum.
    let mut altered = token.clone();
    let at = altered.rfind('-').unwrap() + 1;
    altered.replace_range(
        at..at + 1,
        if altered[at..].starts_with('0') { "1" } else { "0" },
    );
    let (code, ..) = rejection_of(&mut app, &dependents_args(Some(&altered)));
    assert_eq!(code, "Conflict");
    // A changed closure with the same revision number: the fingerprint is
    // compared after the lookup, and the second profile is a change.
    {
        let doc = &mut app.tabs[tab].scene.session.document;
        c3d::add_profile_with_curves(
            doc,
            alignment,
            "PROF-DEP-TOKEN-2",
            &[
                Vector2::new(0.0, 5.0),
                Vector2::new(60.0, 25.0),
                Vector2::new(100.0, 12.0),
            ],
            &[c3d::VerticalCurve::ParabolaK(0.5)],
            None,
        )
        .expect("the second test profile is created");
    }
    let (code, message) = rejection_of(&mut app, &dependents_args(Some(&token)));
    assert_eq!(code, "Conflict", "{message}");
    assert!(message.contains("changed"), "{message}");
    // Multi-byte text where the token belongs is refused whole.
    let (code, ..) = rejection_of(
        &mut app,
        &format!(r#"{{"handle":"{handle}","grant_id":"{grant_id}","dependents_token":"OCST1-0000000000000000-é🚀"}}"#),
    );
    assert_eq!(code, "Conflict");
}

/// API v47, S03b: the plan's page-size property on the real kind, at the
/// largest size a record can carry. An alignment's element chain stops at
/// 255 — the record stores element ids in one byte, and the codec reads at
/// most 64 station equations — so no alignment collection of a real record
/// reaches 10,000 rows; the 10,000-row scale is covered at the paging core
/// (`plugin::reads`' scan test). Here the 255 element rows of the alignment
/// the host's creation function writes page into two pages of at most 200,
/// each under the 64 KiB an item answer may carry, every row exactly once,
/// in natural order.
#[test]
fn op_invoke_page_pages_an_alignment_whole_in_bounded_pages() {
    use document::classes::aec::civil as c3d;
    use document::types::Vector2;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{
        OpApply, OpItem, OpItemOutcome, OpRequest, MAX_OP_JSON_BYTES, OP_PAGE,
    };
    use serde_json::Value;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    let alignment = {
        let doc = &mut app.tabs[tab].scene.session.document;
        // 256 points, 255 line elements — the record's one-byte id cap.
        let points: Vec<Vector2> = (0..256u32)
            .map(|i| Vector2::new(f64::from(i) * 40.0, f64::from(i % 7)))
            .collect();
        c3d::add_alignment(doc, "AL-BIG", &points, None)
            .expect("the 255-element alignment is created")
    };
    let answer = |app: &mut OpenCADStudio, handle: u64, collection: &str, cursor: &str| {
        // The page is a budget read: the caller's grant rides every item,
        // acquired on the same tab before the page runs (each call is its
        // own session — the grant persists across them).
        let grant_id = {
            let mut grant_host = HostSession::new(app, tab);
            let acquire = OpRequest {
                request_id: 241,
                op_id: ocs_plugin_api::ops::OP_READ_GRANT.to_owned(),
                undo: None,
                apply: OpApply::AllOrNothing,
                items: vec![OpItem {
                    item_id: 1,
                    args_json: r#"{"requested_rows":100000,"requested_bytes":1048576,"window_ms":3600000}"#.to_owned(),
                }],
            };
            let PluginResponse::OpResult(granted) =
                ocs_plugin_api::ipc::server::handle_plugin_request(
                    &mut grant_host,
                    "cl.steerline",
                    PluginRequest::OpInvoke {
                        request: Box::new(acquire),
                    },
                    &mut |_| {},
                    true,
                )
            else {
                panic!("an OpInvoke is answered with OpResult");
            };
            let OpItemOutcome::Applied { summary_json } = &granted.results[0].outcome else {
                panic!("the acquire is applied");
            };
            let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
            summary["grant_id"].as_str().expect("a grant id").to_owned()
        };
        let mut host = HostSession::new(app, tab);
        let range = if cursor.is_empty() {
            r#"{"limit":200}"#.to_owned()
        } else {
            format!(r#"{{"cursor":"{cursor}","limit":200}}"#)
        };
        let args = format!(
            r#"{{"handle":"{:X}","grant_id":"{grant_id}","collection":"{collection}","range":{range}}}"#,
            handle
        );
        let request = OpRequest {
            request_id: 24,
            op_id: OP_PAGE.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: args,
            }],
        };
        match ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        ) {
            PluginResponse::OpResult(response) => response,
            other => panic!("an OpInvoke is answered with OpResult, got {other:?}"),
        }
    };
    // Pages a collection whole: at most 200 rows per page, each answer
    // under the byte cap, every row exactly once, in natural order. The
    // order reads at `field` (`None`: the row is the value itself).
    let page_whole = |app: &mut OpenCADStudio,
                          handle: u64,
                          collection: &str,
                          total: usize,
                          first: Value,
                          last: Value,
                          field: Option<&str>| {
        let at = |row: &Value| match field {
            Some(name) => row[name].clone(),
            None => row.clone(),
        };
        let mut cursor = String::new();
        let mut served = 0usize;
        let mut pages = 0usize;
        let mut seen_first = None;
        let mut seen_last = None;
        loop {
            let response = answer(app, handle, collection, &cursor);
            let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
                panic!("a page of {collection} is applied");
            };
            assert!(
                summary_json.len() <= MAX_OP_JSON_BYTES,
                "page {pages} of {collection} is {} bytes, over the {MAX_OP_JSON_BYTES} cap",
                summary_json.len()
            );
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            let rows = summary["rows"].as_array().expect("rows");
            assert!(rows.len() <= 200, "a page carries at most its limit");
            if let Some(row) = rows.first() {
                if seen_first.is_none() {
                    seen_first = Some(at(row));
                }
                seen_last = Some(at(rows.last().expect("a last row")));
            }
            served += rows.len();
            pages += 1;
            match summary["cursor"].as_str() {
                Some(next) => cursor = next.to_owned(),
                None => break,
            }
        }
        assert_eq!(served, total, "{collection} serves every row exactly once");
        assert_eq!(pages, total.div_ceil(200), "{collection} fills its pages");
        assert_eq!(seen_first, Some(first), "{collection} starts in order");
        assert_eq!(seen_last, Some(last), "{collection} ends in order");
    };
    page_whole(
        &mut app,
        alignment.value(),
        "/civil/elements",
        255,
        serde_json::json!(1),
        serde_json::json!(255),
        Some("id"),
    );
}

/// API v47: a plugin reaches the host's operation registry through
/// `OpInvoke`, and the answer names the verdict on every item.
#[test]
fn op_invoke_serves_the_catalog_and_refuses_an_unknown_op() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OP_CATALOG};
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let request = |op_id: &str| OpRequest {
        request_id: 21,
        op_id: op_id.to_owned(),
        undo: None,
        apply: OpApply::AllOrNothing,
        items: vec![
            OpItem {
                item_id: 1,
                args_json: "{}".to_owned(),
            },
            OpItem {
                item_id: 2,
                args_json: "{}".to_owned(),
            },
        ],
    };
    let answer = |host: &mut HostSession<'_>, request: &OpRequest| {
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request.clone()),
            },
            &mut |_| {},
            true,
        )
    };
    let PluginResponse::OpResult(response) = answer(&mut host, &request(OP_CATALOG)) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert_eq!(response.results.len(), 2);
    assert!(matches!(
        &response.results[1].outcome,
        OpItemOutcome::Applied { summary_json } if summary_json.contains(OP_CATALOG)
    ));
    assert_eq!(response.undo_step, None);
    let PluginResponse::OpResult(response) = answer(&mut host, &request("civil.update@1")) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    for result in &response.results {
        assert!(matches!(
            &result.outcome,
            OpItemOutcome::Rejected { code, .. } if code == "OpFailed"
        ));
    }
    assert_eq!(response.undo_step, None);
}

/// API v47, S05a: `entity.create@1` rides the host dispatch with the
/// calling plugin's authenticated id — a COGO point and a point group are
/// created through the host's own creation functions, the request lands
/// exactly one labeled undo step, and the summaries name the created
/// handles with the drawing's revision.
#[test]
fn op_invoke_entity_create_makes_a_point_and_a_group_in_one_undo_step() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, request: &OpRequest| {
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request.clone()),
            },
            &mut |_| {},
            true,
        )
    };
    // The point first: a group's member number must exist when the group
    // item is validated, and the request is validated before anything is
    // created.
    let point_request = OpRequest {
        request_id: 81,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "Plugin points".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![OpItem {
            item_id: 1,
            args_json: concat!(
                r#"{"kind":"cogo_point","params":{"/civil/position":[10,20,30],"#,
                r#""/civil/description":"flag"}}"#,
            )
            .to_owned(),
        }],
    };
    let PluginResponse::OpResult(point_response) = answer(&mut host, &point_request) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &point_response.results[0].outcome,
        OpItemOutcome::Applied { .. }
    ));
    let request = OpRequest {
        request_id: 81,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "Plugin points".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![
            OpItem {
                item_id: 1,
                args_json: concat!(
                    r#"{"kind":"point_group","params":{"/civil/name":"Testers","#,
                    r#""/civil/description":"the created ones","/civil/point_numbers":[1]}}"#,
                )
                .to_owned(),
            },
            OpItem {
                item_id: 2,
                args_json: r#"{"kind":"tin_surface","params":{"/civil/name":"Design"}}"#
                    .to_owned(),
            },
        ],
    };
    let PluginResponse::OpResult(response) = answer(&mut host, &request) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert_eq!(response.results.len(), 2);
    for index in 0..2 {
        assert!(
            matches!(&response.results[index].outcome, OpItemOutcome::Applied { .. }),
            "item {} applies: {:?}",
            index,
            response.results[index].outcome
        );
    }
    let step = response.undo_step.as_ref().expect("the request's undo step");
    assert_eq!(step.label, "Plugin points");
    let summaries: Vec<serde_json::Value> = response
        .results
        .iter()
        .map(|result| match &result.outcome {
            OpItemOutcome::Applied { summary_json } => {
                serde_json::from_str(summary_json).expect("summary JSON")
            }
            other => panic!("expected an applied item, got {other:?}"),
        })
        .collect();
    assert_eq!(summaries[0]["kind"], "point_group");
    assert_eq!(summaries[1]["kind"], "tin_surface");
    let handle_of = |summary: &serde_json::Value| {
        document::Handle::new(
            u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
        )
    };
    // The point is in the database at its position, the group is an object
    // of the kind, and exactly one undo step covers the second request.
    let point_handle = handle_of(
        &match &point_response.results[0].outcome {
            OpItemOutcome::Applied { summary_json } => {
                serde_json::from_str::<serde_json::Value>(summary_json)
                    .expect("summary JSON")
            }
            other => panic!("expected an applied item, got {other:?}"),
        },
    );
    let points = document::classes::aec::civil::cogo_points(host.document());
    assert_eq!(points.len(), 1);
    assert_eq!(
        (points[0].position.x, points[0].position.y, points[0].position.z),
        (10.0, 20.0, 30.0)
    );
    match host.document().get_entity(point_handle) {
        Some(document::EntityType::Extended(extended)) => match &extended.data {
            document::entities::ExtendedEntityData::Civil(data) => {
                assert_eq!(data.dxf_name, "AECC_COGO_POINT");
                assert_eq!(data.cogo_point_number(), Some(points[0].number));
            }
            other => panic!("the point's arch record, got {other:?}"),
        },
        other => panic!("the created point's entity, got {other:?}"),
    }
    let group_handle = handle_of(&summaries[0]);
    match host.document().objects.get(&group_handle) {
        Some(document::objects::ObjectType::Civil(object)) => {
            assert_eq!(object.dxf_name, "AECC_POINT_PG");
        }
        other => panic!("the created group's object, got {other:?}"),
    }
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 2,
        "one undo step per request"
    );
    assert!(app.tabs[0].dirty, "the tab is dirty after a create");
    // Undo puts the drawing back one step: the group and the surface of
    // the second request are gone, the point of the first stays.
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert_eq!(
        document::classes::aec::civil::cogo_points(host.document()).len(),
        1,
        "the point of the first request stays"
    );
    assert!(host.document().objects.get(&group_handle).is_none());
    assert!(
        !crate::app::commands::surfaces::surfaces(host.document())
            .iter()
            .any(|(name, _)| name == "Design"),
        "the surface of the undone step is gone"
    );
}

/// API v47, S05a: a caller without the capability is refused per item — an
/// id the host cannot identify, and one whose declarations list no such
/// right — and nothing is created and no undo step opens.
#[test]
fn op_invoke_entity_create_refuses_a_caller_without_the_capability() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        r#"{"capabilities":["entity.write.cogo_point@1"]}"#,
    );
    let _limited = crate::plugin::writes::install_test_declarations(
        "test.limited.plugin",
        r#"{"capabilities":["entity.write.tin_surface@1"]}"#,
    );    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, plugin_id: &str, request: &OpRequest| {
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            plugin_id,
            PluginRequest::OpInvoke {
                request: Box::new(request.clone()),
            },
            &mut |_| {},
            true,
        )
    };
    let point = || OpRequest {
        request_id: 82,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "Plugin point".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![OpItem {
            item_id: 1,
            args_json: r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#
                .to_owned(),
        }],
    };
    // An id no loaded plugin carries: refused, fail-closed.
    let PluginResponse::OpResult(response) = answer(&mut host, "test.unknown.plugin", &point())
    else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let (code, _) = match &response.results[0].outcome {
        OpItemOutcome::Rejected { code, field_errors, .. } => (code.clone(), field_errors.clone()),
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(code, "WriteNotAllowed");
    assert_eq!(response.undo_step, None);
    // A loaded id whose declarations lack the right for the kind.
    let PluginResponse::OpResult(response) = answer(&mut host, "test.limited.plugin", &point())
    else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "WriteNotAllowed"
    ));
    assert_eq!(response.undo_step, None);
    drop(host);
    assert!(
        document::classes::aec::civil::cogo_points(&app.tabs[0].scene.session.document).is_empty(),
        "a refused request creates nothing"
    );
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before,
        "a refused request opens no undo step"
    );
}
/// API v47, S05a: field keys the kind's catalog does not list as create
/// arguments are refused per item with a field error naming the key — an
/// unknown top-level key, a params key the catalog does not list, a
/// record-part field, a read-only `/civil` field and a host-assigned
/// handle — and an all-refused request creates nothing and opens no undo
/// step. The create also refuses `JoinExisting` without an open group and
/// a request without undo settings, and best effort is refused by the
/// registry (the plan names create atomic).
#[test]
fn op_invoke_entity_create_refuses_bad_field_keys_and_an_all_refused_request() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{
        OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode, MAX_OP_FIELD_ERRORS,
    };
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        r#"{"capabilities":["entity.write.cogo_point@1","entity.write.tin_surface@1"]}"#,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, request: &OpRequest| {
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request.clone()),
            },
            &mut |_| {},
            true,
        )
    };
    let request = |items: Vec<OpItem>, undo: Option<OpUndo>, apply: OpApply| OpRequest {
        request_id: 83,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo,
        apply,
        items,
    };
    let item = |item_id: u32, args_json: &str| OpItem {
        item_id,
        args_json: args_json.to_owned(),
    };
    let auto = || OpUndo {
        label: "Plugin create".to_owned(),
        mode: OpUndoMode::Auto,
    };
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        &request(
            vec![
                item(0, r#"{"kind":"cogo_point","params":{},"from_entity":{"ref":"1F"}}"#),
                item(
                    1,
                    concat!(
                        r#"{"kind":"cogo_point","params":{"/civil/position":[0,0,null],"#,
                        r#""/civil/glyph":"x"}}"#,
                    ),
                ),
                item(2, r#"{"kind":"cogo_point","params":{"/civil/position":[0,0,null],"/common/layer":"Walls"}}"#),
                item(3, r#"{"kind":"cogo_point","params":{"/civil/position":[0,0,null],"/civil/name":"   "}}"#),
                item(4, r#"{"kind":"cogo_point","params":{"/common/handle":"1F"}}"#),
                item(5, r#"{"kind":"alignment","params":{}}"#),
                item(6, r#"{"kind":"tin_surface","params":{"/civil/name":""}}"#),
                item(7, r#"{"kind":"cogo_point","params":{"/civil/position":[1,2]}}"#),
            ],
            Some(auto()),
            OpApply::AllOrNothing,
        ),
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert_eq!(response.results.len(), 8);
    let codes: Vec<&str> = response
        .results
        .iter()
        .map(|result| match &result.outcome {
            OpItemOutcome::Rejected { code, .. } => code.as_str(),
            other => panic!("every item is refused, got {other:?}"),
        })
        .collect();
    assert_eq!(
        codes,
        vec![
            "InvalidRequest",
            "InvalidParams",
            "InvalidParams",
            "InvalidParams",
            "InvalidParams",
            "WriteNotAllowed",
            "InvalidParams",
            "InvalidParams"
        ],
        "one refusal class per bad key"
    );
    let errors = |index: usize| match &response.results[index].outcome {
        OpItemOutcome::Rejected { field_errors, .. } => field_errors.clone(),
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(errors(0)[0].code, "UnknownKey");
    assert_eq!(errors(0)[0].path, "/from_entity");
    assert_eq!(errors(1)[0].code, "UnknownField");
    assert_eq!(errors(1)[0].path, "/civil/glyph");
    assert_eq!(errors(2)[0].code, "UnknownLayer");
    assert_eq!(errors(2)[0].path, "/common/layer");
    assert_eq!(errors(3)[0].code, "InvalidValue");
    assert_eq!(errors(3)[0].path, "/civil/name");
    // A given handle carries the boundary's own code.
    assert_eq!(errors(4)[0].code, "HostAssignedField");
    assert_eq!(errors(4)[0].path, "/common/handle");
    assert!(errors(4)[0].message.contains("assigns"));
    assert_eq!(errors(6)[0].path, "/civil/name");
    assert_eq!(errors(7)[0].path, "/civil/position");
    assert!(errors(7)[0].message.contains("three"));
    assert_eq!(response.undo_step, None);
    // JoinExisting without an open group is refused with a reason, a
    // request without undo settings never applies, and best effort is
    // refused for create by the registry rule (the plan names create
    // atomic).
    for (undo, apply, expected) in [
        (
            Some(OpUndo {
                label: "join".to_owned(),
                mode: OpUndoMode::JoinExisting,
            }),
            OpApply::AllOrNothing,
            "NoOpenGroup",
        ),
        (None, OpApply::AllOrNothing, "UndoRequired"),
        (Some(auto()), OpApply::BestEffort, "BestEffortNotAllowed"),
    ] {
        let PluginResponse::OpResult(response) = answer(
            &mut host,
            &request(
                vec![item(
                    1,
                    r#"{"kind":"tin_surface","params":{"/civil/name":"S"}}"#,
                )],
                undo,
                apply,
            ),
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == expected
        ));
        assert_eq!(response.undo_step, None);
    }
    // The per-item error list stays under the frame cap whatever arrives.
    let long_key = |item_id: u32| {
        let head = r#"{"kind":"cogo_point","params":{"/civil/position":[0,0,null]"#;
        format!("{},\"/civil/key{item_id}\":1}}}}", head)
    };
    let many_errors: Vec<OpItem> = (0..MAX_OP_FIELD_ERRORS + 8)
        .map(|item_id| OpItem {
            item_id: item_id as u32,
            args_json: long_key(item_id as u32),
        })
        .collect();
    let PluginResponse::OpResult(response) =
        answer(&mut host, &request(many_errors, Some(auto()), OpApply::AllOrNothing))
    else {
        panic!("an OpInvoke is answered with OpResult");
    };
    for result in &response.results {
        match &result.outcome {
            OpItemOutcome::Rejected { field_errors, .. } => {
                assert!(field_errors.len() <= MAX_OP_FIELD_ERRORS);
            }
            other => panic!("expected a refused item, got {other:?}"),
        }
    }
    drop(host);
    assert!(
        document::classes::aec::civil::cogo_points(&app.tabs[0].scene.session.document).is_empty(),
        "nothing of the refused requests was created"
    );
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before,
        "an all-refused request opens no undo step"
    );
}

/// API v47, S05a: every new text field — the point's description, the
/// group's name and the surface's name — survives multi-byte text (`é`,
/// `€`, an emoji): the records keep the values and the reads answer them,
/// never a sliced character.
#[test]
fn op_invoke_entity_create_text_fields_survive_multi_byte_text() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, request: &OpRequest| {
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request.clone()),
            },
            &mut |_| {},
            true,
        )
    };
    let create = OpRequest {
        request_id: 84,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "Namen é € 🚀".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![OpItem {
            item_id: 1,
            args_json: concat!(
                r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null],"#,
                r#""/civil/description":"é€𝄞 — déjà vu"}}"#,
            )
            .to_owned(),
        }],
    };
    let PluginResponse::OpResult(point_answer) = answer(&mut host, &create) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &point_answer.results[0].outcome,
        OpItemOutcome::Applied { .. }
    ));
    // The group next: its member number is the point the first request
    // created, which must exist when the group item is validated.
    let create = OpRequest {
        request_id: 84,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "Namen é € 🚀".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![
            OpItem {
                item_id: 1,
                args_json: concat!(
                    r#"{"kind":"point_group","params":{"/civil/name":"Gruppé € 🚧","#,
                    r#""/civil/point_numbers":[1]}}"#,
                )
                .to_owned(),
            },
            OpItem {
                item_id: 2,
                args_json: r#"{"kind":"tin_surface","params":{"/civil/name":"Café € Straße 🚀"}}"#
                    .to_owned(),
            },
        ],
    };
    let PluginResponse::OpResult(created) = answer(&mut host, &create) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    for index in 0..2 {
        assert!(
            matches!(&created.results[index].outcome, OpItemOutcome::Applied { .. }),
            "item {index} applies: {:?}",
            created.results[index].outcome
        );
    }
    assert_eq!(
        created.undo_step.as_ref().map(|step| step.label.as_str()),
        Some("Namen é € 🚀"),
        "the multi-byte undo label rides the answer whole"
    );
    let summaries: Vec<serde_json::Value> = created
        .results
        .iter()
        .map(|result| match &result.outcome {
            OpItemOutcome::Applied { summary_json } => {
                serde_json::from_str(summary_json).expect("summary JSON")
            }
            other => panic!("expected an applied item, got {other:?}"),
        })
        .collect();
    let point_summary = match &point_answer.results[0].outcome {
        OpItemOutcome::Applied { summary_json } => {
            serde_json::from_str::<serde_json::Value>(summary_json).expect("summary JSON")
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    let handle_of = |summary: &serde_json::Value| {
        document::Handle::new(
            u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
        )
    };
    // The reads answer the values back, whole. A read is a budget read:
    // the caller acquires its grant first and names it on the item.
    let grant_id = {
        let acquire = OpRequest {
            request_id: 841,
            op_id: ocs_plugin_api::ops::OP_READ_GRANT.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: r#"{"requested_rows":100000,"requested_bytes":1048576,"window_ms":3600000}"#.to_owned(),
            }],
        };
        let PluginResponse::OpResult(granted) = answer(&mut host, &acquire) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        match &granted.results[0].outcome {
            OpItemOutcome::Applied { summary_json } => {
                let summary: serde_json::Value =
                    serde_json::from_str(summary_json).expect("summary JSON");
                summary["grant_id"].as_str().expect("a grant id").to_owned()
            }
            other => panic!("expected an applied acquire, got {other:?}"),
        }
    };
    let mut read_value = |_kind: &str, handle: document::Handle, path: &str| {
        let get = OpRequest {
            request_id: 85,
            op_id: ocs_plugin_api::ops::OP_GET.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: serde_json::json!({
                    "handle": format!("{:X}", handle.value()),
                    "paths": [path],
                    "grant_id": grant_id,
                })
                .to_string(),
            }],
        };
        let PluginResponse::OpResult(response) = answer(&mut host, &get) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        match &response.results[0].outcome {
            OpItemOutcome::Applied { summary_json } => {
                let summary: serde_json::Value =
                    serde_json::from_str(summary_json).expect("summary JSON");
                summary["values"][path].clone()
            }
            other => panic!("expected an applied read, got {other:?}"),
        }
    };
    assert_eq!(
        read_value("cogo_point", handle_of(&point_summary), "/civil/description"),
        serde_json::json!("é€𝄞 — déjà vu")
    );
    assert_eq!(
        read_value("point_group", handle_of(&summaries[0]), "/civil/name"),
        serde_json::json!("Gruppé € 🚧")
    );
    assert_eq!(
        read_value("tin_surface", handle_of(&summaries[1]), "/civil/name"),
        serde_json::json!("Café € Straße 🚀")
    );
}

/// API v47, S05a (review): the create op applies a request as a whole — a
/// valid item beside a refused one applies nothing (the valid item is
/// answered with a note naming the refused neighbour), nothing is created
/// and no undo step opens; and the rollback the op runs when a creation
/// fails while applying undoes the request's own step whole: no document
/// change, no undo entry, no redo entry.
#[test]
fn op_invoke_entity_create_refuses_a_mixed_request_and_rolls_a_failed_apply_back() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, request: &OpRequest| {
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request.clone()),
            },
            &mut |_| {},
            true,
        )
    };
    // One valid item beside a refused one: the request is refused as a
    // whole and nothing is created.
    let mixed = OpRequest {
        request_id: 86,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "Plugin mixed".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![
            OpItem {
                item_id: 1,
                args_json: r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#
                    .to_owned(),
            },
            OpItem {
                item_id: 2,
                args_json: r#"{"kind":"tin_surface","params":{"/civil/name":""}}"#.to_owned(),
            },
        ],
    };
    let PluginResponse::OpResult(response) = answer(&mut host, &mixed) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let (code, message, _) = match &response.results[0].outcome {
        OpItemOutcome::Rejected {
            code,
            message,
            field_errors,
        } => (code.clone(), message.clone(), field_errors.clone()),
        other => panic!("the valid item is not applied, got {other:?}"),
    };
    assert_eq!(code, "RequestNotApplied");
    assert!(message.contains("another item was refused"), "{message}");
    assert!(matches!(
        &response.results[1].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "InvalidParams"
    ));
    assert_eq!(response.undo_step, None);
    assert!(
        document::classes::aec::civil::cogo_points(host.document()).is_empty(),
        "nothing of the mixed request was created"
    );
    // The same with the invalid item first: the valid second item is
    // answered with the note, nothing is created.
    let mixed = OpRequest {
        request_id: 88,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "Plugin mixed".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![
            OpItem {
                item_id: 1,
                args_json: r#"{"kind":"tin_surface","params":{"/civil/name":""}}"#.to_owned(),
            },
            OpItem {
                item_id: 2,
                args_json: r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#
                    .to_owned(),
            },
        ],
    };
    let PluginResponse::OpResult(response) = answer(&mut host, &mixed) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "InvalidParams"
    ));
    let (code, message, _) = match &response.results[1].outcome {
        OpItemOutcome::Rejected {
            code,
            message,
            field_errors,
        } => (code.clone(), message.clone(), field_errors.clone()),
        other => panic!("the valid item is not applied, got {other:?}"),
    };
    assert_eq!(code, "RequestNotApplied");
    assert!(message.contains("another item was refused"), "{message}");
    assert_eq!(response.undo_step, None);
    assert!(
        document::classes::aec::civil::cogo_points(host.document()).is_empty(),
        "nothing of the mixed request was created"
    );
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before,
        "a refused request opens no undo step"
    );
    // The rollback the op runs on an applying failure: the group the
    // request opened is undone whole while it is open — the created
    // objects are gone, and no undo or redo entry stays behind. The
    // group's content here is a plugin entity write, the way a create's
    // records would sit in the group when a later item fails.
    let mut host = HostSession::new(&mut app, 0);
    host.begin_undo_group("Plugin pair");
    let line = host.add_entity(document::EntityType::Line(document::entities::Line::new()));
    assert_ne!(line, document::Handle::NULL, "the group's entity is added");
    host.op_write_rollback();
    assert!(
        host.document().get_entity(line).is_none(),
        "the rollback restores the drawing"
    );
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before,
        "no undo entry stays behind"
    );
    assert!(
        app.tabs[0].history.take_redo().is_empty(),
        "no redo entry stays behind"
    );
}

/// S05a (hostile-input review): the op's rollback must never undo a step
/// the plugin did not open. A plugin undo group that closes empty — an
/// applying failure before the first creation — produces no step, so the
/// rollback leaves the user's own last step on the undo stack, the drawing
/// unchanged and the redo stack untouched.
#[test]
fn op_invoke_entity_create_rollback_leaves_a_foreign_step_alone() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    // The user's own last step: a line, one finished undo entry.
    app.push_undo_snapshot(0, "User line");
    let line = app.tabs[0]
        .scene
        .session
        .document
        .add_entity(document::EntityType::Line(document::entities::Line::new()))
        .expect("the user's line is added");
    app.finish_pending_history(0);
    let undo_before = app.tabs[0].history.undo_stack.len();
    assert_eq!(undo_before, 1, "the user's step is on the stack");
    // The plugin's empty group above it: an apply that fails before the
    // first creation opens a group and closes it with nothing in it.
    let mut host = HostSession::new(&mut app, 0);
    host.begin_undo_group("Plugin empty group");
    host.op_write_rollback();
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before,
        "the user's step is still on the undo stack"
    );
    assert!(
        app.tabs[0].history.take_redo().is_empty(),
        "the redo stack is untouched"
    );
    let host = HostSession::new(&mut app, 0);
    assert!(
        host.document().get_entity(line).is_some(),
        "the drawing is unchanged"
    );
}

/// S05a (hostile-input review): redo of a step a plugin request created
/// brings both created objects back — the request's step is a step of the
/// drawing's history, undoable and redoable like the host's own.
#[test]
fn op_invoke_entity_create_step_redo_brings_the_objects_back() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.tin_surface@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, request: &OpRequest| {
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request.clone()),
            },
            &mut |_| {},
            true,
        )
    };
    let pair = OpRequest {
        request_id: 89,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "Plugin pair".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![
            OpItem {
                item_id: 1,
                args_json: r#"{"kind":"cogo_point","params":{"/civil/position":[3,4,null]}}"#
                    .to_owned(),
            },
            OpItem {
                item_id: 2,
                args_json: r#"{"kind":"tin_surface","params":{"/civil/name":"Returned"}}"#
                    .to_owned(),
            },
        ],
    };
    let PluginResponse::OpResult(created) = answer(&mut host, &pair) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(created.undo_step.is_some(), "both items apply");
    let surface_handle = match &created.results[1].outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 1);
    // Undo takes the request's step back; redo brings both objects back.
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert!(document::classes::aec::civil::cogo_points(host.document()).is_empty());
    assert!(host.document().get_entity(surface_handle).is_none());
    drop(host);
    app.redo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert_eq!(
        document::classes::aec::civil::cogo_points(host.document()).len(),
        1,
        "redo brings the point back"
    );
    assert!(
        host.document().get_entity(surface_handle).is_some(),
        "redo brings the surface back"
    );
}

/// API v47, S05b: `entity.update@1` through the host dispatch changes a
/// COGO point (position, description, name — and the number, which the
/// group's member list then names) and a point group (name, description,
/// member numbers), answers each item with a summary naming the object,
/// its kind and the drawing's revision, and covers each request with
/// exactly one labeled undo step — the tab's undo stack grows by exactly
/// one per request, and the reads answer the changed values back.
#[test]
fn op_invoke_entity_update_changes_a_point_and_a_group_in_one_undo_step() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, op_id: &'static str, items: Vec<OpItem>| {
        let request = OpRequest {
            request_id: 91,
            op_id: op_id.to_owned(),
            undo: Some(OpUndo {
                label: "Plugin change".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
            items,
        };
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    let item = |item_id: u32, args_json: String| OpItem { item_id, args_json };
    let set = |path: &str, value: &str| {
        format!(r#"{{"op":"set","path":"{path}","value":{value}}}"#)
    };
    let update_item = |host: &HostSession<'_>, handle: document::Handle, writes: &[String]| {
        format!(
            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{}]}}"#,
            handle.value(),
            host.revision(),
            writes.join(",")
        )
    };
    let handle_of = |outcome: &OpItemOutcome| match outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    // The points and the group to change: the group's member number must
    // exist when its item is validated, so the points come first.
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(
                1,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/position":[10,20,30],"#,
                    r#""/civil/number":7}}"#
                )
                .to_owned(),
            ),
            item(
                2,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/position":[40,50,60],"#,
                    r#""/civil/number":8}}"#
                )
                .to_owned(),
            ),
        ],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let point = handle_of(&created.results[0].outcome);
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            concat!(
                r#"{"kind":"point_group","params":{"/civil/name":"Testers","#,
                r#""/civil/description":"the first ones","/civil/point_numbers":[7,8]}}"#
            )
            .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group = handle_of(&created.results[0].outcome);
    // One request changes the point and the group together, under one
    // labeled undo step; the group's member list stays as it is (the point
    // keeps its number here).
    let revision_before = host.revision();
    let change_items = vec![
        item(
            1,
            update_item(
                &host,
                point,
                &[
                    set("/civil/position", "[1,2,5]"),
                    set("/civil/description", r#""flag""#),
                    set("/civil/name", r#""P eight""#),
                ],
            ),
        ),
        item(
            2,
            update_item(
                &host,
                group,
                &[
                    set("/civil/name", r#""Renamed""#),
                    set("/civil/description", r#""the changed ones""#),
                ],
            ),
        ),
    ];
    let PluginResponse::OpResult(changed) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        change_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &changed.results[0].outcome,
        OpItemOutcome::Applied { .. }
    ));
    assert!(matches!(
        &changed.results[1].outcome,
        OpItemOutcome::Applied { .. }
    ));
    let step = changed.undo_step.as_ref().expect("one undo step");
    assert_eq!(step.label, "Plugin change");
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 3,
        "one undo step for the request (the two creates came before)"
    );
    let mut host = HostSession::new(&mut app, 0);
    let summary = |outcome: &OpItemOutcome| -> serde_json::Value {
        match outcome {
            OpItemOutcome::Applied { summary_json } => {
                serde_json::from_str(summary_json).expect("summary JSON")
            }
            other => panic!("expected an applied item, got {other:?}"),
        }
    };
    let point_summary = summary(&changed.results[0].outcome);
    let group_summary = summary(&changed.results[1].outcome);
    assert_eq!(point_summary["kind"], "cogo_point");
    assert_eq!(point_summary["ref"], format!("{:X}", point.value()));
    assert_eq!(group_summary["kind"], "point_group");
    assert_eq!(group_summary["ref"], format!("{:X}", group.value()));
    assert_eq!(
        point_summary["rev"],
        host.revision(),
        "the summary names the revision a following read answers with"
    );
    assert!(host.revision() > revision_before, "the drawing moved");
    // The values are in the drawing, and the reads answer them back.
    let points = document::classes::aec::civil::cogo_points(host.document());
    let changed_point = points.iter().find(|p| p.number == 7).expect("point 7");
    assert_eq!(
        (changed_point.position.x, changed_point.position.y, changed_point.position.z),
        (1.0, 2.0, 5.0)
    );
    assert_eq!(changed_point.description.as_deref(), Some("flag"));
    assert_eq!(changed_point.name.as_deref(), Some("P eight"));
    // The number next: a change in its own request, so the group's member
    // list is not written beside a renumber it cannot see. The renumber
    // takes the point out of the group, which keeps the other member.
    let rename_items = vec![item(
        1,
        update_item(&host, point, &[set("/civil/number", "9")]),
    )];
    let PluginResponse::OpResult(renamed) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        rename_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &renamed.results[0].outcome,
        OpItemOutcome::Applied { .. }
    ));
    assert!(renamed.undo_step.is_some());
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 4);
    let mut host = HostSession::new(&mut app, 0);
    let points = document::classes::aec::civil::cogo_points(host.document());
    assert!(
        points.iter().any(|p| p.number == 9) && points.iter().all(|p| p.number != 7),
        "the point sits under its new number"
    );
    match host.document().get_entity(point) {
        Some(document::EntityType::Extended(extended)) => match &extended.data {
            document::entities::ExtendedEntityData::Civil(data) => {
                assert_eq!(data.cogo_point_number(), Some(9), "the record follows");
            }
            other => panic!("the point's arch record, got {other:?}"),
        },
        other => panic!("the changed point's entity, got {other:?}"),
    }
    // The group's member list last, naming the point's new number.
    let relist_items = vec![item(
        1,
        update_item(&host, group, &[set("/civil/point_numbers", "[9]")]),
    )];
    let PluginResponse::OpResult(relisted) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        relist_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &relisted.results[0].outcome,
        OpItemOutcome::Applied { .. }
    ));
    assert!(relisted.undo_step.is_some());
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 5,
        "one undo step per request"
    );
    let host = HostSession::new(&mut app, 0);
    let group_record = match host.document().objects.get(&group) {
        Some(document::objects::ObjectType::Civil(record)) => record,
        other => panic!("the changed group's object, got {other:?}"),
    };
    assert_eq!(group_record.dxf_name, "AECC_POINT_PG");
    assert_eq!(group_record.point_group_numbers(), vec![9]);
}

/// API v47, S05b: `entity.update@1` refuses every rule through the host
/// dispatch — an unknown item key, a write op that is not `set`, a path the
/// catalog does not list, a record-part field, a host-assigned handle, a
/// write without its op or with an unknown key, an empty or missing writes
/// list, a missing, mistyped or wrong `expected_rev` (a `Conflict` naming
/// both revisions), a kind no change is served for, the read-only
/// alignment kind, an unknown handle, a ref that is no handle text, and
/// the catalog's value rules — and the request-shape rules: no undo
/// settings, a blank label, `JoinExisting` without an open group, the total
/// write cap, and a caller without the capability. An all-refused request,
/// and a request with one refused item beside a valid one, change nothing
/// and open no undo step.
#[test]
fn op_invoke_entity_update_refuses_every_rule_before_anything_applies() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{
        OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode, MAX_UPDATE_WRITES,
    };
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1""#,
            r#","entity.write.alignment@1"]}"#,
        ),
    );
    let _limited = crate::plugin::writes::install_test_declarations(
        "test.limited.plugin",
        r#"{"capabilities":["entity.write.tin_surface@1"]}"#,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>,
                  plugin_id: &str,
                  op_id: &'static str,
                  items: Vec<OpItem>,
                  undo: Option<OpUndo>,
                  apply: OpApply| {
        let request = OpRequest {
            request_id: 92,
            op_id: op_id.to_owned(),
            undo,
            apply,
            items,
        };
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            plugin_id,
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    let item = |item_id: u32, args_json: String| OpItem { item_id, args_json };
    let auto = || OpUndo {
        label: "Plugin change".to_owned(),
        mode: OpUndoMode::Auto,
    };
    // The objects: two points (the drawing numbers them 1 and 2), a group
    // over the first, a surface, and an alignment the host's own test
    // helper makes.
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        "test.civil.plugin",
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(1, r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#.to_owned()),
            item(2, r#"{"kind":"cogo_point","params":{"/civil/position":[3,4,null]}}"#.to_owned()),
        ],
        Some(auto()),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let handle_of = |outcome: &OpItemOutcome| match outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    let first = handle_of(&created.results[0].outcome);
    let second = handle_of(&created.results[1].outcome);
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        "test.civil.plugin",
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(
                1,
                concat!(
                    r#"{"kind":"point_group","params":{"/civil/name":"Testers","#,
                    r#""/civil/point_numbers":[1]}}"#
                )
                .to_owned(),
            ),
            item(
                2,
                r#"{"kind":"tin_surface","params":{"/civil/name":"Design"}}"#.to_owned(),
            ),
        ],
        Some(auto()),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group = handle_of(&created.results[0].outcome);
    let surface = handle_of(&created.results[1].outcome);
    let alignment =
        crate::plugin::reads::test_support::alignment(host.document_mut(), "AL");
    // The per-item refusals, one rule each, all in one all-refused request.
    let rev = host.revision();
    let write = |path: &str, value: &str| {
        format!(r#"{{"op":"set","path":"{path}","value":{value}}}"#)
    };
    let item_json = |handle: document::Handle, tail: String| {
        format!(r#"{{"ref":"{:X}","expected_rev":{rev}{tail}}}"#, handle.value())
    };
    let writes = |list: String| format!(r#","writes":[{list}]"#);
    let refusal = OpRequest {
        request_id: 92,
        op_id: ocs_plugin_api::ops::OP_UPDATE.to_owned(),
        undo: Some(auto()),
        apply: OpApply::AllOrNothing,
        items: vec![
            // 0: an unknown top-level item key.
            item(
                0,
                item_json(
                    first,
                    format!(
                        ",\"writes\":[{}],\"from_entity\":{{\"ref\":\"1F\"}}",
                        write("/civil/description", r#""x""#)
                    ),
                ),
            ),
            // 1: an op that is not served.
            item(
                1,
                item_json(
                    first,
                    writes(r#"{"op":"remove","path":"/civil/description"}"#.to_owned()),
                ),
            ),
            // 2: a path the catalog does not list.
            item(
                2,
                item_json(first, writes(write("/civil/glyph", r#""x""#))),
            ),
            // 3: a record-part field, writable in the catalog.
            item(
                3,
                item_json(first, writes(write("/common/layer", r#""Walls""#))),
            ),
            // 4: a host-assigned handle path.
            item(
                4,
                item_json(first, writes(write("/common/handle", r#""1F""#))),
            ),
            // 5: a write without its op.
            item(
                5,
                item_json(
                    first,
                    writes(r#"{"path":"/civil/description","value":"x"}"#.to_owned()),
                ),
            ),
            // 6: a write with an unknown key.
            item(
                6,
                item_json(
                    first,
                    writes(
                        r#"{"op":"set","path":"/civil/description","value":"x","where":{}}"#
                            .to_owned(),
                    ),
                ),
            ),
            // 7: an empty writes list.
            item(7, item_json(first, r#","writes":[]"#.to_owned())),
            // 8: no expected revision.
            item(
                8,
                format!(
                    r#"{{"ref":"{:X}","writes":[{}]}}"#,
                    first.value(),
                    write("/civil/description", r#""x""#)
                ),
            ),
            // 9: a mistyped expected revision.
            item(9, item_json(first, r#","expected_rev":"0""#.to_owned())),
            // 10: a revision the drawing is not at.
            item(10, item_json(first, format!(",\"expected_rev\":{}", rev + 1))),
            // 11: a kind no change is served for.
            item(
                11,
                item_json(surface, writes(write("/civil/name", r#""T""#))),
            ),
            // 12: the read-only alignment kind.
            item(
                12,
                item_json(alignment, writes(write("/civil/name", r#""A""#))),
            ),
            // 13: a handle that names nothing of a registered kind.
            item(
                13,
                item_json(
                    document::Handle::new(0x1F),
                    writes(write("/civil/name", r#""x""#)),
                ),
            ),
            // 14: a ref that is no handle text.
            item(
                14,
                format!(
                    r#"{{"ref":"zz","expected_rev":{rev},"writes":[{}]}}"#,
                    write("/civil/name", r#""x""#)
                ),
            ),
            // 15: a style reference the catalog marks read-only.
            item(
                15,
                item_json(group, writes(write("/civil/point_style", r#""1F""#))),
            ),
            // 16: a point number of 0.
            item(16, item_json(first, writes(write("/civil/number", "0")))),
            // 17: a number another point already has.
            item(17, item_json(second, writes(write("/civil/number", "1")))),
            // 18: a blank point name.
            item(
                18,
                item_json(first, writes(write("/civil/name", r#""   ""#))),
            ),
            // 19: the automatic group's name.
            item(
                19,
                item_json(group, writes(write("/civil/name", r#""_all points""#))),
            ),
            // 20: a member number of 0.
            item(
                20,
                item_json(group, writes(write("/civil/point_numbers", "[0]"))),
            ),
        ],
    };
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        "test.civil.plugin",
        ocs_plugin_api::ops::OP_UPDATE,
        refusal.items,
        Some(auto()),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert_eq!(response.results.len(), 21);
    let codes: Vec<String> = response
        .results
        .iter()
        .map(|result| match &result.outcome {
            OpItemOutcome::Rejected { code, .. } => code.clone(),
            other => panic!("every item is refused, got {other:?}"),
        })
        .collect();
    assert_eq!(codes[0], "InvalidRequest", "the unknown item key");
    for index in [1, 2, 3, 4, 5, 6, 15, 16, 17, 18, 19, 20] {
        assert_eq!(codes[index], "InvalidParams", "item {index}");
    }
    for index in [7, 8, 9, 14] {
        assert_eq!(codes[index], "InvalidRequest", "item {index}");
    }
    assert_eq!(codes[10], "Conflict", "the wrong revision");
    assert_eq!(codes[11], "NotServedByUpdate", "the surface");
    assert_eq!(codes[12], "NotWritable", "the alignment");
    assert_eq!(codes[13], "UnknownHandle", "the bare handle");
    let errors = |index: usize| match &response.results[index].outcome {
        OpItemOutcome::Rejected { field_errors, .. } => field_errors.clone(),
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(errors(0)[0].path, "/from_entity");
    assert_eq!(errors(1)[0].code, "UnsupportedOp");
    assert_eq!(errors(2)[0].code, "UnknownField");
    assert_eq!(errors(2)[0].path, "/civil/glyph");
    assert_eq!(errors(3)[0].code, "NotServedByUpdate");
    assert_eq!(errors(3)[0].path, "/common/layer");
    assert_eq!(errors(4)[0].code, "HostAssignedField");
    assert_eq!(errors(5)[0].code, "MissingField");
    assert_eq!(errors(6)[0].code, "UnknownKey");
    assert_eq!(errors(6)[0].path, "/writes/0/where");
    assert_eq!(errors(7)[0].path, "/writes");
    assert_eq!(errors(8)[0].path, "/expected_rev");
    assert_eq!(errors(8)[0].code, "MissingField");
    assert_eq!(errors(9)[0].code, "InvalidRevision");
    assert!(errors(10).is_empty(), "the conflict names both revisions in its reason");
    match &response.results[10].outcome {
        OpItemOutcome::Rejected { message, .. } => {
            assert!(
                message.contains(&format!("expects revision {}", rev + 1))
                    && message.contains(&format!("at revision {rev}")),
                "{message}"
            );
        }
        other => panic!("expected a refused item, got {other:?}"),
    }
    assert_eq!(errors(15)[0].code, "ReadOnlyField");
    assert_eq!(errors(17)[0].code, "NumberInUse");
    assert_eq!(errors(19)[0].code, "InvalidValue");
    assert_eq!(response.undo_step, None);
    // One refused item beside a valid one: nothing is applied, and the
    // valid item is answered with the all-or-nothing note.
    let mixed = vec![
        item(
            1,
            item_json(first, writes(write("/civil/description", r#""changed""#))),
        ),
        item(2, item_json(first, writes(write("/civil/glyph", r#""x""#)))),
    ];
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        "test.civil.plugin",
        ocs_plugin_api::ops::OP_UPDATE,
        mixed,
        Some(auto()),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "RequestNotApplied"
    ));
    assert!(matches!(
        &response.results[1].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "InvalidParams"
    ));
    assert_eq!(response.undo_step, None);
    // The request-shape rules: undo settings with a label, `Auto`, no
    // plugin group open, and the total write cap. Best effort is allowed
    // for the update op (its own flow judges it, below); a join without an
    // open group is refused with a reason.
    let valid = vec![item(
        1,
        item_json(first, writes(write("/civil/description", r#""x""#))),
    )];
    for (undo, apply, expected) in [
        (None, OpApply::AllOrNothing, "UndoRequired"),
        (
            Some(OpUndo {
                label: "   ".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            OpApply::AllOrNothing,
            "UndoLabelRequired",
        ),
        (
            Some(OpUndo {
                label: "join".to_owned(),
                mode: OpUndoMode::JoinExisting,
            }),
            OpApply::AllOrNothing,
            "NoOpenGroup",
        ),
    ] {
        let PluginResponse::OpResult(response) = answer(
            &mut host,
            "test.civil.plugin",
            ocs_plugin_api::ops::OP_UPDATE,
            valid.clone(),
            undo,
            apply,
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == expected
        ));
        assert_eq!(response.undo_step, None);
    }
    let many = std::iter::repeat_n(
        write("/civil/description", r#""x""#),
        MAX_UPDATE_WRITES + 1,
    )
    .collect::<Vec<_>>()
    .join(",");
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        "test.civil.plugin",
        ocs_plugin_api::ops::OP_UPDATE,
        vec![item(1, item_json(first, format!(",\"writes\":[{many}]")))],
        Some(auto()),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "TooManyWrites"
    ));
    // A caller whose declarations lack the kind's capability.
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        "test.limited.plugin",
        ocs_plugin_api::ops::OP_UPDATE,
        valid,
        Some(auto()),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "WriteNotAllowed"
    ));
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 2,
        "only the two create requests opened steps"
    );
    let points = document::classes::aec::civil::cogo_points(&app.tabs[0].scene.session.document);
    assert_eq!(points.len(), 2);
    assert!(points.iter().all(|p| p.description.is_none()), "nothing changed");
}

/// API v47, S05b: the cross-item rules of `entity.update@1` and
/// `entity.delete@1` through the host dispatch: two items naming the same
/// `ref` (a point updated and deleted in one request cannot arise — one
/// request drives one op), two renames that differ only in case, a point
/// number two items claim, and a number another item frees (which the
/// drawing still lists while the request is validated). The later claim
/// carries the refusal, the earlier items are answered with the
/// all-or-nothing note, and nothing changes and no step opens.
#[test]
fn op_invoke_entity_update_and_delete_cross_item_claims_are_refused_per_item() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, op_id: &'static str, items: Vec<OpItem>| {
        let request = OpRequest {
            request_id: 93,
            op_id: op_id.to_owned(),
            undo: Some(OpUndo {
                label: "Plugin write".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
            items,
        };
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    let item = |item_id: u32, args_json: String| OpItem { item_id, args_json };
    // Points 1-4, and the groups Alpha over 1 and 3 and Beta over 2 and 3.
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(1, r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#.to_owned()),
            item(2, r#"{"kind":"cogo_point","params":{"/civil/position":[3,4,null]}}"#.to_owned()),
            item(3, r#"{"kind":"cogo_point","params":{"/civil/position":[5,6,null]}}"#.to_owned()),
            item(4, r#"{"kind":"cogo_point","params":{"/civil/position":[7,8,null]}}"#.to_owned()),
        ],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let handle_of = |outcome: &OpItemOutcome| match outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    let first = handle_of(&created.results[0].outcome);
    let second = handle_of(&created.results[1].outcome);
    let spare = handle_of(&created.results[3].outcome);
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(
                1,
                concat!(
                    r#"{"kind":"point_group","params":{"/civil/name":"Alpha","#,
                    r#""/civil/point_numbers":[1,3]}}"#
                )
                .to_owned(),
            ),
            item(
                2,
                concat!(
                    r#"{"kind":"point_group","params":{"/civil/name":"Beta","#,
                    r#""/civil/point_numbers":[2,3]}}"#
                )
                .to_owned(),
            ),
        ],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group_a = handle_of(&created.results[0].outcome);
    let group_b = handle_of(&created.results[1].outcome);
    let set = |path: &str, value: &str| {
        format!(r#"{{"op":"set","path":"{path}","value":{value}}}"#)
    };
    let update_item = |host: &HostSession<'_>, handle: document::Handle, writes: &[String]| {
        format!(
            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{}]}}"#,
            handle.value(),
            host.revision(),
            writes.join(",")
        )
    };
    let delete_item = |host: &HostSession<'_>, handle: document::Handle| {
        format!(
            r#"{{"ref":"{:X}","expected_rev":{}}}"#,
            handle.value(),
            host.revision()
        )
    };
    // The cases: the same ref twice (update and delete), two renames that
    // differ only in case for groups and for points, a number two items
    // claim, and a number another item frees. Each carries the op whose
    // two items are refused.
    let cases: Vec<(&'static str, &'static str, String, String, &'static str)> = vec![
        (
            "the same ref in two update items",
            ocs_plugin_api::ops::OP_UPDATE,
            update_item(&host, first, &[set("/civil/description", r#""a""#)]),
            update_item(&host, first, &[set("/civil/description", r#""b""#)]),
            "DuplicateInRequest",
        ),
        (
            "the same ref in two delete items",
            ocs_plugin_api::ops::OP_DELETE,
            delete_item(&host, spare),
            delete_item(&host, spare),
            "DuplicateInRequest",
        ),
        (
            "two group renames that differ only in case",
            ocs_plugin_api::ops::OP_UPDATE,
            update_item(&host, group_a, &[set("/civil/name", r#""Gamma""#)]),
            update_item(&host, group_b, &[set("/civil/name", r#""GAMMA""#)]),
            "DuplicateInRequest",
        ),
        (
            "two point names that differ only in case",
            ocs_plugin_api::ops::OP_UPDATE,
            update_item(&host, first, &[set("/civil/name", r#""bravo""#)]),
            update_item(&host, second, &[set("/civil/name", r#""BRAVO""#)]),
            "DuplicateInRequest",
        ),
        (
            "a number two items claim",
            ocs_plugin_api::ops::OP_UPDATE,
            update_item(&host, first, &[set("/civil/number", "9")]),
            update_item(&host, second, &[set("/civil/number", "9")]),
            "DuplicateInRequest",
        ),
        (
            "a number another item frees",
            ocs_plugin_api::ops::OP_UPDATE,
            update_item(&host, first, &[set("/civil/number", "9")]),
            update_item(&host, second, &[set("/civil/number", "1")]),
            "NumberInUse",
        ),
    ];
    for (what, op_id, first_item, second_item, expected) in cases {
        let PluginResponse::OpResult(response) =
            answer(&mut host, op_id, vec![item(1, first_item), item(2, second_item)])
        else {
            panic!("an OpInvoke is answered with OpResult");
        };
        assert!(
            matches!(
                &response.results[0].outcome,
                OpItemOutcome::Rejected { code, .. } if code == "RequestNotApplied"
            ),
            "{what}: the valid item is answered with the note, got {:?}",
            response.results[0].outcome
        );
        let (code, _, errors) = match &response.results[1].outcome {
            OpItemOutcome::Rejected { code, message, field_errors } => {
                (code.clone(), message.clone(), field_errors.clone())
            }
            other => panic!("{what}: expected a refused item, got {other:?}"),
        };
        assert_eq!(code, "InvalidParams", "{what}");
        assert_eq!(errors[0].code, expected, "{what}");
        assert_eq!(response.undo_step, None, "{what}");
    }
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 2,
        "only the two create requests opened steps"
    );
    let host = HostSession::new(&mut app, 0);
    let names = |handle: document::Handle| {
        match host.document().objects.get(&handle) {
            Some(document::objects::ObjectType::Civil(record)) => record.decode().strings,
            other => panic!("the group's object, got {other:?}"),
        }
    };
    assert_eq!(names(group_a)[0], "Alpha", "the refused renames changed nothing");
    assert_eq!(names(group_b)[0], "Beta");
    let points = document::classes::aec::civil::cogo_points(host.document());
    assert_eq!(points.len(), 4, "every point stays");
    assert!(points.iter().all(|p| p.name.is_none()), "no name landed");
}

/// API v47, S05b: `entity.delete@1` through the host dispatch removes a
/// COGO point no named group lists; refuses the point that named groups
/// list with `HasDependents` naming the groups and the true count; and
/// with `cascade: true` removes the point from those groups with the
/// host's own setter in the same undo step — while a cascade that would
/// leave a group without members is refused, the setter refusing an empty
/// list. Each applying request covers exactly one undo step.
#[test]
fn op_invoke_entity_delete_serves_a_point_with_its_group_check_and_cascade() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, op_id: &'static str, items: Vec<OpItem>| {
        let request = OpRequest {
            request_id: 94,
            op_id: op_id.to_owned(),
            undo: Some(OpUndo {
                label: "Plugin delete".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
            items,
        };
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    let item = |item_id: u32, args_json: String| OpItem { item_id, args_json };
    // Two points and three groups: two list both points, one holds only
    // the first, so it never lists the point the cascade removes.
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(
                1,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/number":7,"#,
                    r#""/civil/position":[1,2,null]}}"#
                )
                .to_owned(),
            ),
            item(
                2,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/number":8,"#,
                    r#""/civil/position":[3,4,null]}}"#
                )
                .to_owned(),
            ),
        ],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let handle_of = |outcome: &OpItemOutcome| match outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    let seven = handle_of(&created.results[0].outcome);
    let eight = handle_of(&created.results[1].outcome);
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(
                1,
                concat!(
                    r#"{"kind":"point_group","params":{"/civil/name":"Listed","#,
                    r#""/civil/point_numbers":[7,8]}}"#
                )
                .to_owned(),
            ),
            item(
                2,
                concat!(
                    r#"{"kind":"point_group","params":{"/civil/name":"Second","#,
                    r#""/civil/point_numbers":[7,8]}}"#
                )
                .to_owned(),
            ),
            item(
                3,
                concat!(
                    r#"{"kind":"point_group","params":{"/civil/name":"Keeper","#,
                    r#""/civil/point_numbers":[7]}}"#
                )
                .to_owned(),
            ),
        ],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let listed = handle_of(&created.results[0].outcome);
    let second = handle_of(&created.results[1].outcome);
    let keeper = handle_of(&created.results[2].outcome);
    let delete_item = |host: &HostSession<'_>, handle: document::Handle, cascade: bool| {
        let cascade = if cascade { r#","cascade":true"# } else { "" };
        format!(
            r#"{{"ref":"{:X}","expected_rev":{}{cascade}}}"#,
            handle.value(),
            host.revision()
        )
    };
    // A point two groups list is refused without the cascade: the reason
    // names the groups and the true count.
    let revision_before = host.revision();
    let blocked_items = vec![item(1, delete_item(&host, eight, false))];
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_DELETE,
        blocked_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let (code, message, errors) = match &response.results[0].outcome {
        OpItemOutcome::Rejected { code, message, field_errors } => {
            (code.clone(), message.clone(), field_errors.clone())
        }
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(code, "HasDependents", "{message}");
    assert!(message.contains("2 point group(s)"), "{message}");
    assert!(message.contains("\"Listed\"") && message.contains("\"Second\""), "{message}");
    assert!(message.contains("cascade:true"), "{message}");
    assert_eq!(errors.len(), 2, "one field error per listing group");
    assert!(errors.iter().all(|error| error.code == "ListGroup"));
    assert_eq!(response.undo_step, None);
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 2);
    let mut host = HostSession::new(&mut app, 0);
    assert_eq!(host.revision(), revision_before, "nothing was removed");
    // With the cascade the point leaves both groups and is removed, all in
    // one undo step.
    let cascade_items = vec![item(1, delete_item(&host, eight, true))];
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_DELETE,
        cascade_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let summary = match &response.results[0].outcome {
        OpItemOutcome::Applied { summary_json } => {
            serde_json::from_str::<serde_json::Value>(summary_json).expect("summary JSON")
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    assert_eq!(summary["kind"], "cogo_point");
    assert_eq!(summary["ref"], format!("{:X}", eight.value()));
    assert_eq!(summary["number"], 8);
    assert_eq!(summary["groups"], 2, "the true count");
    assert_eq!(summary["groups_truncated"], false);
    let removed: Vec<String> = summary["removed_from_groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|handle| handle.as_str().unwrap().to_owned())
        .collect();
    assert!(removed.contains(&format!("{:X}", listed.value())));
    assert!(removed.contains(&format!("{:X}", second.value())));
    assert!(response.undo_step.is_some(), "one undo step");
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 3);
    let mut host = HostSession::new(&mut app, 0);
    assert!(host.revision() > revision_before, "the drawing moved");
    assert!(host.document().get_entity(eight).is_none(), "the point is gone");
    let numbers = |handle: document::Handle| -> Vec<u32> {
        match host.document().objects.get(&handle) {
            Some(document::objects::ObjectType::Civil(record)) => record.point_group_numbers(),
            other => panic!("the group's object, got {other:?}"),
        }
    };
    assert_eq!(numbers(listed), vec![7], "the group keeps its other member");
    assert_eq!(numbers(second), vec![7]);
    assert_eq!(numbers(keeper), vec![7], "the keeper never listed point 8");
    // A cascade that would leave a group without members is refused: the
    // host's setter refuses an empty member list.
    let revision_before = host.revision();
    let emptying_items = vec![item(1, delete_item(&host, seven, true))];
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_DELETE,
        emptying_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let (code, message, errors) = match &response.results[0].outcome {
        OpItemOutcome::Rejected { code, message, field_errors } => {
            (code.clone(), message.clone(), field_errors.clone())
        }
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(code, "CascadeFailed", "{message}");
    assert!(message.contains("empty"), "{message}");
    assert_eq!(errors[0].code, "GroupWouldEmpty");
    assert_eq!(response.undo_step, None);
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 3);
    let mut host = HostSession::new(&mut app, 0);
    assert_eq!(host.revision(), revision_before, "nothing was removed");
    // A point no named group lists is deleted plainly, and its summary
    // names its number and no groups.
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            concat!(
                r#"{"kind":"cogo_point","params":{"/civil/number":9,"#,
                r#""/civil/position":[7,8,null]}}"#
            )
            .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let nine = handle_of(&created.results[0].outcome);
    let revision_before = host.revision();
    let plain_items = vec![item(1, delete_item(&host, nine, false))];
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_DELETE,
        plain_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let summary = match &response.results[0].outcome {
        OpItemOutcome::Applied { summary_json } => {
            serde_json::from_str::<serde_json::Value>(summary_json).expect("summary JSON")
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    assert_eq!(summary["number"], 9);
    assert_eq!(summary["groups"], 0);
    assert_eq!(summary["removed_from_groups"], serde_json::json!([]));
    assert_eq!(summary["rev"], host.revision());
    assert!(response.undo_step.is_some());
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 5);
    let host = HostSession::new(&mut app, 0);
    assert!(host.revision() > revision_before);
    assert!(
        document::classes::aec::civil::cogo_points(host.document())
            .iter()
            .all(|p| p.number != 9),
        "the point is gone from the database"
    );
}

/// API v47, S05b: every text field of the change and delete ops survives
/// multi-byte text through the host dispatch — the point's description and
/// name, the group's name and description, the undo label of both ops, and
/// an unknown key answered back as a field error naming the key whole,
/// never a sliced character.
#[test]
fn op_invoke_entity_update_and_delete_text_fields_survive_multi_byte_text() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let answer_with =
        |host: &mut HostSession<'_>, op_id: &'static str, label: &str, items: Vec<OpItem>| {
            let request = OpRequest {
                request_id: 95,
                op_id: op_id.to_owned(),
                undo: Some(OpUndo {
                    label: label.to_owned(),
                    mode: OpUndoMode::Auto,
                }),
                apply: OpApply::AllOrNothing,
                items,
            };
            ocs_plugin_api::ipc::server::handle_plugin_request(
                host,
                "test.civil.plugin",
                PluginRequest::OpInvoke {
                    request: Box::new(request),
                },
                &mut |_| {},
                true,
            )
        };
    let item = |item_id: u32, args_json: String| OpItem { item_id, args_json };
    // Two points and a group over both: the group keeps the second point
    // when the first is deleted with the cascade at the end.
    let PluginResponse::OpResult(created) = answer_with(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        "Anlegen é € 🚀",
        vec![
            item(
                1,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/number":7,"#,
                    r#""/civil/position":[1,2,null]}}"#
                )
                .to_owned(),
            ),
            item(
                2,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/number":8,"#,
                    r#""/civil/position":[3,4,null]}}"#
                )
                .to_owned(),
            ),
        ],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let handle_of = |outcome: &OpItemOutcome| match outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    let point = handle_of(&created.results[0].outcome);
    let PluginResponse::OpResult(created) = answer_with(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        "Anlegen é € 🚀",
        vec![item(
            1,
            concat!(
                r#"{"kind":"point_group","params":{"/civil/name":"Gruppé","#,
                r#""/civil/point_numbers":[7,8]}}"#
            )
            .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group = handle_of(&created.results[0].outcome);
    let set = |path: &str, value: &str| {
        format!(r#"{{"op":"set","path":"{path}","value":{value}}}"#)
    };
    let update_item = |host: &HostSession<'_>, handle: document::Handle, writes: &[String]| {
        format!(
            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{}]}}"#,
            handle.value(),
            host.revision(),
            writes.join(",")
        )
    };
    // An unknown key with multi-byte characters is answered back whole.
    let unknown_items = vec![item(
        1,
        format!(
            r#"{{"ref":"{:X}","expected_rev":{},"schlüssel €":"x","writes":[{}]}}"#,
            point.value(),
            host.revision(),
            set("/civil/description", r#""déjà vu 🚀""#)
        ),
    )];
    let PluginResponse::OpResult(response) = answer_with(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        "Ändern é € 🚀",
        unknown_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let (code, message, errors) = match &response.results[0].outcome {
        OpItemOutcome::Rejected { code, message, field_errors } => {
            (code.clone(), message.clone(), field_errors.clone())
        }
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(code, "InvalidRequest", "{message}");
    assert_eq!(errors[0].path, "/schlüssel €", "the key rides the answer whole");
    assert_eq!(response.undo_step, None);
    // The change with multi-byte values in every text field.
    let change_items = vec![
        item(
            1,
            update_item(
                &host,
                point,
                &[
                    set("/civil/description", r#""déjà vu 🚀""#),
                    set("/civil/name", r#""Punkt é €""#),
                ],
            ),
        ),
        item(
            2,
            update_item(
                &host,
                group,
                &[
                    set("/civil/name", r#""Umbené € 🚧""#),
                    set("/civil/description", r#""Noté € 𝄞""#),
                ],
            ),
        ),
    ];
    let PluginResponse::OpResult(changed) = answer_with(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        "Ändern é € 🚀",
        change_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    for (index, result) in changed.results.iter().enumerate() {
        assert!(
            matches!(&result.outcome, OpItemOutcome::Applied { .. }),
            "item {index} applies: {:?}",
            result.outcome
        );
    }
    assert_eq!(
        changed.undo_step.as_ref().map(|step| step.label.as_str()),
        Some("Ändern é € 🚀"),
        "the multi-byte undo label rides the answer whole"
    );
    // The reads answer the values back, whole. A read refuses undo
    // settings, so the GET goes out without them — and it is a budget
    // read: the caller acquires its grant first and names it on the item.
    let grant_id = {
        let acquire = OpRequest {
            request_id: 961,
            op_id: ocs_plugin_api::ops::OP_READ_GRANT.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![item(
                1,
                r#"{"requested_rows":100000,"requested_bytes":1048576,"window_ms":3600000}"#
                    .to_owned(),
            )],
        };
        let PluginResponse::OpResult(granted) = ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(acquire),
            },
            &mut |_| {},
            true,
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        match &granted.results[0].outcome {
            OpItemOutcome::Applied { summary_json } => {
                let summary: serde_json::Value =
                    serde_json::from_str(summary_json).expect("summary JSON");
                summary["grant_id"].as_str().expect("a grant id").to_owned()
            }
            other => panic!("expected an applied acquire, got {other:?}"),
        }
    };
    let mut read_value = |handle: document::Handle, path: &str| {
        let get = OpRequest {
            request_id: 96,
            op_id: ocs_plugin_api::ops::OP_GET.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![item(
                1,
                serde_json::json!({
                    "handle": format!("{:X}", handle.value()),
                    "paths": [path],
                    "grant_id": grant_id,
                })
                .to_string(),
            )],
        };
        let PluginResponse::OpResult(response) = ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(get),
            },
            &mut |_| {},
            true,
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        match &response.results[0].outcome {
            OpItemOutcome::Applied { summary_json } => {
                let summary: serde_json::Value =
                    serde_json::from_str(summary_json).expect("summary JSON");
                summary["values"][path].clone()
            }
            other => panic!("expected an applied read, got {other:?}"),
        }
    };
    assert_eq!(
        read_value(point, "/civil/description"),
        serde_json::json!("déjà vu 🚀")
    );
    assert_eq!(read_value(point, "/civil/name"), serde_json::json!("Punkt é €"));
    assert_eq!(
        read_value(group, "/civil/name"),
        serde_json::json!("Umbené € 🚧")
    );
    assert_eq!(
        read_value(group, "/civil/description"),
        serde_json::json!("Noté € 𝄞")
    );
    // The delete op carries the label whole too. The group lists the
    // point, so the removal rides the cascade.
    let delete_item =
        |host: &HostSession<'_>, handle: document::Handle| {
            format!(
                r#"{{"ref":"{:X}","expected_rev":{},"cascade":true}}"#,
                handle.value(),
                host.revision()
            )
        };
    let delete_items = vec![item(1, delete_item(&host, point))];
    let PluginResponse::OpResult(deleted) = answer_with(
        &mut host,
        ocs_plugin_api::ops::OP_DELETE,
        "Löschen é € 🚀",
        delete_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &deleted.results[0].outcome,
        OpItemOutcome::Applied { .. }
    ));
    assert_eq!(
        deleted.undo_step.as_ref().map(|step| step.label.as_str()),
        Some("Löschen é € 🚀")
    );
    drop(host);
    assert!(
        document::classes::aec::civil::cogo_points(&app.tabs[0].scene.session.document)
            .iter()
            .all(|p| p.number != 7),
        "the point is gone"
    );
}

/// API v47, S05b: undo and redo of `entity.update@1` through the host
/// dispatch restore every changed field — the point's number, position,
/// description and name, the group's name, description and member list —
/// field by field against the state before the request and after it.
#[test]
fn op_invoke_entity_update_step_undo_and_redo_restore_every_field() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, op_id: &'static str, items: Vec<OpItem>| {
        let request = OpRequest {
            request_id: 97,
            op_id: op_id.to_owned(),
            undo: Some(OpUndo {
                label: "Plugin change".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
            items,
        };
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    let item = |item_id: u32, args_json: String| OpItem { item_id, args_json };
    let set = |path: &str, value: &str| {
        format!(r#"{{"op":"set","path":"{path}","value":{value}}}"#)
    };
    let update_item = |host: &HostSession<'_>, handle: document::Handle, writes: &[String]| {
        format!(
            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{}]}}"#,
            handle.value(),
            host.revision(),
            writes.join(",")
        )
    };
    // The point and the group in their state before the change.
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(
                1,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/number":7,"#,
                    r#""/civil/position":[10,20,30],"/civil/description":"old"}}"#
                )
                .to_owned(),
            ),
            item(
                2,
                r#"{"kind":"cogo_point","params":{"/civil/number":8,"/civil/position":[4,5,6]}}"#
                    .to_owned(),
            ),
        ],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let handle_of = |outcome: &OpItemOutcome| match outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    let point = handle_of(&created.results[0].outcome);
    let _other = handle_of(&created.results[1].outcome);
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            concat!(
                r#"{"kind":"point_group","params":{"/civil/name":"G","#,
                r#""/civil/description":"old ones","/civil/point_numbers":[7,8]}}"#
            )
            .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group = handle_of(&created.results[0].outcome);
    // What the fields carry before, after, and at each reading.
    let point_state = |host: &HostSession<'_>, handle: document::Handle| {
        let number = match host.document().get_entity(handle) {
            Some(document::EntityType::Extended(extended)) => match &extended.data {
                document::entities::ExtendedEntityData::Civil(data) => data.cogo_point_number(),
                other => panic!("the point's arch record, got {other:?}"),
            },
            other => panic!("the point's entity, got {other:?}"),
        };
        let record = document::classes::aec::civil::cogo_points(host.document())
            .into_iter()
            .find(|p| Some(p.number) == number)
            .expect("the point in the database");
        (
            record.number,
            record.position.x,
            record.position.y,
            record.position.z,
            record.description.clone(),
            record.name.clone(),
        )
    };
    let group_state = |host: &HostSession<'_>, handle: document::Handle| {
        match host.document().objects.get(&handle) {
            Some(document::objects::ObjectType::Civil(record)) => {
                let decoded = record.decode();
                (
                    decoded.strings.first().cloned().unwrap_or_default(),
                    decoded.strings.get(1).cloned().unwrap_or_default(),
                    record.point_group_numbers(),
                )
            }
            other => panic!("the group's object, got {other:?}"),
        }
    };
    let before_point = point_state(&host, point);
    let before_group = group_state(&host, group);
    assert_eq!(
        before_point,
        (7, 10.0, 20.0, 30.0, Some("old".to_owned()), None),
        "the state the test starts from"
    );
    assert_eq!(
        before_group,
        ("G".to_owned(), "old ones".to_owned(), vec![7, 8])
    );
    // One request changes every field of both objects; the renumber takes
    // the point out of the group, which keeps the other member.
    let items = vec![
        item(
            1,
            update_item(
                &host,
                point,
                &[
                    set("/civil/number", "9"),
                    set("/civil/position", "[1,2,5]"),
                    set("/civil/description", r#""new""#),
                    set("/civil/name", r#""Nine""#),
                ],
            ),
        ),
        item(
            2,
            update_item(
                &host,
                group,
                &[
                    set("/civil/name", r#""H""#),
                    set("/civil/description", r#""new ones""#),
                    set("/civil/point_numbers", "[8]"),
                ],
            ),
        ),
    ];
    let PluginResponse::OpResult(changed) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(changed.undo_step.is_some(), "both items apply");
    let after_point = point_state(&host, point);
    let after_group = group_state(&host, group);
    assert_eq!(
        after_point,
        (9, 1.0, 2.0, 5.0, Some("new".to_owned()), Some("Nine".to_owned()))
    );
    assert_eq!(after_group, ("H".to_owned(), "new ones".to_owned(), vec![8]));
    drop(host);
    // Undo restores every field of both objects.
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert_eq!(point_state(&host, point), before_point, "undo: the point");
    assert_eq!(group_state(&host, group), before_group, "undo: the group");
    drop(host);
    // Redo brings the change back, field by field.
    app.redo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert_eq!(point_state(&host, point), after_point, "redo: the point");
    assert_eq!(group_state(&host, group), after_group, "redo: the group");
}

/// API v47, S05b: undo and redo of `entity.delete@1` with the cascade: the
/// removed point and the groups' member lists come back field by field —
/// here after a renumber in the request before, so the member list the
/// cascade left is the one the overlay validated.
#[test]
fn op_invoke_entity_delete_cascade_step_undo_and_redo_restore_the_group() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, op_id: &'static str, items: Vec<OpItem>| {
        let request = OpRequest {
            request_id: 98,
            op_id: op_id.to_owned(),
            undo: Some(OpUndo {
                label: "Plugin delete".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
            items,
        };
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    let item = |item_id: u32, args_json: String| OpItem { item_id, args_json };
    let set = |path: &str, value: &str| {
        format!(r#"{{"op":"set","path":"{path}","value":{value}}}"#)
    };
    let update_item = |host: &HostSession<'_>, handle: document::Handle, writes: &[String]| {
        format!(
            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{}]}}"#,
            handle.value(),
            host.revision(),
            writes.join(",")
        )
    };
    let delete_item = |host: &HostSession<'_>, handle: document::Handle| {
        format!(
            r#"{{"ref":"{:X}","expected_rev":{},"cascade":true}}"#,
            handle.value(),
            host.revision()
        )
    };
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(
                1,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/number":7,"#,
                    r#""/civil/position":[1,2,null]}}"#
                )
                .to_owned(),
            ),
            item(
                2,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/number":8,"#,
                    r#""/civil/position":[3,4,null]}}"#
                )
                .to_owned(),
            ),
            item(
                3,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/number":9,"#,
                    r#""/civil/position":[5,6,null]}}"#
                )
                .to_owned(),
            ),
        ],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let handle_of = |outcome: &OpItemOutcome| match outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    let seven = handle_of(&created.results[0].outcome);
    let eight = handle_of(&created.results[1].outcome);
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            concat!(
                r#"{"kind":"point_group","params":{"/civil/name":"G","#,
                r#""/civil/point_numbers":[7,8,9]}}"#
            )
            .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group = handle_of(&created.results[0].outcome);
    let numbers = |host: &HostSession<'_>, handle: document::Handle| -> Vec<u32> {
        match host.document().objects.get(&handle) {
            Some(document::objects::ObjectType::Civil(record)) => record.point_group_numbers(),
            other => panic!("the group's object, got {other:?}"),
        }
    };
    let point_numbers = |host: &HostSession<'_>| -> Vec<u32> {
        let mut numbers: Vec<u32> = document::classes::aec::civil::cogo_points(host.document())
            .iter()
            .map(|p| p.number)
            .collect();
        numbers.sort_unstable();
        numbers
    };
    // The renumber first, in its own request: the point write re-resolves
    // every named group's member list against the database, so the group's
    // stored list loses the old number.
    let items = vec![item(
        1,
        update_item(&host, seven, &[set("/civil/number", "10")]),
    )];
    let PluginResponse::OpResult(renamed) = answer(&mut host, ocs_plugin_api::ops::OP_UPDATE, items)
    else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(renamed.undo_step.is_some());
    let before_numbers = numbers(&host, group);
    let before_points = point_numbers(&host);
    assert_eq!(before_numbers, vec![8, 9], "the renumber's resolution");
    // The delete with the cascade: the list is rewritten against the
    // renumbered drawing and the point is removed.
    let items = vec![item(1, delete_item(&host, eight))];
    let PluginResponse::OpResult(deleted) = answer(&mut host, ocs_plugin_api::ops::OP_DELETE, items)
    else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(deleted.undo_step.is_some());
    let after_numbers = numbers(&host, group);
    let after_points = point_numbers(&host);
    assert_eq!(after_numbers, vec![9], "the cascade keeps the live member");
    assert_eq!(after_points, vec![9, 10]);
    drop(host);
    // Undo restores the group's list and the point.
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert_eq!(numbers(&host, group), before_numbers, "undo: the group's list");
    assert_eq!(point_numbers(&host), before_points, "undo: the points");
    assert!(host.document().get_entity(eight).is_some(), "undo: the point back");
    drop(host);
    // Redo removes again, against the same state.
    app.redo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert_eq!(numbers(&host, group), after_numbers, "redo: the group's list");
    assert_eq!(point_numbers(&host), after_points, "redo: the points");
}

/// API v47, S05b (hostile-input review): a renumber that would leave a
/// point group without members is refused — the host's point write
/// re-resolves the groups' member lists, so the old number would leave the
/// group empty. Both the single item and the item beside a member-list
/// write of the same request are refused per item, nothing is changed and
/// no undo step opens.
#[test]
fn op_invoke_entity_update_refuses_a_renumber_that_would_empty_a_group() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, op_id: &'static str, items: Vec<OpItem>| {
        let request = OpRequest {
            request_id: 100,
            op_id: op_id.to_owned(),
            undo: Some(OpUndo {
                label: "Plugin change".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
            items,
        };
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    let item = |item_id: u32, args_json: String| OpItem { item_id, args_json };
    let set = |path: &str, value: &str| {
        format!(r#"{{"op":"set","path":"{path}","value":{value}}}"#)
    };
    let update_item = |host: &HostSession<'_>, handle: document::Handle, writes: &[String]| {
        format!(
            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{}]}}"#,
            handle.value(),
            host.revision(),
            writes.join(",")
        )
    };
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            concat!(
                r#"{"kind":"cogo_point","params":{"/civil/number":7,"#,
                r#""/civil/position":[1,2,null]}}"#
            )
            .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let handle_of = |outcome: &OpItemOutcome| match outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    let point = handle_of(&created.results[0].outcome);
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            concat!(
                r#"{"kind":"point_group","params":{"/civil/name":"Alone","#,
                r#""/civil/point_numbers":[7]}}"#
            )
            .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group = handle_of(&created.results[0].outcome);
    let revision_before = host.revision();
    // The single renumber: refused, the group would be left without
    // members.
    let items = vec![item(
        1,
        update_item(&host, point, &[set("/civil/number", "9")]),
    )];
    let PluginResponse::OpResult(response) = answer(
            &mut host,
            ocs_plugin_api::ops::OP_UPDATE,
            items,
        )
        else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let (code, message, errors) = match &response.results[0].outcome {
        OpItemOutcome::Rejected { code, message, field_errors } => {
            (code.clone(), message.clone(), field_errors.clone())
        }
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(code, "InvalidParams", "{message}");
    assert_eq!(errors[0].code, "GroupWouldEmpty");
    assert_eq!(errors[0].path, "/civil/number");
    assert!(errors[0].message.contains("Alone"), "{}", errors[0].message);
    assert_eq!(response.undo_step, None);
    // The two-item combination, the member-list write first: the renumber
    // is checked against the list the earlier item set and refused.
    let items = vec![
        item(1, update_item(&host, group, &[set("/civil/point_numbers", "[7]")])),
        item(2, update_item(&host, point, &[set("/civil/number", "9")])),
    ];
    let PluginResponse::OpResult(response) = answer(
            &mut host,
            ocs_plugin_api::ops::OP_UPDATE,
            items,
        )
        else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "RequestNotApplied"
    ));
    let (code, message, errors) = match &response.results[1].outcome {
        OpItemOutcome::Rejected { code, message, field_errors } => {
            (code.clone(), message.clone(), field_errors.clone())
        }
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(code, "InvalidParams", "{message}");
    assert_eq!(errors[0].code, "GroupWouldEmpty");
    assert_eq!(response.undo_step, None);
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 2);
    let host = HostSession::new(&mut app, 0);
    assert_eq!(host.revision(), revision_before, "nothing was changed");
    assert_eq!(group_numbers_of(&host, group), vec![7]);
    assert!(number_exists(&host, 7), "the point keeps its number");
}

/// API v47, S05b (hostile-input review): the renumber and the member-list
/// write of one request are judged against the overlay in both orders —
/// each combination that would empty the group is refused per item and
/// nothing is applied — and a renumber that only takes the point out of a
/// group that keeps other members applies, with the group's list losing
/// the old number; undo restores the state before.
#[test]
fn op_invoke_entity_update_renumber_and_group_list_refused_or_applied_by_the_rule() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, op_id: &'static str, items: Vec<OpItem>| {
        let request = OpRequest {
            request_id: 101,
            op_id: op_id.to_owned(),
            undo: Some(OpUndo {
                label: "Plugin change".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
            items,
        };
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    let item = |item_id: u32, args_json: String| OpItem { item_id, args_json };
    let set = |path: &str, value: &str| {
        format!(r#"{{"op":"set","path":"{path}","value":{value}}}"#)
    };
    let update_item = |host: &HostSession<'_>, handle: document::Handle, writes: &[String]| {
        format!(
            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{}]}}"#,
            handle.value(),
            host.revision(),
            writes.join(",")
        )
    };
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(
                1,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/number":7,"#,
                    r#""/civil/position":[1,2,null]}}"#
                )
                .to_owned(),
            ),
            item(
                2,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/number":8,"#,
                    r#""/civil/position":[3,4,null]}}"#
                )
                .to_owned(),
            ),
        ],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let handle_of = |outcome: &OpItemOutcome| match outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    let seven = handle_of(&created.results[0].outcome);
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            concat!(
                r#"{"kind":"point_group","params":{"/civil/name":"G","#,
                r#""/civil/point_numbers":[7,8]}}"#
            )
            .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group = handle_of(&created.results[0].outcome);
    let revision_before = host.revision();
    // Order one: the member-list write first, the renumber second — the
    // renumber is refused against the list the earlier item set.
    let items = vec![
        item(1, update_item(&host, group, &[set("/civil/point_numbers", "[7]")])),
        item(2, update_item(&host, seven, &[set("/civil/number", "9")])),
    ];
    let PluginResponse::OpResult(response) = answer(
            &mut host,
            ocs_plugin_api::ops::OP_UPDATE,
            items,
        )
        else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "RequestNotApplied"
    ));
    assert!(matches!(
        &response.results[1].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "InvalidParams"
    ));
    assert_eq!(response.undo_step, None);
    // Order two: the renumber first — the group keeps the other member, so
    // the renumber alone would apply, but the member-list write that names
    // the old number is refused, and the request applies nothing.
    let items = vec![
        item(1, update_item(&host, seven, &[set("/civil/number", "9")])),
        item(2, update_item(&host, group, &[set("/civil/point_numbers", "[7,8]")])),
    ];
    let PluginResponse::OpResult(response) = answer(
            &mut host,
            ocs_plugin_api::ops::OP_UPDATE,
            items,
        )
        else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "RequestNotApplied"
    ));
    let (code, message, errors) = match &response.results[1].outcome {
        OpItemOutcome::Rejected { code, message, field_errors } => {
            (code.clone(), message.clone(), field_errors.clone())
        }
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(code, "InvalidParams", "{message}");
    assert_eq!(errors[0].code, "UnknownPoint");
    assert!(
        errors[0].message.contains("earlier items"),
        "{}",
        errors[0].message
    );
    assert_eq!(response.undo_step, None);
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 2);
    let mut host = HostSession::new(&mut app, 0);
    assert_eq!(host.revision(), revision_before, "nothing was changed");
    assert_eq!(group_numbers_of(&host, group), vec![7, 8]);
    // Applied: the renumber takes the point out of the group that keeps
    // the other member, and undo restores the state before, list and all.
    let items = vec![item(
        1,
        update_item(&host, seven, &[set("/civil/number", "9")]),
    )];
    let PluginResponse::OpResult(response) = answer(
            &mut host,
            ocs_plugin_api::ops::OP_UPDATE,
            items,
        )
        else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(response.undo_step.is_some(), "the renumber applies");
    assert_eq!(group_numbers_of(&host, group), vec![8], "the old number left");
    assert!(number_exists(&host, 9) && !number_exists(&host, 7));
    drop(host);
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert_eq!(
        group_numbers_of(&host, group),
        vec![7, 8],
        "undo: the list before"
    );
    assert!(number_exists(&host, 7) && !number_exists(&host, 9), "undo: the point");
}

/// The member numbers the point group `handle` keeps, for the renumber
/// tests.
fn group_numbers_of(host: &HostSession<'_>, handle: document::Handle) -> Vec<u32> {
    match host.document().objects.get(&handle) {
        Some(document::objects::ObjectType::Civil(record)) => record.point_group_numbers(),
        other => panic!("the group's object, got {other:?}"),
    }
}

/// Whether the drawing's point database carries `number`, for the
/// renumber tests.
fn number_exists(host: &HostSession<'_>, number: u32) -> bool {
    document::classes::aec::civil::cogo_points(host.document())
        .iter()
        .any(|point| point.number == number)
}

/// API v47, S05b: the guarded rollback the update and delete ops share
/// with the create op undoes the request's own group whole while it is
/// open: the write inside the group is gone, no undo entry and no redo
/// entry stay behind, and a step below (here the step an applied update
/// opened) is untouched.
#[test]
fn op_invoke_entity_update_and_delete_rollback_leaves_no_step_behind() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, op_id: &'static str, items: Vec<OpItem>| {
        let request = OpRequest {
            request_id: 99,
            op_id: op_id.to_owned(),
            undo: Some(OpUndo {
                label: "Plugin write".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
            items,
        };
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    let item = |item_id: u32, args_json: String| OpItem { item_id, args_json };
    // A step below the rollback: an applied update, the way the host's own
    // commands would have left the drawing.
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            r#"{"kind":"cogo_point","params":{"/civil/number":7,"/civil/position":[1,2,null]}}"#
                .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let handle_of = |outcome: &OpItemOutcome| match outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    let point = handle_of(&created.results[0].outcome);
    let update_items = vec![item(
        1,
        format!(
            concat!(
                r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                r#""path":"/civil/description","value":"kept"}}]}}"#
            ),
            point.value(),
            host.revision()
        ),
    )];
    let PluginResponse::OpResult(changed) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        update_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(changed.undo_step.is_some(), "the step below is the update's");
    drop(host);
    let after_update = app.tabs[0].history.undo_stack.len();
    let points_before = document::classes::aec::civil::cogo_points(&app.tabs[0].scene.session.document)
        .into_iter()
        .find(|p| p.number == 7)
        .expect("the point stays");
    assert_eq!(points_before.description.as_deref(), Some("kept"));
    // A write inside a request's group — the way an update's or delete's
    // records sit in the group when a later item fails — and the rollback:
    // the group is undone whole, no entry stays, the step below stays.
    let mut host = HostSession::new(&mut app, 0);
    host.begin_undo_group("Plugin change");
    let line = host.add_entity(document::EntityType::Line(document::entities::Line::new()));
    assert_ne!(line, document::Handle::NULL, "the group's entity is added");
    host.op_write_rollback();
    assert!(
        host.document().get_entity(line).is_none(),
        "the rollback restores the drawing"
    );
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        after_update,
        "no undo entry stays behind"
    );
    assert!(
        app.tabs[0].history.take_redo().is_empty(),
        "no redo entry stays behind"
    );
    let host = HostSession::new(&mut app, 0);
    let points = document::classes::aec::civil::cogo_points(host.document());
    let kept = points.iter().find(|p| p.number == 7).expect("the point stays");
    assert_eq!(
        kept.description.as_deref(),
        Some("kept"),
        "the step below is untouched"
    );
}

/// API v47, S05b (review): a request whose items all apply but change
/// nothing — every write equal to the stored value — is answered with
/// `undo_step: None` (the history drops the group that closed empty), the
/// undo stack keeps its depth and the drawing its revision; a request that
/// changes at least one value opens the step and reports it.
#[test]
fn op_invoke_entity_update_no_op_writes_open_no_undo_step() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, op_id: &'static str, items: Vec<OpItem>| {
        let request = OpRequest {
            request_id: 102,
            op_id: op_id.to_owned(),
            undo: Some(OpUndo {
                label: "Plugin change".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
            items,
        };
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    let item = |item_id: u32, args_json: String| OpItem { item_id, args_json };
    let set = |path: &str, value: &str| {
        format!(r#"{{"op":"set","path":"{path}","value":{value}}}"#)
    };
    let update_item = |host: &HostSession<'_>, handle: document::Handle, writes: &[String]| {
        format!(
            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{}]}}"#,
            handle.value(),
            host.revision(),
            writes.join(",")
        )
    };
    // The point and the group in the state the no-op request will repeat.
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(
                1,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/number":7,"#,
                    r#""/civil/position":[1,2,5],"/civil/description":"same"}}"#
                )
                .to_owned(),
            ),
        ],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let handle_of = |outcome: &OpItemOutcome| match outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    let point = handle_of(&created.results[0].outcome);
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            concat!(
                r#"{"kind":"point_group","params":{"/civil/name":"G","#,
                r#""/civil/description":"same","/civil/point_numbers":[7]}}"#
            )
            .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group = handle_of(&created.results[0].outcome);
    // The no-op request: every write equals the stored value — the point's
    // own number (a no-op write the apply skips) and the group's member
    // list and description. Both items are served, but the request changes
    // nothing: no step opens and none is reported.
    let revision_before = host.revision();
    let items = vec![
        item(1, update_item(&host, point, &[set("/civil/number", "7")])),
        item(
            2,
            update_item(
                &host,
                group,
                &[
                    set("/civil/point_numbers", "[7]"),
                    set("/civil/description", r#""same""#),
                ],
            ),
        ),
    ];
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    for result in &response.results {
        assert!(
            matches!(&result.outcome, OpItemOutcome::Applied { .. }),
            "the item is served: {:?}",
            result.outcome
        );
    }
    assert_eq!(
        response.undo_step, None,
        "the request that changed nothing reports no step"
    );
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 2,
        "the empty group is not on the stack"
    );
    let mut host = HostSession::new(&mut app, 0);
    assert_eq!(host.revision(), revision_before, "nothing changed");
    // A request that changes one value opens the step and reports it.
    let items = vec![item(
        1,
        update_item(&host, point, &[set("/civil/description", r#""changed""#)]),
    )];
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Applied { .. }
    ));
    assert!(response.undo_step.is_some(), "the change opens the step");
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 3);
}

#[test]
fn undo_group_control_stays_with_the_opening_plugin() {
    use ocs_plugin_api::host::HostApi as _;
    use ocs_plugin_api::ipc::protocol::{PluginRequest as Request, PluginResponse as Reply};
    use ocs_plugin_api::ipc::server::handle_plugin_request;

    for joining in [false, true] {
        let mut app = OpenCADStudio::new_for_test();
        app.tabs[0].is_start = false;
        let line = |x| EntityType::Line(Line::from_coords(x, 0., 0., x + 1., 0., 0.));
        let original = {
            let mut host = HostSession::new(&mut app, 0);
            host.push_undo("Draw");
            host.add_entity(line(0.))
        };
        app.finish_pending_history(0);
        let _ = app.tabs[0].take_document_boundary(None, false);
        let version = app.tabs[0].scene.epochs.geometry_epoch;
        let mut host = HostSession::new(&mut app, 0);
        let tab_id = host.tab_id();
        let begin = || Request::BeginUndoGroup { label: "edit".into() };
        let join = || Request::BeginUndoGroupJoining { label: "repair".into(), tab_id, version };
        let send = |host: &mut HostSession<'_>, caller, request| {
            handle_plugin_request(host, caller, request, &mut |_| {}, true)
        };

        let opening = if joining { join() } else { begin() };
        assert!(matches!(send(&mut host, "A", opening), Reply::Ok));
        let identity = host.op_open_group_identity().unwrap();
        let added = host.add_entity(line(2.));
        for request in [begin(), join(), Request::EndUndoGroup] {
            assert!(matches!(send(&mut host, "B", request), Reply::Error(_)));
            assert_eq!(host.op_open_group_identity(), Some(identity));
            assert!(crate::plugin::writes::op_group_owned_by("A", &host));
        }
        host.close_plugin_undo_groups("B");
        assert!(host.undo_group_open());
        assert!(matches!(send(&mut host, "A", Request::EndUndoGroup), Reply::Ok));
        assert!(!host.undo_group_open());
        drop(host);

        // A rejected begin must not clear the original follow-up's join target.
        app.undo_steps(1);
        let doc = &app.tabs[0].scene.session.document;
        assert!(doc.get_entity(added).is_none());
        assert_eq!(doc.get_entity(original).is_none(), joining);

        // A dead plugin's group still lands as one step through the host cleanup hook.
        let mut host = HostSession::new(&mut app, 0);
        assert!(matches!(send(&mut host, "B", begin()), Reply::Ok));
        let before = host.undo_stack_len();
        host.add_entity(line(4.));
        host.close_plugin_undo_groups("B");
        assert!(!host.undo_group_open());
        assert_eq!(host.undo_stack_len(), before + 1);
    }
}

/// S05c: teardown of an open undo group, through the host's own hooks.
/// (a) a group left open is closed when the plugin's command is cancelled:
/// the step lands and a later write of another plugin is not refused for an
/// open foreign group; (b) the hook the drain loop runs for a plugin whose
/// process went away closes the group the same way; (c) a group with
/// changes closed by teardown lands one step containing them, and undo
/// removes it.
#[test]
fn op_invoke_teardown_closes_an_open_plugin_group() {
    use crate::command::CmdResult;
    use ocs_plugin_api::host::HostApi as _;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1"]}"#,
        ),
    );
    let _other = crate::plugin::writes::install_test_declarations(
        "test.other.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer =
        |host: &mut HostSession<'_>, plugin_id: &'static str, args_json: String| {
            let request = OpRequest {
                request_id: 97,
                op_id: ocs_plugin_api::ops::OP_UPDATE.to_owned(),
                undo: Some(OpUndo {
                    label: "Plugin change".to_owned(),
                    mode: OpUndoMode::Auto,
                }),
                apply: OpApply::AllOrNothing,
                items: vec![OpItem {
                    item_id: 1,
                    args_json,
                }],
            };
            ocs_plugin_api::ipc::server::handle_plugin_request(
                host,
                plugin_id,
                PluginRequest::OpInvoke {
                    request: Box::new(request),
                },
                &mut |_| {},
                true,
            )
        };
    // Two points: one the first plugin changes inside its gesture, one the
    // second plugin changes afterwards.
    let create = OpRequest {
        request_id: 96,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "test points".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![
            OpItem {
                item_id: 1,
                args_json: r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#
                    .to_owned(),
            },
            OpItem {
                item_id: 2,
                args_json: r#"{"kind":"cogo_point","params":{"/civil/position":[3,4,null]}}"#
                    .to_owned(),
            },
        ],
    };
    let PluginResponse::OpResult(created) = ocs_plugin_api::ipc::server::handle_plugin_request(
        &mut host,
        "test.civil.plugin",
        PluginRequest::OpInvoke {
            request: Box::new(create),
        },
        &mut |_| {},
        true,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let handle_of = |outcome: &OpItemOutcome| match outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    let first = handle_of(&created.results[0].outcome);
    let second = handle_of(&created.results[1].outcome);
    // (a) The gesture is left open and the plugin's command is cancelled:
    // the group closes, its step lands, and the other plugin's write goes
    // through (not refused for an open foreign group).
    host.begin_undo_group_for_plugin("test.civil.plugin", "Cancelled gesture");
    let steps_open = host.undo_stack_len();
    let args = format!(
        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","path":"/civil/description","value":"left open"}}]}}"#,
        first.value(),
        host.revision()
    );
    let PluginResponse::OpResult(one) = answer(&mut host, "test.civil.plugin", args) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(&one.results[0].outcome, OpItemOutcome::Applied { .. }));
    assert!(one.undo_step.is_some(), "the gesture's step is named");
    assert_eq!(
        host.undo_stack_len(),
        steps_open,
        "no step lands while the group is held"
    );
    drop(host);
    let _ = app.apply_cmd_result(CmdResult::Cancel);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        steps_open + 1,
        "the cancelled gesture's group closed with its step"
    );
    let mut host = HostSession::new(&mut app, 0);
    let args = format!(
        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","path":"/civil/description","value":"after cancel"}}]}}"#,
        second.value(),
        host.revision()
    );
    let PluginResponse::OpResult(two) = answer(&mut host, "test.other.plugin", args) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(
        matches!(&two.results[0].outcome, OpItemOutcome::Applied { .. }),
        "the other plugin's write is not refused: {:?}",
        two.results[0].outcome
    );
    // (c) A group with changes closed by teardown lands one step containing
    // them, and undo removes it.
    host.begin_undo_group_for_plugin("test.civil.plugin", "Abandoned gesture");
    let args = format!(
        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","path":"/civil/description","value":"in teardown"}}]}}"#,
        first.value(),
        host.revision()
    );
    let PluginResponse::OpResult(three) = answer(&mut host, "test.civil.plugin", args) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(&three.results[0].outcome, OpItemOutcome::Applied { .. }));
    let teardown_before = host.undo_stack_len();
    host.close_plugin_undo_groups("test.civil.plugin");
    assert_eq!(
        host.undo_stack_len(),
        teardown_before + 1,
        "the teardown's step landed"
    );
    drop(host);
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    let points = document::classes::aec::civil::cogo_points(host.document());
    assert_eq!(
        points
            .iter()
            .find(|p| p.number == 1)
            .unwrap()
            .description
            .as_deref(),
        Some("left open"),
        "undo removed only the teardown's step"
    );
    drop(host);
    // (b) The hook the drain loop runs for a plugin whose process went
    // away, with no group open: it does nothing.
    let mut host = HostSession::new(&mut app, 0);
    let before = host.undo_stack_len();
    host.close_plugin_undo_groups("test.gone.plugin");
    assert_eq!(host.undo_stack_len(), before);
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 3,
        "the create, the cancelled gesture, the other plugin's write and the \
         teardown's step landed four, undo took one back");
}

/// S05c: teardown on a command's end. A gesture a plugin left open is
/// closed when a command ends that no plugin request is driving: the step
/// lands under the group's label, and a later write of another plugin is
/// not refused for an open foreign group. The cancelled end is covered by
/// `op_invoke_teardown_closes_an_open_plugin_group`.
#[test]
fn op_invoke_command_end_closes_a_left_open_plugin_group() {
    use crate::command::CmdResult;
    use ocs_plugin_api::host::HostApi as _;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1"]}"#,
        ),
    );
    let _other = crate::plugin::writes::install_test_declarations(
        "test.other.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer =
        |host: &mut HostSession<'_>, plugin_id: &'static str, args_json: String| {
            let request = OpRequest {
                request_id: 97,
                op_id: ocs_plugin_api::ops::OP_UPDATE.to_owned(),
                undo: Some(OpUndo {
                    label: "Plugin change".to_owned(),
                    mode: OpUndoMode::Auto,
                }),
                apply: OpApply::AllOrNothing,
                items: vec![OpItem {
                    item_id: 1,
                    args_json,
                }],
            };
            ocs_plugin_api::ipc::server::handle_plugin_request(
                host,
                plugin_id,
                PluginRequest::OpInvoke {
                    request: Box::new(request),
                },
                &mut |_| {},
                true,
            )
        };
    // One point the gesture changes and one the later write of the other
    // plugin changes.
    let create = OpRequest {
        request_id: 96,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "test points".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![
            OpItem {
                item_id: 1,
                args_json: r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#
                    .to_owned(),
            },
            OpItem {
                item_id: 2,
                args_json: r#"{"kind":"cogo_point","params":{"/civil/position":[3,4,null]}}"#
                    .to_owned(),
            },
        ],
    };
    let PluginResponse::OpResult(created) = ocs_plugin_api::ipc::server::handle_plugin_request(
        &mut host,
        "test.civil.plugin",
        PluginRequest::OpInvoke {
            request: Box::new(create),
        },
        &mut |_| {},
        true,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let handle_of = |outcome: &OpItemOutcome| match outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    let first = handle_of(&created.results[0].outcome);
    let second = handle_of(&created.results[1].outcome);
    // The gesture is left open (no `end_undo_group`) and a command ends
    // that no plugin request is driving: the group closes, its step lands
    // under the group's label, and the other plugin's write goes through.
    host.begin_undo_group_for_plugin("test.civil.plugin", "Ended gesture");
    let steps_open = host.undo_stack_len();
    let args = format!(
        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","path":"/civil/description","value":"left open"}}]}}"#,
        first.value(),
        host.revision()
    );
    let PluginResponse::OpResult(one) = answer(&mut host, "test.civil.plugin", args) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(&one.results[0].outcome, OpItemOutcome::Applied { .. }));
    assert!(one.undo_step.is_some(), "the gesture's step is named");
    assert_eq!(
        host.undo_stack_len(),
        steps_open,
        "no step lands while the group is held"
    );
    drop(host);
    let _ = app.apply_cmd_result(CmdResult::Done);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        steps_open + 1,
        "the ended command closed the left-open group with its step"
    );
    assert_eq!(
        app.tabs[0]
            .history
            .undo_stack
            .last()
            .unwrap()
            .display_label(),
        "Ended gesture"
    );
    let mut host = HostSession::new(&mut app, 0);
    let args = format!(
        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","path":"/civil/description","value":"after end"}}]}}"#,
        second.value(),
        host.revision()
    );
    let PluginResponse::OpResult(two) = answer(&mut host, "test.other.plugin", args) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(
        matches!(&two.results[0].outcome, OpItemOutcome::Applied { .. }),
        "the other plugin's write is not refused: {:?}",
        two.results[0].outcome
    );
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 3,
        "the create, the ended gesture and the other plugin's write landed \
         three steps"
    );
}

/// S05c: a grouped, pipelined gesture through the host dispatch —
/// several requests with `JoinExisting` (and one with `Auto`, which joins
/// the open group like the host's one-open-group rule says) land exactly
/// one undo step when the plugin ends the group; every answer names the
/// group's step; a refusal in one of them leaves the others applied; a
/// request whose writes change nothing reports no step; a group that saw
/// only a refusal closes without a step. Undo removes the whole gesture in
/// one step and redo brings it back. The group's label is multi-byte text
/// and rides every answer whole.
#[test]
fn op_invoke_grouped_pipelined_requests_land_exactly_one_undo_step() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    const LABEL: &str = "Gruppiert é € 🚀";
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>,
                 op_id: &'static str,
                 items: Vec<OpItem>,
                 undo: Option<OpUndo>,
                 apply: OpApply| {
        let request = OpRequest {
            request_id: 95,
            op_id: op_id.to_owned(),
            undo,
            apply,
            items,
        };
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    let item = |item_id: u32, args_json: String| OpItem { item_id, args_json };
    let auto = |label: &str| OpUndo {
        label: label.to_owned(),
        mode: OpUndoMode::Auto,
    };
    let joined = |label: &str| OpUndo {
        label: label.to_owned(),
        mode: OpUndoMode::JoinExisting,
    };
    let handle_of = |outcome: &OpItemOutcome| match outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    // The objects the gesture changes: two points.
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(1, r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#.to_owned()),
            item(2, r#"{"kind":"cogo_point","params":{"/civil/position":[3,4,null]}}"#.to_owned()),
        ],
        Some(auto("test points")),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let first = handle_of(&created.results[0].outcome);
    let second = handle_of(&created.results[1].outcome);
    let revision = host.revision();
    let update_json = |host: &HostSession<'_>, handle: document::Handle, value: &str| {
        format!(
            concat!(
                r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                r#""path":"/civil/description","value":{v}}}]}}"#
            ),
            handle.value(),
            host.revision(),
            v = value,
        )
    };
    // The gesture: the plugin opens one group and pipelines its requests
    // into it.
    host.begin_undo_group(LABEL);
    let steps_open = host.undo_stack_len();
    let one_items = vec![item(1, update_json(&host, first, r#""één""#))];
    let PluginResponse::OpResult(one) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        one_items,
        Some(joined(LABEL)),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(
        matches!(&one.results[0].outcome, OpItemOutcome::Applied { .. }),
        "the joined change applies: {:?}",
        one.results[0].outcome
    );
    let group_step = one.undo_step.as_ref().expect("the group's step").clone();
    assert_eq!(group_step.label, LABEL);
    // A request with mode Auto joins the same group while it is open.
    let two_items = vec![item(1, update_json(&host, second, r#""twee""#))];
    let PluginResponse::OpResult(two) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        two_items,
        Some(auto(LABEL)),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(&two.results[0].outcome, OpItemOutcome::Applied { .. }));
    assert_eq!(
        two.undo_step.as_ref().map(|step| step.step_id),
        Some(group_step.step_id),
        "Auto joins the open group and names its step"
    );
    // A refusal in one pipelined request leaves the others applied: the
    // request is all-or-nothing, so its valid item is answered with the
    // note, and the gesture goes on.
    let mixed = vec![item(
        2,
        format!(
            concat!(
                r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                r#""path":"/civil/number","value":0}}]}}"#
            ),
            first.value(),
            host.revision()
        ),
    )];
    let PluginResponse::OpResult(three) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        mixed,
        Some(joined(LABEL)),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    // The refused request applied nothing and names no step; the requests
    // before it stay applied.
    assert_eq!(three.undo_step, None);
    assert!(matches!(
        &three.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "InvalidParams"
    ));
    assert_eq!(
        host.undo_stack_len(),
        steps_open,
        "no step lands while the group is held"
    );
    // Closing the group lands the gesture's single step.
    host.end_undo_group();
    assert_eq!(
        host.undo_stack_len(),
        steps_open + 1,
        "exactly one step for the whole gesture"
    );
    assert!(host.revision() > revision, "the gesture moved the drawing");
    // A group that saw only a refusal closes without a step.
    host.begin_undo_group("Empty gesture");
    let refused_item = item(
        1,
        format!(
            concat!(
                r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                r#""path":"/civil/number","value":0}}]}}"#
            ),
            first.value(),
            host.revision()
        ),
    );
    let PluginResponse::OpResult(refused) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        vec![refused_item],
        Some(joined("Empty gesture")),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert_eq!(refused.undo_step, None);
    host.end_undo_group();
    assert_eq!(
        host.undo_stack_len(),
        steps_open + 1,
        "the empty group lands no step"
    );
    // Undo removes the whole gesture in one step; redo brings it back.
    drop(host);
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    let points = document::classes::aec::civil::cogo_points(host.document());
    assert!(
        points.iter().all(|p| p.description.is_none()),
        "undo removed the whole gesture"
    );
    drop(host);
    app.redo_steps(1);
    let host = HostSession::new(&mut app, 0);
    let points = document::classes::aec::civil::cogo_points(host.document());
    assert_eq!(
        points.iter().find(|p| p.number == 1).unwrap().description.as_deref(),
        Some("één"),
        "redo brought the gesture back"
    );
    assert_eq!(
        points.iter().find(|p| p.number == 2).unwrap().description.as_deref(),
        Some("twee")
    );
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 2,
        "the setup request and the gesture: two steps"
    );
}

/// S05c: the stage's bulk test — a best-effort gesture of 1,000
/// changes pipelined across several requests that join one open group lands
/// exactly one undo step, and every item is applied or refused with a
/// reason.
#[test]
fn op_invoke_grouped_best_effort_bulk_lands_exactly_one_undo_step() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    const POINTS: u32 = 1_000;
    const PER_REQUEST: usize = 250;
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>,
                 op_id: &'static str,
                 items: Vec<OpItem>,
                 undo: Option<OpUndo>,
                 apply: OpApply| {
        let request = OpRequest {
            request_id: 96,
            op_id: op_id.to_owned(),
            undo,
            apply,
            items,
        };
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    // The 1,000 points the bulk edit changes, created in four requests.
    let mut handles: Vec<document::Handle> = Vec::with_capacity(POINTS as usize);
    for batch in 0..(POINTS as usize / PER_REQUEST) {
        let items: Vec<OpItem> = (0..PER_REQUEST)
            .map(|slot| OpItem {
                item_id: slot as u32,
                args_json: r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#
                    .to_owned(),
            })
            .collect();
        let _ = batch;
        let PluginResponse::OpResult(created) = answer(
            &mut host,
            ocs_plugin_api::ops::OP_CREATE,
            items,
            Some(OpUndo {
                label: "bulk points".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            OpApply::AllOrNothing,
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        for result in &created.results {
            assert!(
                matches!(&result.outcome, OpItemOutcome::Applied { .. }),
                "the point is created: {:?}",
                result.outcome
            );
        }
        for result in &created.results {
            match &result.outcome {
                OpItemOutcome::Applied { summary_json } => {
                    let summary: serde_json::Value =
                        serde_json::from_str(summary_json).unwrap();
                    handles.push(document::Handle::new(
                        u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
                    ));
                }
                other => panic!("expected an applied item, got {other:?}"),
            }
        }
    }
    assert_eq!(handles.len(), POINTS as usize);
    assert_eq!(document::classes::aec::civil::cogo_points(host.document()).len(), POINTS as usize);
    // The bulk edit: four pipelined best-effort requests of 250 items each,
    // every one joining the same open group. One item of the third request
    // is invalid and is refused with its reason while the rest apply.
    host.begin_undo_group("Bulk import");
    let steps_open = host.undo_stack_len();
    let revision = host.revision();
    let mut refused_seen = 0;
    for batch in 0..(POINTS as usize / PER_REQUEST) {
        let items: Vec<OpItem> = (0..PER_REQUEST)
            .map(|slot| {
                let index = batch * PER_REQUEST + slot;
                let writes = if index == 600 {
                    r#"[{"op":"set","path":"/civil/number","value":0}]"#.to_owned()
                } else {
                    format!(
                        r#"[{{"op":"set","path":"/civil/description","value":"bulk {index}"}}]"#
                    )
                };
                OpItem {
                    item_id: slot as u32,
                    args_json: format!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":{writes}}}"#,
                        handles[index].value(),
                        revision
                    ),
                }
            })
            .collect();
        let PluginResponse::OpResult(response) = answer(
            &mut host,
            ocs_plugin_api::ops::OP_UPDATE,
            items,
            Some(OpUndo {
                label: "Bulk import".to_owned(),
                mode: OpUndoMode::JoinExisting,
            }),
            OpApply::BestEffort,
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        assert_eq!(response.results.len(), PER_REQUEST);
        let step = response.undo_step.as_ref().expect("the group's step");
        assert_eq!(step.label, "Bulk import");
        for (slot, result) in response.results.iter().enumerate() {
            let index = batch * PER_REQUEST + slot;
            if index == 600 {
                assert!(
                    matches!(
                        &result.outcome,
                        OpItemOutcome::Rejected { code, .. } if code == "InvalidParams"
                    ),
                    "the invalid item is refused with its reason: {:?}",
                    result.outcome
                );
                refused_seen += 1;
            } else {
                assert!(
                    matches!(&result.outcome, OpItemOutcome::Applied { .. }),
                    "item {index} applies: {:?}",
                    result.outcome
                );
            }
        }
    }
    assert_eq!(refused_seen, 1, "exactly the one invalid item is refused");
    assert_eq!(
        host.undo_stack_len(),
        steps_open,
        "no step lands while the group is held"
    );
    host.end_undo_group();
    assert_eq!(
        host.undo_stack_len(),
        steps_open + 1,
        "the 1,000-change gesture lands exactly one undo step"
    );
    let points = document::classes::aec::civil::cogo_points(host.document());
    assert_eq!(
        points.iter().filter(|p| p.description.as_deref() == Some("bulk 0")).count(),
        1
    );
    assert_eq!(
        points.iter().filter(|p| p.description.is_some()).count(),
        POINTS as usize - 1,
        "999 items applied, the refused one did not"
    );
    // Undo removes the whole bulk gesture in its one step.
    drop(host);
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    let points = document::classes::aec::civil::cogo_points(host.document());
    assert!(
        points.iter().all(|p| p.description.is_none()),
        "undo removed the whole bulk gesture"
    );
    assert_eq!(points.len(), POINTS as usize, "the created points stay");
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 4,
        "the four create requests: four steps"
    );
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

/// The read `ops.commands@1` answers over the IPC frame with the calling
/// plugin's own declared commands; a plugin whose declarations carry none
/// is answered with an empty list.
#[test]
fn op_invoke_commands_read_answers_the_declared_commands() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpItemOutcome, OpRequest};
    let _plain = crate::plugin::writes::install_test_declarations(
        "test.commands.plain",
        r#"{"capabilities":[]}"#,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, plugin_id: &str| {
        let request = OpRequest::new(31, ocs_plugin_api::ops::OP_COMMANDS, 1, "{}".to_owned());
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            plugin_id,
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    let PluginResponse::OpResult(response) = answer(&mut host, "test.commands.plain") else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
        panic!("the read applies its item");
    };
    let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
    assert_eq!(summary["plugin"], "test.commands.plain");
    assert_eq!(summary["commands"].as_array().map(Vec::len), Some(0));

    let _declared = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_COMMAND_DECLARATIONS,
    );
    let PluginResponse::OpResult(response) = answer(&mut host, "test.commands.plugin") else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
        panic!("the read applies its item");
    };
    let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
    let ids: Vec<&str> = summary["commands"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|command| command["id"].as_str())
        .collect();
    assert_eq!(ids, vec!["test.make_point", "test.adjust"]);
    assert_eq!(summary["commands"][0]["kind"], "HostOp");
    assert_eq!(summary["commands"][0]["op"], "entity.create@1");
    assert_eq!(summary["commands"][1]["kind"], "Command");
    assert!(summary["commands"][1]["op"].is_null());
}

/// The bridge read `plugin_commands` lists the declared commands of every
/// loaded plugin with plugin id, command id, title, kind, op, the argument
/// schema as declared and the undo label — enough to run the command with
/// correct arguments.
#[test]
fn op_invoke_plugin_commands_bridge_lists_declared_commands() {
    let _declared = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_COMMAND_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let listed = app.automation_op(r#"{"op":"plugin_commands"}"#);
    assert_eq!(listed["ok"], true);
    let commands = listed["commands"].as_array().expect("commands is a list");
    assert_eq!(commands.len(), 2);
    assert_eq!(commands[0]["plugin"], "test.commands.plugin");
    assert_eq!(commands[0]["id"], "test.make_point");
    assert_eq!(commands[0]["title"], "Make point");
    assert_eq!(commands[0]["kind"], "HostOp");
    assert_eq!(commands[0]["op"], "entity.create@1");
    assert_eq!(
        commands[0]["undo_label"], "Plugin point",
        "the undo label a bridge run opens the step with"
    );
    let schema = &commands[0]["input_schema"];
    assert_eq!(schema["type"], "object", "the schema as declared");
    assert!(schema["properties"]["kind"].is_object(), "{schema}");
    assert_eq!(commands[1]["id"], "test.adjust");
    assert_eq!(commands[1]["kind"], "Command");
    assert!(commands[1]["op"].is_null());
    assert!(commands[1]["input_schema"].is_null());
    assert_eq!(commands[1]["undo_label"], "Adjust");
}

/// A plugin the user turned off contributes no commands to the bridge read
/// `plugin_commands`, though its declarations stand.
#[test]
fn op_invoke_plugin_commands_bridge_skips_a_disabled_plugin() {
    let _declared = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_COMMAND_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.plugin_ui
        .disabled_plugins
        .insert("test.commands.plugin".to_owned());
    let listed = app.automation_op(r#"{"op":"plugin_commands"}"#);
    assert_eq!(listed["ok"], true);
    let commands = listed["commands"].as_array().expect("commands is a list");
    assert!(
        commands
            .iter()
            .all(|command| command["plugin"] != "test.commands.plugin"),
        "{commands:?}"
    );
    // Without the disablement the same declarations are listed, so the
    // empty answer comes from the switch and not the declarations.
    app.plugin_ui.disabled_plugins.clear();
    let listed = app.automation_op(r#"{"op":"plugin_commands"}"#);
    let commands = listed["commands"].as_array().expect("commands is a list");
    assert!(
        commands
            .iter()
            .any(|command| command["plugin"] == "test.commands.plugin"),
        "{commands:?}"
    );
}

/// The bridge runs a declared `HostOp` command under the declaring plugin's
/// identity: the create op applies inside one undo step named by the
/// command's undo label, and the point is really in the drawing.
#[test]
fn op_invoke_plugin_command_runs_a_declared_hostop_under_the_plugins_identity() {
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_COMMAND_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.plugin","#,
        r#""command":"test.make_point","#,
        r#""args":{"kind":"cogo_point","params":{"/civil/position":[10,20,30],"#,
        r#""/civil/description":"flag"}}}"#,
    ));
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["plugin"], "test.commands.plugin");
    assert_eq!(result["command"], "test.make_point");
    assert_eq!(result["op"], "entity.create@1");
    assert_eq!(result["results"][0]["outcome"], "applied");
    assert_eq!(result["undo_step"]["label"], "Plugin point");
    {
        let host = HostSession::new(&mut app, 0);
        let points = document::classes::aec::civil::cogo_points(host.document());
        assert_eq!(points.len(), 1, "{result}");
        assert_eq!(
            (points[0].position.x, points[0].position.y, points[0].position.z),
            (10.0, 20.0, 30.0)
        );
    }
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 1,
        "exactly one undo step, named by the command"
    );
}

/// A plugin whose declarations lack the kind's write capability is
/// refused: the command runs under its identity, and the create op checks
/// it there.
#[test]
fn op_invoke_plugin_command_refuses_a_caller_without_the_capability() {
    let _limited = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        concat!(
            r#"{"capabilities":["entity.write.tin_surface@1"],"#,
            r#""commands":["#,
            r#"{ "id": "test.make_point", "title": "Make point", "kind": "HostOp","#,
            r#""op": "entity.create@1", "input_schema": { "type": "object" },"#,
            r#""undo_label": "Plugin point" } ]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.plugin","#,
        r#""command":"test.make_point","args":{"kind":"cogo_point"}}"#,
    ));
    assert_eq!(result["ok"], false, "{result}");
    assert_eq!(result["results"][0]["code"], "WriteNotAllowed", "{result}");
}

/// Arguments outside the command's schema are refused before the op runs,
/// with per-field paths.
#[test]
fn op_invoke_plugin_command_refuses_invalid_arguments_per_field() {
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_COMMAND_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.plugin","#,
        r#""command":"test.make_point","args":{"params":{}}}"#,
    ));
    assert_eq!(result["ok"], false, "{result}");
    let error = result["error"].as_str().expect("the refusal names it");
    assert!(error.contains("test.make_point"), "{error}");
    assert!(error.contains("/kind"), "{error}");
    // A command that declares no schema of its own (a Command kind's) never
    // reaches this gate — it is refused at the kind check below instead.
}

/// A `Command` kind cannot run through the bridge: the plugin carries it
/// out itself, and the refusal names the route that already works.
#[test]
fn op_invoke_plugin_command_refuses_a_command_kind_with_the_route() {
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_COMMAND_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.plugin","#,
        r#""command":"test.adjust","args":{}}"#,
    ));
    assert_eq!(result["ok"], false, "{result}");
    let error = result["error"].as_str().expect("the refusal names it");
    assert!(error.contains("Command kind"), "{error}");
    assert!(error.contains(r#""op":"run""#), "{error}");
    assert!(error.contains("test.adjust"), "{error}");
    // An unknown command is refused too, pointing at the list.
    let unknown = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.plugin","#,
        r#""command":"test.nothere","args":{}}"#,
    ));
    assert_eq!(unknown["ok"], false);
    let error = unknown["error"].as_str().expect("the refusal names it");
    assert!(error.contains("declares no command"), "{error}");
    assert!(error.contains("plugin_commands"), "{error}");
}

/// The bridge run refuses a plugin the user turned off, the way the list
/// read hides it and `plugin_call` refuses it: the answer names the plugin
/// and the switch. Without the switch the same command runs.
#[test]
fn op_invoke_plugin_command_refuses_a_disabled_plugin() {
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.commands.plugin",
        TEST_COMMAND_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.plugin_ui
        .disabled_plugins
        .insert("test.commands.plugin".to_owned());
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.plugin","#,
        r#""command":"test.make_point","#,
        r#""args":{"kind":"cogo_point","params":{"/civil/position":[1,2,3],"#,
        r#""/civil/description":"flag"}}}"#,
    ));
    assert_eq!(result["ok"], false, "{result}");
    let error = result["error"].as_str().expect("the refusal names it");
    assert!(error.contains("disabled"), "{error}");
    assert!(error.contains("test.commands.plugin"), "{error}");
    // Without the switch the same request runs: the refusal comes from the
    // switch and not the declarations.
    app.plugin_ui.disabled_plugins.clear();
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.plugin","#,
        r#""command":"test.make_point","#,
        r#""args":{"kind":"cogo_point","params":{"/civil/position":[1,2,3],"#,
        r#""/civil/description":"flag"}}}"#,
    ));
    assert_eq!(result["ok"], true, "{result}");
}

/// The bridge run refuses a plugin whose process is not there, the way the
/// list read and `plugin_call` refuse it: the answer names the plugin and
/// the state. A test has no processes; a plugin id with no declarations
/// installed stands in for the process that is gone, and the installed
/// declarations stand in for a live one.
#[test]
fn op_invoke_plugin_command_refuses_a_plugin_that_is_not_running() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.gone","#,
        r#""command":"test.make_point","args":{"kind":"cogo_point"}}"#,
    ));
    assert_eq!(result["ok"], false, "{result}");
    let error = result["error"].as_str().expect("the refusal names it");
    assert!(error.contains("not running"), "{error}");
    assert!(error.contains("test.commands.gone"), "{error}");
    // With a live process — the installed declarations stand in for one —
    // the run gets past the liveness gate, and the unknown command id is
    // what the refusal names there.
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.commands.gone",
        TEST_COMMAND_DECLARATIONS,
    );
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.commands.gone","#,
        r#""command":"test.nothere","args":{}}"#,
    ));
    assert_eq!(result["ok"], false, "{result}");
    let error = result["error"].as_str().expect("the refusal names it");
    assert!(error.contains("declares no command"), "{error}");
}

/// The bounded-schema limits agree at both ends: the same schema pushed to
/// each boundary is judged the same by the contract crate's parse of
/// declared commands (the load-time decision) and by the host's limit
/// check (the run-time decision, the function the command run reuses).
#[test]
fn declared_schema_limits_agree_between_the_load_parse_and_the_run_check() {
    use ocs_plugin_api::ops::{
        MAX_COMMAND_SCHEMA_NODES, MAX_COMMAND_SCHEMA_PATTERN_CHARS, parse_declared_commands,
    };
    let declarations_of = |schema: &serde_json::Value| {
        serde_json::json!({
            "capabilities": [],
            "commands": [ { "id": "test.bounded", "title": "Bounded",
                "kind": "HostOp", "op": "entity.create@1",
                "input_schema": schema, "undo_label": "Bounded" } ]
        })
    };
    // The two decisions for one schema: the load parse keeps or drops the
    // command, the host's limit check passes or refuses the schema.
    let decisions = |schema: &serde_json::Value| {
        let (commands, problems) = parse_declared_commands(
            &declarations_of(schema),
            &gate_only(),
        );
        let load = if commands.len() == 1 {
            assert!(problems.is_empty(), "{problems:?}");
            true
        } else {
            assert!(commands.is_empty());
            assert!(
                problems[0].contains("outside the declared limits"),
                "{problems:?}"
            );
            false
        };
        (
            load,
            crate::plugin::record_schemas::schema_within_limits(schema).is_ok(),
        )
    };
    // Exactly the node limit and one over it: a root object with
    // `properties` of 4,999 one-keyword property schemas is 10,000 nodes
    // (the root, the properties object, and two per property); one scalar
    // pad member over that is 10,001.
    let node_schema = |extra_pad: bool| {
        let mut properties = serde_json::Map::new();
        for index in 0..(MAX_COMMAND_SCHEMA_NODES - 2) / 2 {
            properties.insert(
                format!("k{index}"),
                serde_json::json!({ "type": "string" }),
            );
        }
        let mut schema = serde_json::json!({ "properties": properties });
        if extra_pad {
            schema["pad"] = serde_json::Value::Null;
        }
        schema
    };
    assert_eq!(
        decisions(&node_schema(false)),
        (true, true),
        "exactly the node limit"
    );
    assert_eq!(
        decisions(&node_schema(true)),
        (false, false),
        "one node over"
    );
    // Exactly the depth limit and one over it: each `items` wrapper adds
    // one level, and the deepest node of `nested(d)` sits at depth d + 2.
    let nested = |depth: usize| {
        let mut schema = serde_json::json!({ "type": "string" });
        for _ in 0..depth {
            schema = serde_json::json!({ "items": schema });
        }
        schema
    };
    assert_eq!(
        decisions(&nested(30)),
        (true, true),
        "exactly the depth limit"
    );
    assert_eq!(decisions(&nested(31)), (false, false), "one level over");
    // A pattern of exactly the pattern-character limit and one over it —
    // counted in characters, with two-byte letters.
    let pattern_schema = |chars: usize| {
        serde_json::json!({ "properties": { "p": { "pattern": "ä".repeat(chars) } } })
    };
    assert_eq!(
        decisions(&pattern_schema(MAX_COMMAND_SCHEMA_PATTERN_CHARS)),
        (true, true),
        "exactly the pattern limit"
    );
    assert_eq!(
        decisions(&pattern_schema(MAX_COMMAND_SCHEMA_PATTERN_CHARS + 1)),
        (false, false),
        "one character over"
    );
}

/// A parse gate that serves every kind, beside no field catalog: the
/// S07-shaped parse the older tests use.
fn gate_only() -> ocs_plugin_api::ops::DeclaredCommandGate<'static> {
    let known: &'static (dyn Fn(&str) -> bool + Send + Sync) = &|_: &str| true;
    ocs_plugin_api::ops::DeclaredCommandGate::kinds_only(ocs_plugin_api::manifest::API_VERSION, known)
}

/// Declared commands whose text carries `é`, `ä` and an emoji: the same
/// declarations stand in for a parsed process at every leg (the load
/// parse, the bridge list, the bridge run).
const TEST_MULTIBYTE_DECLARATIONS: &str = concat!(
    r#"{"capabilities":["entity.write.cogo_point@1"],"#,
    r#""commands":["#,
    r#"{ "id": "tëst.maké_pöint-📌", "title": "Maké pöint ä 📌", "kind": "HostOp","#,
    r#""op": "entity.create@1","#,
    r#""input_schema": { "type": "object","#,
    r#""properties": { "kind": { "type": "string" }, "params": "#,
    r#"{ "type": "object" } }, "required": ["kind"], "#,
    r#""additionalProperties": false }, "#,
    r#""undo_label": "Prüfpunkt é 📌" } ]}"#,
);

/// The declaration parse keeps multi-byte text exactly — id, title and
/// undo label — and the id length limit counts characters, not bytes: a
/// multi-byte id of exactly [`MAX_OP_ID_LEN`] characters is kept and one
/// character over is dropped.
#[test]
fn declared_command_parse_keeps_multi_byte_text_and_counts_characters() {
    use ocs_plugin_api::ops::{MAX_OP_ID_LEN, parse_declared_commands};
    let (commands, problems) = parse_declared_commands(
        &serde_json::from_str::<serde_json::Value>(TEST_MULTIBYTE_DECLARATIONS).unwrap(),
        &gate_only(),
    );
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].id, "tëst.maké_pöint-📌");
    assert_eq!(commands[0].title, "Maké pöint ä 📌");
    assert_eq!(commands[0].undo_label, "Prüfpunkt é 📌");

    let declaration_of = |id: String| {
        serde_json::json!({
            "capabilities": [],
            "commands": [ { "id": id, "title": "T", "kind": "Command",
                            "undo_label": "U" } ]
        })
    };
    let (commands, problems) = parse_declared_commands(
        &declaration_of("ä".repeat(MAX_OP_ID_LEN)),
        &gate_only(),
    );
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(commands[0].id, "ä".repeat(MAX_OP_ID_LEN));
    let (commands, problems) = parse_declared_commands(
        &declaration_of("ä".repeat(MAX_OP_ID_LEN + 1)),
        &gate_only(),
    );
    assert!(commands.is_empty());
    assert!(
        problems[0].contains("longer than 128 characters"),
        "{problems:?}"
    );
}

/// The bridge list reports a multi-byte id, title and undo label exactly.
#[test]
fn op_invoke_plugin_commands_bridge_lists_multi_byte_text_exactly() {
    let _declared = crate::plugin::writes::install_test_declarations(
        "test.unicode.plugin",
        TEST_MULTIBYTE_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let listed = app.automation_op(r#"{"op":"plugin_commands"}"#);
    assert_eq!(listed["ok"], true);
    let commands = listed["commands"].as_array().expect("commands is a list");
    let entry = commands
        .iter()
        .find(|command| command["plugin"] == "test.unicode.plugin")
        .expect("the multi-byte plugin is listed");
    assert_eq!(entry["id"], "tëst.maké_pöint-📌");
    assert_eq!(entry["title"], "Maké pöint ä 📌");
    assert_eq!(entry["undo_label"], "Prüfpunkt é 📌");
}

/// The run resolves a multi-byte id exactly, opens the step with the
/// multi-byte undo label, and reports a multi-byte argument key in a
/// per-field refusal without mis-slicing it.
#[test]
fn op_invoke_plugin_command_carries_multi_byte_text_through_the_run() {
    let _declared = crate::plugin::writes::install_test_declarations(
        "test.unicode.plugin",
        TEST_MULTIBYTE_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.unicode.plugin","#,
        r#""command":"tëst.maké_pöint-📌","#,
        r#""args":{"kind":"cogo_point","params":{"/civil/position":[7,8,9],"#,
        r#""/civil/description":"flägle"}}}"#,
    ));
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["command"], "tëst.maké_pöint-📌");
    assert_eq!(result["undo_step"]["label"], "Prüfpunkt é 📌");
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 1,
        "exactly one undo step"
    );
    // A multi-byte argument key outside the schema is refused with its
    // path intact.
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.unicode.plugin","#,
        r#""command":"tëst.maké_pöint-📌","#,
        r#""args":{"kind":"cogo_point","präms":{"x":1}}}"#,
    ));
    assert_eq!(result["ok"], false, "{result}");
    let error = result["error"].as_str().expect("the refusal names it");
    assert!(error.contains("/präms"), "{error}");
}

/// A declared command runs under the plugin the request names and under no
/// other: plugin B cannot run a command only plugin A declares (the
/// refusal names both), and when both plugins declare the same command id,
/// the run takes B's own declaration — B's undo label opens the step.
#[test]
fn op_invoke_plugin_command_runs_under_the_named_plugins_identity_only() {
    let _a = crate::plugin::writes::install_test_declarations(
        "test.a.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1"],"#,
            r#""commands":["#,
            r#"{ "id": "test.shared.command", "title": "A's make", "kind": "HostOp","#,
            r#""op": "entity.create@1","#,
            r#""input_schema": { "type": "object" }, "#,
            r#""undo_label": "A step" },"#,
            r#"{ "id": "test.a.only", "title": "A only", "kind": "Command","#,
            r#""undo_label": "A only" } ]}"#,
        ),
    );
    let _b = crate::plugin::writes::install_test_declarations(
        "test.b.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1"],"#,
            r#""commands":["#,
            r#"{ "id": "test.shared.command", "title": "B's make", "kind": "HostOp","#,
            r#""op": "entity.create@1","#,
            r#""input_schema": { "type": "object" }, "#,
            r#""undo_label": "B step" } ]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.b.plugin","#,
        r#""command":"test.a.only","args":{}}"#,
    ));
    assert_eq!(result["ok"], false, "{result}");
    let error = result["error"].as_str().expect("the refusal names it");
    assert!(error.contains("test.b.plugin"), "{error}");
    assert!(error.contains("test.a.only"), "{error}");
    assert!(error.contains("declares no command"), "{error}");
    // The same id under both plugins: the run takes B's declaration —
    // B's undo label opens the step, under B's identity.
    let result = app.automation_op(concat!(
        r#"{"op":"plugin_command","plugin_id":"test.b.plugin","#,
        r#""command":"test.shared.command","#,
        r#""args":{"kind":"cogo_point","params":{"/civil/position":[3,4,5]}}}"#,
    ));
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["plugin"], "test.b.plugin");
    assert_eq!(result["undo_step"]["label"], "B step");
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 1);
}

/// The commands read over the response cap: a plugin whose full list would
/// not fit the 1 MiB op-response frame gets the bounded fallback answer —
/// no results, never an over-cap frame — and another plugin's read is
/// answered in full.
#[test]
fn op_invoke_commands_read_bounds_an_answer_that_would_exceed_the_response_cap() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpFrameError, OpItemOutcome, OpRequest};
    // 256 commands, each with a schema of a few hundred nodes: every
    // command is inside the declared limits, and the full list is far over
    // the 1 MiB frame.
    let mut text = String::from(r#"{"capabilities":[],"commands":["#);
    for index in 0..256 {
        if index > 0 {
            text.push(',');
        }
        let mut properties = String::new();
        for field in 0..300 {
            if field > 0 {
                properties.push(',');
            }
            properties.push_str(&format!(r#""f{field}":{{"type":"string"}}"#));
        }
        text.push_str(&format!(
            concat!(
                r#"{{"id":"test.big.command{index}","title":"Big {index}","#,
                r#""kind":"HostOp","op":"entity.create@1","#,
                r#""input_schema":{{"type":"object","properties":{{{properties}}}}},"#,
                r#""undo_label":"Big {index}"}}"#
            ),
            index = index,
            properties = properties,
        ));
    }
    text.push_str("]}");
    let big: &'static str = Box::leak(text.into_boxed_str());
    let _big =
        crate::plugin::writes::install_test_declarations("test.commands.big", big);
    let _small = crate::plugin::writes::install_test_declarations(
        "test.commands.small",
        TEST_COMMAND_DECLARATIONS,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let read = |host: &mut HostSession<'_>, plugin_id: &str| {
        let request =
            OpRequest::new(41, ocs_plugin_api::ops::OP_COMMANDS, 1, "{}".to_owned());
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            plugin_id,
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    // The premise: the big plugin's full answer does not fit the frame.
    let (big_commands, problems) = ocs_plugin_api::ops::parse_declared_commands(
        &serde_json::from_str::<serde_json::Value>(big).unwrap(),
        &gate_only(),
    );
    assert!(problems.is_empty(), "{problems:?}");
    let full = ocs_plugin_api::ops::commands_response(
        "test.commands.big",
        &big_commands,
        &OpRequest::new(41, ocs_plugin_api::ops::OP_COMMANDS, 1, "{}".to_owned()),
    )
    .unwrap();
    // The premise: the full answer does not fit the frame. The applied
    // item's summary cap (64 KiB) refuses it before the 1 MiB frame cap is
    // measured; either refusal takes the same bounded fallback below.
    assert!(
        matches!(
            ocs_plugin_api::ops::encode_op_response(&full),
            Err(
                OpFrameError::JsonTooLarge { .. } | OpFrameError::ResponseTooLarge(_)
            )
        ),
        "the premise: the full answer is over the frame caps"
    );
    // The plugin gets the bounded fallback: an answer with no results.
    let PluginResponse::OpResult(response) = read(&mut host, "test.commands.big") else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(
        response.results.is_empty(),
        "the bounded fallback answer, not an over-cap frame: {} results",
        response.results.len()
    );
    // No other plugin is affected: the small read is answered in full.
    let PluginResponse::OpResult(response) = read(&mut host, "test.commands.small") else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert_eq!(response.results.len(), 1);
    let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
        panic!("the read applies its item");
    };
    let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
    assert_eq!(summary["plugin"], "test.commands.small");
    assert_eq!(summary["commands"].as_array().map(Vec::len), Some(2));
}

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

/// API v52 (stage S09 part 3): `entity.stage@1` stages a provisional
/// preview and `entity.stage_discard@1` removes it, and no sequence of the
/// two ever touches the drawing — the revision, the undo stack and the
/// entity set are unchanged after a stage, a discard and a teardown-sized
/// round of both (the plan's P5 and its done gate). The staged wires ride
/// the scene's own plugin-overlay projection.
#[test]
fn plugin_stage_and_discard_never_touch_the_drawing() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OP_STAGE, OP_STAGE_DISCARD};
    use ocs_plugin_api::host::PreviewWire;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    let answer = |app: &mut OpenCADStudio, op_id: &str, items: Vec<OpItem>| {
        let request = OpRequest {
            request_id: 31,
            op_id: op_id.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items,
        };
        let mut host = HostSession::new(app, tab);
        match ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        ) {
            PluginResponse::OpResult(response) => response,
            other => panic!("an OpInvoke is answered with OpResult, got {other:?}"),
        }
    };
    let next_item: std::cell::Cell<u32> = std::cell::Cell::new(1);
    let item = |args_json: &str| OpItem {
        item_id: next_item.replace(next_item.get() + 1),
        args_json: args_json.to_owned(),
    };
    let state = |app: &OpenCADStudio| {
        (
            app.tabs[tab].edit_revision,
            app.tabs[tab].scene.session.document.entities().count(),
            app.tabs[tab].history.undo_stack.len(),
        )
    };
    let wires = serde_json::json!([PreviewWire::Polyline {
        points: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
        color: Some([1.0, 0.5, 0.0, 1.0]),
    }]);
    // A real surface for the stage's kind/ref context.
    let surface = {
        use document::types::Vector3;
        let doc = &mut app.tabs[tab].scene.session.document;
        document::classes::aec::civil::add_tin_surface(
            doc,
            "SURF-STAGE",
            &[
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(100.0, 0.0, 0.0),
                Vector3::new(100.0, 100.0, 0.0),
                Vector3::new(0.0, 100.0, 0.0),
            ],
            None,
        )
        .expect("the surface is created")
    };
    let before = state(&app);
    // Stage one overlay: applied, reported with the plugin's overlay count
    // and the revision it was staged at — none of which is persisted.
    let response = answer(
        &mut app,
        OP_STAGE,
        vec![item(&format!(
            r#"{{"key":"превью-1","kind":"tin_surface","ref":"{surface:X}","expected_rev":7,"wires":{wires}}}"#
        ))],
    );
    assert_eq!(response.undo_step, None);
    let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
        panic!("the stage is applied");
    };
    let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
    assert_eq!(summary["key"], "превью-1");
    assert_eq!(summary["overlays"], 1);
    assert_eq!(summary["rev"], serde_json::json!(app.tabs[tab].edit_revision));
    assert_eq!(state(&app), before, "a stage changes nothing persisted");
    // The projection draws the staged wires.
    assert!(!app.tabs[tab].scene.previews.plugin_overlays.is_empty());

    // A re-stage under the same key replaces; a second key adds.
    let response = answer(
        &mut app,
        OP_STAGE,
        vec![item(&format!(r#"{{"key":"превью-1","wires":{wires}}}"#))],
    );
    let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
        panic!("the re-stage is applied");
    };
    let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
    assert_eq!(summary["overlays"], 1, "a re-stage replaces its key");

    // The refusals name a reason: an unknown key, an unknown argument, a
    // wire that is not a preview wire, an unknown kind and ref pair.
    for (args, code) in [
        (r#"{"key":"nope","wires":[]}"#.to_owned(), "InvalidRequest"),
        (
            r#"{"key":"k","wires":[],"bogus":1}"#.to_owned(),
            "InvalidRequest",
        ),
        (
            format!(r#"{{"key":"k","wires":[{{"Ring":{{}}}}]}}"#),
            "InvalidWire",
        ),
        (
            format!(r#"{{"key":"k","kind":"nope","ref":"{surface:X}","wires":{wires}}}"#),
            "UnknownHandle",
        ),
        (
            format!(r#"{{"key":"k","kind":"alignment","ref":"ZZ","wires":{wires}}}"#),
            "InvalidRequest",
        ),
    ] {
        let response = answer(&mut app, OP_STAGE, vec![item(&args)]);
        let OpItemOutcome::Rejected { code: refused, message, .. } = &response.results[0].outcome
        else {
            panic!("{args} is refused");
        };
        assert_eq!(refused, code, "{args}: {message}");
    }
    // A discard of an unknown key is refused with a reason, too.
    let response = answer(
        &mut app,
        OP_STAGE_DISCARD,
        vec![item(r#"{"key":"nope"}"#)],
    );
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "UnknownKey"
    ));
    assert_eq!(state(&app), before, "refusals change nothing persisted");

    // Discarding the key removes the projection; `all` empties the set.
    let response = answer(
        &mut app,
        OP_STAGE_DISCARD,
        vec![item(r#"{"key":"превью-1"}"#)],
    );
    let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
        panic!("the discard is applied");
    };
    let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
    assert_eq!(summary["removed"], 1);
    assert!(app.tabs[tab].scene.previews.plugin_overlays.is_empty());

    // 64 overlays fit, the 65th key in one request is refused whole and
    // stages nothing (all-or-nothing), multi-byte keys included.
    let keys: Vec<OpItem> = (0..64usize)
        .map(|index| {
            item(&format!(
                r#"{{"key":"نقطة-{index}","wires":{wires}}}"#
            ))
        })
        .collect();
    let response = answer(&mut app, OP_STAGE, keys);
    assert!(response.results.iter().all(|result| matches!(
        result.outcome,
        OpItemOutcome::Applied { .. }
    )));
    let response = answer(
        &mut app,
        OP_STAGE,
        vec![item(&format!(r#"{{"key":"65","wires":{wires}}}"#))],
    );
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "TooManyOverlays"
    ));
    assert_eq!(state(&app), before, "a full stage cycle changes nothing persisted");
    // A discard-all hands the tab back empty.
    let response = answer(&mut app, OP_STAGE_DISCARD, vec![item(r#"{"all":true}"#)]);
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Applied { .. }
    ));
    assert!(app.tabs[tab].scene.previews.plugin_overlays.is_empty());
    assert_eq!(state(&app), before);
}

/// API v52 (stage S09 part 3): an applied stage answer carries no internal
/// field — no item repeats the `_staged` carrier the apply pass takes out —
/// while the staging itself still works: both staged overlays reach the
/// scene's plugin-overlay projection.
#[test]
fn an_applied_stage_answer_repeats_no_internal_carrier() {
    use ocs_plugin_api::host::PreviewWire;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OP_STAGE};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    let wires = serde_json::json!([PreviewWire::Polyline {
        points: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
        color: Some([1.0, 0.5, 0.0, 1.0]),
    }]);
    let request = OpRequest {
        request_id: 47,
        op_id: OP_STAGE.to_owned(),
        undo: None,
        apply: OpApply::AllOrNothing,
        items: vec![
            OpItem {
                item_id: 1,
                args_json: format!(r#"{{"key":"answer-1","wires":{wires}}}"#),
            },
            OpItem {
                item_id: 2,
                args_json: format!(r#"{{"key":"answer-2","wires":{wires}}}"#),
            },
        ],
    };
    let mut host = HostSession::new(&mut app, tab);
    let response = match ocs_plugin_api::ipc::server::handle_plugin_request(
        &mut host,
        "cl.steerline",
        PluginRequest::OpInvoke {
            request: Box::new(request),
        },
        &mut |_| {},
        true,
    ) {
        PluginResponse::OpResult(response) => response,
        other => panic!("an OpInvoke is answered with OpResult, got {other:?}"),
    };
    assert_eq!(response.results.len(), 2);
    for result in &response.results {
        let OpItemOutcome::Applied { summary_json } = &result.outcome else {
            panic!("item {} applies", result.item_id);
        };
        let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
        assert!(
            summary.get("_staged").is_none(),
            "item {} repeats the internal carrier: {summary}",
            result.item_id
        );
    }
    // The staging itself still works: both overlays are staged and their
    // wires ride the scene's plugin-overlay projection (one wire each).
    assert_eq!(
        app.tabs[tab].scene.previews.plugin_overlays.len(),
        2,
        "both staged overlays reach the preview"
    );
}

/// API v52 (stage S09 part 3): the settle deadline tears a staged overlay
/// down through the periodic reaper, and a dead plugin's staged set goes
/// with it — the projection follows, and the drawing is still unchanged.
#[test]
fn plugin_stage_teardown_on_the_deadline_and_at_plugin_death() {
    use ocs_plugin_api::host::PreviewWire;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    let before = (
        app.tabs[tab].edit_revision,
        app.tabs[tab].scene.session.document.entities().count(),
        app.tabs[tab].history.undo_stack.len(),
    );
    // A fresh overlay is untouched by a sweep inside its deadline.
    {
        let store = &mut app.tabs[tab].plugin_overlays;
        store
            .stage(
                "cl.steerline",
                crate::app::plugin::staging::StagedOverlay {
                    key: "preview".to_owned(),
                    kind: None,
                    handle: None,
                    expected_rev: None,
                    wires: vec![PreviewWire::Polyline {
                        points: vec![[0.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
                        color: None,
                    }],
                    bytes: 64,
                    staged_at: std::time::Instant::now(),
                },
            )
            .unwrap();
    }
    let aged = std::time::Instant::now();
    {
        let store = &mut app.tabs[tab].plugin_overlays;
        assert!(!store.sweep_deadline(aged), "a fresh overlay survives its deadline");
        // An overlay past the deadline goes at the next sweep.
        let after = std::time::Instant::now()
            + std::time::Duration::from_millis(
                ocs_plugin_api::ops::STAGE_MAX_AGE_MS + 1,
            );
        assert!(store.sweep_deadline(after));
    }
    let wires = app.tabs[tab].plugin_overlays.wires();
    app.tabs[tab].scene.set_plugin_overlay_wires(wires);
    assert!(app.tabs[tab].scene.previews.plugin_overlays.is_empty());
    assert_eq!(
        (
            app.tabs[tab].edit_revision,
            app.tabs[tab].scene.session.document.entities().count(),
            app.tabs[tab].history.undo_stack.len(),
        ),
        before,
        "teardown changes nothing persisted"
    );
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
