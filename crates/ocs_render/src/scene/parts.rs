//! The parts a layout viewport shows: the blocks holding a solid, surface or
//! mesh, however deep the subassemblies placing them nest, how many of each
//! the assemblies in view hold, and a point where each is seen on the sheet.
//! PARTSLIST and AUTOBALLOON number them alike.

use document::{Document, EntityType, Handle};
use glam::{DVec2, DVec3};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use super::render_graph::draws_through_mesh_cache;
use super::Scene;

#[path = "parts_same.rs"]
mod same;

/// One line of a parts list; its item number is its place in the list, from 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// The block that is the part, or the subassembly listed as one.
    pub block: Handle,
    pub name: String,
    pub quantity: usize,
    /// Places of the sheet where the part shows, in its middle and along its
    /// edges, of each time it is placed; none when others hide it.
    pub points: Vec<DVec2>,
    /// It is a subassembly that is not taken apart.
    pub assembly: bool,
    /// The subassembly that was taken apart to list it, if any.
    pub inside: Option<Handle>,
    /// Other blocks that are the same part, counted in `quantity`, and the
    /// places where each shows.
    pub same: Vec<(Handle, Vec<DVec2>)>,
}

/// How far a parts list takes the assemblies apart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Detail {
    /// Subassemblies this deep are listed as one item: at 1 those placed in
    /// the assembly itself. `None` goes down to the parts.
    pub level: Option<usize>,
    /// Subassemblies taken apart, or kept whole, whatever their level.
    pub own: Vec<(Handle, bool)>,
}

impl Detail {
    fn opens(&self, block: Handle, depth: usize) -> bool {
        let own = self.own.iter().find(|(of, _)| *of == block).map(|(_, open)| *open);
        own.unwrap_or_else(|| self.level.is_none_or(|level| depth < level))
    }

    /// Takes `block` apart, or keeps it whole.
    pub fn set(&mut self, block: Handle, open: bool) {
        self.own.retain(|(of, _)| *of != block);
        self.own.push((block, open));
    }
}

/// What [`Scene::viewport_parts`] finds.
#[derive(Clone, Debug, Default)]
pub struct ViewportParts {
    pub parts: Vec<Part>,
    /// The assemblies in view: what [`Scene::list_parts`] counts.
    pub roots: Vec<Handle>,
    /// The solids' lower left and upper right corners on the sheet.
    pub drawn: Option<[DVec2; 2]>,
    pub ink: Ink,
    /// What is drawn on the sheet itself, without the viewports' edges, as
    /// lines with the object each is of.
    pub lines: Vec<(Handle, [DVec2; 2])>,
}

const NOTHING: u32 = u32::MAX;
/// In a cell that several parts share.
const MIXED: u32 = u32::MAX - 1;

/// Which places of the sheet are drawn on, by square cells, and which part
/// (its place in the list) each cell shows.
#[derive(Clone, Debug, Default)]
pub struct Ink {
    origin: DVec2,
    cell: f64,
    width: usize,
    height: usize,
    shows: Vec<u32>,
    /// Covered cells left of and below each cell corner.
    counts: Vec<u32>,
}

impl Ink {
    fn new(origin: DVec2, cell: f64, width: usize, height: usize, shows: Vec<u32>) -> Self {
        let mut counts = vec![0u32; (width + 1) * (height + 1)];
        for y in 0..height {
            let mut row = 0;
            for x in 0..width {
                row += u32::from(shows[y * width + x] != NOTHING);
                counts[(y + 1) * (width + 1) + x + 1] = counts[y * (width + 1) + x + 1] + row;
            }
        }
        Self { origin, cell, width, height, shows, counts }
    }

    /// The cells between two corners that `lines` run through.
    pub fn of_lines(lines: impl Iterator<Item = [DVec2; 2]>, [lo, hi]: [DVec2; 2], cell: f64) -> Self {
        let size = ((hi - lo) / cell).ceil().clamp(DVec2::ONE, DVec2::splat(4000.0));
        let (width, height) = (size.x as usize, size.y as usize);
        let mut shows = vec![NOTHING; width * height];
        for [a, b] in lines {
            let Some([a, b]) = clipped(a, b, lo, hi) else {
                continue;
            };
            let steps = (a.distance(b) / (cell * 0.5)).ceil().max(1.0);
            for k in 0..=steps as usize {
                let p = ((a.lerp(b, k as f64 / steps) - lo) / cell).floor().clamp(DVec2::ZERO, size - 1.0);
                shows[p.y as usize * width + p.x as usize] = MIXED;
            }
        }
        Self::new(lo, cell, width, height, shows)
    }

    /// Whether anything shows between two corners.
    fn covers(&self, lo: DVec2, hi: DVec2) -> bool {
        if self.counts.is_empty() {
            return false;
        }
        let end = DVec2::new(self.width as f64, self.height as f64);
        let a = ((lo - self.origin) / self.cell).floor().clamp(DVec2::ZERO, end);
        let b = ((hi - self.origin) / self.cell).ceil().clamp(DVec2::ZERO, end);
        let at = |x: f64, y: f64| self.counts[y as usize * (self.width + 1) + x as usize];
        at(b.x, b.y) + at(a.x, a.y) > at(a.x, b.y) + at(b.x, a.y)
    }

    /// How much of the way from the arrow at `tip` to `end` runs over the
    /// part `own` it points at and over anything else, and how many times it
    /// comes onto something else.
    fn way_over(&self, tip: DVec2, end: DVec2, own: u32) -> (f64, f64, u32) {
        let length = tip.distance(end);
        if self.shows.is_empty() || length < 1e-9 {
            return (0.0, 0.0, 0);
        }
        let steps = (length / self.cell).ceil().max(1.0);
        let (mut on_own, mut on_other, mut entries) = (0u32, 0u32, 0);
        let mut before = own;
        for k in 0..steps as usize {
            let p = ((tip.lerp(end, (k as f64 + 0.5) / steps) - self.origin) / self.cell).floor();
            let outside = p.x < 0.0 || p.y < 0.0 || p.x >= self.width as f64 || p.y >= self.height as f64;
            let mut here = if outside { NOTHING } else { self.shows[p.y as usize * self.width + p.x as usize] };
            // The edge cells of the part under the arrow show its neighbour too.
            if here == MIXED && k < 3 && own != NOTHING {
                here = own;
            }
            if here == own && here != NOTHING {
                on_own += 1;
            } else if here != NOTHING {
                on_other += 1;
                entries += u32::from(before == NOTHING || before == own);
            }
            before = here;
        }
        let step = length / steps;
        (f64::from(on_own) * step, f64::from(on_other) * step, entries)
    }
}

/// The piece of a line between two corners.
fn clipped(a: DVec2, b: DVec2, lo: DVec2, hi: DVec2) -> Option<[DVec2; 2]> {
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for axis in 0..2 {
        let (start, way) = (a[axis], b[axis] - a[axis]);
        if way.abs() < 1e-12 {
            if start < lo[axis] || start > hi[axis] {
                return None;
            }
            continue;
        }
        let (t, u) = ((lo[axis] - start) / way, (hi[axis] - start) / way);
        from = from.max(t.min(u));
        to = to.min(t.max(u));
    }
    (from <= to).then(|| [a.lerp(b, from), a.lerp(b, to)])
}

/// Pixels along the picture's longer side: at 1:50 on an A3 sheet a pixel is
/// a fifth of a millimetre, so a nut still gets a few.
const PICTURE_SIDE: f64 = 2000.0;
/// Pixels along the side of a cell of [`Ink`].
const INK_PIXELS: usize = 4;
/// Pixels along the side of a tile holding one place to point at.
const EDGE_TILE: usize = 48;
const EMPTY: u64 = u64::MAX;
/// What covers a pixel when no part of the list does.
const NO_PART: u32 = u32::MAX - 1;
/// How much less than at its clearest place a part may show where its arrow
/// points.
const CLEAR_ENOUGH: f64 = 0.6;

/// One line of a list being counted.
#[derive(Clone, Copy)]
struct Line {
    block: Handle,
    count: usize,
    assembly: bool,
    inside: Option<Handle>,
}

/// Adds `line` to `lines`, to the one of the same block if there is one.
fn add_line(lines: &mut Vec<Line>, at: &mut FxHashMap<Handle, usize>, line: Line) {
    match at.get(&line.block) {
        Some(&k) => lines[k].count += line.count,
        None => {
            at.insert(line.block, lines.len());
            lines.push(line);
        }
    }
}

/// Counts what the blocks of `doc` place.
struct Walk<'a> {
    doc: &'a Document,
    /// The layers the view does not show.
    hidden: &'a dyn Fn(&str) -> bool,
    detail: &'a Detail,
    /// The blocks being walked: one that places itself is not followed.
    open: Vec<Handle>,
    lines: FxHashMap<(Handle, usize), Vec<Line>>,
    levels: FxHashMap<Handle, Option<usize>>,
}

impl<'a> Walk<'a> {
    fn new(doc: &'a Document, hidden: &'a dyn Fn(&str) -> bool, detail: &'a Detail) -> Self {
        Self { doc, hidden, detail, open: Vec::new(), lines: FxHashMap::default(), levels: FxHashMap::default() }
    }

    fn members(&self, record: &'a document::BlockRecord) -> impl Iterator<Item = &'a EntityType> + 'a {
        let (doc, hidden) = (self.doc, self.hidden);
        record
            .entity_handles
            .iter()
            .filter_map(move |handle| doc.get_entity(*handle))
            .filter(move |entity| !entity.common().invisible && !hidden(&entity.common().layer))
    }

    fn inserts(&self, record: &'a document::BlockRecord) -> Vec<&'a document::entities::Insert> {
        self.members(record)
            .filter_map(|member| match member {
                EntityType::Insert(insert) => Some(insert.as_ref()),
                _ => None,
            })
            .collect()
    }

    /// How many levels of subassemblies `block` has: 0 for a part, 1 for a
    /// block placing parts only; `None` when there is no part in it.
    fn levels(&mut self, block: &str) -> Option<usize> {
        let record = self.doc.block_records.get(block)?;
        if let Some(known) = self.levels.get(&record.handle) {
            return *known;
        }
        if self.open.contains(&record.handle) {
            return None;
        }
        self.open.push(record.handle);
        let inserts = self.inserts(record);
        let below = inserts.iter().filter_map(|insert| self.levels(&insert.block_name)).max();
        self.open.pop();
        let part = self.members(record).any(draws_through_mesh_cache).then_some(0);
        let levels = below.map(|below| below + 1).or(part);
        self.levels.insert(record.handle, levels);
        levels
    }

    /// The lines an insert of `block`, `depth` deep in the assembly, gives, in
    /// the order they first appear.
    fn lines(&mut self, block: &str, depth: usize) -> Vec<Line> {
        let Some(record) = self.doc.block_records.get(block) else {
            return Vec::new();
        };
        let Some(levels) = self.levels(block) else {
            return Vec::new();
        };
        // Without a level, and past it, a block gives the same at any depth.
        let key = (record.handle, self.detail.level.map_or(1, |level| depth.min(level)).min(depth));
        if let Some(known) = self.lines.get(&key) {
            return known.clone();
        }
        if self.open.contains(&record.handle) {
            return Vec::new();
        }
        let itself = Line { block: record.handle, count: 1, assembly: false, inside: None };
        if depth > 0 && levels > 0 && !self.detail.opens(record.handle, depth) {
            return vec![Line { assembly: true, ..itself }];
        }
        self.open.push(record.handle);
        let mut found = Vec::new();
        let mut at = FxHashMap::default();
        if self.members(record).any(draws_through_mesh_cache) {
            add_line(&mut found, &mut at, itself);
        }
        for insert in self.inserts(record) {
            for line in self.lines(&insert.block_name, depth + 1) {
                let inside = line.inside.or((depth > 0).then_some(record.handle));
                add_line(&mut found, &mut at, Line { count: line.count * copies(insert), inside, ..line });
            }
        }
        self.open.pop();
        self.lines.insert(key, found.clone());
        found
    }

    /// The block whose line a solid placed through `path` counts in, `first`
    /// deep in the assembly.
    fn item(&mut self, path: &[Handle], first: usize) -> Option<Handle> {
        let mut last = None;
        for (k, insert) in path.iter().enumerate() {
            let EntityType::Insert(insert) = self.doc.get_entity(*insert)? else {
                return None;
            };
            let block = self.doc.block_records.get(&insert.block_name)?.handle;
            last = Some(block);
            let depth = first + k;
            if depth > 0 && self.levels(&insert.block_name)? > 0 && !self.detail.opens(block, depth) {
                break;
            }
        }
        last
    }
}

/// How many times an insert places its block.
fn copies(insert: &document::entities::Insert) -> usize {
    usize::from(insert.row_count.max(1)) * usize::from(insert.column_count.max(1))
}

impl Scene {
    /// The parts of the assemblies `viewport` shows. The counts are of the
    /// whole assemblies, also of what the viewport crops or hides.
    /// `detail` tells which subassemblies count as one part.
    pub fn viewport_parts(&self, viewport: Handle, detail: &Detail) -> ViewportParts {
        let doc = &self.session.document;
        let Some(EntityType::Viewport(vp)) = doc.get_entity(viewport) else {
            return ViewportParts::default();
        };
        let Some(camera) = self.camera_for_viewport(viewport) else {
            return ViewportParts::default();
        };
        if !(vp.width > 1e-9 && vp.height > 1e-9) {
            return ViewportParts::default();
        }
        let hidden_handles = self.viewport_hidden_handles(viewport);
        let meshes = self.meshes_for_viewport(viewport, &hidden_handles);

        // Each solid of a block counts as the part that block is, or as the
        // subassembly kept whole that places it.
        let mut part_of_solid: FxHashMap<Handle, Handle> = FxHashMap::default();
        for record in doc.block_records.iter() {
            for &member in &record.entity_handles {
                if doc.get_entity(member).is_some_and(draws_through_mesh_cache) {
                    part_of_solid.insert(member, record.handle);
                }
            }
        }

        let per_unit = PICTURE_SIDE / vp.width.max(vp.height);
        let width = ((vp.width * per_unit).round() as usize).max(1);
        let height = ((vp.height * per_unit).round() as usize).max(1);
        let view = camera.view_proj_rte(iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: width as f32,
            height: height as f32,
        });
        let eye = camera.eye();
        let away = -(camera.rotation * glam::Vec3::Z).as_dvec3();
        // The solids drawn, each with the number its pixels carry: its place
        // in `drawn_parts`, which tells its part.
        let mut drawn_parts: Vec<(Handle, &[Handle])> = Vec::new();
        let placed: Vec<(&super::MeshLodSet, u32)> = meshes
            .iter()
            .map(|set| {
                let part = set
                    .instance_source
                    .as_ref()
                    .and_then(|source| part_of_solid.get(&source.handle));
                let number = part.map_or(NO_PART, |part| {
                    drawn_parts.push((*part, &set.instance_path[..]));
                    drawn_parts.len() as u32 - 1
                });
                (set.as_ref(), number)
            })
            .collect();

        let picture = Picture::new(width, height);
        let in_view: Vec<bool> = {
            use crate::par::prelude::*;
            placed
                .par_iter()
                .with_max_len(1)
                .map(|(set, number)| picture.draw(set, *number, view.as_dmat4(), eye, away))
                .collect()
        };

        // The assemblies in view, in the drawing's order.
        let shown: FxHashSet<Handle> = placed
            .iter()
            .zip(&in_view)
            .filter(|(_, seen)| **seen)
            .filter_map(|((set, _), _)| set.instance_handle)
            .collect();
        let hidden_layer = |name: &str| hides_layer(doc, vp, name);
        let model = doc.block_records.get("*Model_Space");
        let roots: Vec<Handle> = model
            .iter()
            .flat_map(|record| &record.entity_handles)
            .copied()
            .filter(|root| shown.contains(root))
            .collect();
        let mut walk = Walk::new(doc, &hidden_layer, detail);
        let (listed, first) = listed_in(&mut walk, &roots);
        let at: FxHashMap<Handle, usize> = listed.iter().enumerate().map(|(k, line)| (line.block, k)).collect();
        let items = Items::new(self.same_lines(&listed));

        let clip = self.viewport_snap_clip(vp);
        let to_sheet = |x: usize, y: usize| {
            DVec2::new(
                vp.center.x + ((x as f64 + 0.5) / width as f64 - 0.5) * vp.width,
                vp.center.y + ((y as f64 + 0.5) / height as f64 - 0.5) * vp.height,
            )
        };
        let visible = |x: usize, y: usize| {
            clip.as_ref().is_none_or(|clip| clip.contains_paper_point(to_sheet(x, y)))
        };
        let (seen, corners, shows) = picture.inner_points(drawn_parts.len(), visible);
        // The number of each drawn solid's part in the list.
        let listed_as: Vec<Option<usize>> = drawn_parts
            .iter()
            .map(|(part, path)| at.get(&walk.item(path, first).unwrap_or(*part)).copied())
            .collect();
        let mut clearest = vec![0u32; listed.len()];
        for (k, (depth, _)) in listed_as.iter().zip(&seen) {
            if let Some(k) = k {
                clearest[*k] = clearest[*k].max(*depth);
            }
        }
        let mut points: Vec<Vec<DVec2>> = vec![Vec::new(); listed.len()];
        for (k, (depth, pixels)) in listed_as.iter().zip(&seen) {
            if let Some(k) = k.filter(|k| f64::from(*depth) >= f64::from(clearest[*k]) * CLEAR_ENOUGH) {
                points[k].extend(pixels.iter().map(|&(x, y)| to_sheet(x, y)));
            }
        }
        let (columns, rows) = (width.div_ceil(INK_PIXELS), height.div_ceil(INK_PIXELS));
        let ink = Ink::new(
            DVec2::new(vp.center.x - vp.width * 0.5, vp.center.y - vp.height * 0.5),
            vp.width / width as f64 * INK_PIXELS as f64,
            columns,
            rows,
            (0..columns * rows)
                .map(|cell| {
                    let (cx, cy) = (cell % columns * INK_PIXELS, cell / columns * INK_PIXELS);
                    let mut here = NOTHING;
                    for y in cy..(cy + INK_PIXELS).min(height) {
                        for solid in &shows[y * width + cx..y * width + (cx + INK_PIXELS).min(width)] {
                            if *solid == u32::MAX {
                                continue;
                            }
                            let part = listed_as.get(*solid as usize).copied().flatten().map_or(MIXED, |k| items.of[k] as u32);
                            here = if here == NOTHING || here == part { part } else { MIXED };
                        }
                    }
                    here
                })
                .collect(),
        );
        ViewportParts {
            ink,
            lines: self.sheet_lines(),
            parts: items.parts(doc, &listed, points),
            roots,
            drawn: corners.map(|[(x0, y0), (x1, y1)]| [to_sheet(x0, y0), to_sheet(x1, y1)]),
        }
    }
}

/// Whether `viewport` does not show the layer `name`.
fn hides_layer(doc: &Document, viewport: &document::entities::Viewport, name: &str) -> bool {
    doc.layers.get(name).is_some_and(|layer| {
        layer.flags.off || layer.flags.frozen || viewport.frozen_layers.contains(&layer.handle)
    })
}

/// The lines of the assemblies `roots` place in the model, and how deep the
/// roots are: one assembly alone is what the list is of, so its own members
/// are the first level. Otherwise the roots themselves are.
fn listed_in(walk: &mut Walk, roots: &[Handle]) -> (Vec<Line>, usize) {
    let inserts: Vec<_> = roots
        .iter()
        .filter_map(|root| match walk.doc.get_entity(*root)? {
            EntityType::Insert(insert) => Some(insert),
            _ => None,
        })
        .collect();
    let first = usize::from(!matches!(inserts.as_slice(), [one] if copies(one) == 1));
    let mut listed = Vec::new();
    let mut at = FxHashMap::default();
    for insert in inserts {
        for line in walk.lines(&insert.block_name, first) {
            add_line(&mut listed, &mut at, Line { count: line.count * copies(insert), ..line });
        }
    }
    (listed, first)
}

/// Which item of the list each line of the count is in.
struct Items {
    of: Vec<usize>,
    count: usize,
}

impl Items {
    /// `first` has for each line the first one that is the same part.
    fn new(first: Vec<usize>) -> Self {
        let (mut of, mut count) = (Vec::with_capacity(first.len()), 0);
        for (k, first) in first.into_iter().enumerate() {
            if first < k {
                of.push(of[first]);
            } else {
                of.push(count);
                count += 1;
            }
        }
        Self { of, count }
    }

    /// The items with their blocks' names; `points` has the places where each
    /// line shows.
    fn parts(&self, doc: &Document, lines: &[Line], points: Vec<Vec<DVec2>>) -> Vec<Part> {
        let names: FxHashMap<Handle, &str> =
            doc.block_records.iter().map(|record| (record.handle, record.name.as_str())).collect();
        let mut parts: Vec<Part> = Vec::with_capacity(self.count);
        for ((line, points), item) in lines.iter().zip(points).zip(&self.of) {
            if let Some(part) = parts.get_mut(*item) {
                part.quantity += line.count;
                part.same.push((line.block, points));
                continue;
            }
            parts.push(Part {
                block: line.block,
                name: names.get(&line.block).copied().unwrap_or_default().to_string(),
                quantity: line.count,
                points,
                assembly: line.assembly,
                inside: line.inside,
                same: Vec::new(),
            });
        }
        parts
    }
}

impl Scene {
    /// The parts of the assemblies `roots` that `viewport` shows, counted
    /// again at another `detail` without looking where each is seen; and how
    /// many levels there are to choose from.
    pub fn list_parts(&self, viewport: Handle, roots: &[Handle], detail: &Detail) -> (Vec<Part>, usize) {
        let doc = &self.session.document;
        let Some(EntityType::Viewport(vp)) = doc.get_entity(viewport) else {
            return Default::default();
        };
        let hidden = |name: &str| hides_layer(doc, vp, name);
        let mut walk = Walk::new(doc, &hidden, detail);
        let (lines, first) = listed_in(&mut walk, roots);
        let deepest = roots.iter().filter_map(|root| match doc.get_entity(*root)? {
            EntityType::Insert(insert) => walk.levels(&insert.block_name),
            _ => None,
        });
        let levels = deepest.max().unwrap_or(0) + first;
        let nowhere = vec![Vec::new(); lines.len()];
        (Items::new(self.same_lines(&lines)).parts(doc, &lines, nowhere), levels.max(1))
    }
}

impl Scene {
    /// What is drawn on the open layout's sheet, as [`ViewportParts::lines`].
    fn sheet_lines(&self) -> Vec<(Handle, [DVec2; 2])> {
        let doc = &self.session.document;
        let set = self.paper_sheet_wires_arc();
        let mut lines = Vec::new();
        for wire in set.wires.iter() {
            let Some(handle) = Self::handle_from_wire_name(&wire.name) else {
                continue;
            };
            if doc.get_entity(handle).is_none_or(|entity| matches!(entity, EntityType::Viewport(_))) {
                continue;
            }
            let at = |k: usize| {
                let (high, low) = (wire.points[k], wire.points_low.get(k).unwrap_or([0.0; 3]));
                DVec2::new(f64::from(high[0]) + f64::from(low[0]), f64::from(high[1]) + f64::from(low[1]))
            };
            let before = lines.len();
            lines.extend((1..wire.points.len()).map(|k| [at(k - 1), at(k)]).filter(|[a, b]| (*a + *b).is_finite()).map(|line| (handle, line)));
            // A text has no lines: its box, crossed.
            let [x0, y0, x1, y1] = wire.aabb.map(f64::from);
            let size = DVec2::new(x1 - x0, y1 - y0);
            if lines.len() == before && size.is_finite() && size.min_element() >= 0.0 && size.max_element() < 1e6 {
                for k in 0..=4 {
                    let y = y0 + size.y * f64::from(k) / 4.0;
                    lines.push((handle, [DVec2::new(x0, y), DVec2::new(x1, y)]));
                }
            }
        }
        lines
    }
}

/// What shows at each pixel: the nearest solid's distance over its own
/// number, in one value so that threads can draw into it together.
struct Picture {
    width: usize,
    height: usize,
    pixels: Vec<AtomicU64>,
}

impl Picture {
    fn new(width: usize, height: usize) -> Self {
        let pixels = (0..width * height).map(|_| AtomicU64::new(EMPTY)).collect();
        Self { width, height, pixels }
    }

    /// Draws a placed solid; whether any of it lies in the picture.
    fn draw(&self, set: &super::MeshLodSet, number: u32, view: glam::DMat4, eye: DVec3, away: DVec3) -> bool {
        let Some(mesh) = set.geometry_lods().first() else {
            return false;
        };
        let indices = set.display_lod(1).map_or(mesh.indices.as_slice(), |lod| lod.indices.as_slice());
        // Pixel x and y, and how far in front of the eye; `None` behind it.
        let corners: Vec<Option<DVec3>> = mesh
            .verts
            .iter()
            .enumerate()
            .map(|(i, high)| {
                let low = mesh.verts_low.get(i).copied().unwrap_or([0.0; 3]);
                let mut p = glam::Vec3::from(*high).as_dvec3() + glam::Vec3::from(low).as_dvec3();
                if let Some(transform) = &set.instance_transform {
                    let q = transform.apply(document::types::Vector3::new(p.x, p.y, p.z));
                    p = DVec3::new(q.x, q.y, q.z);
                }
                let p = p - eye;
                let clip = view * p.extend(1.0);
                (clip.w > 1e-9 && clip.is_finite()).then(|| {
                    DVec3::new(
                        (clip.x / clip.w * 0.5 + 0.5) * self.width as f64,
                        (clip.y / clip.w * 0.5 + 0.5) * self.height as f64,
                        p.dot(away),
                    )
                })
            })
            .collect();
        let mut inside = false;
        for triangle in indices.as_chunks::<3>().0 {
            let corner = |k: usize| corners.get(triangle[k] as usize).copied().flatten();
            if let (Some(a), Some(b), Some(c)) = (corner(0), corner(1), corner(2)) {
                inside |= self.fill(a, b, c, number);
            }
        }
        inside
    }

    fn fill(&self, a: DVec3, b: DVec3, c: DVec3, number: u32) -> bool {
        let (lo, hi) = (a.min(b).min(c), a.max(b).max(c));
        if hi.x < 0.0 || hi.y < 0.0 || lo.x >= self.width as f64 || lo.y >= self.height as f64 {
            return false;
        }
        let area = (b - a).truncate().perp_dot((c - a).truncate());
        if area.abs() < 1e-12 {
            return true;
        }
        // Pixel centres at half units; a triangle between them draws nothing.
        let first = |v: f64| (v - 0.5).ceil().max(0.0) as usize;
        let past = |v: f64, end: usize| ((v - 0.5).floor() + 1.0).clamp(0.0, end as f64) as usize;
        for y in first(lo.y)..past(hi.y, self.height) {
            for x in first(lo.x)..past(hi.x, self.width) {
                let p = DVec2::new(x as f64 + 0.5, y as f64 + 0.5);
                let u = (c - b).truncate().perp_dot(p - b.truncate()) / area;
                let v = (a - c).truncate().perp_dot(p - c.truncate()) / area;
                let w = 1.0 - u - v;
                if u >= 0.0 && v >= 0.0 && w >= 0.0 {
                    let depth = (u * a.z + v * b.z + w * c.z) as f32;
                    let value = u64::from(ordered(depth)) << 32 | u64::from(number);
                    self.pixels[y * self.width + x].fetch_min(value, Ordering::Relaxed);
                }
            }
        }
        true
    }

    /// For each of `count` solids how deep inside what shows of it a pixel
    /// lies at most, and pixels to point at: that one, where an arrow cannot
    /// be taken to point at a neighbour, and some all along the edge, a
    /// little inside; the corners of everything drawn; and what each pixel
    /// shows.
    #[allow(clippy::type_complexity)]
    fn inner_points(
        &self,
        count: usize,
        visible: impl Fn(usize, usize) -> bool,
    ) -> (Vec<(u32, Vec<(usize, usize)>)>, Option<[(usize, usize); 2]>, Vec<u32>) {
        let (w, h) = (self.width, self.height);
        let mut corners: Option<[(usize, usize); 2]> = None;
        let part: Vec<u32> = (0..w * h)
            .map(|k| {
                let value = self.pixels[k].load(Ordering::Relaxed);
                let (x, y) = (k % w, k / w);
                if value == EMPTY || !visible(x, y) {
                    return u32::MAX;
                }
                let [lo, hi] = corners.unwrap_or([(x, y); 2]);
                corners = Some([(lo.0.min(x), lo.1.min(y)), (hi.0.max(x), hi.1.max(y))]);
                value as u32
            })
            .collect();
        // Steps to the nearest pixel of anything else, in two sweeps.
        let mut depth = vec![0u32; w * h];
        for k in 0..w * h {
            let (x, y) = (k % w, k / w);
            let step = |inside: bool, n: usize| if inside && part[n] == part[k] { depth[n] } else { 0 };
            let left = step(x > 0, k.wrapping_sub(1).min(w * h - 1));
            let below = step(y > 0, k.wrapping_sub(w).min(w * h - 1));
            depth[k] = left.min(below) + 1;
        }
        let mut best: Vec<Option<(u32, usize)>> = vec![None; count];
        for k in (0..w * h).rev() {
            let (x, y) = (k % w, k / w);
            let step = |inside: bool, n: usize| if inside && part[n] == part[k] { depth[n] } else { 0 };
            let right = step(x + 1 < w, (k + 1).min(w * h - 1));
            let above = step(y + 1 < h, (k + w).min(w * h - 1));
            depth[k] = depth[k].min(right.min(above) + 1);
            if let Some(slot) = best.get_mut(part[k] as usize) {
                if slot.is_none_or(|(d, _)| depth[k] > d) {
                    *slot = Some((depth[k], k));
                }
            }
        }
        // Along the edge one for each tile, in each quarter around the
        // deepest pixel.
        let mut along: FxHashSet<(u32, usize, usize, bool, bool)> = FxHashSet::default();
        let mut found: Vec<(u32, Vec<(usize, usize)>)> =
            best.iter().map(|b| b.map_or((0, Vec::new()), |(d, k)| (d, vec![(k % w, k / w)]))).collect();
        for k in 0..w * h {
            let Some((deepest, middle)) = best.get(part[k] as usize).copied().flatten() else {
                continue;
            };
            let inside = deepest.min(2 + deepest / 8);
            if depth[k] != inside || k == middle {
                continue;
            }
            let (x, y) = (k % w, k / w);
            if along.insert((part[k], x / EDGE_TILE, y / EDGE_TILE, x > middle % w, y > middle / w)) {
                found[part[k] as usize].1.push((x, y));
            }
        }
        (found, corners, part)
    }
}

/// A distance as an integer that sorts the same way.
fn ordered(value: f32) -> u32 {
    let bits = value.to_bits();
    if bits >> 31 == 1 { !bits } else { bits | 1 << 31 }
}

/// What balloons are placed among.
pub struct BalloonRoom<'a> {
    /// The balloons' radius.
    pub radius: f64,
    pub drawn: [DVec2; 2],
    pub ink: &'a Ink,
    /// What is drawn on the sheet itself.
    pub lines: &'a Ink,
    pub sheet: Option<[DVec2; 2]>,
    /// The viewport's edge, which no balloon should lie on.
    pub frame: Option<[DVec2; 2]>,
    /// The other viewports and tables on the sheet.
    pub taken: &'a [[DVec2; 2]],
    /// The balloons that stay: where each points, and its middle.
    pub fixed: &'a [(DVec2, DVec2)],
}

/// A place to point at from a place to stand, and what is wrong with it
/// whatever the other balloons do.
#[derive(Clone, Copy)]
struct Choice {
    tip: DVec2,
    middle: DVec2,
    cost: f64,
}

/// Places for a balloon kept to choose from, and arrow places for each.
const PLACES_KEPT: usize = 260;
const TIPS_KEPT: usize = 48;

/// Where the arrow and the middle of a balloon for each of `parts` go (the
/// places where the part can be pointed at, and its number in `room.ink`).
///
/// The leaders do not cross each other or run through a balloon wherever
/// that can be had, then keep off what is drawn, then are short. Both ends
/// are chosen together: first the best for each part by itself, then each
/// again among the others for as long as that helps, and last by moving one
/// balloon out of the way at a time and settling the others anew.
pub fn place_balloons(parts: &[(&[DVec2], u32)], room: &BalloonRoom) -> Vec<(DVec2, DVec2)> {
    use crate::par::prelude::*;
    if parts.is_empty() {
        return Vec::new();
    }
    let radius = room.radius;
    let pitch = radius * 2.6;
    let grow = pitch * (4.0 + (parts.len() as f64).sqrt());
    let [lo, hi] = room.sheet.unwrap_or([room.drawn[0] - grow, room.drawn[1] + grow]);
    // A grid shared by all, so that they line up.
    let step = pitch * 0.5;
    let count = ((hi - lo) / step).floor().clamp(DVec2::ONE, DVec2::splat(200.0));
    let step = ((hi - lo) / count).max(DVec2::splat(step));
    let clear = DVec2::splat(radius * 1.15);
    let grid: Vec<DVec2> = (0..count.y as usize)
        .flat_map(|y| (0..count.x as usize).map(move |x| lo + DVec2::new(x as f64 + 0.5, y as f64 + 0.5) * step))
        .collect();
    let mut free: Vec<DVec2> = grid
        .iter()
        .copied()
        .filter(|p| {
            let (a, b) = (*p - clear, *p + clear);
            let meets = |[lo, hi]: &[DVec2; 2]| a.x < hi.x && b.x > lo.x && a.y < hi.y && b.y > lo.y;
            let within = |[lo, hi]: &[DVec2; 2]| a.cmpge(*lo).all() && b.cmple(*hi).all();
            !room.ink.covers(a, b)
                && !room.lines.covers(a, b)
                && !room.taken.iter().any(meets)
                && room.sheet.iter().all(within)
                && !room.frame.iter().any(|frame| meets(frame) && !within(frame))
                && room.fixed.iter().all(|(tip, middle)| {
                    middle.distance(*p) >= pitch * 0.95
                        && distance_to_segment(*p, *tip, leader_end(*tip, *middle, radius)) >= radius * 1.1
                })
        })
        .collect();
    // A sheet with no room at all: over the drawing then.
    if free.len() < parts.len() {
        free = grid;
    }

    let choices: Vec<Vec<Choice>> = parts
        .par_iter()
        .with_max_len(1)
        .map(|(points, own)| part_choices(points, *own, &free, room))
        .collect();
    let mut chosen: Vec<Choice> = Vec::with_capacity(parts.len());
    for ((points, _), choices) in parts.iter().zip(&choices) {
        let nowhere = points.first().copied().unwrap_or(lo);
        chosen.push(choices.first().copied().unwrap_or(Choice { tip: nowhere, middle: nowhere, cost: 0.0 }));
    }

    let n = parts.len();
    let among = |k: usize, c: &Choice, chosen: &[Choice]| {
        (0..n).filter(|&j| j != k).map(|j| conflict(c, &chosen[j], radius)).sum::<f64>()
    };
    // The best choice of part `k` with the others where they are.
    let settle = |k: usize, chosen: &mut [Choice]| {
        let mut best = chosen[k].cost + among(k, &chosen[k], chosen) - 1e-6;
        let mut found = None;
        for c in &choices[k] {
            // In the order of their cost.
            if c.cost >= best {
                break;
            }
            let mut cost = c.cost;
            for j in (0..n).filter(|&j| j != k) {
                cost += conflict(c, &chosen[j], radius);
                if cost >= best {
                    break;
                }
            }
            if cost < best {
                (best, found) = (cost, Some(*c));
            }
        }
        if let Some(found) = found {
            chosen[k] = found;
        }
        found.is_some()
    };
    for _ in 0..20 {
        let mut moved = false;
        for k in 0..n {
            moved |= settle(k, &mut chosen);
        }
        if !moved {
            break;
        }
    }
    let total = |chosen: &[Choice]| {
        (0..n).map(|k| chosen[k].cost + among(k, &chosen[k], chosen) * 0.5).sum::<f64>()
    };
    let mut now = total(&chosen);
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 33) as usize % below.max(1)
    };
    // As many tries as take a moment.
    for _ in 0..(16_000_000 / (n * n)).min(5000) {
        // One that stands badly, for the most part.
        let loss = |k: usize, chosen: &[Choice]| {
            chosen[k].cost + among(k, &chosen[k], chosen) - choices[k].first().map_or(0.0, |c| c.cost)
        };
        let k = (0..3).map(|_| random(n)).max_by(|&a, &b| loss(a, &chosen).total_cmp(&loss(b, &chosen))).unwrap_or(0);
        if choices[k].is_empty() || loss(k, &chosen) < 1e-6 {
            continue;
        }
        let mut tried = chosen.clone();
        // Squared, so that the good ones come up more.
        let pick = random(1000) as f64 / 1000.0;
        tried[k] = choices[k][(pick * pick * choices[k].len() as f64) as usize];
        // Those it is in the way of move first, then it settles itself.
        for _ in 0..3 {
            let mut moved = false;
            for j in (0..n).filter(|&j| j != k) {
                if conflict(&tried[j], &tried[k], radius) > 0.0 {
                    moved |= settle(j, &mut tried);
                }
            }
            moved |= settle(k, &mut tried);
            if !moved {
                break;
            }
        }
        let then = total(&tried);
        if then < now - 1e-6 {
            (chosen, now) = (tried, then);
        }
    }
    chosen.iter().map(|c| (c.tip, c.middle)).collect()
}

/// Where a leader meets its balloon: the side facing the arrow.
fn leader_end(tip: DVec2, middle: DVec2, radius: f64) -> DVec2 {
    middle + DVec2::X * if tip.x > middle.x { radius } else { -radius }
}

/// The best places among `free` to point at `points` from, best first.
fn part_choices(points: &[DVec2], own: u32, free: &[DVec2], room: &BalloonRoom) -> Vec<Choice> {
    let (radius, pitch) = (room.radius, room.radius * 2.6);
    // The points nearest to free room, apart from each other.
    let mut near: Vec<(f64, DVec2)> = points
        .iter()
        .map(|p| (free.iter().map(|q| p.distance_squared(*q)).fold(f64::INFINITY, f64::min), *p))
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut tips: Vec<DVec2> = Vec::new();
    for apart in [radius, 0.0] {
        for (_, p) in &near {
            if tips.len() < TIPS_KEPT && !tips.contains(p) && tips.iter().all(|q| p.distance(*q) >= apart) {
                tips.push(*p);
            }
        }
    }
    let price = |tip: DVec2, middle: DVec2, limit: f64| {
        let end = leader_end(tip, middle, radius);
        let mut cost = tip.distance(end);
        // The leader would run along the balloon itself, or have no length.
        if (tip.x - middle.x).abs() < radius * 1.5 {
            cost += pitch * 1.5;
        }
        if tip.distance(middle) < radius * 2.2 {
            cost += pitch * 100.0;
        }
        if cost >= limit {
            return cost;
        }
        let (on_own, on_other, entries) = room.ink.way_over(tip, end, own);
        cost += on_own * 0.5 + on_other * 4.0 + f64::from(entries) * pitch;
        let (_, on_line, crossed) = room.lines.way_over(tip, end, NOTHING);
        cost += on_line * 2.0 + f64::from(crossed) * pitch * 2.0;
        let out = |[lo, hi]: &[DVec2; 2]| tip.cmpge(*lo).all() && tip.cmple(*hi).all() && !(end.cmpge(*lo).all() && end.cmple(*hi).all());
        if room.frame.iter().any(out) {
            cost += pitch * 1.5;
        }
        let through = |[lo, hi]: &[DVec2; 2]| clipped(tip, end, *lo, *hi).is_some();
        cost += pitch * 20.0 * room.taken.iter().filter(|area| through(area)).count() as f64;
        let mine = Choice { tip, middle, cost: 0.0 };
        cost + room.fixed.iter().map(|&(tip, middle)| conflict(&mine, &Choice { tip, middle, cost: 0.0 }, radius)).sum::<f64>()
    };
    // A leader costs its length at least: from the place with the shortest one
    // on, until no more of them can be among the best.
    let mut places: Vec<(f64, DVec2)> = free
        .iter()
        .map(|&middle| {
            let lengths = tips.iter().map(|&tip| tip.distance(leader_end(tip, middle, radius)));
            (lengths.fold(f64::INFINITY, f64::min), middle)
        })
        .collect();
    places.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The best two arrow places for each balloon place, and the best of those.
    let mut found: Vec<[Choice; 2]> = Vec::new();
    for some in places.chunks(PLACES_KEPT) {
        let full = found.len() == PLACES_KEPT;
        if full && some[0].0 > found[PLACES_KEPT - 1][0].cost {
            break;
        }
        for &(_, middle) in some {
            let none = Choice { tip: middle, middle, cost: f64::INFINITY };
            let mut best = [none; 2];
            for &tip in &tips {
                let cost = price(tip, middle, best[1].cost);
                if cost < best[0].cost {
                    best = [Choice { tip, middle, cost }, best[0]];
                } else if cost < best[1].cost {
                    best[1] = Choice { tip, middle, cost };
                }
            }
            found.push(best);
        }
        found.sort_by(|a, b| a[0].cost.total_cmp(&b[0].cost));
        found.truncate(PLACES_KEPT);
    }
    let mut found: Vec<Choice> = found.into_iter().flatten().filter(|c| c.cost.is_finite()).collect();
    found.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    found
}

/// What two balloons cost each other: standing on each other, leaders that
/// cross or run through the other balloon, arrows on one spot.
fn conflict(one: &Choice, other: &Choice, radius: f64) -> f64 {
    let pitch = radius * 2.6;
    let (a, p, b, q) = (one.tip, one.middle, other.tip, other.middle);
    let mut cost = 0.0;
    if p.distance_squared(q) < (pitch * 0.95).powi(2) {
        cost += pitch * 200.0;
    }
    let (end, far) = (leader_end(a, p, radius), leader_end(b, q, radius));
    // Leaders whose boxes, a balloon wider, stay apart have nothing between them.
    let reach = DVec2::splat(radius * 1.2);
    let (lo, hi) = (a.min(p) - reach, a.max(p) + reach);
    if lo.cmpgt(b.max(q)).any() || hi.cmplt(b.min(q)).any() {
        return cost;
    }
    if segments_cross(a, end, b, far) {
        cost += pitch * 40.0;
    }
    if distance_to_segment(q, a, end) < radius * 1.15 || distance_to_segment(p, b, far) < radius * 1.15 {
        cost += pitch * 40.0;
    }
    let apart = a.distance(b);
    if apart < radius {
        cost += pitch * 2.0 * (1.0 - apart / radius);
    }
    cost
}

fn segments_cross(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
    let side = |a: DVec2, b: DVec2, p: DVec2| (b - a).perp_dot(p - a);
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

fn distance_to_segment(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let along = b - a;
    let t = (p - a).dot(along) / along.length_squared().max(1e-18);
    p.distance(a + along * t.clamp(0.0, 1.0))
}

#[cfg(test)]
#[path = "parts_tests.rs"]
mod tests;
