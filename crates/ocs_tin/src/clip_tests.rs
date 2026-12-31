//! `clip_surface` at survey coordinates (E 500,000 / N 6,900,000).

use crate::{clip_surface, Clip, Vector3};

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

fn at(x: f64, y: f64, z: f64) -> Vector3 {
    Vector3::new(E + x, N + y, z)
}

fn height(x: f64, y: f64) -> f64 {
    10.0 + (x * 0.7).sin() + (y * 0.4).cos()
}

/// A 40 m square of 1 m cells, each two triangles, with a surface that
/// bends at every edge.
fn ground() -> Vec<[Vector3; 3]> {
    let p = |x: usize, y: usize| at(x as f64, y as f64, height(x as f64, y as f64));
    (0..40)
        .flat_map(|y| (0..40).map(move |x| (x, y)))
        .flat_map(|(x, y)| [[p(x, y), p(x + 1, y), p(x + 1, y + 1)], [p(x, y), p(x + 1, y + 1), p(x, y + 1)]])
        .collect()
}

fn ring(points: &[(f64, f64)]) -> Vec<Vector3> {
    points.iter().map(|(x, y)| at(*x, *y, 0.0)).collect()
}

/// The elevation of the triangles `t` at a local point.
fn on(t: &[[Vector3; 3]], x: f64, y: f64) -> Option<f64> {
    let (x, y) = (E + x, N + y);
    t.iter().find_map(|[a, b, c]| {
        let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
        let u = ((b.y - c.y) * (x - c.x) + (c.x - b.x) * (y - c.y)) / d;
        let v = ((c.y - a.y) * (x - c.x) + (a.x - c.x) * (y - c.y)) / d;
        (u >= 0.0 && v >= 0.0 && u + v <= 1.0).then_some(u * a.z + v * b.z + (1.0 - u - v) * c.z)
    })
}

/// Every drawn point of the part is on the surface, and every sample point
/// is covered exactly when `inside` says so.
fn check(clip: &Clip, surface: &[[Vector3; 3]], inside: impl Fn(f64, f64) -> bool) {
    let part = clip.tin.drawn_triangles();
    for (i, j) in (0..57).flat_map(|i| (0..57).map(move |j| (i, j))) {
        let (x, y) = (i as f64 * 0.7 + 0.013, j as f64 * 0.7 + 0.021);
        match on(&part, x, y) {
            Some(z) => assert!(inside(x, y) && (z - on(surface, x, y).unwrap()).abs() < 1e-5, "{x} {y} {z}"),
            None => assert!(!inside(x, y), "{x} {y} is missing"),
        }
    }
}

#[test]
fn a_concave_outline_keeps_the_surface_as_it_is_inside() {
    let surface = ground();
    // An L: its corners inside triangles, its inner corner too.
    let l = ring(&[(5.3, 5.2), (30.4, 5.2), (30.4, 12.7), (12.6, 12.7), (12.6, 33.1), (5.3, 33.1)]);
    let clip = clip_surface(&surface, 1.0, &[l], &[]).unwrap();
    let area = 25.1 * 7.5 + 7.3 * 20.4;
    assert!((clip.area - area).abs() < 1e-3 && (clip.wanted - clip.area).abs() < 1e-9, "{} {area}", clip.area);
    check(&clip, &surface, |x, y| x > 5.3 && y > 5.2 && ((x < 30.4 && y < 12.7) || (x < 12.6 && y < 33.1)));
}

#[test]
fn an_area_left_out_is_a_hole_and_clockwise_outlines_are_taken() {
    let surface = ground();
    let outer = ring(&[(2.0, 2.0), (2.0, 22.0), (22.0, 22.0), (22.0, 2.0)]);
    // One inside, one across the edge, one sharing a corner of the outline.
    let holes = [ring(&[(8.0, 8.0), (12.5, 8.0), (12.5, 11.0), (8.0, 11.0)]), ring(&[(20.0, 10.0), (26.0, 10.0), (26.0, 14.0), (20.0, 14.0)]), ring(&[(2.0, 2.0), (4.0, 2.0), (4.0, 4.0), (2.0, 4.0)])];
    let clip = clip_surface(&surface, 1.0, &[outer], &holes).unwrap();
    assert!((clip.area - (400.0 - 13.5 - 8.0 - 4.0)).abs() < 1e-3, "{}", clip.area);
    check(&clip, &surface, |x, y| {
        let within = |x0: f64, y0: f64, x1: f64, y1: f64| x > x0 && x < x1 && y > y0 && y < y1;
        within(2.0, 2.0, 22.0, 22.0) && !within(8.0, 8.0, 12.5, 11.0) && !within(20.0, 10.0, 26.0, 14.0) && !within(2.0, 2.0, 4.0, 4.0)
    });
}

#[test]
fn an_outline_past_the_surface_says_what_is_missing() {
    let clip = clip_surface(&ground(), 1.0, &[ring(&[(30.0, 10.0), (50.0, 10.0), (50.0, 20.0), (30.0, 20.0)])], &[]).unwrap();
    assert!((clip.area - 100.0).abs() < 1e-3 && (clip.wanted - 200.0).abs() < 1e-3, "{} {}", clip.area, clip.wanted);
}

#[test]
fn an_outline_inside_one_triangle_is_cut_out_of_it() {
    let surface = [[at(0.0, 0.0, 0.0), at(90.0, 0.0, 9.0), at(0.0, 90.0, 0.0)]];
    let clip = clip_surface(&surface, 1.0, &[ring(&[(10.0, 10.0), (20.0, 10.0), (20.0, 20.0)])], &[]).unwrap();
    assert!((clip.area - 50.0).abs() < 1e-4);
    assert!((on(&clip.tin.drawn_triangles(), 18.0, 12.0).unwrap() - 1.8).abs() < 1e-6);
}

#[test]
fn nothing_inside_and_bad_outlines_are_refused() {
    let surface = ground();
    let far = ring(&[(100.0, 0.0), (110.0, 0.0), (110.0, 10.0)]);
    assert!(clip_surface(&surface, 1.0, &[far], &[]).unwrap_err().0.contains("no triangles inside"));
    let all = ring(&[(5.0, 5.0), (9.0, 5.0), (9.0, 9.0), (5.0, 9.0)]);
    assert!(clip_surface(&surface, 1.0, std::slice::from_ref(&all), std::slice::from_ref(&all)).is_err());
    let bow = ring(&[(5.0, 5.0), (9.0, 9.0), (9.0, 5.0), (5.0, 9.0)]);
    assert!(clip_surface(&surface, 1.0, &[bow], &[]).is_err());
    let flat = ring(&[(5.0, 5.0), (9.0, 5.0), (7.0, 5.0)]);
    assert!(clip_surface(&surface, 1.0, &[flat], &[]).is_err());
}
