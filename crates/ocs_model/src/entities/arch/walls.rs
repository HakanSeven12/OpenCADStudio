//! Walls: joined to their neighbours, cut at their openings, straight or
//! along an arc.

use super::hatch::{Fill, Hatch};
use super::look::{Look, PlanStyles};
use super::openings::{shape_of, style_body, total_height, total_width, SWING_STEP};
use super::shape::{self, Ring};
use super::{arch_entity, object_record, on_wall, ring_points, Frame, Line};
use crate::entities::proxy_graphics::ProxyStyle;
use document::classes::aec::{AecRecord, AecValue};
use document::classes::ToolsetEntity;
use document::types::Handle;
use document::Document;
use glam::{DVec2, DVec3};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::{Arc, Mutex};

/// The base line of a wall in the wall's own plane: along the x axis, or an
/// arc that leaves the origin along it. A place on it is `s` along the line
/// and `y` to its left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Path {
    pub(super) length: f64,
    /// The radius, and 1 for an arc that turns left or -1 for one that turns
    /// right.
    bend: Option<(f64, f64)>,
}

impl Path {
    pub(super) fn read(body: &AecRecord) -> Option<Self> {
        if let Some(length) = body.real("length") {
            return (length > 0.0).then_some(Self { length, bend: None });
        }
        let (radius, sweep) = (body.real("radius")?, body.real("sweep")?);
        let turn = if body.integer("clockwise")? == 1 { -1.0 } else { 1.0 };
        (radius > 0.0 && sweep > 0.0 && sweep <= std::f64::consts::TAU)
            .then_some(Self { length: radius * sweep, bend: Some((radius, turn)) })
    }

    pub(super) fn point(&self, p: DVec2) -> DVec2 {
        let Some((radius, turn)) = self.bend else {
            return p;
        };
        let out = DVec2::from_angle(p.x / radius) * (radius - turn * p.y);
        DVec2::new(out.y, turn * (radius - out.x))
    }

    /// The place on the path of a point of the plane.
    pub(super) fn place(&self, p: DVec2) -> DVec2 {
        let Some((radius, turn)) = self.bend else {
            return p;
        };
        let from_centre = DVec2::new(radius - turn * p.y, p.x);
        let mut angle = from_centre.to_angle();
        // The side of the start it is on: past half of what the arc leaves
        // open, a point lies before the start and not beyond the end.
        let open = std::f64::consts::TAU - self.length / radius;
        if angle < -open / 2.0 {
            angle += std::f64::consts::TAU;
        }
        DVec2::new(angle * radius, turn * (radius - from_centre.length()))
    }

    /// The direction the path runs in at `s`.
    pub(super) fn direction(&self, s: f64) -> DVec2 {
        self.bend.map_or(DVec2::X, |(radius, turn)| DVec2::from_angle(turn * s / radius))
    }

    /// Chords that follow the path over `along` of its length.
    fn chords(&self, along: f64) -> usize {
        self.bend.map_or(1, |(radius, _)| (along.abs() / radius / SWING_STEP).ceil().max(1.0) as usize)
    }

    /// From one place on the path to another in `chords` chords.
    fn run(&self, from: DVec2, to: DVec2, chords: usize) -> Vec<DVec2> {
        (0..=chords).map(|i| self.point(from.lerp(to, i as f64 / chords as f64))).collect()
    }
}

/// One layer of a wall, between two offsets from its base line.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Layer {
    name: String,
    priority: i32,
    low: f64,
    high: f64,
    /// Its place among the parts of the wall that are shown, and what it is
    /// made of.
    pub(super) index: usize,
    pub(super) material: Option<Handle>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Wall {
    pub(super) frame: Frame,
    pub(super) path: Path,
    pub(super) width: f64,
    height: f64,
    group: Option<Handle>,
    pub(super) layers: Vec<Layer>,
    shaped: Vec<Shaped>,
}

/// Where a wall modifier gives a face of a layer another line: a niche in
/// it, or a part that stands out.
#[derive(Clone, Debug, PartialEq)]
struct Shaped {
    /// The [`Layer::index`] it is in.
    layer: usize,
    /// Along the wall and across it, the line the lower face follows.
    line: Vec<DVec2>,
}

/// The modifiers in the record of a wall.
fn modifiers(body: &AecRecord) -> impl Iterator<Item = &AecRecord> {
    body.all("")
        .filter_map(AecValue::as_object)
        .flat_map(|list| list.all("item"))
        .filter_map(AecValue::as_object)
        .filter(|item| item.class_name == "AecWallModifier")
}

impl Shaped {
    /// The line a modifier of a straight wall draws. Only the kind that could
    /// be compared with a picture its own program had saved: over the whole
    /// height of the wall, on the lower face, as large as its style is drawn,
    /// and the same from both ends. `None` for the others.
    fn read(modifier: &AecRecord, document: &Document, length: f64, layers: &[Layer]) -> Option<Self> {
        const LOWER_FACE_AS_DRAWN: [i16; 2] = [1, 2];
        /// From the foot of the wall to its top, as its layers stand.
        const WHOLE_HEIGHT: [(f64, i32); 2] = [(0.0, 3), (0.0, 2)];
        let shorts: Vec<i16> = modifier
            .all("")
            .filter_map(|value| if let AecValue::Short(value) = value { Some(*value) } else { None })
            .collect();
        let [component, face, size] = shorts[..] else { return None };
        if [face, size] != LOWER_FACE_AS_DRAWN {
            return None;
        }
        let objects: Vec<&AecRecord> = modifier.all("").filter_map(AecValue::as_object).collect();
        let [hold, foot, top] = objects[..] else { return None };
        for (end, (offset, from)) in [foot, top].into_iter().zip(WHOLE_HEIGHT) {
            let stands = end.all("").any(|v| *v == AecValue::Real(offset))
                && end.all("").any(|v| matches!(v, AecValue::Short(v) if i32::from(*v) == from));
            if !stands {
                return None;
            }
        }
        let style = modifier.all("").find_map(|value| match value {
            AecValue::Reference(handle, _) if !handle.is_null() => Some(*handle),
            _ => None,
        })?;
        let style = object_record(document, style)?;
        let ring = style.body()?.all("").find_map(AecValue::as_object)?;
        let mut drawn = ring_points(ring)?;
        let layer = usize::try_from(i32::from(component) - 99).ok()?;
        let face = layers.iter().find(|l| l.index == layer)?;

        let size = drawn.iter().fold(0.0_f64, |size, p| size.max(p.x.abs()).max(p.y.abs()));
        let near = size * 1e-6;
        let (first, last) = (*drawn.first()?, *drawn.last()?);
        let width = last.x - first.x;
        let even = drawn.iter().zip(drawn.iter().rev()).all(|(a, b)| {
            (a.x - first.x - (last.x - b.x)).abs() <= near && (a.y - b.y).abs() <= near
        });
        let onward = drawn.windows(2).all(|p| p[1].x >= p[0].x - near);
        let inside = drawn.iter().all(|p| face.low + p.y < face.high - near);
        if !(width > near && even && onward && inside) || first.y.abs() > near {
            return None;
        }
        let base = [0.0, length, length / 2.0].get(usize::try_from(hold.integer("curve_point")?).ok()?).copied()?;
        // Held at its middle, or at the edge nearer to the start or the end.
        let own = [width / 2.0, 0.0, width].get(usize::try_from(hold.integer("object_point")?).ok()?).copied()?;
        let start = base + hold.real("offset")? - own - first.x;
        let mut at = f64::NEG_INFINITY;
        for p in &mut drawn {
            at = at.max(start + p.x);
            *p = DVec2::new(at, face.low + p.y);
        }
        Some(Self { layer, line: drawn })
    }

    /// The parts of `layer` beside the line, each as wide as one side of it:
    /// along the wall, and where its lower face is at the two ends.
    fn parts(&self, tolerance: f64) -> impl Iterator<Item = [DVec2; 2]> + '_ {
        self.line.windows(2).filter(move |side| side[1].x - side[0].x > tolerance).map(|side| [side[0], side[1]])
    }
}

/// Puts the modifiers of a wall that was scaled by `scale`, and runs from its
/// other end when `reversed`, where they stood.
pub(super) fn modifiers_follow(body: &mut AecRecord, scale: f64, reversed: bool) {
    let objects = |record: &mut AecRecord, name: &str, act: &mut dyn FnMut(&mut AecRecord)| {
        for field in record.fields.iter_mut().filter(|field| field.name == name) {
            if let AecValue::Object(object) | AecValue::Optional(Some(object)) = &mut field.value {
                act(object);
            }
        }
    };
    objects(body, "", &mut |list| {
        objects(list, "item", &mut |item| {
            if item.class_name != "AecWallModifier" {
                return;
            }
            objects(item, "", &mut |hold| {
                let (Some(offset), Some(curve), Some(object)) =
                    (hold.real("offset"), hold.integer("curve_point"), hold.integer("object_point"))
                else {
                    return;
                };
                let turn = if reversed { -1.0 } else { 1.0 };
                hold.set("offset", AecValue::Real(offset * scale * turn));
                if reversed {
                    for (name, value, other) in [("curve_point", curve, [1, 0, 2]), ("object_point", object, [0, 2, 1])] {
                        let turned = usize::try_from(value).ok().and_then(|value| other.get(value).copied());
                        hold.set(name, AecValue::Short(turned.unwrap_or(value as i16)));
                    }
                }
            });
        });
    });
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

/// Across the base line, the middle of the wall. The line runs along the
/// middle (-1) or one of the faces (0 and 1).
pub(super) fn wall_shift(body: &AecRecord) -> Option<f64> {
    let width = body.real("width")?;
    match body.real("baseline")? {
        -1.0 => Some(0.0),
        0.0 => Some(-width / 2.0),
        1.0 => Some(width / 2.0),
        _ => None,
    }
}

/// One end of a wall in the plane of a wall it meets.
#[derive(Clone, Copy)]
struct End {
    at: DVec2,
    /// From the end into the wall.
    along: DVec2,
    /// The way the offsets of its layers count.
    across: DVec2,
}

type Beside<'a> = (&'a Wall, [End; 2]);

impl Wall {
    pub(super) fn read(data: &ToolsetEntity, document: &Document) -> Option<Self> {
        let record = data.native_record().ok()?;
        let body = record.body()?;
        let frame = Frame::read(body)?;
        let path = Path::read(body)?;
        let width = body.real("width")?;
        let shift = wall_shift(body)?;
        let layers = object_record(document, body.reference("style")?)?
            .body()?
            .items("components")
            .enumerate()
            .map(|(k, item)| {
                let position = item.object("position")?;
                let low = shift + wall_size(position.object("offset")?, width)?;
                let thickness = wall_size(position.object("width")?, width)?;
                Some(Layer {
                    name: item.text("component")?.to_string(),
                    priority: item.integer("priority")?,
                    low: low.min(low + thickness),
                    high: low.max(low + thickness),
                    // Counted from 100; the first part shown is not a layer.
                    // Old drawings have the layers in their order.
                    index: item
                        .integer("component_id")
                        .and_then(|id| usize::try_from(id - 99).ok())
                        .unwrap_or(k + 1),
                    material: item.reference("material"),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        // An arc whose inner face has no radius left is not a wall.
        let bends = path.bend.is_none_or(|(radius, _)| layers.iter().all(|l| l.low.abs().max(l.high.abs()) < radius));
        let shaped = modifiers(body)
            .filter(|_| path.bend.is_none())
            .filter_map(|modifier| Shaped::read(modifier, document, path.length, &layers))
            .collect();
        (width > 0.0 && !layers.is_empty() && bends).then(|| Self {
            frame,
            path,
            width,
            height: body.real("height").unwrap_or(0.0),
            group: body.reference("cleanup_group"),
            layers,
            shaped,
        })
    }

    /// How close two points are the same place.
    fn tolerance(&self) -> f64 {
        self.width * 1e-3
    }

    /// The place on the wall of a point in the drawing.
    pub(super) fn place(&self, p: DVec3) -> DVec2 {
        self.path.place(self.frame.local(p).truncate())
    }

    /// The points of its two faces beside a point in it.
    pub(super) fn faces_beside(&self, p: DVec3) -> [DVec3; 2] {
        let s = self.place(p).x;
        let low = self.layers.iter().fold(f64::INFINITY, |low, layer| low.min(layer.low));
        let high = self.layers.iter().fold(f64::NEG_INFINITY, |high, layer| high.max(layer.high));
        [low, high].map(|y| DVec3::from(self.frame.at(self.path.point(DVec2::new(s, y)))))
    }

    fn end(&self, end: usize) -> End {
        let s = [0.0, self.path.length][end];
        let along = self.path.direction(s);
        End { at: self.path.point(DVec2::new(s, 0.0)), along: along * [1.0, -1.0][end], across: along.perp() }
    }

    /// The ends of `other` in this wall's plane, `None` for a wall this one
    /// does not join: of another cleanup group, or in another plane.
    fn beside(&self, other: &Wall) -> Option<[End; 2]> {
        if self.group != other.group
            || self.frame.z.dot(other.frame.z) < 1.0 - 1e-9
            || self.frame.local(other.frame.origin).z.abs() > self.tolerance()
        {
            return None;
        }
        let point = |p: DVec2| self.frame.local(DVec3::from(other.frame.at(p))).truncate();
        let origin = point(DVec2::ZERO);
        Some([0, 1].map(|end| {
            let End { at, along, across } = other.end(end);
            End { at: point(at), along: point(along) - origin, across: point(across) - origin }
        }))
    }

    /// Along the wall, how far the faces `low` and `high` of a layer run at
    /// the end `end` (0 or 1): square, or mitred with the one other wall
    /// that ends there at an angle.
    fn end_of(&self, end: usize, layer: &Layer, others: &[Beside<'_>]) -> [f64; 2] {
        let at = [0.0, self.path.length][end];
        let square = [at, at];
        let here = self.end(end);
        let mut meeting = others.iter().flat_map(|(wall, ends)| {
            ends.iter().filter(|e| e.at.distance(here.at) <= self.tolerance()).map(move |e| (*wall, *e))
        });
        let (Some((other, corner)), None) = (meeting.next(), meeting.next()) else {
            return square;
        };
        // The corner seen along this wall.
        let forward = self.path.direction(at);
        let seen = |v: DVec2| DVec2::new(v.dot(forward), v.dot(forward.perp()));
        let along = seen(corner.along).normalize_or_zero();
        // Walls that go on straight have no corner to mitre.
        if along.y.abs() < 0.02 {
            return square;
        }
        let Some(facing) = other.layers.iter().find(|l| l.name == layer.name && l.priority == layer.priority) else {
            return square;
        };
        let left = along.perp();
        let side = seen(corner.across).dot(left);
        let faces = if side < 0.0 { [facing.high, facing.low] } else { [facing.low, facing.high] };
        // Seen from the corner, one wall's left face meets the other's right.
        let out = [1.0, -1.0][end];
        [layer.low, layer.high].map(|face| {
            let is_left = (face == layer.high) == (out > 0.0);
            let theirs = faces[usize::from(!is_left)];
            let mut s = at + (theirs * side - face * left.y) / left.x;
            if self.path.bend.is_some() || other.path.bend.is_some() {
                s = self.meets(face, other, theirs, s);
            }
            if s.is_nan() || (s - at).abs() > 10.0 * (self.width + other.width) { at } else { s }
        })
    }

    /// Along this wall, where its face `face` meets the face `theirs` of
    /// `other`, near `s`.
    fn meets(&self, face: f64, other: &Wall, theirs: f64, mut s: f64) -> f64 {
        let beyond = |s: f64| {
            let p = self.frame.at(self.path.point(DVec2::new(s, face)));
            other.place(DVec3::from(p)).y - theirs
        };
        let step = self.tolerance();
        for _ in 0..8 {
            let now = beyond(s);
            let slope = (beyond(s + step) - now) / step;
            s -= now / slope;
            if now.abs() <= step * 1e-6 {
                break;
            }
        }
        s
    }

    /// The pieces the openings leave of each layer over the whole height, and
    /// those above and below the openings.
    fn pieces(&self, cuts: &[Cut], others: &[Beside<'_>]) -> (Vec<Piece>, Vec<(Piece, [f64; 2])>) {
        let mut whole = Vec::new();
        let mut around = Vec::new();
        for (k, layer) in self.layers.iter().enumerate() {
            // Openings that touch or overlap leave no wall between them.
            let piece = |start: [f64; 2], end: [f64; 2]| {
                ((end[0] - start[0]).max(end[1] - start[1]) > self.tolerance())
                    .then(|| Piece::new(&self.path, k, layer, start, end))
            };
            let mut start = self.end_of(0, layer, others);
            let last = self.end_of(1, layer, others);
            for cut in cuts.iter().filter(|cut| cut.to > 0.0 && cut.from < self.path.length) {
                whole.extend(piece(start, [cut.from; 2]));
                let from = start.map(|at| at.max(cut.from));
                start = start.map(|at| at.max(cut.to));
                let to = [0, 1].map(|face| start[face].min(last[face]));
                for z in [[0.0, cut.foot], [cut.head, self.height]] {
                    if z[1] - z[0] > self.tolerance() {
                        around.extend(piece(from, to).map(|piece| (piece, z)));
                    }
                }
            }
            whole.extend(piece(start, last));
        }
        for shaped in &self.shaped {
            self.shape(shaped, &mut whole);
        }
        (whole, around)
    }
}

impl Wall {
    /// The corners an opening leaves of a layer, and the edges the parts
    /// around it do not have where they go on into each other.
    fn join(&self, cut: &Cut, index: usize, layer: &Layer, solid: &mut Solid) {
        let point = |p: DVec2, face: f64| {
            DVec3::from(self.frame.at(self.path.point(DVec2::new(p.x, face)))) + self.frame.z * p.y
        };
        let faces = [layer.low, layer.high];
        let mut seam = |a: DVec2, b: DVec2| {
            solid.seams.extend(faces.map(|face| (index, [point(a, face), point(b, face)])));
        };
        let mut across = Vec::new();
        for s in [cut.from, cut.to] {
            for (z, end) in [([0.0, cut.foot], 0.0), ([cut.head, self.height], self.height)] {
                if z[1] - z[0] > self.tolerance() {
                    seam(DVec2::new(s, z[0]), DVec2::new(s, z[1]));
                    across.push((index, faces.map(|face| point(DVec2::new(s, end), face))));
                }
            }
        }
        let corners = cut.outline.as_ref().map(|outline| {
            shape::corners(outline, DVec2::new(cut.from, cut.foot), DVec2::new(cut.to, cut.head))
        });
        for (ring, on_opening) in corners.into_iter().flatten() {
            // The other points are on the opening.
            for k in on_opening - 1..ring.len() {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                // The top of a wall no higher than the opening is an edge.
                if a.y.min(b.y) < self.height - self.tolerance() {
                    seam(a, b);
                }
            }
            let faces = faces.map(|face| ring.iter().map(|p| point(*p, face)).collect());
            solid.corners.push(Corner { layer: index, faces });
        }
        solid.seams.extend(across);
    }
}

impl Wall {
    /// Splits the part of a layer that `shaped` lies in at the corners of its
    /// line. One that reaches an opening or an end of the wall stays away.
    fn shape(&self, shaped: &Shaped, whole: &mut Vec<Piece>) {
        let Some((from, to)) = shaped.line.first().zip(shaped.line.last()) else { return };
        let Some(at) = whole.iter().position(|piece| {
            let ([a, b], [c, d]) = (&piece.low[..], &piece.high[..]) else { return false };
            self.layers[piece.layer].index == shaped.layer
                && a.y == self.layers[piece.layer].low
                && b.y == a.y
                && a.x.max(d.x.min(c.x)) <= from.x
                && b.x.min(c.x.max(d.x)) >= to.x
        }) else {
            return;
        };
        let piece = whole.remove(at);
        let ([a, b], [c, d]) = (&piece.low[..], &piece.high[..]) else { return };
        let part = |low: [DVec2; 2], high: [DVec2; 2]| Piece {
            priority: piece.priority,
            layer: piece.layer,
            low: low.to_vec(),
            high: high.to_vec(),
        };
        let above = |p: DVec2| DVec2::new(p.x, c.y);
        let tolerance = self.tolerance();
        let mut parts = Vec::new();
        if from.x - a.x.max(c.x) > -tolerance && (from.x - a.x).max(from.x - c.x) > tolerance {
            parts.push(part([*a, *from], [*c, above(*from)]));
        }
        parts.extend(shaped.parts(tolerance).map(|[p, q]| part([p, q], [above(p), above(q)])));
        if (b.x - to.x).max(d.x - to.x) > tolerance {
            parts.push(part([*to, *b], [above(*to), *d]));
        }
        drop(whole.splice(at..at, parts));
    }

    /// The edges the parts beside a modifier do not have where they go on
    /// into each other.
    fn join_shaped(&self, pieces: &[Piece], solid: &mut Solid) {
        let up = self.frame.z * self.height;
        for pair in pieces.windows(2).filter(|_| !self.shaped.is_empty()) {
            let (one, next) = (&pair[0], &pair[1]);
            let (Some(a), Some(b), Some(c), Some(d)) = (one.low.last(), next.low.first(), one.high.last(), next.high.first())
            else {
                continue;
            };
            if one.layer != next.layer || c != d || a.x != b.x {
                continue;
            }
            let point = |p: DVec2| DVec3::from(self.frame.at(p));
            let inner = DVec2::new(a.x, a.y.max(b.y));
            let mut seams = vec![[point(inner), point(*c)], [point(*c), point(*c) + up]];
            seams.push(seams[0].map(|p| p + up));
            // The sides of an arc run smoothly into each other.
            let turn = (*a - one.low[0]).angle_to(next.low[next.low.len() - 1] - *b).abs();
            if a.y == b.y && turn <= 0.2 {
                seams.push([point(*a), point(*a) + up]);
            }
            solid.seams.extend(seams.into_iter().map(|seam| (one.layer, seam)));
        }
    }
}

/// What an opening takes of its wall: along it, and above its foot.
struct Cut {
    from: f64,
    to: f64,
    foot: f64,
    head: f64,
    /// Along the wall and up, the outline of what is not a rectangle.
    outline: Option<Ring>,
}

/// What an opening that is not a rectangle leaves of a layer in a corner of
/// the rectangle around it, on the two faces.
#[derive(Clone, PartialEq)]
pub(super) struct Corner {
    pub(super) layer: usize,
    pub(super) faces: [Vec<DVec3>; 2],
}

/// A part of a wall in the wall's plane: its two faces, each as many points,
/// from the start of the part to its end.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Piece {
    priority: i32,
    pub(super) layer: usize,
    pub(super) low: Vec<DVec2>,
    pub(super) high: Vec<DVec2>,
}

impl Piece {
    fn new(path: &Path, index: usize, layer: &Layer, start: [f64; 2], end: [f64; 2]) -> Self {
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
        let chords = path.chords(low.abs().max(high.abs()));
        Self {
            priority: layer.priority,
            layer: index,
            low: path.run(corners[0], corners[1], chords),
            high: path.run(corners[3], corners[2], chords),
        }
    }

    /// The same piece seen from another wall's plane.
    fn seen_from(&self, own: &Frame, other: &Frame) -> Self {
        let seen = |face: &[DVec2]| face.iter().map(|p| other.local(DVec3::from(own.at(*p))).truncate()).collect();
        Self { priority: self.priority, layer: self.layer, low: seen(&self.low), high: seen(&self.high) }
    }

    /// The outline, once around.
    pub(super) fn ring(&self) -> Vec<DVec2> {
        self.low.iter().chain(self.high.iter().rev()).copied().collect()
    }

    /// The four-sided cells between the points of the two faces.
    fn cells(&self) -> impl Iterator<Item = [DVec2; 4]> + '_ {
        self.low.windows(2).zip(self.high.windows(2)).map(|(l, h)| [l[0], l[1], h[1], h[0]])
    }

    /// The parts of `a`–`b`, whose own piece lies towards `inward`, that this
    /// piece hides.
    fn hides(&self, side: (DVec2, DVec2), inward: DVec2, tolerance: f64) -> Vec<[f64; 2]> {
        self.cells().filter_map(|cell| cell_hides(&cell, side, inward, tolerance)).collect()
    }
}

fn sides(ring: &[DVec2]) -> impl Iterator<Item = (DVec2, DVec2)> + '_ {
    (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()]))
}

/// 1 for a ring that runs with its inside on the left, -1 on the right.
fn turning(ring: &[DVec2]) -> f64 {
    let origin = ring[0];
    sides(ring).map(|(a, b)| (a - origin).perp_dot(b - origin)).sum::<f64>().signum()
}

/// The part of `a`–`b`, whose own piece lies towards `inward`, that a cell
/// hides: what runs inside it or along a side the two share.
fn cell_hides(cell: &[DVec2; 4], (a, b): (DVec2, DVec2), inward: DVec2, tolerance: f64) -> Option<[f64; 2]> {
    let turning = turning(cell);
    let (mut from, mut to) = (0.0_f64, 1.0_f64);
    for side in sides(cell).filter(|(a, b)| a.distance(*b) > tolerance) {
        let normal = (side.1 - side.0).perp().normalize_or_zero() * turning;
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

/// The outline of `pieces` where none of `hiding` covers it.
fn outline(wall: &Wall, pieces: &[Piece], hiding: &[Piece]) -> Outline {
    let (frame, tolerance) = (&wall.frame, wall.tolerance());
    let mut lines: Vec<Vec<DVec2>> = Vec::new();
    let mut layers = Vec::new();
    for piece in pieces {
        let first = lines.len();
        let ring = piece.ring();
        let turning = turning(&ring);
        for side in sides(&ring) {
            let length = side.0.distance(side.1);
            if length <= tolerance {
                continue;
            }
            let inward = (side.1 - side.0).perp().normalize_or_zero() * turning;
            let mut hidden: Vec<[f64; 2]> = hiding
                .iter()
                .filter(|other| other.priority == piece.priority)
                // The parts a modifier split go on into each other.
                .chain(pieces.iter().filter(|other| !wall.shaped.is_empty() && other.layer == piece.layer))
                .flat_map(|other| other.hides(side, inward, tolerance))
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
        layers.resize(lines.len(), piece.layer);
    }
    Outline { lines: lines.into_iter().map(|line| frame.line(line)).collect(), layers }
}

/// The outlines of a wall, and the layer each one is of.
#[derive(Clone, PartialEq)]
struct Outline {
    lines: Vec<Line>,
    layers: Vec<usize>,
}

/// A wall as it is drawn with its neighbours.
#[derive(Clone, PartialEq)]
struct Drawn {
    wall: Wall,
    outline: Outline,
    /// How the outline of each layer looks; `None` for one not shown.
    styles: Vec<Option<ProxyStyle>>,
    /// What fills it in plan; its lines come over it.
    fills: Vec<Fill>,
    solid: Solid,
}

/// What a wall is made of.
#[derive(Clone, PartialEq)]
pub(super) struct Solid {
    /// Its parts, each between two heights above its foot.
    pub(super) parts: Vec<(Piece, [f64; 2])>,
    pub(super) corners: Vec<Corner>,
    /// By layer, where two parts go on into each other.
    pub(super) seams: Vec<(usize, [DVec3; 2])>,
}

impl Drawn {
    fn new(
        wall: Wall,
        outline: Outline,
        (whole, mut parts): (Vec<Piece>, Vec<(Piece, [f64; 2])>),
        cuts: &[Cut],
    ) -> Self {
        let mut solid = Solid { parts: Vec::new(), corners: Vec::new(), seams: Vec::new() };
        wall.join_shaped(&whole, &mut solid);
        parts.extend(whole.into_iter().map(|piece| (piece, [0.0, wall.height])));
        solid.parts = parts;
        for (k, layer) in wall.layers.iter().enumerate() {
            for cut in cuts {
                wall.join(cut, k, layer, &mut solid);
            }
        }
        let styles = vec![Some(ProxyStyle::default()); wall.layers.len()];
        Self { wall, outline, styles, fills: Vec::new(), solid }
    }

    /// A wall on its own.
    fn alone(wall: Wall) -> Self {
        let pieces = wall.pieces(&[], &[]);
        let outline = outline(&wall, &pieces.0, &[]);
        Self::new(wall, outline, pieces, &[])
    }
}

/// The walls of one block or space as they are drawn together.
#[derive(Default)]
struct Plan {
    walls: FxHashMap<Handle, Drawn>,
    /// The openings too: a change of one redraws its wall.
    members: FxHashSet<Handle>,
    /// How the parts of its doors and windows look.
    openings: FxHashMap<Handle, PlanStyles>,
}

impl Plan {
    fn new(document: &Document, handles: impl Iterator<Item = Handle>) -> Self {
        let mut members = FxHashSet::default();
        let mut walls: Vec<(Handle, Wall)> = Vec::new();
        let mut cuts: FxHashMap<Handle, Vec<Span>> = FxHashMap::default();
        let mut openings = FxHashMap::default();
        let look = std::cell::LazyCell::new(|| Look::plan(document));
        for handle in handles {
            let Some(data) = arch_entity(document, handle).filter(|data| is_member(data)) else {
                continue;
            };
            members.insert(handle);
            if matches!(data.dxf_name.as_str(), "AEC_DOOR" | "AEC_WINDOW") {
                openings.extend(opening_styles(document, data, &look).map(|styles| (handle, styles)));
            }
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
                let reach = DVec3::splat(wall.layers.iter().fold(wall.width, |r, l| r.max(l.low.abs()).max(l.high.abs())));
                let line = wall.path.run(DVec2::ZERO, DVec2::new(wall.path.length, 0.0), wall.path.chords(wall.path.length));
                let (low, high) = line.into_iter().map(|p| DVec3::from(wall.frame.at(p))).fold(
                    (DVec3::INFINITY, DVec3::NEG_INFINITY),
                    |(low, high), p| (low.min(p), high.max(p)),
                );
                (low - reach, high + reach)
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
        let (pieces, cuts): (Vec<_>, Vec<_>) = walls
            .iter()
            .zip(&near)
            .map(|((handle, wall), near)| {
                let others: Vec<_> =
                    near.iter().filter_map(|&j| Some((&walls[j].1, wall.beside(&walls[j].1)?))).collect();
                let mut cuts: Vec<Cut> = cuts.get(handle).into_iter().flatten().map(|span| span.on(wall)).collect();
                cuts.sort_by(|a, b| a.from.total_cmp(&b.from));
                (wall.pieces(&cuts, &others), cuts)
            })
            .unzip();
        let drawn: Vec<Outline> = walls
            .iter()
            .enumerate()
            .map(|(i, (_, wall))| {
                let hiding: Vec<Piece> = near[i]
                    .iter()
                    .filter(|&&j| wall.beside(&walls[j].1).is_some())
                    .flat_map(|&j| pieces[j].0.iter().map(move |piece| (j, piece)))
                    .map(|(j, piece)| piece.seen_from(&walls[j].1.frame, &wall.frame))
                    .collect();
                outline(wall, &pieces[i].0, &hiding)
            })
            .collect();
        let walls = walls
            .into_iter()
            .zip(drawn)
            .zip(pieces.into_iter().zip(cuts))
            .map(|(((handle, wall), outline), (pieces, cuts))| {
                let looks = wall_looks(document, handle, &wall, &pieces.0, &look);
                let mut drawn = Drawn::new(wall, outline, pieces, &cuts);
                if let Some((styles, fills)) = looks {
                    (drawn.styles, drawn.fills) = (styles, fills);
                }
                (handle, drawn)
            })
            .collect();
        Self { walls, members, openings }
    }
}

fn opening_styles(document: &Document, data: &ToolsetEntity, look: &Look) -> Option<PlanStyles> {
    let record = data.native_record().ok()?;
    let style = object_record(document, record.body()?.reference("style")?)?;
    Some(look.opening_styles(document, &[&record, &style], &data.dxf_name))
}

/// How the outlines of the layers of a wall look in plan, and its hatches:
/// one over all of it, and those of its layers.
fn wall_looks(
    document: &Document,
    handle: Handle,
    wall: &Wall,
    pieces: &[Piece],
    look: &Look,
) -> Option<(Vec<Option<ProxyStyle>>, Vec<Fill>)> {
    let record = arch_entity(document, handle)?.native_record().ok()?;
    let body = record.body()?;
    let style = object_record(document, body.reference("style")?)?;
    let hatch = |layer| look.wall_hatch(document, &[&record, &style], layer, wall.height);
    let mut fills = Vec::new();
    let mut fill = |hatch: Option<Hatch>, layer: Option<usize>| {
        if let Some(hatch) = hatch {
            let rings = pieces.iter().filter(|piece| layer.is_none_or(|layer| piece.layer == layer)).map(Piece::ring);
            fills.extend(hatch.fill(&wall.frame, rings));
        }
    };
    fill(hatch(None), None);
    for (k, layer) in wall.layers.iter().enumerate() {
        // The first part shown is not a layer, and has no hatch.
        fill(layer.index.checked_sub(1).and_then(|index| hatch(Some((index, layer.material)))), Some(k));
    }
    let layers = wall.layers.iter().map(|layer| (layer.index, layer.material));
    Some((look.wall_styles(document, &[&record, &style], layers, wall.height), fills))
}

pub(super) fn is_member(data: &ToolsetEntity) -> bool {
    matches!(data.dxf_name.as_str(), "AEC_WALL" | "AEC_DOOR" | "AEC_WINDOW" | "AEC_OPENING" | "AEC_WINDOW_ASSEMBLY")
}

/// Where an opening stands in the drawing: the two ends of its foot, and the
/// top above the first. Then how wide it is, and its outline when that is not
/// a rectangle.
struct Span([DVec3; 3], f64, Option<Ring>);

impl Span {
    fn on(&self, wall: &Wall) -> Cut {
        let [a, b] = [self.0[0], self.0[1]].map(|p| wall.place(p).x);
        let [foot, head] = [self.0[0], self.0[2]].map(|p| wall.frame.local(p).z);
        let outline = self.2.as_ref().map(|ring| {
            let mut ring: Ring = ring.iter().map(|p| DVec2::new(a + (b - a) * p.x / self.1, foot + p.y)).collect();
            if b < a {
                ring.reverse();
            }
            ring
        });
        Cut { from: a.min(b), to: a.max(b), foot, head, outline }
    }
}

/// The wall an opening cuts, and where.
fn wall_cut(data: &ToolsetEntity, document: &Document) -> Option<(Handle, Span)> {
    let record = data.native_record().ok()?;
    let body = record.body()?;
    let (wall, _) = on_wall(body, document)?;
    let frame = Frame::read(body)?;
    let style = if matches!(data.dxf_name.as_str(), "AEC_OPENING" | "AEC_WINDOW_ASSEMBLY") { None } else { Some(style_body(body, document)?) };
    let total = total_width(body, style.as_ref())?;
    let height = total_height(&data.dxf_name, body, style.as_ref())?;
    let shape = shape_of(body, style.as_ref(), document, DVec2::new(total, height));
    let ends = [frame.origin, frame.origin + frame.x * total, frame.origin + frame.z * height];
    Some((wall, Span(ends, total, shape.map(|shape| shape.outline))))
}

/// A plan under its document and its block or space.
type KeptPlan = ((usize, Handle), Arc<Plan>);

/// The plans drawn last, by document and by block or space. A wall is drawn
/// from its record, its neighbours and the openings in it, and finding those
/// takes a walk over the whole space.
static PLANS: Mutex<Vec<KeptPlan>> = Mutex::new(Vec::new());

fn plans() -> std::sync::MutexGuard<'static, Vec<KeptPlan>> {
    PLANS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn document_key(document: &Document) -> usize {
    std::ptr::from_ref(document) as usize
}

/// What `read` takes from a wall as it stands among the others of its space.
fn from_drawn<T>(
    data: &ToolsetEntity,
    handle: Handle,
    document: &Document,
    read: impl Fn(&Drawn) -> T,
) -> Option<T> {
    let wall = Wall::read(data, document)?;
    // A wall being drawn or dragged is not the one the drawing holds yet.
    let stored = arch_entity(document, handle).and_then(|stored| Wall::read(stored, document));
    if stored.as_ref() == Some(&wall) {
        let owner = document.get_entity(handle)?.common().owner_handle;
        let known = |plan: &Plan| plan.walls.get(&handle).is_some_and(|drawn| drawn.wall == wall);
        if let Some(drawn) = plan(document, owner, known).as_ref().and_then(|plan| plan.walls.get(&handle)) {
            return Some(read(drawn));
        }
    }
    Some(read(&Drawn::alone(wall)))
}

/// The plan of the space `owner`: the one kept when it is `good`, or a new one.
fn plan(document: &Document, owner: Handle, good: impl Fn(&Plan) -> bool) -> Option<Arc<Plan>> {
    let key = (document_key(document), owner);
    let mut plans = plans();
    if let Some((_, plan)) = plans.iter().find(|(k, plan)| *k == key && good(plan)) {
        return Some(Arc::clone(plan));
    }
    let block = document.block_records.iter().find(|record| record.handle == owner)?;
    let plan = Arc::new(Plan::new(document, block.entity_handles.iter().copied()));
    plans.retain(|(k, _)| *k != key);
    plans.push((key, Arc::clone(&plan)));
    Some(plan)
}

/// Draws the spaces `handles` are in, so that [`walls_redrawn`] can tell what
/// an edit of them changes.
pub fn keep_plans(document: &Document, handles: &[Handle]) {
    let owners: FxHashSet<Handle> = handles
        .iter()
        .filter(|handle| arch_entity(document, **handle).is_some_and(is_member))
        .filter_map(|handle| Some(document.get_entity(*handle)?.common().owner_handle))
        .collect();
    for owner in owners {
        plan(document, owner, |_| true);
    }
}

pub(super) fn wall_lines(data: &ToolsetEntity, handle: Handle, document: &Document) -> Option<Vec<Line>> {
    from_drawn(data, handle, document, |drawn| drawn.outline.lines.clone())
}

/// Lines and how each looks.
pub(super) type StyledLines = Vec<(ProxyStyle, Line)>;

/// The hatches of a wall in plan and the outlines over them, as they look.
pub(super) fn wall_plan(
    data: &ToolsetEntity,
    handle: Handle,
    document: &Document,
) -> Option<(Vec<Fill>, StyledLines)> {
    from_drawn(data, handle, document, |drawn| {
        let outline = drawn.outline.lines.iter().zip(&drawn.outline.layers);
        let lines = outline.filter_map(|(line, layer)| Some((drawn.styles[*layer]?, line.clone())));
        (drawn.fills.clone(), lines.collect())
    })
}

/// How the parts of a door or window of the drawing look in plan.
pub(super) fn plan_styles(handle: Handle, document: &Document) -> Option<PlanStyles> {
    let owner = document.get_entity(handle)?.common().owner_handle;
    plan(document, owner, |plan| plan.members.contains(&handle))?.openings.get(&handle).copied()
}

/// A wall and what it is made of.
pub(super) fn wall_solid(data: &ToolsetEntity, handle: Handle, document: &Document) -> Option<(Wall, Solid)> {
    from_drawn(data, handle, document, |drawn| (drawn.wall.clone(), drawn.solid.clone()))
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
                .filter(|(handle, drawn)| plan.walls.get(handle) != Some(*drawn))
                .map(|(handle, _)| *handle),
        );
        *plan = Arc::new(fresh);
    }
    redrawn
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A niche as a drawing holds it in its own picture of the wall: 0.65 wide
    /// and 0.25 deep, 2.35 from the start of a wall 0.6 thick.
    fn wall_with_a_niche() -> Wall {
        let line = [[2.35, -0.6], [2.35, -0.35], [3.0, -0.35], [3.0, -0.6]].map(DVec2::from).to_vec();
        Wall {
            frame: Frame { origin: DVec3::new(22.05, 36.0, 0.0), x: -DVec3::Y, y: DVec3::X, z: DVec3::Z },
            path: Path { length: 3.7, bend: None },
            width: 0.6,
            height: 3.0,
            group: None,
            layers: vec![Layer { name: String::new(), priority: 1, low: -0.6, high: 0.0, index: 1, material: None }],
            shaped: vec![Shaped { layer: 1, line }],
        }
    }

    #[test]
    fn a_niche_cuts_the_outline_and_the_body_of_its_wall() {
        let drawn = Drawn::alone(wall_with_a_niche());
        let mut sides: Vec<([f64; 2], [f64; 2])> = Vec::new();
        for line in &drawn.outline.lines {
            let points: Vec<[f64; 3]> = line.iter().map(|p| [p[0], p[1], p[2]]).collect();
            sides.extend(points.windows(2).map(|p| ([p[0][0], p[0][1]], [p[1][0], p[1][1]])));
        }
        let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9;
        let has = |a, b| sides.iter().any(|(p, q)| (near(*p, a) && near(*q, b)) || (near(*p, b) && near(*q, a)));
        for (a, b) in [
            ([21.45, 36.0], [21.45, 33.65]),
            ([21.45, 33.65], [21.7, 33.65]),
            ([21.7, 33.65], [21.7, 33.0]),
            ([21.7, 33.0], [21.45, 33.0]),
            ([21.45, 33.0], [21.45, 32.3]),
        ] {
            assert!(has(a, b), "{a:?} {b:?} in {sides:?}");
        }
        // Nothing runs across the wall beside the niche.
        let across = sides.iter().filter(|(a, b)| (a[1] - b[1]).abs() < 1e-9).count();
        assert_eq!(across, 4, "{sides:?}");
        assert_eq!(drawn.solid.parts.len(), 3);
        // Three edges at each side of the niche, and none up its closed face.
        assert_eq!(drawn.solid.seams.len(), 6);
    }

    #[test]
    fn a_modifier_that_reaches_the_end_of_its_wall_leaves_it_whole() {
        let mut wall = wall_with_a_niche();
        wall.path.length = 2.8;
        assert_eq!(Drawn::alone(wall).solid.parts.len(), 1);
    }
    /// A niche 2.35 from the start stands 2.35 before the end once the wall
    /// runs the other way, and twice as far in a wall twice as large.
    #[test]
    fn a_modifier_follows_a_mirrored_and_scaled_wall() {
        use document::classes::aec::record::{AecClassTag, AecField};
        let record = |class: &str, fields: Vec<(&str, AecValue)>| AecRecord {
            class_name: class.into(),
            class_tag: AecClassTag::Implied,
            fields: fields.into_iter().map(|(name, value)| AecField { name: name.into(), value }).collect(),
        };
        let object = |record| AecValue::Object(Box::new(record));
        let hold = record(
            "AecAnchorToCurveX",
            vec![
                ("offset", AecValue::Real(2.35)),
                ("curve_point", AecValue::Short(0)),
                ("object_point", AecValue::Short(1)),
            ],
        );
        let modifier = record("AecWallModifier", vec![("", object(hold))]);
        let list = record("AecImpArray", vec![("item", object(modifier))]);
        let mut body = record("AecImpWallLinear", vec![("", object(list))]);
        modifiers_follow(&mut body, 2.0, true);
        let hold = modifiers(&body).next().and_then(|item| item.object("")).expect("the anchor");
        assert_eq!(hold.real("offset"), Some(-4.7));
        assert_eq!((hold.integer("curve_point"), hold.integer("object_point")), (Some(1), Some(2)));
    }
}
