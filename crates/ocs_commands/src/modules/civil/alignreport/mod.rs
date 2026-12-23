//! The geometry report and the set-out table of an alignment.
//!
//! The elements of the horizontal alignment (straights, arcs and transitions of every shape in [`transition`])
//! with their key points, the vertical geometry of a profile, the chainage
//! equations, and a set-out table at an interval and at offsets. The
//! alignment comes from the drawing ([`from_drawing`]) or from a design
//! file, both as `ocs_survey::alignment_in`.

pub mod angle;
pub mod chainage;
pub mod from_drawing;
pub mod horizontal;
pub mod report;
pub mod round;
pub mod setout;
pub mod spiral;
pub mod transition;
pub mod vertical;

#[cfg(test)]
mod horizontal_tests;
#[cfg(test)]
mod review_tests;
#[cfg(test)]
mod setout_tests;
#[cfg(test)]
mod transition_tests;
#[cfg(test)]
mod vertical_tests;
