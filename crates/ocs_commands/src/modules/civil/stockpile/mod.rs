//! Stockpile volumes from a point cloud (the work of STOCKPILEVOLUME).
//!
//! The crate finds the piles of a yard, the toe of every pile (the outline
//! where it leaves the ground), the base the pile stands on, the volume
//! above that base and the volume of the hole below it, and writes a report.
//!
//! It has no window and opens no file of its own. Every size, distance,
//! height and limit is a typed value the caller gives, so no number of the
//! yard is written in the code.
//!
//! The usual order of work is:
//!
//! 1. base: the base a pile stands on, a flat level, a plane fitted
//!    through the toe, or a surface the surveyor gives.
//! 2. toe: the toe of the piles, found or drawn by the surveyor.
//! 3. volume: the volume above the base, the volume below it, the area of
//!    the toe and the highest point.
//! 4. density: the volume turned into tonnes.
//! 5. split: a pile that is really two is cut in two along a line the
//!    surveyor draws.
//! 6. report: the piles and the settings, as text and as csv.

pub mod base;
pub mod density;
pub mod params;
pub mod report;
pub mod run;
pub mod settings;
pub mod split;
pub mod toe;
pub mod volume;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod base_tests;
#[cfg(test)]
mod drone_tests;
#[cfg(test)]
mod report_tests;
#[cfg(test)]
mod review_tests;
#[cfg(test)]
mod silly_tests;
#[cfg(test)]
mod toe_tests;
#[cfg(test)]
mod volume_tests;
#[cfg(test)]
mod run_tests;

pub use base::{Base, BaseDescription, BaseKind};
pub use density::BulkDensity;
pub use params::{GridSpacing, MetresPerUnit, PileMinArea, PileMinHeight, ToeTolerance};
pub use report::Report;
pub use split::{Split, SplitLine};
pub use toe::{Outline, Pile, ToeSettings};
pub use volume::{MethodUsed, PileResult, VolumeMethod, VolumeSettings};

/// Why a piece of work was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}
