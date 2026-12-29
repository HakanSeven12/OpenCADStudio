//! A field on an attribute definition goes along when its block goes to
//! another drawing, so the references placed there show live values.

use super::super::*;
use document::entities::AttributeDefinition;
use document::types::Vector3;
use document::{Document, EntityType};

const CODE: &str = r"\AcVar CustomDP.Client";

fn drawing() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app
}

fn definition(tag: &str) -> EntityType {
    let mut definition = AttributeDefinition::new(tag.into(), tag.into(), "none".into());
    definition.height = 2.5;
    EntityType::AttributeDefinition(Box::new(definition))
}

fn insert(block: &str) -> EntityType {
    EntityType::Insert(Box::new(document::entities::Insert::new(block, Vector3::ZERO)))
}

/// The attribute definition of `block`; `None` names model space.
fn attdef(document: &Document, block: &str) -> Handle {
    document
        .entities_in_block(block)
        .find_map(|entity| match entity {
            EntityType::AttributeDefinition(d) => Some(d.common.handle),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{block} has an attribute definition"))
}

/// The code of the field `host` shows, which must be its own: it can be
/// taken off again.
fn code_of(document: &Document, host: Handle) -> Option<String> {
    let read = |document: &Document| crate::entities::field::whole_text_field(document, host);
    let (code, _) = read(document)?;
    let mut document = document.clone();
    crate::entities::field::set_text_field(&mut document, host, None, "");
    assert!(read(&document).is_none(), "the field can be removed");
    Some(code)
}

/// FRAME, with CLIENT reading a drawing property, and SHEET, which holds a
/// reference of FRAME.
fn source() -> OpenCADStudio {
    let mut app = drawing();
    let scene = &mut app.tabs[0].scene;
    scene.define_block_raw("FRAME", Vector3::ZERO, vec![definition("CLIENT")]);
    scene.define_block_raw("SHEET", Vector3::ZERO, vec![insert("FRAME")]);
    let document = &mut scene.session.document;
    let client = attdef(document, "FRAME");
    crate::entities::field::set_text_field(
        document,
        client,
        Some((CODE.into(), Vec::new())),
        "Acme",
    );
    app
}

fn round_trip(document: &Document, ext: &str) -> Document {
    let bytes = crate::io::save_to_bytes(document, ext, document.version).expect("saved");
    crate::io::load_bytes(&format!("copy.{ext}"), bytes).expect("read back")
}

/// The file `-WBLOCK` writes of FRAME.
fn library_file(app: &OpenCADStudio) -> Document {
    let document = &app.tabs[0].scene.session.document;
    crate::modules::insert::wblock::extract_block_to_doc(document, "FRAME", 4).expect("extracted")
}

#[test]
fn a_written_block_keeps_its_field_in_the_file() {
    let written = library_file(&source());
    for ext in ["dwg", "dxf"] {
        let file = round_trip(&written, ext);
        let client = attdef(&file, "*Model_Space");
        assert_eq!(code_of(&file, client).as_deref(), Some(CODE), "{ext}");
    }
}

#[test]
fn a_block_from_a_file_keeps_its_field() {
    let file = round_trip(&library_file(&source()), "dwg");
    let mut app = drawing();
    let name = app
        .import_document_block(file, "FRAME".into(), false)
        .expect("defined");

    let document = &app.tabs[0].scene.session.document;
    let client = attdef(document, &name);
    assert_eq!(code_of(document, client).as_deref(), Some(CODE));
}

#[test]
fn a_pasted_block_keeps_the_field_of_its_definition() {
    for block in ["FRAME", "SHEET"] {
        let mut app = source();
        let placed = app.tabs[0].scene.add_entity(insert(block));
        app.copy_entities_to_clipboard(0, &[placed], glam::DVec3::ZERO);
        app.tabs
            .push(crate::app::tab_document::DocumentTab::new_drawing(99));
        app.active_tab = app.tabs.len() - 1;
        app.handle_paste_clipboard(glam::DVec3::ZERO);

        let document = &app.tabs[app.active_tab].scene.session.document;
        let client = attdef(document, "FRAME");
        assert_eq!(code_of(document, client).as_deref(), Some(CODE), "{block}");
        let saved = round_trip(document, "dwg");
        let client = attdef(&saved, "FRAME");
        assert_eq!(
            code_of(&saved, client).as_deref(),
            Some(CODE),
            "{block}, saved"
        );
    }
}

#[test]
fn a_block_from_the_palette_keeps_its_field() {
    let library = source().tabs[0].scene.session.document.clone();
    let mut app = drawing();
    for redefine in [false, true] {
        app.import_block_definition(&library, "FRAME", redefine)
            .expect("imported");

        let document = &app.tabs[0].scene.session.document;
        let client = attdef(document, "FRAME");
        assert_eq!(
            code_of(document, client).as_deref(),
            Some(CODE),
            "redefine: {redefine}"
        );
    }
}

#[test]
fn a_reference_inside_a_pasted_block_keeps_the_field_of_its_attribute() {
    let mut app = source();
    let scene = &mut app.tabs[0].scene;
    let EntityType::Insert(mut frame) = insert("FRAME") else {
        unreachable!()
    };
    frame
        .attributes
        .push(document::entities::AttributeEntity::new(
            "CLIENT".into(),
            "none".into(),
        ));
    scene.define_block_raw("COVER", Vector3::ZERO, vec![EntityType::Insert(frame)]);
    let inner = |document: &Document| {
        document
            .entities_in_block("COVER")
            .find_map(|entity| match entity {
                EntityType::Insert(insert) => Some(insert.clone()),
                _ => None,
            })
            .expect("the reference inside COVER")
    };
    let nested = inner(&scene.session.document).common.handle;
    crate::entities::field::attach_attribute_fields(&mut scene.session.document, nested);
    let placed = scene.add_entity(insert("COVER"));

    app.copy_entities_to_clipboard(0, &[placed], glam::DVec3::ZERO);
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    app.active_tab = app.tabs.len() - 1;
    app.handle_paste_clipboard(glam::DVec3::ZERO);

    let document = &app.tabs[app.active_tab].scene.session.document;
    let client = inner(document).attributes[0].common.handle;
    assert_eq!(code_of(document, client).as_deref(), Some(CODE));
}

#[test]
fn a_pasted_text_keeps_its_field_in_a_dwg() {
    let mut app = drawing();
    let scene = &mut app.tabs[0].scene;
    let text = scene.add_entity(EntityType::Text(Box::new(document::entities::Text::new())));
    let field = Some((CODE.to_string(), Vec::new()));
    crate::entities::field::set_text_field(&mut scene.session.document, text, field, "Acme");
    app.copy_entities_to_clipboard(0, &[text], glam::DVec3::ZERO);
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    app.active_tab = app.tabs.len() - 1;
    app.handle_paste_clipboard(glam::DVec3::ZERO);

    let saved = round_trip(&app.tabs[app.active_tab].scene.session.document, "dwg");
    let text = saved
        .entities()
        .find_map(|entity| match entity {
            EntityType::Text(text) => Some(text.common.handle),
            _ => None,
        })
        .expect("the text");
    assert_eq!(code_of(&saved, text).as_deref(), Some(CODE));
}

#[test]
fn a_field_that_reads_another_member_reads_its_copy() {
    let mut app = drawing();
    let scene = &mut app.tabs[0].scene;
    let circle = document::entities::Circle::new();
    let members = vec![EntityType::Circle(circle), definition("SIZE")];
    scene.define_block_raw("PART", Vector3::ZERO, members);
    let circle_of = |document: &Document| {
        document
            .entities_in_block("PART")
            .find(|entity| matches!(entity, EntityType::Circle(_)))
            .map(|entity| entity.common().handle)
            .expect("the circle")
    };
    let document = &mut scene.session.document;
    let (read, size) = (circle_of(document), attdef(document, "PART"));
    let code = r"\AcObjProp Object(%<\_ObjIdx 0>%).Radius".to_string();
    crate::entities::field::set_text_field(document, size, Some((code, vec![read])), "1");
    let placed = scene.add_entity(insert("PART"));

    app.copy_entities_to_clipboard(0, &[placed], glam::DVec3::ZERO);
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    app.active_tab = app.tabs.len() - 1;
    while app.tabs[1].scene.session.document.next_handle() <= read.value() + 50 {
        app.tabs[1].scene.session.document.allocate_handle();
    }
    app.handle_paste_clipboard(glam::DVec3::ZERO);

    let document = &app.tabs[app.active_tab].scene.session.document;
    let size = attdef(document, "PART");
    let (_, objects) = crate::entities::field::whole_text_field(document, size).expect("a field");
    assert_eq!(objects, vec![circle_of(document)]);
}

#[test]
fn a_block_from_a_tool_palette_keeps_its_field() {
    let tool = source().capture_block_tool(0, "FRAME").expect("captured");
    let mut app = drawing();
    for redefine in [false, true] {
        assert!(app.ensure_tool_block_in_drawing(0, &tool, redefine));

        let document = &app.tabs[0].scene.session.document;
        let client = attdef(document, "FRAME");
        assert_eq!(
            code_of(document, client).as_deref(),
            Some(CODE),
            "redefine: {redefine}"
        );
    }
}

/// Other data in the extension dictionary of a member stays behind: an entry
/// for it here would name an object of the source drawing.
#[test]
fn only_the_field_of_a_member_goes_along() {
    use document::objects::{ObjectType, XRecord};
    let mut app = source();
    let document = &mut app.tabs[0].scene.session.document;
    let client = attdef(document, "FRAME");
    let root = document
        .get_entity(client)
        .unwrap()
        .common()
        .xdictionary_handle
        .unwrap();
    let mut other = XRecord::new();
    other.handle = document.allocate_handle();
    other.owner = root;
    if let Some(ObjectType::Dictionary(dictionary)) = document.objects.get_mut(&root) {
        dictionary.add_entry("OTHER", other.handle);
    }
    document
        .objects
        .insert(other.handle, ObjectType::XRecord(other));
    let library = document.clone();

    let mut app = drawing();
    app.import_block_definition(&library, "FRAME", false)
        .expect("imported");

    let document = &app.tabs[0].scene.session.document;
    let client = attdef(document, "FRAME");
    let root = document
        .get_entity(client)
        .unwrap()
        .common()
        .xdictionary_handle
        .unwrap();
    let Some(ObjectType::Dictionary(dictionary)) = document.objects.get(&root) else {
        panic!("the definition has a dictionary");
    };
    let names: Vec<&str> = dictionary
        .entries
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(names, ["ACAD_FIELD"]);
}
