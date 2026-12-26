//! How well the answer is known, and that in words.

use super::round::*;
use super::types::*;
use crate::math::{sym3_eigen, Mat3, Stats, Vec3};

/// How well the pose is known.
///
/// The accuracy comes from the covariance of the fit, so that the pull of
/// the shift on the turn and of the turn on the shift is counted: the shift
/// and the turn are worked out together, and what one of them cannot explain
/// the other has to.
pub(super) fn pose_accuracies(covariance: &Option<Vec<Vec<f64>>>, layout: Layout) -> PoseAccuracy {
    let mut shift = [f64::INFINITY; 3];
    let mut turn = [0.0; 3];
    for (i, d) in [Vec3::X, Vec3::Y, Vec3::Z].iter().enumerate() {
        shift[i] = accuracy_of(covariance, 0, *d);
    }
    let single = |at: usize| match covariance {
        Some(c) if c[at][at] > 0.0 => c[at][at].sqrt(),
        _ => f64::INFINITY,
    };
    if layout.free_level {
        for (i, d) in [Vec3::X, Vec3::Y, Vec3::Z].iter().enumerate() {
            turn[i] = accuracy_of(covariance, 3, *d);
        }
    } else {
        turn[2] = single(3);
    }
    PoseAccuracy { shift, turn, scale: layout.scale_at().map(single) }
}

/// How well a shift in the given direction is known, in metres.
///
/// The block of the inverse that starts at the given place is the
/// covariance of the shift, and the direction is read out of it.
pub(super) fn accuracy_of(
    inverse: &Option<Vec<Vec<f64>>>,
    offset: usize,
    d: Vec3,
) -> f64 {
    let inv = match inverse {
        Some(inv) => inv,
        None => return f64::INFINITY,
    };
    let mut v = 0.0;
    for i in 0..3 {
        for j in 0..3 {
            v += d.component(i as u8) * inv[offset + i][offset + j] * d.component(j as u8);
        }
    }
    if v > 0.0 {
        v.sqrt()
    } else {
        f64::INFINITY
    }
}

/// The directions in which the fit is loose.
///
/// The loose directions are the eigenvectors of the covariance of the fit:
/// the direction the fit knows least about is the one the covariance is
/// largest in, and it can be any direction in plan, not only east, north
/// and up.
pub(super) fn weak_directions(
    covariance: &Option<Vec<Vec<f64>>>,
    layout: Layout,
    options: &FineFitOptions,
    matches: &[Match],
) -> Vec<WeakDirection> {
    let mut out = Vec::new();
    let (long, clear) = long_direction(matches);
    for (offset, slide, limit) in [
        (0usize, true, options.weak_slide_accuracy),
        (3usize, false, options.weak_turn_accuracy),
    ] {
        if !slide && !layout.free_level {
            continue;
        }
        let inv = match covariance {
            Some(inv) => inv,
            None => continue,
        };
        let cov = Mat3::new([
            inv[offset][0], inv[offset][1], inv[offset][2], inv[offset + 1][0], inv[offset + 1][1],
            inv[offset + 1][2], inv[offset + 2][0], inv[offset + 2][1], inv[offset + 2][2],
        ]);
        let (vals, vecs) = sym3_eigen(&cov);
        // the loosest direction first
        for i in (0..3).rev() {
            let direction = Vec3::new(vecs.m[i], vecs.m[3 + i], vecs.m[6 + i]).normalize();
            let accuracy = vals[i].max(0.0).sqrt();
            if accuracy <= limit {
                continue;
            }
            let words = if slide {
                slide_words(direction, long, clear)
            } else {
                turn_words(direction)
            };
            out.push(WeakDirection {
                slide,
                direction,
                accuracy,
                words,
            });
        }
    }
    out
}

/// The long direction of the overlap, in the world, and whether the
/// overlap really is longer one way than the other. The points that took part
/// in the fit say what shape the overlap is, so the ground beside a wall does
/// not drown the wall out.
pub(super) fn long_direction(matches: &[Match]) -> (Vec3, bool) {
    let pts: Vec<Vec3> = matches.iter().map(|m| m.q).collect();
    if pts.len() < 3 {
        return (Vec3::X, false);
    }
    let mean = crate::points_fit::mean_of(&pts);
    let mut cov = Mat3::new([0.0; 9]);
    for p in &pts {
        let d = *p - mean;
        cov = cov + Mat3::outer(d, d);
    }
    let (vals, vecs) = sym3_eigen(&cov);
    // the eigenvectors are the columns: the third one is the longest
    let v = Vec3::new(vecs.m[2], vecs.m[5], vecs.m[8]).normalize();
    // a flat ground is as long one way as the other, and then there is no long
    // direction to talk about
    let clear = vals[2] > 1.5 * vals[1].max(1e-12);
    (v, clear)
}

/// The words for a direction in plan.
pub(super) fn axis_words(d: Vec3) -> &'static str {
    let (x, y, z) = (d.x.abs(), d.y.abs(), d.z.abs());
    if z >= x && z >= y {
        "up and down"
    } else if x >= y {
        "east and west"
    } else {
        "north and south"
    }
}

/// True when the direction is one of the world axes.
pub(super) fn is_axis(d: Vec3) -> bool {
    let n = d.norm();
    n > 0.0 && (d.x.abs() > 0.9 * n || d.y.abs() > 0.9 * n || d.z.abs() > 0.9 * n)
}

/// The words for a direction that is not one of the world axes: the angle
/// from the north, counted towards the east.
pub(super) fn direction_words(d: Vec3) -> String {
    let angle = d.y.atan2(d.x).to_degrees().rem_euclid(360.0);
    format!("in a direction {angle:.0} degrees from the north, towards the east")
}

/// The words for a slide.
pub(super) fn slide_words(axis: Vec3, long: Vec3, clear: bool) -> String {
    let base = if is_axis(axis) {
        axis_words(axis).to_string()
    } else {
        direction_words(axis)
    };
    if !clear {
        return format!("the fit can slide {base}");
    }
    if axis.dot(long).abs() > 0.7 {
        format!("the fit can slide {base}, along the long direction of the overlap")
    } else {
        format!("the fit can slide {base}, across the long direction of the overlap")
    }
}

/// The words for a turn.
pub(super) fn turn_words(axis: Vec3) -> String {
    if axis.z.abs() > 0.7 {
        "the fit can turn about the vertical, the heading is not known".to_string()
    } else if is_axis(axis) {
        format!("the fit can tip about {}", axis_words(axis))
    } else {
        format!("the fit can tip {}", direction_words(axis))
    }
}

/// How each placed scan fitted.
pub(super) fn per_target_fits(
    targets: &[PlacedScan<'_>],
    matches: &[Match],
    considered: usize,
) -> Vec<TargetFit> {
    targets
        .iter()
        .enumerate()
        .map(|(ti, t)| {
            let res: Vec<f64> = matches
                .iter()
                .filter(|m| m.target == ti)
                .map(|m| m.residual)
                .collect();
            TargetFit {
                name: t.cloud.name().to_string(),
                points_used: res.len(),
                share: res.len() as f64 / considered.max(1) as f64,
                residual: Stats::of(&res),
            }
        })
        .collect()
}

/// The share of the points of the scan that are within the given
/// distance of the surface they were matched to.
pub(super) fn share_within(matches: &[Match], distance: f64, considered: usize) -> f64 {
    if matches.is_empty() || considered == 0 {
        return 0.0;
    }
    let within = matches
        .iter()
        .filter(|m| m.residual.abs() <= distance)
        .count();
    within as f64 / considered as f64
}

/// What the misses that are left still ask for.
pub(super) struct Leftover {
    /// The scale that would fit, and how well it is known.
    pub(super) scale: (f64, f64),
    /// The lean that would fit, in radians, and how well it is known.
    pub(super) lean: (f64, f64),
}

/// Ask the misses that are left for a lean and a scale.
///
/// The pairs of the last round are solved once more with everything free:
/// the shift, the turn, the lean and the scale together. The answer is not
/// used, only looked at. It has to be all of them together: a wrong scale is
/// for the most part taken up by the shift, and what is left of it in the
/// lengths of the lines of sight is no more than their noise.
///
/// The gentle weights are used here whatever the caller chose: the pairs that
/// ask loudest for a scale or a lean are the ones the cutting weights drop.
pub(super) fn leftover(end: &RoundStep, options: &FineFitOptions) -> Option<Leftover> {
    let layout = Layout { free_level: true, with_scale: true };
    let n = layout.count();
    let matches = &end.matches;
    let spread = spread_of(matches, options);
    let weights = weights_with(matches, options, RobustKind::Huber, spread);
    let mut h = vec![vec![0.0; n]; n];
    let mut g = vec![0.0; n];
    let mut squares = 0.0;
    for (m, w) in matches.iter().zip(&weights) {
        let row = move_along(layout, m.rv, end.scale, m.n_target);
        let miss = (m.w - m.q).dot(m.n_target);
        squares += w * miss * miss;
        for i in 0..n {
            for j in 0..n {
                h[i][j] += w * row[i] * row[j];
            }
            g[i] += w * row[i] * miss;
        }
    }
    let none = vec![vec![0.0; n]; n];
    let hold = hold_of(matches, &weights, layout, end.scale, &none, options);
    let (small, right) = hold.reduce(&h, &g);
    let step = hold.expand(&solve_step(&small, &right, DAMPING_MIN)?);
    let sigma = (squares / weights.iter().sum::<f64>()).sqrt().max(options.robust.min_spread);
    let c = hold.covariance(&h, sigma, options.search_start)?;
    let lean = Vec3::new(step[3], step[4], 0.0);
    let toward = if lean.norm() > 0.0 { lean.normalize() } else { Vec3::X };
    Some(Leftover {
        scale: (end.scale + step[6], c[6][6].max(0.0).sqrt()),
        lean: (lean.norm(), accuracy_of(&Some(c), 3, toward)),
    })
}

/// Is the difference big enough to matter, and clearly bigger than its own
/// accuracy?
pub(super) fn is_clear(difference: f64, accuracy: f64, limit: f64, options: &FineFitOptions) -> bool {
    difference > limit && difference > options.clear_factor * accuracy
}

/// What to say about a scan whose misses grow with the distance from the
/// scanner.
pub(super) fn growth_words(growth: bool, suggested: Option<f64>, scale: f64) -> String {
    if !growth {
        return String::new();
    }
    match suggested {
        Some(value) => format!(
            "; the misses grow with the distance from the scanner, and a scale of {value:.7} would fit them better than the scale of {scale} in use"
        ),
        None => "; the misses grow with the distance from the scanner".to_string(),
    }
}
