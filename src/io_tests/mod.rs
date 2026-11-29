//! Tests of the file code that need what sits above it (the scene, the
//! application's audit helpers), so the file code stays buildable on its own.

mod dxf_annotation_scale;
mod layer_roundtrip;
mod model_import;
mod pre_r2000_layer_plot;
mod prepare_save;
#[cfg(feature = "performance-audit")]
mod save_audit;
mod xref_graph;
#[cfg(not(target_arch = "wasm32"))]
mod xref_ifc_probe;
