//! The closed regions of a drawing, bounded by its curves and by the
//! boundaries that its hatches store (MEASUREAREA).

use super::{area_sources, closed_area, PickedArea, Sources};
use crate::command::WorkingPlane;
use crate::scene::true_curves::BlockCurves;
use crate::scene::BoundarySource;
use document::entities::{BoundaryPath, BoundaryPathFlags, Hatch};
use document::{EntityType, Handle};
use glam::DVec3;
use ocs_geom::geom2d::{distance_to, signed_area, Curve, Line, Transform};
use rustc_hash::FxHashMap;

/// An edge of a hatch this near to a curve all along is that curve.
const SAME: f64 = 1e-6;

/// The closed regions of a drawing on one plane, for a command that keeps
/// what it picked.
pub struct ClosedAreas {
    plane: WorkingPlane,
    sources: Sources,
    blocks: BlockCurves,
}

impl ClosedAreas {
    /// The outline of a hatch may be gone from the drawing, so the boundary it
    /// stores encloses a region too, in a block as well.
    pub fn read(scene: &crate::scene::Scene, plane: WorkingPlane) -> Self {
        let mut blocks = BlockCurves::default();
        let mut sources = area_sources(scene, plane, &mut blocks);
        let document = &scene.session.document;
        let mut own = scene.visible_hatch_handles_for_edit();
        own.sort_unstable();
        let own = own.into_iter().filter_map(|handle| match document.get_entity(handle) {
            Some(EntityType::Hatch(hatch)) => Some(hatch_loops(hatch, plane)),
            _ => None,
        });
        let placed = scene.placed_hatches();
        let placed = placed.iter().map(|hatch| hatch_loops(hatch, plane));
        add_loops(&mut sources, own.chain(placed).flatten().collect());
        Self { plane, sources, blocks }
    }

    pub fn plane(&self) -> WorkingPlane {
        self.plane
    }

    /// The region around `xy`, a point in the plane.
    pub fn around(&self, xy: [f64; 2]) -> Option<PickedArea> {
        closed_area(xy, &self.sources, &self.blocks, self.plane)
    }
}

/// The boundaries of `hatch` in `plane`; none when it lies elsewhere.
fn hatch_loops(hatch: &Hatch, plane: WorkingPlane) -> Vec<BoundarySource> {
    let storage = crate::entities::curve::ocs_plane(hatch.normal, hatch.elevation);
    let origin = plane.to_local(DVec3::from_array(storage.origin));
    let [x, y] = [storage.x_axis, storage.y_axis].map(|axis| plane.vector_to_local(DVec3::from_array(axis)));
    if origin.z.abs() > 1e-6 || x.z.abs() > 1e-9 || y.z.abs() > 1e-9 {
        return Vec::new();
    }
    let transform = Transform {
        origin: [origin.x, origin.y].into(),
        x_axis: [x.x, x.y].into(),
        y_axis: [y.x, y.y].into(),
    };
    let read = |path: &BoundaryPath| {
        let curves: Option<Vec<Curve>> = path
            .edges
            .iter()
            .map(|edge| crate::entities::hatch::edge_curve(edge)?.transformed(&transform))
            .collect();
        let pieces = |curve: Curve| {
            let segments = curve.segments();
            if segments.is_empty() { vec![curve] } else { segments }
        };
        let curves: Vec<Curve> = curves?.into_iter().flat_map(pieces).collect();
        let segments = crate::scene::live_segments_for_curves(&curves, None, 1e-6);
        (!segments.is_empty()).then_some(BoundarySource { segments, curves })
    };
    // The gaps left for texts are no openings.
    let bounds = |path: &&BoundaryPath| path.flags.bits() & BoundaryPathFlags::TEXTBOX.bits() == 0;
    hatch.paths.iter().filter(bounds).filter_map(read).collect()
}

/// Adds the boundaries `loops` to `sources`, without what is there already: an
/// outline and its hatch, or two hatches on one outline, would cut each other
/// up where they differ by a hair.
fn add_loops(sources: &mut Sources, loops: Vec<BoundarySource>) {
    let Some(mut near) = Near::over(&loops) else { return };
    for segment in sources.values().flat_map(|source| &source.segments) {
        near.add(*segment);
    }
    for (n, mut boundary) in loops.into_iter().enumerate() {
        let corners: Vec<[f64; 2]> = boundary.segments.iter().map(|segment| segment.start).collect();
        let first = corners[0];
        let about_first: Vec<[f64; 2]> = corners.iter().map(|c| [c[0] - first[0], c[1] - first[1]]).collect();
        let length: f64 = boundary.segments.iter().map(Line::length).sum();
        // One that follows the curves roughly, within a hundredth of its area,
        // gives way to them.
        let rough = (signed_area(&about_first).abs() * 0.01 / length).max(SAME);
        if boundary.segments.iter().all(|segment| near.covers(*segment, rough)) {
            continue;
        }
        boundary.segments.retain(|segment| !near.covers(*segment, SAME));
        for segment in &boundary.segments {
            near.add(*segment);
        }
        // No object of the drawing has such a handle.
        sources.insert(Handle::new(u64::MAX - n as u64), boundary);
    }
}

/// Segments by the cells they run through, over the box of the hatches.
struct Near {
    low: [f64; 2],
    high: [f64; 2],
    cell: f64,
    cells: FxHashMap<[i64; 2], Vec<Line>>,
}

impl Near {
    fn over(loops: &[BoundarySource]) -> Option<Self> {
        let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for point in loops.iter().flat_map(|source| &source.segments).flat_map(|line| [line.start, line.end]) {
            for axis in 0..2 {
                low[axis] = low[axis].min(point[axis]);
                high[axis] = high[axis].max(point[axis]);
            }
        }
        let span = (high[0] - low[0]).max(high[1] - low[1]);
        (span.is_finite() && span > 0.0).then(|| {
            let cell = (span / 512.0).max(SAME * 4.0);
            Self {
                low: low.map(|v| v - cell),
                high: high.map(|v| v + cell),
                cell,
                cells: FxHashMap::default(),
            }
        })
    }

    fn cell(&self, at: [f64; 2]) -> [i64; 2] {
        [0, 1].map(|axis| ((at[axis] - self.low[axis]) / self.cell).floor() as i64)
    }

    fn add(&mut self, line: Line) {
        let along = [line.end[0] - line.start[0], line.end[1] - line.start[1]];
        // The stretch inside the box.
        let (mut from, mut to) = (0.0_f64, 1.0_f64);
        for axis in 0..2 {
            let (a, b) = (self.low[axis] - line.start[axis], self.high[axis] - line.start[axis]);
            if along[axis] == 0.0 {
                if a > 0.0 || b < 0.0 {
                    return;
                }
                continue;
            }
            let (a, b) = (a / along[axis], b / along[axis]);
            from = from.max(a.min(b));
            to = to.min(a.max(b));
        }
        if from > to {
            return;
        }
        // Half a cell a step, so that every point of it has a step within a
        // quarter of a cell.
        let steps = ((to - from) * line.length() / self.cell * 2.0).ceil().max(1.0) as usize;
        let mut last = None;
        for step in 0..=steps {
            let t = from + (to - from) * step as f64 / steps as f64;
            let cell = self.cell([line.start[0] + along[0] * t, line.start[1] + along[1] * t]);
            if last != Some(cell) {
                self.cells.entry(cell).or_default().push(line);
                last = Some(cell);
            }
        }
    }

    /// Whether `line` has a segment within `reach` at its ends and at three
    /// places between them.
    fn covers(&self, line: Line, reach: f64) -> bool {
        (0..=4).all(|step| {
            let t = f64::from(step) / 4.0;
            let at = [0, 1].map(|axis| line.start[axis] + (line.end[axis] - line.start[axis]) * t);
            let around = reach + self.cell * 0.5;
            let (low, high) = (self.cell(at.map(|v| v - around)), self.cell(at.map(|v| v + around)));
            (low[0]..=high[0]).any(|x| {
                (low[1]..=high[1]).any(|y| {
                    let here = self.cells.get(&[x, y]);
                    here.is_some_and(|lines| lines.iter().any(|near| distance_to(&Curve::Line(*near), at) <= reach))
                })
            })
        })
    }
}
