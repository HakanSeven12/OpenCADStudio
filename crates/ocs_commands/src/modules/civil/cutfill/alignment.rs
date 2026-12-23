//! The line the road labels are placed along.

use std::f64::consts::TAU;

use ocs_survey::conform::string::DesignString;

/// A point on an alignment and the direction of travel there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoadPoint {
    pub east: f64,
    pub north: f64,
    /// The unit direction of travel, anticlockwise from east.
    pub direction: [f64; 2],
}

/// A line the road labels are placed along.
///
/// The program has its own lines, arcs and spirals; this is the small door
/// they come through: where the line is and which way it runs at a chainage.
pub trait Alignment {
    /// The chainage the line starts at.
    fn start(&self) -> f64;
    /// The chainage the line ends at.
    fn end(&self) -> f64;
    /// The point and the direction of travel at a chainage; none outside the
    /// line.
    fn at(&self, chainage: f64) -> Option<RoadPoint>;
    /// How fast the line turns there (one over the radius), positive when it
    /// turns left. The default works it out from the direction either side of
    /// the chainage. At the first and the last chainage of the line the
    /// direction a metre outside it does not exist, so the side that does
    /// exist is used.
    fn curvature(&self, chainage: f64) -> f64 {
        const STEP: f64 = 1.0;
        let here = self.at(chainage);
        let before = self.at(chainage - STEP);
        let after = self.at(chainage + STEP);
        match (before, after) {
            (Some(b), Some(a)) => turn_between(b.direction, a.direction, 2.0 * STEP),
            (None, Some(a)) => here.map_or(0.0, |h| turn_between(h.direction, a.direction, STEP)),
            (Some(b), None) => here.map_or(0.0, |h| turn_between(b.direction, h.direction, STEP)),
            _ => 0.0,
        }
    }
}

/// How far a line turns between two directions, per metre: positive when it
/// turns left.
fn turn_between(from: [f64; 2], to: [f64; 2], distance: f64) -> f64 {
    let a = from[1].atan2(from[0]);
    let b = to[1].atan2(to[0]);
    let mut turn = b - a;
    while turn > std::f64::consts::PI {
        turn -= TAU;
    }
    while turn < -std::f64::consts::PI {
        turn += TAU;
    }
    turn / distance
}

impl Alignment for DesignString {
    fn start(&self) -> f64 {
        0.0
    }

    fn end(&self) -> f64 {
        self.length()
    }

    fn at(&self, chainage: f64) -> Option<RoadPoint> {
        if chainage < 0.0 || chainage > self.length() {
            return None;
        }
        let (point, direction) = DesignString::at(self, chainage);
        Some(RoadPoint { east: point[0], north: point[1], direction })
    }
}

/// The left of a direction of travel: a quarter turn anticlockwise.
pub fn left_of(direction: [f64; 2]) -> [f64; 2] {
    [-direction[1], direction[0]]
}

/// The right of a direction of travel: a quarter turn clockwise.
pub fn right_of(direction: [f64; 2]) -> [f64; 2] {
    [direction[1], -direction[0]]
}

/// The angle of a direction of travel, anticlockwise from east, in degrees.
pub fn heading_of(direction: [f64; 2]) -> f64 {
    direction[1].atan2(direction[0]).to_degrees()
}
