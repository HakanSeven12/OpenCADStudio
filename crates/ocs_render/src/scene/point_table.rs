//! The plain points of a drawing, as rows of a table instead of a wire each.
//!
//! A POINT is a position, a style shared with its neighbours and the drawing's
//! one glyph (`PDMODE`, `PDSIZE`). As a wire of the resident set it cost about
//! a kilobyte with its memo entry, its layout entry and its GPU copy; as a row
//! it costs 40 bytes and its entry in the handle index (#4429).
//!
//! A row holds the position in full precision and the number of its style. A
//! style is the wire of such a point without its geometry, so whatever a wire
//! says of a point beyond its shape is read from the same field as before. The
//! shape comes from [`plain_point_wire`], which the entity tessellation uses
//! too: [`PointTable::wire`] gives the wire the resident set would have held.
//! Readers that want wires (pick, snap, plot) build the ones they need from
//! the rows and drop them again.
//!
//! The glyph is kept once for the table and a relative size stays relative:
//! each view resolves it against its own height.
//!
//! What a table cannot say stays a wire: a point with a thickness, a tilted
//! normal or a turned glyph, one on a linetype drawn with shapes, and every
//! point inside a block definition.

use std::hash::{Hash, Hasher};
use std::sync::{Arc, OnceLock};

use document::entities::EntityCommon;
use document::types::{Color, Handle, LineWeight, Transparency};
use document::EntityType;
use rustc_hash::FxHashMap;

use crate::display::wire_model::WireName;
use crate::entities::point::PointGlyph;
use crate::scene::convert::tess::set_wire_aabb;
use crate::scene::convert::tessellate::plain_point_wire;
use crate::scene::model::wire_model::WireModel;
use crate::scene::pick::interaction_index::InteractionCandidates;
use crate::scene::pick::point_query::PointArea;
use crate::scene::slot_table::SlotTable;
use crate::scene::Scene;

/// Rows of one chunk. A chunk is copied when a row of it changes while
/// another reader holds it, culled by its box, and uploaded as one buffer.
pub const CHUNK_ROWS: usize = 4096;
/// Rows under one box of a chunk's index.
const LEAF_ROWS: usize = 64;

/// An XY box `[min_x, min_y, max_x, max_y]`.
pub type Rect = [f64; 4];
const EMPTY_RECT: Rect = [
    f64::INFINITY,
    f64::INFINITY,
    f64::NEG_INFINITY,
    f64::NEG_INFINITY,
];

#[inline]
fn grow(rect: &mut Rect, x: f64, y: f64) {
    rect[0] = rect[0].min(x);
    rect[1] = rect[1].min(y);
    rect[2] = rect[2].max(x);
    rect[3] = rect[3].max(y);
}

#[inline]
fn overlaps(a: &Rect, b: &Rect) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

#[inline]
fn holds(rect: &Rect, x: f64, y: f64) -> bool {
    x >= rect[0] && x <= rect[2] && y >= rect[1] && y <= rect[3]
}

/// One point. A row whose handle is null is vacant: its point was erased or
/// hidden, and the next new point takes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointRow {
    pub handle: Handle,
    pub location: [f64; 3],
    pub style: u32,
}

impl PointRow {
    const VACANT: Self = Self {
        handle: Handle::NULL,
        location: [0.0; 3],
        style: 0,
    };

    #[inline]
    pub fn is_live(&self) -> bool {
        !self.handle.is_null()
    }
}

/// What an entity's own fields contribute to the look of its point. Points
/// with the same source draw alike, but for a fade of single objects.
#[derive(Clone, Debug, PartialEq)]
pub struct PointSource {
    layer: String,
    color: Color,
    color_book: Option<Handle>,
    line_weight: LineWeight,
    linetype: String,
    linetype_scale: f64,
    transparency: Transparency,
    reference_only: bool,
}

impl PointSource {
    pub fn of(common: &EntityCommon, reference_only: bool) -> Self {
        Self {
            layer: common.layer.clone(),
            color: common.color,
            color_book: common.color_book_handle,
            line_weight: common.line_weight,
            linetype: common.linetype.clone(),
            linetype_scale: common.linetype_scale,
            transparency: common.transparency,
            reference_only,
        }
    }

    /// Whether [`Self::of`] would give this source, without building it.
    #[inline]
    pub fn matches(&self, common: &EntityCommon, reference_only: bool) -> bool {
        self.color == common.color
            && self.reference_only == reference_only
            && self.line_weight == common.line_weight
            && self.transparency == common.transparency
            && self.color_book == common.color_book_handle
            && self.linetype_scale.to_bits() == common.linetype_scale.to_bits()
            && self.layer == common.layer
            && self.linetype == common.linetype
    }

    /// A hash of the fields that tell most sources apart; equality decides.
    fn hash_value(&self) -> u64 {
        let mut hasher = rustc_hash::FxHasher::default();
        self.layer.hash(&mut hasher);
        match self.color {
            Color::Index(index) => (1u8, u32::from(index)).hash(&mut hasher),
            Color::Rgb { r, g, b } => {
                (2u8, u32::from_be_bytes([0, r, g, b])).hash(&mut hasher);
            }
            _ => 0u8.hash(&mut hasher),
        }
        self.linetype.hash(&mut hasher);
        self.linetype_scale.to_bits().hash(&mut hasher);
        self.reference_only.hash(&mut hasher);
        hasher.finish()
    }
}

/// How the points of one source look.
#[derive(Clone, Debug)]
pub struct PointLook {
    /// The wire of such a point without its name, geometry and box.
    pub template: WireModel,
    /// The lineweight the glyph draws with. The dot keeps a wire's default
    /// one, so the template of a dot does not tell it.
    pub line_weight_px: f32,
    /// Always the dot, whatever `PDMODE` says: a definition point.
    pub dot: bool,
}

impl PointLook {
    /// The look of the point drawn as `wire`.
    pub fn of_wire(wire: &WireModel, line_weight_px: f32, dot: bool) -> Self {
        let mut template = wire.clone();
        template.name = WireName::default();
        template.point_marker = None;
        template.geom = Default::default();
        template.node_snap_from_dot = false;
        template.aabb = WireModel::UNBOUNDED_AABB;
        Self {
            template,
            line_weight_px,
            dot,
        }
    }

    fn same(&self, other: &Self) -> bool {
        let (a, b) = (&self.template, &other.template);
        let adapt = |wire: &WireModel| {
            wire.bg_adapt.as_deref().map(|adapt| {
                (
                    adapt.raw_color.map(f32::to_bits),
                    adapt.contrast_bg.map(|bg| bg.map(f32::to_bits)),
                    adapt.canvas_color,
                    adapt.preserve_color,
                )
            })
        };
        self.dot == other.dot
            && self.line_weight_px.to_bits() == other.line_weight_px.to_bits()
            && a.color.map(f32::to_bits) == b.color.map(f32::to_bits)
            && a.aci == b.aci
            && a.plot_visible == b.plot_visible
            && a.display_visible == b.display_visible
            && a.reference_only == b.reference_only
            && a.pattern_length().to_bits() == b.pattern_length().to_bits()
            && a.effective_layer_str() == b.effective_layer_str()
            && adapt(a) == adapt(b)
    }
}

impl PointStyle {
    /// The layer the points of this style are on.
    pub fn layer(&self) -> &str {
        &self.source.layer
    }
}

/// A look and the points that have it.
#[derive(Clone, Debug)]
pub struct PointStyle {
    pub look: PointLook,
    source: PointSource,
    /// Set when single objects of the source are recoloured (faded outside a
    /// reference edit, counted, revealed): the colour they were given.
    recolored: Option<[u32; 4]>,
    rows: u32,
}

/// The rows of a chunk in an order that keeps neighbours together, with a box
/// for every [`LEAF_ROWS`] of them.
#[derive(Debug)]
struct ChunkIndex {
    order: Box<[u16]>,
    boxes: Box<[Rect]>,
}

impl ChunkIndex {
    fn build(rows: &[PointRow]) -> Self {
        let mut order: Vec<u16> = (0..rows.len())
            .filter(|&row| rows[row].is_live())
            .map(|row| row as u16)
            .collect();
        let at = |row: &u16| rows[*row as usize].location;
        order.sort_unstable_by(|a, b| at(a)[0].total_cmp(&at(b)[0]));
        // Strips along X, each sorted along Y: the leaves come out about
        // square.
        let leaves = order.len().div_ceil(LEAF_ROWS).max(1);
        let strip = (leaves as f64).sqrt().ceil() as usize * LEAF_ROWS;
        for strip in order.chunks_mut(strip) {
            strip.sort_unstable_by(|a, b| at(a)[1].total_cmp(&at(b)[1]));
        }
        let boxes = order
            .chunks(LEAF_ROWS)
            .map(|leaf| {
                let mut rect = EMPTY_RECT;
                for row in leaf {
                    let [x, y, _] = at(row);
                    grow(&mut rect, x, y);
                }
                rect
            })
            .collect();
        Self {
            order: order.into_boxed_slice(),
            boxes,
        }
    }
}

/// Up to [`CHUNK_ROWS`] rows and the box of their positions.
#[derive(Debug)]
pub struct PointChunk {
    rows: Vec<PointRow>,
    bounds: Rect,
    z: [f64; 2],
    /// Built by the first query: a drawing that is only looked at has none.
    index: OnceLock<ChunkIndex>,
}

impl Clone for PointChunk {
    /// A chunk is copied to be changed, so the copy starts without an index.
    fn clone(&self) -> Self {
        Self {
            rows: self.rows.clone(),
            bounds: self.bounds,
            z: self.z,
            index: OnceLock::new(),
        }
    }
}

impl PointChunk {
    fn new(rows: Vec<PointRow>) -> Self {
        let mut chunk = Self {
            rows,
            bounds: EMPTY_RECT,
            z: [f64::INFINITY, f64::NEG_INFINITY],
            index: OnceLock::new(),
        };
        chunk.measure();
        chunk
    }

    /// Brings the box up to date and drops the index, after a change of rows.
    fn measure(&mut self) {
        self.bounds = EMPTY_RECT;
        self.z = [f64::INFINITY, f64::NEG_INFINITY];
        for row in self.rows.iter().filter(|row| row.is_live()) {
            grow(&mut self.bounds, row.location[0], row.location[1]);
            self.z = [
                self.z[0].min(row.location[2]),
                self.z[1].max(row.location[2]),
            ];
        }
        self.index = OnceLock::new();
    }

    /// All rows, the vacant ones included.
    pub fn rows(&self) -> &[PointRow] {
        &self.rows
    }

    pub fn live(&self) -> impl Iterator<Item = &PointRow> + '_ {
        self.rows.iter().filter(|row| row.is_live())
    }

    /// The XY box of the positions, without the reach of the glyph; empty
    /// (`min > max`) when no row is live.
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// The lowest and the highest Z of the positions.
    pub fn z_range(&self) -> [f64; 2] {
        self.z
    }

    fn for_each_in<'a>(&'a self, rect: &Rect, visit: &mut dyn FnMut(&'a PointRow)) {
        if !overlaps(&self.bounds, rect) {
            return;
        }
        let index = self.index.get_or_init(|| ChunkIndex::build(&self.rows));
        for (leaf, bounds) in index.order.chunks(LEAF_ROWS).zip(&index.boxes) {
            if !overlaps(bounds, rect) {
                continue;
            }
            for &row in leaf {
                let row = &self.rows[row as usize];
                if holds(rect, row.location[0], row.location[1]) {
                    visit(row);
                }
            }
        }
    }

    fn heap_bytes(&self) -> usize {
        self.rows.capacity() * size_of::<PointRow>()
            + self.index.get().map_or(0, |index| {
                index.order.len() * size_of::<u16>() + index.boxes.len() * size_of::<Rect>()
            })
    }
}

/// The plain points of one resident set. Clones share their chunks, and a
/// change copies the chunks it touches and no other.
#[derive(Clone, Debug, Default)]
pub struct PointTable {
    chunks: Vec<Arc<PointChunk>>,
    styles: Arc<Vec<PointStyle>>,
    slots: Arc<SlotTable<Handle, u32>>,
    vacant: Vec<u32>,
    glyph: PointGlyph,
    /// Changes when a style is changed in place: the rows that name it stand,
    /// their colours do not.
    styles_gen: u64,
    /// Names what the table holds; 0 for one that never held a point.
    content_gen: u64,
}

/// A point to put in a table: its position and its style there.
pub type PointEntry = ([f64; 3], u32);

fn next_gen() -> u64 {
    static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl PointTable {
    /// The table of `rows`, whose styles index `styles`.
    pub fn build(glyph: PointGlyph, styles: PointStyles, rows: Vec<Vec<PointRow>>) -> Self {
        use crate::par::prelude::*;
        let count: usize = rows.iter().map(Vec::len).sum();
        if count == 0 {
            return Self {
                glyph,
                ..Self::default()
            };
        }
        // Even chunks, whatever the runs the rows arrive in.
        let mut packed: Vec<Vec<PointRow>> = Vec::with_capacity(count.div_ceil(CHUNK_ROWS));
        let mut chunk = Vec::with_capacity(count.min(CHUNK_ROWS));
        for run in rows {
            let mut run = run.as_slice();
            while !run.is_empty() {
                if chunk.len() == CHUNK_ROWS {
                    packed.push(std::mem::take(&mut chunk));
                    let left = count - packed.len() * CHUNK_ROWS;
                    chunk.reserve_exact(left.min(CHUNK_ROWS));
                }
                let (head, tail) = run.split_at(run.len().min(CHUNK_ROWS - chunk.len()));
                chunk.extend_from_slice(head);
                run = tail;
            }
        }
        packed.push(chunk);
        let mut styles = styles.styles;
        let mut slots = SlotTable::with_capacity(count);
        for (chunk, rows) in packed.iter().enumerate() {
            for (at, row) in rows.iter().enumerate() {
                slots.insert(row.handle, (chunk * CHUNK_ROWS + at) as u32);
                styles[row.style as usize].rows += 1;
            }
        }
        Self {
            chunks: packed
                .into_par_iter()
                .map(|rows| Arc::new(PointChunk::new(rows)))
                .collect(),
            styles: Arc::new(styles),
            slots: Arc::new(slots),
            vacant: Vec::new(),
            glyph,
            styles_gen: next_gen(),
            content_gen: next_gen(),
        }
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn contains(&self, handle: &Handle) -> bool {
        self.slots.contains_key(handle)
    }

    pub fn chunks(&self) -> &[Arc<PointChunk>] {
        &self.chunks
    }

    pub fn styles(&self) -> &[PointStyle] {
        &self.styles
    }

    /// See the field of this name.
    pub fn styles_gen(&self) -> u64 {
        self.styles_gen
    }

    /// Names what the table draws: equal only for the same content.
    pub fn content_gen(&self) -> u64 {
        self.content_gen
    }

    pub fn glyph(&self) -> PointGlyph {
        self.glyph
    }

    /// The drawing's `PDMODE` or `PDSIZE` changed: no row does.
    pub fn set_glyph(&mut self, glyph: PointGlyph) {
        if self.glyph != glyph {
            self.glyph = glyph;
            self.content_gen = next_gen();
        }
    }

    pub fn row(&self, handle: &Handle) -> Option<&PointRow> {
        let slot = *self.slots.get(handle)? as usize;
        self.chunks
            .get(slot / CHUNK_ROWS)?
            .rows
            .get(slot % CHUNK_ROWS)
    }

    pub fn rows(&self) -> impl Iterator<Item = &PointRow> + '_ {
        self.chunks.iter().flat_map(|chunk| chunk.live())
    }

    /// Calls `visit` for every row whose position lies in `rect`.
    pub fn for_each_in<'a>(&'a self, rect: &Rect, mut visit: impl FnMut(&'a PointRow)) {
        for chunk in &self.chunks {
            chunk.for_each_in(rect, &mut visit);
        }
    }

    /// The box of all positions, without the reach of the glyph.
    pub fn bounds(&self) -> Option<Rect> {
        let mut out = EMPTY_RECT;
        for chunk in &self.chunks {
            let rect = chunk.bounds;
            if rect[0] <= rect[2] {
                grow(&mut out, rect[0], rect[1]);
                grow(&mut out, rect[2], rect[3]);
            }
        }
        (out[0] <= out[2]).then_some(out)
    }

    /// The wire of a row: what the resident set would hold for the point.
    pub fn wire(&self, row: &PointRow) -> WireModel {
        point_wire(
            &self.styles[row.style as usize].look,
            self.glyph,
            row.handle,
            row.location,
        )
    }

    /// The wires of all rows, for a reader that walks a whole drawing once.
    pub fn wires(&self) -> Vec<WireModel> {
        use crate::par::prelude::*;
        self.chunks
            .par_iter()
            .flat_map_iter(|chunk| chunk.live().map(|row| self.wire(row)))
            .collect()
    }

    /// The wires of the rows whose glyph may meet `rect`, for a reader that
    /// asks about one place. `reach` is how far a glyph goes from its point
    /// ([`Self::reach`]).
    pub fn wires_in(&self, rect: &Rect, reach: f64) -> Vec<WireModel> {
        let rect = [
            rect[0] - reach,
            rect[1] - reach,
            rect[2] + reach,
            rect[3] + reach,
        ];
        let mut out = Vec::new();
        self.for_each_in(&rect, |row| out.push(self.wire(row)));
        out
    }

    /// The box around its point that a glyph fills in the resident geometry,
    /// where a relative size has a fixed world size: for the dot when `dot`.
    fn glyph_box(&self, dot: bool) -> [glam::DVec3; 2] {
        let shape = plain_point_wire([0.0; 3], dot, self.glyph, 1.0, None);
        let mut span = [glam::DVec3::ZERO; 2];
        for &point in shape.points.iter() {
            let point = glam::DVec3::from_array(point.map(f64::from));
            if point.is_finite() {
                span = [span[0].min(point), span[1].max(point)];
            }
        }
        span
    }

    /// How far a glyph goes from its point along X or Y, in world units, in a
    /// view that shows `view_height` of them. Only a relative size asks for
    /// the view.
    pub fn reach(&self, view_height: f64) -> f64 {
        let shape = plain_point_wire([0.0; 3], false, self.glyph, 1.0, None);
        let scale = shape.point_marker.as_deref().map_or(1.0, |marker| {
            f64::from(marker.viewport_percent.max(0.0)) * 0.01 * view_height
        });
        (self.far(false) * scale).max(self.far(true))
    }

    /// How far a glyph of a relative size goes from its point on a screen
    /// `height` pixels high, whichever way the view is turned; 0 for a size in
    /// world units.
    pub fn reach_px(&self, height: f32, perspective: bool) -> f64 {
        if !self.glyph_is_relative() {
            return 0.0;
        }
        // Seen from the side an arm is shorter, seen turned a corner is as far
        // as it is from the point. In perspective the near half of a glyph
        // that leans to the eye is drawn larger.
        let near = if perspective { 1.5 } else { 1.0 };
        self.reach(f64::from(height)) * std::f64::consts::SQRT_2 * near
    }

    /// Whether each view gives the glyph a size of its own.
    pub fn glyph_is_relative(&self) -> bool {
        self.glyph.size <= 0.0 && self.glyph.mode != 0
    }

    /// Whether anything is drawn of every point: `PDMODE` 1 draws nothing.
    pub fn draws_glyphs(&self) -> bool {
        !plain_point_wire([0.0; 3], false, self.glyph, 1.0, None)
            .points
            .is_empty()
    }

    /// [`Self::reach`] of the resident geometry itself, which a relative size
    /// has not scaled yet.
    pub fn stored_reach(&self) -> f64 {
        self.far(false).max(self.far(true))
    }

    fn far(&self, dot: bool) -> f64 {
        let [lo, hi] = self.glyph_box(dot);
        lo.abs().max(hi.abs()).max_element()
    }

    /// The widest line a glyph draws with, in pixels.
    pub fn max_line_weight_px(&self) -> f32 {
        self.styles
            .iter()
            .filter(|style| style.rows > 0)
            .map(|style| {
                style
                    .look
                    .line_weight_px
                    .max(style.look.template.line_weight_px)
            })
            .fold(0.0, f32::max)
    }

    /// Calls `visit` with the box each point fills, the one its wire has.
    pub fn for_each_box(&self, mut visit: impl FnMut(glam::DVec3, glam::DVec3)) {
        if self.is_empty() {
            return;
        }
        let (glyph, dot) = (self.glyph_box(false), self.glyph_box(true));
        for row in self.rows() {
            let [lo, hi] = if self.styles[row.style as usize].look.dot {
                dot
            } else {
                glyph
            };
            let at = glam::DVec3::from_array(row.location);
            visit(at + lo, at + hi);
        }
    }

    /// This table without the rows `hidden` says are hidden. A chunk without
    /// any of them is shared, and one with nothing left takes no room.
    pub fn without(&self, hidden: impl Fn(&PointRow) -> bool + Sync) -> Self {
        use crate::par::prelude::*;
        if self.is_empty() {
            return self.clone();
        }
        // `None`: the chunk stays as it is.
        let kept: Vec<Option<PointChunk>> = self
            .chunks
            .par_iter()
            .map(|chunk| {
                if !chunk.live().any(&hidden) {
                    return None;
                }
                if chunk.live().all(&hidden) {
                    return Some(PointChunk::new(Vec::new()));
                }
                let rows = chunk
                    .rows
                    .iter()
                    .map(|row| {
                        if row.is_live() && !hidden(row) {
                            *row
                        } else {
                            PointRow::VACANT
                        }
                    })
                    .collect();
                Some(PointChunk::new(rows))
            })
            .collect();
        if kept.iter().all(Option::is_none) {
            return self.clone();
        }
        let chunks: Vec<Arc<PointChunk>> = kept
            .into_iter()
            .zip(&self.chunks)
            .map(|(kept, chunk)| kept.map_or_else(|| Arc::clone(chunk), Arc::new))
            .collect();
        let count = chunks.iter().map(|chunk| chunk.live().count()).sum();
        let mut slots = SlotTable::with_capacity(count);
        let mut styles = (*self.styles).clone();
        styles.iter_mut().for_each(|style| style.rows = 0);
        for (chunk, entry) in chunks.iter().enumerate() {
            for (at, row) in entry
                .rows
                .iter()
                .enumerate()
                .filter(|(_, row)| row.is_live())
            {
                slots.insert(row.handle, (chunk * CHUNK_ROWS + at) as u32);
                styles[row.style as usize].rows += 1;
            }
        }
        Self {
            chunks,
            styles: Arc::new(styles),
            slots: Arc::new(slots),
            // Such a table is drawn and asked, never changed: its free rows
            // need not be known.
            vacant: Vec::new(),
            glyph: self.glyph,
            styles_gen: self.styles_gen,
            content_gen: next_gen(),
        }
    }

    /// The same points with every style's wire put through `change`, for a
    /// view that draws in colours of its own. The chunks are shared.
    pub fn restyled(&self, change: impl Fn(&mut WireModel)) -> Self {
        let mut out = self.clone();
        for style in Arc::make_mut(&mut out.styles) {
            change(&mut style.look.template);
        }
        out.styles_gen = next_gen();
        out.content_gen = out.styles_gen;
        out
    }

    /// Puts each entry at its handle's row, or empties that row for `None`.
    /// Rows that stay as they are leave their chunk alone.
    pub fn patch(&mut self, changes: Vec<(Handle, Option<PointEntry>)>) {
        if changes.is_empty() {
            return;
        }
        let mut touched: Vec<usize> = Vec::new();
        for (handle, entry) in changes {
            let slot = self.slots.get(&handle).copied();
            let row = entry.map_or(PointRow::VACANT, |(location, style)| PointRow {
                handle,
                location,
                style,
            });
            let slot = match (slot, entry.is_some()) {
                (None, false) => continue,
                (Some(slot), live) => {
                    let old =
                        self.chunks[slot as usize / CHUNK_ROWS].rows[slot as usize % CHUNK_ROWS];
                    if old == row {
                        continue;
                    }
                    if !live || old.style != row.style {
                        let styles = Arc::make_mut(&mut self.styles);
                        styles[old.style as usize].rows -= 1;
                        if live {
                            styles[row.style as usize].rows += 1;
                        }
                    }
                    if !live {
                        Arc::make_mut(&mut self.slots).remove(&handle);
                        self.vacant.push(slot);
                    }
                    slot
                }
                (None, true) => {
                    Arc::make_mut(&mut self.styles)[row.style as usize].rows += 1;
                    let slot = self.vacant.pop().unwrap_or_else(|| {
                        let full = self
                            .chunks
                            .last()
                            .is_none_or(|c| c.rows.len() == CHUNK_ROWS);
                        if full {
                            self.chunks.push(Arc::new(PointChunk::new(Vec::new())));
                        }
                        let last = self.chunks.len() - 1;
                        (last * CHUNK_ROWS + self.chunks[last].rows.len()) as u32
                    });
                    Arc::make_mut(&mut self.slots).insert(handle, slot);
                    slot
                }
            };
            let (chunk, at) = (slot as usize / CHUNK_ROWS, slot as usize % CHUNK_ROWS);
            let rows = &mut Arc::make_mut(&mut self.chunks[chunk]).rows;
            if at == rows.len() {
                rows.push(row);
            } else {
                rows[at] = row;
            }
            touched.push(chunk);
        }
        if !touched.is_empty() {
            self.content_gen = next_gen();
        }
        touched.sort_unstable();
        touched.dedup();
        for chunk in touched {
            Arc::make_mut(&mut self.chunks[chunk]).measure();
        }
    }

    /// Starts a change of the points `handles`: finds the styles they leave
    /// without a row, for [`Self::intern`] to use again.
    pub fn finder(&self, handles: impl Iterator<Item = Handle>) -> StyleFinder {
        let mut left: Vec<u32> = self.styles.iter().map(|style| style.rows).collect();
        for handle in handles {
            if let Some(row) = self.row(&handle) {
                left[row.style as usize] -= 1;
            }
        }
        let mut by_source: FxHashMap<u64, Vec<u32>> = FxHashMap::default();
        for (at, style) in self.styles.iter().enumerate() {
            by_source
                .entry(style.source.hash_value())
                .or_default()
                .push(at as u32);
        }
        StyleFinder {
            by_source,
            free: left.into_iter().map(|rows| rows == 0).collect(),
            next_free: 0,
        }
    }

    /// The number of the style with this source, recolouring and look. When
    /// there is none, a style that the running change leaves without a row
    /// becomes it, first of all one of the same source: a layer's new colour
    /// changes one style and no row.
    pub fn intern(
        &mut self,
        finder: &mut StyleFinder,
        source: &PointSource,
        recolored: Option<[u32; 4]>,
        look: PointLook,
    ) -> u32 {
        let hash = source.hash_value();
        let same = finder.by_source.entry(hash).or_default();
        let found = same.iter().copied().find(|&at| {
            let style = &self.styles[at as usize];
            style.recolored == recolored && style.source == *source && style.look.same(&look)
        });
        if let Some(at) = found {
            finder.free[at as usize] = false;
            return at;
        }
        let reused = same
            .iter()
            .copied()
            .find(|&at| finder.free[at as usize])
            .or_else(|| {
                while finder.next_free < finder.free.len() && !finder.free[finder.next_free] {
                    finder.next_free += 1;
                }
                (finder.next_free < finder.free.len()).then_some(finder.next_free as u32)
            });
        let styles = Arc::make_mut(&mut self.styles);
        let style = PointStyle {
            look,
            source: source.clone(),
            recolored,
            rows: reused.map_or(0, |at| styles[at as usize].rows),
        };
        match reused {
            Some(at) => {
                let old = styles[at as usize].source.hash_value();
                if let Some(others) = finder.by_source.get_mut(&old) {
                    others.retain(|&other| other != at);
                }
                finder.by_source.entry(hash).or_default().push(at);
                finder.free[at as usize] = false;
                styles[at as usize] = style;
                self.styles_gen = next_gen();
                self.content_gen = self.styles_gen;
                at
            }
            None => {
                let at = styles.len() as u32;
                styles.push(style);
                finder.by_source.entry(hash).or_default().push(at);
                finder.free.push(false);
                at
            }
        }
    }

    pub fn heap_bytes(&self) -> usize {
        self.chunks
            .iter()
            .map(|chunk| chunk.heap_bytes())
            .sum::<usize>()
            + self.chunks.capacity() * size_of::<Arc<PointChunk>>()
            + self.slots.heap_bytes()
            + self.styles.len() * size_of::<PointStyle>()
            + self.vacant.capacity() * size_of::<u32>()
    }

    /// Panics when a count, a slot or a box does not agree with the rows.
    #[cfg(test)]
    pub fn check(&self) {
        let mut rows = vec![0u32; self.styles.len()];
        let mut live = 0;
        for (chunk, entry) in self.chunks.iter().enumerate() {
            for (at, row) in entry.rows.iter().enumerate() {
                if row.is_live() {
                    live += 1;
                    rows[row.style as usize] += 1;
                    assert_eq!(
                        self.slots.get(&row.handle),
                        Some(&((chunk * CHUNK_ROWS + at) as u32))
                    );
                    assert!(holds(&entry.bounds, row.location[0], row.location[1]));
                }
            }
        }
        assert_eq!(live, self.slots.len());
        assert_eq!(
            rows,
            self.styles
                .iter()
                .map(|style| style.rows)
                .collect::<Vec<_>>()
        );
    }
}

/// The styles of a table while a change is made to it.
pub struct StyleFinder {
    by_source: FxHashMap<u64, Vec<u32>>,
    /// Per style, whether the change leaves it without a row and nothing has
    /// taken it yet.
    free: Vec<bool>,
    next_free: usize,
}

/// The styles of a table being built, found by source.
#[derive(Default)]
pub struct PointStyles {
    styles: Vec<PointStyle>,
    by_source: FxHashMap<u64, Vec<u32>>,
}

impl PointStyles {
    /// The style of this source and recolouring, made by `look` when new.
    pub fn intern(
        &mut self,
        source: &PointSource,
        recolored: Option<[u32; 4]>,
        look: impl FnOnce() -> PointLook,
    ) -> u32 {
        let same = self.by_source.entry(source.hash_value()).or_default();
        if let Some(&at) = same.iter().find(|&&at| {
            let style = &self.styles[at as usize];
            style.recolored == recolored && style.source == *source
        }) {
            return at;
        }
        let at = self.styles.len() as u32;
        same.push(at);
        self.styles.push(PointStyle {
            look: look(),
            source: source.clone(),
            recolored,
            rows: 0,
        });
        at
    }
}

/// The wire of the point `handle` at `location`, drawn in `look`.
pub fn point_wire(
    look: &PointLook,
    glyph: PointGlyph,
    handle: Handle,
    location: [f64; 3],
) -> WireModel {
    let shape = plain_point_wire(location, look.dot, glyph, look.line_weight_px, None);
    let mut wire = WireModel {
        name: WireName::from_handle(handle),
        point_marker: shape.point_marker,
        line_weight_px: shape.line_weight_px,
        node_snap_from_dot: shape.node_snap_from_dot,
        geom: shape.geom,
        ..look.template.clone()
    };
    set_wire_aabb(&mut wire, WireModel::UNBOUNDED_AABB);
    wire
}

/// What a resident set draws: its wires, and its plain points as a table.
///
/// The two come together so that no reader of the wires misses the points.
/// One that only knows wires asks for [`WireSet::all`].
#[derive(Clone, Debug, Default)]
pub struct WireSet {
    pub wires: Arc<Vec<WireModel>>,
    pub points: Arc<PointTable>,
}

impl WireSet {
    pub fn new(wires: Arc<Vec<WireModel>>, points: Arc<PointTable>) -> Self {
        Self { wires, points }
    }

    /// The objects as wires, the points last. Without points these are the
    /// set's own wires; with them it is a copy to walk once and drop.
    pub fn all(&self) -> Arc<Vec<WireModel>> {
        if self.points.is_empty() {
            return Arc::clone(&self.wires);
        }
        let points = self.points.wires();
        let mut all = Vec::with_capacity(self.wires.len() + points.len());
        all.extend(self.wires.iter().cloned());
        all.extend(points);
        Arc::new(all)
    }

    /// The wires of the object `handle`, its point included.
    pub fn wires_of(&self, handle: Handle) -> Vec<WireModel> {
        self.wires
            .iter()
            .filter(|wire| Scene::handle_from_wire_name(&wire.name) == Some(handle))
            .cloned()
            .chain(self.points.row(&handle).map(|row| self.points.wire(row)))
            .collect()
    }

    /// The handles of the objects, an object of several wires as often.
    pub fn handles(&self) -> impl Iterator<Item = Handle> + '_ {
        self.wires
            .iter()
            .filter_map(|wire| Scene::handle_from_wire_name(&wire.name))
            .chain(self.points.rows().map(|row| row.handle))
    }

    /// Every wire, and the wires of the points within `radius_px` of the
    /// cursor, for a hit test that needs no index.
    pub fn near(
        self,
        cursor: glam::DVec3,
        radius_px: f32,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) -> InteractionCandidates {
        let area = PointArea::around(cursor, radius_px, view_rot, eye, bounds);
        let points = area.map_or_else(Vec::new, |area| self.points.wires_near(&area, false));
        InteractionCandidates::all(self.wires).with_points(points)
    }

    /// How many wires [`Self::all`] gives.
    pub fn len(&self) -> usize {
        self.wires.len() + self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.wires.is_empty() && self.points.is_empty()
    }

    /// Whether both sets are the very same one, not merely equal.
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.wires, &other.wires) && Arc::ptr_eq(&self.points, &other.points)
    }
}

impl From<Arc<Vec<WireModel>>> for WireSet {
    fn from(wires: Arc<Vec<WireModel>>) -> Self {
        Self {
            wires,
            points: Default::default(),
        }
    }
}

impl From<Vec<WireModel>> for WireSet {
    fn from(wires: Vec<WireModel>) -> Self {
        Arc::new(wires).into()
    }
}

/// How a build or a patch turns the entities of one source into rows: the
/// source, how it looks, and what `None` means for it — it stays on wires.
struct KnownSource {
    source: PointSource,
    look: Option<PointLook>,
    /// Its style in the table, once a point of it was put there unfaded.
    style: Option<u32>,
}

/// Packs the plain points of one resident set.
pub(super) struct PointPacker<'a> {
    scene: &'a Scene,
    /// The set's own tessellation of one entity.
    tessellate: &'a dyn Fn(&EntityType) -> Vec<WireModel>,
    bg: [f32; 4],
    viewport: Option<Handle>,
    glyph: PointGlyph,
    /// Single objects are recoloured: every point is asked for its colour.
    fades: bool,
    known: Vec<KnownSource>,
    by_source: FxHashMap<u64, Vec<u32>>,
    last: usize,
}

impl<'a> PointPacker<'a> {
    pub(super) fn new(
        scene: &'a Scene,
        tessellate: &'a dyn Fn(&EntityType) -> Vec<WireModel>,
        bg: [f32; 4],
        viewport: Option<Handle>,
    ) -> Self {
        Self {
            scene,
            tessellate,
            bg,
            viewport,
            glyph: PointGlyph::of(&scene.session.document),
            fades: scene.fades_single_objects(),
            known: Vec::new(),
            by_source: FxHashMap::default(),
            last: 0,
        }
    }

    /// The point of an entity a row can hold, its look left open.
    pub(super) fn plain(entity: &EntityType) -> Option<&document::entities::Point> {
        match entity {
            EntityType::Point(point)
                if crate::entities::point::is_plain(point)
                    && !crate::scene::block_construction::is_construction(&point.common) =>
            {
                Some(point)
            }
            _ => None,
        }
    }

    /// The number of the entity's source among the known ones.
    fn source(&mut self, entity: &EntityType) -> usize {
        let common = entity.common();
        let reference_only = self
            .scene
            .session
            .visibility
            .reference_only
            .handles()
            .contains(&common.handle);
        if self
            .known
            .get(self.last)
            .is_some_and(|known| known.source.matches(common, reference_only))
        {
            return self.last;
        }
        let source = PointSource::of(common, reference_only);
        let same = self.by_source.entry(source.hash_value()).or_default();
        let found = same
            .iter()
            .copied()
            .find(|&at| self.known[at as usize].source == source);
        self.last = match found {
            Some(at) => at as usize,
            None => {
                let at = self.known.len();
                same.push(at as u32);
                let look = self.look(entity);
                self.known.push(KnownSource {
                    source,
                    look,
                    style: None,
                });
                at
            }
        };
        self.last
    }

    /// How the points of `entity`'s source look, or `None` when a row does not
    /// say all that is drawn of them.
    fn look(&self, entity: &EntityType) -> Option<PointLook> {
        let point = Self::plain(entity)?;
        let document = &self.scene.session.document;
        let linetype =
            crate::scene::view::render::linetype_name_for_viewport(document, entity, self.viewport);
        if crate::catalog::linetypes::resolve_complex_lt(document, linetype).is_some()
            || !crate::scene::convert::dgn_linestyle::symbol_blocks(document, linetype).is_empty()
        {
            return None;
        }
        let mut drawn = (self.tessellate)(entity);
        crate::scene::view::render::resolve_colors_for_bg(&mut drawn, self.bg);
        let [drawn] = drawn.as_slice() else {
            return None;
        };
        // A glyph drawn in dashes stays a wire: the point pass draws solid.
        if drawn.pattern_length() != 0.0 {
            return None;
        }
        let line_weight_px =
            crate::scene::view::render::render_style_for_viewport(document, entity, self.viewport)
                .3;
        let look = PointLook::of_wire(
            drawn,
            line_weight_px,
            crate::entities::point::always_dot(point),
        );
        #[cfg(debug_assertions)]
        {
            let at = [point.location.x, point.location.y, point.location.z];
            let row = point_wire(&look, self.glyph, point.common.handle, at);
            assert_eq!(
                format!("{row:?}"),
                format!("{drawn:?}"),
                "a row draws what its entity does"
            );
        }
        Some(look)
    }

    /// The colour `handle` is given in place of its look's own, if any.
    fn recolored(&self, look: &PointLook, handle: Handle) -> Option<[f32; 4]> {
        if !self.fades {
            return None;
        }
        let mut wire = vec![WireModel {
            name: WireName::from_handle(handle),
            ..look.template.clone()
        }];
        self.scene.apply_refedit_fade(&mut wire, self.bg);
        let color = wire[0].color;
        (color.map(f32::to_bits) != look.template.color.map(f32::to_bits)).then_some(color)
    }

    fn recolor(look: &PointLook, color: [f32; 4]) -> PointLook {
        let mut look = look.clone();
        look.template.color = color;
        look
    }

    /// The table of the plain points among `entities`.
    pub(super) fn build(mut self, entities: &[&EntityType]) -> PointTable {
        use crate::par::prelude::*;
        // Rows and sources side by side, each run naming its sources by
        // number; the few distinct ones are then looked at one by one.
        struct Run<'e> {
            rows: Vec<PointRow>,
            sources: Vec<(PointSource, &'e EntityType)>,
        }
        let reference_only = self.scene.session.visibility.reference_only.handles();
        let attached = &self.scene.session.visibility.attached_graphics;
        let runs: Vec<Run> = entities
            .par_chunks(CHUNK_ROWS)
            .map(|entities| {
                let mut run = Run {
                    rows: Vec::new(),
                    sources: Vec::new(),
                };
                let mut last = 0;
                let mut numbers: FxHashMap<u64, Vec<u32>> = FxHashMap::default();
                for &entity in entities {
                    let Some(point) = Self::plain(entity) else {
                        continue;
                    };
                    let common = &point.common;
                    // A plugin shows more with it than a row can say.
                    if attached.has(common.handle) {
                        continue;
                    }
                    let reference_only = reference_only.contains(&common.handle);
                    if !run
                        .sources
                        .get(last)
                        .is_some_and(|(source, _)| source.matches(common, reference_only))
                    {
                        let source = PointSource::of(common, reference_only);
                        let same = numbers.entry(source.hash_value()).or_default();
                        let found = same
                            .iter()
                            .copied()
                            .find(|&at| run.sources[at as usize].0 == source);
                        last = found.map_or(run.sources.len(), |at| at as usize);
                        if found.is_none() {
                            same.push(last as u32);
                            run.sources.push((source, entity));
                        }
                    }
                    run.rows.push(PointRow {
                        handle: common.handle,
                        location: [point.location.x, point.location.y, point.location.z],
                        style: last as u32,
                    });
                }
                run
            })
            .collect();
        let mut styles = PointStyles::default();
        let mut rows = Vec::with_capacity(runs.len());
        for mut run in runs {
            let known: Vec<usize> = run
                .sources
                .iter()
                .map(|(_, entity)| self.source(entity))
                .collect();
            run.rows.retain_mut(|row| {
                let at = known[row.style as usize];
                let Some(look) = &self.known[at].look else {
                    return false;
                };
                let source = &self.known[at].source;
                let recolored = self.recolored(look, row.handle);
                row.style = match (recolored, self.known[at].style) {
                    (Some(color), _) => {
                        styles.intern(source, Some(color.map(f32::to_bits)), || {
                            Self::recolor(look, color)
                        })
                    }
                    (None, Some(style)) => style,
                    (None, None) => {
                        let style = styles.intern(source, None, || look.clone());
                        self.known[at].style = Some(style);
                        style
                    }
                };
                true
            });
            rows.push(run.rows);
        }
        PointTable::build(self.glyph, styles, rows)
    }

    /// The row a changed entity gets in `table`, or `None` when it is no plain
    /// point and draws wires.
    pub(super) fn entry(
        &mut self,
        table: &mut PointTable,
        finder: &mut StyleFinder,
        entity: &EntityType,
    ) -> Option<PointEntry> {
        let point = Self::plain(entity)?;
        if self.scene.session.visibility.attached_graphics.has(point.common.handle) {
            return None;
        }
        let at = self.source(entity);
        let known = &self.known[at];
        let look = known.look.as_ref()?;
        let style = match (self.recolored(look, point.common.handle), known.style) {
            (Some(color), _) => table.intern(
                finder,
                &known.source,
                Some(color.map(f32::to_bits)),
                Self::recolor(look, color),
            ),
            (None, Some(style)) => style,
            (None, None) => {
                let style = table.intern(finder, &known.source, None, look.clone());
                self.known[at].style = Some(style);
                style
            }
        };
        Some((
            [point.location.x, point.location.y, point.location.z],
            style,
        ))
    }

    pub(super) fn glyph(&self) -> PointGlyph {
        self.glyph
    }
}

impl Scene {
    /// Whether [`Self::apply_refedit_fade`] may give objects of one style
    /// different colours.
    fn fades_single_objects(&self) -> bool {
        let visibility = &self.session.visibility;
        self.highlights.count_display.is_some()
            || visibility.block_visibility_reveal
            || !visibility.resolved_notes.is_empty()
            || !visibility.revealed.is_empty()
            || visibility.refedit_keep.is_some()
    }

    /// Whether the resident sets of `block` keep their plain points in a
    /// table: the model and the sheets do, a block open in the block editor
    /// does not.
    pub(super) fn packs_points_of(&self, block: Handle) -> bool {
        !block.is_null()
            && self.block_edit.block_edit_block != Some(block)
            && (block == self.model_space_block_handle()
                || self.session.layout_block_handles().contains(&block))
    }
}
