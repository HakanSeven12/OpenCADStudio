// Ported from acadrust (MPL-2.0), classes/civil/create/tin.rs; this file stays under MPL-2.0.
//! Delaunay triangulation of a surface's points inside four bounding
//! corners: the stored form of a TIN (corners first, then the points).

use crate::Vector3;

/// How far the four bounding corners lie outside the points' extents.
pub const CORNER_MARGIN: f64 = 100.0;

/// A triangulation as the surface stores it: the four bounding corners
/// first, then the points; counter-clockwise triangles with the triangle
/// across the edge that starts at each vertex (-1 on the outside), the
/// triangles that use a corner hidden.
#[derive(Debug, Clone, PartialEq)]
pub struct Triangulation {
    pub vertices: Vec<Vector3>,
    pub triangles: Vec<[usize; 3]>,
}

/// `true` when `p` is inside the circle through the counter-clockwise
/// triangle `a, b, c`.
fn in_circle(a: Vector3, b: Vector3, c: Vector3, p: Vector3) -> bool {
    let (ax, ay, bx, by, cx, cy) = (a.x - p.x, a.y - p.y, b.x - p.x, b.y - p.y, c.x - p.x, c.y - p.y);
    let det = (ax * ax + ay * ay) * (bx * cy - cx * by) - (bx * bx + by * by) * (ax * cy - cx * ay) + (cx * cx + cy * cy) * (ax * by - bx * ay);
    det > 0.0
}

/// Delaunay triangulation of `points` (distinct in plan) inside a rectangle
/// of four corners `CORNER_MARGIN` outside the extents of `extent`, which
/// holds `points` (Bowyer-Watson). Each point is found by walking across
/// the triangles from the last one made, and its cavity grows from there
/// across the edges (the triangles whose circle holds a point of a
/// Delaunay triangulation are connected), so a cloud of many points builds
/// in near-linear time; the cavity is taken in index order, so the result
/// is the one every triangle tested per point gives.
pub fn triangulate_in(extent: &[Vector3], points: &[Vector3]) -> Triangulation {
    let (mut lo, mut hi) = (extent[0], extent[0]);
    for p in extent {
        lo = Vector3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
        hi = Vector3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
    }
    let m = CORNER_MARGIN;
    let corner = |x: f64, y: f64| {
        // A corner's elevation is the nearest point's.
        let near = extent.iter().min_by(|a, b| ((a.x - x).powi(2) + (a.y - y).powi(2)).total_cmp(&((b.x - x).powi(2) + (b.y - y).powi(2)))).unwrap();
        Vector3::new(x, y, near.z)
    };
    let corners = [
        corner(lo.x - m, lo.y - m),
        corner(hi.x + m, lo.y - m),
        corner(hi.x + m, hi.y + m),
        corner(lo.x - m, hi.y + m),
    ];
    triangulate_with_corners(corners, points)
}

pub fn triangulate_with_corners(corners: [Vector3; 4], points: &[Vector3]) -> Triangulation {
    let mut vertices = corners.to_vec();
    let mut triangles: Vec<[usize; 3]> = vec![[0, 1, 2], [0, 2, 3]];
    // The triangle on the left of each directed edge.
    let mut by_edge: std::collections::HashMap<(usize, usize), usize> = std::collections::HashMap::new();
    let link = |by_edge: &mut std::collections::HashMap<(usize, usize), usize>, t: usize, [a, b, c]: [usize; 3]| {
        for e in [(a, b), (b, c), (c, a)] {
            by_edge.insert(e, t);
        }
    };
    link(&mut by_edge, 0, triangles[0]);
    link(&mut by_edge, 1, triangles[1]);
    let mut last = 0;
    for p in points {
        let i = vertices.len();
        vertices.push(*p);
        // Walk towards `p`: leave by an edge `p` lies outside of.
        let mut t = last.min(triangles.len().saturating_sub(1));
        for _ in 0..triangles.len() {
            let tri = triangles[t];
            let out = (0..3).map(|k| (tri[k], tri[(k + 1) % 3])).find(|&(a, b)| orient(vertices[a], vertices[b], *p) < 0.0);
            match out.and_then(|(a, b)| by_edge.get(&(b, a))) {
                Some(&n) => t = n,
                None => break,
            }
        }
        let circle = |t: usize, tri: &[[usize; 3]]| {
            let [a, b, c] = tri[t];
            in_circle(vertices[a], vertices[b], vertices[c], *p)
        };
        let mut bad: Vec<usize> = Vec::new();
        if circle(t, &triangles) {
            let mut seen = std::collections::HashSet::from([t]);
            bad.push(t);
            let mut k = 0;
            while k < bad.len() {
                let [a, b, c] = triangles[bad[k]];
                k += 1;
                for (x, y) in [(a, b), (b, c), (c, a)] {
                    if let Some(&n) = by_edge.get(&(y, x)) {
                        if seen.insert(n) && circle(n, &triangles) {
                            bad.push(n);
                        }
                    }
                }
            }
            bad.sort_unstable();
        }
        // The cavity's boundary: edges of exactly one bad triangle.
        let mut edges: Vec<(usize, usize)> = Vec::new();
        for t in &bad {
            let [a, b, c] = triangles[*t];
            for e in [(a, b), (b, c), (c, a)] {
                if let Some(k) = edges.iter().position(|f| *f == (e.1, e.0)) {
                    edges.remove(k);
                } else {
                    edges.push(e);
                }
            }
        }
        for &t in bad.iter().rev() {
            let [a, b, c] = triangles[t];
            for e in [(a, b), (b, c), (c, a)] {
                by_edge.remove(&e);
            }
            triangles.swap_remove(t);
            // The last triangle moved into the freed place.
            if t < triangles.len() {
                link(&mut by_edge, t, triangles[t]);
            }
        }
        for (a, b) in edges {
            let tri = [a, b, i];
            link(&mut by_edge, triangles.len(), tri);
            triangles.push(tri);
        }
        last = triangles.len().saturating_sub(1);
    }
    Triangulation { vertices, triangles }
}

/// Twice the signed area of `a, b, c` in plan (positive counter-clockwise).
pub(crate) fn orient(a: Vector3, b: Vector3, c: Vector3) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_triangulation_is_delaunay_with_hidden_corner_triangles() {
        let pts: Vec<Vector3> = [(0.0, 0.0, 0.0), (10.0, 0.0, 1.0), (0.0, 10.0, 2.0), (10.0, 10.0, 3.0), (20.0, 0.0, 1.5), (20.0, 10.0, 2.5), (5.0, 5.0, 4.0), (15.0, 5.0, 3.5), (0.0, 20.0, 2.0), (20.0, 20.0, 5.0)].iter().map(|p| Vector3::new(p.0, p.1, p.2)).collect();
        let t = triangulate_in(&pts, &pts);
        assert_eq!(t.vertices.len(), 14);
        // Euler: 2n - 2 - (hull vertices: the four corners).
        assert_eq!(t.triangles.len(), 2 * 14 - 2 - 4);
        for [a, b, c] in &t.triangles {
            assert!(orient(t.vertices[*a], t.vertices[*b], t.vertices[*c]) > 0.0);
            for p in 0..t.vertices.len() {
                assert!(!in_circle(t.vertices[*a], t.vertices[*b], t.vertices[*c], t.vertices[p]) || [*a, *b, *c].contains(&p));
            }
        }
        // The points' own triangles, the ones that touch no corner.
        assert_eq!(t.triangles.iter().filter(|tr| tr.iter().all(|v| *v >= 4)).count(), 11);
    }
}
