// Ported from acadrust (MPL-2.0), classes/civil/create/tin_fill.rs; this file stays under MPL-2.0.
//! The hidden fill of a surface given by its triangles: triangles over the
//! rest of the bounding corners' rectangle, around the given triangles and
//! in their holes, between the given triangles' boundary edges.
//!
//! The uncovered region is cut into faces by the boundary edges: the
//! rectangle less the surface, and each hole of the surface less the
//! islands inside it. Each face is one counter-clockwise ring with its
//! holes bridged in, then cut into triangles by ear clipping. No point is
//! added, so every fill triangle uses the given points and the corners.

use crate::Vector3;
use std::collections::HashMap;

fn orient(a: Vector3, b: Vector3, c: Vector3) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn area(points: &[Vector3], ring: &[usize]) -> f64 {
    let n = ring.len();
    (0..n).map(|i| {
        let (a, b) = (points[ring[i]], points[ring[(i + 1) % n]]);
        a.x * b.y - b.x * a.y
    }).sum::<f64>() / 2.0
}

/// `p` strictly inside the ring (even-odd).
fn inside(points: &[Vector3], ring: &[usize], p: Vector3) -> bool {
    let mut inside = false;
    let n = ring.len();
    for i in 0..n {
        let (a, b) = (points[ring[i]], points[ring[(i + 1) % n]]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y) {
            inside = !inside;
        }
    }
    inside
}

/// The rings the uncovered region is bounded by: each boundary edge
/// reversed (the uncovered side is on its left), joined end to end. Where
/// several edges leave one point (two loops touching), the one turning
/// most to the left of the arriving edge is taken. That pairs each
/// arriving edge with one leaving edge, so a ring is traced from any of its
/// edges until it comes back to that edge; a point where loops touch may
/// appear twice in one ring. The edges are taken in sorted order, so the
/// rings do not depend on the order of `boundary`.
fn rings(points: &[Vector3], boundary: &[(usize, usize)]) -> Option<Vec<Vec<usize>>> {
    let mut leaving: HashMap<usize, Vec<usize>> = HashMap::new();
    for (a, b) in boundary {
        leaving.entry(*b).or_default().push(*a);
    }
    // The edge leaving `at` that follows the edge arriving from `prev`.
    let next = |prev: usize, at: usize| -> Option<usize> {
        let out = leaving.get(&at)?;
        if out.len() == 1 {
            return Some(out[0]);
        }
        // The most left turn: the smallest clockwise angle from the
        // reversed arriving direction.
        let back = (points[prev].x - points[at].x, points[prev].y - points[at].y);
        let base = back.1.atan2(back.0);
        let turn = |n: usize| {
            let d = (points[n].x - points[at].x, points[n].y - points[at].y);
            let mut t = base - d.1.atan2(d.0);
            while t <= 0.0 {
                t += std::f64::consts::TAU;
            }
            t
        };
        out.iter().copied().min_by(|i, j| turn(*i).total_cmp(&turn(*j)))
    };
    let mut edges: Vec<(usize, usize)> = boundary.iter().map(|(a, b)| (*b, *a)).collect();
    edges.sort_unstable();
    let mut used = std::collections::HashSet::new();
    let mut rings = Vec::new();
    for &(s, t) in &edges {
        if used.contains(&(s, t)) {
            continue;
        }
        let mut ring = vec![s];
        let (mut prev, mut at) = (s, t);
        loop {
            if !used.insert((prev, at)) {
                return None;
            }
            let n = next(prev, at)?;
            if (at, n) == (s, t) {
                break;
            }
            ring.push(at);
            prev = at;
            at = n;
        }
        rings.push(ring);
    }
    Some(rings)
}

/// Joins the holes into the outer ring, rightmost hole first: a bridge
/// from the hole's rightmost point to a point of the ring it sees.
fn bridge(points: &[Vector3], mut outer: Vec<usize>, mut holes: Vec<Vec<usize>>) -> Option<Vec<usize>> {
    let right = |ring: &[usize]| (0..ring.len()).max_by(|i, j| points[ring[*i]].x.total_cmp(&points[ring[*j]].x).then(points[ring[*j]].y.total_cmp(&points[ring[*i]].y))).unwrap();
    holes.sort_by(|a, b| points[b[right(b)]].x.total_cmp(&points[a[right(a)]].x));
    for hole in holes {
        let h = right(&hole);
        let m = points[hole[h]];
        // The nearest crossing of the ray from `m` to +x with the ring.
        let n = outer.len();
        let mut best: Option<(f64, usize)> = None;
        for i in 0..n {
            let (a, b) = (points[outer[i]], points[outer[(i + 1) % n]]);
            if a.y == b.y || m.y < a.y.min(b.y) || m.y > a.y.max(b.y) {
                continue;
            }
            let x = a.x + (m.y - a.y) * (b.x - a.x) / (b.y - a.y);
            if x < m.x || best.is_some_and(|(bx, _)| x >= bx) {
                continue;
            }
            // The edge's end further right, or the end the ray meets.
            let pick = if a.y == m.y { i } else if b.y == m.y { (i + 1) % n } else if a.x > b.x { i } else { (i + 1) % n };
            best = Some((x, pick));
        }
        let (ix, mut p) = best?;
        // A ring point inside the triangle m, crossing, candidate blocks
        // the view; take the one at the smallest angle to the ray.
        let (i_pt, cand) = (Vector3::new(ix, m.y, 0.0), points[outer[p]]);
        let mut angle = f64::INFINITY;
        let tri = if orient(m, i_pt, cand) >= 0.0 { [m, i_pt, cand] } else { [m, cand, i_pt] };
        for (k, v) in outer.iter().enumerate() {
            let q = points[*v];
            if k == p || q.x < m.x {
                continue;
            }
            let prev = points[outer[(k + n - 1) % n]];
            let next = points[outer[(k + 1) % n]];
            let reflex = orient(prev, q, next) <= 0.0;
            if reflex && orient(tri[0], tri[1], q) >= 0.0 && orient(tri[1], tri[2], q) >= 0.0 && orient(tri[2], tri[0], q) >= 0.0 {
                let a = (q.y - m.y).abs().atan2(q.x - m.x);
                if a < angle || (a == angle && q.x < points[outer[p]].x) {
                    angle = a;
                    p = k;
                }
            }
        }
        // ring .. P, M, hole .., M, P ..
        let mut joined = Vec::with_capacity(n + hole.len() + 2);
        joined.extend_from_slice(&outer[..=p]);
        joined.extend(hole[h..].iter().chain(&hole[..h]));
        joined.push(hole[h]);
        joined.extend_from_slice(&outer[p..]);
        outer = joined;
    }
    Some(outer)
}

/// Ear clipping of a counter-clockwise ring (bridged holes appear as a
/// point visited twice). Only reflex points can lie in an ear, so only
/// they are tested.
fn clip(points: &[Vector3], ring: &[usize], out: &mut Vec<[usize; 3]>) -> Option<()> {
    let n = ring.len();
    let mut next: Vec<usize> = (0..n).map(|i| (i + 1) % n).collect();
    let mut prev: Vec<usize> = (0..n).map(|i| (i + n - 1) % n).collect();
    let mut alive = vec![true; n];
    let pos = |i: usize| points[ring[i]];
    let mut left = n;
    let mut i = 0;
    let mut tries = 0;
    while left > 3 {
        let (p, q) = (prev[i], next[i]);
        let convex = orient(pos(p), pos(i), pos(q)) > 0.0;
        let ear = convex && {
            let (a, b, c) = (pos(p), pos(i), pos(q));
            let mut k = next[q];
            let mut clear = true;
            while k != p {
                let v = ring[k];
                if v != ring[p] && v != ring[i] && v != ring[q] {
                    let r = pos(k);
                    let reflex = orient(pos(prev[k]), r, pos(next[k])) <= 0.0;
                    if reflex && orient(a, b, r) >= 0.0 && orient(b, c, r) >= 0.0 && orient(c, a, r) >= 0.0 {
                        clear = false;
                        break;
                    }
                }
                k = next[k];
            }
            clear
        };
        if ear {
            out.push([ring[p], ring[i], ring[q]]);
            alive[i] = false;
            next[p] = q;
            prev[q] = p;
            left -= 1;
            tries = 0;
            i = p;
        } else {
            i = q;
            tries += 1;
            if tries > left {
                return None;
            }
        }
    }
    let (p, q) = (prev[i], next[i]);
    (orient(pos(p), pos(i), pos(q)) > 0.0).then(|| out.push([ring[p], ring[i], ring[q]]))
}

/// The fill triangles, counter-clockwise, as indices into `points` (the
/// four corners first, counter-clockwise from the lower left), given the
/// boundary edges of the given triangles (each with the surface on its
/// left). `None` when the boundary does not cut the rectangle into faces
/// the clipping can fill (crossing or touching boundary edges).
pub fn fill(points: &[Vector3], boundary: &[(usize, usize)]) -> Option<Vec<[usize; 3]>> {
    let mut outers = vec![vec![0, 1, 2, 3]];
    let mut holes = Vec::new();
    for ring in rings(points, boundary)? {
        if area(points, &ring) > 0.0 {
            outers.push(ring);
        } else {
            holes.push(ring);
        }
    }
    // Each hole ring goes into the smallest outer ring holding it.
    let sizes: Vec<f64> = outers.iter().map(|r| area(points, r)).collect();
    let mut faces: Vec<Vec<Vec<usize>>> = vec![Vec::new(); outers.len()];
    for hole in holes {
        let mut best: Option<usize> = None;
        for (k, outer) in outers.iter().enumerate() {
            // A hole point that is not also a point of the outer ring.
            let Some(probe) = hole.iter().find(|v| !outer.contains(v)) else { continue };
            if inside(points, outer, points[*probe]) && best.map_or(true, |b| sizes[k] < sizes[b]) {
                best = Some(k);
            }
        }
        faces[best?].push(hole);
    }
    let mut out = Vec::new();
    for (outer, holes) in outers.into_iter().zip(faces) {
        let ring = bridge(points, outer, holes)?;
        clip(points, &ring, &mut out)?;
    }
    Some(out)
}
