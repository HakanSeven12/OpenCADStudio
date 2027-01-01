use super::*;
use crate::entities::transform::EntityTransform;
use document::objects::{Dictionary, Field, ObjectType};
use glam::DVec3;

/// `owner`'s extension dictionary: ACAD_FIELD { TEXT -> field(child) }.
/// Returns (root, text field, child field).
fn add_field_tree(doc: &mut document::Document, owner: Handle) -> (Handle, Handle, Handle) {
    let root_h = doc.allocate_handle();
    let fields_h = doc.allocate_handle();
    let text_h = doc.allocate_handle();
    let child_h = doc.allocate_handle();
    let mut root = Dictionary::new();
    root.handle = root_h;
    root.owner = owner;
    root.add_entry("ACAD_FIELD", fields_h);
    let mut fields = Dictionary::new();
    fields.handle = fields_h;
    fields.owner = root_h;
    fields.add_entry("TEXT", text_h);
    let text = Field {
        handle: text_h,
        owner: fields_h,
        evaluator_id: "_text".to_string(),
        child_fields: vec![child_h],
        ..Default::default()
    };
    let child = Field {
        handle: child_h,
        owner: text_h,
        evaluator_id: "AcVar".to_string(),
        code: r"\AcVar CustomDP.Client".to_string(),
        ..Default::default()
    };
    doc.objects.insert(root_h, ObjectType::Dictionary(root));
    doc.objects.insert(fields_h, ObjectType::Dictionary(fields));
    doc.objects.insert(text_h, ObjectType::Field(Box::new(text)));
    doc.objects.insert(child_h, ObjectType::Field(Box::new(child)));
    (root_h, text_h, child_h)
}

fn entry(doc: &document::Document, dict: Handle, key: &str) -> Handle {
    match doc.objects.get(&dict) {
        Some(ObjectType::Dictionary(d)) => d
            .entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, h)| *h)
            .expect("dictionary entry"),
        other => panic!("expected a dictionary, got {other:?}"),
    }
}

fn field(doc: &document::Document, h: Handle) -> &Field {
    match doc.objects.get(&h) {
        Some(ObjectType::Field(f)) => f,
        other => panic!("expected a field, got {other:?}"),
    }
}

/// The copy's ACAD_FIELD tree is its own: fresh handles stored on the
/// objects themselves, owners and child links inside the new tree.
fn assert_own_field_tree(
    doc: &document::Document,
    copy_root: Handle,
    src_text: Handle,
    src_child: Handle,
) {
    let fields = entry(doc, copy_root, "ACAD_FIELD");
    let text_h = entry(doc, fields, "TEXT");
    assert_ne!(text_h, src_text);
    let text = field(doc, text_h);
    assert_eq!(text.handle, text_h, "field object keeps its source handle");
    assert_eq!(text.owner, fields);
    assert_eq!(text.child_fields.len(), 1);
    let child_h = text.child_fields[0];
    assert_ne!(child_h, src_child, "copy shares the source's child field");
    let child = field(doc, child_h);
    assert_eq!(child.handle, child_h);
    assert_eq!(child.owner, text_h);
    assert_eq!(child.code, r"\AcVar CustomDP.Client");
}

#[test]
fn copied_text_gets_its_own_field_tree() {
    let mut scene = Scene::new();
    let src = scene
        .session.document
        .add_entity(EntityType::MText(
            Box::new(document::entities::MText::new()),
        ))
        .unwrap();
    let (root, text, child) = add_field_tree(&mut scene.session.document, src);
    scene
        .session.document
        .get_entity_mut(src)
        .unwrap()
        .common_mut()
        .xdictionary_handle = Some(root);
    let copies = scene.copy_entities(
        &[src],
        &EntityTransform::Translate(DVec3::new(100.0, 0.0, 0.0)),
    );
    let copy_root = scene
        .session.document
        .get_entity(copies[0])
        .unwrap()
        .common()
        .xdictionary_handle
        .expect("copy has an extension dictionary");
    assert_ne!(copy_root, root);
    assert_own_field_tree(&scene.session.document, copy_root, text, child);
    assert_eq!(field(&scene.session.document, text).child_fields, vec![child]);
}

#[test]
fn copied_insert_attribute_gets_its_own_field_tree() {
    let mut scene = Scene::new();
    let mut insert =
        document::entities::Insert::new("TITLE".to_string(), document::types::Vector3::ZERO);
    insert
        .attributes
        .push(document::entities::AttributeEntity::new(
            "CLIENT".to_string(),
            "ACME".to_string(),
        ));
    let src = scene
        .session.document
        .add_entity(EntityType::Insert(Box::new(insert)))
        .unwrap();
    let src_attribute = match scene.session.document.get_entity(src) {
        Some(EntityType::Insert(ins)) => ins.attributes[0].common.handle,
        _ => unreachable!(),
    };
    let (root, text, child) = add_field_tree(&mut scene.session.document, src_attribute);
    if let Some(EntityType::Insert(ins)) = scene.session.document.get_entity_mut(src) {
        ins.attributes[0].common.xdictionary_handle = Some(root);
    }
    let copies = scene.copy_entities(
        &[src],
        &EntityTransform::Translate(DVec3::new(100.0, 0.0, 0.0)),
    );
    let (copy_attribute, copy_root) = match scene.session.document.get_entity(copies[0]) {
        Some(EntityType::Insert(ins)) => (
            ins.attributes[0].common.handle,
            ins.attributes[0].common.xdictionary_handle,
        ),
        other => panic!("expected the copied insert, got {other:?}"),
    };
    let copy_root = copy_root.expect("copied attribute has an extension dictionary");
    assert_ne!(
        copy_root, root,
        "copied attribute shares the source's dictionary"
    );
    match scene.session.document.objects.get(&copy_root) {
        Some(ObjectType::Dictionary(d)) => assert_eq!(d.owner, copy_attribute),
        other => panic!("expected a dictionary, got {other:?}"),
    }
    match scene.session.document.objects.get(&root) {
        Some(ObjectType::Dictionary(d)) => assert_eq!(d.owner, src_attribute),
        other => panic!("expected a dictionary, got {other:?}"),
    }
    assert_own_field_tree(&scene.session.document, copy_root, text, child);
}
