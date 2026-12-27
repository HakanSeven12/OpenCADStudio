//! Where the search distance ends.

use ocs_cloud_align::cloud::CloudIndex;
use ocs_cloud_align::fine_fit::{fit, FineFitOutcome, PlacedScan};
use ocs_cloud_align::math::Vec3;
use crate::scene;
use crate::common::{fit_options, index_options, make_scan, make_scan_without_pose, Plan};

/// The search goes down to the distance that was typed, also when the steps do
/// not land on it.
#[test]
fn the_search_ends_at_the_typed_distance() {
    let scene = scene::street();
    let (a, _) = make_scan(&scene, "placed", &Plan::street(Vec3::new(-2.0, -18.0, 1.6), 0.05, 11));
    let (b, truth) = make_scan_without_pose(&scene, "to place", &Plan::street(Vec3::new(1.5, -6.0, 1.6), 0.02, 23));
    let ia = CloudIndex::build(&a, &index_options()).expect("index");
    let ib = CloudIndex::build(&b, &index_options()).expect("index");
    for (start, step, end) in [(2.0, 0.4, 0.3), (1.0, 0.7, 0.25), (1.2, 0.3, 0.3), (0.5, 1.0, 0.5)] {
        let mut o = fit_options();
        (o.search_start, o.search_step, o.search_end) = (start, step, end);
        let out = fit(&b, &ib, &[PlacedScan { cloud: &a, index: &ia }], truth, &o);
        let FineFitOutcome::Found(r) = out else { panic!("{start} to {end}: {out:?}") };
        let used: Vec<f64> = r.steps.iter().map(|s| s.search_distance).collect();
        println!("{start} to {end} in steps of {step}: {used:?}");
        assert!((used[used.len() - 1] - end).abs() < 1e-9, "ended at {used:?} and not at {end}");
        assert!(used.windows(2).all(|w| w[0] - w[1] > 1e-9), "a distance twice: {used:?}");
    }
}

/// A reach shorter than the points are apart finds no partners. The search
/// stops before that and says so; it does not lose a right fit.
#[test]
fn the_search_does_not_go_below_the_distance_between_the_points() {
    let scene = scene::street();
    let (a, _) = make_scan(&scene, "placed", &Plan::street(Vec3::new(-2.0, -18.0, 1.6), 0.05, 11));
    let (b, truth) = make_scan_without_pose(&scene, "to place", &Plan::street(Vec3::new(1.5, -6.0, 1.6), 0.02, 23));
    let ia = CloudIndex::build(&a, &index_options()).expect("index");
    let ib = CloudIndex::build(&b, &index_options()).expect("index");
    let mut o = fit_options();
    o.search_end = 0.02;
    let out = fit(&b, &ib, &[PlacedScan { cloud: &a, index: &ia }], truth, &o);
    let FineFitOutcome::Found(r) = out else { panic!("{out:?}") };
    let end = r.steps.last().expect("a step").search_distance;
    assert!(end > 0.02, "ended at {end}");
    assert!(r.notes.iter().any(|n| n.to_string().contains("the search stopped at")), "nothing is said: {:?}", r.notes);
}

/// 2.0 m less four steps of 0.4 m is 0.40000000000000013 m for the computer.
/// That is the typed end of 0.4 m, not a step above it that needs another.
#[test]
fn the_last_step_is_not_done_twice_because_of_rounding() {
    let scene = scene::street();
    let (a, _) = make_scan(&scene, "A", &Plan::street(Vec3::new(0.0, 0.0, 1.6), 0.0, 1));
    let (b, pb) = make_scan_without_pose(&scene, "B", &Plan::street(Vec3::new(1.5, -6.0, 1.6), 0.8, 2));
    let (ia, ib) = (CloudIndex::build(&a, &index_options()).unwrap(), CloudIndex::build(&b, &index_options()).unwrap());
    let mut options = fit_options();
    options.search_end = 0.4;
    match fit(&b, &ib, &[PlacedScan { cloud: &a, index: &ia }], pb, &options) {
        FineFitOutcome::Found(r) => {
            let steps: Vec<f64> = r.steps.iter().map(|s| s.search_distance).collect();
            assert_eq!(steps.len(), 5, "2.0, 1.6, 1.2, 0.8 and 0.4, but it did {steps:?}");
        }
        other => panic!("{other:?}"),
    }
}
