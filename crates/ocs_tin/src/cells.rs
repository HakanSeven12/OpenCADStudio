//! Plan cells for the triangulation's searches by position. An item (a
//! vertex or an edge) is listed in every cell its padded plan segment
//! touches, so a search over the cells a padded query segment touches
//! returns every item within the two paddings of it, as well as others;
//! the caller keeps its exact test. An item touching too many cells is kept
//! in `wide` and returned by every search, and a search touching too many
//! cells answers `None` so the caller scans everything, as without cells.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crate::Vector3;

/// The most cells an item is listed in or a search visits.
const MOST: usize = 4096;

pub(crate) struct Cells<T> {
    size: f64,
    map: HashMap<(i64, i64), Vec<T>>,
    wide: HashSet<T>,
}

impl<T: Copy + Eq + Hash> Cells<T> {
    /// Cells of `size` drawing units (a fraction of the extent).
    pub(crate) fn new(size: f64) -> Self {
        Cells { size: if size.is_finite() && size > 0.0 { size } else { 1.0 }, map: HashMap::new(), wide: HashSet::new() }
    }

    /// A size giving 128 cells across `vertices`' plan extent.
    pub(crate) fn size_for(vertices: &[Vector3]) -> f64 {
        let (mut lo, mut hi) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
        for v in vertices.iter().filter(|v| v.x.is_finite() && v.y.is_finite()) {
            lo = (lo.0.min(v.x), lo.1.min(v.y));
            hi = (hi.0.max(v.x), hi.1.max(v.y));
        }
        let extent = (hi.0 - lo.0).max(hi.1 - lo.1);
        if extent.is_finite() && extent > 0.0 {
            extent / 128.0
        } else {
            1.0
        }
    }

    /// The cells the segment `a b` padded by `pad` touches, `None` past [`MOST`].
    fn touched(&self, a: Vector3, b: Vector3, pad: f64) -> Option<Vec<(i64, i64)>> {
        let s = self.size;
        let pad = pad.max(0.0) + s * 1e-9;
        if ![a.x, a.y, b.x, b.y, pad].iter().all(|v| v.is_finite()) {
            return None;
        }
        let cell = |v: f64| (v / s).floor();
        let (minx, maxx) = (a.x.min(b.x), a.x.max(b.x));
        let (c0, c1) = (cell(minx - pad), cell(maxx + pad));
        if c1 - c0 >= MOST as f64 {
            return None;
        }
        // The segment's plan height at `x`, clamped to its own x range.
        let y_at = |x: f64| {
            let x = x.clamp(minx, maxx);
            if b.x == a.x {
                (a.y.min(b.y), a.y.max(b.y))
            } else {
                let y = a.y + (x - a.x) * (b.y - a.y) / (b.x - a.x);
                (y, y)
            }
        };
        let mut out = Vec::new();
        let mut cx = c0;
        while cx <= c1 {
            let (xl, xr) = (cx * s - pad, (cx + 1.0) * s + pad);
            let (l, r) = (y_at(xl), y_at(xr));
            let (ylo, yhi) = (l.0.min(r.0) - pad, l.1.max(r.1) + pad);
            let (r0, r1) = (cell(ylo), cell(yhi));
            if (r1 - r0) as usize + out.len() >= MOST {
                return None;
            }
            let mut cy = r0;
            while cy <= r1 {
                out.push((cx as i64, cy as i64));
                cy += 1.0;
            }
            cx += 1.0;
        }
        Some(out)
    }

    /// Lists `item` along the segment `a b` padded by `pad`; `wide` keeps it
    /// out of the cells (an item whose position can change).
    pub(crate) fn add(&mut self, item: T, a: Vector3, b: Vector3, pad: f64, wide: bool) {
        match (wide, self.touched(a, b, pad)) {
            (false, Some(cells)) => {
                for c in cells {
                    self.map.entry(c).or_default().push(item);
                }
            }
            _ => {
                self.wide.insert(item);
            }
        }
    }

    /// Takes out `item`, listed by [`Self::add`] with the same arguments.
    pub(crate) fn remove(&mut self, item: T, a: Vector3, b: Vector3, pad: f64, wide: bool) {
        match (wide, self.touched(a, b, pad)) {
            (false, Some(cells)) => {
                for c in cells {
                    if let Some(list) = self.map.get_mut(&c) {
                        if let Some(k) = list.iter().position(|x| *x == item) {
                            list.swap_remove(k);
                        }
                        if list.is_empty() {
                            self.map.remove(&c);
                        }
                    }
                }
            }
            _ => {
                self.wide.remove(&item);
            }
        }
    }

    /// Every item listed near the segment `a b` padded by `pad`, each once,
    /// in no particular order; `None` when the search would visit too many cells.
    pub(crate) fn near(&self, a: Vector3, b: Vector3, pad: f64) -> Option<Vec<T>> {
        let cells = self.touched(a, b, pad)?;
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for c in cells {
            if let Some(list) = self.map.get(&c) {
                out.extend(list.iter().copied().filter(|x| seen.insert(*x)));
            }
        }
        out.extend(self.wide.iter().copied().filter(|x| seen.insert(*x)));
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_finds_what_is_within_both_paddings() {
        let v = |x, y| Vector3::new(x, y, 0.0);
        let mut cells: Cells<u32> = Cells::new(1.0);
        cells.add(1, v(0.5, 0.5), v(9.5, 7.3), 0.0, false);
        cells.add(2, v(20.0, 20.0), v(20.0, 20.0), 0.0, false);
        cells.add(3, v(0.0, 0.0), v(0.0, 0.0), 0.0, true);
        fn found(cells: &Cells<u32>, a: Vector3, b: Vector3, pad: f64) -> Vec<u32> {
            let mut f = cells.near(a, b, pad).unwrap();
            f.sort();
            f
        }
        assert_eq!(found(&cells, v(5.0, 0.0), v(5.0, 10.0), 0.0), vec![1, 3], "a crossing segment and the wide item");
        assert_eq!(found(&cells, v(20.4, 20.4), v(20.4, 20.4), 0.5), vec![2, 3]);
        assert_eq!(found(&cells, v(30.0, 30.0), v(30.0, 30.0), 0.1), vec![3]);
        cells.remove(1, v(0.5, 0.5), v(9.5, 7.3), 0.0, false);
        cells.remove(3, v(0.0, 0.0), v(0.0, 0.0), 0.0, true);
        assert!(found(&cells, v(5.0, 0.0), v(5.0, 10.0), 0.0).is_empty());
        assert!(cells.near(v(0.0, 0.0), v(1e6, 1e6), 0.0).is_none(), "too many cells: scan everything");
    }
}
