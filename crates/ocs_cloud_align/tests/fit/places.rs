//! The fit looks for other places itself and compares them.

use ocs_cloud_align::cloud::{Cloud, CloudIndex, IndexOptions, Pose};
use ocs_cloud_align::fine_fit::{fit, FineFitOutcome, PlacedScan};
use ocs_cloud_align::math::{Mat3, Vec3};
use crate::scene::{self, Rng, Scene, BAY_LENGTH, BEAM_SPACING};
use crate::common::{compare_options, make_scan, make_scan_without_pose, pose_difference, Plan};

struct Pair {
    a: Cloud,
    b: Cloud,
    ia: CloudIndex,
    ib: CloudIndex,
    truth: Pose,
}

/// Two scans all round, from the given places.
fn pair(scene: &Scene, at_a: [f64; 2], at_b: [f64; 2], heading: f64, max_range: f64) -> Pair {
    pair_of(scene, scene, at_a, at_b, heading, max_range)
}

/// The same, with a scene for each scan: something can have moved.
fn pair_of(scene: &Scene, later: &Scene, at_a: [f64; 2], at_b: [f64; 2], heading: f64, max_range: f64) -> Pair {
    let plan = |p: [f64; 2], h: f64, seed: u64| {
        let mut plan = Plan::street(Vec3::new(p[0], p[1], 1.6), h, seed);
        plan.horizontal_fov = 360f64.to_radians();
        plan.vertical_fov = 150f64.to_radians();
        plan.step = 1f64.to_radians();
        plan.noise = 0.002;
        plan.max_range = max_range;
        plan
    };
    let (a, _) = make_scan(scene, "placed", &plan(at_a, 0.05, 11));
    let (b, truth) = make_scan_without_pose(later, "to place", &plan(at_b, heading, 23));
    let io = IndexOptions { leaf_size: 16, normal_radius: Some(0.4), min_neighbours: 4 };
    let ia = CloudIndex::build(&a, &io).expect("index");
    let ib = CloudIndex::build(&b, &io).expect("index");
    Pair { a, b, ia, ib, truth }
}

fn under_the_bridge(scene: &Scene) -> Pair {
    pair(scene, [1.0, 3.0], [3.2, 7.5], 0.8, 20.0)
}

impl Pair {
    fn fit(&self, start: Pose) -> FineFitOutcome {
        self.fit_leaving_out(start, compare_options().other_positions.expect("the search is on").leave_out)
    }

    /// Fit with so many of the biggest things in the air not counted.
    fn fit_leaving_out(&self, start: Pose, leave_out: usize) -> FineFitOutcome {
        let mut options = compare_options();
        options.other_positions.as_mut().expect("the search is on").leave_out = leave_out;
        options.other_positions.as_mut().expect("the search is on").max_tries = 8;
        fit(&self.b, &self.ib, &[PlacedScan { cloud: &self.a, index: &self.ia }], start, &options)
    }

    fn off(&self, pose: Pose) -> (f64, f64) {
        pose_difference(pose, self.truth)
    }
}

/// A start some picks could have given: 0.1 m and half a degree out.
fn nearly(pose: Pose, seed: u64) -> Pose {
    let mut rng = Rng::new(400 + seed);
    let way = Vec3::new(rng.normal(), rng.normal(), rng.normal()).normalize();
    Pose { rotation: Mat3::rot_z(0.009 * rng.normal().signum()).mul(&pose.rotation), shift: pose.shift + way * 0.1 }
}

fn moved(pose: Pose, beams: f64, bays: f64) -> Pose {
    Pose { shift: pose.shift + Vec3::new(beams * BEAM_SPACING, bays * BAY_LENGTH, 0.0), ..pose }
}

/// Where the picks can have led to under a bridge.
const PLACES: [(&str, f64, f64); 4] =
    [("right", 0.0, 0.0), ("one beam along", -1.0, 0.0), ("the other beam", 1.0, 0.0), ("one bay along", 0.0, -1.0)];

#[test]
#[ignore = "long: 4 searches for other places"]
fn a_room_turned_half_round_is_turned_back() {
    let p = pair(&scene::nearly_symmetric_room(), [2.0, 3.5], [6.8, 1.0], 0.7, 60.0);
    let half = Mat3::rot_z(std::f64::consts::PI);
    let middle = Vec3::new(4.0, 2.5, 0.0);
    let turned = Pose { rotation: half.mul(&p.truth.rotation), shift: middle + half.mul_vec(p.truth.shift - middle) };
    for seed in 0..4 {
        let out = p.fit(nearly(turned, seed));
        let FineFitOutcome::Found(r) = out else { panic!("start {seed}: {out:?}") };
        let (shift, turn) = p.off(r.pose);
        assert!(shift < 0.002 && turn < 2e-4, "start {seed}: {shift} m and {turn} rad off, and claimed");
        assert!(r.notes.iter().any(|n| n.to_string().contains("not the one")), "it is not said: {:?}", r.notes);
    }
}

/// Nothing moved between these two scans, and the surveyor has said so. The
/// few things that give the place away look just like things that moved, so
/// without that word the answer is ambiguous: see the next test.
#[test]
#[ignore = "long: 4 searches for other places"]
fn under_a_bridge_with_marks_the_right_place_is_found() {
    let p = under_the_bridge(&scene::bridge_with_marks());
    for (name, beams, bays) in PLACES {
        let out = p.fit_leaving_out(nearly(moved(p.truth, beams, bays), 7), 0);
        let FineFitOutcome::Found(r) = out else { panic!("{name}: {out:?}") };
        let (shift, turn) = p.off(r.pose);
        println!("{name}: {:.2} mm off", shift * 1e3);
        assert!(shift < 0.002 && turn < 2e-4, "{name}: {shift} m and {turn} rad off, and claimed");
        let said = r.notes.iter().any(|n| n.to_string().contains("not the one"));
        assert_eq!(said, name != "right", "{name}: {:?}", r.notes);
    }
}

#[test]
#[ignore = "long: 4 searches for other places"]
fn under_a_bridge_that_only_repeats_nothing_is_claimed() {
    let p = under_the_bridge(&scene::bridge());
    for (name, beams, bays) in PLACES {
        let out = p.fit(nearly(moved(p.truth, beams, bays), 7));
        if let FineFitOutcome::Found(r) = &out {
            panic!("{name}: claimed, {:.3} m off", p.off(r.pose).0);
        }
        assert!(format!("{out:?}").starts_with("Ambiguous"), "{name}: {out:?}");
    }
}

/// A car stood at one place for the first scan and at another for the second.
/// The last one moved by one beam: at the wrong place it lies on itself.
#[test]
#[ignore = "long: 4 searches for other places"]
fn a_car_that_moved_never_leads_to_a_wrong_place() {
    cars_that_moved(&[("marks", scene::bridge_with_marks())], &CARS[..1]);
    cars_that_moved(&[("repeats", scene::bridge())], &CARS[1..]);
}

#[test]
#[ignore = "long: the other cars and bridges"]
fn a_car_that_moved_never_leads_to_a_wrong_place_all() {
    cars_that_moved(&[("marks", scene::bridge_with_marks()), ("repeats", scene::bridge())], &CARS);
}

const CARS: [([f64; 2], [f64; 2]); 2] = [([4.8, 1.0], [0.2, 9.0]), ([3.6, 2.4], [3.6 + BEAM_SPACING, 2.4])];

fn cars_that_moved(bridges: &[(&str, Scene)], cars: &[([f64; 2], [f64; 2])]) {
    for (which, base) in bridges {
        for &(first, second) in cars {
            let with = |at: [f64; 2]| {
                let mut scene = base.clone();
                scene.add(scene::car(Vec3::new(at[0], at[1], 0.0)));
                scene
            };
            let p = pair_of(&with(first), &with(second), [1.0, 3.0], [3.2, 7.5], 0.8, 20.0);
            for (name, beams, bays) in &PLACES[..2] {
                let out = p.fit(nearly(moved(p.truth, *beams, *bays), 7));
                if let FineFitOutcome::Found(r) = &out {
                    let (shift, turn) = p.off(r.pose);
                    assert!(shift < 0.005 && turn < 5e-4, "{which}, {name}: {shift} m off, and claimed");
                }
            }
        }
    }
}
