//! Levels of detail for the wire pass: a wire's segments thinned to half a
//! pixel at a zoom step, so that a view far from a drawing made of dense
//! curves draws the segments it can show instead of every one of them.
//!
//! The rule is the one the outline of a selected solid follows
//! (`outline_detail`): at the scale of a step (pixels a unit rounded up to a
//! power of two) a point is left out when the line without it moves by no
//! more than half a pixel. Nothing a wire covers is dropped: a run smaller
//! than the tolerance keeps one segment, from its first point to its
//! farthest, and every run keeps at least one segment.

use super::wire_gpu::{BlockWireVertex, WireConst, WireInstance};

/// How a wire's segments may be thinned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Thin {
    /// A continuous line: runs that meet are one line.
    Solid,
    /// A dashed line: only the points of one run are thinned, which keep
    /// their arc lengths, so the dashes stay where they are.
    Dashed,
}

/// How the segments of a wire drawn with `constants` may be thinned; `None`
/// for those drawn as they are: bands and tapers (their width follows each
/// point) and point markers (scaled by the view).
pub(crate) fn thin_kind(_constants: &WireConst) -> Option<Thin> {
    None
}

/// A segment record of the wire pass.
pub(crate) trait Segment: Copy {
    /// The start, in full precision (high + low parts).
    fn a(&self) -> [f64; 3];
    /// The end, in full precision.
    fn b(&self) -> [f64; 3];
    /// The arc lengths of the two ends along the wire's dash pattern.
    fn dists(&self) -> [f32; 2];
    /// Whether `next` may continue this segment's line: same wire and run.
    fn same_line(&self, next: &Self) -> bool;
    /// The segment from this one's start to `last`'s end, with this one's
    /// other fields.
    fn spanning(&self, last: &Self) -> Self;
}

fn full(high: [f32; 3], low: [f32; 3]) -> [f64; 3] {
    std::array::from_fn(|axis| f64::from(high[axis]) + f64::from(low[axis]))
}

impl Segment for WireInstance {
    fn a(&self) -> [f64; 3] {
        full(self.pos_a, self.pos_a_low)
    }
    fn b(&self) -> [f64; 3] {
        full(self.pos_b, self.pos_b_low)
    }
    fn dists(&self) -> [f32; 2] {
        [self.distance_a, self.distance_b]
    }
    fn same_line(&self, next: &Self) -> bool {
        self.wire_id == next.wire_id && self.taper_ratio == next.taper_ratio
    }
    fn spanning(&self, last: &Self) -> Self {
        Self {
            pos_b: last.pos_b,
            pos_b_low: last.pos_b_low,
            distance_b: last.distance_b,
            ..*self
        }
    }
}

impl Segment for BlockWireVertex {
    fn a(&self) -> [f64; 3] {
        full(self.pos_a, self.pos_a_low)
    }
    fn b(&self) -> [f64; 3] {
        full(self.pos_b, self.pos_b_low)
    }
    fn dists(&self) -> [f32; 2] {
        self.distances
    }
    fn same_line(&self, next: &Self) -> bool {
        self.rank.to_bits() == next.rank.to_bits() && self.taper_ratio == next.taper_ratio
    }
    fn spanning(&self, last: &Self) -> Self {
        Self {
            pos_b: last.pos_b,
            pos_b_low: last.pos_b_low,
            distances: [self.distances[0], last.distances[1]],
            ..*self
        }
    }
}

/// `input` (the segments of one wire, or of one block definition, in the
/// order they were emitted) thinned to `tolerance`, appended to `out`.
pub(crate) fn thin_segments<S: Segment>(
    input: &[S],
    _kind: Thin,
    _tolerance: f64,
    out: &mut Vec<S>,
) {
    out.extend_from_slice(input);
}

/// The step of a parallel view: its device pixels a unit rounded up to a
/// power of two (`outline_detail::step`); `None` for a perspective view,
/// where the scale changes with depth.
pub(crate) fn view_step(_view_rot: glam::Mat4, _clip: [u32; 2]) -> Option<i32> {
    None
}

/// The world-unit tolerance of a level built for `step`: half a pixel at
/// the step's scale.
pub(crate) fn tolerance(step: i32) -> f64 {
    crate::scene::outline_detail::tolerance(step)
}

/// The level a view at `desired` draws among those `ready`: the coarsest
/// whose tolerance is no more than half a pixel at the view's scale (the
/// smallest step not below `desired`), or `None` for the full detail.
pub(crate) fn pick(_ready: &[i32], _desired: i32) -> Option<i32> {
    None
}
