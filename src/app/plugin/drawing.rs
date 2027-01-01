//! The drawing's objects and layers in the types of the plugin contract
//! (API v90, #5337): the ops `drawing.read@1`, `drawing.layers@1`,
//! `drawing.write@1` and `drawing.records@1`.
//!
//! This is the one place where the contract's types
//! ([`ocs_plugin_api::drawing`]) meet the codec's. When the codec changes, the
//! translation here follows and the JSON form stays.

use document::entities::{
    Arc, AttachmentPoint, BoundaryEdge, BoundaryPath, Circle, Ellipse, Face3D, Hatch, HatchPattern,
    HatchPatternLine, HatchPatternType, ImageDisplayFlags, Insert, InvisibleEdgeFlags, Line,
    LwPolyline, LwVertex, MText, Mesh, MeshFace, Point, Polyline3D, PolylineEdge, RasterImage,
    SmoothSurfaceType, Solid, Spline, Text, TextHorizontalAlignment, TextVerticalAlignment,
    Vertex3DPolyline, VertexFlags, Viewport,
};
use document::entities::polyline3d::SmoothSurfaceType as Smooth3D;
use document::objects::{ObjectType, XRecordEntry, XRecordValue, XRecordValueType};
use document::types::{Color, LineWeight, Matrix3, Transform, Transparency, Vector2, Vector3};
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::{Document, Entity, EntityType, Handle};
use ocs_plugin_api::drawing::{
    BlockAttribute, CAP_DRAWING_WRITE, DataRecord, DataValue, DrawingChange, DrawingObject,
    DrawingPage, DrawingQuery, Inherited, LayerDef, MAX_MESH_AT_ONCE, MAX_POINTS_AT_ONCE,
    ObjectColor, ObjectLineweight, ObjectTransparency, PatternLine, RecordEntry, RecordPage,
    RecordQuery, RecordValue, Shape, TextMask, vertex,
};
use ocs_plugin_api::host::{HostApi, LayerConfig, TableOperation};
use ocs_plugin_api::ops::{
    self, MAX_OP_JSON_BYTES, OpItemOutcome, OpItemResult, OpRequest, OpResponse, OpUndoStep,
};
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::app::plugin_host::record_root;

use super::grants::ReadBudget;
use super::ops::OpContext;
use super::reads::{applied_charged, named_grant, parse_handle, parsed_args, refused, serve_budgeted};
use super::writes::{
    UndoPlan, capability_granted, join_step, next_step_id, undo_plan,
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
/// polyline, hatch or mesh the vertices from `from` on, and of anything else that is too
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
        transparency: Some(transparency_out(common.transparency)),
        visible: Some(!common.invisible),
        shape: Some(shape_of(document, entity).unwrap_or_else(other)),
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
        records: Vec::new(),
        points_total: None,
    };
    if let Some(shape) = &mut object.shape {
        let (total, at_once) = (shape.point_count().unwrap_or(0), shape.points_at_once());
        if total > at_once || from > 0 {
            shape.keep_points(from, at_once);
            object.points_total = (total > 0).then_some(total as u32);
        }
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
///
/// A layout's own sheet viewport (id 1) is no view a plugin could change.
fn kind_of(entity: &EntityType) -> &'static str {
    match entity {
        EntityType::Point(_) => "point",
        EntityType::Line(_) => "line",
        EntityType::Circle(_) => "circle",
        EntityType::Arc(_) => "arc",
        EntityType::Ellipse(_) => "ellipse",
        EntityType::LwPolyline(_) => "polyline",
        EntityType::Polyline2D(_) => "polyline",
        EntityType::Polyline3D(line) if line.smooth_type == Smooth3D::None => "polyline3d",
        EntityType::Spline(_) => "spline",
        EntityType::Text(_) => "text",
        EntityType::MText(_) => "mtext",
        EntityType::Insert(_) => "block_ref",
        EntityType::Hatch(hatch) if hatch_loops(hatch).is_some() => "hatch",
        EntityType::Mesh(_) | EntityType::PolyfaceMesh(_) => "mesh",
        EntityType::Face3D(_) => "face3d",
        EntityType::Solid(_) => "solid",
        EntityType::RasterImage(_) => "image",
        EntityType::Viewport(viewport) if viewport.id != 1 => "viewport",
        _ => entity.as_entity().entity_type(),
    }
}

/// The vertices an old-style polyline is drawn with: a fitted one also stores
/// its frame.
fn drawn_vertices(line: &document::entities::Polyline2D) -> impl Iterator<Item = &document::entities::Vertex2D> {
    let fitted = line.smooth_surface != SmoothSurfaceType::None || line.flags.is_spline_fit();
    let frame = VertexFlags::SPLINE_CONTROL;
    line.vertices.iter().filter(move |v| !fitted || v.flags.bits() & frame.bits() == 0)
}

/// A hatch's loops as vertices with bulges; `None` with an edge that is
/// neither a line nor a circular arc.
fn hatch_loops(hatch: &Hatch) -> Option<Vec<Vec<[f64; 3]>>> {
    hatch.paths.iter().map(loop_of).collect()
}

fn loop_of(path: &BoundaryPath) -> Option<Vec<[f64; 3]>> {
    let mut out: Vec<[f64; 3]> = Vec::new();
    for edge in &path.edges {
        match edge {
            BoundaryEdge::Polyline(line) => out.extend(line.vertices.iter().map(|v| [v.x, v.y, v.z])),
            BoundaryEdge::Line(line) => out.push([line.start.x, line.start.y, 0.0]),
            BoundaryEdge::CircularArc(arc) => {
                // A clockwise edge runs from its negated start angle.
                let sign = if arc.counter_clockwise { 1.0 } else { -1.0 };
                let turn = std::f64::consts::TAU;
                let sweep = (arc.end_angle - arc.start_angle).rem_euclid(turn);
                let sweep = if sweep < 1e-9 { turn } else { sweep };
                // In halves: a bulge says no whole turn.
                for half in 0..2 {
                    let angle = sign * (arc.start_angle + sweep / 2.0 * f64::from(half));
                    let at = arc.center + Vector2::new(angle.cos(), angle.sin()) * arc.radius;
                    out.push([at.x, at.y, sign * (sweep / 8.0).tan()]);
                }
            }
            BoundaryEdge::EllipticArc(_) | BoundaryEdge::Spline(_) => return None,
        }
    }
    Some(out)
}

/// The lines of a hatch's pattern at scale 1 and angle 0; the drawing holds
/// them scaled and turned.
fn pattern_lines(hatch: &Hatch) -> Vec<PatternLine> {
    if hatch.is_solid {
        return Vec::new();
    }
    let mut pattern = hatch.pattern.clone();
    pattern.update(Vector2::new(0.0, 0.0), -hatch.pattern_angle, 1.0);
    let scale = if hatch.pattern_scale.abs() > f64::EPSILON { 1.0 / hatch.pattern_scale } else { 1.0 };
    pattern.update(Vector2::new(0.0, 0.0), 0.0, scale);
    let line = |line: &HatchPatternLine| PatternLine {
        angle_deg: line.angle.to_degrees(),
        base: [line.base_point.x, line.base_point.y],
        offset: [line.offset.x, line.offset.y],
        dashes: line.dash_lengths.clone(),
    };
    pattern.lines.iter().map(line).collect()
}

/// A polyface mesh's faces, their indices from 0.
fn polyface_faces(mesh: &document::entities::PolyfaceMesh) -> Vec<Vec<u32>> {
    let index = |i: i16| u32::from(i.unsigned_abs()).checked_sub(1);
    mesh.faces.iter().map(|f| [f.index1, f.index2, f.index3, f.index4].into_iter().filter_map(index).collect()).collect()
}

fn image_file(document: &Document, image: &RasterImage) -> String {
    match image.definition_handle.and_then(|handle| document.objects.get(&handle)) {
        Some(ObjectType::ImageDefinition(definition)) if image.file_path.is_empty() => definition.file_name.clone(),
        _ => image.file_path.clone(),
    }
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

fn shape_of(document: &Document, entity: &EntityType) -> Option<Shape> {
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
        EntityType::Polyline2D(line) => Shape::Polyline {
            vertices: drawn_vertices(line)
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
        EntityType::Text(text) => text_shape(text),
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
            mask: (text.background_fill_flags & 0x03 != 0).then(|| TextMask {
                on: true,
                // Bit 2 fills with the drawing's own background.
                color: color_out(text.background_color).filter(|_| text.background_fill_flags & 0x02 == 0),
                scale: text.background_scale,
            }),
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
        EntityType::Hatch(hatch) => Shape::Hatch {
            loops: hatch_loops(hatch)?,
            pattern: if hatch.is_solid { "SOLID".to_owned() } else { hatch.pattern.name.clone() },
            lines: pattern_lines(hatch),
            scale: hatch.pattern_scale,
            angle_deg: hatch.pattern_angle.to_degrees(),
            elevation: hatch.elevation,
            normal: xyz(hatch.normal),
        },
        EntityType::Mesh(mesh) => Shape::Mesh {
            vertices: mesh.vertices.iter().copied().map(xyz).collect(),
            faces: mesh.faces.iter().map(|f| f.vertices.iter().map(|i| *i as u32).collect()).collect(),
        },
        EntityType::PolyfaceMesh(mesh) => Shape::Mesh {
            vertices: mesh.vertices.iter().map(|v| xyz(v.location)).collect(),
            faces: polyface_faces(mesh),
        },
        EntityType::Face3D(face) => face_shape(face),
        EntityType::Solid(solid) => {
            // Stored zigzag; the contract goes round.
            let mut corners = vec![solid.first_corner, solid.second_corner, solid.fourth_corner, solid.third_corner];
            if solid.fourth_corner == solid.third_corner {
                corners.pop();
            }
            Shape::Solid {
                corners: corners.into_iter().map(|p| world(p, solid.normal)).collect(),
                normal: xyz(solid.normal),
            }
        }
        EntityType::RasterImage(image) => Shape::Image {
            file: image_file(document, image),
            at: xyz(image.insertion_point),
            u: xyz(image.u_vector * image.size.x),
            v: xyz(image.v_vector * image.size.y),
            size_px: [image.size.x, image.size.y],
            fade: image.fade,
            transparent: image.flags.contains(ImageDisplayFlags::TRANSPARENCY_ON),
        },
        EntityType::Viewport(viewport) if viewport.id != 1 => Shape::Viewport {
            center: xyz(viewport.center),
            width: viewport.width,
            height: viewport.height,
            target: xyz(viewport.view_target),
            view_center: [viewport.view_center.x, viewport.view_center.y],
            view_height: viewport.view_height,
            twist_deg: viewport.twist_angle.to_degrees(),
            direction: xyz(viewport.view_direction),
            locked: viewport.is_locked(),
            on: viewport.is_on(),
        },
        _ => return None,
    })
}

fn text_shape(text: &Text) -> Shape {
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

fn face_shape(face: &Face3D) -> Shape {
    let mut corners = vec![face.first_corner, face.second_corner, face.third_corner, face.fourth_corner];
    let hidden = |edge: u8| face.invisible_edges.bits() & (1 << edge) != 0;
    let mut hidden_edges: Vec<bool> = (0..4).map(hidden).collect();
    if face.fourth_corner == face.third_corner {
        corners.pop();
        hidden_edges.remove(2);
    } else if face.fourth_corner == face.first_corner {
        corners.pop();
        hidden_edges.pop();
    }
    if !hidden_edges.contains(&true) {
        hidden_edges.clear();
    }
    Shape::Face3d { corners: corners.into_iter().map(xyz).collect(), hidden_edges }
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

pub(super) fn lineweight_in(weight: ObjectLineweight) -> Result<LineWeight, Refusal> {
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

fn transparency_out(transparency: Transparency) -> ObjectTransparency {
    match transparency {
        Transparency::ByLayer => ObjectTransparency::Named(Inherited::ByLayer),
        Transparency::ByBlock => ObjectTransparency::Named(Inherited::ByBlock),
        Transparency::Explicit(_) => ObjectTransparency::Percent(transparency.as_percent_points()),
    }
}

fn transparency_in(transparency: ObjectTransparency) -> Result<Transparency, Refusal> {
    Ok(match transparency {
        ObjectTransparency::Named(Inherited::ByLayer) => Transparency::ByLayer,
        ObjectTransparency::Named(Inherited::ByBlock) => Transparency::ByBlock,
        ObjectTransparency::Percent(percent) if (0.0..=90.0).contains(&percent) => {
            Transparency::from_percent_points(percent)
        }
        _ => return Err(invalid("\"transparency\" is 0 to 90 percent, \"bylayer\" or \"byblock\"")),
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

// ------------------------------------------------------------------ records

/// Serves `drawing.records@1`: the XRecords of one dictionary by name, a page
/// at a time, of the drawing the plugin is called on or another open one.
pub(crate) fn records(
    context: &mut OpContext<'_, '_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    let own = context.session.tab_id();
    let (drawings, grants, generation) = context.session.open_drawings();
    let drawing = |tab_id: u64| {
        let found = drawings.iter().find(|(id, ..)| *id == tab_id);
        found.map(|&(_, document, revision)| (document, revision)).ok_or_else(|| {
            ("UnknownDrawing", format!("no drawing is open in tab {tab_id}"))
        })
    };
    let (document, revision) = drawing(own).map_err(|(_, message)| message)?;
    let mut budget = ReadBudget::new(context.plugin_id, generation, grants);
    serve_budgeted(document, revision, &mut budget, request, |_, _, budget, args| {
        let mut map = match parsed_args(args) {
            Ok(map) => map,
            Err(outcome) => return outcome,
        };
        let grant = match named_grant(budget, &map) {
            Ok(grant) => grant,
            Err(outcome) => return outcome,
        };
        map.remove("grant_id");
        let page = strict::<RecordQuery>(&Value::Object(map)).and_then(|query| {
            let (document, revision) = drawing(query.tab_id.unwrap_or(own))?;
            record_page(document, revision, &query)
        });
        match page {
            Ok(page) => applied_charged(budget, &grant, page.records.len() as u64, json!(page)),
            Err(refusal) => rejected(refusal),
        }
    })
}

/// The dictionary at `path` from `root`; `None` when it, or one on the way, is
/// not there.
fn dictionary_at<'d>(
    document: &'d Document,
    root: Option<Handle>,
    path: &[String],
) -> Option<&'d document::objects::Dictionary> {
    let dictionary = |handle: Handle| match document.objects.get(&handle) {
        Some(ObjectType::Dictionary(dictionary)) => Some(dictionary),
        _ => None,
    };
    let root = dictionary(root?)?;
    path.iter().try_fold(root, |at, name| dictionary(at.get(name.trim())?))
}

fn record_page(document: &Document, revision: u64, query: &RecordQuery) -> Result<RecordPage, Refusal> {
    let mut page = RecordPage { rev: revision, ..RecordPage::default() };
    let owner = query.owner.as_deref().map(handle_of).transpose()?;
    if owner.is_some_and(|owner| document.get_entity(owner).is_none()) {
        return Err(unknown_object(owner.unwrap_or(Handle::NULL)));
    }
    let root = record_root(document, owner.unwrap_or(Handle::NULL));
    let Some(dictionary) = dictionary_at(document, root, &query.path) else {
        return Ok(page);
    };
    let key = |name: &str| (name.to_uppercase(), name.to_owned());
    let mut found = Vec::new();
    for (name, handle) in &dictionary.entries {
        match document.objects.get(handle) {
            Some(ObjectType::XRecord(record)) => found.push((name, *handle, record)),
            Some(ObjectType::Dictionary(_)) if query.after.is_none() && query.names.is_none() => {
                page.dictionaries.push(name.clone());
            }
            _ => {}
        }
    }
    let after = query.after.as_deref().map(key);
    found.retain(|(name, ..)| {
        after.as_ref().is_none_or(|after| key(name) > *after)
            && query.names.as_ref().is_none_or(|names| names.iter().any(|n| n.trim().eq_ignore_ascii_case(name)))
    });
    found.sort_by_cached_key(|(name, ..)| key(name));
    page.dictionaries.sort_by_cached_key(|name| key(name));

    let from = query.entries_from.unwrap_or(0) as usize;
    let mut bytes = json!(page).to_string().len() + ENVELOPE_BYTES;
    if bytes > MAX_OP_JSON_BYTES {
        return Err(("AnswerTooLarge", "the dictionary holds more dictionaries than one answer names".to_owned()));
    }
    for (index, (name, handle, record)) in found.iter().enumerate() {
        let mut row = DataRecord {
            owner: owner.map(hex),
            path: query.path.clone(),
            name: (*name).clone(),
            handle: Some(hex(*handle)),
            ..DataRecord::default()
        };
        // Room for the row's own frame and the total.
        bytes += json!(row).to_string().len() + 32;
        let mut full = bytes > MAX_OP_JSON_BYTES;
        if !query.list_only && !full {
            for entry in record.entries.iter().skip(from) {
                let entry = entry_out(entry);
                let size = json!(entry).to_string().len() + 1;
                if bytes + size > MAX_OP_JSON_BYTES {
                    full = true;
                    break;
                }
                bytes += size;
                row.entries.push(entry);
            }
        }
        if full && index > 0 {
            page.next = Some(found[index - 1].0.clone());
            break;
        }
        // The first record of a page may come in part.
        if full && row.entries.is_empty() {
            return Err(("AnswerTooLarge", format!("a value of record {name:?} is more than one answer holds")));
        }
        if full || from > 0 {
            row.entries_total = Some(record.entries.len() as u32);
        }
        page.records.push(row);
        if full {
            page.next = (found.len() > 1).then(|| (*name).clone());
            break;
        }
    }
    Ok(page)
}

fn entry_out(entry: &XRecordEntry) -> RecordEntry {
    // JSON has no number for these.
    let real = |n: f64| if n.is_finite() { n } else { 0.0 };
    let value = match &entry.value {
        XRecordValue::String(text) => RecordValue::Text(text.clone()),
        XRecordValue::Double(n) => RecordValue::Real(real(*n)),
        XRecordValue::Int16(n) => RecordValue::Int16(*n),
        XRecordValue::Int32(n) => RecordValue::Int32(*n),
        XRecordValue::Int64(n) => RecordValue::Int64(*n),
        XRecordValue::Byte(n) => RecordValue::Byte(*n),
        XRecordValue::Bool(on) => RecordValue::Bool(*on),
        XRecordValue::Handle(handle) => RecordValue::Handle(hex(*handle)),
        XRecordValue::Point3D(x, y, z) => RecordValue::Point([real(*x), real(*y), real(*z)]),
        XRecordValue::Chunk(bytes) => RecordValue::Bytes(bytes.clone()),
    };
    RecordEntry { code: entry.code, value }
}

/// An entry as the drawing stores it. The code alone says in a file what kind
/// of value follows, so a value of another kind would read back as nonsense.
fn entry_in(entry: &RecordEntry) -> Result<XRecordEntry, Refusal> {
    use XRecordValueType as T;
    let kind = T::from_code(entry.code);
    let value = match (&entry.value, kind) {
        (RecordValue::Text(text), T::String) => XRecordValue::String(text.clone()),
        (RecordValue::Real(n), T::Double) if n.is_finite() => XRecordValue::Double(*n),
        (RecordValue::Int16(n), T::Int16) => XRecordValue::Int16(*n),
        (RecordValue::Int32(n), T::Int32) => XRecordValue::Int32(*n),
        (RecordValue::Int64(n), T::Int64) => XRecordValue::Int64(*n),
        (RecordValue::Byte(n), T::Byte) => XRecordValue::Byte(*n),
        (RecordValue::Bool(on), T::Bool) => XRecordValue::Bool(*on),
        (RecordValue::Handle(text), T::Handle | T::ObjectId) => XRecordValue::Handle(handle_of(text)?),
        (RecordValue::Point([x, y, z]), T::Point3D) if [x, y, z].iter().all(|n| n.is_finite()) => {
            XRecordValue::Point3D(*x, *y, *z)
        }
        (RecordValue::Bytes(bytes), T::Chunk) if bytes.len() <= 255 => XRecordValue::Chunk(bytes.clone()),
        (RecordValue::Bytes(_), T::Chunk) => return Err(invalid("an entry holds at most 255 bytes; use several")),
        _ => {
            return Err(invalid(format!("the group code {} does not hold {}", entry.code, json!(entry.value))));
        }
    };
    if !(1..=369).contains(&entry.code) || matches!(entry.code, 5 | 105) {
        return Err(invalid(format!("the group code {} is not free for a record's values", entry.code)));
    }
    Ok(XRecordEntry { code: entry.code, value })
}

// ------------------------------------------------------------------ writing

/// A change that was checked against the drawing as it is.
enum Change {
    Create(Box<EntityType>, Data),
    Update(Handle, Box<DrawingObject>, Data),
    /// More of the object: points, loops, or vertices and faces.
    Append(Handle, More),
    Record(RecordWrite),
    Erase(Handle),
    Layer(Box<LayerDef>),
}

/// What is written with an object: its extended data, and records of its own
/// dictionary.
struct Data {
    xdata: Vec<ExtendedDataRecord>,
    records: Vec<RecordWrite>,
}

enum More {
    Points(Vec<Vec<f64>>),
    Loops(Vec<Vec<[f64; 3]>>),
    Mesh(Vec<[f64; 3]>, Vec<Vec<u32>>),
}

struct RecordWrite {
    /// The object whose dictionary holds the record; null for the drawing.
    owner: Handle,
    path: Vec<String>,
    name: String,
    change: RecordChange,
}

enum RecordChange {
    Set(Vec<XRecordEntry>),
    Append(Vec<XRecordEntry>),
    Erase,
}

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
        join_step(context.session)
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
    /// The vertices of the meshes the items before went on with.
    meshes: FxHashMap<Handle, usize>,
    /// The records the items before wrote (true) or took away, by owner, path
    /// and name in upper case.
    records: FxHashMap<Vec<String>, bool>,
}

impl Checker {
    fn new(context: &OpContext<'_, '_>) -> Self {
        Self {
            spaces: context.session.space_names(),
            new_layers: FxHashSet::default(),
            erased: FxHashSet::default(),
            meshes: FxHashMap::default(),
            records: FxHashMap::default(),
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
                if matches!(shape, Shape::Viewport { .. }) {
                    let layout = object.space.as_ref().ok_or_else(|| invalid("a new viewport names its layout in \"space\""))?;
                    let block = space_block(document, &self.spaces, layout)?;
                    if !document.block_records.iter().any(|r| r.handle == block && r.is_paper_space()) {
                        return Err(invalid("a viewport stands on a layout"));
                    }
                }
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
                Change::Create(Box::new(entity), self.data(context, &object, Handle::NULL)?)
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
                let data = self.data(context, &object, handle)?;
                Change::Update(handle, Box::new(object), data)
            }
            DrawingChange::AppendPoints { handle, points } => {
                let handle = handle_of(&handle)?;
                let more = More::Points(points);
                tail_of(self.writable(document, handle)?, &more)?;
                Change::Append(handle, more)
            }
            DrawingChange::AppendLoops { handle, loops } => {
                let handle = handle_of(&handle)?;
                let more = More::Loops(loops);
                tail_of(self.writable(document, handle)?, &more)?;
                Change::Append(handle, more)
            }
            DrawingChange::AppendMesh { handle, vertices, faces } => {
                let handle = handle_of(&handle)?;
                let entity = self.writable(document, handle)?;
                let EntityType::Mesh(mesh) = entity else {
                    return Err(("UnsupportedKind", "vertices and faces are appended to meshes".to_owned()));
                };
                let count = self.meshes.entry(handle).or_insert(mesh.vertices.len());
                check_mesh(&vertices, &faces, *count + vertices.len())?;
                *count += vertices.len();
                Change::Append(handle, More::Mesh(vertices, faces))
            }
            DrawingChange::Record(record) => {
                Change::Record(self.record(document, &record, RecordChange::Set)?)
            }
            DrawingChange::AppendRecord(record) => {
                Change::Record(self.record(document, &record, RecordChange::Append)?)
            }
            DrawingChange::EraseRecord { owner, path, name } => {
                let record = DataRecord { owner, path, name, ..DataRecord::default() };
                Change::Record(self.record(document, &record, |_| RecordChange::Erase)?)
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

    /// A record's change, when its dictionary and name are free for one and it
    /// is there for a change that needs it.
    fn record(
        &mut self,
        document: &Document,
        record: &DataRecord,
        change: impl FnOnce(Vec<XRecordEntry>) -> RecordChange,
    ) -> Result<RecordWrite, Refusal> {
        let owner = match &record.owner {
            Some(owner) => {
                let owner = handle_of(owner)?;
                self.writable(document, owner)?;
                owner
            }
            None => Handle::NULL,
        };
        self.record_of(document, owner, record_root(document, owner), record, change)
    }

    /// [`Self::record`] for `owner`, whose dictionary is `root`; `None` when it
    /// has none yet.
    fn record_of(
        &mut self,
        document: &Document,
        owner: Handle,
        root: Option<Handle>,
        record: &DataRecord,
        change: impl FnOnce(Vec<XRecordEntry>) -> RecordChange,
    ) -> Result<RecordWrite, Refusal> {
        use crate::app::symbol_names::validated_symbol_name;
        let path = record.path.iter().map(|name| validated_symbol_name(name, "a dictionary name"));
        let path = path.collect::<Result<Vec<_>, _>>().map_err(invalid)?;
        let name = validated_symbol_name(&record.name, "a record name").map_err(invalid)?;
        let entries = record.entries.iter().map(entry_in).collect::<Result<Vec<_>, _>>()?;
        let stored = |path: &[String], name: &str| {
            dictionary_at(document, root, path)?.get(name).and_then(|handle| document.objects.get(&handle))
        };
        for depth in 0..path.len() {
            if !matches!(stored(&path[..depth], &path[depth]), None | Some(ObjectType::Dictionary(_))) {
                return Err(("NameTaken", format!("{:?} is no dictionary", path[depth])));
            }
        }
        let there = match stored(&path, &name) {
            None => false,
            Some(ObjectType::XRecord(_)) => true,
            Some(_) => return Err(("NameTaken", format!("{name:?} is another object of the drawing"))),
        };
        let key: Vec<String> = [&hex(owner)].into_iter().chain(&path).chain([&name]).map(|name| name.to_uppercase()).collect();
        let there = self.records.get(&key).copied().unwrap_or(there);
        let change = change(entries);
        if !there && !matches!(change, RecordChange::Set(_)) {
            return Err(("UnknownRecord", format!("the drawing has no record {name:?} there")));
        }
        self.records.insert(key, !matches!(change, RecordChange::Erase));
        Ok(RecordWrite { owner, path, name, change })
    }

    /// The object `handle`, when a write may change it.
    fn writable<'d>(&self, document: &'d Document, handle: Handle) -> Result<&'d EntityType, Refusal> {
        let entity = document
            .get_entity(handle)
            .filter(|_| !self.erased.contains(&handle))
            .ok_or_else(|| unknown_object(handle))?;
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

    /// The object's extended data, passed by the schemas the plugins declare
    /// for theirs, and its records. `handle` is null for a new object.
    fn data(
        &mut self,
        context: &mut OpContext<'_, '_>,
        object: &DrawingObject,
        handle: Handle,
    ) -> Result<Data, Refusal> {
        // A new object has no records yet: what the items before wrote in the
        // drawing's dictionary, or with another new object, is not its own.
        let before = handle.is_null().then(|| std::mem::take(&mut self.records));
        let mut records = Vec::with_capacity(object.records.len());
        for record in &object.records {
            if record.owner.is_some() {
                return Err(invalid("a record in \"records\" is the object's; leave its \"owner\" out"));
            }
            let document = context.session.document();
            let root = (!handle.is_null()).then(|| record_root(document, handle)).flatten();
            records.push(self.record_of(document, handle, root, record, RecordChange::Set)?);
        }
        if let Some(before) = before {
            self.records = before;
        }
        let xdata = object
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
            .collect::<Result<Vec<_>, Refusal>>()?;
        Ok(Data { xdata, records })
    }
}

fn unknown_object(handle: Handle) -> Refusal {
    ("UnknownHandle", format!("the drawing has no object {}", hex(handle)))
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
            Change::Create(entity, first) => {
                let mut entities = vec![*entity];
                let mut data = vec![first];
                while let Some(Change::Create(..)) = changes.peek() {
                    let Some(Change::Create(entity, next)) = changes.next() else { break };
                    entities.push(*entity);
                    data.push(next);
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
                for (handle, data) in made.into_iter().zip(data) {
                    if handle.is_null() {
                        return Err("the host did not take a new object".to_owned());
                    }
                    write_data(context, handle, data)?;
                    handles.push(handle);
                }
            }
            Change::Update(handle, object, data) => {
                let mut run = vec![(handle, *object, data)];
                while let Some(Change::Update(next, ..)) = changes.peek() {
                    if run.iter().any(|(handle, ..)| handle == next) {
                        break;
                    }
                    let Some(Change::Update(handle, object, data)) = changes.next() else { break };
                    run.push((handle, *object, data));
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
                    attributes.extend(changed.cloned().map(|v| EntityType::AttributeEntity(Box::new(v))));
                    new.attributes = old.attributes.clone();
                }
                let done = context.session.update_entities(entities);
                if !context.session.update_entities(attributes).into_iter().all(|done| done) {
                    return Err("the host did not change an attribute".to_owned());
                }
                for ((handle, _, data), done) in run.into_iter().zip(done) {
                    if !done {
                        return Err(format!("the host did not change object {}", hex(handle)));
                    }
                    write_data(context, handle, data)?;
                    handles.push(handle);
                }
            }
            Change::Append(handle, more) => {
                let entity = context.session.document().get_entity(handle).ok_or("an object is gone")?;
                let mut entity = entity.clone();
                append(&mut entity, &more).map_err(|(_, message)| message)?;
                let mut count = 1;
                // The parts of one long object are drawn once.
                while let Some(Change::Append(next, more)) = changes.peek() {
                    if *next != handle {
                        break;
                    }
                    append(&mut entity, more).map_err(|(_, message)| message)?;
                    changes.next();
                    count += 1;
                }
                if !context.session.update_entity(entity) {
                    return Err(format!("the host did not change object {}", hex(handle)));
                }
                handles.extend(std::iter::repeat_n(handle, count));
            }
            Change::Record(record) => handles.push(write_data_record(context, record)?),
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

/// Writes one XRecord inside the open undo group and gives its handle.
fn write_data_record(context: &mut OpContext<'_, '_>, record: RecordWrite) -> Result<Handle, String> {
    let RecordWrite { owner, path, name, change } = record;
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    let session = &mut *context.session;
    match change {
        RecordChange::Erase => session.delete_xrecord_of(owner, &path, &name).map(|record| record.handle),
        RecordChange::Append(mut more) => {
            let mut entries = session.read_xrecord_of(owner, &path, &name)?;
            entries.append(&mut more);
            session.update_xrecord_of(owner, &path, &name, entries)
        }
        RecordChange::Set(entries) => match session.read_xrecord_of(owner, &path, &name) {
            Ok(_) => session.update_xrecord_of(owner, &path, &name, entries),
            Err(_) => session.create_xrecord_of(owner, &path, &name, entries),
        },
    }
}

fn write_data(context: &mut OpContext<'_, '_>, handle: Handle, data: Data) -> Result<(), String> {
    for record in data.xdata {
        let app = record.application_name.clone();
        if record.values.is_empty() {
            context.session.remove_record(handle, &app);
        } else if !context.session.write_record(handle, record) {
            return Err(format!("the data of {app:?} is more than a drawing file holds for one object"));
        }
    }
    for record in data.records {
        write_data_record(context, RecordWrite { owner: handle, ..record })?;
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
        // What a read gave changes nothing, also not the last digit.
        Some(shape) if shape_of(document, entity).as_ref() != Some(shape) => {
            shaped(document, Some(entity), shape.clone())?
        }
        _ => entity.clone(),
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
    if let Some(transparency) = object.transparency {
        // The percent it already has is not rounded over the stored value.
        if transparency_out(common.transparency) != transparency {
            common.transparency = transparency_in(transparency)?;
        }
    }
    if let Some(visible) = object.visible {
        common.invisible = !visible;
    }
    Ok(())
}

/// What holds for a shape of any kind before it is made into an entity.
fn check_shape(old: Option<&EntityType>, shape: &Shape, kind: &str) -> Result<(), Refusal> {
    // Old-style polylines and polyface meshes keep their form: their vertices
    // are records of their own.
    if let Some(old) = old {
        if kind_of(old) != kind || matches!(old, EntityType::Polyline2D(_) | EntityType::PolyfaceMesh(_)) {
            return Err((
                "UnsupportedKind",
                format!("the geometry of this {} can't be replaced by a {kind}", old.as_entity().entity_type()),
            ));
        }
    }
    let at_once = shape.points_at_once();
    if shape.point_count().is_some_and(|count| count > at_once) {
        return Err(invalid(format!(
            "more than {at_once} vertices at once; send the rest with \"append_points\", \
             \"append_loops\" or \"append_mesh\""
        )));
    }
    if let Some(normal) = normal_of(shape) {
        let length = vector(normal).length();
        if !(length.is_finite() && length > 1e-9) {
            return Err(invalid("\"normal\" is a direction"));
        }
    }
    Ok(())
}

/// `old`'s entity of the kind, or a new one.
macro_rules! base {
    ($old:expr, $variant:ident, $new:expr) => {
        match $old {
            Some(EntityType::$variant(old)) => old.clone(),
            _ => $new,
        }
    };
}

/// The entity `shape` makes: a new one, or `old` with its geometry replaced
/// and everything the contract does not name kept.
fn shaped(document: &Document, old: Option<&EntityType>, shape: Shape) -> Result<EntityType, Refusal> {
    let kind = shape.kind().to_owned();
    if matches!(shape, Shape::Other { .. } | Shape::Unknown) {
        return Err(("UnsupportedKind", format!("{kind:?} has no geometry a plugin can write")));
    }
    check_shape(old, &shape, &kind)?;
    Ok(match shape {
        Shape::Point { at } => {
            let mut point = base!(old, Point, Point::new());
            point.location = vector(at);
            EntityType::Point(point)
        }
        Shape::Line { start, end } => {
            let mut line = base!(old, Line, Line::new());
            line.start = vector(start);
            line.end = vector(end);
            EntityType::Line(line)
        }
        Shape::Circle { center, radius, normal } => {
            let mut circle = base!(old, Circle, Circle::new());
            circle.normal = vector(normal).normalize();
            circle.center = own(center, circle.normal);
            circle.radius = radius;
            EntityType::Circle(circle)
        }
        Shape::Arc { center, radius, start_deg, end_deg, normal } => {
            let mut arc = base!(old, Arc, Arc::new());
            arc.normal = vector(normal).normalize();
            arc.center = own(center, arc.normal);
            arc.radius = radius;
            arc.start_angle = start_deg.to_radians();
            arc.end_angle = end_deg.to_radians();
            EntityType::Arc(arc)
        }
        Shape::Ellipse { center, major, ratio, start_deg, end_deg, normal } => {
            let mut ellipse = base!(old, Ellipse, Box::new(Ellipse::new()));
            ellipse.center = vector(center);
            ellipse.major_axis = vector(major);
            ellipse.minor_axis_ratio = ratio;
            ellipse.start_parameter = start_deg.to_radians();
            ellipse.end_parameter = end_deg.to_radians();
            ellipse.normal = vector(normal).normalize();
            EntityType::Ellipse(ellipse)
        }
        Shape::Polyline { vertices, closed, elevation, normal } => {
            polyline_2d(old, vertices, closed, elevation, normal)
        }
        Shape::Polyline3D { points, closed } => polyline_3d(old, points, closed),
        Shape::Spline { degree, control_points, knots, weights, fit_points, closed } => {
            spline_of(old, degree, control_points, knots, weights, fit_points, closed)?
        }
        Shape::Text { at, value, height, rotation_deg, style, anchor, to, width_factor, normal } => {
            check_text(document, &value, height, &style)?;
            let mut text = base!(old, Text, Box::new(Text::new()));
            set_text_place(&mut text, at, &anchor, to, normal)?;
            text.value = value;
            text.height = height;
            text.rotation = rotation_deg.to_radians();
            text.style = style;
            text.width_factor = width_factor;
            EntityType::Text(text)
        }
        Shape::Mtext { at, value, height, width, rotation_deg, style, anchor, mask } => {
            check_text(document, &value, height, &style)?;
            let mut text = base!(old, MText, Box::new(MText::new()));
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
            if let Some(mask) = mask {
                set_mask(&mut text, mask)?;
            }
            EntityType::MText(text)
        }
        Shape::BlockRef { block, at, scale, rotation_deg, normal, attributes } => {
            block_ref(document, old, block, at, scale, rotation_deg, normal, attributes)?
        }
        Shape::Hatch { loops, pattern, lines, scale, angle_deg, elevation, normal } => {
            let mut hatch = base!(old, Hatch, Box::new(Hatch::new()));
            let same_loops = old.is_some() && hatch_loops(&hatch).as_ref() == Some(&loops);
            if !same_loops {
                hatch.paths = loops.iter().map(|one| path_of(one)).collect::<Result<_, _>>()?;
                // The outlines the hatch followed are not what it has now.
                hatch.is_associative = false;
                hatch.seed_points.clear();
            }
            set_pattern(&mut hatch, old.is_some(), pattern, lines, scale, angle_deg)?;
            hatch.elevation = elevation;
            hatch.normal = vector(normal).normalize();
            EntityType::Hatch(hatch)
        }
        Shape::Mesh { vertices, faces } => mesh_of(old, vertices, &faces)?,
        Shape::Face3d { corners, hidden_edges } => face_3d(old, &corners, hidden_edges)?,
        Shape::Solid { corners, normal } => solid_2d(old, &corners, normal)?,
        Shape::Image { file, at, u, v, size_px: _, fade, transparent } => {
            let mut image = image_base(document, old, &file)?;
            if !(image.size.x > 0.0 && image.size.y > 0.0) {
                return Err(invalid("the image has no size in pixels"));
            }
            image.insertion_point = vector(at);
            image.u_vector = vector(u) * (1.0 / image.size.x);
            image.v_vector = vector(v) * (1.0 / image.size.y);
            image.fade = fade;
            image.flags.set(ImageDisplayFlags::TRANSPARENCY_ON, transparent);
            EntityType::RasterImage(image)
        }
        Shape::Viewport { center, width, height, target, view_center, view_height, twist_deg, direction, locked, on } => {
            let mut viewport = base!(old, Viewport, Box::new(Viewport::new()));
            let direction = vector(direction);
            if !(direction.length().is_finite() && direction.length() > 1e-9) {
                return Err(invalid("\"direction\" is a direction"));
            }
            viewport.center = vector(center);
            (viewport.width, viewport.height) = (width, height);
            viewport.view_target = vector(target);
            viewport.view_center = Vector3::new(view_center[0], view_center[1], viewport.view_center.z);
            viewport.view_height = view_height;
            viewport.twist_angle = twist_deg.to_radians();
            viewport.view_direction = direction;
            // The host works it out again; it has to be one until then.
            viewport.custom_scale = height / view_height;
            if locked { viewport.lock() } else { viewport.unlock() }
            if on { viewport.turn_on() } else { viewport.turn_off() }
            EntityType::Viewport(viewport)
        }
        Shape::Other { .. } | Shape::Unknown => unreachable!("refused above"),
    })
}

fn spline_of(
    old: Option<&EntityType>,
    degree: u32,
    control_points: Vec<[f64; 3]>,
    knots: Vec<f64>,
    weights: Vec<f64>,
    fit_points: Vec<[f64; 3]>,
    closed: bool,
) -> Result<EntityType, Refusal> {
    let control: Vec<Vector3> = control_points.into_iter().map(vector).collect();
    let fit: Vec<Vector3> = fit_points.into_iter().map(vector).collect();
    check_spline(degree, &control, &knots, &weights, &fit)?;
    let mut spline =
        base!(old, Spline, Box::new(if control.is_empty() { Spline::from_fit_points(fit.clone()) } else { Spline::new() }));
    spline.degree = degree as i32;
    spline.control_points = control;
    spline.knots = knots;
    spline.flags.rational = !weights.is_empty();
    spline.weights = weights;
    spline.fit_points = fit;
    spline.flags.closed = closed;
    Ok(EntityType::Spline(spline))
}

fn polyline_2d(
    old: Option<&EntityType>,
    vertices: Vec<[f64; 5]>,
    closed: bool,
    elevation: f64,
    normal: [f64; 3],
) -> EntityType {
    let mut line = base!(old, LwPolyline, LwPolyline::new());
    line.vertices = vertices.into_iter().map(lw_vertex).collect();
    // Each vertex now carries its widths itself.
    line.constant_width = 0.0;
    line.is_closed = closed;
    line.elevation = elevation;
    line.normal = vector(normal).normalize();
    EntityType::LwPolyline(line)
}

/// `old` when it shows `file`, or a new image of the file's size in pixels.
fn image_base(
    document: &Document,
    old: Option<&EntityType>,
    file: &str,
) -> Result<Box<RasterImage>, Refusal> {
    match old {
        Some(EntityType::RasterImage(old)) => {
            if image_file(document, old) != file {
                return Err(invalid("an image keeps its file; erase it and make another"));
            }
            Ok(old.clone())
        }
        _ => {
            let (width, height) = crate::app::plugin_host::image_pixels(file)
                .map_err(|message| ("UnreadableImage", message))?;
            Ok(Box::new(RasterImage::new(file, Vector3::ZERO, f64::from(width), f64::from(height))))
        }
    }
}

fn polyline_3d(old: Option<&EntityType>, points: Vec<[f64; 3]>, closed: bool) -> EntityType {
    let mut line = base!(old, Polyline3D, Box::new(Polyline3D::new()));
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

fn mesh_of(
    old: Option<&EntityType>,
    vertices: Vec<[f64; 3]>,
    faces: &[Vec<u32>],
) -> Result<EntityType, Refusal> {
    check_mesh(&vertices, faces, vertices.len())?;
    let mut mesh = base!(old, Mesh, Box::new(Mesh::new()));
    let faces = faces.iter().map(|face| mesh_face(face)).collect::<Vec<_>>();
    if faces != mesh.faces {
        // The creases name edges of the faces that were.
        mesh.edges.clear();
    }
    mesh.vertices = vertices.into_iter().map(vector).collect();
    mesh.faces = faces;
    Ok(EntityType::Mesh(mesh))
}

fn face_3d(
    old: Option<&EntityType>,
    corners: &[[f64; 3]],
    hidden_edges: Vec<bool>,
) -> Result<EntityType, Refusal> {
    let mut face = base!(old, Face3D, Box::new(Face3D::new(Vector3::ZERO, Vector3::ZERO, Vector3::ZERO, Vector3::ZERO)));
    let [a, b, c, d] = four_corners(corners)?;
    if !hidden_edges.is_empty() && hidden_edges.len() != corners.len() {
        return Err(invalid("\"hidden_edges\" is empty or has one value per corner"));
    }
    let mut hidden = hidden_edges;
    if let [_, _, last] = hidden[..] {
        // The third edge of a triangle has no length.
        hidden.push(last);
    }
    let bits = hidden.iter().enumerate().fold(0u8, |bits, (edge, on)| bits | (u8::from(*on) << edge));
    (face.first_corner, face.second_corner) = (vector(a), vector(b));
    (face.third_corner, face.fourth_corner) = (vector(c), vector(d));
    face.invisible_edges = InvisibleEdgeFlags::from_bits(bits);
    Ok(EntityType::Face3D(face))
}

fn solid_2d(
    old: Option<&EntityType>,
    corners: &[[f64; 3]],
    normal: [f64; 3],
) -> Result<EntityType, Refusal> {
    let mut solid = base!(old, Solid, Box::new(Solid::new(Vector3::ZERO, Vector3::ZERO, Vector3::ZERO, Vector3::ZERO)));
    solid.normal = vector(normal).normalize();
    let [a, b, c, d] = four_corners(corners)?.map(|p| own(p, solid.normal));
    let near = 1e-6 * (1.0 + a.z.abs());
    if [b, c, d].iter().any(|p| (p.z - a.z).abs() > near) {
        return Err(invalid("the corners of a solid lie in one plane, square to its \"normal\""));
    }
    (solid.first_corner, solid.second_corner) = (a, b);
    // Stored zigzag; a triangle has its last corner twice.
    (solid.third_corner, solid.fourth_corner) = (d, c);
    Ok(EntityType::Solid(solid))
}

fn check_spline(
    degree: u32,
    control: &[Vector3],
    knots: &[f64],
    weights: &[f64],
    fit: &[Vector3],
) -> Result<(), Refusal> {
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
    Ok(())
}

fn set_text_place(
    text: &mut Text,
    at: [f64; 3],
    anchor: &str,
    to: Option<[f64; 3]>,
    normal: [f64; 3],
) -> Result<(), Refusal> {
    let (horizontal, vertical) =
        anchor_in(anchor).ok_or_else(|| invalid(format!("unknown anchor {anchor:?}")))?;
    let two_points = matches!(anchor, "aligned" | "fit");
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
    Ok(())
}

/// A closed loop of a hatch. One of two vertices, such as a circle, gets the
/// middles of its arcs: a drawing file wants three.
fn path_of(vertices: &[[f64; 3]]) -> Result<BoundaryPath, Refusal> {
    let few = || invalid("a loop has three vertices or more, or two with a bulge");
    let mut points: Vec<Vector3> = Vec::with_capacity(vertices.len().max(4));
    match vertices {
        [a, b] => {
            for ([x, y, bulge], next) in [(a, b), (b, a)] {
                points.push(Vector3::new(*x, *y, (bulge.atan() / 2.0).tan()));
                if let Some(arc) = ocs_geom::geom2d::polyline::BulgeArc::from_bulge([*x, *y], [next[0], next[1]], *bulge) {
                    let [x, y] = arc.sample(0.5);
                    points.push(Vector3::new(x, y, (bulge.atan() / 2.0).tan()));
                }
            }
        }
        _ => points.extend(vertices.iter().copied().map(vector)),
    }
    if points.len() < 3 {
        return Err(few());
    }
    let mut path = BoundaryPath::external();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge { vertices: points, is_closed: true }));
    Ok(path)
}

/// Gives `hatch` its pattern, unless it has that one already.
fn set_pattern(
    hatch: &mut Hatch,
    has_one: bool,
    pattern: String,
    lines: Vec<PatternLine>,
    scale: f64,
    angle_deg: f64,
) -> Result<(), Refusal> {
    let solid = pattern.eq_ignore_ascii_case("SOLID");
    if solid && !lines.is_empty() {
        return Err(invalid("a solid fill has no \"lines\""));
    }
    if !(scale.is_finite() && scale > 0.0 && angle_deg.is_finite()) {
        return Err(invalid("\"scale\" is above zero"));
    }
    let same_name = if solid { hatch.is_solid } else { !hatch.is_solid && hatch.pattern.name == pattern };
    let same_size = hatch.pattern_scale == scale && hatch.pattern_angle.to_degrees() == angle_deg;
    if has_one && same_name && (solid || (same_size && pattern_lines(hatch) == lines)) {
        return Ok(());
    }
    hatch.gradient_color.enabled = false;
    hatch.is_solid = solid;
    hatch.pattern_scale = scale;
    hatch.pattern_angle = angle_deg.to_radians();
    hatch.pattern_type = if lines.is_empty() { HatchPatternType::Predefined } else { HatchPatternType::Custom };
    hatch.pattern = HatchPattern::new(if solid { "SOLID".to_owned() } else { pattern });
    for line in lines {
        hatch.pattern.add_line(HatchPatternLine {
            angle: line.angle_deg.to_radians(),
            base_point: Vector2::new(line.base[0], line.base[1]),
            offset: Vector2::new(line.offset[0], line.offset[1]),
            dash_lengths: line.dashes,
        });
    }
    let (origin, angle) = (Vector2::new(0.0, 0.0), hatch.pattern_angle);
    hatch.pattern.update(origin, angle, scale);
    // The lines of a pattern the host knows by its name.
    crate::entities::hatch::normalize_scripted_hatch(hatch).map_err(|message| ("UnknownPattern", message))
}

fn mesh_face(indices: &[u32]) -> MeshFace {
    MeshFace::new(indices.iter().map(|index| *index as usize).collect())
}

/// Checks a mesh, or a part of one that then has `count` vertices.
fn check_mesh(vertices: &[[f64; 3]], faces: &[Vec<u32>], count: usize) -> Result<(), Refusal> {
    if vertices.len() + faces.len() > MAX_MESH_AT_ONCE {
        return Err(invalid(format!("more than {MAX_MESH_AT_ONCE} vertices and faces at once")));
    }
    if vertices.iter().flatten().any(|n| !n.is_finite()) {
        return Err(invalid("a coordinate is no number"));
    }
    if faces.iter().any(|face| face.len() < 3 || face.iter().any(|index| *index as usize >= count)) {
        return Err(invalid(format!("a face has three or more of the {count} vertices, counted from 0")));
    }
    Ok(())
}

/// Three or four corners as four, the last twice.
fn four_corners(corners: &[[f64; 3]]) -> Result<[[f64; 3]; 4], Refusal> {
    if corners.iter().flatten().any(|n| !n.is_finite()) {
        return Err(invalid("a coordinate is no number"));
    }
    match *corners {
        [a, b, c] => Ok([a, b, c, c]),
        [a, b, c, d] => Ok([a, b, c, d]),
        _ => Err(invalid("three or four \"corners\"")),
    }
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
            Box::new(Insert::new(record.name.clone(), Vector3::new(0.0, 0.0, 0.0)))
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
        | Shape::Hatch { normal, .. }
        | Shape::Solid { normal, .. }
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

/// What an object of one kind gets at its end.
enum Tail {
    Vertices(Vec<LwVertex>),
    Points(Vec<Vertex3DPolyline>),
    /// Vertices the last loop goes on with, and loops of their own.
    Loops(Vec<Vector3>, Vec<BoundaryPath>),
    Mesh(Vec<Vector3>, Vec<MeshFace>),
}

/// Puts `more` at the end of `entity`, in place: an object made of many parts
/// is copied once, not once for every part.
fn append(entity: &mut EntityType, more: &More) -> Result<(), Refusal> {
    match (tail_of(entity, more)?, entity) {
        (Tail::Vertices(vertices), EntityType::LwPolyline(line)) => line.vertices.extend(vertices),
        (Tail::Points(points), EntityType::Polyline3D(line)) => line.vertices.extend(points),
        (Tail::Loops(rest, new), EntityType::Hatch(hatch)) => {
            let last = hatch.paths.last_mut().map(|path| path.edges.as_mut_slice());
            if let Some([BoundaryEdge::Polyline(line)]) = last {
                line.vertices.extend(rest);
            }
            hatch.paths.extend(new);
        }
        (Tail::Mesh(vertices, faces), EntityType::Mesh(mesh)) => {
            mesh.vertices.extend(vertices);
            mesh.faces.extend(faces);
        }
        _ => unreachable!("a tail is made for the kind of its object"),
    }
    Ok(())
}

/// `more` as `entity` takes it, or why it does not.
fn tail_of(entity: &EntityType, more: &More) -> Result<Tail, Refusal> {
    match (entity, more) {
        (_, More::Points(points)) => points_of(entity, points),
        (EntityType::Hatch(hatch), More::Loops(more)) => {
            if more.iter().map(Vec::len).sum::<usize>() > MAX_POINTS_AT_ONCE {
                return Err(invalid(format!("more than {MAX_POINTS_AT_ONCE} vertices at once")));
            }
            if more.iter().flatten().flatten().any(|number| !number.is_finite()) {
                return Err(invalid("a coordinate is no number"));
            }
            let Some((rest, new)) = more.split_first() else {
                return Err(invalid("no loops to append"));
            };
            let last = hatch.paths.last().map(|path| path.edges.as_slice());
            if !rest.is_empty() && !matches!(last, Some([BoundaryEdge::Polyline(_)])) {
                return Err(invalid("the hatch's last loop is no polyline to go on with"));
            }
            let new = new.iter().map(|one| path_of(one)).collect::<Result<_, _>>()?;
            Ok(Tail::Loops(rest.iter().copied().map(vector).collect(), new))
        }
        (EntityType::Mesh(_), More::Mesh(vertices, faces)) => Ok(Tail::Mesh(
            vertices.iter().copied().map(vector).collect(),
            faces.iter().map(|face| mesh_face(face)).collect(),
        )),
        _ => Err(("UnsupportedKind", "loops are appended to hatches".to_owned())),
    }
}

/// `points` as vertices of the polyline `entity`.
fn points_of(entity: &EntityType, points: &[Vec<f64>]) -> Result<Tail, Refusal> {
    if points.is_empty() || points.len() > MAX_POINTS_AT_ONCE {
        return Err(invalid(format!("append 1 to {MAX_POINTS_AT_ONCE} points at once")));
    }
    if points.iter().flatten().any(|number| !number.is_finite()) {
        return Err(invalid("a coordinate is no number"));
    }
    match entity {
        EntityType::LwPolyline(line) => points
            .iter()
            .map(|numbers| {
                let mut point =
                    vertex(numbers).ok_or_else(|| invalid("a polyline vertex has two to five numbers"))?;
                if numbers.len() < 4 {
                    (point[3], point[4]) = (line.constant_width, line.constant_width);
                }
                Ok(lw_vertex(point))
            })
            .collect::<Result<_, _>>()
            .map(Tail::Vertices),
        EntityType::Polyline3D(line) if line.smooth_type == Smooth3D::None => points
            .iter()
            .map(|numbers| match numbers.as_slice() {
                &[x, y, z] => Ok(vertex_3d(Vector3::new(x, y, z), &line.common.layer)),
                _ => Err(invalid("a 3D polyline's point has three numbers")),
            })
            .collect::<Result<_, _>>()
            .map(Tail::Points),
        _ => Err(("UnsupportedKind", "points are appended to polylines and 3D polylines".to_owned())),
    }
}

fn set_mask(text: &mut MText, mask: TextMask) -> Result<(), Refusal> {
    if !mask.on {
        text.background_fill_flags &= !0x03;
        return Ok(());
    }
    if !(1.0..=5.0).contains(&mask.scale) {
        return Err(invalid("a mask's \"scale\" is 1 to 5"));
    }
    text.background_scale = mask.scale;
    text.background_fill_flags |= 0x03;
    if let Some(color) = mask.color {
        text.background_fill_flags &= !0x02;
        text.background_color = color_in(color)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "drawing_tests.rs"]
mod tests;
