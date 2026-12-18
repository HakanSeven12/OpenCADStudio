//! Open CAD Studio's file code: reading and writing drawings (DWG, DXF and
//! the native format), their external references, imports and exports of
//! other formats, and the platform file plumbing. It depends on the drawing
//! model and knows nothing of the scene, the renderer or the UI.

#![recursion_limit = "512"]

pub mod io;
#[cfg(not(target_arch = "wasm32"))]
pub mod http;

// The IFC plan adapter lives in its own headless crate (`cargo test -p
// ocs_ifc`); the file code and the app keep naming it `ifc_plan`.
pub use ocs_ifc as ifc_plan;

// The foundations and the drawing model, under the paths the file code
// names them by.
#[cfg(not(target_arch = "wasm32"))]
pub use ocs_base::network;
pub use ocs_base::{config, i18n, par, paths, perf, servers, sys, wildcard, xml_depth};
pub use ocs_base::{perf_record, t, tf, tr};
#[cfg(not(target_arch = "wasm32"))]
pub use ocs_model::parametric;
pub use ocs_model::{calc, catalog, display, entities, filter, media, text};
