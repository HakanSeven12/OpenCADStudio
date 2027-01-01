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

    /// The place this far along the line: 0 is its start, 1 its end.
    fn at(&self, along: f64) -> [f64; 2] {
        [0, 1].map(|k| self.start[k] + along * (self.end[k] - self.start[k]))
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

/// What a line is to a toe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meets {
    /// It goes right across, from outside to outside, and cuts the toe in two.
    Across,
    /// One end, or both, lie inside: where it would go on is not known.
    EndsInside,
    /// It does not reach the toe, or only touches it.
    Not,
    /// It crosses the toe more than twice.
    TooOften,
}

/// A line that ends on the toe reaches across it, though the places of its ends
/// are rounded: it is taken longer at each end by this part of its length, and
/// by this much.
const REACH: f64 = 1e-6;

/// Where a line cuts a side of a ring.
struct Cut {
    /// The side: from this corner to the next.
    side: usize,
    place: [f64; 2],
    /// How far along the line, from 0 at its start to 1 at its end.
    along: f64,
}

/// What the line is to the toe, between its two ends.
pub fn meets(toe: &Outline, line: &SplitLine) -> Meets {
    let (cuts, reach) = cuts_of(toe.points(), line);
    let middle = |a: f64, b: f64| line.at((a + b) / 2.0);
    let inside = |place: [f64; 2]| toe.contains(place[0], place[1]);
    match cuts[..] {
        [ref a, ref b] if inside(middle(a.along, b.along)) => Meets::Across,
        [_, _, _, _, ..] if cuts.len() % 2 == 0 && !inside(line.start) && !inside(line.end) => Meets::TooOften,
        _ => {
            // the part of the line between a cut and an end of it
            let mut stops = vec![0.0, 1.0];
            stops.extend(cuts.iter().map(|cut| cut.along.clamp(0.0, 1.0)));
            stops.sort_by(f64::total_cmp);
            let in_toe = stops.windows(2).any(|part| part[1] - part[0] > 2.0 * reach && inside(middle(part[0], part[1])));
            if in_toe { Meets::EndsInside } else { Meets::Not }
        }
    }
}

/// Cut the toe of a pile in two along the line: the toe on the left of the
/// line and the toe on the right of it.
///
/// The line cuts only between its two ends. The two toes cover the whole toe of
/// the pile and their areas add up to its area. A line that misses the pile,
/// that ends inside it or that lies along one of its sides is refused.
pub fn split_toe(toe: &Outline, line: &SplitLine) -> Result<(Outline, Outline), Error> {
    if meets(toe, line) != Meets::Across {
        return Err(Error("the line has to cut the toe of the pile twice".into()));
    }
    let ring = toe.points();
    let (cuts, _) = cuts_of(ring, line);
    let [first, second] = &cuts[..] else {
        return Err(Error("the line has to cut the toe of the pile twice".into()));
    };
    // from one cut along the ring to the other, and back along the line
    let part = |from: &Cut, to: &Cut| {
        let mut out = vec![from.place];
        let mut k = from.side;
        while k != to.side {
            k = (k + 1) % ring.len();
            out.push(ring[k]);
        }
        out.push(to.place);
        without_spikes(out)
    };
    let (ahead, back) = (part(first, second), part(second, first));
    let begins_left = line.side(ring[(first.side + 1) % ring.len()]) >= 0.0;
    let (left, right) = if begins_left { (ahead, back) } else { (back, ahead) };
    Ok((Outline::drawn(&left)?, Outline::drawn(&right)?))
}

/// The cuts of the line with the sides of the ring, in the order of the ring,
/// and how much longer the line was taken at each end, as a part of its length.
fn cuts_of(ring: &[[f64; 2]], line: &SplitLine) -> (Vec<Cut>, f64) {
    let (dx, dy) = (line.end[0] - line.start[0], line.end[1] - line.start[1]);
    let length = dx.hypot(dy);
    let reach = REACH + REACH / length;
    let mut cuts = Vec::new();
    for side in 0..ring.len() {
        let (a, b) = (ring[side], ring[(side + 1) % ring.len()]);
        if (line.side(a) >= 0.0) != (line.side(b) >= 0.0) {
            let place = crossing(a, b, line);
            let along = ((place[0] - line.start[0]) * dx + (place[1] - line.start[1]) * dy) / (length * length);
            if (-reach..=1.0 + reach).contains(&along) {
                cuts.push(Cut { side, place, along });
            }
        }
    }
    (cuts, reach)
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
