//! Clothoids.
//!
//! A clothoid (a spiral) has curvature that grows in proportion to the
//! distance travelled from its start. The integral of that curvature is the
//! heading, and the integral of the heading gives the position, which is the
//! Fresnel pair. The spirals here are described by the square of the
//! parameter A, because A squared is what the integral needs: for a spiral
//! of length L that reaches radius R, A squared is R times L.

use std::f64::consts::{FRAC_PI_2, PI};

/// The Fresnel integrals C and S at u.
pub fn fresnel(u: f64) -> (f64, f64) {
    if u.abs() <= 3.5 {
        fresnel_series(u)
    } else {
        fresnel_asymptotic(u)
    }
}

/// The Fresnel integrals from their power series, for small u.
fn fresnel_series(u: f64) -> (f64, f64) {
    let mut c = 0.0;
    let mut s = 0.0;
    let mut cp = 1.0; // (pi/2) to the power 2n
    let mut sp = FRAC_PI_2; // (pi/2) to the power 2n+1
    let mut fact_even = 1.0; // (2n)!
    let mut fact_odd = 1.0; // (2n+1)!
    for n in 0..300 {
        let term_c = cp * u.powi(4 * n + 1) / (fact_even * (4 * n + 1) as f64);
        let term_s = sp * u.powi(4 * n + 3) / (fact_odd * (4 * n + 3) as f64);
        let sign = if n % 2 == 0 { 1.0 } else { -1.0 };
        c += sign * term_c;
        s += sign * term_s;
        if n > 2 && term_c.abs() < 1e-17 && term_s.abs() < 1e-17 {
            break;
        }
        let two_n = (2 * n) as f64;
        fact_even *= (two_n + 1.0) * (two_n + 2.0);
        fact_odd *= (two_n + 2.0) * (two_n + 3.0);
        cp *= FRAC_PI_2 * FRAC_PI_2;
        sp *= FRAC_PI_2 * FRAC_PI_2;
    }
    (c, s)
}

/// The Fresnel integrals from their asymptotic series, for large u.
fn fresnel_asymptotic(u: f64) -> (f64, f64) {
    let x = u.abs();
    let sign = if u < 0.0 { -1.0 } else { 1.0 };
    let x2 = x * x;
    let x4 = x2 * x2;
    let mut sum_f = 0.0;
    let mut sum_g = 0.0;
    let mut a = 1.0; // (4n-1)!!
    let mut b = 1.0; // (4n+1)!!
    for n in 0..40 {
        let power = x4.powi(n);
        let term_f = a / (PI * PI * power);
        let term_g = b / (PI * PI * power);
        let sgn = if n % 2 == 0 { 1.0 } else { -1.0 };
        sum_f += sgn * term_f;
        sum_g += sgn * term_g;
        let next_a = (4 * n + 1) as f64 * (4 * n + 3) as f64;
        let next_b = (4 * n + 3) as f64 * (4 * n + 5) as f64;
        a *= next_a;
        b *= next_b;
        if term_f.abs() < 1e-18 && term_g.abs() < 1e-18 {
            break;
        }
    }
    let f = sum_f / (PI * x);
    let g = sum_g / (PI * PI * x2 * x);
    let angle = FRAC_PI_2 * x2;
    let (sin_a, cos_a) = angle.sin_cos();
    let c = 0.5 + f * sin_a - g * cos_a;
    let s = 0.5 - f * cos_a - g * sin_a;
    (sign * c, sign * s)
}

/// The turn of a clothoid of the given length, in radians.
pub fn spiral_turn(a_squared: f64, length: f64) -> f64 {
    length * length / (2.0 * a_squared)
}

/// Rotates a vector by a maths heading.
fn rotate(x: f64, y: f64, heading: f64) -> (f64, f64) {
    let (sin_h, cos_h) = heading.sin_cos();
    (x * cos_h - y * sin_h, x * sin_h + y * cos_h)
}

/// The displacement of a clothoid that starts with the given heading and
/// whose curvature grows from nothing to the radius of the spiral.
///
/// `sign` is +1 for a left turn and -1 for a right turn.
pub fn spiral_in_delta(heading: f64, a_squared: f64, length: f64, sign: f64) -> (f64, f64) {
    let (c, s) = fresnel(length / (a_squared.sqrt() * PI.sqrt()));
    let scale = a_squared.sqrt() * PI.sqrt();
    let (x, y) = (scale * c, scale * s);
    let (x, y) = if sign >= 0.0 { (x, y) } else { (x, -y) };
    rotate(x, y, heading)
}

/// The displacement of a clothoid that starts with the given heading and
/// whose curvature falls from the radius of the spiral back to nothing.
///
/// The exit spiral is the entry spiral of the alignment read backwards: the
/// same curve walked from the other end, with the curvature growing from
/// nothing to the radius of the arc. Working it out that way keeps the two
/// ends of a corner in step, whichever way the corner turns.
///
/// `sign` is +1 for a left turn and -1 for a right turn.
pub fn spiral_out_delta(heading: f64, a_squared: f64, length: f64, sign: f64) -> (f64, f64) {
    let turn = sign * spiral_turn(a_squared, length);
    spiral_in_delta(heading + turn, a_squared, length, -sign)
}
