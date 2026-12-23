// The checks of the review by the senior engineer.
//
// The cloud is the one of the review: a building of 20 by 15 m with a roof
// seven metres above the ground, a tree with a canopy of eight metres, a
// hedge 0.3 to 1.1 m high, a stockpile of 6 m at 35 degrees, a cut batter
// of 3 m at 1:1 and a kerb step of 0.15 m.



use super::pipeline;
use super::points::{Class, Point};

/// The easting the cloud starts at.
const EASTING: f64 = 500_000.0;
/// The northing the cloud starts at.
const NORTHING: f64 = 6_900_000.0;

/// What a point of the cloud really is.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Ground,
    Roof,
    Tree,
    Hedge,
    LowNoise,
    HighNoise,
}

/// The true height of the ground: a gentle fall of two percent, a cut batter
/// of 3 m at 1:1, a kerb step and a stockpile of 6 m at 35 degrees.
fn ground(x: f64, y: f64) -> f64 {
    let mut h = 50.0 + 0.02 * x;
    if x > 80.0 {
        h -= (x - 80.0).min(3.0);
    }
    if y > 60.0 {
        h += 0.15;
    }
    let d = ((x - 30.0).powi(2) + (y - 30.0).powi(2)).sqrt();
    h + (6.0 - d * 0.7).max(0.0)
}

/// A small random number generator, so the test needs no dependency.
struct Rng(u64);

impl Rng {
    /// A generator with a starting number.
    fn new(seed: u64) -> Self {
        Rng(seed)
    }

    /// The next number below one.
    fn next_f64(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The cloud of the review and what every point really is.
fn review_cloud() -> (Vec<Point>, Vec<Kind>) {
    let mut rng = Rng::new(0x9E37_79B9_7F4A_7C15);
    let mut points = Vec::new();
    let mut kinds = Vec::new();
    for _ in 0..40_000 {
        let x = rng.next_f64() * 120.0;
        let y = rng.next_f64() * 100.0;
        let in_building = x > 40.0 && x < 60.0 && y > 50.0 && y < 65.0;
        let tree = ((x - 100.0).powi(2) + (y - 20.0).powi(2)).sqrt() < 4.0;
        let hedge = (y - 80.0).abs() < 0.6 && x < 70.0;
        let (h, kind) = if in_building {
            (ground(x, y) + 7.0 + 0.01 * (x - 40.0), Kind::Roof)
        } else if tree && rng.next_f64() < 0.8 {
            (ground(x, y) + 2.0 + rng.next_f64() * 8.0, Kind::Tree)
        } else if hedge && rng.next_f64() < 0.9 {
            (ground(x, y) + 0.3 + rng.next_f64() * 0.8, Kind::Hedge)
        } else {
            (ground(x, y) + (rng.next_f64() - 0.5) * 0.02, Kind::Ground)
        };
        points.push(Point::new(EASTING + x, NORTHING + y, h));
        kinds.push(kind);
    }
    for _ in 0..30 {
        let x = rng.next_f64() * 120.0;
        let y = rng.next_f64() * 100.0;
        points.push(Point::new(EASTING + x, NORTHING + y, ground(x, y) - 5.0));
        kinds.push(Kind::LowNoise);
        points.push(Point::new(EASTING + x, NORTHING + y, ground(x, y) + 40.0));
        kinds.push(Kind::HighNoise);
    }
    (points, kinds)
}

/// The roof of the building must never be ground.
///
/// The roof stands seven metres above the ground and there is no ground
/// return under the building, so the cloth would fall on the roof and hold
/// it up. The cloth may only rest on the ground.
#[test]
fn a_roof_is_never_ground() {
    let (points, kinds) = review_cloud();
    let result = pipeline::run(points, &super::test_support::settings());
    let roof_ground = result
        .ground
        .iter()
        .zip(&kinds)
        .filter(|(found, kind)| **found && **kind == Kind::Roof)
        .count();
    assert_eq!(roof_ground, 0, "roof points called ground: {roof_ground}");
}

/// The numbers of the run on the cloud of the review.
///
/// The table of the report is written from these numbers.
#[test]
fn the_numbers_of_the_review() {
    let (points, kinds) = review_cloud();
    let result = pipeline::run(points.clone(), &super::test_support::settings());
    let settings = super::test_support::settings();

    let mut found = 0usize;
    let mut wrong = 0usize;
    let mut ambiguous = 0usize;
    let mut hedge_wrong = 0usize;
    let mut hedge_ambiguous = 0usize;
    let mut tree_noise = 0usize;
    for (index, kind) in kinds.iter().enumerate() {
        let is_ground = result.ground[index];
        match kind {
            Kind::Ground => {
                if is_ground {
                    found += 1;
                }
            }
            Kind::Hedge => {
                if is_ground {
                    let h = points[index].h;
                    let above = h
                        - ground(points[index].e - EASTING, points[index].n - NORTHING);
                    if above > settings.csf.threshold.get() {
                        hedge_wrong += 1;
                        wrong += 1;
                    } else {
                        // A point that lies within the threshold of the true
                        // ground cannot be told from the ground by a method
                        // that uses that threshold.
                        hedge_ambiguous += 1;
                        ambiguous += 1;
                    }
                }
            }
            Kind::Tree => {
                if result.cloud.points[index].class == super::points::Class::HighNoise {
                    tree_noise += 1;
                }
            }
            _ => {
                if is_ground {
                    wrong += 1;
                }
            }
        }
    }
    let ground_total = kinds.iter().filter(|kind| **kind == Kind::Ground).count();
    println!(
        "ground found {found} of {ground_total}, wrong ground {wrong}, ambiguous {ambiguous}, hedge wrong {hedge_wrong}, hedge ambiguous {hedge_ambiguous}, tree high noise {tree_noise}"
    );

    let mut sum = 0.0f64;
    let mut count = 0usize;
    let mut worst = (0.0f64, 0.0f64, 0.0f64);
    let mut batter: Vec<(&str, f64)> = Vec::new();
    for i in 0..120 {
        for j in 0..100 {
            let (x, y) = (i as f64 + 0.5, j as f64 + 0.5);
            if x > 39.0 && x < 61.0 && y > 49.0 && y < 66.0 {
                continue;
            }
            if let Some(h) = result.surface.height_at(EASTING + x, NORTHING + y) {
                let d = h - ground(x, y);
                sum += d * d;
                count += 1;
                if d.abs() > worst.0.abs() {
                    worst = (d, x, y);
                }
            }
        }
    }
    println!(
        "surface rms {:.3} worst {:.3} at {:.1},{:.1} over {count} cells",
        (sum / count as f64).sqrt(),
        worst.0,
        worst.1,
        worst.2
    );
    for (x, y, what) in [
        (80.5, 50.0, "top of batter"),
        (82.0, 50.0, "middle of batter"),
        (83.5, 50.0, "foot of batter"),
        (30.0, 30.0, "stockpile top"),
        (34.0, 30.0, "stockpile side"),
        (20.0, 60.2, "kerb"),
    ] {
        let d = result
            .surface
            .height_at(EASTING + x, NORTHING + y)
            .map_or(f64::NAN, |h| h - ground(x, y));
        println!("{what}: {d:.3}");
        batter.push((what, d));
    }
    let mut roof_building = 0usize;
    let mut roof_total = 0usize;
    let mut tree_building = 0usize;
    for (index, kind) in kinds.iter().enumerate() {
        let class = result.cloud.points[index].class;
        let is_building = class == Class::Building;
        match kind {
            Kind::Roof => {
                roof_total += 1;
                if is_building {
                    roof_building += 1;
                }
            }
            Kind::Tree if is_building => tree_building += 1,
            _ => {}
        }
    }
    println!("roof points called building {roof_building} of {roof_total}, tree points called building {tree_building}");

    let mut near_top = 0usize;
    let mut ground_near_top = 0usize;
    let mut heights: Vec<f64> = Vec::new();
    for (index, kind) in kinds.iter().enumerate() {
        let p = points[index];
        let d = ((p.e - EASTING - 30.0).powi(2) + (p.n - NORTHING - 30.0).powi(2)).sqrt();
        if d > 1.5 || *kind != Kind::Ground {
            continue;
        }
        near_top += 1;
        if result.ground[index] {
            ground_near_top += 1;
            heights.push(p.h - ground(p.e - EASTING, p.n - NORTHING));
        }
    }
    heights.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "points within 1.5 m of the top of the stockpile: {near_top}, ground {ground_near_top}, the highest is {:.3} m off",
        heights.last().copied().unwrap_or(0.0)
    );
    println!(
        "under the building {:?} (truth {:.2})",
        result.surface.height_at(EASTING + 50.0, NORTHING + 57.0),
        ground(50.0, 57.0)
    );

    // The batter of the review may not get worse and the top of the
    // stockpile has to be within the threshold of the truth.
    let threshold = settings.csf.threshold.get();
    for (what, d) in &batter {
        if what.contains("batter") {
            assert!(
                d.abs() <= 0.25,
                "the {what} of the batter is {d:.3} m off the truth"
            );
        }
    }
    let top = batter
        .iter()
        .find(|(what, _)| *what == "stockpile top")
        .map(|(_, d)| *d)
        .expect("the top of the stockpile");
    assert!(
        top.abs() <= threshold,
        "the top of the stockpile is {top:.3} m off the truth"
    );
}

/// A roof is a building and the canopy of a tree is not.
///
/// The roof of the building stands seven metres above the ground and lies
/// on one plane. The canopy of the tree is scattered and lies on no plane,
/// so it is no building.
#[test]
fn a_roof_is_a_building_and_a_tree_is_not() {
    let (points, kinds) = review_cloud();
    let result = pipeline::run(points, &super::test_support::settings());
    let mut roof = 0usize;
    let mut roof_building = 0usize;
    let mut tree_building = 0usize;
    for (index, kind) in kinds.iter().enumerate() {
        let is_building = result.cloud.points[index].class == Class::Building;
        match kind {
            Kind::Roof => {
                roof += 1;
                if is_building {
                    roof_building += 1;
                }
            }
            Kind::Tree if is_building => tree_building += 1,
            _ => {}
        }
    }
    assert!(
        roof_building * 10 >= roof * 9,
        "only {roof_building} of {roof} roof points are building"
    );
    assert_eq!(tree_building, 0, "tree points called building: {tree_building}");
}

/// The canopy of a tree is no noise.
///
/// A tree has many neighbours, so it is a tree and no noise, however high it
/// stands above the ground. High noise is for a lonely point high above
/// everything.
#[test]
fn a_tree_is_no_noise() {
    let (points, kinds) = review_cloud();
    let result = pipeline::run(points, &super::test_support::settings());
    let tree_noise = result
        .cloud
        .points
        .iter()
        .zip(&kinds)
        .filter(|(point, kind)| **kind == Kind::Tree && point.class == Class::HighNoise)
        .count();
    assert!(tree_noise <= 5, "tree points called high noise: {tree_noise}");
}
