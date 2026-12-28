//! Helpers shared by the tests: scans made by the scanner in `scene`, and
//! the settings the tests use.

use ocs_cloud_align::cloud::{Cloud, IndexOptions, Pose};
use ocs_cloud_align::fine_fit::{
    FitLevel, FineFitOptions, MethodChoice, RobustKind, RobustOptions,
};
use ocs_cloud_align::math::{Mat3, Vec3};
use ocs_cloud_align::points_fit::ScaleMode;
use crate::scene::{scan, ScanSettings, Scene};

/// How a scan is made.
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    pub position: Vec3,
    pub heading: f64,
    pub seed: u64,
    pub noise: f64,
    pub step: f64,
    pub horizontal_fov: f64,
    pub vertical_fov: f64,
    pub max_range: f64,
}

impl Plan {
    /// A plan for a scan of a street: looking north, with a little noise.
    pub fn street(position: Vec3, heading: f64, seed: u64) -> Plan {
        Plan {
            position,
            heading,
            seed,
            noise: 0.0,
            step: 0.5_f64.to_radians(),
            horizontal_fov: 120.0_f64.to_radians(),
            vertical_fov: 70.0_f64.to_radians(),
            max_range: 60.0,
        }
    }

    fn settings(&self) -> ScanSettings {
        ScanSettings {
            position: self.position,
            heading: self.heading,
            horizontal_fov: self.horizontal_fov,
            vertical_fov: self.vertical_fov,
            step: self.step,
            max_range: self.max_range,
            noise: self.noise,
            seed: self.seed,
        }
    }
}

/// A scan of the scene, and the pose it really has.
pub fn make_scan(scene: &Scene, name: &str, plan: &Plan) -> (Cloud, Pose) {
    let points = scan(scene, &plan.settings());
    let arr: Vec<[f64; 3]> = points.iter().map(|p| p.to_array()).collect();
    let mut cloud = Cloud::from_f64(name, arr, Some(Vec3::ZERO));
    let pose = Pose {
        rotation: Mat3::rot_z(plan.heading),
        shift: plan.position,
    };
    cloud.set_pose(pose);
    (cloud, pose)
}

/// A scan of the scene, and the pose it really has, but the pose is NOT
/// put into the cloud: the fit has to find it.
pub fn make_scan_without_pose(scene: &Scene, name: &str, plan: &Plan) -> (Cloud, Pose) {
    let points = scan(scene, &plan.settings());
    let arr: Vec<[f64; 3]> = points.iter().map(|p| p.to_array()).collect();
    let cloud = Cloud::from_f64(name, arr, Some(Vec3::ZERO));
    let pose = Pose {
        rotation: Mat3::rot_z(plan.heading),
        shift: plan.position,
    };
    (cloud, pose)
}

/// The settings for the index the fit searches.
pub fn index_options() -> IndexOptions {
    IndexOptions {
        leaf_size: 16,
        normal_radius: Some(0.8),
        min_neighbours: 4,
    }
}

/// The settings of a fine fit, with the numbers the tests use.
pub fn fit_options() -> FineFitOptions {
    FineFitOptions {
        search_start: 2.0,
        search_step: 0.4,
        search_end: 0.1,
        max_iterations: 30,
        level: FitLevel::Free,
        scale: ScaleMode::Held(1.0),
        robust: RobustOptions {
            kind: RobustKind::Tukey,
            factor: 2.5,
            min_spread: 0.01,
        },
        min_overlap_share: 0.2,
        max_miss: 0.05,
        thin_ratio: 0.25,
        method: MethodChoice::Auto,
        max_flatness: None,
        weak_slide_accuracy: 0.05,
        weak_turn_accuracy: 0.001,
        min_move: 1e-6,
        min_turn: 1e-7,
        max_move: 5.0,
        max_turn: 0.2,
        grow_slope: 0.0002,
        max_normal_angle: 0.05,
        max_lean: 0.001,
        clear_factor: 3.0,
        min_hold: 30.0,
        max_unsettled_move: 0.001,
        see_through: Some(ocs_cloud_align::see_through::SeeThroughOptions {
            angle: 1.0_f64.to_radians(),
            margin: 0.05,
            spacing: 0.1,
            max_share: 0.05,
        }),
        other_positions: None,
    }
}

/// How far apart two poses are: the shift in metres and the turn in radians.
#[allow(dead_code)]
pub fn pose_difference(a: Pose, b: Pose) -> (f64, f64) {
    let shift = (a.shift - b.shift).norm();
    let turn = a.rotation.transpose().mul(&b.rotation).to_rotation_vector().norm();
    (shift, turn)
}

/// The settings of the search for other places.
pub fn other_positions() -> ocs_cloud_align::positions::OtherPositionsOptions {
    ocs_cloud_align::positions::OtherPositionsOptions {
        reach: 12.0,
        step: 0.25,
        sample: 1500,
        same_place: 0.5,
        same_turn: 0.05,
        max_tries: 12,
        clear_share: 0.005,
        clear_times: 3.0,
        leave_out: 2,
        thing_gap: 0.3,
        rival_share: 0.5,
        pick_accuracy: None,
    }
}

/// The settings of a fine fit that also looks for other places.
pub fn compare_options() -> FineFitOptions {
    FineFitOptions { other_positions: Some(other_positions()), ..fit_options() }
}
