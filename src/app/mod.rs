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

/// The application's run: panics caught, views that failed, exit and termination, read-only mode and the update notice.
pub(crate) struct Lifecycle {
    headless: bool,
    /// Read-only session (`--read-only`): editing is allowed but every save
    /// path is refused. Set once at boot from the CLI config.
    read_only: bool,
    /// Tag of the latest available release (without the leading "v"),
    /// e.g. `"0.3.0"`. `None` when up-to-date or check hasn't returned.
    update_notice_version: Option<String>,
    /// Release-notes body for the version above (GitHub release "body"
    /// markdown, as returned by the API). May be empty when the release
    /// shipped without notes.
    update_notice_body: Option<String>,
    /// The release file this install can update itself from, when it can.
    update_notice_asset: Option<String>,
    /// An add-on installed here has no release for the version above yet, so
    /// the notice puts waiting first.
    update_notice_wait: bool,
    /// Percent of the update downloaded; `None` when no install runs.
    update_progress: Option<std::sync::Arc<std::sync::atomic::AtomicU16>>,
    /// How the last install goes or ended, as the notice shows it.
    update_status: Option<String>,
    /// Panics that `update_guarded` caught in this session
    /// (`update/panic_guard.rs`).
    #[cfg(not(target_arch = "wasm32"))]
    caught_panics: u32,
    /// Windows whose view panicked; each shows a fallback until the user
    /// asks to try again (`view/mod.rs`).
    failed_views: std::sync::Mutex<Vec<iced::window::Id>>,
    /// The app asked to exit; a headless batch run stops there.
    pub(super) exit_requested: bool,
    /// The user's customization file could not be written when the
    /// workspace kept its layout, and the user was told so.
    pub(super) layout_not_saved_told: bool,
    /// The ribbon's hidden tabs and panels last written into a workspace
    /// (by name): what a workspace cannot keep (a plugin's panel) is not
    /// written again after every message.
    pub(super) ribbon_hidden_synced: Option<(String, update::workspace_ribbon::RibbonHidden)>,
    /// SIGTERM arrived: leave once the recovery copies are written.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) terminating: bool,
    start: Instant,
    /// Last persisted user preferences (DYN/OSNAP/OTRACK/POLAR/…). Compared
    /// after each message so a change is written to disk exactly once.
    last_saved_config: Option<config::AppConfig>,
}


/// Data extraction tables gone out of date.
pub(crate) struct ExtractionState {
    /// Extraction tables an event (DXEVAL) found outdated, still to answer,
    /// and the message that carries the event on afterwards.
    pub(crate) extraction_outdated: Option<ExtractionPrompt>,
    /// The next DXEVAL event goes ahead unchecked: the one the window above
    /// just answered for.
    pub(crate) extraction_checked: bool,
}


/// Customised context menus and ribbon, and the menu bar popup.
pub(crate) struct MenuEditing {
    /// The right-click menu changes an earlier version kept in the
    /// settings: carried over into the customization file once.
    context_menu_custom: crate::ui::popup::context_menu::MenuCustomization,
    /// The object menus the selection adds to the Edit menu, found when
    /// the menu opens (see `object_menus`).
    pub(super) object_menus: Vec<String>,
    /// The menu-bar menu Alt+letter or its key tip last asked to open
    /// (index in the menu set), with a number that grows at each ask.
    pub(super) menu_bar_open: Option<(usize, u64)>,
}

type LayerPickChange = (u64, crate::scene::LayerPickReceiver);
type PendingLayerPick = iced::futures::channel::oneshot::Receiver<LayerPickChange>;

/// The pick index being built off the UI thread, and the ones queued.
pub(crate) struct InteractionIndexState {
    /// One global interaction-index build at a time. Large drawings can each
    /// hold millions of entries, so file-open bursts must not multiply peak
    /// CPU and memory by the number of tabs.
    active_interaction_index: Option<(u64, u64, usize)>,
    /// Pointer rest for which a rollover has already asked the active
    /// worker for an index. A new move or camera rest has its own timestamp.
    waiting_hover_since: Option<iced::time::Instant>,
    /// A Model layer change can redirect the current worker to the next
    /// visible region without waking the editor with obsolete geometry.
    layer_pick: Option<std::sync::mpsc::Sender<PendingLayerPick>>,
    /// Latest resident source requested by each waiting tab. Jobs run
    /// serially behind `active_interaction_index`.
    queued_interaction_indices: std::collections::VecDeque<(
        u64,
        u64,
        usize,
        std::sync::Weak<Vec<crate::scene::WireModel>>,
        f32,
    )>,
}


/// The graphics adapter's status.
pub(crate) struct GpuState {
    /// What is drawing the scene, once the first frame has told us. Drives
    /// the graphics warning (popup, status-bar pill, command line).
    gpu_status: crate::scene::pipeline::GpuStatus,
    /// The pipeline's status generation this app has already looked at.
    gpu_status_generation: u64,
    /// Saved graphics options (backend, compat renderer); read at launch, so
    /// edits here only take effect after a restart.
    #[cfg(not(target_arch = "wasm32"))]
    graphics_prefs: crate::gpu_backend::GraphicsPrefs,
}


/// The colour picker and its colour books.
pub(crate) struct ColorPickerState {
    // ── Floating panel windows ────────────────────────────────────────────
    /// The open Select Color panel, if any.
    color_picker: Option<crate::ui::color_select::ColorPicker>,
    /// The built-in colour book and those in the colour book folder, read
    /// lazily when the Select Color panel first opens.
    color_books: std::sync::Arc<Vec<crate::ui::color_select::book::ColorBook>>,
    color_books_read: bool,
    /// The dialog whose own window was sized for the Select Color panel.
    color_picker_window: Option<ModalKind>,
}


/// The multiline, multileader and dimension style lists' selection.
pub(crate) struct StyleDialogs {
    mlstyle_selected: String,
    mlstyle_tab: u8,
    mlstyle_compare: String,
    // ── MLeaderStyle Dialog ───────────────────────────────────────────────
    mleaderstyle_selected: String,
    /// The manager's faces and choosers (New, Modify, Delete, notices).
    mls: crate::ui::style::mleaderstyle::Dialog,
    // ── DimStyle Dialog ───────────────────────────────────────────────────
    /// Name of the style currently shown in the dialog.
    dimstyle_selected: String,
    /// The dimension style window's faces and drafts.
    dsd: crate::ui::style::dimstyle::Dialog,
}


/// Sheet sets and publishing.
pub(crate) struct SheetSets {
    /// Sheet Set Manager palette, the open sheet sets and their dialogs.
    pub(crate) sheet_set: crate::ui::window::sheet_set::SheetSetManager,
    /// A sheet opened from the manager: its drawing (path key) and layout,
    /// switched to once the drawing has loaded.
    pub(crate) sheet_set_pending_layout: Option<(String, String)>,
    /// The subset / set Import Layout as Sheet adds to, while its file picker is open.
    pub(crate) sheet_set_import_parent: Option<String>,
    /// The sheet list PUBLISH is working through, between its script steps.
    #[cfg(not(target_arch = "wasm32"))]
    sheet_publish: Option<Box<sheet_publish::SheetPublish>>,
}


/// The palettes: graphic attributes, authoring, point cloud manager, count, geometry cleanup, selection sets, visibility, files, QuickCalc, the assistant and the points menu.
pub(crate) struct Palettes {
    /// The civil Create Points menu (open, and its folded-open group).
    pub(crate) points_menu: crate::ui::points_menu::PointsMenu,
    /// The civil Traverse Editor pallet.
    pub(crate) traverse: crate::ui::traverse_editor::TraverseEditor,
    /// The Create Parcels pallet.
    pub(crate) parcel_layout: crate::ui::window::parcel_dialogs::ParcelLayoutTools,
    /// The other drawings' editors, by tab id, and the drawing `traverse`
    /// belongs to (measured: each drawing has its own editor).
    pub(crate) traverse_docs: std::collections::HashMap<u64, crate::ui::traverse_editor::TraverseEditor>,
    pub(crate) traverse_owner: Option<u64>,
    /// Traverse Editor Settings while open.
    pub(crate) traverse_settings: Option<crate::ui::traverse_editor::SettingsWindow>,
    /// Why Load Balance Tool did not start, while shown.
    /// (title, message, icon: 0 none, 1 warning, 2 information).
    pub(crate) traverse_notice: Option<(&'static str, String, u8)>,
    /// The traverse the adjustment window last had and its start, end and
    /// closure points (measured: kept while the program runs).
    pub(crate) traverse_adjust_last: Option<(String, [String; 3])>,
    /// Where the Traverse Editor last floated (x, y, w, h).
    pub(crate) traverse_float_at: Option<(f32, f32, f32, f32)>,
    /// Drawing units a pixel when the editor's labels were last drawn.
    pub(crate) traverse_labels_wpp: f64,
    /// Where the view centre stood when a glow was last pixel-aligned
    /// (`None` when nothing is aligned).
    pub(crate) traverse_labels_target: Option<[f64; 2]>,
    /// The Traverse Adjustment window and its settings while open.
    pub(crate) traverse_adjust: Option<crate::ui::window::traverse_adjust::AdjustWindow>,
    pub(crate) traverse_adjust_settings: Option<crate::ui::window::traverse_adjust::AdjustSettingsWindow>,
    graphic_attributes: crate::ui::window::graphic_attributes::GraphicAttributesState,
    authoring_palette_tab: crate::ui::window::authoring_palettes::Tab,
    /// Point Cloud Manager palette (POINTCLOUDMANAGER).
    pub(crate) pc_manager: crate::ui::window::pc_manager::PcManager,
    pub(crate) count_palette: crate::ui::window::count_palette::CountPalette,
    /// The Geometry Cleanup palette (GEOMETRYCLEANUPOPEN).
    pub(crate) geometry_cleanup: crate::ui::window::geometry_cleanup::GeometryCleanupPalette,
    pub(crate) quick_profile: crate::ui::window::quick_profile::QuickProfilePalette,
    /// The Align Point Cloud pallet.
    pub(crate) cloud_align: crate::ui::window::cloud_align::CloudAlign,
    pub(crate) cloud_adjust: crate::ui::window::cloud_adjust::CloudAdjust,
    pub(crate) cloud_compare: crate::ui::window::cloud_compare::CloudCompare,
    pub(crate) cloud_weed: crate::ui::window::cloud_weed::CloudWeed,
    pub(crate) surface_explorer: crate::ui::window::surface_explorer::SurfaceExplorerPalette,
    /// The surface numbers the Surface Explorer worked out.
    pub(crate) surface_facts: std::collections::HashMap<u64, crate::scene::surface_explorer::FactsCache>,
    /// The Selection Sets palette (NAMEDSELOPEN).
    pub(crate) named_selections: crate::ui::window::named_selections::NamedSelectionsPalette,
    /// The Keynotes palette (KEYNOTE).
    pub(crate) keynotes: crate::ui::window::keynotes::KeynotesPalette,
    pub(crate) bricscad_visibility: crate::ui::window::bricscad_visibility::VisibilityPanel,
    /// The Files palette (FILESPALETTE).
    pub(crate) files_palette: crate::ui::window::files_palette::FilesPalette,
    /// The QuickCalc pallet (QUICKCALC / QC).
    pub(crate) quick_calc: crate::ui::window::quick_calc::QuickCalcPalette,
    /// The Assistant pallet (ASSISTANT): chat with an external AI agent about this drawing.
    pub(crate) assistant: crate::ui::window::assistant::AssistantPalette,
    // ── CAL ───────────────────────────────────────────────────────────────
    /// Variables and `ans` kept between CAL evaluations for this session.
    cal_context: calc::CalcContext,
}


/// The dynamic input boxes' reshaping and coordinate mode.
pub(crate) struct DynInputUi {
    /// `true` once the user has reshaped the dynamic-input field set via
    /// the `,` separator during the current command iteration. Tells
    /// `sync_dyn_fields` to preserve the user's chosen shape instead of
    /// reverting to the command-default when `has_base` flips. Cleared
    /// on point commit / command start. See #35.
    dyn_user_reshaped: bool,
    /// Dynamic cartesian entry mode for the current point. `false` is the
    /// usual relative-to-last-point mode; typing `#` selects absolute UCS
    /// coordinates and typing `@` selects relative coordinates again.
    /// Cleared after a point is committed or a new command starts.
    dyn_coord_absolute: bool,
    /// With `dyn_coord_absolute`: typed `*`, the coordinates are world ones.
    dyn_coord_wcs: bool,
    /// `@` was typed for the current point: Enter with no values after it
    /// takes the last point itself.
    dyn_at_typed: bool,
    /// That `@` stands at a first point and set the last point to measure
    /// from: taking it back takes that point back too.
    dyn_at_first: bool,
}


struct LayoutClick {
    document: u64,
    layout: String,
    viewport: Option<document::Handle>,
    position: Point,
    pressed_at: Instant,
    released: bool,
}

/// The points a command was given: last picks, typed corners, accepted snaps and the anchor the next one continues from.
pub(crate) struct PointInput {
    /// Whether Tangent snap was enabled before a tangent-pick command started.
    pre_cmd_tangent: Option<bool>,
    /// The objects the last selection step picked (a click, a window, a
    /// fence, Last / Previous / All) and whether it removed them.
    pub(crate) last_pick: Option<(Vec<document::Handle>, bool)>,
    /// Selectable groups the reported selection step touched.
    pub(crate) last_pick_groups: usize,
    /// The last point entered by any command (LASTPOINT): a bare distance
    /// at a selection prompt, and a typed `@` at a first point, measure from
    /// it when the prompt has none yet. With the drawing (tab id and document
    /// generation) it is in.
    pub(crate) last_entered_point: Option<((u64, u64), glam::DVec3)>,
    /// The drawing (tab id and document generation) the last command started
    /// in, whose points `last_point` holds.
    last_point_drawing: (u64, u64),
    /// The first corner of a window typed at a selection prompt, keyed by
    /// the gathering command, until the opposite corner is typed.
    pub(crate) typed_window_corner: Option<(usize, glam::DVec3)>,
    /// Last point committed by a drawing command — used as ortho/polar base.
    last_point: Option<glam::DVec3>,
    /// Viewport used by the current snap; the displayed point is in paper space.
    pub(crate) vp_snap_frame: Option<crate::scene::viewport_ref::ViewportFrame>,
    /// Acquired coordinates and source identities in command-step order.
    /// Cleared when the command starts or ends.
    accepted_snaps: Vec<crate::scene::viewport_ref::AcceptedSnap>,
    /// Endpoint + unit exit-tangent of the most recently drawn line/arc, so
    /// `ARC_CONT` (Arc → Continue) can start tangentially from where drawing
    /// ended. `None` once a non-line/arc entity is committed.
    cont_anchor: Option<(glam::DVec3, glam::DVec3)>,
    /// A left press on a selected object: the point it grabbed, and whether
    /// the drag has turned into a MOVE (or, with Ctrl, a COPY) of the
    /// selection.
    drag_move: Option<(glam::DVec3, bool)>,
    /// `drag_move` came from the right button: the drop asks what to do.
    drag_right: bool,
    /// The dropped selection, its grab point and its drop point, while the
    /// right-button drop menu is open.
    drop: Option<(Vec<document::Handle>, glam::DVec3, glam::DVec3)>,
    /// Timestamp of the previous viewport left-click release (for double-click detection).
    last_vp_click_time: Option<Instant>,
    /// Screen position of the previous viewport left-click release.
    last_vp_click_pos: Option<Point>,
    layout_click: Option<LayoutClick>,
}


/// Modifier keys held and the overrides they drive.
pub(crate) struct KeyState {
    /// True while Alt is held (Maya-Gesture and Touchpad navigation).
    alt_down: bool,
    /// True while the Shift key is held — drives subtractive pick (Shift+click
    /// removes the picked entity from the selection). Tracked from keyboard
    /// modifier-change events since mouse click messages carry no modifiers.
    shift_down: bool,
    /// True while Ctrl/Cmd is held — drives Ctrl-click multi-select in the
    /// Layer Manager. Tracked from modifier-change events.
    ctrl_down: bool,
    /// The Shift+letter temporary override held during a point prompt
    /// (#3016): the typed key and what it changed, undone on release.
    held_override: Option<(char, crate::app::update::viewport_snap::HeldOverride)>,
    /// Hard axis lock (#312): the WCS direction captured when Shift went down
    /// during a rubber-band point pick. While `Some`, every candidate point —
    /// osnap hits included — projects onto this ray from `last_point` (or the
    /// grip origin). Cleared when Shift releases.
    axis_lock_dir: Option<glam::DVec3>,
    /// A direction typed as `<angle` at a point prompt: the next point stays
    /// on it until a point is placed.
    angle_override: Option<glam::DVec3>,
}


/// What a save has warned about: dropped AEC objects and conversion losses.
pub(crate) struct SaveWarnings {
    /// Set once the user acknowledges the AEC-drop warning, so re-entering the
    /// save path proceeds instead of re-showing the warning.
    aec_drop_acknowledged: bool,
    /// Number of unsupported objects shown in the AEC-drop warning modal.
    aec_drop_count: usize,
    /// What a converter would lose, shown in the conversion-loss modal.
    conversion_losses: Vec<String>,
    /// Set by "Save anyway" for the save it releases; that save takes it.
    conversion_loss_allowed: bool,
}


/// The working copies of the smaller modal dialogs: rename, Design Center, drawing properties, location, purge, units, Quick Select, Filter, Find and Replace, OVERKILL and the rest.
pub(crate) struct DialogStates {
    /// Working copy of the Drawing Units dialog; `None` while it is closed.
    drawing_units: Option<crate::ui::window::drawing_units::State>,
    rename_dialog: Option<crate::ui::window::rename::State>,
    /// DESIGN CENTER; kept after closing so browsed drawings stay listed.
    design_center: Option<crate::ui::window::design_center::State>,
    drawing_properties: Option<crate::ui::window::drawing_properties::State>,
    geographic_location: Option<crate::ui::window::geographic_location::State>,
    parts_list: Option<commands::PartsListDialog>,
    plan_sheets: Option<commands::PlanSheetsDialog>,
    review_note: Option<crate::ui::window::review_note::State>,
    /// The View Templates window and the drawing state it was read from.
    pub(crate) view_templates: Option<commands::ViewTemplatesDialog>,
    /// The review-note card a click outside folded: the tab, the note and
    /// the selection it was folded for.
    review_note_card_folded: Option<(usize, document::Handle, u64)>,
    purge_dialog: Option<crate::ui::window::purge::State>,
    /// The Purge dialog's choice, for the PURGE it runs.
    purge_only: Option<purge_dialog::PurgeOnly>,
    /// Select Similar settings being edited.
    select_similar_settings: Option<u16>,
    /// Visual Styles Manager: the crease angle being typed; `None` while closed.
    visual_styles_crease: Option<String>,
    pc_section: Option<crate::ui::window::pdf_dialogs::PcSectionState>,
    /// -VIEW sEttings Background dialog.
    view_background: Option<crate::ui::window::pdf_dialogs::ViewBackgroundState>,
    /// IMAGEADJUST dialog.
    image_adjust: Option<crate::ui::window::pdf_dialogs::ImageAdjustState>,
    /// The Edit Reference dialog (REFEDIT).
    refedit_dialog: Option<crate::ui::window::refedit_dialog::RefEditDialogState>,
    /// The Inspection Dimension window.
    dim_inspect_dialog: Option<crate::ui::window::dim_inspect_dialog::DimInspectState>,
    surface_dialogs: commands::surfaces::SurfaceDialogs,
    pub(crate) parcel_dialogs: commands::parcels::ParcelDialogs,
    pub(crate) feature_line_dialogs: commands::feature_lines::FeatureLineDialogs,
    pub(crate) grading_dialogs: commands::grading::GradingDialogs,
    underlay_layers: Option<crate::ui::window::pdf_dialogs::UnderlayLayersState>,
    /// IMPORT and DGNIMPORT windows.
    import_dialogs: crate::ui::window::import_dialogs::ImportDialogs,
    /// Working copy of the Write Block (WBLOCK) dialog; `None` while it is closed.
    wblock: Option<crate::ui::window::wblock::WblockState>,
    /// Working copy of the structured feature-control-frame editor.
    geometric_tolerance: Option<crate::ui::window::geometric_tolerance::State>,
    /// The built-in command behind the open form (see `tool_form`).
    tool_form: Option<tool_form::ToolForm>,
    /// What MEASURELENGTH and MEASUREAREA count, and the list they show it in.
    total_length: commands::measure_length::LengthState,
    picked_areas: commands::measure_area::AreaState,
    measure_list: commands::measure_list::MeasureList,
    /// The copies BSEARCH found.
    block_search: commands::block_search::SearchState,
    /// The standards files of STANDARDS and what CHECKSTANDARDS found.
    standards: commands::standards::StandardsState,
    /// The files DWGCONVERT lists, and its run.
    #[cfg(not(target_arch = "wasm32"))]
    dwg_convert: commands::dwg_convert::ConvertState,
    /// The Text to MText Settings dialog's working copy.
    txt2mtxt_dialog: Option<settings::Txt2MtxtSettings>,
    /// MATCHPROP's Property Settings window.
    matchprop_dialog: Option<crate::ui::window::pdf_dialogs::MatchPropDialog>,
    /// Open Quick Select panel state. `None` = panel closed. Filters are
    /// applied via `Message::QSelect(QSelectMsg::Apply)`; the panel is dismissed on
    /// Apply / Cancel / Esc / outside-click.
    qselect: Option<QSelectState>,
    /// The FILTER dialog while it is open.
    filter_dialog: Option<filter_dialog::FilterDialogState>,
    qselect_settings: Option<QSelectSettings>,
    qselect_live: Option<update::qselect::QSelectLive>,
    qselect_input_pending: bool,
    /// FIND dialog inputs and current result cursor.
    find_replace: FindReplaceState,
    overkill_dialog: Option<crate::ui::window::overkill::State>,
    array_classic: Option<crate::ui::window::array_classic::State>,
    conform_surface_dialog: Option<crate::ui::window::conform_surface::State>,
    /// The SHRINKWRAP panel.
    pub(crate) shrink_wrap_dialog: Option<crate::ui::window::shrink_wrap::State>,
    /// The CREATECOMPOSITESURFACE palette.
    pub(crate) composite_surface_dialog: Option<crate::ui::window::composite_surface::State>,
    /// The SURFACEELEVATIONS panel.
    pub(crate) surface_elevations_dialog: Option<crate::ui::window::surface_elevations::State>,
    /// The SURFACEOFFSET panel.
    pub(crate) surface_offset_dialog: Option<crate::ui::window::surface_offset::State>,
    /// The CUTFILLMAP panel.
    pub(crate) cutfill_map_dialog: Option<crate::ui::window::cutfill_map::State>,
    /// The CHANGEELEVATION window.
    pub(crate) change_elevation_dialog: Option<crate::ui::window::change_elevation::State>,
    pub(crate) change_elevation_job: Option<crate::app::commands::change_elevation::Job>,
    /// The corridor panels.
    pub(crate) corridor_properties_dialog: Option<crate::ui::window::corridor_properties::State>,
    pub(crate) corridor_section_dialog: Option<crate::ui::window::corridor_section::State>,
    /// The SECTIONVOLUMES panel and its work.
    pub(crate) section_volumes_dialog: Option<crate::ui::window::section_volumes::State>,
    pub(crate) section_volumes_job: Option<crate::app::commands::section_volumes::Job>,
    pub(crate) section_sheets_dialog: Option<crate::ui::window::section_sheets::State>,
    pub(crate) section_sheets_job: Option<crate::app::commands::section_sheets::Job>,
    /// POINTCLOUDCLASSIFY: its settings and its run.
    pub(crate) pointcloud_classify: crate::app::commands::pointcloud_classify::Classify,
    /// STOCKPILEVOLUME: its settings and its run.
    pub(crate) stockpile_volume: crate::app::commands::stockpile_volume::Stockpile,
    conform_string_dialog: Option<crate::ui::window::conform_string::State>,
    /// The EXTENDGRADE panel.
    pub(crate) extend_grade_dialog: Option<crate::ui::window::extend_grade::State>,
    /// What the EXTENDGRADE panel's preview worked out, for its section.
    extend_grade_worked: Option<std::sync::Arc<crate::app::commands::extend_grade::Worked>>,
    /// The ALIGNMENTREPORT panel.
    pub(crate) alignment_report_dialog: Option<crate::ui::window::alignment_report::State>,
    conform_drainage_dialog: Option<crate::ui::window::conform_drainage::State>,
    mc_export_dialog: Option<crate::ui::window::mc_export::State>,
    conform_point_dialog: Option<crate::ui::window::conform_point::State>,
}


/// The attribute definition, insert attributes and Block Attribute Manager dialogs.
pub(crate) struct AttributeDialogs {
    /// ATTDEF dialog and Edit Attribute Definition dialog; `None` while closed.
    attdef_dialog: Option<crate::ui::window::attdef_dialog::AttdefDialogState>,
    attdef_edit: Option<crate::ui::window::attdef_dialog::AttdefEditState>,
    insert_attr_dialog: Option<crate::ui::window::insert_attr_dialog::InsertAttrState>,
    /// Block Attribute Manager working copy; `None` while it is closed.
    attman: Option<crate::ui::window::attman_dialog::AttManState>,
}


/// The Field dialog and its formula and number format editors.
pub(crate) struct FieldDialogs {
    /// Field dialog working copy; `None` while closed.
    field_dialog: Option<crate::ui::window::field_dialog::FieldDialogState>,
    /// The Formula dialog kept while Insert Field has another one open.
    field_formula_parent: Option<crate::ui::window::field_dialog::FieldDialogState>,
    /// The number format the last formula / object field was placed with;
    /// a new field starts from it (#3288).
    field_number_format: crate::ui::window::field_dialog::NumberFormat,
}


/// The visual style bar and menu, and the navigation cube's opacity.
pub(crate) struct RenderModeMenu {
    /// Measured natural width (px, as `f32` bits) of the active viewport's
    /// render-mode control bar, written each frame by its `DensitySwap` and read
    /// next frame to decide whether the ViewCube still has room beside it — so
    /// the two corner widgets adapt to the bar's real width, not an estimate.
    render_bar_w: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// Whether the visual-style flyout beside the active viewport is open.
    render_mode_menu_open: bool,
    /// Mode whose sample is shown while the pointer moves through the flyout.
    /// This does not alter the drawing until the corresponding row is clicked.
    render_mode_preview: Option<document::entities::ViewportRenderMode>,
}


/// Hovering, selecting and dragging the UCS icon's grips.
pub(crate) struct UcsIconUi {
    /// Cursor is hovering over the UCS icon body — drives the hover highlight.
    ucs_icon_hover: bool,
    /// UCS icon is selected (clicked): its grips are shown and draggable.
    ucs_icon_selected: bool,
    /// Active direct-drag of a UCS icon grip (origin slide or axis rotate).
    /// Set on press over a grip, updated on move, committed on release.
    ucs_grip_drag: Option<UcsGripKind>,
}


/// Constraint bars, forms and the last constraint commands.
pub(crate) struct ConstraintUi {
    /// DCFORM: new dimensional constraints use the annotational form.
    pub constraint_form_annotational: bool,
    /// The dimensional constraint DIMCONSTRAINT offers by default: the last one used.
    pub dim_constraint_last: &'static str,
    /// The geometric constraint GEOMCONSTRAINT offers by default: the last one used.
    pub geom_constraint_last: &'static str,
    /// Constraint kind shown after the ordinary rollover dwell while the
    /// cursor remains over one of its viewport indicators.
    constraint_glyph_tooltip: Option<crate::scene::parametric_constraints::ConstraintKind>,
}


/// The application's OS windows: the main one, tool windows, focus and the pointer feed between them.
pub(crate) struct AppWindows {
    /// The main window is maximized, for the title bar's maximize button.
    main_maximized: bool,
    /// The main window's size and place while it was last not maximized.
    main_free: Option<crate::ui::dock::WindowPlacement>,
    /// The title bar's empty space is pressed: a move drags the window.
    title_bar_pressed: bool,
    /// The tool dialog the keyboard goes to, as it went to a modal one.
    pub(crate) keyboard_tool: Option<ModalKind>,
    /// Desktop: the dialog whose window is on its way and has not had the
    /// focus yet. Keys that still reach the main window are not the drawing's.
    pub(crate) opening_tool: Option<ModalKind>,
    /// The panel pressed last, whose fields Tab steps through. A press on
    /// the drawing or typing at the command line ends it.
    pub(crate) keyboard_panel: Option<crate::ui::dock::PanelId>,
    /// Desktop: the windows of their own (tool dialogs, pallets, and detached drawings).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) os_windows: Vec<tool_windows::OsWindow>,
    /// Document tabs currently detached into their own top-level peer OS windows,
    /// keyed by stable `DocumentTab.id`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) detached_tabs: std::collections::HashMap<u64, tool_windows::WindowPlacement>,
    /// Stable `DocumentTab.id` shown in the main window while `active_tab` is a
    /// detached document window.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) main_window_tab_id: Option<u64>,
    /// Highlighted insertion slot in the main window's tab bar while a detached
    /// tab is dragged back over it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) tab_bar_drop_hover: Option<Option<usize>>,
    /// Stable `DocumentTab.id` currently being dragged via Wayland `start_drag`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) wayland_active_drag_tab: Option<u64>,
    /// Desktop: the window that has the focus, main or of its own.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) focused_window: Option<window::Id>,
    /// Desktop: where the main window's top-left corner is (logical), as
    /// last moved or asked; `None` until known.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) main_window_at: Option<iced::Point>,
    /// Desktop: the window whose raw pointer events feed a drag (see
    /// `tool_windows::set_pointer_feed`), as last handed to the event
    /// subscription.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) pointer_feed: Option<window::Id>,
    /// OS window Id for the floating Layer Properties Manager (None when closed).
    /// OS window Id of the primary application window.
    main_window: Option<window::Id>,
    /// Desktop: the window an external file drag is currently hovering over.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) file_drop_hover_window: Option<window::Id>,
    /// Desktop: whether the active Wayland compositor supports `xdg-toplevel-drag-v1`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) wayland_toplevel_drag: bool,
}


/// What the Start page fetched: supporters, videos, discussions and recent-file thumbnails.
pub(crate) struct StartFeeds {
    /// Recent Patreon supporters shown on the Start page (name, USD cents),
    /// fetched once at boot, highest payment first.
    patrons: Vec<(String, i64)>,
    /// Tutorial-playlist videos for the Start page: seeded from the on-disk
    /// cache at boot, refreshed by a live playlist fetch.
    videos: Vec<crate::videos::VideoEntry>,
    /// Decoded thumbnail handles keyed by video id — built once per video when
    /// the list arrives, so the view never re-decodes JPEG bytes per frame.
    video_thumbs: std::collections::HashMap<String, iced::widget::image::Handle>,
    /// True while the boot-time playlist fetch is still in flight.
    videos_loading: bool,
    /// GitHub Discussions shown on the Start page, with pinned entries first.
    discussions: Vec<crate::discussions::DiscussionEntry>,
    /// True while the boot-time Discussions refresh is still in flight.
    discussions_loading: bool,
}


/// The drawing tabs' hover and menus.
pub(crate) struct DocTabsUi {
    hovered_doc_tab: Option<usize>,
    /// The drawing-tab bar's ☰ menu is open.
    doc_tab_menu: bool,
    /// The tab whose layouts list is open.
    doc_tab_layouts: Option<usize>,
    /// Bumped on every tab hover change, so a stale rest is ignored.
    doc_tab_hover_gen: u64,
    /// The drawing tabs run across the window above the palettes instead
    /// of between them.
    file_tabs_above_docks: bool,
    /// The drawing tabs run across the window above the ribbon.
    file_tabs_above_ribbon: bool,
}


/// Drawings being opened, saved and autosaved.
pub(crate) struct FileJobs {
    // ── File-open progress ────────────────────────────────────────────────
    /// `Some` while a CAD file is loading — drives the modal overlay.
    /// Cleared when the load finishes, errors, or the user cancels.
    pub(super) opening: Option<OpenProgress>,
    /// The drawing RECOVER opens next, read past what is damaged in it.
    #[cfg(not(target_arch = "wasm32"))]
    recover: Option<std::path::PathBuf>,
    open_job_serial: u64,
    /// Last repair or failed-open report shown in the recovery modal.
    recovery_report: Option<crate::io::recovery::RecoveryReport>,
    /// The recovery copies the Drawing Recovery window lists, newest first.
    recovery_copies: Vec<std::path::PathBuf>,
    /// The drawings a session that ended without exiting had open, which the
    /// Drawing Recovery window offers to open again.
    recovery_drawings: Vec<std::path::PathBuf>,
    /// Latest save job per stable tab id. Older completions may finish, but
    /// cannot mark a newer document state clean or redirect its path.
    #[cfg(not(target_arch = "wasm32"))]
    active_save_jobs: std::collections::HashMap<u64, u64>,
    /// The jobs of `active_save_jobs` that are autosaves.
    #[cfg(not(target_arch = "wasm32"))]
    autosave_jobs: std::collections::HashSet<u64>,
    /// A save asked for during an autosave of the same drawing, by stable
    /// tab id. It starts when the autosave ends.
    #[cfg(not(target_arch = "wasm32"))]
    saves_after_autosave: std::collections::HashMap<u64, PendingNativeThumbnailSave>,
    /// Drawings closed while their save was still writing, by stable tab
    /// id: they close once it ends instead of asking to save (#5320).
    #[cfg(not(target_arch = "wasm32"))]
    close_when_saved: std::collections::HashSet<u64>,
    /// Quit asked for while a save was still writing: it goes on once every
    /// save has ended (#5320).
    #[cfg(not(target_arch = "wasm32"))]
    quit_when_saved: bool,
    /// The number of the newest read of an import window (3D Studio
    /// Import, DGN Import, Import PDF); see `ReadTicket`.
    import_window_read: u64,
    /// In-flight background image reads/decodes (`IMAGEATTACH`, `ATTACH`,
    /// `IMAGEEMBED`, or dropped image), so `script_busy()` waits for them.
    pub(super) pending_image_reads: usize,
    /// Solids whose meshes are being built after their drawing opened.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) deferred_meshes: Vec<deferred_meshes::DeferredMeshFeed>,
    /// Drawing views being worked out off the UI thread.
    pub(super) drawing_views: Vec<drawing_views::ViewJob>,
}


/// The interface theme and the canvas colours, with their inputs.
pub(crate) struct ThemeState {
    /// Persisted default viewport background, restored from settings and applied
    /// to every drawing tab (new and opened) so a chosen background survives
    /// restarts (#188). `None` = the built-in dark-grey / off-white defaults.
    /// The `a` channel is always 1.0.
    default_bg_color: Option<[f32; 4]>,
    default_paper_bg_color: Option<[f32; 4]>,
    // ── Color Scheme ──────────────────────────────────────────────────────
    active_theme: Theme,
    ui_theme: config::UiThemeConfig,
    theme_color_inputs: [String; 6],
    model_space: config::ModelSpaceThemeConfig,
    model_bg_input: String,
    paper_bg_input: String,
    desk_bg_input: String,
    pub(crate) saved_custom_palette: Option<config::UiThemePalette>,
}


/// Command scripts being run.
pub(crate) struct ScriptRunner {
    /// Script rows still to run, one at a time: a row waits until whatever
    /// the previous one started (an open, a save) has finished.
    pub(super) script_queue: std::collections::VecDeque<String>,
    /// A script row is running (the queue may already be empty).
    pub(super) script_running: bool,
    /// The next row waits for an open or save to finish.
    pub(super) script_paused: bool,
    /// A macro's pause (`\`): the next row waits for the user's input to
    /// the command running.
    pub(in crate::app) waits_for_user: bool,
    /// The user's commands whose rows are running, the outermost first.
    pub(in crate::app) user_runs: Vec<commands::UserRun>,
    /// The next Escape is the runner's own, which ends TEXT after its row:
    /// the rows that follow stay.
    pub(super) escape_keeps_rows: bool,
    /// Rows are being written into the text editor a row opened.
    pub(super) note_rows: bool,
    /// What the user does is being written down as a script (ACTRECORD).
    pub(in crate::app) recording: Option<Box<action_recorder::ActionRecording>>,
}


/// Fonts a drawing needs that are not installed, and fetching them.
pub(crate) struct MissingFontsUi {
    /// Editable copy of `font_source_url` shown in the missing-fonts prompt.
    font_source_input: String,
    /// Missing SHX fonts of the last opened drawing, offered for download
    /// from the community repository (see `crate::io::font_repo`).
    missing_fonts: Option<Vec<String>>,
    /// Drawing that produced `missing_fonts`; the active tab may change while
    /// a download is in flight.
    missing_fonts_path: Option<PathBuf>,
    /// Prevent duplicate download tasks and keep modal contents visible while
    /// the background request is running.
    missing_fonts_downloading: bool,
    /// Missing fonts window: Skip turns the window off for good.
    missing_fonts_silence: bool,
    /// Fonts skipped or unavailable during this process lifetime. Reopening a
    /// drawing must not repeatedly nag for the same unresolved file.
    suppressed_missing_fonts: rustc_hash::FxHashSet<String>,
}


/// The plot style table editor.
pub(crate) struct PlotStylePanel {
    /// Plot modal geometry preserved while the Plot Style editor is open as
    /// a child dialog. None means Plotstyle was opened directly (e.g. command).
    plotstyle_parent_plot_geometry: Option<(iced::Vector, iced::Vector)>,
    // ── Plot Style Table ──────────────────────────────────────────────────
    /// Currently loaded CTB/STB table (None = no override).
    active_plot_style: Option<crate::io::plot_style::PlotStyleTable>,
    /// Table state at Plot Style editor open / last save. Edits preview live,
    /// but closing the editor restores this baseline until Save succeeds.
    pub(super) plotstyle_panel_baseline: Option<Option<crate::io::plot_style::PlotStyleTable>>,
    // ── Plot Style Panel ──────────────────────────────────────────────────
    /// Selected ACI index in the panel (1-255).
    plotstyle_panel_aci: u8,
    /// The ACI list takes Up and Down: on at open and after a click in the
    /// list, off after a key in an edit field.
    plotstyle_keys_active: bool,
    /// Where the ACI list is scrolled, as it last reported it.
    plotstyle_list_view: Option<crate::ui::list_keys::ListView>,
    /// The style of a named (STB) table the panel shows.
    plotstyle_panel_named: Option<String>,
    /// The name typed for a new named style.
    ps_new_style_buf: String,
    /// Edit buffers for the selected entry.
    ps_color_buf: String,
    ps_lineweight_buf: String,
    ps_screening_buf: String,
}


/// What was copied: the objects, their base point, what they need and where they came from.
pub(crate) struct ClipboardState {
    /// In-memory clipboard: cloned entities waiting to be pasted.
    clipboard: Vec<document::EntityType>,
    /// Entities removed by the most recent ERASE, kept so OOPS can restore them.
    oops_cache: Vec<Arc<document::EntityType>>,
    /// Paste anchor: lower-left corner of the clipboard entities' bounding box
    /// (or the point picked by COPYBASE). This point lands under the cursor at
    /// paste time.
    clipboard_base: glam::DVec3,
    /// The UCS they were copied in: what lies along its X axis is pasted
    /// along the X axis of the UCS it is pasted in (#6235). `None` for a copy
    /// of another program, whose UCS is not known: that keeps its direction.
    clipboard_ucs: Option<helpers::UcsXform>,
    /// Table records (layer / linetype / text + dim style) the clipboard
    /// entities reference, captured from the source drawing at copy time so a
    /// paste into a *different* drawing can recreate any that are missing —
    /// otherwise the pasted entities would dangle on a non-existent layer.
    clipboard_deps: ClipboardDeps,
    /// The document (tab id) the clipboard was copied from: only a paste back
    /// into it can give a pasted associative array an array of its own.
    clipboard_source_tab: Option<u64>,
    /// The text the last copy put on the system clipboard, hashed. Text
    /// there that differs was copied in another program since, so Ctrl+V
    /// pastes that text rather than the drawing's own copy (#4687).
    system_clipboard_hash: Option<u64>,
    /// What the system clipboard was like right after that copy.
    own_copy: system_clipboard::OwnCopy,
    /// Table cells copied since: the clipboard then holds their text.
    table_cells: Option<table_cells_clipboard::CopiedTableCells>,
}

/// What one plugin shows in Properties for one selection
/// (`HostApi::set_selection_properties`).
#[cfg(not(target_arch = "wasm32"))]
struct PluginSelectionProperties {
    /// The selection it was given for: its revision and its fingerprint. A
    /// new selection shows before its revision is counted, so one of them
    /// alone would let old rows stand under other objects.
    revision: u64,
    fingerprint: u64,
    sections: Vec<ocs_plugin_api::host::PropertySection>,
    /// Its editable rows (`HostApi::set_editable_selection_properties`).
    editable: Vec<ocs_plugin_api::host::EditablePropertySection>,
}

/// The plugin manager and plugin panels: repositories, releases, loaded plugins and the panels' surfaces.
pub(crate) struct PluginUi {
    /// Set while a plugin drives the command line (`HostApi::execute_command`).
    /// Dispatching a plugin command from there would call back into the plugin
    /// that is still blocked waiting for this request, so plugin dispatch is
    /// skipped for the length of the call.
    pub(crate) suppress_plugin_dispatch: bool,
    /// Host-local widget view state per panel id (api v29): expansion and
    /// selection stay host-local (finding F2's host-local law) — nothing
    /// here is authoritative about the data.
    pub(crate) panel_widget_ui: std::collections::BTreeMap<
        String,
        crate::ui::window::plugin_widgets::WidgetUiState,
    >,
    /// Host-local EDITING session per panel id (api v29): draft cells
    /// and selection. The plugin stays the data authority.
    pub(crate) panel_table_ui: std::collections::BTreeMap<
        String,
        crate::ui::window::plugin_tables::TableUiState,
    >,
    /// Plugin ids the user turned off in the Plugin Manager. Disabled plugins
    /// keep their manifest listed but drop their ribbon tab and command
    /// dispatch. Persisted via [`settings::UserSettings::disabled_plugins`].
    disabled_plugins: rustc_hash::FxHashSet<String>,
    /// The Properties rows plugins gave for a selection (API v86), by tab id
    /// and plugin id. Session state: never saved with the drawing.
    #[cfg(not(target_arch = "wasm32"))]
    selection_properties: std::collections::BTreeMap<(u64, String), PluginSelectionProperties>,
    /// `(tab id, selection fingerprint)` last broadcast to V4 plugins, so
    /// `SelectionChangedV4` fires once per real change rather than per message.
    #[cfg(not(target_arch = "wasm32"))]
    last_plugin_selection: Option<(u64, u64)>,
    /// `(tab id, geometry epoch)` last published to the V4 document view.
    /// Built-in edits bypass HostSession, so this is checked at message
    /// boundaries as well as after plugin-initiated writes.
    #[cfg(not(target_arch = "wasm32"))]
    last_plugin_document: Option<(u64, u64)>,
    /// A save or a plot is waiting for plugins.
    #[cfg(not(target_arch = "wasm32"))]
    settling: bool,
    /// The tab the plugins were last told is in front (`HostNotification::TabActivated`,
    /// API v65); `None` until they are told once.
    #[cfg(not(target_arch = "wasm32"))]
    last_plugin_tab_in_front: Option<u64>,
    /// The tab and the state of its layers the plugins last heard of.
    #[cfg(not(target_arch = "wasm32"))]
    last_plugin_layers: Option<(u64, u64)>,
    /// The plugin panels last told to their owner as being on screen.
    #[cfg(not(target_arch = "wasm32"))]
    plugin_panels_on_screen: std::collections::BTreeSet<String>,
    /// External add-on packages found in the plugins folder, refreshed when the
    /// Plugin Manager opens.
    external_plugins: Vec<crate::plugin::external::ExternalPlugin>,
    /// Ids of external packages actually loaded this session (a subset of
    /// `external_plugins` — compatible, with a library, dlopen'd at startup).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    loaded_plugin_ids: rustc_hash::FxHashSet<String>,
    /// Installable release tags fetched per linked repo (for the dropdown).
    repo_release_tags: rustc_hash::FxHashMap<String, Vec<crate::plugin::external::ReleaseInfo>>,
    /// The release tag currently selected per linked repo.
    repo_selected_tag: rustc_hash::FxHashMap<String, String>,
    /// Repository currently shown in the Plugin Manager detail pane.
    selected_plugin_repo: Option<String>,
    /// Last marketplace status / error line shown in the Plugin Manager.
    marketplace_status: String,
}


/// Pointer work owed to a later frame: hover dwell, coalesced moves, box previews and the Properties rebuild.
pub(crate) struct PointerPulses {
    /// Monotonic count of hover-dwell arming moves: any cursor move since
    /// the recorded pick (including moving away and back to the same
    /// point) invalidates the pick-skip above.
    hover_move_seq: u64,
    /// Pending rollover hit-test. Each idle cursor move stashes
    /// `(last_move_at, point, tab)` here and clears the live highlight;
    /// `HoverDwellTick` runs the pick once the cursor has been still for
    /// `HOVER_DWELL_MS`. Skipping the pick mid-stroke avoids the per-frame
    /// O(N) wire+hatch+mesh sweep that froze the cursor on large drawings.
    hover_dwell: Option<HoverDwell>,
    /// When a moving cursor may next run the rollover pick, so the highlight
    /// follows the pointer instead of waiting for it to stop. Spaced like the
    /// moving snap pass: `SNAP_MOVING_MS`, or four times the last pick's cost.
    hover_pick_due: iced::time::Instant,
    /// The pointer position a coalesced move withheld, with its tab.
    ///
    /// Nothing used to drop a pointer move: every position the mouse reported
    /// was answered in full, which on a large drawing costs ~15 ms against a
    /// mouse that reports every few. The queue could then only grow — a
    /// measured drag spent 13.5 s over seven frames working through 986
    /// positions the cursor had long left. A superseded position is overwritten
    /// here unanswered, and `MoveCoalesceTick` answers the last one.
    move_owed: Option<(iced::Point, usize)>,
    /// Latest box-preview position awaiting a frame, and its tab.
    box_preview_pending: Option<(iced::Point, usize, u64)>,
    /// Tab whose Properties panel rebuild was deferred off the commit event
    /// (a huge selection's build can take ~100 ms). Drives the
    /// `PropertiesRefreshTick` frame subscription; cleared when it runs.
    properties_refresh_pending: Option<usize>,
    /// Adaptive earliest time for the next expensive preview calculation.
    box_preview_due: Option<Instant>,
    box_preview_cache: Option<BoxPreviewCache>,
    /// When the next full pointer-move pass may run, set only after a pass
    /// expensive enough to be worth coalescing (`MOVE_COALESCE_FROM_MS`).
    /// `None` means every move runs its pass, as before.
    move_pass_due: Option<Instant>,
    /// Moves withheld since the last answered pass, reported with it under
    /// `PERF=1`: each one is a pass that used to be paid for in full and
    /// thrown away, so this is the queue that is no longer forming.
    move_withheld: u32,
}


/// Object snap tracking in progress.
pub(crate) struct ObjectTracking {
    /// Active OTRACK alignment `(tracking_point, unit_direction)` when the
    /// cursor is on a tracking ray. Lets a typed distance place a point along
    /// the ray from the tracking point (issue #69). `None` when not aligned.
    otrack_active: Option<(glam::DVec3, glam::DVec3)>,
    /// The vector `otrack_active` crosses, when the lock is the meeting of two
    /// tracking vectors. Drawn beside the first so the user can see that the
    /// point is their intersection; a typed distance still runs along
    /// `otrack_active` alone. `None` for a single-ray alignment. (#1313)
    otrack_cross: Option<(glam::DVec3, glam::DVec3)>,
    /// Active OTRACK ray kind, separate from typed-distance geometry.
    otrack_kind: Option<crate::snap::TrackingKind>,
}


/// The Drafting Settings dialog's working copy.
pub(crate) struct DraftingSettingsUi {
    drafting_settings_state: Option<crate::ui::window::drafting_settings::DraftingSettingsState>,
    drafting_settings_saved: Option<crate::ui::window::drafting_settings::DraftingSettingsState>,
    drafting_settings_close_confirm: bool,
    /// Whether Ortho mode was temporarily suppressed by a command (e.g. RECTANG).
    rect_suppressed_ortho: bool,
    /// Orthogonal drawing constraint (F8): constrains picks to 0°/90°/180°/270°.
    ortho_mode: bool,
    /// The active view's snap and grid spacing. The drawing keeps it, for each
    /// viewport: change it with `set_view_spacing`.
    spacing: crate::scene::ViewSpacing,
    /// The UCS a dynamic UCS replaced, by tab id, restored when that tab's
    /// command ends.
    dynamic_ucs_restore: Option<(u64, Option<document::tables::Ucs>)>,
}


/// The status bar's popups and menus, the polar picker and the cycling badge.
pub(crate) struct StatusUi {
    /// True while the polar-tracking angle picker is open.
    polar_popup_open: bool,
    /// Live text of the polar picker's custom-angle field.
    polar_custom_input: String,
    /// Live text of the scale menu's own-scale field.
    viewport_scale_input: String,
    /// True while the status-bar customization menu is open.
    statusbar_menu_open: bool,
    /// True while the drawing-units picker is open.
    units_popup_open: bool,
    /// True while the Isolate pill's action menu is open.
    isolate_popup_open: bool,
    /// Hide a status-menu tooltip after its root is clicked; reset when the
    /// pointer leaves the root for the opened menu.
    status_menu_tooltip_hidden: bool,
    /// The drawing tab and the cursor (canvas pixels) the steps below were
    /// found at; `None` where there is nothing to cycle.
    cycle_point: Option<(u64, Point)>,
    /// The overlapping objects under the cursor, top first: what Tab,
    /// Shift+Tab and Shift+Space cycle through. The badge shows at two.
    cycle_hits: Vec<document::Handle>,
    /// The vertices in reach of the cursor, which the cycle goes on to after
    /// the objects.
    cycle_vertices: Vec<CycleVertex>,
    /// The parts of the objects under a held Ctrl, which Tab steps through
    /// instead of the objects.
    cycle_parts: Vec<CycleVertex>,
    /// The camera generation and geometry epoch those vertices belong to.
    cycle_vertices_at: (u64, u64),
    /// Which status-bar pills the user has chosen to show (persisted).
    statusbar_config: crate::ui::statusbar::statusbar_config::StatusBarConfig,
    /// Frame-budget HUD (Phase 5.3): overlays the last wire re-tessellation
    /// cost and the shared performance trace on the active viewport. Toggled
    /// by the `PERF` command.
    perf_hud: bool,
    /// MODEMACRO, the DIESEL string the status bar shows (session only).
    modemacro: String,
}


/// The Start page's section, action width and templates.
pub(crate) struct StartPageUi {
    /// Which Start-page section is shown when the page is too narrow for all
    /// three side by side and falls back to a tab bar.
    start_section: StartSection,
    /// Widest natural single-row width of the Start-page action buttons,
    /// measured by `WrapFlow` so side lists collapse before those buttons wrap.
    start_action_w: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// The start page's template list, while it is open: the drawing
    /// templates beside the default one.
    start_templates: Option<Vec<std::path::PathBuf>>,
    /// When a date field's calendar last closed on its own dismiss (a click
    /// beside it, or Escape, which the calendar does not keep to itself).
    pub(crate) calendar_dismissed: Option<iced::time::Instant>,
}


/// The web host: autosave and the session it restores.
pub(crate) struct WebState {
    /// One web autosave round is running; ticks that fire while it lasts are
    /// dropped instead of queued (the next interval retries).
    #[cfg(target_arch = "wasm32")]
    web_autosave_in_flight: bool,
    /// Web autosave storage already reported a failure — stay quiet until a
    /// round succeeds again, so a full quota does not spam every tick.
    #[cfg(target_arch = "wasm32")]
    web_autosave_warned: bool,
    /// Crash-recovery snapshots found at boot (newest first) that the restore
    /// prompt still has to offer, one at a time.
    #[cfg(target_arch = "wasm32")]
    web_autosave_pending: Vec<crate::io::web_autosave::WebAutosaveEntry>,
    /// Snapshots a "Restore all" click still expects to settle (opened,
    /// failed, cancelled, unreadable, or rejected by the open queue). Each
    /// settle funnels through `queue_next_web_autosave_prompt`, which counts
    /// this down; reaching zero arms `web_session_focus_pending`.
    #[cfg(target_arch = "wasm32")]
    web_autosave_restore_all_remaining: usize,
    /// A Restore-all batch finished settling — apply the remembered
    /// session's active tab at the next message boundary, after the last
    /// restored open has actually inserted its tab (`web_autosave_opened`
    /// runs before that insertion, so applying there would pick against a
    /// tab list still missing the last restore).
    #[cfg(target_arch = "wasm32")]
    web_session_focus_pending: bool,
    /// The tab list the previous session remembered (localStorage), loaded
    /// after the boot autosave scan. Advisory only: it feeds the restore
    /// modal's session line and the post-restore tab selection — nothing is
    /// ever auto-opened from it.
    #[cfg(target_arch = "wasm32")]
    web_session: Option<crate::io::web_session::WebSession>,
    /// The snapshot whose recovered open is in flight: `(autosave key,
    /// open id)`. The OPFS copy is the only one, so it is deleted only
    /// once the open with exactly that id succeeds — identity, never the
    /// display name (same-named files share one stored copy on web).
    #[cfg(target_arch = "wasm32")]
    web_autosave_consumed: Option<(String, u64)>,
    /// Autosave keys a web save wanted to remove while a snapshot round was
    /// still writing (the round's late write would resurrect the snapshot
    /// with a fresh mtime); the removes run when the round finishes.
    #[cfg(target_arch = "wasm32")]
    web_autosave_clear_after: Vec<String>,
}


/// Point clouds' attach and colour map, the point tools and the Point Style dialog.
pub(crate) struct PointUi {
    point_cloud_attach: Option<crate::ui::window::pdf_dialogs::PointCloudAttachState>,
    /// The read that the -POINTCLOUDATTACH file name prompt started: the
    /// tab and the file. A failed read ends that command when it ends.
    point_cloud_prompt_read: Option<(u64, std::path::PathBuf)>,
    /// The files of the clouds kept in memory for the open drawings.
    held_clouds: std::collections::HashSet<std::path::PathBuf>,
    point_cloud_color_map: Option<crate::ui::window::pdf_dialogs::PointCloudColorMapState>,
    /// The windows of the Create Points tools.
    point_tools: commands::point_tools::PointTools,
    /// The name asked of the COGO point a command is making.
    pub(crate) point_name: civil::PointName,
    /// PDSIZE text buffer for the Point Style (DDPTYPE) dialog.
    point_size_buf: String,
    /// Tab that owns the staged Point Style edits, so OK cannot write to a
    /// different document if the active tab changes while the dialog is open.
    point_style_tab_id: Option<u64>,
    /// Staged PDMODE selection; the document is changed only when the dialog
    /// is accepted.
    point_mode_buf: Option<i16>,
    /// The Point Style grid takes the arrow keys: on at open and after a
    /// click in the grid, off after a key in the size field.
    point_style_keys_active: bool,
    /// Point Style size mode: `true` = relative to screen, `false` = absolute.
    /// Tracked separately from the PDSIZE sign so a size of 0 (sign-less) still
    /// remembers which radio is active.
    point_size_relative: bool,
}


/// The command line window's history drag, move and text colour, and MTEXT typed at it.
pub(crate) struct CommandLineUi {
    /// Pointer state while the command-history panel's top edge is dragged.
    command_history_resizing: bool,
    command_history_drag_last: Option<Point>,
    command_line_moving: bool,
    command_line_width_resizing: bool,
    /// Editable Options buffer for the command-line text colour.
    command_text_color_input: String,
    /// Return rich text to a suspended drawing command.
    command_mtext_input: bool,
    /// Read-only editor buffer backing the command-line history dropdown, so
    /// the log can be drag-selected across lines and copied (issue #232).
    /// Rebuilt from the history each time the dropdown is opened.
    history_content: iced::widget::text_editor::Content,
    /// The texts shown above the input, so that they can be selected.
    recent_contents: Vec<iced::widget::text_editor::Content>,
    /// The object of a LIST result lit in the drawing from the history.
    lit_history_object: Option<document::Handle>,
}


/// Around the MTEXT editor: its dialog, find settings, clicks and clipboard.
pub(crate) struct MtextUi {
    /// The Paragraph, Column Settings, Background Mask or Find and Replace
    /// window the Text Editor tab opened.
    mtext_dialog: Option<crate::ui::window::mtext_dialogs::MTextDialog>,
    /// The text editor's Find and Replace options, kept between openings:
    /// match case, whole words, wildcards, diacritics, half/full width.
    mtext_find_prefs: Option<[bool; 5]>,
    /// MText preview click tracking for double-click (select word) / triple-click
    /// (select all): the previous click's time + visible offset, and the run
    /// length of quick same-spot clicks (1..=3).
    mtext_click_time: Option<Instant>,
    mtext_click_off: usize,
    mtext_click_count: u8,
    /// The last text copied in the MTEXT editor: its plain text (what the
    /// system clipboard got) and the same characters as formatted MTEXT, so
    /// pasting it back keeps superscript, fractions and formatting.
    mtext_clipboard: Option<(String, String)>,
}


/// The block dialogs: picker, definition, editor picker, Save As, visibility, lookup and properties table.
pub(crate) struct BlockDialogs {
    /// A property list closed itself a moment ago. The overlay reports Escape
    /// before the global shortcut repeats it, so the repeat is dropped instead
    /// of clearing the selection the list was opened for.
    block_picker_dismissed: bool,
    /// Working copy of the Block Definition dialog; `None` while it is closed.
    block_definition: Option<crate::ui::window::block_definition::BlockDefinitionState>,
    /// The block the Block Definition dialog defines with "Open in block
    /// editor" on; it opens once the definition is committed.
    block_definition_open_editor: Option<String>,
    block_edit_picker: Option<crate::ui::window::block_edit_picker::State>,
    block_save_as: Option<crate::ui::window::block_save_as::State>,
    block_visibility: Option<crate::ui::window::block_visibility::State>,
    block_lookup: Option<crate::ui::window::block_lookup::State>,
    block_properties_table: Option<crate::ui::window::block_properties_table::State>,
    block_visibility_mode: bool,
    block_editor_settings: Option<crate::ui::window::block_editor_settings::State>,
    block_cycle_order: Option<crate::ui::window::block_cycle_order::State>,
    block_dependency_cache: std::cell::RefCell<Option<block_feedback::DependencyCache>>,
    /// Last time block-usage was flushed to disk (debounce per 2.4).
    #[cfg(not(target_arch = "wasm32"))]
    block_usage_last_persist: Option<std::time::Instant>,
    /// Docked Insert Block panel state (search, preview size, cached thumbnails).
    pub(crate) block_palette: crate::ui::window::block_palette::BlockPalette,
    /// Open dynamic-block visibility-state dropdown.
    visibility_popup: Option<visibility::VisibilityPopup>,
    /// Ticket of the latest background block-library drawing scan.
    pub(in crate::app) library_read_ticket: u64,
    /// Ticket of the latest background external block load (insert or redefine).
    pub(in crate::app) external_block_read_ticket: u64,
}


/// Which panels and palettes are shown.
pub(crate) struct PanelsShown {
    /// Show grid lines in the viewport (F7).
    show_grid: bool,
    /// Whether the Properties panel is shown on the left (PROPERTIES).
    show_properties: bool,
    /// The Layer Manager pallet (LAYERS) is open.
    pub(crate) show_layers: bool,
    /// Whether the Graphic Attributes palette is shown (GRAPHICATTRIBUTES).
    show_graphic_attributes: bool,
    /// The Command History pallet is open.
    pub(crate) show_command_history: bool,
    /// Docked Insert Block panel visibility.
    pub(crate) show_block_palette: bool,
    /// Docked Tool Palettes panel visibility (TOOLPALETTES / TP).
    pub(crate) show_tool_palettes: bool,
    /// Authoring palette preference, visible only in a Block Editor session.
    show_authoring_palettes: bool,
    show_parameters_manager: bool,
    /// Node graph overlay over the viewport.
    pub(crate) show_node_graph: bool,
    /// Docked External References panel visibility (EXTERNALREFERENCES).
    pub(crate) show_external_references: bool,
    /// Whether the Browser panel is shown. Off until BROWSER opens it, so
    /// the default layout is unchanged for existing users.
    pub(crate) show_browser: bool,
    /// Whether the document file tabs are shown at the top (FILETAB).
    show_file_tabs: bool,
    /// Whether the layout/paper-space tabs are shown at the bottom (LAYOUTTAB).
    show_layout_tabs: bool,
    /// The layout tabs stay on one row, which scrolls.
    layout_tabs_one_row: bool,
    /// Whether the floating Table Cell panel comes up with picked cells.
    show_table_cell_panel: bool,
}


/// Work the application owes once something else finishes: a variable to set, saves held back, grips to rearm, startup modals.
pub(crate) struct PendingWork {
    /// Set to the variable name after a bare system-variable query (e.g. a lone
    /// `MIRRTEXT`) — the next command-line entry is its new value, empty keeps
    /// the current one.
    pending_setvar: Option<String>,
    /// The last MASSPROP report, until its question is answered.
    massprop_report: commands::massprop::MassPropReport,
    /// Grip-declaration re-arms queued by strike tear-downs: the reap tick
    /// re-dispatches `SelectionChanged` (dedup cleared) once the plugin is
    /// visible again, so its declared grips come back without human
    /// intervention.
    #[cfg(not(target_arch = "wasm32"))]
    pending_plugin_grips_rearm: std::collections::BTreeSet<String>,
    /// Click result retained until the command accepts its point.
    pending_click_snap: Option<(
        crate::snap::SnapResult,
        Option<crate::scene::viewport_ref::ViewportFrame>,
    )>,
    #[cfg(not(target_arch = "wasm32"))]
    pending_native_thumbnail_save: Option<PendingNativeThumbnailSave>,
    #[cfg(target_arch = "wasm32")]
    pending_web_thumbnail_save: Option<PendingWebThumbnailSave>,
    pending_startup_modals: std::collections::VecDeque<ModalKind>,
    /// The save held back while that modal asks.
    pending_conversion_save: Option<PendingConversionSave>,
    pending_ifccad_alpha_save: Option<PendingConversionSave>,
    /// Third-party native plugins blocked at startup/discovery awaiting first-load
    /// consent or re-consent after an on-disk binary change.
    pending_plugin_approvals: Vec<crate::plugin::external::PendingPluginApproval>,
    pending_command_editor_text: Option<String>,
    /// Drawings handed to us by other launches while `opening` was busy.
    /// `opening` is a single slot that a second `OpenPathPicked` would
    /// overwrite, and `on_file_opened` drops any result arriving once it is
    /// clear — so overlapping opens silently lose documents. Selecting several
    /// drawings in a file manager produces exactly that (one process per file,
    /// all arriving at once), which makes this queue load-bearing, not polish.
    pub(super) pending_opens: std::collections::VecDeque<PathBuf>,
    pub(super) pending_startup_script_lines: Vec<String>,
    // ── Unsaved-changes dialog ────────────────────────────────────────────
    /// Set when the user tries to close a tab or quit while there are unsaved changes.
    pending_close: Option<PendingClose>,
    /// The choices and progress of the list of drawings shown at quit.
    pub(super) quit_list: QuitList,
    pending_block_close: Option<(u64, block_editor::BlockEditContinuation, usize)>,
    /// Stable document ids waiting to be closed by "Close All" or
    /// "Close All Other Drawings". Dirty drawings pause this queue at the
    /// existing unsaved-changes dialog and resume after Save or Discard.
    pending_tab_closes: std::collections::VecDeque<u64>,
    /// Destination leases held while Save As workers are active.
    #[cfg(not(target_arch = "wasm32"))]
    pending_save_leases: std::collections::HashMap<u64, crate::io::edit_lock::EditLease>,
    /// Locked-file failure currently shown in the recovery dialog.
    #[cfg(not(target_arch = "wasm32"))]
    pending_save_failure: Option<PendingSaveFailure>,
    /// Save stopped because the drawing changed outside this editor.
    #[cfg(not(target_arch = "wasm32"))]
    pending_external_change: Option<PendingExternalChange>,
    /// CHSPACE from paper space waiting for its target viewport: the objects.
    chspace_pending: Option<Vec<document::Handle>>,
    /// ALIGNSPACE between its model and paper halves: the viewport and the
    /// model points picked in it.
    alignspace_pending: Option<(document::Handle, Vec<glam::DVec2>)>,
    /// Defer the ISOLINES mesh rebuild until the slider is released.
    isolines_awaiting_regen: bool,
    /// `true` after a bare `VPORTS` in model space — the next command-line
    /// entry is treated as the tiled-config option (SIngle/2H/2V/4).
    awaiting_vports: bool,
}


/// Data links and data extraction.
pub(crate) struct DataLinks {
    /// The Data Link Manager was opened by Link Cell: its link feeds the
    /// picked cells when it closes.
    data_link_cell_target: bool,
    data_link_manager: crate::ui::window::annotation_data::DataLinkManagerState,
    data_link_parent_table: bool,
    data_extraction: crate::ui::window::annotation_data::DataExtractionState,
}


pub(crate) use crate::ui::window::alias_editor::AliasEditor;


pub(crate) use crate::ui::style::tablestyle::TableStyleManager;


pub(crate) use crate::ui::style::mlstyle::MlineStyleDialog;


/// A preview is scoped to one dialog selection and drawing revision.
#[derive(Default)]
pub(crate) struct SavePreview {
    request: u64,
    owner: Option<(u64, u64, u64)>,
    pending: bool,
    error: Option<String>,
    losses: Vec<String>,
    source_format: Option<String>,
    expanded: bool,
    confirmed: bool,
}

/// Only a successful write establishes a baseline for subsequent saves.
#[derive(Clone, Debug)]
pub(crate) struct SaveReview {
    destination: std::path::PathBuf,
    version: document::DxfVersion,
    losses: Vec<String>,
}

/// The Save dialog and the save jobs it starts.
pub(crate) struct SaveDialogState {
    preview: SavePreview,
    cad_version: String,
    /// Web: whether the save in flight came from a plain Save
    /// (Save/QSAVE or the save-before-close flow), so the tab's retained
    /// File System Access handle (see io::fs_access) may be written
    /// through directly; Save As opens the dialog modal and must re-pick.
    /// Set true by `save_with_default_format`, false by
    /// `open_save_dialog_window`.
    #[cfg(target_arch = "wasm32")]
    save_plain_reuse_fs_handle: bool,
    #[cfg(not(target_arch = "wasm32"))]
    save_job_serial: u64,
    // ── Custom Save-As dialog ─────────────────────────────────────────────
    /// OS window for the custom Save As dialog.
    /// Currently selected format string, e.g. "DWG 2013".
    save_dialog_format: String,
    ifccad_storage: document::ifccad::IfccadStorage,
    /// Browser serialization and file picking can outlive the modal.
    #[cfg(target_arch = "wasm32")]
    pending_storage: std::collections::HashMap<u64, document::ifccad::IfccadStorage>,
    /// Editable filename (without path), e.g. "drawing.dwg" — seeds the native
    /// OS save dialog's default name (native) or the download name (web).
    save_dialog_filename: String,
    /// True when triggered from the unsaved-changes flow.
    save_dialog_for_unsaved: bool,
}


/// Tool windows: the palettes, open tool windows, focus and dragging.
pub(crate) struct ToolWindowUi {
    /// Reusable block tools and palette tabs shown in Tool Palettes.
    pub(crate) tool_palettes: crate::ui::window::tool_palettes::ToolPalettesState,
    /// Open tool dialogs, back to front (see `tool_windows`).
    pub(crate) tool_windows: Vec<tool_windows::ToolWindow>,
    /// The tool swapped in as the active modal for the update running now.
    pub(crate) tool_focus: Option<ModalKind>,
    /// Desktop: a dialog window opened again while open, to bring to the
    /// front once the update settles.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) tool_window_to_raise: Option<iced::window::Id>,
    /// A tool dialog's frame being moved or resized.
    pub(crate) tool_drag: Option<tool_windows::ToolDrag>,
}


/// The Auto Constrain settings dialog.
pub(crate) struct AutoConstrainDialog {
    auto_constrain_saved: Option<settings::AutoConstrainSettings>,
    auto_constrain_selected_row: usize,
    auto_constrain_distance_input: String,
    auto_constrain_angle_input: String,
}


/// The Hatch panel: its drafts, preferences and the boundary warning.
pub(crate) struct HatchUi {
    /// The Hatch panel's numbers as typed.
    hatch_drafts: crate::ui::window::hatch_panel::Drafts,
    /// HATCH / GRADIENT start with the boundary method and draw mode used
    /// last.
    hatch_prefs: crate::modules::draw::draw::hatch::HatchPrefs,
    /// seTtings showed the Hatch panel for the running HATCH / GRADIENT,
    /// even with HPDLGMODE 0.
    hatch_panel_shown: bool,
    /// The Hatch boundary warning window.
    hatch_boundary_warning: Option<crate::ui::window::hatch_dialogs::BoundaryWarningState>,
    /// The command being dispatched was typed with a leading `-` that its
    /// alias takes off: -HATCH starts at the internal point prompt, and
    /// -MTEXT reads its text on the command line.
    hatch_dash_start: bool,
}


pub(crate) use crate::ui::window::xref_manager::XrefUi;


/// What Clean Screen hid, to show it again.
pub(crate) struct CleanScreenSaved {
    /// Properties opened on top of clean screen (Ctrl+1 while it is on).
    clean_screen_properties: bool,
    clean_screen_layers: bool,
    clean_screen_parameters_manager: bool,
    clean_screen_authoring_palettes: bool,
    clean_screen_tool_palettes: bool,
    /// Clean-screen mode: hide ribbon and side panels for a full canvas.
    clean_screen: bool,
}


/// The layout list, its manager and renames.
pub(crate) struct LayoutUi {
    /// True while the leftmost hamburger's Model/layout list dropdown is open.
    layout_list_open: bool,
    /// Inline rename state: (original_name, current_edit_value).
    layout_rename_state: Option<(String, String)>,
    // ── Layout Manager Panel ──────────────────────────────────────────────
    layout_manager_selected: String,
    layout_manager_rename_buf: String,
    /// Up and Down in the Layout Manager's list.
    layout_manager_keys: crate::ui::list_keys::ListKeys,
    /// Show a lightweight notice until the next layout redraw.
    pub(super) layout_settling: bool,
    /// Pane-move drag in progress: the source pane's tile index, armed by the
    /// controls-bar drag handle. On release over another pane the two swap.
    pane_move_from: Option<usize>,
}


/// Annotation scales: the scale question, the monitor and the object-scale edit.
pub(crate) struct AnnotationScaleUi {
    /// The annotation scale asked for before a session's first annotative text.
    anno_scale_prompt: Option<crate::ui::window::anno_scale_prompt::AnnoScalePrompt>,
    /// The annotation scale was asked for in this session.
    anno_scale_asked: bool,
    /// A running MLEADER asks for the annotation scale once it has its
    /// first point.
    anno_scale_after_first_point: bool,
    /// The entity the Annotation Object Scale dialog is editing (its per-object
    /// annotation-scale membership).
    anno_object_scale_target: Option<document::types::Handle>,
    /// The other objects the dialog edits together with the target.
    anno_object_scale_extra: Vec<document::types::Handle>,
    /// The Annotation Object Scale window's staged edits.
    anno_object_scale: crate::ui::style::anno_object_scale::State,
    /// Add selected scales to existing annotative objects.
    annotation_auto_scale: i8,
}


/// The object-snap popups and the snap marker settings they edit.
pub(crate) struct SnapUi {
    snap_popup_open: bool,
    /// Editable Options buffer for the snap marker colour.
    snap_marker_color_input: String,
    /// Edit buffer for the SNAPANG field on the Options Drafting page. Kept
    /// separate from `snap_angle_deg` so a half-typed angle is not parsed.
    snap_angle_input: String,
    /// Pending object-snap pass while a command is active. Each cursor
    /// move stashes `(last_move_at, point, tab)` here; `SnapDwellTick`
    /// runs the full snap once the cursor has been still for `SNAP_DWELL_MS`.
    snap_dwell: Option<SnapDwell>,
}


/// The Plot dialog and its preview.
pub(crate) struct PlotUi {
    /// The picture the Plot Preview window shows.
    plot_preview: Option<iced::widget::image::Handle>,
    /// Raised by the Plot Preview's Fit button: the sheet fits back to the
    /// window after the user zoomed or panned it.
    plot_preview_fit: u64,
    /// PREVIEW opened the Plot Preview, not the Plot dialog: closing it goes
    /// back to the drawing.
    plot_preview_alone: bool,
    /// Pending model-space plot window (x0, y0, x1, y1) in world XY, or None.
    plot_window: Option<(f64, f64, f64, f64)>,
    /// Sheet the Plot dialog opens with when the layout has no page setup;
    /// updated from every plot / apply so the next dialog remembers it.
    plot_paper: crate::io::paper_catalog::PaperSize,
    plot_orientation: crate::io::paper_catalog::Orientation,
    /// Backing state for the full Plot / Print dialog.
    plot_dialog: crate::ui::window::plot::PlotDialogState,
    /// Snapshot of the dialog's settings taken when it opened, restored by the
    /// `<previous>` list entry.
    plot_prev: Option<crate::ui::window::plot::PlotDialogState>,
    /// Tab/layout that last owned the Plot dialog. Reopening Plot in the same
    /// context keeps the user's last paper, scale, CTB and output choices
    /// instead of reapplying the layout page setup over them.
    plot_prev_context: Option<(usize, String)>,
    /// The page setup that layout had when the dialog last read or wrote it.
    /// A layout whose setup changed since, or a new one under the name of one
    /// that was undone or deleted, is read again.
    plot_context_setup: Option<document::objects::PlotSettings>,
    /// Printer whose capability reply is allowed to reconcile the current
    /// sheet. Set only after an explicit printer/page-setup choice; merely
    /// opening Plot must never replace the drawing's stored paper size.
    plot_reconcile_printer_media: Option<String>,
    /// Full source settings behind the fields currently shown in Plot.
    plot_setup_template: Option<document::objects::PlotSettings>,
}

pub(crate) struct SelectionReport {
    command: usize,
    generation: u64,
    handles: rustc_hash::FxHashSet<document::Handle>,
    deferred: bool,
}



/// Selection state around the pick: filter popup, cycling, reprompts, the selection undo and named sets.
pub(crate) struct SelectionUi {
    /// True while the selection-filter type picker is open.
    selection_filter_popup_open: bool,
    /// Selection cycling display mode; its negative value keeps the mode disabled.
    selection_cycling: i16,
    /// A selection count was just reported: the step's prompt is shown again.
    selection_reprompt: bool,
    /// The selection the gathering command had after the last pick (keyed by
    /// the command), for the `N found, M total` line.
    pub(crate) selection_report: Option<SelectionReport>,
    /// The selection steps of the current Select objects: prompt (keyed by
    /// the gathering command), newest last: the objects each added, or with
    /// `true` the ones it removed. Undo takes them back one by one.
    pub(crate) selection_undo: (usize, Vec<(Vec<document::Handle>, bool)>),
    /// The layers that show the parts clicked while LAYFRZ, LAYLCK, LAYULK or
    /// LAYOFF gathers block references.
    pub(crate) clicked_parts: Vec<(document::Handle, String)>,
    /// The next completed selection is an Undo: no report, no new step.
    pub(crate) selection_undoing: bool,
    /// Group at a Select objects: prompt is waiting for the group's name.
    pub(crate) selection_group_pending: bool,
    /// Named at a Select objects: prompt is waiting for the selection set's name.
    pub(crate) selection_named_set_pending: bool,
    /// The selection step being reported came from Group (a named group):
    /// its count carries no group total.
    pub(crate) selection_group_named: bool,
    /// SUbobject mode at the Select objects: prompt of this gathering
    /// command (keyed like `selection_undo`); Object ends it.
    pub(crate) selection_subobject: Option<usize>,
    /// Monotonic per-tab selection revisions, bumped only on an actual
    /// selection change; carried by the v22 `SelectionChangedDigest`.
    #[cfg(not(target_arch = "wasm32"))]
    selection_revision_by_tab: rustc_hash::FxHashMap<u64, u64>,
    /// The Remove selection keyword: picks take objects out of the set instead
    /// of putting them in, until Add turns it off or the command ends. This is
    /// what Shift already does per-click, not PICKADD — PICKADD decides whether
    /// a pick *replaces* the set, so borrowing it here would wipe everything
    /// gathered so far rather than subtract one thing. (#596)
    select_remove_mode: bool,
    cycle_candidates: Option<SelectionCycle>,
    /// The object or vertex the selection cycle lit among those under the
    /// cursor: a click there picks it.
    lit_cycle: Option<LitCycle>,
    /// Drawing defaults captured by ADDSELECTED before it adopts the template
    /// object's properties, restored when the launched draw command ends so
    /// ADDSELECTED doesn't permanently change CLAYER / CECOLOR / … (issue #239).
    add_selected_restore: Option<AddSelectedRestore>,
    /// 'FILTER or 'QSELECT opened inside this command's "Select objects:";
    /// the dialogs hand their result to it (#2611).
    transparent_select: Option<String>,
}


/// Editing a table in place: the cell editor, the popup and the cell settings it shows.
pub(crate) struct TableEditUi {
    /// The picked table cells' Cell Borders window.
    table_cell_borders: Option<crate::ui::window::table_cell_dialog::CellBordersState>,
    /// The picked table cell's Cell Contents window.
    table_cell_contents: Option<crate::ui::window::table_cell_dialog::CellContentsState>,
    /// The picked table cells' Cell Block window.
    table_cell_block: Option<crate::ui::window::table_cell_dialog::CellBlockState>,
    /// The picked table cells' Cell Data Format window.
    table_cell_format: Option<crate::ui::window::table_cell_dialog::CellFormatState>,
    /// A data format waiting on the invalid data type warning, and the
    /// cells whose values read as no such type.
    table_cell_warning: Option<(
        crate::ui::window::table_cell_dialog::CellFormatState,
        Vec<String>,
    )>,
    /// A value typed into a cell that waits on the data type question.
    table_cell_entry: Option<commands::table_cells::CellEntry>,
    /// The next cell step puts its value in without the data type question
    /// (the type was just changed to fit it).
    table_cell_entry_typed: bool,
    table_popup: Option<visibility::TablePopup>,
    table_cell_editor: Option<table_cell_edit::TableCellEditor>,
    table_edit_command_line: bool,
    // ── Annotation table/data dialogs ────────────────────────────────────
    table_insert: crate::ui::window::annotation_data::TableInsertState,
}


/// The Layer Manager: filters, translator and import, column widths and the layer states it edits.
pub(crate) struct LayerManagerUi {
    /// Named layer filters (LAYERFILTER). A view over the layer table, so it is
    /// kept with the app rather than written to the drawing.
    layer_filters: Vec<layer_filters::LayerFilter>,
    /// The layer-translator dialog's working state while it is open.
    layer_translator: Option<crate::ui::window::layer_translator::State>,
    /// The Layer manager's import dialog while it is open.
    layer_import: Option<layer_import::LayerImportState>,
    /// Ticket of the latest background layer-import file read.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) layer_import_read_ticket: u64,
    /// Layers awaiting a "delete non-empty layer(s)" confirmation: `(names,
    /// total object count)`. Set when the user deletes one or more layers that
    /// still have objects; the warning modal reads it, and confirming erases
    /// those objects too.
    layer_delete_pending: Option<(Vec<String>, usize)>,
    /// Layer Manager Name column width in px, adjusted by the divider drag.
    layer_name_col_w: f32,
    /// Widths of the Layer Manager columns the user sized (the rest keep
    /// their default).
    layer_col_w: std::collections::HashMap<crate::ui::window::layers::LayerSortCol, f32>,
    /// Widths of Layer Walk's name and object-count columns.
    layer_walk_col_w: [f32; 2],
    layer_state: crate::ui::window::layer_state_manager::LayerStateEditor,
    /// What the last layer translation did, kept so the log can be written
    /// after the fact rather than forcing a path out of the user up front.
    last_layer_translation: Option<crate::modules::draw::layers::laytrans::Report>,
    /// LAYERP is putting layers back; that change is not one to return to.
    restoring_layer_previous: bool,
}


/// The PDF attach, password, SHX and import dialogs.
pub(crate) struct PdfDialogs {
    /// PDF dialogs' working copies; `None` while closed.
    pdf_attach: Option<crate::ui::window::pdf_dialogs::PdfAttachState>,
    /// The Password Protected PDF window.
    pdf_password: Option<crate::ui::window::pdf_password_dialog::PdfPasswordState>,
    pdf_shx_dialog: Option<crate::ui::window::pdf_shx_dialog::ShxSettingsState>,
    pdf_import_settings: Option<crate::modules::insert::pdf_import::PdfImportSettings>,
    pdf_import_file: Option<crate::ui::window::pdf_dialogs::PdfImportFileState>,
}


/// The style managers' renames, stages and imports.
pub(crate) struct StyleManager {
    // ── Shared style-manager inline rename ────────────────────────────────
    /// Original name of the style currently being renamed inline (double-click
    /// a style name in any style manager). `None` when not renaming.
    style_rename: Option<String>,
    /// Edit buffer for the inline rename text input.
    style_rename_buf: String,
    /// The style manager the open rename belongs to.
    style_rename_kind: Option<style_ops::StyleKind>,
    /// Active style-manager transaction. Edits mutate the document live for an
    /// in-dialog preview but only persist on Apply; closing without Apply
    /// restores this snapshot. `None` when no style manager is staging.
    style_stage: Option<style_ops::StyleStage>,
    /// The transaction of the manager a child manager was opened from (the
    /// Text Style manager from the multileader style window): it goes on
    /// when the child closes.
    style_parent_stage: Option<style_ops::StyleStage>,
    style_import: Option<update::style_import::StyleImportDraft>,
    /// Up and Down in the list of each open manager, the Scale List too.
    list_keys: rustc_hash::FxHashMap<ModalKind, crate::ui::list_keys::ListKeys>,
}


/// The Options dialog: its tab, parent and saved copy.
pub(crate) struct OptionsDialog {
    /// The dialog Options was opened from; it comes back when Options closes.
    options_parent: Option<ModalKind>,
    /// A dialog opened from Options; Options comes back when it closes.
    options_child: Option<ModalKind>,
    /// The Options window's commit point (see `options_session`).
    options_saved: Option<options_session::OptionsSnapshot>,
    /// Restore Defaults was pressed; its confirmation is up.
    options_restore_confirm: bool,
    /// The Options field behind `zoom_factor`. A text field is edited as
    /// text — cleared, half-typed — so the buffer is what the user sees and
    /// the value follows only once it parses.
    zoom_factor_input: String,
    /// Editable Options buffer for the crosshair colour.
    crosshair_color_input: String,
    /// The server that is being typed on the Open and Save page.
    server_input: String,
    /// The search box above the Options pages.
    search: String,
}


/// The in-canvas modal's frame: its offset, drag and resize.
pub(crate) struct ModalFrame {
    /// Pixel offset of the active modal from screen-centre (drag-to-move).
    /// Reset to zero whenever a modal closes so each dialog opens centred.
    modal_offset: iced::Vector,
    /// Cursor position from the previous drag-move while the modal title bar is
    /// held; `None` before the first move of a drag.
    modal_drag_last: Option<Point>,
    /// True while the modal title bar is held (a drag is in progress).
    modal_dragging: bool,
    /// How far the user has dragged the modal's corner resize grip from the
    /// dialog's natural size (added to its measured width/height). Reset
    /// with `modal_offset` so every dialog opens at its own size.
    modal_resize: iced::Vector,
    /// Last body size reported by the shared modal frame. Used for drag bounds
    /// and controls whose range follows the real, automatically measured width.
    modal_content_size: Option<iced::Size>,
    /// True while the modal's corner resize grip is held.
    modal_resizing: bool,
}


/// Mouse navigation in progress: held buttons, latches and the replay.
pub(crate) struct NavigationInput {
    /// The mouse buttons held over the view, for the navigation style.
    nav_held: crate::app::settings::NavButtons,
    /// A left (`true`) or right button press a navigation style may turn
    /// into a drag: where it went down and the message it was, replayed as a
    /// click when the button comes up without a drag.
    nav_pending: Option<(bool, iced::Point, Message)>,
    /// The left/right buttons whose release navigation keeps for itself.
    nav_claimed: crate::app::settings::NavButtons,
    /// The navigation drag under way was started by the left or right
    /// button (or a Touchpad modifier), not the middle one.
    nav_drag_by_button: bool,
    /// Where the middle button went down, to tell a click from a drag.
    nav_middle_press: Option<iced::Point>,
    /// Where the right button went down during a middle drag (CATIA zoom).
    nav_right_press: Option<iced::Point>,
    /// CATIA: a right click during the middle drag made it zoom.
    nav_zoom_latched: bool,
    /// A pending press is being replayed through the normal path.
    nav_replay: bool,
    /// Multi-finger gestures on a touch screen.
    touch: crate::input::touch::TouchGestures,
    /// Where the drawing area sits in the window, learned from a lone finger.
    touch_offset: Option<iced::Vector>,
    #[cfg(target_os = "android")]
    pinch_anchor: Option<(usize, glam::DVec3)>,
}


/// Grip editing: the hovered and dragged grips, their originals and previews.
pub(crate) struct GripEditing {
    /// Grip the cursor is currently dwelling on. Set when the cursor
    /// stops within `GRIP_THRESHOLD_PX` of a grip; cleared when it
    /// drifts away. The instant lets `ViewportMove` detect when the
    /// dwell crosses the popup-open threshold.
    grip_hover: Option<GripHover>,
    /// Open multi-functional grip popup. Persists across mouse moves
    /// until dismissed (click outside, ESC, cursor leaves the grip).
    grip_popup: Option<GripPopup>,
    grip_pending: Option<GripPendingValue>,
    /// A leader line just added via the "Add Leader" grip menu whose arrow is
    /// being placed (follows the cursor). `(entity handle, new-arrow grip id)`.
    /// Esc before the placement click removes it again.
    grip_add_provisional: Option<(document::Handle, usize)>,
    /// Ctrl cycle of a hot polyline grip (Stretch, Add Vertex, and Remove
    /// Vertex or Convert to Arc/Line).
    grip_ctrl_cycle: Option<GripCtrlCycle>,
    /// Space stepping a hot grip through Stretch, Move, Rotate, Scale and
    /// Mirror: the grip it started from and the mode whose command runs.
    grip_mode_cycle: Option<GripModeCycle>,
    /// Handles hidden from the base tessellation during an in-progress grip
    /// drag. The edited entities are shown in the overlay until commit.
    grip_preview_handles: Vec<document::Handle>,
    /// Snapshots of edited entities taken at the start of a grip drag. The drag
    /// mutates the document live, so Escape restores this group atomically.
    grip_originals: Vec<(document::Handle, document::EntityType)>,
    /// Solid-history objects paired with their owning entity before a grip drag.
    grip_history_originals: Vec<(
        document::Handle,
        Vec<(document::Handle, document::objects::ObjectType)>,
    )>,
    /// Document dirty state before the live grip mutation began.
    grip_dirty_before: Option<bool>,
    /// Where the press that picked up the active grip went down: released
    /// near it, the press was a click and the grip stays hot for a second
    /// click to place it.
    grip_engage_press: Option<Point>,
    /// The grip was just clicked and the pointer has not left it yet: the
    /// crosshairs and the edited point stay on the grip, as while hovering.
    grip_held: bool,
    /// The pointer has been further from the start of the active grip than
    /// object snap reaches. From then on that start is a point to snap to like
    /// the others of the shape; before, it would hold a grip just picked up.
    grip_left_start: bool,
    /// A point an MTP / M2P modifier resolved while a grip was hot: the next
    /// grip placement uses it instead of the typed or cursor point.
    grip_point_override: Option<glam::DVec3>,
    /// Frozen pre-drag wire geometry used only as a visual/reference snapshot.
    ///
    /// It is deliberately NOT added to normal snap candidates: the live entity is
    /// hidden while dragging and this copy only preserves its original appearance
    /// and provides edge directions when the engaged grip is acquired for OTRACK.
    grip_reference_wires: Vec<crate::scene::model::wire_model::WireModel>,
    grip_snap_cache: Option<Box<crate::scene::GripSnapCache>>,
    /// Drag-start snapshot of the dragged entity's SDF glyph quads. A whole-
    /// entity text move slides these each frame (translating the already-shaped
    /// glyphs) instead of re-tessellating the run every cursor move (issue #316).
    grip_text_verts: Vec<crate::scene::pipeline::text_gpu::TextVertex>,
    /// True when the current grip drag is a rigid whole-entity move of pure text
    /// (TEXT / MTEXT, no wire geometry, insertion grip) — the case where the
    /// glyphs can just be slid. A reshape grip (e.g. an MTEXT width handle) or an
    /// entity with wires re-tessellates instead so the preview stays exact.
    grip_text_slide: bool,
    /// True when every dragged entity rides a group centre grip (a pure
    /// translation of whole entities): each move then slides the drag-start
    /// wires instead of re-tessellating every member (long MTEXT notes made
    /// this hundreds of milliseconds per cursor move).
    grip_rigid_translate: bool,
    /// A rigid group drag whose members draw only as wires and glyphs: the
    /// document is left at `grip_rigid_doc_world` while the preview slides,
    /// so the cached base frame is reused on every move. Written once by
    /// `flush_rigid_grip_drag` before the edit is placed.
    grip_rigid_deferred: bool,
    grip_rigid_doc_world: glam::DVec3,
    /// The fills (hatches, solids, fills inside block references) of a
    /// deferred rigid drag, built once at drag start: each move slides
    /// copies of them instead of rebuilding them from the document.
    grip_rigid_hatches: std::sync::Arc<Vec<crate::scene::model::hatch_model::HatchModel>>,
}


/// The scale list: the popup, the manager's rows and their edits.
pub(crate) struct ScaleListDialog {
    scale_popup_open: bool,
    // ── Annotation-scale Manager ──────────────────────────────────────────
    scale_manager_selected: String,
    scale_manager_paper_buf: String,
    scale_manager_drawing_buf: String,
    /// The scale the Edit card edits (double-click or Edit...), + the name
    /// buffer; the card adds a new scale when `scale_edit_adding`.
    scale_rename: Option<String>,
    scale_rename_buf: String,
    scale_edit_adding: bool,
    /// The scale card's refusal (no name, a taken name, a bad ratio).
    scale_edit_error: Option<String>,
    /// Every picked row of the scale list (Ctrl adds, Shift extends).
    scale_manager_multi: Vec<String>,
    /// Delete asks whether to drop the picked scales not in use.
    scale_delete_asking: bool,
    /// The scale list window asks which default list Reset restores.
    scale_reset_asking: bool,
    /// Open transaction for the scale manager — restored if the window closes
    /// without Apply, mirroring the style managers' staging.
    scale_stage: Option<crate::app::style_ops::ScaleStage>,
}


/// The recent files list: files, pins, thumbnails and how many to keep.
pub(crate) struct RecentFiles {
    /// Recently opened files, newest first — backs the Start page panel.
    recent_files: Vec<std::path::PathBuf>,
    /// How many of `recent_files`, from the top, are pinned.
    recent_pinned: usize,
    /// How many recent files to keep (user-set on the Start page, persisted).
    recent_limit: usize,
    /// Live text of the recent-limit input box (may differ from `recent_limit`
    /// mid-edit; applied on Enter). Kept in sync when the +/- buttons change it.
    recent_limit_input: String,
    recent_view: RecentView,
}


pub(crate) use crate::ui::window::print_all::PrintAll;
pub(crate) use crate::ui::window::multiplot::MultiPlotState;


/// The Enhanced Attribute Editor.
pub(crate) struct AttributeEditor {
    // ── Attribute editor dialog (ATTEDIT / double-click a block) ───────────
    /// INSERT whose attributes the editor modal is editing (`None` = closed).
    attr_editor_handle: Option<document::Handle>,
    /// Block name shown in the editor's title bar.
    attr_editor_block: String,
    /// Working copy of the block's attributes, in the same order as
    /// `Insert::attributes`. Each row carries the value plus the text-option and
    /// common-property fields the editor edits; written back on OK.
    attr_editor_rows: Vec<crate::ui::window::attribute_editor::AttrRow>,
    /// Which editor tab is showing.
    attr_editor_tab: crate::ui::window::attribute_editor::AttrTab,
    /// Highlighted attribute row driving the Text Options / Properties tabs.
    attr_editor_selected: usize,
    /// Where the next field goes in the selected value's template; its end
    /// when unknown.
    attr_editor_caret: Option<usize>,
    /// The editing session: what was last applied, for Cancel and Apply.
    attr_editor_session: Option<attr_editor::AttrEditorSession>,
    /// A refused value, shown in the window.
    attr_editor_error: Option<String>,
    /// "Keep the changes?" before Select block picks another block.
    attr_editor_asking: bool,
    /// The field last typed in, checked when the cursor leaves it.
    attr_editor_editing: Option<crate::ui::window::attribute_editor::AttrField>,
    /// Up and Down in the attribute list.
    attr_editor_list_keys: crate::ui::list_keys::ListKeys,
}


pub(crate) use crate::ui::style::linetype::LinetypeManager;


pub(crate) use crate::ui::window::shortcuts::ShortcutEditor;


/// The Text Style manager: the selected style, its draft and the preview.
pub(crate) struct TextStyleManager {
    // ── TextStyle Font Browser ────────────────────────────────────────────
    textstyle_selected: String,
    /// How many texts use each text style (ASCII-lowercase name), counted
    /// with the selected style's texts.
    textstyle_counts: rustc_hash::FxHashMap<String, usize>,
    /// The list shows only the styles in use.
    textstyle_in_use_only: bool,
    /// The list of the texts using the style is open.
    textstyle_usage_open: bool,
    /// The preview's sample text; empty shows the default.
    textstyle_sample: String,
    textstyle_compare: String,
    /// Working copy of the selected style; written into the document before
    /// any list operation and on Apply.
    textstyle_draft: text_style_draft::TextStyleDraft,
    /// A question or notice over the text style window.
    textstyle_card: Option<crate::ui::style::textstyle::Card>,
    /// The text style whose actions (right click) show under it.
    textstyle_context: Option<String>,
    textstyle_font_picker: crate::ui::font_picker::FontPickerState,
    textstyle_bigfont_picker: crate::ui::font_picker::FontPickerState,
    /// The texts of every text style (ASCII-lowercase name), for "Where
    /// used" and the summary before Apply. Texts do not change while the
    /// manager is open; Apply walks the drawing again.
    textstyle_users: rustc_hash::FxHashMap<String, Vec<text_style_users::TextUser>>,
}


pub(crate) use crate::ui::style::tablestyle::TableStyleDialog;


pub(crate) use crate::ui::style::mleaderstyle::MleaderStyleDialog;


/// The Hyperlink dialog: the objects it edits and the link it shows.
pub(crate) struct HyperlinkDialog {
    /// Selection and staged values owned by the Properties hyperlink dialog.
    hyperlink_editor_handles: Vec<document::Handle>,
    hyperlink_editor_block: Option<(u64, document::Handle)>,
    hyperlink_editor_url: String,
    hyperlink_editor_description: String,
    hyperlink_editor_mixed: bool,
    hyperlink_editor_dirty: bool,
    hyperlink_options: crate::ui::window::hyperlink_dialog::HyperlinkOptions,
}


/// The 3D mouse: its preferences and the navigation it is driving.
pub(crate) struct SpaceMouseState {
    spacemouse_paused: bool,
    spacemouse_focused: bool,
    spacemouse_details: bool,
    spacemouse_was_moving: bool,
    spacemouse_pivot: Option<(crate::input::spacemouse::Target, glam::DVec3)>,
    spacemouse_selection: navigation::SelectionCache,
    spacemouse: crate::input::spacemouse::Service,
}


/// The quad menu: when it opens, its panels, recent picks and dwell.
pub(crate) struct QuadMenu {
    /// The panels the open quad currently shows — the pure model built by
    /// `quad_panels_for_target` when the quad opened. Cleared on close.
    pub quad_panels: Vec<crate::ui::popup::quad_menu::QuadPanel>,
    /// When the qualifying hover dwell began while the quad is closed
    /// (`None` = not dwelling). The settled rollover pick arms and reads it.
    pub quad_hover_since: Option<std::time::Instant>,
    /// The last settled-rollover pick the quad's hover dwell ran: its
    /// cursor point, the move sequence that had armed the dwell, and the
    /// cheap scene tokens the pick reads. While the quad dwell is counting
    /// and none of these changed, the dwell tick skips the O(N) pick and
    /// only re-arms itself (docs/quad-menu.md §3.4).
    pub(crate) quad_dwell_pick: Option<QuadDwellPick>,
    /// Per-entity-type-key most-recently-used commands launched *from the
    /// quad* (and the global list for the No Selection quad). One shared
    /// instance for every tab — the memory follows the user, not the file.
    pub quad_mru: crate::ui::popup::quad_menu::QuadMru,
    /// Target classification captured when the quad last opened. The pick
    /// routes hover-vs-selection dispatch semantics against it, so movement
    /// of the live hover highlight between open and pick cannot change what
    /// a pick does.
    quad_open_target: Option<crate::ui::popup::quad_menu::QuadTarget>,
}


/// Pointer state of the palette docks: drags, hovers, peeks, menus and grips.
pub(crate) struct DockInteraction {
    /// Pallet revealed although it auto-hides (its edge's group, or its
    /// floating frame): hovered, being dragged, or just opened. Cleared when
    /// the pointer leaves.
    pub(crate) dock_peek: Option<crate::ui::dock::PanelId>,
    /// Reveal or hide waiting out the hover delay, with the generation its
    /// timer carries; any newer hover supersedes it.
    pub(crate) dock_hover_pending: Option<crate::ui::dock::HoverPending>,
    pub(crate) dock_hover_gen: u64,
    /// What the pointer is dragging in the dock (pallet, group, width,
    /// splitter, floating size, Layer Manager column).
    pub(crate) dock_drag: Option<crate::ui::dock::DockDrag>,
    /// Pallet whose strip icon (or floating frame) the pointer is over.
    pub(crate) dock_icon_hover: Option<crate::ui::dock::PanelId>,
    /// Last pointer position during a dock drag.
    pub(crate) dock_drag_last: Option<iced::Point>,
    /// The edge a press on the icon of its shown group folds, if the press
    /// ends as a plain click.
    pub(crate) dock_fold_on_release: Option<crate::app::config::DockSide>,
    /// The window `dock_drag_last` is in (`None`: the main window).
    pub(crate) dock_drag_window: Option<iced::window::Id>,
    /// Docked panel whose title bar the pointer is over (shows pin / close).
    pub(crate) dock_title_hover: Option<crate::ui::dock::PanelId>,
    /// Edge whose icon-strip pallet menu (+) is open.
    pub(crate) dock_edge_menu: Option<crate::app::config::DockSide>,
    /// Where a right-click opened that menu; `None` opens it at the + button.
    pub(crate) dock_edge_menu_y: Option<f32>,
    /// Last pointer height over an icon strip.
    pub(crate) dock_strip_pointer_y: f32,
    /// How far each icon strip (left, right) is scrolled.
    pub(crate) dock_strip_scroll: (f32, f32),
    /// Floating pallet whose title-bar right-click menu is open.
    pub(crate) dock_float_menu: Option<crate::ui::dock::PanelId>,
    /// Desktop: the pallet window whose title-bar menu is open.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) dock_window_menu: Option<window::Id>,
    /// Desktop: the dock workspace's top-left corner in the main window
    /// (logical), asked for when a pallet window's drag begins.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) dock_workspace_origin: Option<iced::Point>,
    /// Desktop: the dock layout from before a pallet was torn out of the
    /// main window into a window of its own mid-drag; Esc puts it back.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) dock_tear_undo: Option<Box<crate::ui::dock::DockState>>,
    /// Desktop: pointer position where a pallet window's title bar was pressed
    /// on Wayland, used to enforce the drag threshold before starting a drag.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) wayland_drag_origin: Option<(window::Id, iced::Point)>,
    /// Pointer position over a floating title bar (bar-local), and where
    /// its open menu was asked for.
    pub(crate) dock_float_pointer: iced::Point,
    pub(crate) dock_float_menu_at: iced::Point,
    /// Group whose edge band (group grip) the pointer is over.
    pub(crate) dock_grip_hover: Option<(crate::app::config::DockSide, usize)>,
    /// The group grip that has been hovered long enough to light.
    pub(crate) dock_grip_lit: Option<(crate::app::config::DockSide, usize)>,
    /// Counts grip hovers, so only the latest hover's timer lights a grip.
    pub(crate) dock_grip_gen: u32,
    /// General edge-stack dock layout for the side panels.
    pub(crate) dock: crate::ui::dock::DockState,
}


/// The plugin host: loaded plugins, their tools, panels, grips and frames,
/// and the plugin manager's registry, installs and readmes.
pub(crate) struct PluginHost {
    /// Set while a plugin request drives commands (`run_command`,
    /// `constraint_create`): their edits join the plugin's open `push_undo`
    /// scope, which the message boundary after the request closes.
    pub(crate) plugin_request_active: bool,
    /// Plugin-declared custom grip the cursor hovers (API v11); drives the
    /// same hover highlight overlay the built-in grip hover uses.
    #[cfg(not(target_arch = "wasm32"))]
    plugin_grip_hover: Option<crate::plugin::grip_points::PluginGripHover>,
    /// Delivery bookkeeping for the active custom-grip drag (API v12):
    /// every out-of-process phase is issued without waiting and collected
    /// at pump ticks — the UI loop never blocks on plugin answers.
    #[cfg(not(target_arch = "wasm32"))]
    plugin_grip_deliveries: crate::plugin::grip_points::PluginGripDeliveries,
    /// A timed grip pump pass is already on its way.
    #[cfg(not(target_arch = "wasm32"))]
    plugin_grip_pump_armed: bool,
    /// The visual-only live-geometry phase of the active custom-grip drag
    /// (API v12): stashed originals of the entities the plugin's move
    /// answers are swapping in; restored byte-identically before the settle
    /// (and on cancel), never a history step of their own.
    #[cfg(not(target_arch = "wasm32"))]
    plugin_grip_live_originals: Vec<(document::Handle, document::EntityType)>,
    /// The descriptor-backed grip drag's host state (API v14, additive):
    /// Some while a drag re-derives its Begin answer's live design per
    /// coalesced cursor move. Data-only; the machinery lives in the
    /// native-only drag lifecycle (`update/plugin_grips.rs`). Configured
    /// out on wasm together with the machinery: the type names the host
    /// module's wire types, which the wasm build does not compile.
    #[cfg(not(target_arch = "wasm32"))]
    plugin_grip_descriptor_drag: Option<crate::plugin::grip_points::DescriptorGripDrag>,
    /// The grip-settle watchdog floor: [`SETTLE_WATCHDOG`] in production;
    /// tests lower it to exercise the strike ledger with millisecond
    /// budgets instead of real seconds.
    #[cfg(not(target_arch = "wasm32"))]
    plugin_grip_settle_watchdog: std::time::Duration,
    /// The grip-settle strike ledger: plugin -> the missed-delivery times.
    /// Three misses inside the strike window tear the connection down (the
    /// plugin is genuinely wedged under a live pump); a settle landing in
    /// time clears the entry (one recovered settle resets the count).
    #[cfg(not(target_arch = "wasm32"))]
    plugin_grip_settle_strikes: rustc_hash::FxHashMap<String, Vec<std::time::Instant>>,
    /// State backing an active declarative plugin modal dialog.
    pub(crate) plugin_dialog_state: Option<crate::ui::window::plugin_dialog::PluginDialogState>,
    /// Last plugin list-box row click (control key, row, time): a second
    /// click on the same row within 400 ms is a double click.
    pub(crate) last_list_click: Option<(String, usize, std::time::Instant)>,
    /// Numeric mapping for PanelId::Plugin(u32).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) plugin_panel_ids: std::collections::HashMap<String, u32>,
    pub(crate) plugin_panel_by_num: std::collections::HashMap<u32, String>,
    /// AI tools each loaded plugin offers (API v25), read when the Plugin
    /// Manager opens or a client reads `plugins`.
    #[cfg(not(target_arch = "wasm32"))]
    plugin_tools: rustc_hash::FxHashMap<String, Vec<ocs_plugin_api::host::PluginTool>>,
    /// Startup load failures keyed by plugin id. The Plugin Manager uses these
    /// to distinguish an installed-but-failed package from one awaiting restart.
    plugin_load_errors: rustc_hash::FxHashMap<String, String>,
    /// Summary when `plugin.lock.json` cannot be parsed or read, surfaced in the Plugin Manager.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    plugin_lockfile_error: Option<String>,
    /// The UI language changed since the loaded plugins started: they are
    /// started again once none of them is in a command or dialog.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    plugin_restart_pending: bool,
    /// Curated plugin registry fetched from the OpenCADStudio repo.
    plugin_registry: Vec<crate::plugin::external::RegistryEntry>,
    /// True while the curated registry request is in flight.
    plugin_registry_loading: bool,
    /// Last curated-registry request error. Kept separate from general
    /// marketplace status so the UI can show a friendly retry card and retain
    /// copyable technical details.
    plugin_registry_error: Option<String>,
    /// Whether the registry error card exposes its raw diagnostic text.
    plugin_registry_error_details_open: bool,
    /// Add-repository text field in the Plugin Manager.
    plugin_repo_input: String,
    /// Live filter for installed and available plugin cards.
    plugin_search_input: String,
    /// Up and Down in the Plugin Manager's catalog.
    plugin_list_keys: crate::ui::list_keys::ListKeys,
    /// Parsed GitHub README content or the last fetch error, cached per repo.
    plugin_readmes: rustc_hash::FxHashMap<String, Result<iced::widget::markdown::Content, String>>,
    /// README requests in flight, used to render a deterministic loading state.
    plugin_readme_loading: rustc_hash::FxHashSet<String>,
    /// Repositories whose release list is being fetched.
    plugin_releases_loading: rustc_hash::FxHashSet<String>,
    /// Repositories of the add-ons this host refused at startup for their wire
    /// schema, until their releases are in: a matching one is installed.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    plugin_updates_due: rustc_hash::FxHashSet<String>,
    /// Repositories whose install or update is downloading.
    plugin_installing: rustc_hash::FxHashSet<String>,
    /// Repositories installed in this session and waiting for a restart:
    /// `true` for a fresh install, `false` for an update.
    plugin_installed_now: rustc_hash::FxHashMap<String, bool>,
    /// A plugin command waiting for the window to draw before it runs.
    pub(super) plugin_frame: Option<plugin_frame::PluginFrame>,
    /// The waiting command's frame was drawn: it passes the next check.
    pub(super) plugin_frame_drawn: bool,
    /// The window let a plugin command wait in vain (minimized, covered) and
    /// has drawn nothing since: there is no frame to wait for.
    pub(super) plugin_frame_stalled: bool,
    /// Commands run to the end where they are (`drive_headless_task`): a
    /// plugin command among them cannot wait for a frame (#3650).
    pub(super) plugin_frame_pass: bool,
    /// A plugin command running beside the window (#3650, step 2).
    pub(crate) plugin_run: Option<plugin_run::PluginRun>,
    /// The plugins that were asked for their title blocks.
    #[cfg(not(target_arch = "wasm32"))]
    sheet_questions: plugin_host::sheet_setup::Questions,
    /// The running plugin command's requests are being served: commands
    /// they run are not refused.
    pub(super) plugin_serving: bool,
    /// Queued `SolidOperation::EmbedPicture` reads to spawn on worker threads
    /// at the end of the current update/dispatch pass.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) pending_embed_pictures: Vec<PendingPluginEmbedPicture>,
    /// Reader/decoder for `SolidOperation::EmbedPicture`; overridable in tests.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) embed_picture_reader: fn(&str) -> Result<crate::io::ole_embed::EmbeddedImage, String>,
    /// The active tab and command plugins were last told of, so a message
    /// and a control request that both see a change tell it once (#4659).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) published_command: Option<(u64, Option<String>)>,
    /// The last command dispatched (tab, verb) since plugins were last told.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) dispatched_command: Option<(u64, String)>,
}

/// Queued `SolidOperation::EmbedPicture` read waiting to be spawned on a worker.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub(super) struct PendingPluginEmbedPicture {
    pub(super) tab_id: u64,
    pub(super) generation: u64,
    pub(super) handle: document::Handle,
    pub(super) path: String,
    pub(super) origin: [f64; 3],
    pub(super) width: f64,
    pub(super) placeholder_upper_left: document::types::Vector3,
    pub(super) placeholder_lower_right: document::types::Vector3,
}


/// The list of open drawings shown when the application quits
/// (`crate::ui::window::close_drawings`). Every drawing with changes starts
/// ticked; Apply saves the ticked ones one after the other and drops the
/// changes of the rest, then quits.
#[derive(Debug, Clone, Default)]
pub(super) struct QuitList {
    /// Drawings saved during this quit flow (kept visible as "Saved" while
    /// remaining drawings finish or if a later save fails).
    pub(super) saved: std::collections::HashSet<u64>,
    /// Drawings the user unticked: Apply drops their changes.
    pub(super) unticked: std::collections::HashSet<u64>,
    /// Apply is running.
    pub(super) applying: bool,
    /// The drawing whose save Apply started last.
    pub(super) current: Option<u64>,
    /// Drawings whose save did not go through during Apply.
    pub(super) failed: std::collections::HashSet<u64>,
}

/// What triggered the "unsaved changes" dialog.
#[derive(Debug, Clone)]
pub(super) enum PendingClose {
    /// User tried to close the tab with this document id. Ids stay valid
    /// while the dialog is open; a vector index would go stale the moment
    /// another tab closes and Discard would remove the wrong tab.
    Tab(u64),
    /// User tried to quit the application.
    Quit,
}

#[derive(Debug, Clone)]
#[cfg(not(target_arch = "wasm32"))]
pub(super) struct PendingNativeThumbnailSave {
    tab_id: u64,
    path: PathBuf,
    version: document::DxfVersion,
    purpose: SavePurpose,
    continuation: SaveContinuation,
    set_current_path: bool,
    check_external_change: bool,
    /// The user already chose "Save anyway" for this save's conversion loss.
    allow_conversion_loss: bool,
}

/// A save waiting on the conversion-loss modal; "Save anyway" replays it.
#[derive(Debug, Clone)]
pub(super) enum PendingConversionSave {
    #[cfg(target_arch = "wasm32")]
    WebSaveAll { tab_id: u64 },
    #[cfg(not(target_arch = "wasm32"))]
    Native(PendingNativeThumbnailSave),
    #[cfg(target_arch = "wasm32")]
    Web {
        tab_id: u64,
        filename: String,
        ext: String,
        version: document::DxfVersion,
    },
}

impl PendingConversionSave {
    /// The name of the converter the held-back save writes with.
    pub(super) fn format_name(&self) -> String {
        let (ext, version) = match self {
            #[cfg(target_arch = "wasm32")]
            Self::WebSaveAll { .. } => ("ifccad".to_string(), document::DxfVersion::AC1032),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Native(save) => (
                save.path
                    .extension()
                    .map(|ext| ext.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                save.version,
            ),
            #[cfg(target_arch = "wasm32")]
            Self::Web { ext, version, .. } => (ext.clone(), *version),
        };
        // A DWG/DXF loss depends on the target version, so name it too.
        ocs_save::external_format(&ext)
            .map(|format| ocs_save::external_format_label(format).to_string())
            .unwrap_or_else(|| {
                crate::io::format_for_version(version, ext.eq_ignore_ascii_case("dxf"))
            })
    }
}

#[derive(Debug, Clone)]
#[cfg(target_arch = "wasm32")]
pub(super) struct PendingWebThumbnailSave {
    tab_id: u64,
    filename: String,
    ext: String,
    version: document::DxfVersion,
    bounds: iced::Rectangle,
}

/// Extraction tables found outdated by a DXEVAL event.
#[derive(Debug, Clone)]
pub(crate) struct ExtractionPrompt {
    pub tables: Vec<crate::app::annotation_data::OutdatedExtraction>,
    /// How many there were, for the window's counter.
    pub count: usize,
    pub resume: Option<Message>,
}

#[derive(Debug, Clone)]
#[cfg(not(target_arch = "wasm32"))]
pub(super) struct PendingSaveFailure {
    tab_id: u64,
    path: PathBuf,
    version: document::DxfVersion,
    purpose: SavePurpose,
    continuation: SaveContinuation,
    set_current_path: bool,
    error: String,
    /// The file or its lock is held by someone else, not refused by the disk.
    in_use: bool,
}

#[derive(Debug, Clone)]
#[cfg(not(target_arch = "wasm32"))]
pub(super) struct PendingExternalChange {
    tab_id: u64,
    path: PathBuf,
    version: document::DxfVersion,
    purpose: SavePurpose,
    continuation: SaveContinuation,
    set_current_path: bool,
}

pub use crate::scene::clipboard::*;

pub use crate::ui::message::*;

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

    pub(crate) fn new() -> Self {
        commands::publish_runnable();
        crate::ui::runnable::publish_registered(&[]);
        // Surface records are built by the surface engine, not the codec.
        crate::entities::civil::use_surface_engine();
        crate::sys::startup_times::mark("App::new: begin");
        let (config, config_notice) = config::AppConfig::load();
        crate::sys::startup_times::mark("App::new: config loaded");
        if let Err(error) = crate::i18n::set_language(config.settings.language) {
            eprintln!("Unable to apply saved UI language: {error}");
        }
        // Boot with only the Welcome/Start tab. The user creates drawings
        // explicitly (File → New); we never auto-spawn Drawing1.
        let start_tab = DocumentTab::new_start();
        let mut app = Self {
            lifecycle: Lifecycle {
                headless: false,
                read_only: false,
                update_notice_version: None,
                update_notice_body: None,
                update_notice_asset: None,
                update_notice_wait: false,
                update_progress: None,
                update_status: None,
                exit_requested: false,
                layout_not_saved_told: false,
                ribbon_hidden_synced: None,
                #[cfg(not(target_arch = "wasm32"))]
                terminating: false,
                #[cfg(not(target_arch = "wasm32"))]
                caught_panics: 0,
                failed_views: Default::default(),
                start: Instant::now(),
                last_saved_config: None,
            },
            extraction: ExtractionState {
                extraction_outdated: None,
                extraction_checked: false,
            },
            menus: MenuEditing {
                context_menu_custom: Default::default(),
                object_menus: Vec::new(),
                menu_bar_open: None,
            },
            interaction_index: InteractionIndexState {
                active_interaction_index: None,
                waiting_hover_since: None,
                layer_pick: None,
                queued_interaction_indices: std::collections::VecDeque::new(),
            },
            gpu: GpuState {
                gpu_status: crate::scene::pipeline::GpuStatus::Unknown,
                gpu_status_generation: 0,
                #[cfg(not(target_arch = "wasm32"))]
                graphics_prefs: crate::gpu_backend::load_prefs(),
            },
            colors: ColorPickerState {
                color_picker: None,
                color_books: Default::default(),
                color_books_read: false,
                color_picker_window: None,
            },
            style_dialogs: Box::new(StyleDialogs {
                mlstyle_selected: "Standard".to_string(),
                mlstyle_tab: 0,
                mlstyle_compare: String::new(),
                // MLeaderStyle dialog
                mleaderstyle_selected: "Standard".to_string(),
                mls: Default::default(),
                // DimStyle dialog
                dimstyle_selected: "Standard".to_string(),
                dsd: Default::default(),
            }),
            sheet_sets: Box::new(SheetSets {
                sheet_set: Default::default(),
                sheet_set_pending_layout: None,
                sheet_set_import_parent: None,
                #[cfg(not(target_arch = "wasm32"))]
                sheet_publish: None,
            }),
            palettes: Box::new(Palettes {
                points_menu: Default::default(),
                traverse: Default::default(),
                parcel_layout: Default::default(),
                traverse_docs: Default::default(),
                traverse_owner: None,
                traverse_settings: None,
                traverse_notice: None,
                traverse_adjust: None,
                traverse_adjust_last: None,
                traverse_float_at: None,
                traverse_labels_wpp: 0.0,
                traverse_labels_target: None,
                traverse_adjust_settings: None,
                graphic_attributes: Default::default(),
                authoring_palette_tab: Default::default(),
                pc_manager: Default::default(),
                count_palette: Default::default(),
                geometry_cleanup: Default::default(),
                quick_profile: Default::default(),
                cloud_align: Default::default(),
                cloud_adjust: Default::default(),
                cloud_compare: Default::default(),
                cloud_weed: Default::default(),
                surface_explorer: Default::default(),
                surface_facts: Default::default(),
                named_selections: Default::default(),
                keynotes: Default::default(),
                bricscad_visibility: Default::default(),
                files_palette: Default::default(),
                quick_calc: Default::default(),
                assistant: Default::default(),
                cal_context: calc::CalcContext::default(),
            }),
            dyn_ui: DynInputUi {
                dyn_user_reshaped: false,
                dyn_coord_absolute: false,
                dyn_coord_wcs: false,
                dyn_at_typed: false,
                dyn_at_first: false,
            },
            point_input: PointInput {
                pre_cmd_tangent: None,
                last_pick: None,
                last_pick_groups: 0,
                last_entered_point: None,
                last_point_drawing: (0, 0),
                typed_window_corner: None,
                last_point: None,
                vp_snap_frame: None,
                accepted_snaps: Vec::new(),
                cont_anchor: None,
                drag_move: None,
                drag_right: false,
                drop: None,
                last_vp_click_time: None,
                last_vp_click_pos: None,
                layout_click: None,
            },
            keys: KeyState {
                alt_down: false,
                shift_down: false,
                ctrl_down: false,
                held_override: None,
                axis_lock_dir: None,
                angle_override: None,
            },
            save_warnings: SaveWarnings {
                aec_drop_acknowledged: false,
                aec_drop_count: 0,
                conversion_losses: Vec::new(),
                conversion_loss_allowed: false,
            },
            dialogs: Box::new(DialogStates {
                drawing_units: None,
                rename_dialog: None,
                design_center: None,
                drawing_properties: None,
                geographic_location: None,
                parts_list: None,
                plan_sheets: None,
                review_note: None,
                view_templates: None,
                review_note_card_folded: None,
                purge_dialog: None,
                purge_only: None,
                select_similar_settings: None,
                visual_styles_crease: None,
                pc_section: None,
                view_background: None,
                image_adjust: None,
                refedit_dialog: None,
                dim_inspect_dialog: None,
                surface_dialogs: Default::default(),
                parcel_dialogs: Default::default(),
                feature_line_dialogs: Default::default(),
                grading_dialogs: Default::default(),
                underlay_layers: None,
                import_dialogs: Default::default(),
                wblock: None,
                geometric_tolerance: None,
                tool_form: None,
                total_length: Default::default(),
                picked_areas: Default::default(),
                measure_list: Default::default(),
                block_search: Default::default(),
                standards: Default::default(),
                #[cfg(not(target_arch = "wasm32"))]
                dwg_convert: Default::default(),
                txt2mtxt_dialog: None,
                matchprop_dialog: None,
                qselect: None,
                filter_dialog: None,
                qselect_settings: None,
                qselect_live: None,
                qselect_input_pending: false,
                find_replace: FindReplaceState::default(),
                overkill_dialog: None,
                array_classic: None,
                conform_surface_dialog: None,
                composite_surface_dialog: None,
                surface_elevations_dialog: None,
                shrink_wrap_dialog: None,
                surface_offset_dialog: None,
                cutfill_map_dialog: None,
                change_elevation_dialog: None,
                change_elevation_job: None,
                corridor_properties_dialog: None,
                corridor_section_dialog: None,
                section_volumes_dialog: None,
                section_volumes_job: None,
                section_sheets_dialog: None,
                section_sheets_job: None,
                pointcloud_classify: Default::default(),
                stockpile_volume: Default::default(),
                conform_string_dialog: None,
                extend_grade_dialog: None,
                extend_grade_worked: None,
                alignment_report_dialog: None,
                conform_drainage_dialog: None,
                mc_export_dialog: None,
                conform_point_dialog: None,
            }),
            attribute_dialogs: Box::new(AttributeDialogs {
                attdef_dialog: None,
                insert_attr_dialog: None,
                attman: None,
                attdef_edit: None,
            }),
            field_dialogs: Box::new(FieldDialogs {
                field_dialog: None,
                field_formula_parent: None,
                field_number_format: Default::default(),
            }),
            render_menu: RenderModeMenu {
                render_bar_w: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
                render_mode_menu_open: false,
                render_mode_preview: None,
            },
            ucs_icon_ui: UcsIconUi {
                ucs_icon_hover: false,
                ucs_icon_selected: false,
                ucs_grip_drag: None,
            },
            constraint_ui: ConstraintUi {
                constraint_form_annotational: false,
                dim_constraint_last: "Aligned",
                geom_constraint_last: "Coincident",
                constraint_glyph_tooltip: None,
            },
            windows: AppWindows {
                main_maximized: true,
                main_free: None,
                title_bar_pressed: false,
                keyboard_tool: None,
                opening_tool: None,
                keyboard_panel: None,
                #[cfg(not(target_arch = "wasm32"))]
                os_windows: Vec::new(),
                #[cfg(not(target_arch = "wasm32"))]
                detached_tabs: std::collections::HashMap::new(),
                #[cfg(not(target_arch = "wasm32"))]
                main_window_tab_id: None,
                #[cfg(not(target_arch = "wasm32"))]
                tab_bar_drop_hover: None,
                #[cfg(not(target_arch = "wasm32"))]
                wayland_active_drag_tab: None,
                #[cfg(not(target_arch = "wasm32"))]
                focused_window: None,
                #[cfg(not(target_arch = "wasm32"))]
                main_window_at: None,
                #[cfg(not(target_arch = "wasm32"))]
                pointer_feed: None,
                main_window: None,
                #[cfg(not(target_arch = "wasm32"))]
                file_drop_hover_window: None,
                #[cfg(not(target_arch = "wasm32"))]
                wayland_toplevel_drag: false,
            },
            start_feeds: StartFeeds {
                patrons: Vec::new(),
                videos: Vec::new(),
                video_thumbs: std::collections::HashMap::new(),
                videos_loading: false,
                discussions: Vec::new(),
                discussions_loading: false,
            },
            doc_tabs_ui: DocTabsUi {
                hovered_doc_tab: None,
                doc_tab_menu: false,
                doc_tab_layouts: None,
                doc_tab_hover_gen: 0,
                file_tabs_above_docks: false,
                file_tabs_above_ribbon: false,
            },
            file_jobs: Box::new(FileJobs {
                opening: None,
                #[cfg(not(target_arch = "wasm32"))]
                recover: None,
                open_job_serial: 0,
                recovery_report: None,
                recovery_copies: Vec::new(),
                recovery_drawings: Vec::new(),
                #[cfg(not(target_arch = "wasm32"))]
                active_save_jobs: std::collections::HashMap::new(),
                #[cfg(not(target_arch = "wasm32"))]
                autosave_jobs: std::collections::HashSet::new(),
                #[cfg(not(target_arch = "wasm32"))]
                saves_after_autosave: std::collections::HashMap::new(),
                #[cfg(not(target_arch = "wasm32"))]
                close_when_saved: std::collections::HashSet::new(),
                #[cfg(not(target_arch = "wasm32"))]
                quit_when_saved: false,
                import_window_read: 0,
                pending_image_reads: 0,
                #[cfg(not(target_arch = "wasm32"))]
                deferred_meshes: Vec::new(),
                drawing_views: Vec::new(),
            }),
            theme: ThemeState {
                default_bg_color: None,
                default_paper_bg_color: None,
                // Color scheme (default: Oxocarbon)
                active_theme: Theme::Oxocarbon,
                ui_theme: config::UiThemeConfig::default(),
                theme_color_inputs: config::UiThemePalette::default().hex_values(),
                model_space: config::ModelSpaceThemeConfig::default(),
                model_bg_input: String::new(),
                paper_bg_input: String::new(),
                desk_bg_input: String::new(),
                saved_custom_palette: None,
            },
            scripts: ScriptRunner {
                script_queue: std::collections::VecDeque::new(),
                script_running: false,
                script_paused: false,
                waits_for_user: false,
                user_runs: Vec::new(),
                escape_keeps_rows: false,
                note_rows: false,
                recording: None,
            },
            server_prompt: Default::default(),
            missing_fonts_ui: MissingFontsUi {
                font_source_input: String::new(),
                missing_fonts: None,
                missing_fonts_path: None,
                missing_fonts_downloading: false,
                missing_fonts_silence: false,
                suppressed_missing_fonts: rustc_hash::FxHashSet::default(),
            },
            plot_style_panel: PlotStylePanel {
                plotstyle_parent_plot_geometry: None,
                // Plot style
                active_plot_style: crate::io::plot_style::PlotStyleTable::load_named(
                    crate::io::plot_style::DEFAULT_PLOT_STYLE,
                )
                .or_else(|_| {
                    crate::io::plot_style::PlotStyleTable::builtin(
                        crate::io::plot_style::DEFAULT_PLOT_STYLE,
                    )
                })
                .ok(),
                plotstyle_panel_baseline: None,
                plotstyle_panel_aci: 1,
                plotstyle_keys_active: false,
                plotstyle_list_view: None,
                plotstyle_panel_named: None,
                ps_new_style_buf: String::new(),
                ps_color_buf: String::new(),
                ps_lineweight_buf: "255".to_string(),
                ps_screening_buf: "100".to_string(),
            },
            copied: ClipboardState {
                clipboard: Vec::new(),
                oops_cache: Vec::new(),
                clipboard_base: glam::DVec3::ZERO,
                clipboard_ucs: None,
                clipboard_deps: ClipboardDeps::default(),
                clipboard_source_tab: None,
                system_clipboard_hash: None,
                own_copy: Default::default(),
                table_cells: None,
            },
            plugin_ui: PluginUi {
                suppress_plugin_dispatch: false,
                panel_widget_ui: std::collections::BTreeMap::new(),
                panel_table_ui: std::collections::BTreeMap::new(),
                disabled_plugins: rustc_hash::FxHashSet::default(),
                #[cfg(not(target_arch = "wasm32"))]
                selection_properties: std::collections::BTreeMap::new(),
                #[cfg(not(target_arch = "wasm32"))]
                last_plugin_selection: None,
                #[cfg(not(target_arch = "wasm32"))]
                last_plugin_document: None,
                #[cfg(not(target_arch = "wasm32"))]
                settling: false,
                #[cfg(not(target_arch = "wasm32"))]
                last_plugin_tab_in_front: None,
                #[cfg(not(target_arch = "wasm32"))]
                last_plugin_layers: None,
                #[cfg(not(target_arch = "wasm32"))]
                plugin_panels_on_screen: std::collections::BTreeSet::new(),
                external_plugins: Vec::new(),
                loaded_plugin_ids: rustc_hash::FxHashSet::default(),
                repo_release_tags: rustc_hash::FxHashMap::default(),
                repo_selected_tag: rustc_hash::FxHashMap::default(),
                selected_plugin_repo: None,
                marketplace_status: String::new(),
            },
            pointer_pulses: PointerPulses {
                hover_move_seq: 0,
                hover_dwell: None,
                hover_pick_due: iced::time::Instant::now(),
                move_owed: None,
                box_preview_pending: None,
                properties_refresh_pending: None,
                box_preview_due: None,
                box_preview_cache: None,
                move_pass_due: None,
                move_withheld: 0,
            },
            otrack: ObjectTracking {
                otrack_active: None,
                otrack_cross: None,
                otrack_kind: None,
            },
            drafting_settings: DraftingSettingsUi {
                drafting_settings_state: None,
                drafting_settings_saved: None,
                drafting_settings_close_confirm: false,
                rect_suppressed_ortho: false,
                ortho_mode: false,
                spacing: crate::scene::ViewSpacing::default(),
                dynamic_ucs_restore: None,
            },
            status_ui: StatusUi {
                polar_popup_open: false,
                polar_custom_input: String::new(),
                viewport_scale_input: String::new(),
                statusbar_menu_open: false,
                units_popup_open: false,
                isolate_popup_open: false,
                status_menu_tooltip_hidden: false,
                statusbar_config: crate::ui::statusbar::statusbar_config::StatusBarConfig::default(),
                cycle_point: None,
                cycle_hits: Vec::new(),
                cycle_vertices: Vec::new(),
                cycle_parts: Vec::new(),
                cycle_vertices_at: (0, 0),
                perf_hud: false,
                modemacro: String::new(),
            },
            start_page: StartPageUi {
                start_section: StartSection::default(),
                start_action_w: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
                start_templates: None,
                calendar_dismissed: None,
            },
            web: WebState {
                #[cfg(target_arch = "wasm32")]
                web_autosave_in_flight: false,
                #[cfg(target_arch = "wasm32")]
                web_autosave_warned: false,
                #[cfg(target_arch = "wasm32")]
                web_autosave_pending: Vec::new(),
                #[cfg(target_arch = "wasm32")]
                web_autosave_restore_all_remaining: 0,
                #[cfg(target_arch = "wasm32")]
                web_session_focus_pending: false,
                #[cfg(target_arch = "wasm32")]
                web_session: None,
                #[cfg(target_arch = "wasm32")]
                web_autosave_consumed: None,
                #[cfg(target_arch = "wasm32")]
                web_autosave_clear_after: Vec::new(),
            },
            point_ui: PointUi {
                point_cloud_attach: None,
                point_cloud_prompt_read: None,
                held_clouds: Default::default(),
                point_cloud_color_map: None,
                point_tools: Default::default(),
                point_name: Default::default(),
                point_size_buf: String::new(),
                point_style_tab_id: None,
                point_mode_buf: None,
                point_style_keys_active: false,
                point_size_relative: true,
            },
            command_line_ui: CommandLineUi {
                command_history_resizing: false,
                command_history_drag_last: None,
                command_line_moving: false,
                command_line_width_resizing: false,
                command_text_color_input: String::new(),
                command_mtext_input: false,
                history_content: iced::widget::text_editor::Content::new(),
                recent_contents: Vec::new(),
                lit_history_object: None,
            },
            mtext_ui: MtextUi {
                mtext_dialog: None,
                mtext_find_prefs: None,
                mtext_click_time: None,
                mtext_click_off: 0,
                mtext_click_count: 0,
                mtext_clipboard: None,
            },
            block_dialogs: Box::new(BlockDialogs {
                block_picker_dismissed: false,
                block_definition: None,
                block_definition_open_editor: None,
                block_edit_picker: None,
                block_save_as: None,
                block_visibility: None,
                block_lookup: None,
                block_properties_table: None,
                block_visibility_mode: false,
                block_editor_settings: None,
                block_cycle_order: None,
                block_dependency_cache: std::cell::RefCell::new(None),
                #[cfg(not(target_arch = "wasm32"))]
                block_usage_last_persist: None,
                block_palette: Default::default(),
                visibility_popup: None,
                library_read_ticket: 0,
                external_block_read_ticket: 0,
            }),
            panels_shown: PanelsShown {
                show_grid: false,
                show_properties: true,
                show_layers: false,
                show_graphic_attributes: false,
                show_command_history: false,
                show_block_palette: false,
                show_tool_palettes: false,
                show_authoring_palettes: false,
                show_parameters_manager: false,
                show_node_graph: false,
                show_external_references: false,
                show_browser: false,
                show_file_tabs: true,
                show_layout_tabs: true,
                layout_tabs_one_row: false,
                show_table_cell_panel: false,
            },
            pending: Box::new(PendingWork {
                pending_setvar: None,
                massprop_report: Default::default(),
                #[cfg(not(target_arch = "wasm32"))]
                pending_plugin_grips_rearm: Default::default(),
                pending_click_snap: None,
                #[cfg(not(target_arch = "wasm32"))]
                pending_native_thumbnail_save: None,
                #[cfg(target_arch = "wasm32")]
                pending_web_thumbnail_save: None,
                pending_startup_modals: std::collections::VecDeque::new(),
                pending_conversion_save: None,
                pending_ifccad_alpha_save: None,
                pending_plugin_approvals: Vec::new(),
                pending_command_editor_text: None,
                pending_opens: std::collections::VecDeque::new(),
                pending_startup_script_lines: Vec::new(),
                pending_close: None,
                quit_list: QuitList::default(),
                pending_tab_closes: std::collections::VecDeque::new(),
                pending_block_close: None,
                #[cfg(not(target_arch = "wasm32"))]
                pending_save_leases: std::collections::HashMap::new(),
                #[cfg(not(target_arch = "wasm32"))]
                pending_save_failure: None,
                #[cfg(not(target_arch = "wasm32"))]
                pending_external_change: None,
                chspace_pending: None,
                alignspace_pending: None,
                isolines_awaiting_regen: false,
                awaiting_vports: false,
            }),
            data_links: Box::new(DataLinks {
                data_link_cell_target: false,
                data_link_manager: Default::default(),
                data_link_parent_table: false,
                data_extraction: Default::default(),
            }),
            alias_editor: AliasEditor::default(),
            table_style_manager: TableStyleManager {
                tablestyle_parent_table: false,
                tablestyle_in_use_only: false,
                // TableStyle dialog
                tablestyle_selected: "Standard".to_string(),
                tablestyle_tab: 0,
                tablestyle_compare: String::new(),
            },
            mline_style_dialog: MlineStyleDialog {
                mln_description: String::new(),
                mln_start_angle: "90".to_string(),
                mln_end_angle: "90".to_string(),
                mln_fill_color: "256".to_string(),
                mln_elements: Vec::new(),
            },
            save_dialog: SaveDialogState {
                preview: Default::default(),
                cad_version: "2018".into(),
                #[cfg(target_arch = "wasm32")]
                save_plain_reuse_fs_handle: false,
                #[cfg(not(target_arch = "wasm32"))]
                save_job_serial: 0,
                save_dialog_format: crate::io::DEFAULT_SAVE_FORMAT.to_string(),
                ifccad_storage: ocs_save::NEW_IFCCAD_STORAGE,
                #[cfg(target_arch = "wasm32")]
                pending_storage: Default::default(),
                save_dialog_filename: "drawing.dwg".to_string(),
                save_dialog_for_unsaved: false,
            },
            tool_ui: ToolWindowUi {
                tool_palettes: Default::default(),
                tool_windows: Vec::new(),
                tool_focus: None,
                #[cfg(not(target_arch = "wasm32"))]
                tool_window_to_raise: None,
                tool_drag: None,
            },
            auto_constrain: AutoConstrainDialog {
                auto_constrain_saved: None,
                auto_constrain_selected_row: 0,
                auto_constrain_distance_input: "0.05".to_string(),
                auto_constrain_angle_input: "1".to_string(),
            },
            hatch_ui: HatchUi {
                hatch_drafts: Default::default(),
                hatch_prefs: Default::default(),
                hatch_dash_start: false,
                hatch_panel_shown: false,
                hatch_boundary_warning: None,
            },
            #[cfg(not(target_arch = "wasm32"))]
            ifc_work: None,
            ifc_review_scope: None,
            ifc_inspections:Default::default(),
            xref_ui: Box::new(XrefUi {
                xref_attach: None,
                xref_attach_defaults: None,
                xref_manager: Default::default(),
                ifc_method_review: None,
                xref_col_drag: None,
                xref_col_last: None,
                xref_split_drag: false,
            }),
            clean_screen_saved: CleanScreenSaved {
                clean_screen_properties: false,
                clean_screen_layers: false,
                clean_screen_parameters_manager: false,
                clean_screen_authoring_palettes: false,
                clean_screen_tool_palettes: false,
                clean_screen: false,
            },
            layout_ui: LayoutUi {
                layout_list_open: false,
                layout_rename_state: None,
                layout_settling: false,
                // Layout Manager
                layout_manager_selected: "Model".to_string(),
                layout_manager_rename_buf: String::new(),
                layout_manager_keys: Default::default(),
                pane_move_from: None,
            },
            anno_scale: AnnotationScaleUi {
                anno_scale_prompt: None,
                anno_scale_asked: false,
                anno_scale_after_first_point: false,
                anno_object_scale_target: None,
                anno_object_scale_extra: Vec::new(),
                anno_object_scale: Default::default(),
                annotation_auto_scale: -4,
            },
            snap_ui: SnapUi {
                snap_popup_open: false,
                snap_marker_color_input: String::new(),
                snap_angle_input: "0".to_string(),
                snap_dwell: None,
            },
            plot_ui: Box::new(PlotUi {
                plot_preview: None,
                plot_preview_fit: 0,
                plot_preview_alone: false,
                plot_window: None,
                plot_paper: crate::io::paper_catalog::default_paper().clone(),
                plot_orientation: crate::io::paper_catalog::Orientation::Landscape,
                plot_dialog: crate::ui::window::plot::PlotDialogState::default(),
                plot_prev: None,
                plot_prev_context: None,
                plot_context_setup: None,
                plot_reconcile_printer_media: None,
                plot_setup_template: None,
            }),
            selection_ui: SelectionUi {
                selection_filter_popup_open: false,
                selection_cycling: 0,
                selection_reprompt: false,
                clicked_parts: Vec::new(),
                selection_report: None,
                selection_undo: (0, Vec::new()),
                selection_undoing: false,
                selection_group_pending: false,
                selection_named_set_pending: false,
                selection_group_named: false,
                selection_subobject: None,
                #[cfg(not(target_arch = "wasm32"))]
                selection_revision_by_tab: rustc_hash::FxHashMap::default(),
                select_remove_mode: false,
                cycle_candidates: None,
                lit_cycle: None,
                add_selected_restore: None,
                transparent_select: None,
            },
            table_edit_ui: Box::new(TableEditUi {
                table_cell_borders: None,
                table_cell_contents: None,
                table_cell_block: None,
                table_cell_format: None,
                table_cell_warning: None,
                table_cell_entry: None,
                table_cell_entry_typed: false,
                table_popup: None,
                table_cell_editor: None,
                table_edit_command_line: false,
                table_insert: Default::default(),
            }),
            layer_manager: Box::new(LayerManagerUi {
                layer_filters: Vec::new(),
                layer_translator: None,
                layer_import: None,
                #[cfg(not(target_arch = "wasm32"))]
                layer_import_read_ticket: 0,
                layer_delete_pending: None,
                layer_name_col_w: 130.0,
                layer_col_w: std::collections::HashMap::new(),
                layer_walk_col_w: crate::ui::window::layer_walk::DEFAULT_COL_W,
                layer_state: Default::default(),
                last_layer_translation: None,
                restoring_layer_previous: false,
            }),
            prefs: Box::new(config.settings.clone()),
            pdf_dialogs: Box::new(PdfDialogs {
                pdf_attach: None,
                pdf_password: None,
                pdf_shx_dialog: None,
                pdf_import_settings: None,
                pdf_import_file: None,
            }),
            style_manager: Box::new(StyleManager {
                // TextStyle font browser
                style_rename: None,
                style_rename_buf: String::new(),
                style_rename_kind: None,
                style_stage: None,
                style_parent_stage: None,
                style_import: None,
                list_keys: Default::default(),
            }),
            options_dialog: Box::new(OptionsDialog {
                options_parent: None,
                options_child: None,
                options_saved: None,
                options_restore_confirm: false,
                zoom_factor_input: 60.to_string(),
                server_input: String::new(),
                crosshair_color_input: String::new(),
                search: String::new(),
            }),
            modal_frame: ModalFrame {
                modal_offset: iced::Vector::ZERO,
                modal_drag_last: None,
                modal_dragging: false,
                modal_resize: iced::Vector::ZERO,
                modal_content_size: None,
                modal_resizing: false,
            },
            nav_input: NavigationInput {
                nav_held: Default::default(),
                nav_pending: None,
                nav_claimed: Default::default(),
                nav_drag_by_button: false,
                nav_middle_press: None,
                nav_right_press: None,
                nav_zoom_latched: false,
                nav_replay: false,
                touch: Default::default(),
                touch_offset: None,
                #[cfg(target_os = "android")]
                pinch_anchor: None,
            },
            grip_edit: GripEditing {
                grip_hover: None,
                grip_popup: None,
                grip_pending: None,
                grip_add_provisional: None,
                grip_ctrl_cycle: None,
                grip_mode_cycle: None,
                grip_preview_handles: Vec::new(),
                grip_originals: Vec::new(),
                grip_history_originals: Vec::new(),
                grip_dirty_before: None,
                grip_engage_press: None,
                grip_held: false,
                grip_left_start: false,
                grip_point_override: None,
                grip_reference_wires: Vec::new(),
                grip_snap_cache: None,
                grip_text_verts: Vec::new(),
                grip_text_slide: false,
                grip_rigid_translate: false,
                grip_rigid_deferred: false,
                grip_rigid_doc_world: glam::DVec3::ZERO,
                grip_rigid_hatches: std::sync::Arc::new(Vec::new()),
            },
            scale_list: ScaleListDialog {
                scale_popup_open: false,
                scale_manager_selected: String::new(),
                scale_manager_paper_buf: String::new(),
                scale_manager_drawing_buf: String::new(),
                scale_rename: None,
                scale_edit_adding: false,
                scale_edit_error: None,
                scale_manager_multi: Vec::new(),
                scale_delete_asking: false,
                scale_reset_asking: false,
                scale_rename_buf: String::new(),
                scale_stage: None,
            },
            recent: RecentFiles {
                // Populated from the consolidated config after construction
                // (`apply_config`); default empty here.
                recent_files: Vec::new(),
                recent_pinned: 0,
                recent_limit: recent::RECENT_DEFAULT,
                recent_limit_input: recent::RECENT_DEFAULT.to_string(),
                recent_view: RecentView::default(),
            },
            print_all: PrintAll::default(),
            multiplot: MultiPlotState::default(),
            attribute_editor: AttributeEditor {
                attr_editor_handle: None,
                attr_editor_block: String::new(),
                attr_editor_rows: Vec::new(),
                attr_editor_tab: crate::ui::window::attribute_editor::AttrTab::Attribute,
                attr_editor_selected: 0,
                attr_editor_caret: None,
                attr_editor_session: None,
                attr_editor_error: None,
                attr_editor_asking: false,
                attr_editor_editing: None,
                attr_editor_list_keys: Default::default(),
            },
            linetype_manager: LinetypeManager::default(),
            cui: crate::ui::cui::merge::Cui::shipped(),
            toolbars_ui: Default::default(),
            cui_editor: None,
            shortcut_editor: ShortcutEditor::default(),
            text_style_manager: Box::new(TextStyleManager {
                textstyle_selected: "Standard".to_string(),
                textstyle_counts: Default::default(),
                textstyle_in_use_only: false,
                textstyle_usage_open: false,
                textstyle_sample: String::new(),
                textstyle_compare: String::new(),
                textstyle_draft: Default::default(),
                textstyle_card: None,
                textstyle_context: None,
                textstyle_font_picker: Default::default(),
                textstyle_bigfont_picker: Default::default(),
                textstyle_users: Default::default(),
            }),
            table_style_dialog: Box::new(TableStyleDialog {
                ts_description: String::new(),
                ts_cell: document::objects::DATA_CELL_STYLE.to_string(),
                ts_cell_height: String::new(),
                ts_cell_angle: String::new(),
                ts_cell_hmargin: String::new(),
                ts_cell_vmargin: String::new(),
                ts_border: Default::default(),
                ts_cards: Default::default(),
                ts_format_return: false,
                ts_text_return: false,
                ts_color_open: None,
            }),
            mleader_style_dialog: MleaderStyleDialog::default(),
            hyperlink_dialog: HyperlinkDialog {
                hyperlink_editor_handles: Vec::new(),
                hyperlink_editor_block: None,
                hyperlink_editor_url: String::new(),
                hyperlink_editor_description: String::new(),
                hyperlink_editor_mixed: false,
                hyperlink_editor_dirty: false,
                hyperlink_options: Default::default(),
            },
            space_mouse: SpaceMouseState {
                spacemouse_paused: false,
                spacemouse_focused: false,
                spacemouse_details: false,
                spacemouse_was_moving: false,
                spacemouse_pivot: None,
                spacemouse_selection: navigation::SelectionCache::default(),
                spacemouse: {
                    let service = crate::input::spacemouse::Service::default();
                    service.set_actions(navigation::actions());
                    service
                },
            },
            rollover: rollover::Rollover::default(),
            quad_menu: QuadMenu {
                quad_panels: Vec::new(),
                quad_hover_since: None,
                quad_dwell_pick: None,
                quad_mru: crate::ui::popup::quad_menu::QuadMru::new(),
                quad_open_target: None,
            },
            dock_ui: DockInteraction {
                dock_peek: None,
                dock_hover_pending: None,
                dock_hover_gen: 0,
                dock_float_menu: None,
                #[cfg(not(target_arch = "wasm32"))]
                dock_window_menu: None,
                #[cfg(not(target_arch = "wasm32"))]
                dock_workspace_origin: None,
                #[cfg(not(target_arch = "wasm32"))]
                dock_tear_undo: None,
                #[cfg(not(target_arch = "wasm32"))]
                wayland_drag_origin: None,
                dock_float_pointer: iced::Point::ORIGIN,
                dock_float_menu_at: iced::Point::ORIGIN,
                dock_drag: None,
                dock_drag_last: None,
                dock_fold_on_release: None,
                dock_drag_window: None,
                dock_title_hover: None,
                dock_edge_menu: None,
                dock_edge_menu_y: None,
                dock_strip_pointer_y: 0.0,
                dock_strip_scroll: (0.0, 0.0),
                dock_grip_hover: None,
                dock_grip_lit: None,
                dock_grip_gen: 0,
                dock_icon_hover: None,
                dock: Default::default(),
            },
            plugins: Box::new(PluginHost {
                plugin_request_active: false,
                #[cfg(not(target_arch = "wasm32"))]
                plugin_grip_hover: None,
                #[cfg(not(target_arch = "wasm32"))]
                plugin_grip_deliveries: Default::default(),
                #[cfg(not(target_arch = "wasm32"))]
                plugin_grip_pump_armed: false,
                #[cfg(not(target_arch = "wasm32"))]
                plugin_grip_live_originals: Vec::new(),
                #[cfg(not(target_arch = "wasm32"))]
                plugin_grip_descriptor_drag: None,
                #[cfg(not(target_arch = "wasm32"))]
                plugin_grip_settle_watchdog: crate::app::update::SETTLE_WATCHDOG,
                #[cfg(not(target_arch = "wasm32"))]
                plugin_grip_settle_strikes: Default::default(),
                plugin_dialog_state: None,
                last_list_click: None,
                plugin_panel_ids: std::collections::HashMap::new(),
                plugin_panel_by_num: std::collections::HashMap::new(),
                #[cfg(not(target_arch = "wasm32"))]
                plugin_tools: rustc_hash::FxHashMap::default(),
                plugin_load_errors: rustc_hash::FxHashMap::default(),
                plugin_lockfile_error: None,
                plugin_restart_pending: false,
                plugin_registry: Vec::new(),
                plugin_registry_loading: false,
                plugin_registry_error: None,
                plugin_registry_error_details_open: false,
                plugin_repo_input: String::new(),
                plugin_search_input: String::new(),
                plugin_list_keys: Default::default(),
                plugin_readmes: rustc_hash::FxHashMap::default(),
                plugin_readme_loading: rustc_hash::FxHashSet::default(),
                plugin_releases_loading: rustc_hash::FxHashSet::default(),
                plugin_updates_due: rustc_hash::FxHashSet::default(),
                plugin_installing: rustc_hash::FxHashSet::default(),
                plugin_installed_now: rustc_hash::FxHashMap::default(),
                plugin_frame: None,
                plugin_frame_drawn: false,
                plugin_frame_stalled: false,
                plugin_frame_pass: false,
                plugin_run: None,
                #[cfg(not(target_arch = "wasm32"))]
                sheet_questions: Default::default(),
                plugin_serving: false,
                #[cfg(not(target_arch = "wasm32"))]
                pending_embed_pictures: Vec::new(),
                #[cfg(not(target_arch = "wasm32"))]
                embed_picture_reader: plugin_host::read_plugin_embed_picture,
                #[cfg(not(target_arch = "wasm32"))]
                published_command: None,
                #[cfg(not(target_arch = "wasm32"))]
                dispatched_command: None,
            }),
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
        };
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
        // Load external plugin packages from the plugins folder once, then fold
        // their ribbon tabs into the ribbon. Skipped under test/wasm.
        #[cfg(all(not(target_arch = "wasm32"), not(test)))]
        {
            crate::sys::startup_times::mark("App::new: loading external plugins");
            for (id, res) in crate::plugin::external::load_at_startup(&mut app) {
                if let Err(e) = res {
                    if !crate::plugin::external::is_consent_hold_error(&e) {
                        let display_err = e.strip_prefix("plugin_lockfile_error: ").unwrap_or(&e);
                        app.command_line.push_error(
                            crate::tf!("Plugin '{id}' failed to load: {e}", e = display_err)
                                .as_ref(),
                        );
                    }
                    app.plugins.plugin_load_errors.insert(id, e);
                }
            }
            crate::sys::startup_times::mark("App::new: external plugins loaded");
            app.plugin_ui.loaded_plugin_ids = crate::plugin::external::loaded_ids().into_iter().collect();
            app.plugin_ui.external_plugins = crate::plugin::external::discover();
            app.pending.pending_plugin_approvals =
                crate::plugin::external::collect_pending_approvals(&app.plugin_ui.external_plugins);
            app.plugins.plugin_lockfile_error = crate::plugin::external::lockfile_error_summary();
            if !app.pending.pending_plugin_approvals.is_empty() {
                app.pending.pending_startup_modals
                    .push_back(ModalKind::PluginConsent);
            }
            app.rebuild_ribbon_modules();
        }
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

    #[cfg(test)]
    pub(crate) fn new_for_test() -> Self {
        let mut app = Self::new();
        // `new` loads the real settings file, so without this every test runs
        // against whatever the developer last set in the application — a suite
        // that passes on a clean machine and fails on a used one. It surfaced
        // when a persisted `GRIPOBJLIMIT` made the grip-limit test see 32767
        // where it expected the default, and the number of persisted settings
        // only grows.
        app.apply_config(crate::app::config::AppConfig::default());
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

    /// Boot function for `iced::daemon`: returns initial state plus a task that
    /// opens the primary application window. Native only — the web build uses
    /// [`Self::boot_web`].
    #[cfg(not(target_arch = "wasm32"))]
    fn boot() -> (Self, Task<Message>) {
        use helpers::build_window_icon;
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
        // As it was left, or maximized (Options).
        let free = state.windows.main_free;
        let (id, open_task) = window::open(window::Settings {
            maximized: state.windows.main_maximized,
            size: free.map_or(window::Settings::default().size, |free| {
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
        });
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
        // Tutorial videos: show the on-disk cache instantly, refresh from the
        // live playlist in the background. Nothing ships in the binary. The
        // fetch runs on its own OS thread — its several sequential HTTP
        // requests would otherwise sit on the async executor and hold up the
        // rest of the boot tasks (the Start page waited on it).
        #[cfg(not(target_arch = "wasm32"))]
        let videos_fetch = {
            s.set_videos(crate::videos::load_cached());
            s.start_feeds.videos_loading = true;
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
        };
        #[cfg(target_arch = "wasm32")]
        let videos_fetch = Task::none();
        // GitHub Discussions: seed from the last successful fetch, then refresh
        // the public feed and pinned section on a background thread.
        #[cfg(not(target_arch = "wasm32"))]
        let discussions_fetch = {
            s.start_feeds.discussions = crate::discussions::load_cached();
            s.start_feeds.discussions_loading = true;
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
        };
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
        sizes.sort_by(|a, b| b.1.cmp(&a.1));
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
