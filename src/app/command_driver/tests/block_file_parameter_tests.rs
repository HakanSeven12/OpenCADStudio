//! The file written of a dynamic block holds its parameters and actions, and a
//! block made from that file works like the one it came from (#6508).

use super::*;
use crate::scene::block_authoring as authoring;
use crate::scene::{block_actions as actions, block_orientation_parameter as orientation};
use document::entities::{EntityType, Insert, Line};
use document::objects::{DynamicBlockData, ObjectType};
use document::types::Vector3;
use document::{Document, Handle};

/// A drawing with DOOR: two lines, a flip parameter and its action, and a base
/// point away from the origin.
fn door() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let line = |x: f64, y: f64| {
        EntityType::Line(Line::from_points(Vector3::new(5.0, 5.0, 0.0), Vector3::new(x, y, 0.0)))
    };
    let scene = &mut app.tabs[i].scene;
    scene.define_block_raw("DOOR", Vector3::new(5.0, 5.0, 0.0), vec![line(5.0, 15.0), line(15.0, 5.0)]);
    let document = &mut scene.session.document;
    let definition = record(document, "DOOR");
    let members = authoring::members(document, definition);
    let flip = orientation::create(
        document,
        definition,
        orientation::Kind::Flip,
        Vector3::new(5.0, 5.0, 0.0),
        Vector3::new(5.0, 20.0, 0.0),
        Vector3::new(6.0, 6.0, 0.0),
    )
    .unwrap();
    actions::create(document, definition, actions::Kind::Flip, flip, &members, glam::DVec3::ZERO)
        .unwrap();
    app
}

fn record(document: &Document, name: &str) -> Handle {
    document.block_records.get(name).unwrap_or_else(|| panic!("{name}")).handle
}

/// The objects the actions of `definition` work on.
fn action_targets(document: &Document, definition: Handle) -> Vec<Handle> {
    actions::actions(document, definition)
        .into_iter()
        .flat_map(|(_, action, _, _)| action.dependencies.clone())
        .filter(|target| document.get_entity(*target).is_some())
        .collect()
}

fn round_trip(document: &Document, ext: &str) -> Document {
    let bytes = crate::io::save_to_bytes(document, ext, document.version).expect("saved");
    crate::io::load_bytes(&format!("door.{ext}"), bytes).expect("read back")
}

#[test]
fn a_written_dynamic_block_keeps_its_parameters_in_the_file_and_back() {
    let app = door();
    let source = &app.tabs[app.active_tab].scene.session.document;
    let written = crate::modules::insert::wblock::extract_block_to_doc(source, "DOOR", 4).unwrap();
    for ext in ["dwg", "dxf"] {
        let file = round_trip(&written, ext);
        let model = record(&file, "*Model_Space");
        assert!(file.is_dynamic_block(model), "{ext}");
        let members = authoring::members(&file, model);
        assert_eq!(action_targets(&file, model), members, "{ext}");
        let data = file.object_xdata(model).unwrap();
        assert!(data.get_record(authoring::TRUE_NAME).is_none(), "{ext}");
        let base = file.header.model_space_insertion_base;
        assert_eq!(base, Vector3::new(5.0, 5.0, 0.0), "{ext}");

        let mut other = OpenCADStudio::new_for_test();
        other.automation_op(r#"{"op":"new"}"#);
        let i = other.active_tab;
        let name = other.import_document_block(file, "OAK".into(), false).unwrap();
        let scene = &mut other.tabs[i].scene;
        let insert = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            name.clone(),
            Vector3::ZERO,
        ))));
        let document = &scene.session.document;
        let definition = record(document, &name);
        assert!(document.is_dynamic_block(definition), "{ext}");
        assert_eq!(action_targets(document, definition), authoring::members(document, definition));
        assert_eq!(document.dynamic_definition_for_insert(insert), Some(definition), "{ext}");
        let named = document.object_xdata(definition).unwrap().get_record(authoring::TRUE_NAME);
        assert!(format!("{:?}", named.unwrap().values).contains("OAK"), "{ext}");
    }
}

/// A template base keeps what its model space holds, and the parameters of an
/// export moved to the origin move with its geometry.
#[test]
fn a_template_keeps_its_own_data_beside_the_parameters() {
    let app = door();
    let source = &app.tabs[app.active_tab].scene.session.document;
    let mut base = Document::new();
    let model = base.header.model_space_block_handle;
    let root = base.ensure_extension_dictionary(model);
    let note = base.allocate_handle();
    let mut own = document::objects::XRecord::new();
    own.handle = note;
    own.owner = root;
    base.objects.insert(note, ObjectType::XRecord(own));
    if let Some(ObjectType::Dictionary(d)) = base.objects.get_mut(&root) {
        d.add_entry("NOTE", note);
    }
    crate::modules::insert::wblock::extract_block_into(source, "DOOR", &mut base, 4).unwrap();
    for file in [&base, &round_trip(&base, "dwg")] {
        let model = record(file, "*Model_Space");
        assert!(file.is_dynamic_block(model));
        let root = file.extension_dictionary_handle(model).unwrap();
        let Some(ObjectType::Dictionary(d)) = file.objects.get(&root) else {
            panic!("no dictionary");
        };
        assert!(d.get("NOTE").is_some());
        assert_eq!(action_targets(file, model), authoring::members(file, model));
    }
    let axis = |file: &Document| {
        file.objects.values().find_map(|object| match object {
            ObjectType::DynamicBlock(object) => match &object.data {
                DynamicBlockData::FlipParameter(flip) => Some(flip.parameter.definition_base_point),
                _ => None,
            },
            _ => None,
        })
    };
    assert_eq!(axis(&base), Some(Vector3::new(5.0, 5.0, 0.0)));
    crate::modules::insert::wblock::normalize_to_origin(&mut base);
    assert_eq!(axis(&base), Some(Vector3::ZERO));
    assert_eq!(base.header.model_space_insertion_base, Vector3::ZERO);
}

/// The parameters of a BricsCAD block go into the file too, from the block
/// itself and from a block inside the one written.
#[test]
fn a_written_block_keeps_its_bricscad_visibility_states() {
    let path = format!(
        "{}/tests/fixtures/bricscad/authoring-select.dwg",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let file = crate::io::load_file(std::path::Path::new(&path)).unwrap();
    let states = |document: &Document, block: &str| {
        crate::scene::bricscad_parameters::parameter_states(document, record(document, block))
    };
    let expected = states(&file, "*Model_Space");
    assert!(!expected.is_empty());
    app.import_document_block(file, "CABINET".into(), false).unwrap();
    let scene = &mut app.tabs[i].scene;
    let inner = EntityType::Insert(Box::new(Insert::new("CABINET".to_string(), Vector3::ZERO)));
    scene.define_block_raw("KITCHEN", Vector3::ZERO, vec![inner]);
    let source = &scene.session.document;
    for (block, holder) in [("CABINET", "*Model_Space"), ("KITCHEN", "CABINET")] {
        let written = crate::modules::insert::wblock::extract_block_to_doc(source, block, 4).unwrap();
        assert_eq!(states(&round_trip(&written, "dwg"), holder), expected, "{block}");
    }
}
