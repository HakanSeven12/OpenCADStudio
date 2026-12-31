use super::super::named_parameters::DrivingValue;
use super::super::parametric_constraints::{
    ConstraintKind, ParametricConstraint, ParametricConstraintSet, ParametricRef,
    ParametricScope,
};
use super::Scene;
use document::entities::EntityType;
use document::types::Vector3;

/// `constraints_in_drawing_order` over a standalone set (test helper —
/// the production paths borrow the view from a scene-owned set).
fn constraints_in_drawing_order<'a>(
    document: &document::Document,
    set: &'a ParametricConstraintSet,
) -> Vec<&'a ParametricConstraint> {
    let view: Vec<&ParametricConstraint> = set.constraints.iter().collect();
    super::constraints_in_drawing_order(document, &view)
}

fn spatial_circle(center: Vector3, radius: f64) -> document::entities::Circle {
    let normal = Vector3::UNIT_Y;
    let (x, y, z) = crate::entities::transform::wcs_point_to_ocs(
        (center.x, center.y, center.z),
        (normal.x, normal.y, normal.z),
    );
    let mut circle = document::entities::Circle::from_coords(x, y, z, radius);
    circle.normal = normal;
    circle
}

#[test]
fn sweep_order_propagation_matches_literal_sweeps() {
    use std::collections::HashSet;
    fn literal(pairs: &[(u32, u32)], known: &mut Vec<u32>) -> Vec<(usize, bool)> {
        let mut fired = Vec::new();
        loop {
            let before = fired.len();
            for (index, &(a, b)) in pairs.iter().enumerate() {
                match (known.contains(&a), known.contains(&b)) {
                    (true, false) => {
                        known.push(b);
                        fired.push((index, true));
                    }
                    (false, true) => {
                        known.push(a);
                        fired.push((index, false));
                    }
                    _ => {}
                }
            }
            if fired.len() == before {
                return fired;
            }
        }
    }
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut next = |bound: u32| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % u64::from(bound)) as u32
    };
    for case in 0..500 {
        let nodes = 2 + case % 40;
        let pairs: Vec<(u32, u32)> = (0..next(3 * nodes) + 1)
            .map(|_| (next(nodes), next(nodes)))
            .collect();
        let seeds: Vec<u32> = (0..next(3) + 1).map(|_| next(nodes)).collect();
        let mut expected_known = seeds.clone();
        let expected = literal(&pairs, &mut expected_known);
        let mut known: HashSet<u32> = seeds.into_iter().collect();
        let fired = super::propagate_in_sweep_order(&pairs, &mut known);
        assert_eq!(fired, expected, "case {case}: {pairs:?}");
        assert_eq!(known, expected_known.into_iter().collect::<HashSet<_>>());
    }
    // A chain against the sweep direction, one link learned per sweep.
    let chain: Vec<(u32, u32)> = (0..200).map(|i| (i, i + 1)).collect();
    let mut known: HashSet<u32> = [200].into_iter().collect();
    let fired = super::propagate_in_sweep_order(&chain, &mut known);
    let expected: Vec<(usize, bool)> = (0..200).rev().map(|i| (i, false)).collect();
    assert_eq!(fired, expected);

    // A cycle seeded at two nodes: the lower index learns its neighbour in
    // the same sweep, and the pair closing the cycle fires nothing.
    let cycle = [(0, 1), (1, 2), (2, 3), (3, 0)];
    let mut expected_known = vec![0, 3];
    let expected = literal(&cycle, &mut expected_known);
    let mut known: HashSet<u32> = [0, 3].into_iter().collect();
    assert_eq!(
        super::propagate_in_sweep_order(&cycle, &mut known),
        expected
    );
    assert_eq!(known, expected_known.into_iter().collect::<HashSet<_>>());
}

#[test]
fn polyline_constraint_order_follows_stored_vertices_for_open_and_closed_polylines() {
    use document::entities::{LwPolyline, LwVertex, Polyline2D, Vertex2D};
    for closed in [false, true] {
        let mut scene = Scene::new();
        let points = [(8.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0)];
        let mut light = LwPolyline::new();
        light.vertices = points
            .iter()
            .map(|&(x, y)| LwVertex::from_coords(x, y))
            .collect();
        light.is_closed = closed;
        let mut heavy = Polyline2D::new();
        heavy.vertices = points
            .iter()
            .map(|&(x, y)| Vertex2D::new(Vector3::new(x, y, 0.0)))
            .collect();
        heavy.flags.set_closed(closed);
        for entity in [EntityType::LwPolyline(light), EntityType::Polyline2D(Box::new(heavy))] {
            let handle = scene.add_entity(entity);
            let mut refs = vec![
                ParametricRef::point(handle, 0),
                ParametricRef::segment(handle, 0),
                ParametricRef::point(handle, 1),
                ParametricRef::segment_midpoint(handle, 1),
                ParametricRef::point(handle, 2),
                ParametricRef::segment(handle, 2),
                ParametricRef::point(handle, 3),
            ];
            if closed {
                refs.push(ParametricRef::segment(handle, 3));
            }
            let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
            for reference in refs.iter().rev() {
                set.add(ConstraintKind::Fixed, vec![*reference], None);
            }
            let ordered = constraints_in_drawing_order(&scene.session.document, &set);
            assert_eq!(ordered.iter().map(|c| c.refs[0]).collect::<Vec<_>>(), refs);
            assert_eq!(
                super::polyline_ref_order(&scene.session.document, ParametricRef::segment(handle, 1)),
                super::polyline_ref_order(
                    &scene.session.document,
                    ParametricRef::segment_midpoint(handle, 1)
                )
            );
            assert_eq!(
                set.constraints[0].refs[0],
                *refs.last().unwrap(),
                "persistent order must not change"
            );
        }
    }
}

#[test]
fn polyline_relations_follow_the_last_edge_without_swapping_reference_roles() {
    let mut scene = Scene::new();
    let mut polyline = document::entities::LwPolyline::new();
    polyline.vertices = [(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0)]
        .into_iter()
        .map(|(x, y)| document::entities::LwVertex::from_coords(x, y))
        .collect();
    polyline.is_closed = true;
    let handle = scene.add_entity(EntityType::LwPolyline(polyline));
    let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
    for (a, b) in [(3, 0), (1, 2), (1, 0)] {
        set.add(
            ConstraintKind::Perpendicular,
            vec![
                ParametricRef::segment(handle, a),
                ParametricRef::segment(handle, b),
            ],
            None,
        );
    }
    let ordered = constraints_in_drawing_order(&scene.session.document, &set);
    assert_eq!(
        ordered.iter().map(|c| c.id).collect::<Vec<_>>(),
        vec![2, 1, 0]
    );
    for constraint in ordered {
        assert_eq!(
            constraint.refs,
            set.constraints[constraint.id as usize].refs
        );
    }
}

#[test]
fn non_polyline_constraint_order_is_unchanged() {
    let mut scene = Scene::new();
    let line = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::ZERO,
        Vector3::new(4.0, 0.0, 0.0),
    )));
    let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
    for marker in [1, 0] {
        set.add(
            ConstraintKind::Fixed,
            vec![ParametricRef::point(line, marker)],
            None,
        );
    }
    set.add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(line)],
        None,
    );
    let ordered = constraints_in_drawing_order(&scene.session.document, &set);
    assert_eq!(
        ordered.iter().map(|c| c.id).collect::<Vec<_>>(),
        vec![0, 1, 2]
    );
}

#[test]
fn polyline_preview_satisfies_the_same_constraints_regardless_of_insertion_order() {
    for closed in [false, true] {
        let mut results = Vec::new();
        for reverse in [false, true] {
            let mut scene = Scene::new();
            let mut polyline = document::entities::LwPolyline::new();
            polyline.vertices = [(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0)]
                .into_iter()
                .map(|(x, y)| document::entities::LwVertex::from_coords(x, y))
                .collect();
            polyline.is_closed = closed;
            let handle = scene.add_entity(EntityType::LwPolyline(polyline));
            let mut constraints = vec![
                (
                    ConstraintKind::Horizontal,
                    vec![ParametricRef::segment(handle, 0)],
                ),
                (
                    ConstraintKind::Perpendicular,
                    vec![
                        ParametricRef::segment(handle, 0),
                        ParametricRef::segment(handle, 1),
                    ],
                ),
                (
                    ConstraintKind::Parallel,
                    vec![
                        ParametricRef::segment(handle, 0),
                        ParametricRef::segment(handle, 2),
                    ],
                ),
            ];
            if closed {
                constraints.push((
                    ConstraintKind::Perpendicular,
                    vec![
                        ParametricRef::segment(handle, 2),
                        ParametricRef::segment(handle, 3),
                    ],
                ));
            }
            if reverse {
                constraints.reverse();
            }
            let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
            for (kind, refs) in constraints {
                set.add(kind, refs, None);
            }
            let before = scene.session.document.get_entity(handle).unwrap().clone();
            let Some(EntityType::LwPolyline(polyline)) = scene.session.document.get_entity_mut(handle)
            else {
                panic!("polyline")
            };
            polyline.vertices[0].location = document::types::Vector2::new(-1.0, -2.0);
            let solved = scene.solve_parametric_constraints_preview(
                &[handle],
                &[ParametricRef::point(handle, 0)],
                true,
                &[(handle, before)],
            );
            let entity = &solved
                .iter()
                .find(|(h, _)| *h == handle)
                .expect("connected vertices must move")
                .1;
            let EntityType::LwPolyline(polyline) = entity else {
                panic!("polyline")
            };
            let points: Vec<_> = polyline.vertices.iter().map(|v| v.location).collect();
            assert_eq!(points[0], document::types::Vector2::new(-1.0, -2.0));
            assert!((points[0].y - points[1].y).abs() < 1e-7);
            assert!((points[1].x - points[2].x).abs() < 1e-7);
            assert!((points[2].y - points[3].y).abs() < 1e-7);
            if closed {
                assert!((points[3].x - points[0].x).abs() < 1e-7);
            }
            results.push(points);
        }
        for (a, b) in results[0].iter().zip(&results[1]) {
            assert!((a.x - b.x).abs() < 1e-7 && (a.y - b.y).abs() < 1e-7);
        }
    }
}

#[test]
fn perpendicular_line_grips_distinguish_shared_corner_and_free_ends() {
    use document::entities::Line;
    for (vertical, marker) in [(false, 0), (false, 1), (true, 1)] {
        let mut scene = Scene::new();
        let a = scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(4.0, 0.0, 0.0),
        )));
        let b = scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(0.0, 2.0, 0.0),
        )));
        let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
        set.add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(a)],
            None,
        );
        set.add(
            ConstraintKind::Perpendicular,
            vec![ParametricRef::whole(a), ParametricRef::whole(b)],
            None,
        );
        set.add(
            ConstraintKind::Coincident,
            vec![ParametricRef::point(a, 0), ParametricRef::point(b, 0)],
            None,
        );
        let originals =
            [a, b].map(|handle| (handle, scene.session.document.get_entity(handle).unwrap().clone()));
        let handle = if vertical { b } else { a };
        let target = Vector3::new(6.0, 3.0, 0.0);
        let Some(EntityType::Line(line)) = scene.session.document.get_entity_mut(handle) else {
            panic!("line")
        };
        if marker == 0 {
            line.start = target;
        } else {
            line.end = target;
        }
        let solved = scene.solve_parametric_constraints_preview(
            &[handle],
            &[ParametricRef::point(handle, marker)],
            true,
            &originals,
        );
        for (handle, entity) in solved {
            *scene.session.document.get_entity_mut(handle).unwrap() = entity;
        }
        let expected = if marker == 0 {
            [
                [target, Vector3::new(10.0, 3.0, 0.0)],
                [target, Vector3::new(6.0, 5.0, 0.0)],
            ]
        } else if vertical {
            [
                [Vector3::new(6.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0)],
                [Vector3::new(6.0, 0.0, 0.0), target],
            ]
        } else {
            [
                [Vector3::new(0.0, 3.0, 0.0), target],
                [Vector3::new(0.0, 3.0, 0.0), Vector3::new(0.0, 5.0, 0.0)],
            ]
        };
        for (handle, points) in [a, b].into_iter().zip(expected) {
            let Some(EntityType::Line(line)) = scene.session.document.get_entity(handle) else {
                panic!("line")
            };
            assert!(
                (line.start - points[0]).length() < 1e-7,
                "{vertical}/{marker}: {line:?}"
            );
            assert!(
                (line.end - points[1]).length() < 1e-7,
                "{vertical}/{marker}: {line:?}"
            );
        }
    }
}

#[test]
fn validation_rejects_unsupported_entity_shapes_and_planes() {
    let mut scene = Scene::new();
    let circle = scene.add_entity(EntityType::Circle(
        document::entities::Circle::from_center_radius(Vector3::ZERO, 2.0),
    ));
    assert!(scene
        .validate_parametric_constraint(
            ConstraintKind::Horizontal,
            &[ParametricRef::whole(circle)],
            None
        )
        .is_err());

    let lower = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(1.0, 0.0, 0.0),
    )));
    let upper = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 1.0),
        Vector3::new(1.0, 0.0, 1.0),
    )));
    assert!(scene
        .validate_parametric_constraint(
            ConstraintKind::Parallel,
            &[ParametricRef::whole(lower), ParametricRef::whole(upper)],
            None,
        )
        .is_err());
}

#[test]
fn validation_enforces_dimensional_value_domains() {
    let mut scene = Scene::new();
    let line = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(1.0, 0.0, 0.0),
    )));
    let refs = [ParametricRef::point(line, 0), ParametricRef::point(line, 1)];
    // A distance keeps a negative value's sign in the parameter and
    // measures its magnitude (`d1=-50`); a radius reads the same way
    // (`rad1=-20` is a radius of 20), and only zero leaves no circle.
    assert!(scene
        .validate_parametric_constraint(
            ConstraintKind::Distance,
            &refs,
            Some(&DrivingValue::Literal(-1.0)),
        )
        .is_ok());
    let circle = scene.add_entity(EntityType::Circle(
        document::entities::Circle::from_center_radius(Vector3::new(0.0, 0.0, 0.0), 1.0),
    ));
    assert!(scene
        .validate_parametric_constraint(
            ConstraintKind::Radius,
            &[ParametricRef::whole(circle)],
            Some(&DrivingValue::Literal(-1.0)),
        )
        .is_ok());
    assert!(scene
        .validate_parametric_constraint(
            ConstraintKind::Radius,
            &[ParametricRef::whole(circle)],
            Some(&DrivingValue::Literal(0.0)),
        )
        .is_err());
    assert!(scene
        .validate_parametric_constraint(
            ConstraintKind::DistanceX,
            &refs,
            Some(&DrivingValue::Literal(-1.0)),
        )
        .is_ok());
    assert!(scene
        .validate_parametric_constraint(
            ConstraintKind::DistanceX,
            &refs,
            Some(&DrivingValue::Literal(f64::NAN)),
        )
        .is_err());
}

#[test]
fn bulged_polyline_segment_registers_as_a_kernel_arc() {
    let mut scene = Scene::new();
    let mut polyline = document::entities::LwPolyline::new();
    polyline.vertices = vec![
        document::entities::LwVertex::with_bulge(document::types::Vector2::new(0.0, 0.0), 1.0),
        document::entities::LwVertex::from_coords(10.0, 0.0),
    ];
    let handle = scene.add_entity(EntityType::LwPolyline(polyline));
    let mut system = ocs_constraints::system::System::new();
    let geometry = super::geom::register_entity(&scene.session.document, &mut system, handle).unwrap();
    let segment = geometry.arc_segment(0).expect("expected an arc segment");

    assert!((system.store().get(segment.arc.circle.rad) - 5.0).abs() < 1.0e-9);
    assert!((segment.sweep - std::f64::consts::PI).abs() < 1.0e-9);
}

#[test]
fn ray_and_construction_line_constraints_solve_through_the_kernel() {
    let mut scene = Scene::new();
    let ray = scene.add_entity(EntityType::Ray(document::entities::Ray::new(
        Vector3::ZERO,
        Vector3::new(1.0, 1.0, 0.0),
    )));
    let xline = scene.add_entity(EntityType::XLine(document::entities::XLine::new(
        Vector3::new(5.0, 5.0, 0.0),
        Vector3::new(1.0, 1.0, 0.0),
    )));
    let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(ray)],
        None,
    );
    set.add(
        ConstraintKind::Vertical,
        vec![ParametricRef::whole(xline)],
        None,
    );

    scene.refresh_parametric_constraints(&[
        (ray, super::ChangeKind::Modified),
        (xline, super::ChangeKind::Modified),
    ]);

    let Some(EntityType::Ray(ray)) = scene.session.document.get_entity(ray) else {
        panic!("expected ray")
    };
    assert!(ray.direction.y.abs() < 1e-7);
    let Some(EntityType::XLine(xline)) = scene.session.document.get_entity(xline) else {
        panic!("expected construction line")
    };
    assert!(xline.direction.x.abs() < 1e-7);
}

// The bulk of this stage's coverage (Horizontal/Parallel/Distance/
// Coincident solving, unrelated edits not triggering a resolve) lives
// in `tests/parametric_constraints_solve.rs`, which only needs `pub` API.
// This one test needs `record_undo_before`/`take_undo_recording`
// (`pub`), so it stays internal.
#[test]
fn one_edit_that_ripples_through_a_constraint_still_records_as_one_undo_step() {
    let mut scene = Scene::new();
    let a = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    )));
    let b = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(0.0, 5.0, 0.0),
        Vector3::new(10.0, 5.0, 0.0),
    )));

    let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::Parallel,
        vec![ParametricRef::whole(a), ParametricRef::whole(b)],
        None,
    );
    scene.session.parametric_constraints.push(set);

    scene.begin_undo_recording();
    // A real command (Move, grip-drag commit, ...) records its own
    // before-image before mutating.
    let before_a = scene.session.document.get_entity_arc(a);
    scene.record_undo_before(a, before_a);
    if let Some(EntityType::Line(l)) = scene.session.document.get_entity_mut(a) {
        l.end = Vector3::new(10.0, 6.0, 0.0);
    }
    scene.bump_entities(&[(a, super::ChangeKind::Modified)]);
    let recording = scene
        .session.take_undo_recording()
        .expect("an undo recording should still be open");

    let (entities, _objects, _parametric_constraints, _named_parameters, _designations) =
        recording.into_recorded_images();
    let touched: std::collections::HashSet<_> = entities.iter().map(|(h, _)| *h).collect();
    assert!(
        touched.contains(&a),
        "the directly-edited line must be in the undo delta"
    );
    assert!(
        touched.contains(&b),
        "the constraint-solved neighbor must ride the same undo delta"
    );
}

/// Erasing an entity records the removed constraints in the same undo
/// transaction as the geometry.
#[test]
fn erasing_a_constrained_entity_records_its_scope_for_undo() {
    let mut scene = Scene::new();
    let a = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    )));
    let b = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(10.0, 0.0, 0.0),
        Vector3::new(20.0, 5.0, 0.0),
    )));
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Coincident,
            vec![ParametricRef::point(a, 1), ParametricRef::point(b, 0)],
            None,
        );
    assert_eq!(
        scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .unwrap()
            .constraints
            .len(),
        1
    );

    scene.begin_undo_recording();
    scene.erase_entities(&[a]);

    // Ensure the test exercises restoration rather than a no-op.
    assert_eq!(
        scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .map_or(0, |s| s.constraints.len()),
        0,
        "the constraint touching the erased line should be gone from the live set"
    );

    let recording = scene
        .session.take_undo_recording()
        .expect("an undo recording should still be open");
    let (_entities, _objects, parametric_constraints, _named_parameters, _designations) =
        recording.into_recorded_images();
    assert_eq!(
        parametric_constraints.len(),
        1,
        "the touched scope's before-image must be captured"
    );
    let (scope, before) = &parametric_constraints[0];
    assert_eq!(*scope, ParametricScope::ModelSpace);
    assert_eq!(
        before.constraints.len(),
        1,
        "the before-image must still hold the constraint as it was before the erase"
    );
    assert_eq!(before.constraints[0].kind, ConstraintKind::Coincident);
    assert_eq!(
        before.constraints[0].refs,
        vec![ParametricRef::point(a, 1), ParametricRef::point(b, 0)]
    );

    // What `apply_delta_state` does with this on undo: install the
    // before-image back as the live scope state.
    *scene.parametric_constraint_set_mut(*scope) = before.clone();
    assert_eq!(
        scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .unwrap()
            .constraints
            .len(),
        1,
        "restoring the before-image must bring the constraint back"
    );
}

/// A grip preview lets the paired line and tangent circle follow the
/// edited line while preserving their sizes and parallel separation.
#[test]
fn preview_solve_preserves_parallel_spacing_through_tangent_radius() {
    let mut scene = Scene::new();
    let a = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(0.0, 10.0, 0.0),
    )));
    let b = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(2.0, 0.0, 0.0),
        Vector3::new(2.0, 10.0, 0.0),
    )));
    let circle = scene.add_entity(EntityType::Circle(
        document::entities::Circle::from_center_radius(Vector3::new(1.0, 5.0, 0.0), 1.0),
    ));
    let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::Parallel,
        vec![ParametricRef::whole(a), ParametricRef::whole(b)],
        None,
    );
    set.add(
        ConstraintKind::Tangent,
        vec![ParametricRef::whole(a), ParametricRef::whole(circle)],
        None,
    );
    set.add(
        ConstraintKind::Tangent,
        vec![ParametricRef::whole(b), ParametricRef::whole(circle)],
        None,
    );
    scene.session.parametric_constraints.push(set);

    let a_before = scene.session.document.get_entity(a).unwrap().clone();
    if let Some(EntityType::Line(l)) = scene.session.document.get_entity_mut(a) {
        l.end = Vector3::new(2.0, 10.0, 0.0);
    }
    let b_before = scene.session.document.get_entity(b).cloned();

    let solved = scene.solve_parametric_constraints_preview(
        &[a],
        &[ParametricRef::point(a, 0), ParametricRef::point(a, 1)],
        true,
        &[(a, a_before)],
    );
    assert_eq!(
        scene.session.document.get_entity(b),
        b_before.as_ref(),
        "preview must not mutate the document"
    );
    let solved_entity = |handle| {
        solved
            .iter()
            .find(|(candidate, _)| *candidate == handle)
            .map(|(_, entity)| entity)
            .unwrap_or_else(|| scene.session.document.get_entity(handle).unwrap())
    };
    let EntityType::Line(moved_a) = solved_entity(a) else {
        panic!("expected a Line")
    };
    let EntityType::Line(moved_b) = solved_entity(b) else {
        panic!("expected a Line")
    };
    let EntityType::Circle(moved_circle) = solved_entity(circle) else {
        panic!("expected a Circle")
    };
    assert_eq!(moved_a.start, Vector3::new(0.0, 0.0, 0.0));
    assert_eq!(moved_a.end, Vector3::new(2.0, 10.0, 0.0));
    assert_ne!(solved_entity(b), b_before.as_ref().unwrap());
    let dir_a = moved_a.end - moved_a.start;
    let dir_b = moved_b.end - moved_b.start;
    let cross = dir_a.x * dir_b.y - dir_a.y * dir_b.x;
    assert!(cross.abs() < 1.0e-6);
    let offset = moved_b.start - moved_a.start;
    let separation = (dir_a.x * offset.y - dir_a.y * offset.x).abs() / dir_a.length();
    assert!(
        (separation - 2.0).abs() < 1.0e-6,
        "separation={separation}, a={moved_a:?}, b={moved_b:?}, circle={moved_circle:?}"
    );
    assert!((moved_circle.radius - 1.0).abs() < 1.0e-9);
}

#[test]
fn rigid_set_preserves_relative_geometry_after_one_member_moves() {
    let mut scene = Scene::new();
    let a = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    )));
    let b = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(0.0, 5.0, 0.0),
        Vector3::new(10.0, 5.0, 0.0),
    )));
    let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::RigidSet,
        vec![ParametricRef::whole(a), ParametricRef::whole(b)],
        None,
    );
    set.constraints[0].rigid_points = vec![
        (ParametricRef::point(a, 0), Vector3::new(0.0, 0.0, 0.0)),
        (ParametricRef::point(a, 1), Vector3::new(10.0, 0.0, 0.0)),
        (ParametricRef::point(b, 0), Vector3::new(0.0, 5.0, 0.0)),
        (ParametricRef::point(b, 1), Vector3::new(10.0, 5.0, 0.0)),
    ];
    scene.session.parametric_constraints.push(set);

    if let Some(EntityType::Line(line)) = scene.session.document.get_entity_mut(b) {
        line.start.y += 10.0;
        line.end.y += 10.0;
    }
    scene.bump_entities(&[(b, super::ChangeKind::Modified)]);

    let endpoints = |handle| {
        let EntityType::Line(line) = scene.session.document.get_entity(handle).unwrap() else {
            panic!("expected a line")
        };
        (line.start, line.end)
    };
    let (a0, a1) = endpoints(a);
    let (b0, b1) = endpoints(b);
    let distance = |first: Vector3, second: Vector3| {
        let delta = second - first;
        (delta.x * delta.x + delta.y * delta.y).sqrt()
    };
    assert!((distance(a0, a1) - 10.0).abs() < 1.0e-6);
    assert!((distance(b0, b1) - 10.0).abs() < 1.0e-6);
    assert!((distance(a0, b0) - 5.0).abs() < 1.0e-6);
    assert!((distance(a1, b1) - 5.0).abs() < 1.0e-6);
}

#[test]
fn implicit_midpoint_recomputes_with_its_parent_line() {
    let mut scene = Scene::new();
    let carrier = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    )));
    let anchor = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(7.0, 3.0, 0.0),
        Vector3::new(7.0, 8.0, 0.0),
    )));
    let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::Fixed,
        vec![ParametricRef::whole(anchor)],
        None,
    );
    set.add(
        ConstraintKind::Coincident,
        vec![
            ParametricRef::point(carrier, -2),
            ParametricRef::point(anchor, 0),
        ],
        None,
    );

    scene.bump_entities(&[(carrier, super::ChangeKind::Modified)]);

    let EntityType::Line(line) = scene.session.document.get_entity(carrier).unwrap() else {
        panic!("expected line");
    };
    let midpoint = (line.start + line.end) * 0.5;
    assert!((midpoint - Vector3::new(7.0, 3.0, 0.0)).length() < 1.0e-7);
}

#[test]
fn spline_endpoint_participates_in_the_kernel_constraint_system() {
    let mut scene = Scene::new();
    let spline = scene.add_entity(EntityType::Spline(
        Box::new(document::entities::Spline::from_control_points(
            3,
            vec![
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(2.0, 1.0, 0.0),
                Vector3::new(4.0, 1.0, 0.0),
                Vector3::new(6.0, 0.0, 0.0),
            ],
        )),
    ));
    let anchor = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(9.0, 4.0, 0.0),
        Vector3::new(9.0, 7.0, 0.0),
    )));
    let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::Fixed,
        vec![ParametricRef::whole(anchor)],
        None,
    );
    set.add(
        ConstraintKind::Coincident,
        vec![
            ParametricRef::point(spline, 1),
            ParametricRef::point(anchor, 0),
        ],
        None,
    );

    scene.bump_entities(&[(anchor, super::ChangeKind::Modified)]);

    let EntityType::Spline(spline) = scene.session.document.get_entity(spline).unwrap() else {
        panic!("expected spline");
    };
    let end = spline.control_points.last().copied().unwrap();
    assert!((end - Vector3::new(9.0, 4.0, 0.0)).length() < 1.0e-7);
}

#[test]
fn smooth_constraint_recomputes_the_spline_after_its_target_moves() {
    let mut scene = Scene::new();
    let target = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(5.0, 0.0, 0.0),
    )));
    let mut spline = document::entities::Spline::new();
    spline.degree = 3;
    spline.control_points = vec![
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(1.0, 2.0, 0.0),
        Vector3::new(3.0, 2.0, 0.0),
        Vector3::new(5.0, 3.0, 0.0),
    ];
    spline.knots = ocs_geom::space::clamped_uniform_knots(3, 4);
    let spline = scene.add_entity(EntityType::Spline(Box::new(spline)));
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Smooth,
            vec![
                ParametricRef::point(spline, 0),
                ParametricRef::point(target, 0),
            ],
            None,
        );

    if let Some(EntityType::Line(line)) = scene.session.document.get_entity_mut(target) {
        line.start.y = 1.0;
        line.end.y = 1.0;
    }
    scene.bump_entities(&[(target, super::ChangeKind::Modified)]);

    let EntityType::Spline(spline) = scene.session.document.get_entity(spline).unwrap() else {
        panic!("expected spline");
    };
    let curve = crate::entities::spline::nurbs3(spline).unwrap();
    let jet =
        ocs_geom::space::CurveJet::from_nurbs(&curve, ocs_geom::space::SplineEnd::Start).unwrap();
    assert!((jet.point[0] - 0.0).abs() < 1e-9);
    assert!((jet.point[1] - 1.0).abs() < 1e-9);
    assert!(jet.tangent[1].abs() < 1e-9, "jet={jet:?}");
    assert!(ocs_geom::space::Vec3::from(jet.curvature).length() < 5e-3);
}

#[test]
fn smooth_constraint_uses_the_selected_polyline_arc_curvature() {
    let mut scene = Scene::new();
    let mut target = document::entities::LwPolyline::new();
    target.vertices = vec![
        document::entities::LwVertex::with_bulge(document::types::Vector2::new(0.0, 0.0), 1.0),
        document::entities::LwVertex::from_coords(10.0, 0.0),
    ];
    let target = scene.add_entity(EntityType::LwPolyline(target));
    let mut spline = document::entities::Spline::new();
    spline.degree = 3;
    spline.control_points = vec![
        Vector3::new(2.0, 1.0, 0.0),
        Vector3::new(3.0, 2.0, 0.0),
        Vector3::new(4.0, 3.0, 0.0),
        Vector3::new(5.0, 3.0, 0.0),
    ];
    spline.knots = ocs_geom::space::clamped_uniform_knots(3, 4);
    let spline = scene.add_entity(EntityType::Spline(Box::new(spline)));
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Smooth,
            vec![
                ParametricRef::point(spline, 0),
                ParametricRef::point(target, 0),
                ParametricRef::segment(target, 0),
            ],
            None,
        );

    scene.bump_entities(&[(target, super::ChangeKind::Modified)]);

    let EntityType::Spline(spline) = scene.session.document.get_entity(spline).unwrap() else {
        panic!("expected spline");
    };
    let curve = crate::entities::spline::nurbs3(spline).unwrap();
    let jet =
        ocs_geom::space::CurveJet::from_nurbs(&curve, ocs_geom::space::SplineEnd::Start).unwrap();
    assert!(ocs_geom::space::Vec3::from(jet.point).length() < 1.0e-9);
    assert!(jet.tangent[0].abs() < 1.0e-9, "jet={jet:?}");
    assert!(
        (ocs_geom::space::Vec3::from(jet.curvature).length() - 0.2).abs() < 2.0e-4,
        "jet={jet:?}"
    );
}

#[test]
fn smooth_constraint_accepts_a_stale_normal_on_an_arbitrary_plane() {
    let mut scene = Scene::new();
    let target = scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 1.0),
        Vector3::new(5.0, 0.0, 1.0),
    )));
    let mut source = document::entities::Spline::new();
    source.degree = 3;
    source.normal = Vector3::UNIT_Z;
    source.control_points = vec![
        Vector3::new(1.0, 0.0, 0.0),
        Vector3::new(2.0, 0.0, 2.0),
        Vector3::new(4.0, 0.0, 2.0),
        Vector3::new(5.0, 0.0, 3.0),
    ];
    source.knots = ocs_geom::space::clamped_uniform_knots(3, 4);
    let source = scene.add_entity(EntityType::Spline(Box::new(source)));
    let refs = vec![
        ParametricRef::point(source, 0),
        ParametricRef::point(target, 0),
    ];
    assert!(scene
        .validate_parametric_constraint(ConstraintKind::Smooth, &refs, None)
        .is_ok());
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(ConstraintKind::Smooth, refs, None);

    scene.bump_entities(&[(target, super::ChangeKind::Modified)]);

    let EntityType::Spline(source) = scene.session.document.get_entity(source).unwrap() else {
        panic!("expected spline");
    };
    let curve = crate::entities::spline::nurbs3(source).unwrap();
    let jet =
        ocs_geom::space::CurveJet::from_nurbs(&curve, ocs_geom::space::SplineEnd::Start).unwrap();
    assert!(
        ocs_geom::space::Vec3::from(jet.point).distance(ocs_geom::space::Vec3::new(0.0, 0.0, 1.0))
            < 1.0e-9
    );
    assert!(jet.tangent[1].abs() < 1.0e-9 && jet.tangent[2].abs() < 1.0e-9);
}

#[test]
fn spatial_concentric_initial_solve_keeps_the_first_circle_fixed() {
    let mut scene = Scene::new();
    let first = scene.add_entity(EntityType::Circle(spatial_circle(Vector3::ZERO, 2.0)));
    let second = scene.add_entity(EntityType::Circle(spatial_circle(
        Vector3::new(5.0, 0.0, 3.0),
        4.0,
    )));
    let first_ref = ParametricRef::center(first);
    let second_ref = ParametricRef::center(second);
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Concentric,
            vec![first_ref, second_ref],
            None,
        );

    scene.bump_entities_with_initial_parametric_policy(
        &[
            (first, super::ChangeKind::Modified),
            (second, super::ChangeKind::Modified),
        ],
        &[first_ref],
        true,
        &[],
    );

    let EntityType::Circle(first_circle) = scene.session.document.get_entity(first).unwrap() else {
        panic!("expected circle");
    };
    let EntityType::Circle(second_circle) = scene.session.document.get_entity(second).unwrap() else {
        panic!("expected circle");
    };
    assert!(first_circle.center_wcs().length() < 1.0e-9);
    assert!(second_circle.center_wcs().length() < 1.0e-9);
    assert!((second_circle.radius - 4.0).abs() < 1.0e-12);
}

#[test]
fn spatial_concentric_chain_follows_the_driven_end() {
    let mut scene = Scene::new();
    let handles = [1.0, 2.0, 3.0].map(|radius| {
        scene.add_entity(EntityType::Circle(spatial_circle(Vector3::ZERO, radius)))
    });
    let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::Concentric,
        vec![
            ParametricRef::center(handles[0]),
            ParametricRef::center(handles[1]),
        ],
        None,
    );
    set.add(
        ConstraintKind::Concentric,
        vec![
            ParametricRef::center(handles[1]),
            ParametricRef::center(handles[2]),
        ],
        None,
    );
    let driven_center = Vector3::new(8.0, 0.0, -3.0);
    *scene.session.document.get_entity_mut(handles[2]).unwrap() =
        EntityType::Circle(spatial_circle(driven_center, 3.0));

    scene.bump_entities_with_parametric_driven(
        &[(handles[2], super::ChangeKind::Modified)],
        &[ParametricRef::whole(handles[2])],
    );

    for handle in handles {
        let EntityType::Circle(circle) = scene.session.document.get_entity(handle).unwrap() else {
            panic!("expected circle");
        };
        assert!((circle.center_wcs() - driven_center).length() < 1.0e-9);
    }
}
