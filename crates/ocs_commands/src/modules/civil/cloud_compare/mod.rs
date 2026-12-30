//! POINTCLOUDCOMPARE: how far a placed point cloud is from a surface or from
//! objects of an attached IFC file, square to them, along the cloud's own
//! normals or in height, with the colours of the cut/fill map; and the normals
//! of a cloud whose file has none.
//!
//! The measuring itself ([`ocs_cloud_align::compare`]) knows faces, not
//! surfaces or objects: something else that has faces with a front can be put
//! in their place in [`run::Design`].

pub mod legend;
pub mod line;
pub mod objects;
pub mod pick;
pub mod report;
pub mod run;
pub mod settings;
#[cfg(test)]
mod objects_tests;
#[cfg(test)]
mod tests;

pub const NAME: &str = "POINTCLOUDCOMPARE";

/// The internal command that hands the scanner's place or the IFC objects back
/// to the window.
pub const PICKED: &str = "_POINTCLOUDCOMPARE_PICKED";

/// The XDATA application of what the drawing keeps: on the cloud its handle, that
/// of the surface (or of the first IFC reference) and the settings, and on every object of the legend the handle
/// of the cloud it belongs to.
pub const APP: &str = "OCS_POINTCLOUD_COMPARE";

pub const LAYER_LEGEND: &str = "CLOUD-COMPARE-LEGEND";
