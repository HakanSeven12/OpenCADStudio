//! The way out: square to the alignment, or square to the start line.
//!
//! A kerb return that runs across the road is extended square to itself,
//! not square to the alignment. The grade still comes from the section at
//! the alignment, and the distances are measured square to the start line.

use super::alignment::{left_of, right_of};

use super::error::Error;
use super::Side;

/// The way out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Square to the alignment.
    Normal,
    /// Square to the start line.
    ToStartString,
}

/// The way out at one chainage: a unit vector.
///
/// The side is read the same way in both cases: the right is to the right of
/// the line the way out is square to, and the left is to the left of it.
pub fn direction_at(
    direction: &Direction,
    alignment: [f64; 2],
    start_string: [f64; 2],
    side: Side,
) -> Result<[f64; 2], Error> {
    let base = match direction {
        Direction::Normal => alignment,
        Direction::ToStartString => start_string,
    };
    match side {
        Side::Left => Ok(left_of(base)),
        Side::Right => Ok(right_of(base)),
        Side::Both => Err(Error::Settings(
            "the way out is asked for one side at a time".into(),
        )),
    }
}
