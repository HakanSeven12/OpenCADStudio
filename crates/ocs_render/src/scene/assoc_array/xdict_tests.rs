use super::*;
use crate::scene::Scene;
use document::entities::{AttributeEntity, Insert, Line};
use document::objects::{XRecord, XRecordValue};
use document::types::Vector3;
use document::EntityType;

fn attach_test_record(scene: &mut Scene, owner: Handle, peer: Handle) -> (Handle, Handle) {
    let root = scene.session.document.ensure_extension_dictionary(owner);
    let record = scene.session.document.allocate_handle();
    let mut xrecord = XRecord::named("TEST");
    xrecord.handle = record;
    xrecord.owner = root;
    xrecord.reactors.push(root);
    xrecord.add_string(1, "payload");
    for (code, handle) in [(330, root), (340, owner), (350, peer), (360, record)] {
        xrecord.add_handle(code, handle);
    }
    scene
        .session.document
        .objects
        .insert(record, ObjectType::XRecord(xrecord));
    let Some(ObjectType::Dictionary(dictionary)) = scene.session.document.objects.get_mut(&root) else {
        panic!("extension dictionary must exist");
    };
    dictionary.add_entry("TEST", record);
    dictionary.reactors.push(owner);
    (root, record)
}

fn assert_tree(scene: &Scene, owner: Handle, root: Handle, peer: Handle) {
    let Some(ObjectType::Dictionary(dictionary)) = scene.session.document.objects.get(&root) else {
        panic!("copied dictionary must exist");
    };
    assert_eq!(dictionary.handle, root);
    assert_eq!(dictionary.owner, owner);
    assert_eq!(dictionary.reactors, vec![owner]);
    let record = dictionary.get("TEST").expect("TEST entry preserved");
    let Some(ObjectType::XRecord(xrecord)) = scene.session.document.objects.get(&record) else {
        panic!("copied TEST XRECORD must exist");
    };
    assert_eq!(xrecord.handle, record);
    assert_eq!(xrecord.owner, root);
    assert_eq!(xrecord.reactors, vec![root]);
    assert_eq!(xrecord.get_string(1), Some("payload"));
    for (code, handle) in [(330, root), (340, owner), (350, peer), (360, record)] {
        assert!(xrecord
            .entries
            .iter()
            .any(|entry| entry.code == code && entry.value == XRecordValue::Handle(handle)));
    }
}

#[test]
fn associative_array_deep_clones_member_xdict() {
    for spec in [
        AssocArraySpec::Rectangular {
            levels: 1,
            level_spacing: 1.0,
            columns: 2,
            rows: 2,
            column_spacing: 20.0,
            row_spacing: 20.0,
        },
        AssocArraySpec::Polar {
            center: DVec3::ZERO,
            items: 4,
            fill_angle: std::f64::consts::TAU,
        },
    ] {
        let mut scene = Scene::new();
        let a = scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::UNIT_X,
        )));
        let b = scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::UNIT_Y,
        )));
        let (root, record) = attach_test_record(&mut scene, a, b);
        scene
            .session.document
            .get_entity_mut(a)
            .unwrap()
            .common_mut()
            .reactors = vec![b, root];
        let root_before = scene.session.document.objects[&root].clone();
        let record_before = scene.session.document.objects[&record].clone();
        scene.begin_undo_recording();
        let insert = create_from_spec(&mut scene, &[a, b], DVec3::ZERO, &spec).unwrap();
        let array = array_of_insert(&scene.session.document, insert).unwrap();
        let copies = scene
            .session.document
            .block_records
            .iter()
            .find(|r| r.handle == array.source_block)
            .unwrap()
            .entity_handles
            .clone();
        assert_eq!(copies.len(), 2);
        let copy = scene.session.document.get_entity(copies[0]).unwrap();
        let copy_root = copy.common().xdictionary_handle.expect("copied dictionary");
        assert_ne!(
            copy_root, root,
            "copy must not share the source extension dictionary"
        );
        assert_eq!(copy.common().reactors, vec![copies[1]]);
        assert_tree(&scene, copies[0], copy_root, copies[1]);
        let Some(ObjectType::Dictionary(dictionary)) = scene.session.document.objects.get(&copy_root)
        else {
            unreachable!();
        };
        assert_ne!(dictionary.get("TEST"), Some(record));
        assert!(scene.session.document.get_entity(a).is_none());
        assert!(scene.session.document.get_entity(b).is_none());
        assert_eq!(scene.session.document.objects.get(&root), Some(&root_before));
        assert_eq!(scene.session.document.objects.get(&record), Some(&record_before));
        assert!(scene.session.take_undo_recording().unwrap().is_poisoned());
        let copy_tree = scene.session.document.objects[&copy_root].clone();
        update(&mut scene, &array, &[("Items", 3.0)]).unwrap();
        assert_eq!(scene.session.document.objects.get(&copy_root), Some(&copy_tree));
        assert_tree(&scene, copies[0], copy_root, copies[1]);
        for entity in scene.session.document.entities() {
            if let Some(dictionary) = entity.common().xdictionary_handle {
                assert_ne!(
                    dictionary, root,
                    "no live entity may claim the consumed source's dictionary"
                );
                let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get(&dictionary)
                else {
                    panic!("live extension dictionary must exist");
                };
                assert_eq!(d.owner, entity.common().handle);
            }
        }
    }
}

#[test]
fn associative_array_deep_clones_inline_attribute_xdict() {
    let mut scene = Scene::new();
    scene.define_block_raw("B", Vector3::ZERO, vec![]);
    let source = scene.add_entity(EntityType::Insert(Box::new(Insert::new("B", Vector3::ZERO))));
    let attribute = scene.session.document.allocate_handle();
    let (root, record) = attach_test_record(&mut scene, attribute, source);
    let mut att = AttributeEntity::new("TAG".into(), "value".into());
    att.common.handle = attribute;
    att.common.owner_handle = source;
    att.common.xdictionary_handle = Some(root);
    att.common.reactors = vec![source];
    let Some(EntityType::Insert(insert)) = scene.session.document.get_entity_mut(source) else {
        unreachable!();
    };
    insert.attributes.push(att);
    let result = create_from_spec(
        &mut scene,
        &[source],
        DVec3::ZERO,
        &AssocArraySpec::Rectangular {
            levels: 1,
            level_spacing: 1.0,
            columns: 2,
            rows: 2,
            column_spacing: 20.0,
            row_spacing: 20.0,
        },
    )
    .unwrap();
    let array = array_of_insert(&scene.session.document, result).unwrap();
    let copy = scene
        .session.document
        .block_records
        .iter()
        .find(|r| r.handle == array.source_block)
        .unwrap()
        .entity_handles[0];
    let Some(EntityType::Insert(insert)) = scene.session.document.get_entity(copy) else {
        unreachable!();
    };
    let att = &insert.attributes[0];
    let copy_root = att.common.xdictionary_handle.unwrap();
    assert_ne!(att.common.handle, attribute);
    assert_ne!(copy_root, root);
    assert_eq!(att.common.owner_handle, copy);
    assert_eq!(att.common.reactors, vec![copy]);
    assert_tree(&scene, att.common.handle, copy_root, copy);
    let Some(ObjectType::Dictionary(dictionary)) = scene.session.document.objects.get(&copy_root)
    else {
        unreachable!();
    };
    assert_ne!(dictionary.get("TEST"), Some(record));
    assert!(scene
        .session.document
        .entities()
        .all(|entity| entity.common().xdictionary_handle != Some(root)));
}

/// An array draws its items from one copy of the source, and that copy is
/// an object of its own. Across the whole drawing, no two references may
/// claim the same attribute child or the same terminator, and each child
/// names the reference that carries it as its owner.
#[test]
fn an_array_leaves_one_reference_claiming_the_attribute_child() {
    let mut scene = Scene::new();
    scene.define_block_raw("B", Vector3::ZERO, vec![]);
    let source = scene.add_entity(EntityType::Insert(Box::new(Insert::new("B", Vector3::ZERO))));
    let attribute = scene.session.document.allocate_handle();
    let end = scene.session.document.allocate_handle();
    let mut att = AttributeEntity::new("TAG".into(), "value".into());
    att.common.handle = attribute;
    att.common.owner_handle = source;
    let Some(EntityType::Insert(insert)) = scene.session.document.get_entity_mut(source) else {
        unreachable!();
    };
    insert.attributes.push(att);
    insert.seqend_handle = Some(end);
    let array = create_from_spec(
        &mut scene,
        &[source],
        DVec3::ZERO,
        &AssocArraySpec::Rectangular {
            levels: 1,
            level_spacing: 1.0,
            columns: 2,
            rows: 2,
            column_spacing: 20.0,
            row_spacing: 20.0,
        },
    )
    .unwrap();
    assert!(!array.is_null());
    let mut handles: Vec<Handle> = Vec::new();
    for record in scene.session.document.block_records.iter() {
        for handle in record.entity_handles.iter() {
            if !handles.contains(handle) {
                handles.push(*handle);
            }
        }
    }
    for entity in scene.session.document.entities() {
        let handle = entity.common().handle;
        if !handles.contains(&handle) {
            handles.push(handle);
        }
    }
    let mut children: Vec<(Handle, Handle)> = Vec::new();
    let mut terminators: Vec<(Handle, Handle)> = Vec::new();
    for handle in &handles {
        let Some(EntityType::Insert(reference)) = scene.session.document.get_entity(*handle) else {
            continue;
        };
        for child in &reference.attributes {
            assert_eq!(
                child.common.owner_handle, reference.common.handle,
                "the reference carries its attribute, so it owns it"
            );
            children.push((child.common.handle, reference.common.handle));
        }
        if let Some(seqend) = reference.seqend_handle {
            terminators.push((seqend, reference.common.handle));
        }
    }
    assert!(
        !children.is_empty(),
        "the attributed reference survived being arrayed"
    );
    for (child, _) in &children {
        assert_eq!(
            children.iter().filter(|(other, _)| other == child).count(),
            1,
            "one attribute cannot belong to two references"
        );
    }
    for (seqend, _) in &terminators {
        assert_eq!(
            terminators
                .iter()
                .filter(|(other, _)| other == seqend)
                .count(),
            1,
            "one terminator cannot belong to two references"
        );
        assert!(
            !children.iter().any(|(child, _)| child == seqend),
            "a terminator and an attribute are different objects"
        );
    }
}
