//! A wrong fit is never claimed as found.

use ocs_cloud_align::cloud::{Cloud, CloudIndex, Pose};
use ocs_cloud_align::fine_fit::{fit, FineFitOutcome, FineFitResult, FitLevel, PlacedScan, RobustKind};
use ocs_cloud_align::math::{Mat3, Vec3};
use crate::scene::{self, Rng, Scene};
use crate::common::{fit_options, index_options, make_scan, make_scan_without_pose, pose_difference, Plan};

struct Pair {
    a: Cloud,
    b: Cloud,
    ia: CloudIndex,
    ib: CloudIndex,
    truth: Pose,
}

fn pair(scene: &Scene, at_a: [f64; 3], at_b: [f64; 3], noise: f64) -> Pair {
    let plan = |p: [f64; 3], seed: u64| {
        let mut plan = Plan::street(Vec3::new(p[0], p[1], 1.6), p[2], seed);
        plan.noise = noise;
        plan
    };
    let (a, _) = make_scan(scene, "placed", &plan(at_a, 11));
    let (b, truth) = make_scan_without_pose(scene, "to place", &plan(at_b, 23));
    let ia = CloudIndex::build(&a, &index_options()).expect("index");
    let ib = CloudIndex::build(&b, &index_options()).expect("index");
    Pair { a, b, ia, ib, truth }
}

fn street(heading: f64) -> Pair {
    pair(&scene::street(), [-2.0, -18.0, 0.05], [1.5, -6.0, heading], 0.0)
}

fn building(heading: f64) -> Pair {
    pair(&scene::building(), [-1.0, -6.0, 0.0], [2.0, -4.0, heading], 0.002)
}

impl Pair {
    fn placed(&self) -> [PlacedScan<'_>; 1] {
        [PlacedScan { cloud: &self.a, index: &self.ia }]
    }

    fn start(&self, off: Vec3, turn: f64) -> Pose {
        Pose { rotation: Mat3::rot_z(turn).mul(&self.truth.rotation), shift: self.truth.shift + off }
    }
}

/// How far the answer is out, not counting the directions the fit itself
/// says it is loose in.
fn unsaid_error(result: &FineFitResult, truth: Pose) -> f64 {
    let mut off = result.pose.shift - truth.shift;
    for weak in result.weak_directions.iter().filter(|w| w.slide) {
        off -= weak.direction * weak.direction.dot(off);
    }
    off.norm()
}

/// From here the two scans see no surface that faces along the
/// street, and none that faces along the building: 15 000 pairs together
/// hold that direction as well as 0.2 of one good pair, and that is only the
/// scatter of the normals. The fit slid 11 mm to 4.6 m on it.
#[test]
fn a_direction_nothing_holds_is_said_and_not_slid_along() {
    let off = Vec3::new(0.06, -0.05, 0.02);
    for (name, pair) in [
        ("street 2.147", street(2.147)),
        ("building 2.147", building(2.147)),
        ("building -1.2", building(-1.2)),
    ] {
        for kind in [RobustKind::Huber, RobustKind::Tukey] {
            let mut options = fit_options();
            options.robust.kind = kind;
            let outcome = fit(&pair.b, &pair.ib, &pair.placed(), pair.start(off, 0.0), &options);
            let result = outcome.found().unwrap_or_else(|| panic!("{name} {kind:?}: {outcome:?}"));
            let (shift, _) = pose_difference(result.pose, pair.truth);
            println!("{name} {kind:?}: {:.1} mm off, {:.2} mm of it not said", shift * 1e3, unsaid_error(result, pair.truth) * 1e3);
            assert!(!result.weak_directions.is_empty(), "{name} {kind:?}: nothing said about the loose direction");
            assert!(unsaid_error(result, pair.truth) < 0.005, "{name} {kind:?}");
            // it stays about where the surveyor put it: it does not run off
            assert!(shift < 0.15, "{name} {kind:?}: it slid {shift} m");
        }
    }
}

/// At heading 0.8 the end walls do hold the street, but a start
/// turned by 5 degrees puts them outside the angle two normals may differ
/// by. The fit slid 2.5 m before the heading was right, and then the end
/// walls were out of reach: 1356 mm off, and claimed.
#[test]
fn a_start_turned_by_five_degrees_does_not_lose_the_end_walls() {
    let pair = street(0.8);
    for trial in 0..6u64 {
        let mut rng = Rng::new(7000 + trial * 37 + 50);
        let way = Vec3::new(rng.normal(), rng.normal(), rng.normal()).normalize();
        for kind in [RobustKind::Huber, RobustKind::Tukey] {
            let mut options = fit_options();
            options.robust.kind = kind;
            let start = pair.start(way * 0.5, 5f64.to_radians());
            let outcome = fit(&pair.b, &pair.ib, &pair.placed(), start, &options);
            if let Some(result) = outcome.found() {
                let error = unsaid_error(result, pair.truth);
                println!("trial {trial} {kind:?}: {:.2} mm not said, {} loose", error * 1e3, result.weak_directions.len());
                assert!(error < 0.005, "trial {trial} {kind:?}: {error} m off and claimed");
            } else {
                println!("trial {trial} {kind:?}: not claimed");
            }
        }
    }
}

/// The end walls hold the street from here, and there are few points
/// on them. The cutting weights took their spread from the ground, called
/// the walls bad points and dropped them: 104 mm off.
#[test]
fn the_cutting_weights_keep_the_few_points_that_hold_a_direction() {
    let pair = street(0.8);
    let mut options = fit_options();
    options.robust.kind = RobustKind::Tukey;
    let start = pair.start(Vec3::ZERO, 5f64.to_radians());
    let outcome = fit(&pair.b, &pair.ib, &pair.placed(), start, &options);
    let result = outcome.found().unwrap_or_else(|| panic!("{outcome:?}"));
    let (shift, _) = pose_difference(result.pose, pair.truth);
    assert!(shift < 0.002, "{} mm off", shift * 1e3);
    assert!(result.weak_directions.is_empty(), "{:?}", result.weak_directions);
}

/// A fit that is still on its way when its rounds are used up has
/// not found anything.
#[test]
fn a_fit_that_is_still_moving_is_not_found() {
    let pair = street(0.02);
    let mut options = fit_options();
    options.level = FitLevel::Held;
    options.search_start = 1.2;
    options.search_end = 1.2;
    options.max_iterations = 2;
    let start = pair.start(Vec3::new(0.3, 0.3, 0.0), 1f64.to_radians());
    let outcome = fit(&pair.b, &pair.ib, &pair.placed(), start, &options);
    assert!(!matches!(outcome, FineFitOutcome::Found(_)), "it was claimed while it was still moving");
}

/// The same scan, as if its plan had been scaled by one over the factor: at
/// the scale of 1 it does not fit, at the scale of the factor it does.
fn scaled(pair: &Pair, factor: f64) -> Pair {
    let points = (0..pair.b.len())
        .map(|i| pair.b.point(i))
        .map(|p| [p.x / factor, p.y / factor, p.z])
        .collect();
    let b = Cloud::from_f64("to place", points, Some(Vec3::ZERO));
    let ib = CloudIndex::build(&b, &index_options()).expect("index");
    Pair { a: pair.a.clone(), b, ia: pair.ia.clone(), ib, truth: pair.truth }
}

/// The scale the notes name, if they name one.
fn named_scale(result: &FineFitResult) -> Option<f64> {
    let note = result.notes.iter().find(|n| n.to_string().contains("a scale of "))?.to_string();
    note.split("a scale of ").nth(1)?.split_whitespace().next()?.parse().ok()
}

fn cannot_show_scale(result: &FineFitResult) -> bool {
    result.notes.iter().any(|n| n.to_string().contains("to show a wrong scale"))
}

/// At 12 headings, with 2 mm of noise and the level held: a scale
/// that is really wrong is named, a right one never is. Where the overlap
/// cannot show it, that is said.
fn the_scale_is_named_when_it_is_wrong(headings: std::ops::Range<usize>) {
    for k in headings {
        let heading = k as f64 * std::f64::consts::TAU / 12.0;
        let right = pair(&scene::street(), [-2.0, -18.0, 0.05], [1.5, -6.0, heading], 0.002);
        for factor in [1.0, 0.9996, 1.0004] {
            for kind in [RobustKind::Huber, RobustKind::Tukey] {
                let pair = scaled(&right, factor);
                let mut options = fit_options();
                options.level = FitLevel::Held;
                options.robust.kind = kind;
                options.robust.min_spread = 0.002;
                let start = pair.start(Vec3::new(0.06, -0.05, 0.02), 0.01);
                let outcome = fit(&pair.b, &pair.ib, &pair.placed(), start, &options);
                let result = outcome.found().unwrap_or_else(|| panic!("{heading:.2} {factor}: {outcome:?}"));
                let named = named_scale(result);
                println!(
                    "heading {heading:.3} scale {factor} {kind:?}: named {named:?}, cannot show it: {}, {:.1} mm off and not said",
                    cannot_show_scale(result),
                    unsaid_error(result, pair.truth) * 1e3
                );
                if factor == 1.0 {
                    assert!(named.is_none(), "heading {heading}: a right scale is called wrong: {named:?}");
                } else {
                    match named {
                        Some(value) => assert!((value - factor).abs() < 0.0002, "{value} for {factor}"),
                        None => assert!(cannot_show_scale(result), "heading {heading}: a scale of {factor} is not named"),
                    }
                }
            }
        }
    }
}

#[test]
#[ignore = "long: 36 fits"]
fn the_scale_is_named_when_it_is_wrong_headings_0_to_5() {
    the_scale_is_named_when_it_is_wrong(0..6);
}

#[test]
#[ignore = "long: 36 fits"]
fn the_scale_is_named_when_it_is_wrong_headings_6_to_11() {
    the_scale_is_named_when_it_is_wrong(6..12);
}

/// A placed scan that is not level, with the level held: every point can
/// find a partner within the typed distance, and the answer is 70 to 290 mm
/// off. The misses themselves say that there is a lean.
#[test]
fn a_lean_the_held_level_does_not_allow_is_not_claimed() {
    for lean in [0.25f64, 0.5, 0.75, 1.0] {
        for kind in [RobustKind::Huber, RobustKind::Tukey] {
            let mut pair = street(0.02);
            let pose = pair.a.pose();
            pair.a.set_pose(Pose { rotation: Mat3::rot_x(lean.to_radians()).mul(&pose.rotation), shift: pose.shift });
            let mut options = fit_options();
            options.level = FitLevel::Held;
            options.robust.kind = kind;
            let outcome = fit(&pair.b, &pair.ib, &pair.placed(), pair.truth, &options);
            assert!(!matches!(outcome, FineFitOutcome::Found(_)), "lean {lean} {kind:?}: claimed");
        }
    }
}

/// What the hold cannot see. A room that is nearly the same turned
/// half round matches wall to wall with 90 % of its points. But the cupboard
/// and the table then stand where the other scanner looked straight through.
///
/// They are few points: 3 to 4 % here, and one car that really moved makes as
/// much in a street. So only a limit typed for a place where nothing moves
/// refuses it. With a wider limit the share is still said.
#[test]
fn a_room_turned_half_round_is_not_claimed() {
    let scene = scene::nearly_symmetric_room();
    let plan = |x: f64, y: f64, heading: f64, seed: u64| {
        let mut plan = Plan::street(Vec3::new(x, y, 1.5), heading, seed);
        plan.horizontal_fov = 360f64.to_radians();
        plan.vertical_fov = 140f64.to_radians();
        plan.step = 0.7f64.to_radians();
        plan
    };
    let (a, _) = make_scan(&scene, "placed", &plan(2.0, 3.5, 0.0, 5));
    let (b, truth) = make_scan_without_pose(&scene, "to place", &plan(6.8, 1.0, 0.7, 8));
    let ia = CloudIndex::build(&a, &index_options()).expect("index");
    let ib = CloudIndex::build(&b, &index_options()).expect("index");
    let half = Mat3::rot_z(std::f64::consts::PI);
    let middle = Vec3::new(4.0, 2.5, 0.0);
    let turned = Pose {
        rotation: half.mul(&truth.rotation),
        shift: middle + half.mul_vec(truth.shift - middle),
    };
    let placed = [PlacedScan { cloud: &a, index: &ia }];
    let mut still = fit_options();
    still.see_through.as_mut().expect("the check is on").max_share = 0.02;
    let wrong = fit(&b, &ib, &placed, turned, &still);
    match &wrong {
        FineFitOutcome::NotFound(n) => assert!(n.reason.to_string().contains("looked through"), "{}", n.reason),
        other => panic!("claimed half a turn wrong: {other:?}"),
    }
    if let Some(claimed) = fit(&b, &ib, &placed, turned, &fit_options()).found() {
        assert!(claimed.notes.iter().any(|n| n.to_string().contains("looked through")), "nothing is said");
    }
    let right = fit(&b, &ib, &placed, truth, &still);
    let result = right.found().unwrap_or_else(|| panic!("the right place is refused: {right:?}"));
    assert_eq!(result.see_through.expect("it was asked for").in_the_air, 0);
}
