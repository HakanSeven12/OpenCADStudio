//! The data the views put in messages and the application handles: which
//! colour a picker edits, which style manager an action targets, the layer
//! state rows. Kept here so the views name them without the application.
use serde_json::Value;
use crate::filter::Match;
use crate::filter::Op;
use crate::filter::QSelectMode;
use crate::filter::QSelectOp;
use crate::filter::QSelectPropertyChoice;
use crate::filter::{QSelectParts, QSelectResult};
use crate::filter::QSelectScope;
use crate::filter::QSelectTarget;
use crate::filter::dialog_state::FilterBucket;
use crate::filter::dialog_state::FilterRow;
use crate::filter::dialog_state::FilterSeed;
#[cfg(not(target_arch = "wasm32"))]
use crate::filter::Filter;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;
use iced::window;

/// Which Options colour the interface colour picker is editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiColor {
    ModelBackground,
    PaperBackground,
    DeskBackground,
    /// One of the six theme colours, by its row in Options.
    Theme(usize),
    Crosshair,
    SnapMarker,
    CommandText,
    /// The selection and hover highlights and the three grip states: these
    /// keep an ACI index when one is picked, else the true colour.
    SelectionHighlight,
    HoverHighlight,
    TrimHighlight,
    Grip,
    GripHot,
    GripHover,
}

/// Where a colour chosen in the standalone palette window should be applied.
#[derive(Debug, Clone)]
pub enum ColorPickTarget {
    Gradient(u8),
    GraphicAttributesLine,
    GraphicAttributesSolid,
    DimStyle(&'static str),
    MLeader(&'static str),
    Table(&'static str),
    /// Plot-style colour override for the currently selected ACI entry.
    PlotStyle,
    /// Selected entities' colour (left properties panel).
    Properties,
    /// A plugin window's drawing colour field (api v61): the open dialog's
    /// (`panel` `None`) or a dock panel's.
    PluginControl { panel: Option<String>, id: String },
    /// The MTEXT editor's background mask colour.
    MTextMask,
    /// Selected entities' background colour (hatch / MTEXT background row).
    PropertiesBg,
    /// A named per-entity Properties colour field.
    PropertiesField(String),
    /// An input of a node graph card.
    GraphPort(graph::Port),
    /// Current creation colour (ribbon).
    Ribbon,
    /// The ribbon's displayed layer, independent of Layer Manager selection.
    RibbonLayer(String),
    /// A layer's colour, by layer name.
    Layer(String),
    /// A layer's colour override in one layout viewport.
    LayerViewport(String, document::Handle),
    /// A saved layer-state layer's colour, by editor row index.
    LayerState(usize),
    /// The colour override of the rule picked in the View Templates window.
    ViewTemplateRule,
    /// The MText editor's selection (or global) colour.
    MText,
    /// An Options interface colour (true colour only).
    Interface(UiColor),
    /// A colour of the view Background dialog: 0 solid, 1 top, 2 middle, 3 bottom.
    ViewBackground(u8),
    /// The selected attribute of the enhanced attribute editor.
    AttrEditor,
}

/// A property group controlled by a layer state's restore mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerStateProperty {
    On,
    Frozen,
    Locked,
    Plot,
    NewViewport,
    Color,
    LineType,
    LineWeight,
    PlotStyle,
    Transparency,
}

/// A boolean saved for one layer inside a named layer state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerStateLayerFlag {
    On,
    Frozen,
    Locked,
    Plot,
    NewViewport,
}

#[derive(Debug, Clone, Copy)]
pub enum ArrowKey {
    Up,
    Down,
    Left,
    Right,
}

/// Which style manager an operation targets. Carried by the shared rename
/// messages so one handler can dispatch to the right storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleKind {
    Text,
    Dim,
    Table,
    MLeader,
    MLine,
    Linetype,
}

/// What a ticked layer does when the drawing has one of the same name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnConflict {
    #[default]
    Skip,
    /// The drawing's layer takes the imported layer's properties.
    Overwrite,
    /// The imported layer comes in under a free name: `Walls (2)`.
    Rename,
}

#[derive(Clone, Debug)]
pub enum LayerImportMsg {
    Pick,
    #[cfg(not(target_arch = "wasm32"))]
    Picked(std::path::PathBuf),
    #[cfg(not(target_arch = "wasm32"))]
    Loaded(u64, u64, String, Result<Box<document::Document>, String>),
    /// Web: the picked drawing, already parsed.
    #[cfg(target_arch = "wasm32")]
    PickedWeb(Result<Option<(String, Box<document::Document>)>, String>),
    Toggle(usize),
    All(bool),
    /// Tick only the layers the drawing hasn't got.
    OnlyNew,
    BringGroups(bool),
    Search(String),
    OnConflict(OnConflict),
    Import,
    Close,
}

/// Keyboard navigation inside the open right-click context menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextMenuNav {
    Up,
    Down,
    /// Pick the highlighted row (or the default row when none is highlighted).
    Enter,
    /// Pick the next row whose mnemonic letter matches.
    Mnemonic(char),
}

/// Which in-canvas modal dialog is currently open (Plan B). At most one shows
/// at a time; dialog-specific data lives in its own fields. Closed via the
/// modal's ✕ (`Message::CloseModal`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModalKind {
    /// FILTER (and the Layer Manager's Layer Filter): a floating window.
    Filter,
    /// QSELECT's Quick Select: a floating window.
    QuickSelect,
    /// The Layer Manager's Import layers: a floating window.
    LayerImport,
    About,
    PluginManager,
    PluginConsent,
    UpdateNotice,
    DonationPrompt,
    LayerStateManager,
    /// VIEWTEMPLATE: the drawing's view templates and their rules.
    ViewTemplates,
    LayerTranslator,
    DrawingUnits,
    /// PARTSLISTEDIT: the rows and columns of a parts list.
    PartsList,
    /// PLANSHEETS: the settings of a set of plan sheets.
    PlanSheets,
    /// The Customize window (CUI): toolbars, menus, the QAT.
    Cui,
    BlockDefinition,
    PdfAttach,
    PointCloudAttach,
    PointCloudColorMap,
    PcSection,
    ViewBackground,
    ImageAdjust,
    RefEdit,
    PdfPassword,
    DimInspect,
    TableCellBorders,
    TableCellContents,
    TableCellBlock,
    TableCellFormat,
    TableCellWarning,
    /// The annotation scale asked for before a session's first annotative text.
    AnnotationScalePrompt,
    /// The surface list of a Create Points > Surface command.
    SurfaceList,
    /// The question a drawing with large surfaces asks as it opens.
    SurfaceDetail,
    PointGroup,
    /// The Create Points pallet's Point Creation Settings.
    PointSettings,
    /// Traverse Editor Settings.
    TraverseSettings,
    /// The Traverse Editor's unsaved changes question.
    TraverseUnsaved,
    /// Load Balance Tool could not start (a message and OK).
    TraverseNotice,
    /// The Traverse Adjustment window.
    TraverseAdjust,
    /// COGO Adjustment Settings of Traverse Adjustment.
    TraverseAdjustSettings,
    CorridorPoints,
    /// Create Surface (also the second step of Create Surface from Grading).
    CreateSurface,
    /// Select Grading Group of Create Surface from Grading.
    GradingGroupSelect,
    /// Create Corridor Surfaces of Create Surface from Corridor.
    CorridorSurfaces,
    /// Create Cropped Surface.
    CropSurface,
    /// The Grading menu's windows (the one on top of its stack).
    Grading,
    /// Create Parcels - From objects / - Layout.
    ParcelCreate,
    /// Create Right Of Way.
    ParcelRow,
    /// Site Properties of a site, Renumber/Rename Parcels and its Site window.
    ParcelMisc,
    /// Create Feature Lines / Create Feature Line from Alignment and the
    /// windows after it (Assign Elevations, Weed Vertices).
    FeatureLineCreate,
    /// Select Alignment, Select Surface or Select Feature Line of the
    /// Feature Line menu.
    FeatureLineList,
    /// Extract Corridor Feature Lines.
    FeatureLineCorridor,
    PointBlocks,
    BlockDuplicate,
    DuplicatePoint,
    /// A window of the Text Editor tab (paragraph, columns, mask, find).
    MTextDialog,
    /// A value typed into a cell that is not of the cell's data type.
    TableCellEntry,
    PdfShxSettings,
    UnderlayLayers,
    PdfImportSettings,
    /// TXT2MTXT's Text to MText Settings, over the running command.
    Txt2MtxtSettings,
    /// MATCHPROP's Property Settings, over the running command.
    MatchPropSettings,
    Spell,
    PdfImportFile,
    #[cfg(not(target_arch = "wasm32"))]
    DocxDrop,
    #[cfg(not(target_arch = "wasm32"))]
    SpreadsheetDrop,
    XrefAttach,
    WriteBlock,
    GeometricTolerance,
    AttDef,
    AttDefEdit,
    InsertAttributes,
    /// Block Attribute Manager (BATTMAN / ATTMAN).
    AttMan,
    CountInvalidArea,
    Field,
    DraftingSettings,
    AutoConstrainSettings,
    LayerStateEditor,
    Plot,
    /// The Plot dialog's Preview: the sheet as it will plot.
    PlotPreview,
    PrintAll,
    MultiPlot,
    LayoutManager,
    Plotstyle,
    TextStyle,
    TableStyle,
    MlStyle,
    MLeaderStyle,
    DimStyle,
    LinetypeManager,
    StyleImport,
    Unsaved,
    BlockEditChanges,
    BlockEditPicker,
    Rename,
    Purge,
    DrawingProperties,
    GeographicLocation,
    /// REVIEWNOTE: a review note's conversation.
    ReviewNote,
    SelectSimilarSettings,
    BlockSaveAs,
    BlockVisibility,
    BlockLookup,
    BlockPropertiesTable,
    SaveDialog,
    Recovery,
    /// Fonts referenced by the drawing are missing on this machine.
    MissingFonts,
    /// References of the drawing are on a server that is not allowed yet.
    ServerPrompt,
    /// May the LISP files of a customization file load?
    CuiLisp,
    RecoveryPrompt,
    /// The recovery copies (`.sv$`) of drawings a session that ended left
    /// unsaved: open or delete each (DRAWINGRECOVERY, #5064).
    DrawingRecovery,
    Options,
    FindReplace,
    /// OVERKILL settings for the selected objects.
    Overkill,
    /// ARRAYCLASSIC: a rectangular or polar array set up in one window.
    ArrayClassic,
    /// CONFORMSURFACE: the surface conformance report's settings.
    ConformSurface,
    /// SHRINKWRAP: closed lines around objects or in the spaces between.
    ShrinkWrap,
    /// CREATECOMPOSITESURFACE: a composite surface's sources and method.
    CompositeSurface,
    /// SURFACEELEVATIONS: a surface's colors by elevation.
    SurfaceElevations,
    /// SURFACEOFFSET: a surface offset inside boundaries.
    SurfaceOffset,
    /// STYLEMANAGER: the styles of architectural objects.
    ArchStyles,
    /// CUTFILLMAP: the cut/fill map of two surfaces.
    CutFillMap,
    /// CHANGEELEVATION: levels from a surface, to a level, or up and down.
    ChangeElevation,
    /// EDITCORRIDORPROPERTIES: a corridor's regions, frequencies and targets.
    CorridorProperties,
    /// VIEWEDITCORRIDORSECTION: a corridor's section at a station.
    CorridorSection,
    /// SECTIONVOLUMES: cross sections, end-area volumes and the mass table.
    SectionVolumes,
    SectionSheets,
    /// CONFORMSTRING: the string conformance report's settings.
    ConformString,
    /// EXTENDGRADE: carry an edge on at its grade.
    ExtendGrade,
    /// ALIGNMENTREPORT: an alignment's geometry report and set-out table.
    AlignmentReport,
    /// CONFORMDRAINAGE: the drainage conformance report's settings.
    ConformDrainage,
    /// MCEXPORT: the machine-control export's settings.
    McExport,
    /// CONFORMPOINT: the point conformance report's settings.
    ConformPoint,
    GeometryCleanupSettings,
    AecDropWarning,
    /// A converter would drop part of the drawing on save.
    ConversionLoss,
    IfccadAlphaWarning,
    #[cfg(not(target_arch = "wasm32"))]
    FileInUse,
    #[cfg(not(target_arch = "wasm32"))]
    ExternalChange,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    AssocPrompt,
    PointStyle,
    AttributeEditor,
    LayerDeleteWarning,
    NamedParameters,
    BlockEditorSettings,
    VisualStyles,
    BlockCycleOrder,
    ScaleManager,
    /// Add / remove the annotation scales a single selected object has a
    /// per-object representation for.
    AnnoObjectScale,
    /// URL/description collection editor opened by the Hyperlink property row.
    Hyperlink,
    InsertTable,
    DataLinkManager,
    DataExtraction,
    /// DATAEXTRACTION on a drawing never saved: save it first.
    DataExtractionUnsaved,
    /// The scene is drawn by a software rasterizer, or not at all: what that
    /// means and what usually fixes it. Queued once per verdict; the status
    /// bar's ⚠ pill reopens it.
    GpuWarning,
    /// Reference Manager help window (toolbar Help button).
    XrefHelp,
    /// Sheet set wizard, properties and sheet / subset forms.
    SheetSet,
    /// IMPORT's Import File window.
    ImportFile,
    /// DGNIMPORT's DGN Import window.
    DgnImport,
    IfcPlan,
    /// IMPORT's 3D Studio Import window.
    TdsImport,
    /// A 3D Studio import set to ask: one mesh with several materials.
    TdsMaterial,
    /// A texture map a 3D Studio import did not find, one window per map.
    TdsMissingMap,
    HatchBoundaryWarning,
    /// An extraction table outdated at open/save/plot/publish.
    ExtractionOutdated,
    /// Web: a crash-recovery autosave snapshot newer than the drawing's last
    /// save awaits a restore/discard decision. Distinct from the corrupt-file
    /// `RecoveryPrompt` — nothing is wrong with the drawing itself.
    #[cfg(target_arch = "wasm32")]
    AutosaveRestore,
    /// Declarative modal dialog opened by a plugin.
    PluginDialog,
}

/// The text input holding focus when Ctrl+V arrives (native only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteFocus {
    None,
    CommandLine,
    /// Any other text field (dialogs, panels).
    Field,
}

/// How the Start page lists recent files.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, serde::Serialize, serde::Deserialize)]
pub enum RecentView {
    #[default]
    List,
    Icons,
    Preview,
}

#[derive(Debug, Clone)]
#[cfg(not(target_arch = "wasm32"))]
pub struct SaveOutcome {
    pub job_id: u64,
    pub tab_id: u64,
    pub epoch: u64,
    pub revision: u64,
    pub camera_generation: u64,
    pub path: PathBuf,
    pub physical_path: Option<PathBuf>,
    pub version: document::DxfVersion,
    pub previous_autosave: Option<PathBuf>,
    pub set_current_path: bool,
    pub purpose: SavePurpose,
    pub continuation: SaveContinuation,
    pub refreshed_preview: Option<Option<document::Preview>>,
    pub own_folders: crate::io::own_folders::Carried,
    /// Gradings and infills written as blocks, their records refused.
    pub gradings_as_blocks: usize,
    pub result: Result<(), crate::io::SaveFailure>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg(not(target_arch = "wasm32"))]
pub enum SavePurpose {
    Manual,
    SaveAs,
    /// Interactive selection travels with the save through prompts and retries.
    SaveAsIfccad(document::ifccad::IfccadStorage),
    /// Control Save As without permission to replace an existing destination.
    SaveAsNew,
    Autosave,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg(not(target_arch = "wasm32"))]
pub enum SaveContinuation {
    None,
    CloseTab,
    Quit,
}

/// Which Start-page section a narrow (tabbed) Start page is showing.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, serde::Serialize, serde::Deserialize)]
pub enum StartSection {
    Recent,
    Videos,
    #[default]
    Welcome,
    Discussions,
    Supporters,
}

#[derive(Debug, Clone)]
pub enum SystemClipboardText {
    Text(String),
    EmptyOrUnsupported,
    Unavailable,
    Occupied,
    ConversionFailed,
}

#[derive(Debug, Clone)]
pub struct Envelope {
    pub request: Value,
    pub reply: Reply,
}

#[derive(Debug, Clone)]
pub enum Reply {
    Native(std::sync::mpsc::Sender<Value>),
    Web(String),
}

#[derive(Clone, Debug)]
pub enum FilterMsg {
    /// FILTER, or Quick Select's "Advanced…" with its filter.
    Open(Option<Box<FilterSeed>>),
    Close,
    Root(Match),
    GroupMode(usize, Match),
    GroupRemove(usize),
    /// A new row at the root, or in group `n`.
    AddCondition(Option<usize>),
    AddGroup,
    Edit(FilterRow, FilterRowEdit),
    Scope(QSelectScope),
    Result(QSelectResult),
    /// Where the matches go: the selection or a saved set.
    Target(QSelectTarget),
    /// The name of the set the matches go to.
    SetName(String),
    Invert(bool),
    Show(bool),
    Focus(Option<FilterBucket>),
    Apply,
    /// Load a saved filter from the drawing.
    Saved(String),
    /// Save under the name typed, or over the loaded saved filter.
    Save,
    /// Save a copy under a new name (the typed one, or the loaded name + 2).
    SaveCopy,
    /// The start state: nothing loaded, a name to be typed.
    NewFilter,
    /// Start (`Some("")`), type (`Some(name)`) or drop (`None`) a new name.
    SaveAs(Option<String>),
    SaveAsCommit,
    /// Delete the loaded saved filter from the drawing.
    DeleteSaved,
    /// Show the result's layers in the Layer manager.
    ShowLayers,
    /// Layer mode: the name the layer filter is saved under.
    LayerName(String),
    /// Layer mode: keep the filter as a LAYERFILTER filter.
    SaveLayerFilter,
    /// Layer mode: the filter to sit under ("" for the top).
    LayerParent(String),
    /// Hide the dialog and pick an object to take rows from.
    PickObject,
    /// Layer mode: rows from this layer's properties, to tick.
    FromLayer(String),
    /// Window…: pick the objects to search in.
    Window,
    /// Write the drawing's saved filters to a file / read them from one.
    Export,
    Import,
    #[cfg(not(target_arch = "wasm32"))]
    ExportTo(std::path::PathBuf),
    #[cfg(not(target_arch = "wasm32"))]
    ImportFrom(std::path::PathBuf),
    /// The end of an Import read off the UI thread: the drawing it was
    /// started for, that document's generation, and the saved filters
    /// found (none when the file cannot be read or has none).
    #[cfg(not(target_arch = "wasm32"))]
    ImportRead(u64, u64, Option<Vec<(String, Filter)>>),
    /// Layer mode: FILTER for the objects on the layers found.
    ObjectsOnLayers,
    /// Tick or untick a picked object's property.
    SampleToggle(usize),
    /// Done with the picked object's properties: the list closes, the rows
    /// ticked stay.
    SampleDone,
}

/// A change to one row.
#[derive(Clone, Debug, PartialEq)]
pub enum FilterRowEdit {
    Not(bool),
    Type(Option<String>),
    Property(Option<String>),
    Op(Op),
    Value(String),
    Remove,
}

/// The Quick Select dialog: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum QSelectMsg {
    /// Open the Quick Select panel. Initialises filters from the current
    /// selection's first entity (type + layer) when one is selected.
    Open,
    /// Close the Quick Select panel without applying.
    Close,
    /// Candidate scope: active space or the current selection.
    SetScope(QSelectScope),
    /// Type filter — `None` means "any type".
    SetType(Option<String>),
    /// Property to compare. `None` means "no property filter — just type
    /// filter applies"; the operator and value fields are ignored in
    /// that case.
    SetProperty(Option<QSelectPropertyChoice>),
    /// Comparison operator.
    SetOperator(QSelectOp),
    /// Compare-against value (free-text input).
    SetValue(String),
    InputValue(String),
    /// Include or exclude objects matching the filter.
    SetMode(QSelectMode),
    SetResult(QSelectResult),
    /// Select the objects found, or their parts of one kind.
    SetParts(QSelectParts),
    /// Where the matches go: the selection or a saved set.
    SetTarget(QSelectTarget),
    /// The name of the set the matches go to.
    SetSetName(String),
    /// Highlight the matches in the drawing.
    SetShow(bool),
    /// Tick or untick a picked object's property.
    SampleToggle(usize),
    /// Add the ticked properties as conditions.
    SampleAdd,
    SampleCancel,
    /// Apply the current filter and close the panel.
    AddCondition,
    /// Hide the filter and sample an object's filterable properties.
    PickObject,
    /// Window…: step aside, pick the objects to search in, come back with
    /// them as the selection.
    Window,
    EditCondition(usize),
    RemoveCondition(usize),
    ClearConditions,
    CancelEdit,
    Apply,
    /// Quick Select's conditions, scope and result, carried over to FILTER.
    Advanced,
}

/// The end of a read: the drawing it is for, the file, its stamp when the
/// read started, and what the read gave.
#[derive(Clone, Debug)]
pub struct FileRead {
    pub tab_id: u64,
    pub generation: u64,
    pub kind: FileKind,
    pub path: PathBuf,
    pub stamp: Stamp,
    /// What the read gave, or the panic of the reader.
    pub content: Result<FileContent, String>,
}

/// What a node reads from a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileKind {
    /// The file's text ("Read CSV").
    Text,
    /// The image's size in pixels ("Raster Image").
    ImageSize,
    /// The image, prepared for embedding ("Embedded Image").
    Image,
}

/// What a read gave: `None` when the file cannot be read (or, for an
/// image, is no image).
#[derive(Clone, Debug)]
pub enum FileContent {
    Text(Option<Arc<String>>),
    ImageSize(Option<(u32, u32)>),
    Image(Option<Arc<crate::io::ole_embed::EmbeddedImage>>),
}

/// Character-level format toggles applied to the current selection by the
/// toolbar. Each maps to a DXF MTEXT inline code understood by the renderer
/// in `entities/text_support.rs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MTextFmt {
    Bold,
    Italic,
    Underline,
    Overline,
    Strike,
    Uppercase,
    Lowercase,
}

/// Paragraph alignment written as `\pxq<l|c|r|j>;`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParaAlign {
    /// Back to the attachment's alignment (`\pq*;`).
    Default,
    Left,
    Center,
    Right,
    Justify,
    /// Letters spread over the whole line, the last one too (`\pqd;`).
    Distribute,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParaNumber {
    FirstIndent,
    LeftIndent,
    RightIndent,
    SpaceBefore,
    SpaceAfter,
}

/// The second-row toolbar menus. At most one is open at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorMenu {
    More,
    Paragraph,
    Columns,
    Justify,
    Symbols,
    Find,
    /// The Fraction panel, opened from More formatting.
    Fraction,
    /// The background mask.
    Background,
    /// The drawing direction.
    Position,
    /// The style menu beside the Style list.
    Style,
    /// The name of a new style from the selection, opened from the style menu.
    NewStyle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Bullet,
    Number,
    /// a. b. c. …
    LowerLetter,
    /// A. B. C. …
    UpperLetter,
}

/// Which part of the Fraction panel a field edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FractionPart {
    Numerator,
    Denominator,
}

/// The submenus of the right-click menu; one is open at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextGroup {
    Suggestions,
    PasteSpecial,
    Symbol,
    Alignment,
    Lists,
    Columns,
    Case,
    Charset,
    RemoveFormatting,
    Settings,
}

/// What an `embed_image` read gives back: the request, the picture's path
/// and the picture (or why it cannot be read).
#[cfg(not(target_arch = "wasm32"))]
pub type EmbedImageRead = (
    serde_json::Value,
    String,
    Result<crate::io::ole_embed::EmbeddedImage, String>,
);

/// What a plugin `SolidOperation::EmbedPicture` worker read gives back: the
/// target drawing, its generation, the placeholder handle, placement inputs,
/// and the decoded picture (or why it cannot be read).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub struct PluginEmbedPictureRead {
    pub tab_id: u64,
    pub generation: u64,
    pub handle: document::Handle,
    pub path: String,
    pub origin: [f64; 3],
    pub width: f64,
    pub placeholder_upper_left: document::types::Vector3,
    pub placeholder_lower_right: document::types::Vector3,
    pub result: Result<crate::io::ole_embed::EmbeddedImage, String>,
}

/// Which version of a file a read is for: its modification time and size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub modified: Option<SystemTime>,
    pub len: u64,
}

/// One playlist entry, ready for the Start page.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct VideoEntry {
    pub id: String,
    pub title: String,
    /// JPEG bytes of the thumbnail (from cache or the network), if available.
    #[serde(default)]
    pub thumb: Option<Vec<u8>>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct DiscussionEntry {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub author: String,
    pub updated_at: String,
    #[serde(default)]
    pub pinned: bool,
}

/// Quad display-option messages, shared by the Options window, the status
/// bar's QUAD popup and the `SETVAR` reflection of the quad sysvars. Kept
/// here (next to the other quad glue) and re-exported via
/// `crate::ui::messages::QuadOptionMsg`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuadOptionMsg {
    /// The quad cursor menu exists at all (QUAD).
    Quad(bool),
    /// QUADDISPLAY: hovering an entity offers the quad.
    OnHover(bool),
    /// QUADDISPLAY: a selection set offers the quad.
    OnSelect(bool),
    /// QUADDISPLAY: a targetless right-click opens the No Selection quad.
    OnRightClick(bool),
    /// QUADDISPLAY: hovering is suppressed while something is selected.
    SuppressHoverWhenSelection(bool),
    /// QUADWIDTH: columns of the expanded quad (clamped in settings).
    Width(u8),
    /// QUADCOMMANDLAUNCH: right-click over an entity launches its default
    /// command directly.
    CommandLaunch(bool),
    /// Milliseconds of rest before the hover quad opens (clamped in
    /// settings).
    HoverDelay(u64),
}

/// One tab's slot in a web SAVEALL round (`saveall_web`): the tab identity,
/// download name and race-guard markers snapshot when serialization started,
/// plus the writer result — the future fills `result` in before the
/// completion message is built. The web counterpart of native's
/// `SaveOutcome`, minus the path/continuation bookkeeping SAVEALL never had.
#[cfg(target_arch = "wasm32")]
#[derive(Debug, Clone)]
pub struct WebSaveallEntry {
    pub tab_id: u64,
    pub path: PathBuf,
    pub filename: String,
    pub ext: String,
    pub version: document::DxfVersion,
    pub geometry_epoch: u64,
    pub edit_revision: u64,
    pub camera_generation: u64,
    pub result: Result<Vec<u8>, String>,
}

impl ModalKind {
    /// Where this dialog's state lives. Every dialog is a tool: program
    /// settings, notices and the flows that hold a file or a tab operation
    /// half done stay open on a drawing switch; the rest work on the current
    /// drawing and close with it.
    pub fn tool_scope(self) -> ToolScope {
        use ModalKind as K;
        match self {
            K::About
            | K::PluginManager
            | K::PluginConsent
            | K::Options
            | K::XrefHelp
            | K::UpdateNotice
            | K::DonationPrompt
            | K::GpuWarning
            | K::AssocPrompt
            | K::Unsaved
            | K::BlockEditChanges
            | K::SaveDialog
            | K::Recovery
            | K::RecoveryPrompt
            | K::DrawingRecovery
            | K::ConversionLoss
            | K::AecDropWarning
            | K::ImportFile
            | K::DgnImport
            | K::IfcPlan
            | K::TdsImport
            | K::TdsMaterial
            | K::TdsMissingMap
            | K::PdfImportFile
            | K::PdfPassword
            | K::SheetSet
            | K::PluginDialog
            | K::ExtractionOutdated
            | K::DataExtractionUnsaved
            | K::ServerPrompt
            | K::CuiLisp => ToolScope::App,
            #[cfg(not(target_arch = "wasm32"))]
            K::FileInUse | K::ExternalChange => ToolScope::App,
            #[cfg(target_arch = "wasm32")]
            K::AutosaveRestore => ToolScope::App,
            _ => ToolScope::Document,
        }
    }

    /// A question or notice: not resizable, its frame has only the close
    /// button.
    pub fn message_box(self) -> bool {
        self.fixed_size() && self != ModalKind::TraverseAdjust
    }

    /// A question or a notice: its window opens at the size of its content,
    /// whatever size was remembered, and cannot be made smaller (#3241):
    /// shrinking it clips the buttons.
    pub fn fixed_size(self) -> bool {
        use ModalKind as K;
        match self {
            K::Unsaved
            | K::BlockEditChanges
            | K::SaveDialog
            | K::AssocPrompt
            | K::RecoveryPrompt
            | K::ConversionLoss
            | K::AecDropWarning
            | K::IfccadAlphaWarning
            | K::LayerDeleteWarning
            | K::TableCellWarning
            | K::TableCellEntry
            | K::PdfPassword
            | K::PluginConsent
            | K::TraverseNotice
            | K::TraverseUnsaved
            | K::TraverseAdjust
            | K::DataExtractionUnsaved
            | K::ServerPrompt
            | K::CuiLisp => true,
            #[cfg(not(target_arch = "wasm32"))]
            K::FileInUse | K::ExternalChange => true,
            _ => false,
        }
    }
}

impl StyleKind {
    /// True when this style feeds the ribbon's quick-set dropdown.
    pub fn in_ribbon(self) -> bool {
        !matches!(self, StyleKind::MLine | StyleKind::Linetype)
    }
}

impl Stamp {
    /// The stamp of the file at `path` now; `None` when it does not exist.
    pub fn of(path: &std::path::Path) -> Option<Self> {
        let metadata = std::fs::metadata(path).ok()?;
        Some(Self {
            modified: metadata.modified().ok(),
            len: metadata.len(),
        })
    }
}

impl ListKind {
    /// Items of the kind count up (1., a., A.).
    pub fn counted(self) -> bool {
        self != ListKind::Bullet
    }
}

/// Where a tool dialog's state lives, which decides what a tab switch does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolScope {
    /// Settings of the program: open whatever drawing is current.
    App,
    /// Works on the current drawing: closes when another drawing comes up.
    Document,
}

/// The two places that show the text editor's colour list. Both can be on
/// screen, and a click in one of them is a click outside the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MTextColorList {
    Ribbon,
    Toolbar,
}

/// The in-place MText editor: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum MTextMsg {
    /// System-clipboard text read for the MText editor (`None` = empty/denied).
    PasteClip(Option<String>),
    ToolbarGrab,
    ToolbarMove(iced::Point),
    ToolbarRelease,
    // ── In-place MText editor ───────────────────────────────────────────
    /// Text-area edit action from the multi-line editor widget.
    Edit(iced::widget::text_editor::Action),
    /// Toolbar character-format toggle applied to the selection.
    Fmt(MTextFmt),
    /// Toolbar height field changed.
    Height(String),
    /// Toolbar text-style dropdown changed.
    Style(String),
    /// The toolbar font picker: open, search or pick.
    FontPicker(crate::ui::font_picker::FontPickerEvent),
    /// "Reset to style" on a first-row field (font, height, width, oblique).
    ResetToStyle(&'static str),
    /// Style menu: open the name of a new style from the selection, or from
    /// its Cancel go back.
    NewStyleOpen,
    /// Style menu: the new style's name, as typed.
    NewStyleName(String),
    /// Style menu: make the new style from the selection.
    NewStyleCreate,
    /// Style menu: update the text's style from the selection.
    UpdateStyleFromSelection,
    /// Style menu: open the Text Style Manager on the text's style.
    StyleManager,
    /// Toolbar oblique-angle field changed.
    Oblique(String),
    /// Toolbar width-factor field changed.
    Width(String),
    /// Toolbar character-spacing field changed.
    CharSpace(String),
    /// Undo / redo editor text and inline-format operations.
    Undo,
    InsertField,
    Redo,
    /// Convert the selected numerator/separator/denominator to a stacked run.
    Stack,
    /// Superscript (true) or subscript (false) the selection.
    Script(bool),
    /// Remove inline character formatting from the selection (or all text).
    ClearFormatting,
    /// Insert a predefined symbol or field token at the caret.
    Insert(String),
    /// Per-object annotation flag edited from the text toolbar.
    Annotative(bool),
    /// The rotation field, in degrees, as typed.
    Rotation(String),
    /// Open a toolbar menu, or close it (`None`, or its own trigger again).
    Menu(Option<EditorMenu>),
    /// A menu action: the menu closes, then the message runs.
    MenuPick(Box<crate::ui::message::Message>),
    /// Right-click on the in-place editor's text at a visible offset.
    ContextOpen(iced::Point, usize),
    /// Open (or close) a submenu of the editor's right-click menu.
    ContextGroup(Option<ContextGroup>),
    /// Close the editor's right-click menu and the tag menu.
    ContextClose,
    /// A row of the right-click menu or of a tag: a `_MTED` tool.
    ContextRun(String),
    /// Open or close the menu of the tag under the text.
    SmartTag(bool),
    /// Paste Special: the clipboard text, pasted `PLAIN`, `NOCHAR` or
    /// `NOPARA`.
    PasteAs(String, Option<String>),
    /// Bullets, numbering, or (`None`) plain paragraphs again.
    List(Option<ListKind>),
    /// Insert a tab at the caret.
    Tab,
    /// The line spacing factor typed in the Paragraph menu.
    LineSpacingInput(String),
    /// Line spacing exactly the factor (`true`) or at least it.
    LineSpacingMode(bool),
    /// Background mask on or off.
    MaskToggle,
    /// Mask colour: the drawing background (`None`) or a colour of its own.
    MaskColor(Option<document::types::Color>),
    /// The mask's border offset factor, as typed.
    MaskScale(String),
    /// The MTEXT's drawing direction.
    Direction(document::entities::DrawingDirection),
    /// Open (or, from its own row, close) the Fraction panel.
    FractionOpen,
    /// A Fraction panel field, as typed.
    FractionPart(FractionPart, String),
    /// The Fraction panel's stacking form.
    FractionKind(document::entities::mtext_format::StackingType),
    /// Insert the Fraction panel's fraction.
    FractionInsert,
    /// The status bar's box-width field, as typed.
    RectWidthField(String),
    /// A ruler drag: the width while it moves, `None` when it ends.
    BoxDrag(Option<f64>),
    HeightDrag(Option<f64>),
    /// Column layout controls.
    ColumnMode(String),
    ColumnCount(String),
    ColumnWidth(String),
    ColumnGutter(String),
    ColumnHeight(String),
    ColumnFlowReversed(bool),
    /// Paragraph indent/spacing controls.
    ParagraphNumber(ParaNumber, String),
    FindText(String),
    ReplaceText(String),
    FindNext,
    ReplaceNext,
    ReplaceAll,
    /// Toolbar colour picker (same widget as Properties) — applies to the
    /// selection, or the whole text when nothing is selected.
    ColorChanged(document::types::Color),
    /// Open / close one of the MText colour lists.
    ColorPickerToggle(MTextColorList),
    /// Toolbar justification / attachment-point change.
    Justify(document::entities::mtext::AttachmentPoint),
    /// Toolbar paragraph-alignment change.
    Align(ParaAlign),
    /// Toolbar line-spacing change.
    LineSpacing(f64),
    /// Switch the editor body between raw code input (`false`) and the
    /// rendered preview (`true`).
    ShowPreview(bool),
    /// Enter in a toolbar field: typing goes back to the text.
    FieldSubmit,
    /// Begin a preview text selection at the given visible-character offset.
    SelStart(usize),
    /// Extend the preview selection to the given visible-character offset.
    SelTo(usize),
    /// Move the preview caret by N visible characters.
    CaretMove(i32),
    /// A pointer selection in the text editor is finished (Match takes it).
    SelEnd,
    /// Import Text: the file picked.
    Import(String),
    /// The end of the worker that read an Import Text file: the editor it
    /// was read for, and the file's MTEXT source or why it cannot be read.
    ImportRead(u64, Result<String, String>),
    /// Timer tick toggling the preview caret's blink phase.
    CaretBlink,
    /// Commit the editor: create or update the MText entity.
    Ok,
    /// Apply the buffer to the entity but leave the editor open (the button).
    Apply,
    /// Discard the editor without creating / changing the entity.
    Cancel,
}

/// The drawing viewport's pointer events and highlight options: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum ViewportMsg {
    /// ViewCube press with the same owner tag, so a stale overlay event can
    /// never fall through and rotate a different camera.
    Click(Option<document::Handle>),
    Move(iced::Point),
    /// Position recorded by the pointer event itself, not the last hover.
    LeftPressAt(iced::Point),
    /// On sheets, compare press times and window coordinates even if the
    /// first selection causes a redraw or moves the edge of the canvas.
    LayoutPressAt {
        position: iced::Point,
        window_position: iced::Point,
        time: iced::time::Instant,
    },
    LeftPress,
    LeftRelease,
    /// A left release that a widget or popup captured before the viewport
    /// saw it. Ends a viewport press it left armed.
    LeftReleaseCaptured,
    RightPress,
    RightRelease,
    MiddlePress,
    MiddleRelease,
    Scroll(iced::mouse::ScrollDelta),
    Exit,
    /// Viewport chip: switch the hovered-viewport outline (VPHIGHLIGHT).
    HighlightToggle,
    /// Viewport chip: wheel over the outline switch sets its strength
    /// (VPHIGHLIGHTOPACITY, percent).
    HighlightOpacity(u8),
    /// The pointer entered (true) or left the viewport chip's outline switch.
    OutlineSwitchHover(bool),
    SyncViewportAnnotationScale,
}

/// The split panes' pointer events, resizing and moves: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum PaneMsg {
    // ── Per-pane Model viewport (pane_grid) ───────────────────────────────
    /// A pane_grid divider was dragged — resize the split.
    Resized(iced::widget::pane_grid::ResizeEvent),
    /// A pane body was clicked — focus that pane.
    Clicked(iced::widget::pane_grid::Pane),
    /// A pane was drag-and-dropped onto another — swap them.
    Dragged(iced::widget::pane_grid::DragEvent),
    /// Per-pane mouse events. `usize` = the pane's tile index; the `Point` is
    /// pane-local (offset to canvas coords + focus in the handler).
    Move(usize, iced::Point),
    Press(usize),
    /// Button-event position in pane-local coordinates.
    PressAt(usize, iced::Point),
    Release(usize),
    RightPress(usize),
    RightRelease(usize),
    MiddlePress(usize),
    MiddleRelease(usize),
    Scroll(usize, iced::mouse::ScrollDelta),
    /// Drag-handle pressed on the active pane's controls bar: arm a pane move —
    /// the next pane released over is swapped with the active pane.
    MoveStart,
}

/// The 3D mouse: its events and its settings: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum SpaceMouseMsg {
    Wake,
    Frame(iced::time::Instant),
    Focus(iced::window::Id, bool),
    Enabled(bool),
    Mode(crate::input::spacemouse::NavigationMode),
    Zoom(bool),
    PanSpeed(u16),
    PanReversed(bool),
    Pause,
    Preferences,
    DriverSettings,
    Details,
}

/// The layout tabs: switching, ordering, creating, renaming and plotting layouts: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum LayoutMsg {
    /// The notice redraw allows the next frame to build the scene.
    Settled,
    /// Switch to a named layout ("Model" or paper space layout name).
    Switch(String),
    /// A click on a layout's tab: opens it, or with Ctrl or Shift selects.
    TabPress(String),
    /// A right click on a layout's tab, whose menu opens.
    TabRightPress(String),
    /// Move a paper layout before/after another paper layout.
    Reorder {
        from: String,
        to: String,
        after: bool,
    },
    /// Create a new paper space layout.
    Create,
    /// Copy the named layout, its page setup and paper-space objects.
    Copy(String),
    /// Copy these layouts in one step.
    CopyMany(Vec<String>),
    /// Open the named layout's page setup.
    PageSetup(String),
    /// Open the page setup of `clicked`, for all the layouts `all`.
    PageSetupMany { clicked: String, all: Vec<String> },
    /// Plot the named layout.
    Plot(String),
    /// Open Print All with these layouts ticked.
    PlotMany(Vec<String>),
    /// Go to the layout and write it to a drawing of its own.
    Export(String),
    /// Ask for a folder and write each of these layouts to a drawing in it.
    ExportMany(Vec<String>),
    /// The folder for the layouts of the drawing with the id `tab`.
    ExportTo {
        tab: u64,
        layouts: Vec<String>,
        folder: std::path::PathBuf,
    },
    /// One layout of an export is done; the next one starts.
    ExportStep,
    /// Delete the named paper space layout (Model cannot be deleted).
    Delete(String),
    /// Delete these paper space layouts in one step.
    DeleteMany(Vec<String>),
    /// Begin inline rename for the given layout tab.
    RenameStart(String),
    /// Live-update the rename text input buffer.
    RenameEdit(String),
    /// Commit the rename (Enter pressed in the text input).
    RenameCommit,
    /// Cancel an in-progress rename (Escape).
    RenameCancel,
    /// Template drawing read off the UI thread for `-LAYOUT TEMPLATE`.
    TemplateLoaded {
        tab_id: u64,
        path: String,
        pattern: String,
        result: Result<Box<document::Document>, String>,
    },
}

/// The drawing tabs and their context menu: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum DocTabMsg {
    /// Drawing tab currently under the pointer; controls integrated close affordance.
    Hover(Option<usize>),
    /// Open or close the tab bar's ☰ menu; with a tab index, also switch to
    /// that tab (a pick from the menu).
    Menu(bool, Option<usize>),
    /// The pointer has rested on tab `usize` (hover generation `u64`): list
    /// its layouts if it is still there.
    LayoutsSettled(usize, u64),
    /// Close a tab's layouts list.
    LayoutsClose,
    /// Switch to drawing tab `usize` and its layout `String`.
    Layout(usize, String),
    /// Save every drawing that already has a file path.
    SaveAll,
    /// Close every non-Start drawing tab.
    CloseAll,
    /// Close every non-Start drawing tab except the given one.
    CloseOthers(usize),
    /// Copy the saved drawing's absolute path to the system clipboard.
    CopyFullPath(usize),
    /// Reveal the saved drawing in the platform file manager.
    OpenFileLocation(usize),
}

/// The selection options: highlight, preview, cycling and the filter list: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum SelectionMsg {
    /// Change Selection Area indicator toggle (SELECTIONAREA).
    AreaToggled(bool),
    /// Change Selection Area opacity percentage (0–100, SELECTIONAREAOPACITY).
    OpacityChanged(u8),
    HighlightOpacityChanged(u8),
    HighlightWidenChanged(u8),
    HaloWidthChanged(u8),
    /// Change Window selection color ACI index (0 = Theme Primary, 1..=255 = ACI).
    WindowColorChanged(u8),
    /// Change Crossing selection color ACI index (0 = Theme Success, 1..=255 = ACI).
    CrossingColorChanged(u8),
    /// Change Selection Highlight color ACI index (0 = Theme Primary, 1..=255 = ACI).
    HighlightColorChanged(u8),
    /// Change the hover (rollover) highlight color ACI index (0 = default orange).
    HoverColorChanged(u8),
    /// Change the TRIM removal highlight color ACI index (0 = default red).
    TrimColorChanged(u8),
    /// Toggle the solid selection highlight (SELECTIONEFFECT).
    EffectToggled(bool),
    /// Toggle rollover preview while no command is running (SELECTIONPREVIEW bit 1).
    PreviewIdleToggled(bool),
    /// Toggle rollover preview during a command (SELECTIONPREVIEW bit 2).
    PreviewCommandToggled(bool),
    /// Toggle selection cycling from Options; the status-bar pill toggles the same flag.
    CyclingChanged(bool),
    /// Make every entity type selectable again (clear the filter).
    FilterSelectAll,
    /// Exclude every present entity type from selection.
    FilterClearAll,
}

/// Saving: the save dialog, the outcome and a file in use: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum SaveMsg {
    File,
    As,
    // ── Custom Save-As dialog ─────────────────────────────────────────────
    DialogFormatChanged(String),
    DialogPreviewReady(u64, Result<Vec<String>, String>),
    DialogToggleWarnings,
    DialogIfccadCbor(bool),
    DialogIfccadCompression(bool),
    DialogFilenameChanged(String),
    DialogConfirm,
    DialogCancel,
    /// Destination picked in the native OS save dialog (`None` = cancelled).
    DialogPathPicked(Option<std::path::PathBuf>),
    /// Change the automatic-save interval in minutes; 0 disables it (SAVETIME).
    TimeChanged(i32),
    /// Native background save/autosave completed.
    #[cfg(not(target_arch = "wasm32"))]
    Finished(SaveOutcome),
    /// Retry the failed save after the other application releases the file.
    #[cfg(not(target_arch = "wasm32"))]
    FileInUseRetry,
    /// Choose a different destination for the failed save.
    #[cfg(not(target_arch = "wasm32"))]
    FileInUseSaveAs,
    /// Cancel the failed save and any pending close/quit continuation.
    #[cfg(not(target_arch = "wasm32"))]
    FileInUseCancel,
}

/// The recovery prompt for a damaged drawing: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum RecoveryMsg {
    Close,
    Attempt,
    Decline,
    SaveAs,
    ShowLog,
    /// Drawing Recovery: open this recovery copy in a tab of its own.
    CopyOpen(std::path::PathBuf),
    /// Drawing Recovery: delete this recovery copy.
    CopyDelete(std::path::PathBuf),
}

/// The point style dialog: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum PointStyleMsg {
    // ── Point Style (DDPTYPE) dialog ──────────────────────────────────────
    /// Set the full PDMODE value from a glyph-grid cell.
    SetMode(i16),
    /// Choose size mode: `true` = relative to screen (PDSIZE < 0), `false` =
    /// absolute units (PDSIZE > 0).
    SizeRelative(bool),
    /// Edit the point-size text field (magnitude only).
    SizeInput(String),
    /// Commit the point-size text field to the header with the current sign.
    ApplySize,
    /// Apply the point-size field and close the dialog (OK button).
    Ok,
}

/// The ViewCube's snaps and nudges: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum ViewCubeMsg {
    Snap(crate::scene::CubeRegion),
    /// World-frame view snap from a compass cardinal (N/E/S/W), bypassing the
    /// UCS so the compass stays world-aligned.
    SnapWorld(crate::scene::CubeRegion),
    /// ViewCube home button → jump to the default isometric view.
    Home,
    /// ViewCube lock button → turn the 2D lock of this drawing on or off.
    PlanLock(bool),
    /// ViewCube roll arrow → roll the view 90° (true = clockwise).
    Roll(bool),
    /// ViewCube nudge triangle → tip / spin the view 90°.
    Nudge(crate::scene::NudgeDir),
    /// ViewCube-local cursor movement, tagged with the floating viewport that
    /// owned the overlay when the event was produced (`None` = Model layout).
    CursorMoved(iced::Point, Option<document::Handle>),
    /// WCS/UCS selector under the cube — empty string = World.
    SetViewcubeUcs(String),
}

/// The automation bridge: requests, steps, captures and its setup: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum ControlMsg {
    Request(Envelope),
    Step(String, Box<crate::ui::message::Message>),
    TaskDone(String),
    Screenshot(String, Option<iced::window::Screenshot>),
    /// Completion result from an off-UI-thread `capture` worker (`renderer: "gpu"` / `"cpu"`).
    OffscreenCaptureDone(Result<serde_json::Value, serde_json::Value>),
    /// A frame has been drawn (or the anti-hang timer expired) for a parked
    /// `capture` request: take the screenshot now, so it shows the latest
    /// state instead of the previous frame (C11).
    CaptureFrame {
        redrew: bool,
    },
    /// What a `dialog_inspect` request found in the dialog: its result.
    DialogInspected(serde_json::Value),
    Toggle,
    /// Copy a ready-to-paste MCP client config for this install (#2401).
    CopySetup,
}

/// The grip options and the grip menu: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum GripMsg {
    /// Change Grip size in pixels (1–25, GRIPSIZE).
    SizeChanged(u8),
    /// Change Unselected Grip color ACI index (0 = Theme Primary, 1..=255 = ACI, GRIPCOLOR).
    ColorChanged(u8),
    /// Change Selected/Hot Grip color ACI index (0 = Theme Danger, 1..=255 = ACI, GRIPHOT).
    HotChanged(u8),
    /// Change Hover/Warm Grip color ACI index (0 = Theme Primary Strong, 1..=255 = ACI, GRIPHOVER).
    HoverChanged(u8),
    /// Change the selected-object count past which grips stop being drawn
    /// (0..=32767, 0 = no limit, GRIPOBJLIMIT).
    ObjectLimitChanged(i32),
    /// User picked an item in the multi-functional grip popup menu —
    /// the index is into `grip_popup.items`.
    MenuPick(usize),
    /// Timer pulse while the cursor is dwelling on a grip; drives the
    /// dwell-to-popup transition without requiring further mouse motion.
    DwellTick,
}

/// Plugins: their dialogs, panels, frames and runs, and the plugin manager: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum PluginMsg {
    /// A pump tick for the active custom-grip drag (API v11): collects at
    /// most one outstanding move answer, sends the newest parked point when
    /// the channel is free, and reschedules itself while the drag lives.
    #[cfg(not(target_arch = "wasm32"))]
    GripPump,
    /// Result of a plugin-requested file or folder picker
    /// (`ModuleEvent::PluginFileDialog` / `PluginFolderDialog`).
    /// `path` is `None` when the user cancels. On `Some`, the host dispatches
    /// `"<command> <path>"` to the plugins with original case preserved.
    FileDialogResult {
        command: String,
        path: Option<std::path::PathBuf>,
    },
    /// The window drew while a plugin command waited for it, or for the
    /// first time since it drew none in time: a command may run (#3650).
    FrameDrawn,
    /// The window drew nothing while a plugin command waited for it: the
    /// command runs, and the next ones do not wait.
    FrameTimeout,
    /// Run the plugin command that waited for a frame.
    FrameResume,
    /// The plugin of the command running beside the window sent something,
    /// or the check interval passed: serve it (#3650).
    RunWake,
    /// Ask the plugin command running beside the window to stop.
    RunCancel,
    /// A plugin that was asked for its title blocks sent something, or the
    /// check interval passed: serve it.
    SheetSetupsWake,
    /// The question with this number has waited long enough for its answers.
    SheetSetupsLate(u64),
    // ── Plugin Manager window ───────────────────────────────────────────
    ManagerOpen,
    #[allow(dead_code)]
    ManagerClose,
    // ── Plugin marketplace (install from a linked repo's releases) ─────────
    /// Edit the add-repository text field.
    RepoInput(String),
    /// Filter installed and available plugin cards.
    SearchInput(String),
    /// Link the repository currently in the text field.
    RepoAdd,
    /// Unlink a repository.
    RepoRemove(String),
    /// The curated registry was fetched.
    RegistryFetched(Result<Vec<crate::plugin_catalog::RegistryEntry>, String>),
    /// Retry the curated registry request after a connection failure.
    RegistryRetry,
    /// Expand or collapse raw registry error details.
    RegistryErrorDetailsToggle,
    /// Copy registry URL, platform, version, and raw error details.
    RegistryCopyDiagnostics,
    /// Installable releases and manifest API versions fetched for `owner/repo`.
    ReleasesFetched(
        String,
        Result<Vec<crate::plugin_catalog::ReleaseInfo>, String>,
    ),
    /// Choose a release tag for a repo (`repo`, `tag`).
    ReleaseSelect(String, String),
    /// Select a plugin source and show its GitHub README in the detail pane.
    ReadmeSelect(String),
    /// A GitHub README fetch finished (`repo`, Markdown or error).
    ReadmeFetched(String, Result<String, String>),
    /// Install the selected release of `owner/repo`.
    Install(String),
    /// Install a specific newer release from an installed plugin card.
    Update(String, String),
    /// Result of installing `owner/repo`: the plugin id, or an error message.
    Installed(String, Result<String, String>),
    /// Quit (asking about unsaved drawings) and start the app again.
    Restart,
    /// Delete an installed plugin's folder (effective next restart).
    Uninstall(String),
    /// Record user consent for a third-party plugin's shown SHA-256 in `plugin.lock.json` (loads on restart).
    Approve {
        id: String,
        expected_sha256: String,
    },
    /// Back up an unreadable/corrupt `plugin.lock.json` and start a fresh lockfile.
    LockfileReset,
    /// Keep unapproved third-party plugins blocked and dismiss the consent prompt.
    ConsentDismiss,
    /// Enable (`true`) or disable (`false`) the plugin with this id.
    SetPluginEnabled(String, bool),
}

/// Object snaps: the override menu, the marker and angle options and the snap list: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum SnapMsg {
    /// Pick from the one-shot snap override menu (Shift+RMB): only this
    /// snap applies to the next point pick, then the configuration restores (#337).
    OverridePick(crate::snap::SnapType),
    /// Mid Between 2 Points from the snap menu: modal 2-pick modifier over
    /// the active point prompt.
    OverrideMtp,
    OverrideFrom,
    /// Tracking (TK) from the snap menu: a chain of tracked points.
    OverrideTracking,
    /// Temporary track point (TT) from the snap menu.
    OverrideTemporaryTracking,
    /// Snap Overrides ▸ None: the next pick ignores object snaps.
    OverrideNone,
    MarkerColorChanged(String),
    /// Change the object-snap marker size in pixels (1–20, SNAPMARKERSIZE).
    MarkerSizeChanged(u8),
    /// Edit the drafting rotation field; parsed when it holds a valid angle (SNAPANG).
    AngleInputChanged(String),
    /// Timer pulse while a deferred object-snap pass is queued; fires when
    /// the cursor has been still long enough for the full snap on large
    /// drawings.
    DwellTick,
    /// Enable all snap modes.
    SelectAll,
    /// Disable all snap modes.
    ClearAll,
}

/// Tables: row picks, the cell editor, table styles and the insert dialog: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum TableMsg {
    RowPick(usize),
    EditorClick(iced::Point),
    /// Toggle the expanded colour palette of a cell colour field.
    ColorMore(&'static str),
    // ── DATAEXTRACTION ────────────────────────────────────────────────────
    InsertStyle(String),
    /// Insert Table's button to the Table Style dialog.
    InsertManageStyles,
    InsertField(crate::ui::window::annotation_data::TableInsertField),
    InsertApply,
    /// Ctrl+V over selected table cells: the clipboard text.
    CellsPaste(Option<String>),
}

/// The operating-system windows tool dialogs open in: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum OsWindowMsg {
    /// A window was fully closed (fires after `window::close()` is called).
    Closed(window::Id),
    /// Desktop: a window of its own's "back to the main window" button.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Return(window::Id),
    /// Desktop: Esc or Enter in a window of its own, by shortcut name.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Key(window::Id, String),
    /// Desktop: a window other than the main one was resized or moved.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Resized(window::Id, f32, f32),
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Moved(window::Id, iced::Point),
    /// A window of its own opened on, or moved to, a screen of this scale.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Scale(window::Id, f32),
}

/// The block editor: switching blocks, its picker, its settings and leaving it: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum BlockEditMsg {
    ChangesSave,
    ChangesDiscard,
    ChangesCancel,
    PickerName(String),
    PickerSelect(String),
    PickerListScrolled(crate::ui::list_keys::ListView),
    PickerApply,
    /// Switch to an already-open BEDIT block tab.
    Switch(String),
}

/// The web build's browser events: fonts, files, clipboard, recent files, links and autosaves: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum WebMsg {
    /// Web: a per-script font finished fetching — `Ok(bytes)` or `Err(reason)`.
    FontLoaded(
        crate::scene::text::web_font::Script,
        Result<Vec<u8>, String>,
    ),
    /// Completion of the UI renderer's runtime font registration.
    UiFontLoaded(crate::scene::text::web_font::Script, Result<(), String>),
    /// Web only: a drawing dragged onto the page — the DOM drop listener has
    /// already read the bytes; this opens through the web-picker flow (#344).
    /// The third field tags an autosave-restore file with its snapshot key so
    /// the snapshot is deleted only when this exact open succeeds.
    #[cfg(target_arch = "wasm32")]
    FileDropped(String, Vec<u8>, Option<String>, bool),
    /// Web only: Ctrl+V captured by a focused text field, whose iced-internal
    /// paste is inert there — read the async clipboard instead (#346).
    FieldPaste,
    /// Web only: clipboard text arrived for a focused field — replay it as
    /// synthetic keystrokes on the canvas.
    FieldPasteText(Option<String>),
    /// Web only: Ctrl+C captured by a focused text field — collect the
    /// focused input's text via a widget operation.
    FieldCopy,
    /// Web only: the focused field's text — write it to the clipboard.
    FieldCopyText(Option<String>),
    #[cfg(target_arch = "wasm32")]
    FileOpened(u64, crate::loader::WebOpenOutcome),
    #[cfg(target_arch = "wasm32")]
    FileCached(u64, crate::loader::WebOpenOutcome, Result<(), String>),
    /// Web: an asynchronous OPFS copy written after Save is ready for recents.
    #[cfg(target_arch = "wasm32")]
    RecentStored(Result<std::path::PathBuf, String>),
    /// Web: the `?file=` boot deep link settled — its bytes entered the
    /// guarded open queue, or a notice/error text for the command line
    /// (recent copy missing, refused or failed fetch).
    #[cfg(target_arch = "wasm32")]
    LinkSettled(crate::io::web_link::LinkOutcome),
    /// Web: the boot scan finished — these autosave snapshots are newer than
    /// the drawings' last saved copies (newest first).
    #[cfg(target_arch = "wasm32")]
    AutosavesScanned(Result<Vec<crate::io::web_autosave::WebAutosaveEntry>, String>),
    /// Web: restore the offered autosave snapshot into a recovered tab.
    #[cfg(target_arch = "wasm32")]
    AutosaveRestore,
    /// Web: restore EVERY pending autosave snapshot — each is read and
    /// enqueued through the guarded open queue with its own key (the poll
    /// opens them sequentially); a snapshot is still consumed only after its
    /// own open succeeds.
    #[cfg(target_arch = "wasm32")]
    AutosaveRestoreAll,
    /// Web: delete the offered autosave snapshot (and offer the next, if any).
    #[cfg(target_arch = "wasm32")]
    AutosaveDiscard,
    /// Web: close the restore prompt WITHOUT deleting the offered snapshot
    /// (Escape/✕): it is simply re-offered on the next boot. Only the
    /// Discard button deletes.
    #[cfg(target_arch = "wasm32")]
    AutosaveDefer,
    /// Web: the offered snapshot's bytes are in; queue them for the guarded
    /// open poll. The OPFS copy is consumed only once that open succeeds.
    #[cfg(target_arch = "wasm32")]
    AutosaveBytes(String, String, Result<Vec<u8>, String>),
    /// Web: one autosave round finished for all dirty tabs (serially).
    #[cfg(target_arch = "wasm32")]
    AutosaveSnapshotFinished(Result<(), String>),
    /// Web viewport capture completed; serialize and download the drawing.
    #[cfg(target_arch = "wasm32")]
    SaveScreenshot {
        tab_id: u64,
        filename: String,
        ext: String,
        version: document::DxfVersion,
        bounds: Option<iced::Rectangle>,
        screenshot: Option<iced::window::Screenshot>,
    },
    /// Web SAVE: the serializer worker (or the inline fallback) produced the
    /// drawing bytes; download them and finish the save bookkeeping. The
    /// epoch/revision/camera markers snapshot the tab when serialization
    /// started — the web counterpart of native's `snapshot_is_current`, so a
    /// save that raced user edits does not wipe the newer dirty flag.
    #[cfg(target_arch = "wasm32")]
    SaveSerialized {
        tab_id: u64,
        filename: String,
        autosave_key: String,
        version: document::DxfVersion,
        geometry_epoch: u64,
        edit_revision: u64,
        camera_generation: u64,
        result: Result<Vec<u8>, String>,
    },
    /// Web SAVE with the File System Access API: the showSaveFilePicker
    /// promise settled. The picker ran in the save-confirm handler — the
    /// user-gesture moment — because the serialization that follows may
    /// outlast the transient-activation window; the retained handle (kept
    /// in io::fs_access's tab-keyed registry, since a JsValue handle cannot
    /// ride in a Send Message) is written to later without needing a
    /// gesture. `Ok(Some(name))` = destination chosen (`name` is its real,
    /// possibly renamed name); `Ok(None)` = the user dismissed the picker
    /// (cancel the save, like desktop); `Err` = the picker itself failed
    /// (fall back to the legacy download).
    #[cfg(target_arch = "wasm32")]
    SaveHandlePicked {
        tab_id: u64,
        filename: String,
        ext: String,
        version: document::DxfVersion,
        picked: Result<Option<String>, String>,
    },
    /// Web SAVE in-place completion: the retained FS Access handle's
    /// createWritable write settled (on failure the task already fell back
    /// to a download); run the shared save bookkeeping, including the OPFS
    /// recent-copy store the download path performs. Same race-guard
    /// markers as `WebSaveSerialized`.
    #[cfg(target_arch = "wasm32")]
    SaveWritten {
        tab_id: u64,
        filename: String,
        autosave_key: String,
        version: document::DxfVersion,
        geometry_epoch: u64,
        edit_revision: u64,
        camera_generation: u64,
        result: Result<(), String>,
        bytes: Vec<u8>,
    },
    /// Web WBLOCK: the serializer worker (or the inline fallback) produced
    /// the block document bytes; download them under `filename`, then run
    /// the same command-line bookkeeping as `WblockWriteFinished`.
    #[cfg(target_arch = "wasm32")]
    WblockSerialized {
        block_name: String,
        path: std::path::PathBuf,
        filename: String,
        result: Result<Vec<u8>, String>,
    },
    /// Web SAVEALL round completion: one entry per tab serialized on the
    /// worker (or the inline fallback). Downloads fire per entry; dirty
    /// flags clear only for tabs whose serialized snapshot is still current
    /// (the same race guard a single web Save uses).
    #[cfg(target_arch = "wasm32")]
    SaveallSerialized {
        skipped: usize,
        results: Vec<WebSaveallEntry>,
    },
    /// Web ARCHIVE/ETRANSMIT completion: the serializer worker (or the
    /// inline fallback) produced the drawing bytes; assemble the transmittal
    /// ZIP from the dependencies collected at command time, download it and
    /// report — including the skipped-dependency lines.
    #[cfg(target_arch = "wasm32")]
    ArchiveSerialized {
        cmd: String,
        zip_name: String,
        filename: String,
        deps: Vec<(String, Vec<u8>)>,
        skipped: Vec<String>,
        warnings: Vec<String>,
        result: Result<Vec<u8>, String>,
    },
}

/// Dragging, resizing and measuring the modal windows: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum ModalMsg {
    /// Title-bar pressed: begin dragging the active modal.
    Grab,
    /// Cursor moved while dragging the modal title bar.
    DragMove(iced::Point),
    /// Title-bar released: stop dragging.
    DragRelease,
    /// Grab the resizable modal's corner grip (a drag resizes it).
    ResizeGrab,
    /// The shared modal body finished layout at this size.
    ContentResized(iced::Size),
}

/// Renaming a style in a style manager: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum StyleRenameMsg {
    /// The widget focused after a click while a style rename is open.
    Focus(Option<iced::advanced::widget::Id>),
    // Shared inline-rename messages for every style manager. `StyleKind`
    // routes the commit to the right backing store.
    Start(StyleKind, String),
    Edit(String),
    Commit(StyleKind),
    Cancel,
}

/// The prompt for a drawing changed outside the application: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum ExternalChangeMsg {
    /// Reload the externally changed drawing and discard local edits.
    #[cfg(not(target_arch = "wasm32"))]
    Reload,
    /// Keep local edits but choose a different destination.
    #[cfg(not(target_arch = "wasm32"))]
    SaveAs,
    /// Replace the externally changed disk copy with the local drawing.
    #[cfg(not(target_arch = "wasm32"))]
    Overwrite,
    /// Cancel the conflicted save and any pending close/quit continuation.
    #[cfg(not(target_arch = "wasm32"))]
    Cancel,
}

/// The geometric tolerance dialog: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum ToleranceDialogMsg {
    /// One structured feature-control-frame field changed.
    Field(crate::ui::window::geometric_tolerance::Field),
    /// One structured feature-control-frame option changed.
    Toggle(crate::ui::window::geometric_tolerance::Toggle),
    /// Apply edits without closing the structured editor.
    Apply,
    /// Commit edits or continue to insertion-point placement.
    Ok,
}

/// The block editor's cycling order list: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum BlockCycleMsg {
    Select(usize),
    ListScrolled(crate::ui::list_keys::ListView),
    Enable(usize, bool),
    Move(usize, bool),
    Apply,
}

/// The block editor's action bars: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum BlockActionBarMsg {
    Select(document::Handle),
    Edit(document::Handle),
    Move(document::Handle, iced::Vector),
    Hide(document::Handle),
}

/// The update check and its notice: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum UpdateMsg {
    /// GitHub releases API returned a result. `Some(version)` means a
    /// newer release exists; we open the update-notice window.
    CheckResult(Option<crate::io::update_check::UpdateInfo>),
    /// CHECKFORUPDATES' answer: shown at once, and reported when there is
    /// nothing newer.
    CheckManual(Option<crate::io::update_check::UpdateInfo>),
    /// User dismissed the update-notice window.
    NoticeClose,
    /// User clicked the "Open release page" button — opens the GitHub
    /// release URL in the OS default browser and closes the notice.
    NoticeOpenRelease,
    /// User clicked "Install Update": download the release file and put
    /// it in place.
    NoticeInstall,
    /// The download finished: `Ok(true)` the installer runs, `Ok(false)`
    /// the new program starts next time.
    Installed(Result<bool, String>),
}

/// The recent drawings list on the Start page: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum RecentMsg {
    /// Drop a path from the recent-documents list.
    Remove(std::path::PathBuf),
    /// Drop every unpinned document from the recent list.
    ClearUnpinned,
    /// Pin a recent document to the top of the list, or unpin it.
    TogglePin(std::path::PathBuf),
    /// Live edit of the recent-limit input box (not applied until Enter).
    LimitInput(String),
    /// Recent-file DWG preview thumbnails decoded on a background thread.
    ThumbsLoaded(Vec<(std::path::PathBuf, Option<iced::widget::image::Handle>)>),
}

/// The drawing tabs: new, switch, reorder and close: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum TabMsg {
    // ── Document tabs ──────────────────────────────────────────────────────
    /// Create a new empty document tab.
    New,
    /// Switch to the given tab index.
    Switch(usize),
    /// Move a drawing tab before/after another drawing tab.
    Reorder {
        from: usize,
        to: usize,
        after: bool,
    },
    /// Detach the drawing tab with this stable document id into its own peer OS window.
    #[cfg(not(target_arch = "wasm32"))]
    Detach(u64),
    /// Re-attach a detached drawing tab back into the main window's tab bar.
    #[cfg(not(target_arch = "wasm32"))]
    Reattach {
        tab_id: u64,
        insert_before: Option<usize>,
    },
    /// User dragged a drawing tab vertically past the tear-out threshold off the tab bar.
    #[cfg(not(target_arch = "wasm32"))]
    TearOut {
        from_idx: usize,
        grab_offset: iced::Point,
    },
    /// Close the tab with this document id. Carries the stable id, not a
    /// vector index: iced dispatches every message built from one view
    /// snapshot before rebuilding it, so an index captured alongside other
    /// messages can already be stale (and point at a different tab) by the
    /// time it is handled.
    Close(u64),
}

/// Picking a raster image to attach or embed: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum ImageMsg {
    // ── Raster Image ──────────────────────────────────────────────────────
    /// Open file-picker dialog for IMAGE command (async).
    Pick,
    /// Native file-picker path for IMAGE/IMAGEATTACH before worker decode.
    #[cfg(not(target_arch = "wasm32"))]
    PathPicked(Result<std::path::PathBuf, String>),
    /// Worker read/decode result for IMAGE/IMAGEATTACH/ATTACH/drop.
    AttachRead(
        u64,
        u64,
        Result<(std::path::PathBuf, ocs_model::media::image_source::DecodedImage), String>,
    ),
    /// Result of the image file picker + pixel dimension decode.
    PickResult(Result<(std::path::PathBuf, u32, u32), String>),
    /// Open file-picker dialog for IMAGEEMBED command (async).
    EmbedPick,
    /// Native file-picker path for IMAGEEMBED before worker read/decode.
    #[cfg(not(target_arch = "wasm32"))]
    EmbedPathPicked(Result<std::path::PathBuf, String>),
    /// Worker read/decode result for IMAGEEMBED.
    EmbedRead(u64, u64, Result<crate::io::ole_embed::EmbeddedImage, String>),
    /// Result of the embedded-image picker: bytes prepared for an OLE2FRAME.
    EmbedPickResult(Result<crate::io::ole_embed::EmbeddedImage, String>),
    /// Worker result for IMAGEBIND.
    BindRead(Box<ImageBind>),
}

/// What the worker of IMAGEBIND gives back.
#[derive(Debug, Clone)]
pub struct ImageBind {
    /// The drawing, and its generation when the worker started.
    pub tab_id: u64,
    pub generation: u64,
    /// Every image of the drawing was asked for, not the selected ones.
    pub all: bool,
    /// What to say about the images that the worker did not get.
    pub left: Vec<String>,
    pub outcome: crate::io::image_store::Outcome,
}

/// Picking a PDF to attach or import: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum PdfMsg {
    // ── PDF Underlay ──────────────────────────────────────────────────────
    /// Open file-picker dialog for PDFATTACH command (async).
    AttachPick,
    /// PDFIMPORT File: pick the PDF to import.
    ImportPick,
    ImportPickResult(Result<(std::path::PathBuf, std::sync::Arc<Vec<u8>>), String>),
    /// Result of the PDFATTACH file picker.
    AttachPickResult(Result<(std::path::PathBuf, std::sync::Arc<Vec<u8>>), String>),
}

/// The status bar: its drafting aids, popups and the units, scales and angles it sets: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum StatusBarMsg {
    /// F6 / UCSDETECT: toggle the dynamic UCS.
    ToggleDynamicUcs,
    /// Toggle the global snap on/off (OSNAP button body click).
    ToggleSnapEnabled,
    /// Toggle 3D object snap on/off — F4.
    ToggleSnap3dEnabled,
    /// Toggle grid-snap on/off — F9 / SNAP status-bar button.
    ToggleGridSnap,
    /// Enable or disable isometric drafting.
    ToggleIsometricDrafting,
    /// Select one isometric drafting axis pair.
    SetIsoPlane(crate::ui::prefs::IsoPlane),
    /// Advance Left → Top → Right, enabling isometric drafting if necessary.
    CycleIsoPlane,
    /// Toggle grid display in the viewport — F7 / GRID status-bar button.
    ToggleGrid,
    /// Toggle orthogonal drawing constraint — F8 / ORTHO status-bar button.
    ToggleOrtho,
    /// Toggle LWDISPLAY header flag — LWT status-bar button.
    ToggleLineweightDisplay,
    /// Toggle polar-angle constraint — F10 / POLAR status-bar button.
    TogglePolar,
    /// Set polar tracking angle increment (POLAR picker / right-click cycle).
    SetPolarAngle(f32),
    /// Open/close the polar-tracking angle picker (POLAR pill caret).
    TogglePolarPopup,
    /// Close the polar-tracking angle picker.
    ClosePolarPopup,
    /// Set the model-space annotation scale (CANNOSCALE equivalent).
    SetAnnotationScale(String),
    /// Set the active viewport's custom_scale (paper space).
    SetViewportScale(String),
    /// Text of the scale menu's own-scale field.
    ViewportScaleInput(String),
    /// Give the viewport the scale typed in the scale menu.
    SubmitViewportScale,
    ToggleAnnotationVisibility,
    ToggleAnnotationAutoAdd,
    /// Status bar: toggle the display lock of the entered or selected viewports.
    ToggleViewportLock,
    /// Toggle the scale picker popup open/closed.
    ToggleScalePopup,
    /// Close the scale picker popup.
    CloseScalePopup,
    /// Toggle the leftmost hamburger's Model/layout list dropdown.
    ToggleLayoutList,
    /// Close the Model/layout list dropdown.
    CloseLayoutList,
    /// Cycle the coordinate readout mode ($COORDS): static → live → polar.
    CycleCoordsMode,
    /// Toggle the status-bar customization menu open/closed.
    ToggleStatusBarMenu,
    /// Close the status-bar customization menu.
    CloseStatusBarMenu,
    /// Show/hide a single status-bar pill.
    ToggleStatusPill(crate::ui::statusbar::statusbar_config::StatusPill),
    /// Show or hide the workspace's name beside the Workspace Switching
    /// gear.
    ToggleWorkspaceLabel,
    /// Toggle whether entity transparency is shown on screen.
    ToggleTransparencyDisplay,
    /// Toggle the Quick Properties floating panel.
    ToggleQuickProperties,
    /// Turn the tooltip with an object's properties on or off.
    ToggleRolloverTips,
    /// Toggle selection cycling for overlapping objects.
    ToggleSelectionCycling,
    /// Toggle press-and-drag lasso selection (PICKAUTO bit 4).
    ToggleLasso,
    /// Toggle the selection-filter type picker open/closed.
    ToggleSelectionFilterPopup,
    /// Close the selection-filter type picker.
    CloseSelectionFilterPopup,
    /// Include/exclude an entity type from interactive selection.
    ToggleSelectionFilterType(String),
    /// Turn one kind of sub-object pick (a SELECTIONMODES bit) on or off.
    ToggleSubObjectPicks(u8),
    /// Toggle the drawing-units picker open/closed.
    ToggleUnitsPopup,
    /// Close the drawing-units picker.
    CloseUnitsPopup,
    /// Set the drawing units (INSUNITS) for the active drawing.
    SetDrawingUnits(i16),
    /// LUNITS — how lengths are written, from the status-bar units button.
    SetLinearFormat(i16),
    /// Toggle the Isolate pill's action menu open/closed.
    ToggleIsolatePopup,
    /// Close the Isolate action menu.
    CloseIsolatePopup,
    /// Toggle dynamic input overlay (F12).
    ToggleDynInput,
    /// Toggle object snap tracking (F11).
    ToggleOTrack,
    /// Toggle an individual snap mode (from popup row click).
    ToggleSnap(crate::snap::SnapType),
    /// Open / close the OSNAP popup (▾ arrow click).
    ToggleSnapPopup,
    /// Close the OSNAP popup (click-catcher outside the panel).
    CloseSnapPopup,
}

/// Which panels, tabs and bars the window shows: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum PanelsMsg {
    /// Toggle the navigation cube (NAVVCUBE).
    ShowViewCubeChanged(bool),
    /// Turn the cube with the UCS, or keep it to the world (NAVVCUBEORIENT).
    ViewCubeFollowsUcs(bool),
    /// Toggle the UCS icon (UCSICON).
    ShowUcsIconChanged(bool),
    /// Change when solid history is shown in the current drawing (SHOWHIST).
    ShowHistChanged(i16),
    /// Open or close the active viewport's visual-style flyout.
    ToggleRenderModeMenu(document::entities::ViewportRenderMode),
    ToggleLayers,
    /// Open/focus (or close) the Reference Manager palette.
    ToggleXrefManager,
    /// Toggle the ViewCube 3D gizmo visibility (NAVVCUBE).
    ToggleViewCube,
    /// Toggle the Properties panel visibility (PROPERTIES).
    ToggleProperties,
    /// Toggle the Graphic Attributes panel visibility (GRAPHICATTRIBUTES).
    ToggleGraphicAttributes,
    /// Toggle the document file tabs at the top (FILETAB).
    ToggleFileTabs,
    /// Toggle the layout tabs at the bottom (LAYOUTTAB).
    ToggleLayoutTabs,
    /// The layout tabs in one row that scrolls, or wrapping onto more.
    ToggleLayoutTabsOneRow,
    /// Toggle the floating Table Cell panel.
    ToggleTableCellPanel,
    /// Toggle the floating Hatch panel (HPDLGMODE).
    ToggleHatchPanel,
    /// Toggle clean-screen mode (hide ribbon + side panels).
    ToggleCleanScreen,
    /// Toggle a ribbon dropdown open/closed.
    ToggleRibbonDropdown(String),
    /// Toggle a collapsed ribbon panel's flyout open/closed (by panel title).
    ToggleRibbonPanel(String),
    /// Close any open ribbon dropdown (click-catcher outside the panel).
    CloseRibbonDropdown,
}

/// Opening drawings: the file dialog, recent files, links and folders: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum FileOpenMsg {
    OpenFile,
    /// File picker returned. `Some((path, size_in_bytes))` → start loading;
    /// `None` → user cancelled the dialog (no overlay shown).
    OpenPathPicked(Option<(std::path::PathBuf, u64)>),
    /// Open a path from the Start tab's recent-documents list (skips the
    /// file picker; the path is already known).
    OpenRecent(std::path::PathBuf),
    /// A second launch handed us a drawing to open (single instance). Queued
    /// behind any open already in flight — see `pending_opens`.
    OpenExternal(std::path::PathBuf),
    /// Open a URL in the system browser (start-page intro video, links).
    OpenUrl(String),
    /// User clicked Cancel on the loading overlay. The parser thread keeps
    /// running but its result is discarded.
    OpenCancel,
    /// Reveal one of the application's own folders in the system file manager.
    OpenFolder(String),
}

/// The warnings a save can stop at: objects the target format drops, conversion losses: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum SaveWarningMsg {
    // ── AEC / unsupported-object drop warning (lossy Save-As) ──────────────
    /// Save as the source DWG version so the unsupported objects survive.
    AecDropSameVersion,
    /// Proceed with the chosen target format, dropping the unsupported objects.
    AecDropProceed,
    /// Go back to the Save dialog from the AEC-drop warning.
    AecDropBack,
    /// Save with the converter anyway, accepting the listed losses.
    ConversionLossProceed,
    IfccadAlphaProceed,
    /// Drop the held-back save from the conversion-loss warning.
    ConversionLossBack,
}

/// The unsaved-changes dialog: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum UnsavedDialogMsg {
    // ── Unsaved-changes confirmation dialog ───────────────────────────────
    /// User clicked "Save" in the unsaved-changes dialog.
    Save,
    /// User clicked "Discard" in the unsaved-changes dialog.
    Discard,
    /// User clicked "Cancel" in the unsaved-changes dialog.
    Cancel,
    // ── The list of open drawings shown when the application quits ──
    /// Tick (save) or untick (discard) the drawing with this document id.
    Pick(u64, bool),
    /// Tick every drawing with unsaved changes.
    SaveAll,
    /// Untick every drawing with unsaved changes.
    DiscardAll,
    /// Save the ticked drawings one after the other, drop the rest, then quit.
    Apply,
}

/// STL, STEP and FBX export and OBJ import: the file picked and the job's end: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum ModelExchangeMsg {
    // ── STL export ────────────────────────────────────────────────────────
    /// Trigger STL export: collect meshes and show save dialog.
    StlExport,
    /// Callback after the user picks (or cancels) the STL save path.
    StlExportPath(Option<std::path::PathBuf>),
    StlExportFinished(std::path::PathBuf, Result<(), String>),
    // ── STEP export ───────────────────────────────────────────────────────
    /// Trigger STEP AP214 export: show save dialog.
    StepExport,
    /// Callback after the user picks (or cancels) the STEP save path.
    StepExportPath(Option<std::path::PathBuf>),
    StepExportFinished(std::path::PathBuf, Result<(), String>),
    // ── FBX export ────────────────────────────────────────────────────────
    /// Trigger FBX export: show save dialog.
    FbxExport,
    /// Callback after the user picks (or cancels) the FBX save path.
    FbxExportPath(Option<std::path::PathBuf>),
    FbxExportFinished(std::path::PathBuf, Result<(), String>),
    // ── OBJ import ────────────────────────────────────────────────────────
    /// Trigger OBJ import: show open-file dialog.
    ObjImport,
    /// Callback after the user picks (or cancels) the OBJ file path.
    /// Web never constructs it — the browser handle's bytes are read directly.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    ObjImportPath(Option<std::path::PathBuf>),
    ObjImportFinished(
        u64,
        std::path::PathBuf,
        Result<Vec<document::entities::mesh::Mesh>, String>,
    ),
}

/// Capturing the drawing's thumbnail from a clean frame: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum ThumbnailCaptureMsg {
    /// A clean viewport frame is ready for thumbnail capture.
    Frame,
    /// Restore drawing UI after the compositor screenshot is captured.
    Finished,
}

/// The first-launch prompt to open .dwg and .dxf files, and its result: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum FileAssociationMsg {
    /// First-launch default-association prompt: user accepted — register this
    /// app as the default handler for .dwg / .dxf.
    Yes,
    /// First-launch default-association prompt: user declined (or "not now").
    No,
    /// Result of the platform default-association call.
    AssocResult(Result<String, String>),
}

/// The Start page: its sections, templates and what it fetched at boot: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum StartPageMsg {
    /// Select which section a narrow (tabbed) Start page shows.
    StartSectionSelect(StartSection),
    /// Open (true) or close the start page's template list.
    StartTemplates(bool),
    /// Patreon supporters fetched at boot for the Start page (name, USD cents).
    PatronsFetched(Result<Vec<(String, i64)>, String>),
    /// Tutorial-playlist videos fetched at boot for the Start page.
    VideosFetched(Result<Vec<VideoEntry>, String>),
    /// GitHub Discussions fetched at boot for the Start page.
    DiscussionsFetched(Result<Vec<DiscussionEntry>, String>),
    /// Set how many recent documents to keep (persisted).
    Limit(usize),
    View(RecentView),
}

/// Pasting: the Ctrl+V routing and the system clipboard reads PASTECLIP, PASTESPEC and PASTEASHYPERLINK start: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum ClipboardMsg {
    /// Ctrl+V. Routed by `update` into an open text editor, the drawing-object
    /// clipboard, or the system text clipboard.
    PasteShortcut,
    /// Which text input held focus when `PasteShortcut` arrived.
    PasteShortcutResolved(PasteFocus),
    /// Completion of the system clipboard read PASTESPEC starts: its text,
    /// its picture and the source a copied range of cells links to.
    PasteSpecial(
        Option<String>,
        Option<crate::io::ole_embed::EmbeddedImage>,
        Option<crate::sys::clipboard_link::SourceLink>,
    ),
    /// The text left on the system clipboard by a copy of objects, hashed.
    OwnCopyText(Option<u64>),
    /// Completion of the system text clipboard read PASTEASHYPERLINK starts.
    PasteAsHyperlink(Option<String>),
    /// Completion of a system text clipboard read requested by PASTECLIP.
    SystemClipboardPaste(SystemClipboardText),
    /// Completion of the clipboard-image read the paste fallback starts when
    /// no text was found — `Some((name, bytes))` attaches the image, `None`
    /// reports the usual unsupported-content error.
    SystemClipboardPasteImage(Option<(String, Vec<u8>)>),
}

/// The single-line TEXT editor: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum TextInlineMsg {
    /// System-clipboard text read for the single-line TEXT editor.
    PasteClip(Option<String>),
    // ── In-place single-line TEXT editor ────────────────────────────────
    /// Text-field input changed.
    Input(String),
    /// A Persian or Arabic character was typed, on the key that has the second
    /// one on an English keyboard.
    TypedKey(char, char),
    /// Commit the editor: create or update the TEXT entity.
    Ok,
}

/// Saving the Block Editor's block under another name: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum BlockSaveAsMsg {
    Name(String),
    Apply,
}

/// The Select Similar settings (SELECTSIMILARMODE): the messages it sends the application.
#[derive(Debug, Clone)]
pub enum SelectSimilarSettingsMsg {
    /// Select Similar settings: flip one SELECTSIMILARMODE bit.
    Toggle(u16),
    Ok,
}

/// The PERF panel: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum PerfMsg {
    /// Copy every line currently retained by the PERF panel.
    Copy,
    /// Clear the PERF panel's retained trace.
    Clear,
}

/// Frame and timer pulses while deferred pointer, hover and Properties work is owed: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum FramePulseMsg {
    /// Timer pulse while a rollover hit-test is queued; fires when the
    /// cursor has been still long enough to safely run the pick.
    HoverDwellTick,
    /// Frame pulse while a coalesced pointer move is owed an answer; runs the
    /// full pass at the position the gate withheld.
    MoveCoalesceTick,
    BoxPreviewTick,
    /// Frame pulse while a huge selection's Properties rebuild is queued, so
    /// the click / box release that committed the selection is not blocked by
    /// the (potentially hundred-millisecond) panel build.
    PropertiesRefreshTick,
    QSelectInputTick,
}

/// The polar picker's custom angle: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum PolarCustomMsg {
    /// Live text edit of the polar picker's custom-angle field.
    Input(String),
    /// Apply the typed custom polar angle (Enter in the picker's field).
    SubmitPolarCustom,
}

/// Undo and redo: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum HistoryMsg {
    Undo,
    Redo,
    UndoMany(usize),
    RedoMany(usize),
}

/// Moving, resizing and raising a tool dialog's frame: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum ToolWindowFrameMsg {
    /// A tool dialog's title bar was pressed: start moving it.
    Grab(ModalKind),
    /// A tool dialog's resize grip, or an edge or corner of its frame, was
    /// pressed: the side that follows the pointer.
    ResizeGrab(ModalKind, iced::window::Direction),
    DragMove(iced::Point),
    DragRelease,
    /// A press on a tool dialog's frame: bring it to the front.
    Raise(ModalKind),
    /// A tool dialog in a window of its own measured again after its
    /// content changed size (see `refit_tool_window`).
    Fitted(ModalKind, iced::Size),
}

/// The shared colour picker window and its colour books: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum ColorWindowMsg {
    /// Open the shared CAD colour picker for a field and its current colour.
    OpenColorWindow(ColorPickTarget, document::types::Color),
    /// Close the colour picker without choosing.
    CloseColorPicker,
    /// Commit the colour chosen in the shared picker, with its `BOOK$NAME`
    /// when it comes from a colour book.
    ColorWindowPick(document::types::Color, Option<String>),
    /// An `.acb` file was read (and, on desktop, copied into the first
    /// colour book folder).
    ColorBookLoaded(Result<crate::ui::color_select::book::ColorBook, String>),
}

/// Picking the file ATTACH, XATTACH and the underlay and point cloud attach commands reference: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum AttachFileMsg {
    // ── XREF ──────────────────────────────────────────────────────────────
    /// Open file-picker dialog for XATTACH command (async).
    XAttachPick,
    /// The same picker for one kind of drawing, by extension ("dwg" or "dxf").
    XAttachPickType(&'static str),
    /// Result of the XATTACH file picker.
    XAttachPickResult(Result<std::path::PathBuf, String>),
    /// ATTACH: pick a drawing, image or PDF to reference.
    AttachPick,
    /// DWFATTACH / DGNATTACH: pick the file (the result goes the ATTACH way).
    UnderlayAttachPick(document::entities::UnderlayType),
    /// POINTCLOUDATTACH: pick the scan or project (the result goes the
    /// ATTACH way).
    PointCloudAttachPick,
    /// Result of the ATTACH file picker.
    AttachPickResult(Result<std::path::PathBuf, String>),
    /// ATTACH's picker returned a file and the file type it was left on.
    AttachPicked(std::path::PathBuf, u32),
}

/// A LANDXMLIMPORT read: the `<CgPoint>` survey points, the TIN surfaces and
/// the alignments,
/// in drawing coordinates (x = easting, y = northing).
#[derive(Debug, Clone, Default)]
pub struct LandXmlData {
    pub points: Vec<[f64; 3]>,
    pub surfaces: Vec<LandXmlSurface>,
    pub alignments: ocs_survey::landxml_read::Alignments,
}

/// A LandXML `<Surface>` TIN definition: its points and faces as given,
/// each face counter-clockwise in plan, `hidden` for an invisible face.
#[derive(Debug, Clone, Default)]
pub struct LandXmlSurface {
    pub name: String,
    pub vertices: Vec<[f64; 3]>,
    pub triangles: Vec<[usize; 3]>,
    pub hidden: Vec<bool>,
}

/// The end of an import or export file pick or read: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum FileImportMsg {
    /// A drawing was picked to import page setups from (`PSETUPIN`).
    PageSetupImportFile(std::path::PathBuf),
    /// Web CENTERLTYPEFILE: the picked .lin/.dnl file's name and text.
    /// `None` = cancelled.
    #[cfg(target_arch = "wasm32")]
    CenterlineLinetypeFilePicked(Option<(String, String)>),
    /// INSERTOBJ: the picture chosen in the Insert Object window.
    InsertObjectResult(Result<crate::io::ole_embed::EmbeddedImage, String>),
    #[cfg(not(target_arch = "wasm32"))]
    DocxDropImport,
    #[cfg(not(target_arch = "wasm32"))]
    DocxDropEmbed,
    #[cfg(not(target_arch = "wasm32"))]
    DocxEmbedReady(
        u64,
        u64,
        crate::ui::window::import_dialogs::ReadTicket,
        Result<crate::io::ole_embed::EmbeddedImage, String>,
    ),
    #[cfg(not(target_arch = "wasm32"))]
    DocxImportPicked(u64, u64, Option<std::path::PathBuf>),
    #[cfg(not(target_arch = "wasm32"))]
    DocxImportReady(
        u64,
        u64,
        crate::ui::window::import_dialogs::ReadTicket,
        Result<(std::path::PathBuf, std::sync::Arc<Vec<u8>>), String>,
    ),
    #[cfg(not(target_arch = "wasm32"))]
    SpreadsheetDropTable,
    #[cfg(not(target_arch = "wasm32"))]
    SpreadsheetDropEmbed,
    #[cfg(not(target_arch = "wasm32"))]
    SpreadsheetTableReady(
        u64,
        u64,
        crate::ui::window::import_dialogs::ReadTicket,
        Result<crate::ui::window::import_dialogs::SpreadsheetDropTable, String>,
    ),
    #[cfg(not(target_arch = "wasm32"))]
    SpreadsheetEmbedReady(
        u64,
        u64,
        crate::ui::window::import_dialogs::ReadTicket,
        Result<crate::io::ole_embed::EmbeddedImage, String>,
    ),
    /// ATTOUT text and the picked output file.
    AttOutSave(String, Option<std::path::PathBuf>),
    /// MASSPROP report and the picked output file.
    MassPropSave(String, Option<std::path::PathBuf>),
    /// OLEEXPORT bytes (native file bytes, optional CSV export bytes) and the picked output file.
    OleExportSave(Vec<u8>, Option<Vec<u8>>, Option<std::path::PathBuf>),
    /// ATTIN file contents, `None` when the picker was cancelled.
    AttInPicked(Option<String>),
    /// Import from File (alignment points): the picked file's text.
    AlignmentPointFilePicked(Option<String>),
    // ── Model import (ACIS/STEP/IGES) ─────────────────────────────────────
    /// Completion of a model import read off the UI thread: the tab it was
    /// started for, that document's generation (the id survives a document
    /// replacement; the generation does not), the file, its format, and the
    /// reader's result.
    ModelImportFinished(
        u64,
        u64,
        String,
        crate::io::model_import::ModelFormat,
        Result<crate::io::model_import::Imported, crate::io::model_import::ImportFailure>,
    ),
    /// Completion of a LANDXMLIMPORT read off the UI thread: the tab it
    /// was started for, that document's generation, the file, and its
    /// survey points and surfaces or why it cannot be read.
    LandXmlImportFinished(u64, u64, String, Result<LandXmlData, String>),
    /// Web LANDXMLIMPORT: the file picked in the browser for the tab and
    /// document generation it was started for, as (name, text); `None` when
    /// the pick was cancelled.
    LandXmlPicked(u64, u64, Option<(String, String)>),
    // ── Picture import (WMF/SVG) ──────────────────────────────────────────
    /// Completion of a WMF or SVG import read off the UI thread: the tab it
    /// was started for, that document's generation, the file (none for SVG
    /// pasted from the clipboard), its format, whether the insertion prompts
    /// place it, and the reader's result.
    PictureImportFinished(
        u64,
        u64,
        Option<String>,
        crate::io::picture_import::PictureFormat,
        bool,
        crate::io::picture_import::PictureRead,
    ),
}

/// The end of work done off the UI thread: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum BackgroundMsg {
    /// A wake-up while background jobs run, so the status bar redraws and
    /// shows (or updates) their pill with nothing else going on.
    JobsPulse,
    LiveMapLook,
    /// The end of a read of a file that a node graph node reads.
    GraphFileRead(Box<FileRead>),
    /// The end of the automation `node_graph` `load` read: the drawing it
    /// was read for, that document's generation, and the file's bytes or
    /// the failure.
    GraphLoadRead(
        u64,
        u64,
        Result<crate::ui::node_graph::LoadedGraph, serde_json::Value>,
    ),
    /// Large projected interaction index finished preparing off the UI thread.
    InteractionIndexReady {
        /// Original request, even if a layer switch replaced the source.
        request: (u64, usize),
        document_generation: u64,
        model_space: Option<u64>,
        tab_id: u64,
        epoch: u64,
        source: usize,
        wires: std::sync::Weak<Vec<crate::scene::WireModel>>,
        index: Option<std::sync::Arc<crate::scene::pick::interaction_index::InteractionIndex>>,
        build_ms: f64,
    },
    /// Completion of a PDF/preview/print job performed outside the UI thread.
    /// The boolean restores the Plot dialog after a preview.
    BackgroundIoFinished(Result<String, String>, bool),
    /// A background worker thread panicked or stopped without reporting a
    /// result. Surfaced on the command line instead of taking the whole
    /// process down with it.
    /// A point cloud read that the drawing started ended: its clouds draw
    /// again with the points.
    /// The end of the worker that drew a zoom step's underlay and OLE
    /// rasters: the drawing it was started for, that document's generation,
    /// and the rasters.
    UnderlayRastersDrawn(u64, u64, Box<crate::scene::ReseedDone>),
    PointCloudRead(crate::scene::model::point_cloud::ReadDone),
    /// The end of the worker that read an automation `embed_image` picture:
    /// the drawing it was started for, that document's generation, and the
    /// read.
    #[cfg(not(target_arch = "wasm32"))]
    EmbedImageRead(u64, u64, Box<EmbedImageRead>),
    /// The end of the worker that read a plugin `SolidOperation::EmbedPicture`
    /// picture: the target drawing, placeholder handle, and decoded image.
    #[cfg(not(target_arch = "wasm32"))]
    PluginEmbedPictureRead(Box<PluginEmbedPictureRead>),
    BackgroundTaskFailed {
        /// Which operation the worker was running (e.g. "STL export").
        context: String,
        /// Panic message (or channel-failure description) from the worker.
        detail: String,
    },
    /// Look for embedded documents saved in their own program.
    OleEditPoll,
    /// Look for attached references changed on disk (XREFNOTIFY).
    XrefNotifyPoll,
    /// An embedded document drawn again after a save: tab id, object.
    OleEditRendered(
        u64,
        document::Handle,
        Result<crate::io::ole_embed::EmbeddedImage, String>,
    ),
}

/// Polls and reports from the platform: the web host, fonts, plugin requests: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum PlatformMsg {
    PollWebControl,
    /// Periodic drain of plugin-to-host requests that arrived outside a host
    /// call (e.g. mutations from the Python REPL).
    #[cfg(not(target_arch = "wasm32"))]
    DrainPluginRequests,
    /// Web: periodic check for per-script fonts a drawing needs but hasn't
    /// fetched yet (#141). Native: never emitted.
    PollWebFonts,
    /// Register a font already held by the shared web store with the UI renderer.
    ApplyWebFont(crate::scene::text::web_font::Script),
    /// The desktop reported (or a poll may have found) a UI-font change.
    UiFontSettingsChanged,
    /// A re-read of the desktop UI font finished.
    UiFontDetected(Option<crate::sys::ui_font::SystemUiFont>),
}

/// The keyboard shortcuts page: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum ShortcutsPanelMsg {
    /// The end of a CUIIMPORT read: the file, and its shortcuts or why it
    /// cannot be read.
    ShortcutsFileRead(String, Result<Vec<(String, String)>, String>),
    /// Open the Keyboard shortcuts page.
    Open,
}

/// The application's windows: opened, resized, asked to close, drawn again: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum WindowMsg {
    /// Draw again a window whose view panicked.
    RetryWindowView(window::Id),
    Resized(f32, f32),
    /// A window opened at this size; the main window's sets the layout as
    /// a resize does.
    Opened(window::Id, f32, f32),
    /// The user clicked the title-bar ✕ (fires before the window closes).
    CloseRequested(window::Id),
    /// Whether the Wayland compositor advertised `xdg-toplevel-drag-v1`.
    #[cfg(not(target_arch = "wasm32"))]
    WaylandToplevelDragSupported(bool),
    /// A platform drag-and-drop session entered `window`.
    #[cfg(not(target_arch = "wasm32"))]
    DragEntered {
        window: window::Id,
        mime_types: Vec<String>,
        position: iced::Point,
    },
    /// A platform drag-and-drop session moved within `window`.
    #[cfg(not(target_arch = "wasm32"))]
    DragMoved {
        window: window::Id,
        position: iced::Point,
    },
    /// A platform drag-and-drop session left `window`.
    #[cfg(not(target_arch = "wasm32"))]
    DragLeft(window::Id),
    /// A platform drag-and-drop payload was dropped onto `window`.
    #[cfg(not(target_arch = "wasm32"))]
    DragDropped {
        window: window::Id,
        mime: String,
        data: Vec<u8>,
        position: iced::Point,
    },
    /// A drag session started via `iced::window::start_drag` finished.
    #[cfg(not(target_arch = "wasm32"))]
    DragFinished(window::DragOutcome),
}

/// Picking a dynamic block's visibility state or lookup entry: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum BlockStatePickMsg {
    /// User picked a dynamic-block visibility state — index into the
    /// visibility dropdown's items.
    VisibilityPick(usize),
    /// The Test Block window's visibility widget picked a state.
    TestVisibilityPick(usize),
    /// The Test Block window's lookup widget picked a table entry.
    TestLookupPick(usize),
}

/// Paper and model space in viewports, and splitting or closing a Model viewport: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum SpaceMsg {
    /// Split the active Model viewport in two. `true` → horizontal divider
    /// (top / bottom); `false` → vertical divider (left / right).
    SplitModelViewport(bool),
    /// Close the active Model viewport, merging it into a neighbour.
    /// Only meaningful when more than one model tile exists.
    CloseModelViewport,
    /// Enter the model-space editing mode inside the given viewport (MSPACE).
    EnterViewport(document::Handle),
    /// Exit MSPACE and return to paper-space editing (PSPACE).
    ExitViewport,
    /// MS command: enter MSPACE for the first available viewport.
    MspaceCommand,
    /// PS command: exit MSPACE (PSPACE).
    PspaceCommand,
}

/// Touch and trackpad gestures: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum GestureMsg {
    /// A touch screen finger event, for multi-finger gestures.
    Touch(iced::touch::Event),
    /// One magnification delta from a trackpad pinch, positive zooming in.
    TrackpadPinch(f32),
}

/// The dynamic block windows: visibility states, lookup and the properties table: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum BlockWindowsMsg {
    Visibility(crate::ui::window::block_visibility::Action),
    Lookup(crate::ui::window::block_lookup::Action),
    PropertiesTable(crate::ui::window::block_properties_table::Action),
    AuthoringPaletteTabSelected(crate::ui::window::authoring_palettes::Tab),
}

/// Changing the selection from the keyboard and menus: select all, similar, invert, delete, draw order: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum SelectionEditMsg {
    /// Ctrl/Cmd+A selects the shown layers while the Layer Manager has the
    /// keyboard, or the drawing objects once the drawing has it back.
    SelectAllShortcut,
    /// Delete key — erase all currently selected entities.
    DeleteSelected,
    // ── Quick Select / Select Similar ───────────────────────────────────
    /// Extend the current selection with every entity in the active
    /// layout that matches a selected entity by (type, layer).
    SelectSimilar,
    /// Replace the current selection with every other selectable object in
    /// the active layout (the complement of what's selected now).
    InvertSelection,
    /// Begin an interactive reference-object pick to move the current
    /// selection above (`true`) or below (`false`) the picked object.
    DrawOrderPickRef(bool),
}

/// A drawing opened, dropped, made from a template or cleared: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum DocumentFileMsg {
    /// A file is being dragged over the window (desktop).
    #[cfg(not(target_arch = "wasm32"))]
    FileHovered(iced::window::Id),
    /// A dragged file left the window without being dropped (desktop).
    #[cfg(not(target_arch = "wasm32"))]
    FilesHoveredLeft(iced::window::Id),
    /// A file was dragged from the desktop and dropped on a specific OS window.
    #[cfg(not(target_arch = "wasm32"))]
    FileDroppedOn(iced::window::Id, std::path::PathBuf),
    /// A file was dragged from the desktop and dropped on the window (#344).
    FileDropped(std::path::PathBuf),
    FileOpened(u64, crate::loader::OpenDrawingResult),
    /// NEW: the picked template a new drawing starts from (`None` = cancelled).
    NewFromTemplate(Option<std::path::PathBuf>),
    /// Drop every entity from the active drawing.
    ClearScene,
}

/// The application's chrome: theme, drawing tabs, status menus, layout tabs and Quick Properties: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum ChromeMsg {
    /// Scroll the status-bar layout-tab strip horizontally by `delta` px
    /// (negative = left). Driven by the ‹ › arrows next to the tabs.
    ScrollLayoutTabs(f32),
    /// Run the drawing tabs across the window above the palettes (`true`)
    /// or between the palettes, over the drawing.
    DocTabsAboveDocks(bool),
    /// The Quick Properties title bar was pressed: start moving the panel.
    QuickPropertiesGrab,
    /// The pointer came into Quick Properties: show all its rows.
    QuickPropertiesUnfold,
    /// The ✕ of Quick Properties: gone until the selection changes.
    QuickPropertiesClose,
    /// Customize, on the page with the properties of each kind of object.
    CustomizeProperties,
    /// Switch the UI color scheme.
    SetTheme(iced::Theme),
    /// Suppress menu-root tooltips between clicking the root and leaving it.
    StatusMenuTooltipHidden(bool),
}

/// The visual style flyout's preview and dismissal, and the projection switch: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum RenderMenuMsg {
    /// Close the visual-style flyout after Escape or an outside click.
    DismissRenderModeMenu,
    /// Change only the sample shown beside the visual-style list.
    PreviewRenderMode(document::entities::ViewportRenderMode),
    /// Switch camera projection: true = Orthographic, false = Perspective.
    SetProjection(bool),
    /// Set the active tab's render mode — one of the seven visual styles, and
    /// the only way a style is ever set.
    SetRenderMode(document::entities::ViewportRenderMode),
}

/// Command scripts: a line to run, the next queued line and the picked file: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum ScriptMsg {
    /// Execute one complete line read from a command script. Unlike UI/ribbon
    /// dispatch, this accepts an interactive verb and all of its arguments on
    /// the same line (`BOX 0,0,0 10,10,0 10`).
    Line(String),
    /// Run the next queued script row (see `script_queue`).
    Pump,
    /// Web SCRIPT: the picked .scr file's name and text. `None` = the
    /// browser dialog was cancelled.
    #[cfg(target_arch = "wasm32")]
    FilePicked(Option<(String, String)>),
}

/// The canvas context menu: a picked action, an opened submenu and keyboard navigation: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum ContextMenuMsg {
    // ── Viewport right-click context menu ───────────────────────────────
    /// A context-menu row was picked (mouse or keyboard). Closes the menu and
    /// runs the row's action through the same message the equivalent typed
    /// input / shortcut would have produced.
    Pick(crate::ui::popup::context_menu::MenuAction),
    /// Expand / collapse an accordion submenu of the open context menu.
    SubmenuToggle(crate::ui::popup::context_menu::SubmenuId),
    /// Keyboard navigation inside the open context menu.
    Navigate(ContextMenuNav),
}
