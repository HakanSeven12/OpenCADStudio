//! The rough start. The surveyor picks the same corner or pole in the scan to
//! place and in a scan that is already placed, and the program fits the turn
//! and the shift from those pairs.
//!
//! The picked pairs are only for this rough start. They never go into the
//! fine fit and never count towards its quality.

use crate::cloud::Pose;
use crate::error::{AlignError, Result};
use crate::math::{
    jacobi_eigen, levenberg_marquardt, LmOptions, Mat3, Stats, Vec3,
};

/// One picked pair: the same spot in the scan to place and in the world.
#[derive(Clone, Copy, Debug)]
pub struct PointPair {
    /// The point in the scan to place, in that scan's own frame.
    pub source: Vec3,
    /// The same spot in the world.
    pub target: Vec3,
}

impl PointPair {
    pub fn new(source: Vec3, target: Vec3) -> PointPair {
        PointPair { source, target }
    }
}

/// How the scale is handled in the rough fit.
#[derive(Clone, Copy, Debug)]
pub enum ScaleMode {
    /// Held at this value: the scan is already scaled, or the surveyor typed it.
    Held(f64),
    /// Solved from the picked pairs. The solved scale is plan only.
    Solved,
}

/// How the level is handled in the rough fit.
#[derive(Clone, Copy, Debug)]
pub enum LevelMode {
    /// The scan may be turned in any way.
    Free,
    /// The scan stays level: only a shift and a heading are fitted.
    Held,
}

/// The settings of a rough fit.
#[derive(Clone, Debug)]
pub struct RoughOptions {
    /// Held at a value, or solved.
    pub scale: ScaleMode,
    /// Free or held.
    pub level: LevelMode,
    /// The heading of the scan when it is known: radians from north, about up.
    pub heading: Option<f64>,
    /// The origin of the scan to place: the point the pose shift refers to.
    pub source_origin: Vec3,
    /// The pairs the surveyor ticked off. They do not take part in the fit.
    pub excluded: Vec<usize>,
    /// How many median spreads a pair may differ from the others before it is
    /// named as the odd one out.
    pub outlier_sigma: f64,
}

/// What happened to one picked pair.
#[derive(Clone, Copy, Debug)]
pub struct PairResult {
    /// Which pair this is in the list that was handed in.
    pub index: usize,
    /// How far the fitted pose puts the source point from the picked target
    /// point, in three dimensions.
    pub miss: f64,
    /// The level part of the miss.
    pub across: f64,
    /// The height part of the miss.
    pub up: f64,
    /// False when the surveyor ticked this pair off.
    pub used: bool,
}

/// The result of a rough fit.
#[derive(Clone, Debug)]
pub struct RoughFit {
    /// Where the scan goes.
    pub pose: Pose,
    /// The scale that was used.
    pub scale: f64,
    /// True when the scale was solved from the pairs.
    pub scale_solved: bool,
    /// What happened to each pair.
    pub pairs: Vec<PairResult>,
    /// The pair that disagrees with the others, when there is one.
    pub outlier: Option<usize>,
    /// The spread of the misses of the pairs that were used.
    pub residual: Stats,
    /// True when the level was held.
    pub level_held: bool,
}

/// Fit the turn and the shift from picked pairs.
pub fn fit(pairs: &[PointPair], options: &RoughOptions) -> Result<RoughFit> {
    for (i, p) in pairs.iter().enumerate() {
        if !p.source.is_finite() || !p.target.is_finite() {
            return Err(AlignError::invalid(format!(
                "picked pair {i} has a point that is not a number"
            )));
        }
    }
    for &i in &options.excluded {
        if i >= pairs.len() {
            return Err(AlignError::invalid(format!(
                "picked pair {i} was ticked off but there is no such pair"
            )));
        }
    }
    let used: Vec<(usize, PointPair)> = pairs
        .iter()
        .enumerate()
        .filter(|(i, _)| !options.excluded.contains(i))
        .map(|(i, p)| (i, *p))
        .collect();

    let (pose, scale, scale_solved) = match options.level {
        LevelMode::Free => solve_free(&used, options)?,
        LevelMode::Held => solve_level_held(&used, options)?,
    };

    let mut results = Vec::with_capacity(pairs.len());
    let mut misses = Vec::new();
    for (i, p) in pairs.iter().enumerate() {
        let w = world_of(p.source, pose, scale, options.source_origin);
        let d = w - p.target;
        let is_used = !options.excluded.contains(&i);
        if is_used {
            misses.push(d.norm());
        }
        results.push(PairResult {
            index: i,
            miss: d.norm(),
            across: Vec3::new(d.x, d.y, 0.0).norm(),
            up: d.z,
            used: is_used,
        });
    }

    let outlier = if pairs.len() >= 4 {
        name_outlier(&misses, options.outlier_sigma, &results)
    } else {
        None
    };

    Ok(RoughFit {
        pose,
        scale,
        scale_solved,
        pairs: results,
        outlier,
        residual: Stats::of(&misses),
        level_held: matches!(options.level, LevelMode::Held),
    })
}

/// The world place of a point of the scan, with the scale applied on plan:
/// the point is turned first, then east and north are scaled, then the shift
/// is added. This is the same rule the cloud uses to place a scan.
fn world_of(p: Vec3, pose: Pose, scale: f64, origin: Vec3) -> Vec3 {
    let v = p - origin;
    let r = pose.rotation.mul_vec(v);
    pose.shift + Vec3::new(r.x * scale, r.y * scale, r.z)
}

/// Turn and shift with a free level.
fn solve_free(
    used: &[(usize, PointPair)],
    options: &RoughOptions,
) -> Result<(Pose, f64, bool)> {
    if used.len() < 3 {
        return Err(AlignError::not_enough(
            "a rough fit with a free level needs at least three picked pairs",
            3,
            used.len(),
        ));
    }
    let v: Vec<Vec3> = used.iter().map(|(_, p)| p.source - options.source_origin).collect();
    let b: Vec<Vec3> = used.iter().map(|(_, p)| p.target).collect();
    check_spread_3d(&v)?;

    let s0 = match options.scale {
        ScaleMode::Held(s) => s,
        ScaleMode::Solved => 1.0,
    };
    // the rigid fit is the start for the least squares
    let scaled: Vec<Vec3> = v
        .iter()
        .map(|x| Vec3::new(x.x * s0, x.y * s0, x.z))
        .collect();
    let (rotation, shift) = absolute_orientation(&scaled, &b)?;
    let w = rotation.to_rotation_vector();
    let solved = matches!(options.scale, ScaleMode::Solved);
    let mut start = vec![w.x, w.y, w.z, shift.x, shift.y, shift.z];
    if solved {
        start.push(1.0);
    }
    let f = |x: &[f64]| -> Vec<f64> {
        let rot = Mat3::from_rotation_vector(Vec3::new(x[0], x[1], x[2]));
        let t = Vec3::new(x[3], x[4], x[5]);
        let s = if solved { x[6] } else { s0 };
        let mut res = Vec::with_capacity(v.len() * 3);
        for (vi, bi) in v.iter().zip(b.iter()) {
            let r = rot.mul_vec(*vi);
            let w = t + Vec3::new(r.x * s, r.y * s, r.z);
            let d = w - *bi;
            res.push(d.x);
            res.push(d.y);
            res.push(d.z);
        }
        res
    };
    let outcome = levenberg_marquardt(f, &start, &LmOptions::default());
    let x = outcome.params;
    let rotation = Mat3::from_rotation_vector(Vec3::new(x[0], x[1], x[2]));
    let shift = Vec3::new(x[3], x[4], x[5]);
    let scale = if solved { x[6] } else { s0 };
    Ok((Pose { rotation, shift }, scale, solved))
}

/// Turn and shift with the level held: only a heading and a shift.
fn solve_level_held(
    used: &[(usize, PointPair)],
    options: &RoughOptions,
) -> Result<(Pose, f64, bool)> {
    let need = if options.heading.is_some() { 1 } else { 2 };
    if used.len() < need {
        return Err(AlignError::not_enough(
            "a rough fit with the level held needs one picked pair and a heading, or two picked pairs",
            need,
            used.len(),
        ));
    }
    let v: Vec<Vec3> = used.iter().map(|(_, p)| p.source - options.source_origin).collect();
    let b: Vec<Vec3> = used.iter().map(|(_, p)| p.target).collect();
    if used.len() == 1 {
        // the heading is known: the pair gives the shift exactly
        let heading = options.heading.expect("a heading was asked for");
        let rotation = Mat3::rot_z(heading);
        let scale = match options.scale {
            ScaleMode::Held(s) => s,
            ScaleMode::Solved => 1.0,
        };
        let r = rotation.mul_vec(v[0]);
        let shift = b[0] - Vec3::new(r.x * scale, r.y * scale, r.z);
        return Ok((Pose { rotation, shift }, scale, false));
    }
    check_spread_plan(&v)?;

    let heading0 = match options.heading {
        Some(h) => h,
        None => heading_from_pairs(&v, &b),
    };
    let s0 = match options.scale {
        ScaleMode::Held(s) => s,
        ScaleMode::Solved => 1.0,
    };
    let mean_v = mean_of(&v);
    let mean_b = mean_of(&b);
    let shift0 = mean_b - Mat3::rot_z(heading0).mul_vec(Vec3::new(mean_v.x * s0, mean_v.y * s0, mean_v.z));

    let solved = matches!(options.scale, ScaleMode::Solved);
    let mut start = vec![heading0, shift0.x, shift0.y, shift0.z];
    if solved {
        start.push(1.0);
    }
    let f = |x: &[f64]| -> Vec<f64> {
        let rot = Mat3::rot_z(x[0]);
        let t = Vec3::new(x[1], x[2], x[3]);
        let s = if solved { x[4] } else { s0 };
        let mut res = Vec::with_capacity(v.len() * 3);
        for (vi, bi) in v.iter().zip(b.iter()) {
            let r = rot.mul_vec(*vi);
            let w = t + Vec3::new(r.x * s, r.y * s, r.z);
            let d = w - *bi;
            res.push(d.x);
            res.push(d.y);
            res.push(d.z);
        }
        res
    };
    let outcome = levenberg_marquardt(f, &start, &LmOptions::default());
    let x = outcome.params;
    let rotation = Mat3::rot_z(x[0]);
    let shift = Vec3::new(x[1], x[2], x[3]);
    let scale = if solved { x[4] } else { s0 };
    Ok((Pose { rotation, shift }, scale, solved))
}
/// The turn and the shift that bring one set of points onto another, in the
/// least squares sense. The rotation is found from the biggest eigenvector of
/// the matrix that Horn's method gives.
pub fn absolute_orientation(src: &[Vec3], dst: &[Vec3]) -> Result<(Mat3, Vec3)> {
    if src.len() != dst.len() || src.len() < 3 {
        return Err(AlignError::not_enough(
            "a turn and shift needs at least three points on each side",
            3,
            src.len(),
        ));
    }
    let cs = mean_of(src);
    let cd = mean_of(dst);
    let mut m = Mat3::new([0.0; 9]);
    for (a, b) in src.iter().zip(dst.iter()) {
        let x = *a - cs;
        let y = *b - cd;
        m = m + Mat3::outer(x, y);
    }
    let rotation = rotation_from_horn(&m);
    let shift = cd - rotation.mul_vec(cs);
    Ok((rotation, shift))
}

/// The rotation that best brings the two sets together, from the matrix of
/// the sums of the products.
fn rotation_from_horn(m: &Mat3) -> Mat3 {
    let sxx = m.m[0];
    let sxy = m.m[1];
    let sxz = m.m[2];
    let syx = m.m[3];
    let syy = m.m[4];
    let syz = m.m[5];
    let szx = m.m[6];
    let szy = m.m[7];
    let szz = m.m[8];
    let n = vec![
        vec![
            sxx + syy + szz,
            syz - szy,
            szx - sxz,
            sxy - syx,
        ],
        vec![
            syz - szy,
            sxx - syy - szz,
            sxy + syx,
            szx + sxz,
        ],
        vec![
            szx - sxz,
            sxy + syx,
            -sxx + syy - szz,
            syz + szy,
        ],
        vec![
            sxy - syx,
            szx + sxz,
            syz + szy,
            -sxx - syy + szz,
        ],
    ];
    let (vals, vecs) = jacobi_eigen(&n);
    let best = vals
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(i, _)| i)
        .unwrap_or(3);
    let q = (
        vecs[0][best],
        vecs[1][best],
        vecs[2][best],
        vecs[3][best],
    );
    let (w, x, y, z) = q;
    Mat3::from_rows(
        [
            w * w + x * x - y * y - z * z,
            2.0 * (x * y - w * z),
            2.0 * (x * z + w * y),
        ],
        [
            2.0 * (x * y + w * z),
            w * w - x * x + y * y - z * z,
            2.0 * (y * z - w * x),
        ],
        [
            2.0 * (x * z - w * y),
            2.0 * (y * z + w * x),
            w * w - x * x - y * y + z * z,
        ],
    )
}

/// The middle of a set of points.
pub fn mean_of(points: &[Vec3]) -> Vec3 {
    if points.is_empty() {
        return Vec3::ZERO;
    }
    let mut sum = Vec3::ZERO;
    for p in points {
        sum += *p;
    }
    sum / (points.len() as f64)
}

/// The standard spread of the points in their own frame: the square roots of
/// the eigenvalues of the spread, smallest first.
fn spread_3d(points: &[Vec3]) -> [f64; 3] {
    let mean = mean_of(points);
    let mut cov = Mat3::new([0.0; 9]);
    for p in points {
        let d = *p - mean;
        cov = cov + Mat3::outer(d, d);
    }
    let (vals, _vecs) = crate::math::sym3_eigen(&cov);
    [vals[0].abs().sqrt(), vals[1].abs().sqrt(), vals[2].abs().sqrt()]
}

/// The standard spread of the points in plan only.
fn spread_plan(points: &[Vec3]) -> [f64; 2] {
    let mean = mean_of(points);
    let mut sxx = 0.0;
    let mut sxy = 0.0;
    let mut syy = 0.0;
    for p in points {
        let dx = p.x - mean.x;
        let dy = p.y - mean.y;
        sxx += dx * dx;
        sxy += dx * dy;
        syy += dy * dy;
    }
    let tr = sxx + syy;
    let det = sxx * syy - sxy * sxy;
    let disc = (tr * tr / 4.0 - det).max(0.0).sqrt();
    let l1 = (tr / 2.0 + disc).max(0.0);
    let l2 = (tr / 2.0 - disc).max(0.0);
    [l2.sqrt(), l1.sqrt()]
}

/// The picked points must not be in a line and must not be all on one spot.
fn check_spread_3d(points: &[Vec3]) -> Result<()> {
    let s = spread_3d(points);
    let biggest = s[2].max(s[1]);
    if biggest <= 0.0 {
        return Err(AlignError::degenerate(
            "the picked points are all on one spot, so the turn cannot be worked out",
        ));
    }
    // the spread over the second axis is the one that says whether the points
    // are in a line: three points always lie in a plane, that is not a problem
    if s[1] <= biggest * 1e-9 {
        return Err(AlignError::degenerate(
            "the picked points are in a line, so the turn cannot be worked out",
        ));
    }
    Ok(())
}

/// The picked points must not be in a line in plan, or the heading is lost.
fn check_spread_plan(points: &[Vec3]) -> Result<()> {
    let s = spread_plan(points);
    let biggest = s[1];
    if biggest <= 0.0 {
        return Err(AlignError::degenerate(
            "the picked points are all on one spot, so the heading cannot be worked out",
        ));
    }
    // two picks always lie on a line and still give the heading; three or more
    // in a line in plan do not
    if points.len() > 2 && s[0] <= biggest * 1e-9 {
        return Err(AlignError::degenerate(
            "the picked points are in a line in plan, so the heading cannot be worked out",
        ));
    }
    Ok(())
}

/// The heading that brings the direction between two picked points onto the
/// direction between the same two points in the world.
fn heading_from_pairs(v: &[Vec3], b: &[Vec3]) -> f64 {
    if v.len() < 2 {
        return 0.0;
    }
    let a = v[1] - v[0];
    let c = b[1] - b[0];
    let head_a = a.y.atan2(a.x);
    let head_c = c.y.atan2(c.x);
    head_c - head_a
}

/// Name the pair that disagrees with the others.
fn name_outlier(misses: &[f64], sigma: f64, results: &[PairResult]) -> Option<usize> {
    if misses.len() < 4 {
        return None;
    }
    let sorted: Vec<f64> = {
        let mut v = misses.to_vec();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        v
    };
    let mid = sorted.len() / 2;
    let median = if sorted.len().is_multiple_of(2) {
        (sorted[mid - 1] + sorted[mid]) * 0.5
    } else {
        sorted[mid]
    };
    let mut deviations: Vec<f64> = misses.iter().map(|m| (m - median).abs()).collect();
    deviations.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mad = deviations[deviations.len() / 2];
    let scale = (1.4826 * mad).max(1e-12);
    let mut worst = 0usize;
    let mut worst_z = 0.0;
    for (i, m) in misses.iter().enumerate() {
        let z = (m - median).abs() / scale;
        if z > worst_z {
            worst_z = z;
            worst = i;
        }
    }
    if worst_z > sigma {
        results.get(worst).map(|r| r.index)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Mat3;

    fn options(origin: Vec3) -> RoughOptions {
        RoughOptions {
            scale: ScaleMode::Held(1.0),
            level: LevelMode::Free,
            heading: None,
            source_origin: origin,
            excluded: Vec::new(),
            outlier_sigma: 3.0,
        }
    }

    fn truth_pose() -> Pose {
        Pose {
            rotation: Mat3::rot_z(0.7),
            shift: Vec3::new(500_000.0, 6_900_000.0, 12.0),
        }
    }

    /// How far apart two turns are, in radians.
    fn angle_between(a: Mat3, b: Mat3) -> f64 {
        a.transpose().mul(&b).to_rotation_vector().norm()
    }

    fn source_points() -> Vec<Vec3> {
        vec![
            Vec3::new(10.0, 0.0, 0.0),
            Vec3::new(0.0, 12.0, 1.0),
            Vec3::new(4.0, -9.0, 2.5),
            Vec3::new(-6.0, 3.0, -1.0),
        ]
    }

    fn pairs_for(pose: Pose, origin: Vec3, scale: f64) -> Vec<PointPair> {
        source_points()
            .into_iter()
            .map(|p| {
                let r = pose.rotation.mul_vec(p - origin);
                let w = pose.shift + Vec3::new(r.x * scale, r.y * scale, r.z);
                PointPair::new(p, w)
            })
            .collect()
    }

    #[test]
    fn three_good_pairs_give_the_pose_back() {
        let origin = Vec3::new(1.0, 2.0, 3.0);
        let truth = truth_pose();
        let pairs = pairs_for(truth, origin, 1.0);
        let fit = fit(&pairs, &options(origin)).expect("the fit should work");
        let angle = angle_between(fit.pose.rotation, truth.rotation);
        assert!(angle < 1e-9, "the turn is off by {angle} rad");
        assert!((fit.pose.shift - truth.shift).norm() < 1e-6);
        assert_eq!(fit.pairs.len(), 4);
        assert!(fit.pairs.iter().all(|p| p.miss < 1e-6));
    }

    #[test]
    fn picks_wrong_by_half_a_metre_still_land_close() {
        let origin = Vec3::new(1.0, 2.0, 3.0);
        let truth = truth_pose();
        let mut pairs = pairs_for(truth, origin, 1.0);
        // each pick is wrong by a different amount and in a different direction
        let dirs = [
            Vec3::new(0.6, 0.8, 0.0),
            Vec3::new(-0.8, 0.6, 0.0),
            Vec3::new(0.0, -1.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
        ];
        for (i, p) in pairs.iter_mut().enumerate() {
            let d = 0.1 * (i as f64 + 1.0);
            p.target += dirs[i] * d;
        }
        let fit = fit(&pairs, &options(origin)).expect("the fit should work");
        assert!((fit.pose.shift - truth.shift).norm() < 0.35);
        assert!(fit.residual.mean > 0.1, "the misses should show the picks were rough");
    }

    #[test]
    fn the_pair_that_disagrees_is_named() {
        let origin = Vec3::new(1.0, 2.0, 3.0);
        let truth = truth_pose();
        let mut pairs = pairs_for(truth, origin, 1.0);
        pairs[2].target += Vec3::new(3.0, 0.0, 0.0);
        let fit = fit(&pairs, &options(origin)).expect("the fit should work");
        assert_eq!(fit.outlier, Some(2));
    }

    #[test]
    fn a_ticked_off_pair_is_not_used() {
        let origin = Vec3::new(1.0, 2.0, 3.0);
        let truth = truth_pose();
        let mut pairs = pairs_for(truth, origin, 1.0);
        pairs[2].target += Vec3::new(3.0, 0.0, 0.0);
        let mut opt = options(origin);
        opt.excluded = vec![2];
        let fit = fit(&pairs, &opt).expect("the fit should work");
        assert!(!fit.pairs[2].used);
        assert_eq!(fit.outlier, None);
        let angle = angle_between(fit.pose.rotation, truth.rotation);
        assert!(angle < 1e-9, "the turn should be right again");
    }

    #[test]
    fn points_in_a_line_are_refused_in_plain_words() {
        let origin = Vec3::ZERO;
        let pairs = vec![
            PointPair::new(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0)),
            PointPair::new(Vec3::new(5.0, 0.0, 0.0), Vec3::new(5.0, 0.0, 0.0)),
            PointPair::new(Vec3::new(10.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 0.0)),
        ];
        let err = fit(&pairs, &options(origin)).expect_err("should refuse");
        assert!(err.message.contains("line"), "{}", err.message);
    }

    #[test]
    fn points_all_on_one_spot_are_refused_in_plain_words() {
        let origin = Vec3::ZERO;
        let pairs = vec![
            PointPair::new(Vec3::new(1.0, 1.0, 1.0), Vec3::new(0.0, 0.0, 0.0)),
            PointPair::new(Vec3::new(1.0, 1.0, 1.0), Vec3::new(1.0, 0.0, 0.0)),
            PointPair::new(Vec3::new(1.0, 1.0, 1.0), Vec3::new(0.0, 1.0, 0.0)),
        ];
        let err = fit(&pairs, &options(origin)).expect_err("should refuse");
        assert!(err.message.contains("one spot"), "{}", err.message);
    }

    #[test]
    fn too_few_pairs_are_refused_in_plain_words() {
        let origin = Vec3::ZERO;
        let pairs = vec![PointPair::new(Vec3::new(0.0, 0.0, 0.0), Vec3::ZERO)];
        let err = fit(&pairs, &options(origin)).expect_err("should refuse");
        assert!(err.message.contains("at least three"), "{}", err.message);
    }

    #[test]
    fn one_pair_and_a_heading_gives_the_shift() {
        let origin = Vec3::ZERO;
        let truth = truth_pose();
        let pairs = pairs_for(truth, origin, 1.0);
        let mut opt = options(origin);
        opt.level = LevelMode::Held;
        opt.heading = Some(0.7);
        let fit = fit(&pairs[..1], &opt).expect("the fit should work");
        assert!((fit.pose.shift - truth.shift).norm() < 1e-9);
        assert!(fit.level_held);
    }

    #[test]
    fn two_pairs_give_the_heading_when_the_level_is_held() {
        let origin = Vec3::ZERO;
        let truth = truth_pose();
        let pairs = pairs_for(truth, origin, 1.0);
        let mut opt = options(origin);
        opt.level = LevelMode::Held;
        let fit = fit(&pairs[..2], &opt).expect("the fit should work");
        let angle = angle_between(fit.pose.rotation, truth.rotation);
        assert!(angle < 1e-6, "the heading is off by {angle}");
    }

    #[test]
    fn a_solved_scale_is_plan_only() {
        let origin = Vec3::new(1.0, 2.0, 3.0);
        let truth = truth_pose();
        let scale = 0.9996;
        let pairs = pairs_for(truth, origin, scale);
        let mut opt = options(origin);
        opt.scale = ScaleMode::Solved;
        let fit = fit(&pairs, &opt).expect("the fit should work");
        assert!(fit.scale_solved);
        assert!((fit.scale - scale).abs() < 1e-7, "solved scale was {}", fit.scale);
        // the heights are not scaled: the pose puts a point back at its own height
        let p = source_points()[0];
        let r = fit.pose.rotation.mul_vec(p - origin);
        let w = fit.pose.shift + Vec3::new(r.x * fit.scale, r.y * fit.scale, r.z);
        let truth_w = pairs[0].target;
        assert!((w.z - truth_w.z).abs() < 1e-6, "heights must not be scaled");
        assert!((w.x - truth_w.x).abs() < 1e-4);
    }

    #[test]
    fn a_held_scale_leaves_the_heights_alone() {
        let origin = Vec3::new(1.0, 2.0, 3.0);
        let truth = truth_pose();
        let scale = 0.9996;
        let pairs = pairs_for(truth, origin, scale);
        let mut opt = options(origin);
        opt.scale = ScaleMode::Held(scale);
        let fit = fit(&pairs, &opt).expect("the fit should work");
        assert!(!fit.scale_solved);
        assert!((fit.scale - scale).abs() < 1e-12);
        // every height difference is exactly what it was
        for (p, pair) in source_points().iter().zip(pairs.iter()) {
            let r = fit.pose.rotation.mul_vec(*p - origin);
            let w = fit.pose.shift + Vec3::new(r.x * fit.scale, r.y * fit.scale, r.z);
            assert!((w.z - pair.target.z).abs() < 1e-6);
        }
    }

    #[test]
    fn the_pairs_never_go_into_the_fine_fit() {
        // the rough fit has no way to hand its pairs on: they are not in the result
        // beyond the report of what happened to each of them.
        let origin = Vec3::ZERO;
        let truth = truth_pose();
        let pairs = pairs_for(truth, origin, 1.0);
        let fit = fit(&pairs, &options(origin)).expect("the fit should work");
        assert_eq!(fit.pairs.len(), pairs.len());
    }
}
