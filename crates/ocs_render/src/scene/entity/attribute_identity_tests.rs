use super::*;
use document::entities::{AttributeDefinition, AttributeEntity, Insert, MText};

fn attributed_scene() -> (Scene, Handle) {
    let mut scene = Scene::new();
    let mut definition =
        AttributeDefinition::new("WIDTH".to_string(), "Width:".to_string(), "100".to_string());
    definition.insertion_point = document::types::Vector3::new(2.0, 3.0, 0.0);
    definition.height = 1.0;
    scene.define_block_raw(
        "ATTRIB_ID",
        document::types::Vector3::ZERO,
        vec![EntityType::AttributeDefinition(Box::new(definition))],
    );
    let source = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
        "ATTRIB_ID".to_string(),
        document::types::Vector3::ZERO,
    ))));
    (scene, source)
}

fn copied(scene: &mut Scene, source: Handle) -> Handle {
    scene.begin_undo_recording();
    let copies = scene.copy_entities(
        &[source],
        &crate::entities::transform::EntityTransform::Translate(glam::DVec3::new(
            20.0, 0.0, 0.0,
        )),
    );
    assert_eq!(copies.len(), 1);
    copies[0]
}

fn attributes(scene: &Scene, handle: Handle) -> Vec<AttributeEntity> {
    let Some(EntityType::Insert(insert)) = scene.session.document.get_entity(handle) else {
        panic!("expected the reference {handle:?}");
    };
    insert.attributes.clone()
}

/// The reference is the owner of its attribute children, so a copy that
/// still names its source as owner writes two children under one owner.
#[test]
fn a_copied_reference_owns_its_attribute_children() {
    let (mut scene, source) = attributed_scene();
    let copy = copied(&mut scene, source);
    let children = attributes(&scene, copy);
    assert_eq!(children.len(), 1);
    assert_ne!(
        children[0].common.handle,
        attributes(&scene, source)[0].common.handle
    );
    assert_eq!(
        children[0].common.owner_handle, copy,
        "the copy owns the attribute it was cloned with"
    );
}

/// A multiline attribute carries its text object inside the reference. The
/// clone deep-copies it, so the text has to come out with a handle of its
/// own and the attribute as its owner — two objects cannot share one handle.
#[test]
fn a_copied_reference_rehandles_its_embedded_text() {
    let (mut scene, source) = attributed_scene();
    let mut text = MText::new();
    text.value = "100".to_string();
    text.common.handle = scene.session.document.allocate_handle();
    let Some(EntityType::Insert(insert)) = scene.session.document.get_entity_mut(source) else {
        panic!("expected the source reference");
    };
    insert.attributes[0].embedded_mtext = Some(Box::new(text));
    let copy = copied(&mut scene, source);
    let source_text = attributes(&scene, source)[0]
        .embedded_mtext
        .as_ref()
        .expect("source text")
        .common
        .handle;
    let child = &attributes(&scene, copy)[0];
    let copy_text = child
        .embedded_mtext
        .as_ref()
        .expect("the copy keeps its text");
    assert_ne!(
        copy_text.common.handle, source_text,
        "the copy's text is a separate object"
    );
    assert_eq!(
        copy_text.common.owner_handle, child.common.handle,
        "and its attribute owns it"
    );
}
