// Ported from acadrust (MPL-2.0), classes/civil/tin.rs; this file stays under MPL-2.0.
//! A surface's outline and contours, from its drawn triangles.

use crate::{Tin, Vector3};

impl Tin {
    /// Outline of the drawn triangles: every edge without a drawn
    /// neighbour, joined into loops.
    pub fn boundary(&self) -> Vec<Vec<Vector3>> {
        let drawn: std::collections::HashSet<(usize, usize)> = self
            .triangles
            .iter()
            .zip(&self.drawn)
            .filter(|(_, d)| **d)
            .flat_map(|(t, _)| (0..3).map(move |k| (t[k], t[(k + 1) % 3])))
            .collect();
        let edges: Vec<(usize, usize)> = drawn.iter().copied().filter(|(a, b)| !drawn.contains(&(*b, *a))).collect();
        chain(&edges)
            .into_iter()
            .map(|keys| keys.iter().map(|&v| self.vertices[v]).collect())
            .collect()
    }

    /// Contour polylines at every multiple of `interval`, with their
    /// elevation. A vertex exactly at a contour elevation counts as above
    /// it; an edge with both ends at a contour elevation, between a
    /// triangle rising from it and a flat one west of it (or none), is
    /// that contour too (measured: a grading's face rising from a flat pad
    /// draws the contour along the edge they share, as one falling to it
    /// does; a plane rising from the surface's border draws it along the
    /// border).
    pub fn contours(&self, interval: f64) -> Vec<(f64, Vec<Vector3>)> {
        use std::collections::HashMap;
        if interval.is_nan() || interval <= 0.0 {
            return Vec::new();
        }
        type Edge = (usize, usize);
        let key = |a: usize, b: usize| (a.min(b), a.max(b));
        // Each drawn edge's opposite corners.
        let mut opposite: HashMap<Edge, Vec<usize>> = HashMap::new();
        for (t, _) in self.triangles.iter().zip(&self.drawn).filter(|(_, d)| **d) {
            for k in 0..3 {
                opposite.entry(key(t[k], t[(k + 1) % 3])).or_default().push(t[(k + 2) % 3]);
            }
        }
        let mut levels: HashMap<i64, Vec<(Edge, Edge)>> = HashMap::new();
        for (triangle, _) in self.triangles.iter().zip(&self.drawn).filter(|(_, d)| **d) {
            let v = *triangle;
            let z = v.map(|i| self.vertices[i].z);
            let low = (z.iter().copied().fold(f64::INFINITY, f64::min) / interval).ceil() as i64;
            let high = (z.iter().copied().fold(f64::NEG_INFINITY, f64::max) / interval).floor() as i64;
            for level in low..=high {
                let h = level as f64 * interval;
                let crossed: Vec<Edge> = (0..3)
                    .filter(|&e| (z[e] >= h) != (z[(e + 1) % 3] >= h))
                    .map(|e| key(v[e], v[(e + 1) % 3]))
                    .collect();
                if let [a, b] = crossed[..] {
                    levels.entry(level).or_default().push((a, b));
                }
                // Two corners at the level, the third above it, the
                // triangle across their edge flat or missing.
                for k in 0..3 {
                    let (a, b, c) = (v[k], v[(k + 1) % 3], v[(k + 2) % 3]);
                    let across: Vec<usize> = opposite[&key(a, b)].iter().copied().filter(|&o| o != c).collect();
                    let flat_across = across.iter().all(|&o| self.vertices[o].z == h);
                    // Beside a flat triangle only when the rising one is
                    // west of the edge (measured on six pads, i1 and v1 to
                    // v5: a flat corner's edge with the rise east of it
                    // draws nothing); an edge along x draws nothing with
                    // the rise north or south of it (measured on a pad).
                    let (p, q, r) = (self.vertices[a], self.vertices[b], self.vertices[c]);
                    let (p, q) = if q.y < p.y { (q, p) } else { (p, q) };
                    let west = q.y != p.y && (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x) > 0.0;
                    if z[k] == h && z[(k + 1) % 3] == h && z[(k + 2) % 3] > h && flat_across && (across.is_empty() || west) {
                        // Keyed by the corners themselves, so that the edges
                        // round a flat area join into one line.
                        levels.entry(level).or_default().push(((a, a), (b, b)));
                    }
                }
            }
        }
        let mut out = Vec::new();
        let mut ordered: Vec<_> = levels.into_iter().collect();
        ordered.sort_by_key(|(level, _)| *level);
        for (level, segments) in ordered {
            let h = level as f64 * interval;
            let at = |(a, b): Edge| {
                let (p, q) = (self.vertices[a], self.vertices[b]);
                if a == b {
                    return Vector3::new(p.x, p.y, h);
                }
                let t = (h - p.z) / (q.z - p.z);
                Vector3::new(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t, h)
            };
            for keys in chain(&segments) {
                out.push((h, keys.into_iter().map(at).collect()));
            }
        }
        out
    }
}

/// Join `(a, b)` segments sharing end keys into polylines of keys.
fn chain<K: Copy + Eq + std::hash::Hash>(segments: &[(K, K)]) -> Vec<Vec<K>> {
    use std::collections::HashMap;
    let mut at: HashMap<K, Vec<usize>> = HashMap::new();
    for (i, (a, b)) in segments.iter().enumerate() {
        at.entry(*a).or_default().push(i);
        at.entry(*b).or_default().push(i);
    }
    let mut used = vec![false; segments.len()];
    let mut out = Vec::new();
    // Open chains start at a key one segment touches; the rest are loops.
    let mut starts: Vec<usize> = (0..segments.len())
        .filter(|&i| at[&segments[i].0].len() == 1 || at[&segments[i].1].len() == 1)
        .collect();
    starts.extend(0..segments.len());
    for first in starts {
        if used[first] {
            continue;
        }
        used[first] = true;
        let (a, b) = segments[first];
        let mut keys = if at[&a].len() == 1 { vec![a, b] } else { vec![b, a] };
        loop {
            let tail = *keys.last().unwrap();
            let Some(&next) = at[&tail].iter().find(|&&i| !used[i]) else {
                break;
            };
            used[next] = true;
            let (p, q) = segments[next];
            keys.push(if p == tail { q } else { p });
        }
        out.push(keys);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_contour_round_a_flat_pad_with_rising_sides_keeps_its_west_side() {
        let square = |r: f64, z: f64| [(-r, -r), (r, -r), (r, r), (-r, r)].map(|(x, y)| Vector3::new(x, y, z));
        let vertices: Vec<Vector3> = square(1.0, 0.0).into_iter().chain(square(2.0, 1.0)).collect();
        let mut triangles = vec![[0, 1, 2], [0, 2, 3]];
        for k in 0..4 {
            let n = (k + 1) % 4;
            triangles.extend([[k, k + 4, n + 4], [k, n + 4, n]]);
        }
        let drawn = vec![true; triangles.len()];
        let contours = Tin { vertices, triangles, drawn }.contours(5.0);
        assert_eq!(contours.len(), 1, "{contours:?}");
        let line = &contours[0].1;
        assert_eq!(line.len(), 2, "{line:?}");
        assert!(line.iter().all(|p| p.x == -1.0), "{line:?}");
    }
}
