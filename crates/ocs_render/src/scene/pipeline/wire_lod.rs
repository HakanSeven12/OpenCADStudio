//! Levels of detail for the wire pass: a wire's segments thinned to half a
//! pixel at a zoom step, so that a view far from a drawing made of dense
//! curves draws the segments it can show instead of every one of them.
//!
//! The rule is the one the outline of a selected solid follows
//! (`outline_detail`): at the scale of a step (pixels a unit rounded up to a
//! power of two) a point is left out when the line without it moves by no
//! more than half a pixel. Nothing a wire covers is dropped: a run smaller
//! than the tolerance keeps one segment, from its first point to its
//! farthest, and every run keeps at least one segment.

use super::wire_gpu::{BlockGeometryRecords, BlockWireVertex, WireConst, WireInstance};
use iced::wgpu;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};

/// Whether views draw levels of detail (`OCS_WIRE_LOD`). On by default; `0`
/// (or off / false / no) draws every wire in full detail, as before.
#[cfg(not(target_arch = "wasm32"))]
pub fn enabled() -> bool {
    use std::sync::OnceLock;
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        !matches!(
            std::env::var("OCS_WIRE_LOD").ok().as_deref(),
            Some("0") | Some("off") | Some("false") | Some("no")
        )
    })
}
/// Levels are built on a worker thread, which this target has not.
#[cfg(target_arch = "wasm32")]
pub fn enabled() -> bool {
    false
}

/// A level is kept only when it draws at most this share of the segments it
/// stands for; past it, the full detail is drawn.
const KEEP_SHARE: f64 = 0.5;
/// Levels kept per arena.
pub(crate) const MAX_LEVELS: usize = 3;
/// A level drawn this recently is in use: it is not let go to make room.
pub(crate) const IN_USE_MS: u64 = 2_000;
/// A level no view has drawn for this long is let go.
pub(crate) const IDLE_MS: u64 = 30_000;
/// A step that found no room, or whose level the device could not hold, is
/// asked for again after this long.
const RETRY_MS: u64 = 10_000;

pub(crate) fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// How a wire's segments may be thinned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Thin {
    /// A continuous line: runs that meet are one line.
    Solid,
    /// A dashed line: only the points of one run are thinned, which keep
    /// their arc lengths, so the dashes stay where they are.
    Dashed,
}

/// How the segments of a wire drawn with `constants` may be thinned; `None`
/// for those drawn as they are: bands and tapers (their width follows each
/// point) and point markers (scaled by the view).
pub(crate) fn thin_kind(constants: &WireConst) -> Option<Thin> {
    let as_it_is = constants.world_half_width > 0.0
        || constants.is_tapered != 0.0
        || constants.marker_normal_scale[3] != 0.0;
    if as_it_is {
        None
    } else if constants.pattern_length > 1e-6 {
        Some(Thin::Dashed)
    } else {
        Some(Thin::Solid)
    }
}

/// A segment record of the wire pass.
pub(crate) trait Segment: Copy {
    /// The start, in full precision (high + low parts).
    fn a(&self) -> [f64; 3];
    /// The end, in full precision.
    fn b(&self) -> [f64; 3];
    /// The arc lengths of the two ends along the wire's dash pattern.
    fn dists(&self) -> [f32; 2];
    /// Whether `next` may continue this segment's line: same wire and run.
    fn same_line(&self, next: &Self) -> bool;
    /// The segment from this one's start to `last`'s end, with this one's
    /// other fields.
    fn spanning(&self, last: &Self) -> Self;
}

fn full(high: [f32; 3], low: [f32; 3]) -> [f64; 3] {
    std::array::from_fn(|axis| f64::from(high[axis]) + f64::from(low[axis]))
}

impl Segment for WireInstance {
    fn a(&self) -> [f64; 3] {
        full(self.pos_a, self.pos_a_low)
    }
    fn b(&self) -> [f64; 3] {
        full(self.pos_b, self.pos_b_low)
    }
    fn dists(&self) -> [f32; 2] {
        [self.distance_a, self.distance_b]
    }
    fn same_line(&self, next: &Self) -> bool {
        self.wire_id == next.wire_id && self.taper_ratio == next.taper_ratio
    }
    fn spanning(&self, last: &Self) -> Self {
        Self {
            pos_b: last.pos_b,
            pos_b_low: last.pos_b_low,
            distance_b: last.distance_b,
            ..*self
        }
    }
}

impl Segment for BlockWireVertex {
    fn a(&self) -> [f64; 3] {
        full(self.pos_a, self.pos_a_low)
    }
    fn b(&self) -> [f64; 3] {
        full(self.pos_b, self.pos_b_low)
    }
    fn dists(&self) -> [f32; 2] {
        self.distances
    }
    fn same_line(&self, next: &Self) -> bool {
        self.rank.to_bits() == next.rank.to_bits() && self.taper_ratio == next.taper_ratio
    }
    fn spanning(&self, last: &Self) -> Self {
        Self {
            pos_b: last.pos_b,
            pos_b_low: last.pos_b_low,
            distances: [self.distances[0], last.distances[1]],
            ..*self
        }
    }
}

/// The most points of a line Douglas-Peucker takes at once: a longer line
/// is thinned in pieces whose ends stay, which bounds the worst case.
const MAX_SPAN: usize = 1024;

/// `input` (the segments of one wire, or of one block definition, in the
/// order they were emitted) thinned to `tolerance`, appended to `out`.
///
/// Segments that follow one another on one line are joined: for a solid
/// wire when one ends where the next starts (within a thousandth of the
/// tolerance: an arc's last sample and the next vertex can differ in the
/// last bits), for a dashed one only along one run, at the same point and
/// arc length. Each line keeps the points that leave none of the others
/// farther than `tolerance`, in 3D, so the error holds in any parallel
/// view; the kept points keep their arc lengths. A line that lies within
/// `tolerance` of its first point keeps one segment, to its farthest point
/// (a dashed one is kept whole: the segment could fall in a gap). When
/// nothing can be left out, `input` comes back as it was.
pub(crate) fn thin_segments<S: Segment>(input: &[S], kind: Thin, tolerance: f64, out: &mut Vec<S>) {
    if !(tolerance > 0.0) || input.len() < 2 {
        out.extend_from_slice(input);
        return;
    }
    let start = out.len();
    let gap = (tolerance * 1e-3).powi(2);
    let joins = |s: &S, next: &S| {
        s.same_line(next)
            && match kind {
                Thin::Solid => distance_squared(s.b(), next.a()) <= gap,
                Thin::Dashed => s.b() == next.a() && s.dists()[1] == next.dists()[0],
            }
    };
    let mut scratch = Scratch::default();
    let mut from = 0;
    while from < input.len() {
        let mut to = from + 1;
        while to < input.len() && joins(&input[to - 1], &input[to]) {
            to += 1;
        }
        thin_line(&input[from..to], kind, tolerance, &mut scratch, out);
        from = to;
    }
    if out.len() - start >= input.len() {
        out.truncate(start);
        out.extend_from_slice(input);
    }
}

#[derive(Default)]
struct Scratch {
    points: Vec<[f64; 3]>,
    line: Vec<u32>,
    kept: Vec<u32>,
}

/// One line: `segments` follow one another.
fn thin_line<S: Segment>(
    segments: &[S],
    kind: Thin,
    tolerance: f64,
    scratch: &mut Scratch,
    out: &mut Vec<S>,
) {
    if segments.len() == 1 {
        out.push(segments[0]);
        return;
    }
    let points = &mut scratch.points;
    points.clear();
    points.extend(segments.iter().map(Segment::a));
    points.push(segments[segments.len() - 1].b());
    let last = points.len() - 1;
    let farthest_from = |points: &[[f64; 3]], from: usize| {
        (0..points.len())
            .max_by(|&a, &b| {
                distance_squared(points[a], points[from])
                    .total_cmp(&distance_squared(points[b], points[from]))
            })
            .unwrap_or(from)
    };
    let far = farthest_from(points, 0);
    if distance_squared(points[far], points[0]) <= tolerance * tolerance {
        match kind {
            // Under the tolerance: one segment, to the farthest point.
            Thin::Solid if far > 0 => out.push(segments[0].spanning(&segments[far - 1])),
            Thin::Solid => out.push(segments[0]),
            Thin::Dashed => out.extend_from_slice(segments),
        }
        return;
    }
    let kept = &mut scratch.kept;
    kept.clear();
    let closed = distance_squared(points[0], points[last]) <= (tolerance * 1e-3).powi(2);
    if closed {
        // Two halves, from the first point to the farthest and back, as
        // `outline_detail::simplified` thins a closed line.
        thin_span(points, 0, far, tolerance, &mut scratch.line, kept);
        kept.pop();
        thin_span(points, far, last, tolerance, &mut scratch.line, kept);
        if kind == Thin::Solid && kept.len() == 3 {
            // There and back along one segment: one draws it. A dashed line
            // keeps both, each with its own arc lengths: the dashes of the
            // way back are not those of the way there.
            kept.pop();
        }
    } else {
        thin_span(points, 0, last, tolerance, &mut scratch.line, kept);
    }
    for pair in kept.windows(2) {
        let (from, to) = (pair[0] as usize, pair[1] as usize);
        out.push(segments[from].spanning(&segments[to - 1]));
    }
}

/// The points to keep of `points[from..=to]`, appended to `kept`, in pieces
/// of at most [`MAX_SPAN`] points whose ends stay.
fn thin_span(
    points: &[[f64; 3]],
    from: usize,
    to: usize,
    tolerance: f64,
    line: &mut Vec<u32>,
    kept: &mut Vec<u32>,
) {
    let mut start = from;
    loop {
        let end = to.min(start + MAX_SPAN - 1);
        line.clear();
        line.extend(start as u32..=end as u32);
        if start > from {
            // The cut point is already kept.
            kept.pop();
        }
        crate::scene::outline_detail::thin(points, line, tolerance, kept);
        if end == to {
            break;
        }
        start = end;
    }
}

fn distance_squared(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|axis| (a[axis] - b[axis]).powi(2)).sum()
}

/// The step of a parallel view: its device pixels a unit rounded up to a
/// power of two (`outline_detail::step`); `None` for a perspective view,
/// where the scale changes with depth.
pub(crate) fn view_step(view_rot: glam::Mat4, clip: [u32; 2]) -> Option<i32> {
    if view_rot.row(3) != glam::Vec4::W {
        return None;
    }
    // A unit along any direction spans at most this many pixels across.
    let across = f64::from(view_rot.row(0).truncate().length()) * f64::from(clip[0]) * 0.5;
    let up = f64::from(view_rot.row(1).truncate().length()) * f64::from(clip[1]) * 0.5;
    crate::scene::outline_detail::step(across.max(up))
}

/// The world-unit tolerance of a level built for `step`: half a pixel at
/// the step's scale.
pub(crate) fn tolerance(step: i32) -> f64 {
    crate::scene::outline_detail::tolerance(step)
}

/// The level a view at `desired` draws among those `ready`: the coarsest
/// whose tolerance is no more than half a pixel at the view's scale (the
/// smallest step not below `desired`), or `None` for the full detail.
pub(crate) fn pick(ready: &[i32], desired: i32) -> Option<i32> {
    ready.iter().copied().filter(|&step| step >= desired).min()
}

// ── Levels kept and asked for ──────────────────────────────────────────────

/// Milliseconds since the first call: when levels were drawn and landed.
pub(crate) fn frame_clock() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis() as u64
}

/// How building a level ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Built,
    /// The level kept more than [`KEEP_SHARE`]: every finer step would too.
    TooMuch,
    /// The device could not hold it.
    Failed,
    /// Every kept level of the arena is in use.
    NoRoom,
    /// The job was let go before it ran (a device error, a dead arena).
    Dropped,
}

/// What an arena's levels are doing: the step being built, the steps not to
/// ask for (finer than one that kept too much) and the ones to ask for only
/// later (no room, a device error).
#[derive(Default, Debug)]
pub(crate) struct Book {
    building: Option<i32>,
    declined_from: Option<i32>,
    later: Vec<(i32, u64)>,
}

impl Book {
    /// Whether to build the level of `step` now.
    pub(crate) fn wants(&self, step: i32, now: u64) -> bool {
        self.building.is_none()
            && self.declined_from.is_none_or(|from| step < from)
            && !self
                .later
                .iter()
                .any(|&(later, until)| later == step && now < until)
    }

    pub(crate) fn start(&mut self, step: i32) {
        self.building = Some(step);
    }

    pub(crate) fn ended(&mut self, step: i32, outcome: Outcome, now: u64) {
        if self.building == Some(step) {
            self.building = None;
        }
        self.later
            .retain(|&(later, until)| later != step && now < until);
        match outcome {
            Outcome::Built | Outcome::Dropped => {}
            Outcome::TooMuch => {
                self.declined_from = Some(self.declined_from.map_or(step, |from| from.min(step)));
            }
            Outcome::Failed | Outcome::NoRoom => self.later.push((step, now + RETRY_MS)),
        }
    }
}

/// Where a new level of `step` goes among the levels kept, given as (step,
/// last drawn): `Ok(Some(i))` takes the place of level `i` (the same step,
/// or the least recently drawn of those not in use), `Ok(None)` is added,
/// `Err(())` finds no room: every kept level is in use.
pub(crate) fn place(kept: &[(i32, u64)], step: i32, now: u64) -> Result<Option<usize>, ()> {
    if let Some(same) = kept.iter().position(|&(kept, _)| kept == step) {
        return Ok(Some(same));
    }
    if kept.len() < MAX_LEVELS {
        return Ok(None);
    }
    kept.iter()
        .enumerate()
        .filter(|(_, &(_, drawn))| now.saturating_sub(drawn) >= IN_USE_MS)
        .min_by_key(|(_, &(_, drawn))| drawn)
        .map(|(index, _)| Some(index))
        .ok_or(())
}

/// Whether a level last drawn at `drawn` is let go: `idle` milliseconds
/// unused.
pub(crate) fn unused(drawn: u64, now: u64, idle: u64) -> bool {
    now.saturating_sub(drawn) >= idle
}

// ── Block arenas ───────────────────────────────────────────────────────────

/// One batch of a block arena as a level sees it: how many records it draws,
/// the records themselves when they may be thinned (in order, by
/// definition), and how. `thin` is `None` for records drawn as they are
/// (the edges of 3D meshes, tested against their faces; a batch some
/// placement of which turns or scales the definition; bands): those keep no
/// records here.
pub(crate) struct BlockLodBatch {
    pub(crate) parts: Vec<(Arc<BlockGeometryRecords>, std::ops::Range<usize>)>,
    pub(crate) segments: usize,
    pub(crate) thin: Option<Thin>,
}

/// What a block arena draws, kept to build its levels of detail, and the
/// levels built so far. A level draws the arena's placements and constants
/// with segments of its own.
pub struct BlockArenaLod {
    pub(crate) id: u64,
    batches: Vec<BlockLodBatch>,
    consts: wgpu::Buffer,
    segments: u64,
    state: Mutex<LevelState>,
}

/// A block arena's segments at one step: per batch, the vertex range it
/// draws in the level's buffer, or `None` to draw the arena's own.
pub struct BlockLevel {
    pub(crate) id: u64,
    pub(crate) step: i32,
    pub(crate) bind_group: Arc<wgpu::BindGroup>,
    pub(crate) ranges: Vec<Option<(u32, u32)>>,
    pub(crate) bytes: u64,
    drawn_at: AtomicU64,
    _buffer: wgpu::Buffer,
}

#[derive(Default)]
struct LevelState {
    ready: Vec<Arc<BlockLevel>>,
    book: Book,
}

impl LevelState {
    fn kept(&self) -> Vec<(i32, u64)> {
        self.ready
            .iter()
            .map(|level| (level.step, level.drawn_at.load(Ordering::Relaxed)))
            .collect()
    }
}

impl BlockArenaLod {
    /// `None` when its records to thin would not pay for a level.
    pub(crate) fn new(batches: Vec<BlockLodBatch>, consts: wgpu::Buffer) -> Option<Self> {
        let thinnable: u64 = batches
            .iter()
            .filter(|batch| batch.thin.is_some())
            .map(|batch| batch.segments as u64)
            .sum();
        (thinnable >= MIN_BLOCK_SEGMENTS).then(|| Self {
            id: next_id(),
            segments: batches.iter().map(|batch| batch.segments as u64).sum(),
            batches,
            consts,
            state: Mutex::new(LevelState::default()),
        })
    }

    /// The level a view at `desired` draws, if one is ready, stamped as
    /// drawn; levels no view has drawn for [`IDLE_MS`] go.
    pub(crate) fn chosen(&self, desired: i32) -> Option<Arc<BlockLevel>> {
        let mut state = self.state.lock().ok()?;
        let now = frame_clock();
        state
            .ready
            .retain(|level| !unused(level.drawn_at.load(Ordering::Relaxed), now, IDLE_MS));
        let steps: Vec<i32> = state.ready.iter().map(|level| level.step).collect();
        let step = pick(&steps, desired)?;
        let level = state.ready.iter().find(|level| level.step == step)?;
        level.drawn_at.store(now, Ordering::Relaxed);
        Some(Arc::clone(level))
    }

    /// Let go of the levels not drawn for `idle` milliseconds.
    pub(crate) fn shed(&self, idle: u64) {
        if let Ok(mut state) = self.state.lock() {
            let now = frame_clock();
            state
                .ready
                .retain(|level| !unused(level.drawn_at.load(Ordering::Relaxed), now, idle));
        }
    }

    /// Bytes of the levels kept.
    pub(crate) fn level_bytes(&self) -> u64 {
        self.state
            .lock()
            .map(|state| state.ready.iter().map(|level| level.bytes).sum())
            .unwrap_or(0)
    }

    fn landed(&self, step: i32, level: Result<BlockLevel, Outcome>) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let now = frame_clock();
        let outcome = match level {
            Ok(level) => match place(&state.kept(), step, now) {
                Ok(Some(index)) => {
                    state.ready[index] = Arc::new(level);
                    Outcome::Built
                }
                Ok(None) => {
                    state.ready.push(Arc::new(level));
                    Outcome::Built
                }
                Err(()) => Outcome::NoRoom,
            },
            Err(outcome) => outcome,
        };
        state.book.ended(step, outcome, now);
    }

    fn dropped(&self, step: i32) {
        if let Ok(mut state) = self.state.lock() {
            state.book.ended(step, Outcome::Dropped, frame_clock());
        }
    }

    fn stage(&self, step: i32) -> Option<(Vec<BlockWireVertex>, Vec<Option<(u32, u32)>>)> {
        stage_block_level(&self.batches, self.segments, step)
    }
}

/// The thinned records of every batch of `batches` (`segments` in all) at
/// `step`, and each batch's vertex range in them (`None` where nothing was
/// left out: the arena's own is drawn); `None` when the level would not draw
/// at most [`KEEP_SHARE`] of the segments.
pub(crate) fn stage_block_level(
    batches: &[BlockLodBatch],
    segments: u64,
    step: i32,
) -> Option<(Vec<BlockWireVertex>, Vec<Option<(u32, u32)>>)> {
    let tolerance = tolerance(step);
    let mut records: Vec<BlockWireVertex> = Vec::new();
    let mut ranges = Vec::with_capacity(batches.len());
    let mut drawn = 0u64;
    for batch in batches {
        let Some(kind) = batch.thin else {
            ranges.push(None);
            drawn += batch.segments as u64;
            continue;
        };
        let start = records.len();
        for (geometry, range) in &batch.parts {
            // Each definition apart: its records never join another's.
            thin_segments(
                &geometry.records[range.clone()],
                kind,
                tolerance,
                &mut records,
            );
        }
        let count = records.len() - start;
        if count < batch.segments {
            ranges.push(Some((start as u32 * 6, count as u32 * 6)));
            drawn += count as u64;
        } else {
            records.truncate(start);
            ranges.push(None);
            drawn += batch.segments as u64;
        }
    }
    (!records.is_empty() && (drawn as f64) <= KEEP_SHARE * segments as f64)
        .then_some((records, ranges))
}

/// [`BlockArenaLod`]s a frame draws and the level each draws at, for a
/// view's block batches.
#[derive(Default)]
pub struct BlockLodChoice {
    /// The arenas' lods, in the order the batches meet them.
    arenas: Vec<(u64, Weak<BlockArenaLod>)>,
    /// The batch list `arenas` was gathered from: held weakly, so that its
    /// address is not given to another list while it is compared.
    source: Weak<Vec<super::wire_gpu::BlockWireGpu>>,
    pub(crate) chosen: Vec<(u64, Arc<BlockLevel>)>,
}

impl BlockLodChoice {
    /// The level `batch` draws at and its vertex range in it.
    pub(crate) fn level_of(
        &self,
        batch: &super::wire_gpu::BlockWireGpu,
    ) -> Option<(&BlockLevel, (u32, u32))> {
        let id = batch.arena.lod.as_ref()?.id;
        let (_, level) = self.chosen.iter().find(|(arena, _)| *arena == id)?;
        let range = (*level.ranges.get(batch.lod_batch as usize)?)?;
        Some((level, range))
    }

    /// Choose, for the batches `blocks`, the levels a view at `desired`
    /// draws (`None`: full detail), and return a mark of the choice for the
    /// frame's signature.
    pub(crate) fn choose(
        &mut self,
        blocks: &Arc<Vec<super::wire_gpu::BlockWireGpu>>,
        desired: Option<i32>,
    ) -> u64 {
        if !std::ptr::eq(self.source.as_ptr(), Arc::as_ptr(blocks)) {
            self.source = Arc::downgrade(blocks);
            self.arenas.clear();
            for batch in blocks.iter() {
                if let Some(lod) = &batch.arena.lod {
                    if self.arenas.last().is_none_or(|(id, _)| *id != lod.id) {
                        self.arenas.push((lod.id, Arc::downgrade(lod)));
                    }
                }
            }
        }
        self.chosen.clear();
        let Some(desired) = desired else {
            return 0;
        };
        let mut mark = 0u64;
        for (id, lod) in &self.arenas {
            if let Some(level) = lod.upgrade().and_then(|lod| lod.chosen(desired)) {
                mark = mark.rotate_left(7) ^ level.id;
                self.chosen.push((*id, level));
            }
        }
        mark
    }

    /// Ask for the levels of `desired` the arenas lack.
    pub(crate) fn request(
        &self,
        pool: &LevelPool,
        desired: i32,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
    ) {
        let now = frame_clock();
        for (_, lod) in &self.arenas {
            let Some(lod) = lod.upgrade() else { continue };
            let wanted = lod
                .state
                .lock()
                .map(|mut state| {
                    let wanted = !state.ready.iter().any(|level| level.step == desired)
                        && state.book.wants(desired, now);
                    if wanted {
                        state.book.start(desired);
                    }
                    wanted
                })
                .unwrap_or(false);
            if wanted {
                pool.push(Job::Block {
                    lod: Arc::downgrade(&lod),
                    step: desired,
                    device: device.clone(),
                    queue: queue.clone(),
                    layout: layout.clone(),
                });
            }
        }
    }

    /// Let go of the levels of these arenas no view drew for `idle`
    /// milliseconds.
    pub(crate) fn shed(&self, idle: u64) {
        for (_, lod) in &self.arenas {
            if let Some(lod) = lod.upgrade() {
                lod.shed(idle);
            }
        }
    }
}

/// A block arena with fewer segments to thin is drawn in full: its level
/// would not pay for itself.
const MIN_BLOCK_SEGMENTS: u64 = 1 << 16;

fn build_block_level(
    lod: &BlockArenaLod,
    step: i32,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
) -> Result<BlockLevel, Outcome> {
    let started = std::time::Instant::now();
    let (records, ranges) = lod.stage(step).ok_or(Outcome::TooMuch)?;
    let thinned_ms = started.elapsed().as_secs_f64() * 1000.0;
    let (buffer, bind_group) =
        guarded(device, || {
            let buffer = super::gpu_upload::upload_buffer(
                device,
                queue,
                "block_wire.lod_segments",
                &records,
                wgpu::BufferUsages::STORAGE,
            );
            let bind_group =
                Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("block_wire.lod.bg"),
                    layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &lod.consts,
                                offset: 0,
                                size: std::num::NonZeroU64::new(
                                    std::mem::size_of::<WireConst>() as u64
                                ),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: buffer.as_entire_binding(),
                        },
                    ],
                }));
            (buffer, bind_group)
        })
        .ok_or(Outcome::Failed)?;
    let bytes = buffer.size();
    if crate::perf::enabled() {
        crate::perf_record!(
            "[perf] wire-lod built block step={} segments={}/{} thin={:.1}ms total={:.1}ms bytes={}",
            step,
            records.len(),
            lod.segments,
            thinned_ms,
            started.elapsed().as_secs_f64() * 1000.0,
            bytes,
        );
    }
    Ok(BlockLevel {
        id: next_id(),
        step,
        bind_group,
        ranges,
        bytes,
        drawn_at: AtomicU64::new(frame_clock()),
        _buffer: buffer,
    })
}

/// `create` under this thread's own error scopes: a level the device cannot
/// hold is dropped, and the views keep the full detail, without the error
/// reaching the device's handler (which would reset every view).
fn guarded<T>(device: &wgpu::Device, create: impl FnOnce() -> T) -> Option<T> {
    use iced::futures::executor::block_on;
    let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let made = create();
    let invalid = block_on(validation.pop()).is_some();
    let out_of_memory = block_on(memory.pop()).is_some();
    (!invalid && !out_of_memory).then_some(made)
}

// ── Worker ─────────────────────────────────────────────────────────────────

/// Jobs waiting or under way, and when the last one finished: the app keeps
/// drawing frames until a level that landed is on screen.
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
static LANDED_AT: AtomicU64 = AtomicU64::new(0);

/// Whether a level is being built or has just landed: the app asks for a
/// frame now and then until the view draws it.
pub fn levels_pending() -> bool {
    IN_FLIGHT.load(Ordering::Relaxed) > 0 || {
        let landed = LANDED_AT.load(Ordering::Relaxed);
        landed != 0 && frame_clock().saturating_sub(landed) < 300
    }
}

/// A base arena's slab as its level is built from it: the slab's handle,
/// constant slots and the `slab_geometry` of its instances, in the arena's
/// order.
pub(crate) struct SlabSnap {
    pub(crate) handle: document::Handle,
    pub(crate) const_off: u32,
    pub(crate) const_len: u32,
    pub(crate) geometry: u64,
}

pub(crate) enum Job {
    Base {
        arena: u64,
        gen: u64,
        step: i32,
        /// The wires the arena was built from, held weakly: a patch of the
        /// resident set finds no other owner of it while the level is
        /// thinned.
        wires: Weak<Vec<crate::scene::model::wire_model::WireModel>>,
        slabs: Vec<SlabSnap>,
        live: u64,
        books: Arc<Mutex<BaseBooks>>,
        device: wgpu::Device,
        queue: wgpu::Queue,
    },
    Block {
        lod: Weak<BlockArenaLod>,
        step: i32,
        device: wgpu::Device,
        queue: wgpu::Queue,
        layout: wgpu::BindGroupLayout,
    },
}

impl Job {
    /// The job is let go without running: its arena may ask again.
    fn drop_unrun(self) {
        match self {
            Job::Base {
                arena, step, books, ..
            } => {
                if let Ok(mut books) = books.lock() {
                    books.ended(arena, step, Outcome::Dropped);
                }
            }
            Job::Block { lod, step, .. } => {
                if let Some(lod) = lod.upgrade() {
                    lod.dropped(step);
                }
            }
        }
    }
}

/// Builds levels on a thread of its own, one at a time, off the render path:
/// a view draws the full detail until its level lands, and nothing waits
/// for one.
#[derive(Default)]
pub struct LevelPool {
    queue: Arc<Mutex<std::collections::VecDeque<Job>>>,
    running: Arc<std::sync::atomic::AtomicBool>,
    base: Arc<Mutex<BaseBooks>>,
}

/// The base arenas' books, by arena, and the levels built and waiting for
/// their arena.
#[derive(Default)]
pub(crate) struct BaseBooks {
    books: rustc_hash::FxHashMap<u64, (Book, u64)>,
    built: Vec<(u64, WireLevel)>,
}

impl BaseBooks {
    fn book(&mut self, arena: u64) -> &mut Book {
        let now = frame_clock();
        if self.books.len() > 256 {
            // Arenas come and go with every rebuild: forget the quiet ones.
            self.books.retain(|_, (book, touched)| {
                book.building.is_some() || now.saturating_sub(*touched) < 60_000
            });
        }
        let entry = self.books.entry(arena).or_default();
        entry.1 = now;
        &mut entry.0
    }

    fn ended(&mut self, arena: u64, step: i32, outcome: Outcome) {
        self.book(arena).ended(step, outcome, frame_clock());
    }
}

impl LevelPool {
    pub(crate) fn push(&self, job: Job) {
        #[cfg(target_arch = "wasm32")]
        {
            job.drop_unrun();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            IN_FLIGHT.fetch_add(1, Ordering::Relaxed);
            match self.queue.lock() {
                Ok(mut queue) => queue.push_back(job),
                Err(_) => {
                    IN_FLIGHT.fetch_sub(1, Ordering::Relaxed);
                    job.drop_unrun();
                    return;
                }
            }
            if !self.running.swap(true, Ordering::AcqRel) {
                let (queue, running) = (Arc::clone(&self.queue), Arc::clone(&self.running));
                let spawned = std::thread::Builder::new()
                    .name("ocs-wire-lod".into())
                    .spawn(move || loop {
                        let job = queue.lock().ok().and_then(|mut queue| queue.pop_front());
                        match job {
                            Some(job) => {
                                // A job that panics loses its level, not the
                                // pool: `run` lets its book go on the way out.
                                let _ =
                                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                        run(job)
                                    }));
                                LANDED_AT.store(frame_clock().max(1), Ordering::Relaxed);
                                IN_FLIGHT.fetch_sub(1, Ordering::Relaxed);
                            }
                            None => {
                                running.store(false, Ordering::Release);
                                // A job pushed while stopping finds no thread.
                                let more = queue.lock().is_ok_and(|queue| !queue.is_empty());
                                if !more || running.swap(true, Ordering::AcqRel) {
                                    break;
                                }
                            }
                        }
                    });
                if spawned.is_err() {
                    self.running.store(false, Ordering::Release);
                    self.drain();
                }
            }
        }
    }

    fn drain(&self) {
        let jobs: Vec<Job> = self
            .queue
            .lock()
            .map(|mut queue| queue.drain(..).collect())
            .unwrap_or_default();
        IN_FLIGHT.fetch_sub(jobs.len(), Ordering::Relaxed);
        for job in jobs {
            job.drop_unrun();
        }
    }

    /// Drop the jobs not started (after a device error).
    pub(crate) fn clear(&self) {
        self.drain();
        if let Ok(mut books) = self.base.lock() {
            books.built.clear();
            for (book, _) in books.books.values_mut() {
                // A level the device could not hold may fit now.
                book.later.clear();
            }
        }
    }

    /// Whether to build base arena `arena`'s level at `step` now.
    pub(crate) fn base_wants(&self, arena: u64, step: i32) -> bool {
        let now = frame_clock();
        self.base
            .lock()
            .is_ok_and(|mut books| books.book(arena).wants(step, now))
    }

    /// Build base arena `arena`'s level at `step` (`gen`: the arena's
    /// patches so far) from `wires`, of which `slabs` are the arena's.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_base(
        &self,
        arena: u64,
        gen: u64,
        step: i32,
        wires: Weak<Vec<crate::scene::model::wire_model::WireModel>>,
        slabs: Vec<SlabSnap>,
        live: u64,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        if let Ok(mut books) = self.base.lock() {
            books.book(arena).start(step);
        }
        self.push(Job::Base {
            arena,
            gen,
            step,
            wires,
            slabs,
            live,
            books: Arc::clone(&self.base),
            device: device.clone(),
            queue: queue.clone(),
        });
    }

    /// A base level that found no room in its arena: asked for again later.
    pub(crate) fn base_no_room(&self, arena: u64, step: i32) {
        if let Ok(mut books) = self.base.lock() {
            books.ended(arena, step, Outcome::NoRoom);
        }
    }

    /// The base levels built since, each with the arena it is for.
    pub(crate) fn take_built(&self) -> Vec<(u64, WireLevel)> {
        self.base
            .lock()
            .map(|mut books| std::mem::take(&mut books.built))
            .unwrap_or_default()
    }
}

/// Runs its closure if dropped armed: lets a job's book go when the job ends
/// without saying how (a panic).
struct Unfinished<F: FnMut()>(Option<F>);

impl<F: FnMut()> Drop for Unfinished<F> {
    fn drop(&mut self) {
        if let Some(mut forget) = self.0.take() {
            forget();
        }
    }
}

fn run(job: Job) {
    match job {
        Job::Base {
            arena,
            gen,
            step,
            wires,
            slabs,
            live,
            books,
            device,
            queue,
        } => {
            let books_on_panic = Arc::clone(&books);
            let mut unfinished = Unfinished(Some(move || {
                if let Ok(mut books) = books_on_panic.lock() {
                    books.ended(arena, step, Outcome::Dropped);
                }
            }));
            let level = build_base_level(step, gen, &wires, &slabs, live, &device, &queue);
            unfinished.0 = None;
            if let Ok(mut books) = books.lock() {
                match level {
                    Ok(level) => {
                        // The render thread installs it, and tells a missing
                        // room.
                        books.ended(arena, step, Outcome::Built);
                        books.built.push((arena, level));
                    }
                    Err(outcome) => books.ended(arena, step, outcome),
                }
            };
        }
        Job::Block {
            lod,
            step,
            device,
            queue,
            layout,
        } => {
            let Some(lod) = lod.upgrade() else { return };
            let lod_on_panic = Arc::downgrade(&lod);
            let mut unfinished = Unfinished(Some(move || {
                if let Some(lod) = lod_on_panic.upgrade() {
                    lod.dropped(step);
                }
            }));
            let level = build_block_level(&lod, step, &device, &queue, &layout);
            unfinished.0 = None;
            lod.landed(step, level);
        }
    }
}

// ── Base arenas ────────────────────────────────────────────────────────────

/// A base arena with fewer live instances is drawn in full.
pub(crate) const MIN_BASE_INSTANCES: u64 = 1 << 17;

/// Where a slab's instances lie in a level, and what they were built from.
#[derive(Clone, Copy)]
pub(crate) struct LevelSlab {
    pub(crate) inst_off: u32,
    pub(crate) inst_len: u32,
    pub(crate) const_off: u32,
    pub(crate) geometry: u64,
}

/// One level of detail of a base wire arena: its slabs' instances thinned
/// to a zoom step, in a buffer of their own, drawn with the arena's
/// constants (the same wire ids). A slab edited since is drawn from the
/// arena until the level is built again; the patch blanks its old instances
/// in the level.
pub struct WireLevel {
    pub(crate) step: i32,
    pub(crate) id: u64,
    /// The arena's `patch_gen` the level was built from.
    pub(crate) gen: u64,
    pub(crate) inst_buf: wgpu::Buffer,
    pub(crate) slabs: rustc_hash::FxHashMap<document::Handle, LevelSlab>,
    pub(crate) cull: std::sync::OnceLock<LevelCull>,
    pub(crate) drawn_at: AtomicU64,
}

/// One slab of the arena as a level's cull sees it.
pub(crate) struct CullEntry {
    pub(crate) handle: document::Handle,
    /// The slab in the arena.
    pub(crate) arena: super::wire_arena::WireCullSlab,
    /// Its range in the level, whether or not it still stands for the slab.
    pub(crate) level: Option<(u32, u32)>,
    pub(crate) covered: bool,
}

/// Which slabs a level still stands for, grouped for the camera cull.
pub(crate) struct LevelCull {
    pub(crate) covered: super::wire_arena::WireCullIndex,
    pub(crate) uncovered: super::wire_arena::WireCullIndex,
    pub(crate) any_uncovered: bool,
    /// Every slab, for a view that hides some of them (frozen layers).
    pub(crate) entries: Vec<CullEntry>,
}

impl WireLevel {
    /// The arena's slabs changed: find again which ones this level covers.
    pub(crate) fn forget_cull(&mut self) {
        self.cull = std::sync::OnceLock::new();
    }

    pub(crate) fn stamp(&self) {
        self.drawn_at.store(frame_clock(), Ordering::Relaxed);
    }

    pub(crate) fn drawn_at(&self) -> u64 {
        self.drawn_at.load(Ordering::Relaxed)
    }
}

fn build_base_level(
    step: i32,
    gen: u64,
    wires: &Weak<Vec<crate::scene::model::wire_model::WireModel>>,
    slabs: &[SlabSnap],
    live: u64,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> Result<WireLevel, Outcome> {
    use crate::par::prelude::*;
    let started = std::time::Instant::now();
    let tolerance = tolerance(step);
    // Copy out the wires of each slab, then let the resident set go: it is
    // held only while its wires are found and copied.
    let shells: Vec<Option<Vec<crate::scene::model::wire_model::WireModel>>> = {
        let wires = wires.upgrade().ok_or(Outcome::Dropped)?;
        let (regular, _) = super::wire_arena::split_wires(&wires);
        let runs = super::wire_arena::runs_by_handle(&regular).ok_or(Outcome::Dropped)?;
        crate::par::background(|| {
            slabs
                .par_iter()
                .map(|slab| {
                    let run = runs.get(&slab.handle)?;
                    (run.len() == slab.const_len as usize).then(|| {
                        regular[run.clone()]
                            .iter()
                            .map(|wire| (*wire).clone())
                            .collect()
                    })
                })
                .collect()
        })
    };
    let gather_ms = started.elapsed().as_secs_f64() * 1000.0;
    // Each slab apart, in parallel; in the arena's order.
    let thinned: Vec<Option<Vec<WireInstance>>> = crate::par::background(|| {
        slabs
            .par_iter()
            .zip(shells.par_iter())
            .map(|(slab, wires)| {
                let wires = wires.as_ref()?;
                let mut emitted = Vec::new();
                let mut out = Vec::new();
                let mut whole: Vec<WireInstance> = Vec::new();
                for (local, wire) in wires.iter().enumerate() {
                    emitted.clear();
                    let constants =
                        super::wire_gpu::append_wire_segments(&mut emitted, wire, local as u32);
                    whole.extend_from_slice(&emitted);
                    match thin_kind(&constants) {
                        Some(kind) => thin_segments(&emitted, kind, tolerance, &mut out),
                        None => out.extend_from_slice(&emitted),
                    }
                }
                // The slab changed since it was gathered: the arena draws it.
                (super::wire_arena::slab_geometry(&whole, 0) == slab.geometry).then(|| {
                    for instance in &mut out {
                        instance.wire_id += slab.const_off;
                    }
                    out
                })
            })
            .collect()
    });
    drop(shells);
    let thin_ms = started.elapsed().as_secs_f64() * 1000.0 - gather_ms;
    let mut instances: Vec<WireInstance> = Vec::new();
    let mut kept_slabs = rustc_hash::FxHashMap::default();
    for (slab, thinned) in slabs.iter().zip(thinned) {
        let Some(thinned) = thinned else { continue };
        kept_slabs.insert(
            slab.handle,
            LevelSlab {
                inst_off: instances.len() as u32,
                inst_len: thinned.len() as u32,
                const_off: slab.const_off,
                geometry: slab.geometry,
            },
        );
        instances.extend(thinned);
    }
    let kept = !instances.is_empty() && (instances.len() as f64) <= KEEP_SHARE * live as f64;
    if crate::perf::enabled() {
        crate::perf_record!(
            "[perf] wire-lod built base step={} instances={}/{} slabs={}/{} gather={:.1}ms thin={:.1}ms total={:.1}ms kept={}",
            step,
            instances.len(),
            live,
            kept_slabs.len(),
            slabs.len(),
            gather_ms,
            thin_ms,
            started.elapsed().as_secs_f64() * 1000.0,
            kept,
        );
    }
    if !kept {
        return Err(Outcome::TooMuch);
    }
    let inst_buf = guarded(device, || {
        super::gpu_upload::upload_buffer(
            device,
            queue,
            "wire_arena.lod",
            &instances,
            wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        )
    })
    .ok_or(Outcome::Failed)?;
    Ok(WireLevel {
        step,
        id: next_id(),
        gen,
        inst_buf,
        slabs: kept_slabs,
        cull: std::sync::OnceLock::new(),
        drawn_at: AtomicU64::new(frame_clock()),
    })
}
