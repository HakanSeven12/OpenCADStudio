#![allow(non_snake_case)]
#![recursion_limit = "512"]

// Match the application allocator in opt-in release audit tests.
#[cfg(all(test, feature = "performance-audit", not(target_arch = "wasm32")))]
#[global_allocator]
static AUDIT_ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

pub mod app;

pub use ocs_base::{perf_record, perf_record_diagnostic, t, tf, tr};
pub use ocs_model::{impl_entity_basics, impl_entity_basics_with_text_styles};

/// This binary's build, from build.rs, for the reports that name it.
pub const BUILD_INFO: ocs_base::BuildInfo = ocs_base::BuildInfo {
    full_version: env!("OCS_FULL_VERSION"),
    revision: env!("OCS_GIT_REV"),
    profile: env!("OCS_BUILD_PROFILE"),
    features: env!("OCS_BUILD_FEATURES"),
};

/// The Quad display-option message, re-exported at the crate root so every
/// surface reaches it as `crate::QuadOptionMsg` (see `app/mod.rs`).
pub(crate) use ui::messages::QuadOptionMsg;

/// Tests that build a headless iced renderer take this first: two made in
/// parallel crash the process, wherever in the crate they run.
#[cfg(test)]
pub(crate) fn headless_ui_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Runs a test that lays out or renders a large view (the whole ribbon,
/// say): one at a time under `headless_ui_lock`, on a thread with the stack
/// such a view needs.
#[cfg(test)]
pub(crate) fn with_headless_ui(test: impl FnOnce() + Send + 'static) {
    let _guard = headless_ui_lock();
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(test)
        .expect("spawn UI test")
        .join()
        .unwrap_or_else(|error| std::panic::resume_unwind(error));
}
pub use ocs_model::calc;
pub use ocs_model::catalog;
#[cfg(not(target_arch = "wasm32"))]
pub mod cli;
pub use ocs_commands::command;
pub use ocs_base::config;
pub mod discussions;
pub use ocs_model::display;
pub use ocs_model::entities;
pub use ocs_commands::entity_creation;
pub use ocs_model::filter;
#[cfg(not(target_arch = "wasm32"))]
pub use ocs_render::gpu_backend;
pub use ocs_base::i18n;
pub use ocs_base::icon_assets;
pub use ocs_io::ifc_plan;
pub(crate) mod input;
pub use ocs_io::io;
pub use ocs_commands::loader;
#[cfg(not(target_arch = "wasm32"))]
pub mod mcp;
#[cfg(not(target_arch = "wasm32"))]
pub mod mcp_intent;
#[cfg(not(target_arch = "wasm32"))]
pub mod mcp_ops;
pub use ocs_model::media;
pub use ocs_commands::modules;
pub use ocs_commands::output;
#[cfg(not(target_arch = "wasm32"))]
pub use ocs_base::network;
pub use ocs_base::par;
#[cfg(not(target_arch = "wasm32"))]
pub use ocs_model::parametric;
pub use ocs_base::paths;
pub mod patreon;
pub mod perf {
    pub use ocs_base::perf::*;
    #[cfg(all(test, feature = "performance-audit"))]
    pub(crate) mod audit;
}
pub mod plugin;
pub use ocs_commands::plugin_catalog;
#[cfg(not(target_arch = "wasm32"))]
pub mod rest;
pub use ocs_render::scene;
pub use ocs_base::schema_validation;
pub use ocs_render::snap;
pub use ocs_base::sys;
pub use ocs_base::sysinfo;
pub use ocs_base::text_match;
pub use ocs_model::text;
pub mod ui;
pub mod videos;
pub use ocs_base::wildcard;
pub use ocs_base::xml_depth;

#[cfg(test)]
mod model_tests;
#[cfg(test)]
mod io_tests;
#[cfg(test)]
mod scene_tests;
#[cfg(test)]
mod commands_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod isolation_tests {
    /// This crate's tests reach `ocs_base` with its test isolation on
    /// (`test-isolation`, set by the dev-dependency): their settings go to a
    /// scratch folder, never the user's own.
    #[test]
    fn tests_never_touch_the_real_config_folder() {
        let dir = crate::config::config_dir().expect("a config folder");
        assert!(dir.starts_with(std::env::temp_dir()), "{dir:?}");
    }
}
