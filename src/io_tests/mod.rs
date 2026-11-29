//! Tests of the file code that build a Scene or draw through it: they sit
//! above both, so the file code stays buildable on its own.

mod dxf_annotation_scale;
mod layer_roundtrip;
mod model_import;
mod pre_r2000_layer_plot;
mod xref_graph;
#[cfg(not(target_arch = "wasm32"))]
mod xref_ifc_probe;
