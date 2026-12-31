//! Lowest and highest of several surfaces, at survey coordinates
//! (E 500 000 / N 6 000 000), checked against a point-by-point lookup in
//! the sources themselves.

use super::*;
use crate::intersect_triangles;

const E: f64 = 500_000.0;
const N: f64 = 6_000_000.0;

type Tris = Vec<[Vector3; 3]>;

/// A surface over the rectangle `(x0, y0)`-`(x1, y1)` (metres from E, N):
/// a grid of about `step` with its inner nodes shifted a little (so no two
/// surfaces share their grid lines), each cell split in two, at `z(x, y)`
/// (x, y from E, N).
fn surface(
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    step: f64,
    seed: u64,
    z: impl Fn(f64, f64) -> f64,
) -> Tris {
    let (nx, ny) = (
        ((x1 - x0) / step).ceil() as usize,
        ((y1 - y0) / step).ceil() as usize,
    );
    let (dx, dy) = ((x1 - x0) / nx as f64, (y1 - y0) / ny as f64);
    let shift = |i: usize, j: usize, k: u64| {
        let h = (i as u64 * 73_856_093) ^ (j as u64 * 19_349_663) ^ (seed * 83_492_791) ^ k;
        let h = h.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        ((h >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 0.4
    };
    let node = |i: usize, j: usize| {
        let inner = i > 0 && j > 0 && i < nx && j < ny;
        let (sx, sy) = if inner {
            (shift(i, j, 1) * dx, shift(i, j, 2) * dy)
        } else {
            (0.0, 0.0)
        };
        let (x, y) = (x0 + i as f64 * dx + sx, y0 + j as f64 * dy + sy);
        Vector3::new(E + x, N + y, z(x, y))
    };
    let mut tris = Vec::new();
    for i in 0..nx {
        for j in 0..ny {
            let (a, b, c, d) = (
                node(i, j),
                node(i + 1, j),
                node(i + 1, j + 1),
                node(i, j + 1),
            );
            tris.push([a, b, c]);
            tris.push([a, c, d]);
        }
    }
    tris
}

/// An earthworks job: existing ground, the design subgrade, and two
/// excavation surveys of the dig, each the deepest in a different place.
/// The ground dips below the design in one corner.
fn earthworks() -> Vec<Tris> {
    let ground = surface(0.0, 0.0, 60.0, 40.0, 4.0, 1, |x, y| {
        12.0 + 0.02 * x + 0.3 * (x / 7.0).sin() * (y / 5.0).cos()
            - 1.5 * (-((x - 50.0).powi(2) + (y - 8.0).powi(2)) / 40.0).exp()
    });
    let design = surface(5.0, 5.0, 55.0, 35.0, 5.0, 2, |x, _| 11.2 + 0.015 * x);
    let older = surface(10.0, 8.0, 35.0, 30.0, 3.0, 3, |x, y| {
        10.9 + 0.006 * ((x - 22.0).powi(2) + (y - 18.0).powi(2))
    });
    let newer = surface(28.0, 12.0, 52.0, 34.0, 2.5, 4, |x, y| {
        10.8 + 0.005 * ((x - 42.0).powi(2) + (y - 24.0).powi(2))
    });
    vec![ground, design, older, newer]
}

/// Barycentric coordinates of plan point `(x, y)` in triangle `t`.
fn barycentric([a, b, c]: &[Vector3; 3], x: f64, y: f64) -> [f64; 3] {
    let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
    let l1 = ((b.y - c.y) * (x - c.x) + (c.x - b.x) * (y - c.y)) / d;
    let l2 = ((c.y - a.y) * (x - c.x) + (a.x - c.x) * (y - c.y)) / d;
    [l1, l2, 1.0 - l1 - l2]
}

/// The elevation of the drawn triangles at a plan point (on an edge
/// counts); `None` off them.
fn elevation(tris: &[[Vector3; 3]], x: f64, y: f64) -> Option<f64> {
    tris.iter().find_map(|t| {
        let l = barycentric(t, x, y);
        l.iter()
            .all(|l| *l >= -1e-9)
            .then(|| l[0] * t[0].z + l[1] * t[1].z + l[2] * t[2].z)
    })
}

fn drawn(tin: &Tin) -> Tris {
    tin.drawn_triangles()
}

/// The lowest (highest) of the sources covering a point, by lookup.
fn lookup(sources: &[Tris], which: Extreme, x: f64, y: f64) -> Option<f64> {
    let found = sources.iter().filter_map(|s| elevation(s, x, y));
    match which {
        Extreme::Lowest => found.reduce(f64::min),
        Extreme::Highest => found.reduce(f64::max),
    }
}

/// Plan points over the job, 0.5 m apart, edges included.
fn samples() -> impl Iterator<Item = (f64, f64)> {
    (0..=120).flat_map(|i| (0..=80).map(move |j| (E + i as f64 * 0.5, N + j as f64 * 0.5)))
}

/// Whether a plan point is within the 1 mm wall outside a source's edge,
/// where the result climbs from a lower source to a higher one (round a
/// corner too).
fn in_a_wall(sources: &[Tris], x: f64, y: f64) -> bool {
    let near = |s: &Tris| {
        elevation(s, x, y).is_none()
            && (0..8).any(|k| {
                let a = k as f64 * std::f64::consts::FRAC_PI_4;
                elevation(s, x + 0.002 * a.cos(), y + 0.002 * a.sin()).is_some()
            })
    };
    sources.iter().any(near)
}

/// Where any source is, the lowest (highest) is the lowest (highest) of the
/// sources there; where none is, there is no surface. Each source is the
/// lowest somewhere, so the result is made of all of them.
#[test]
fn the_lowest_and_highest_match_a_point_lookup() {
    let sources = earthworks();
    for which in [Extreme::Lowest, Extreme::Highest] {
        let result = drawn(&extreme_surface(&sources, which, 1.0).unwrap());
        for [a, b, c] in &result {
            assert!(
                (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x) > 0.0,
                "a clockwise or flat triangle"
            );
        }
        let mut winners = [0usize; 4];
        for (x, y) in samples() {
            let got = elevation(&result, x, y);
            let expected = lookup(&sources, which, x, y);
            match (got, expected) {
                (Some(z), Some(e)) => assert!(
                    (z - e).abs() < 1e-6,
                    "{which:?} at ({x}, {y}): {z}, expected {e}"
                ),
                (None, None) => {}
                (got, e) => panic!("{which:?} at ({x}, {y}): {got:?}, expected {e:?}"),
            }
            if let Some(e) = expected {
                if let Some(k) = sources
                    .iter()
                    .position(|s| elevation(s, x, y).is_some_and(|z| (z - e).abs() < 1e-9))
                {
                    winners[k] += 1;
                }
            }
        }
        if which == Extreme::Lowest {
            assert!(
                winners.iter().all(|w| *w > 0),
                "each source is the lowest somewhere: {winners:?}"
            );
        }
    }
}

/// The earthworks rule: no point of any source is below the lowest
/// surface, nor above the highest. Checked at every source vertex, the
/// middle of every source triangle and edge, and just outside every
/// source's edge (where the result steps to another source).
#[test]
fn no_source_point_is_below_the_lowest_or_above_the_highest() {
    let sources = earthworks();
    let lowest = drawn(&extreme_surface(&sources, Extreme::Lowest, 1.0).unwrap());
    let highest = drawn(&extreme_surface(&sources, Extreme::Highest, 1.0).unwrap());
    let mut checked = 0;
    for source in &sources {
        for [a, b, c] in source {
            let mid = |p: Vector3, q: Vector3| (p + q) * 0.5;
            let points = [
                *a,
                *b,
                *c,
                (*a + *b + *c) * (1.0 / 3.0),
                mid(*a, *b),
                mid(*b, *c),
                mid(*c, *a),
            ];
            for p in points {
                let low = elevation(&lowest, p.x, p.y).expect("the lowest covers every source");
                let high = elevation(&highest, p.x, p.y).expect("the highest covers every source");
                assert!(
                    low <= p.z + 1e-6,
                    "a source point at ({}, {}, {}) is below the lowest ({low})",
                    p.x,
                    p.y,
                    p.z
                );
                assert!(
                    high >= p.z - 1e-6,
                    "a source point at ({}, {}, {}) is above the highest ({high})",
                    p.x,
                    p.y,
                    p.z
                );
                checked += 1;
            }
        }
    }
    // Half a millimetre outside the excavation surveys' edges: inside the
    // wall up to the ground, still at or below every source there.
    for source in &sources[2..] {
        for [a, b, _] in source {
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let len = dx.hypot(dy);
            for side in [-1.0, 1.0] {
                let (x, y) = (
                    (a.x + b.x) / 2.0 + side * dy / len * 0.0005,
                    (a.y + b.y) / 2.0 - side * dx / len * 0.0005,
                );
                if let Some(low) = elevation(&lowest, x, y) {
                    for s in &sources {
                        if let Some(z) = elevation(s, x, y) {
                            assert!(
                                low <= z + 1e-6,
                                "the wall at ({x}, {y}) is above a source ({low} > {z})"
                            );
                        }
                    }
                }
            }
        }
    }
    assert!(checked > 3000);
}

/// Each triangle of the lowest lies on one plane of the source that is
/// lowest over all of it: the sources are cut along the lines where they
/// cross, so no triangle bridges a crossing (which would leave a source
/// above it on one side). The walls are the only triangles off a source.
#[test]
fn each_triangle_lies_on_the_lowest_source() {
    let sources = earthworks();
    let lowest = drawn(&extreme_surface(&sources, Extreme::Lowest, 1.0).unwrap());
    for t in &lowest {
        let centre = (t[0] + t[1] + t[2]) * (1.0 / 3.0);
        if in_a_wall(&sources, centre.x, centre.y) {
            continue;
        }
        let low = lookup(&sources, Extreme::Lowest, centre.x, centre.y).unwrap();
        let on = sources.iter().any(|s| {
            s.iter().any(|st| {
                let l = barycentric(st, centre.x, centre.y);
                l.iter().all(|l| *l >= -1e-9)
                    && t.iter().all(|p| {
                        let l = barycentric(st, p.x, p.y);
                        ((l[0] * st[0].z + l[1] * st[1].z + l[2] * st[2].z) - p.z).abs() < 1e-6
                    })
                    && (l[0] * st[0].z + l[1] * st[1].z + l[2] * st[2].z - low).abs() < 1e-6
            })
        });
        assert!(
            on,
            "a triangle around ({}, {}) is not on the lowest source",
            centre.x, centre.y
        );
    }
}

/// Where two sources cross and nothing is lower, the lowest has an edge
/// along the crossing (the seam), at the crossing's elevation.
#[test]
fn the_seams_follow_the_crossing_lines() {
    let sources = earthworks();
    let lowest = drawn(&extreme_surface(&sources, Extreme::Lowest, 1.0).unwrap());
    let edge_distance = |x: f64, y: f64| {
        lowest
            .iter()
            .flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])])
            .map(|(a, b)| {
                let (dx, dy) = (b.x - a.x, b.y - a.y);
                let s = (((x - a.x) * dx + (y - a.y) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                (x - a.x - s * dx).hypot(y - a.y - s * dy)
            })
            .fold(f64::MAX, f64::min)
    };
    let mut seams = 0;
    for i in 0..sources.len() {
        for j in i + 1..sources.len() {
            let crossing = intersect_triangles(&sources[i], &sources[j], 1.0, 0.0).unwrap();
            for p in crossing.crossings().flat_map(|s| s.points.iter()) {
                let low = lookup(&sources, Extreme::Lowest, p.x, p.y).unwrap();
                if (p.z - low).abs() > 1e-6 || in_a_wall(&sources, p.x, p.y) {
                    continue;
                }
                assert!((elevation(&lowest, p.x, p.y).unwrap() - p.z).abs() < 1e-6);
                assert!(
                    edge_distance(p.x, p.y) < 1e-6,
                    "no seam at crossing point ({}, {})",
                    p.x,
                    p.y
                );
                seams += 1;
            }
        }
    }
    assert!(seams > 50, "only {seams} seam points checked");
}

/// A hole in one source: the others carry on in it; where no source is
/// there is no surface.
#[test]
fn the_others_carry_on_in_a_hole() {
    let ground = surface(0.0, 0.0, 20.0, 20.0, 2.0, 5, |_, _| 5.0);
    // A lower surface with a hole in its middle (the triangles around
    // 8..12 left out).
    let low: Tris = surface(4.0, 4.0, 16.0, 16.0, 2.0, 6, |_, _| 4.0)
        .into_iter()
        .filter(|t| {
            let c = (t[0] + t[1] + t[2]) * (1.0 / 3.0);
            !((E + 8.0..E + 12.0).contains(&c.x) && (N + 8.0..N + 12.0).contains(&c.y))
        })
        .collect();
    let sources = vec![ground, low];
    let lowest = drawn(&extreme_surface(&sources, Extreme::Lowest, 1.0).unwrap());
    assert_eq!(elevation(&lowest, E + 6.0, N + 6.0), Some(4.0));
    assert_eq!(
        elevation(&lowest, E + 10.0, N + 10.0),
        Some(5.0),
        "the ground shows in the hole"
    );
    assert_eq!(elevation(&lowest, E + 2.0, N + 2.0), Some(5.0));
    // Two surfaces apart: nothing between them.
    let a = surface(0.0, 0.0, 5.0, 5.0, 5.0, 7, |_, _| 1.0);
    let b = surface(10.0, 0.0, 15.0, 5.0, 5.0, 8, |_, _| 2.0);
    let apart = drawn(&extreme_surface(&[a, b], Extreme::Highest, 1.0).unwrap());
    assert_eq!(elevation(&apart, E + 2.0, N + 2.0), Some(1.0));
    assert_eq!(elevation(&apart, E + 12.0, N + 2.0), Some(2.0));
    assert_eq!(elevation(&apart, E + 7.5, N + 2.0), None);
}

/// One source gives a copy of it; none, or one without triangles, is
/// refused.
#[test]
fn one_source_is_copied_and_none_is_refused() {
    let a = surface(0.0, 0.0, 10.0, 10.0, 2.5, 9, |x, y| {
        3.0 + 0.1 * x - 0.05 * y
    });
    let copy = drawn(&extreme_surface(std::slice::from_ref(&a), Extreme::Lowest, 1.0).unwrap());
    for (x, y) in [(0.0, 0.0), (3.3, 7.1), (10.0, 10.0), (9.9, 0.2)] {
        let (x, y) = (E + x, N + y);
        assert!((elevation(&copy, x, y).unwrap() - elevation(&a, x, y).unwrap()).abs() < 1e-7);
    }
    assert!(extreme_surface(&[], Extreme::Lowest, 1.0).is_err());
    assert!(extreme_surface(&[a, Vec::new()], Extreme::Highest, 1.0).is_err());
}

/// A surface along a straight 100 m string at `angle`: one triangle on its
/// right, a fan to its points on its left, and between them the triangles a
/// triangulation leaves where the points are off the straight line by less
/// than the overlay's grid (0.06 micrometres).
fn along_a_straight_string(angle: f64, level: f64) -> Vec<[Vector3; 3]> {
    let (dy, dx) = angle.sin_cos();
    let at = |s: f64, left: f64, z: f64| {
        Vector3::new(E + s * dx - left * dy, N + s * dy + left * dx, level + z)
    };
    let string = |k: usize| {
        let u = k as f64 / 40.0;
        at(100.0 * u, 1.6e-7 * u * (1.0 - u), 0.0)
    };
    let mut tris = vec![[string(0), at(50.0, -20.0, 1.0), string(40)]];
    tris.extend((1..40).map(|k| [string(0), string(k + 1), string(k)]));
    tris.extend((0..40).map(|k| [string(k), string(k + 1), at(50.0, 20.0, 1.0)]));
    tris
}

/// A surface record takes the triangles: none is thinner than 1e-12 of its
/// length, and no two use one edge in the same direction.
fn assert_storable(tin: &Tin) {
    let mut edges = std::collections::HashSet::new();
    for t in &tin.triangles {
        let [a, b, c] = t.map(|v| tin.vertices[v]);
        let longest = [(a, b), (b, c), (c, a)]
            .iter()
            .map(|(p, q)| (q.x - p.x).powi(2) + (q.y - p.y).powi(2))
            .fold(0.0, f64::max);
        let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        assert!(area > 1e-12 * longest, "{area:e} over {longest}");
        for k in 0..3 {
            assert!(edges.insert((t[k], t[(k + 1) % 3])), "an edge used twice");
        }
    }
}

/// A point a hair inside a 2 km straight edge leaves no triangle a surface
/// record refuses, neither drawn nor in the fill outside the edge.
#[test]
fn points_nearly_in_line_leave_no_thin_triangles() {
    for step in 0..2000 {
        let (dy, dx) = (0.1 + step as f64 * 0.003).sin_cos();
        let at = |s: f64, left: f64, z: f64| {
            Vector3::new(E + s * dx - left * dy, N + s * dy + left * dx, z)
        };
        let pair = |z: f64| -> Tris {
            let [a, b, c] = [0.0, 1000.0, 2000.0].map(|s| at(s, 0.0, z));
            let top = at(900.0, 500.0, z + 2.0);
            vec![[a, b, top], [b, c, top]]
        };
        let tin = extreme_surface(&[pair(20.0), pair(21.0)], Extreme::Lowest, 1.0).unwrap();
        assert_storable(&tin);
    }
}

/// Triangles that rounding to the overlay's grid turns over (the long
/// straight strings of a design leave them) do not read as overlapping.
#[test]
fn triangles_thinner_than_the_grid_make_a_composite() {
    for step in 0..40 {
        let angle = 0.1 + step as f64 * 0.15;
        let (dy, dx) = angle.sin_cos();
        let sources = [
            along_a_straight_string(angle, 20.0),
            along_a_straight_string(angle + 0.01, 20.2),
        ];
        for which in [Extreme::Lowest, Extreme::Highest] {
            let tin = extreme_surface(&sources, which, 1.0).unwrap();
            assert_storable(&tin);
            let result = drawn(&tin);
            for (s, left) in [
                (20.3, 2.0),
                (50.1, -10.0),
                (50.1, 10.0),
                (80.7, -3.0),
                (33.3, 0.01),
            ] {
                let (x, y) = (E + s * dx - left * dy, N + s * dy + left * dx);
                let expected = lookup(&sources, which, x, y).expect("a source is there");
                let e = elevation(&result, x, y).expect("covered");
                assert!(
                    (e - expected).abs() < 1e-6,
                    "{e}, not {expected}, at angle {angle}"
                );
            }
        }
    }
}

/// A finely triangulated surface that is nowhere the lowest leaves no cut
/// lines in the one that is.
#[test]
fn the_losing_surface_does_not_cut_the_winner() {
    let flat = |z: f64, n: usize| {
        let at = |i: usize, j: usize| {
            let step = 100.0 / n as f64;
            Vector3::new(E + i as f64 * step, N + j as f64 * step, z)
        };
        (0..n * n)
            .flat_map(|k| {
                let (i, j) = (k / n, k % n);
                let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                [[a, b, c], [a, c, d]]
            })
            .collect::<Vec<_>>()
    };
    let lowest = extreme_surface(&[flat(50.0, 1), flat(60.0, 40)], Extreme::Lowest, 1.0).unwrap();
    let shown = drawn(&lowest);
    assert!(shown.len() < 20, "{} triangles for a square", shown.len());
    assert!((elevation(&shown, E + 33.0, N + 71.0).unwrap() - 50.0).abs() < 1e-9);
}
