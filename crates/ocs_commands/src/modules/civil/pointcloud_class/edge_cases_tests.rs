// The odd clouds that a surveyor can hand over.



use super::test_support::{settings, Fixture, EASTING, NORTHING};
use super::pipeline;
use super::points::{Class, Point};

/// Run the chain and make sure it comes back with an answer.
fn run_and_check(points: Vec<Point>, name: &str) {
    let result = pipeline::run(points, &settings());
    let ground = result.ground.iter().filter(|found| **found).count();
    println!(
        "{}: {} points, {} found as ground, {} changes, {:.3} s",
        name,
        result.cloud.points.len(),
        ground,
        result.changes.len(),
        result.report.elapsed.as_secs_f64()
    );
}

/// A cloud with no points at all.
#[test]
fn no_points() {
    run_and_check(Vec::new(), "no points");
}

/// A cloud with a single point.
#[test]
fn one_point() {
    run_and_check(vec![Point::new(EASTING, NORTHING, 0.0)], "one point");
}

/// A cloud where every point has the same height.
#[test]
fn all_points_at_one_height() {
    let points: Vec<Point> = (0..200)
        .map(|k| Point::new(EASTING + k as f64, NORTHING, 5.0))
        .collect();
    run_and_check(points, "all points at one height");
}

/// A cloud with a point that carries no number.
#[test]
fn points_with_no_number() {
    let mut points: Vec<Point> = (0..100)
        .map(|k| Point::new(EASTING + k as f64, NORTHING, 0.0))
        .collect();
    points.push(Point::new(EASTING + 5.0, NORTHING, f64::NAN));
    points.push(Point::new(f64::NAN, NORTHING, 1.0));
    points.push(Point::new(EASTING + 6.0, f64::NAN, 1.0));
    run_and_check(points, "points with no number");
}

/// A cloud that is one kilometre long and one metre wide.
#[test]
fn one_kilometre_long_and_one_metre_wide() {
    let points: Vec<Point> = (0..1000)
        .map(|k| Point::new(EASTING + k as f64, NORTHING, 0.01 * k as f64))
        .collect();
    run_and_check(points, "one kilometre long and one metre wide");
}

/// Two points at the same place.
#[test]
fn two_points_at_the_same_place() {
    let points = vec![
        Point::new(EASTING, NORTHING, 0.0),
        Point::new(EASTING, NORTHING, 0.0),
    ];
    run_and_check(points, "two points at the same place");
}

/// The reclassify brush must be able to undo its work.
#[test]
fn reclassify_can_be_undone() {
    let points: Vec<Point> = (0..10)
        .map(|k| Point::new(EASTING + k as f64, NORTHING, 0.0))
        .collect();
    let mut points = points;
    let polygon = super::reclass::Polygon::new(vec![
        (EASTING - 1.0, NORTHING - 1.0),
        (EASTING + 5.0, NORTHING - 1.0),
        (EASTING + 5.0, NORTHING + 1.0),
        (EASTING - 1.0, NORTHING + 1.0),
    ]);
    let options = super::reclass::ReclassOptions::new(Class::Low);
    let changes = super::reclass::reclassify(&mut points, &polygon, &options);
    assert_eq!(changes.len(), 6);
    assert_eq!(points[6].class, Class::Unclassified);
    super::points::undo_changes(&mut points, &changes);
    assert!(points.iter().all(|point| point.class == Class::Unclassified));
}

/// The brush may only touch the given classes and only between two heights.
#[test]
fn reclassify_can_be_limited() {
    let mut points: Vec<Point> = (0..10)
        .map(|k| Point::new(EASTING + k as f64, NORTHING, k as f64))
        .collect();
    let polygon = super::reclass::Polygon::new(vec![
        (EASTING - 1.0, NORTHING - 1.0),
        (EASTING + 11.0, NORTHING - 1.0),
        (EASTING + 11.0, NORTHING + 1.0),
        (EASTING - 1.0, NORTHING + 1.0),
    ]);

    // Only the points that already carry the given class.
    for point in points.iter_mut().take(3) {
        point.class = Class::Ground;
    }
    let options = super::reclass::ReclassOptions::new(Class::Low).only_classes(vec![Class::Ground]);
    let changes = super::reclass::reclassify(&mut points, &polygon, &options);
    assert_eq!(changes.len(), 3, "only the three ground points");
    assert_eq!(points[5].class, Class::Unclassified);

    // Only the points between the two heights.
    let options = super::reclass::ReclassOptions::new(Class::High).height_range(4.0, 6.0);
    let changes = super::reclass::reclassify(&mut points, &polygon, &options);
    assert_eq!(changes.len(), 3, "the points with the heights 4, 5 and 6");
    assert_eq!(points[4].class, Class::High);
    assert_eq!(points[6].class, Class::High);
    assert_eq!(points[3].class, Class::Unclassified);
    assert_eq!(points[7].class, Class::Unclassified);

    super::points::undo_changes(&mut points, &changes);
    assert_eq!(points[4].class, Class::Unclassified);
}

/// The report must hold the counts, the settings and the time.
#[test]
fn report_holds_counts_settings_and_time() {
    let mut fixture = Fixture::empty();
    fixture.ground_height = Box::new(|_e, _n| 0.0);
    super::test_support::ground_grid(
        &mut fixture,
        |_e, _n| 0.0,
        EASTING,
        NORTHING,
        EASTING + 10.0,
        NORTHING + 10.0,
        1.0,
    );
    let result = pipeline::run(fixture.points.clone(), &settings());
    let text = result.report.to_text();
    let csv = result.report.to_csv();
    assert!(text.contains("ground"));
    assert!(text.contains("cloth resolution"));
    assert!(csv.starts_with("kind,name,value"));
    assert!(csv.contains("class,ground"));
    println!("{}", text);
}
