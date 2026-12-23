//! The batter from the new line down or up to the ground.
//!
//! The cut and fill slopes are typed separately, and the batter runs out
//! from the new line along the way out. The new line comes in pieces, and
//! the batter is made piece by piece: no line of the batter crosses a gap
//! in the new line. Where the batter does not find the ground, the line
//! stops and starts again after it, and the gap is listed.

use ocs_tin::{batter_daylight, Batter, BatterOutcome, BatterSide, Tin, Vector2, Vector3};

use super::error::Error;
use super::extend::{Gap, LinePiece};
use super::Side;

/// The line where the batter meets the ground.
#[derive(Clone, Debug)]
pub struct Battered {
    /// The pieces of the line: one for each run of points where the
    /// batter found the ground.
    pub pieces: Vec<BatterPiece>,
    /// The gaps in it.
    pub gaps: Vec<Gap>,
}

/// A piece of the battered line.
#[derive(Clone, Debug)]
pub struct BatterPiece {
    /// The points of the piece, in the order they come along the road.
    pub points: Vec<BatterPoint>,
}

/// A point of the battered line.
#[derive(Clone, Copy, Debug)]
pub struct BatterPoint {
    /// The chainage.
    pub chainage: f64,
    /// The side of the start line.
    pub side: Side,
    /// Where the batter meets the ground.
    pub east: f64,
    pub north: f64,
    /// The level there.
    pub level: f64,
    /// How far the batter ran out in plan.
    pub distance: f64,
    /// Whether the batter was in cut or in fill.
    pub ground_side: BatterSide,
}

/// A gap being built.
#[derive(Clone, Debug)]
struct Open {
    from: f64,
    to: f64,
    reason: String,
}

/// The batter from the new line to the ground.
///
/// The batter runs out from each point of the new line along the way out
/// there. Where it does not find the ground the line stops and starts
/// again after it, and where the new line has a gap the batter does not
/// cross it.
pub fn batter(pieces: &[LinePiece], surface: &Tin, batter: &Batter) -> Result<Battered, Error> {
    let cutter = surface.cutter().map_err(|e| Error::Data(e.0))?;
    let mut out = Battered {
        pieces: Vec::new(),
        gaps: Vec::new(),
    };
    let mut last: Option<(f64, Side)> = None;
    for piece in pieces {
        let mut points: Vec<BatterPoint> = Vec::new();
        let mut open: Option<Open> = None;
        for point in &piece.points {
            let start = Vector3::new(point.east, point.north, point.new_level);
            let direction = Vector2::new(point.direction[0], point.direction[1]);
            let outcome = batter_daylight(&cutter, start, direction, batter)
                .map_err(|e| Error::Data(e.0))?;
            match outcome {
                BatterOutcome::Daylight(daylight) => {
                    points.push(BatterPoint {
                        chainage: point.chainage,
                        side: point.side,
                        east: daylight.position.x,
                        north: daylight.position.y,
                        level: daylight.position.z,
                        distance: daylight.distance,
                        ground_side: daylight.side,
                    });
                    if let Some(gap) = open.take() {
                        out.gaps.push(Gap {
                            side: point.side,
                            from: gap.from,
                            to: gap.to,
                            reason: gap.reason,
                        });
                    }
                }
                BatterOutcome::OffSurface => {
                    note(&mut open, point.chainage, "the ground is not there");
                }
                BatterOutcome::NotReached { checked, .. } => {
                    note(
                        &mut open,
                        point.chainage,
                        &format!("the batter has not met the ground after {checked} m"),
                    );
                }
                BatterOutcome::InGap { from, to, .. } => {
                    note(
                        &mut open,
                        point.chainage,
                        &format!("the batter passes the ground unseen between {from} m and {to} m"),
                    );
                }
            }
        }
        if let Some(gap) = open {
            let side = piece
                .points
                .last()
                .map(|p| p.side)
                .unwrap_or(Side::Right);
            out.gaps.push(Gap {
                side,
                from: gap.from,
                to: gap.to,
                reason: gap.reason,
            });
        }
        // The gap in the new line: the batter does not cross it.
        if let (Some((from, side)), Some(first)) = (last, piece.points.first()) {
            out.gaps.push(Gap {
                side,
                from,
                to: first.chainage,
                reason: "the line has a gap here".to_string(),
            });
        }
        if let Some(point) = piece.points.last() {
            last = Some((point.chainage, point.side));
        }
        if !points.is_empty() {
            out.pieces.push(BatterPiece { points });
        }
    }
    Ok(out)
}

/// Note that a point went wrong.
fn note(open: &mut Option<Open>, chainage: f64, reason: &str) {
    match open {
        Some(gap) => gap.to = chainage,
        None => {
            *open = Some(Open {
                from: chainage,
                to: chainage,
                reason: reason.to_string(),
            })
        }
    }
}
