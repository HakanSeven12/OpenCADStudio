//! The arithmetic behind a cut/fill map: the classes a difference surface is
//! coloured in, the plan area and volume in each of them, the contour lines,
//! and the places where the labels go.
//!
//! The difference between two surfaces is always final minus initial: positive
//! where ground has to be filled in, negative where it has to be cut away.

pub mod alignment;
pub mod bands;
pub mod contours;
pub mod count;
pub mod error;
pub mod geom;
pub mod label_text;
pub mod labels;
pub mod place;
pub mod quantities;
pub mod surface;
pub mod table;

pub use error::Error;
pub use surface::Difference;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod known_answers_tests;
#[cfg(test)]
mod random_check_tests;
