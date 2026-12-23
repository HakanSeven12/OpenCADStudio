// The checks of the noise search.



use super::test_support::{settings, Fixture, EASTING, NORTHING};
use super::noise;
use super::params::{
    MinNeighbours, NeighbourCount, NoiseDrop, NoiseHighMargin, NoiseLowMargin, NoiseRounds,
    Radius, SigmaMultiple,
};
use super::points::{Class, Point};
use super::surface::GroundSurface;

/// A flat cloud of points with a few odd ones in it.
fn cloud_with_oddities() -> (Vec<Point>, Vec<Class>, Vec<bool>) {
    let mut points = Vec::new();
    let mut truth = Vec::new();
    let mut suspect = Vec::new();
    let mut e = EASTING;
    while e <= EASTING + 20.0 {
        let mut n = NORTHING;
        while n <= NORTHING + 20.0 {
            points.push(Point::new(e, n, 0.0));
            truth.push(Class::Ground);
            suspect.push(false);
            n += 1.0;
        }
        e += 1.0;
    }
    // A point that floats far above the cloud.
    points.push(Point::new(EASTING + 10.0, NORTHING + 10.0, 40.0));
    truth.push(Class::HighNoise);
    suspect.push(true);
    // A point that hangs below the cloud.
    points.push(Point::new(EASTING + 12.0, NORTHING + 8.0, -6.0));
    truth.push(Class::LowNoise);
    suspect.push(true);
    (points, truth, suspect)
}

/// The far away point must be found by the outlier search.
#[test]
fn statistical_outliers_find_a_far_point() {
    let (points, truth, _) = cloud_with_oddities();
    let settings = settings();
    let cloud = super::PointCloud::new(points.clone());
    let index = super::GridIndex::build(&cloud.points, settings.index_cell, cloud.origin);
    let outliers = noise::statistical_outliers(
        &cloud.points,
        &index,
        settings.noise.neighbours,
        settings.noise.sigma,
        settings.noise.radius,
        settings.noise.rounds,
    );
    let found = outliers
        .iter()
        .zip(&truth)
        .filter(|(outlier, class)| **outlier && **class == Class::HighNoise)
        .count();
    assert_eq!(found, 1, "the point above the cloud must be found");
}

/// The point that hangs below the cloud must be found.
#[test]
fn low_outliers_find_a_point_below_the_ground() {
    let (points, truth, _) = cloud_with_oddities();
    let settings = settings();
    let cloud = super::PointCloud::new(points.clone());
    let index = super::GridIndex::build(&cloud.points, settings.index_cell, cloud.origin);
    let low = noise::low_outliers(
        &cloud.points,
        &index,
        settings.noise.neighbours,
        settings.noise.radius,
        settings.noise.drop,
    );
    let found = low
        .iter()
        .zip(&truth)
        .filter(|(outlier, class)| **outlier && **class == Class::LowNoise)
        .count();
    assert_eq!(found, 1, "the point below the ground must be found");
}

/// A lone point has too few neighbours and is found.
#[test]
fn isolated_points_find_a_lone_point() {
    let (points, _, _) = cloud_with_oddities();
    let settings = settings();
    let cloud = super::PointCloud::new(points.clone());
    let index = super::GridIndex::build(&cloud.points, settings.index_cell, cloud.origin);
    let isolated = noise::isolated_points(
        &cloud.points,
        &index,
        settings.noise.radius,
        settings.noise.min_neighbours,
    );
    assert!(isolated[isolated.len() - 2], "the floating point is alone");
    assert!(isolated[isolated.len() - 1], "the point below is alone");
    assert!(!isolated[0], "a point in the grid is not alone");
}

/// The noise below the ground and the noise above it get their classes.
#[test]
fn classify_noise_gives_the_two_noise_classes() {
    let (points, truth, suspect) = cloud_with_oddities();
    let settings = settings();
    let ground: Vec<Point> = points
        .iter()
        .zip(&truth)
        .filter(|(_, class)| **class == Class::Ground)
        .map(|(point, _)| *point)
        .collect();
    let surface = GroundSurface::from_ground_points(&ground, settings.surface_cell);

    // The two odd points are alone, the points of the grid are not.
    let alone: Vec<bool> = truth
        .iter()
        .map(|class| *class != Class::Ground)
        .collect();
    let mut points = points;
    let changes = noise::classify_noise(&mut points, &surface, &suspect, &alone, &settings.noise);
    assert_eq!(changes.len(), 2);
    let high = points
        .iter()
        .filter(|point| point.class == Class::HighNoise)
        .count();
    let low = points.iter().filter(|point| point.class == Class::LowNoise).count();
    assert_eq!(high, 1);
    assert_eq!(low, 1);
}

/// The settings of the noise search must be usable on their own.
#[test]
fn noise_settings_can_be_built_by_hand() {
    let settings = noise::NoiseSettings {
        neighbours: NeighbourCount::new(4),
        sigma: SigmaMultiple::new(1.5),
        radius: Radius::new(1.0),
        min_neighbours: MinNeighbours::new(2),
        rounds: NoiseRounds::new(2),
        low_margin: NoiseLowMargin::new(0.2),
        high_margin: NoiseHighMargin::new(1.0),
        drop: NoiseDrop::new(0.5),
    };
    assert_eq!(settings.neighbours.get(), 4);
    assert_eq!(settings.rounds.get(), 2);
    assert!(settings.describe().len() >= 8);
}

/// The fixture must give a cloud whose truth is known.
#[test]
fn fixture_truth_is_known() {
    let mut fixture = Fixture::empty();
    fixture.ground_height = Box::new(|_e, _n| 0.0);
    super::test_support::ground_grid(
        &mut fixture,
        |_e, _n| 0.0,
        EASTING,
        NORTHING,
        EASTING + 5.0,
        NORTHING + 5.0,
        1.0,
    );
    assert_eq!(fixture.truth.len(), fixture.points.len());
    assert!(fixture.truth.iter().all(|class| *class == Class::Ground));
}
