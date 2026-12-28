//! POINTCLOUDCOMPARE: how far a placed point cloud is from a surface, square
//! to it, along the cloud's own normals or in height, with the colours of the
//! cut/fill map; and the normals of a cloud whose file has none.
//!
//! The measuring itself ([`ocs_cloud_align::compare`]) knows faces, not
//! surfaces: something else that has faces with a front can be put in its
//! place in [`run::Job`].

pub mod legend;
pub mod line;
pub mod report;
pub mod run;
pub mod settings;
#[cfg(test)]
mod tests;

pub const NAME: &str = "POINTCLOUDCOMPARE";

/// The internal command that hands the scanner's place back to the window.
pub const PICKED: &str = "_POINTCLOUDCOMPARE_PICKED";

/// The XDATA application of what the drawing keeps: on the cloud its handle, that
/// of the surface and the settings, and on every object of the legend the handle
/// of the cloud it belongs to.
pub const APP: &str = "OCS_POINTCLOUD_COMPARE";

pub const LAYER_LEGEND: &str = "CLOUD-COMPARE-LEGEND";
