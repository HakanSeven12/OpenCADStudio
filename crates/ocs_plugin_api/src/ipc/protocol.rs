//! Request/response envelopes exchanged between the host and a plugin process.
//!
//! A single bidirectional socket is used. Each side sends either a request
//! (expecting a response) or a response (to a previous request). This lets the
//! host handle plugin RPCs inline while it waits for the result of a host→plugin
//! request such as `Dispatch`, avoiding the need for two sockets or threads.
//!
//! Compatibility rule: new variants are appended at the end of every public enum
//! (`HostRequest`, `HostResponse`, `PluginRequest`, `PluginResponse`,
//! `RunnerHandshake`) so older plugins keep their bincode discriminant indices.
//! The V4 additions are a separate frame layer in [`crate::ipc::v4`] and do not
//! alter these enums.
//!
//! The pre-shared runner token is delivered through [`PLUGIN_TOKEN_ENV`]
//! (`OCS_PLUGIN_TOKEN`). The runner must present the same token immediately
//! after connecting or the host closes the connection.

use serde::{Deserialize, Serialize};

use crate::host::{
    CommandSource, CommandStep, CustomGripEvent, CustomGripResponse, GripInfo, HostSettingValue,
    InteractiveInputKind, PluginConstraint, PluginGrip, XRecordEntry, XRecordRead, XRecordUpdate,
};
use crate::manifest::ApiVersion;
use crate::ribbon::owned::{OwnedEntityClasses, OwnedPluginManifest, OwnedRibbonGroup};

pub use crate::host::PreviewWire;
pub use document::xdata::{ExtendedDataRecord, XDataValue};
pub use document::{Document, EntityType, Handle};

/// Events the host forwards to an active plugin `InteractiveCommand`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum InteractiveEvent {
    /// User clicked or specified a point coordinate.
    Point([f64; 3]),
    /// User pressed Enter or Return to complete input.
    Enter,
    /// User selected an existing entity in the drawing.
    ObjectPick { handle: Handle, pt: [f64; 3] },
    /// User cancelled the prompt (e.g. pressed ESC), resetting interactive collection.
    Cancel,
    /// A set of entities selected during selection gathering mode.
    SelectionComplete(Vec<Handle>),
    /// V7 (additive): modal dialog submitted or cancelled.
    DialogResponse(crate::dialog::DialogResponse),
    /// V27 (additive): command-line text submitted for the interactive step.
    TextInput(String),
    /// V52 (additive; appended at the tail): an object pick answered as a
    /// reference through the kind registry
    /// ([`crate::host::ObjectPickRef`]), with the picked element's slot
    /// where the host can name one. Sent only to plugins whose manifest
    /// declares v52 or newer, and only for an object of a registered kind;
    /// every other pick stays on [`InteractiveEvent::ObjectPick`], whose
    /// payload keeps its exact shape.
    ObjectPickRef(crate::host::ObjectPickRef),
}

/// Initial handshake sent by the plugin runner immediately after connecting.
///
/// The runner proves it was spawned by this host by presenting a pre-shared
/// token delivered through the `OCS_PLUGIN_TOKEN` environment variable. A
/// mismatch causes the host to close the connection.
///
/// `TokenV4` is appended as the last variant so the existing `Token(String)`
/// variant keeps its bincode discriminant index (0), preserving V2/V3 wire
/// compatibility.
#[derive(Debug, Serialize, Deserialize)]
pub enum RunnerHandshake {
    Token(String),
    TokenV4 {
        token: String,
        protocol_version: u32,
    },
}

/// Environment variable through which the host passes the pre-shared
/// authentication token to the plugin runner child process.
pub const PLUGIN_TOKEN_ENV: &str = "OCS_PLUGIN_TOKEN";

/// Requests the host sends to the plugin runner.
#[derive(Debug, Serialize, Deserialize)]
pub enum HostRequest {
    GetManifest,
    GetRibbon,
    Dispatch {
        cmd: String,
    },
    InteractiveEvent {
        command_id: u64,
        event: InteractiveEvent,
    },
    GetPrompt {
        command_id: u64,
    },
    NeedsEntityPick {
        command_id: u64,
    },
    Shutdown,
    ExecuteCode {
        command_id: u64,
        source: CommandSource,
        code: String,
        tab_index: usize,
    },
    /// V7: release an interactive command after completion or cancellation.
    DropInteractive {
        command_id: u64,
    },
    /// V7: cursor move preview update during an interactive command.
    CursorMove {
        command_id: u64,
        pt: [f64; 3],
    },
    /// V11: one drag event for a plugin-declared custom grip, delivered to
    /// the owning plugin only. The runner passes the plugin a full HostApi
    /// proxy, so the settle phase can perform writes (possibly nested, over
    /// the multiplexed link) inside the plugin's own undo scope.
    CustomGripEvent {
        tab_index: usize,
        event: CustomGripEvent,
    },
    /// V7 (additive): query if an interactive command is in selection-gathering mode (as for `ssget`).
    IsSelectionGathering {
        command_id: u64,
    },
    /// V7 (additive): query if an interactive command permits drag window/crossing box selections.
    AcceptsDragSelection {
        command_id: u64,
    },
    /// V7 (additive): query if an interactive command rejects locked layers during selection.
    SelectionRejectsLockedLayers {
        command_id: u64,
    },
    /// V7: query optional modal dialog for an interactive command.
    GetModalDialog {
        command_id: u64,
    },
    /// V19 (additive): an event (choice change, button, toggle, table row)
    /// inside the interactive command's open modal dialog. The runner answers
    /// with [`HostResponse::DialogAction`] carrying the command's
    /// `on_dialog_action` result, so out-of-process plugins can replace,
    /// submit or close their dialog like in-process ones.
    DialogAction {
        command_id: u64,
        event: crate::dialog::DialogEvent,
    },
    /// V24 (additive): mid-command Ctrl+Z. The runner answers with
    /// [`HostResponse::UndoStep`] carrying the command's `on_undo_step`
    /// result. A v23 runner cannot decode this request: the host sends it
    /// only to plugins whose manifest declares v24 or newer.
    UndoStep {
        command_id: u64,
    },
    /// V25 (additive): the plugin's AI tools. The runner answers with
    /// [`HostResponse::Tools`]; sent only to plugins declaring v25 or newer.
    ListTools,
    /// V25 (additive): run one AI tool on the given tab. The runner answers
    /// with [`HostResponse::ToolResult`].
    CallTool {
        tab_index: usize,
        name: String,
        arguments: String,
    },
    /// V27 (additive): query the command-line input mode of an interactive step.
    GetInputKind {
        command_id: u64,
    },
    /// V31 (additive): the plugin's extra ribbon tabs. The runner answers
    /// with [`HostResponse::RibbonTabs`]; sent only to plugins declaring v31.
    GetRibbonTabs,
    /// V34 (additive): the title of the plugin's main ribbon tab, its ribbon
    /// module's `CadModule::title`. The runner answers with
    /// [`HostResponse::Text`]; sent only to plugins declaring v34.
    GetRibbonTitle,
    /// V47 (additive): the plugin's declarations as JSON text (capabilities,
    /// record schemas and, in later versions, commands and kinds), or `None`
    /// for a plugin without declarations. The runner answers with
    /// [`HostResponse::Declarations`]; sent only to plugins declaring v47.
    GetDeclarations,
    /// V53 (additive): a double-click on `handle`, an entity carrying one of
    /// the plugin's `xdata_apps`, at world `point`, on the given tab. The
    /// runner answers with [`HostResponse::Bool`]: `true` when the plugin's
    /// `on_double_click` handled it. Sent only to plugins declaring v53.
    DoubleClick {
        tab_index: usize,
        handle: Handle,
        point: [f64; 3],
    },
    /// V53 (additive): a pick of the plugin's right-click menu entry `id`
    /// (from the `context_menu` key of its declarations) with the selected
    /// entities the plugin owns, `handles`, on the given tab. The runner answers with
    /// [`HostResponse::Bool`]: `true` when the plugin's `on_context_menu`
    /// handled it. Sent only to plugins declaring v53.
    ContextMenu {
        tab_index: usize,
        id: String,
        handles: Vec<Handle>,
    },
    /// V66 (additive): size and georeference of the raster at `path`, from
    /// the plugin's region decoder (`BuiltinPlugin::region_info`). The
    /// runner answers with [`HostResponse::RegionInfo`]. Sent only to plugins
    /// declaring v66, and only for an extension listed in the
    /// `region_decoders` key of their declarations.
    RegionInfo { path: String },
    /// V66 (additive): the source pixels `rect` (`[x, y, w, h]`) of `path`
    /// resampled to `out`, from `BuiltinPlugin::decode_region`. `pixels` is
    /// a file of exactly `out.0 × out.1 × 4` bytes the host created; the
    /// runner maps it and writes the RGBA rows there, top row first, and
    /// answers [`HostResponse::Bool`] `true`, or [`HostResponse::Error`].
    /// Sent only to plugins declaring v66.
    DecodeRegion {
        path: String,
        rect: [u32; 4],
        out: (u32, u32),
        pixels: String,
    },
    /// V71 (additive): the point an interactive step's ortho and polar
    /// tracking measure from (`InteractiveCommand::drafting_base`). The
    /// runner answers with [`HostResponse::DraftingBase`]; sent only to
    /// plugins declaring v71.
    GetDraftingBase {
        command_id: u64,
    },
    /// V108 (additive): what the plugin offers for new sheets on a paper
    /// (`BuiltinPlugin::sheet_setups`); `request` is JSON text. The runner
    /// answers with [`HostResponse::ToolResult`], the list as JSON text. Sent
    /// only to plugins declaring v108 with the `sheet_setup` key in their
    /// declarations.
    SheetSetups {
        tab_index: usize,
        request: String,
    },
    /// V108 (additive): sheets were made with a sheet setup of the plugin
    /// (`BuiltinPlugin::on_sheets_made`); `request` is JSON text. The runner
    /// answers with [`HostResponse::ToolResult`]. Sent only to plugins
    /// declaring v108.
    SheetsMade {
        tab_index: usize,
        request: String,
    },
}

/// Responses the plugin runner sends back for `HostRequest`.
#[derive(Debug, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)] // reason: public plugin interface
pub enum HostResponse {
    Bool(bool),
    CommandStep(Box<CommandStep>),
    Text(String),
    Ribbon(Vec<OwnedRibbonGroup>),
    Manifest(OwnedPluginManifest),
    Error(String),
    CodeExecutionResult(crate::host::ExecutionResult),
    PreviewWires(Vec<PreviewWire>),
    /// V11: the owning plugin's answer to a custom-grip drag event: the
    /// preview wire set that replaces its previous live preview.
    CustomGrip(CustomGripResponse),
    ModalDialog(Option<crate::dialog::DialogDef>),
    /// V19 (additive): answer to [`HostRequest::DialogAction`].
    DialogAction(crate::dialog::DialogActionResponse),
    /// V24 (additive): answer to [`HostRequest::UndoStep`]; `None` when the
    /// command leaves Ctrl+Z to the document undo.
    UndoStep(Option<Box<CommandStep>>),
    /// V25 (additive): answer to [`HostRequest::ListTools`].
    Tools(Vec<crate::host::PluginTool>),
    /// V25 (additive): answer to [`HostRequest::CallTool`]: the result as
    /// JSON text, or the plugin's error message.
    ToolResult(Result<String, String>),
    /// V27 (additive): answer to [`HostRequest::GetInputKind`].
    InputKind(InteractiveInputKind),
    /// V31 (additive): answer to [`HostRequest::GetRibbonTabs`].
    RibbonTabs(Vec<crate::ribbon::owned::OwnedRibbonTab>),
    /// V47 (additive): answer to [`HostRequest::GetDeclarations`]: the JSON
    /// text of the plugin's declarations, or `None`.
    Declarations(Option<String>),
    /// V66 (additive): answer to [`HostRequest::RegionInfo`].
    RegionInfo(Option<crate::host::RegionRasterInfo>),
    /// V71 (additive): answer to [`HostRequest::GetDraftingBase`].
    DraftingBase(Option<[f64; 3]>),
}

/// Requests the plugin runner sends to the host.
#[derive(Debug, Serialize, Deserialize)]
pub enum PluginRequest {
    PushInfo(String),
    PushOutput(String),
    PushError(String),
    AddEntity(EntityType),
    /// Replace the existing entity carrying this entity's handle in place.
    UpdateEntity(EntityType),
    /// Delete the entity with `handle`.
    RemoveEntity {
        handle: Handle,
    },
    BumpGeometry,
    ReadRecord {
        handle: Handle,
        app_name: String,
    },
    WriteRecord {
        handle: Handle,
        record: ExtendedDataRecord,
    },
    RemoveRecord {
        handle: Handle,
        app_name: String,
    },
    PushUndo {
        label: String,
    },
    SetDirty,
    StartInteractive {
        command_id: u64,
    },
    DocumentSnapshot,
    /// Ask the host to create/refresh a shared-memory document view and return
    /// the file path + current version.
    OpenDocumentView,
    /// Add multiple entities in a single request.
    AddEntities(Vec<EntityType>),
    /// V4: ask the host to create/refresh a tab-keyed shared-memory document
    /// view and return the file path + current version.
    OpenDocumentViewV4 {
        tab_id: u64,
    },
    /// V4: ask the host to close the tab-keyed shared-memory document view.
    CloseDocumentViewV4 {
        tab_id: u64,
    },
    /// V4: ask the host for the stable tab identifier of the active tab.
    GetTabId,
    /// V5: ask the host for the filesystem path of the document in `tab_id`.
    DocumentPath {
        tab_id: u64,
    },
    /// Add a layer to the active document with full initial properties.
    AddLayer(crate::host::LayerConfig),
    /// Modify specified properties of an existing layer in the active document.
    ModifyLayer(crate::host::LayerConfig),
    /// Run a command on the active document tab's command line (AutoLISP style).
    ExecuteCommand(String),
    /// Read a host-managed setting without nested command dispatch.
    GetSystemVariable {
        name: String,
    },
    /// Change a host-managed setting without nested command dispatch.
    SetSystemVariable {
        name: String,
        value: HostSettingValue,
    },
    /// V7: validate and replace existing entities in a single undo step.
    UpdateEntitiesTransaction {
        label: String,
        entities: Vec<EntityType>,
    },
    /// V7: synchronous selection read/write for the dispatch tab.
    GetSelection,
    SetSelection {
        handles: Vec<Handle>,
    },
    /// V7 (additive): kernel-backed solid create or transform.
    SolidOperation {
        operation: crate::host::SolidOperation,
    },
    /// V7 (additive): drawing table record create/modify/rename/delete.
    TableOperation {
        operation: crate::host::TableOperation,
    },
    /// V7 (additive): drive an OCS command.
    RunCommand {
        request: crate::host::CommandRequest,
    },
    /// V8 (additive): create an XRecord under a named-object-dictionary path.
    CreateXRecord {
        dictionary_path: Vec<String>,
        name: String,
        entries: Vec<crate::host::XRecordEntry>,
    },
    /// V8 (additive): read the entries of an existing XRecord.
    ReadXRecord {
        dictionary_path: Vec<String>,
        name: String,
    },
    /// V8 (additive): replace the entries of an existing XRecord.
    UpdateXRecord {
        dictionary_path: Vec<String>,
        name: String,
        entries: Vec<crate::host::XRecordEntry>,
    },
    /// V8 (additive): delete an XRecord and its dictionary entry.
    DeleteXRecord {
        dictionary_path: Vec<String>,
        name: String,
    },
    /// V8 (additive): list the XRecord names under a dictionary path.
    ListXRecords {
        dictionary_path: Vec<String>,
    },
    /// V9 (additive): mark an entity reference-only (plugin-owned display data).
    SetReferenceOnly {
        handle: Handle,
        reference_only: bool,
    },
    /// V11 (additive): enumerate an entity's built-in grips with viewport
    /// parity.
    EntityGrips {
        handle: Handle,
    },
    /// V11 (additive): perform the one-undo-step grip edit an interactive
    /// drag performs.
    GripDrag {
        handle: Handle,
        grip_id: usize,
        to: [f64; 3],
    },
    /// V11 (additive): declare (or clear) the calling plugin's custom grip
    /// points. The declaring plugin's identity is attached by the host from
    /// the serving process's own manifest, never from the frame.
    SetPluginGrips {
        grips: Vec<PluginGrip>,
    },
    /// V12 (additive): read specific entities by handle — cheap per-entity
    /// reads for refresh passes, so a plugin that writes and re-reads never
    /// re-clones the full document snapshot (the v11.1 per-boundary cost:
    /// every write invalidated the session snapshot).
    GetEntitiesBatch {
        handles: Vec<Handle>,
    },
    /// V13 (additive): create a parametric constraint directly (the
    /// interactive COINCIDENT/TANGENT machinery, no command line, no echo;
    /// joins the caller's open plugin scope).
    CreateConstraint {
        constraint: PluginConstraint,
    },
    /// V13 (additive): read several XRecords in one round trip.
    ReadXRecords {
        reads: Vec<XRecordRead>,
    },
    /// V13 (additive): replace the entries of several XRecords in one
    /// round trip (one shared undo composition).
    UpdateXRecords {
        updates: Vec<XRecordUpdate>,
    },
    /// V13 (additive): list a dictionary's XRecords with their entries in
    /// one answer.
    ListXRecordsWithEntries {
        dictionary_path: Vec<String>,
    },
    /// V14 (additive): turn a declared parametric chain into reference-only
    /// display geometry (one publish, the entity-write undo contract).
    StageParametricChain {
        reference_name: String,
        chain: crate::host::ParametricChain,
        tolerance: f64,
    },
    /// V14 (additive): evaluate a declared chain at `s` — a pure read.
    SampleParametric {
        chain: crate::host::ParametricChain,
        s: f64,
    },
    /// V14 (additive): register a plugin-scoped entity class — session
    /// state; idempotent for an equal schema, refusing a mismatch.
    RegisterPluginClass {
        class: crate::host::PluginClassDeclaration,
    },
    /// V14 (additive): stage one instance of a registered plugin class —
    /// identity plus a host-evaluated design descriptor (the entity-write
    /// undo contract; reference-only; capped).
    StagePluginClassInstance {
        instance: crate::host::PluginClassInstance,
    },
    /// V14 (additive): read a registered class instance's declared
    /// parameter rows — the read half of the session's properties pair
    /// across the wire (the identity stamp resolves; the record row stays
    /// the values' truth).
    PluginClassInstanceProperties {
        handle: Handle,
    },
    /// V7 (additive): modal form dialog request.
    ShowDialog(crate::dialog::DialogDef),
    /// V7 (additive): register a persistent dockable side panel.
    RegisterPanel(crate::dialog::PanelDef),
    /// V7 (additive): update control values in a persistent dockable side
    /// panel. The payload is the value map the request has carried since v7:
    /// every plugin compiled before API v51 encodes exactly these bytes, so
    /// the field keeps its type and the variant its discriminant. The two
    /// optional direct-edit fields of API v51 (`cell_errors`, `kpis`) travel
    /// on [`PluginRequest::UpdatePanelValues`] instead.
    UpdatePanel {
        panel_id: String,
        values: std::collections::HashMap<String, crate::dialog::DialogValue>,
    },
    /// V7 (additive): toggle visibility or show/hide a persistent dockable side panel.
    TogglePanel {
        panel_id: String,
        show: Option<bool>,
    },
    /// V14: open one undo step that later messages join until
    /// [`PluginRequest::EndUndoGroup`].
    BeginUndoGroup {
        label: String,
    },
    /// V14: close the step [`PluginRequest::BeginUndoGroup`] opened.
    EndUndoGroup,
    /// V14: a page of the entities matching a control-API `query` JSON.
    QueryEntities {
        query: String,
    },
    /// V15 (additive): register the declarative quad cursor menu panels this
    /// plugin contributes (mirrors `RegisterPanel`; the owning plugin's id
    /// comes from the transport, never the wire).
    RegisterQuadPanels {
        panels: Vec<crate::dialog::QuadPanelDef>,
    },
    /// V15 (additive): remove the named quad panels the plugin owns (ids
    /// owned by another plugin are refused in the response).
    UnregisterQuadPanels {
        panel_ids: Vec<String>,
    },
    /// Additive: audit a declared chain without staging or mutating host state.
    ValidateParametricChain {
        chain: crate::host::ParametricChain,
        tolerance: f64,
    },
    /// Additive: read the current state of an owned dock panel.
    PanelSnapshot {
        panel_id: String,
    },
    /// V22 (additive): create or update the model-space GEODATA object.
    SetGeoLocation {
        location: crate::host::GeoLocation,
    },
    /// V22 (additive): remove the model-space GEODATA object.
    RemoveGeoLocation,
    /// V29: publish or replace one panel's surface for the authenticated
    /// owner. The first publish mounts it; a later one replaces it when its
    /// revision advances, and the same scene at the head is a no-op.
    PanelSurfacePublish {
        panel_id: String,
        surface: crate::scene::PanelSurface,
    },
    /// V29 (additive): apply a bounded, revision-checked op list to the
    /// panel's stored scene atomically (all-or-nothing): a stale base or
    /// any op failure refuses with the typed rejection and zero mutation;
    /// success stores the patched scene at exactly one revision past the
    /// base. Same ownership rules as the publish.
    PanelSurfacePatch {
        panel_id: String,
        patch: crate::scene::ScenePatch,
    },
    /// V29 (additive): install a bounded, revision-checked page of widget
    /// rows into the panel's widget surface atomically (all-or-nothing) —
    /// the lazy-expansion and paging primitive (finding F4): installing
    /// another page never replaces the whole surface.
    PanelSurfacePage {
        panel_id: String,
        page: crate::widget::WidgetPage,
    },
    /// V29 (additive): apply a bounded, revision-checked table patch
    /// (cell/row ops) to the panel's stored table atomically
    /// (all-or-nothing) — the cell-edit and row-update primitive.
    PanelSurfaceTablePatch {
        panel_id: String,
        patch: crate::tables::TablePatch,
    },
    /// V42 (additive): the drawing's references (`HostApi::xrefs`).
    Xrefs,
    /// V42 (additive): `HostApi::set_ribbon_enabled`.
    SetRibbonEnabled { tool_id: String, enabled: bool },
    /// V42 (additive): `HostApi::set_status_text`.
    SetStatusText { slot: String, text: Option<String> },
    /// V45 (additive): update several existing entities in one host pass
    /// without opening a separate transaction undo step.
    UpdateEntities(Vec<EntityType>),
    /// V45 (additive): remove several entities by handle in one host pass.
    RemoveEntities {
        handles: Vec<Handle>,
    },
    /// V47 (additive): run a host operation on resident data
    /// ([`crate::ops::OpRequest`]); answered with
    /// [`PluginResponse::OpResult`]. The frames support every op of the
    /// catalog; a new op adds no wire variant.
    OpInvoke {
        request: Box<crate::ops::OpRequest>,
    },
    /// V48 (additive): a command name the plugin made available at runtime,
    /// for the command line's autocomplete.
    RegisterCommandName(String),
    /// V48 (additive): the command name is gone (undefined, tab closed).
    UnregisterCommandName(String),
    /// V51 (additive; appended at the tail): update a panel with the two
    /// optional direct-edit fields (`cell_errors`, `kpis`) of API v51 beside
    /// the values ([`crate::dialog::UpdatePanelValues`]). The v7
    /// [`PluginRequest::UpdatePanel`] keeps its map payload and its
    /// discriminant, so an older plugin's bytes decode unchanged.
    UpdatePanelValues {
        panel_id: String,
        values: crate::dialog::UpdatePanelValues,
    },
    /// V52 (additive; appended at the tail): declare (or clear) the calling
    /// plugin's custom grip points with the optional reference anchors
    /// ([`crate::host::PluginGripDecl`]; answered with the existing
    /// [`PluginResponse::SetPluginGripsResult`]). The v11
    /// [`PluginRequest::SetPluginGrips`] keeps its exact payload — a bincode
    /// payload shorter than its struct is a decode error, so the grip struct
    /// does not grow; a reference-anchored declaration rides this tail twin
    /// instead. A peer that predates the tag never decodes it, so a plugin
    /// that sends it declares v52.
    SetPluginGripsRef {
        grips: Vec<crate::host::PluginGripDecl>,
    },
    /// v65 (additive; appended at the tail): load the first page of every
    /// host-paged table of the owner's panel `panel_id` again, from the
    /// drawing's state now, as its registration loaded it. Nothing else of
    /// the panel changes. Answered with [`PluginResponse::Bool`]: whether the
    /// host holds the panel for the caller. A host predating the tag answers
    /// nothing a plugin reads, so a plugin that sends it declares v65.
    RefreshPanelTable {
        panel_id: String,
    },
    /// v67 (additive; appended at the tail): `HostApi::plot_media_names`,
    /// answered with [`PluginResponse::PlotMediaNames`]. A host predating the
    /// tag answers nothing a plugin reads, so a plugin that sends it declares
    /// v67.
    PlotMediaNames {
        device: String,
    },
    /// v70 (additive; appended at the tail): the custom-grip batch whose
    /// grips each name the point the drag's drafting aids measure from
    /// ([`crate::host::PluginGripBased`]; answered with the existing
    /// [`PluginResponse::SetPluginGripsResult`]). The v11
    /// [`PluginRequest::SetPluginGrips`] keeps its exact payload. A peer that
    /// predates the tag never decodes it, so a plugin that sends it declares
    /// v70.
    SetPluginGripsBased {
        grips: Vec<crate::host::PluginGripBased>,
    },
    /// v81 (additive; appended at the tail): `HostApi::set_draw_order`,
    /// answered with [`PluginResponse::SetDrawOrderResult`]. A peer that
    /// predates the tag never decodes it, so a plugin that sends it declares
    /// v81.
    SetDrawOrder {
        handles: Vec<Handle>,
        placement: crate::host::DrawOrderPlacement,
    },
    /// v86 (additive; appended at the tail):
    /// `HostApi::set_selection_properties`, answered with
    /// [`PluginResponse::Bool`]. A peer that predates the tag never decodes
    /// it, so a plugin that sends it declares v86.
    SetSelectionProperties {
        tab_id: u64,
        revision: u64,
        sections: Vec<crate::host::PropertySection>,
    },
    /// v87 (additive; appended at the tail):
    /// `HostApi::begin_undo_group_joining`, answered with
    /// [`PluginResponse::Ok`]. A peer that predates the tag never decodes
    /// it, so a plugin that sends it declares v87.
    BeginUndoGroupJoining {
        label: String,
        tab_id: u64,
        version: u64,
    },
    /// v88 (additive; appended at the tail):
    /// `HostApi::set_editable_selection_properties`, answered with
    /// [`PluginResponse::Bool`]. A peer that predates the tag never decodes
    /// it, so a plugin that sends it declares v88.
    SetEditableSelectionProperties {
        tab_id: u64,
        revision: u64,
        sections: Vec<crate::host::EditablePropertySection>,
    },
    SetMapSources {
        tab_id: u64,
        sources: Vec<crate::live_map::MapSource>,
    },
    AddMapTiles {
        source: String,
        tiles: Vec<crate::live_map::MapTile>,
        trouble: Option<String>,
    },
    /// v118 (additive; appended at the tail): `HostApi::entity_bounds`,
    /// answered with [`PluginResponse::EntityBounds`].
    EntityBounds {
        entity: Box<EntityType>,
    },
    /// v122 (additive; appended at the tail):
    /// `HostApi::set_selection_properties_layout`, answered with
    /// [`PluginResponse::Bool`]. A peer that predates the tag never decodes
    /// it, so a plugin that sends it declares v122.
    SetSelectionPropertiesLayout {
        tab_id: u64,
        revision: u64,
        layout: crate::host::SelectionPropertiesLayout,
    },
}

/// Responses the host sends back for `PluginRequest`.
#[derive(Debug, Serialize, Deserialize)]
pub enum PluginResponse {
    Ok,
    Bool(bool),
    Handle(Handle),
    Record(Option<ExtendedDataRecord>),
    Document(Box<Document>),
    Error(String),
    /// Path to the memory-mapped file and the current snapshot version.
    DocumentView {
        path: String,
        version: u64,
    },
    Handles(Vec<Handle>),
    /// V4: path to the tab-keyed memory-mapped file and current version.
    DocumentViewV4 {
        path: String,
        version: u64,
    },
    /// V4: stable tab identifier of the active tab.
    TabId(u64),
    /// V5: filesystem path of the document in the requested tab, if any.
    DocumentPath(Option<std::ffi::OsString>),
    /// Optional entity handle (e.g. from AddLayer).
    OptHandle(Option<Handle>),
    SystemVariable(Option<HostSettingValue>),
    SystemVariableResult(Result<HostSettingValue, String>),
    EntityTransactionResult(Result<(), String>),
    Selection(Vec<Handle>),
    SelectionResult(Result<(), String>),
    SolidResult(Result<Handle, String>),
    TableResult(Result<Handle, String>),
    CommandResult(Result<crate::host::CommandOutcome, String>),
    /// V8 (additive): handle of a created XRecord.
    XRecordCreateResult(Result<Handle, String>),
    /// V8 (additive): entries of a read XRecord.
    XRecordEntries(Result<Vec<crate::host::XRecordEntry>, String>),
    /// V8 (additive): handle of an updated XRecord.
    XRecordUpdateResult(Result<Handle, String>),
    /// V8 (additive): the removed XRecord, with its prior content.
    XRecordDeleteResult(Result<crate::host::XRecord, String>),
    /// V8 (additive): XRecord names under a dictionary path.
    XRecordNames(Result<Vec<String>, String>),
    /// V9 (additive): outcome of the reference-only designation.
    SetReferenceOnlyResult(Result<(), String>),
    /// V11 (additive): an entity's built-in grip list.
    EntityGripsResult(Result<Vec<GripInfo>, String>),
    /// V11 (additive): outcome of a programmatic grip drag.
    GripDragResult(Result<(), String>),
    /// V11 (additive): outcome of a custom-grip declaration.
    SetPluginGripsResult(Result<(), String>),
    /// V12 (additive): per-entity reads by handle (None per unknown handle).
    GetEntitiesBatchResult(Result<Vec<Option<EntityType>>, String>),
    /// V13 (additive): outcome of a direct constraint creation.
    CreateConstraintResult(Result<(), String>),
    /// V13 (additive): batched XRecord reads (per-entry results).
    ReadXRecordsResult(Result<Vec<Result<Vec<XRecordEntry>, String>>, String>),
    /// V13 (additive): batched XRecord updates (per-entry results).
    UpdateXRecordsResult(Result<Vec<Result<Handle, String>>, String>),
    /// V13 (additive): dictionary XRecords with their entries.
    ListXRecordsWithEntriesResult(Result<Vec<(String, Vec<XRecordEntry>)>, String>),
    /// V14 (additive): handles of the staged display entities.
    StageParametricChainResult(Result<Vec<Handle>, String>),
    /// V14 (additive): the evaluated chain point, `None` outside the chain.
    SampleParametricResult(Result<Option<crate::host::ParametricSample>, String>),
    /// V14 (additive): outcome of a plugin class registration.
    RegisterPluginClassResult(Result<(), String>),
    /// V14 (additive): handles of the staged instance display set.
    StagePluginClassInstanceResult(Result<Vec<Handle>, String>),
    /// V14 (additive): a class instance's declared parameter rows (the
    /// read half of the session's properties pair).
    PluginClassInstancePropertiesResult(Result<Vec<crate::host::PluginClassParameterRow>, String>),
    DialogResult(crate::dialog::DialogResponse),
    PanelRegistered(bool),
    PanelUpdated(bool),
    PanelToggled(bool),
    /// V14: answer to [`PluginRequest::QueryEntities`].
    EntityPage(Result<crate::host::EntityPage, String>),
    /// V15 (additive): outcome of a quad panel registration or removal —
    /// one `ok` entry per request panel (request order), plus a short reason
    /// string for each refused entry.
    QuadPanelsRegistered {
        ok: Vec<bool>,
        errors: Vec<String>,
    },
    /// Additive: outcome of pure parametric-chain validation.
    ValidateParametricChainResult(Result<(), String>),
    /// Additive: current state of an owned dock panel.
    PanelSnapshot(Result<crate::dialog::PanelSnapshot, String>),
    /// V22 (additive): the GEODATA handle written by `SetGeoLocation`.
    GeoLocationSet(Result<crate::host::Handle, String>),
    /// V22 (additive): whether `RemoveGeoLocation` removed an object.
    GeoLocationRemoved(Result<bool, String>),
    /// V29: the stored revision, or the reason the publish was refused.
    PanelSurfacePublished(Result<crate::scene::SceneRevision, crate::scene::SurfaceReject>),
    /// V29 (additive): outcome of a panel surface patch — the stored
    /// revision after the atomic apply, or the typed refusal (stale base,
    /// foreign ownership, unknown ids, budget overflow); the stored scene
    /// never ends up partially patched.
    PanelSurfacePatchResult(Result<crate::scene::SceneRevision, crate::scene::SurfaceReject>),
    /// V29 (additive): outcome of a widget page install — the stored
    /// widget revision after the atomic install, or the typed refusal.
    PanelSurfacePageResult(Result<crate::widget::WidgetRevision, crate::widget::WidgetReject>),
    /// V29 (additive): outcome of a WIDGET surface publish — the stored
    /// widget revision (the widget tier's independent revision space), or
    /// the typed refusal.
    PanelWidgetPublished(Result<crate::widget::WidgetRevision, crate::widget::WidgetReject>),
    /// V29 (additive): outcome of a TABLE surface publish — the stored
    /// table revision (the table tier's independent revision space), or
    /// the typed refusal.
    PanelTablePublished(Result<crate::tables::TableRevision, crate::tables::TableReject>),
    /// V29 (additive): outcome of a table patch — the stored revision
    /// after the atomic apply, or the typed refusal; the stored table
    /// never ends up partially patched.
    PanelTablePatchResult(Result<crate::tables::TableRevision, crate::tables::TableReject>),
    /// V42 (additive): the drawing's references, or why they were not read.
    Xrefs(Result<Vec<crate::host::XrefInfo>, String>),
    /// V42 (additive): whether a ribbon button had that tool id.
    RibbonEnabledSet(bool),
    /// V42 (additive): whether the host shows status bar text.
    StatusTextSet(bool),
    /// V45 (additive): per-item boolean outcomes for batched entity updates or
    /// removals (`UpdateEntities` / `RemoveEntities`), in request order.
    Bools(Vec<bool>),
    /// V47 (additive): the verdict of an `OpInvoke`, one entry per judged
    /// item ([`crate::ops::OpResponse`]).
    OpResult(Box<crate::ops::OpResponse>),
    /// v67 (additive): the paper sizes of a plot device, or why they were
    /// not listed.
    PlotMediaNames(Result<Vec<String>, String>),
    /// v81 (additive): the verdict of a `SetDrawOrder`.
    SetDrawOrderResult(Result<(), String>),
    /// v118 (additive; appended at the tail): answer to
    /// [`PluginRequest::EntityBounds`].
    #[allow(clippy::type_complexity)] // reason: public plugin interface
    EntityBounds(Result<Option<([f64; 3], [f64; 3])>, String>),
}

/// Messages sent from the host to the plugin runner.
#[derive(Debug, Serialize, Deserialize)]
pub enum HostToPlugin {
    Request(HostRequest),
    Response(Box<PluginResponse>),
}

/// Messages sent from the plugin runner to the host.
#[derive(Debug, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)] // reason: public plugin interface
pub enum PluginToHost {
    Request(Box<PluginRequest>),
    Response(HostResponse),
}

/// Convenience helper for manifest serialization.
impl From<&'static crate::manifest::PluginManifest> for OwnedPluginManifest {
    fn from(m: &'static crate::manifest::PluginManifest) -> Self {
        Self {
            id: m.id.to_string(),
            name: m.name.to_string(),
            version: m.version.to_string(),
            description: m.description.to_string(),
            api_version: m.api_version.major,
            ribbon_order: m.ribbon_order,
            xdata_apps: m.xdata_apps.iter().map(|s| s.to_string()).collect(),
            command_prefixes: m.command_prefixes.iter().map(|s| s.to_string()).collect(),
            // The declaration does not live on the static manifest struct (its
            // layout is frozen ABI, shared by pointer with older cdylibs); the
            // runner folds the API-v10 trait accessor in after conversion.
            entity_classes: None,
        }
    }
}

impl From<&'static crate::manifest::EntityClasses> for OwnedEntityClasses {
    fn from(c: &'static crate::manifest::EntityClasses) -> Self {
        Self {
            app_id: c.app_id.to_string(),
            class_prefix: c.class_prefix.to_string(),
            labels: c
                .labels
                .iter()
                .map(|(key, label)| (key.to_string(), label.to_string()))
                .collect(),
        }
    }
}

impl OwnedPluginManifest {
    pub fn api_version(&self) -> ApiVersion {
        ApiVersion {
            major: self.api_version,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::v4::protocol::{HostToPluginV4, NotificationEnvelope};
    use crate::scene::{PanelScene, PanelSurface, SceneRevision, SurfaceReject, SurfaceRejectCode};

    fn discriminant_of<T: Serialize>(value: &T) -> u32 {
        let bytes = bincode::serialize(value).expect("serialize");
        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    }

    #[test]
    fn plugin_request_v14_to_v16_discriminants_are_preserved() {
        assert_eq!(
            discriminant_of(&PluginRequest::ShowDialog(crate::dialog::DialogDef::new(
                "T"
            ))),
            50
        );
        assert_eq!(
            discriminant_of(&PluginRequest::RegisterPanel(crate::dialog::PanelDef::new(
                "id", "T"
            ))),
            51
        );
        assert_eq!(
            discriminant_of(&PluginRequest::UpdatePanel {
                panel_id: "id".into(),
                values: Default::default(),
            }),
            52
        );
        assert_eq!(
            discriminant_of(&PluginRequest::TogglePanel {
                panel_id: "id".into(),
                show: None,
            }),
            53
        );
        assert_eq!(
            discriminant_of(&PluginRequest::BeginUndoGroup {
                label: "group".into(),
            }),
            54
        );
        assert_eq!(discriminant_of(&PluginRequest::EndUndoGroup), 55);
        assert_eq!(
            discriminant_of(&PluginRequest::QueryEntities { query: "{}".into() }),
            56
        );
        assert_eq!(
            discriminant_of(&PluginRequest::RegisterQuadPanels { panels: vec![] }),
            57
        );
        assert_eq!(
            discriminant_of(&PluginRequest::UnregisterQuadPanels { panel_ids: vec![] }),
            58
        );
        assert_eq!(
            discriminant_of(&HostRequest::GetModalDialog { command_id: 1 }),
            14
        );
        assert_eq!(
            discriminant_of(&HostRequest::DialogAction {
                command_id: 1,
                event: crate::dialog::DialogEvent {
                    control_id: String::new(),
                    action: String::new(),
                    value: None,
                    current_values: Default::default(),
                },
            }),
            15
        );
        assert_eq!(
            discriminant_of(&HostRequest::UndoStep { command_id: 1 }),
            16
        );
        assert_eq!(discriminant(&HostResponse::UndoStep(None)), 11);
        assert_eq!(
            discriminant_of(&HostRequest::GetInputKind { command_id: 1 }),
            19
        );
        assert_eq!(
            discriminant_of(&HostResponse::InputKind(InteractiveInputKind::SingleToken)),
            14
        );
        assert_eq!(
            discriminant_of(&InteractiveEvent::TextInput(String::new())),
            6
        );
        // v50 appends the number step after the three earlier input kinds.
        assert_eq!(discriminant(&InteractiveInputKind::FreeText), 2);
        assert_eq!(
            discriminant(&InteractiveInputKind::Number(crate::host::NumberKind::Real)),
            3
        );
        // v105 appends the point step that also takes text.
        assert_eq!(
            discriminant(&InteractiveInputKind::PointOrText { number: None }),
            4
        );
    }

    #[test]
    fn drafting_base_request_and_answer_append_without_shifting() {
        assert_eq!(
            discriminant_of(&HostRequest::GetDraftingBase { command_id: 1 }),
            27
        );
        assert_eq!(
            discriminant_of(&HostResponse::DraftingBase(Some([1.0, 2.0, 0.0]))),
            18
        );
    }

    fn discriminant<T: serde::Serialize>(value: &T) -> u32 {
        let bytes = bincode::serialize(value).expect("serialize IPC variant");
        u32::from_le_bytes(bytes[..4].try_into().expect("bincode enum discriminant"))
    }

    #[test]
    fn panel_snapshot_variants_append_without_shifting_discriminants() {
        let request = PluginRequest::PanelSnapshot {
            panel_id: "alignment".to_owned(),
        };
        let response = PluginResponse::PanelSnapshot(Err("unsupported".to_owned()));

        assert_eq!(discriminant(&PluginRequest::PushInfo(String::new())), 0);
        assert_eq!(
            discriminant(&PluginRequest::ValidateParametricChain {
                chain: crate::host::ParametricChain {
                    plane: crate::host::ParametricPlane::Plan,
                    segments: Vec::new(),
                    layer: String::new(),
                },
                tolerance: 1e-3,
            }),
            59
        );
        assert_eq!(discriminant(&request), 60);
        assert_eq!(discriminant(&PluginResponse::Ok), 0);
        assert_eq!(
            discriminant(&PluginResponse::ValidateParametricChainResult(Ok(()))),
            45
        );
        assert_eq!(discriminant(&response), 46);

        let bytes = bincode::serialize(&request).expect("serialize panel snapshot request");
        match bincode::deserialize::<PluginRequest>(&bytes).expect("deserialize request") {
            PluginRequest::PanelSnapshot { panel_id } => assert_eq!(panel_id, "alignment"),
            other => panic!("unexpected: {other:?}"),
        }
        let bytes = bincode::serialize(&response).expect("serialize panel snapshot response");
        match bincode::deserialize::<PluginResponse>(&bytes).expect("deserialize response") {
            PluginResponse::PanelSnapshot(Err(error)) => assert_eq!(error, "unsupported"),
            other => panic!("unexpected: {other:?}"),
        }
    }

    /// The v29 panel-surface tail is pinned: the scene publish is the last
    /// request variant (after `RemoveGeoLocation` 62), the typed answer is
    /// the last response variant (after `GeoLocationRemoved` 48), and the
    /// surface envelope starts at `Scene` = 0. The widget-surface stage
    /// appends its kind; these never renumber. A v28 runner cannot decode
    /// tag 63, so a plugin that sends it declares v29 (see manifest).
    #[test]
    fn panel_surface_publish_v29_wire_tail_is_pinned() {
        let scene = PanelScene {
            revision: SceneRevision(4),
            elements: Vec::new(),
        };
        assert_eq!(discriminant_of(&PluginRequest::RemoveGeoLocation), 62);
        assert_eq!(
            discriminant_of(&PluginRequest::PanelSurfacePublish {
                panel_id: "graph".into(),
                surface: PanelSurface::Scene(scene.clone()),
            }),
            63
        );
        assert_eq!(discriminant_of(&PanelSurface::Scene(scene.clone())), 0);
        assert_eq!(
            discriminant_of(&PluginResponse::GeoLocationRemoved(Ok(true))),
            48
        );
        assert_eq!(
            discriminant_of(&PluginResponse::PanelSurfacePublished(Ok(SceneRevision(9)))),
            49
        );

        let request = PluginRequest::PanelSurfacePublish {
            panel_id: "graph".into(),
            surface: PanelSurface::Scene(scene),
        };
        match bincode::deserialize::<PluginRequest>(
            &bincode::serialize(&request).expect("serialize request"),
        )
        .expect("deserialize request")
        {
            PluginRequest::PanelSurfacePublish { panel_id, surface } => {
                assert_eq!(panel_id, "graph");
                assert!(matches!(surface, PanelSurface::Scene(_)));
            }
            other => panic!("unexpected: {other:?}"),
        }
        let reject = PluginResponse::PanelSurfacePublished(Err(SurfaceReject {
            code: SurfaceRejectCode::NonMonotonicRevision,
            current_revision: Some(SceneRevision(3)),
        }));
        match bincode::deserialize::<PluginResponse>(
            &bincode::serialize(&reject).expect("serialize response"),
        )
        .expect("deserialize response")
        {
            PluginResponse::PanelSurfacePublished(Err(SurfaceReject {
                code,
                current_revision,
            })) => {
                assert_eq!(code, SurfaceRejectCode::NonMonotonicRevision);
                assert_eq!(current_revision, Some(SceneRevision(3)));
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    /// The v29 patch tail is pinned: the patch request is variant 64
    /// (right after the publish 63) and its typed result is response
    /// variant 50 (right after the publish answer 49). Appends only.
    #[test]
    fn panel_surface_patch_v29_wire_tail_is_pinned() {
        let patch = crate::scene::ScenePatch {
            base_revision: SceneRevision(4),
            ops: vec![crate::scene::SceneOp::Remove {
                id: crate::scene::StableId(7),
            }],
        };
        assert_eq!(
            discriminant_of(&PluginRequest::PanelSurfacePatch {
                panel_id: "graph".into(),
                patch: patch.clone(),
            }),
            64
        );
        assert_eq!(
            discriminant_of(&PluginResponse::PanelSurfacePatchResult(Ok(SceneRevision(
                5
            )))),
            50
        );
        match bincode::deserialize::<PluginRequest>(
            &bincode::serialize(&PluginRequest::PanelSurfacePatch {
                panel_id: "graph".into(),
                patch,
            })
            .expect("serialize patch request"),
        )
        .expect("deserialize patch request")
        {
            PluginRequest::PanelSurfacePatch { panel_id, patch } => {
                assert_eq!(panel_id, "graph");
                assert_eq!(patch.base_revision, SceneRevision(4));
                assert!(matches!(
                    patch.ops.as_slice(),
                    [crate::scene::SceneOp::Remove { id }] if *id == crate::scene::StableId(7)
                ));
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    /// The S05 widget tier is pinned: the surface envelope grows
    /// `Widgets` = 1 (after `Scene` = 0), the page install is request
    /// variant 65 (right after the patch 64), and the typed page/widget
    /// answers are response variants 51 and 52. Appends only.
    #[test]
    fn panel_widget_s05_wire_tails_are_pinned() {
        let surface = crate::widget::WidgetSurface::new(crate::widget::WidgetRevision(1));
        assert_eq!(
            discriminant_of(&PanelSurface::Scene(crate::scene::PanelScene {
                revision: SceneRevision(1),
                elements: Vec::new(),
            })),
            0
        );
        assert_eq!(discriminant_of(&PanelSurface::Widgets(surface.clone())), 1);
        assert_eq!(
            discriminant_of(&PluginRequest::PanelSurfacePage {
                panel_id: "acme:tree".into(),
                page: crate::widget::WidgetPage {
                    base_revision: crate::widget::WidgetRevision(1),
                    parent: None,
                    after: None,
                    rows: Vec::new(),
                    next: None,
                },
            }),
            65
        );
        assert_eq!(
            discriminant_of(&PluginResponse::PanelSurfacePageResult(Ok(
                crate::widget::WidgetRevision(2)
            ))),
            51
        );
        assert_eq!(
            discriminant_of(&PluginResponse::PanelWidgetPublished(Ok(
                crate::widget::WidgetRevision(1)
            ))),
            52
        );
    }

    /// API v47 declarations append at the wire tails of the host-to-plugin
    /// frames without shifting earlier discriminants: request 22 and
    /// response 16.
    #[test]
    fn declarations_v47_wire_tails_are_pinned() {
        assert_eq!(discriminant_of(&HostRequest::GetDeclarations), 22);
        assert_eq!(
            discriminant_of(&HostRequest::GetRibbonTitle),
            21
        );
        assert_eq!(
            discriminant_of(&HostResponse::Declarations(None)),
            16
        );
        let frame = HostRequest::GetDeclarations;
        let bytes = bincode::serialize(&frame).expect("request encodes");
        let back: HostRequest = bincode::deserialize(&bytes).expect("request decodes");
        assert!(matches!(back, HostRequest::GetDeclarations));
        let answer = HostResponse::Declarations(Some("{\"record_schemas\":[]}".to_owned()));
        let bytes = bincode::serialize(&answer).expect("answer encodes");
        let back: HostResponse = bincode::deserialize(&bytes).expect("answer decodes");
        assert!(matches!(back, HostResponse::Declarations(Some(text)) if text == "{\"record_schemas\":[]}"));
    }

    /// The API v53 double-click request appends at the request wire tail.
    #[test]
    fn double_click_v53_wire_tail_is_pinned() {
        let frame = HostRequest::DoubleClick {
            tab_index: 1,
            handle: Handle::new(0x2B),
            point: [1.0, 2.0, 0.0],
        };
        assert_eq!(discriminant_of(&frame), 23);
        let bytes = bincode::serialize(&frame).expect("request encodes");
        let back: HostRequest = bincode::deserialize(&bytes).expect("request decodes");
        assert!(matches!(
            back,
            HostRequest::DoubleClick { tab_index: 1, handle, point: [1.0, 2.0, 0.0] }
                if handle == Handle::new(0x2B)
        ));
    }

    /// The API v53 context-menu request follows the double-click request.
    #[test]
    fn context_menu_v53_wire_tail_is_pinned() {
        let frame = HostRequest::ContextMenu {
            tab_index: 1,
            id: "edit".to_owned(),
            handles: vec![Handle::new(0x2B), Handle::new(0x2C)],
        };
        assert_eq!(discriminant_of(&frame), 24);
        let bytes = bincode::serialize(&frame).expect("request encodes");
        let back: HostRequest = bincode::deserialize(&bytes).expect("request decodes");
        assert!(matches!(
            back,
            HostRequest::ContextMenu { tab_index: 1, id, handles }
                if id == "edit" && handles == [Handle::new(0x2B), Handle::new(0x2C)]
        ));
    }

    /// The API v108 sheet setup requests append at the request wire tail, one
    /// past the v71 drafting base.
    #[test]
    fn sheet_setup_v108_wire_tail_is_pinned() {
        assert_eq!(
            discriminant_of(&HostRequest::GetDraftingBase { command_id: 1 }),
            27
        );
        let text = r#"{"paper":{"width":420.0,"height":297.0}}"#;
        let ask = HostRequest::SheetSetups {
            tab_index: 1,
            request: text.to_owned(),
        };
        assert_eq!(discriminant_of(&ask), 28);
        let bytes = bincode::serialize(&ask).expect("request encodes");
        assert!(matches!(
            bincode::deserialize(&bytes).expect("request decodes"),
            HostRequest::SheetSetups { tab_index: 1, request } if request == text
        ));
        let made = HostRequest::SheetsMade {
            tab_index: 2,
            request: text.to_owned(),
        };
        assert_eq!(discriminant_of(&made), 29);
        let bytes = bincode::serialize(&made).expect("request encodes");
        assert!(matches!(
            bincode::deserialize(&bytes).expect("request decodes"),
            HostRequest::SheetsMade { tab_index: 2, request } if request == text
        ));
    }

    /// API v47 host-operation frames append at the wire tail without shifting
    /// earlier discriminants: request 72 and response 59.
    #[test]
    fn op_frames_v47_wire_tails_are_pinned() {
        assert_eq!(
            discriminant_of(&PluginRequest::OpInvoke {
                request: Box::new(crate::ops::OpRequest::new(
                    0,
                    crate::ops::OP_CATALOG,
                    0,
                    String::new(),
                )),
            }),
            72
        );
        assert_eq!(
            discriminant_of(&PluginResponse::OpResult(Box::new(
                crate::ops::OpResponse {
                    request_id: 0,
                    results: Vec::new(),
                    undo_step: None,
                }
            ))),
            59
        );
    }

    /// API v51 appends the panel-values request at the wire tail of the
    /// plugin-to-host frames without shifting earlier discriminants: the new
    /// request is tag 75, one past the v48 command-name tags 73..=74, and
    /// the earlier tags (the v7 panel update, the v45 batch, the v47 op
    /// frame) are unchanged. A peer that predates the tag never fails on the
    /// tail: the notification fallback decodes an unknown discriminant as
    /// [`crate::host::HostNotification::Unknown`] and the peer ignores it.
    #[test]
    fn panel_values_v50_wire_tail_is_pinned() {
        // The earlier request tags are unchanged.
        assert_eq!(
            discriminant_of(&PluginRequest::UpdatePanel {
                panel_id: String::new(),
                values: Default::default(),
            }),
            52
        );
        assert_eq!(
            discriminant_of(&PluginRequest::UpdateEntities(Vec::new())),
            70
        );
        assert_eq!(
            discriminant_of(&PluginRequest::OpInvoke {
                request: Box::new(crate::ops::OpRequest::new(
                    0,
                    crate::ops::OP_CATALOG,
                    0,
                    String::new(),
                )),
            }),
            72
        );
        assert_eq!(
            discriminant_of(&PluginRequest::RegisterCommandName(String::new())),
            73
        );
        assert_eq!(
            discriminant_of(&PluginRequest::UnregisterCommandName(String::new())),
            74
        );
        // The appended request is the tail: one past the previous last
        // variant, so it carries the next free tag.
        assert_eq!(
            discriminant_of(&PluginRequest::UpdatePanelValues {
                panel_id: String::new(),
                values: crate::dialog::UpdatePanelValues::default(),
            }),
            75
        );
        // A peer built before tag 75 decodes an unknown tail tag through the
        // `Unknown` passthrough — the raw bytes ride along, nothing panics.
        let mut payload = vec![75u8];
        bincode::serialize_into(&mut payload, &"panel".to_string()).unwrap();
        let frame = HostToPluginV4::Notification(NotificationEnvelope {
            command_id: Some(1),
            payload: crate::host::HostNotification::Unknown(payload.clone()),
        });
        let bytes = bincode::serialize(&frame).expect("the frame encodes");
        match bincode::deserialize::<HostToPluginV4>(&bytes) {
            Ok(HostToPluginV4::Notification(envelope)) => match envelope.payload {
                crate::host::HostNotification::Unknown(raw) => {
                    assert_eq!(raw, payload);
                }
                other => panic!("the unknown tail decodes as Unknown, got {other:?}"),
            },
            other => panic!("unexpected: {other:?}"),
        }
    }

    /// API v45 batched entity writes append at the wire tail without shifting
    /// earlier discriminants: requests 70..=71 and response 58.
    #[test]
    fn batch_entity_writes_v45_wire_tails_are_pinned() {
        assert_eq!(
            discriminant_of(&PluginRequest::UpdateEntities(Vec::new())),
            70
        );
        assert_eq!(
            discriminant_of(&PluginRequest::RemoveEntities {
                handles: Vec::new(),
            }),
            71
        );
        assert_eq!(discriminant_of(&PluginResponse::Bools(vec![true, false])), 58);
    }

    /// API v52 (stage S09) appends the reference pick at the tail of
    /// `InteractiveEvent` (tag 7, one past the v27 text input) without
    /// shifting any earlier event, and the legacy object pick keeps its
    /// exact payload bytes.
    #[test]
    fn object_pick_ref_v52_wire_tail_is_pinned() {
        assert_eq!(
            discriminant_of(&InteractiveEvent::ObjectPick {
                handle: Handle::from(0x2A),
                pt: [1.0, 2.0, 0.0],
            }),
            2
        );
        assert_eq!(
            discriminant_of(&InteractiveEvent::DialogResponse(
                crate::dialog::DialogResponse::Cancelled
            )),
            5
        );
        assert_eq!(
            discriminant_of(&InteractiveEvent::TextInput(String::new())),
            6
        );
        let pick = crate::host::ObjectPickRef {
            handle: Handle::from(0x2A),
            pt: [1.0, 2.0, 0.0],
            kind: "alignment".to_owned(),
            element: Some(1),
        };
        assert_eq!(discriminant_of(&InteractiveEvent::ObjectPickRef(pick.clone())), 7);

        // The reference pick round-trips byte for byte.
        let bytes =
            bincode::serialize(&InteractiveEvent::ObjectPickRef(pick.clone())).expect("encodes");
        match bincode::deserialize::<InteractiveEvent>(&bytes).expect("decodes") {
            InteractiveEvent::ObjectPickRef(back) => assert_eq!(back, pick),
            other => panic!("unexpected: {other:?}"),
        }

        // A v51 host's bytes of the legacy pick decode unchanged: the legacy
        // stream is byte-identical.
        let legacy = InteractiveEvent::ObjectPick {
            handle: Handle::from(0x2A),
            pt: [1.0, 2.0, 0.0],
        };
        let bytes = bincode::serialize(&legacy).expect("encodes");
        match bincode::deserialize::<InteractiveEvent>(&bytes).expect("decodes") {
            InteractiveEvent::ObjectPick { handle, pt } => {
                assert_eq!(handle, Handle::from(0x2A));
                assert_eq!(pt, [1.0, 2.0, 0.0]);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }
}
