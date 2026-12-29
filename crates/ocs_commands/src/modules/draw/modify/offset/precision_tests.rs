use super::*;
use crate::command::{DynamicInput, HoverEntity};

// At this scale adjacent f32 coordinates are 0.5 m apart. The two side
// picks in each test deliberately occupy the same f32 cell.
const CENTRE: DVec3 = DVec3::new(6_521_454.125, 6_596_871.125, 0.0);
const TOL: f64 = 1e-7;

fn circle() -> EntityType {
    let mut c = CircleEnt {
        center: Vector3::new(CENTRE.x, CENTRE.y, 0.0),
        radius: 0.4,
        ..Default::default()
    };
    c.common.handle = Handle::new(1);
    EntityType::Circle(c)
}

fn assert_circle(wire: &WireModel, radius: f64) {
    assert!(wire.points.len() > 2);
    for i in 0..wire.points.len() {
        let actual = wire.point_world(i, 1.0).distance(CENTRE);
        assert!(
            (actual - radius).abs() < TOL,
            "vertex {i}: {actual} vs {radius}"
        );
    }
}

#[test]
fn small_circle_preview_switches_sides_and_matches_the_commit() {
    let mut cmd = OffsetCommand::new(vec![circle()]);
    cmd.on_text_input("0.2");
    for (dx, radius) in [(0.39, 0.2), (0.41, 0.6)] {
        cmd.on_entity_pick(Handle::new(1), CENTRE + DVec3::X * 0.4);
        let cursor = CENTRE + DVec3::X * dx;
        let wires = cmd.on_preview_wires(cursor);
        assert_eq!(wires.len(), 1);
        assert_circle(&wires[0], radius);
        let CmdResult::Edit(DocumentEdit::CommitEntity(EntityType::Circle(c))) =
            cmd.on_point(cursor)
        else {
            panic!("expected a concentric circle");
        };
        assert_eq!((c.center.x, c.center.y), (CENTRE.x, CENTRE.y));
        assert!((c.radius - radius).abs() < TOL);
        assert!(cmd.on_preview_wires(cursor).is_empty());
    }
}

#[test]
fn diagonal_line_follows_the_cursor_across_the_source() {
    let end = CENTRE + DVec3::new(3.0, 4.0, 0.0);
    let mut line = LineEnt::from_coords(CENTRE.x, CENTRE.y, 0.0, end.x, end.y, 0.0);
    line.common.handle = Handle::new(2);
    let mut cmd = OffsetCommand::new(vec![EntityType::Line(line)]);
    cmd.on_text_input("0.2");
    let mid = (CENTRE + end) * 0.5;
    cmd.on_entity_pick(Handle::new(2), mid);
    let normal = DVec3::new(-0.8, 0.6, 0.0);
    for sign in [1.0, -1.0] {
        let wires = cmd.on_preview_wires(mid + normal * (sign * 0.04));
        assert_eq!(wires.len(), 1);
        for (i, source) in [CENTRE, end].into_iter().enumerate() {
            let actual = wires[0].point_world(i, 1.0);
            let expected = source + normal * (sign * 0.2);
            assert!(actual.distance(expected) < TOL, "{actual} vs {expected}");
        }
    }
    let CmdResult::Edit(DocumentEdit::CommitEntity(EntityType::Line(copy))) =
        cmd.on_point(mid - normal * 0.04)
    else {
        panic!("expected a parallel line");
    };
    let expected = CENTRE - normal * 0.2;
    assert!((copy.start.x - expected.x).abs() < TOL);
    assert!((copy.start.y - expected.y).abs() < TOL);
}

#[test]
fn through_and_signed_distance_use_the_actual_circle() {
    let mut cmd = OffsetCommand::with_selection(vec![], vec![circle()]);
    let cursor = CENTRE + DVec3::new(0.36, 0.48, 0.0);
    assert!((cmd.dyn_live_value(cursor).unwrap() - 0.2).abs() < TOL);
    assert_circle(&cmd.on_preview_wires(cursor)[0], 0.6);
    let Some(CmdResult::Edit(DocumentEdit::CommitEntity(EntityType::Circle(c)))) =
        cmd.on_text_input("-0.2")
    else {
        panic!("expected an inward offset");
    };
    assert!((c.radius - 0.2).abs() < TOL);
}

#[test]
fn reference_distance_and_hover_keep_survey_coordinates() {
    let mut cmd = OffsetCommand::new(vec![circle()]);
    let second = CENTRE + DVec3::Y * 0.2;
    cmd.on_point(CENTRE);
    let band = &cmd.on_preview_wires(second)[0];
    assert!(band.point_world(0, 1.0).distance(CENTRE) < TOL);
    assert!(band.point_world(1, 1.0).distance(second) < TOL);
    cmd.on_point(second);
    let hover = &cmd.on_hover_entity(Handle::new(1), CENTRE)[0];
    assert!(hover.is_halo());
    assert_circle(hover, 0.4);
}

// Each example has its rightmost point at CENTRE, with a vertical tangent.
// The expected X extent is independent of the preview tessellation.
fn examples() -> [(&'static str, EntityType); 8] {
    let (x, y) = (CENTRE.x, CENTRE.y);
    let base = Vector3::new(x, y - 1.0, 0.0);
    let up = Vector3::new(0.0, 1.0, 0.0);
    let mut arc = ArcEnt::new();
    arc.center = Vector3::new(x - 0.4, y, 0.0);
    arc.radius = 0.4;
    arc.end_angle = std::f64::consts::PI;
    let mut ellipse = EllipseEnt::new();
    ellipse.center = Vector3::new(x - 1.0, y, 0.0);
    ellipse.major_axis = Vector3::new(1.0, 0.0, 0.0);
    ellipse.minor_axis_ratio = 0.7;
    ellipse.end_parameter = std::f64::consts::TAU;
    let mut spline = SplineEnt::new();
    spline.degree = 3;
    spline.knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    spline.control_points = vec![
        Vector3::new(x, y, 0.0),
        Vector3::new(x, y + 1.0, 0.0),
        Vector3::new(x - 0.5, y + 2.0, 0.0),
        Vector3::new(x - 1.0, y + 3.0, 0.0),
    ];
    let mut polyline = LwPolyline::new();
    polyline.vertices = vec![
        LwVertex::from_coords(x, y - 1.0),
        LwVertex::from_coords(x, y + 1.0),
        LwVertex::from_coords(x - 1.0, y + 1.0),
    ];
    [
        (
            "LINE",
            EntityType::Line(LineEnt::from_coords(x, y - 1.0, 0.0, x, y + 1.0, 0.0)),
        ),
        ("XLINE", EntityType::XLine(XLineEnt::new(base, up))),
        (
            "RAY",
            EntityType::Ray(document::entities::Ray::new(base, up)),
        ),
        (
            "CIRCLE",
            EntityType::Circle(CircleEnt {
                center: arc.center,
                radius: arc.radius,
                ..Default::default()
            }),
        ),
        ("ARC", EntityType::Arc(arc)),
        ("LWPOLYLINE", EntityType::LwPolyline(polyline)),
        ("ELLIPSE", EntityType::Ellipse(Box::new(ellipse))),
        ("SPLINE", EntityType::Spline(Box::new(spline))),
    ]
}

#[test]
fn all_supported_objects_keep_both_sides_at_survey_coordinates() {
    for (kind, mut entity) in examples() {
        assert!(is_offsettable(&entity));
        let handle = Handle::new(1);
        entity.common_mut().handle = handle;
        for (input, distance) in [("0.2", 0.2), ("T", 0.04)] {
            let mut cmd = OffsetCommand::new(vec![entity.clone()]);
            cmd.on_text_input(input);
            for sign in [-1.0, 1.0] {
                cmd.on_entity_pick(handle, CENTRE);
                let cursor = CENTRE + DVec3::X * (sign * 0.04);
                let live = cmd.dyn_live_value(cursor).unwrap();
                assert!((live - distance).abs() < TOL, "{kind} {input}: {live}");
                let wires = cmd.on_preview_wires(cursor);
                assert_eq!(wires.len(), 1, "{kind} {input} {sign}");
                let CmdResult::Edit(DocumentEdit::CommitEntity(copy)) = cmd.on_point(cursor) else {
                    panic!("{kind} {input} {sign}: missing copy");
                };
                let points = entity_wire_pts(&copy);
                let x_max = points
                    .iter()
                    .map(|p| p[0])
                    .fold(f64::NEG_INFINITY, f64::max);
                let offset = x_max - CENTRE.x;
                assert!(
                    (offset - sign * distance).abs() < TOL,
                    "{kind} {input} {sign}: offset {offset}"
                );
                assert_eq!(wires[0].points.len(), points.len());
                for (i, p) in points.into_iter().enumerate() {
                    let actual = wires[0].point_world(i, 1.0);
                    assert!(
                        actual.distance(DVec3::from_array(p)) < TOL,
                        "{kind} vertex {i}"
                    );
                }
            }
        }
    }
}

#[test]
fn multiple_stops_at_zero_radius_without_leaving_a_preview() {
    let mut cmd = OffsetCommand::new(vec![circle()]);
    cmd.on_text_input("0.2");
    cmd.on_entity_pick(Handle::new(1), CENTRE + DVec3::X * 0.4);
    cmd.on_text_input("M");
    assert_circle(&cmd.on_preview_wires(CENTRE)[0], 0.2);
    assert!(matches!(
        cmd.on_point(CENTRE),
        CmdResult::Edit(DocumentEdit::CommitEntity(_))
    ));
    assert!(cmd.on_preview_wires(CENTRE).is_empty());
    assert!(matches!(cmd.on_point(CENTRE), CmdResult::NeedPoint));
    assert_circle(&cmd.on_preview_wires(CENTRE + DVec3::X)[0], 0.4);
    assert!(matches!(cmd.on_undo_step(), Some(CmdResult::UndoDocument)));
    assert!(cmd.on_preview_wires(CENTRE).is_empty());
}

#[test]
fn through_uses_the_circles_plane_and_preserves_its_normal() {
    let EntityType::Circle(mut c) = circle() else {
        unreachable!()
    };
    c.normal = Vector3::new(0.0, 1.0, 0.0);
    let plane = crate::entities::curve::circle_curve(&c).plane;
    let cursor = DVec3::from_array(plane.point_at([c.center.x, c.center.y + 0.6]));
    let mut cmd = OffsetCommand::with_selection(vec![], vec![EntityType::Circle(c.clone())]);
    let CmdResult::Edit(DocumentEdit::CommitEntity(EntityType::Circle(copy))) =
        cmd.on_point(cursor)
    else {
        panic!("expected an extruded circle");
    };
    assert_eq!(copy.normal, c.normal);
    assert_eq!(copy.center, c.center);
    assert!((copy.radius - 0.6).abs() < TOL);
}

#[test]
fn unbounded_objects_have_nearby_preview_vertices_and_no_measurement_cutoff() {
    let base = Vector3::new(CENTRE.x, CENTRE.y, 0.0);
    let dir = Vector3::new(3.0, 4.0, 0.0);
    let along = DVec3::new(0.6, 0.8, 0.0);
    let normal = DVec3::new(-0.8, 0.6, 0.0);
    for (entity, sign) in [
        (
            EntityType::Ray(document::entities::Ray::new(base, dir)),
            1.0,
        ),
        (EntityType::XLine(XLineEnt::new(base, dir)), -1.0),
    ] {
        let mut cmd = OffsetCommand::with_selection(vec![], vec![entity]);
        let near = CENTRE + along * sign + normal * 0.2;
        let wire = &cmd.on_preview_wires(near)[0];
        assert!((0..wire.points.len()).any(|i| wire.point_world(i, 1.0).distance(near) < TOL));
        let far = CENTRE + along * (sign * 2_000_000.0) + normal * 0.2;
        assert!((cmd.dyn_live_value(far).unwrap() - 0.2).abs() < TOL);
    }
}

/// On the front face of a cube, in the UCS drawn on it (#6204).
#[test]
fn an_upright_rectangle_and_line_offset_in_their_own_face() {
    let mut rect = LwPolyline::new();
    rect.vertices = [[20.0, 20.0], [80.0, 20.0], [80.0, 80.0], [20.0, 80.0]]
        .map(|[x, y]| LwVertex::from_coords(x, y))
        .to_vec();
    rect.is_closed = true;
    rect.normal = Vector3::new(0.0, -1.0, 0.0);
    let line = LineEnt::from_coords(20.0, 0.0, 20.0, 80.0, 0.0, 20.0);
    let face = WorkingPlane::new(DVec3::ZERO, DVec3::X, DVec3::Z);
    let inside = DVec3::new(50.0, 0.0, 40.0);
    let offset = |entity: EntityType, typed: &str| {
        let mut cmd = OffsetCommand::with_selection(vec![], vec![entity]);
        cmd.set_working_plane(face);
        assert_eq!(cmd.on_preview_wires(inside).len(), 1);
        match cmd.on_text_input(typed) {
            Some(CmdResult::Edit(DocumentEdit::CommitEntity(entity))) => entity_wire_pts(&entity),
            _ => panic!("no offset"),
        }
    };
    let extent = |points: Vec<[f64; 3]>| {
        points.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(low, high), p| {
            (low.min(DVec3::from(*p)), high.max(DVec3::from(*p)))
        })
    };
    for (entity, typed, low, high) in [
        (EntityType::LwPolyline(rect.clone()), "10", [30.0, 0.0, 30.0], [70.0, 0.0, 70.0]),
        (EntityType::LwPolyline(rect), "-10", [10.0, 0.0, 10.0], [90.0, 0.0, 90.0]),
        (EntityType::Line(line.clone()), "10", [20.0, 0.0, 30.0], [80.0, 0.0, 30.0]),
        (EntityType::Line(line), "-10", [20.0, 0.0, 10.0], [80.0, 0.0, 10.0]),
    ] {
        let (a, b) = extent(offset(entity, typed));
        assert!(a.distance(DVec3::from(low)) < TOL, "{typed}: {a}");
        assert!(b.distance(DVec3::from(high)) < TOL, "{typed}: {b}");
    }
}
