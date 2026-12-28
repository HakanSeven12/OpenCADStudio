//! A cloud measured against faces. Every cloud is made up, with offsets that
//! are known, near zero and at large coordinates.

use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};

use ocs_cloud_align::compare::{compare, CompareOptions, Compared, NormalOptions, Way, Why};
use ocs_cloud_align::faces::Faces;
use ocs_cloud_align::math::Vec3;
use ocs_cloud_align::watch::Watch;

const PLACES: [Vec3; 2] = [Vec3 { x: 0.0, y: 0.0, z: 0.0 }, Vec3 { x: 500_000.0, y: 6_900_000.0, z: 40.0 }];

/// What rounding may do at large coordinates, in metres.
const TINY: f64 = 1e-6;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

/// Numbers that look like noise and are the same every time.
struct Noise(u64);

impl Noise {
    /// From -0.5 to 0.5.
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as f64 / (1u64 << 31) as f64 - 0.5
    }

    /// About normally distributed, with this standard deviation.
    fn normal(&mut self, sigma: f64) -> f64 {
        (0..12).map(|_| self.next()).sum::<f64>() * sigma
    }
}

/// A surface over a square of `size`, a triangle pair every metre, without
/// those `hole` takes.
fn surface(at: Vec3, size: i32, z: impl Fn(f64, f64) -> f64, hole: impl Fn(i32, i32) -> bool) -> Vec<[Vec3; 3]> {
    let p = |i: i32, j: i32| at + v(f64::from(i), f64::from(j), z(f64::from(i), f64::from(j)));
    let mut out = Vec::new();
    for i in 0..size {
        for j in 0..size {
            if !hole(i, j) {
                out.push([p(i, j), p(i + 1, j), p(i + 1, j + 1)]);
                // the other way round: a surface looks up all the same
                out.push([p(i, j), p(i, j + 1), p(i + 1, j + 1)]);
            }
        }
    }
    out
}

fn no_hole(_: i32, _: i32) -> bool {
    false
}

/// A body from `low` to `high`, its faces looking out.
fn body(at: Vec3, low: Vec3, high: Vec3) -> Vec<[Vec3; 3]> {
    let corner = |k: usize| {
        at + v(if k & 1 == 0 { low.x } else { high.x }, if k & 2 == 0 { low.y } else { high.y }, if k & 4 == 0 { low.z } else { high.z })
    };
    let sides = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    sides.iter().flat_map(|s| [[s[0], s[1], s[2]], [s[0], s[2], s[3]]]).map(|t| t.map(corner)).collect()
}

fn square(most: f64) -> CompareOptions {
    CompareOptions { way: Way::Square, most, facing: None, normals: None }
}

fn normals(spacing: f64, radius: f64) -> NormalOptions {
    NormalOptions { spacing, radius, mean_radius: radius / 2.0, least_places: 10, most_thickness: 0.2, least_breadth: 0.2 }
}

fn along(most: f64, normals: NormalOptions) -> CompareOptions {
    CompareOptions { way: Way::AlongNormal, most, facing: Some(45f64.to_radians()), normals: Some(normals) }
}

fn run(points: &[Vec3], faces: &Faces, options: &CompareOptions, scanner: Option<Vec3>) -> Compared {
    compare(points.len(), |i| Some(points[i]), faces, options, scanner, &Watch::never()).expect("nobody stops it")
}

fn answers(points: &[Vec3], faces: &Faces, options: &CompareOptions, scanner: Option<Vec3>) -> Vec<Result<f64, Why>> {
    run(points, faces, options, scanner).values.into_iter().map(|a| a.get()).collect()
}

fn all_near(found: &[Result<f64, Why>], wanted: f64, slack: f64) {
    assert!(!found.is_empty());
    for (k, a) in found.iter().enumerate() {
        assert!(a.is_ok_and(|a| (a - wanted).abs() <= slack), "point {k}: {a:?}, wanted {wanted}");
    }
}

/// Points on a square patch, `step` apart, clear of the edge of the surface.
fn patch(at: Vec3, from: f64, to: f64, step: f64, z: impl Fn(f64, f64) -> f64) -> Vec<Vec3> {
    let n = ((to - from) / step).round() as usize;
    let place = |k: usize| from + k as f64 * step;
    (0..=n).flat_map(|i| (0..=n).map(move |j| (i, j))).map(|(i, j)| at + v(place(i), place(j), z(place(i), place(j)))).collect()
}

#[test]
fn a_level_plane_gives_the_height_every_way() {
    for at in PLACES {
        let faces = Faces::upward(&surface(at, 10, |_, _| 0.0, no_hole));
        for off in [0.030, -0.045] {
            let points = patch(at, 2.0, 8.0, 0.1, |_, _| off);
            let ways = [square(0.5), CompareOptions { way: Way::Height, ..square(0.5) }, along(0.5, normals(0.04, 0.5))];
            for options in ways {
                all_near(&answers(&points, &faces, &options, None), off, TINY);
            }
        }
    }
}

/// 1:2 and 1:1: a height of 100 mm is 89 and 71 mm square to the batter.
#[test]
fn on_a_batter_the_height_is_more_than_the_distance() {
    for at in PLACES {
        for (slope, wanted) in [(0.5f64, 0.0894427), (1.0, 0.0707107)] {
            let faces = Faces::upward(&surface(at, 10, |x, _| x * slope, no_hole));
            for side in [1.0, -1.0] {
                let points = patch(at, 2.0, 8.0, 0.1, |x, _| x * slope + side * 0.1);
                all_near(&answers(&points, &faces, &CompareOptions { way: Way::Height, ..square(0.5) }, None), side * 0.1, TINY);
                all_near(&answers(&points, &faces, &square(0.5), None), side * wanted, TINY);
                all_near(&answers(&points, &faces, &along(0.5, normals(0.04, 0.5)), None), side * wanted, TINY);
            }
        }
    }
}

/// Along the normals the noise of the scan is averaged; square to the design
/// each point keeps its own.
#[test]
fn a_patch_averages_the_noise() {
    let sigma = 0.005;
    for at in PLACES {
        let faces = Faces::upward(&surface(at, 10, |x, _| x * 0.5, no_hole));
        let mut noise = Noise(7);
        let unit = v(-0.5, 0.0, 1.0) / 1.25f64.sqrt();
        let points: Vec<Vec3> = patch(at, 2.0, 8.0, 0.02, |x, _| x * 0.5).into_iter().map(|p| p + unit * (0.025 + noise.normal(sigma))).collect();
        let spread = |found: &[Result<f64, Why>]| {
            let good: Vec<f64> = found.iter().filter_map(|a| a.ok()).collect();
            assert!(good.len() * 100 > found.len() * 99, "{} of {}", good.len(), found.len());
            let mean = good.iter().sum::<f64>() / good.len() as f64;
            (mean, (good.iter().map(|a| (a - mean).powi(2)).sum::<f64>() / good.len() as f64).sqrt())
        };
        let (mean, own) = spread(&answers(&points, &faces, &square(0.5), None));
        assert!((mean - 0.025).abs() < 0.0002 && (own - sigma).abs() < 0.0003, "{mean} {own}");
        let (mean, averaged) = spread(&answers(&points, &faces, &along(0.5, normals(0.05, 0.4)), None));
        assert!((mean - 0.025).abs() < 0.0002 && averaged < sigma / 10.0, "{mean} {averaged}");
    }
}

/// A wall 200 mm thick, scanned from the front, built 120 mm too far back:
/// the points lie nearer its back face, which they must not be matched with.
#[test]
fn a_wall_scanned_from_one_side_is_matched_with_that_side() {
    for at in PLACES {
        let faces = Faces::new(&body(at, v(0.0, 0.0, 0.0), v(4.0, 0.2, 3.0)));
        let points: Vec<Vec3> = patch(Vec3::ZERO, 0.5, 2.5, 0.05, |_, _| 0.0).into_iter().map(|p| at + v(p.x, 0.12, p.y)).collect();
        // without normals it is the back face, 80 mm away: it looks good and is wrong
        all_near(&answers(&points, &faces, &square(0.5), None), -0.08, TINY);
        let facing = CompareOptions { facing: Some(45f64.to_radians()), normals: Some(normals(0.05, 0.3)), ..square(0.5) };
        let scanner = Some(at + v(2.0, -6.0, 1.6));
        all_near(&answers(&points, &faces, &facing, scanner), -0.12, TINY);
        all_near(&answers(&points, &faces, &along(0.5, normals(0.05, 0.3)), scanner), -0.12, TINY);
        // with the scanner not known front and back cannot be told apart
        all_near(&answers(&points, &faces, &facing, None), -0.08, TINY);
        // and seen from behind it is the back face
        all_near(&answers(&points, &faces, &facing, Some(at + v(2.0, 6.0, 1.6))), -0.08, TINY);
    }
}

#[test]
fn the_underside_of_a_slab_is_matched_with_the_underside() {
    for at in PLACES {
        let faces = Faces::new(&body(at, v(0.0, 0.0, 3.0), v(6.0, 6.0, 3.15)));
        // the underside hangs 100 mm too high, nearer the top face
        let points = patch(at, 1.0, 5.0, 0.05, |_, _| 3.1);
        let facing = CompareOptions { facing: Some(45f64.to_radians()), normals: Some(normals(0.05, 0.3)), ..square(0.5) };
        all_near(&answers(&points, &faces, &square(0.5), None), -0.05, TINY);
        all_near(&answers(&points, &faces, &facing, Some(at + v(3.0, 3.0, 1.6))), -0.10, TINY);
        // from above it is the top
        all_near(&answers(&points, &faces, &facing, Some(at + v(3.0, 3.0, 5.0))), -0.05, TINY);
    }
}

/// Outside a corner the nearest place is the edge itself.
#[test]
fn at_a_kerb_corner_the_distance_is_to_the_edge() {
    for at in PLACES {
        // a kerb 150 mm high with a face nearly upright
        let z = |x: f64| if x <= 5.0 { 0.0 } else { 0.15 };
        let mut faces = Vec::new();
        for (a, b) in [(0.0, 5.0), (5.0, 5.001), (5.001, 10.0)] {
            let p = |x: f64, y: f64| at + v(x, y, z(x));
            faces.push([p(a, 0.0), p(b, 0.0), p(b, 10.0)]);
            faces.push([p(a, 0.0), p(b, 10.0), p(a, 10.0)]);
        }
        let faces = Faces::upward(&faces);
        let of = |x: f64, z: f64| answers(&[at + v(x, 5.0, z)], &faces, &square(0.5), None)[0].expect("measured");
        // up and back from the top edge, 30 and 40 mm: 50 mm to the edge
        assert!((of(5.001 - 0.03, 0.15 + 0.04) - 0.05).abs() < TINY);
        // in front of the face, nearer to it than to the channel
        assert!((of(5.0 - 0.02, 0.10) - 0.0206662).abs() < 1e-5, "{}", of(5.0 - 0.02, 0.10));
        // inside the kerb, behind the face
        assert!(of(5.001 + 0.01, 0.10) < -0.009);
        // over the top of it
        assert!((of(5.5, 0.17) - 0.02).abs() < TINY);
    }
}

/// Under a ridge and over a valley the nearest place is on one of the sides,
/// over a ridge and under a valley it is the line itself. The side is right
/// in all of them.
#[test]
fn the_side_is_right_at_a_breakline() {
    for at in PLACES {
        for (fold, sharp) in [(-1.0, 1.0), (1.0, -1.0)] {
            let faces = Faces::upward(&surface(at, 10, |x, _| (x - 5.0).abs() * fold, no_hole));
            let of = |z: f64| answers(&[at + v(5.0, 4.3, z)], &faces, &square(0.5), None)[0].expect("measured");
            assert!((of(sharp * 0.1) - sharp * 0.1).abs() < TINY, "{}", of(sharp * 0.1));
            assert!((of(-sharp * 0.1) + sharp * 0.0707107).abs() < TINY, "{}", of(-sharp * 0.1));
        }
    }
}

/// Aside of a sharp ridge or valley, and of a peak or a pit, one of the faces
/// that meet there has the point on its other side. All of them together, by
/// their angles, tell the side.
#[test]
fn the_side_is_right_where_one_face_would_tell_it_wrongly() {
    let normal = |t: &[Vec3; 3]| (t[1] - t[0]).cross(t[2] - t[0]);
    let up = |n: Vec3| if n.z < 0.0 { -n } else { n };
    for at in PLACES {
        // up: a ridge and a peak, seen from above; down: a valley and a pit,
        // seen from below
        for sign in [1.0, -1.0] {
            let ridge = surface(at, 10, |x, _| -(x - 5.0).abs() * 10.0 * sign, no_hole);
            // a peak 1 m high on a base 0.2 m wide, its west side cut into slivers
            let peak = at + v(0.0, 0.0, sign);
            let base = |x: f64, y: f64| at + v(x, y, 0.0);
            let mut round: Vec<Vec3> = vec![base(-0.1, -0.1), base(0.1, -0.1), base(0.1, 0.1)];
            round.extend((0..=20).map(|k| base(-0.1, 0.1 - 0.01 * f64::from(k))));
            let cone: Vec<[Vec3; 3]> = (0..round.len() - 1).map(|k| [peak, round[k], round[k + 1]]).collect();
            for (triangles, from, aside) in [(&ridge, at + v(5.0, 4.3, 0.0), v(0.05, 0.0, 0.02)), (&cone, peak, v(0.05, 0.0, 0.02))] {
                let point = from + v(aside.x, aside.y, aside.z * sign);
                let meet = triangles.iter().filter(|t| t.iter().any(|c| (*c - from).norm() < 1.0));
                let sides: Vec<bool> = meet.map(|t| (point - from).dot(up(normal(t))) * sign > 0.0).collect();
                assert!(sides.iter().any(|s| *s) && sides.iter().any(|s| !*s), "single faces do not agree");
                // it is in front, however the triangles run
                let turned: Vec<[Vec3; 3]> = triangles.iter().map(|t| [t[0], t[2], t[1]]).collect();
                for triangles in [triangles, &turned] {
                    let found = answers(&[point], &Faces::upward(triangles), &square(0.5), None)[0].expect("measured");
                    assert!((found - sign * aside.norm()).abs() < TINY, "{sign} {found}");
                }
            }
        }
    }
}

/// On a batter the rim is not where the plan says: what counts is the place
/// that is nearest. On the rim and square over it a point is measured, just
/// past it it is outside, also at the rim of a hole.
#[test]
fn just_past_the_rim_is_outside_and_on_it_is_not() {
    for at in PLACES {
        let faces = Faces::upward(&surface(at, 10, |x, _| x * 0.5, |i, j| (4..6).contains(&i) && (4..6).contains(&j)));
        let on = |x: f64| at + v(x, 5.0, x * 0.5);
        let out = v(-0.5, 0.0, 1.0) / 1.25f64.sqrt();
        let along = v(1.0, 0.0, 0.5) / 1.25f64.sqrt();
        // the outer rim at x 0, and the west rim of the hole at x 4
        for (rim, past) in [(0.0, -1.0), (4.0, 1.0)] {
            for lift in [0.0, 0.05, -0.05] {
                let point = |beyond: f64| on(rim) + along * (past * beyond) + out * lift;
                let found = answers(&[point(0.0), point(-0.001), point(0.001), point(0.00001)], &faces, &square(0.5), None);
                assert!((found[0].expect("on the rim") - lift).abs() < TINY && (found[1].expect("inside") - lift).abs() < TINY, "{found:?}");
                assert_eq!(found[2..], [Err(Why::Outside); 2], "{rim} {lift}");
            }
            // above the batter in plan, and yet its nearest place is the rim
            if rim == 0.0 {
                assert_eq!(answers(&[on(-0.05) - out * 0.5], &faces, &square(1.0), None)[0], Err(Why::Outside));
            }
            // straight up or down the plan counts
            let height = CompareOptions { way: Way::Height, ..square(0.5) };
            let up = |x: f64| on(x) + v(0.0, 0.0, 0.02);
            let found = answers(&[up(rim), up(rim + past * 0.001)], &faces, &height, None);
            assert!((found[0].expect("on the rim") - 0.02).abs() < TINY);
            assert_eq!(found[1], Err(Why::Outside));
        }
    }
}

#[test]
fn what_is_too_far_or_beside_the_surface_says_so() {
    for at in PLACES {
        let faces = Faces::upward(&surface(at, 10, |_, _| 0.0, |i, j| (4..6).contains(&i) && (4..6).contains(&j)));
        let points = [
            at + v(2.0, 2.0, 0.3),
            // a tree
            at + v(2.0, 2.0, 4.0),
            // over the hole, near its edge and in its middle
            at + v(4.1, 5.0, 0.01),
            at + v(5.0, 5.0, 0.01),
            // past the outer edge, near it and far from it
            at + v(-0.05, 5.0, 0.0),
            at + v(-50.0, 5.0, 0.0),
            // square over the edge itself
            at + v(0.0, 5.0, 0.02),
            v(f64::NAN, 0.0, 0.0),
        ];
        let wanted = [Ok(0.3), Err(Why::Far), Err(Why::Outside), Err(Why::Outside), Err(Why::Outside), Err(Why::Outside), Ok(0.02), Err(Why::NotShown)];
        for way in [Way::Square, Way::Height] {
            let found = answers(&points, &faces, &CompareOptions { way, ..square(0.5) }, None);
            for (k, (f, w)) in found.iter().zip(wanted).enumerate() {
                match (f, w) {
                    (Ok(f), Ok(w)) => assert!((f - w).abs() < TINY, "{way:?} {k}: {f}"),
                    _ => assert_eq!(*f, w, "{way:?} {k}"),
                }
            }
        }
    }
}

/// An edge, a line of points and a few lost ones have no good normal. They
/// are left out, each with its reason.
#[test]
fn points_without_a_good_normal_are_named() {
    let faces = Faces::upward(&surface(Vec3::ZERO, 10, |_, _| 0.0, no_hole));
    let mut noise = Noise(3);
    let flat = patch(Vec3::ZERO, 1.0, 3.0, 0.05, |_, _| 0.01);
    let plant: Vec<Vec3> = (0..3000).map(|_| v(6.0 + noise.next(), 6.0 + noise.next(), 0.5 + noise.next())).collect();
    let line: Vec<Vec3> = (0..800).map(|k| v(1.0 + f64::from(k) * 0.01, 9.0, 0.01)).collect();
    let lost = vec![v(9.0, 1.0, 0.01), v(9.0, 1.1, 0.01)];
    let points: Vec<Vec3> = [&flat[..], &plant, &line, &lost].concat();
    let found = answers(&points, &faces, &along(5.0, normals(0.05, 0.4)), None);
    let (flat, rest) = found.split_at(flat.len());
    all_near(flat, 0.01, TINY);
    let (plant, rest) = rest.split_at(plant.len());
    let share = plant.iter().filter(|a| matches!(a, Err(Why::NotFlat | Why::TooFew))).count() as f64 / plant.len() as f64;
    assert!(share > 0.95, "{share}");
    let (line, lost) = rest.split_at(line.len());
    assert!(line[50..750].iter().all(|a| *a == Err(Why::OnALine)));
    assert!(lost.iter().all(|a| *a == Err(Why::TooFew)));
}

/// A face that looks another way is not measured to, and counted.
#[test]
fn a_face_that_looks_away_is_not_used() {
    let faces = Faces::upward(&surface(Vec3::ZERO, 10, |_, _| 0.0, no_hole));
    // an upright board standing on the surface
    let points: Vec<Vec3> = patch(Vec3::ZERO, 2.0, 4.0, 0.05, |_, _| 0.0).into_iter().map(|p| v(p.x, 5.0, p.y - 1.8)).collect();
    let options = CompareOptions { facing: Some(45f64.to_radians()), normals: Some(normals(0.05, 0.3)), ..square(5.0) };
    assert!(answers(&points, &faces, &options, None).iter().all(|a| *a == Err(Why::LooksAway)));
}

#[test]
fn the_normals_look_towards_the_scanner() {
    let faces = Faces::upward(&surface(Vec3::ZERO, 10, |_, _| 0.0, no_hole));
    let points = patch(PLACES[1], 0.0, 2.0, 0.05, |x, _| x);
    let of = |scanner| {
        let places = run(&points, &faces, &along(1.0, normals(0.05, 0.3)), scanner).places.expect("normals");
        places.normal(points[800]).expect("a normal").normal
    };
    let up = v(-1.0, 0.0, 1.0) / 2f64.sqrt();
    let near = |a: Vec3, b: Vec3| (a - b).norm() < 1e-6;
    assert!(near(of(Some(PLACES[1] + v(-5.0, 1.0, 3.0))), up));
    assert!(near(of(Some(PLACES[1] + v(5.0, 1.0, -3.0))), -up));
    assert!(near(of(None), up));
}

/// Three corners on one line between two triangles are no hole.
#[test]
fn a_triangle_without_width_is_no_gap() {
    let (a, b, c, m) = (v(0.0, 0.0, 0.0), v(10.0, 0.0, 0.0), v(5.0, 5.0, -5.0), v(5.0, 0.0, 0.0));
    let d = v(5.0, -5.0, -5.0);
    let faces = Faces::upward(&[[a, b, c], [a, m, b], [a, d, m], [m, d, b]]);
    let found = answers(&[v(3.0, 0.0, 0.1), v(7.0, 0.0, 0.1)], &faces, &square(0.5), None);
    all_near(&found, 0.1, TINY);
}

#[test]
fn a_stopped_run_gives_nothing() {
    let faces = Faces::upward(&surface(Vec3::ZERO, 10, |_, _| 0.0, no_hole));
    let points = patch(Vec3::ZERO, 2.0, 8.0, 0.1, |_, _| 0.0);
    let (stop, done) = (AtomicBool::new(true), AtomicU16::new(0));
    for options in [square(0.5), along(0.5, normals(0.04, 0.5))] {
        assert!(compare(points.len(), |i| Some(points[i]), &faces, &options, None, &Watch::new(&stop, &done)).is_none());
    }
    // stopped on the way
    stop.store(false, Ordering::Relaxed);
    let point = |i: usize| {
        if i == points.len() / 2 {
            stop.store(true, Ordering::Relaxed);
        }
        Some(points[i])
    };
    assert!(compare(points.len(), point, &faces, &along(0.5, normals(0.04, 0.5)), None, &Watch::new(&stop, &done)).is_none());
}

#[test]
fn nothing_to_measure_with_or_against_is_no_crash() {
    let none = Faces::upward(&[]);
    let points = [v(1.0, 2.0, 3.0)];
    for options in [square(1.0), CompareOptions { way: Way::Height, ..square(1.0) }] {
        assert_eq!(answers(&points, &none, &options, None), [Err(Why::Outside)]);
    }
    let faces = Faces::upward(&surface(Vec3::ZERO, 2, |_, _| 0.0, no_hole));
    for options in [square(1.0), along(1.0, normals(0.04, 0.5))] {
        assert!(answers(&[], &faces, &options, None).is_empty());
    }
}

/// The nearest place against the simple way of looking at every face.
#[test]
fn the_search_finds_what_a_look_at_every_face_finds() {
    let mut noise = Noise(11);
    let mut hills = [[0.0; 13]; 13];
    hills.iter_mut().flatten().for_each(|h| *h = noise.next() * 2.0);
    let triangles = surface(PLACES[1], 12, |x, y| hills[x as usize][y as usize], |i, j| (i * 7 + j * 5) % 11 == 0);
    let all = Faces::upward(&triangles);
    let each: Vec<Faces> = triangles.iter().map(|t| Faces::upward(&[*t])).collect();
    for _ in 0..500 {
        let p = PLACES[1] + v(noise.next() * 14.0 + 6.0, noise.next() * 14.0 + 6.0, noise.next() * 4.0);
        let one = each.iter().filter_map(|f| f.nearest(p, f64::INFINITY, None)).map(|a| a.distance).fold(f64::INFINITY, f64::min);
        let found = all.nearest(p, f64::INFINITY, None).expect("a place").distance;
        assert!((one - found).abs() < TINY, "{one} {found}");
        let direction = v(noise.next(), noise.next(), noise.next() + 1.0).normalize();
        let one = each.iter().filter_map(|f| f.along(p, direction, None)).map(|a| a.distance).fold(f64::INFINITY, f64::min);
        let found = all.along(p, direction, None).map_or(f64::INFINITY, |a| a.distance);
        assert!(one == found || (one - found).abs() < TINY, "{one} {found}");
    }
}

/// How long it takes and what it needs: `cargo test --release -p
/// ocs_cloud_align --test compare -- --ignored --nocapture`.
#[test]
#[ignore = "takes long: only for measuring"]
fn timing() {
    let millions: usize = std::env::var("MILLIONS").ok().and_then(|n| n.parse().ok()).unwrap_or(20);
    // 100 m by 100 m of hilly ground, 80,000 triangles
    let z = |x: f64, y: f64| (x * 0.13).sin() * 2.0 + (y * 0.11).cos() * 2.0;
    let mut triangles = Vec::new();
    for i in 0..200 {
        for j in 0..200 {
            let p = |i: i32, j: i32| PLACES[1] + v(f64::from(i) * 0.5, f64::from(j) * 0.5, z(f64::from(i) * 0.5, f64::from(j) * 0.5));
            triangles.push([p(i, j), p(i + 1, j), p(i + 1, j + 1)]);
            triangles.push([p(i, j), p(i + 1, j + 1), p(i, j + 1)]);
        }
    }
    let started = std::time::Instant::now();
    let faces = Faces::upward(&triangles);
    println!("{} faces ready in {:.2} s", faces.len(), started.elapsed().as_secs_f64());
    let side = ((millions * 1_000_000) as f64).sqrt() as usize;
    let step = 100.0 / side as f64;
    let mut noise = Noise(5);
    let points: Vec<Vec3> = (0..side * side)
        .map(|k| {
            // row after row of small tiles, as points of a file lie together
            let (x, y) = ((k / side) as f64 * step, (k % side) as f64 * step);
            PLACES[1] + v(x, y, z(x, y) + 0.02 + noise.next() * 0.01)
        })
        .collect();
    for (name, options) in [
        ("square", square(0.5)),
        ("height", CompareOptions { way: Way::Height, ..square(0.5) }),
        ("along, 0.05 m places, 0.5 m patch", along(0.5, normals(0.05, 0.5))),
        ("along, 0.02 m places, 0.2 m patch", along(0.5, normals(0.02, 0.2))),
    ] {
        let started = std::time::Instant::now();
        let found = run(&points, &faces, &options, None);
        let good = found.values.iter().filter(|a| a.get().is_ok()).count();
        println!("{} points, {name}: {:.1} s, {good} measured, {} places", points.len(), started.elapsed().as_secs_f64(), found.places.map_or(0, |p| p.len()));
    }
}

#[test]
fn normals_alone_say_how_flat_each_place_is() {
    let at = PLACES[1];
    let mut noise = Noise(5);
    let flat: Vec<Vec3> = patch(at, 0.0, 4.0, 0.05, |x, _| x * 0.5);
    let rough: Vec<Vec3> = flat.iter().map(|p| *p + v(0.0, 0.0, noise.normal(0.01))).collect();
    let options = normals(0.05, 0.4);
    let of = |points: &[Vec3]| {
        let places = ocs_cloud_align::compare::normals(points.len(), |i| Some(points[i]), &options, Some(at + v(0.0, 0.0, 9.0)), &Watch::never()).expect("nobody stops it");
        places.normal(points[points.len() / 2]).expect("a normal")
    };
    let slope = v(-0.5, 0.0, 1.0) / 1.25f64.sqrt();
    assert!((of(&flat).normal - slope).norm() < 1e-6 && of(&flat).thickness < 1e-4);
    let rough = of(&rough);
    assert!(rough.normal.dot(slope) > 0.999 && (0.01..0.1).contains(&rough.thickness), "{rough:?}");
    let none = ocs_cloud_align::compare::normals(3, |_| None, &options, None, &Watch::never()).expect("nobody stops it");
    assert!(none.is_empty());
}
