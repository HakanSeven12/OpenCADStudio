//! One search distance: match, weigh, move, until the fit is at rest.

use rayon::prelude::*;

use super::run::*;
use super::types::*;
use crate::cloud::{Cloud, CloudIndex, Pose};
use crate::hold::{Hold, HoldRow};
use crate::math::{cholesky_solve, Mat3, Stats, Vec3};
use crate::watch::Watch;

/// What one round of the search came to.
pub(super) enum RoundResult {
    Step(RoundStep),
    NotFound(NotFound),
    Cancelled,
}

/// One round of the search, at one search distance.
pub(super) struct RoundStep {
    pub(super) matches: Vec<Match>,
    pub(super) hessian: Vec<Vec<f64>>,
    pub(super) hold: Hold,
    pub(super) pose: Pose,
    pub(super) scale: f64,
    pub(super) iteration: usize,
    /// True when the round ended because the fit had stopped moving, not
    /// because it ran out of rounds.
    pub(super) settled: bool,
    /// How far the scan moved and turned over the last half of the rounds.
    pub(super) moved: f64,
    pub(super) turned: f64,
}

/// The two ways to weigh the pairs, in the order they are used.
///
/// The cutting weights may only be used when the fit is already at rest
/// under the gentle ones. The spread is that of all the pairs together, and
/// most of those lie on the ground: while the scan is still out, the few
/// points on an end wall are far outside that spread, the cutting weights
/// drop them, and then nothing pulls the scan to the end wall any more.
pub(super) fn stages(kind: RobustKind) -> &'static [RobustKind] {
    match kind {
        RobustKind::Huber => &[RobustKind::Huber],
        RobustKind::Tukey => &[RobustKind::Huber, RobustKind::Tukey],
    }
}

/// Keep working at one search distance until the fit settles down.
#[allow(clippy::too_many_arguments)]
pub(super) fn refine_round(
    kept: &[u32],
    source: &Cloud,
    source_index: &CloudIndex,
    targets: &[PlacedScan<'_>],
    start_pose: Pose,
    start_scale: f64,
    distance: f64,
    method: Method,
    layout: Layout,
    options: &FineFitOptions,
    watch: &Watch<'_>,
) -> RoundResult {
    let mut pose = start_pose;
    let mut scale = start_scale;
    let mut last = None;
    let kinds = stages(options.robust.kind);
    let share = 1.0 / kinds.len() as f64;
    for (k, &kind) in kinds.iter().enumerate() {
        let part = watch.part(k as f64 * share, (k + 1) as f64 * share);
        match refine_stage(
            kept, source, source_index, targets, pose, scale, distance, method, layout, kind, options, &part,
        ) {
            RoundResult::Step(step) => {
                pose = step.pose;
                scale = step.scale;
                last = Some(step);
            }
            other => return other,
        }
    }
    match last {
        Some(step) => RoundResult::Step(step),
        None => RoundResult::Cancelled,
    }
}

/// Keep working with one way of weighing until the fit settles down.
#[allow(clippy::too_many_arguments)]
pub(super) fn refine_stage(
    kept: &[u32],
    source: &Cloud,
    source_index: &CloudIndex,
    targets: &[PlacedScan<'_>],
    start_pose: Pose,
    start_scale: f64,
    distance: f64,
    method: Method,
    layout: Layout,
    kind: RobustKind,
    options: &FineFitOptions,
    watch: &Watch<'_>,
) -> RoundResult {
    let mut pose = start_pose;
    let mut scale = start_scale;
    let mut half_way = start_pose;
    let mut iteration = 0;
    // The step is damped, the way Levenberg-Marquardt does it: where the
    // fit is poorly held down the plain step is huge and useless, and a
    // step that makes the fit worse is taken back and the next one damped
    // harder.
    let mut damping = DAMPING_START;
    let limits = MatchLimits {
        max_normal_angle: options.max_normal_angle,
        max_flatness: options.max_flatness,
    };
    // the pose before the last step, its cost and the damping used for it
    let mut last: Option<(Pose, f64, f64, f64)> = None;
    // The spread of the misses is held the same for the whole round, so
    // that the cost of the fit can be compared from one step to the next:
    // with a spread that moves, a fit that has got better can look worse,
    // and the step that would have made it better is thrown away.
    let mut round_spread: Option<f64> = None;
    loop {
        iteration += 1;
        if watch.stopped() {
            return RoundResult::Cancelled;
        }
        watch.at(iteration as f64 / options.max_iterations as f64);
        let matches = match_points(
            kept,
            source,
            source_index,
            source.origin(),
            targets,
            pose,
            scale,
            distance,
            method,
            layout,
            limits,
        );
        let give_up = |reason: String| {
            RoundResult::NotFound(NotFound {
                reason,
                stage: format!("search distance {distance} m"),
                overlap_share: matches.len() as f64 / kept.len() as f64,
                residual: Stats::of(&matches.iter().map(|m| m.residual).collect::<Vec<_>>()),
            })
        };
        if matches.is_empty() {
            return give_up(format!(
                "none of the points of the scan found a partner within {distance} m"
            ));
        }
        let spread = *round_spread.get_or_insert_with(|| spread_of(&matches, options));
        let weights = weights_with(&matches, options, kind, spread);
        // how bad the fit is now: the sum of the weighted squares of the
        // misses, which is what the fit is making small
        let cost: f64 = 0.5
            * matches
                .iter()
                .zip(weights.iter())
                .map(|(m, w)| w * m.residual * m.residual)
                .sum::<f64>();
        // If the last step made the fit worse it was too big: take it back
        // and damp the next one harder.
        if let Some((prev_pose, prev_scale, prev_cost, prev_damping)) = last {
            if cost > prev_cost && iteration < options.max_iterations {
                pose = prev_pose;
                scale = prev_scale;
                damping = (prev_damping * DAMPING_UP).max(DAMPING_MIN);
                last = None;
                continue;
            }
            damping = (prev_damping / DAMPING_DOWN).max(DAMPING_MIN);
        }
        let known = level_equations(layout, pose, options);
        let (hessian, gradient) = normal_equations(&matches, &weights, layout, &known);
        // Only the directions the overlap really holds are worked out. In
        // the others the scan stays where it was put: moving it there would
        // be sliding on the scatter of the normals.
        let hold = hold_of(&matches, &weights, layout, scale, &known.0, options);
        if !hold.any() {
            return give_up("the overlap does not hold the scan in any direction".to_string());
        }
        let (small, right) = hold.reduce(&hessian, &gradient);
        let (step, full) = match (
            solve_step(&small, &right, damping),
            solve_step(&small, &right, DAMPING_MIN),
        ) {
            (Some(step), Some(full)) => (hold.expand(&step), hold.expand(&full)),
            _ => return give_up("the fit could not work out how to move".to_string()),
        };
        let turn_of = |d: &[f64]| {
            if layout.free_level {
                Vec3::new(d[3], d[4], d[5])
            } else {
                Vec3::new(0.0, 0.0, d[3])
            }
        };
        let shift_step = Vec3::new(step[0], step[1], step[2]);
        let turn_step = turn_of(&step);
        if shift_step.norm() > options.max_move || turn_step.norm() > options.max_turn {
            return give_up(format!(
                "the fit tried to move {:.3} m and {:.4} rad in one step, so the start is wrong",
                shift_step.norm(),
                turn_step.norm()
            ));
        }
        let pose_before = pose;
        let scale_before = scale;
        pose.shift += shift_step;
        pose.rotation = if layout.free_level {
            Mat3::from_rotation_vector(turn_step).mul(&pose.rotation)
        } else {
            Mat3::rot_z(turn_step.z).mul(&pose.rotation)
        };
        if let Some(si) = layout.scale_at() {
            scale += step[si];
            if scale <= 0.0 {
                return give_up(
                    "the solved scale came out at zero or below, so the start is wrong".to_string(),
                );
            }
        }
        last = Some((pose_before, scale_before, cost, damping));
        // At rest means that the whole step the fit wants to take is small.
        // The damped step says nothing: after a step that was taken back it
        // is small because it is damped.
        let settled = Vec3::new(full[0], full[1], full[2]).norm() < options.min_move
            && turn_of(&full).norm() < options.min_turn;
        if 2 * iteration <= options.max_iterations {
            half_way = pose_before;
        }
        if settled || iteration >= options.max_iterations {
            return RoundResult::Step(RoundStep {
                matches,
                hessian,
                hold,
                pose,
                scale,
                iteration,
                settled,
                moved: (pose.shift - half_way.shift).norm(),
                turned: pose
                    .rotation
                    .mul(&half_way.rotation.transpose())
                    .to_rotation_vector()
                    .norm(),
            });
        }
    }
}

/// What holds the scan at this pose.
pub(super) fn hold_of(
    matches: &[Match],
    weights: &[f64],
    layout: Layout,
    scale: f64,
    known: &[Vec<f64>],
    options: &FineFitOptions,
) -> Hold {
    let rows: Vec<HoldRow> = matches
        .iter()
        .zip(weights)
        .map(|(m, &weight)| HoldRow {
            weight,
            source: move_along(layout, m.rv, scale, m.n_source),
            target: move_along(layout, m.rv, scale, m.n_target),
        })
        .collect();
    Hold::of(&rows, known, layout.count(), lever_of(matches), options.min_hold)
}

/// The typical distance of a point from its partner: half of them are closer.
pub(super) fn typical_distance(matches: &[Match]) -> f64 {
    let mut all: Vec<f64> = matches.iter().map(|m| m.distance).collect();
    if all.is_empty() {
        return 0.0;
    }
    let middle = all.len() / 2;
    *all.select_nth_unstable_by(middle, f64::total_cmp).1
}

/// The typical distance of the matched points from the scanner.
pub(super) fn lever_of(matches: &[Match]) -> f64 {
    let sum: f64 = matches.iter().map(|m| m.rv.norm2()).sum();
    (sum / matches.len().max(1) as f64).sqrt().max(1e-9)
}

/// How far a point moves along a direction for a small change of each
/// parameter of the pose.
pub(super) fn move_along(layout: Layout, rv: Vec3, scale: f64, n: Vec3) -> [f64; 7] {
    let mut out = [n.x, n.y, n.z, 0.0, 0.0, 0.0, 0.0];
    for (axis, direction) in [Vec3::X, Vec3::Y, Vec3::Z].into_iter().enumerate() {
        if !layout.free_level && axis != 2 {
            continue;
        }
        let moved = direction.cross(rv);
        let column = if layout.free_level { 3 + axis } else { 3 };
        out[column] = Vec3::new(moved.x * scale, moved.y * scale, moved.z).dot(n);
    }
    if let Some(si) = layout.scale_at() {
        out[si] = Vec3::new(rv.x, rv.y, 0.0).dot(n);
    }
    out
}

/// The turn that keeps the scan level: the heading of the turn it has,
/// with the lean taken off.
///
/// The heading is read out of the turn itself and not out of the direction
/// the up axis points. A level scan stands its up axis straight up, so that
/// direction says nothing at all about the heading: reading it there throws
/// the heading away and the fit starts from the wrong place at every heading
/// but zero.
///
/// The heading of a turn is worked out the usual way: the turn is taken as
/// a turn about the up axis, after a tip about east and a tip about north.
/// The lean of a scan then leaves the heading alone, which is what a level
/// held fit wants.
pub(super) fn heading_only(rotation: Mat3) -> Mat3 {
    let heading = rotation.m[3].atan2(rotation.m[0]);
    Mat3::rot_z(heading)
}

/// A normal of a scan in the world.
///
/// The normal turns with the turn of the scan and the plan scale takes the
/// plan part of it back out. The turn and the scale are handed in, because
/// the scan to place is being fitted: its normal must turn with the pose
/// that is being fitted and not with the pose that is stored in the cloud.
pub(super) fn normal_to_world(n_local: Vec3, rotation: Mat3, scale: f64) -> Vec3 {
    let u = rotation.mul_vec(n_local);
    Vec3::new(u.x / scale, u.y / scale, u.z).normalize()
}

/// Find the partner of every point of the thinned set.
#[allow(clippy::too_many_arguments)]
pub(super) fn match_points(
    kept: &[u32],
    source: &Cloud,
    source_index: &CloudIndex,
    source_origin: Vec3,
    targets: &[PlacedScan<'_>],
    pose: Pose,
    scale: f64,
    distance: f64,
    method: Method,
    layout: Layout,
    limits: MatchLimits,
) -> Vec<Match> {
    kept.par_iter()
        .filter_map(|&i| {
            match_point(
                i,
                source,
                source_index,
                source_origin,
                targets,
                pose,
                scale,
                distance,
                method,
                layout,
                limits,
            )
        })
        .collect()
}

/// The partner of one point, and how the miss moves with the pose.
#[allow(clippy::too_many_arguments)]
pub(super) fn match_point(
    i: u32,
    source: &Cloud,
    source_index: &CloudIndex,
    source_origin: Vec3,
    targets: &[PlacedScan<'_>],
    pose: Pose,
    scale: f64,
    distance: f64,
    method: Method,
    layout: Layout,
    limits: MatchLimits,
) -> Option<Match> {
    let p = source_index.points[i as usize];
    let v = p - source_origin;
    let rv = pose.rotation.mul_vec(v);
    let u = Vec3::new(rv.x * scale, rv.y * scale, rv.z);
    let w = pose.shift + u;
    let mut best: Option<Match> = None;
    for (ti, t) in targets.iter().enumerate() {
        let local = t.cloud.local_point(w);
        let (idx, dist) = match t.index.nearest(local, distance) {
            Some(v) => v,
            None => continue,
        };
        let q_local = t.index.points[idx as usize];
        let q_world = t.cloud.world_point(q_local);
        let n_w = match t.index.normal(idx) {
            Some(n) if n.norm() > NORMAL_MIN => {
                normal_to_world(n, t.cloud.pose().rotation, t.cloud.scale_value())
            }
            // a surface with no normal cannot be measured to
            _ => continue,
        };
        // The point on the other side must have a normal that can be
        // trusted: a point at the edge of a wall has a normal that leans
        // over, and a pair with such a normal says nothing about the pose.
        if let (Some(max), Some(f)) = (limits.max_flatness, t.index.flatness_at(idx)) {
            if (f as f64) > max {
                continue;
            }
        }
        // The normal of the scan to place turns with the pose that is being
        // fitted, not with the pose that is stored in the cloud: the cloud
        // may not know the pose at all, and the fit is the thing that is
        // being worked out.
        let n_local = match source_index.normal(i) {
            Some(n) if n.norm() > NORMAL_MIN => n,
            // a point with no normal cannot be measured to
            _ => continue,
        };
        let n_s = normal_to_world(n_local, pose.rotation, scale);
        // Which way the two normals look.
        //
        // The side of a surface is known when the scanner that saw it is
        // known: a scanner only sees the side that faces it. When the
        // scanner is not known the normal is only a line, so which way it
        // points says nothing and it may be turned either way.
        let source_side = source.scanner_known();
        let target_side = t.cloud.scanner_known();
        let angle = Some(limits.max_normal_angle);
        let (n_s, n_w, unsigned) = match (source_side, target_side) {
            (true, true) => {
                // Both sides are known: the two surfaces must look the same
                // way, which is seen below. The front of a wall is never
                // matched to its back.
                (n_s, n_w, false)
            }
            (true, false) => {
                // The side of the placed scan is only a line: turn it to
                // agree with the side that is known.
                (n_s, turn_to_agree(n_w, n_s), false)
            }
            (false, true) => {
                // The side of the scan to place is only a line: turn it to
                // agree with the side that is known.
                (turn_to_agree(n_s, n_w), n_w, false)
            }
            (false, false) => {
                // Neither side is known: the miss is measured from either
                // side of the surface, so that the answer does not depend on
                // which way the two lines happen to point.
                (turn_to_agree(n_s, n_w), n_w, true)
            }
        };
        // A line has no side, but it has a direction, and that has to agree
        // as well: the side of a beam is not its underside.
        if !looks_the_same_way(n_s, n_w, angle) {
            continue;
        }
        if best.as_ref().is_some_and(|b| dist >= b.distance) {
            continue;
        }
        // The mean of the two normals is only meaningful when both sides are
        // known: otherwise the two normals are only lines and their mean
        // depends on which way they happen to point.
        let mean = matches!(method, Method::PlaneToPlane) && source_side && target_side;
        let (mut residual, mut jac) = miss_and_step(
            layout,
            pose,
            scale,
            v,
            n_local,
            q_world,
            n_w,
            mean,
        );
        if unsigned {
            // The side of the surface is not known: the miss is measured
            // from whichever side the point is on, so that the answer does
            // not depend on which way the line points.
            let sign = if residual < 0.0 { -1.0 } else { 1.0 };
            residual *= sign;
            for value in jac.iter_mut() {
                *value *= sign;
            }
        }
        best = Some(Match {
            residual,
            jac,
            target: ti,
            distance: dist,
            rv,
            q: q_world,
            w,
            n_target: n_w,
            n_source: n_s,
        });
    }
    best
}

/// Do the two normals look the same way?
///
/// Two normals that face opposite ways are not one surface seen from two
/// sides: they are the front and the back of something, and they are never
/// matched. When the caller has typed how well the normals of the two scans
/// are known, the two normals must also agree within that angle.
pub(super) fn looks_the_same_way(a: Vec3, b: Vec3, angle: Option<f64>) -> bool {
    let dot = a.dot(b);
    if dot <= 0.0 {
        return false;
    }
    match angle {
        Some(limit) => dot >= limit.cos(),
        None => true,
    }
}

/// Turn a normal that is only a line so that it agrees with a normal whose
/// side is known.
pub(super) fn turn_to_agree(a: Vec3, b: Vec3) -> Vec3 {
    if a.dot(b) < 0.0 {
        -a
    } else {
        a
    }
}

/// The spread of the misses: how far they sit from zero.
///
/// The middle of the sizes is used as well, because when the fit has not
/// settled down yet the misses are all about the same size and the spread
/// around their middle would say there is no noise at all, which would cut
/// every pair off.
pub(super) fn spread_of(matches: &[Match], options: &FineFitOptions) -> f64 {
    if matches.is_empty() {
        return 0.0;
    }
    let mut abs: Vec<f64> = matches.iter().map(|m| m.residual.abs()).collect();
    abs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = abs[abs.len() / 2];
    let mut dev: Vec<f64> = matches.iter().map(|m| (m.residual - median).abs()).collect();
    dev.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mad = dev[dev.len() / 2];
    (1.4826 * mad).max(median).max(options.robust.min_spread)
}

/// The weight of each pair, so that things which moved do not pull, with a
/// spread that is given.
///
/// The spread is held the same for the whole round, so that the cost of the
/// fit can be compared from one round of the search to the next: with a
/// spread that moves, a fit that has got better can look worse, and the
/// step that would have made it better is thrown away.
pub(super) fn weights_with(
    matches: &[Match],
    options: &FineFitOptions,
    kind: RobustKind,
    spread: f64,
) -> Vec<f64> {
    let k = (options.robust.factor * spread).max(1e-12);
    matches
        .iter()
        .map(|m| {
            let r = m.residual.abs();
            match kind {
                RobustKind::Huber => {
                    if r <= k {
                        1.0
                    } else {
                        k / r
                    }
                }
                RobustKind::Tukey => {
                    if r < k {
                        let u = r / k;
                        (1.0 - u * u) * (1.0 - u * u)
                    } else {
                        0.0
                    }
                }
            }
        })
        .collect()
}

/// What the typed accuracy of the level adds to the equations of the fit.
/// All zeros when the level has no accuracy of its own.
pub(super) fn level_equations(layout: Layout, pose: Pose, options: &FineFitOptions) -> (Vec<Vec<f64>>, Vec<f64>) {
    let n = layout.count();
    let mut h = vec![vec![0.0f64; n]; n];
    let mut g = vec![0.0f64; n];
    if let FitLevel::WithAccuracy(sigma) = options.level {
        if n >= 6 && sigma > 0.0 {
            let up = pose.rotation.mul_vec(Vec3::Z);
            let w = 1.0 / (sigma * sigma);
            let rows = [
                ([0.0, 0.0, 0.0, 0.0, -up.z, up.y], up.x),
                ([0.0, 0.0, 0.0, up.z, 0.0, -up.x], up.y),
            ];
            for (row, r) in rows {
                for (grad, row_i) in g.iter_mut().zip(row.iter()) {
                    *grad += w * row_i * r;
                }
                for (hrow, row_i) in h.iter_mut().zip(row.iter()) {
                    for (value, row_j) in hrow.iter_mut().zip(row.iter()) {
                        *value += w * row_i * row_j;
                    }
                }
            }
        }
    }
    (h, g)
}

/// The normal equations of the fit: the information matrix and the gradient,
/// on top of what is known already.
pub(super) fn normal_equations(
    matches: &[Match],
    weights: &[f64],
    layout: Layout,
    known: &(Vec<Vec<f64>>, Vec<f64>),
) -> (Vec<Vec<f64>>, Vec<f64>) {
    debug_assert_eq!(known.1.len(), layout.count());
    let (mut h, mut g) = known.clone();
    for (m, &w) in matches.iter().zip(weights.iter()) {
        for (row, jac_i) in h.iter_mut().zip(m.jac.iter()) {
            for (value, jac_j) in row.iter_mut().zip(m.jac.iter()) {
                *value += w * jac_i * jac_j;
            }
        }
        for (grad, jac_i) in g.iter_mut().zip(m.jac.iter()) {
            *grad += w * jac_i * m.residual;
        }
    }
    (h, g)
}

/// The damping of the step, the way Levenberg-Marquardt does it. These
/// are the numbers of the method and not numbers of a survey: the step is made
/// smaller where the fit is poorly held down, and bigger again when it
/// brings the fit closer.
pub(super) const DAMPING_START: f64 = 1e-3;
pub(super) const DAMPING_UP: f64 = 5.0;
pub(super) const DAMPING_DOWN: f64 = 3.0;
pub(super) const DAMPING_MIN: f64 = 1e-12;

/// The step that makes the fit better.
///
/// The step is damped: the system that is solved is the information matrix
/// with a little of itself added to its diagonal, so that a direction the
/// fit is loose in does not give a huge useless step.
pub(super) fn solve_step(h: &[Vec<f64>], g: &[f64], damping: f64) -> Option<Vec<f64>> {
    let b: Vec<f64> = g.iter().map(|v| -v).collect();
    let n = h.len();
    let diag: Vec<f64> = (0..n).map(|i| h[i][i].max(1e-12)).collect();
    let mut lambda = damping;
    for _ in 0..16 {
        let mut m = h.to_vec();
        for i in 0..n {
            m[i][i] += lambda * diag[i];
        }
        if let Some(step) = cholesky_solve(&m, &b) {
            if step.iter().all(|v| v.is_finite()) {
                return Some(step);
            }
        }
        lambda *= 10.0;
    }
    None
}
