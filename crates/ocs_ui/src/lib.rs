//! Open CAD Studio's user interface: the views, windows, panels, ribbon and
//! status bar, input handling, and the message they send (`ui::message`).
//! It depends on the commands, the scene, the session, the file code and the
//! drawing model, and knows nothing of the application shell that handles
//! the messages.

#![recursion_limit = "512"]

// rfd has no Android backend; its stand-in answers to the same name.
#[cfg(target_os = "android")]
extern crate rfd_android as rfd;

pub mod input;
pub mod ui;

// The layers below, under the paths the UI names them by.
pub use ocs_base::{
    config, i18n, icon_assets, servers, sys, sysinfo, text_match, xml_depth, APP_VERSION,
};
pub use ocs_base::{t, tf, tr};
pub use ocs_commands::{command, entity_creation, loader, modules, output, plugin_catalog};
pub use ocs_io::{ifc_plan, io};
pub use ocs_model::{calc, entities, filter};
#[cfg(not(target_arch = "wasm32"))]
pub use ocs_render::gpu_backend;
pub use ocs_render::{scene, snap};
