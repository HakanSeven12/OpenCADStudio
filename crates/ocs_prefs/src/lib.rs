//! Open CAD Studio's user profile: the settings (`UserSettings`) and the
//! saved configuration file around them (`AppConfig`), with the defaults a
//! fresh profile ships with. The application reads and writes them; nothing
//! here knows the application itself.

#[cfg(not(target_arch = "wasm32"))]
mod background_save;
pub mod config;
pub mod mtext_editor;
pub mod settings;
pub mod shortcuts;

// The paths the settings name their parts by.
use ocs_base::i18n;
use ocs_commands::modules;
use ocs_io::io;
use ocs_model::entities;
use ocs_render::{scene, snap};
use ocs_ui::{input, ui};
