//! Runtime host surface (`host` feature).
//!
//! [`HostApi`] is the `document`-typed adapter a plugin uses at *dispatch* time
//! — document access, entity creation, XDATA, undo, and the command line. It is
//! the stable counterpart to the dependency-free manifest/ribbon contract: a
//! plugin's `dispatch` receives `&mut dyn HostApi` rather than the host's
//! concrete session type, so an out-of-tree add-on compiles against this crate
//! alone.
//!
//! Per-tab plugin state is keyed by `manifest.id`. The trait exposes it in an
//! object-safe `Any` form; use the [`plugin_state`], [`plugin_state_mut`] and
//! [`ensure_plugin_state`] helpers for the ergonomic typed access.

use std::any::Any;
use std::path::PathBuf;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::manifest::{EntityClasses, PluginManifest};
use crate::ribbon::{CadModule, RibbonTab};

// Re-export the document crate and the types that appear in the HostApi trait
// so out-of-tree plugins can use them without adding their own document
// dependency (which would risk an ABI-mismatching version).
pub use document;
pub use document as acadrust;
// The name plugins used before the crate was renamed to document.
pub use document as codec;
pub use document::objects::{
    DictionaryCloningFlags, KnownXRecordKind, ProxyObjectReference, ProxyReferenceKind, XRecord,
    XRecordEntry, XRecordSection, XRecordValue, XRecordValueType,
};
pub use document::xdata::{ExtendedDataRecord, XDataValue};
pub use document::{Document, EntityType, Handle};

use crate::ipc::protocol::{PluginRequest, PluginResponse};
use crate::scene::{PanelScene, SceneRevision, SurfaceReject, SurfaceRejectCode};

/// Thread-safe handle that can issue host requests from plugin worker threads.
/// Out-of-process V4 plugins implement this; in-process hosts may return `None`.
pub trait PluginRequestSender: Send + Sync {
    fn request(&self, req: PluginRequest) -> Result<PluginResponse, PluginRequestError>;

    /// Send a request without waiting immediately for its response.
    /// Ordering on the wire is still preserved when called from a single thread;
    /// implementations may fall back to [`Self::request`] when pipelining is unavailable
    /// or its in-flight window is full.
    fn post(&self, req: PluginRequest) -> Result<(), PluginRequestError> {
        self.request(req).map(|_| ())
    }
}

/// One page of [`HostApi::query_entities`] (API v14).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntityPage {
    pub entities: Vec<EntityType>,
    /// Matches in the whole drawing, across all pages.
    pub count: u64,
    /// The `offset` of the next page; `None` on the last one.
    pub next_offset: Option<u64>,
}

/// Error returned when a plugin worker thread cannot issue a host request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginRequestError(pub String);

impl std::fmt::Display for PluginRequestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PluginRequestError: {}", self.0)
    }
}

impl std::error::Error for PluginRequestError {}

/// Log level carried by [`PluginNotification::Log`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

/// A solid primitive the host can build with its geometry kernel. Lengths are
/// in drawing units; `center`/`origin` are world coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SolidPrimitive {
    /// Axis-aligned box from its center and full extents.
    Box {
        center: [f64; 3],
        size: [f64; 3],
    },
    /// Right triangular prism from its minimum corner and extents.
    Wedge {
        origin: [f64; 3],
        size: [f64; 3],
    },
    /// Cylinder standing on the plane through `center`.
    Cylinder {
        center: [f64; 3],
        radius: f64,
        height: f64,
    },
    Sphere {
        center: [f64; 3],
        radius: f64,
    },
    Torus {
        center: [f64; 3],
        major: f64,
        minor: f64,
    },
    /// Regular pyramid with `sides` base edges.
    Pyramid {
        center: [f64; 3],
        radius: f64,
        height: f64,
        sides: u32,
    },
    /// Right circular cone or frustum standing on the plane through
    /// `center`; `top_radius` 0 gives a cone (API v40).
    Cone {
        center: [f64; 3],
        base_radius: f64,
        top_radius: f64,
        height: f64,
    },
}

/// How two solids combine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SolidBoolean {
    Union,
    /// Remove the second solid from the first.
    Subtract,
    Intersect,
}

/// One pick of a [`PluginConstraint`]: the entity (or the point, for a
/// free pick), the world point near the pick, and whether the whole curve
/// (not a specific point on it) is meant. Resolution follows the interactive
/// COINCIDENT/TANGENT pick logic (API v13, additive).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginConstraintPick {
    #[serde(default)]
    pub handle: Option<Handle>,
    pub point: [f64; 3],
    #[serde(default)]
    pub whole_curve: bool,
}

/// A parametric constraint created through [`HostApi::constraint_create`]
/// (API v13, additive): the same constraint machinery the interactive
/// COINCIDENT (`GCCOINCIDENT`) and TANGENT (`TCONSTRAINT`) commands drive,
/// reached directly — no command line, no prompt echo, one undo step under
/// the entity-write contract (inside a plugin-opened `push_undo` scope the
/// constraint joins that scope).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PluginConstraint {
    /// A coincident constraint between the two picks.
    Coincident {
        first: PluginConstraintPick,
        second: PluginConstraintPick,
    },
    /// A tangency constraint between the two picks.
    Tangent {
        first: PluginConstraintPick,
        second: PluginConstraintPick,
    },
}

/// One step of driving an OCS command from a script (API v7, additive). The
/// host runs the real command, so every tool behaves exactly as at the command
/// line, and answers with where the command stands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CommandRequest {
    /// Run a whole command line (`OFFSET 5 ...`): the tokens after the name
    /// answer the prompts in order and a final Enter finishes the command.
    Run { line: String },
    /// Start a command and leave it waiting for its first input.
    Start { name: String },
    /// Answer the current prompt with a world-coordinate point.
    Point { point: [f64; 3] },
    /// Answer with typed text (a distance, an angle, a name).
    Text { text: String },
    /// Answer with a keyword option.
    Token { text: String },
    /// Pick an entity at a point.
    Entity { handle: Handle, point: [f64; 3] },
    /// Complete an object-selection prompt with the current selection.
    Selection,
    /// Press Enter.
    Enter,
    /// Cancel the running command and close anything it left open.
    Cancel,
    /// API v13 (additive): run a whole command line like [`Run`](Self::Run),
    /// but with the COMMAND-LINE ECHO SUPPRESSED for the machine replay — no
    /// prompts, no echo of internal machinery ("COINCIDENT Select first
    /// point...", "SETVAR Bezeichnung der Variablen:"...). For plugin re-bond
    /// and rebuild replays whose noise the user must not see; errors still
    /// surface. The replay's undo composition is unchanged.
    RunQuiet { line: String },
}

/// Where a command stands after a [`CommandRequest`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct CommandOutcome {
    /// `completed` when nothing is waiting, `waiting_input` when the command
    /// (or an editor or dialog it opened) needs more.
    pub status: String,
    /// What is still open: `command`, `text_editor`, `mtext_editor` or `modal:<kind>`.
    pub blocked_by: Option<String>,
    /// The waiting command's name and prompt (empty when none).
    pub command: String,
    pub prompt: String,
    /// The kinds of input the prompt accepts (`point`, `entity`, `selection`,
    /// `text`, `token`, `enter`) and its keyword options.
    pub accepts: Vec<String>,
    pub options: Vec<String>,
    /// Entities in the drawing after the step, and the change.
    pub entities: u64,
    pub added: i64,
    /// Typed tokens no prompt asked for.
    pub unconsumed: Vec<String>,
    /// The command line's error message when the step failed.
    pub error: Option<String>,
}

/// A change to a drawing table record (API v7, additive). The host validates
/// the request, records one undo step and refuses without changing anything
/// when it cannot honour it; the result is the record's handle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TableOperation {
    /// Create a layer. `config.name` must be unused and valid.
    LayerCreate { config: LayerConfig },
    /// Change only the properties `config` sets on an existing layer.
    LayerModify { config: LayerConfig },
    /// Rename a layer; entities on it follow. Layer `0` and `Defpoints` stay.
    LayerRename { from: String, to: String },
    /// Delete a layer. A layer that still holds objects is refused unless
    /// `erase_objects` is set, which erases them with the layer. Layer `0`,
    /// `Defpoints` and the current layer are never deleted.
    LayerDelete { name: String, erase_objects: bool },
    /// Make an existing layer current.
    LayerSetCurrent { name: String },
    /// Create a text style; unset properties take the AutoCAD defaults.
    TextStyleCreate { config: TextStyleConfig },
    /// Change only the properties `config` sets on an existing text style.
    TextStyleModify { config: TextStyleConfig },
    /// Create a dimension style, optionally copying an existing one first.
    /// `properties` is a JSON object of DimStyle fields (see the Python docs);
    /// handles and xref fields are managed by the host and refused.
    DimStyleCreate {
        name: String,
        copy_from: Option<String>,
        properties: String,
    },
    /// Change only the DimStyle fields the JSON object `properties` names.
    DimStyleModify { name: String, properties: String },
    /// Rename a text or dimension style; references to it follow. `Standard`
    /// is never renamed and a case-only change is refused.
    StyleRename {
        kind: TableStyleKind,
        from: String,
        to: String,
    },
    /// Delete a text or dimension style that is neither current nor in use.
    /// `Standard` is never deleted.
    StyleDelete { kind: TableStyleKind, name: String },
    /// Make a text or dimension style current.
    StyleSetCurrent { kind: TableStyleKind, name: String },
    /// Define a block from existing drawing entities. The entities are copied
    /// into the definition shifted by `-base_point` (the block's origin);
    /// `erase_originals` then removes them from the drawing. No insert is
    /// placed. Returns the block record's handle.
    BlockCreate {
        name: String,
        entities: Vec<Handle>,
        base_point: [f64; 3],
        erase_originals: bool,
        description: Option<String>,
    },
    /// Change a block's description, explodable or uniform-scale settings.
    BlockModify {
        name: String,
        description: Option<String>,
        explodable: Option<bool>,
        scale_uniformly: Option<bool>,
    },
    /// Rename a block; every insert of it follows.
    BlockRename { from: String, to: String },
    /// Delete an unreferenced block definition and its contents.
    BlockDelete { name: String },
    /// Add a new entity to a block definition, validated exactly as a new
    /// model-space entity is. The entity's owner is set by the host. Returns the
    /// new entity's handle. Edit and delete members with the ordinary entity
    /// operations. The block `*Model_Space` is model space, also while a layout
    /// is current (API v99).
    BlockEntityAdd { block: String, entity: EntityType },
    /// Create a simple linetype. `pattern` is signed lengths in drawing units:
    /// positive is a dash, negative a gap, zero a dot (2-12 elements with at
    /// least one dash or dot and one gap). Returns the linetype's handle.
    LinetypeCreate {
        name: String,
        description: String,
        pattern: Vec<f64>,
    },
    /// Change a simple linetype's description or pattern in place.
    LinetypeModify {
        name: String,
        description: Option<String>,
        pattern: Option<Vec<f64>>,
    },
    /// Rename a linetype; layers and entities that use it follow.
    LinetypeRename { from: String, to: String },
    /// Delete a linetype that no layer, entity, dimension style or the current
    /// setting uses. `Continuous`, `ByLayer` and `ByBlock` are never deleted.
    LinetypeDelete { name: String },
    /// Create a paper-space layout with the default page setup and sheet viewport.
    LayoutCreate { name: String },
    /// Rename a paper-space layout (never `Model`).
    LayoutRename { from: String, to: String },
    /// Delete a paper-space layout and everything on it (never `Model`).
    LayoutDelete { name: String },
    /// Switch the active layout (`Model` or a paper-space layout).
    LayoutSetCurrent { name: String },
    /// Change a paper-space layout's sheet: size in millimetres, rotation in
    /// degrees (0, 90, 180 or 270) and a custom plot scale (numerator,
    /// denominator).
    LayoutSetPage {
        name: String,
        paper_size: Option<[f64; 2]>,
        rotation: Option<u16>,
        scale: Option<[f64; 2]>,
    },
    /// Put the paper-space layout tabs in this order (API v23). `names` lists
    /// every paper-space layout once, in the new order; `Model` stays first
    /// and is not listed. One undo step.
    LayoutSetTabOrder { names: Vec<String> },
    /// Set the drawing's custom properties (the Custom tab of DWGPROPS) (API
    /// v26). Each `(name, value)` pair replaces the value of the property with
    /// that name (matched trimmed, ignoring case) or is appended; properties
    /// not listed are kept. Names must be non-empty and distinct. One undo
    /// step; nothing is recorded when every value is already there.
    CustomPropertiesSet { properties: Vec<(String, String)> },
    /// Per-viewport layer colour, as VPLAYER COLOR writes it, on many layers
    /// and viewports in one step (API v35). `layers` is a comma-separated list
    /// of name patterns read as the layer filters read them (`*` any run, `?`
    /// one character, `#` one digit, ignoring case); at least one layer must
    /// match. The targets are the floating viewports of `layout` (of every
    /// paper-space layout when `None`), only those in `viewports` when it is
    /// not empty, minus `except`. `color` is an index or a true colour. One
    /// undo step; the result is a null handle.
    LayerViewportColor {
        layers: String,
        layout: Option<String>,
        viewports: Vec<Handle>,
        except: Vec<Handle>,
        color: document::types::Color,
    },
    /// Set the insertion units of a block definition (API v38), the INSUNITS
    /// code an insert of it is scaled from (0 unitless .. 24, as the block
    /// properties offer them). One undo step; the result is the block's handle.
    BlockUnitsSet { name: String, units: i16 },
    /// Set what DWGPROPS edits, in one undo step (API v38). Each `Some`
    /// standard property is replaced; `custom`, when given, replaces the
    /// whole custom property list (names non-empty and distinct), so a plugin
    /// removes, renames or reorders properties with it. Setting the hyperlink
    /// base sets the drawing's HYPERLINKBASE too, as DWGPROPS does. Nothing is
    /// recorded when every value is already there; the result is a null handle.
    DrawingPropertiesSet {
        title: Option<String>,
        subject: Option<String>,
        author: Option<String>,
        keywords: Option<String>,
        comments: Option<String>,
        revision_number: Option<String>,
        hyperlink_base: Option<String>,
        custom: Option<Vec<(String, String)>>,
    },
    /// Open the drawing at `path` in a tab, or switch to the tab already
    /// showing it, then make `layout` current when given (API v39). Returns
    /// once the drawing is the active one; the session then acts on it, and
    /// `tab_id` names it. The result is the layout's handle, else null.
    DrawingOpen { path: String, layout: Option<String> },
    /// Add the linetypes a `.lin` source defines, complex ones with text and
    /// shapes included (`*NAME,description` then `A,0.5,-0.2,["G",Standard,S=0.1,X=-0.05,Y=-0.05],-0.2`).
    /// Refused when it defines none or a name the drawing already has. Returns
    /// the first linetype's handle (API v40).
    LinetypeLoad { definition: String },
    /// Show visibility state `state` on the block reference `insert`, as its
    /// Visibility property does: other references and the definition stay as
    /// they are. Refused for a block without that state and on a locked layer
    /// (API v41).
    BlockVisibilitySet { insert: Handle, state: String },
    /// Add a named group of the entities `members`, in that order (none is
    /// allowed: an empty group). Refused for an empty name, a name a group
    /// already has, or a handle that is not an entity. Returns the group's
    /// handle (API v43).
    GroupCreate { name: String, members: Vec<Handle> },
    /// Append the entities `members` to the group called `name`; those already
    /// in it are skipped. Refused for an unknown group or a handle that is not
    /// an entity, with nothing appended. Returns the group's handle (API v43).
    GroupAppend { name: String, members: Vec<Handle> },
    /// Save the active drawing to `path`, which then is the drawing's file, as
    /// SAVEAS does. A `.dxf` path writes DXF; a path without an extension gets
    /// `.dwg`. An existing file is replaced. Returns a
    /// null handle (API v43).
    DrawingSaveAs { path: String },
    /// Take the entities `members` out of the group called `name`; the group
    /// stays, even when empty. Refused for an unknown group or a handle that is
    /// not in it, with nothing removed. Returns the group's handle (API v44).
    GroupRemove { name: String, members: Vec<Handle> },
    /// Delete the group called `name`; its entities stay. Refused for an
    /// unknown group. Returns the deleted group's handle (API v44).
    GroupDelete { name: String },
    /// Give the civil point group `object` its point style and point label
    /// style, or the COGO point `object` its label style, as their properties
    /// do. The styles are the handles of `AECC_POINT_STYLE` and
    /// `AECC_LABEL_COLLECTOR_STYLE` objects; `None` keeps a group's style as
    /// it is. A COGO point takes no point style (its group gives it). One
    /// undo step; returns `object` (API v46).
    CivilPointStylesSet {
        object: Handle,
        style: Option<Handle>,
        label_style: Option<Handle>,
    },
    /// Set one dynamic property of the block reference `insert`, as its row
    /// in the Properties palette does: `property` is the row's label (such as
    /// a parameter's `Distance1` or its own label) or its control API field id
    /// (`dyn_<parameter>_<component>`); `value` is a number or expression for
    /// a length, angle or position, or the option's name for a flip state,
    /// lookup or table row. One undo step; returns `insert`. Refused for an
    /// unknown property, a value the parameter does not accept and on a
    /// locked layer (API v49).
    BlockParameterSet {
        insert: Handle,
        property: String,
        value: String,
    },
    /// Set a layout's page setup from its PLOTSETTINGS DXF groups, as
    /// `entmod` on a LAYOUT object and the IAcadLayout plot properties do
    /// (API v53). `texts`: 1 page setup name, 2 plot device, 4 canonical
    /// media name, 6 plot view name, 7 plot style table. `reals`: 40–43
    /// margins (left, bottom, right, top, mm), 44/45 paper size (mm), 46/47
    /// plot origin, 48/49 and 140/141 plot window corners, 142/143 custom
    /// scale (paper units, drawing units), 147 scale factor, 148/149 paper
    /// image origin. `ints`: 70 plot flags, 72 paper units (0–2), 73 rotation
    /// (0–3), 74 plot type (0–5), 75 standard scale type, 76 shade plot
    /// mode, 77 shade plot resolution. Refused for any other code or a value
    /// out of range; one undo step, nothing recorded when every value is
    /// already there.
    LayoutSetPlotSettings {
        name: String,
        texts: Vec<(i16, String)>,
        reals: Vec<(i16, f64)>,
        ints: Vec<(i16, i16)>,
    },
    /// Give the civil profile view `view` the profile view style `style` (an
    /// `AECC_PROFILE_VIEW_STYLE` object), as the style picker does: the
    /// view's automatic range re-pads to the new style's grid and its title
    /// and vertical scale follow the style. Refused for a view or style the
    /// writer cannot rewrite exactly (a hand-set range, a style whose title
    /// or axis titles differ). One undo step; returns `view` (API v68).
    CivilProfileViewStyleSet { view: Handle, style: Handle },
    /// Create a TIN surface from triangles the plugin already has, as
    /// LANDXMLIMPORT creates one: the triangles are kept as given. Each
    /// triangle is three indices into `vertices`, counter-clockwise in plan.
    /// `hidden` is empty (every triangle shows) or one flag per triangle. A
    /// name a surface already has is refused, as is a layer that does not
    /// exist and anything the drawing's codec refuses, with its message. One
    /// undo step; returns the surface's handle (API v72).
    CivilTinSurfaceCreate {
        name: String,
        layer: String,
        vertices: Vec<[f64; 3]>,
        triangles: Vec<[u32; 3]>,
        hidden: Vec<bool>,
    },
    /// Create a civil alignment through `vertices` (easting, northing), as
    /// LANDXMLIMPORT creates one. `curves` says what happens at each inner
    /// vertex, so it has two entries fewer than `vertices`. An alignment
    /// that starts on an arc gives the middle of the arc from the first
    /// vertex to the second as `first_arc`. `start_station` is the station
    /// of the first vertex. A name an alignment already has is numbered, as
    /// on import. Refused for a layer that does not exist and for anything
    /// the drawing's codec refuses, with its message. One undo step; returns
    /// the alignment's handle (API v73).
    CivilAlignmentCreate {
        name: String,
        layer: String,
        start_station: f64,
        vertices: Vec<[f64; 2]>,
        first_arc: Option<[f64; 2]>,
        curves: Vec<CivilAlignmentCurve>,
    },
    /// Create a layout profile on the civil alignment `alignment`, as
    /// LANDXMLIMPORT creates one. `pvis` are (station, elevation), the
    /// stations counted as the alignment counts them from its start station.
    /// `curves` says what happens at each inner PVI, so it has two entries
    /// fewer than `pvis`. Refused for a handle that is not an alignment, a
    /// layer that does not exist and anything the drawing's codec refuses,
    /// with its message. One undo step; returns the profile's handle
    /// (API v74).
    CivilProfileCreate {
        alignment: Handle,
        name: String,
        layer: String,
        pvis: Vec<[f64; 2]>,
        curves: Vec<CivilProfileCurve>,
    },
    /// Give the group called `name` the name `new_name`; an unnamed group
    /// (`*A1`) given a name becomes a named one. Refused for an unknown
    /// group, a name AutoCAD would not accept or one another group has.
    /// Returns the group's handle (API v76).
    GroupRename { name: String, new_name: String },
    /// Give the civil surface `surface` (TIN, grid or volume) the surface
    /// style `style` (an `AECC_SURFACE_STYLE` of the drawing). Its geometry,
    /// definitions, analysis, name and layer stay. One undo step; returns
    /// `surface` (API v77).
    CivilSurfaceStyleSet { surface: Handle, style: Handle },
    /// Set the minor and major contour intervals of the surface style
    /// `style`; every surface with the style follows. The major interval is
    /// a whole number of minor ones. One undo step; returns `style` (API v77).
    CivilSurfaceContourIntervalsSet {
        style: Handle,
        minor: f64,
        major: f64,
    },
    /// Show or hide components of the surface style `style` in plan, each
    /// by its index in the plan list (0 points, 1 triangles, 2 border,
    /// 3 major contours, 4 minor contours, 5 user contours, 6 gridded,
    /// 7 directions, 8 elevations, 9 slopes, 10 slope arrows,
    /// 11 watersheds). Their colours, layers and linetypes stay. One undo
    /// step; returns `style` (API v77).
    CivilSurfaceStyleComponentsSet {
        style: Handle,
        shown: Vec<(u16, bool)>,
    },
    /// Add a copy of the civil style `style` named `name` to its collection,
    /// as Civil 3D's Copy does: alignment, profile, profile view, section
    /// view, band set, code set, surface, corridor and assembly styles.
    /// Refused for another kind, an empty name or one the collection has.
    /// One undo step; returns the copy's handle (API v80).
    CivilStyleDuplicate { style: Handle, name: String },
    /// [`TableOperation::CivilAlignmentCreate`] with station equations
    /// (#5341). Each equation stands at `along`, the length along the
    /// alignment from its first vertex (not a station), and makes the
    /// stations ahead of it count from `ahead`, up or down. `along` values
    /// increase and lie inside the alignment, not at an end; the first
    /// vertex keeps `start_station`. Refused as a whole, with nothing
    /// written, when an equation cannot be placed. One undo step; returns
    /// the alignment's handle (API v83).
    CivilAlignmentCreateWithEquations {
        name: String,
        layer: String,
        start_station: f64,
        vertices: Vec<[f64; 2]>,
        first_arc: Option<[f64; 2]>,
        curves: Vec<CivilAlignmentCurve>,
        equations: Vec<CivilStationEquation>,
    },
    /// Save a named UCS of `origin` and the directions of its X and Y axes,
    /// in world coordinates; the current UCS stays. The axes are made unit
    /// length and Y perpendicular to X. Refused for a name a UCS already has,
    /// a coordinate that is not finite and axes on one line. One undo step;
    /// returns the UCS's handle (API v99).
    UcsCreate {
        name: String,
        origin: [f64; 3],
        x_axis: [f64; 3],
        y_axis: [f64; 3],
    },
    /// Register an application name, as xdata written under it does. Refused
    /// for a name the drawing already has. One undo step; returns the
    /// record's handle (API v99).
    AppIdCreate { name: String },
    /// Give the civil alignment `alignment` the alignment style `style` (an
    /// `AECC_ALIGNMENT_STYLE` of the drawing). Its geometry, stations,
    /// labels, profiles, name and layer stay. One undo step; returns
    /// `alignment` (API v102).
    CivilAlignmentStyleSet { alignment: Handle, style: Handle },
    /// Give the civil profile `profile` the profile style `style` (an
    /// `AECC_PROFILE_STYLE` of the drawing). Its geometry, labels, name and
    /// layer stay. One undo step; returns `profile` (API v102).
    CivilProfileStyleSet { profile: Handle, style: Handle },
    /// Change how the civil style `style` draws its object: named values of
    /// its components (surface, alignment, profile, profile view, point and
    /// other object styles) and, for a point or marker style, its marker.
    /// Every object in the style follows, and what is not given stays.
    /// `marker_kind` is 0 dot, 1 blank, 2 plus, 3 x or 4 vertical line, plus
    /// 32 for a circle and 64 for a square around it. Refused as a whole for
    /// a component the style does not have, an unknown layer or linetype and
    /// a value out of range. One undo step; returns `style` (API v102).
    CivilStyleDisplaySet {
        style: Handle,
        components: Vec<CivilStyleComponent>,
        marker_kind: Option<u16>,
        marker_size: Option<f64>,
    },
    /// Change the text of the civil label style `style`: the height and
    /// colour of its text components (all of them, or the one at index
    /// `component`) and what the label is oriented to (0 the object, 1 the
    /// view, 2 the world). What is not given stays. One undo step; returns
    /// `style` (API v102).
    CivilLabelStyleTextSet {
        style: Handle,
        component: Option<u16>,
        height: Option<f64>,
        color: Option<document::types::Color>,
        orientation: Option<u8>,
    },
    /// Set the vertical exaggeration of the profile view style `style`; the
    /// views whose vertical scale follows the style take it. One undo step;
    /// returns `style` (API v102).
    CivilProfileViewStyleExaggerationSet { style: Handle, exaggeration: f64 },
}

/// New values of one component of a civil style, in
/// [`TableOperation::CivilStyleDisplaySet`]; `None` keeps the value.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CivilStyleComponent {
    /// 0 plan, 1 model, 2 profile, 3 section.
    pub view: u8,
    /// The component's place in that view's list.
    pub index: u16,
    pub visible: Option<bool>,
    pub color: Option<document::types::Color>,
    /// A layer of the drawing, by name.
    pub layer: Option<String>,
    /// A linetype of the drawing, by name.
    pub linetype: Option<String>,
    /// Hundredths of a millimetre; -1 ByLayer, -2 ByBlock, -3 default.
    pub lineweight: Option<i16>,
    pub linetype_scale: Option<f64>,
}

/// A station equation of
/// [`TableOperation::CivilAlignmentCreateWithEquations`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CivilStationEquation {
    /// Length along the alignment from its first vertex.
    pub along: f64,
    /// The station the alignment counts from there on.
    pub ahead: f64,
    /// Whether the stations ahead go up (`true`) or down.
    pub increasing: bool,
}

/// The vertical curve at an inner PVI, in
/// [`TableOperation::CivilProfileCreate`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum CivilProfileCurve {
    /// The grades meet at the PVI.
    None,
    /// A symmetric parabola of this length.
    Parabola { length: f64 },
    /// A parabola of these lengths before and after the PVI.
    Asymmetric { before: f64, after: f64 },
    /// A circular curve of this radius.
    Circular { radius: f64 },
}

/// What an alignment does at an inner vertex, in
/// [`TableOperation::CivilAlignmentCreate`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum CivilAlignmentCurve {
    /// The straights meet at the vertex.
    None,
    /// An arc of this radius, tangent to the straights either side.
    Arc { radius: f64 },
    /// Clothoids of these lengths either side of an arc of this radius.
    SpiralCurveSpiral {
        spiral_in: f64,
        radius: f64,
        spiral_out: f64,
    },
    /// The segment from this vertex to the next is an arc through `mid`.
    FixedArc { mid: [f64; 2] },
}

/// Write a layout's PLOTSETTINGS groups, as `TableOperation::LayoutSetPlotSettings`
/// asks. Nothing is written unless every group is a known code with a value in
/// range; a new paper size or rotation moves a paper-space sheet's limits.
pub fn apply_layout_plot_settings(
    layout: &mut document::objects::Layout,
    texts: &[(i16, String)],
    reals: &[(i16, f64)],
    ints: &[(i16, i16)],
) -> Result<(), String> {
    let mut edited = layout.clone();
    for (code, value) in texts {
        let field = match code {
            1 => &mut edited.plot_page_name,
            2 => &mut edited.plot_printer_name,
            4 => &mut edited.paper_size,
            6 => &mut edited.plot_view_name,
            7 => &mut edited.plot_style_sheet,
            _ => return Err(format!("group {code} is not a page setup text")),
        };
        *field = value.clone();
    }
    for &(code, value) in reals {
        if !value.is_finite() {
            return Err(format!("group {code} must be a finite number"));
        }
        let field = match code {
            40 => &mut edited.plot_margin_left,
            41 => &mut edited.plot_margin_bottom,
            42 => &mut edited.plot_margin_right,
            43 => &mut edited.plot_margin_top,
            44 => &mut edited.paper_width,
            45 => &mut edited.paper_height,
            46 => &mut edited.plot_origin_x,
            47 => &mut edited.plot_origin_y,
            48 => &mut edited.plot_window_min_x,
            49 => &mut edited.plot_window_min_y,
            140 => &mut edited.plot_window_max_x,
            141 => &mut edited.plot_window_max_y,
            142 => &mut edited.plot_scale_numerator,
            143 => &mut edited.plot_scale_denominator,
            147 => &mut edited.plot_scale_factor,
            148 => &mut edited.paper_image_origin_x,
            149 => &mut edited.paper_image_origin_y,
            _ => return Err(format!("group {code} is not a page setup number")),
        };
        // A value sent back unchanged (an `entmod` list holds every group) is kept.
        if *field == value {
            continue;
        }
        let positive = matches!(code, 44 | 45 | 142 | 143 | 147);
        if positive && value <= 0.0 || matches!(code, 40..=43) && value < 0.0 {
            return Err(format!("group {code} is out of range: {value}"));
        }
        *field = value;
    }
    for &(code, value) in ints {
        let (field, range) = match code {
            70 => {
                edited.plot_flags = document::objects::PlotFlags::from_bits(value.into());
                continue;
            }
            72 => (&mut edited.plot_paper_units, 0..=2),
            73 => (&mut edited.plot_rotation, 0..=3),
            74 => (&mut edited.plot_type, 0..=5),
            75 => (&mut edited.plot_scale_type, 0..=32),
            76 => (&mut edited.shade_plot_mode, 0..=5),
            77 => (&mut edited.shade_plot_resolution, -1..=5),
            _ => return Err(format!("group {code} is not a page setup integer")),
        };
        if *field != value && !range.contains(&value) {
            return Err(format!("group {code} is out of range: {value}"));
        }
        *field = value;
    }
    let sheet_moved = (edited.paper_width, edited.paper_height, edited.plot_rotation)
        != (layout.paper_width, layout.paper_height, layout.plot_rotation);
    // Model space keeps its own limits.
    if sheet_moved && !edited.name.eq_ignore_ascii_case("Model") {
        // The sheet's limits follow the paper as it lies, as LayoutSetPage keeps them.
        let (x, y) = if edited.plot_rotation % 2 == 1 {
            (edited.paper_height, edited.paper_width)
        } else {
            (edited.paper_width, edited.paper_height)
        };
        edited.min_limits = (0.0, 0.0);
        edited.max_limits = (x, y);
        edited.min_extents = (0.0, 0.0, 0.0);
        edited.max_extents = (x, y, 0.0);
    }
    *layout = edited;
    Ok(())
}

/// The style tables `TableOperation` can rename, delete or make current.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TableStyleKind {
    Text,
    Dim,
}

/// Properties for creating or changing a text style; `None` leaves a property
/// as it was (or the default for a new style). Angles are in radians.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct TextStyleConfig {
    pub name: String,
    /// Fixed height; `0` lets each text choose its own.
    pub height: Option<f64>,
    pub width_factor: Option<f64>,
    pub oblique_angle: Option<f64>,
    pub font_file: Option<String>,
    pub big_font_file: Option<String>,
    pub true_type_font: Option<String>,
    pub backward: Option<bool>,
    pub upside_down: Option<bool>,
    pub vertical: Option<bool>,
    pub annotative: Option<bool>,
}

/// A kernel operation on ACIS-backed solids (API v7, additive). The host owns
/// the geometry: a script never sees or rewrites the payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SolidOperation {
    /// Build a new solid on `layer` (layer `0` when `None`).
    Create {
        primitive: SolidPrimitive,
        layer: Option<String>,
    },
    /// Apply a rigid transform, given as a column-major 4x4 matrix, to an
    /// existing solid. Scaling and shear are refused.
    Transform { handle: Handle, matrix: [f64; 16] },
    /// Build a planar region from one closed planar profile entity (a circle,
    /// ellipse, closed polyline or spline, ...). The new region goes on
    /// `layer`, or on the source's layer when `None`; `delete_source` erases
    /// the profile afterwards, as the REGION command does.
    RegionFromProfile {
        source: Handle,
        layer: Option<String>,
        delete_source: bool,
    },
    /// Build a plane surface from one closed planar profile entity.
    SurfaceFromProfile {
        source: Handle,
        layer: Option<String>,
        delete_source: bool,
    },
    /// Extrude a planar profile along `direction`: a solid when the profile is
    /// closed, a surface when it is open.
    Extrude {
        source: Handle,
        direction: [f64; 3],
        layer: Option<String>,
        delete_source: bool,
    },
    /// Embed a picture file as an OLE frame whose bottom-left corner is at
    /// `origin`, `width` drawing units wide, keeping the picture's aspect.
    /// PNG, JPEG and BMP are stored as read; other formats are re-encoded as
    /// PNG. The frame goes on `layer` (layer `0` when `None`).
    ///
    /// Returns the handle of an empty placeholder frame at once; the host
    /// reads and decodes the picture on a worker thread and fills the frame
    /// (updating its height to match the picture's aspect unless its corners
    /// were already edited) after the call returns. If reading fails, the
    /// error is reported on the command line and the empty frame remains.
    EmbedPicture {
        path: String,
        origin: [f64; 3],
        width: f64,
        layer: Option<String>,
    },
    /// Combine two solids into a new one. Both operands are consumed unless
    /// `keep_operands`; the result goes on `layer` or the first operand's
    /// layer. The kernel refuses some cases (coincident faces, cuts it has no
    /// closed form for); a refusal changes nothing. Curved operands can take a
    /// second or two, and the host thread is busy meanwhile.
    Boolean {
        first: Handle,
        second: Handle,
        operation: SolidBoolean,
        layer: Option<String>,
        keep_operands: bool,
    },
    /// Sweep a planar profile along a path entity (line, arc, circle,
    /// polyline, 3D polyline, ellipse or spline), as the SWEEP command does
    /// with its default options: a solid when the profile is closed, a
    /// surface when it is open. The result goes on `layer`, or the profile's
    /// layer when `None`; `delete_profile` erases the profile afterwards. The
    /// path is kept (API v40).
    Sweep {
        profile: Handle,
        path: Handle,
        layer: Option<String>,
        delete_profile: bool,
    },
}

/// One reference the drawing attaches, as the External References palette
/// lists it (API v42).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct XrefInfo {
    /// The reference's name; a DWG xref's block name.
    pub name: String,
    /// `dwg_xref`, `image`, `pdf`, ... as the bridge's `xrefs` read names it.
    pub kind: String,
    /// `loaded`, `unloaded`, `not_found`, `failed`, `stale`, ...
    pub status: String,
    /// The path the drawing stores.
    pub saved_path: String,
    /// Where the host found the file, when it did.
    pub resolved_path: Option<String>,
    /// Attached inside another reference rather than to this drawing.
    pub nested: bool,
    /// The model-space block references placing a DWG xref.
    pub inserts: Vec<Handle>,
    /// The bounds of those references in this drawing's coordinates, while
    /// the xref is loaded.
    pub extents: Option<([f64; 3], [f64; 3])>,
}

/// Value of a host-managed drafting or document setting exposed to plugins.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum HostSettingValue {
    Text(String),
    Number(f64),
}

/// A notification the host sends to a plugin. These are best-effort,
/// full-duplex messages correlated with an optional `command_id`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum HostNotification {
    InputLine {
        line: String,
    },
    Cancel,
    DocumentChanged {
        version: u64,
    },
    SelectionChanged {
        handles: Vec<Handle>,
    },
    Raw(Vec<u8>),
    /// V4 snapshot changed for a specific tab. Discriminant 5.
    DocumentChangedV4 {
        tab_id: u64,
        version: u64,
    },
    /// V4 tab closed notification. Discriminant 6.
    DocumentTabClosed {
        tab_id: u64,
    },
    /// V4 selection changed for a specific tab. Discriminant 7.
    SelectionChangedV4 {
        tab_id: u64,
        handles: Vec<Handle>,
    },
    /// V7 active interactive-command state for a tab. Discriminant 8.
    CommandStateChanged {
        tab_id: u64,
        command: Option<String>,
    },
    /// V7 drawing epoch, broadcast even without an open shared view. Discriminant 9.
    DrawingChanged {
        tab_id: u64,
        epoch: u64,
    },
    /// V9 a document became resident in a tab: a whole document replaced the
    /// tab's previous content — opened from file, created from a template, or
    /// loaded by an automation/system open. The counterpart of
    /// [`HostNotification::DocumentTabClosed`]: with both, a plugin can keep
    /// per-document state (e.g. runtime designations) in sync from load to
    /// close. Discriminant 10.
    DocumentOpened {
        tab_id: u64,
    },
    /// V13 a document boundary settled, carrying the DIRTY REGION — the
    /// identity set of what changed since the previous boundary: the touched
    /// entity handles, and the (entity, app-name) pairs of touched XRecords.
    /// Sent alongside [`HostNotification::DocumentChanged`] at every boundary;
    /// boundary work can then be O(changed) instead of O(store). Older
    /// plugins decode it through the `Unknown` passthrough. Discriminant 11.
    DocumentChangedRegions {
        tab_id: u64,
        version: u64,
        entities: Vec<Handle>,
        records: Vec<(Handle, String)>,
    },
    /// V7 panel control event (button click, value change). Discriminant 12.
    ///
    /// An event of the panel itself carries an empty `control_id` (API v98):
    /// `shown` when the panel came on screen and `hidden` when it left it
    /// (closed, behind another pallet, on a folded edge, no drawing in front).
    PanelAction {
        panel_id: String,
        control_id: String,
        action: String,
        value: Option<crate::dialog::DialogValue>,
    },
    /// V15 quad cursor menu pick on a plugin-declared panel: the host runs
    /// the item's `quadplugin:` dispatch (which resolves the target's
    /// handles and type keys at pick time) and routes the pick to the OWNING
    /// plugin only — the quad is not an active command, so this rides the
    /// notification channel like [`HostNotification::PanelAction`] (v7) and
    /// the discipline is the custom-grip one (v11): the runner only calls
    /// the callback for plugins whose `ocs_plugin_api_version` reports 15 or
    /// newer. The plugin fetches more context at action time via
    /// `selection()` / `entities_batch()` — no streaming. Discriminant 13.
    QuadAction {
        panel_id: String,
        control_id: String,
        handles: Vec<Handle>,
        type_keys: Vec<String>,
        pick_point: [f64; 3],
    },
    /// V22 digest of a tab's active selection, sent INSTEAD OF the legacy
    /// handle-list selection notifications (`SelectionChangedV4` /
    /// `SelectionChanged`) to plugins whose exported
    /// `ocs_plugin_api_version` reports 22 or newer (the host routes
    /// per plugin, so no variant is duplicated). `revision` increases
    /// monotonically per tab whenever the selection fingerprint actually
    /// changes — the same dedup gate the legacy variants use — and `count`
    /// is the exact selection size, so the notification is O(1) even for
    /// selections of tens of thousands of entities. A plugin fetches
    /// handles lazily via [`HostApi::selection`] only when it needs them.
    /// Discriminant 14.
    SelectionChangedDigest {
        tab_id: u64,
        revision: u64,
        count: u64,
    },
    /// V27 exact, categorized document-change delta — the incremental
    /// successor of [`HostNotification::DocumentChangedRegions`]. Sent INSTEAD
    /// OF the v13 Regions notification, at the same boundaries, to plugins
    /// whose exported `ocs_plugin_api_version` reports 27 or newer (the host
    /// routes per plugin, so no endpoint receives a duplicate Regions+delta
    /// stream); older plugins keep the exact legacy Regions streams.
    ///
    /// `added` / `modified` / `deleted` classify the entity handles of the
    /// change boundary by net effect against the previous published boundary:
    ///
    /// * `added`: absent before the boundary, present after it.
    /// * `modified`: present on both sides whose relevant data changed.
    /// * `deleted`: present before, absent after. A deleted handle STAYS in
    ///   the list even though lookup now fails — the deletion itself is the
    ///   information.
    /// * A same-handle replacement (erase + recreate reusing the handle) is
    ///   `modified`; a replacement through a new handle is
    ///   `deleted(old) + added(new)`.
    /// * Repeated changes to one handle within ONE boundary fold into the net
    ///   classification above (first-event start presence vs last-event end
    ///   presence); e.g. created-then-erased within one boundary nets to
    ///   nothing, erased-then-recreated nets to `modified`.
    ///
    /// The lists are deterministic (ascending handle order) and deduplicated.
    ///
    /// `records` carries the same (entity, app-name) XDATA/XRecord touch pairs
    /// the v13 Regions notification would have carried, and `(record, "NOD")`
    /// for each XRecord that undo or redo added, changed or removed.
    ///
    /// `snapshot` correlates the boundary with the V4 snapshot store:
    /// `Some` when a snapshot was actually published for this boundary (the
    /// plugin can match the pair against the mapping it holds), `None` when
    /// no V4 store was open for the tab (the legitimate no-consumer case —
    /// NOT a failure). See [`DocumentDeltaSnapshot`] for the
    /// generation/version matching rule.
    ///
    /// `full_refresh_required` is the honesty flag: `true` means the host
    /// cannot prove the incremental sets are complete (journal gap, overflow,
    /// or a whole-document mutation it cannot attribute) and the consumer
    /// MUST resynchronize the whole document instead of applying the lists.
    /// `false` with all lists empty is an EXACT statement — nothing relevant
    /// changed — and must not be confused with the legacy empty-set
    /// "unknown, walk everything" behavior of `DocumentChangedRegions`.
    /// Discriminant 15.
    DocumentChangedDelta {
        tab_id: u64,
        version: u64,
        added: Vec<Handle>,
        modified: Vec<Handle>,
        deleted: Vec<Handle>,
        records: Vec<(Handle, String)>,
        snapshot: Option<DocumentDeltaSnapshot>,
        full_refresh_required: bool,
    },
    /// A semantic panel-surface event (api v29): what the user did to
    /// which element of `panel_id`, with the surface's monotonic event
    /// `sequence` as the explicit event identity — identical-looking
    /// activations are DISTINCT events, and equality is not identity.
    /// Best-effort by contract: never acknowledged by re-publishing
    /// values; drag moves may be coalesced (positions are absolute), but
    /// `DragSettled` and `DragCancelled` are authoritative and never
    /// dropped. Only routed to plugins whose manifest declares v29 — a
    /// v28 runner cannot decode tag 16
    /// (`notification_api_version` gate). Discriminant 16.
    PanelSurfaceEvent {
        panel_id: String,
        sequence: u64,
        event: crate::scene::SurfaceEvent,
    },
    /// v53 the entity the user double-clicked in the drawing and that took
    /// none of the host's editors — the double-click started no command and
    /// edited no table cell: the entity was activated, and the plugin opens
    /// whatever edit surface it holds for it. `tab_id` is the tab of the
    /// viewport the double-click happened in, `handle` names the entity and
    /// `kind` is the kind id the host's registry assigns the object
    /// (`"unknown"` when the registry holds no kind for it). Routed per
    /// endpoint: only plugins whose manifest declares v53 receive it —
    /// a v52 runner cannot decode tag 17 (`notification_api_version`
    /// gate). Discriminant 17.
    EntityActivated {
        tab_id: u64,
        handle: Handle,
        kind: String,
    },
    /// v65: the drawing in front changed. The user switched tabs, opened or
    /// closed one, or the host made a drawing in front. `tab_id` names the
    /// tab in front now. Sent once per tab that comes in front, also for the
    /// first one, at the message boundary that noticed the change. Routed
    /// per endpoint to plugins that declare v65 (`notification_api_version`
    /// gate). Discriminant 18.
    TabActivated { tab_id: u64 },
    /// v111: a layer of the drawing in front was turned on or off, frozen,
    /// thawed, locked, unlocked, renamed, added or removed. None of these is a
    /// change of an object, so no `DocumentChangedDelta` tells of them. Read
    /// the layers with `drawing.layers@1`. Also sent when another layout of the
    /// drawing comes in front: its viewports can freeze layers of their own.
    /// Discriminant 22.
    LayersChanged { tab_id: u64 },
    /// v88: the user changed a row the plugin gave with
    /// [`HostApi::set_editable_selection_properties`] and committed it
    /// (Enter, leaving the field, or a pick in a choice list). Sent to that
    /// plugin only, once per commit, for the changed row only: `section_id`
    /// and `row_id` are the ids it gave, `targets` the section's objects
    /// and `revision` the selection the rows were given for. The host has
    /// checked the value against the row's editor, that the selection is
    /// still that one and that no target is on a locked layer; the plugin
    /// checks its own data again, applies the change as one undo step
    /// (`update_entities_transaction`) or refuses with `push_error`, and
    /// gives the rows again. Discriminant 19.
    SelectionPropertyEdited {
        tab_id: u64,
        revision: u64,
        section_id: String,
        row_id: String,
        targets: Vec<Handle>,
        value: PropertyValue,
    },
    MapTilesWanted {
        tab_id: u64,
        source: String,
        tiles: Vec<crate::live_map::MapTileId>,
    },
    /// v110: a plot, an export or a preview of the drawing waits for this
    /// plugin, which asked for it (`before_plot` of `drawing.drawn@1`) and has
    /// not said it is done with the last change. Finish what was left for this
    /// moment, then say so with `drawing.drawn@1`. Discriminant 21.
    PlotWaits { tab_id: u64 },
    /// Fallback for notification variants added in future minor revisions.
    /// Carries the raw bincode payload so an older peer can ignore it without
    /// failing deserialization.
    Unknown(Vec<u8>),
}

/// Snapshot correlation payload of
/// [`HostNotification::DocumentChangedDelta`]: identifies the exact V4
/// snapshot-store publication that reflects the same document state the
/// delta was computed from.
///
/// `version` is the store's per-publication counter (the same value the
/// `DocumentChangedV4` notification carries for the boundary) and
/// `generation` increments every time the store mapping itself is replaced
/// (a resize retires the old file and opens a new one). Versions are only
/// comparable within one generation: a plugin whose loaded mapping reports a
/// different generation must re-fetch the store path and re-open — never
/// compare versions across mappings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentDeltaSnapshot {
    /// V4 snapshot-store version published for this boundary.
    pub version: u64,
    /// Store-mapping generation; increments when the backing file is
    /// replaced (resize/reopen).
    pub generation: u64,
}

impl HostNotification {
    /// The tab of the drawing a notification names; `None` for one that
    /// concerns the application rather than one drawing (API v65). The ids
    /// are the ones [`HostApi::tab_id`] names.
    pub fn tab(&self) -> Option<u64> {
        match self {
            Self::DocumentChangedV4 { tab_id, .. }
            | Self::DocumentTabClosed { tab_id, .. }
            | Self::SelectionChangedV4 { tab_id, .. }
            | Self::CommandStateChanged { tab_id, .. }
            | Self::DrawingChanged { tab_id, .. }
            | Self::DocumentOpened { tab_id, .. }
            | Self::DocumentChangedRegions { tab_id, .. }
            | Self::SelectionChangedDigest { tab_id, .. }
            | Self::DocumentChangedDelta { tab_id, .. }
            | Self::EntityActivated { tab_id, .. }
            | Self::TabActivated { tab_id, .. }
            | Self::LayersChanged { tab_id }
            | Self::SelectionPropertyEdited { tab_id, .. }
            | Self::PlotWaits { tab_id }
            | Self::MapTilesWanted { tab_id, .. } => Some(*tab_id),
            _ => None,
        }
    }

    /// The API version from which on a plugin can read this. A frame that it
    /// cannot read ends its connection.
    #[cfg(feature = "host")]
    pub(crate) fn since_api(&self) -> u32 {
        match self {
            Self::PanelAction {
                value: Some(crate::dialog::DialogValue::PreviewPoints(_)),
                ..
            } => 114,
            _ => 0,
        }
    }
}

impl Serialize for HostNotification {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut bytes = Vec::new();
        match self {
            HostNotification::InputLine { line } => {
                bytes.push(0);
                bincode::serialize_into(&mut bytes, line).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::Cancel => bytes.push(1),
            HostNotification::DocumentChanged { version } => {
                bytes.push(2);
                bincode::serialize_into(&mut bytes, version).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::SelectionChanged { handles } => {
                bytes.push(3);
                bincode::serialize_into(&mut bytes, handles).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::Raw(data) => {
                bytes.push(4);
                bincode::serialize_into(&mut bytes, data).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::DocumentChangedV4 { tab_id, version } => {
                bytes.push(5);
                bincode::serialize_into(&mut bytes, tab_id).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, version).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::DocumentTabClosed { tab_id } => {
                bytes.push(6);
                bincode::serialize_into(&mut bytes, tab_id).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::SelectionChangedV4 { tab_id, handles } => {
                bytes.push(7);
                bincode::serialize_into(&mut bytes, tab_id).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, handles).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::CommandStateChanged { tab_id, command } => {
                bytes.push(8);
                bincode::serialize_into(&mut bytes, tab_id).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, command).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::DrawingChanged { tab_id, epoch } => {
                bytes.push(9);
                bincode::serialize_into(&mut bytes, tab_id).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, epoch).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::DocumentOpened { tab_id } => {
                bytes.push(10);
                bincode::serialize_into(&mut bytes, tab_id).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::DocumentChangedRegions {
                tab_id,
                version,
                entities,
                records,
            } => {
                bytes.push(11);
                bincode::serialize_into(&mut bytes, tab_id).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, version).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, entities).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, records).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::PanelAction {
                panel_id,
                control_id,
                action,
                value,
            } => {
                bytes.push(12);
                bincode::serialize_into(&mut bytes, panel_id).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, control_id)
                    .map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, action).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, value).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::QuadAction {
                panel_id,
                control_id,
                handles,
                type_keys,
                pick_point,
            } => {
                bytes.push(13);
                bincode::serialize_into(&mut bytes, panel_id).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, control_id)
                    .map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, handles).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, type_keys)
                    .map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, pick_point)
                    .map_err(serde::ser::Error::custom)?;
            }
            HostNotification::SelectionChangedDigest {
                tab_id,
                revision,
                count,
            } => {
                bytes.push(14);
                bincode::serialize_into(&mut bytes, tab_id).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, revision).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, count).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::DocumentChangedDelta {
                tab_id,
                version,
                added,
                modified,
                deleted,
                records,
                snapshot,
                full_refresh_required,
            } => {
                bytes.push(15);
                bincode::serialize_into(&mut bytes, tab_id).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, version).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, added).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, modified).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, deleted).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, records).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, snapshot).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, full_refresh_required)
                    .map_err(serde::ser::Error::custom)?;
            }
            HostNotification::PanelSurfaceEvent {
                panel_id,
                sequence,
                event,
            } => {
                bytes.push(16);
                bincode::serialize_into(&mut bytes, panel_id).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, sequence).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, event).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::Unknown(raw) => bytes.extend_from_slice(raw),
            HostNotification::LayersChanged { tab_id } => {
                bytes.push(22);
                bincode::serialize_into(&mut bytes, tab_id).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::TabActivated { tab_id } => {
                bytes.push(18);
                bincode::serialize_into(&mut bytes, tab_id).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::PlotWaits { tab_id } => {
                bytes.push(21);
                bincode::serialize_into(&mut bytes, tab_id).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::MapTilesWanted { tab_id, source, tiles } => {
                bytes.push(20);
                bincode::serialize_into(&mut bytes, &(tab_id, source, tiles)).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::EntityActivated { tab_id, handle, kind } => {
                bytes.push(17);
                bincode::serialize_into(&mut bytes, tab_id).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, handle).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, kind).map_err(serde::ser::Error::custom)?;
            }
            HostNotification::SelectionPropertyEdited {
                tab_id,
                revision,
                section_id,
                row_id,
                targets,
                value,
            } => {
                bytes.push(19);
                bincode::serialize_into(
                    &mut bytes,
                    &(tab_id, revision, section_id, row_id, targets, value),
                )
                .map_err(serde::ser::Error::custom)?;
            }
        }
        bytes.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for HostNotification {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let bytes = Vec::<u8>::deserialize(deserializer)?;
        if bytes.is_empty() {
            return Err(serde::de::Error::custom("empty HostNotification"));
        }
        let discriminant = bytes[0];
        let rest = &bytes[1..];
        match discriminant {
            0 => bincode::deserialize(rest)
                .map(|line| HostNotification::InputLine { line })
                .map_err(serde::de::Error::custom),
            1 => Ok(HostNotification::Cancel),
            2 => bincode::deserialize(rest)
                .map(|version| HostNotification::DocumentChanged { version })
                .map_err(serde::de::Error::custom),
            3 => bincode::deserialize(rest)
                .map(|handles| HostNotification::SelectionChanged { handles })
                .map_err(serde::de::Error::custom),
            4 => bincode::deserialize(rest)
                .map(HostNotification::Raw)
                .map_err(serde::de::Error::custom),
            5 => bincode::deserialize(rest)
                .map(|(tab_id, version)| HostNotification::DocumentChangedV4 { tab_id, version })
                .map_err(serde::de::Error::custom),
            6 => bincode::deserialize(rest)
                .map(|tab_id| HostNotification::DocumentTabClosed { tab_id })
                .map_err(serde::de::Error::custom),
            7 => bincode::deserialize(rest)
                .map(|(tab_id, handles)| HostNotification::SelectionChangedV4 { tab_id, handles })
                .map_err(serde::de::Error::custom),
            8 => bincode::deserialize(rest)
                .map(|(tab_id, command)| HostNotification::CommandStateChanged { tab_id, command })
                .map_err(serde::de::Error::custom),
            9 => bincode::deserialize(rest)
                .map(|(tab_id, epoch)| HostNotification::DrawingChanged { tab_id, epoch })
                .map_err(serde::de::Error::custom),
            10 => bincode::deserialize(rest)
                .map(|tab_id| HostNotification::DocumentOpened { tab_id })
                .map_err(serde::de::Error::custom),
            11 => {
                let (tab_id, version, entities, records): (
                    u64,
                    u64,
                    Vec<Handle>,
                    Vec<(Handle, String)>,
                ) = bincode::deserialize(rest).map_err(serde::de::Error::custom)?;
                Ok(HostNotification::DocumentChangedRegions {
                    tab_id,
                    version,
                    entities,
                    records,
                })
            }
            12 => {
                let mut cursor = std::io::Cursor::new(rest);
                let panel_id: String =
                    bincode::deserialize_from(&mut cursor).map_err(serde::de::Error::custom)?;
                let control_id: String =
                    bincode::deserialize_from(&mut cursor).map_err(serde::de::Error::custom)?;
                let action: String =
                    bincode::deserialize_from(&mut cursor).map_err(serde::de::Error::custom)?;
                let value: Option<crate::dialog::DialogValue> =
                    bincode::deserialize_from(&mut cursor).map_err(serde::de::Error::custom)?;
                Ok(HostNotification::PanelAction {
                    panel_id,
                    control_id,
                    action,
                    value,
                })
            }
            13 => {
                let mut cursor = std::io::Cursor::new(rest);
                let panel_id: String =
                    bincode::deserialize_from(&mut cursor).map_err(serde::de::Error::custom)?;
                let control_id: String =
                    bincode::deserialize_from(&mut cursor).map_err(serde::de::Error::custom)?;
                let handles: Vec<Handle> =
                    bincode::deserialize_from(&mut cursor).map_err(serde::de::Error::custom)?;
                let type_keys: Vec<String> =
                    bincode::deserialize_from(&mut cursor).map_err(serde::de::Error::custom)?;
                let pick_point: [f64; 3] =
                    bincode::deserialize_from(&mut cursor).map_err(serde::de::Error::custom)?;
                Ok(HostNotification::QuadAction {
                    panel_id,
                    control_id,
                    handles,
                    type_keys,
                    pick_point,
                })
            }
            14 => bincode::deserialize(rest)
                .map(
                    |(tab_id, revision, count)| HostNotification::SelectionChangedDigest {
                        tab_id,
                        revision,
                        count,
                    },
                )
                .map_err(serde::de::Error::custom),
            15 => bincode::deserialize(rest)
                .map(
                    |(
                        tab_id,
                        version,
                        added,
                        modified,
                        deleted,
                        records,
                        snapshot,
                        full_refresh_required,
                    )| {
                        HostNotification::DocumentChangedDelta {
                            tab_id,
                            version,
                            added,
                            modified,
                            deleted,
                            records,
                            snapshot,
                            full_refresh_required,
                        }
                    },
                )
                .map_err(serde::de::Error::custom),
            16 => bincode::deserialize(rest)
                .map(
                    |(panel_id, sequence, event)| HostNotification::PanelSurfaceEvent {
                        panel_id,
                        sequence,
                        event,
                    },
                )
                .map_err(serde::de::Error::custom),
            17 => bincode::deserialize(rest)
                .map(|(tab_id, handle, kind)| HostNotification::EntityActivated {
                    tab_id,
                    handle,
                    kind,
                })
                .map_err(serde::de::Error::custom),
            22 => bincode::deserialize(rest)
                .map(|tab_id| HostNotification::LayersChanged { tab_id })
                .map_err(serde::de::Error::custom),
            18 => bincode::deserialize(rest)
                .map(|tab_id| HostNotification::TabActivated { tab_id })
                .map_err(serde::de::Error::custom),
            19 => bincode::deserialize(rest)
                .map(|(tab_id, revision, section_id, row_id, targets, value)| {
                    HostNotification::SelectionPropertyEdited {
                        tab_id,
                        revision,
                        section_id,
                        row_id,
                        targets,
                        value,
                    }
                })
                .map_err(serde::de::Error::custom),
            20 => bincode::deserialize(rest)
                .map(|(tab_id, source, tiles)| HostNotification::MapTilesWanted { tab_id, source, tiles })
                .map_err(serde::de::Error::custom),
            21 => bincode::deserialize(rest)
                .map(|tab_id| HostNotification::PlotWaits { tab_id })
                .map_err(serde::de::Error::custom),
            _ => Ok(HostNotification::Unknown(bytes)),
        }
    }
}

/// A notification a plugin sends to the host. These are best-effort,
/// full-duplex messages correlated with an optional `command_id`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum PluginNotification {
    Output {
        text: String,
    },
    Error {
        text: String,
    },
    Prompt {
        text: String,
    },
    Progress {
        percent: u8,
    },
    Log {
        level: LogLevel,
        text: String,
    },
    Raw(Vec<u8>),
    /// V4 REPL status update. Discriminant 6.
    ReplStatus {
        status: String,
        message: String,
    },
    /// V13 the runner's notification subscription is live: its main loop
    /// entered and is draining host notifications. The host defers
    /// boot-window broadcasts per process until this ack arrives (and flushes
    /// them then), so a fresh boot's notifications can never race the
    /// runner's startup — the notification-attach determinism the dispatch
    /// table already has. Older hosts decode it through the `Unknown`
    /// passthrough. Discriminant 7.
    ChannelReady,
    /// Fallback for notification variants added in future minor revisions.
    /// Carries the raw bincode payload so an older peer can ignore it without
    /// failing deserialization.
    Unknown(Vec<u8>),
}

impl Serialize for PluginNotification {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut bytes = Vec::new();
        match self {
            PluginNotification::Output { text } => {
                bytes.push(0);
                bincode::serialize_into(&mut bytes, text).map_err(serde::ser::Error::custom)?;
            }
            PluginNotification::Error { text } => {
                bytes.push(1);
                bincode::serialize_into(&mut bytes, text).map_err(serde::ser::Error::custom)?;
            }
            PluginNotification::Prompt { text } => {
                bytes.push(2);
                bincode::serialize_into(&mut bytes, text).map_err(serde::ser::Error::custom)?;
            }
            PluginNotification::Progress { percent } => {
                bytes.push(3);
                bincode::serialize_into(&mut bytes, percent).map_err(serde::ser::Error::custom)?;
            }
            PluginNotification::Log { level, text } => {
                bytes.push(4);
                bincode::serialize_into(&mut bytes, level).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, text).map_err(serde::ser::Error::custom)?;
            }
            PluginNotification::Raw(data) => {
                bytes.push(5);
                bincode::serialize_into(&mut bytes, data).map_err(serde::ser::Error::custom)?;
            }
            PluginNotification::ReplStatus { status, message } => {
                bytes.push(6);
                bincode::serialize_into(&mut bytes, status).map_err(serde::ser::Error::custom)?;
                bincode::serialize_into(&mut bytes, message).map_err(serde::ser::Error::custom)?;
            }
            PluginNotification::ChannelReady => bytes.push(7),
            PluginNotification::Unknown(raw) => bytes.extend_from_slice(raw),
        }
        bytes.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for PluginNotification {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let bytes = Vec::<u8>::deserialize(deserializer)?;
        if bytes.is_empty() {
            return Err(serde::de::Error::custom("empty PluginNotification"));
        }
        let discriminant = bytes[0];
        let rest = &bytes[1..];
        match discriminant {
            0 => bincode::deserialize(rest)
                .map(|text| PluginNotification::Output { text })
                .map_err(serde::de::Error::custom),
            1 => bincode::deserialize(rest)
                .map(|text| PluginNotification::Error { text })
                .map_err(serde::de::Error::custom),
            2 => bincode::deserialize(rest)
                .map(|text| PluginNotification::Prompt { text })
                .map_err(serde::de::Error::custom),
            3 => bincode::deserialize(rest)
                .map(|percent| PluginNotification::Progress { percent })
                .map_err(serde::de::Error::custom),
            4 => {
                let (level, text): (LogLevel, String) =
                    bincode::deserialize(rest).map_err(serde::de::Error::custom)?;
                Ok(PluginNotification::Log { level, text })
            }
            5 => bincode::deserialize(rest)
                .map(PluginNotification::Raw)
                .map_err(serde::de::Error::custom),
            6 => bincode::deserialize(rest)
                .map(|(status, message)| PluginNotification::ReplStatus { status, message })
                .map_err(serde::de::Error::custom),
            7 => Ok(PluginNotification::ChannelReady),
            _ => Ok(PluginNotification::Unknown(bytes)),
        }
    }
}

/// An add-on package's entry point: its manifest, optional ribbon tab, and
/// command dispatch. Built-in (in-tree) and dynamically-loaded (cdylib) plugins
/// implement the same trait from this crate, so an out-of-tree add-on targets
/// the stable contract rather than the host binary.
pub trait BuiltinPlugin: Send + Sync {
    fn manifest(&self) -> &'static PluginManifest;
    fn ribbon(&self) -> Box<dyn CadModule>;
    fn dispatch(&self, host: &mut dyn HostApi, cmd: &str) -> bool;

    /// Long-running REPL code execution (API v4). The plugin may start the
    /// work on another thread and call `respond` when finished; the runner
    /// will forward the result to the host. The supplied `host` is the active
    /// document tab's API surface, so the REPL session is tied to a tab.
    ///
    /// Returning `false` means the plugin does not support code execution.
    fn start_execute_code(
        &mut self,
        _host: &mut dyn HostApi,
        _command_id: u64,
        _code: &str,
        _source: CommandSource,
        _respond: Box<dyn FnOnce(ExecutionResult) + Send>,
    ) -> bool {
        false
    }

    /// State-only callback for host-to-plugin notifications. Added in API v4;
    /// the V4 runner guarantees it is only called for plugins that report
    /// API major 4 or newer.
    fn on_notification(&mut self, _command_id: Option<u64>, _notification: HostNotification) {}

    /// A host notification together with the request path of the drawing it
    /// names (API v65). `host` reaches that drawing: a request made through
    /// it is served there, whichever drawing is in front; for a notification
    /// that names no drawing, in the drawing in front. The default ignores
    /// `host`, so a plugin of an older API sees only `on_notification`. The
    /// runner calls this for plugins that report API v65 or newer, and then
    /// does not call [`Self::on_notification`].
    fn on_notification_with_host(
        &mut self,
        host: &mut dyn HostApi,
        command_id: Option<u64>,
        notification: HostNotification,
    ) {
        let _ = host;
        self.on_notification(command_id, notification);
    }

    /// Lifecycle callback invoked once after the runner connects. The plugin
    /// receives the active document tab's `HostApi` so it can set up worker
    /// threads or cache `plugin_request_sender()` before any user command runs.
    ///
    /// Added in API v5. The runner only calls this for plugins that report API
    /// major 5 or newer.
    fn on_load(&mut self, _host: &mut dyn HostApi) {}

    /// Entity-class display declarations (API v10): the XDATA
    /// class-identity keys the plugin stamps on entities, mapped to the
    /// display labels the host shows while this plugin is loaded (e.g. the
    /// Properties panel title becomes `"Linear Element (Line)"`). Display-only
    /// — the labels never round-trip the drawing and never govern behavior;
    /// entities carry only the stable identity keys in their XDATA.
    ///
    /// The default (`None`) declares no entity classes. The runner only calls
    /// this for plugins whose exported `ocs_plugin_api_version` symbol reports
    /// API major 10 or newer, so older cdylibs are never touched past their
    /// vtable.
    fn entity_classes(&self) -> Option<&'static EntityClasses> {
        None
    }

    /// A drag event for one of this plugin's declared custom grips (API v11).
    ///
    /// The host calls this for the begin/move/settle/cancel phases of a drag
    /// on a grip this plugin declared — and only for this plugin. `host` is a
    /// full [`HostApi`] session: from inside the settle callback the plugin
    /// can read the document/records and write — including opening its own
    /// [`HostApi::push_undo`] scope — as the settle's only write window.
    /// The settled drag totals exactly the plugin's one labeled undo step;
    /// the host records none of its own.
    ///
    /// The returned [`CustomGripResponse::preview`] replaces the plugin's
    /// live preview wire set; it is the only feedback the host shows during
    /// the drag — the host draws no ghost and moves nothing. Cancel means
    /// drop preview state with zero writes.
    ///
    /// The host guards this call: a panicking handler is contained and
    /// reported, never fatal. The runner only calls this for plugins whose
    /// exported `ocs_plugin_api_version` symbol reports API major 11 or
    /// newer, so older cdylibs are never touched past their vtable.
    fn on_custom_grip_event(
        &mut self,
        _host: &mut dyn HostApi,
        _event: CustomGripEvent,
    ) -> CustomGripResponse {
        CustomGripResponse::default()
    }

    /// A quad cursor menu pick on one of this plugin's registered quad panels
    /// (API v15). Delivered only to the OWNING plugin: the host intercepts
    /// the `quadplugin:<plugin_id>:<panel_id>:<control_id>` dispatch and
    /// routes it here (the pick head of the v7 PanelAction story, quad
    /// thereof). `handles` / `type_keys` are the quad target's selection at
    /// dispatch time (the host aligned hover-to-selection semantics before
    /// delivering), `pick_point` is context-only (the host supplies a
    /// best-effort world point; `[0.0; 3]` when none).
    ///
    /// `host` is a full [`HostApi`] session — reads and writes follow the
    /// same laws as the custom-grip settle (v11): the plugin opens its own
    /// [`HostApi::push_undo`] scope for writes.
    ///
    /// The host guards this call: a panicking handler is contained and
    /// reported, never fatal. The runner only calls this for plugins whose
    /// exported `ocs_plugin_api_version` symbol reports API major 15 or
    /// newer, so older cdylibs are never touched past their vtable. The
    /// default does nothing (old builtin plugins keep compiling).
    fn on_quad_action(
        &mut self,
        _host: &mut dyn HostApi,
        _panel_id: &str,
        _control_id: &str,
        _handles: &[Handle],
        _type_keys: &[&str],
        _pick_point: [f64; 3],
    ) {
    }

    /// The typed operations this plugin offers to AI clients over the
    /// automation bridge (API v25). The host lists them with the plugin and
    /// calls one through [`Self::call_tool`]. The default offers none.
    ///
    /// The runner only calls this for plugins whose exported
    /// `ocs_plugin_api_version` symbol reports API major 25 or newer.
    fn tools(&self) -> Vec<PluginTool> {
        Vec::new()
    }

    /// Run one of [`Self::tools`] (API v25). `arguments` is the JSON object
    /// the client sent, already checked against the tool's `input_schema`;
    /// the result is a JSON value as text, an `Err` a message for the client.
    ///
    /// `host` is the active tab's full [`HostApi`]: the host wraps the whole
    /// call in one undo step named after the tool, so every write the call
    /// makes undoes together. The host guards this call: a panic is contained
    /// and reported as an error.
    fn call_tool(
        &mut self,
        _host: &mut dyn HostApi,
        name: &str,
        _arguments: &str,
    ) -> Result<String, String> {
        Err(format!("unknown tool '{name}'"))
    }

    /// More ribbon tabs beside [`Self::ribbon`] (API v31). A tab with
    /// [`RibbonTab::contextual`] set is shown only while the selection holds
    /// an entity its rule matches, the way a corridor or alignment gets its
    /// own tab while it is selected.
    ///
    /// The runner only calls this for plugins whose exported
    /// `ocs_plugin_api_version` symbol reports API major 31 or newer.
    fn ribbon_tabs(&self) -> Vec<RibbonTab> {
        Vec::new()
    }

    /// The plugin's declarations as JSON text (API v47, additive):
    /// capabilities, record schemas and commands; later versions add kinds.
    /// `None` for a plugin without declarations (the default).
    ///
    /// The text is data of the plugin binary, returned as text and not as a
    /// struct so that a plugin compiled against an older API keeps loading
    /// when the declarations grow. The runner calls this only for plugins
    /// whose exported `ocs_plugin_api_version` reports API major 47 or
    /// newer.
    ///
    /// Top-level keys the host reads today:
    ///
    /// - `record_schemas`: a list of `{ "app", "schema_version", "schema" }`,
    ///   one per record app the plugin's manifest declares. `schema` is a
    ///   JSON Schema of the record's JSON form; a schema for an app the
    ///   manifest does not declare is ignored.
    /// - `capabilities`: a list of names.
    /// - `commands`: a list of `{ "id", "title", "kind", "op",
    ///   "input_schema", "undo_label" }` (stage S07). `kind` is `Command`
    ///   (the plugin carries the command out itself, through the existing
    ///   dispatch) or `HostOp` (the host runs the operation `op` names,
    ///   validating arguments against `input_schema` and opening the
    ///   command's `undo_label` step). `Recipe` is refused in this stage.
    ///   Commands are validated once when the plugin loads; an invalid one
    ///   is dropped with an error line and never stops the others. These
    ///   are the only keys read: a command that names any other key — the
    ///   plan's `applies_to`, or a key of a later stage — is dropped with
    ///   an error line naming the key. A declared command places nothing
    ///   in a ribbon or a context menu yet; it is listed by the command
    ///   reads and runs through the dispatch or the op it names.
    /// - `context_menu` (API v53): a list of `{ "id", "label" }` entries.
    ///   While the selection holds an entity carrying XDATA of one of the
    ///   manifest's `xdata_apps`, the host shows them as their own group at
    ///   the end of its right-click menu; picking one calls
    ///   [`Self::on_context_menu`] with the entry's `id`.
    /// - `region_decoders` (API v66): a list of `{ "name", "extensions" }`
    ///   entries. Images of files with one of the extensions are drawn
    ///   through [`Self::region_info`] and [`Self::decode_region`].
    /// - `xdata_properties` (API v69): a list of `{ "app", "title",
    ///   "separator", "rows": [{ "key", "label" }] }` entries, `app` one of the
    ///   manifest's `xdata_apps`. While the plugin is loaded, the Properties
    ///   window shows an entity's record under `app` as a read-only section
    ///   `title` (default: the app), with one row per declared key the
    ///   record holds as a `key<separator>value` string (separator default
    ///   `=`), in declared order, named by its `label` (default: the key).
    ///   Undeclared strings stay out, as does the record's raw row.
    /// - `sheet_setup` (API v108): `true` when the plugin offers title blocks
    ///   for new sheets through [`Self::sheet_setups`] and
    ///   [`Self::on_sheets_made`].
    fn declarations(&self) -> Option<&'static str> {
        None
    }

    /// A double-click on `handle`, an entity carrying XDATA of one of this
    /// plugin's manifest `xdata_apps` (API v53). `point` is the clicked
    /// world point. Return `true` when the plugin handled it (opened its own
    /// dialog or panel, say); `false` lets the host open its own editor, as
    /// it does for any other entity.
    ///
    /// The host asks before its built-in editors, after its locked-layer
    /// check, and wraps the call in one undo step: everything the plugin
    /// writes from here undoes together. The host guards this call: a panic
    /// or a transport error counts as `false`. The runner only calls this
    /// for plugins whose exported `ocs_plugin_api_version` reports API
    /// major 53 or newer.
    fn on_double_click(
        &mut self,
        _host: &mut dyn HostApi,
        _handle: Handle,
        _point: [f64; 3],
    ) -> bool {
        false
    }

    /// A pick of the right-click menu entry `id`, one of this plugin's
    /// declared `context_menu` entries (API v53). `handles` are the selected
    /// entities carrying XDATA of one of the manifest's `xdata_apps`, in
    /// selection order; there is at least one. Return `true` when the plugin
    /// handled the pick.
    ///
    /// The host wraps the call in one undo step, as for
    /// [`Self::on_double_click`], and guards it the same way: a panic or a
    /// transport error counts as `false`. The runner only calls this for
    /// plugins whose exported `ocs_plugin_api_version` reports API major 53
    /// or newer.
    fn on_context_menu(&mut self, _host: &mut dyn HostApi, _id: &str, _handles: &[Handle]) -> bool {
        false
    }

    /// Size and georeference of the raster at `path`, for a plugin that
    /// declares a region decoder (API v66): the `region_decoders` key of its
    /// declarations lists the file extensions it reads, and the host asks
    /// only for those. `None` when the plugin does not read this file; the
    /// host then tries its other decoders.
    ///
    /// The host asks a second instance of the plugin that it starts for
    /// decoding alone, the first time a file of a declared extension needs
    /// it, from a worker or plot thread. That instance gets no notifications
    /// and serves no document, so this method and [`Self::decode_region`]
    /// must not rely on what a command or a panel set up. The runner only
    /// calls this for plugins whose exported `ocs_plugin_api_version`
    /// reports API major 66 or newer.
    fn region_info(&mut self, _path: &str) -> Option<RegionRasterInfo> {
        None
    }

    /// The source pixels `rect` (`[x, y, w, h]`, top-left origin, full
    /// resolution, inside the raster) of `path` resampled to `out`
    /// (`width, height`): exactly `out.0 × out.1` RGBA pixels, top row first
    /// (API v66). The runner hands them to the host through shared memory.
    /// Called from the decoding instance described at
    /// [`Self::region_info`]; a view or a plot asks for the part it shows,
    /// at the pixels it needs, so `out` is at most 4096 pixels along a side.
    fn decode_region(
        &mut self,
        _path: &str,
        _rect: [u32; 4],
        _out: (u32, u32),
    ) -> Result<Vec<u8>, String> {
        Err("this plugin decodes no rasters".to_string())
    }

    /// What the plugin offers for new sheets on a paper (API v108), for a
    /// plugin with the `sheet_setup` key in its declarations.
    ///
    /// `request` is `{ "paper": { "width", "height" } }`: millimetres, as the
    /// sheet lies. The answer is a list of `{ "id", "label", "margins":
    /// { "left", "right", "top", "bottom" } }`, one entry for each title
    /// block that fits this paper, with the margins in millimetres that keep
    /// the views clear of it. The host leaves out an entry whose margins it
    /// cannot use, and shows the name of the plugin after the label.
    ///
    /// The host does not wait for the answer: its window stays usable, and
    /// shows the choices of a plugin that answers within two seconds. The
    /// plugin can read the drawing and send messages meanwhile; every other
    /// request is refused. The runner only calls this for plugins whose
    /// exported `ocs_plugin_api_version` reports API major 108 or newer.
    fn sheet_setups(
        &mut self,
        _host: &mut dyn HostApi,
        _request: &serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        Ok(serde_json::Value::Array(Vec::new()))
    }

    /// Sheets were made or changed with the sheet setup `id` of this plugin
    /// (API v108): draw the title block on them.
    ///
    /// `request` is `{ "id", "set", "sheets": [{ "number", "layout",
    /// "viewport" }], "kept": [...] }`. `set` is the name of the set,
    /// `viewport` the handle in hexadecimal. `sheets` are new; `kept` were
    /// there before the set was changed, and their viewports have moved to
    /// the margins of `id`.
    ///
    /// The host holds one undo step open around the call: what the plugin
    /// writes undoes together with the sheets, an undo group of the plugin
    /// joins that step, and undo is refused. On an error the sheets stay and
    /// the host shows the text, so remove what is half done first. The runner
    /// only calls this for plugins whose exported `ocs_plugin_api_version`
    /// reports API major 108 or newer.
    fn on_sheets_made(
        &mut self,
        _host: &mut dyn HostApi,
        _request: &serde_json::Value,
    ) -> Result<(), String> {
        Ok(())
    }

    /// Whether the plugin exchanges none of the codec's types with the host
    /// (API v90). Such a plugin is not matched on the wire schema, so a
    /// change of the codec types leaves it working; its `plugin.toml` says
    /// `wire_schema = "none"`.
    ///
    /// It reads and changes the drawing with [`crate::drawing`] and the other
    /// host operations, runs commands, and has its ribbon, panels, dialogs,
    /// interactive commands, grips and notifications as any plugin. The calls
    /// that take or give an entity, a document, a record or a layer in the
    /// codec's types are refused with a message that names the call. An
    /// interactive command keeps what it collected and ends with `Dispatch` of
    /// a command of the plugin, which writes it, in place of `Commit`.
    fn codec_free(&self) -> bool {
        false
    }
}

/// What a plugin's region decoder knows of a raster before reading pixels
/// (API v66): see [`BuiltinPlugin::region_info`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RegionRasterInfo {
    /// Full-resolution size in pixels.
    pub width: u32,
    pub height: u32,
    /// The placement the file carries in itself, when it has one.
    pub georef: Option<RegionRasterGeoref>,
}

/// A raster's own placement (API v66): the affine map from the upper-left
/// corners of its pixels to map coordinates (`x = t0 + t1·col + t2·row`,
/// `y = t3 + t4·col + t5·row`, the GDAL order), and whether those
/// coordinates are in metres.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RegionRasterGeoref {
    pub transform: [f64; 6],
    pub metres: bool,
}

/// One operation a plugin offers to AI clients (API v25): see
/// [`BuiltinPlugin::tools`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginTool {
    /// Unique within the plugin; `[a-z0-9_]`, as clients address it.
    pub name: String,
    /// What the tool does and when to use it, written for the AI client.
    pub description: String,
    /// JSON Schema of the `arguments` object, as JSON text.
    pub input_schema: String,
}

/// What kind of command-line input the active [`InteractiveCommand`] step awaits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "host", derive(serde::Serialize, serde::Deserialize))]
pub enum InteractiveInputKind {
    /// Normal viewport point, object pick, or selection step.
    #[default]
    Point,
    /// Single-token command-line input (numbers, keywords): hides coordinate
    /// dynamic-input boxes and submits on Space or Enter.
    SingleToken,
    /// Free-form command-line text: preserves letter case, bypasses math
    /// evaluation, and keeps Space literal until Enter submits.
    FreeText,
    /// A number of the given kind (API v50), submitted as a
    /// [`InteractiveInputKind::SingleToken`] step is. The host reads the typed
    /// text with its entry reader (arithmetic such as `=2*4`) and hands the
    /// plugin the plain number; text that does not read as one, such as a
    /// keyword, reaches the plugin as typed.
    Number(NumberKind),
    /// A point step that also takes typed text (API v105). It is a
    /// [`InteractiveInputKind::Point`] step in every other respect: object
    /// snaps, tracking and the coordinate boxes work, and a typed coordinate
    /// (absolute, relative or polar) arrives as the point. Text that is not a
    /// point, such as a keyword, reaches the plugin through
    /// [`InteractiveCommand::on_text_input`].
    ///
    /// `number` says what a bare number is. `None`: a distance along the
    /// cursor direction, as at any point prompt. `Some(kind)`: the step's own
    /// answer (a distance or an angle), handed on as a
    /// [`InteractiveInputKind::Number`] step's is.
    PointOrText { number: Option<NumberKind> },
}

/// What an [`InteractiveInputKind::Number`] step reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "host", derive(serde::Serialize, serde::Deserialize))]
pub enum NumberKind {
    /// A real number with no unit.
    Real,
    /// A whole number.
    Integer,
}

/// A point-driven interactive command a plugin starts via
/// [`HostApi::start_interactive`]. The host shows the prompt, collects points —
/// clicked in the viewport, or fed as coordinates over the `--serve` automation
/// API — and commits the entities the command yields, exactly like a built-in
/// tool. This is the plugin-facing slice of the host's command machinery; it
/// covers click-to-place placement without exposing the host's internal command
/// trait.
pub trait InteractiveCommand: Send {
    /// Prompt for the next point.
    fn prompt(&self) -> String;
    /// A point was supplied (clicked or typed `x,y[,z]`). Returns the next step.
    fn on_point(&mut self, pt: [f64; 3]) -> CommandStep;
    /// Enter pressed with no point — e.g. to finish a multi-point command.
    fn on_enter(&mut self) -> CommandStep {
        CommandStep::Cancel
    }

    /// When `true`, the next input picks an existing **entity** (the user clicks
    /// on it; over `--serve`, a handle is supplied) rather than a free point —
    /// the host then calls [`on_object_pick`](Self::on_object_pick). Use this to
    /// reference existing geometry (e.g. connect a pipe between two structures).
    fn needs_object_pick(&self) -> bool {
        false
    }
    /// An existing entity was picked: its `handle` and the pick point. Read the
    /// entity's data (XDATA / geometry) via `HostApi`, keyed by the handle.
    fn on_object_pick(&mut self, _handle: Handle, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    /// Real-time preview geometry (lines, arcs, polylines) to render as the cursor moves.
    /// Each wire can specify custom vertices and an optional color (defaults to host cyan).
    fn on_cursor_move(&mut self, _pt: [f64; 3]) -> Vec<PreviewWire> {
        Vec::new()
    }

    /// When `true`, the host enters selection-gathering mode (as for `ssget`).
    /// The user can pick objects or use window/crossing drag selection.
    /// Handled selections trigger [`on_selection_complete`](Self::on_selection_complete).
    fn is_selection_gathering(&self) -> bool {
        false
    }

    /// When `true` (and `is_selection_gathering` is true), the host permits
    /// window and crossing box drag selections to be completed.
    fn accepts_drag_selection(&self) -> bool {
        false
    }

    /// Called after a selection action completes while `is_selection_gathering` is true.
    /// `handles` is the full set of currently selected entities.
    fn on_selection_complete(&mut self, _handles: Vec<Handle>) -> CommandStep {
        CommandStep::NeedPoint
    }

    /// Returns `true` when selection should reject entities on locked layers (e.g. ssget ":L").
    fn selection_rejects_locked_layers(&self) -> bool {
        false
    }

    /// An optional declarative modal dialog to display while this interactive command is active.
    fn modal_dialog(&self) -> Option<crate::dialog::DialogDef> {
        None
    }

    /// User submitted or cancelled the modal dialog.
    fn on_dialog_response(&mut self, _response: crate::dialog::DialogResponse) -> CommandStep {
        CommandStep::Done
    }

    /// Pending panel updates buffered during interactive command execution (API v7, additive).
    fn take_pending_panel_updates(
        &mut self,
    ) -> Vec<(
        String,
        std::collections::HashMap<String, crate::dialog::DialogValue>,
    )> {
        Vec::new()
    }

    /// An interaction event (button click, choice select, file picked, etc.)
    /// occurred inside an open modal dialog.
    fn on_dialog_action(
        &mut self,
        _event: crate::dialog::DialogEvent,
    ) -> crate::dialog::DialogActionResponse {
        crate::dialog::DialogActionResponse::None
    }

    /// Mid-command Ctrl+Z (API v24). A command that collects several inputs
    /// can take the undo itself — drop its last point and return the next
    /// step, usually [`CommandStep::NeedPoint`], with `prompt` and
    /// `on_cursor_move` following the shortened state — the way the host's
    /// own multi-point commands pop their last vertex. `None` (the default)
    /// leaves Ctrl+Z to the document undo.
    ///
    /// Only plugins whose manifest declares API v24 or newer are asked, and
    /// the runner calls this slot only for plugins built against v24 or
    /// newer, so older plugins keep the document undo. Out of process the
    /// call carries no `HostApi`: it changes the command's own state and
    /// answers with a step.
    fn on_undo_step(&mut self) -> Option<CommandStep> {
        None
    }

    /// What kind of command-line input the current step expects (API v27).
    fn input_kind(&self) -> InteractiveInputKind {
        InteractiveInputKind::Point
    }

    /// Command-line text submitted while [`Self::input_kind`] awaits text (API v27).
    fn on_text_input(&mut self, _text: &str) -> CommandStep {
        CommandStep::NeedPoint
    }

    /// An object pick answered as a reference (API v52, additive): the same
    /// pick [`Self::on_object_pick`] serves, with the registry kind of the
    /// picked object and, where the host can name one from the pick point,
    /// the zero-based slot of the picked element. The host sends this answer
    /// only to plugins whose manifest declares v52 or newer, and only for an
    /// object of a registered kind; every other pick stays on
    /// [`Self::on_object_pick`]. The default declines, exactly like the
    /// legacy pick default.
    fn on_object_pick_ref(&mut self, _pick: ObjectPickRef) -> CommandStep {
        CommandStep::Cancel
    }
    /// The point ortho, polar tracking and the Shift axis lock measure the
    /// next point from (API v71, additive), in world coordinates. A command
    /// that continues a run another command began (one segment written per
    /// click, then [`HostApi::start_interactive`] again) names the end of
    /// that run here, since the host keeps no last point across the restart.
    /// The host reads it when the command starts and after each step; `None`
    /// (the default) keeps the host's own last point. Only plugins whose
    /// manifest declares v71 or newer are asked.
    fn drafting_base(&self) -> Option<[f64; 3]> {
        None
    }
}

/// Maximum number of `PreviewWire::Entity` items the host tessellates per
/// cursor-move preview frame, so a runaway plugin cannot stall cursor tracking.
pub const MAX_PLUGIN_PREVIEW_ENTITIES: usize = 64;

/// A preview wire rendered in real-time during interactive commands.
/// Supports straight polylines as well as analytical circles and arcs
/// that render via GPU shaders with infinite smoothness, plus native
/// entity previews (API v116) rendered through the host's GPU pipeline.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "host", derive(serde::Serialize, serde::Deserialize))]
pub enum PreviewWire {
    /// A connected sequence of straight line segments in world space.
    Polyline {
        points: Vec<[f64; 3]>,
        color: Option<[f32; 4]>,
    },
    /// An analytical circle rendered with sub-pixel GPU anti-aliasing.
    Circle {
        center: [f64; 3],
        radius: f64,
        color: Option<[f32; 4]>,
    },
    /// An analytical circular arc swept counter-clockwise from `start_angle_rad` to `end_angle_rad`.
    Arc {
        center: [f64; 3],
        radius: f64,
        start_angle_rad: f64,
        end_angle_rad: f64,
        color: Option<[f32; 4]>,
    },
    /// A transient entity rendered through the host's native GPU preview
    /// pipeline (`Scene::wires_for_entities`), including SDF glyphs for
    /// `Text` and `MText`. If `common.handle` is non-null, the host hides
    /// that original entity while the preview is active (API v116).
    Entity(Box<EntityType>),
}

impl PreviewWire {
    /// Create a polyline preview wire with default host cyan color.
    pub fn new(points: Vec<[f64; 3]>) -> Self {
        Self::Polyline {
            points,
            color: None,
        }
    }

    /// Optional RGBA color (0.0 to 1.0) specified for this preview wire.
    pub fn color(&self) -> Option<[f32; 4]> {
        match self {
            Self::Polyline { color, .. } => *color,
            Self::Circle { color, .. } => *color,
            Self::Arc { color, .. } => *color,
            Self::Entity(_) => None,
        }
    }

    /// Create a native GPU entity preview (API v116).
    pub fn entity(entity: EntityType) -> Self {
        Self::Entity(Box::new(entity))
    }

    /// Create a polyline preview wire with a custom RGBA color.
    pub fn with_color(points: Vec<[f64; 3]>, color: [f32; 4]) -> Self {
        Self::Polyline {
            points,
            color: Some(color),
        }
    }

    /// Create a straight line segment preview between two points.
    pub fn line(from: [f64; 3], to: [f64; 3], color: Option<[f32; 4]>) -> Self {
        Self::Polyline {
            points: vec![from, to],
            color,
        }
    }

    /// Create an analytical circle preview.
    pub fn circle(center: [f64; 3], radius: f64, color: Option<[f32; 4]>) -> Self {
        Self::Circle {
            center,
            radius,
            color,
        }
    }

    /// Create an analytical circular arc preview.
    pub fn arc(
        center: [f64; 3],
        radius: f64,
        start_angle_rad: f64,
        end_angle_rad: f64,
        color: Option<[f32; 4]>,
    ) -> Self {
        Self::Arc {
            center,
            radius,
            start_angle_rad,
            end_angle_rad,
            color,
        }
    }
}

impl From<Vec<[f64; 3]>> for PreviewWire {
    fn from(points: Vec<[f64; 3]>) -> Self {
        Self::new(points)
    }
}

// ── Plugin grip surface (API v11, additive) ────────────────────────────────
//
// Three surfaces, one rule: plugin DECLARED, plugin OWNED. The host renders,
// hit-tests and drags custom grips, but it never interprets them — every
// semantic decision lives in the declaring plugin. The host applies no entity
// mutation, constraint or record of its own when a custom grip settles; the
// plugin learns of the drag through live [`CustomGripEvent`] frames, shows a
// preview through the existing [`PreviewWire`] channel, and applies the settle
// with its own HostApi writes inside its own [`HostApi::push_undo`] scope.

/// One built-in grip of an entity as enumerated by
/// [`HostApi::entity_grips`](HostApi::entity_grips) (API v11).
///
/// The shape and field semantics mirror the automation `grips` read: `grip_id`
/// ist the entity-local grip index, `point` the grip's world position, and
/// `moves_entity` true for translate grips (the same flag the interactive
/// viewport uses to whole-entity moves).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GripInfo {
    pub grip_id: usize,
    pub point: [f64; 3],
    #[serde(default)]
    pub moves_entity: bool,
    /// Debug name of the grip shape (e.g. `"Square"`).
    pub shape: String,
    /// Drag constraint direction, when the built-in grip declares one.
    #[serde(default)]
    pub axis: Option<[f64; 3]>,
}

/// Marker shape a plugin requests for a custom grip point (API v11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PluginGripShape {
    #[default]
    Square,
    Circle,
    Triangle,
}

/// The reference a grip is anchored to (API v52, additive): the object
/// reference plus the field path — and, where the field decodes to a list,
/// the slot in it — whose current value is the grip's position. The host
/// computes the grip point from the object's record at declaration time
/// through the same decode the bounded reads serve, so the grip sits where
/// the record says instead of where a possibly stale absolute point said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginGripRef {
    /// The registry kind of the anchored object (the kind `entity.resolve@1`
    /// reports for the handle).
    pub kind: String,
    /// The anchored object's handle.
    pub handle: Handle,
    /// The field path under the kind's catalog (e.g.
    /// `"/civil/geometry_points"`) whose value holds the grip position.
    pub path: String,
    /// The zero-based slot in the field's value when it decodes to a list
    /// (an alignment geometry point, a surface point); `None` when the
    /// field's value is itself a point.
    #[serde(default)]
    pub slot: Option<u32>,
}

/// One grip declaration of the v52 reference-anchored batch (API v52,
/// additive; the payload of [`HostApi::set_plugin_grips_ref`]).
///
/// The declaration carries today's [`PluginGrip`] untouched — its id, its
/// optional ownership anchor, its constraints and its shape — beside an
/// optional reference anchor. `reference: Some` anchors the grip to a
/// record value: the host computes the point from the object's record at
/// declaration time and the computed point replaces `grip.point`; the
/// existing axis and XY-plane constraints and every drag rule apply to the
/// computed point exactly as to an absolute one. `reference: None` behaves
/// exactly like the same grip in the v11 declaration.
///
/// The v11 [`PluginGrip`] struct keeps its exact shape: a bincode payload
/// shorter than its struct is a decode error, so the struct must not grow —
/// the anchor rides the new batch instead (the v51 `UpdatePanelValues`
/// law: a new capability is a new tail variant, the old variant's bytes
/// stay byte-identical).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginGripDecl {
    /// The grip as it declares today.
    pub grip: PluginGrip,
    /// The reference anchor, when the grip is anchored to a record value
    /// instead of an absolute point.
    #[serde(default)]
    pub reference: Option<PluginGripRef>,
}

/// One grip declaration of the v70 batch (API v70, additive; the payload of
/// [`HostApi::set_plugin_grips_based`]): today's [`PluginGrip`] untouched,
/// beside the point the drag's drafting aids measure from.
///
/// Ortho, polar tracking and the Shift axis lock measure a grip drag from
/// the grip's own point. A grip that moves one end of a straight element
/// names the element's other end here, so ortho keeps the element straight
/// and polar tracking turns it to the tracked angle, whatever the grip's
/// starting point. `None` keeps today's behaviour. The axis constraint, the
/// snaps and every event rule are unchanged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginGripBased {
    /// The grip as it declares today.
    pub grip: PluginGrip,
    /// The absolute world point ortho, polar tracking and the axis lock
    /// measure the drag from.
    #[serde(default)]
    pub drafting_base: Option<[f64; 3]>,
}

/// Where [`HostApi::set_draw_order`] puts entities in their space's draw
/// order (API v81, additive).
///
/// `Front` and `Back` move them past every other entity of the space;
/// `Above` and `Under` place them just above the topmost, or just under the
/// lowest, of the named reference entities. The moved entities keep their
/// order among themselves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DrawOrderPlacement {
    Front,
    Back,
    Above(Vec<Handle>),
    Under(Vec<Handle>),
}

/// A plugin-declared custom grip point (API v11).
///
/// The whole batch passed to
/// [`set_plugin_grips`](HostApi::set_plugin_grips) REPLACES the declaring
/// plugin's previous set; an empty batch clears it. Declaration is
/// session-only display state: it is never written to the drawing file, and
/// the plugin re-declares after its own notification boundaries
/// (pull model — [`on_notification`](BuiltinPlugin::on_notification)).
///
/// `point` is an ABSOLUTE world point. The host never moves, offsets or
/// auto-follows it when the `anchor` entity moves; an anchor exists for
/// ownership scoping and hit-test legibility only. `axis`, when present,
/// hard-constrains interactive drags to that direction line through the
/// point; the drag events carry the projected point on the line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginGrip {
    pub grip_id: u64,
    #[serde(default)]
    pub anchor: Option<Handle>,
    pub point: [f64; 3],
    #[serde(default)]
    pub axis: Option<[f64; 3]>,
    /// API v21: constrain every custom-grip event to the original world-XY
    /// plane. `false` preserves the legacy camera-target-plane behavior.
    #[serde(default)]
    pub xy_plane: bool,
    #[serde(default)]
    pub shape: PluginGripShape,
}

/// Drag phase of a [`CustomGripEvent`] (API v11).
///
/// Move events are coalesced (at most one is in flight to the plugin;
/// superseded cursor positions are dropped); the settle and cancel phases
/// are never coalesced or dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CustomGripPhase {
    Begin,
    Move,
    Settle,
    Cancel,
}

/// One drag event delivered to the owning plugin (API v11).
///
/// `point` is the CURRENT drag point: the projected cursor point with a
/// hard-constrained axis, the point on the constraint line. The settle event
/// carries the final point; cancel lets the plugin drop preview state with
/// zero writes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomGripEvent {
    pub grip_id: u64,
    pub phase: CustomGripPhase,
    pub point: [f64; 3],
    #[serde(default)]
    pub anchor: Option<Handle>,
}

/// The plugin's answer to a [`CustomGripEvent`] (API v11, additive).
///
/// `preview` REPLACES the plugin's live preview wire set; analytical arcs
/// and circles render GPU-smooth. The plugin's preview is the only
/// host-invented live feedback — the host draws no ghost of its own and
/// moves nothing on its own during the drag.
///
/// `live_entities` (API v12, additive) is the plugin-directed LIVE-GEOMETRY
/// channel — the plugin-owned twin of what a built-in grip drag shows: the
/// CURRENT geometry of every affected entity (`(handle, entity)` pairs,
/// computed by the plugin from the drag point, exactly what the settle will
/// commit). The host applies them during the drag through the same
/// visual-only dynamic phase its own grip drags use — the elements visibly
/// move, ZERO history steps are recorded mid-drag, the whole visual state is
/// discarded byte-identically on cancel, and the settle RESTORES the
/// originals before the plugin's authoritative writes land in its own one
/// undo scope. The host still interprets nothing: the plugin computes and
/// returns every affected entity's live geometry per move. A response
/// carrying only `preview` behaves exactly as before — the drawing stays
/// static except for the preview wires. The payload is capped at
/// [`MAX_PLUGIN_LIVE_ENTITIES`] per response; a larger set answers with a
/// refused delivery (headline in the error queue), never a freeze.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CustomGripResponse {
    #[serde(default)]
    pub preview: Vec<PreviewWire>,
    #[serde(default)]
    pub live_entities: Vec<(Handle, EntityType)>,
    /// A descriptor-backed live design for the dragged instance (API v14,
    /// additive). Some on the Begin answer tells the host to derive the live
    /// preview ITSELF from this design for the rest of the drag â€” re-evaluated
    /// locally per coalesced cursor move, no further Move frames crossing the
    /// IPC â€” instead of the plugin streaming preview/live-entity geometry per
    /// move. The plugin's settle callback stays the only write window (its
    /// own labeled undo step; records first, then the re-stage). Older hosts
    /// deserialize the field to None and keep the v12 semantics untouched;
    /// None keeps every current response behaving exactly as before.
    #[serde(default)]
    pub descriptor: Option<PluginDisplayDescriptor>,
    /// (API v14, additive) THE per-move re-derivation tolerance of a
    /// descriptor-backed drag — the same tolerance the plugin staged its
    /// instance with: it bounds the drag's chord fits AND the per-move
    /// seam continuity reads (one declared accuracy). `Some` must accompany the Begin answer's `descriptor`
    /// (the host never invents a frame budget: a descriptor without a finite
    /// positive tolerance leaves the v12 streaming semantics untouched, with
    /// one headline in the error queue). Older hosts deserialize the field
    /// to None.
    #[serde(default)]
    pub descriptor_tolerance: Option<f64>,
}

/// Per-response cap on live-geometry entities (API v12): the drag stays
/// rubber-band smooth; wider chains should batch by kind (the plugin decides
/// what must move) or co-design a lighter frame with the host.
pub const MAX_PLUGIN_LIVE_ENTITIES: usize = 256;

/// The outcome of an [`InteractiveCommand`] step.
#[derive(Debug)]
#[cfg_attr(feature = "host", derive(serde::Serialize, serde::Deserialize))]
pub enum CommandStep {
    /// Need another point; keep the command active.
    NeedPoint,
    /// Commit an entity to the document and keep collecting points.
    Commit(EntityType),
    /// Commit an entity and end the command.
    CommitAndEnd(EntityType),
    /// End the command without committing.
    Done,
    /// Cancel the command.
    Cancel,
    // New variants go after the existing ones: the step crosses the plugin
    // IPC, which encodes a variant by its position, so inserting one earlier
    // would make a plugin built against the previous API send `Done` and
    // have the host read it as something else.
    /// Commit multiple entities to the document and keep collecting points.
    CommitMany(Vec<EntityType>),
    /// Commit multiple entities to the document and end the command.
    CommitManyAndEnd(Vec<EntityType>),
    /// End the command and dispatch a command string to the host command line.
    Dispatch(String),
}

/// Export a `BuiltinPlugin` from a `cdylib` so the host can load it at runtime.
///
/// Emits the two C symbols the loader looks for: `ocs_plugin_api_version`
/// (checked before anything else, so an ABI-incompatible build is rejected
/// without running its code) and `ocs_plugin_register` (constructs the plugin
/// and hands ownership to the host as a boxed trait object).
///
/// ```ignore
/// ocs_plugin_api::export_plugin!(MyPlugin::new());
/// ```
#[macro_export]
macro_rules! export_plugin {
    ($ctor:expr) => {
        #[no_mangle]
        pub extern "C" fn ocs_plugin_api_version() -> u32 {
            $crate::API_VERSION
        }

        /// The whole runner, run by this plugin's own build so no Rust type
        /// crosses the library boundary (API v14 and later). `socket` is the
        /// host's socket name; returns the process exit code.
        ///
        /// # Safety
        ///
        /// `socket` is null or points to a string ending in a zero byte.
        #[no_mangle]
        pub unsafe extern "C" fn ocs_plugin_run(socket: *const ::std::os::raw::c_char) -> i32 {
            if socket.is_null() {
                return 2;
            }
            // SAFETY: not null, and the caller hands over a C string.
            let socket = unsafe { ::std::ffi::CStr::from_ptr(socket) }
                .to_string_lossy()
                .into_owned();
            match ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| {
                let plugin: ::std::boxed::Box<dyn $crate::host::BuiltinPlugin> =
                    ::std::boxed::Box::new($ctor);
                $crate::runner::run_with_plugin(&socket, $crate::API_VERSION, plugin)
                    .map_err(|e| e.to_string())
            })) {
                ::std::result::Result::Ok(::std::result::Result::Ok(())) => 0,
                ::std::result::Result::Ok(::std::result::Result::Err(e)) => {
                    // The host reads this process's stderr. When it is gone the
                    // write fails, and `eprintln!` would panic out of this
                    // `extern "C"` function: an abort and a crash report.
                    let _ = ::std::io::Write::write_fmt(
                        &mut ::std::io::stderr(),
                        ::std::format_args!("[plugin] {e}\n"),
                    );
                    1
                }
                ::std::result::Result::Err(_) => 2,
            }
        }

        #[no_mangle]
        pub extern "C" fn ocs_plugin_register()
        -> *mut ::std::boxed::Box<dyn $crate::host::BuiltinPlugin> {
            // The constructor runs across a C ABI boundary; a panic unwinding
            // past it is undefined behavior. Contain it and report failure as a
            // null pointer, which the host loader treats as "registration
            // failed" rather than crashing the runner process.
            match ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| {
                let plugin: ::std::boxed::Box<dyn $crate::host::BuiltinPlugin> =
                    ::std::boxed::Box::new($ctor);
                ::std::boxed::Box::into_raw(::std::boxed::Box::new(plugin))
            })) {
                ::std::result::Result::Ok(ptr) => ptr,
                ::std::result::Result::Err(_) => ::std::ptr::null_mut(),
            }
        }
    };
}

/// The plugin-facing runtime surface for one active document tab.
pub trait HostApi {
    /// Index of the tab this session targets.
    fn tab_index(&self) -> usize;

    // ── Document ────────────────────────────────────────────────────────────
    fn document(&self) -> &Document;
    /// Mutable access to the active document.
    ///
    /// For an **out-of-process** plugin this borrows a *local snapshot*: edits
    /// to existing entities made through it are NOT sent back to the host and
    /// are silently discarded. To modify or delete entities from any plugin,
    /// use [`add_entity`](Self::add_entity), [`update_entity`](Self::update_entity)
    /// and [`remove_entity`](Self::remove_entity), which are committed to the
    /// host document over IPC.
    fn document_mut(&mut self) -> &mut Document;

    /// Add an entity to the active document, returning its handle.
    ///
    /// Its `owner_handle` names the space it goes to: the block record of
    /// model space or of a layout, whichever of them is current. Without an
    /// owner it goes to the current space.
    fn add_entity(&mut self, entity: EntityType) -> Handle;
    /// Replace the existing entity that carries `entity`'s handle, preserving
    /// its identity (handle and owning block). Returns `false` when no entity
    /// has that handle. This is the sanctioned way to commit in-place edits
    /// from an out-of-process plugin — mutating `document_mut()` does not work
    /// across the process boundary.
    fn update_entity(&mut self, entity: EntityType) -> bool {
        let handle = entity.common().handle;
        match self.document_mut().get_entity_mut(handle) {
            Some(slot) => {
                *slot = entity;
                true
            }
            None => false,
        }
    }
    /// Delete the entity with `handle` (and any derived render caches). Returns
    /// `true` when an entity was removed.
    fn remove_entity(&mut self, handle: Handle) -> bool {
        self.document_mut().remove_entity(handle).is_some()
    }
    /// Mark the scene geometry dirty so it is re-tessellated next frame.
    fn bump_geometry(&mut self);

    // ── XDATA ───────────────────────────────────────────────────────────────
    /// Read the XDATA record for `app_name` on entity `handle`, if any.
    fn read_record(&self, handle: Handle, app_name: &str) -> Option<&ExtendedDataRecord>;
    /// Attach `record` to entity `handle`, replacing any existing record for the
    /// same application and registering the APPID. Returns `false` if the entity
    /// does not exist or is on a locked layer, or when the record is larger
    /// than a DWG keeps for one application (32767 bytes encoded, about 16000
    /// characters of text), which a save would otherwise drop silently.
    fn write_record(&mut self, handle: Handle, record: ExtendedDataRecord) -> bool;
    /// Remove the XDATA record for `app_name` from entity `handle`. Returns
    /// `true` if a record was removed.
    fn remove_record(&mut self, handle: Handle, app_name: &str) -> bool;

    // ── Undo / dirty ────────────────────────────────────────────────────────
    fn push_undo(&mut self, label: &str);
    /// Check the authenticated caller before either begin or end. Hosts
    /// without plugin-bound groups retain their existing behaviour.
    fn check_undo_group_owner(&self, _plugin_id: &str) -> Result<(), String> {
        Ok(())
    }

    /// Open one undo step that spans several messages (API v14): every edit
    /// until [`HostApi::end_undo_group`] joins it, including writes a worker
    /// thread sends through [`HostApi::plugin_request_sender`], and
    /// `push_undo` inside it opens nothing new. The step also closes when the
    /// user runs a command of their own. The default is [`HostApi::push_undo`].
    fn begin_undo_group(&mut self, label: &str) {
        self.push_undo(label);
    }
    /// Close the step [`HostApi::begin_undo_group`] opened.
    fn end_undo_group(&mut self) {}

    /// Open the undo group the plugin `plugin_id` names with
    /// [`HostApi::begin_undo_group`], binding the group to that plugin: a
    /// write request the plugin joins later names this group, and another
    /// plugin's join is refused. The host's dispatch knows the calling
    /// plugin here; the default opens the group unbound.
    fn begin_undo_group_for_plugin(&mut self, _plugin_id: &str, label: &str) {
        self.begin_undo_group(label);
    }

    /// [`HostApi::begin_undo_group`] for a follow-up to a change the plugin
    /// was told of (API v87): `tab_id` and `version` are those of the
    /// [`HostNotification::DocumentChangedDelta`] the handler answers. When
    /// [`HostApi::end_undo_group`] closes the group and that change is still
    /// the newest step of the drawing, the group joins it: one undo takes
    /// back both, one redo repeats both. With anything in between (another
    /// command, another group, an undo), an unknown or old `version`, or a
    /// group that changed nothing, the group is a step of its own, as with
    /// `begin_undo_group`, which is the default.
    fn begin_undo_group_joining(&mut self, label: &str, _tab_id: u64, _version: u64) {
        self.begin_undo_group(label);
    }

    /// [`HostApi::begin_undo_group_joining`] bound to the plugin `plugin_id`,
    /// as [`HostApi::begin_undo_group_for_plugin`] binds a plain group.
    fn begin_undo_group_joining_for_plugin(
        &mut self,
        plugin_id: &str,
        label: &str,
        tab_id: u64,
        version: u64,
    ) {
        let _ = (tab_id, version);
        self.begin_undo_group_for_plugin(plugin_id, label);
    }

    /// Close the undo group `plugin_id` still holds open on this session's
    /// tab (teardown): the group lands as one step when something changed
    /// in it and is discarded when nothing did. A host calls this when the
    /// plugin's command ends, is cancelled, hits its deadline, or its
    /// process disconnects or dies. The default does nothing.
    fn close_plugin_undo_groups(&mut self, _plugin_id: &str) {}

    /// The entities matching `query`, one page at a time (API v14). `query`
    /// is the JSON of the control API's `query` operation, e.g.
    /// `{"layer":"*-OPENBARE_RUIMTE_*","type":"Mesh","xdata_app":"OPENINFRA",
    /// "bounds":[x0,y0,x1,y1],"offset":0,"limit":500}`: `layer` takes `*` and
    /// `?`, `where` filters properties by JSON Pointer, and `limit` is at
    /// most 10000. One message carries at most 1 GiB either way, so batch
    /// writes and size pages to stay under it.
    fn query_entities(&mut self, query: &str) -> Result<EntityPage, String> {
        let _ = query;
        Err("query_entities is not supported by this host".to_owned())
    }
    fn set_dirty(&mut self);

    // ── Command line ────────────────────────────────────────────────────────
    fn push_info(&mut self, msg: &str);
    fn push_output(&mut self, msg: &str);
    fn push_error(&mut self, msg: &str);

    /// Start a plugin-defined interactive (click-to-place) command on the active
    /// tab. The host drives it through its normal point-collection flow.
    fn start_interactive(&mut self, command: Box<dyn InteractiveCommand>);

    // ── Per-tab plugin state (object-safe; use the typed helpers below) ──────
    fn plugin_state_any(&self, plugin_id: &str) -> Option<&(dyn Any + Send + Sync)>;
    fn plugin_state_any_mut(&mut self, plugin_id: &str) -> Option<&mut (dyn Any + Send + Sync)>;
    /// Get the state for `plugin_id`, inserting `init()`'s result if absent.
    /// Returns `None` when this host cannot store state (e.g. out-of-process).
    fn ensure_plugin_state_any(
        &mut self,
        plugin_id: &'static str,
        init: &mut dyn FnMut() -> Box<dyn Any + Send + Sync>,
    ) -> Option<&mut (dyn Any + Send + Sync)>;

    // ── DocumentReader (added in API v3; appended at the end to keep vtable
    // indices stable for API v2 plugins) ─────────────────────────────────────

    /// Read-only, zero-copy view of the active document. For out-of-process
    /// plugins this is backed by host-owned shared memory; for in-process
    /// plugins it wraps `document()`.
    fn document_reader(&self) -> Box<dyn DocumentReader + '_>;

    /// Open (or refresh) the host-side shared document view and return the
    /// information the plugin needs to map it. In-process hosts implement this;
    /// out-of-process plugin proxies return `None`.
    fn document_view(&mut self) -> Option<crate::shm::DocumentViewInfo> {
        None
    }

    // ── Notifications (added in API v4; appended at the end to keep vtable
    // indices stable for V2/V3 plugins) ───────────────────────────────────────

    /// Send a best-effort notification from the plugin to the host.
    ///
    /// In-process plugins can override this to forward to the host event loop;
    /// out-of-process plugins send a V4 notification frame.
    fn notify_plugin(&mut self, _command_id: Option<u64>, _notification: PluginNotification) {}

    /// Poll for a host-to-plugin notification, if any.
    ///
    /// Returns the optional `command_id` used to correlate the notification
    /// with a running command, and the notification payload. Long-running
    /// plugins should call this periodically to drain the bounded queue.
    fn try_recv_notification(&mut self) -> Option<(Option<u64>, HostNotification)> {
        None
    }

    /// Load the first page of every host-paged table of the panel `panel_id`
    /// again (API v65), as registering the panel loaded it. A plugin whose
    /// points changed, or whose drawing changed elsewhere, calls this
    /// instead of registering its panel again. Answers whether the host holds
    /// the panel for the caller and serves its tables.
    fn refresh_table(&mut self, panel_id: &str) -> bool {
        let _ = panel_id;
        false
    }

    /// [`Self::refresh_table`] for a panel owned by the authenticated caller
    /// only (API v65).
    fn refresh_table_for_plugin(&mut self, _plugin_id: &str, panel_id: &str) -> bool {
        self.refresh_table(panel_id)
    }

    /// Acquire the calling plugin's read grant for the drawing the call is
    /// made for (API v65): `entity.read_grant@1` through [`Self::op_invoke`].
    /// `Err` says why none came: the host refused, or did not run the frame.
    fn acquire_read_grant(&mut self) -> Result<crate::ops::ReadGrant, String> {
        let request = crate::ops::ReadGrant::request(
            0,
            crate::ops::READ_GRANT_MAX_ROWS,
            crate::ops::READ_GRANT_MAX_BYTES,
            crate::ops::READ_GRANT_MAX_WINDOW_MS,
        )?;
        let answer = self.op_invoke(&request)?;
        crate::ops::ReadGrant::from_answer(&answer).map_err(|refusal| refusal.text())
    }

    /// Run a read under the calling plugin's read grant (API v65): a grant
    /// is acquired when `grant` is `None`, it names the request's items, and
    /// a read whose grant the host refuses runs once more under a grant
    /// acquired afresh; `grant` is what the plugin holds afterwards.
    /// `Err` says why no answer came.
    fn read_with_grant(
        &mut self,
        grant: &mut Option<crate::ops::ReadGrant>,
        request: &crate::ops::OpRequest,
    ) -> Result<crate::ops::OpResponse, String> {
        crate::ops::read_with_grant(|request| self.op_invoke(request), grant, request)
    }

    /// Returns a thread-safe handle that can issue host requests from worker
    /// threads. Out-of-process V4 plugins implement this; in-process hosts may
    /// return `None`.
    fn plugin_request_sender(&self) -> Option<Box<dyn PluginRequestSender>> {
        None
    }

    // ── V4 tab/document identity (added for REPL; appended at the end) ───────

    /// Stable tab identifier of the drawing this call is made for: the one in
    /// front for a call of the host, the one a notification names for the
    /// `host` of [`BuiltinPlugin::on_notification_with_host`]. The same ids
    /// [`HostNotification::tab`] names.
    fn tab_id(&self) -> u64 {
        self.tab_index() as u64
    }

    /// Open (or refresh) the host-side V4 shared document view for `tab_id`
    /// and return the mapping information. In-process hosts implement this;
    /// out-of-process plugin proxies return `None`.
    fn document_view_v4(&mut self, tab_id: u64) -> Option<crate::shm::DocumentViewInfo> {
        let _ = tab_id;
        None
    }

    /// Close the host-side V4 shared document view for `tab_id`.
    fn close_document_view_v4(&mut self, tab_id: u64) {
        let _ = tab_id;
    }

    // ── Batch entities (added after API v4; appended at the very end so older
    // plugins compiled without it keep stable vtable indices) ────────────────

    /// Add multiple entities to the active document, returning their handles.
    /// The default implementation calls [`add_entity`](Self::add_entity) for each
    /// entity; hosts should override it for batch efficiency.
    fn add_entities(&mut self, entities: Vec<EntityType>) -> Vec<Handle> {
        entities.into_iter().map(|e| self.add_entity(e)).collect()
    }

    /// Return the filesystem path of the document in tab `tab_id`, if any.
    /// Added in API v5. The default returns `None`; in-process hosts should
    /// override it to expose the real path.
    fn document_path(&self, tab_id: u64) -> Option<PathBuf> {
        let _ = tab_id;
        None
    }

    /// Read a named host setting without invoking the command dispatcher.
    /// Names are case-insensitive. Hosts may support only a subset.
    ///
    /// The desktop host reads `CLAYER`, `CTAB`, `CTEXTSTYLE`, `CELTYPE` and
    /// `SNAPANG`; the editing context: `TILEMODE` (1 on the Model tab),
    /// `CVPORT` (1 on a layout's paper, else the `id` of the active
    /// `Viewport` entity of the current layout; on the Model tab the current
    /// tiled viewport, 2, 3, … in pane order), `VSCURRENT` (the visual style
    /// of that viewport, such as `WIREFRAME2D`: the word the `VSCURRENT`
    /// command takes), `CANNOSCALE` and `CANNOSCALEVALUE` (paper units per
    /// drawing unit of the current annotation scale); and the drawing's numeric and point variables (`INSUNITS`,
    /// `MEASUREMENT`, `LUNITS`, `LUPREC`, `LTSCALE`, `PDMODE`, `PDSIZE`,
    /// `EXTMIN`, `EXTMAX`, `LIMMIN`, `LIMMAX`, `INSBASE`, ...). A point comes
    /// back as text, `"x,y,z"`. A plugin's request also reads the variables of
    /// the program's settings that SETVAR knows (`LWDEFAULT`, `FRAME`, ...).
    fn system_variable(&self, _name: &str) -> Option<HostSettingValue> {
        None
    }

    /// [`Self::system_variable`] as the host answers a plugin's request: also
    /// the variables SETVAR keeps in the program's settings, which it can only
    /// read with the host at hand. A host need not implement it.
    fn read_system_variable(&mut self, name: &str) -> Option<HostSettingValue> {
        self.system_variable(name)
    }

    /// Set a named host setting without re-entering command dispatch.
    /// Returns the effective value after validation and normalization.
    ///
    /// The desktop host sets `CLAYER`, `SNAPANG` (degrees), `OSMODE` (the
    /// running object snaps), `OSNAPZ` (0 to 2) and what the next `HATCH`
    /// starts with: `HPNAME` (a pattern name, refused when the pattern file
    /// lacks it), `HPSCALE` (positive) and `HPANG` (degrees).
    /// `GEOMARKERVISIBILITY` (0 or 1) is kept with the drawing and is one
    /// undo step. `system_variable` reads them all back too.
    ///
    /// Every other variable SETVAR takes is set here too, and `CECOLOR` and
    /// `CELTYPE`, with the value as SETVAR reads it. The command the user is in
    /// goes on, nothing is written to the command line, and it is no undo step
    /// of its own. A user can turn this off with `SCRIPTCOMMANDS`.
    fn set_system_variable(
        &mut self,
        _name: &str,
        _value: HostSettingValue,
    ) -> Result<HostSettingValue, String> {
        Err("system variable is not supported by this host".to_owned())
    }

    /// Validate and replace existing entities as one undo step (API v7).
    /// Callers clone entities from `document()`, change only supported fields,
    /// and submit all replacements together. Identity and kind must be kept.
    /// An error leaves the drawing and undo history unchanged.
    fn update_entities_transaction(
        &mut self,
        _label: &str,
        _entities: Vec<EntityType>,
    ) -> Result<(), String> {
        Err("entity transactions are not supported by this host".to_owned())
    }

    /// Current ordered selection in this session's tab (API v7).
    fn selection(&self) -> Vec<Handle> {
        Vec::new()
    }

    /// Replace this tab's selection with exactly these handles, in order.
    /// Missing or duplicate handles reject the request (API v7).
    fn set_selection(&mut self, _handles: &[Handle]) -> Result<(), String> {
        Err("selection writes are not supported by this host".to_owned())
    }

    /// Run a kernel-backed solid operation and return the created or updated
    /// entity's handle. Refused, without any change, when the kernel cannot
    /// perform it losslessly (API v7, additive).
    fn solid_operation(&mut self, _operation: SolidOperation) -> Result<Handle, String> {
        Err("solid operations are not supported by this host".to_owned())
    }

    /// Drive an OCS command from a script (API v7, additive). Refused, with
    /// nothing run, when another command is already active or the request names
    /// a command that could end the session or re-enter the plugin.
    fn run_command(&mut self, _request: CommandRequest) -> Result<CommandOutcome, String> {
        Err("running commands is not supported by this host".to_owned())
    }

    /// Create, change, rename, delete or select a drawing table record (API v7,
    /// additive). Returns the record's handle; a refusal changes nothing.
    fn table_operation(&mut self, _operation: TableOperation) -> Result<Handle, String> {
        Err("table operations are not supported by this host".to_owned())
    }
    /// Add a layer to the active document with full initial properties.
    /// If an optional property in `config` is `None`, standard CAD defaults are applied.
    /// Returns `None` if the layer already exists or `config.name` is invalid.
    ///
    /// To modify properties of an already existing layer, use [`modify_layer`](Self::modify_layer).
    fn add_layer(&mut self, config: LayerConfig) -> Option<Handle> {
        let _ = config;
        None
    }

    /// Modify specified properties of an existing layer in the active document.
    /// Properties that are `None` in `config` are left untouched as-is.
    /// Returns `false` if the layer does not exist or `config.name` is invalid.
    ///
    /// To create a new layer, use [`add_layer`](Self::add_layer).
    fn modify_layer(&mut self, config: LayerConfig) -> bool {
        let _ = config;
        false
    }

    /// Run a command on the active document tab's command line (AutoLISP / script style).
    ///
    /// The string is passed to the host command driver as if entered into the command line,
    /// supporting command names, space/newline-delimited arguments, AutoCAD-compatible
    /// aliases, system variable setters (e.g. `SETVAR PDMODE 3`), and display commands
    /// (e.g. `VSCURRENT`, `GRID`, `SNAP`).
    ///
    /// Headless async tasks spawned by commands are automatically pumped through the host
    /// application lifecycle.
    ///
    /// Returns `true` if the command was recognized and initiated successfully, `false` otherwise.
    fn execute_command(&mut self, cmd: &str) -> bool {
        let _ = cmd;
        false
    }

    // ── XRecord objects (added in API v8; appended at the end to keep vtable
    // indices stable for older plugins) ────────────────────────────────────────

    /// Create an XRecord named `name` under the dictionary addressed by
    /// `dictionary_path`, storing `entries` (API v8, additive).
    ///
    /// The path is walked from the drawing's named-object dictionary root: an
    /// empty path addresses the root itself, and missing intermediate
    /// dictionaries are created, so the first call seeds a plugin's namespace.
    /// Every refusal (empty or invalid names, a path fragment that names a
    /// non-dictionary object, a name already in use — comparison is
    /// case-insensitive like dictionary lookups) happens **before** any change,
    /// so a failure leaves the drawing untouched. The record is registered in
    /// its dictionary and owned by it; the returned handle stays stable across
    /// updates.
    ///
    /// Undo composition — the entity-write contract: a mutation performed
    /// inside a plugin-opened [`HostApi::push_undo`] scope joins that scope,
    /// so an operation composed of several writes (entities and XRecords) is
    /// a single undo step under the plugin's own label. With no scope open
    /// the change is one undo step of its own. Refusals record no undo step.
    fn create_xrecord(
        &mut self,
        _dictionary_path: &[&str],
        _name: &str,
        _entries: Vec<XRecordEntry>,
    ) -> Result<Handle, String> {
        Err("XRecord creation is not supported by this host".to_owned())
    }

    /// Read the entries of an existing XRecord by name (API v8, additive).
    ///
    /// Resolves `dictionary_path` under the named-object dictionary root and
    /// returns the record's entries verbatim. Fails when the path, the name or
    /// the record is missing, or when the name addresses a different object
    /// kind.
    fn read_xrecord(
        &self,
        _dictionary_path: &[&str],
        _name: &str,
    ) -> Result<Vec<XRecordEntry>, String> {
        Err("XRecord reads are not supported by this host".to_owned())
    }

    /// Atomically replace the entries of an existing XRecord (API v8,
    /// additive). Returns the record's handle.
    ///
    /// Neither the path nor its dictionaries are created: an update must never
    /// create anything silently. Identity (handle, owning dictionary) stays;
    /// the entries and their DWG handle-reference stream are replaced and the
    /// record's verbatim raw payloads are dropped, so subsequent saves emit the
    /// new content. A refusal leaves the drawing untouched. Undo composition —
    /// the entity-write contract: a mutation inside a plugin-opened
    /// [`HostApi::push_undo`] scope joins that scope; with no scope open it is
    /// one undo step of its own, whose undo restores the previous entries
    /// byte-exactly. Refusals record no undo step.
    fn update_xrecord(
        &mut self,
        _dictionary_path: &[&str],
        _name: &str,
        _entries: Vec<XRecordEntry>,
    ) -> Result<Handle, String> {
        Err("XRecord updates are not supported by this host".to_owned())
    }

    /// Delete the XRecord named `name` and its dictionary entry (API v8,
    /// additive). Returns the removed record, so audits keep the prior
    /// content. A refusal leaves the drawing untouched. Undo composition — the
    /// entity-write contract: a mutation inside a plugin-opened
    /// [`HostApi::push_undo`] scope joins that scope; with no scope open it is
    /// one undo step of its own. Refusals record no undo step.
    fn delete_xrecord(
        &mut self,
        _dictionary_path: &[&str],
        _name: &str,
    ) -> Result<XRecord, String> {
        Err("XRecord deletes are not supported by this host".to_owned())
    }

    /// List the XRecord names under the dictionary addressed by
    /// `dictionary_path` (API v8, additive).
    ///
    /// Returns only the dictionary keys that address XRecord objects, in the
    /// dictionary's own order, so consumers can audit and export without
    /// knowing names in advance. Fails when the path does not address a
    /// dictionary.
    fn list_xrecords(&self, _dictionary_path: &[&str]) -> Result<Vec<String>, String> {
        Err("XRecord listing is not supported by this host".to_owned())
    }

    // ── Reference-only designation (added in API v9; appended at the end to
    // keep vtable indices stable for older plugins) ──────────────────────────

    /// Mark (or unmark) an entity as reference-only (API v9, additive).
    ///
    /// A reference-only entity is plugin-owned display geometry: it renders
    /// normally, but the built-in edit paths treat it like an entity on a
    /// locked layer — it is neither grip-editable nor click-pickable (a click
    /// passes through to the editable entity underneath), window and box
    /// selections skip it, and user-driven writes refuse it. The owning
    /// plugin keeps full write access through this API: `update_entity`,
    /// [`update_entities_transaction`](HostApi::update_entities_transaction),
    /// `remove_entity` and the XDATA record methods keep working, so derived
    /// display geometry can be refreshed in place.
    ///
    /// The designation is a scene-scoped, in-memory set keyed by entity
    /// handle: it is not written to the saved DWG/DXF (the host stores no
    /// state of its own in the file), it lives and dies with the drawing tab,
    /// and a reloaded drawing starts undesignated — the owning plugin
    /// re-marks its entities when
    /// [`on_notification`](BuiltinPlugin::on_notification) delivers
    /// [`HostNotification::DocumentOpened`], making the in-memory designation
    /// fully equivalent to a persisted one for its use case.
    ///
    /// Fails when the entity does not exist or is on a locked layer (the same
    /// policy as the XDATA record methods). A call that would not change the
    /// current designation succeeds without recording an undo step — and
    /// without publishing a document change, so idempotent re-marks cannot
    /// loop with the notification dispatch.
    ///
    /// Undo composition — the entity-write contract: a change performed
    /// inside a plugin-opened [`HostApi::push_undo`] scope joins that scope,
    /// so an operation composed of several writes is a single undo step under
    /// the plugin's own label. With no scope open the change is one undo step
    /// of its own. Refusals record no undo step.
    fn set_reference_only(&mut self, _handle: Handle, _reference_only: bool) -> Result<(), String> {
        Err("The reference-only designation is not supported by this host".to_owned())
    }

    // ── Plugin grip surface (added in API v11; appended at the end to keep
    // vtable indices stable for older plugins) ─────────────────────────────

    /// Enumerate an entity's built-in grips (API v11, additive).
    ///
    /// Generic over every entity type: the answer is whatever the entity's
    /// own grip producers define (an arc answers center / endpoints / its
    /// mid-arc radius grip, a spline its control points, and so on), with
    /// the same shape and field semantics the automation `grips` read and
    /// the interactive viewport expose. Reference-only entities and entities
    /// on locked layers answer an empty list — the same answer the viewport
    /// would give. Fails when the handle does not address an entity.
    fn entity_grips(&self, _handle: Handle) -> Result<Vec<GripInfo>, String> {
        Err("Grip reads are not supported by this host".to_owned())
    }

    /// Perform the grip edit an interactive drag would perform (API v11,
    /// additive).
    ///
    /// Drives exactly the machinery of the viewport drag: the entity-typed
    /// grip modes, snaps and ortho/polar off for the move, one undo step
    /// labeled like the interactive grip step, byte-exact restore on undo.
    /// Refusal parity: fails for unknown handles/grip ids, reference-only
    /// entities and locked layers.
    fn grip_drag(&mut self, _handle: Handle, _grip_id: usize, _to: [f64; 3]) -> Result<(), String> {
        Err("Programmatic grip drags are not supported by this host".to_owned())
    }

    /// Declare (or clear) the calling plugin's custom grip points (API v11,
    /// additive, V4 transport only).
    ///
    /// The batch REPLACES the plugin's previous set; an empty batch clears
    /// it. The host renders the points, hit-tests them with priority over
    /// click-through (reference-only) geometry, and routes drags on them
    /// back to the plugin as [`CustomGripEvent`]s — the host interprets
    /// nothing. Declaration is session display state: nothing of it is
    /// persisted in the drawing file, and the set dies with the plugin's
    /// process. Only the declaring plugin ever receives its grips' events.
    ///
    /// `plugin_id` is fixed by the host transport: over the plugin IPC the
    /// host attaches the serving process's own manifest id and refuses
    /// mismatches, so a plugin cannot declare grips in another plugin's
    /// name.
    fn set_plugin_grips(
        &mut self,
        _plugin_id: &str,
        _grips: Vec<PluginGrip>,
    ) -> Result<(), String> {
        Err("Plugin grip points are not supported by this host".to_owned())
    }

    /// Read specific entities by handle (API v12, additive).
    ///
    /// Cheap per-entity reads for refresh passes — the answer is the LIVE
    /// document's current entity per handle (`None` for an unknown handle).
    /// Use these instead of re-taking a document snapshot after writes: the
    /// session snapshot is invalidated by every write, so read-after-write
    /// loops through it re-clone the full document each time (the per-boundary
    /// quadratic). Fails only when the tab does not exist.
    fn entities_batch(&self, _handles: &[Handle]) -> Result<Vec<Option<EntityType>>, String> {
        Err("Per-entity batch reads are not supported by this host".to_owned())
    }

    /// Create a parametric constraint directly (API v13, additive).
    ///
    /// The same constraint machinery the interactive COINCIDENT/TANGENT
    /// commands drive, reached without the command line: no prompts, no echo,
    /// the solver runs exactly as interactively. Undo composition follows the
    /// entity-write contract — inside a plugin-opened `push_undo` scope the
    /// constraint joins that scope (a re-bond composed of writes + constraints
    /// is the plugin's single labeled step); with no scope open it is one
    /// step of its own. A refusal records no undo step.
    fn constraint_create(&mut self, _constraint: PluginConstraint) -> Result<(), String> {
        Err("Constraint creation is not supported by this host".to_owned())
    }

    /// Read several XRecords in ONE round trip (API v13, additive).
    ///
    /// The batched twin of [`read_xrecord`](Self::read_xrecord): one frame
    /// answers every entry (`Err` per missing path/name instead of failing
    /// the whole batch). The consumer's store walk collapses from
    /// list + one-read-per-record to one frame.
    fn read_xrecords(
        &self,
        _reads: &[XRecordRead],
    ) -> Result<Vec<Result<Vec<XRecordEntry>, String>>, String> {
        Err("Batched XRecord reads are not supported by this host".to_owned())
    }

    /// Atomically replace the entries of several XRecords in ONE round trip
    /// (API v13, additive). Each entry applies the single-update contract
    /// (identity kept, verbatim raw payloads dropped, refusals change
    /// nothing); the whole batch shares the entity-write undo contract —
    /// inside a plugin-opened `push_undo` scope the batch joins that scope as
    /// the plugin's single labeled step.
    fn update_xrecords(
        &mut self,
        _updates: &[XRecordUpdate],
    ) -> Result<Vec<Result<Handle, String>>, String> {
        Err("Batched XRecord updates are not supported by this host".to_owned())
    }

    /// List the XRecord names under a dictionary path WITH their entries in
    /// ONE answer (API v13, additive): most consumers' whole discovery walk
    /// (list, then one read per record) becomes a single frame.
    fn list_xrecords_with_entries(
        &self,
        _dictionary_path: &[&str],
    ) -> Result<Vec<(String, Vec<XRecordEntry>)>, String> {
        Err("XRecord listing with entries is not supported by this host".to_owned())
    }

    /// Turn a declared parametric alignment chain into reference-only display
    /// geometry (API v14, additive).
    ///
    /// The chain carries the record layer's truth — curve definitions
    /// (length, driving-quantity ramp, cross-slope data) plus the continuity
    /// fields (start point/direction) — and the host owns the evaluation: a
    /// generic Gaussian-Q kernel plus the closed forms a ramp class admits.
    /// Staged carriers: an exact standard entity where one exists GENERICALLY
    /// (a constant-zero plan ramp stages a line, any other constant plan
    /// ramp an arc; a profile ramp that is an at-most-quadratic polynomial
    /// in the run stages an exact clamped Hermite spline of degree up to 3,
    /// a constant profile slope a line) and bounded LwPolyline chords within
    /// `tolerance` otherwise — the same `tolerance` bounds the seam
    /// audit's continuity reads (one declared accuracy per chain) —
    /// (table ramps and every other law — measured,
    /// refined chords, never a guessed shape). Chains are audited
    /// seam-to-seam BEFORE anything is staged
    /// (refused with the audited pair named on mismatch), and a chain that
    /// would need more display entities than
    /// [`MAX_PLUGIN_LIVE_ENTITIES`](self::MAX_PLUGIN_LIVE_ENTITIES) publishes
    /// nothing.
    ///
    /// Undo composition follows the entity-write contract: inside a
    /// plugin-opened `push_undo` scope the staged set joins that scope; with
    /// no scope open it is one step of its own; a refusal records no step.
    /// Staged entities are marked reference-only (plugin-owned display
    /// data). The designation is scene state: like every designation it is
    /// not persisted in the file, so the marking plugin re-applies it on
    /// reopen.
    fn stage_parametric_chain(
        &mut self,
        _reference_name: &str,
        _chain: &ParametricChain,
        _tolerance: f64,
    ) -> Result<Vec<Handle>, String> {
        Err("Parametric chain staging is not supported by this host".to_owned())
    }

    /// Evaluate a declared parametric chain at chain position `s` (API v14,
    /// additive): the same engine the staging builds from, exposed for
    /// placement and basis-curve reads. Pure evaluation — no document state,
    /// no undo, no publish. `s` is measured along the chain's declared
    /// segment lengths from the chain start; outside the chain it answers
    /// `None`.
    fn sample_parametric(
        &self,
        _chain: &ParametricChain,
        _s: f64,
    ) -> Result<Option<ParametricSample>, String> {
        Err("Parametric chain sampling is not supported by this host".to_owned())
    }

    /// Register a plugin-scoped entity class (API v14, additive).
    ///
    /// The declaration is session state, exactly like the grip sets: the
    /// drawing file keeps only what the instances stamp (XDATA identity keys,
    /// entity-bound records) plus the plugin's own record-layer XRecords —
    /// never the class registry itself; the plugin re-declares on load and
    /// after its own notification boundaries. Re-registering `class_id` with
    /// an EQUAL schema (same `schema_version` and grip ids/parameter names)
    /// is idempotent; any mismatch refuses without touching the live class —
    /// a parameter-set change is a RE-STAGE of the instances, not a hot
    /// schema swap.
    ///
    /// The grip schema is the class-scoped surface of the v11 grip rule: it
    /// names the parameters the class's grips drive (ids must match the
    /// plugin's later [`HostApi::set_plugin_grips`] declarations for these
    /// instances). The host stores it for instance validation; grip
    /// interpretation stays the plugin's per the v11 law.
    fn register_plugin_class(
        &mut self,
        _plugin_id: &str,
        _class: &PluginClassDeclaration,
    ) -> Result<(), String> {
        Err("Plugin class registration is not supported by this host".to_owned())
    }

    /// Stage one instance of a session-registered plugin class (API v14,
    /// additive).
    ///
    /// The generalized form of [`HostApi::stage_parametric_chain`]: the
    /// instance carries only identity — class id, schema version, layer,
    /// record linkage — and a HOST-EVALUATED display descriptor
    /// ([`PluginDisplayDescriptor`]; the v14 parametric engine is the first
    /// host-known kind, so a `ParametricChain` design stages through exactly
    /// the audited-seam/cap/refusal/undo contract of chain staging). The
    /// staged set is reference-only (the designation machinery transfers
    /// verbatim), stamped with the class identity key, and the instance's
    /// record linkage (`design_record`) rides the record layer as usual: the
    /// definition lives in records, host and file never grow a new runtime.
    /// Refusals precede any change and record no undo step; otherwise one
    /// batched add, one geometry bump, one publish — one step of its own
    /// unless a plugin `push_undo` scope is open, which it joins.
    fn stage_plugin_class_instance(
        &mut self,
        _plugin_id: &str,
        _instance: &PluginClassInstance,
    ) -> Result<Vec<Handle>, String> {
        Err("Plugin class instance staging is not supported by this host".to_owned())
    }

    /// Read a class instance's declared parameter rows (API v14, additive —
    /// the read half of the session's properties pair, carried by
    /// `PluginRequest::PluginClassInstanceProperties` /
    /// `PluginResponse::PluginClassInstancePropertiesResult`). The identity
    /// stamp (the entity's XDATA class key) resolves the session-registered
    /// class, the design-record linkage resolves under the named-object
    /// dictionary, and every declared parameter reads its (name, value)
    /// entry pair. Values print exactly what the record row carries — the
    /// host never invents units or semantics for a name or kind it does not
    /// declare. Strict on purpose: a missing entity, a broken linkage or a
    /// stale schema refuses — the caller re-stages.
    fn plugin_class_instance_properties(
        &self,
        _handle: Handle,
    ) -> Result<Vec<PluginClassParameterRow>, String> {
        Err("Plugin class instance properties are not supported by this host".to_owned())
    }

    /// Display a declarative modal form dialog and wait for user submission
    /// or cancellation (API v7, additive).
    fn show_dialog(&mut self, _dialog: crate::dialog::DialogDef) -> crate::dialog::DialogResponse {
        crate::dialog::DialogResponse::Cancelled
    }

    /// Register a persistent dockable side panel / palette (API v7, additive).
    fn register_panel(&mut self, _panel: crate::dialog::PanelDef) -> bool {
        false
    }

    /// A command name the plugin made available at runtime (a LISP `C:NAME`,
    /// say), for the command line's autocomplete. API v48, additive; the
    /// default does nothing, so a plugin on an older host keeps working.
    fn register_command_name(&mut self, _name: &str) {}

    /// Forget a name registered with [`HostApi::register_command_name`]
    /// (API v48, additive): the command was undefined or its tab closed.
    fn unregister_command_name(&mut self, _name: &str) {}

    /// Update control values in a persistent dockable side panel or an active
    /// modal dialog (API v7, additive).
    fn update_panel(
        &mut self,
        _panel_id: &str,
        _values: std::collections::HashMap<String, crate::dialog::DialogValue>,
    ) -> bool {
        false
    }

    /// Toggle visibility or show/hide a persistent dockable side panel (API v7, additive).
    fn toggle_panel(&mut self, _panel_id: &str, _show: Option<bool>) -> bool {
        false
    }

    /// Register declarative quad cursor menu panels for the calling plugin
    /// (API v15, additive; mirrors [`HostApi::register_panel`]).
    ///
    /// `plugin_id` is the identity of the caller (v15 quad panels are
    /// owner-tracked: one plugin's registration can never replace or remove
    /// another plugin's panel, and the server fixes the id from the
    /// transport). Registration is per-panel and replace-if-same-owner.
    /// Returns one outcome per panel (request order); the host documents the
    /// refusal reasons itself (per-plugin caps, duplicate control ids, an id
    /// owned by a different plugin).
    ///
    /// The default (hosts that predate v15) refuses every panel.
    fn register_quad_panels(
        &mut self,
        _plugin_id: &str,
        panels: &[crate::dialog::QuadPanelDef],
    ) -> Vec<bool> {
        vec![false; panels.len()]
    }

    /// Remove the calling plugin's quad panels (API v15, additive). The
    /// ownership law runs both ways: `plugin_id` is the caller's identity
    /// (mirroring [`HostApi::register_quad_panels`]; over the plugin IPC the
    /// server fixes it from the transport) and a `panel_ids` entry another
    /// plugin owns is refused, not removed. Returns one outcome per id
    /// (request order). The default refuses every id (the lengths of the
    /// default answers mirror the request, so a plugin can rely on the
    /// shape).
    fn unregister_quad_panels(&mut self, _plugin_id: &str, panel_ids: &[&str]) -> Vec<bool> {
        vec![false; panel_ids.len()]
    }

    /// Validate a declared parametric chain without staging it (additive).
    ///
    /// Capable hosts run the same structural, seam, cap and chord-refinement
    /// audit as staging, discarding the resulting display entities. This is a
    /// pure read: no document, undo, publish, dirty or cache state changes.
    fn validate_parametric_chain(
        &self,
        _chain: &ParametricChain,
        _tolerance: f64,
    ) -> Result<(), String> {
        Err("Parametric chain validation is not supported by this host".to_owned())
    }

    /// Display a declarative modal form dialog associated with a specific
    /// owning plugin ID. Defaults to [`HostApi::show_dialog`].
    fn show_dialog_for_plugin(
        &mut self,
        _plugin_id: &str,
        dialog: crate::dialog::DialogDef,
    ) -> crate::dialog::DialogResponse {
        self.show_dialog(dialog)
    }

    /// Read the current form contents of a registered persistent panel (API v18,
    /// additive).
    ///
    /// This is only a read snapshot during ordinary document-bound command dispatch:
    /// it submits nothing, writes neither UI nor document state, and records no undo
    /// step. The returned [`crate::dialog::PanelSnapshot`] is UI input, not document
    /// authority or a document revision. An asynchronous
    /// [`HostNotification::PanelAction`] carries no document write authority: a
    /// handler may update the plugin's own panels through the host it gets in
    /// [`BuiltinPlugin::on_notification_with_host`] (API v65; e.g. replace a
    /// `ListBox`'s rows with [`crate::dialog::DialogValue::ChoiceOptions`]), and
    /// enters ordinary command dispatch to change the drawing.
    ///
    /// Before any write based on a snapshot, the plugin must reject every snapshot
    /// whose `errors` is non-empty, re-read the authoritative document records, and
    /// validate that the intended target still exists and is suitable. Only then may
    /// it perform the write under the ordinary undo contract. The default refuses the
    /// read so hosts without panel read-back support fail closed.
    fn panel_snapshot(&self, _panel_id: &str) -> Result<crate::dialog::PanelSnapshot, String> {
        Err("Panel snapshots are not supported by this host".to_owned())
    }

    // ---- Panel identity (api 18, additive defaults; appended at the ABI tail). ----
    //
    // These methods receive identity from the host's authenticated transport,
    // not from a PanelDef or a caller-chosen command argument. Direct HostApi
    // implementers retain their legacy registration/update behavior. An IPC
    // server must call the `_for_plugin` variants with its transport identity.
    // No asynchronous notification acquires HostApi through these methods.

    /// Register a panel with host-authenticated ownership. The default keeps
    /// the legacy direct-host behavior; identity-aware hosts override it.
    fn register_panel_for_plugin(
        &mut self,
        _plugin_id: &str,
        panel: crate::dialog::PanelDef,
    ) -> bool {
        self.register_panel(panel)
    }

    /// Update only a panel owned by the authenticated caller.
    fn update_panel_for_plugin(
        &mut self,
        _plugin_id: &str,
        panel_id: &str,
        values: std::collections::HashMap<String, crate::dialog::DialogValue>,
    ) -> bool {
        self.update_panel(panel_id, values)
    }

    /// Toggle only a panel owned by the authenticated caller.
    fn toggle_panel_for_plugin(
        &mut self,
        _plugin_id: &str,
        panel_id: &str,
        show: Option<bool>,
    ) -> bool {
        self.toggle_panel(panel_id, show)
    }

    /// Read a panel after the host has authenticated its transport owner.
    /// The returned tab is the current document-bound session's tab, not a
    /// caller-provided target. Old hosts fail closed instead of returning an
    /// unowned or fabricated snapshot.
    fn panel_snapshot_for_plugin(
        &self,
        _plugin_id: &str,
        _panel_id: &str,
    ) -> Result<crate::dialog::PanelSnapshot, String> {
        Err("Authenticated panel snapshots are not supported by this host".to_owned())
    }

    /// Create or update the drawing's geographic location (API v22,
    /// additive): the model-space GEODATA object and its
    /// `ACAD_GEOGRAPHICDATA` extension-dictionary entry, so other CAD
    /// programs open the drawing georeferenced. Returns the object's handle.
    /// A refusal (unknown CRS, non-finite point, zero north) changes nothing.
    /// Undo composition follows [`HostApi::delete_xrecord`].
    fn set_geo_location(&mut self, _location: &GeoLocation) -> Result<Handle, String> {
        Err("Geographic location writes are not supported by this host".to_owned())
    }

    /// Remove the drawing's geographic location (API v22, additive). Returns
    /// `false` when the drawing had none (no undo step is recorded then).
    fn remove_geo_location(&mut self) -> Result<bool, String> {
        Err("Geographic location writes are not supported by this host".to_owned())
    }

    /// Publish or replace a panel's scene (API v29). A host without surface
    /// support refuses: `InvalidSurface` for an invalid scene, otherwise
    /// `Unattached`.
    fn panel_surface_publish(
        &mut self,
        _panel_id: &str,
        scene: PanelScene,
    ) -> Result<SceneRevision, SurfaceReject> {
        Err(surface_reject_default_scene(&scene))
    }

    /// [`Self::panel_surface_publish`] for the transport's authenticated
    /// `plugin_id`.
    fn panel_surface_publish_for_plugin(
        &mut self,
        _plugin_id: &str,
        panel_id: &str,
        scene: PanelScene,
    ) -> Result<SceneRevision, SurfaceReject> {
        self.panel_surface_publish(panel_id, scene)
    }

    /// Publish (or replace) a panel's WIDGET surface (API v29, additive):
    /// the semantic tree/list the host renders with native widgets.
    /// Independent revision space (finding F1). The default is the
    /// transport-era stub (Unattached; nothing stored); surface-aware
    /// hosts override [`HostApi::panel_widget_publish_for_plugin`].
    fn panel_widget_publish(
        &mut self,
        _panel_id: &str,
        _surface: crate::widget::WidgetSurface,
    ) -> Result<crate::widget::WidgetRevision, crate::widget::WidgetReject> {
        Err(crate::widget::WidgetReject {
            code: crate::widget::WidgetRejectCode::Unattached,
            current_revision: None,
        })
    }

    /// [`Self::panel_widget_publish`] for the transport's authenticated
    /// `plugin_id`.
    fn panel_widget_publish_for_plugin(
        &mut self,
        _plugin_id: &str,
        panel_id: &str,
        surface: crate::widget::WidgetSurface,
    ) -> Result<crate::widget::WidgetRevision, crate::widget::WidgetReject> {
        self.panel_widget_publish(panel_id, surface)
    }

    /// Patch a panel's stored scene atomically (API v29, additive): the
    /// bounded, revision-checked op list applies all-or-nothing against
    /// the stored head; a stale base or any op failure refuses with the
    /// typed rejection and zero mutation. The default is the
    /// transport-era stub (same as publishing): `Unattached` for
    /// structurally sound frames, nothing stored. Surface-aware hosts
    /// override [`HostApi::panel_surface_patch_for_plugin`].
    fn panel_surface_patch(
        &mut self,
        _panel_id: &str,
        _patch: crate::scene::ScenePatch,
    ) -> Result<SceneRevision, SurfaceReject> {
        Err(SurfaceReject {
            code: SurfaceRejectCode::Unattached,
            current_revision: None,
        })
    }

    /// Patch from the host's authenticated transport identity. The
    /// default keeps the direct-host behavior; surface-aware hosts
    /// override it.
    fn panel_surface_patch_for_plugin(
        &mut self,
        _plugin_id: &str,
        panel_id: &str,
        patch: crate::scene::ScenePatch,
    ) -> Result<SceneRevision, SurfaceReject> {
        self.panel_surface_patch(panel_id, patch)
    }

    /// Install a bounded widget page into the panel's widget surface
    /// (API v29, additive): the lazy-expansion/paging primitive. The
    /// default is the transport-era stub (Unattached; nothing stored).
    /// Surface-aware hosts override
    /// [`HostApi::panel_surface_page_for_plugin`].
    fn panel_surface_page(
        &mut self,
        _panel_id: &str,
        _page: crate::widget::WidgetPage,
    ) -> Result<crate::widget::WidgetRevision, crate::widget::WidgetReject> {
        Err(crate::widget::WidgetReject {
            code: crate::widget::WidgetRejectCode::Unattached,
            current_revision: None,
        })
    }

    /// Install from the host's authenticated transport identity. The
    /// default keeps the direct-host behavior; surface-aware hosts
    /// override it.
    fn panel_surface_page_for_plugin(
        &mut self,
        _plugin_id: &str,
        panel_id: &str,
        page: crate::widget::WidgetPage,
    ) -> Result<crate::widget::WidgetRevision, crate::widget::WidgetReject> {
        self.panel_surface_page(panel_id, page)
    }

    /// Publish (or replace) a panel's TABLE surface (API v29, additive):
    /// stable row keys, typed scalar cells. The default is the
    /// transport-era stub (Unattached; nothing stored); surface-aware
    /// hosts override [`HostApi::panel_table_publish_for_plugin`].
    fn panel_table_publish(
        &mut self,
        _panel_id: &str,
        _surface: crate::tables::TableSurface,
    ) -> Result<crate::tables::TableRevision, crate::tables::TableReject> {
        Err(crate::tables::TableReject {
            code: crate::tables::TableRejectCode::Unattached,
            current_revision: None,
        })
    }

    /// [`Self::panel_table_publish`] for the transport's authenticated
    /// `plugin_id`.
    fn panel_table_publish_for_plugin(
        &mut self,
        _plugin_id: &str,
        panel_id: &str,
        surface: crate::tables::TableSurface,
    ) -> Result<crate::tables::TableRevision, crate::tables::TableReject> {
        self.panel_table_publish(panel_id, surface)
    }

    /// Patch a panel's stored TABLE atomically (API v29, additive):
    /// cell/row ops apply all-or-nothing against the stored head. The
    /// default is the transport-era stub (Unattached; nothing stored).
    fn panel_surface_table_patch(
        &mut self,
        _panel_id: &str,
        _patch: crate::tables::TablePatch,
    ) -> Result<crate::tables::TableRevision, crate::tables::TableReject> {
        Err(crate::tables::TableReject {
            code: crate::tables::TableRejectCode::Unattached,
            current_revision: None,
        })
    }

    /// [`Self::panel_surface_table_patch`] for the transport's
    /// authenticated `plugin_id`.
    fn panel_surface_table_patch_for_plugin(
        &mut self,
        _plugin_id: &str,
        panel_id: &str,
        patch: crate::tables::TablePatch,
    ) -> Result<crate::tables::TableRevision, crate::tables::TableReject> {
        self.panel_surface_table_patch(panel_id, patch)
    }

    /// The references the drawing attaches, a DWG xref with its model-space
    /// block references and their bounds in this drawing's coordinates
    /// (API v42).
    fn xrefs(&mut self) -> Result<Vec<XrefInfo>, String> {
        Err("this host does not list references".to_owned())
    }

    /// Grey a ribbon button out (`enabled` false) or enable it again, by its
    /// tool id: a greyed button cannot be clicked. Returns `false` when no
    /// ribbon button has that id (API v42).
    fn set_ribbon_enabled(&mut self, _tool_id: &str, _enabled: bool) -> bool {
        false
    }

    /// Show `text` in the status bar under `slot`, replacing what the slot
    /// showed, or remove the slot with `None`. Slots are shared by all
    /// plugins, so start the name with your plugin id. Returns `false` when
    /// the host has no status bar text (API v42).
    fn set_status_text(&mut self, _slot: &str, _text: Option<&str>) -> bool {
        false
    }

    // ---- Batched entity writes (API v45, additive; appended at ABI tail). ----

    /// Replace several existing entities in one host pass, preserving each
    /// entity's handle and owning block (API v45, additive). Returns one
    /// outcome per input entity in request order (`false` for unknown handles,
    /// locked layers, or rejected mutations). Unlike
    /// [`HostApi::update_entities_transaction`], this does not open its own
    /// undo step and applies valid items independently.
    fn update_entities(&mut self, entities: Vec<EntityType>) -> Vec<bool> {
        entities.into_iter().map(|e| self.update_entity(e)).collect()
    }

    /// Delete several entities in one host pass (API v45, additive). Returns
    /// one outcome per input handle in request order (`true` when the entity
    /// was removed, `false` when absent or on a locked layer).
    fn remove_entities(&mut self, handles: Vec<Handle>) -> Vec<bool> {
        handles.into_iter().map(|h| self.remove_entity(h)).collect()
    }

    // ---- Host operations (API v47, additive; appended at ABI tail). ----

    /// Run a host operation of the host's registry and return the verdict
    /// on every item (API v47, additive).
    ///
    /// The request names an op (the op [`crate::ops::OP_CATALOG`] lists the
    /// registry) and carries JSON text arguments for each item. The host
    /// checks the request against the op's caps and rules before the op runs,
    /// and answers every item as applied or rejected with a reason. The
    /// plugin receives no document record for an op.
    ///
    /// `Err` means the request was not run: its frame broke a rule, or the
    /// host does not serve the op. The default serves the operations that
    /// need no host state (today the catalog read) and refuses every other
    /// op; a host overrides it with its registry.
    ///
    /// The undo settings in the request are accepted only for mutating ops.
    /// A mutating request that applied an item opened exactly one undo step,
    /// named in the response.
    fn op_invoke(
        &mut self,
        request: &crate::ops::OpRequest,
    ) -> Result<crate::ops::OpResponse, String> {
        crate::ops::invoke_builtin(request)
    }

    /// Checks a plugin's write of an application record before it is stored
    /// (API v47, additive). `caller_plugin_id` is the authenticated id of the
    /// plugin that asked for the write, `app_name` the record's application
    /// name and `record_json` the record in its JSON form
    /// ([`crate::records::xdata_record_json`]).
    ///
    /// `Err` holds the reason the write is refused, for the caller's error
    /// log. The default accepts every write; a host overrides it with its
    /// registry of declared record schemas.
    fn check_plugin_record_write(
        &mut self,
        _caller_plugin_id: &str,
        _app_name: &str,
        _record_json: &serde_json::Value,
    ) -> Result<(), String> {
        let _ = _caller_plugin_id;
        let _ = _app_name;
        let _ = _record_json;
        Ok(())
    }

    /// [`HostApi::op_invoke`] with the calling plugin's authenticated
    /// identity (API v47, additive; appended at ABI tail).
    ///
    /// `plugin_id` is the manifest id the transport authenticated for the
    /// calling process — fixed by the connection, never carried on the wire.
    /// The operations that need no identity answer exactly as
    /// [`HostApi::op_invoke`] would; the ops that check the caller's rights
    /// (today `entity.create@1`, which needs the capability
    /// `entity.write.<kind>@1` in the caller's declarations) read them here.
    /// The additive twin keeps every existing host and the trait's older
    /// users unchanged: the default ignores the id and delegates.
    fn op_invoke_for_plugin(
        &mut self,
        plugin_id: &str,
        request: &crate::ops::OpRequest,
    ) -> Result<crate::ops::OpResponse, String> {
        let _ = plugin_id;
        self.op_invoke(request)
    }

    /// Update a panel with the two optional direct-edit fields
    /// (`cell_errors`, `kpis`) of API v51 beside the values (additive;
    /// appended at the ABI tail). The default drops the two fields and
    /// answers through [`Self::update_panel`]: a host that predates
    /// the fields has no place to show them, and a plugin that does not
    /// implement this call keeps compiling.
    fn update_panel_values_extended(
        &mut self,
        panel_id: &str,
        values: crate::dialog::UpdatePanelValues,
    ) -> bool {
        self.update_panel(panel_id, values.values)
    }

    /// [`Self::update_panel_values_extended`] for the transport's
    /// authenticated owner. The default keeps the legacy values behavior —
    /// through the authenticated legacy path — and drops the two fields.
    fn update_panel_values_extended_for_plugin(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        values: crate::dialog::UpdatePanelValues,
    ) -> bool {
        self.update_panel_for_plugin(plugin_id, panel_id, values.values)
    }

    /// Declare (or clear, with an empty batch) the calling plugin's custom
    /// grip points with the API v52 reference anchors (additive; appended
    /// at the ABI tail). Each declaration is today's [`PluginGrip`] beside
    /// an optional [`PluginGripRef`]; a reference anchor makes the host
    /// compute the grip's point from the object's record at declaration
    /// time — the same decode the bounded reads serve — and the existing
    /// axis and XY-plane constraints and drag rules apply to the computed
    /// point exactly as to an absolute one. A reference that reads nothing
    /// point-shaped refuses the declaration with a reason.
    ///
    /// The v11 [`Self::set_plugin_grips`] keeps its exact payload, so an
    /// older plugin's bytes decode unchanged; the new batch is its tail
    /// twin. The default refuses with a reason, so a plugin that does not
    /// implement this call keeps compiling.
    fn set_plugin_grips_ref(
        &mut self,
        _plugin_id: &str,
        _grips: Vec<PluginGripDecl>,
    ) -> Result<(), String> {
        Err("Reference-anchored grips are not supported by this host".to_owned())
    }

    /// The paper sizes the plot device `device` offers, as canonical media
    /// names (`ISO_A4_(210.00_x_297.00_MM)`), the form a layout's
    /// `CanonicalMediaName` stores (API v67, additive; appended at the ABI
    /// tail). A printer lists the sheets it reported; PDF output, a plotter
    /// configuration and a printer that could not be asked list the paper
    /// catalogue.
    fn plot_media_names(&mut self, _device: &str) -> Result<Vec<String>, String> {
        Err("this host does not list plot media".to_owned())
    }

    /// Declare the calling plugin's custom grips, each with the point the
    /// drag's drafting aids measure from (API v70, additive). The batch
    /// follows the v11 law of [`Self::set_plugin_grips`]: it replaces the
    /// plugin's grips in this drawing, with the same checks and caps.
    ///
    /// The v11 batch keeps its exact payload, so an older plugin's bytes
    /// decode unchanged; this batch is its tail twin. The default refuses
    /// with a reason, so a host that does not implement it keeps compiling.
    fn set_plugin_grips_based(
        &mut self,
        _plugin_id: &str,
        _grips: Vec<PluginGripBased>,
    ) -> Result<(), String> {
        Err("Grips with a drafting base are not supported by this host".to_owned())
    }

    /// Change where `handles` draw among the entities of their space (API
    /// v81, additive), as the draw order command does: a plugin keeps a
    /// symbol above the lines it sits on after it rewrites those lines.
    ///
    /// The order is written to the drawing, so it saves and reopens. A
    /// change inside a plugin-opened `push_undo` scope joins it; a call with
    /// no scope open is one undo step of its own. An unknown handle, or no
    /// usable reference for `Above` / `Under`, is refused before anything
    /// changes. The default refuses with a reason, so a host that does not
    /// implement it keeps compiling.
    fn set_draw_order(
        &mut self,
        _handles: &[Handle],
        _placement: DrawOrderPlacement,
    ) -> Result<(), String> {
        Err("Draw order is not supported by this host".to_owned())
    }

    /// Show read-only `sections` in the Properties palette, under the rows of
    /// the objects selected in the drawing `tab_id` (API v86). `revision` is
    /// the one [`HostNotification::SelectionChangedDigest`] gave: rows for an
    /// older selection are refused, and the next change of the selection
    /// takes them away. Calling again replaces the plugin's rows; no sections
    /// removes them. Nothing goes into the drawing. `false` when refused:
    /// also for nothing selected, more than [`MAX_SELECTION_PROPERTY_ROWS`]
    /// rows or a text over [`MAX_SELECTION_PROPERTY_TEXT`] bytes.
    fn set_selection_properties(
        &mut self,
        _tab_id: u64,
        _revision: u64,
        _sections: Vec<PropertySection>,
    ) -> bool {
        false
    }

    /// [`Self::set_selection_properties`] for the transport's authenticated
    /// `plugin_id`.
    fn set_selection_properties_for_plugin(
        &mut self,
        _plugin_id: &str,
        tab_id: u64,
        revision: u64,
        sections: Vec<PropertySection>,
    ) -> bool {
        self.set_selection_properties(tab_id, revision, sections)
    }

    /// Show `sections` of editable rows in the Properties palette for the
    /// selection of the drawing `tab_id` (API v88), next to the read-only
    /// rows of [`Self::set_selection_properties`], which stay as they are.
    /// Each section names its `targets`, all of them selected objects; the
    /// palette shows how many of the selection they are. A committed edit
    /// comes back as [`HostNotification::SelectionPropertyEdited`]. Calling
    /// again replaces the plugin's editable rows; no sections removes them.
    /// `false` when refused: for an older `revision`, nothing selected, a
    /// target that is not selected, an empty or repeated id, more than
    /// [`MAX_SELECTION_PROPERTY_ROWS`] rows or a text over
    /// [`MAX_SELECTION_PROPERTY_TEXT`] bytes.
    fn set_editable_selection_properties(
        &mut self,
        _tab_id: u64,
        _revision: u64,
        _sections: Vec<EditablePropertySection>,
    ) -> bool {
        false
    }

    /// [`Self::set_editable_selection_properties`] for the transport's
    /// authenticated `plugin_id`.
    fn set_editable_selection_properties_for_plugin(
        &mut self,
        _plugin_id: &str,
        tab_id: u64,
        revision: u64,
        sections: Vec<EditablePropertySection>,
    ) -> bool {
        self.set_editable_selection_properties(tab_id, revision, sections)
    }

    fn set_map_sources(&mut self, _tab_id: u64, _sources: Vec<crate::live_map::MapSource>) -> bool {
        false
    }

    fn set_map_sources_for_plugin(
        &mut self,
        _plugin_id: &str,
        tab_id: u64,
        sources: Vec<crate::live_map::MapSource>,
    ) -> bool {
        self.set_map_sources(tab_id, sources)
    }

    fn add_map_tiles(
        &mut self,
        _source: &str,
        _tiles: Vec<crate::live_map::MapTile>,
        _trouble: Option<String>,
    ) -> bool {
        false
    }

    /// Tight world-space bounding box `(min, max)` of `entity` evaluated
    /// against the active drawing's tables and font layout (API v118,
    /// additive; appended at the ABI tail).
    ///
    /// Returns `Ok(Some((min, max)))` when the entity has finite extents,
    /// `Ok(None)` when the entity has no extents (e.g. empty text, ray,
    /// xline), and `Err(_)` when the host does not support this query.
    #[allow(clippy::type_complexity)] // reason: public plugin interface
    fn entity_bounds(&self, _entity: &EntityType) -> Result<Option<([f64; 3], [f64; 3])>, String> {
        Err("entity_bounds is not supported by this host".to_owned())
    }

    /// Say where the plugin's sections stand in the Properties palette and
    /// which attribute rows they make needless, for the selection of the
    /// drawing `tab_id` (API v122, additive; appended at the ABI tail). It
    /// lives as long as the rows of [`Self::set_selection_properties`] and
    /// [`Self::set_editable_selection_properties`], comes before or after
    /// them, and does nothing while the plugin shows none. Calling again
    /// replaces it. `false` when refused: for an older `revision`, nothing
    /// selected, an object that is not selected, more than
    /// [`MAX_SELECTION_PROPERTY_ROWS`] tags for one object or a tag over
    /// [`MAX_SELECTION_PROPERTY_TEXT`] bytes.
    fn set_selection_properties_layout(
        &mut self,
        _tab_id: u64,
        _revision: u64,
        _layout: SelectionPropertiesLayout,
    ) -> bool {
        false
    }

    /// [`Self::set_selection_properties_layout`] for the transport's
    /// authenticated `plugin_id`.
    fn set_selection_properties_layout_for_plugin(
        &mut self,
        _plugin_id: &str,
        tab_id: u64,
        revision: u64,
        layout: SelectionPropertiesLayout,
    ) -> bool {
        self.set_selection_properties_layout(tab_id, revision, layout)
    }
}

/// Where a plugin's sections stand in the Properties palette
/// ([`SelectionPropertiesLayout`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SectionPlacement {
    /// Under the rows of the selected objects.
    #[default]
    End,
    /// Above them. Several plugins follow each other by plugin id.
    Top,
}

/// How a plugin's sections stand among the other rows of the Properties
/// palette ([`HostApi::set_selection_properties_layout`], API v122).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectionPropertiesLayout {
    pub placement: SectionPlacement,
    /// For a selected object, the tags of the attributes the plugin shows in
    /// a section of its own. The palette folds those rows of the block away
    /// under one line that opens them again, where every object shown has
    /// the tag listed.
    pub covered_attributes: Vec<(Handle, Vec<String>)>,
}

/// The most rows one plugin may show for a selection
/// ([`HostApi::set_selection_properties`]).
pub const MAX_SELECTION_PROPERTY_ROWS: usize = 200;

/// The longest title, label or value in such a row, in bytes.
pub const MAX_SELECTION_PROPERTY_TEXT: usize = 4096;

/// A titled group of rows a plugin shows in the Properties palette
/// ([`HostApi::set_selection_properties`], API v86).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PropertySection {
    pub title: String,
    pub rows: Vec<PropertyRow>,
}

/// One read-only row of a [`PropertySection`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PropertyRow {
    pub label: String,
    pub value: String,
}

/// A titled group of editable rows a plugin shows in the Properties palette
/// for some of the selected objects
/// ([`HostApi::set_editable_selection_properties`], API v88).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditablePropertySection {
    /// The plugin's id for the section, sent back with an edit.
    pub id: String,
    pub title: String,
    /// The selected objects the section's rows stand for.
    pub targets: Vec<Handle>,
    pub rows: Vec<EditablePropertyRow>,
}

/// One row of an [`EditablePropertySection`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditablePropertyRow {
    /// The plugin's id for the row, sent back with an edit; the label can
    /// change with the language, the id does not.
    pub id: String,
    pub label: String,
    /// The value the targets share, or [`PropertyValue::Mixed`].
    pub value: PropertyValue,
    /// What the row shows for the value (`+6,425`, `5 mm`); empty shows the
    /// value itself.
    pub display: String,
    pub editor: PropertyEditor,
}

/// The value of an [`EditablePropertyRow`], and of an edit of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PropertyValue {
    /// The targets do not share one value: the row shows *VARIES* and
    /// changes nothing until a value is typed or picked.
    Mixed,
    Text(String),
    Number(f64),
}

/// How an [`EditablePropertyRow`] is edited.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PropertyEditor {
    ReadOnly,
    Text,
    /// A number, refused outside `min..=max` where given.
    Number { min: Option<f64>, max: Option<f64> },
    /// One of these texts, from a list.
    Choice(Vec<String>),
}

/// The answer of a host without surface support: `InvalidSurface` for an
/// invalid scene, otherwise `Unattached`.
pub(crate) fn surface_reject_default_scene(scene: &PanelScene) -> SurfaceReject {
    let structural = scene.validate().is_ok();
    SurfaceReject {
        code: if structural {
            SurfaceRejectCode::Unattached
        } else {
            SurfaceRejectCode::InvalidSurface
        },
        current_revision: None,
    }
}

/// **Parametric-chain staging types (api 14, the v2 generic shapes).**
///
/// The declared-data contract for alignment chains the host stages from
/// ramps declared as DATA. The wire carries the record layer's declared
/// truth only — curve definitions and continuity — and the host owns the
/// evaluation (curve integrals), the seam audit and the reference-only
/// display staging. There is NO host-side species vocabulary: which
/// quantity a ramp drives per plane, which laws the record model restates
/// with which ramp payloads, and what a segment's ends must be are the
/// declaring plugin's own semantics; the host refuses only what it can
/// state generically (see [`CurveSegmentDef`]). The IFC 4.3 alignment
/// libraries that reuse this contract live in plugins (e.g. the civil-ifc
/// crate), not in this host.
///
/// Staged carriers: constant plan ramps as `Line`/`Arc` (exact), profile
/// slope ramps that are at-most-quadratic polynomials in the run as exact
/// clamped Hermite splines of degree up to 3 (const slopes as lines), and
/// everything else as measured-deviation LwPolyline chords within the
/// declared tolerance. A HELIX entity is never produced: the codec's
/// Helix is a 3D constant-pitch space spiral, and a plan ramp curve is a
/// 2D law — staging one for the other would be mathematically wrong.
///
/// The plane a parametric chain lives in. A chain is single-plane: the
/// driving quantity reads as the plan curvature in the plan plane and as
/// the profile slope in the profile plane (the record model's two sheets).
///
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParametricPlane {
    /// Plan view: world (x, y) coordinates in the drawing's model plane,
    /// bearings in radians CCW from +x (±2π-legal, normalized by the host).
    Plan,
    /// Profile sheet: (station, elevation) coordinates — x = the distance
    /// along the horizontal alignment, y = height, exactly the
    /// IfcAlignmentVerticalSegment frame. No rotation applies.
    Profile,
}

/// One declared segment of a parametric chain (api 14, the v2 shape).
///
/// Only continuity and the law ride the wire: the curve definition plus the
/// start point and direction. There is no species enum and no per-species
/// quantity vocabulary (gradients, radii, curvature-end fields, bank/cant
/// fields): the driving ramp IS the law, declared as data, and every
/// record-model reading of those names stays in the declaring plugin. The
/// host evaluates the generic contract only (see [`CurveSegmentDef`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParametricSegment {
    /// The curve definition: length, the driving ramp, the cross-slope data.
    pub def: CurveSegmentDef,
    /// Start point: plan = world (x, y); profile = (station, elevation).
    pub start_point: [f64; 2],
    /// Declared start direction, radians, ±2π-legal. Plan: bearing. Profile:
    /// the slope angle as the record declares it (the slope itself is the
    /// driving ramp's own data; this field is the continuity read the seam
    /// audit and joins consult).
    pub start_direction: f64,
}

/// The declared chain (API v14, additive): the record layer's truth, turned
/// into display geometry by the host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParametricChain {
    /// The plane the chain lives in.
    pub plane: ParametricPlane,
    /// The declared segments, start to end (at least one; each length must
    /// be greater than zero — a zero-length terminator is a plugin's
    /// staging detail, not a host contract, and refuses).
    pub segments: Vec<ParametricSegment>,
    /// Layer name for the staged display entities (the consumer's own
    /// display convention). Empty = the host's default layer.
    pub layer: String,
}

/// One evaluated point of a parametric chain (API v14, additive).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ParametricSample {
    /// Plane coordinates of the point (plan = world (x, y); profile =
    /// (station, elevation)).
    pub point: [f64; 2],
    /// Unit tangent in plane coordinates (plan = (cos θ, sin θ); profile =
    /// (1, gradient) / |(1, gradient)|).
    pub direction: [f64; 2],
}

/// **Generic curve-definition types (api 14; the v2 in-place reshaping).**
///
/// The host knows NO species: a curve is a driving-quantity ramp declared as
/// DATA over the unit station parameter, evaluated by the host's generic
/// integrator, audited at the declaring instance's own tolerance (the
/// seams' continuity bound — one declared accuracy for welds and chords),
/// and staged with
/// generic carriers (exact Hermite for the polynomial class, measured-
/// deviation chords otherwise). Species semantics (which quantity drives,
/// which ramps restate which law, what a segment's ends must be) are the
/// declaring plugin's own checks — the host refuses only what it can state
/// generically. These ARE the v14 envelope's shapes: the envelope was
/// reshaped IN PLACE before release (api_version stays 14) because no
/// deployed plugins pre-date the reshaping.
///
/// A curve ramp: the driving quantity's values over one unit parameter
/// (not `Copy`: the sampled arm carries a table; clone freely — staging
/// copies payloads once, the per-move tier borrows).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Ramp {
    /// An at-most-cubic polynomial ramp, coefficients ascending
    /// (`value(xi) = Σ coeffs[i]·xi^i`); the exact class: the ramp AND its
    /// integral are closed forms, and exact carriers derive generically.
    Polynomial {
        /// Coefficients in use (0..=3; higher entries ignored).
        degree: u8,
        /// Ascending coefficients, `coeffs[i]·xi^i`.
        coeffs: [f64; 4],
    },
    /// A piecewise-linear ramp: `count` active knots ascending in xi over
    /// [0, 1]; the integral accumulates per-interval quadratics. The same
    /// 6-slot layout the declared vocabulary shipped.
    Piecewise {
        /// Active knots (0 < count <= 6; the rest are padding).
        count: u32,
        /// The (xi, value) knots, ascending in xi.
        knots: [(f64, f64); 6],
    },
    /// A uniformly sampled table: `n` values at xi = i/(n-1); looked up
    /// O(log n) with a linear tail; the host precomputes the stage-time
    /// cumulative integrals so drag-time re-integration is O(log n) +
    /// a small exacting tail (the performance-critical drag tier).
    Sampled {
        /// Table length (1..=4096).
        n: u32,
        /// The values, uniform in xi.
        values: Vec<f64>,
    },
}

/// One generically-defined segment: continuity state exactly as the
/// segment struct carries it, plus the ramp payload in place of the
/// species vocabulary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurveSegmentDef {
    /// The record-model length (plan = arc length; profile = horizontal run).
    pub length: f64,
    /// The driving-quantity ramp over the unit parameter.
    pub ramp: Ramp,
    /// The secondary-quantity ramp as unnamed data (the cross-slope term a
    /// plugin's cant layout carries; the host integrates it for the
    /// record's secondary rows but slides NOTHING about the plane curve).
    pub cross_slope: Option<Ramp>,
}

/// What a plugin grip re-anchors, in record-model terms only (the generic
/// replacement for per-species drive semantics).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnchorLaw {
    /// Drag the end point in the sheet (the plan piers).
    EndStationToXY,
    /// Re-anchor the end elevation.
    EndElevation,
    /// Re-anchor the end slope (grade).
    EndGrade,
    /// Scale the ramp's end value of the driving quantity.
    EndCurvatureScale,
    /// Re-run the segment's length.
    Length,
}

/// **Plugin class-object staging types (API v14, additive).**
///
/// The generalization of the parametric staging contract: a plugin-declared
/// entity CLASS whose instances carry only identity (class id, schema
/// version, layer, record linkage) while the DEFINITION stays in the record
/// layer (XRecords — the file's only source of truth) and the display is
/// HOST-EVALUATED from a design descriptor. Alignment chains are exactly the
/// `ParametricChain` descriptor kind: a class instance whose design is a
/// chain stages through [`HostApi::stage_parametric_chain`]'s audited-seam,
/// cap, refusal, undo and reference-only discipline verbatim. Older hosts
/// simply answer the class methods with the standard degradation error.
///
/// The class declaration itself is session state like the v11 grip sets —
/// never written to the drawing file; instances stamp only XDATA identity
/// keys and record linkages, so a file without the plugin still renders its
/// staged (standard-entity) display and reads its records, it just has no
/// re-marking, re-staging or grip semantics until the plugin loads again.
///
/// A plugin-declared entity class (API v14).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginClassDeclaration {
    /// Stable identity key the host stamps on instances (XDATA class key —
    /// same key the plugin declares as its v10 `entity_classes` identity for
    /// presentation purposes; the host stamps it on HOST-staged instances so
    /// instance sets survive and re-associate across sessions).
    pub class_id: String,
    /// Monotone schema version of the class's parameter set (the record
    /// layer's truth). An instance refuses to stage against a live class
    /// whose version differs — the consumer re-declares and re-stages
    /// instead, keeping the records authoritative.
    pub schema_version: u32,
    /// The class's grip schema (ids and the parameter names they drive,
    /// matching the plugin's later `set_plugin_grips` declarations for its
    /// instances). The host uses it for instance validation; grip
    /// interpretation stays the declaring plugin's per the v11 law.
    pub grip_schema: Vec<PluginGripSchemaEntry>,
    /// The class's parameter schema (API v14, additive; serde default keeps
    /// earlier declarations readable): WHAT the parameters are — names, value
    /// kinds, and which rows host surfaces (the properties panel) may write.
    /// Declaring parameters turns the record layer's truth into named
    /// properties; the values themselves stay on the instance's design
    /// record row. Names must be unique and non-empty (registering refuses
    /// otherwise).
    #[serde(default)]
    pub parameters: Vec<PluginClassParameter>,
}

/// One grip in a class's schema (API v14): which parameter of the class
/// schema this grip drives. Drag semantics remain the declaring plugin's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginGripSchemaEntry {
    /// Grip id â€” links a schema row to the plugin's `set_plugin_grips`
    /// declaration (the drag's `CustomGripEvent::grip_id`).
    pub grip_id: u64,
    /// Parameter name in the class's record layer this grip drives
    /// (e.g. `"peak_gradient"`).
    pub param_name: String,
    /// (API v14, additive) The design point this grip re-anchors in a
    /// descriptor-backed drag: when the drag's Begin answer hands the host
    /// a live descriptor design, the host re-derives that design per
    /// coalesced cursor move through THIS declared rule instead of
    /// streaming Move frames. `None` (the serde default: earlier
    /// declarations and streaming-only grips) keeps the v11/v12 semantics
    /// untouched.
    #[serde(default)]
    pub drives: Option<PluginGripAnchor>,
}

/// The design point a descriptor-backed grip re-anchors (api 14; the v2
/// anchor-law shape — the v14 envelope was reshaped in place before
/// release, so the earlier empty drive struct never shipped). The cursor's
/// move REPLACES that point of the declared design: the segment's named
/// end follows the cursor per the declared anchor law, the driving ramp
/// re-derives per its own integral law (one generic arm-consistent
/// re-anchor — no per-species host code), the joints re-declare downstream
/// from the engine's own sampling, and the chain's own audit gates every
/// move's design. The host serves only what it can state generically: the
/// profile plane's end-side anchor laws. A drive outside that set (the
/// plan plane, the START side, a segment index out of the descriptor's
/// range) keeps the v12 streaming path, with one headline in the error
/// queue naming the constraint. Future drives append as NEW serde-default
/// fields on this struct (never new positions inside it) so older hosts
/// deserialize them harmlessly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginGripAnchor {
    /// Zero-based index into the descriptor chain's segments.
    pub segment: u32,
    /// Whether the grip re-anchors that segment's START point; `false`
    /// names the segment's end. The host serves the END side only (an
    /// END-point drag fully re-derives the section through its own ramp
    /// law); a declared START side keeps the streaming path until a host
    /// release serves it.
    pub at_start: bool,
    /// The record-model quantity this grip re-anchors.
    pub anchor: AnchorLaw,
}

/// One declared class parameter (API v14, additive): a name, a value kind,
/// and an editability. The schema lets host surfaces render a class
/// instance's parameters without the plugin's source: the value lives on
/// the instance's design record row (the record layer stays the only
/// truth); the declaration only says what kinds exist and which rows the
/// host's property surfaces may write. The host never invents parameter
/// semantics for a name or kind it does not know.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginClassParameter {
    /// The parameter's name as the record row and host surfaces address it.
    pub name: String,
    /// The value kind the record row carries.
    pub value_kind: PluginClassParameterKind,
    /// Whether host property surfaces may write this row. A write composes
    /// as one undo step through the session's XRecord update path, and the
    /// declaring plugin re-stages from the record's dirty notification.
    /// Read-only rows render but never write.
    pub editable: bool,
}

/// The value kind of one declared class parameter (API v14, additive).
/// Kinds append at the END only (the wire encodes a variant by its
/// position).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PluginClassParameterKind {
    /// A floating-point quantity; the record row carries an XRecord double
    /// (an integral reading casts to one).
    Real,
    /// A count; the record row carries an XRecord integer.
    Integer,
    /// Free text; the record row carries an XRecord string.
    Text,
}

/// One read row of a class instance's declared parameters (API v14,
/// additive; the wire carrier of
/// [`HostApi::plugin_class_instance_properties`]). The value is exactly
/// what the record row carries — only the declared kind's own reading,
/// never a unit or semantic conversion; `None` = the record does not
/// carry this parameter's pair yet (the row renders the declaration).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginClassParameterRow {
    /// The parameter's declared name.
    pub name: String,
    /// The declared kind the row prints under.
    pub value_kind: PluginClassParameterKind,
    /// Whether host property surfaces may write this row.
    pub editable: bool,
    /// The record row's own printed value; `None` when absent.
    pub value: Option<String>,
}

fn deserialize_selectable_custom<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: serde::Deserializer<'de>,
{
    // bincode 1 reports UnexpectedEof instead of a missing sequence element
    // for a v17 payload ending immediately before this trailing field.
    bool::deserialize(deserializer).or(Ok(false))
}

/// One staged instance of a registered plugin class (API v14): identity plus
/// a host-evaluated design descriptor. Records carry the truth; the host
/// never re-interprets anything the plugin does not declare here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginClassInstance {
    /// Must equal a class registered in this session (else the staging
    /// refuses before any change).
    pub class_id: String,
    /// The schema version the instance was authored against (refuses on
    /// mismatch with the live declaration).
    pub schema_version: u32,
    /// The host-evaluated display design.
    pub design: PluginDisplayDescriptor,
    /// The instance's own tolerance (chain designs: BOTH readings — the
    /// carrier tolerance of the table-law ramps' chords AND the seam
    /// continuity bound of the chain's audited welds: the point seam
    /// reads it as meters, the plan's bearing seam as radians, the
    /// profile's slope seam as the gradient family). The declared
    /// accuracy is the record model's own declaration, one number.
    #[serde(default)]
    pub tolerance: f64,
    /// Layer for the staged display set; empty = the host's default layer.
    pub layer: String,
    /// NOD-side record name holding this instance's parameter truth (the
    /// handles-to-records linkage the plugin maintains).
    #[serde(default)]
    pub design_record: String,
    /// Keep this staged display set selectable for plugin custom grips/panels,
    /// while suppressing native vertex editing and native property updates.
    ///
    /// API v18 additive. Absent v17 payloads decode as `false`, preserving the
    /// legacy reference-only staging behavior byte-for-byte.
    #[serde(default, deserialize_with = "deserialize_selectable_custom")]
    pub selectable_custom: bool,
}

/// Host-evaluated display descriptor kinds (API v14, additive).
///
/// Kinds append at the END only (the wire encodes a variant by its
/// position); the first host-known kind is the v14 parametric engine for
/// alignment chains. A kind the host does not know refuses the staging at
/// the contract — never approximated, never silently dropped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PluginDisplayDescriptor {
    /// The v14 parametric engine is the host-known evaluator (the same wire
    /// grammar [`HostApi::stage_parametric_chain`] takes).
    ParametricChain(ParametricChain),
    // New descriptor kinds go after the existing ones: inserting one earlier
    // would make a plugin built against the previous API send its kind and
    // have the host read it as something else.
}

impl PluginDisplayDescriptor {
    /// (API v14, additive) A stable diagnostic label for the error queue and
    /// the logs. Later kinds append their arm here (the law: kinds append at
    /// the END only).
    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::ParametricChain(_) => "ParametricChain",
        }
    }
}

/// The drawing's geographic location (API v22, additive): what
/// [`HostApi::set_geo_location`] writes into the model-space GEODATA object.
///
/// Drawing units, the up direction and the scale method follow the drawing
/// (INSUNITS) when the object is first created; an existing object keeps them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeoLocation {
    /// `EPSG:<code>`, a WKT definition, or a MapGuide XML definition with an
    /// EPSG alias. Geographic CRSs make the object geographic (type 3),
    /// projected ones a projected grid (type 2).
    pub coordinate_system: String,
    /// The point in drawing coordinates that is placed at `reference_point`.
    pub design_point: [f64; 3],
    /// The same point in CRS coordinates (easting/northing, or lon/lat).
    pub reference_point: [f64; 3],
    /// North in drawing XY; `[0.0, 1.0]` is drawing +Y.
    pub north_direction: [f64; 2],
}

/// One XRecord addressed by dictionary path + name (API v13, additive).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct XRecordRead {
    pub dictionary_path: Vec<String>,
    pub name: String,
}

/// One XRecord update in a batch (API v13, additive).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct XRecordUpdate {
    pub dictionary_path: Vec<String>,
    pub name: String,
    pub entries: Vec<XRecordEntry>,
}

/// Configuration properties for creating or modifying a layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LayerConfig {
    pub name: String,
    pub color: Option<document::types::Color>,
    pub linetype: Option<String>,
    pub lineweight: Option<document::types::LineWeight>,
    pub off: Option<bool>,
    pub frozen: Option<bool>,
    pub locked: Option<bool>,
    pub plottable: Option<bool>,
    pub transparency: Option<document::types::Transparency>,
    pub description: Option<String>,
}

/// Simplified, read-only entity kind exposed by [`DocumentReader`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaderEntityKind {
    Point,
    Line,
    Circle,
    Arc,
    Polyline,
    Text,
    Other,
}

/// A 3D point returned by [`DocumentReader`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReaderPoint {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// A read-only view of one entity, borrowed from a [`DocumentReader`].
pub struct ReaderEntity<'a> {
    /// Entity handle in the host document.
    pub handle: Handle,
    /// Simplified entity type.
    pub kind: ReaderEntityKind,
    /// Name of the layer the entity lives on.
    pub layer_name: &'a str,
    /// If the entity is a point, its coordinates.
    pub point: Option<ReaderPoint>,
}

/// Read-only, zero-copy view of a CAD document.
///
/// For out-of-process plugins this is backed by host-owned shared memory. The
/// plugin receives only references into that mapping, so the document model is
/// not copied into the plugin's heap.
pub trait DocumentReader {
    /// Total number of entities in the document.
    fn entity_count(&self) -> usize;

    /// Iterate over all entities without allocating a full `Document`.
    fn for_each_entity(&self, f: &mut dyn FnMut(ReaderEntity<'_>));

    /// Look up a layer name by handle.
    fn layer_name(&self, handle: Handle) -> Option<&str>;

    /// Look up an APPID name by handle.
    fn app_id_name(&self, handle: Handle) -> Option<&str>;
}

impl ReaderEntityKind {
    /// Map a concrete `EntityType` to the simplified reader kind.
    pub fn from_entity(entity: &EntityType) -> Self {
        match entity {
            EntityType::Point(_) => ReaderEntityKind::Point,
            EntityType::Line(_) => ReaderEntityKind::Line,
            EntityType::Circle(_) => ReaderEntityKind::Circle,
            EntityType::Arc(_) => ReaderEntityKind::Arc,
            EntityType::Polyline(_)
            | EntityType::Polyline2D(_)
            | EntityType::Polyline3D(_)
            | EntityType::LwPolyline(_) => ReaderEntityKind::Polyline,
            EntityType::Text(_) | EntityType::MText(_) => ReaderEntityKind::Text,
            _ => ReaderEntityKind::Other,
        }
    }
}

/// In-process `DocumentReader` implementation that wraps a borrowed `Document`.
pub struct CadDocumentReader<'a>(pub &'a Document);

impl<'a> DocumentReader for CadDocumentReader<'a> {
    fn entity_count(&self) -> usize {
        self.0.entities().count()
    }

    fn for_each_entity(&self, f: &mut dyn FnMut(ReaderEntity<'_>)) {
        for entity in self.0.entities() {
            let kind = ReaderEntityKind::from_entity(entity);
            let layer_name = entity.common().layer.as_str();
            let point = match entity {
                EntityType::Point(p) => Some(ReaderPoint {
                    x: p.location.x,
                    y: p.location.y,
                    z: p.location.z,
                }),
                _ => None,
            };
            f(ReaderEntity {
                handle: entity.common().handle,
                kind,
                layer_name,
                point,
            });
        }
    }

    fn layer_name(&self, handle: Handle) -> Option<&str> {
        self.0
            .layers
            .iter()
            .find(|layer| layer.handle == handle)
            .map(|layer| layer.name.as_str())
    }

    fn app_id_name(&self, handle: Handle) -> Option<&str> {
        self.0
            .app_ids
            .iter()
            .find(|app_id| app_id.handle == handle)
            .map(|app_id| app_id.name.as_str())
    }
}

/// Typed read of per-tab plugin state stored under `plugin_id`.
pub fn plugin_state<'a, T: Any + Send + Sync>(
    host: &'a dyn HostApi,
    plugin_id: &str,
) -> Option<&'a T> {
    host.plugin_state_any(plugin_id)?.downcast_ref::<T>()
}

/// Typed mutable access to per-tab plugin state stored under `plugin_id`.
pub fn plugin_state_mut<'a, T: Any + Send + Sync>(
    host: &'a mut dyn HostApi,
    plugin_id: &str,
) -> Option<&'a mut T> {
    host.plugin_state_any_mut(plugin_id)?.downcast_mut::<T>()
}

/// Typed get-or-insert of per-tab plugin state stored under `plugin_id`.
///
/// Returns `None` when this host cannot hold state (out-of-process plugins)
/// or when existing state under `plugin_id` has a different type.
pub fn ensure_plugin_state<'a, T: Any + Send + Sync>(
    host: &'a mut dyn HostApi,
    plugin_id: &'static str,
    init: impl FnOnce() -> T,
) -> Option<&'a mut T> {
    let mut init = Some(init);
    let any = host.ensure_plugin_state_any(plugin_id, &mut || match init.take() {
        Some(make) => Box::new(make()),
        None => Box::new(()),
    });
    any?.downcast_mut::<T>()
}

#[cfg(feature = "host")]
mod repl {
    use serde::{Deserialize, Serialize};

    /// Source surface that submitted a REPL code snippet.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[non_exhaustive]
    pub enum CommandSource {
        CommandLine,
        Script,
        Editor,
    }

    /// Outcome of a REPL `ExecuteCode` request.
    #[derive(Debug, Clone, Serialize, Deserialize)]
    #[non_exhaustive]
    pub struct ExecutionResult {
        pub success: bool,
        pub output: Option<String>,
        pub error: Option<String>,
        pub error_type: Option<String>,
        pub traceback: Option<String>,
        pub line_number: Option<u32>,
        pub column_number: Option<u32>,
        pub duration_ms: f64,
    }

    impl ExecutionResult {
        /// Create a new execution result.
        pub fn new(
            success: bool,
            output: Option<String>,
            error: Option<String>,
            error_type: Option<String>,
            traceback: Option<String>,
            position: Option<(u32, u32)>,
            duration_ms: f64,
        ) -> Self {
            let (line_number, column_number) = match position {
                Some((l, c)) => (Some(l), Some(c)),
                None => (None, None),
            };
            Self {
                success,
                output,
                error,
                error_type,
                traceback,
                line_number,
                column_number,
                duration_ms,
            }
        }
    }

    /// Spawn a thread that runs `f` and calls `respond` with the returned
    /// `ExecutionResult`. If `f` panics, `respond` is called with a panic error
    /// result instead, so the host never waits indefinitely for a callback that
    /// will never arrive.
    pub fn execute_code_guard<F>(
        respond: Box<dyn FnOnce(ExecutionResult) + Send>,
        f: F,
    ) -> std::thread::JoinHandle<()>
    where
        F: FnOnce() -> ExecutionResult + Send + 'static,
    {
        std::thread::spawn(move || {
            let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
                Ok(result) => result,
                Err(payload) => {
                    let msg = payload
                        .downcast_ref::<&str>()
                        .copied()
                        .or_else(|| payload.downcast_ref::<String>().map(|s| s.as_str()))
                        .unwrap_or("execute_code panicked");
                    ExecutionResult {
                        success: false,
                        output: None,
                        error: Some(format!("panic: {}", msg)),
                        error_type: Some("panic".to_string()),
                        traceback: None,
                        line_number: None,
                        column_number: None,
                        duration_ms: 0.0,
                    }
                }
            };
            respond(result);
        })
    }
}

#[cfg(feature = "host")]
pub use repl::{CommandSource, ExecutionResult, execute_code_guard};

/// An object pick answered as a reference through the kind registry
/// (API v52, additive; the carrier of
/// [`InteractiveCommand::on_object_pick_ref`]).
///
/// The host computes both answer fields at pick time: `kind` is the registry
/// kind of the picked object (the kind `entity.resolve@1` reports for the
/// same handle), and `element` is the zero-based slot of the picked element
/// in the kind's element collection where the host can name one from the
/// pick point (an alignment element under the cursor, a surface triangle
/// under it). `element` is `None` when the kind keeps no elements or the
/// pick point names none of them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectPickRef {
    /// The picked object's handle — the same handle the legacy pick event
    /// carries, so a plugin can key both answers the same way.
    pub handle: Handle,
    /// The pick point in world space.
    pub pt: [f64; 3],
    /// The registry kind of the picked object.
    pub kind: String,
    /// The picked element's zero-based slot in the kind's element
    /// collection, where the host can name one from the pick point.
    pub element: Option<u32>,
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;

    /// Wire round-trip helper (host.rs test convention): bincode-serialize a
    /// notification, deserialize it back, and assert the decoded value equals
    /// the original. Returns the decoded value for field-level assertions.
    fn assert_serde_roundtrip(notification: HostNotification) -> HostNotification {
        let bytes = bincode::serialize(&notification).expect("serialize HostNotification");
        let got: HostNotification =
            bincode::deserialize(&bytes).expect("deserialize HostNotification");
        assert_eq!(
            got, notification,
            "the serialized notification must decode back to itself"
        );
        got
    }

    /// A populated [`HostNotification::DocumentChangedDelta`] (API v27),
    /// matching what a boundary publishes: categorized handle lists, the
    /// v13 record pairs, the snapshot correlation and the honesty flag.
    #[test]
    fn document_changed_delta_roundtrips_all_field_shapes() {
        // Snapshot published, incremental bound proven.
        let notified = assert_serde_roundtrip(HostNotification::DocumentChangedDelta {
            tab_id: 5,
            version: 41,
            added: vec![Handle::from(0x2A)],
            modified: vec![Handle::from(0x8A)],
            deleted: vec![Handle::from(0x15)],
            records: vec![(Handle::from(0x8A), "CVIFC".to_owned())],
            snapshot: Some(DocumentDeltaSnapshot {
                version: 41,
                generation: 2,
            }),
            full_refresh_required: false,
        });
        match notified {
            HostNotification::DocumentChangedDelta {
                added,
                modified,
                deleted,
                ..
            } => {
                assert_eq!(added.len() + modified.len() + deleted.len(), 3);
            }
            other => panic!("expected DocumentChangedDelta, got {other:?}"),
        }
        // Snapshot published, later in the store, still no refresh needed.
        assert_serde_roundtrip(HostNotification::DocumentChangedDelta {
            tab_id: 5,
            version: 41,
            added: vec![Handle::from(0x2A)],
            modified: vec![],
            deleted: vec![],
            records: vec![],
            snapshot: Some(DocumentDeltaSnapshot {
                version: 42,
                generation: 3,
            }),
            full_refresh_required: true,
        });
        // No V4 store open for the tab (the legitimate no-consumer case).
        assert_serde_roundtrip(HostNotification::DocumentChangedDelta {
            tab_id: 5,
            version: 41,
            added: vec![Handle::from(0x2A)],
            modified: vec![],
            deleted: vec![],
            records: vec![],
            snapshot: None,
            full_refresh_required: false,
        });
        // Provably-incomplete boundary (journal gap): lists full of real
        // handles AND the full-refresh flag set.
        assert_serde_roundtrip(HostNotification::DocumentChangedDelta {
            tab_id: 5,
            version: 41,
            added: vec![Handle::from(0x2A)],
            modified: vec![Handle::from(0x8A)],
            deleted: vec![Handle::from(0x15)],
            records: vec![],
            snapshot: None,
            full_refresh_required: true,
        });
    }

    /// A deleted handle STAYS in the delta even though it references no live
    /// entity anymore (the deletion itself is the information — API v27):
    /// deserialization must not drop, zero-fix or re-resolve it.
    #[test]
    fn document_changed_delta_deleted_handles_survive_the_wire() {
        let notification = HostNotification::DocumentChangedDelta {
            tab_id: 2,
            version: 9,
            added: vec![Handle::from(0x2A)],
            modified: vec![Handle::from(0x8A)],
            deleted: vec![Handle::from(0xDEAD), Handle::from(0xBEEF)],
            records: vec![],
            snapshot: Some(DocumentDeltaSnapshot {
                version: 9,
                generation: 1,
            }),
            full_refresh_required: false,
        };
        let decoded = assert_serde_roundtrip(notification);
        match decoded {
            HostNotification::DocumentChangedDelta { deleted, .. } => {
                // Handles no live entity answers for still arrive verbatim.
                assert_eq!(
                    deleted,
                    vec![Handle::from(0xDEAD), Handle::from(0xBEEF)],
                    "deleted handles must survive serialization untouched"
                );
                // The transparent u64 encoding pins the exact wire value.
                let bytes = bincode::serialize(&Handle::from(0xDEAD)).expect("handle bytes");
                assert_eq!(bytes, 0xDEAD_u64.to_le_bytes());
            }
            other => panic!("expected DocumentChangedDelta, got {other:?}"),
        }
    }

    /// API v27 pins the delta at discriminant 15 — the first tagged byte of a
    /// serialized `DocumentChangedDelta` is 15 (the notification serializes as
    /// a bincode `Vec<u8>` wrapper: a u64 LE length prefix, then the tag byte,
    /// then the field-wise bincode payload).
    #[test]
    fn document_changed_delta_tag_byte_is_fifteen() {
        let delta = HostNotification::DocumentChangedDelta {
            tab_id: 1,
            version: 2,
            added: vec![Handle::from(5)],
            modified: vec![],
            deleted: vec![],
            records: vec![],
            snapshot: None,
            full_refresh_required: false,
        };
        let bytes = bincode::serialize(&delta).expect("serialize delta");
        assert!(
            bytes.len() > 8,
            "the tagged payload is wrapped in a u64 length prefix"
        );
        assert_eq!(
            u64::from_le_bytes(bytes[..8].try_into().expect("length prefix")) as usize,
            bytes.len() - 8,
            "the wrapper length covers exactly the tagged payload"
        );
        assert_eq!(bytes[8], 15, "DocumentChangedDelta is discriminant 15");
    }

    /// API v27 may not disturb the legacy `DocumentChangedRegions` (v13)
    /// payload: pin its EXACT serialized byte sequence — a future serializer
    /// change shifts one of these bytes and fails here.
    #[test]
    fn document_changed_regions_bytes_stay_stable() {
        #[rustfmt::skip]
        const DOCUMENT_CHANGED_REGIONS_V13_BYTES: [u8; 70] = [
            // bincode wrapper: u64 LE length (62) of the tagged payload below.
            0x3e, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            // Tag 11 = DocumentChangedRegions.
            0x0b,
            // tab_id (u64 LE) = 3
            0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            // version (u64 LE) = 9
            0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            // entities: len 1, handle 0x2A.
            0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x2a, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            // records: len 1, (handle 0x8A, app name len 5, "CVIFC").
            0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x8a, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x43, 0x56, 0x49, 0x46, 0x43,
        ];
        let regions = HostNotification::DocumentChangedRegions {
            tab_id: 3,
            version: 9,
            entities: vec![Handle::from(0x2A)],
            records: vec![(Handle::from(0x8A), "CVIFC".to_owned())],
        };
        let bytes = bincode::serialize(&regions).expect("serialize regions");
        assert_eq!(
            bytes, DOCUMENT_CHANGED_REGIONS_V13_BYTES,
            "the legacy v13 Regions payload must stay byte-compatible"
        );
        // And the pinned bytes decode back to the exact same value.
        let decoded: HostNotification = bincode::deserialize(&bytes).expect("pinned bytes decode");
        assert_eq!(decoded, regions);
    }

    /// Exact-empty ("nothing relevant changed" — API v27) and
    /// full-refresh-required ("the lists cannot be trusted — resync") are
    /// DIFFERENT statements on the same wire shape: each round-trips to
    /// itself and never to the other.
    #[test]
    fn document_changed_delta_empty_exact_differs_from_full_refresh() {
        let exact_empty = HostNotification::DocumentChangedDelta {
            tab_id: 7,
            version: 12,
            added: vec![],
            modified: vec![],
            deleted: vec![],
            records: vec![],
            snapshot: Some(DocumentDeltaSnapshot {
                version: 12,
                generation: 1,
            }),
            full_refresh_required: false,
        };
        let full_refresh = HostNotification::DocumentChangedDelta {
            tab_id: 7,
            version: 12,
            added: vec![],
            modified: vec![],
            deleted: vec![],
            records: vec![],
            snapshot: Some(DocumentDeltaSnapshot {
                version: 12,
                generation: 1,
            }),
            full_refresh_required: true,
        };
        assert_ne!(exact_empty, full_refresh);

        let empty_bytes = bincode::serialize(&exact_empty).expect("serialize exact-empty");
        let refresh_bytes = bincode::serialize(&full_refresh).expect("serialize full-refresh");
        assert_ne!(empty_bytes, refresh_bytes, "the flag must change the wire");

        let decoded_empty: HostNotification =
            bincode::deserialize(&empty_bytes).expect("decode exact-empty");
        let decoded_refresh: HostNotification =
            bincode::deserialize(&refresh_bytes).expect("decode full-refresh");
        match (decoded_empty, decoded_refresh) {
            (
                HostNotification::DocumentChangedDelta {
                    full_refresh_required: empty_flag,
                    ..
                },
                HostNotification::DocumentChangedDelta {
                    full_refresh_required: refresh_flag,
                    ..
                },
            ) => {
                assert!(!empty_flag, "the exact-empty delta decodes with flag unset");
                assert!(refresh_flag, "the full-refresh delta decodes with flag set");
            }
            other => panic!("expected a delta pair, got {other:?}"),
        }
        // Each also survives a plain assertion-backed round-trip.
        assert_serde_roundtrip(exact_empty);
        assert_serde_roundtrip(full_refresh);
    }

    /// Decoder policy for truncated delta payloads: every proper byte-prefix
    /// of a serialized `DocumentChangedDelta` fails to deserialize — never a
    /// panic, never a cargo-culted wrong variant. (Unknown passthrough is for
    /// FORWARD tags only: tag 15 truncates, it does not degrade.)
    #[test]
    fn document_changed_delta_truncated_payloads_are_decode_errors() {
        let delta = HostNotification::DocumentChangedDelta {
            tab_id: 4,
            version: 33,
            added: vec![Handle::from(5), Handle::from(6)],
            modified: vec![Handle::from(7)],
            deleted: vec![Handle::from(0xDEAD)],
            records: vec![(Handle::from(7), "CVIFC".to_owned())],
            snapshot: Some(DocumentDeltaSnapshot {
                version: 33,
                generation: 2,
            }),
            full_refresh_required: false,
        };
        let bytes = bincode::serialize(&delta).expect("serialize delta");
        assert!(
            bincode::deserialize::<HostNotification>(&bytes).is_ok(),
            "the untruncated payload decodes"
        );
        for cut in 0..bytes.len() {
            assert!(
                bincode::deserialize::<HostNotification>(&bytes[..cut]).is_err(),
                "a payload truncated to {cut} of {} bytes must be a decode error",
                bytes.len()
            );
        }
    }

    /// API v52 (stage S09): the reference-pick slot sits at the tail of
    /// `InteractiveCommand`, and its default answers `Cancel` — the legacy
    /// pick default — so an older plugin keeps compiling and behaving.
    #[test]
    fn object_pick_ref_tail_default_declines() {
        struct Plain;
        impl InteractiveCommand for Plain {
            fn prompt(&self) -> String {
                String::new()
            }
            fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
                CommandStep::Cancel
            }
        }
        let mut command = Plain;
        let step = command.on_object_pick_ref(ObjectPickRef {
            handle: Handle::from(1),
            pt: [0.0; 3],
            kind: "alignment".to_owned(),
            element: None,
        });
        assert!(matches!(step, CommandStep::Cancel));
    }
}

#[cfg(all(test, feature = "host"))]
#[path = "host_tests.rs"]
mod host_tests;

#[cfg(test)]
mod notification_tab_tests {
    use super::HostNotification;

    #[test]
    fn the_layers_changed_notification_is_tag_twenty_two() {
        let notification = HostNotification::LayersChanged { tab_id: 5 };
        let bytes = bincode::serialize(&notification).expect("serialize");
        assert_eq!(bytes[8], 22);
        let back: HostNotification = bincode::deserialize(&bytes).expect("deserialize");
        assert_eq!((back.tab(), back), (Some(5), notification));
    }

    /// The notifications that concern one drawing name its tab; the ones
    /// that concern the application name none.
    /// The tab-activated notification is pinned at tag 18, after the entity
    /// activated one's 17, and round-trips with its tab.
    #[test]
    fn the_tab_activated_notification_is_tag_eighteen() {
        let notification = HostNotification::TabActivated { tab_id: 5 };
        let bytes = bincode::serialize(&notification).expect("serialize");
        // The frame is [u64 length][tag byte][fields].
        assert_eq!(bytes[8], 18);
        let back: HostNotification = bincode::deserialize(&bytes).expect("deserialize");
        assert!(matches!(back, HostNotification::TabActivated { tab_id: 5 }));
    }

    #[test]
    fn the_plot_waits_notification_is_tag_twenty_one() {
        let notification = HostNotification::PlotWaits { tab_id: 5 };
        let bytes = bincode::serialize(&notification).expect("serialize");
        assert_eq!(bytes[8], 21);
        let back: HostNotification = bincode::deserialize(&bytes).expect("deserialize");
        assert_eq!((back.tab(), back), (Some(5), notification));
    }

    /// The edit of a plugin's Properties row is pinned at tag 19 and
    /// round-trips with every field.
    #[test]
    fn the_selection_property_edit_notification_is_tag_nineteen() {
        use super::{Handle, PropertyValue};
        let notification = HostNotification::SelectionPropertyEdited {
            tab_id: 7,
            revision: 42,
            section_id: "marks".to_owned(),
            row_id: "height".to_owned(),
            targets: vec![Handle::new(0xA9), Handle::new(0xD3)],
            value: PropertyValue::Number(3.5),
        };
        let bytes = bincode::serialize(&notification).expect("serialize");
        assert_eq!(bytes[8], 19);
        let back: HostNotification = bincode::deserialize(&bytes).expect("deserialize");
        assert_eq!(back, notification);
        assert_eq!(back.tab(), Some(7));
    }

    #[test]
    fn a_notification_names_the_tab_of_its_drawing() {
        let activated = HostNotification::EntityActivated {
            tab_id: 7,
            handle: crate::host::Handle::from(0x2A),
            kind: "cogo_point".to_owned(),
        };
        assert_eq!(activated.tab(), Some(7));
        assert_eq!(HostNotification::DocumentOpened { tab_id: 3 }.tab(), Some(3));
        assert_eq!(HostNotification::DocumentTabClosed { tab_id: 3 }.tab(), Some(3));
        assert_eq!(HostNotification::TabActivated { tab_id: 5 }.tab(), Some(5));
        assert_eq!(HostNotification::Cancel.tab(), None);
        assert_eq!(HostNotification::InputLine { line: "LINE".to_owned() }.tab(), None);
    }
}
