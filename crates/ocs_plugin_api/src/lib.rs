//! # Open CAD Studio plugin API
//!
//! The stable, semver-versioned contract an add-on package targets instead of
//! the `OpenCADStudio` binary internals. It is intentionally **dependency
//! free** (no `iced`, no `document`) so engine crates and external tooling can
//! depend on it cheaply.
//!
//! Two pieces live here:
//!
//! - [`manifest`] — plugin identity ([`PluginManifest`]) and the host ABI
//!   version handshake ([`ApiVersion`]).
//! - [`ribbon`] — the [`CadModule`] trait and the plain-data ribbon types
//!   ([`RibbonGroup`], [`ToolDef`], …) a plugin uses to describe its tab.
//!
//! The runtime host surface a plugin uses at *dispatch* time (document access,
//! command line, undo) is `document`-typed and therefore lives in the `host`
//! feature; it re-exports `document` so plugins do not need to depend on it
//! directly and risk an ABI mismatch from a different version.
//!
//! For binary compatibility, the host and every plugin must resolve the same
//! `document` source. The host does this via a `[patch.crates-io]` entry in
//! `Cargo.toml`; out-of-tree plugins should copy that exact patch.
//!
//! For internal architecture (process model, wire protocols, versioning policy,
//! failure modes), see `ARCHITECTURE.md` in the crate root. The modules enabled
//! by the `host` feature are:
//!
//! - `host` — plugin/runtime traits and notification types.
//! - `host_v4` — per-tab shared-memory snapshot manager.
//! - `ipc` — transport, V2/V3 protocol, and V4 multiplexed protocol.
//! - `process` — `PluginProcess` and `PluginManager`.
//! - `runner` — child-process runner entry point.
//! - `shm` — shared-memory document views.
//! - `ops` — the host-operation frames and their caps.

pub mod dialog;
pub mod entity_coverage;
pub mod entity_coverage_types;
pub mod live_map;
pub mod manifest;
pub mod ribbon;
pub mod scene;
pub mod tables;
pub mod type_registry;
pub mod type_registry_types;
pub mod version_info;
pub mod widget;

/// Runtime host surface — only built with the `host` feature (pulls `document`).
#[cfg(feature = "host")]
pub mod host;

/// Host-side V4 snapshot manager — only built with the `host` feature.
#[cfg(feature = "host")]
pub mod host_v4;

/// Out-of-process plugin runtime — only built with the `host` feature.
#[cfg(feature = "host")]
pub mod ipc;

/// Process management for out-of-process plugins — only built with the `host`
/// feature.
#[cfg(feature = "host")]
pub mod process;

/// Shared-memory document view — only built with the `host` feature.
#[cfg(feature = "host")]
pub mod shm;

/// Host-operation frames, caps and codec checks — only built with the `host`
/// feature (they travel on the IPC frames).
#[cfg(feature = "host")]
pub mod ops;

/// The drawing's objects and layers in types of the contract itself, free of
/// the codec's (API v90) — only built with the `host` feature (they travel on
/// the op frames).
#[cfg(feature = "host")]
pub mod drawing;

/// The recipe dialect one declared command of kind `Recipe` carries — only
/// built with the `host` feature (the declarations' parse that reads it and
/// the op frames its run produces live there).
#[cfg(feature = "host")]
pub mod recipe;

/// The plugin-side page cache (API v47, stage S03d): what a plugin keeps of
/// its bounded reads between the host's document deltas, how it decides
/// what still binds, and how it finds the changed fields of a changed
/// object from one repeated bounded read. Only built with the `host`
/// feature (it rides the op frames' caps).
#[cfg(feature = "host")]
pub mod page_cache;

/// The JSON form of application records, for schema validation — only built
/// with the `host` feature (the record types it converts live in `document`).
#[cfg(feature = "host")]
pub mod records;

/// Plugin runner implementation used by the host when it spawns itself in
/// runner mode — only built with the `host` feature.
#[cfg(feature = "host")]
pub mod runner;

pub use dialog::*;
pub use entity_coverage::{
    EntityCoverageCatalog, EntityKindCoverage, EntityScope, ModelAccess, PropertyCoverage,
    get_embedded_entity_coverage_json,
};
pub use manifest::{
    API_VERSION, API_VERSION_MIN_SUPPORTED, ApiVersion, MAX_API_VERSION_ENV, PluginManifest,
    effective_max_api_version, host_accepts_plugin_version,
};
/// Environment variable through which the host hands its plugin runners the
/// UI language (a BCP 47 tag such as `de-DE`), see [`host_language`].
pub const HOST_LANGUAGE_ENV: &str = "OCS_LANGUAGE";

/// The host's UI language when this plugin was started, for a plugin that
/// ships its own translations (`.ftl` files) to pick one; `None` when the
/// host did not say.
pub fn host_language() -> Option<String> {
    std::env::var(HOST_LANGUAGE_ENV).ok().filter(|tag| !tag.is_empty())
}

pub use ribbon::{
    CadModule, ContextualTab, IconKind, ModuleEvent, RibbonGroup, RibbonItem, RibbonTab, StyleKey,
    ToolDef,
};
pub use scene::{
    PanelScene, PanelSurface, Rect2D, Rgba8, SceneBuilder, SceneColor, SceneElement, SceneError,
    SceneRevision, StableId, Stroke, SurfaceReject, SurfaceRejectCode, ThemeColor, Vec2,
};
pub use tables::{
    CellValue, MAX_TABLE_OPS, MAX_TABLE_ROWS, TableColumn, TableError, TableOp, TablePatch,
    TableRevision, TableSurface,
};
pub use type_registry::{
    EnumVariantInfo, FieldInfo, MethodInfo, ParameterInfo, TypeId, TypeInfo, TypeKind,
    TypeRegistry, get_embedded_type_registry_json,
};
pub use version_info::get_embedded_version_info_json;
pub use widget::{
    MAX_PAGE_ROWS, MAX_WIDGET_NODES, WidgetChildren, WidgetError, WidgetPage, WidgetRevision,
    WidgetRow, WidgetSurface,
};

#[cfg(feature = "host")]
pub use process::{DispatchResult, PluginError, PluginManager, PluginProcess};

#[cfg(feature = "host")]
pub use ops::{
    DeclaredCommand, DeclaredCommandKind, OpApply, OpDescriptor, OpEffect, OpFieldError,
    OpFrameError, OpItem, OpItemOutcome, OpItemResult, OpRequest, OpResponse, OpUndo, OpUndoMode,
    OpUndoStep, MAX_OP_ID_LEN, MAX_OP_ITEMS, MAX_OP_JSON_BYTES, MAX_OP_REQUEST_BYTES,
    MAX_OP_RESPONSE_BYTES, MAX_OP_TEXT_LEN, OP_CATALOG,
};

#[cfg(feature = "host")]
pub use page_cache::{PageCache, StoredRead};

#[cfg(feature = "host")]
pub use records::xdata_record_json;

#[cfg(test)]
pub(crate) mod test_lock {
    //! Shared lock for tests that mutate process environment variables.
    //!
    //! Environment variables are global mutable state. Any test that sets or
    //! removes an env var must hold this lock for the duration of the mutation
    //! so tests in other modules do not observe half-written state.
    pub static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
}
