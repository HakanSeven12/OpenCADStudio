// Ported from acadrust (MPL-2.0), classes/civil/create/tin_build.rs; this file stays under MPL-2.0.
//! A surface's triangulation built from its definitions, in order: points
//! go into a constrained Delaunay triangulation, lines become fixed edges,
//! non-destructive lines and boundaries split the triangles they cross,
//! boundaries hide triangles, edits change vertices and edges.

use crate::triangulate::{orient, triangulate_in, triangulate_with_corners, Triangulation, CORNER_MARGIN};
use crate::cells::Cells;
use crate::cut::{along, segment_pieces, Frac};
use crate::definition::{TinBoundaryType, TinBreaklineType, TinCrossingElevation, TinDefinition, TinLines, TinOperation};
use crate::{Vector2, Vector3};
use std::collections::{HashMap, HashSet, VecDeque};

const EPS: f64 = 1e-9;

fn in_circle(a: Vector3, b: Vector3, c: Vector3, p: Vector3) -> bool {
    let (ax, ay, bx, by, cx, cy) = (a.x - p.x, a.y - p.y, b.x - p.x, b.y - p.y, c.x - p.x, c.y - p.y);
    let term_a = (ax * ax + ay * ay) * (bx * cy - cx * by);
    let term_b = (bx * bx + by * by) * (ax * cy - cx * ay);
    let term_c = (cx * cx + cy * cy) * (ax * by - bx * ay);
    // Treat cancellation at the determinant's own scale as a tie.
    let tolerance = 16.0 * f64::EPSILON * (term_a.abs() + term_b.abs() + term_c.abs());
    term_a - term_b + term_c > tolerance
}

fn same_plan(a: Vector3, b: Vector3) -> bool {
    (a.x - b.x).abs() < EPS && (a.y - b.y).abs() < EPS
}

/// `p` strictly between `a` and `b` on the segment `a b`.
fn on_segment(a: Vector3, b: Vector3, p: Vector3) -> bool {
    let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
    if orient(a, b, p).abs() > EPS * len.max(1.0) {
        return false;
    }
    let t = ((p.x - a.x) * (b.x - a.x) + (p.y - a.y) * (b.y - a.y)) / (len * len);
    t > EPS && t < 1.0 - EPS
}

/// How near a fixed edge a new vertex lies on it. The reference application splits a
/// breakline edge with a vertex 0.000095 off it and keeps one 0.0001 off
/// (acadrust#896, #898).
// ponytail: an absolute plan distance from that one sweep; relate it to
// the drawing's units or extents once a case tells them apart.
const SNAP: f64 = 1e-4;

/// The plan distance from `p` to the segment `a b`, when `p` lies beside
/// its inside.
fn beside(a: Vector3, b: Vector3, p: Vector3) -> Option<f64> {
    let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
    if len < EPS {
        return None;
    }
    let t = ((p.x - a.x) * (b.x - a.x) + (p.y - a.y) * (b.y - a.y)) / (len * len);
    (t > EPS && t < 1.0 - EPS).then(|| orient(a, b, p).abs() / len)
}

/// Segments `a b` and `c d` meet or come within a small plan distance of
/// each other (a superset of [`crosses`], for following a segment).
fn touches(a: Vector3, b: Vector3, c: Vector3, d: Vector3) -> bool {
    const NEAR: f64 = 1e-6;
    let (d1, d2, d3, d4) = (orient(a, b, c), orient(a, b, d), orient(c, d, a), orient(c, d, b));
    if d1 * d2 <= 0.0 && d3 * d4 <= 0.0 {
        return true;
    }
    let to = |p: Vector3, s: Vector3, e: Vector3| {
        let len2 = (e.x - s.x).powi(2) + (e.y - s.y).powi(2);
        let t = if len2 > 0.0 { (((p.x - s.x) * (e.x - s.x) + (p.y - s.y) * (e.y - s.y)) / len2).clamp(0.0, 1.0) } else { 0.0 };
        (s.x + (e.x - s.x) * t - p.x).hypot(s.y + (e.y - s.y) * t - p.y)
    };
    to(c, a, b).min(to(d, a, b)).min(to(a, c, d)).min(to(b, c, d)) < NEAR
}

/// Segments `a b` and `c d` cross at a point inside both.
fn crosses(a: Vector3, b: Vector3, c: Vector3, d: Vector3) -> bool {
    let (d1, d2, d3, d4) = (orient(a, b, c), orient(a, b, d), orient(c, d, a), orient(c, d, b));
    d1 * d2 < -EPS && d3 * d4 < -EPS
}

fn inside(polygon: &[Vector3], p: Vector3) -> bool {
    let mut inside = false;
    let n = polygon.len();
    for i in 0..n {
        let (a, b) = (polygon[i], polygon[(i + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y) {
            inside = !inside;
        }
    }
    inside
}

fn key(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

/// How far from its line a vertex counts as on an edge or beside it (the
/// tolerances of [`on_segment`] and the `3 * SNAP` of [`Mesh::insert`]).
fn edge_pad(a: Vector3, b: Vector3) -> f64 {
    let len = (b.x - a.x).hypot(b.y - a.y);
    3.0 * SNAP + EPS * len.max(1.0) / len + EPS
}

/// The fixed edges, with plan cells to find those near a position and how
/// many end on each vertex. An edge ending on a corner (index below 4,
/// which moves) is searched with every search.
struct Fixed {
    set: HashSet<(usize, usize)>,
    cells: Cells<(usize, usize)>,
    ends: HashMap<usize, u32>,
}

impl Fixed {
    fn new(size: f64) -> Self {
        Fixed { set: HashSet::new(), cells: Cells::new(size), ends: HashMap::new() }
    }

    fn contains(&self, e: &(usize, usize)) -> bool {
        self.set.contains(e)
    }

    fn iter(&self) -> impl Iterator<Item = &(usize, usize)> {
        self.set.iter()
    }

    fn insert(&mut self, e: (usize, usize), v: &[Vector3]) -> bool {
        if !self.set.insert(e) {
            return false;
        }
        self.cells.add(e, v[e.0], v[e.1], edge_pad(v[e.0], v[e.1]), e.0 < 4 || e.1 < 4);
        for end in [e.0, e.1] {
            *self.ends.entry(end).or_default() += 1;
        }
        true
    }

    fn remove(&mut self, e: &(usize, usize), v: &[Vector3]) -> bool {
        if !self.set.remove(e) {
            return false;
        }
        self.cells.remove(*e, v[e.0], v[e.1], edge_pad(v[e.0], v[e.1]), e.0 < 4 || e.1 < 4);
        for end in [e.0, e.1] {
            if let Some(n) = self.ends.get_mut(&end) {
                *n -= 1;
                if *n == 0 {
                    self.ends.remove(&end);
                }
            }
        }
        true
    }

    fn retain(&mut self, keep: impl Fn(&(usize, usize)) -> bool, v: &[Vector3]) {
        let gone: Vec<_> = self.set.iter().copied().filter(|e| !keep(e)).collect();
        for e in gone {
            self.remove(&e, v);
        }
    }

    /// Whether a fixed edge ends on vertex `m`.
    fn ends_on(&self, m: usize) -> bool {
        self.ends.contains_key(&m)
    }

    /// The fixed edges that can come within their [`edge_pad`] of the
    /// segment `a b` (every one when the cells cannot narrow it down).
    fn near(&self, a: Vector3, b: Vector3) -> Vec<(usize, usize)> {
        self.cells.near(a, b, 0.0).unwrap_or_else(|| self.set.iter().copied().collect())
    }
}

struct Mesh {
    vertices: Vec<Vector3>,
    triangles: Vec<[usize; 3]>,
    hidden: Vec<bool>,
    fixed: Fixed,
    /// Plan cells of the vertices from index 4 (the corners move).
    vertex_cells: Cells<usize>,
    /// The triangle a point search starts its walk from.
    hint: std::cell::Cell<usize>,
    /// Per vertex, the last triangle made with it (it may have gone since).
    last_at: Vec<usize>,
    /// The side of the plan cells.
    cell_size: f64,
    clip: Option<Vec<Vector3>>,
    /// Directed edge → the triangle holding it, kept with `triangles`.
    edges: HashMap<(usize, usize), usize>,
    /// Triangles using each vertex.
    uses: Vec<u32>,
    /// What a breakline crossing a fixed edge does.
    crossing: TinCrossingElevation,
}

// ponytail: point location walks from the last triangle made, and the
// searches by position go through plan cells (`Cells`), each keeping the
// exact test and order of the full scan it replaces; the cut of `drape`
// and the edits (`remove`, `edge_at`) still scan every triangle or edge.
impl Mesh {
    fn new(vertices: Vec<Vector3>, triangles: Vec<[usize; 3]>) -> Self {
        let size = Cells::<usize>::size_for(&vertices);
        let mut vertex_cells = Cells::new(size);
        for (i, v) in vertices.iter().enumerate().skip(4) {
            vertex_cells.add(i, *v, *v, 0.0, false);
        }
        let mut mesh = Mesh {
            uses: vec![0; vertices.len()],
            vertices,
            triangles: Vec::new(),
            hidden: Vec::new(),
            fixed: Fixed::new(size),
            vertex_cells,
            hint: std::cell::Cell::new(0),
            last_at: Vec::new(),
            cell_size: size,
            clip: None,
            edges: HashMap::new(),
            crossing: TinCrossingElevation::UseNone,
        };
        for tri in triangles {
            mesh.push(tri, false);
        }
        mesh
    }

    /// Lists the vertices and fixed edges again in plan cells of `size`.
    fn set_cell_size(&mut self, size: f64) {
        self.cell_size = size;
        self.vertex_cells = Cells::new(size);
        for (i, v) in self.vertices.iter().enumerate().skip(4) {
            self.vertex_cells.add(i, *v, *v, 0.0, false);
        }
        let edges: Vec<(usize, usize)> = self.fixed.iter().copied().collect();
        self.fixed = Fixed::new(size);
        for e in edges {
            self.fixed.insert(e, &self.vertices);
        }
    }

    fn link(&mut self, t: usize) {
        let tri = self.triangles[t];
        for v in tri {
            if self.last_at.len() <= v {
                self.last_at.resize(v + 1, usize::MAX);
            }
            self.last_at[v] = t;
        }
        for k in 0..3 {
            self.edges.insert((tri[k], tri[(k + 1) % 3]), t);
        }
    }

    fn unlink(&mut self, t: usize) {
        let tri = self.triangles[t];
        for k in 0..3 {
            let e = (tri[k], tri[(k + 1) % 3]);
            if self.edges.get(&e) == Some(&t) {
                self.edges.remove(&e);
            }
        }
    }

    fn push(&mut self, tri: [usize; 3], hidden: bool) {
        self.triangles.push(tri);
        self.hidden.push(hidden);
        self.uses.resize(self.vertices.len(), 0);
        for v in tri {
            self.uses[v] += 1;
        }
        self.link(self.triangles.len() - 1);
    }

    /// Removes triangle `t`; the last one takes its index.
    fn drop_triangle(&mut self, t: usize) {
        self.unlink(t);
        for v in self.triangles[t] {
            self.uses[v] -= 1;
        }
        self.triangles.swap_remove(t);
        self.hidden.swap_remove(t);
        if t < self.triangles.len() {
            self.link(t);
        }
    }

    fn replace(&mut self, t: usize, tri: [usize; 3]) {
        self.unlink(t);
        for v in self.triangles[t] {
            self.uses[v] -= 1;
        }
        for v in tri {
            self.uses[v] += 1;
        }
        self.triangles[t] = tri;
        self.link(t);
    }

    fn used(&self, i: usize) -> bool {
        self.uses.get(i).is_some_and(|n| *n > 0)
    }

    /// The mesh with `edges` fixed.
    #[cfg(test)]
    fn with_fixed(mut self, edges: impl IntoIterator<Item = (usize, usize)>) -> Self {
        for e in edges {
            self.fixed.insert(e, &self.vertices);
        }
        self
    }

    fn holds(&self, t: usize, p: Vector3) -> bool {
        let [a, b, c] = self.triangles[t];
        let v = &self.vertices;
        orient(v[a], v[b], p) >= -EPS && orient(v[b], v[c], p) >= -EPS && orient(v[c], v[a], p) >= -EPS
    }

    /// The first triangle (lowest index) holding `p`.
    fn locate(&self, p: Vector3) -> Option<usize> {
        self.walk(p).or_else(|| (0..self.triangles.len()).find(|t| self.holds(*t, p)))
    }

    /// [`Self::locate`] by walking from the hint toward `p`, then taking the
    /// lowest-index triangle holding `p` among those around the one reached
    /// (the only others that can hold it); `None` when the walk leaves the
    /// mesh or runs long, for the full scan.
    fn walk(&self, p: Vector3) -> Option<usize> {
        let n = self.triangles.len();
        if n == 0 {
            return None;
        }
        let mut t = self.hint.get().min(n - 1);
        let most = 2 * (n as f64).sqrt() as usize + 1000;
        let mut reached = None;
        let mut came = usize::MAX;
        let mut seed = 0x9E37_79B9_u32;
        for _ in 0..most {
            let tri = self.triangles[t];
            let v = &self.vertices;
            // A walk can circle in a constrained triangulation: try the edges
            // from a varying one, and not straight back where it came from.
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let first = seed as usize % 3;
            let outside: Vec<usize> = (0..3).map(|k| (first + k) % 3).filter(|&e| orient(v[tri[e]], v[tri[(e + 1) % 3]], p) < -EPS).collect();
            let Some(&e) = outside.iter().find(|&&e| self.edges.get(&(tri[(e + 1) % 3], tri[e])) != Some(&came)).or(outside.first()) else {
                reached = Some(t);
                break;
            };
            came = t;
            t = *self.edges.get(&(tri[(e + 1) % 3], tri[e]))?;
        }
        let t = reached?;
        let mut first = t;
        for v in self.triangles[t] {
            for u in self.around(v, t) {
                if u < first && self.holds(u, p) {
                    first = u;
                }
            }
        }
        Some(first)
    }

    /// A triangle with vertex `v`: the last one made with it when that is
    /// still there, else the one [`Self::locate`] finds.
    fn triangle_at(&self, v: usize) -> Option<usize> {
        let t = self.last_at.get(v).copied().filter(|t| self.triangles.get(*t).is_some_and(|tri| tri.contains(&v)));
        t.or_else(|| self.locate(self.vertices[v]).filter(|t| self.triangles[*t].contains(&v)))
    }

    /// The triangles around vertex `v`, from triangle `t` holding it.
    fn around(&self, v: usize, t: usize) -> Vec<usize> {
        let mut out = vec![t];
        // Turn one way across the edge entering `v`, then the other way across the edge leaving it.
        for forward in [true, false] {
            let mut at = t;
            for _ in 0..10_000 {
                let tri = self.triangles[at];
                let Some(k) = tri.iter().position(|x| *x == v) else { break };
                let next = if forward { self.edges.get(&(v, tri[(k + 2) % 3])) } else { self.edges.get(&(tri[(k + 1) % 3], v)) };
                match next {
                    Some(&n) if n != t => {
                        out.push(n);
                        at = n;
                    }
                    _ => break,
                }
            }
        }
        out
    }

    /// The lowest used vertex index passing `test` among those within `pad`
    /// of `p` in plan (the corners always looked at).
    fn first_vertex_near(&self, p: Vector3, pad: f64, test: impl Fn(Vector3) -> bool) -> Option<usize> {
        let ok = |i: usize| self.used(i) && test(self.vertices[i]);
        if let Some(i) = (0..self.vertices.len().min(4)).find(|i| ok(*i)) {
            return Some(i);
        }
        match self.vertex_cells.near(p, p, pad) {
            Some(near) => near.into_iter().filter(|i| ok(*i)).min(),
            None => (4..self.vertices.len()).find(|i| ok(*i)),
        }
    }

    fn vertex_at(&self, p: Vector3) -> Option<usize> {
        self.first_vertex_near(p, EPS, |v| same_plan(v, p))
    }

    /// A vertex less than [`SNAP`] from `p` in plan: the reference application drops a
    /// breakline station that near a station it already kept, measuring
    /// from the kept one (acadrust#1095).
    fn vertex_near(&self, p: Vector3) -> Option<usize> {
        self.first_vertex_near(p, SNAP, |v| (v.x - p.x).hypot(v.y - p.y) < SNAP)
    }

    /// The used vertices within [`edge_pad`] of the segment from `a` to
    /// `b` in plan (the corners always included), in index order.
    fn vertices_along(&self, a: Vector3, b: Vector3) -> Vec<usize> {
        match self.vertex_cells.near(a, b, edge_pad(a, b)) {
            Some(near) => {
                let mut near: Vec<usize> = (0..self.vertices.len().min(4)).chain(near).filter(|i| self.used(*i)).collect();
                near.sort_unstable();
                near
            }
            None => (0..self.vertices.len()).filter(|i| self.used(*i)).collect(),
        }
    }

    /// The edges `(u, v)` with `u < v` in the mesh that the segment from
    /// vertex `a` to vertex `b` crosses, in index order: found by following
    /// the segment from the triangles around `a` across the edges it
    /// crosses, or by scanning every edge when that does not reach `b`.
    fn edges_crossing(&self, a: usize, b: usize) -> Vec<(usize, usize)> {
        let (pa, pb) = (self.vertices[a], self.vertices[b]);
        let crossing = |(u, v): &(usize, usize)| u < v && crosses(pa, pb, self.vertices[*u], self.vertices[*v]);
        let mut found = self.follow(a, b).unwrap_or_else(|| self.edges.keys().filter(|e| crossing(e)).copied().collect());
        found.sort_unstable();
        found.dedup();
        found
    }

    /// The crossed edges met following `a b` through the triangles; `None`
    /// when the triangles followed do not reach `b`. The search goes on
    /// across every edge the segment touches or nearly touches (so through
    /// a vertex on it and along an edge lying on it), which reaches every
    /// triangle the segment meets, and keeps the edges it crosses.
    fn follow(&self, a: usize, b: usize) -> Option<Vec<(usize, usize)>> {
        let (pa, pb) = (self.vertices[a], self.vertices[b]);
        let start = self.triangle_at(a)?;
        let mut queue = self.around(a, start);
        let mut seen: HashSet<usize> = queue.iter().copied().collect();
        let mut found = Vec::new();
        let mut reached = false;
        let mut k = 0;
        while k < queue.len() {
            let tri = self.triangles[queue[k]];
            k += 1;
            reached |= tri.contains(&b);
            for e in 0..3 {
                let (x, y) = (tri[e], tri[(e + 1) % 3]);
                let (px, py) = (self.vertices[x], self.vertices[y]);
                if !touches(pa, pb, px, py) {
                    continue;
                }
                let (u, v) = key(x, y);
                if self.edges.contains_key(&(u, v)) && crosses(pa, pb, px, py) {
                    found.push((u, v));
                }
                if let Some(&n) = self.edges.get(&(y, x)) {
                    if seen.insert(n) {
                        queue.push(n);
                    }
                }
            }
        }
        reached.then_some(found)
    }

    /// Inserts `p`; a vertex already at its plan position takes its
    /// elevation. Delaunay insertion grows the cavity across free edges;
    /// `split` only splits the triangle (or the two at an edge) holding it.
    fn insert(&mut self, p: Vector3, split: bool) -> Option<usize> {
        if let Some(i) = self.vertex_at(p) {
            self.vertices[i].z = p.z;
            return Some(i);
        }
        let start = self.locate(p)?;
        let i = self.vertices.len();
        // A fixed edge through `p` is split; outside a drape one passing
        // within SNAP of it too, unless another fixed edge (not meeting it)
        // lies less than three times as far: in a narrow strip between two
        // edges the reference application splits only below a quarter of its width
        // (acadrust#898).
        let mut cut: Vec<(usize, usize)> = if split {
            self.fixed.near(p, p).into_iter().filter(|&(a, b)| on_segment(self.vertices[a], self.vertices[b], p)).collect()
        } else {
            let near: Vec<((usize, usize), f64)> = self.fixed.near(p, p).into_iter().filter_map(|(a, b)| beside(self.vertices[a], self.vertices[b], p).filter(|d| *d < 3.0 * SNAP).map(|d| ((a, b), d))).collect();
            let meet = |(a, b): (usize, usize), (c, d): (usize, usize)| a == c || a == d || b == c || b == d;
            near.iter().filter(|(e, d)| *d < SNAP && near.iter().all(|(f, df)| meet(*e, *f) || 3.0 * d < *df)).map(|(e, _)| *e).collect()
        };
        let edges = &self.edges;
        let mut split_only = split;
        let (mut cavity, border) = loop {
            let mut cavity = vec![start];
            let mut seen: HashSet<usize> = cavity.iter().copied().collect();
            let mut k = 0;
            while k < cavity.len() {
                let tri = self.triangles[cavity[k]];
                k += 1;
                for e in 0..3 {
                    let (a, b) = (tri[e], tri[(e + 1) % 3]);
                    let Some(&n) = edges.get(&(b, a)) else { continue };
                    if seen.contains(&n) {
                        continue;
                    }
                    let v = &self.vertices;
                    let [x, y, z] = self.triangles[n];
                    let on_edge = orient(v[a], v[b], p).abs() < EPS;
                    let grow = if split_only { on_edge } else { cut.contains(&key(a, b)) || on_edge || (!self.fixed.contains(&key(a, b)) && in_circle(v[x], v[y], v[z], p)) };
                    if grow {
                        seen.insert(n);
                        cavity.push(n);
                    }
                }
            }
            let mut border = Vec::new();
            for t in &cavity {
                let tri = self.triangles[*t];
                for e in 0..3 {
                    let (a, b) = (tri[e], tri[(e + 1) % 3]);
                    if !edges.get(&(b, a)).is_some_and(|n| seen.contains(n)) {
                        border.push((a, b));
                    }
                }
            }
            // A cavity fan is valid only when the inserted point can see its boundary.
            if border.iter().all(|&(a, b)| orient(self.vertices[a], self.vertices[b], p) >= -EPS) {
                break (cavity, border);
            }
            if split_only {
                return None;
            }
            cut.retain(|&(a, b)| on_segment(self.vertices[a], self.vertices[b], p));
            split_only = true;
        };
        let hidden = cavity.iter().all(|t| self.hidden[*t]);
        self.vertices.push(p);
        if i >= 4 {
            self.vertex_cells.add(i, p, p, 0.0, false);
        }
        for edge in &cut {
            self.fixed.remove(edge, &self.vertices);
        }
        cavity.sort_unstable();
        for t in cavity.iter().rev() {
            self.drop_triangle(*t);
        }
        for (a, b) in border {
            if orient(self.vertices[a], self.vertices[b], p).abs() > EPS {
                self.push([a, b, i], hidden);
            }
        }
        for (a, b) in cut {
            self.fixed.insert(key(a, i), &self.vertices);
            self.fixed.insert(key(i, b), &self.vertices);
        }
        self.hint.set(self.triangles.len().saturating_sub(1));
        Some(i)
    }

    /// Flips the edge `a b` of triangles `[a, b, x]` and `[b, a, y]` to `x y`.
    fn flip(&mut self, a: usize, b: usize) -> Option<(usize, usize)> {
        let (t1, t2) = (*self.edges.get(&(a, b))?, *self.edges.get(&(b, a))?);
        let x = *self.triangles[t1].iter().find(|v| **v != a && **v != b)?;
        let y = *self.triangles[t2].iter().find(|v| **v != a && **v != b)?;
        let v = &self.vertices;
        // The quad x a y b must be convex.
        if orient(v[x], v[a], v[y]) <= EPS || orient(v[y], v[b], v[x]) <= EPS {
            return None;
        }
        let hidden = self.hidden[t1] && self.hidden[t2];
        self.replace(t1, [x, a, y]);
        self.replace(t2, [y, b, x]);
        self.hidden[t1] = hidden;
        self.hidden[t2] = hidden;
        Some((x, y))
    }

    /// Lawson flips from `queue` until those edges and the ones the flips
    /// make are Delaunay.
    fn legalize(&mut self, mut queue: Vec<(usize, usize)>) {
        let mut budget = 100_000;
        while let Some((a, b)) = queue.pop() {
            budget -= 1;
            if budget == 0 || self.fixed.contains(&key(a, b)) {
                continue;
            }
            let (Some(&t), Some(&n)) = (self.edges.get(&(a, b)), self.edges.get(&(b, a))) else { continue };
            let Some(&y) = self.triangles[n].iter().find(|v| **v != a && **v != b) else { continue };
            let [p, q, r] = self.triangles[t];
            let v = &self.vertices;
            if !in_circle(v[p], v[q], v[r], v[y]) {
                continue;
            }
            if let Some((x, y)) = self.flip(a, b) {
                queue.extend([(x, a), (a, y), (y, b), (b, x)]);
            }
        }
    }

    /// Makes `a b` a fixed edge by flipping the edges that cross it. A
    /// line through another vertex is left as the triangulation has it,
    /// as the application does.
    fn force(&mut self, a: usize, b: usize) {
        if a == b {
            return;
        }
        let (pa, pb) = (self.vertices[a], self.vertices[b]);
        if self.vertices_along(pa, pb).into_iter().any(|m| m != a && m != b && on_segment(pa, pb, self.vertices[m])) {
            return;
        }
        // An existing fixed edge cannot be flipped, so reject before changing the mesh.
        if self.fixed.near(pa, pb).into_iter().any(|(u, v)| {
            (self.edges.contains_key(&(u, v)) || self.edges.contains_key(&(v, u)))
                && crosses(pa, pb, self.vertices[u], self.vertices[v])
        }) {
            return;
        }
        // The crossing edges in a queue (the map's order is not the mesh's:
        // taken in index order), each flipped when its quad is convex, put
        // back at the end when not or when its flip still crosses: flipping
        // the first flippable one each time undoes the last flip and cycles.
        let mut queue: VecDeque<(usize, usize)> = self.edges_crossing(a, b).into();
        let (mut made, mut stalled) = (Vec::new(), 0);
        while let Some((u, v)) = queue.pop_front() {
            // Only fixed or unflippable edges cross: the line is not forced.
            if self.fixed.contains(&key(u, v)) || stalled > queue.len() || made.len() >= 10_000 {
                return;
            }
            match self.flip(u, v) {
                Some((x, y)) => {
                    stalled = 0;
                    made.push((x, y));
                    if crosses(pa, pb, self.vertices[x], self.vertices[y]) {
                        queue.push_back(key(x, y));
                    }
                }
                None => {
                    stalled += 1;
                    queue.push_back((u, v));
                }
            }
        }
        if self.edges.contains_key(&(a, b)) || self.edges.contains_key(&(b, a)) {
            self.fixed.insert(key(a, b), &self.vertices);
            self.legalize(made);
        }
    }

    /// [`Self::force`] for a breakline under the crossing policy: with a
    /// policy other than `UseNone`, each fixed edge `a b` properly crosses
    /// is split at the crossing by a vertex at the policy's elevation (the
    /// fixed edge's, the breakline's or their average there), and the
    /// breakline is forced through those vertices, so both constraints
    /// survive and share the crossing vertex.
    fn force_crossing(&mut self, a: usize, b: usize) {
        if self.crossing == TinCrossingElevation::UseNone || a == b {
            return self.force(a, b);
        }
        let (pa, pb) = (self.vertices[a], self.vertices[b]);
        // An earlier line ending on this one (no proper crossing) takes this
        // line's elevation there too under `UseLast`, as the reference application does
        // (acadrust#982).
        if self.crossing == TinCrossingElevation::UseLast {
            let len2 = (pb.x - pa.x).powi(2) + (pb.y - pa.y).powi(2);
            for m in self.vertices_along(pa, pb) {
                let pm = self.vertices[m];
                if m != a && m != b && self.fixed.ends_on(m) && on_segment(pa, pb, pm) {
                    let t = ((pm.x - pa.x) * (pb.x - pa.x) + (pm.y - pa.y) * (pb.y - pa.y)) / len2;
                    self.vertices[m].z = pa.z + (pb.z - pa.z) * t;
                }
            }
        }
        let mut hits: Vec<(f64, Vector3)> = self
            .fixed
            .near(pa, pb)
            .into_iter()
            .filter(|&(u, v)| self.edges.contains_key(&(u, v)) || self.edges.contains_key(&(v, u)))
            .filter_map(|(u, v)| {
                let (pu, pv) = (self.vertices[u], self.vertices[v]);
                crosses(pa, pb, pu, pv).then(|| {
                    let t = orient(pu, pv, pa) / (orient(pu, pv, pa) - orient(pu, pv, pb));
                    let s = orient(pa, pb, pu) / (orient(pa, pb, pu) - orient(pa, pb, pv));
                    let (new, old) = (pa.z + (pb.z - pa.z) * t, pu.z + (pv.z - pu.z) * s);
                    let z = match self.crossing {
                        TinCrossingElevation::UseFirst => old,
                        TinCrossingElevation::UseAverage => (old + new) / 2.0,
                        _ => new,
                    };
                    (t, Vector3::new(pa.x + (pb.x - pa.x) * t, pa.y + (pb.y - pa.y) * t, z))
                })
            })
            .collect();
        hits.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut ids = vec![a];
        for (_, p) in hits {
            ids.extend(self.insert(p, true));
        }
        ids.push(b);
        for w in ids.windows(2) {
            self.force(w[0], w[1]);
        }
    }

    /// Lays `line` (closed when `closed`) on the drawn surface without
    /// moving its edges: each segment is cut against the triangles as they
    /// are when it gets there (the exact cut of `tin_cut`), and its ends
    /// and crossings split the triangles, each at the elevation of the
    /// surface there. A segment stops where it leaves the triangles.
    fn drape(&mut self, line: &[Vector3], closed: bool) {
        let n = if closed { line.len() } else { line.len().saturating_sub(1) };
        let mut last: Option<usize> = None;
        for k in 0..n {
            let (a, b) = (line[k], line[(k + 1) % line.len()]);
            let (a, b) = (Vector2::new(a.x, a.y), Vector2::new(b.x, b.y));
            let Ok(pieces) = segment_pieces(&self.vertices, &self.triangles, 0..self.triangles.len(), a, b) else { continue };
            // The stretch from the segment's start that the triangles cover,
            // with the surface elevation at each of its points.
            let mut stops: Vec<(Frac, f64)> = Vec::new();
            for p in pieces {
                match stops.last() {
                    None if p.from != Frac::ZERO => break,
                    None => stops.push((p.from, p.from_z)),
                    Some(&(end, _)) if p.from > end => break,
                    Some(&(end, _)) if p.to <= end => continue,
                    Some(_) => {}
                }
                stops.push((p.to, p.to_z));
            }
            // A closed line's last segment ends on its first point, laid already.
            if closed && k + 1 == n && stops.last().is_some_and(|s| s.0 == Frac::ONE) {
                stops.pop();
            }
            let points: Vec<Vector3> = stops
                .iter()
                .map(|&(t, z)| {
                    let (x, y) = along(a, b, t);
                    Vector3::new(x, y, z)
                })
                .collect();
            for p in points {
                let i = self.insert(p, true);
                if let (Some(p), Some(i)) = (last, i) {
                    if p != i {
                        self.fixed.insert(key(p, i), &self.vertices);
                    }
                }
                last = i.or(last);
            }
        }
    }

    /// Breaklines and contours (proximity: between the nearest vertices;
    /// non-destructive: laid on the surface).
    fn lines(&mut self, lines: &TinLines, kind: Option<TinBreaklineType>) {
        for line in &lines.polylines {
            if self.clip.as_ref().is_some_and(|c| line.iter().any(|p| !inside(c, *p))) {
                continue;
            }
            let mut ids = Vec::new();
            match kind {
                Some(TinBreaklineType::NonDestructive) => {
                    self.drape(line, false);
                    continue;
                }
                Some(TinBreaklineType::Proximity) => {
                    for p in line {
                        let d = |i: &usize| (self.vertices[*i].x - p.x).powi(2) + (self.vertices[*i].y - p.y).powi(2);
                        ids.extend((4..self.vertices.len()).filter(|v| self.used(*v)).min_by(|m, n| d(m).total_cmp(&d(n))));
                    }
                }
                _ => {
                    // The reference application measures Standard breakline spans in 3D (#996).
                    let spatial = matches!(kind, Some(TinBreaklineType::Standard));
                    let stations = if spatial
                        && lines.maximum_distance > 0.0
                        && lines.weeding_distance > 0.0
                    {
                        // The reference application weeds the authored and supplemental stations together.
                        let supplied = supplement(line, lines.maximum_distance, spatial);
                        weed_by(&supplied, lines.weeding_distance, lines.weeding_angle, spatial, |station| station.0)
                    } else {
                        let retained = weed(line, lines.weeding_distance, lines.weeding_angle, spatial);
                        supplement(&retained, lines.maximum_distance, spatial)
                    };
                    for (point, supplied) in stations {
                        if supplied || self.vertex_at(point).is_none() {
                            // A supplementing point on a vertex leaves it as it
                            // is; a station near a kept vertex is dropped for it.
                            ids.extend(self.vertex_near(point).or_else(|| self.insert(point, false)));
                        } else {
                            ids.extend(self.insert(point, false));
                        }
                    }
                    ids.dedup();
                }
            }
            for w in ids.windows(2) {
                if kind.is_some() {
                    self.force_crossing(w[0], w[1]);
                } else {
                    self.force(w[0], w[1]);
                }
            }
        }
    }

    fn boundary(&mut self, boundary_type: TinBoundaryType, non_destructive: bool, lines: &TinLines) {
        for line in &lines.polylines {
            if line.len() < 3 {
                continue;
            }
            let polygon = if same_plan(line[0], line[line.len() - 1]) { line[..line.len() - 1].to_vec() } else { line.clone() };
            if boundary_type == TinBoundaryType::DataClip {
                self.clip = Some(polygon);
                continue;
            }
            if non_destructive {
                self.drape(&polygon, true);
            }
            for t in 0..self.triangles.len() {
                let tri = self.triangles[t].map(|v| self.vertices[v]);
                let centre = Vector3::new((tri[0].x + tri[1].x + tri[2].x) / 3.0, (tri[0].y + tri[1].y + tri[2].y) / 3.0, 0.0);
                let all_in = tri.iter().all(|&p| {
                    inside(&polygon, p) || polygon.iter().enumerate().any(|(i, &a)| {
                        same_plan(a, p)
                            || (boundary_type == TinBoundaryType::Outer && !non_destructive
                                && on_segment(a, polygon[(i + 1) % polygon.len()], p))
                    })
                });
                let any_in = inside(&polygon, centre);
                match boundary_type {
                    // A triangle whose corners all lie on a concave
                    // outline can still span its notch: its centre tells.
                    TinBoundaryType::Outer => self.hidden[t] |= if non_destructive { !any_in } else { !(all_in && any_in) },
                    TinBoundaryType::Hide => self.hidden[t] |= if non_destructive { any_in } else { all_in },
                    TinBoundaryType::Show => {
                        if any_in {
                            self.hidden[t] = false;
                        }
                    }
                    TinBoundaryType::DataClip => {}
                }
            }
        }
    }

    /// Removes vertex `i` and fills its hole.
    fn remove(&mut self, i: usize) {
        let around: Vec<usize> = (0..self.triangles.len()).filter(|t| self.triangles[*t].contains(&i)).collect();
        if around.is_empty() {
            return;
        }
        // The hole's outline: the far edge of every triangle around `i`, chained.
        let mut next = HashMap::new();
        let hidden = around.iter().all(|t| self.hidden[*t]);
        for t in &around {
            let tri = self.triangles[*t];
            let Some(k) = tri.iter().position(|v| *v == i) else { continue };
            next.insert(tri[(k + 1) % 3], tri[(k + 2) % 3]);
        }
        let Some(&first) = next.keys().min() else { return };
        let mut ring = vec![first];
        while let Some(&n) = next.get(ring.last().unwrap()) {
            if n == first || ring.len() > next.len() {
                break;
            }
            ring.push(n);
        }
        for t in around.iter().rev() {
            self.drop_triangle(*t);
        }
        self.fixed.retain(|(a, b)| *a != i && *b != i, &self.vertices);
        let mut made = Vec::new();
        // Ears in order of the power of the removed point to their circle
        // (the highest is a Delaunay ear), the first in the outline on a tie.
        let removed = self.vertices[i];
        while ring.len() > 3 {
            let n = ring.len();
            let v = &self.vertices;
            let power = |k: usize| -> Option<f64> {
                let (a, b, c) = (v[ring[(k + n - 1) % n]], v[ring[k]], v[ring[(k + 1) % n]]);
                if orient(a, b, c) <= EPS || ring.iter().any(|p| ![ring[(k + n - 1) % n], ring[k], ring[(k + 1) % n]].contains(p) && orient(a, b, v[*p]) > 0.0 && orient(b, c, v[*p]) > 0.0 && orient(c, a, v[*p]) > 0.0) {
                    return None;
                }
                let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
                let (a2, b2, c2) = (a.x * a.x + a.y * a.y, b.x * b.x + b.y * b.y, c.x * c.x + c.y * c.y);
                let ux = (a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / d;
                let uy = (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / d;
                let r2 = (a.x - ux).powi(2) + (a.y - uy).powi(2);
                Some((removed.x - ux).powi(2) + (removed.y - uy).powi(2) - r2)
            };
            let Some(k) = (0..n).filter_map(|k| power(k).map(|p| (k, p))).fold(None, |best: Option<(usize, f64)>, (k, p)| match best {
                Some((_, b)) if b >= p - 1e-9 => best,
                _ => Some((k, p)),
            }).map(|b| b.0) else {
                break;
            };
            let (a, c) = (ring[(k + n - 1) % n], ring[(k + 1) % n]);
            self.push([a, ring[k], c], hidden);
            made.push((a, c));
            ring.remove(k);
        }
        if ring.len() == 3 {
            self.push([ring[0], ring[1], ring[2]], hidden);
        }
        self.legalize(made);
    }

    /// The edge nearest plan point `p`.
    fn edge_at(&self, p: Vector2) -> Option<(usize, usize)> {
        let q = Vector3::new(p.x, p.y, 0.0);
        let dist = |u: usize, v: usize| {
            let (s, e) = (self.vertices[u], self.vertices[v]);
            let len2 = (e.x - s.x).powi(2) + (e.y - s.y).powi(2);
            let t = (((q.x - s.x) * (e.x - s.x) + (q.y - s.y) * (e.y - s.y)) / len2).clamp(0.0, 1.0);
            (s.x + (e.x - s.x) * t - q.x).hypot(s.y + (e.y - s.y) * t - q.y)
        };
        self.edges.keys().copied().filter(|(a, b)| a < b).min_by(|(a, b), (c, d)| dist(*a, *b).total_cmp(&dist(*c, *d)))
    }

    /// Inserts data points, unless a data clip leaves them out.
    fn add(&mut self, p: Vector3) -> Option<usize> {
        if self.clip.as_ref().is_some_and(|c| !inside(c, p)) {
            return None;
        }
        self.insert(p, false)
    }

    /// Move the corners before inserting a definition's vertices. An inverted
    /// triangle identifies a change needed in the outer triangulation.
    fn move_corners(&mut self, &[lo, hi]: &[Vector3; 2]) -> Option<()> {
        let old = &self.vertices[..4];
        // A paste can put vertices just outside its inputs at the wall.
        let left = old[0].x.min(lo.x - CORNER_MARGIN);
        let right = old[1].x.max(hi.x + CORNER_MARGIN);
        let bottom = old[0].y.min(lo.y - CORNER_MARGIN);
        let top = old[2].y.max(hi.y + CORNER_MARGIN);
        let corners = [
            Vector3::new(left, bottom, old[0].z),
            Vector3::new(right, bottom, old[1].z),
            Vector3::new(right, top, old[2].z),
            Vector3::new(left, top, old[3].z),
        ];
        if corners == self.vertices[..4] {
            return Some(());
        }

        let outer = |tri: &[usize; 3]| tri.iter().any(|&v| v < 4);
        let inverted = self.triangles.iter().any(|tri| {
            if !outer(tri) {
                return false;
            }
            let [a, b, c] = tri.map(|v| corners.get(v).copied().unwrap_or(self.vertices[v]));
            orient(a, b, c) <= 0.0
        });
        if !inverted {
            self.vertices[..4].copy_from_slice(&corners);
            return Some(());
        }

        // A mark is provisional when its edge has no incident real face.
        // Keep it as an edge through the repair, then drop the mark before
        // the new points can make those corner-backed faces real.
        let provisional = |a, b| {
            self.crossing == TinCrossingElevation::UseNone
                && a >= 4
                && b >= 4
                && [(a, b), (b, a)].iter().all(|edge| {
                    self.edges
                        .get(edge)
                        .is_some_and(|&face| outer(&self.triangles[face]))
                })
        };
        let mut remap = vec![usize::MAX; self.vertices.len()];
        for (i, mapped) in remap[..4].iter_mut().enumerate() {
            *mapped = i;
        }
        let mut points = Vec::new();
        for (i, mapped) in remap.iter_mut().enumerate().skip(4) {
            if self.used(i) {
                *mapped = 4 + points.len();
                points.push(self.vertices[i]);
            }
        }
        let start = triangulate_with_corners(corners, &points);
        let mut rebuilt = Self::new(start.vertices, start.triangles);

        let mut real_edges = Vec::new();
        let face_key = |mut tri: [usize; 3]| {
            tri.sort_unstable();
            tri
        };
        let mut prev_hidden = HashMap::new();
        for (&tri, &hidden) in self.triangles.iter().zip(&self.hidden) {
            let [a, b, c] = tri.map(|i| remap[i]);
            prev_hidden.insert(face_key([a, b, c]), hidden);
            if !outer(&tri) {
                real_edges.extend([key(a, b), key(b, c), key(c, a)]);
            }
        }
        real_edges.sort_unstable();
        real_edges.dedup();
        let mut authored: Vec<_> = self
            .fixed
            .iter()
            .copied()
            .filter(|&(a, b)| self.edges.contains_key(&(a, b)) || self.edges.contains_key(&(b, a)))
            .map(|(a, b)| (key(remap[a], remap[b]), provisional(a, b)))
            .collect();
        authored.sort_unstable();
        // The outer cavity can span several triangles. Re-triangulate with
        // every real face edge and authored edge held as a constraint.
        let edge_present = |mesh: &Self, a, b| {
            mesh.edges.contains_key(&(a, b)) || mesh.edges.contains_key(&(b, a))
        };
        for &(a, b) in real_edges
            .iter()
            .chain(authored.iter().map(|(edge, _)| edge))
        {
            if !edge_present(&rebuilt, a, b) {
                rebuilt.force(a, b);
                if !edge_present(&rebuilt, a, b) {
                    return None;
                }
            }
            rebuilt.fixed.insert((a, b), &rebuilt.vertices);
        }
        let hide_outer = self
            .triangles
            .iter()
            .zip(&self.hidden)
            .filter(|(tri, _)| outer(tri))
            .all(|(_, hidden)| *hidden);
        for (tri, hidden) in rebuilt.triangles.iter().zip(&mut rebuilt.hidden) {
            let [a, b, c] = tri.map(|v| rebuilt.vertices[v]);
            if orient(a, b, c) <= 0.0 {
                return None;
            }
            *hidden = prev_hidden
                .remove(&face_key(*tri))
                .unwrap_or(outer(tri) && hide_outer);
        }
        if prev_hidden.keys().any(|tri| !outer(tri)) {
            return None;
        }
        let mut fixed = Fixed::new(Cells::<usize>::size_for(&rebuilt.vertices));
        for (edge, provisional) in authored {
            if !provisional {
                fixed.insert(edge, &rebuilt.vertices);
            }
        }
        rebuilt.fixed = fixed;
        rebuilt.crossing = self.crossing;
        rebuilt.clip = self.clip.take();
        rebuilt.set_cell_size(self.cell_size);
        *self = rebuilt;
        Some(())
    }

    /// Pastes surfaces on (their drawn triangles, in order): the overlay of
    /// the mesh's drawn triangles and the pasted ones, each winning over the
    /// ones before it wherever it is (`merge::overlay`, keep new, with its
    /// 1 mm wall at the pasted edge), becomes the mesh, spanning `extent` (every
    /// position the definitions bring in). Its edges are fixed, so later
    /// definitions split the pasted triangles rather than flip them, and
    /// the pasted outline stays. `None` when the overlay is refused.
    fn paste(&mut self, pasted: &[&[[Vector3; 3]]], extent: &[Vector3], unit: f64) -> Option<()> {
        let base: Vec<[Vector3; 3]> = self.triangles.iter().zip(&self.hidden).filter(|(t, h)| !**h && t.iter().all(|v| *v >= 4)).map(|(t, _)| t.map(|v| self.vertices[v])).collect();
        let mut sources = if base.is_empty() { Vec::new() } else { vec![base] };
        sources.extend(pasted.iter().map(|p| p.to_vec()));
        let (vertices, triangles, hidden) = crate::overlay::overlay(&sources, crate::overlay::MergeKeep::Last, unit).ok()?;
        let (tin, hidden) = crate::stored::triangulation_within(&vertices, &triangles, &hidden, extent).ok()?;
        let mut mesh = Mesh::new(tin.vertices, Vec::new());
        for (tri, h) in tin.triangles.into_iter().zip(hidden) {
            if tri.iter().all(|v| *v >= 4) {
                for k in 0..3 {
                    mesh.fixed.insert(key(tri[k], tri[(k + 1) % 3]), &mesh.vertices);
                }
            }
            mesh.push(tri, h);
        }
        mesh.crossing = self.crossing;
        mesh.clip = self.clip.take();
        mesh.set_cell_size(self.cell_size);
        *self = mesh;
        Some(())
    }

    fn apply(&mut self, operation: &TinOperation) -> Option<()> {
        match operation {
            TinOperation::AddPoints(points) | TinOperation::DrawingObjects { object_type: 0, points, .. } => {
                for p in points {
                    self.add(*p);
                }
            }
            TinOperation::DrawingObjects { points, maintain_edges, .. } => {
                let ids: Vec<Option<usize>> = points.iter().map(|p| self.add(*p)).collect();
                if *maintain_edges {
                    for w in ids.chunks(2) {
                        if let [Some(a), Some(b)] = w {
                            self.force(*a, *b);
                        }
                    }
                }
            }
            // An edit, not data: a data clip does not apply.
            TinOperation::AddVertex(p) => {
                self.insert(*p, false);
            }
            TinOperation::Breaklines(kind, lines) => self.lines(lines, Some(*kind)),
            TinOperation::Contours(lines) => self.lines(lines, None),
            TinOperation::Boundary { boundary_type, non_destructive, lines } => self.boundary(*boundary_type, *non_destructive, lines),
            TinOperation::DeleteVertex(p) => {
                if let Some(i) = self.vertex_at(Vector3::new(p.x, p.y, 0.0)) {
                    self.remove(i);
                }
            }
            TinOperation::MoveVertex { from, to } => {
                let from = Vector3::new(from.x, from.y, 0.0);
                if let Some(i) = self.vertex_at(from) {
                    let to = Vector3::new(to.x, to.y, self.vertices[i].z);
                    self.move_corners(&[to; 2])?;
                    let i = self.vertex_at(from)?;
                    self.remove(i);
                    self.insert(to, false);
                }
            }
            TinOperation::VertexElevation(p) => {
                if let Some(i) = self.vertex_at(*p) {
                    self.vertices[i].z = p.z;
                }
            }
            TinOperation::SwapEdge(p) => {
                if let Some((a, b)) = self.edge_at(*p) {
                    if let Some((x, y)) = self.flip(a, b).or_else(|| self.flip(b, a)) {
                        self.fixed.insert(key(x, y), &self.vertices);
                    }
                }
            }
            TinOperation::AddLine(a, b) => {
                if let (Some(a), Some(b)) = (self.vertex_at(Vector3::new(a.x, a.y, 0.0)), self.vertex_at(Vector3::new(b.x, b.y, 0.0))) {
                    self.force(a, b);
                }
            }
            TinOperation::DeleteLine(p) => {
                if let Some((a, b)) = self.edge_at(*p) {
                    for t in 0..self.triangles.len() {
                        let tri = self.triangles[t];
                        if tri.contains(&a) && tri.contains(&b) {
                            self.hidden[t] = true;
                        }
                    }
                }
            }
            TinOperation::Raise(d) => {
                for v in self.vertices.iter_mut().skip(4) {
                    v.z += d;
                }
            }
            _ => {}
        }
        Some(())
    }
}

/// Add evenly spaced plan stations along the original segments. Keep their
/// provenance because a supplemental vertex never overwrites an existing one.
fn supplement(line: &[Vector3], maximum_distance: f64, spatial: bool) -> Vec<(Vector3, bool)> {
    let mut stations = Vec::with_capacity(line.len());
    for (index, &point) in line.iter().enumerate() {
        if index > 0 && maximum_distance > 0.0 {
            let previous = line[index - 1];
            let delta = point - previous;
            let plan = delta.x.hypot(delta.y);
            let length = if spatial { plan.hypot(delta.z) } else { plan };
            let segments = ((length / maximum_distance).ceil() as usize).max(1);
            for step in 1..segments {
                let proportion = step as f64 / segments as f64;
                stations.push((previous + delta * proportion, true));
            }
        }
        stations.push((point, false));
    }
    stations
}

/// The triangulation of `definitions` (the four bounding corners first,
/// then the vertices in use) and the hidden flag of each triangle.
/// Weeding of a breakline: an inner vertex goes when the two segments
/// through it (from the last vertex kept) are shorter together than
/// `distance` and the chord replacing them misses it, seen from either
/// end, by less than `angle` degrees. Measured against the reference application
/// (acadrust#895): the thresholds of its sweep fall exactly there.
fn weed(line: &[Vector3], distance: f64, angle: f64, spatial: bool) -> Vec<Vector3> {
    weed_by(line, distance, angle, spatial, |point| point)
}

fn weed_by<T: Copy>(line: &[T], distance: f64, angle: f64, spatial: bool, point: impl Fn(T) -> Vector3) -> Vec<T> {
    let length = |a: Vector3, b: Vector3| {
        let plan = (b.x - a.x).hypot(b.y - a.y);
        if spatial { plan.hypot(b.z - a.z) } else { plan }
    };
    // Angle at `a` between the directions to `b` and to `c`, in degrees.
    let apart = |a: Vector3, b: Vector3, c: Vector3| {
        let turn = (c.y - a.y).atan2(c.x - a.x) - (b.y - a.y).atan2(b.x - a.x);
        turn.sin().atan2(turn.cos()).abs().to_degrees()
    };
    let mut kept: Vec<T> = Vec::with_capacity(line.len());
    for (k, station) in line.iter().copied().enumerate() {
        let v = point(station);
        if let (Some(&a), Some(&b)) = (kept.last(), line.get(k + 1)) {
            let (a, b) = (point(a), point(b));
            if length(a, v) + length(v, b) < distance {
                let redundant = if angle == 0.0 {
                    // The reference application treats the turn as zero when the normalized dot product
                    // rounds to one. Use XYZ so a meaningful elevation kink still stays.
                    let before = v - a;
                    let after = b - v;
                    let dot = before.dot(&after);
                    dot > 0.0 && dot >= before.length() * after.length()
                } else {
                    apart(a, b, v).max(apart(b, a, v)) < angle
                };
                if redundant {
                    continue;
                }
            }
        }
        kept.push(station);
    }
    kept
}

pub fn build(definitions: &[TinDefinition]) -> Option<(Triangulation, Vec<bool>)> {
    build_with(definitions, TinCrossingElevation::UseNone)
}

/// [`build`] with breaklines crossing fixed edges under `crossing`.
pub fn build_with(definitions: &[TinDefinition], crossing: TinCrossingElevation) -> Option<(Triangulation, Vec<bool>)> {
    build_pasting(definitions, crossing, &[], 1.0)
}

/// A plan cell size for the searches by position: the median plan
/// distance between consecutive stations of the lines, else the spacing of
/// the points spread over their extent, kept between 1/100000 and 1/128 of
/// the extent. Only speed depends on it.
fn cell_size(definitions: &[TinDefinition], [low, high]: &[Vector3; 2]) -> f64 {
    let extent = (high.x - low.x).max(high.y - low.y);
    let mut gaps: Vec<f64> = Vec::new();
    let mut points = 0usize;
    for d in definitions {
        match &d.operation {
            TinOperation::Breaklines(_, l) | TinOperation::Contours(l) | TinOperation::Boundary { lines: l, .. } => {
                for line in &l.polylines {
                    gaps.extend(line.windows(2).map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y)).filter(|g| *g > 0.0 && g.is_finite()));
                }
            }
            TinOperation::AddPoints(p) | TinOperation::DrawingObjects { points: p, .. } => points += p.len(),
            _ => {}
        }
    }
    let size = if gaps.is_empty() {
        let area = (high.x - low.x).max(f64::MIN_POSITIVE) * (high.y - low.y).max(f64::MIN_POSITIVE);
        (area / points.max(1) as f64).sqrt()
    } else {
        let mid = gaps.len() / 2;
        *gaps.select_nth_unstable_by(mid, |a, b| a.total_cmp(b)).1
    };
    if extent.is_finite() && extent > 0.0 {
        size.clamp(extent / 100_000.0, extent / 128.0)
    } else {
        1.0
    }
}

/// [`build_with`] with each paste definition's surface: `pasted` holds,
/// per definition, the drawn triangles of the surfaces it pastes in order
/// (one surface, or a composite's members; none for the other definitions,
/// and a paste without any changes nothing), `unit` the metres per drawing
/// unit (the wall at a pasted edge is 1 mm). Consecutive pastes are one
/// overlay, so a stack of surfaces is cut once, from the surfaces
/// themselves.
pub fn build_pasting(definitions: &[TinDefinition], crossing: TinCrossingElevation, pasted: &[Vec<Vec<[Vector3; 3]>>], unit: f64) -> Option<(Triangulation, Vec<bool>)> {
    let pasted_at = |i: usize| pasted.get(i).filter(|p| p.iter().any(|s| !s.is_empty()) && matches!(definitions[i].operation, TinOperation::PasteSurface));
    // Only positions introduced so far span the corners.
    let mut extent: Option<[Vector3; 2]> = None;
    let mut extents = Vec::with_capacity(definitions.len());
    for (i, d) in definitions.iter().enumerate() {
        let mut include = |p: &Vector3| {
            let [low, high] = extent.get_or_insert([*p; 2]);
            *low = Vector3::new(low.x.min(p.x), low.y.min(p.y), low.z.min(p.z));
            *high = Vector3::new(high.x.max(p.x), high.y.max(p.y), high.z.max(p.z));
        };
        if let Some(p) = pasted_at(i) {
            p.iter().flatten().flatten().for_each(&mut include);
        }
        match &d.operation {
            TinOperation::AddPoints(p) | TinOperation::DrawingObjects { points: p, .. } => p.iter().for_each(include),
            TinOperation::AddVertex(p) => include(p),
            TinOperation::Breaklines(_, l) | TinOperation::Contours(l) => l.polylines.iter().flatten().for_each(include),
            _ => {}
        }
        extents.push(extent);
    }
    let first_extent = extents.iter().flatten().next()?;
    // A first list of points distinct in plan is triangulated in one pass
    // (the same Delaunay triangulation the insertions below make, without
    // their per-point scans of the whole mesh).
    let mut seen = HashSet::new();
    let seed: Vec<Vector3> = match definitions.first().map(|d| &d.operation) {
        Some(TinOperation::AddPoints(p)) if p.iter().all(|q| seen.insert((q.x.to_bits(), q.y.to_bits()))) => p.clone(),
        // Drawing points, as their insertions one by one give them: a
        // point at a position in plan already taken gives that vertex its
        // elevation.
        Some(TinOperation::DrawingObjects { object_type: 0, points, .. }) => {
            let mut at: HashMap<(u64, u64), usize> = HashMap::new();
            let mut seed: Vec<Vector3> = Vec::new();
            for q in points {
                match at.entry((q.x.to_bits(), q.y.to_bits())) {
                    std::collections::hash_map::Entry::Occupied(e) => seed[*e.get()].z = q.z,
                    std::collections::hash_map::Entry::Vacant(e) => {
                        e.insert(seed.len());
                        seed.push(*q);
                    }
                }
            }
            seed
        }
        _ => Vec::new(),
    };
    // XY bounds follow the operations. Keep the four corner elevations at
    // the overall extrema, with the lower two at the lowest.
    let start = triangulate_in(first_extent, &seed);
    let [low, high] = extent?;
    let mut vertices = start.vertices;
    for (k, c) in vertices[..4].iter_mut().enumerate() {
        c.z = if k < 2 { low.z } else { high.z };
    }
    let mut mesh = Mesh::new(vertices, start.triangles);
    mesh.crossing = crossing;
    mesh.set_cell_size(cell_size(definitions, &[low, high]));
    let mut i = usize::from(!seed.is_empty());
    while i < definitions.len() {
        let mut run: Vec<&[[Vector3; 3]]> = Vec::new();
        while let Some(p) = pasted_at(i) {
            run.extend(p.iter().filter(|s| !s.is_empty()).map(|s| s.as_slice()));
            i += 1;
        }
        if run.is_empty() {
            mesh.move_corners(extents[i].as_ref().unwrap_or(first_extent))?;
            mesh.apply(&definitions[i].operation)?;
            i += 1;
        } else {
            mesh.paste(&run, extents[i - 1].as_ref()?, unit)?;
        }
    }
    // Keep the corners and the vertices in use, in order.
    let used: HashSet<usize> = mesh.triangles.iter().flatten().copied().collect();
    let mut index = vec![usize::MAX; mesh.vertices.len()];
    let mut vertices = Vec::new();
    for (i, v) in mesh.vertices.iter().enumerate() {
        if i < 4 || used.contains(&i) {
            index[i] = vertices.len();
            vertices.push(*v);
        }
    }
    let triangles: Vec<[usize; 3]> = mesh.triangles.iter().map(|t| t.map(|v| index[v])).collect();
    let hidden = mesh.triangles.iter().zip(&mesh.hidden).map(|(t, h)| *h || t.iter().any(|v| *v < 4)).collect();
    (vertices.len() >= 7).then_some((Triangulation { vertices, triangles }, hidden))
}

#[cfg(test)]
#[path = "tin_crossing_tests.rs"]
mod crossing_tests;

#[cfg(test)]
mod tests {
    #[test]
    fn snapping_near_a_fixed_edge_keeps_triangle_orientation() {
        let v = Vector3::new;
        let mut mesh = Mesh::new(vec![v(0.0, 0.0, 0.0), v(2.0, 0.0, 0.0), v(5.0, -0.00001, 0.0), v(0.0, 1.0, 0.0)], vec![[0, 1, 3], [1, 0, 2]]).with_fixed([(0, 1)]);

        assert_eq!(mesh.insert(v(1.0, 0.00005, 0.7), false), Some(4));
        assert!(mesh.triangles.iter().all(|triangle| {
            let [a, b, c] = triangle.map(|index| mesh.vertices[index]);
            orient(a, b, c) > 0.0
        }), "TIN insertion must keep all faces counterclockwise");
        assert!(mesh.fixed.contains(&(0, 1)));
    }

    use super::*;

    /// acadrust#979: the translated 45-degree wall has two nearly cocircular
    /// panels. For these source orders the reference application reports 6 ft at both
    /// midpoints. The old absolute predicate misses the second diagonal.
    #[test]
    fn translated_narrow_wall_preserves_native_midpoint_heights() {
        let (sin, cos) = (45_f64 * std::f64::consts::PI / 180.0).sin_cos();
        let point = |x, y, z| Vector3::new(
            500000.0 + cos * x - sin * y,
            1500000.0 + sin * x + cos * y,
            z,
        );
        let def = |operation| TinDefinition { operation };
        for (reverse_toe, reverse_top, top_first) in [
            (false, false, true),
            (false, true, false),
            (false, true, true),
            (true, true, false),
        ] {
            let mut toe = vec![point(0.0, 0.0, 2.0), point(4.0, 0.0, 0.0), point(8.0, 0.0, 2.0)];
            let mut top = vec![point(0.0, 0.01, 10.0), point(4.0, 0.01, 10.0), point(8.0, 0.01, 10.0)];
            if reverse_toe {
                toe.reverse();
            }
            if reverse_top {
                top.reverse();
            }
            let support = vec![point(-2.0, -2.0, 2.0), point(10.0, -2.0, 2.0), point(10.0, 2.0, 10.0), point(-2.0, 2.0, 10.0)];
            let (tin, hidden) = build(&[
                def(TinOperation::AddPoints(support)),
                def(TinOperation::Breaklines(TinBreaklineType::Standard, TinLines {
                    polylines: if top_first { vec![top, toe] } else { vec![toe, top] },
                    mid_ordinate: 0.1,
                    maximum_distance: 5.0,
                    weeding_distance: 5.0,
                    weeding_angle: 0.0,
                })),
            ]).unwrap();
            let faces = tin.triangles.iter().zip(&hidden).filter(|(_, hidden)| !**hidden);
            assert_eq!(faces.clone().count(), 14);
            for x in [2.0, 6.0] {
                let at = point(x, 0.005, 0.0);
                let z = faces.clone().find_map(|(face, _)| {
                    let [a, b, c] = face.map(|i| tin.vertices[i]);
                    let area = orient(a, b, c);
                    let weights = [orient(b, c, at) / area, orient(c, a, at) / area, orient(a, b, at) / area];
                    weights.iter().all(|weight| *weight >= -1e-8)
                        .then_some(a.z * weights[0] + b.z * weights[1] + c.z * weights[2])
                }).expect("sample is inside a visible triangle");
                assert!((z - 6.0).abs() < 1e-6, "toe reversed {reverse_toe}, top reversed {reverse_top}, top first {top_first}, x={x}: {z}");
            }
        }
    }

    #[test]
    fn destructive_outer_keeps_faces_on_pre_noded_boundary_edges() {
        let v = Vector3::new;
        let def = |operation| TinDefinition { operation };
        let ring = vec![v(0.0, 0.0, 10.0), v(4.0, 0.0, 10.0),
                        v(4.0, 4.0, 10.0), v(0.0, 4.0, 10.0)];
        let points = (0..=4).flat_map(|x| (0..=4).map(move |y| v(x.into(), y.into(), 10.0))).collect();
        let (tin, hidden) = build(&[
            def(TinOperation::AddPoints(points)),
            def(TinOperation::Boundary {
                boundary_type: TinBoundaryType::Outer,
                non_destructive: false,
                lines: TinLines { polylines: vec![ring], mid_ordinate: 1.0,
                    maximum_distance: 0.0, weeding_distance: 0.0, weeding_angle: 0.0 },
            }),
        ]).unwrap();
        let area = tin.triangles.iter().zip(hidden).filter(|(_, hidden)| !hidden)
            .map(|(face, _)| {
                let [a, b, c] = face.map(|i| tin.vertices[i]);
                orient(a, b, c).abs() / 2.0
            }).sum::<f64>();
        assert!((area - 16.0).abs() < 1e-9, "expected 16 square units, got {area}");
    }

    /// acadrust#896: a vertex of the second line 0.000075 off the first
    /// line's short edge splits it, so both its edges are kept; 0.0002 off
    /// it does not.
    #[test]
    fn a_breakline_vertex_next_to_a_fixed_edge_splits_it() {
        let v = Vector3::new;
        let def = |operation| TinDefinition { operation };
        let line = |pl: Vec<Vector3>| TinOperation::Breaklines(TinBreaklineType::Standard, TinLines { polylines: vec![pl], mid_ordinate: 0.1, maximum_distance: 0.0, weeding_distance: 0.0, weeding_angle: 0.0 });
        // (offset, second line first, short edge omitted and the second's kept)
        for (off, reversed, split) in [(0.000075, false, true), (0.0002, false, false), (0.000075, true, true)] {
            let first = vec![v(-3.0, -0.12, 0.0), v(-0.2, off, 0.0), v(0.3, off, 0.0), v(3.0, -0.12, 0.0)];
            let second = vec![v(-4.0, 0.2, 0.3), v(0.0, 0.0, 0.3), v(4.0, 0.2, 0.3)];
            let support = vec![v(-6.0, -3.0, 0.0), v(6.0, -3.0, 0.0), v(6.0, 3.0, 0.3), v(-6.0, 3.0, 0.3)];
            let lines = if reversed { [def(line(second)), def(line(first))] } else { [def(line(first)), def(line(second))] };
            let (tin, hidden) = build(&[&[def(TinOperation::AddPoints(support))][..], &lines[..]].concat()).unwrap();
            let at = |x: f64, y: f64| tin.vertices.iter().position(|p| p.x == x && p.y == y).unwrap();
            let edge = |a: usize, b: usize| tin.triangles.iter().zip(&hidden).any(|(t, h)| !h && t.contains(&a) && t.contains(&b));
            let (s, m, e) = (at(-4.0, 0.2), at(0.0, 0.0), at(4.0, 0.2));
            assert_eq!((edge(at(-0.2, off), at(0.3, off)), edge(s, m) && edge(m, e)), (!split, split), "{off} {reversed}");
        }
    }

    /// acadrust#1095: the reference application drops a breakline station less than
    /// 0.0001 (plan) from a station it kept, measuring from the kept one,
    /// across the lines of one definition too, at any offset.
    #[test]
    fn a_station_next_to_a_kept_one_is_dropped() {
        let def = |operation| TinDefinition { operation };
        for (ox, oy) in [(0.0, 0.0), (500000.0, 1500000.0)] {
            let v = |x: f64, y: f64, z: f64| Vector3::new(ox + x, oy + y, z);
            let support = vec![v(-200.0, -100.0, 0.0), v(200.0, -100.0, 0.0), v(200.0, 100.0, 2.0), v(-200.0, 100.0, 2.0)];
            // (lines, stations kept, stations dropped)
            type Stations = Vec<(f64, f64)>;
            let cases: [(Vec<Vec<Vector3>>, Stations, Stations); 3] = [
                (vec![vec![v(-150.0, -50.0, 0.0), v(0.0, 0.0, 1.0), v(6e-5, 0.0, 1.0), v(1.2e-4, 0.0, 1.0), v(150.0, 50.0, 0.0)]], vec![(0.0, 0.0), (1.2e-4, 0.0)], vec![(6e-5, 0.0)]),
                (vec![vec![v(-150.0, -50.0, 0.0), v(0.0, 0.0, 1.0), v(1.05e-4, 0.0, 1.0), v(150.0, 50.0, 0.0)]], vec![(0.0, 0.0), (1.05e-4, 0.0)], vec![]),
                (vec![vec![v(-150.0, -60.0, 0.0), v(0.0, 10.0, 1.0), v(150.0, -60.0, 0.0)], vec![v(-150.0, 80.0, 0.0), v(5e-5, 10.0, 1.0), v(150.0, 80.0, 0.0)]], vec![(0.0, 10.0)], vec![(5e-5, 10.0)]),
            ];
            for (polylines, kept, dropped) in cases {
                let lines = TinLines { polylines, mid_ordinate: 0.1, maximum_distance: 0.0, weeding_distance: 0.0, weeding_angle: 0.0 };
                let (tin, _) = build(&[def(TinOperation::AddPoints(support.clone())), def(TinOperation::Breaklines(TinBreaklineType::Standard, lines))]).unwrap();
                let has = |(x, y): (f64, f64)| tin.vertices.iter().any(|p| p.x == ox + x && p.y == oy + y);
                assert!(kept.iter().all(|p| has(*p)), "kept {kept:?} at {ox}");
                assert!(!dropped.iter().any(|p| has(*p)), "dropped {dropped:?} at {ox}");
            }
        }
    }

    /// acadrust#898: a point in a 0.00025 wide strip between two fixed
    /// edges splits the nearer one only below a quarter of the width
    /// (the reference application's sweep); (lower kept, upper kept) by the point's y.
    #[test]
    fn a_point_in_a_narrow_strip_splits_only_the_much_nearer_edge() {
        let v = Vector3::new;
        let def = |operation| TinDefinition { operation };
        let line = |pl: Vec<Vector3>| TinOperation::Breaklines(TinBreaklineType::Standard, TinLines { polylines: vec![pl], mid_ordinate: 0.1, maximum_distance: 0.0, weeding_distance: 0.0, weeding_angle: 0.0 });
        for (y, kept) in [(0.00006, (false, true)), (0.000095, (true, true)), (0.00013, (true, true)), (0.000165, (true, true)), (0.0002, (true, false))] {
            let support = vec![v(-6.0, -3.0, 0.0), v(6.0, -3.0, 0.0), v(6.0, 3.0, 0.3), v(-6.0, 3.0, 0.3)];
            let defs = [
                def(TinOperation::AddPoints(support)),
                def(line(vec![v(-3.0, 0.0, 0.0), v(3.0, 0.0, 0.0)])),
                def(line(vec![v(-3.0, 0.00025, 1.0), v(3.0, 0.00025, 1.0)])),
                def(TinOperation::AddPoints(vec![v(0.0, y, 0.3)])),
            ];
            let (tin, hidden) = build(&defs).unwrap();
            let at = |x: f64, y: f64| tin.vertices.iter().position(|p| p.x == x && p.y == y).unwrap();
            let edge = |a: usize, b: usize| tin.triangles.iter().zip(&hidden).any(|(t, h)| !h && t.contains(&a) && t.contains(&b));
            assert_eq!((edge(at(-3.0, 0.0), at(3.0, 0.0)), edge(at(-3.0, 0.00025), at(3.0, 0.00025))), kept, "{y}");
        }
    }

    #[test]
    fn weeding_matches_the_measured_thresholds() {
        let v = |x, y| Vector3::new(x, y, 10.0);
        let line = [v(3.0, 5.0), v(3.2, 5.002), v(8.0, 5.0), v(8.0, 8.0)];
        // (distance, angle, vertices kept), from acadrust#895.
        for (distance, angle, kept) in [
            (0.0, 0.0, 4),
            (5.0, 0.26, 4),
            (4.99, 15.0, 4),
            (5.0, 15.0, 4),
            (5.01, 15.0, 3),
            (6.0, 15.0, 3),
            (100.0, 0.01, 4),
            (100.0, 0.6, 3),
            (100.0, 89.9, 2),
            (100.0, 90.0, 2),
            (0.0, 90.0, 4),
        ] {
            assert_eq!(weed(&line, distance, angle, true).len(), kept, "{distance} {angle}");
        }
    }

    #[test]
    fn zero_angle_weeding_drops_only_redundant_3d_stations() {
        let v = Vector3::new;
        let def = |operation| TinDefinition { operation };
        let support = vec![
            v(-3.0, -3.0, 10.0),
            v(15.0, -3.0, 10.0),
            v(15.0, 3.0, 10.0),
            v(-3.0, 3.0, 10.0),
        ];
        for (name, b, c, d, preserves_b) in [
            ("flat", v(1.0, 0.0, 10.0), v(2.0, 0.0, 10.0), v(12.0, 0.0, 10.0), false),
            ("slope", v(1.0, 0.0, 10.1), v(2.0, 0.0, 10.2), v(12.0, 0.0, 11.2), false),
            ("elevation kink", v(1.0, 0.0, 10.5), v(2.0, 0.0, 10.0), v(12.0, 0.0, 10.0), true),
            ("plan bend", v(1.0, 0.000001, 10.0), v(2.0, 0.0, 10.0), v(12.0, 0.0, 10.0), true),
        ] {
            for distance in [0.0, 5.0] {
                let line = TinLines {
                    polylines: vec![vec![v(0.0, 0.0, 10.0), b, c, d]],
                    mid_ordinate: 0.1,
                    maximum_distance: 0.0,
                    weeding_distance: distance,
                    weeding_angle: 0.0,
                };
                let defs = [
                    def(TinOperation::AddPoints(support.clone())),
                    def(TinOperation::Breaklines(TinBreaklineType::Standard, line)),
                ];
                let (tin, hidden) = build(&defs).unwrap();
                let visible = tin.triangles.iter().zip(&hidden).filter(|(_, h)| !**h);
                let has_b = visible
                    .clone()
                    .flat_map(|(triangle, _)| *triangle)
                    .any(|index| tin.vertices[index] == b);
                let expected = distance == 0.0 || preserves_b;
                assert_eq!(has_b, expected, "{name}, weeding distance {distance}");
                assert_eq!(visible.count(), if expected { 10 } else { 8 }, "{name}, weeding distance {distance}");
            }
        }
    }

    // The reference application, standard breakline, 5 ft weeding and no supplementation.
    #[test]
    fn zero_angle_weeding_removes_a_nearly_straight_local_station() {
        let line = [
            Vector3::new(0.0, 0.0, 10.0),
            Vector3::new(1.23, -1e-8, 10.0),
            Vector3::new(2.7, 0.0, 10.0),
        ];
        assert_eq!(weed(&line, 5.0, 0.0, true), [line[0], line[2]]);
    }

    #[test]
    fn zero_angle_weeding_retains_a_nearly_straight_survey_station() {
        let line = [
            Vector3::new(500_000.0, 1_500_000.0, 10.0),
            Vector3::new(500_001.114_758_578_5, 1_500_000.519_820_461, 10.0),
            Vector3::new(500_002.447_031_025, 1_500_001.141_069_306_8, 10.0),
        ];
        assert_eq!(weed(&line, 5.0, 0.0, true), line);
    }

    #[test]
    fn zero_angle_weeding_handles_survey_coordinate_roundoff() {
        let (sin, cos) = 0.41_f64.sin_cos();
        let world = |x, y, z| {
            Vector3::new(500_000.0 + cos * x - sin * y, 1_500_000.0 + sin * x + cos * y, z)
        };
        for (name, y, elevations, kept) in [
            ("flat", 0.0, [10.0, 10.0, 10.0], false),
            ("sloped", 0.0, [10.1, 10.2, 11.2], false),
            ("elevation kink", 0.0, [10.5, 10.0, 10.0], true),
            ("plan bend", 0.000001, [10.0, 10.0, 10.0], true),
        ] {
            let b = world(1.0, y, elevations[0]);
            let line = [
                world(0.0, 0.0, 10.0), b, world(2.0, 0.0, elevations[1]), world(12.0, 0.0, elevations[2]),
            ];
            assert_eq!(weed(&line, 5.0, 0.0, true).contains(&b), kept, "{name}");
        }
    }

    /// acadrust#977: two crossing standard breaklines over four support
    /// points, measured against the reference application at (0, 0) and along the
    /// later (grade) line at (0, 0.25): `UseNone` keeps the road, the
    /// others share a crossing vertex at the policy's elevation; reversed,
    /// `UseLast` takes the road's.
    #[test]
    fn crossing_breaklines_follow_the_elevation_policy() {
        let v = Vector3::new;
        let def = |operation| TinDefinition { operation };
        let line = |a: Vector3, b: Vector3| def(TinOperation::Breaklines(TinBreaklineType::Standard, TinLines { polylines: vec![vec![a, b]], mid_ordinate: 0.1, maximum_distance: 0.0, weeding_distance: 0.0, weeding_angle: 0.0 }));
        let road = line(v(-3.0, 0.0, 0.0), v(3.0, 0.0, 0.0));
        let grade = line(v(0.0, -3.0, 1.0), v(0.0, 3.0, 1.0));
        let support = def(TinOperation::AddPoints(vec![v(-4.0, -4.0, 0.0), v(4.0, -4.0, 0.0), v(4.0, 4.0, 0.0), v(-4.0, 4.0, 0.0)]));
        let z_at = |tin: &Triangulation, hidden: &[bool], x: f64, y: f64| {
            let q = v(x, y, 0.0);
            tin.triangles.iter().zip(hidden).filter(|(_, h)| !**h).find_map(|(t, _)| {
                let [a, b, c] = t.map(|i| tin.vertices[i]);
                let area = orient(a, b, c);
                let (wa, wb) = (orient(b, c, q) / area, orient(c, a, q) / area);
                let wc = 1.0 - wa - wb;
                (wa >= -1e-12 && wb >= -1e-12 && wc >= -1e-12).then_some(wa * a.z + wb * b.z + wc * c.z)
            }).unwrap()
        };
        let cases = [
            (TinCrossingElevation::UseNone, false, 0.0, 1.0 / 12.0, None),
            (TinCrossingElevation::UseLast, false, 1.0, 1.0, Some(1.0)),
            (TinCrossingElevation::UseAverage, false, 0.5, 0.5416666666666666, Some(0.5)),
            (TinCrossingElevation::UseFirst, false, 0.0, 1.0 / 12.0, Some(0.0)),
            (TinCrossingElevation::UseLast, true, 0.0, 0.0, Some(0.0)),
        ];
        for (policy, reversed, at_origin, along, vertex) in cases {
            let defs = if reversed { [support.clone(), grade.clone(), road.clone()] } else { [support.clone(), road.clone(), grade.clone()] };
            let (tin, hidden) = build_with(&defs, policy).unwrap();
            let name = format!("{policy:?} reversed={reversed}");
            assert!((z_at(&tin, &hidden, 0.0, 0.0) - at_origin).abs() < 1e-9, "{name}");
            if !reversed {
                assert!((z_at(&tin, &hidden, 0.0, 0.25) - along).abs() < 1e-9, "{name}");
            }
            let crossing = tin.vertices.iter().find(|p| p.x.abs() < 1e-12 && p.y.abs() < 1e-12);
            assert_eq!(crossing.map(|p| p.z), vertex, "{name}");
        }
    }

    /// acadrust#982: the earlier (graded) line ends on the later (road)
    /// line. The reference application under `UseLast` gives the shared endpoint the
    /// road's elevation: 0 there, 1/12 at (0, 0.25), 0 at (0, -0.25).
    #[test]
    fn use_last_takes_the_later_line_at_an_earlier_endpoint_on_it() {
        let v = Vector3::new;
        let def = |operation| TinDefinition { operation };
        let line = |a: Vector3, b: Vector3| def(TinOperation::Breaklines(TinBreaklineType::Standard, TinLines { polylines: vec![vec![a, b]], mid_ordinate: 0.1, maximum_distance: 0.0, weeding_distance: 0.0, weeding_angle: 0.0 }));
        let support = def(TinOperation::AddPoints(vec![v(-4.0, -3.0, 0.0), v(4.0, -3.0, 0.0), v(4.0, -1.0, 0.0), v(-4.0, -1.0, 0.0)]));
        let grade = line(v(0.0, 0.0, 1.0), v(0.0, 3.0, 1.0));
        let road = line(v(-3.0, 0.0, 0.0), v(3.0, 0.0, 0.0));
        let (tin, hidden) = build_with(&[support, grade, road], TinCrossingElevation::UseLast).unwrap();
        let z_at = |x: f64, y: f64| {
            let q = v(x, y, 0.0);
            tin.triangles.iter().zip(&hidden).filter(|(_, h)| !**h).find_map(|(t, _)| {
                let [a, b, c] = t.map(|i| tin.vertices[i]);
                let area = orient(a, b, c);
                let (wa, wb) = (orient(b, c, q) / area, orient(c, a, q) / area);
                let wc = 1.0 - wa - wb;
                (wa >= -1e-12 && wb >= -1e-12 && wc >= -1e-12).then_some(wa * a.z + wb * b.z + wc * c.z)
            }).unwrap()
        };
        assert!(z_at(0.0, 0.0).abs() < 1e-9, "{}", z_at(0.0, 0.0));
        assert!((z_at(0.0, 0.25) - 1.0 / 12.0).abs() < 1e-9, "{}", z_at(0.0, 0.25));
        assert!(z_at(0.0, -0.25).abs() < 1e-9, "{}", z_at(0.0, -0.25));
        assert_eq!(hidden.iter().filter(|h| !**h).count(), 7);
    }

    #[test]
    fn breakline_crossing_a_fixed_edge_keeps_the_existing_mesh() {
        let triangles = vec![[0, 1, 2], [1, 3, 2], [1, 4, 3]];
        let fixed = HashSet::from([(1, 3)]);
        let hidden = vec![false, true, false];
        for (a, b) in [(0, 4), (4, 0)] {
            let mut mesh = Mesh {
                hidden: hidden.clone(),
                ..Mesh::new(vec![
                    Vector3::new(0.0, 0.0, 0.0),
                    Vector3::new(1.0, -1.0, 0.0),
                    Vector3::new(1.0, 1.0, 1.0),
                    Vector3::new(2.0, 0.5, 0.0),
                    Vector3::new(3.0, 0.0, 0.0),
                ], triangles.clone())
            }
            .with_fixed(fixed.iter().copied());

            mesh.force(a, b);

            assert_eq!(mesh.triangles, triangles);
            assert_eq!(mesh.hidden, hidden);
            assert_eq!(mesh.fixed.set, fixed);
        }
    }

    #[test]
    fn drape_advances_past_a_crossing_that_rounds_to_its_start() {
        let offset = 1.0e9_f64;
        let start = Vector3::new(offset, offset, 0.0);
        let end = Vector3::new(offset + 1000.0, offset, 0.0);
        let lower = Vector3::new(offset - 1.0, offset - 1.0, 0.0);
        let upper = Vector3::new(
            f64::from_bits((offset + 1.0).to_bits() + 1),
            offset + 1.0,
            0.0,
        );
        let mut mesh = Mesh {
            hidden: vec![false; 2],
            ..Mesh::new(vec![
                lower,
                upper,
                Vector3::new(offset - 100.0, offset, 0.0),
                Vector3::new(offset + 2000.0, offset, 0.0),
            ], vec![[0, 1, 2], [1, 0, 3]])
        };

        mesh.drape(&[start, end], false);

        assert!(mesh.vertex_at(start).is_some());
        assert!(mesh.vertex_at(end).is_some());
    }
}

#[cfg(test)]
#[test]
fn standard_breakline_supplements_before_weeding() {
    let point = |x, y| Vector3::new(x, y, 10.0);
    let definition = |operation| TinDefinition { operation };
    for (maximum_distance, expected) in [
        (5.0, vec![-1.36, 3.61, 7.22]),
        (2.0, vec![-1.36, 3.61, 7.22]),
    ] {
        let (mesh, hidden) = build(&[
            definition(TinOperation::AddPoints(vec![
                point(-5.0, -1.0), point(8.6, -1.0), point(8.6, 1.0), point(-5.0, 1.0),
            ])),
            definition(TinOperation::Breaklines(TinBreaklineType::Standard, TinLines {
                polylines: vec![vec![point(-1.36, 0.0), point(0.0, 0.0), point(7.22, 0.0)]],
                mid_ordinate: 0.1,
                maximum_distance,
                weeding_distance: 5.0,
                weeding_angle: 0.0,
            })),
        ]).unwrap();
        let mut retained: Vec<_> = mesh.triangles.iter().zip(hidden)
            .filter(|(_, hidden)| !hidden)
            .flat_map(|(triangle, _)| triangle.map(|index| mesh.vertices[index]))
            .filter(|point| point.y == 0.0)
            .map(|point| point.x)
            .collect();
        retained.sort_by(f64::total_cmp);
        retained.dedup();
        assert_eq!(retained, expected, "maximum distance {maximum_distance}");
    }
}
#[cfg(test)]
mod standard_spatial_distance_tests {
    use super::*;

    fn stations(line: Vec<Vector3>, maximum_distance: f64, weeding_distance: f64, weeding_angle: f64) -> Vec<f64> {
        let point = Vector3::new;
        let def = |operation| TinDefinition { operation };
        let (mesh, hidden) = build(&[
            def(TinOperation::AddPoints(vec![
                point(-2.0, -2.0, 10.0),
                point(10.0, -2.0, 10.0),
                point(10.0, 2.0, 10.0),
                point(-2.0, 2.0, 10.0),
            ])),
            def(TinOperation::Breaklines(TinBreaklineType::Standard, TinLines {
                polylines: vec![line],
                mid_ordinate: 0.1,
                maximum_distance,
                weeding_distance,
                weeding_angle,
            })),
        ]).unwrap();
        let mut xs: Vec<_> = mesh.triangles.iter().zip(hidden)
            .filter(|(_, hidden)| !hidden)
            .flat_map(|(triangle, _)| triangle.map(|i| mesh.vertices[i]))
            .filter(|p| p.y == 0.0)
            .map(|p| p.x)
            .collect();
        xs.sort_by(f64::total_cmp);
        xs.dedup();
        xs
    }

    #[test]
    fn supplements_a_span_longer_in_3d_than_in_plan() {
        let point = Vector3::new;
        let sloped = vec![point(0.0, 0.0, 10.0), point(4.99, 0.0, 10.3992)];
        let flat = vec![point(0.0, 0.0, 10.0), point(4.99, 0.0, 10.0)];
        assert_eq!(stations(sloped, 5.0, 0.0, 0.0), [0.0, 2.495, 4.99]);
        assert_eq!(stations(flat, 5.0, 0.0, 0.0), [0.0, 4.99]);
    }

    #[test]
    fn weeds_by_spatial_distance_at_zero_and_nonzero_angle() {
        let point = Vector3::new;
        let sloped = vec![point(0.0, 0.0, 10.0), point(2.495, 0.0, 10.1996), point(4.99, 0.0, 10.3992)];
        let flat = vec![point(0.0, 0.0, 10.0), point(2.495, 0.0, 10.0), point(4.99, 0.0, 10.0)];
        for angle in [0.0, 15.0] {
            assert_eq!(stations(sloped.clone(), 0.0, 5.0, angle), [0.0, 2.495, 4.99]);
            assert_eq!(stations(flat.clone(), 0.0, 5.0, angle), [0.0, 4.99]);
        }
    }

    #[test]
    fn survey_crest_linked_breakline_keeps_upper_rail() {
        let point = |x, y, z| Vector3::new(500_000.0 + x, 1_500_000.0 + y, z);
        let toe = [point(0.0, 0.0, 0.0), point(8.0, 0.0, 0.0)];
        let crest = [point(0.0, 0.01, 2.0), point(8.0, 0.01, 2.0)];
        let def = |operation| TinDefinition { operation };
        let rail = |r: [Vector3; 2]| def(TinOperation::Breaklines(TinBreaklineType::Standard, TinLines { polylines: vec![r.to_vec()], mid_ordinate: 0.1, maximum_distance: 0.0, weeding_distance: 0.0, weeding_angle: 0.0 }));
        let definitions = [
            def(TinOperation::AddPoints(vec![point(-2.0, -2.0, 0.0), point(10.0, -2.0, 0.0), point(10.0, 2.0, 2.0), point(-2.0, 2.0, 2.0)])),
            rail(toe),
            rail(crest),
        ];
        let (mesh, hidden) = build(&definitions).unwrap();
        for point in crest {
            assert!(mesh.triangles.iter().zip(&hidden).any(|(triangle, &hidden)| {
                !hidden && triangle.iter().any(|i| (mesh.vertices[*i] - point).length() < 1e-8)
            }), "missing visible crest vertex {point:?}");
        }
    }
}
#[cfg(test)]
/// A surface of given triangles is rebuilt from its snapshot pasted in:
/// the given diagonal stays until an edit swaps it, and an added vertex
/// splits the given triangles (#5340).
#[test]
fn edits_on_a_pasted_snapshot_swap_its_diagonal_and_split_it() {
    let point = Vector3::new;
    let c = [point(0.0, 0.0, 0.0), point(10.0, 0.0, 0.0), point(10.0, 10.0, 10.0), point(0.0, 9.0, 0.0)];
    let given = vec![vec![[c[0], c[1], c[2]], [c[0], c[2], c[3]]]];
    let def = |operation| TinDefinition { operation };
    let drawn = |definitions: &[TinDefinition]| {
        let pasted: Vec<Vec<Vec<[Vector3; 3]>>> = std::iter::once(given.clone()).chain(definitions[1..].iter().map(|_| Vec::new())).collect();
        let (mesh, hidden) = build_pasting(definitions, TinCrossingElevation::UseNone, &pasted, 1.0).unwrap();
        mesh.triangles.iter().zip(hidden).filter(|(_, h)| !h).map(|(t, _)| t.map(|i| mesh.vertices[i])).collect::<Vec<_>>()
    };
    let joined = |tris: &[[Vector3; 3]], p: Vector3, q: Vector3| tris.iter().any(|t| t.contains(&p) && t.contains(&q));
    let kept = drawn(&[def(TinOperation::PasteSurface)]);
    assert_eq!(kept.len(), 2);
    assert!(joined(&kept, c[0], c[2]));
    let swapped = drawn(&[def(TinOperation::PasteSurface), def(TinOperation::SwapEdge(Vector2::new(5.0, 5.0)))]);
    assert_eq!(swapped.len(), 2);
    assert!(joined(&swapped, c[1], c[3]) && !joined(&swapped, c[0], c[2]));
    let split = drawn(&[def(TinOperation::PasteSurface), def(TinOperation::AddVertex(point(6.0, 3.0, 4.0)))]);
    assert_eq!(split.len(), 4);
    assert!(joined(&split, c[0], c[2]));
}

#[cfg(test)]
#[test]
fn a_swapped_edge_joins_the_other_two_corners() {
    let point = Vector3::new;
    let corners = vec![point(0.0, 0.0, 0.0), point(10.0, 0.0, 0.0), point(10.0, 10.0, 10.0), point(0.0, 9.0, 0.0)];
    let def = |operation| TinDefinition { operation };
    // Whether a drawn triangle has `p` and `q` both as corners.
    let joined = |definitions: &[TinDefinition], p: Vector3, q: Vector3| {
        let (mesh, hidden) = build(definitions).unwrap();
        mesh.triangles.iter().zip(hidden).filter(|(_, h)| !h).any(|(t, _)| {
            let c = t.map(|i| mesh.vertices[i]);
            c.contains(&p) && c.contains(&q)
        })
    };
    let points = def(TinOperation::AddPoints(corners.clone()));
    let before = joined(std::slice::from_ref(&points), corners[0], corners[2]);
    let swapped = [points, def(TinOperation::SwapEdge(Vector2::new(5.0, 4.8)))];
    // The diagonal the build drew is gone and the other one is drawn.
    assert_eq!(joined(&swapped, corners[0], corners[2]), !before);
    assert_eq!(joined(&swapped, corners[1], corners[3]), before);
}
