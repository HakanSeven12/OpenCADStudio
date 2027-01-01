//! The stretch actions: what they bind, move and keep.

use super::*;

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
            create_with_frame_points(
                &mut doc,
                def,
                Kind::Stretch,
                parameter,
                Some(key_point),
                &targets[..1],
                ActionPlace {
                    location: DVec3::ZERO,
                    frame: Some(&frame),
                    array_offsets: None,
                },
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
        crate::scene::block_authoring::edit::move_part(
            &mut doc,
            def,
            action,
            crate::scene::block_authoring::edit::Part::Point,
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
        ActionPlace { location: DVec3::ZERO, frame: Some(&frame), array_offsets: None },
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
