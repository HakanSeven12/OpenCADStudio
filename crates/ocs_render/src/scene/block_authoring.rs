//! Block authoring: the definition graph and member identity are the
//! session's (`ocs_session::block_authoring`); editing a definition's parts
//! and its metadata need the scene.

pub use ocs_session::block_authoring::*;
use document::objects::{DynamicBlockData, ObjectType};
use document::{Document, Handle};

pub mod edit;
pub mod metadata;
