//! Geometry Cleanup (GEOMETRYCLEANUPOPEN): the objects it reads, and the
//! edits that repair an end. The scan itself is
//! `ocs_geom::geom2d::cleanup`; the palette is `ui::window::geometry_cleanup`.

use document::tables::{Layer, Table};
use document::types::Vector3;
use document::{Document, EntityType, Handle};
use glam::DVec3;
use ocs_geom::geom2d::Curve;
use std::sync::Arc;

use crate::command::{CadCommand, CmdResult};
use crate::entities::traits::EntityTypeOps;
use crate::entities::transform::EntityTransform;
use crate::modules::{IconKind, ModuleEvent, ToolDef};

pub const ICON: IconKind =
    IconKind::Svg(include_bytes!("../../../../../assets/icons/geometry_cleanup.svg"));

pub fn tool() -> ToolDef {
    ToolDef {
        id: "GEOMETRYCLEANUPOPEN",
        label: "Geometry Cleanup",
        icon: ICON,
        event: ModuleEvent::Command("GEOMETRYCLEANUPOPEN".to_string()),
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &[
        "GEOMETRYCLEANUPOPEN",
        "GEOMETRYCLEANUPCLOSE",
        "GEOMETRYERRORREVIEWCLOSE"
    ]
});

/// Nearer than this to zero counts as zero: a Z, an elevation, the X and Y
/// of a normal.
const FLAT: f64 = 1e-9;

fn on_xy(v: Vector3) -> bool {
    v.z.abs() <= FLAT
}

fn up(normal: Vector3) -> bool {
    normal.x.abs() <= FLAT && normal.y.abs() <= FLAT && normal.z > 0.0
}

/// The curve that Geometry Cleanup reads for an entity that lies on the world
/// XY plane: a line, an arc, an elliptical arc (not a whole ellipse), a
/// LWPOLYLINE, or a 2D POLYLINE that is not curve- or spline-fit. `None` for
/// anything else.
pub fn cleanup_curve(entity: &EntityType) -> Option<Curve> {
    match entity {
        EntityType::Line(line) if on_xy(line.start) && on_xy(line.end) => {
            Some(Curve::Line(ocs_geom::geom2d::Line {
                start: [line.start.x, line.start.y],
                end: [line.end.x, line.end.y],
            }))
        }
        EntityType::Arc(arc) if up(arc.normal) && on_xy(arc.center) => {
            Some(crate::entities::curve::arc_curve(arc).curve)
        }
        EntityType::LwPolyline(polyline)
            if up(polyline.normal) && polyline.elevation.abs() <= FLAT =>
        {
            crate::entities::curve::lwpolyline_curve(polyline).map(|curve| curve.curve)
        }
        EntityType::Ellipse(ellipse) if up(ellipse.normal) && on_xy(ellipse.center) => {
            match crate::entities::curve::ellipse_curve(ellipse)?.curve {
                Curve::Ellipse(arc) if arc.sweep() < std::f64::consts::TAU - FLAT => {
                    Some(Curve::Ellipse(arc))
                }
                _ => None,
            }
        }
        EntityType::Polyline2D(polyline)
            if up(polyline.normal)
                && polyline.elevation.abs() <= FLAT
                && polyline.flags.bits() & FIT_FLAGS == 0 =>
        {
            crate::entities::curve::polyline2d_curve(polyline).map(|curve| curve.curve)
        }
        _ => None,
    }
}

/// The POLYLINE flags of a curve-fit (2) and a spline-fit (4) polyline: its
/// vertices are not the curve that it draws.
const FIT_FLAGS: u16 = 2 | 4;

/// A polyline's vertices as (position, bulge) pairs.
fn lw_points(polyline: &document::entities::LwPolyline) -> Vec<([f64; 2], f64)> {
    polyline
        .vertices
        .iter()
        .map(|v| ([v.location.x, v.location.y], v.bulge))
        .collect()
}

fn heavy_points(polyline: &document::entities::Polyline2D) -> Vec<([f64; 2], f64)> {
    polyline
        .vertices
        .iter()
        .map(|v| ([v.location.x, v.location.y], v.bulge))
        .collect()
}

/// Move the end vertex of a polyline's points to `to`, along its circle when
/// the end segment is an arc: see [`moved_along`].
fn moved_end(points: &mut [([f64; 2], f64)], at_start: bool, to: [f64; 2]) -> Option<()> {
    let n = points.len();
    if n < 2 {
        return None;
    }
    // The end vertex and the segment it ends.
    let (vertex, segment) = if at_start { (0, 0) } else { (n - 1, n - 2) };
    let (from, bulge) = points[segment];
    let next = points[segment + 1].0;
    if let Some(arc) = ocs_geom::geom2d::BulgeArc::from_bulge(from, next, bulge) {
        // Keep the circle: the moved end goes round it the same way.
        let angle = |p: [f64; 2]| (p[1] - arc.center[1]).atan2(p[0] - arc.center[0]);
        let (a, b) = if at_start {
            (angle(to), arc.end_angle)
        } else {
            (arc.start_angle, angle(to))
        };
        let turn = arc.sweep.signum();
        let sweep = turn * (turn * (b - a)).rem_euclid(std::f64::consts::TAU);
        if sweep.abs() <= FLAT {
            return None;
        }
        points[segment].1 = (sweep / 4.0).tan();
    }
    points[vertex].0 = to;
    Some(())
}

/// Whether Geometry Cleanup may read and change `handle`: a supported curve
/// in model space, on a layer that is not locked or frozen.
pub fn is_candidate(document: &Document, handle: Handle) -> bool {
    document.get_entity(handle).is_some_and(|entity| {
        readable_curve(entity, model_space(document), &document.layers).is_some()
    })
}

fn model_space(document: &Document) -> Option<Handle> {
    document.block_records.get("*Model_Space").map(|r| r.handle)
}

/// The curve of `entity` if Geometry Cleanup may read and change it.
fn readable_curve(
    entity: &EntityType,
    model: Option<Handle>,
    layers: &Table<Layer>,
) -> Option<Curve> {
    let common = entity.common();
    let layer_ok = layers
        .get(&common.layer)
        .is_none_or(|layer| !layer.is_locked() && !layer.is_frozen());
    if model != Some(common.owner_handle) || !layer_ok {
        return None;
    }
    cleanup_curve(entity)
}

/// Objects of a drawing as they were when they were taken, to read their
/// curves off the UI thread. The objects are shared with the drawing, not
/// copied: an edit of the drawing changes a copy of its own.
#[derive(Debug, Clone)]
pub struct SharedObjects {
    entities: Vec<Arc<EntityType>>,
    model: Option<Handle>,
    layers: Table<Layer>,
}

impl SharedObjects {
    /// `handles` of `document`, in their order.
    pub fn of(document: &Document, handles: &[Handle]) -> Self {
        Self {
            entities: handles
                .iter()
                .filter_map(|handle| document.get_entity_arc(*handle))
                .collect(),
            model: model_space(document),
            layers: document.layers.clone(),
        }
    }

    pub fn len(&self) -> usize {
        self.entities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    /// The curves of the objects that Geometry Cleanup may read, with
    /// their handles.
    pub fn curves(&self) -> Vec<(Handle, Curve)> {
        self.entities
            .iter()
            .filter_map(|entity| {
                let curve = readable_curve(entity, self.model, &self.layers)?;
                Some((entity.common().handle, curve))
            })
            .collect()
    }
}

/// The objects in model space of the types that Geometry Cleanup reads.
/// It does not read their curves, so it is quick on a large drawing.
pub fn model_space_objects(document: &Document) -> Vec<Handle> {
    let model = model_space(document);
    document
        .entities()
        .filter(|entity| {
            matches!(
                entity,
                EntityType::Line(_)
                    | EntityType::Arc(_)
                    | EntityType::LwPolyline(_)
                    | EntityType::Ellipse(_)
                    | EntityType::Polyline2D(_)
            ) && model == Some(entity.common().owner_handle)
        })
        .map(|entity| entity.common().handle)
        .collect()
}

/// `entity` with the end at its start (`at_start`) or its end moved to
/// `to` along its own line or circle: the Trim and Extend repairs. `to` is
/// a point on that line or circle.
pub fn moved_along(entity: &EntityType, at_start: bool, to: [f64; 2]) -> Option<EntityType> {
    let mut result = entity.clone();
    match &mut result {
        EntityType::Line(line) => {
            let point = if at_start {
                &mut line.start
            } else {
                &mut line.end
            };
            point.x = to[0];
            point.y = to[1];
        }
        EntityType::Arc(arc) => {
            let angle = (to[1] - arc.center.y).atan2(to[0] - arc.center.x);
            if at_start {
                arc.start_angle = angle;
            } else {
                arc.end_angle = angle;
            }
        }
        EntityType::LwPolyline(polyline) => {
            let mut points = lw_points(polyline);
            moved_end(&mut points, at_start, to)?;
            for (vertex, (position, bulge)) in polyline.vertices.iter_mut().zip(points) {
                vertex.location.x = position[0];
                vertex.location.y = position[1];
                vertex.bulge = bulge;
            }
        }
        EntityType::Polyline2D(polyline) => {
            let mut points = heavy_points(polyline);
            moved_end(&mut points, at_start, to)?;
            for (vertex, (position, bulge)) in polyline.vertices.iter_mut().zip(points) {
                vertex.location.x = position[0];
                vertex.location.y = position[1];
                vertex.bulge = bulge;
            }
        }
        // The end goes round its ellipse to the point nearest `to`.
        EntityType::Ellipse(ellipse) => {
            let Some(Curve::Ellipse(arc)) = cleanup_curve(entity) else {
                return None;
            };
            let parameter = arc
                .ellipse
                .closest_parameter(to)
                .rem_euclid(std::f64::consts::TAU);
            if at_start {
                ellipse.start_parameter = parameter;
            } else {
                ellipse.end_parameter = parameter;
            }
        }
        _ => return None,
    }
    Some(result)
}

/// `entity` with its end grip at the start or the end moved to `to`: the
/// Stretch repair, which does what a drag of that grip does. An elliptical
/// arc does not get it (its end grip only goes round its ellipse).
pub fn stretched(entity: &EntityType, at_start: bool, to: [f64; 2]) -> Option<EntityType> {
    let curve = cleanup_curve(entity)?;
    let end = curve.point_at(if at_start { 0.0 } else { 1.0 });
    let grip = EntityTypeOps::grips(entity)
        .into_iter()
        .filter(|grip| !grip.is_midpoint)
        .min_by(|a, b| {
            let d = |g: &crate::scene::model::object::GripDef| {
                (g.world.x - end[0]).hypot(g.world.y - end[1])
            };
            d(a).total_cmp(&d(b))
        })?;
    let mut result = entity.clone();
    EntityTypeOps::apply_grip(
        &mut result,
        grip.id,
        crate::scene::model::object::GripApply::Absolute(DVec3::new(to[0], to[1], 0.0)),
    );
    Some(result)
}

/// How much farther than the gap itself a repair may reach: a corner of two
/// slanted lines is farther from their ends than the ends are from each other.
const GAP_REACH: f64 = 2.0;

/// The repair of the gap between the loose end of `own` at `from` and the
/// point `to` of `other`, which can be the same polyline: each object that it
/// changes, with what it becomes.
///
/// Two straight ends go on to their corner, and an end goes on along its own
/// line or circle to an object ahead. When neither is near, the end moves to
/// `to`. `None` when `own` has no end there that can move.
pub fn closed_gap(
    own: (Handle, &EntityType),
    from: [f64; 2],
    other: (Handle, &EntityType),
    to: [f64; 2],
) -> Option<Vec<(Handle, EntityType)>> {
    use ocs_geom::geom2d::cleanup::{end_errors, EndErrorKind, Tolerances};
    let weld = ocs_geom::geom2d::Tolerance::new(1.0e-6);
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) <= weld.linear();
    let end = |entity: &EntityType, at_start: bool| {
        Some(cleanup_curve(entity)?.point_at(if at_start { 0.0 } else { 1.0 }))
    };
    let at_start = [true, false]
        .into_iter()
        .find(|&at_start| end(own.1, at_start).is_some_and(|p| near(p, from)))?;
    // A repair that did not put the end where it belongs is none: an
    // elliptical arc cannot leave its ellipse.
    let arrived = |entity: EntityType, at_start: bool, at: [f64; 2]| {
        end(&entity, at_start)
            .is_some_and(|p| near(p, at))
            .then_some(entity)
    };

    let mut curves = vec![cleanup_curve(own.1)?];
    if own.0 != other.0 {
        curves.extend(cleanup_curve(other.1));
    }
    let reach = GAP_REACH * (from[0] - to[0]).hypot(from[1] - to[1]);
    let tolerances = Tolerances {
        overshoot: None,
        ..Tolerances::all(reach)
    };
    let errors = end_errors(&curves, tolerances, weld);
    let is_own =
        |end: ocs_geom::geom2d::cleanup::CurveEnd| end.curve == 0 && end.at_start == at_start;
    let ahead = errors.iter().find_map(|error| match error.kind {
        EndErrorKind::Gap => {
            let corner = error.corner?;
            let far = error.other?;
            let far = match (is_own(error.end), is_own(far)) {
                (true, _) => far,
                (_, true) => error.end,
                _ => return None,
            };
            let mine = arrived(moved_along(own.1, at_start, corner)?, at_start, corner)?;
            if far.curve == 0 {
                let both = arrived(
                    moved_along(&mine, far.at_start, corner)?,
                    far.at_start,
                    corner,
                )?;
                return Some(vec![(own.0, both)]);
            }
            let theirs = arrived(
                moved_along(other.1, far.at_start, corner)?,
                far.at_start,
                corner,
            )?;
            Some(vec![(own.0, mine), (other.0, theirs)])
        }
        EndErrorKind::Undershoot if is_own(error.end) => {
            let mine = arrived(
                moved_along(own.1, at_start, error.target)?,
                at_start,
                error.target,
            )?;
            Some(vec![(own.0, mine)])
        }
        _ => None,
    });
    ahead.or_else(|| {
        let mine = arrived(stretched(own.1, at_start, to)?, at_start, to)?;
        Some(vec![(own.0, mine)])
    })
}

/// `entity` moved by `by`: the Move repair.
pub fn moved(entity: &EntityType, by: [f64; 2]) -> EntityType {
    let mut result = entity.clone();
    EntityTypeOps::apply_transform(
        &mut result,
        &EntityTransform::Translate(DVec3::new(by[0], by[1], 0.0)),
    );
    result
}

/// `entity` turned by `angle` radians counter-clockwise about `centre`:
/// the Rotate repairs.
pub fn rotated(entity: &EntityType, centre: [f64; 2], angle: f64) -> EntityType {
    let mut result = entity.clone();
    EntityTypeOps::apply_transform(
        &mut result,
        &EntityTransform::Rotate {
            center: DVec3::new(centre[0], centre[1], 0.0),
            axis: DVec3::Z,
            angle_rad: angle,
        },
    );
    result
}

/// The start and the end of the straight part of `entity` that an angle
/// error is on: a LINE (`segment` is `None`), or segment `segment` of a
/// polyline, from its vertex `segment` to the next one.
pub fn straight_part(entity: &EntityType, segment: Option<usize>) -> Option<[[f64; 2]; 2]> {
    let (points, closed) = match (entity, segment) {
        (EntityType::Line(line), None) => {
            return Some([[line.start.x, line.start.y], [line.end.x, line.end.y]]);
        }
        (EntityType::LwPolyline(polyline), Some(_)) => (lw_points(polyline), polyline.is_closed),
        (EntityType::Polyline2D(polyline), Some(_)) => {
            (heavy_points(polyline), polyline.flags.is_closed())
        }
        _ => return None,
    };
    let [from, to] = segment_vertices(points.len(), closed, segment?)?;
    Some([points[from].0, points[to].0])
}

/// The two vertices of segment `segment` of a polyline of `count` vertices;
/// the last segment of a closed one ends at the first vertex.
fn segment_vertices(count: usize, closed: bool, segment: usize) -> Option<[usize; 2]> {
    let segments = if closed {
        count
    } else {
        count.saturating_sub(1)
    };
    (count >= 2 && segment < segments).then(|| [segment, (segment + 1) % count])
}

/// `entity` with its straight part (see [`straight_part`]) turned by `angle`
/// radians counter-clockwise about `centre`: the Rotate repairs. A LINE
/// turns whole. A polyline segment moves its two vertices, so the segments
/// next to it keep their other vertices: a vertex on `centre` stays.
pub fn rotated_part(
    entity: &EntityType,
    segment: Option<usize>,
    centre: [f64; 2],
    angle: f64,
) -> Option<EntityType> {
    let Some(segment) = segment else {
        return matches!(entity, EntityType::Line(_)).then(|| rotated(entity, centre, angle));
    };
    let (sin, cos) = angle.sin_cos();
    let turned = |x: &mut f64, y: &mut f64| {
        let (dx, dy) = (*x - centre[0], *y - centre[1]);
        *x = centre[0] + dx * cos - dy * sin;
        *y = centre[1] + dx * sin + dy * cos;
    };
    let mut result = entity.clone();
    match &mut result {
        EntityType::LwPolyline(polyline) => {
            let vertices = segment_vertices(polyline.vertices.len(), polyline.is_closed, segment)?;
            for index in vertices {
                let location = &mut polyline.vertices[index].location;
                turned(&mut location.x, &mut location.y);
            }
        }
        EntityType::Polyline2D(polyline) => {
            let closed = polyline.flags.is_closed();
            let vertices = segment_vertices(polyline.vertices.len(), closed, segment)?;
            for index in vertices {
                let location = &mut polyline.vertices[index].location;
                turned(&mut location.x, &mut location.y);
            }
        }
        _ => return None,
    }
    Some(result)
}

/// "Select objects" in the palette: a selection, then the scan.
pub struct SelectObjects;

impl CadCommand for SelectObjects {
    fn name(&self) -> &'static str {
        "GEOMETRYCLEANUPOPEN"
    }
    fn prompt(&self) -> String {
        "Select objects:".into()
    }
    fn on_point(&mut self, _: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for SelectObjects {
    fn is_selection_gathering(&self) -> bool {
        true
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        if handles.is_empty() {
            return CmdResult::Cancel;
        }
        let list: Vec<String> = handles.iter().map(|h| format!("{:X}", h.value())).collect();
        CmdResult::Dispatch(format!("_GEOMETRYCLEANUPSCAN {}", list.join(",")))
    }
}

#[cfg(test)]
mod closed_gap_tests {
    use super::closed_gap;
    use document::entities::{Arc, Circle, EntityType, Line, LwPolyline, LwVertex};
    use document::types::{Handle, Vector2, Vector3};

    fn line(a: [f64; 2], b: [f64; 2]) -> EntityType {
        let point = |p: [f64; 2]| Vector3::new(p[0], p[1], 0.0);
        EntityType::Line(Line::from_points(point(a), point(b)))
    }

    /// The ends of what each object becomes; the first is object 1.
    fn repaired(
        own: &EntityType,
        from: [f64; 2],
        other: &EntityType,
        to: [f64; 2],
    ) -> Option<Vec<(u64, [[f64; 2]; 2])>> {
        let round = |p: [f64; 2]| p.map(|v| (v * 1e6).round() / 1e6 + 0.0);
        let edits = closed_gap((Handle::new(1), own), from, (Handle::new(2), other), to)?;
        Some(
            edits
                .iter()
                .map(|(handle, entity)| {
                    let curve = super::cleanup_curve(entity).unwrap();
                    (
                        handle.value(),
                        [round(curve.point_at(0.0)), round(curve.point_at(1.0))],
                    )
                })
                .collect(),
        )
    }

    #[test]
    fn two_straight_ends_go_on_to_their_corner() {
        let (floor, wall) = (line([0., 0.], [9., 0.]), line([10., 8.], [10., 1.]));
        let both = vec![(1, [[0., 0.], [10., 0.]]), (2, [[10., 8.], [10., 0.]])];
        assert_eq!(repaired(&floor, [9., 0.], &wall, [10., 1.]), Some(both));
        // The other way round, with the loose end at a start.
        let wall = line([10., 1.], [10., 8.]);
        let both = vec![(1, [[10., 0.], [10., 8.]]), (2, [[0., 0.], [10., 0.]])];
        assert_eq!(repaired(&wall, [10., 1.], &floor, [9., 0.]), Some(both));
    }

    #[test]
    fn an_end_goes_on_to_the_object_ahead_of_it() {
        let wall = line([10., -5.], [10., 5.]);
        let slanted = line([0., 0.], [8., 1.]);
        // The nearest point of the wall is straight across, at y = 1.
        assert_eq!(
            repaired(&slanted, [8., 1.], &wall, [10., 1.]),
            Some(vec![(1, [[0., 0.], [10., 1.25]])])
        );
        let circle = EntityType::Circle(Circle::from_center_radius(Vector3::new(10., 0., 0.), 1.));
        assert_eq!(
            repaired(&line([0., 0.], [8.5, 0.]), [8.5, 0.], &circle, [9., 0.]),
            Some(vec![(1, [[0., 0.], [9., 0.]])]),
            "a circle has no ends, and is not changed"
        );
    }

    #[test]
    fn an_end_with_nothing_ahead_moves_to_the_target() {
        // Two parallel lines, the end of one beside the end of the other.
        let (low, high) = (line([0., 0.], [5., 0.]), line([5., 0.1], [9., 0.1]));
        assert_eq!(
            repaired(&low, [5., 0.], &high, [5., 0.1]),
            Some(vec![(1, [[0., 0.], [5., 0.1]])])
        );
        let mut arc = Arc::from_center_radius_angles(
            Vector3::new(0., 0., 0.),
            5.,
            0.,
            std::f64::consts::FRAC_PI_2,
        );
        arc.normal = Vector3::new(0., 0., 1.);
        let edits = repaired(
            &EntityType::Arc(arc),
            [0., 5.],
            &line([-0.2, 5.1], [-3., 9.]),
            [-0.2, 5.1],
        )
        .unwrap();
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].1[1], [-0.2, 5.1]);
        assert_eq!(edits[0].1[0], [5., 0.], "the other end stays");
    }

    /// An elliptical arc goes on along its ellipse, but cannot leave it.
    #[test]
    fn an_elliptical_arc_closes_only_what_its_ellipse_reaches() {
        let mut arc = document::entities::Ellipse::new();
        arc.major_axis = Vector3::new(10., 0., 0.);
        arc.minor_axis_ratio = 0.5;
        arc.start_parameter = 0.;
        arc.end_parameter = 1.5;
        let arc = EntityType::Ellipse(Box::new(arc));
        let from = [10. * 1.5f64.cos(), 5. * 1.5f64.sin()];
        let across = line([0., 0.], [0., 8.]);
        assert_eq!(
            repaired(&arc, from, &across, [0., from[1]]),
            Some(vec![(1, [[10., 0.], [0., 5.]])])
        );
        let beside = line([from[0], 6.], [from[0], 9.]);
        assert_eq!(repaired(&arc, from, &beside, [from[0], 6.]), None);
    }

    /// One polyline that almost closes is both objects.
    #[test]
    fn a_polyline_that_almost_closes_gets_its_corner() {
        let mut outline = LwPolyline::new();
        for [x, y] in [[1., 0.], [10., 0.], [10., 8.], [0., 8.], [0., 1.]] {
            outline.vertices.push(LwVertex::new(Vector2::new(x, y)));
        }
        let outline = EntityType::LwPolyline(outline);
        let one = Handle::new(1);
        let edits = closed_gap((one, &outline), [0., 1.], (one, &outline), [1., 0.]).unwrap();
        let [(handle, EntityType::LwPolyline(closed))] = &edits[..] else {
            panic!("one polyline: {edits:?}");
        };
        assert_eq!(*handle, one);
        let ends = [0, 4].map(|k| closed.vertices[k].location);
        assert_eq!(ends.map(|p| [p.x, p.y]), [[0., 0.]; 2]);
        assert_eq!(closed.vertices.len(), 5);
    }

    #[test]
    fn what_has_no_end_there_is_not_repaired() {
        let (a, b) = (line([0., 0.], [5., 0.]), line([6., 0.], [9., 0.]));
        assert_eq!(repaired(&a, [4., 0.], &b, [6., 0.]), None);
        let mut raised = Line::from_points(Vector3::new(0., 0., 1.), Vector3::new(5., 0., 1.));
        raised.common.layer = "0".into();
        assert_eq!(
            repaired(&EntityType::Line(raised), [5., 0.], &b, [6., 0.]),
            None
        );
        let circle = EntityType::Circle(Circle::from_center_radius(Vector3::new(0., 0., 0.), 5.));
        assert_eq!(repaired(&circle, [5., 0.], &b, [6., 0.]), None);
    }
}
