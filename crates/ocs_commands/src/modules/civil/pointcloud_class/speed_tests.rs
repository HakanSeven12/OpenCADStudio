// How long a million points take, and how much room they need.

use super::buildings::BuildingSettings;
use super::csf::{ClothSettings, PlaneFitSettings, SlopeFitSettings};
use super::height_above_ground::{HeightBand, HeightBands};
use super::noise::NoiseSettings;
use super::params::{
    BuildingFlatness, BuildingMinHeight, BuildingMinPoints, BuildingMinSize, CellSize,
    ClothFitPasses, ClothHeightDifference, ClothIterations, ClothMargin, ClothMinPoints,
    ClothResolution, ClothRigidness,
    ClothSearchRadius, ClothStep, ClothSupportRadius, ClothThreshold, MaxGroundSlope, MinNeighbours,
    NeighbourCount,
    NoiseDrop,
    NoiseHighMargin, NoiseLowMargin, NoiseRounds, Radius, SigmaMultiple,
};
use super::pipeline::PipelineSettings;
use super::points::{Class, Point};
use std::time::Instant;

/// The settings for the big cloud.
fn big_settings() -> PipelineSettings {
    PipelineSettings {
        noise: NoiseSettings {
            neighbours: NeighbourCount::new(8),
            sigma: SigmaMultiple::new(2.5),
            radius: Radius::new(2.0),
            min_neighbours: MinNeighbours::new(3),
            rounds: NoiseRounds::new(3),
            low_margin: NoiseLowMargin::new(0.5),
            high_margin: NoiseHighMargin::new(3.0),
            drop: NoiseDrop::new(1.0),
        },
        csf: ClothSettings {
            resolution: ClothResolution::new(1.0),
            rigidness: ClothRigidness::new(0.5),
            iterations: ClothIterations::new(30),
            step: ClothStep::new(1.0),
            threshold: ClothThreshold::new(0.5),
            search_radius: ClothSearchRadius::new(1.5),
            margin: ClothMargin::new(1.0),
            max_slope: MaxGroundSlope::new(1.0),
            support_radius: ClothSupportRadius::new(1.0),
            slope_fit: Some(SlopeFitSettings {
                height: ClothHeightDifference::new(0.3),
                passes: ClothFitPasses::new(3),
            }),
            plane_fit: Some(PlaneFitSettings {
                radius: Radius::new(2.0),
                min_points: ClothMinPoints::new(6),
                passes: ClothFitPasses::new(3),
            }),
        },
        index_cell: CellSize::new(1.0),
        surface_cell: CellSize::new(1.0),
        bands: HeightBands::new(vec![
            HeightBand::new(0.5, 2.0, Class::Low),
            HeightBand::new(2.0, 5.0, Class::Medium),
            HeightBand::new(5.0, 1_000.0, Class::High),
        ]),
        buildings: BuildingSettings {
            min_height: BuildingMinHeight::new(2.0),
            neighbourhood: Radius::new(2.0),
            flatness: BuildingFlatness::new(0.3),
            min_size: BuildingMinSize::new(6.0),
            min_points: BuildingMinPoints::new(12),
        },
    }
}

/// One million points on the ground, with some trees.
#[test]
fn one_million_points() {
    let easting = 500_000.0;
    let northing = 6_900_000.0;
    let side = 1_000usize;
    let mut points = Vec::with_capacity(side * side);
    for row in 0..side {
        let n = northing + row as f64;
        for column in 0..side {
            let e = easting + column as f64;
            points.push(Point::new(e, n, 0.05 * (column as f64).sin()));
        }
    }
    assert_eq!(points.len(), 1_000_000);

    let point_bytes = points.len() * std::mem::size_of::<Point>();
    let settings = big_settings();
    let started = Instant::now();
    let result = super::pipeline::run(points, &settings);
    let elapsed = started.elapsed();

    let ground = result.ground.iter().filter(|found| **found).count();
    println!(
        "one million points: {:.2} s, {} ground points, {} changes",
        elapsed.as_secs_f64(),
        ground,
        result.changes.len()
    );
    println!("point array {:.1} MB", point_bytes as f64 / 1_048_576.0);
    let index = super::GridIndex::build(
        &result.cloud.points,
        settings.index_cell,
        result.cloud.origin,
    );
    println!("neighbour index {:.1} MB", index.memory_bytes() as f64 / 1_048_576.0);
    println!("ground surface {:.1} MB", result.surface.memory_bytes() as f64 / 1_048_576.0);

    assert!(elapsed.as_secs_f64() < 120.0, "the run took too long");
    assert!(ground > 900_000, "ground found: {ground}");
}
