//! PROPERTYSET: a set defined, attached, edited, copied, pasted, extracted
//! and taken back.

use crate::app::{extraction_catalog, Message, OpenCADStudio};
use crate::entities::property_sets::{self as sets, PropertyValue};
use crate::scene::model::object::PropValue;
use crate::ui::properties::PropMsg;
use document::{EntityType, Handle};

fn run(app: &mut OpenCADStudio, line: &str) {
    let _ = app.dispatch_command(line);
}

fn line(app: &mut OpenCADStudio, x: f64) -> Handle {
    let line = document::entities::Line::from_points(
        document::types::Vector3::new(x, 0.0, 0.0),
        document::types::Vector3::new(x, 5.0, 0.0),
    );
    let i = app.active_tab;
    app.tabs[i].scene.add_entity(EntityType::Line(line))
}

fn select(app: &mut OpenCADStudio, handles: &[Handle]) {
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    for &handle in handles {
        app.tabs[i].scene.select_entity(handle, false);
    }
    app.refresh_properties();
}

fn values(app: &OpenCADStudio, object: Handle) -> Vec<String> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    sets::property_sets(doc, object).iter().flat_map(|set| &set.values).map(|(_, value)| sets::shown(value)).collect()
}

/// The palette's row `label`: its key and value.
fn row(app: &OpenCADStudio, label: &str) -> Option<(String, String, bool)> {
    let panel = &app.tabs[app.active_tab].properties;
    panel.sections.iter().flat_map(|section| &section.props).filter(|row| row.label == label).find_map(|row| match &row.value {
        PropValue::PluginEdit { key, value, mixed, .. } => Some((key.clone(), value.clone(), *mixed)),
        _ => None,
    })
}

const DEFINE: &str = r#"PROPERTYSET ["DEFINE","Parts","Material","TEXT","--","Weight","REAL","0","Bought","YESNO","No","No","AUTO","1"]"#;

#[test]
fn a_property_set_is_attached_edited_and_undone() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let (a, b) = (line(&mut app, 0.0), line(&mut app, 10.0));
    run(&mut app, DEFINE);
    select(&mut app, &[a, b]);
    run(&mut app, r#"PROPERTYSET ["ATTACH","parts"]"#);
    assert_eq!(values(&app, a), ["--", "0", "No", "1"]);
    assert_eq!(values(&app, b), ["--", "0", "No", "2"], "the numbers go on");
    assert_eq!(row(&app, "No").map(|row| row.2), Some(true), "the numbers differ");

    // One edit in the palette changes both.
    let (key, shown, mixed) = row(&app, "Weight").expect("the palette shows the set");
    assert_eq!((shown.as_str(), mixed), ("0", false));
    let _ = app.update(Message::Prop(PropMsg::PluginEditInput { key: key.clone(), value: "2,5".into() }));
    let _ = app.update(Message::Prop(PropMsg::PluginEditCommit(key)));
    assert_eq!(values(&app, b)[1], "2.5");
    app.undo_active_tab();
    assert_eq!(values(&app, b)[1], "0");

    select(&mut app, &[a]);
    run(&mut app, r#"PROPERTYSET ["SET","Parts","Material","Steel"]"#);
    assert_eq!((values(&app, a)[0].as_str(), values(&app, b)[0].as_str()), ("Steel", "--"));

    // The answers on one line, as a script types them.
    let line = app.run_command_line("PROPERTYSET SET Parts Material \"Stainless steel\"");
    app.drive_headless_task(line).unwrap();
    assert_eq!(values(&app, a)[0], "Stainless steel");

    // A property added later reaches the sets there are.
    run(&mut app, r#"PROPERTYSET ["DEFINE","Parts","Code","INTEGER","7"]"#);
    assert_eq!(values(&app, b).last().map(String::as_str), Some("7"));
    run(&mut app, r#"PROPERTYSET ["REMOVE","Parts","Bought"]"#);
    assert_eq!(values(&app, a).len(), 4);
    run(&mut app, r#"PROPERTYSET ["DETACH","Parts"]"#);
    assert!(values(&app, a).is_empty() && !values(&app, b).is_empty());
}

#[test]
fn a_copy_and_a_paste_have_a_set_of_their_own() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let a = line(&mut app, 0.0);
    run(&mut app, DEFINE);
    select(&mut app, &[a]);
    run(&mut app, r#"PROPERTYSET ["ATTACH","Parts"]"#);
    run(&mut app, r#"PROPERTYSET ["SET","Parts","Material","Steel"]"#);

    let i = app.active_tab;
    let shift = crate::entities::transform::EntityTransform::Translate(glam::DVec3::new(20.0, 0.0, 0.0));
    let copy = app.tabs[i].scene.copy_entities(&[a], &shift)[0];
    let doc = &app.tabs[i].scene.session.document;
    let own = &sets::property_sets(doc, copy)[0];
    assert_eq!(own.object, copy);
    assert_ne!(own.handle, sets::property_sets(doc, a)[0].handle);
    let held = own.handle;
    let steel = PropertyValue::Text("Copper".into());
    sets::set_property_values(&mut app.tabs[i].scene.session.document, &[held], 0, &steel).unwrap();
    assert_eq!((values(&app, a)[0].as_str(), values(&app, copy)[0].as_str()), ("Steel", "Copper"));

    // The extraction lists the set's properties.
    let doc = &app.tabs[i].scene.session.document;
    let entity = doc.get_entity(copy).unwrap();
    let facts = extraction_catalog::DrawingFacts::of(doc, None);
    assert!(extraction_catalog::properties(entity, doc).iter().any(|p| p.key == "PropertySet.Parts.Material"));
    assert_eq!(extraction_catalog::value(entity, "PropertySet.Parts.Material", &facts, doc), "Copper");

    // Into a drawing that does not know the set, and through a saved file.
    let (entities, deps) = ocs_session::clipboard::kernel::copy_to_clipboard_kernel(doc, &[copy]);
    let mut other = document::Document::new();
    let space = ocs_session::clipboard::kernel::PasteSpace::Model;
    let (pasted, _) = ocs_session::clipboard::kernel::paste_entities_kernel(&mut other, &entities, &deps, None, space);
    let bytes = document::acadrust::DwgWriter::write_to_vec(&other).unwrap();
    let back = document::acadrust::DwgReader::from_stream(std::io::Cursor::new(bytes)).read().unwrap();
    let set = &document::classes::aec::property_set::property_sets(&back, pasted[0])[0];
    assert_eq!(set.object, pasted[0]);
    assert_eq!(set.values[0].1, PropertyValue::Text("Copper".into()));
}

/// The texts of the tags in the drawing, as they are drawn.
fn tags(app: &OpenCADStudio) -> Vec<String> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let drawn = |entity: &EntityType| {
        let uses = crate::scene::render_graph::entity_render_block_uses(doc, entity, 1.0);
        uses.into_iter().flat_map(|used| used.insert.attributes).map(|text| text.value).collect::<Vec<_>>()
    };
    doc.entities().filter(|entity| matches!(entity, EntityType::Extended(_))).flat_map(drawn).collect()
}

#[test]
fn a_tag_shows_the_value_and_follows_it() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let (a, b) = (line(&mut app, 0.0), line(&mut app, 10.0));
    run(&mut app, DEFINE);
    select(&mut app, &[a, b]);
    run(&mut app, r#"PROPERTYSET ["ATTACH","Parts"]"#);
    run(&mut app, r#"PROPERTYSET ["TAG","parts","material"]"#);
    assert_eq!(tags(&app), ["--", "--"]);
    // One tag of a property is enough.
    run(&mut app, r#"PROPERTYSET ["TAG","Parts","Material"]"#);
    assert_eq!(tags(&app).len(), 2);

    // A change of a tag draws the texts on the screen again.
    let scene = &app.tabs[app.active_tab].scene;
    let doc = &scene.session.document;
    let tag = crate::entities::arch::tags_held_by(doc, &[b])[0];
    assert!(scene.entity_affects_text_cache(doc.get_entity(tag).unwrap()));

    select(&mut app, &[b]);
    run(&mut app, r#"PROPERTYSET ["SET","Parts","Material","Steel"]"#);
    assert_eq!(tags(&app), ["--", "Steel"]);
    app.undo_active_tab();
    assert_eq!((tags(&app), values(&app, b)[0].as_str()), (vec!["--".to_string(); 2], "--"));
    app.redo_active_tab();
    assert_eq!(tags(&app), ["--", "Steel"]);
    run(&mut app, r#"PROPERTYSET ["DETACH","Parts"]"#);
    assert_eq!(tags(&app), ["--", "?"]);
    // What a tag shows of a set its object does not have is not ours to change.
    let doc = &mut app.tabs[app.active_tab].scene.session.document;
    let texts = vec![sets::TagAttribute { tag: "PARTS:MATERIAL".into(), text: "Of the style".into() }];
    sets::set_property_tag_texts(doc, &[(tag, texts)]).unwrap();
    run(&mut app, r#"PROPERTYSET ["REMOVE","Parts","Material"]"#);
    assert_eq!(tags(&app), ["?", "Of the style"]);
    app.undo_active_tab();
    app.undo_active_tab();
    assert_eq!(tags(&app), ["--", "Steel"]);

    // The tag goes where its object goes, and when it goes.
    let i = app.active_tab;
    let extents = |app: &OpenCADStudio| {
        let doc = &app.tabs[i].scene.session.document;
        let tag = crate::entities::arch::tags_held_by(doc, &[b])[0];
        crate::entities::bounds::entity_bounds_in(doc, doc.get_entity(tag).unwrap())
    };
    let before = extents(&app);
    let up = crate::entities::transform::EntityTransform::Translate(glam::DVec3::new(0.0, 30.0, 0.0));
    app.tabs[i].scene.transform_entities(&[b], &up);
    assert!((extents(&app).0[1] - before.0[1] - 30.0).abs() < 1e-9);
    let copy = app.tabs[i].scene.copy_entities(&[b], &up)[0];
    assert_eq!(tags(&app), ["--", "Steel", "Steel"]);
    app.tabs[i].scene.erase_entities(&[copy, b]);
    assert_eq!(tags(&app), ["--"]);
}
