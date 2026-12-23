//! The volumes between neighbouring sections: the mean of the two end areas
//! times the distance along the alignment, and on a curve the correction for
//! the area's centroid lying off the centre line.
//!
//! The correction: material whose centroid is `c` to the right of the centre
//! line travels `length + c * turn` between the sections, where `turn` is
//! how far the alignment turns between them (radians, positive to the left).
//! For a section that does not change this is Pappus' rule, exact on an arc,
//! a spiral or a mix of both; on a straight the turn is nought and so is the
//! correction.

use std::f64::consts::{PI, TAU};

use super::areas::Areas;
use super::section::Section;

/// The volume between two neighbouring sections.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Step {
    /// The distance along the alignment between them.
    pub length: f64,
    /// How far the alignment turns between them, positive to the left.
    pub turn: f64,
    /// End-area volumes, before the curve correction.
    pub cut: f64,
    pub fill: f64,
    /// What the curve correction adds (negative takes away); nought when
    /// it was not asked for.
    pub cut_correction: f64,
    pub fill_correction: f64,
}

impl Step {
    pub fn cut_total(&self) -> f64 {
        self.cut + self.cut_correction
    }

    pub fn fill_total(&self) -> f64 {
        self.fill + self.fill_correction
    }
}

/// The turn from heading `a` to heading `b`, in -PI..PI.
fn turn(a: f64, b: f64) -> f64 {
    let t = (b - a).rem_euclid(TAU);
    if t > PI { t - TAU } else { t }
}

/// The offset of the centroid of the material between two sections: the
/// two centroids weighted by their areas, so an end with none adds none.
fn centroid(a: f64, ca: Option<f64>, b: f64, cb: Option<f64>) -> f64 {
    let total = a + b;
    if total <= 0.0 {
        return 0.0;
    }
    (a * ca.unwrap_or(0.0) + b * cb.unwrap_or(0.0)) / total
}

/// The volume from section `from` to section `to`, with the areas there.
pub fn step(from: &Section, to: &Section, a: &Areas, b: &Areas, curve: bool) -> Step {
    let length = (to.chainage - from.chainage).abs();
    let turn = turn(from.heading, to.heading);
    let cut = (a.cut + b.cut) / 2.0 * length;
    let fill = (a.fill + b.fill) / 2.0 * length;
    let (mut cut_correction, mut fill_correction) = (0.0, 0.0);
    if curve && length > 0.0 {
        // The end-area volume times (length + c * turn) / length, less itself.
        cut_correction = cut * centroid(a.cut, a.cut_centroid, b.cut, b.cut_centroid) * turn / length;
        fill_correction = fill * centroid(a.fill, a.fill_centroid, b.fill, b.fill_centroid) * turn / length;
    }
    Step { length, turn, cut, fill, cut_correction, fill_correction }
}
