//! POINTCLOUDWEED: a copy of a placed point cloud with a typed spacing between
//! its points, and a finer one at edges, as a new LAS file.
//!
//! The weeding itself is [`ocs_cloud_align::weed`]; the file is written by
//! [`crate::scene::model::point_cloud::las::copy`].

pub mod run;
pub mod settings;
#[cfg(test)]
mod tests;

pub const NAME: &str = "POINTCLOUDWEED";
