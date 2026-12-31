//! Polyline segments moved and resized between neighbours that keep their own lines and circles.

use super::polyline_edit::{move_polyline_segment_parallel, polyline_arc_radius_from_point, polyline_segment_parallel_offset, resize_polyline_arc};
use super::{Polyline, PolylineVertex};
use std::f64::consts::FRAC_PI_8;

fn shape(points: &[([f64; 2], f64)], closed: bool) -> Polyline {
    Polyline { vertices: points.iter().map(|(p, b)| PolylineVertex::curved(*p, *b)).collect(), closed }
}

fn at(shape: &Polyline, index: usize, want: [f64; 2]) {
    let p = shape.vertices[index].position;
    assert!((p[0] - want[0]).hypot(p[1] - want[1]) < 1e-9, "{index}: {p:?}, not {want:?}");
}

fn on_circle(shape: &Polyline, segment: usize, centre: [f64; 2], radius: f64) {
    let arc = shape.segment_arc(segment).unwrap();
    assert!((arc.center[0] - centre[0]).hypot(arc.center[1] - centre[1]) < 1e-9 && (arc.radius - radius).abs() < 1e-9, "{arc:?}");
}

#[test]
fn a_rounded_corner_stays_tangent_to_its_sides() {
    let mut corner = shape(&[([0.0, 0.0], 0.0), ([8.0, 0.0], FRAC_PI_8.tan()), ([10.0, 2.0], 0.0), ([10.0, 10.0], 0.0)], false);
    // Twice as far from the corner as the arc's middle: twice its radius.
    let s = 2f64.sqrt();
    let middle = [8.0 + s, 2.0 - s];
    assert!((polyline_arc_radius_from_point(&corner, 1, middle).unwrap() - 2.0).abs() < 1e-9);
    let further = [10.0 + 2.0 * (middle[0] - 10.0), 2.0 * middle[1]];
    let radius = polyline_arc_radius_from_point(&corner, 1, further).unwrap();
    assert!((radius - 4.0).abs() < 1e-9);
    assert!(resize_polyline_arc(&mut corner, 1, radius));
    at(&corner, 1, [6.0, 0.0]);
    at(&corner, 2, [10.0, 4.0]);
    assert!((corner.vertices[1].bulge - FRAC_PI_8.tan()).abs() < 1e-9);
    on_circle(&corner, 1, [6.0, 4.0], 4.0);
    let before = corner.clone();
    assert!(!resize_polyline_arc(&mut corner, 1, 0.0) && !resize_polyline_arc(&mut corner, 0, 3.0));
    assert_eq!(corner, before);
}

#[test]
fn an_arch_between_lines_is_resized_along_them() {
    // Half a circle over the line it stands on.
    let mut arch = shape(&[([-10.0, 0.0], 0.0), ([-5.0, 0.0], -1.0), ([5.0, 0.0], 0.0), ([10.0, 0.0], 0.0)], false);
    assert!((polyline_arc_radius_from_point(&arch, 1, [0.0, 3.0]).unwrap() - 3.0).abs() < 1e-9);
    assert!(resize_polyline_arc(&mut arch, 1, 3.0));
    at(&arch, 1, [-3.0, 0.0]);
    at(&arch, 2, [3.0, 0.0]);
    assert!((arch.vertices[1].bulge + 1.0).abs() < 1e-9);
}

#[test]
fn an_arc_resized_beside_an_arc_leaves_its_circle_alone() {
    // Over the tops of two circles of radius five, about (0, 0) and (6, 0), meeting at (3, 4).
    let bulge = -((std::f64::consts::PI - (4.0f64 / 3.0).atan()) / 4.0).tan();
    let mut hills = shape(&[([-5.0, 0.0], bulge), ([3.0, 4.0], bulge), ([11.0, 0.0], 0.0)], false);
    on_circle(&hills, 1, [6.0, 0.0], 5.0);
    let radius = 13f64.sqrt();
    assert!(resize_polyline_arc(&mut hills, 1, radius));
    at(&hills, 1, [4.0, 3.0]);
    at(&hills, 2, [6.0 + radius, 0.0]);
    on_circle(&hills, 0, [0.0, 0.0], 5.0);
    on_circle(&hills, 1, [6.0, 0.0], radius);
    // One too small to reach the other circle.
    let before = hills.clone();
    assert!(!resize_polyline_arc(&mut hills, 1, 0.5));
    assert_eq!(hills, before);
}

#[test]
fn a_chord_slides_along_the_circle_beside_it() {
    // A disc of radius five cut off at y = -3: the chord and two arcs meeting at the top.
    let half = |from: [f64; 2], to: [f64; 2]| {
        let turn = (to[1].atan2(to[0]) - from[1].atan2(from[0])).rem_euclid(std::f64::consts::TAU);
        (turn / 4.0).tan()
    };
    let (left, right, top) = ([-4.0, -3.0], [4.0, -3.0], [0.0, 5.0]);
    let mut disc = shape(&[(left, 0.0), (right, half(right, top)), (top, half(top, left))], true);
    let offset = polyline_segment_parallel_offset(&disc, 0, [1.0, -4.0]).unwrap();
    assert!((offset + 1.0).abs() < 1e-12);
    assert_eq!(polyline_segment_parallel_offset(&disc, 1, [1.0, -4.0]), None);
    assert_eq!(polyline_segment_parallel_offset(&disc, 3, [1.0, -4.0]), None);
    assert!(move_polyline_segment_parallel(&mut disc, 0, offset));
    at(&disc, 0, [-3.0, -4.0]);
    at(&disc, 1, [3.0, -4.0]);
    at(&disc, 2, top);
    on_circle(&disc, 1, [0.0, 0.0], 5.0);
    on_circle(&disc, 2, [0.0, 0.0], 5.0);
    // Off the circle altogether, and an arc that is no straight segment.
    let before = disc.clone();
    assert!(!move_polyline_segment_parallel(&mut disc, 0, -2.0));
    assert!(!move_polyline_segment_parallel(&mut disc, 1, 1.0));
    assert_eq!(disc, before);
}
