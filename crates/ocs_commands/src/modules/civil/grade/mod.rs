//! Extending a surface edge on its own grade.
//!
//! The design subgrade ends at a line. The grade goes on at the same
//! crossfall: to a typed distance past it, to another string, past a face
//! of two strings, or to the ground. The result is a new named 3D line,
//! and the table of what was worked out.
//!
//! The words used here:
//!
//! - *offsets* are measured square to the alignment: left negative, right
//!   positive.
//! - a *string* is a named 3D line.
//! - the *grade* is the change of level per metre going away from the
//!   alignment, in percent; down is negative on both sides.

/// The line the offsets are measured from, shared with the cut/fill map.
pub use super::cutfill::alignment;

pub mod baseline;
pub mod batter;
pub mod error;
pub mod extend;
pub mod geom;
pub mod grade_from;
pub mod section;
pub mod square_to;
pub mod stations;
pub mod string3d;
pub mod strip;
pub mod table;
pub mod target;

pub use baseline::{extend_along_start, turned_round, Corners, StringLine};
pub use batter::{batter, Battered, BatterPiece, BatterPoint};
/// The surface and the batter slopes, as the batter takes them.
pub use ocs_tin::{Batter as BatterSlopes, Tin};
pub use error::Error;
pub use extend::{
    extend, Deviation, Extended, ExtendedLine, Gap, GradePoint, Job, LinePiece,
};
pub use grade_from::{grade_at, Grade, GradeSettings};
pub use section::{section, Section, StringSection};
pub use square_to::{direction_at, Direction};
pub use stations::{stations, Station, StationSettings};
pub use string3d::{AtPoint, Crossing, String3d};
pub use strip::{strip, Fold, Strip, Triangle};
pub use table::{report, table};
pub use target::{target_at, At, Target, TargetResult};

/// Which side of the start line to work on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The left of the start line.
    Left,
    /// The right of the start line.
    Right,
    /// Both sides.
    Both,
}

#[cfg(test)]
mod test_common;
#[cfg(test)]
mod baseline_tests;
#[cfg(test)]
mod checking_tests;
#[cfg(test)]
mod corner_tests;
#[cfg(test)]
mod edges_tests;
#[cfg(test)]
mod gaps_tests;
#[cfg(test)]
mod hand_tests;
#[cfg(test)]
mod random_tests;
#[cfg(test)]
mod review_tests;
#[cfg(test)]
mod second_tests;
#[cfg(test)]
mod speed_tests;
