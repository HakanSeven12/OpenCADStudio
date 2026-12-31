use super::*;
use crate::command::HoverEntity;

const ORIGIN: DVec3 = DVec3::new(6_517_637.156_6, 6_568_363.349_7, 0.0);
const EPS: f64 = 1e-7;

fn point(x: f64, y: f64) -> Vector3 {
    Vector3::new(ORIGIN.x + x, ORIGIN.y + y, 0.0)
}

fn line(p: Vector3, q: Vector3, id: u64) -> EntityType {
    let mut l = LineEnt::from_points(p, q);
    l.common.handle = Handle::new(id);
    EntityType::Line(l)
}

fn corner() -> Vec<EntityType> {
    vec![
        line(point(-1., 0.), point(1., 0.), 1),
        line(point(0., -0.9), point(0., 0.9), 2),
    ]
}

fn pick_corner(cmd: &mut dyn CadCommand) -> Vec<WireModel> {
    let p = ORIGIN + 0.7 * DVec3::X;
    let q = ORIGIN + 0.7 * DVec3::Y;
    cmd.on_entity_pick(Handle::new(1), p);
    cmd.hover_entity_mut()
        .unwrap()
        .on_hover_entity(Handle::new(2), q)
}

fn check_endpoints(wire: &WireModel, a: DVec3, b: DVec3) {
    assert!(wire.points.len() >= 2);
    let p = wire.point_world(0, 2.0);
    let q = wire.point_world(wire.points.len() - 1, 2.0);
    assert!(
        (p.distance(a) < EPS && q.distance(b) < EPS)
            || (p.distance(b) < EPS && q.distance(a) < EPS),
        "{}: {p:?} to {q:?}",
        wire.name
    );
}

#[test]
fn survey_fillet_and_chamfer_meet_the_same_two_cut_points() {
    for trim in [true, false] {
        let mut fillet = FilletCommand::new(0.2, corner());
        let mut chamfer = ChamferCommand::new(0.2, corner());
        chamfer.dist2 = 0.2;
        fillet.trim = trim;
        chamfer.trim = trim;
        for (cmd, name) in [
            (&mut fillet as &mut dyn CadCommand, "fillet_arc"),
            (&mut chamfer as &mut dyn CadCommand, "chamfer_line"),
        ] {
            let wires = pick_corner(cmd);
            let edge = wires.iter().find(|w| w.name == name).unwrap();
            check_endpoints(edge, ORIGIN + DVec3::X * 0.2, ORIGIN + DVec3::Y * 0.2);
            let mut halos = wires.iter().filter(|w| w.is_halo());
            check_endpoints(halos.next().unwrap(), ORIGIN - DVec3::X, ORIGIN + DVec3::X);
            check_endpoints(
                halos.next().unwrap(),
                ORIGIN - DVec3::Y * 0.9,
                ORIGIN + DVec3::Y * 0.9,
            );
            assert_eq!(wires.len(), if trim { 5 } else { 3 });
        }
    }
}

#[test]
fn survey_extensions_and_their_connector_keep_the_cut_points_highlighted() {
    let objects = vec![
        line(point(0.08, 0.), point(1., 0.), 1),
        line(point(0., 0.08), point(0., 1.), 2),
    ];
    let mut fillet = FilletCommand::new(0.04, objects.clone());
    let mut chamfer = ChamferCommand::new(0.04, objects);
    chamfer.dist2 = 0.04;
    fillet.trim = true;
    chamfer.trim = true;
    for cmd in [&mut fillet as &mut dyn CadCommand, &mut chamfer] {
        let wires = pick_corner(cmd);
        let mut halos = wires.iter().filter(|w| w.is_halo());
        let a = ORIGIN + 0.04 * DVec3::X;
        let b = ORIGIN + 0.04 * DVec3::Y;
        check_endpoints(halos.next().unwrap(), a, ORIGIN + DVec3::X);
        check_endpoints(halos.next().unwrap(), b, ORIGIN + DVec3::Y);
        check_endpoints(halos.next().unwrap(), a, b);
        assert!(halos.next().is_none());
    }
}

#[test]
fn survey_fillet_circle_is_visible_before_and_after_first_pick() {
    let mut c = document::entities::Circle::new();
    c.common.handle = Handle::new(1);
    c.center = point(0., 0.);
    c.radius = 0.4;
    let mut cmd = FilletCommand::new(
        0.2,
        vec![
            EntityType::Circle(c),
            line(point(0., -0.9), point(0., 0.9), 2),
        ],
    );
    let pick = ORIGIN + 0.4 * DVec3::X;
    let hover = cmd.on_hover_entity(Handle::new(1), pick);
    cmd.on_entity_pick(Handle::new(1), pick);
    let selected = cmd.on_hover_entity(Handle::NULL, pick);
    for wires in [hover, selected] {
        assert_eq!(wires.len(), 1);
        assert!(wires[0].is_halo() && wires[0].points.len() > 8);
        for i in 0..wires[0].points.len() {
            assert!((wires[0].point_world(i, 2.0).distance(ORIGIN) - 0.4).abs() < EPS);
        }
    }
}

#[test]
fn survey_ray_and_xline_keep_nearby_vertices_when_picked_and_trimmed() {
    use document::entities::{Ray, XLine};

    for mut source in [
        EntityType::Ray(Ray::new(point(-0.9, 0.), Vector3::new(1., 0., 0.))),
        EntityType::XLine(XLine::new(point(0., 0.), Vector3::new(1., 0., 0.))),
    ] {
        source.common_mut().handle = Handle::new(1);
        let all = vec![source, line(point(0., -0.9), point(0., 0.9), 2)];
        let mut fillet = FilletCommand::new(0.2, all.clone());
        let mut chamfer = ChamferCommand::new(0.2, all);
        fillet.trim = true;
        chamfer.trim = true;
        chamfer.dist2 = 0.2;
        for cmd in [&mut fillet as &mut dyn CadCommand, &mut chamfer] {
            let wires = pick_corner(cmd);
            let selected = wires
                .iter()
                .find(|w| w.is_halo() && w.color == WireModel::SELECTED)
                .unwrap();
            let cut = &wires[0];
            // Neither should be a single line ten million units long.
            assert!(selected.points.len() > 2 && cut.points.len() > 2);
            let start = ORIGIN + DVec3::X * 0.2;
            assert!(cut.point_world(0, 2.0).distance(start) < EPS);
            assert!(cut.point_world(1, 2.0).distance(start + DVec3::X) < EPS);
        }
    }
}

#[test]
fn survey_polyline_fillet_previews_the_rebuilt_corner_once() {
    let mut poly = LwPolyline::new();
    poly.common.handle = Handle::new(1);
    poly.vertices = [(-1., 0.), (0., 0.), (0., 1.)]
        .map(|(x, y)| LwVertex::from_coords(ORIGIN.x + x, ORIGIN.y + y))
        .to_vec();
    let mut cmd = FilletCommand::new(0.2, vec![EntityType::LwPolyline(poly)]);
    cmd.trim = true;
    cmd.on_entity_pick(Handle::new(1), ORIGIN - 0.7 * DVec3::X);
    let wires = cmd.on_hover_entity(Handle::new(1), ORIGIN + 0.7 * DVec3::Y);
    let mut result = wires.iter().filter(|w| !w.is_halo());
    let rebuilt = result.next().unwrap();
    assert!(result.next().is_none());
    check_endpoints(rebuilt, ORIGIN - DVec3::X, ORIGIN + DVec3::Y);
    for join in [ORIGIN - DVec3::X * 0.2, ORIGIN + DVec3::Y * 0.2] {
        assert!((0..rebuilt.points.len()).any(|i| rebuilt.point_world(i, 2.0).distance(join) < EPS));
    }
}

#[test]
fn survey_pick_follows_the_bulge_even_when_another_side_is_closer_than_its_chord() {
    let mut poly = LwPolyline::new();
    poly.common.handle = Handle::new(1);
    poly.vertices = [(-0.5, 0.), (0.5, 0.), (0.5, -0.4), (-0.5, -0.4)]
        .map(|(x, y)| LwVertex::from_coords(ORIGIN.x + x, ORIGIN.y + y))
        .to_vec();
    poly.vertices[0].bulge = 1.0;
    let pick = ORIGIN - 0.5 * DVec3::Y;
    assert!(chamfer_segment(&poly, [pick.x, pick.y]).is_none());
    let mut cmd = FilletCommand::new(0.2, vec![EntityType::LwPolyline(poly)]);
    let hover = cmd.on_hover_entity(Handle::new(1), pick);
    check_endpoints(&hover[0], ORIGIN - 0.5 * DVec3::X, ORIGIN + 0.5 * DVec3::X);
    assert!(hover[0].points.len() > 2);
}

#[test]
fn survey_fillet_of_a_terminal_arc_keeps_the_adjacent_straight_segment() {
    let mut poly = LwPolyline::new();
    poly.common.handle = Handle::new(1);
    poly.vertices = [(-1.25, -0.41), (-0.74, 0.39), (0.37, 0.39), (1.2, -0.4)]
        .map(|(x, y)| LwVertex::from_coords(ORIGIN.x + x, ORIGIN.y + y))
        .to_vec();
    poly.vertices[2].bulge = -0.26;
    let (a, _) = lwpoly_seg_as_arc(&poly, 2).unwrap();
    let on_arc = [ORIGIN.x + 0.8877, ORIGIN.y + 0.1029];
    let on_line = [ORIGIN.x + 0.46, ORIGIN.y - 0.2];
    let side = FilletEntity::from_lwpoly(&poly, Handle::new(1), on_arc);
    let line = FilletEntity::Line(LineEnt::from_points(point(-0.1, -0.2), point(1.47, -0.2)));
    for reverse in [false, true] {
        let (first, second, fillet) = if reverse {
            compute_fillet_entities(&line, on_line, &side, on_arc, 0.2)
        } else {
            compute_fillet_entities(&side, on_arc, &line, on_line, 0.2)
        }
        .unwrap();
        let EntityType::LwPolyline(after) = (if reverse { second } else { first }) else {
            panic!("expected the trimmed polyline")
        };
        for (old, new) in poly.vertices.iter().zip(&after.vertices).take(3) {
            assert!((old.location.x - new.location.x).abs() < EPS);
            assert!((old.location.y - new.location.y).abs() < EPS);
        }
        let (trimmed, _) = lwpoly_seg_as_arc(&after, 2).unwrap();
        assert!((trimmed.center - a.center).length() < EPS);
        assert!((trimmed.radius - a.radius).abs() < EPS);
        let Some(EntityType::Arc(join)) = fillet else {
            panic!("expected a joining arc")
        };
        let end = after.vertices[3].location;
        let touch = Vector3::new(end.x, end.y, 0.);
        let at = |angle: f64| {
            join.center + Vector3::new(join.radius * angle.cos(), join.radius * angle.sin(), 0.)
        };
        assert!((touch - at(join.end_angle)).length() < EPS);
        assert!((at(join.start_angle).y - on_line[1]).abs() < EPS);
    }
}

#[test]
fn survey_chamfer_never_replaces_a_bulge_with_its_chord() {
    let mut poly = LwPolyline::new();
    poly.common.handle = Handle::new(1);
    poly.vertices = [(-1., 0.), (0., 0.), (0., -1.)]
        .map(|(x, y)| LwVertex::from_coords(ORIGIN.x + x, ORIGIN.y + y))
        .to_vec();
    poly.vertices[1].bulge = -0.26;
    let a = ORIGIN - DVec3::X * 0.6;
    let b = ORIGIN + DVec3::new(0.13, -0.5, 0.0);
    for (p, q) in [(a, b), (b, a)] {
        let mut cmd = ChamferCommand::new(0.2, vec![EntityType::LwPolyline(poly.clone())]);
        cmd.dist2 = 0.2;
        cmd.trim = true;
        cmd.on_entity_pick(Handle::new(1), p);
        let wires = cmd.on_hover_entity(Handle::new(1), q);
        assert!(wires.iter().all(WireModel::is_halo));
        assert!(matches!(
            cmd.on_entity_pick(Handle::new(1), q),
            CmdResult::NeedPoint
        ));
    }
}
