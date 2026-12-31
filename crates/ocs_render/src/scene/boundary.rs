use super::open_space::{OpenSpace, Reach};
use super::raised::plane_under;
use super::*;

use ocs_geom::geom2d::{
    bounded_faces, closest_point, contains, distance_to, gap_bridges, intersect,
    ring_nesting_depths, rounding_bridges, segment_crossing, signed_area, triangulate, Curve, Line, SegmentCrossing,
    Tolerance, Transform as CurveTransform,
};

use crate::entities::transform::WorkingPlane;
use crate::par::prelude::*;
pub use ocs_session::copy_fixups::remap_hatch_associations;

#[derive(Clone)]
pub struct BoundarySource {
    pub segments: Vec<Line>,
    pub curves: Vec<Curve>,
}

/// Boundary welding tolerance for tessellated wires.
pub(super) const WELD_TOLERANCE: f64 = 1.0e-6;

/// How far apart the objects of a closed outline may end up by rounding. A
/// file with six decimals, or an arc of a large radius, leaves corners a few
/// 1e-6 open (#6363). As far as JOIN closes them, far below a gap drawn on
/// purpose.
const ROUNDING_GAP: f64 = 1.0e-4;

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    /// How many boundary sources this thread has read to find the ones near
    /// a ring.
    pub static SOURCES_EXAMINED: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

fn wire_segments_on_plane(wire: &WireModel, plane: WorkingPlane, tolerance: f64) -> Vec<Line> {
    let mut segments = Vec::new();
    let mut previous: Option<glam::DVec3> = None;
    for (index, high) in wire.points.iter().copied().enumerate() {
        if !high.iter().all(|value| value.is_finite()) {
            previous = None;
            continue;
        }
        let low = wire.points_low.get(index).unwrap_or([0.0; 3]);
        let world = glam::DVec3::new(
            high[0] as f64 + low[0] as f64,
            high[1] as f64 + low[1] as f64,
            high[2] as f64 + low[2] as f64,
        );
        let current = plane.to_local(world);
        if current.z.abs() > tolerance {
            previous = None;
            continue;
        }
        if let Some(start) = previous {
            let length = (current.x - start.x).hypot(current.y - start.y);
            if length > tolerance {
                segments.push(Line {
                    start: [start.x, start.y],
                    end: [current.x, current.y],
                });
            }
        }
        previous = Some(current);
    }
    segments
}

fn entity_curves_on_plane(entity: &EntityType, plane: WorkingPlane, tolerance: f64) -> Vec<Curve> {
    // Straight entities have no unique support plane. Check their actual
    // points and direction against the hatch OCS instead of an arbitrary one.
    let straight = match entity {
        EntityType::Line(line) => Some((line.start, line.end, None)),
        EntityType::Ray(ray) => Some((ray.base_point, ray.base_point, Some((ray.direction, true)))),
        EntityType::XLine(line) => Some((
            line.base_point,
            line.base_point,
            Some((line.direction, false)),
        )),
        _ => None,
    };
    if let Some((start, end, direction)) = straight {
        let local = |point: document::types::Vector3| {
            plane.to_local(glam::DVec3::new(point.x, point.y, point.z))
        };
        let start = local(start);
        let end = local(end);
        if start.z.abs() > tolerance || end.z.abs() > tolerance {
            return Vec::new();
        }
        let start = [start.x, start.y];
        let curve = if let Some((direction, ray)) = direction {
            let direction =
                plane.vector_to_local(glam::DVec3::new(direction.x, direction.y, direction.z));
            if direction.z.abs() > 1.0e-9 || direction.x.hypot(direction.y) < 1.0e-12 {
                return Vec::new();
            }
            let direction = [direction.x, direction.y];
            if ray {
                Curve::Ray(ocs_geom::geom2d::Ray {
                    origin: start,
                    direction,
                })
            } else {
                Curve::XLine(ocs_geom::geom2d::XLine {
                    base: start,
                    direction,
                })
            }
        } else {
            Curve::Line(Line {
                start,
                end: [end.x, end.y],
            })
        };
        return vec![curve];
    }
    let Some(planar) = crate::entities::curve::entity_curve(entity) else {
        return Vec::new();
    };
    let source = planar.plane;
    let origin = plane.to_local(glam::DVec3::from_array(source.origin));
    let x_axis = plane.vector_to_local(glam::DVec3::from_array(source.x_axis));
    let y_axis = plane.vector_to_local(glam::DVec3::from_array(source.y_axis));
    if origin.z.abs() > tolerance || x_axis.z.abs() > 1.0e-9 || y_axis.z.abs() > 1.0e-9 {
        return Vec::new();
    }
    let Some(curve) = planar.curve.transformed(&CurveTransform {
        x_axis: [x_axis.x, x_axis.y].into(),
        y_axis: [y_axis.x, y_axis.y].into(),
        origin: [origin.x, origin.y].into(),
    }) else {
        return Vec::new();
    };
    let segments = curve.segments();
    if segments.is_empty() {
        vec![curve]
    } else {
        segments
    }
}

fn has_unsupported_polyline_topology(entity: &EntityType) -> bool {
    match entity {
        EntityType::Polyline(polyline) => {
            let unsupported_flags = document::entities::PolylineFlags::POLYGON_MESH
                | document::entities::PolylineFlags::POLYFACE_MESH
                | document::entities::PolylineFlags::CURVE_FIT
                | document::entities::PolylineFlags::SPLINE_FIT;
            polyline.flags.bits() & unsupported_flags.bits() != 0
        }
        EntityType::Polyline3D(polyline) => {
            polyline.flags.is_3d_mesh
                || polyline.flags.is_polyface_mesh
                || polyline.flags.spline_fit
                || polyline.smooth_type != document::entities::polyline3d::SmoothSurfaceType::None
        }
        _ => false,
    }
}

pub fn entity_boundary_source_on_plane(
    entity: &EntityType,
    plane: WorkingPlane,
    tolerance: f64,
    clip_bounds: Option<([f64; 2], [f64; 2])>,
) -> Option<BoundarySource> {
    // Mesh vertex order describes rows/faces; fit flags describe smooth curves,
    // not the chordal path the explode fallback would produce.
    if has_unsupported_polyline_topology(entity) {
        return None;
    }

    let curves = entity_curves_on_plane(entity, plane, tolerance);

    let curves = if curves.is_empty()
        && matches!(entity, EntityType::Polyline(_) | EntityType::Polyline3D(_))
    {
        // Heavy and 3D polylines are not single planar curves in entity_curve.
        // Their constituent edges still cut a hatch when they lie in its OCS.
        crate::scene::explode::explode_polyline_segments(entity)
            .iter()
            .flat_map(|piece| entity_curves_on_plane(piece, plane, tolerance))
            .collect()
    } else {
        curves
    };
    if curves.is_empty() {
        return None;
    }

    let segments = live_segments_for_curves(&curves, clip_bounds, tolerance);

    (!segments.is_empty()).then_some(BoundarySource { segments, curves })
}

/// What a block reference or a dimension draws bounds a hatch the way its
/// own pieces would, read from the document: the resident wires can still
/// show it where it was while an edit is being processed, and a hatch
/// rebuilt from them stayed behind on MOVE (#4907). Other entities give
/// their own curves.
fn live_boundary_source(
    entity: &EntityType,
    document: &Document,
    plane: WorkingPlane,
    tolerance: f64,
    clip_bounds: Option<([f64; 2], [f64; 2])>,
) -> Option<BoundarySource> {
    if !matches!(entity, EntityType::Insert(_) | EntityType::Dimension(_)) {
        return entity_boundary_source_on_plane(entity, plane, tolerance, clip_bounds);
    }
    let mut pending = crate::scene::explode::explode_entity(entity, document);
    let mut source = BoundarySource {
        segments: Vec::new(),
        curves: Vec::new(),
    };
    // ponytail: a fixed piece budget stands in for cycle detection between
    // blocks; past it the resident wires are used as before.
    let mut budget = 100_000usize;
    while let Some(piece) = pending.pop() {
        budget = budget.checked_sub(1)?;
        if matches!(piece, EntityType::Insert(_) | EntityType::Dimension(_)) {
            pending.extend(crate::scene::explode::explode_entity(&piece, document));
        } else if let Some(part) =
            entity_boundary_source_on_plane(&piece, plane, tolerance, clip_bounds)
        {
            source.segments.extend(part.segments);
            source.curves.extend(part.curves);
        }
    }
    (!source.segments.is_empty()).then_some(source)
}

/// Finite extents of boundary segments, expanded by `tolerance` so clipped
/// endpoints weld with the segments that produced the box. `None` when
/// there is nothing finite to clip against.
pub(super) fn segments_bounds<'a>(
    segments: impl IntoIterator<Item = &'a Line>,
    tolerance: f64,
) -> Option<([f64; 2], [f64; 2])> {
    let mut bounds: Option<([f64; 2], [f64; 2])> = None;
    for segment in segments {
        for point in [segment.start, segment.end] {
            bounds = Some(match bounds {
                None => ([point[0], point[1]], [point[0], point[1]]),
                Some((min, max)) => (
                    [min[0].min(point[0]), min[1].min(point[1])],
                    [max[0].max(point[0]), max[1].max(point[1])],
                ),
            });
        }
    }
    bounds.map(|(min, max)| {
        (
            [min[0] - tolerance, min[1] - tolerance],
            [max[0] + tolerance, max[1] + tolerance],
        )
    })
}

fn needs_scene_boundary_sources(entity: &EntityType, plane: WorkingPlane, tolerance: f64) -> bool {
    let curves = entity_curves_on_plane(entity, plane, tolerance);
    curves.is_empty()
        || curves
            .iter()
            .any(|curve| matches!(curve, Curve::Ray(_) | Curve::XLine(_)))
}

/// Tessellate live curves to finite segments. Bounded curves tessellate as
/// always; rays and infinite lines are clipped to `clip_bounds` instead —
/// tessellating them raw yields a unit stub that can never close a face.
/// With no bounds there is nothing to clip against, so unbounded curves
/// contribute nothing.
pub fn live_segments_for_curves(
    curves: &[Curve],
    clip_bounds: Option<([f64; 2], [f64; 2])>,
    tolerance: f64,
) -> Vec<Line> {
    curves
        .iter()
        .flat_map(|curve| match curve {
            Curve::Ray(ray) => clip_bounds
                .and_then(|(min, max)| {
                    clip_unbounded_to_bounds(ray.origin, ray.direction, true, min, max, tolerance)
                })
                .into_iter()
                .collect::<Vec<_>>(),
            Curve::XLine(line) => clip_bounds
                .and_then(|(min, max)| {
                    clip_unbounded_to_bounds(line.base, line.direction, false, min, max, tolerance)
                })
                .into_iter()
                .collect::<Vec<_>>(),
            _ => curve
                .tessellate_angle(ocs_geom::tessellation::DEFAULT_ANGLE)
                .windows(2)
                .filter_map(|pair| {
                    let start = pair[0];
                    let end = pair[1];

                    (start.iter().chain(&end).all(|value| value.is_finite()) && start != end)
                        .then_some(Line { start, end })
                })
                .collect::<Vec<_>>(),
        })
        .collect()
}

fn hatch_path_seed(path: &document::entities::BoundaryPath) -> Option<[f64; 2]> {
    // A clockwise arc edge tessellates counter-clockwise, so the edges are
    // chained tip to tail instead of appended: appended, the reversed arc
    // folds the ring and the seed lands in the neighbouring region.
    let mut edges = Vec::with_capacity(path.edges.len());
    for edge in &path.edges {
        let curve = crate::entities::hatch::edge_curve(edge)?;
        edges.push(curve.tessellate_angle(ocs_geom::tessellation::DEFAULT_ANGLE));
    }
    let ring = super::entity::chain_path_edges(edges);
    if ring.len() < 3 {
        return None;
    }
    // The largest triangle's centroid: a sliver along a tessellated arc can
    // sit on the far side of the true curve, in the neighbouring region.
    let (points, triangles) = triangulate(&ring, &[]);
    let corners = |triangle: &[usize; 3]| triangle.map(|vertex| points[vertex]);
    let area = |[a, b, c]: [[f64; 2]; 3]| {
        ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs()
    };
    if let Some(triangle) = triangles
        .iter()
        .max_by(|a, b| area(corners(a)).total_cmp(&area(corners(b))))
    {
        let [a, b, c] = corners(triangle);
        Some([(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0])
    } else {
        Some([
            ring.iter().map(|point| point[0]).sum::<f64>() / ring.len() as f64,
            ring.iter().map(|point| point[1]).sum::<f64>() / ring.len() as f64,
        ])
    }
}

pub(super) fn face_curves(face: &[[f64; 2]]) -> Vec<Curve> {
    face.iter()
        .copied()
        .zip(face.iter().copied().cycle().skip(1))
        .take(face.len())
        .map(|(start, end)| Curve::Line(Line { start, end }))
        .collect()
}

fn matching_face(faces: &[Vec<[f64; 2]>], seed: Option<[f64; 2]>) -> Option<&Vec<[f64; 2]>> {
    if faces.len() == 1 {
        return faces.first();
    }
    let seed = seed?;
    let tolerance = Tolerance::new(WELD_TOLERANCE);
    if let Some(face) = faces.iter().find(|face| {
        let curves = face_curves(face);
        contains(&curves, seed, tolerance)
    }) {
        return Some(face);
    }
    faces.iter().min_by(|a, b| {
        let nearest = |face: &Vec<[f64; 2]>| {
            face_curves(face)
                .iter()
                .map(|curve| distance_to(curve, seed))
                .fold(f64::INFINITY, f64::min)
        };
        nearest(a).total_cmp(&nearest(b))
    })
}

/// The sources with a segment reaching the box around `rings`: the only ones
/// their edges can lie on. Matching every edge against every source of a
/// large drawing took half a minute per picked hatch region. (#1813)
pub fn sources_near_rings(
    rings: &[Vec<[f64; 2]>],
    sources: &rustc_hash::FxHashMap<document::Handle, BoundarySource>,
    pad: f64,
) -> rustc_hash::FxHashMap<document::Handle, BoundarySource> {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for point in rings.iter().flatten() {
        for axis in 0..2 {
            lo[axis] = lo[axis].min(point[axis] - pad);
            hi[axis] = hi[axis].max(point[axis] + pad);
        }
    }
    let reaches = |line: &Line| {
        (0..2).all(|axis| {
            line.start[axis].min(line.end[axis]) <= hi[axis]
                && line.start[axis].max(line.end[axis]) >= lo[axis]
        })
    };
    sources
        .iter()
        .filter(|(_, source)| {
            #[cfg(any(test, feature = "test-hooks"))]
            SOURCES_EXAMINED.with(|count| count.set(count.get() + 1));
            source.segments.iter().any(reaches)
        })
        .map(|(handle, source)| (*handle, source.clone()))
        .collect()
}

/// Boundary sources by where their segments are, for asking which ones lie
/// near one ring after another. [`sources_near_rings`] reads every source on
/// each call, so a hatch over thousands of selected outlines read them all
/// again for each outline.
pub struct SourcesByPlace<'a> {
    /// The sources in the order their map gives them.
    sources: Vec<(document::Handle, &'a BoundarySource)>,
    origin: [f64; 2],
    cell: f64,
    /// Positions in `sources` of the sources with a segment in each cell.
    cells: rustc_hash::FxHashMap<(i64, i64), Vec<usize>>,
    /// Sources that every query reads: they span too many cells to be listed
    /// in each, or a coordinate of theirs is not finite.
    wide: Vec<usize>,
}

impl<'a> SourcesByPlace<'a> {
    /// A source that spans more cells than this is read by every query.
    const MAX_CELLS: i128 = 16;

    pub fn new(
        sources: &'a rustc_hash::FxHashMap<document::Handle, BoundarySource>,
    ) -> Self {
        let sources: Vec<_> = sources
            .iter()
            .map(|(handle, source)| (*handle, source))
            .collect();
        // The box of each source, or `None` when it has no finite one.
        let boxes: Vec<Option<([f64; 2], [f64; 2])>> = sources
            .iter()
            .map(|(_, source)| {
                let mut lo = [f64::INFINITY; 2];
                let mut hi = [f64::NEG_INFINITY; 2];
                for point in source
                    .segments
                    .iter()
                    .flat_map(|line| [line.start, line.end])
                {
                    for axis in 0..2 {
                        if !point[axis].is_finite() {
                            return None;
                        }
                        lo[axis] = lo[axis].min(point[axis]);
                        hi[axis] = hi[axis].max(point[axis]);
                    }
                }
                Some((lo, hi))
            })
            .collect();
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        let mut placed = 0usize;
        for (source_lo, source_hi) in boxes.iter().flatten() {
            if source_lo[0] > source_hi[0] {
                continue; // no segments
            }
            placed += 1;
            for axis in 0..2 {
                lo[axis] = lo[axis].min(source_lo[axis]);
                hi[axis] = hi[axis].max(source_hi[axis]);
            }
        }
        // About one source to a cell when they are spread evenly.
        let span = (hi[0] - lo[0]).max(hi[1] - lo[1]);
        let per_side = (placed as f64).sqrt().ceil().max(1.0);
        let cell = if span.is_finite() && span > 0.0 {
            span / per_side
        } else {
            1.0
        };
        let origin = if placed == 0 { [0.0; 2] } else { lo };
        let mut by_place = Self {
            sources,
            origin,
            cell,
            cells: rustc_hash::FxHashMap::default(),
            wide: Vec::new(),
        };
        for (index, source_box) in boxes.into_iter().enumerate() {
            let Some((source_lo, source_hi)) = source_box else {
                by_place.wide.push(index);
                continue;
            };
            if source_lo[0] > source_hi[0] {
                continue; // no segments: nothing reaches it
            }
            let (x, y) = (
                by_place.cell_range(source_lo[0], source_hi[0], 0),
                by_place.cell_range(source_lo[1], source_hi[1], 1),
            );
            if Self::cell_count(x, y) > Self::MAX_CELLS {
                by_place.wide.push(index);
                continue;
            }
            for cell_x in x.0..=x.1 {
                for cell_y in y.0..=y.1 {
                    by_place
                        .cells
                        .entry((cell_x, cell_y))
                        .or_default()
                        .push(index);
                }
            }
        }
        by_place
    }

    fn cell_range(&self, lo: f64, hi: f64, axis: usize) -> (i64, i64) {
        let cell = |value: f64| ((value - self.origin[axis]) / self.cell).floor() as i64;
        (cell(lo), cell(hi))
    }

    fn cell_count(x: (i64, i64), y: (i64, i64)) -> i128 {
        (i128::from(x.1) - i128::from(x.0) + 1) * (i128::from(y.1) - i128::from(y.0) + 1)
    }

    /// What [`sources_near_rings`] gives for this one ring, entry for entry
    /// and in the same order.
    pub fn near(
        &self,
        ring: &[[f64; 2]],
        pad: f64,
    ) -> rustc_hash::FxHashMap<document::Handle, BoundarySource> {
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for point in ring {
            for axis in 0..2 {
                lo[axis] = lo[axis].min(point[axis] - pad);
                hi[axis] = hi[axis].max(point[axis] + pad);
            }
        }
        let reaches = |line: &Line| {
            (0..2).all(|axis| {
                line.start[axis].min(line.end[axis]) <= hi[axis]
                    && line.start[axis].max(line.end[axis]) >= lo[axis]
            })
        };
        let mut candidates = self.wide.clone();
        if lo[0] <= hi[0] && lo[1] <= hi[1] {
            let (x, y) = (
                self.cell_range(lo[0], hi[0], 0),
                self.cell_range(lo[1], hi[1], 1),
            );
            if Self::cell_count(x, y) > self.cells.len() as i128 {
                // A box over most of the drawing: go by the cells there are.
                for ((cell_x, cell_y), listed) in &self.cells {
                    if (x.0..=x.1).contains(cell_x) && (y.0..=y.1).contains(cell_y) {
                        candidates.extend(listed);
                    }
                }
            } else {
                for cell_x in x.0..=x.1 {
                    for cell_y in y.0..=y.1 {
                        if let Some(listed) = self.cells.get(&(cell_x, cell_y)) {
                            candidates.extend(listed);
                        }
                    }
                }
            }
        }
        candidates.sort_unstable();
        candidates.dedup();
        candidates
            .into_iter()
            .map(|index| self.sources[index])
            // A filter, as in `sources_near_rings`, so the map is built by the
            // same steps and gives its entries in the same order.
            .filter(|(_, source)| {
                #[cfg(any(test, feature = "test-hooks"))]
                SOURCES_EXAMINED.with(|count| count.set(count.get() + 1));
                source.segments.iter().any(reaches)
            })
            .map(|(handle, source)| (handle, source.clone()))
            .collect()
    }
}

pub fn ring_source_handles(
    ring: &[[f64; 2]],
    sources: &rustc_hash::FxHashMap<document::Handle, BoundarySource>,
) -> Vec<document::Handle> {
    let near = sources_near_rings(&[ring.to_vec()], sources, WELD_TOLERANCE);
    ring_source_handles_among(ring, &near)
}

/// [`ring_source_handles`] for each of `rings`. The sources are indexed by
/// place once instead of being read through for every ring.
pub fn rings_source_handles(
    rings: &[Vec<[f64; 2]>],
    sources: &rustc_hash::FxHashMap<document::Handle, BoundarySource>,
) -> Vec<Vec<document::Handle>> {
    let by_place = SourcesByPlace::new(sources);
    rings
        .iter()
        .map(|ring| ring_source_handles_among(ring, &by_place.near(ring, WELD_TOLERANCE)))
        .collect()
}

/// The sources an edge of `ring` lies along, among the ones near it.
fn ring_source_handles_among(
    ring: &[[f64; 2]],
    sources: &rustc_hash::FxHashMap<document::Handle, BoundarySource>,
) -> Vec<document::Handle> {
    let mut handles = rustc_hash::FxHashSet::default();
    for (&start, &end) in ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .take(ring.len())
    {
        let edge = Line { start, end };
        let edge_length = (end[0] - start[0]).hypot(end[1] - start[1]);
        for (&handle, source) in sources {
            if source.segments.iter().any(|line| {
                matches!(
                    segment_crossing(edge, *line, Tolerance::new(WELD_TOLERANCE)),
                    SegmentCrossing::Overlap { a, .. }
                        if (a[1] - a[0]).abs() * edge_length > WELD_TOLERANCE
                )
            }) {
                handles.insert(handle);
            }
        }
    }
    let mut handles: Vec<_> = handles.into_iter().collect();
    handles.sort_by_key(|handle| handle.value());
    handles
}

fn curve_forward(curve: &Curve, start: [f64; 2], next: [f64; 2]) -> bool {
    // The first chord gives the traversal direction even when a projected
    // endpoint rounds to just before the start of the arc. In that case
    // parameter_at wraps by a full turn. Unequal X/Y scaling turns arcs
    // into ellipses and preserves this cross-product test.
    let counter_clockwise = |centre: [f64; 2]| {
        let ax = start[0] - centre[0];
        let ay = start[1] - centre[1];
        let bx = next[0] - centre[0];
        let by = next[1] - centre[1];
        ax * by - ay * bx >= 0.0
    };
    match curve {
        Curve::Circle(circle) => counter_clockwise(circle.centre),
        Curve::Arc(arc) => counter_clockwise(arc.centre),
        Curve::Ellipse(arc) => counter_clockwise(arc.ellipse.centre),
        _ => {
            let a = curve.parameter_at(start);
            let b = curve.parameter_at(next);
            let mut delta = b - a;

            if curve.is_closed() {
                if delta > 0.5 {
                    delta -= 1.0;
                } else if delta < -0.5 {
                    delta += 1.0;
                }
            }

            delta >= 0.0
        }
    }
}

fn stored_arc_angles(start: f64, end: f64, counter_clockwise: bool, whole: bool) -> (f64, f64) {
    let stored_start =
        if counter_clockwise { start } else { -start }.rem_euclid(std::f64::consts::TAU);
    let sweep = if whole {
        std::f64::consts::TAU
    } else if counter_clockwise {
        (end - start).rem_euclid(std::f64::consts::TAU)
    } else {
        (start - end).rem_euclid(std::f64::consts::TAU)
    };
    (stored_start, stored_start + sweep)
}

fn exact_boundary_edge(
    curve: Option<&Curve>,
    start: [f64; 2],
    end: [f64; 2],
    next: [f64; 2],
    whole_curve: bool,
) -> document::entities::BoundaryEdge {
    use document::entities::{
        BoundaryEdge, CircularArcEdge, EllipticArcEdge, LineEdge, SplineEdge,
    };
    use document::types::{Vector2, Vector3};

    let Some(curve) = curve else {
        return BoundaryEdge::Line(LineEdge {
            start: Vector2::new(start[0], start[1]),
            end: Vector2::new(end[0], end[1]),
        });
    };
    let forward = curve_forward(curve, start, next);
    match curve {
        Curve::Line(_) => BoundaryEdge::Line(LineEdge {
            start: Vector2::new(start[0], start[1]),
            end: Vector2::new(end[0], end[1]),
        }),
        Curve::Circle(circle) => {
            let true_start = (start[1] - circle.centre[1]).atan2(start[0] - circle.centre[0]);
            let true_end = (end[1] - circle.centre[1]).atan2(end[0] - circle.centre[0]);
            let (start_angle, end_angle) =
                stored_arc_angles(true_start, true_end, forward, whole_curve);
            BoundaryEdge::CircularArc(CircularArcEdge {
                center: Vector2::new(circle.centre[0], circle.centre[1]),
                radius: circle.radius,
                start_angle,
                end_angle,
                counter_clockwise: forward,
            })
        }
        Curve::Arc(arc) => {
            let true_start = (start[1] - arc.centre[1]).atan2(start[0] - arc.centre[0]);
            let true_end = (end[1] - arc.centre[1]).atan2(end[0] - arc.centre[0]);
            let (start_angle, end_angle) =
                stored_arc_angles(true_start, true_end, forward, whole_curve);
            BoundaryEdge::CircularArc(CircularArcEdge {
                center: Vector2::new(arc.centre[0], arc.centre[1]),
                radius: arc.radius,
                start_angle,
                end_angle,
                counter_clockwise: forward,
            })
        }
        Curve::Ellipse(arc) => {
            let ellipse = arc.ellipse;
            let true_start = arc.start_parameter + curve.parameter_at(start) * arc.sweep();
            let true_end = arc.start_parameter + curve.parameter_at(end) * arc.sweep();
            let (start_parameter, end_parameter) =
                stored_arc_angles(true_start, true_end, forward, whole_curve);
            BoundaryEdge::EllipticArc(EllipticArcEdge {
                center: Vector2::new(ellipse.centre[0], ellipse.centre[1]),
                major_axis_endpoint: Vector2::new(
                    ellipse.major_axis[0] * ellipse.major_radius,
                    ellipse.major_axis[1] * ellipse.major_radius,
                ),
                minor_axis_ratio: ellipse.minor_radius / ellipse.major_radius,
                start_angle: start_parameter,
                end_angle: end_parameter,
                counter_clockwise: forward,
            })
        }
        Curve::Nurbs(source) => {
            let trimmed = if whole_curve {
                Some(if forward {
                    source.clone()
                } else {
                    source.reversed()
                })
            } else {
                source.trimmed_along(
                    source.parameter_at(start),
                    source.parameter_at(end),
                    forward,
                )
            };
            let Some(trimmed) = trimmed else {
                return BoundaryEdge::Line(LineEdge {
                    start: Vector2::new(start[0], start[1]),
                    end: Vector2::new(end[0], end[1]),
                });
            };
            let rational = trimmed.is_rational();
            BoundaryEdge::Spline(SplineEdge {
                degree: trimmed.degree() as i32,
                rational,
                periodic: trimmed.is_closed(),
                knots: trimmed.knots().to_vec(),
                control_points: trimmed
                    .control_points()
                    .iter()
                    .zip(trimmed.weights())
                    .map(|(point, weight)| {
                        Vector3::new(point[0], point[1], if rational { *weight } else { 1.0 })
                    })
                    .collect(),
                fit_points: Vec::new(),
                start_tangent: Vector2::new(0.0, 0.0),
                end_tangent: Vector2::new(0.0, 0.0),
            })
        }
        Curve::Polyline(_) | Curve::Ray(_) | Curve::XLine(_) => BoundaryEdge::Line(LineEdge {
            start: Vector2::new(start[0], start[1]),
            end: Vector2::new(end[0], end[1]),
        }),
    }
}

/// Rebuild detected rings from exact source curves.
pub fn exact_hatch_paths(
    rings: &[Vec<[f64; 2]>],
    exterior: &[bool],
    sources: &rustc_hash::FxHashMap<Handle, BoundarySource>,
    tolerance: f64,
) -> Vec<document::entities::BoundaryPath> {
    exact_hatch_paths_by_ring(rings, exterior, sources, tolerance)
        .into_iter()
        .flatten()
        .collect()
}

/// How a HATCH or GRADIENT loop was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HatchLoopSource {
    /// Detected around a picked internal point.
    Picked,
    /// Built from selected objects.
    Selected,
}

/// The loops of a new hatch with the reference path flags (DXF 92): a
/// picked loop is a derived polyline path (outer 7, first island 22, deeper
/// islands 6); a selected loop keeps its edges (outer 1, first island 16,
/// deeper islands 0). Islands carry no external bit, with or without
/// associativity. A picked loop with an elliptical or spline edge keeps its
/// edges, since a polyline path cannot hold them.
pub fn new_hatch_paths(
    rings: &[Vec<[f64; 2]>],
    source_of: impl Fn(usize) -> HatchLoopSource,
    selection_order: &[Handle],
    sources: &rustc_hash::FxHashMap<Handle, BoundarySource>,
    tolerance: f64,
) -> Vec<document::entities::BoundaryPath> {
    use document::entities::BoundaryPathFlags;
    let depths = ocs_geom::geom2d::ring_nesting_depths(rings);
    let exterior: Vec<bool> = depths.iter().map(|depth| *depth == 0).collect();
    let paths = exact_hatch_paths_by_ring(rings, &exterior, sources, tolerance);
    let base = |depth: usize| match depth {
        0 => BoundaryPathFlags::EXTERNAL.bits(),
        1 => BoundaryPathFlags::OUTERMOST.bits(),
        _ => 0,
    };
    // The one source object a loop comes from, when it has exactly one.
    let sole_curves = |index: usize| -> Option<&Vec<Curve>> {
        match paths[index].as_ref()?.boundary_handles.as_slice() {
            [handle] => sources.get(handle).map(|source| &source.curves),
            _ => None,
        }
    };
    // A CIRCLE object's centre; its start (seam) lies at angle 0.
    let circle_centre = |index: usize| match sole_curves(index)?.as_slice() {
        [Curve::Circle(circle)] => Some(circle.centre),
        _ => None,
    };
    // Where the loop starts: the start of its first selected object — a
    // circle at angle 0, an ellipse or spline at its start, a polyline at
    // its first vertex, a line or arc at its start point.
    let start_point = |index: usize| {
        let handles = &paths[index].as_ref()?.boundary_handles;
        let first = handles.iter().min_by_key(|handle| {
            selection_order
                .iter()
                .position(|selected| selected == *handle)
                .unwrap_or(usize::MAX)
        })?;
        Some(sources.get(first)?.curves.first()?.point_at(0.0))
    };
    let bounds = |ring: &Vec<[f64; 2]>| {
        ring.iter()
            .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
                [
                    b[0].min(p[0]),
                    b[1].min(p[1]),
                    b[2].max(p[0]),
                    b[3].max(p[1]),
                ]
            })
    };
    let boxes: Vec<[f64; 4]> = rings.iter().map(bounds).collect();
    let area = |b: &[f64; 4]| (b[2] - b[0]) * (b[3] - b[1]);
    // The loop one level up that holds this one.
    let container = |index: usize| -> Option<usize> {
        let depth = *depths.get(index)?;
        let inner = boxes[index];
        (0..rings.len())
            .filter(|other| {
                depth > 0
                    && depths.get(*other) == Some(&(depth - 1))
                    && boxes[*other][0] <= inner[0]
                    && boxes[*other][1] <= inner[1]
                    && boxes[*other][2] >= inner[2]
                    && boxes[*other][3] >= inner[3]
            })
            .min_by(|a, b| area(&boxes[*a]).total_cmp(&area(&boxes[*b])))
    };
    // Selected loops (measured): an island whose start lies level with the
    // start of the CIRCLE object holding it takes the flags of one level up
    // plus the outermost bit (17 for a first island, 16 deeper), and the
    // islands inside it count their depth from that level. Any other
    // island reads 16 at the first level and 0 deeper.
    let mut order: Vec<usize> = (0..rings.len()).collect();
    order.sort_by_key(|index| depths.get(*index).copied().unwrap_or(0));
    let mut level = vec![0usize; rings.len()];
    let mut selected_bits = vec![None; rings.len()];
    for index in order {
        let depth = depths.get(index).copied().unwrap_or(0);
        let holder = container(index);
        let shifted = depth > 0
            && source_of(index) == HatchLoopSource::Selected
            && holder
                .and_then(circle_centre)
                .zip(start_point(index))
                .is_some_and(|(centre, start)| {
                    (start[1] - centre[1]).abs() <= 1.0e-9 * centre[1].abs().max(1.0)
                });
        if shifted {
            level[index] = depth - 1;
            selected_bits[index] = Some(base(depth - 1) | BoundaryPathFlags::OUTERMOST.bits());
        } else {
            level[index] = holder.map_or(depth, |holder| level[holder] + 1);
            selected_bits[index] = Some(base(level[index]));
        }
    }
    paths
        .into_iter()
        .enumerate()
        .filter_map(|(index, path)| {
            let mut path = path?;
            let depth = depths.get(index).copied().unwrap_or(0);
            let picked = source_of(index) == HatchLoopSource::Picked;
            let mut bits = if picked {
                base(depth)
            } else {
                selected_bits[index].unwrap_or_else(|| base(depth))
            };
            if picked {
                if let Some(edges) = polyline_form(&path.edges) {
                    path.edges = edges;
                }
            }
            if picked {
                bits |= BoundaryPathFlags::DERIVED.bits();
            }
            if path.is_polyline() {
                bits |= BoundaryPathFlags::POLYLINE.bits();
            }
            path.flags = BoundaryPathFlags::from_bits(bits);
            Some(path)
        })
        .collect()
}

/// A drawn HATCH boundary (vertices with bulges) as the reference stores
/// it: line and arc edges, a drawn circle one circle edge, flagged external
/// and derived (5).
pub fn drawn_hatch_path(vertices: &[[f64; 3]]) -> document::entities::BoundaryPath {
    use document::entities::{
        BoundaryEdge, BoundaryPath, BoundaryPathFlags, CircularArcEdge, LineEdge,
    };
    use document::types::Vector2;
    let mut path = BoundaryPath::with_flags(BoundaryPathFlags::from_bits(
        BoundaryPathFlags::EXTERNAL.bits() | BoundaryPathFlags::DERIVED.bits(),
    ));
    let count = vertices.len();
    let arc = |index: usize| {
        let [x, y, bulge] = vertices[index];
        let [nx, ny, _] = vertices[(index + 1) % count];
        ocs_geom::geom2d::BulgeArc::from_bulge([x, y], [nx, ny], bulge)
            .filter(|_| bulge.abs() > 1.0e-12)
    };
    // Two half circles of one circle: the reference writes a circle edge.
    let whole = count == 2
        && match (arc(0), arc(1)) {
            (Some(a), Some(b)) => {
                a.sweep.signum() == b.sweep.signum()
                    && (a.center[0] - b.center[0]).hypot(a.center[1] - b.center[1]) <= 1.0e-9
                    && (a.radius - b.radius).abs() <= 1.0e-9
            }
            _ => false,
        };
    for index in 0..count {
        let [x, y, _] = vertices[index];
        let [nx, ny, _] = vertices[(index + 1) % count];
        match arc(index) {
            Some(a) => {
                let ccw = a.sweep > 0.0;
                let (start_angle, end_angle) =
                    stored_arc_angles(a.start_angle, a.end_angle, ccw, whole);
                path.edges.push(BoundaryEdge::CircularArc(CircularArcEdge {
                    center: Vector2::new(a.center[0], a.center[1]),
                    radius: a.radius,
                    start_angle,
                    end_angle,
                    counter_clockwise: ccw,
                }));
                if whole {
                    break;
                }
            }
            None => path.edges.push(BoundaryEdge::Line(LineEdge {
                start: Vector2::new(x, y),
                end: Vector2::new(nx, ny),
            })),
        }
    }
    path
}

/// Line and circular arc edges as one closed polyline edge with bulges; a
/// whole circle is two half-circle vertices. `None` when an edge is
/// elliptical or a spline.
fn polyline_form(
    edges: &[document::entities::BoundaryEdge],
) -> Option<Vec<document::entities::BoundaryEdge>> {
    use document::entities::{BoundaryEdge, PolylineEdge};
    use document::types::Vector3;
    let mut vertices = Vec::new();
    for edge in edges {
        match edge {
            BoundaryEdge::Line(line) => {
                vertices.push(Vector3::new(line.start.x, line.start.y, 0.0));
            }
            BoundaryEdge::CircularArc(arc) => {
                // Stored angles run clockwise from their negatives.
                let sign = if arc.counter_clockwise { 1.0 } else { -1.0 };
                let start = sign * arc.start_angle;
                let sweep = (arc.end_angle - arc.start_angle).abs();
                let at = |angle: f64| {
                    (
                        arc.center.x + arc.radius * angle.cos(),
                        arc.center.y + arc.radius * angle.sin(),
                    )
                };
                if sweep >= std::f64::consts::TAU - 1.0e-9 {
                    let (x0, y0) = at(start);
                    let (x1, y1) = at(start + sign * std::f64::consts::PI);
                    vertices.push(Vector3::new(x0, y0, sign));
                    vertices.push(Vector3::new(x1, y1, sign));
                } else {
                    let (x, y) = at(start);
                    vertices.push(Vector3::new(x, y, sign * (sweep * 0.25).tan()));
                }
            }
            BoundaryEdge::Polyline(polyline) => vertices.extend(polyline.vertices.iter().cloned()),
            BoundaryEdge::EllipticArc(_) | BoundaryEdge::Spline(_) => return None,
        }
    }
    Some(vec![BoundaryEdge::Polyline(PolylineEdge {
        vertices,
        is_closed: true,
    })])
}

/// The parts a run of `length` ring pieces on one curve is stored in, each as
/// its first piece and its number of pieces: the run itself, or two halves
/// when it goes all the way round. Such a run ends where it starts, as on a
/// circle that a line joins to an island in it, and its two equal ends would
/// say that it covers nothing.
fn run_parts(
    points: &[[f64; 2]],
    first: usize,
    length: usize,
) -> impl Iterator<Item = (usize, usize)> {
    let count = points.len();
    let (start, end) = (points[first], points[(first + length) % count]);
    let round = length > 2 && (end[0] - start[0]).hypot(end[1] - start[1]) <= WELD_TOLERANCE;
    let half = if round { length / 2 } else { length };
    [(first, half), ((first + half) % count, length - half)]
        .into_iter()
        .filter(|part| part.1 > 0)
}

/// [`exact_hatch_paths`] with one entry per ring (`None` for a degenerate one).
fn exact_hatch_paths_by_ring(
    rings: &[Vec<[f64; 2]>],
    exterior: &[bool],
    sources: &rustc_hash::FxHashMap<Handle, BoundarySource>,
    tolerance: f64,
) -> Vec<Option<document::entities::BoundaryPath>> {
    use document::entities::{BoundaryPath, BoundaryPathFlags};

    let pad = tolerance.max(WELD_TOLERANCE);
    let near = sources_near_rings(rings, sources, pad);
    let by_place = SourcesByPlace::new(&near);
    rings
        .iter()
        .enumerate()
        .map(|(ring_index, ring)| {
            if ring.len() < 3 {
                return None;
            }
            let (points, curves) =
                refined_boundary_ring_among(ring, &by_place.near(ring, pad), tolerance);
            let count = points.len();
            let handles = ring_source_handles_among(ring, &by_place.near(ring, WELD_TOLERANCE));
            let mut bits = 0;
            if exterior.get(ring_index).copied().unwrap_or(ring_index == 0) {
                bits |= BoundaryPathFlags::OUTERMOST.bits();
            }
            if !handles.is_empty() {
                bits |= BoundaryPathFlags::EXTERNAL.bits();
            }
            let mut path = BoundaryPath::with_flags(BoundaryPathFlags::from_bits(bits));

            let all_same = curves
                .first()
                .is_some_and(|first| first.is_some() && curves.iter().all(|curve| curve == first));
            if all_same {
                let curve = curves[0].as_ref();
                path.add_edge(exact_boundary_edge(
                    curve, points[0], points[0], points[1], true,
                ));
            } else {
                let start_index = (0..count)
                    .find(|index| curves[*index] != curves[(*index + count - 1) % count])
                    .unwrap_or(0);
                let mut consumed = 0usize;
                while consumed < count {
                    let edge_index = (start_index + consumed) % count;
                    let curve = curves.get(edge_index).and_then(Option::as_ref);
                    let mut length = 1usize;
                    if curve.is_some() {
                        while consumed + length < count
                            && curves[(edge_index + length) % count].as_ref() == curve
                        {
                            length += 1;
                        }
                    }
                    for (first, length) in run_parts(&points, edge_index, length) {
                        path.add_edge(exact_boundary_edge(
                            curve,
                            points[first],
                            points[(first + length) % count],
                            points[(first + 1) % count],
                            false,
                        ));
                    }
                    consumed += length;
                }
            }
            for handle in handles {
                path.add_boundary_handle(handle);
            }
            Some(path)
        })
        .collect()
}

pub fn boundary_entities(
    rings: &[Vec<[f64; 2]>],
    plane: WorkingPlane,
) -> Vec<document::EntityType> {
    rings
        .iter()
        .filter_map(|ring| {
            let mut points = Vec::with_capacity(ring.len());
            for &point in ring {
                if point.iter().all(|value| value.is_finite()) && points.last() != Some(&point) {
                    points.push(point);
                }
            }
            if points.len() > 1 && points.first() == points.last() {
                points.pop();
            }
            if points.len() < 3 {
                return None;
            }
            let mut polyline = document::entities::LwPolyline::new();
            polyline.is_closed = true;
            polyline.vertices = points
                .into_iter()
                .map(|[x, y]| {
                    document::entities::LwVertex::new(document::types::Vector2::new(x, y))
                })
                .collect();
            Some(plane.place_entity(document::EntityType::LwPolyline(polyline)))
        })
        .collect()
}

fn edge_curve(
    edge: Line,
    sources: &rustc_hash::FxHashMap<Handle, BoundarySource>,
    tolerance: f64,
) -> Option<Curve> {
    let edge_length = (edge.end[0] - edge.start[0]).hypot(edge.end[1] - edge.start[1]);
    let mut best = None;
    let mut best_overlap = 0.0;
    for source in sources.values() {
        for segment in &source.segments {
            if let SegmentCrossing::Overlap { a, .. } =
                segment_crossing(edge, *segment, Tolerance::new(tolerance))
            {
                let overlap = (a[1] - a[0]).abs() * edge_length;
                if overlap > best_overlap {
                    best = Some(source);
                    best_overlap = overlap;
                }
            }
        }
    }
    let candidates: Vec<&Curve> = match best {
        Some(source) => source.curves.iter().collect(),
        None => sources
            .values()
            .flat_map(|source| source.curves.iter())
            .filter(|curve| {
                distance_to(curve, edge.start).max(distance_to(curve, edge.end)) <= tolerance * 4.0
            })
            .collect(),
    };
    let middle = [
        (edge.start[0] + edge.end[0]) * 0.5,
        (edge.start[1] + edge.end[1]) * 0.5,
    ];
    candidates
        .into_iter()
        .min_by(|left, right| {
            // The flat side of a half disc has both ends on the arc too: only
            // its middle tells the two apart.
            let error = |curve: &Curve| {
                [edge.start, middle, edge.end]
                    .into_iter()
                    .map(|point| distance_to(curve, point))
                    .sum::<f64>()
            };
            error(left).total_cmp(&error(right))
        })
        .cloned()
}

fn nearest_crossing(a: &Curve, b: &Curve, point: [f64; 2], tolerance: f64) -> Option<[f64; 2]> {
    intersect(a, b, Tolerance::new(tolerance))
        .into_iter()
        .min_by(|left, right| {
            let distance =
                |candidate: [f64; 2]| (candidate[0] - point[0]).hypot(candidate[1] - point[1]);
            distance(left.point).total_cmp(&distance(right.point))
        })
        .map(|crossing| crossing.point)
}

fn project_to_curve(curve: &Curve, point: [f64; 2]) -> [f64; 2] {
    closest_point(curve, point).point
}

fn refined_boundary_ring(
    ring: &[[f64; 2]],
    sources: &rustc_hash::FxHashMap<Handle, BoundarySource>,
    tolerance: f64,
) -> (Vec<[f64; 2]>, Vec<Option<Curve>>) {
    if ring.len() < 3 {
        return (ring.to_vec(), Vec::new());
    }
    let near = sources_near_rings(&[ring.to_vec()], sources, tolerance.max(WELD_TOLERANCE));
    refined_boundary_ring_among(ring, &near, tolerance)
}

/// [`refined_boundary_ring`] for a ring of three points or more, given only
/// the sources near it.
fn refined_boundary_ring_among(
    ring: &[[f64; 2]],
    sources: &rustc_hash::FxHashMap<Handle, BoundarySource>,
    tolerance: f64,
) -> (Vec<[f64; 2]>, Vec<Option<Curve>>) {
    let count = ring.len();
    let edge_curves: Vec<_> = (0..count)
        .map(|index| {
            edge_curve(
                Line {
                    start: ring[index],
                    end: ring[(index + 1) % count],
                },
                sources,
                tolerance,
            )
        })
        .collect();
    let points = (0..count)
        .map(|index| {
            let point = ring[index];
            let incoming = edge_curves[(index + count - 1) % count].as_ref();
            let outgoing = edge_curves[index].as_ref();
            match (incoming, outgoing) {
                (Some(a), Some(b)) if a != b => nearest_crossing(a, b, point, tolerance)
                    .unwrap_or_else(|| project_to_curve(b, point)),
                (Some(curve), _) | (_, Some(curve)) => project_to_curve(curve, point),
                _ => point,
            }
        })
        .collect();
    (points, edge_curves)
}

fn normalized_delta(from: f64, to: f64) -> f64 {
    (to - from + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

fn curve_edge_bulge(curve: &Curve, start: [f64; 2], end: [f64; 2]) -> f64 {
    let direct = match curve {
        Curve::Circle(circle) => Some((circle.centre, circle.radius)),
        Curve::Arc(arc) => Some((arc.centre, arc.radius)),
        _ => None,
    };
    if let Some((centre, radius)) = direct {
        if radius.abs() <= 1.0e-12 {
            return 0.0;
        }
        let start_angle = (start[1] - centre[1]).atan2(start[0] - centre[0]);
        let end_angle = (end[1] - centre[1]).atan2(end[0] - centre[0]);
        return (normalized_delta(start_angle, end_angle) * 0.25).tan();
    }
    0.0
}

fn boundary_polyline(
    ring: &[[f64; 2]],
    plane: WorkingPlane,
    sources: &rustc_hash::FxHashMap<Handle, BoundarySource>,
    tolerance: f64,
) -> Option<EntityType> {
    let (points, edge_curves) = refined_boundary_ring(ring, sources, tolerance);
    let count = points.len();
    if count < 3 {
        return None;
    }
    // The ring follows an arc or circle in many short pieces: a run of them
    // on one source is one bulged segment, so the polyline has a vertex at
    // each end of the arc and not one per piece (#5637).
    let on_arc = |index: usize| match edge_curves.get(index).and_then(Option::as_ref) {
        Some(curve @ (Curve::Arc(_) | Curve::Circle(_))) => Some(curve),
        _ => None,
    };
    let joins = |index: usize, next: usize| on_arc(index).is_some() && on_arc(index) == on_arc(next);
    let start = (0..count).find(|index| !joins((index + count - 1) % count, *index)).unwrap_or(0);
    let mut runs = Vec::new();
    let mut consumed = 0;
    while consumed < count {
        let first = (start + consumed) % count;
        let mut length = 1;
        while consumed + length < count && joins(first, (first + length) % count) {
            length += 1;
        }
        // A whole circle is two halves, as a polyline holds one.
        runs.extend(run_parts(&points, first, length));
        consumed += length;
    }
    let mut polyline = document::entities::LwPolyline::new();
    polyline.is_closed = true;
    polyline.vertices = runs
        .into_iter()
        .map(|(first, length)| {
            let point = points[first];
            let mut vertex = document::entities::LwVertex::new(document::types::Vector2::new(
                point[0], point[1],
            ));
            // The run's sweep is the sum of its pieces' sweeps.
            let sweep: f64 = (0..length)
                .filter_map(|k| {
                    let index = (first + k) % count;
                    let curve = edge_curves.get(index)?.as_ref()?;
                    let bulge = curve_edge_bulge(curve, points[index], points[(index + 1) % count]);
                    Some(4.0 * bulge.atan())
                })
                .sum();
            vertex.bulge = (sweep * 0.25).tan();
            vertex
        })
        .collect();
    Some(plane.place_entity(EntityType::LwPolyline(polyline)))
}

pub fn boundary_polyline_entities(
    regions: &[Vec<Vec<[f64; 2]>>],
    plane: WorkingPlane,
    sources: &rustc_hash::FxHashMap<Handle, BoundarySource>,
    tolerance: f64,
) -> Vec<EntityType> {
    let mut rings = Vec::new();
    for ring in regions.iter().flat_map(|region| region.iter()) {
        if !rings.contains(&ring) {
            rings.push(ring);
        }
    }
    rings
        .into_iter()
        .filter_map(|ring| boundary_polyline(ring, plane, sources, tolerance))
        .collect()
}

pub fn boundary_entities_from_sources(
    rings: &[Vec<[f64; 2]>],
    plane: WorkingPlane,
    sources: &rustc_hash::FxHashMap<Handle, BoundarySource>,
    tolerance: f64,
) -> Vec<EntityType> {
    rings
        .iter()
        .filter_map(|ring| boundary_polyline(ring, plane, sources, tolerance))
        .collect()
}

impl Scene {
    /// Each associative hatch among `handles` that names no source yet
    /// takes the object just before it (its outline) as its source.
    pub fn bind_outline_hatches(&mut self, handles: &[Handle]) {
        for pair in handles.windows(2) {
            let Some(EntityType::Hatch(hatch)) = self.session.document.get_entity_mut(pair[1]) else {
                continue;
            };
            if hatch.is_associative
                && hatch.paths.len() == 1
                && hatch.paths[0].boundary_handles.is_empty()
            {
                hatch.paths[0].boundary_handles = vec![pair[0]];
                self.caches.associative_hatch_source_cache.borrow_mut().take();
            }
        }
    }

    pub fn replace_hatch_association(
        &mut self,
        handle: Handle,
        paths: Vec<document::entities::BoundaryPath>,
    ) {
        let Some(EntityType::Hatch(hatch)) = self.session.document.get_entity_mut(handle) else {
            return;
        };
        hatch.paths = paths;
        hatch.is_associative = true;
        self.caches.associative_hatch_source_cache.borrow_mut().take();
        self.refresh_fill_model(handle);
        self.bump_entities(&[(handle, ChangeKind::Modified)]);
    }

    /// HATCHEDIT Add boundaries (#5376): `paths` join the hatch's own loops.
    /// A hatch that is not associative keeps none of their source handles.
    pub fn append_hatch_paths(
        hatch: &mut document::entities::Hatch,
        paths: Vec<document::entities::BoundaryPath>,
    ) {
        for mut path in paths {
            if !hatch.is_associative {
                path.boundary_handles.clear();
                path.flags.set_external(false);
            }
            if !hatch.paths.contains(&path) {
                hatch.paths.push(path);
            }
        }
    }

    /// The objects that bound a hatch changed: which hatches follow which
    /// objects is worked out again.
    pub fn forget_hatch_sources(&self) {
        self.caches.associative_hatch_source_cache.borrow_mut().take();
    }

    /// Keep the source handle on the first region, and add the other regions
    /// to its space. Each region carries its own boundary paths and holes.
    pub fn separate_hatch(&mut self, handle: Handle) -> Vec<Handle> {
        let Some(document::EntityType::Hatch(hatch)) =
            self.session.document.get_entity(handle).cloned()
        else {
            return Vec::new();
        };
        let groups = crate::scene::separated_hatch_path_groups(&hatch);
        if groups.len() < 2 {
            return vec![handle];
        }
        let mut pieces = groups.into_iter().map(|paths| {
            let mut piece = hatch.clone();
            piece.paths = paths;
            piece.is_associative &= piece.paths.iter().any(|path| !path.boundary_handles.is_empty());
            piece
        });
        let first = pieces.next().expect("at least two hatch regions");
        if !self.update_entity(document::EntityType::Hatch(first)) {
            return vec![handle];
        }
        let additions = pieces.map(|mut piece| {
            piece.common.handle = Handle::NULL;
            // The extension dictionary belongs to one hatch: each piece gets a copy below.
            piece.common.xdictionary_handle = None;
            piece.common.reactors.clear();
            document::EntityType::Hatch(piece)
        });
        let mut handles = vec![handle];
        handles.extend(self.add_entities_where_owned(additions.collect()).into_iter().filter(|handle| !handle.is_null()));
        if let Some(root) = hatch.common.xdictionary_handle {
            let none = rustc_hash::FxHashMap::default();
            for &piece in &handles[1..] {
                let copy = ocs_session::Session::clone_xdict_tree(
                    &mut self.session.document,
                    handle,
                    root,
                    piece,
                    &none,
                    &none,
                    &mut Vec::new(),
                );
                if let Some(entity) = self.session.document.get_entity_mut(piece) {
                    entity.common_mut().xdictionary_handle = copy;
                }
            }
            for &piece in &handles {
                crate::scene::annotative::sync_hatch_boundary_to_contexts(&mut self.session.document, piece);
            }
            // The dictionaries are objects: an undo of the entities alone would leave them.
            self.session.poison_undo_recording();
            let changes: Vec<_> = handles.iter().map(|h| (*h, ChangeKind::Modified)).collect();
            self.bump_entities(&changes);
        }
        self.caches.associative_hatch_source_cache.borrow_mut().take();
        handles
    }

    /// COPY's half of [`remap_hatch_associations`], plus the cache it feeds.
    pub fn copy_hatch_associations(
        &mut self,
        handle_map: &rustc_hash::FxHashMap<Handle, Handle>,
    ) {
        if remap_hatch_associations(&mut self.session.document, handle_map) {
            self.caches.associative_hatch_source_cache.borrow_mut().take();
        }
    }

    pub fn edit_hatch_boundary_handles(
        &mut self,
        hatch_handle: Handle,
        handles: &[Handle],
        add: bool,
    ) -> bool {
        let Some(EntityType::Hatch(hatch)) = self.session.document.get_entity_mut(hatch_handle) else {
            return false;
        };
        let Some(path) = hatch.paths.first_mut() else {
            return false;
        };
        if add {
            for handle in handles.iter().copied().filter(|handle| handle.is_valid()) {
                if !path.boundary_handles.contains(&handle) {
                    path.boundary_handles.push(handle);
                }
            }
        } else {
            path.boundary_handles
                .retain(|handle| !handles.contains(handle));
        }
        if path.boundary_handles.is_empty() {
            path.flags.set_external(false);
        } else {
            path.flags.set_external(true);
        }
        hatch.is_associative = hatch
            .paths
            .iter()
            .any(|candidate| !candidate.boundary_handles.is_empty());
        self.caches.associative_hatch_source_cache.borrow_mut().take();
        if add && !handles.is_empty() {
            let changes: Vec<_> = handles
                .iter()
                .copied()
                .map(|handle| (handle, ChangeKind::Modified))
                .collect();
            self.refresh_associative_hatches(&changes);
        } else {
            self.refresh_fill_model(hatch_handle);
        }
        true
    }

    /// A boundary source split into pieces (TRIM, BREAK): every associative
    /// hatch bounded by `old` is bounded by all of `pieces` instead, so the
    /// region survives `old` being erased.
    pub fn split_hatch_source(&mut self, old: Handle, pieces: &[Handle]) {
        if pieces.is_empty() {
            return;
        }
        let dependents = self.associative_hatch_dependents(&std::iter::once(old).collect());
        if dependents.is_empty() {
            return;
        }
        for &hatch_handle in &dependents {
            if self.session.is_recording_undo() {
                let before = self.session.document.get_entity_arc(hatch_handle);
                self.record_undo_before(hatch_handle, before);
            }
            let Some(EntityType::Hatch(hatch)) = self.session.document.get_entity_mut(hatch_handle) else {
                continue;
            };
            for path in &mut hatch.paths {
                if !path.boundary_handles.contains(&old) {
                    continue;
                }
                path.boundary_handles.retain(|source| *source != old);
                for &piece in pieces {
                    if !path.boundary_handles.contains(&piece) {
                        path.boundary_handles.push(piece);
                    }
                }
            }
        }
        self.caches.associative_hatch_source_cache.borrow_mut().take();
        let changes: Vec<_> = pieces
            .iter()
            .map(|&piece| (piece, ChangeKind::Modified))
            .collect();
        let refreshed = self.refresh_associative_hatches(&changes);
        if !refreshed.is_empty() {
            self.bump_entities(&refreshed);
        }
    }

    /// Adding the REFEDIT copies can build this index before the copies'
    /// source handles have been remapped to the working set.
    pub fn invalidate_hatch_sources(&mut self) {
        self.caches
            .associative_hatch_source_cache
            .borrow_mut()
            .take();
    }

    fn associative_hatch_dependents(&self, changed: &rustc_hash::FxHashSet<Handle>) -> Vec<Handle> {
        if self.caches.associative_hatch_source_cache.borrow().is_none() {
            let mut index: HashMap<Handle, Vec<Handle>> = HashMap::default();
            for entity in self.session.document.entities() {
                let EntityType::Hatch(hatch) = entity else {
                    continue;
                };
                if !hatch.is_associative {
                    continue;
                }
                for source in hatch
                    .paths
                    .iter()
                    .flat_map(|path| path.boundary_handles.iter().copied())
                {
                    let dependents = index.entry(source).or_default();
                    if !dependents.contains(&hatch.common.handle) {
                        dependents.push(hatch.common.handle);
                    }
                }
            }
            *self.caches.associative_hatch_source_cache.borrow_mut() = Some(index);
        }
        let cache = self.caches.associative_hatch_source_cache.borrow();
        let index = cache.as_ref().expect("associative hatch index");
        let mut handles = rustc_hash::FxHashSet::default();
        for source in changed {
            if let Some(dependents) = index.get(source) {
                handles.extend(dependents.iter().copied());
            }
        }
        handles.into_iter().collect()
    }

    pub fn refresh_associative_hatches(
        &mut self,
        changes: &[(Handle, ChangeKind)],
    ) -> Vec<(Handle, ChangeKind)> {
        if changes.is_empty() {
            return Vec::new();
        }
        let perf_refresh = crate::perf::enabled();
        let refresh_started = perf_refresh.then(iced::time::Instant::now);
        let changed: rustc_hash::FxHashSet<_> = changes.iter().map(|(handle, _)| *handle).collect();
        let candidates: Vec<_> = self
            .associative_hatch_dependents(&changed)
            .into_iter()
            .filter_map(|handle| {
                let EntityType::Hatch(hatch) = self.session.document.get_entity(handle)? else {
                    return None;
                };
                Some({
                    let seeds = hatch.paths.iter().map(hatch_path_seed).collect::<Vec<_>>();
                    (handle, hatch.clone(), seeds)
                })
            })
            .collect();

        // Hatches that share an OCS plane need the same scene-wide source map
        // and clipping bounds. Building those inside the hatch loop rescans
        // every resident wire once per affected hatch during a bulk MOVE.
        let candidate_count = candidates.len();
        let mut candidates_by_plane: rustc_hash::FxHashMap<[u64; 4], Vec<_>> =
            rustc_hash::FxHashMap::default();
        for candidate in candidates {
            let hatch = &candidate.1;
            let plane_key = [
                hatch.normal.x.to_bits(),
                hatch.normal.y.to_bits(),
                hatch.normal.z.to_bits(),
                hatch.elevation.to_bits(),
            ];
            candidates_by_plane
                .entry(plane_key)
                .or_default()
                .push(candidate);
        }
        let plane_group_count = candidates_by_plane.len();
        let mut source_scan_count = 0;
        let mut refreshed = Vec::new();
        for candidates in candidates_by_plane.into_values() {
            let (_, sample_hatch, _) = candidates
                .first()
                .expect("plane group contains at least one hatch");
            let storage =
                crate::entities::curve::ocs_plane(sample_hatch.normal, sample_hatch.elevation);
            let plane = WorkingPlane::new(
                glam::DVec3::from_array(storage.origin),
                glam::DVec3::from_array(storage.x_axis),
                glam::DVec3::from_array(storage.y_axis),
            );
            // Native finite boundary curves can be refreshed directly from the
            // associated entities. Scan the scene only when a changed path
            // includes an unbounded or unsupported source that needs wire fallback.
            let needs_scene_sources = candidates.iter().any(|(_, hatch, _)| {
                hatch
                    .paths
                    .iter()
                    .filter(|path| {
                        path.boundary_handles
                            .iter()
                            .any(|source| changed.contains(source))
                    })
                    .flat_map(|path| path.boundary_handles.iter())
                    .filter_map(|source| self.session.document.get_entity(*source))
                    .any(|entity| match entity {
                        EntityType::Insert(_) | EntityType::Dimension(_) => live_boundary_source(
                            entity,
                            &self.session.document,
                            plane_under(&self.session.visibility.raised, entity, plane),
                            WELD_TOLERANCE,
                            None,
                        )
                        .is_none_or(|source| {
                            source
                                .curves
                                .iter()
                                .any(|curve| matches!(curve, Curve::Ray(_) | Curve::XLine(_)))
                        }),
                        _ => needs_scene_boundary_sources(
                            entity,
                            plane_under(&self.session.visibility.raised, entity, plane),
                            WELD_TOLERANCE,
                        ),
                    })
            });
            let all_sources = needs_scene_sources.then(|| {
                source_scan_count += 1;
                self.boundary_sources_on_plane(plane, WELD_TOLERANCE)
            });
            let clip_bounds = all_sources.as_ref().and_then(|sources| {
                let segments = sources.values().flat_map(|source| &source.segments);
                segments_bounds(segments, WELD_TOLERANCE)
            });
            for (handle, mut hatch, seeds) in candidates {
                let mut modified = false;
                let mut association_changed = false;
                for (index, path) in hatch.paths.iter_mut().enumerate() {
                    if !path
                        .boundary_handles
                        .iter()
                        .any(|source| changed.contains(source))
                    {
                        continue;
                    }
                    // An erased source leaves the path as it is, no longer
                    // associative: the remaining sources alone would bound
                    // a different region.
                    if path
                        .boundary_handles
                        .iter()
                        .any(|source| self.session.document.get_entity(*source).is_none())
                    {
                        path.boundary_handles.clear();
                        path.flags.set_external(false);
                        association_changed = true;
                        modified = true;
                        continue;
                    }
                    if let Some((_, edges)) = self.refedit_polyline_boundary(
                        &path.boundary_handles,
                        hatch.normal,
                        hatch.elevation,
                    ) {
                        path.flags.set_polyline(matches!(
                            edges.as_slice(),
                            [document::entities::BoundaryEdge::Polyline(_)]
                        ));
                        path.edges = edges;
                        modified = true;
                        continue;
                    }
                    let sources: rustc_hash::FxHashMap<_, _> = path
                        .boundary_handles
                        .iter()
                        .filter_map(|source| {
                            // Associative boundaries are explicit document references.
                            // During a grip drag their display wire can be preview-hidden,
                            // so prefer the live entity geometry over the resident wire cache.
                            let geometry = self
                                .session.document
                                .get_entity(*source)
                                .and_then(|entity| {
                                    live_boundary_source(
                                        entity,
                                        &self.session.document,
                                        plane_under(&self.session.visibility.raised, entity, plane),
                                        WELD_TOLERANCE,
                                        clip_bounds,
                                    )
                                })
                                .or_else(|| {
                                    all_sources
                                        .as_ref()
                                        .and_then(|sources| sources.get(source).cloned())
                                });

                            geometry.map(|geometry| (*source, geometry))
                        })
                        .collect();
                    let segments: Vec<_> = sources
                        .values()
                        .flat_map(|source| source.segments.iter().copied())
                        .collect();
                    let faces = bounded_faces(&segments, Tolerance::new(WELD_TOLERANCE));
                    let Some(face) = matching_face(&faces, seeds.get(index).copied().flatten())
                    else {
                        continue;
                    };
                    let exterior = [path.flags.is_outermost()];
                    if let Some(exact) = exact_hatch_paths(
                        std::slice::from_ref(face),
                        &exterior,
                        &sources,
                        WELD_TOLERANCE,
                    )
                    .into_iter()
                    .next()
                    {
                        path.edges = exact.edges;
                        // The re-derivation replaces the loop contents with
                        // plain Line/arc edges, while a DWG-imported path
                        // still carries the POLYLINE format flag next to
                        // them. The DWG writer follows the flag: finding no
                        // polyline edge in the path, it writes an empty
                        // polyline loop and the fill is silently lost on the
                        // next save. Mirror the new-hatch rule — fold the
                        // plain edges into one closed polyline edge when they
                        // represent a loop (the shape the imported path
                        // carried) and mark the format bit exactly from the
                        // contents otherwise.
                        if !path.edges.is_empty() {
                            if let Some(edges) = polyline_form(&path.edges) {
                                path.edges = edges;
                                path.flags.set_polyline(true);
                            } else {
                                path.flags.set_polyline(false);
                            }
                        }
                    }
                    modified = true;
                }
                hatch.is_associative = hatch
                    .paths
                    .iter()
                    .any(|path| !path.boundary_handles.is_empty());
                if !modified {
                    continue;
                }
                if association_changed {
                    self.caches.associative_hatch_source_cache.borrow_mut().take();
                }
                if self.session.is_recording_undo() {
                    let before = self.session.document.get_entity_arc(handle);
                    self.record_undo_before(handle, before);
                }
                if let Some(slot) = self.session.document.get_entity_mut(handle) {
                    *slot = EntityType::Hatch(hatch);
                    self.refresh_fill_model(handle);
                    refreshed.push((handle, ChangeKind::Modified));
                }
            }
        }
        let refresh_ms = crate::perf::elapsed_ms(refresh_started);
        if perf_refresh && refresh_ms >= 1.0 {
            crate::perf_record!(
                "[perf] hatch-associative-refresh total={refresh_ms:.1}ms changed_sources={} candidate_hatches={candidate_count} planes={plane_group_count} source_scans={source_scan_count} refreshed={}",
                changed.len(),
                refreshed.len(),
            );
        }
        refreshed
    }

    /// Keep the boundary sources drawn in the current view. HATCH, GRADIENT
    /// and BOUNDARY find regions among what is on screen; an object off the
    /// view, or on a layer that is off or frozen (never drawn), takes no part
    /// (#2126). A model view seen through a layout viewport keeps its
    /// off-screen objects but still drops hidden layers (#2342).
    pub fn retain_sources_on_screen(
        &self,
        sources: &mut rustc_hash::FxHashMap<Handle, BoundarySource>,
        plane: WorkingPlane,
    ) {
        let shown = |handle: &Handle| {
            self.session.document.get_entity(*handle).is_none_or(|entity| {
                self.session.document
                    .layers
                    .get(&entity.common().layer)
                    .is_none_or(|layer| !layer.is_off() && !layer.is_frozen())
            })
        };
        sources.retain(|handle, _| shown(handle));
        let Some(corners) = self.view_corners_on_plane(plane) else {
            return;
        };
        let corners = corners.map(|corner| plane.to_local(corner));
        let (min_x, max_x) = corners
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), c| {
                (lo.min(c.x), hi.max(c.x))
            });
        let (min_y, max_y) = corners
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), c| {
                (lo.min(c.y), hi.max(c.y))
            });
        let on_screen = |line: &Line| {
            line.start[0].max(line.end[0]) >= min_x
                && line.start[0].min(line.end[0]) <= max_x
                && line.start[1].max(line.end[1]) >= min_y
                && line.start[1].min(line.end[1]) <= max_y
        };
        sources.retain(|_, source| source.segments.iter().any(on_screen));
    }

    /// The world points where the view's corners meet `plane`, for a view
    /// drawn straight in the window (not through a layout viewport). `None`
    /// when the view has no size yet or a corner misses the plane.
    fn view_corners_on_plane(&self, plane: WorkingPlane) -> Option<[glam::DVec3; 4]> {
        if self.session.active_viewport.is_some() {
            return None;
        }
        let (width, height) = self.selection.borrow().view.vp_size;
        if !(width > 1.0 && height > 1.0) {
            return None;
        }
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width,
            height,
        };
        let camera = self.view_state.camera.borrow();
        let corners = [(0.0, 0.0), (width, 0.0), (width, height), (0.0, height)].map(|(x, y)| {
            camera.unproject_on_plane(
                iced::Point::new(x, y),
                bounds,
                plane.z.as_vec3(),
                plane.origin,
            )
        });
        corners.iter().all(|corner| corner.is_finite()).then_some(corners)
    }

    /// The view's region on the plane is the quad of its corners; its world
    /// XY box holds every point of the plane that is on screen.
    fn view_box_on_plane(&self, plane: WorkingPlane) -> Option<[f64; 4]> {
        self.view_corners_on_plane(plane).map(|corners| {
            corners.iter().fold(
                [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
                |[x0, y0, x1, y1], c| [x0.min(c.x), y0.min(c.y), x1.max(c.x), y1.max(c.y)],
            )
        })
    }

    /// `boundary_sources_on_plane` for what the view shows, as HATCH,
    /// GRADIENT and BOUNDARY pick among. Objects whose box misses the view
    /// are left out before their geometry is clipped and their curves
    /// rebuilt, so the cost follows the view rather than the drawing (#2756).
    pub fn boundary_sources_on_screen(
        &self,
        plane: WorkingPlane,
        tolerance: f64,
    ) -> rustc_hash::FxHashMap<Handle, BoundarySource> {
        self.boundary_sources_for_screen(plane, tolerance, None)
    }

    pub fn boundary_sources_for_selection(
        &self,
        plane: WorkingPlane,
        tolerance: f64,
        handles: &[Handle],
    ) -> rustc_hash::FxHashMap<Handle, BoundarySource> {
        if handles.is_empty() {
            return Default::default();
        }
        let document = &self.session.document;
        if handles.iter().any(|&handle| matches!(
            document.get_entity(handle),
            Some(EntityType::Ray(_) | EntityType::XLine(_))
        )) {
            // Unbounded curves use the extents of the screen's other sources.
            let mut sources = self.boundary_sources_on_screen(plane, tolerance);
            let wanted: rustc_hash::FxHashSet<_> = handles.iter().copied().collect();
            sources.retain(|handle, _| wanted.contains(handle));
            return sources;
        }
        // Picked objects count wherever they are, on screen or not (#5199).
        let wanted = handles.iter().copied().collect();
        self.boundary_sources_near(plane, tolerance, None, Some(&wanted))
    }

    fn boundary_sources_for_screen(
        &self,
        plane: WorkingPlane,
        tolerance: f64,
        only: Option<&rustc_hash::FxHashSet<Handle>>,
    ) -> rustc_hash::FxHashMap<Handle, BoundarySource> {
        let near = self.view_box_on_plane(plane);
        let mut sources = self.boundary_sources_near(plane, tolerance, near, only);
        self.retain_sources_on_screen(&mut sources, plane);
        sources
    }

    /// Boundary candidates in the active working plane, with exact curves
    /// where the source entity exposes them.
    pub fn boundary_sources_on_plane(
        &self,
        plane: WorkingPlane,
        tolerance: f64,
    ) -> rustc_hash::FxHashMap<Handle, BoundarySource> {
        self.boundary_sources_near(plane, tolerance, None, None)
    }

    /// Boundary candidates whose world XY box meets `near` (all of them for
    /// `None`).
    fn boundary_sources_near(
        &self,
        plane: WorkingPlane,
        tolerance: f64,
        near: Option<[f64; 4]>,
        only: Option<&rustc_hash::FxHashSet<Handle>>,
    ) -> rustc_hash::FxHashMap<Handle, BoundarySource> {
        // A pick among what is on screen drops the hidden layers again at once.
        let hidden_layer_sources = near.is_none() && only.is_none();
        self.with_boundary_wires(near, only, |wires| {
            self.boundary_sources_among(wires, plane, tolerance, hidden_layer_sources)
        })
    }

    /// The planes parallel to `plane` that the drawn objects lie in, the
    /// highest first, each with its height over `plane` and its objects:
    /// among `only`, or among all that the view shows. With a point `at`,
    /// only those whose objects reach around it.
    pub fn boundary_planes(
        &self,
        plane: WorkingPlane,
        tolerance: f64,
        only: Option<&[Handle]>,
        at: Option<[f64; 2]>,
    ) -> Vec<(f64, WorkingPlane, Vec<Handle>)> {
        let only = only.map(|handles| handles.iter().copied().collect::<rustc_hash::FxHashSet<_>>());
        let near = if only.is_some() { None } else { self.view_box_on_plane(plane) };
        let raised = &self.session.visibility.raised;
        // A flat wire's height and box in the plane.
        let mut flat: Vec<(f64, glam::DVec2, glam::DVec2, Handle)> =
            self.with_boundary_wires(near, only.as_ref(), |wires| {
                wires
                    .par_iter()
                    .filter_map(|wire| {
                        let handle = Self::handle_from_wire_name(&wire.name)?;
                        let plane = self
                            .session.document
                            .get_entity(handle)
                            .map_or(plane, |entity| plane_under(raised, entity, plane));
                        let points = || {
                            wire.points.iter().enumerate().filter_map(|(index, high)| {
                                let low = wire.points_low.get(index).unwrap_or([0.0; 3]);
                                let world = glam::DVec3::from_array(std::array::from_fn(|axis| {
                                    high[axis] as f64 + low[axis] as f64
                                }));
                                world.is_finite().then(|| plane.to_local(world))
                            })
                        };
                        let first = points().next()?;
                        let (mut min, mut max) = (first, first);
                        for point in points() {
                            min = min.min(point);
                            max = max.max(point);
                        }
                        (max.z - min.z <= tolerance)
                            .then(|| (min.z, min.truncate(), max.truncate(), handle))
                    })
                    .collect()
            });
        flat.sort_by(|a, b| b.0.total_cmp(&a.0));
        flat.chunk_by(|a, b| a.0 - b.0 <= tolerance)
            .filter(|level| {
                let min = level.iter().map(|wire| wire.1).reduce(glam::DVec2::min);
                let max = level.iter().map(|wire| wire.2).reduce(glam::DVec2::max);
                at.is_none_or(|at| {
                    let at = glam::DVec2::from(at);
                    min.is_some_and(|min| min.cmple(at).all()) && max.is_some_and(|max| max.cmpge(at).all())
                })
            })
            .map(|level| {
                let height = level[0].0;
                let mut plane = plane;
                plane.origin += plane.z.normalize_or(glam::DVec3::Z) * height;
                let mut handles: Vec<_> = level.iter().map(|wire| wire.3).collect();
                handles.sort_unstable();
                handles.dedup();
                (height, plane, handles)
            })
            .collect()
    }

    /// The plane a hatch of `handles` lies in: `plane`, or the one parallel
    /// to it that holds all of them when they enclose an area there.
    pub fn boundary_plane_of(&self, plane: WorkingPlane, handles: &[Handle], gap: f64) -> WorkingPlane {
        if handles.is_empty() {
            return plane;
        }
        match self.boundary_planes(plane, 1.0e-6, Some(handles), None).as_slice() {
            [(height, raised, _)]
                if height.abs() > 1.0e-6
                    && !boundary_faces(
                        &self.boundary_sources_for_selection(*raised, 1.0e-6, handles),
                        gap,
                    )
                    .is_empty() =>
            {
                *raised
            }
            _ => plane,
        }
    }

    /// Calls `f` with the drawn wires of boundary candidates whose world XY
    /// box meets `near` (all of them for `None`).
    fn with_boundary_wires<R>(
        &self,
        near: Option<[f64; 4]>,
        only: Option<&rustc_hash::FxHashSet<Handle>>,
        f: impl FnOnce(&[&WireModel]) -> R,
    ) -> R {
        use crate::scene::model::instance_model::{expand_stub_near_into, expand_stubs};
        let all = if let Some(viewport) = self.session.active_viewport {
            self.model_wires_for_viewport_arc(viewport, 0.0)
        } else if self.session.current_layout == "Model" {
            let camera = self.view_state.camera.borrow().clone();
            self.model_tile_wires_arc(0, &camera, 1.0, 1.0)
        } else {
            self.paper_sheet_wires_arc()
        };
        let wanted = |wire: &WireModel| only.is_none_or(|handles| {
            Self::handle_from_wire_name(&wire.name).is_some_and(|handle| handles.contains(&handle))
        });
        let WireSet { wires: all, points } = all;
        let points: Vec<WireModel> = match (only, near) {
            (Some(handles), near) => {
                let shown = near.map(|near| {
                    let reach = points.stored_reach();
                    [near[0] - reach, near[1] - reach, near[2] + reach, near[3] + reach]
                });
                handles
                    .iter()
                    .filter_map(|handle| points.row(handle))
                    .filter(|row| {
                        let [x, y, _] = row.location;
                        shown.is_none_or(|r| r[0] <= x && x <= r[2] && r[1] <= y && y <= r[3])
                    })
                    .map(|row| points.wire(row))
                    .collect()
            }
            (None, Some(near)) => points.wires_in(&near, points.stored_reach()),
            (None, None) => points.wires(),
        };
        let expanded;
        let wires: Vec<&WireModel> = match near {
            None => {
                expanded = match only {
                    None => expand_stubs(&all),
                    Some(_) => {
                        let selected: Vec<_> = all.iter().filter(|wire| wanted(wire)).cloned().collect();
                        std::borrow::Cow::Owned(expand_stubs(&selected).into_owned())
                    }
                };
                expanded.iter().chain(&points).collect()
            }
            Some(near) => {
                let meets = |aabb: [f32; 4]| {
                    !aabb.iter().all(|v| v.is_finite())
                        || (aabb[0] as f64 <= near[2]
                            && aabb[2] as f64 >= near[0]
                            && aabb[1] as f64 <= near[3]
                            && aabb[3] as f64 >= near[1])
                };
                let mut copies = Vec::new();
                for wire in all.iter().filter(|wire| wire.stub().is_some() && wanted(wire)) {
                    expand_stub_near_into(wire, Some(near), &mut copies);
                }
                expanded = std::borrow::Cow::Owned(copies);
                all.iter()
                    .filter(|wire| wire.stub().is_none() && wanted(wire) && meets(wire.aabb))
                    .chain(expanded.iter())
                    .chain(&points)
                    .collect()
            }
        };
        f(&wires)
    }

    fn boundary_sources_among(
        &self,
        wires: &[&WireModel],
        plane: WorkingPlane,
        tolerance: f64,
        hidden_layer_sources: bool,
    ) -> rustc_hash::FxHashMap<Handle, BoundarySource> {
        let raised = &self.session.visibility.raised;
        let wire_started = crate::perf::enabled().then(iced::time::Instant::now);
        // Clip in parallel, merge per handle in order. `filter_map` + `collect`
        // also exist on the sequential wasm32 shim; `fold`/`reduce` do not.
        let clipped: Vec<_> = wires
            .par_iter()
            .filter_map(|wire| {
                let handle = Self::handle_from_wire_name(&wire.name)?;
                let plane = self
                    .session.document
                    .get_entity(handle)
                    .map_or(plane, |entity| plane_under(raised, entity, plane));
                let segments = wire_segments_on_plane(wire, plane, tolerance);
                (!segments.is_empty()).then_some((handle, segments))
            })
            .collect();
        let mut sources: rustc_hash::FxHashMap<Handle, BoundarySource> =
            rustc_hash::FxHashMap::default();
        for (handle, segments) in clipped {
            sources
                .entry(handle)
                .or_insert_with(|| BoundarySource {
                    segments: Vec::new(),
                    curves: Vec::new(),
                })
                .segments
                .extend(segments);
        }
        let wire_ms = crate::perf::elapsed_ms(wire_started);
        // Objects on a layer that is turned off (not frozen) stay sources, so
        // an associative hatch keeps a boundary whose layer was switched off.
        // They draw no wire, so they come from the document. A pick in HATCH
        // or BOUNDARY drops them again (`retain_sources_on_screen`).
        let space = if self.session.active_viewport.is_some() || self.session.current_layout == "Model" {
            self.content_render_block_handle()
        } else {
            self.current_layout_block_handle()
        };
        for entity in self.session.document.entities().filter(|_| hidden_layer_sources) {
            let common = entity.common();
            if common.owner_handle != space || sources.contains_key(&common.handle) {
                continue;
            }
            let hidden = self
                .session.document
                .layers
                .get(&common.layer)
                .is_some_and(|layer| layer.is_off() && !layer.is_frozen());
            if !hidden {
                continue;
            }
            let plane = plane_under(raised, entity, plane);
            if let Some(source) = entity_boundary_source_on_plane(entity, plane, tolerance, None) {
                sources.insert(common.handle, source);
            }
        }
        // Finite extents of the wire geometry, so rays and infinite
        // construction lines clip to something real instead of tessellating
        // to a unit stub (see `live_segments_for_curves`).
        let curves_started = crate::perf::enabled().then(iced::time::Instant::now);
        let bounds = segments_bounds(
            sources.values().flat_map(|source| &source.segments),
            tolerance,
        );
        let mut curve_count = 0usize;
        for (&handle, source) in &mut sources {
            let curves = self
                .session.document
                .get_entity(handle)
                .map(|entity| entity_curves_on_plane(entity, plane_under(raised, entity, plane), tolerance))
                .unwrap_or_default();
            curve_count += curves.len();

            // Associative hatch regeneration must use the entity's live geometry,
            // not a potentially one-frame-old display wire. Grip edits and STRETCH
            // mutate the document before the resident wire cache catches up.
            let live_segments = live_segments_for_curves(&curves, bounds, tolerance);

            if !live_segments.is_empty() {
                source.segments = live_segments;
                source.curves = curves;
            } else {
                // Fallback for entity types that do not expose usable native curves:
                // retain the existing display-wire geometry.
                source.curves = curves;
                source.curves.retain(|curve| {
                    source.segments.iter().any(|segment| {
                        distance_to(curve, segment.start).max(distance_to(curve, segment.end))
                            <= tolerance * 4.0
                    })
                });
            }
        }
        let curves_ms = crate::perf::elapsed_ms(curves_started);
        if crate::perf::enabled() && (wire_ms >= 1.0 || curves_ms >= 1.0) {
            crate::perf_record!(
                "[perf] hatch-boundary-source wires={} sources={} curves={} parallel-wire-pass={wire_ms:.1}ms live-curves-and-bounds={curves_ms:.1}ms",
                wires.len(),
                sources.len(),
                curve_count,
            );
        }
        sources
    }
}

/// Clip an unbounded curve (ray when `forward_only`, infinite line
/// otherwise) to a finite bounding box, so it can participate in face
/// detection. Returns `None` when the direction is degenerate, when the
/// curve misses the box, or when the clipped piece is shorter than
/// `tolerance` and could never close a face on its own.
fn clip_unbounded_to_bounds(
    base: [f64; 2],
    direction: [f64; 2],
    forward_only: bool,
    min: [f64; 2],
    max: [f64; 2],
    tolerance: f64,
) -> Option<Line> {
    let (dx, dy) = (direction[0], direction[1]);
    if dx == 0.0 && dy == 0.0 {
        return None;
    }
    // Liang-Barsky: narrow the parameter interval per axis.
    let mut entered = f64::NEG_INFINITY;
    let mut exited = f64::INFINITY;
    for axis in 0..2 {
        let (base, delta, low, high) = (base[axis], direction[axis], min[axis], max[axis]);
        if delta.abs() <= f64::EPSILON {
            if base < low || base > high {
                return None;
            }
        } else {
            let (mut near, mut far) = ((low - base) / delta, (high - base) / delta);
            if near > far {
                std::mem::swap(&mut near, &mut far);
            }
            entered = entered.max(near);
            exited = exited.min(far);
            if entered > exited {
                return None;
            }
        }
    }
    if forward_only {
        entered = entered.max(0.0);
    }
    if !(entered <= exited) || !entered.is_finite() || !exited.is_finite() {
        return None;
    }
    let start = [base[0] + entered * dx, base[1] + entered * dy];
    let end = [base[0] + exited * dx, base[1] + exited * dy];
    let length = (end[0] - start[0]).hypot(end[1] - start[1]);
    (length > tolerance).then_some(Line { start, end })
}

fn hatch_path_geometry(path: &document::entities::BoundaryPath) -> (Vec<[f64; 2]>, Vec<f64>) {
    let edges: Vec<_> = path
        .edges
        .iter()
        .filter_map(crate::entities::hatch::edge_curve)
        .map(|curve| curve.tessellate_angle(ocs_geom::tessellation::DEFAULT_ANGLE))
        .collect();
    super::entity::chain_path_edges_with_directions(edges)
}

pub fn hatch_path_ring(path: &document::entities::BoundaryPath) -> Option<Vec<[f64; 2]>> {
    let (ring, _) = hatch_path_geometry(path);
    (ring.len() >= 3).then_some(ring)
}

pub fn hatch_boundary_rings(hatch: &document::entities::Hatch) -> Vec<Vec<[f64; 2]>> {
    hatch.paths.iter().filter_map(hatch_path_ring).collect()
}

pub fn separated_hatch_path_groups(
    hatch: &document::entities::Hatch,
) -> Vec<Vec<document::entities::BoundaryPath>> {
    let Some(items): Option<Vec<_>> = hatch
        .paths
        .iter()
        .map(|path| hatch_path_ring(path).map(|ring| (path, ring)))
        .collect()
    else {
        return Vec::new();
    };
    let rings: Vec<_> = items.iter().map(|(_, ring)| ring.clone()).collect();
    let depths = ring_nesting_depths(&rings);
    let outer_indices: Vec<_> = depths
        .iter()
        .enumerate()
        .filter_map(|(index, depth)| (*depth == 0).then_some(index))
        .collect();
    let mut groups: Vec<_> = outer_indices
        .iter()
        .map(|index| vec![items[*index].0.clone()])
        .collect();
    for (index, (path, ring)) in items.iter().enumerate() {
        if depths.get(index) == Some(&0) {
            continue;
        }
        let Some(seed) = ring.first().copied() else {
            continue;
        };
        let owner = outer_indices
            .iter()
            .enumerate()
            .filter(|(_, outer)| {
                contains(
                    &face_curves(&rings[**outer]),
                    seed,
                    Tolerance::new(WELD_TOLERANCE),
                )
            })
            .min_by(|(_, left), (_, right)| {
                signed_area(&rings[**left])
                    .abs()
                    .total_cmp(&signed_area(&rings[**right]).abs())
            })
            .map(|(group, _)| group);
        if let Some(owner) = owner {
            groups[owner].push((*path).clone());
        } else {
            groups.push(vec![(*path).clone()]);
        }
    }
    groups
}

/// The faces the segments enclose once gaps up to `gap` are bridged.
fn faces_with_gaps(mut segments: Vec<Line>, gap: f64) -> Vec<Vec<[f64; 2]>> {
    let bridges = gap_bridges(&segments, gap, Tolerance::new(WELD_TOLERANCE));
    segments.extend(bridges);
    bounded_faces(&segments, Tolerance::new(WELD_TOLERANCE))
}

/// The faces the segments enclose once gaps up to `gap`, and what rounding
/// left open, are bridged.
fn faces_with_rounding(mut segments: Vec<Line>, gap: f64) -> Vec<Vec<[f64; 2]>> {
    let bridges = rounding_bridges(&segments, ROUNDING_GAP, Tolerance::new(WELD_TOLERANCE));
    segments.extend(bridges);
    faces_with_gaps(segments, gap)
}

/// Every face that selected objects enclose. Only when there is none, corners
/// that rounding left open count as closed.
pub fn selected_faces(segments: Vec<Line>) -> Vec<Vec<[f64; 2]>> {
    let faces = bounded_faces(&segments, Tolerance::new(WELD_TOLERANCE));
    if faces.is_empty() {
        faces_with_rounding(segments, 0.0)
    } else {
        faces
    }
}

/// Every face the sources enclose, treating gaps up to `gap` as closed.
pub fn boundary_faces(
    sources: &rustc_hash::FxHashMap<Handle, BoundarySource>,
    gap: f64,
) -> Vec<Vec<[f64; 2]>> {
    let segments: Vec<_> = sources
        .values()
        .flat_map(|source| source.segments.iter().copied())
        .collect();
    faces_with_gaps(segments, gap)
}

/// The faces a pick at `point` needs, built from the sources near it only.
///
/// The search box starts just past the nearest geometry and doubles until
/// the innermost face holding the point lies inside it. A source that misses
/// the box lies wholly outside it, so it cannot cut that face or sit in it
/// as an island: the result matches `boundary_faces` over every source for
/// this pick, without building the arrangement of the whole drawing (#1869).
///
/// A pick in open space would double the box up to the whole drawing, which
/// can take many seconds, to find nothing. [`OpenSpace`] skips the boxes with
/// a free way out, and the result has no faces when that way leaves the
/// drawing.
///
/// Gaps up to `gap` between loose ends count as closed (`gap_bridges`). When
/// no face holds the point, corners that rounding left open do as well.
pub fn boundary_faces_around(
    sources: &rustc_hash::FxHashMap<Handle, BoundarySource>,
    point: [f64; 2],
    gap: f64,
) -> Vec<Vec<[f64; 2]>> {
    let sources: Vec<&[Line]> = sources
        .values()
        .map(|source| source.segments.as_slice())
        .collect();
    let faces = faces_around(&sources, point, gap);
    let holds = |face: &Vec<[f64; 2]>| {
        contains(&face_curves(face), point, Tolerance::new(WELD_TOLERANCE))
    };
    if faces.iter().any(holds) {
        return faces;
    }
    search_around(&sources, point, gap.max(ROUNDING_GAP), |segments| {
        faces_with_rounding(segments, gap)
    })
}

/// [`boundary_faces_around`], on the segments of each source and without
/// closing what rounding left open.
pub(super) fn faces_around(sources: &[&[Line]], point: [f64; 2], gap: f64) -> Vec<Vec<[f64; 2]>> {
    search_around(sources, point, gap.max(WELD_TOLERANCE), |segments| {
        faces_with_gaps(segments, gap)
    })
}

/// The search of [`boundary_faces_around`]: `faces_of` gives the faces of the
/// segments in a box, and joins none that are further apart than `tolerance`.
fn search_around(
    sources: &[&[Line]],
    point: [f64; 2],
    tolerance: f64,
    faces_of: impl Fn(Vec<Line>) -> Vec<Vec<[f64; 2]>>,
) -> Vec<Vec<[f64; 2]>> {
    let boxes: Vec<([f64; 2], [f64; 2], &[Line])> = sources
        .iter()
        .filter_map(|&segments| {
            segments_bounds(segments, tolerance).map(|(min, max)| (min, max, segments))
        })
        .collect();
    let Some((all_min, all_max)) =
        boxes
            .iter()
            .map(|&(min, max, _)| (min, max))
            .reduce(|(a_min, a_max), (b_min, b_max)| {
                (
                    [a_min[0].min(b_min[0]), a_min[1].min(b_min[1])],
                    [a_max[0].max(b_max[0]), a_max[1].max(b_max[1])],
                )
            })
    else {
        return Vec::new();
    };
    let nearest = boxes
        .iter()
        .flat_map(|&(_, _, segments)| segments)
        .map(|segment| distance_to(&Curve::Line(*segment), point))
        .fold(f64::INFINITY, f64::min);
    let extent = (all_max[0] - all_min[0]).max(all_max[1] - all_min[1]);
    let mut half = (nearest * 2.0).max(extent / 1024.0).max(tolerance * 4.0);
    let mut open = OpenSpace::new(point, (all_min, all_max), tolerance);
    loop {
        let (min, max) = (
            [point[0] - half, point[1] - half],
            [point[0] + half, point[1] + half],
        );
        let covers_all = min[0] <= all_min[0]
            && min[1] <= all_min[1]
            && max[0] >= all_max[0]
            && max[1] >= all_max[1];
        let segments: Vec<Line> = boxes
            .iter()
            .filter(|(lo, hi, _)| {
                lo[0] <= max[0] && hi[0] >= min[0] && lo[1] <= max[1] && hi[1] >= min[1]
            })
            .flat_map(|&(_, _, segments)| segments.iter().copied())
            .collect();
        match open.search(min, max, &segments) {
            Reach::Outside => return Vec::new(),
            Reach::Box if !covers_all => {
                half *= 2.0;
                continue;
            }
            _ => {}
        }
        let faces = faces_of(segments);
        let innermost = faces
            .iter()
            .filter(|face| contains(&face_curves(face), point, Tolerance::new(WELD_TOLERANCE)))
            .min_by(|a, b| signed_area(a).abs().total_cmp(&signed_area(b).abs()));
        let settled = innermost.is_some_and(|face| {
            face.iter().all(|p| {
                p[0] > min[0] + tolerance
                    && p[0] < max[0] - tolerance
                    && p[1] > min[1] + tolerance
                    && p[1] < max[1] - tolerance
            })
        });
        if settled || covers_all {
            return faces;
        }
        half *= 2.0;
    }
}

#[cfg(test)]
mod boundary_xline_tests {
    use super::*;

    fn rect_edge(scene: &mut Scene, start: [f64; 3], end: [f64; 3]) -> document::Handle {
        scene.add_entity(EntityType::Line(document::entities::Line::from_points(
            document::types::Vector3::new(start[0], start[1], start[2]),
            document::types::Vector3::new(end[0], end[1], end[2]),
        )))
    }

    #[test]
    fn hatch_seed_stays_in_a_region_bounded_by_a_clockwise_arc() {
        use document::entities::{BoundaryEdge, BoundaryPath, CircularArcEdge, LineEdge};
        use document::types::Vector2;
        // The part of a 50 x 30 rectangle right of a radius-20 circle at
        // (25, 15), as HATCH stores it: three lines and a clockwise arc.
        let x = 25.0 + 175f64.sqrt();
        let line = |a: [f64; 2], b: [f64; 2]| {
            BoundaryEdge::Line(LineEdge {
                start: Vector2::new(a[0], a[1]),
                end: Vector2::new(b[0], b[1]),
            })
        };
        let angle = (15f64).atan2(x - 25.0);
        let mut path = BoundaryPath::new();
        path.edges = vec![
            line([x, 0.0], [50.0, 0.0]),
            line([50.0, 0.0], [50.0, 30.0]),
            line([50.0, 30.0], [x, 30.0]),
            BoundaryEdge::CircularArc(CircularArcEdge {
                center: Vector2::new(25.0, 15.0),
                radius: 20.0,
                start_angle: std::f64::consts::TAU - angle,
                end_angle: std::f64::consts::TAU + angle,
                counter_clockwise: false,
            }),
        ];
        let [sx, sy] = hatch_path_seed(&path).expect("a seed");
        assert!(sx < 50.0 && (0.0..30.0).contains(&sy));
        assert!(
            (sx - 25.0).hypot(sy - 15.0) > 20.0,
            "seed {sx},{sy} is inside the circle"
        );
    }

    #[test]
    fn xline_splits_rectangle_into_two_faces() {
        let mut scene = Scene::new();
        rect_edge(&mut scene, [0.0, 0.0, 0.0], [10.0, 0.0, 0.0]);
        rect_edge(&mut scene, [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]);
        rect_edge(&mut scene, [10.0, 10.0, 0.0], [0.0, 10.0, 0.0]);
        rect_edge(&mut scene, [0.0, 10.0, 0.0], [0.0, 0.0, 0.0]);
        // Infinite vertical construction line through x=5.
        scene.add_entity(EntityType::XLine(document::entities::XLine::new(
            document::types::Vector3::new(5.0, 0.0, 0.0),
            document::types::Vector3::new(0.0, 1.0, 0.0),
        )));

        let sources = scene
            .boundary_sources_on_plane(crate::entities::transform::WorkingPlane::default(), 1.0e-6);
        let faces = boundary_faces(&sources, 1.0e-6);
        assert_eq!(
            faces.len(),
            2,
            "vertical xline must split the 10x10 rectangle into two faces"
        );
    }

    #[test]
    fn ray_splits_rectangle_into_two_faces() {
        let mut scene = Scene::new();
        rect_edge(&mut scene, [0.0, 0.0, 0.0], [10.0, 0.0, 0.0]);
        rect_edge(&mut scene, [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]);
        rect_edge(&mut scene, [10.0, 10.0, 0.0], [0.0, 10.0, 0.0]);
        rect_edge(&mut scene, [0.0, 10.0, 0.0], [0.0, 0.0, 0.0]);
        // Ray starting below the rectangle, pointing up through x=5.
        scene.add_entity(EntityType::Ray(document::entities::Ray::new(
            document::types::Vector3::new(5.0, -5.0, 0.0),
            document::types::Vector3::new(0.0, 1.0, 0.0),
        )));

        let sources = scene
            .boundary_sources_on_plane(crate::entities::transform::WorkingPlane::default(), 1.0e-6);
        let faces = boundary_faces(&sources, 1.0e-6);
        assert_eq!(
            faces.len(),
            2,
            "upward ray must split the 10x10 rectangle into two faces"
        );
    }

    /// A line on the drawing plane cuts the raised outline in two; an object
    /// drawn at that height, or moved since it was raised, bounds nothing.
    #[test]
    fn an_object_raised_to_show_it_in_3d_still_bounds_on_the_drawing_plane() {
        let faces = |said: Option<f64>, moved: f64| {
            let mut scene = Scene::new();
            let mut outline = document::entities::LwPolyline::new();
            for (x, y) in [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)] {
                outline.add_point(document::types::Vector2::new(x, y));
            }
            outline.is_closed = true;
            outline.elevation = 2.5;
            let outline = scene.add_entity(EntityType::LwPolyline(outline));
            rect_edge(&mut scene, [5.0, -1.0, 0.0], [5.0, 11.0, 0.0]);
            if let Some(by) = said {
                let entity = scene.session.document.get_entity(outline).expect("outline");
                scene.session.visibility.raised.set("map", entity, by);
            }
            if let Some(EntityType::LwPolyline(line)) = scene.session.document.get_entity_mut(outline) {
                line.elevation += moved;
            }
            scene.bump_geometry();
            let plane = crate::entities::transform::WorkingPlane::default();
            let drawn = scene.boundary_sources_on_plane(plane, 1.0e-6);
            let picked = scene.boundary_sources_for_selection(plane, 1.0e-6, &[outline]);
            (boundary_faces(&drawn, 1.0e-6).len(), boundary_faces(&picked, 1.0e-6).len())
        };
        assert_eq!(faces(Some(2.5), 0.0), (2, 1));
        assert_eq!(faces(Some(2.5), 1.0), (0, 0), "moved up since it was raised");
        assert_eq!(faces(Some(1.0), 0.0), (0, 0), "drawn above the plane and raised from there");
        assert_eq!(faces(None, 0.0), (0, 0), "drawn at that height");
        assert_eq!(faces(Some(2.5), -2.5), (2, 1), "back where it was drawn");
    }

    #[test]
    fn xline_source_clips_to_given_bounds() {
        let xline = EntityType::XLine(document::entities::XLine::new(
            document::types::Vector3::new(5.0, 0.0, 0.0),
            document::types::Vector3::new(0.0, 1.0, 0.0),
        ));
        let source = entity_boundary_source_on_plane(
            &xline,
            crate::entities::transform::WorkingPlane::default(),
            1.0e-6,
            Some(([0.0, 0.0], [10.0, 10.0])),
        )
        .expect("xline crossing the box must produce a source");
        assert_eq!(source.segments.len(), 1);
        let segment = &source.segments[0];
        assert!(
            (segment.start[0] - 5.0).abs() < 1e-6,
            "got {:?}",
            segment.start
        );
        assert!(
            (segment.start[1] - 0.0).abs() < 1e-6,
            "got {:?}",
            segment.start
        );
        assert!((segment.end[0] - 5.0).abs() < 1e-6, "got {:?}", segment.end);
        assert!(
            (segment.end[1] - 10.0).abs() < 1e-6,
            "got {:?}",
            segment.end
        );
    }

    #[test]
    fn finite_boundary_curves_skip_scene_scan_but_xlines_require_it() {
        let plane = crate::entities::transform::WorkingPlane::default();
        let line = EntityType::Line(document::entities::Line::from_points(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(10.0, 0.0, 0.0),
        ));
        let xline = EntityType::XLine(document::entities::XLine::new(
            document::types::Vector3::new(5.0, 0.0, 0.0),
            document::types::Vector3::new(0.0, 1.0, 0.0),
        ));

        assert!(!needs_scene_boundary_sources(&line, plane, WELD_TOLERANCE));
        assert!(needs_scene_boundary_sources(&xline, plane, WELD_TOLERANCE));
    }

    #[test]
    fn xline_missing_the_geometry_contributes_no_face() {
        let mut scene = Scene::new();
        rect_edge(&mut scene, [0.0, 0.0, 0.0], [10.0, 0.0, 0.0]);
        rect_edge(&mut scene, [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]);
        rect_edge(&mut scene, [10.0, 10.0, 0.0], [0.0, 10.0, 0.0]);
        rect_edge(&mut scene, [0.0, 10.0, 0.0], [0.0, 0.0, 0.0]);
        // Far-away vertical construction line: never touches the rectangle.
        scene.add_entity(EntityType::XLine(document::entities::XLine::new(
            document::types::Vector3::new(50.0, 0.0, 0.0),
            document::types::Vector3::new(0.0, 1.0, 0.0),
        )));

        let sources = scene
            .boundary_sources_on_plane(crate::entities::transform::WorkingPlane::default(), 1.0e-6);
        let faces = boundary_faces(&sources, 1.0e-6);
        assert_eq!(
            faces.len(),
            1,
            "a distant xline must leave the single rectangle face alone"
        );
    }

    #[test]
    fn faces_around_a_pick_match_the_whole_drawing() {
        // A 12×12 grid of rooms, one holding an island. Every wall runs the
        // full grid, so each search box pulls in walls reaching far beyond it.
        let mut segments = Vec::new();
        for k in 0..=12 {
            let k = k as f64 * 10.0;
            segments.push(Line {
                start: [0.0, k],
                end: [120.0, k],
            });
            segments.push(Line {
                start: [k, 0.0],
                end: [k, 120.0],
            });
        }
        let island = [[53.0, 53.0], [57.0, 53.0], [57.0, 57.0], [53.0, 57.0]];
        for k in 0..4 {
            segments.push(Line {
                start: island[k],
                end: island[(k + 1) % 4],
            });
        }
        let sources: rustc_hash::FxHashMap<_, _> = segments
            .into_iter()
            .enumerate()
            .map(|(k, line)| {
                let source = BoundarySource {
                    segments: vec![line],
                    curves: vec![Curve::Line(line)],
                };
                (Handle::new(k as u64 + 1), source)
            })
            .collect();
        let tolerance = 1.0e-6;
        let innermost = |faces: &[Vec<[f64; 2]>], point: [f64; 2]| {
            let mut found: Vec<_> = faces
                .iter()
                .filter(|face| contains(&face_curves(face), point, Tolerance::new(tolerance)))
                .map(|face| (signed_area(face).abs(), face.clone()))
                .collect();
            found.sort_by(|a, b| a.0.total_cmp(&b.0));
            found.first().map(|(area, _)| *area)
        };
        let islands = |faces: &[Vec<[f64; 2]>]| {
            faces
                .iter()
                .filter(|face| (signed_area(face).abs() - 16.0).abs() < 1e-9)
                .count()
        };
        let all = boundary_faces(&sources, tolerance);
        for point in [
            [51.0, 51.0],
            [55.0, 55.0],
            [5.0, 115.0],
            [119.0, 1.0],
            [200.0, 5.0],
        ] {
            let near = boundary_faces_around(&sources, point, tolerance);
            assert_eq!(innermost(&near, point), innermost(&all, point), "{point:?}");
            assert!(near.len() <= all.len());
        }
        let room = boundary_faces_around(&sources, [51.0, 51.0], tolerance);
        assert_eq!(islands(&room), 1, "the island in the picked room is kept");
        assert!(
            room.len() < all.len() / 4,
            "only the neighbourhood is built"
        );
    }

    #[test]
    fn a_line_into_a_circle_leaves_its_outline_whole() {
        use std::f64::consts::PI;
        let circle = |radius| {
            let mut circle = document::entities::Circle::new();
            circle.radius = radius;
            EntityType::Circle(circle)
        };
        let line = |start: [f64; 2], end: [f64; 2]| {
            EntityType::Line(document::entities::Line::from_points(
                document::types::Vector3::new(start[0], start[1], 0.0),
                document::types::Vector3::new(end[0], end[1], 0.0),
            ))
        };
        let cases = [
            // A line that ends inside, one that starts on the circle, two of them.
            (vec![circle(5.0), line([0.0, 1.0], [0.0, 8.0])], 25.0 * PI),
            (vec![circle(5.0), line([5.0, 0.0], [1.0, 1.0])], 25.0 * PI),
            (
                vec![circle(5.0), line([0.3, 1.0], [0.3, 8.0]), line([-8.0, -3.0], [0.0, -3.0])],
                25.0 * PI,
            ),
            // A line that joins the circle to an island in it.
            (vec![circle(5.0), circle(2.0), line([2.0, 0.0], [5.0, 0.0])], 21.0 * PI),
        ];
        for (index, (entities, expected)) in cases.into_iter().enumerate() {
            let mut scene = Scene::new();
            for entity in entities {
                scene.add_entity(entity);
            }
            let sources = scene.boundary_sources_on_plane(WorkingPlane::default(), 1e-6);
            let faces = boundary_faces_around(&sources, [-3.0, -0.5], 0.0);
            let face = faces
                .into_iter()
                .filter(|face| {
                    contains(&face_curves(face), [-3.0, -0.5], Tolerance::new(WELD_TOLERANCE))
                })
                .min_by(|a, b| signed_area(a).total_cmp(&signed_area(b)))
                .unwrap();
            let rings = [face];
            let picked = |_| HatchLoopSource::Picked;
            let selected = |_| HatchLoopSource::Selected;
            let mut hatch = document::entities::Hatch::new();
            for paths in [
                new_hatch_paths(&rings, picked, &[], &sources, 1e-6),
                new_hatch_paths(&rings, selected, &[], &sources, 1e-6),
            ] {
                assert_eq!(paths.len(), 1, "case {index}");
                hatch.paths = paths;
                let area = hatch.area().unwrap_or(0.0);
                assert!((area - expected).abs() < 1e-6, "case {index}: {area} {:?}", hatch.paths);
            }
            let outline =
                boundary_entities_from_sources(&rings, WorkingPlane::default(), &sources, 1e-6);
            let [EntityType::LwPolyline(polyline)] = outline.as_slice() else {
                panic!("case {index}: {outline:?}");
            };
            // The area between the corners, and that between each arc and its chord.
            let vertices = &polyline.vertices;
            let area = (0..vertices.len())
                .map(|i| {
                    let (a, b) = (&vertices[i], &vertices[(i + 1) % vertices.len()]);
                    let (p, q) = (a.location, b.location);
                    let sweep = 4.0 * a.bulge.atan();
                    let segment = if sweep == 0.0 {
                        0.0
                    } else {
                        let radius = (q.x - p.x).hypot(q.y - p.y) / (2.0 * (sweep / 2.0).sin());
                        radius * radius * (sweep - sweep.sin())
                    };
                    (p.x * q.y - q.x * p.y + segment) / 2.0
                })
                .sum::<f64>()
                .abs();
            assert!((area - expected).abs() < 1e-6, "case {index}: {area} {outline:?}");
        }
    }

    #[test]
    fn a_half_disc_keeps_its_flat_side_from_either_start() {
        use document::entities::{BoundaryEdge, LwPolyline, LwVertex};
        use document::types::Vector2;
        // The flat side ends on the arc, so its ends are on both.
        let arc_first = [([4.0, 0.0], 1.0), ([0.0, 0.0], 0.0)];
        let flat_first = [([0.0, 0.0], 0.0), ([4.0, 0.0], 1.0)];
        for vertices in [arc_first, flat_first] {
            let mut polyline = LwPolyline::new();
            polyline.is_closed = true;
            polyline.vertices = vertices
                .iter()
                .map(|&([x, y], bulge)| {
                    let mut vertex = LwVertex::new(Vector2::new(x, y));
                    vertex.bulge = bulge;
                    vertex
                })
                .collect();
            let mut scene = Scene::new();
            let handle = scene.add_entity(EntityType::LwPolyline(polyline));
            let sources = scene.boundary_sources_on_plane(WorkingPlane::default(), 1e-6);
            assert!(sources.contains_key(&handle));
            let faces = boundary_faces_around(&sources, [2.0, 1.0], 0.0);
            let paths = exact_hatch_paths(&faces, &[true], &sources, 1e-6);
            let [path] = paths.as_slice() else {
                panic!("{vertices:?}: {paths:?}");
            };
            let [lines, arcs] = path.edges.iter().fold([0, 0], |[l, a], edge| match edge {
                BoundaryEdge::Line(_) => [l + 1, a],
                BoundaryEdge::CircularArc(arc) => {
                    let sweep = (arc.end_angle - arc.start_angle).abs();
                    assert!(
                        (sweep - std::f64::consts::PI).abs() < 1e-9,
                        "{vertices:?}: {arc:?}"
                    );
                    [l, a + 1]
                }
                other => panic!("{vertices:?}: {other:?}"),
            });
            assert_eq!([lines, arcs], [1, 1], "{vertices:?}: {:?}", path.edges);
        }
    }

    #[test]
    fn a_line_cuts_a_closed_spline_into_its_two_sides() {
        use document::types::Vector3;
        let mut spline = document::entities::Spline::new();
        spline.degree = 3;
        spline.fit_points = [
            [10.0, 0.0],
            [7.0, 7.0],
            [0.0, 8.0],
            [-7.0, 6.0],
            [-9.0, 0.0],
            [-6.0, -7.0],
            [0.0, -8.0],
            [7.0, -6.0],
        ]
        .map(|[x, y]| Vector3::new(x, y, 0.0))
        .to_vec();
        spline.flags.closed = true;
        spline.flags.periodic = true;
        let mut scene = Scene::new();
        scene.add_entity(EntityType::Spline(Box::new(spline)));
        scene.add_entity(EntityType::Line(document::entities::Line::from_points(
            Vector3::new(0.0, -20.0, 0.0),
            Vector3::new(0.0, 20.0, 0.0),
        )));
        let sources = scene.boundary_sources_on_plane(WorkingPlane::default(), 1e-6);
        let faces = boundary_faces_around(&sources, [5.0, 0.0], 0.0);
        assert_eq!(faces.len(), 2);
        let mut hatch = document::entities::Hatch::new();
        for face in &faces {
            // The spline starts at 10,0: only the right side holds its start.
            hatch.paths =
                exact_hatch_paths(std::slice::from_ref(face), &[true], &sources, 1e-6);
            let [path] = hatch.paths.as_slice() else {
                panic!("{:?}", hatch.paths);
            };
            assert_eq!(path.edges.len(), 2, "{:?}", path.edges);
            let (area, drawn) = (hatch.area().unwrap(), signed_area(face));
            assert!((area - drawn).abs() < 0.2, "{area}, drawn {drawn}");
        }
    }

    #[test]
    fn gap_tolerance_closes_a_corner_gap_that_fits() {
        // A square whose right side stops 0.5 short of the bottom one.
        let corners = [
            [0.0, 0.0],
            [10.0, 0.0],
            [10.0, 0.5],
            [10.0, 10.0],
            [0.0, 10.0],
        ];
        let sources: rustc_hash::FxHashMap<_, _> = [(0, 1), (2, 3), (3, 4), (4, 0)]
            .into_iter()
            .enumerate()
            .map(|(k, (a, b))| {
                let line = Line {
                    start: corners[a],
                    end: corners[b],
                };
                let source = BoundarySource {
                    segments: vec![line],
                    curves: vec![Curve::Line(line)],
                };
                (Handle::new(k as u64 + 1), source)
            })
            .collect();
        assert!(boundary_faces(&sources, 0.0).is_empty());
        assert!(boundary_faces_around(&sources, [5.0, 5.0], 0.4).is_empty());
        let faces = boundary_faces_around(&sources, [5.0, 5.0], 0.6);
        assert_eq!(faces.len(), 1);
        assert!((signed_area(&faces[0]).abs() - 100.0).abs() < 1e-9);
    }

    /// One source for each outline: its points joined in order, and closed
    /// when `closed`.
    fn outlines(
        shapes: impl IntoIterator<Item = (Vec<[f64; 2]>, bool)>,
    ) -> rustc_hash::FxHashMap<Handle, BoundarySource> {
        shapes
            .into_iter()
            .enumerate()
            .map(|(k, (points, closed))| {
                let count = points.len() - usize::from(!closed);
                let segments: Vec<Line> = (0..count)
                    .map(|i| Line {
                        start: points[i],
                        end: points[(i + 1) % points.len()],
                    })
                    .collect();
                let curves = segments.iter().copied().map(Curve::Line).collect();
                (
                    Handle::new(k as u64 + 1),
                    BoundarySource { segments, curves },
                )
            })
            .collect()
    }

    fn square(x: f64, y: f64, size: f64) -> (Vec<[f64; 2]>, bool) {
        let (r, t) = (x + size, y + size);
        (vec![[x, y], [r, y], [r, t], [x, t]], true)
    }

    #[test]
    fn a_pick_in_open_space_builds_no_faces() {
        let mut shapes: Vec<_> = (0..400)
            .map(|k| square((k % 20) as f64 * 10.0, (k / 20) as f64 * 10.0, 7.0))
            .collect();
        // A room open on its right side, around the squares' own size.
        shapes.push((
            vec![
                [230.0, 0.0],
                [300.0, 0.0],
                [300.0, 10.0],
                [230.0, 10.0],
                [230.0, 60.0],
                [300.0, 60.0],
            ],
            false,
        ));
        let sources = outlines(shapes);
        for point in [[98.5, 98.5], [8.5, 103.0], [250.0, 30.0], [-5.0, 400.0]] {
            assert_eq!(
                boundary_faces_around(&sources, point, 0.0),
                Vec::<Vec<[f64; 2]>>::new(),
                "{point:?}"
            );
        }
        for point in [[103.0, 103.0], [250.0, 5.0]] {
            let faces = boundary_faces_around(&sources, point, 0.0);
            let inside = faces
                .iter()
                .any(|face| contains(&face_curves(face), point, Tolerance::new(WELD_TOLERANCE)));
            assert_eq!(inside, point[0] < 200.0, "{point:?}");
        }
    }

    #[test]
    fn a_pick_finds_the_same_area_as_the_whole_drawing() {
        let turned = |x: f64, y: f64, size: f64, turn: f64| {
            let points = (0..4)
                .map(|k| {
                    let (sin, cos) = (turn + k as f64 * std::f64::consts::FRAC_PI_2).sin_cos();
                    [x + size * cos, y + size * sin]
                })
                .collect::<Vec<_>>();
            (points, true)
        };
        // Each corner a gap of 0.3; a narrow channel into a room; overlapping
        // and nested squares; loose lines.
        let shapes = vec![
            (
                vec![
                    [0.0, 0.0],
                    [20.0, 0.0],
                    [20.0, 20.0],
                    [0.0, 20.0],
                    [0.0, 0.3],
                ],
                false,
            ),
            (
                vec![
                    [30.0, 9.95],
                    [30.0, 0.0],
                    [50.0, 0.0],
                    [50.0, 20.0],
                    [30.0, 20.0],
                    [30.0, 10.05],
                ],
                false,
            ),
            (vec![[30.0, 9.95], [22.0, 9.95]], false),
            (vec![[30.0, 10.05], [22.0, 10.05]], false),
            turned(70.0, 10.0, 12.0, 0.4),
            turned(74.0, 12.0, 9.0, 1.1),
            turned(70.0, 10.0, 2.0, 0.2),
            (vec![[-10.0, -10.0], [90.0, 35.0]], false),
            (vec![[10.0, 40.0], [60.0, -8.0]], false),
        ];
        let sources = outlines(shapes);
        let innermost = |faces: &[Vec<[f64; 2]>], point: [f64; 2]| {
            faces
                .iter()
                .filter(|face| contains(&face_curves(face), point, Tolerance::new(WELD_TOLERANCE)))
                .map(|face| signed_area(face).abs())
                .min_by(f64::total_cmp)
        };
        for gap in [0.0, 0.05, 0.2, 0.5] {
            let all = boundary_faces(&sources, gap);
            let mut found = 0;
            for k in 0..900 {
                let point = [
                    -12.0 + (k % 30) as f64 * 3.571,
                    -11.0 + (k / 30) as f64 * 1.713,
                ];
                let near = innermost(&boundary_faces_around(&sources, point, gap), point);
                let expected = innermost(&all, point);
                let same = match (near, expected) {
                    (Some(a), Some(b)) => (a - b).abs() < 1e-6 * b,
                    (a, b) => a == b,
                };
                assert!(same, "gap {gap}, {point:?}: {near:?}, not {expected:?}");
                found += usize::from(expected.is_some());
            }
            assert!(found > 50 && found < 850, "gap {gap}: {found}");
        }
    }
}
