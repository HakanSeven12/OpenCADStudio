use super::*;
use document::objects::{AssocPersSubentManager, AssocPersSubentStep};
use document::DxfVersion;

fn handle(doc: &Document) -> Handle {
    let root = doc.header.named_objects_dict_handle;
    let ObjectType::Dictionary(dictionary) = &doc.objects[&root] else {
        panic!("no NOD")
    };
    dictionary.get(SUBENT_MANAGER_KEY).expect("manager entry")
}

fn manager(doc: &Document) -> &AssocPersSubentManager {
    let ObjectType::Associative(object) = &doc.objects[&handle(doc)] else {
        panic!("no manager")
    };
    let AssociativeData::PersSubentManager(value) = &object.data else {
        panic!("wrong object type")
    };
    value
}

fn insert(doc: &mut Document, manager: AssocPersSubentManager) {
    let root = doc.header.named_objects_dict_handle;
    let h = doc.allocate_handle();
    let mut object =
        AssociativeObject::new("ACDBASSOCPERSSUBENTMANAGER", "AcDbAssocPersSubentManager");
    object.handle = h;
    object.owner = root;
    object.reactors = vec![root];
    object.data = AssociativeData::PersSubentManager(manager);
    doc.objects.insert(h, ObjectType::Associative(object));
    set_dictionary_entry(doc, root, SUBENT_MANAGER_KEY, h);
}

fn reopen(doc: &Document, ext: &str) -> Document {
    let bytes = crate::io::save_to_bytes(doc, ext, DxfVersion::AC1032).unwrap();
    crate::io::load_bytes(&format!("region.{ext}"), bytes).unwrap()
}
fn dwg(doc: &Document) -> Document {
    reopen(doc, "dwg")
}
fn dxf(doc: &Document) -> Document {
    reopen(doc, "dxf")
}

fn trimmed() -> Document {
    // A kind 8 trim, using the reference record from acadrust #1803.
    let mut doc = Document::with_version(DxfVersion::AC1032);
    insert(
        &mut doc,
        AssocPersSubentManager {
            class_version: 2,
            markers: [3, 0, 2],
            last_id: 2,
            steps: vec![AssocPersSubentStep {
                kind: 8,
                status: 0,
                ids: vec![2, 0, 2, 1],
                integers: vec![
                    0,
                    0,
                    0,
                    1,
                    3,
                    0,
                    2,
                    8,
                    0,
                    0,
                    1,
                    1,
                    1,
                    0,
                    0,
                    0,
                    0,
                    1,
                    1,
                    1_000_000_000,
                    1001,
                ],
                reals: vec![-6.0, 0.0],
            }],
            values: vec![2, 1, 2, 0, 0],
            final_flag: false,
        },
    );
    doc
}

#[test]
fn region_edges_keep_their_ids_and_shapes_across_two_saves() {
    let mut doc = Document::with_version(DxfVersion::AC1032);
    assert_eq!(
        register_region_subents(&mut doc, &[4, 1]),
        Some(vec![3, 4, 5, 6, 7])
    );
    let h = handle(&doc);
    let value = manager(&doc);
    assert_eq!(value.last_id, 7);
    assert_eq!(value.steps.len(), 5);
    assert_eq!(value.values, vec![7, 1, 2, 3, 4, 5, 6, 7, 0, 0]);
    for (i, step) in value.steps.iter().enumerate() {
        assert_eq!((step.kind, step.status), (4, 0));
        assert_eq!(&step.ids[..3], &[3 + i as i32, 2, 2]);
        assert_eq!(
            (step.ids.len(), step.integers.len()),
            if i < 4 { (11, 54) } else { (5, 24) }
        );
        assert!(step.reals.is_empty());
    }
    let mut back = dwg(&doc);
    assert_eq!(manager(&back), value);
    assert_eq!(register_region_subents(&mut back, &[1]), Some(vec![10]));
    assert_eq!(handle(&back), h);
    let grown = manager(&back);
    assert_eq!(&grown.steps[..5], &value.steps);
    assert_eq!(grown.steps[5].ids, vec![10, 9, 9, 0, 0]);
    assert_eq!(manager(&dxf(&back)), grown);
    assert_eq!(manager(&dwg(&back)), grown);
}

#[test]
fn adding_region_edges_after_a_trim_keeps_the_reals() {
    let original = trimmed();
    for mut doc in [dwg(&original), dxf(&original)] {
        let h = handle(&doc);
        assert_eq!(manager(&doc), manager(&original));
        assert_eq!(register_region_subents(&mut doc, &[3]), Some(vec![5, 6, 7]));
        assert_eq!(handle(&doc), h);
        let value = manager(&doc);
        assert_eq!(value.steps.len(), 4);
        assert_eq!(value.steps[0], manager(&original).steps[0]);
        assert_eq!(value.last_id, 7);
        assert_eq!(value.values, vec![7, 1, 2, 3, 4, 5, 6, 7, 0, 0]);
        assert_eq!(manager(&dwg(&doc)), value);
        assert_eq!(manager(&dxf(&doc)), value);
    }
}

#[test]
fn an_unknown_id_list_is_left_untouched() {
    let mut doc = Document::with_version(DxfVersion::AC1032);
    insert(
        &mut doc,
        AssocPersSubentManager {
            last_id: 2,
            values: vec![2, 1, 7, 0, 0],
            ..Default::default()
        },
    );
    let old = manager(&doc).clone();
    assert_eq!(register_region_subents(&mut doc, &[1]), None);
    assert_eq!(manager(&doc), &old);
}

#[test]
fn extending_a_manager_keeps_the_object_links_and_final_flag() {
    let mut doc = trimmed();
    let h = handle(&doc);
    let extension = doc.allocate_handle();
    let ObjectType::Associative(object) = doc.objects.get_mut(&h).unwrap() else {
        panic!("no manager");
    };
    object.xdictionary_handle = Some(extension);
    object.reactors.push(extension);
    object.source_version = Some(DxfVersion::AC1032);
    let reactors = object.reactors.clone();
    let AssociativeData::PersSubentManager(value) = &mut object.data else {
        panic!("wrong object type");
    };
    value.final_flag = true;

    assert_eq!(register_region_subents(&mut doc, &[1]), Some(vec![5]));
    assert_eq!(handle(&doc), h);
    let ObjectType::Associative(object) = &doc.objects[&h] else {
        panic!("no manager");
    };
    assert_eq!(object.xdictionary_handle, Some(extension));
    assert_eq!(object.reactors, reactors);
    assert_eq!(object.source_version, Some(DxfVersion::AC1032));
    assert!(manager(&doc).final_flag);
}

#[test]
fn registering_the_first_edge_accepts_an_unused_manager() {
    for values in [vec![], vec![0; 4]] {
        let mut doc = Document::with_version(DxfVersion::AC1032);
        insert(
            &mut doc,
            AssocPersSubentManager {
                class_version: 2,
                markers: [3, 0, 2],
                values,
                ..Default::default()
            },
        );
        assert_eq!(register_region_subents(&mut doc, &[1]), Some(vec![3]));
        assert_eq!(manager(&doc).values, [3, 1, 2, 3, 0, 0]);
    }
}

#[test]
fn invalid_loop_counts_do_not_create_a_manager() {
    let mut doc = Document::with_version(DxfVersion::AC1032);
    let before = doc.objects.len();
    for invalid in [&[][..], &[0], &[1, 0], &[usize::MAX, 1], &[21_476]] {
        assert_eq!(register_region_subents(&mut doc, invalid), None);
        assert_eq!(doc.objects.len(), before);
    }
}

#[test]
fn a_region_source_uses_the_same_ids_as_its_geometry_dependencies() {
    use crate::entities::transform::WorkingPlane;
    use crate::scene::model::presspull_model::region_from_loops;
    use ocs_geom::geom2d::{Curve, Line};

    let mut doc = dwg(&trimmed());
    let points = [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]];
    let boundary = (0..4)
        .map(|i| {
            Curve::Line(Line {
                start: points[i],
                end: points[(i + 1) % 4],
            })
        })
        .collect();
    let region = region_from_loops(&[boundary], WorkingPlane::default()).unwrap();
    let source = doc.add_entity(region).unwrap();
    let action = doc.allocate_handle();
    let parameter = doc.allocate_handle();
    let mut objects = Vec::new();
    let pairs = source_reads(&mut doc, action, parameter, source, 1, &mut objects).unwrap();
    assert_eq!(pairs.len(), 4);
    let ids: Vec<_> = objects
        .iter()
        .filter_map(|(_, _, _, _, data)| {
            if let AssociativeData::GeomDependency(dep) = data {
                assert_eq!(dep.dependency.dependent_on, source);
                Some(dep.persistent_subent.values[2])
            } else {
                None
            }
        })
        .collect();
    assert_eq!(ids, vec![5, 6, 7, 8]);
    let value = manager(&doc);
    assert_eq!(
        value.steps[1..]
            .iter()
            .map(|s| s.ids[0])
            .collect::<Vec<_>>(),
        ids
    );
    for reopened in [dxf(&doc), dwg(&doc)] {
        assert_eq!(manager(&reopened), value);
        assert!(reopened.get_entity(source).is_some());
    }
}
