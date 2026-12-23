//! The cloud of a drone: the points are random, they are a few
//! centimetres off the truth, and the yard holds vegetation and a vehicle.

use super::super::pointcloud_class::params::{CellSize, Radius};
use super::super::pointcloud_class::points::{Class, Point};
use super::test_support::{drone_cone, drone_ground, tree, vehicle, Rng, CENTRE, LEVEL};
use super::base::Base;
use super::params::{GridSpacing, MetresPerUnit, PileMinArea, PileMinHeight, ToeTolerance};
use super::toe::{find_piles, index_of, surface_of, ToeSettings};
use super::volume::{measure, VolumeMethod, VolumeSettings};

/// The volume of the cone the tests measure.
const TRUTH: f64 = std::f64::consts::PI * 6.0 * 6.0 * 4.0 / 3.0;

fn toe_settings() -> ToeSettings {
    ToeSettings {
        min_height: PileMinHeight::new(0.5),
        min_area: PileMinArea::new(10.0),
        tolerance: ToeTolerance::new(0.05),
        link_radius: Radius::new(2.0),
        cell: CellSize::new(1.0),
        context_radius: Radius::new(4.0),
    }
}

fn volume_settings() -> VolumeSettings {
    VolumeSettings {
        method: VolumeMethod::Auto,
        context_radius: Radius::new(4.0),
        grid_spacing: GridSpacing::new(0.5),
        unit: MetresPerUnit::new(1.0),
        density: None,
    }
}

/// The ground points of a cloud: the ones the survey has found.
fn ground_of(points: &[Point]) -> Vec<Point> {
    points
        .iter()
        .filter(|point| point.class == Class::Ground)
        .copied()
        .collect()
}

/// How far the surface of the pile is from the truth in the places
/// between the points: the place on the surface is asked for and the true
/// height of the cone is known there.
fn surface_error(cloud: &[Point]) -> f64 {
    let ground = ground_of(cloud);
    let pile: Vec<Point> = ground
        .iter()
        .filter(|point| point.h > LEVEL + 0.05 && point.h < LEVEL + 4.0)
        .copied()
        .collect();
    let surface = surface_of(&pile).unwrap();
    let elevations = surface.elevations();
    let mut rng = Rng::new(3);
    let mut worst: f64 = 0.0;
    for _ in 0..500 {
        let e = CENTRE.0 + rng.between(-6.0, 6.0);
        let n = CENTRE.1 + rng.between(-6.0, 6.0);
        let r = ((e - CENTRE.0).powi(2) + (n - CENTRE.1).powi(2)).sqrt();
        if r > 5.9 {
            continue;
        }
        let truth = LEVEL + 4.0 * (1.0 - r / 6.0);
        if let Some(height) = elevations.at(e, n) {
            worst = worst.max((height - truth).abs());
        }
    }
    worst
}

/// The error of the volume of the cone of the cloud, against the truth.
fn error_of(cloud: &[Point]) -> f64 {
    let ground = ground_of(cloud);
    let base = Base::flat(LEVEL);
    let piles = find_piles(&ground, &base, &toe_settings());
    assert_eq!(piles.len(), 1, "{piles:?}");
    let index = index_of(&ground, CellSize::new(1.0)).unwrap();
    let result = measure("Pile 1", &ground, &index, &base, &piles[0].toe, &volume_settings()).unwrap();
    (result.volume_above - TRUTH) / TRUTH
}

#[test]
fn a_drone_cloud_gives_the_volume_of_the_pile() {
    let mut cloud = drone_ground(CENTRE, 20.0, 0.4, 0.02, 6.0, 7);
    cloud.extend(drone_cone(CENTRE, 6.0, 4.0, 0.3, 0.02, 11));
    // A tree and a vehicle in the yard, near the pile.
    cloud.extend(tree((CENTRE.0 + 11.0, CENTRE.1 - 9.0), 2.5, 6.0, 13));
    cloud.extend(vehicle((CENTRE.0 - 12.0, CENTRE.1 + 7.0), 4.5, 1.8, 1.6, 17));
    let ground = ground_of(&cloud);
    let base = Base::flat(LEVEL);
    let piles = find_piles(&ground, &base, &toe_settings());
    assert_eq!(piles.len(), 1, "{piles:?}");
    let index = index_of(&ground, CellSize::new(1.0)).unwrap();
    let result = measure("Pile 1", &ground, &index, &base, &piles[0].toe, &volume_settings()).unwrap();
    let error = (result.volume_above - TRUTH) / TRUTH;
    println!("drone: {} against {TRUTH}, error {error:.4}", result.volume_above);
    println!("drone toe area {}, method {:?}", result.toe_area, result.method);
    assert!(error.abs() < 0.05, "{error}");
    assert!(result.complete, "the surface does not cover the whole toe");
}

#[test]
fn the_error_falls_as_the_points_come_closer() {
    let mut clean = Vec::new();
    let mut drone = Vec::new();
    let mut surfaces = Vec::new();
    for spacing in [0.5, 0.2, 0.1] {
        // The same yard without the noise: what is left is the error of the
        // surface between the points.
        let mut quiet = drone_ground(CENTRE, 14.0, spacing, 0.0, 6.0, 7);
        quiet.extend(drone_cone(CENTRE, 6.0, 4.0, spacing, 0.0, 11));
        let quiet_error = error_of(&quiet);
        let quiet_surface = surface_error(&quiet);
        // The yard as a drone sees it: random places and noise.
        let mut noisy = drone_ground(CENTRE, 14.0, spacing, 0.02, 6.0, 7);
        noisy.extend(drone_cone(CENTRE, 6.0, 4.0, spacing, 0.02, 11));
        let noisy_error = error_of(&noisy);
        let noisy_surface = surface_error(&noisy);
        println!(
            "spacing {spacing} m: volume without noise {quiet_error:.4}, with noise {noisy_error:.4}; the surface off by {quiet_surface:.4} m without noise and {noisy_surface:.4} m with noise"
        );
        clean.push(quiet_error.abs());
        drone.push(noisy_error.abs());
        surfaces.push(quiet_surface);
    }
    // The error of the surface between the points falls with the spacing.
    assert!(surfaces[2] < surfaces[0], "{surfaces:?}");
    assert!(clean[2] < clean[0], "{clean:?}");
    // The noise of the cloud rules the volume, so the error of a drone
    // cloud stays about the same.
    assert!(drone.iter().all(|error| *error < 0.02), "{drone:?}");
}
