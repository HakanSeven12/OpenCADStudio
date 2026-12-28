//! Open CAD Studio's drawing model: the entities and their geometry, display
//! styles, text and fonts, parametrics, filters, the calculator, catalogs
//! and media pages. It knows nothing of the scene, the file code or the UI.

#![recursion_limit = "512"]

pub mod calc;
pub mod catalog;
pub mod display;
pub mod entities;
pub mod filter;
pub mod media;
#[cfg(not(target_arch = "wasm32"))]
pub mod parametric;

/// Fonts and text layout, a library of its own.
pub use ocs_text as text;

// The foundations, under the paths the model's code names them by.
#[cfg(not(target_arch = "wasm32"))]
pub use ocs_base::network;
pub use ocs_base::{config, i18n, paths, servers, sysinfo, wildcard, xml_depth};
pub use ocs_base::{t, tf, tr};
