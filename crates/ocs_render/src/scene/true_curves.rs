//! The exact curves behind the short segments that are drawn, for commands
//! that measure what is on screen (MEASUREGEOM Quick).
//!
//! What is drawn decides what can be measured: an object that is hidden,
//! clipped away or drawn at another size has no segment that lies on its
//! curve, so it is never found here.

use std::sync::Arc;

use document::types::{Transform, Vector3};
use document::{Document, EntityType, Handle};
use ocs_geom::geom2d::{
    closest_point, distance_to, intersect, segment_crossing, signed_area, Curve, Line,
    SegmentCrossing, Tolerance, Transform as CurveTransform, XLine,
};
use ocs_geom::space::{PlanarCurve, Plane};
use rustc_hash::FxHashMap;

use super::boundary::{sources_near_rings, BoundarySource, WELD_TOLERANCE};
use crate::entities::block_ref::{array_offsets, block_record_by_name, insert_instance_transform};
use crate::entities::curve::entity_curve;
use crate::entities::insert::BlockScalePolicy;
use crate::entities::transform::WorkingPlane;

/// A block or a reference with more curves than this is not read: its drawn
/// segments are measured. Stops nested arrays from filling the memory.
const MAX_BLOCK_CURVES: usize = 100_000;

/// Blocks nested deeper than this are not read.
const MAX_DEPTH: usize = 32;

/// How far the end of a drawn segment can be from the curve it draws.
const ON_CURVE: f64 = WELD_TOLERANCE * 4.0;

struct Placed {
    curves: Arc<Vec<PlanarCurve>>,
    places: Vec<Transform>,
}

/// The true curves of block references. Each block is read once, however
/// many references it has, and a reference is only placed when asked for.
#[derive(Default)]
pub struct BlockCurves {
    blocks: FxHashMap<String, Arc<Vec<PlanarCurve>>>,
    placed: FxHashMap<Handle, Placed>,
}

fn place(document: &Document, insert: &document::entities::Insert) -> Vec<Transform> {
    array_offsets(insert)
        .into_iter()
        .map(|offset| {
            insert_instance_transform(document, insert, offset, 1.0, BlockScalePolicy::FromInsert)
        })
        .collect()
}

/// `curve` moved by `by`. Uneven axes keep it exact under an uneven scale.
fn moved(curve: &PlanarCurve, by: &Transform) -> PlanarCurve {
    let vector = |[x, y, z]: [f64; 3]| Vector3::new(x, y, z);
    let array = |v: Vector3| [v.x, v.y, v.z];
    let plane = &curve.plane;
    PlanarCurve::new(
        Plane {
            origin: array(by.apply(vector(plane.origin))),
            x_axis: array(by.apply_rotation(vector(plane.x_axis))),
            y_axis: array(by.apply_rotation(vector(plane.y_axis))),
        },
        curve.curve.clone(),
    )
}

/// `curve` as seen square to `plane`. `None` for one seen from the side.
fn seen_on(curve: &PlanarCurve, plane: WorkingPlane) -> Option<Curve> {
    let axis = |v: [f64; 3]| {
        let v = plane.vector_to_local(glam::DVec3::from_array(v));
        [v.x, v.y].into()
    };
    let origin = plane.to_local(glam::DVec3::from_array(curve.plane.origin));
    let view = CurveTransform {
        x_axis: axis(curve.plane.x_axis),
        y_axis: axis(curve.plane.y_axis),
        origin: [origin.x, origin.y].into(),
    };
    if view.determinant().abs() < 1e-12 {
        return None;
    }
    curve.curve.transformed(&view)
}

impl BlockCurves {
    /// Reads the block of `entity`, when it is a block reference.
    pub fn read(&mut self, document: &Document, entity: &EntityType) {
        let EntityType::Insert(insert) = entity else {
            return;
        };
        if self.placed.contains_key(&insert.common.handle) {
            return;
        }
        let curves = self.block(document, &insert.block_name, 0);
        let mut places = place(document, insert);
        if curves.len() * places.len() > MAX_BLOCK_CURVES {
            places.clear();
        }
        self.placed
            .insert(insert.common.handle, Placed { curves, places });
    }

    fn block(&mut self, document: &Document, name: &str, depth: usize) -> Arc<Vec<PlanarCurve>> {
        if let Some(curves) = self.blocks.get(name) {
            return Arc::clone(curves);
        }
        // Found empty by a block that contains itself.
        self.blocks.insert(name.to_string(), Arc::default());
        let mut curves = Vec::new();
        let members = block_record_by_name(document, name)
            .filter(|_| depth < MAX_DEPTH)
            .map_or(&[][..], |record| &record.entity_handles[..]);
        for entity in members
            .iter()
            .filter_map(|handle| document.get_entity(*handle))
        {
            if let EntityType::Insert(insert) = entity {
                let nested = self.block(document, &insert.block_name, depth + 1);
                let places = place(document, insert);
                if curves.len() + nested.len() * places.len() > MAX_BLOCK_CURVES {
                    curves.clear();
                    break;
                }
                for by in &places {
                    curves.extend(nested.iter().map(|curve| moved(curve, by)));
                }
            } else if let Some(PlanarCurve { plane, curve }) = entity_curve(entity) {
                // An arc of a polyline stays exact under an uneven scale only
                // as a curve of its own.
                let segments = curve.segments();
                let pieces = if segments.is_empty() {
                    vec![curve]
                } else {
                    segments
                };
                curves.extend(
                    pieces
                        .into_iter()
                        .map(|piece| PlanarCurve::new(plane, piece)),
                );
            }
        }
        let curves = Arc::new(curves);
        self.blocks.insert(name.to_string(), Arc::clone(&curves));
        curves
    }

    /// The curves of the block reference `handle` as seen square to `plane`.
    /// Empty for one that was not read.
    pub fn on_plane(&self, handle: Handle, plane: WorkingPlane) -> Vec<Curve> {
        let Some(placed) = self.placed.get(&handle) else {
            return Vec::new();
        };
        placed
            .places
            .iter()
            .flat_map(|by| {
                let seen = move |curve| seen_on(&moved(curve, by), plane);
                placed.curves.iter().filter_map(seen)
            })
            .collect()
    }
}

/// Whether the middle of a segment, `gap` from `curve`, is as near to it as
/// the drawing of that curve comes. Curves are drawn in steps of 20 degrees or
/// less, which keeps the gap below 0.044 of the segment; a straight edge of
/// another object between two points of the curve is mostly further off.
fn drawn_this_near(curve: &Curve, length: f64, gap: f64) -> bool {
    let stretch = match curve {
        Curve::Circle(_) | Curve::Arc(_) => 1.0,
        Curve::Ellipse(arc) => arc.ellipse.major_radius / arc.ellipse.minor_radius,
        _ => return true,
    };
    gap <= length * 0.05 * stretch + ON_CURVE
}

/// The curve of `curves` that `segment` draws a part of. Both its ends are on
/// that curve; a straight edge between two points of an arc is told from the
/// arc by its middle.
pub fn curve_drawn_by(curves: &[Curve], segment: Line) -> Option<&Curve> {
    let middle = [
        (segment.start[0] + segment.end[0]) * 0.5,
        (segment.start[1] + segment.end[1]) * 0.5,
    ];
    let length = segment.length();
    curves
        .iter()
        .filter(|curve| {
            // Much cheaper than the distance, and enough for most splines.
            let near = match curve {
                Curve::Nurbs(spline) => (0..2).all(|axis| {
                    let along = || spline.control_points().iter().map(|point| point[axis]);
                    let low = along().fold(f64::INFINITY, f64::min) - ON_CURVE;
                    let high = along().fold(f64::NEG_INFINITY, f64::max) + ON_CURVE;
                    (low..=high).contains(&segment.start[axis])
                }),
                _ => true,
            };
            near && distance_to(curve, segment.start) <= ON_CURVE
                && distance_to(curve, segment.end) <= ON_CURVE
        })
        .map(|curve| (distance_to(curve, middle), curve))
        .filter(|(gap, curve)| drawn_this_near(curve, length, *gap))
        .min_by(|(a, _), (b, _)| a.total_cmp(b))
        .map(|(_, curve)| curve)
}

/// What a ring encloses.
pub struct RingMeasure {
    pub area: f64,
    pub perimeter: f64,
    /// The centre of gravity of the area.
    pub centre: [f64; 2],
}

/// The area inside `ring`, a boundary found among the segments of `sources`,
/// its perimeter and its centre, all along the true curves.
pub fn ring_measure(
    ring: &[[f64; 2]],
    sources: &FxHashMap<Handle, BoundarySource>,
    blocks: &BlockCurves,
    plane: WorkingPlane,
) -> RingMeasure {
    let near = sources_near_rings(&[ring.to_vec()], sources, WELD_TOLERANCE);
    let mut block_curves: FxHashMap<Handle, Vec<Curve>> = FxHashMap::default();
    let count = ring.len();
    let edges = (0..count).map(|index| Line {
        start: ring[index],
        end: ring[(index + 1) % count],
    });
    let edges: Vec<Option<TrueEdge>> = edges
        .map(|edge| {
            let (handle, segment) = drawn_segment_along(edge, &near)?;
            let own = &near[&handle].curves;
            let curves = if own.is_empty() {
                block_curves
                    .entry(handle)
                    .or_insert_with(|| blocks.on_plane(handle, plane))
            } else {
                own
            };
            let curve = curve_drawn_by(curves, segment).filter(|curve| !curve.is_straight())?;
            Some(TrueEdge {
                curve: curve.clone(),
                drawn: segment.length(),
            })
        })
        .collect();
    let points: Vec<[f64; 2]> = (0..count)
        .map(|index| true_corner(ring, &edges, index))
        .collect();
    // About its first point, so that a place far from the origin costs no
    // precision.
    let from_first: Vec<[f64; 2]> = points
        .iter()
        .map(|point| [point[0] - points[0][0], point[1] - points[0][1]])
        .collect();
    let mut total = (signed_area(&from_first), 0.0);
    // The first moments of the polygon, about its first point.
    let mut moment = [0.0; 2];
    for (index, a) in from_first.iter().enumerate() {
        let b = from_first[(index + 1) % count];
        let twice = a[0] * b[1] - b[0] * a[1];
        for axis in 0..2 {
            moment[axis] += (a[axis] + b[axis]) * twice / 6.0;
        }
    }
    for (index, edge) in edges.iter().enumerate() {
        let (start, end) = (points[index], points[(index + 1) % count]);
        let (length, area) = match edge {
            None => ((end[0] - start[0]).hypot(end[1] - start[1]), 0.0),
            Some(edge) => edge.curve.piece_measure(start, end),
        };
        total = (total.0 + area, total.1 + length);
        // The piece between the chord and the curve: one drawn segment is so
        // short that the curve is a parabola there, two fifths of whose
        // height up lies its centre.
        let chord = [end[0] - start[0], end[1] - start[1]];
        let square = chord[0] * chord[0] + chord[1] * chord[1];
        if area != 0.0 && square > 0.0 {
            let out = [chord[1], -chord[0]];
            for axis in 0..2 {
                let middle = (start[axis] + end[axis]) * 0.5 - points[0][axis];
                moment[axis] += area * (middle + 0.6 * area / square * out[axis]);
            }
        }
    }
    let centre = [0, 1].map(|axis| points[0][axis] + if total.0 != 0.0 { moment[axis] / total.0 } else { 0.0 });
    RingMeasure { area: total.0.abs(), perimeter: total.1, centre }
}

/// The curve that an edge of a ring follows. An edge with none is straight.
struct TrueEdge {
    curve: Curve,
    /// The length of the segment that draws the curve there.
    drawn: f64,
}

/// Where the true edges on both sides of a corner of `ring` meet. The corner
/// itself lies on the drawn segments, a little inside a curve.
fn true_corner(ring: &[[f64; 2]], edges: &[Option<TrueEdge>], index: usize) -> [f64; 2] {
    let count = ring.len();
    let before = (index + count - 1) % count;
    let point = ring[index];
    let (a, b) = match (&edges[before], &edges[index]) {
        (None, None) => return point,
        (Some(a), Some(b)) if a.curve == b.curve => return closest_point(&a.curve, point).point,
        (a, b) => (a, b),
    };
    // A straight edge of the ring stops at the drawn segment, short of the
    // curve or past it.
    let extended = |edge: &Option<TrueEdge>, from: usize| match edge {
        Some(edge) => edge.curve.clone(),
        None => {
            let (base, end) = (ring[from], ring[(from + 1) % count]);
            let direction = [end[0] - base[0], end[1] - base[1]];
            Curve::XLine(XLine { base, direction })
        }
    };
    let off = |to: [f64; 2]| (to[0] - point[0]).hypot(to[1] - point[1]);
    let reach = [a, b]
        .into_iter()
        .flatten()
        .fold(0.0, |reach: f64, edge| reach.max(edge.drawn));
    let (first, second) = (extended(a, before), extended(b, index));
    // The curves can cross again further away.
    intersect(&first, &second, Tolerance::new(WELD_TOLERANCE))
        .into_iter()
        .map(|crossing| crossing.point)
        .filter(|crossing| off(*crossing) <= reach)
        .min_by(|a, b| off(*a).total_cmp(&off(*b)))
        .unwrap_or(point)
}

/// The drawn segment that `edge` runs along the furthest.
fn drawn_segment_along(
    edge: Line,
    sources: &FxHashMap<Handle, BoundarySource>,
) -> Option<(Handle, Line)> {
    let apart = |a: &Line, b: &Line| {
        (0..2).any(|axis| {
            a.start[axis].max(a.end[axis]) + WELD_TOLERANCE < b.start[axis].min(b.end[axis])
        })
    };
    let mut best = None;
    let mut furthest = 0.0;
    for (&handle, source) in sources {
        for &segment in &source.segments {
            if apart(&edge, &segment) || apart(&segment, &edge) {
                continue;
            }
            if let SegmentCrossing::Overlap { a, .. } =
                segment_crossing(edge, segment, Tolerance::new(WELD_TOLERANCE))
            {
                let along = (a[1] - a[0]).abs();
                if along > furthest {
                    best = Some((handle, segment));
                    furthest = along;
                }
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::{Circle, Insert};

    fn reference(block: &str, x: f64) -> EntityType {
        EntityType::Insert(Box::new(Insert::new(block, Vector3::new(x, 0.0, 0.0))))
    }

    fn circle() -> EntityType {
        EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 1.0))
    }

    fn curves_of(scene: &mut crate::scene::Scene, entity: EntityType) -> usize {
        let handle = scene.add_entity(entity);
        let document = &scene.session.document;
        let mut blocks = BlockCurves::default();
        blocks.read(document, document.get_entity(handle).unwrap());
        blocks.on_plane(handle, WorkingPlane::default()).len()
    }

    #[test]
    fn a_block_that_contains_itself_is_read_once() {
        let mut scene = crate::scene::Scene::new();
        scene.define_block_raw("INNER", Vector3::ZERO, vec![circle()]);
        let members = vec![circle(), reference("LOOP", 1.0), reference("INNER", 5.0)];
        scene.define_block_raw("LOOP", Vector3::ZERO, members);
        assert_eq!(curves_of(&mut scene, reference("LOOP", 0.0)), 2);
    }

    #[test]
    fn an_array_with_too_many_curves_is_left_to_its_drawn_segments() {
        let mut scene = crate::scene::Scene::new();
        scene.define_block_raw("MANY", Vector3::ZERO, vec![circle(); 11]);
        for (columns, expected) in [(100, 1_100), (10_000, 0)] {
            let EntityType::Insert(mut insert) = reference("MANY", 0.0) else {
                unreachable!()
            };
            insert.column_count = columns;
            insert.column_spacing = 5.0;
            let found = curves_of(&mut scene, EntityType::Insert(insert));
            assert_eq!(found, expected, "{columns} columns");
        }
    }
}
