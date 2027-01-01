use super::*;
use document::entities::{AttributeDefinition, AttributeEntity, Insert};

fn definition(tag: &str, value: &str, at: document::types::Vector3) -> AttributeDefinition {
    let mut definition =
        AttributeDefinition::new(tag.to_string(), format!("{tag}:"), value.to_string());
    definition.insertion_point = at;
    definition.height = 1.0;
    definition
}

fn insert(scene: &Scene, handle: Handle) -> Insert {
    let Some(EntityType::Insert(insert)) = scene.session.document.get_entity(handle) else {
        panic!("expected the inserted reference {handle:?}");
    };
    insert.as_ref().clone()
}

/// A reference placed without attributes of its own still has to show the
/// ones its definition declares: an array copy and a scripted add both
/// commit the bare reference, and the attributes belong to it.
#[test]
fn a_reference_placed_without_attributes_takes_them_from_its_definition() {
    let mut scene = Scene::new();
    scene.define_block_raw(
        "ATTRIB_PLAIN",
        document::types::Vector3::ZERO,
        vec![EntityType::AttributeDefinition(Box::new(definition(
            "WIDTH",
            "100",
            document::types::Vector3::new(2.0, 3.0, 0.0),
        )))],
    );

    let handle = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
        "ATTRIB_PLAIN".to_string(),
        document::types::Vector3::new(10.0, 0.0, 0.0),
    ))));
    let insert = insert(&scene, handle);
    assert_eq!(
        insert.attributes.len(),
        1,
        "the reference carries the attribute its definition declares"
    );
    let attribute = &insert.attributes[0];
    assert_eq!(attribute.tag, "WIDTH");
    assert_eq!(attribute.value, "100");
    assert_eq!(
        attribute.insertion_point,
        document::types::Vector3::new(12.0, 3.0, 0.0),
        "the definition's place travels with the reference"
    );
    assert!(!attribute.common.handle.is_null());
    assert_eq!(attribute.common.owner_handle, handle);
    assert!(
        insert.seqend_handle.is_some(),
        "the attributes need a terminator"
    );
    assert_eq!(
        scene
            .session.document
            .block_records
            .get("ATTRIB_PLAIN")
            .map(|record| record.flags.has_attributes),
        Some(true),
        "the definition is marked attributed"
    );
}

/// A constant attribute belongs to the definition it is painted from, but
/// it is still part of the reference: a preset or constant value has to
/// exist on the instance so that saving the drawing writes it back.
#[test]
fn the_fill_carries_every_declared_attribute_in_definition_order() {
    let mut scene = Scene::new();
    let mut constant = definition(
        "CONST",
        "fixed",
        document::types::Vector3::new(0.0, 5.0, 0.0),
    );
    constant.flags.constant = true;
    scene.define_block_raw(
        "ATTRIB_MIXED",
        document::types::Vector3::ZERO,
        vec![
            EntityType::AttributeDefinition(Box::new(definition(
                "WIDTH",
                "100",
                document::types::Vector3::new(2.0, 3.0, 0.0),
            ))),
            EntityType::AttributeDefinition(Box::new(constant)),
        ],
    );

    let handle = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
        "ATTRIB_MIXED".to_string(),
        document::types::Vector3::new(10.0, 0.0, 0.0),
    ))));
    let tags: Vec<String> = insert(&scene, handle)
        .attributes
        .iter()
        .map(|attribute| attribute.tag.clone())
        .collect();
    assert_eq!(tags, vec!["WIDTH".to_string(), "CONST".to_string()]);
    let handles: Vec<Handle> = insert(&scene, handle)
        .attributes
        .iter()
        .map(|attribute| attribute.common.handle)
        .collect();
    assert!(
        handles.iter().all(|h| !h.is_null()),
        "each carried attribute is its own object"
    );
    assert_ne!(handles[0], handles[1], "each attribute is its own");
    assert_ne!(handles[0], handle, "not the reference's own handle");
}

/// The fill is a fallback for a bare reference. A route that asked the
/// operator for values commits a filled list, and that list is the
/// answer — replacing it would lose what was typed.
#[test]
fn a_reference_that_arrives_with_attributes_keeps_them() {
    let mut scene = Scene::new();
    scene.define_block_raw(
        "ATTRIB_ASKED",
        document::types::Vector3::ZERO,
        vec![EntityType::AttributeDefinition(Box::new(definition(
            "WIDTH",
            "100",
            document::types::Vector3::new(2.0, 3.0, 0.0),
        )))],
    );
    let mut answer = AttributeEntity::from_definition(
        &definition("WIDTH", "100", document::types::Vector3::new(2.0, 3.0, 0.0)),
        Some("250".to_string()),
    );
    answer.common.handle = Handle::new(0x1234);
    answer.insertion_point = document::types::Vector3::new(12.0, 3.0, 0.0);
    let mut bare = Insert::new(
        "ATTRIB_ASKED".to_string(),
        document::types::Vector3::new(10.0, 0.0, 0.0),
    );
    bare.attributes = vec![answer];

    let handle = scene.add_entity(EntityType::Insert(Box::new(bare)));
    let insert = insert(&scene, handle);
    assert_eq!(insert.attributes.len(), 1, "nothing was invented");
    assert_eq!(insert.attributes[0].value, "250");
    assert_eq!(
        insert.attributes[0].common.handle,
        Handle::new(0x1234),
        "the placed attribute keeps its identity"
    );
}

/// A definition with nothing to declare must not gain an attribute list or
/// a terminator, so the fill cannot invent records for every insert.
#[test]
fn a_reference_of_a_plain_definition_stays_without_attributes() {
    let mut scene = Scene::new();
    scene.define_block_raw(
        "PLAIN_ONLY",
        document::types::Vector3::ZERO,
        vec![EntityType::Line(document::entities::Line::from_points(
            document::types::Vector3::ZERO,
            document::types::Vector3::new(4.0, 0.0, 0.0),
        ))],
    );
    let handle = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
        "PLAIN_ONLY".to_string(),
        document::types::Vector3::new(20.0, 0.0, 0.0),
    ))));
    let insert = insert(&scene, handle);
    assert!(insert.attributes.is_empty());
    assert!(insert.seqend_handle.is_none());
}

/// A definition is attributed because of what its body holds, not because
/// a reference of it was placed. Writing the body out — from the editor,
/// from a paste, or from a file — has to say so on the record, and a body
/// that no longer holds a definition has to unsay it.
#[test]
fn a_written_definition_is_attributed_because_of_its_body() {
    let mut scene = Scene::new();
    scene.define_block_raw(
        "WRITTEN",
        document::types::Vector3::ZERO,
        vec![EntityType::AttributeDefinition(Box::new(definition(
            "TAG",
            "value",
            document::types::Vector3::ZERO,
        )))],
    );
    assert_eq!(
        scene
            .session.document
            .block_records
            .get("WRITTEN")
            .map(|record| record.flags.has_attributes),
        Some(true),
        "a body that declares an attribute marks the record"
    );
    scene
        .redefine_block_raw(
            "WRITTEN",
            document::types::Vector3::ZERO,
            vec![EntityType::Line(document::entities::Line::from_points(
                document::types::Vector3::ZERO,
                document::types::Vector3::new(4.0, 0.0, 0.0),
            ))],
        )
        .unwrap();
    assert_eq!(
        scene
            .session.document
            .block_records
            .get("WRITTEN")
            .map(|record| record.flags.has_attributes),
        Some(false),
        "a body without one leaves the record unmarked"
    );
}
