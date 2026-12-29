use super::*;
use crate::scene::{block_distance_parameter as distance, block_point_parameter as point, Scene};
use document::{DwgReader, DwgWriter, DxfReader, DxfWriter};
use std::io::Cursor;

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
        let action_handle = create_with_options(
            &mut doc,
            def,
            Kind::Move,
            parameter,
            Some(key_point),
            &[handles[index % handles.len()]],
            DVec3::new(index as f64, 0., 0.),
            None,
            None,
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
            create_with_options(
                &mut doc,
                def,
                kind,
                parameter,
                Some(key_point),
                &[targets[0]],
                DVec3::ZERO,
                (kind == Kind::Stretch)
                    .then_some([DVec3::new(0.5, -1., 0.), DVec3::new(2.5, 1., 0.)]),
                None,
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
fn polar_stretch_evaluates_test_block_and_saved_reference() {
    let (mut doc, definition, targets, parameter, action) = polar_stretch_fixture();
    let ObjectType::DynamicBlock(object) = &doc.objects[&action] else {
        panic!()
    };
    let DynamicBlockData::PolarStretchAction(action) = &object.data else {
        panic!()
    };
    assert_eq!(action.bindings.len(), 1);
    assert_eq!(action.bindings[0].indexes, vec![0]);

    let baseline = doc.clone();
    evaluate(
        &mut doc,
        &baseline,
        definition,
        parameter,
        DVec3::new(0., 10., 0.),
    )
    .unwrap();
    let EntityType::Line(line) = doc.get_entity(targets[0]).unwrap() else {
        panic!()
    };
    assert!((line.start - Vector3::new(0., 1., 0.)).length() < 1e-10);
    assert!((line.end - Vector3::new(0., 2., 0.)).length() < 1e-10);

    let mut source = baseline.clone();
    let insert = source
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "POLAR_STRETCH",
            Vector3::ZERO,
        ))))
        .unwrap();
    let changed = instance::evaluate(&source, insert, parameter, DVec3::new(0., 10., 0.))
        .unwrap()
        .unwrap();
    assert_eq!(
        source.get_entity(targets[0]),
        baseline.get_entity(targets[0])
    );
    let EntityType::Insert(reference) = changed.get_entity(insert).unwrap() else {
        panic!()
    };
    let evaluated_member = changed
        .block_records
        .get(&reference.block_name)
        .unwrap()
        .entity_handles[0];
    let EntityType::Line(line) = changed.get_entity(evaluated_member).unwrap() else {
        panic!()
    };
    assert!((line.start - Vector3::new(0., 1., 0.)).length() < 1e-10);
    assert!((line.end - Vector3::new(0., 2., 0.)).length() < 1e-10);
}

#[test]
fn polar_stretch_retarget_rebinds_vertices_and_roundtrips() {
    let mut scene = Scene::new();
    scene.define_block_raw(
        "POLAR_RETARGET",
        Vector3::ZERO,
        vec![
            EntityType::Line(document::entities::Line::from_points(
                Vector3::UNIT_X,
                Vector3::new(2., 0., 0.),
            )),
            EntityType::Line(document::entities::Line::from_points(
                Vector3::new(4., 0., 0.),
                Vector3::new(5., 0., 0.),
            )),
        ],
    );
    let record = scene.session.document.block_records.get("POLAR_RETARGET").unwrap();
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
        &targets[..1],
        DVec3::ZERO,
        Some([DVec3::new(0.5, -0.5, 0.), DVec3::new(1.5, 0.5, 0.)]),
    )
    .unwrap();

    assert!(retarget(
        &mut doc,
        definition,
        action,
        &targets[1..],
        Some([DVec3::new(3.5, -0.5, 0.), DVec3::new(5.5, 0.5, 0.)]),
    )
    .unwrap());
    let ObjectType::DynamicBlock(object) = &doc.objects[&action] else {
        panic!()
    };
    let DynamicBlockData::PolarStretchAction(action_data) = &object.data else {
        panic!()
    };
    assert_eq!(action_data.action.dependencies, vec![targets[1]]);
    assert_eq!(action_data.bindings.len(), 1);
    assert_eq!(action_data.bindings[0].handle, targets[1]);
    assert_eq!(action_data.points.len(), 2);

    for saved in [
        DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
            .read()
            .unwrap(),
        DxfReader::from_reader(Cursor::new(DxfWriter::new(&doc).write_to_vec().unwrap()))
            .unwrap()
            .read()
            .unwrap(),
    ] {
        assert_eq!(saved.objects[&action], doc.objects[&action]);
    }
}

#[test]
fn block_actions_stretch_frozen_vertices_polyline_and_whole_objects_roundtrip() {
    let (doc, def, handles, p, action) = stretch_fixture();
    let ObjectType::DynamicBlock(o) = &doc.objects[&action] else {
        panic!()
    };
    let DynamicBlockData::StretchAction(a) = &o.data else {
        panic!()
    };
    assert_eq!(a.handles[0].indexes, vec![1]);
    assert_eq!(a.handles[1].indexes, vec![1, 2]);
    assert_eq!(a.action.dependencies, handles);
    let mut evaluated = doc.clone();
    for x in [20., 30., 12.] {
        evaluate(&mut evaluated, &doc, def, p, DVec3::new(x, 0., 0.)).unwrap();
        let EntityType::Line(line) = evaluated.get_entity(handles[0]).unwrap() else {
            panic!()
        };
        assert_eq!(line.start, Vector3::ZERO);
        assert_eq!(line.end, Vector3::new(x, 0., 0.));
        // Entirely outside the frame but explicitly in the action selection.
        assert_eq!(start(&evaluated, handles[2]), Vector3::new(x + 10., 0., 0.));
        let EntityType::LwPolyline(poly) = evaluated.get_entity(handles[1]).unwrap() else {
            panic!()
        };
        assert_eq!(poly.vertices[0].location.x, 0.);
        assert_eq!(poly.vertices[1].location.x, x);
        assert_eq!(poly.vertices[2].location.x, x);
        assert_eq!(poly.vertices[3].location.x, 0.);
        // Preserve the curved segment's sagitta when its chord changes.
        assert!((poly.vertices[0].bulge * x / 2. - 1.).abs() < 1e-8);
    }
    for reopened in [
        DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
            .read()
            .unwrap(),
        DxfReader::from_reader(Cursor::new(DxfWriter::new(&doc).write_to_vec().unwrap()))
            .unwrap()
            .read()
            .unwrap(),
    ] {
        assert_eq!(reopened.objects[&action], doc.objects[&action]);
        let mut changed = reopened.clone();
        evaluate(&mut changed, &reopened, def, p, DVec3::new(14., 0., 0.)).unwrap();
        let EntityType::Line(line) = changed.get_entity(handles[0]).unwrap() else {
            panic!()
        };
        assert_eq!(line.end, Vector3::new(14., 0., 0.));
    }
}

#[test]
fn block_actions_stretch_legacy_polyline_vertices_and_solid_corners() {
    use document::entities::{Insert, Polyline2D, Solid, Vertex2D};

    let a = Vector3::ZERO;
    let b = Vector3::new(10., 0., 0.);
    let c = Vector3::new(0., 4., 0.);
    let d = Vector3::new(10., 4., 0.);
    let mut polyline = Polyline2D::new();
    for point in [a, b, d] {
        polyline.add_vertex(Vertex2D::new(point));
    }
    polyline.vertices[0].bulge = 0.2;
    let mut scene = Scene::new();
    scene.define_block_raw(
        "PLANAR_STRETCH",
        a,
        vec![
            EntityType::Polyline2D(Box::new(polyline)),
            EntityType::Solid(Box::new(Solid::new(a, b, c, d))),
        ],
    );
    let mut doc = scene.session.document;
    let block = doc.block_records.get("PLANAR_STRETCH").unwrap();
    let (def, targets) = (block.handle, block.entity_handles.clone());
    let parameter = distance::create(&mut doc, def, distance::Kind::Linear, a, b, b).unwrap();
    create_with_frame(
        &mut doc,
        def,
        Kind::Stretch,
        parameter,
        &targets,
        DVec3::ZERO,
        Some([DVec3::new(9., -1., 0.), DVec3::new(11., 5., 0.)]),
    )
    .unwrap();
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(Insert::new("PLANAR_STRETCH", a))))
        .unwrap();
    let result = instance::evaluate(&doc, insert, parameter, DVec3::new(20., 0., 0.))
        .unwrap()
        .unwrap();
    let reopened = DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&result).unwrap()))
        .read()
        .unwrap();
    for drawing in [&result, &reopened] {
        let EntityType::Insert(reference) = drawing.get_entity(insert).unwrap() else {
            panic!()
        };
        let members = &drawing
            .block_records
            .get(&reference.block_name)
            .unwrap()
            .entity_handles;
        let EntityType::Polyline2D(polyline) = drawing.get_entity(members[0]).unwrap() else {
            panic!()
        };
        assert_eq!(
            polyline
                .vertices
                .iter()
                .map(|v| v.location.x)
                .collect::<Vec<_>>(),
            [0., 20., 20.]
        );
        assert!((polyline.vertices[0].bulge - 0.1).abs() < 1e-8);
        let EntityType::Solid(solid) = drawing.get_entity(members[1]).unwrap() else {
            panic!()
        };
        assert_eq!(solid.first_corner, a);
        assert_eq!(solid.third_corner, c);
        assert_eq!(solid.second_corner, Vector3::new(20., 0., 0.));
        assert_eq!(solid.fourth_corner, Vector3::new(20., 4., 0.));
    }
    assert_eq!(result.get_entity(targets[0]), doc.get_entity(targets[0]));
    assert_eq!(result.get_entity(targets[1]), doc.get_entity(targets[1]));
}

#[test]
fn block_actions_stretch_native_basepoint_binding_moves_the_reference_insertion_point() {
    let (mut doc, def, _, parameter, action) = stretch_fixture();
    let basepoint = crate::scene::block_basepoint::create(&mut doc, def, Vector3::ZERO).unwrap();
    let (_, native) = crate::scene::block_basepoint::parameter(&doc, def).unwrap();
    let node = native.parameter.parameter.element.eval.node_id;
    let Some(ObjectType::DynamicBlock(object)) = doc.objects.get_mut(&action) else {
        panic!()
    };
    let DynamicBlockData::StretchAction(action) = &mut object.data else {
        panic!()
    };
    action.action.dependencies.push(basepoint);
    action.action.action_ids.push(node);
    action.codes.push(document::objects::BlockStretchCode {
        code: node,
        indexes: vec![0],
    });
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "STRETCH",
            Vector3::new(40., 0., 0.),
        ))))
        .unwrap();
    for length in [18., 22., 10.] {
        doc = instance::evaluate(&doc, insert, parameter, DVec3::new(length, 0., 0.))
            .unwrap()
            .unwrap();
        let EntityType::Insert(reference) = doc.get_entity(insert).unwrap() else {
            panic!()
        };
        assert_eq!(
            reference.insert_point,
            Vector3::new(40. + length - 10., 0., 0.)
        );
        assert_eq!(
            crate::scene::render_graph::block_base_point(&doc, &reference.block_name),
            Vector3::new(length - 10., 0., 0.),
        );
        assert_eq!(
            crate::scene::render_graph::block_base_point(&doc, "STRETCH"),
            Vector3::ZERO,
        );
        assert_eq!(
            crate::scene::render_graph::insert_transform(&doc, reference).apply(Vector3::ZERO),
            Vector3::new(40., 0., 0.),
        );
        doc = DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
            .read()
            .unwrap();
    }
}

#[test]
fn block_actions_stretch_saved_reference_independence_copy_and_reopen() {
    let (mut doc, def, handles, p, _) = stretch_fixture();
    let a = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "STRETCH",
            Vector3::ZERO,
        ))))
        .unwrap();
    let b = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "STRETCH",
            Vector3::new(40., 0., 0.),
        ))))
        .unwrap();
    let original = doc.clone();
    doc = instance::evaluate(&doc, a, p, DVec3::new(18., 0., 0.))
        .unwrap()
        .unwrap();
    assert_eq!(doc.get_entity(handles[0]), original.get_entity(handles[0]));
    assert_eq!(doc.get_entity(b), original.get_entity(b));
    let mut scene = Scene::new();
    scene.session.document = doc;
    let c = scene.copy_entities(
        &[a],
        &crate::entities::transform::EntityTransform::Translate(DVec3::new(60., 0., 0.)),
    )[0];
    let mut doc = scene.session.document;
    let EntityType::Insert(ins) = doc.get_entity(a).unwrap() else {
        panic!()
    };
    let a_member = doc
        .block_records
        .get(&ins.block_name)
        .unwrap()
        .entity_handles[0];
    doc = instance::evaluate(&doc, c, p, DVec3::new(22., 0., 0.))
        .unwrap()
        .unwrap();
    let EntityType::Line(line) = doc.get_entity(a_member).unwrap() else {
        panic!()
    };
    assert_eq!(line.end, Vector3::new(18., 0., 0.));
    let reopened = DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
        .read()
        .unwrap();
    let parameter = parameters(&reopened, def, Kind::Stretch)[0].clone();
    assert_eq!(
        instance::current(&reopened, c, &parameter).unwrap(),
        DVec3::new(22., 0., 0.)
    );
    let changed = instance::evaluate(&reopened, c, p, DVec3::new(13., 0., 0.))
        .unwrap()
        .unwrap();
    let EntityType::Insert(ins) = changed.get_entity(c).unwrap() else {
        panic!()
    };
    let EntityType::Line(line) = changed
        .get_entity(
            changed
                .block_records
                .get(&ins.block_name)
                .unwrap()
                .entity_handles[0],
        )
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(line.end, Vector3::new(13., 0., 0.));
}

#[test]
fn stretch_pair_bindings_evaluate_and_roundtrip_for_linear_and_polar_parameters() {
    for parameter_kind in [distance::Kind::Linear, distance::Kind::Polar] {
        let (mut doc, def, targets) = fixture();
        let parameter = distance::create(
            &mut doc,
            def,
            parameter_kind,
            Vector3::ZERO,
            Vector3::new(10., 0., 0.),
            Vector3::new(5., 2., 0.),
        )
        .unwrap();
        for (key_point, frame) in [
            (
                XyKeyPoint::Base,
                [DVec3::new(0.5, -1., 0.), DVec3::new(1.5, 1., 0.)],
            ),
            (
                XyKeyPoint::End,
                [DVec3::new(1.5, -1., 0.), DVec3::new(2.5, 1., 0.)],
            ),
        ] {
            create_with_options(
                &mut doc,
                def,
                Kind::Stretch,
                parameter,
                Some(key_point),
                &targets[..1],
                DVec3::ZERO,
                Some(frame),
                None,
            )
            .unwrap();
        }
        let roundtrips = [
            doc.clone(),
            DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
                .read()
                .unwrap(),
            DxfReader::from_reader(Cursor::new(DxfWriter::new(&doc).write_to_vec().unwrap()))
                .unwrap()
                .read()
                .unwrap(),
        ];
        for baseline in roundtrips {
            let mut changed = baseline.clone();
            for end in [DVec3::new(13., 0., 0.), DVec3::new(14., 0., 0.)] {
                evaluate(&mut changed, &baseline, def, parameter, end).unwrap();
                let EntityType::Line(line) = changed.get_entity(targets[0]).unwrap() else {
                    panic!()
                };
                assert_eq!(line.start, Vector3::UNIT_X);
                assert_eq!(line.end, Vector3::new(2. + end.x - 10., 0., 0.));
            }
            if parameter_kind == distance::Kind::Polar {
                evaluate(
                    &mut changed,
                    &baseline,
                    def,
                    parameter,
                    DVec3::new(0., 12., 0.),
                )
                .unwrap();
                let EntityType::Line(line) = changed.get_entity(targets[0]).unwrap() else {
                    panic!()
                };
                assert_eq!(line.start, Vector3::UNIT_X);
                assert_eq!(line.end, Vector3::new(-8., 12., 0.));
            }
        }
    }
}

#[test]
fn block_actions_stretch_invalid_frame_binding_and_options_are_atomic() {
    let (mut doc, def, handles, p, action) = stretch_fixture();
    let before = doc.clone();
    for frame in [
        None,
        Some([DVec3::ZERO, DVec3::X]),
        Some([DVec3::ZERO, DVec3::splat(f64::NAN)]),
    ] {
        assert!(create_with_frame(
            &mut doc,
            def,
            Kind::Stretch,
            p,
            &handles,
            DVec3::ZERO,
            frame
        )
        .is_err());
        assert_eq!(doc, before);
    }
    for corrupt in [0, 1, 2] {
        let mut invalid = doc.clone();
        let ObjectType::DynamicBlock(o) = invalid.objects.get_mut(&action).unwrap() else {
            panic!()
        };
        let DynamicBlockData::StretchAction(a) = &mut o.data else {
            panic!()
        };
        match corrupt {
            0 => a.handles[0].indexes = vec![99],
            1 => a.offsets.distance_multiplier = f64::INFINITY,
            _ => a.connections[0].name = "BaseXDelta".into(),
        }
        let baseline = invalid.clone();
        assert!(evaluate(&mut invalid, &baseline, def, p, DVec3::new(12., 0., 0.)).is_err());
        assert_eq!(invalid, baseline);
    }
}

#[test]
fn block_actions_stretch_polar_xy_and_reframed_marker_keep_native_bindings() {
    for kind in [distance::Kind::Polar, distance::Kind::XY] {
        let (mut doc, def, targets) = fixture();
        let p = distance::create(
            &mut doc,
            def,
            kind,
            Vector3::ZERO,
            Vector3::new(10., 1., 0.),
            Vector3::new(5., 2., 0.),
        )
        .unwrap();
        let action = create_with_frame(
            &mut doc,
            def,
            Kind::Stretch,
            p,
            &targets[..1],
            DVec3::new(3., 4., 0.),
            Some([DVec3::new(1.5, -1., 0.), DVec3::new(2.5, 1., 0.)]),
        )
        .unwrap();
        let baseline = doc.clone();
        evaluate(&mut doc, &baseline, def, p, DVec3::new(12., 4., 0.)).unwrap();
        let EntityType::Line(line) = doc.get_entity(targets[0]).unwrap() else {
            panic!()
        };
        assert_eq!(line.start, Vector3::UNIT_X);
        assert!(line.end.distance(&Vector3::new(4., 3., 0.)) < 1e-8);
        super::super::block_authoring::edit::move_part(
            &mut doc,
            def,
            action,
            super::super::block_authoring::edit::Part::Point,
            Vector3::new(6., 7., 0.),
        )
        .unwrap();
        let frame = frame_outline(&doc, action);
        assert_eq!(frame[0], Vector3::new(1.5, -1., 0.));
        reframe(
            &mut doc,
            def,
            &Transform::from_translation(Vector3::new(-2., -3., 0.)),
        );
        assert_eq!(frame_outline(&doc, action)[0], Vector3::new(-0.5, -4., 0.));
        let ObjectType::DynamicBlock(o) = &doc.objects[&action] else {
            panic!()
        };
        let DynamicBlockData::StretchAction(a) = &o.data else {
            panic!()
        };
        assert_eq!(a.handles[0].indexes, vec![1]);
    }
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
    let mut record = XRecord::default();
    record.handle = handle;
    record.owner = root;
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
fn block_actions_array_native_creation_and_dwg_dxf_roundtrip() {
    for kind in [
        distance::Kind::Linear,
        distance::Kind::Polar,
        distance::Kind::XY,
    ] {
        let (mut doc, def, targets) = fixture();
        let end_pt = if kind == distance::Kind::XY {
            Vector3::new(10., 10., 0.)
        } else {
            Vector3::new(10., 0., 0.)
        };
        let p = distance::create(
            &mut doc,
            def,
            kind,
            Vector3::ZERO,
            end_pt,
            Vector3::new(5., 2., 0.),
        )
        .unwrap();
        let column_offset = 2.5;
        let row_offset = if kind == distance::Kind::XY { 3.5 } else { 1.0 };
        let action = create_array(
            &mut doc,
            def,
            p,
            &[targets[0]],
            DVec3::new(5., 5., 0.),
            column_offset,
            row_offset,
        )
        .unwrap();

        let ObjectType::DynamicBlock(o) = doc.objects.get(&action).unwrap() else {
            panic!()
        };
        let DynamicBlockData::ArrayAction(arr) = &o.data else {
            panic!()
        };
        assert_eq!(arr.column_offset, column_offset);
        assert_eq!(arr.row_offset, row_offset);
        assert_eq!(arr.action.dependencies, vec![targets[0]]);
        assert_eq!(arr.connections.len(), 4);
        let param_id = parameters(&doc, def, Kind::Array)[0].id;
        assert_eq!(
            arr.connections,
            [
                BlockConnection {
                    code: param_id,
                    name: "Base".into(),
                },
                BlockConnection {
                    code: param_id,
                    name: "End".into(),
                },
                BlockConnection {
                    code: param_id,
                    name: "UpdatedBase".into(),
                },
                BlockConnection {
                    code: param_id,
                    name: "UpdatedEnd".into(),
                },
            ]
        );

        // DWG roundtrip
        let dwg_bytes = DwgWriter::write_to_vec(&doc).unwrap();
        let dwg_doc = DwgReader::from_stream(Cursor::new(dwg_bytes))
            .read()
            .unwrap();
        let ObjectType::DynamicBlock(dwg_o) = dwg_doc.objects.get(&action).unwrap() else {
            panic!()
        };
        let DynamicBlockData::ArrayAction(dwg_arr) = &dwg_o.data else {
            panic!()
        };
        assert_eq!(dwg_arr.column_offset, column_offset);
        assert_eq!(dwg_arr.row_offset, row_offset);
        assert_eq!(dwg_arr.action.dependencies, vec![targets[0]]);
        assert_eq!(dwg_arr.connections, arr.connections);

        // DXF roundtrip
        let dxf_bytes = DxfWriter::new(&doc).write_to_vec().unwrap();
        let dxf_doc = DxfReader::from_reader(Cursor::new(dxf_bytes))
            .unwrap()
            .read()
            .unwrap();
        let ObjectType::DynamicBlock(dxf_o) = dxf_doc.objects.get(&action).unwrap() else {
            panic!()
        };
        let DynamicBlockData::ArrayAction(dxf_arr) = &dxf_o.data else {
            panic!()
        };
        assert_eq!(dxf_arr.column_offset, column_offset);
        assert_eq!(dxf_arr.row_offset, row_offset);
        assert_eq!(dxf_arr.action.dependencies, vec![targets[0]]);
        assert_eq!(dxf_arr.connections, arr.connections);
    }
}

#[test]
fn block_actions_array_linear_and_polar_dynamic_evaluation() {
    let (mut doc, def, targets) = fixture();
    let p = distance::create(
        &mut doc,
        def,
        distance::Kind::Linear,
        Vector3::ZERO,
        Vector3::new(10., 0., 0.),
        Vector3::new(5., 2., 0.),
    )
    .unwrap();
    create_array(&mut doc, def, p, &[targets[0]], DVec3::ZERO, 2.0, 1.0).unwrap();

    let baseline = doc.clone();

    // At distance 1.0 (< column_offset 2.0), only base item exists
    evaluate(&mut doc, &baseline, def, p, DVec3::new(1.0, 0.0, 0.0)).unwrap();
    let members = authoring::members(&doc, def);
    assert_eq!(members.len(), 2); // original line + circle

    // At distance 4.0, two whole cells fit: 1 clone -> 3 members total
    evaluate(&mut doc, &baseline, def, p, DVec3::new(4.0, 0.0, 0.0)).unwrap();
    let members = authoring::members(&doc, def);
    assert_eq!(members.len(), 3);
    let lines: Vec<_> = members
        .iter()
        .filter_map(|&h| match doc.get_entity(h) {
            Some(EntityType::Line(l)) => Some((h, l.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(lines.len(), 2);
    // Original line was from (1,0,0) to (2,0,0). Clone should be translated by (2,0,0): from (3,0,0) to (4,0,0)
    assert!(lines
        .iter()
        .any(|(_, l)| (l.start - Vector3::new(3., 0., 0.)).length() < 1e-8));

    // At distance 8.5, items count = floor(8.5/2.0) = 4 -> 3 clones + 1 base = 4 lines + 1 circle = 5 members
    evaluate(&mut doc, &baseline, def, p, DVec3::new(8.5, 0.0, 0.0)).unwrap();
    let members = authoring::members(&doc, def);
    assert_eq!(members.len(), 5);

    // Shrink back to 0.5: clones are removed, reverting to original 2 members
    evaluate(&mut doc, &baseline, def, p, DVec3::new(0.5, 0.0, 0.0)).unwrap();
    let members = authoring::members(&doc, def);
    assert_eq!(members.len(), 2);

    // Polar parameter at angle 45 deg
    let (mut doc, def, targets) = fixture();
    let p_polar = distance::create(
        &mut doc,
        def,
        distance::Kind::Polar,
        Vector3::ZERO,
        Vector3::new(10., 0., 0.),
        Vector3::new(5., 2., 0.),
    )
    .unwrap();
    create_array(&mut doc, def, p_polar, &[targets[0]], DVec3::ZERO, 2.0, 1.0).unwrap();
    let baseline = doc.clone();
    // Grip moved to (4.5, 6.0, 0) -> distance 7.5, axis (0.6, 0.8, 0)
    // n = floor(7.5/2.0) = 3 items (1 base + 2 clones)
    evaluate(&mut doc, &baseline, def, p_polar, DVec3::new(4.5, 6.0, 0.0)).unwrap();
    let members = authoring::members(&doc, def);
    assert_eq!(members.len(), 4); // 3 lines + 1 circle
    let lines: Vec<_> = members
        .iter()
        .filter_map(|&h| match doc.get_entity(h) {
            Some(EntityType::Line(l)) => Some((h, l.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(lines.len(), 3);
    assert!(lines
        .iter()
        .any(|(_, l)| (l.start - Vector3::new(1.0 + 1.2, 1.6, 0.)).length() < 1e-8));
    assert!(lines
        .iter()
        .any(|(_, l)| (l.start - Vector3::new(1.0 + 2.4, 3.2, 0.)).length() < 1e-8));
}

#[test]
fn block_actions_array_xy_grid_evaluation() {
    let (mut doc, def, targets) = fixture();
    let p_xy = distance::create(
        &mut doc,
        def,
        distance::Kind::XY,
        Vector3::ZERO,
        Vector3::new(10., 10., 0.),
        Vector3::new(5., 5., 0.),
    )
    .unwrap();
    create_array(&mut doc, def, p_xy, &[targets[0]], DVec3::ZERO, 3.0, 4.0).unwrap();
    let baseline = doc.clone();

    // Move XY grip to (9.0, 12.0, 0.0)
    // nx = floor(9/3) = 3 (cols 0, 3, 6)
    // ny = floor(12/4) = 3 (rows 0, 4, 8)
    // total items: 3 * 3 = 9 (1 base + 8 clones)
    evaluate(&mut doc, &baseline, def, p_xy, DVec3::new(9.0, 12.0, 0.0)).unwrap();
    let members = authoring::members(&doc, def);
    assert_eq!(members.len(), 10); // 9 lines + 1 circle

    let lines: Vec<_> = members
        .iter()
        .filter_map(|&h| match doc.get_entity(h) {
            Some(EntityType::Line(l)) => Some(l.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(lines.len(), 9);

    // Verify all 9 grid positions exist: (col*3, row*4) + base (1, 0, 0)
    for col in 0..3 {
        for row in 0..3 {
            let expected_start = Vector3::new(1.0 + (col as f64) * 3.0, (row as f64) * 4.0, 0.0);
            assert!(
                lines
                    .iter()
                    .any(|l| (l.start - expected_start).length() < 1e-8),
                "Missing line at col {col}, row {row}"
            );
        }
    }
}

#[test]
fn block_actions_array_saved_references_independent_copy_and_roundtrip() {
    let (mut doc, def, targets) = fixture();
    let p = distance::create(
        &mut doc,
        def,
        distance::Kind::Linear,
        Vector3::ZERO,
        Vector3::new(10., 0., 0.),
        Vector3::new(5., 2., 0.),
    )
    .unwrap();
    create_array(&mut doc, def, p, &[targets[0]], DVec3::ZERO, 2.0, 1.0).unwrap();

    let a = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    let b = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::new(100., 0., 0.),
        ))))
        .unwrap();

    // Evaluate A at distance 8.0 (3 clones + 1 base = 4 lines)
    let doc = instance::evaluate(&doc, a, p, DVec3::new(8.0, 0.0, 0.0))
        .unwrap()
        .unwrap();
    // Evaluate B at distance 4.0 (1 clone + 1 base = 2 lines)
    let mut doc = instance::evaluate(&doc, b, p, DVec3::new(4.0, 0.0, 0.0))
        .unwrap()
        .unwrap();

    let EntityType::Insert(ref_a) = doc.get_entity(a).unwrap() else {
        panic!()
    };
    let EntityType::Insert(ref_b) = doc.get_entity(b).unwrap() else {
        panic!()
    };
    assert_ne!(ref_a.block_name, ref_b.block_name);
    let block_a = doc.block_records.get(&ref_a.block_name).unwrap();
    let block_b = doc.block_records.get(&ref_b.block_name).unwrap();
    let a_lines = block_a
        .entity_handles
        .iter()
        .filter(|&&h| matches!(doc.get_entity(h), Some(EntityType::Line(_))))
        .count();
    let b_lines = block_b
        .entity_handles
        .iter()
        .filter(|&&h| matches!(doc.get_entity(h), Some(EntityType::Line(_))))
        .count();
    assert_eq!(a_lines, 4);
    assert_eq!(b_lines, 2);

    // Copy reference A -> C
    let mut insert_c = ref_a.clone();
    let c = doc.allocate_handle();
    insert_c.common.handle = c;
    insert_c.insert_point = Vector3::new(200., 0., 0.);
    doc.add_entity(EntityType::Insert(insert_c)).unwrap();

    // Roundtrip to DWG
    let reopened = DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
        .read()
        .unwrap();
    let EntityType::Insert(reopened_a) = reopened.get_entity(a).unwrap() else {
        panic!()
    };
    let EntityType::Insert(reopened_b) = reopened.get_entity(b).unwrap() else {
        panic!()
    };
    let EntityType::Insert(reopened_c) = reopened.get_entity(c).unwrap() else {
        panic!()
    };
    let rec_a = reopened.block_records.get(&reopened_a.block_name).unwrap();
    let rec_b = reopened.block_records.get(&reopened_b.block_name).unwrap();
    let rec_c = reopened.block_records.get(&reopened_c.block_name).unwrap();
    assert_eq!(
        rec_a
            .entity_handles
            .iter()
            .filter(|&&h| matches!(reopened.get_entity(h), Some(EntityType::Line(_))))
            .count(),
        4
    );
    assert_eq!(
        rec_b
            .entity_handles
            .iter()
            .filter(|&&h| matches!(reopened.get_entity(h), Some(EntityType::Line(_))))
            .count(),
        2
    );
    assert_eq!(
        rec_c
            .entity_handles
            .iter()
            .filter(|&&h| matches!(reopened.get_entity(h), Some(EntityType::Line(_))))
            .count(),
        4
    );
}

#[test]
fn block_actions_array_rejections() {
    let (mut doc, def, targets) = fixture();
    let p_point = point::create(&mut doc, def, Vector3::ZERO, Vector3::new(5., 5., 0.)).unwrap();
    assert!(create_array(&mut doc, def, p_point, &targets, DVec3::ZERO, 2.0, 1.0).is_err());

    let p_rot = orientation(
        &mut doc,
        def,
        super::super::block_orientation_parameter::Kind::Rotation,
    );
    assert!(create_array(&mut doc, def, p_rot, &targets, DVec3::ZERO, 2.0, 1.0).is_err());

    let p_lin = distance::create(
        &mut doc,
        def,
        distance::Kind::Linear,
        Vector3::ZERO,
        Vector3::new(10., 0., 0.),
        Vector3::new(5., 2., 0.),
    )
    .unwrap();
    assert!(create_array(&mut doc, def, p_lin, &targets, DVec3::ZERO, 0.0, 1.0).is_err());
    assert!(create_array(&mut doc, def, p_lin, &targets, DVec3::ZERO, -2.0, 1.0).is_err());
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
fn block_stretch_supports_curves_points_and_text_with_native_vertex_membership() {
    use document::entities::{Arc, Circle, Ellipse, MText, Point, Text};
    let mut text = Text::new();
    text.insertion_point = Vector3::new(-2., 0., 0.);
    text.normal = Vector3::new(0., 0., -1.);
    let mut mtext = MText::new();
    mtext.insertion_point = Vector3::new(2., 0., 0.);
    let mut scene = Scene::new();
    scene.define_block_raw(
        "CURVE_STRETCH",
        Vector3::ZERO,
        vec![
            EntityType::Arc(Arc::from_center_radius_angles(
                Vector3::ZERO,
                2.,
                0.,
                std::f64::consts::PI,
            )),
            EntityType::Circle(Circle::from_center_radius(Vector3::new(2., 0., 0.), 1.)),
            EntityType::Ellipse(Box::new(Ellipse::from_center_axes(
                Vector3::new(2., 0., 0.),
                Vector3::UNIT_X,
                0.5,
            ))),
            EntityType::Point(Point::from_coords(2., 0., 0.)),
            EntityType::Text(Box::new(text)),
            EntityType::MText(Box::new(mtext)),
        ],
    );
    let record = scene.session.document.block_records.get("CURVE_STRETCH").unwrap();
    let (definition, targets) = (record.handle, record.entity_handles.clone());
    let mut doc = scene.session.document;
    let parameter = linear(&mut doc, definition);
    let action = create_with_frame(
        &mut doc,
        definition,
        Kind::Stretch,
        parameter,
        &targets,
        DVec3::ZERO,
        Some([DVec3::new(1., -1., 0.), DVec3::new(3., 1., 0.)]),
    )
    .unwrap();
    let baseline = doc.clone();
    for reopened in [
        baseline.clone(),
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
        assert_eq!(reopened.objects[&action], baseline.objects[&action]);
        let mut changed = reopened.clone();
        evaluate(
            &mut changed,
            &reopened,
            definition,
            parameter,
            DVec3::new(12., 0., 0.),
        )
        .unwrap();
        let EntityType::Arc(arc) = changed.get_entity(targets[0]).unwrap() else {
            panic!()
        };
        assert!((arc.start_point_wcs() - Vector3::new(4., 0., 0.)).length() < 1e-10);
        assert!((arc.end_point_wcs() - Vector3::new(-2., 0., 0.)).length() < 1e-10);
        let height = arc.radius * (1. - (arc.sweep_angle() / 2.).cos());
        assert!((height - 2.).abs() < 1e-10, "arc height is retained");
        for target in &targets[1..] {
            let points = stretch::control_points(changed.get_entity(*target).unwrap()).unwrap();
            assert!((points[0] - DVec3::new(4., 0., 0.)).length() < 1e-10);
        }
        evaluate(
            &mut changed,
            &reopened,
            definition,
            parameter,
            DVec3::new(10., 0., 0.),
        )
        .unwrap();
        assert_eq!(
            changed.get_entity(targets[0]),
            reopened.get_entity(targets[0])
        );
    }
    let mut collapsed = baseline.clone();
    assert!(evaluate(
        &mut collapsed,
        &baseline,
        definition,
        parameter,
        DVec3::new(6., 0., 0.)
    )
    .is_err());
    assert_eq!(
        collapsed, baseline,
        "a collapsed arc chord leaves the document unchanged"
    );
}

#[test]
fn block_stretch_keeps_a_hatch_line_boundary_closed() {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, LineEdge};
    use document::objects::{BlockStretchAction, BlockStretchHandle};
    use document::types::Vector2;

    let corners = [
        Vector2::new(0., 0.),
        Vector2::new(2., 0.),
        Vector2::new(2., 5.),
        Vector2::new(0., 5.),
    ];
    let mut path = BoundaryPath::external();
    for (start, end) in corners.iter().zip(corners.iter().cycle().skip(1)) {
        path.add_edge(BoundaryEdge::Line(LineEdge {
            start: *start,
            end: *end,
        }));
    }
    let source = Handle::new(42);
    path.add_boundary_handle(source);
    let mut hatch = Hatch::solid();
    hatch.is_associative = true;
    hatch.paths.push(path);
    let mut entity = EntityType::Hatch(Box::new(hatch));
    let action = BlockStretchAction {
        handles: vec![BlockStretchHandle {
            handle: entity.common().handle,
            indexes: vec![2, 3],
        }],
        ..Default::default()
    };

    stretch::apply(&mut entity, &action, DVec3::Y * 3.).unwrap();
    assert_eq!(
        stretch::control_points(&entity).unwrap(),
        [
            DVec3::ZERO,
            DVec3::X * 2.,
            DVec3::new(2., 8., 0.),
            DVec3::Y * 8.
        ]
    );
    let EntityType::Hatch(hatch) = entity else {
        unreachable!()
    };
    assert!(hatch.is_associative);
    assert_eq!(hatch.paths[0].boundary_handles, [source]);
}

#[test]
fn block_stretch_moves_an_associative_hatch_with_its_boundary() {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, LineEdge, LwPolyline};
    use document::types::Vector2;

    let mut scene = Scene::new();
    let mut poly = LwPolyline::from_points(vec![
        Vector2::new(0., 0.),
        Vector2::new(2., 0.),
        Vector2::new(2., 5.),
        Vector2::new(0., 5.),
    ]);
    poly.is_closed = true;
    scene.define_block_raw(
        "ASSOC_HATCH",
        Vector3::ZERO,
        vec![EntityType::LwPolyline(poly)],
    );
    let br = scene.session.document.block_records.get("ASSOC_HATCH").unwrap();
    let (definition, boundary) = (br.handle, br.entity_handles[0]);
    let mut doc = scene.session.document;
    let corners = [
        Vector2::new(0., 0.),
        Vector2::new(2., 0.),
        Vector2::new(2., 5.),
        Vector2::new(0., 5.),
    ];
    let mut path = BoundaryPath::external();
    for (start, end) in corners.iter().zip(corners.iter().cycle().skip(1)) {
        path.add_edge(BoundaryEdge::Line(LineEdge {
            start: *start,
            end: *end,
        }));
    }
    path.add_boundary_handle(boundary);
    let mut hatch = Hatch::solid();
    hatch.paths.push(path);
    let mut hatch_entity = EntityType::Hatch(Box::new(hatch));
    hatch_entity.common_mut().owner_handle = definition;
    let hatch_handle = doc.add_entity(hatch_entity).unwrap();
    let parameter = linear(&mut doc, definition);
    create_with_frame(
        &mut doc,
        definition,
        Kind::Stretch,
        parameter,
        &[boundary],
        DVec3::ZERO,
        Some([DVec3::new(1.5, -1., 0.), DVec3::new(2.5, 6., 0.)]),
    )
    .unwrap();
    let baseline = doc.clone();
    evaluate(
        &mut doc,
        &baseline,
        definition,
        parameter,
        DVec3::new(13., 0., 0.),
    )
    .unwrap();
    assert_eq!(
        stretch::control_points(doc.get_entity(hatch_handle).unwrap()).unwrap(),
        [
            DVec3::ZERO,
            DVec3::new(5., 0., 0.),
            DVec3::new(5., 5., 0.),
            DVec3::new(0., 5., 0.),
        ]
    );
}

#[test]
fn block_stretch_accepts_point_parameters_and_freezes_endpoint_membership() {
    let (mut doc, definition, targets) = fixture();
    let parameter = point::create(&mut doc, definition, Vector3::ZERO, Vector3::UNIT_Y).unwrap();
    let action = create_with_frame(
        &mut doc,
        definition,
        Kind::Stretch,
        parameter,
        &targets[..1],
        DVec3::ZERO,
        Some([DVec3::new(1.5, -1., 0.), DVec3::new(2.5, 1., 0.)]),
    )
    .unwrap();
    let baseline = doc.clone();
    for value in [DVec3::new(2., 3., 0.), DVec3::new(4., 5., 0.)] {
        evaluate(&mut doc, &baseline, definition, parameter, value).unwrap();
        let EntityType::Line(line) = doc.get_entity(targets[0]).unwrap() else {
            panic!()
        };
        assert_eq!(line.start, Vector3::UNIT_X);
        assert_eq!(line.end, Vector3::new(2. + value.x, value.y, 0.));
        assert_eq!(doc.objects[&action], baseline.objects[&action]);
    }
}

#[test]
fn block_polygon_stretch_frames_bind_concave_regions_and_replace_atomically() {
    let mut scene = Scene::new();
    scene.define_block_raw(
        "POLYGON_FRAME",
        Vector3::ZERO,
        vec![EntityType::Line(document::entities::Line::from_points(
            Vector3::new(0.5, 3., 0.),
            Vector3::new(3., 3., 0.),
        ))],
    );
    let record = scene.session.document.block_records.get("POLYGON_FRAME").unwrap();
    let (definition, targets) = (record.handle, record.entity_handles.clone());
    let mut doc = scene.session.document;
    let parameter = linear(&mut doc, definition);
    let frame = vec![
        DVec3::ZERO,
        DVec3::new(4., 0., 0.),
        DVec3::new(4., 1., 0.),
        DVec3::new(1., 1., 0.),
        DVec3::new(1., 4., 0.),
        DVec3::new(0., 4., 0.),
    ];
    let action = create_with_frame_points(
        &mut doc,
        definition,
        Kind::Stretch,
        parameter,
        None,
        &targets,
        DVec3::ZERO,
        Some(&frame),
        None,
    )
    .unwrap();
    let ObjectType::DynamicBlock(object) = &doc.objects[&action] else {
        panic!()
    };
    let DynamicBlockData::StretchAction(native) = &object.data else {
        panic!()
    };
    assert_eq!(native.points.len(), 6);
    assert_eq!(native.handles[0].indexes, vec![0]);
    let baseline = doc.clone();
    for reopened in [
        baseline.clone(),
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
        assert_eq!(reopened.objects[&action], baseline.objects[&action]);
        let mut changed = reopened.clone();
        for distance in [12., 14.] {
            evaluate(
                &mut changed,
                &reopened,
                definition,
                parameter,
                DVec3::new(distance, 0., 0.),
            )
            .unwrap();
            let EntityType::Line(line) = changed.get_entity(targets[0]).unwrap() else {
                panic!()
            };
            assert_eq!(line.start, Vector3::new(distance - 9.5, 3., 0.));
            assert_eq!(line.end, Vector3::new(3., 3., 0.));
        }
    }
    for bad in [
        vec![DVec3::ZERO, DVec3::X, DVec3::new(2., 0., 0.)],
        vec![
            DVec3::ZERO,
            DVec3::new(2., 2., 0.),
            DVec3::new(0., 2., 0.),
            DVec3::new(2., 0., 0.),
        ],
        vec![DVec3::ZERO, DVec3::X, DVec3::new(0., 1., 1.)],
        vec![DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::X],
    ] {
        assert!(retarget_frame_points(&mut doc, definition, action, &targets, Some(&bad)).is_err());
        assert_eq!(doc, baseline);
    }
    let triangle = vec![
        DVec3::new(2., 2., 0.),
        DVec3::new(4., 2., 0.),
        DVec3::new(3., 4., 0.),
    ];
    assert!(
        retarget_frame_points(&mut doc, definition, action, &targets, Some(&triangle)).unwrap()
    );
    let ObjectType::DynamicBlock(object) = &doc.objects[&action] else {
        panic!()
    };
    let DynamicBlockData::StretchAction(native) = &object.data else {
        panic!()
    };
    assert_eq!(native.points.len(), 3);
    assert_eq!(native.handles[0].indexes, vec![1]);
    assert_eq!(native.action.dependencies, targets);
}

#[test]
fn polar_stretch_rotates_and_extends_separate_selections_with_native_overrides() {
    // A rotation-only override must restore the saved frame membership when cleared.
    let (mut partial, def, partial_targets, _, partial_action) = polar_stretch_fixture();
    let original = partial.objects[&partial_action].clone();
    options::set_rotate_only(&mut partial, def, partial_action, &partial_targets).unwrap();
    let ObjectType::DynamicBlock(object) = &partial.objects[&partial_action] else {
        panic!()
    };
    let DynamicBlockData::PolarStretchAction(native) = &object.data else {
        panic!()
    };
    assert!(native.bindings.is_empty());
    options::set_rotate_only(&mut partial, def, partial_action, &[]).unwrap();
    assert_eq!(partial.objects[&partial_action], original);
    let mut scene = Scene::new();
    scene.define_block_raw(
        "POLAR_GROUPS",
        Vector3::ZERO,
        vec![
            EntityType::Line(document::entities::Line::from_points(
                Vector3::ZERO,
                Vector3::new(10., 0., 0.),
            )),
            EntityType::Line(document::entities::Line::from_points(
                Vector3::new(1., 1., 0.),
                Vector3::new(2., 1., 0.),
            )),
            EntityType::Circle(document::entities::Circle::from_center_radius(
                Vector3::new(10., 2., 0.),
                1.,
            )),
            EntityType::Point(document::entities::Point::from_coords(4., 4., 0.)),
        ],
    );
    let record = scene.session.document.block_records.get("POLAR_GROUPS").unwrap();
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
        &targets[..3],
        DVec3::ZERO,
        Some([DVec3::new(9., -1., 0.), DVec3::new(11., 1., 0.)]),
    )
    .unwrap();
    assert!(options::set_rotate_only(&mut doc, definition, action, &targets[1..2]).unwrap());
    assert!(!options::set_rotate_only(&mut doc, definition, action, &targets[1..2]).unwrap());
    let before = doc.clone();
    assert!(options::set_rotate_only(&mut doc, definition, action, &targets[3..]).is_err());
    assert_eq!(doc, before);
    options::set(&mut doc, definition, action, 2., 0.).unwrap();
    let baseline = doc.clone();
    for reopened in [
        baseline.clone(),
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
        assert_eq!(reopened.objects[&action], baseline.objects[&action]);
        let mut changed = reopened.clone();
        evaluate(
            &mut changed,
            &reopened,
            definition,
            parameter,
            DVec3::new(0., 15., 0.),
        )
        .unwrap();
        let EntityType::Line(stretched) = changed.get_entity(targets[0]).unwrap() else {
            panic!()
        };
        assert!((stretched.start - Vector3::ZERO).length() < 1e-10);
        assert!((stretched.end - Vector3::new(0., 20., 0.)).length() < 1e-10);
        let EntityType::Line(rotated) = changed.get_entity(targets[1]).unwrap() else {
            panic!()
        };
        assert!((rotated.start - Vector3::new(-1., 1., 0.)).length() < 1e-10);
        assert!((rotated.end - Vector3::new(-1., 2., 0.)).length() < 1e-10);
        let EntityType::Circle(moved) = changed.get_entity(targets[2]).unwrap() else {
            panic!()
        };
        assert!((moved.center - Vector3::new(-2., 20., 0.)).length() < 1e-10);
        assert_eq!(
            changed.get_entity(targets[3]),
            reopened.get_entity(targets[3])
        );
        evaluate(
            &mut changed,
            &reopened,
            definition,
            parameter,
            DVec3::new(10., 0., 0.),
        )
        .unwrap();
        for target in &targets {
            assert_eq!(changed.get_entity(*target), reopened.get_entity(*target));
        }
        let mut source = reopened.clone();
        let insert = source
            .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
                "POLAR_GROUPS",
                Vector3::ZERO,
            ))))
            .unwrap();
        let changed = instance::evaluate(&source, insert, parameter, DVec3::new(0., 15., 0.))
            .unwrap()
            .unwrap();
        let EntityType::Insert(reference) = changed.get_entity(insert).unwrap() else {
            panic!()
        };
        let members = &changed
            .block_records
            .get(&reference.block_name)
            .unwrap()
            .entity_handles;
        let EntityType::Line(rotated) = changed.get_entity(members[1]).unwrap() else {
            panic!()
        };
        assert!((rotated.start - Vector3::new(-1., 1., 0.)).length() < 1e-10);
    }
    options::set(
        &mut doc,
        definition,
        action,
        2.,
        std::f64::consts::FRAC_PI_2,
    )
    .unwrap();
    let baseline = doc.clone();
    evaluate(
        &mut doc,
        &baseline,
        definition,
        parameter,
        DVec3::new(0., 15., 0.),
    )
    .unwrap();
    let EntityType::Line(stretched) = doc.get_entity(targets[0]).unwrap() else {
        panic!()
    };
    assert!((stretched.end - Vector3::new(-10., 10., 0.)).length() < 1e-10);
    let EntityType::Line(rotated) = doc.get_entity(targets[1]).unwrap() else {
        panic!()
    };
    assert!((rotated.start - Vector3::new(-1., 1., 0.)).length() < 1e-10);
    let mut reset = baseline.clone();
    assert!(options::set_rotate_only(&mut reset, definition, action, &[]).unwrap());
    let ObjectType::DynamicBlock(object) = &reset.objects[&action] else {
        panic!()
    };
    let DynamicBlockData::PolarStretchAction(native) = &object.data else {
        panic!()
    };
    assert!(native.handles.is_empty());
    assert_eq!(native.action.dependencies, targets[..3]);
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

/// The member starts at centre (4,3) with radius 2; the parameter is ten units
/// long and is driven to twenty, so the move shifts ten and the scale doubles.
fn chained_outcome(move_names_scale: bool, scale_names_move: bool) -> (DVec3, f64) {
    let (mut doc, def, parameter, member, move_action, scale_action) = chained_pair();
    if move_names_scale {
        chain_after(&mut doc, move_action, scale_action);
    }
    if scale_names_move {
        chain_after(&mut doc, scale_action, move_action);
    }
    drive(&mut doc, def, parameter, member)
}

/// An action that names a follow-up action is a chain, and the chain says which
/// action's effect the next one works on: running them the other way round gives
/// different geometry. A parameter that declares its actions chained has to
/// evaluate rather than be refused, because that declaration is the only record
/// of the order the operator chose.
#[test]
fn a_chained_parameter_runs_its_actions_in_the_order_the_chain_names() {
    let chained = chained_outcome(true, false);
    let built_in_order = chained_outcome(false, false);
    let reversed = chained_outcome(false, true);
    assert_eq!(
        built_in_order,
        (DVec3::new(28., 6., 0.), 4.),
        "move then scale doubles the member where the move left it"
    );
    assert_eq!(
        chained, built_in_order,
        "a chain that names the order the actions were built in asks for nothing else"
    );
    assert_eq!(
        reversed,
        (DVec3::new(18., 6., 0.), 4.),
        "chained the other way round, the scale runs first and the move carries the doubled member"
    );
}

/// A chain names its follow-up by the node the evaluation graph gives that action,
/// which is the identity a saved file carries, rather than by the object's address
/// in this document. A name that is only an address is a chain this definition
/// cannot resolve, so it says which.
#[test]
fn a_chain_names_the_graph_node_rather_than_the_object_address() {
    let (mut doc, def, parameter, _member, move_action, scale_action) = chained_pair();
    let address = scale_action.value() as i32;
    assert_ne!(
        address,
        chain_id(&doc, scale_action),
        "the graph gives this action a node of its own"
    );
    action_object_mut(&mut doc, move_action).action_ids = vec![address];
    let baseline = doc.clone();
    let error = evaluate(&mut doc, &baseline, def, parameter, DVec3::new(20., 0., 0.)).unwrap_err();
    assert_eq!(error, "An action chain names an object outside this block.");
}

#[test]
fn an_action_can_retain_a_block_element_tag_alongside_its_follow_up() {
    let (mut doc, def, parameter, member, move_action, scale_action) = chained_pair();
    let tagged = authoring::members(&doc, def)
        .into_iter()
        .find(|handle| *handle != member)
        .unwrap();
    let tag = 6300;
    authoring::set_entity_tag(&mut doc, tagged, authoring::element_tag(tag, tagged));
    let move_id = chain_id(&doc, move_action);
    action_object_mut(&mut doc, scale_action).action_ids = vec![tag, move_id];

    assert_eq!(
        drive(&mut doc, def, parameter, member),
        (DVec3::new(18., 6., 0.), 4.)
    );
    assert_eq!(
        super::chain::labels(&doc, def, scale_action),
        Some(vec!["Move".into()])
    );
    assert_eq!(action_object(&doc, scale_action).action_ids, [tag, move_id]);
}

/// A chain is a record in the file rather than a fact about the document that
/// wrote it: written to both formats and read back, the same two actions still run
/// in the order the chain names, because the graph node each action is known by
/// comes back with it.
#[test]
fn a_chain_keeps_its_order_through_the_saved_file() {
    let (mut doc, def, parameter, member, move_action, scale_action) = chained_pair();
    chain_after(&mut doc, scale_action, move_action);
    let files = [
        DxfReader::from_reader(Cursor::new(DxfWriter::new(&doc).write_to_vec().unwrap()))
            .unwrap()
            .read()
            .unwrap(),
        DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
            .read()
            .unwrap(),
    ];
    for mut reopened in files {
        let saved = actions(&reopened, def)
            .into_iter()
            .find(|(handle, _, _, _)| *handle == scale_action)
            .map(|(_, action, _, _)| action.action_ids.clone())
            .expect("the scale action came back with the definition");
        assert_eq!(
            saved,
            vec![chain_id(&reopened, move_action)],
            "the saved chain names the follow-up by the node it keeps"
        );
        assert_eq!(
            drive(&mut reopened, def, parameter, member),
            (DVec3::new(18., 6., 0.), 4.),
            "the chain read back from the file still runs the scale before the move"
        );
    }
}

/// A file that carries no evaluation expression leaves every action at node 0,
/// which is the id for "no node" rather than one two chains could both answer to.
/// With nothing to name, the actions keep the order the graph lists; a chain is
/// not the only thing a definition has to evaluate.
#[test]
fn actions_that_carry_no_evaluation_node_still_run_in_the_graph_order() {
    let (mut doc, def, parameter, member, move_action, scale_action) = chained_pair();
    set_chain_id(&mut doc, move_action, 0);
    set_chain_id(&mut doc, scale_action, 0);
    assert_eq!(
        drive(&mut doc, def, parameter, member),
        (DVec3::new(28., 6., 0.), 4.),
        "the move still runs before the scale, in the order the graph lists them"
    );
}

/// Two actions that answer to the same node make the chain ambiguous: naming that
/// node does not say which action runs next, so it says which rather than picking.
#[test]
fn a_chain_that_two_actions_answer_to_is_refused() {
    let (mut doc, def, parameter, _member, move_action, scale_action) = chained_pair();
    let shared = chain_id(&doc, move_action);
    set_chain_id(&mut doc, scale_action, shared);
    chain_after(&mut doc, move_action, scale_action);
    let baseline = doc.clone();
    let error = evaluate(&mut doc, &baseline, def, parameter, DVec3::new(20., 0., 0.)).unwrap_err();
    assert_eq!(error, "An action chain names more than one action.");
}

#[test]
fn array_and_scale_use_the_authored_order_after_reload() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let scale = add_action(&mut doc, def, parameter, handles[1], Kind::Scale);
    let array = create_array(
        &mut doc,
        def,
        parameter,
        &[handles[1]],
        DVec3::ZERO,
        10.,
        1.,
    )
    .unwrap();
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    for (head, next, expected) in [
        (scale, array, [8., 18.]),
        (array, scale, [8., 28.]),
    ] {
        let mut authored = doc.clone();
        let name = action_object(&authored, next).element.name.clone();
        assert!(super::chain::set_by_name(&mut authored, def, head, &name).unwrap());
        for extension in ["dwg", "dxf"] {
            let bytes = crate::io::save_to_bytes(&authored, extension, authored.version).unwrap();
            let reopened =
                crate::io::load_bytes(&format!("array-chain.{extension}"), bytes).unwrap();
            let evaluated = instance::evaluate(&reopened, insert, parameter, DVec3::X * 20.)
                .unwrap()
                .unwrap();
            let EntityType::Insert(reference) = evaluated.get_entity(insert).unwrap() else {
                panic!()
            };
            let mut positions: Vec<_> = evaluated
                .entities_in_block(&reference.block_name)
                .filter_map(|entity| match entity {
                    EntityType::Circle(circle) => {
                        assert_eq!(circle.center.y, 6.);
                        assert_eq!(circle.radius, 4.);
                        Some(circle.center.x)
                    }
                    _ => None,
                })
                .collect();
            positions.sort_by(f64::total_cmp);
            assert_eq!(positions, expected);
            let refreshed = instance::refresh(&evaluated, def).unwrap();
            assert_eq!(
                refreshed
                    .block_records
                    .get(&reference.block_name)
                    .unwrap()
                    .entity_handles,
                evaluated
                    .block_records
                    .get(&reference.block_name)
                    .unwrap()
                    .entity_handles
            );
        }
    }
}

/// A chain the evaluator could not run is not a chain the operator can write, so
/// the shapes the order refuses are refused here too, and the record is left as it
/// was. An action without a graph node cannot be named as a follow-up.
#[test]
fn a_chain_refuses_an_unnamed_node_and_can_join_an_existing_sequence() {
    let (mut doc, def, parameter, member, move_action, scale_action) = chained_pair();
    let scale_node = chain_id(&doc, scale_action);
    set_chain_id(&mut doc, scale_action, 0);
    assert_eq!(
        super::chain::set(&mut doc, def, move_action, Some(scale_action)).unwrap_err(),
        "Select a follow-up action the evaluation graph names."
    );
    set_chain_id(&mut doc, scale_action, scale_node);
    assert!(super::chain::set(&mut doc, def, move_action, Some(scale_action)).unwrap());
    let extra = add_action(&mut doc, def, parameter, member, Kind::Move);
    assert!(super::chain::set(&mut doc, def, extra, Some(scale_action)).unwrap());
    assert_eq!(
        drive(&mut doc, def, parameter, member),
        (DVec3::new(48., 6., 0.), 4.)
    );
}

#[test]
fn stretch_and_scale_follow_the_authored_order_with_frozen_vertices() {
    let (mut doc, def, targets, parameter, stretch) = stretch_fixture();
    let scale = add_action(&mut doc, def, parameter, targets[0], Kind::Scale);
    let driver = all_parameters(&doc, def)
        .into_iter()
        .find(|p| p.handle == parameter)
        .unwrap()
        .id;
    action_object_mut(&mut doc, stretch).action_ids = vec![driver];
    for (head, next, expected_end) in [(stretch, scale, 40.), (scale, stretch, 30.)] {
        let mut authored = doc.clone();
        let name = action_object(&authored, next).element.name.clone();
        assert!(super::chain::set_by_name(&mut authored, def, head, &name).unwrap());
        assert_eq!(
            action_object(&authored, stretch).action_ids.first(),
            Some(&driver)
        );
        let mut evaluated = authored.clone();
        evaluate(&mut evaluated, &authored, def, parameter, DVec3::X * 20.).unwrap();
        let EntityType::Line(line) = evaluated.get_entity(targets[0]).unwrap() else {
            panic!()
        };
        assert_eq!(line.start, Vector3::ZERO);
        assert_eq!(line.end, Vector3::UNIT_X * expected_end);
    }
}

/// Naming a follow-up action is the authoring route to the order: what it writes
/// is the same chain a saved file carries, so it has to give the same geometry.
#[test]
fn naming_a_follow_up_action_reorders_the_actions_the_way_the_operator_chose() {
    let (mut doc, def, parameter, member, move_action, scale_action) = chained_pair();
    assert!(super::chain::set(&mut doc, def, scale_action, Some(move_action)).unwrap());
    assert_eq!(
        actions(&doc, def)
            .into_iter()
            .find(|(handle, ..)| *handle == scale_action)
            .unwrap()
            .1
            .action_ids,
        vec![chain_id(&doc, move_action)],
        "the chain names the follow-up by the node the graph gives it"
    );
    let staged = doc.clone();
    assert_eq!(
        drive(&mut doc, def, parameter, member),
        (DVec3::new(18., 6., 0.), 4.),
        "the chained scale runs before the move it hands its result to"
    );
    let mut cleared = staged;
    assert!(super::chain::set(&mut cleared, def, scale_action, None).unwrap());
    assert_eq!(
        drive(&mut cleared, def, parameter, member),
        (DVec3::new(28., 6., 0.), 4.),
        "clearing the chain hands the order back to the graph"
    );
}

/// A chain is a name inside one definition, so the shapes that could not be
/// resolved are refused where the operator writes them rather than at evaluation,
/// and a refusal leaves the action's own chain list alone.
#[test]
fn an_action_chains_only_to_another_action_of_the_same_definition() {
    let (mut doc, def, _parameter, _member, move_action, scale_action) = chained_pair();
    assert_eq!(
        super::chain::set(&mut doc, def, move_action, Some(Handle::NULL)).unwrap_err(),
        "Select a follow-up action belonging to the active block definition."
    );
    assert_eq!(
        super::chain::set(&mut doc, def, move_action, Some(move_action)).unwrap_err(),
        "An action cannot chain to itself."
    );
    assert_eq!(
        super::chain::set(&mut doc, def, Handle::NULL, Some(scale_action)).unwrap_err(),
        "Select an action belonging to the active block definition."
    );
    assert!(
        actions(&doc, def)
            .into_iter()
            .find(|(handle, ..)| *handle == move_action)
            .unwrap()
            .1
            .action_ids
            .is_empty(),
        "a refused chain leaves nothing half written"
    );
}

/// Two actions that chain each other have no first action, so there is no order
/// for the chains to decide. Evaluating them is still well defined: the pair
/// keeps the order the evaluation graph lists instead of hanging on a loop.
#[test]
fn actions_that_chain_each_other_keep_the_order_the_graph_lists() {
    assert_eq!(
        chained_outcome(true, true),
        chained_outcome(false, false),
        "a chain that loops back on itself has no head, so nothing is reordered"
    );
}

#[test]
fn a_retained_loop_releases_its_exits_in_order_before_their_join() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let member = handles[1];
    let join = add_action(&mut doc, def, parameter, member, Kind::Move);
    let move_exit = add_action(&mut doc, def, parameter, member, Kind::Move);
    let scale_exit = add_action(&mut doc, def, parameter, member, Kind::Scale);
    let first = add_action(&mut doc, def, parameter, member, Kind::Move);
    let second = add_action(&mut doc, def, parameter, member, Kind::Move);
    let independent = add_action(&mut doc, def, parameter, member, Kind::Move);
    chain_names(&mut doc, first, &[second, scale_exit, move_exit]);
    chain_after(&mut doc, second, first);
    chain_after(&mut doc, independent, scale_exit);
    chain_after(&mut doc, scale_exit, join);
    chain_after(&mut doc, move_exit, join);
    for extension in ["dwg", "dxf"] {
        let bytes = crate::io::save_to_bytes(&doc, extension, doc.version).unwrap();
        let mut reopened =
            crate::io::load_bytes(&format!("cycle-exits.{extension}"), bytes).unwrap();
        assert_eq!(
            drive(&mut reopened, def, parameter, member),
            (DVec3::new(88., 6., 0.), 4.)
        );
    }
}

#[test]
fn independent_retained_loops_keep_their_interleaved_graph_order() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let member = handles[1];
    let a = add_action(&mut doc, def, parameter, member, Kind::Move);
    let b = add_action(&mut doc, def, parameter, member, Kind::Scale);
    let c = add_action(&mut doc, def, parameter, member, Kind::Move);
    let d = add_action(&mut doc, def, parameter, member, Kind::Scale);
    chain_after(&mut doc, a, c);
    chain_after(&mut doc, c, a);
    chain_after(&mut doc, b, d);
    chain_after(&mut doc, d, b);
    assert_eq!(
        drive(&mut doc, def, parameter, member),
        (DVec3::new(76., 12., 0.), 8.)
    );
}

/// A shared follow-up sees the effects of both predecessors, once.
#[test]
fn two_chains_join_before_applying_their_shared_follow_up_once() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let first_move = add_action(&mut doc, def, parameter, handles[1], Kind::Move);
    let second_move = add_action(&mut doc, def, parameter, handles[1], Kind::Move);
    let scale_action = add_action(&mut doc, def, parameter, handles[1], Kind::Scale);
    mark_chained(&mut doc, parameter);
    chain_after(&mut doc, first_move, scale_action);
    chain_after(&mut doc, second_move, scale_action);
    assert_eq!(
        drive(&mut doc, def, parameter, handles[1]),
        (DVec3::new(48., 6., 0.), 4.)
    );
}

#[test]
fn nested_arrays_reserve_the_full_copy_budget_atomically() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let first = create_array(&mut doc, def, parameter, &[handles[1]], DVec3::ZERO, 1., 1.).unwrap();
    let second =
        create_array(&mut doc, def, parameter, &[handles[1]], DVec3::ZERO, 2., 1.).unwrap();
    chain_after(&mut doc, first, second);
    let baseline = doc.clone();
    assert_eq!(
        evaluate(&mut doc, &baseline, def, parameter, DVec3::X * 1_000.),
        Err(super::array::LIMIT_ERROR)
    );
    assert_eq!(doc, baseline);
}

/// Sibling actions use the stored list order when both become eligible.
#[test]
fn retained_follow_up_branches_run_in_list_order_after_reload() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let head = add_action(&mut doc, def, parameter, handles[1], Kind::Move);
    let first = add_action(&mut doc, def, parameter, handles[1], Kind::Move);
    let second = add_action(&mut doc, def, parameter, handles[1], Kind::Scale);
    mark_chained(&mut doc, parameter);
    chain_names(&mut doc, head, &[second, first, second]);
    for extension in ["dwg", "dxf"] {
        let bytes = crate::io::save_to_bytes(&doc, extension, doc.version).unwrap();
        let mut saved =
            crate::io::load_bytes(&format!("branched-chain.{extension}"), bytes).unwrap();
        assert_eq!(
            drive(&mut saved, def, parameter, handles[1]),
            (DVec3::new(38., 6., 0.), 4.)
        );
    }
}

#[test]
fn an_authored_follow_up_cannot_close_a_retained_branch_loop() {
    let (mut doc, def, parameter, member, head, first) = chained_pair();
    let second = add_action(&mut doc, def, parameter, member, Kind::Move);
    chain_names(&mut doc, head, &[first, second]);
    let before = doc.clone();
    assert_eq!(
        super::chain::set(&mut doc, def, second, Some(head)),
        Err("An action chain cannot loop back to the action that started it.")
    );
    assert_eq!(doc, before);
}

#[test]
fn action_follow_up_list_preserves_literal_names_and_retained_metadata() {
    let (mut doc, def, parameter, member, head, first) = chained_pair();
    let second = add_action(&mut doc, def, parameter, member, Kind::Move);
    let names = ["  Move, north  ", r#"[Scale "north"]"#];
    action_object_mut(&mut doc, first).element.name = names[0].into();
    action_object_mut(&mut doc, second).element.name = names[1].into();
    let driver = all_parameters(&doc, def)
        .into_iter()
        .find(|p| p.handle == parameter)
        .unwrap()
        .id;
    action_object_mut(&mut doc, head).action_ids = vec![driver];
    let input = serde_json::to_string(&names).unwrap();
    assert!(super::chain::set_by_name(&mut doc, def, head, &input).unwrap());
    let expected = vec![driver, chain_id(&doc, first), chain_id(&doc, second)];
    assert_eq!(action_object(&doc, head).action_ids, expected);
    assert_eq!(super::chain::labels(&doc, def, head).unwrap(), names);
    for extension in ["dwg", "dxf"] {
        let bytes = crate::io::save_to_bytes(&doc, extension, doc.version).unwrap();
        let mut saved =
            crate::io::load_bytes(&format!("authored-branches.{extension}"), bytes).unwrap();
        assert_eq!(action_object(&saved, head).action_ids, expected);
        assert!(!super::chain::set_by_name(&mut saved, def, head, &input).unwrap());
        assert!(super::chain::set_by_name(&mut saved, def, head, "[]").unwrap());
        assert_eq!(action_object(&saved, head).action_ids, [driver]);
    }
}

#[test]
fn a_named_array_of_an_array_passes_every_copy_to_its_follow_up_once() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let first = create_array(&mut doc, def, parameter, &[handles[1]], DVec3::ZERO, 5., 1.).unwrap();
    let second = create_array(
        &mut doc,
        def,
        parameter,
        &[handles[1]],
        DVec3::ZERO,
        10.,
        1.,
    )
    .unwrap();
    let scale = add_action(&mut doc, def, parameter, handles[1], Kind::Scale);
    chain_after(&mut doc, first, second);
    chain_after(&mut doc, second, scale);
    let baseline = doc.clone();
    evaluate(&mut doc, &baseline, def, parameter, DVec3::X * 20.).unwrap();
    let mut ids = std::collections::BTreeSet::new();
    let mut positions: Vec<_> = doc
        .entities_in_block("ACTIONS")
        .filter_map(|entity| match entity {
            EntityType::Circle(circle) => {
                assert!(ids.insert(authoring::element_id(entity).unwrap()));
                assert_eq!(circle.center.y, 6.);
                assert_eq!(circle.radius, 4.);
                Some(circle.center.x)
            }
            _ => None,
        })
        .collect();
    positions.sort_by(f64::total_cmp);
    assert_eq!(
        positions,
        [8., 18., 28., 28., 38., 38., 48., 58.]
    );
}

#[test]
fn polar_stretch_and_move_follow_the_authored_order_after_reload() {
    let (mut doc, def, targets, parameter, polar) = polar_stretch_fixture();
    let movement = add_action(&mut doc, def, parameter, targets[0], Kind::Move);
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "POLAR_STRETCH",
            Vector3::ZERO,
        ))))
        .unwrap();
    for (head, next, expected_y) in [(polar, movement, 11.), (movement, polar, -9.)] {
        let mut authored = doc.clone();
        let name = action_object(&authored, next).element.name.clone();
        assert!(super::chain::set_by_name(&mut authored, def, head, &name).unwrap());
        for extension in ["dwg", "dxf"] {
            let bytes = crate::io::save_to_bytes(&authored, extension, authored.version).unwrap();
            let reopened =
                crate::io::load_bytes(&format!("polar-chain.{extension}"), bytes).unwrap();
            let changed = instance::evaluate(&reopened, insert, parameter, DVec3::Y * 10.)
                .unwrap()
                .unwrap();
            let EntityType::Insert(reference) = changed.get_entity(insert).unwrap() else {
                panic!()
            };
            let line = changed
                .entities_in_block(&reference.block_name)
                .find_map(|e| {
                    if let EntityType::Line(line) = e {
                        Some(line)
                    } else {
                        None
                    }
                })
                .unwrap();
            assert!(v(line.start).distance(DVec3::new(-10., expected_y, 0.)) < 1e-8);
        }
    }
}

/// Nought is the id a file leaves on an action that carries no evaluation
/// expression, so a row reading a chain back cannot treat it as a node: several
/// actions of such a definition sit on that same default, and naming one of them
/// would show the operator a chain the definition never recorded.
#[test]
fn a_chain_that_names_no_node_reads_back_as_no_chain() {
    let (mut doc, def, parameter, _member, move_action, scale_action) = chained_pair();
    set_chain_id(&mut doc, scale_action, 0);
    action_object_mut(&mut doc, move_action).action_ids = vec![0];
    assert_eq!(
        super::chain::labels(&doc, def, move_action),
        Some(vec![]),
        "the row shows no chain rather than the action left on the default node"
    );
    assert_eq!(
        super::chain::labels(&doc, def, parameter),
        None,
        "a parameter has no chain of its own to show"
    );
}

/// The row is the only place the operator spells the follow-up out, so two actions
/// that carry one name cannot be told apart: the write refuses instead of chaining
/// to whichever one the evaluation graph happens to list first.
#[test]
fn a_name_that_two_actions_carry_cannot_be_chained_to() {
    let (mut doc, def, _parameter, _member, move_action, scale_action) = chained_pair();
    let name = action_object(&doc, move_action).element.name.clone();
    action_object_mut(&mut doc, scale_action).element.name = name.clone();
    let baseline = doc.clone();
    assert_eq!(
        super::chain::set_by_name(&mut doc, def, move_action, &name),
        Err("Two actions in this block share that name.")
    );
    assert_eq!(doc, baseline, "an ambiguous name chains nothing");
}

/// Two actions that name each other have no first action, so the order they record is
/// one nothing runs: the chain that would close the loop is refused where it is written
/// rather than stored inert, which the row would otherwise show as a chosen order.
#[test]
fn a_chain_that_loops_back_to_the_action_that_started_it_is_refused() {
    let (mut doc, def, _parameter, _member, move_action, scale_action) = chained_pair();
    assert!(super::chain::set(&mut doc, def, move_action, Some(scale_action)).unwrap());
    let baseline = doc.clone();
    assert_eq!(
        super::chain::set(&mut doc, def, scale_action, Some(move_action)),
        Err("An action chain cannot loop back to the action that started it.")
    );
    assert_eq!(
        doc, baseline,
        "the refused link is not left half written on the second action"
    );
    assert_eq!(
        super::chain::set(&mut doc, def, scale_action, None),
        Ok(false),
        "an action that names nothing still has nothing to clear"
    );
    assert!(super::chain::set(&mut doc, def, move_action, None).unwrap());
    assert_eq!(
        super::chain::labels(&doc, def, move_action),
        Some(vec![]),
        "the row reads the cleared chain back as no chain"
    );
}

/// An action's name says what the action does. The definition's first Move is
/// `Move`, a second one of the same kind takes the lowest number above 1 still
/// free, and the count runs per kind rather than off a record slot.
#[test]
fn actions_are_named_for_their_kind_and_numbered_within_the_definition() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let member = handles[1];
    let first = add_action(&mut doc, def, parameter, member, Kind::Move);
    assert_eq!(
        action_object(&doc, first).element.name,
        "Move",
        "the first action of a kind carries the kind's own name"
    );
    let second = add_action(&mut doc, def, parameter, member, Kind::Move);
    assert_eq!(
        action_object(&doc, second).element.name,
        "Move2",
        "a second action of that kind is numbered within the definition"
    );
    let other = add_action(&mut doc, def, parameter, member, Kind::Scale);
    assert_eq!(
        action_object(&doc, other).element.name,
        "Scale",
        "the count runs per kind"
    );
    action_object_mut(&mut doc, first).element.name = "Move9".into();
    let third = add_action(&mut doc, def, parameter, member, Kind::Move);
    assert_eq!(
        action_object(&doc, third).element.name,
        "Move",
        "the kind's own name is used again once it is free"
    );
    let fourth = add_action(&mut doc, def, parameter, member, Kind::Move);
    assert_eq!(
        action_object(&doc, fourth).element.name,
        "Move3",
        "a number another action already carries is skipped"
    );
}

#[test]
fn chain_order_distinguishes_same_parameter_actions_from_other_graph_nodes() {
    let (mut doc, def, parameter, member, move_action, scale_action) = chained_pair();
    let other = linear(&mut doc, def);
    let other_action = add_action(&mut doc, def, other, member, Kind::Move);
    let other_id = all_parameters(&doc, def)
        .into_iter()
        .find(|p| p.handle == other)
        .unwrap()
        .id;
    let base = crate::scene::block_basepoint::create(&mut doc, def, Vector3::ZERO).unwrap();
    let lookup = crate::scene::block_lookup::create(&mut doc, def, Vector3::ZERO).unwrap();
    let ObjectType::DynamicBlock(base) = &doc.objects[&base] else {
        panic!()
    };
    let DynamicBlockData::BasePointParameter(base) = &base.data else {
        panic!()
    };
    let base_id = base.parameter.parameter.element.eval.node_id;
    let ObjectType::DynamicBlock(lookup) = &doc.objects[&lookup] else {
        panic!()
    };
    let DynamicBlockData::LookupParameter(lookup) = &lookup.data else {
        panic!()
    };
    let lookup_id = lookup.parameter.parameter.element.eval.node_id;
    let other_action_id = chain_id(&doc, other_action);
    let follow_up = chain_id(&doc, move_action);
    action_object_mut(&mut doc, scale_action).action_ids =
        vec![base_id, lookup_id, other_id, other_action_id, follow_up];
    let links = action_object_mut(&mut doc, scale_action).action_ids.clone();
    assert_eq!(
        drive(&mut doc, def, parameter, member),
        (DVec3::new(18., 6., 0.), 4.)
    );
    assert_eq!(action_object_mut(&mut doc, scale_action).action_ids, links);
}

#[test]
fn inactive_flip_with_retained_action_targets_does_not_block_other_parameters() {
    use super::super::block_orientation_parameter::Kind as O;
    let (mut doc, def, parameter, member, move_action, _) = chained_pair();
    let flip = orientation(&mut doc, def, O::Flip);
    let flip_action = create(&mut doc, def, Kind::Flip, flip, &[member], DVec3::ZERO).unwrap();
    action_object_mut(&mut doc, flip_action)
        .dependencies
        .push(move_action);
    let baseline = doc.clone();
    assert_eq!(
        drive(&mut doc, def, parameter, member),
        (DVec3::new(28., 6., 0.), 4.)
    );
    // Another action carries no frame: an active Flip keeps the link and
    // flips its member.
    let mut active = baseline.clone();
    assert!(evaluate_value(&mut active, &baseline, def, flip, Value::Flip(true)).unwrap());
    assert_eq!(
        action_object_mut(&mut active, flip_action).dependencies,
        action_object_mut(&mut baseline.clone(), flip_action).dependencies
    );
}

#[test]
fn flip_linear_frames_survive_reload_and_remain_reference_local() {
    use super::super::block_orientation_parameter::Kind as O;
    for testing in [false, true] {
        let (mut doc, def, targets) = fixture();
        let linear = distance::create(
            &mut doc,
            def,
            distance::Kind::Linear,
            Vector3::new(0., 2., 0.),
            Vector3::new(10., 2., 0.),
            Vector3::new(5., 4., 0.),
        )
        .unwrap();
        let move_action = create(
            &mut doc,
            def,
            Kind::Move,
            linear,
            &[targets[1]],
            DVec3::ZERO,
        )
        .unwrap();
        let flip = orientation(&mut doc, def, O::Flip);
        let flip_action =
            create(&mut doc, def, Kind::Flip, flip, &[targets[1]], DVec3::ZERO).unwrap();
        action_object_mut(&mut doc, flip_action)
            .dependencies
            .extend([linear, move_action]);
        let first = doc
            .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
                "ACTIONS",
                Vector3::ZERO,
            ))))
            .unwrap();
        let other = doc
            .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
                "ACTIONS",
                Vector3::UNIT_X * 40.,
            ))))
            .unwrap();
        let p = all_parameters(&doc, def)
            .into_iter()
            .find(|p| p.handle == linear)
            .unwrap();
        let baseline = doc.clone();
        let eval = |d: &Document, parameter, input| {
            if testing {
                instance::evaluate_test_value(d, &baseline, def, first, parameter, input)
            } else {
                instance::evaluate_value(d, first, parameter, input)
            }
            .unwrap()
            .unwrap()
        };
        doc = eval(&doc, linear, Value::Point(DVec3::new(12., 2., 0.)));
        doc = eval(&doc, flip, Value::Flip(true));
        doc = eval(&doc, linear, Value::Point(DVec3::new(15., -2., 0.)));
        let (cache_handle, cache_owner) = doc
            .objects
            .iter()
            .find_map(|(h, object)| match object {
                ObjectType::XRecord(record) if record.name == p.id.to_string() => {
                    Some((*h, record.owner))
                }
                _ => None,
            })
            .unwrap();
        for missing in [false, true] {
            let mut damaged = doc.clone();
            if missing {
                let ObjectType::Dictionary(dictionary) =
                    damaged.objects.get_mut(&cache_owner).unwrap()
                else {
                    panic!()
                };
                dictionary
                    .entries
                    .retain(|(_, handle)| *handle != cache_handle);
            } else {
                let ObjectType::XRecord(record) = damaged.objects.get_mut(&cache_handle).unwrap()
                else {
                    panic!()
                };
                record.entries_complete = false;
            }
            let before = damaged.clone();
            let result = if testing {
                instance::evaluate_test_value(
                    &damaged,
                    &baseline,
                    def,
                    first,
                    flip,
                    Value::Flip(false),
                )
            } else {
                instance::evaluate_value(&damaged, first, flip, Value::Flip(false))
            };
            assert!(
                result.is_err(),
                "damaged linked frames must not be replaced with defaults"
            );
            assert_eq!(damaged, before);
        }

        assert_eq!(
            instance::frame(&doc, other, &p).unwrap(),
            instance::ParameterFrame {
                base: p.base,
                end: p.end
            }
        );
        for extension in ["dwg", "dxf"] {
            let bytes = crate::io::save_to_bytes(&doc, extension, doc.version).unwrap();
            let saved = crate::io::load_bytes(&format!("flip-linear.{extension}"), bytes).unwrap();
            assert_eq!(
                instance::frame(&saved, first, &p).unwrap(),
                instance::ParameterFrame {
                    base: DVec3::new(0., -2., 0.),
                    end: DVec3::new(15., -2., 0.)
                }
            );
            let unflipped = eval(&saved, flip, Value::Flip(false));
            assert_eq!(
                instance::frame(&unflipped, first, &p).unwrap(),
                instance::ParameterFrame {
                    base: DVec3::new(0., 2., 0.),
                    end: DVec3::new(15., 2., 0.)
                }
            );
            let EntityType::Insert(reference) = unflipped.get_entity(first).unwrap() else {
                panic!()
            };
            let circle = unflipped
                .entities_in_block(&reference.block_name)
                .find_map(|e| {
                    if let EntityType::Circle(c) = e {
                        Some(c)
                    } else {
                        None
                    }
                })
                .unwrap();
            assert_eq!(circle.center, Vector3::new(9., 3., 0.));
            let reset = if testing {
                instance::reset_test(&saved, &baseline, def, first)
            } else {
                instance::reset(&saved, first)
            }
            .unwrap()
            .unwrap();
            assert_eq!(
                instance::frame(&reset, first, &p).unwrap(),
                instance::ParameterFrame {
                    base: p.base,
                    end: p.end
                }
            );
        }
    }
}

#[test]
fn flip_does_not_drop_unmanaged_parameter_targets() {
    use super::super::block_orientation_parameter::Kind as O;
    let (mut doc, def, targets) = fixture();
    // Off the flip axis (the x-axis), so reflecting it is not the identity.
    let linear = distance::create(
        &mut doc,
        def,
        distance::Kind::Linear,
        Vector3::new(0., 2., 0.),
        Vector3::new(10., 2., 0.),
        Vector3::new(5., 4., 0.),
    )
    .unwrap();
    create(
        &mut doc,
        def,
        Kind::Move,
        linear,
        &[targets[0]],
        DVec3::ZERO,
    )
    .unwrap();
    let flip = orientation(&mut doc, def, O::Flip);
    let flip_action = create(&mut doc, def, Kind::Flip, flip, &[targets[0]], DVec3::ZERO).unwrap();
    action_object_mut(&mut doc, flip_action)
        .dependencies
        .push(linear);
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    let baseline = doc.clone();
    assert_eq!(
        instance::evaluate_value(&doc, insert, flip, Value::Flip(true)).unwrap_err(),
        "This action targets another parameter or an unsupported native object."
    );
    assert_eq!(doc, baseline);
}

#[test]
fn active_flip_transports_linked_parameter_and_action_frames() {
    use super::super::block_orientation_parameter::Kind as O;
    let (mut doc, def, targets) = fixture();
    let linear = distance::create(
        &mut doc,
        def,
        distance::Kind::Linear,
        Vector3::new(0., 2., 0.),
        Vector3::new(10., 2., 0.),
        Vector3::new(5., 4., 0.),
    )
    .unwrap();
    let move_action = create(
        &mut doc,
        def,
        Kind::Move,
        linear,
        &[targets[1]],
        DVec3::ZERO,
    )
    .unwrap();
    let flip = orientation(&mut doc, def, O::Flip);
    let flip_action = create(&mut doc, def, Kind::Flip, flip, &[targets[1]], DVec3::ZERO).unwrap();
    action_object_mut(&mut doc, flip_action)
        .dependencies
        .extend([linear, move_action]);
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    let p = all_parameters(&doc, def)
        .into_iter()
        .find(|p| p.handle == linear)
        .unwrap();
    doc = instance::evaluate(&doc, insert, linear, DVec3::new(12., 2., 0.))
        .unwrap()
        .unwrap();
    doc = instance::evaluate_value(&doc, insert, flip, Value::Flip(true))
        .unwrap()
        .unwrap();
    let frame = instance::frame(&doc, insert, &p).unwrap();
    assert_eq!(frame.base, DVec3::new(0., -2., 0.));
    assert_eq!(frame.end, DVec3::new(12., -2., 0.));
    let EntityType::Insert(reference) = doc.get_entity(insert).unwrap() else {
        panic!()
    };
    let circle = doc
        .entities_in_block(&reference.block_name)
        .find_map(|e| {
            if let EntityType::Circle(c) = e {
                Some(c)
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(circle.center, Vector3::new(6., -3., 0.));
    doc = instance::evaluate(&doc, insert, linear, DVec3::new(15., -2., 0.))
        .unwrap()
        .unwrap();
    doc = instance::evaluate_value(&doc, insert, flip, Value::Flip(false))
        .unwrap()
        .unwrap();
    let frame = instance::frame(&doc, insert, &p).unwrap();
    assert_eq!(frame.base, DVec3::new(0., 2., 0.));
    assert_eq!(frame.end, DVec3::new(15., 2., 0.));
    let EntityType::Insert(reference) = doc.get_entity(insert).unwrap() else {
        panic!()
    };
    let circle = doc
        .entities_in_block(&reference.block_name)
        .find_map(|e| {
            if let EntityType::Circle(c) = e {
                Some(c)
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(circle.center, Vector3::new(9., 3., 0.));
}

#[test]
fn single_flip_transports_relocated_linear_grip_offsets() {
    use super::super::block_orientation_parameter::Kind as O;
    let (mut doc, def, targets) = fixture();
    let linear = linear(&mut doc, def);
    let action = create(
        &mut doc,
        def,
        Kind::Move,
        linear,
        &[targets[0]],
        DVec3::ZERO,
    )
    .unwrap();
    let flip = orientation(&mut doc, def, O::Flip);
    let flip_action = create(&mut doc, def, Kind::Flip, flip, &[targets[0]], DVec3::ZERO).unwrap();
    action_object_mut(&mut doc, flip_action)
        .dependencies
        .extend([linear, action]);
    let grip = crate::scene::block_grips::config::locations(&doc, def, linear)
        .unwrap()
        .remove(0);
    crate::scene::block_grips::config::set_location(
        &mut doc,
        def,
        linear,
        grip.role,
        grip.point + Vector3::UNIT_Y * 2.,
    )
    .unwrap();
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    let before = doc.clone();
    let flipped = instance::evaluate_value(&doc, insert, flip, Value::Flip(true))
        .unwrap()
        .unwrap();
    assert_eq!(doc, before);
    let parameter = all_parameters(&doc, def)
        .into_iter()
        .find(|p| p.handle == linear)
        .unwrap();
    let offset = |reference: &Document| {
        let value = instance::value(reference, insert, &parameter).unwrap();
        instance::action_grips(reference, &doc, def, insert, &parameter, value, false)
            .into_iter()
            .find(|marker| marker.role == grip.role)
            .unwrap()
            .offset
    };
    assert_eq!(offset(&doc), DVec3::Y * 2.);
    assert_eq!(offset(&flipped), -DVec3::Y * 2.);
    let edited = instance::evaluate_value(&flipped, insert, linear, Value::Point(DVec3::X * 15.))
        .unwrap()
        .unwrap();
    let unflipped = instance::evaluate_value(&edited, insert, flip, Value::Flip(false))
        .unwrap()
        .unwrap();
    assert_eq!(offset(&unflipped), DVec3::Y * 2.);
    assert_eq!(
        instance::frame(&unflipped, insert, &parameter).unwrap().end,
        DVec3::X * 15.
    );
}

#[test]
fn flip_uses_active_axis_after_incoming_moves_without_losing_linear_edits() {
    use super::super::block_orientation_parameter::Kind as O;
    for testing in [false, true] {
        for chained in [false, true] {
            let (mut doc, def, targets) = fixture();
            let child = distance::create(
                &mut doc,
                def,
                distance::Kind::Linear,
                Vector3::new(0., 2., 0.),
                Vector3::new(10., 2., 0.),
                Vector3::new(5., 4., 0.),
            )
            .unwrap();
            let linked =
                create(&mut doc, def, Kind::Move, child, &[targets[1]], DVec3::ZERO).unwrap();
            let flip = orientation(&mut doc, def, O::Flip);
            let ObjectType::DynamicBlock(o) = doc.objects.get_mut(&flip).unwrap() else {
                panic!()
            };
            let DynamicBlockData::FlipParameter(p) = &mut o.data else {
                panic!()
            };
            p.parameter.parameter.chain_actions = chained;
            let flip_action =
                create(&mut doc, def, Kind::Flip, flip, &[targets[1]], DVec3::ZERO).unwrap();
            action_object_mut(&mut doc, flip_action)
                .dependencies
                .extend([child, linked]);
            let parent = distance::create(
                &mut doc,
                def,
                distance::Kind::Linear,
                Vector3::new(0., 10., 0.),
                Vector3::new(0., 20., 0.),
                Vector3::UNIT_X,
            )
            .unwrap();
            let move_axis = create(
                &mut doc,
                def,
                Kind::Move,
                parent,
                &[targets[0]],
                DVec3::ZERO,
            )
            .unwrap();
            action_object_mut(&mut doc, move_axis).dependencies = vec![flip];
            let first = doc
                .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
                    "ACTIONS",
                    Vector3::ZERO,
                ))))
                .unwrap();
            let other = doc
                .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
                    "ACTIONS",
                    Vector3::UNIT_X * 40.,
                ))))
                .unwrap();
            let child_p = all_parameters(&doc, def)
                .into_iter()
                .find(|p| p.handle == child)
                .unwrap();
            let flip_p = all_parameters(&doc, def)
                .into_iter()
                .find(|p| p.handle == flip)
                .unwrap();
            let baseline = doc.clone();
            let eval = |d: &Document, parameter, input| {
                if testing {
                    instance::evaluate_test_value(d, &baseline, def, first, parameter, input)
                } else {
                    instance::evaluate_value(d, first, parameter, input)
                }
                .unwrap()
                .unwrap()
            };
            doc = eval(&doc, parent, Value::Point(DVec3::new(0., 24., 0.)));
            doc = eval(&doc, flip, Value::Flip(true));
            let initial_y = if chained { 6. } else { -2. };
            assert_eq!(
                instance::frame(&doc, first, &flip_p).unwrap().base,
                DVec3::Y * 4.
            );
            assert_eq!(
                instance::frame(&doc, first, &child_p).unwrap().base,
                DVec3::Y * initial_y
            );
            doc = eval(&doc, child, Value::Point(DVec3::new(15., initial_y, 0.)));
            doc = eval(&doc, parent, Value::Point(DVec3::new(0., 26., 0.)));
            let final_y = if chained { 10. } else { -2. };
            let current = instance::frame(&doc, first, &child_p).unwrap();
            assert_eq!(current.base, DVec3::Y * final_y);
            assert_eq!(current.end, DVec3::new(15., final_y, 0.));
            assert_eq!(
                instance::frame(&doc, other, &child_p).unwrap(),
                instance::ParameterFrame {
                    base: child_p.base,
                    end: child_p.end
                }
            );
            let EntityType::Insert(reference) = doc.get_entity(first).unwrap() else {
                panic!()
            };
            let circle = doc
                .entities_in_block(&reference.block_name)
                .find_map(|e| {
                    if let EntityType::Circle(c) = e {
                        Some(c)
                    } else {
                        None
                    }
                })
                .unwrap();
            assert_eq!(
                circle.center,
                Vector3::new(9., if chained { 9. } else { -3. }, 0.)
            );
            for extension in ["dwg", "dxf"] {
                let bytes = crate::io::save_to_bytes(&doc, extension, doc.version).unwrap();
                let saved =
                    crate::io::load_bytes(&format!("moving-flip.{extension}"), bytes).unwrap();
                assert_eq!(instance::frame(&saved, first, &child_p).unwrap(), current);
                let unflipped = eval(&saved, flip, Value::Flip(false));
                let frame = instance::frame(&unflipped, first, &child_p).unwrap();
                assert_eq!(frame.base, DVec3::new(0., 2., 0.));
                assert_eq!(frame.end, DVec3::new(15., 2., 0.));
                let EntityType::Insert(reference) = unflipped.get_entity(first).unwrap() else {
                    panic!()
                };
                let circle = unflipped
                    .entities_in_block(&reference.block_name)
                    .find_map(|e| {
                        if let EntityType::Circle(c) = e {
                            Some(c)
                        } else {
                            None
                        }
                    })
                    .unwrap();
                assert_eq!(circle.center, Vector3::new(9., 3., 0.));
                let reset = if testing {
                    instance::reset_test(&saved, &baseline, def, first)
                } else {
                    instance::reset(&saved, first)
                }
                .unwrap()
                .unwrap();
                assert_eq!(
                    instance::frame(&reset, first, &child_p).unwrap(),
                    instance::ParameterFrame {
                        base: child_p.base,
                        end: child_p.end
                    }
                );
                assert_eq!(
                    instance::frame(&reset, first, &flip_p).unwrap(),
                    instance::ParameterFrame {
                        base: flip_p.base,
                        end: flip_p.end
                    }
                );
                assert_eq!(
                    instance::value(&reset, first, &flip_p).unwrap(),
                    Value::Flip(false)
                );
            }
        }
    }
}

#[test]
fn linked_linear_flip_coexists_with_an_independent_geometry_flip() {
    use crate::scene::block_orientation_parameter as orientation;
    for testing in [false, true] {
        let (mut doc, def, targets) = fixture();
        let child = distance::create(
            &mut doc,
            def,
            distance::Kind::Linear,
            Vector3::new(0., 2., 0.),
            Vector3::new(10., 2., 0.),
            Vector3::UNIT_Y,
        )
        .unwrap();
        let linked = create(&mut doc, def, Kind::Move, child, &[targets[1]], DVec3::ZERO).unwrap();
        let flip = orientation(&mut doc, def, orientation::Kind::Flip);
        let action = create(&mut doc, def, Kind::Flip, flip, &[targets[1]], DVec3::ZERO).unwrap();
        action_object_mut(&mut doc, action)
            .dependencies
            .extend([child, linked]);
        let independent = orientation::create(
            &mut doc,
            def,
            orientation::Kind::Flip,
            Vector3::ZERO,
            Vector3::new(0., 10., 0.),
            Vector3::UNIT_X,
        )
        .unwrap();
        let independent_action = create(
            &mut doc,
            def,
            Kind::Flip,
            independent,
            &[targets[0]],
            DVec3::ZERO,
        )
        .unwrap();
        let insert = doc
            .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
                "ACTIONS",
                Vector3::ZERO,
            ))))
            .unwrap();
        let p = all_parameters(&doc, def)
            .into_iter()
            .find(|p| p.handle == child)
            .unwrap();
        let baseline = doc.clone();
        let mut overlapping = doc.clone();
        action_object_mut(&mut overlapping, independent_action).dependencies = vec![targets[1]];
        let overlapping_baseline = overlapping.clone();
        for handle in [flip, independent] {
            overlapping = if testing {
                instance::evaluate_test_value(
                    &overlapping,
                    &overlapping_baseline,
                    def,
                    insert,
                    handle,
                    Value::Flip(true),
                )
            } else {
                instance::evaluate_value(&overlapping, insert, handle, Value::Flip(true))
            }
            .unwrap()
            .unwrap();
        }
        assert_eq!(
            instance::frame(&overlapping, insert, &p).unwrap().end,
            DVec3::new(10., -2., 0.)
        );
        let EntityType::Insert(reference) = overlapping.get_entity(insert).unwrap() else {
            panic!()
        };
        let circle = overlapping
            .entities_in_block(&reference.block_name)
            .find_map(|entity| match entity {
                EntityType::Circle(circle) => Some(circle),
                _ => None,
            })
            .unwrap();
        assert_eq!(circle.center, Vector3::new(-4., -3., 0.));

        let eval = |d: &Document, parameter, input| {
            if testing {
                instance::evaluate_test_value(d, &baseline, def, insert, parameter, input)
            } else {
                instance::evaluate_value(d, insert, parameter, input)
            }
            .unwrap()
            .unwrap()
        };
        for reverse in [false, true] {
            let mut changed = baseline.clone();
            for handle in if reverse {
                [independent, flip]
            } else {
                [flip, independent]
            } {
                changed = eval(&changed, handle, Value::Flip(true));
            }
            changed = eval(&changed, child, Value::Point(DVec3::new(15., -2., 0.)));
            assert_eq!(
                instance::frame(&changed, insert, &p).unwrap().end,
                DVec3::new(15., -2., 0.)
            );
            for extension in ["dwg", "dxf"] {
                let bytes = crate::io::save_to_bytes(&changed, extension, changed.version).unwrap();
                let saved = crate::io::load_bytes(&format!("independent-flips.{extension}"), bytes)
                    .unwrap();
                let unflipped = eval(&saved, flip, Value::Flip(false));
                assert_eq!(
                    instance::frame(&unflipped, insert, &p).unwrap().end,
                    DVec3::new(15., 2., 0.)
                );
                let EntityType::Insert(reference) = unflipped.get_entity(insert).unwrap() else {
                    panic!()
                };
                let line = unflipped
                    .entities_in_block(&reference.block_name)
                    .find_map(|e| {
                        if let EntityType::Line(l) = e {
                            Some(l)
                        } else {
                            None
                        }
                    })
                    .unwrap();
                assert_eq!(line.start, -Vector3::UNIT_X);
                let circle = unflipped
                    .entities_in_block(&reference.block_name)
                    .find_map(|e| {
                        if let EntityType::Circle(c) = e {
                            Some(c)
                        } else {
                            None
                        }
                    })
                    .unwrap();
                assert_eq!(circle.center, Vector3::new(9., 3., 0.));
            }
        }
    }
}

#[test]
fn dependent_scale_accumulates_base_edits_and_survives_refresh() {
    let (mut doc, def, handles) = fixture();
    let parameter = linear(&mut doc, def);
    let _scale = add_action(&mut doc, def, parameter, handles[1], Kind::Scale);
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();

    // Edit 1: Move base outward to -10, end remains 10 (dist=20, 2x scale)
    let edit1 = instance::evaluate_frame(
        &doc,
        insert,
        parameter,
        instance::ParameterFrame {
            base: DVec3::new(-10., 0., 0.),
            end: DVec3::new(10., 0., 0.),
        },
    )
    .unwrap()
    .unwrap();

    let EntityType::Insert(ins1) = edit1.get_entity(insert).unwrap() else {
        panic!()
    };
    let c1 = edit1
        .entities_in_block(&ins1.block_name)
        .find_map(|e| {
            if let EntityType::Circle(c) = e {
                Some(c)
            } else {
                None
            }
        })
        .unwrap();
    // Center was (4,3). Scaled by 2 => (8,6). Transformed by action_base (10) => (18, 6).
    assert_eq!(c1.center, Vector3::new(18., 6., 0.));
    assert_eq!(c1.radius, 4.);

    // Edit 2: Move base outward again to -20, end remains 10 (dist=30, 3x scale)
    let edit2 = instance::evaluate_frame(
        &edit1,
        insert,
        parameter,
        instance::ParameterFrame {
            base: DVec3::new(-20., 0., 0.),
            end: DVec3::new(10., 0., 0.),
        },
    )
    .unwrap()
    .unwrap();

    let EntityType::Insert(ins2) = edit2.get_entity(insert).unwrap() else {
        panic!()
    };
    let c2 = edit2
        .entities_in_block(&ins2.block_name)
        .find_map(|e| {
            if let EntityType::Circle(c) = e {
                Some(c)
            } else {
                None
            }
        })
        .unwrap();
    // Center was (4,3). Scaled by 3 => (12,9). Transformed by accumulated action_base (25) => (37, 9).
    assert_eq!(c2.center, Vector3::new(37., 9., 0.));
    assert_eq!(c2.radius, 6.);

    // Refresh: Definition refresh reconstructs from definition baseline and must preserve accumulated action base!
    let refreshed = instance::refresh_after_edit(&edit2, &edit1, def).unwrap();
    let EntityType::Insert(ins_ref) = refreshed.get_entity(insert).unwrap() else {
        panic!()
    };
    let c_ref = refreshed
        .entities_in_block(&ins_ref.block_name)
        .find_map(|e| {
            if let EntityType::Circle(c) = e {
                Some(c)
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(c_ref.center, Vector3::new(37., 9., 0.));
    assert_eq!(c_ref.radius, 6.);
}

#[test]
fn moving_a_scale_frame_back_restores_its_pivot() {
    let (mut doc, def, handles) = fixture();
    let size = linear(&mut doc, def);
    let scale = add_action(&mut doc, def, size, handles[1], Kind::Scale);
    let position = linear(&mut doc, def);
    let movement = create(
        &mut doc,
        def,
        Kind::Move,
        position,
        &[handles[1], size],
        DVec3::ZERO,
    )
    .unwrap();
    // Imported actions can carry both a handle and a node binding.
    let id = all_parameters(&doc, def)
        .into_iter()
        .find(|p| p.handle == size)
        .unwrap()
        .id;
    action_object_mut(&mut doc, movement).action_ids = vec![id];
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    let edit = |doc: &Document, x| {
        instance::evaluate_value(doc, insert, position, Value::Point(DVec3::new(x, 0., 0.)))
            .unwrap()
            .unwrap()
    };
    let moved = edit(&doc, 15.);
    let restored = edit(&moved, 10.);
    let pivot = |d: &Document| instance::load_action_bases(d, insert, def).unwrap()[&scale];
    assert_eq!(pivot(&moved) - pivot(&restored), DVec3::X * 5.);
}

#[test]
fn dependent_scale_ignores_move_transport_already_in_its_cached_base() {
    let (mut doc, def, handles) = fixture();
    let scale_param = linear(&mut doc, def);
    let scale = add_action(&mut doc, def, scale_param, handles[1], Kind::Scale);
    let move_param = linear(&mut doc, def);
    let movement =
        create(&mut doc, def, Kind::Move, move_param, &[handles[1]], DVec3::ZERO).unwrap();
    let scale_id = all_parameters(&doc, def)
        .into_iter()
        .find(|p| p.handle == scale_param)
        .unwrap()
        .id;
    action_object_mut(&mut doc, movement).action_ids = vec![scale_id];
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "ACTIONS",
            Vector3::ZERO,
        ))))
        .unwrap();
    // First move: end to (15,0). The saved scale cache then already
    // carries that transport, as if written at this state.
    let moved = instance::evaluate_frame(
        &doc,
        insert,
        move_param,
        instance::ParameterFrame {
            base: DVec3::ZERO,
            end: DVec3::new(15., 0., 0.),
        },
    )
    .unwrap()
    .unwrap();
    let pivot = options::pivot(
        options::base(&moved, scale).unwrap(),
        DVec3::ZERO,
    )
    .unwrap();
    let mut cached = moved;
    let node_id = action_node_id(&cached, scale).unwrap();
    instance::save_action_base(&mut cached, insert, node_id, pivot + DVec3::new(5., 0., 0.))
        .unwrap();
    // Second move to (20,0): the scale factor stays 1, so the centre
    // must take the move delta only once.
    let again = instance::evaluate_frame(
        &cached,
        insert,
        move_param,
        instance::ParameterFrame {
            base: DVec3::ZERO,
            end: DVec3::new(20., 0., 0.),
        },
    )
    .unwrap()
    .unwrap();
    let EntityType::Insert(ins) = again.get_entity(insert).unwrap() else {
        panic!()
    };
    let circle = again
        .entities_in_block(&ins.block_name)
        .find_map(|e| {
            if let EntityType::Circle(c) = e {
                Some(c)
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(circle.center, Vector3::new(14., 3., 0.));
    assert_eq!(circle.radius, 2.);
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
    authoring::append_single(&mut doc, graph, slots, w_handle);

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
