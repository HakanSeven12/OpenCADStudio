//! Ground and classes of a point cloud: the arithmetic behind
//! POINTCLOUDCLASSIFY.
//!
//! The work is done on plain arrays of points and opens no window. Every
//! step takes its sizes, distances and thresholds as typed values: none has a
//! default, because they differ from one job to the next.
//!
//! The order of work (`pipeline`):
//!
//! 1. `points` holds the points, `tree` finds what is near a place.
//! 2. `noise` finds statistical outliers and isolated points.
//! 3. `csf` finds the ground with a cloth simulation filter, on the `parts`
//!    of the cloud that can be ground, with the planes of `sums`; `raised`
//!    leaves out the roofs, which stand on steep sides all round.
//! 4. `surface` and `height_above_ground` turn the ground points into a
//!    height surface and give every point a height above it.
//! 5. `buildings` marks the points that lie on a plane; `grow` grows it.
//! 6. `reclass` changes classes inside a polygon by hand.
//! 7. `report` writes the counts, the settings and the time taken.
//!
//! The classes are the standard LAS class numbers. The points come from the
//! program's own point cloud reader; this folder reads no file.

pub mod buildings;
pub mod csf;
mod grow;
pub mod height_above_ground;
pub mod noise;
pub mod params;
mod parts;
pub mod raised;
pub mod pipeline;
pub mod plane;
pub mod points;
pub mod reclass;
pub mod report;
pub mod settings;
mod sums;
pub mod surface;
pub mod tree;
pub mod watch;

pub use points::{Change, Class, Colour, GridIndex, Origin, Point, PointCloud};

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod edge_cases_tests;
#[cfg(test)]
mod ground_tests;
#[cfg(test)]
mod noise_tests;
#[cfg(test)]
mod plain_tests;
#[cfg(test)]
mod raised_tests;
#[cfg(test)]
mod random_terrain_tests;
#[cfg(test)]
mod review_tests;
#[cfg(test)]
mod sensitivity_tests;
#[cfg(test)]
mod speed_tests;
#[cfg(test)]
mod stockpile_tests;
#[cfg(test)]
mod cancel_tests;
