use super::*;
use crate::command::HoverEntity;
use crate::scene::assoc_array::{path_items, path_params};
use document::entities::{Arc, Circle, Line, LwPolyline, LwVertex, Ray};
use document::types::Vector3;

const CENTER: DVec3 = DVec3::new(6_517_637.156_6, 6_568_363.349_7, 0.0);
const RADIUS: f64 = 0.6;

fn as_vector(p: DVec3) -> Vector3 {
    Vector3::new(p.x, p.y, p.z)
}

fn quarter() -> EntityType {
    let mut arc = Arc::new();
    arc.center = as_vector(CENTER);
    arc.radius = RADIUS;
    arc.end_angle = std::f64::consts::FRAC_PI_2;
    EntityType::Arc(arc)
}

fn along(angle: f64) -> DVec3 {
    CENTER + RADIUS * DVec3::new(angle.cos(), angle.sin(), 0.0)
}

fn command(mut route: EntityType) -> ArrayPathCommand {
    route.common_mut().handle = Handle::new(2);
    let source = WireModel::solid_f64(
        "1".into(),
        vec![
            along(0.0).to_array(),
            (along(0.0) + DVec3::new(0.4, 0.2, 0.0)).to_array(),
        ],
        WireModel::WHITE,
        false,
    );
    let mut cmd = ArrayPathCommand::new(vec![Handle::new(1)], vec![source], vec![route]);
    cmd.default_count = 4;
    cmd.default_spacing = 0.0;
    cmd.measure = false;
    cmd.associative = false;
    cmd
}

fn assert_point(actual: DVec3, expected: DVec3) {
    assert!(
        actual.distance(expected) < 1e-7,
        "{actual:?} vs {expected:?}"
    );
}

#[test]
fn path_highlight_preserves_survey_coordinates_and_closes_the_seam() {
    let mut cmd = command(EntityType::Circle(Circle {
        center: as_vector(CENTER),
        radius: RADIUS,
        ..Default::default()
    }));
    let highlight = cmd.on_hover_entity(Handle::new(2), along(0.0));
    assert_eq!(highlight.len(), 1);
    let wire = &highlight[0];
    assert!(wire.is_halo());
    for i in 0..wire.points.len() {
        assert!((wire.point_world(i, 2.).distance(CENTER) - RADIUS).abs() < 1e-7);
    }
    assert_point(
        wire.point_world(0, 2.),
        wire.point_world(wire.points.len() - 1, 2.),
    );
}

#[test]
fn path_divide_uses_the_same_arc_tangents_for_preview_and_both_outputs() {
    for reversed in [false, true] {
        let mut cmd = command(quarter());
        let pick = along(if reversed { 1.5 } else { 0.1 });
        cmd.on_entity_pick(Handle::new(2), pick);
        let preview = cmd.on_preview_wires(pick);
        let CmdResult::Edit(DocumentEdit::BatchCopy(_, transforms)) = cmd.on_enter() else {
            panic!("expected copies")
        };
        let items = path_items(&path_params(4, 0.0, true, reversed), &quarter());
        assert_eq!((preview.len(), transforms.len(), items.len()), (3, 3, 4));
        for n in 1..4 {
            let angle = n as f64 * std::f64::consts::FRAC_PI_6 * if reversed { -1.0 } else { 1.0 };
            let expected = along(angle);
            assert_point(preview[n - 1].point_world(0, 2.), expected);
            let EntityTransform::Rotate {
                center,
                axis,
                angle_rad,
            } = transforms[n - 1]
            else {
                panic!("expected a rotation")
            };
            assert_point(
                center + glam::DQuat::from_axis_angle(axis, angle_rad) * (along(0.) - center),
                expected,
            );
            let local = items[0].1.inverse().transform_point3(along(0.));
            assert_point(items[n].1.transform_point3(local), expected);
        }
    }
}

#[test]
fn path_measure_follows_the_arc_even_with_just_two_items() {
    let EntityType::Arc(mut arc) = quarter() else {
        unreachable!()
    };
    arc.end_angle = 0.5; // 0.3 m of path holds the source and one copy.
    for (pick, sign) in [(0.0, 1.0), (0.5, -1.0)] {
        let mut cmd = command(EntityType::Arc(arc.clone()));
        cmd.measure = true;
        cmd.default_spacing = 0.2;
        cmd.on_entity_pick(Handle::new(2), along(pick));
        let preview = cmd.on_preview_wires(CENTER);
        assert_eq!(preview.len(), 1);
        let angle = sign * 0.2 / RADIUS;
        assert_point(preview[0].point_world(0, 2.), along(angle));
        let offset = glam::DQuat::from_rotation_z(angle) * DVec3::new(0.4, 0.2, 0.0);
        assert_point(preview[0].point_world(1, 2.), along(angle) + offset);
    }
}

#[test]
fn path_divide_on_a_circle_does_not_reverse_at_the_last_sample() {
    let mut cmd = command(EntityType::Circle(Circle {
        center: as_vector(CENTER),
        radius: RADIUS,
        ..Default::default()
    }));
    cmd.on_entity_pick(Handle::new(2), along(-1.5));
    let preview = cmd.on_preview_wires(CENTER);
    assert_eq!(preview.len(), 3);
    for (n, w) in preview.iter().enumerate() {
        assert_point(
            w.point_world(0, 2.),
            along((n + 1) as f64 * std::f64::consts::FRAC_PI_2),
        );
    }
}

#[test]
fn path_on_an_unequal_polyline_bisects_the_corner_in_both_directions() {
    let mut path = LwPolyline::new();
    path.vertices = [(0., 0.), (1., 0.), (1., 0.5)]
        .map(|(x, y)| LwVertex::from_coords(CENTER.x + x, CENTER.y + y))
        .to_vec();
    let route = EntityType::LwPolyline(path);
    for reversed in [false, true] {
        let mut cmd = command(route.clone());
        let end = CENTER + DVec3::new(1., 0.5, 0.);
        let pick = if reversed { end } else { CENTER };
        cmd.on_entity_pick(Handle::new(2), pick);
        let preview = cmd.on_preview_wires(pick);
        let items = path_items(&path_params(4, 0., true, reversed), &route);
        let index = if reversed { 1 } else { 2 };
        let angle = std::f64::consts::FRAC_PI_4 * if reversed { -1. } else { 1. };
        let start = along(0.);
        let corner = CENTER + DVec3::X;
        let expected = corner + glam::DQuat::from_rotation_z(angle) * (start - pick);
        assert_point(preview[index - 1].point_world(0, 2.), expected);
        let local = items[0].1.inverse().transform_point3(start);
        assert_point(items[index].1.transform_point3(local), expected);
    }
}

#[test]
fn path_default_spacing_uses_the_unrounded_selection_width() {
    let cmd = command(quarter());
    assert!((cmd.offered_spacing(&quarter()) - 0.6).abs() < 1e-7);
}

#[test]
fn path_rejects_an_unbounded_route_and_stays_ready_for_a_valid_pick() {
    let mut cmd = command(EntityType::Ray(Ray::new(
        as_vector(CENTER),
        Vector3::new(1., 0., 0.),
    )));
    assert!(cmd.on_hover_entity(Handle::new(2), CENTER).is_empty());
    cmd.on_entity_pick(Handle::new(2), CENTER);
    assert!(cmd.needs_entity_pick());
    assert!(cmd.on_preview_wires(CENTER).is_empty());
}

#[test]
fn path_line_uses_the_picked_end_and_a_constant_direction_at_large_coordinates() {
    let dp = DVec3::new(0.72, 0.54, 0.);
    let route = EntityType::Line(Line::from_points(as_vector(CENTER), as_vector(CENTER + dp)));
    let mut cmd = command(route.clone());
    cmd.on_entity_pick(Handle::new(2), CENTER + dp);
    let preview = cmd.on_preview_wires(CENTER);
    let items = path_items(&path_params(4, 0.0, true, true), &route);
    let start = along(0.0);
    for n in 1..4 {
        let expected = start - dp * n as f64 / 3.;
        assert_point(preview[n - 1].point_world(0, 2.), expected);
        let local = items[0].1.inverse().transform_point3(start);
        assert_point(items[n].1.transform_point3(local), expected);
    }
}

/// Rounding turns the segments of a straight run a little at survey
/// coordinates; the copies past its vertex are still plain moves.
#[test]
fn a_straight_run_with_a_vertex_moves_the_copies() {
    let start = DVec3::new(6_517_637.0, 6_568_363.0, 0.0);
    for turn in 1..40 {
        let direction = DVec3::new((turn as f64 * 0.157).cos(), (turn as f64 * 0.157).sin(), 0.0);
        let mut path = LwPolyline::new();
        path.vertices = [0.0, 37.3, 100.0]
            .map(|at| start + direction * at)
            .map(|p| LwVertex::from_coords(p.x, p.y))
            .to_vec();
        let mut cmd = command(EntityType::LwPolyline(path));
        cmd.on_entity_pick(Handle::new(2), start);
        let CmdResult::Edit(DocumentEdit::BatchCopy(_, transforms)) = cmd.on_enter() else {
            panic!("expected copies")
        };
        assert_eq!(transforms.len(), 3);
        assert!(
            transforms.iter().all(|t| matches!(t, EntityTransform::Translate(_))),
            "direction {turn}"
        );
    }
}
