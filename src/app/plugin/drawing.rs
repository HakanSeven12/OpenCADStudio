//! The drawing's objects and layers in the types of the plugin contract
//! (API v90, #5337): the ops `drawing.read@1`, `drawing.layers@1` and
//! `drawing.write@1`.
//!
//! This is the one place where the contract's types
//! ([`ocs_plugin_api::drawing`]) meet the codec's. When the codec changes, the
//! translation here follows and the JSON form stays.

use document::entities::{
    Arc, AttachmentPoint, Circle, Ellipse, Insert, Line, LwPolyline, LwVertex, MText, Point,
    Polyline3D, SmoothSurfaceType, Spline, Text, TextHorizontalAlignment, TextVerticalAlignment,
    Vertex3DPolyline,
};
use document::entities::polyline3d::SmoothSurfaceType as Smooth3D;
use document::types::{Color, LineWeight, Matrix3, Transform, Vector2, Vector3};
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::{Document, Entity, EntityType, Handle};
use ocs_plugin_api::drawing::{
    BlockAttribute, CAP_DRAWING_WRITE, DataValue, DrawingChange, DrawingObject, DrawingPage,
    DrawingQuery, Inherited, LayerDef, MAX_POINTS_AT_ONCE, ObjectColor, ObjectLineweight, Shape,
    vertex,
};
use ocs_plugin_api::host::{HostApi, LayerConfig, TableOperation};
use ocs_plugin_api::ops::{
    self, MAX_OP_JSON_BYTES, OpItemOutcome, OpItemResult, OpRequest, OpResponse, OpUndoStep,
};
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use super::grants::ReadBudget;
use super::ops::OpContext;
use super::reads::{applied_charged, named_grant, parse_handle, parsed_args, refused, serve_budgeted};
use super::writes::{
    UndoPlan, allocate_join_step, capability_granted, next_step_id, open_group_label, undo_plan,
};

type Refusal = (&'static str, String);

/// Most objects one page answers, and what a page is without a limit.
const PAGE_LIMIT: usize = 1000;
/// Bytes of an answer kept for what stands beside its rows.
const ENVELOPE_BYTES: usize = 256;

fn invalid(message: impl Into<String>) -> Refusal {
    ("InvalidRequest", message.into())
}

fn rejected((code, message): Refusal) -> OpItemOutcome {
    refused(code, &message, Vec::new())
}

fn hex(handle: Handle) -> String {
    format!("{:X}", handle.value())
}

fn handle_of(text: &str) -> Result<Handle, Refusal> {
    parse_handle(text)
        .ok_or_else(|| ("InvalidHandle", format!("{text:?} is no hexadecimal handle")))
}

/// `value` as a contract type. A key the type does not have is refused, so a
/// misspelt field isn't dropped without a word; the types themselves skip it,
/// for a plugin that reads a newer host.
fn strict<T: DeserializeOwned + Serialize>(value: &Value) -> Result<T, Refusal> {
    let read: T = serde_json::from_value(value.clone()).map_err(|e| invalid(e.to_string()))?;
    let known = serde_json::to_value(&read).map_err(|e| invalid(e.to_string()))?;
    match unknown_key(value, &known) {
        Some(key) => Err(invalid(format!("unknown field {key:?}"))),
        None => Ok(read),
    }
}

/// The first key of `given` that `known`, the same value read and written
/// again, does not have. A null, an empty list or object and an upward normal
/// are left out on writing.
fn unknown_key(given: &Value, known: &Value) -> Option<String> {
    match (given, known) {
        (Value::Object(given), Value::Object(known)) => given.iter().find_map(|(key, value)| {
            let empty = value.is_null()
                || value.as_object().is_some_and(|map| map.is_empty())
                || value.as_array().is_some_and(|list| list.is_empty())
                || key == "normal";
            match known.get(key) {
                Some(known) => unknown_key(value, known),
                None if empty => None,
                None => Some(key.clone()),
            }
        }),
        (Value::Array(given), Value::Array(known)) => {
            given.iter().zip(known).find_map(|(given, known)| unknown_key(given, known))
        }
        _ => None,
    }
}

// ------------------------------------------------------------------ reading

/// Serves `drawing.read@1`. The grant is charged the objects answered.
pub(crate) fn read(
    context: &mut OpContext<'_, '_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    let spaces = context.session.space_names();
    let (document, revision, grants, generation) = context.session.read_parts();
    let mut budget = ReadBudget::new(context.plugin_id, generation, grants);
    serve_budgeted(document, revision, &mut budget, request, |document, revision, budget, args| {
        let mut map = match parsed_args(args) {
            Ok(map) => map,
            Err(outcome) => return outcome,
        };
        let grant = match named_grant(budget, &map) {
            Ok(grant) => grant,
            Err(outcome) => return outcome,
        };
        map.remove("grant_id");
        let page = strict::<DrawingQuery>(&Value::Object(map))
            .and_then(|query| page_of(document, revision, &spaces, &query));
        match page {
            Ok(page) => {
                applied_charged(budget, &grant, page.objects.len() as u64, json!(page))
            }
            Err(refusal) => rejected(refusal),
        }
    })
}

fn page_of(
    document: &Document,
    revision: u64,
    spaces: &FxHashMap<Handle, String>,
    query: &DrawingQuery,
) -> Result<DrawingPage, Refusal> {
    let space = query.space.as_deref().map(|name| space_block(document, spaces, name)).transpose()?;
    let after = query.after.as_deref().map(handle_of).transpose()?;
    if query.bounds.is_some_and(|b| !b.iter().all(|v| v.is_finite()) || b[0] > b[2] || b[1] > b[3]) {
        return Err(invalid("\"bounds\" is [min x, min y, max x, max y]"));
    }
    let wanted = |entity: &EntityType| {
        let common = entity.common();
        let in_space = match space {
            Some(block) => common.owner_handle == block,
            None => query.handles.is_some() || spaces.contains_key(&common.owner_handle),
        };
        in_space
            && after.is_none_or(|after| common.handle.value() > after.value())
            && query.layer.as_deref().is_none_or(|pattern| {
                crate::io::xref_model::wildcard_match(&common.layer, pattern)
            })
            && query
                .xdata_app
                .as_deref()
                .is_none_or(|app| common.extended_data.get_record(app).is_some())
            && (query.kinds.is_empty() || {
                let kind = kind_of(entity);
                query.kinds.iter().any(|wanted| wanted.eq_ignore_ascii_case(kind))
            })
            && query.bounds.is_none_or(|b| {
                let (min, max) = crate::scene::convert::tess::entity_bounds_in(document, entity);
                max[0] >= b[0] && max[1] >= b[1] && min[0] <= b[2] && min[1] <= b[3]
            })
    };
    let mut found: Vec<&EntityType> = match &query.handles {
        Some(handles) => {
            let mut named = Vec::with_capacity(handles.len());
            for text in handles {
                named.extend(document.get_entity(handle_of(text)?).filter(|e| wanted(e)));
            }
            named
        }
        // ponytail: every page walks the whole drawing; an index by handle
        // when large drawings are read to the end often.
        None => document.entities().filter(|entity| wanted(entity)).collect(),
    };
    found.sort_unstable_by_key(|entity| entity.common().handle.value());
    found.dedup_by_key(|entity| entity.common().handle.value());

    let limit = query.limit.map_or(PAGE_LIMIT, |limit| (limit as usize).clamp(1, PAGE_LIMIT));
    let from = query.points_from.unwrap_or(0) as usize;
    let mut page = DrawingPage { rev: revision, ..DrawingPage::default() };
    let mut bytes = ENVELOPE_BYTES;
    for entity in &found {
        let object = object_of(document, spaces, entity, &query.xdata, from);
        let size = json!(object).to_string().len() + 1;
        let full = bytes + size > MAX_OP_JSON_BYTES && !page.objects.is_empty();
        if full || page.objects.len() == limit {
            page.next = page.objects.last().and_then(|object| object.handle.clone());
            break;
        }
        bytes += size;
        page.objects.push(object);
    }
    Ok(page)
}

/// The block of the space `name`: `Model`, a layout, or `block:NAME`.
fn space_block(
    document: &Document,
    spaces: &FxHashMap<Handle, String>,
    name: &str,
) -> Result<Handle, Refusal> {
    let unknown = || ("UnknownSpace", format!("the drawing has no space {name:?}"));
    if let Some(block) = name.strip_prefix("block:") {
        return document.block_records.get(block).map(|record| record.handle).ok_or_else(unknown);
    }
    spaces
        .iter()
        .find(|(_, space)| space.eq_ignore_ascii_case(name.trim()))
        .map(|(block, _)| *block)
        .ok_or_else(unknown)
}

/// An object as the contract gives it, small enough for one answer: of a long
/// polyline the vertices from `from` on, and of anything else that is too
/// large its kind alone.
fn object_of(
    document: &Document,
    spaces: &FxHashMap<Handle, String>,
    entity: &EntityType,
    xdata: &[String],
    from: usize,
) -> DrawingObject {
    let common = entity.common();
    let other = || Shape::Other { type_name: kind_of(entity).to_owned() };
    let mut object = DrawingObject {
        handle: Some(hex(common.handle)),
        space: spaces.get(&common.owner_handle).cloned().or_else(|| {
            let block = document.block_records.iter().find(|r| r.handle == common.owner_handle)?;
            Some(format!("block:{}", block.name))
        }),
        layer: Some(common.layer.clone()),
        color: color_out(common.color),
        linetype: Some(common.linetype.clone()).filter(|name| !name.is_empty()),
        linetype_scale: Some(common.linetype_scale).filter(|scale| scale.is_finite()),
        lineweight: Some(lineweight_out(common.line_weight)),
        visible: Some(!common.invisible),
        shape: Some(shape_of(entity).unwrap_or_else(other)),
        xdata: common
            .extended_data
            .records()
            .iter()
            .filter(|record| {
                xdata.iter().any(|app| app == "*" || app.eq_ignore_ascii_case(&record.application_name))
            })
            .map(|record| {
                (record.application_name.clone(), record.values.iter().map(data_out).collect())
            })
            .collect(),
        points_total: None,
    };
    let total = object.shape.as_ref().and_then(Shape::point_count).unwrap_or(0);
    if total > MAX_POINTS_AT_ONCE || from > 0 {
        if let Some(shape) = &mut object.shape {
            match shape {
                Shape::Polyline { vertices, .. } => drop(vertices.drain(..from.min(total))),
                Shape::Polyline3D { points, .. } => drop(points.drain(..from.min(total))),
                _ => {}
            }
            shape.split_points(MAX_POINTS_AT_ONCE);
        }
        object.points_total = (total > 0).then_some(total as u32);
    }
    // A number that is none (NaN) has no JSON form and would come out null.
    let text = json!(object.shape);
    if has_null(&text) || json!(object).to_string().len() + ENVELOPE_BYTES > MAX_OP_JSON_BYTES {
        object.shape = Some(other());
        object.points_total = None;
    }
    if json!(object).to_string().len() + ENVELOPE_BYTES > MAX_OP_JSON_BYTES {
        object.xdata.clear();
    }
    object
}

fn has_null(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Array(list) => list.iter().any(has_null),
        Value::Object(map) => map.values().any(has_null),
        _ => false,
    }
}

/// The kind a query names: a shape's, or the DXF name of what has none.
fn kind_of(entity: &EntityType) -> &'static str {
    match entity {
        EntityType::Point(_) => "point",
        EntityType::Line(_) => "line",
        EntityType::Circle(_) => "circle",
        EntityType::Arc(_) => "arc",
        EntityType::Ellipse(_) => "ellipse",
        EntityType::LwPolyline(_) => "polyline",
        EntityType::Polyline2D(line) if is_plain(line) => "polyline",
        EntityType::Polyline3D(line) if line.smooth_type == Smooth3D::None => "polyline3d",
        EntityType::Spline(_) => "spline",
        EntityType::Text(_) => "text",
        EntityType::MText(_) => "mtext",
        EntityType::Insert(_) => "block_ref",
        _ => entity.as_entity().entity_type(),
    }
}

/// Whether an old-style polyline has the vertices it is drawn with: a fitted
/// one also stores its frame.
fn is_plain(line: &document::entities::Polyline2D) -> bool {
    line.smooth_surface == SmoothSurfaceType::None && !line.flags.is_spline_fit()
}

fn xyz(v: Vector3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

fn vector([x, y, z]: [f64; 3]) -> Vector3 {
    Vector3::new(x, y, z)
}

/// A point of the object's own plane axes in the world, and back.
fn world(point: Vector3, normal: Vector3) -> [f64; 3] {
    xyz(Matrix3::arbitrary_axis(normal).transform_point(point))
}
fn own(point: [f64; 3], normal: Vector3) -> Vector3 {
    Matrix3::arbitrary_axis(normal).transpose().transform_point(vector(point))
}

fn shape_of(entity: &EntityType) -> Option<Shape> {
    Some(match entity {
        EntityType::Point(point) => Shape::Point { at: xyz(point.location) },
        EntityType::Line(line) => Shape::Line { start: xyz(line.start), end: xyz(line.end) },
        EntityType::Circle(circle) => Shape::Circle {
            center: world(circle.center, circle.normal),
            radius: circle.radius,
            normal: xyz(circle.normal),
        },
        EntityType::Arc(arc) => Shape::Arc {
            center: world(arc.center, arc.normal),
            radius: arc.radius,
            start_deg: arc.start_angle.to_degrees(),
            end_deg: arc.end_angle.to_degrees(),
            normal: xyz(arc.normal),
        },
        EntityType::Ellipse(ellipse) => Shape::Ellipse {
            center: xyz(ellipse.center),
            major: xyz(ellipse.major_axis),
            ratio: ellipse.minor_axis_ratio,
            start_deg: ellipse.start_parameter.to_degrees(),
            end_deg: ellipse.end_parameter.to_degrees(),
            normal: xyz(ellipse.normal),
        },
        EntityType::LwPolyline(line) => Shape::Polyline {
            vertices: line
                .vertices
                .iter()
                .map(|v| {
                    let width = |own: f64| if own == 0.0 { line.constant_width } else { own };
                    [
                        v.location.x,
                        v.location.y,
                        v.bulge,
                        width(v.start_width),
                        width(v.end_width),
                    ]
                })
                .collect(),
            closed: line.is_closed,
            elevation: line.elevation,
            normal: xyz(line.normal),
        },
        EntityType::Polyline2D(line) if is_plain(line) => Shape::Polyline {
            vertices: line
                .vertices
                .iter()
                .map(|v| [v.location.x, v.location.y, v.bulge, v.start_width, v.end_width])
                .collect(),
            closed: line.flags.is_closed(),
            elevation: line.elevation,
            normal: xyz(line.normal),
        },
        EntityType::Polyline3D(line) if line.smooth_type == Smooth3D::None => {
            Shape::Polyline3D {
                points: line.vertices.iter().map(|v| xyz(v.position)).collect(),
                closed: line.flags.closed,
            }
        }
        EntityType::Spline(spline) => Shape::Spline {
            degree: u32::try_from(spline.degree).ok()?,
            control_points: spline.control_points.iter().copied().map(xyz).collect(),
            knots: spline.knots.clone(),
            weights: spline.weights.clone(),
            fit_points: spline.fit_points.iter().copied().map(xyz).collect(),
            closed: spline.flags.closed,
        },
        EntityType::Text(text) => {
            let (anchor, two_points) = anchor_out(text);
            let start = world(text.insertion_point, text.normal);
            let aligned = text.alignment_point.map(|p| world(p, text.normal));
            Shape::Text {
                at: match aligned {
                    Some(point) if anchor != "baseline_left" && !two_points => point,
                    _ => start,
                },
                value: text.value.clone(),
                height: text.height,
                rotation_deg: text.rotation.to_degrees(),
                style: text.style.clone(),
                anchor,
                to: aligned.filter(|_| two_points),
                width_factor: text.width_factor,
                normal: xyz(text.normal),
            }
        }
        EntityType::MText(text) => Shape::Mtext {
            at: xyz(text.insertion_point),
            value: text.value.clone(),
            height: text.height,
            width: text.rectangle_width,
            rotation_deg: text.rotation.to_degrees(),
            style: text.style.clone(),
            anchor: ATTACHMENTS
                .iter()
                .find(|(_, point)| *point == text.attachment_point)?
                .0
                .to_owned(),
        },
        EntityType::Insert(insert) => Shape::BlockRef {
            block: insert.block_name.clone(),
            at: world(insert.insert_point, insert.normal),
            scale: [insert.x_scale(), insert.y_scale(), insert.z_scale()],
            rotation_deg: insert.rotation.to_degrees(),
            normal: xyz(insert.normal),
            attributes: insert
                .attributes
                .iter()
                .map(|a| BlockAttribute { tag: a.tag.clone(), value: a.get_value().to_owned() })
                .collect(),
        },
        _ => return None,
    })
}

const ATTACHMENTS: [(&str, AttachmentPoint); 9] = [
    ("top_left", AttachmentPoint::TopLeft),
    ("top_center", AttachmentPoint::TopCenter),
    ("top_right", AttachmentPoint::TopRight),
    ("middle_left", AttachmentPoint::MiddleLeft),
    ("middle_center", AttachmentPoint::MiddleCenter),
    ("middle_right", AttachmentPoint::MiddleRight),
    ("bottom_left", AttachmentPoint::BottomLeft),
    ("bottom_center", AttachmentPoint::BottomCenter),
    ("bottom_right", AttachmentPoint::BottomRight),
];

const ROWS: [(&str, TextVerticalAlignment); 4] = [
    ("baseline", TextVerticalAlignment::Baseline),
    ("bottom", TextVerticalAlignment::Bottom),
    ("middle", TextVerticalAlignment::Middle),
    ("top", TextVerticalAlignment::Top),
];

/// A text's anchor by name, and whether the text runs between two points.
fn anchor_out(text: &Text) -> (String, bool) {
    let column = match text.horizontal_alignment {
        TextHorizontalAlignment::Aligned => return ("aligned".to_owned(), true),
        TextHorizontalAlignment::Fit => return ("fit".to_owned(), true),
        TextHorizontalAlignment::Middle => return ("center".to_owned(), false),
        TextHorizontalAlignment::Left => "left",
        TextHorizontalAlignment::Center => "center",
        TextHorizontalAlignment::Right => "right",
    };
    let row = ROWS.iter().find(|(_, row)| *row == text.vertical_alignment).map_or("baseline", |r| r.0);
    (format!("{row}_{column}"), false)
}

fn anchor_in(name: &str) -> Option<(TextHorizontalAlignment, TextVerticalAlignment)> {
    let baseline = TextVerticalAlignment::Baseline;
    Some(match name {
        "aligned" => (TextHorizontalAlignment::Aligned, baseline),
        "fit" => (TextHorizontalAlignment::Fit, baseline),
        "center" => (TextHorizontalAlignment::Middle, baseline),
        _ => {
            let (row, column) = name.split_once('_')?;
            let column = match column {
                "left" => TextHorizontalAlignment::Left,
                "center" => TextHorizontalAlignment::Center,
                "right" => TextHorizontalAlignment::Right,
                _ => return None,
            };
            (column, ROWS.iter().find(|(name, _)| *name == row)?.1)
        }
    })
}

fn color_out(color: Color) -> Option<ObjectColor> {
    Some(match color {
        Color::ByLayer => ObjectColor::Named(Inherited::ByLayer),
        Color::ByBlock => ObjectColor::Named(Inherited::ByBlock),
        Color::Index(index) => ObjectColor::Index(index),
        Color::Rgb { r, g, b } => ObjectColor::Rgb([r, g, b]),
        Color::None => return None,
    })
}

fn color_in(color: ObjectColor) -> Result<Color, Refusal> {
    Ok(match color {
        ObjectColor::Named(Inherited::ByLayer) => Color::ByLayer,
        ObjectColor::Named(Inherited::ByBlock) | ObjectColor::Index(0) => Color::ByBlock,
        ObjectColor::Named(Inherited::Default) => {
            return Err(invalid("\"default\" is a lineweight, not a colour"));
        }
        ObjectColor::Index(index) => Color::Index(index),
        ObjectColor::Rgb([r, g, b]) => Color::Rgb { r, g, b },
    })
}

fn lineweight_out(weight: LineWeight) -> ObjectLineweight {
    match weight {
        LineWeight::ByLayer => ObjectLineweight::Named(Inherited::ByLayer),
        LineWeight::ByBlock => ObjectLineweight::Named(Inherited::ByBlock),
        LineWeight::Default => ObjectLineweight::Named(Inherited::Default),
        LineWeight::Value(hundredths) => ObjectLineweight::Mm(f64::from(hundredths) / 100.0),
    }
}

/// The lineweights a drawing file stores, in hundredths of a millimetre.
const LINEWEIGHTS: [i16; 24] = [
    0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200,
    211,
];

fn lineweight_in(weight: ObjectLineweight) -> Result<LineWeight, Refusal> {
    Ok(match weight {
        ObjectLineweight::Named(Inherited::ByLayer) => LineWeight::ByLayer,
        ObjectLineweight::Named(Inherited::ByBlock) => LineWeight::ByBlock,
        ObjectLineweight::Named(Inherited::Default) => LineWeight::Default,
        ObjectLineweight::Mm(mm) => LINEWEIGHTS
            .iter()
            .find(|stored| (f64::from(**stored) - mm * 100.0).abs() < 0.01)
            .map(|stored| LineWeight::Value(*stored))
            .ok_or_else(|| {
                invalid(format!("{mm} mm is no lineweight of a drawing file, such as 0.25 or 0.35"))
            })?,
    })
}

fn data_out(value: &XDataValue) -> DataValue {
    match value {
        XDataValue::String(text) => DataValue::Text(text.clone()),
        XDataValue::ControlString(text) => DataValue::Control(text.clone()),
        XDataValue::LayerName(name) => DataValue::Layer(name.clone()),
        XDataValue::BinaryData(bytes) => DataValue::Bytes(bytes.clone()),
        XDataValue::Handle(handle) => DataValue::Handle(hex(*handle)),
        XDataValue::Point3D(v) => DataValue::Point(xyz(*v)),
        XDataValue::Position3D(v) => DataValue::Position(xyz(*v)),
        XDataValue::Displacement3D(v) => DataValue::Displacement(xyz(*v)),
        XDataValue::Direction3D(v) => DataValue::Direction(xyz(*v)),
        XDataValue::Real(n) => DataValue::Real(*n),
        XDataValue::Distance(n) => DataValue::Distance(*n),
        XDataValue::ScaleFactor(n) => DataValue::Scale(*n),
        XDataValue::Integer16(n) => DataValue::Int16(*n),
        XDataValue::Integer32(n) => DataValue::Int32(*n),
    }
}

fn data_in(value: DataValue) -> Result<XDataValue, Refusal> {
    Ok(match value {
        DataValue::Text(text) => XDataValue::String(text),
        DataValue::Control(text) if text == "{" || text == "}" => XDataValue::ControlString(text),
        DataValue::Control(_) => return Err(invalid("\"control\" is { or }")),
        DataValue::Layer(name) => XDataValue::LayerName(name),
        DataValue::Bytes(bytes) => XDataValue::BinaryData(bytes),
        DataValue::Handle(text) => XDataValue::Handle(handle_of(&text)?),
        DataValue::Point(v) => XDataValue::Point3D(vector(v)),
        DataValue::Position(v) => XDataValue::Position3D(vector(v)),
        DataValue::Displacement(v) => XDataValue::Displacement3D(vector(v)),
        DataValue::Direction(v) => XDataValue::Direction3D(vector(v)),
        DataValue::Real(n) => XDataValue::Real(n),
        DataValue::Distance(n) => XDataValue::Distance(n),
        DataValue::Scale(n) => XDataValue::ScaleFactor(n),
        DataValue::Int16(n) => XDataValue::Integer16(n),
        DataValue::Int32(n) => XDataValue::Integer32(n),
    })
}

/// Serves `drawing.layers@1`: the layers by name, a page at a time.
pub(crate) fn layers(
    context: &mut OpContext<'_, '_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    let (document, revision, grants, generation) = context.session.read_parts();
    let mut budget = ReadBudget::new(context.plugin_id, generation, grants);
    serve_budgeted(document, revision, &mut budget, request, |document, revision, budget, args| {
        let map = match parsed_args(args) {
            Ok(map) => map,
            Err(outcome) => return outcome,
        };
        let grant = match named_grant(budget, &map) {
            Ok(grant) => grant,
            Err(outcome) => return outcome,
        };
        let after = map.get("after").filter(|after| !after.is_null());
        if after.is_some_and(|after| !after.is_string())
            || map.keys().any(|key| key != "after" && key != "grant_id")
        {
            return rejected(invalid("layers takes \"after\", a layer's name, and \"grant_id\""));
        }
        let key = |name: &str| (name.to_uppercase(), name.to_owned());
        let after = after.and_then(Value::as_str).map(key);
        let mut found: Vec<_> = document
            .layers
            .iter()
            .filter(|layer| after.as_ref().is_none_or(|after| key(&layer.name) > *after))
            .collect();
        found.sort_by_cached_key(|layer| key(&layer.name));
        let mut rows: Vec<Value> = Vec::new();
        let mut bytes = ENVELOPE_BYTES;
        let mut next = None;
        for (index, layer) in found.iter().enumerate() {
            let row = json!(LayerDef {
                name: layer.name.clone(),
                color: color_out(layer.color),
                linetype: Some(layer.line_type.clone()),
                lineweight: Some(lineweight_out(layer.line_weight)),
                off: Some(layer.flags.off),
                frozen: Some(layer.is_frozen()),
                locked: Some(layer.is_locked()),
                plottable: Some(layer.is_plottable),
                description: Some(layer.description.clone()).filter(|text| !text.is_empty()),
            });
            bytes += row.to_string().len() + 1;
            if bytes > MAX_OP_JSON_BYTES && index > 0 {
                next = Some(found[index - 1].name.clone());
                break;
            }
            rows.push(row);
        }
        let count = rows.len() as u64;
        applied_charged(
            budget,
            &grant,
            count,
            json!({ "rev": revision, "layers": rows, "next": next }),
        )
    })
}

// ------------------------------------------------------------------ writing

/// A change that was checked against the drawing as it is.
enum Change {
    Create(Box<EntityType>, Records),
    Update(Handle, Box<DrawingObject>, Records),
    Append(Handle, Vec<Vec<f64>>),
    Erase(Handle),
    Layer(Box<LayerDef>),
}

type Records = Vec<ExtendedDataRecord>;

/// Serves `drawing.write@1`: every item is checked, then all are applied in
/// order inside one undo step, or none.
pub(crate) fn write(
    context: &mut OpContext<'_, '_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    if let Some(refusal) = ops::check_registry_rules(request)? {
        return Ok(refusal);
    }
    let joins = match undo_plan(context, request) {
        UndoPlan::Refuse(code, message) => return Ok(request.error_response(code, message)),
        UndoPlan::Own => false,
        UndoPlan::Join => true,
    };
    if let Err(message) = capability_granted(context.plugin_id, CAP_DRAWING_WRITE) {
        return Ok(request.error_response("WriteNotAllowed", &message));
    }

    let mut checker = Checker::new(context);
    let checked: Vec<Result<Change, Refusal>> =
        request.items.iter().map(|item| checker.check(context, &item.args_json)).collect();
    if checked.iter().any(Result::is_err) {
        let outcomes = checked.into_iter().map(|item| match item {
            Err(refusal) => rejected(refusal),
            Ok(_) => refused(
                "NotApplied",
                "another item of the request was refused; nothing was applied",
                Vec::new(),
            ),
        });
        return Ok(answer(request, outcomes, None));
    }

    let label = request.undo.as_ref().map(|undo| undo.label.clone()).unwrap_or_default();
    let step = if joins {
        allocate_join_step(context.session).map(|step_id| OpUndoStep {
            step_id,
            label: open_group_label(context.session).unwrap_or_default(),
        })
    } else {
        context.session.begin_undo_group(&label);
        None
    };
    let mut handles = Vec::with_capacity(checked.len());
    let applied = apply(context, checked.into_iter().flatten().collect(), &mut handles);
    if let Err(message) = applied {
        if !joins {
            context.session.op_write_rollback();
            return Ok(request.error_response(
                "WriteFailed",
                &format!("the request was rolled back and nothing was applied: {message}"),
            ));
        }
        // A joined request can't be rolled back without the rest of the
        // plugin's group: what was applied stays in it.
        let done = handles.len();
        let outcomes = request.items.iter().enumerate().map(|(index, _)| match handles.get(index) {
            Some(handle) => applied_outcome(*handle),
            None => refused(
                "WriteFailed",
                &format!("the first {done} items stay in the open undo group: {message}"),
                Vec::new(),
            ),
        });
        return Ok(answer(request, outcomes, step.filter(|_| done > 0)));
    }
    let step = if joins {
        step
    } else {
        let before = context.session.undo_stack_len();
        context.session.end_undo_group();
        (context.session.undo_stack_len() != before)
            .then(|| OpUndoStep { step_id: next_step_id(), label })
    };
    Ok(answer(request, handles.into_iter().map(applied_outcome), step))
}

fn applied_outcome(handle: Handle) -> OpItemOutcome {
    let handle = (!handle.is_null()).then(|| hex(handle));
    OpItemOutcome::Applied { summary_json: json!({ "handle": handle }).to_string() }
}

fn answer(
    request: &OpRequest,
    outcomes: impl Iterator<Item = OpItemOutcome>,
    undo_step: Option<OpUndoStep>,
) -> OpResponse {
    OpResponse {
        request_id: request.request_id,
        results: request
            .items
            .iter()
            .zip(outcomes)
            .map(|(item, outcome)| OpItemResult { item_id: item.item_id, outcome })
            .collect(),
        undo_step,
    }
}

/// Checks the items of one request in order: a layer made by one is known to
/// the ones after it, and an object erased by one is gone for them.
struct Checker {
    spaces: FxHashMap<Handle, String>,
    /// Upper case.
    new_layers: FxHashSet<String>,
    erased: FxHashSet<Handle>,
}

impl Checker {
    fn new(context: &OpContext<'_, '_>) -> Self {
        Self {
            spaces: context.session.space_names(),
            new_layers: FxHashSet::default(),
            erased: FxHashSet::default(),
        }
    }

    fn check(&mut self, context: &mut OpContext<'_, '_>, args_json: &str) -> Result<Change, Refusal> {
        let value: Value = serde_json::from_str(args_json)
            .map_err(|_| invalid("the item's arguments are not a JSON object"))?;
        let document = context.session.document();
        Ok(match strict::<DrawingChange>(&value)? {
            DrawingChange::Create(object) => {
                if object.handle.is_some() {
                    return Err(invalid("a new object gets its handle from the host"));
                }
                let shape = object.shape.clone().ok_or_else(|| invalid("a new object has a shape"))?;
                let mut entity = shaped(document, None, shape)?;
                self.check_common(document, &object)?;
                set_common(document, &mut entity, &object)?;
                if let Some(space) = &object.space {
                    if space.starts_with("block:") {
                        return Err(invalid("objects are made in model space and on layouts"));
                    }
                    entity.common_mut().owner_handle = space_block(document, &self.spaces, space)?;
                }
                if locked(document, &entity.common().layer) {
                    return Err(locked_layer(&entity.common().layer));
                }
                ocs_plugin_api::entity_coverage::validate_new_canvas_entity(&entity)
                    .map_err(|message| ("InvalidGeometry", message))?;
                Change::Create(Box::new(entity), self.records(context, &object)?)
            }
            DrawingChange::Update(mut object) => {
                let handle = object.handle.as_deref().ok_or_else(|| invalid("which object? give its \"handle\""))?;
                let handle = handle_of(handle)?;
                let entity = self.writable(document, handle)?;
                self.check_common(document, &object)?;
                if object.points_total.is_some() {
                    return Err(invalid("the object was read in part; read its other vertices first"));
                }
                if object.space.as_deref().is_some_and(|space| {
                    space_block(document, &self.spaces, space).ok() != Some(entity.common().owner_handle)
                }) {
                    return Err(invalid("an update can't move an object to another space"));
                }
                // What a read gave for an object without a shape of its own.
                if matches!(&object.shape, Some(Shape::Other { type_name }) if type_name.eq_ignore_ascii_case(kind_of(entity)))
                {
                    object.shape = None;
                }
                updated(document, entity, &object)?;
                let records = self.records(context, &object)?;
                Change::Update(handle, Box::new(object), records)
            }
            DrawingChange::AppendPoints { handle, points } => {
                let handle = handle_of(&handle)?;
                appended(self.writable(document, handle)?, &points)?;
                Change::Append(handle, points)
            }
            DrawingChange::Erase(handle) => {
                let handle = handle_of(&handle)?;
                self.writable(document, handle)?;
                self.erased.insert(handle);
                Change::Erase(handle)
            }
            DrawingChange::Layer(layer) => {
                layer_config(&layer)?;
                if layer.name.trim().is_empty() {
                    return Err(invalid("the layer has no name"));
                }
                self.new_layers.insert(layer.name.trim().to_uppercase());
                Change::Layer(Box::new(layer))
            }
        })
    }

    /// The object `handle`, when a write may change it.
    fn writable<'d>(&self, document: &'d Document, handle: Handle) -> Result<&'d EntityType, Refusal> {
        let entity = document
            .get_entity(handle)
            .filter(|_| !self.erased.contains(&handle))
            .ok_or_else(|| ("UnknownHandle", format!("the drawing has no object {}", hex(handle))))?;
        if locked(document, &entity.common().layer) {
            return Err(locked_layer(&entity.common().layer));
        }
        Ok(entity)
    }

    fn check_common(&self, document: &Document, object: &DrawingObject) -> Result<(), Refusal> {
        let Some(layer) = &object.layer else {
            return Ok(());
        };
        if document.layers.get(layer).is_none() && !self.new_layers.contains(&layer.trim().to_uppercase()) {
            return Err((
                "UnknownLayer",
                format!("the drawing has no layer {layer:?}; make it with a \"layer\" item first"),
            ));
        }
        Ok(())
    }

    /// The object's extended data as records, passed by the schemas the
    /// plugins declare for theirs.
    fn records(
        &self,
        context: &mut OpContext<'_, '_>,
        object: &DrawingObject,
    ) -> Result<Records, Refusal> {
        object
            .xdata
            .iter()
            .map(|(app, values)| {
                if app.trim().is_empty() {
                    return Err(invalid("extended data belongs to an application; its name is empty"));
                }
                let mut record = ExtendedDataRecord::new(app.clone());
                for value in values {
                    record.add_value(data_in(value.clone())?);
                }
                if !values.is_empty() {
                    let json = ocs_plugin_api::xdata_record_json(&record);
                    context
                        .session
                        .check_plugin_record_write(context.plugin_id, app, &json)
                        .map_err(|message| ("RecordRefused", message))?;
                }
                Ok(record)
            })
            .collect()
    }
}

fn locked(document: &Document, layer: &str) -> bool {
    document.layers.get(layer).is_some_and(|layer| layer.is_locked())
}

fn locked_layer(layer: &str) -> Refusal {
    ("LockedLayer", format!("the layer {layer:?} is locked"))
}

/// Applies the checked changes in order; `handles` gets one entry per applied
/// change. Neighbours of one kind go to the host in one pass.
fn apply(
    context: &mut OpContext<'_, '_>,
    changes: Vec<Change>,
    handles: &mut Vec<Handle>,
) -> Result<(), String> {
    let mut changes = changes.into_iter().peekable();
    while let Some(change) = changes.next() {
        match change {
            Change::Create(entity, records) => {
                let mut entities = vec![*entity];
                let mut data = vec![records];
                while let Some(Change::Create(..)) = changes.peek() {
                    let Some(Change::Create(entity, records)) = changes.next() else { break };
                    entities.push(*entity);
                    data.push(records);
                }
                // A layer an item before it made is known by its own spelling
                // only now.
                let layers = &context.session.document().layers;
                for entity in &mut entities {
                    if let Some(layer) = layers.get(&entity.common().layer) {
                        entity.common_mut().layer = layer.name.clone();
                    }
                }
                let made = context.session.add_entities(entities);
                for (handle, records) in made.into_iter().zip(data) {
                    if handle.is_null() {
                        return Err("the host did not take a new object".to_owned());
                    }
                    write_records(context, handle, records)?;
                    handles.push(handle);
                }
            }
            Change::Update(handle, object, records) => {
                let mut run = vec![(handle, *object, records)];
                while let Some(Change::Update(next, ..)) = changes.peek() {
                    if run.iter().any(|(handle, ..)| handle == next) {
                        break;
                    }
                    let Some(Change::Update(handle, object, records)) = changes.next() else { break };
                    run.push((handle, *object, records));
                }
                let document = context.session.document();
                let entities = run
                    .iter()
                    .map(|(handle, object, _)| {
                        let entity = document.get_entity(*handle).ok_or("an object is gone")?;
                        updated(document, entity, object).map_err(|(_, message)| message)
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                // The host changes a block reference and its attributes each on
                // their own: the reference first, with those it has.
                let mut entities = entities;
                let mut attributes = Vec::new();
                for entity in &mut entities {
                    let handle = entity.common().handle;
                    let EntityType::Insert(new) = entity else { continue };
                    let Some(EntityType::Insert(old)) = document.get_entity(handle) else { continue };
                    let changed = new.attributes.iter().filter(|a| !old.attributes.contains(a));
                    attributes.extend(changed.cloned().map(EntityType::AttributeEntity));
                    new.attributes = old.attributes.clone();
                }
                let done = context.session.update_entities(entities);
                if !context.session.update_entities(attributes).into_iter().all(|done| done) {
                    return Err("the host did not change an attribute".to_owned());
                }
                for ((handle, _, records), done) in run.into_iter().zip(done) {
                    if !done {
                        return Err(format!("the host did not change object {}", hex(handle)));
                    }
                    write_records(context, handle, records)?;
                    handles.push(handle);
                }
            }
            Change::Append(handle, points) => {
                let entity = context.session.document().get_entity(handle).ok_or("an object is gone")?;
                let entity = appended(entity, &points).map_err(|(_, message)| message)?;
                if !context.session.update_entity(entity) {
                    return Err(format!("the host did not change object {}", hex(handle)));
                }
                handles.push(handle);
            }
            Change::Erase(handle) => {
                let mut run = vec![handle];
                while let Some(Change::Erase(_)) = changes.peek() {
                    let Some(Change::Erase(handle)) = changes.next() else { break };
                    run.push(handle);
                }
                let done = context.session.remove_entities(run.clone());
                for (handle, done) in run.into_iter().zip(done) {
                    if !done {
                        return Err(format!("the host did not erase object {}", hex(handle)));
                    }
                    handles.push(handle);
                }
            }
            Change::Layer(layer) => {
                let config = layer_config(&layer).map_err(|(_, message)| message)?;
                let known = context.session.document().layers.get(&config.name).is_some();
                let operation = if known {
                    TableOperation::LayerModify { config }
                } else {
                    TableOperation::LayerCreate { config }
                };
                handles.push(context.session.table_operation(operation)?);
            }
        }
    }
    Ok(())
}

fn write_records(
    context: &mut OpContext<'_, '_>,
    handle: Handle,
    records: Records,
) -> Result<(), String> {
    for record in records {
        let app = record.application_name.clone();
        if record.values.is_empty() {
            context.session.remove_record(handle, &app);
        } else if !context.session.write_record(handle, record) {
            return Err(format!("the data of {app:?} is more than a drawing file holds for one object"));
        }
    }
    Ok(())
}

fn layer_config(layer: &LayerDef) -> Result<LayerConfig, Refusal> {
    Ok(LayerConfig {
        name: layer.name.trim().to_owned(),
        color: layer.color.map(color_in).transpose()?,
        linetype: layer.linetype.clone(),
        lineweight: layer.lineweight.map(lineweight_in).transpose()?,
        off: layer.off,
        frozen: layer.frozen,
        locked: layer.locked,
        plottable: layer.plottable,
        transparency: None,
        description: layer.description.clone(),
    })
}

/// `entity` with what `object` gives.
fn updated(
    document: &Document,
    entity: &EntityType,
    object: &DrawingObject,
) -> Result<EntityType, Refusal> {
    let mut new = match &object.shape {
        Some(shape) => shaped(document, Some(entity), shape.clone())?,
        None => entity.clone(),
    };
    set_common(document, &mut new, object)?;
    // The geometry check takes a block reference's attributes for fixed; here
    // they go along with it and get the values given.
    let mut before = entity.clone();
    if let (EntityType::Insert(before), EntityType::Insert(new)) = (&mut before, &new) {
        before.attributes = new.attributes.clone();
    }
    ocs_plugin_api::entity_coverage::validate_entity_mutation(&before, &new)
        .map_err(|message| ("InvalidGeometry", message))?;
    Ok(new)
}

fn set_common(
    document: &Document,
    entity: &mut EntityType,
    object: &DrawingObject,
) -> Result<(), Refusal> {
    if let Some(name) = &object.linetype {
        let special = ["ByLayer", "ByBlock", "Continuous"];
        if document.line_types.get(name).is_none()
            && !special.iter().any(|known| known.eq_ignore_ascii_case(name))
        {
            return Err(("UnknownLinetype", format!("the drawing has no linetype {name:?}")));
        }
    }
    if object.linetype_scale.is_some_and(|scale| !(scale.is_finite() && scale > 0.0)) {
        return Err(invalid("\"linetype_scale\" is above zero"));
    }
    let common = entity.common_mut();
    if let Some(layer) = &object.layer {
        // The layer's own spelling.
        let stored = document.layers.get(layer).map(|layer| layer.name.clone());
        common.layer = stored.unwrap_or_else(|| layer.trim().to_owned());
    }
    if let Some(color) = object.color {
        common.color = color_in(color)?;
        common.color_name = None;
        common.color_book_handle = None;
    }
    if let Some(linetype) = &object.linetype {
        common.linetype = linetype.clone();
    }
    if let Some(scale) = object.linetype_scale {
        common.linetype_scale = scale;
    }
    if let Some(weight) = object.lineweight {
        common.line_weight = lineweight_in(weight)?;
    }
    if let Some(visible) = object.visible {
        common.invisible = !visible;
    }
    Ok(())
}

/// The entity `shape` makes: a new one, or `old` with its geometry replaced
/// and everything the contract does not name kept.
fn shaped(document: &Document, old: Option<&EntityType>, shape: Shape) -> Result<EntityType, Refusal> {
    let kind = shape.kind().to_owned();
    if matches!(shape, Shape::Other { .. } | Shape::Unknown) {
        return Err(("UnsupportedKind", format!("{kind:?} has no geometry a plugin can write")));
    }
    // Old-style polylines are read as polylines and keep their form: their
    // vertices are records of their own.
    if let Some(old) = old {
        if kind_of(old) != kind || matches!(old, EntityType::Polyline2D(_)) {
            return Err((
                "UnsupportedKind",
                format!("the geometry of this {} can't be replaced by a {kind}", old.as_entity().entity_type()),
            ));
        }
    }
    if shape.point_count().is_some_and(|count| count > MAX_POINTS_AT_ONCE) {
        return Err(invalid(format!(
            "more than {MAX_POINTS_AT_ONCE} vertices at once; send the rest with \"append_points\""
        )));
    }
    if let Some(normal) = normal_of(&shape) {
        let length = vector(normal).length();
        if !(length.is_finite() && length > 1e-9) {
            return Err(invalid("\"normal\" is a direction"));
        }
    }
    /// `old`'s entity of the kind, or a new one.
    macro_rules! base {
        ($variant:ident, $new:expr) => {
            match old {
                Some(EntityType::$variant(old)) => old.clone(),
                _ => $new,
            }
        };
    }
    Ok(match shape {
        Shape::Point { at } => {
            let mut point = base!(Point, Point::new());
            point.location = vector(at);
            EntityType::Point(point)
        }
        Shape::Line { start, end } => {
            let mut line = base!(Line, Line::new());
            line.start = vector(start);
            line.end = vector(end);
            EntityType::Line(line)
        }
        Shape::Circle { center, radius, normal } => {
            let mut circle = base!(Circle, Circle::new());
            circle.normal = vector(normal).normalize();
            circle.center = own(center, circle.normal);
            circle.radius = radius;
            EntityType::Circle(circle)
        }
        Shape::Arc { center, radius, start_deg, end_deg, normal } => {
            let mut arc = base!(Arc, Arc::new());
            arc.normal = vector(normal).normalize();
            arc.center = own(center, arc.normal);
            arc.radius = radius;
            arc.start_angle = start_deg.to_radians();
            arc.end_angle = end_deg.to_radians();
            EntityType::Arc(arc)
        }
        Shape::Ellipse { center, major, ratio, start_deg, end_deg, normal } => {
            let mut ellipse = base!(Ellipse, Ellipse::new());
            ellipse.center = vector(center);
            ellipse.major_axis = vector(major);
            ellipse.minor_axis_ratio = ratio;
            ellipse.start_parameter = start_deg.to_radians();
            ellipse.end_parameter = end_deg.to_radians();
            ellipse.normal = vector(normal).normalize();
            EntityType::Ellipse(ellipse)
        }
        Shape::Polyline { vertices, closed, elevation, normal } => {
            let mut line = base!(LwPolyline, LwPolyline::new());
            line.vertices = vertices.into_iter().map(lw_vertex).collect();
            // Each vertex now carries its widths itself.
            line.constant_width = 0.0;
            line.is_closed = closed;
            line.elevation = elevation;
            line.normal = vector(normal).normalize();
            EntityType::LwPolyline(line)
        }
        Shape::Polyline3D { points, closed } => {
            let mut line = base!(Polyline3D, Polyline3D::new());
            let layer = line.common.layer.clone();
            // The vertices that stay keep their records.
            line.vertices.truncate(points.len());
            for (index, point) in points.into_iter().enumerate() {
                match line.vertices.get_mut(index) {
                    Some(vertex) => vertex.position = vector(point),
                    None => line.vertices.push(vertex_3d(vector(point), &layer)),
                }
            }
            line.flags.closed = closed;
            EntityType::Polyline3D(line)
        }
        Shape::Spline { degree, control_points, knots, weights, fit_points, closed } => {
            let control: Vec<Vector3> = control_points.into_iter().map(vector).collect();
            let fit: Vec<Vector3> = fit_points.into_iter().map(vector).collect();
            if control.is_empty() && fit.len() < 2 {
                return Err(invalid("a spline has control points and knots, or two fit points or more"));
            }
            if !control.is_empty() && knots.len() != control.len() + degree as usize + 1 {
                return Err(invalid("a spline has as many knots as control points, plus the degree, plus 1"));
            }
            if !weights.is_empty() && weights.len() != control.len() {
                return Err(invalid("\"weights\" is empty or has one weight per control point"));
            }
            if !(1..=25).contains(&degree) {
                return Err(invalid("a spline's degree is 1 to 25"));
            }
            let mut spline =
                base!(Spline, if control.is_empty() { Spline::from_fit_points(fit.clone()) } else { Spline::new() });
            spline.degree = degree as i32;
            spline.control_points = control;
            spline.knots = knots;
            spline.flags.rational = !weights.is_empty();
            spline.weights = weights;
            spline.fit_points = fit;
            spline.flags.closed = closed;
            EntityType::Spline(spline)
        }
        Shape::Text { at, value, height, rotation_deg, style, anchor, to, width_factor, normal } => {
            check_text(document, &value, height, &style)?;
            let mut text = base!(Text, Text::new());
            let (horizontal, vertical) =
                anchor_in(&anchor).ok_or_else(|| invalid(format!("unknown anchor {anchor:?}")))?;
            let two_points = matches!(anchor.as_str(), "aligned" | "fit");
            if two_points != to.is_some() {
                return Err(invalid("\"to\" is the second point of an aligned or fit text"));
            }
            text.normal = vector(normal).normalize();
            text.insertion_point = own(at, text.normal);
            text.alignment_point = match to {
                Some(to) => Some(own(to, text.normal)),
                None if anchor == "baseline_left" => None,
                None => Some(text.insertion_point),
            };
            text.horizontal_alignment = horizontal;
            text.vertical_alignment = vertical;
            text.value = value;
            text.height = height;
            text.rotation = rotation_deg.to_radians();
            text.style = style;
            text.width_factor = width_factor;
            EntityType::Text(text)
        }
        Shape::Mtext { at, value, height, width, rotation_deg, style, anchor } => {
            check_text(document, &value, height, &style)?;
            let mut text = base!(MText, Box::new(MText::new()));
            text.attachment_point = ATTACHMENTS
                .iter()
                .find(|(name, _)| *name == anchor)
                .ok_or_else(|| invalid(format!("unknown anchor {anchor:?}")))?
                .1;
            let rotation = rotation_deg.to_radians();
            if (rotation - text.rotation).abs() > 1e-12 {
                text.rotation = rotation;
                text.dwg_x_direction = None;
            }
            text.insertion_point = vector(at);
            text.value = value;
            text.height = height;
            text.rectangle_width = width;
            text.style = style;
            EntityType::MText(text)
        }
        Shape::BlockRef { block, at, scale, rotation_deg, normal, attributes } => {
            block_ref(document, old, block, at, scale, rotation_deg, normal, attributes)?
        }
        Shape::Other { .. } | Shape::Unknown => unreachable!("refused above"),
    })
}

#[allow(clippy::too_many_arguments)]
fn block_ref(
    document: &Document,
    old: Option<&EntityType>,
    block: String,
    at: [f64; 3],
    scale: [f64; 3],
    rotation_deg: f64,
    normal: [f64; 3],
    attributes: Vec<BlockAttribute>,
) -> Result<EntityType, Refusal> {
    if !scale.iter().all(|s| s.is_finite() && *s != 0.0) {
        return Err(invalid("a block reference's scale has no zero"));
    }
    let old = match old {
        Some(EntityType::Insert(old)) => Some(old),
        _ => None,
    };
    let mut insert = match old {
        Some(old) if !old.block_name.eq_ignore_ascii_case(&block) => {
            return Err(invalid("a block reference keeps its block; erase it and make another"));
        }
        Some(old) => old.clone(),
        None => {
            let record = document
                .block_records
                .get(&block)
                .filter(|record| !record.is_layout())
                .ok_or_else(|| ("UnknownBlock", format!("the drawing has no block {block:?}")))?;
            Insert::new(record.name.clone(), Vector3::new(0.0, 0.0, 0.0))
        }
    };
    let placed = insert.get_transform();
    let before = (insert.insert_point, insert.rotation, insert.normal, insert.x_scale(), insert.y_scale(), insert.z_scale());
    insert.normal = vector(normal).normalize();
    insert.insert_point = own(at, insert.normal);
    insert.rotation = rotation_deg.to_radians();
    insert.set_scale_unchecked(scale[0], scale[1], scale[2]);
    let after = (insert.insert_point, insert.rotation, insert.normal, insert.x_scale(), insert.y_scale(), insert.z_scale());
    let mut given = attributes;
    let mut take = |tag: &str| {
        let at = given.iter().position(|a| a.tag.eq_ignore_ascii_case(tag))?;
        Some(given.remove(at).value)
    };
    if old.is_some() {
        if before != after {
            // The attributes stand in the world, and go along.
            let origin = placed.apply(Vector3::new(0.0, 0.0, 0.0));
            let back = placed
                .matrix
                .to_matrix3()
                .inverse()
                .ok_or_else(|| invalid("the block reference is flat and can't be placed again"))?;
            let moved = Transform::from_translation(Vector3::new(-origin.x, -origin.y, -origin.z))
                .then(&Transform::from_matrix(document::types::Matrix4::from_matrix3(back)))
                .then(&insert.get_transform());
            for attribute in &mut insert.attributes {
                attribute.apply_transform(&moved);
            }
        }
        for attribute in &mut insert.attributes {
            if let Some(value) = take(&attribute.tag) {
                if value != attribute.get_value() {
                    attribute.set_value(value);
                }
            }
        }
    } else {
        insert.attributes =
            ocs_session::attributes::attributes_from_definitions(document, &insert, |definition| {
                take(&definition.tag)
            });
    }
    match given.first() {
        Some(attribute) => Err(("UnknownAttribute", format!("the block has no attribute {:?}", attribute.tag))),
        None => Ok(EntityType::Insert(insert)),
    }
}

fn normal_of(shape: &Shape) -> Option<[f64; 3]> {
    match shape {
        Shape::Circle { normal, .. }
        | Shape::Arc { normal, .. }
        | Shape::Ellipse { normal, .. }
        | Shape::Polyline { normal, .. }
        | Shape::Text { normal, .. }
        | Shape::BlockRef { normal, .. } => Some(*normal),
        _ => None,
    }
}

fn check_text(document: &Document, value: &str, height: f64, style: &str) -> Result<(), Refusal> {
    if value.is_empty() {
        return Err(invalid("the text is empty"));
    }
    if !(height.is_finite() && height > 0.0) {
        return Err(invalid("\"height\" is above zero"));
    }
    if document.text_styles.get(style).is_none() {
        return Err(("UnknownStyle", format!("the drawing has no text style {style:?}")));
    }
    Ok(())
}

fn lw_vertex([x, y, bulge, start_width, end_width]: [f64; 5]) -> LwVertex {
    let mut vertex = LwVertex::with_bulge(Vector2::new(x, y), bulge);
    vertex.start_width = start_width;
    vertex.end_width = end_width;
    vertex
}

fn vertex_3d(position: Vector3, layer: &str) -> Vertex3DPolyline {
    let mut vertex = Vertex3DPolyline::new(position);
    vertex.layer = layer.to_owned();
    vertex
}

/// The polyline `entity` with `points` at its end.
fn appended(entity: &EntityType, points: &[Vec<f64>]) -> Result<EntityType, Refusal> {
    if points.is_empty() || points.len() > MAX_POINTS_AT_ONCE {
        return Err(invalid(format!("append 1 to {MAX_POINTS_AT_ONCE} points at once")));
    }
    if points.iter().flatten().any(|number| !number.is_finite()) {
        return Err(invalid("a coordinate is no number"));
    }
    match entity {
        EntityType::LwPolyline(line) => {
            let mut line = line.clone();
            for numbers in points {
                let mut point =
                    vertex(numbers).ok_or_else(|| invalid("a polyline vertex has two to five numbers"))?;
                if numbers.len() < 4 {
                    (point[3], point[4]) = (line.constant_width, line.constant_width);
                }
                line.vertices.push(lw_vertex(point));
            }
            Ok(EntityType::LwPolyline(line))
        }
        EntityType::Polyline3D(line) if line.smooth_type == Smooth3D::None => {
            let mut line = line.clone();
            let layer = line.common.layer.clone();
            for numbers in points {
                let &[x, y, z] = numbers.as_slice() else {
                    return Err(invalid("a 3D polyline's point has three numbers"));
                };
                line.vertices.push(vertex_3d(Vector3::new(x, y, z), &layer));
            }
            Ok(EntityType::Polyline3D(line))
        }
        _ => Err(("UnsupportedKind", "points are appended to polylines and 3D polylines".to_owned())),
    }
}

#[cfg(test)]
#[path = "drawing_tests.rs"]
mod tests;
