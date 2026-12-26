//! The fine fit: from the rough pose to the best fit of the overlap.
//!
//! The scan to place is fitted against one or more scans that are already
//! placed. The search distance starts at a typed distance and shrinks in
//! steps, so a rough start of a metre or two can still find its way in.
//!
//! Two ways of measuring are possible: the distance from a point to a plane,
//! or the distance from a plane to a plane. The caller picks one, or lets both
//! run and takes the better one.
//!
//! A start that is wrong must end in "not found". The program never says it
//! has found the answer when it has not.

mod compare;
mod round;
mod run;
#[cfg(test)]
mod tests;
mod types;
mod words;

use std::cell::{OnceCell, RefCell};

use crate::cloud::{Cloud, CloudIndex, Pose};
use crate::math::{Stats, Vec3};
use crate::see_through::{Air, Looks, SeeThrough};
use crate::watch::Watch;

use compare::{compare_places, MakeAir};
use round::RoundStep;
use run::{one_run, Once};
pub use types::*;

/// What the last round of the search left behind.
type LastRun = (Stats, f64, usize, RoundStep);

/// What one run of the search came to.
enum RunResult {
    Done(Box<Run>),
    NotFound(NotFound),
    Cancelled,
}

/// The numbers of one run of the search.
struct Run {
    pose: Pose,
    scale: f64,
    scale_solved: bool,
    method: Method,
    steps: Vec<FitStep>,
    overlap_share: f64,
    residual: Stats,
    median_abs: f64,
    accuracies: PoseAccuracy,
    weak: Vec<WeakDirection>,
    /// How far it was still moving, when it did not come to rest.
    unsettled: Option<(f64, f64)>,
    see_through: Option<SeeThrough>,
    normals_are_lines: bool,
    per_target: Vec<TargetFit>,
    notes: Vec<String>,
    point_to_plane: Option<Stats>,
    plane_to_plane: Option<Stats>,
    method_reason: String,
}

/// Fit the scan to place against the scans that are already placed.
///
/// When the caller asks for it, other places where the scan could fit are
/// fitted as well and compared: see `OtherPositionsOptions`.
pub fn fit(
    source: &Cloud,
    source_index: &CloudIndex,
    targets: &[PlacedScan<'_>],
    start: Pose,
    options: &FineFitOptions,
) -> FineFitOutcome {
    fit_watched(source, source_index, targets, start, options, &Watch::never())
}

/// [`fit`], with progress and Cancel: `Cancelled` when the user stopped it.
pub fn fit_watched(
    source: &Cloud,
    source_index: &CloudIndex,
    targets: &[PlacedScan<'_>],
    start: Pose,
    options: &FineFitOptions,
    watch: &Watch<'_>,
) -> FineFitOutcome {
    // made when the first fit is good enough to be judged, and then kept: with
    // millions of points it takes longer than the fit
    let made = OnceCell::new();
    let air = || {
        made.get_or_init(|| {
            options.see_through.and_then(|limits| {
                let placed: Vec<(&Cloud, &[Vec3])> =
                    targets.iter().map(|t| (t.cloud, t.index.points.as_slice())).collect();
                Air::new((source, &source_index.points), &placed, limits)
            })
        })
        .as_ref()
    };
    let once = Once { air: &air, picked: RefCell::default() };
    // the first fit runs both ways of measuring, the other places one each
    let first_part = if options.other_positions.is_some() { watch.part(0.0, 0.3) } else { *watch };
    let first = fit_from((source, source_index), targets, start, options, &once, &first_part);
    let out = match (first, &options.other_positions) {
        (FineFitOutcome::Found(first), Some(compare)) => {
            compare_places((source, source_index), targets, (start, first), options, compare, &once, &watch.part(0.3, 1.0))
        }
        (other, _) => other,
    };
    if watch.stopped() {
        return FineFitOutcome::Cancelled;
    }
    watch.at(1.0);
    out
}

/// The fit from one start, with all its checks.
fn fit_from(
    (source, source_index): (&Cloud, &CloudIndex),
    targets: &[PlacedScan<'_>],
    start: Pose,
    options: &FineFitOptions,
    once: &Once<'_>,
    watch: &Watch<'_>,
) -> FineFitOutcome {
    if source.is_empty() {
        return not_found("the scan to place has no points", "start");
    }
    if targets.is_empty() {
        return not_found("there is no placed scan to fit against", "start");
    }
    if source_index.points.is_empty() {
        return not_found("the scan to place has no points in its index", "start");
    }
    if source_index.normals.is_none() {
        return not_found(
            "the scan to place has no normals, so the miss cannot be measured",
            "start",
        );
    }
    for t in targets {
        if t.index.normals.is_none() {
            return not_found(
                &format!(
                    "the placed scan '{}' has no normals, so the miss cannot be measured",
                    t.cloud.name()
                ),
                "start",
            );
        }
    }
    let finish = |run: RunResult, reason: Option<String>| {
        if watch.stopped() {
            return FineFitOutcome::Cancelled;
        }
        finish(check_the_air(run, source, targets, options, once.air), reason)
    };
    let run = |method, watch: &Watch<'_>| one_run((source, source_index), targets, start, options, method, once, watch);
    match options.method {
        MethodChoice::PointToPlane => finish(run(Method::PointToPlane, watch), None),
        MethodChoice::PlaneToPlane => finish(run(Method::PlaneToPlane, watch), None),
        MethodChoice::Auto => {
            let first = run(Method::PointToPlane, &watch.part(0.0, 0.5));
            let second = run(Method::PlaneToPlane, &watch.part(0.5, 1.0));
            match (first, second) {
                (RunResult::Done(a), RunResult::Done(b)) => {
                    let a_med = a.median_abs;
                    let b_med = b.median_abs;
                    let (chosen, reason) = if a.unsettled.is_none() && b.unsettled.is_some() {
                        (a, "the plane to plane measure did not come to rest".to_string())
                    } else if b.unsettled.is_none() && a.unsettled.is_some() {
                        (b, "the point to plane measure did not come to rest".to_string())
                    } else if b_med < a_med {
                        (b, format!("the plane to plane measure missed less ({} against {})", show(b_med), show(a_med)))
                    } else {
                        (a, format!("the point to plane measure missed less ({} against {})", show(a_med), show(b_med)))
                    };
                    finish(RunResult::Done(chosen), Some(reason))
                }
                (RunResult::Done(a), RunResult::NotFound(n)) => {
                    finish(RunResult::Done(a), Some("the plane to plane measure did not find the answer".to_string()))
                        .with_note(n.reason)
                }
                (RunResult::NotFound(n), RunResult::Done(b)) => {
                    finish(RunResult::Done(b), Some("the point to plane measure did not find the answer".to_string()))
                        .with_note(n.reason)
                }
                (RunResult::NotFound(n), RunResult::NotFound(_)) => FineFitOutcome::NotFound(n),
                (RunResult::Cancelled, _) | (_, RunResult::Cancelled) => FineFitOutcome::Cancelled,
            }
        }
    }
}

/// Do the scans stand in air the other scanner looked through?
///
/// A fit can match wall to wall everywhere and still be wrong: a room turned
/// half round does. What gives it away is what has no partner, the cupboard
/// that now stands where the other scanner looked straight at the wall.
fn check_the_air(
    run: RunResult,
    source: &Cloud,
    targets: &[PlacedScan<'_>],
    options: &FineFitOptions,
    air: &MakeAir<'_>,
) -> RunResult {
    let (mut run, limits) = match (run, &options.see_through) {
        (RunResult::Done(run), Some(limits)) => (run, limits),
        (other, _) => return other,
    };
    let Some(air) = air() else {
        run.notes.push(
            "the place of a scanner is not known, so it cannot be checked whether the scans stand in air the other scanner looked through"
                .to_string(),
        );
        return RunResult::Done(run);
    };
    let total = look_at(air, source, targets, run.pose, run.scale).total();
    run.see_through = Some(total);
    if run.unsettled.is_none() && total.share() > limits.max_share {
        return RunResult::NotFound(NotFound {
            reason: format!(
                "{:.1}% of what one scanner measured stands in air the other scanner looked through, so the scan is in the wrong place or many things have moved",
                total.share() * 100.0
            ),
            stage: "end".to_string(),
            overlap_share: run.overlap_share,
            residual: run.residual,
        });
    }
    if total.in_the_air > 0 {
        run.notes.push(format!(
            "{:.1}% of what one scanner measured stands in air the other scanner looked through: something moved between the scans, or the scan is in the wrong place",
            total.share() * 100.0
        ));
    }
    RunResult::Done(run)
}

/// Judge the air with the scan put at this pose.
fn look_at(air: &Air, source: &Cloud, targets: &[PlacedScan<'_>], pose: Pose, scale: f64) -> Looks {
    let mut placed = source.clone_without_points();
    placed.set_pose(pose);
    placed.set_scale_value(scale);
    air.look(&placed, &targets.iter().map(|t| t.cloud).collect::<Vec<_>>())
}

/// Put the numbers into the outcome the caller sees.
fn finish(run: RunResult, reason: Option<String>) -> FineFitOutcome {
    match run {
        RunResult::Done(mut r) => {
            if let Some(reason) = reason {
                r.method_reason = reason;
            }
            let result = FineFitResult {
                pose: r.pose,
                scale: r.scale,
                scale_solved: r.scale_solved,
                method: r.method,
                method_reason: r.method_reason,
                steps: r.steps,
                overlap_share: r.overlap_share,
                residual: r.residual,
                point_to_plane: r.point_to_plane,
                plane_to_plane: r.plane_to_plane,
                accuracies: r.accuracies,
                weak_directions: r.weak,
                normals_are_lines: r.normals_are_lines,
                see_through: r.see_through,
                others: Vec::new(),
                per_target: r.per_target,
                notes: r.notes,
            };
            match r.unsettled {
                Some((moved, turned)) => FineFitOutcome::NotSettled(NotSettled {
                    reason: format!(
                        "the fit was still moving when it ran out of rounds: it moved {moved:.4} m and turned {:.4} degrees over the last half of them",
                        turned.to_degrees()
                    ),
                    result: Box::new(result),
                    moved,
                    turned,
                }),
                None => FineFitOutcome::Found(Box::new(result)),
            }
        }
        RunResult::NotFound(n) => FineFitOutcome::NotFound(n),
        RunResult::Cancelled => FineFitOutcome::Cancelled,
    }
}

/// A run that did not find the answer.
fn not_found(reason: &str, stage: &str) -> FineFitOutcome {
    FineFitOutcome::NotFound(NotFound {
        reason: reason.to_string(),
        stage: stage.to_string(),
        overlap_share: 0.0,
        residual: Stats::default(),
    })
}

/// The numbers of the miss, in plain words.
fn show(v: f64) -> String {
    format!("{v:.4} m")
}
