//! Doors, windows and plain openings: what each type draws in plan, and the
//! boxes it is made of.

use super::{arch_entity, object_record, on_wall, ring_points, Frame, Line};
use document::classes::arch::AecRecord;
use document::classes::ToolsetEntity;
use document::Document;
use glam::{DVec2, DVec3};
use std::f64::consts::PI;

pub(super) type Quad = [DVec2; 4];

/// A door, window or opening: the sizes of the object and those its style
/// gives.
pub(super) struct Opening {
    pub(super) frame: Frame,
    kind: Kind,
    /// Outside of the frame to outside of the frame.
    pub(super) total: f64,
    /// From its foot to the top of the frame.
    pub(super) height: f64,
    /// The share a door is open, 0 to 1.
    open: f64,
    /// The width of the first leaf of a door whose leaves differ.
    leaf: f64,
    wall_width: Option<f64>,
    /// Of the frame around it; 0 without one.
    frame_width: f64,
    /// Of a leaf, or of a sash.
    thickness: f64,
    sash_width: f64,
    glass: f64,
    /// Across the wall, where the frame begins and ends.
    span: [f64; 2],
    /// The rings of a shape its drawing defines, seen from the front, in
    /// shares of the width and the height: the outline, then its holes.
    shape: Vec<Vec<DVec2>>,
}

/// An upright board with holes: its outline and holes on one face, and the
/// way to the other face.
pub(super) struct Plate {
    pub(super) rings: Vec<Vec<DVec3>>,
    pub(super) by: DVec3,
}

/// The rings of the profile a style takes its shape from, the largest first.
fn shape_rings(style: &AecRecord, document: &Document) -> Option<Vec<Vec<DVec2>>> {
    let definition = object_record(document, style.reference("profile")?)?;
    let mut rings: Vec<Vec<DVec2>> =
        definition.body()?.object("profile")?.items("rings").map(ring_points).collect::<Option<_>>()?;
    for ring in &mut rings {
        // A closed ring ends where it began.
        if ring.first() == ring.last() {
            ring.pop();
        }
    }
    rings.retain(|ring| ring.len() > 2);
    let area = |ring: &[DVec2]| (0..ring.len()).map(|i| ring[i].perp_dot(ring[(i + 1) % ring.len()])).sum::<f64>().abs();
    rings.sort_by(|a, b| area(b).total_cmp(&area(a)));
    let outline = rings.first()?;
    let low = outline.iter().copied().fold(DVec2::INFINITY, DVec2::min);
    let size = outline.iter().copied().fold(DVec2::NEG_INFINITY, DVec2::max) - low;
    if size.min_element() <= 0.0 {
        return None;
    }
    rings.iter_mut().flatten().for_each(|p| *p = (*p - low) / size);
    Some(rings)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Door(i32),
    Window(i32),
    Opening,
}

/// The width an opening takes of its wall, frame included.
pub(super) fn total_width(body: &AecRecord, style: Option<&AecRecord>) -> Option<f64> {
    with_frame(body, style, body.real("width")?, 2.0)
}

/// `size`, the stored width or height, with the frame on `sides` of it: the
/// stored size is that of the whole opening, or of what the frame leaves free.
fn with_frame(body: &AecRecord, style: Option<&AecRecord>, size: f64, sides: f64) -> Option<f64> {
    match style {
        Some(style) if body.integer("overall_size")? != 1 => Some(size + sides * style.real("frame_width")?),
        _ => Some(size),
    }
}

/// The body of the style of an opening; a plain opening has none.
pub(super) fn style_body(body: &AecRecord, document: &Document) -> Option<AecRecord> {
    object_record(document, body.reference("style")?)?.body().cloned()
}

impl Opening {
    pub(super) fn read(data: &ToolsetEntity, document: &Document) -> Option<Self> {
        let record = data.native_record().ok()?;
        let body = record.body()?;
        let wall_width = on_wall(body, document)
            .and_then(|(wall, _)| arch_entity(document, wall)?.native_record().ok()?.body()?.real("width"));
        Self::of(&data.dxf_name, body, document, wall_width)
    }

    /// The opening of the class `class` with the body `body`, in a wall
    /// `wall_width` wide.
    pub(super) fn of(class: &str, body: &AecRecord, document: &Document, wall_width: Option<f64>) -> Option<Self> {
        let frame = Frame::read(body)?;
        if class == "AEC_OPENING" {
            // Its own middle runs along the middle of the wall.
            let wall = wall_width?;
            return Some(Self {
                frame,
                kind: Kind::Opening,
                total: body.real("width")?,
                height: body.real("height")?,
                open: 0.0,
                leaf: 0.0,
                wall_width,
                frame_width: 0.0,
                thickness: 0.0,
                sash_width: 0.0,
                glass: 0.0,
                span: [-wall / 2.0, wall / 2.0],
                shape: Vec::new(),
            });
        }
        let style = style_body(body, document)?;
        let is_door = class == "AEC_DOOR";
        let size = |name: &str| style.real(name);
        let thickness = size(if is_door { "leaf_thickness" } else { "sash_depth" })?;
        let span = if style.integer("follows_wall")? == 1 {
            // A frame as deep as the wall, or as the leaf when that is thicker.
            let wall = wall_width?;
            let depth = wall.max(thickness);
            [(wall - depth) / 2.0, (wall + depth) / 2.0]
        } else {
            [0.0, size("frame_depth")?]
        };
        Some(Self {
            frame,
            kind: if is_door {
                Kind::Door(style.integer("door_type")?)
            } else {
                Kind::Window(style.integer("window_type")?)
            },
            total: total_width(body, Some(&style))?,
            // A door has no frame at its foot.
            height: with_frame(body, Some(&style), body.real("height")?, if is_door { 1.0 } else { 2.0 })?,
            // A whole number in old drawings.
            open: body.real("open_percent").or_else(|| body.integer("open_percent").map(f64::from))?.clamp(0.0, 100.0) / 100.0,
            leaf: body.real("leaf").unwrap_or(0.0),
            wall_width,
            frame_width: size("frame_width")?.max(0.0),
            thickness,
            sash_width: size("sash_width").unwrap_or(0.0),
            glass: size("glass_thickness").unwrap_or(0.0),
            span,
            shape: shape_rings(&style, document).unwrap_or_default(),
        })
    }

    /// Across the wall, the middle of the frame, which runs along the middle
    /// of the wall.
    pub(super) fn middle(&self) -> f64 {
        (self.span[0] + self.span[1]) / 2.0
    }

    fn jambs(&self) -> Vec<Quad> {
        if self.frame_width <= 0.0 {
            return Vec::new();
        }
        [0.0, self.total - self.frame_width].map(|x| quad([x, x + self.frame_width], self.span)).to_vec()
    }

    /// The faces of the wall, which run on across an opening that begins
    /// above the floor.
    fn wall_faces(&self) -> Vec<Vec<DVec2>> {
        let Some(wall) = self.wall_width else {
            return Vec::new();
        };
        [-0.5, 0.5]
            .map(|side| self.middle() + side * wall)
            .map(|y| vec![DVec2::new(0.0, y), DVec2::new(self.total, y)])
            .to_vec()
    }

    /// What it draws in plan.
    pub(super) fn lines(&self) -> Option<Vec<Line>> {
        let mut outlines = self.jambs();
        let lines = match self.kind {
            Kind::Opening => self.wall_faces(),
            Kind::Door(kind) => {
                let door = self.door(kind)?;
                outlines.extend(door.leaves);
                door.lines
            }
            Kind::Window(kind) => {
                let mut lines = Vec::new();
                for sash in self.sashes(kind) {
                    let ([left, right], [near, far]) = (sash.x, sash.y);
                    outlines.push(quad(sash.x, sash.y));
                    let (left, right) = (left + self.sash_width, right - self.sash_width);
                    let middle = (near + far) / 2.0;
                    for [x0, y0, x1, y1] in
                        [[left, near, left, far], [right, near, right, far], [left, middle, right, middle]]
                    {
                        lines.push(vec![DVec2::new(x0, y0), DVec2::new(x1, y1)]);
                    }
                }
                lines.extend(self.wall_faces());
                lines
            }
        };
        let closed = outlines.into_iter().map(|[a, b, c, d]| vec![a, b, c, d, a]);
        Some(closed.chain(lines).map(|line| self.frame.line(line)).collect())
    }

    /// The boxes it is made of: each a four-sided area of its plan between
    /// two heights above its foot.
    pub(super) fn boxes(&self) -> Option<Vec<(Quad, [f64; 2])>> {
        let (foot, head) = (0.0, self.height - self.frame_width);
        let mut boxes: Vec<_> = self.jambs().into_iter().map(|jamb| (jamb, [foot, self.height])).collect();
        let across = quad([self.frame_width, self.total - self.frame_width], self.span);
        if self.frame_width > 0.0 {
            boxes.push((across, [head, self.height]));
        }
        match self.kind {
            Kind::Opening => return None,
            Kind::Door(kind) => {
                // An overhead door opens upwards.
                let lift = if kind == 15 { self.open * head } else { 0.0 };
                if self.shape.is_empty() {
                    boxes.extend(self.door(kind)?.leaves.into_iter().map(|leaf| (leaf, [foot + lift, head + lift])));
                }
            }
            // The shape is that of the window as a whole.
            Kind::Window(_) if !self.shape.is_empty() => boxes.clear(),
            Kind::Window(kind) => {
                if self.frame_width > 0.0 {
                    boxes.push((across, [foot, self.frame_width]));
                }
                let (low, high) = (foot + self.frame_width, head);
                let rail = self.sash_width;
                for sash in self.sashes(kind) {
                    let [left, right] = sash.x;
                    let middle = (sash.y[0] + sash.y[1]) / 2.0;
                    let glass = [middle - self.glass / 2.0, middle + self.glass / 2.0];
                    let inside = [left + rail, right - rail];
                    boxes.extend([
                        (quad([left, left + rail], sash.y), [low, high]),
                        (quad([right - rail, right], sash.y), [low, high]),
                        (quad(inside, sash.y), [low, low + rail]),
                        (quad(inside, sash.y), [high - rail, high]),
                        (quad(inside, glass), [low + rail, high - rail]),
                    ]);
                }
            }
        }
        Some(boxes)
    }

    /// The leaves of a door, or the frame of a window, in the shape the
    /// drawing gives them, with glass in the holes.
    // ponytail: the frame of a door and the hole in its wall stay square;
    // offset the outline when a drawing asks for more.
    pub(super) fn plates(&self) -> Vec<Plate> {
        let Some((outline, holes)) = self.shape.split_first() else {
            return Vec::new();
        };
        let boards: Vec<(Quad, [f64; 2])> = match self.kind {
            Kind::Door(kind) => {
                let head = self.height - self.frame_width;
                let lift = if kind == 15 { self.open * head } else { 0.0 };
                let leaves = self.door(kind).map(|door| door.leaves).unwrap_or_default();
                leaves.into_iter().map(|leaf| (leaf, [lift, head + lift])).collect()
            }
            _ => vec![(quad([0.0, self.total], self.span), [0.0, self.height])],
        };
        let mut plates = Vec::new();
        for ([a, b, c, d], z) in boards {
            // Along the leaf is the longer way; a leaf turned on a hinge
            // begins with the shorter.
            let (along, across) = if a.distance(b) >= a.distance(d) { (b - a, d - a) } else { (d - a, b - a) };
            debug_assert!((a + along + across).distance(c) < 1e-6 * (1.0 + a.distance(c)));
            let world = |p: DVec2| DVec3::from(self.frame.at(p));
            let place = |ring: &Vec<DVec2>, in_from: f64| -> Vec<DVec3> {
                ring.iter()
                    .map(|p| world(a + along * p.x + across * in_from) + self.frame.z * (z[0] + (z[1] - z[0]) * p.y))
                    .collect()
            };
            let by = world(a + across) - world(a);
            let rings = std::iter::once(outline).chain(holes).map(|ring| place(ring, 0.0)).collect();
            plates.push(Plate { rings, by });
            let glass = (self.glass / across.length()).clamp(0.0, 1.0);
            if glass > 0.0 {
                let panes = holes.iter().map(|hole| Plate { rings: vec![place(hole, (1.0 - glass) / 2.0)], by: by * glass });
                plates.extend(panes);
            }
        }
        plates
    }

    /// The leaves of a door and the other lines it draws. Only the frame of a
    /// type that is not known.
    fn door(&self, kind: i32) -> Option<Door> {
        let clear = self.total - 2.0 * self.frame_width;
        let left = self.frame_width;
        let right = left + clear;
        let [near, far] = self.span;
        let (middle, thick, open) = (self.middle(), self.thickness, self.open);
        let mut door = Door::default();
        // A leaf that slides along the wall, `track` thicknesses beside the
        // middle.
        let sliding = |x: [f64; 2], track: f64| {
            quad(x, [middle + (track - 0.5) * thick, middle + (track + 0.5) * thick])
        };
        // The hinges at the two jambs, for leaves that open either way.
        let hinge = |of_right: bool, to_near: bool| Hinge {
            at: DVec2::new(if of_right { right } else { left }, if to_near { near } else { far }),
            x: if of_right { -1.0 } else { 1.0 },
            y: if to_near { -1.0 } else { 1.0 },
        };
        let uneven = || (0.0 < self.leaf && self.leaf < clear).then_some([self.leaf, clear - self.leaf]);
        let half = clear / 2.0;
        match kind {
            1 => door.swing(&hinge(false, false), clear, thick, open, false),
            3 => door.swing(&hinge(false, false), clear, thick, open, true),
            2 | 4 | 6 | 7 => {
                let widths = if kind < 6 { [half; 2] } else { uneven()? };
                for (of_right, width) in [false, true].into_iter().zip(widths) {
                    door.swing(&hinge(of_right, false), width, thick, open, kind == 4 || kind == 7);
                }
            }
            // Each leaf opens to a side of its own.
            5 | 8 => {
                let widths = if kind == 5 { [half; 2] } else { uneven()? };
                for (of_right, width) in [false, true].into_iter().zip(widths) {
                    door.swing(&hinge(of_right, of_right), width, thick, open, false);
                }
            }
            9 => door.fold(&hinge(false, false), clear, thick, open),
            10 => {
                door.fold(&hinge(false, false), half, thick, open);
                door.fold(&hinge(true, false), half, thick, open);
            }
            // The leaf slides into the wall.
            11 => door.leaves.push(sliding([left - open * clear, right - open * clear], 0.0)),
            12 => {
                door.leaves.push(sliding([left - open * half, left + half - open * half], 0.0));
                door.leaves.push(sliding([right - half + open * half, right + open * half], 0.0));
            }
            // The leaves slide in front of the first.
            13 | 14 => {
                let count = kind - 11;
                let width = clear / f64::from(count);
                for i in 0..count {
                    let x = left + width * f64::from(i) * (1.0 - open);
                    door.leaves.push(sliding([x, x + width], f64::from(i) - f64::from(count - 1) / 2.0));
                }
            }
            15 | 19 => door.leaves.push(sliding([left, right], 0.0)),
            16 => {
                let centre = DVec2::new(left + half, middle);
                door.lines.push((0..=180).map(|i| centre + DVec2::from_angle(f64::from(i) * SWING_STEP) * half).collect());
                for i in 0..4 {
                    let along = DVec2::from_angle(PI / 4.0 + f64::from(i) * PI / 2.0);
                    let side = along.perp() * thick / 2.0;
                    let end = centre + along * half;
                    door.leaves.push([centre - side, end - side, end + side, centre + side]);
                }
            }
            17 => {}
            18 => {
                // The folds keep their length as they are drawn together.
                const FOLDS: u32 = 8;
                let step = clear * (1.0 - open) / f64::from(FOLDS);
                let fold = clear / f64::from(FOLDS);
                let out = (fold * fold - step * step).max(0.0).sqrt() / 2.0;
                let turn = |i: u32| {
                    DVec2::new(left + step * f64::from(i), middle + if i % 2 == 0 { -out } else { out })
                };
                door.lines.push((0..=FOLDS).map(turn).collect());
            }
            // A leaf on each face of the wall.
            20 => {
                door.swing(&hinge(false, false), clear, thick, open, false);
                door.swing(&hinge(false, true), clear, thick, open, false);
            }
            _ => {}
        }
        Some(door)
    }

    /// The sashes a window shows in plan.
    fn sashes(&self, kind: i32) -> Vec<Sash> {
        let (left, right) = (self.frame_width, self.total - self.frame_width);
        let (centre, middle) = ((left + right) / 2.0, self.middle());
        let sash = |from: f64, to: f64, track: f64| Sash {
            x: [from, to],
            y: [middle + (track - 0.5) * self.thickness, middle + (track + 0.5) * self.thickness],
        };
        match kind {
            // Two casements that meet in the middle.
            5 => vec![sash(left, centre, 0.0), sash(centre, right, 0.0)],
            // One pane slides behind the other.
            6 => vec![sash(left, centre, -0.5), sash(centre, right, 0.5)],
            // Nothing to look through.
            8 => Vec::new(),
            _ => vec![sash(left, right, 0.0)],
        }
    }
}

struct Sash {
    x: [f64; 2],
    y: [f64; 2],
}

/// Where a leaf hangs, the way it runs along the wall when shut, and the side
/// it opens to.
struct Hinge {
    at: DVec2,
    x: f64,
    y: f64,
}

impl Hinge {
    fn place(&self, p: DVec2) -> DVec2 {
        self.at + DVec2::new(p.x * self.x, p.y * self.y)
    }
}

/// Chords of at most this angle draw a swing.
pub(super) const SWING_STEP: f64 = PI / 90.0;

#[derive(Default)]
struct Door {
    leaves: Vec<Quad>,
    lines: Vec<Vec<DVec2>>,
}

impl Door {
    /// A leaf that turns on its hinge, half a turn when fully open, and the
    /// arc its edge runs; `both` when it swings to the other side too.
    fn swing(&mut self, hinge: &Hinge, width: f64, thick: f64, open: f64, both: bool) {
        let angle = PI * open;
        let along = DVec2::from_angle(angle) * width;
        let across = DVec2::new(angle.sin(), -angle.cos()) * thick;
        self.leaves.push([DVec2::ZERO, across, across + along, along].map(|p| hinge.place(p)));
        let steps = (angle / SWING_STEP).ceil() as usize;
        if steps == 0 {
            return;
        }
        for side in [1.0, -1.0].into_iter().take(1 + usize::from(both)) {
            let edge = (0..=steps).map(|i| DVec2::from_angle(side * angle * i as f64 / steps as f64) * width);
            self.lines.push(edge.map(|p| hinge.place(p)).collect());
        }
    }

    /// Two panels that fold on each other, square to the wall when fully open.
    fn fold(&mut self, hinge: &Hinge, width: f64, thick: f64, open: f64) {
        let along = DVec2::from_angle(PI / 2.0 * open) * width / 2.0;
        let tip = DVec2::new(2.0 * along.x, 0.0);
        for (from, to) in [(DVec2::ZERO, along), (along, tip)] {
            let across = -(to - from).normalize_or_zero().perp() * thick;
            self.leaves.push([from, from + across, to + across, to].map(|p| hinge.place(p)));
        }
    }
}

fn quad(x: [f64; 2], y: [f64; 2]) -> Quad {
    [DVec2::new(x[0], y[0]), DVec2::new(x[1], y[0]), DVec2::new(x[1], y[1]), DVec2::new(x[0], y[1])]
}
