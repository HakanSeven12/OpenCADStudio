//! What architectural objects draw in plan, rebuilt from their records:
//! walls (joined to their neighbours and cut at their openings), doors with
//! leaf and swing, windows, openings, polygons, and the block a multi-view
//! block reference shows from above.
//!
//! Their cached preview is only a box around the object. A record that does
//! not read is `None`: the box is drawn as before.

mod body;
mod carry;
mod edit;
mod facts;
mod hatch;
mod kinds;
mod look;
mod mech;
mod mep;
mod openings;
mod plant;
mod sections;
mod shape;
mod stairs;
pub mod styles;
mod walls;

pub use body::{bodies, block_body, body, body_edges, has_body, model_block, Body};
pub use carry::{settle_copies, Carried, Copy, Table};
pub use edit::{adopt_copies, follows, held_by, opening_middle, redraw_neighbours, seat_at, tags_held_by, transform, wall_outline, Seat, Written};
pub use kinds::draped;
pub use look::{Look, Paint};
pub use sections::{section_line, sectioned_by, SectionLine};
pub use walls::{forget_plans, keep_plans, walls_redrawn};

use crate::entities::proxy_graphics::{Decoded, ProxyPolyline, ProxyStyle};
use document::classes::aec::{AecRecord, AecValue};
use document::classes::ToolsetEntity;
use document::entities::{AttributeEntity, ExtendedEntityData, Insert};
use document::objects::ObjectType;
use document::types::{Handle, Matrix3, Vector3};
use document::{Document, EntityType};
use glam::{DVec2, DVec3};
use std::sync::Arc;

type Line = Vec<[f64; 3]>;

/// Whether `entity` is drawn from its record: an architectural object whose
/// cached preview is only a placeholder.
fn native(entity: &EntityType) -> Option<&ToolsetEntity> {
    let cached = entity.common().graphic_data.as_deref();
    arch_data(entity).filter(|_| !cached.is_some_and(crate::entities::bounds::civil_drawn_cache))
}

fn arch_data(entity: &EntityType) -> Option<&ToolsetEntity> {
    match entity {
        EntityType::Extended(extended) => match &extended.data {
            ExtendedEntityData::Arch(data)
            | ExtendedEntityData::Aec(data)
            | ExtendedEntityData::Mep(data)
            | ExtendedEntityData::Mechanical(data)
            | ExtendedEntityData::Plant(data) => Some(data),
            _ => None,
        },
        _ => None,
    }
}

/// The DXF name of an architectural object or of one of the other toolsets.
pub fn class(entity: &EntityType) -> Option<&str> {
    arch_data(entity).map(|data| data.dxf_name.as_str())
}

/// The lines of an architectural object in world coordinates, in its own
/// colour, linetype and lineweight.
pub fn decoded(entity: &EntityType, document: &Document) -> Option<Decoded> {
    let data = native(entity)?;
    let handle = entity.common().handle;
    let mut drawn = Decoded::default();
    let lines: Vec<(ProxyStyle, Line)> = match data.dxf_name.as_str() {
        "AEC_WALL" => {
            let (fills, lines) = walls::wall_plan(data, handle, document)?;
            fills.into_iter().for_each(|fill| fill.draw(&mut drawn));
            lines
        }
        "AEC_DOOR" | "AEC_WINDOW" => {
            let styles = walls::plan_styles(handle, document).unwrap_or_default();
            let lines = openings::Opening::read(data, document)?.part_lines()?;
            lines.into_iter().filter_map(|(part, line)| Some((styles.of(part)?, line))).collect()
        }
        "AEC_2D_SECTION" => sections::styled_picture(data)?,
        class if kinds::is_known(class) => {
            let (lines, texts) = kinds::plan(data, document)?;
            drawn.texts = texts;
            lines.into_iter().map(|line| (ProxyStyle::default(), line)).collect()
        }
        class if mech::is_known(class) => return mech::drawn(data, handle, document),
        // Drawn by their blocks.
        _ if !shown_blocks(entity, document).is_empty() => return None,
        "AECB_LABEL_CURVE" => {
            drawn.texts = mep::texts(data.native_record().ok()?.body()?, document);
            Vec::new()
        }
        _ => lines(entity, document)?.into_iter().map(|line| (ProxyStyle::default(), line)).collect(),
    };
    let polyline = |(style, points)| ProxyPolyline { points: Arc::new(points), style };
    drawn.polylines.extend(lines.into_iter().map(polyline));
    Some(drawn)
}

/// What the record of an architectural object draws, whether or not the
/// drawing holds a picture of it.
fn lines(entity: &EntityType, document: &Document) -> Option<Vec<Line>> {
    let data = arch_data(entity)?;
    match data.dxf_name.as_str() {
        "AEC_WALL" => walls::wall_lines(data, entity.common().handle, document),
        "AEC_DOOR" | "AEC_WINDOW" | "AEC_OPENING" => openings::Opening::read(data, document)?.lines(),
        "AEC_POLYGON" => polygon_lines(data),
        class if class == "AEC_STAIR" || kinds::is_known(class) => Some(kinds::plan(data, document)?.0),
        class if class.starts_with("AECB_") => mep::lines(data, document),
        class if mech::is_known(class) => {
            let drawn = mech::drawn(data, entity.common().handle, document)?;
            Some(drawn.polylines.iter().map(|line| line.points.to_vec()).collect())
        }
        class => plant::lines(class, &data.native_record().ok()?),
    }
}

/// The box around what an object draws, up to its height.
fn extents(entity: &EntityType, document: &Document) -> Option<(DVec3, DVec3)> {
    let blocks = shown_blocks(entity, document);
    if !blocks.is_empty() {
        let bounds = blocks.iter().filter_map(|insert| crate::entities::bounds::insert_world_bounds(document, insert));
        return bounds.map(|b| (vec3(b.min), vec3(b.max))).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
    }
    let record = arch_data(entity)?.native_record().ok()?;
    let up = Frame::read(record.body()?)?.z * record.body()?.real("height").unwrap_or(0.0);
    let lines = lines(entity, document)?;
    let mut points = lines.iter().flatten().map(|p| DVec3::from(*p)).flat_map(|p| [p, p + up]);
    let first = points.next()?;
    Some(points.fold((first, first), |(low, high), p| (low.min(p), high.max(p))))
}

fn vec3(v: Vector3) -> DVec3 {
    DVec3::new(v.x, v.y, v.z)
}

/// Where an object stands and which way its own axes point.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    origin: DVec3,
    x: DVec3,
    y: DVec3,
    z: DVec3,
}

impl Frame {
    fn read(body: &AecRecord) -> Option<Self> {
        let point = |name| body.point(name).map(vec3);
        Some(Self { origin: point("origin")?, x: point("x_axis")?, y: point("y_axis")?, z: point("z_axis")? })
    }

    fn at(&self, p: DVec2) -> [f64; 3] {
        (self.origin + self.x * p.x + self.y * p.y).to_array()
    }

    /// `p` in the frame's own coordinates.
    fn local(&self, p: DVec3) -> DVec3 {
        let d = p - self.origin;
        DVec3::new(d.dot(self.x), d.dot(self.y), d.dot(self.z))
    }

    fn line(&self, points: impl IntoIterator<Item = DVec2>) -> Line {
        points.into_iter().map(|p| self.at(p)).collect()
    }
}

fn arch_object(document: &Document, handle: Handle) -> Option<&document::classes::ToolsetObject> {
    document.objects.get(&handle)?.toolset_record().map(|(_, object)| object)
}

/// The length of a duct, pipe, wire or other run.
pub fn run_length(document: &Document, run: Handle) -> Option<f64> {
    mep::length(document, run)
}

/// The record of an entity, by what the whole drawing says of its version.
fn entity_record(document: &Document, handle: Handle) -> Option<AecRecord> {
    arch_entity(document, handle)?;
    document.native_record(handle).ok()
}

/// What an object itself holds: building objects keep it in an object of
/// their own, the others right in their record.
fn own(record: &AecRecord) -> Option<&AecRecord> {
    if record.class_name.starts_with("Aec") { record.body() } else { Some(record) }
}

fn own_mut(record: &mut AecRecord) -> Option<&mut AecRecord> {
    if record.class_name.starts_with("Aec") { record.body_mut() } else { Some(record) }
}

fn object_record(document: &Document, handle: Handle) -> Option<AecRecord> {
    arch_object(document, handle)?.native_record().ok()
}

fn arch_entity(document: &Document, handle: Handle) -> Option<&ToolsetEntity> {
    arch_data(document.get_entity(handle)?)
}

/// The wall an opening is in, and the anchor that holds it there.
fn on_wall(body: &AecRecord, document: &Document) -> Option<(Handle, Handle)> {
    let anchor = arch_object(document, body.reference("anchor")?)?;
    if !matches!(anchor.dxf_name.as_str(), "AEC_ANCHOR_OPENINGBASE_TO_WALL" | "AEC_ANCHOR_WINASSEMBLY_TO_WALL") {
        return None;
    }
    Some((anchor.native_record().ok()?.body()?.reference("target")?, anchor.handle))
}

// ── Polygons ────────────────────────────────────────────────────────────────

fn polygon_lines(data: &ToolsetEntity) -> Option<Vec<Line>> {
    let record = data.native_record().ok()?;
    let body = record.body()?;
    let frame = Frame::read(body)?;
    body.object("profile")?.items("rings").map(|ring| Some(frame.line(ring_points(ring)?))).collect()
}

/// The points of a ring, its arcs in chords. A corner is followed by whether
/// a straight side leaves it, and by the bulge of the side when not.
fn ring_points(ring: &AecRecord) -> Option<Vec<DVec2>> {
    let mut corners: Vec<(DVec2, f64)> = Vec::new();
    let mut end = DVec2::ZERO;
    for field in &ring.fields {
        match (field.name.as_str(), &field.value) {
            ("straight", _) => corners.push((DVec2::ZERO, 0.0)),
            ("vertex_x", AecValue::Real(x)) => corners.last_mut()?.0.x = *x,
            ("vertex_y", AecValue::Real(y)) => corners.last_mut()?.0.y = *y,
            ("bulge", AecValue::Real(bulge)) => corners.last_mut()?.1 = *bulge,
            ("end_x", AecValue::Real(x)) => end.x = *x,
            ("end_y", AecValue::Real(y)) => end.y = *y,
            _ => {}
        }
    }
    if ring.integer("closed")? == 1 {
        end = corners.first()?.0;
    }
    corners.push((end, 0.0));
    let mut points = vec![corners[0].0];
    for side in corners.windows(2) {
        let ((from, bulge), (to, _)) = (side[0], side[1]);
        if let Some(arc) = ocs_geom::geom2d::polyline::BulgeArc::from_bulge(from.into(), to.into(), bulge) {
            let steps = (arc.sweep.abs() / openings::SWING_STEP).ceil();
            points.extend((1..steps as usize).map(|i| {
                let angle = arc.start_angle + arc.sweep * i as f64 / steps;
                DVec2::from(arc.center) + DVec2::from_angle(angle) * arc.radius
            }));
        }
        points.push(to);
    }
    Some(points)
}

// ── Multi-view blocks ───────────────────────────────────────────────────────

/// Whether `entity` is of a kind that shows blocks in place of a shape of its
/// own: parts of piping and a P&ID, devices, panels and equipment.
pub fn places_blocks(entity: &EntityType) -> bool {
    arch_data(entity).is_some_and(|data| plant::has_blocks(&data.dxf_name) || mep::has_blocks(&data.dxf_name))
}

/// The blocks an object shows in plan, as references that place them: plain
/// block references draw the same thing.
pub fn shown_blocks(entity: &EntityType, document: &Document) -> Vec<Insert> {
    /// Seen from above, among the directions a view block is shown in.
    const FROM_ABOVE: i32 = 1;
    let Some(data) = arch_data(entity) else { return Vec::new() };
    if data.dxf_name == "AEC_MVBLOCK_REF" {
        // The general representation, not the one that always shows the model.
        let view = native(entity).and_then(|_| view_block(entity, document, "AEC_DISP_REP_MVBLOCK_REF", FROM_ABOVE));
        return view.into_iter().collect();
    }
    if mep::has_blocks(&data.dxf_name) {
        let shown = || mep::blocks(&data.dxf_name, entity, data.native_record().ok()?.body()?, document);
        return shown().unwrap_or_default();
    }
    let record = plant::has_blocks(&data.dxf_name).then(|| data.native_record().ok()).flatten();
    record.and_then(|record| plant::blocks(&data.dxf_name, entity, &record, document)).unwrap_or_default()
}

/// The block a multi-view block reference shows in one of `directions` by
/// the representation of the class `representation`.
fn view_block(entity: &EntityType, document: &Document, representation: &str, directions: i32) -> Option<Insert> {
    let record = arch_data(entity).filter(|data| data.dxf_name == "AEC_MVBLOCK_REF")?.native_record().ok()?;
    let body = record.body()?;
    let definition = object_record(document, body.reference("definition")?)?;
    let definition = definition.body()?;
    let views = definition.items("representations").find(|item| {
        item.reference("representation")
            .and_then(|handle| arch_object(document, handle))
            .is_some_and(|object| object.dxf_name == representation)
    })?;
    let view = views.items("views").find(|view| view.integer("directions").is_some_and(|d| d & directions != 0))?;
    let block = view.reference("block")?;
    let placed = body.items("views").find(|item| item.reference("block") == Some(block));
    let offset = placed.and_then(|item| item.point("offset")).map_or(DVec3::ZERO, vec3);
    let mut frame = Frame::read(body)?;
    let scale = |name| body.real(name).filter(|scale| *scale != 0.0);
    frame.origin += frame.x * offset.x + frame.y * offset.y + frame.z * offset.z;
    let mut insert = placed_block(entity, document, block, &frame, [scale("x_scale")?, scale("y_scale")?, scale("z_scale")?])?;
    insert.attributes = placed.map_or_else(Vec::new, |view| view_texts(view, &insert, document));
    Some(insert)
}

/// The block `block` in `frame`, as the reference `entity` shows.
fn placed_block(entity: &EntityType, document: &Document, block: Handle, frame: &Frame, scale: [f64; 3]) -> Option<Insert> {
    let name = &document.block_records.iter().find(|record| record.handle == block)?.name;
    // A block reference has an extrusion, a rotation and scales: a mirrored
    // frame is one whose Y scale is negative.
    let normal = Vector3::new(frame.z.x, frame.z.y, frame.z.z);
    let plane = Matrix3::arbitrary_axis(normal).transpose();
    let own = |v: DVec3| plane * Vector3::new(v.x, v.y, v.z);
    let x = own(frame.x);
    let mirrored = frame.x.cross(frame.y).dot(frame.z) < 0.0;
    let mut insert = Insert::new(name.clone(), own(frame.origin))
        .with_scale(scale[0], if mirrored { -scale[1] } else { scale[1] }, scale[2])
        .with_rotation(x.y.atan2(x.x));
    insert.normal = normal;
    insert.common = entity.common().clone();
    insert.common.graphic_data = None;
    Some(insert)
}

/// The attributes of a tag, as the reference `insert` of the block of its
/// `view` has them. The record keeps the text and its place, the definition
/// in the block how it looks.
fn view_texts(view: &AecRecord, insert: &Insert, document: &Document) -> Vec<AttributeEntity> {
    let place = crate::entities::block_ref::insert_transform(document, insert);
    let read = |item: &AecRecord| {
        let (tag, text) = (item.text("tag")?, item.text("text")?);
        let mut definition = document.entities_in_block(&insert.block_name).find_map(|entity| match entity {
            EntityType::AttributeDefinition(known) if known.tag.eq_ignore_ascii_case(tag) => Some(known.clone()),
            _ => None,
        })?;
        definition.insertion_point = item.point("insertion")?;
        definition.alignment_point = item.point("alignment")?;
        definition.height = item.real("height")?;
        definition.width_factor = item.real("width_factor")?;
        let mut attribute = AttributeEntity::from_definition(&definition, Some(text.to_string()));
        document::Entity::apply_transform(&mut attribute, &place);
        attribute.common.handle = insert.common.handle;
        Some(attribute)
    };
    view.items("attributes").filter_map(read).collect()
}

// ── Properties ──────────────────────────────────────────────────────────────

/// A size of the object the Properties panel edits: its row, the field of
/// the record it stands for, and its values that make sense.
struct Size {
    row: &'static str,
    field: &'static str,
    allowed: fn(f64) -> bool,
}

const SIZES: [Size; 11] = [
    Size { row: "arch_width", field: "width", allowed: |v| v > 0.0 },
    Size { row: "arch_height", field: "height", allowed: |v| v > 0.0 },
    Size { row: "arch_depth", field: "depth", allowed: |v| v > 0.0 },
    Size { row: "arch_rise", field: "rise", allowed: |v| v >= 0.0 },
    Size { row: "arch_thickness", field: "thickness", allowed: |v| v > 0.0 },
    Size { row: "arch_length", field: "length", allowed: |v| v > 0.0 },
    Size { row: "arch_radius", field: "radius", allowed: |v| v > 0.0 },
    Size { row: "arch_open", field: "open_percent", allowed: |v| (0.0..=100.0).contains(&v) },
    Size { row: "arch_scale_x", field: "x_scale", allowed: |v| v != 0.0 },
    Size { row: "arch_scale_y", field: "y_scale", allowed: |v| v != 0.0 },
    Size { row: "arch_scale_z", field: "z_scale", allowed: |v| v != 0.0 },
];

/// The Properties row that holds the style of an architectural object.
pub const STYLE: &str = "arch_style";

/// Whether the Properties row `row` is a size of an architectural object.
pub fn is_size(row: &str) -> bool {
    SIZES.iter().any(|size| size.row == row)
}

/// The name a style or definition has in the dictionary that lists it.
fn listed_name(document: &Document, handle: Handle) -> Option<String> {
    let object = arch_object(document, handle)?;
    match document.objects.get(&object.owner)? {
        ObjectType::Dictionary(list) => {
            list.entries.iter().find(|(_, entry)| *entry == handle).map(|(name, _)| name.clone())
        }
        _ => None,
    }
}

/// The style and sizes of an architectural object.
pub fn properties(entity: &EntityType, document: &Document) -> Vec<crate::entities::object::PropSection> {
    use crate::entities::common::{edit_factor_prop, edit_prop, edit_scalar_prop, ro_prop};
    let Some(data) = arch_data(entity) else {
        return Vec::new();
    };
    let handle = entity.common().handle;
    let Some(record) = entity_record(document, handle).or_else(|| data.native_record().ok()) else {
        return Vec::new();
    };
    let Some(body) = own(&record) else {
        return Vec::new();
    };
    let mut props = facts::of(document, handle, &record);
    let style = body.reference("style");
    if let Some((selected, options)) = style.and_then(|style| styles::choice(document, style)) {
        props.push(crate::entities::object::Property {
            label: crate::t!("Style").into_owned(),
            field: STYLE,
            value: crate::entities::object::PropValue::Choice { selected, options },
        });
    } else if let Some(name) = style.and_then(|style| listed_name(document, style)) {
        props.push(ro_prop(crate::t!("Style").as_ref(), STYLE, name));
    }
    if let Some(name) = body.reference("definition").and_then(|definition| listed_name(document, definition)) {
        props.push(ro_prop(crate::t!("Name").as_ref(), "arch_definition", name));
    }
    for size in SIZES.iter().filter(|_| facts::resizable(&record.class_name)) {
        let Some(value) = body.real(size.field) else {
            continue;
        };
        props.push(match size.field {
            "width" => edit_prop(crate::t!("Width").as_ref(), size.row, value),
            "height" => edit_prop(crate::t!("Height").as_ref(), size.row, value),
            "depth" => edit_prop(crate::t!("Depth").as_ref(), size.row, value),
            "rise" => edit_prop(crate::t!("Rise").as_ref(), size.row, value),
            "thickness" => edit_prop(crate::t!("Thickness").as_ref(), size.row, value),
            "length" => edit_prop(crate::t!("Length").as_ref(), size.row, value),
            "radius" => edit_prop(crate::t!("Radius").as_ref(), size.row, value),
            "open_percent" => edit_scalar_prop(&format!("{} %", crate::t!("Open")), size.row, value),
            "x_scale" => edit_factor_prop(crate::t!("Scale X").as_ref(), size.row, value),
            "y_scale" => edit_factor_prop(crate::t!("Scale Y").as_ref(), size.row, value),
            _ => edit_factor_prop(crate::t!("Scale Z").as_ref(), size.row, value),
        });
    }
    if props.is_empty() {
        return Vec::new();
    }
    vec![crate::entities::object::PropSection { title: crate::t!("Geometry").into_owned(), props }]
}

/// Writes what was typed in the row `row` into the records of `handles`, and
/// returns the objects that took it, none for a value the size cannot have,
/// and what changed with them.
pub fn set_size(document: &mut Document, handles: &[Handle], row: &str, typed: &str) -> (Vec<Handle>, Written) {
    use crate::entities::common::{parse_prop, PropKind};
    let Some(size) = SIZES.iter().find(|size| size.row == row) else {
        return Default::default();
    };
    let kind = if matches!(size.field, "width" | "height" | "length" | "radius" | "depth" | "rise" | "thickness") { PropKind::Length } else { PropKind::Factor };
    let Some(value) = parse_prop(typed, kind).filter(|value| value.is_finite() && (size.allowed)(*value)) else {
        return Default::default();
    };
    edit::resize(document, handles, size.field, value).unwrap_or_default()
}
