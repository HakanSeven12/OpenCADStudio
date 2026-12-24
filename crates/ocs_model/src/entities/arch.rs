//! What architectural objects draw in plan, rebuilt from their records:
//! walls (joined to their neighbours and cut at their openings), doors with
//! leaf and swing, windows, polygons, and the block a multi-view block
//! reference shows from above.
//!
//! Their cached preview is only a box around the object. A type of door or
//! window that is not laid out here, and a record that does not read, is
//! `None`: the box is drawn as before.

use crate::entities::proxy_graphics::{Decoded, ProxyPolyline, ProxyStyle};
use crate::entities::transform::EntityTransform;
use document::classes::arch::{AecRecord, AecValue};
use document::classes::ToolsetEntity;
use document::entities::{ExtendedEntityData, Insert};
use document::objects::ObjectType;
use document::types::{Handle, Matrix3, Vector3};
use document::{Document, EntityType};
use glam::{DAffine3, DVec2, DVec3};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::{Arc, Mutex};

type Line = Vec<[f64; 3]>;

/// Whether `entity` is drawn from its record: an architectural object whose
/// cached preview is only a placeholder.
fn native(entity: &EntityType) -> Option<&ToolsetEntity> {
    let EntityType::Extended(extended) = entity else {
        return None;
    };
    let ExtendedEntityData::Arch(data) = &extended.data else {
        return None;
    };
    let cached = extended.common.graphic_data.as_deref();
    (!cached.is_some_and(crate::entities::bounds::civil_drawn_cache)).then_some(data)
}

/// The lines of an architectural object in world coordinates, in its own
/// colour, linetype and lineweight.
pub fn decoded(entity: &EntityType, document: &Document) -> Option<Decoded> {
    let data = native(entity)?;
    let lines = match data.dxf_name.as_str() {
        "AEC_WALL" => wall_lines(data, entity.common().handle, document)?,
        "AEC_DOOR" => door_lines(&Opening::read(data, document)?)?,
        "AEC_WINDOW" => window_lines(&Opening::read(data, document)?)?,
        "AEC_POLYGON" => polygon_lines(data)?,
        _ => return None,
    };
    let polyline = |points| ProxyPolyline { points: Arc::new(points), style: ProxyStyle::default() };
    Some(Decoded { polylines: lines.into_iter().map(polyline).collect(), ..Decoded::default() })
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

    fn rectangle(&self, from: DVec2, to: DVec2) -> Line {
        self.line([from, DVec2::new(to.x, from.y), to, DVec2::new(from.x, to.y), from])
    }
}

fn arch_object<'a>(document: &'a Document, handle: Handle) -> Option<&'a document::classes::ToolsetObject> {
    match document.objects.get(&handle)? {
        ObjectType::Arch(object) => Some(object),
        _ => None,
    }
}

fn object_record(document: &Document, handle: Handle) -> Option<AecRecord> {
    arch_object(document, handle)?.native_record().ok()
}

fn arch_entity(document: &Document, handle: Handle) -> Option<&ToolsetEntity> {
    match document.get_entity(handle)? {
        EntityType::Extended(extended) => match &extended.data {
            ExtendedEntityData::Arch(data) => Some(data),
            _ => None,
        },
        _ => None,
    }
}

/// The wall an opening is anchored to.
fn host_wall(body: &AecRecord, document: &Document) -> Option<Handle> {
    let anchor = arch_object(document, body.reference("anchor")?)?;
    if anchor.dxf_name != "AEC_ANCHOR_OPENINGBASE_TO_WALL" {
        return None;
    }
    anchor.native_record().ok()?.body()?.reference("target")
}

// ── Doors and windows ───────────────────────────────────────────────────────

/// A door or window: the sizes of the object and those its style gives.
struct Opening {
    frame: Frame,
    /// Outside of the frame to outside of the frame.
    total: f64,
    open_percent: f64,
    wall_width: Option<f64>,
    style: AecRecord,
}

/// The width an opening takes of its wall, frame included.
fn total_width(body: &AecRecord, style: &AecRecord) -> Option<f64> {
    let width = body.real("width")?;
    // The stored width is that of the whole opening, or of what the frame
    // leaves free.
    Some(if body.integer("overall_size")? == 1 { width } else { width + 2.0 * style.real("frame_width")? })
}

impl Opening {
    fn read(data: &ToolsetEntity, document: &Document) -> Option<Self> {
        let record = data.native_record().ok()?;
        let body = record.body()?;
        let style = object_record(document, body.reference("style")?)?.body()?.clone();
        Some(Self {
            frame: Frame::read(body)?,
            total: total_width(body, &style)?,
            open_percent: body.real("open_percent")?,
            wall_width: host_wall(body, document)
                .and_then(|wall| arch_entity(document, wall)?.native_record().ok()?.body()?.real("width")),
            style,
        })
    }

    fn size(&self, name: &str) -> Option<f64> {
        self.style.real(name)
    }

    /// The two jambs of the frame, over `depth` from `y`.
    fn jambs(&self, y: f64, depth: f64) -> Option<Vec<Line>> {
        let width = self.size("frame_width")?;
        let jamb = |x: f64| self.frame.rectangle(DVec2::new(x, y), DVec2::new(x + width, y + depth));
        Some(if width > 0.0 { vec![jamb(0.0), jamb(self.total - width)] } else { Vec::new() })
    }
}

/// Chords of at most this angle draw a swing.
const SWING_STEP: f64 = std::f64::consts::PI / 90.0;

fn door_lines(door: &Opening) -> Option<Vec<Line>> {
    let frame_width = door.size("frame_width")?;
    let thickness = door.size("leaf_thickness")?;
    let clear = door.total - 2.0 * frame_width;
    let (y, depth) = if door.style.integer("follows_wall")? == 1 {
        // A frame as deep as the wall, or as the leaf when that is thicker.
        let wall = door.wall_width?;
        let depth = wall.max(thickness);
        ((wall - depth) / 2.0, depth)
    } else {
        (0.0, door.size("frame_depth")?)
    };
    let mut lines = door.jambs(y, depth)?;
    let middle = y + depth / 2.0;
    let mut panel = |x0: f64, x1: f64, y0: f64, y1: f64| {
        lines.push(door.frame.rectangle(DVec2::new(x0, y0), DVec2::new(x1, y1)));
    };
    match door.style.integer("door_type")? {
        kind @ (1 | 2) => {
            let angle = std::f64::consts::PI * (door.open_percent / 100.0);
            let leaf = if kind == 1 { clear } else { clear / 2.0 };
            // The second leaf of a double door mirrors the first.
            for mirrored in [false, true].into_iter().take(kind as usize) {
                let place = |p: DVec2| {
                    let x = frame_width + p.x;
                    DVec2::new(if mirrored { door.total - x } else { x }, y + depth + p.y)
                };
                let along = DVec2::from_angle(angle) * leaf;
                let across = DVec2::new(angle.sin(), -angle.cos()) * thickness;
                let corners = [DVec2::ZERO, across, across + along, along, DVec2::ZERO];
                lines.push(door.frame.line(corners.map(place)));
                let steps = (angle / SWING_STEP).ceil() as usize;
                if steps > 0 {
                    let swing = (0..=steps).map(|i| DVec2::from_angle(angle * i as f64 / steps as f64) * leaf);
                    lines.push(door.frame.line(swing.map(place)));
                }
            }
        }
        // A pocket door, closed.
        11 if door.open_percent == 0.0 => {
            panel(frame_width, frame_width + clear, middle - thickness / 2.0, middle + thickness / 2.0);
        }
        // Two sliding panels, closed: one either side of the middle.
        13 if door.open_percent == 0.0 => {
            let centre = frame_width + clear / 2.0;
            panel(frame_width, centre, middle - thickness, middle);
            panel(centre, frame_width + clear, middle, middle + thickness);
        }
        _ => return None,
    }
    Some(lines)
}

fn window_lines(window: &Opening) -> Option<Vec<Line>> {
    // ponytail: the one type of the drawings at hand, and only with a frame
    // of its own depth; the others keep their box until one can be checked.
    if window.style.integer("window_type")? != 9 || window.style.integer("follows_wall")? != 0 {
        return None;
    }
    let (frame_width, frame_depth) = (window.size("frame_width")?, window.size("frame_depth")?);
    let (sash_width, sash_depth) = (window.size("sash_width")?, window.size("sash_depth")?);
    let middle = frame_depth / 2.0;
    let mut lines = window.jambs(0.0, frame_depth)?;
    let (left, right) = (frame_width, window.total - frame_width);
    let (near, far) = (middle - sash_depth / 2.0, middle + sash_depth / 2.0);
    let segment = |x0: f64, y0: f64, x1: f64, y1: f64| window.frame.line([DVec2::new(x0, y0), DVec2::new(x1, y1)]);
    lines.push(window.frame.rectangle(DVec2::new(left, near), DVec2::new(right, far)));
    let (left, right) = (left + sash_width, right - sash_width);
    lines.push(segment(left, near, left, far));
    lines.push(segment(right, near, right, far));
    lines.push(segment(left, middle, right, middle));
    // The faces of the wall run on below the sill.
    if let Some(wall) = window.wall_width {
        for y in [middle - wall / 2.0, middle + wall / 2.0] {
            lines.push(segment(0.0, y, window.total, y));
        }
    }
    Some(lines)
}

// ── Polygons ────────────────────────────────────────────────────────────────

fn polygon_lines(data: &ToolsetEntity) -> Option<Vec<Line>> {
    let record = data.native_record().ok()?;
    let body = record.body()?;
    let frame = Frame::read(body)?;
    let mut lines = Vec::new();
    for ring in body.object("profile")?.items("rings") {
        if ring.integer("closed")? != 1 || ring.all("straight").any(|straight| *straight != AecValue::Bit(true)) {
            return None;
        }
        let reals = |name| {
            ring.all(name).map(|value| match value {
                AecValue::Real(value) => *value,
                _ => f64::NAN,
            })
        };
        let mut line = frame.line(reals("vertex_x").zip(reals("vertex_y")).map(|(x, y)| DVec2::new(x, y)));
        line.extend(line.first().copied());
        lines.push(line);
    }
    Some(lines)
}

// ── Multi-view blocks ───────────────────────────────────────────────────────

/// Seen from above, among the directions a view block is shown in.
const FROM_ABOVE: i32 = 1;

/// The block a multi-view block reference shows in plan, as a reference that
/// places it: a plain block reference draws the same thing.
pub fn plan_block(entity: &EntityType, document: &Document) -> Option<Insert> {
    let EntityType::Extended(extended) = entity else {
        return None;
    };
    if !matches!(&extended.data, ExtendedEntityData::Arch(data) if data.dxf_name == "AEC_MVBLOCK_REF") {
        return None;
    }
    let record = native(entity)?.native_record().ok()?;
    let body = record.body()?;
    let definition = object_record(document, body.reference("definition")?)?;
    let definition = definition.body()?;
    // The general representation, not the one that always shows the model.
    let views = definition.items("representations").find(|item| {
        item.reference("representation")
            .and_then(|handle| arch_object(document, handle))
            .is_some_and(|representation| representation.dxf_name == "AEC_DISP_REP_MVBLOCK_REF")
    })?;
    let view = views.items("views").find(|view| view.integer("directions").is_some_and(|d| d & FROM_ABOVE != 0))?;
    let block = view.reference("block")?;
    let name = &document.block_records.iter().find(|record| record.handle == block)?.name;
    let offset = body
        .items("views")
        .find(|item| item.reference("block") == Some(block))
        .and_then(|item| item.point("offset"))
        .map_or(DVec3::ZERO, vec3);
    let frame = Frame::read(body)?;
    let scale = |name| body.real(name).filter(|scale| *scale != 0.0);
    let at = frame.origin + frame.x * offset.x + frame.y * offset.y + frame.z * offset.z;
    // A block reference has an extrusion, a rotation and scales: a mirrored
    // frame is one whose Y scale is negative.
    let normal = Vector3::new(frame.z.x, frame.z.y, frame.z.z);
    let plane = Matrix3::arbitrary_axis(normal).transpose();
    let own = |v: DVec3| plane * Vector3::new(v.x, v.y, v.z);
    let x = own(frame.x);
    let mirrored = frame.x.cross(frame.y).dot(frame.z) < 0.0;
    let y_scale = scale("y_scale")?;
    let mut insert = Insert::new(name.clone(), own(at))
        .with_scale(scale("x_scale")?, if mirrored { -y_scale } else { y_scale }, scale("z_scale")?)
        .with_rotation(x.y.atan2(x.x));
    insert.normal = normal;
    insert.common = extended.common.clone();
    insert.common.graphic_data = None;
    Some(insert)
}

// ── Walls ───────────────────────────────────────────────────────────────────

/// One layer of a wall, between two offsets from its base line.
#[derive(Clone, Debug, PartialEq)]
struct Layer {
    name: String,
    priority: i32,
    low: f64,
    high: f64,
}

#[derive(Clone, Debug, PartialEq)]
struct Wall {
    frame: Frame,
    length: f64,
    width: f64,
    group: Option<Handle>,
    layers: Vec<Layer>,
}

/// A width or offset of a wall style, given or worked out from the wall's
/// own width.
fn wall_size(value: &AecRecord, wall_width: f64) -> Option<f64> {
    let base = value.real("base")?;
    if value.integer("of_wall_width")? == 0 {
        return Some(base);
    }
    let operand = value.real("operand")?;
    Some(base + match value.integer("operator")? {
        0 => wall_width + operand,
        3 => wall_width * operand,
        // Not met with in a drawing whose walls could be checked.
        _ => return None,
    })
}

impl Wall {
    fn read(data: &ToolsetEntity, document: &Document) -> Option<Self> {
        let record = data.native_record().ok()?;
        let body = record.body()?;
        let frame = Frame::read(body)?;
        // An arc wall stores no length.
        let length = body.real("length")?;
        let width = body.real("width")?;
        // Where the base line runs across the wall: -1 along the middle, 0
        // and 1 along its faces.
        let shift = match body.real("baseline")? {
            v if v == -1.0 => 0.0,
            v if v == 0.0 => -width / 2.0,
            v if v == 1.0 => width / 2.0,
            _ => return None,
        };
        let style = object_record(document, body.reference("style")?)?;
        let layers = style
            .body()?
            .items("components")
            .map(|item| {
                let position = item.object("position")?;
                let low = shift + wall_size(position.object("offset")?, width)?;
                let thickness = wall_size(position.object("width")?, width)?;
                Some(Layer {
                    name: item.text("component")?.to_string(),
                    priority: item.integer("priority")?,
                    low: low.min(low + thickness),
                    high: low.max(low + thickness),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        (length > 0.0 && width > 0.0 && !layers.is_empty())
            .then_some(Self { frame, length, width, group: body.reference("cleanup_group"), layers })
    }

    /// How close two points are the same place.
    fn tolerance(&self) -> f64 {
        self.width * 1e-3
    }

    /// `other`'s base line in this wall's plane, `None` for a wall this one
    /// does not join: of another cleanup group, or in another plane.
    fn beside(&self, other: &Wall) -> Option<[DVec2; 2]> {
        if self.group != other.group || self.frame.z.dot(other.frame.z) < 1.0 - 1e-9 {
            return None;
        }
        let start = self.frame.local(other.frame.origin);
        let end = self.frame.local(other.frame.origin + other.frame.x * other.length);
        (start.z.abs() <= self.tolerance()).then_some([start.truncate(), end.truncate()])
    }

    /// Along the wall, how far the faces `low` and `high` of a layer run at
    /// the end `end` (0 or 1): square, or mitred with the one other wall
    /// that ends there at an angle.
    fn end_of(&self, end: usize, layer: &Layer, others: &[(&Wall, [DVec2; 2])]) -> [f64; 2] {
        let at = [0.0, self.length][end];
        let here = DVec2::new(at, 0.0);
        let mut meeting = others.iter().flat_map(|(wall, ends)| {
            (0..2).filter(|&e| ends[e].distance(here) <= self.tolerance()).map(move |e| (*wall, ends[1 - e] - ends[e]))
        });
        let square = [at, at];
        let (Some((other, along)), None) = (meeting.next(), meeting.next()) else {
            return square;
        };
        let along = along.normalize_or_zero();
        // Walls that go on straight have no corner to mitre.
        if along.y.abs() < 0.02 {
            return square;
        }
        let Some(facing) = other.layers.iter().find(|l| l.name == layer.name && l.priority == layer.priority) else {
            return square;
        };
        let left = along.perp();
        let across = self.frame.local(self.frame.origin + other.frame.y).truncate();
        let side = across.dot(left);
        let (a, b) = (facing.low * side, facing.high * side);
        let (its_right, its_left) = (a.min(b), a.max(b));
        // Seen from the corner, one wall's left face meets the other's right.
        let out = [1.0, -1.0][end];
        [layer.low, layer.high].map(|face| {
            let is_left = (face == layer.high) == (out > 0.0);
            let offset = if is_left { its_right } else { its_left };
            let s = at + (offset - face * left.y) / left.x;
            if (s - at).abs() > 10.0 * (self.width + other.width) { at } else { s }
        })
    }

    /// The four-sided pieces the openings leave of each layer, in the wall's
    /// plane.
    fn pieces(&self, cuts: &[[f64; 2]], others: &[(&Wall, [DVec2; 2])]) -> Vec<Piece> {
        let mut pieces = Vec::new();
        // Openings that touch or overlap leave no wall between them.
        let mut add = |layer: &Layer, start: [f64; 2], end: [f64; 2]| {
            if (end[0] - start[0]).max(end[1] - start[1]) > self.tolerance() {
                pieces.push(Piece::new(layer, start, end));
            }
        };
        for layer in &self.layers {
            let mut start = self.end_of(0, layer, others);
            for cut in cuts.iter().filter(|cut| cut[1] > 0.0 && cut[0] < self.length) {
                add(layer, start, [cut[0]; 2]);
                start = start.map(|at| at.max(cut[1]));
            }
            add(layer, start, self.end_of(1, layer, others));
        }
        pieces
    }
}

#[derive(Clone)]
struct Piece {
    priority: i32,
    corners: [DVec2; 4],
}

impl Piece {
    fn new(layer: &Layer, start: [f64; 2], end: [f64; 2]) -> Self {
        let mut corners = [
            DVec2::new(start[0], layer.low),
            DVec2::new(end[0], layer.low),
            DVec2::new(end[1], layer.high),
            DVec2::new(start[1], layer.high),
        ];
        // An opening that begins within a mitred corner leaves a triangle:
        // the two ends cross before one of the faces.
        let (low, high) = (end[0] - start[0], end[1] - start[1]);
        if low.min(high) < 0.0 && low != high {
            let crossing = corners[0].lerp(corners[3], low / (low - high));
            let gone = if low < 0.0 { [0, 1] } else { [2, 3] };
            for corner in gone {
                corners[corner] = crossing;
            }
        }
        Self { priority: layer.priority, corners }
    }

    /// The same piece seen from another wall's plane.
    fn seen_from(&self, own: &Frame, other: &Frame) -> Self {
        Self { priority: self.priority, corners: self.corners.map(|p| other.local(DVec3::from(own.at(p))).truncate()) }
    }

    fn sides(&self) -> impl Iterator<Item = (DVec2, DVec2)> + '_ {
        (0..4).map(|i| (self.corners[i], self.corners[(i + 1) % 4]))
    }

    /// The unit normal of a side that points into the piece.
    fn inward(&self, (a, b): (DVec2, DVec2)) -> DVec2 {
        let normal = (b - a).perp().normalize_or_zero();
        let centre = self.corners.iter().sum::<DVec2>() / 4.0;
        if normal.dot(centre - a) < 0.0 { -normal } else { normal }
    }

    /// The part of `a`–`b`, whose own piece lies towards `inward`, that this
    /// piece hides: what runs inside it or along a side the two share.
    fn hides(&self, (a, b): (DVec2, DVec2), inward: DVec2, tolerance: f64) -> Option<[f64; 2]> {
        let (mut from, mut to) = (0.0_f64, 1.0_f64);
        for side in self.sides().filter(|(a, b)| a.distance(*b) > tolerance) {
            let normal = self.inward(side);
            let (ha, hb) = (normal.dot(a - side.0), normal.dot(b - side.0));
            if ha.abs() <= tolerance && hb.abs() <= tolerance {
                if normal.dot(inward) > 0.0 {
                    return None;
                }
            } else if ha <= tolerance && hb <= tolerance {
                return None;
            } else if ha < 0.0 {
                from = from.max(ha / (ha - hb));
            } else if hb < 0.0 {
                to = to.min(ha / (ha - hb));
            }
        }
        (from < to).then_some([from, to])
    }
}

/// The outline of `pieces` where none of `hiding` covers it.
fn outline(frame: &Frame, pieces: &[Piece], hiding: &[Piece], tolerance: f64) -> Vec<Line> {
    let mut lines: Vec<Vec<DVec2>> = Vec::new();
    for piece in pieces {
        let first = lines.len();
        for side in piece.sides() {
            let length = side.0.distance(side.1);
            if length <= tolerance {
                continue;
            }
            let inward = piece.inward(side);
            let mut hidden: Vec<[f64; 2]> = hiding
                .iter()
                .filter(|other| other.priority == piece.priority)
                .filter_map(|other| other.hides(side, inward, tolerance))
                .collect();
            hidden.push([1.0, 1.0]);
            hidden.sort_by(|a, b| a[0].total_cmp(&b[0]));
            let mut at = 0.0_f64;
            for [from, to] in hidden {
                if (from - at) * length > tolerance {
                    let (a, b) = (side.0.lerp(side.1, at), side.0.lerp(side.1, from));
                    match lines[first..].last_mut().filter(|line| line.last() == Some(&a)) {
                        Some(line) => line.push(b),
                        None => lines.push(vec![a, b]),
                    }
                }
                at = at.max(to);
            }
        }
    }
    lines.into_iter().map(|line| frame.line(line)).collect()
}

/// The walls of one block or space as they are drawn together.
#[derive(Default)]
struct Plan {
    walls: FxHashMap<Handle, (Wall, Vec<Line>)>,
    /// The openings too: a change of one redraws its wall.
    members: FxHashSet<Handle>,
}

impl Plan {
    fn new(document: &Document, handles: impl Iterator<Item = Handle>) -> Self {
        let mut members = FxHashSet::default();
        let mut walls: Vec<(Handle, Wall)> = Vec::new();
        let mut cuts: FxHashMap<Handle, Vec<[DVec3; 2]>> = FxHashMap::default();
        for handle in handles {
            let Some(data) = arch_entity(document, handle).filter(|data| is_member(data)) else {
                continue;
            };
            members.insert(handle);
            if data.dxf_name == "AEC_WALL" {
                walls.extend(Wall::read(data, document).map(|wall| (handle, wall)));
            } else if let Some((wall, cut)) = wall_cut(data, document) {
                cuts.entry(wall).or_default().push(cut);
            }
        }
        // Boxes in world space, to compare only walls that can touch.
        let boxes: Vec<(DVec3, DVec3)> = walls
            .iter()
            .map(|(_, wall)| {
                let (a, b) = (wall.frame.origin, wall.frame.origin + wall.frame.x * wall.length);
                let reach = DVec3::splat(wall.layers.iter().fold(wall.width, |r, l| r.max(l.low.abs()).max(l.high.abs())));
                (a.min(b) - reach, a.max(b) + reach)
            })
            .collect();
        let near: Vec<Vec<usize>> = (0..walls.len())
            .map(|i| {
                let (low, high) = boxes[i];
                (0..walls.len())
                    .filter(|&j| j != i && boxes[j].0.cmple(high).all() && boxes[j].1.cmpge(low).all())
                    .collect()
            })
            .collect();
        let pieces: Vec<Vec<Piece>> = walls
            .iter()
            .zip(&near)
            .map(|((handle, wall), near)| {
                let others: Vec<_> =
                    near.iter().filter_map(|&j| Some((&walls[j].1, wall.beside(&walls[j].1)?))).collect();
                let mut cuts: Vec<[f64; 2]> = cuts
                    .get(handle)
                    .into_iter()
                    .flatten()
                    .map(|ends| {
                        let [a, b] = ends.map(|p| wall.frame.local(p).x);
                        [a.min(b), a.max(b)]
                    })
                    .collect();
                cuts.sort_by(|a, b| a[0].total_cmp(&b[0]));
                wall.pieces(&cuts, &others)
            })
            .collect();
        let drawn: Vec<Vec<Line>> = walls
            .iter()
            .enumerate()
            .map(|(i, (_, wall))| {
                let hiding: Vec<Piece> = near[i]
                    .iter()
                    .filter(|&&j| wall.beside(&walls[j].1).is_some())
                    .flat_map(|&j| pieces[j].iter().map(move |piece| (j, piece)))
                    .map(|(j, piece)| piece.seen_from(&walls[j].1.frame, &wall.frame))
                    .collect();
                outline(&wall.frame, &pieces[i], &hiding, wall.tolerance())
            })
            .collect();
        let walls = walls.into_iter().zip(drawn).map(|((handle, wall), lines)| (handle, (wall, lines))).collect();
        Self { walls, members }
    }
}

fn is_member(data: &ToolsetEntity) -> bool {
    matches!(data.dxf_name.as_str(), "AEC_WALL" | "AEC_DOOR" | "AEC_WINDOW" | "AEC_OPENING")
}

/// The wall an opening cuts, and from where to where.
fn wall_cut(data: &ToolsetEntity, document: &Document) -> Option<(Handle, [DVec3; 2])> {
    let record = data.native_record().ok()?;
    let body = record.body()?;
    let wall = host_wall(body, document)?;
    let frame = Frame::read(body)?;
    let total = if data.dxf_name == "AEC_OPENING" {
        body.real("width")?
    } else {
        total_width(body, object_record(document, body.reference("style")?)?.body()?)?
    };
    Some((wall, [frame.origin, frame.origin + frame.x * total]))
}

/// The plans drawn last, by document and by block or space. A wall is drawn
/// from its record, its neighbours and the openings in it, and finding those
/// takes a walk over the whole space.
static PLANS: Mutex<Vec<((usize, Handle), Arc<Plan>)>> = Mutex::new(Vec::new());

fn plans() -> std::sync::MutexGuard<'static, Vec<((usize, Handle), Arc<Plan>)>> {
    PLANS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn document_key(document: &Document) -> usize {
    std::ptr::from_ref(document) as usize
}

fn wall_lines(data: &ToolsetEntity, handle: Handle, document: &Document) -> Option<Vec<Line>> {
    let wall = Wall::read(data, document)?;
    let alone = || outline(&wall.frame, &wall.pieces(&[], &[]), &[], wall.tolerance());
    // A wall being drawn or dragged is not the one the drawing holds yet.
    let Some(stored) = document.get_entity(handle).filter(|_| !handle.is_null()) else {
        return Some(alone());
    };
    if arch_entity(document, handle).and_then(|stored| Wall::read(stored, document)).as_ref() != Some(&wall) {
        return Some(alone());
    }
    let key = (document_key(document), stored.common().owner_handle);
    let mut plans = plans();
    let known = plans.iter().position(|(k, _)| *k == key);
    if let Some((known, lines)) = known.and_then(|i| plans[i].1.walls.get(&handle)) {
        if *known == wall {
            return Some(lines.clone());
        }
    }
    let Some(block) = document.block_records.iter().find(|record| record.handle == key.1) else {
        return Some(alone());
    };
    let plan = Arc::new(Plan::new(document, block.entity_handles.iter().copied()));
    let lines = plan.walls.get(&handle).map(|(_, lines)| lines.clone());
    if let Some(i) = known {
        plans.remove(i);
    }
    plans.push((key, plan));
    Some(lines.unwrap_or_else(alone))
}

/// Forgets the plans: any drawing may have changed anywhere.
pub fn forget_plans() {
    plans().clear();
}

/// The walls that draw differently after `changed`: those a wall or opening
/// in it joins or cuts, or did before.
pub fn walls_redrawn(document: &Document, changed: &[Handle]) -> Vec<Handle> {
    let key = document_key(document);
    let mut plans = plans();
    let mut redrawn = Vec::new();
    for ((_, owner), plan) in plans.iter_mut().filter(|((of, _), _)| *of == key) {
        let joins = |handle: &Handle| {
            document.get_entity(*handle).is_some_and(|entity| entity.common().owner_handle == *owner)
                && arch_entity(document, *handle).is_some_and(is_member)
        };
        if !changed.iter().any(|handle| plan.members.contains(handle) || joins(handle)) {
            continue;
        }
        let mut members = plan.members.clone();
        members.extend(changed);
        members.retain(joins);
        let fresh = Plan::new(document, members.into_iter());
        redrawn.extend(
            fresh
                .walls
                .iter()
                .filter(|(handle, (_, lines))| plan.walls.get(handle).is_none_or(|(_, before)| before != lines))
                .map(|(handle, _)| *handle),
        );
        *plan = Arc::new(fresh);
    }
    redrawn
}

// ── Moving ──────────────────────────────────────────────────────────────────

/// How an anchor holds an opening on its wall: the distance along the wall
/// from one of its ends to the middle or one of the edges of the opening.
struct Held {
    anchor: Handle,
    record: AecRecord,
    wall: Handle,
    wall_frame: Frame,
    /// Along the wall, the point of the opening the anchor measures to.
    at: f64,
}

impl Held {
    fn read(body: &AecRecord, document: &Document) -> Option<Self> {
        let anchor = body.reference("anchor")?;
        let wall = host_wall(body, document)?;
        let wall_frame = Frame::read(arch_entity(document, wall)?.native_record().ok()?.body()?)?;
        let record = arch_object(document, anchor)?.native_record().ok()?;
        let point = record.body()?.object("along")?.integer("object_point")?;
        let at = Self::point(body, &wall_frame, point, document)?;
        Some(Self { anchor, record, wall, wall_frame, at })
    }

    fn point(body: &AecRecord, wall: &Frame, point: i32, document: &Document) -> Option<f64> {
        let frame = Frame::read(body)?;
        let width = body.real("width")?;
        let style = object_record(document, body.reference("style")?)?;
        let jamb = (total_width(body, style.body()?)? - width) / 2.0;
        let along = |x: f64| wall.local(frame.origin + frame.x * x).x;
        let (one, other) = (along(jamb), along(jamb + width));
        match point {
            0 => Some((one + other) / 2.0),
            1 => Some(one.min(other)),
            2 => Some(one.max(other)),
            _ => None,
        }
    }

    /// The record of the anchor once the opening is as `body` says.
    fn follow(mut self, body: &AecRecord, document: &Document) -> Option<(Handle, AecRecord)> {
        let along = self.record.body_mut()?.fields.iter_mut().find(|field| field.name == "along")?;
        let AecValue::Object(along) = &mut along.value else {
            return None;
        };
        let at = Self::point(body, &self.wall_frame, along.integer("object_point")?, document)?;
        let offset = along.real("offset")? + at - self.at;
        along.set("offset", AecValue::Real(offset)).then_some((self.anchor, self.record))
    }
}

/// `t` as a move or a turn in the plan, the ones a record can follow.
fn in_plan(t: &EntityTransform) -> Option<DAffine3> {
    match t {
        EntityTransform::Translate(by) => Some(DAffine3::from_translation(*by)),
        EntityTransform::Rotate { center, axis, angle_rad } if axis.x == 0.0 && axis.y == 0.0 && axis.z != 0.0 => Some(
            DAffine3::from_translation(*center)
                * DAffine3::from_rotation_z(angle_rad * axis.z.signum())
                * DAffine3::from_translation(-*center),
        ),
        _ => None,
    }
}

/// Whether the object `handle` can follow `t`: its record says where it
/// stands, and it draws from that record and not from a stored picture.
pub fn follows(document: &Document, handle: Handle, t: &EntityTransform) -> bool {
    in_plan(t).is_some()
        && document.get_entity(handle).is_some_and(|entity| {
            arch_entity(document, handle).is_some_and(|data| data.dwg_source_version == Some(document.version))
                && (decoded(entity, document).is_some() || plan_block(entity, document).is_some())
        })
}

/// The records `t` changes when it moves `handles`. A wall takes its openings
/// along; an opening moved without its wall slides along it, and the anchor
/// that holds it there changes too.
pub fn moved(document: &Document, handles: &[Handle], t: &EntityTransform) -> Vec<(Handle, AecRecord)> {
    let Some(map) = in_plan(t) else {
        return Vec::new();
    };
    let named: FxHashSet<Handle> = handles.iter().copied().collect();
    let is_wall = |handle: &Handle| arch_entity(document, *handle).is_some_and(|data| data.dxf_name == "AEC_WALL");
    let mut records = Vec::new();
    let mut place = |handle: Handle, carried: bool| -> Option<()> {
        let mut record = arch_entity(document, handle)?.native_record().ok()?;
        let held = Held::read(record.body()?, document);
        let on_moved_wall = held.as_ref().is_some_and(|held| named.contains(&held.wall));
        if carried && !on_moved_wall {
            return None;
        }
        let body = record.body_mut()?;
        let mut frame = Frame::read(body)?;
        let held = held.filter(|_| !on_moved_wall);
        if let Some(held) = &held {
            if !matches!(t, EntityTransform::Translate(_)) {
                return None;
            }
            let along = (map.transform_point3(frame.origin) - frame.origin).dot(held.wall_frame.x);
            frame.origin += held.wall_frame.x * along;
        } else {
            frame.origin = map.transform_point3(frame.origin);
            frame.x = map.transform_vector3(frame.x);
            frame.y = map.transform_vector3(frame.y);
            frame.z = map.transform_vector3(frame.z);
        }
        for (name, v) in [("origin", frame.origin), ("x_axis", frame.x), ("y_axis", frame.y), ("z_axis", frame.z)] {
            body.set(name, AecValue::Point(Vector3::new(v.x, v.y, v.z)));
        }
        if let Some(held) = held {
            let anchor = held.follow(body, document)?;
            records.push(anchor);
        }
        records.push((handle, record));
        Some(())
    };
    for handle in handles {
        place(*handle, false);
    }
    if handles.iter().any(is_wall) {
        for entity in document.entities() {
            let handle = entity.common().handle;
            if !named.contains(&handle) && arch_entity(document, handle).is_some_and(|data| !is_wall(&handle) && is_member(data)) {
                place(handle, true);
            }
        }
    }
    records
}

// ── Properties ──────────────────────────────────────────────────────────────

/// A size of the object the Properties panel edits: its row, the field of
/// the record it stands for, and its values that make sense.
struct Size {
    row: &'static str,
    field: &'static str,
    allowed: fn(f64) -> bool,
}

const SIZES: [Size; 7] = [
    Size { row: "arch_width", field: "width", allowed: |v| v > 0.0 },
    Size { row: "arch_height", field: "height", allowed: |v| v > 0.0 },
    Size { row: "arch_length", field: "length", allowed: |v| v > 0.0 },
    Size { row: "arch_open", field: "open_percent", allowed: |v| (0.0..=100.0).contains(&v) },
    Size { row: "arch_scale_x", field: "x_scale", allowed: |v| v != 0.0 },
    Size { row: "arch_scale_y", field: "y_scale", allowed: |v| v != 0.0 },
    Size { row: "arch_scale_z", field: "z_scale", allowed: |v| v != 0.0 },
];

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
    let EntityType::Extended(extended) = entity else {
        return Vec::new();
    };
    let ExtendedEntityData::Arch(data) = &extended.data else {
        return Vec::new();
    };
    let Ok(record) = data.native_record() else {
        return Vec::new();
    };
    let Some(body) = record.body() else {
        return Vec::new();
    };
    let mut props = Vec::new();
    if let Some(name) = body.reference("style").and_then(|style| listed_name(document, style)) {
        props.push(ro_prop(crate::t!("Style").as_ref(), "arch_style", name));
    }
    if let Some(name) = body.reference("definition").and_then(|definition| listed_name(document, definition)) {
        props.push(ro_prop(crate::t!("Name").as_ref(), "arch_definition", name));
    }
    for size in &SIZES {
        let Some(value) = body.real(size.field) else {
            continue;
        };
        props.push(match size.field {
            "width" => edit_prop(crate::t!("Width").as_ref(), size.row, value),
            "height" => edit_prop(crate::t!("Height").as_ref(), size.row, value),
            "length" => edit_prop(crate::t!("Length").as_ref(), size.row, value),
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
/// returns the objects that took it: none for a value the size cannot have.
/// An anchor that holds an opening by its middle or far edge follows.
pub fn set_size(document: &mut Document, handles: &[Handle], row: &str, typed: &str) -> Vec<Handle> {
    use crate::entities::common::{parse_prop, PropKind};
    let Some(size) = SIZES.iter().find(|size| size.row == row) else {
        return Vec::new();
    };
    let kind = if matches!(size.field, "width" | "height" | "length") { PropKind::Length } else { PropKind::Factor };
    let Some(value) = parse_prop(typed, kind).filter(|value| value.is_finite() && (size.allowed)(*value)) else {
        return Vec::new();
    };
    let mut records = Vec::new();
    let mut sized = Vec::new();
    for handle in handles {
        let Some(mut record) = arch_entity(document, *handle).and_then(|data| data.native_record().ok()) else {
            continue;
        };
        let held = record.body().and_then(|body| Held::read(body, document));
        if !record.body_mut().is_some_and(|body| body.set(size.field, AecValue::Real(value))) {
            continue;
        }
        records.extend(held.and_then(|held| held.follow(record.body()?, document)));
        records.push((*handle, record));
        sized.push(*handle);
    }
    if !sized.is_empty() && document::classes::arch::set_native_records(document, &records).is_ok() {
        sized
    } else {
        Vec::new()
    }
}
