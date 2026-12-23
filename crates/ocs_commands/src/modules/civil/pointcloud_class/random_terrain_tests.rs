// A second check of the cloth on made-up random terrain.



use super::test_support::{measure, settings, tree, Fixture, EASTING, NORTHING};
use super::pipeline;

/// A terrain made of a few waves with random phases.
fn random_terrain(seed: u64) -> Box<dyn Fn(f64, f64) -> f64> {
    let mut rng = super::test_support::Rng::new(seed);
    let mut waves = Vec::new();
    for _ in 0..6 {
        let length = rng.between(30.0, 90.0);
        let angle = rng.between(0.0, std::f64::consts::PI);
        let phase = rng.between(0.0, 2.0 * std::f64::consts::PI);
        let height = rng.between(0.3, 1.6);
        waves.push((length, angle, phase, height));
    }
    let height_fn = move |e: f64, n: f64| {
        let x = e - EASTING;
        let y = n - NORTHING;
        let mut h = 0.0;
        for (length, angle, phase, height) in &waves {
            let d = x * angle.cos() + y * angle.sin();
            h += height * (2.0 * std::f64::consts::PI * d / length + phase).sin();
        }
        h
    };
    Box::new(height_fn)
}

/// The cloth on terrain that was made up at random.
#[test]
fn cloth_on_random_terrain() {
    let height_fn = random_terrain(2024);
    let mut fixture = Fixture::empty();
    fixture.ground_height = height_fn;

    let mut rng = super::test_support::Rng::new(99);
    let mut e = EASTING;
    while e <= EASTING + 80.0 {
        let mut n = NORTHING;
        while n <= NORTHING + 80.0 {
            fixture.push(
                super::Point::new(e, n, (fixture.ground_height)(e, n)),
                super::Class::Ground,
            );
            n += 1.0;
        }
        e += 1.0;
    }
    for _ in 0..12 {
        let x = rng.between(EASTING + 3.0, EASTING + 77.0);
        let y = rng.between(NORTHING + 3.0, NORTHING + 77.0);
        let ground = (fixture.ground_height)(x, y);
        tree(&mut fixture, x, y, ground, rng.between(6.0, 15.0), 2.0);
    }
    let result = pipeline::run(fixture.points.clone(), &settings());
    let metrics = measure(
        &fixture,
        &result.ground,
        &result.surface,
        settings().csf.threshold.get(),
    );
    println!("{}", metrics.line("random terrain"));

    assert!(metrics.ground_share() > 0.9, "ground found: {metrics:?}");
    assert!(metrics.wrong_ground_share() < 0.05, "wrong ground: {metrics:?}");
    assert!(metrics.max_height_error < 1.5, "height error: {metrics:?}");
}
