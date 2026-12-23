//! Each transition shape against its curvature (or offset) law written
//! again here and walked in steps of a millimetre: left and right, in and
//! out, and between two radii where the shape allows it.

use super::transition::{Shape, Transition, TransitionError};
use std::f64::consts::PI;

const STEP: f64 = 0.001;
/// What the shapes must agree with the walk to: a hundredth of a millimetre.
const CLOSE: f64 = 1e-5;

/// The curvature laws along the curve, written again: `t` the part of the length.
fn along_law(shape: Shape) -> fn(f64) -> f64 {
    match shape {
        Shape::Clothoid => |t| t,
        Shape::Bloss => |t| t * t * (3.0 - 2.0 * t),
        Shape::Sinusoidal => |t| t - (2.0 * PI * t).sin() / (2.0 * PI),
        Shape::Biquadratic => |t| if t < 0.5 { 2.0 * t * t } else { 1.0 - 2.0 * (1.0 - t) * (1.0 - t) },
        _ => unreachable!(),
    }
}

/// A walk in millimetre steps of a curve whose curvature runs from `k0`
/// to `k1` by `law`: the point and heading every metre.
fn walk_along(law: fn(f64) -> f64, k0: f64, k1: f64, length: f64) -> Vec<(f64, [f64; 2], f64)> {
    let k = |s: f64| k0 + (k1 - k0) * law(s / length);
    let steps = (length / STEP).round() as usize;
    let ds = length / steps as f64;
    let (mut x, mut y, mut h) = (0.0f64, 0.0f64, 0.0f64);
    let mut out = vec![(0.0, [0.0, 0.0], 0.0)];
    for i in 0..steps {
        let s = i as f64 * ds;
        // Heading at the middle of the step and at its end, by Simpson.
        let h_mid = h + (k(s) + 4.0 * k(s + ds / 4.0) + k(s + ds / 2.0)) / 6.0 * (ds / 2.0);
        let h_end = h + (k(s) + 4.0 * k(s + ds / 2.0) + k(s + ds)) / 6.0 * ds;
        x += ds * h_mid.cos();
        y += ds * h_mid.sin();
        h = h_end;
        let done = (i + 1) as f64 * ds;
        if (i + 1) % 1000 == 0 || i + 1 == steps {
            out.push((done, [x, y], h));
        }
    }
    out
}

/// The offset laws, written again: `y''` against `x` from the straight, and
/// where along the tangent the shape ends, for radius `r` and length `l`.
/// `None` for the end means: where the length along the curve reaches `l`.
fn offset_law(shape: Shape, r: f64, l: f64) -> (Box<dyn Fn(f64) -> f64>, Option<f64>) {
    match shape {
        Shape::SineHalfWave => {
            let a = (1.0 / 3.0 - 3.0 / (2.0 * PI * PI)) / 8.0;
            let x_end = l - a * l * l * l / (r * r);
            (Box::new(move |x| (1.0 - (PI * x / x_end).cos()) / (2.0 * r)), Some(x_end))
        }
        Shape::JapaneseCubic => {
            // X + X^3 / (40 R^2) = L, by halving.
            let (mut lo, mut hi) = (0.0, l);
            for _ in 0..200 {
                let mid = (lo + hi) / 2.0;
                if mid + mid.powi(3) / (40.0 * r * r) < l { lo = mid } else { hi = mid }
            }
            let x_end = (lo + hi) / 2.0;
            (Box::new(move |x| x / (r * x_end)), Some(x_end))
        }
        Shape::CubicParabola => (Box::new(move |x| x / (r * l)), None),
        _ => unreachable!(),
    }
}

/// A walk in millimetre steps along the tangent of a shape given from a
/// straight, turning left: the length along the curve, point and heading
/// every metre of length, and at the end.
fn walk_offset(shape: Shape, r: f64, l: f64) -> Vec<(f64, [f64; 2], f64)> {
    let (bend, x_end) = offset_law(shape, r, l);
    let (mut x, mut y, mut slope, mut arc) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut out = vec![(0.0, [0.0, 0.0], 0.0)];
    let mut next = 1.0;
    let dx = STEP / 10.0;
    loop {
        let slope_mid = slope + (bend(x) + bend(x + dx / 2.0)) / 2.0 * dx / 2.0;
        let slope_end = slope + (bend(x) + 4.0 * bend(x + dx / 2.0) + bend(x + dx)) / 6.0 * dx;
        let step_arc = dx * (1.0 + slope_mid * slope_mid).sqrt();
        let past = match x_end {
            Some(end) => x + dx > end,
            None => arc + step_arc > l,
        };
        if past {
            // The last part step, cut to the end.
            let part = match x_end {
                Some(end) => (end - x) / dx,
                None => (l - arc) / step_arc,
            };
            let d = dx * part;
            let s_mid = slope + bend(x) * d / 2.0;
            y += d * (slope + s_mid) / 2.0 + bend(x) * d * d / 12.0;
            arc += d * (1.0 + s_mid * s_mid).sqrt();
            x += d;
            slope += bend(x) * d;
            out.push((arc, [x, y], slope.atan()));
            return out;
        }
        y += dx * slope + (bend(x) + 2.0 * bend(x + dx / 2.0)) / 6.0 * dx * dx;
        x += dx;
        slope = slope_end;
        arc += step_arc;
        if arc >= next {
            out.push((arc, [x, y], slope.atan()));
            next += 1.0;
        }
    }
}

fn rotate(p: [f64; 2], angle: f64) -> [f64; 2] {
    [p[0] * angle.cos() - p[1] * angle.sin(), p[0] * angle.sin() + p[1] * angle.cos()]
}

fn apart(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

const ALONG: [Shape; 4] = [Shape::Clothoid, Shape::Bloss, Shape::Sinusoidal, Shape::Biquadratic];
const OFFSET: [Shape; 3] = [Shape::SineHalfWave, Shape::JapaneseCubic, Shape::CubicParabola];

#[test]
fn the_shapes_along_the_curve_follow_their_curvature_in_and_out_left_and_right_and_between_radii() {
    let start = [500_000.0, 6_900_000.0];
    let heading = 0.7;
    // In from a straight, out to a straight, both ways round, and between
    // two radii: growing tighter, opening out, and reversing.
    let cases = [(0.0, 1.0 / 300.0), (0.0, -1.0 / 300.0), (1.0 / 250.0, 0.0), (-1.0 / 250.0, 0.0), (1.0 / 800.0, 1.0 / 200.0), (-1.0 / 200.0, -1.0 / 900.0), (1.0 / 400.0, -1.0 / 500.0)];
    for shape in ALONG {
        for (k0, k1) in cases {
            let length = 87.5;
            let t = Transition::new(shape, length, k0, k1, start, heading).unwrap();
            let mut worst = 0.0f64;
            for (s, p, h) in walk_along(along_law(shape), k0, k1, length) {
                let q = rotate(p, heading);
                let place = t.at(s);
                worst = worst.max(apart(place.point, [start[0] + q[0], start[1] + q[1]]));
                assert!((place.heading - (heading + h)).abs() < 1e-9, "{shape:?} {k0} {k1} at {s}: heading");
                let want_k = k0 + (k1 - k0) * along_law(shape)(s / length);
                assert!((place.curvature - want_k).abs() < 1e-12, "{shape:?} curvature at {s}");
            }
            eprintln!("{shape:?} {k0:.5} {k1:.5}: {worst:.2e} m from the walk");
            assert!(worst < CLOSE, "{shape:?} {k0} {k1}: {worst} m from the walk");
            assert!((t.turn() - length * (k0 + k1) / 2.0).abs() < 1e-12, "{shape:?}: turns half the sum of its curvatures");
        }
    }
}

#[test]
fn the_shapes_given_from_a_straight_follow_their_offset_in_and_out_left_and_right() {
    let start = [500_100.0, 6_900_050.0];
    for shape in OFFSET {
        for (r, l) in [(300.0, 90.0), (1200.0, 140.0), (150.0, 40.0)] {
            let walk = walk_offset(shape, r, l);
            for side in [1.0, -1.0] {
                let heading = -0.4;
                let inward = Transition::new(shape, l, 0.0, side / r, start, heading).unwrap();
                let (arc, end, slope) = *walk.last().unwrap();
                assert!((inward.arc_length() - arc).abs() < CLOSE, "{shape:?} R{r}: length along {} not {arc}", inward.arc_length());
                let mut worst = 0.0f64;
                for &(s, p, angle) in &walk {
                    let q = rotate([p[0], side * p[1]], heading);
                    let place = inward.at(s);
                    worst = worst.max(apart(place.point, [start[0] + q[0], start[1] + q[1]]));
                    assert!((place.heading - (heading + side * angle)).abs() < 1e-8, "{shape:?} heading at {s}");
                }
                eprintln!("{shape:?} R{r} side {side}: {worst:.2e} m from the walk");
                assert!(worst < CLOSE, "{shape:?} R{r} side {side}: {worst} m from the walk");
                // Measured from the straight: X and Y of the curved end, and
                // the shift and tangent extension from them.
                let from = inward.from_straight().unwrap();
                assert!((from.x - end[0]).abs() < CLOSE && (from.y - end[1]).abs() < CLOSE, "{shape:?} X Y");
                assert!((from.shift - (end[1] - r * (1.0 - slope.cos()))).abs() < CLOSE, "{shape:?} shift");
                assert!((from.tangent_extension - (end[0] - r * slope.sin())).abs() < CLOSE, "{shape:?} tangent extension");
                // The same curve driven the other way: out to the straight.
                let far = inward.end();
                let outward = Transition::new(shape, l, -side / r, 0.0, far.point, far.heading + PI).unwrap();
                for &(s, _, _) in &walk {
                    let there = outward.at(arc - s);
                    let here = inward.at(s);
                    assert!(apart(there.point, here.point) < CLOSE, "{shape:?} out at {s}");
                    assert!((there.heading - (here.heading + PI)).abs() < 1e-8, "{shape:?} out heading at {s}");
                }
                let back = outward.from_straight().unwrap();
                assert!((back.x - from.x).abs() < CLOSE && (back.shift - from.shift).abs() < CLOSE);
            }
        }
    }
}

#[test]
fn the_radius_at_each_end_is_the_curve_s_own() {
    let r = 250.0;
    let clothoid = Transition::new(Shape::Clothoid, 60.0, 0.0, 1.0 / r, [0.0, 0.0], 0.0).unwrap();
    assert_eq!(clothoid.end_radii().0, None);
    assert!((clothoid.end_radii().1.unwrap() - r).abs() < 1e-9);
    assert!((clothoid.parameter_a().unwrap() - (60.0f64 * r).sqrt()).abs() < 1e-9);
    // The cubic parabola's y'' reaches X / (R L) < 1/R, and its curvature
    // is less again: its end radius is a little over R.
    let cubic = Transition::new(Shape::CubicParabola, 80.0, 0.0, 1.0 / r, [0.0, 0.0], 0.0).unwrap();
    let (_, end) = cubic.end_radii();
    let walk = walk_offset(Shape::CubicParabola, r, 80.0);
    let (_, p, angle) = *walk.last().unwrap();
    let own = 1.0 / ((p[0] / (r * 80.0)) * angle.cos().powi(3));
    assert!(end.unwrap() > r && (end.unwrap() - own).abs() < 1e-6, "{end:?} against {own}");
    assert_eq!(cubic.parameter_a(), None);
}

#[test]
fn what_cannot_be_worked_out_is_refused() {
    assert_eq!(Transition::new(Shape::Unknown(264), 50.0, 0.0, 0.01, [0.0, 0.0], 0.0), Err(TransitionError::UnknownShape(264)));
    for shape in OFFSET {
        assert_eq!(Transition::new(shape, 50.0, 0.002, 0.01, [0.0, 0.0], 0.0), Err(TransitionError::BetweenTwoRadii(shape)));
        assert_eq!(Transition::new(shape, 50.0, 0.0, 0.0, [0.0, 0.0], 0.0), Err(TransitionError::NoRadius(shape)));
    }
    assert_eq!(Transition::new(Shape::Clothoid, 0.0, 0.0, 0.01, [0.0, 0.0], 0.0), Err(TransitionError::BadLength(0.0)));
    assert!(matches!(Transition::new(Shape::SineHalfWave, 400.0, 0.0, 1.0 / 100.0, [0.0, 0.0], 0.0), Err(TransitionError::TooLong(_))));
    for shape in Shape::KNOWN {
        assert_eq!(Shape::from_code(shape.code()), shape);
    }
    assert_eq!(Shape::from_code(264).name(), "unknown (264)");
}
