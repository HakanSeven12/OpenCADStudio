//! Helpers for the tests: survey coordinates, roads to work on, made-up
//! ground, and a small generator of made-up numbers.

#![allow(dead_code)]

use super::alignment::{Alignment, RoadPoint};
use ocs_survey::conform::string::Vertex;
use ocs_tin::{Tin, Vector3};

use super::String3d;

/// Easting of the test site.
pub const E: f64 = 500_000.0;

/// Northing of the test site.
pub const N: f64 = 6_900_000.0;

/// A straight road running north.
pub struct Straight {
    pub from: f64,
    pub to: f64,
}

impl Straight {
    pub fn new(from: f64, to: f64) -> Straight {
        Straight { from, to }
    }
}

impl Alignment for Straight {
    fn start(&self) -> f64 {
        self.from
    }

    fn end(&self) -> f64 {
        self.to
    }

    fn at(&self, chainage: f64) -> Option<RoadPoint> {
        if chainage < self.from || chainage > self.to {
            return None;
        }
        Some(RoadPoint {
            east: E,
            north: N + chainage,
            direction: [0.0, 1.0],
        })
    }
}

/// A circular curve turning to the left.
pub struct Curve {
    pub from: f64,
    pub to: f64,
    pub radius: f64,
    pub east: f64,
    pub north: f64,
    pub direction: [f64; 2],
}

impl Alignment for Curve {
    fn start(&self) -> f64 {
        self.from
    }

    fn end(&self) -> f64 {
        self.to
    }

    fn at(&self, chainage: f64) -> Option<RoadPoint> {
        if chainage < self.from || chainage > self.to {
            return None;
        }
        // The centre of the curve is to the left of the way it runs.
        let centre = [
            self.east + self.radius * -self.direction[1],
            self.north + self.radius * self.direction[0],
        ];
        let start = (self.north - centre[1]).atan2(self.east - centre[0]);
        let phi = start + (chainage - self.from) / self.radius;
        Some(RoadPoint {
            east: centre[0] + self.radius * phi.cos(),
            north: centre[1] + self.radius * phi.sin(),
            direction: [-phi.sin(), phi.cos()],
        })
    }
}

/// A string through the points (east, north, level).
pub fn string(name: &str, points: &[(f64, f64, f64)]) -> String3d {
    let vertices: Vec<Vertex> = points
        .iter()
        .map(|(east, north, level)| Vertex {
            east: *east,
            north: *north,
            level: *level,
            bulge: 0.0,
        })
        .collect();
    String3d::new(name, vertices).expect("the test string is made")
}

/// Level ground of a given size, as a surface.
pub fn flat(centre_east: f64, centre_north: f64, size: f64, step: f64, level: f64) -> Tin {
    let n = (size / step) as usize;
    let half = size / 2.0;
    let mut vertices = Vec::new();
    for r in 0..=n {
        for c in 0..=n {
            vertices.push(Vector3::new(
                centre_east - half + step * c as f64,
                centre_north - half + step * r as f64,
                level,
            ));
        }
    }
    let at = |c: usize, r: usize| r * (n + 1) + c;
    let mut triangles = Vec::new();
    let mut drawn = Vec::new();
    for r in 0..n {
        for c in 0..n {
            triangles.push([at(c, r), at(c + 1, r), at(c + 1, r + 1)]);
            triangles.push([at(c, r), at(c + 1, r + 1), at(c, r + 1)]);
            drawn.extend([true, true]);
        }
    }
    Tin {
        vertices,
        triangles,
        drawn,
    }
}

/// The length of the chainages the pieces and the gaps of a line cover
/// together: it must be the length of the start line.
pub fn covered(line: &super::ExtendedLine) -> f64 {
    let mut total = 0.0;
    for piece in &line.pieces {
        let first = piece.points.first().map(|p| p.chainage).unwrap_or(0.0);
        let last = piece.points.last().map(|p| p.chainage).unwrap_or(0.0);
        total += last - first;
    }
    for gap in &line.gaps {
        total += gap.to - gap.from;
    }
    total
}

/// The check that every test that makes a line does: the pieces and the
/// gaps together cover the start line once, to a millimetre.
pub fn check_cover(line: &super::ExtendedLine, length: f64) {
    let covered = covered(line);
    assert!(
        (covered - length).abs() <= 0.001,
        "the pieces and the gaps cover {covered} m of the {length} m of the start line: {:?}",
        line.gaps
    );
}

/// A small generator of made-up numbers, so that a check is the same every
/// time it is run.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    /// The next number: between minus one and one.
    pub fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let mixed = (self.0 >> 11) as f64 / (1u64 << 53) as f64;
        mixed * 2.0 - 1.0
    }

    /// A number between `low` and `high`.
    pub fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * (self.next() + 1.0) / 2.0
    }
}
