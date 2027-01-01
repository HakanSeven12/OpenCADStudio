//! What the answer says when two places cannot be told apart.

use ocs_cloud_align::cloud::{Cloud, CloudIndex, IndexOptions, Pose};
use ocs_cloud_align::fine_fit::{fit, Ambiguous, FineFitOptions, FineFitOutcome, PlacedScan};
use ocs_cloud_align::math::Vec3;
use crate::scene::{self, BEAM_SPACING};
use crate::common::{compare_options, fit_options, make_scan, make_scan_without_pose, pose_difference, Plan};

/// Two scans under the bridge that only repeats, and the place of the second.
pub fn bridge_pair(scanner_known: bool) -> (Cloud, CloudIndex, Cloud, CloudIndex, Pose) {
    bridge_pair_every(1.0, scanner_known)
}

/// [`bridge_pair`] with a ray every `step` degrees.
pub fn bridge_pair_every(step: f64, scanner_known: bool) -> (Cloud, CloudIndex, Cloud, CloudIndex, Pose) {
    let scene = scene::bridge();
    let plan = |x: f64, y: f64, h: f64, seed: u64| {
        let mut plan = Plan::street(Vec3::new(x, y, 1.6), h, seed);
        plan.horizontal_fov = 360f64.to_radians();
        plan.vertical_fov = 150f64.to_radians();
        plan.step = step.to_radians();
        plan.noise = 0.002;
        plan.max_range = 20.0;
        plan
    };
    let (a, _) = make_scan(&scene, "placed", &plan(1.0, 3.0, 0.05, 11));
    let (mut b, mut truth) = make_scan_without_pose(&scene, "to place", &plan(3.2, 7.5, 0.8, 23));
    if !scanner_known {
        // the way a plain export comes: points, and no place of the scanner
        b = Cloud::from_f64("to place", b.points().iter().map(|p| p.to_array()).collect(), None);
        // such a scan turns about the middle of its points
        truth.shift += truth.rotation.mul_vec(b.origin());
    }
    let io = IndexOptions { leaf_size: 16, normal_radius: Some(0.4), min_neighbours: 4 };
    let ia = CloudIndex::build(&a, &io).expect("index");
    let ib = CloudIndex::build(&b, &io).expect("index");
    (a, ia, b, ib, truth)
}

fn beside(truth: Pose, x: f64) -> Pose {
    Pose { shift: truth.shift + Vec3::new(x, 0.0, 0.0), ..truth }
}

fn ambiguous(start: Pose, pair: &(Cloud, CloudIndex, Cloud, CloudIndex, Pose), options: &FineFitOptions) -> Ambiguous {
    match fit(&pair.2, &pair.3, &[PlacedScan { cloud: &pair.0, index: &pair.1 }], start, options) {
        FineFitOutcome::Ambiguous(a) => a,
        other => panic!("not ambiguous: {other:?}"),
    }
}

pub fn few(accuracy: Option<f64>) -> FineFitOptions {
    let mut options = compare_options();
    let search = options.other_positions.as_mut().expect("the search is on");
    search.max_tries = 3;
    search.pick_accuracy = accuracy;
    options
}

#[test]
#[ignore = "long: 3 searches for other places"]
fn it_says_how_far_each_place_is_from_the_picks_and_which_one_agrees() {
    let pair = bridge_pair(true);
    // the picks were 0.12 m out
    let start = beside(pair.4, 0.12);
    let a = ambiguous(start, &pair, &few(Some(0.3)));
    assert!(a.places.len() >= 2, "{}", a.reason);
    assert!((a.places[0].from_start - 0.12).abs() < 0.005, "{:?}", a.places[0]);
    assert!(a.places[1..].iter().all(|p| p.from_start > BEAM_SPACING - 0.2), "{:?}", a.places);
    assert_eq!(a.agrees_with_picks, Some(0), "{}", a.reason);
    assert!(a.reason.contains("agrees with the picks"), "{}", a.reason);

    // nothing typed: the distances are there, and nothing is said about it
    let a = ambiguous(start, &pair, &few(None));
    assert!((a.places[0].from_start - 0.12).abs() < 0.005);
    assert_eq!(a.agrees_with_picks, None);
    assert!(!a.reason.contains("agrees"), "{}", a.reason);

    // the picks are so rough that more than one place agrees
    let a = ambiguous(start, &pair, &few(Some(30.0)));
    assert_eq!(a.agrees_with_picks, None);
    assert!(!a.reason.contains("agrees"), "{}", a.reason);
}

#[test]
fn picks_one_beam_off_do_not_make_it_found() {
    let pair = bridge_pair(true);
    let a = ambiguous(beside(pair.4, -BEAM_SPACING + 0.05), &pair, &few(Some(0.3)));
    // the wrong place agrees with these picks: that is why it stays ambiguous
    let named = &a.places[a.agrees_with_picks.expect("one agrees")];
    assert!((pose_difference(named.pose, pair.4).0 - BEAM_SPACING).abs() < 0.01);
}

#[test]
fn without_the_place_of_the_scanner_it_is_ambiguous_and_says_why() {
    let pair = bridge_pair(false);
    let a = ambiguous(pair.4, &pair, &few(None));
    assert!(a.reason.contains("nobody knows where a scanner stood"), "{}", a.reason);
    assert!(a.places.iter().all(|p| p.see_through.is_none()));
}

#[test]
fn it_can_be_switched_off() {
    let pair = bridge_pair(true);
    let options = fit_options();
    assert!(options.other_positions.is_none());
    let targets = [PlacedScan { cloud: &pair.0, index: &pair.1 }];
    let FineFitOutcome::Found(r) = fit(&pair.2, &pair.3, &targets, pair.4, &options) else { panic!("not found") };
    assert!(r.others.is_empty());
}

#[test]
fn without_the_place_of_the_scanner_a_near_start_still_comes_right() {
    let pair = bridge_pair(false);
    let targets = [PlacedScan { cloud: &pair.0, index: &pair.1 }];
    for (x, y) in [(0.1, 0.0), (-0.07, 0.07), (0.0, -0.1)] {
        let start = Pose { shift: pair.4.shift + Vec3::new(x, y, 0.0), ..pair.4 };
        let FineFitOutcome::Found(r) = fit(&pair.2, &pair.3, &targets, start, &fit_options()) else {
            panic!("{x} {y}: not found")
        };
        let off = pose_difference(r.pose, pair.4).0;
        assert!(off < 0.002, "{x} {y}: {off} m off");
    }
}
