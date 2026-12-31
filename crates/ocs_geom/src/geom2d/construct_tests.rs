//! Arcs, centre lines and gradient frames built from points, against figures worked by hand.

use super::centerline::centerline_between;
use super::construct::*;
use super::curve::{Arc, Curve, Line};
use super::gradient::gradient_frame;
use super::Tolerance;
use std::f64::consts::{FRAC_PI_2, FRAC_PI_3, PI};

fn close(got: [f64; 2], want: [f64; 2]) {
    assert!((got[0] - want[0]).hypot(got[1] - want[1]) < 1e-9, "{got:?}, not {want:?}");
}

/// The arc's start, middle and end, counter-clockwise, and its radius.
fn runs(arc: Option<Arc>, radius: f64, through: [[f64; 2]; 3]) {
    let arc = arc.expect("an arc");
    assert!((arc.radius - radius).abs() < 1e-9, "{arc:?}");
    for (t, want) in [0.0, 0.5, 1.0].into_iter().zip(through) {
        close(Curve::Arc(arc).point_at(t), want);
    }
}

#[test]
fn arcs_from_two_points_and_an_angle_radius_or_height() {
    let h = 0.5f64.sqrt();
    // A quarter turn, and the same chord the other way round: its centre across the chord.
    runs(arc_from_endpoints_angle([1.0, 0.0], [0.0, 1.0], FRAC_PI_2), 1.0, [[1.0, 0.0], [h, h], [0.0, 1.0]]);
    runs(arc_from_endpoints_angle([1.0, 0.0], [0.0, 1.0], -FRAC_PI_2), 1.0, [[0.0, 1.0], [1.0 - h, 1.0 - h], [1.0, 0.0]]);
    // A negative radius asks for the larger part.
    runs(arc_from_endpoints_radius([1.0, 0.0], [0.0, 1.0], 1.0), 1.0, [[1.0, 0.0], [h, h], [0.0, 1.0]]);
    runs(arc_from_endpoints_radius([1.0, 0.0], [0.0, 1.0], -1.0), 1.0, [[1.0, 0.0], [1.0 + h, 1.0 + h], [0.0, 1.0]]);
    // Two high over a chord of eight: radius five, on the side the sign says.
    runs(arc_from_sagitta([0.0, 0.0], [8.0, 0.0], 2.0), 5.0, [[8.0, 0.0], [4.0, 2.0], [0.0, 0.0]]);
    runs(arc_from_sagitta([0.0, 0.0], [8.0, 0.0], -2.0), 5.0, [[0.0, 0.0], [4.0, -2.0], [8.0, 0.0]]);

    assert!(arc_from_endpoints_angle([1.0, 0.0], [0.0, 1.0], 0.0).is_none());
    assert!(arc_from_endpoints_angle([1.0, 0.0], [0.0, 1.0], 2.0 * PI).is_none());
    assert!(arc_from_endpoints_radius([0.0, 0.0], [3.0, 0.0], 1.0).is_none(), "the chord is longer than the circle is wide");
    assert!(arc_from_sagitta([1.0, 1.0], [1.0, 1.0], 2.0).is_none());
}

#[test]
fn arcs_from_a_tangent_and_through_three_points() {
    let h = 0.5f64.sqrt();
    // Leaving the origin along x and ending a quarter turn on.
    runs(arc_from_start_tangent([0.0, 0.0], [3.0, 0.0], [1.0, 1.0], false), 1.0, [[0.0, 0.0], [h, 1.0 - h], [1.0, 1.0]]);
    runs(arc_from_start_tangent([0.0, 0.0], [3.0, 0.0], [1.0, 1.0], true), 1.0, [[1.0, 1.0], [-h, 1.0 + h], [0.0, 0.0]]);
    assert!(arc_from_start_tangent([0.0, 0.0], [1.0, 0.0], [5.0, 0.0], false).is_none(), "straight on is no arc");
    assert!(arc_from_start_tangent([0.0, 0.0], [0.0, 0.0], [5.0, 1.0], false).is_none());

    runs(arc_through_points([3.0, 2.0], [2.0, 3.0], [1.0, 2.0]), 1.0, [[3.0, 2.0], [2.0, 3.0], [1.0, 2.0]]);
    runs(arc_through_points([3.0, 2.0], [2.0, 1.0], [1.0, 2.0]), 1.0, [[1.0, 2.0], [2.0, 1.0], [3.0, 2.0]]);
    assert!(arc_through_points([0.0, 0.0], [1.0, 1.0], [2.0, 2.0]).is_none());
    assert!(arc_through_points([1.0, 1.0], [1.0, 1.0], [1.0, 1.0]).is_none());
}

#[test]
fn sweeps_and_bounded_arcs() {
    // A chord as long as the radius spans a sixth of the turn.
    assert!((arc_sweep_from_chord(4.0, 4.0).unwrap() - FRAC_PI_3).abs() < 1e-12);
    assert!((arc_sweep_from_chord(4.0, -4.0).unwrap() - 5.0 * FRAC_PI_3).abs() < 1e-12);
    assert!((arc_sweep_from_chord(4.0, 8.0).unwrap() - PI).abs() < 1e-7);
    assert!(arc_sweep_from_chord(4.0, 8.1).is_none());
    assert!(arc_sweep_from_chord(4.0, 0.0).is_none());

    runs(bounded_arc([1.0, 1.0], 2.0, -FRAC_PI_2, FRAC_PI_2), 2.0, [[1.0, -1.0], [3.0, 1.0], [1.0, 3.0]]);
    assert!(bounded_arc([0.0, 0.0], 0.0, 0.0, 1.0).is_none());
    assert!(bounded_arc([0.0, 0.0], 1.0, 1.0, 1.0).is_none());
    assert!(bounded_arc([0.0, 0.0], 1.0, 0.0, f64::NAN).is_none());
}

fn line(start: [f64; 2], end: [f64; 2]) -> Line {
    Line { start, end }
}

#[test]
fn a_centre_line_runs_midway_between_parallel_lines() {
    let first = line([0.0, 0.0], [10.0, 0.0]);
    // The second drawn either way.
    for second in [line([2.0, 4.0], [12.0, 4.0]), line([12.0, 4.0], [2.0, 4.0])] {
        let made = centerline_between(first, second, [5.0, 0.0], [5.0, 4.0], 1.0, 2.0).unwrap();
        close(made.base_start, [1.0, 2.0]);
        close(made.base_end, [11.0, 2.0]);
        close(made.start, [0.0, 2.0]);
        close(made.end, [13.0, 2.0]);
    }
    let second = line([2.0, 4.0], [12.0, 4.0]);
    assert!(centerline_between(first, second, [5.0, 0.0], [5.0, 4.0], -6.0, -6.0).is_none(), "shortened past nothing");
    assert!(centerline_between(line([1.0, 1.0], [1.0, 1.0]), second, [1.0, 1.0], [5.0, 4.0], 0.0, 0.0).is_none());
}

#[test]
fn a_centre_line_halves_the_corner_that_was_picked() {
    let made = centerline_between(line([0.0, 0.0], [10.0, 0.0]), line([0.0, 0.0], [0.0, 10.0]), [5.0, 0.0], [0.0, 5.0], 0.0, 2f64.sqrt()).unwrap();
    close(made.start, [0.0, 0.0]);
    close(made.base_end, [5.0, 5.0]);
    close(made.end, [6.0, 6.0]);

    // Two lines crossing at the origin, their left and upper halves picked.
    let (across, up) = (line([-10.0, 0.0], [10.0, 0.0]), line([0.0, -10.0], [0.0, 10.0]));
    let made = centerline_between(across, up, [-5.0, 0.0], [0.0, 5.0], 0.0, 0.0).unwrap();
    close(made.base_start, [5.0, -5.0]);
    close(made.base_end, [-5.0, 5.0]);
}

#[test]
fn a_gradient_frame_spans_the_boundary_along_its_angle() {
    let plate = [[0.0, 0.0], [4.0, 0.0], [4.0, 2.0], [f64::NAN, 9.0], [0.0, 2.0]];
    let tolerance = Tolerance::new(1e-9);
    let along = gradient_frame(&plate, 0.0, 0.0, tolerance).unwrap();
    close(along.center, [2.0, 1.0]);
    assert_eq!((along.projection_min, along.projection_span), (0.0, 4.0));
    assert!((along.radius - 5f64.sqrt()).abs() < 1e-12);
    let up = gradient_frame(&plate, FRAC_PI_2, 0.0, tolerance).unwrap();
    assert!((up.projection_span - 2.0).abs() < 1e-12);
    // Shifted, the centre goes a quarter of the box up and to the left; more is held to that.
    let shifted = gradient_frame(&plate, 0.0, 1.0, tolerance).unwrap();
    close(shifted.center, [1.0, 1.5]);
    assert!((shifted.projection_min + 1.0).abs() < 1e-12);
    assert!((shifted.radius - 3f64.hypot(1.5)).abs() < 1e-12);
    assert_eq!(gradient_frame(&plate, 0.0, 7.0, tolerance), Some(shifted));

    assert!(gradient_frame(&[], 0.0, 0.0, tolerance).is_none());
    assert!(gradient_frame(&[[f64::NAN, 0.0]], 0.0, 0.0, tolerance).is_none());
    assert!(gradient_frame(&plate, f64::NAN, 0.0, tolerance).is_none());
}
