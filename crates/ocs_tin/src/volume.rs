// Ported from acadrust (MPL-2.0), classes/civil/create/grid.rs; this file stays under MPL-2.0.
//! Grid volumes: the comparison surface's elevation minus the base's at
//! every node of a grid.

use crate::{invalid, Error, Vector2, Vector3};

/// The nodes of a grid volume, origin (0, 0): column `first_column + k`
/// holds `columns[k]`, whose node `first_row + m` is `nodes[m]` (`None`: a
/// hole, where a surface is missing).
#[derive(Debug, Clone, PartialEq)]
pub struct GridNodes {
    pub first_column: i32,
    pub first_row: i32,
    pub rows: u32,
    /// Per column, its first row and its nodes.
    pub columns: Vec<(i32, Vec<Option<f64>>)>,
}

/// The plan extent of a triangle set: (x0, y0, x1, y1).
fn extent(t: &[[Vector3; 3]]) -> (f64, f64, f64, f64) {
    t.iter().flatten().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |r, p| (r.0.min(p.x), r.1.min(p.y), r.2.max(p.x), r.3.max(p.y)))
}

/// Refused unless both surfaces have triangles and their plan extents
/// share an area.
pub fn check_overlap(base: &[[Vector3; 3]], comparison: &[[Vector3; 3]]) -> Result<(), Error> {
    if base.is_empty() || comparison.is_empty() {
        return Err(invalid("a volume source surface has no triangles"));
    }
    let (eb, ec) = (extent(base), extent(comparison));
    if eb.0.max(ec.0) >= eb.2.min(ec.2) || eb.1.max(ec.1) >= eb.3.min(ec.3) {
        return Err(invalid("the surfaces do not overlap"));
    }
    Ok(())
}

/// The grid volume of two surfaces' drawn triangles, on a grid of the
/// given spacing and orientation (radians, origin (0, 0)) spanning the
/// overlap of their plan extents: from the floor of its lowest to the
/// floor of its highest grid index, empty columns kept.
pub fn grid_volume(base: Vec<[Vector3; 3]>, comparison: Vec<[Vector3; 3]>, spacing: Vector2, orientation: f64) -> Result<GridNodes, Error> {
    if !(spacing.x > 0.0 && spacing.y > 0.0 && orientation.is_finite()) {
        return Err(invalid("a grid needs a positive spacing"));
    }
    check_overlap(&base, &comparison)?;
    let (eb, ec) = (extent(&base), extent(&comparison));
    let (x0, y0, x1, y1) = (eb.0.max(ec.0), eb.1.max(ec.1), eb.2.min(ec.2), eb.3.min(ec.3));
    let (b, c) = (Located::new(base), Located::new(comparison));
    let (s, co) = orientation.sin_cos();
    let local = |x: f64, y: f64| ((x * co + y * s) / spacing.x, (-x * s + y * co) / spacing.y);
    let position = |i: i32, j: i32| {
        let (dx, dy) = (f64::from(i) * spacing.x, f64::from(j) * spacing.y);
        (dx * co - dy * s, dx * s + dy * co)
    };
    let corners = [local(x0, y0), local(x1, y0), local(x1, y1), local(x0, y1)];
    let lo = |f: fn(&(f64, f64)) -> f64| corners.iter().map(f).fold(f64::MAX, f64::min).floor() as i32;
    let hi = |f: fn(&(f64, f64)) -> f64| corners.iter().map(f).fold(f64::MIN, f64::max).floor() as i32;
    let (i0, i1, j0, j1) = (lo(|p| p.0), hi(|p| p.0), lo(|p| p.1), hi(|p| p.1));
    let mut grid = GridNodes { first_column: i0, first_row: j0, rows: (j1 - j0 + 1) as u32, columns: Vec::new() };
    for i in i0..=i1 {
        let mut nodes: Vec<(i32, f64)> = Vec::new();
        for j in j0..=j1 {
            let (x, y) = position(i, j);
            if let (Some(zb), Some(zc)) = (b.elevation_at(x, y), c.elevation_at(x, y)) {
                nodes.push((j, zc - zb));
            }
        }
        // A column keeps its nodes from the first to the last, holes between.
        grid.columns.push(match (nodes.first(), nodes.last()) {
            (Some(&(first, _)), Some(&(last, _))) => {
                let mut v = vec![None; (last - first + 1) as usize];
                for (j, z) in nodes {
                    v[(j - first) as usize] = Some(z);
                }
                (first, v)
            }
            _ => (0, Vec::new()),
        });
    }
    if grid.columns.iter().all(|c| c.1.is_empty()) {
        return Err(invalid("the surfaces do not overlap"));
    }
    Ok(grid)
}

/// A TIN's drawn triangles in buckets of a plan grid, each triangle in
/// every cell its box touches, for the elevation at a point.
pub(crate) struct Located {
    tris: Vec<[Vector3; 3]>,
    origin: (f64, f64),
    size: f64,
    columns: usize,
    rows: usize,
    cells: Vec<Vec<u32>>,
}

impl Located {
    pub(crate) fn new(tris: Vec<[Vector3; 3]>) -> Located {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        let mut span = 0.0;
        for t in &tris {
            let (lo, hi) = (t.iter().fold((f64::MAX, f64::MAX), |r, p| (r.0.min(p.x), r.1.min(p.y))), t.iter().fold((f64::MIN, f64::MIN), |r, p| (r.0.max(p.x), r.1.max(p.y))));
            (x0, y0, x1, y1) = (x0.min(lo.0), y0.min(lo.1), x1.max(hi.0), y1.max(hi.1));
            span += (hi.0 - lo.0).max(hi.1 - lo.1);
        }
        // Cells about the size of a triangle, at most four per triangle.
        let mut size = (span / tris.len().max(1) as f64).max(1e-9);
        let n = |size: f64| (((x1 - x0) / size).floor() as usize + 1, ((y1 - y0) / size).floor() as usize + 1);
        while n(size).0 * n(size).1 > 4 * tris.len() + 16 {
            size *= 2.0;
        }
        let (columns, rows) = n(size);
        let mut l = Located { tris: Vec::new(), origin: (x0, y0), size, columns, rows, cells: vec![Vec::new(); columns * rows] };
        for (k, t) in tris.iter().enumerate() {
            let (i0, j0) = l.cell(t.iter().fold((f64::MAX, f64::MAX), |r, p| (r.0.min(p.x), r.1.min(p.y))));
            let (i1, j1) = l.cell(t.iter().fold((f64::MIN, f64::MIN), |r, p| (r.0.max(p.x), r.1.max(p.y))));
            for j in j0..=j1 {
                for i in i0..=i1 {
                    l.cells[j * columns + i].push(k as u32);
                }
            }
        }
        l.tris = tris;
        l
    }

    fn cell(&self, (x, y): (f64, f64)) -> (usize, usize) {
        let f = |v: f64, o: f64, n: usize| (((v - o) / self.size).floor().max(0.0) as usize).min(n - 1);
        (f(x, self.origin.0, self.columns), f(y, self.origin.1, self.rows))
    }

    /// The elevation of the drawn triangles at a plan point.
    pub(crate) fn elevation_at(&self, x: f64, y: f64) -> Option<f64> {
        const EPS: f64 = 1e-9;
        let e = 1e-9 * self.size.max(1.0);
        if x < self.origin.0 - e || y < self.origin.1 - e || x > self.origin.0 + self.columns as f64 * self.size + e || y > self.origin.1 + self.rows as f64 * self.size + e {
            return None;
        }
        let (i, j) = self.cell((x, y));
        self.cells[j * self.columns + i].iter().find_map(|k| {
            let [a, b, c] = &self.tris[*k as usize];
            let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
            if d.abs() < 1e-12 {
                return None;
            }
            let l1 = ((b.y - c.y) * (x - c.x) + (c.x - b.x) * (y - c.y)) / d;
            let l2 = ((c.y - a.y) * (x - c.x) + (a.x - c.x) * (y - c.y)) / d;
            let l3 = 1.0 - l1 - l2;
            (l1 >= -EPS && l2 >= -EPS && l3 >= -EPS).then_some(l1 * a.z + l2 * b.z + l3 * c.z)
        })
    }
}

/// Cut, fill and plan areas of a volume surface, whose elevations are the
/// comparison surface minus the base: cut where the comparison is below the
/// base, fill where above. Volumes and areas are positive.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct VolumeReport {
    pub cut: f64,
    pub fill: f64,
    pub cut_area: f64,
    pub fill_area: f64,
    pub area: f64,
}

impl VolumeReport {
    /// Fill minus cut.
    pub fn net(&self) -> f64 {
        self.fill - self.cut
    }
}

/// The volume report of a volume surface's drawn triangles. The depth is
/// linear in each triangle, so a triangle whose depths change sign is split
/// along its zero line: the corner cut off at the vertex `a` alone on its
/// side has area `area · a² / ((a − b)(a − c))` and signed volume
/// `area · a³ / (3 (a − b)(a − c))`, and both stay exact.
pub fn volume_report(triangles: impl IntoIterator<Item = [Vector3; 3]>) -> VolumeReport {
    let mut r = VolumeReport::default();
    for [p, q, s] in triangles {
        let area = ((q.x - p.x) * (s.y - p.y) - (s.x - p.x) * (q.y - p.y)).abs() / 2.0;
        r.area += area;
        // The part above zero of depths `d`: (volume, area).
        let above = |d: [f64; 3]| {
            let corner = |i: usize| {
                let (a, b, c) = (d[i], d[(i + 1) % 3], d[(i + 2) % 3]);
                let share = area * a * a / ((a - b) * (a - c));
                (share * a / 3.0, share)
            };
            let total = (area * (d[0] + d[1] + d[2]) / 3.0, area);
            match d.iter().filter(|z| **z > 0.0).count() {
                0 => (0.0, 0.0),
                1 => corner(d.iter().position(|z| *z > 0.0).unwrap_or(0)),
                2 => {
                    let c = corner(d.iter().position(|z| *z <= 0.0).unwrap_or(0));
                    (total.0 - c.0, total.1 - c.1)
                }
                _ => total,
            }
        };
        let (fill, fill_area) = above([p.z, q.z, s.z]);
        let (cut, cut_area) = above([-p.z, -q.z, -s.z]);
        r.fill += fill;
        r.fill_area += fill_area;
        r.cut += cut;
        r.cut_area += cut_area;
    }
    r
}

/// The volume report between `base` and `comparison` (drawn triangles, in
/// drawing units of `unit` metres) inside the closed plan `outline`
/// (without its closing point): the exact volume overlay cut along the
/// outline (see [`crate::overlay::volume_overlay`]).
pub fn bounded_volume(base: &[[Vector3; 3]], comparison: &[[Vector3; 3]], unit: f64, outline: &[Vector3]) -> Result<VolumeReport, Error> {
    let boundary = [(crate::BoundaryKind::Outer, vec![outline.to_vec()])];
    let (vertices, triangles, hidden) = crate::overlay::volume_overlay(base, comparison, unit, &boundary)?;
    Ok(volume_report(triangles.iter().zip(&hidden).filter(|(_, h)| !**h).map(|(t, _)| t.map(|i| vertices[i]))))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The unit square as two triangles, at depth `f(x, y)`.
    fn square(f: fn(f64, f64) -> f64) -> Vec<[Vector3; 3]> {
        let v = |x: f64, y: f64| Vector3::new(x, y, f(x, y));
        vec![[v(0.0, 0.0), v(1.0, 0.0), v(1.0, 1.0)], [v(0.0, 0.0), v(1.0, 1.0), v(0.0, 1.0)]]
    }

    #[test]
    fn crossing_planes_split_at_the_zero_line() {
        let close = |r: VolumeReport, cut: f64, fill: f64| (r.cut - cut).abs() < 1e-12 && (r.fill - fill).abs() < 1e-12 && (r.area - 1.0).abs() < 1e-12;
        assert!(close(volume_report(square(|_, _| 2.0)), 0.0, 2.0));
        assert!(close(volume_report(square(|x, _| -x)), 0.5, 0.0));
        assert!(close(volume_report(square(|x, _| x - 0.5)), 0.125, 0.125));
        assert!(close(volume_report(square(|x, y| x + y - 1.0)), 1.0 / 6.0, 1.0 / 6.0));
    }

    #[test]
    fn crossing_planes_split_the_plan_area_at_the_zero_line() {
        let close = |r: VolumeReport, cut: f64, fill: f64| (r.cut_area - cut).abs() < 1e-12 && (r.fill_area - fill).abs() < 1e-12;
        assert!(close(volume_report(square(|_, _| 2.0)), 0.0, 1.0));
        assert!(close(volume_report(square(|x, _| x - 0.5)), 0.5, 0.5));
        assert!(close(volume_report(square(|x, y| x + y - 0.5)), 0.125, 0.875));
    }

    #[test]
    fn an_outline_limits_the_volume_to_its_inside() {
        let plane = |z: f64| {
            let v = |x: f64, y: f64| Vector3::new(x, y, z);
            vec![[v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0)], [v(0.0, 0.0), v(10.0, 10.0), v(0.0, 10.0)]]
        };
        let outline = [Vector3::new(2.0, 2.0, 0.0), Vector3::new(5.0, 2.0, 0.0), Vector3::new(5.0, 6.0, 0.0), Vector3::new(2.0, 6.0, 0.0)];
        let r = bounded_volume(&plane(0.0), &plane(1.5), 1.0, &outline).unwrap();
        assert!((r.fill - 18.0).abs() < 1e-6 && r.cut.abs() < 1e-9 && (r.area - 12.0).abs() < 1e-6, "{r:?}");
    }

    #[test]
    fn a_raised_copy_has_its_rise_at_every_node() {
        let p = Vector3::new;
        let square = |z: f64| vec![[p(0.0, 0.0, z), p(10.0, 0.0, z), p(10.0, 10.0, z)], [p(0.0, 0.0, z), p(10.0, 10.0, z), p(0.0, 10.0, z)]];
        let g = grid_volume(square(1.0), square(3.5), Vector2::new(2.0, 2.0), 0.0).unwrap();
        assert_eq!((g.first_column, g.first_row, g.rows, g.columns.len()), (0, 0, 6, 6));
        assert!(g.columns.iter().flat_map(|c| &c.1).all(|z| z.is_some_and(|z| (z - 2.5).abs() < 1e-12)));
        let shifted: Vec<_> = square(0.0).into_iter().map(|t| t.map(|v| p(v.x + 20.0, v.y, v.z))).collect();
        assert!(grid_volume(square(0.0), shifted, Vector2::new(2.0, 2.0), 0.0).is_err());
    }
}
