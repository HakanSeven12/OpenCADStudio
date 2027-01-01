//! Vehicle sweeps and right of way lines against distances worked out by hand.

use super::right_of_way::{right_of_way_lines, RightOfWay, RowCleanup};
use super::swept_path::{drive_through, sweep, Unit, Vehicle};
use super::Vec2;
use std::f64::consts::{FRAC_PI_6, FRAC_PI_8, TAU};

/// A tractor towing a trailer coupled half a unit ahead of its rear axle.
fn articulated() -> Vehicle {
    let lead = Unit { wheelbase: 3.0, front_overhang: 1.0, rear_overhang: 1.0, width: 2.0, track: 1.6 };
    let trailer = Unit { wheelbase: 8.0, front_overhang: 1.0, rear_overhang: 2.0, width: 3.0, track: 2.0 };
    Vehicle { lead, trailers: vec![(trailer, 0.5)], max_steer: FRAC_PI_6, max_articulation: 0.3 }
}

fn ring_area(ring: &[[f64; 2]]) -> f64 {
    (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()])).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum::<f64>() / 2.0
}

#[test]
fn straight_ahead_the_envelope_is_the_two_strips() {
    let vehicle = articulated();
    assert!((vehicle.min_radius() - 6.0).abs() < 1e-12);
    let s = sweep(&[[0.0, 0.0], [50.0, 0.0]], &vehicle, 0.05, 7.0).unwrap();
    // Tractor: rear axle at -3, so from -4 to 51. Trailer: coupled at -2.5, from -12.5 to 48.5.
    let area: f64 = s.envelope.iter().map(|r| ring_area(r)).sum();
    assert!((area - (61.0 * 3.0 + 2.5 * 2.0)).abs() < 1e-4, "{area}");
    // Both units at the start, after every seven and at the end.
    assert_eq!(s.outlines.len(), 18);
    assert!((ring_area(&s.outlines[1]).abs() - 11.0 * 3.0).abs() < 1e-9);
    // Three axles, eight corners.
    assert_eq!((s.wheel_tracks.len(), s.corner_tracks.len()), (6, 8));
    let last = s.wheel_tracks[4].last().unwrap();
    assert!((last[0] - 39.5).abs() < 1e-9 && (last[1] - 1.0).abs() < 1e-9, "{last:?}");
    assert!(s.steer_exceeded.is_empty() && s.articulation_exceeded.is_empty());
    assert!(sweep(&[[0.0, 0.0], [50.0, 0.0]], &vehicle, 0.0, 0.0).is_none());
    assert!(sweep(&[[0.0, 0.0]], &vehicle, 0.05, 0.0).is_none());
}

#[test]
fn round_a_circle_the_trailer_settles_on_its_own_radius() {
    let r = 20.0;
    let path: Vec<[f64; 2]> = (0..=6000).map(|i| i as f64 / 6000.0 * TAU * 2.0).map(|a| [r * a.sin(), r - r * a.cos()]).collect();
    let s = sweep(&path, &articulated(), 0.05, 0.0).unwrap();
    // Each axle runs square to its own radius: √(R² − L²), the coupling half a unit further out.
    let (lead, trailer) = (r * r - 9.0, r * r - 9.0 + 0.25 - 64.0);
    for (k, want) in [(2, lead), (4, trailer)] {
        let end = |k: usize| Vec2::from(*s.wheel_tracks[k].last().unwrap());
        let axle = end(k).lerp(end(k + 1), 0.5).distance(Vec2::new(0.0, r));
        assert!((axle - want.sqrt()).abs() < 0.02, "{axle}, not {}", want.sqrt());
    }
    // The trailer folds past 0.3 once, on the way to its steady angle.
    assert_eq!(s.articulation_exceeded.len(), 1);
    assert!(s.steer_exceeded.is_empty());
}

#[test]
fn a_drive_goes_straight_and_turns_to_the_right() {
    let path = drive_through([0.0, 0.0], [2.0, 0.0], &[[5.0, 0.0], [5.0, 0.0], [15.0, -20.0]], 10.0).unwrap();
    let want = [([0.0, 0.0], 0.0), ([5.0, 0.0], -FRAC_PI_8.tan()), ([15.0, -10.0], 0.0), ([15.0, -20.0], 0.0)];
    assert_eq!(path.len(), want.len(), "{path:?}");
    for ((p, bulge), (q, b)) in path.iter().zip(want) {
        assert!((p[0] - q[0]).hypot(p[1] - q[1]) < 1e-9 && (bulge - b).abs() < 1e-9, "{path:?}");
    }
    assert_eq!(drive_through([0.0, 0.0], [0.0, 0.0], &[[5.0, 0.0]], 10.0), Err(0));
}

fn row(cleanup: RowCleanup, radius: f64) -> RightOfWay {
    RightOfWay { offset: 20.0, boundary_radius: radius, boundary_cleanup: cleanup, alignment_radius: radius, alignment_cleanup: cleanup }
}

fn square(size: f64) -> Vec<Vec2> {
    [[0.0, 0.0], [size, 0.0], [size, size], [0.0, size]].map(Vec2::from).to_vec()
}

fn along(line: &[(Vec2, f64)], want: &[([f64; 2], f64)]) {
    assert_eq!(line.len(), want.len(), "{line:?}");
    for ((p, bulge), (q, b)) in line.iter().zip(want) {
        assert!(p.distance(Vec2::from(*q)) < 1e-9 && (bulge - b).abs() < 1e-9, "{line:?}");
    }
}

#[test]
fn right_of_way_lines_are_cut_or_left_square() {
    let path = [vec![(Vec2::new(-50.0, 100.0), Vec2::new(250.0, 100.0), 0.0)]];
    let cut = right_of_way_lines(&path, &square(200.0), &row(RowCleanup::Chamfer, 15.0));
    assert_eq!(cut.len(), 2);
    along(&cut[0], &[([0.0, 135.0], 0.0), ([15.0, 120.0], 0.0), ([185.0, 120.0], 0.0), ([200.0, 135.0], 0.0)]);
    along(&cut[1], &[([0.0, 65.0], 0.0), ([15.0, 80.0], 0.0), ([185.0, 80.0], 0.0), ([200.0, 65.0], 0.0)]);
    let plain = right_of_way_lines(&path, &square(200.0), &row(RowCleanup::None, 15.0));
    along(&plain[0], &[([0.0, 120.0], 0.0), ([200.0, 120.0], 0.0)]);
    // No room on the lot's side for a rounding wider than what is left of it.
    let wide = right_of_way_lines(&path, &square(200.0), &row(RowCleanup::Fillet, 90.0));
    along(&wide[0], &[([0.0, 120.0], 0.0), ([200.0, 120.0], 0.0)]);
}

#[test]
fn a_line_that_would_end_on_a_crossing_alignment_is_left_out() {
    let up = vec![(Vec2::new(0.0, -50.0), Vec2::new(0.0, 250.0), 0.0)];
    let across = vec![(Vec2::new(-50.0, 100.0), Vec2::new(250.0, 100.0), 0.0)];
    let lines = right_of_way_lines(&[up, across], &square(200.0), &row(RowCleanup::None, 0.0));
    // Those beside the one across start on the one going up, along the lot's own side.
    assert_eq!(lines.len(), 1, "{lines:?}");
    along(&lines[0], &[([20.0, 0.0], 0.0), ([20.0, 200.0], 0.0)]);
}

#[test]
fn a_curved_alignment_is_followed_concentrically() {
    let bulge = FRAC_PI_8.tan();
    let path = [vec![(Vec2::new(100.0, 0.0), Vec2::new(0.0, 100.0), bulge)]];
    let lines = right_of_way_lines(&path, &square(200.0), &row(RowCleanup::Fillet, 5.0));
    assert_eq!(lines.len(), 2);
    along(&lines[0], &[([80.0, 0.0], bulge), ([0.0, 80.0], 0.0)]);
    along(&lines[1], &[([120.0, 0.0], bulge), ([0.0, 120.0], 0.0)]);
}
