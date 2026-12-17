// Ported from acadrust (MPL-2.0), classes/civil/create/tin_intersect.rs; this file stays under MPL-2.0.
//! Where two TIN surfaces cross: the 3D strings along which they are at
//! the same elevation.
//!
//! The two surfaces are cut along all their edges by the exact overlay of
//! `merge.rs` (the one the volume surface uses), so each piece lies on one
//! triangle of each surface and the height difference across it is one
//! plane. The crossing is where that difference is zero: a straight line
//! across each piece, ending on the piece's edges at points both pieces
//! beside an edge share. The lines are joined into strings; each point is
//! at the elevation of both surfaces.

use crate::overlay::crossing_lines;
use crate::{Error, Vector3};

/// One string of a surface intersection.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceCrossing {
    /// The points, in drawing units; each is on both surfaces. A closed
    /// string does not repeat its first point at the end.
    pub points: Vec<Vector3>,
    /// The string closes on itself (a ring, as where a mound pokes through
    /// a plane).
    pub closed: bool,
    /// The string is the edge of an area where the two surfaces coincide
    /// (are at the same elevation over an area, not only along a line).
    pub coincident: bool,
}

impl SurfaceCrossing {
    /// The 3D length of the string, the closing leg included.
    pub fn length(&self) -> f64 {
        let p = &self.points;
        let open: f64 = p.windows(2).map(|w| (w[1] - w[0]).length()).sum();
        if self.closed && p.len() > 2 {
            open + (p[0] - p[p.len() - 1]).length()
        } else {
            open
        }
    }
}

/// The intersection of two surfaces.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SurfaceIntersection {
    /// The strings where the surfaces cross, and the edges of the areas
    /// where they coincide (flagged [`SurfaceCrossing::coincident`]).
    pub strings: Vec<SurfaceCrossing>,
    /// The plan area where the surfaces coincide, in square drawing units.
    pub coincident_area: f64,
}

impl SurfaceIntersection {
    /// The crossing strings (not the coincident areas' edges).
    pub fn crossings(&self) -> impl Iterator<Item = &SurfaceCrossing> {
        self.strings.iter().filter(|s| !s.coincident)
    }

    /// The total 3D length of the crossing strings.
    pub fn crossing_length(&self) -> f64 {
        self.crossings().map(SurfaceCrossing::length).sum()
    }
}

/// The intersection of the drawn triangles `a` and `b` (drawing units of
/// `unit` metres; their triangles must not overlap within one surface):
/// the strings where the surfaces cross, joined where they meet, each
/// point at the elevation of both, and the edges of the areas where they
/// coincide (within a micrometre in height). A string shorter than
/// `min_length` (drawing units, 3D) is dropped. Surfaces that do not
/// overlap, or overlap without crossing, give no strings. A string ends
/// where it meets the edge of either surface, and where it branches (a
/// saddle, where two crossings meet at one point).
pub fn intersect_triangles(
    a: &[[Vector3; 3]],
    b: &[[Vector3; 3]],
    unit: f64,
    min_length: f64,
) -> Result<SurfaceIntersection, Error> {
    if a.is_empty() || b.is_empty() {
        return Ok(SurfaceIntersection::default());
    }
    let (lines, coincident_area) = crossing_lines(a, b, unit)?;
    let strings = lines
        .into_iter()
        .map(|(points, closed, coincident)| SurfaceCrossing {
            points,
            closed,
            coincident,
        })
        .filter(|s| s.points.len() > 1 && s.length() >= min_length)
        .collect();
    Ok(SurfaceIntersection {
        strings,
        coincident_area,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const E: f64 = 500_000.0;
    const N: f64 = 6_000_000.0;

    /// A grid of `nx` by `ny` cells from `(x0, y0)` to `(x1, y1)` (local to
    /// E, N), two counter-clockwise triangles a cell, at `z(x, y)` (local).
    fn grid(
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        nx: usize,
        ny: usize,
        z: impl Fn(f64, f64) -> f64,
    ) -> Vec<[Vector3; 3]> {
        let at = |i: usize, j: usize| {
            let (x, y) = (
                x0 + (x1 - x0) * i as f64 / nx as f64,
                y0 + (y1 - y0) * j as f64 / ny as f64,
            );
            Vector3::new(E + x, N + y, z(x, y))
        };
        let mut t = Vec::new();
        for i in 0..nx {
            for j in 0..ny {
                let (p, q, r, s) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                // Alternate the diagonal, so the two surfaces' edges differ.
                if (i + j) % 2 == 0 {
                    t.push([p, q, r]);
                    t.push([p, r, s]);
                } else {
                    t.push([p, q, s]);
                    t.push([q, r, s]);
                }
            }
        }
        t
    }

    fn near(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn two_planes_cross_in_a_straight_line() {
        // A rises 1 % east, B is flat 0.5 above A's west edge: they cross
        // 50 m east, from the south edge to the north edge.
        let a = grid(0.0, 0.0, 100.0, 100.0, 10, 10, |x, _| 100.0 + 0.01 * x);
        let b = grid(0.0, 0.0, 100.0, 100.0, 7, 9, |_, _| 100.5);
        let r = intersect_triangles(&a, &b, 1.0, 0.001).unwrap();
        assert_eq!(r.strings.len(), 1, "{r:?}");
        let s = &r.strings[0];
        assert!(!s.closed && !s.coincident);
        for p in &s.points {
            assert!(near(p.x, E + 50.0, 1e-6) && near(p.z, 100.5, 1e-9), "{p:?}");
        }
        let ys: Vec<f64> = [s.points[0].y, s.points[s.points.len() - 1].y]
            .iter()
            .map(|y| y - N)
            .collect();
        assert!(
            ys.iter().any(|y| near(*y, 0.0, 1e-6)) && ys.iter().any(|y| near(*y, 100.0, 1e-6)),
            "{ys:?}"
        );
        assert!(near(r.crossing_length(), 100.0, 1e-6));
        // A straight crossing keeps only its two ends.
        assert_eq!(s.points.len(), 2, "{:?}", s.points);
        assert_eq!(r.coincident_area, 0.0);
    }

    #[test]
    fn an_oblique_crossing_is_one_string_whichever_surface_comes_first() {
        // 0.01 x + 0.003 y = 0.6: from (60, 0) to (30, 100), past the
        // triangles' corners rather than through them.
        let a = grid(0.0, 0.0, 100.0, 100.0, 13, 11, |x, y| {
            100.0 + 0.01 * x + 0.003 * y
        });
        let b = grid(0.0, 0.0, 100.0, 100.0, 5, 8, |_, _| 100.6);
        for r in [
            intersect_triangles(&a, &b, 1.0, 0.001).unwrap(),
            intersect_triangles(&b, &a, 1.0, 0.001).unwrap(),
        ] {
            assert_eq!(r.strings.len(), 1, "{r:?}");
            assert_eq!(r.strings[0].points.len(), 2, "{r:?}");
            for p in &r.strings[0].points {
                assert!(
                    near(0.01 * (p.x - E) + 0.003 * (p.y - N), 0.6, 1e-9) && near(p.z, 100.6, 1e-9),
                    "{p:?}"
                );
            }
            assert!(near(r.crossing_length(), 30f64.hypot(100.0), 1e-6));
        }
    }

    #[test]
    fn a_cone_through_a_plane_is_a_closed_ring() {
        // A cone 10 m high at the middle, falling 1 in 2 all round, through
        // a flat plane 5 m up: a ring about 10 m from the apex.
        let a = grid(-30.0, -30.0, 30.0, 30.0, 30, 30, |x, y| {
            110.0 - 0.5 * x.hypot(y)
        });
        let b = grid(-30.0, -30.0, 30.0, 30.0, 4, 4, |_, _| 105.0);
        let r = intersect_triangles(&a, &b, 1.0, 0.001).unwrap();
        assert_eq!(r.strings.len(), 1, "{r:?}");
        let s = &r.strings[0];
        assert!(s.closed && !s.coincident);
        assert!(s.points.len() > 8);
        for p in &s.points {
            let radius = (p.x - E).hypot(p.y - N);
            assert!(
                near(p.z, 105.0, 1e-9) && (9.5..=10.0 + 1e-6).contains(&radius),
                "{p:?} at {radius}"
            );
        }
        assert!(
            near(r.crossing_length(), 2.0 * std::f64::consts::PI * 10.0, 1.0),
            "{}",
            r.crossing_length()
        );
    }

    #[test]
    fn a_partial_overlap_cuts_the_string_at_the_overlap_edge() {
        // A rises north, B is flat and covers only x 50..150: they cross at
        // y = 50, from x 50 to A's east edge at 100.
        let a = grid(0.0, 0.0, 100.0, 100.0, 10, 10, |_, y| 100.0 + 0.01 * y);
        let b = grid(50.0, 0.0, 150.0, 100.0, 6, 6, |_, _| 100.5);
        let r = intersect_triangles(&a, &b, 1.0, 0.001).unwrap();
        assert_eq!(r.strings.len(), 1, "{r:?}");
        let s = &r.strings[0];
        let mut xs: Vec<f64> = [s.points[0].x, s.points[s.points.len() - 1].x]
            .iter()
            .map(|x| x - E)
            .collect();
        xs.sort_by(f64::total_cmp);
        assert!(
            near(xs[0], 50.0, 1e-6) && near(xs[1], 100.0, 1e-6),
            "{xs:?}"
        );
        assert!(s
            .points
            .iter()
            .all(|p| near(p.y, N + 50.0, 1e-6) && near(p.z, 100.5, 1e-9)));
        // Shorter than the tolerance: dropped.
        assert!(intersect_triangles(&a, &b, 1.0, 50.5)
            .unwrap()
            .strings
            .is_empty());
    }

    #[test]
    fn surfaces_apart_or_not_crossing_give_nothing() {
        let a = grid(0.0, 0.0, 100.0, 100.0, 5, 5, |x, _| 100.0 + 0.01 * x);
        let apart = grid(200.0, 0.0, 300.0, 100.0, 5, 5, |_, _| 100.5);
        assert_eq!(
            intersect_triangles(&a, &apart, 1.0, 0.001).unwrap(),
            SurfaceIntersection::default()
        );
        let above = grid(0.0, 0.0, 100.0, 100.0, 3, 3, |_, _| 120.0);
        assert_eq!(
            intersect_triangles(&a, &above, 1.0, 0.001).unwrap(),
            SurfaceIntersection::default()
        );
    }

    #[test]
    fn a_coincident_patch_is_reported_by_its_edge_and_area() {
        // A is flat at 100. B is the same up to x = 60, then climbs 10 %:
        // they coincide over 60 x 100 m and do not cross.
        let a = grid(0.0, 0.0, 100.0, 100.0, 4, 4, |_, _| 100.0);
        let b = grid(0.0, 0.0, 100.0, 100.0, 10, 10, |x, _| {
            100.0 + 0.1 * (x - 60.0).max(0.0)
        });
        let r = intersect_triangles(&a, &b, 1.0, 0.001).unwrap();
        assert!(
            near(r.coincident_area, 6000.0, 1e-3),
            "{}",
            r.coincident_area
        );
        assert_eq!(r.crossings().count(), 0, "{r:?}");
        let edges: Vec<&SurfaceCrossing> = r.strings.iter().filter(|s| s.coincident).collect();
        assert_eq!(edges.len(), 1, "{r:?}");
        assert!(edges[0].closed);
        assert!(
            near(edges[0].length(), 320.0, 1e-6),
            "{}",
            edges[0].length()
        );
        assert!(edges[0].points.iter().all(|p| near(p.z, 100.0, 1e-9)));
    }
}
