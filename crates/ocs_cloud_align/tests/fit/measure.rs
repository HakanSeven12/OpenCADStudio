//! What is measured to what: normals, headings, scale and accuracy.
//!
//! Every check here makes its own scenes and never hands the answer to the
//! crate: the pose of the scan to place is never set to the truth, so the fit
//! has to find the pose itself. The scans that are already placed keep their
//! pose, because that is what placed means.

use ocs_cloud_align::cloud::{Cloud, CloudIndex, Pose};
use ocs_cloud_align::fine_fit::{fit as fine_fit, FitLevel, MethodChoice, PlacedScan};
use ocs_cloud_align::math::{Mat3, Vec3};
use crate::scene::{self, Prim, ScanSettings};
use crate::common::{fit_options, index_options, pose_difference, Plan};

/// A yard: buildings all the way round, so that every heading has the same
/// overlap and only the heading changes.
///
/// The buildings are not all the same, so that the yard cannot be fitted
/// the wrong way round and still look right.
fn yard() -> scene::Scene {
    let mut s = scene::Scene::new();
    s.add(Prim::Ground { z: 0.0 });
    s.add(Prim::Box { min: Vec3::new(-24.0, -24.0, 0.0), max: Vec3::new(24.0, -21.0, 6.0) });
    s.add(Prim::Box { min: Vec3::new(-24.0, 21.0, 0.0), max: Vec3::new(24.0, 24.0, 4.0) });
    s.add(Prim::Box { min: Vec3::new(-24.0, -21.0, 0.0), max: Vec3::new(-21.0, 21.0, 5.0) });
    s.add(Prim::Box { min: Vec3::new(21.0, -21.0, 0.0), max: Vec3::new(24.0, 21.0, 7.0) });
    // three things in the middle, so that the fit is held down there too
    s.add(Prim::Box { min: Vec3::new(-9.0, -3.0, 0.0), max: Vec3::new(-4.0, 3.0, 3.0) });
    s.add(Prim::Box { min: Vec3::new(4.0, 1.0, 0.0), max: Vec3::new(8.0, 5.0, 2.5) });
    s.add(Prim::Box { min: Vec3::new(0.0, 9.0, 0.0), max: Vec3::new(1.2, 10.2, 4.0) });
    s
}

/// A plan for a scan that looks all the way round.
fn yard_plan(position: Vec3, heading: f64, seed: u64, noise: f64) -> Plan {
    Plan {
        position,
        heading,
        seed,
        noise,
        step: 1.0_f64.to_radians(),
        horizontal_fov: 360.0_f64.to_radians(),
        vertical_fov: 70.0_f64.to_radians(),
        max_range: 40.0,
    }
}

/// A scan of the scene and the pose it really has.
///
/// The pose is NOT put into the cloud. The fit has to find it.
fn scan_without_pose(scene: &scene::Scene, name: &str, plan: &Plan) -> (Cloud, Pose) {
    let settings = ScanSettings {
        position: plan.position,
        heading: plan.heading,
        horizontal_fov: plan.horizontal_fov,
        vertical_fov: plan.vertical_fov,
        step: plan.step,
        max_range: plan.max_range,
        noise: plan.noise,
        seed: plan.seed,
    };
    let points = scene::scan(scene, &settings);
    let arr: Vec<[f64; 3]> = points.iter().map(|p| p.to_array()).collect();
    let cloud = Cloud::from_f64(name, arr, Some(Vec3::ZERO));
    let pose = Pose {
        rotation: Mat3::rot_z(plan.heading),
        shift: plan.position,
    };
    (cloud, pose)
}

/// Two scans of the yard at the same heading, and the one already placed.
fn yard_pair(heading: f64, noise: f64) -> (Cloud, Cloud, Pose) {
    let scene = yard();
    let plan_a = yard_plan(Vec3::new(-4.0, -9.0, 1.6), heading, 11, noise);
    let plan_b = yard_plan(Vec3::new(3.0, -3.0, 1.6), heading, 23, noise);
    let (a, pose_a) = scan_without_pose(&scene, "first", &plan_a);
    let (b, pose_b) = scan_without_pose(&scene, "second", &plan_b);
    // the scan that is already placed keeps its pose
    let mut a = a;
    a.set_pose(pose_a);
    (a, b, pose_b)
}

/// The angle the normals of these scans may differ by. The rough start is
/// about 0.03 rad out, so the angle has to be a little more than that.
const NORMAL_ANGLE: f64 = 0.06;

/// The headings round the whole circle that every way of fitting is tried at.
fn headings() -> [f64; 8] {
    [0.0, 0.8, 2.147, -1.2, 3.0, -2.6, 1.3, 4.0]
}

/// The start of the fit: a little out in the shift, in the heading and in the
/// lean.
fn start_from(pose: Pose, heading_error: f64, tilt: f64) -> Pose {
    Pose {
        rotation: Mat3::rot_z(heading_error)
            .mul(&Mat3::rot_x(tilt))
            .mul(&pose.rotation),
        shift: pose.shift + Vec3::new(0.2, 0.1, 0.05),
    }
}

/// The heading of a pose, in radians.
fn heading_of(pose: Pose) -> f64 {
    pose.rotation.m[3].atan2(pose.rotation.m[0])
}

/// How far the heading of the fit is from the heading of the truth.
fn heading_error(fitted: Pose, truth: Pose) -> f64 {
    let a = heading_of(fitted);
    let b = heading_of(truth);
    let d = (a - b).abs();
    d.min(std::f64::consts::PI - d)
}

/// The fit at one heading, and how far it is from the truth.
fn fit_at(
    heading: f64,
    level: FitLevel,
    method: MethodChoice,
    noise: f64,
) -> (ocs_cloud_align::fine_fit::FineFitResult, Pose) {
    let (a, b, truth) = yard_pair(heading, noise);
    let index_a = CloudIndex::build(&a, &index_options()).expect("index");
    let index_b = CloudIndex::build(&b, &index_options()).expect("index");
    let targets = [PlacedScan { cloud: &a, index: &index_a }];
    let mut options = fit_options();
    options.level = level;
    options.method = method;
    options.max_normal_angle = NORMAL_ANGLE;
    let start = start_from(truth, 0.03, 0.01);
    let outcome = fine_fit(&b, &index_b, &targets, start, &options);
    let result = outcome.found().unwrap_or_else(|| {
        panic!("heading {heading}: the fit did not find the answer: {outcome:?}")
    });
    (result.clone(), truth)
}

/// A wall 200 mm thick, and nothing else.
fn thin_wall() -> scene::Scene {
    let mut s = scene::Scene::new();
    s.add(Prim::Box { min: Vec3::new(-6.0, -0.1, 0.0), max: Vec3::new(6.0, 0.1, 3.0) });
    s
}

/// A scan of the wall from a place, and the pose it really has.
fn wall_scan(name: &str, position: Vec3) -> (Cloud, Pose) {
    let scene = thin_wall();
    let plan = Plan {
        position,
        heading: 0.0,
        seed: 7,
        noise: 0.0,
        step: 0.5_f64.to_radians(),
        horizontal_fov: 360.0_f64.to_radians(),
        vertical_fov: 70.0_f64.to_radians(),
        max_range: 40.0,
    };
    let settings = ScanSettings {
        position: plan.position,
        heading: plan.heading,
        horizontal_fov: plan.horizontal_fov,
        vertical_fov: plan.vertical_fov,
        step: plan.step,
        max_range: plan.max_range,
        noise: plan.noise,
        seed: plan.seed,
    };
    let points = scene::scan(&scene, &settings);
    let arr: Vec<[f64; 3]> = points.iter().map(|p| p.to_array()).collect();
    let cloud = Cloud::from_f64(name, arr, Some(Vec3::ZERO));
    let pose = Pose { rotation: Mat3::rot_z(plan.heading), shift: plan.position };
    (cloud, pose)
}

/// Every normal of a scan looks towards the scanner that saw it.
#[test]
fn the_normals_of_a_scan_face_the_scanner() {
    let (cloud, _pose) = wall_scan("only", Vec3::new(0.0, 8.0, 1.6));
    let index = CloudIndex::build(&cloud, &index_options()).expect("index");
    let normals = index.normals.as_ref().expect("normals");
    let mut counted = 0;
    for (i, point) in index.points.iter().enumerate() {
        let n = normals[i];
        if n.norm() < 0.5 {
            continue;
        }
        counted += 1;
        // the scanner is at the origin of the scan
        assert!(
            n.dot(-*point) > 0.0,
            "the normal of point {i} does not look towards the scanner"
        );
    }
    assert!(counted > 100, "the scan should have normals: {counted}");
}

/// The front of a thin wall is never matched to its back.
#[test]
fn the_front_of_a_thin_wall_is_never_matched_to_its_back() {
    let (mut north, pose_north) = wall_scan("north", Vec3::new(0.0, 8.0, 1.6));
    north.set_pose(pose_north);
    let index_north = CloudIndex::build(&north, &index_options()).expect("index");
    // the scan from the other side of the wall: it sees the back of it
    let (south, pose_south) = wall_scan("south", Vec3::new(0.0, -8.0, 1.6));
    let index_south = CloudIndex::build(&south, &index_options()).expect("index");
    let targets = [PlacedScan { cloud: &north, index: &index_north }];
    let mut options = fit_options();
    options.level = FitLevel::Held;
    options.method = MethodChoice::PointToPlane;
    options.max_normal_angle = NORMAL_ANGLE;
    let outcome = fine_fit(&south, &index_south, &targets, pose_south, &options);
    assert!(
        outcome.found().is_none(),
        "the front of the wall was matched to its back: {outcome:?}"
    );

    // two scans from the same side do fit: the same face of the wall
    let (east, pose_east) = wall_scan("east", Vec3::new(3.0, 8.0, 1.6));
    let index_east = CloudIndex::build(&east, &index_options()).expect("index");
    let outcome = fine_fit(&east, &index_east, &targets, pose_east, &options);
    let result = outcome
        .found()
        .unwrap_or_else(|| panic!("the same face of the wall should fit: {outcome:?}"));
    assert!(result.overlap_share > 0.2, "the overlap is too small");
}

/// With no scanner a normal is only a line, and the answer does not depend
/// on which way the line points.
#[test]
fn a_normal_with_no_scanner_is_only_a_line() {
    let scene = thin_wall();
    let make = |name: &str, position: Vec3| {
        let settings = ScanSettings {
            position,
            heading: 0.0,
            horizontal_fov: 360.0_f64.to_radians(),
            vertical_fov: 70.0_f64.to_radians(),
            step: 0.5_f64.to_radians(),
            max_range: 40.0,
            noise: 0.0,
            seed: 7,
        };
        let points = scene::scan(&scene, &settings);
        let arr: Vec<[f64; 3]> = points.iter().map(|p| p.to_array()).collect();
        // no scanner: the cloud does not say where the scanner was
        let cloud = Cloud::from_f64(name, arr, None);
        let pose = Pose {
            rotation: Mat3::IDENTITY,
            shift: position + Mat3::IDENTITY.mul_vec(cloud.origin()),
        };
        (cloud, pose)
    };
    let (mut a, pose_a) = make("first", Vec3::new(0.0, 8.0, 1.6));
    a.set_pose(pose_a);
    let (b, pose_b) = make("second", Vec3::new(3.0, 8.0, 1.6));
    let mut index_a = CloudIndex::build(&a, &index_options()).expect("index");
    let mut index_b = CloudIndex::build(&b, &index_options()).expect("index");
    let targets = [PlacedScan { cloud: &a, index: &index_a }];
    let mut options = fit_options();
    options.level = FitLevel::Held;
    options.method = MethodChoice::PointToPlane;
    options.max_normal_angle = NORMAL_ANGLE;

    let first = fine_fit(&b, &index_b, &targets, pose_b, &options);
    let first = first.found().expect("the fit should work").clone();
    assert!(first.normals_are_lines, "the normals are only lines");

    // now turn every normal the other way round: the answer must not move
    for index in [&mut index_a, &mut index_b] {
        if let Some(normals) = index.normals.as_mut() {
            for n in normals.iter_mut() {
                *n = -*n;
            }
        }
    }
    let targets = [PlacedScan { cloud: &a, index: &index_a }];
    let second = fine_fit(&b, &index_b, &targets, pose_b, &options);
    let second = second.found().expect("the fit should work");
    let (one, turn_one) = pose_difference(first.pose, second.pose);
    assert!(one < 1e-6, "the answer moved by {one} m when the lines were turned");
    assert!(turn_one < 1e-6, "the answer turned when the lines were turned");
}

/// A fit whose misses cancel in the average is not a good fit: the spread
/// of the misses is what says how good it is.
#[test]
fn a_fit_whose_misses_cancel_is_refused() {
    // The street, and the scan that is already placed leaning half a degree.
    // The misses then grow with the distance from the scanner, and they
    // cancel in the average: a fit that only looks at the average thinks
    // the fit is good.
    let scene = scene::street();
    let plan_a = Plan {
        position: Vec3::new(-2.0, -18.0, 1.6),
        heading: 0.05,
        seed: 11,
        noise: 0.0,
        step: 0.5_f64.to_radians(),
        horizontal_fov: 120.0_f64.to_radians(),
        vertical_fov: 70.0_f64.to_radians(),
        max_range: 60.0,
    };
    let plan_b = Plan {
        position: Vec3::new(1.5, -6.0, 1.6),
        heading: 0.02,
        seed: 23,
        noise: 0.0,
        step: 0.5_f64.to_radians(),
        horizontal_fov: 120.0_f64.to_radians(),
        vertical_fov: 70.0_f64.to_radians(),
        max_range: 60.0,
    };
    let (mut placed, pose_placed) = scan_without_pose(&scene, "placed", &plan_a);
    // the placed scan leans half a degree about the east
    placed.set_pose(Pose {
        rotation: Mat3::rot_x(0.75_f64.to_radians()).mul(&pose_placed.rotation),
        shift: pose_placed.shift,
    });
    let (source, truth) = scan_without_pose(&scene, "source", &plan_b);
    let index_placed = CloudIndex::build(&placed, &index_options()).expect("index");
    let index_source = CloudIndex::build(&source, &index_options()).expect("index");
    let targets = [PlacedScan { cloud: &placed, index: &index_placed }];
    let mut options = fit_options();
    // the level is held, so the fit cannot take the lean out
    options.level = FitLevel::Held;
    options.method = MethodChoice::PointToPlane;
    options.max_normal_angle = NORMAL_ANGLE;
    // the search does not go right down, so that the lean is still inside
    // the distance the fit looks
    options.search_start = 2.0;
    options.search_step = 0.4;
    options.search_end = 0.3;
    let outcome = fine_fit(&source, &index_source, &targets, truth, &options);
    if let Some(result) = outcome.found() {
        panic!(
            "a fit whose misses spread over {:.1} mm was accepted",
            result.residual.spread * 1000.0
        );
    }
    // the refusal must be about the spread of the misses or about the share
    // of the points within the typed distance
    if let ocs_cloud_align::fine_fit::FineFitOutcome::NotFound(why) = &outcome {
        assert!(
            why.reason.to_string().contains("spread") || why.reason.to_string().contains("within"),
            "the fit should be refused for the spread of the misses: {}",
            why.reason
        );
    }
}

/// A small yard: a ground and four walls, so that the fit is held down
/// from every side.
fn small_yard() -> scene::Scene {
    let mut s = scene::Scene::new();
    s.add(Prim::Ground { z: 0.0 });
    s.add(Prim::Box { min: Vec3::new(-12.0, -12.0, 0.0), max: Vec3::new(12.0, -11.0, 4.0) });
    s.add(Prim::Box { min: Vec3::new(-12.0, 11.0, 0.0), max: Vec3::new(12.0, 12.0, 4.0) });
    s.add(Prim::Box { min: Vec3::new(-12.0, -11.0, 0.0), max: Vec3::new(-11.0, 11.0, 4.0) });
    s.add(Prim::Box { min: Vec3::new(11.0, -11.0, 0.0), max: Vec3::new(12.0, 11.0, 4.0) });
    s.add(Prim::Box { min: Vec3::new(-4.0, -2.0, 0.0), max: Vec3::new(4.0, 2.0, 3.0) });
    s
}

/// Two scans of the small yard, each with its own noise, and the pose the
/// second one really has.
fn small_pair(seed: u64) -> (Cloud, Cloud, Pose) {
    let scene = small_yard();
    let make = |name: &str, position: Vec3, heading: f64, seed: u64| {
        let plan = Plan {
            position,
            heading,
            seed,
            noise: 0.002,
            step: 1.0_f64.to_radians(),
            horizontal_fov: 360.0_f64.to_radians(),
            vertical_fov: 70.0_f64.to_radians(),
            max_range: 40.0,
        };
        let settings = ScanSettings {
            position: plan.position,
            heading: plan.heading,
            horizontal_fov: plan.horizontal_fov,
            vertical_fov: plan.vertical_fov,
            step: plan.step,
            max_range: plan.max_range,
            noise: plan.noise,
            seed: plan.seed,
        };
        let points = scene::scan(&scene, &settings);
        let arr: Vec<[f64; 3]> = points.iter().map(|p| p.to_array()).collect();
        let cloud = Cloud::from_f64(name, arr, Some(Vec3::ZERO));
        let pose = Pose { rotation: Mat3::rot_z(plan.heading), shift: plan.position };
        (cloud, pose)
    };
    let (a, pose_a) = make("first", Vec3::new(-4.0, -6.0, 1.6), 0.3, seed);
    let (b, pose_b) = make("second", Vec3::new(3.0, -2.0, 1.6), 0.3, seed + 1);
    let mut a = a;
    a.set_pose(pose_a);
    (a, b, pose_b)
}

/// The accuracy the fit gives must match the scatter of the real answers.
#[test]
#[ignore = "long: many fits with new noise"]
fn the_accuracy_matches_the_real_scatter() {
    // The same scene many times, each with its own noise: the accuracy the
    // fit gives must cover the spread of the real answers.
    let mut errors: Vec<[f64; 3]> = Vec::new();
    let mut stated: Vec<[f64; 3]> = Vec::new();
    for trial in 0..30u64 {
        let (a, b, truth) = small_pair(100 + trial);
        let index_a = CloudIndex::build(&a, &index_options()).expect("index");
        let index_b = CloudIndex::build(&b, &index_options()).expect("index");
        let targets = [PlacedScan { cloud: &a, index: &index_a }];
        let mut options = fit_options();
        options.max_normal_angle = NORMAL_ANGLE;
        // the level is held, so that the heading and the shift pull on each
        // other: the accuracy has to count that
        options.level = FitLevel::Held;
        let start = Pose {
            rotation: Mat3::rot_z(0.01).mul(&truth.rotation),
            shift: truth.shift + Vec3::new(0.05, 0.03, 0.01),
        };
        let outcome = fine_fit(&b, &index_b, &targets, start, &options);
        let result = outcome
            .found()
            .unwrap_or_else(|| panic!("trial {trial}: the fit did not find the answer: {outcome:?}"));
        let e = result.pose.shift - truth.shift;
        errors.push([e.x, e.y, e.z]);
        stated.push([
            result.accuracies.shift[0],
            result.accuracies.shift[1],
            result.accuracies.shift[2],
        ]);
    }
    for (axis, name) in [(0usize, "east"), (1, "north"), (2, "up")] {
        let values: Vec<f64> = errors.iter().map(|e| e[axis]).collect();
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        let scatter = (values.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>()
            / values.len() as f64)
            .sqrt();
        let said = stated.iter().map(|s| s[axis]).sum::<f64>() / stated.len() as f64;
        println!(
            "the {name} error: the real scatter {scatter:.6} m, the accuracy the fit gave {said:.6} m"
        );
        assert!(
            said > 0.6 * scatter,
            "the accuracy the fit gave for {name} is {said} m, but the real scatter is {scatter} m"
        );
    }
}

#[test]
fn a_level_held_fit_keeps_the_heading() {
    // The heading of the scan to place is thrown away when the level is
    // held: the fit reads the heading out of the direction the up axis
    // points, and a level scan stands that straight up, so the heading comes
    // out as zero at every heading but zero.
    for heading in headings() {
        let (result, truth) = fit_at(heading, FitLevel::Held, MethodChoice::PointToPlane, 0.0);
        let (shift, turn) = pose_difference(result.pose, truth);
        assert!(
            shift < 0.005,
            "heading {heading}: the shift is off by {shift} m"
        );
        assert!(
            turn < 0.005,
            "heading {heading}: the turn is off by {turn} rad"
        );
        assert!(
            heading_error(result.pose, truth) < 0.005,
            "heading {heading}: the heading is off"
        );
    }
}

#[test]
fn a_level_held_fit_keeps_the_heading_with_noise() {
    // the same, with 2 mm of noise on the rays
    for heading in headings() {
        let (result, truth) = fit_at(heading, FitLevel::Held, MethodChoice::PointToPlane, 0.002);
        let (shift, turn) = pose_difference(result.pose, truth);
        assert!(
            shift < 0.01,
            "heading {heading}: the shift is off by {shift} m"
        );
        assert!(
            turn < 0.01,
            "heading {heading}: the turn is off by {turn} rad"
        );
    }
}

#[test]
fn a_level_free_fit_keeps_the_heading() {
    // the level free fit has to keep the heading as well
    for heading in headings() {
        let (result, truth) = fit_at(heading, FitLevel::Free, MethodChoice::PointToPlane, 0.0);
        let (shift, turn) = pose_difference(result.pose, truth);
        assert!(
            shift < 0.005,
            "heading {heading}: the shift is off by {shift} m"
        );
        assert!(
            turn < 0.005,
            "heading {heading}: the turn is off by {turn} rad"
        );
    }
}

/// A scan that was not scaled must not be said to have been scaled twice.
///
/// The note was given whenever the scale that would fit the misses was far
/// enough from the scale in use, and that is said of scans that are at the
/// right scale as well. The note is only given when the difference is
/// clearly bigger than the accuracy of the scale that would fit.
#[test]
fn a_scan_that_was_not_scaled_is_not_said_to_have_been() {
    for heading in [0.0, 0.8, 2.147, -1.2] {
        let (a, b, truth) = yard_pair(heading, 0.0);
        let index_a = CloudIndex::build(&a, &index_options()).expect("index");
        let index_b = CloudIndex::build(&b, &index_options()).expect("index");
        let targets = [PlacedScan { cloud: &a, index: &index_a }];
        let mut options = fit_options();
        options.level = FitLevel::Free;
        options.max_normal_angle = NORMAL_ANGLE;
        let outcome = fine_fit(&b, &index_b, &targets, truth, &options);
        let result = outcome.found().unwrap_or_else(|| {
            panic!("heading {heading}: the fit did not find the answer: {outcome:?}")
        });
        for note in &result.notes {
            assert!(
                !note.to_string().contains("scaled twice"),
                "heading {heading}: the scan was not scaled, but the fit says: {note}"
            );
        }
    }
}

/// A scan that was scaled twice must be said to be scaled twice, and the
/// scale that is named must be the scale that would fit the misses.
#[test]
fn a_scan_that_was_scaled_is_said_to_have_been() {
    let scale = 0.9996;
    for heading in [0.0, 0.8] {
        let (a, b, truth) = yard_pair(heading, 0.0);
        // the plan of the scan to place is scaled, as if the scan had been
        // scaled once too often
        let mut points = Vec::new();
        for i in 0..b.len() {
            let p = b.point(i);
            points.push([p.x / scale, p.y / scale, p.z]);
        }
        let b = Cloud::from_f64("second", points, Some(Vec3::ZERO));
        let index_a = CloudIndex::build(&a, &index_options()).expect("index");
        let index_b = CloudIndex::build(&b, &index_options()).expect("index");
        let targets = [PlacedScan { cloud: &a, index: &index_a }];
        let mut options = fit_options();
        options.level = FitLevel::Free;
        options.max_normal_angle = NORMAL_ANGLE;
        let outcome = fine_fit(&b, &index_b, &targets, truth, &options);
        let result = outcome.found().unwrap_or_else(|| {
            panic!("heading {heading}: the fit did not find the answer: {outcome:?}")
        });
        assert!(
            result.notes.iter().any(|n| n.to_string().contains("scaled twice")),
            "heading {heading}: the scan was scaled, but the fit does not say so: {:?}",
            result.notes
        );
        // the scale that is named must be the scale that would fit
        let note = result
            .notes
            .iter()
            .find(|n| n.to_string().contains("a scale of "))
            .unwrap_or_else(|| {
                panic!("heading {heading}: the fit does not name a scale: {:?}", result.notes)
            })
            .to_string();
        let named: f64 = note
            .split("a scale of ")
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|value| value.parse().ok())
            .unwrap_or_else(|| panic!("the note does not name a scale: {note}"));
        assert!(
            (named - scale).abs() < 0.0002,
            "heading {heading}: the scale named is {named}, but the scan was scaled by {scale}"
        );
    }
}

/// The free fit must not stop early: it must come to the same answer as
/// the held fit, and it must have stopped moving when it ended.
///
/// Stopping early left the free fit 13 to 18 mm off in one direction at three
/// of four headings, while the held fit on the same scene was 0.03 mm off.
#[test]
fn a_level_free_fit_stops_when_it_has_found_the_answer() {
    for heading in headings() {
        for method in [MethodChoice::PointToPlane, MethodChoice::PlaneToPlane] {
            let (free, truth) = fit_at(heading, FitLevel::Free, method, 0.0);
            let (held, _) = fit_at(heading, FitLevel::Held, method, 0.0);
            let (free_shift, free_turn) = pose_difference(free.pose, truth);
            let (held_shift, _) = pose_difference(held.pose, truth);
            assert!(
                free_shift < held_shift + 0.005,
                "heading {heading}: the free fit is off by {free_shift} m against {held_shift} m for the held fit"
            );
            assert!(
                free_turn < 0.01,
                "heading {heading}: the free fit turned by {free_turn} rad"
            );
            // the fit must have stopped moving, and not run out of rounds
            let last = free.steps.last().expect("the fit should have steps");
            assert!(
                last.settled,
                "heading {heading}: the fit was still moving when it ran out of rounds"
            );
        }
    }
}

#[test]
fn the_plane_to_plane_measure_is_as_good_as_the_point_to_plane_one() {
    // The plane to plane measure turned the normal of the scan to place
    // with the pose that was stored in the cloud, and not with the pose that
    // was being fitted: the cloud often does not know the pose at all, so
    // the normal was turned the wrong way and the measure was 150 mm out.
    for heading in [0.0, 0.8, 2.147] {
        let (result_p2p, truth) = fit_at(heading, FitLevel::Free, MethodChoice::PlaneToPlane, 0.0);
        let (result_pl, _) = fit_at(heading, FitLevel::Free, MethodChoice::PointToPlane, 0.0);
        let (shift, turn) = pose_difference(result_p2p.pose, truth);
        assert!(
            shift < 0.01,
            "heading {heading}: the plane to plane fit is off by {shift} m"
        );
        assert!(
            turn < 0.01,
            "heading {heading}: the plane to plane fit is off by {turn} rad"
        );
        // and it is no worse than the point to plane measure
        let (shift_pl, _) = pose_difference(result_pl.pose, truth);
        assert!(
            shift < shift_pl * 3.0 + 0.002,
            "heading {heading}: the plane to plane fit is off by {shift} m against {shift_pl} m"
        );
    }
}

#[test]
fn the_plane_to_plane_measure_does_not_need_the_pose_in_the_cloud() {
    // The same fit with the pose of the scan to place put into the cloud
    // beforehand must come to the same answer: the fit may not depend on
    // what the cloud already knows.
    for heading in [0.0, 0.8, 2.147] {
        let (a, b, truth) = yard_pair(heading, 0.0);
        let index_a = CloudIndex::build(&a, &index_options()).expect("index");
        let index_b = CloudIndex::build(&b, &index_options()).expect("index");
        let targets = [PlacedScan { cloud: &a, index: &index_a }];
        let mut options = fit_options();
        options.level = FitLevel::Free;
        options.method = MethodChoice::PlaneToPlane;
        options.max_normal_angle = NORMAL_ANGLE;
        let start = start_from(truth, 0.03, 0.01);

        let without = fine_fit(&b, &index_b, &targets, start, &options);
        let without = without.found().expect("the fit should work");

        // now the same scan, but with the truth in the cloud
        let mut b2 = b.clone();
        b2.set_pose(truth);
        let index_b2 = CloudIndex::build(&b2, &index_options()).expect("index");
        let with = fine_fit(&b2, &index_b2, &targets, start, &options);
        let with = with.found().expect("the fit should work");

        let (s1, t1) = pose_difference(without.pose, truth);
        let (s2, t2) = pose_difference(with.pose, truth);
        assert!(
            (s1 - s2).abs() < 0.002,
            "heading {heading}: the two answers differ by {} m",
            (s1 - s2).abs()
        );
        assert!(
            (t1 - t2).abs() < 0.002,
            "heading {heading}: the two answers differ by {} rad",
            (t1 - t2).abs()
        );
    }
}
