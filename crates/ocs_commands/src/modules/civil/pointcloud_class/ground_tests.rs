// The ground finding checks on clouds whose truth is known.



use super::test_support::{
    bank_height, car, ditch_height, ground_grid, measure, noise_above, noise_below, road_crown_height,
    settings, slope_height, tree, building, Fixture, EASTING, NORTHING,
};
use super::pipeline;

/// Run the whole chain and measure the result.
fn run(fixture: &Fixture) -> super::test_support::Metrics {
    let result = pipeline::run(fixture.points.clone(), &settings());
    measure(
        fixture,
        &result.ground,
        &result.surface,
        settings().csf.threshold.get(),
    )
}

/// Flat ground with trees and noise above and below.
#[test]
fn flat_ground_with_trees() {
    let mut fixture = Fixture::empty();
    fixture.ground_height = Box::new(|_e, _n| 0.0);
    ground_grid(
        &mut fixture,
        |_e, _n| 0.0,
        EASTING,
        NORTHING,
        EASTING + 40.0,
        NORTHING + 40.0,
        1.0,
    );
    for k in 0..4 {
        let e = EASTING + 6.0 + k as f64 * 9.0;
        let n = NORTHING + 8.0 + (k % 2) as f64 * 18.0;
        tree(&mut fixture, e, n, 0.0, 12.0, 2.0);
    }
    let mut rng = super::test_support::Rng::new(7);
    noise_below(&mut fixture, &mut rng, EASTING, NORTHING, 40);
    noise_above(&mut fixture, &mut rng, EASTING, NORTHING, 40);

    let metrics = run(&fixture);
    println!("{}", metrics.line("flat ground"));
    assert!(metrics.ground_share() > 0.98, "ground found: {metrics:?}");
    assert!(metrics.wrong_ground_share() < 0.02, "wrong ground: {metrics:?}");
    assert!(metrics.max_height_error < 0.3, "height error: {metrics:?}");
}

/// A slope of 30 percent with trees.
#[test]
fn slope_of_thirty_percent() {
    let mut fixture = Fixture::empty();
    let height = slope_height(EASTING);
    fixture.ground_height = Box::new(height);
    ground_grid(
        &mut fixture,
        |e, _n| 0.3 * (e - EASTING),
        EASTING,
        NORTHING,
        EASTING + 40.0,
        NORTHING + 40.0,
        1.0,
    );
    for k in 0..4 {
        let e = EASTING + 6.0 + k as f64 * 9.0;
        let n = NORTHING + 8.0 + (k % 2) as f64 * 18.0;
        tree(&mut fixture, e, n, 0.3 * (e - EASTING), 10.0, 2.0);
    }

    let metrics = run(&fixture);
    println!("{}", metrics.line("slope of 30 percent"));
    assert!(metrics.ground_share() > 0.95, "ground found: {metrics:?}");
    assert!(metrics.max_height_error < 0.6, "height error: {metrics:?}");
}

/// A ditch through the ground.
#[test]
fn ditch_in_the_ground() {
    let mut fixture = Fixture::empty();
    let centre = NORTHING + 20.0;
    fixture.ground_height = Box::new(ditch_height(centre));
    ground_grid(
        &mut fixture,
        |_e, n| {
            let d = (n - centre).abs();
            if d < 2.0 {
                -1.5 * (1.0 - d / 2.0)
            } else {
                0.0
            }
        },
        EASTING,
        NORTHING,
        EASTING + 40.0,
        NORTHING + 40.0,
        0.5,
    );

    let metrics = run(&fixture);
    println!("{}", metrics.line("ditch"));
    assert!(metrics.ground_share() > 0.95, "ground found: {metrics:?}");
    assert!(metrics.max_height_error < 0.6, "height error: {metrics:?}");
}

/// A bank above the ground.
#[test]
fn bank_in_the_ground() {
    let mut fixture = Fixture::empty();
    let centre = NORTHING + 20.0;
    fixture.ground_height = Box::new(bank_height(centre));
    ground_grid(
        &mut fixture,
        |_e, n| {
            let d = (n - centre).abs();
            if d < 3.0 {
                2.0 * (1.0 - d / 3.0)
            } else {
                0.0
            }
        },
        EASTING,
        NORTHING,
        EASTING + 40.0,
        NORTHING + 40.0,
        0.5,
    );

    let metrics = run(&fixture);
    println!("{}", metrics.line("bank"));
    assert!(metrics.ground_share() > 0.95, "ground found: {metrics:?}");
    assert!(metrics.max_height_error < 0.6, "height error: {metrics:?}");
}

/// A road with a crown.
#[test]
fn road_with_a_crown() {
    let mut fixture = Fixture::empty();
    let centre = NORTHING + 20.0;
    fixture.ground_height = Box::new(road_crown_height(centre));
    ground_grid(
        &mut fixture,
        |_e, n| {
            let d = (n - centre).abs();
            if d < 4.0 {
                0.25 * (1.0 - (d / 4.0) * (d / 4.0))
            } else {
                0.0
            }
        },
        EASTING,
        NORTHING,
        EASTING + 40.0,
        NORTHING + 40.0,
        0.5,
    );

    let metrics = run(&fixture);
    println!("{}", metrics.line("road with a crown"));
    assert!(metrics.ground_share() > 0.95, "ground found: {metrics:?}");
    assert!(metrics.max_height_error < 0.6, "height error: {metrics:?}");
}

/// A building with a flat and a pitched roof, and two cars.
#[test]
fn building_and_cars() {
    let mut fixture = Fixture::empty();
    fixture.ground_height = Box::new(|_e, _n| 0.0);
    ground_grid(
        &mut fixture,
        |_e, _n| 0.0,
        EASTING,
        NORTHING,
        EASTING + 40.0,
        NORTHING + 40.0,
        1.0,
    );
    building(&mut fixture, EASTING + 10.0, NORTHING + 10.0, 0.0, 12.0, 8.0, 3.0);
    car(&mut fixture, EASTING + 5.0, NORTHING + 30.0, 0.0, 4.0, 2.0, 1.5);
    car(&mut fixture, EASTING + 20.0, NORTHING + 32.0, 0.0, 4.0, 2.0, 1.5);

    let result = pipeline::run(fixture.points.clone(), &settings());
    let metrics = measure(
        &fixture,
        &result.ground,
        &result.surface,
        settings().csf.threshold.get(),
    );
    println!("{}", metrics.line("building and cars"));

    let building_points = fixture
        .truth
        .iter()
        .filter(|truth| **truth == super::Class::Building)
        .count();
    let found_building = result
        .cloud
        .points
        .iter()
        .zip(&fixture.truth)
        .filter(|(point, truth)| {
            **truth == super::Class::Building && point.class == super::Class::Building
        })
        .count();
    println!(
        "building points {} of {} found as building",
        found_building, building_points
    );

    assert!(metrics.ground_share() > 0.97, "ground found: {metrics:?}");
    assert!(metrics.wrong_ground_share() < 0.03, "wrong ground: {metrics:?}");
    assert!(found_building > building_points / 2, "building found: {found_building} of {building_points}");
}
