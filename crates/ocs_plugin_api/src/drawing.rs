//! The drawing's objects and layers in types of the plugin contract itself
//! (API v90, #5337): the ops `drawing.read@1`, `drawing.layers@1` and
//! `drawing.write@1`.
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
    MAX_OP_ITEMS, MAX_OP_REQUEST_BYTES, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode,
    ReadGrant,
};

/// Reads objects as [`DrawingObject`]s. Each item is a [`DrawingQuery`] with
/// the caller's `grant_id`; the answer is a [`DrawingPage`].
pub const OP_DRAWING_READ: &str = "drawing.read@1";

/// Reads the layers. Each item is `{"after"?: name, "grant_id"}`; the answer
/// is `{"rev", "layers": [LayerDef], "next": name or null}`, by name.
pub const OP_DRAWING_LAYERS: &str = "drawing.layers@1";

/// Changes the drawing. Each item is a [`DrawingChange`]; the request is
/// applied whole or not at all, in order, as one undo step. The plugin's
/// declarations list the capability [`CAP_DRAWING_WRITE`]. An applied item
/// answers `{"handle": text or null}`.
pub const OP_DRAWING_WRITE: &str = "drawing.write@1";

/// The capability `drawing.write@1` asks for.
pub const CAP_DRAWING_WRITE: &str = "drawing.write@1";

/// Most vertices an answer or a new object carries at once; the rest is read
/// with [`DrawingQuery::points_from`] and written with
/// [`DrawingChange::AppendPoints`]. [`read_drawing`] and [`write_drawing`] do
/// both by themselves.
pub const MAX_POINTS_AT_ONCE: usize = 500;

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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<Shape>,
    /// The object's extended data by application. A read answers the
    /// applications the query names; a write replaces the ones given, and an
    /// empty list takes the application's data away.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub xdata: BTreeMap<String, Vec<DataValue>>,
    /// Read only: the vertices the object has in all, when the answer
    /// carries a part of them.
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
    /// An object this version gives no geometry for: its kind by its DXF
    /// name, such as `HATCH`. Its properties and extended data can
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
            Shape::Other { type_name } => type_name,
            Shape::Unknown => "unknown",
        }
    }

    /// The vertices of a polyline or 3D polyline.
    pub fn point_count(&self) -> Option<usize> {
        match self {
            Shape::Polyline { vertices, .. } => Some(vertices.len()),
            Shape::Polyline3D { points, .. } => Some(points.len()),
            _ => None,
        }
    }

    /// Keeps the first `count` vertices and gives the others, as
    /// [`DrawingChange::AppendPoints`] takes them.
    pub fn split_points(&mut self, count: usize) -> Vec<Vec<f64>> {
        match self {
            Shape::Polyline { vertices, .. } if vertices.len() > count => {
                vertices.split_off(count).iter().map(|v| v.to_vec()).collect()
            }
            Shape::Polyline3D { points, .. } if points.len() > count => {
                points.split_off(count).iter().map(|p| p.to_vec()).collect()
            }
            _ => Vec::new(),
        }
    }

    fn append(&mut self, more: Shape) {
        match (self, more) {
            (Shape::Polyline { vertices, .. }, Shape::Polyline { vertices: more, .. }) => {
                vertices.extend(more)
            }
            (Shape::Polyline3D { points, .. }, Shape::Polyline3D { points: more, .. }) => {
                points.extend(more)
            }
            _ => {}
        }
    }
}

/// Reads one page of objects, whole: the vertices of a long polyline are
/// fetched to the end. `grant` is the plugin's read grant for the drawing,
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
    let args = serde_json::to_string(query).map_err(|e| e.to_string())?;
    let answer = host.read_with_grant(grant, &OpRequest::new(1, OP_DRAWING_READ, 1, args))?;
    match answer.results.first().map(|result| &result.outcome) {
        Some(OpItemOutcome::Applied { summary_json }) => {
            serde_json::from_str(summary_json).map_err(|e| format!("the host's answer: {e}"))
        }
        _ => Err(refusal_text(&answer)),
    }
}

/// Applies `changes` in order as one undo step named `label` and answers the
/// handle of each: of the object, or of the layer.
///
/// What one request does not hold (256 changes, 256 KiB, 500 vertices of one
/// object) goes in several, inside one undo group. Each request is applied
/// whole or not at all; when a later one is refused, the ones before it stay
/// and the error says so. One UNDO takes them back.
pub fn write_drawing(
    host: &mut dyn HostApi,
    label: &str,
    changes: Vec<DrawingChange>,
) -> Result<Vec<Option<String>>, String> {
    let batches = batches(changes)?;
    let grouped = batches.len() > 1;
    if grouped {
        host.begin_undo_group(label);
    }
    let mut handles = Vec::new();
    let mut run = || -> Result<(), String> {
        for (number, batch) in batches.into_iter().enumerate() {
            let mut items = Vec::with_capacity(batch.len());
            for (change, _) in &batch {
                let mut change = change.clone();
                if let DrawingChange::AppendPoints { handle, .. } = &mut change {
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

fn batches(changes: Vec<DrawingChange>) -> Result<Vec<Batch>, String> {
    // Room for the frame round the items.
    const ROOM: usize = MAX_OP_REQUEST_BYTES - 16 * 1024;
    let mut batches: Vec<Batch> = vec![Vec::new()];
    let mut size = 0;
    for mut change in changes {
        let (rest, handle) = match &mut change {
            DrawingChange::Create(object) => (split(object), String::new()),
            DrawingChange::Update(object) => {
                (split(object), object.handle.clone().unwrap_or_default())
            }
            DrawingChange::AppendPoints { handle, points } => {
                let at = MAX_POINTS_AT_ONCE.min(points.len());
                (points.split_off(at), handle.clone())
            }
            _ => (Vec::new(), String::new()),
        };
        let bytes = serde_json::to_vec(&change).map_err(|e| e.to_string())?.len() + 64;
        let batch = batches.last().expect("one batch at least");
        if !batch.is_empty() && (batch.len() == MAX_OP_ITEMS || size + bytes > ROOM) {
            batches.push(Vec::new());
            size = 0;
        }
        size += bytes;
        batches.last_mut().expect("one batch at least").push((change, true));
        for points in rest.chunks(MAX_POINTS_AT_ONCE) {
            let more =
                DrawingChange::AppendPoints { handle: handle.clone(), points: points.to_vec() };
            batches.push(vec![(more, false)]);
        }
        if !rest.is_empty() {
            batches.push(Vec::new());
            size = 0;
        }
    }
    batches.retain(|batch| !batch.is_empty());
    Ok(batches)
}

fn split(object: &mut DrawingObject) -> Vec<Vec<f64>> {
    object.shape.as_mut().map(|shape| shape.split_points(MAX_POINTS_AT_ONCE)).unwrap_or_default()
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
    fn long_objects_and_many_changes_go_in_several_requests() {
        let line = |n: usize| {
            DrawingChange::Create(DrawingObject {
                shape: Some(Shape::Polyline3D { points: vec![[0.0; 3]; n], closed: false }),
                ..DrawingObject::default()
            })
        };
        let sizes = |changes| {
            batches(changes)
                .unwrap()
                .iter()
                .map(|batch| (batch.len(), batch.iter().filter(|(_, counts)| *counts).count()))
                .collect::<Vec<_>>()
        };
        assert_eq!(sizes(vec![line(2); 300]), [(256, 256), (44, 44)]);
        // 1,200 vertices: the object with 500, then 500 and 200 more, before
        // the next change is made.
        assert_eq!(sizes(vec![line(1200), line(2)]), [(1, 1), (1, 0), (1, 0), (1, 1)]);
    }
}
