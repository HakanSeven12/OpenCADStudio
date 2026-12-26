//! Shared tessellation policy.

use std::f64::consts::{FRAC_PI_2, PI};

/// Default maximum change of direction between samples: 7.5 degrees.
pub const DEFAULT_ANGLE: f64 = PI / 24.0;
/// Coarsest chordal display angle: 20 degrees.
pub const DISPLAY_ANGLE: f64 = PI / 9.0;
/// Finest display angle: 5 degrees.
pub const FINE_ANGLE: f64 = PI / 36.0;

/// Whether the knot span `from..to` is crossed with one chord to its end
/// instead of being sampled, `widest` being the parameter width of the widest
/// span.
///
/// Only a span under a thousandth of the widest one can be, and only when the
/// chord stands for it: the curve stays within `deviation` of it, or runs
/// farther off it than it is long and comes back along the same line. The
/// second is the closing span some exporters append, with far-off control
/// points, which would otherwise draw a long spike that the curve's sampling
/// by parameter never shows (#3221). Any other narrow span is a piece of the
/// drawing. A joined spline keeps the parameters of its parts, so a corner or
/// a hairpin one wide can follow a long part thousands wide.
pub fn crossed_by_chord<const N: usize>(
    point_at: impl Fn(f64) -> [f64; N],
    from: f64,
    to: f64,
    widest: f64,
    deviation: f64,
) -> bool {
    if to - from >= 1e-3 * widest {
        return false;
    }
    let (start, end) = (point_at(from), point_at(to));
    let length = (0..N)
        .map(|axis| (end[axis] - start[axis]).powi(2))
        .sum::<f64>()
        .sqrt();
    !leaves_chord(&point_at, from, to, deviation)
        || (leaves_chord(&point_at, from, to, length) && keeps_to_a_line(&point_at, from, to))
}

/// How far a curve may leave a straight line and still keep to it, as a share
/// of how far it runs along it. The closing spans of #3221 leave theirs by a
/// 45000th; the legs of a hairpin lie apart.
const LINE_WIDTH: f64 = 1e-3;

/// Whether the curve between `from` and `to` runs along a single line, however
/// often it turns back on it.
fn keeps_to_a_line<const N: usize>(point_at: impl Fn(f64) -> [f64; N], from: f64, to: f64) -> bool {
    let start = point_at(from);
    // A cubic meets a line three times at most, unless it follows it.
    let offsets: [[f64; N]; 8] = std::array::from_fn(|step| {
        let point = point_at(from + (to - from) * (step + 1) as f64 / 8.0);
        std::array::from_fn(|axis| point[axis] - start[axis])
    });
    let dot = |a: &[f64; N], b: &[f64; N]| (0..N).map(|axis| a[axis] * b[axis]).sum::<f64>();
    let farthest = offsets.into_iter().fold([0.0; N], |far, next| {
        if dot(&next, &next) > dot(&far, &far) {
            next
        } else {
            far
        }
    });
    let reach = dot(&farthest, &farthest);
    offsets.iter().all(|offset| {
        let along = dot(offset, &farthest);
        dot(offset, offset) * reach - along * along <= (LINE_WIDTH * reach).powi(2)
    })
}

/// The parameter width of the widest span between `boundaries`.
pub fn widest_span(boundaries: &[f64]) -> f64 {
    boundaries
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .fold(0.0, f64::max)
}

/// Returns a finite angular threshold in radians.
pub fn angle(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value.min(FRAC_PI_2)
    } else {
        DEFAULT_ANGLE
    }
}

/// Maps a display resolution to a maximum direction change.
pub fn angle_for_resolution(resolution: f64) -> f64 {
    let resolution = if resolution.is_finite() && resolution > 0.0 {
        resolution.clamp(0.01, 10.0)
    } else {
        1.0
    };
    angle(DEFAULT_ANGLE / resolution.sqrt()).max(FINE_ANGLE)
}

/// Maps display resolution to an angular cap for chordal tessellation.
pub fn display_angle_for_resolution(resolution: f64) -> f64 {
    let resolution = if resolution.is_finite() && resolution > 0.0 {
        resolution.clamp(0.01, 10.0)
    } else {
        1.0
    };
    angle(DISPLAY_ANGLE / resolution.max(1.0).sqrt()).max(FINE_ANGLE)
}

/// The cosine of the angle between two directions. Two stationary samples
/// agree; a zero direction beside a nonzero one returns `-1`, since that can
/// be a cusp and cannot satisfy an angular bound without further refinement.
fn direction_cosine<const N: usize>(a: [f64; N], b: [f64; N]) -> f64 {
    let dot = (0..N).map(|axis| a[axis] * b[axis]).sum::<f64>();
    let aa = (0..N).map(|axis| a[axis] * a[axis]).sum::<f64>();
    let bb = (0..N).map(|axis| b[axis] * b[axis]).sum::<f64>();
    if aa <= f64::MIN_POSITIVE && bb <= f64::MIN_POSITIVE {
        return 1.0;
    }
    let length = (aa * bb).sqrt();
    if !length.is_finite() || length <= f64::MIN_POSITIVE {
        -1.0
    } else {
        (dot / length).clamp(-1.0, 1.0)
    }
}

/// Largest separation between any two sampled directions. The arc cosine
/// falls as the cosine rises, so it is taken once, of the smallest cosine.
pub fn max_direction_angle<const N: usize>(directions: &[[f64; N]]) -> f64 {
    let mut smallest: f64 = 1.0;
    for from in 0..directions.len() {
        for to in from + 1..directions.len() {
            smallest = smallest.min(direction_cosine(directions[from], directions[to]));
        }
    }
    smallest.acos()
}

/// How far a sampled spline may leave the curve, as a share of its extent:
/// 0.02 mm on a spline drawn 200 mm long.
const SPLINE_DEVIATION: f64 = 1e-4;

/// The deviation allowed a spline spanning `points` (its control or fit
/// points). The angle alone is not enough: a long span near an inflection
/// turns very little and still lies well off its chord.
pub fn spline_deviation<const N: usize>(points: &[[f64; N]]) -> f64 {
    let mut square = 0.0;
    for axis in 0..N {
        let values = points.iter().map(|point| point[axis]);
        let least = values.clone().fold(f64::INFINITY, f64::min);
        let most = values.fold(f64::NEG_INFINITY, f64::max);
        square += (most - least) * (most - least);
    }
    square.sqrt() * SPLINE_DEVIATION
}

/// Whether the curve between `from` and `to` lies farther than `limit` from
/// the chord joining its ends.
pub fn leaves_chord<const N: usize>(
    point_at: impl Fn(f64) -> [f64; N],
    from: f64,
    to: f64,
    limit: f64,
) -> bool {
    let start = point_at(from);
    let end = point_at(to);
    let chord: [f64; N] = std::array::from_fn(|axis| end[axis] - start[axis]);
    let length = chord.iter().map(|value| value * value).sum::<f64>();
    // Quarter points too: an S lies on its chord at the middle.
    [0.25, 0.5, 0.75].into_iter().any(|unit| {
        let point = point_at(from + (to - from) * unit);
        let along = if length > 0.0 {
            let dot = (0..N)
                .map(|axis| (point[axis] - start[axis]) * chord[axis])
                .sum::<f64>();
            (dot / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let away = (0..N)
            .map(|axis| (point[axis] - start[axis] - chord[axis] * along).powi(2))
            .sum::<f64>();
        away > limit * limit
    })
}

/// Samples a parametric space curve by tangent rotation, no chord farther
/// from it than `deviation`.
pub fn sample_curve3_angle<P, T>(
    point_at: P,
    tangent_at: T,
    max_angle: f64,
    deviation: f64,
) -> Vec<[f64; 3]>
where
    P: Fn(f64) -> [f64; 3],
    T: Fn(f64) -> [f64; 3],
{
    fn refine<P, T>(
        point_at: &P,
        tangent_at: &T,
        from: f64,
        to: f64,
        max_angle: f64,
        deviation: f64,
        depth: u32,
        out: &mut Vec<[f64; 3]>,
    ) where
        P: Fn(f64) -> [f64; 3],
        T: Fn(f64) -> [f64; 3],
    {
        const MAX_DEPTH: u32 = 16;
        let directions = [0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0]
            .map(|unit| tangent_at(from + (to - from) * unit));
        let split = depth < 2
            || max_direction_angle(&directions) > max_angle
            || leaves_chord(point_at, from, to, deviation);
        if split && depth < MAX_DEPTH {
            let middle = 0.5 * (from + to);
            refine(
                point_at,
                tangent_at,
                from,
                middle,
                max_angle,
                deviation,
                depth + 1,
                out,
            );
            refine(
                point_at,
                tangent_at,
                middle,
                to,
                max_angle,
                deviation,
                depth + 1,
                out,
            );
        } else {
            out.push(point_at(to));
        }
    }

    let max_angle = angle(max_angle);
    let mut out = vec![point_at(0.0)];
    refine(
        &point_at,
        &tangent_at,
        0.0,
        1.0,
        max_angle,
        deviation,
        0,
        &mut out,
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stationary_tangents_agree_without_hiding_a_cusp() {
        assert_eq!(max_direction_angle(&[[0.0, 0.0], [0.0, 0.0]]), 0.0);
        assert_eq!(
            max_direction_angle(&[[0.0, 0.0], [1.0, 0.0]]),
            std::f64::consts::PI,
            "a stationary point beside a moving one can be a cusp and still needs refinement"
        );
    }
}
