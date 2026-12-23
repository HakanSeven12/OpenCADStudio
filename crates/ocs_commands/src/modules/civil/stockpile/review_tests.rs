//! The review of the stockpile job: the piles of a yard, the toe of every
//! pile, and the volume of each of them.

use super::super::pointcloud_class::params::{CellSize, Radius};
use super::super::pointcloud_class::points::{Class, Point};
use super::test_support::Rng;
use super::base::Base;
use super::params::{GridSpacing, MetresPerUnit, PileMinArea, PileMinHeight, ToeTolerance};
use super::split::{split_pile, split_toe, SplitLine};
use super::toe::{find_piles, index_of, ToeSettings};
use super::volume::{measure, PileResult, VolumeMethod, VolumeSettings};

/// The middle of the yard of the review.
const CENTRE: (f64, f64) = (500000.0, 6900000.0);
/// The level of the ground of the yard at its middle.
const LEVEL: f64 = 20.0;
/// How much the yard falls to the east and to the north.
const SLOPE_EAST: f64 = 0.02;
const SLOPE_NORTH: f64 = -0.01;
/// How far the yard reaches in each direction.
const HALF: f64 = 30.0;

/// A cone of material standing on the ground of the yard.
struct Cone {
    /// The middle of the foot of the cone.
    centre: (f64, f64),
    /// The radius of the foot.
    radius: f64,
    /// The height of the top above the ground.
    height: f64,
}

impl Cone {
    /// The height of the material at a place of the yard.
    fn at(&self, e: f64, n: f64) -> f64 {
        let r = ((e - self.centre.0).powi(2) + (n - self.centre.1).powi(2)).sqrt();
        (self.height * (1.0 - r / self.radius)).max(0.0)
    }

    /// The volume of the cone.
    fn volume(&self) -> f64 {
        std::f64::consts::PI * self.radius * self.radius * self.height / 3.0
    }
}

fn settings() -> ToeSettings {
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

/// The height of the ground of the yard.
fn ground(e: f64, n: f64) -> f64 {
    LEVEL + SLOPE_EAST * (e - CENTRE.0) + SLOPE_NORTH * (n - CENTRE.1)
}

/// The yard of the review: random points, a centimetre off the truth, with
/// the cones of material standing on it.
fn yard(cones: &[Cone], count: usize) -> Vec<Point> {
    let mut rng = Rng::new(99);
    let mut points = Vec::with_capacity(count);
    for _ in 0..count {
        let e = CENTRE.0 + rng.between(-HALF, HALF);
        let n = CENTRE.1 + rng.between(-HALF, HALF);
        let material = cones.iter().map(|c| c.at(e, n)).fold(0.0, f64::max);
        let h = ground(e, n) + material + rng.between(-0.01, 0.01);
        points.push(Point::new(e, n, h).classed(Class::Ground));
    }
    points
}

/// The yard with one oval pile on it: a cone with two radii.
fn oval_yard(count: usize) -> Vec<Point> {
    let mut rng = Rng::new(99);
    let mut points = Vec::with_capacity(count);
    for _ in 0..count {
        let e = CENTRE.0 + rng.between(-HALF, HALF);
        let n = CENTRE.1 + rng.between(-HALF, HALF);
        let r = ((e - CENTRE.0) / 8.0).powi(2) + ((n - CENTRE.1) / 5.0).powi(2);
        let material = (4.0 * (1.0 - r.sqrt())).max(0.0);
        let h = ground(e, n) + material + rng.between(-0.01, 0.01);
        points.push(Point::new(e, n, h).classed(Class::Ground));
    }
    points
}

/// The volume of the material of the cones, counted over the yard itself.
fn truth_of(cones: &[Cone]) -> f64 {
    let step = 0.02;
    let mut total = 0.0;
    let mut x = -HALF;
    while x < HALF {
        let mut y = -HALF;
        while y < HALF {
            let e = CENTRE.0 + x + step / 2.0;
            let n = CENTRE.1 + y + step / 2.0;
            let material = cones.iter().map(|c| c.at(e, n)).fold(0.0, f64::max);
            total += material * step * step;
            y += step;
        }
        x += step;
    }
    total
}

/// The volume of the material of the cones on one side of a line, counted
/// over the yard itself.
fn truth_on_side(cones: &[Cone], line_x: f64, left: bool) -> f64 {
    let step = 0.02;
    let mut total = 0.0;
    let mut x = -HALF;
    while x < HALF {
        let mut y = -HALF;
        while y < HALF {
            let e = CENTRE.0 + x + step / 2.0;
            let n = CENTRE.1 + y + step / 2.0;
            let material = cones.iter().map(|c| c.at(e, n)).fold(0.0, f64::max);
            if (e < line_x) == left {
                total += material * step * step;
            }
            y += step;
        }
        x += step;
    }
    total
}

/// The piles of a yard, measured against the base of the yard.
fn measured(points: &[Point], base: &Base) -> Vec<PileResult> {
    let piles = find_piles(points, base, &settings());
    let index = index_of(points, CellSize::new(1.0)).unwrap();
    piles
        .iter()
        .enumerate()
        .map(|(k, pile)| {
            measure(
                &format!("Pile {}", k + 1),
                points,
                &index,
                base,
                &pile.toe,
                &volume_settings(),
            )
            .unwrap()
        })
        .collect()
}

/// The base of the yard: the plane the ground of it lies in.
fn base() -> Base {
    Base::plane([CENTRE.0, CENTRE.1], LEVEL, SLOPE_EAST, SLOPE_NORTH)
}

#[test]
fn an_oval_pile_on_a_yard_that_falls_has_the_volume_of_the_truth() {
    let points = oval_yard(90_000);
    let base = base();
    let results = measured(&points, &base);
    assert_eq!(results.len(), 1, "{results:?}");
    // An oval cone: a third of pi times the two radii times the height.
    let truth = std::f64::consts::PI * 8.0 * 5.0 * 4.0 / 3.0;
    let error = (results[0].volume_above - truth) / truth;
    println!(
        "oval pile: {} against {truth}, error {error:.4}",
        results[0].volume_above
    );
    assert!(error.abs() < 0.01, "{error}");
    // The plane fitted through the ground at the toe gives the same volume.
    let ring: Vec<Point> = results[0]
        .toe
        .points()
        .iter()
        .map(|point| Point::new(point[0], point[1], ground(point[0], point[1])))
        .collect();
    let fitted = Base::fit_plane_through(&ring, [CENTRE.0, CENTRE.1]).unwrap();
    let index = index_of(&points, CellSize::new(1.0)).unwrap();
    let again = measure(
        "Pile 1",
        &points,
        &index,
        &fitted,
        &results[0].toe,
        &volume_settings(),
    )
    .unwrap();
    let error = (again.volume_above - truth) / truth;
    println!(
        "oval pile with the fitted plane: {}, error {error:.4}",
        again.volume_above
    );
    assert!(error.abs() < 0.01, "{error}");
}

#[test]
fn two_piles_that_touch_make_one_pile_with_the_volume_of_the_two() {
    let cones = [
        Cone {
            centre: (CENTRE.0 - 4.5, CENTRE.1),
            radius: 5.0,
            height: 3.0,
        },
        Cone {
            centre: (CENTRE.0 + 4.5, CENTRE.1),
            radius: 5.0,
            height: 3.0,
        },
    ];
    let points = yard(&cones, 90_000);
    let base = base();
    let results = measured(&points, &base);
    // Two piles that touch are one pile, as a default.
    assert_eq!(results.len(), 1, "{results:?}");
    let truth = truth_of(&cones);
    let error = (results[0].volume_above - truth) / truth;
    println!(
        "two piles that touch: {} against {truth}, error {error:.4}",
        results[0].volume_above
    );
    assert!(error.abs() < 0.01, "{error}");
}

#[test]
fn two_piles_apart_in_one_yard_are_both_found() {
    let cones = [
        Cone {
            centre: (CENTRE.0 - 12.0, CENTRE.1 - 10.0),
            radius: 5.0,
            height: 3.0,
        },
        Cone {
            centre: (CENTRE.0 + 10.0, CENTRE.1 + 12.0),
            radius: 6.0,
            height: 2.5,
        },
    ];
    let points = yard(&cones, 90_000);
    let base = base();
    let results = measured(&points, &base);
    assert_eq!(results.len(), 2, "{results:?}");
    // The piles come in the order they lie in the yard: the western one first.
    for (result, cone) in results.iter().zip(&cones) {
        let centre = result.toe.centre();
        let distance = ((centre[0] - cone.centre.0).powi(2) + (centre[1] - cone.centre.1).powi(2)).sqrt();
        assert!(distance < 1.0, "the pile stands {distance} m from its cone");
        let error = (result.volume_above - cone.volume()) / cone.volume();
        println!(
            "pile of {} m3, truth {}, error {error:.4}",
            result.volume_above,
            cone.volume()
        );
        assert!(error.abs() < 0.01, "{error}");
    }
}

#[test]
fn a_line_cuts_the_toe_of_a_pile_in_two() {
    let cones = [
        Cone {
            centre: (CENTRE.0 - 4.5, CENTRE.1),
            radius: 5.0,
            height: 3.0,
        },
        Cone {
            centre: (CENTRE.0 + 4.5, CENTRE.1),
            radius: 5.0,
            height: 3.0,
        },
    ];
    let points = yard(&cones, 90_000);
    let base = base();
    let results = measured(&points, &base);
    assert_eq!(results.len(), 1, "{results:?}");
    let toe = &results[0].toe;
    // The surveyor draws a line between the two cones.
    let line = SplitLine::new(
        [CENTRE.0, CENTRE.1 - 8.0],
        [CENTRE.0, CENTRE.1 + 8.0],
    )
    .unwrap();
    let (left, right) = split_toe(toe, &line).unwrap();
    println!(
        "the toe of {} m2 is cut into {} m2 and {} m2",
        toe.area(),
        left.area(),
        right.area()
    );
    // The two halves cover the whole toe.
    assert!(
        (left.area() + right.area() - toe.area()).abs() < toe.area() * 1e-9,
        "{} and {} against {}",
        left.area(),
        right.area(),
        toe.area()
    );
    // Each half lies on its own side of the line.
    assert!(
        left.points().iter().all(|point| line.side(*point) >= 0.0),
        "the left half lies on the right of the line"
    );
    assert!(
        right.points().iter().all(|point| line.side(*point) <= 0.0),
        "the right half lies on the left of the line"
    );
}

#[test]
fn a_line_splits_the_volume_of_a_pile_into_two_that_add_up() {
    let cones = [
        Cone {
            centre: (CENTRE.0 - 4.5, CENTRE.1),
            radius: 5.0,
            height: 3.0,
        },
        Cone {
            centre: (CENTRE.0 + 4.5, CENTRE.1),
            radius: 5.0,
            height: 3.0,
        },
    ];
    let points = yard(&cones, 90_000);
    let base = base();
    let results = measured(&points, &base);
    assert_eq!(results.len(), 1, "{results:?}");
    let whole = &results[0];
    // The surveyor draws a line between the two cones.
    let line = SplitLine::new(
        [CENTRE.0, CENTRE.1 - 8.0],
        [CENTRE.0, CENTRE.1 + 8.0],
    )
    .unwrap();
    let index = index_of(&points, CellSize::new(1.0)).unwrap();
    let split = split_pile(
        "Pile 1",
        &points,
        &index,
        &base,
        &whole.toe,
        &line,
        &volume_settings(),
    )
    .unwrap();
    let left = split.left.volume_above;
    let right = split.right.volume_above;
    let total = whole.volume_above;
    println!("the pile of {total} m3 is split into {left} m3 and {right} m3");
    // The two halves add up to the whole pile.
    assert!(
        (left + right - total).abs() < total * 1e-6,
        "{left} and {right} against {total}"
    );
    // Each half has the volume of its own cone.
    for (result, cone) in [(&split.left, &cones[0]), (&split.right, &cones[1])] {
        let error = (result.volume_above - cone.volume()) / cone.volume();
        println!(
            "half of {} m3, truth {}, error {error:.4}",
            result.volume_above,
            cone.volume()
        );
        assert!(error.abs() < 0.02, "{error}");
    }
    // The report of the two halves names them apart.
    assert_eq!(split.left.name, "Pile 1 left");
    assert_eq!(split.right.name, "Pile 1 right");
}

#[test]
fn five_piles_in_one_yard_are_all_found_with_their_own_volume() {
    let cones = [
        Cone {
            centre: (CENTRE.0 - 18.0, CENTRE.1 - 18.0),
            radius: 4.0,
            height: 2.0,
        },
        Cone {
            centre: (CENTRE.0, CENTRE.1 - 20.0),
            radius: 5.0,
            height: 3.0,
        },
        Cone {
            centre: (CENTRE.0 + 18.0, CENTRE.1 - 12.0),
            radius: 3.5,
            height: 1.5,
        },
        Cone {
            centre: (CENTRE.0 - 14.0, CENTRE.1 + 14.0),
            radius: 6.0,
            height: 2.5,
        },
        Cone {
            centre: (CENTRE.0 + 16.0, CENTRE.1 + 16.0),
            radius: 4.5,
            height: 3.5,
        },
    ];
    let points = yard(&cones, 45_000);
    let base = base();
    let results = measured(&points, &base);
    assert_eq!(results.len(), 5, "{results:?}");
    for cone in &cones {
        // The pile of the cone is the one whose toe lies nearest to it.
        let result = results
            .iter()
            .min_by(|a, b| {
                let distance = |result: &PileResult| {
                    let centre = result.toe.centre();
                    ((centre[0] - cone.centre.0).powi(2) + (centre[1] - cone.centre.1).powi(2)).sqrt()
                };
                distance(a).total_cmp(&distance(b))
            })
            .unwrap();
        let error = (result.volume_above - cone.volume()) / cone.volume();
        println!(
            "pile of {} m3, truth {}, error {error:.4}",
            result.volume_above,
            cone.volume()
        );
        assert!(error.abs() < 0.02, "{error}");
    }
}

#[test]
fn a_line_splits_two_piles_of_different_sizes_into_two_that_add_up() {
    let cones = [
        Cone {
            centre: (CENTRE.0 - 4.5, CENTRE.1),
            radius: 5.0,
            height: 3.0,
        },
        Cone {
            centre: (CENTRE.0 + 4.0, CENTRE.1),
            radius: 5.0,
            height: 2.0,
        },
    ];
    let points = yard(&cones, 90_000);
    let base = base();
    let results = measured(&points, &base);
    // Two piles that touch are one pile, as a default.
    assert_eq!(results.len(), 1, "{results:?}");
    let whole = &results[0];
    // The surveyor draws a line between the two cones.
    let line_x = CENTRE.0 - 0.25;
    let line = SplitLine::new([line_x, CENTRE.1 - 8.0], [line_x, CENTRE.1 + 8.0]).unwrap();
    let index = index_of(&points, CellSize::new(1.0)).unwrap();
    let split = split_pile(
        "Pile 1",
        &points,
        &index,
        &base,
        &whole.toe,
        &line,
        &volume_settings(),
    )
    .unwrap();
    let left = split.left.volume_above;
    let right = split.right.volume_above;
    let total = whole.volume_above;
    println!("the pile of {total} m3 is split into {left} m3 and {right} m3");
    // The two halves add up to the whole pile.
    assert!(
        (left + right - total).abs() < total * 1e-6,
        "{left} and {right} against {total}"
    );
    // Each half has the volume of the material on its own side of the line.
    for (result, left_side) in [(&split.left, true), (&split.right, false)] {
        let truth = truth_on_side(&cones, line_x, left_side);
        let error = (result.volume_above - truth) / truth;
        println!(
            "half of {} m3, truth {truth}, error {error:.4}",
            result.volume_above
        );
        assert!(error.abs() < 0.02, "{error}");
    }
}

#[test]
fn a_line_that_misses_the_pile_is_refused() {
    let cones = [Cone {
        centre: (CENTRE.0 - 4.5, CENTRE.1),
        radius: 5.0,
        height: 3.0,
    }];
    let points = yard(&cones, 90_000);
    let base = base();
    let results = measured(&points, &base);
    assert_eq!(results.len(), 1, "{results:?}");
    let toe = &results[0].toe;
    // A line well away from the pile does not cut it.
    let line = SplitLine::new(
        [CENTRE.0 + 20.0, CENTRE.1 - 8.0],
        [CENTRE.0 + 20.0, CENTRE.1 + 8.0],
    )
    .unwrap();
    let error = split_toe(toe, &line).unwrap_err();
    println!("the line is refused: {error}");
    assert!(error.to_string().contains("twice"), "{error}");
}
