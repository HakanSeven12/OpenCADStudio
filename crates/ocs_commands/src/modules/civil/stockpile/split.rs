//! Splitting a pile with a line the surveyor draws.
//!
//! Two piles that touch each other are one pile, as a default. The
//! surveyor who wants them apart draws a line between them, and the pile is
//! cut in two along that line: each side keeps its own toe and its own
//! volume, and the two volumes add up to the volume of the whole pile.

use super::base::Base;
use super::toe::Outline;
use super::volume::{self, PileResult, VolumeSettings};
use super::Error;
use super::super::pointcloud_class::points::{GridIndex, Point};

/// The line the surveyor draws between two piles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitLine {
    /// The start of the line.
    pub start: [f64; 2],
    /// The end of the line.
    pub end: [f64; 2],
}

impl SplitLine {
    /// A line from the start to the end.
    pub fn new(start: [f64; 2], end: [f64; 2]) -> Result<Self, Error> {
        if (end[0] - start[0]).hypot(end[1] - start[1]) <= 0.0 {
            return Err(Error("the line has no length".into()));
        }
        Ok(SplitLine { start, end })
    }

    /// How far a place lies to the left of the line: positive on the left
    /// of the line when it is walked from the start to the end, negative on
    /// the right, zero on the line.
    pub fn side(&self, place: [f64; 2]) -> f64 {
        let (dx, dy) = (self.end[0] - self.start[0], self.end[1] - self.start[1]);
        dx * (place[1] - self.start[1]) - dy * (place[0] - self.start[0])
    }
}

/// The two halves of a pile, cut along the line of the surveyor.
#[derive(Clone, Debug)]
pub struct Split {
    /// The part of the pile on the left of the line.
    pub left: PileResult,
    /// The part of the pile on the right of the line.
    pub right: PileResult,
}

/// Cut a pile in two along the line the surveyor drew.
///
/// The surface of the pile is built once, and both halves are measured on
/// it, so the two volumes add up to the volume of the whole pile. The name
/// of the pile is the name of the two halves with " left" and " right"
/// behind it.
pub fn split_pile(
    name: &str,
    points: &[Point],
    index: &GridIndex,
    base: &Base,
    toe: &Outline,
    line: &SplitLine,
    settings: &VolumeSettings,
) -> Result<Split, Error> {
    let (left, right) = split_toe(toe, line)?;
    let surface = volume::pile_surface(points, index, toe, settings)?;
    let left = volume::measure_on(
        &format!("{name} left"),
        points,
        index,
        base,
        &left,
        &surface,
        settings,
    )?;
    let right = volume::measure_on(
        &format!("{name} right"),
        points,
        index,
        base,
        &right,
        &surface,
        settings,
    )?;
    Ok(Split { left, right })
}

/// Cut the toe of a pile in two along the line: the toe on the left of the
/// line and the toe on the right of it.
///
/// The two toes cover the whole toe of the pile and their areas add up to
/// its area. A line that misses the pile, or that lies along one of its
/// sides, leaves one half without the other and is refused.
pub fn split_toe(toe: &Outline, line: &SplitLine) -> Result<(Outline, Outline), Error> {
    if crossings_of(toe.points(), line) != 2 {
        return Err(Error("the line has to cut the toe of the pile twice".into()));
    }
    let left = half_of(toe.points(), line, true);
    let right = half_of(toe.points(), line, false);
    Ok((Outline::drawn(&left)?, Outline::drawn(&right)?))
}

/// The edges of the ring that the line cuts.
///
/// The line has to cut the ring twice, so that the two halves are two
/// simple rings. A line that misses the ring, or that grazes it in one
/// place, is refused.
fn crossings_of(ring: &[[f64; 2]], line: &SplitLine) -> usize {
    let mut crossings = 0;
    for k in 0..ring.len() {
        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
        if (line.side(a) >= 0.0) != (line.side(b) >= 0.0) {
            crossings += 1;
        }
    }
    crossings
}

/// The part of the ring on the given side of the line.
fn half_of(ring: &[[f64; 2]], line: &SplitLine, left: bool) -> Vec<[f64; 2]> {
    let inside = |place: [f64; 2]| {
        let side = line.side(place);
        if left {
            side >= 0.0
        } else {
            side < 0.0
        }
    };
    let mut out: Vec<[f64; 2]> = Vec::with_capacity(ring.len() + 2);
    for k in 0..ring.len() {
        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
        if inside(a) {
            out.push(a);
        }
        if inside(a) != inside(b) {
            out.push(crossing(a, b, line));
        }
    }
    without_spikes(out)
}

/// Where the line cuts the edge from a to b.
fn crossing(a: [f64; 2], b: [f64; 2], line: &SplitLine) -> [f64; 2] {
    let (side_a, side_b) = (line.side(a), line.side(b));
    let t = side_a / (side_a - side_b);
    [
        a[0] + t * (b[0] - a[0]),
        a[1] + t * (b[1] - a[1]),
    ]
}

/// Take the repeated places out of a ring: the cut of a ring that is not
/// convex can leave a spike, where the ring goes out to the line and comes
/// back along it.
fn without_spikes(ring: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = Vec::with_capacity(ring.len());
    for place in ring {
        if out.contains(&place) {
            continue;
        }
        out.push(place);
    }
    out
}
