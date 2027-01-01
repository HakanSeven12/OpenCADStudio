//! Boundary sources and ring boxes by where they are.
//!
//! A hatch over selected objects asks the same of each of its loops: which
//! sources run along it, and which loop holds it. Reading everything again
//! for each loop froze the program for minutes on a drawing with many
//! thousands of them, so both questions go through an index of boxes.

use super::*;
use ocs_geom::geom2d::analytic_curve_bounds;

/// The low and the high corner of a box.
type Corners = ([f64; 2], [f64; 2]);

/// The box around some points, or `None` when there are none or one of them
/// is not finite: such a box is near nothing.
pub(super) fn box_of(points: impl IntoIterator<Item = [f64; 2]>, pad: f64) -> Option<Corners> {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for point in points {
        for axis in 0..2 {
            if !point[axis].is_finite() {
                return None;
            }
            lo[axis] = lo[axis].min(point[axis] - pad);
            hi[axis] = hi[axis].max(point[axis] + pad);
        }
    }
    (lo[0] <= hi[0]).then_some((lo, hi))
}

fn overlap(a: Corners, b: Corners) -> bool {
    (0..2).all(|axis| a.0[axis] <= b.1[axis] && a.1[axis] >= b.0[axis])
}

/// Boxes by place, for finding the ones that overlap a given box.
pub(super) struct BoxesByPlace {
    boxes: Vec<Option<Corners>>,
    origin: [f64; 2],
    /// The side of a cell of the first level. It doubles with each level.
    cell: f64,
    /// Each box is listed in the first level whose cells are as large as it,
    /// so in a few cells only, however long it is.
    levels: Vec<rustc_hash::FxHashMap<(i64, i64), Vec<usize>>>,
}

impl BoxesByPlace {
    pub(super) fn new(boxes: Vec<Option<Corners>>) -> Self {
        let whole = box_of(boxes.iter().flatten().flat_map(|(lo, hi)| [*lo, *hi]), 0.0);
        let (origin, span) = whole.map_or(([0.0; 2], 0.0), |(lo, hi)| {
            (lo, (hi[0] - lo[0]).max(hi[1] - lo[1]))
        });
        // About one box to a cell when they are spread evenly.
        let per_side = (boxes.len() as f64).sqrt().ceil().max(1.0);
        let cell = if span.is_finite() && span > 0.0 {
            span / per_side
        } else {
            1.0
        };
        let mut by_place = Self {
            boxes: Vec::new(),
            origin,
            cell,
            levels: Vec::new(),
        };
        for (index, place) in boxes.iter().enumerate() {
            let Some((lo, hi)) = *place else {
                continue;
            };
            let side = (hi[0] - lo[0]).max(hi[1] - lo[1]);
            let level = (side / cell).log2().ceil().max(0.0) as usize;
            if by_place.levels.len() <= level {
                by_place.levels.resize_with(level + 1, Default::default);
            }
            let (x, y) = by_place.cell_ranges(level, (lo, hi));
            for cell_x in x.0..=x.1 {
                for cell_y in y.0..=y.1 {
                    by_place.levels[level]
                        .entry((cell_x, cell_y))
                        .or_default()
                        .push(index);
                }
            }
        }
        by_place.boxes = boxes;
        by_place
    }

    fn cell_ranges(&self, level: usize, (lo, hi): Corners) -> ((i64, i64), (i64, i64)) {
        let side = self.cell * (level as f64).exp2();
        let cell = |value: f64, axis: usize| ((value - self.origin[axis]) / side).floor() as i64;
        (
            (cell(lo[0], 0), cell(hi[0], 0)),
            (cell(lo[1], 1), cell(hi[1], 1)),
        )
    }

    /// The boxes that overlap `place`, lowest index first.
    pub(super) fn overlapping(&self, place: Corners) -> Vec<usize> {
        let mut found = Vec::new();
        let mut take = |listed: &Vec<usize>| {
            #[cfg(any(test, feature = "test-hooks"))]
            PLACES_EXAMINED.with(|count| count.set(count.get() + listed.len()));
            found.extend(
                listed
                    .iter()
                    .copied()
                    .filter(|index| self.boxes[*index].is_some_and(|other| overlap(place, other))),
            );
        };
        for (level, cells) in self.levels.iter().enumerate() {
            let (x, y) = self.cell_ranges(level, place);
            let count =
                (i128::from(x.1) - i128::from(x.0) + 1) * (i128::from(y.1) - i128::from(y.0) + 1);
            if count > cells.len() as i128 {
                // A box over most of the drawing: go by the cells there are.
                for ((cell_x, cell_y), listed) in cells {
                    if (x.0..=x.1).contains(cell_x) && (y.0..=y.1).contains(cell_y) {
                        take(listed);
                    }
                }
            } else {
                for cell_x in x.0..=x.1 {
                    for cell_y in y.0..=y.1 {
                        if let Some(listed) = cells.get(&(cell_x, cell_y)) {
                            take(listed);
                        }
                    }
                }
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }
}

/// The segments of boundary sources by place, for asking which sources run
/// along one edge after another. It goes by segment and not by source: a
/// block reference is one source, and may hold most of the drawing.
pub(super) struct SourcesByPlace<'a> {
    /// Lowest handle first, so that of two sources that fit an edge equally
    /// well the same one is taken each time.
    sources: Vec<(Handle, &'a BoundarySource)>,
    /// Each segment with the position of its source in `sources`.
    segments: Vec<(usize, Line)>,
    places: BoxesByPlace,
    /// The curves of each source by place, made when they are first asked for.
    curves: Vec<std::sync::OnceLock<CurvesByPlace>>,
}

/// The curves of one source by place.
struct CurvesByPlace {
    places: BoxesByPlace,
    /// Splines, rays and construction lines: without a box of their own, they
    /// are near everything.
    unboxed: Vec<usize>,
}

impl<'a> SourcesByPlace<'a> {
    /// The segments that reach the box around `rings`: the only ones their
    /// edges can lie on.
    pub(super) fn new(
        rings: &[Vec<[f64; 2]>],
        sources: &'a rustc_hash::FxHashMap<Handle, BoundarySource>,
        pad: f64,
    ) -> Self {
        let mut sources: Vec<_> = sources
            .iter()
            .map(|(handle, source)| (*handle, source))
            .collect();
        sources.sort_unstable_by_key(|(handle, _)| handle.value());
        let whole = box_of(rings.iter().flatten().copied(), pad);
        let mut segments = Vec::new();
        let mut boxes = Vec::new();
        for (index, (_, source)) in sources.iter().enumerate() {
            for line in &source.segments {
                let place = box_of([line.start, line.end], 0.0);
                if whole.zip(place).is_some_and(|(a, b)| overlap(a, b)) {
                    segments.push((index, *line));
                    boxes.push(place);
                }
            }
        }
        Self {
            curves: sources.iter().map(|_| Default::default()).collect(),
            sources,
            segments,
            places: BoxesByPlace::new(boxes),
        }
    }

    /// The curves of `source` that can reach `place`, in their order.
    fn curves_near(&self, source: usize, place: Corners) -> Vec<&'a Curve> {
        let curves = &self.sources[source].1.curves;
        let by_place = self.curves[source].get_or_init(|| {
            let boxes: Vec<_> = curves
                .iter()
                .map(|curve| {
                    analytic_curve_bounds(std::slice::from_ref(curve))
                        .and_then(|(lo, hi)| box_of([lo, hi], 0.0))
                })
                .collect();
            CurvesByPlace {
                unboxed: (0..curves.len()).filter(|index| boxes[*index].is_none()).collect(),
                places: BoxesByPlace::new(boxes),
            }
        });
        let mut near = by_place.places.overlapping(place);
        near.extend(&by_place.unboxed);
        near.sort_unstable();
        near.into_iter().map(|index| &curves[index]).collect()
    }

    /// The curve of `source` that runs closest to `edge`.
    pub(super) fn closest_curve(&self, source: usize, edge: Line, tolerance: f64) -> Option<&'a Curve> {
        let length = (edge.end[0] - edge.start[0]).hypot(edge.end[1] - edge.start[1]);
        // A curve left out is farther than `reach` from each of the three
        // points, so one that is not farther in all is the closest there is.
        for reach in [tolerance * 4.0, length] {
            let near = self.curves_near(source, box_of([edge.start, edge.end], reach)?);
            match closest_to_edge(near, edge) {
                Some((curve, error)) if error <= reach * 3.0 => return Some(curve),
                _ => {}
            }
        }
        closest_to_edge(&self.sources[source].1.curves, edge).map(|(curve, _)| curve)
    }

    /// The positions of the sources with a segment in the box around `ring`.
    fn near(&self, ring: &[[f64; 2]], pad: f64) -> Vec<usize> {
        let Some(place) = box_of(ring.iter().copied(), pad) else {
            return Vec::new();
        };
        let mut near: Vec<usize> = self
            .places
            .overlapping(place)
            .into_iter()
            .map(|index| self.segments[index].0)
            .collect();
        // Equal ones are neighbours: segments are in the order of their sources.
        near.dedup();
        near
    }

    /// Each segment that shares a stretch with `edge`: the position of its
    /// source, and how long the stretch is.
    fn along(&self, edge: Line, tolerance: f64) -> Vec<(usize, f64)> {
        // Twice the tolerance: two lines that count as parallel may still
        // part a little over a long stretch.
        let Some(place) = box_of([edge.start, edge.end], tolerance * 2.0) else {
            return Vec::new();
        };
        let length = (edge.end[0] - edge.start[0]).hypot(edge.end[1] - edge.start[1]);
        self.places
            .overlapping(place)
            .into_iter()
            .filter_map(|index| {
                let (source, line) = self.segments[index];
                match segment_crossing(edge, line, Tolerance::new(tolerance)) {
                    SegmentCrossing::Overlap { a, .. } => {
                        Some((source, (a[1] - a[0]).abs() * length))
                    }
                    _ => None,
                }
            })
            .collect()
    }

    /// The sources an edge of `ring` lies along, lowest handle first.
    pub(super) fn handles_along(&self, ring: &[[f64; 2]]) -> Vec<Handle> {
        let mut found: Vec<usize> = ring_edges(ring)
            .flat_map(|edge| self.along(edge, WELD_TOLERANCE))
            .filter(|(_, shared)| *shared > WELD_TOLERANCE)
            .map(|(source, _)| source)
            .collect();
        found.sort_unstable();
        found.dedup();
        found
            .into_iter()
            .map(|index| self.sources[index].0)
            .collect()
    }

    /// The curve each edge of `ring` was drawn from, where there is one.
    pub(super) fn edge_curves(&self, ring: &[[f64; 2]], tolerance: f64) -> Vec<Option<Curve>> {
        let mut near: Option<Vec<usize>> = None;
        ring_edges(ring)
            .map(|edge| {
                let mut best = None;
                let mut longest = 0.0;
                for (source, shared) in self.along(edge, tolerance) {
                    if shared > longest {
                        best = Some(source);
                        longest = shared;
                    }
                }
                if let Some(source) = best {
                    return self.closest_curve(source, edge, tolerance).cloned();
                }
                let off = tolerance * 4.0;
                let place = box_of([edge.start, edge.end], off)?;
                let candidates = near
                    .get_or_insert_with(|| self.near(ring, tolerance.max(WELD_TOLERANCE)))
                    .iter()
                    .flat_map(|source| self.curves_near(*source, place))
                    .filter(|curve| {
                        distance_to(curve, edge.start).max(distance_to(curve, edge.end)) <= off
                    });
                closest_to_edge(candidates, edge).map(|(curve, _)| curve.clone())
            })
            .collect()
    }
}

fn ring_edges(ring: &[[f64; 2]]) -> impl Iterator<Item = Line> + '_ {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .take(ring.len())
        .map(|(&start, &end)| Line { start, end })
}

/// The curve closest to `edge`, and how far its ends and its middle are from
/// it in all.
fn closest_to_edge<'a>(
    candidates: impl IntoIterator<Item = &'a Curve>,
    edge: Line,
) -> Option<(&'a Curve, f64)> {
    // The flat side of a half disc has both ends on the arc too: only its
    // middle tells the two apart.
    let middle = [
        (edge.start[0] + edge.end[0]) * 0.5,
        (edge.start[1] + edge.end[1]) * 0.5,
    ];
    candidates
        .into_iter()
        .map(|curve| {
            let error = [edge.start, middle, edge.end]
                .into_iter()
                .map(|point| distance_to(curve, point))
                .sum::<f64>();
            (curve, error)
        })
        .min_by(|left, right| left.1.total_cmp(&right.1))
}

/// A ring that hashes by its coordinates and compares as they do.
struct RingKey<'a>(&'a Vec<[f64; 2]>);

impl std::hash::Hash for RingKey<'_> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        for value in self.0.iter().flatten() {
            // Adding zero turns -0.0 into 0.0, which it equals.
            (value + 0.0).to_bits().hash(state);
        }
    }
}

impl PartialEq for RingKey<'_> {
    fn eq(&self, other: &Self) -> bool {
        #[cfg(any(test, feature = "test-hooks"))]
        PLACES_EXAMINED.with(|count| count.set(count.get() + 1));
        self.0 == other.0
    }
}

impl Eq for RingKey<'_> {}

/// The rings in their order, each of them once.
pub fn unique_rings<'a>(
    rings: impl IntoIterator<Item = &'a Vec<[f64; 2]>>,
) -> Vec<&'a Vec<[f64; 2]>> {
    // Not the faster `FxHashSet`: round coordinates end in zero bits, and it
    // gives thousands of such rings the same few places.
    let mut seen = std::collections::HashSet::new();
    rings
        .into_iter()
        .filter(|ring| seen.insert(RingKey(ring)))
        .collect()
}
