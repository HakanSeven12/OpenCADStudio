//! Copy and paste between drawings: the document side is `ocs_session::clipboard`;
//! `kernel` adds the steps that need the scene.

pub use ocs_session::clipboard::*;
pub mod kernel;
