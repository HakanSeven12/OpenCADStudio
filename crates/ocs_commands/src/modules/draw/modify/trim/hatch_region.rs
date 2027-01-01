//! Region-based HATCH trimming. Pattern strokes are display geometry, not
//! independently trimmable lines: partition the stored fill boundary instead.

use document::entities::{BoundaryPath, Hatch, HatchStyleType};
use document::types::Vector2;
use document::{EntityType, Handle};
use glam::DVec3;
use ocs_geom::geom2d::{
    bounded_faces, contains, distance_to, ring_nesting_depths, signed_area, triangulate, Curve,
    Line, Tolerance, XLine,
};
use rustc_hash::FxHashMap;

use crate::command::WorkingPlane;
use crate::scene::model::wire_model::WireModel;
use crate::scene::{
    entity_boundary_source_on_plane, exact_hatch_paths, filled_hatch_paths, hatch_path_ring, live_segments_for_curves,
    BoundarySource,
};

const TOLERANCE: f64 = 1.0e-6;
type Ring = Vec<[f64; 2]>;
type PointKey = [u64; 2];
type EdgeKey = [PointKey; 2];

pub(super) struct HatchTrim {
    pub kept: Hatch,
    removed: Hatch,
}

fn hatch_plane(hatch: &Hatch) -> WorkingPlane {
    let plane = crate::entities::curve::ocs_plane(hatch.normal, hatch.elevation);
    WorkingPlane::new(
        DVec3::from_array(plane.origin),
        DVec3::from_array(plane.x_axis),
        DVec3::from_array(plane.y_axis),
    )
}

fn ring_lines(ring: &[[f64; 2]]) -> Vec<Line> {
    ring.iter()
        .copied()
        .zip(ring.iter().copied().cycle().skip(1))
        .take(ring.len())
        .filter_map(|(start, end)| {
            ((end[0] - start[0]).hypot(end[1] - start[1]) > TOLERANCE)
                .then_some(Line { start, end })
        })
        .collect()
}

fn in_ring(ring: &[[f64; 2]], point: [f64; 2]) -> bool {
    let curves: Vec<_> = ring_lines(ring).into_iter().map(Curve::Line).collect();
    contains(&curves, point, Tolerance::new(TOLERANCE))
}

/// A genuine interior point, also for concave regions and annular cells.
fn interior(ring: &[[f64; 2]], holes: &[Ring]) -> Option<[f64; 2]> {
    let (points, triangles) = triangulate(ring, holes);
    triangles
        .into_iter()
        .map(|triangle| triangle.map(|index| points[index]))
        .max_by(|a, b| signed_area(a).abs().total_cmp(&signed_area(b).abs()))
        .map(|[a, b, c]| [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0])
}

/// Arrangement faces can be disconnected nested rings. Their immediate
/// children bound the holes of each cell, not additional overlapping fill.
fn parents(rings: &[Ring]) -> Vec<Option<usize>> {
    let areas: Vec<_> = rings.iter().map(|ring| signed_area(ring).abs()).collect();
    rings
        .iter()
        .enumerate()
        .map(|(index, ring)| {
            let seed = interior(ring, &[])?;
            (0..rings.len())
                .filter(|&other| {
                    areas[other] > areas[index] + TOLERANCE * TOLERANCE
                        && in_ring(&rings[other], seed)
                })
                .min_by(|&a, &b| areas[a].total_cmp(&areas[b]))
        })
        .collect()
}

fn edge_key(line: Line) -> (EdgeKey, i32) {
    // All arrangement rings share welded graph vertices, so these are exact
    // keys, not a second rounding/welding scheme. Canonicalize signed zero.
    let point_key = |point: [f64; 2]| point.map(|v| if v == 0.0 { 0 } else { v.to_bits() });
    let a = point_key(line.start);
    let b = point_key(line.end);
    if a < b {
        ([a, b], 1)
    } else {
        ([b, a], -1)
    }
}

fn cell_edges(rings: &[Ring], parents: &[Option<usize>], index: usize) -> Vec<(EdgeKey, i32)> {
    let mut edges: Vec<_> = ring_lines(&rings[index])
        .into_iter()
        .map(edge_key)
        .collect();
    for (child, parent) in parents.iter().enumerate() {
        if *parent == Some(index) {
            edges.extend(ring_lines(&rings[child]).into_iter().map(|line| {
                let (key, direction) = edge_key(line);
                (key, -direction)
            }));
        }
    }
    edges
}

fn in_cell(rings: &[Ring], parents: &[Option<usize>], index: usize, point: [f64; 2]) -> bool {
    in_ring(&rings[index], point)
        && !rings
            .iter()
            .enumerate()
            .any(|(child, ring)| parents[child] == Some(index) && in_ring(ring, point))
}

/// Split closed spline seams before exact path reconstruction, which trims
/// open intervals and must not take the complementary reversed interval.
fn open_spline_seams(curves: Vec<Curve>) -> Option<Vec<Curve>> {
    let mut result = Vec::new();
    for curve in curves {
        if let Curve::Nurbs(source) = &curve {
            if source.is_closed() {
                let (start, end) = source.domain();
                let mut breaks = vec![0.0, 0.5, 1.0];
                breaks.extend(
                    source
                        .knots()
                        .iter()
                        .map(|u| (u - start) / (end - start))
                        .filter(|t| *t > 0.0 && *t < 1.0),
                );
                breaks.sort_by(f64::total_cmp);
                breaks.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
                for span in breaks.windows(2) {
                    result.push(Curve::Nurbs(source.trimmed(span[0], span[1])?));
                }
                continue;
            }
        }
        result.push(curve);
    }
    Some(result)
}

fn on_full_round_boundary(curve: &Curve, boundaries: &[Curve]) -> bool {
    let circle = |curve: &Curve| match curve {
        Curve::Circle(circle) => Some((circle.centre, circle.radius, true)),
        Curve::Arc(arc) => Some((
            arc.centre,
            arc.radius,
            arc.sweep() >= std::f64::consts::TAU - 1e-9,
        )),
        _ => None,
    };
    let Some((center, radius, _)) = circle(curve) else {
        return false;
    };
    boundaries.iter().any(|boundary| {
        circle(boundary).is_some_and(|(other, r, full)| {
            full && (center[0] - other[0]).hypot(center[1] - other[1]) <= TOLERANCE
                && (radius - r).abs() <= TOLERANCE
        })
    })
}

fn paths_hatch(
    source: &Hatch,
    rings: &[Ring],
    sources: &FxHashMap<Handle, BoundarySource>,
    seeds: Vec<[f64; 2]>,
) -> Option<Hatch> {
    let depths = ring_nesting_depths(rings);
    let exterior: Vec<_> = depths.iter().map(|depth| depth % 2 == 0).collect();
    let paths = exact_hatch_paths(rings, &exterior, sources, TOLERANCE);
    if paths.len() != rings.len() || paths.is_empty() {
        return None;
    }
    let mut result = source.clone();
    result.paths = paths;
    // The old full outline no longer bounds this hatch. Keeping its reactors
    // would let the next associative refresh silently restore the erased fill.
    result.is_associative = false;
    for path in &mut result.paths {
        path.boundary_handles.clear();
    }
    result.seed_points = seeds
        .into_iter()
        .map(|p| Vector2::new(p[0], p[1]))
        .collect();
    // Retain the island policy unless the new topology needs a policy that
    // can actually express it (e.g. removing a closed circle creates a hole).
    if (source.style == HatchStyleType::Ignore && depths.iter().any(|&depth| depth > 0))
        || (source.style == HatchStyleType::Outer && depths.iter().any(|&depth| depth > 1))
    {
        result.style = HatchStyleType::Normal;
    }
    Some(result)
}

/// The hatch's own boundary and every cutter that reaches into `min..max`,
/// by handle. `None` when a spline among them cannot be split.
fn boundary_sources<'a>(
    hatch: &Hatch,
    boundary: BoundarySource,
    cutters: impl Iterator<Item = &'a EntityType>,
    implied_edges: bool,
    (min, max): ([f64; 2], [f64; 2]),
) -> Option<FxHashMap<Handle, BoundarySource>> {
    let plane = hatch_plane(hatch);
    let mut sources = FxHashMap::default();
    let original_curves = boundary.curves.clone();
    sources.insert(hatch.common.handle, boundary);
    for entity in cutters {
        if entity.common().handle == hatch.common.handle {
            continue;
        }
        let Some(mut source) =
            entity_boundary_source_on_plane(entity, plane, TOLERANCE, Some((min, max)))
        else {
            continue;
        };
        // Differently phased tessellations of a coincident full circle are
        // not cutting edges and must not fabricate thin sliver cells.
        source
            .curves
            .retain(|curve| !on_full_round_boundary(curve, &original_curves));
        if source.curves.is_empty() {
            continue;
        }
        source.curves = open_spline_seams(source.curves)?;
        if implied_edges {
            for curve in &mut source.curves {
                if let Curve::Line(line) = curve {
                    *curve = Curve::XLine(XLine {
                        base: line.start,
                        direction: [line.end[0] - line.start[0], line.end[1] - line.start[1]],
                    });
                }
            }
        }
        source.segments = live_segments_for_curves(&source.curves, Some((min, max)), TOLERANCE);
        source.segments.retain(|line| {
            (0..2).all(|axis| {
                line.start[axis].min(line.end[axis]) <= max[axis]
                    && line.start[axis].max(line.end[axis]) >= min[axis]
            })
        });
        if !source.segments.is_empty() {
            sources.insert(entity.common().handle, source);
        }
    }
    Some(sources)
}

/// A cell of the partitioned hatch: its ring's index, a point inside it, and
/// its directed edges.
type Cell = (usize, [f64; 2], Vec<(EdgeKey, i32)>);

/// `None` unless each cell of the original boundary is still covered by the
/// partition exactly when it is filled.
fn check_occupancy(
    original: &[Ring],
    rings: &[Ring],
    parents: &[Option<usize>],
    cells: &[Cell],
    filled: &dyn Fn([f64; 2]) -> bool,
) -> Option<()> {
    let original_parents = self::parents(original);
    for (index, ring) in original.iter().enumerate() {
        let holes: Vec<_> = original
            .iter()
            .enumerate()
            .filter(|(child, _)| original_parents[*child] == Some(index))
            .map(|(_, ring)| ring.clone())
            .collect();
        let probe = interior(ring, &holes)?;
        // A ring-only seed can land in its hole and miss the loss of a tiny
        // annular component. Probe each original cell minus its direct holes,
        // and reject cells too narrow for an unambiguous interior probe.
        if std::iter::once(ring)
            .chain(holes.iter())
            .flat_map(|ring| ring_lines(ring))
            .any(|line| distance_to(&Curve::Line(line), probe) <= TOLERANCE)
        {
            return None;
        }
        let occupied = cells
            .iter()
            .any(|(index, _, _)| in_cell(rings, parents, *index, probe));
        if occupied != filled(probe) {
            return None;
        }
    }
    Some(())
}

/// The outline around every cell except the clicked one (an index past the
/// last leaves none out), and a point inside
/// each of them.
fn surviving_outline(cells: &[Cell], clicked: usize) -> (Vec<Line>, Vec<[f64; 2]>) {
    // Union surviving cells by cancelling shared half-edges before tracing
    // their outline. This preserves holes/islands without overlapping paths
    // or artificial internal boundaries in the resulting HATCH.
    let mut outline = FxHashMap::<EdgeKey, i32>::default();
    let mut seeds = Vec::new();
    for (index, (_, seed, edges)) in cells.iter().enumerate() {
        if index == clicked {
            continue;
        }
        seeds.push(*seed);
        for &(key, direction) in edges {
            *outline.entry(key).or_default() += direction;
        }
    }
    let segments: Vec<_> = outline
        .into_iter()
        .filter(|(_, count)| *count != 0)
        .map(|(key, _)| Line {
            start: key[0].map(f64::from_bits),
            end: key[1].map(f64::from_bits),
        })
        .collect();
    (segments, seeds)
}

/// Remove the clicked *filled cell*, never a pattern stroke or a whole hatch
/// with no usable cutting boundary. All calculations and stored paths use the
/// hatch OCS; cutters must lie in that same plane.
pub(super) fn trim<'a>(
    hatch: &Hatch,
    cutters: impl Iterator<Item = &'a EntityType>,
    point: DVec3,
    implied_edges: bool,
) -> Option<HatchTrim> {
    let plane = hatch_plane(hatch);
    let point = plane.to_local(point);
    if !point.is_finite() || hatch.is_mpolygon {
        return None;
    }
    let point = [point.x, point.y];
    let paths: Vec<_> = hatch
        .paths
        .iter()
        .filter(|path| path.flags.bits() & 8 == 0)
        .collect();
    let original: Vec<_> = paths
        .iter()
        .map(|path| hatch_path_ring(path))
        .collect::<Option<_>>()?;
    let depths = ring_nesting_depths(&original);
    let active = |index: usize| match hatch.style {
        HatchStyleType::Normal => true,
        HatchStyleType::Outer => depths[index] <= 1,
        HatchStyleType::Ignore => depths[index] == 0,
    };
    let original: Vec<_> = original
        .iter()
        .enumerate()
        .filter(|(i, _)| active(*i))
        .map(|(_, ring)| ring.clone())
        .collect();
    let filled = |point| original.iter().filter(|ring| in_ring(ring, point)).count() % 2 == 1;
    if !filled(point) {
        return None;
    }
    let segments: Vec<_> = original.iter().flat_map(|ring| ring_lines(ring)).collect();
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for line in &segments {
        for p in [line.start, line.end] {
            for axis in 0..2 {
                min[axis] = min[axis].min(p[axis] - TOLERANCE);
                max[axis] = max[axis].max(p[axis] + TOLERANCE);
            }
        }
    }
    let mut curves = Vec::new();
    for (_, path) in paths.iter().enumerate().filter(|(i, _)| active(*i)) {
        for edge in &path.edges {
            let curve = crate::entities::hatch::edge_curve(edge)?;
            let pieces = curve.segments();
            if pieces.is_empty() {
                curves.push(curve);
            } else {
                curves.extend(pieces);
            }
        }
    }
    let boundary = BoundarySource {
        segments,
        curves: open_spline_seams(curves)?,
    };
    let sources = boundary_sources(hatch, boundary, cutters, implied_edges, (min, max))?;
    if sources.len() < 2 {
        return None;
    }
    // A boundary pick is ambiguous: it must not arbitrarily erase either side.
    let segments: Vec<_> = sources
        .values()
        .flat_map(|source| source.segments.iter().copied())
        .collect();
    if segments
        .iter()
        .any(|line| distance_to(&Curve::Line(*line), point) <= TOLERANCE)
    {
        return None;
    }
    let rings = bounded_faces(&segments, Tolerance::new(TOLERANCE));
    let parents = parents(&rings);
    let mut cells = Vec::new();
    for (index, ring) in rings.iter().enumerate() {
        let holes: Vec<_> = rings
            .iter()
            .enumerate()
            .filter(|(i, _)| parents[*i] == Some(index))
            .map(|(_, ring)| ring.clone())
            .collect();
        let seed = interior(ring, &holes)?;
        if filled(seed) {
            cells.push((index, seed, cell_edges(&rings, &parents, index)));
        }
    }
    // Refuse rather than silently drop a tiny disconnected component/hole
    // below the arrangement's area floor. Check original occupancy first.
    check_occupancy(&original, &rings, &parents, &cells, &filled)?;
    let clicked = cells
        .iter()
        .position(|(index, _, _)| in_cell(&rings, &parents, *index, point))?;
    let clicked_edges: FxHashMap<_, _> = cells[clicked].2.iter().copied().collect();
    if !cells.iter().enumerate().any(|(index, (_, _, edges))| {
        index != clicked && edges.iter().any(|(key, _)| clicked_edges.contains_key(key))
    }) {
        return None;
    }
    let (segments, seeds) = surviving_outline(&cells, clicked);
    let kept_rings = bounded_faces(&segments, Tolerance::new(TOLERANCE));
    let kept = paths_hatch(hatch, &kept_rings, &sources, seeds)?;
    let removed_index = cells[clicked].0;
    let mut removed_rings = vec![rings[removed_index].clone()];
    removed_rings.extend(
        rings
            .iter()
            .enumerate()
            .filter(|(i, _)| parents[*i] == Some(removed_index))
            .map(|(_, ring)| ring.clone()),
    );
    let mut removed = paths_hatch(hatch, &removed_rings, &sources, vec![cells[clicked].1])?;
    removed.style = HatchStyleType::Normal;
    // Equal areas do not prove that reconstruction kept the correct side.
    let occupied = |hatch: &Hatch, point| {
        hatch
            .paths
            .iter()
            .filter_map(hatch_path_ring)
            .filter(|ring| in_ring(ring, point))
            .count()
            % 2
            == 1
    };
    if occupied(&kept, point)
        || !occupied(&removed, point)
        || cells
            .iter()
            .enumerate()
            .any(|(index, (_, seed, _))| index != clicked && !occupied(&kept, *seed))
        || crate::entities::hatch::boundary_area(&kept) <= TOLERANCE * TOLERANCE
        || crate::entities::hatch::boundary_area(&removed) <= TOLERANCE * TOLERANCE
    {
        return None;
    }
    Some(HatchTrim { kept, removed })
}

impl HatchTrim {
    pub(super) fn preview_wires(&self) -> Vec<WireModel> {
        let plane = hatch_plane(&self.kept);
        let mut wires = Vec::new();
        // The region the pick removes, ringed by the removal halo; the kept
        // region keeps its look.
        for (kind, hatch, color) in [("rm", &self.removed, super::TRIM_REMOVE_GRAY)] {
            for (index, path) in hatch.paths.iter().enumerate() {
                let Some(mut ring) = hatch_path_ring(path) else {
                    continue;
                };
                if let Some(first) = ring.first().copied() {
                    ring.push(first);
                }
                let points = ring
                    .into_iter()
                    .map(|p| {
                        plane
                            .to_world(DVec3::new(p[0], p[1], 0.0))
                            .as_vec3()
                            .to_array()
                    })
                    .collect();
                wires.push(WireModel::solid(
                    format!("trim_hatch_{kind}_{index}"),
                    points,
                    color,
                    false,
                ));
            }
        }
        wires
    }
}

/// Why hatches stay apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeError {
    /// They do not lie in one plane.
    Plane,
    /// Their outline cannot be worked out.
    Outline,
}

/// The fill of one hatch to merge, in the plane of the hatches.
struct Fill {
    paths: Vec<BoundaryPath>,
    rings: Vec<Ring>,
    /// The exact edges of each loop.
    curves: Vec<Vec<Curve>>,
    min: [f64; 2],
    max: [f64; 2],
}

impl Fill {
    fn of(hatch: &Hatch) -> Option<Self> {
        let paths = filled_hatch_paths(hatch);
        let rings: Vec<Ring> = paths.iter().map(hatch_path_ring).collect::<Option<_>>()?;
        if rings.is_empty() {
            return None;
        }
        let mut curves = Vec::new();
        for path in &paths {
            let mut edges = Vec::new();
            for edge in &path.edges {
                let curve = crate::entities::hatch::edge_curve(edge)?;
                let pieces = curve.segments();
                if pieces.is_empty() {
                    edges.push(curve);
                } else {
                    edges.extend(pieces);
                }
            }
            curves.push(open_spline_seams(edges)?);
        }
        let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for point in rings.iter().flatten() {
            for axis in 0..2 {
                min[axis] = min[axis].min(point[axis]);
                max[axis] = max[axis].max(point[axis]);
            }
        }
        Some(Self { paths, rings, curves, min, max })
    }

    /// Whether the boxes of the two meet.
    fn near(&self, other: &Self) -> bool {
        (0..2).all(|axis| {
            self.min[axis] <= other.max[axis] + TOLERANCE
                && other.min[axis] <= self.max[axis] + TOLERANCE
        })
    }

    /// By the exact edges: two hatches along one arc may cut it into other
    /// chords, and what lies between the chords belongs to one of them.
    fn holds(&self, point: [f64; 2]) -> bool {
        (0..2).all(|axis| (self.min[axis]..=self.max[axis]).contains(&point[axis]))
            && self
                .curves
                .iter()
                .filter(|edges| contains(edges, point, Tolerance::new(TOLERANCE)))
                .count()
                % 2
                == 1
    }
}

/// One hatch over the areas of all `hatches`, with everything else of the
/// first. Areas that touch or overlap become one area with one outline; areas
/// apart keep their own boundaries, and the objects they follow.
// ponytail: cells are matched against each other one by one; hatches with
// thousands of loops in overlapping boxes need a grid here.
pub fn merge_hatches(hatches: &[&Hatch]) -> Result<Hatch, MergeError> {
    let (first, rest) = hatches.split_first().ok_or(MergeError::Outline)?;
    let normal = |hatch: &Hatch| DVec3::new(hatch.normal.x, hatch.normal.y, hatch.normal.z);
    if rest.iter().any(|hatch| {
        (normal(hatch) - normal(first)).length() > 1e-9
            || (hatch.elevation - first.elevation).abs() > TOLERANCE
    }) {
        return Err(MergeError::Plane);
    }
    if hatches.iter().any(|hatch| hatch.is_mpolygon) {
        return Err(MergeError::Outline);
    }
    let fills: Vec<Fill> =
        hatches.iter().map(|hatch| Fill::of(hatch)).collect::<Option<_>>().ok_or(MergeError::Outline)?;
    let apart = fills
        .iter()
        .enumerate()
        .all(|(index, fill)| fills[..index].iter().all(|other| !fill.near(other)));
    let merged = if apart {
        side_by_side(hatches, &fills)
    } else {
        united(hatches, &fills).ok_or(MergeError::Outline)?
    };
    Ok(merged)
}

/// The boxes around texts, which a hatch leaves clear.
fn text_boxes(hatch: &Hatch) -> impl Iterator<Item = BoundaryPath> + '_ {
    hatch.paths.iter().filter(|path| path.flags.bits() & 8 != 0).cloned()
}

/// The boundaries of every hatch in one, as they are.
fn side_by_side(hatches: &[&Hatch], fills: &[Fill]) -> Hatch {
    use document::entities::BoundaryPathFlags;
    let mut merged = hatches[0].clone();
    merged.is_associative = hatches.iter().all(|hatch| hatch.is_associative);
    merged.seed_points = hatches.iter().flat_map(|hatch| hatch.seed_points.iter().copied()).collect();
    merged.paths = hatches.iter().flat_map(|hatch| hatch.paths.iter().cloned()).collect();
    let filled: usize = fills.iter().map(|fill| fill.paths.len()).sum();
    if hatches.iter().any(|hatch| hatch.style != merged.style)
        || filled_hatch_paths(&merged).len() != filled
    {
        // No one style reads all the loops as their own hatches do: keep the
        // loops that bound the fill, each marked to be read.
        merged.style = HatchStyleType::Normal;
        merged.paths = fills.iter().flat_map(|fill| fill.paths.iter().cloned()).collect();
        for path in &mut merged.paths {
            let bits = path.flags.bits() | BoundaryPathFlags::DERIVED.bits();
            path.flags = BoundaryPathFlags::from_bits(bits);
        }
        merged.paths.extend(hatches.iter().flat_map(|hatch| text_boxes(hatch)));
    }
    if !merged.is_associative {
        for path in &mut merged.paths {
            path.boundary_handles.clear();
        }
    }
    merged
}

/// The union of fills that may touch or overlap.
fn united(hatches: &[&Hatch], fills: &[Fill]) -> Option<Hatch> {
    let sources: FxHashMap<Handle, BoundarySource> = fills
        .iter()
        .enumerate()
        .map(|(index, fill)| {
            let segments = fill.rings.iter().flat_map(|ring| ring_lines(ring)).collect();
            let curves = fill.curves.iter().flatten().cloned().collect();
            (Handle::new(index as u64 + 1), BoundarySource { segments, curves })
        })
        .collect();
    let segments: Vec<_> =
        sources.values().flat_map(|source| source.segments.iter().copied()).collect();
    let rings = bounded_faces(&segments, Tolerance::new(TOLERANCE));
    let parents = parents(&rings);
    let owners = |point| fills.iter().filter(|fill| fill.holds(point)).count();
    let filled = |point| owners(point) > 0;
    let mut cells: Vec<Cell> = Vec::new();
    let mut empty = Vec::new();
    let mut area = 0.0;
    let mut shared = false;
    for (index, ring) in rings.iter().enumerate() {
        let holes: Vec<Ring> = (0..rings.len())
            .filter(|child| parents[*child] == Some(index))
            .map(|child| rings[child].clone())
            .collect();
        let seed = interior(ring, &holes)?;
        match owners(seed) {
            0 => empty.push(seed),
            count => {
                shared |= count > 1;
                area += signed_area(ring).abs()
                    - holes.iter().map(|hole| signed_area(hole).abs()).sum::<f64>();
                cells.push((index, seed, cell_edges(&rings, &parents, index)));
            }
        }
    }
    for fill in fills {
        check_occupancy(&fill.rings, &rings, &parents, &cells, &filled)?;
    }
    let (outline, seeds) = surviving_outline(&cells, usize::MAX);
    let edges: usize = cells.iter().map(|(_, _, edges)| edges.len()).sum();
    if !shared && outline.len() == edges {
        // Nothing touches: a hatch beside another, or in its hole.
        return Some(side_by_side(hatches, fills));
    }
    let mut outlines = bounded_faces(&outline, Tolerance::new(TOLERANCE));
    // A hole that meets the outline in a corner comes back as an area of its own.
    let depths = ring_nesting_depths(&outlines);
    let mut depth = depths.into_iter();
    outlines.retain(|ring| {
        depth.next() != Some(0) || interior(ring, &[]).is_some_and(|seed| filled(seed))
    });
    let mut merged = paths_hatch(hatches[0], &outlines, &sources, seeds)?;
    if hatches.iter().any(|hatch| hatch.style != merged.style) {
        merged.style = HatchStyleType::Normal;
    }
    // The outline holds what was filled, leaves out what was not, and is as
    // large, but for the chords its arcs are measured in.
    let drawn: Vec<Ring> =
        filled_hatch_paths(&merged).iter().map(hatch_path_ring).collect::<Option<_>>()?;
    let inside = |point| drawn.iter().filter(|ring| in_ring(ring, point)).count() % 2 == 1;
    let drawn_area: f64 = ring_nesting_depths(&drawn)
        .iter()
        .zip(&drawn)
        .map(|(depth, ring)| signed_area(ring).abs() * if depth % 2 == 0 { 1.0 } else { -1.0 })
        .sum();
    if cells.iter().any(|(_, seed, _)| !inside(*seed))
        || empty.iter().any(|seed| inside(*seed))
        || (drawn_area - area).abs() > 5e-3 * area
    {
        return None;
    }
    merged.paths.extend(hatches.iter().flat_map(|hatch| text_boxes(hatch)));
    Some(merged)
}

#[cfg(test)]
#[path = "hatch_merge_tests.rs"]
mod merge_tests;

#[cfg(test)]
#[path = "hatch_tests.rs"]
mod tests;
