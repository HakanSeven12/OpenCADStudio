//! Doors, windows and plain openings: what each type draws in plan, and the
//! boxes it is made of.

use super::shape::{self, Ring};
use super::look::PlanPart;
use super::walls::Wall;
use super::{arch_entity, object_record, on_wall, ring_points, Frame, Line};
use document::classes::aec::AecRecord;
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
    /// Across the wall, where its two faces run beside the opening.
    faces: Option<[f64; 2]>,
    /// Of the frame around it; 0 without one.
    frame_width: f64,
    /// Of a leaf, or of a sash.
    thickness: f64,
    sash_width: f64,
    glass: f64,
    /// Across the wall, where the frame begins and ends.
    span: [f64; 2],
    /// Seen from the front, what is not a rectangle.
    shape: Option<Shape>,
}

/// A shape that is not a rectangle, seen from the front.
pub(super) struct Shape {
    /// Around the frame, or around the opening of what has none.
    pub(super) outline: Ring,
    /// The holes of a shape its drawing defines, in shares of the width and
    /// the height.
    holes: Vec<Ring>,
}

/// What a door or window is made of, by its place among the parts its
/// representation shows and by the field of its style that holds the
/// material.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Part {
    pub(super) index: usize,
    pub(super) material: &'static str,
}

/// The parts of a door or window: its frame, what moves in it, and the glass.
pub(super) fn parts(is_door: bool) -> [Part; 3] {
    let part = |index, material| Part { index, material };
    if is_door {
        [part(1, "frame_material"), part(0, "panel_material"), part(4, "glass_material")]
    } else {
        [part(0, "frame_material"), part(1, "sash_material"), part(2, "glass_material")]
    }
}
const FRAME: usize = 0;
const LEAF: usize = 1;
const GLASS: usize = 2;

/// A four-sided area of the plan between two heights above the foot.
pub(super) struct Block {
    pub(super) part: usize,
    pub(super) plan: Quad,
    pub(super) z: [f64; 2],
}

/// An upright board with holes: its outline and holes on one face, and the
/// way to the other face.
pub(super) struct Plate {
    pub(super) part: usize,
    pub(super) rings: Vec<Vec<DVec3>>,
    pub(super) by: DVec3,
}

/// The shape of an opening `size` wide and high, `None` for a rectangle.
pub(super) fn shape_of(
    body: &AecRecord,
    style: Option<&AecRecord>,
    document: &Document,
    size: DVec2,
) -> Option<Shape> {
    const FROM_PROFILE: i32 = 13;
    let from = style.unwrap_or(body);
    let number = ["shape", "door_shape", "window_shape"].iter().find_map(|name| from.integer(name))?;
    if number != FROM_PROFILE {
        let outline = shape::outline(number, size, body.real("rise").unwrap_or(0.0))?;
        return Some(Shape { outline, holes: Vec::new() });
    }
    let mut rings = shape_rings(from, document)?;
    let holes = rings.split_off(1);
    let mut outline: Ring = rings.pop()?.into_iter().map(|p| p * size).collect();
    if shape::area(&outline) < 0.0 {
        outline.reverse();
    }
    Some(Shape { outline, holes })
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

/// The height an opening takes of its wall, frame included.
pub(super) fn total_height(class: &str, body: &AecRecord, style: Option<&AecRecord>) -> Option<f64> {
    // A door has no frame at its foot.
    with_frame(body, style, body.real("height")?, if class == "AEC_DOOR" { 1.0 } else { 2.0 })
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
        let wall = on_wall(body, document).and_then(|(wall, _)| arch_entity(document, wall));
        let wall_width = wall.and_then(|wall| wall.native_record().ok()?.body()?.real("width"));
        let mut opening = Self::of(&data.dxf_name, body, document, wall_width)?;
        // The frame need not stand in the middle of a wall with several layers.
        opening.faces = wall.and_then(|wall| Wall::read(wall, document)).map(|wall| {
            let middle = DVec3::from(opening.frame.at(DVec2::new(opening.total / 2.0, opening.middle())));
            wall.faces_beside(middle).map(|p| opening.frame.local(p).y)
        });
        Some(opening)
    }

    /// The opening of the class `class` with the body `body`, in a wall
    /// `wall_width` wide.
    pub(super) fn of(class: &str, body: &AecRecord, document: &Document, wall_width: Option<f64>) -> Option<Self> {
        let frame = Frame::read(body)?;
        if matches!(class, "AEC_OPENING" | "AEC_WINDOW_ASSEMBLY") {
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
                faces: None,
                frame_width: 0.0,
                thickness: 0.0,
                sash_width: 0.0,
                glass: 0.0,
                span: [-wall / 2.0, wall / 2.0],
                shape: shape_of(body, None, document, DVec2::new(body.real("width")?, body.real("height")?)),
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
        let total = total_width(body, Some(&style))?;
        let height = total_height(class, body, Some(&style))?;
        Some(Self {
            frame,
            kind: if is_door {
                Kind::Door(style.integer("door_type")?)
            } else {
                Kind::Window(style.integer("window_type")?)
            },
            total,
            height,
            // A whole number in old drawings.
            open: body.real("open_percent").or_else(|| body.integer("open_percent").map(f64::from))?.clamp(0.0, 100.0) / 100.0,
            leaf: body.real("leaf").unwrap_or(0.0),
            wall_width,
            faces: None,
            frame_width: size("frame_width")?.max(0.0),
            thickness,
            sash_width: size("sash_width").unwrap_or(0.0),
            glass: size("glass_thickness").unwrap_or(0.0),
            span,
            shape: shape_of(body, Some(&style), document, DVec2::new(total, height)),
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
        self.faces
            .unwrap_or_else(|| [-0.5, 0.5].map(|side| self.middle() + side * wall))
            .map(|y| vec![DVec2::new(0.0, y), DVec2::new(self.total, y)])
            .to_vec()
    }

    /// What it draws in plan.
    pub(super) fn lines(&self) -> Option<Vec<Line>> {
        Some(self.part_lines()?.into_iter().map(|(_, line)| line).collect())
    }

    /// The same, with the part each line belongs to.
    pub(super) fn part_lines(&self) -> Option<Vec<(PlanPart, Line)>> {
        let mut outlines: Vec<(PlanPart, Quad)> = self.jambs().into_iter().map(|jamb| (PlanPart::Frame, jamb)).collect();
        let of = |part: PlanPart| move |line: Vec<DVec2>| (part, line);
        let lines: Vec<(PlanPart, Vec<DVec2>)> = match self.kind {
            Kind::Opening => self.wall_faces().into_iter().map(of(PlanPart::Face)).collect(),
            Kind::Door(kind) => {
                let door = self.door(kind)?;
                outlines.extend(door.leaves.iter().map(|leaf| (PlanPart::Leaf, leaf.quad())));
                door.lines.into_iter().map(of(PlanPart::Swing)).collect()
            }
            Kind::Window(kind) => {
                let mut lines = Vec::new();
                for sash in self.sashes(kind) {
                    let ([left, right], [near, far]) = (sash.x, sash.y);
                    outlines.push((PlanPart::Leaf, quad(sash.x, sash.y)));
                    let (left, right) = (left + self.sash_width, right - self.sash_width);
                    let middle = (near + far) / 2.0;
                    for (part, [x0, y0, x1, y1]) in [
                        (PlanPart::Leaf, [left, near, left, far]),
                        (PlanPart::Leaf, [right, near, right, far]),
                        (PlanPart::Glass, [left, middle, right, middle]),
                    ] {
                        lines.push((part, vec![DVec2::new(x0, y0), DVec2::new(x1, y1)]));
                    }
                }
                lines.extend(self.wall_faces().into_iter().map(of(PlanPart::Face)));
                lines
            }
        };
        let closed = outlines.into_iter().map(|(part, [a, b, c, d])| (part, vec![a, b, c, d, a]));
        Some(closed.chain(lines).map(|(part, line)| (part, self.frame.line(line))).collect())
    }

    /// The boxes it is made of, where it is a rectangle.
    pub(super) fn blocks(&self) -> Option<Vec<Block>> {
        if self.shape.is_some() || self.kind == Kind::Opening {
            return Some(Vec::new());
        }
        let block = |part, plan, z| Block { part, plan, z };
        let head = self.height - self.frame_width;
        let mut blocks: Vec<_> =
            self.jambs().into_iter().map(|jamb| block(FRAME, jamb, [0.0, self.height])).collect();
        let across = quad([self.frame_width, self.total - self.frame_width], self.span);
        if self.frame_width > 0.0 {
            blocks.push(block(FRAME, across, [head, self.height]));
        }
        match self.kind {
            Kind::Opening => {}
            Kind::Door(kind) => {
                let lift = self.lift(kind);
                let leaves = self.door(kind)?.leaves;
                blocks.extend(leaves.iter().map(|leaf| block(LEAF, leaf.quad(), [lift, head + lift])));
            }
            Kind::Window(kind) => {
                if self.frame_width > 0.0 {
                    blocks.push(block(FRAME, across, [0.0, self.frame_width]));
                }
                let (low, high) = (self.frame_width, head);
                let rail = self.sash_width;
                for sash in self.sashes(kind) {
                    let [left, right] = sash.x;
                    let inside = [left + rail, right - rail];
                    blocks.extend([
                        block(LEAF, quad([left, left + rail], sash.y), [low, high]),
                        block(LEAF, quad([right - rail, right], sash.y), [low, high]),
                        block(LEAF, quad(inside, sash.y), [low, low + rail]),
                        block(LEAF, quad(inside, sash.y), [high - rail, high]),
                        block(GLASS, quad(inside, self.pane(&sash)), [low + rail, high - rail]),
                    ]);
                }
            }
        }
        Some(blocks)
    }

    /// How far above its foot a door hangs: an overhead door opens upwards.
    fn lift(&self, kind: i32) -> f64 {
        if kind == 15 { self.open * (self.height - self.frame_width) } else { 0.0 }
    }

    /// Across the wall, the glass in the middle of a sash.
    fn pane(&self, sash: &Sash) -> [f64; 2] {
        let middle = (sash.y[0] + sash.y[1]) / 2.0;
        [middle - self.glass / 2.0, middle + self.glass / 2.0]
    }

    /// The boards it is made of, where it is not a rectangle.
    pub(super) fn plates(&self) -> Vec<Plate> {
        let Some(Shape { outline, holes }) = &self.shape else {
            return Vec::new();
        };
        let is_door = match self.kind {
            Kind::Opening => return Vec::new(),
            Kind::Door(_) => true,
            Kind::Window(_) => false,
        };
        // Where the frame is too wide to follow the shape, what is in it is
        // the shape made smaller.
        let low = DVec2::new(self.frame_width, if is_door { 0.0 } else { self.frame_width });
        let clear = DVec2::new(self.total - 2.0 * self.frame_width, self.height - self.frame_width - low.y);
        let size = DVec2::new(self.total, self.height);
        let inner = (self.frame_width > 0.0)
            .then(|| shape::inset(outline, self.frame_width, is_door))
            .flatten()
            .unwrap_or_else(|| outline.iter().map(|p| low + *p / size * clear).collect());
        let holes: Vec<Ring> = holes.iter().map(|hole| hole.iter().map(|p| low + *p * clear).collect()).collect();
        let mut plates = Vec::new();
        // A board of `rings` over `y` of the wall.
        let flat = |part, rings: &[Ring], y: [f64; 2]| {
            let whole = Leaf { at: DVec2::new(0.0, y[0]), along: DVec2::X, across: DVec2::Y * (y[1] - y[0]), x: [0.0, 1.0] };
            self.board(part, &whole, rings, 0.0)
        };
        if self.frame_width > 0.0 {
            plates.push(flat(FRAME, &shape::frame(outline, &inner, is_door), self.span));
        }
        // What a part of the width shows, and the holes in it.
        let share = |mut x: [f64; 2]| {
            x.sort_by(f64::total_cmp);
            let board = shape::between(&inner, x)?;
            Some((board, holes.iter().filter_map(|hole| shape::between(hole, x)).collect::<Vec<_>>()))
        };
        match self.kind {
            Kind::Opening => {}
            Kind::Door(kind) => {
                let lift = self.lift(kind);
                for leaf in self.door(kind).map(|door| door.leaves).unwrap_or_default() {
                    let Some((board, holes)) = share(leaf.x) else { continue };
                    let rings: Vec<Ring> = std::iter::once(board).chain(holes.iter().cloned()).collect();
                    plates.push(self.board(LEAF, &leaf, &rings, lift));
                    if self.glass > 0.0 {
                        let thin = (self.glass / leaf.across.length()).min(1.0);
                        let at = leaf.at + leaf.across * (1.0 - thin) / 2.0;
                        let pane = Leaf { at, across: leaf.across * thin, ..leaf };
                        plates.extend(holes.into_iter().map(|hole| self.board(GLASS, &pane, &[hole], lift)));
                    }
                }
            }
            Kind::Window(kind) => {
                for sash in self.sashes(kind) {
                    let Some((board, mut holes)) = share(sash.x) else { continue };
                    if holes.is_empty() {
                        holes.extend(shape::inset(&board, self.sash_width, false));
                    }
                    let rings: Vec<Ring> = std::iter::once(board).chain(holes.iter().cloned()).collect();
                    plates.push(flat(LEAF, &rings, sash.y));
                    if self.glass > 0.0 {
                        plates.extend(holes.into_iter().map(|hole| flat(GLASS, &[hole], self.pane(&sash))));
                    }
                }
            }
        }
        plates
    }

    /// `rings`, seen from the front, on a leaf hung `lift` above the foot.
    fn board(&self, part: usize, leaf: &Leaf, rings: &[Ring], lift: f64) -> Plate {
        let world = |p: DVec2| DVec3::from(self.frame.at(p));
        let place = |p: &DVec2| {
            let along = leaf.along * ((p.x - leaf.x[0]) / (leaf.x[1] - leaf.x[0]));
            world(leaf.at + along) + self.frame.z * (p.y + lift)
        };
        Plate {
            part,
            rings: rings.iter().map(|ring| ring.iter().map(place).collect()).collect(),
            by: world(leaf.at + leaf.across) - world(leaf.at),
        }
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
        // A leaf that slides along the wall by `slid`, `track` thicknesses
        // beside the middle.
        let sliding = |x: [f64; 2], slid: f64, track: f64| Leaf {
            at: DVec2::new(x[0] + slid, middle + (track - 0.5) * thick),
            along: DVec2::X * (x[1] - x[0]),
            across: DVec2::Y * thick,
            x,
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
            11 => door.leaves.push(sliding([left, right], -open * clear, 0.0)),
            12 => {
                door.leaves.push(sliding([left, left + half], -open * half, 0.0));
                door.leaves.push(sliding([right - half, right], open * half, 0.0));
            }
            // The leaves slide in front of the first.
            13 | 14 => {
                let count = kind - 11;
                let width = clear / f64::from(count);
                for i in 0..count {
                    let x = left + width * f64::from(i);
                    let slid = -width * f64::from(i) * open;
                    door.leaves.push(sliding([x, x + width], slid, f64::from(i) - f64::from(count - 1) / 2.0));
                }
            }
            15 | 19 => door.leaves.push(sliding([left, right], 0.0, 0.0)),
            16 => {
                let centre = DVec2::new(left + half, middle);
                door.lines.push((0..=180).map(|i| centre + DVec2::from_angle(f64::from(i) * SWING_STEP) * half).collect());
                for i in 0..4 {
                    let along = DVec2::from_angle(PI / 4.0 + f64::from(i) * PI / 2.0);
                    let across = along.perp() * thick;
                    let at = centre - across / 2.0;
                    door.leaves.push(Leaf { at, along: along * half, across, x: [centre.x, right] });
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
                    DVec2::new(left + step * f64::from(i), middle + if i.is_multiple_of(2) { -out } else { out })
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

    fn leaf(&self, from: DVec2, along: DVec2, across: DVec2, x: [f64; 2]) -> Leaf {
        let turned = |way: DVec2| self.place(way) - self.at;
        Leaf {
            at: self.place(from),
            along: turned(along),
            across: turned(across),
            x: x.map(|x| self.at.x + x * self.x),
        }
    }
}

/// Chords of at most this angle draw a swing.
pub(super) const SWING_STEP: f64 = PI / 90.0;

/// A leaf of a door in plan: where it begins, the ways along and across it,
/// and what it covers of the width of the door when shut.
#[derive(Clone, Copy)]
struct Leaf {
    at: DVec2,
    along: DVec2,
    across: DVec2,
    x: [f64; 2],
}

impl Leaf {
    fn quad(&self) -> Quad {
        let Self { at, along, across, .. } = *self;
        [at, at + across, at + across + along, at + along]
    }
}

#[derive(Default)]
struct Door {
    leaves: Vec<Leaf>,
    lines: Vec<Vec<DVec2>>,
}

impl Door {
    /// A leaf that turns on its hinge, half a turn when fully open, and the
    /// arc its edge runs; `both` when it swings to the other side too.
    fn swing(&mut self, hinge: &Hinge, width: f64, thick: f64, open: f64, both: bool) {
        let angle = PI * open;
        let along = DVec2::from_angle(angle) * width;
        let across = DVec2::new(angle.sin(), -angle.cos()) * thick;
        self.leaves.push(hinge.leaf(DVec2::ZERO, along, across, [0.0, width]));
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
        for (from, to, x) in [(DVec2::ZERO, along, [0.0, width / 2.0]), (along, tip, [width / 2.0, width])] {
            let across = -(to - from).normalize_or_zero().perp() * thick;
            self.leaves.push(hinge.leaf(from, to - from, across, x));
        }
    }
}

fn quad(x: [f64; 2], y: [f64; 2]) -> Quad {
    [DVec2::new(x[0], y[0]), DVec2::new(x[1], y[0]), DVec2::new(x[1], y[1]), DVec2::new(x[0], y[1])]
}
