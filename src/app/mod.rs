pub use crate::ui::messages::{
    ArrowKey, ColorPickTarget, LayerStateLayerFlag, LayerStateProperty, UiColor,
};
pub(crate) use crate::ui::window::find_replace::{FindMatchKey, FindPart, FindReplaceState, FindResult};
pub use crate::ui::window::open_progress::OpenProgress;
pub use crate::ui::messages::{
    ContextMenuNav, ModalKind, PasteFocus, RecentView, StartSection,
    SystemClipboardText,
};
#[cfg(not(target_arch = "wasm32"))]
pub use crate::ui::messages::{SaveContinuation, SaveOutcome, SavePurpose};
#[cfg(target_arch = "wasm32")]
pub use crate::ui::messages::WebSaveallEntry;
pub(crate) mod action_recorder;
#[cfg(test)]
mod action_recorder_tests;
pub(crate) mod alias;
#[cfg(windows)]
pub(crate) mod alt_code;
mod automation;
pub(crate) mod control;
pub mod plugin;
pub(crate) use ocs_prefs::config;
#[cfg(not(target_arch = "wasm32"))]
pub use automation::{export_headless, run_batch, serve};

/// `--headless-session`: the editor's control bridge on a session without a
/// window, for `--mcp --headless`.
#[cfg(not(target_arch = "wasm32"))]
pub fn serve_headless_session(read_only: bool) {
    control::serve_headless(read_only)
}
mod annotation_data;
mod array_grips;
mod block_action_bars;
mod block_actions;
mod plan_lock;
#[cfg(test)]
mod plan_lock_tests;
mod server_prompt;
#[cfg(test)]
mod server_prompt_tests;
#[doc(hidden)]
pub use block_actions::{BlockBenchClipboard, BlockBenchHarness};
mod block_alignment;
mod block_authoring_edit;
mod block_constraint_status;
mod block_construction;
mod block_cycle_order;
mod block_editor;
#[cfg(test)]
mod block_editor_tests;
mod block_feedback;
mod block_grip_set;
mod block_lookup;
mod block_parameter_properties;
mod quick_properties;
mod rollover;
mod property_box_vars;
mod block_properties;
mod block_properties_table;
#[cfg(test)]
mod block_properties_tests;
mod block_save_as;
mod block_test;
#[cfg(test)]
mod block_test_tests;
mod block_visibility;
#[cfg(test)]
mod bricscad_visibility_tests;
#[cfg(test)]
mod visibilitystates_tests;
pub(crate) use crate::calc;
mod command_driver;
#[cfg(test)]
mod command_line_claim_tests;
#[cfg(test)]
mod hatch_imperial_tests;
#[cfg(test)]
mod hatch_boundary_source_tests;
#[cfg(test)]
mod hatch_tab_tests;
#[cfg(test)]
mod power_dim_tests;
#[cfg(test)]
mod measurement_setvar_tests;
#[cfg(test)]
mod base_point_tests;
pub(crate) use crate::modules::annotate::extraction_catalog;
mod attr_editor;
mod insert_attributes;
#[cfg(test)]
mod insert_attributes_tests;
#[cfg(test)]
mod insert_units_tests;
#[cfg(test)]
mod placed_block_tests;
#[cfg(test)]
mod ifccad_instance_clip_tests;
#[cfg(test)]
mod insunits_default_tests;
#[cfg(test)]
mod mocoro_tests;
#[cfg(test)]
mod work_count_tests;
pub(crate) use command_driver::{copy_to_clipboard_kernel, paste_entities_kernel, PasteSpace};
mod assistant;
pub(crate) mod commands;
#[doc(hidden)]
#[cfg(any(test, not(target_arch = "wasm32")))]
pub use commands::ModelImportBenchHarness;
#[cfg(test)]
mod constraint_edit_tests;
#[cfg(test)]
mod dim_constraint_value_tests;
#[cfg(test)]
mod region_profile_tests;
mod dim_variables;
pub(crate) mod dim_viewport;
#[cfg(test)]
mod dimension_convert_tests;
#[cfg(test)]
mod dimension_polyline_reference_tests;
#[cfg(test)]
mod dimension_snapped_point_tests;
#[cfg(test)]
mod dimension_preview_tests;
mod dock;
mod drafting_settings;
#[cfg(test)]
mod drafting_settings_toggle_tests;
#[cfg(test)]
mod drafting_settings_units_tests;
mod drawing_properties;
mod drawing_views;
mod viewport_details;
pub(crate) mod filter_dialog;
mod find_replace;
pub(crate) use crate::text_match;
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) mod background_jobs;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod deferred_meshes;
mod geographic_location;
mod live_map;
#[cfg(not(target_arch = "wasm32"))]
mod sheet_publish;
pub(crate) mod plugin_frame;
pub(crate) mod plugin_run;
#[cfg(not(target_arch = "wasm32"))]
mod plugin_work;
pub(crate) mod helpers;
mod history;
#[cfg(test)]
mod balloon_place_tests;
#[cfg(test)]
mod label_place_tests;
#[cfg(test)]
mod dimension_text_place_tests;
mod layer_filter_store;
mod layer_filters;
#[doc(hidden)]
#[cfg(any(test, not(target_arch = "wasm32")))]
pub use layer_filters::LayerRefreshBenchHarness;
pub(crate) mod layer_groups;
pub(crate) mod layer_import;
mod layer_walk;
#[cfg(test)]
mod layer_walk_tests;
mod layers;
#[cfg(test)]
mod linetype_manager_tests;
mod measurement;
mod measurement_labels;
mod model_ops;
mod arch_styles;
mod building;
mod building_sections;
mod toolset_mechanical;
mod toolset_mep;
mod toolset_parts;
mod toolset_plant;
mod civil;
#[cfg(test)]
mod civil_tests;
#[cfg(test)]
mod surface_tie_tests;
mod civil_packages;
mod civil_query;
mod objects_query;
mod meshing;
mod surfacing;
mod system_clipboard;
mod setting_value;
mod sysvars;
pub(crate) mod xref_pick;

mod solid_edit_ops;
mod mtext_editor;
pub(crate) use mtext_editor::prefs as mtext_prefs;
#[cfg(test)]
mod import_command_tests;
#[cfg(test)]
mod helix_typed_values_tests;
#[cfg(test)]
mod template_annotation_scale_tests;
#[cfg(test)]
mod template_current_layer_tests;
#[cfg(test)]
mod list_history_tests;
#[cfg(test)]
mod mtext_follows_style_tests;
#[cfg(test)]
mod mtext_import_tests;
#[cfg(test)]
mod mtext_style_from_selection_tests;
#[cfg(test)]
mod named_selection_filters_tests;
mod navigation;
pub(crate) mod node_graph;
#[cfg(test)]
mod object_isolation_tests;
#[cfg(test)]
mod slice_tests;
mod options_session;
/// Pure panel-surface event routing (api v29): pointer semantics, drag
/// state machine, per-surface event identity. Host-owned input; no
/// renderer or wire coupling.
pub use crate::ui::panel_events;
#[cfg(test)]
mod paste_special_tests;
#[cfg(not(target_arch = "wasm32"))]
pub mod plugin_host;
mod symbol_names;
#[cfg(test)]
mod named_parameters_dialog_tests;
/// Pure panel surface store (api v29): publish/ownership/revision
/// semantics for plugin-declared scene surfaces. Compiles for wasm too —
/// the web runtime has no plugin host, so the store stays empty there and
/// panels render exactly their legacy bodies.
pub mod panel_surfaces;
#[cfg(test)]
mod parameter_units_tests;
mod ifc_inspection;
mod presspull_ops;
pub(crate) mod properties;
#[doc(hidden)]
pub use properties::aggregate_selection;
mod purge_dialog;
#[cfg(test)]
mod qselect_tests;
mod quick_calc;
mod recent;
/// `pub(crate)` so the host's kind registry (`plugin::kinds`, stage S03a)
/// can build a kind's generic record catalog from this module's field walk.
pub(crate) mod record_api;
mod review_notes;
#[cfg(test)]
mod review_notes_tests;
/// `pub(crate)` so the host's bounded reads (`plugin::reads`, stage S03b)
/// can serve a kind's decoded `/civil` values. The reads have no web build,
/// so the re-export is gated out there with them.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use civil::civil_reads::civil_values;
mod rename_dialog;
#[cfg(not(target_arch = "wasm32"))]
pub mod rest_host;
mod design_center;
mod saved_filters;
pub(crate) use ocs_prefs::settings;
#[cfg(test)]
mod config_tests;
#[cfg(test)]
mod constraint_units_tests;
mod shortcuts;
mod startup;
pub(crate) mod style_ops;
mod tab_document;
mod table_cell_edit;
#[cfg(test)]
mod table_inplace_tests;
#[cfg(test)]
mod table_fit_tests;
mod table_cells_clipboard;
#[cfg(test)]
mod table_cells_clipboard_tests;
mod text_inline;
#[cfg(test)]
mod text_start_tests;
#[cfg(test)]
mod text_style_data_tests;
mod text_style_draft;
#[cfg(test)]
mod text_style_font_picker_tests;
#[cfg(test)]
mod text_style_layout_tests;
#[cfg(test)]
mod text_style_manager_tests;
#[cfg(test)]
mod text_style_pending_tests;
#[cfg(test)]
mod text_style_ui_tests;
#[cfg(test)]
mod text_style_update_tests;
pub(crate) mod text_style_users;
mod tolerance_dialog;
pub(crate) mod tool_form;
pub(crate) mod tool_windows;
#[cfg(test)]
mod undo_sweep_tests;
#[cfg(test)]
mod command_name_table_tests;
mod update;
#[cfg(test)]
mod table_content_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod plugin_dialog_owner_tests;
mod view;
#[cfg(test)]
mod view_spacing_tests;
#[cfg(test)]
mod ordinate_text_tests;
#[cfg(test)]
mod dimcontinue_angular_tests;
#[cfg(test)]
mod viewport_dimension_tests;
mod visibility;
mod start_state;
mod state;

pub use style_ops::StyleKind;

// The expression evaluator lives in `entities::expr_eval`. This private
// import keeps `crate::app::expr_eval` working for the code in `app`, and
// only for it: code outside `app` uses the `entities` path.
use crate::entities::expr_eval;

/// The Quad display-option message. Defined in `update/context_menu.rs` next
/// to the quad glue and re-exported so the whole crate reaches it as
/// `crate::QuadOptionMsg` (Options window, status-bar popup).
pub use update::context_menu::QuadOptionMsg;

/// Re-exported `pub` (not `pub(crate)`) so the `cargo bench` harness
/// (`benches/`, an external crate) can measure the real grip-budget helper as
/// `ui_grip_budget`. The `properties` / `settings` modules themselves stay
/// private / `pub(crate)`; only these two names are reachable externally.
pub use properties::apply_grip_budget;
pub use settings::MAX_SELECTED_GRIPS;
/// Re-exported for the `cargo bench` harness (`ui_selection_overlay`
/// constructs `CrosshairOptions`, which names these types). Modules stay
/// as they are; only these two names are reachable externally.
pub use settings::{CursorType, IsoPlane};

use crate::io::plot_style::PlotStyleTableExt as _;
use tab_document::DocumentTab;


/// Which UCS-icon grip is being dragged. `Origin` slides the UCS origin within
/// its own plane; `XAxis`/`YAxis` rotate the UCS so that axis points at the
/// cursor (the other in-plane axis follows, Z fixed); `ZAxis` turns Z to the
/// cursor, keeping X as close to where it was as it can. The cursor is mapped
/// onto the UCS plane every move, so no extra drag-start state is needed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UcsGripKind {
    Origin,
    XAxis,
    YAxis,
    ZAxis,
}

/// Cursor dwelling over a grip. When `started.elapsed() >=` the popup
/// threshold the multi-functional menu opens (`grip_popup`).
#[derive(Clone, Debug)]
pub struct GripHover {
    pub document: u64,
    pub handle: document::Handle,
    pub grip_id: usize,
    pub screen: iced::Point,
    pub started: iced::time::Instant,
}

/// Cursor dwell awaiting a rollover hit-test. Refreshed on every idle
/// move; `HoverDwellTick` runs the pick once `last_move_at.elapsed()`
/// crosses `HOVER_DWELL_MS`. `point` and `tile_size` are tile-local so
/// the deferred pick uses the same projection the move handler would
/// have — picking with the full canvas bounds in a tiled layout matches
/// the wrong entity under the cursor.
#[derive(Clone, Debug)]
pub struct HoverDwell {
    pub last_move_at: iced::time::Instant,
    pub point: iced::Point,
    pub tile_size: (f32, f32),
    pub tab: usize,
    /// The camera generation when the cursor came to rest. A wheel zoom
    /// keeps the cursor still, so a dwell armed before the zoom would fire
    /// mid-navigation and stall it; a tick that finds this changed restarts
    /// the rest clock on the new view instead of picking (#3339).
    pub camera_generation: u64,
}

/// Raw (unfiltered) box hits from the last preview. This is only used for
/// an unchanged, indexed, flat model view; all other views use a full pick.
struct BoxPreviewCache {
    tab_id: u64,
    geometry_epoch: u64,
    camera_generation: u64,
    anchor: iced::Point,
    cursor: iced::Point,
    crossing: bool,
    bounds: iced::Rectangle,
    view: glam::Mat4,
    eye: glam::DVec3,
    wires: crate::scene::WireSet,
    index: Arc<crate::scene::pick::interaction_index::InteractionIndex>,
    handles: rustc_hash::FxHashSet<document::Handle>,
    ordered_hits: Option<Vec<document::Handle>>,
    #[cfg(test)]
    incremental: bool,
}

/// What the last executed settled-rollover pick saw, so a re-armed tick can
/// tell that a repeat would run identically and skip the O(N) sweep
/// (docs/quad-menu.md §3.4). `point` is tile-local like [`HoverDwell::point`];
/// the move count disqualifies any cursor move since — including one away
/// and back — and the epoch / generation / user-pref tokens disqualify a
/// scene, camera or pick-relevant preference change without a move.
#[derive(Clone, Debug, PartialEq)]
pub struct QuadDwellPick {
    pub tab: usize,
    pub point: iced::Point,
    pub move_seq: u64,
    pub geometry_epoch: u64,
    pub camera_generation: u64,
    pub selection_preview: u8,
    pub pick_box: i32,
}

/// Cursor dwell awaiting a deferred object-snap pass while a command is
/// active. Refreshed on every move; `SnapDwellTick` runs the full snap
/// (hit_test_wires + interaction_candidates_near + snapper.snap) once
/// `last_move_at.elapsed()` crosses `SNAP_DWELL_MS`. Until then only a
/// cheap ray-plane projection feeds the live preview so the cursor keeps
/// following the pointer on large drawings. Once a settled snap is resolved,
/// keep the gate armed but stop requesting ticks until the next pointer move.
#[derive(Clone, Debug)]
pub struct SnapDwell {
    pub last_move_at: iced::time::Instant,
    /// Last expensive discrete-snap preview pass. The crosshair still follows
    /// every pointer event; this caps preview snapping to at most 60 Hz.
    pub last_preview_snap_at: iced::time::Instant,
    /// Slow queries get an adaptive gap, leaving time to draw live feedback.
    pub preview_snap_interval: std::time::Duration,
    pub point: iced::Point,
    pub tab: usize,
    /// Coalesce pointer moves into one preview rebuild on the next frame.
    pub preview_dirty: bool,
    /// Whether the current settled pointer position already has a full snap.
    pub snap_resolved: bool,
    /// When a moving pointer may next run the full snap, so Nearest, Tangent
    /// and the other continuous modes follow the cursor instead of waiting
    /// for it to stop.
    pub full_snap_due: iced::time::Instant,
}

impl SnapDwell {
    pub fn discrete_preview_due_at(&self, now: iced::time::Instant) -> bool {
        now.duration_since(self.last_preview_snap_at) >= self.preview_snap_interval
    }

    pub fn sample_interval(cost: std::time::Duration) -> std::time::Duration {
        cost.saturating_mul(2).clamp(
            std::time::Duration::from_millis(SNAP_PREVIEW_INTERVAL_MS as u64),
            std::time::Duration::from_millis(200),
        )
    }
}

/// How long the cursor must sit still before the idle rollover pick runs
/// when the moving pick (`hover_pick_due`) has not already answered it.
pub const HOVER_DWELL_MS: u128 = 500;

/// The smallest main window; a reported size below it is a minimized one.
pub const MAIN_WINDOW_MIN: (f32, f32) = (480.0, 320.0);

/// The object or vertex Tab, Shift+Tab or Shift+Space lit among those under
/// the cursor, with what tells that it is still the one there.
#[derive(Clone, Copy)]
struct LitCycle {
    tab_id: u64,
    /// The cursor (canvas pixels) the overlapping objects were found at.
    point: Point,
    handle: document::Handle,
    /// The vertex of `handle` that is lit; `None` for the object itself.
    vertex: Option<CycleVertex>,
    camera_generation: u64,
    geometry_epoch: u64,
}

/// A vertex Tab, Shift+Tab and Shift+Space reach after the objects under the
/// cursor: a grip of an object that need not be selected.
#[derive(Clone, Copy)]
struct CycleVertex {
    handle: document::Handle,
    grip_id: usize,
    /// Where it is on screen (canvas pixels) while the view stays.
    screen: Point,
    /// Not a grip but a part a Ctrl+click picks (`grip_id` its key), at this
    /// point of the drawing.
    part: Option<glam::DVec3>,
}

struct SelectionCycle {
    tab_id: u64,
    point: Point,
    handles: Vec<document::Handle>,
    modifiers: Option<(bool, bool)>,
    /// A command's object pick (TRIM, EXTEND, ...): the picked point, fed
    /// with the chosen object.
    entity_pick: Option<glam::DVec3>,
    /// A selection click's list (`modifiers` set): the selection before it
    /// opened. The list box picks live, as the first candidate on opening
    /// and each row the cursor rests on, on top of this.
    before: Option<(Vec<document::Handle>, Vec<document::Handle>)>,
    /// The candidate the live pick has applied.
    live: Option<document::Handle>,
}

/// The settled hover pick skips its wire sweep when the pick aperture holds
/// more than this many candidate segments: past it, every wire in the box is
/// a plausible hit and the sweep costs more than the rollover highlight is
/// worth. Click picks keep their full sweep — a deliberate user action earns
/// the cost.
pub const HOVER_CANDIDATE_CAP: usize = 16384;
/// How long the cursor must sit still before the active-command object-snap pass runs.
pub const SNAP_DWELL_MS: u128 = 60;
/// Shortest gap between full snap passes while the pointer keeps moving. A
/// pass that takes longer stretches the gap to four times its cost.
pub const SNAP_MOVING_MS: u64 = 50;
/// Maximum live discrete-snap preview rate while a drawing command is active.
pub const SNAP_PREVIEW_INTERVAL_MS: u128 = 16;
/// A full pointer-move pass costing at least this much cannot keep up with the
/// rate a mouse reports at, so the moves arriving behind it are coalesced
/// instead of queued. Under it nothing is deferred: a pass that fits inside a
/// frame already answers faster than the display can show, and the queue it
/// leaves behind is empty.
pub const MOVE_COALESCE_FROM_MS: u64 = 8;

/// Where Ctrl has taken a hot polyline grip. `grip_id` and `world` describe the
/// grip as it was picked up; `active_grip_id` is the grip the current stage
/// holds, which differs while a new vertex is being placed.
#[derive(Clone, Copy, Debug)]
pub struct GripCtrlCycle {
    pub handle: document::Handle,
    pub grip_id: usize,
    pub is_translate: bool,
    pub world: glam::DVec3,
    pub stage: usize,
    pub active_grip_id: usize,
    /// Remove Vertex / Convert to Line: applied by the next click.
    pub one_shot: Option<crate::scene::model::object::GripMenuAction>,
}

/// A grip mode Space switched to: Move, Rotate, Scale and Mirror run their
/// command from the grip, which comes back hot when Space reaches Stretch.
#[derive(Clone, Debug)]
pub struct GripModeCycle {
    pub grip: crate::scene::pick::grip::GripEdit,
    pub mode: crate::ui::popup::context_menu::GripMenuCmd,
    pub copy: bool,
    /// The running command's name, so a later command is not taken for it.
    pub command: &'static str,
}

/// Open multi-functional-grip popup state.
#[derive(Clone, Debug)]
pub struct GripPopup {
    pub handle: document::Handle,
    pub grip_id: usize,
    pub anchor: iced::Point,
    pub items: Vec<crate::scene::model::object::GripMenuItem>,
    pub selected: usize,
    /// Whether a click-opened menu stays visible away from its grip.
    pub pinned: bool,
}

/// Pending follow-up value for grip-menu actions that need a number
/// (Lengthen / Radius / Arc Length / Rotate Text). Lengthen can also resolve
/// from a viewport point; otherwise the next typed number is parsed and routed
/// into `apply_grip_menu_value` for `(handle, grip_id, action)`.
#[derive(Clone, Debug)]
pub struct GripPendingValue {
    pub handle: document::Handle,
    pub grip_id: usize,
    pub action: crate::scene::model::object::GripMenuAction,
    pub label: &'static str,
    /// A radius prompt that takes the diameter (`D` typed at it).
    pub diameter: bool,
}

pub use crate::filter::qselect_state::*;

use crate::snap::Snapper;
use crate::ui::{CommandLine, Ribbon, StatusBar};
use document::types::{Color as AcadColor, LineWeight};

use iced::time::Instant;
use iced::window;
use iced::{Point, Task, Theme};
use std::sync::Arc;

pub(super) const POLY_START_DELAY_MS: u128 = 250;
pub(super) const VARIES_LABEL: &str = "*VARIES*";

// ── File-open progress ─────────────────────────────────────────────────────
pub use crate::io::{
    OPEN_PHASE_CACHING, OPEN_PHASE_FINALIZING, OPEN_PHASE_PARSING, OPEN_PHASE_READING,
    OPEN_PHASE_XREF,
};

// ── Application state ──────────────────────────────────────────────────────

/// Drawing defaults ADDSELECTED overrides while it draws a new object matching a
/// template, then restores so the current layer/colour/linetype/lineweight are
/// left unchanged (issue #239).
struct AddSelectedRestore {
    layer_name: String,
    layer_handle: document::types::Handle,
    color: AcadColor,
    transparency: document::types::Transparency,
    linetype_name: String,
    linetype_handle: document::types::Handle,
    line_weight: i16,
    lt_scale: f64,
    dimstyle_name: String,
    dimstyle_handle: document::types::Handle,
    tab_active_layer: String,
    tab_layers_current: String,
    ribbon_layer: String,
    ribbon_color: Option<AcadColor>,
    ribbon_linetype: String,
    ribbon_lineweight: Option<LineWeight>,
}

/// What the Space / Enter keys currently mean at the command line. One
/// decision point (`OpenCADStudio::text_entry_mode`) for every keyboard
/// route that used to re-derive the answer from editor state.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TextEntryMode {
    /// Normal command line: Space submits, Enter finalises.
    Command,
    /// MText preview pane: every key is literal content, Enter is a line break.
    MTextPreview,
    /// Free-form text prompt (table cell content, TEXT / MTEXT bodies):
    /// Space is literal, typed case is preserved, Enter finishes the edit,
    /// Shift+Enter inserts a line break.
    FreeText,
}

pub(crate) fn delobj_deletes_auxiliary(value: i16, creates_surface: bool) -> bool {
    value == 2 || (value == 3 && !creates_surface)
}

/// Screenshot `window`, or `None` when it has no area. A minimized window
/// has a 0x0 surface, and iced's renderer panics reading one back ("buffer
/// slices can not be empty"), so its size is asked first.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn screenshot_if_drawn(
    window: iced::window::Id,
) -> Task<Option<iced::window::Screenshot>> {
    iced::window::size(window).then(move |size| {
        if size.width <= 0.0 || size.height <= 0.0 {
            Task::done(None)
        } else {
            iced::window::screenshot(window).map(Some)
        }
    })
}

/// The viewport VPMAX enlarged in a drawing, as it was before: VPMIN puts
/// its rectangle, its view and its annotation scale back.
#[derive(Clone, Debug)]
pub(crate) struct VpMaxState {
    /// The Layout object, which keeps its handle through a rename.
    pub layout: document::Handle,
    pub handle: document::Handle,
    pub viewport: Box<document::entities::Viewport>,
    pub annotation_scale: Option<document::Handle>,
    pub scale: f64,
}

impl VpMaxState {
    /// Whether the layout and the viewport are still in the drawing: an undo
    /// or a deleted layout takes them away.
    pub(crate) fn is_live(&self, document: &document::Document) -> bool {
        matches!(
            document.objects.get(&self.layout),
            Some(document::objects::ObjectType::Layout(_))
        ) && matches!(
            document.get_entity(self.handle),
            Some(document::EntityType::Viewport(_))
        )
    }
}

pub(super) struct OpenCADStudio {
    /// The application's run (`Lifecycle`).
    pub(crate) lifecycle: Lifecycle,
    /// Data extraction tables gone out of date (`ExtractionState`).
    pub(crate) extraction: ExtractionState,
    /// Customised context menus and ribbon, and the menu bar popup (`MenuEditing`).
    pub(crate) menus: MenuEditing,
    /// The pick index being built off the UI thread, and the ones queued (`InteractionIndexState`).
    pub(crate) interaction_index: InteractionIndexState,
    /// The graphics adapter's status (`GpuState`).
    pub(crate) gpu: GpuState,
    /// The colour picker and its colour books (`ColorPickerState`).
    pub(crate) colors: ColorPickerState,
    /// The multiline, multileader and dimension style lists' selection (`StyleDialogs`).
    pub(crate) style_dialogs: Box<StyleDialogs>,
    /// Sheet sets and publishing (`SheetSets`).
    pub(crate) sheet_sets: Box<SheetSets>,
    /// The palettes (`Palettes`).
    pub(crate) palettes: Box<Palettes>,
    /// The dynamic input boxes' reshaping and coordinate mode (`DynInputUi`).
    pub(crate) dyn_ui: DynInputUi,
    /// The points a command was given (`PointInput`).
    pub(crate) point_input: PointInput,
    /// Modifier keys held and the overrides they drive (`KeyState`).
    pub(crate) keys: KeyState,
    /// What a save has warned about (`SaveWarnings`).
    pub(crate) save_warnings: SaveWarnings,
    /// The working copies of the smaller modal dialogs (`DialogStates`).
    pub(crate) dialogs: Box<DialogStates>,
    /// The attribute definition, insert attributes and Block Attribute Manager dialogs (`AttributeDialogs`).
    pub(crate) attribute_dialogs: Box<AttributeDialogs>,
    /// The Field dialog and its formula and number format editors (`FieldDialogs`).
    pub(crate) field_dialogs: Box<FieldDialogs>,
    /// The visual style bar and menu, and the navigation cube's opacity (`RenderModeMenu`).
    pub(crate) render_menu: RenderModeMenu,
    /// Hovering, selecting and dragging the UCS icon's grips (`UcsIconUi`).
    pub(crate) ucs_icon_ui: UcsIconUi,
    /// Constraint bars, forms and the last constraint commands (`ConstraintUi`).
    pub(crate) constraint_ui: ConstraintUi,
    /// The application's OS windows (`AppWindows`).
    pub(crate) windows: AppWindows,
    /// What the Start page fetched (`StartFeeds`).
    pub(crate) start_feeds: StartFeeds,
    /// The drawing tabs' hover and menus (`DocTabsUi`).
    pub(crate) doc_tabs_ui: DocTabsUi,
    /// Drawings being opened, saved and autosaved (`FileJobs`).
    pub(crate) file_jobs: Box<FileJobs>,
    /// The interface theme and the canvas colours, with their inputs (`ThemeState`).
    pub(crate) theme: ThemeState,
    /// Command scripts being run (`ScriptRunner`).
    pub(crate) scripts: ScriptRunner,
    /// Fonts a drawing needs that are not installed, and fetching them (`MissingFontsUi`).
    pub(crate) missing_fonts_ui: MissingFontsUi,
    /// The LISP files of the customization files.
    pub(crate) cui_lisp: Box<update::LispState>,
    /// The question about the servers of a drawing's references.
    pub(crate) server_prompt: server_prompt::ServerPrompt,
    /// The plot style table editor (`PlotStylePanel`).
    pub(crate) plot_style_panel: PlotStylePanel,
    /// What was copied (`ClipboardState`).
    pub(crate) copied: ClipboardState,
    /// The plugin manager and plugin panels (`PluginUi`).
    pub(crate) plugin_ui: PluginUi,
    /// Pointer work owed to a later frame (`PointerPulses`).
    pub(crate) pointer_pulses: PointerPulses,
    /// Object snap tracking in progress (`ObjectTracking`).
    pub(crate) otrack: ObjectTracking,
    /// The Drafting Settings dialog's working copy (`DraftingSettingsUi`).
    pub(crate) drafting_settings: DraftingSettingsUi,
    /// The status bar's popups and menus, the polar picker and the cycling badge (`StatusUi`).
    pub(crate) status_ui: StatusUi,
    /// The Start page's section, action width and templates (`StartPageUi`).
    pub(crate) start_page: StartPageUi,
    /// The web host (`WebState`); only the wasm build reads it.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) web: WebState,
    /// Point clouds' attach and colour map, the point tools and the Point Style dialog (`PointUi`).
    pub(crate) point_ui: PointUi,
    /// The command line window's history drag, move and text colour, and MTEXT typed at it (`CommandLineUi`).
    pub(crate) command_line_ui: CommandLineUi,
    /// Around the MTEXT editor (`MtextUi`).
    pub(crate) mtext_ui: MtextUi,
    /// The block dialogs (`BlockDialogs`).
    pub(crate) block_dialogs: Box<BlockDialogs>,
    /// Which panels and palettes are shown (`PanelsShown`).
    pub(crate) panels_shown: PanelsShown,
    /// Work the application owes once something else finishes (`PendingWork`).
    pub(crate) pending: Box<PendingWork>,
    /// Data links and data extraction (`DataLinks`).
    pub(crate) data_links: Box<DataLinks>,
    /// The command alias editor (`AliasEditor`).
    pub(crate) alias_editor: AliasEditor,
    /// The Table Style manager (`TableStyleManager`).
    pub(crate) table_style_manager: TableStyleManager,
    /// The Multiline Style dialog's working copy (`MlineStyleDialog`).
    pub(crate) mline_style_dialog: MlineStyleDialog,
    /// The Save dialog and the save jobs it starts (`SaveDialogState`).
    pub(crate) save_dialog: SaveDialogState,
    /// Tool windows (`ToolWindowUi`).
    pub(crate) tool_ui: ToolWindowUi,
    /// The Auto Constrain settings dialog (`AutoConstrainDialog`).
    pub(crate) auto_constrain: AutoConstrainDialog,
    /// The Hatch panel (`HatchUi`).
    pub(crate) hatch_ui: HatchUi,
    /// The External References palette and attach (`XrefUi`).
    pub(crate) xref_ui: Box<XrefUi>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) ifc_work: Option<commands::ifc_work::Work>,
    pub(crate) ifc_review_scope: Option<(u64,u64,u64)>,
    ifc_inspections:ifc_inspection::InspectionQueue<(u64,u64,u64,crate::ui::window::xref_manager::XrefRowId)>,
    /// What Clean Screen hid, to show it again (`CleanScreenSaved`).
    pub(crate) clean_screen_saved: CleanScreenSaved,
    /// The layout list, its manager and renames (`LayoutUi`).
    pub(crate) layout_ui: LayoutUi,
    /// Annotation scales (`AnnotationScaleUi`).
    pub(crate) anno_scale: AnnotationScaleUi,
    /// The object-snap popups and the snap marker settings they edit (`SnapUi`).
    pub(crate) snap_ui: SnapUi,
    /// The Plot dialog and its preview (`PlotUi`).
    pub(crate) plot_ui: Box<PlotUi>,
    /// Selection state around the pick (`SelectionUi`).
    pub(crate) selection_ui: SelectionUi,
    /// Editing a table in place (`TableEditUi`).
    pub(crate) table_edit_ui: Box<TableEditUi>,
    /// The Layer Manager (`LayerManagerUi`).
    pub(crate) layer_manager: Box<LayerManagerUi>,
    /// The user settings the application uses as the settings file keeps
    /// them (`UserSettings`): read and written here, saved as they are.
    pub(crate) prefs: Box<crate::app::settings::UserSettings>,
    /// The PDF attach, password, SHX and import dialogs (`PdfDialogs`).
    pub(crate) pdf_dialogs: Box<PdfDialogs>,
    /// The style managers' renames, stages and imports (`StyleManager`).
    pub(crate) style_manager: Box<StyleManager>,
    /// The Options dialog (`OptionsDialog`).
    pub(crate) options_dialog: Box<OptionsDialog>,
    /// The in-canvas modal's frame (`ModalFrame`).
    pub(crate) modal_frame: ModalFrame,
    /// Mouse navigation in progress (`NavigationInput`).
    pub(crate) nav_input: NavigationInput,
    /// Grip editing (`GripEditing`).
    pub(crate) grip_edit: GripEditing,
    /// The scale list (`ScaleListDialog`).
    pub(crate) scale_list: ScaleListDialog,
    /// The recent files list (`RecentFiles`).
    pub(crate) recent: RecentFiles,
    /// Printing every layout (`PrintAll`).
    pub(crate) print_all: PrintAll,
    /// Model Space MultiPlot batch PDF dialog (`MultiPlotState`).
    pub(crate) multiplot: MultiPlotState,
    /// The Enhanced Attribute Editor (`AttributeEditor`).
    pub(crate) attribute_editor: AttributeEditor,
    /// The Linetype Manager (`LinetypeManager`).
    pub(crate) linetype_manager: LinetypeManager,
    /// The keyboard shortcut editor (`ShortcutEditor`).
    pub(crate) shortcut_editor: ShortcutEditor,
    /// The customization in effect: the shipped file, the partial files
    /// and the user's edits (toolbars, menus, the QAT).
    pub(crate) cui: crate::ui::cui::merge::Cui,
    /// A toolbar being moved or reshaped.
    pub(crate) toolbars_ui: crate::ui::toolbars::ToolbarsUi,
    /// The Customize window's state while it is open.
    pub(crate) cui_editor: Option<Box<crate::ui::window::cui_editor::State>>,
    /// The Text Style manager (`TextStyleManager`).
    pub(crate) text_style_manager: Box<TextStyleManager>,
    /// The Table Style dialog's working copy (`TableStyleDialog`).
    pub(crate) table_style_dialog: Box<TableStyleDialog>,
    /// The Multileader Style dialog's text fields (`MleaderStyleDialog`).
    pub(crate) mleader_style_dialog: MleaderStyleDialog,
    /// The Hyperlink dialog (`HyperlinkDialog`).
    pub(crate) hyperlink_dialog: HyperlinkDialog,
    /// The 3D mouse (`SpaceMouseState`).
    pub(crate) space_mouse: SpaceMouseState,
    /// The quad menu (`QuadMenu`).
    pub(crate) quad_menu: QuadMenu,
    /// The tooltip with the properties of the object under the pointer.
    rollover: rollover::Rollover,
    /// Pointer state of the palette docks (`DockInteraction`).
    pub(crate) dock_ui: DockInteraction,
    /// The plugin host (`PluginHost`).
    pub(crate) plugins: Box<PluginHost>,
    control: control::State,
    tabs: Vec<DocumentTab>,
    active_tab: usize,
    tab_counter: usize,
    pub(crate) ribbon: Box<Ribbon>,
    /// Decoded DWG preview thumbnails for the Start page, keyed by path.
    /// `None` = the file has no readable preview (DXF, missing, WMF). Filled
    /// lazily by `refresh_recent_thumbs`; never read from a `view` call.
    recent_thumbs:
        std::collections::HashMap<std::path::PathBuf, Option<iced::widget::image::Handle>>,
    command_line: CommandLine,
    /// Collapsed Properties-panel section titles. This belongs to the app,
    /// rather than an individual document tab, so the same view preference is
    /// used by every currently open drawing/project.
    collapsed_property_sections: rustc_hash::FxHashSet<String>,
    status_bar: StatusBar,
    cursor_pos: Point,
    vp_size: (f32, f32),
    /// Full window size (w, h); used to anchor status-bar popups to their pill.
    win_size: (f32, f32),
    snapper: Snapper,
    /// Canvas-space cursor position where Quick Properties was last opened.
    quick_properties_anchor: Point,
    /// Where the panel was drawn beside it.
    quick_properties_seen: crate::scene::pick::selection_state::MenuPlacement,
    /// The drawing and the object a double-click showed Quick Properties
    /// for while the setting is off; it goes with the selection.
    quick_properties_for: Option<(u64, document::Handle)>,
    quick_properties_pos: Point,
    /// The reader of the files that node graph nodes read; a test gives
    /// one that panics.
    graph_file_reader: crate::app::node_graph::files::Reader,
    /// The surface list a Create Points > Surface command opened.
    surface_list: Option<crate::ui::window::surface_list::SurfaceList>,
    /// The large surfaces question, and its "do not ask again" for the session.
    surface_detail: Option<crate::ui::window::surface_detail::SurfaceDetail>,
    surface_detail_dont_ask: bool,
    /// PICKDRAG: 0 = two clicks, 1 = drag, 2 = either.
    pick_drag_mode: u8,
    /// LAYLOCKFADECTL, XDWGFADECTL and XFADECTL, profile settings each
    /// drawing's scene gets a copy of (`sync_display_options`).
    display_options: crate::scene::cache::block_cache::DisplayOptions,
    /// The pointer is on the viewport chip's outline switch: the active
    /// viewport keeps its outline there, so a wheel step shows at once.
    outline_switch_hover: bool,
    /// The Interface Settings popover's own state (its open list).
    interface_settings: crate::ui::interface_settings::State,
    spell: Option<crate::ui::window::spell_dialog::SpellState>,
    /// How many `apply_cmd_result` frames are on the stack. A handler that
    /// applies a follow-up result must not clear or drain the report its
    /// caller is still filling.
    result_depth: u32,
    /// How many command lines that answer their own prompts, or belong to a script, are being
    /// run. What such a line starts must be done when the next answer comes.
    pub(in crate::app) fed_lines: u32,
    /// Rejection message recorded when a script-restricted command chain fails mid-line.
    pub(in crate::app) script_command_rejected: Option<String>,
    /// The schema the next STEPOUT writes (`STEPOUT AP203|AP214|AP242`).
    step_schema: crate::io::step::Schema,
    /// Entity the Properties handlers act on instead of the selection, set
    /// only for the duration of a node-graph property write.
    pub(crate) property_target_override: Option<document::Handle>,
    /// A node-graph evaluation is recording; its writes join that one undo step.
    pub(crate) graph_undo_open: bool,
    /// Hides drawing UI overlays for one thumbnail capture frame.
    thumbnail_capture_clean: bool,
    /// Recently committed real colours, newest first.
    /// ACI and True Color remain semantically distinct even when their RGB matches.
    /// The open in-canvas modal dialog, if any (Plan B: shared overlay instead
    /// of OS windows).
    active_modal: Option<ModalKind>,
    /// Persistent dockable side panels registered by plugins.
    pub(crate) plugin_panels:
        std::collections::BTreeMap<String, crate::ui::window::plugin_panel::PluginPanelState>,
    /// Host-paged tables (api v51, S08): the host-side state of every
    /// host-paged table a registered panel carries, keyed by panel id and
    /// control id. The host serves the pages into it and commits direct
    /// cell edits from it; the panel state carries only the display
    /// projection.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) plugin_host_tables:
        std::collections::HashMap<(String, String), crate::app::plugin_host::host_tables::HostTableState>,
    /// Declarative scene surfaces published by plugins (api v29), keyed by
    /// panel id and owned by the authenticated plugin; a pure store — the
    /// UI projects from it, nothing here draws.
    pub(crate) panel_surfaces:
        crate::app::panel_surfaces::PanelSurfaceStore,
    /// Pointer semantics for panel scene surfaces (api v29): click vs
    /// drag, move coalescing, settle/cancel; per-surface event identity.
    pub(crate) panel_event_router:
        crate::app::panel_events::PanelEventRouter,
    /// Embedded documents open in their own program: the tab id, the
    /// object, the unpacked file and when it was last seen saved.
    ole_edits: Vec<(u64, document::Handle, std::path::PathBuf, Option<std::time::SystemTime>)>,
    /// Open in-place MText editor (toolbar + text area + live preview), if any.
    mtext_editor: Option<mtext_editor::MTextEditorState>,
    /// Open in-place single-line TEXT editor (plain text-entry box), if any.
    text_inline: Option<text_inline::TextInlineState>,
    // ── Command Aliases ───────────────────────────────────────────────────
    /// Command-line aliases: uppercase abbreviation → uppercase command
    /// ("L" → "LINE"). Loaded from `ocad.pgp` at boot and consulted before
    /// every dispatch (`resolve_alias`); user-editable via ALIASEDIT. See
    /// [`alias`].
    command_aliases: rustc_hash::FxHashMap<String, String>,
    // ── Named Parameters ──────────────────────────────────────────────────
    /// Working buffer for the PARAMETERS modal. Unlike `alias_editor_rows`,
    /// this isn't a copy of a separate app-level store — the real state
    /// lives per-document at `Scene::named_parameters`; this buffer is
    /// seeded from the active tab's table on open and only written back to
    /// it on Apply (`apply_named_parameter_editor_rows`,
    /// `src/app/named_parameters.rs`).
    named_parameter_editor_rows: Vec<crate::ui::window::named_parameters::ParamEditorRow>,
    named_parameter_editor_error: Option<String>,


    /// SDI 1: opening a drawing closes the current one first.
    pub(super) sdi: bool,
    /// OS window for the unsaved-changes confirmation dialog.


    /// The next EnterViewport moves to another viewport within a running
    /// command (Ctrl+R) and must not cancel it.
    viewport_switch_keeps_command: bool,
}

pub(crate) use state::*;

pub use crate::scene::clipboard::*;

pub use crate::ui::message::*;

/// How the primary application window opens: as it was left, or maximized
/// (Options).
#[cfg(not(target_arch = "wasm32"))]
fn main_window_settings(windows: &AppWindows) -> window::Settings {
    use helpers::build_window_icon;
    window::Settings {
        maximized: windows.main_maximized,
        size: windows.main_free.map_or(window::Settings::default().size, |free| {
            iced::Size::new(
                free.w.clamp(MAIN_WINDOW_MIN.0, 16384.0),
                free.h.clamp(MAIN_WINDOW_MIN.1, 16384.0),
            )
        }),
        min_size: Some(iced::Size::new(MAIN_WINDOW_MIN.0, MAIN_WINDOW_MIN.1)),
        // The app draws the title bar over the ribbon; macOS keeps its
        // frame for the traffic lights, over a content view that runs
        // under the hidden title.
        decorations: !crate::ui::title_bar::frameless(),
        #[cfg(target_os = "macos")]
        platform_specific: window::settings::PlatformSpecific {
            title_hidden: crate::ui::title_bar::drawn(),
            titlebar_transparent: crate::ui::title_bar::drawn(),
            fullsize_content_view: crate::ui::title_bar::drawn(),
        },
        icon: build_window_icon().and_then(|rgba| window::icon::from_rgba(rgba, 32, 32).ok()),
        exit_on_close_request: false,
        // A Wayland compositor has no StartupWMClass to go on: it resolves a
        // window's dock icon by matching the window's app_id against the
        // basename of an installed .desktop file. iced defaults the id to an
        // empty string, so nothing matched and the dock button came up blank
        // even though the AppImage ships both the .desktop and the icon.
        // (X11 uses the .desktop's StartupWMClass and was unaffected.)
        #[cfg(target_os = "linux")]
        platform_specific: window::settings::PlatformSpecific {
            application_id: crate::io::file_association::APP_ID.to_string(),
            ..Default::default()
        },
        ..Default::default()
    }
}

impl OpenCADStudio {
    /// Install the Start-page video list, decoding each thumbnail's JPEG into
    /// an image Handle exactly once (a fresh Handle per view frame would
    /// re-upload the texture every frame).
    fn set_videos(&mut self, videos: Vec<crate::videos::VideoEntry>) {
        if videos.is_empty() {
            return;
        }
        self.start_feeds.video_thumbs = videos
            .iter()
            .filter_map(|v| {
                let bytes = v.thumb.clone()?;
                Some((v.id.clone(), iced::widget::image::Handle::from_bytes(bytes)))
            })
            .collect();
        self.start_feeds.videos = videos;
    }

    /// The app before its settings are applied.
    fn at_start(config: &config::AppConfig) -> Self {
        // Boot with only the Welcome/Start tab. The user creates drawings
        // explicitly (File → New); we never auto-spawn Drawing1.
        let start_tab = DocumentTab::new_start();
        Self {
            lifecycle: Lifecycle::at_start(),
            extraction: ExtractionState::at_start(),
            menus: MenuEditing::at_start(),
            interaction_index: InteractionIndexState::at_start(),
            gpu: GpuState::at_start(),
            colors: ColorPickerState::at_start(),
            style_dialogs: Box::new(StyleDialogs::at_start()),
            sheet_sets: Box::new(SheetSets::at_start()),
            palettes: Box::new(Palettes::at_start()),
            dyn_ui: DynInputUi::at_start(),
            point_input: PointInput::at_start(),
            keys: KeyState::at_start(),
            save_warnings: SaveWarnings::at_start(),
            dialogs: Box::new(DialogStates::at_start()),
            attribute_dialogs: Box::new(AttributeDialogs::at_start()),
            field_dialogs: Box::new(FieldDialogs::at_start()),
            render_menu: RenderModeMenu::at_start(),
            ucs_icon_ui: UcsIconUi::at_start(),
            constraint_ui: ConstraintUi::at_start(),
            windows: AppWindows::at_start(),
            start_feeds: StartFeeds::at_start(),
            doc_tabs_ui: DocTabsUi::at_start(),
            file_jobs: Box::new(FileJobs::at_start()),
            theme: ThemeState::at_start(),
            scripts: ScriptRunner::at_start(),
            cui_lisp: Default::default(),
            server_prompt: Default::default(),
            missing_fonts_ui: MissingFontsUi::at_start(),
            plot_style_panel: PlotStylePanel::at_start(),
            copied: ClipboardState::at_start(),
            plugin_ui: PluginUi::at_start(),
            pointer_pulses: PointerPulses::at_start(),
            otrack: ObjectTracking::at_start(),
            drafting_settings: DraftingSettingsUi::at_start(),
            status_ui: StatusUi::at_start(),
            start_page: StartPageUi::at_start(),
            web: WebState::at_start(),
            point_ui: PointUi::at_start(),
            command_line_ui: CommandLineUi::at_start(),
            mtext_ui: MtextUi::at_start(),
            block_dialogs: Box::new(BlockDialogs::at_start()),
            panels_shown: PanelsShown::at_start(),
            pending: Box::new(PendingWork::at_start()),
            data_links: Box::new(DataLinks::at_start()),
            alias_editor: AliasEditor::default(),
            table_style_manager: start_state::table_style_manager(),
            mline_style_dialog: start_state::mline_style_dialog(),
            save_dialog: SaveDialogState::at_start(),
            tool_ui: ToolWindowUi::at_start(),
            auto_constrain: AutoConstrainDialog::at_start(),
            hatch_ui: HatchUi::at_start(),
            #[cfg(not(target_arch = "wasm32"))]
            ifc_work: None,
            ifc_review_scope: None,
            ifc_inspections:Default::default(),
            xref_ui: Box::new(start_state::xref_ui()),
            clean_screen_saved: CleanScreenSaved::at_start(),
            layout_ui: LayoutUi::at_start(),
            anno_scale: AnnotationScaleUi::at_start(),
            snap_ui: SnapUi::at_start(),
            plot_ui: Box::new(PlotUi::at_start()),
            selection_ui: SelectionUi::at_start(),
            table_edit_ui: Box::new(TableEditUi::at_start()),
            layer_manager: Box::new(LayerManagerUi::at_start()),
            prefs: Box::new(config.settings.clone()),
            pdf_dialogs: Box::new(PdfDialogs::at_start()),
            style_manager: Box::new(StyleManager::at_start()),
            options_dialog: Box::new(OptionsDialog::at_start()),
            modal_frame: ModalFrame::at_start(),
            nav_input: NavigationInput::at_start(),
            grip_edit: GripEditing::at_start(),
            scale_list: ScaleListDialog::at_start(),
            recent: RecentFiles::at_start(),
            print_all: PrintAll::default(),
            multiplot: MultiPlotState::default(),
            attribute_editor: AttributeEditor::at_start(),
            linetype_manager: LinetypeManager::default(),
            cui: crate::ui::cui::merge::Cui::shipped(),
            toolbars_ui: Default::default(),
            cui_editor: None,
            shortcut_editor: ShortcutEditor::default(),
            text_style_manager: Box::new(TextStyleManager::at_start()),
            table_style_dialog: Box::new(start_state::table_style_dialog()),
            mleader_style_dialog: MleaderStyleDialog::default(),
            hyperlink_dialog: HyperlinkDialog::at_start(),
            space_mouse: SpaceMouseState::at_start(),
            rollover: rollover::Rollover::default(),
            quad_menu: QuadMenu::at_start(),
            dock_ui: DockInteraction::at_start(),
            plugins: Box::new(PluginHost::at_start()),
            control: control::State::new(),
            tabs: vec![start_tab],
            active_tab: 0,
            tab_counter: 0,
            ribbon: Box::new(Ribbon::with_modules(crate::plugin::all_ribbon_modules())),
            recent_thumbs: std::collections::HashMap::new(),
            command_line: CommandLine::new().with_command_names(commands::command_line_names()),
            collapsed_property_sections: rustc_hash::FxHashSet::default(),
            status_bar: StatusBar::new(),
            cursor_pos: Point::ORIGIN,
            vp_size: (1280.0, 720.0),
            win_size: (1280.0, 720.0),
            snapper: Snapper::default(),
            quick_properties_anchor: Point::new(12.0, 12.0),
            quick_properties_seen: Default::default(),
            quick_properties_for: None,
            quick_properties_pos: Point::new(40.0, 40.0),
            graph_file_reader: crate::app::node_graph::files::read_file,
            surface_list: None,
            surface_detail: None,
            surface_detail_dont_ask: false,
            pick_drag_mode: 2,
            display_options: Default::default(),
            outline_switch_hover: false,
            interface_settings: Default::default(),
            spell: None,
            result_depth: 0,
            fed_lines: 0,
            script_command_rejected: None,
            step_schema: crate::io::step::Schema::Ap214,
            property_target_override: None,
            graph_undo_open: false,
            thumbnail_capture_clean: false,
            active_modal: None,
            plugin_panels: std::collections::BTreeMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            plugin_host_tables: std::collections::HashMap::new(),
            panel_surfaces:
                crate::app::panel_surfaces::PanelSurfaceStore::default(),
            panel_event_router:
                crate::app::panel_events::PanelEventRouter::new(),
            ole_edits: Vec::new(),
            mtext_editor: None,
            text_inline: None,
            sdi: false,
            // Command aliases (populated from ocad.pgp just after construction)
            command_aliases: rustc_hash::FxHashMap::default(),
            named_parameter_editor_rows: Vec::new(),
            named_parameter_editor_error: None,
            viewport_switch_keeps_command: false,
        }
    }

    /// What the crates below ask the application for.
    fn publish_checks() {
        commands::publish_runnable();
        crate::ui::runnable::publish_registered(&[]);
        // Surface records are built by the surface engine, not the codec.
        crate::entities::civil::use_surface_engine();
    }

    pub(crate) fn new() -> Self {
        Self::publish_checks();
        crate::sys::startup_times::mark("App::new: begin");
        let (config, config_notice) = config::AppConfig::load();
        crate::sys::startup_times::mark("App::new: config loaded");
        Self::with_config(config, config_notice)
    }

    /// The application as `config` starts it; `config_notice` is what to say
    /// about a settings file that could not be read.
    fn with_config(config: config::AppConfig, config_notice: Option<String>) -> Self {
        if let Err(error) = crate::i18n::set_language(config.settings.language) {
            eprintln!("Unable to apply saved UI language: {error}");
        }
        let mut app = Self::at_start(&config);
        crate::sys::startup_times::mark("App::new: struct built");
        // Restore the consolidated user config (settings.json) into live state
        // so preferences, recents, status-bar layout, ribbon density and print
        // options survive across sessions (issue #68). `last_saved_config` is
        // seeded below so the first change — not the boot — triggers a write.
        app.apply_config(config);
        // A settings file that could not be read was kept aside and the
        // defaults used: say so, rather than resetting silently.
        if let Some(notice) = config_notice {
            eprintln!("{notice}");
            app.command_line.push_error(&notice);
        }
        // MCP control starts as the button was left (#3126); `--http` needs it.
        #[cfg(not(target_arch = "wasm32"))]
        let forced = crate::app::control::http_bridge::gui_http_requested();
        #[cfg(target_arch = "wasm32")]
        let forced = false;
        app.control.enabled = app.control.start_enabled || forced;
        crate::sys::startup_times::mark("App::new: apply_config done");
        // Load command aliases from ocad.pgp (writes the shipped default file
        // on first launch). The hide-set keeps aliases out of autocomplete while
        // their target command still shows.
        app.command_aliases = alias::load_aliases();
        app.command_line.command_aliases = app.command_aliases.clone();
        crate::sys::startup_times::mark("App::new: aliases loaded");
        #[cfg(all(not(target_arch = "wasm32"), not(test)))]
        app.load_start_plugins();
        // Tests share one settings folder: each test starts from the
        // shipped customization, and loads the stored one when it asks.
        if !cfg!(test) {
            app.load_customization();
            app.start_in_default_workspace();
        }
        crate::sys::startup_times::mark("App::new: done");
        // Plugin panels numbered just now are not in the file yet: without
        // them here, the next settings check writes them.
        let mut on_disk = app.current_config();
        on_disk.dock.plugin_panels = app.dock_ui.dock.plugin_panels.clone();
        app.lifecycle.last_saved_config = Some(on_disk);
        app.sync_ribbon_layers();
        app
    }

    /// Load external plugin packages from the plugins folder once, then fold
    /// their ribbon tabs into the ribbon. Skipped under test/wasm.
    #[cfg(all(not(target_arch = "wasm32"), not(test)))]
    fn load_start_plugins(&mut self) {
        crate::sys::startup_times::mark("App::new: loading external plugins");
        for (id, res) in crate::plugin::external::load_at_startup(self) {
            if let Err(e) = res {
                if !crate::plugin::external::is_consent_hold_error(&e) {
                    let display_err = e.strip_prefix("plugin_lockfile_error: ").unwrap_or(&e);
                    self.command_line.push_error(
                        crate::tf!("Plugin '{id}' failed to load: {e}", e = display_err)
                            .as_ref(),
                    );
                }
                self.plugins.plugin_load_errors.insert(id, e);
            }
        }
        crate::sys::startup_times::mark("App::new: external plugins loaded");
        self.plugin_ui.loaded_plugin_ids = crate::plugin::external::loaded_ids().into_iter().collect();
        self.plugin_ui.external_plugins = crate::plugin::external::discover();
        self.pending.pending_plugin_approvals =
            crate::plugin::external::collect_pending_approvals(&self.plugin_ui.external_plugins);
        self.plugins.plugin_lockfile_error = crate::plugin::external::lockfile_error_summary();
        if !self.pending.pending_plugin_approvals.is_empty() {
            self.pending.pending_startup_modals
                .push_back(ModalKind::PluginConsent);
        }
        self.rebuild_ribbon_modules();
    }

    #[cfg(test)]
    pub(crate) fn new_for_test() -> Self {
        Self::publish_checks();
        // The default settings, not the stored ones: tests of one process
        // share a settings folder, and one that saved `GRIPOBJLIMIT` once made
        // the grip-limit test see 32767 where it expected the default.
        let mut app = Self::with_config(config::AppConfig::default(), None);
        // MText tests exercise editing behavior, not the platform spell-check
        // COM server. Keep its thread-local interface out of short-lived test
        // worker threads, whose teardown order differs from the app UI thread.
        crate::app::mtext_editor::prefs::update_prefs(|prefs| prefs.spell_check = false);
        app.lifecycle.last_saved_config = Some(app.current_config());
        app
    }

    /// Test hook for transports outside `crate::app` (the REST routing
    /// tests): push a fresh tab and return its document id, so a second
    /// open document can be addressed without reaching into `tabs`.
    #[cfg(test)]
    pub(crate) fn push_test_document(&mut self) -> u64 {
        let tab = tab_document::DocumentTab::new_drawing(1000 + self.tabs.len());
        let id = tab.id;
        self.tabs.push(tab);
        id
    }

    /// Open a declarative plugin modal dialog on the currently active tab.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn open_plugin_dialog(&mut self, def: ocs_plugin_api::dialog::DialogDef) {
        let tab = self.active_tab;
        self.open_plugin_dialog_on_tab(tab, def, None);
    }

    /// Open a declarative plugin modal dialog associated with `tab` and an optional `explicit_plugin_id`.
    pub(crate) fn open_plugin_dialog_on_tab(
        &mut self,
        tab: usize,
        def: ocs_plugin_api::dialog::DialogDef,
        explicit_plugin_id: Option<String>,
    ) {
        self.dialogs.tool_form = None;
        // A host-paged table is a dock-panel binding: a modal dialog that
        // carries one opens with a note in place of the control, and no
        // page is ever served for it.
        for control in &def.rows {
            for control in &control.controls {
                let mut stack = vec![control];
                while let Some(control) = stack.pop() {
                    match control {
                        ocs_plugin_api::dialog::DialogControl::HostPagedTable { id, .. } => {
                            eprintln!(
                                "[plugin] dialog {:?}: the host-paged table {id:?} opens in \
                                 a dock panel, not in a dialog",
                                def.title
                            );
                        }
                        ocs_plugin_api::dialog::DialogControl::Row { controls, .. }
                        | ocs_plugin_api::dialog::DialogControl::Column { controls, .. }
                        | ocs_plugin_api::dialog::DialogControl::Sized { controls, .. }
                        | ocs_plugin_api::dialog::DialogControl::Scroll { controls, .. }
                        | ocs_plugin_api::dialog::DialogControl::Fields { controls, .. }
                        | ocs_plugin_api::dialog::DialogControl::Tabs {
                            pages: controls, ..
                        }
                        | ocs_plugin_api::dialog::DialogControl::Popup { controls, .. } => {
                            stack.extend(controls.iter());
                        }
                        _ => {}
                    }
                }
            }
        }
        // A dialog of the running command, not one that another plugin shows
        // beside it.
        let of_command = self
            .tabs
            .get(tab)
            .and_then(|t| t.active_cmd.as_ref()?.plugin_command())
            .is_some_and(|c| {
                explicit_plugin_id.is_none() || c.owner_plugin_id() == explicit_plugin_id.as_deref()
            });
        let (tab_id, plugin_id, command_id) = if let Some(t) = self.tabs.get(tab) {
            let pid = explicit_plugin_id.or_else(|| {
                t.active_cmd
                    .as_ref()
                    .and_then(|c| c.plugin_command().and_then(|c| c.owner_plugin_id()).map(str::to_string))
            });
            let cid = t.active_cmd.as_ref().and_then(|c| c.plugin_command().and_then(|c| c.plugin_command_id()));
            (Some(t.id), pid, cid)
        } else {
            (None, explicit_plugin_id, None)
        };
        // The next dialog of the same answer comes in the window of the last.
        if def.fit_window {
            self.refit_tool_window(ModalKind::PluginDialog);
        }
        let mut state = crate::ui::window::plugin_dialog::PluginDialogState::new(def)
            .with_owner(tab_id, plugin_id, command_id);
        state.of_command = of_command;
        self.plugins.plugin_dialog_state = Some(state);
        self.active_modal = Some(ModalKind::PluginDialog);
    }

    /// Show `def` in place of the open plugin dialog, which keeps its owner.
    pub(crate) fn replace_plugin_dialog(&mut self, def: ocs_plugin_api::dialog::DialogDef) {
        self.plugins.last_list_click = None;
        let Some(state) = &mut self.plugins.plugin_dialog_state else { return };
        let fit_window = def.fit_window;
        let of_command = state.of_command;
        *state = crate::ui::window::plugin_dialog::PluginDialogState::new(def)
            .with_owner(state.tab_id, state.plugin_id.clone(), state.command_id);
        state.of_command = of_command;
        if fit_window {
            self.refit_tool_window(ModalKind::PluginDialog);
        }
    }

    /// Whether a plugin dialog that blocks the main window is open (#6225).
    pub(crate) fn plugin_dialog_blocks(&self) -> bool {
        self.dialog_open(ModalKind::PluginDialog)
            && self
                .plugins
                .plugin_dialog_state
                .as_ref()
                .is_some_and(|state| state.def.blocking)
    }

    /// Whether the open plugin dialog belongs to a command that another one
    /// has replaced. A command that waits under a transparent one still runs.
    pub(crate) fn plugin_dialog_lost_its_command(&self) -> bool {
        if self.open_measure_list().is_some() && self.measure_list_lost_its_command() {
            return true;
        }
        let Some(state) = self.plugins.plugin_dialog_state.as_ref() else { return false };
        let Some(tab) = self.dialog_target_tab_index().and_then(|i| self.tabs.get(i)) else {
            return false;
        };
        let owns = |cmd: &Option<Box<dyn crate::command::CadCommand>>| {
            cmd.as_ref()
                .and_then(|cmd| cmd.plugin_command())
                .is_some_and(|cmd| cmd.plugin_command_id() == state.command_id)
        };
        state.of_command && !owns(&tab.active_cmd) && !owns(&tab.suspended_cmd)
    }

    /// Only ownerless dialogs follow the active tab. A late reply for a
    /// closed drawing must never be delivered to another drawing (#5441).
    pub(crate) fn dialog_target_tab_index(&self) -> Option<usize> {
        match self.plugins.plugin_dialog_state.as_ref()?.tab_id {
            Some(id) => self.tabs.iter().position(|tab| tab.id == id),
            None => Some(self.active_tab),
        }
    }

    fn dialog_response_tab(&mut self) -> Option<usize> {
        let target = self.dialog_target_tab_index();
        if target.is_none() && self.active_modal == Some(ModalKind::PluginDialog) {
            self.close_active_modal();
        }
        target
    }

    /// Apply queued `(panel_or_dialog_id, values)` updates from `take_pending_panel_updates`
    /// to matching registered panels or the currently open modal dialog.
    pub(crate) fn apply_panel_or_dialog_updates(
        &mut self,
        updates: Vec<(
            String,
            std::collections::HashMap<String, ocs_plugin_api::dialog::DialogValue>,
        )>,
    ) {
        for (target_id, values) in updates {
            if let Some(panel) = self.plugin_panels.get_mut(&target_id) {
                panel.update_values(values);
                continue;
            }
            let lower = target_id.to_lowercase();
            if let Some((_, panel)) = self
                .plugin_panels
                .iter_mut()
                .find(|(k, _)| k.to_lowercase() == lower)
            {
                panel.update_values(values);
                continue;
            }
            if let Some(state) = &mut self.plugins.plugin_dialog_state {
                if target_id.is_empty()
                    || state.def.title == target_id
                    || state.def.title.eq_ignore_ascii_case(&target_id)
                {
                    state.update_values(values);
                }
            }
        }
    }

    /// Scrolls the lists of plugin panels and the plugin dialog whose plugin
    /// asked for a row since the last message (API v103).
    pub(crate) fn scroll_plugin_lists(&mut self) -> Task<Message> {
        let panels = self
            .plugin_panels
            .values_mut()
            .map(|panel| panel.marks.scroll_lists(&panel.def.id));
        let dialog = self
            .plugins
            .plugin_dialog_state
            .iter_mut()
            .map(|dialog| dialog.marks.scroll_lists(""));
        Task::batch(panels.chain(dialog))
    }

    /// Update control values in an active modal dialog in-place.
    #[allow(dead_code)]
    pub fn update_dialog(
        &mut self,
        values: std::collections::HashMap<String, ocs_plugin_api::dialog::DialogValue>,
    ) -> bool {
        if let Some(state) = &mut self.plugins.plugin_dialog_state {
            state.update_values(values);
            true
        } else {
            false
        }
    }

    /// Whether an Escape belongs to a date field's calendar that has just
    /// closed on it: the calendar closes on the key but passes it on.
    pub(crate) fn escape_closed_a_calendar(&mut self) -> bool {
        self.start_page.calendar_dismissed
            .take()
            .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(300))
    }

    /// Dispatch a reactive action event from an open plugin modal dialog to the owning command/plugin.
    pub(crate) fn dispatch_plugin_dialog_action(
        &mut self,
        control_id: String,
        action: String,
        value: Option<ocs_plugin_api::dialog::DialogValue>,
    ) -> Task<Message> {
        if let Some(form) = self.tool_form() {
            return self.tool_form_event(form, control_id, action, value);
        }
        let Some(tab_idx) = self.dialog_target_tab_index() else { return Task::none() };
        let (action_resp, panel_updates, fallback_notify) =
            if let Some(state) = &self.plugins.plugin_dialog_state {
                let current_values = state.collect_response_map();
                let dialog_title = state.def.title.clone();
                let owner_plugin_id = state.plugin_id.clone();
                let owner_command_id = state.command_id;
                let event = ocs_plugin_api::dialog::DialogEvent {
                    control_id: control_id.clone(),
                    action: action.clone(),
                    value: value.clone(),
                    current_values: current_values.clone(),
                };
                if let Some((resp, updates)) = self.run_dialog_action(tab_idx, event) {
                    (
                        Some(resp),
                        updates,
                        Some((
                            dialog_title,
                            owner_plugin_id,
                            owner_command_id,
                            current_values,
                        )),
                    )
                } else {
                    (
                        None,
                        Vec::new(),
                        Some((
                            dialog_title,
                            owner_plugin_id,
                            owner_command_id,
                            current_values,
                        )),
                    )
                }
            } else {
                (None, Vec::new(), None)
            };

        self.apply_panel_or_dialog_updates(panel_updates);

        match action_resp {
            Some(ocs_plugin_api::dialog::DialogActionResponse::UpdateValues(values)) => {
                if let Some(state) = &mut self.plugins.plugin_dialog_state {
                    state.update_values(values);
                }
            }
            Some(ocs_plugin_api::dialog::DialogActionResponse::ReplaceDialog(new_def)) => {
                self.replace_plugin_dialog(*new_def);
            }
            Some(ocs_plugin_api::dialog::DialogActionResponse::Submit) => {
                return self.on_plugin_dialog_submit();
            }
            Some(ocs_plugin_api::dialog::DialogActionResponse::Close) => {
                return self.on_plugin_dialog_cancel();
            }
            Some(ocs_plugin_api::dialog::DialogActionResponse::None) | None => {
                if let Some((dialog_title, owner_plugin_id, owner_command_id, mut current_vals)) =
                    fallback_notify
                {
                    if let Some(v) = value {
                        current_vals.insert("__event_value__".to_string(), v);
                    }
                    crate::plugin::v4_support::publish_panel_action_to_plugin(
                        owner_plugin_id.as_deref(),
                        owner_command_id,
                        dialog_title,
                        control_id,
                        action,
                        Some(ocs_plugin_api::dialog::DialogValue::Fields(current_vals)),
                    );
                }
            }
        }
        Task::none()
    }

    pub(crate) fn on_plugin_dialog_submit(&mut self) -> Task<Message> {
        if let Some(form) = self.tool_form() {
            return self.accept_tool_form(form);
        }
        let Some(tab_idx) = self.dialog_response_tab() else { return Task::none() };
        let owner_plugin_id = self
            .plugins.plugin_dialog_state
            .as_ref()
            .and_then(|s| s.plugin_id.clone());
        let response = if let Some(state) = &self.plugins.plugin_dialog_state {
            state.collect_response()
        } else {
            ocs_plugin_api::dialog::DialogResponse::Cancelled
        };
        self.close_active_modal();
        // The answer belongs to the dialog's drawing: bring it to the front so
        // the step it returns runs there, not on the one in front (#5441).
        let front = if tab_idx != self.active_tab {
            self.update(Message::Tab(crate::ui::messages::TabMsg::Switch(tab_idx)))
        } else {
            Task::none()
        };

        let (cmd_result, next_dialog, panel_updates) = if let Some(cmd) = self
            .tabs
            .get_mut(tab_idx)
            .and_then(|t| t.active_cmd.as_mut())
        {
            let res = cmd.dialog_command_mut().map_or(crate::command::CmdResult::Cancel, |c| c.on_dialog_response(response));
            // The command hears the answer in its step: only after that step
            // does it say whether a dialog is still open (#5214).
            #[cfg(not(target_arch = "wasm32"))]
            let res = if matches!(res, crate::command::CmdResult::PluginStep) {
                self.run_plugin_step(tab_idx)
            } else {
                res
            };
            let Some(cmd) = self.tabs.get_mut(tab_idx).and_then(|t| t.active_cmd.as_mut()) else {
                return Task::batch([front, self.apply_cmd_result(res)]);
            };
            let next = if matches!(
                res,
                crate::command::CmdResult::Edit(DocumentEdit::CommitAndExit(_))
                    | crate::command::CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(_))
                    | crate::command::CmdResult::Edit(DocumentEdit::CommitEntitiesAndReport(..))
                    | crate::command::CmdResult::Done
                    | crate::command::CmdResult::Script(_)
                    | crate::command::CmdResult::Cancel
            ) {
                None
            } else {
                cmd.dialog_command().and_then(|c| c.modal_dialog())
            };
            let updates = cmd.plugin_command_mut().map_or(Vec::new(), |c| c.take_pending_panel_updates());
            (Some(res), next, updates)
        } else {
            (None, None, Vec::new())
        };

        self.apply_panel_or_dialog_updates(panel_updates);

        if let Some(def) = next_dialog {
            self.open_plugin_dialog_on_tab(tab_idx, def, owner_plugin_id);
        }

        match cmd_result {
            Some(res) => Task::batch([front, self.apply_cmd_result(res)]),
            None => front,
        }
    }

    pub(crate) fn on_plugin_dialog_cancel(&mut self) -> Task<Message> {
        if self.tool_form().is_some() {
            // The list of a measurement ends its command, as Esc does.
            if self.open_measure_list().is_some() {
                return self.measure_step("cancel");
            }
            self.close_active_modal();
            return Task::none();
        }
        let Some(tab_idx) = self.dialog_response_tab() else { return Task::none() };
        let owner_plugin_id = self
            .plugins.plugin_dialog_state
            .as_ref()
            .and_then(|s| s.plugin_id.clone());
        self.close_active_modal();
        // The answer belongs to the dialog's drawing: bring it to the front so
        // the step it returns runs there, not on the one in front (#5441).
        let front = if tab_idx != self.active_tab {
            self.update(Message::Tab(crate::ui::messages::TabMsg::Switch(tab_idx)))
        } else {
            Task::none()
        };

        let (cmd_result, next_dialog, panel_updates) = if let Some(cmd) = self
            .tabs
            .get_mut(tab_idx)
            .and_then(|t| t.active_cmd.as_mut())
        {
            let res = cmd.dialog_command_mut().map_or(crate::command::CmdResult::Cancel, |c| c.on_dialog_response(ocs_plugin_api::dialog::DialogResponse::Cancelled));
            #[cfg(not(target_arch = "wasm32"))]
            let res = if matches!(res, crate::command::CmdResult::PluginStep) {
                self.run_plugin_step(tab_idx)
            } else {
                res
            };
            let Some(cmd) = self.tabs.get_mut(tab_idx).and_then(|t| t.active_cmd.as_mut()) else {
                return Task::batch([front, self.apply_cmd_result(res)]);
            };
            let next = if matches!(
                res,
                crate::command::CmdResult::Edit(DocumentEdit::CommitAndExit(_))
                    | crate::command::CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(_))
                    | crate::command::CmdResult::Edit(DocumentEdit::CommitEntitiesAndReport(..))
                    | crate::command::CmdResult::Done
                    | crate::command::CmdResult::Script(_)
                    | crate::command::CmdResult::Cancel
            ) {
                None
            } else {
                cmd.dialog_command().and_then(|c| c.modal_dialog())
            };
            let updates = cmd.plugin_command_mut().map_or(Vec::new(), |c| c.take_pending_panel_updates());
            (Some(res), next, updates)
        } else {
            (None, None, Vec::new())
        };

        self.apply_panel_or_dialog_updates(panel_updates);

        if let Some(def) = next_dialog {
            self.open_plugin_dialog_on_tab(tab_idx, def, owner_plugin_id);
        }

        match cmd_result {
            Some(res) => Task::batch([front, self.apply_cmd_result(res)]),
            None => front,
        }
    }

    /// Install `cmd` as the active interactive command for tab `tab`.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn set_active_command(
        &mut self,
        tab: usize,
        cmd: Box<dyn crate::command::CadCommand>,
    ) {
        let dialog = cmd.dialog_command().and_then(|c| c.modal_dialog());
        let owner_pid = cmd.plugin_command().and_then(|c| c.owner_plugin_id()).map(str::to_string);
        let cmd_id = cmd.plugin_command().and_then(|c| c.plugin_command_id());
        let tab_id = self.tabs.get(tab).map(|t| t.id);
        if let Some(t) = self.tabs.get_mut(tab) {
            t.active_cmd = Some(cmd);
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.sync_plugin_drafting_base(tab);
        if let Some(dialog_def) = dialog {
            self.open_plugin_dialog_on_tab(tab, dialog_def, owner_pid);
        } else if let Some(state) = &mut self.plugins.plugin_dialog_state {
            if state.tab_id.is_none() {
                state.tab_id = tab_id;
            }
            if state.plugin_id.is_none() {
                state.plugin_id = owner_pid;
            }
            if state.command_id.is_none() {
                state.command_id = cmd_id;
            }
        }
    }

    /// Push an error message from the plugin runtime to the command line.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn push_plugin_error(&mut self, msg: &str) {
        self.command_line.push_error(msg);
    }

    /// Whether the app draws the main window's title bar (see
    /// `ui::title_bar::drawn`).
    pub(crate) fn draws_title_bar(&self) -> bool {
        crate::ui::title_bar::drawn()
    }

    /// The startup command script (`--script`): if files were passed to
    /// open, its lines wait until the document finishes opening; otherwise
    /// they run on the new drawing tab. Native only, as [`Self::boot`].
    #[cfg(not(target_arch = "wasm32"))]
    fn startup_script(&mut self, lines: Vec<String>, has_files: bool) -> Task<Message> {
        if lines.is_empty() || self.refuse_internal_script_rows(&lines) {
            Task::none()
        } else if has_files {
            self.pending.pending_startup_script_lines = lines;
            Task::none()
        } else {
            self.scripts.script_queue.extend(lines);
            Task::done(Message::Script(ScriptMsg::Pump))
        }
    }

    /// Tutorial videos: show the on-disk cache instantly, refresh from the
    /// live playlist in the background. Nothing ships in the binary. The
    /// fetch runs on its own OS thread — its several sequential HTTP
    /// requests would otherwise sit on the async executor and hold up the
    /// rest of the boot tasks (the Start page waited on it).
    #[cfg(not(target_arch = "wasm32"))]
    fn fetch_start_videos(&mut self) -> Task<Message> {
        self.set_videos(crate::videos::load_cached());
        self.start_feeds.videos_loading = true;
        let (tx, rx) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::videos::fetch_playlist());
        });
        Task::perform(
            async move {
                rx.await
                    .unwrap_or_else(|_| Err("video fetch thread died".into()))
            },
            |v0| Message::StartPage(StartPageMsg::VideosFetched(v0)),
        )
    }

    /// GitHub Discussions: seed from the last successful fetch, then refresh
    /// the public feed and pinned section on a background thread.
    #[cfg(not(target_arch = "wasm32"))]
    fn fetch_start_discussions(&mut self) -> Task<Message> {
        self.start_feeds.discussions = crate::discussions::load_cached();
        self.start_feeds.discussions_loading = true;
        let (tx, rx) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::discussions::fetch_discussions());
        });
        Task::perform(
            async move {
                rx.await
                    .unwrap_or_else(|_| Err("discussion fetch thread died".into()))
            },
            |v0| Message::StartPage(StartPageMsg::DiscussionsFetched(v0)),
        )
    }

    /// Boot function for `iced::daemon`: returns initial state plus a task that
    /// opens the primary application window. Native only — the web build uses
    /// [`Self::boot_web`].
    #[cfg(not(target_arch = "wasm32"))]
    fn boot() -> (Self, Task<Message>) {
        // File association is no longer re-registered on every launch. It is set
        // up once via the first-launch prompt below (when the user hasn't been
        // asked yet) and afterwards managed entirely by the FILEASSOC command.
        crate::sys::startup_times::mark("boot: begin");
        // The desktop's window buttons (a `gsettings` call on GNOME) are read
        // while the rest starts, not in the first view.
        std::thread::spawn(|| {
            crate::ui::title_bar::layout();
            crate::ui::title_bar::double_click();
        });
        let state = Self::new();
        crate::sys::startup_times::mark("boot: App constructed");
        let free = state.windows.main_free;
        let (id, open_task) = window::open(main_window_settings(&state.windows));
        let mut s = state;
        s.windows.main_window = Some(id);
        tool_windows::set_main_window(id);
        // Its place is in physical pixels, and the scale of its screen is known
        // once it is open. Wayland places windows itself.
        let open_main = match free.filter(|_| !s.windows.main_maximized) {
            Some(free) if free.x.is_finite() && free.y.is_finite() && tool_windows::on_a_screen(free) => {
                open_task.then(window::scale_factor).then(move |scale| {
                    window::move_to(id, iced::Point::new(free.x / scale, free.y / scale))
                })
            }
            _ => open_task.map(|_| Message::Noop),
        };
        let check_update = if crate::config::managed() || !s.prefs.check_updates_at_startup {
            Task::none()
        } else {
            Task::perform(
                update::check_for_update(s.disabled_addons()),
                |v0| Message::Update(UpdateMsg::CheckResult(v0)),
            )
        };
        let focus_cmd = s.focus_cmd_input();
        // Startup configuration from the command line (see `cli`). File
        // arguments — also how the OS file association launches us when
        // drawings are double-clicked — go through `OpenExternal`, the same
        // door a second launch hands files to: it existence-checks each path,
        // skips one already open, and queues the rest behind the load in
        // flight. Handing them straight to `OpenRecent` would let each
        // overwrite the single `opening` slot and silently drop all but one.
        // `--new` opens a fresh drawing tab instead of the welcome screen.
        // `--read-only` disables saving. `--script` queues command lines.
        let cfg = crate::cli::gui_config();
        s.lifecycle.read_only = cfg.read_only;
        // GPU backend / renderer fallback: the resolver ran before iced
        // booted, so surface its verdict here where the user can see it.
        if let Some(notice) = cfg.gpu_fallback_notice {
            s.command_line.push_warning(&notice);
            crate::scene::pipeline::report_gpu_line(&format!("[gpu] {notice}"));
        }
        if cfg.gpu_compat_auto {
            let notice = crate::gpu_backend::compat_notice();
            s.command_line.push_warning(&notice);
            crate::scene::pipeline::report_gpu_line(&format!("[gpu] {notice}"));
        }
        let has_files = !cfg.files.is_empty();
        let cli_open: Task<Message> = if has_files {
            Task::batch(
                cfg.files
                    .into_iter()
                    .map(|p| Task::done(Message::FileOpen(FileOpenMsg::OpenExternal(p)))),
            )
        } else if cfg.new || !cfg.script_lines.is_empty() {
            Task::done(Message::Tab(TabMsg::New))
        } else {
            Task::none()
        };
        let has_script = !cfg.script_lines.is_empty();
        let script = s.startup_script(cfg.script_lines, has_files);
        // Unsaved drawings a crashed session left behind.
        #[cfg(not(target_arch = "wasm32"))]
        let recovered = s.recover_ended_session_autosaves();
        // An unattended script must not stop at a startup dialog.
        if !has_script {
            // Drawing Recovery first, so the copies are seen (#5064).
            #[cfg(not(target_arch = "wasm32"))]
            if recovered && !crate::config::managed() {
                s.file_jobs.recovery_copies = s.recovered_copies();
                s.pending.pending_startup_modals.push_back(ModalKind::DrawingRecovery);
            }
            s.queue_startup_prompts();
        }
        // A plugin that failed to load (often one built for an older OCS)
        // takes its ribbon tab with it; the command-line line fades before
        // the window shows, so the Plugin Manager opens with its card and
        // any compatible release (#3898).
        #[cfg(not(target_arch = "wasm32"))]
        let plugin_failures: Task<Message> = if !has_script
            && !crate::config::managed()
            && s.plugins.plugin_load_errors
                .values()
                .any(|e| !crate::plugin::external::is_consent_hold_error(e))
        {
            // After an update of the program, whichever way it came, the
            // add-ons it refuses get their release for it (#5337).
            let updates = s.update_refused_plugins();
            if s.pending.pending_startup_modals.is_empty() {
                Task::batch([
                    updates,
                    Task::done(Message::Plugin(crate::ui::messages::PluginMsg::ManagerOpen)),
                ])
            } else {
                // Behind the prompts already queued, one at a time.
                s.pending.pending_startup_modals.push_back(ModalKind::PluginManager);
                updates
            }
        } else {
            Task::none()
        };
        #[cfg(target_arch = "wasm32")]
        let plugin_failures = Task::none();
        // Fetch the Patreon supporters list once at boot for the Start page.
        #[cfg(not(target_arch = "wasm32"))]
        let patrons_fetch = Task::perform(
            async { crate::patreon::fetch_patrons() },
            |v0| Message::StartPage(StartPageMsg::PatronsFetched(v0)),
        );
        #[cfg(target_arch = "wasm32")]
        let patrons_fetch = Task::none();
        #[cfg(not(target_arch = "wasm32"))]
        let videos_fetch = s.fetch_start_videos();
        #[cfg(target_arch = "wasm32")]
        let videos_fetch = Task::none();
        #[cfg(not(target_arch = "wasm32"))]
        let discussions_fetch = s.fetch_start_discussions();
        #[cfg(target_arch = "wasm32")]
        let discussions_fetch = Task::none();
        // Recent-file thumbnails: decoded off-thread — parsing every recent
        // DWG's preview on the boot path held the first frame back.
        let thumbs_fetch = s.refresh_recent_thumbs();
        (
            s,
            Task::batch([
                open_main,
                check_update,
                focus_cmd,
                cli_open,
                script,
                patrons_fetch,
                videos_fetch,
                discussions_fetch,
                thumbs_fetch,
                plugin_failures,
            ]),
        )
    }

    /// Single-window boot for the web build: no OS-window creation (the browser
    /// canvas is the only window), no file-association registration or CLI file
    /// open. Secondary manager windows are unavailable on the web for now.
    #[cfg(target_arch = "wasm32")]
    fn boot_web() -> (Self, Task<Message>) {
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut s = Self::new();
        let embed_mode = crate::io::host_bridge::is_embed_mode();
        if embed_mode {
            s.prefs.donation_prompt_version = env!("OCS_APP_VERSION").to_string();
            s.control.automation_seen = true;
            s.control.enabled = crate::io::host_bridge::is_automation_allowed();
            crate::io::host_bridge::install();
        }
        // A web host that intends to automate can opt in before the first
        // control request by setting `opencadstudio.automation` to "1" in
        // localStorage (the same pre-load mechanism the settings use): the
        // startup donation prompt then never queues (#1349).
        if !embed_mode
            && web_sys::window()
                .and_then(|window| window.local_storage().ok().flatten())
                .and_then(|storage| storage.get_item("opencadstudio.automation").ok().flatten())
                == Some("1".to_string())
        {
            s.control.automation_seen = true;
        }
        s.queue_startup_prompts();
        let focus = s.focus_cmd_input();
        let primary_font =
            crate::scene::text::web_font::preload_language(&crate::i18n::active_language_tag());
        let fonts = Task::batch([
            Task::done(Message::Platform(crate::ui::messages::PlatformMsg::PollWebFonts)),
            Task::done(Message::Platform(crate::ui::messages::PlatformMsg::ApplyWebFont(primary_font))),
        ]);
        // Web can't reach the Patreon API directly (CORS); fetch the CI-built
        // supporters.json served on the same origin instead.
        let patrons = Task::perform(crate::patreon::fetch_patrons_web(), |v0| Message::StartPage(StartPageMsg::PatronsFetched(v0)));
        s.start_feeds.videos_loading = true;
        let videos = Task::perform(crate::videos::fetch_playlist_web(), |v0| Message::StartPage(StartPageMsg::VideosFetched(v0)));
        s.start_feeds.discussions_loading = true;
        let discussions = Task::perform(
            crate::discussions::fetch_discussions_web(),
            |v0| Message::StartPage(StartPageMsg::DiscussionsFetched(v0)),
        );
        let thumbs_fetch = if embed_mode {
            Task::none()
        } else {
            s.refresh_recent_thumbs()
        };
        // Crash-recovery scan: OPFS snapshots newer than a drawing's last
        // saved copy come back as a restore prompt (stale ones are deleted).
        let autosave_scan = if embed_mode {
            Task::none()
        } else {
            Task::perform(
                crate::io::web_autosave::scan(),
                |v0| Message::Web(WebMsg::AutosavesScanned(v0)),
            )
        };
        // URL deep link (`?file=…`): a shareable/embeddable link that opens a
        // drawing at boot. An http(s) URL is fetched with the same capped
        // streaming reader the remote-image fetch uses and handed to the
        // guarded drop-open queue; a bare name reads the OPFS recent copy the
        // same way `open_recent_web` does. Everything else (other schemes,
        // non-.dwg/.dxf URL tails) is refused with a console warning — the
        // same scheme gate the image fetch applies. Pure parsing/validation
        // lives in `io::web_link` and is unit-tested there.
        let deep_link: Task<Message> = {
            let search = if embed_mode {
                String::new()
            } else {
                web_sys::window()
                    .and_then(|window| window.location().search().ok())
                    .unwrap_or_default()
            };
            match crate::io::web_link::parse_link(&search) {
                crate::io::web_link::ParsedLink::Target(target) => {
                    // Opening a URL from the query string is an implicit trust
                    // decision: name the origin before the fetch starts (info
                    // only — the bytes still go through the parse + recovery
                    // machinery like any other open). Same-origin links stay
                    // quiet: that drawing already comes from this site.
                    if let crate::io::web_link::LinkTarget::Url { url, name } = &target {
                        if !crate::io::web_link::same_origin(url) {
                            let origin = crate::io::web_link::display_origin(url)
                                .unwrap_or_else(|| url.clone());
                            s.command_line
                                .push_info(&format!("Opening {name} from {origin}…"));
                        }
                    }
                    Task::perform(crate::io::web_link::open_link(target), |outcome| {
                        Message::Web(WebMsg::LinkSettled(outcome))
                    })
                }
                crate::io::web_link::ParsedLink::Ignored(refusal, value) => {
                    web_sys::console::warn_1(&wasm_bindgen::JsValue::from_str(
                        &crate::io::web_link::refusal_warning(refusal, &value),
                    ));
                    Task::none()
                }
                crate::io::web_link::ParsedLink::Absent => Task::none(),
            }
        };
        (
            s,
            Task::batch([
                focus,
                fonts,
                patrons,
                videos,
                discussions,
                thumbs_fetch,
                autosave_scan,
                deep_link,
            ]),
        )
    }
}

use std::path::PathBuf;

mod bootstrap;
pub use self::bootstrap::*;
#[cfg(target_arch = "wasm32")]
use crate::ui::messages::WebMsg;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::UpdateMsg;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::TabMsg;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::FileOpenMsg;
use crate::command::result::DocumentEdit;
use crate::ui::messages::StartPageMsg;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::ScriptMsg;

#[cfg(test)]
mod stack_footprint_tests {
    use super::*;
    use std::mem::size_of;

    #[test]
    fn stack_footprint_diagnostics() {
        let mut sizes: Vec<(&str, usize)> = vec![
            ("OpenCADStudio", size_of::<OpenCADStudio>()),
            ("DocumentTab", size_of::<DocumentTab>()),
            ("Scene", size_of::<crate::scene::Scene>()),
            ("Palettes", size_of::<Palettes>()),
            ("DialogStates", size_of::<DialogStates>()),
            ("PlotUi", size_of::<PlotUi>()),
            ("OptionsDialog", size_of::<OptionsDialog>()),
            ("UserSettings", size_of::<crate::app::settings::UserSettings>()),
            ("AppConfig", size_of::<config::AppConfig>()),
            ("Ribbon", size_of::<Ribbon>()),
            ("CommandLine", size_of::<CommandLine>()),
            ("StatusBar", size_of::<StatusBar>()),
            ("PluginHost", size_of::<PluginHost>()),
            ("StyleDialogs", size_of::<StyleDialogs>()),
            ("DraftingSettingsUi", size_of::<DraftingSettingsUi>()),
            ("PlotStylePanel", size_of::<PlotStylePanel>()),
            ("PropertiesPanel", size_of::<crate::ui::PropertiesPanel>()),
            ("LayerPanel", size_of::<crate::ui::LayerPanel>()),
            ("control::State", size_of::<control::State>()),
            ("SheetSets", size_of::<SheetSets>()),
            ("PdfDialogs", size_of::<PdfDialogs>()),
            ("StyleManager", size_of::<StyleManager>()),
            ("HatchUi", size_of::<HatchUi>()),
            ("XrefUi", size_of::<XrefUi>()),
            ("TableEditUi", size_of::<TableEditUi>()),
            ("LayerManagerUi", size_of::<LayerManagerUi>()),
            ("ColorPickerState", size_of::<ColorPickerState>()),
            ("ThemeState", size_of::<ThemeState>()),
            ("FieldDialogs", size_of::<FieldDialogs>()),
            ("AttributeDialogs", size_of::<AttributeDialogs>()),
            ("BlockDialogs", size_of::<BlockDialogs>()),
            ("TextStyleManager", size_of::<TextStyleManager>()),
            ("TableStyleDialog", size_of::<TableStyleDialog>()),
            ("MleaderStyleDialog", size_of::<MleaderStyleDialog>()),
            ("MlineStyleDialog", size_of::<MlineStyleDialog>()),
            ("TableStyleManager", size_of::<TableStyleManager>()),
            ("DataLinks", size_of::<DataLinks>()),
            ("FileJobs", size_of::<FileJobs>()),
            ("PendingWork", size_of::<PendingWork>()),
            ("SnapUi", size_of::<SnapUi>()),
            ("MenuEditing", size_of::<MenuEditing>()),
            ("AppWindows", size_of::<AppWindows>()),
        ];
        sizes.sort_by_key(|(_, size)| std::cmp::Reverse(*size));
        for (name, sz) in &sizes {
            println!("{name:24}: {sz:6} bytes");
        }
        assert!(
            size_of::<OpenCADStudio>() < 45_000,
            "OpenCADStudio grew back above 45 KB: {} bytes",
            size_of::<OpenCADStudio>()
        );
        assert!(
            size_of::<DocumentTab>() < 30_000,
            "DocumentTab grew back above 30 KB: {} bytes",
            size_of::<DocumentTab>()
        );
    }

    #[test]
    fn new_for_test_runs_within_default_2mb_stack() {
        let handle = std::thread::Builder::new()
            .name("ocs-2mb-stack-check".to_string())
            .stack_size(2 * 1024 * 1024)
            .spawn(|| {
                let mut app = OpenCADStudio::new_for_test();
                let (resp, _task) = app.control_request(serde_json::json!({"op": "state"}));
                assert_eq!(resp["ok"], true);
            })
            .expect("spawn 2MB thread");
        handle.join().expect("2MB stack thread must not overflow");
    }
}
