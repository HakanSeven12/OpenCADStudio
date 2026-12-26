//! One run of the search, from the longest distance to the shortest.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::compare::MakeAir;
use super::round::*;
use super::types::*;
use super::words::*;
use super::RunResult;
use super::{LastRun, Run};
use crate::cloud::{thin_indices, Cloud, CloudIndex, Pose};
use crate::math::{Stats, Vec3};
use crate::points_fit::ScaleMode;
use crate::watch::Watch;

/// The points of the scan that one step of the search uses.
pub(super) struct Picked {
    pub(super) kept: Vec<u32>,
    /// How many are left out because they have no normal.
    pub(super) without_normal: usize,
    /// How many are left out because their surroundings are not flat.
    pub(super) too_rough: usize,
}

/// Work that is the same for every run of one call of `fit`, so it is done
/// once: which points a step uses does not depend on the place that is tried.
pub(super) struct Once<'a> {
    pub(super) air: &'a MakeAir<'a>,
    pub(super) picked: RefCell<HashMap<u64, Rc<Picked>>>,
}

impl Once<'_> {
    fn picked(&self, spacing: f64, index: &CloudIndex, options: &FineFitOptions) -> Rc<Picked> {
        self.picked
            .borrow_mut()
            .entry(spacing.to_bits())
            .or_insert_with(|| Rc::new(pick_points(spacing, index, options)))
            .clone()
    }
}

/// Thin the scan and leave out the points that cannot be measured to.
pub(super) fn pick_points(spacing: f64, source_index: &CloudIndex, options: &FineFitOptions) -> Picked {
    let thinned = thin_indices(&source_index.points, spacing);
    // A point with no normal cannot be measured to, so it cannot be
    // part of the fit: it is left out and the count is said.
    let without_normal = thinned
        .iter()
        .filter(|&&i| match source_index.normal(i) {
            Some(n) => n.norm() <= NORMAL_MIN,
            None => true,
        })
        .count();
    // The points whose neighbourhood is not flat enough are left out as
    // well: at the edge of a wall the normal leans over, and a lean like
    // that pulls the fit. The count is said, so that the surveyor knows
    // the answer is made with a part of the scan.
    let too_rough = match options.max_flatness {
        Some(max) => thinned
            .iter()
            .filter(|&&i| match source_index.flatness_at(i) {
                Some(f) => (f as f64) > max,
                None => false,
            })
            .count(),
        None => 0,
    };
    let kept: Vec<u32> = thinned
        .into_iter()
        .filter(|&i| match (options.max_flatness, source_index.flatness_at(i)) {
            (Some(max), Some(f)) => (f as f64) <= max,
            _ => true,
        })
        .filter(|&i| match source_index.normal(i) {
            Some(n) => n.norm() > NORMAL_MIN,
            None => false,
        })
        .collect();
    Picked { kept, without_normal, too_rough }
}

/// One run of the search with one way of measuring.
pub(super) fn one_run(
    (source, source_index): (&Cloud, &CloudIndex),
    targets: &[PlacedScan<'_>],
    start: Pose,
    options: &FineFitOptions,
    method: Method,
    once: &Once<'_>,
    watch: &Watch<'_>,
) -> RunResult {
    let layout = Layout {
        free_level: !matches!(options.level, FitLevel::Held),
        with_scale: matches!(options.scale, ScaleMode::Solved),
    };
    let mut pose = start;
    if !layout.free_level {
        pose.rotation = heading_only(pose.rotation);
    }
    let mut scale = match options.scale {
        ScaleMode::Held(s) => s,
        ScaleMode::Solved => 1.0,
    };
    let mut steps: Vec<FitStep> = Vec::new();
    let mut distance = options.search_start;
    let all_steps = ((options.search_start - options.search_end) / options.search_step).ceil() + 1.0;
    let mut last: Option<LastRun> = None;
    let mut last_kept: Vec<u32> = Vec::new();
    let mut without_normal = 0usize;
    let mut too_rough = 0usize;
    let mut too_sparse = None;
    // the distance before the short last step, and how far apart the points
    // are
    let mut short_step = None;

    while distance >= options.search_end {
        let spacing = (options.thin_ratio * distance).max(1e-9);
        let picked = once.picked(spacing, source_index, options);
        let (kept, without_normal_at, too_rough_at) =
            (&picked.kept, picked.without_normal, picked.too_rough);
        if kept.is_empty() {
            return RunResult::NotFound(NotFound {
                reason: "the scan to place has no points left after thinning".to_string(),
                stage: format!("search distance {distance} m"),
                overlap_share: 0.0,
                residual: Stats::default(),
            });
        }
        // every step uses about twice the time of the one before
        let left = (all_steps - steps.len() as f64).max(1.0);
        let from = if steps.is_empty() { 0.0 } else { 0.5f64.powf(left) };
        let before = pose;
        let round = match refine_round(
            kept,
            source,
            source_index,
            targets,
            pose,
            scale,
            distance,
            method,
            layout,
            options,
            &watch.part(from, 0.5f64.powf(left - 1.0)),
        ) {
            RoundResult::Step(s) => s,
            RoundResult::NotFound(n) => match short_step {
                Some((from, apart)) => {
                    too_sparse = Some((from, distance, apart));
                    break;
                }
                None => return RunResult::NotFound(n),
            },
            RoundResult::Cancelled => return RunResult::Cancelled,
        };
        // The short last step only counts when it still holds enough of the
        // scan. If not, the points are too far apart for it, and the answer is
        // the one of the step before, which is judged as it always was.
        if let Some((from, apart)) = short_step {
            let held = share_within(&round.matches, options.max_miss, kept.len());
            if held < options.min_overlap_share {
                too_sparse = Some((from, distance, apart));
                break;
            }
        }
        pose = round.pose;
        scale = round.scale;
        let residual = Stats::of(&round.matches.iter().map(|m| m.residual).collect::<Vec<_>>());
        let share = round.matches.len() as f64 / kept.len() as f64;
        steps.push(FitStep {
            search_distance: distance,
            iterations: round.iteration,
            points_used: round.matches.len(),
            overlap_share: share,
            residual,
            shift_change: (pose.shift - before.shift).norm(),
            turn_change: (pose.rotation.transpose().mul(&before.rotation))
                .to_rotation_vector()
                .norm(),
            settled: round.settled,
        });
        last_kept.clone_from(kept);
        without_normal = without_normal.max(without_normal_at);
        too_rough = too_rough.max(too_rough_at);
        let apart = typical_distance(&round.matches);
        last = Some((residual, share, kept.len(), round));
        // The last step may be shorter, so that the search ends at the typed
        // distance and not at the last whole step above it.
        // The steps are added up, so the last digit of the distance can be off
        // by rounding: that is not a step above the end.
        if distance - options.search_end <= options.search_start * 1e-12 {
            break;
        }
        let next = distance - options.search_step;
        if next >= options.search_end {
            distance = next;
            continue;
        }
        let next = options.search_end;
        // Points of two scans never fall on each other: a partner is some way
        // off along the surface, however good the fit is. A reach shorter
        // than that loses the partners, not the misses.
        if apart > next {
            too_sparse = Some((distance, next, apart));
            break;
        }
        short_step = Some((distance, apart));
        distance = next;
    }

    let (residual, share, considered, end) = match last {
        Some(v) => v,
        None => {
            return RunResult::NotFound(NotFound {
                reason: "the search never started".to_string(),
                stage: "start".to_string(),
                overlap_share: 0.0,
                residual: Stats::default(),
            })
        }
    };
    let matches = &end.matches;

    // Do the misses that are left ask for another scale, or for a lean?
    let left = leftover(&end, options);
    let held_scale = matches!(options.scale, ScaleMode::Held(_));
    let suggested = left.as_ref().map(|l| l.scale).filter(|(value, accuracy)| {
        held_scale && is_clear((value - scale).abs(), *accuracy, options.grow_slope, options)
    });
    let growth = suggested.is_some();
    let suggested = suggested.map(|(value, _)| value);
    if let (FitLevel::Held, Some((lean, accuracy))) = (options.level, left.as_ref().map(|l| l.lean)) {
        if is_clear(lean, accuracy, options.max_lean, options) {
            return RunResult::NotFound(NotFound {
                reason: format!(
                    "the misses spread over {:.3} m because the scan leans against the placed scans by about {:.3} degrees, and the level is held: one of them is not level",
                    residual.spread,
                    lean.to_degrees()
                ),
                stage: "end".to_string(),
                overlap_share: share,
                residual,
            });
        }
    }

    // The average of the misses is no good: a fit that is out by as much
    // one way as the other has an average of nothing. The spread of the
    // misses is what says how good the fit is.
    if residual.spread > options.max_miss {
        return RunResult::NotFound(NotFound {
            reason: format!(
                "the misses spread over {:.3} m, which is too much for a fit{}",
                residual.spread,
                growth_words(growth, suggested, scale)
            ),
            stage: "end".to_string(),
            overlap_share: share,
            residual,
        });
    }
    // The share of the points of the scan that are within the typed
    // distance of the surface they were matched to: how much of the scan
    // the fit really holds down.
    let within = share_within(matches, options.max_miss, considered);
    if within < options.min_overlap_share {
        return RunResult::NotFound(NotFound {
            reason: format!(
                "only {:.0}% of the points are within {} m, which is not enough{}",
                within * 100.0,
                options.max_miss,
                growth_words(growth, suggested, scale)
            ),
            stage: "end".to_string(),
            overlap_share: share,
            residual,
        });
    }
    // The fit has to have stopped moving: a fit that was still moving when it
    // ran out of rounds has not found its answer, however small the misses
    // are. It gets an answer of its own.
    let reached = end.moved + end.turned * lever_of(matches);
    let unsettled =
        (!end.settled && reached > options.max_unsettled_move).then_some((end.moved, end.turned));

    // The spread of the misses, but never less than the smallest spread the
    // caller is willing to believe: with no noise at all the fit would say it
    // knows its pose to the last digit, even where it can slide along the
    // surface. It is the same number that keeps the weighting from cutting
    // everything off.
    let sigma = {
        let n = matches.len().max(1) as f64;
        let sum: f64 = matches.iter().map(|m| m.residual * m.residual).sum();
        ((sum / n).sqrt()).max(options.robust.min_spread)
    };
    let covariance = end.hold.covariance(&end.hessian, sigma, options.search_start);
    let accuracies = pose_accuracies(&covariance, layout);
    let weak = weak_directions(&covariance, layout, options, matches);
    let per_target = per_target_fits(targets, matches, considered);
    let mut notes = Vec::new();
    if !end.hold.loose().is_empty() {
        notes.push(
            "the overlap does not hold the scan in every direction: where it does not, the scan is left where the start put it"
                .to_string(),
        );
    }
    // The side of a surface is known only when the scanner that saw it is
    // known. When it is not, the normal is only a line and the answer must
    // not depend on which way the line points.
    let lines = !source.scanner_known()
        || targets.iter().any(|t| !t.cloud.scanner_known());
    if lines {
        notes.push(
            "the normals of one of the scans are only lines: the side of the surfaces is not known, and nothing in this answer depends on it"
                .to_string(),
        );
    }
    if without_normal > 0 {
        notes.push(format!(
            "{without_normal} of the points of the scan have no normal and cannot be measured to; the fit is made with the rest"
        ));
    }
    if let Some((stopped, next, apart)) = too_sparse {
        notes.push(format!(
            "the search stopped at {stopped:.3} m and did not go on to {next:.3} m: the points of the two scans are typically {apart:.3} m apart, so too few would find each other"
        ));
    }
    if too_rough > 0 {
        notes.push(format!(
            "{too_rough} of the points of the scan are left out because the place they stand in is not flat enough for the normal to be trusted"
        ));
    }
    if let (true, Some(l)) = (held_scale, &left) {
        if options.clear_factor * l.scale.1 > options.grow_slope {
            notes.push(format!(
                "the overlap is too small or too one-sided to show a wrong scale: it would have to be out by {:.6} to be seen here",
                options.clear_factor * l.scale.1
            ));
        }
    }
    if growth {
        notes.push(
            "the misses grow with the distance from the scanner: this scan may have been scaled twice"
                .to_string(),
        );
        // The scale that is named is the one that was compared with the
        // scale in use. It is named, not applied.
        if let Some(value) = suggested {
            notes.push(format!(
                "the scale is held at {scale}, but a scale of {value:.7} would fit the misses better; it has not been applied"
            ));
        }
    }
    let median_abs = {
        let mut v: Vec<f64> = matches.iter().map(|m| m.residual.abs()).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        if v.is_empty() {
            0.0
        } else {
            v[v.len() / 2]
        }
    };
    // the same pose measured both ways, so the numbers can be compared
    let p2p: Vec<f64> = matches.iter().map(|m| (m.w - m.q).dot(m.n_target)).collect();
    let pl2p: Vec<f64> = matches
        .iter()
        .map(|m| {
            let sum = m.n_source + m.n_target;
            let n = if sum.norm() < 1e-9 { m.n_target } else { sum.normalize() };
            (m.w - m.q).dot(n)
        })
        .collect();
    // The numbers of both measures are always given, whichever one was
    // taken: the surveyor wants to see the two side by side.
    let stats = Some(Stats::of(&p2p));
    let stats_planes = Some(Stats::of(&pl2p));
    RunResult::Done(Box::new(Run {
        pose,
        scale,
        scale_solved: layout.with_scale,
        method,
        steps,
        overlap_share: share,
        residual,
        median_abs,
        accuracies,
        weak,
        unsettled,
        see_through: None,
        normals_are_lines: lines,
        per_target,
        notes,
        point_to_plane: stats,
        plane_to_plane: stats_planes,
        method_reason: String::new(),
    }))
}

/// The miss of one pair, and how it moves with the pose.
///
/// The miss of the point to plane measure is measured along the normal of
/// the placed scan. That normal does not move when the pose moves, so the
/// step only has to know how the point of the scan to place moves.
///
/// The miss of the plane to plane measure is measured along the mean of the
/// two normals, and the normal of the scan to place turns with the pose
/// that is being fitted: the miss then changes when the pose turns, in a
/// way the step has to know about.
#[allow(clippy::too_many_arguments)]
pub(super) fn miss_and_step(
    layout: Layout,
    pose: Pose,
    scale: f64,
    local: Vec3,
    local_normal: Vec3,
    target: Vec3,
    target_normal: Vec3,
    mean_of_normals: bool,
) -> (f64, [f64; 7]) {
    let rv = pose.rotation.mul_vec(local);
    let u = Vec3::new(rv.x * scale, rv.y * scale, rv.z);
    let w = pose.shift + u;
    let turned = pose.rotation.mul_vec(local_normal);
    let source = Vec3::new(turned.x / scale, turned.y / scale, turned.z);
    let source_length = source.norm().max(1e-12);
    let source_normal = source / source_length;
    // The mean of the two normals, and how long it is: the change of the
    // mean when the pose turns is the change of the source normal with the
    // length of the mean taken out of it.
    let mut mean_length = 1.0;
    let n = if mean_of_normals {
        let sum = source_normal + target_normal;
        mean_length = sum.norm().max(1e-12);
        if sum.norm() < 1e-9 {
            target_normal
        } else {
            sum / mean_length
        }
    } else {
        target_normal
    };
    let mut jac = [0.0f64; 7];
    jac[0] = n.x;
    jac[1] = n.y;
    jac[2] = n.z;
    // How the miss changes when the pose turns.
    //
    // The point of the scan to place moves with the turn, and the normal of
    // the scan to place turns with it. The miss of the plane to plane
    // measure is measured along the mean of the two normals, so the change
    // of that normal is part of the change of the miss: a step that does
    // not know it points the wrong way, and the fit stops early.
    for axis in 0..3 {
        if !layout.free_level && axis != 2 {
            continue;
        }
        let direction = [Vec3::X, Vec3::Y, Vec3::Z][axis];
        let column = if layout.free_level { 3 + axis } else { 3 };
        // the plan of the point is scaled up, so the point moves that way
        let moved = direction.cross(rv);
        let moved = Vec3::new(moved.x * scale, moved.y * scale, moved.z);
        let change = if mean_of_normals {
            let turned_change = direction.cross(turned);
            let turned_change =
                Vec3::new(turned_change.x / scale, turned_change.y / scale, turned_change.z);
            let source_change = at_right_angles(source_normal, turned_change) / source_length;
            at_right_angles(n, source_change) / mean_length
        } else {
            Vec3::ZERO
        };
        jac[column] = moved.dot(n) + (w - target).dot(change);
    }
    if let Some(si) = layout.scale_at() {
        // The point moves with the scale, and so does the normal of the
        // scan to place.
        let moved = Vec3::new(rv.x, rv.y, 0.0);
        let change = if mean_of_normals {
            let turned_change = Vec3::new(
                -turned.x / (scale * scale),
                -turned.y / (scale * scale),
                0.0,
            );
            let source_change = at_right_angles(source_normal, turned_change) / source_length;
            at_right_angles(n, source_change) / mean_length
        } else {
            Vec3::ZERO
        };
        jac[si] = moved.dot(n) + (w - target).dot(change);
    }
    ((w - target).dot(n), jac)
}

/// The part of a vector that is at right angles to a direction.
pub(super) fn at_right_angles(direction: Vec3, v: Vec3) -> Vec3 {
    v - direction * direction.dot(v)
}
