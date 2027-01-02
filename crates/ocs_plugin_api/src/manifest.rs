//! Plugin identity, API version constants, and compatibility rules.
//!
//! This module defines the host ABI major version (`API_VERSION`), the oldest
//! major the host still loads (`API_VERSION_MIN_SUPPORTED`), and the runtime
//! `OCS_PLUGIN_MAX_API_VERSION` gate that lets operators disable newer API
//! majors without rebuilding.
//!
//! Compatibility rule: a plugin compiled against major `N` runs on any host
//! whose major is `>= N`, because new vtable entries and enum variants are
//! appended at the end. `host_accepts_plugin_version` enforces the supported
//! range after applying the runtime cap.
//!
//! See `ARCHITECTURE.md` in the crate root for the full versioning policy.

/// Host plugin API version. Bump when the host runtime surface breaks
/// compatibility. v2 added `HostApi::start_interactive`. v3 changes
/// `document()` / `document_mut()` to local cached copies for out-of-process
/// plugins and appends `document_reader` / `document_view` at the end of the
/// vtable so API v2 plugins keep working. v4 adds full-duplex notifications on
/// a multiplexed socket while leaving the V2/V3 ABI and protocol untouched. v5
/// adds the `BuiltinPlugin::on_load` lifecycle callback and
/// `HostApi::document_path`. v6 appends generic host system-variable access
/// (`HostApi::system_variable` / `set_system_variable`). v7 appends atomic,
/// undoable replacement of a set of existing entities. v8 appends name-addressed
/// XRecord object CRUD under named-object-dictionary paths
/// (`HostApi::create_xrecord` / `read_xrecord` / `update_xrecord` /
/// `delete_xrecord` / `list_xrecords`). v9 appends the reference-only entity
/// designation (`HostApi::set_reference_only`): display-only geometry a plugin
/// still owns and refreshes while the built-in edit paths treat it like a
/// locked layer. v10 appends `BuiltinPlugin::entity_classes`: plugin-declared
/// XDATA class-identity display labels, folded into the registered manifest.
/// Display-only; the host consults the declaration only while the declaring
/// plugin is loaded, and entities without one keep their native type names.
/// v11 appends the plugin grip surface: `HostApi::entity_grips` (built-in
/// grip enumeration with viewport parity), `HostApi::grip_drag` (the same
/// one-undo-step edit the interactive viewport performs), and
/// `HostApi::set_plugin_grips` plus `BuiltinPlugin::on_custom_grip_event`
/// (plugin-declared, plugin-owned custom grip points: session display state
/// the host renders, hit-tests and drags but never interprets). v12 lands
/// the consumer-validation hardening: the plugin-directed LIVE-GEOMETRY
/// channel (CustomGripResponse::live_entities, capped), grip deliveries
/// that never block the UI loop (bounded polls plus the settle watchdog
/// that tears a silent plugin connection down), nested COMMAND frames
/// refused inside grip deliveries (their execution would need the message
/// loop the blocked delivery cannot pump — the UI-freeze wedge), cheap
/// per-entity reads (HostApi::entities_batch) so refresh passes never
/// re-clone invalidated document snapshots, and the deterministic-boot
/// retry for plugin command dispatch. v13 closes the consumer's validation
/// round: live geometry is VISUAL-ONLY against the parametric solver too
/// (the restyled bump policy — bonded partners no longer move by host
/// action mid-drag), constraint creation is a first-class HostApi write
/// (`HostApi::constraint_create`, joining the caller's open scope like
/// every other write; the driver's `begin_undo` joins plugin scopes
/// instead of closing them — a re-bond composed of writes + constraints +
/// replays is ONE plugin-labeled step), `CommandRequest::RunQuiet` replays
/// commands with the command-line echo suppressed, the notification channel
/// attaches deterministically (`PluginNotification::ChannelReady` ack;
/// boot-window broadcasts defer then flush), boundary notifications carry
/// DIRTY REGIONS (`DocumentChangedRegions`: touched entities + record
/// pairs), and record walks batch (`read_xrecords` / `update_xrecords` /
/// `list_xrecords_with_entries` — one frame per pass, not per record).
///
/// **API v14** (the newest painted release; two arcs landed in it: the
/// runner's self-driving export — no Rust type crosses the library
/// boundary — and the parametric/class envelopes being reshaped IN PLACE
/// before release; api_version stays 14): `stage_parametric_chain` — a
/// declared alignment
/// chain whose driving ramps are declared DATA (the vocabulary any record
/// model restates its laws with) turns into reference-only display
/// geometry staged by the host (exact Line/Arc carriers for the constant
/// classes, the exact from-end-states Hermite for the profile's
/// at-most-quadratic polynomial slope class, measured chords within the
/// declared tolerance for every table law), audited seam-to-seam
/// before anything is staged and capped by
/// [`MAX_PLUGIN_LIVE_ENTITIES`](crate::host::MAX_PLUGIN_LIVE_ENTITIES); and
/// `sample_parametric` — the same engine exposed as a pure placement
/// evaluation. It adds plugin-scoped class objects —
/// `register_plugin_class` / `stage_plugin_class_instance`: a declared
/// entity class (schema version + grip schema + parameter schema) whose
/// instances carry only identity and a host-evaluated display descriptor
/// (the parametric engine is the first host-known kind; kinds append at
/// the end); the staged display set is reference-only and stamped with the
/// class identity key. Class declarations are session state (like the grip
/// sets); records stay the only file truth. `CustomGripResponse` gains the
/// `descriptor` field (serde default): a Begin answer can hand the host a
/// live design so the host re-derives preview geometry locally per move
/// instead of the plugin streaming it (older hosts read `None` and keep
/// the v12 semantics). The declaration's parameter schema —
/// [`PluginClassParameter`](crate::host::PluginClassParameter): name +
/// value kind + editability, serde default so declarations without the
/// field read as an empty schema — and the session's properties pair
/// (`plugin_class_instance_properties` / `update_plugin_class_instance_parameter`)
/// turn a stamped instance's record rows into readable/writable
/// properties: the reading surface renders the declared rows; for rows the
/// declaration marks editable the write path patches the (name, value)
/// entry pair on the instance's design record row through the existing
/// XRecord update machinery (one undo step, the record's dirty
/// notification re-stages the declaring plugin). The values stay the
/// records' truth; the host renders and writes only what the declaration
/// spells, never inventing semantics for a name or kind it does not know.
/// The host's properties panel rides the same core for selections whose
/// XDATA carries a registered class key, and the read half crosses the
/// wire additively (`PluginRequest::PluginClassInstanceProperties` /
/// `PluginResponse::PluginClassInstancePropertiesResult` with the declared
/// [`PluginClassParameterRow`](crate::host::PluginClassParameterRow) rows —
/// appended at the END of the request/response enums; the python `ocs`
/// surface exposes it as `plugin_class_instance_properties`). A curve's
/// driving quantity is declared as DATA — a
/// [`Ramp`](crate::host::Ramp) payload (polynomial, piecewise or sampled
/// table) per segment, the vocabulary any alignment library restates its
/// own laws with (the v14 envelope was reshaped IN PLACE to these generic
/// shapes before release; api_version stays 14 because no deployed
/// plugins pre-date the reshaping) — and the host's generic Gaussian
/// integrator executes it; new blend shapes join as declared data, never
/// as per-shape host code. The drag pipeline consumes
/// the Begin descriptor: [`PluginGripSchemaEntry`](crate::host::PluginGripSchemaEntry)
/// gains an optional `drives` row (a
/// [`PluginGripAnchor`](crate::host::PluginGripAnchor): the segment, the
/// end and the record-model anchor law the grip re-anchors; serde default
/// keeps earlier declarations streaming) and
/// [`CustomGripResponse`](crate::host::CustomGripResponse) gains the
/// accompanying per-move tolerance (the same value the plugin staged its
/// instance with). When a Begin answer hands the host a serviceable
/// descriptor design — a profile-chain END anchor — the host
/// re-derives the display set LOCALLY per coalesced cursor move through
/// the declared anchor law's own generic solve (the ramp's end value
/// re-derives per its arm's integral gain, the downstream joints
/// re-declare from the engine's own sampling, and the chain's own audit
/// gates every move): no Move frames cross the IPC, the per-move restage
/// patches the same staged handles through the visual-only phase (zero
/// history steps, the byte-identical restore before the settle), and the
/// plugin's settle callback stays the ONE write window (records first,
/// then the re-stage; exactly one labeled undo step). Unserved declarations
/// fall back to the v12 streaming path with one headline.
/// v14: the plugin runs the runner loop itself through `ocs_plugin_run`
/// (emitted by `export_plugin!`), so no Rust type crosses the library
/// boundary. The host no longer matches the plugin's compiler or codec commit;
/// it matches the codec types' wire shapes (`version_info::wire_schema`).
/// v15: quad panels + custom icons — the declarative quad-cursor-menu surface
/// (`QuadPanelDef` / `PluginRequest::RegisterQuadPanels` /
/// `HostNotification::QuadAction`), appending to the protocol enums only.
/// v16: `PluginRequest::ValidateParametricChain` checks a parametric chain
/// without staging it, appended to the protocol enums. A v15 host cannot
/// decode the request and drops the connection, so a plugin that calls it
/// declares v16 and the older host refuses to load it. Custom grips now
/// snap (object snap, tracking, ortho, polar) and settle click-move-click
/// like native grips.
/// v17: reactive modal dialogs — `InteractiveCommand::on_dialog_action` (a new
/// vtable slot, so the runner only calls it for v17 plugins), the
/// `DialogValue::ChoiceOptions` / `Enabled` / `Visible` updates and the
/// `DialogControl::Label` control, all appended to their enums. A v16 host
/// cannot decode them, so a plugin that uses them declares v17.
/// v18: complete dock-panel snapshots. An ordinary document-bound panel
/// command synchronously reads typed values, exact text and validation errors
/// through `HostApi::panel_snapshot`; the host authenticates panel ownership
/// from the IPC transport and attaches the session's real tab. The appended
/// request requires v18: a v17 host refuses the new plugin at load rather
/// than accepting it and failing to decode the request. v17 plugins remain
/// supported. Asynchronous `PanelAction` notifications remain read-only.
/// v19: presentation controls for dialogs and dock panels —
/// `DialogControl::StyledText` (heading / strong / muted / success / warning /
/// danger text, mapped onto the host theme) and `DialogControl::Svg` (a static
/// plugin-rendered SVG image, e.g. a chart), appended to the enum. A v18 host
/// cannot decode them, so a plugin that sends them declares v19; v18 and
/// older plugins remain supported unchanged.
/// v20 adds `PluginClassInstance::selectable_custom`: flagged display entities
/// stay selectable for plugin custom grips/panels, expose a class-only label,
/// and refuse native geometry editing. Unflagged instances keep the legacy
/// reference-only staging behavior.
/// v21 adds `PluginGrip::xy_plane`: every custom-grip event is constrained to
/// the grip's original world-XY plane. The default preserves legacy behavior.
/// v22 adds `HostApi::set_geo_location` / `remove_geo_location`, writing the
/// drawing's model-space GEODATA object (appended requests).
/// v22 also adds `HostNotification::SelectionChangedDigest`: an O(1) selection
/// notification (`tab_id`, monotonic per-tab `revision`, exact `count`) routed
/// INSTEAD OF the legacy handle-list selection variants to plugins that report
/// v22+; older plugins keep the exact legacy streams.
/// v23 appends `TableOperation::LayoutSetTabOrder`: a plugin sets the order of
/// the paper-space layout tabs in one undo step. A v22 host cannot decode it,
/// so a plugin that sends it declares v23.
/// Also additive on `PanelDef`: `PanelDef::style` (`PanelStyle::Palette`
/// default, `PanelStyle::Form` for dialog-like form rendering); older payloads
/// decode as `PanelStyle::Palette` via `deserialize_panel_style`.
/// v24 appends `InteractiveCommand::on_undo_step`, the mid-command Ctrl+Z
/// hook, with the `HostRequest::UndoStep` / `HostResponse::UndoStep` pair. A
/// v23 runner cannot decode the request, so the host sends it only to plugins
/// whose manifest declares v24; older plugins keep the document undo.
/// v25 appends `BuiltinPlugin::tools` / `BuiltinPlugin::call_tool`, typed
/// operations AI clients call over the automation bridge, with the
/// `HostRequest::ListTools` / `CallTool` pair. Older runners cannot decode
/// them, so the host asks only plugins whose manifest declares v25.
/// v26 appends `TableOperation::CustomPropertiesSet`: a plugin sets the
/// drawing's custom properties (DWGPROPS Custom) in one undo step. A v25 host
/// cannot decode it, so a plugin that sends it declares v26.
/// v27 adds `HostNotification::DocumentChangedDelta` (wire tag 15): the
/// categorized, exact successor of the v13 `DocumentChangedRegions` boundary
/// notification — `added` / `modified` / `deleted` entity handle lists plus
/// the same record tuples, an optional V4 snapshot correlation, and an
/// explicit `full_refresh_required` flag for boundaries whose incremental
/// sets the host cannot prove complete. The host routes per endpoint: plugins
/// reporting v27+ receive the delta INSTEAD OF the Regions notification at
/// every document boundary (no duplicate stream), while plugins reporting
/// v26 or older keep their exact legacy Regions streams. A v26 runner cannot
/// decode tag 15, so the host never sends the variant to it — the
/// `notification_api_version` gate drops it.
/// v28 appends `InteractiveCommand::input_kind` and
/// `InteractiveCommand::on_text_input` (with `InteractiveInputKind`,
/// `HostRequest::GetInputKind`, `HostResponse::InputKind`, and
/// `InteractiveEvent::TextInput`) for command-line text prompts; plugins on
/// v3–v27 remain supported unchanged.
/// v29 appends `PluginRequest::PanelSurfacePublish`: a plugin publishes a
/// bounded `PanelScene` (`PanelSurface::Scene`) for a panel it registered and
/// gets the stored revision or a typed `SurfaceReject` back.
/// v30 appends `ModuleEvent::PluginFolderDialog`: a ribbon tool asks the host
/// for a native folder picker and gets `"<command> <folder>"` dispatched back.
/// A v29 host cannot decode the event, so a plugin that sends it declares v30.
/// v31 appends `BuiltinPlugin::ribbon_tabs`: more ribbon tabs per plugin,
/// contextual ones shown while the selection matches their XDATA rule, with
/// the `HostRequest::GetRibbonTabs` / `HostResponse::RibbonTabs` pair. Older
/// runners cannot decode it, so the host asks only plugins declaring v31.
/// v32 appends `DialogControl::FolderPicker`: a path field whose Browse
/// button opens the system's folder dialog, in dialogs and dock panels. A v31
/// host cannot decode it, so a plugin that sends it declares v32.
/// v33 appends `DialogControl::Date`: a text field with a calendar button
/// that writes the picked day in the plugin's format, in dialogs and dock
/// panels. A v32 host cannot decode it, so a plugin that sends it declares v33.
/// v34 appends `HostRequest::GetRibbonTitle`: the plugin's main ribbon tab
/// carries its ribbon module's `CadModule::title`, as its extra tabs do, so a
/// plugin can name it in the UI language. Older runners cannot decode the
/// request, so the host asks only plugins declaring v34; older plugins keep
/// the manifest's name on the tab.
/// v35 appends `TableOperation::LayerViewportColor`: per-viewport layer
/// colour on many layers and viewports in one undo step. A v34 host cannot
/// decode it, so a plugin that sends it declares v35.
/// v36 appends `DialogControl::StyledButton`: a dialog or panel button with a
/// `ButtonStyle`, `Primary` drawn as the host draws a dialog's confirm button
/// (e.g. the selected tab of a row of buttons). A v35 host cannot decode it,
/// so a plugin that sends it declares v36.
/// v37 appends native `DialogControl` variants (`Slider`, `RadioGroup`,
/// `ListBox`, `Password`, `ImageButton`), `DialogValue::MultiChoice`, and
/// `DialogDef::validate_on_submit` (optional callback validation before closing
/// on OK). A v36 host cannot decode the new wire variants, so a plugin that
/// sends them declares v37.
/// v38 appends `TableOperation::BlockUnitsSet` (a block's insertion units)
/// and `TableOperation::DrawingPropertiesSet` (standard drawing properties and
/// the whole custom property list in one step). A v37 host cannot decode
/// them, so a plugin that sends them declares v38.
/// v39 appends `TableOperation::DrawingOpen` (open or switch to a drawing by
/// path, then a layout). A v38 host cannot decode it, so a plugin that sends
/// it declares v39.
/// v40 appends `SolidPrimitive::Cone` (cone or frustum),
/// `SolidOperation::Sweep` (a profile along a path) and
/// `TableOperation::LinetypeLoad` (linetypes from `.lin` text, complex ones
/// included). A v39 host cannot decode them, so a plugin that sends them
/// declares v40.
/// v41 appends `TableOperation::BlockVisibilitySet` (the visibility state of
/// one block reference). A v40 host cannot decode it, so a plugin that sends
/// it declares v41.
/// v42 appends `HostApi::xrefs` (the drawing's references with their block
/// references and bounds), `HostApi::set_ribbon_enabled` (grey a ribbon
/// button out) and `HostApi::set_status_text` (status bar text slots), with
/// their request/response pairs. A v41 host cannot decode them.
/// v43 appends `TableOperation::GroupCreate`, `TableOperation::GroupAppend`
/// (named groups) and `TableOperation::DrawingSaveAs` (save the drawing under
/// a new name). A v42 host cannot decode them, so a plugin that sends them
/// declares v43.
/// v44 appends `TableOperation::GroupRemove` and `TableOperation::GroupDelete`
/// (take entities out of a named group, delete a group). A v43 host cannot
/// decode them, so a plugin that sends them declares v44.
/// v45 appends batched entity write primitives (`HostApi::update_entities` and
/// `HostApi::remove_entities`) and their IPC request/response variants so bulk
/// scripts commit entity updates and removals in single IPC frames instead of
/// one round-trip per entity. A v44 host cannot decode the new wire variants,
/// so a plugin that sends them declares v45.
/// v46 appends `TableOperation::CivilPointStylesSet` (a civil point group's
/// point and label styles, a COGO point's label style). A v45 host cannot
/// decode it, so a plugin that sends it declares v46.
/// v47 appends the host-operation frames (`PluginRequest::OpInvoke` /
/// `PluginResponse::OpResult`, [`crate::ops`] and `HostApi::op_invoke`). A v46
/// host cannot decode them, so a plugin that sends them declares v47.
/// v48 appends `HostApi::register_command_name`.
/// v49 appends `TableOperation::BlockParameterSet` (one dynamic property of a
/// block reference). A v48 host cannot decode it, so a plugin that sends it
/// declares v49.
/// v50 appends `InteractiveInputKind::Number` (a number step the host reads
/// with its entry reader). A v49 host cannot decode it, so a plugin that
/// sends it declares v50.
/// v51 appends the host-paged table binding
/// ([`crate::dialog::DialogControl::HostPagedTable`] with its child source)
/// and the two optional direct-edit fields of a panel update
/// ([`crate::dialog::UpdatePanelValues`], stage S08), carried by the new
/// `UpdatePanelValues` request and the trait method that serves it; the v7
/// `UpdatePanel` request keeps its map payload. A v50 host cannot decode the
/// new control, so a plugin that sends it declares v51.
/// v52 (stage S09) appends the object pick answered as a reference
/// ([`crate::host::ObjectPickRef`], carried by the new
/// `InteractiveEvent::ObjectPickRef` and the `InteractiveCommand` trait
/// method at its tail) and the optional reference anchor of a custom grip
/// ([`crate::host::PluginGrip::reference`], a serde-default trailing field
/// an older plugin's bytes decode without). A v51 host cannot decode the
/// new pick event, so a plugin that receives it declares v52.
/// v53 appends `BuiltinPlugin::on_double_click` and its
/// `HostRequest::DoubleClick` frame: the host offers a double-click on an
/// entity carrying one of a plugin's `xdata_apps` to that plugin first. It
/// also appends `BuiltinPlugin::on_context_menu` and its
/// `HostRequest::ContextMenu` frame, for the right-click menu entries a
/// plugin lists under the `context_menu` key of its declarations. A v52
/// runner cannot decode the frames, so the host sends them only to plugins
/// declaring v53. It also appends `HostNotification::EntityActivated` and
/// `TableOperation::LayoutSetPlotSettings` (a layout's page setup from its
/// PLOTSETTINGS groups).
///
/// v54 (stage S04) appends the recipe dialect one declared command of the
/// new `DeclaredCommandKind::Recipe` carries (the manifest additions are
/// gated on the new major): the commands' declarations read the `recipe`
/// key, whose source the host parses and validates at spawn — the dialect's
/// own limits, the kinds and the `entity.write.<kind>@1` capabilities beside
/// it, and every path the steps name against the host's field catalog, which
/// the load passes beside the kind check a v47 declaration already ran. A
/// v53 plugin's declarations carry no `recipe` key, so nothing of its own
/// changes; the host refuses a recipe command at spawn with the major it
/// waits for.
///
/// v55 appends `DialogControl::TypedTable` (wire tag 24): a table whose
/// columns are free text, read-only or a choice of fixed values, with a
/// right-click that fills a column from one cell. A v54 host cannot decode
/// it, so a plugin that sends it declares v55.
///
/// v56 appends `disabled` and `placeholders` to `DialogDef` and `PanelDef`:
/// the controls that open disabled and the hint an empty text-entry control
/// shows. Both trail the definition, so an older plugin's payload decodes
/// with neither; a plugin that relies on them declares v56.
///
/// v57 appends `DialogControl::Tabs` (wire tag 25): tab buttons over pages,
/// the selected tab's page shown. A v56 host cannot decode it, so a plugin
/// that sends it declares v57.
///
/// v58 reports a press on a `Table` or `TypedTable` row: `"select"`, and
/// `"activate"` for a double click, with the row's index in the rows the
/// plugin sent. The wire is unchanged; a plugin that waits for these
/// actions declares v58.
///
/// v59 appends `tooltips` to `DialogDef` and `PanelDef`: the tip a control
/// shows under a resting pointer, by control id. It trails the definition,
/// so an older plugin's payload decodes without it; a plugin that relies on
/// it declares v59. A table header also shows its full text as a tip.
///
/// v60 appends `searchable` to `DialogDef` and `PanelDef`: the `Choice`
/// controls whose list the user filters by typing. It trails the definition
/// like `tooltips`; a plugin that relies on it declares v60.
///
/// v61 appends the host pickers at the control wire tail: `HostPicker`
/// (a layer, linetype or text style name from the drawing) and
/// `CadColorPicker` (a by-layer, by-block, index or true colour), and the
/// `CadColor` value at the value wire tail. A plugin that sends them
/// declares v61.
///
/// v62 appends `TextArea`, a text field of several lines, at the control
/// wire tail (tag 28); a plugin that sends it declares v62.
///
/// v63 appends `column_widths` and `sortable_tables` to `DialogDef` and
/// `PanelDef`: relative table column widths, and the tables the user sorts
/// by a header click, for display only. They trail the definition like
/// `searchable`; a plugin that relies on them declares v63.
///
/// v64 appends `Sketch`, a small drawing of lines, polylines, arcs and text
/// the host draws from the list alone, at the control wire tail (tag 29),
/// and its `Sketch` update at the value tail (tag 13). A plugin that sends
/// them declares v64.
///
/// v65 appends `BuiltinPlugin::on_notification_with_host`: a notification
/// delivered together with a `HostApi` whose requests name the drawing the
/// notification is about (`HostNotification::tab`), whichever drawing is in
/// front. It adds no wire frame: the runner builds the request path from the
/// connection, as it does for a dispatch. The runner calls it for a plugin
/// that reports v65 or newer, and then no longer calls `on_notification`; a
/// plugin that makes requests from a notification declares v65, and one
/// that does not needs no change.
///
/// v65 also appends `HostNotification::TabActivated` (wire tag 18): the drawing
/// in front changed, and the host names the tab in front now. It goes to
/// plugins declaring v65 (`notification_api_version` gate), so a plugin that
/// shows the drawing in front follows a tab switch without waiting for a
/// command or a click.
/// v65 also adds grant handling to the contract, with no wire change:
/// `ops::ReadGrant` (the answer of `entity.read_grant@1` kept by a plugin,
/// and the request that acquires one), `ops::read_with_grant` (a read named
/// with the grant, acquiring one and renewing a refused one), the `HostApi`
/// defaults `acquire_read_grant` and `read_with_grant`, and `ops::OpRefusal`
/// with `OpItemOutcome::refusal` and `OpResponse::first_refusal` as one way to
/// read a host refusal.
/// v65 also appends `PluginRequest::RefreshPanelTable` (request tag 77) with
/// the `HostApi` default `refresh_table`: the first page of every host-paged
/// table of a panel is loaded again, as registering the panel loaded it, so a
/// plugin no longer registers its panel again to reload its table. A plugin
/// that sends it declares v65.
///
/// v66 lets a plugin read rasters for the host: a region decoder. A plugin
/// lists the file extensions it reads under the `region_decoders` key of its
/// declarations (`[{"name": "...", "extensions": ["..."]}]`) and implements
/// the `BuiltinPlugin` defaults `region_info` and `decode_region`. The host
/// then draws an image of such a file through the plugin, whole and again
/// for the part a view or a plot shows at the pixels it needs (the
/// `ocs_model::media::region_decoder` registry), from a second instance of
/// the plugin it starts for decoding alone, so a decode neither waits for a
/// command of the plugin nor holds the plugin's connection. The pixels come
/// back in a host-created file the runner maps (`HostRequest::DecodeRegion`,
/// request tag 26, after `HostRequest::RegionInfo`, tag 25;
/// `HostResponse::RegionInfo`, response tag 17). A plugin that declares a
/// region decoder declares v66.
///
/// v67 lets a plugin ask for the paper sizes of a plot device, as canonical
/// media names (`HostApi::plot_media_names`, `PluginRequest::PlotMediaNames`).
/// A plugin that asks declares v67.
///
/// v68 appends `TableOperation::CivilProfileViewStyleSet` (a civil profile
/// view's style). A v67 host cannot decode it, so a plugin that sends it
/// declares v68.
///
/// v69 reads the `xdata_properties` key of a plugin's declarations: the
/// `key=value` strings of its XDATA records that the Properties window shows
/// as rows (`BuiltinPlugin::declarations`). An older host ignores the key,
/// so a plugin that declares it declares v69.
///
/// v70 appends `PluginRequest::SetPluginGripsBased` (request tag 79) with
/// the `HostApi` default `set_plugin_grips_based` and the struct
/// `PluginGripBased`: a custom grip names the point ortho, polar tracking
/// and the Shift axis lock measure its drag from, such as the other end of
/// the element it stretches. A plugin that sends it declares v70.
/// v71 appends `InteractiveCommand::drafting_base` with
/// `HostRequest::GetDraftingBase` (request tag 27) and
/// `HostResponse::DraftingBase` (response tag 18): an interactive command
/// names the point ortho and polar tracking measure its next point from, so
/// a command restarted after each written segment keeps drawing straight.
/// The host asks only plugins declaring v71.
///
/// v72 appends `TableOperation::CivilTinSurfaceCreate` (a TIN surface from
/// the plugin's own triangles, #5095). A v71 host cannot decode it, so a
/// plugin that sends it declares v72.
///
/// v73 appends `TableOperation::CivilAlignmentCreate` (a civil alignment from
/// the plugin's own geometry, #5095). A v72 host cannot decode it, so a
/// plugin that sends it declares v73.
///
/// v74 appends `TableOperation::CivilProfileCreate` (a layout profile on a
/// civil alignment, #5095). A v73 host cannot decode it, so a plugin that
/// sends it declares v74.
///
/// v75 lets `entity.create@1` take `/civil/name` and `/common/layer` (an
/// existing layer) for a `cogo_point` (#5095). A v74 host refuses either, so
/// a plugin that sends them declares v75.
///
/// v76 appends `TableOperation::GroupRename` (a group made by `entmakex` gets
/// its name from `dictadd`, #5221). A v75 host cannot decode it, so a plugin
/// that sends it declares v76.
/// v77 appends `TableOperation::CivilSurfaceStyleSet`,
/// `CivilSurfaceContourIntervalsSet` and `CivilSurfaceStyleComponentsSet`
/// (a civil surface's style, and a surface style's contour intervals and
/// plan components, #4133). A v76 host cannot decode them, so a plugin that
/// sends them declares v77.
///
/// v78 lets a `ListBox` row be disabled by its `dialog::list_row_id` in a
/// def's `disabled` list or an `Enabled` update (#5257). A v77 host leaves
/// such a row enabled, so a plugin that relies on it declares v78.
///
/// v79 appends `DialogControl::Popup` (wire tag 30): a trigger control that
/// opens a popup of controls over the panel (#5262). A v78 host cannot
/// decode it, so a plugin that sends it declares v79.
///
/// v80 appends `TableOperation::CivilStyleDuplicate` (a copy of a civil
/// style under a new name, #4133). A v79 host cannot decode it, so a plugin
/// that sends it declares v80.
///
/// v81 appends `PluginRequest::SetDrawOrder` (request tag 80) with the
/// `HostApi` default `set_draw_order`, the enum `DrawOrderPlacement` and
/// `PluginResponse::SetDrawOrderResult`: a plugin puts its entities in front
/// of, behind, above or under others, as the draw order command does. A v80
/// host cannot decode it, so a plugin that sends it declares v81.
///
/// v82 adds the operation `solid.boundary@1` (`ops::OP_SOLID_BOUNDARY`): the
/// faces of a solid with their surfaces and the edges between them, read
/// only. It is a registry entry, with no wire change. A v81 host refuses it
/// by name, so a plugin that needs it declares v82.
///
/// v83 appends `TableOperation::CivilAlignmentCreateWithEquations` (an
/// alignment with station equations, #5341). A v82 host cannot decode it,
/// so a plugin that sends it declares v83.
///
/// v84 appends `DialogControl::Sized` (wire tag 31) with `ControlWidth`: a
/// column of controls at a fixed width or a share of the width its row has
/// left (#5418). A v83 host cannot decode it, so a plugin that sends it
/// declares v84.
///
/// v85 adds `row_colors` at the end of dialog and panel definitions and
/// appends `DialogValue::RowAccent` (tag 14). Plugins sending list row
/// accents declare v85 so older hosts never receive the new update.
///
/// v86 appends `PluginRequest::SetSelectionProperties` (request tag 81) with
/// the `HostApi` default `set_selection_properties` and the types
/// `PropertySection` and `PropertyRow`: a plugin shows rows of its own in the
/// Properties palette for the selected objects, without storing them in the
/// drawing. A v85 host cannot decode it, so a plugin that sends it declares
/// v86.
///
/// v87 appends `PluginRequest::BeginUndoGroupJoining` (request tag 82) with
/// the `HostApi` default `begin_undo_group_joining`: a group a plugin opens
/// to follow up a `DocumentChangedDelta` joins the undo step of that change
/// when it is still the newest. A v86 host cannot decode it, so a plugin
/// that sends it declares v87.
///
/// v88 appends `PluginRequest::SetEditableSelectionProperties` (request tag
/// 83) with the `HostApi` default `set_editable_selection_properties`, the
/// types `EditablePropertySection`, `EditablePropertyRow`, `PropertyValue`
/// and `PropertyEditor`, and `HostNotification::SelectionPropertyEdited`
/// (tag 19): a plugin shows editable rows in the Properties palette for
/// some of the selected objects and gets each committed edit back (#5646).
/// A v87 host cannot decode the request and a v87 runner the notification,
/// so a plugin that uses them declares v88.
///
/// v89 adds the operations `entity.graphics_set@1` and
/// `entity.graphics_clear@1`: a plugin shows graphics with existing objects
/// for as long as the drawing is open (#5750). They travel in the op frames of
/// v47, so nothing is appended to the wire; an older host refuses them as
/// unknown, and a plugin that needs them declares v89.
///
/// v90 adds plugins that are free of the codec types (#5337):
/// `BuiltinPlugin::codec_free` in the library and `wire_schema = "none"` in
/// `plugin.toml` say that a plugin exchanges none of them, and the host then
/// loads it whatever its own wire schema is. The operations
/// `drawing.read@1`, `drawing.layers@1` and `drawing.write@1`
/// (`crate::drawing`) give such a plugin the drawing's objects and layers in
/// types of the contract itself. Nothing is appended to the wire for them.
/// A right-click on a `ListBox` row reports the action `"right_click"`, and a
/// `ListBox` can show its rows as a tree (#5762): `list_trees` at the end of
/// dialog and panel definitions and `DialogValue::ListTree` (tag 15). Plugins
/// sending tree rows declare v90.
///
/// v91 adds to the drawing operations of v90 (#5769): `drawing.records@1`
/// and the changes `record`, `append_record` and `erase_record` for XRecords,
/// the shapes `hatch`, `mesh`, `face3d`, `solid`, `image` and `viewport`, the
/// mask of an `mtext` and the transparency of an object. A panel can pin
/// controls to its bottom edge and let a `ListBox` take the height it has left
/// (#5767): `footer` and `fill_heights` at the end of `PanelDef`. Nothing else
/// is appended to the wire; a plugin that uses any of it declares v91.
///
/// v92 appends `DialogControl::ListRow` (wire tag 32) with `RowMark` and
/// `RowIcon`: one row of a list as a control of its own, with an optional
/// second line, mark, note and button beside the [`ListTreeRow`] of v90. It
/// reports `"click"`, `"toggle"`, `"change"` and `"button"`. A v91 host cannot
/// decode it, so a plugin that sends it declares v92.
///
/// v93 lets the drawing operations reach the records of an object (#5783):
/// `owner` in a record, a record query and `erase_record` names the object
/// whose own dictionary holds the record, and `records` in a new or changed
/// object writes some together with it. Nothing is appended to the wire; an
/// older host refuses the fields as unknown, and a plugin that needs them
/// declares v93.
///
/// v94 reports Enter in a one-line text field of a panel as the action
/// `"submit"` of `HostNotification::PanelAction`, with the field's text. The
/// frame is unchanged; only a plugin that declares v94 receives the action.
/// It also adds `icon` at the end of `PanelDef`: the panel's own icon, given
/// like a ribbon tool's. An older host ignores it.
///
/// It also adds `submits` at the end of `DialogDef`: the text fields of a
/// dialog that report Enter as the `DialogEvent` action `"submit"`. An older
/// host ignores it.
///
/// v95 appends `DialogControl::Map` (wire tag 33) and the values
/// `DialogValue::Map`, `MapTiles` and `MapPoints` (tags 16 to 18): a web map
/// in a dialog that the host drags and zooms, with an area on it; the plugin
/// brings the tiles. A v94 host cannot decode it, so a plugin that sends it
/// declares v95.
///
/// v96 adds `hidden` at the end of `DialogDef`: the controls that open hidden.
/// An older host ignores it and shows them.
///
/// v97 adds `steps` at the end of `DialogDef` and `PanelDef`: the numbers the
/// mouse wheel walks over in a text field. An older host ignores it.
///
/// v98 tells the owner of a panel when it comes on screen and when it leaves
/// it: `HostNotification::PanelAction` with an empty `control_id` and the
/// action `"shown"` or `"hidden"`. The frame is unchanged; only a plugin that
/// declares v98 receives them.
///
/// v99 appends `TableOperation::UcsCreate` and `TableOperation::AppIdCreate`
/// (`entmake` of a UCS or an APPID record), and `TableOperation::BlockEntityAdd`
/// takes the block `*Model_Space`.
///
/// v100 lets `entity.graphics_set@1` take `"mode": "replace"` (#5868): the
/// parts are shown in place of the object's own lines. Nothing is appended to
/// the wire; an older host answers `InvalidRequest`, so a plugin can also
/// declare an older version and go back to `"append"` on that answer.
///
/// v101 adds `tab_id` to the query of `drawing.records@1`: the records of
/// another open drawing, which is only read. An older host refuses a query
/// that names one.
///
/// v102 appends `TableOperation::CivilAlignmentStyleSet` and
/// `TableOperation::CivilProfileStyleSet` (an alignment's and a profile's
/// style), `TableOperation::CivilStyleDisplaySet` (the components and marker
/// of a civil style), `TableOperation::CivilLabelStyleTextSet` and
/// `TableOperation::CivilProfileViewStyleExaggerationSet`. A v101 host cannot
/// decode them, so a plugin that sends them declares v102.
///
/// v103 appends `DialogValue::Invalid` and `DialogValue::ScrollToRow` (wire
/// tags 19 and 20): a field of a dialog or panel marked as wrong or missing,
/// and a row of a list brought into view. A v102 host cannot decode them, so a
/// plugin that sends them declares v103.
///
/// v104 adds the operations `drawing.edits@1` (the matrices and handles of the
/// last moved, turned and copied objects) and `drawing.drawn@1` (a plugin is
/// done with a document change). Nothing is appended to the wire; an older
/// host answers `UnknownOp`.
///
/// v105 appends `PluginRequest::SetMapSources` and `AddMapTiles` (request tags
/// 84 and 85) with the `HostApi` defaults `set_map_sources` and
/// `add_map_tiles`, `HostNotification::MapTilesWanted` (wire tag 20) and the
/// `live_map` types: a plugin brings the pictures of the map GEOMAP shows
/// behind a drawing. A v104 host cannot decode them, so a plugin that sends
/// them declares v105.
///
/// v105 also appends `InteractiveInputKind::PointOrText`: a point step that also
/// takes typed text, a keyword or a number. A v104 host cannot decode it, so a
/// plugin that sends it declares v105.
///
/// v106 lets `entity.graphics_set@1` take a part of the kind `"wipeout"`
/// (#5990): a polygon in the background's colour, without a frame, that hides
/// what is drawn before the object. Nothing is appended to the wire; an older
/// host answers `InvalidPart`.
///
/// v107 lets the stroked parts of `entity.graphics_set@1` take a
/// `"lineweight"` of their own (#6046), an item of it `"scales"` with parts for
/// single annotation scales (#6054), and `drawing.drawn@1` a
/// `"before_save"` that makes saves wait for the plugin (#6026). Nothing is
/// appended to the wire; an older host answers `InvalidPart` and
/// `InvalidRequest`.
///
/// v108 appends `HostRequest::SheetSetups` and `SheetsMade` (request tags 28
/// and 29) with the `BuiltinPlugin` defaults `sheet_setups` and
/// `on_sheets_made`, and the `sheet_setup` key of the declarations (#6071): a
/// plugin offers title blocks for plan sheets and draws the chosen one on
/// them.
///
/// v109 appends `DialogControl::Scroll` (wire tag 34): a column of controls
/// that scrolls past a height of its own (#6132). A v108 host cannot decode
/// it, so a plugin that sends it declares v109.
///
/// v110 lets `drawing.drawn@1` take a `"before_plot"` that makes plots wait
/// for the plugin, as `"before_save"` does saves; an older host answers
/// `InvalidRequest`. It appends `HostNotification::PlotWaits` (wire tag 21),
/// which tells such a plugin that a plot waits for it.
///
/// v111 appends `HostNotification::LayersChanged` (wire tag 22): a layer was
/// turned off, frozen, locked, renamed, added or removed, or the other way
/// round, or another layout came in front.
///
/// v112 adds the operation `drawing.marks@1`: a plugin says which objects it
/// raised only to show them in 3D, and HATCH takes them as if they still lay
/// where they were drawn. Nothing is appended to the wire; an older host
/// answers `UnknownOp`.
///
/// v113 lets `drawing.marks@1` take `"halo_layers"`: the layers whose texts get
/// a halo in the background's colour, so that they read over a photo. Nothing is
/// appended to the wire; an older host answers `InvalidRequest`.
///
/// v114 appends `DialogDef::pointer`, `PanelDef::pointer` and
/// `DialogValue::PreviewPoints` (wire tag 21, #6013): a `Sketch` or an `Svg`
/// reports clicks and drags.
///
/// v115 appends `DialogDef::blocking` (#6225): the main window waits until the
/// dialog is answered. An older host opens the dialog beside the drawing.
/// It also appends `person_only` to `DialogDef` and `PanelDef` (#6229): the
/// controls the automation API refuses to its clients. An older host ignores
/// it, so a plugin that relies on it declares v115.
/// And it appends `DialogDef::fit_window` (#6260): a dialog that follows another
/// one gets a window of its own size. An older host keeps the size it had.
///
/// v116 appends `PreviewWire::Entity(Box<EntityType>)`: transient entity
/// previews rendered through the host's native GPU preview pipeline (including
/// SDF glyphs for `Text` and `MText`), hiding non-null source handles while
/// active.
///
/// v117 appends `RibbonItem::MediumTool` and `RibbonItem::MediumDropdown`
/// (wire tags 10 and 11, #6432): ribbon buttons with a 24 px icon, two rows in
/// the height of a large one. A v116 host cannot decode them, so a plugin that
/// uses them declares v117.
///
/// v118 appends `HostApi::entity_bounds` (`PluginRequest::EntityBounds` /
/// `PluginResponse::EntityBounds`): tight world-space bounding box of an entity
/// measured against the host's active drawing tables and font layout (glyph-exact
/// for `Text`, `MText`, `AttributeEntity`, and `AttributeDefinition`).
///
/// v119 appends `DialogDef::italic_rows`, `PanelDef::italic_rows` and
/// `DialogValue::RowItalic` (wire tag 22, #6466): rows of a `ListBox` in
/// italics. An older host ignores the lists and cannot decode the value, so a
/// plugin that sends it declares v119.
///
/// v120 appends `DialogValue::RowTooltip` (wire tag 23, #6477) and shows a
/// `tooltips` entry keyed by a row's `list_row_id`: a tooltip for one row of a
/// `ListBox`. An older host ignores the entry and cannot decode the value, so
/// a plugin that sends it declares v120.
///
/// v121 lets `drawing.marks@1` take `"model_hidden_layers"` (#6526): layers
/// hidden on the Model tab alone, without a change to the drawing. Nothing is
/// appended to the wire; an older host answers `InvalidRequest`.
///
/// v122 appends `PluginRequest::SetSelectionPropertiesLayout` (request tag 87)
/// with the `HostApi` default `set_selection_properties_layout` and the types
/// `SelectionPropertiesLayout` and `SectionPlacement` (#6557): where a
/// plugin's sections stand in Properties, and the attributes they show in
/// place of the block's own rows. A plugin that sends it declares v122.
///
/// [`ListTreeRow`]: crate::dialog::ListTreeRow
pub const API_VERSION: u32 = 122;

/// Oldest plugin API major the current host still loads. This keeps previously
/// compiled cdylibs usable as long as their vtable layout is a prefix of the
/// current `HostApi` trait. V2 is no longer loaded: its ribbon wire types
/// predate the current ones, so a V2 plugin passed the gate and then failed
/// silently while registering its ribbon (#1085, #987).
pub const API_VERSION_MIN_SUPPORTED: u32 = 3;

/// Environment variable that caps the API major accepted by the host at
/// runtime. Set to `5` to disable V6 plugins, `4` to disable V5, or `3` for
/// V3-only mode.
pub const MAX_API_VERSION_ENV: &str = "OCS_PLUGIN_MAX_API_VERSION";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApiVersion {
    pub major: u32,
}

impl ApiVersion {
    pub const CURRENT: Self = Self { major: API_VERSION };

    /// True when this plugin version can run on `host`. A plugin is compatible
    /// with any host whose API major is the same or newer (new host methods are
    /// appended at the end of the vtable, so old plugins ignore them).
    pub fn is_compatible_with(&self, host: ApiVersion) -> bool {
        self.major <= host.major
    }
}

/// The effective maximum API major this host accepts, honoring
/// [`MAX_API_VERSION_ENV`]. This lets operators disable a new API major at
/// runtime without rebuilding.
pub fn effective_max_api_version() -> u32 {
    std::env::var(MAX_API_VERSION_ENV)
        .ok()
        .and_then(|s| s.parse().ok())
        .map(|max: u32| max.clamp(API_VERSION_MIN_SUPPORTED, API_VERSION))
        .unwrap_or(API_VERSION)
}

/// True when a plugin built against `plugin_major` can be loaded by this host.
/// The host supports majors from `API_VERSION_MIN_SUPPORTED` up to
/// [`effective_max_api_version`], which can be lowered at runtime via
/// `OCS_PLUGIN_MAX_API_VERSION`.
pub fn host_accepts_plugin_version(plugin_major: u32) -> bool {
    plugin_major >= API_VERSION_MIN_SUPPORTED && plugin_major <= effective_max_api_version()
}

/// A plugin's declaration of the entity classes it identifies via XDATA,
/// surfaced by the host as display-only type labels (the Properties panel
/// title and the automation `display_type` field).
///
/// The split is deliberate: the *identity* is a stable class KEY stamped into
/// the entity's XDATA (one string value per entity, e.g. `"MYAPP-CLASS:LINE"`)
/// and round-trips with the drawing; the *display labels* live in this
/// declaration, so they are plugin-localizable and fixable without rewriting
/// drawings. The declaration is consulted only while the declaring plugin is
/// loaded — a plugin that is not installed, disabled, failed to load, or whose
/// process has died contributes nothing, and its entities display as their
/// bare native type.
///
/// Declared through [`crate::host::BuiltinPlugin::entity_classes`] (API v10);
/// see `docs/plugin-architecture.md` for the full convention.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityClasses {
    /// XDATA application name whose records carry the class-identity keys
    /// (e.g. `"CVIFC"`). Should be one of the manifest's `xdata_apps` so the
    /// host knows the plugin writes under this id.
    pub app_id: &'static str,
    /// Prefix that marks a string XDATA value as a class-identity key
    /// (e.g. `"CVIFC-CLASS:"`). The remainder of the value is the class key.
    pub class_prefix: &'static str,
    /// Class key → display label (e.g. `"LINE"` → `"Linear Element"`), in
    /// declaration order. Display text never round-trips the drawing.
    pub labels: &'static [(&'static str, &'static str)],
}

#[cfg(test)]
mod tests {
    use crate::test_lock::ENV_LOCK;
    use serial_test::serial;

    use super::*;

    #[test]
    fn same_major_is_compatible() {
        assert!(ApiVersion::CURRENT.is_compatible_with(ApiVersion::CURRENT));
        assert!(!ApiVersion::CURRENT.is_compatible_with(ApiVersion {
            major: API_VERSION - 1,
        }));
        // Forward compatibility: a plugin compiled today runs on a future host
        // that only appends new vtable entries.
        assert!(ApiVersion::CURRENT.is_compatible_with(ApiVersion {
            major: API_VERSION + 1,
        }));
    }

    #[test]
    fn api_v2_plugin_runs_on_api_v3_host() {
        assert!(ApiVersion { major: 2 }.is_compatible_with(ApiVersion { major: 3 }));
    }

    #[test]
    #[serial]
    fn effective_max_defaults_to_api_version() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::remove_var(MAX_API_VERSION_ENV);
        assert_eq!(effective_max_api_version(), API_VERSION);
    }

    #[test]
    #[serial]
    fn effective_max_can_disable_v4() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var(MAX_API_VERSION_ENV, "3");
        assert_eq!(effective_max_api_version(), 3);
        assert!(!host_accepts_plugin_version(4));
        assert!(host_accepts_plugin_version(3));
        assert!(!host_accepts_plugin_version(2));
        std::env::remove_var(MAX_API_VERSION_ENV);
    }

    #[test]
    #[serial]
    fn effective_max_below_minimum_is_v3_only_mode() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var(MAX_API_VERSION_ENV, "2");
        assert_eq!(effective_max_api_version(), 3);
        assert!(!host_accepts_plugin_version(4));
        assert!(host_accepts_plugin_version(3));
        assert!(!host_accepts_plugin_version(2));
        std::env::remove_var(MAX_API_VERSION_ENV);
    }

    #[test]
    #[serial]
    fn effective_max_clamps_to_supported_range() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var(MAX_API_VERSION_ENV, "9999");
        assert_eq!(effective_max_api_version(), API_VERSION);
        std::env::set_var(MAX_API_VERSION_ENV, "1");
        assert_eq!(effective_max_api_version(), API_VERSION_MIN_SUPPORTED);
        std::env::remove_var(MAX_API_VERSION_ENV);
    }

    #[test]
    #[serial]
    fn host_accepts_supported_range() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::remove_var(MAX_API_VERSION_ENV);
        assert!(host_accepts_plugin_version(API_VERSION_MIN_SUPPORTED));
        assert!(host_accepts_plugin_version(API_VERSION));
        assert!(!host_accepts_plugin_version(API_VERSION + 1));
        assert!(!host_accepts_plugin_version(API_VERSION_MIN_SUPPORTED - 1));
    }
}

/// Static metadata every plugin supplies at registration time.
/// Keep fields in sync with `plugin.toml` beside the package.
#[derive(Clone, Copy, Debug)]
pub struct PluginManifest {
    pub id: &'static str,
    pub name: &'static str,
    pub version: &'static str,
    pub description: &'static str,
    pub api_version: ApiVersion,
    /// Sort key for add-on ribbon tabs (lower = further left among plugins).
    pub ribbon_order: i32,
    pub xdata_apps: &'static [&'static str],
    pub command_prefixes: &'static [&'static str],
}
