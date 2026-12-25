//! The arithmetic behind cross sections and end-area volumes: the chainages
//! the sections are cut at, each surface's line across the alignment there,
//! the cut and fill areas between two surfaces, the volumes between one
//! section and the next with the curve correction, and the mass table.
//!
//! Offsets are negative to the left of the alignment and positive to the
//! right. The cut and fill compare a design (TO) with a base (FROM): fill
//! where the design is above the base, cut where it is below.

pub mod areas;
pub mod job;
pub mod section;
pub mod sheet;
pub mod stations;
pub mod table;
pub mod volumes;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod known_answers_tests;
