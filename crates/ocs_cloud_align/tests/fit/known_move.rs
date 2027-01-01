//! A made-up cloud is moved by a known amount, gets noise of its own, and has
//! to be found again: near zero and at coordinates the size of a map grid.

use ocs_cloud_align::cloud::{Cloud, CloudIndex, Pose};
use ocs_cloud_align::fine_fit::{fit, FineFitOutcome, FitLevel, PlacedScan};
use ocs_cloud_align::math::{Mat3, Vec3};
use ocs_cloud_align::points_fit::{fit as rough_fit, LevelMode, PointPair, RoughOptions, ScaleMode};

use crate::common::{compare_options, index_options, make_scan_without_pose, Plan};
use crate::scene::{self, Rng};

/// The noise of each point, in metres, one sigma along each axis.
const NOISE: f64 = 0.002;

/// The cloud seen in a street, and what it takes to put a moved copy back.
struct Moved {
    fixed: Cloud,
    copy: Cloud,
    /// Points of the copy and where they belong, without any noise.
    pairs: Vec<PointPair>,
}

/// The street at `at`, and a copy of it turned by `turn`, shifted and with
/// its plan at true size: `scale` brings that back to the grid.
fn moved(at: Vec3, scale: f64, scanner_known: bool) -> Moved {
    let mut plan = Plan::street(Vec3::new(0.0, -12.0, 1.6), 0.3, 11);
    plan.horizontal_fov = 360f64.to_radians();
    plan.step = 0.75f64.to_radians();
    let (seen, _) = make_scan_without_pose(&scene::street(), "street", &plan);
    let mut rng = Rng::new(77);
    let mut noisy = |p: Vec3| p + Vec3::new(rng.normal(), rng.normal(), rng.normal()) * NOISE;
    // the known move, and the one that takes it back
    let (turn, shift) = (Mat3::rot_z(37f64.to_radians()), Vec3::new(812.4, -655.1, 12.75));
    let place = |p: Vec3| at + Vec3::new(p.x * scale, p.y * scale, p.z);
    let away = |p: Vec3| turn.mul_vec(p) + shift;
    let points = seen.points();
    let fixed: Vec<[f64; 3]> = points.iter().map(|p| noisy(place(*p)).to_array()).collect();
    let copy: Vec<[f64; 3]> = points.iter().map(|p| noisy(away(*p)).to_array()).collect();
    let known = |p: Vec3| scanner_known.then_some(p);
    Moved {
        fixed: Cloud::placed("fixed", fixed, known(place(Vec3::ZERO))),
        copy: Cloud::from_f64("moved", copy, known(away(Vec3::ZERO))),
        pairs: points.iter().step_by(points.len() / 50).map(|p| PointPair::new(away(*p), place(*p))).collect(),
    }
}

/// The rough start from three picks that are each some centimetres out.
fn picked(m: &Moved, scale: f64) -> Pose {
    let out = [Vec3::new(0.06, -0.04, 0.03), Vec3::new(-0.05, 0.05, -0.02), Vec3::new(0.02, 0.07, 0.04)];
    let pairs: Vec<PointPair> =
        [3, 21, 40].iter().zip(out).map(|(&i, e)| PointPair::new(m.pairs[i].source, m.pairs[i].target + e)).collect();
    let options = RoughOptions {
        scale: ScaleMode::Held(scale),
        level: LevelMode::Held,
        heading: None,
        source_origin: m.copy.origin(),
        excluded: Vec::new(),
        outlier_sigma: 3.0,
    };
    rough_fit(&pairs, &options).expect("a rough start").pose
}

fn found_again(at: Vec3, scale: f64, scanner_known: bool) {
    let mut m = moved(at, scale, scanner_known);
    let start = picked(&m, scale);
    let ia = CloudIndex::build(&m.fixed, &index_options()).expect("index");
    let ib = CloudIndex::build(&m.copy, &index_options()).expect("index");
    let mut options = compare_options();
    options.level = FitLevel::Held;
    options.scale = ScaleMode::Held(scale);
    if !scanner_known {
        // the air cannot be checked then, so other places cannot be ruled out
        options.other_positions = None;
    }
    let outcome = fit(&m.copy, &ib, &[PlacedScan { cloud: &m.fixed, index: &ia }], start, &options);
    let FineFitOutcome::Found(result) = outcome else { panic!("not found: {outcome:?}") };
    let miss = |m: &Moved| m.pairs.iter().map(|p| (m.copy.world_point(p.source) - p.target).norm()).fold(0.0, f64::max);
    m.copy.set_scale_value(scale);
    m.copy.set_pose(start);
    let before = miss(&m);
    m.copy.set_pose(result.pose);
    let after = miss(&m);
    println!("at {at:?}, scale {scale}, scanner known {scanner_known}: {:.1} mm off, then {:.2} mm", before * 1e3, after * 1e3);
    assert!(before > 0.02, "the start gave it away: {before} m");
    assert!(after < 0.001, "the worst point is {after} m off");
    assert_eq!(result.scale, scale, "a held scale is not touched");
}

const NEAR_ZERO: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
const GRID: Vec3 = Vec3 { x: 500_000.0, y: 6_900_000.0, z: 40.0 };

#[test]
fn a_moved_cloud_is_found_again() {
    found_again(NEAR_ZERO, 1.0, true);
}

#[test]
fn a_moved_cloud_is_found_again_at_map_grid_coordinates() {
    found_again(GRID, 1.0, true);
}

#[test]
fn a_moved_cloud_without_its_scanner_is_found_again_at_map_grid_coordinates() {
    found_again(GRID, 1.0, false);
}

/// The copy has true sizes and the fixed cloud is in the grid: east and north
/// get the typed factor, the heights stay as they are.
#[test]
fn a_moved_cloud_is_found_again_with_a_held_plan_scale() {
    found_again(GRID, 0.9996, true);
}
