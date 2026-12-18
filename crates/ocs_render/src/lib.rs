//! Open CAD Studio's scene and renderer: the scene the drawing is shown
//! through (tessellation, the render caches, previews, highlights and the
//! view), the GPU pipeline, the graphics backend choice and object snaps.
//! It depends on the drawing model and the session and knows nothing of
//! the commands or the UI.

#![recursion_limit = "512"]

#[cfg(not(target_arch = "wasm32"))]
pub mod gpu_backend;
pub mod scene;
pub mod snap;
pub mod tiling;

// The foundations and the drawing model, under the paths the scene names
// them by.
pub use ocs_base::{config, i18n, par, perf, servers, sys, xml_depth};
pub use ocs_base::{perf_record, perf_record_diagnostic, t, tf, tr};
// The scene's tests save and reopen drawings through the file code, a
// dev-dependency (TEST_MAY_USE in scripts/arch_check.py); the scene itself
// never uses it.
#[cfg(test)]
pub(crate) use ocs_io::io;
pub use ocs_model::{catalog, display, entities, filter, media, text};

