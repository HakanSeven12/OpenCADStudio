//! The app's state, grouped by the part of the program that keeps it.

use super::*;

/// The application's run: panics caught, views that failed, exit and termination, read-only mode and the update notice.
pub(crate) struct Lifecycle {
    pub(super) headless: bool,
    /// Read-only session (`--read-only`): editing is allowed but every save
    /// path is refused. Set once at boot from the CLI config.
    pub(super) read_only: bool,
    /// Tag of the latest available release (without the leading "v"),
    /// e.g. `"0.3.0"`. `None` when up-to-date or check hasn't returned.
    pub(super) update_notice_version: Option<String>,
    /// Release-notes body for the version above (GitHub release "body"
    /// markdown, as returned by the API). May be empty when the release
    /// shipped without notes.
    pub(super) update_notice_body: Option<String>,
    /// The release file this install can update itself from, when it can.
    pub(super) update_notice_asset: Option<crate::io::update_check::UpdateAsset>,
    /// An add-on installed here has no release for the version above yet, so
    /// the notice puts waiting first.
    pub(super) update_notice_wait: bool,
    /// Percent of the update downloaded; `None` when no install runs.
    pub(super) update_progress: Option<std::sync::Arc<std::sync::atomic::AtomicU16>>,
    /// How the last install goes or ended, as the notice shows it.
    pub(super) update_status: Option<String>,
    /// Panics that `update_guarded` caught in this session
    /// (`update/panic_guard.rs`).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) caught_panics: u32,
    /// Windows whose view panicked; each shows a fallback until the user
    /// asks to try again (`view/mod.rs`).
    pub(super) failed_views: std::sync::Mutex<Vec<iced::window::Id>>,
    /// The app asked to exit; a headless batch run stops there.
    pub(crate) exit_requested: bool,
    /// The user's customization file could not be written when the
    /// workspace kept its layout, and the user was told so.
    pub(crate) layout_not_saved_told: bool,
    /// The ribbon's hidden tabs and panels last written into a workspace
    /// (by name): what a workspace cannot keep (a plugin's panel) is not
    /// written again after every message.
    pub(crate) ribbon_hidden_synced: Option<(String, update::workspace_ribbon::RibbonHidden)>,
    /// SIGTERM arrived: leave once the recovery copies are written.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) terminating: bool,
    pub(super) start: Instant,
    /// Last persisted user preferences (DYN/OSNAP/OTRACK/POLAR/…). Compared
    /// after each message so a change is written to disk exactly once.
    pub(super) last_saved_config: Option<config::AppConfig>,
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
    pub(super) context_menu_custom: crate::ui::popup::context_menu::MenuCustomization,
    /// The object menus the selection adds to the Edit menu, found when
    /// the menu opens (see `object_menus`).
    pub(crate) object_menus: Vec<String>,
    /// The menu-bar menu Alt+letter or its key tip last asked to open
    /// (index in the menu set), with a number that grows at each ask.
    pub(crate) menu_bar_open: Option<(usize, u64)>,
}

pub(super) type LayerPickChange = (u64, crate::scene::LayerPickReceiver);
pub(super) type PendingLayerPick = iced::futures::channel::oneshot::Receiver<LayerPickChange>;

/// An interaction index a tab waits for: the three numbers that name its
/// source, the wires to index and the scale.
pub(super) type QueuedIndex = (u64, u64, usize, std::sync::Weak<Vec<crate::scene::WireModel>>, f32);

/// The pick index being built off the UI thread, and the ones queued.
pub(crate) struct InteractionIndexState {
    /// One global interaction-index build at a time. Large drawings can each
    /// hold millions of entries, so file-open bursts must not multiply peak
    /// CPU and memory by the number of tabs.
    pub(super) active_interaction_index: Option<(u64, u64, usize)>,
    /// Pointer rest for which a rollover has already asked the active
    /// worker for an index. A new move or camera rest has its own timestamp.
    pub(super) waiting_hover_since: Option<iced::time::Instant>,
    /// A Model layer change can redirect the current worker to the next
    /// visible region without waking the editor with obsolete geometry.
    pub(super) layer_pick: Option<std::sync::mpsc::Sender<PendingLayerPick>>,
    /// Latest resident source requested by each waiting tab. Jobs run
    /// serially behind `active_interaction_index`.
    pub(super) queued_interaction_indices: std::collections::VecDeque<QueuedIndex>,
}

/// The graphics adapter's status.
pub(crate) struct GpuState {
    /// What is drawing the scene, once the first frame has told us. Drives
    /// the graphics warning (popup, status-bar pill, command line).
    pub(super) gpu_status: crate::scene::pipeline::GpuStatus,
    /// The pipeline's status generation this app has already looked at.
    pub(super) gpu_status_generation: u64,
    /// Saved graphics options (backend, compat renderer); read at launch, so
    /// edits here only take effect after a restart.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) graphics_prefs: crate::gpu_backend::GraphicsPrefs,
}

/// The colour picker and its colour books.
pub(crate) struct ColorPickerState {
    // ── Floating panel windows ────────────────────────────────────────────
    /// The open Select Color panel, if any.
    pub(super) color_picker: Option<crate::ui::color_select::ColorPicker>,
    /// The built-in colour book and those in the colour book folder, read
    /// lazily when the Select Color panel first opens.
    pub(super) color_books: std::sync::Arc<Vec<crate::ui::color_select::book::ColorBook>>,
    pub(super) color_books_read: bool,
    /// The dialog whose own window was sized for the Select Color panel.
    pub(super) color_picker_window: Option<ModalKind>,
}

/// The multiline, multileader and dimension style lists' selection.
pub(crate) struct StyleDialogs {
    pub(super) mlstyle_selected: String,
    pub(super) mlstyle_tab: u8,
    pub(super) mlstyle_compare: String,
    // ── MLeaderStyle Dialog ───────────────────────────────────────────────
    pub(super) mleaderstyle_selected: String,
    /// The manager's faces and choosers (New, Modify, Delete, notices).
    pub(super) mls: crate::ui::style::mleaderstyle::Dialog,
    // ── DimStyle Dialog ───────────────────────────────────────────────────
    /// Name of the style currently shown in the dialog.
    pub(super) dimstyle_selected: String,
    /// The dimension style window's faces and drafts.
    pub(super) dsd: crate::ui::style::dimstyle::Dialog,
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
    pub(super) sheet_publish: Option<Box<sheet_publish::SheetPublish>>,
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
    pub(super) graphic_attributes: crate::ui::window::graphic_attributes::GraphicAttributesState,
    pub(super) authoring_palette_tab: crate::ui::window::authoring_palettes::Tab,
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
    pub(super) cal_context: calc::CalcContext,
}

/// The dynamic input boxes' reshaping and coordinate mode.
pub(crate) struct DynInputUi {
    /// `true` once the user has reshaped the dynamic-input field set via
    /// the `,` separator during the current command iteration. Tells
    /// `sync_dyn_fields` to preserve the user's chosen shape instead of
    /// reverting to the command-default when `has_base` flips. Cleared
    /// on point commit / command start. See #35.
    pub(super) dyn_user_reshaped: bool,
    /// Dynamic cartesian entry mode for the current point. `false` is the
    /// usual relative-to-last-point mode; typing `#` selects absolute UCS
    /// coordinates and typing `@` selects relative coordinates again.
    /// Cleared after a point is committed or a new command starts.
    pub(super) dyn_coord_absolute: bool,
    /// With `dyn_coord_absolute`: typed `*`, the coordinates are world ones.
    pub(super) dyn_coord_wcs: bool,
    /// `@` was typed for the current point: Enter with no values after it
    /// takes the last point itself.
    pub(super) dyn_at_typed: bool,
    /// That `@` stands at a first point and set the last point to measure
    /// from: taking it back takes that point back too.
    pub(super) dyn_at_first: bool,
}

pub(super) struct LayoutClick {
    pub(super) document: u64,
    pub(super) layout: String,
    pub(super) viewport: Option<document::Handle>,
    pub(super) position: Point,
    pub(super) pressed_at: Instant,
    pub(super) released: bool,
}

/// The points a command was given: last picks, typed corners, accepted snaps and the anchor the next one continues from.
pub(crate) struct PointInput {
    /// Whether Tangent snap was enabled before a tangent-pick command started.
    pub(super) pre_cmd_tangent: Option<bool>,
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
    pub(super) last_point_drawing: (u64, u64),
    /// The first corner of a window typed at a selection prompt, keyed by
    /// the gathering command, until the opposite corner is typed.
    pub(crate) typed_window_corner: Option<(usize, glam::DVec3)>,
    /// Last point committed by a drawing command — used as ortho/polar base.
    pub(super) last_point: Option<glam::DVec3>,
    /// Viewport used by the current snap; the displayed point is in paper space.
    pub(crate) vp_snap_frame: Option<crate::scene::viewport_ref::ViewportFrame>,
    /// Acquired coordinates and source identities in command-step order.
    /// Cleared when the command starts or ends.
    pub(super) accepted_snaps: Vec<crate::scene::viewport_ref::AcceptedSnap>,
    /// Endpoint + unit exit-tangent of the most recently drawn line/arc, so
    /// `ARC_CONT` (Arc → Continue) can start tangentially from where drawing
    /// ended. `None` once a non-line/arc entity is committed.
    pub(super) cont_anchor: Option<(glam::DVec3, glam::DVec3)>,
    /// A left press on a selected object: the point it grabbed, and whether
    /// the drag has turned into a MOVE (or, with Ctrl, a COPY) of the
    /// selection.
    pub(super) drag_move: Option<(glam::DVec3, bool)>,
    /// `drag_move` came from the right button: the drop asks what to do.
    pub(super) drag_right: bool,
    /// The dropped selection, its grab point and its drop point, while the
    /// right-button drop menu is open.
    pub(super) drop: Option<(Vec<document::Handle>, glam::DVec3, glam::DVec3)>,
    /// Timestamp of the previous viewport left-click release (for double-click detection).
    pub(super) last_vp_click_time: Option<Instant>,
    /// Screen position of the previous viewport left-click release.
    pub(super) last_vp_click_pos: Option<Point>,
    pub(super) layout_click: Option<LayoutClick>,
}

/// Modifier keys held and the overrides they drive.
pub(crate) struct KeyState {
    /// True while Alt is held (Maya-Gesture and Touchpad navigation).
    pub(super) alt_down: bool,
    /// True while the Shift key is held — drives subtractive pick (Shift+click
    /// removes the picked entity from the selection). Tracked from keyboard
    /// modifier-change events since mouse click messages carry no modifiers.
    pub(super) shift_down: bool,
    /// True while Ctrl/Cmd is held — drives Ctrl-click multi-select in the
    /// Layer Manager. Tracked from modifier-change events.
    pub(super) ctrl_down: bool,
    /// The Shift+letter temporary override held during a point prompt
    /// (#3016): the typed key and what it changed, undone on release.
    pub(super) held_override: Option<(char, crate::app::update::viewport_snap::HeldOverride)>,
    /// Hard axis lock (#312): the WCS direction captured when Shift went down
    /// during a rubber-band point pick. While `Some`, every candidate point —
    /// osnap hits included — projects onto this ray from `last_point` (or the
    /// grip origin). Cleared when Shift releases.
    pub(super) axis_lock_dir: Option<glam::DVec3>,
    /// A direction typed as `<angle` at a point prompt: the next point stays
    /// on it until a point is placed.
    pub(super) angle_override: Option<glam::DVec3>,
}

/// What a save has warned about: dropped AEC objects and conversion losses.
pub(crate) struct SaveWarnings {
    /// Set once the user acknowledges the AEC-drop warning, so re-entering the
    /// save path proceeds instead of re-showing the warning.
    pub(super) aec_drop_acknowledged: bool,
    /// Number of unsupported objects shown in the AEC-drop warning modal.
    pub(super) aec_drop_count: usize,
    /// What a converter would lose, shown in the conversion-loss modal.
    pub(super) conversion_losses: Vec<String>,
    /// Set by "Save anyway" for the save it releases; that save takes it.
    pub(super) conversion_loss_allowed: bool,
}

/// The working copies of the smaller modal dialogs: rename, Design Center, drawing properties, location, purge, units, Quick Select, Filter, Find and Replace, OVERKILL and the rest.
pub(crate) struct DialogStates {
    /// Working copy of the Drawing Units dialog; `None` while it is closed.
    pub(super) drawing_units: Option<crate::ui::window::drawing_units::State>,
    pub(super) rename_dialog: Option<crate::ui::window::rename::State>,
    /// DESIGN CENTER; kept after closing so browsed drawings stay listed.
    pub(super) design_center: Option<crate::ui::window::design_center::State>,
    pub(super) drawing_properties: Option<crate::ui::window::drawing_properties::State>,
    pub(super) geographic_location: Option<crate::ui::window::geographic_location::State>,
    pub(super) parts_list: Option<commands::PartsListDialog>,
    pub(super) plan_sheets: Option<commands::PlanSheetsDialog>,
    pub(super) review_note: Option<crate::ui::window::review_note::State>,
    /// The View Templates window and the drawing state it was read from.
    pub(crate) view_templates: Option<commands::ViewTemplatesDialog>,
    /// The review-note card a click outside folded: the tab, the note and
    /// the selection it was folded for.
    pub(super) review_note_card_folded: Option<(usize, document::Handle, u64)>,
    pub(super) purge_dialog: Option<crate::ui::window::purge::State>,
    /// The Purge dialog's choice, for the PURGE it runs.
    pub(super) purge_only: Option<purge_dialog::PurgeOnly>,
    /// Select Similar settings being edited.
    pub(super) select_similar_settings: Option<u16>,
    /// Visual Styles Manager: the crease angle being typed; `None` while closed.
    pub(super) visual_styles_crease: Option<String>,
    pub(super) pc_section: Option<crate::ui::window::pdf_dialogs::PcSectionState>,
    /// -VIEW sEttings Background dialog.
    pub(super) view_background: Option<crate::ui::window::pdf_dialogs::ViewBackgroundState>,
    /// IMAGEADJUST dialog.
    pub(super) image_adjust: Option<crate::ui::window::pdf_dialogs::ImageAdjustState>,
    /// The Edit Reference dialog (REFEDIT).
    pub(super) refedit_dialog: Option<crate::ui::window::refedit_dialog::RefEditDialogState>,
    /// The Inspection Dimension window.
    pub(super) dim_inspect_dialog: Option<crate::ui::window::dim_inspect_dialog::DimInspectState>,
    pub(super) surface_dialogs: commands::surfaces::SurfaceDialogs,
    pub(crate) parcel_dialogs: commands::parcels::ParcelDialogs,
    pub(crate) feature_line_dialogs: commands::feature_lines::FeatureLineDialogs,
    pub(crate) grading_dialogs: commands::grading::GradingDialogs,
    pub(super) underlay_layers: Option<crate::ui::window::pdf_dialogs::UnderlayLayersState>,
    /// IMPORT and DGNIMPORT windows.
    pub(super) import_dialogs: crate::ui::window::import_dialogs::ImportDialogs,
    /// Working copy of the Write Block (WBLOCK) dialog; `None` while it is closed.
    pub(super) wblock: Option<crate::ui::window::wblock::WblockState>,
    /// Working copy of the structured feature-control-frame editor.
    pub(super) geometric_tolerance: Option<crate::ui::window::geometric_tolerance::State>,
    /// The built-in command behind the open form (see `tool_form`).
    pub(super) tool_form: Option<tool_form::ToolForm>,
    /// What MEASURELENGTH and MEASUREAREA count, and the list they show it in.
    pub(super) total_length: commands::measure_length::LengthState,
    pub(super) picked_areas: commands::measure_area::AreaState,
    pub(super) measure_list: commands::measure_list::MeasureList,
    /// The copies BSEARCH found.
    pub(super) block_search: commands::block_search::SearchState,
    /// The standards files of STANDARDS and what CHECKSTANDARDS found.
    pub(super) standards: commands::standards::StandardsState,
    /// The export of several layouts.
    pub(super) layout_export: commands::export_layouts::ExportState,
    /// The files DWGCONVERT lists, and its run.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) dwg_convert: commands::dwg_convert::ConvertState,
    /// The Text to MText Settings dialog's working copy.
    pub(super) txt2mtxt_dialog: Option<settings::Txt2MtxtSettings>,
    /// MATCHPROP's Property Settings window.
    pub(super) matchprop_dialog: Option<crate::ui::window::pdf_dialogs::MatchPropDialog>,
    /// Open Quick Select panel state. `None` = panel closed. Filters are
    /// applied via `Message::QSelect(QSelectMsg::Apply)`; the panel is dismissed on
    /// Apply / Cancel / Esc / outside-click.
    pub(super) qselect: Option<QSelectState>,
    /// The FILTER dialog while it is open.
    pub(super) filter_dialog: Option<filter_dialog::FilterDialogState>,
    pub(super) qselect_settings: Option<QSelectSettings>,
    pub(super) qselect_live: Option<update::qselect::QSelectLive>,
    pub(super) qselect_input_pending: bool,
    /// FIND dialog inputs and current result cursor.
    pub(super) find_replace: FindReplaceState,
    pub(super) overkill_dialog: Option<crate::ui::window::overkill::State>,
    pub(super) array_classic: Option<crate::ui::window::array_classic::State>,
    pub(super) conform_surface_dialog: Option<crate::ui::window::conform_surface::State>,
    /// The SHRINKWRAP panel.
    pub(crate) shrink_wrap_dialog: Option<crate::ui::window::shrink_wrap::State>,
    /// The CREATECOMPOSITESURFACE palette.
    pub(crate) composite_surface_dialog: Option<crate::ui::window::composite_surface::State>,
    /// The SURFACEELEVATIONS panel.
    pub(crate) surface_elevations_dialog: Option<crate::ui::window::surface_elevations::State>,
    /// The SURFACEOFFSET panel.
    pub(crate) surface_offset_dialog: Option<crate::ui::window::surface_offset::State>,
    /// The Style Manager of architectural objects.
    pub(crate) arch_styles_dialog: Option<crate::ui::window::arch_styles::State>,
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
    pub(super) conform_string_dialog: Option<crate::ui::window::conform_string::State>,
    /// The EXTENDGRADE panel.
    pub(crate) extend_grade_dialog: Option<crate::ui::window::extend_grade::State>,
    /// What the EXTENDGRADE panel's preview worked out, for its section.
    pub(super) extend_grade_worked: Option<std::sync::Arc<crate::app::commands::extend_grade::Worked>>,
    /// The ALIGNMENTREPORT panel.
    pub(crate) alignment_report_dialog: Option<crate::ui::window::alignment_report::State>,
    pub(super) conform_drainage_dialog: Option<crate::ui::window::conform_drainage::State>,
    pub(super) mc_export_dialog: Option<crate::ui::window::mc_export::State>,
    pub(super) conform_point_dialog: Option<crate::ui::window::conform_point::State>,
}

/// The attribute definition, insert attributes and Block Attribute Manager dialogs.
pub(crate) struct AttributeDialogs {
    /// ATTDEF dialog and Edit Attribute Definition dialog; `None` while closed.
    pub(super) attdef_dialog: Option<crate::ui::window::attdef_dialog::AttdefDialogState>,
    pub(super) attdef_edit: Option<crate::ui::window::attdef_dialog::AttdefEditState>,
    pub(super) insert_attr_dialog: Option<crate::ui::window::insert_attr_dialog::InsertAttrState>,
    /// Block Attribute Manager working copy; `None` while it is closed.
    pub(super) attman: Option<crate::ui::window::attman_dialog::AttManState>,
}

/// The Field dialog and its formula and number format editors.
pub(crate) struct FieldDialogs {
    /// Field dialog working copy; `None` while closed.
    pub(super) field_dialog: Option<crate::ui::window::field_dialog::FieldDialogState>,
    /// The Formula dialog kept while Insert Field has another one open.
    pub(super) field_formula_parent: Option<crate::ui::window::field_dialog::FieldDialogState>,
    /// The number format the last formula / object field was placed with;
    /// a new field starts from it (#3288).
    pub(super) field_number_format: crate::ui::window::field_dialog::NumberFormat,
}

/// The visual style bar and menu, and the navigation cube's opacity.
pub(crate) struct RenderModeMenu {
    /// Measured natural width (px, as `f32` bits) of the active viewport's
    /// render-mode control bar, written each frame by its `DensitySwap` and read
    /// next frame to decide whether the ViewCube still has room beside it — so
    /// the two corner widgets adapt to the bar's real width, not an estimate.
    pub(super) render_bar_w: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// Whether the visual-style flyout beside the active viewport is open.
    pub(super) render_mode_menu_open: bool,
    /// Mode whose sample is shown while the pointer moves through the flyout.
    /// This does not alter the drawing until the corresponding row is clicked.
    pub(super) render_mode_preview: Option<document::entities::ViewportRenderMode>,
}

/// Hovering, selecting and dragging the UCS icon's grips.
pub(crate) struct UcsIconUi {
    /// Cursor is hovering over the UCS icon body — drives the hover highlight.
    pub(super) ucs_icon_hover: bool,
    /// UCS icon is selected (clicked): its grips are shown and draggable.
    pub(super) ucs_icon_selected: bool,
    /// Active direct-drag of a UCS icon grip (origin slide or axis rotate).
    /// Set on press over a grip, updated on move, committed on release.
    pub(super) ucs_grip_drag: Option<UcsGripKind>,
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
    pub(super) constraint_glyph_tooltip: Option<crate::scene::parametric_constraints::ConstraintKind>,
}

/// The application's OS windows: the main one, tool windows, focus and the pointer feed between them.
pub(crate) struct AppWindows {
    /// The main window is maximized, for the title bar's maximize button.
    pub(super) main_maximized: bool,
    /// The main window's size and place while it was last not maximized.
    pub(super) main_free: Option<crate::ui::dock::WindowPlacement>,
    /// The title bar's empty space is pressed: a move drags the window.
    pub(super) title_bar_pressed: bool,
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
    pub(super) main_window: Option<window::Id>,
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
    pub(super) patrons: Vec<(String, i64)>,
    /// Tutorial-playlist videos for the Start page: seeded from the on-disk
    /// cache at boot, refreshed by a live playlist fetch.
    pub(super) videos: Vec<crate::videos::VideoEntry>,
    /// Decoded thumbnail handles keyed by video id — built once per video when
    /// the list arrives, so the view never re-decodes JPEG bytes per frame.
    pub(super) video_thumbs: std::collections::HashMap<String, iced::widget::image::Handle>,
    /// True while the boot-time playlist fetch is still in flight.
    pub(super) videos_loading: bool,
    /// GitHub Discussions shown on the Start page, with pinned entries first.
    pub(super) discussions: Vec<crate::discussions::DiscussionEntry>,
    /// True while the boot-time Discussions refresh is still in flight.
    pub(super) discussions_loading: bool,
}

/// The drawing tabs' hover and menus.
pub(crate) struct DocTabsUi {
    pub(super) hovered_doc_tab: Option<usize>,
    /// The drawing-tab bar's ☰ menu is open.
    pub(super) doc_tab_menu: bool,
    /// The tab whose layouts list is open.
    pub(super) doc_tab_layouts: Option<usize>,
    /// Bumped on every tab hover change, so a stale rest is ignored.
    pub(super) doc_tab_hover_gen: u64,
    /// The drawing tabs run across the window above the palettes instead
    /// of between them.
    pub(super) file_tabs_above_docks: bool,
    /// The drawing tabs run across the window above the ribbon.
    pub(super) file_tabs_above_ribbon: bool,
}

/// Drawings being opened, saved and autosaved.
pub(crate) struct FileJobs {
    // ── File-open progress ────────────────────────────────────────────────
    /// `Some` while a CAD file is loading — drives the modal overlay.
    /// Cleared when the load finishes, errors, or the user cancels.
    pub(crate) opening: Option<OpenProgress>,
    /// The drawing RECOVER opens next, read past what is damaged in it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) recover: Option<std::path::PathBuf>,
    pub(super) open_job_serial: u64,
    /// Last repair or failed-open report shown in the recovery modal.
    pub(super) recovery_report: Option<crate::io::recovery::RecoveryReport>,
    /// The recovery copies the Drawing Recovery window lists, newest first.
    pub(super) recovery_copies: Vec<std::path::PathBuf>,
    /// The drawings a session that ended without exiting had open, which the
    /// Drawing Recovery window offers to open again.
    pub(super) recovery_drawings: Vec<std::path::PathBuf>,
    /// Latest save job per stable tab id. Older completions may finish, but
    /// cannot mark a newer document state clean or redirect its path.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) active_save_jobs: std::collections::HashMap<u64, u64>,
    /// The jobs of `active_save_jobs` that are autosaves.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) autosave_jobs: std::collections::HashSet<u64>,
    /// A save asked for during an autosave of the same drawing, by stable
    /// tab id. It starts when the autosave ends.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) saves_after_autosave: std::collections::HashMap<u64, PendingNativeThumbnailSave>,
    /// Drawings closed while their save was still writing, by stable tab
    /// id: they close once it ends instead of asking to save (#5320).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) close_when_saved: std::collections::HashSet<u64>,
    /// Quit asked for while a save was still writing: it goes on once every
    /// save has ended (#5320).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) quit_when_saved: bool,
    /// The number of the newest read of an import window (3D Studio
    /// Import, DGN Import, Import PDF); see `ReadTicket`.
    pub(super) import_window_read: u64,
    /// In-flight background image reads/decodes (`IMAGEATTACH`, `ATTACH`,
    /// `IMAGEEMBED`, or dropped image), so `script_busy()` waits for them.
    pub(crate) pending_image_reads: usize,
    /// Solids whose meshes are being built after their drawing opened.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) deferred_meshes: Vec<deferred_meshes::DeferredMeshFeed>,
    /// Drawing views being worked out off the UI thread.
    pub(crate) drawing_views: Vec<drawing_views::ViewJob>,
}

/// The interface theme and the canvas colours, with their inputs.
pub(crate) struct ThemeState {
    /// Persisted default viewport background, restored from settings and applied
    /// to every drawing tab (new and opened) so a chosen background survives
    /// restarts (#188). `None` = the built-in dark-grey / off-white defaults.
    /// The `a` channel is always 1.0.
    pub(super) default_bg_color: Option<[f32; 4]>,
    pub(super) default_paper_bg_color: Option<[f32; 4]>,
    // ── Color Scheme ──────────────────────────────────────────────────────
    pub(super) active_theme: Theme,
    pub(super) ui_theme: config::UiThemeConfig,
    pub(super) theme_color_inputs: [String; 6],
    pub(super) model_space: config::ModelSpaceThemeConfig,
    pub(super) model_bg_input: String,
    pub(super) paper_bg_input: String,
    pub(super) desk_bg_input: String,
    pub(crate) saved_custom_palette: Option<config::UiThemePalette>,
}

/// Command scripts being run.
pub(crate) struct ScriptRunner {
    /// Script rows still to run, one at a time: a row waits until whatever
    /// the previous one started (an open, a save) has finished.
    pub(crate) script_queue: std::collections::VecDeque<String>,
    /// A script row is running (the queue may already be empty).
    pub(crate) script_running: bool,
    /// The next row waits for an open or save to finish.
    pub(crate) script_paused: bool,
    /// A macro's pause (`\`): the next row waits for the user's input to
    /// the command running.
    pub(in crate::app) waits_for_user: bool,
    /// The user's commands whose rows are running, the outermost first.
    pub(in crate::app) user_runs: Vec<commands::UserRun>,
    /// The next Escape is the runner's own, which ends TEXT after its row:
    /// the rows that follow stay.
    pub(crate) escape_keeps_rows: bool,
    /// Rows are being written into the text editor a row opened.
    pub(crate) note_rows: bool,
    /// What the user does is being written down as a script (ACTRECORD).
    pub(in crate::app) recording: Option<Box<action_recorder::ActionRecording>>,
}

/// Fonts a drawing needs that are not installed, and fetching them.
pub(crate) struct MissingFontsUi {
    /// Editable copy of `font_source_url` shown in the missing-fonts prompt.
    pub(super) font_source_input: String,
    /// Missing SHX fonts of the last opened drawing, offered for download
    /// from the community repository (see `crate::io::font_repo`).
    pub(super) missing_fonts: Option<Vec<String>>,
    /// Drawing that produced `missing_fonts`; the active tab may change while
    /// a download is in flight.
    pub(super) missing_fonts_path: Option<PathBuf>,
    /// Prevent duplicate download tasks and keep modal contents visible while
    /// the background request is running.
    pub(super) missing_fonts_downloading: bool,
    /// Missing fonts window: Skip turns the window off for good.
    pub(super) missing_fonts_silence: bool,
    /// Fonts skipped or unavailable during this process lifetime. Reopening a
    /// drawing must not repeatedly nag for the same unresolved file.
    pub(super) suppressed_missing_fonts: rustc_hash::FxHashSet<String>,
}

/// The plot style table editor.
pub(crate) struct PlotStylePanel {
    /// Plot modal geometry preserved while the Plot Style editor is open as
    /// a child dialog. None means Plotstyle was opened directly (e.g. command).
    pub(super) plotstyle_parent_plot_geometry: Option<(iced::Vector, iced::Vector)>,
    // ── Plot Style Table ──────────────────────────────────────────────────
    /// Currently loaded CTB/STB table (None = no override).
    pub(super) active_plot_style: Option<crate::io::plot_style::PlotStyleTable>,
    /// Table state at Plot Style editor open / last save. Edits preview live,
    /// but closing the editor restores this baseline until Save succeeds.
    pub(crate) plotstyle_panel_baseline: Option<Option<crate::io::plot_style::PlotStyleTable>>,
    // ── Plot Style Panel ──────────────────────────────────────────────────
    /// Selected ACI index in the panel (1-255).
    pub(super) plotstyle_panel_aci: u8,
    /// The ACI list takes Up and Down: on at open and after a click in the
    /// list, off after a key in an edit field.
    pub(super) plotstyle_keys_active: bool,
    /// Where the ACI list is scrolled, as it last reported it.
    pub(super) plotstyle_list_view: Option<crate::ui::list_keys::ListView>,
    /// The style of a named (STB) table the panel shows.
    pub(super) plotstyle_panel_named: Option<String>,
    /// The name typed for a new named style.
    pub(super) ps_new_style_buf: String,
    /// Edit buffers for the selected entry.
    pub(super) ps_color_buf: String,
    pub(super) ps_lineweight_buf: String,
    pub(super) ps_screening_buf: String,
}

/// What was copied: the objects, their base point, what they need and where they came from.
pub(crate) struct ClipboardState {
    /// In-memory clipboard: cloned entities waiting to be pasted.
    pub(super) clipboard: Vec<document::EntityType>,
    /// Entities removed by the most recent ERASE, kept so OOPS can restore them.
    pub(super) oops_cache: Vec<Arc<document::EntityType>>,
    /// Paste anchor: lower-left corner of the clipboard entities' bounding box
    /// (or the point picked by COPYBASE). This point lands under the cursor at
    /// paste time.
    pub(super) clipboard_base: glam::DVec3,
    /// The UCS they were copied in: what lies along its X axis is pasted
    /// along the X axis of the UCS it is pasted in (#6235). `None` for a copy
    /// of another program, whose UCS is not known: that keeps its direction.
    pub(super) clipboard_ucs: Option<helpers::UcsXform>,
    /// Table records (layer / linetype / text + dim style) the clipboard
    /// entities reference, captured from the source drawing at copy time so a
    /// paste into a *different* drawing can recreate any that are missing —
    /// otherwise the pasted entities would dangle on a non-existent layer.
    pub(super) clipboard_deps: ClipboardDeps,
    /// The document (tab id) the clipboard was copied from: only a paste back
    /// into it can give a pasted associative array an array of its own.
    pub(super) clipboard_source_tab: Option<u64>,
    /// The text the last copy put on the system clipboard, hashed. Text
    /// there that differs was copied in another program since, so Ctrl+V
    /// pastes that text rather than the drawing's own copy (#4687).
    pub(super) system_clipboard_hash: Option<u64>,
    /// What the system clipboard was like right after that copy.
    pub(super) own_copy: system_clipboard::OwnCopy,
    /// Table cells copied since: the clipboard then holds their text.
    pub(super) table_cells: Option<table_cells_clipboard::CopiedTableCells>,
}

/// What one plugin shows in Properties for one selection
/// (`HostApi::set_selection_properties`).
#[cfg(not(target_arch = "wasm32"))]
pub(super) struct PluginSelectionProperties {
    /// The selection it was given for: its revision and its fingerprint. A
    /// new selection shows before its revision is counted, so one of them
    /// alone would let old rows stand under other objects.
    pub(super) revision: u64,
    pub(super) fingerprint: u64,
    pub(super) sections: Vec<ocs_plugin_api::host::PropertySection>,
    /// Its editable rows (`HostApi::set_editable_selection_properties`).
    pub(super) editable: Vec<ocs_plugin_api::host::EditablePropertySection>,
    /// Where they stand (`HostApi::set_selection_properties_layout`).
    pub(super) layout: ocs_plugin_api::host::SelectionPropertiesLayout,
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
    pub(super) disabled_plugins: rustc_hash::FxHashSet<String>,
    /// The Properties rows plugins gave for a selection (API v86), by tab id
    /// and plugin id. Session state: never saved with the drawing.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) selection_properties: std::collections::BTreeMap<(u64, String), PluginSelectionProperties>,
    /// `(tab id, selection fingerprint)` last broadcast to V4 plugins, so
    /// `SelectionChangedV4` fires once per real change rather than per message.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) last_plugin_selection: Option<(u64, u64)>,
    /// `(tab id, geometry epoch)` last published to the V4 document view.
    /// Built-in edits bypass HostSession, so this is checked at message
    /// boundaries as well as after plugin-initiated writes.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) last_plugin_document: Option<(u64, u64)>,
    /// A save or a plot is waiting for plugins.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) settling: bool,
    /// The tab the plugins were last told is in front (`HostNotification::TabActivated`,
    /// API v65); `None` until they are told once.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) last_plugin_tab_in_front: Option<u64>,
    /// The tab and the state of its layers the plugins last heard of.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) last_plugin_layers: Option<(u64, u64)>,
    /// The plugin panels last told to their owner as being on screen.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) plugin_panels_on_screen: std::collections::BTreeSet<String>,
    /// External add-on packages found in the plugins folder, refreshed when the
    /// Plugin Manager opens.
    pub(super) external_plugins: Vec<crate::plugin::external::ExternalPlugin>,
    /// Ids of external packages actually loaded this session (a subset of
    /// `external_plugins` — compatible, with a library, dlopen'd at startup).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(super) loaded_plugin_ids: rustc_hash::FxHashSet<String>,
    /// The plugin each plugin tab of the ribbon belongs to, by the tab's id.
    pub(super) tab_owners: rustc_hash::FxHashMap<&'static str, String>,
    /// Installable release tags fetched per linked repo (for the dropdown).
    pub(super) repo_release_tags: rustc_hash::FxHashMap<String, Vec<crate::plugin::external::ReleaseInfo>>,
    /// The release tag currently selected per linked repo.
    pub(super) repo_selected_tag: rustc_hash::FxHashMap<String, String>,
    /// Repository currently shown in the Plugin Manager detail pane.
    pub(super) selected_plugin_repo: Option<String>,
    /// Last marketplace status / error line shown in the Plugin Manager.
    pub(super) marketplace_status: String,
}

/// Pointer work owed to a later frame: hover dwell, coalesced moves, box previews and the Properties rebuild.
pub(crate) struct PointerPulses {
    /// Monotonic count of hover-dwell arming moves: any cursor move since
    /// the recorded pick (including moving away and back to the same
    /// point) invalidates the pick-skip above.
    pub(super) hover_move_seq: u64,
    /// Pending rollover hit-test. Each idle cursor move stashes
    /// `(last_move_at, point, tab)` here and clears the live highlight;
    /// `HoverDwellTick` runs the pick once the cursor has been still for
    /// `HOVER_DWELL_MS`. Skipping the pick mid-stroke avoids the per-frame
    /// O(N) wire+hatch+mesh sweep that froze the cursor on large drawings.
    pub(super) hover_dwell: Option<HoverDwell>,
    /// When a moving cursor may next run the rollover pick, so the highlight
    /// follows the pointer instead of waiting for it to stop. Spaced like the
    /// moving snap pass: `SNAP_MOVING_MS`, or four times the last pick's cost.
    pub(super) hover_pick_due: iced::time::Instant,
    /// The pointer position a coalesced move withheld, with its tab.
    ///
    /// Nothing used to drop a pointer move: every position the mouse reported
    /// was answered in full, which on a large drawing costs ~15 ms against a
    /// mouse that reports every few. The queue could then only grow — a
    /// measured drag spent 13.5 s over seven frames working through 986
    /// positions the cursor had long left. A superseded position is overwritten
    /// here unanswered, and `MoveCoalesceTick` answers the last one.
    pub(super) move_owed: Option<(iced::Point, usize)>,
    /// Latest box-preview position awaiting a frame, and its tab.
    pub(super) box_preview_pending: Option<(iced::Point, usize, u64)>,
    /// Tab whose Properties panel rebuild was deferred off the commit event
    /// (a huge selection's build can take ~100 ms). Drives the
    /// `PropertiesRefreshTick` frame subscription; cleared when it runs.
    pub(super) properties_refresh_pending: Option<usize>,
    /// Adaptive earliest time for the next expensive preview calculation.
    pub(super) box_preview_due: Option<Instant>,
    pub(super) box_preview_cache: Option<BoxPreviewCache>,
    /// When the next full pointer-move pass may run, set only after a pass
    /// expensive enough to be worth coalescing (`MOVE_COALESCE_FROM_MS`).
    /// `None` means every move runs its pass, as before.
    pub(super) move_pass_due: Option<Instant>,
    /// Moves withheld since the last answered pass, reported with it under
    /// `PERF=1`: each one is a pass that used to be paid for in full and
    /// thrown away, so this is the queue that is no longer forming.
    pub(super) move_withheld: u32,
}

/// Object snap tracking in progress.
pub(crate) struct ObjectTracking {
    /// Active OTRACK alignment `(tracking_point, unit_direction)` when the
    /// cursor is on a tracking ray. Lets a typed distance place a point along
    /// the ray from the tracking point (issue #69). `None` when not aligned.
    pub(super) otrack_active: Option<(glam::DVec3, glam::DVec3)>,
    /// The vector `otrack_active` crosses, when the lock is the meeting of two
    /// tracking vectors. Drawn beside the first so the user can see that the
    /// point is their intersection; a typed distance still runs along
    /// `otrack_active` alone. `None` for a single-ray alignment. (#1313)
    pub(super) otrack_cross: Option<(glam::DVec3, glam::DVec3)>,
    /// Active OTRACK ray kind, separate from typed-distance geometry.
    pub(super) otrack_kind: Option<crate::snap::TrackingKind>,
}

/// The Drafting Settings dialog's working copy.
pub(crate) struct DraftingSettingsUi {
    pub(super) drafting_settings_state: Option<crate::ui::window::drafting_settings::DraftingSettingsState>,
    pub(super) drafting_settings_saved: Option<crate::ui::window::drafting_settings::DraftingSettingsState>,
    pub(super) drafting_settings_close_confirm: bool,
    /// Whether Ortho mode was temporarily suppressed by a command (e.g. RECTANG).
    pub(super) rect_suppressed_ortho: bool,
    /// Orthogonal drawing constraint (F8): constrains picks to 0°/90°/180°/270°.
    pub(super) ortho_mode: bool,
    /// The active view's snap and grid spacing. The drawing keeps it, for each
    /// viewport: change it with `set_view_spacing`.
    pub(super) spacing: crate::scene::ViewSpacing,
    /// The UCS a dynamic UCS replaced, by tab id, restored when that tab's
    /// command ends.
    pub(super) dynamic_ucs_restore: Option<(u64, Option<document::tables::Ucs>)>,
}

/// The status bar's popups and menus, the polar picker and the cycling badge.
pub(crate) struct StatusUi {
    /// True while the polar-tracking angle picker is open.
    pub(super) polar_popup_open: bool,
    /// Live text of the polar picker's custom-angle field.
    pub(super) polar_custom_input: String,
    /// Live text of the scale menu's own-scale field.
    pub(super) viewport_scale_input: String,
    /// True while the status-bar customization menu is open.
    pub(super) statusbar_menu_open: bool,
    /// True while the drawing-units picker is open.
    pub(super) units_popup_open: bool,
    /// True while the Isolate pill's action menu is open.
    pub(super) isolate_popup_open: bool,
    /// Hide a status-menu tooltip after its root is clicked; reset when the
    /// pointer leaves the root for the opened menu.
    pub(super) status_menu_tooltip_hidden: bool,
    /// The drawing tab and the cursor (canvas pixels) the steps below were
    /// found at; `None` where there is nothing to cycle.
    pub(super) cycle_point: Option<(u64, Point)>,
    /// The overlapping objects under the cursor, top first: what Tab,
    /// Shift+Tab and Shift+Space cycle through. The badge shows at two.
    pub(super) cycle_hits: Vec<document::Handle>,
    /// The vertices in reach of the cursor, which the cycle goes on to after
    /// the objects.
    pub(super) cycle_vertices: Vec<CycleVertex>,
    /// The parts of the objects under a held Ctrl, which Tab steps through
    /// instead of the objects.
    pub(super) cycle_parts: Vec<CycleVertex>,
    /// The camera generation and geometry epoch those vertices belong to.
    pub(super) cycle_vertices_at: (u64, u64),
    /// Which status-bar pills the user has chosen to show (persisted).
    pub(super) statusbar_config: crate::ui::statusbar::statusbar_config::StatusBarConfig,
    /// Frame-budget HUD (Phase 5.3): overlays the last wire re-tessellation
    /// cost and the shared performance trace on the active viewport. Toggled
    /// by the `PERF` command.
    pub(super) perf_hud: bool,
    /// MODEMACRO, the DIESEL string the status bar shows (session only).
    pub(super) modemacro: String,
}

/// The Start page's section, action width and templates.
pub(crate) struct StartPageUi {
    /// Which Start-page section is shown when the page is too narrow for all
    /// three side by side and falls back to a tab bar.
    pub(super) start_section: StartSection,
    /// Widest natural single-row width of the Start-page action buttons,
    /// measured by `WrapFlow` so side lists collapse before those buttons wrap.
    pub(super) start_action_w: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// The start page's template list, while it is open: the drawing
    /// templates beside the default one.
    pub(super) start_templates: Option<Vec<std::path::PathBuf>>,
    /// When a date field's calendar last closed on its own dismiss (a click
    /// beside it, or Escape, which the calendar does not keep to itself).
    pub(crate) calendar_dismissed: Option<iced::time::Instant>,
}

/// The web host: autosave and the session it restores.
pub(crate) struct WebState {
    /// One web autosave round is running; ticks that fire while it lasts are
    /// dropped instead of queued (the next interval retries).
    #[cfg(target_arch = "wasm32")]
    pub(super) web_autosave_in_flight: bool,
    /// Web autosave storage already reported a failure — stay quiet until a
    /// round succeeds again, so a full quota does not spam every tick.
    #[cfg(target_arch = "wasm32")]
    pub(super) web_autosave_warned: bool,
    /// Crash-recovery snapshots found at boot (newest first) that the restore
    /// prompt still has to offer, one at a time.
    #[cfg(target_arch = "wasm32")]
    pub(super) web_autosave_pending: Vec<crate::io::web_autosave::WebAutosaveEntry>,
    /// Snapshots a "Restore all" click still expects to settle (opened,
    /// failed, cancelled, unreadable, or rejected by the open queue). Each
    /// settle funnels through `queue_next_web_autosave_prompt`, which counts
    /// this down; reaching zero arms `web_session_focus_pending`.
    #[cfg(target_arch = "wasm32")]
    pub(super) web_autosave_restore_all_remaining: usize,
    /// A Restore-all batch finished settling — apply the remembered
    /// session's active tab at the next message boundary, after the last
    /// restored open has actually inserted its tab (`web_autosave_opened`
    /// runs before that insertion, so applying there would pick against a
    /// tab list still missing the last restore).
    #[cfg(target_arch = "wasm32")]
    pub(super) web_session_focus_pending: bool,
    /// The tab list the previous session remembered (localStorage), loaded
    /// after the boot autosave scan. Advisory only: it feeds the restore
    /// modal's session line and the post-restore tab selection — nothing is
    /// ever auto-opened from it.
    #[cfg(target_arch = "wasm32")]
    pub(super) web_session: Option<crate::io::web_session::WebSession>,
    /// The snapshot whose recovered open is in flight: `(autosave key,
    /// open id)`. The OPFS copy is the only one, so it is deleted only
    /// once the open with exactly that id succeeds — identity, never the
    /// display name (same-named files share one stored copy on web).
    #[cfg(target_arch = "wasm32")]
    pub(super) web_autosave_consumed: Option<(String, u64)>,
    /// Autosave keys a web save wanted to remove while a snapshot round was
    /// still writing (the round's late write would resurrect the snapshot
    /// with a fresh mtime); the removes run when the round finishes.
    #[cfg(target_arch = "wasm32")]
    pub(super) web_autosave_clear_after: Vec<String>,
}

/// Point clouds' attach and colour map, the point tools and the Point Style dialog.
pub(crate) struct PointUi {
    pub(super) point_cloud_attach: Option<crate::ui::window::pdf_dialogs::PointCloudAttachState>,
    /// The read that the -POINTCLOUDATTACH file name prompt started: the
    /// tab and the file. A failed read ends that command when it ends.
    pub(super) point_cloud_prompt_read: Option<(u64, std::path::PathBuf)>,
    /// The files of the clouds kept in memory for the open drawings.
    pub(super) held_clouds: std::collections::HashSet<std::path::PathBuf>,
    pub(super) point_cloud_color_map: Option<crate::ui::window::pdf_dialogs::PointCloudColorMapState>,
    /// The windows of the Create Points tools.
    pub(super) point_tools: commands::point_tools::PointTools,
    /// The name asked of the COGO point a command is making.
    pub(crate) point_name: civil::PointName,
    /// PDSIZE text buffer for the Point Style (DDPTYPE) dialog.
    pub(super) point_size_buf: String,
    /// Tab that owns the staged Point Style edits, so OK cannot write to a
    /// different document if the active tab changes while the dialog is open.
    pub(super) point_style_tab_id: Option<u64>,
    /// Staged PDMODE selection; the document is changed only when the dialog
    /// is accepted.
    pub(super) point_mode_buf: Option<i16>,
    /// The Point Style grid takes the arrow keys: on at open and after a
    /// click in the grid, off after a key in the size field.
    pub(super) point_style_keys_active: bool,
    /// Point Style size mode: `true` = relative to screen, `false` = absolute.
    /// Tracked separately from the PDSIZE sign so a size of 0 (sign-less) still
    /// remembers which radio is active.
    pub(super) point_size_relative: bool,
}

/// The command line window's history drag, move and text colour, and MTEXT typed at it.
pub(crate) struct CommandLineUi {
    /// Pointer state while the command-history panel's top edge is dragged.
    pub(super) command_history_resizing: bool,
    pub(super) command_history_drag_last: Option<Point>,
    pub(super) command_line_moving: bool,
    pub(super) command_line_width_resizing: bool,
    /// Editable Options buffer for the command-line text colour.
    pub(super) command_text_color_input: String,
    /// Return rich text to a suspended drawing command.
    pub(super) command_mtext_input: bool,
    /// Read-only editor buffer backing the command-line history dropdown, so
    /// the log can be drag-selected across lines and copied (issue #232).
    /// Rebuilt from the history each time the dropdown is opened.
    pub(super) history_content: iced::widget::text_editor::Content,
    /// The texts shown above the input, so that they can be selected.
    pub(super) recent_contents: Vec<iced::widget::text_editor::Content>,
    /// The object of a LIST result lit in the drawing from the history.
    pub(super) lit_history_object: Option<document::Handle>,
}

/// Around the MTEXT editor: its dialog, find settings, clicks and clipboard.
pub(crate) struct MtextUi {
    /// The Paragraph, Column Settings, Background Mask or Find and Replace
    /// window the Text Editor tab opened.
    pub(super) mtext_dialog: Option<crate::ui::window::mtext_dialogs::MTextDialog>,
    /// The text editor's Find and Replace options, kept between openings:
    /// match case, whole words, wildcards, diacritics, half/full width.
    pub(super) mtext_find_prefs: Option<[bool; 5]>,
    /// MText preview click tracking for double-click (select word) / triple-click
    /// (select all): the previous click's time + visible offset, and the run
    /// length of quick same-spot clicks (1..=3).
    pub(super) mtext_click_time: Option<Instant>,
    pub(super) mtext_click_off: usize,
    pub(super) mtext_click_count: u8,
    /// The last text copied in the MTEXT editor: its plain text (what the
    /// system clipboard got) and the same characters as formatted MTEXT, so
    /// pasting it back keeps superscript, fractions and formatting.
    pub(super) mtext_clipboard: Option<(String, String)>,
}

/// The block dialogs: picker, definition, editor picker, Save As, visibility, lookup and properties table.
pub(crate) struct BlockDialogs {
    /// A property list closed itself a moment ago. The overlay reports Escape
    /// before the global shortcut repeats it, so the repeat is dropped instead
    /// of clearing the selection the list was opened for.
    pub(super) block_picker_dismissed: bool,
    /// Working copy of the Block Definition dialog; `None` while it is closed.
    pub(super) block_definition: Option<crate::ui::window::block_definition::BlockDefinitionState>,
    /// The block the Block Definition dialog defines with "Open in block
    /// editor" on; it opens once the definition is committed.
    pub(super) block_definition_open_editor: Option<String>,
    pub(super) block_edit_picker: Option<crate::ui::window::block_edit_picker::State>,
    pub(super) block_save_as: Option<crate::ui::window::block_save_as::State>,
    pub(super) block_visibility: Option<crate::ui::window::block_visibility::State>,
    pub(super) block_lookup: Option<crate::ui::window::block_lookup::State>,
    pub(super) block_properties_table: Option<crate::ui::window::block_properties_table::State>,
    pub(super) block_visibility_mode: bool,
    pub(super) block_editor_settings: Option<crate::ui::window::block_editor_settings::State>,
    pub(super) block_cycle_order: Option<crate::ui::window::block_cycle_order::State>,
    pub(super) block_dependency_cache: std::cell::RefCell<Option<block_feedback::DependencyCache>>,
    /// Last time block-usage was flushed to disk (debounce per 2.4).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) block_usage_last_persist: Option<std::time::Instant>,
    /// Docked Insert Block panel state (search, preview size, cached thumbnails).
    pub(crate) block_palette: crate::ui::window::block_palette::BlockPalette,
    /// Open dynamic-block visibility-state dropdown.
    pub(super) visibility_popup: Option<visibility::VisibilityPopup>,
    /// Ticket of the latest background block-library drawing scan.
    pub(in crate::app) library_read_ticket: u64,
    /// Ticket of the latest background external block load (insert or redefine).
    pub(in crate::app) external_block_read_ticket: u64,
}

/// Which panels and palettes are shown.
pub(crate) struct PanelsShown {
    /// Show grid lines in the viewport (F7).
    pub(super) show_grid: bool,
    /// Whether the Properties panel is shown on the left (PROPERTIES).
    pub(super) show_properties: bool,
    /// The Layer Manager pallet (LAYERS) is open.
    pub(crate) show_layers: bool,
    /// Whether the Graphic Attributes palette is shown (GRAPHICATTRIBUTES).
    pub(super) show_graphic_attributes: bool,
    /// The Command History pallet is open.
    pub(crate) show_command_history: bool,
    /// Docked Insert Block panel visibility.
    pub(crate) show_block_palette: bool,
    /// Docked Tool Palettes panel visibility (TOOLPALETTES / TP).
    pub(crate) show_tool_palettes: bool,
    /// Authoring palette preference, visible only in a Block Editor session.
    pub(super) show_authoring_palettes: bool,
    pub(super) show_parameters_manager: bool,
    /// Node graph overlay over the viewport.
    pub(crate) show_node_graph: bool,
    /// Docked External References panel visibility (EXTERNALREFERENCES).
    pub(crate) show_external_references: bool,
    /// Whether the Browser panel is shown. Off until BROWSER opens it, so
    /// the default layout is unchanged for existing users.
    pub(crate) show_browser: bool,
    /// Whether the document file tabs are shown at the top (FILETAB).
    pub(super) show_file_tabs: bool,
    /// Whether the layout/paper-space tabs are shown at the bottom (LAYOUTTAB).
    pub(super) show_layout_tabs: bool,
    /// The layout tabs stay on one row, which scrolls.
    pub(super) layout_tabs_one_row: bool,
    /// Whether the floating Table Cell panel comes up with picked cells.
    pub(super) show_table_cell_panel: bool,
}

/// Work the application owes once something else finishes: a variable to set, saves held back, grips to rearm, startup modals.
pub(crate) struct PendingWork {
    /// Set to the variable name after a bare system-variable query (e.g. a lone
    /// `MIRRTEXT`) — the next command-line entry is its new value, empty keeps
    /// the current one.
    pub(super) pending_setvar: Option<String>,
    /// The last MASSPROP report, until its question is answered.
    pub(super) massprop_report: commands::massprop::MassPropReport,
    /// Grip-declaration re-arms queued by strike tear-downs: the reap tick
    /// re-dispatches `SelectionChanged` (dedup cleared) once the plugin is
    /// visible again, so its declared grips come back without human
    /// intervention.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) pending_plugin_grips_rearm: std::collections::BTreeSet<String>,
    /// Click result retained until the command accepts its point.
    pub(super) pending_click_snap: Option<(
        crate::snap::SnapResult,
        Option<crate::scene::viewport_ref::ViewportFrame>,
    )>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) pending_native_thumbnail_save: Option<PendingNativeThumbnailSave>,
    #[cfg(target_arch = "wasm32")]
    pub(super) pending_web_thumbnail_save: Option<PendingWebThumbnailSave>,
    pub(super) pending_startup_modals: std::collections::VecDeque<ModalKind>,
    /// The save held back while that modal asks.
    pub(super) pending_conversion_save: Option<PendingConversionSave>,
    pub(super) pending_ifccad_alpha_save: Option<PendingConversionSave>,
    /// Third-party native plugins blocked at startup/discovery awaiting first-load
    /// consent or re-consent after an on-disk binary change.
    pub(super) pending_plugin_approvals: Vec<crate::plugin::external::PendingPluginApproval>,
    pub(super) pending_command_editor_text: Option<String>,
    /// Drawings handed to us by other launches while `opening` was busy.
    /// `opening` is a single slot that a second `OpenPathPicked` would
    /// overwrite, and `on_file_opened` drops any result arriving once it is
    /// clear — so overlapping opens silently lose documents. Selecting several
    /// drawings in a file manager produces exactly that (one process per file,
    /// all arriving at once), which makes this queue load-bearing, not polish.
    pub(crate) pending_opens: std::collections::VecDeque<PathBuf>,
    pub(crate) pending_startup_script_lines: Vec<String>,
    // ── Unsaved-changes dialog ────────────────────────────────────────────
    /// Set when the user tries to close a tab or quit while there are unsaved changes.
    pub(super) pending_close: Option<PendingClose>,
    /// The choices and progress of the list of drawings shown at quit.
    pub(crate) quit_list: QuitList,
    pub(super) pending_block_close: Option<(u64, block_editor::BlockEditContinuation, usize)>,
    /// Stable document ids waiting to be closed by "Close All" or
    /// "Close All Other Drawings". Dirty drawings pause this queue at the
    /// existing unsaved-changes dialog and resume after Save or Discard.
    pub(super) pending_tab_closes: std::collections::VecDeque<u64>,
    /// Destination leases held while Save As workers are active.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) pending_save_leases: std::collections::HashMap<u64, crate::io::edit_lock::EditLease>,
    /// Locked-file failure currently shown in the recovery dialog.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) pending_save_failure: Option<PendingSaveFailure>,
    /// Save stopped because the drawing changed outside this editor.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) pending_external_change: Option<PendingExternalChange>,
    /// CHSPACE from paper space waiting for its target viewport: the objects.
    pub(super) chspace_pending: Option<Vec<document::Handle>>,
    /// ALIGNSPACE between its model and paper halves: the viewport and the
    /// model points picked in it.
    pub(super) alignspace_pending: Option<(document::Handle, Vec<glam::DVec2>)>,
    /// Defer the ISOLINES mesh rebuild until the slider is released.
    pub(super) isolines_awaiting_regen: bool,
    /// `true` after a bare `VPORTS` in model space — the next command-line
    /// entry is treated as the tiled-config option (SIngle/2H/2V/4).
    pub(super) awaiting_vports: bool,
}

/// Data links and data extraction.
pub(crate) struct DataLinks {
    /// The Data Link Manager was opened by Link Cell: its link feeds the
    /// picked cells when it closes.
    pub(super) data_link_cell_target: bool,
    pub(super) data_link_manager: crate::ui::window::annotation_data::DataLinkManagerState,
    pub(super) data_link_parent_table: bool,
    pub(super) data_extraction: crate::ui::window::annotation_data::DataExtractionState,
}

pub(crate) use crate::ui::window::alias_editor::AliasEditor;

pub(crate) use crate::ui::style::tablestyle::TableStyleManager;

pub(crate) use crate::ui::style::mlstyle::MlineStyleDialog;

/// A preview is scoped to one dialog selection and drawing revision.
#[derive(Default)]
pub(crate) struct SavePreview {
    pub(super) request: u64,
    pub(super) owner: Option<(u64, u64, u64)>,
    pub(super) pending: bool,
    pub(super) error: Option<String>,
    pub(super) losses: Vec<String>,
    pub(super) source_format: Option<String>,
    pub(super) expanded: bool,
    pub(super) confirmed: bool,
}

/// Only a successful write establishes a baseline for subsequent saves.
#[derive(Clone, Debug)]
pub(crate) struct SaveReview {
    pub(super) destination: std::path::PathBuf,
    pub(super) version: document::DxfVersion,
    pub(super) losses: Vec<String>,
}

/// The Save dialog and the save jobs it starts.
pub(crate) struct SaveDialogState {
    pub(super) preview: SavePreview,
    pub(super) cad_version: String,
    /// Web: whether the save in flight came from a plain Save
    /// (Save/QSAVE or the save-before-close flow), so the tab's retained
    /// File System Access handle (see io::fs_access) may be written
    /// through directly; Save As opens the dialog modal and must re-pick.
    /// Set true by `save_with_default_format`, false by
    /// `open_save_dialog_window`.
    #[cfg(target_arch = "wasm32")]
    pub(super) save_plain_reuse_fs_handle: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) save_job_serial: u64,
    // ── Custom Save-As dialog ─────────────────────────────────────────────
    /// OS window for the custom Save As dialog.
    /// Currently selected format string, e.g. "DWG 2013".
    pub(super) save_dialog_format: String,
    pub(super) ifccad_storage: document::ifccad::IfccadStorage,
    /// Browser serialization and file picking can outlive the modal.
    #[cfg(target_arch = "wasm32")]
    pub(super) pending_storage: std::collections::HashMap<u64, document::ifccad::IfccadStorage>,
    /// Editable filename (without path), e.g. "drawing.dwg" — seeds the native
    /// OS save dialog's default name (native) or the download name (web).
    pub(super) save_dialog_filename: String,
    /// True when triggered from the unsaved-changes flow.
    pub(super) save_dialog_for_unsaved: bool,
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
    pub(super) auto_constrain_saved: Option<settings::AutoConstrainSettings>,
    pub(super) auto_constrain_selected_row: usize,
    pub(super) auto_constrain_distance_input: String,
    pub(super) auto_constrain_angle_input: String,
}

/// The Hatch panel: its drafts, preferences and the boundary warning.
pub(crate) struct HatchUi {
    /// The Hatch panel's numbers as typed.
    pub(super) hatch_drafts: crate::ui::window::hatch_panel::Drafts,
    /// HATCH / GRADIENT start with the boundary method and draw mode used
    /// last.
    pub(super) hatch_prefs: crate::modules::draw::draw::hatch::HatchPrefs,
    /// seTtings showed the Hatch panel for the running HATCH / GRADIENT,
    /// even with HPDLGMODE 0.
    pub(super) hatch_panel_shown: bool,
    /// The Hatch boundary warning window.
    pub(super) hatch_boundary_warning: Option<crate::ui::window::hatch_dialogs::BoundaryWarningState>,
    /// The command being dispatched was typed with a leading `-` that its
    /// alias takes off: -HATCH starts at the internal point prompt, and
    /// -MTEXT reads its text on the command line.
    pub(super) hatch_dash_start: bool,
}

pub(crate) use crate::ui::window::xref_manager::XrefUi;

/// What Clean Screen hid, to show it again.
pub(crate) struct CleanScreenSaved {
    /// Properties opened on top of clean screen (Ctrl+1 while it is on).
    pub(super) clean_screen_properties: bool,
    pub(super) clean_screen_layers: bool,
    pub(super) clean_screen_parameters_manager: bool,
    pub(super) clean_screen_authoring_palettes: bool,
    pub(super) clean_screen_tool_palettes: bool,
    /// Clean-screen mode: hide ribbon and side panels for a full canvas.
    pub(super) clean_screen: bool,
}

/// The layout list, its manager and renames.
pub(crate) struct LayoutUi {
    /// True while the leftmost hamburger's Model/layout list dropdown is open.
    pub(super) layout_list_open: bool,
    /// Inline rename state: (original_name, current_edit_value).
    pub(super) layout_rename_state: Option<(String, String)>,
    // ── Layout Manager Panel ──────────────────────────────────────────────
    pub(super) layout_manager_selected: String,
    pub(super) layout_manager_rename_buf: String,
    /// Up and Down in the Layout Manager's list.
    pub(super) layout_manager_keys: crate::ui::list_keys::ListKeys,
    /// Show a lightweight notice until the next layout redraw.
    pub(crate) layout_settling: bool,
    /// Pane-move drag in progress: the source pane's tile index, armed by the
    /// controls-bar drag handle. On release over another pane the two swap.
    pub(super) pane_move_from: Option<usize>,
    /// A button pressed in a Model pane is still down. Whatever it drags stays
    /// with that pane, the active one.
    pub(super) pane_button_down: bool,
}

/// Annotation scales: the scale question, the monitor and the object-scale edit.
pub(crate) struct AnnotationScaleUi {
    /// The annotation scale asked for before a session's first annotative text.
    pub(super) anno_scale_prompt: Option<crate::ui::window::anno_scale_prompt::AnnoScalePrompt>,
    /// The annotation scale was asked for in this session.
    pub(super) anno_scale_asked: bool,
    /// A running MLEADER asks for the annotation scale once it has its
    /// first point.
    pub(super) anno_scale_after_first_point: bool,
    /// The entity the Annotation Object Scale dialog is editing (its per-object
    /// annotation-scale membership).
    pub(super) anno_object_scale_target: Option<document::types::Handle>,
    /// The other objects the dialog edits together with the target.
    pub(super) anno_object_scale_extra: Vec<document::types::Handle>,
    /// The Annotation Object Scale window's staged edits.
    pub(super) anno_object_scale: crate::ui::style::anno_object_scale::State,
    /// Add selected scales to existing annotative objects.
    pub(super) annotation_auto_scale: i8,
}

/// The object-snap popups and the snap marker settings they edit.
pub(crate) struct SnapUi {
    pub(super) snap_popup_open: bool,
    /// Editable Options buffer for the snap marker colour.
    pub(super) snap_marker_color_input: String,
    /// Edit buffer for the SNAPANG field on the Options Drafting page. Kept
    /// separate from `snap_angle_deg` so a half-typed angle is not parsed.
    pub(super) snap_angle_input: String,
    /// Pending object-snap pass while a command is active. Each cursor
    /// move stashes `(last_move_at, point, tab)` here; `SnapDwellTick`
    /// runs the full snap once the cursor has been still for `SNAP_DWELL_MS`.
    pub(super) snap_dwell: Option<SnapDwell>,
}

/// The Plot dialog and its preview.
pub(crate) struct PlotUi {
    /// The picture the Plot Preview window shows.
    pub(super) plot_preview: Option<iced::widget::image::Handle>,
    /// Raised by the Plot Preview's Fit button: the sheet fits back to the
    /// window after the user zoomed or panned it.
    pub(super) plot_preview_fit: u64,
    /// PREVIEW opened the Plot Preview, not the Plot dialog: closing it goes
    /// back to the drawing.
    pub(super) plot_preview_alone: bool,
    /// Pending model-space plot window (x0, y0, x1, y1) in world XY, or None.
    pub(super) plot_window: Option<(f64, f64, f64, f64)>,
    /// Sheet the Plot dialog opens with when the layout has no page setup;
    /// updated from every plot / apply so the next dialog remembers it.
    pub(super) plot_paper: crate::io::paper_catalog::PaperSize,
    pub(super) plot_orientation: crate::io::paper_catalog::Orientation,
    /// Backing state for the full Plot / Print dialog.
    pub(super) plot_dialog: crate::ui::window::plot::PlotDialogState,
    /// Snapshot of the dialog's settings taken when it opened, restored by the
    /// `<previous>` list entry.
    pub(super) plot_prev: Option<crate::ui::window::plot::PlotDialogState>,
    /// Tab/layout that last owned the Plot dialog. Reopening Plot in the same
    /// context keeps the user's last paper, scale, CTB and output choices
    /// instead of reapplying the layout page setup over them.
    pub(super) plot_prev_context: Option<(usize, String)>,
    /// The page setup that layout had when the dialog last read or wrote it.
    /// A layout whose setup changed since, or a new one under the name of one
    /// that was undone or deleted, is read again.
    pub(super) plot_context_setup: Option<document::objects::PlotSettings>,
    /// Printer whose capability reply is allowed to reconcile the current
    /// sheet. Set only after an explicit printer/page-setup choice; merely
    /// opening Plot must never replace the drawing's stored paper size.
    pub(super) plot_reconcile_printer_media: Option<String>,
    /// Full source settings behind the fields currently shown in Plot.
    pub(super) plot_setup_template: Option<document::objects::PlotSettings>,
    /// The layouts the page setup window was opened for, when several tabs
    /// were selected, and the id of their drawing.
    pub(super) setup_layouts: Option<SetupLayouts>,
}

/// See [`PlotUi::setup_layouts`].
pub(super) struct SetupLayouts {
    pub(super) tab: u64,
    pub(super) layouts: Vec<String>,
    /// The window closed for its own Pick Window, which has yet to start.
    pub(super) pick_starts: bool,
}

pub(crate) struct SelectionReport {
    pub(super) command: usize,
    pub(super) generation: u64,
    pub(super) handles: rustc_hash::FxHashSet<document::Handle>,
    pub(super) deferred: bool,
}

/// Selection state around the pick: filter popup, cycling, reprompts, the selection undo and named sets.
pub(crate) struct SelectionUi {
    /// True while the selection-filter type picker is open.
    pub(super) selection_filter_popup_open: bool,
    /// Selection cycling display mode; its negative value keeps the mode disabled.
    pub(super) selection_cycling: i16,
    /// A selection count was just reported: the step's prompt is shown again.
    pub(super) selection_reprompt: bool,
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
    pub(super) selection_revision_by_tab: rustc_hash::FxHashMap<u64, u64>,
    /// The Remove selection keyword: picks take objects out of the set instead
    /// of putting them in, until Add turns it off or the command ends. This is
    /// what Shift already does per-click, not PICKADD — PICKADD decides whether
    /// a pick *replaces* the set, so borrowing it here would wipe everything
    /// gathered so far rather than subtract one thing. (#596)
    pub(super) select_remove_mode: bool,
    pub(super) cycle_candidates: Option<SelectionCycle>,
    /// The object or vertex the selection cycle lit among those under the
    /// cursor: a click there picks it.
    pub(super) lit_cycle: Option<LitCycle>,
    /// Drawing defaults captured by ADDSELECTED before it adopts the template
    /// object's properties, restored when the launched draw command ends so
    /// ADDSELECTED doesn't permanently change CLAYER / CECOLOR / … (issue #239).
    pub(super) add_selected_restore: Option<AddSelectedRestore>,
    /// 'FILTER or 'QSELECT opened inside this command's "Select objects:";
    /// the dialogs hand their result to it (#2611).
    pub(super) transparent_select: Option<String>,
}

/// Editing a table in place: the cell editor, the popup and the cell settings it shows.
pub(crate) struct TableEditUi {
    /// The picked table cells' Cell Borders window.
    pub(super) table_cell_borders: Option<crate::ui::window::table_cell_dialog::CellBordersState>,
    /// The picked table cell's Cell Contents window.
    pub(super) table_cell_contents: Option<crate::ui::window::table_cell_dialog::CellContentsState>,
    /// The picked table cells' Cell Block window.
    pub(super) table_cell_block: Option<crate::ui::window::table_cell_dialog::CellBlockState>,
    /// The picked table cells' Cell Data Format window.
    pub(super) table_cell_format: Option<crate::ui::window::table_cell_dialog::CellFormatState>,
    /// A data format waiting on the invalid data type warning, and the
    /// cells whose values read as no such type.
    pub(super) table_cell_warning: Option<(
        crate::ui::window::table_cell_dialog::CellFormatState,
        Vec<String>,
    )>,
    /// A value typed into a cell that waits on the data type question.
    pub(super) table_cell_entry: Option<commands::table_cells::CellEntry>,
    /// The next cell step puts its value in without the data type question
    /// (the type was just changed to fit it).
    pub(super) table_cell_entry_typed: bool,
    pub(super) table_popup: Option<visibility::TablePopup>,
    pub(super) table_cell_editor: Option<table_cell_edit::TableCellEditor>,
    pub(super) table_edit_command_line: bool,
    // ── Annotation table/data dialogs ────────────────────────────────────
    pub(super) table_insert: crate::ui::window::annotation_data::TableInsertState,
}

/// The Layer Manager: filters, translator and import, column widths and the layer states it edits.
pub(crate) struct LayerManagerUi {
    /// Named layer filters (LAYERFILTER). A view over the layer table, so it is
    /// kept with the app rather than written to the drawing.
    pub(super) layer_filters: Vec<layer_filters::LayerFilter>,
    /// The layer-translator dialog's working state while it is open.
    pub(super) layer_translator: Option<crate::ui::window::layer_translator::State>,
    /// The Layer manager's import dialog while it is open.
    pub(super) layer_import: Option<layer_import::LayerImportState>,
    /// Ticket of the latest background layer-import file read.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) layer_import_read_ticket: u64,
    /// Layers awaiting a "delete non-empty layer(s)" confirmation: `(names,
    /// total object count)`. Set when the user deletes one or more layers that
    /// still have objects; the warning modal reads it, and confirming erases
    /// those objects too.
    pub(super) layer_delete_pending: Option<(Vec<String>, usize)>,
    /// Layer Manager Name column width in px, adjusted by the divider drag.
    pub(super) layer_name_col_w: f32,
    /// Widths of the Layer Manager columns the user sized (the rest keep
    /// their default).
    pub(super) layer_col_w: std::collections::HashMap<crate::ui::window::layers::LayerSortCol, f32>,
    /// Widths of Layer Walk's name and object-count columns.
    pub(super) layer_walk_col_w: [f32; 2],
    pub(super) layer_state: crate::ui::window::layer_state_manager::LayerStateEditor,
    /// What the last layer translation did, kept so the log can be written
    /// after the fact rather than forcing a path out of the user up front.
    pub(super) last_layer_translation: Option<crate::modules::draw::layers::laytrans::Report>,
    /// LAYERP is putting layers back; that change is not one to return to.
    pub(super) restoring_layer_previous: bool,
}

/// The PDF attach, password, SHX and import dialogs.
pub(crate) struct PdfDialogs {
    /// PDF dialogs' working copies; `None` while closed.
    pub(super) pdf_attach: Option<crate::ui::window::pdf_dialogs::PdfAttachState>,
    /// The Password Protected PDF window.
    pub(super) pdf_password: Option<crate::ui::window::pdf_password_dialog::PdfPasswordState>,
    pub(super) pdf_shx_dialog: Option<crate::ui::window::pdf_shx_dialog::ShxSettingsState>,
    pub(super) pdf_import_settings: Option<crate::modules::insert::pdf_import::PdfImportSettings>,
    pub(super) pdf_import_file: Option<crate::ui::window::pdf_dialogs::PdfImportFileState>,
}

/// The style managers' renames, stages and imports.
pub(crate) struct StyleManager {
    // ── Shared style-manager inline rename ────────────────────────────────
    /// Original name of the style currently being renamed inline (double-click
    /// a style name in any style manager). `None` when not renaming.
    pub(super) style_rename: Option<String>,
    /// Edit buffer for the inline rename text input.
    pub(super) style_rename_buf: String,
    /// The style manager the open rename belongs to.
    pub(super) style_rename_kind: Option<style_ops::StyleKind>,
    /// Active style-manager transaction. Edits mutate the document live for an
    /// in-dialog preview but only persist on Apply; closing without Apply
    /// restores this snapshot. `None` when no style manager is staging.
    pub(super) style_stage: Option<style_ops::StyleStage>,
    /// The transaction of the manager a child manager was opened from (the
    /// Text Style manager from the multileader style window): it goes on
    /// when the child closes.
    pub(super) style_parent_stage: Option<style_ops::StyleStage>,
    pub(super) style_import: Option<update::style_import::StyleImportDraft>,
    /// Up and Down in the list of each open manager, the Scale List too.
    pub(super) list_keys: rustc_hash::FxHashMap<ModalKind, crate::ui::list_keys::ListKeys>,
}

/// The Options dialog: its tab, parent and saved copy.
pub(crate) struct OptionsDialog {
    /// The dialog Options was opened from; it comes back when Options closes.
    pub(super) options_parent: Option<ModalKind>,
    /// A dialog opened from Options; Options comes back when it closes.
    pub(super) options_child: Option<ModalKind>,
    /// The Options window's commit point (see `options_session`).
    pub(super) options_saved: Option<options_session::OptionsSnapshot>,
    /// Restore Defaults was pressed; its confirmation is up.
    pub(super) options_restore_confirm: bool,
    /// The Options field behind `zoom_factor`. A text field is edited as
    /// text — cleared, half-typed — so the buffer is what the user sees and
    /// the value follows only once it parses.
    pub(super) zoom_factor_input: String,
    /// Editable Options buffer for the crosshair colour.
    pub(super) crosshair_color_input: String,
    /// The server that is being typed on the Open and Save page.
    pub(super) server_input: String,
    /// The search box above the Options pages.
    pub(super) search: String,
}

/// The in-canvas modal's frame: its offset, drag and resize.
pub(crate) struct ModalFrame {
    /// Pixel offset of the active modal from screen-centre (drag-to-move).
    /// Reset to zero whenever a modal closes so each dialog opens centred.
    pub(super) modal_offset: iced::Vector,
    /// Cursor position from the previous drag-move while the modal title bar is
    /// held; `None` before the first move of a drag.
    pub(super) modal_drag_last: Option<Point>,
    /// True while the modal title bar is held (a drag is in progress).
    pub(super) modal_dragging: bool,
    /// How far the user has dragged the modal's corner resize grip from the
    /// dialog's natural size (added to its measured width/height). Reset
    /// with `modal_offset` so every dialog opens at its own size.
    pub(super) modal_resize: iced::Vector,
    /// Last body size reported by the shared modal frame. Used for drag bounds
    /// and controls whose range follows the real, automatically measured width.
    pub(super) modal_content_size: Option<iced::Size>,
    /// True while the modal's corner resize grip is held.
    pub(super) modal_resizing: bool,
}

/// Mouse navigation in progress: held buttons, latches and the replay.
pub(crate) struct NavigationInput {
    /// The mouse buttons held over the view, for the navigation style.
    pub(super) nav_held: crate::app::settings::NavButtons,
    /// A left (`true`) or right button press a navigation style may turn
    /// into a drag: where it went down and the message it was, replayed as a
    /// click when the button comes up without a drag.
    pub(super) nav_pending: Option<(bool, iced::Point, Message)>,
    /// The left/right buttons whose release navigation keeps for itself.
    pub(super) nav_claimed: crate::app::settings::NavButtons,
    /// The navigation drag under way was started by the left or right
    /// button (or a Touchpad modifier), not the middle one.
    pub(super) nav_drag_by_button: bool,
    /// Where the middle button went down, to tell a click from a drag.
    pub(super) nav_middle_press: Option<iced::Point>,
    /// Where the right button went down during a middle drag (CATIA zoom).
    pub(super) nav_right_press: Option<iced::Point>,
    /// CATIA: a right click during the middle drag made it zoom.
    pub(super) nav_zoom_latched: bool,
    /// A pending press is being replayed through the normal path.
    pub(super) nav_replay: bool,
    /// Multi-finger gestures on a touch screen.
    pub(super) touch: crate::input::touch::TouchGestures,
    /// Where the drawing area sits in the window, learned from a lone finger.
    pub(super) touch_offset: Option<iced::Vector>,
    #[cfg(target_os = "android")]
    pub(super) pinch_anchor: Option<(usize, glam::DVec3)>,
}

/// Grip editing: the hovered and dragged grips, their originals and previews.
pub(crate) struct GripEditing {
    /// Grip the cursor is currently dwelling on. Set when the cursor
    /// stops within `GRIP_THRESHOLD_PX` of a grip; cleared when it
    /// drifts away. The instant lets `ViewportMove` detect when the
    /// dwell crosses the popup-open threshold.
    pub(super) grip_hover: Option<GripHover>,
    /// Open multi-functional grip popup. Persists across mouse moves
    /// until dismissed (click outside, ESC, cursor leaves the grip).
    pub(super) grip_popup: Option<GripPopup>,
    pub(super) grip_pending: Option<GripPendingValue>,
    /// A leader line just added via the "Add Leader" grip menu whose arrow is
    /// being placed (follows the cursor). `(entity handle, new-arrow grip id)`.
    /// Esc before the placement click removes it again.
    pub(super) grip_add_provisional: Option<(document::Handle, usize)>,
    /// Ctrl cycle of a hot polyline grip (Stretch, Add Vertex, and Remove
    /// Vertex or Convert to Arc/Line).
    pub(super) grip_ctrl_cycle: Option<GripCtrlCycle>,
    /// Space stepping a hot grip through Stretch, Move, Rotate, Scale and
    /// Mirror: the grip it started from and the mode whose command runs.
    pub(super) grip_mode_cycle: Option<GripModeCycle>,
    /// Handles hidden from the base tessellation during an in-progress grip
    /// drag. The edited entities are shown in the overlay until commit.
    pub(super) grip_preview_handles: Vec<document::Handle>,
    /// Snapshots of edited entities taken at the start of a grip drag. The drag
    /// mutates the document live, so Escape restores this group atomically.
    pub(super) grip_originals: Vec<(document::Handle, document::EntityType)>,
    /// Solid-history objects paired with their owning entity before a grip drag.
    pub(super) grip_history_originals: Vec<(
        document::Handle,
        Vec<(document::Handle, document::objects::ObjectType)>,
    )>,
    /// Document dirty state before the live grip mutation began.
    pub(super) grip_dirty_before: Option<bool>,
    /// Where the press that picked up the active grip went down: released
    /// near it, the press was a click and the grip stays hot for a second
    /// click to place it.
    pub(super) grip_engage_press: Option<Point>,
    /// The grip was just clicked and the pointer has not left it yet: the
    /// crosshairs and the edited point stay on the grip, as while hovering.
    pub(super) grip_held: bool,
    /// The pointer has been further from the start of the active grip than
    /// object snap reaches. From then on that start is a point to snap to like
    /// the others of the shape; before, it would hold a grip just picked up.
    pub(super) grip_left_start: bool,
    /// A point an MTP / M2P modifier resolved while a grip was hot: the next
    /// grip placement uses it instead of the typed or cursor point.
    pub(super) grip_point_override: Option<glam::DVec3>,
    /// Frozen pre-drag wire geometry used only as a visual/reference snapshot.
    ///
    /// It is deliberately NOT added to normal snap candidates: the live entity is
    /// hidden while dragging and this copy only preserves its original appearance
    /// and provides edge directions when the engaged grip is acquired for OTRACK.
    pub(super) grip_reference_wires: Vec<crate::scene::model::wire_model::WireModel>,
    pub(super) grip_snap_cache: Option<Box<crate::scene::GripSnapCache>>,
    /// Drag-start snapshot of the dragged entity's SDF glyph quads. A whole-
    /// entity text move slides these each frame (translating the already-shaped
    /// glyphs) instead of re-tessellating the run every cursor move (issue #316).
    pub(super) grip_text_verts: Vec<crate::scene::pipeline::text_gpu::TextVertex>,
    /// True when the current grip drag is a rigid whole-entity move of pure text
    /// (TEXT / MTEXT, no wire geometry, insertion grip) — the case where the
    /// glyphs can just be slid. A reshape grip (e.g. an MTEXT width handle) or an
    /// entity with wires re-tessellates instead so the preview stays exact.
    pub(super) grip_text_slide: bool,
    /// True when every dragged entity rides a group centre grip (a pure
    /// translation of whole entities): each move then slides the drag-start
    /// wires instead of re-tessellating every member (long MTEXT notes made
    /// this hundreds of milliseconds per cursor move).
    pub(super) grip_rigid_translate: bool,
    /// A rigid group drag whose members draw only as wires and glyphs: the
    /// document is left at `grip_rigid_doc_world` while the preview slides,
    /// so the cached base frame is reused on every move. Written once by
    /// `flush_rigid_grip_drag` before the edit is placed.
    pub(super) grip_rigid_deferred: bool,
    pub(super) grip_rigid_doc_world: glam::DVec3,
    /// The fills (hatches, solids, fills inside block references) of a
    /// deferred rigid drag, built once at drag start: each move slides
    /// copies of them instead of rebuilding them from the document.
    pub(super) grip_rigid_hatches: std::sync::Arc<Vec<crate::scene::model::hatch_model::HatchModel>>,
}

/// The scale list: the popup, the manager's rows and their edits.
pub(crate) struct ScaleListDialog {
    pub(super) scale_popup_open: bool,
    // ── Annotation-scale Manager ──────────────────────────────────────────
    pub(super) scale_manager_selected: String,
    pub(super) scale_manager_paper_buf: String,
    pub(super) scale_manager_drawing_buf: String,
    /// The scale the Edit card edits (double-click or Edit...), + the name
    /// buffer; the card adds a new scale when `scale_edit_adding`.
    pub(super) scale_rename: Option<String>,
    pub(super) scale_rename_buf: String,
    pub(super) scale_edit_adding: bool,
    /// The scale card's refusal (no name, a taken name, a bad ratio).
    pub(super) scale_edit_error: Option<String>,
    /// Every picked row of the scale list (Ctrl adds, Shift extends).
    pub(super) scale_manager_multi: Vec<String>,
    /// Delete asks whether to drop the picked scales not in use.
    pub(super) scale_delete_asking: bool,
    /// The scale list window asks which default list Reset restores.
    pub(super) scale_reset_asking: bool,
    /// Open transaction for the scale manager — restored if the window closes
    /// without Apply, mirroring the style managers' staging.
    pub(super) scale_stage: Option<crate::app::style_ops::ScaleStage>,
}

/// The recent files list: files, pins, thumbnails and how many to keep.
pub(crate) struct RecentFiles {
    /// Recently opened files, newest first — backs the Start page panel.
    pub(super) recent_files: Vec<std::path::PathBuf>,
    /// How many of `recent_files`, from the top, are pinned.
    pub(super) recent_pinned: usize,
    /// How many recent files to keep (user-set on the Start page, persisted).
    pub(super) recent_limit: usize,
    /// Live text of the recent-limit input box (may differ from `recent_limit`
    /// mid-edit; applied on Enter). Kept in sync when the +/- buttons change it.
    pub(super) recent_limit_input: String,
    pub(super) recent_view: RecentView,
}

pub(crate) use crate::ui::window::print_all::PrintAll;
pub(crate) use crate::ui::window::multiplot::MultiPlotState;

/// The Enhanced Attribute Editor.
pub(crate) struct AttributeEditor {
    // ── Attribute editor dialog (ATTEDIT / double-click a block) ───────────
    /// INSERT whose attributes the editor modal is editing (`None` = closed).
    pub(super) attr_editor_handle: Option<document::Handle>,
    /// Block name shown in the editor's title bar.
    pub(super) attr_editor_block: String,
    /// Working copy of the block's attributes, in the same order as
    /// `Insert::attributes`. Each row carries the value plus the text-option and
    /// common-property fields the editor edits; written back on OK.
    pub(super) attr_editor_rows: Vec<crate::ui::window::attribute_editor::AttrRow>,
    /// Which editor tab is showing.
    pub(super) attr_editor_tab: crate::ui::window::attribute_editor::AttrTab,
    /// Highlighted attribute row driving the Text Options / Properties tabs.
    pub(super) attr_editor_selected: usize,
    /// Where the next field goes in the selected value's template; its end
    /// when unknown.
    pub(super) attr_editor_caret: Option<usize>,
    /// The editing session: what was last applied, for Cancel and Apply.
    pub(super) attr_editor_session: Option<attr_editor::AttrEditorSession>,
    /// A refused value, shown in the window.
    pub(super) attr_editor_error: Option<String>,
    /// "Keep the changes?" before Select block picks another block.
    pub(super) attr_editor_asking: bool,
    /// The field last typed in, checked when the cursor leaves it.
    pub(super) attr_editor_editing: Option<crate::ui::window::attribute_editor::AttrField>,
    /// Up and Down in the attribute list.
    pub(super) attr_editor_list_keys: crate::ui::list_keys::ListKeys,
}

pub(crate) use crate::ui::style::linetype::LinetypeManager;

pub(crate) use crate::ui::window::shortcuts::ShortcutEditor;

/// The Text Style manager: the selected style, its draft and the preview.
pub(crate) struct TextStyleManager {
    // ── TextStyle Font Browser ────────────────────────────────────────────
    pub(super) textstyle_selected: String,
    /// How many texts use each text style (ASCII-lowercase name), counted
    /// with the selected style's texts.
    pub(super) textstyle_counts: rustc_hash::FxHashMap<String, usize>,
    /// The list shows only the styles in use.
    pub(super) textstyle_in_use_only: bool,
    /// The list of the texts using the style is open.
    pub(super) textstyle_usage_open: bool,
    /// The preview's sample text; empty shows the default.
    pub(super) textstyle_sample: String,
    pub(super) textstyle_compare: String,
    /// Working copy of the selected style; written into the document before
    /// any list operation and on Apply.
    pub(super) textstyle_draft: text_style_draft::TextStyleDraft,
    /// A question or notice over the text style window.
    pub(super) textstyle_card: Option<crate::ui::style::textstyle::Card>,
    /// The text style whose actions (right click) show under it.
    pub(super) textstyle_context: Option<String>,
    pub(super) textstyle_font_picker: crate::ui::font_picker::FontPickerState,
    pub(super) textstyle_bigfont_picker: crate::ui::font_picker::FontPickerState,
    /// The texts of every text style (ASCII-lowercase name), for "Where
    /// used" and the summary before Apply. Texts do not change while the
    /// manager is open; Apply walks the drawing again.
    pub(super) textstyle_users: rustc_hash::FxHashMap<String, Vec<text_style_users::TextUser>>,
}

pub(crate) use crate::ui::style::tablestyle::TableStyleDialog;

pub(crate) use crate::ui::style::mleaderstyle::MleaderStyleDialog;

/// The Hyperlink dialog: the objects it edits and the link it shows.
pub(crate) struct HyperlinkDialog {
    /// Selection and staged values owned by the Properties hyperlink dialog.
    pub(super) hyperlink_editor_handles: Vec<document::Handle>,
    pub(super) hyperlink_editor_block: Option<(u64, document::Handle)>,
    pub(super) hyperlink_editor_url: String,
    pub(super) hyperlink_editor_description: String,
    pub(super) hyperlink_editor_mixed: bool,
    pub(super) hyperlink_editor_dirty: bool,
    pub(super) hyperlink_options: crate::ui::window::hyperlink_dialog::HyperlinkOptions,
}

/// The 3D mouse: its preferences and the navigation it is driving.
pub(crate) struct SpaceMouseState {
    pub(super) spacemouse_paused: bool,
    pub(super) spacemouse_focused: bool,
    pub(super) spacemouse_details: bool,
    pub(super) spacemouse_was_moving: bool,
    pub(super) spacemouse_pivot: Option<(crate::input::spacemouse::Target, glam::DVec3)>,
    pub(super) spacemouse_selection: navigation::SelectionCache,
    pub(super) spacemouse: crate::input::spacemouse::Service,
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
    pub(super) quad_open_target: Option<crate::ui::popup::quad_menu::QuadTarget>,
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
    pub(super) plugin_grip_hover: Option<crate::plugin::grip_points::PluginGripHover>,
    /// Delivery bookkeeping for the active custom-grip drag (API v12):
    /// every out-of-process phase is issued without waiting and collected
    /// at pump ticks — the UI loop never blocks on plugin answers.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) plugin_grip_deliveries: crate::plugin::grip_points::PluginGripDeliveries,
    /// A timed grip pump pass is already on its way.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) plugin_grip_pump_armed: bool,
    /// The visual-only live-geometry phase of the active custom-grip drag
    /// (API v12): stashed originals of the entities the plugin's move
    /// answers are swapping in; restored byte-identically before the settle
    /// (and on cancel), never a history step of their own.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) plugin_grip_live_originals: Vec<(document::Handle, document::EntityType)>,
    /// The descriptor-backed grip drag's host state (API v14, additive):
    /// Some while a drag re-derives its Begin answer's live design per
    /// coalesced cursor move. Data-only; the machinery lives in the
    /// native-only drag lifecycle (`update/plugin_grips.rs`). Configured
    /// out on wasm together with the machinery: the type names the host
    /// module's wire types, which the wasm build does not compile.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) plugin_grip_descriptor_drag: Option<crate::plugin::grip_points::DescriptorGripDrag>,
    /// The grip-settle watchdog floor: [`SETTLE_WATCHDOG`] in production;
    /// tests lower it to exercise the strike ledger with millisecond
    /// budgets instead of real seconds.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) plugin_grip_settle_watchdog: std::time::Duration,
    /// The grip-settle strike ledger: plugin -> the missed-delivery times.
    /// Three misses inside the strike window tear the connection down (the
    /// plugin is genuinely wedged under a live pump); a settle landing in
    /// time clears the entry (one recovered settle resets the count).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) plugin_grip_settle_strikes: rustc_hash::FxHashMap<String, Vec<std::time::Instant>>,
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
    pub(super) plugin_tools: rustc_hash::FxHashMap<String, Vec<ocs_plugin_api::host::PluginTool>>,
    /// Startup load failures keyed by plugin id. The Plugin Manager uses these
    /// to distinguish an installed-but-failed package from one awaiting restart.
    pub(super) plugin_load_errors: rustc_hash::FxHashMap<String, String>,
    /// Summary when `plugin.lock.json` cannot be parsed or read, surfaced in the Plugin Manager.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(super) plugin_lockfile_error: Option<String>,
    /// The UI language changed since the loaded plugins started: they are
    /// started again once none of them is in a command or dialog.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(super) plugin_restart_pending: bool,
    /// Curated plugin registry fetched from the OpenCADStudio repo.
    pub(super) plugin_registry: Vec<crate::plugin::external::RegistryEntry>,
    /// True while the curated registry request is in flight.
    pub(super) plugin_registry_loading: bool,
    /// Last curated-registry request error. Kept separate from general
    /// marketplace status so the UI can show a friendly retry card and retain
    /// copyable technical details.
    pub(super) plugin_registry_error: Option<String>,
    /// Whether the registry error card exposes its raw diagnostic text.
    pub(super) plugin_registry_error_details_open: bool,
    /// Add-repository text field in the Plugin Manager.
    pub(super) plugin_repo_input: String,
    /// Live filter for installed and available plugin cards.
    pub(super) plugin_search_input: String,
    /// Up and Down in the Plugin Manager's catalog.
    pub(super) plugin_list_keys: crate::ui::list_keys::ListKeys,
    /// Parsed GitHub README content or the last fetch error, cached per repo.
    pub(super) plugin_readmes: rustc_hash::FxHashMap<String, Result<iced::widget::markdown::Content, String>>,
    /// README requests in flight, used to render a deterministic loading state.
    pub(super) plugin_readme_loading: rustc_hash::FxHashSet<String>,
    /// Repositories whose release list is being fetched.
    pub(super) plugin_releases_loading: rustc_hash::FxHashSet<String>,
    /// Repositories of the add-ons this host refused at startup for their wire
    /// schema, until their releases are in: a matching one is installed.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(super) plugin_updates_due: rustc_hash::FxHashSet<String>,
    /// Repositories whose install or update is downloading.
    pub(super) plugin_installing: rustc_hash::FxHashSet<String>,
    /// Repositories installed in this session and waiting for a restart:
    /// `true` for a fresh install, `false` for an update.
    pub(super) plugin_installed_now: rustc_hash::FxHashMap<String, bool>,
    /// A plugin command waiting for the window to draw before it runs.
    pub(crate) plugin_frame: Option<plugin_frame::PluginFrame>,
    /// The waiting command's frame was drawn: it passes the next check.
    pub(crate) plugin_frame_drawn: bool,
    /// The window let a plugin command wait in vain (minimized, covered) and
    /// has drawn nothing since: there is no frame to wait for.
    pub(crate) plugin_frame_stalled: bool,
    /// Commands run to the end where they are (`drive_headless_task`): a
    /// plugin command among them cannot wait for a frame (#3650).
    pub(crate) plugin_frame_pass: bool,
    /// A plugin command running beside the window (#3650, step 2).
    pub(crate) plugin_run: Option<plugin_run::PluginRun>,
    /// The plugins that were asked for their title blocks.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) sheet_questions: plugin_host::sheet_setup::Questions,
    /// The running plugin command's requests are being served: commands
    /// they run are not refused.
    pub(crate) plugin_serving: bool,
    /// Queued `SolidOperation::EmbedPicture` reads to spawn on worker threads
    /// at the end of the current update/dispatch pass.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) pending_embed_pictures: Vec<PendingPluginEmbedPicture>,
    /// Reader/decoder for `SolidOperation::EmbedPicture`; overridable in tests.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) embed_picture_reader: fn(&str) -> Result<crate::io::ole_embed::EmbeddedImage, String>,
    /// The active tab and command plugins were last told of, so a message
    /// and a control request that both see a change tell it once (#4659).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) published_command: Option<(u64, Option<String>)>,
    /// The last command dispatched (tab, verb) since plugins were last told.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) dispatched_command: Option<(u64, String)>,
}

/// Queued `SolidOperation::EmbedPicture` read waiting to be spawned on a worker.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub(crate) struct PendingPluginEmbedPicture {
    pub(crate) tab_id: u64,
    pub(crate) generation: u64,
    pub(crate) handle: document::Handle,
    pub(crate) path: String,
    pub(crate) origin: [f64; 3],
    pub(crate) width: f64,
    pub(crate) placeholder_upper_left: document::types::Vector3,
    pub(crate) placeholder_lower_right: document::types::Vector3,
}

/// The list of open drawings shown when the application quits
/// (`crate::ui::window::close_drawings`). Every drawing with changes starts
/// ticked; Apply saves the ticked ones one after the other and drops the
/// changes of the rest, then quits.
#[derive(Debug, Clone, Default)]
pub(crate) struct QuitList {
    /// Drawings saved during this quit flow (kept visible as "Saved" while
    /// remaining drawings finish or if a later save fails).
    pub(crate) saved: std::collections::HashSet<u64>,
    /// Drawings the user unticked: Apply drops their changes.
    pub(crate) unticked: std::collections::HashSet<u64>,
    /// Apply is running.
    pub(crate) applying: bool,
    /// The drawing whose save Apply started last.
    pub(crate) current: Option<u64>,
    /// Drawings whose save did not go through during Apply.
    pub(crate) failed: std::collections::HashSet<u64>,
}

/// What triggered the "unsaved changes" dialog.
#[derive(Debug, Clone)]
pub(crate) enum PendingClose {
    /// User tried to close the tab with this document id. Ids stay valid
    /// while the dialog is open; a vector index would go stale the moment
    /// another tab closes and Discard would remove the wrong tab.
    Tab(u64),
    /// User tried to quit the application.
    Quit,
}

/// A save asked for: where it goes, as what, and what follows it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct NativeSave {
    pub(super) path: PathBuf,
    pub(super) version: document::DxfVersion,
    pub(super) purpose: SavePurpose,
    pub(super) continuation: SaveContinuation,
    /// The drawing goes on as the file at `path`.
    pub(super) set_current_path: bool,
    /// Ask first when another program changed the file.
    pub(super) check_external_change: bool,
}

#[derive(Debug, Clone)]
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct PendingNativeThumbnailSave {
    pub(super) tab_id: u64,
    pub(super) path: PathBuf,
    pub(super) version: document::DxfVersion,
    pub(super) purpose: SavePurpose,
    pub(super) continuation: SaveContinuation,
    pub(super) set_current_path: bool,
    pub(super) check_external_change: bool,
    /// The user already chose "Save anyway" for this save's conversion loss.
    pub(super) allow_conversion_loss: bool,
}

/// A save waiting on the conversion-loss modal; "Save anyway" replays it.
#[derive(Debug, Clone)]
pub(crate) enum PendingConversionSave {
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
    pub(crate) fn format_name(&self) -> String {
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
pub(crate) struct PendingWebThumbnailSave {
    pub(super) tab_id: u64,
    pub(super) filename: String,
    pub(super) ext: String,
    pub(super) version: document::DxfVersion,
    pub(super) bounds: iced::Rectangle,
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
pub(crate) struct PendingSaveFailure {
    pub(super) tab_id: u64,
    pub(super) path: PathBuf,
    pub(super) version: document::DxfVersion,
    pub(super) purpose: SavePurpose,
    pub(super) continuation: SaveContinuation,
    pub(super) set_current_path: bool,
    pub(super) error: String,
    /// The file or its lock is held by someone else, not refused by the disk.
    pub(super) in_use: bool,
}

#[derive(Debug, Clone)]
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct PendingExternalChange {
    pub(super) tab_id: u64,
    pub(super) path: PathBuf,
    pub(super) version: document::DxfVersion,
    pub(super) purpose: SavePurpose,
    pub(super) continuation: SaveContinuation,
    pub(super) set_current_path: bool,
}
