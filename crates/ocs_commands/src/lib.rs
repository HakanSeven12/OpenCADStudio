//! Open CAD Studio's commands and tools: the command framework and its
//! registry, every command module, creating entities, opening a drawing
//! into a scene, and the exports that draw through it. It depends on the
//! scene, the session, the file code and the drawing model, and knows
//! nothing of the UI or the application shell.

#![recursion_limit = "512"]

pub mod automation;
pub mod command;
pub mod entity_creation;
pub mod loader;
pub mod modules;
pub mod output;
pub mod plugin_catalog;

// The layers below, under the paths the commands name them by.
pub use ocs_base::{
    config, icon_assets, perf, schema_validation, servers, sys, wildcard, APP_VERSION,
};
pub use ocs_base::{perf_record, perf_record_diagnostic, t, tf, tr};
pub use ocs_io::io;
pub use ocs_model::{calc, display, entities, filter};
pub use ocs_render::{scene, snap};
