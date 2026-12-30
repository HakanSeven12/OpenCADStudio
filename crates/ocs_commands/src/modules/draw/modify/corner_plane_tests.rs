use document::entities::{Arc, Circle, Line, LwPolyline, LwVertex};
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};
use glam::DVec3;

use super::fillet::{ChamferCommand, FilletCommand};
use super::trim::ProjectionFrame;
use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdResult};
use crate::entities::ucs_xform::UcsXform;

fn with_handle(mut entity: EntityType, handle: u64) -> EntityType {
    entity.common_mut().handle = Handle::new(handle);
    entity
}

fn line(x1: f64, y1: f64, x2: f64, y2: f64) -> EntityType {
    EntityType::Line(Line::from_coords(x1, y1, 0.0, x2, y2, 0.0))
}

fn circle(x: f64, y: f64, radius: f64) -> EntityType {
    let mut circle = Circle::new();
    circle.center = Vector3::new(x, y, 0.0);
    circle.radius = radius;
    EntityType::Circle(circle)
}

fn arc(x: f64, y: f64, radius: f64, from: f64, to: f64) -> EntityType {
    let mut arc = Arc::new();
    arc.center = Vector3::new(x, y, 0.0);
    arc.radius = radius;
    arc.start_angle = f64::to_radians(from);
    arc.end_angle = f64::to_radians(to);
    EntityType::Arc(arc)
}

fn polyline(points: &[(f64, f64)]) -> EntityType {
    let mut polyline = LwPolyline::new();
    polyline.vertices = points
        .iter()
        .map(|&(x, y)| LwVertex::new(Vector2::new(x, y)))
        .collect();
    EntityType::LwPolyline(polyline)
}

/// A wall: X along the world X axis, Y up, 40 behind the origin.
fn wall() -> (ProjectionFrame, UcsXform) {
    let mut ucs = document::tables::Ucs::new("WALL");
    ucs.origin = Vector3::new(5.0, 40.0, 3.0);
    ucs.x_axis = Vector3::new(1.0, 0.0, 0.0);
    ucs.y_axis = Vector3::new(0.0, 0.0, 1.0);
    let frame = UcsXform::from_ucs(&ucs);
    (ProjectionFrame::new(frame), frame)
}

/// Points along everything a command left, in drawing order.
fn drawn(result: CmdResult) -> Option<Vec<DVec3>> {
    let entities: Vec<EntityType> = match result {
        CmdResult::Edit(DocumentEdit::ReplaceMany(replacements, added)) => replacements
            .into_iter()
            .flat_map(|(_, entities)| entities)
            .chain(added)
            .collect(),
        CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(added)) => added,
        _ => return None,
    };
    let mut points: Vec<DVec3> = entities
        .iter()
        .flat_map(|entity| {
            let curve = crate::entities::curve::entity_curve(entity);
            match (entity, curve) {
                (EntityType::Line(line), _) => [line.start, line.end]
                    .iter()
                    .map(|p| DVec3::new(p.x, p.y, p.z))
                    .collect::<Vec<_>>(),
                (_, Some(curve)) => (0..=8)
                    .map(|k| DVec3::from_array(curve.point_at(k as f64 / 8.0)))
                    .collect(),
                _ => panic!("a line or a plane curve"),
            }
        })
        .collect();
    points.sort_by(|a, b| {
        let key = |p: &DVec3| [p.x, p.y, p.z].map(|v| (v * 1e6).round() as i64);
        key(a).cmp(&key(b))
    });
    Some(points)
}

/// Runs a command on two objects in plan and on the same objects on a wall,
/// and expects the same drawing there.
fn same_on_a_wall(
    name: &str,
    make: impl Fn(Vec<EntityType>) -> Box<dyn CadCommand>,
    objects: &[EntityType],
    picks: [(u64, f64, f64); 2],
) {
    let objects: Vec<EntityType> = objects
        .iter()
        .enumerate()
        .map(|(k, entity)| with_handle(entity.clone(), k as u64 + 1))
        .collect();
    let (frame, ucs) = wall();
    let mut on_wall = objects.clone();
    frame.entities_out(&mut on_wall);

    let run = |mut command: Box<dyn CadCommand>, place: &dyn Fn(DVec3) -> DVec3| {
        let mut last = CmdResult::NeedPoint;
        for (handle, x, y) in picks {
            last = command.on_entity_pick(Handle::new(handle), place(DVec3::new(x, y, 0.0)));
        }
        drawn(last)
    };
    let flat = run(make(objects), &|p| p).unwrap_or_else(|| panic!("{name}: made in plan"));
    let wall = run(make(on_wall), &|p| ucs.to_wcs(p))
        .unwrap_or_else(|| panic!("{name}: refused on the wall"));
    let mut flat: Vec<DVec3> = flat.into_iter().map(|p| ucs.to_wcs(p)).collect();
    assert_eq!(flat.len(), wall.len(), "{name}");
    for point in wall {
        let (nearest, distance) = flat
            .iter()
            .enumerate()
            .map(|(k, p)| (k, p.distance(point)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        assert!(distance < 1e-6, "{name}: {point} is {distance} away");
        flat.swap_remove(nearest);
    }
}

fn fillet(radius: f64) -> impl Fn(Vec<EntityType>) -> Box<dyn CadCommand> {
    move |entities| Box::new(FilletCommand::new(radius, entities))
}

fn chamfer(entities: Vec<EntityType>) -> Box<dyn CadCommand> {
    let mut command = ChamferCommand::new(2.0, entities);
    command.on_text_input("D 2 3");
    Box::new(command)
}

#[test]
fn fillet_rounds_curves_on_a_side_plane() {
    same_on_a_wall(
        "line and arc",
        fillet(2.0),
        &[line(0.0, 0.0, 30.0, 0.0), arc(30.0, 10.0, 10.0, 180.0, 300.0)],
        [(1, 5.0, 0.0), (2, 20.0, 10.0)],
    );
    same_on_a_wall(
        "circle and line",
        fillet(3.0),
        &[circle(0.0, 0.0, 10.0), line(20.0, -30.0, 20.0, 30.0)],
        [(1, 10.0, 0.0), (2, 20.0, 8.0)],
    );
    same_on_a_wall(
        "two circles",
        fillet(8.0),
        &[circle(0.0, 0.0, 10.0), circle(30.0, 0.0, 10.0)],
        [(1, 7.0, 7.0), (2, 23.0, 7.0)],
    );
    same_on_a_wall(
        "a corner of a polyline",
        fillet(4.0),
        &[polyline(&[(0.0, 0.0), (20.0, 0.0), (20.0, 15.0), (45.0, 30.0)])],
        [(1, 12.0, 0.0), (1, 20.0, 9.0)],
    );
    same_on_a_wall(
        "polyline and line",
        fillet(2.0),
        &[polyline(&[(0.0, 0.0), (0.0, 20.0), (20.0, 20.0)]), line(30.0, 0.0, 30.0, 12.0)],
        [(1, 15.0, 20.0), (2, 30.0, 6.0)],
    );
}

#[test]
fn chamfer_cuts_a_polyline_on_a_side_plane() {
    same_on_a_wall(
        "a corner of a polyline",
        chamfer,
        &[polyline(&[(0.0, 0.0), (20.0, 0.0), (20.0, 15.0), (45.0, 30.0)])],
        [(1, 12.0, 0.0), (1, 20.0, 9.0)],
    );
    same_on_a_wall(
        "line and polyline",
        chamfer,
        &[line(30.0, 0.0, 30.0, 12.0), polyline(&[(0.0, 0.0), (0.0, 20.0), (20.0, 20.0)])],
        [(1, 30.0, 6.0), (2, 15.0, 20.0)],
    );
}

#[test]
fn the_preview_of_a_side_plane_fillet_lies_on_that_plane() {
    let (frame, ucs) = wall();
    let mut objects = vec![
        with_handle(circle(0.0, 0.0, 10.0), 1),
        with_handle(line(20.0, -30.0, 20.0, 30.0), 2),
    ];
    frame.entities_out(&mut objects);
    let mut command = FilletCommand::new(3.0, objects);
    command.on_entity_pick(Handle::new(1), ucs.to_wcs(DVec3::new(10.0, 0.0, 0.0)));
    let wires = command
        .hover_entity_mut()
        .unwrap()
        .on_hover_entity(Handle::new(2), ucs.to_wcs(DVec3::new(20.0, 8.0, 0.0)));
    assert!(wires.iter().any(|wire| wire.name.starts_with("fillet_arc")));
    for wire in &wires {
        for point in wire.geom().points.as_slice().iter().filter(|p| p[1].is_finite()) {
            assert!((point[1] - 40.0).abs() < 1e-3, "{}: {point:?}", wire.name);
        }
    }
}

#[test]
fn objects_on_two_planes_are_not_filleted() {
    let (frame, ucs) = wall();
    let mut wall_circle = vec![with_handle(circle(0.0, 0.0, 10.0), 1)];
    frame.entities_out(&mut wall_circle);
    wall_circle.push(with_handle(line(20.0, -30.0, 20.0, 30.0), 2));
    let mut command = FilletCommand::new(3.0, wall_circle);
    command.on_entity_pick(Handle::new(1), ucs.to_wcs(DVec3::new(10.0, 0.0, 0.0)));
    let result = command.on_entity_pick(Handle::new(2), DVec3::new(20.0, 8.0, 0.0));
    assert!(matches!(result, CmdResult::ReportError(_)));
}
