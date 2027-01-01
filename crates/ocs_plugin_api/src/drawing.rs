//! The drawing's objects, layers and records in types of the plugin contract
//! itself (API v90, #5337): the ops `drawing.read@1`, `drawing.layers@1`,
//! `drawing.write@1` and, from v91 on, `drawing.records@1`.
//!
//! The codec's own types (`document::EntityType` and what it holds) change
//! with the file format, and a plugin that exchanges them has to be rebuilt
//! each time (`version_info::wire_schema`). The types here do not: they travel
//! as JSON text in the op frames, the host translates them to and from the
//! codec, and an op id carries its version. Within `@1` only additions are
//! made: a new optional field, a new [`Shape`] kind (an older plugin reads it
//! as [`Shape::Unknown`]). Anything else is a new op id beside this one.
//!
//! Points are world coordinates and angles are degrees, whatever the file
//! stores. A plugin that uses these and no codec type can say so with
//! [`BuiltinPlugin::codec_free`](crate::host::BuiltinPlugin::codec_free) and
//! then keeps loading when the codec types change.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::host::HostApi;
use crate::ops::{
    MAX_OP_ITEMS, MAX_OP_REQUEST_BYTES, MAX_WRITE_ITEMS, MAX_WRITE_REQUEST_BYTES, OP_CATALOG,
    OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode, ReadGrant,
};

/// Reads objects as [`DrawingObject`]s. Each item is a [`DrawingQuery`] with
/// the caller's `grant_id`; the answer is a [`DrawingPage`].
pub const OP_DRAWING_READ: &str = "drawing.read@1";

/// Reads the layers. Each item is `{"after"?: name, "grant_id"}`; the answer
/// is `{"rev", "layers": [LayerDef], "next": name or null}`, by name.
pub const OP_DRAWING_LAYERS: &str = "drawing.layers@1";

/// Reads XRecords (API v91). Each item is a [`RecordQuery`] with the caller's
/// `grant_id`; the answer is a [`RecordPage`].
pub const OP_DRAWING_RECORDS: &str = "drawing.records@1";

/// Reads the last edits that moved, turned, scaled, mirrored or copied whole
/// objects (API v104, #5967), so a plugin can move coordinates it keeps on
/// them along. Each item is `{"after": version, "from"?: n}`: `after` is the
/// version of the last document change the plugin has dealt with, and `from`
/// the `next` of the answer before. The answer is `{"version", "complete",
/// "edits", "next": n or null}`, the edits oldest first. An edit is
/// `{"version", "operation", "matrix", "handles"}`, or with `"copies"` (pairs
/// of an object and the copy made of it) in place of `handles`; a large one is
/// spread over several, with the same version. `operation` is `move`,
/// `rotate`, `scale`, `mirror`, `transform`, or `history`: an undo or redo,
/// which put stored data back with its objects, so nothing before it still
/// counts. The matrix has its four rows one after the other and takes a point
/// as a column. `complete` is false when edits after `after` are no longer
/// kept, as after another drawing was opened. No read grant is needed.
pub const OP_DRAWING_EDITS: &str = "drawing.edits@1";

/// Tells the host that the plugin is done with what the document change of
/// `version` asked of it (API v104, #5940), above all with its graphics. One
/// item, `{"version": n}`; the answer is `{"version": n}`, the last it said.
/// An automation client waits for it with `plugin_wait`. With
/// `"before_save": true` in the item (API v107, #6026) a save of this drawing
/// waits for the plugin from then on, until it has said this for the last
/// change; `false` ends that. `"before_plot"` (API v110) does the same for a
/// plot, an export or a preview of the drawing.
pub const OP_DRAWING_DRAWN: &str = "drawing.drawn@1";

/// Says something of objects for as long as the drawing is open (API v112).
/// Nothing of it is saved, so a plugin says it again after `DocumentOpened`.
///
/// Each item is `{"clear"?: bool, "raised"?: [[handle, distance], ...],
/// "halo_layers"?: [name, ...], "model_hidden_layers"?: [name, ...]}`.
/// `raised` names objects the plugin raised only to show them at their true
/// height in 3D, and how far along Z: HATCH, GRADIENT and BOUNDARY take them as
/// if they still lay where they were drawn. It is said once they are there, and
/// counts for as long as they keep that height; the distance 0 takes it back.
/// `halo_layers` (API v113) names the layers whose texts get a halo in the
/// background's colour, on screen and on paper, so that they read over a photo;
/// each list takes the place of the plugin's list before it.
/// `model_hidden_layers` (API v121) names the layers that are not shown, picked
/// or snapped to on the Model tab, while sheets, their viewports and every plot
/// show them; its lists replace one another in the same way.
/// `clear` first forgets all the plugin said of this drawing. An applied item
/// answers `{"unknown": [handles the drawing has no object for]}`.
pub const OP_DRAWING_MARKS: &str = "drawing.marks@1";

/// Changes the drawing. Each item is a [`DrawingChange`]; the request is
/// applied whole or not at all, in order, as one undo step. The plugin's
/// declarations list the capability [`CAP_DRAWING_WRITE`]. An applied item
/// answers `{"handle": text or null}`.
pub const OP_DRAWING_WRITE: &str = "drawing.write@1";

/// The capability `drawing.write@1` asks for.
pub const CAP_DRAWING_WRITE: &str = "drawing.write@1";

/// Most vertices an answer or a new object carries at once; the rest is read
/// with [`DrawingQuery::points_from`] and written with
/// [`DrawingChange::AppendPoints`], `AppendLoops` or `AppendMesh`.
/// [`read_drawing`] and [`write_drawing`] do both by themselves.
pub const MAX_POINTS_AT_ONCE: usize = 500;

/// The same for a mesh, its vertices and faces counted together.
pub const MAX_MESH_AT_ONCE: usize = 800;

/// A colour: an index of the colour table, `[r, g, b]`, `"bylayer"` or
/// `"byblock"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ObjectColor {
    Index(u8),
    Rgb([u8; 3]),
    Named(Inherited),
}

/// A lineweight: millimetres, `"bylayer"`, `"byblock"` or `"default"`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ObjectLineweight {
    Mm(f64),
    Named(Inherited),
}

/// A transparency: 0 to 90 percent, `"bylayer"` or `"byblock"`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ObjectTransparency {
    Percent(f64),
    Named(Inherited),
}

/// Where a property's value comes from when the object names none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Inherited {
    ByLayer,
    ByBlock,
    /// Lineweights only.
    Default,
}

/// One object of the drawing.
///
/// A read fills everything the object has. On a write a field left out keeps
/// its value (a new object: layer `0`, ByLayer, the current space), and a
/// `shape` that is given replaces the geometry whole.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DrawingObject {
    /// Hexadecimal handle. Given on an update, not on a create.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    /// `Model` or a layout's name; for an object of a block definition
    /// `block:` and the block's name (read only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ObjectColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linetype: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linetype_scale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lineweight: Option<ObjectLineweight>,
    /// API v91.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transparency: Option<ObjectTransparency>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<Shape>,
    /// The object's extended data by application. A read answers the
    /// applications the query names; a write replaces the ones given, and an
    /// empty list takes the application's data away.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub xdata: BTreeMap<String, Vec<DataValue>>,
    /// Records of the object's own dictionary to write together with it (API
    /// v93), each over the one of its name; the others stay. Their `owner` is
    /// left out. Write only: [`RecordQuery::owner`] reads them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<DataRecord>,
    /// Read only: the vertices the object has in all (of a mesh its vertices
    /// and faces), when the answer carries a part of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points_total: Option<u32>,
}

/// An object's geometry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shape {
    Point {
        at: [f64; 3],
    },
    Line {
        start: [f64; 3],
        end: [f64; 3],
    },
    Circle {
        center: [f64; 3],
        radius: f64,
        #[serde(default = "up", skip_serializing_if = "is_up")]
        normal: [f64; 3],
    },
    /// Counter-clockwise from `start_deg` to `end_deg` about `normal`.
    Arc {
        center: [f64; 3],
        radius: f64,
        start_deg: f64,
        end_deg: f64,
        #[serde(default = "up", skip_serializing_if = "is_up")]
        normal: [f64; 3],
    },
    /// `major` is the half axis as a vector, `ratio` minor to major.
    /// The parameters are those of the ellipse; 0 to 360 is a whole one.
    Ellipse {
        center: [f64; 3],
        major: [f64; 3],
        ratio: f64,
        #[serde(default)]
        start_deg: f64,
        #[serde(default = "full_turn")]
        end_deg: f64,
        #[serde(default = "up", skip_serializing_if = "is_up")]
        normal: [f64; 3],
    },
    /// Lines and arcs in one plane. A vertex is `[x, y, bulge, start width,
    /// end width]`; a write may leave out the numbers after `y`. With a
    /// `normal` other than up, `x`, `y` and `elevation` are in the plane's
    /// own axes.
    Polyline {
        #[serde(deserialize_with = "vertices")]
        vertices: Vec<[f64; 5]>,
        #[serde(default)]
        closed: bool,
        #[serde(default)]
        elevation: f64,
        #[serde(default = "up", skip_serializing_if = "is_up")]
        normal: [f64; 3],
    },
    #[serde(rename = "polyline3d")]
    Polyline3D {
        points: Vec<[f64; 3]>,
        #[serde(default)]
        closed: bool,
    },
    /// By control points and `knots`, or by `fit_points` alone.
    Spline {
        degree: u32,
        #[serde(default)]
        control_points: Vec<[f64; 3]>,
        #[serde(default)]
        knots: Vec<f64>,
        /// Empty, or one per control point.
        #[serde(default)]
        weights: Vec<f64>,
        #[serde(default)]
        fit_points: Vec<[f64; 3]>,
        #[serde(default)]
        closed: bool,
    },
    /// One line of text. `anchor` names what of the text stands on `at`:
    /// `baseline`, `bottom`, `middle` or `top`, then `_left`, `_center` or
    /// `_right`; or `center` for the middle of its letters. `aligned` and
    /// `fit` run from `at` to `to`.
    Text {
        at: [f64; 3],
        value: String,
        height: f64,
        #[serde(default)]
        rotation_deg: f64,
        #[serde(default = "standard")]
        style: String,
        #[serde(default = "baseline_left")]
        anchor: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<[f64; 3]>,
        #[serde(default = "one")]
        width_factor: f64,
        #[serde(default = "up", skip_serializing_if = "is_up")]
        normal: [f64; 3],
    },
    /// Paragraph text with its format codes. `anchor` is `top`, `middle` or
    /// `bottom`, then `_left`, `_center` or `_right`; `width` 0 does not wrap.
    Mtext {
        at: [f64; 3],
        value: String,
        height: f64,
        #[serde(default)]
        width: f64,
        #[serde(default)]
        rotation_deg: f64,
        #[serde(default = "standard")]
        style: String,
        #[serde(default = "top_left")]
        anchor: String,
        /// The filled background (API v91). Left out of a read: there is
        /// none. Left out of an update: it stays as it is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mask: Option<TextMask>,
    },
    /// A block reference. A new one gets the attributes its block defines,
    /// with the values given by tag. An update changes the values given and
    /// carries the attributes along; it can't name another block.
    BlockRef {
        block: String,
        at: [f64; 3],
        #[serde(default = "unscaled")]
        scale: [f64; 3],
        #[serde(default)]
        rotation_deg: f64,
        #[serde(default = "up", skip_serializing_if = "is_up")]
        normal: [f64; 3],
        #[serde(default)]
        attributes: Vec<BlockAttribute>,
    },
    /// A filled area (API v91). A loop is closed by itself and its vertices
    /// are `[x, y, bulge]`, the bulge optional on a write; a loop inside
    /// another is an island. `pattern` is `SOLID` or a pattern's name. On a
    /// write without `lines` the host fills in the lines of the pattern it
    /// knows by that name; `lines` give a pattern of one's own, at scale 1 and
    /// angle 0. Coordinates are in the plane's own axes, as a polyline's.
    ///
    /// A hatch bounded by an ellipse or a spline is read as `other`, and a
    /// gradient as `SOLID`; an update keeps the gradient.
    Hatch {
        #[serde(deserialize_with = "loops")]
        loops: Vec<Vec<[f64; 3]>>,
        #[serde(default = "solid")]
        pattern: String,
        #[serde(default)]
        lines: Vec<PatternLine>,
        #[serde(default = "one")]
        scale: f64,
        #[serde(default)]
        angle_deg: f64,
        #[serde(default)]
        elevation: f64,
        #[serde(default = "up", skip_serializing_if = "is_up")]
        normal: [f64; 3],
    },
    /// Vertices and the faces between them, each three or more indices from 0
    /// (API v91). An old polyface mesh is read as one too; its geometry can't
    /// be written.
    Mesh {
        vertices: Vec<[f64; 3]>,
        faces: Vec<Vec<u32>>,
    },
    /// Three or four corners in space, in order round the face (API v91).
    /// `hidden_edges` is empty or says of each edge, from a corner to the
    /// next, whether it is left out.
    Face3d {
        corners: Vec<[f64; 3]>,
        #[serde(default)]
        hidden_edges: Vec<bool>,
    },
    /// A filled 2D triangle or quadrilateral, its three or four corners in
    /// order round it and in one plane (API v91).
    Solid {
        corners: Vec<[f64; 3]>,
        #[serde(default = "up", skip_serializing_if = "is_up")]
        normal: [f64; 3],
    },
    /// A picture (API v91): its lower left corner, and its lower and left
    /// edge as vectors. `size_px` is read from the file, and ignored on a
    /// write. The file is given on a create; an update can't change it.
    Image {
        file: String,
        at: [f64; 3],
        u: [f64; 3],
        v: [f64; 3],
        #[serde(default)]
        size_px: [f64; 2],
        /// 0 to 100.
        #[serde(default)]
        fade: u8,
        /// Whether the picture's own transparent pixels are left out.
        #[serde(default)]
        transparent: bool,
    },
    /// A layout's view of the model (API v91), as `width` by `height` of paper
    /// round `center`. It looks along `direction` (from the target to the eye)
    /// at `target`, moved by `view_center` in the view's own axes; `view_height`
    /// is what `height` shows of the model. A new one names its layout in
    /// `space`.
    Viewport {
        center: [f64; 3],
        width: f64,
        height: f64,
        target: [f64; 3],
        #[serde(default)]
        view_center: [f64; 2],
        view_height: f64,
        #[serde(default)]
        twist_deg: f64,
        #[serde(default = "up", skip_serializing_if = "is_up")]
        direction: [f64; 3],
        #[serde(default)]
        locked: bool,
        #[serde(default = "yes")]
        on: bool,
    },
    /// An object this version gives no geometry for: its kind by its DXF
    /// name, such as `DIMENSION`. Its properties and extended data can
    /// be read and written, and it can be erased.
    Other {
        #[serde(rename = "type")]
        type_name: String,
    },
    /// A kind a newer host added.
    #[serde(other)]
    Unknown,
}

/// One attribute of a block reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockAttribute {
    pub tag: String,
    pub value: String,
}

/// The filled background of a paragraph text. `color` left out is the
/// drawing's own background, and `scale` its height over the text's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextMask {
    #[serde(default = "yes")]
    pub on: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ObjectColor>,
    #[serde(default = "mask_scale")]
    pub scale: f64,
}

/// One family of parallel lines of a hatch pattern: a line through `base`,
/// repeated by `offset`. `dashes` are lengths drawn (above zero), left out
/// (below zero) and dots (zero); empty is a whole line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PatternLine {
    #[serde(default)]
    pub angle_deg: f64,
    #[serde(default)]
    pub base: [f64; 2],
    pub offset: [f64; 2],
    #[serde(default)]
    pub dashes: Vec<f64>,
}

/// An XRecord: typed values under a name, in a dictionary of the drawing.
/// It draws nothing and is saved with the drawing (API v91).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DataRecord {
    /// The handle of the object whose own (extension) dictionary holds the
    /// record; left out, the drawing's (API v93).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// The dictionaries from the drawing's root, or the owner's dictionary, to
    /// the record's own, such as `["MY_APP"]`. A write makes the ones that are
    /// missing, the owner's too.
    pub path: Vec<String>,
    pub name: String,
    pub entries: Vec<RecordEntry>,
    /// Read only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    /// Read only: the entries the record has in all, when the answer carries
    /// a part of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entries_total: Option<u32>,
}

/// One value of a record with its group code, such as
/// `{"code": 1, "type": "text", "value": "a"}`. The code says what kind of
/// value a drawing file stores: 1 to 9 and 300 to 309 text, 10 to 37 a point,
/// 38 to 59 and 140 to 149 a real, 60 to 79 and 170 to 179 `int16`, 90 to 99
/// `int32`, 160 to 169 `int64`, 280 to 289 `byte`, 290 to 299 `bool`, 310 to
/// 319 `bytes`, 330 to 369 a handle. A write whose value is of another kind
/// is refused. 5 and 105 are not free.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordEntry {
    pub code: i32,
    #[serde(flatten)]
    pub value: RecordValue,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum RecordValue {
    Text(String),
    Real(f64),
    Int16(i16),
    Int32(i32),
    Int64(i64),
    Byte(u8),
    Bool(bool),
    /// Hexadecimal.
    Handle(String),
    Point([f64; 3]),
    /// At most 255 in one entry; longer data goes in several.
    Bytes(Vec<u8>),
}

/// Which records to read (API v91).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordQuery {
    /// Another open drawing, by the id of its tab; without one, the drawing
    /// the plugin is called on (API v101).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab_id: Option<u64>,
    /// As [`DataRecord::owner`] (API v93).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// The dictionary, as [`DataRecord::path`]. One the drawing lacks has no
    /// records.
    pub path: Vec<String>,
    /// These records only; the ones the drawing lacks are left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub names: Option<Vec<String>>,
    /// Answer the names and handles alone.
    pub list_only: bool,
    /// The page after this name: the `next` of the page before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// The first entry to answer, for a record with more than one answer
    /// carries.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entries_from: Option<u32>,
}

/// One page of records, by name.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordPage {
    /// The drawing's revision.
    pub rev: u64,
    pub records: Vec<DataRecord>,
    /// The dictionaries in this one, on the first page.
    pub dictionaries: Vec<String>,
    /// What to give as `after` for the next page; `None` after the last.
    pub next: Option<String>,
}

/// One value of extended data, such as `{"type": "real", "value": 3.5}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum DataValue {
    Text(String),
    /// `{` or `}`.
    Control(String),
    Layer(String),
    Bytes(Vec<u8>),
    /// Hexadecimal.
    Handle(String),
    Point([f64; 3]),
    /// A point that moves, scales and turns with the object.
    Position([f64; 3]),
    /// A vector that scales and turns with the object.
    Displacement([f64; 3]),
    /// A direction that turns with the object.
    Direction([f64; 3]),
    Real(f64),
    /// Scales with the object.
    Distance(f64),
    /// Scales with the object.
    Scale(f64),
    Int16(i16),
    Int32(i32),
}

/// A layer. On a write a field left out keeps its value, and a layer the
/// drawing lacks is made.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayerDef {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ObjectColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linetype: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lineweight: Option<ObjectLineweight>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub off: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frozen: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plottable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Which objects to read; every filter given has to match.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DrawingQuery {
    /// These objects only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handles: Option<Vec<String>>,
    /// Shape kinds, such as `line`; for `other` the DXF name.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<String>,
    /// A layer name; `*` and `?` stand for any letters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    /// `Model`, a layout's name, or `block:` and a block's name. Left out:
    /// model space and every layout.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
    /// Objects whose extent meets `[min x, min y, max x, max y]`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[f64; 4]>,
    /// Objects with extended data of this application.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub xdata_app: Option<String>,
    /// The applications whose data the answer carries; `*` for all.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub xdata: Vec<String>,
    /// The page after this handle: the `next` of the page before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// Most objects of the page; a page also ends when its answer is full.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// The first vertex to answer, for an object with more than one answer
    /// carries.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points_from: Option<u32>,
}

/// One page of objects, in the order of their handles.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DrawingPage {
    /// The drawing's revision.
    pub rev: u64,
    pub objects: Vec<DrawingObject>,
    /// What to give as `after` for the next page; `None` after the last.
    pub next: Option<String>,
}

/// One change of `drawing.write@1`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrawingChange {
    Create(DrawingObject),
    Update(DrawingObject),
    /// More vertices at the end of a polyline (two to five numbers each) or
    /// a 3D polyline (three each).
    AppendPoints { handle: String, points: Vec<Vec<f64>> },
    /// More of a hatch (API v91): the first loop goes on with the hatch's
    /// last one, and is empty when that one is whole; the others are new.
    AppendLoops {
        handle: String,
        #[serde(deserialize_with = "loops")]
        loops: Vec<Vec<[f64; 3]>>,
    },
    /// More vertices and faces of a mesh (API v91); a face counts all the
    /// vertices of the mesh, those given here too.
    AppendMesh { handle: String, vertices: Vec<[f64; 3]>, faces: Vec<Vec<u32>> },
    /// Writes a record, over the one of its name (API v91).
    Record(DataRecord),
    /// More entries at the end of a record (API v91).
    AppendRecord(DataRecord),
    /// Takes a record away (API v91); `owner` as [`DataRecord::owner`].
    EraseRecord {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        owner: Option<String>,
        path: Vec<String>,
        name: String,
    },
    /// The object with this handle.
    Erase(String),
    Layer(LayerDef),
}

fn up() -> [f64; 3] {
    [0.0, 0.0, 1.0]
}
fn is_up(normal: &[f64; 3]) -> bool {
    *normal == up()
}
fn unscaled() -> [f64; 3] {
    [1.0; 3]
}
fn full_turn() -> f64 {
    360.0
}
fn one() -> f64 {
    1.0
}
fn yes() -> bool {
    true
}
fn mask_scale() -> f64 {
    1.5
}
fn solid() -> String {
    "SOLID".to_owned()
}
fn standard() -> String {
    "Standard".to_owned()
}
fn baseline_left() -> String {
    "baseline_left".to_owned()
}
fn top_left() -> String {
    "top_left".to_owned()
}

fn vertices<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<[f64; 5]>, D::Error> {
    Vec::<Vec<f64>>::deserialize(from)?
        .iter()
        .map(|numbers| {
            vertex(numbers).ok_or_else(|| {
                serde::de::Error::custom("a vertex is [x, y, bulge, start width, end width]")
            })
        })
        .collect()
}

fn loops<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<Vec<[f64; 3]>>, D::Error> {
    let vertex = |numbers: &Vec<f64>| match numbers[..] {
        [x, y] => Ok([x, y, 0.0]),
        [x, y, bulge] => Ok([x, y, bulge]),
        _ => Err(serde::de::Error::custom("a loop's vertex is [x, y, bulge]")),
    };
    Vec::<Vec<Vec<f64>>>::deserialize(from)?.iter().map(|l| l.iter().map(vertex).collect()).collect()
}

/// A polyline vertex from two to five numbers.
pub fn vertex(numbers: &[f64]) -> Option<[f64; 5]> {
    let mut vertex = [0.0; 5];
    (2..=5).contains(&numbers.len()).then(|| {
        vertex[..numbers.len()].copy_from_slice(numbers);
        vertex
    })
}

impl Shape {
    /// The kind as queries and answers name it.
    pub fn kind(&self) -> &str {
        match self {
            Shape::Point { .. } => "point",
            Shape::Line { .. } => "line",
            Shape::Circle { .. } => "circle",
            Shape::Arc { .. } => "arc",
            Shape::Ellipse { .. } => "ellipse",
            Shape::Polyline { .. } => "polyline",
            Shape::Polyline3D { .. } => "polyline3d",
            Shape::Spline { .. } => "spline",
            Shape::Text { .. } => "text",
            Shape::Mtext { .. } => "mtext",
            Shape::BlockRef { .. } => "block_ref",
            Shape::Hatch { .. } => "hatch",
            Shape::Mesh { .. } => "mesh",
            Shape::Face3d { .. } => "face3d",
            Shape::Solid { .. } => "solid",
            Shape::Image { .. } => "image",
            Shape::Viewport { .. } => "viewport",
            Shape::Other { type_name } => type_name,
            Shape::Unknown => "unknown",
        }
    }

    /// The vertices of a polyline, a 3D polyline or a hatch, and the vertices
    /// and faces of a mesh.
    pub fn point_count(&self) -> Option<usize> {
        match self {
            Shape::Polyline { vertices, .. } => Some(vertices.len()),
            Shape::Polyline3D { points, .. } => Some(points.len()),
            Shape::Hatch { loops, .. } => Some(loops.iter().map(Vec::len).sum()),
            Shape::Mesh { vertices, faces } => Some(vertices.len() + faces.len()),
            _ => None,
        }
    }

    /// How much of [`Self::point_count`] goes in one answer or request.
    pub fn points_at_once(&self) -> usize {
        match self {
            Shape::Mesh { .. } => MAX_MESH_AT_ONCE,
            _ => MAX_POINTS_AT_ONCE,
        }
    }

    /// Keeps what [`Self::point_count`] counts from `from` on, `count` of it.
    /// The first loop left of a hatch then goes on with the loop before it,
    /// as in [`DrawingChange::AppendLoops`].
    pub fn keep_points(&mut self, from: usize, count: usize) {
        fn keep<T>(list: &mut Vec<T>, from: usize, count: usize) {
            list.truncate(from.saturating_add(count));
            list.drain(..from.min(list.len()));
        }
        match self {
            Shape::Polyline { vertices, .. } => keep(vertices, from, count),
            Shape::Polyline3D { points, .. } => keep(points, from, count),
            Shape::Mesh { vertices, faces } => {
                let first = from.saturating_sub(vertices.len());
                let left = count.saturating_sub(vertices.len().saturating_sub(from));
                keep(faces, first, left);
                keep(vertices, from, count);
            }
            Shape::Hatch { loops, .. } => {
                let (mut skip, mut left) = (from, count);
                let mut kept: Vec<Vec<[f64; 3]>> = Vec::new();
                for mut one in std::mem::take(loops) {
                    if skip >= one.len() {
                        skip -= one.len();
                        continue;
                    }
                    if left == 0 {
                        break;
                    }
                    if kept.is_empty() && from > 0 && skip == 0 {
                        // A new loop: the one before it is whole.
                        kept.push(Vec::new());
                    }
                    keep(&mut one, skip, left);
                    (skip, left) = (0, left - one.len());
                    kept.push(one);
                }
                *loops = kept;
            }
            _ => {}
        }
    }

    /// Keeps what goes in one request and gives the rest as changes to the
    /// object `handle`. A mesh's vertices may come in another order for it.
    pub fn split(&mut self, handle: &str) -> Result<Vec<DrawingChange>, String> {
        let handle = || handle.to_owned();
        let at_once = self.points_at_once();
        if self.point_count().is_none_or(|count| count <= at_once) {
            return Ok(Vec::new());
        }
        Ok(match self {
            Shape::Polyline { vertices, .. } => {
                let rest: Vec<Vec<f64>> = vertices.split_off(at_once).iter().map(|v| v.to_vec()).collect();
                rest.chunks(at_once)
                    .map(|points| DrawingChange::AppendPoints { handle: handle(), points: points.to_vec() })
                    .collect()
            }
            Shape::Polyline3D { points, .. } => {
                let rest: Vec<Vec<f64>> = points.split_off(at_once).iter().map(|p| p.to_vec()).collect();
                rest.chunks(at_once)
                    .map(|points| DrawingChange::AppendPoints { handle: handle(), points: points.to_vec() })
                    .collect()
            }
            Shape::Hatch { loops, .. } => {
                let mut parts = split_loops(std::mem::take(loops), at_once).into_iter();
                *loops = parts.next().unwrap_or_default();
                parts.map(|loops| DrawingChange::AppendLoops { handle: handle(), loops }).collect()
            }
            Shape::Mesh { vertices, faces } => {
                let mut parts = split_mesh(vertices, faces, at_once)?.into_iter();
                (*vertices, *faces) = parts.next().unwrap_or_default();
                parts
                    .map(|(vertices, faces)| DrawingChange::AppendMesh { handle: handle(), vertices, faces })
                    .collect()
            }
            _ => Vec::new(),
        })
    }

    fn append(&mut self, more: Shape) {
        match (self, more) {
            (Shape::Polyline { vertices, .. }, Shape::Polyline { vertices: more, .. }) => {
                vertices.extend(more)
            }
            (Shape::Polyline3D { points, .. }, Shape::Polyline3D { points: more, .. }) => {
                points.extend(more)
            }
            (Shape::Hatch { loops, .. }, Shape::Hatch { loops: more, .. }) => append_loops(loops, more),
            (Shape::Mesh { vertices, faces }, Shape::Mesh { vertices: more, faces: more_faces }) => {
                vertices.extend(more);
                faces.extend(more_faces);
            }
            _ => {}
        }
    }
}

/// Puts `more` after `loops` as [`DrawingChange::AppendLoops`] says.
fn append_loops(loops: &mut Vec<Vec<[f64; 3]>>, more: Vec<Vec<[f64; 3]>>) {
    let mut more = more.into_iter();
    if let (Some(last), Some(rest)) = (loops.last_mut(), more.next()) {
        last.extend(rest);
    }
    loops.extend(more);
}

/// Loops in parts of `at_once` vertices, the first of every part but the first
/// going on with the last of the part before. A loop is cut after three
/// vertices or more, so that each part leaves a hatch that can be drawn.
fn split_loops(loops: Vec<Vec<[f64; 3]>>, at_once: usize) -> Vec<Vec<Vec<[f64; 3]>>> {
    let mut parts: Vec<Vec<Vec<[f64; 3]>>> = vec![Vec::new()];
    let mut used = 0;
    for mut one in loops {
        if one.len() > at_once - used && at_once - used < 3 {
            parts.push(vec![Vec::new()]);
            used = 0;
        }
        loop {
            let rest = one.split_off(one.len().min(at_once - used));
            used += one.len();
            parts.last_mut().expect("one part at least").push(one);
            if rest.is_empty() {
                break;
            }
            parts.push(Vec::new());
            (one, used) = (rest, 0);
        }
    }
    parts
}

/// The vertices and faces of a part of a mesh.
type MeshPart = (Vec<[f64; 3]>, Vec<Vec<u32>>);

/// A mesh in parts of `at_once` vertices and faces. Each part brings the
/// vertices its faces need, so the mesh is whole after every one.
fn split_mesh(vertices: &[[f64; 3]], faces: &[Vec<u32>], at_once: usize) -> Result<Vec<MeshPart>, String> {
    let mut place: Vec<Option<u32>> = vec![None; vertices.len()];
    let mut count = 0u32;
    let mut parts: Vec<MeshPart> = vec![Default::default()];
    let room = |parts: &mut Vec<MeshPart>, need: usize| {
        let (vertices, faces) = parts.last().expect("one part at least");
        if vertices.len() + faces.len() + need > at_once && !vertices.is_empty() {
            parts.push(Default::default());
        }
    };
    for face in faces {
        room(&mut parts, face.len() + 1);
        let part = parts.last_mut().expect("one part at least");
        let mut own = Vec::with_capacity(face.len());
        for index in face {
            let at = *index as usize;
            let vertex = vertices.get(at).ok_or_else(|| format!("a face names vertex {index}, and there are {}", vertices.len()))?;
            own.push(*place[at].get_or_insert_with(|| {
                part.0.push(*vertex);
                count += 1;
                count - 1
            }));
        }
        part.1.push(own);
    }
    for (vertex, _) in vertices.iter().zip(&place).filter(|(_, place)| place.is_none()) {
        room(&mut parts, 1);
        parts.last_mut().expect("one part at least").0.push(*vertex);
    }
    Ok(parts)
}

/// Reads one page of objects, whole: the vertices of a long polyline, hatch
/// or mesh are fetched to the end. `grant` is the plugin's read grant for the drawing,
/// acquired here when there is none.
pub fn read_drawing(
    host: &mut dyn HostApi,
    grant: &mut Option<ReadGrant>,
    query: &DrawingQuery,
) -> Result<DrawingPage, String> {
    let mut page = read_page(host, grant, query)?;
    for object in &mut page.objects {
        let Some(total) = object.points_total.take() else {
            continue;
        };
        let changed = || "the drawing changed while a long object was read".to_owned();
        while let Some(have) =
            object.shape.as_ref().and_then(Shape::point_count).filter(|have| *have < total as usize)
        {
            let rest = read_page(
                host,
                grant,
                &DrawingQuery {
                    handles: object.handle.clone().map(|handle| vec![handle]),
                    space: object.space.clone(),
                    points_from: Some(have as u32),
                    ..DrawingQuery::default()
                },
            )?;
            let more = rest.objects.into_iter().next().and_then(|object| object.shape);
            if rest.rev != page.rev {
                return Err(changed());
            }
            match (more, &mut object.shape) {
                (Some(more), Some(shape)) if more.point_count().is_some_and(|n| n > 0) => {
                    shape.append(more)
                }
                _ => return Err(changed()),
            }
        }
    }
    Ok(page)
}

fn read_page(
    host: &mut dyn HostApi,
    grant: &mut Option<ReadGrant>,
    query: &DrawingQuery,
) -> Result<DrawingPage, String> {
    ask(host, grant, OP_DRAWING_READ, query)
}

fn ask<T: serde::de::DeserializeOwned>(
    host: &mut dyn HostApi,
    grant: &mut Option<ReadGrant>,
    op_id: &str,
    query: &impl Serialize,
) -> Result<T, String> {
    let args = serde_json::to_string(query).map_err(|e| e.to_string())?;
    let answer = host.read_with_grant(grant, &OpRequest::new(1, op_id, 1, args))?;
    match answer.results.first().map(|result| &result.outcome) {
        Some(OpItemOutcome::Applied { summary_json }) => {
            serde_json::from_str(summary_json).map_err(|e| format!("the host's answer: {e}"))
        }
        _ => Err(refusal_text(&answer)),
    }
}

/// Reads the records a query names, to the end: every page, and a record with
/// more entries than one answer carries whole (API v91). `grant` as for
/// [`read_drawing`].
pub fn read_records(
    host: &mut dyn HostApi,
    grant: &mut Option<ReadGrant>,
    query: &RecordQuery,
) -> Result<RecordPage, String> {
    let changed = || "the drawing changed while its records were read".to_owned();
    let mut whole: Option<RecordPage> = None;
    let mut query = query.clone();
    loop {
        let mut page: RecordPage = ask(host, grant, OP_DRAWING_RECORDS, &query)?;
        let rev = whole.as_ref().map_or(page.rev, |whole| whole.rev);
        if page.rev != rev {
            return Err(changed());
        }
        for record in &mut page.records {
            while record.entries_total.is_some_and(|total| record.entries.len() < total as usize) {
                let rest = RecordQuery {
                    tab_id: query.tab_id,
                    owner: query.owner.clone(),
                    path: query.path.clone(),
                    names: Some(vec![record.name.clone()]),
                    entries_from: Some(record.entries.len() as u32),
                    ..RecordQuery::default()
                };
                let rest: RecordPage = ask(host, grant, OP_DRAWING_RECORDS, &rest)?;
                let more = rest.records.into_iter().next();
                let more = more.filter(|more| rest.rev == rev && !more.entries.is_empty());
                record.entries.extend(more.ok_or_else(changed)?.entries);
            }
            record.entries_total = None;
        }
        query.after = page.next.take();
        match &mut whole {
            Some(whole) => whole.records.append(&mut page.records),
            None => whole = Some(page),
        }
        if query.after.is_none() {
            return Ok(whole.unwrap_or_default());
        }
    }
}

/// Applies `changes` in order as one undo step named `label` and answers the
/// handle of each: of the object, the layer or the record.
///
/// What one item does not hold (500 vertices of one object, 64 KiB of one
/// record) goes in several, and what one request does not hold (as many items
/// and bytes as the host's catalog lists) in several requests, inside one undo
/// group. Each request is applied whole or not at all; when a later one is
/// refused, the ones before it stay and the error says so. One UNDO takes them
/// back.
pub fn write_drawing(
    host: &mut dyn HostApi,
    label: &str,
    changes: Vec<DrawingChange>,
) -> Result<Vec<Option<String>>, String> {
    let batches = batches(changes, &mut || write_caps(host))?;
    let grouped = batches.len() > 1;
    if grouped {
        host.begin_undo_group(label);
    }
    let mut handles = Vec::new();
    let run = || -> Result<(), String> {
        for (number, batch) in batches.into_iter().enumerate() {
            let mut items = Vec::with_capacity(batch.len());
            for (change, _) in &batch {
                let mut change = change.clone();
                if let DrawingChange::AppendPoints { handle, .. }
                | DrawingChange::AppendLoops { handle, .. }
                | DrawingChange::AppendMesh { handle, .. } = &mut change
                {
                    if handle.is_empty() {
                        // The rest of the object the change before it made.
                        *handle = handles
                            .last()
                            .cloned()
                            .flatten()
                            .ok_or("the host named no handle for a new object")?;
                    }
                }
                items.push(OpItem {
                    item_id: items.len() as u32,
                    args_json: serde_json::to_string(&change).map_err(|e| e.to_string())?,
                });
            }
            let mut request = OpRequest::new(1, OP_DRAWING_WRITE, 0, String::new());
            request.items = items;
            request.undo =
                Some(OpUndo { label: label.to_owned(), mode: OpUndoMode::Auto });
            let answer = host.op_invoke(&request).and_then(|answer| {
                match answer.first_refusal() {
                    Some(_) => Err(refusal_text(&answer)),
                    None => Ok(answer),
                }
            });
            let answer = answer.map_err(|error| match number {
                0 => error,
                _ => format!("{error} (the first {} changes stay; UNDO takes them back)", handles.len()),
            })?;
            for ((_, counts), result) in batch.iter().zip(&answer.results) {
                let OpItemOutcome::Applied { summary_json } = &result.outcome else {
                    continue;
                };
                if *counts {
                    let summary: serde_json::Value =
                        serde_json::from_str(summary_json).unwrap_or_default();
                    handles.push(summary["handle"].as_str().map(str::to_owned));
                }
            }
        }
        Ok(())
    };
    let ran = run();
    if grouped {
        host.end_undo_group();
    }
    ran.map(|()| handles)
}

/// The changes by request, each with whether it is one of the caller's (not
/// the rest of a long object, which names no handle yet when it is new).
type Batch = Vec<(DrawingChange, bool)>;

/// Most items and bytes of one request.
type Caps = (usize, usize);

/// What `host` takes in one request of `drawing.write@1`, by its catalog.
fn write_caps(host: &mut dyn HostApi) -> Caps {
    let mut listed = || -> Option<Caps> {
        let request = OpRequest::new(1, OP_CATALOG, 0, "{}".to_owned());
        let answer = host.op_invoke(&request).ok()?;
        let OpItemOutcome::Applied { summary_json } = &answer.results.first()?.outcome else {
            return None;
        };
        let catalog: serde_json::Value = serde_json::from_str(summary_json).ok()?;
        let write = catalog["ops"].as_array()?.iter().find(|op| op["op_id"] == OP_DRAWING_WRITE)?;
        let cap = |name: &str| usize::try_from(write[name].as_u64()?).ok();
        Some((cap("max_items")?, cap("max_request_bytes")?))
    };
    // What every host takes, and what this crate itself sends.
    let (items, bytes) = listed().unwrap_or_default();
    (
        items.clamp(MAX_OP_ITEMS, MAX_WRITE_ITEMS),
        bytes.clamp(MAX_OP_REQUEST_BYTES, MAX_WRITE_REQUEST_BYTES),
    )
}

/// `caps` is asked only for changes that do not fit in what every host takes.
fn batches(
    changes: Vec<DrawingChange>,
    caps: &mut dyn FnMut() -> Caps,
) -> Result<Vec<Batch>, String> {
    // Room for the frame round the items.
    const FRAME: usize = 16 * 1024;
    let mut asked = None;
    let mut fits = |items: usize, bytes: usize| {
        let within = |(most_items, most_bytes): Caps| {
            items <= most_items && bytes <= most_bytes - FRAME
        };
        within((MAX_OP_ITEMS, MAX_OP_REQUEST_BYTES)) || within(*asked.get_or_insert_with(&mut *caps))
    };
    let mut batches: Vec<Batch> = vec![Vec::new()];
    let mut size = 0;
    let mut put = |change: DrawingChange, counts: bool, alone: bool| -> Result<(), String> {
        let bytes = serde_json::to_vec(&change).map_err(|e| e.to_string())?.len() + 64;
        let batch = batches.last().expect("one batch at least");
        if !batch.is_empty() && (alone || !fits(batch.len() + 1, size + bytes)) {
            batches.push(Vec::new());
            size = 0;
        }
        size += bytes;
        batches.last_mut().expect("one batch at least").push((change, counts));
        Ok(())
    };
    // Whether the change before was a long one: the next begins a request.
    let mut after_long = false;
    for mut change in changes {
        let long = |object: &mut DrawingObject| {
            let handle = object.handle.clone().unwrap_or_default();
            object.shape.as_mut().map_or(Ok(Vec::new()), |shape| shape.split(&handle))
        };
        let rest = match &mut change {
            DrawingChange::Create(object) | DrawingChange::Update(object) => long(object)?,
            DrawingChange::AppendPoints { handle, points } => {
                let rest = points.split_off(MAX_POINTS_AT_ONCE.min(points.len()));
                rest.chunks(MAX_POINTS_AT_ONCE)
                    .map(|points| DrawingChange::AppendPoints { handle: handle.clone(), points: points.to_vec() })
                    .collect()
            }
            DrawingChange::Record(record) | DrawingChange::AppendRecord(record) => split_record(record)?,
            _ => Vec::new(),
        };
        put(change, true, after_long)?;
        after_long = !rest.is_empty();
        for (number, more) in rest.into_iter().enumerate() {
            // The rest of a new object waits for its handle.
            put(more, false, number == 0)?;
        }
    }
    batches.retain(|batch| !batch.is_empty());
    Ok(batches)
}

/// Keeps the entries of `record` one item holds and gives the others as items
/// that go on with it.
fn split_record(record: &mut DataRecord) -> Result<Vec<DrawingChange>, String> {
    const ROOM: usize = crate::ops::MAX_OP_JSON_BYTES - 4 * 1024;
    let mut parts: Vec<Vec<RecordEntry>> = vec![Vec::new()];
    let mut size = 0;
    for entry in std::mem::take(&mut record.entries) {
        let bytes = serde_json::to_vec(&entry).map_err(|e| e.to_string())?.len() + 1;
        if size + bytes > ROOM && size > 0 {
            parts.push(Vec::new());
            size = 0;
        }
        size += bytes;
        parts.last_mut().expect("one part at least").push(entry);
    }
    let mut parts = parts.into_iter();
    record.entries = parts.next().unwrap_or_default();
    let more = |entries| {
        DrawingChange::AppendRecord(DataRecord {
            owner: record.owner.clone(),
            path: record.path.clone(),
            name: record.name.clone(),
            entries,
            ..DataRecord::default()
        })
    };
    Ok(parts.map(more).collect())
}

/// The refusal that says why: an item that was only held back by another says
/// nothing.
fn refusal_text(answer: &crate::ops::OpResponse) -> String {
    answer
        .results
        .iter()
        .filter_map(|result| result.outcome.refusal())
        .find(|refusal| refusal.code != "NotApplied")
        .or_else(|| answer.first_refusal())
        .map_or_else(|| "the host gave no answer".to_owned(), |refusal| refusal.text())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a host took before it listed more for `drawing.write@1`.
    const OLD: Caps = (MAX_OP_ITEMS, MAX_OP_REQUEST_BYTES);

    #[test]
    fn the_types_keep_their_json_form() {
        // The form is the contract: a change here breaks plugins in the field.
        let object = DrawingObject {
            handle: Some("2F1".into()),
            layer: Some("Walls".into()),
            color: Some(ObjectColor::Rgb([1, 2, 3])),
            lineweight: Some(ObjectLineweight::Named(Inherited::ByLayer)),
            shape: Some(Shape::Polyline {
                vertices: vec![[0.0, 0.0, 1.0, 0.0, 0.0]],
                closed: true,
                elevation: 2.0,
                normal: up(),
            }),
            xdata: [("APP".to_owned(), vec![DataValue::Real(3.5), DataValue::Int16(7)])].into(),
            ..DrawingObject::default()
        };
        let text = serde_json::to_string(&object).unwrap();
        assert_eq!(
            text,
            r#"{"handle":"2F1","layer":"Walls","color":[1,2,3],"lineweight":"bylayer","shape":{"kind":"polyline","vertices":[[0.0,0.0,1.0,0.0,0.0]],"closed":true,"elevation":2.0},"xdata":{"APP":[{"type":"real","value":3.5},{"type":"int16","value":7}]}}"#
        );
        assert_eq!(serde_json::from_str::<DrawingObject>(&text).unwrap(), object);
    }

    #[test]
    fn a_newer_kind_and_a_newer_field_still_read() {
        let page: DrawingPage = serde_json::from_str(
            r#"{"rev":3,"next":null,"later":1,"objects":[
                {"handle":"A","glow":2,"shape":{"kind":"wormhole","ends":[1,2]}},
                {"handle":"B","shape":{"kind":"line","start":[0,0,0],"end":[1,0,0],"twist":4}}]}"#,
        )
        .unwrap();
        assert_eq!(page.objects[0].shape, Some(Shape::Unknown));
        assert_eq!(page.objects[1].shape.as_ref().unwrap().kind(), "line");
    }

    #[test]
    fn a_long_hatch_and_a_long_mesh_come_together_again() {
        let ring = |n: usize, x: f64| (0..n).map(|y| [x, y as f64, 0.0]).collect::<Vec<_>>();
        let hatch = |loops| Shape::Hatch {
            loops,
            pattern: solid(),
            lines: vec![],
            scale: 1.0,
            angle_deg: 0.0,
            elevation: 0.0,
            normal: up(),
        };
        let whole = hatch(vec![ring(498, 0.0), ring(4, 1.0), ring(1000, 2.0), ring(3, 3.0)]);
        let mut first = whole.clone();
        let rest = first.split("A").unwrap();
        assert_eq!(first, hatch(vec![ring(498, 0.0)]), "two vertices are no loop");
        for part in rest {
            let DrawingChange::AppendLoops { handle, loops } = part else { panic!("loops") };
            assert_eq!(handle, "A");
            assert!(loops.iter().map(Vec::len).sum::<usize>() <= MAX_POINTS_AT_ONCE);
            first.append(hatch(loops));
        }
        assert_eq!(first, whole);
        // As a host answers it, cut anywhere.
        for at in [1, 498, 500, 502, 1501] {
            let (mut head, mut tail) = (whole.clone(), whole.clone());
            head.keep_points(0, at);
            tail.keep_points(at, usize::MAX);
            head.append(tail);
            assert_eq!(head, whole, "{at}");
        }

        let vertices: Vec<[f64; 3]> = (0..900).map(|n| [n as f64, 0.0, 0.0]).collect();
        let faces: Vec<Vec<u32>> = (0..890).map(|n| vec![899 - n, 898 - n, 897 - n]).collect();
        let places = |shape: &Shape| {
            let Shape::Mesh { vertices, faces } = shape else { panic!("a mesh") };
            assert!(faces.iter().flatten().all(|index| (*index as usize) < vertices.len()));
            let at = |index: &u32| vertices[*index as usize];
            let faces = faces.iter().map(|face| face.iter().map(at).collect::<Vec<_>>()).collect::<Vec<_>>();
            (vertices.len(), faces)
        };
        let whole = Shape::Mesh { vertices, faces };
        let mut first = whole.clone();
        for part in first.split("A").unwrap() {
            places(&first);
            let DrawingChange::AppendMesh { vertices, faces, .. } = part else { panic!("a mesh") };
            assert!(vertices.len() + faces.len() <= MAX_MESH_AT_ONCE);
            first.append(Shape::Mesh { vertices, faces });
        }
        assert_eq!(places(&first), places(&whole));
        for at in [10, 899, 900, 1200] {
            let (mut head, mut tail) = (whole.clone(), whole.clone());
            head.keep_points(0, at);
            tail.keep_points(at, usize::MAX);
            head.append(tail);
            assert_eq!(head, whole, "{at}");
        }
        let torn = Shape::Mesh { vertices: vec![[0.0; 3]; 900], faces: vec![vec![0, 1, 900]] };
        assert!(torn.clone().split("A").unwrap_err().contains("900"));
    }

    #[test]
    fn a_long_record_goes_in_several_items() {
        let entry = |n: i32| RecordEntry { code: 300, value: RecordValue::Text(format!("{n:0>1000}")) };
        let mut record = DataRecord { path: vec!["APP".into()], name: "A".into(), ..DataRecord::default() };
        record.entries = (0..300).map(entry).collect();
        let all = record.entries.clone();
        let batches = batches(vec![DrawingChange::Record(record)], &mut || OLD).unwrap();
        let mut found = Vec::new();
        for (change, _) in batches.iter().flatten() {
            assert!(serde_json::to_vec(change).unwrap().len() <= crate::ops::MAX_OP_JSON_BYTES);
            let (DrawingChange::Record(part) | DrawingChange::AppendRecord(part)) = change else { panic!("a record") };
            assert_eq!((part.name.as_str(), part.path.len()), ("A", 1));
            found.extend(part.entries.clone());
        }
        assert_eq!(found, all);
        let text = serde_json::to_string(&RecordEntry { code: 90, value: RecordValue::Int32(7) }).unwrap();
        assert_eq!(text, r#"{"code":90,"type":"int32","value":7}"#);
        assert!(serde_json::from_str::<RecordEntry>(&text).is_ok());
    }

    #[test]
    fn long_objects_and_many_changes_go_in_several_requests() {
        let line = |n: usize| {
            DrawingChange::Create(DrawingObject {
                shape: Some(Shape::Polyline3D { points: vec![[0.0; 3]; n], closed: false }),
                ..DrawingObject::default()
            })
        };
        let sizes_for = |changes, caps: Caps| {
            batches(changes, &mut || caps)
                .unwrap()
                .iter()
                .map(|batch| (batch.len(), batch.iter().filter(|(_, counts)| *counts).count()))
                .collect::<Vec<_>>()
        };
        let sizes = |changes| sizes_for(changes, OLD);
        assert_eq!(sizes(vec![line(2); 300]), [(256, 256), (44, 44)]);
        // A host that takes more gets it in one request.
        let more = (MAX_WRITE_ITEMS, MAX_WRITE_REQUEST_BYTES);
        assert_eq!(sizes_for(vec![line(2); 300], more), [(300, 300)]);
        assert_eq!(sizes_for(vec![line(200_000)], more), [(1, 1), (399, 0)]);
        // Its 2.8 MB do not fit in ten requests of 256 KiB.
        assert!(sizes(vec![line(200_000)]).len() > 10);
        // 1,200 vertices: the object with 500, then 500 and 200 more, before
        // the next change is made.
        assert_eq!(sizes(vec![line(1200), line(2)]), [(1, 1), (2, 0), (1, 1)]);
    }
}
