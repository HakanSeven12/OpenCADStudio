// A pile of material on flat ground.
//
// The top of a pile has to be found within the threshold of the cloth. A
// pile is turned upside down into a narrow pit, and the cloth has to reach
// the bottom of it.



use super::csf;
use super::points::Point;
use super::surface::GroundSurface;

/// A flat ground with a cone of points on it.
///
/// The cone rises to the given height with the given grade, so the slope of
/// the pile is known.
fn cone_cloud(height: f64, grade: f64) -> (Vec<Point>, f64) {
    let radius = height / grade;
    let spacing = 0.25;
    let half = radius + 6.0;
    let mut points = Vec::new();
    let mut e = -half;
    while e <= half {
        let mut n = -half;
        while n <= half {
            let d = (e * e + n * n).sqrt();
            let h = if d < radius {
                height * (1.0 - d / radius)
            } else {
                0.0
            };
            points.push(Point::new(500_000.0 + e, 6_900_000.0 + n, 100.0 + h));
            n += spacing;
        }
        e += spacing;
    }
    (points, radius)
}

/// The true height of the pile at a distance from its top.
fn truth(distance: f64, height: f64, grade: f64) -> f64 {
    let radius = height / grade;
    100.0 + if distance < radius {
        height * (1.0 - distance * grade / height)
    } else {
        0.0
    }
}

/// The height of the cloth at the top of a pile.
///
/// The pile of the test stands in the middle of the cloud.
fn top_of_pile(height: f64, grade: f64) -> (f64, f64) {
    let settings = super::test_support::settings();
    let (points, _) = cone_cloud(height, grade);
    let result = csf::filter_ground(&points, &settings.csf);
    let cloth = result.cloth.as_ref().expect("a cloth");
    let level = cloth
        .height_at(500_000.0, 6_900_000.0)
        .expect("the cloth knows the top of the pile");
    (level, truth(0.0, height, grade))
}

/// The top of the pile is within the threshold of the truth.
///
/// The cloth rests on the lowest point of its neighbourhood when the point
/// below it is taken. That point is a good deal lower than the top of a
/// pile, so the top of the pile is lost.
#[test]
fn the_top_of_a_pile_is_found() {
    let settings = super::test_support::settings();
    let threshold = settings.csf.threshold.get();
    for (height, grade) in [(3.0f64, 0.7f64), (6.0, 0.7), (12.0, 0.7), (6.0, 1.0)] {
        let (level, truth) = top_of_pile(height, grade);
        let error = (level - truth).abs();
        assert!(
            error <= threshold,
            "the top of a pile of {height} m at grade {grade} is {error:.3} m off, the truth is {truth:.3} m and the cloth is {level:.3} m"
        );
    }
}

/// The points on the top of a pile are ground.
///
/// The ground surface is made from the points that the cloth found. If the
/// top of the pile is not ground, the surface of the pile is too low and a
/// surveyor reads the wrong volume.
#[test]
fn the_points_on_a_pile_are_ground() {
    let settings = super::test_support::settings();
    let threshold = settings.csf.threshold.get();
    for (height, grade) in [(3.0f64, 0.7f64), (6.0, 0.7), (12.0, 0.7), (6.0, 1.0)] {
        let (points, radius) = cone_cloud(height, grade);
        let result = csf::filter_ground(&points, &settings.csf);
        let ground_points: Vec<Point> = points
            .iter()
            .zip(&result.ground)
            .filter(|(_, is_ground)| **is_ground)
            .map(|(point, _)| *point)
            .collect();
        let surface = GroundSurface::from_ground_points(&ground_points, settings.surface_cell);
        let level = surface
            .height_at(500_000.0, 6_900_000.0)
            .expect("the surface knows the top of the pile");
        // The surface is a grid of one metre cells and holds the mean height
        // of the ground points of a cell. On a pile the mean of a cell lies
        // below the top, because the pile falls away over the cell.
        let cell = settings.surface_cell.get();
        let limit = threshold + grade * cell / 2.0;
        let error = (level - truth(0.0, height, grade)).abs();
        println!(
            "pile {height} m at grade {grade}: the surface at the top is {error:.3} m off"
        );
        assert!(
            error <= limit,
            "the surface of a pile of {height} m at grade {grade} is {error:.3} m off at the top"
        );
        let mut near_top = 0;
        let mut ground_near_top = 0;
        for (point, is_ground) in points.iter().zip(&result.ground) {
            let d = ((point.e - 500_000.0).powi(2) + (point.n - 6_900_000.0).powi(2)).sqrt();
            if d > radius / 8.0 {
                continue;
            }
            near_top += 1;
            if *is_ground {
                ground_near_top += 1;
            }
        }
        assert!(
            ground_near_top * 10 >= near_top * 9,
            "only {ground_near_top} of {near_top} points on the top of a pile of {height} m are ground"
        );
    }
}
