//! The fine fit on real scenes: the fit has to find the truth from a rough
//! start, say when it cannot, and be honest about the weak directions.

use ocs_cloud_align::cloud::Pose;
use ocs_cloud_align::fine_fit::{fit as fine_fit, FineFitOutcome, Method, PlacedScan};
use ocs_cloud_align::math::Vec3;
use crate::scene::{self, Prim};
use crate::common::{fit_options, index_options, make_scan, pose_difference, Plan};

fn street_pair() -> (ocs_cloud_align::cloud::Cloud, Pose, ocs_cloud_align::cloud::Cloud, Pose) {
    let scene = scene::street();
    let plan_a = Plan::street(Vec3::new(-2.0, -18.0, 1.6), 0.05, 11);
    let plan_b = Plan::street(Vec3::new(1.5, -6.0, 1.6), 0.02, 23);
    let (a, pose_a) = make_scan(&scene, "first", &plan_a);
    let (b, pose_b) = make_scan(&scene, "second", &plan_b);
    (a, pose_a, b, pose_b)
}

#[test]
fn the_fit_finds_the_truth_from_a_rough_start() {
    let (a, _pose_a, b, pose_b) = street_pair();
    let index_a = ocs_cloud_align::cloud::CloudIndex::build(&a, &index_options()).expect("index");
    let index_b = ocs_cloud_align::cloud::CloudIndex::build(&b, &index_options()).expect("index");
    let targets = [PlacedScan { cloud: &a, index: &index_a }];

    // the start is 0.4 m out and 2 degrees out
    let start = Pose {
        rotation: ocs_cloud_align::math::Mat3::rot_z(0.02 + 2.0_f64.to_radians()),
        shift: pose_b.shift + Vec3::new(0.4, 0.1, 0.05),
    };
    let outcome = fine_fit(&b, &index_b, &targets, start, &fit_options());
    let result = outcome
        .found()
        .unwrap_or_else(|| panic!("the fit should have found the answer, got {outcome:?}"));
    let (shift, turn) = pose_difference(result.pose, pose_b);
    assert!(shift < 0.001, "the shift is off by {shift} m");
    assert!(turn < 0.003_f64.to_radians(), "the turn is off by {turn} rad");
    assert!(result.overlap_share > 0.2);
    assert!(!result.steps.is_empty());
}

#[test]
fn the_fit_says_which_way_it_measured_and_gives_both_numbers() {
    let (a, _pose_a, b, pose_b) = street_pair();
    let index_a = ocs_cloud_align::cloud::CloudIndex::build(&a, &index_options()).expect("index");
    let index_b = ocs_cloud_align::cloud::CloudIndex::build(&b, &index_options()).expect("index");
    let targets = [PlacedScan { cloud: &a, index: &index_a }];
    let outcome = fine_fit(&b, &index_b, &targets, pose_b, &fit_options());
    let result = outcome.found().expect("the fit should work");
    assert!(!result.method_reason.is_empty(), "the choice must be explained");
    let p2p = result.point_to_plane.expect("the point to plane numbers");
    let pl2p = result.plane_to_plane.expect("the plane to plane numbers");
    assert!(p2p.count > 100);
    assert!(pl2p.count > 100);
    assert!(matches!(result.method, Method::PointToPlane | Method::PlaneToPlane));
}

#[test]
fn a_start_that_is_wrong_ends_in_not_found() {
    let (a, _pose_a, b, pose_b) = street_pair();
    let index_a = ocs_cloud_align::cloud::CloudIndex::build(&a, &index_options()).expect("index");
    let index_b = ocs_cloud_align::cloud::CloudIndex::build(&b, &index_options()).expect("index");
    let targets = [PlacedScan { cloud: &a, index: &index_a }];
    // the start is a whole street away
    let start = Pose {
        rotation: pose_b.rotation,
        shift: pose_b.shift + Vec3::new(45.0, 30.0, 0.0),
    };
    let outcome = fine_fit(&b, &index_b, &targets, start, &fit_options());
    match outcome {
        FineFitOutcome::NotFound(n) => {
            assert!(!n.reason.to_string().is_empty());
        }
        FineFitOutcome::Found(r) => {
            // if it says it found the answer, the answer must be right
            let (shift, turn) = pose_difference(r.pose, pose_b);
            assert!(
                shift < 0.01 && turn < 0.01,
                "it claimed success on a wrong answer: {shift} m and {turn} rad"
            );
        }
        // an answer that is not settled is not claimed
        FineFitOutcome::NotSettled(_) => {}
        FineFitOutcome::Ambiguous(_) => {}
        FineFitOutcome::Cancelled => panic!("should not be cancelled"),
    }
}

#[test]
fn a_car_that_moved_does_not_pull_the_fit() {
    let mut scene = scene::street();
    let plan_a = Plan::street(Vec3::new(-2.0, -18.0, 1.6), 0.05, 11);
    let plan_b = Plan::street(Vec3::new(1.5, -6.0, 1.6), 0.02, 23);
    let (a, _pose_a) = make_scan(&scene, "first", &plan_a);
    // the car is there for the first scan
    scene.add(scene::car(Vec3::new(4.0, -12.0, 0.0)));
    let (_b, _pose_b) = make_scan(&scene, "second", &plan_b);
    // and it has moved for the second one
    let mut moved = scene::street();
    moved.add(scene::car(Vec3::new(4.0, -4.0, 0.0)));
    let (b, pose_b) = make_scan(&moved, "second", &plan_b);

    let index_a = ocs_cloud_align::cloud::CloudIndex::build(&a, &index_options()).expect("index");
    let index_b = ocs_cloud_align::cloud::CloudIndex::build(&b, &index_options()).expect("index");
    let targets = [PlacedScan { cloud: &a, index: &index_a }];
    let outcome = fine_fit(&b, &index_b, &targets, pose_b, &fit_options());
    let result = outcome.found().expect("the fit should work");
    let (shift, turn) = pose_difference(result.pose, pose_b);
    assert!(shift < 0.01, "the shift is off by {shift} m");
    assert!(turn < 0.01, "the turn is off by {turn} rad");
}

#[test]
fn the_fit_uses_several_placed_scans_at_once() {
    let scene = scene::street();
    let plan_a = Plan::street(Vec3::new(-2.0, -18.0, 1.6), 0.05, 11);
    let plan_c = Plan::street(Vec3::new(2.0, 4.0, 1.6), 0.0, 31);
    let plan_b = Plan::street(Vec3::new(1.5, -6.0, 1.6), 0.02, 23);
    let (a, _pose_a) = make_scan(&scene, "first", &plan_a);
    let (c, _pose_c) = make_scan(&scene, "third", &plan_c);
    let (b, pose_b) = make_scan(&scene, "second", &plan_b);
    let index_a = ocs_cloud_align::cloud::CloudIndex::build(&a, &index_options()).expect("index");
    let index_c = ocs_cloud_align::cloud::CloudIndex::build(&c, &index_options()).expect("index");
    let index_b = ocs_cloud_align::cloud::CloudIndex::build(&b, &index_options()).expect("index");
    let targets = [
        PlacedScan { cloud: &a, index: &index_a },
        PlacedScan { cloud: &c, index: &index_c },
    ];
    let start = Pose {
        rotation: pose_b.rotation,
        shift: pose_b.shift + Vec3::new(0.2, 0.2, 0.0),
    };
    let outcome = fine_fit(&b, &index_b, &targets, start, &fit_options());
    let result = outcome.found().expect("the fit should work");
    let (shift, turn) = pose_difference(result.pose, pose_b);
    assert!(shift < 0.01, "the shift is off by {shift} m");
    assert!(turn < 0.01, "the turn is off by {turn} rad");
    assert_eq!(result.per_target.len(), 2);
    assert!(result.per_target.iter().all(|t| t.points_used > 0));
}

#[test]
fn the_fit_copes_with_a_scan_that_has_nothing_in_it() {
    let scene = scene::street();
    let plan_a = Plan::street(Vec3::new(-2.0, -18.0, 1.6), 0.05, 11);
    let (a, _pose_a) = make_scan(&scene, "first", &plan_a);
    let empty = ocs_cloud_align::cloud::Cloud::from_f64("empty", Vec::new(), Some(Vec3::ZERO));
    let index_a = ocs_cloud_align::cloud::CloudIndex::build(&a, &index_options()).expect("index");
    let index_e = ocs_cloud_align::cloud::CloudIndex::build(&empty, &index_options()).expect("index");
    let targets = [PlacedScan { cloud: &a, index: &index_a }];
    let outcome = fine_fit(&empty, &index_e, &targets, Pose::default(), &fit_options());
    match outcome {
        FineFitOutcome::NotFound(n) => assert!(n.reason.to_string().contains("no points")),
        other => panic!("should not find an answer: {other:?}"),
    }
}

#[test]
fn vegetation_can_be_left_out() {
    let mut scene = scene::street();
    scene.add(Prim::Blob { center: Vec3::new(0.0, -10.0, 1.5), radius: 2.0, seed: 77 });
    let plan_a = Plan::street(Vec3::new(-2.0, -18.0, 1.6), 0.05, 11);
    let plan_b = Plan::street(Vec3::new(1.5, -6.0, 1.6), 0.02, 23);
    let (a, _pose_a) = make_scan(&scene, "first", &plan_a);
    let (b, pose_b) = make_scan(&scene, "second", &plan_b);
    let index_a = ocs_cloud_align::cloud::CloudIndex::build(&a, &index_options()).expect("index");
    let index_b = ocs_cloud_align::cloud::CloudIndex::build(&b, &index_options()).expect("index");
    let targets = [PlacedScan { cloud: &a, index: &index_a }];
    let mut options = fit_options();
    options.max_flatness = Some(0.2);
    let outcome = fine_fit(&b, &index_b, &targets, pose_b, &options);
    assert!(outcome.found().is_some());
}
