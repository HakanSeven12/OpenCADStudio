//! Edits of architectural objects through their records: moved, turned,
//! mirrored, scaled, copied and resized, with the anchors that hold openings
//! in walls and the pictures other programs show kept in step.

use super::kinds;
use super::openings::Opening;
use super::walls::{keep_plans, modifiers_follow, wall_shift, walls_redrawn, Path};
use super::{arch_entity, arch_object, entity_record, extents, lines, object_record, on_wall, own, own_mut, Frame, Line};
use crate::entities::bounds::civil_drawn_cache;
use crate::entities::proxy_graphics::{decode, encode, Decoded, ProxyPolyline};
use crate::entities::transform::EntityTransform;
use document::classes::aec::{set_native_records, AecRecord, AecValue};
use document::entities::{CheckedProxyGraphicRecord, CheckedProxyGraphics, ProxyGraphicCommand};
use document::objects::ObjectType;
use document::types::{Handle, Vector3};
use document::{Document, EntityType};
use glam::{DAffine3, DMat3, DVec2, DVec3};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;

type Records = Vec<(Handle, AecRecord)>;

/// A transform a record can follow: in the plan, the same in every direction.
#[derive(Clone, Copy)]
struct Map {
    affine: DAffine3,
    scale: f64,
    mirrored: bool,
}

impl Map {
    fn read(t: &EntityTransform) -> Option<Self> {
        let m = crate::entities::transform::codec_transform(t).matrix.m;
        let [x, y, z, by] = [0, 1, 2, 3].map(|k| DVec3::new(m[0][k], m[1][k], m[2][k]));
        let scale = z.z;
        let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * scale;
        let even = scale > 0.0
            && scale.is_finite()
            && by.is_finite()
            && [z.x, z.y, x.z, y.z, x.dot(y) / scale].iter().all(|v| close(*v, 0.0))
            && close(x.length(), scale)
            && close(y.length(), scale);
        even.then(|| Self {
            affine: DAffine3::from_mat3_translation(DMat3::from_cols(x, y, z), by),
            scale,
            mirrored: x.cross(y).z < 0.0,
        })
    }

    /// Whether it only moves and turns.
    fn is_rigid(&self) -> bool {
        self.scale == 1.0 && !self.mirrored
    }

    fn is_shift(&self) -> bool {
        self.affine.matrix3 == DMat3::IDENTITY
    }

    fn direction(&self, v: DVec3) -> DVec3 {
        self.affine.transform_vector3(v).normalize_or(v)
    }
}

fn point(p: Vector3) -> DVec3 {
    super::vec3(p)
}

fn stored(p: DVec3) -> Vector3 {
    Vector3::new(p.x, p.y, p.z)
}

/// Runs `edit` over every number and point of a record and of what it owns.
pub(super) fn each_value(record: &mut AecRecord, edit: &mut impl FnMut(&str, &mut AecValue)) {
    for field in &mut record.fields {
        match &mut field.value {
            AecValue::Object(owned) | AecValue::Optional(Some(owned)) => each_value(owned, edit),
            value => edit(&field.name, value),
        }
    }
}

/// Makes the lengths of an object `by` times as long.
fn scale_sizes(body: &mut AecRecord, by: f64) {
    // The box around it, in its own axes.
    for field in body.fields.iter_mut().filter(|field| field.name.is_empty()) {
        if let AecValue::Point(p) = &mut field.value {
            *p = *p * by;
        }
    }
    each_value(body, &mut |name, value| match (name, value) {
        (
            "width" | "height" | "rise" | "length" | "radius" | "leaf" | "x_scale" | "y_scale" | "z_scale" | "vertex_x"
            | "vertex_y" | "end_x" | "end_y" | "depth" | "thickness" | "overhang" | "base_height" | "face_height" | "at" | "at_y"
            | "vertical_offset" | "horizontal_offset" | "handrail_height" | "guardrail_height" | "bottom_rail_height"
            | "baluster_spacing" | "post_spacing" | "x_size" | "y_size" | "x_bay" | "y_bay" | "x_start" | "x_end" | "y_start"
            | "y_end" | "start_depth" | "end_depth" | "lower_extension" | "subdivisions",
            AecValue::Real(size),
        ) => *size *= by,
        ("start" | "along" | "vertices" | "from" | "to", AecValue::Pair(p)) => *p = *p * by,
        ("offset" | "pivot", AecValue::Point(offset)) => *offset = *offset * by,
        _ => {}
    });
}

fn set_frame(body: &mut AecRecord, frame: &Frame) {
    for (name, v) in [("origin", frame.origin), ("x_axis", frame.x), ("y_axis", frame.y), ("z_axis", frame.z)] {
        body.set(name, AecValue::Point(stored(v)));
    }
}

/// `body`, of an object of the class `class`, where `map` puts it.
fn place(class: &str, body: &mut AecRecord, map: &Map) -> Option<()> {
    let frame = Frame::read(body)?;
    let mut placed = Frame {
        origin: map.affine.transform_point3(frame.origin),
        x: map.direction(frame.x),
        y: map.direction(frame.y),
        z: map.direction(frame.z),
    };
    if map.mirrored {
        match class {
            // Its own axes cannot be mirrored: the wall runs from its other
            // end, which leaves each layer on the side it was.
            "AEC_WALL" => {
                let path = Path::read(body)?;
                let end = frame.at(path.point(DVec2::new(path.length, 0.0)));
                let along = path.direction(path.length);
                let world = |v: DVec2| map.direction(frame.x * v.x + frame.y * v.y);
                placed.origin = map.affine.transform_point3(end.into());
                placed.x = -world(along);
                placed.y = world(along.perp());
            }
            "AEC_POLYGON" => {
                placed.y = -placed.y;
                each_value(body, &mut |name, value| {
                    if let ("vertex_y" | "end_y" | "bulge", AecValue::Real(value)) = (name, value) {
                        *value = -*value;
                    }
                });
            }
            // The text of a tag goes on reading.
            TAG if body.items("views").any(|view| view.items("attributes").next().is_some()) => {
                (placed.x, placed.y, placed.z) = (frame.x, frame.y, frame.z);
            }
            // The others stand in a frame of either hand.
            _ => {}
        }
    }
    set_frame(body, &placed);
    if map.scale != 1.0 {
        scale_sizes(body, map.scale);
    }
    if class == "AEC_WALL" && !map.is_rigid() {
        modifiers_follow(body, map.scale, map.mirrored);
    }
    Some(())
}

/// The base line of the wall an opening is in.
struct Host {
    frame: Frame,
    path: Path,
    width: f64,
    /// Across the base line, the middle of the wall.
    centre: f64,
}

impl Host {
    fn read(body: &AecRecord) -> Option<Self> {
        Some(Self {
            frame: Frame::read(body)?,
            path: Path::read(body)?,
            width: body.real("width")?,
            centre: wall_shift(body)?,
        })
    }

    /// Along the wall, across it and above its foot.
    fn place(&self, p: DVec3) -> DVec3 {
        let local = self.frame.local(p);
        self.path.place(local.truncate()).extend(local.z)
    }

    fn at(&self, p: DVec3) -> DVec3 {
        DVec3::from(self.frame.at(self.path.point(p.truncate()))) + self.frame.z * p.z
    }

    /// The direction the wall runs in at `s`.
    fn along(&self, s: f64) -> DVec3 {
        let along = self.path.direction(s);
        self.frame.x * along.x + self.frame.y * along.y
    }
}

/// Turns the opening `body` as the wall turns from `from` to `to`, and puts
/// its middle there: along the wall, across it from its middle, and up.
fn seat(
    class: &str,
    body: &mut AecRecord,
    document: &Document,
    (from, was): (&Host, f64),
    (to, at): (&Host, DVec3),
) -> Option<()> {
    let mut frame = Frame::read(body)?;
    let (old, new) = (from.along(was), to.along(at.x));
    if from.frame.z.dot(to.frame.z) > 0.0 && old.distance_squared(new) > 1e-24 {
        let across = |along: DVec3, z: DVec3| z.cross(along);
        let turned = |v: DVec3| {
            new * v.dot(old) + across(new, to.frame.z) * v.dot(across(old, from.frame.z)) + to.frame.z * v.dot(from.frame.z)
        };
        frame.x = turned(frame.x);
        frame.y = turned(frame.y);
    }
    let opening = Opening::of(class, body, document, Some(to.width))?;
    let middle = to.at(DVec3::new(at.x, at.y + to.centre, at.z));
    frame.origin = middle - frame.x * (opening.total / 2.0) - frame.y * opening.middle();
    set_frame(body, &frame);
    Some(())
}

/// Where the middle of an opening is on `host`: along it, across it from its
/// middle, and up.
fn seat_of(opening: &Opening, host: &Host) -> DVec3 {
    let middle = DVec2::new(opening.total / 2.0, opening.middle());
    host.place(opening.frame.at(middle).into()) - DVec3::Y * host.centre
}

/// A place for an opening in a wall.
pub struct Seat {
    pub origin: DVec3,
    pub x: DVec3,
    pub y: DVec3,
    pub z: DVec3,
    /// From the start of the wall to the nearer edge of the opening.
    pub along: f64,
    /// Whether it faces the right side of the wall.
    pub flipped: bool,
}

/// Where an opening `size` wide and high of the style `style` lies in the
/// wall `wall`, its middle beside `at` and its front on that side: `at_end`
/// has it reach the nearer end of the wall instead. `None` when the wall is
/// too short or too low for it.
pub fn seat_at(
    document: &Document,
    wall: Handle,
    at: DVec3,
    size: DVec2,
    sill: f64,
    style: Option<Handle>,
    at_end: bool,
) -> Option<Seat> {
    let data = arch_entity(document, wall).filter(|data| data.dxf_name == "AEC_WALL")?;
    let record = data.native_record().ok()?;
    let host = Host::read(record.body()?)?;
    let (place, half) = (host.place(at), size.x / 2.0);
    let length = host.path.length;
    let fits = length >= size.x && sill >= 0.0 && sill + size.y <= record.body()?.real("height")? * (1.0 + 1e-9);
    if !fits {
        return None;
    }
    let middle = match (at_end, place.x < length / 2.0) {
        (true, true) => half,
        (true, false) => length - half,
        _ => place.x.clamp(half, length - half),
    };
    let style = style.and_then(|style| object_record(document, style));
    let depth = style.as_ref().and_then(|style| {
        let style = style.body()?;
        if style.integer("follows_wall")? == 1 { Some(host.width) } else { style.real("frame_depth") }
    });
    let z = host.frame.z;
    let along = host.along(middle);
    let flipped = place.y < host.centre;
    let (x, y) = if flipped { (along, -z.cross(along)) } else { (along, z.cross(along)) };
    let centre = host.at(DVec3::new(middle, host.centre, sill));
    let origin = centre - x * half - y * (depth.unwrap_or(0.0) / 2.0);
    Some(Seat { origin, x, y, z, along: middle - half, flipped })
}

/// The outline of a wall on the ground, as if it had no openings; `None` for
/// another object.
pub fn wall_outline(entity: &EntityType) -> Option<Vec<DVec3>> {
    let data = super::arch_data(entity).filter(|data| data.dxf_name == "AEC_WALL")?;
    let host = Host::read(data.native_record().ok()?.body()?)?;
    // Points enough for an arc; a straight wall needs only its ends.
    const CHORDS: usize = 32;
    let chords = if host.along(0.0) == host.along(host.path.length) { 1 } else { CHORDS };
    let side = |across: f64| {
        let at = move |k: usize| DVec3::new(host.path.length * k as f64 / chords as f64, across, 0.0);
        (0..=chords).map(|k| host.at(at(k))).collect::<Vec<_>>()
    };
    let half = host.width / 2.0;
    let mut outline = side(host.centre - half);
    outline.extend(side(host.centre + half).into_iter().rev());
    Some(outline)
}

/// Moves the opening `body` along the wall that holds it, as far as `map`
/// takes it that way. `None` when it would no longer lie in the wall.
fn slide(class: &str, body: &mut AecRecord, document: &Document, host: &Host, map: &Map) -> Option<()> {
    let before = Opening::of(class, body, document, Some(host.width))?;
    let from = seat_of(&before, host);
    let middle = host.at(from + DVec3::Y * host.centre);
    let to = DVec3::new(host.place(map.affine.transform_point3(middle)).x, from.y, from.z);
    if map.is_shift() {
        return seat(class, body, document, (host, from.x), (host, to));
    }
    place(class, body, map)?;
    let parallel = Frame::read(body)?.x.dot(host.along(to.x)).abs() > 1.0 - 1e-6;
    parallel.then(|| seat(class, body, document, (host, to.x), (host, to)))?
}

/// The anchor of the opening `handle` once the records are as in `changed`;
/// `None` when it stays as it is.
fn anchored(document: &Document, handle: Handle, changed: &FxHashMap<Handle, AecRecord>, map: Option<&Map>) -> Option<(Handle, AecRecord)> {
    let data = arch_entity(document, handle)?;
    let old = data.native_record().ok()?;
    let (wall, anchor) = on_wall(old.body()?, document)?;
    let old_wall = arch_entity(document, wall)?.native_record().ok()?;
    let new = changed.get(&handle).unwrap_or(&old);
    let new_wall = changed.get(&wall).unwrap_or(&old_wall);
    let before = object_record(document, anchor)?;
    let mut record = before.clone();

    // The middle and the two edges of what it leaves free, along the wall.
    let along = |body: &AecRecord, host: &Host| {
        let opening = Opening::of(&data.dxf_name, body, document, Some(host.width))?;
        let half = body.real("width")? / 2.0;
        let at = |x: f64| host.place(opening.frame.at(DVec2::new(opening.total / 2.0 + x, opening.middle())).into()).x;
        let (one, other) = (at(-half), at(half));
        Some([at(0.0), one.min(other), one.max(other)])
    };
    let (old_host, host) = (Host::read(old_wall.body()?)?, Host::read(new_wall.body()?)?);
    let (was, is) = (along(old.body()?, &old_host)?, along(new.body()?, &host)?);
    let base = |host: &Host, point: usize| [0.0, host.path.length, host.path.length / 2.0].get(point).copied();
    // A mirrored wall runs from its other end.
    let reversed = map.is_some_and(|map| map.mirrored) && changed.contains_key(&wall);

    let body = record.body_mut()?;
    let scale = if changed.contains_key(&wall) { map.map_or(1.0, |map| map.scale) } else { 1.0 };
    for (name, along) in [("along", true), ("across", false), ("above", false)] {
        let field = body.fields.iter_mut().find(|field| field.name == name)?;
        let (AecValue::Object(hold) | AecValue::Optional(Some(hold))) = &mut field.value else {
            return None;
        };
        let offset = hold.real("offset")?;
        if !along {
            hold.set("offset", AecValue::Real(offset * scale));
            continue;
        }
        let curve = usize::try_from(hold.integer("curve_point")?).ok()?;
        let object = usize::try_from(hold.integer("object_point")?).ok()?;
        let (new_curve, new_object) = if reversed {
            ([1, 0, 2].get(curve).copied()?, [0, 2, 1].get(object).copied()?)
        } else {
            (curve, object)
        };
        let from = was.get(object)? - base(&old_host, curve)?;
        let to = is.get(new_object)? - base(&host, new_curve)?;
        // Left as stored when nothing but noise of the numbers changed.
        if (to - from).abs() > 1e-9 * host.width || reversed {
            hold.set("offset", AecValue::Real(offset + to - from));
        }
        hold.set("curve_point", AecValue::Short(new_curve as i16));
        hold.set("object_point", AecValue::Short(new_object as i16));
    }
    let frame = Frame::read(new.body()?)?;
    let run = host.along(is[0]);
    let opposite = i16::from(frame.x.dot(run) < 0.0) + 2 * i16::from(frame.y.dot(host.frame.z.cross(run)) < 0.0);
    body.set("opposite", AecValue::Short(opposite));
    (record != before).then_some((anchor, record))
}

/// The openings held by one of `walls`.
fn openings_in(document: &Document, walls: &FxHashSet<Handle>) -> Vec<Handle> {
    if walls.is_empty() {
        return Vec::new();
    }
    document
        .entities()
        .map(|entity| entity.common().handle)
        .filter(|handle| {
            arch_entity(document, *handle)
                .filter(|data| is_opening(&data.dxf_name))
                .and_then(|data| on_wall(data.native_record().ok()?.body()?, document))
                .is_some_and(|(wall, _)| walls.contains(&wall))
        })
        .collect()
}

/// What goes with `handles` and is not in it itself: the openings held by a
/// wall, and the tags of all of these.
pub fn held_by(document: &Document, handles: &[Handle]) -> Vec<Handle> {
    let mut held = openings_in(document, &walls_of(document, handles));
    let objects = handles.iter().chain(&held).copied().collect();
    held.extend(tags_of(document, &objects).into_iter().map(|tag| tag.handle));
    held.retain(|handle| !handles.contains(handle));
    held
}

/// The tags that go with `handles` and are not in it themselves.
pub fn tags_held_by(document: &Document, handles: &[Handle]) -> Vec<Handle> {
    let is_tag = |handle: &Handle| arch_entity(document, *handle).is_some_and(|data| data.dxf_name == TAG);
    held_by(document, handles).into_iter().filter(is_tag).collect()
}

const TAG: &str = "AEC_MVBLOCK_REF";

struct HeldTag {
    handle: Handle,
    anchor: Handle,
    object: Handle,
}

/// The tags of `objects`.
fn tags_of(document: &Document, objects: &FxHashSet<Handle>) -> Vec<HeldTag> {
    if objects.is_empty() || document.classes.get_by_name(TAG).is_none() {
        return Vec::new();
    }
    let read = |handle: Handle| {
        let data = arch_entity(document, handle).filter(|data| data.dxf_name == TAG)?;
        let anchor = arch_object(document, data.native_record().ok()?.body()?.reference("anchor")?)?;
        if !matches!(anchor.dxf_name.as_str(), "AEC_ANCHOR_EXTENDED_TAG_TO_ENT" | "AEC_ANCHOR_TAG_TO_ENT") {
            return None;
        }
        let object = anchor.native_record().ok()?.body()?.reference("target")?;
        objects.contains(&object).then_some(HeldTag { handle, anchor: anchor.handle, object })
    };
    document.entities().filter_map(|entity| read(entity.common().handle)).collect()
}

/// The anchors of the tags of `changed`, which repeat the frame the object
/// stands in.
fn tag_anchors(document: &Document, changed: &FxHashMap<Handle, AecRecord>) -> Records {
    let follow = |tag: HeldTag| {
        let frame = Frame::read(changed.get(&tag.object)?.body()?)?;
        let before = object_record(document, tag.anchor)?;
        let mut record = before.clone();
        let mut frame = [frame.origin, frame.x, frame.y, frame.z].into_iter();
        each_value(record.body_mut()?, &mut |_, value| {
            if let AecValue::Point(held) = value {
                *held = frame.next().map_or(*held, stored);
            }
        });
        (record != before).then_some((tag.anchor, record))
    };
    tags_of(document, &changed.keys().copied().collect()).into_iter().filter_map(follow).collect()
}

fn walls_of(document: &Document, handles: &[Handle]) -> FxHashSet<Handle> {
    let is_wall = |handle: &Handle| arch_entity(document, *handle).is_some_and(|data| data.dxf_name == "AEC_WALL");
    handles.iter().copied().filter(is_wall).collect()
}

fn is_opening(class: &str) -> bool {
    matches!(class, "AEC_DOOR" | "AEC_WINDOW" | "AEC_OPENING" | "AEC_WINDOW_ASSEMBLY")
}

/// Whether the object `handle` can follow `t`: its record says where it
/// stands, and nothing in it that is not understood would be left behind.
pub fn follows(document: &Document, handle: Handle, t: &EntityTransform) -> bool {
    if is_other(document, handle) {
        return moved_other(document, handle, t).is_some();
    }
    let follow = || {
        let map = Map::read(t)?;
        let data = arch_entity(document, handle)?;
        let record = data.native_record().ok()?;
        let body = record.body()?;
        Frame::read(body)?;
        Some(match data.dxf_name.as_str() {
            "AEC_DOOR" | "AEC_WINDOW" | "AEC_OPENING" | "AEC_POLYGON" | "AEC_MVBLOCK_REF" => true,
            // What is given along a wall (its roof line, the changes to its
            // section) turns and moves with it, and no more.
            "AEC_WALL" => {
                map.is_rigid()
                    || body.fields.iter().filter(|field| field.name.is_empty()).all(|field| match &field.value {
                        AecValue::Object(list) => list.all("item").next().is_none(),
                        _ => true,
                    })
            }
            // Sizes that only its style gives would stay as they were.
            "AEC_STAIR" | "AEC_MASKBLOCK_REF" => map.is_rigid(),
            "AEC_MASS_ELEM" | "AEC_ROOF" | "AEC_ROOFSLAB" | "AEC_SLAB" | "AEC_SPACE" | "AEC_COLUMN_GRID" | "AEC_CEILING_GRID"
            | "AEC_BDG_SECTIONLINE" | "AEC_BDG_ELEVLINE" | "AEC_2D_SECTION" => {
                let mut understood = true;
                let mut body = body.clone();
                each_value(&mut body, &mut |name, value| {
                    understood &= !(name.is_empty() && matches!(value, AecValue::Real(size) if *size != 0.0));
                });
                map.scale == 1.0 || understood
            }
            class if kinds::is_known(class) => map.is_rigid() || (map.scale == 1.0 && class != "AECS_MEMBER"),
            _ => false,
        })
    };
    follow().unwrap_or(false)
}

/// The records `t` changes when it moves `handles`. A wall takes its openings
/// along; an opening moved without its wall slides along it. The anchors that
/// hold the openings change too.
fn moved(document: &Document, handles: &[Handle], map: &Map) -> Records {
    let class = |handle: &Handle| arch_entity(document, *handle).map(|data| data.dxf_name.as_str());
    let body_of = |handle: Handle| arch_entity(document, handle)?.native_record().ok();
    let mut changed: FxHashMap<Handle, AecRecord> = FxHashMap::default();
    for &handle in handles.iter().filter(|handle| class(handle).is_some_and(|class| !is_opening(class))) {
        if let Some(mut record) = body_of(handle) {
            let class = class(&handle).unwrap_or_default();
            if record.body_mut().and_then(|body| place(class, body, map)).is_some() {
                changed.insert(handle, record);
            }
        }
    }
    let walls: FxHashSet<Handle> =
        changed.keys().copied().filter(|handle| class(handle) == Some("AEC_WALL")).collect();
    let mut openings: Vec<Handle> = handles.iter().copied().filter(|h| class(h).is_some_and(is_opening)).collect();
    openings.extend(openings_in(document, &walls));
    openings.sort_unstable_by_key(|handle| handle.value());
    openings.dedup();
    for &handle in &openings {
        let mut follow = || {
            let class = class(&handle)?;
            let mut record = body_of(handle)?;
            let host = on_wall(record.body()?, document).map(|(wall, _)| wall);
            let body = record.body_mut()?;
            match host.filter(|wall| !walls.contains(wall)) {
                Some(wall) => slide(class, body, document, &Host::read(body_of(wall)?.body()?)?, map)?,
                None => {
                    // Its frame keeps the sizes its style gives, so it is
                    // the middle that goes where `map` takes it.
                    let wall = host.and_then(|wall| changed.get(&wall)).and_then(|wall| wall.body()?.real("width"));
                    let middle = |body: &AecRecord, width: Option<f64>| {
                        let opening = Opening::of(class, body, document, width)?;
                        Some(DVec3::from(opening.frame.at(DVec2::new(opening.total / 2.0, opening.middle()))))
                    };
                    let was = middle(body, wall.map(|width| width / map.scale));
                    place(class, body, map)?;
                    if let Some((was, is)) = was.zip(middle(body, wall)).filter(|_| map.scale != 1.0) {
                        let mut frame = Frame::read(body)?;
                        frame.origin += map.affine.transform_point3(was) - is;
                        set_frame(body, &frame);
                    }
                }
            }
            changed.insert(handle, record);
            Some(())
        };
        follow();
    }
    let anchors: Records = openings.iter().filter_map(|h| anchored(document, *h, &changed, Some(map))).collect();
    anchors.into_iter().chain(tag_anchors(document, &changed)).chain(changed).collect()
}

/// What an edit changed, as it was before.
#[derive(Default)]
pub struct Written {
    pub entities: Vec<(Handle, Option<Arc<EntityType>>)>,
    pub objects: Vec<(Handle, Option<ObjectType>)>,
    /// Walls that draw differently with their records unchanged.
    pub redrawn: Vec<Handle>,
}

impl Written {
    /// The entities to draw again.
    pub fn changed(&self) -> impl Iterator<Item = Handle> + '_ {
        self.entities.iter().map(|(handle, _)| *handle).chain(self.redrawn.iter().copied())
    }
}

/// Whether the object is of the building services, piping or mechanical kinds.
fn is_other(document: &Document, handle: Handle) -> bool {
    arch_entity(document, handle).is_some_and(|data| !data.dxf_name.starts_with("AEC")) || is_service(document, handle)
}

fn is_service(document: &Document, handle: Handle) -> bool {
    arch_entity(document, handle).is_some_and(|data| data.dxf_name.starts_with("AECB_"))
}

/// The record of such an object as `t` moves it.
fn moved_other(document: &Document, handle: Handle, t: &EntityTransform) -> Option<AecRecord> {
    use document::classes::{aec::mep, mechanical, plant};
    let mut record = entity_record(document, handle)?;
    if record.class_name == "AecbDbLabelCurve" {
        super::mep::slide(record.body_mut()?, document, &Map::read(t)?.affine)?;
        return Some(record);
    }
    let t = crate::entities::transform::codec_transform(t);
    let moved = if is_service(document, handle) {
        mep::transform_record(&mut record, &t)
    } else if record.class_name.starts_with("AcPp") {
        plant::transform_record(&mut record, &t)
    } else {
        mechanical::transform_record(&mut record, &t)
    };
    moved.then_some(record)
}

/// Moves `handles` by their records, and what has to follow them.
pub fn transform(document: &mut Document, handles: &[Handle], t: &EntityTransform) -> Option<Written> {
    let map = Map::read(t)?;
    let (others, handles): (Vec<Handle>, Vec<Handle>) = handles.iter().partition(|handle| is_other(document, **handle));
    let mut records = moved(document, &handles, &map);
    // A label goes with the run it stands on.
    let carried = labels_on(document, &others);
    records.extend(others.into_iter().filter_map(|handle| {
        let record = if carried.contains(&handle) { entity_record(document, handle) } else { moved_other(document, handle, t) };
        Some((handle, record?))
    }));
    (!records.is_empty()).then(|| write(document, records, Some(&map)))?
}

/// Writes `records` and brings the stored pictures in step: moved by `map`,
/// or drawn again after a change of size. `None` when nothing was written.
fn write(document: &mut Document, records: Records, map: Option<&Map>) -> Option<Written> {
    struct Before {
        picture: Option<Vec<u8>>,
        lines: Option<Vec<Line>>,
        extents: Option<(DVec3, DVec3)>,
    }
    let handles: Vec<Handle> = records.iter().map(|(handle, _)| *handle).collect();
    keep_plans(document, &handles);
    let mut written = Written::default();
    let mut before: FxHashMap<Handle, Before> = FxHashMap::default();
    for &handle in &handles {
        let Some(entity) = document.get_entity_arc(handle) else {
            written.objects.push((handle, document.objects.get(&handle).cloned()));
            continue;
        };
        let picture = entity.common().graphic_data.clone();
        let drawn = picture.as_deref().map(civil_drawn_cache);
        before.insert(
            handle,
            Before {
                lines: drawn.filter(|drawn| *drawn).and_then(|_| lines(&entity, document)),
                extents: drawn.filter(|drawn| !*drawn && map.is_none()).and_then(|_| extents(&entity, document)),
                picture,
            },
        );
        written.entities.push((handle, Some(entity)));
    }
    set_native_records(document, &records).ok()?;
    let mut pictures: Vec<(Handle, Vec<u8>)> = Vec::new();
    for (handle, before) in &before {
        let (Some(old), Some(entity)) = (&before.picture, document.get_entity(*handle)) else {
            continue;
        };
        let picture = if !civil_drawn_cache(old) {
            match map {
                Some(map) => moved_placeholder(old, &map.affine),
                None => (|| stretched(before.extents?, extents(entity, document)?))()
                    .and_then(|affine| moved_placeholder(old, &affine)),
            }
        } else {
            let now = lines(entity, document);
            let same = map.is_some_and(|map| match (&before.lines, &now) {
                (Some(before), Some(now)) => follow_lines(before, now, map),
                _ => true,
            });
            match (map.filter(|_| same), now) {
                (Some(map), _) => moved_picture(old, &map.affine),
                (None, Some(now)) => redrawn_picture(old, now),
                (None, None) => None,
            }
        };
        pictures.extend(picture.map(|picture| (*handle, picture)));
    }
    store_pictures(document, pictures);
    let neighbours = redraw_neighbours(document, &handles);
    written.entities.extend(neighbours.entities);
    written.redrawn = neighbours.redrawn;
    Some(written)
}

/// Draws the stored pictures of the walls again that `changed` joined, cut
/// or left: a wall of `changed` has its own already.
pub fn redraw_neighbours(document: &mut Document, changed: &[Handle]) -> Written {
    let mut redrawn = walls_redrawn(document, changed);
    redrawn.retain(|handle| !changed.contains(handle));
    let pictures: Vec<(Handle, Vec<u8>)> = redrawn
        .iter()
        .filter_map(|&handle| {
            let entity = document.get_entity(handle)?;
            let old = entity.common().graphic_data.as_deref().filter(|old| civil_drawn_cache(old))?;
            Some((handle, redrawn_picture(old, lines(entity, document)?)?))
        })
        .collect();
    let mut entities: Vec<_> =
        pictures.iter().map(|(handle, _)| (*handle, document.get_entity_arc(*handle))).collect();
    redrawn.retain(|handle| !pictures.iter().any(|(other, _)| other == handle));
    store_pictures(document, pictures);
    for label in labels_on(document, changed).into_iter().filter(|label| !changed.contains(label)) {
        // Its picture is of the place it had: the record says where it is.
        match document.get_entity_arc(label) {
            Some(entity) if entity.common().graphic_data.is_some() => {
                let record = entity_record(document, label);
                if let Some(entity) = document.get_entity_mut(label) {
                    entity.common_mut().graphic_data = None;
                }
                let _ = set_native_records(document, &record.map(|record| (label, record)).into_iter().collect::<Records>());
                entities.push((label, Some(entity)));
            }
            _ => redrawn.push(label),
        }
    }
    Written { entities, objects: Vec::new(), redrawn }
}

/// The labels that stand on the runs in `changed`.
fn labels_on(document: &Document, changed: &[Handle]) -> Vec<Handle> {
    const LABEL: &str = "AECB_LABEL_CURVE";
    if document.classes.get_by_name(LABEL).is_none() {
        return Vec::new();
    }
    let on_changed = |handle: &Handle| {
        let record = arch_entity(document, *handle).filter(|data| data.dxf_name == LABEL).and_then(|data| data.native_record().ok());
        let curve = record.and_then(|record| record.body()?.reference("curve"));
        curve.is_some_and(|curve| changed.contains(&curve))
    };
    document.entities().map(|entity| entity.common().handle).filter(on_changed).collect()
}

/// Gives the entities their new pictures, in the drawing and in the records
/// it was read from.
fn store_pictures(document: &mut Document, pictures: Vec<(Handle, Vec<u8>)>) {
    let mut records = Records::new();
    for (handle, picture) in pictures {
        let Some(record) = entity_record(document, handle) else {
            continue;
        };
        if let Some(entity) = document.get_entity_mut(handle) {
            entity.common_mut().graphic_data = Some(picture);
            records.push((handle, record));
        }
    }
    // The same records were written before, or read from the file.
    let _ = set_native_records(document, &records);
}

/// Whether `now` is `before` as `map` moves it.
fn follow_lines(before: &[Line], now: &[Line], map: &Map) -> bool {
    let points = |lines: &[Line]| lines.iter().flatten().map(|p| DVec3::from(*p)).collect::<Vec<_>>();
    let (before, now) = (points(before), points(now));
    let size = now.iter().fold(DVec3::ZERO, |size, p| size.max((*p - now[0]).abs())).max_element();
    // A mirrored wall draws the same lines the other way round.
    let near = |p: DVec3, q: DVec3| p.distance(q) <= 1e-6 * size.max(1.0);
    before.len() == now.len()
        && before.iter().all(|p| {
            let p = map.affine.transform_point3(*p);
            now.iter().any(|q| near(p, *q))
        })
}

/// The map from the box `from` to the box `to`.
fn stretched(from: (DVec3, DVec3), to: (DVec3, DVec3)) -> Option<DAffine3> {
    let (old, new) = (from.1 - from.0, to.1 - to.0);
    let by = DVec3::from_array(std::array::from_fn(|k| if old[k] > 0.0 { new[k] / old[k] } else { 1.0 }));
    by.is_finite().then(|| DAffine3::from_translation(to.0) * DAffine3::from_scale(by) * DAffine3::from_translation(-from.0))
}

/// The placeholder of an object that moved: its class name and a box.
fn moved_placeholder(picture: &[u8], map: &DAffine3) -> Option<Vec<u8>> {
    use CheckedProxyGraphicRecord as R;
    let mut graphics = CheckedProxyGraphics::decode_checked(picture).ok()?;
    let moved = |p: &mut Vector3| *p = stored(map.transform_point3(point(*p)));
    for record in &mut graphics.records {
        match record {
            R::UnicodeText(text) => {
                moved(&mut text.position);
                let direction = point(text.direction);
                text.direction = stored(map.transform_vector3(direction).normalize_or(direction));
            }
            R::Command(ProxyGraphicCommand::Polyline(points) | ProxyGraphicCommand::Polygon(points)) => {
                points.iter_mut().for_each(moved);
            }
            _ => {}
        }
    }
    graphics.encode_checked().ok()
}

const PUSH: u32 = 29;
const POP: u32 = 31;

/// The picture of an object that moved: the same records under a transform.
fn moved_picture(picture: &[u8], map: &DAffine3) -> Option<Vec<u8>> {
    let word = |at: usize| Some(u32::from_le_bytes(picture.get(at..at + 4)?.try_into().ok()?));
    let (total, count) = (word(0)? as usize, word(4)?);
    let (mut at, mut depth) = (8, 0);
    let mut map = *map;
    // Whether the first record opens a transform the last one closes.
    let mut wrapped = word(12) == Some(PUSH);
    for i in 0..count {
        let (size, kind) = (word(at)? as usize, word(at + 4)?);
        match kind {
            // Both forms of opening a transform.
            PUSH | 30 => depth += 1,
            POP => depth -= 1,
            _ => {}
        }
        wrapped &= depth > 0 || i + 1 == count;
        at += size.max(8);
    }
    if at > picture.len() || total > picture.len() {
        return None;
    }
    let mut inside = 8..at;
    let mut inner_count = count;
    if wrapped && count >= 2 {
        let own: Vec<f64> =
            picture.get(16..144)?.as_chunks::<8>().0.iter().map(|v| f64::from_le_bytes(*v)).collect();
        let column = |k: usize| DVec3::new(own[k], own[k + 4], own[k + 8]);
        map *= DAffine3::from_cols(column(0), column(1), column(2), column(3));
        inside = 144..at - 8;
        inner_count -= 2;
    }
    let mut out = Vec::with_capacity(inside.len() + 152);
    let mut put = |bytes: &[u8]| out.extend_from_slice(bytes);
    let size = u32::try_from(8 + 136 + inside.len() + 8).ok()?;
    [size, inner_count + 2, 136, PUSH].iter().for_each(|v| put(&v.to_le_bytes()));
    let columns = [map.matrix3.x_axis, map.matrix3.y_axis, map.matrix3.z_axis, map.translation];
    for row in 0..4 {
        for (k, column) in columns.iter().enumerate() {
            let value = if row < 3 { column[row] } else { f64::from(u8::from(k == 3)) };
            put(&value.to_le_bytes());
        }
    }
    put(picture.get(inside)?);
    [8, POP].iter().for_each(|v: &u32| put(&v.to_le_bytes()));
    Some(out)
}

/// The picture of an object that draws `lines` now, in the style it had.
fn redrawn_picture(picture: &[u8], lines: Vec<Line>) -> Option<Vec<u8>> {
    let style = decode(picture).polylines.first()?.style;
    let polylines = lines.into_iter().map(|line| ProxyPolyline { points: Arc::new(line), style }).collect();
    encode(&Decoded { polylines, ..Decoded::default() })
}

/// Gives the copies among `copies` (source to copy) what they cannot share
/// with their sources: an anchor and an identifier of their own. Returns the
/// objects this adds.
pub fn adopt_copies(document: &mut Document, copies: &FxHashMap<Handle, Handle>, new_id: impl Fn() -> String) -> Option<Vec<Handle>> {
    let mut added = Vec::new();
    let mut records = Records::new();
    for &copy in copies.values() {
        let Some(mut record) = entity_record(document, copy) else {
            continue;
        };
        if is_other(document, copy) {
            // Copies join each other, a run nothing that was not copied.
            let run = is_service(document, copy) && record.class_name != "AecbDbLabelCurve";
            each_value(&mut record, &mut |_, value| {
                if let AecValue::Reference(handle, _) = value {
                    let kept = if run && document.get_entity(*handle).is_some() { Handle::NULL } else { *handle };
                    *handle = copies.get(handle).copied().unwrap_or(kept);
                }
            });
        }
        let Some(body) = own_mut(&mut record) else {
            continue;
        };
        if body.text("identifier").is_some_and(|id| !id.is_empty()) {
            body.set("identifier", AecValue::Text(new_id()));
        }
        let anchor = body.reference("anchor").filter(|anchor| arch_object(document, *anchor).is_some());
        if let Some((toolset, held)) = anchor.and_then(|anchor| document.objects.get(&anchor)?.toolset_record()) {
            let (mut anchor, mut hold) = (held.clone(), held.native_record().ok()?);
            anchor.handle = document.allocate_handle();
            anchor.owner = copy;
            anchor.xdictionary_handle = None;
            let held_by = |handle: Handle| copies.get(&handle).copied().unwrap_or(handle);
            anchor.reactors.iter_mut().for_each(|reactor| *reactor = held_by(*reactor));
            each_value(hold.body_mut()?, &mut |_, value| {
                if let AecValue::Reference(handle, _) = value {
                    *handle = held_by(*handle);
                }
            });
            body.set("anchor", AecValue::Reference(anchor.handle, 3));
            added.push(anchor.handle);
            records.push((anchor.handle, hold));
            document.objects.insert(anchor.handle, ObjectType::from_toolset(toolset, anchor).ok()?);
        }
        records.push((copy, record));
    }
    set_native_records(document, &records).ok()?;
    Some(added)
}

/// Gives the size `field` of `handles` the value `value`, and returns the
/// objects that took it.
pub(super) fn resize(document: &mut Document, handles: &[Handle], field: &str, value: f64) -> Option<(Vec<Handle>, Written)> {
    let mut changed: FxHashMap<Handle, AecRecord> = FxHashMap::default();
    for &handle in handles {
        let Some(entity) = document.get_entity(handle) else { continue };
        // A picture that cannot be drawn again would show the old size.
        let drawn = entity.common().graphic_data.as_deref().is_some_and(civil_drawn_cache);
        if drawn && lines(entity, document).is_none() {
            continue;
        }
        let Some(mut record) = entity_record(document, handle) else {
            continue;
        };
        let alone = super::facts::resizable(&record.class_name);
        if alone && own_mut(&mut record).is_some_and(|body| body.set(field, AecValue::Real(value))) {
            changed.insert(handle, record);
        }
    }
    let sized: Vec<Handle> = changed.keys().copied().collect();
    let held = openings_in(document, &walls_of(document, &sized));
    // Openings stay where they are along a wall that changes, in its middle.
    for &handle in &held {
        let mut follow = || {
            let data = arch_entity(document, handle)?;
            let old = data.native_record().ok()?;
            let (wall, _) = on_wall(old.body()?, document)?;
            let from = Host::read(arch_entity(document, wall)?.native_record().ok()?.body()?)?;
            let to = Host::read(changed.get(&wall)?.body()?)?;
            let at = seat_of(&Opening::of(&data.dxf_name, old.body()?, document, Some(from.width))?, &from);
            let mut record = changed.get(&handle).cloned().unwrap_or(old);
            let before = record.clone();
            seat(&data.dxf_name, record.body_mut()?, document, (&from, at.x), (&to, at))?;
            let shift = |r: &AecRecord| Some(point(r.body()?.point("origin")?));
            if shift(&record)?.distance(shift(&before)?) > 1e-9 * to.width {
                changed.insert(handle, record);
            }
            Some(())
        };
        follow();
    }
    let mut openings: Vec<Handle> = changed.keys().copied().chain(held).collect();
    openings.sort_unstable_by_key(|handle| handle.value());
    openings.dedup();
    let anchors: Records = openings.iter().filter_map(|h| anchored(document, *h, &changed, None)).collect();
    let records: Records = anchors.into_iter().chain(changed).collect();
    (!sized.is_empty()).then_some(())?;
    Some((sized, write(document, records, None)?))
}

/// Makes the reference `name` of `body` point to `to`, as the kind of
/// reference it is.
pub(super) fn own_reference(body: &mut AecRecord, name: &str, to: Handle) -> bool {
    match body.fields.iter_mut().find(|field| field.name == name).map(|field| &mut field.value) {
        Some(AecValue::Reference(handle, _)) => {
            *handle = to;
            true
        }
        _ => false,
    }
}

/// Where each opening of `handles` that a wall holds is on it.
fn seats(document: &Document, handles: &[Handle]) -> FxHashMap<Handle, DVec3> {
    let seat = |handle: Handle| {
        let data = arch_entity(document, handle).filter(|data| is_opening(&data.dxf_name))?;
        let record = data.native_record().ok()?;
        let host = host_of(document, record.body()?)?;
        Some((handle, seat_of(&Opening::of(&data.dxf_name, record.body()?, document, Some(host.width))?, &host)))
    };
    handles.iter().filter_map(|handle| seat(*handle)).collect()
}

fn host_of(document: &Document, opening: &AecRecord) -> Option<Host> {
    let (wall, _) = on_wall(opening, document)?;
    Host::read(arch_entity(document, wall)?.native_record().ok()?.body()?)
}

/// The middle of an opening on the wall that holds it: along the wall, across
/// it from its middle, and up.
pub fn opening_middle(document: &Document, opening: Handle) -> Option<DVec3> {
    seats(document, &[opening]).remove(&opening)
}

/// Writes `records` with every opening of `seats` in the place it had: a
/// frame of another size leaves its middle where it was.
fn reseated(document: &mut Document, records: Records, seats: &FxHashMap<Handle, DVec3>) -> Option<Written> {
    let mut changed: FxHashMap<Handle, AecRecord> = records.into_iter().collect();
    for (&handle, &at) in seats {
        let class = arch_entity(document, handle)?.dxf_name.clone();
        let Some(body) = changed.get_mut(&handle).and_then(AecRecord::body_mut) else { continue };
        if let Some(host) = host_of(document, &*body) {
            seat(&class, body, document, (&host, at.x), (&host, at))?;
        }
    }
    let anchors: Records = seats.keys().filter_map(|handle| anchored(document, *handle, &changed, None)).collect();
    write(document, anchors.into_iter().chain(changed).collect(), None)
}

/// Gives each object the style beside it, and returns those that took it.
pub(super) fn restyle(document: &mut Document, styled: &[(Handle, Handle)]) -> Option<(Vec<Handle>, Written)> {
    let mut records = Records::new();
    for &(handle, style) in styled {
        let Some(entity) = document.get_entity(handle) else { continue };
        // A picture that cannot be drawn again would show the old style.
        let drawn = entity.common().graphic_data.as_deref().is_some_and(civil_drawn_cache);
        if drawn && lines(entity, document).is_none() {
            continue;
        }
        let Some(mut record) = entity_record(document, handle) else { continue };
        if own_mut(&mut record).is_some_and(|body| own_reference(body, "style", style)) {
            records.push((handle, record));
        }
    }
    let took: Vec<Handle> = records.iter().map(|(handle, _)| *handle).collect();
    let seats = seats(document, &took);
    (!took.is_empty()).then_some(())?;
    Some((took, reseated(document, records, &seats)?))
}

/// Writes `record` as the style `style`, and draws the objects that have it
/// again. Nothing is written when the record does not fit its class.
pub(super) fn edit_style(document: &mut Document, style: Handle, record: AecRecord) -> Option<Written> {
    let having = |handle: Handle| {
        arch_entity(document, handle)?;
        let record = entity_record(document, handle)?;
        (own(&record)?.reference("style")? == style).then_some((handle, record))
    };
    let users: Records = document.entities().filter_map(|entity| having(entity.common().handle)).collect();
    let handles: Vec<Handle> = users.iter().map(|(handle, _)| *handle).collect();
    keep_plans(document, &handles);
    let seats = seats(document, &handles);
    let before = document.objects.get(&style).cloned();
    set_native_records(document, &[(style, record)]).ok()?;
    let mut written = if users.is_empty() { Written::default() } else { reseated(document, users, &seats)? };
    written.objects.push((style, before));
    Some(written)
}
