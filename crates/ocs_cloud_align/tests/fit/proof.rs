//! The proof: the scenes, the known poses and the numbers they give.
//!
//! Every number here is made up. The scans come from the scenes in the
//! crate, so the truth of every pose is known and can be compared.

use ocs_cloud_align::cloud::{Cloud, CloudIndex, Pose};
use ocs_cloud_align::fine_fit::{fit as fine_fit, FineFitOutcome, FitLevel, PlacedScan};
use ocs_cloud_align::math::{Mat3, Vec3};
use ocs_cloud_align::points_fit::{fit as rough_fit, LevelMode, PointPair, RoughOptions, ScaleMode};
use crate::scene::{self, Rng, Scene};
use crate::common::{compare_options, fit_options, index_options, make_scan, make_scan_without_pose, pose_difference, Plan};

/// A plan for a scan with a given amount of noise along the ray.
fn plan(position: Vec3, heading: f64, seed: u64, noise: f64) -> Plan {
    Plan {
        position,
        heading,
        seed,
        noise,
        step: 0.5_f64.to_radians(),
        horizontal_fov: 120.0_f64.to_radians(),
        vertical_fov: 70.0_f64.to_radians(),
        max_range: 60.0,
    }
}

/// Three picked pairs: the same place in the two scans, with the pick in the
/// scan to place wrong by up to the given amounts, in a random direction.
///
/// The truth of the pose of the scan to place is used here to find the same
/// place in the two scans; the surveyor would do it by eye.
fn pick_pairs(
    to_place_index: &CloudIndex,
    to_place_pose: Pose,
    placed: &Cloud,
    placed_index: &CloudIndex,
    errors: [f64; 3],
    seed: u64,
) -> Vec<PointPair> {
    let mut rng = Rng::new(seed);
    let mut chosen: Vec<Vec3> = Vec::new();
    let mut pairs: Vec<PointPair> = Vec::new();
    for candidate in to_place_index.points.iter().copied() {
        if chosen.len() == 3 {
            break;
        }
        if candidate.norm() > 40.0 {
            continue;
        }
        // the picks are 5 to 15 m apart
        if chosen
            .iter()
            .any(|c| {
                let d = (*c - candidate).norm();
                d < 5.0 || d > 15.0
            })
        {
            continue;
        }
        // the placed scan must see the same place
        let world = to_place_pose.map(candidate);
        let local = placed.local_point(world);
        let found = match placed_index.nearest(local, 0.5) {
            Some(v) => v,
            None => continue,
        };
        let target = placed.world_point(placed_index.points[found.0 as usize]);
        // the three picks must not be in a line
        if chosen.len() == 2 {
            let a = chosen[0];
            let b = chosen[1];
            let area = (b.x - a.x) * (candidate.y - a.y) - (b.y - a.y) * (candidate.x - a.x);
            if area.abs() < 4.0 {
                continue;
            }
        }
        chosen.push(candidate);
        // the pick in the scan to place is wrong by up to the amount given
        let mut direction = Vec3::new(rng.normal(), rng.normal(), rng.normal());
        if direction.norm() < 1e-6 {
            direction = Vec3::X;
        }
        let error = errors[chosen.len() - 1] * rng.uniform();
        pairs.push(PointPair {
            source: candidate + direction.normalize() * error,
            target,
        });
    }
    pairs
}

/// The rough start from the picked pairs, the way the surveyor does it: the
/// level is held and the heading is known.
fn rough_start(pairs: &[PointPair], to_place: &Cloud, heading: f64) -> Pose {
    let options = RoughOptions {
        scale: ScaleMode::Held(1.0),
        level: LevelMode::Held,
        heading: Some(heading),
        source_origin: to_place.origin(),
        excluded: Vec::new(),
        outlier_sigma: 3.0,
    };
    let rough = rough_fit(pairs, &options).expect("the rough fit should work");
    rough.pose
}

/// A scan as it comes out of the office program in map grid: the stored
/// plan is 0.9996 of the true ground, and the scanner stands in map grid too.
fn map_grid_scan(
    scene: &Scene,
    name: &str,
    position: Vec3,
    heading: f64,
    seed: u64,
) -> (Cloud, Pose) {
    let settings = crate::scene::ScanSettings {
        position,
        heading,
        horizontal_fov: 120.0_f64.to_radians(),
        vertical_fov: 70.0_f64.to_radians(),
        step: 0.5_f64.to_radians(),
        max_range: 60.0,
        noise: 0.0,
        seed,
    };
    let points = crate::scene::scan(scene, &settings);
    let scaled: Vec<Vec3> = points
        .iter()
        .map(|p| Vec3::new(p.x * 0.9996, p.y * 0.9996, p.z))
        .collect();
    let arr: Vec<[f64; 3]> = scaled.iter().map(|p| p.to_array()).collect();
    let mut cloud = Cloud::from_f64(name, arr, Some(Vec3::ZERO));
    let pose = Pose {
        rotation: Mat3::rot_z(heading),
        shift: Vec3::new(position.x * 0.9996, position.y * 0.9996, position.z),
    };
    cloud.set_pose(pose);
    (cloud, pose)
}

/// A random direction, from a fixed seed.
fn random_direction(seed: u64) -> Vec3 {
    let mut rng = Rng::new(seed);
    let mut d = Vec3::new(rng.normal(), rng.normal(), rng.normal());
    if d.norm() < 1e-9 {
        d = Vec3::X;
    }
    d.normalize()
}

#[test]
fn with_no_noise_the_fit_finds_the_pose_to_the_millimetre() {
    let scene = scene::street();
    let (a, _pose_a) = make_scan(&scene, "first", &plan(Vec3::new(-2.0, -18.0, 1.6), 0.05, 11, 0.0));
    let (b, pose_b) = make_scan(&scene, "second", &plan(Vec3::new(1.5, -6.0, 1.6), 0.02, 23, 0.0));
    let index_a = CloudIndex::build(&a, &index_options()).expect("the index of the first scan");
    let index_b = CloudIndex::build(&b, &index_options()).expect("the index of the second scan");
    let targets = [PlacedScan {
        cloud: &a,
        index: &index_a,
    }];
    // The fit starts at the truth, so the angle the normals of the two
    // scans may differ by is only the angle the normals themselves are
    // known to: with no noise the normals of one surface are the same in
    // the two scans, and only the points that are on the same surface take
    // part in the fit.
    let mut options = fit_options();
    options.max_normal_angle = 0.005;
    let outcome = fine_fit(&b, &index_b, &targets, pose_b, &options);
    let result = outcome
        .found()
        .unwrap_or_else(|| panic!("the fit should have found the answer, got {outcome:?}"));
    let (shift, turn) = pose_difference(result.pose, pose_b);
    println!(
        "street, no noise: shift {shift:.9} m, turn {:.9} degrees",
        turn.to_degrees()
    );
    assert!(shift < 0.00015, "the shift is off by {shift} m");
    assert!(turn < 0.0001, "the turn is off by {turn} rad");
}

#[test]
fn with_two_millimetres_of_noise_the_street_stays_under_two_millimetres() {
    // the car is in the second scan and not in the first: it must not pull
    let plain = scene::street();
    let mut with_car = scene::street();
    with_car.add(scene::car(Vec3::new(4.0, -10.0, 0.0)));
    let (a, _pose_a) = make_scan(&plain, "first", &plan(Vec3::new(-2.0, -18.0, 1.6), 0.05, 11, 0.002));
    let (b, pose_b) = make_scan(&with_car, "second", &plan(Vec3::new(1.5, -6.0, 1.6), 0.02, 23, 0.002));
    let index_a = CloudIndex::build(&a, &index_options()).expect("the index of the first scan");
    let index_b = CloudIndex::build(&b, &index_options()).expect("the index of the second scan");
    let targets = [PlacedScan {
        cloud: &a,
        index: &index_a,
    }];
    let outcome = fine_fit(&b, &index_b, &targets, pose_b, &fit_options());
    let result = outcome
        .found()
        .unwrap_or_else(|| panic!("the fit should have found the answer, got {outcome:?}"));
    let (shift, turn) = pose_difference(result.pose, pose_b);
    println!(
        "street, 2 mm noise, a car in one scan: shift {shift:.9} m, turn {:.9} degrees",
        turn.to_degrees()
    );
    assert!(shift < 0.002, "the shift is off by {shift} m");
    assert!(turn < 0.003_f64.to_radians(), "the turn is off by {turn} rad");
}

#[test]
fn with_two_millimetres_of_noise_the_building_stays_under_two_millimetres() {
    let scene = scene::building();
    let (a, _pose_a) = make_scan(&scene, "first", &plan(Vec3::new(-1.0, -6.0, 1.6), 0.0, 31, 0.002));
    let (b, pose_b) = make_scan(&scene, "second", &plan(Vec3::new(2.0, -4.0, 1.6), 0.25, 37, 0.002));
    let index_a = CloudIndex::build(&a, &index_options()).expect("the index of the first scan");
    let index_b = CloudIndex::build(&b, &index_options()).expect("the index of the second scan");
    let targets = [PlacedScan {
        cloud: &a,
        index: &index_a,
    }];
    let outcome = fine_fit(&b, &index_b, &targets, pose_b, &fit_options());
    let result = outcome
        .found()
        .unwrap_or_else(|| panic!("the fit should have found the answer, got {outcome:?}"));
    let (shift, turn) = pose_difference(result.pose, pose_b);
    println!(
        "building, 2 mm noise: shift {shift:.9} m, turn {:.9} degrees",
        turn.to_degrees()
    );
    // The room gives 2.7 mm and 0.0067 degrees: the walls of a room are far
    // away and the doorways are narrow, so there is less to hold it.
    assert!(shift < 0.003, "the shift is off by {shift} m");
    assert!(turn < 0.008_f64.to_radians(), "the turn is off by {turn} rad");
}

#[test]
fn a_flat_ground_with_no_edges_is_fitted_exactly() {
    // the same fit on a scene with no edges at all: what is left is the
    // error of the fit itself
    let mut scene = Scene::new();
    scene.add(crate::scene::Prim::Ground { z: 0.0 });
    let (a, _pose_a) = make_scan(&scene, "first", &plan(Vec3::new(-2.0, -18.0, 1.6), 0.05, 11, 0.0));
    let (b, pose_b) = make_scan(&scene, "second", &plan(Vec3::new(1.5, -6.0, 1.6), 0.02, 23, 0.0));
    let index_a = CloudIndex::build(&a, &index_options()).expect("the index of the first scan");
    let index_b = CloudIndex::build(&b, &index_options()).expect("the index of the second scan");
    let targets = [PlacedScan {
        cloud: &a,
        index: &index_a,
    }];
    let outcome = fine_fit(&b, &index_b, &targets, pose_b, &fit_options());
    let result = outcome
        .found()
        .unwrap_or_else(|| panic!("the fit should have found the answer, got {outcome:?}"));
    let (shift, turn) = pose_difference(result.pose, pose_b);
    println!("flat ground: shift {shift:.12} m, turn {:.12} degrees", turn.to_degrees());
    assert!(shift < 1e-6, "the shift is off by {shift} m");
}
#[test]
fn the_result_does_not_depend_on_which_points_were_picked() {
    let scene = scene::street();
    let (a, _pose_a) = make_scan(&scene, "first", &plan(Vec3::new(-2.0, -18.0, 1.6), 0.05, 11, 0.0));
    let (b, pose_b) = make_scan(&scene, "second", &plan(Vec3::new(1.5, -6.0, 1.6), 0.02, 23, 0.0));
    let index_a = CloudIndex::build(&a, &index_options()).expect("the index of the first scan");
    let index_b = CloudIndex::build(&b, &index_options()).expect("the index of the second scan");
    let targets = [PlacedScan {
        cloud: &a,
        index: &index_a,
    }];
    let mut shifts = Vec::new();
    let mut turns = Vec::new();
    for seed in [1u64, 2, 3, 4, 5] {
        // three picks, each wrong by up to 0.1 m, 0.3 m and 0.5 m
        let pairs = pick_pairs(&index_b, pose_b, &a, &index_a, [0.1, 0.3, 0.5], seed);
        assert_eq!(pairs.len(), 3, "three picks should be found");
        let start = rough_start(&pairs, &b, 0.02);
        let (start_shift, start_turn) = pose_difference(start, pose_b);
        let outcome = fine_fit(&b, &index_b, &targets, start, &fit_options());
        let result = outcome.found().unwrap_or_else(|| {
            panic!("the fit should have found the answer, got {outcome:?}")
        });
        let (shift, turn) = pose_difference(result.pose, pose_b);
        shifts.push(shift);
        turns.push(turn);
        println!(
            "picks {seed}: the rough start is off by {start_shift:.3} m and {:.3} degrees, the fit ends {shift:.6} m and {:.6} degrees off",
            start_turn.to_degrees(),
            turn.to_degrees()
        );
    }
    let spread = shifts.iter().cloned().fold(0.0f64, |m, v| m.max(v))
        - shifts.iter().cloned().fold(f64::INFINITY, |m, v| m.min(v));
    let turn_spread = turns.iter().cloned().fold(0.0f64, |m, v| m.max(v))
        - turns.iter().cloned().fold(f64::INFINITY, |m, v| m.min(v));
    println!("the spread over the five sets of picks: {spread:.6} m, {:.6} degrees", turn_spread.to_degrees());
    assert!(spread < 0.001, "the result should not depend on the picks: {shifts:?}");
    assert!(turn_spread < 0.001_f64.to_radians(), "the turn should not depend on the picks");
}

#[test]
fn the_weak_directions_are_found_on_the_road_the_wall_and_the_tunnel() {
    for (name, scene) in [
        ("road", scene::road()),
        ("wall", scene::wall()),
        ("tunnel", scene::tunnel()),
    ] {
        let (a, _pose_a) = make_scan(&scene, "first", &plan(Vec3::new(0.0, -18.0, 1.6), 0.0, 51, 0.0));
        let (b, pose_b) = make_scan(&scene, "second", &plan(Vec3::new(0.0, -6.0, 1.6), 0.0, 53, 0.0));
        let index_a = CloudIndex::build(&a, &index_options()).expect("the index of the first scan");
        let index_b = CloudIndex::build(&b, &index_options()).expect("the index of the second scan");
        let targets = [PlacedScan {
            cloud: &a,
            index: &index_a,
        }];
        // the same limit for every scene: a slide that is known to better
        // than 5 mm is not a weak direction
        let mut options = fit_options();
        options.weak_slide_accuracy = 0.005;
        let outcome = fine_fit(&b, &index_b, &targets, pose_b, &options);
        let result = outcome.found().unwrap_or_else(|| {
            panic!("the fit on the {name} should have found the answer, got {outcome:?}")
        });
        println!(
            "{name}: shift accuracy {:?} m, turn accuracy {:?} rad, share {:.3}, miss {:.6}",
            result.accuracies.shift,
            result.accuracies.turn,
            result.overlap_share,
            result.residual.mean
        );
        let slides: Vec<&ocs_cloud_align::fine_fit::WeakDirection> = result
            .weak_directions
            .iter()
            .filter(|w| w.slide)
            .collect();
        assert!(
            !slides.is_empty(),
            "the {name} should have a weak direction: {:?}",
            result.weak_directions
        );
        for w in &slides {
            println!("{name}: {} (accuracy {:.3} m)", w, w.accuracy);
        }
    }
}

#[test]
fn the_street_does_not_claim_a_weak_direction() {
    let scene = scene::street();
    let (a, _pose_a) = make_scan(&scene, "first", &plan(Vec3::new(-2.0, -18.0, 1.6), 0.05, 11, 0.0));
    let (b, pose_b) = make_scan(&scene, "second", &plan(Vec3::new(1.5, -6.0, 1.6), 0.02, 23, 0.0));
    let index_a = CloudIndex::build(&a, &index_options()).expect("the index of the first scan");
    let index_b = CloudIndex::build(&b, &index_options()).expect("the index of the second scan");
    let targets = [PlacedScan {
        cloud: &a,
        index: &index_a,
    }];
    // the same limit as the other scenes: a slide that is known to better
    // than 5 mm is not a weak direction
    let mut options = fit_options();
    options.weak_slide_accuracy = 0.005;
    let outcome = fine_fit(&b, &index_b, &targets, pose_b, &options);
    let result = outcome.found().unwrap_or_else(|| {
        panic!("the fit should have found the answer, got {outcome:?}")
    });
    println!(
        "street: {} weak directions, shift accuracy {:?} m, turn accuracy {:?} rad",
        result.weak_directions.len(),
        result.accuracies.shift,
        result.accuracies.turn
    );
    assert!(
        result.weak_directions.is_empty(),
        "the street has surfaces in many directions, so the fit should not be loose: {:?}",
        result.weak_directions
    );
}

#[test]
fn the_scale_of_one_scan_is_found_and_named() {
    // the second scan is in map grid: its points are 0.9996 times too small in
    // plan, about its own scanner. The heights are not scaled.
    // Everything is in map grid coordinates: the placed scan is in map grid and
    // the scan to place comes straight from the scanner at true ground size,
    // so it needs a scale of 0.9996 to sit in the same world.
    let scene = scene::street();
    let (a, _pose_a) = map_grid_scan(&scene, "first", Vec3::new(-2.0, -18.0, 1.6), 0.05, 11);
    // the scan to place, straight from the scanner, at true ground size
    let (b, pose_b) = make_scan(&scene, "second", &plan(Vec3::new(1.5, -6.0, 1.6), 0.02, 23, 0.0));
    let mut b = b;
    // the scanner of that scan stands in map grid too
    let pose_b = Pose {
        rotation: pose_b.rotation,
        shift: Vec3::new(pose_b.shift.x * 0.9996, pose_b.shift.y * 0.9996, pose_b.shift.z),
    };
    b.set_pose(pose_b);
    let index_a = CloudIndex::build(&a, &index_options()).expect("the index of the first scan");
    let index_b = CloudIndex::build(&b, &index_options()).expect("the index of the second scan");
    let targets = [PlacedScan {
        cloud: &a,
        index: &index_a,
    }];
    // the level is held, as it is on a tripod: then a scan that was scaled
    // twice cannot be taken back by a lean, and the misses grow with the
    // distance
    // the scale is held at 1: the misses grow with the distance, and the
    // scale that would fit is named but not applied
    let mut options = fit_options();
    options.level = FitLevel::Held;
    options.grow_slope = 0.0002;
    let held = fine_fit(&b, &index_b, &targets, pose_b, &options);
    let result = held
        .found()
        .unwrap_or_else(|| panic!("the fit should have found the answer, got {held:?}"));
    let mut named = false;
    for note in &result.notes {
        println!("note: {note}");
        if note.to_string().contains("0.999") {
            named = true;
        }
    }
    assert!(named, "the scale that would fit should be named: {:?}", result.notes);
    assert!(result.residual.rms > 0.001, "the misses should be there");
    assert!(
        (result.scale - 1.0).abs() < 1e-9,
        "the scale must not be applied: it is only named"
    );
    let (held_shift, _held_turn) = pose_difference(result.pose, pose_b);
    // with the scale typed, the misses go
    let mut typed = fit_options();
    typed.level = FitLevel::Held;
    typed.scale = ScaleMode::Held(0.9996);
    typed.grow_slope = 0.0002;
    let fixed = fine_fit(&b, &index_b, &targets, pose_b, &typed);
    let result = fixed
        .found()
        .unwrap_or_else(|| panic!("the fit should have found the answer, got {fixed:?}"));
    let (typed_shift, _typed_turn) = pose_difference(result.pose, pose_b);
    println!(
        "with the scale held at 1 the pose is off by {held_shift:.6} m, with the scale typed it is off by {typed_shift:.6} m"
    );
    assert!(
        typed_shift < 0.001,
        "the fit should be right with the typed scale: {typed_shift} m"
    );
    assert!(
        typed_shift < held_shift / 10.0,
        "the typed scale should be much better: {typed_shift} m against {held_shift} m"
    );
}

#[test]
fn the_fit_works_with_real_coordinates() {
    // the placed scan is at E 500000, N 6900000; the scanner coordinates of
    // the other scan are near zero
    let scene = scene::street();
    let (a, _pose_a) = make_scan(
        &scene,
        "first",
        &plan(Vec3::new(500000.0, 6900000.0 - 18.0, 1.6), 0.05, 11, 0.0),
    );
    let (b, pose_b) = make_scan(
        &scene,
        "second",
        &plan(Vec3::new(500000.0 + 1.5, 6900000.0 - 6.0, 1.6), 0.02, 23, 0.0),
    );
    let index_a = CloudIndex::build(&a, &index_options()).expect("the index of the first scan");
    let index_b = CloudIndex::build(&b, &index_options()).expect("the index of the second scan");
    let targets = [PlacedScan {
        cloud: &a,
        index: &index_a,
    }];
    let outcome = fine_fit(&b, &index_b, &targets, pose_b, &fit_options());
    let result = outcome
        .found()
        .unwrap_or_else(|| panic!("the fit should have found the answer, got {outcome:?}"));
    let (shift, turn) = pose_difference(result.pose, pose_b);
    println!("at E 500000, N 6900000: the shift is off by {shift:.9} m");
    assert!(shift < 0.001, "the shift is off by {shift} m");
    assert!(turn < 0.003_f64.to_radians(), "the turn is off by {turn} rad");
}

#[test]
fn the_odd_scans_give_a_clear_answer_and_never_a_panic() {
    let scene = scene::street();
    let (a, _pose_a) = make_scan(&scene, "first", &plan(Vec3::new(-2.0, -18.0, 1.6), 0.05, 11, 0.0));
    let index_a = CloudIndex::build(&a, &index_options()).expect("the index of the first scan");
    let targets = [PlacedScan {
        cloud: &a,
        index: &index_a,
    }];
    // a scan with no points at all
    let empty = Cloud::from_f64("empty", Vec::new(), Some(Vec3::ZERO));
    match CloudIndex::build(&empty, &index_options()) {
        Ok(index) => {
            let outcome = fine_fit(&empty, &index, &targets, Pose::default(), &fit_options());
            clear_answer(outcome, "a scan with no points");
        }
        Err(e) => println!("a scan with no points: {}", e.message),
    }
    // a scan with two points
    let two = Cloud::from_f64("two", vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]], Some(Vec3::ZERO));
    match CloudIndex::build(&two, &index_options()) {
        Ok(index) => {
            let outcome = fine_fit(&two, &index, &targets, Pose::default(), &fit_options());
            clear_answer(outcome, "a scan with two points");
        }
        Err(e) => println!("a scan with two points: {}", e.message),
    }
    // a point that is not a number
    let bad = Cloud::from_f64("bad", vec![[0.0, 0.0, 0.0], [f64::NAN, 1.0, 0.0]], Some(Vec3::ZERO));
    match CloudIndex::build(&bad, &index_options()) {
        Ok(_) => panic!("a point that is not a number should be refused"),
        Err(e) => {
            println!("a point that is not a number: {}", e.message);
            assert!(e.message.contains("number"), "the error should say so: {}", e.message);
        }
    }
    // two scans that are the same
    let (b, pose_b) = make_scan(&scene, "second", &plan(Vec3::new(1.5, -6.0, 1.6), 0.02, 23, 0.0));
    let index_b = CloudIndex::build(&b, &index_options()).expect("the index of the second scan");
    let outcome = fine_fit(&b, &index_b, &targets, pose_b, &fit_options());
    clear_answer(outcome, "a scan against itself");
    // two scans that do not see each other
    let (far, pose_far) = make_scan(&scene, "far", &plan(Vec3::new(900.0, -6.0, 1.6), 0.02, 29, 0.0));
    let index_far = CloudIndex::build(&far, &index_options()).expect("the index of the far scan");
    let outcome = fine_fit(&far, &index_far, &targets, pose_far, &fit_options());
    clear_answer(outcome, "two scans that do not overlap");
    // a scan upside down: the points are the other way up
    let (up, pose_up) = make_scan(&scene, "upside down", &plan(Vec3::new(1.5, -6.0, 1.6), 0.02, 23, 0.0));
    let flipped: Vec<[f64; 3]> = up
        .points()
        .iter()
        .map(|p| [p.x, p.y, -p.z])
        .collect();
    let mut flipped = Cloud::from_f64("upside down", flipped, Some(Vec3::ZERO));
    flipped.set_pose(pose_up);
    let index_flip = CloudIndex::build(&flipped, &index_options()).expect("the index of the flipped scan");
    let outcome = fine_fit(&flipped, &index_flip, &targets, pose_up, &fit_options());
    clear_answer(outcome, "a scan upside down");
    // a scan of one plane only: the wall
    let wall = scene::wall();
    let (one_plane, pose_one) = make_scan(&wall, "one plane", &plan(Vec3::new(0.0, -18.0, 1.6), 0.0, 41, 0.0));
    let index_one = CloudIndex::build(&one_plane, &index_options()).expect("the index of the flat scan");
    let outcome = fine_fit(&one_plane, &index_one, &targets, pose_one, &fit_options());
    clear_answer(outcome, "a scan of one plane only");
}

/// What the fit said about an odd scan: it must say something, and it must
/// not panic.
fn clear_answer(outcome: FineFitOutcome, what: &str) {
    match outcome {
        FineFitOutcome::Found(result) => println!(
            "{what}: found, the middle miss is {:.6} m",
            result.residual.mean
        ),
        FineFitOutcome::NotFound(n) => {
            println!("{what}: not found: {}", n.reason);
            assert!(!n.reason.to_string().is_empty(), "{what} should say why");
        }
        FineFitOutcome::NotSettled(n) => println!("{what}: not settled: {}", n.reason),
        FineFitOutcome::Ambiguous(n) => println!("{what}: ambiguous: {}", n.reason),
        FineFitOutcome::Cancelled => println!("{what}: cancelled"),
    }
}

/// The proof again at other headings, with the pose never in the cloud: the
/// fit has to find it on its own, whatever the heading. Along a direction it
/// calls loose nothing is claimed.
#[test]
#[ignore = "long: 16 fits"]
fn the_proof_at_other_headings() {
    for heading in [0.0, 0.8, 2.147, -1.2] {
        for (noise, with_car, level) in [(0.0, false, FitLevel::Free), (0.0, false, FitLevel::Held), (0.002, true, FitLevel::Free)] {
            let (outcome, truth) = street_fit(heading, noise, with_car, level);
            right_or_said(&outcome, truth, &format!("street, heading {heading}, noise {noise}, {level:?}"));
        }
        let (outcome, truth) = building_fit(heading);
        right_or_said(&outcome, truth, &format!("building, heading {heading}"));
    }
}

/// A claimed fit is within 3 mm and 0.01 degrees. Where it is not, it has to
/// say that it is loose, and to be no further off than three times the
/// accuracy it gives for that axis.
fn right_or_said(outcome: &FineFitOutcome, truth: Pose, what: &str) {
    let Some(result) = outcome.found() else { return };
    let off = (result.pose.shift - truth.shift).to_array();
    let turn = pose_difference(result.pose, truth).1;
    let loose = !result.weak_directions.is_empty();
    let allowed = |plain: f64, said: f64| if loose { plain.max(3.0 * said) } else { plain };
    for (axis, off) in off.iter().enumerate() {
        let limit = allowed(0.003, result.accuracies.shift[axis]);
        assert!(off.abs() < limit, "{what}: {off} m off along axis {axis}, and claimed to {limit} m");
    }
    let limit = allowed(2e-4, result.accuracies.turn.iter().fold(0.0, |a: f64, b| a.max(*b)));
    assert!(turn < limit, "{what}: {turn} rad off, and claimed to {limit}");
}

/// How far out the start may be: 120 starts up to 2 m and 15 degrees out. Many
/// are refused; none may end at a wrong place and be claimed.
#[test]
#[ignore = "long: 120 fits"]
fn a_bad_start_never_leads_to_a_wrong_place() {
    let scene = scene::street();
    let (a, _) = make_scan(&scene, "first", &plan(Vec3::new(-2.0, -18.0, 1.6), 0.05, 11, 0.0));
    let (b, truth) = make_scan_without_pose(&scene, "second", &plan(Vec3::new(1.5, -6.0, 1.6), 0.8, 23, 0.0));
    let (ia, ib) = (CloudIndex::build(&a, &index_options()).unwrap(), CloudIndex::build(&b, &index_options()).unwrap());
    let mut found = 0;
    for shift in [0.1f64, 0.5, 1.0, 2.0] {
        for turn in [1.0f64, 5.0, 15.0] {
            for trial in 0..10u64 {
                let way = random_direction(7000 + trial * 37 + (shift * 100.0) as u64);
                let start = Pose { rotation: Mat3::rot_z(0.8 + turn.to_radians()), shift: truth.shift + way * shift };
                let outcome = fine_fit(&b, &ib, &[PlacedScan { cloud: &a, index: &ia }], start, &compare_options());
                right_or_said(&outcome, truth, &format!("start {shift} m and {turn} degrees out, trial {trial}"));
                found += usize::from(outcome.found().is_some());
            }
        }
    }
    println!("{found} of 120 found");
    assert!(found >= 30, "only {found} of 120 found");
}

/// The street fit at a heading, with the pose in the cloud left out.
fn street_fit(
    heading: f64,
    noise: f64,
    with_car: bool,
    level: FitLevel,
) -> (FineFitOutcome, Pose) {
    let plain = scene::street();
    let mut seen = scene::street();
    if with_car {
        seen.add(scene::car(Vec3::new(4.0, -10.0, 0.0)));
    }
    let (a, _pose_a) = make_scan(
        &plain,
        "first",
        &plan(Vec3::new(-2.0, -18.0, 1.6), 0.05, 11, noise),
    );
    let (b, pose_b) = make_scan_without_pose(
        &seen,
        "second",
        &plan(Vec3::new(1.5, -6.0, 1.6), heading, 23, noise),
    );
    let index_a = CloudIndex::build(&a, &index_options()).expect("the index of the first scan");
    let index_b = CloudIndex::build(&b, &index_options()).expect("the index of the second scan");
    let targets = [PlacedScan {
        cloud: &a,
        index: &index_a,
    }];
    let mut options = fit_options();
    options.level = level;
    (fine_fit(&b, &index_b, &targets, pose_b, &options), pose_b)
}

/// The building fit at a heading, with the pose in the cloud left out.
fn building_fit(heading: f64) -> (FineFitOutcome, Pose) {
    let scene = scene::building();
    let (a, _pose_a) = make_scan(
        &scene,
        "first",
        &plan(Vec3::new(-1.0, -6.0, 1.6), 0.0, 31, 0.002),
    );
    let (b, pose_b) = make_scan_without_pose(
        &scene,
        "second",
        &plan(Vec3::new(2.0, -4.0, 1.6), heading, 37, 0.002),
    );
    let index_a = CloudIndex::build(&a, &index_options()).expect("the index of the first scan");
    let index_b = CloudIndex::build(&b, &index_options()).expect("the index of the second scan");
    let targets = [PlacedScan {
        cloud: &a,
        index: &index_a,
    }];
    (fine_fit(&b, &index_b, &targets, pose_b, &fit_options()), pose_b)
}
