//! What a command's step asks of the host besides the flow of the command
//! itself: the edits it makes to the drawing (`DocumentEdit`) and what it
//! needs from the application around it (`HostRequest`). `CmdResult` carries
//! one of them as `CmdResult::Edit` or `CmdResult::Request`.

use super::*;

/// The points a block action can take: the kind of the action, the choice in
/// force, and each point's object, index and name.
pub type PointChoices = (
    crate::scene::block_actions::Kind,
    i32,
    Vec<(document::Handle, i32, String)>,
);

/// What a step needs from the application around the drawing: a dialog, an
/// editor, a file read, the view, the clipboard.
#[allow(dead_code)]
pub enum HostRequest {
    SetBlockActionBars {
        document: u64,
        definition: document::Handle,
        mode: requests::ActionBarMode,
        parameters: Vec<document::Handle>,
    },
    /// The chosen Lookup parameter's property table should open for editing.
    OpenBlockLookupTable {
        document: u64,
        definition: document::Handle,
        name: String,
    },
    /// Return the suspended filter after a read-only sample pick or cancellation.
    QSelectSample {
        state: Box<crate::filter::QSelectState>,
        tab_id: u64,
        handle: Option<document::Handle>,
    },
    /// FILTER's From object pick ended: the dialog, and the object picked.
    FilterSample {
        state: Box<crate::filter::dialog_state::FilterDialogState>,
        tab_id: u64,
        handle: Option<document::Handle>,
    },
    /// A QuickCalc pick finished: the point, distance or angle it measured,
    /// for the pallet's input.
    QuickCalcPick(crate::calc::Value),
    /// HATCH's Inherit Properties picked an object: the panel takes its
    /// settings when it is a hatch.
    HatchInherit(document::Handle),
    /// The Table Style window's starting-table pick ended: the picked
    /// object, or none when the pick was left with Enter or Esc.
    TableTemplatePick(Option<document::Handle>),
    /// MultiPlot's sample-frame pick ended: the picked entity handle, or none
    /// when cancelled with Enter or Esc.
    MultiPlotFramePick(Option<document::Handle>),
    /// MultiPlot's manual window pick ended: the two picked corners, or none
    /// when cancelled with Enter or Esc.
    MultiPlotWindowPick(Option<(glam::DVec3, glam::DVec3)>),
    /// A selection dragged with the right button was dropped: the menu of
    /// what to do with it (move, copy, paste as a block) opens at the cursor.
    DropMenu {
        handles: Vec<document::Handle>,
        base: glam::DVec3,
        dest: glam::DVec3,
    },
    /// Persist the quick-dimension extension-origin priority while keeping the
    /// active command at its current prompt (0 = endpoints, 1 = intersections).
    SetQuickDimensionSnapPriority(u8),
    /// Store selected entities in the shared clipboard; command stays active.
    CopyToClipboard {
        handles: Vec<document::Handle>,
        base: glam::DVec3,
    },
    /// Show the Hatch panel for the running HATCH / GRADIENT (even with
    /// HPDLGMODE 0); the command keeps its prompt.
    ShowHatchPanel,
    /// A picked point or selection gave no closed boundary: the boundary
    /// warning window (or, once turned off, the message), then the prompt.
    /// The text is what the search printed first (empty when nothing).
    HatchBoundaryMissed(String),
    /// Repair the gap of [`HatchPanel::hatch_gap_to_close`] in the drawing;
    /// the command goes on with the changed objects.
    ///
    /// [`HatchPanel::hatch_gap_to_close`]: crate::command::HatchPanel::hatch_gap_to_close
    HatchCloseGap,
    /// Take the last such repair, which changed these objects, back again;
    /// the command goes on.
    HatchReopenGap(Vec<document::Handle>),
    /// Open the PDF Import Settings dialog; the command keeps its prompt.
    OpenPdfImportSettings,
    /// Ask for the password of an encrypted PDF typed at a file prompt; the
    /// command keeps its prompt and gets `input` again once the file is
    /// unlocked.
    PdfPassword {
        path: String,
        input: String,
        stage: crate::scene::model::pdf_password::Stage,
        /// A password supplied earlier opened the document but not its
        /// restrictions.
        remembered: bool,
        /// Attaching: document access is enough and cancelling prints that
        /// the file is encrypted. Importing needs owner access and asks
        /// again silently.
        attach: bool,
    },
    /// Read a point cloud file off the UI thread and ask for the next
    /// point: the command continues. If no scan can be read, the host ends
    /// the command with the reference's two lines when the read ends. The
    /// command gets the cloud through the sender.
    ReadPointCloud(std::path::PathBuf, crate::scene::model::point_cloud::CloudSender),
    /// Read the PDF file named at the -PDFIMPORT file name prompt off the
    /// UI thread; the command waits, and the host gives it the read with
    /// `on_pdf_import_read` when it ends.
    ReadPdfForImport(String),
    /// Read the DGN file named at the -DGNIMPORT file name prompt off the
    /// UI thread; the command waits, and the host gives it the read with
    /// `on_dgn_import_read` when it ends.
    ReadDgnForImport(String),
    /// Resolves the first 2Points pick of a Horizontal or Vertical constraint
    /// against the live document so a miss is reported at once, before the
    /// second point is asked for.
    CheckHorizontalPoint {
        kind: crate::scene::parametric_constraints::ConstraintKind,
        pick: CoincidentPick,
    },
    /// Resolves a constraint-point pick against the live document and hands
    /// it back through `CadCommand::accept_constraint_point`; a miss reports
    /// `No valid constraint point found.` and asks again.
    CheckConstraintPoint(CoincidentPick),
    /// Opens the Text to MText Settings dialog from TXT2MTXT's selection
    /// prompt; the command keeps its prompt.
    OpenTxt2MtxtSettings,
    /// Opens the Property Settings window from MATCHPROP's destination
    /// prompt, showing this source object's values; the command keeps its
    /// prompt.
    OpenMatchPropSettings(document::Handle),
    /// Opens the Auto Constrain settings dialog from the selection prompt.
    OpenAutoConstrainSettings,
    /// End the command and begin in-place editing of the table cell under
    /// `point` on table `handle` (TABLEDIT). The host resolves the cell —
    /// it owns the document needed for the table-style lookup — honors
    /// content locks, and launches the cell editor, re-prompting the
    /// command when the pick misses a cell.
    EditTableCell {
        handle: document::Handle,
        point: glam::DVec3,
    },
    /// Set the view's twist about its line of sight (radians,
    /// counter-clockwise); the command stays active.
    TwistView(f64),
    /// Zoom the model-space camera to fit the given corner points; end command.
    ZoomToWindow {
        p1: glam::DVec3,
        p2: glam::DVec3,
    },
    /// Zoom to the given corner points; the command stays active.
    Show {
        p1: glam::DVec3,
        p2: glam::DVec3,
    },
    /// Temporarily switch between paper and Model while MVIEW defines a new
    /// model-space window, keeping the command active.
    MviewSwitchLayout(String),
    /// Cancel MVIEW's temporary Model-space step and return to its layout.
    MviewCancelToLayout(String),
    /// Open `layout` and place the model area `view` on it (MVIEW started in
    /// model space).
    MviewPlaceOnLayout {
        layout: String,
        view: Box<document::tables::View>,
    },
    /// End that placement and return to model space. `first_open`: the layout
    /// opened for the first time and still lacks the viewport it gets then.
    MviewBackToModel { first_open: bool },
    /// Split a plan over the layouts of a set (PLANSHEETS).
    PlanSheets(Box<super::requests::PlanSheetsRequest>),
    /// Quick-print the bounding box of the given selected entities to a PDF.
    QuickPrint(Vec<document::Handle>),
    /// Open the in-place editor (plain box or rich MText editor, per type) for
    /// a text-bearing entity picked by a command such as DDEDIT.
    EditTextEntity {
        handle: document::Handle,
    },
    /// Open the in-place MText editor (formatting toolbar + multi-line text
    /// area with live viewport preview). `handle` is `Some` when editing an
    /// existing MText, `None` when creating a new one at `pos`.
    OpenMTextEditor {
        pos: glam::DVec3,
        handle: Option<document::Handle>,
        initial: String,
        height: f64,
        /// Optional entity defaults collected by the interactive MTEXT
        /// command (boundary, rotation, attachment, spacing and columns).
        /// Existing-entity edits leave this as `None` and load the document
        /// entity instead.
        template: Option<Box<document::MText>>,
        /// The text is complete (-MTEXT): save it at once, without showing
        /// the editor.
        commit: bool,
    },
    /// Collect rich text without creating an MText entity.
    SuspendForMTextInput {
        pos: glam::DVec3,
        initial: String,
        height: f64,
    },
    /// Collect a new dimension's text the same way, at the height the current
    /// dimension style draws it.
    SuspendForDimensionText { pos: glam::DVec3, initial: String },
    /// Open the in-place single-line TEXT editor (a plain text-entry box, no
    /// formatting toolbar). `handle` is `Some` when editing an existing Text,
    /// `None` when creating a new one at `pos`.
    OpenTextEditor {
        pos: glam::DVec3,
        handle: Option<document::Handle>,
        initial: String,
        height: f64,
    },
    /// Suspend the active TEXT command while the in-place editor collects one
    /// independent line. The prepared entity carries the chosen style,
    /// justification, rotation and two-point geometry. When the editor closes,
    /// the command resumes so another line can be placed directly below it.
    SuspendForTextInput {
        pos: glam::DVec3,
        entity: document::entities::Text,
    },
    /// STRETCH crossing-window selection. The command can accumulate several
    /// independent crossing windows before Enter ends the selection stage.
    StretchWindow {
        /// Everything needed to resolve and highlight the current stretch set.
        state: StretchSelectionState,
        /// Deferred action: a Shift+window subtraction or a new selection.
        action: Option<StretchAction>,
    },
    /// Resolve a profile, bounded area, or solid face for PRESSPULL.
    PresspullPick {
        handle: Option<document::Handle>,
        point: glam::DVec3,
        offset: bool,
        multiple: bool,
    },
    /// INSERT landed on a block that has AttributeDefinitions.
    /// The host should look up the attdefs for `block_name` from the document
    /// and call `attreq_set_attdefs()` on the command, then loop on text input.
    AttreqNeeded {
        block_name: String,
    },
    /// Suspends command execution, moves it to suspended_cmd, and opens the text editor for the given handle.
    SuspendForTextEdit {
        handle: document::Handle,
    },
    /// SPACETRANS converted a length: the command ends, and the one it ran
    /// inside takes the length as its answer.
    ReturnLength(f64),
    /// Sets the TEXTEDITMODE system variable and ends the command.
    SetTexteditMode(bool),
}

/// What FOLLOWLINE asks for. A source is the object picked and where: a line,
/// or the block reference that shows it.
pub enum FollowLineEdit {
    Create {
        distance: f64,
        source: (document::Handle, glam::DVec3),
        side: glam::DVec3,
    },
    Rebind {
        line: document::Handle,
        source: (document::Handle, glam::DVec3),
    },
    Detach(document::Handle),
}

/// The layer an edit moves objects to: that of an object, or a named one.
pub enum LayerSource {
    Object(document::Handle),
    Name(String),
}

/// What VPLAYER does with layers in the chosen viewports.
#[derive(Clone)]
pub enum VpLayerAction {
    Freeze,
    Thaw,
    /// Back to the setting the layer has for new viewports.
    Reset,
    Override(VpOverrideChannel, String),
}

/// An edit a step makes to the drawing: committing, replacing or
/// transforming objects, constraints, block authoring, solids.
#[allow(dead_code)]
pub enum DocumentEdit {
    AssociateBlockAction {
        document: u64,
        definition: document::Handle,
        action: document::Handle,
        expected: Box<document::objects::ObjectType>,
        parameter: document::Handle,
        key_point: Option<crate::scene::block_actions::XyKeyPoint>,
    },
    EditBlockActionSet {
        document: u64,
        definition: document::Handle,
        action: document::Handle,
        expected: Box<document::objects::ObjectType>,
        point_choices: Option<PointChoices>,
        targets: Vec<document::Handle>,
        frame: Option<Vec<glam::DVec3>>,
        rotate_only: Option<Vec<document::Handle>>,
    },
    SetBlockParameterGrips {
        document: u64,
        definition: document::Handle,
        parameter: document::Handle,
        expected: Vec<(document::Handle, document::objects::ObjectType)>,
        count: Option<usize>,
    },
    EditBlockAuthoring {
        document: u64,
        definition: document::Handle,
        handle: document::Handle,
        part: crate::scene::block_authoring::edit::Part,
        position: glam::DVec3,
    },
    PlaceBlockAction {
        document: u64,
        definition: document::Handle,
        kind: crate::scene::block_actions::Kind,
        parameter: document::Handle,
        xy_key_point: Option<crate::scene::block_actions::XyKeyPoint>,
        point_choices: Option<PointChoices>,
        targets: Vec<document::Handle>,
        location: glam::DVec3,
        frame: Option<Vec<glam::DVec3>>,
        array_offsets: Option<(f64, f64)>,
        displacement_overrides: Option<(f64, f64)>,
        rotate_only: Vec<document::Handle>,
    },
    SetBlockConstruction {
        document: u64,
        definition: document::Handle,
        handles: Vec<document::Handle>,
        operation: requests::ConstructionOperation,
    },
    AlignBlockReference {
        document: u64,
        alignment: Box<crate::scene::block_alignment::Alignment>,
        cursor: glam::DVec3,
        context: Option<crate::snap::PointPickContext>,
        flipped: bool,
    },
    EvaluateBlockParameter {
        /// Native runtime grip identity, retained for commit-time eligibility checks.
        grip: Option<usize>,
        insert: Option<document::Handle>,
        document: u64,
        definition: document::Handle,
        parameter: document::Handle,
        value: crate::scene::block_actions::Value,
    },
    /// Place or relocate a Basepoint, or place a Lookup parameter. A Lookup
    /// takes its grip count, where `None` keeps the default one grip.
    PlaceBlockSingleParameter {
        document_id: u64,
        definition: document::Handle,
        kind: requests::SingleParameterKind,
        location: glam::DVec3,
        grips: Option<usize>,
        /// Answers given to the placement prompt's options; a missing answer
        /// keeps the parameter's own default.
        options: requests::SingleParameterOptions,
    },
    /// Place a native Rotation, Alignment or Flip parameter. Rotation takes a
    /// label location, which becomes the label's distance from the arc.
    PlaceBlockOrientationParameter {
        document_id: u64,
        definition: document::Handle,
        kind: crate::scene::block_orientation_parameter::Kind,
        perpendicular: bool,
        base: glam::DVec3,
        end: glam::DVec3,
        reference: glam::DVec3,
        label_offset: Option<f64>,
        grips: Option<usize>,
        /// Answers given to the base-point prompt's options; a missing answer
        /// keeps the parameter's own default.
        options: requests::OrientationParameterOptions,
    },
    /// Place a native two-point parameter: Linear and Polar take a base, end and
    /// label pick; Linear and XY take their grip count before they are placed.
    PlaceBlockDistanceParameter {
        document_id: u64,
        definition: document::Handle,
        kind: crate::scene::block_distance_parameter::Kind,
        base: glam::DVec3,
        end: glam::DVec3,
        label: glam::DVec3,
        /// Grips chosen at authoring time for the kinds that ask, when asked.
        grips: Option<usize>,
        /// Answers given to the base-point prompt's options; a missing answer
        /// keeps the parameter's own default.
        options: requests::DistanceParameterOptions,
    },
    /// Place a native Point parameter after both authoring picks complete.
    PlaceBlockPointParameter {
        document_id: u64,
        definition: document::Handle,
        location: glam::DVec3,
        label: glam::DVec3,
        /// Answers given to the placement prompt's options; a missing answer
        /// keeps the parameter's own default.
        options: requests::PointParameterOptions,
    },
    /// Place the visibility parameter in the definition that requested it.
    PlaceBlockVisibilityParameter {
        document_id: u64,
        definition: document::Handle,
        location: glam::DVec3,
    },
    /// Finish XLA with the layer or reference resolved at the pick.
    HideXrefLayer(String),
    UnloadReference(crate::io::xref_model::UnloadKey),
    /// Turn a layer off (or back on) and keep the command for its next pick.
    SetLayerOn {
        layer: String,
        on: bool,
    },
    /// Write a COGO point as the point creation commands do (`None`
    /// elevation: the point has none) and keep the command running.
    AddCogoPoint {
        position: glam::DVec3,
        description: Option<String>,
        elevation: Option<f64>,
        /// Echo the point's northing and easting (the manual commands do).
        echo: bool,
        /// A line shown before the command's next prompt.
        then: Option<String>,
    },
    /// Write several COGO points at once (position, description,
    /// elevation), show `lines` first, then end the command (`done`) or
    /// keep it running.
    AddCogoPoints {
        points: Vec<(glam::DVec3, Option<String>, Option<f64>)>,
        lines: Vec<String>,
        done: bool,
    },
    /// Convert CAD Points: the POINT `handle` becomes a COGO point at `at`
    /// (its z the elevation) with `description`; with no `more` points the
    /// selection is asked again.
    ConvertCadPoint {
        handle: document::Handle,
        at: glam::DVec3,
        description: Option<String>,
        more: bool,
    },
    /// Commit a document entity to the document; keep the command active.
    CommitEntity(document::EntityType),
    /// Commit several document entities in one undo step; keep the command active.
    CommitEntities(Vec<document::EntityType>),
    /// Commit several entities in one undo step and end the command.
    CommitEntitiesAndExit(Vec<document::EntityType>),
    /// `CommitEntitiesAndExit`, then print the message.
    CommitEntitiesAndReport(Vec<document::EntityType>, String),
    /// Commit a document entity to the document and end the command.
    CommitAndExit(document::EntityType),
    /// `CommitAndExit`, then print the message.
    CommitAndReport(document::EntityType, String),
    /// Commit a dimension using the drawing's association mode.
    CommitDimension {
        entity: document::EntityType,
        association: DimensionAssociationInput,
        /// Retain the source dimension's layer and style instead of replacing
        /// them with the current creation defaults (DIMCONTINUEMODE=1).
        preserve_base_style: bool,
        /// Keep collecting points after the dimension is committed.
        continue_command: bool,
    },
    /// Commit several dimensions with independent association sources in one
    /// undo step, then end the command.
    CommitDimensionsAndExit(Vec<(document::EntityType, DimensionAssociationInput)>),
    /// MLEADERALIGN: line the multileaders up with `reference` the way
    /// `mode` says. `from` / `to` are the direction point (twice) or the
    /// Distribute span's two points.
    AlignMLeaders {
        handles: Vec<document::Handle>,
        reference: Option<document::Handle>,
        mode: requests::MLeaderAlignMode,
        spacing: f64,
        from: glam::DVec3,
        to: glam::DVec3,
    },
    /// MLEADERCOLLECT: lay the block multileaders out at `point`, one leader
    /// left for the collection.
    CollectMLeaders {
        handles: Vec<document::Handle>,
        point: glam::DVec3,
        layout: requests::MLeaderCollectLayout,
    },
    /// Commit a Model-tab 3D solid: the document entity (for selection /
    /// persistence) plus its B-rep (cached for boolean ops + shaded
    /// rendering). Ends the command.
    CommitSolid {
        entity: document::EntityType,
        solid: Box<ocs_solid::model::Brep>,
        history: document::objects::SolidHistoryOperation,
        erase_source: Option<document::Handle>,
    },
    /// Commit a document entity, end the command, and open the in-place text
    /// editor on it (used by MLEADER to type the annotation after placement).
    CommitAndEditText(document::EntityType),
    /// Commit several entities, end the command, and open the in-place text
    /// editor on the one at `edit_index` (used by LEADER to place the leader
    /// line plus an empty MText annotation, then type into the MText).
    CommitManyAndEditText {
        entities: Vec<document::EntityType>,
        edit_index: usize,
        open_editor: bool,
    },
    /// Create a block definition from existing entities and insert one reference.
    CreateBlock {
        handles: Vec<document::Handle>,
        name: String,
        base: glam::DVec3,
    },
    /// Create a block definition with full dialog options (Retain/Convert/Delete, units, annotative, etc.).
    CreateBlockWithOptions {
        options: Box<crate::scene::CreateBlockOptions>,
    },
    /// Apply a transform to selected entities and end the command.
    TransformSelected(Vec<document::Handle>, crate::entities::transform::EntityTransform),
    /// Apply a transform to selected entities; the command stays active for
    /// its next step (MOCORO).
    TransformSelectedContinue(
        Vec<document::Handle>,
        crate::entities::transform::EntityTransform,
    ),
    /// Copy selected entities with a transform; command stays active for more copies.
    CopySelected(Vec<document::Handle>, crate::entities::transform::EntityTransform),
    /// Copy selected entities with a transform and end the command, so a
    /// one-shot Copy option (SCALE, ROTATE) behaves like the transform it
    /// replaces.
    CopySelectedAndExit(Vec<document::Handle>, crate::entities::transform::EntityTransform),
    /// Commit a hatch fill (stored in Scene::hatches, not the DXF document).
    CommitHatch(crate::scene::model::hatch_model::HatchModel),
    /// Commit a hatch with the selected hatch's entity colour and transparency.
    CommitStyledHatch {
        hatch: crate::scene::model::hatch_model::HatchModel,
        color: document::types::Color,
        transparency: document::types::Transparency,
    },
    /// Commit a hatch and retain each boundary ring as an entity.
    CommitHatchWithBoundaries {
        hatch: crate::scene::model::hatch_model::HatchModel,
        boundaries: Vec<document::EntityType>,
        entity_style: Option<(document::types::Color, document::types::Transparency)>,
    },
    /// Commit one hatch, print `message` and keep the command at its prompt
    /// (HATCH's drawn boundaries).
    CommitHatchContinue {
        hatch: crate::scene::model::hatch_model::HatchModel,
        entity_style: Option<(document::types::Color, document::types::Transparency)>,
        message: String,
    },
    /// Commit independently editable hatch entities for every selected region.
    CommitHatches {
        hatches: Vec<crate::scene::model::hatch_model::HatchModel>,
        entity_style: Option<(document::types::Color, document::types::Transparency)>,
    },
    /// Copy selected entities with multiple transforms (e.g. rectangular array); end command.
    BatchCopy(Vec<document::Handle>, Vec<crate::entities::transform::EntityTransform>),
    /// Turn the objects into an associative array; end command.
    AssocArray {
        handles: Vec<document::Handle>,
        spec: crate::scene::assoc_array::AssocArraySpec,
        /// The point the array's reference node is anchored to; `None` keeps
        /// the default (the source block's origin).
        base_point: Option<glam::DVec3>,
    },
    /// Erase `handle` and replace with new entities; command stays active.
    ReplaceEntity(document::Handle, Vec<document::EntityType>),
    /// XCLIP on block references; ends the command.
    XClip {
        inserts: Vec<document::Handle>,
        action: requests::XclipAction,
    },
    /// Import a page of a file (PDFIMPORT File); ends the command.
    PdfImportFile(requests::PdfFileImport),
    /// Attach a point cloud: the host creates or reuses its definition,
    /// commits the cloud in one undo step, then ends the command. The
    /// message is the last prompt's echo.
    AttachPointCloud {
        placement: requests::PointCloudPlacement,
        message: String,
    },
    /// Attach PDF pages: each page's underlay with its file (as stored) and
    /// page; the host creates or reuses the definitions and commits them all
    /// in one undo step, then ends the command.
    AttachPdfPages {
        kind: document::entities::UnderlayType,
        path: String,
        pages: Vec<(String, document::EntityType)>,
        /// Whether eligible pages may replace the authored manual transform.
        auto_place: bool,
    },
    /// Import the vector content of a PDF underlay (PDFIMPORT); ends the command.
    PdfImport(requests::PdfImportRequest),
    /// Update one entity in place, preserve its handle, and end the command.
    UpdateEntityAndFinish {
        handle: document::Handle,
        entity: document::EntityType,
    },
    /// `UpdateEntityAndFinish`, then print `message`.
    UpdateEntityAndReport {
        handle: document::Handle,
        entity: document::EntityType,
        message: String,
    },
    /// Replace / delete multiple entities and add new ones; command ends.
    /// Each pair: (handle_to_erase, replacement_entities) — empty vec = delete only.
    ReplaceMany(Vec<(document::Handle, Vec<document::EntityType>)>, Vec<document::EntityType>),
    /// Replace several entities as one undo step while keeping the command active.
    ReplaceManyContinue(Vec<(document::Handle, Vec<document::EntityType>)>),
    /// Add a persistent parametric constraint to the current scope's
    /// `ParametricConstraintSet` and trigger its
    /// first solve; end the command. Unlike `ReplaceMany`/`CommitEntity`,
    /// nothing here is geometry to add or replace directly — the host adds
    /// the constraint record, then re-solves through `Scene::bump_entities`'s
    /// existing chain (`refresh_parametric_constraints`) the same way any later
    /// edit to these entities will.
    AddParametricConstraint {
        kind: crate::scene::parametric_constraints::ConstraintKind,
        refs: Vec<crate::scene::parametric_constraints::ParametricRef>,
        /// The typed target for a dimensional kind (Distance/Angle/Radius) —
        /// a literal number, or a named-parameter reference recognized by
        /// `DistanceConstraintCommand`/`AngleConstraintCommand::
        /// on_text_input` when the typed token matches a known parameter
        /// name instead of parsing as a number); `None` for a purely
        /// geometric kind.
        driving_param: Option<crate::scene::named_parameters::DrivingValue>,
        /// Undo-history label, e.g. `"Horizontal constraint"`.
        label: &'static str,
    },
    /// Adds a Horizontal or Vertical relation (`kind`) against the UCS X or
    /// Y direction captured when the command starts. The direction is
    /// persisted with the constraint so later edits and save/reopen do not
    /// silently fall back to the world axis.
    AddHorizontalConstraint {
        kind: crate::scene::parametric_constraints::ConstraintKind,
        selection: HorizontalConstraintSelection,
        direction: document::types::Vector3,
        label: &'static str,
    },
    /// Adds an Equal relation from `first` to each of `others` (the second
    /// object, or a Multiple set). The host resizes every follower to the
    /// first object's length or radius before the relation holds it there.
    AddEqualConstraint {
        first: crate::scene::parametric_constraints::ParametricRef,
        others: Vec<crate::scene::parametric_constraints::ParametricRef>,
        /// A Multiple flow: the command stays for more picks; an empty
        /// `others` is its Enter and prints the summary line.
        multiple: bool,
        label: &'static str,
    },
    /// Adds a dimensional constraint between two constraint points together
    /// with the dynamic dimension that shows it and the parameter
    /// (`name` = `expression`) that drives it.
    AddDimensionalConstraint {
        kind: crate::scene::parametric_constraints::ConstraintKind,
        first: crate::scene::parametric_constraints::ParametricRef,
        second: crate::scene::parametric_constraints::ParametricRef,
        first_point: glam::DVec3,
        second_point: glam::DVec3,
        location: glam::DVec3,
        axis: glam::DVec3,
        /// Aligned's Point & line / 2Lines: the line the distance is
        /// measured perpendicular to.
        direction: Option<crate::scene::parametric_constraints::ParametricRef>,
        name: String,
        expression: String,
        /// The user named the parameter (`name=expression`); an existing
        /// name is then refused.
        renamed: bool,
        label: &'static str,
    },
    /// Adds a radius or diameter constraint with its dynamic radial
    /// dimension and the `radN`/`diaN` parameter that drives it.
    AddRadialConstraint {
        circle: crate::scene::parametric_constraints::ParametricRef,
        center: glam::DVec3,
        radius: f64,
        /// Where the dimension line was picked; its direction from the
        /// centre places the dimension.
        location: glam::DVec3,
        diameter: bool,
        name: String,
        expression: String,
        /// The user named the parameter (`name=expression`); an existing
        /// name is then refused.
        renamed: bool,
    },
    /// Adds an angular constraint with its dynamic angular dimension and
    /// the `angN` parameter that drives it. Two lines: `refs` =
    /// `[first_line, second_line]`, `points` = both lines' ends; three
    /// points: `refs` = `[first, vertex, second]`, `points` =
    /// `[vertex, first, second]`.
    AddAngularConstraint {
        refs: Vec<crate::scene::parametric_constraints::ParametricRef>,
        points: Vec<glam::DVec3>,
        location: glam::DVec3,
        /// Which of the four angles the dimension line location picked.
        sector: u8,
        name: String,
        expression: String,
        renamed: bool,
    },
    /// Aligned's 2Lines: makes `second_line` parallel to `first_line` (whose
    /// ends stay put), then hands the second line's solved ends back through
    /// `CadCommand::accept_parallel_line`.
    MakeParallel {
        first_line: crate::scene::parametric_constraints::ParametricRef,
        first_ends: [crate::scene::parametric_constraints::ParametricRef; 2],
        /// Where the first line was picked: the second line settles at the
        /// distance this point had from it.
        first_pick: glam::DVec3,
        second_line: crate::scene::parametric_constraints::ParametricRef,
        second_ends: [crate::scene::parametric_constraints::ParametricRef; 2],
    },
    /// Adds a point or object symmetry relation around a picked line. The
    /// first reference and axis remain fixed during initial placement.
    AddSymmetricConstraint {
        selection: SymmetricConstraintSelection,
        axis: crate::scene::parametric_constraints::ParametricRef,
        label: &'static str,
    },
    /// Adds an ordered perpendicular relation. The first picked direction and
    /// the second direction's start point stay fixed during the initial solve;
    /// those temporary anchors are not persisted as geometric constraints.
    AddPerpendicularConstraint {
        first: crate::scene::parametric_constraints::ParametricRef,
        second: crate::scene::parametric_constraints::ParametricRef,
        first_fixed: crate::scene::parametric_constraints::ParametricRef,
        second_start: crate::scene::parametric_constraints::ParametricRef,
        label: &'static str,
    },
    /// Adds an ordered tangent relation. The first picked reference stays
    /// fixed during the initial solve and the second keeps its intrinsic
    /// shape while it moves into tangency.
    AddTangentConstraint {
        first: crate::scene::parametric_constraints::ParametricRef,
        second: crate::scene::parametric_constraints::ParametricRef,
        label: &'static str,
    },
    /// Adds an ordered concentric relation. The first picked center remains
    /// fixed during the initial solve while the second curve moves rigidly.
    AddConcentricConstraint {
        first: crate::scene::parametric_constraints::ParametricRef,
        second: crate::scene::parametric_constraints::ParametricRef,
        label: &'static str,
    },
    /// Adds an ordered Coincident relation.  Point/point selections create a
    /// Coincident constraint; point/curve selections create the corresponding
    /// point-on-curve relation while retaining Coincident command semantics.
    AddCoincidentConstraint {
        first: CoincidentPick,
        second: CoincidentPick,
        /// Keep the first curve active and accept another point.
        multiple: bool,
        label: &'static str,
    },
    /// Apply only Coincident relations that already exist geometrically in
    /// the selected set.
    AddAutoCoincidentConstraints {
        handles: Vec<document::Handle>,
    },
    /// Add a persistent `CenterPoint`/`Midpoint`/`PointOnCurve` constraint
    /// (`crate::modules::parametric::point_on_entity`) between one
    /// picked point and `target`, a whole entity selected before the tool
    /// ran. Like `AddCoincidentConstraint`, the host resolves `point` via
    /// `parametric_constraints::nearest_parametric_point` (a `CadCommand` has no
    /// document access) and, for `CenterPoint` specifically, addresses
    /// `target` via its center marker rather than as a whole entity — see
    /// `ConstraintKind::CenterPoint`'s own doc comment for why it's the
    /// same solve as `Coincident`/`Concentric` under a different DWG-native
    /// class name.
    AddPointOnEntityConstraint {
        point: glam::DVec3,
        target: document::Handle,
        kind: crate::scene::parametric_constraints::ConstraintKind,
        label: &'static str,
    },
    /// Add a persistent `Fixed` constraint (`crate::modules::parametric::fixed`)
    /// at one picked constraint point (`whole_curve == false`, resolved by the
    /// host like `AddPointOnEntityConstraint`'s point) or on the whole curve /
    /// polyline segment under the pick (`whole_curve == true`).
    AddFixedConstraint(CoincidentPick),
    /// Add a persistent `EqualDistance` constraint
    /// (`crate::modules::parametric::equal_distance`): the distance
    /// between `points[0]`/`points[1]` equals the distance between
    /// `points[2]`/`points[3]`. The host resolves each point via
    /// `parametric_constraints::nearest_parametric_point`, same reasoning as
    /// `AddCoincidentConstraint`.
    AddEqualDistanceConstraint {
        points: [glam::DVec3; 4],
        label: &'static str,
    },
    /// Attach one smart centre mark to a newly selected circular source.
    ReassociateCenterMark {
        target: document::Handle,
        source: document::Handle,
        point: glam::DVec3,
    },
    /// Attach one smart centre line to two newly selected lines, each given
    /// with the point it was picked at.
    ReassociateCenterLine {
        target: document::Handle,
        first: (document::Handle, glam::DVec3),
        second: (document::Handle, glam::DVec3),
    },
    /// A line that follows another one at a fixed distance.
    FollowLine(FollowLineEdit),
    EditDimensionBreak {
        dimensions: Vec<document::Handle>,
        operation: DimensionBreakOperation,
    },
    EditDimensionJog {
        dimension: document::Handle,
        point: Option<glam::DVec3>,
    },
    /// DIMREASSOCIATE answered one prompt of `dimension`; `last` ends it.
    ReassociateDimension {
        dimension: document::Handle,
        target: crate::scene::dimension_assoc::ReassociateTarget,
        last: bool,
    },
    SpaceDimensions {
        base: document::Handle,
        others: Vec<document::Handle>,
        spacing: Option<f64>,
    },
    /// DIM's Distribute: `offset` steps the dimensions away from `base`;
    /// `None` spaces them evenly between the outermost two.
    DistributeDimensions {
        base: Option<document::Handle>,
        dimensions: Vec<document::Handle>,
        offset: Option<f64>,
    },
    /// An associative array arrow grip: set these parameters on the array
    /// referenced by `insert` and rebuild its items.
    EditAssocArray {
        insert: document::Handle,
        changes: Vec<(&'static str, f64)>,
    },
    /// Merge several layers in a single undo step; end command.
    MergeLayers {
        sources: Vec<String>,
        target: String,
    },
    /// Move `dest` entities to the layer `to`, or put copies
    /// of them there when `copy` is set and offer placement of those copies.
    MatchEntityLayer {
        dest: Vec<document::Handle>,
        to: LayerSource,
        copy: bool,
    },
    /// Delete these layers with every object on them; end command.
    DeleteLayers(Vec<String>),
    /// Freeze a layer in every viewport of the layouts but this one; the
    /// command stays active.
    IsolateLayerInViewport {
        layer: String,
        viewport: document::Handle,
    },
    /// One VPLAYER option on several viewports; the command stays active.
    VpLayers {
        viewports: Vec<document::Handle>,
        action: VpLayerAction,
        layers: Vec<String>,
    },
    /// List the layers frozen in a viewport; the command stays active.
    ListVpLayers(document::Handle),
    /// Translate the copies already owned by COPYTOLAYER's undo snapshot; end command.
    MoveLayerCopies(Vec<document::Handle>, glam::DVec3),
    /// Copy all visual properties (layer/color/linetype/lineweight) from `src` to `dest`; end command.
    MatchProperties {
        dest: Vec<document::Handle>,
        src: document::Handle,
    },
    /// Create a named group from the given entity handles; end command.
    CreateGroup {
        handles: Vec<document::Handle>,
        name: String,
    },
    /// Dissolve all groups that contain any of the given handles; end command.
    DeleteGroups {
        handles: Vec<document::Handle>,
    },
    /// Freeze or thaw layers by name in the given viewport; command stays active.
    VpLayerUpdate {
        vp_handle: document::Handle,
        freeze: Vec<String>,
        thaw: Vec<String>,
    },
    /// Give a layer a per-viewport property override; command stays active.
    VpLayerOverride {
        vp_handle: document::Handle,
        layer: String,
        channel: VpOverrideChannel,
        value: String,
    },
    /// Paste clipboard entities translated so their centroid lands at `base_pt`; end command.
    PasteClipboard {
        base_pt: glam::DVec3,
    },
    /// PASTESPEC's Link format: place the cells a copied range was copied
    /// from as a table linked to them, as DATALINK places one; end command.
    PlaceLinkedTable(crate::sys::clipboard_link::SourceLink),
    /// PASTESPEC's Image formats: place the picture read off the system
    /// clipboard inside the drawing as IMAGEEMBED places one (`embedded`),
    /// or as a file the drawing points at, as IMAGE does; end command.
    PlacePastedImage {
        image: crate::io::ole_embed::EmbeddedImage,
        embedded: bool,
    },
    /// Commit `entity`, then zoom to the given corner points; end command.
    CommitAndZoom {
        entity: document::EntityType,
        p1: glam::DVec3,
        p2: glam::DVec3,
    },
    /// Scale the given layout viewports to `factor` paper units per model
    /// unit; end command.
    ScaleViewports {
        handles: Vec<document::Handle>,
        factor: f64,
    },
    /// Explode this block reference and commit its pieces; end the command
    /// unless `keep_going` (repeated placement).
    CommitExplodedInsert {
        insert: document::EntityType,
        keep_going: bool,
    },
    /// Break `handle` at points `p1` and `p2`; replace with computed fragments.
    BreakEntity {
        handle: document::Handle,
        p1: glam::DVec3,
        p2: glam::DVec3,
    },
    /// Attempt to join the given entities into fewer merged entities.
    JoinEntities(Vec<document::Handle>),
    /// Join candidates into an explicitly selected source.
    JoinToSource {
        source: document::Handle,
        handles: Vec<document::Handle>,
    },
    /// Apply a polyline-edit operation to one entity; keep command active.
    PeditOp {
        handle: document::Handle,
        op: requests::PeditOp,
    },
    /// Place Point entities at N equal intervals along the entity.
    DivideEntity {
        handle: document::Handle,
        n: usize,
        marker: Option<CurveMarker>,
    },
    /// Place Point entities at `segment_length` intervals along the entity.
    MeasureEntity {
        handle: document::Handle,
        segment_length: f64,
        pick_point: glam::DVec3,
        marker: Option<CurveMarker>,
    },
    /// Extend/trim a Line or Arc by the given mode; end command.
    LengthenEntity {
        handle: document::Handle,
        pick_pt: glam::DVec3,
        mode: requests::LenMode,
    },
    /// Align selected entities: translate to dst1, rotate by angle_rad, optional scale.
    AlignSelected {
        handles: Vec<document::Handle>,
        src1: glam::DVec3,
        dst1: glam::DVec3,
        angle_rad: f64,
        scale: f64,
    },
    /// Set the plot window on the active layout's PlotSettings.
    SetPlotWindow {
        p1: glam::DVec3,
        p2: glam::DVec3,
    },
    /// Create a paper-space viewport. `preserve_view` keeps an explicitly
    /// selected/defined view instead of applying the normal model-extents fit.
    MviewCreate {
        viewport: Box<document::entities::Viewport>,
        preserve_view: bool,
    },
    /// Create a paper-space viewport at its own view and scale. `scale` names
    /// the scale when it is a listed one; `lock` locks the display.
    MviewPlace {
        viewport: Box<document::entities::Viewport>,
        scale: Option<String>,
        lock: bool,
    },
    /// Create a viewport clipped by either a new polygon boundary or an
    /// existing closed paper-space entity.
    MviewCreateClipped {
        boundary: Option<document::EntityType>,
        boundary_handle: document::Handle,
        /// VPCLIP: the viewport to clip instead of creating one (NULL for
        /// MVIEW). With neither boundary nor handle its clip is deleted.
        target: document::Handle,
    },
    /// Create a wipeout from an existing closed polyline in the active space.
    /// `erase_source` controls whether the source boundary is consumed.
    WipeoutFromPolyline {
        handle: document::Handle,
        erase_source: bool,
    },
    /// Replace the text content of a Text/MText entity in-place.
    DdeditEntity {
        handle: document::Handle,
        new_text: String,
    },
    /// Apply one DIMEDIT operation to every selected dimension.
    EditDimensions {
        handles: Vec<document::Handle>,
        operation: DimensionEditOperation,
    },
    /// Apply new pattern/scale/angle to an existing hatch entity.
    HatcheditApply {
        handle: document::Handle,
        name: String,
        scale: f32,
        angle: f32,
        operation: HatchEditOperation,
    },
    /// Stretch entities: move only vertices/endpoints inside any gathered
    /// crossing area.
    StretchEntities {
        handles: Vec<document::Handle>,
        /// Entities that move as a whole, bypassing the vertex-inside test.
        whole: Vec<document::Handle>,
        /// Plane-aware areas; a vertex moves if inside any of them.
        areas: Vec<StretchArea>,
        /// Vertices explicitly removed from this operation using Shift+click.
        excluded_points: Vec<crate::entities::transform::StretchExclusion>,
        /// Translation vector applied once to every selected point.
        delta: glam::DVec3,
    },
    /// Extrude one or more profiles with the requested construction mode.
    ExtrudeEntities {
        handles: Vec<document::Handle>,
        extent: ExtrudeExtent,
        mode: crate::scene::model::sweep_model::ExtrudeMode,
        taper_angle: f64,
        color: [f32; 4],
    },
    /// Thicken one or more persistent surface bodies without consuming them.
    ThickenEntities {
        handles: Vec<document::Handle>,
        distance: f64,
    },
    /// A surface modelling command's gathered input, carried out by the app.
    Surfacing(Box<requests::SurfaceRequest>),
    /// Apply a signed distance to the resolved PRESSPULL selection.
    PresspullApply {
        targets: Vec<crate::scene::model::presspull_model::PresspullTarget>,
        distance: f64,
        color: [f32; 4],
    },
    /// Revolve the profile entities around the given axis.
    RevolveEntities {
        handles: Vec<document::Handle>,
        axis_start: glam::DVec3,
        axis_end: glam::DVec3,
        /// The line picked as the axis (Object), which an associative
        /// surface keeps reading.
        axis_object: Option<document::Handle>,
        angle: f64,
        start_angle: f64,
        mode: crate::scene::model::sweep_model::ExtrudeMode,
        color: [f32; 4],
    },
    /// Sweep the selected profiles along one path in a single undo step.
    SweepEntities {
        handles: Vec<document::Handle>,
        path_handle: document::Handle,
        mode: crate::scene::model::sweep_model::ExtrudeMode,
        options: crate::scene::model::sweep_model::SweepOptions,
        color: [f32; 4],
        /// Scale and twist expressions entered with the Expression option;
        /// a swept surface stays linked to them.
        expressions: [Option<String>; 2],
    },
    /// Loft through ordered cross-sections, with optional guides or a path.
    LoftEntities {
        sections: Vec<crate::scene::model::loft_command_model::LoftSectionSelection>,
        guides: Vec<document::Handle>,
        path: Option<document::Handle>,
        mode: crate::scene::model::sweep_model::ExtrudeMode,
        options: crate::scene::model::loft_command_model::LoftOptions,
        color: [f32; 4],
    },
    /// Round or bevel one or more resolved B-rep edges on a solid.
    SolidEdgeBlend {
        handle: document::Handle,
        edges: Vec<u32>,
        base_face: Option<u32>,
        value: f64,
        other_value: f64,
        fillet: bool,
    },
    /// Offset a solid and optionally open selected faces.
    SolidShell {
        handle: document::Handle,
        actions: Vec<ShellFaceAction>,
        distance: f64,
    },
    /// Edit faces, edges or the body of one solid; end command.
    SolidEdit(Box<SolidEditRequest>),
    /// Draw every edge of these solids, regions and surfaces as curves; end
    /// command.
    ExtractEdges(Vec<document::Handle>),
    SolidSubtract {
        bases: Vec<document::Handle>,
        cutters: Vec<document::Handle>,
        convert_meshes: bool,
    },
    /// Split every selected solid or surface with one arbitrary plane.
    /// `keep_point == None` retains both sides; otherwise it selects the side
    /// containing that WCS point.
    SliceEntities {
        targets: Vec<document::Handle>,
        plane: ocs_geom::space::Plane,
        keep_point: Option<glam::DVec3>,
    },
    /// Split selected solids or surfaces with one selected analytic sheet.
    SliceSurfaceEntities {
        targets: Vec<document::Handle>,
        cutter: Box<ocs_solid::model::Brep>,
        keep_point: Option<glam::DVec3>,
    },
    /// Add a command-owned "live" entity to the document mid-command and hand
    /// its assigned handle back to the active command via `set_live_handle()`.
    /// One undo snapshot is pushed here, so the whole in-progress object reverts
    /// as a single unit. The command stays active. Used by PLINE so the partial
    /// polyline is a real, snappable entity while later vertices are placed.
    CommitLiveEntity(document::EntityType),
    /// Replace the geometry of the live entity `handle` in place while
    /// preserving its document identity and common display properties. No new
    /// undo snapshot is pushed. When `finish` is true the command also exits.
    UpdateLiveEntity {
        handle: document::Handle,
        entity: document::EntityType,
        finish: bool,
    },
    /// End a command-owned live entity without replacing its already-current
    /// document geometry. PLINE uses this for Enter/Escape after the latest
    /// vertex was published, avoiding one redundant geometry epoch/GPU patch.
    FinalizeLiveEntity(document::Handle),
    /// Remove the live entity from the document but keep the command running —
    /// PLINE's Undo popping back below the two vertices an entity needs.
    RemoveLiveEntity(document::Handle),
    /// Import a DGN model (DGNIMPORT); ends the command.
    DgnImport(requests::DgnImportRequest),
}
