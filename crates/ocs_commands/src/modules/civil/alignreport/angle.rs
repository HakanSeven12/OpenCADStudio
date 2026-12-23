//! Bearings and angles.
//!
//! A bearing is measured clockwise from north. Inside the geometry the work
//! is done with maths headings (counter-clockwise from east) because the
//! trigonometry is simpler there; this module is where the two meet.

use super::round::round_to;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// Wraps an angle into [0, 2pi).
pub fn wrap(angle: f64) -> f64 {
    let wrapped = angle % TAU;
    if wrapped < 0.0 {
        wrapped + TAU
    } else {
        wrapped
    }
}

/// Wraps an angle into (-pi, pi].
pub fn wrap_signed(angle: f64) -> f64 {
    let wrapped = wrap(angle + PI) - PI;
    if wrapped <= -PI {
        PI
    } else {
        wrapped
    }
}

/// The bearing of a direction vector (east, north), in radians.
pub fn bearing_of(dx: f64, dy: f64) -> f64 {
    wrap(dx.atan2(dy))
}

/// The unit vector (east, north) in the direction of a bearing.
pub fn direction(bearing: f64) -> (f64, f64) {
    (bearing.sin(), bearing.cos())
}

/// The maths heading (counter-clockwise from east) of a bearing.
pub fn heading_of_bearing(bearing: f64) -> f64 {
    FRAC_PI_2 - bearing
}

/// The bearing (clockwise from north) of a maths heading.
pub fn bearing_of_heading(heading: f64) -> f64 {
    wrap(FRAC_PI_2 - heading)
}

/// Degrees, minutes and seconds of a bearing.
pub fn dms(bearing: f64) -> (u32, u32, f64) {
    let total = wrap(bearing).to_degrees();
    let degrees = total.floor();
    let minutes_total = (total - degrees) * 60.0;
    let minutes = minutes_total.floor();
    let seconds = (minutes_total - minutes) * 60.0;
    (degrees as u32, minutes as u32, seconds)
}

/// Formats a bearing as degrees, minutes and seconds, e.g. 12°34'56.78".
pub fn format_bearing(bearing: f64, decimals: usize) -> String {
    let (mut degrees, mut minutes, mut seconds) = dms(bearing);
    seconds = round_to(seconds, decimals);
    if seconds >= 60.0 {
        seconds -= 60.0;
        minutes += 1;
    }
    if minutes >= 60 {
        minutes -= 60;
        degrees += 1;
    }
    if degrees >= 360 {
        degrees -= 360;
    }
    // The seconds are written with two places before the point, so that a
    // bearing always reads the same width.
    let width = 2 + decimals + usize::from(decimals > 0);
    format!(
        "{:03}°{:02}'{:0>width$.prec$}\"",
        degrees,
        minutes,
        seconds,
        width = width,
        prec = decimals
    )
}

/// Formats an angle as degrees, minutes and seconds, keeping the sign.
pub fn format_angle(angle: f64, decimals: usize) -> String {
    let sign = if angle < 0.0 { "-" } else { "" };
    format!("{}{}", sign, format_bearing(angle.abs(), decimals))
}

/// Formats an angle in degrees with a fixed number of decimals, keeping the sign.
pub fn format_degrees(angle: f64, decimals: usize) -> String {
    let sign = if angle < 0.0 { "-" } else { "" };
    format!(
        "{}{:.prec$}°",
        sign,
        angle.abs().to_degrees(),
        prec = decimals
    )
}
