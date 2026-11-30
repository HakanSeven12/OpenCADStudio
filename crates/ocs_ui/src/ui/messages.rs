//! The data the views put in messages and the application handles: which
//! colour a picker edits, which style manager an action targets, the layer
//! state rows. Kept here so the views name them without the application.
use serde_json::Value;
use crate::filter::Match;
use crate::filter::Op;
use crate::filter::QSelectMode;
use crate::filter::QSelectOp;
use crate::filter::QSelectPropertyChoice;
use crate::filter::QSelectResult;
use crate::filter::QSelectScope;
use crate::filter::dialog_state::FilterBucket;
use crate::filter::dialog_state::FilterRow;
use crate::filter::dialog_state::FilterSeed;
use crate::filter::Filter;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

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

/// The right-click menu editor's actions.
#[derive(Debug, Clone)]
pub enum ContextMenuEditMsg {
    /// Show or hide the row with this key.
    Toggle(String),
    Draft(String),
    /// Add the typed command.
    Add,
    Remove(usize),
    /// Move a user command up (`true`) or down.
    Move(usize, bool),
    /// Leave the editor.
    Done,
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalKind {
    About,
    Shortcuts,
    PluginManager,
    PluginConsent,
    UpdateNotice,
    DonationPrompt,
    LayerStateManager,
    LayerTranslator,
    DrawingUnits,
    /// Customize User Interface (CUI): the user's ribbon panels.
    RibbonCustomize,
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
    PointGroup,
    CorridorPoints,
    /// Create Surface (also the second step of Create Surface from Grading).
    CreateSurface,
    /// Select Grading Group of Create Surface from Grading.
    GradingGroupSelect,
    /// Create Corridor Surfaces of Create Surface from Corridor.
    CorridorSurfaces,
    /// Create Cropped Surface.
    CropSurface,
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
    DesignCenter,
    Purge,
    DrawingProperties,
    GeographicLocation,
    SelectSimilarSettings,
    BlockSaveAs,
    BlockVisibility,
    BlockLookup,
    BlockPropertiesTable,
    SaveDialog,
    Recovery,
    /// Fonts referenced by the drawing are missing on this machine.
    MissingFonts,
    RecoveryPrompt,
    Options,
    FindReplace,
    /// OVERKILL settings for the selected objects.
    Overkill,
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
    Aliases,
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
    pub result: Result<(), crate::io::SaveFailure>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg(not(target_arch = "wasm32"))]
pub enum SavePurpose {
    Manual,
    SaveAs,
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
    Invert(bool),
    Show(bool),
    Focus(Option<FilterBucket>),
    Apply,
    /// Load a saved filter from the drawing.
    Saved(String),
    /// Save over the loaded saved filter.
    Save,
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
    /// The ticked properties become rows.
    SampleAdd,
    SampleCancel,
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
    /// Include or exclude objects matching the filter.
    SetMode(QSelectMode),
    SetResult(QSelectResult),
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
            | K::Shortcuts
            | K::Aliases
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
            | K::DataExtractionUnsaved => ToolScope::App,
            #[cfg(not(target_arch = "wasm32"))]
            K::FileInUse | K::ExternalChange => ToolScope::App,
            #[cfg(target_arch = "wasm32")]
            K::AutosaveRestore => ToolScope::App,
            _ => ToolScope::Document,
        }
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
            | K::DataExtractionUnsaved => true,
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
