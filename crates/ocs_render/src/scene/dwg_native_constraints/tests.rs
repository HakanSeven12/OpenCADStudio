use super::super::parametric_constraints::{
    angle_sector, distance_direction_type, ParametricScope,
};
use super::*;
use crate::scene::ChangeKind;
use document::entities::{Arc, Circle, Insert, Line, LwPolyline, Ray, Spline, XLine};
use document::tables::BlockRecord;
use document::types::Vector2;

fn line_entity(scene: &mut Scene, start: (f64, f64), end: (f64, f64)) -> Handle {
    scene.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(start.0, start.1, 0.0),
        Vector3::new(end.0, end.1, 0.0),
    )))
}

fn circle_entity(scene: &mut Scene, center: (f64, f64), radius: f64) -> Handle {
    scene.add_entity(EntityType::Circle(Circle::from_center_radius(
        Vector3::new(center.0, center.1, 0.0),
        radius,
    )))
}

fn arc_entity(scene: &mut Scene, center: (f64, f64), radius: f64) -> Handle {
    scene.add_entity(EntityType::Arc(Arc::from_center_radius_angles(
        Vector3::new(center.0, center.1, 0.0),
        radius,
        0.0,
        std::f64::consts::PI,
    )))
}

fn native_group_handle(document: &Document, owner: Handle) -> Handle {
    // The scope's network sits under a dictionary of its own.
    let network_handle = native_scope_network_handle(document, owner)
        .expect("ACAD_ASSOCNETWORK entry should exist");
    let Some(ObjectType::Associative(AssociativeObject {
        data: AssociativeData::Network(network),
        ..
    })) = document.objects.get(&network_handle)
    else {
        panic!("expected an AssocNetwork object at the ACAD_ASSOCNETWORK handle");
    };
    network
        .actions
        .iter()
        .filter(|dependency| dependency.is_owned)
        .map(|dependency| dependency.dependency)
        .find(|handle| {
            matches!(
                document.objects.get(handle),
                Some(ObjectType::Associative(AssociativeObject {
                    data: AssociativeData::ConstraintGroup(_),
                    ..
                }))
            )
        })
        .expect("network should own the constraint group")
}

fn native_group(document: &Document, owner: Handle) -> &Assoc2dConstraintGroup {
    let group_handle = native_group_handle(document, owner);
    let Some(ObjectType::Associative(AssociativeObject {
        data: AssociativeData::ConstraintGroup(group),
        ..
    })) = document.objects.get(&group_handle)
    else {
        panic!(
            "expected an Assoc2dConstraintGroup object at the network's owned action handle"
        );
    };
    group
}

#[test]
fn horizontal_and_vertical_constraints_round_trip_through_dwg_and_dxf() {
    for ext in ["dwg", "dxf"] {
        let mut scene = Scene::new();
        let a = line_entity(&mut scene, (0.0, 0.0), (6.0, 8.0));
        let b = line_entity(&mut scene, (10.0, 0.0), (10.0, 5.0));
        let horizontal_direction = Vector3::new(0.6, 0.8, 0.0);
        scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace)
            .add_axis_constraint(
                ConstraintKind::Horizontal,
                vec![ParametricRef::whole(a)],
                horizontal_direction,
            );
        scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace)
            .add(
                ConstraintKind::Vertical,
                vec![ParametricRef::whole(b)],
                None,
            );

        scene.sync_native_parametric_graph();
        let owner = scene.session.document.header.model_space_block_handle;
        // Root + two geometry nodes + two datums + two constraints.
        let before = native_group(&scene.session.document, owner);
        assert_eq!(
            before.nodes.len(),
            7,
            "expected root + 2 geometry + 2 datums + 2 constraints, got {:#?}",
            before.nodes
        );

        let bytes = crate::io::save_to_bytes(&scene.session.document, ext, scene.session.document.version)
            .unwrap_or_else(|e| panic!("save to {ext}: {e}"));
        let reloaded = crate::io::load_bytes(&format!("dwg_native_poc.{ext}"), bytes)
            .unwrap_or_else(|e| panic!("reload {ext}: {e}"));

        let group = native_group(&reloaded, owner);
        let class_names: Vec<&str> =
            group.nodes.iter().map(|n| n.class_name.as_str()).collect();
        assert!(
            class_names.contains(&"AcHorizontalConstraint"),
            "{ext}: missing horizontal constraint node, got {class_names:?}"
        );
        assert!(
            class_names.contains(&"AcVerticalConstraint"),
            "{ext}: missing vertical constraint node, got {class_names:?}"
        );
        assert_eq!(
            class_names
                .iter()
                .filter(|&&n| n == "AcConstrainedBoundedLine")
                .count(),
            2,
            "{ext}: expected both lines' geometry nodes to survive, got {class_names:?}"
        );
        let datums: Vec<i32> = group
            .nodes
            .iter()
            .filter_map(|node| match node.data {
                AssocConstraintNodeData::Parallel {
                    datum_line_index: Some(datum),
                    ..
                } if matches!(
                    node.class_name.as_str(),
                    "AcHorizontalConstraint" | "AcVerticalConstraint"
                ) =>
                {
                    Some(datum)
                }
                _ => None,
            })
            .collect();
        assert_eq!(datums.len(), 2, "{ext}: both constraints need a datum");
        assert!(datums.iter().all(|datum| group.nodes.iter().any(|node| {
            node.node_id == *datum && node.class_name == "AcConstrainedDatumLine"
        })));

        let mut restored = Scene::new();
        restored.session.document = reloaded;
        restored.load_parametric_constraints_from_document();
        let horizontal = restored
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .unwrap()
            .constraints
            .iter()
            .find(|constraint| constraint.kind == ConstraintKind::Horizontal)
            .unwrap();
        assert!((horizontal.axis_direction.unwrap() - horizontal_direction).length() < 1.0e-12);
    }
}

#[test]
fn ray_and_construction_line_geometry_round_trip_through_the_standard_graph() {
    for ext in ["dwg", "dxf"] {
        let mut scene = Scene::new();
        let ray = scene.add_entity(EntityType::Ray(Ray::new(
            Vector3::ZERO,
            Vector3::new(1.0, 1.0, 0.0),
        )));
        let xline = scene.add_entity(EntityType::XLine(XLine::new(
            Vector3::new(4.0, 0.0, 0.0),
            Vector3::UNIT_Y,
        )));
        let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
        set.add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(ray)],
            None,
        );
        set.add(
            ConstraintKind::Parallel,
            vec![ParametricRef::whole(ray), ParametricRef::whole(xline)],
            None,
        );
        scene.sync_native_parametric_graph();

        let bytes = crate::io::save_to_bytes(&scene.session.document, ext, scene.session.document.version)
            .unwrap_or_else(|error| panic!("save {ext}: {error}"));
        let mut restored = Scene::new();
        restored.session.document = crate::io::load_bytes(&format!("line_kinds.{ext}"), bytes)
            .unwrap_or_else(|error| panic!("reload {ext}: {error}"));

        let owner = restored.session.document.header.model_space_block_handle;
        let group = native_group(&restored.session.document, owner);
        assert!(group.nodes.iter().any(|node| {
            matches!(
                node.data,
                AssocConstraintNodeData::BoundedLine { is_ray: true, .. }
            )
        }));
        assert!(group.nodes.iter().any(|node| {
            node.class_name == "AcConstrainedLine"
                && matches!(node.data, AssocConstraintNodeData::Line { .. })
        }));

        restored.load_parametric_constraints_from_document();
        let set = restored
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("constraints should import");
        assert!(set
            .constraints
            .iter()
            .any(|constraint| constraint.kind == ConstraintKind::Horizontal));
        assert!(set
            .constraints
            .iter()
            .any(|constraint| constraint.kind == ConstraintKind::Parallel));
    }
}

#[test]
fn implicit_midpoint_round_trips_as_standard_implied_relations() {
    for ext in ["dwg", "dxf"] {
        let mut scene = Scene::new();
        let carrier = line_entity(&mut scene, (0.0, 0.0), (10.0, 0.0));
        let attached = line_entity(&mut scene, (5.0, 0.0), (5.0, 4.0));
        scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace)
            .add(
                ConstraintKind::Coincident,
                vec![
                    ParametricRef::point(carrier, -2),
                    ParametricRef::point(attached, 0),
                ],
                None,
            );
        scene.sync_native_parametric_graph();

        let bytes = crate::io::save_to_bytes(&scene.session.document, ext, scene.session.document.version)
            .unwrap_or_else(|error| panic!("save {ext}: {error}"));
        let mut restored = Scene::new();
        restored.session.document = crate::io::load_bytes(&format!("midpoint.{ext}"), bytes)
            .unwrap_or_else(|error| panic!("reload {ext}: {error}"));
        let owner = restored.session.document.header.model_space_block_handle;
        let group = native_group(&restored.session.document, owner);

        assert!(group.nodes.iter().any(|node| matches!(
            node.data,
            AssocConstraintNodeData::ImplicitPoint {
                point_type: implicit_point_type::MID,
                ..
            }
        )));
        for class_name in ["AcPointCurveConstraint", "AcMidPointConstraint"] {
            assert!(group.nodes.iter().any(|node| {
                node.class_name == class_name
                    && matches!(
                        node.data,
                        AssocConstraintNodeData::Geometrical {
                            is_implied: true,
                            is_active: true,
                            ..
                        }
                    )
            }));
        }

        restored.load_parametric_constraints_from_document();
        let set = restored
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("coincidence should import");
        assert_eq!(set.constraints.len(), 1);
        assert_eq!(set.constraints[0].kind, ConstraintKind::Coincident);
        assert!(set.constraints[0]
            .refs
            .iter()
            .any(|reference| reference.entity == carrier && reference.marker == Some(-2)));
    }
}

#[test]
fn spline_smoothness_round_trips_as_a_standard_composite_graph() {
    for ext in ["dwg", "dxf"] {
        let mut scene = Scene::new();
        let first = scene.add_entity(EntityType::Spline(Box::new(Spline::from_control_points(
            3,
            vec![
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(2.0, 0.0, 0.0),
                Vector3::new(4.0, 2.0, 0.0),
                Vector3::new(6.0, 2.0, 0.0),
            ],
        ))));
        let second = line_entity(&mut scene, (6.0, 2.0), (12.0, 2.0));
        scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace)
            .add(
                ConstraintKind::Smooth,
                vec![
                    ParametricRef::point(first, 1),
                    ParametricRef::point(second, 0),
                ],
                None,
            );
        scene.sync_native_parametric_graph();

        let bytes = crate::io::save_to_bytes(&scene.session.document, ext, scene.session.document.version)
            .unwrap_or_else(|error| panic!("save {ext}: {error}"));
        let mut restored = Scene::new();
        restored.session.document = crate::io::load_bytes(&format!("smooth.{ext}"), bytes)
            .unwrap_or_else(|error| panic!("reload {ext}: {error}"));
        let owner = restored.session.document.header.model_space_block_handle;
        let group = native_group(&restored.session.document, owner);

        let spline_nodes: Vec<_> = group
            .nodes
            .iter()
            .filter_map(|node| match &node.data {
                AssocConstraintNodeData::Spline {
                    implicit_point_ids, ..
                } => Some(implicit_point_ids),
                _ => None,
            })
            .collect();
        assert_eq!(spline_nodes.len(), 1, "{ext}: spline graph node is missing");
        assert!(spline_nodes.iter().all(|points| points.len() == 4));
        assert_eq!(
            group
                .nodes
                .iter()
                .filter(|node| matches!(
                    node.data,
                    AssocConstraintNodeData::HelpParameter { .. }
                ))
                .count(),
            2,
            "{ext}: the spline side needs one parameter for each child"
        );
        let composite = group
            .nodes
            .iter()
            .find(|node| node.class_name == "AcG2SmoothConstraint")
            .expect("smooth composite should exist");
        let AssocConstraintNodeData::Composite {
            owned_constraint_ids,
            ..
        } = &composite.data
        else {
            panic!("{ext}: smooth node should carry composite data");
        };
        assert_eq!(owned_constraint_ids.len(), 3);
        assert!(owned_constraint_ids.iter().all(|child_id| {
            group.nodes.iter().any(|child| {
                child.node_id == *child_id
                    && owning_composite(&child.data) == Some(composite.node_id)
            })
        }));

        restored.load_parametric_constraints_from_document();
        let constraints = &restored
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("smooth constraint should import")
            .constraints;
        assert_eq!(
            constraints.len(),
            1,
            "{ext}: composite children stay internal"
        );
        assert_eq!(constraints[0].kind, ConstraintKind::Smooth);
        assert_eq!(
            constraints[0].refs,
            vec![
                ParametricRef::point(first, 1),
                ParametricRef::point(second, 0)
            ]
        );
    }
}

#[test]
fn native_only_constraints_and_parameters_are_imported() {
    let mut scene = Scene::new();
    let a = line_entity(&mut scene, (0.0, 0.0), (10.0, 0.0));
    let b = line_entity(&mut scene, (0.0, 5.0), (10.0, 5.0));
    scene.session.named_parameters.set("gap", "5").unwrap();
    let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(a)],
        None,
    );
    set.add(
        ConstraintKind::Parallel,
        vec![ParametricRef::whole(a), ParametricRef::whole(b)],
        None,
    );
    set.add(
        ConstraintKind::DistanceY,
        vec![ParametricRef::point(a, 0), ParametricRef::point(b, 0)],
        Some(DrivingValue::Named("gap".to_string())),
    );

    scene.sync_native_parametric_graph();
    let bytes = crate::io::save_to_bytes(&scene.session.document, "dwg", scene.session.document.version)
        .expect("save native-only graph");
    let mut restored = Scene::new();
    restored.session.document = crate::io::load_bytes("native_only.dwg", bytes).unwrap();
    restored.load_named_parameters_from_document();
    restored.load_parametric_constraints_from_document();

    let set = restored
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("native group should become an editable constraint set");
    let kinds: Vec<_> = set
        .constraints
        .iter()
        .map(|constraint| constraint.kind)
        .collect();
    assert_eq!(
        kinds,
        vec![
            ConstraintKind::Horizontal,
            ConstraintKind::Parallel,
            ConstraintKind::DistanceY,
        ]
    );
    assert_eq!(restored.session.named_parameters.resolve("gap"), Ok(5.0));
    assert_eq!(
        set.constraints[2].driving_param,
        Some(DrivingValue::Named("gap".to_string()))
    );
}

#[test]
fn equal_parameter_names_remain_independent_across_block_scopes() {
    let mut scene = Scene::new();
    let mut block_handles = Vec::new();
    let mut line_handles = Vec::new();
    for (index, length) in [5.0, 9.0].into_iter().enumerate() {
        let mut block = BlockRecord::new(format!("fixture_{index}"));
        block.handle = scene.session.document.allocate_handle();
        let block_handle = block.handle;
        scene.session.document.block_records.add(block).unwrap();

        let mut line = Line::from_points(Vector3::ZERO, Vector3::new(length, 0.0, 0.0));
        line.common.owner_handle = block_handle;
        let line_handle = scene.session.document.add_entity(EntityType::Line(line)).unwrap();
        let set = scene.parametric_constraint_set_mut(ParametricScope::Block(block_handle));
        set.local_parameters
            .set("width", &length.to_string())
            .unwrap();
        set.add(
            ConstraintKind::DistanceX,
            vec![
                ParametricRef::point(line_handle, 0),
                ParametricRef::point(line_handle, 1),
            ],
            Some(DrivingValue::Named("width".to_string())),
        );
        block_handles.push(block_handle);
        line_handles.push(line_handle);
    }

    scene.sync_native_parametric_graph();
    let bytes = crate::io::save_to_bytes(&scene.session.document, "dwg", scene.session.document.version)
        .expect("save block parameter scopes");
    let mut restored = Scene::new();
    restored.session.document = crate::io::load_bytes("block_parameters.dwg", bytes).unwrap();
    restored.load_named_parameters_from_document();
    restored.load_parametric_constraints_from_document();

    assert!(restored.session.named_parameters.is_empty());
    for (index, block_handle) in block_handles.into_iter().enumerate() {
        let set = restored
            .parametric_constraint_set(ParametricScope::Block(block_handle))
            .expect("block constraint scope should survive");
        assert_eq!(set.local_parameters.resolve("width"), Ok([5.0, 9.0][index]));
        assert_eq!(
            set.constraints[0].driving_param,
            Some(DrivingValue::Named("width".to_string()))
        );
    }

    let changes: Vec<_> = line_handles
        .into_iter()
        .map(|handle| (handle, ChangeKind::Modified))
        .collect();
    restored.refresh_parametric_constraints(&changes);
}

#[test]
fn standalone_named_parameters_round_trip_as_standard_variables() {
    for ext in ["dwg", "dxf"] {
        let mut scene = Scene::new();
        let xrecords_before = scene
            .session.document
            .objects
            .values()
            .filter(|object| matches!(object, ObjectType::XRecord(_)))
            .count();
        scene.session.named_parameters.set("width", "12").unwrap();
        scene.session.named_parameters.set("height", "width / 2").unwrap();
        scene.sync_native_parametric_graph();

        assert_eq!(
            scene
                .session.document
                .objects
                .values()
                .filter(|object| matches!(object, ObjectType::XRecord(_)))
                .count(),
            xrecords_before,
            "standard parameters must not create application records"
        );
        assert!(has_variable_named(&scene.session.document, "width"));
        assert!(has_variable_named(&scene.session.document, "height"));

        let bytes = crate::io::save_to_bytes(&scene.session.document, ext, scene.session.document.version)
            .unwrap_or_else(|e| panic!("save to {ext}: {e}"));
        let mut restored = Scene::new();
        restored.session.document = crate::io::load_bytes(&format!("parameters.{ext}"), bytes)
            .unwrap_or_else(|e| panic!("reload {ext}: {e}"));
        restored.load_named_parameters_from_document();

        assert_eq!(restored.session.named_parameters.resolve("width"), Ok(12.0));
        assert_eq!(restored.session.named_parameters.resolve("height"), Ok(6.0));
    }
}

#[test]
fn command_style_add_and_remove_sync_the_standard_graph_immediately() {
    let mut scene = Scene::new();
    let line = line_entity(&mut scene, (0.0, 0.0), (10.0, 0.0));
    let id = scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(line)],
            None,
        );
    scene.bump_entities(&[(line, ChangeKind::Modified)]);

    let owner = scene.session.document.header.model_space_block_handle;
    assert!(native_group(&scene.session.document, owner)
        .nodes
        .iter()
        .any(|node| node.class_name == "AcHorizontalConstraint"));

    assert!(scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .remove(id));
    scene.bump_entities(&[(line, ChangeKind::Modified)]);
    assert!(native_scope_network_handle(&scene.session.document, owner).is_none());
}

#[test]
fn inactive_constraints_round_trip_without_becoming_active() {
    for ext in ["dwg", "dxf"] {
        let mut scene = Scene::new();
        let line = line_entity(&mut scene, (0.0, 0.0), (10.0, 0.0));
        let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
        set.add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(line)],
            None,
        );
        set.constraints[0].enabled = false;
        scene.bump_entities(&[(line, ChangeKind::Modified)]);

        let bytes = crate::io::save_to_bytes(&scene.session.document, ext, scene.session.document.version)
            .unwrap_or_else(|e| panic!("save to {ext}: {e}"));
        let mut restored = Scene::new();
        restored.session.document = crate::io::load_bytes(&format!("inactive.{ext}"), bytes)
            .unwrap_or_else(|e| panic!("reload {ext}: {e}"));
        restored.load_parametric_constraints_from_document();

        let constraint = &restored
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("constraint set should survive")
            .constraints[0];
        assert_eq!(constraint.kind, ConstraintKind::Horizontal);
        assert!(!constraint.enabled);
    }
}

#[test]
fn point_and_two_point_horizontal_constraints_round_trip_natively() {
    let mut scene = Scene::new();
    let mut block = BlockRecord::new("fixture");
    block.handle = scene.session.document.allocate_handle();
    scene.session.document.block_records.add(block).unwrap();
    let point = scene.add_entity(EntityType::Point(document::entities::Point::at(
        Vector3::new(1.0, 2.0, 0.0),
    )));
    let insert = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
        "fixture",
        Vector3::new(3.0, 4.0, 0.0),
    ))));
    let line = line_entity(&mut scene, (5.0, 7.0), (10.0, 9.0));
    let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::Horizontal,
        vec![
            ParametricRef::point(point, 0),
            ParametricRef::point(insert, 0),
        ],
        None,
    );
    set.add(
        ConstraintKind::Midpoint,
        vec![ParametricRef::point(point, 0), ParametricRef::whole(line)],
        None,
    );

    scene.sync_native_parametric_graph();
    let bytes = crate::io::save_to_bytes(&scene.session.document, "dwg", scene.session.document.version)
        .expect("save point graph");
    let mut restored = Scene::new();
    restored.session.document = crate::io::load_bytes("point_constraints.dwg", bytes).unwrap();
    restored.load_parametric_constraints_from_document();

    let constraints = &restored
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("native point constraints should be imported")
        .constraints;
    assert_eq!(constraints.len(), 2);
    assert_eq!(constraints[0].kind, ConstraintKind::Horizontal);
    assert_eq!(constraints[0].refs.len(), 2);
    assert_eq!(constraints[1].kind, ConstraintKind::Midpoint);
}

#[test]
fn polyline_segment_constraints_round_trip_through_the_native_graph() {
    let mut scene = Scene::new();
    let polyline = scene.add_entity(EntityType::LwPolyline(LwPolyline::from_points(vec![
        Vector2::new(0.0, 0.0),
        Vector2::new(5.0, 2.0),
        Vector2::new(10.0, 7.0),
    ])));
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::segment(polyline, 1)],
            None,
        );

    scene.sync_native_parametric_graph();
    let bytes = crate::io::save_to_bytes(&scene.session.document, "dwg", scene.session.document.version)
        .expect("save polyline segment graph");
    let mut restored = Scene::new();
    restored.session.document = crate::io::load_bytes("polyline_segment.dwg", bytes).unwrap();
    restored.load_parametric_constraints_from_document();

    let set = restored
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("native segment constraint should be imported");
    assert_eq!(set.constraints.len(), 1);
    assert_eq!(set.constraints[0].kind, ConstraintKind::Horizontal);
    assert_eq!(
        set.constraints[0].refs,
        vec![ParametricRef::segment(polyline, 1)]
    );
}

#[test]
fn bulged_polyline_point_on_curve_round_trips_with_its_segment() {
    for ext in ["dwg", "dxf"] {
        let mut source = LwPolyline::new();
        source.add_point(Vector2::new(0.0, 0.0));
        source.add_point_with_bulge(Vector2::new(5.0, 0.0), 0.5);
        source.add_point(Vector2::new(10.0, 5.0));
        let mut scene = Scene::new();
        let polyline = scene.add_entity(EntityType::LwPolyline(source));
        let point = line_entity(&mut scene, (8.0, 2.0), (9.0, 2.0));
        scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace)
            .add(
                ConstraintKind::PointOnCurve,
                vec![
                    ParametricRef::point(point, 0),
                    ParametricRef::segment(polyline, 1),
                ],
                None,
            );

        scene.sync_native_parametric_graph();
        let group = native_group(
            &scene.session.document,
            scene.session.document.header.model_space_block_handle,
        );
        assert!(group
            .nodes
            .iter()
            .any(|node| node.class_name == "AcConstrainedArc"));

        let bytes = crate::io::save_to_bytes(&scene.session.document, ext, scene.session.document.version)
            .unwrap_or_else(|error| panic!("save {ext}: {error}"));
        let mut restored = Scene::new();
        restored.session.document = crate::io::load_bytes(&format!("bulged_segment.{ext}"), bytes)
            .unwrap_or_else(|error| panic!("reload {ext}: {error}"));
        restored.load_parametric_constraints_from_document();

        let set = restored
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("native point-on-curve constraint should be imported");
        assert_eq!(set.constraints.len(), 1, "{ext}");
        assert_eq!(set.constraints[0].kind, ConstraintKind::PointOnCurve);
        assert_eq!(
            set.constraints[0].refs,
            vec![
                ParametricRef::point(point, 0),
                ParametricRef::segment(polyline, 1),
            ],
            "{ext}"
        );
    }
}

fn distance_with_named_parameter_scene() -> (Scene, Handle) {
    let mut scene = Scene::new();
    let a = line_entity(&mut scene, (0.0, 0.0), (10.0, 0.0));
    let b = line_entity(&mut scene, (20.0, 0.0), (30.0, 0.0));
    scene
        .session.named_parameters
        .set("gap", "5")
        .expect("defining the parameter should succeed");
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Distance,
            vec![ParametricRef::point(a, 1), ParametricRef::point(b, 0)],
            Some(DrivingValue::Named("gap".to_string())),
        );
    let owner = scene.session.document.header.model_space_block_handle;
    (scene, owner)
}

fn has_variable_named(document: &Document, name: &str) -> bool {
    document.objects.values().any(|obj| {
        matches!(
            obj,
            ObjectType::Associative(AssociativeObject { data: AssociativeData::Variable(v), .. })
                if v.name == name
        )
    })
}

#[test]
fn a_dwg_save_keeps_the_full_dependency_chain_including_the_named_variable() {
    let (mut scene, owner) = distance_with_named_parameter_scene();
    scene.sync_native_parametric_graph();
    assert!(
        has_variable_named(&scene.session.document, "gap"),
        "expected an AssocVariable BEFORE serialization"
    );

    let bytes = crate::io::save_to_bytes(&scene.session.document, "dwg", scene.session.document.version)
        .unwrap_or_else(|e| panic!("save to dwg: {e}"));
    let reloaded = crate::io::load_bytes("dwg_native_named_param.dwg", bytes)
        .unwrap_or_else(|e| panic!("reload dwg: {e}"));

    let group_handle = native_group_handle(&reloaded, owner);
    let group = native_group(&reloaded, owner);
    assert!(
        group
            .nodes
            .iter()
            .any(|n| n.class_name == "AcDistanceConstraint"),
        "expected a distance constraint node, got {:?}",
        group
            .nodes
            .iter()
            .map(|n| &n.class_name)
            .collect::<Vec<_>>()
    );
    assert!(
        has_variable_named(&reloaded, "gap"),
        "expected the AssocVariable \"gap\" to survive a DWG round trip"
    );

    assert_eq!(group.action.class_version, 2);
    assert_eq!(group.action.action_index, 2);
    assert_eq!(group.action.max_dependency_index, 4);
    assert_eq!(group.actions.len(), 3);

    let value_dependency = group
        .nodes
        .iter()
        .find_map(|node| match &node.data {
            AssocConstraintNodeData::Distance {
                value_dependency, ..
            } => Some(*value_dependency),
            _ => None,
        })
        .expect("distance node should reference its value dependency");
    let Some(ObjectType::Associative(AssociativeObject {
        owner: value_owner,
        data: AssociativeData::ValueDependency(value),
        ..
    })) = reloaded.objects.get(&value_dependency)
    else {
        panic!("value dependency should exist");
    };
    assert_eq!(*value_owner, group_handle);
    assert_eq!(value.dependency.dependency_body_id, 3);
    assert!(value.dependency.is_read_dependency);
    assert!(!value.dependency.is_write_dependency);

    let variable_handle = value.dependency.dependent_on;
    let Some(ObjectType::Associative(AssociativeObject {
        owner: network_handle,
        reactors,
        data: AssociativeData::Variable(variable),
        ..
    })) = reloaded.objects.get(&variable_handle)
    else {
        panic!("named variable should exist");
    };
    assert_eq!(group.action.owning_network, *network_handle);
    assert_eq!(variable.action.owning_network, *network_handle);
    assert_eq!(variable.action.action_index, 1);
    assert!(reactors.contains(&value_dependency));

    let Some(ObjectType::Associative(AssociativeObject {
        data: AssociativeData::Network(network),
        ..
    })) = reloaded.objects.get(network_handle)
    else {
        panic!("scope network should exist");
    };
    assert_eq!(network.network_action_index, 2);
    assert_eq!(network.actions.len(), 2);
    assert_eq!(network.actions[0].dependency, variable_handle);
    assert_eq!(network.actions[1].dependency, group_handle);
    assert!(network.actions.iter().all(|action| action.is_owned));
}

#[test]
fn a_dxf_save_keeps_the_full_constraint_dependency_chain() {
    let (mut scene, owner) = distance_with_named_parameter_scene();
    scene.sync_native_parametric_graph();

    let bytes = crate::io::save_to_bytes(&scene.session.document, "dxf", scene.session.document.version)
        .unwrap_or_else(|e| panic!("save to dxf: {e}"));
    let reloaded = crate::io::load_bytes("dwg_native_named_param.dxf", bytes)
        .unwrap_or_else(|e| panic!("reload dxf: {e}"));

    let group = native_group(&reloaded, owner);
    assert!(
        group
            .nodes
            .iter()
            .any(|n| n.class_name == "AcDistanceConstraint"),
        "expected the distance constraint node to survive, got {:?}",
        group
            .nodes
            .iter()
            .map(|n| &n.class_name)
            .collect::<Vec<_>>()
    );
    assert!(
        has_variable_named(&reloaded, "gap"),
        "expected the named variable to survive a DXF round trip"
    );
}

#[test]
fn resaving_replaces_rather_than_accumulates_native_objects() {
    let mut scene = Scene::new();
    let a = line_entity(&mut scene, (0.0, 0.0), (10.0, 0.0));
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(a)],
            None,
        );

    scene.sync_native_parametric_graph();
    let first_count = scene.session.document.objects.len();
    scene.sync_native_parametric_graph();
    let second_count = scene.session.document.objects.len();
    assert_eq!(
        first_count, second_count,
        "a resave with the same constraints must not accumulate new objects"
    );
}

#[test]
fn a_standard_rigid_set_and_its_constraints_remain_editable() {
    let mut scene = Scene::new();
    let a = line_entity(&mut scene, (0.0, 0.0), (10.0, 0.0));
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(a)],
            None,
        );
    scene.sync_native_parametric_graph();

    let owner = scene.session.document.header.model_space_block_handle;
    let group_handle = native_group_handle(&scene.session.document, owner);
    let Some(ObjectType::Associative(AssociativeObject {
        data: AssociativeData::ConstraintGroup(group),
        ..
    })) = scene.session.document.objects.get_mut(&group_handle)
    else {
        panic!("expected a native constraint group");
    };
    let geometry_id = group
        .nodes
        .iter()
        .find(|node| node.class_name == "AcConstrainedBoundedLine")
        .map(|node| node.node_id)
        .expect("line geometry should exist");
    for node in &mut group.nodes {
        if node.node_id == geometry_id {
            if let AssocConstraintNodeData::BoundedLine {
                geometry_node_id, ..
            } = &mut node.data
            {
                *geometry_node_id = 99;
            }
        }
    }
    group.nodes.push(AssocConstraintNode {
        node_id: 99,
        class_name: "AcConstrainedRigidSet".to_string(),
        data: AssocConstraintNodeData::RigidSet {
            geometry_dependency: Handle::NULL,
            geometry_node_id: 0,
            reserved: false,
            transform: [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ],
            geometry_ids: vec![geometry_id],
        },
        ..Default::default()
    });

    scene.load_parametric_constraints_from_document();
    let imported = scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("standard group should be imported");
    assert!(imported
        .constraints
        .iter()
        .any(|constraint| constraint.kind == ConstraintKind::Horizontal));
    assert!(imported
        .constraints
        .iter()
        .any(|constraint| constraint.kind == ConstraintKind::RigidSet));

    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Vertical,
            vec![ParametricRef::whole(a)],
            None,
        );
    scene.sync_native_parametric_graph();

    let groups: Vec<_> = native_group_handles(&scene.session.document, owner)
        .into_iter()
        .filter_map(|handle| match scene.session.document.objects.get(&handle) {
            Some(ObjectType::Associative(AssociativeObject {
                data: AssociativeData::ConstraintGroup(group),
                ..
            })) => Some(group),
            _ => None,
        })
        .collect();
    assert!(groups.iter().any(|group| group
        .nodes
        .iter()
        .any(|node| matches!(node.data, AssocConstraintNodeData::RigidSet { .. }))));
    assert!(groups.iter().any(|group| group
        .nodes
        .iter()
        .any(|node| node.class_name == "AcVerticalConstraint")));

    let horizontal = scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .constraints
        .iter_mut()
        .find(|constraint| constraint.kind == ConstraintKind::Horizontal)
        .expect("imported horizontal constraint");
    horizontal.enabled = false;
    scene.sync_native_parametric_graph();
    let Some(ObjectType::Associative(AssociativeObject {
        data: AssociativeData::ConstraintGroup(group),
        ..
    })) = scene.session.document.objects.get(&group_handle)
    else {
        panic!("retained group should exist");
    };
    assert!(group.nodes.iter().any(|node| {
        node.class_name == "AcHorizontalConstraint" && !constraint_is_active(&node.data)
    }));
}

#[test]
fn an_empty_constraint_set_leaves_no_native_network() {
    let mut scene = Scene::new();
    let _ = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
    scene.sync_native_parametric_graph();

    let owner = scene.session.document.header.model_space_block_handle;
    let dict = scene.session.document.extension_dictionary_handle(owner);
    if let Some(dict) = dict {
        if let Some(ObjectType::Dictionary(dictionary)) = scene.session.document.objects.get(&dict) {
            assert!(
                dictionary.get(NETWORK_DICTIONARY_KEY).is_none(),
                "an unconstrained scope should not materialize a native network"
            );
        }
    }
}

fn model_space_has_native_network(scene: &Scene) -> bool {
    native_scope_network_handle(
        &scene.session.document,
        scene.session.document.header.model_space_block_handle,
    )
    .is_some()
}

#[test]
fn sync_creates_the_standard_graph_for_a_new_constraint() {
    let mut scene = Scene::new();
    let a = line_entity(&mut scene, (0.0, 0.0), (10.0, 0.0));
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(a)],
            None,
        );

    scene.sync_native_parametric_graph();
    assert!(
        model_space_has_native_network(&scene),
        "a new constraint should immediately create its standard graph"
    );
}

/// These `ConstraintKind`s all reuse the same generic
/// `Geometrical`-shaped node path `geometrical_class_name` drives (see
/// its own doc comment) — one representative mix of ref shapes (2 whole
/// entities, an asymmetric point+whole pair, and a 3-ref case) is
/// enough to confirm that path handles them all, without one dedicated
/// test per kind.
#[test]
fn new_constraint_kinds_round_trip_with_their_own_dwg_native_class_names() {
    for ext in ["dxf", "dwg"] {
        let mut scene = Scene::new();
        let circle_a = circle_entity(&mut scene, (0.0, 0.0), 3.0);
        let circle_b = circle_entity(&mut scene, (5.0, 5.0), 1.0);
        let line_a = line_entity(&mut scene, (0.0, 0.0), (10.0, 0.0));
        let line_b = line_entity(&mut scene, (3.0, 4.0), (7.0, 6.0));
        let marker = line_entity(&mut scene, (20.0, 20.0), (21.0, 21.0));
        let axis = line_entity(&mut scene, (0.0, 0.0), (0.0, 10.0));

        let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
        set.add(
            ConstraintKind::Concentric,
            vec![
                ParametricRef::center(circle_a),
                ParametricRef::center(circle_b),
            ],
            None,
        );
        set.add(
            ConstraintKind::Colinear,
            vec![ParametricRef::whole(line_a), ParametricRef::whole(line_b)],
            None,
        );
        set.add(
            ConstraintKind::Fixed,
            vec![ParametricRef::whole(line_a)],
            None,
        );
        set.add(
            ConstraintKind::CenterPoint,
            vec![
                ParametricRef::point(marker, 0),
                ParametricRef::center(circle_a),
            ],
            None,
        );
        set.add(
            ConstraintKind::Midpoint,
            vec![
                ParametricRef::point(marker, 1),
                ParametricRef::whole(line_a),
            ],
            None,
        );
        set.add(
            ConstraintKind::PointOnCurve,
            vec![
                ParametricRef::point(marker, 0),
                ParametricRef::whole(circle_a),
            ],
            None,
        );
        set.add(
            ConstraintKind::EqualDistance,
            vec![
                ParametricRef::point(line_b, 0),
                ParametricRef::point(line_b, 1),
                ParametricRef::point(line_a, 0),
                ParametricRef::point(line_a, 1),
            ],
            None,
        );
        set.add(
            ConstraintKind::Symmetric,
            vec![
                ParametricRef::center(circle_a),
                ParametricRef::center(circle_b),
                ParametricRef::whole(axis),
            ],
            None,
        );
        set.add(
            ConstraintKind::Normal,
            vec![ParametricRef::whole(circle_a), ParametricRef::whole(line_a)],
            None,
        );

        scene.sync_native_parametric_graph();
        let owner = scene.session.document.header.model_space_block_handle;

        let bytes = crate::io::save_to_bytes(&scene.session.document, ext, scene.session.document.version)
            .unwrap_or_else(|e| panic!("save to {ext}: {e}"));
        let reloaded = crate::io::load_bytes(&format!("new_kinds.{ext}"), bytes)
            .unwrap_or_else(|e| panic!("reload {ext}: {e}"));

        let group = native_group(&reloaded, owner);
        let class_names: Vec<&str> =
            group.nodes.iter().map(|n| n.class_name.as_str()).collect();

        for expected in [
            "AcConcentricConstraint",
            "AcColinearConstraint",
            "AcFixedConstraint",
            "AcCenterPointConstraint",
            "AcMidPointConstraint",
            "AcPointCurveConstraint",
            "AcEqualDistanceConstraint",
            "AcSymmetricConstraint",
            "AcNormalConstraint",
        ] {
            assert!(
                class_names.contains(&expected),
                "{ext}: missing {expected} node, got {class_names:?}"
            );
        }
    }
}

/// Constraint-parity Phase 1: an Arc registers in the solver as its own
/// center/radius (`parametric_solve.rs`'s `EntityGeom::Circle` reuse), and
/// this module already had constrained-arc geometry-dependency
/// support in place before that. This confirms the two sides actually
/// meet: a Concentric/Tangent/Radius constraint referencing an arc
/// still gets its expected class names AND its geometry node is the
/// arc-specific one, through a real DWG/DXF byte round trip — not just
/// the in-memory graph this test module builds directly.
#[test]
fn constraints_referencing_an_arc_round_trip_with_the_arc_geometry_node() {
    for ext in ["dxf", "dwg"] {
        let mut scene = Scene::new();
        let arc = arc_entity(&mut scene, (0.0, 0.0), 4.0);
        let circle = circle_entity(&mut scene, (10.0, -6.0), 2.0);

        let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
        set.add(
            ConstraintKind::Concentric,
            vec![ParametricRef::center(arc), ParametricRef::center(circle)],
            None,
        );
        set.add(
            ConstraintKind::Radius,
            vec![ParametricRef::whole(arc)],
            Some(crate::scene::named_parameters::DrivingValue::Literal(9.0)),
        );

        scene.sync_native_parametric_graph();
        let owner = scene.session.document.header.model_space_block_handle;

        let bytes = crate::io::save_to_bytes(&scene.session.document, ext, scene.session.document.version)
            .unwrap_or_else(|e| panic!("save to {ext}: {e}"));
        let reloaded = crate::io::load_bytes(&format!("arc_ref.{ext}"), bytes)
            .unwrap_or_else(|e| panic!("reload {ext}: {e}"));

        let group = native_group(&reloaded, owner);
        let class_names: Vec<&str> =
            group.nodes.iter().map(|n| n.class_name.as_str()).collect();
        assert!(
            class_names.contains(&"AcConcentricConstraint"),
            "{ext}: missing concentric constraint, got {class_names:?}"
        );
        assert!(
            class_names.contains(&"AcRadiusDiameterConstraint"),
            "{ext}: missing radius/diameter constraint, got {class_names:?}"
        );
        assert!(
            group
                .nodes
                .iter()
                .any(|n| n.class_name == "AcConstrainedArc"),
            "{ext}: the arc should have its own geometry node, got {class_names:?}"
        );
    }
}

/// Constraint-parity Phase 4b: a Coincident constraint referencing an
/// arc's actual *endpoint* (marker 0, not its center via `-3` or its
/// whole curve) round-trips correctly too — `ParametricRef`'s marker is
/// serialized generically regardless of what entity type or point it
/// addresses, so this needs no dedicated DWG-side wiring beyond what
/// already existed; this test is here to actually confirm that rather
/// than assume it.
#[test]
fn a_coincident_constraint_on_an_arcs_endpoint_round_trips() {
    for ext in ["dxf", "dwg"] {
        let mut scene = Scene::new();
        let arc = arc_entity(&mut scene, (0.0, 0.0), 4.0);
        let line = line_entity(&mut scene, (20.0, 20.0), (21.0, 20.0));

        scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace)
            .add(
                ConstraintKind::Coincident,
                vec![ParametricRef::point(arc, 0), ParametricRef::point(line, 0)],
                None,
            );

        scene.sync_native_parametric_graph();
        let owner = scene.session.document.header.model_space_block_handle;

        let bytes = crate::io::save_to_bytes(&scene.session.document, ext, scene.session.document.version)
            .unwrap_or_else(|e| panic!("save to {ext}: {e}"));
        let reloaded = crate::io::load_bytes(&format!("arc_endpoint_ref.{ext}"), bytes)
            .unwrap_or_else(|e| panic!("reload {ext}: {e}"));

        let group = native_group(&reloaded, owner);
        let class_names: Vec<&str> =
            group.nodes.iter().map(|n| n.class_name.as_str()).collect();
        assert!(
            class_names.contains(&"AcPointCoincidenceConstraint"),
            "{ext}: missing point-coincidence constraint, got {class_names:?}"
        );
        assert!(
            group
                .nodes
                .iter()
                .any(|n| n.class_name == "AcConstrainedArc"),
            "{ext}: the arc should still have its own geometry node, got {class_names:?}"
        );
    }
}

#[test]
fn an_ellipse_constraint_round_trips_in_the_native_graph() {
    for ext in ["dxf", "dwg"] {
        let mut scene = Scene::new();
        let ellipse = scene.add_entity(EntityType::Ellipse(
            Box::new(document::entities::Ellipse::from_center_axes(
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(4.0, 0.0, 0.0),
                0.5,
            )),
        ));
        let circle = circle_entity(&mut scene, (10.0, 10.0), 2.0);

        let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
        set.add(
            ConstraintKind::Concentric,
            vec![
                ParametricRef::center(ellipse),
                ParametricRef::center(circle),
            ],
            None,
        );
        set.add(
            ConstraintKind::Fixed,
            vec![ParametricRef::whole(circle)],
            None,
        );

        scene.sync_native_parametric_graph();
        let owner = scene.session.document.header.model_space_block_handle;

        let bytes = crate::io::save_to_bytes(&scene.session.document, ext, scene.session.document.version)
            .unwrap_or_else(|e| panic!("save to {ext}: {e}"));
        let reloaded_doc = crate::io::load_bytes(&format!("ellipse_ref.{ext}"), bytes)
            .unwrap_or_else(|e| panic!("reload {ext}: {e}"));

        let group = native_group(&reloaded_doc, owner);
        let class_names: Vec<&str> =
            group.nodes.iter().map(|n| n.class_name.as_str()).collect();
        assert!(
            class_names.contains(&"AcFixedConstraint"),
            "{ext}: the other constraint should still persist, got {class_names:?}"
        );
        assert!(
            class_names.contains(&"AcConcentricConstraint"),
            "{ext}: missing ellipse-referencing constraint, got {class_names:?}"
        );
        assert!(
            class_names.contains(&"AcConstrainedEllipse"),
            "{ext}: missing ellipse geometry node, got {class_names:?}"
        );

        let mut reloaded_scene = Scene::new();
        reloaded_scene.session.document = reloaded_doc;
        reloaded_scene.load_parametric_constraints_from_document();
        let restored = reloaded_scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .unwrap_or_else(|| {
                panic!("{ext}: no ModelSpace constraint set survived the round trip")
            });
        let kinds: Vec<ConstraintKind> = restored.constraints.iter().map(|c| c.kind).collect();
        assert!(
            kinds.contains(&ConstraintKind::Concentric),
            "{ext}: the ellipse constraint should round-trip through the associative graph, got {kinds:?}"
        );
    }
}

/// Constraint-parity Phase 2: `Diameter`/`DistanceX`/`DistanceY` reuse
/// `Radius`'/`Distance`'s own DWG class with a different
/// `RadiusDiameterConstrType`/`DirectionType` mode byte, matching real
/// the native format's representation (this module's own research, folded into
/// `dimensional_class_name`'s doc comment). Confirms that byte actually
/// survives a real DWG/DXF write+read, not just the in-memory node this
/// module built.
#[test]
fn diameter_and_directed_distance_constraints_round_trip_with_their_mode_byte() {
    for ext in ["dxf", "dwg"] {
        let mut scene = Scene::new();
        let circle = circle_entity(&mut scene, (0.0, 0.0), 3.0);
        let line = line_entity(&mut scene, (0.0, 0.0), (10.0, 0.0));

        let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
        set.add(
            ConstraintKind::Diameter,
            vec![ParametricRef::whole(circle)],
            Some(DrivingValue::Literal(16.0)),
        );
        set.add(
            ConstraintKind::DistanceX,
            vec![ParametricRef::point(line, 0), ParametricRef::point(line, 1)],
            Some(DrivingValue::Literal(10.0)),
        );
        set.add(
            ConstraintKind::DistanceY,
            vec![ParametricRef::point(line, 0), ParametricRef::point(line, 1)],
            Some(DrivingValue::Literal(3.0)),
        );

        scene.sync_native_parametric_graph();
        let owner = scene.session.document.header.model_space_block_handle;

        let bytes = crate::io::save_to_bytes(&scene.session.document, ext, scene.session.document.version)
            .unwrap_or_else(|e| panic!("save to {ext}: {e}"));
        let reloaded = crate::io::load_bytes(&format!("diameter_directed.{ext}"), bytes)
            .unwrap_or_else(|e| panic!("reload {ext}: {e}"));

        let group = native_group(&reloaded, owner);
        let radius_diameter_nodes: Vec<_> = group
            .nodes
            .iter()
            .filter_map(|n| match &n.data {
                AssocConstraintNodeData::RadiusDiameter { mode, .. } => Some(*mode),
                _ => None,
            })
            .collect();
        assert_eq!(radius_diameter_nodes, vec![1], "{ext}: Diameter should round-trip as mode=1 (kCircleDiameter), got {radius_diameter_nodes:?}");

        let distance_nodes: Vec<_> = group
            .nodes
            .iter()
            .filter_map(|n| match &n.data {
                AssocConstraintNodeData::Distance {
                    direction_type,
                    distance,
                    ..
                } => Some((*direction_type, *distance)),
                _ => None,
            })
            .collect();
        assert_eq!(
            distance_nodes.len(),
            2,
            "{ext}: expected DistanceX and DistanceY nodes, got {distance_nodes:?}"
        );
        assert!(
            distance_nodes.contains(&(1, Some(Vector3::new(1.0, 0.0, 0.0)))),
            "{ext}: DistanceX should round-trip as direction_type=1 with a (1,0,0) direction, got {distance_nodes:?}"
        );
        assert!(
            distance_nodes.contains(&(1, Some(Vector3::new(0.0, 1.0, 0.0)))),
            "{ext}: DistanceY should round-trip as direction_type=1 with a (0,1,0) direction, got {distance_nodes:?}"
        );
    }
}

#[test]
fn line_relative_distance_and_angle_sectors_round_trip() {
    for ext in ["dxf", "dwg"] {
        let mut scene = Scene::new();
        let measured = line_entity(&mut scene, (0.0, 0.0), (3.0, 4.0));
        let direction = line_entity(&mut scene, (-2.0, -2.0), (2.0, 2.0));

        let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
        let distance_id = set.add(
            ConstraintKind::DistanceDirected,
            vec![
                ParametricRef::point(measured, 0),
                ParametricRef::point(measured, 1),
                ParametricRef::whole(direction),
            ],
            Some(DrivingValue::Literal(7.0)),
        );
        let distance = set
            .constraints
            .iter_mut()
            .find(|constraint| constraint.id == distance_id)
            .unwrap();
        distance.distance_direction_type = distance_direction_type::PARALLEL_TO_LINE;
        distance.distance_direction = Some(Vector3::new(
            std::f64::consts::FRAC_1_SQRT_2,
            std::f64::consts::FRAC_1_SQRT_2,
            0.0,
        ));

        let angle_id = set.add(
            ConstraintKind::Angle,
            vec![
                ParametricRef::whole(measured),
                ParametricRef::whole(direction),
            ],
            Some(DrivingValue::Literal(30.0)),
        );
        set.constraints
            .iter_mut()
            .find(|constraint| constraint.id == angle_id)
            .unwrap()
            .angle_sector = angle_sector::ANTIPARALLEL_COUNTERCLOCKWISE;

        let angle3_id = set.add(
            ConstraintKind::Angle3Point,
            vec![
                ParametricRef::point(measured, 0),
                ParametricRef::point(measured, 1),
                ParametricRef::point(direction, 1),
            ],
            Some(DrivingValue::Literal(45.0)),
        );
        set.constraints
            .iter_mut()
            .find(|constraint| constraint.id == angle3_id)
            .unwrap()
            .angle_sector = angle_sector::ANTIPARALLEL_CLOCKWISE;

        scene.sync_native_parametric_graph();
        let owner = scene.session.document.header.model_space_block_handle;
        let bytes = crate::io::save_to_bytes(&scene.session.document, ext, scene.session.document.version)
            .unwrap_or_else(|error| panic!("save to {ext}: {error}"));
        let document = crate::io::load_bytes(&format!("directed.{ext}"), bytes)
            .unwrap_or_else(|error| panic!("reload {ext}: {error}"));

        let group = native_group(&document, owner);
        assert!(group.nodes.iter().any(|node| matches!(
            node.data,
            AssocConstraintNodeData::Distance {
                direction_type: distance_direction_type::PARALLEL_TO_LINE,
                ..
            }
        )));
        let mut sectors: Vec<_> = group
            .nodes
            .iter()
            .filter_map(|node| match node.data {
                AssocConstraintNodeData::Angle { sector_type, .. } => Some(sector_type),
                _ => None,
            })
            .collect();
        sectors.sort_unstable();
        assert_eq!(
            sectors,
            vec![
                angle_sector::ANTIPARALLEL_CLOCKWISE,
                angle_sector::ANTIPARALLEL_COUNTERCLOCKWISE,
            ]
        );

        let mut restored = Scene::new();
        restored.session.document = document;
        restored.load_named_parameters_from_document();
        restored.load_parametric_constraints_from_document();
        let restored = restored
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .unwrap();
        let distance = restored
            .constraints
            .iter()
            .find(|constraint| constraint.kind == ConstraintKind::DistanceDirected)
            .unwrap();
        assert_eq!(
            distance.distance_direction_type,
            distance_direction_type::PARALLEL_TO_LINE
        );
        assert_eq!(distance.refs.len(), 3);
        let mut restored_sectors: Vec<_> = restored
            .constraints
            .iter()
            .filter(|constraint| {
                matches!(
                    constraint.kind,
                    ConstraintKind::Angle | ConstraintKind::Angle3Point
                )
            })
            .map(|constraint| constraint.angle_sector)
            .collect();
        restored_sectors.sort_unstable();
        assert_eq!(restored_sectors, sectors);
    }
}
