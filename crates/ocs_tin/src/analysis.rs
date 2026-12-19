//! Analysis of a surface's drawn triangles: the elevation at a point, a
//! line draped on the surface, the path water runs down, and the slope
//! and elevation bands a surface style colours.

use std::collections::HashMap;

use crate::volume::Located;
use crate::{Error, Tin, Vector2, Vector3};

/// Elevations of a surface at plan points, its drawn triangles indexed
/// once.
pub struct Elevations(Located);

impl Elevations {
    /// The surface's elevation at `(x, y)`; `None` off the drawn triangles.
    pub fn at(&self, x: f64, y: f64) -> Option<f64> {
        self.0.elevation_at(x, y)
    }
}

/// The slope of a triangle, rise over run (`INFINITY` for a vertical one).
pub fn slope(t: &[Vector3; 3]) -> f64 {
    let n = (t[1] - t[0]).cross(&(t[2] - t[0]));
    if n.z == 0.0 {
        return f64::INFINITY;
    }
    n.x.hypot(n.y) / n.z.abs()
}

/// The part of triangle `t` whose elevation lies in `lo..=hi`, a convex
/// polygon (empty when none of it does).
pub fn clip_by_elevation(t: &[Vector3; 3], lo: f64, hi: f64) -> Vec<Vector3> {
    let keep = |poly: Vec<Vector3>, inside: &dyn Fn(f64) -> bool, level: f64| {
        let mut out = Vec::new();
        for k in 0..poly.len() {
            let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
            if inside(a.z) {
                out.push(a);
            }
            // A corner on the level is its own cut point.
            if inside(a.z) != inside(b.z) && a.z != level && b.z != level {
                let s = (level - a.z) / (b.z - a.z);
                out.push(a + (b - a) * s);
            }
        }
        out
    };
    let poly = keep(t.to_vec(), &|z| z >= lo, lo);
    if poly.is_empty() {
        return poly;
    }
    keep(poly, &|z| z <= hi, hi)
}

/// The descent of a triangle's plane in plan: the direction water runs
/// (`None` on a flat or vertical triangle), with its slope.
fn descent(t: &[Vector3; 3]) -> Option<(Vector2, f64)> {
    let n = (t[1] - t[0]).cross(&(t[2] - t[0]));
    if n.z == 0.0 {
        return None;
    }
    // z = c - (n.x x + n.y y) / n.z: the gradient is -(n.x, n.y) / n.z.
    let down = Vector2::new(n.x / n.z, n.y / n.z);
    let s = down.length();
    (s > 1e-12).then(|| (down / s, s))
}

fn plan(p: Vector3) -> Vector2 {
    Vector2::new(p.x, p.y)
}

impl Tin {
    /// The drawn surface ready for elevations at points.
    pub fn elevations(&self) -> Elevations {
        Elevations(Located::new(self.drawn_triangles()))
    }

    /// The plan polyline `line` draped on the drawn surface: a run of 3D
    /// points per stretch over the surface.
    pub fn drape(&self, line: &[Vector2]) -> Result<Vec<Vec<Vector3>>, Error> {
        Ok(self.cut(line)?.into_iter().map(|run| run.into_iter().map(|p| p.position).collect()).collect())
    }

    /// The drawn triangles (indices into [`Tin::triangles`]) by band of
    /// `value`: band `k` holds those whose value lies in
    /// `breaks[k]..breaks[k + 1]`; a triangle without a value, or with one
    /// outside every band, is left out.
    pub fn triangle_bands(&self, breaks: &[f64], value: impl Fn(&[Vector3; 3]) -> Option<f64>) -> Vec<Vec<usize>> {
        let mut bands = vec![Vec::new(); breaks.len().saturating_sub(1)];
        for (k, t) in self.triangles.iter().enumerate() {
            if !self.drawn.get(k).copied().unwrap_or(false) {
                continue;
            }
            let Some(v) = value(&t.map(|i| self.vertices[i])) else { continue };
            if let Some(b) = breaks.windows(2).position(|w| v >= w[0] && v < w[1]) {
                bands[b].push(k);
            }
        }
        bands
    }

    /// [`Tin::triangle_bands`] by slope (rise over run).
    pub fn slope_bands(&self, breaks: &[f64]) -> Vec<Vec<usize>> {
        self.triangle_bands(breaks, |t| Some(slope(t)))
    }

    /// [`Tin::triangle_bands`] by mean elevation.
    pub fn mean_elevation_bands(&self, breaks: &[f64]) -> Vec<Vec<usize>> {
        self.triangle_bands(breaks, |t| Some((t[0].z + t[1].z + t[2].z) / 3.0))
    }

    /// The drawn triangles that are not flat by the compass sector they
    /// face (the way water runs): `sectors` equal sectors, the first
    /// centred on north (+y), the next ones clockwise.
    pub fn aspect_bands(&self, sectors: usize) -> Vec<Vec<usize>> {
        let width = 360.0 / sectors.max(1) as f64;
        let breaks: Vec<f64> = (0..=sectors.max(1)).map(|k| k as f64 * width).collect();
        self.triangle_bands(&breaks, |t| {
            let (d, _) = descent(t)?;
            Some((d.x.atan2(d.y).to_degrees() + width / 2.0).rem_euclid(360.0))
        })
    }

    /// One arrow per drawn triangle that is not flat: from its centroid,
    /// `length` (in plan) the way water runs, falling with the triangle.
    pub fn slope_arrows(&self, length: f64) -> Vec<(Vector3, Vector3)> {
        self.drawn_triangles()
            .iter()
            .filter_map(|t| {
                let (d, s) = descent(t)?;
                let c = (t[0] + t[1] + t[2]) / 3.0;
                Some((c, c + Vector3::new(d.x * length, d.y * length, -s * length)))
            })
            .collect()
    }

    /// The outline of the triangles `members` (indices into
    /// [`Tin::triangles`]): one loop per piece and hole.
    pub fn outline_of(&self, members: &[usize]) -> Vec<Vec<Vector3>> {
        let mut part = Tin { vertices: self.vertices.clone(), triangles: self.triangles.clone(), drawn: vec![false; self.triangles.len()] };
        for &t in members {
            part.drawn[t] = true;
        }
        part.boundary()
    }

    /// The watershed water dropped at `at` runs into: every drawn triangle
    /// whose water ends where this water ends. `None` off the surface.
    pub fn catchment(&self, at: Vector2) -> Option<Watershed> {
        let outlet = WaterDrop::new(self).outlet(at)?;
        self.watersheds().into_iter().find(|w| w.outlet == outlet)
    }

    /// The drawn surface cut into elevation bands: band `k` holds the
    /// polygons of the surface between `breaks[k]` and `breaks[k + 1]`,
    /// each triangle cut exactly at the band's elevations.
    pub fn elevation_bands(&self, breaks: &[f64]) -> Vec<Vec<Vec<Vector3>>> {
        let triangles = self.drawn_triangles();
        breaks
            .windows(2)
            .map(|w| {
                triangles
                    .iter()
                    .filter(|t| t.iter().any(|p| p.z <= w[1]) && t.iter().any(|p| p.z >= w[0]))
                    .map(|t| clip_by_elevation(t, w[0], w[1]))
                    .filter(|p| p.len() >= 3)
                    .collect()
            })
            .collect()
    }

    /// The path water takes from `start` down the drawn surface: steepest
    /// descent across each triangle, along a valley edge where the
    /// triangles on both sides run into it, through a vertex the steepest
    /// way out. It ends where nothing runs lower (a pit or flat ground) or
    /// at the surface's edge. Empty when `start` is off the surface.
    pub fn water_drop(&self, start: Vector2) -> Vec<Vector3> {
        WaterDrop::new(self).run(start).0
    }

    /// The drawn triangles grouped by where water dropped on each runs to
    /// (from its centroid): one watershed per pit, per flat stop, and one
    /// for all water that leaves by the surface's edge.
    // ponytail: one water drop per triangle, O(triangles x path); trace basins upstream from outlets if large surfaces get slow.
    pub fn watersheds(&self) -> Vec<Watershed> {
        let drop = WaterDrop::new(self);
        let mut sheds: HashMap<Outlet, Vec<usize>> = HashMap::new();
        for (t, tri) in self.triangles.iter().enumerate() {
            if !self.drawn.get(t).copied().unwrap_or(false) {
                continue;
            }
            let [a, b, c] = tri.map(|i| plan(self.vertices[i]));
            if let Some(outlet) = drop.outlet((a + b + c) / 3.0) {
                sheds.entry(outlet).or_default().push(t);
            }
        }
        let mut sheds: Vec<Watershed> = sheds.into_iter().map(|(outlet, triangles)| Watershed { outlet, triangles }).collect();
        sheds.sort_by_key(|w| w.outlet);
        sheds
    }

    /// The surface with each inner vertex moved `weight` (0..=1) of the
    /// way to the mean elevation of its neighbours, `passes` times; plan
    /// positions and the vertices on the drawn surface's edge stay.
    pub fn smoothed(&self, passes: usize, weight: f64) -> Tin {
        let mut edges = std::collections::HashSet::new();
        for (t, tri) in self.triangles.iter().enumerate() {
            if self.drawn.get(t).copied().unwrap_or(false) {
                for e in 0..3 {
                    edges.insert((tri[e], tri[(e + 1) % 3]));
                }
            }
        }
        let mut fixed = vec![false; self.vertices.len()];
        let mut near: Vec<Vec<usize>> = vec![Vec::new(); self.vertices.len()];
        for &(a, b) in &edges {
            if !edges.contains(&(b, a)) {
                fixed[a] = true;
                fixed[b] = true;
            }
            near[a].push(b);
        }
        let mut out = self.clone();
        for _ in 0..passes {
            let z: Vec<f64> = out.vertices.iter().map(|v| v.z).collect();
            for (v, n) in near.iter().enumerate() {
                if !fixed[v] && !n.is_empty() {
                    let mean = n.iter().map(|&w| z[w]).sum::<f64>() / n.len() as f64;
                    out.vertices[v].z = z[v] + weight * (mean - z[v]);
                }
            }
        }
        out
    }

    /// The surface kept to the fewest points that stay within `tolerance`
    /// of it in elevation: the edge of the drawn surface is kept, and the
    /// inner points furthest off the surface so far are added back until
    /// none is further off than `tolerance`. Triangles outside the drawn
    /// surface are hidden.
    // ponytail: retriangulates each round (rounds add the worst tenth), near O(n² log n) worst case; incremental insertion if big surfaces need it.
    pub fn simplified(&self, tolerance: f64) -> Tin {
        let used = |v: usize| self.triangles.iter().zip(&self.drawn).any(|(t, d)| *d && t.contains(&v));
        let mut edges = std::collections::HashSet::new();
        for (t, d) in self.triangles.iter().zip(&self.drawn) {
            if *d {
                for e in 0..3 {
                    edges.insert((t[e], t[(e + 1) % 3]));
                }
            }
        }
        let mut keep: Vec<usize> = Vec::new();
        let mut rest: Vec<usize> = Vec::new();
        for v in 0..self.vertices.len() {
            if edges.iter().any(|&(a, b)| (a == v || b == v) && !edges.contains(&(b, a))) {
                keep.push(v);
            } else if used(v) {
                rest.push(v);
            }
        }
        let original = self.elevations();
        let all: Vec<Vector3> = keep.iter().chain(&rest).map(|&v| self.vertices[v]).collect();
        let build = |kept: &[usize]| {
            let points: Vec<Vector3> = kept.iter().map(|&v| self.vertices[v]).collect();
            let t = crate::triangulate::triangulate_in(&all, &points);
            let drawn = t
                .triangles
                .iter()
                .map(|tri| {
                    let c = (t.vertices[tri[0]] + t.vertices[tri[1]] + t.vertices[tri[2]]) / 3.0;
                    tri.iter().all(|&i| i >= 4) && original.at(c.x, c.y).is_some()
                })
                .collect();
            Tin { vertices: t.vertices, triangles: t.triangles, drawn }
        };
        loop {
            let tin = build(&keep);
            let now = tin.elevations();
            let mut off: Vec<(f64, usize)> = rest
                .iter()
                .map(|&v| {
                    let p = self.vertices[v];
                    (now.at(p.x, p.y).map_or(f64::INFINITY, |z| (z - p.z).abs()), v)
                })
                .filter(|(e, _)| *e > tolerance)
                .collect();
            if off.is_empty() {
                return tin;
            }
            off.sort_by(|a, b| b.0.total_cmp(&a.0));
            off.truncate(off.len().div_ceil(10));
            for (_, v) in off {
                keep.push(v);
                rest.retain(|&w| w != v);
            }
        }
    }
}

/// Where the water of a watershed ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Outlet {
    /// Off the surface's edge.
    Edge,
    /// In a pit at this vertex.
    Pit(usize),
    /// On flat ground in this triangle.
    Flat(usize),
}

/// The drawn triangles (indices into [`Tin::triangles`]) whose water runs
/// to one outlet.
#[derive(Debug, Clone, PartialEq)]
pub struct Watershed {
    pub outlet: Outlet,
    pub triangles: Vec<usize>,
}

/// The drawn triangles with their neighbours, for following water.
struct WaterDrop<'a> {
    tin: &'a Tin,
    /// The drawn triangle on the left of each directed edge.
    left: HashMap<(usize, usize), usize>,
    /// The drawn triangles around each vertex.
    around: HashMap<usize, Vec<usize>>,
}

/// Where the water is: inside or on the edge of a triangle, or at a vertex.
enum At {
    Triangle(usize, Vector2),
    Vertex(usize),
    /// Off the surface's edge.
    Out,
}

impl<'a> WaterDrop<'a> {
    fn new(tin: &'a Tin) -> Self {
        let mut left = HashMap::new();
        let mut around: HashMap<usize, Vec<usize>> = HashMap::new();
        for (k, t) in tin.triangles.iter().enumerate() {
            if !tin.drawn.get(k).copied().unwrap_or(false) {
                continue;
            }
            for e in 0..3 {
                left.insert((t[e], t[(e + 1) % 3]), k);
                around.entry(t[e]).or_default().push(k);
            }
        }
        WaterDrop { tin, left, around }
    }

    /// Where water dropped at `start` ends (`None` off the surface); a
    /// low point on the edge lets the water off the surface.
    fn outlet(&self, start: Vector2) -> Option<Outlet> {
        let (path, outlet) = self.run(start);
        if path.is_empty() {
            return None;
        }
        Some(match outlet {
            Outlet::Pit(v) if self.on_edge(v) => Outlet::Edge,
            o => o,
        })
    }

    /// `true` when vertex `v` is on the drawn surface's edge.
    fn on_edge(&self, v: usize) -> bool {
        self.around.get(&v).is_some_and(|ts| {
            ts.iter().any(|&t| {
                let idx = self.tin.triangles[t];
                (0..3).any(|e| (idx[e] == v || idx[(e + 1) % 3] == v) && !self.left.contains_key(&(idx[(e + 1) % 3], idx[e])))
            })
        })
    }

    fn corners(&self, t: usize) -> [Vector3; 3] {
        self.tin.triangles[t].map(|i| self.tin.vertices[i])
    }

    /// The elevation at `p` on the plane of triangle `t`.
    fn z(&self, t: usize, p: Vector2) -> f64 {
        let [a, b, c] = self.corners(t);
        let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
        let l1 = ((b.y - c.y) * (p.x - c.x) + (c.x - b.x) * (p.y - c.y)) / d;
        let l2 = ((c.y - a.y) * (p.x - c.x) + (a.x - c.x) * (p.y - c.y)) / d;
        l1 * a.z + l2 * b.z + (1.0 - l1 - l2) * c.z
    }

    fn holds(&self, t: usize, p: Vector2) -> bool {
        let [a, b, c] = self.corners(t).map(plan);
        let o = |u: Vector2, v: Vector2| (v - u).cross(&(p - u));
        let scale = (b - a).length().max((c - a).length()).max(1.0);
        [o(a, b), o(b, c), o(c, a)].iter().all(|s| *s >= -1e-9 * scale * scale)
    }

    /// The water's path from `start` and where it ends.
    fn run(&self, start: Vector2) -> (Vec<Vector3>, Outlet) {
        let Some(t) = (0..self.tin.triangles.len()).find(|&t| self.tin.drawn.get(t).copied().unwrap_or(false) && self.holds(t, start)) else {
            return (Vec::new(), Outlet::Edge);
        };
        let mut path = vec![Vector3::new(start.x, start.y, self.z(t, start))];
        let mut at = At::Triangle(t, start);
        // Each step leaves a triangle or a vertex for a lower one.
        for _ in 0..4 * self.tin.triangles.len() + 16 {
            let stop = match at {
                At::Vertex(v) => Outlet::Pit(v),
                At::Triangle(t, _) => Outlet::Flat(t),
                At::Out => Outlet::Edge,
            };
            let next = match at {
                At::Triangle(t, p) => self.across(t, p),
                At::Vertex(v) => self.off_vertex(v),
                At::Out => None,
            };
            let Some((point, then)) = next else { return (path, stop) };
            if path.last().is_some_and(|q| point.z > q.z + 1e-9) {
                return (path, stop);
            }
            if path.last() != Some(&point) {
                path.push(point);
            }
            match then {
                Some(At::Vertex(v)) => {
                    let vertex = self.tin.vertices[v];
                    if vertex.z > point.z + 1e-9 {
                        return (path, stop);
                    }
                    if path.last() != Some(&vertex) {
                        path.push(vertex);
                    }
                    at = At::Vertex(v);
                }
                Some(At::Out) => return (path, Outlet::Edge),
                Some(a) => at = a,
                None => return (path, stop),
            }
        }
        (path, Outlet::Flat(t))
    }

    /// Down triangle `t` from `p` to its edge: the point reached and where
    /// the water goes on from there.
    fn across(&self, t: usize, p: Vector2) -> Option<(Vector3, Option<At>)> {
        let (d, _) = descent(&self.corners(t))?;
        let idx = self.tin.triangles[t];
        let pts = self.corners(t).map(plan);
        // The edge the ray leaves by: the nearest crossing ahead.
        let mut best: Option<(f64, usize, f64)> = None;
        for e in 0..3 {
            let (a, b) = (pts[e], pts[(e + 1) % 3]);
            let edge = b - a;
            let den = d.cross(&edge);
            if den.abs() < 1e-15 {
                continue;
            }
            let s = (a - p).cross(&edge) / den;
            let u = (a - p).cross(&d) / den;
            let scale = edge.length().max(1.0);
            if s > 1e-9 * scale && (-1e-9..=1.0 + 1e-9).contains(&u) && best.is_none_or(|b| s < b.0) {
                best = Some((s, e, u.clamp(0.0, 1.0)));
            }
        }
        let (s, e, u) = best?;
        let (i, j) = (idx[e], idx[(e + 1) % 3]);
        let near = 1e-9;
        if u <= near {
            return Some((self.tin.vertices[i], Some(At::Vertex(i))));
        }
        if u >= 1.0 - near {
            return Some((self.tin.vertices[j], Some(At::Vertex(j))));
        }
        let q = p + d * s;
        let point = Vector3::new(q.x, q.y, self.z(t, q));
        let Some(&n) = self.left.get(&(j, i)) else {
            // The surface's edge.
            return Some((point, Some(At::Out)));
        };
        // The water runs on into the neighbour unless its slope runs back
        // into this edge: then the edge is a valley, followed down.
        // The edge runs i -> j with this triangle on its left: the
        // neighbour's descent enters it when it points to the edge's right.
        match descent(&self.corners(n)) {
            None => return Some((point, None)),
            Some((dn, _)) if (pts[(e + 1) % 3] - pts[e]).cross(&dn) < 0.0 => return Some((point, Some(At::Triangle(n, q)))),
            Some(_) => {}
        }
        let (zi, zj) = (self.tin.vertices[i].z, self.tin.vertices[j].z);
        if zi == zj {
            return Some((point, None));
        }
        let low = if zi < zj { i } else { j };
        // Along the valley edge to its lower end.
        Some((point, Some(At::Vertex(low))))
    }

    /// Out of vertex `v` the steepest way down: along a lower edge or into
    /// a triangle whose descent leaves `v` between its two edges.
    fn off_vertex(&self, v: usize) -> Option<(Vector3, Option<At>)> {
        let here = self.tin.vertices[v];
        let mut best: Option<(f64, At, Vector3)> = None;
        for &t in self.around.get(&v)? {
            let idx = self.tin.triangles[t];
            let k = idx.iter().position(|&w| w == v)?;
            let (a, b) = (self.tin.vertices[idx[(k + 1) % 3]], self.tin.vertices[idx[(k + 2) % 3]]);
            for w in [a, b] {
                let run = plan(w) - plan(here);
                let s = (here.z - w.z) / run.length().max(1e-300);
                let w_index = if w == a { idx[(k + 1) % 3] } else { idx[(k + 2) % 3] };
                if here.z > w.z && best.as_ref().is_none_or(|b| s > b.0) {
                    best = Some((s, At::Vertex(w_index), w));
                }
            }
            if let Some((d, s)) = descent(&self.corners(t)) {
                let (ea, eb) = (plan(a) - plan(here), plan(b) - plan(here));
                if ea.cross(&d) > 0.0 && d.cross(&eb) > 0.0 && best.as_ref().is_none_or(|b| s > b.0) {
                    best = Some((s, At::Triangle(t, plan(here)), here));
                }
            }
        }
        let (_, at, point) = best?;
        match at {
            // Into a triangle from the vertex itself: no move yet.
            At::Triangle(t, p) => self.across(t, p),
            other => Some((point, Some(other))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid surface over `0..=n` × `0..=n` (unit spacing) at `z(x, y)`.
    fn grid(n: usize, z: impl Fn(f64, f64) -> f64) -> Tin {
        let mut vertices = Vec::new();
        for i in 0..=n {
            for j in 0..=n {
                let (x, y) = (i as f64, j as f64);
                vertices.push(Vector3::new(x, y, z(x, y)));
            }
        }
        let id = |i: usize, j: usize| i * (n + 1) + j;
        let mut triangles = Vec::new();
        for i in 0..n {
            for j in 0..n {
                triangles.push([id(i, j), id(i + 1, j), id(i + 1, j + 1)]);
                triangles.push([id(i, j), id(i + 1, j + 1), id(i, j + 1)]);
            }
        }
        let drawn = vec![true; triangles.len()];
        Tin { vertices, triangles, drawn }
    }

    fn descends(path: &[Vector3]) -> bool {
        path.windows(2).all(|w| w[1].z <= w[0].z + 1e-9)
    }

    #[test]
    fn water_runs_straight_down_a_plane_to_its_edge() {
        let tin = grid(10, |x, y| 0.5 * x + 0.0 * y);
        let path = tin.water_drop(Vector2::new(7.3, 4.6));
        assert!(descends(&path), "{path:?}");
        let end = *path.last().unwrap();
        assert!(end.x.abs() < 1e-9 && (end.y - 4.6).abs() < 1e-9, "{path:?}");
        assert!(tin.water_drop(Vector2::new(20.0, 5.0)).is_empty());
    }

    #[test]
    fn water_finds_the_valley_and_follows_it() {
        // A valley along y = 5 falling towards x = 0.
        let tin = grid(10, |x, y| (y - 5.0).abs() + 0.1 * x);
        let path = tin.water_drop(Vector2::new(8.2, 8.4));
        assert!(descends(&path), "{path:?}");
        let end = *path.last().unwrap();
        assert!(end.x.abs() < 1e-9 && (end.y - 5.0).abs() < 1e-9, "{path:?}");
    }

    #[test]
    fn water_stops_in_a_pit() {
        let tin = grid(10, |x, y| (x - 5.0).abs() + (y - 5.0).abs());
        let path = tin.water_drop(Vector2::new(8.3, 6.6));
        assert!(descends(&path), "{path:?}");
        let end = *path.last().unwrap();
        assert!((end.x - 5.0).abs() < 1e-9 && (end.y - 5.0).abs() < 1e-9 && end.z.abs() < 1e-9, "{path:?}");
    }

    #[test]
    fn watersheds_part_two_bowls_and_a_plane() {
        let bowls = grid(8, |x, y| ((x - 2.0).powi(2) + (y - 4.0).powi(2)).min((x - 6.0).powi(2) + (y - 4.0).powi(2)));
        let sheds = bowls.watersheds();
        let pits: Vec<Vector3> = sheds.iter().filter_map(|w| match w.outlet {
            Outlet::Pit(v) => Some(bowls.vertices[v]),
            _ => None,
        }).collect();
        assert_eq!(pits.len(), 2, "{sheds:?}");
        assert!(pits.iter().all(|p| p.z.abs() < 1e-9 && (p.y - 4.0).abs() < 1e-9), "{pits:?}");
        assert_eq!(sheds.iter().map(|w| w.triangles.len()).sum::<usize>(), 128);
        let left = bowls.catchment(Vector2::new(1.2, 3.3)).unwrap();
        assert!(matches!(left.outlet, Outlet::Pit(v) if bowls.vertices[v].x == 2.0), "{left:?}");
        assert!(bowls.catchment(Vector2::new(20.0, 3.0)).is_none());
        let plane = grid(6, |x, _| x);
        let sheds = plane.watersheds();
        assert_eq!((sheds.len(), sheds[0].outlet, sheds[0].triangles.len()), (1, Outlet::Edge, 72));
    }

    #[test]
    fn smoothing_flattens_a_spike_and_keeps_the_edge() {
        let tin = grid(4, |x, y| if (x, y) == (2.0, 2.0) { 8.0 } else { 0.0 });
        let smooth = tin.smoothed(3, 0.5);
        let spike = smooth.vertices.iter().find(|v| (v.x, v.y) == (2.0, 2.0)).unwrap();
        assert!(spike.z < 2.0 && spike.z > 0.0, "{spike:?}");
        assert!(smooth.vertices.iter().filter(|v| v.x == 0.0 || v.y == 0.0 || v.x == 4.0 || v.y == 4.0).all(|v| v.z == 0.0));
    }

    #[test]
    fn simplifying_a_plane_keeps_its_edge_and_a_bump_its_top() {
        let flat = grid(8, |x, y| 0.3 * x - 0.2 * y);
        let kept = flat.simplified(1e-6);
        let inner = |t: &Tin| t.vertices.iter().skip(4).filter(|v| v.x > 0.0 && v.y > 0.0 && v.x < 8.0 && v.y < 8.0).count();
        assert_eq!(inner(&kept), 0);
        let area = |t: &Tin| t.drawn_triangles().iter().map(|[a, b, c]| (plan(*b) - plan(*a)).cross(&(plan(*c) - plan(*a))) / 2.0).sum::<f64>();
        assert!((area(&kept) - 64.0).abs() < 1e-9);
        let bump = grid(8, |x, y| if (x, y) == (3.0, 5.0) { 2.0 } else { 0.0 });
        let kept = bump.simplified(0.1);
        assert_eq!(kept.elevations().at(3.0, 5.0), Some(2.0));
    }

    #[test]
    fn bands_split_slope_and_elevation() {
        let tin = grid(10, |x, _| 0.5 * x);
        let slopes = tin.slope_bands(&[0.0, 0.25, 0.75]);
        assert_eq!((slopes[0].len(), slopes[1].len()), (0, 200));
        let arrows = tin.slope_arrows(0.5);
        assert_eq!(arrows.len(), 200);
        assert!(arrows.iter().all(|(a, b)| (b.x - a.x + 0.5).abs() < 1e-9 && (b.y - a.y).abs() < 1e-9 && (a.z - b.z - 0.25).abs() < 1e-9));
        // A plane falling toward -x faces west; the sectors run north,
        // east, south, west.
        for (fall, sector) in [((0.0, 1.0), 0), ((1.0, 0.0), 1), ((0.0, -1.0), 2), ((-1.0, 0.0), 3)] {
            let plane = grid(10, |x, y| -0.5 * (fall.0 * x + fall.1 * y));
            let counts: Vec<usize> = plane.aspect_bands(4).iter().map(Vec::len).collect();
            assert_eq!(counts[sector], 200, "{fall:?} {counts:?}");
        }
        assert_eq!(tin.mean_elevation_bands(&[f64::NEG_INFINITY, f64::INFINITY])[0].len(), 200);
        let all: Vec<usize> = (0..200).collect();
        assert_eq!(tin.outline_of(&all).len(), 1);
        let bands = tin.elevation_bands(&[0.0, 2.5, 5.0]);
        let area = |polys: &Vec<Vec<Vector3>>| -> f64 {
            polys.iter().map(|p| (0..p.len()).map(|k| plan(p[k]).cross(&plan(p[(k + 1) % p.len()]))).sum::<f64>() / 2.0).sum()
        };
        assert!((area(&bands[0]) - 50.0).abs() < 1e-9 && (area(&bands[1]) - 50.0).abs() < 1e-9);
        assert_eq!(tin.elevations().at(4.0, 3.0), Some(2.0));
        let draped = tin.drape(&[Vector2::new(1.0, 1.0), Vector2::new(9.0, 1.0)]).unwrap();
        assert!((draped[0].last().unwrap().z - 4.5).abs() < 1e-9);
    }
}
