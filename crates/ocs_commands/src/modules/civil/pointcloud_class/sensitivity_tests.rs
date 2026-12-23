// How much the settings of the cloth matter for the ground share.
//
// The cloth hangs a little under the ground on a slope. How much depends on
// the radius in which the points hold up a cloth node: the wider that
// radius is, the deeper the cloth sinks into a slope. These checks measure
// that, so that the numbers in the report can be repeated.



use super::test_support::{measure, settings, Fixture, EASTING, NORTHING};
use super::params::ClothSearchRadius;

/// A ditch through the ground.
fn ditch() -> Fixture {
    let mut fixture = Fixture::empty();
    let centre = NORTHING + 20.0;
    fixture.ground_height = Box::new(super::test_support::ditch_height(centre));
    super::test_support::ground_grid(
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
    fixture
}

/// A bank above the ground.
fn bank() -> Fixture {
    let mut fixture = Fixture::empty();
    let centre = NORTHING + 20.0;
    fixture.ground_height = Box::new(super::test_support::bank_height(centre));
    super::test_support::ground_grid(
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
    fixture
}

/// The ground share of a scene with a different search radius.
fn measure_with_radius(fixture: &Fixture, radius: f64) -> super::test_support::Metrics {
    measure_with(fixture, radius, true)
}

/// The ground share of a scene, with the plane fit on or off.
fn measure_with(fixture: &Fixture, radius: f64, plane_fit: bool) -> super::test_support::Metrics {
    let mut run_settings = settings();
    run_settings.csf.search_radius = ClothSearchRadius::new(radius);
    if !plane_fit {
        run_settings.csf.plane_fit = None;
    }
    let result = super::pipeline::run(fixture.points.clone(), &run_settings);
    measure(
        fixture,
        &result.ground,
        &result.surface,
        run_settings.csf.threshold.get(),
    )
}

/// The search radius decides how deep the cloth sinks into a slope.
#[test]
fn the_search_radius_matters_on_a_breach() {
    let ditch = ditch();
    let bank = bank();
    for radius in [0.5, 1.0, 1.5] {
        for plane_fit in [true, false] {
            let ditch_metrics = measure_with(&ditch, radius, plane_fit);
            let bank_metrics = measure_with(&bank, radius, plane_fit);
            println!(
                "search radius {:.1} m, plane fit {}: ditch {}, bank {}",
                radius,
                if plane_fit { "on" } else { "off" },
                ditch_metrics.line("ditch"),
                bank_metrics.line("bank")
            );
        }
    }
    // A radius of the size of the cloth resolution keeps the cloth near the
    // ground on the steepest of the two scenes.
    let tight = measure_with_radius(&ditch, 0.5);
    assert!(
        tight.ground_share() > 0.99,
        "the ditch with a tight radius: {tight:?}"
    );
}
