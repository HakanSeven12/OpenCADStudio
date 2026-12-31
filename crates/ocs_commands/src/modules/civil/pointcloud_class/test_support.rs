// Made-up clouds with a known class for every point.
//
// Every cloud is built from a ground height function, so the true height of
// the ground is known everywhere and the true class of every point is known.
//
// Each test file uses only part of this, so the unused parts are allowed.

#![allow(dead_code)]


use super::buildings::BuildingSettings;
use super::csf::{ClothSettings, PlaneFitSettings, SlopeFitSettings};
use super::height_above_ground::{HeightBand, HeightBands};
use super::noise::NoiseSettings;
use super::params::{
    BuildingFlatness, BuildingMinHeight, BuildingMinPoints, BuildingMinSize, CellSize,
    ClothFitPasses, ClothHeightDifference, ClothIterations, ClothMargin, ClothMinPoints,
    ClothResolution, ClothRigidness,
    ClothSearchRadius, ClothStep, ClothSupportRadius, ClothThreshold, MaxGroundSlope, MinNeighbours,
    NeighbourCount, NoiseDrop,
    NoiseHighMargin, NoiseLowMargin, NoiseRounds, Radius, SigmaMultiple,
};
use super::pipeline::{run_watched, PipelineResult, PipelineSettings};
use super::points::{Class, Point};
use super::surface::GroundSurface;
use super::watch::Watch;

/// The easting the test clouds start at, so that the numbers are of real size.
pub const EASTING: f64 = 500_000.0;
/// The northing the test clouds start at.
pub const NORTHING: f64 = 6_900_000.0;

/// The bands the test clouds use for the vegetation.
pub const BANDS: [(f64, f64); 3] = [(0.5, 2.0), (2.0, 5.0), (5.0, 20.0)];

/// The class a height above the ground belongs to.
pub fn vegetation_class(height_above_ground: f64) -> Class {
    if height_above_ground < BANDS[0].0 {
        return Class::Unclassified;
    }
    for (i, band) in BANDS.iter().enumerate() {
        if height_above_ground < band.1 {
            return match i {
                0 => Class::Low,
                1 => Class::Medium,
                _ => Class::High,
            };
        }
    }
    Class::High
}

/// A cloud of points and the truth about them.
pub struct Fixture {
    /// The points.
    pub points: Vec<Point>,
    /// The true class of every point.
    pub truth: Vec<Class>,
    /// The true height of the ground at any position.
    pub ground_height: Box<dyn Fn(f64, f64) -> f64>,
}

impl Fixture {
    /// A cloud with nothing in it.
    pub fn empty() -> Self {
        Self {
            points: Vec::new(),
            truth: Vec::new(),
            ground_height: Box::new(|_, _| 0.0),
        }
    }

    /// Add a point with the class it really has.
    pub fn push(&mut self, point: Point, truth: Class) {
        self.points.push(point);
        self.truth.push(truth);
    }
}

/// A small random number generator, so the tests do not need a dependency.
pub struct Rng(u64);

impl Rng {
    /// A generator with a starting number.
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// The next number below one.
    pub fn next_f64(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
    }

    /// A number between two values.
    pub fn between(&mut self, low: f64, high: f64) -> f64 {
        low + self.next_f64() * (high - low)
    }
}

/// The ground of an area, sampled on a grid.
pub fn ground_grid(
    fixture: &mut Fixture,
    height: impl Fn(f64, f64) -> f64,
    from_e: f64,
    from_n: f64,
    to_e: f64,
    to_n: f64,
    spacing: f64,
) {
    let mut e = from_e;
    while e <= to_e {
        let mut n = from_n;
        while n <= to_n {
            fixture.push(Point::new(e, n, height(e, n)), Class::Ground);
            n += spacing;
        }
        e += spacing;
    }
}

/// A slope of 30 percent, rising towards the east.
pub fn slope_height(origin_e: f64) -> impl Fn(f64, f64) -> f64 {
    move |e, _n| 0.3 * (e - origin_e)
}

/// A ditch that runs along the east direction.
pub fn ditch_height(origin_n: f64) -> impl Fn(f64, f64) -> f64 {
    move |_e, n| {
        let d = (n - origin_n).abs();
        if d < 2.0 {
            -1.5 * (1.0 - d / 2.0)
        } else {
            0.0
        }
    }
}

/// A bank that runs along the east direction.
pub fn bank_height(origin_n: f64) -> impl Fn(f64, f64) -> f64 {
    move |_e, n| {
        let d = (n - origin_n).abs();
        if d < 3.0 {
            2.0 * (1.0 - d / 3.0)
        } else {
            0.0
        }
    }
}

/// A road with a crown: the middle is higher than the sides.
pub fn road_crown_height(origin_n: f64) -> impl Fn(f64, f64) -> f64 {
    move |_e, n| {
        let d = (n - origin_n).abs();
        if d < 4.0 {
            0.25 * (1.0 - (d / 4.0) * (d / 4.0))
        } else {
            0.0
        }
    }
}

/// A tree: a cone of points above the ground.
pub fn tree(fixture: &mut Fixture, e: f64, n: f64, ground: f64, height: f64, radius: f64) {
    let levels = 6;
    for level in 1..=levels {
        let t = level as f64 / levels as f64;
        let z = ground + height * t;
        let r = radius * (1.0 - t);
        let around = 10;
        for k in 0..around {
            let angle = 2.0 * std::f64::consts::PI * k as f64 / around as f64;
            fixture.push(
                Point::new(e + r * angle.cos(), n + r * angle.sin(), z),
                vegetation_class(z - ground),
            );
        }
    }
}

/// A building: a box with a flat roof over one half and a pitched roof over
/// the other half.
pub fn building(
    fixture: &mut Fixture,
    e: f64,
    n: f64,
    ground: f64,
    length: f64,
    width: f64,
    wall: f64,
) {
    let half_width = width / 2.0;
    let steps = 6;
    // The walls.
    for k in 0..steps {
        let z = ground + wall * k as f64 / steps as f64;
        for side in [-1.0f64, 1.0] {
            for m in 0..steps * 2 {
                let x = m as f64 / (steps * 2) as f64 * length;
                fixture.push(
                    Point::new(e + x, n + side * half_width, z),
                    Class::Building,
                );
            }
        }
        for end in [0.0f64, length] {
            for m in 0..steps * 2 {
                let y = m as f64 / (steps * 2) as f64 * width - half_width;
                fixture.push(Point::new(e + end, n + y, z), Class::Building);
            }
        }
    }
    // The flat roof over the first half.
    for a in 0..steps * 2 {
        for b in 0..steps * 2 {
            let x = a as f64 / (steps * 2) as f64 * length / 2.0;
            let y = b as f64 / (steps * 2) as f64 * width - half_width;
            fixture.push(
                Point::new(e + x, n + y, ground + wall),
                Class::Building,
            );
        }
    }
    // The pitched roof over the second half.
    let ridge = wall + 2.0;
    for a in 0..steps * 2 {
        for b in 0..steps * 2 {
            let x = length / 2.0 + a as f64 / (steps * 2) as f64 * length / 2.0;
            let y = b as f64 / (steps * 2) as f64 * width - half_width;
            let z = ground + wall + (ridge - wall) * (1.0 - (y / half_width).abs());
            fixture.push(Point::new(e + x, n + y, z), Class::Building);
        }
    }
}

/// A car: a small box on the ground.
pub fn car(
    fixture: &mut Fixture,
    e: f64,
    n: f64,
    ground: f64,
    length: f64,
    width: f64,
    height: f64,
) {
    let half_width = width / 2.0;
    let steps = 3;
    for k in 0..steps {
        let z = ground + height * k as f64 / steps as f64;
        for m in 0..steps * 3 {
            let x = m as f64 / (steps * 3) as f64 * length;
            for side in [-1.0f64, 1.0] {
                fixture.push(
                    Point::new(e + x, n + side * half_width, z),
                    Class::Unclassified,
                );
            }
        }
        for end in [0.0f64, length] {
            for m in 0..steps * 2 {
                let y = m as f64 / (steps * 2) as f64 * width - half_width;
                fixture.push(Point::new(e + end, n + y, z), Class::Unclassified);
            }
        }
    }
}

/// Points that hang below the ground.
pub fn noise_below(fixture: &mut Fixture, rng: &mut Rng, e0: f64, n0: f64, count: usize) {
    for _ in 0..count {
        let e = rng.between(e0, e0 + 40.0);
        let n = rng.between(n0, n0 + 40.0);
        let ground = (fixture.ground_height)(e, n);
        fixture.push(
            Point::new(e, n, ground - rng.between(1.5, 5.0)),
            Class::LowNoise,
        );
    }
}

/// Points that float above everything.
pub fn noise_above(fixture: &mut Fixture, rng: &mut Rng, e0: f64, n0: f64, count: usize) {
    for _ in 0..count {
        let e = rng.between(e0, e0 + 40.0);
        let n = rng.between(n0, n0 + 40.0);
        let ground = (fixture.ground_height)(e, n);
        fixture.push(
            Point::new(e, n, ground + rng.between(25.0, 45.0)),
            Class::HighNoise,
        );
    }
}

/// The settings the tests run with.
pub fn settings() -> PipelineSettings {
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
            resolution: ClothResolution::new(0.5),
            rigidness: ClothRigidness::new(0.5),
            iterations: ClothIterations::new(50),
            step: ClothStep::new(1.0),
            threshold: ClothThreshold::new(0.5),
            search_radius: ClothSearchRadius::new(1.5),
            margin: ClothMargin::new(1.0),
            max_slope: MaxGroundSlope::new(1.0),
            support_radius: ClothSupportRadius::new(0.7),
            object_height: BuildingMinHeight::new(2.0),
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
            HeightBand::new(BANDS[0].0, BANDS[1].0, Class::Low),
            HeightBand::new(BANDS[1].0, BANDS[2].0, Class::Medium),
            HeightBand::new(BANDS[2].0, 1_000.0, Class::High),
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

/// What the tests measured.
#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    /// How many of the true ground points were found.
    pub ground_found: usize,
    /// How many true ground points there are.
    pub ground_total: usize,
    /// How many points that are not ground were called ground and stand
    /// clear of the true ground by more than the threshold.
    pub other_called_ground: usize,
    /// How many points that are not ground there are.
    pub other_total: usize,
    /// How many points that are not ground were called ground and lie within
    /// the threshold of the true ground, so that no threshold method could
    /// tell them apart from the ground.
    pub ambiguous_ground: usize,
    /// The largest difference between the ground that was found and the truth.
    pub max_height_error: f64,
}

impl Metrics {
    /// The share of the ground points that were found.
    pub fn ground_share(&self) -> f64 {
        if self.ground_total == 0 {
            return 1.0;
        }
        self.ground_found as f64 / self.ground_total as f64
    }

    /// The share of the other points that were wrongly called ground.
    pub fn wrong_ground_share(&self) -> f64 {
        if self.other_total == 0 {
            return 0.0;
        }
        self.other_called_ground as f64 / self.other_total as f64
    }

    /// A line for the report.
    pub fn line(&self, name: &str) -> String {
        format!(
            "{}: ground {:.1}% ({} of {}), wrong ground {:.2}% ({} of {}), ambiguous {}, height error {:.3} m",
            name,
            self.ground_share() * 100.0,
            self.ground_found,
            self.ground_total,
            self.wrong_ground_share() * 100.0,
            self.other_called_ground,
            self.other_total,
            self.ambiguous_ground,
            self.max_height_error
        )
    }
}

/// Measure the result against the truth.
pub fn measure(
    fixture: &Fixture,
    ground: &[bool],
    surface: &GroundSurface,
    ambiguity: f64,
) -> Metrics {
    let mut ground_found = 0;
    let mut ground_total = 0;
    let mut other_called_ground = 0;
    let mut other_total = 0;
    let mut ambiguous_ground = 0;
    let mut max_height_error = 0.0f64;

    for (index, truth) in fixture.truth.iter().enumerate() {
        let point = fixture.points[index];
        if *truth == Class::Ground {
            ground_total += 1;
            if ground[index] {
                ground_found += 1;
            }
            if let Some(level) = surface.height_at(point.e, point.n) {
                let error = (level - (fixture.ground_height)(point.e, point.n)).abs();
                max_height_error = max_height_error.max(error);
            }
        } else {
            other_total += 1;
            if ground[index] {
                // A point that lies within the threshold of the true ground
                // cannot be told apart from the ground by a method that uses
                // that threshold, so it is counted apart from the errors.
                let true_height = (fixture.ground_height)(point.e, point.n);
                if point.h - true_height <= ambiguity {
                    ambiguous_ground += 1;
                } else {
                    other_called_ground += 1;
                }
            }
        }
    }

    Metrics {
        ground_found,
        ground_total,
        other_called_ground,
        other_total,
        ambiguous_ground,
        max_height_error,
    }
}

/// The whole chain on a cloud of points, watched by nobody.
pub fn run(points: Vec<Point>, settings: &PipelineSettings) -> PipelineResult {
    // A watch that is never stopped always comes back with a result.
    run_watched(points, settings, &Watch::never())
        .expect("a run that nobody can stop always ends with a result")
}
