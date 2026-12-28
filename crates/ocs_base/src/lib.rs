//! Open CAD Studio's foundations: localisation, configuration, platform
//! glue and small helpers that know nothing about CAD.

// rfd has no Android backend; its stand-in answers to the same name.
#[cfg(target_os = "android")]
extern crate rfd_android as rfd;

pub use ocs_files::{paths, servers, APP_VERSION};
#[cfg(not(target_arch = "wasm32"))]
pub use ocs_files::network;

/// What the application binary was built from, for its reports and its
/// About window: the full version with build metadata, the source revision,
/// the commit date, the build metadata alone, the build profile and the
/// enabled features. The application fills it from its build script.
#[derive(Clone, Copy, Debug)]
pub struct BuildInfo {
    pub full_version: &'static str,
    pub revision: &'static str,
    pub commit_date: &'static str,
    /// `+N.g<hash>` past the release tag, empty on the tag itself.
    pub metadata: &'static str,
    pub profile: &'static str,
    pub features: &'static str,
}

pub mod config;
pub mod i18n;
pub mod icon_assets;
pub mod memory_trim;
pub mod par;
pub mod per_thread;
pub mod perf;
pub mod schema_validation;
pub mod sys;
pub mod sysinfo;
pub mod text_match;
pub mod wildcard;
pub mod xml_depth;
