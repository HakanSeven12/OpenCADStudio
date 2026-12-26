//! The other places where the scan could fit: fitted and compared.

use super::*;
use crate::positions::{other_places, OtherPositionsOptions};

/// The smallest search distance the whole steps come to.
pub(super) fn last_whole_step(options: &FineFitOptions) -> f64 {
    let mut distance = options.search_start;
    while options.search_step > 0.0 && distance - options.search_step >= options.search_end {
        distance -= options.search_step;
    }
    distance
}

/// Gives what the check of the air needs, or None when nobody knows where the
/// scanners stood.
pub(super) type MakeAir<'a> = dyn Fn() -> Option<&'a Air> + 'a;

/// How far one pose is turned from another, in radians. Good at a half turn
/// too, where the axis of the turn cannot be worked out from the matrix.
pub(super) fn turn_between(a: Pose, b: Pose) -> f64 {
    let turn = a.rotation.mul(&b.rotation.transpose());
    ((turn.m[0] + turn.m[4] + turn.m[8] - 1.0) / 2.0).clamp(-1.0, 1.0).acos()
}

/// How far apart two fits are, in metres and radians, not counting the
/// directions one of them is loose in.
pub(super) fn places_apart(a: &FineFitResult, b: &FineFitResult) -> (f64, f64) {
    let mut away = b.pose.shift - a.pose.shift;
    for w in a.weak_directions.iter().chain(&b.weak_directions).filter(|w| w.slide) {
        away -= w.direction * w.direction.dot(away);
    }
    (away.norm(), turn_between(b.pose, a.pose))
}

/// Fit the scan at the other places it could be, and say which one is right,
/// if the scans show it.
///
/// What decides is how much of what one scanner measured stands in air the
/// other one looked through, without the biggest things, which can have moved. The share of the overlap and the spread of the
/// misses do not: where a site repeats, the wrong place often puts the two
/// scanners closer together, and then more of the scan finds a partner there
/// than at the right one.
pub(super) fn compare_places(
    (source, source_index): (&Cloud, &CloudIndex),
    targets: &[PlacedScan<'_>],
    (start, first): (Pose, Box<FineFitResult>),
    options: &FineFitOptions,
    compare: &OtherPositionsOptions,
    once: &Once<'_>,
    watch: &Watch<'_>,
) -> FineFitOutcome {
    let loose: Vec<Vec3> =
        first.weak_directions.iter().filter(|w| w.slide).map(|w| w.direction).collect();
    let held = |mut v: Vec3| {
        for d in &loose {
            v -= *d * d.dot(v);
        }
        v
    };
    let places = match other_places(
        (source, source_index), targets, first.pose, first.scale, &held, compare, watch,
    ) {
        Some(places) => places,
        None => return FineFitOutcome::Cancelled,
    };
    // the first is the place the start led to
    let mut fits: Vec<(Box<FineFitResult>, bool)> = vec![(first.clone(), true)];
    for (k, place) in places.iter().enumerate() {
        // the way of measuring that was better at the first place: to do both
        // everywhere would take twice as long
        let mut quiet = options.clone();
        quiet.method = match first.method {
            Method::PointToPlane => MethodChoice::PointToPlane,
            Method::PlaneToPlane => MethodChoice::PlaneToPlane,
        };
        // the short last step moves a fit by less than a millimetre, which
        // changes nothing in the comparison: the place that is chosen gets it
        quiet.search_end = last_whole_step(options);
        // a place with a little less overlap than the first still speaks
        // against it
        quiet.min_overlap_share = options.min_overlap_share.min(compare.rival_share * first.overlap_share);
        // the last part is for the chosen place, done with the full settings
        let part = watch.part(0.1 + 0.7 * k as f64 / places.len() as f64, 0.1 + 0.7 * (k + 1) as f64 / places.len() as f64);
        let (fit, settled) = match fit_from((source, source_index), targets, place.pose, &quiet, once, &part) {
            FineFitOutcome::Found(r) => (r, true),
            FineFitOutcome::NotSettled(n) => (n.result, false),
            FineFitOutcome::Cancelled => return FineFitOutcome::Cancelled,
            FineFitOutcome::NotFound(_) | FineFitOutcome::Ambiguous(_) => continue,
        };
        let known = fits.iter().any(|(other, _)| {
            let (apart, turned) = places_apart(other, &fit);
            apart < compare.same_place && turned < compare.same_turn
        });
        if !known {
            fits.push((fit, settled));
        }
    }
    // Finish a place that will be given as an answer.
    let finished = |k: usize| -> Result<Box<FineFitResult>, FineFitOutcome> {
        let rough = fits[k].0.clone();
        if k == 0 {
            return Ok(rough);
        }
        match fit_from((source, source_index), targets, rough.pose, options, once, &watch.part(0.8, 1.0)) {
            FineFitOutcome::Found(fine) => {
                let (apart, turned) = places_apart(&rough, &fine);
                let same = apart < compare.same_place && turned < compare.same_turn;
                Ok(if same { fine } else { rough })
            }
            FineFitOutcome::Cancelled => Err(FineFitOutcome::Cancelled),
            _ => Ok(rough),
        }
    };
    let air = (once.air)();
    let looks: Vec<Option<Looks>> = fits
        .iter()
        .map(|(f, _)| air.map(|air| look_at(air, source, targets, f.pose, f.scale)))
        .collect();
    // how much speaks for one place over another; nothing does when nobody
    // knows where a scanner stood
    let speaks_for = |k: usize, than: usize| match (air, &looks[k], &looks[than]) {
        (Some(air), Some(here), Some(there)) => {
            air.against(there, here, compare.leave_out, compare.thing_gap)
        }
        _ => 0.0,
    };
    let clearly_worse = |k: usize, than: usize| {
        let (for_other, for_this) = (speaks_for(than, k), speaks_for(k, than));
        for_other >= compare.clear_share && for_other >= compare.clear_times * for_this
    };
    let not_worse_than = |k: usize| -> Vec<usize> {
        (0..fits.len()).filter(|&j| j != k && !clearly_worse(j, k)).collect()
    };
    // the best is the one the most others are clearly worse than, and of
    // equal ones the one the start led to. It is only the answer when all the
    // others are.
    let best = (0..fits.len())
        .filter(|&k| fits[k].1)
        .min_by_key(|&k| (not_worse_than(k).len(), k))
        .unwrap_or(0);
    let mut equal = not_worse_than(best);
    let others_of = |k: usize| -> Vec<OtherPosition> {
        let me = &fits[k].0;
        fits.iter()
            .enumerate()
            .filter(|(j, _)| *j != k)
            .map(|(j, (r, settled))| OtherPosition {
                pose: r.pose,
                apart: (r.pose.shift - me.pose.shift).norm(),
                turned: turn_between(r.pose, me.pose),
                overlap_share: r.overlap_share,
                residual: r.residual,
                see_through: r.see_through,
                speaks_against: speaks_for(k, j),
                speaks_for: speaks_for(j, k),
                settled: *settled,
            })
            .collect()
    };
    if equal.is_empty() {
        let mut answer = match finished(best) {
            Ok(answer) => answer,
            Err(stopped) => return stopped,
        };
        answer.others = others_of(best);
        if let Some(other) = answer.others.first() {
            let note = if best == 0 {
                Note::OthersWorse(answer.others.len())
            } else {
                Note::NotTheStart {
                    apart: other.apart,
                    turned: other.turned,
                    against: other.speaks_against,
                    for_it: other.speaks_for,
                }
            };
            answer.notes.push(note);
        }
        return FineFitOutcome::Found(answer);
    }
    // how far the points of the scan lie from where the picks put them
    let from_start = |r: &FineFitResult| -> f64 {
        let at = |pose: Pose| {
            let mut scan = source.clone_without_points();
            scan.set_pose(pose);
            scan.set_scale_value(r.scale);
            scan
        };
        let (here, there) = (at(r.pose), at(start));
        let sum: f64 =
            source_index.points.iter().map(|p| (here.world_point(*p) - there.world_point(*p)).norm2()).sum();
        (sum / source_index.points.len().max(1) as f64).sqrt()
    };
    equal.sort_by(|a, b| speaks_for(best, *a).total_cmp(&speaks_for(best, *b)));
    equal.insert(0, best);
    // the one that agrees with the picks, when it is the only one that does
    let agrees = compare.pick_accuracy.and_then(|accuracy| {
        let mut near = equal.iter().copied().filter(|&k| from_start(&fits[k].0) <= accuracy);
        near.next().filter(|_| near.next().is_none())
    });
    // that one goes first, or else the place the start led to if it is one
    // of them
    let front = agrees.or_else(|| equal.contains(&0).then_some(0)).unwrap_or(best);
    equal.sort_by_key(|&k| k != front);
    let (one, two) = (equal[0], equal[1]);
    let (mut a, mut b) = match (finished(one), finished(two)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(stopped), _) | (_, Err(stopped)) => return stopped,
    };
    let place_of = |r: &FineFitResult| EqualPlace {
        pose: r.pose,
        from_start: from_start(r),
        turned_from_start: turn_between(r.pose, start),
        overlap_share: r.overlap_share,
        see_through: r.see_through,
        residual: r.residual,
        accuracies: r.accuracies,
        weak_directions: r.weak_directions.clone(),
    };
    let places: Vec<EqualPlace> = equal
        .iter()
        .enumerate()
        .map(|(n, &k)| {
            place_of(match n {
                0 => &a,
                1 => &b,
                _ => &fits[k].0,
            })
        })
        .collect();
    let worse = (0..fits.len()).filter(|k| !equal.contains(k)).map(|k| place_of(&fits[k].0)).collect();
    a.others = others_of(one);
    b.others = others_of(two);
    let apart = (b.pose.shift - a.pose.shift).norm();
    let turned = turn_between(b.pose, a.pose);
    let why = if air.is_none() {
        "nobody knows where a scanner stood, so the air it looked through cannot tell them apart".to_string()
    } else {
        format!(
            "{:.2}% of what one scanner measured speaks for the first and {:.2}% for the second, which is not enough to choose",
            speaks_for(one, two) * 100.0,
            speaks_for(two, one) * 100.0
        )
    };
    let picks = match agrees {
        Some(_) => format!(
            "; only the first agrees with the picks ({:.3} m from them), but the picks can be out by a whole repeat as well",
            places[0].from_start
        ),
        None => String::new(),
    };
    FineFitOutcome::Ambiguous(Ambiguous {
        reason: format!(
            "the scan fits at {} places and the scans do not show which one is right; the two named are {apart:.3} m apart and turned {:.2} degrees, {:.3} m and {:.3} m from the picks: {why}{picks}",
            places.len(),
            turned.to_degrees(),
            places[0].from_start,
            places[1].from_start
        ),
        scanners_known: air.is_some(),
        first: a,
        second: b,
        apart,
        turned,
        places,
        worse,
        agrees_with_picks: agrees.map(|_| 0),
    })
}
