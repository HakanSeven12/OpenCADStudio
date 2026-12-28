//! One pair of scans: whether they overlap, and how the one lies to the
//! other by their own points.

use rayon::prelude::*;

use super::motion::{carried, Cov6, Motion, NO_COV};
use super::{AdjustOptions, Station};
use crate::cloud::{bbox, Pose};
use crate::fine_fit::{fit_watched, misfit, FineFitOptions, FineFitOutcome, FineFitResult, PlacedScan, Reason, WeakDirection};
use crate::math::Vec3;
use crate::watch::Watch;

/// How two scans lie to each other, by their own points.
#[derive(Clone, Debug)]
pub struct PairLink {
    /// The move that puts `b` onto `a`, from where both lay when it was
    /// fitted, in coordinates round the base.
    pub(super) motion: Motion,
    pub(super) covariance: Cov6,
    /// The middle of the overlap, on `b` before the move, and its size.
    pub(super) centre: Vec3,
    pub reach: f64,
    /// The root of the mean square of the misses at the best fit of the pair
    /// alone, in metres, and the share of `b` that found its partner.
    pub rms: f64,
    pub overlap_share: f64,
    /// The search distance its fit ended with.
    pub(super) within: f64,
    /// The directions the overlap does not hold.
    pub loose: Vec<WeakDirection>,
    /// At how many places the pair fits about as well. More than one: the
    /// place nearest to where it lies now was taken.
    pub places: usize,
    /// Another place fits clearly better than the one it lies at, this far
    /// away in metres.
    pub better_elsewhere: Option<f64>,
}

/// Why the pair gave no link.
#[derive(Clone, Debug, PartialEq)]
pub enum PairRefusal {
    Fit(Reason),
    /// Still moving when the rounds ran out: metres and radians.
    StillMoving { moved: f64, turned: f64 },
}

/// A pair that overlaps, and what its fit came to.
#[derive(Clone, Debug)]
pub struct PairFit {
    /// The numbers of the two scans; `b` was fitted onto `a`.
    pub a: usize,
    pub b: usize,
    /// The share of `b` that lay near `a` before the fit.
    pub near: f64,
    pub outcome: Result<Box<PairLink>, PairRefusal>,
    /// How `b` lay to `a` when it was fitted, against now.
    pub(super) from: Motion,
}

impl PairFit {
    /// The same fit, where the two scans have other numbers.
    pub fn between(self, a: usize, b: usize) -> Self {
        Self { a, b, ..self }
    }

    /// The scans overlap well and still do not fit onto each other: one of
    /// them is wrong, or lies far from its place. Too few points alone say
    /// nothing when hardly any lay near.
    pub fn should_have_fitted(&self, options: &AdjustOptions) -> bool {
        match &self.outcome {
            Ok(_) => false,
            Err(PairRefusal::Fit(Reason::TooFewWithin { .. } | Reason::NoPartner { .. } | Reason::HeldNowhere)) => {
                self.near >= options.overlaps_well
            }
            Err(_) => true,
        }
    }
}

/// The pose of a scan after a move of the world, in coordinates round `base`.
pub(super) fn moved(pose: Pose, motion: &Motion, base: Vec3) -> Pose {
    Pose { rotation: motion.turn.mul(&pose.rotation), shift: base + motion.apply(pose.shift - base) }
}

/// The shares of two scans that lie near the other one, on a sample of each.
/// None when they are nowhere near.
pub(super) fn near(a: &Station<'_>, b: &Station<'_>, b_to_a: &Motion, base: Vec3, options: &AdjustOptions) -> Option<[f64; 2]> {
    let within = options.fit.search_start;
    let place = moved(b.cloud.pose(), b_to_a, base);
    let mut there = b.cloud.clone_without_points();
    there.set_pose(place);
    let boxes = |s: &Station<'_>, at: &crate::cloud::Cloud| {
        let step = (s.index.points.len() / options.sample).max(1);
        let points: Vec<Vec3> = s.index.points.iter().step_by(step).map(|p| at.world_point(*p)).collect();
        bbox(points.iter().copied()).map(|(low, high)| (points, low, high))
    };
    let (pa, la, ha) = boxes(a, a.cloud)?;
    let (pb, lb, hb) = boxes(b, &there)?;
    let apart = |l: f64, h: f64| l > h + within;
    if (0..3).any(|k| apart(la.component(k), hb.component(k)) || apart(lb.component(k), ha.component(k))) {
        return None;
    }
    let share = |points: &[Vec3], s: &Station<'_>, at: &crate::cloud::Cloud| {
        let hit = points.par_iter().filter(|p| s.index.nearest(at.local_point(**p), within).is_some()).count();
        hit as f64 / points.len() as f64
    };
    let shares = [share(&pa, b, &there), share(&pb, a, a.cloud)];
    (shares[0].max(shares[1]) > 0.0).then_some(shares)
}

/// The covariance of a fit with all six numbers of the pose in it.
fn whole(covariance: &[Vec<f64>], free_level: bool) -> Cov6 {
    let used: &[usize] = if free_level { &[0, 1, 2, 3, 4, 5] } else { &[0, 1, 2, 5] };
    let mut out = NO_COV;
    for (i, &r) in used.iter().enumerate() {
        for (j, &c) in used.iter().enumerate() {
            out[r][c] = covariance[i][j];
        }
    }
    out
}

fn link(
    (a, b): (&Station<'_>, &Station<'_>),
    r: &FineFitResult,
    base: Vec3,
    options: &FineFitOptions,
    free_level: bool,
) -> Option<PairLink> {
    let before = b.cloud.pose();
    let turn = r.pose.rotation.mul(&before.rotation.transpose());
    let motion = Motion { turn, shift: r.pose.shift - base - turn.mul_vec(before.shift - base) };
    let placed = PlacedScan { cloud: a.cloud, index: a.index };
    let within = r.steps.last().map_or(options.search_end, |s| s.search_distance);
    let there = misfit((b.cloud, b.index), r.pose, placed, within, options)?;
    let centre = there.centre - base;
    let covariance = carried(&whole(r.covariance.as_ref()?, free_level), centre - (r.pose.shift - base));
    Some(PairLink {
        motion,
        covariance,
        centre: motion.inverse().apply(centre),
        reach: there.reach,
        rms: r.residual.rms,
        overlap_share: there.overlap_share,
        within,
        loose: r.weak_directions.clone(),
        places: 1,
        better_elsewhere: None,
    })
}

/// Fit `b` onto `a`, starting from where `b_to_a` puts it. None when the run
/// was stopped.
pub(super) fn fit_pair(
    (ka, a): (usize, &Station<'_>),
    (kb, b): (usize, &Station<'_>),
    (b_to_a, near_share): (&Motion, f64),
    base: Vec3,
    options: &AdjustOptions,
    watch: &Watch<'_>,
) -> Option<PairFit> {
    let start = moved(b.cloud.pose(), b_to_a, base);
    let free_level = options.free_level();
    let placed = [PlacedScan { cloud: a.cloud, index: a.index }];
    let mut near = options.fit.clone();
    near.scale = crate::points_fit::ScaleMode::Held(b.cloud.scale_value());
    // Once from close by; only when that finds nothing, from further off.
    let mut wide = near.clone();
    wide.search_start = options.wide_start;
    wide.search_step = options.wide_step;
    let tries = [(near, watch.part(0.0, 0.5)), (wide, watch.part(0.5, 1.0))];
    let mut refusal = PairRefusal::Fit(Reason::NeverStarted);
    for (fit_options, part) in &tries {
        let result = match fit_watched(b.cloud, b.index, &placed, start, fit_options, part) {
            FineFitOutcome::Cancelled => return None,
            FineFitOutcome::Found(r) => link((a, b), &r, base, fit_options, free_level),
            FineFitOutcome::Ambiguous(many) => link((a, b), &many.first, base, fit_options, free_level).map(|mut l| {
                l.places = many.places.len();
                l
            }),
            FineFitOutcome::NotSettled(n) => {
                refusal = PairRefusal::StillMoving { moved: n.moved, turned: n.turned };
                continue;
            }
            FineFitOutcome::NotFound(n) => {
                refusal = PairRefusal::Fit(n.reason);
                continue;
            }
        };
        if let Some(mut link) = result {
            // The fit may have left the place it started from for one that
            // fits clearly better.
            let gone = b_to_a.inverse().after(&link.motion).apart(link.centre, link.reach);
            if gone > fit_options.search_start {
                link.better_elsewhere = Some(gone);
            }
            return Some(PairFit { a: ka, b: kb, near: near_share, outcome: Ok(Box::new(link)), from: *b_to_a });
        }
        refusal = PairRefusal::Fit(Reason::HeldNowhere);
    }
    Some(PairFit { a: ka, b: kb, near: near_share, outcome: Err(refusal), from: *b_to_a })
}
