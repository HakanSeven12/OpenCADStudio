use super::*;
use crate::scene::{block_distance_parameter as distance, block_point_parameter as point, Scene};
use document::{DwgReader, DwgWriter, DxfReader, DxfWriter};
use std::io::Cursor;

mod arrays;
mod chain_order;
mod linked_frames;
mod stretches;

#[test]
fn scoped_reference_preview_keeps_only_relevant_reference_object_trees() {
    let mut scene = Scene::new();
    scene.define_block_raw("NESTED", Vector3::ZERO, vec![]);
    scene.define_block_raw("UNRELATED", Vector3::ZERO, vec![]);
    scene.define_block_raw(
        "PREVIEW",
        Vector3::ZERO,
        vec![EntityType::Insert(Box::new(document::entities::Insert::new(
            "nested", Vector3::ZERO,
        )))],
    );
    let doc = &mut scene.session.document;
    let definition = doc.block_records.get("PREVIEW").unwrap().handle;
    let [target, other] = [Vector3::ZERO, Vector3::UNIT_X].map(|point| {
        doc.add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "PREVIEW", point,
        ))))
        .unwrap()
    });
    let kept = doc.ensure_xrecord(target, "parameter cache");
    let excluded = doc.ensure_xrecord(other, "parameter cache");
    let global = doc.header.named_objects_dict_handle;
    let scoped = instance::scoped_document_for_insert(doc, target, definition);

    assert!(scoped.block_records.contains("PREVIEW"));
    assert!(scoped.block_records.contains("NESTED"));
    assert!(!scoped.block_records.contains("UNRELATED"));
    assert!(scoped.xrecord(target, "parameter cache").is_some());
    assert!(scoped.objects.contains_key(&kept));
    assert!(scoped.objects.contains_key(&global));
    assert!(!scoped.objects.contains_key(&excluded));
    assert!(doc.objects.contains_key(&excluded));
}

#[test]
fn rotation_table_angles_match_across_pi_wrap() {
    let near_positive_pi = std::f64::consts::PI - 0.01;
    let near_negative_pi = -std::f64::consts::PI + 0.01;
    assert!((super::angle_distance(near_positive_pi, near_negative_pi) - 0.02).abs() < 1e-12);
    assert!(super::angle_distance(near_positive_pi, 0.0) > 3.0);
}

#[test]
fn angular_value_sets_wrap_and_choose_the_nearest_periodic_value() {
    use document::objects::BlockParameterValueSet;
    let quarter = std::f64::consts::FRAC_PI_2;
    let mut set = BlockParameterValueSet {
        flags: 3,
        minimum: 0.0,
        maximum: std::f64::consts::TAU,
        ..Default::default()
    };
    assert!((constrain_angle(-quarter, &set) - 3.0 * quarter).abs() < 1e-12);
    set.flags = 8;
    set.values = vec![0.0, std::f64::consts::PI];
    assert_eq!(constrain_angle(-0.01, &set), 0.0);
    set.flags = 4;
    set.increment = quarter;
    assert!((constrain_angle(-quarter - 0.1, &set) - 3.0 * quarter).abs() < 1e-12);
}

#[test]
fn signed_value_set_increments_preserve_negative_axis_values() {
    let set = document::objects::BlockParameterValueSet {
        flags: 4,
        increment: 2.0,
        ..Default::default()
    };
    assert_eq!(constrain_value_set(-5.0, &set), -6.0);
    assert_eq!(constrain_value_set(5.0, &set), 6.0);
}

pub(super) fn fixture() -> (Document, Handle, Vec<Handle>) {
    let mut scene = Scene::new();
    scene.define_block_raw(
        "ACTIONS",
        Vector3::ZERO,
        vec![
            EntityType::Line(document::entities::Line::from_points(
                Vector3::UNIT_X,
                Vector3::new(2., 0., 0.),
            )),
            EntityType::Circle(document::entities::Circle::from_center_radius(
                Vector3::new(4., 3., 0.),
                2.,
            )),
        ],
    );
    let block = scene.session.document.block_records.get("ACTIONS").unwrap();
    let (definition, handles) = (block.handle, block.entity_handles.clone());
    (scene.session.document, definition, handles)
}

fn orientation(
    doc: &mut Document,
    def: Handle,
    kind: super::super::block_orientation_parameter::Kind,
) -> Handle {
    super::super::block_orientation_parameter::create(
        doc,
        def,
        kind,
        Vector3::ZERO,
        Vector3::new(10., 0., 0.),
        if kind == super::super::block_orientation_parameter::Kind::Rotation {
            Vector3::new(10., 0., 0.)
        } else {
            Vector3::new(-2., 2., 0.)
        },
    )
    .unwrap()
}

#[test]
fn block_actions_rotate_flip_native_bindings_and_marker_edits_roundtrip() {
    use super::super::block_orientation_parameter::Kind as O;
    let (mut doc, def, targets) = fixture();
    let r = orientation(&mut doc, def, O::Rotation);
    let f = orientation(&mut doc, def, O::Flip);
    assert!(parameters(&doc, def, Kind::Move).is_empty());
    assert!(parameters(&doc, def, Kind::Scale).is_empty());
    assert_eq!(all_parameters(&doc, def).len(), 2);
    let rotate = create(
        &mut doc,
        def,
        Kind::Rotate,
        r,
        &targets,
        DVec3::new(3., 4., 0.),
    )
    .unwrap();
    let flip = create(
        &mut doc,
        def,
        Kind::Flip,
        f,
        &targets,
        DVec3::new(5., 6., 0.),
    )
    .unwrap();
    assert!(create(&mut doc, def, Kind::Rotate, f, &targets, DVec3::ZERO).is_err());
    for handle in [rotate, flip] {
        super::super::block_authoring::edit::move_part(
            &mut doc,
            def,
            handle,
            super::super::block_authoring::edit::Part::Point,
            Vector3::new(7., 8., 0.),
        )
        .unwrap();
    }
    for saved in [
        DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
            .read()
            .unwrap(),
        DxfReader::from_reader(Cursor::new(DxfWriter::new(&doc).write_to_vec().unwrap()))
            .unwrap()
            .read()
            .unwrap(),
    ] {
        assert_eq!(actions(&saved, def).len(), 2);
        for handle in [rotate, flip] {
            assert_eq!(saved.objects[&handle], doc.objects[&handle]);
        }
        for (_, action, _, _) in actions(&saved, def) {
            assert_eq!(action.display_location, Vector3::new(7., 8., 0.));
            assert_eq!(action.dependencies, targets);
        }
    }
}

#[test]
fn block_actions_rotate_flip_saved_values_compose_copy_and_roundtrip() {
    use super::super::block_orientation_parameter::Kind as O;
    let (mut doc, def, targets) = fixture();
    let r = orientation(&mut doc, def, O::Rotation);
    let f = orientation(&mut doc, def, O::Flip);
    create(&mut doc, def, Kind::Rotate, r, &[targets[0]], DVec3::ZERO).unwrap();
    create(&mut doc, def, Kind::Flip, f, &[targets[0]], DVec3::ZERO).unwrap();
    let a = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    let b = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::new(30., 0., 0.),
        ))))
        .unwrap();
    let baseline = doc.clone();
    doc = instance::evaluate(&doc, a, r, DVec3::new(0., 50., 0.))
        .unwrap()
        .unwrap();
    assert!(instance_line(&doc, a).distance(&Vector3::UNIT_Y) < 1e-8);
    doc = instance::evaluate_value(&doc, a, f, Value::Flip(true))
        .unwrap()
        .unwrap();
    assert!(instance_line(&doc, a).distance(&-Vector3::UNIT_Y) < 1e-8);
    assert!(instance::evaluate_value(&doc, a, f, Value::Flip(true))
        .unwrap()
        .is_none());
    let props = doc.dynamic_block_properties(def, Some(a)).unwrap();
    assert!(props
        .iter()
        .any(|p| p.parameter_handle == f && p.value == BlockEvalValue::Short(1)));
    assert!(props.iter().any(|p|p.parameter_handle==r&&matches!(p.value,BlockEvalValue::Real(v) if (v-std::f64::consts::FRAC_PI_2).abs()<1e-8)));
    let variants = [
        doc.clone(),
        DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
            .read()
            .unwrap(),
        DxfReader::from_reader(Cursor::new(DxfWriter::new(&doc).write_to_vec().unwrap()))
            .unwrap()
            .read()
            .unwrap(),
    ];
    for saved in variants {
        let mut next = instance::evaluate(&saved, a, r, DVec3::new(0., -50., 0.))
            .unwrap()
            .unwrap();
        assert!(instance_line(&next, a).distance(&Vector3::UNIT_Y) < 1e-8);
        for _ in 0..6 {
            next = instance::evaluate_value(&next, a, f, Value::Flip(false))
                .unwrap()
                .unwrap();
            assert!(instance_line(&next, a).distance(&-Vector3::UNIT_Y) < 1e-8);
            next = instance::evaluate_value(&next, a, f, Value::Flip(true))
                .unwrap()
                .unwrap();
            assert!(instance_line(&next, a).distance(&Vector3::UNIT_Y) < 1e-8);
        }
        assert_eq!(instance_line(&next, b), Vector3::UNIT_X);
        assert_eq!(start(&next, targets[0]), start(&baseline, targets[0]));
        let mut scene = Scene::new();
        scene.session.document = next;
        let c = scene.copy_entities(
            &[a],
            &crate::entities::transform::EntityTransform::Translate(DVec3::new(40., 0., 0.)),
        )[0];
        let next = instance::evaluate_value(&scene.session.document, c, f, Value::Flip(false))
            .unwrap()
            .unwrap();
        assert!(instance_line(&next, c).distance(&-Vector3::UNIT_Y) < 1e-8);
        assert!(instance_line(&next, a).distance(&Vector3::UNIT_Y) < 1e-8);
        let resaved = DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&next).unwrap()))
            .read()
            .unwrap();
        assert!(instance_line(&resaved, c).distance(&-Vector3::UNIT_Y) < 1e-8);
        let fp = parameters(&resaved, def, Kind::Flip).remove(0);
        assert_eq!(
            instance::value(&resaved, c, &fp).unwrap(),
            Value::Flip(false)
        );
        assert_eq!(
            instance::value(&resaved, a, &fp).unwrap(),
            Value::Flip(true)
        );
    }
}

#[test]
fn block_actions_evaluate_stretch_with_relocated_flip_reflection_line() {
    use super::super::block_orientation_parameter::Kind as O;
    let (mut doc, def, targets) = fixture();
    let linear = linear(&mut doc, def);
    let flip = orientation(&mut doc, def, O::Flip);
    let stretch_frame = [DVec3::new(1.5, -5., 0.), DVec3::new(15., 15., 0.)];
    create_with_frame(
        &mut doc,
        def,
        Kind::Stretch,
        linear,
        &targets,
        DVec3::ZERO,
        Some(stretch_frame),
    )
    .unwrap();
    create(&mut doc, def, Kind::Flip, flip, &targets, DVec3::ZERO).unwrap();
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();

    let flip_p = all_parameters(&doc, def)
        .into_iter()
        .find(|p| p.handle == flip)
        .unwrap();
    let mut owner = doc.ensure_extension_dictionary(insert);
    for key in [
        "AcDbBlockRepresentation",
        "AppDataCache",
        "ACAD_ENHANCEDBLOCKDATA",
    ] {
        owner = instance::ensure_dictionary(&mut doc, owner, key).unwrap();
    }
    let key = flip_p.id.to_string();
    let h = doc.allocate_handle();
    let mut r = document::objects::XRecord::named(&key);
    r.handle = h;
    r.owner = owner;
    r.reactors.push(owner);
    r.cloning_flags = document::objects::DictionaryCloningFlags::KeepExisting;
    let shifted_base = flip_p.base + DVec3::new(25., 10., 0.);
    let shifted_end = flip_p.end + DVec3::new(25., 10., 0.);
    r.entries = vec![
        document::objects::XRecordEntry::int32(1071, 0),
        document::objects::XRecordEntry::int32(1071, 0),
        document::objects::XRecordEntry::int16(70, 25),
        document::objects::XRecordEntry::int16(70, 104),
        document::objects::XRecordEntry::new(
            10,
            document::objects::XRecordValue::Point3D(
                shifted_base.x,
                shifted_base.y,
                shifted_base.z,
            ),
        ),
        document::objects::XRecordEntry::new(
            10,
            document::objects::XRecordValue::Point3D(shifted_end.x, shifted_end.y, shifted_end.z),
        ),
        document::objects::XRecordEntry::new(
            10,
            document::objects::XRecordValue::Point3D(0., 0., -1.),
        ),
        document::objects::XRecordEntry::int16(70, 0),
    ];
    doc.objects.insert(h, ObjectType::XRecord(r));
    if let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&owner) {
        d.add_entry(&key, h);
    }

    let flip_val = instance::value(&doc, insert, &flip_p).unwrap();
    assert_eq!(flip_val, Value::Flip(false));

    let linear_p = all_parameters(&doc, def)
        .into_iter()
        .find(|p| p.handle == linear)
        .unwrap();
    let new_pos = Value::Point(linear_p.end + DVec3::X * 10.);
    let evaluated = instance::evaluate_value(&doc, insert, linear, new_pos)
        .expect("Stretch evaluation must succeed despite relocated flip parameter")
        .expect("Evaluation should change the document");

    let EntityType::Insert(i) = evaluated.get_entity(insert).unwrap() else {
        panic!()
    };
    let line_h = evaluated
        .block_records
        .get(&i.block_name)
        .unwrap()
        .entity_handles[0];
    let EntityType::Line(l) = evaluated.get_entity(line_h).unwrap() else {
        panic!()
    };
    assert_eq!(l.end, Vector3::new(12., 0., 0.));

    let flipped_doc = instance::evaluate_value(&evaluated, insert, flip, Value::Flip(true))
        .expect("Flip evaluation must succeed with relocated reflection line")
        .expect("Flip should produce changes");
    assert_eq!(
        instance::value(&flipped_doc, insert, &flip_p).unwrap(),
        Value::Flip(true)
    );
}

#[test]
fn block_actions_rotate_flip_test_baseline_reversible_and_invalid_atomic() {
    use super::super::block_orientation_parameter::Kind as O;
    let (mut doc, def, targets) = fixture();
    let r = orientation(&mut doc, def, O::Rotation);
    let f = orientation(&mut doc, def, O::Flip);
    let action = create(&mut doc, def, Kind::Rotate, r, &targets, DVec3::ZERO).unwrap();
    create(&mut doc, def, Kind::Flip, f, &targets, DVec3::ZERO).unwrap();
    let baseline = doc.clone();
    assert!(evaluate(&mut doc, &baseline, def, r, DVec3::ZERO).is_err());
    assert_eq!(doc, baseline);
    assert!(evaluate_value(&mut doc, &baseline, def, r, Value::Flip(true)).is_err());
    assert!(evaluate_value(&mut doc, &baseline, def, f, Value::Point(DVec3::ONE)).is_err());
    assert_eq!(doc, baseline);
    evaluate(&mut doc, &baseline, def, r, DVec3::new(0., 10., 0.)).unwrap();
    evaluate_value(&mut doc, &baseline, def, f, Value::Flip(true)).unwrap();
    assert!(start(&doc, targets[0]).distance(&-Vector3::UNIT_Y) < 1e-8);
    evaluate_value(&mut doc, &baseline, def, f, Value::Flip(false)).unwrap();
    evaluate(&mut doc, &baseline, def, r, DVec3::new(10., 0., 0.)).unwrap();
    assert!(start(&doc, targets[0]).distance(&Vector3::UNIT_X) < 1e-8);
    let ObjectType::DynamicBlock(o) = doc.objects.get_mut(&action).unwrap() else {
        panic!()
    };
    let DynamicBlockData::RotateAction(a) = &mut o.data else {
        panic!()
    };
    a.action.base_point = Vector3::new(f64::INFINITY, 0., 0.);
    let unsupported = doc.clone();
    assert!(evaluate(&mut doc, &unsupported, def, r, DVec3::new(0., 10., 0.)).is_err());
    assert_eq!(doc, unsupported);
}
fn linear(doc: &mut Document, def: Handle) -> Handle {
    distance::create(
        doc,
        def,
        distance::Kind::Linear,
        Vector3::ZERO,
        Vector3::new(10., 0., 0.),
        Vector3::new(5., 2., 0.),
    )
    .unwrap()
}

#[test]
fn linear_value_set_snaps_interactive_edits_and_keeps_rebuild_values() {
    let (mut doc, def, targets) = fixture();
    let parameter = linear(&mut doc, def);
    create(&mut doc, def, Kind::Move, parameter, &targets, DVec3::ZERO).unwrap();
    let ObjectType::DynamicBlock(object) = doc.objects.get_mut(&parameter).unwrap() else {
        panic!()
    };
    let DynamicBlockData::LinearParameter(linear) = &mut object.data else {
        panic!()
    };
    linear.value_set.flags = 7;
    linear.value_set.minimum = 2.0;
    linear.value_set.maximum = 8.0;
    linear.value_set.increment = 1.0;
    let baseline = doc.clone();

    evaluate(
        &mut doc,
        &baseline,
        def,
        parameter,
        DVec3::new(4.7, 0.0, 0.0),
    )
    .unwrap();
    assert!((current(&doc, &parameters(&doc, def, Kind::Move)[0]).x - 5.0).abs() < 1e-9);
    evaluate(
        &mut doc,
        &baseline,
        def,
        parameter,
        DVec3::new(1.0, 0.0, 0.0),
    )
    .unwrap();
    assert!((current(&doc, &parameters(&doc, def, Kind::Move)[0]).x - 2.0).abs() < 1e-9);

    let p = parameters(&doc, def, Kind::Move).remove(0);
    set_value(&mut doc, &p, Value::Point(DVec3::new(1.0, 0.0, 0.0))).unwrap();
    rebuild(&mut doc, &baseline, def).unwrap();
    assert!((current(&doc, &p).x - 1.0).abs() < 1e-9);
}

#[test]
fn xy_move_box_set_creates_four_key_point_bindings() {
    let (mut doc, def, handles) = fixture();
    let parameter = distance::create(
        &mut doc,
        def,
        distance::Kind::XY,
        Vector3::ZERO,
        Vector3::new(10., 10., 0.),
        Vector3::new(5., 5., 0.),
    )
    .unwrap();
    let key_points = [
        (XyKeyPoint::Base, ["BaseXDelta", "BaseYDelta"]),
        (XyKeyPoint::X, ["EndXDelta", "BaseYDelta"]),
        (XyKeyPoint::Y, ["BaseXDelta", "EndYDelta"]),
        (XyKeyPoint::End, ["EndXDelta", "EndYDelta"]),
    ];
    for (index, (key_point, expected)) in key_points.iter().copied().enumerate() {
        let action_handle = create_with_frame_points(
            &mut doc,
            def,
            Kind::Move,
            parameter,
            Some(key_point),
            &[handles[index % handles.len()]],
            ActionPlace {
                location: DVec3::new(index as f64, 0., 0.),
                frame: None,
                array_offsets: None,
            },
        )
        .unwrap();
        let ObjectType::DynamicBlock(action_object) = &doc.objects[&action_handle] else {
            panic!()
        };
        let DynamicBlockData::MoveAction(action) = &action_object.data else {
            panic!()
        };
        assert_eq!(
            [
                action.connections[0].name.as_str(),
                action.connections[1].name.as_str(),
            ],
            expected
        );
    }
    assert_eq!(
        doc.objects
            .values()
            .filter(|object| matches!(object, ObjectType::DynamicBlock(object) if matches!(object.data, DynamicBlockData::MoveAction(_))))
            .count(),
        4
    );
    let roundtrips = [
        DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
            .read()
            .unwrap(),
        DxfReader::from_reader(Cursor::new(DxfWriter::new(&doc).write_to_vec().unwrap()))
            .unwrap()
            .read()
            .unwrap(),
    ];
    for roundtrip in roundtrips {
        for (_, expected) in key_points {
            assert!(roundtrip.objects.values().any(|object| {
                matches!(object, ObjectType::DynamicBlock(object) if matches!(&object.data, DynamicBlockData::MoveAction(action) if [action.connections[0].name.as_str(), action.connections[1].name.as_str()] == expected))
            }));
        }
    }
}

#[test]
fn xy_box_set_actions_apply_their_key_point_axis_deltas() {
    for kind in [Kind::Move, Kind::Stretch] {
        for (key_point, expected_delta) in [
            (XyKeyPoint::Base, DVec3::ZERO),
            (XyKeyPoint::X, DVec3::new(3., 0., 0.)),
            (XyKeyPoint::Y, DVec3::new(0., 5., 0.)),
            (XyKeyPoint::End, DVec3::new(3., 5., 0.)),
        ] {
            let (mut doc, def, targets) = fixture();
            let parameter = distance::create(
                &mut doc,
                def,
                distance::Kind::XY,
                Vector3::ZERO,
                Vector3::new(10., 10., 0.),
                Vector3::new(5., 5., 0.),
            )
            .unwrap();
            create_with_frame_points(
                &mut doc,
                def,
                kind,
                parameter,
                Some(key_point),
                &[targets[0]],
                ActionPlace {
                    location: DVec3::ZERO,
                    frame: (kind == Kind::Stretch)
                        .then_some([DVec3::new(0.5, -1., 0.), DVec3::new(2.5, 1., 0.)])
                        .as_ref()
                        .map(|points| points.as_slice()),
                    array_offsets: None,
                },
            )
            .unwrap();
            let baseline = doc.clone();
            evaluate(
                &mut doc,
                &baseline,
                def,
                parameter,
                DVec3::new(13., 15., 0.),
            )
            .unwrap();
            assert_eq!(
                start(&doc, targets[0]),
                Vector3::new(1. + expected_delta.x, expected_delta.y, 0.),
                "key point {key_point:?}"
            );
        }
    }
}

fn start(doc: &Document, h: Handle) -> Vector3 {
    let EntityType::Line(l) = doc.get_entity(h).unwrap() else {
        panic!()
    };
    l.start
}

fn instance_line(doc: &Document, insert: Handle) -> Vector3 {
    let EntityType::Insert(i) = doc.get_entity(insert).unwrap() else {
        panic!()
    };
    start(
        doc,
        doc.block_records.get(&i.block_name).unwrap().entity_handles[0],
    )
}

#[test]
fn rotate_after_move_uses_the_carried_center() {
    use super::super::block_orientation_parameter::Kind as O;
    let (mut doc, def, handles) = fixture();
    let angle = orientation(&mut doc, def, O::Rotation);
    let position = point::create(&mut doc, def, Vector3::ZERO, Vector3::UNIT_X).unwrap();
    create(
        &mut doc,
        def,
        Kind::Move,
        position,
        &[handles[0], angle],
        DVec3::ZERO,
    )
    .unwrap();
    create(
        &mut doc,
        def,
        Kind::Move,
        position,
        &[handles[1], angle],
        DVec3::ZERO,
    )
    .unwrap();
    create(
        &mut doc,
        def,
        Kind::Rotate,
        angle,
        &[handles[0]],
        DVec3::ZERO,
    )
    .unwrap();
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    let center = DVec3::new(2., 1., 0.);
    let moved = instance::evaluate_value(&doc, insert, position, Value::Point(center))
        .unwrap()
        .unwrap();
    let rotation = all_parameters(&moved, def)
        .into_iter()
        .find(|p| p.handle == angle)
        .unwrap();
    assert_eq!(instance::frame(&moved, insert, &rotation).unwrap().base, center);
    let rotated =
        instance::evaluate_value(&moved, insert, angle, Value::Point(center + DVec3::Y * 10.))
            .unwrap()
            .unwrap();
    assert!(v(instance_line(&rotated, insert)).distance(center + DVec3::Y) < 1e-8);
}

#[test]
fn block_actions_saved_xy_polar_cache_metadata_and_rejections() {
    for kind in [distance::Kind::XY, distance::Kind::Polar] {
        let (mut doc, def, handles) = fixture();
        let p = distance::create(
            &mut doc,
            def,
            kind,
            Vector3::new(2., 3., 0.),
            Vector3::new(12., 13., 0.),
            Vector3::new(5., 6., 0.),
        )
        .unwrap();
        create(&mut doc, def, Kind::Move, p, &[handles[0]], DVec3::ZERO).unwrap();
        let a = doc
            .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
                "ACTIONS",
                Vector3::ZERO,
            ))))
            .unwrap();
        let original = doc.clone();
        let mut doc = instance::evaluate(&doc, a, p, DVec3::new(20., 18., 0.))
            .unwrap()
            .unwrap();
        assert_eq!(instance_line(&doc, a), Vector3::new(9., 5., 0.));
        let parameter = parameters(&doc, def, Kind::Move).remove(0);
        assert_eq!(
            instance::current(&doc, a, &parameter).unwrap(),
            DVec3::new(20., 18., 0.)
        );
        let r = doc
            .objects
            .values_mut()
            .find_map(|o| match o {
                ObjectType::XRecord(r) => Some(r),
                _ => None,
            })
            .unwrap();
        r.entries.push(document::objects::XRecordEntry::string(
            1,
            "retain opaque metadata",
        ));
        doc = instance::evaluate(&doc, a, p, DVec3::new(22., 21., 0.))
            .unwrap()
            .unwrap();
        assert!(doc.objects.values().any(|o|matches!(o,ObjectType::XRecord(r) if r.entries.iter().any(|e|e.value.as_string()==Some("retain opaque metadata")))));
        let reopened = DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
            .read()
            .unwrap();
        assert_eq!(
            instance::current(&reopened, a, &parameter).unwrap(),
            DVec3::new(22., 21., 0.)
        );
        assert_eq!(start(&reopened, handles[0]), start(&original, handles[0]));
        assert!(instance::evaluate(&doc, a, p, DVec3::splat(f64::NAN)).is_err());
        let mut invalid = doc.clone();
        let EntityType::Insert(i) = invalid.get_entity_mut(a).unwrap() else {
            panic!()
        };
        i.set_x_scale(2.);
        assert!(instance::definition(&invalid, a).is_none());
        assert!(instance::evaluate(&invalid, a, p, DVec3::ONE).is_err());
    }
}

#[test]
fn block_actions_saved_references_independent_absolute_and_roundtrip() {
    let (mut doc, def, handles) = fixture();
    let p = linear(&mut doc, def);
    let q = point::create(&mut doc, def, Vector3::ZERO, Vector3::UNIT_Y).unwrap();
    create(&mut doc, def, Kind::Scale, p, &[handles[1]], DVec3::ZERO).unwrap();
    create(&mut doc, def, Kind::Move, q, &[handles[0]], DVec3::ZERO).unwrap();
    let a = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    let b = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::new(30., 0., 0.),
        ))))
        .unwrap();
    let original = doc.clone();
    doc = instance::evaluate(&doc, a, q, DVec3::new(3., 4., 0.))
        .unwrap()
        .unwrap();
    doc = instance::evaluate(&doc, a, p, DVec3::new(20., 7., 0.))
        .unwrap()
        .unwrap();
    assert_eq!(instance_line(&doc, a), Vector3::new(4., 4., 0.));
    assert_eq!(instance_line(&doc, b), Vector3::UNIT_X);
    for h in &handles {
        assert_eq!(doc.get_entity(*h), original.get_entity(*h));
    }
    for (h, o) in &original.objects {
        assert_eq!(doc.objects.get(h), Some(o));
    }
    let mut saved = vec![doc.clone()];
    saved.push(
        DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
            .read()
            .unwrap(),
    );
    saved.push(
        DxfReader::from_reader(Cursor::new(DxfWriter::new(&doc).write_to_vec().unwrap()))
            .unwrap()
            .read()
            .unwrap(),
    );
    for doc in saved {
        let parameter = parameters(&doc, def, Kind::Move)
            .into_iter()
            .find(|x| x.handle == p)
            .unwrap();
        assert_eq!(
            instance::current(&doc, a, &parameter).unwrap(),
            DVec3::new(20., 0., 0.)
        );
        let props = doc.dynamic_block_properties(def, Some(a)).unwrap();
        assert!(props
            .iter()
            .any(|x| x.parameter_handle == p && x.value == BlockEvalValue::Real(20.)));
        assert!(instance::evaluate(&doc, a, p, DVec3::new(20., 0., 0.))
            .unwrap()
            .is_none());
        let next = instance::evaluate(&doc, a, q, DVec3::new(-2., 1., 0.))
            .unwrap()
            .unwrap();
        assert_eq!(instance_line(&next, a), Vector3::new(-1., 1., 0.));
        let EntityType::Insert(i) = next.get_entity(a).unwrap() else {
            panic!()
        };
        let EntityType::Circle(c) = next
            .get_entity(
                next.block_records
                    .get(&i.block_name)
                    .unwrap()
                    .entity_handles[1],
            )
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(c.radius, 4.);
        assert_eq!(instance_line(&next, b), Vector3::UNIT_X);
        let resaved = DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&next).unwrap()))
            .read()
            .unwrap();
        assert_eq!(instance_line(&resaved, a), Vector3::new(-1., 1., 0.));
        let point = parameters(&resaved, def, Kind::Move)
            .into_iter()
            .find(|x| x.handle == q)
            .unwrap();
        assert_eq!(
            instance::current(&resaved, a, &point).unwrap(),
            DVec3::new(-2., 1., 0.)
        );
        // A copied reference may share its evaluated block, but must isolate on edit.
        let mut scene = Scene::new();
        scene.session.document = next.clone();
        let c = scene.copy_entities(
            &[a],
            &crate::entities::transform::EntityTransform::Translate(DVec3::new(40., 0., 0.)),
        )[0];
        let copy = instance::evaluate(&scene.session.document, c, q, DVec3::new(7., 8., 0.))
            .unwrap()
            .unwrap();
        assert_eq!(instance_line(&copy, c), Vector3::new(8., 8., 0.));
        assert_eq!(instance_line(&copy, a), Vector3::new(-1., 1., 0.));
        assert_eq!(
            instance::current(&copy, c, &parameter).unwrap(),
            DVec3::new(20., 0., 0.)
        );
        let reset = instance::evaluate(&next, a, q, DVec3::ZERO)
            .unwrap()
            .unwrap();
        assert_eq!(instance_line(&reset, a), Vector3::UNIT_X);
    }
}
#[test]
fn block_actions_native_bindings_roundtrip_and_append_preserves_neighbors() {
    let (mut doc, def, handles) = fixture();
    let p = linear(&mut doc, def);
    for kind in [Kind::Move, Kind::Scale] {
        create(
            &mut doc,
            def,
            kind,
            p,
            &[handles[0]],
            DVec3::new(3., 4., 0.),
        )
        .unwrap();
    }
    let graph = authoring::graph(&doc, def).unwrap().unwrap();
    let ObjectType::DynamicBlock(o) = &doc.objects[&graph] else {
        panic!()
    };
    let DynamicBlockData::EvaluationGraph(g) = &o.data else {
        panic!()
    };
    assert!(g
        .nodes
        .iter()
        .all(|n| authoring::graph::valid_lists(g, n.id)));
    let dwg = DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
        .read()
        .unwrap();
    let dxf = DxfReader::from_reader(Cursor::new(DxfWriter::new(&doc).write_to_vec().unwrap()))
        .unwrap()
        .read()
        .unwrap();
    for saved in [dwg, dxf] {
        assert_eq!(actions(&saved, def).len(), 2);
        for (h, _, _, _) in actions(&doc, def) {
            assert_eq!(saved.objects[&h], doc.objects[&h]);
        }
        let mut test = saved.clone();
        assert!(evaluate(&mut test, &saved, def, p, DVec3::new(20., 5., 0.)).unwrap());
        assert_eq!(start(&test, handles[0]), Vector3::new(22., 0., 0.));
        assert_eq!(test.get_entity(handles[1]), saved.get_entity(handles[1]));
    }
}
#[test]
fn block_actions_point_move_is_absolute_reversible_and_leaves_unselected_objects() {
    let (mut doc, def, handles) = fixture();
    let p = point::create(
        &mut doc,
        def,
        Vector3::new(2., 3., 0.),
        Vector3::new(5., 6., 0.),
    )
    .unwrap();
    create(&mut doc, def, Kind::Move, p, &[handles[0]], DVec3::ZERO).unwrap();
    let baseline = doc.clone();
    for _ in 0..8 {
        assert!(evaluate(&mut doc, &baseline, def, p, DVec3::new(12., -7., 0.)).unwrap());
        assert_eq!(start(&doc, handles[0]), Vector3::new(11., -10., 0.));
        assert!(!evaluate(&mut doc, &baseline, def, p, DVec3::new(12., -7., 0.)).unwrap());
        assert!(evaluate(&mut doc, &baseline, def, p, DVec3::new(2., 3., 0.)).unwrap());
        assert_eq!(start(&doc, handles[0]), start(&baseline, handles[0]));
    }
    assert_eq!(doc.get_entity(handles[1]), baseline.get_entity(handles[1]));
}
#[test]
fn block_actions_scale_uses_distance_ratio_and_parameter_base() {
    let (mut doc, def, handles) = fixture();
    let p = distance::create(
        &mut doc,
        def,
        distance::Kind::Polar,
        Vector3::new(4., 3., 0.),
        Vector3::new(14., 3., 0.),
        Vector3::new(9., 5., 0.),
    )
    .unwrap();
    create(&mut doc, def, Kind::Scale, p, &[handles[1]], DVec3::ZERO).unwrap();
    let baseline = doc.clone();
    evaluate(&mut doc, &baseline, def, p, DVec3::new(4., 23., 0.)).unwrap();
    let EntityType::Circle(c) = doc.get_entity(handles[1]).unwrap() else {
        panic!()
    };
    assert_eq!(c.center, Vector3::new(4., 3., 0.));
    assert_eq!(c.radius, 4.);
    let before = doc.clone();
    assert!(evaluate(&mut doc, &baseline, def, p, DVec3::new(4., 3., 0.)).is_err());
    assert_eq!(doc, before);
}
#[test]
fn block_reset_restores_values_geometry_and_table_state_without_changing_other_references() {
    let (mut doc, def, targets) = fixture();
    let parameter = linear(&mut doc, def);
    create(
        &mut doc,
        def,
        Kind::Move,
        parameter,
        &targets[..1],
        DVec3::ZERO,
    )
    .unwrap();
    let columns = super::super::block_properties_table::columns(&doc, def);
    super::super::block_properties_table::apply(
        &mut doc,
        def,
        &columns,
        &[vec![10.], vec![20.]],
        false,
    )
    .unwrap();
    let a = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    let b = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::new(30., 0., 0.),
        ))))
        .unwrap();
    assert!(instance::reset(&doc, a).unwrap().is_none());
    let baseline = doc.clone();
    doc = instance::evaluate_table_row(&doc, a, &columns, 1)
        .unwrap()
        .unwrap();
    doc = instance::evaluate(&doc, b, parameter, DVec3::new(15., 0., 0.))
        .unwrap()
        .unwrap();
    assert_eq!(instance_line(&doc, a), Vector3::new(11., 0., 0.));
    let reset = instance::reset(&doc, a).unwrap().unwrap();
    assert_eq!(instance_line(&reset, a), Vector3::UNIT_X);
    assert_eq!(instance_line(&reset, b), Vector3::new(6., 0., 0.));
    assert_eq!(
        reset.get_entity(targets[0]),
        baseline.get_entity(targets[0])
    );
    let p = parameters(&reset, def, Kind::Move).remove(0);
    assert_eq!(instance::current(&reset, a, &p).unwrap(), p.end);
    assert!(!reset
        .objects
        .values()
        .any(|object| matches!(object, ObjectType::Dictionary(dictionary)
        if dictionary.entries.iter().any(|(name, _)| name == "ACAD_ENHANCEDBLOCKHISTORY"))));
    assert!(instance::reset(&reset, a).unwrap().is_none());
    for saved in [
        DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&reset).unwrap()))
            .read()
            .unwrap(),
        DxfReader::from_reader(Cursor::new(DxfWriter::new(&reset).write_to_vec().unwrap()))
            .unwrap()
            .read()
            .unwrap(),
    ] {
        assert_eq!(instance_line(&saved, a), Vector3::UNIT_X);
        assert_eq!(instance_line(&saved, b), Vector3::new(6., 0., 0.));
        assert_eq!(instance::current(&saved, a, &p).unwrap(), p.end);
    }
}

#[test]
fn block_actions_reject_invalid_selection_binding_and_nonfinite_without_mutation() {
    let (mut doc, def, handles) = fixture();
    let p = linear(&mut doc, def);
    let before = doc.clone();
    for (parameter, targets, location) in [
        (Handle::NULL, vec![handles[0]], DVec3::ZERO),
        (p, vec![], DVec3::ZERO),
        (p, vec![Handle::new(0xff_ff_ff)], DVec3::ZERO),
        (p, vec![handles[0]], DVec3::splat(f64::NAN)),
    ] {
        assert!(create(&mut doc, def, Kind::Move, parameter, &targets, location).is_err());
        assert_eq!(doc, before);
    }
    let action = create(&mut doc, def, Kind::Move, p, &[handles[0]], DVec3::ZERO).unwrap();
    let baseline = doc.clone();
    assert!(evaluate(&mut doc, &baseline, def, p, DVec3::splat(f64::NAN)).is_err());
    assert_eq!(doc, baseline);
    let mut restricted = doc.clone();
    let ObjectType::DynamicBlock(object) = restricted.objects.get_mut(&p).unwrap() else {
        panic!()
    };
    let DynamicBlockData::LinearParameter(parameter) = &mut object.data else {
        panic!()
    };
    parameter.value_set.maximum = 15.;
    parameter.value_set.flags |= 2;
    let restricted_baseline = restricted.clone();
    assert!(evaluate(
        &mut restricted,
        &restricted_baseline,
        def,
        p,
        DVec3::new(20., 0., 0.)
    )
    .unwrap());
    assert_eq!(start(&restricted, handles[0]), Vector3::new(6., 0., 0.));
    let constrained = parameters(&restricted_baseline, def, Kind::Move).remove(0);
    assert_eq!(current(&restricted, &constrained), DVec3::new(15., 0., 0.));
    let ObjectType::DynamicBlock(o) = doc.objects.get_mut(&action).unwrap() else {
        panic!()
    };
    let DynamicBlockData::MoveAction(m) = &mut o.data else {
        panic!()
    };
    m.offsets.distance_multiplier = f64::INFINITY;
    let baseline = doc.clone();
    assert!(evaluate(&mut doc, &baseline, def, p, DVec3::new(15., 0., 0.)).is_err());
    assert_eq!(doc, baseline);
}
#[test]
fn block_actions_reframe_moves_markers_and_retains_targets_and_connections() {
    let (mut doc, def, handles) = fixture();
    let p = linear(&mut doc, def);
    let h = create(
        &mut doc,
        def,
        Kind::Scale,
        p,
        &[handles[0]],
        DVec3::new(3., 4., 0.),
    )
    .unwrap();
    let before = doc.objects[&h].clone();
    let t = Transform::from_translation(Vector3::new(-2., -3., 0.));
    assert_eq!(reframe(&mut doc, def, &t), 1);
    let ObjectType::DynamicBlock(o) = &doc.objects[&h] else {
        panic!()
    };
    let DynamicBlockData::ScaleAction(s) = &o.data else {
        panic!()
    };
    assert_eq!(s.action.action.display_location, Vector3::new(1., 1., 0.));
    let ObjectType::DynamicBlock(o) = before else {
        panic!()
    };
    let DynamicBlockData::ScaleAction(b) = o.data else {
        panic!()
    };
    assert_eq!(s.action.action.dependencies, b.action.action.dependencies);
    assert_eq!(s.connections, b.connections);
}

fn stretch_fixture() -> (Document, Handle, Vec<Handle>, Handle, Handle) {
    let mut scene = Scene::new();
    let mut poly = document::entities::LwPolyline::from_points(vec![
        document::types::Vector2::new(0., 1.),
        document::types::Vector2::new(10., 1.),
        document::types::Vector2::new(10., 3.),
        document::types::Vector2::new(0., 3.),
    ]);
    poly.is_closed = true;
    poly.vertices[0].bulge = 0.2;
    scene.define_block_raw(
        "STRETCH",
        Vector3::ZERO,
        vec![
            EntityType::Line(document::entities::Line::from_points(
                Vector3::ZERO,
                Vector3::new(10., 0., 0.),
            )),
            EntityType::LwPolyline(poly),
            EntityType::Line(document::entities::Line::from_points(
                Vector3::new(20., 0., 0.),
                Vector3::new(21., 0., 0.),
            )),
        ],
    );
    let br = scene.session.document.block_records.get("STRETCH").unwrap();
    let (def, handles) = (br.handle, br.entity_handles.clone());
    let mut doc = scene.session.document;
    let p = linear(&mut doc, def);
    let action = create_with_frame(
        &mut doc,
        def,
        Kind::Stretch,
        p,
        &handles,
        DVec3::new(5., 4., 0.),
        Some([DVec3::new(9., -1., 0.), DVec3::new(11., 4., 0.)]),
    )
    .unwrap();
    (doc, def, handles, p, action)
}

fn polar_stretch_fixture() -> (Document, Handle, Vec<Handle>, Handle, Handle) {
    let mut scene = Scene::new();
    scene.define_block_raw(
        "POLAR_STRETCH",
        Vector3::ZERO,
        vec![EntityType::Line(document::entities::Line::from_points(
            Vector3::UNIT_X,
            Vector3::new(2., 0., 0.),
        ))],
    );
    let record = scene.session.document.block_records.get("POLAR_STRETCH").unwrap();
    let (definition, targets) = (record.handle, record.entity_handles.clone());
    let mut doc = scene.session.document;
    let parameter = distance::create(
        &mut doc,
        definition,
        distance::Kind::Polar,
        Vector3::ZERO,
        Vector3::new(10., 0., 0.),
        Vector3::new(5., 2., 0.),
    )
    .unwrap();
    let action = create_with_frame(
        &mut doc,
        definition,
        Kind::PolarStretch,
        parameter,
        &[targets[0]],
        DVec3::ZERO,
        Some([DVec3::new(0.5, -0.5, 0.), DVec3::new(1.5, 0.5, 0.)]),
    )
    .unwrap();
    (doc, definition, targets, parameter, action)
}

#[test]
fn block_actions_retarget_preserves_identity_and_native_roundtrip() {
    for kind in [Kind::Move, Kind::Scale, Kind::Rotate, Kind::Flip] {
        let (mut doc, def, targets) = fixture();
        let p = match kind {
            Kind::Rotate => orientation(
                &mut doc,
                def,
                super::super::block_orientation_parameter::Kind::Rotation,
            ),
            Kind::Flip => orientation(
                &mut doc,
                def,
                super::super::block_orientation_parameter::Kind::Flip,
            ),
            _ => linear(&mut doc, def),
        };
        let a = create(
            &mut doc,
            def,
            kind,
            p,
            &targets[..1],
            DVec3::new(3., 4., 0.),
        )
        .unwrap();
        let graph = authoring::graph(&doc, def).unwrap().unwrap();
        let graph_before = doc.objects[&graph].clone();
        assert!(retarget(&mut doc, def, a, &targets[1..], None).unwrap());
        assert_eq!(doc.objects[&graph], graph_before);
        let (_, action, k, _) = actions(&doc, def)
            .into_iter()
            .find(|(h, _, _, _)| *h == a)
            .unwrap();
        assert_eq!(k, kind);
        assert_eq!(action.dependencies, targets[1..]);
        assert_eq!(action.display_location, Vector3::new(3., 4., 0.));
        assert!(!retarget(&mut doc, def, a, &targets[1..], None).unwrap());
        let before = doc.clone();
        assert!(retarget(&mut doc, def, a, &[], None).is_err());
        assert!(retarget(&mut doc, def, a, &[Handle::new(999999)], None).is_err());
        assert_eq!(doc, before);
        for saved in [
            DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
                .read()
                .unwrap(),
            DxfReader::from_reader(Cursor::new(DxfWriter::new(&doc).write_to_vec().unwrap()))
                .unwrap()
                .read()
                .unwrap(),
        ] {
            assert_eq!(saved.objects[&a], doc.objects[&a]);
        }
    }
}

#[test]
fn block_actions_retarget_stretch_retains_vertices_and_replaces_frame() {
    let (mut doc, def, targets, p, a) = stretch_fixture();
    // Removing members must retain the old vertex bindings of retained members.
    retarget(&mut doc, def, a, &targets[..1], None).unwrap();
    let EntityType::Line(line) = doc.get_entity_mut(targets[0]).unwrap() else {
        panic!()
    };
    line.end.x = 20.; // Now outside the old frame; retained binding must not change.
    retarget(&mut doc, def, a, &targets[..2], None).unwrap();
    let baseline = doc.clone();
    evaluate(&mut doc, &baseline, def, p, DVec3::new(12., 0., 0.)).unwrap();
    let EntityType::Line(line) = doc.get_entity(targets[0]).unwrap() else {
        panic!()
    };
    assert_eq!(line.start, Vector3::ZERO);
    assert_eq!(line.end.x, 22.);
    let mut doc = baseline;
    retarget(
        &mut doc,
        def,
        a,
        &targets[..2],
        Some([DVec3::new(-1., -1., 0.), DVec3::new(1., 4., 0.)]),
    )
    .unwrap();
    let baseline = doc.clone();
    evaluate(&mut doc, &baseline, def, p, DVec3::new(12., 0., 0.)).unwrap();
    let EntityType::Line(line) = doc.get_entity(targets[0]).unwrap() else {
        panic!()
    };
    assert_eq!(line.start.x, 2.);
    assert_eq!(line.end.x, 20.);
    let saved = DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&baseline).unwrap()))
        .read()
        .unwrap();
    assert_eq!(saved.objects[&a], baseline.objects[&a]);
    let mut polygon = baseline.clone();
    reframe(
        &mut polygon,
        def,
        &Transform::from_translation(Vector3::ZERO),
    );
    retarget(&mut polygon, def, a, &targets, None).unwrap();
    assert_eq!(frame_outline(&polygon, a).len(), 4);
}

#[test]
fn block_actions_retarget_refresh_resets_old_targets_and_keeps_each_reference_value() {
    let (mut doc, def, targets) = fixture();
    let p = linear(&mut doc, def);
    let a = create(&mut doc, def, Kind::Move, p, &targets[..1], DVec3::ZERO).unwrap();
    let first = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    let second = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::new(40., 0., 0.),
        ))))
        .unwrap();
    doc = instance::evaluate(&doc, first, p, DVec3::new(18., 0., 0.))
        .unwrap()
        .unwrap();
    doc = instance::evaluate(&doc, second, p, DVec3::new(22., 0., 0.))
        .unwrap()
        .unwrap();
    let mut scene = Scene::new();
    scene.session.document = doc;
    let copied = scene.copy_entities(
        &[first],
        &crate::entities::transform::EntityTransform::Translate(DVec3::new(80., 0., 0.)),
    )[0];
    let mut doc = scene.session.document;
    let original_line = doc.get_entity(targets[0]).unwrap().clone();
    retarget(&mut doc, def, a, &targets[1..], None).unwrap();
    let doc = instance::refresh(&doc, def).unwrap();
    for (reference, delta) in [(first, 8.), (second, 12.), (copied, 8.)] {
        let EntityType::Insert(i) = doc.get_entity(reference).unwrap() else {
            panic!()
        };
        let members = &doc.block_records.get(&i.block_name).unwrap().entity_handles;
        assert_eq!(start(&doc, members[0]), Vector3::UNIT_X);
        let EntityType::Circle(circle) = doc.get_entity(members[1]).unwrap() else {
            panic!()
        };
        assert_eq!(circle.center, Vector3::new(4. + delta, 3., 0.));
        assert_eq!(
            instance::current(&doc, reference, &parameters(&doc, def, Kind::Move)[0]).unwrap(),
            DVec3::new(10. + delta, 0., 0.)
        );
    }
    assert_eq!(doc.get_entity(targets[0]).unwrap(), &original_line);
    // Re-evaluating a reference at a different value also resets removed targets.
    let changed = instance::evaluate(&doc, first, p, DVec3::new(14., 0., 0.))
        .unwrap()
        .unwrap();
    assert_eq!(instance_line(&changed, first), Vector3::UNIT_X);
}

#[test]
fn block_actions_retarget_stretch_can_remove_stale_binding_or_replace_it() {
    let (mut doc, def, targets, _, a) = stretch_fixture();
    let ObjectType::DynamicBlock(o) = doc.objects.get_mut(&a).unwrap() else {
        panic!()
    };
    let DynamicBlockData::StretchAction(action) = &mut o.data else {
        panic!()
    };
    action.handles[0].indexes = vec![99];
    let mut replace = doc.clone();
    retarget(&mut doc, def, a, &targets[1..], None).unwrap();
    retarget(
        &mut replace,
        def,
        a,
        &targets,
        Some([DVec3::new(9., -1., 0.), DVec3::new(11., 4., 0.)]),
    )
    .unwrap();
    let ObjectType::DynamicBlock(o) = &replace.objects[&a] else {
        panic!()
    };
    let DynamicBlockData::StretchAction(action) = &o.data else {
        panic!()
    };
    assert_eq!(action.handles[0].indexes, vec![1]);
}

#[test]
fn block_actions_stretch_duplicate_target_picks_create_one_binding() {
    let (mut doc, def, targets, p, _) = stretch_fixture();
    let a = create_with_frame(
        &mut doc,
        def,
        Kind::Stretch,
        p,
        &[targets[0], targets[0]],
        DVec3::ZERO,
        Some([DVec3::new(9., -1., 0.), DVec3::new(11., 4., 0.)]),
    )
    .unwrap();
    let ObjectType::DynamicBlock(o) = &doc.objects[&a] else {
        panic!()
    };
    let DynamicBlockData::StretchAction(action) = &o.data else {
        panic!()
    };
    assert_eq!(action.action.dependencies, vec![targets[0]]);
    assert_eq!(action.handles.len(), 1);
    let baseline = doc.clone();
    assert!(evaluate(&mut doc, &baseline, def, p, DVec3::new(12., 0., 0.)).unwrap());
}

#[test]
fn block_actions_topology_identity_reorder_add_delete_type_and_native_roundtrip() {
    let (mut doc, def, targets) = fixture();
    let p = linear(&mut doc, def);
    create(&mut doc, def, Kind::Move, p, &targets[..1], DVec3::ZERO).unwrap();
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    doc = instance::evaluate(&doc, insert, p, DVec3::new(12., 0., 0.))
        .unwrap()
        .unwrap();
    let before = doc.clone();
    let EntityType::Insert(i) = doc.get_entity(insert).unwrap() else {
        panic!()
    };
    let old = doc
        .block_records
        .get(&i.block_name)
        .unwrap()
        .entity_handles
        .clone();
    let old_id = authoring::element_id(doc.get_entity(targets[1]).unwrap()).unwrap();
    doc.remove_entity(targets[1]);
    doc.block_records
        .get_mut("ACTIONS")
        .unwrap()
        .entity_handles
        .retain(|h| *h != targets[1]);
    let mut line =
        document::entities::Line::from_points(Vector3::new(20., 0., 0.), Vector3::new(21., 0., 0.));
    line.common.owner_handle = def;
    let new = doc.add_entity(EntityType::Line(line)).unwrap();
    authoring::tag_members(&mut doc, def);
    assert!(authoring::element_id(doc.get_entity(new).unwrap()).unwrap() > old_id);
    doc.block_records
        .get_mut("ACTIONS")
        .unwrap()
        .entity_handles
        .reverse();
    let doc = instance::refresh_after_edit(&doc, &before, def).unwrap();
    let EntityType::Insert(i) = doc.get_entity(insert).unwrap() else {
        panic!()
    };
    let members = &doc.block_records.get(&i.block_name).unwrap().entity_handles;
    assert_eq!(
        members[1], old[0],
        "surviving member keeps identity despite reordering"
    );
    assert_eq!(start(&doc, members[0]), Vector3::new(20., 0., 0.));
    assert_eq!(start(&doc, members[1]), Vector3::new(3., 0., 0.));
    assert!(doc.get_entity(old[1]).is_none());
    let mut changed = doc.clone();
    let mut circle = document::entities::Circle::from_center_radius(Vector3::new(6., 6., 0.), 1.);
    circle.common = changed.get_entity(new).unwrap().common().clone();
    *changed.get_entity_mut(new).unwrap() = EntityType::Circle(circle);
    let changed = instance::refresh_after_edit(&changed, &doc, def).unwrap();
    for saved in [
        DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&changed).unwrap()))
            .read()
            .unwrap(),
        DxfReader::from_reader(Cursor::new(
            DxfWriter::new(&changed).write_to_vec().unwrap(),
        ))
        .unwrap()
        .read()
        .unwrap(),
    ] {
        let EntityType::Insert(i) = saved.get_entity(insert).unwrap() else {
            panic!()
        };
        let members = &saved
            .block_records
            .get(&i.block_name)
            .unwrap()
            .entity_handles;
        assert!(matches!(
            saved.get_entity(members[0]),
            Some(EntityType::Circle(_))
        ));
        assert_eq!(start(&saved, members[1]), Vector3::new(3., 0., 0.));
    }
}

#[test]
fn block_actions_topology_copy_tags_and_extension_dictionary_do_not_share() {
    use document::objects::XRecord;
    let (mut doc, def, targets) = fixture();
    let p = linear(&mut doc, def);
    create(&mut doc, def, Kind::Move, p, &targets[..1], DVec3::ZERO).unwrap();
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    doc = instance::evaluate(&doc, insert, p, DVec3::new(12., 0., 0.))
        .unwrap()
        .unwrap();
    let mut duplicate = doc.get_entity(targets[0]).unwrap().clone();
    duplicate.common_mut().handle = Handle::NULL;
    let new = doc.add_entity(duplicate).unwrap();
    let original_id = authoring::element_id(doc.get_entity(targets[0]).unwrap());
    doc.block_records
        .get_mut("ACTIONS")
        .unwrap()
        .entity_handles
        .rotate_right(1);
    authoring::tag_members(&mut doc, def);
    assert_eq!(
        authoring::element_id(doc.get_entity(targets[0]).unwrap()),
        original_id
    );
    assert_ne!(
        authoring::element_id(doc.get_entity(new).unwrap()),
        authoring::element_id(doc.get_entity(targets[0]).unwrap())
    );
    let root = doc.ensure_extension_dictionary(new);
    let handle = doc.allocate_handle();
    let record = XRecord {
        handle,
        owner: root,
        ..Default::default()
    };
    doc.objects.insert(handle, ObjectType::XRecord(record));
    let ObjectType::Dictionary(d) = doc.objects.get_mut(&root).unwrap() else {
        panic!()
    };
    d.add_entry("DATA", handle);
    let before = doc.clone();
    let refreshed = instance::refresh_after_edit(&doc, &before, def).unwrap();
    let EntityType::Insert(i) = refreshed.get_entity(insert).unwrap() else {
        panic!()
    };
    let new_id = authoring::element_id(refreshed.get_entity(new).unwrap());
    let target = *refreshed
        .block_records
        .get(&i.block_name)
        .unwrap()
        .entity_handles
        .iter()
        .find(|h| authoring::element_id(refreshed.get_entity(**h).unwrap()) == new_id)
        .unwrap();
    let cloned = refreshed
        .get_entity(target)
        .unwrap()
        .common()
        .xdictionary_handle
        .unwrap();
    assert_ne!(cloned, root);
    let ObjectType::Dictionary(d) = &refreshed.objects[&cloned] else {
        panic!()
    };
    assert_ne!(d.get("DATA"), Some(handle));
}

#[test]
fn block_actions_topology_preserves_visibility_choice_after_discriminator_deleted() {
    use crate::scene::block_visibility as visibility;
    let (mut doc, def, targets) = fixture();
    let p = linear(&mut doc, def);
    create(&mut doc, def, Kind::Move, p, &targets[..1], DVec3::ZERO).unwrap();
    let visibility = visibility::create(&mut doc, def, Vector3::ZERO).unwrap();
    visibility::add_state(&mut doc, visibility, "Alternate", 0).unwrap();
    visibility::set_visible(&mut doc, visibility, 1, &targets[1..], false);
    visibility::finish_editing(&mut doc, def);
    let first = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    let second = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::new(40., 0., 0.),
        ))))
        .unwrap();
    doc = instance::evaluate(&doc, first, p, DVec3::new(18., 0., 0.))
        .unwrap()
        .unwrap();
    doc = instance::evaluate(&doc, second, p, DVec3::new(12., 0., 0.))
        .unwrap()
        .unwrap();
    representation::apply_visibility(&mut doc, def, second, 1).unwrap();
    let before = doc.clone();
    doc.remove_entity(targets[1]);
    doc.block_records
        .get_mut("ACTIONS")
        .unwrap()
        .entity_handles
        .retain(|h| *h != targets[1]);
    let mut entity =
        document::entities::Line::from_points(Vector3::new(20., 0., 0.), Vector3::new(21., 0., 0.));
    entity.common.owner_handle = def;
    let new = doc.add_entity(EntityType::Line(entity)).unwrap();
    visibility::set_visible(&mut doc, visibility, 0, &[new], false);
    visibility::finish_editing(&mut doc, def);
    let refreshed = instance::refresh_after_edit(&doc, &before, def).unwrap();
    for (insert, hidden, start_x) in [(first, true, 9.), (second, false, 3.)] {
        let EntityType::Insert(i) = refreshed.get_entity(insert).unwrap() else {
            panic!()
        };
        let members = &refreshed
            .block_records
            .get(&i.block_name)
            .unwrap()
            .entity_handles;
        assert_eq!(members.len(), 2);
        assert_eq!(start(&refreshed, members[0]).x, start_x);
        assert_eq!(
            refreshed.get_entity(members[1]).unwrap().common().invisible,
            hidden
        );
    }
}

#[test]
fn block_actions_topology_nested_insert_attribute_handles_remain_independent() {
    let (mut doc, def, targets) = fixture();
    let p = linear(&mut doc, def);
    create(&mut doc, def, Kind::Move, p, &targets[..1], DVec3::ZERO).unwrap();
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    doc = instance::evaluate(&doc, insert, p, DVec3::new(12., 0., 0.))
        .unwrap()
        .unwrap();
    let mut scene = Scene::new();
    scene.session.document = doc;
    scene.define_block_raw(
        "CHILD",
        Vector3::ZERO,
        vec![EntityType::Line(document::entities::Line::from_points(
            Vector3::ZERO,
            Vector3::UNIT_Y,
        ))],
    );
    let mut child = document::entities::Insert::new("CHILD", Vector3::new(20., 0., 0.));
    child.common.owner_handle = def;
    let mut attribute = document::entities::AttributeEntity::new("TAG".into(), "value".into());
    attribute.common.handle = scene.session.document.allocate_handle();
    child.attributes.push(attribute);
    child.seqend_handle = Some(scene.session.document.allocate_handle());
    let source = scene
        .session.document
        .add_entity(EntityType::Insert(Box::new(child)))
        .unwrap();
    let before = scene.session.document.clone();
    let doc = instance::refresh_after_edit(&before, &before, def).unwrap();
    let doc = instance::refresh_after_edit(&doc, &doc, def).unwrap();
    let reopened = DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
        .read()
        .unwrap();
    let EntityType::Insert(parent) = reopened.get_entity(insert).unwrap() else {
        panic!()
    };
    let member = *reopened
        .block_records
        .get(&parent.block_name)
        .unwrap()
        .entity_handles
        .last()
        .unwrap();
    let EntityType::Insert(copied) = reopened.get_entity(member).unwrap() else {
        panic!()
    };
    let EntityType::Insert(original) = reopened.get_entity(source).unwrap() else {
        panic!()
    };
    assert_eq!(copied.attributes[0].value, "value");
    assert_ne!(
        copied.attributes[0].common.handle,
        original.attributes[0].common.handle
    );
    assert_eq!(copied.attributes[0].common.owner_handle, member);
    assert_ne!(copied.seqend_handle, original.seqend_handle);
}

#[test]
fn block_action_overrides_evaluate_and_roundtrip_without_accumulation() {
    for stretch in [false, true] {
        let (mut doc, def, targets, parameter, action) = if stretch {
            stretch_fixture()
        } else {
            let (mut doc, def, targets) = fixture();
            let parameter = linear(&mut doc, def);
            let action =
                create(&mut doc, def, Kind::Move, parameter, &targets, DVec3::ZERO).unwrap();
            (doc, def, targets, parameter, action)
        };
        assert!(options::set(&mut doc, def, action, 2., std::f64::consts::FRAC_PI_2).unwrap());
        assert!(!options::set(&mut doc, def, action, 2., std::f64::consts::FRAC_PI_2).unwrap());
        let before = doc.clone();
        for (multiplier, angle) in [(f64::NAN, 0.), (1., f64::INFINITY)] {
            assert!(options::set(&mut doc, def, action, multiplier, angle).is_err());
            assert_eq!(doc, before);
        }
        let record = doc.objects[&action].clone();
        let baseline = doc.clone();
        for distance in [15., 12., 10.] {
            evaluate(
                &mut doc,
                &baseline,
                def,
                parameter,
                DVec3::new(distance, 0., 0.),
            )
            .unwrap();
            let EntityType::Line(line) = doc.get_entity(targets[0]).unwrap() else {
                panic!()
            };
            let offset = (distance - 10.) * 2.;
            let (expected_start, expected_end) = if stretch {
                (Vector3::ZERO, Vector3::new(10., offset, 0.))
            } else {
                (Vector3::new(1., offset, 0.), Vector3::new(2., offset, 0.))
            };
            assert!((line.start - expected_start).length() < 1e-10);
            assert!((line.end - expected_end).length() < 1e-10);
            assert_eq!(doc.objects[&action], record);
        }
        for reopened in [
            DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&baseline).unwrap()))
                .read()
                .unwrap(),
            DxfReader::from_reader(Cursor::new(
                DxfWriter::new(&baseline).write_to_vec().unwrap(),
            ))
            .unwrap()
            .read()
            .unwrap(),
        ] {
            assert_eq!(reopened.objects[&action], record);
            let name = reopened
                .block_records
                .iter()
                .find(|r| r.handle == def)
                .unwrap()
                .name
                .clone();
            let mut source = reopened.clone();
            let reference = source
                .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
                    name,
                    Vector3::ZERO,
                ))))
                .unwrap();
            let changed =
                instance::evaluate(&source, reference, parameter, DVec3::new(15., 0., 0.))
                    .unwrap()
                    .unwrap();
            let EntityType::Insert(insert) = changed.get_entity(reference).unwrap() else {
                panic!()
            };
            let evaluated = changed
                .block_records
                .get(&insert.block_name)
                .unwrap()
                .entity_handles[0];
            let EntityType::Line(line) = changed.get_entity(evaluated).unwrap() else {
                panic!()
            };
            let expected = if stretch {
                Vector3::new(10., 10., 0.)
            } else {
                Vector3::new(2., 10., 0.)
            };
            assert!((line.end - expected).length() < 1e-10);
            assert_eq!(
                source.get_entity(targets[0]),
                reopened.get_entity(targets[0])
            );
        }
    }
}

#[test]
fn block_actions_independent_bases_evaluate_save_reset_and_isolate_references() {
    use crate::scene::block_authoring::edit::{self, Part};
    use crate::scene::block_orientation_parameter::Kind as O;
    for kind in [Kind::Rotate, Kind::Scale] {
        let (mut doc, def, targets) = fixture();
        let parameter = if kind == Kind::Rotate {
            orientation(&mut doc, def, O::Rotation)
        } else {
            linear(&mut doc, def)
        };
        let action = create(
            &mut doc,
            def,
            kind,
            parameter,
            &targets[..1],
            DVec3::new(7., 8., 0.),
        )
        .unwrap();
        assert!(
            options::set_base(&mut doc, def, action, false, Some(DVec3::new(3., 2., 0.))).unwrap()
        );
        let item = edit::items(&doc, def)
            .into_iter()
            .find(|item| item.handle == action)
            .unwrap();
        assert!(item.grips.contains(&(Part::Base, Vector3::new(3., 2., 0.))));
        // The pivot grip and the action display marker edit distinct native fields.
        edit::move_part(&mut doc, def, action, Part::Base, Vector3::new(4., 2., 0.)).unwrap();
        assert_eq!(
            options::base(&doc, action).unwrap().action.display_location,
            Vector3::new(7., 8., 0.)
        );
        edit::move_part(&mut doc, def, action, Part::Base, Vector3::new(3., 2., 0.)).unwrap();
        let before = doc.clone();
        for point in [DVec3::new(f64::INFINITY, 0., 0.), DVec3::new(3., 2., 1.)] {
            assert!(options::set_base(&mut doc, def, action, false, Some(point)).is_err());
            assert_eq!(doc, before);
        }
        assert!(options::set_base(&mut doc, Handle::NULL, action, false, None).is_err());
        let a = doc
            .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
                "ACTIONS",
                Vector3::ZERO,
            ))))
            .unwrap();
        let b = doc
            .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
                "ACTIONS",
                Vector3::new(30., 0., 0.),
            ))))
            .unwrap();
        let end = if kind == Kind::Rotate {
            DVec3::new(0., 10., 0.)
        } else {
            DVec3::new(20., 0., 0.)
        };
        let expected = if kind == Kind::Rotate {
            Vector3::new(5., 0., 0.)
        } else {
            Vector3::new(-1., -2., 0.)
        };
        doc = instance::evaluate(&doc, a, parameter, end)
            .unwrap()
            .unwrap();
        assert!(instance_line(&doc, a).distance(&expected) < 1e-8);
        for saved in [
            doc.clone(),
            DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
                .read()
                .unwrap(),
            DxfReader::from_reader(Cursor::new(DxfWriter::new(&doc).write_to_vec().unwrap()))
                .unwrap()
                .read()
                .unwrap(),
        ] {
            assert_eq!(options::base(&saved, action), options::base(&doc, action));
            assert!(instance_line(&saved, a).distance(&expected) < 1e-8);
            assert_eq!(instance_line(&saved, b), Vector3::UNIT_X);
            assert_eq!(start(&saved, targets[0]), Vector3::UNIT_X);
            let reset = instance::evaluate(&saved, a, parameter, DVec3::new(10., 0., 0.))
                .unwrap()
                .unwrap();
            assert!(instance_line(&reset, a).distance(&Vector3::UNIT_X) < 1e-8);
            let again = instance::evaluate(&reset, a, parameter, end)
                .unwrap()
                .unwrap();
            assert!(instance_line(&again, a).distance(&expected) < 1e-8);
            let mut dependent = saved.clone();
            options::set_base(&mut dependent, def, action, true, None).unwrap();
            let refreshed = instance::refresh(&dependent, def).unwrap();
            let expected_dependent = if kind == Kind::Rotate {
                Vector3::UNIT_Y
            } else {
                Vector3::new(2., 0., 0.)
            };
            assert!(instance_line(&refreshed, a).distance(&expected_dependent) < 1e-8);
        }
    }
}

#[test]
fn block_parameter_values_are_independent_of_display_grip_locations() {
    use crate::scene::block_orientation_parameter::Kind as O;
    for family in 0..5 {
        let (mut doc, def, targets) = fixture();
        let (parameter, kind, input) = match family {
            0 => (
                point::create(
                    &mut doc,
                    def,
                    Vector3::new(4., 3., 0.),
                    Vector3::new(5., 4., 0.),
                )
                .unwrap(),
                Kind::Move,
                DVec3::new(8., 5., 0.),
            ),
            1 => (linear(&mut doc, def), Kind::Move, DVec3::new(15., 0., 0.)),
            2 => (
                distance::create(
                    &mut doc,
                    def,
                    distance::Kind::Polar,
                    Vector3::ZERO,
                    Vector3::new(10., 0., 0.),
                    Vector3::new(5., 2., 0.),
                )
                .unwrap(),
                Kind::Move,
                DVec3::new(0., 15., 0.),
            ),
            3 => (
                distance::create(
                    &mut doc,
                    def,
                    distance::Kind::XY,
                    Vector3::ZERO,
                    Vector3::new(10., 10., 0.),
                    Vector3::new(5., 5., 0.),
                )
                .unwrap(),
                Kind::Move,
                DVec3::new(15., 20., 0.),
            ),
            _ => (
                orientation(&mut doc, def, O::Rotation),
                Kind::Rotate,
                DVec3::new(0., 10., 0.),
            ),
        };
        create(&mut doc, def, kind, parameter, &targets[..1], DVec3::ZERO).unwrap();
        let p = parameters(&doc, def, kind).remove(0);
        let ObjectType::DynamicBlock(object) = doc.objects.get_mut(&p.grip).unwrap() else {
            panic!()
        };
        match &mut object.data {
            DynamicBlockData::LinearGrip(g) => g.grip.location = Vector3::new(35., 42., 0.),
            DynamicBlockData::XYGrip(g)
            | DynamicBlockData::PolarGrip(g)
            | DynamicBlockData::RotationGrip(g) => g.location = Vector3::new(35., 42., 0.),
            _ => panic!(),
        }
        assert_eq!(current(&doc, &p), p.end);
        let baseline = doc.clone();
        evaluate(&mut doc, &baseline, def, parameter, input).unwrap();
        assert_eq!(doc.objects[&p.grip], baseline.objects[&p.grip]);
        assert!(current(&doc, &p).distance(input) < 1e-8);
        for saved in [
            DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
                .read()
                .unwrap(),
            DxfReader::from_reader(Cursor::new(DxfWriter::new(&doc).write_to_vec().unwrap()))
                .unwrap()
                .read()
                .unwrap(),
        ] {
            assert!(current(&saved, &p).distance(input) < 1e-8);
            assert_eq!(saved.objects[&p.grip], baseline.objects[&p.grip]);
        }
        let translation = Vector3::new(13., -4., 7.);
        let transform = Transform::from_translation(translation);
        let mut reframed = doc.clone();
        point::reframe(&mut reframed, def, &transform);
        distance::reframe(&mut reframed, def, &transform);
        crate::scene::block_orientation_parameter::reframe(&mut reframed, def, &transform);
        let moved = parameters(&reframed, def, kind).remove(0);
        assert!(current(&reframed, &moved).distance(input + v(translation)) < 1e-8);
        evaluate(&mut doc, &baseline, def, parameter, p.end).unwrap();
        assert!(start(&doc, targets[0]).distance(&Vector3::UNIT_X) < 1e-8);
    }
}

#[test]
fn block_parameters_without_grips_remain_evaluable_and_roundtrip() {
    use crate::scene::block_orientation_parameter::Kind as O;
    for flip in [false, true] {
        let (mut doc, def, targets) = fixture();
        let (parameter, kind) = if flip {
            (orientation(&mut doc, def, O::Flip), Kind::Flip)
        } else {
            (linear(&mut doc, def), Kind::Move)
        };
        let p = parameters(&doc, def, kind).remove(0);
        let graph_handle = authoring::graph(&doc, def).unwrap().unwrap();
        doc.objects.remove(&p.grip);
        let ObjectType::DynamicBlock(native) = doc.objects.get_mut(&parameter).unwrap() else {
            panic!()
        };
        match &mut native.data {
            DynamicBlockData::LinearParameter(p) => {
                p.parameter.property_states = [0; 4];
                p.parameter
                    .properties
                    .iter_mut()
                    .for_each(|property| property.connections.clear());
            }
            DynamicBlockData::FlipParameter(p) => {
                p.flags_96 = 0;
                p.parameter.property_states = [0; 4];
            }
            _ => panic!(),
        }
        if flip {
            let EntityType::Line(line) = doc.get_entity_mut(targets[0]).unwrap() else {
                panic!()
            };
            line.start = Vector3::UNIT_Y;
            line.end = Vector3::new(1., 1., 0.);
        }
        let ObjectType::DynamicBlock(object) = doc.objects.get_mut(&graph_handle).unwrap() else {
            panic!()
        };
        let DynamicBlockData::EvaluationGraph(graph) = &mut object.data else {
            panic!()
        };
        let node = graph
            .nodes
            .iter()
            .find(|node| node.expression == p.grip)
            .unwrap()
            .id;
        let removed = graph
            .edges
            .iter()
            .filter(|edge| edge.source_node == node || edge.destination_node == node)
            .map(|edge| edge.id)
            .collect::<Vec<_>>();
        graph.nodes.retain(|node| node.expression != p.grip);
        graph.edges.retain(|edge| !removed.contains(&edge.id));
        for node in &mut graph.nodes {
            for edge in &mut node.node_data {
                if removed.contains(edge) {
                    *edge = -1;
                }
            }
        }
        for edge in &mut graph.edges {
            for link in &mut edge.outgoing_edges {
                if removed.contains(link) {
                    *link = -1;
                }
            }
        }
        create(&mut doc, def, kind, parameter, &targets[..1], DVec3::ZERO).unwrap();
        assert_eq!(all_parameters(&doc, def).len(), 1);
        assert_eq!(all_parameters(&doc, def)[0].grip, Handle::NULL);
        let insert = doc
            .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
                "ACTIONS",
                Vector3::ZERO,
            ))))
            .unwrap();
        let input = if flip {
            Value::Flip(true)
        } else {
            Value::Point(DVec3::new(15., 0., 0.))
        };
        let before = doc.objects[&parameter].clone();
        let changed = instance::evaluate_value(&doc, insert, parameter, input)
            .unwrap()
            .unwrap();
        assert_eq!(changed.objects[&parameter], before);
        let expected = if flip {
            -Vector3::UNIT_Y
        } else {
            Vector3::new(6., 0., 0.)
        };
        for saved in [
            changed.clone(),
            DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&changed).unwrap()))
                .read()
                .unwrap(),
            DxfReader::from_reader(Cursor::new(
                DxfWriter::new(&changed).write_to_vec().unwrap(),
            ))
            .unwrap()
            .read()
            .unwrap(),
        ] {
            assert!(instance_line(&saved, insert).distance(&expected) < 1e-8);
            assert_eq!(
                instance::value(&saved, insert, &all_parameters(&saved, def)[0]).unwrap(),
                input
            );
            assert_eq!(saved.objects[&parameter], before);
        }
    }
}

fn add_action(
    doc: &mut Document,
    def: Handle,
    parameter: Handle,
    target: Handle,
    kind: Kind,
) -> Handle {
    create(doc, def, kind, parameter, &[target], DVec3::ZERO).unwrap()
}

fn mark_chained(doc: &mut Document, parameter: Handle) {
    let ObjectType::DynamicBlock(object) = doc.objects.get_mut(&parameter).unwrap() else {
        panic!("the parameter is a dynamic block object")
    };
    let DynamicBlockData::LinearParameter(linear) = &mut object.data else {
        panic!("the parameter is a linear parameter")
    };
    linear.parameter.parameter.chain_actions = true;
}

/// The action stored under a handle, whichever kind the definition gave it.
fn action_object(doc: &Document, action: Handle) -> &BlockAction {
    let ObjectType::DynamicBlock(object) = &doc.objects[&action] else {
        panic!("the action is a dynamic block object")
    };
    match &object.data {
        DynamicBlockData::MoveAction(a) => &a.action,
        DynamicBlockData::StretchAction(a) => &a.action,
        DynamicBlockData::PolarStretchAction(a) => &a.action,
        DynamicBlockData::FlipAction(a) => &a.action,
        DynamicBlockData::RotateAction(a) => &a.action.action,
        DynamicBlockData::ScaleAction(a) => &a.action.action,
        DynamicBlockData::ArrayAction(a) => &a.action,
        _ => panic!("the action is one the definition can chain"),
    }
}

fn action_object_mut(doc: &mut Document, action: Handle) -> &mut BlockAction {
    let ObjectType::DynamicBlock(object) = doc.objects.get_mut(&action).unwrap() else {
        panic!("the action is a dynamic block object")
    };
    match &mut object.data {
        DynamicBlockData::MoveAction(a) => &mut a.action,
        DynamicBlockData::StretchAction(a) => &mut a.action,
        DynamicBlockData::PolarStretchAction(a) => &mut a.action,
        DynamicBlockData::FlipAction(a) => &mut a.action,
        DynamicBlockData::RotateAction(a) => &mut a.action.action,
        DynamicBlockData::ScaleAction(a) => &mut a.action.action,
        DynamicBlockData::ArrayAction(a) => &mut a.action,
        _ => panic!("the action is one the definition can chain"),
    }
}

/// The id a chain uses to name an action: the node the evaluation graph gives it,
/// which is what a saved file carries.
fn chain_id(doc: &Document, action: Handle) -> i32 {
    action_object(doc, action).element.eval.node_id
}

/// Give an action the node a file would name it by.
fn set_chain_id(doc: &mut Document, action: Handle, node_id: i32) {
    action_object_mut(doc, action).element.eval.node_id = node_id;
}

/// Chain an action into the action whose effect it works on next.
fn chain_after(doc: &mut Document, action: Handle, follow_up: Handle) {
    chain_names(doc, action, &[follow_up]);
}

fn chain_names(doc: &mut Document, action: Handle, follow_ups: &[Handle]) {
    let ids = follow_ups
        .iter()
        .map(|handle| chain_id(doc, *handle))
        .collect::<Vec<i32>>();
    action_object_mut(doc, action).action_ids = ids;
}

/// A chained linear parameter with a move and a scale both acting on the circle
/// of the fixture, built in that order.
fn chained_pair() -> (Document, Handle, Handle, Handle, Handle, Handle) {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let member = handles[1];
    let move_action = add_action(&mut doc, def, parameter, member, Kind::Move);
    let scale_action = add_action(&mut doc, def, parameter, member, Kind::Scale);
    mark_chained(&mut doc, parameter);
    (doc, def, parameter, member, move_action, scale_action)
}

/// Drive the parameter to twenty and report where the member it acts on ends up.
fn drive(doc: &mut Document, def: Handle, parameter: Handle, member: Handle) -> (DVec3, f64) {
    let baseline = doc.clone();
    evaluate(doc, &baseline, def, parameter, DVec3::new(20., 0., 0.)).unwrap();
    let EntityType::Circle(circle) = doc.get_entity(member).unwrap() else {
        panic!("the acted-on member is still a circle")
    };
    (v(circle.center), circle.radius)
}

#[test]
fn appdata_cache_class_tags_written_for_new_records() {
    let (mut doc, def, handles) = fixture();
    let lin = linear(&mut doc, def);
    let scale = create(&mut doc, def, Kind::Scale, lin, &[handles[1]], DVec3::ZERO).unwrap();
    let flip = super::super::block_orientation_parameter::create(
        &mut doc,
        def,
        super::super::block_orientation_parameter::Kind::Flip,
        Vector3::ZERO,
        Vector3::UNIT_Y * 10.,
        Vector3::UNIT_X,
    )
    .unwrap();
    create(&mut doc, def, Kind::Flip, flip, &[handles[0]], DVec3::ZERO).unwrap();
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    let evaluated = instance::evaluate_value(&doc, insert, lin, Value::Point(DVec3::new(20., 0., 0.)))
        .unwrap()
        .unwrap();
    let evaluated = instance::evaluate_value(&evaluated, insert, flip, Value::Flip(true))
        .unwrap()
        .unwrap();
    let params = all_parameters(&evaluated, def);
    let lin_id = params.iter().find(|p| p.handle == lin).unwrap().id;
    let flip_id = params.iter().find(|p| p.handle == flip).unwrap().id;
    let scale_id = action_node_id(&evaluated, scale).unwrap();
    let tags = |node_id: i32| {
        let h = instance::cache(&evaluated, insert, node_id).unwrap().unwrap();
        let ObjectType::XRecord(r) = evaluated.objects.get(&h).unwrap() else {
            panic!()
        };
        (
            r.entries[0].value.as_i32().unwrap(),
            r.entries[1].value.as_i32().unwrap(),
        )
    };
    assert_eq!(tags(lin_id), (18_597_260, 25_303_744));
    assert_eq!(tags(flip_id), (6_887_019, 9_372_877));
    assert_eq!(tags(scale_id), (2_551_693, 3_435_815));
}

#[test]
fn block_reset_detaches_anonymous_representation_and_clears_caches() {
    let (mut doc, def, handles) = fixture();
    let lin = linear(&mut doc, def);
    create(&mut doc, def, Kind::Move, lin, &[handles[0]], DVec3::ZERO).unwrap();
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    let evaluated =
        instance::evaluate_value(&doc, insert, lin, Value::Point(DVec3::new(18., 0., 0.)))
            .unwrap()
            .unwrap();
    let EntityType::Insert(before) = evaluated.get_entity(insert).unwrap() else {
        panic!()
    };
    assert_ne!(before.block_name, "ACTIONS");
    let reset = instance::reset(&evaluated, insert).unwrap().unwrap();
    let EntityType::Insert(after) = reset.get_entity(insert).unwrap() else {
        panic!()
    };
    assert_eq!(after.block_name, "ACTIONS");
    assert!(after
        .common
        .extended_data
        .get_record("AcDbBlockRepETag")
        .is_none());
    assert!(instance::reset(&reset, insert).unwrap().is_none());
}

#[test]
fn block_constraint_parameter_evaluates_constraints_and_preserves_size_across_flip() {
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{
        ConstraintKind, ParametricRef, ParametricScope,
    };
    use document::objects::{
        BlockConstraintParameter, BlockElement, BlockEvalExpression, BlockEvalValue,
        BlockLinearConstraintParameter, BlockParameter, BlockParameterValueSet,
        BlockTwoPointParameter, DynamicBlockData, DynamicBlockObject,
    };

    let mut scene = Scene::new();
    let mut raw_line = document::entities::Line::new();
    raw_line.start = Vector3::new(0., 0., 0.);
    raw_line.end = Vector3::new(36., 0., 0.);
    let line = EntityType::Line(raw_line);
    scene.define_block_raw("WIN", Vector3::ZERO, vec![line]);
    let def = scene
        .session
        .document
        .block_records
        .get("WIN")
        .unwrap()
        .handle;
    let line_handle = scene
        .session
        .document
        .block_records
        .get("WIN")
        .unwrap()
        .entity_handles[0];

    // Add 2D constraints in the block scope: Fixed start, Horizontal, Distance = "W" (default 36).
    let set = scene.parametric_constraint_set_mut(ParametricScope::Block(def));
    set.local_parameters.set("W", "36").unwrap();
    set.add(
        ConstraintKind::Fixed,
        vec![ParametricRef::point(line_handle, 0)],
        None,
    );
    set.add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(line_handle)],
        None,
    );
    set.add(
        ConstraintKind::Distance,
        vec![
            ParametricRef::point(line_handle, 0),
            ParametricRef::point(line_handle, 1),
        ],
        Some(DrivingValue::Named("W".into())),
    );
    // Persist the native Assoc2dConstraintGroup + AssocVariable into the document.
    scene.sync_native_parametric_graph();
    let mut doc = scene.session.document.clone();

    // Add Flip parameter + FlipAction on X = 0 and HorizontalConstraintParameter "W".
    let flip = super::super::block_orientation_parameter::create(
        &mut doc,
        def,
        super::super::block_orientation_parameter::Kind::Flip,
        Vector3::new(0., 3., 0.),
        Vector3::new(0., 6., 0.),
        Vector3::new(0., 4., 0.),
    )
    .unwrap();
    create(&mut doc, def, Kind::Flip, flip, &[line_handle], DVec3::ZERO).unwrap();

    let (graph, slots) = authoring::prepare(&mut doc, def).unwrap();
    let w_handle = doc.allocate_handle();
    let w_param = BlockLinearConstraintParameter {
        constraint: BlockConstraintParameter {
            parameter: BlockTwoPointParameter {
                parameter: BlockParameter {
                    element: BlockElement {
                        eval: BlockEvalExpression {
                            major: 29,
                            minor: 2,
                            node_id: slots.eval,
                            parent_id: -1,
                            value_code: -9999,
                            value: BlockEvalValue::None,
                        },
                        name: "W".into(),
                        major: 29,
                        minor: 2,
                        eed_1071: 0,
                    },
                    show_properties: true,
                    chain_actions: false,
                },
                definition_base_point: Vector3::new(0., 0., 0.),
                definition_end_point: Vector3::new(36., 0., 0.),
                base_point: None,
                end_point: None,
                updated_base_point: None,
                updated_end_point: None,
                properties: std::array::from_fn(|_| Default::default()),
                property_states: [0; 4],
                parameter_base_location: 0,
            },
            dependency: Handle::NULL,
        },
        expression_name: "W".into(),
        expression_description: String::new(),
        value: 36.0,
        value_set: BlockParameterValueSet {
            description: String::new(),
            flags: 8,
            minimum: 0.0,
            maximum: 0.0,
            increment: 0.0,
            values: vec![24.0, 36.0, 48.0, 60.0],
        },
    };
    doc.objects.insert(
        w_handle,
        ObjectType::DynamicBlock(DynamicBlockObject {
            handle: w_handle,
            owner: graph,
            reactors: vec![],
            xdictionary_handle: None,
            dxf_name: "BLOCKHORIZONTALCONSTRAINTPARAMETER".into(),
            cpp_class_name: "AcDbBlockHorizontalConstraintParameter".into(),
            data: DynamicBlockData::HorizontalConstraintParameter(Box::new(w_param)),
        }),
    );
    authoring::append_single(&mut doc, graph, slots, w_handle).unwrap();

    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "WIN",
            Vector3::ZERO,
        ))))
        .unwrap();

    // 1. Properties expose both W and Flip; has_action returns true for W.
    assert!(has_action(&doc, def, w_handle));
    let props = crate::scene::block_parameter_properties::properties(&doc, None, 0, insert);
    let w_key = props
        .iter()
        .find_map(|p| {
            if p.label == "W" {
                match &p.value {
                    crate::scene::model::object::PropValue::BlockNumber { key, .. } => Some(*key),
                    _ => None,
                }
            } else {
                None
            }
        })
        .expect("W property exposed");

    // 2. Edit W = 60 -> 2D constraint solver updates the line to (0,0)->(60,0).
    let resized = crate::scene::block_parameter_properties::evaluate(
        &doc,
        None,
        w_key,
        crate::scene::block_parameter_properties::Input::Number(60.0),
    )
    .unwrap()
    .unwrap();
    let get_line = |d: &Document| {
        let EntityType::Insert(ins) = d.get_entity(insert).unwrap() else {
            panic!()
        };
        d.entities_in_block(&ins.block_name)
            .find_map(|e| match e {
                EntityType::Line(l) => Some((l.start, l.end)),
                _ => None,
            })
            .unwrap()
    };
    let (s, e) = get_line(&resized);
    assert!(v(s).distance(DVec3::ZERO) < 1e-4, "start={s:?}");
    assert!(v(e).distance(DVec3::new(60., 0., 0.)) < 1e-4, "end={e:?}");

    // 3. Flip across X = 0 -> preserves W = 60, line becomes (0,0)->(-60,0).
    let flipped = instance::evaluate_value(&resized, insert, flip, Value::Flip(true))
        .unwrap()
        .unwrap();
    let (s, e) = get_line(&flipped);
    assert!(v(s).distance(DVec3::ZERO) < 1e-4, "flipped start={s:?}");
    assert!(
        v(e).distance(DVec3::new(-60., 0., 0.)) < 1e-4,
        "flipped end={e:?}"
    );
}

/// A Stretch whose selection holds a second parameter carries it, and the
/// actions of that parameter follow (#5344).
#[test]
fn a_stretch_carries_a_selected_parameter_and_its_actions_follow() {
    let mut scene = Scene::new();
    scene.define_block_raw(
        "CHAIN",
        Vector3::ZERO,
        vec![
            EntityType::Line(document::entities::Line::from_points(Vector3::ZERO, Vector3::new(10., 0., 0.))),
            EntityType::Line(document::entities::Line::from_points(Vector3::new(40., 5., 0.), Vector3::new(41., 5., 0.))),
        ],
    );
    let mut doc = scene.session.document;
    let block = doc.block_records.get("CHAIN").unwrap();
    let (def, lines) = (block.handle, block.entity_handles.clone());
    let first = distance::create(&mut doc, def, distance::Kind::Linear, Vector3::ZERO, Vector3::new(10., 0., 0.), Vector3::new(5., 2., 0.)).unwrap();
    let second = distance::create(&mut doc, def, distance::Kind::Linear, Vector3::new(10., 0., 0.), Vector3::new(15., 0., 0.), Vector3::new(12., 2., 0.)).unwrap();
    create(&mut doc, def, Kind::Move, second, &lines[1..], DVec3::new(40., 8., 0.)).unwrap();
    let frame = Some([DVec3::new(9., -1., 0.), DVec3::new(16., 4., 0.)]);
    let stretch = create_with_frame(&mut doc, def, Kind::Stretch, first, &[lines[0], second], DVec3::new(5., 4., 0.), frame).unwrap();
    let Some(ObjectType::DynamicBlock(object)) = doc.objects.get(&stretch) else { panic!() };
    let DynamicBlockData::StretchAction(action) = &object.data else { panic!() };
    assert!(action.action.dependencies.contains(&second));
    assert_eq!(action.codes.len(), 1, "{:?}", action.codes);
    assert_eq!(action.codes[0].indexes, [0, 1]);
    let insert = doc.add_entity(EntityType::Insert(Box::new(document::entities::Insert::new("CHAIN", Vector3::ZERO)))).unwrap();
    let far_line = |doc: &Document| {
        let result = instance::evaluate(doc, insert, first, DVec3::new(13., 0., 0.)).unwrap().unwrap();
        let EntityType::Insert(reference) = result.get_entity(insert).unwrap() else { panic!() };
        let members = &result.block_records.get(&reference.block_name).unwrap().entity_handles;
        members
            .iter()
            .filter_map(|h| match result.get_entity(*h) {
                Some(EntityType::Line(line)) if line.start.y == 5. => Some(line.start.x),
                _ => None,
            })
            .collect::<Vec<f64>>()
    };
    assert_eq!(far_line(&doc), [40.], "without Chain Actions the carried parameter's Move stays");
    mark_chained(&mut doc, second);
    assert_eq!(far_line(&doc), [43.], "with Chain Actions it follows the Stretch");
}
