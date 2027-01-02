// Module system: the commands of OCS, grouped by the tab they belong to.
//
// The ribbon tabs that come with OCS (Home, View, …) are not written here:
// they live in `assets/cui/main.cui`, the shipped customization file, which
// users change in Customize. To add a **core** tab:
//   1. Add a `RibbonPanel` per panel and a `RibbonTab` listing them to the
//      `RibbonRoot` of `main.cui`; give the tab the alias `rt<Name>` (see
//      `ui::ribbon::native::tab_module`) so its key tips and state rules
//      find it.
//   2. Each button names a command of the `MacroGroup`s in the same file:
//      add a `MenuMacro` with the command's macro and its picture (an
//      `Image` whose id is an icon of `ui::icons`) when it has none yet.
//   3. Put the commands themselves in `src/modules/<name>/` and declare it
//      below; the folder needs no `CadModule`.
//   4. Run `cargo test -p ocs_ui main_cui`: every command and picture must
//      resolve. `OCS_WRITE_SNAPSHOT=1` rewrites the per-panel snapshot.
//
// To add an **add-on plugin** (Storm Sewer, …):
//   See `docs/plugin-architecture.md` and copy `docs/plugin-template/`.
//
// Each module folder contains one file per command (its steps and logic).

// ── Ribbon vocabulary (CadModule, ToolDef, RibbonGroup, …) ─────────────────
//
// These types moved to the dependency-free `ocs_plugin_api` crate so add-ons
// can target a semver-stable contract. Re-exported here to keep the long-used
// `crate::modules::{CadModule, ToolDef, …}` paths stable across the codebase.
pub use ocs_plugin_api::ribbon::{
    CadModule, IconKind, ModuleEvent, RibbonGroup, RibbonItem, StyleKey, ToolDef,
};

// ── Module declarations ───────────────────────────────────────────────────

pub mod annotate;
pub mod block_editor;
pub mod draw;
pub mod insert;
pub mod layout;
pub mod manage;
pub mod mesh;
pub mod model;
pub mod node_graph;
pub mod arch;
pub mod mep;
pub mod mechanical;
pub mod plant;
pub mod civil;
pub mod surface;
pub mod parametric;
pub mod table_cell;
pub mod hatch_editor;
pub mod image_tab;
pub mod text_editor;
pub mod view;

#[cfg(test)]
mod prompt_default_format_tests;
#[cfg(test)]
pub(crate) mod prompt_units_test_support;

// ── Command tables ───────────────────────────────────────────────────────
pub mod panel_extras;
pub mod registry;
