//! Closed outlines around a set of objects, and around the empty spaces
//! between them.
//!
//! The objects' lines and points are triangulated. A disc rolled in from the
//! outside passes every opening wider than the gap; what it cannot reach is
//! wrapped. The spaces between the objects are found the same way: a hole is
//! what the disc can roll about in without getting out.
//!
//! An opening between a line's end and the middle of another line shows as
//! one edge of the triangulation only when that middle is a vertex, so every
//! vertex first drops a foot on the lines around it. The shortest way across
//! any opening starts at a vertex, and the triangulation goes from one point
//! to another in steps no longer than their distance.

use rustc_hash::{FxHashMap, FxHashSet};
use spade::handles::{FixedFaceHandle, FixedVertexHandle, InnerTag};
use spade::{ConstrainedDelaunayTriangulation, HasPosition, Point2, Triangulation};

/// Points nearer than this are one.
const WELD: f64 = 1e-6;

/// The most vertices the objects may have; past it the caller should select
/// less.
pub const MOST_VERTICES: usize = 400_000;

/// An arc a path's chord stands for, seen from above.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WrapArc {
    pub center: [f64; 2],
    pub radius: f64,
}

/// One object's line: its points (x, y, elevation), joined in order, and the
/// arc each chord stands for. A single point is an object without extent.
#[derive(Clone, Debug, Default)]
pub struct WrapPath {
    pub points: Vec<[f64; 3]>,
    /// For the chord from each point; empty for a path of straight lines.
    pub arcs: Vec<Option<WrapArc>>,
}

/// What to draw.
#[derive(Clone, Debug, PartialEq)]
pub enum WrapMode {
    /// One outline around each group of objects.
    Outside,
    /// One outline in each empty space between them.
    Holes,
    /// Only in the spaces these points lie in.
    HolesAt(Vec<[f64; 2]>),
}

/// A closed outline: its corners, and the bulge of the side from each.
#[derive(Clone, Debug, PartialEq)]
pub struct WrapOutline {
    pub corners: Vec<([f64; 3], f64)>,
    /// With its arcs.
    pub area: f64,
    /// The openings it crosses straight.
    pub bridges: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wrapped {
    /// The largest first.
    pub outlines: Vec<WrapOutline>,
    /// Paths that no outline touches or holds (outside mode).
    pub left_out: Vec<usize>,
    /// Holes below the smallest area.
    pub small: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WrapError {
    /// No lines or points.
    Empty,
    /// More than [`MOST_VERTICES`].
    TooMany,
    /// A coordinate that is no number, or that the triangulation refuses.
    Unreadable,
}

#[derive(Clone, Copy)]
struct Node {
    at: Point2<f64>,
    z: f64,
}

impl HasPosition for Node {
    type Scalar = f64;
    fn position(&self) -> Point2<f64> {
        self.at
    }
}

type Mesh = ConstrainedDelaunayTriangulation<Node>;
type Face = FixedFaceHandle<InnerTag>;

/// Buckets of things by the square cells they cross.
struct Grid {
    cell: f64,
    cells: FxHashMap<(i64, i64), Vec<u32>>,
}

impl Grid {
    fn new(cell: f64) -> Self {
        Grid { cell, cells: FxHashMap::default() }
    }

    fn index(&self, v: f64) -> i64 {
        (v / self.cell).floor() as i64
    }

    /// Files a segment under every cell it passes, column by column.
    fn add(&mut self, id: u32, a: [f64; 2], b: [f64; 2]) {
        let (a, b) = if a[0] <= b[0] { (a, b) } else { (b, a) };
        let slope = if b[0] > a[0] { (b[1] - a[1]) / (b[0] - a[0]) } else { 0.0 };
        for column in self.index(a[0])..=self.index(b[0]) {
            let (from, to) = if b[0] - a[0] <= self.cell * 1e-9 {
                (a[1], b[1])
            } else {
                let at = |x: f64| a[1] + slope * (x.clamp(a[0], b[0]) - a[0]);
                (at(column as f64 * self.cell), at((column + 1) as f64 * self.cell))
            };
            for row in self.index(from.min(to))..=self.index(from.max(to)) {
                self.cells.entry((column, row)).or_default().push(id);
            }
        }
    }

    /// What is filed in the cells `ring` cells around `p`'s.
    fn ring(&self, p: [f64; 2], ring: i64) -> impl Iterator<Item = u32> + '_ {
        let (x, y) = (self.index(p[0]), self.index(p[1]));
        let side = if ring == 0 { 1 } else { 2 * ring };
        let sides = if ring == 0 { 1 } else { 4 };
        (0..side * sides)
            .map(move |k| {
                let along = k % side - ring;
                match k / side {
                    0 => (x + along, y - ring),
                    1 => (x + ring, y + along),
                    2 => (x - along, y + ring),
                    _ => (x - ring, y - along),
                }
            })
            .filter_map(|c| self.cells.get(&c))
            .flatten()
            .copied()
    }
}

struct Chord {
    a: [f64; 3],
    b: [f64; 3],
    arc: Option<WrapArc>,
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn plan(p: [f64; 3]) -> [f64; 2] {
    [p[0], p[1]]
}

impl Chord {
    /// Where on the chord (0 to 1) `p` falls square, held to its ends.
    fn parameter(&self, p: [f64; 2]) -> f64 {
        let (dx, dy) = (self.b[0] - self.a[0], self.b[1] - self.a[1]);
        (((p[0] - self.a[0]) * dx + (p[1] - self.a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0)
    }

    fn at(&self, t: f64) -> [f64; 3] {
        std::array::from_fn(|k| self.a[k] + (self.b[k] - self.a[k]) * t)
    }

    /// Where this chord and `other` cross or touch, as parameters on each.
    fn crossing(&self, other: &Chord) -> Option<(f64, f64)> {
        let (d, e) = ([self.b[0] - self.a[0], self.b[1] - self.a[1]], [other.b[0] - other.a[0], other.b[1] - other.a[1]]);
        let w = [other.a[0] - self.a[0], other.a[1] - self.a[1]];
        let cross = d[0] * e[1] - d[1] * e[0];
        if cross.abs() <= 1e-12 * d[0].hypot(d[1]) * e[0].hypot(e[1]) {
            return None;
        }
        let (t, u) = ((w[0] * e[1] - w[1] * e[0]) / cross, (w[0] * d[1] - w[1] * d[0]) / cross);
        ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u))
    }

    fn holds(&self, p: [f64; 2]) -> bool {
        distance(p, plan(self.at(self.parameter(p)))) <= 4.0 * WELD
    }
}

/// The directions [`feet`] looks in.
const DIRECTIONS: usize = 32;

/// The feet of `p` on the chords within `reach`, as chord and parameter.
/// What lies beyond a nearer point (past the square line through it) is left
/// out: the way there goes by that point in shorter steps.
fn feet(p: [f64; 2], reach: f64, chords: &[Chord], by_place: &Grid, points: &[[f64; 2]], corners: &Grid) -> Vec<(u32, f64)> {
    let mut found = Vec::new();
    let mut before: Vec<[f64; 2]> = Vec::new();
    let mut open = [true; DIRECTIONS];
    let slack = (std::f64::consts::PI / DIRECTIONS as f64).cos();
    let beyond = |g: &[f64; 2], f: [f64; 2]| g[0] * f[0] + g[1] * f[1] > (g[0] * g[0] + g[1] * g[1]) * (1.0 + 1e-9);
    for ring in 0.. {
        // All that is nearer than this is filed in the rings before.
        let from = (ring - 1).max(0) as f64 * by_place.cell;
        if from > reach {
            break;
        }
        for (k, open) in open.iter_mut().enumerate().filter(|(_, open)| **open) {
            let (sin, cos) = (k as f64 * std::f64::consts::TAU / DIRECTIONS as f64).sin_cos();
            *open = !before.iter().any(|g| beyond(g, [cos * from * slack, sin * from * slack]));
        }
        if !open.contains(&true) {
            break;
        }
        let offset = |q: [f64; 2]| [q[0] - p[0], q[1] - p[1]];
        type Near = ([f64; 2], Option<(u32, f64)>);
        let mut near: Vec<Near> = corners.ring(p, ring).map(|k| (offset(points[k as usize]), None)).collect();
        near.extend(by_place.ring(p, ring).map(|k| {
            let t = chords[k as usize].parameter(p);
            (offset(plan(chords[k as usize].at(t))), Some((k, t)))
        }));
        near.sort_by(|a, b| a.0[0].hypot(a.0[1]).total_cmp(&b.0[0].hypot(b.0[1])));
        for (g, foot) in near {
            let d = g[0].hypot(g[1]);
            if d <= WELD {
                found.extend(foot);
            } else if d <= reach && !before.iter().any(|b| beyond(b, g)) {
                found.extend(foot);
                before.push(g);
            }
        }
    }
    found
}

/// The triangulated objects, in a frame of their own.
struct Wrapper {
    origin: [f64; 2],
    gap: f64,
    mesh: Mesh,
    chords: Vec<Chord>,
    by_place: Grid,
    /// The vertices along each path.
    seats: Vec<Vec<FixedVertexHandle>>,
}

impl Wrapper {
    fn new(paths: &[WrapPath], gap: f64) -> Result<Self, WrapError> {
        let all = || paths.iter().flat_map(|p| p.points.iter());
        let first = *all().next().ok_or(WrapError::Empty)?;
        if !gap.is_finite() || all().flatten().any(|v| !v.is_finite()) {
            return Err(WrapError::Unreadable);
        }
        if all().count() > MOST_VERTICES {
            return Err(WrapError::TooMany);
        }
        let origin = plan(first);
        let local = |p: [f64; 3]| [p[0] - origin[0], p[1] - origin[1], p[2]];
        let gap = gap.max(4.0 * WELD);

        let mut chords = Vec::new();
        let mut path_of = Vec::new();
        for (number, path) in paths.iter().enumerate() {
            for (k, w) in path.points.windows(2).enumerate() {
                let (a, b) = (local(w[0]), local(w[1]));
                if distance(plan(a), plan(b)) > WELD {
                    let arc = path.arcs.get(k).copied().flatten().map(|arc| WrapArc { center: [arc.center[0] - origin[0], arc.center[1] - origin[1]], ..arc });
                    chords.push(Chord { a, b, arc });
                    path_of.push(number);
                }
            }
        }
        let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in all() {
            for k in 0..2 {
                low[k] = low[k].min(p[k]);
                high[k] = high[k].max(p[k]);
            }
        }
        let extent = (high[0] - low[0]).max(high[1] - low[1]).max(1.0);
        // Past the far side of everything there is nothing to find.
        let reach = gap.min(2.0 * extent);
        let cell = extent / (all().count() as f64).sqrt().clamp(8.0, 2000.0);
        let mut by_place = Grid::new(cell);
        let mut corners = Grid::new(cell);
        let points: Vec<[f64; 2]> = all().map(|p| plan(local(*p))).collect();
        if !chords.is_empty() {
            for (k, p) in points.iter().enumerate() {
                corners.add(k as u32, *p, *p);
            }
        }
        for (k, c) in chords.iter().enumerate() {
            by_place.add(k as u32, plan(c.a), plan(c.b));
        }

        // Where the chords cross, and the feet of every vertex on them.
        let mut cuts: Vec<Vec<f64>> = vec![Vec::new(); chords.len()];
        for here in by_place.cells.values() {
            for (k, i) in here.iter().enumerate() {
                for j in &here[k + 1..] {
                    if let Some((t, u)) = chords[*i as usize].crossing(&chords[*j as usize]) {
                        cuts[*i as usize].push(t);
                        cuts[*j as usize].push(u);
                    }
                }
            }
        }
        if !chords.is_empty() {
            for p in &points {
                for (k, t) in feet(*p, reach, &chords, &by_place, &points, &corners) {
                    cuts[k as usize].push(t);
                }
            }
        }

        let mut wrapper = Wrapper { origin, gap, mesh: Mesh::new(), chords, by_place, seats: vec![Vec::new(); paths.len()] };
        let mut welded: FxHashMap<(i64, i64), Vec<FixedVertexHandle>> = FxHashMap::default();
        let mut vertex = |mesh: &mut Mesh, p: [f64; 3]| -> Result<FixedVertexHandle, WrapError> {
            let cell = |v: f64| (v / (2.0 * WELD)).floor() as i64;
            let (x, y) = (cell(p[0]), cell(p[1]));
            for near in (x - 1..=x + 1).flat_map(|x| (y - 1..=y + 1).map(move |y| (x, y))) {
                if let Some(found) = welded.get(&near).and_then(|v| v.iter().find(|h| {
                    let q = mesh.vertex(**h).position();
                    distance([q.x, q.y], plan(p)) <= WELD
                })) {
                    return Ok(*found);
                }
            }
            let h = mesh.insert(Node { at: Point2::new(p[0], p[1]), z: p[2] }).map_err(|_| WrapError::Unreadable)?;
            welded.entry((x, y)).or_default().push(h);
            Ok(h)
        };
        let mut sides: Vec<(FixedVertexHandle, FixedVertexHandle)> = Vec::new();
        for ((c, cuts), path) in wrapper.chords.iter().zip(&mut cuts).zip(path_of) {
            cuts.sort_by(f64::total_cmp);
            let mut last = vertex(&mut wrapper.mesh, c.a)?;
            for t in cuts.iter().copied().chain([1.0]).filter(|t| *t > 0.0) {
                let next = vertex(&mut wrapper.mesh, c.at(t))?;
                if next != last {
                    sides.push((last, next));
                    wrapper.seats[path].push(next);
                }
                last = next;
            }
        }
        for (path, seats) in paths.iter().zip(&mut wrapper.seats) {
            for p in &path.points {
                seats.push(vertex(&mut wrapper.mesh, local(*p))?);
            }
        }
        // A side that still brushes past a vertex goes by way of it.
        while let Some((a, b)) = sides.pop() {
            if a == b || wrapper.mesh.exists_constraint(a, b) {
                continue;
            }
            let crossed = wrapper.mesh.get_conflicting_edges_between_vertices(a, b).next().map(|e| [e.from().fix(), e.to().fix()]);
            let Some(ends) = crossed else {
                wrapper.mesh.add_constraint(a, b);
                continue;
            };
            let at = |v: FixedVertexHandle| {
                let v = wrapper.mesh.vertex(v);
                [v.position().x, v.position().y, v.data().z]
            };
            let side = Chord { a: at(a), b: at(b), arc: None };
            let off = |v: FixedVertexHandle| distance(plan(at(v)), plan(side.at(side.parameter(plan(at(v))))));
            let by = if off(ends[0]) <= off(ends[1]) { ends[0] } else { ends[1] };
            // Never more than the rounding of a crossing.
            if off(by) <= 100.0 * WELD {
                sides.extend([(a, by), (by, b)]);
            }
        }
        Ok(wrapper)
    }

    /// The inner faces reached from `from` over the edges `open` lets
    /// through (an edge is a line or not, and has a length).
    fn reached(&self, from: impl IntoIterator<Item = Face>, open: impl Fn(bool, f64) -> bool) -> FxHashSet<Face> {
        let mut seen: FxHashSet<Face> = from.into_iter().collect();
        let mut queue: Vec<Face> = seen.iter().copied().collect();
        while let Some(face) = queue.pop() {
            for edge in self.mesh.face(face).adjacent_edges() {
                if !open(edge.is_constraint_edge(), edge.length_2().sqrt()) {
                    continue;
                }
                if let Some(next) = edge.rev().face().as_inner() {
                    if seen.insert(next.fix()) {
                        queue.push(next.fix());
                    }
                }
            }
        }
        seen
    }

    /// The inner faces behind the outermost edges `open` lets through.
    fn rim(&self, open: impl Fn(bool, f64) -> bool) -> Vec<Face> {
        self.mesh
            .convex_hull()
            .filter(|e| open(e.is_constraint_edge(), e.length_2().sqrt()))
            .filter_map(|e| e.face().as_inner().or_else(|| e.rev().face().as_inner()).map(|f| f.fix()))
            .collect()
    }

    /// The loops around `faces`, each with its area: counter-clockwise ones
    /// go around the faces, clockwise ones around what is left out of them.
    /// Parts that only touch at a corner are loops of their own.
    fn loops(&self, faces: &FxHashSet<Face>) -> Vec<(Vec<FixedVertexHandle>, f64)> {
        let mut after: FxHashMap<FixedVertexHandle, Vec<FixedVertexHandle>> = FxHashMap::default();
        for face in faces {
            for edge in self.mesh.face(*face).adjacent_edges() {
                if !edge.rev().face().as_inner().is_some_and(|f| faces.contains(&f.fix())) {
                    after.entry(edge.from().fix()).or_default().push(edge.to().fix());
                }
            }
        }
        let at = |v: FixedVertexHandle| {
            let p = self.mesh.vertex(v).position();
            [p.x, p.y]
        };
        let mut starts: Vec<FixedVertexHandle> = after.keys().copied().collect();
        starts.sort_unstable_by_key(|v| v.index());
        let mut found = Vec::new();
        for start in starts {
            while let Some(next) = after.get_mut(&start).and_then(Vec::pop) {
                let (mut ring, mut from, mut here) = (vec![start], start, next);
                while here != start {
                    ring.push(here);
                    let Some(choices) = after.get_mut(&here).filter(|c| !c.is_empty()) else { break };
                    // The sharpest left turn stays with the same part.
                    let (f, h) = (at(from), at(here));
                    let turn = |v: FixedVertexHandle| {
                        let n = at(v);
                        let (a, b) = ([h[0] - f[0], h[1] - f[1]], [n[0] - h[0], n[1] - h[1]]);
                        (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1])
                    };
                    let best = (0..choices.len()).max_by(|x, y| turn(choices[*x]).total_cmp(&turn(choices[*y]))).unwrap_or(0);
                    from = here;
                    here = choices.swap_remove(best);
                }
                let points: Vec<[f64; 2]> = ring.iter().map(|v| at(*v)).collect();
                let area = super::signed_area(&points);
                if ring.len() >= 3 {
                    found.push((ring, area));
                }
            }
        }
        found
    }

    /// The arc the side `a`-`b` is a piece of.
    fn arc_of(&self, a: [f64; 2], b: [f64; 2]) -> Option<WrapArc> {
        let middle = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        self.by_place.ring(middle, 0).map(|k| &self.chords[k as usize]).find(|c| c.arc.is_some() && c.holds(a) && c.holds(b))?.arc
    }

    /// A loop as an outline: pieces of one arc joined, corners on a straight
    /// line dropped.
    fn outline(&self, ring: &[FixedVertexHandle]) -> WrapOutline {
        let n = ring.len();
        let node = |k: usize| {
            let v = self.mesh.vertex(ring[k % n]);
            [v.position().x, v.position().y, v.data().z]
        };
        let is_line = |k: usize| self.mesh.get_edge_from_neighbors(ring[k % n], ring[(k + 1) % n]).is_some_and(|e| e.is_constraint_edge());
        let bridges = (0..n).filter(|k| !is_line(*k)).count();
        let arcs: Vec<Option<WrapArc>> = (0..n).map(|k| is_line(k).then(|| self.arc_of(plan(node(k)), plan(node(k + 1)))).flatten()).collect();
        let keeps = |k: usize| {
            let before = arcs[(k + n - 1) % n];
            if before != arcs[k] {
                return true;
            }
            if arcs[k].is_some() {
                return false;
            }
            let (a, p, b) = (node(k + n - 1), node(k), node(k + 1));
            let side = Chord { a, b, arc: None };
            if distance(plan(a), plan(b)) <= WELD {
                return true;
            }
            let t = side.parameter(plan(p));
            let on = side.at(t);
            distance(plan(on), plan(p)) > WELD || (on[2] - p[2]).abs() > WELD || t <= 0.0 || t >= 1.0
        };
        let mut corners: Vec<usize> = (0..n).filter(|k| keeps(*k)).collect();
        // A whole circle has no corner of its own; a polyline needs two.
        if corners.len() < 2 {
            let first = corners.first().copied().unwrap_or(0);
            corners = vec![first, (first + n / 2) % n];
            corners.sort_unstable();
        }
        let mut out: Vec<([f64; 3], f64)> = Vec::with_capacity(corners.len());
        for (i, &k) in corners.iter().enumerate() {
            let next = corners[(i + 1) % corners.len()];
            let mut p = node(k);
            let mut bulge = 0.0;
            if let Some(arc) = arcs[k] {
                let angle = |p: [f64; 3]| (p[1] - arc.center[1]).atan2(p[0] - arc.center[0]);
                // Summed over the pieces, so a long arc keeps its side.
                let steps = (next + n - k) % n;
                let sweep: f64 = (0..steps)
                    .map(|s| {
                        let d = angle(node(k + s + 1)) - angle(node(k + s));
                        (d + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
                    })
                    .sum();
                bulge = (sweep / 4.0).tan();
            }
            // A corner cut into a chord lies on the arc it stands for.
            if let Some(arc) = arcs[k].or(arcs[(k + n - 1) % n]) {
                let d = distance(plan(p), arc.center);
                if d > 0.0 {
                    for (value, center) in p.iter_mut().zip(arc.center) {
                        *value = center + (*value - center) * arc.radius / d;
                    }
                }
            }
            out.push(([p[0] + self.origin[0], p[1] + self.origin[1], p[2]], bulge));
        }
        let area = {
            let o = out[0].0;
            let m = out.len();
            (0..m)
                .map(|k| {
                    let ((a, bulge), (b, _)) = (out[k], out[(k + 1) % m]);
                    let straight = ((a[0] - o[0]) * (b[1] - o[1]) - (b[0] - o[0]) * (a[1] - o[1])) / 2.0;
                    let chord = distance(plan(a), plan(b));
                    let segment = if bulge == 0.0 {
                        0.0
                    } else {
                        let sweep = 4.0 * bulge.atan();
                        let radius = chord * (1.0 + bulge * bulge) / (4.0 * bulge.abs());
                        radius * radius * (sweep - sweep.sin()) / 2.0
                    };
                    straight + segment
                })
                .sum::<f64>()
                .abs()
        };
        WrapOutline { corners: out, area, bridges }
    }

    fn outside(&self) -> (Vec<WrapOutline>, Vec<usize>) {
        let wide = |line: bool, length: f64| !line && length > self.gap;
        let air = self.reached(self.rim(wide), wide);
        let wrapped: FxHashSet<Face> = self.mesh.inner_faces().map(|f| f.fix()).filter(|f| !air.contains(f)).collect();
        let loops: Vec<_> = self.loops(&wrapped).into_iter().filter(|l| l.1 > WELD * WELD).collect();
        let held: FxHashSet<FixedVertexHandle> = wrapped.iter().flat_map(|f| self.mesh.face(*f).vertices()).map(|v| v.fix()).collect();
        let left_out = (0..self.seats.len()).filter(|k| !self.seats[*k].iter().any(|v| held.contains(v))).collect();
        (loops.iter().map(|l| self.outline(&l.0)).collect(), left_out)
    }

    /// The faces of each empty space.
    fn spaces(&self) -> Vec<FxHashSet<Face>> {
        let wide = |line: bool, length: f64| !line && length > self.gap;
        let any = |line: bool, _: f64| !line;
        let air = self.reached(self.rim(wide), wide);
        let mut owner: FxHashMap<Face, usize> = FxHashMap::default();
        let mut spaces: Vec<FxHashSet<Face>> = Vec::new();
        for face in self.mesh.inner_faces().map(|f| f.fix()) {
            let opens = self.mesh.face(face).adjacent_edges().iter().any(|e| wide(e.is_constraint_edge(), e.length_2().sqrt()));
            if opens && !air.contains(&face) && !owner.contains_key(&face) {
                let space = self.reached([face], wide);
                owner.extend(space.iter().map(|f| (*f, spaces.len())));
                spaces.push(space);
            }
        }
        // What is too narrow for the disc: a corner of one space belongs to
        // it, a passage between two or to the outside to neither, and a
        // space that is narrow all over but closed by lines is one too.
        let mut done: FxHashSet<Face> = FxHashSet::default();
        for face in self.mesh.inner_faces().map(|f| f.fix()) {
            if air.contains(&face) || owner.contains_key(&face) || done.contains(&face) {
                continue;
            }
            let (mut pocket, mut queue) = (FxHashSet::from_iter([face]), vec![face]);
            let (mut beside, mut open) = (FxHashSet::default(), false);
            while let Some(face) = queue.pop() {
                for edge in self.mesh.face(face).adjacent_edges() {
                    if !any(edge.is_constraint_edge(), 0.0) {
                        continue;
                    }
                    match edge.rev().face().as_inner().map(|f| f.fix()) {
                        None => open = true,
                        Some(next) if air.contains(&next) => open = true,
                        Some(next) => match owner.get(&next) {
                            Some(space) => {
                                beside.insert(*space);
                            }
                            None => {
                                if pocket.insert(next) {
                                    queue.push(next);
                                }
                            }
                        },
                    }
                }
            }
            done.extend(pocket.iter().copied());
            match (open, beside.len()) {
                (false, 0) => spaces.push(pocket),
                (false, 1) => spaces[*beside.iter().next().expect("one space")].extend(pocket),
                _ => {}
            }
        }
        spaces
    }
}

/// Draws the outlines `mode` asks for around `paths`, crossing openings up to
/// `gap` wide. Holes smaller than `smallest` are counted but not drawn.
pub fn shrink_wrap(paths: &[WrapPath], gap: f64, mode: &WrapMode, smallest: f64) -> Result<Wrapped, WrapError> {
    let wrapper = Wrapper::new(paths, gap)?;
    let mut wrapped = Wrapped::default();
    if *mode == WrapMode::Outside {
        (wrapped.outlines, wrapped.left_out) = wrapper.outside();
    } else {
        let spaces = wrapper.spaces();
        let chosen: Vec<&FxHashSet<Face>> = match mode {
            WrapMode::HolesAt(points) => {
                let at: FxHashSet<Face> = points
                    .iter()
                    .filter_map(|p| match wrapper.mesh.locate(Point2::new(p[0] - wrapper.origin[0], p[1] - wrapper.origin[1])) {
                        spade::PositionInTriangulation::OnFace(f) => Some(f),
                        _ => None,
                    })
                    .collect();
                spaces.iter().filter(|s| at.iter().any(|f| s.contains(f))).collect()
            }
            _ => spaces.iter().collect(),
        };
        for space in chosen {
            // Around the space, not around what floats in it.
            let Some((ring, _)) = wrapper.loops(space).into_iter().max_by(|a, b| a.1.total_cmp(&b.1)) else { continue };
            let outline = wrapper.outline(&ring);
            if outline.area < smallest {
                wrapped.small += 1;
            } else {
                wrapped.outlines.push(outline);
            }
        }
    }
    wrapped.outlines.sort_by(|a, b| b.area.total_cmp(&a.area));
    Ok(wrapped)
}

#[cfg(test)]
#[path = "shrink_wrap_tests.rs"]
mod tests;
