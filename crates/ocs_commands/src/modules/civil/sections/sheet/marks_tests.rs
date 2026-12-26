//! Strings, pipes and outlines in a section, each checked against what a
//! second way gives: the ellipse a cylinder leaves on a plane, worked out
//! from its axes by hand.

use super::marks::*;
use crate::modules::civil::sections::section::{Line, Point, Section};

/// A section square to a road heading east at x = 0: its left end 10 m
/// north, its right end 10 m south (offsets are negative to the left).
fn section() -> Section {
    let ground = Line { name: "Ground".into(), pieces: vec![vec![Point { offset: -10.0, level: 51.0 }, Point { offset: 10.0, level: 51.0 }]] };
    Section { chainage: 0.0, ends: [[0.0, 10.0], [0.0, -10.0]], heading: 0.0, left: 10.0, right: 10.0, lines: vec![ground] }
}

fn pipe(a: [f64; 3], b: [f64; 3], inner: Option<f64>, outer: Option<f64>) -> Pipe {
    Pipe { name: "P1".into(), a, b, inner, outer, said: Said::Invert }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// The span of a ring across and up.
fn spans(ring: &[[f64; 2]]) -> ([f64; 2], [f64; 2]) {
    let (mut x, mut y) = ([f64::INFINITY, f64::NEG_INFINITY], [f64::INFINITY, f64::NEG_INFINITY]);
    for p in ring {
        x = [x[0].min(p[0]), x[1].max(p[0])];
        y = [y[0].min(p[1]), y[1].max(p[1])];
    }
    (x, y)
}

#[test]
fn a_pipe_crossing_square_and_level_is_a_circle_where_it_is() {
    // Running east 3 m north of the road, centre at level 50.
    let cut = pipe_across(&section(), &pipe([-5.0, 3.0, 50.0], [5.0, 3.0, 50.0], Some(0.3), Some(0.4))).unwrap();
    assert!(near(cut.offset, -3.0) && near(cut.level, 50.0), "{cut:?}");
    assert_eq!(cut.rings.len(), 2);
    for (ring, radius) in cut.rings.iter().zip([0.2, 0.15]) {
        for p in ring {
            assert!(near((p[0] + 3.0).hypot(p[1] - 50.0), radius), "{p:?}");
        }
    }
    // Its text gives the invert: the centre less half the inside.
    assert_eq!(cut.said.0, Said::Invert);
    assert!(near(cut.said.1, 49.85));
}

#[test]
fn a_skew_pipe_is_wider_and_a_steep_one_taller() {
    // 30 degrees off square in plan: across, the cut is r / cos 30 each
    // side; up it stays r.
    let a = 30f64.to_radians();
    let d = [a.cos(), a.sin()];
    let cut = pipe_across(&section(), &pipe([-5.0 * d[0], 2.0 - 5.0 * d[1], 50.0], [5.0 * d[0], 2.0 + 5.0 * d[1], 50.0], None, Some(0.6))).unwrap();
    let (x, y) = spans(&cut.rings[0]);
    let half = 0.3 / a.cos();
    assert!((x[1] - x[0] - 2.0 * half).abs() < 1e-3, "{x:?}");
    assert!((y[1] - y[0] - 0.6).abs() < 1e-3, "{y:?}");
    assert!(near(cut.offset, -2.0));
    // Every point on that ellipse: ((x - c) / half)^2 + ((y - 50) / 0.3)^2 = 1.
    for p in &cut.rings[0] {
        assert!((((p[0] + 2.0) / half).powi(2) + ((p[1] - 50.0) / 0.3).powi(2) - 1.0).abs() < 1e-9, "{p:?}");
    }
    // Square in plan but rising at 1 in 2: up, r / cos of the slope.
    let rise = 0.5f64.atan();
    let cut = pipe_across(&section(), &pipe([-4.0, 0.0, 48.0], [4.0, 0.0, 52.0], None, Some(0.6))).unwrap();
    let (x, y) = spans(&cut.rings[0]);
    assert!((x[1] - x[0] - 0.6).abs() < 1e-3 && (y[1] - y[0] - 0.6 / rise.cos()).abs() < 1e-3, "{x:?} {y:?}");
    assert!(near(cut.offset, 0.0) && near(cut.level, 50.0));
}

#[test]
fn a_pipe_of_no_known_size_is_a_point_and_one_outside_or_along_is_none() {
    let cut = pipe_across(&section(), &pipe([-5.0, 1.0, 50.0], [5.0, 1.0, 50.0], None, None)).unwrap();
    assert!(cut.size_unknown() && near(cut.offset, -1.0));
    assert_eq!(cut.said, (Said::Invert, 50.0), "no size: the centre is all that is known");
    // Past the right width (12 m south), short of the section, along it.
    assert!(pipe_across(&section(), &pipe([-5.0, -12.0, 50.0], [5.0, -12.0, 50.0], None, Some(0.3))).is_none());
    assert!(pipe_across(&section(), &pipe([1.0, 3.0, 50.0], [5.0, 3.0, 50.0], None, Some(0.3))).is_none());
    assert!(pipe_across(&section(), &pipe([0.0, 5.0, 50.0], [0.0, -5.0, 50.0], None, Some(0.3))).is_none());
    // A service known by its top: the centre is a radius under it.
    let top = Pipe { said: Said::Top, ..pipe([-5.0, 0.0, 50.0], [5.0, 0.0, 50.0], None, Some(0.1)) };
    assert!(near(pipe_across(&section(), &top).unwrap().said.1, 50.05));
}

#[test]
fn a_string_crosses_at_its_own_level_and_its_distance_from_the_surface_is_given() {
    let kerb = StringLine { surface: "Ground".into(), name: "KERB".into(), description: Some("Kerb line".into()), points: vec![[-10.0, 4.0, 50.0], [10.0, 4.0, 52.0]], flat: false };
    let fence = StringLine { surface: "Ground".into(), name: "FENCE".into(), description: None, points: vec![[-10.0, -6.0, 0.0], [10.0, -6.0, 0.0]], flat: true };
    let found = strings_across(&section(), &[fence, kerb]);
    assert_eq!(found.len(), 2);
    assert_eq!((found[0].name.as_str(), found[1].name.as_str()), ("KERB", "FENCE"), "left to right");
    assert!(near(found[0].offset, -4.0) && near(found[0].level.unwrap(), 51.0));
    assert!(near(found[1].offset, 6.0) && found[1].level.is_none());
    assert!(near(off_surface(&section(), &found[0]).unwrap(), 0.0));
    assert!(off_surface(&section(), &found[1]).is_none());
    // A line with a vertex on the section crosses there once.
    let through = StringLine { surface: "Ground".into(), name: "EDGE".into(), description: None, points: vec![[-10.0, 2.0, 50.0], [0.0, 2.0, 51.0], [10.0, 2.0, 52.0]], flat: false };
    let found = strings_across(&section(), &[through]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(near(found[0].offset, -2.0) && near(found[0].level.unwrap(), 51.0));
}

#[test]
fn outlines_are_kept_to_the_width() {
    // A square from -12 to -8 across: its part from -10 on is kept.
    let square = [[-12.0, 0.0], [-8.0, 0.0], [-8.0, 2.0], [-12.0, 2.0]];
    let kept = clip(&square, true, -10.0, 10.0);
    assert_eq!(kept.len(), 1);
    let (x, y) = spans(&kept[0]);
    assert_eq!((x, y), ([-10.0, -8.0], [0.0, 2.0]));
    assert!(clip(&square, true, 0.0, 10.0).is_empty());
    // A line out and back in is two pieces.
    let open = [[-5.0, 0.0], [15.0, 0.0], [15.0, 1.0], [5.0, 1.0]];
    let pieces = clip(&open, false, -10.0, 10.0);
    assert_eq!(pieces, vec![vec![[-5.0, 0.0], [10.0, 0.0]], vec![[10.0, 1.0], [5.0, 1.0]]]);
}
