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
pub(crate) fn thin_kind(constants: &WireConst) -> Option<Thin> {
    let as_it_is = constants.world_half_width > 0.0
        || constants.is_tapered != 0.0
        || constants.marker_normal_scale[3] != 0.0;
    if as_it_is {
        None
    } else if constants.pattern_length > 1e-6 {
        Some(Thin::Dashed)
    } else {
        Some(Thin::Solid)
    }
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

/// The most points of a line Douglas-Peucker takes at once: a longer line
/// is thinned in pieces whose ends stay, which bounds the worst case.
const MAX_SPAN: usize = 1024;

/// `input` (the segments of one wire, or of one block definition, in the
/// order they were emitted) thinned to `tolerance`, appended to `out`.
///
/// Segments that follow one another on one line are joined: for a solid
/// wire when one ends where the next starts (within a thousandth of the
/// tolerance: an arc's last sample and the next vertex can differ in the
/// last bits), for a dashed one only along one run, at the same point and
/// arc length. Each line keeps the points that leave none of the others
/// farther than `tolerance`, in 3D, so the error holds in any parallel
/// view; the kept points keep their arc lengths. A line that lies within
/// `tolerance` of its first point keeps one segment, to its farthest point
/// (a dashed one is kept whole: the segment could fall in a gap). When
/// nothing can be left out, `input` comes back as it was.
pub(crate) fn thin_segments<S: Segment>(input: &[S], kind: Thin, tolerance: f64, out: &mut Vec<S>) {
    if !(tolerance > 0.0) || input.len() < 2 {
        out.extend_from_slice(input);
        return;
    }
    let start = out.len();
    let gap = (tolerance * 1e-3).powi(2);
    let joins = |s: &S, next: &S| {
        s.same_line(next)
            && match kind {
                Thin::Solid => distance_squared(s.b(), next.a()) <= gap,
                Thin::Dashed => s.b() == next.a() && s.dists()[1] == next.dists()[0],
            }
    };
    let mut scratch = Scratch::default();
    let mut from = 0;
    while from < input.len() {
        let mut to = from + 1;
        while to < input.len() && joins(&input[to - 1], &input[to]) {
            to += 1;
        }
        thin_line(&input[from..to], kind, tolerance, &mut scratch, out);
        from = to;
    }
    if out.len() - start >= input.len() {
        out.truncate(start);
        out.extend_from_slice(input);
    }
}

#[derive(Default)]
struct Scratch {
    points: Vec<[f64; 3]>,
    line: Vec<u32>,
    kept: Vec<u32>,
}

/// One line: `segments` follow one another.
fn thin_line<S: Segment>(
    segments: &[S],
    kind: Thin,
    tolerance: f64,
    scratch: &mut Scratch,
    out: &mut Vec<S>,
) {
    if segments.len() == 1 {
        out.push(segments[0]);
        return;
    }
    let points = &mut scratch.points;
    points.clear();
    points.extend(segments.iter().map(Segment::a));
    points.push(segments[segments.len() - 1].b());
    let last = points.len() - 1;
    let farthest_from = |points: &[[f64; 3]], from: usize| {
        (0..points.len())
            .max_by(|&a, &b| {
                distance_squared(points[a], points[from])
                    .total_cmp(&distance_squared(points[b], points[from]))
            })
            .unwrap_or(from)
    };
    let far = farthest_from(points, 0);
    if distance_squared(points[far], points[0]) <= tolerance * tolerance {
        match kind {
            // Under the tolerance: one segment, to the farthest point.
            Thin::Solid if far > 0 => out.push(segments[0].spanning(&segments[far - 1])),
            Thin::Solid => out.push(segments[0]),
            Thin::Dashed => out.extend_from_slice(segments),
        }
        return;
    }
    let kept = &mut scratch.kept;
    kept.clear();
    let closed = distance_squared(points[0], points[last]) <= (tolerance * 1e-3).powi(2);
    if closed {
        // Two halves, from the first point to the farthest and back, as
        // `outline_detail::simplified` thins a closed line.
        thin_span(points, 0, far, tolerance, &mut scratch.line, kept);
        kept.pop();
        thin_span(points, far, last, tolerance, &mut scratch.line, kept);
        if kept.len() == 3 {
            // There and back along one segment.
            kept.pop();
        }
    } else {
        thin_span(points, 0, last, tolerance, &mut scratch.line, kept);
    }
    for pair in kept.windows(2) {
        let (from, to) = (pair[0] as usize, pair[1] as usize);
        out.push(segments[from].spanning(&segments[to - 1]));
    }
}

/// The points to keep of `points[from..=to]`, appended to `kept`, in pieces
/// of at most [`MAX_SPAN`] points whose ends stay.
fn thin_span(
    points: &[[f64; 3]],
    from: usize,
    to: usize,
    tolerance: f64,
    line: &mut Vec<u32>,
    kept: &mut Vec<u32>,
) {
    let mut start = from;
    loop {
        let end = to.min(start + MAX_SPAN - 1);
        line.clear();
        line.extend(start as u32..=end as u32);
        if start > from {
            // The cut point is already kept.
            kept.pop();
        }
        crate::scene::outline_detail::thin(points, line, tolerance, kept);
        if end == to {
            break;
        }
        start = end;
    }
}

fn distance_squared(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|axis| (a[axis] - b[axis]).powi(2)).sum()
}

/// The step of a parallel view: its device pixels a unit rounded up to a
/// power of two (`outline_detail::step`); `None` for a perspective view,
/// where the scale changes with depth.
pub(crate) fn view_step(view_rot: glam::Mat4, clip: [u32; 2]) -> Option<i32> {
    if view_rot.row(3) != glam::Vec4::W {
        return None;
    }
    // A unit along any direction spans at most this many pixels across.
    let across = f64::from(view_rot.row(0).truncate().length()) * f64::from(clip[0]) * 0.5;
    let up = f64::from(view_rot.row(1).truncate().length()) * f64::from(clip[1]) * 0.5;
    crate::scene::outline_detail::step(across.max(up))
}

/// The world-unit tolerance of a level built for `step`: half a pixel at
/// the step's scale.
pub(crate) fn tolerance(step: i32) -> f64 {
    crate::scene::outline_detail::tolerance(step)
}

/// The level a view at `desired` draws among those `ready`: the coarsest
/// whose tolerance is no more than half a pixel at the view's scale (the
/// smallest step not below `desired`), or `None` for the full detail.
pub(crate) fn pick(ready: &[i32], desired: i32) -> Option<i32> {
    ready.iter().copied().filter(|&step| step >= desired).min()
}
