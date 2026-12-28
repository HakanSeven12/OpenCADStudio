// Ported from acadrust (MPL-2.0), classes/civil/tin_cut.rs; this file stays under MPL-2.0.
//! A line cut against a TIN's triangles: the section of the surface along
//! the line, as runs of (chainage, elevation) points.
//!
//! The line is taken in plan. A run has a point at every triangle edge the
//! line crosses and at every bend of the line, so the straight piece
//! between two points lies on one triangle (one grade). A run ends where
//! the line leaves the drawn triangles (the surface's edge, or a hole of
//! hidden triangles) and the next starts where it comes back.
//!
//! Exact in the way of `create/merge.rs`: coordinates go on a grid of
//! 2^-24 drawing units, measured from each line segment's start, and every
//! decision (which triangles a segment passes through, where it enters and
//! leaves each one, which of two crossings comes first) is made there with
//! integer arithmetic. A line through a vertex, along an edge or past a
//! sliver triangle so gets one answer, with no gap and no doubled point;
//! only the chainages and elevations handed back are rounded to `f64`.
//! Where a run crosses an edge its elevation is taken along that edge, so
//! the two triangles beside it agree and a near-vertical wall does not
//! overshoot.
//! The TIN builder's drape (`create/tin_build.rs`) uses the same cut.

use crate::Error;
use crate::{Vector2, Vector3};
use std::cmp::Ordering;

/// A point of a section: the plan chainage along the line from its first
/// point, and the point on the surface (`position.z` is the elevation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionPoint {
    pub chainage: f64,
    pub position: Vector3,
}

/// The section of the triangles `triangles` (indices into `vertices`)
/// along the plan polyline `line`; only the triangles whose `drawn` flag
/// is set count as surface. Refused: a triangle index past `vertices`, a
/// `drawn` list of another length, or a point that is not a number or
/// lies more than 268 million units from the segment it is cut with.
pub fn cut_triangles(vertices: &[Vector3], triangles: &[[usize; 3]], drawn: &[bool], line: &[Vector2]) -> Result<Vec<Vec<SectionPoint>>, Error> {
    TriangleCut::new(vertices.to_vec(), triangles.to_vec(), drawn)?.cut(line)
}

/// Drawn triangles made ready for many cuts: checked and indexed by plan
/// cell once, so each line is cut against the triangles near it only.
#[derive(Debug, Clone)]
pub struct TriangleCut {
    vertices: Vec<Vector3>,
    triangles: Vec<[usize; 3]>,
    index: Buckets,
}

impl TriangleCut {
    /// The triangles `triangles` (indices into `vertices`), of which those
    /// whose `drawn` flag is set count as surface. Refused: a triangle index
    /// past `vertices`, or a `drawn` list of another length.
    pub fn new(vertices: Vec<Vector3>, triangles: Vec<[usize; 3]>, drawn: &[bool]) -> Result<Self, Error> {
        if drawn.len() != triangles.len() {
            return Err(refused("the drawn flags do not match the triangles"));
        }
        if triangles.iter().flatten().any(|&i| i >= vertices.len()) {
            return Err(refused("a triangle uses a vertex that is not there"));
        }
        let kept: Vec<usize> = (0..triangles.len()).filter(|&t| drawn[t]).collect();
        let index = Buckets::new(&vertices, &triangles, &kept);
        Ok(TriangleCut { vertices, triangles, index })
    }

    /// The section along the plan polyline `line` (see [`cut_triangles`]).
    pub fn cut(&self, line: &[Vector2]) -> Result<Vec<Vec<SectionPoint>>, Error> {
        let (vertices, triangles, index) = (&self.vertices[..], &self.triangles[..], &self.index);
        let mut runs: Vec<Vec<SectionPoint>> = Vec::new();
        let mut run: Vec<SectionPoint> = Vec::new();
        // Where the run so far ends: the segment and the parameter on it.
        let mut end: Option<(usize, Frac)> = None;
        let mut previous: Option<usize> = None;
        let mut chainage = 0.0;
        for k in 0..line.len().saturating_sub(1) {
            let (a, b) = (line[k], line[k + 1]);
            let length = (b.x - a.x).hypot(b.y - a.y);
            if same_on_grid(a, b)? {
                // No length to cut: the run goes on through the repeated point.
                chainage += length;
                continue;
            }
            let at = |t: Frac, z: f64| {
                let (x, y) = along(a, b, t);
                SectionPoint { chainage: chainage + t.value() * length, position: Vector3::new(x, y, z) }
            };
            for piece in segment_pieces(vertices, triangles, index.near(a, b), a, b)? {
                let goes_on = match end {
                    Some((s, e)) if s == k => piece.from <= e,
                    Some((s, e)) => Some(s) == previous && e == Frac::ONE && piece.from == Frac::ZERO,
                    None => false,
                };
                if goes_on {
                    if matches!(end, Some((s, e)) if s == k && piece.to <= e) {
                        continue;
                    }
                } else {
                    if !run.is_empty() {
                        runs.push(std::mem::take(&mut run));
                    }
                    run.push(at(piece.from, piece.from_z));
                }
                run.push(at(piece.to, piece.to_z));
                end = Some((k, piece.to));
            }
            previous = Some(k);
            chainage += length;
        }
        if !run.is_empty() {
            runs.push(run);
        }
        Ok(runs)
    }
}


fn refused(message: &str) -> Error {
    crate::invalid(message)
}

/// Grid steps per drawing unit, as in `create/merge.rs`.
const STEPS: f64 = 16_777_216.0;
/// Grid coordinates stay below 2^52 (268 million units from the segment's
/// start): orientations then stay below 2^107, and the comparison of two
/// crossing parameters within the 256 bits of [`Frac::cmp`].
const LIMIT: f64 = 4_503_599_627_370_496.0;

type P = (i64, i64);

/// `p` on the grid measured from `origin`.
fn on_grid(origin: Vector2, x: f64, y: f64) -> Result<P, Error> {
    let (gx, gy) = (((x - origin.x) * STEPS).round(), ((y - origin.y) * STEPS).round());
    if gx.abs() < LIMIT && gy.abs() < LIMIT {
        Ok((gx as i64, gy as i64))
    } else {
        Err(refused("a point is too far from the line, or not a number, for an exact cut"))
    }
}

fn same_on_grid(a: Vector2, b: Vector2) -> Result<bool, Error> {
    Ok(on_grid(a, b.x, b.y)? == (0, 0))
}

/// Twice the signed area of `a, b, c`, exactly: positive counter-clockwise.
pub(crate) fn orient(a: P, b: P, c: P) -> i128 {
    (b.0 - a.0) as i128 * (c.1 - a.1) as i128 - (b.1 - a.1) as i128 * (c.0 - a.0) as i128
}

/// An exact parameter along a segment, `num / den` with `den > 0`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Frac {
    num: i128,
    den: i128,
}

impl Frac {
    pub(crate) const ZERO: Frac = Frac { num: 0, den: 1 };
    pub(crate) const ONE: Frac = Frac { num: 1, den: 1 };

    pub(crate) fn value(self) -> f64 {
        self.num as f64 / self.den as f64
    }
}

/// `|a| * b` for `b >= 0`, as 256 bits (high, low), with the sign of `a`.
fn product(a: i128, b: i128) -> (Ordering, u128, u128) {
    const LOW: u128 = u64::MAX as u128;
    let (x, y) = (a.unsigned_abs(), b as u128);
    let (x1, x0, y1, y0) = (x >> 64, x & LOW, y >> 64, y & LOW);
    let (p00, p01, p10, p11) = (x0 * y0, x0 * y1, x1 * y0, x1 * y1);
    let middle = (p00 >> 64) + (p01 & LOW) + (p10 & LOW);
    let low = (p00 & LOW) | (middle << 64);
    let high = p11 + (p01 >> 64) + (p10 >> 64) + (middle >> 64);
    (a.cmp(&0), high, low)
}

impl Ord for Frac {
    fn cmp(&self, other: &Self) -> Ordering {
        let (s, h, l) = product(self.num, other.den);
        let (t, i, m) = product(other.num, self.den);
        s.cmp(&t).then_with(|| match s {
            Ordering::Greater => (h, l).cmp(&(i, m)),
            Ordering::Less => (i, m).cmp(&(h, l)),
            Ordering::Equal => Ordering::Equal,
        })
    }
}

impl PartialOrd for Frac {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Frac {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Frac {}

/// Where a piece starts or ends: the parameter along the segment, and the
/// triangle edge it crosses there (corner numbers 0..3), if any.
type End = (Frac, Option<(usize, usize)>);

/// The part of the segment `a b` (on the grid) inside the triangle, when
/// it has a length.
fn clip(a: P, b: P, g: [P; 3]) -> Option<(End, End)> {
    let order = match orient(g[0], g[1], g[2]).cmp(&0) {
        Ordering::Greater => [0, 1, 2],
        Ordering::Less => [0, 2, 1],
        Ordering::Equal => return None,
    };
    let (mut from, mut to): (End, End) = ((Frac::ZERO, None), (Frac::ONE, None));
    for k in 0..3 {
        let (i, j) = (order[k], order[(k + 1) % 3]);
        let (fa, fb) = (orient(g[i], g[j], a), orient(g[i], g[j], b));
        if fa < 0 && fb < 0 {
            return None;
        }
        if fa < 0 {
            let t = Frac { num: -fa, den: fb - fa };
            if t > from.0 {
                from = (t, Some((i, j)));
            }
        } else if fb < 0 {
            let t = Frac { num: fa, den: fa - fb };
            if t < to.0 {
                to = (t, Some((i, j)));
            }
        }
    }
    (from.0 < to.0).then_some((from, to))
}

/// The part of a segment inside one triangle, with the surface elevation
/// at its two ends.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Piece {
    pub(crate) from: Frac,
    pub(crate) to: Frac,
    pub(crate) from_z: f64,
    pub(crate) to_z: f64,
}

/// The pieces of the segment `a b` inside the triangles `candidates`, in
/// order along it (by start, then end). Neighbouring pieces meet exactly:
/// one's `to` equals the next one's `from`.
pub(crate) fn segment_pieces(vertices: &[Vector3], triangles: &[[usize; 3]], candidates: impl IntoIterator<Item = usize>, a: Vector2, b: Vector2) -> Result<Vec<Piece>, Error> {
    let (ga, gb) = ((0, 0), on_grid(a, b.x, b.y)?);
    // A float box test first, wide enough for the grid's rounding.
    let slack = 1e-3 + 1e-9 * (a.x.abs() + a.y.abs() + b.x.abs() + b.y.abs());
    let (x0, x1, y0, y1) = (a.x.min(b.x) - slack, a.x.max(b.x) + slack, a.y.min(b.y) - slack, a.y.max(b.y) + slack);
    let mut pieces = Vec::new();
    for t in candidates {
        let tri = triangles[t].map(|i| vertices[i]);
        if tri.iter().all(|p| p.x < x0) || tri.iter().all(|p| p.x > x1) || tri.iter().all(|p| p.y < y0) || tri.iter().all(|p| p.y > y1) {
            continue;
        }
        let g = [on_grid(a, tri[0].x, tri[0].y)?, on_grid(a, tri[1].x, tri[1].y)?, on_grid(a, tri[2].x, tri[2].y)?];
        if let Some((from, to)) = clip(ga, gb, g) {
            // On an edge the elevation is taken along the edge, at the exact
            // fraction where the segment crosses it: the two triangles that
            // share it agree, and a steep wall gives no overshoot.
            let z = |(t, edge): End| match edge {
                Some((i, j)) => {
                    let (oi, oj) = (orient(ga, gb, g[i]), orient(ga, gb, g[j]));
                    let s = if oi > oj { Frac { num: oi, den: oi - oj } } else { Frac { num: -oi, den: oj - oi } };
                    tri[i].z + s.value() * (tri[j].z - tri[i].z)
                }
                None => {
                    let (x, y) = along(a, b, t);
                    plane_z(tri, x, y)
                }
            };
            pieces.push(Piece { from: from.0, to: to.0, from_z: z(from), to_z: z(to) });
        }
    }
    pieces.sort_by(|p, q| p.from.cmp(&q.from).then(p.to.cmp(&q.to)));
    Ok(pieces)
}

/// The plan point at `t` along `a b` (exactly `b` at its end).
pub(crate) fn along(a: Vector2, b: Vector2, t: Frac) -> (f64, f64) {
    if t == Frac::ONE {
        return (b.x, b.y);
    }
    let t = t.value();
    (a.x + t * (b.x - a.x), a.y + t * (b.y - a.y))
}

/// The elevation of the triangle's plane at `(x, y)`.
fn plane_z([p, q, r]: [Vector3; 3], x: f64, y: f64) -> f64 {
    let (ux, uy, vx, vy, wx, wy) = (q.x - p.x, q.y - p.y, r.x - p.x, r.y - p.y, x - p.x, y - p.y);
    let det = ux * vy - uy * vx;
    if det == 0.0 {
        return p.z;
    }
    p.z + ((wx * vy - wy * vx) * (q.z - p.z) + (ux * wy - uy * wx) * (r.z - p.z)) / det
}

/// The drawn triangles by plan cell, so a segment is cut against the
/// triangles near it only.
#[derive(Debug, Clone)]
struct Buckets {
    min: (f64, f64),
    cell: f64,
    side: (usize, usize),
    cells: Vec<Vec<usize>>,
}

impl Buckets {
    fn new(vertices: &[Vector3], triangles: &[[usize; 3]], kept: &[usize]) -> Self {
        let boxes: Vec<[f64; 4]> = kept.iter().map(|&t| tri_box(triangles[t].map(|i| vertices[i]))).filter(|b| b.iter().all(|v| v.is_finite())).collect();
        let lo = boxes.iter().fold((f64::INFINITY, f64::INFINITY), |m, b| (m.0.min(b[0]), m.1.min(b[1])));
        let hi = boxes.iter().fold((f64::NEG_INFINITY, f64::NEG_INFINITY), |m, b| (m.0.max(b[2]), m.1.max(b[3])));
        let (w, h) = ((hi.0 - lo.0).max(0.0), (hi.1 - lo.1).max(0.0));
        if boxes.len() != kept.len() || boxes.is_empty() || !(w + h).is_finite() {
            // Nothing to index (or a point that is not a number): one cell.
            return Buckets { min: (0.0, 0.0), cell: f64::INFINITY, side: (1, 1), cells: vec![kept.to_vec()] };
        }
        let cell = ((w * h / kept.len() as f64).sqrt() * 2.0).max((w + h) / 4096.0).max(1e-6);
        let side = (((w / cell) as usize + 1).min(4096), ((h / cell) as usize + 1).min(4096));
        let mut cells = vec![Vec::new(); side.0 * side.1];
        let mut index = Buckets { min: lo, cell, side, cells: Vec::new() };
        for (&t, b) in kept.iter().zip(&boxes) {
            let (c0, r0) = index.cell_of(b[0], b[1]);
            let (c1, r1) = index.cell_of(b[2], b[3]);
            for r in r0..=r1 {
                for c in c0..=c1 {
                    cells[r * side.0 + c].push(t);
                }
            }
        }
        index.cells = cells;
        index
    }

    fn cell_of(&self, x: f64, y: f64) -> (usize, usize) {
        let f = |v: f64, lo: f64, n: usize| (((v - lo) / self.cell).floor().max(0.0) as usize).min(n - 1);
        (f(x, self.min.0, self.side.0), f(y, self.min.1, self.side.1))
    }

    /// The triangles in the cells the segment `a b` passes near, each once.
    fn near(&self, a: Vector2, b: Vector2) -> Vec<usize> {
        if self.cells.len() == 1 {
            return self.cells[0].clone();
        }
        let slack = self.cell * 1e-6 + 1e-3;
        let (c0, r0) = self.cell_of(a.x.min(b.x) - slack, a.y.min(b.y) - slack);
        let (c1, r1) = self.cell_of(a.x.max(b.x) + slack, a.y.max(b.y) + slack);
        let mut found = Vec::new();
        for r in r0..=r1 {
            for c in c0..=c1 {
                let x = self.min.0 + c as f64 * self.cell;
                let y = self.min.1 + r as f64 * self.cell;
                if meets_box(a, b, [x - slack, y - slack, x + self.cell + slack, y + self.cell + slack]) {
                    found.extend_from_slice(&self.cells[r * self.side.0 + c]);
                }
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }
}

fn tri_box(tri: [Vector3; 3]) -> [f64; 4] {
    let (xs, ys) = (tri.map(|p| p.x), tri.map(|p| p.y));
    [xs[0].min(xs[1]).min(xs[2]), ys[0].min(ys[1]).min(ys[2]), xs[0].max(xs[1]).max(xs[2]), ys[0].max(ys[1]).max(ys[2])]
}

/// The segment `a b` meets the box `[x0, y0, x1, y1]` (Liang–Barsky).
fn meets_box(a: Vector2, b: Vector2, [x0, y0, x1, y1]: [f64; 4]) -> bool {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    for (p, q) in [(-dx, a.x - x0), (dx, x1 - a.x), (-dy, a.y - y0), (dy, y1 - a.y)] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                lo = lo.max(r);
            } else {
                hi = hi.min(r);
            }
        }
    }
    lo <= hi
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Near the origin and at survey coordinates.
    const PLACES: [(f64, f64); 2] = [(0.0, 0.0), (500_000.0, 6_000_000.0)];

    fn v3(o: (f64, f64), x: f64, y: f64, z: f64) -> Vector3 {
        Vector3::new(o.0 + x, o.1 + y, z)
    }

    fn v2(o: (f64, f64), x: f64, y: f64) -> Vector2 {
        Vector2::new(o.0 + x, o.1 + y)
    }

    /// Each run as (chainage, x, y, z) with x and y back from `o`.
    fn plain(runs: &[Vec<SectionPoint>], o: (f64, f64)) -> Vec<Vec<[f64; 4]>> {
        runs.iter().map(|r| r.iter().map(|p| [p.chainage, p.position.x - o.0, p.position.y - o.1, p.position.z]).collect()).collect()
    }

    fn assert_runs(runs: &[Vec<SectionPoint>], o: (f64, f64), expected: &[&[[f64; 4]]]) {
        let got = plain(runs, o);
        let ok = got.len() == expected.len()
            && got.iter().zip(expected).all(|(g, e)| g.len() == e.len() && g.iter().zip(e.iter()).all(|(p, q)| p.iter().zip(q).all(|(a, b)| (a - b).abs() < 1e-6)));
        assert!(ok, "at {o:?}\n got      {got:?}\n expected {expected:?}");
    }

    /// The grade of each piece of a run.
    fn grades(run: &[SectionPoint]) -> Vec<f64> {
        run.windows(2).map(|w| (w[1].position.z - w[0].position.z) / (w[1].chainage - w[0].chainage)).collect()
    }

    /// A grid of 10 m squares, `columns` × `rows`, each split along its
    /// rising diagonal, at `z(x, y)`; `skip(column, row)` leaves a square
    /// out, `hide(column, row)` hides it.
    fn squares(o: (f64, f64), columns: usize, rows: usize, z: impl Fn(f64, f64) -> f64, skip: impl Fn(usize, usize) -> bool, hide: impl Fn(usize, usize) -> bool) -> (Vec<Vector3>, Vec<[usize; 3]>, Vec<bool>) {
        let mut vertices = Vec::new();
        for r in 0..=rows {
            for c in 0..=columns {
                let (x, y) = (10.0 * c as f64, 10.0 * r as f64);
                vertices.push(v3(o, x, y, z(x, y)));
            }
        }
        let at = |c: usize, r: usize| r * (columns + 1) + c;
        let (mut triangles, mut drawn) = (Vec::new(), Vec::new());
        for r in 0..rows {
            for c in 0..columns {
                if skip(c, r) {
                    continue;
                }
                triangles.push([at(c, r), at(c + 1, r), at(c + 1, r + 1)]);
                triangles.push([at(c, r), at(c + 1, r + 1), at(c, r + 1)]);
                drawn.extend([!hide(c, r); 2]);
            }
        }
        (vertices, triangles, drawn)
    }

    #[test]
    fn two_planes_break_at_the_ridge() {
        for o in PLACES {
            // Rising at 5 % to a ridge at x = 40 (z 12), falling at 10 % after.
            let z = |x: f64| if x <= 40.0 { 10.0 + 0.05 * x } else { 12.0 - 0.1 * (x - 40.0) };
            let vertices = [(0.0, 0.0), (40.0, 0.0), (100.0, 0.0), (0.0, 100.0), (40.0, 100.0), (100.0, 100.0)].map(|(x, y)| v3(o, x, y, z(x)));
            let triangles = [[0, 1, 4], [0, 4, 3], [1, 2, 5], [1, 5, 4]];
            let runs = cut_triangles(&vertices, &triangles, &[true; 4], &[v2(o, 10.0, 30.0), v2(o, 90.0, 30.0)]).unwrap();
            // The diagonals cross y = 30 at x = 12 and x = 58.
            assert_runs(&runs, o, &[&[[0.0, 10.0, 30.0, 10.5], [2.0, 12.0, 30.0, 10.6], [30.0, 40.0, 30.0, 12.0], [48.0, 58.0, 30.0, 10.2], [80.0, 90.0, 30.0, 7.0]]]);
            let g = grades(&runs[0]);
            assert!([0.05, 0.05, -0.1, -0.1].iter().zip(&g).all(|(a, b)| (a - b).abs() < 1e-9), "{g:?}");
        }
    }

    /// A pyramid 20 m high on a 100 m square base centred on (0, 0).
    fn pyramid(o: (f64, f64)) -> (Vec<Vector3>, Vec<[usize; 3]>) {
        let v = vec![v3(o, -50.0, -50.0, 0.0), v3(o, 50.0, -50.0, 0.0), v3(o, 50.0, 50.0, 0.0), v3(o, -50.0, 50.0, 0.0), v3(o, 0.0, 0.0, 20.0)];
        (v, vec![[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]])
    }

    #[test]
    fn a_pyramid_breaks_at_its_edges_with_its_grades() {
        for o in PLACES {
            let (v, t) = pyramid(o);
            let runs = cut_triangles(&v, &t, &[true; 4], &[v2(o, -50.0, -20.0), v2(o, 50.0, -20.0)]).unwrap();
            assert_runs(&runs, o, &[&[[0.0, -50.0, -20.0, 0.0], [30.0, -20.0, -20.0, 12.0], [70.0, 20.0, -20.0, 12.0], [100.0, 50.0, -20.0, 0.0]]]);
            let g = grades(&runs[0]);
            assert!([0.4, 0.0, -0.4].iter().zip(&g).all(|(a, b)| (a - b).abs() < 1e-9), "{g:?}");
        }
    }

    #[test]
    fn a_line_along_edges_and_through_the_apex_has_no_doubled_point() {
        for o in PLACES {
            let (v, t) = pyramid(o);
            let runs = cut_triangles(&v, &t, &[true; 4], &[v2(o, -50.0, -50.0), v2(o, 50.0, 50.0)]).unwrap();
            let d = 100.0 * 2f64.sqrt();
            assert_runs(&runs, o, &[&[[0.0, -50.0, -50.0, 0.0], [d / 2.0, 0.0, 0.0, 20.0], [d, 50.0, 50.0, 0.0]]]);
        }
    }

    #[test]
    fn a_bend_keeps_its_point_and_the_run_goes_on() {
        for o in PLACES {
            let (v, t) = pyramid(o);
            // In the south face to (0, -30), then north up its axis to the apex.
            let runs = cut_triangles(&v, &t, &[true; 4], &[v2(o, -10.0, -30.0), v2(o, 0.0, -30.0), v2(o, 0.0, 0.0)]).unwrap();
            assert_runs(&runs, o, &[&[[0.0, -10.0, -30.0, 8.0], [10.0, 0.0, -30.0, 8.0], [40.0, 0.0, 0.0, 20.0]]]);
        }
    }

    #[test]
    fn a_hole_breaks_the_line() {
        for o in PLACES {
            let z = |x: f64, y: f64| 1.0 + 0.01 * x + 0.02 * y;
            let (v, t, drawn) = squares(o, 3, 3, z, |_, _| false, |c, r| c == 1 && r == 1);
            let runs = cut_triangles(&v, &t, &drawn, &[v2(o, 2.0, 15.0), v2(o, 28.0, 15.0)]).unwrap();
            // The diagonals cross y = 15 at x = 5, 15 (in the hole) and 25.
            let p = |c: f64, x: f64| [c, x, 15.0, z(x, 15.0)];
            assert_runs(&runs, o, &[&[p(0.0, 2.0), p(3.0, 5.0), p(8.0, 10.0)], &[p(18.0, 20.0), p(23.0, 25.0), p(26.0, 28.0)]]);
        }
    }

    #[test]
    fn a_line_leaving_and_reentering_the_surface_gives_two_runs() {
        for o in PLACES {
            let z = |x: f64, y: f64| 5.0 - 0.03 * x + 0.01 * y;
            // A U: the middle square of the top row is not there at all.
            let (v, t, drawn) = squares(o, 3, 2, z, |c, r| c == 1 && r == 1, |_, _| false);
            // Starting and ending off the surface.
            let runs = cut_triangles(&v, &t, &drawn, &[v2(o, -5.0, 15.0), v2(o, 35.0, 15.0)]).unwrap();
            let p = |c: f64, x: f64| [c, x, 15.0, z(x, 15.0)];
            assert_runs(&runs, o, &[&[p(5.0, 0.0), p(10.0, 5.0), p(15.0, 10.0)], &[p(25.0, 20.0), p(30.0, 25.0), p(35.0, 30.0)]]);
        }
    }

    #[test]
    fn a_line_off_the_surface_gives_no_run() {
        for o in PLACES {
            let (v, t) = pyramid(o);
            let runs = cut_triangles(&v, &t, &[true; 4], &[v2(o, 60.0, -60.0), v2(o, 60.0, 60.0)]).unwrap();
            assert!(runs.is_empty(), "{runs:?}");
        }
    }

    #[test]
    fn a_surface_is_cut_through_its_hole() {
        for o in PLACES {
            let z = |x: f64, y: f64| 1.0 + 0.01 * x + 0.02 * y;
            let (v, t, drawn) = squares(o, 3, 3, z, |_, _| false, |c, r| c == 1 && r == 1);
            let runs = crate::Tin { vertices: v, triangles: t, drawn }.cut(&[v2(o, -5.0, 15.0), v2(o, 35.0, 15.0)]).unwrap();
            let p = |c: f64, x: f64| [c, x, 15.0, z(x, 15.0)];
            assert_runs(&runs, o, &[&[p(5.0, 0.0), p(10.0, 5.0), p(15.0, 10.0)], &[p(25.0, 20.0), p(30.0, 25.0), p(35.0, 30.0)]]);
        }
    }

    #[test]
    fn a_line_through_a_vertex_beside_thin_triangles_has_no_gap() {
        for o in PLACES {
            // Two triangles whose lower edges run 0.1 µm from the line, which
            // passes exactly through the vertex where they meet.
            let v = vec![v3(o, 0.0, 0.0, 1.0), v3(o, 10.0, 1e-7, 2.0), v3(o, 10.0, 10.0, 3.0), v3(o, 20.0, 0.0, 4.0)];
            let t = vec![[0, 1, 2], [1, 3, 2]];
            let runs = cut_triangles(&v, &t, &[true; 2], &[v2(o, 1.0, 1e-7), v2(o, 19.0, 1e-7)]).unwrap();
            assert_eq!(runs.len(), 1, "{:?}", plain(&runs, o));
            let r = &runs[0];
            assert!((r[0].chainage).abs() < 1e-9 && (r[r.len() - 1].chainage - 18.0).abs() < 1e-6, "{:?}", plain(&runs, o));
            assert!(r.windows(2).all(|w| w[1].chainage > w[0].chainage), "{:?}", plain(&runs, o));
        }
    }
}

impl TriangleCut {
    /// Where the plan segment `a`..`b` crosses a triangle edge, meets a
    /// corner, or leaves and comes back to the surface: the fraction of the
    /// way from `a` and the surface's elevation there, ascending. An end of
    /// the segment over the surface is among them (fraction 0 or 1).
    pub fn crossings(&self, a: Vector2, b: Vector2) -> Result<Vec<(f64, f64)>, Error> {
        let length = (b.x - a.x).hypot(b.y - a.y);
        let mut out: Vec<(f64, f64)> = self.cut(&[a, b])?.iter().flatten().map(|p| ((p.chainage / length).clamp(0.0, 1.0), p.position.z)).collect();
        out.sort_by(|x, y| x.0.total_cmp(&y.0));
        out.dedup_by(|x, y| (x.0 - y.0).abs() * length <= 1e-6);
        Ok(out)
    }
}

#[cfg(test)]
mod crossing_tests {
    use super::*;

    /// A 2 x 2 grid of 10 m squares, each split along its rising diagonal,
    /// near survey coordinates; with `hole` the lower left square is hidden.
    fn grid(hole: bool) -> TriangleCut {
        let (e, n) = (500_000.0, 6_900_000.0);
        let vertices: Vec<Vector3> = (0..3).flat_map(|j| (0..3).map(move |i| Vector3::new(e + 10.0 * i as f64, n + 10.0 * j as f64, 100.0 + i as f64))).collect();
        let mut triangles = Vec::new();
        for j in 0..2 {
            for i in 0..2 {
                let p = j * 3 + i;
                triangles.push([p, p + 1, p + 4]);
                triangles.push([p, p + 4, p + 3]);
            }
        }
        let mut drawn = vec![true; triangles.len()];
        if hole {
            drawn[0] = false;
            drawn[1] = false;
        }
        TriangleCut::new(vertices, triangles, &drawn).unwrap()
    }

    fn metres(cut: &TriangleCut, a: (f64, f64), b: (f64, f64)) -> Vec<f64> {
        let p = |q: (f64, f64)| Vector2::new(500_000.0 + q.0, 6_900_000.0 + q.1);
        let length = (b.0 - a.0).hypot(b.1 - a.1);
        let at = cut.crossings(p(a), p(b)).unwrap().into_iter().map(|c| (c.0 * length * 1000.0).round() / 1000.0);
        at.filter(|d| *d > 0.0 && *d < (length * 1000.0).round() / 1000.0).collect()
    }

    #[test]
    fn a_line_across_the_edges_has_a_crossing_at_each() {
        // Diagonal at 3, square side at 8, diagonal at 13, leaves at 18.
        assert_eq!(metres(&grid(false), (2.0, 5.0), (25.0, 5.0)), [3.0, 8.0, 13.0, 18.0]);
    }

    #[test]
    fn a_corner_touched_is_one_crossing() {
        assert_eq!(metres(&grid(false), (5.0, 15.0), (15.0, 5.0)), [7.071]);
    }

    #[test]
    fn along_an_edge_only_the_corners_count() {
        assert_eq!(metres(&grid(false), (-5.0, 10.0), (25.0, 10.0)), [5.0, 15.0, 25.0]);
    }

    #[test]
    fn a_hole_and_the_outer_boundary_are_crossed_where_left_and_entered() {
        // In from outside at 0, the hole from 0 to 10, out at 20.
        assert_eq!(metres(&grid(true), (-5.0, 5.0), (25.0, 5.0)), [15.0, 20.0, 25.0]);
    }

    /// The surface rises 1 m every 10 m east, from 100 at its west edge.
    #[test]
    fn a_crossing_has_the_surface_level_and_an_end_on_the_surface_is_listed() {
        let p = |e: f64| Vector2::new(500_000.0 + e, 6_900_005.0);
        let found: Vec<(f64, f64)> = grid(false).crossings(p(2.0), p(12.0)).unwrap().into_iter().map(|c| ((c.0 * 1e6).round() / 1e6, (c.1 * 1e6).round() / 1e6)).collect();
        assert_eq!(found, [(0.0, 100.2), (0.3, 100.5), (0.8, 101.0), (1.0, 101.2)]);
    }

    #[test]
    fn off_the_surface_there_is_nothing() {
        assert!(metres(&grid(false), (50.0, 5.0), (80.0, 5.0)).is_empty());
    }
}
