//! Building the arenas that block references are drawn from.

use super::*;

/// One definition of a block upload, before its records are looked up or
/// emitted.
pub(super) struct BlockPlan<'a> {
    pub(super) mesh_edge: bool,
    /// The placements, never empty.
    pub(super) group: Vec<BlockRef<'a>>,
    pub(super) base: crate::scene::model::instance_model::RenderInstance,
    pub(super) color: [f32; 4],
    pub(super) rank: f32,
    pub(super) key: BlockGeometryKey,
    /// Whether a viewport's overlay may keep this draw for its next window.
    pub(super) reusable: bool,
}

impl<'a> BlockPlan<'a> {
    pub(super) fn of(
        mesh_edge: bool,
        group: Vec<BlockRef<'a>>,
        color_override: Option<[f32; 4]>,
        windowed: bool,
    ) -> Option<Self> {
        // A copy reached through a stub carries the prototype's geometry at
        // the prototype's placement, which is what `base` means; its own
        // `delta` only moves the instance.
        let source = group.first()?.wire;
        let base = source.render_instance.as_deref().copied()?;
        let color = color_override.unwrap_or(source.color);
        let rank = group_rank(&group, mesh_edge);
        let key = (
            base.source_id,
            mesh_edge,
            color.map(f32::to_bits),
            base.translation.map(f64::to_bits),
            rank.to_bits(),
        );
        let reusable = windowed
            && source.points.len() > OverlayBlocks::MIN_SEGMENTS
            && source.point_marker.is_none()
            && group.len() <= 1024;
        Some(Self { mesh_edge, group, base, color, rank, key, reusable })
    }

    pub(super) fn source(&self) -> &'a WireModel {
        self.group[0].wire
    }

    /// The definition's records, `None` when it draws no segment.
    pub(super) fn emit(&self) -> Option<std::sync::Arc<BlockGeometryRecords>> {
        let (segments, mut constant) = emit_wire_native(self.source(), 0, self.color, 0.0);
        if segments.is_empty() {
            return None;
        }
        constant.draw_depth = 0.0;
        // A thin line's records carry their own run layout, and the shaders
        // read the constant's only for a band (`WireConst`): kept, it would
        // set dashed lines of one look but of other lengths apart.
        if constant.world_half_width <= 0.0 {
            constant.align_total = 0.0;
        }
        let records = segments
            .iter()
            .map(|segment| BlockWireVertex {
                pos_a: segment.pos_a,
                pos_a_low: segment.pos_a_low,
                pos_b: segment.pos_b,
                pos_b_low: segment.pos_b_low,
                distances: [segment.distance_a, segment.distance_b],
                taper_ratio: segment.taper_ratio,
                rank: self.rank,
            })
            .collect();
        Some(std::sync::Arc::new(BlockGeometryRecords { constant, records }))
    }
}

/// One definition's draw as it is about to be packed: what decides whether
/// it can share the draw of the definition packed just before it.
pub(super) struct BlockDraw<'p, 'a> {
    pub(super) mesh_edge: bool,
    pub(super) constant: &'p WireConst,
    /// Where the definition's records sit: its placements are relative to it.
    pub(super) base: [f64; 3],
    pub(super) instances: &'p [BlockWireInstance],
    /// The placements, in the order of `instances`; their names say which
    /// reference each one belongs to.
    pub(super) members: &'p [BlockRef<'a>],
}

impl BlockDraw<'_, '_> {
    /// Whether `next` can be drawn by this draw: the same constants and base,
    /// and the same placements of the same references in the same order and
    /// at the same draw depths. Lines of one block definition usually are, so
    /// a block drawn many times would otherwise cost a draw per line of its
    /// definition in every viewport. Only neighbours join, and
    /// [`pack_order`] puts next to each other the lines of one look the block
    /// draws one after another. A joined draw goes copy by copy where
    /// separate draws went line by line. Its lines look alike, so that only
    /// shows where copies overlap: depth still
    /// decides which opaque line covers which, but their antialiased edges can
    /// blend in another order. The lines of a copy share its placement
    /// record, which an in-place move or hide writes once
    /// (`analytic_slots::plan_reference`). That is why the base must match
    /// too: the lines of a nested block drawn from its own expansion sit
    /// elsewhere, and a placement measured from there rounds apart from one
    /// measured from the block's own, so after a move the two would disagree
    /// on the record they share.
    pub(super) fn shares_draw_with(&self, next: &BlockDraw<'_, '_>) -> bool {
        self.mesh_edge == next.mesh_edge
            && bytemuck::bytes_of(self.constant) == bytemuck::bytes_of(next.constant)
            && self.base.map(f64::to_bits) == next.base.map(f64::to_bits)
            && self.instances == next.instances
            && self.members.len() == next.members.len()
            && self
                .members
                .iter()
                .zip(next.members)
                .all(|(a, b)| a.named().name == b.named().name)
    }
}

/// Packs the definitions of one build into shared buffers, starting another
/// arena whenever constants, geometry or placements would outgrow the
/// per-buffer budget.
pub(super) struct BlockArenaBuilder {
    pub(super) mode: WirePipelineMode,
    /// Vertices written per segment: one in storage mode, six in packed mode.
    pub(super) per_segment: usize,
    pub(super) max_verts: usize,
    pub(super) max_consts: usize,
    pub(super) max_instances: usize,
    pub(super) const_stride: usize,
    pub(super) chunks: Vec<BlockArenaChunk>,
    /// Keep what each arena draws for its levels of detail.
    pub(super) lod: bool,
    pub(super) windowed: bool,
    /// Totals for the perf line.
    pub(super) arenas: usize,
    pub(super) segments: usize,
    pub(super) bytes: u64,
}

#[derive(Default)]
pub(super) struct BlockArenaChunk {
    pub(super) verts: Vec<BlockWireVertex>,
    /// With levels of detail, the pending batches already own every slice
    /// needed for the upload. Count those records in place of copying them.
    pub(super) deferred: usize,
    /// An isolated storage draw can upload the record slice directly.
    pub(super) direct: Option<std::ops::Range<usize>>,
    pub(super) consts: Vec<WireConst>,
    pub(super) instances: Vec<BlockWireInstance>,
    pub(super) batches: Vec<PendingBlockBatch>,
}

impl BlockArenaChunk {
    /// Levels of detail draw the arena's own placements and constants
    /// with thinned segments of their own (storage mode only).
    /// A batch drawn as it is keeps only its count: no records.
    fn levels_of_detail(
        &mut self,
        consts: wgpu::Buffer,
        run_plan: Option<&std::sync::Arc<super::super::block_runs::RunPlan>>,
    ) -> Option<super::super::wire_lod::BlockArenaLod> {
        super::super::wire_lod::BlockArenaLod::new(
            self.batches
                .iter_mut()
                .enumerate()
                .map(|(index, pending)| {
                    // A run draws a level's records only, those
                    // of the batches drawn as they are included.
                    let in_run =
                        run_plan.is_some_and(|plan| plan.holds(index));
                    let thin = (pending.plain && !pending.is_3d_mesh_edge)
                        .then(|| super::super::wire_lod::thin_kind(&pending.geometry.constant))
                        .flatten();
                    let parts = std::mem::take(&mut pending.parts);
                    super::super::wire_lod::BlockLodBatch {
                        segments: (pending.vertex_count / 6) as usize,
                        parts: if thin.is_some() || in_run { parts } else { Vec::new() },
                        thin,
                    }
                })
                .collect(),
            consts,
            run_plan.cloned(),
        )
    }

    pub(super) fn vertex_len(&self) -> usize {
        self.verts.len() + self.deferred
    }

    /// The batches of this arena one command can draw together.
    fn run_plan(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        storage: bool,
        const_stride: usize,
    ) -> Option<std::sync::Arc<super::super::block_runs::RunPlan>> {
        let placements = std::mem::size_of_val(self.instances.as_slice()) as u64;
        if !storage
            || !super::super::block_runs::supported(device)
            || placements > device.limits().max_storage_buffer_binding_size
        {
            return None;
        }
        let batches: Vec<_> = self
            .batches
            .iter()
            .map(|batch| super::super::block_runs::Candidate {
                segments: batch.vertex_count / 6,
                first_instance: batch.first_instance,
                instances: batch.instance_count,
                mesh_edge: batch.is_3d_mesh_edge,
            })
            .collect();
        super::super::block_runs::RunPlan::new(device, queue, &batches, |index| {
            self.consts[self.batches[index].const_offset as usize / const_stride]
        })
        .map(std::sync::Arc::new)
    }

    /// The records batch `index` draws, in order.
    fn records_of(&self, index: usize) -> impl Iterator<Item = &BlockWireVertex> + Clone {
        let batch = &self.batches[index];
        let records = if let Some(range) = &self.direct {
            &batch.geometry.records[range.clone()]
        } else if batch.parts.is_empty() {
            let start = (batch.first_vertex / 6) as usize;
            &self.verts[start..start + (batch.vertex_count / 6) as usize]
        } else {
            &[][..]
        };
        records
            .iter()
            .chain(batch.parts.iter().flat_map(|(g, range)| &g.records[range.clone()]))
    }

    pub(super) fn parts(&self) -> impl Iterator<Item = &[BlockWireVertex]> + Clone {
        self.batches
            .iter()
            .flat_map(|batch| batch.parts.iter())
            .map(|(geometry, range)| &geometry.records[range.clone()])
    }
}

/// A large plan block may span the whole drawing even when only a street
/// corner is in view. Keep the upload intact and bound consecutive runs in
/// draw order. Only immutable storage overlays have these bounds: placements
/// in a patchable arena can move independently of their original records.
#[derive(Default)]
pub(in crate::scene::pipeline) struct BlockDrawBounds {
    pub(super) offsets: Vec<usize>,
    pub(super) boxes: Vec<[f64; 4]>,
}

impl BlockDrawBounds {
    pub(super) const RUN: u32 = 256;

    pub(super) fn new(chunk: &BlockArenaChunk) -> Self {
        let mut index = Self::default();
        for (at, batch) in chunk.batches.iter().enumerate() {
            index.offsets.push(index.boxes.len());
            if batch.is_3d_mesh_edge || !Self::holds_width(&batch.geometry.constant) {
                continue;
            }
            let start = batch.first_instance as usize;
            let instances = &chunk.instances[start..start + batch.instance_count as usize];
            if instances.len() != 1 || instances[0].linear != IDENTITY_ROWS {
                // Splitting a draw with several placements could reorder
                // translucent lines from different instances.
                continue;
            }
            // Read exactly the records that finish() uploads. A batch can
            // join definitions or contain just a slice of a large one.
            index.append(&instances[0], chunk.records_of(at));
        }
        index.offsets.push(index.boxes.len());
        index
    }

    /// Whether the margin of a view's bounds covers the width of a line.
    fn holds_width(look: &WireConst) -> bool {
        look.marker_normal_scale[3] == 0.0
            && look.world_half_width == 0.0
            && look.is_tapered == 0.0
            && look.half_width.is_finite()
            && look.half_width.abs() <= 8.0
    }

    /// Bounds of every [`RUN`](Self::RUN) segments of the arena's runs, in the
    /// order their tables list them: one entry of `offsets` per run.
    pub(super) fn of_runs(
        chunk: &BlockArenaChunk,
        runs: impl Iterator<Item = std::ops::Range<u32>>,
    ) -> Self {
        let mut index = Self::default();
        for run in runs {
            index.offsets.push(index.boxes.len());
            let mut lo = glam::DVec2::splat(f64::INFINITY);
            let mut hi = -lo;
            // The largest coordinate that went into the box: what the shader
            // rounds, even where a turned point and its move cancel.
            let mut reach = 0.0f64;
            let mut valid = true;
            let mut held = 0;
            for at in run {
                let batch = &chunk.batches[at as usize];
                valid &= Self::holds_width(&batch.geometry.constant);
                let start = batch.first_instance as usize;
                for placement in &chunk.instances[start..start + batch.instance_count as usize] {
                    let [x, y, _] = placement.linear.map(|row| glam::Vec3::from(row).as_dvec3());
                    let shift = glam::DVec2::new(
                        f64::from(placement.translation[0]) + f64::from(placement.translation_low[0]),
                        f64::from(placement.translation[1]) + f64::from(placement.translation_low[1]),
                    );
                    for record in chunk.records_of(at as usize) {
                        if held == Self::RUN {
                            index.push_reached(lo, hi, reach, valid);
                            (lo, hi) = (glam::DVec2::splat(f64::INFINITY), glam::DVec2::splat(f64::NEG_INFINITY));
                            (reach, held) = (0.0, 0);
                            valid = Self::holds_width(&batch.geometry.constant);
                        }
                        held += 1;
                        for (high, low) in
                            [(record.pos_a, record.pos_a_low), (record.pos_b, record.pos_b_low)]
                        {
                            let point = glam::Vec3::from(high).as_dvec3() + glam::Vec3::from(low).as_dvec3();
                            let at = glam::DVec2::new(x.dot(point), y.dot(point)) + shift;
                            valid &= at.is_finite();
                            lo = lo.min(at);
                            hi = hi.max(at);
                            let turned = x.abs().max(y.abs()).dot(point.abs());
                            reach = reach.max(turned + shift.abs().max_element());
                        }
                    }
                }
            }
            index.push_reached(lo, hi, reach, valid);
        }
        index.offsets.push(index.boxes.len());
        index
    }

    fn push_reached(&mut self, lo: glam::DVec2, hi: glam::DVec2, reach: f64, valid: bool) {
        let error = glam::DVec2::splat(reach * 16.0 * f64::from(f32::EPSILON));
        self.push(lo - error, hi + error, valid);
    }

    pub(super) fn append<'a>(
        &mut self,
        placement: &BlockWireInstance,
        records: impl Iterator<Item = &'a BlockWireVertex>,
    ) {
        let xy = |p: [f32; 3], low: [f32; 3]| {
            glam::DVec2::new(
                f64::from(p[0]) + f64::from(low[0]),
                f64::from(p[1]) + f64::from(low[1]),
            )
        };
        let shift = xy(placement.translation, placement.translation_low);
        let mut records = records.peekable();
        while records.peek().is_some() {
            let mut lo = glam::DVec2::splat(f64::INFINITY);
            let mut hi = -lo;
            let mut valid = shift.is_finite();
            for record in records.by_ref().take(Self::RUN as usize) {
                let a = xy(record.pos_a, record.pos_a_low);
                let b = xy(record.pos_b, record.pos_b_low);
                valid &= a.is_finite() && b.is_finite();
                lo = lo.min(a.min(b));
                hi = hi.max(a.max(b));
            }
            self.push_box(lo, hi, shift, valid);
        }
    }

    fn push_box(&mut self, lo: glam::DVec2, hi: glam::DVec2, shift: glam::DVec2, valid: bool) {
        // Allow for rounding in the shader's eye-relative subtraction and
        // translation, even when two large coordinates nearly cancel.
        let error = (lo.abs().max(hi.abs()) + shift.abs()) * (16.0 * f64::from(f32::EPSILON));
        self.push(lo + shift - error, hi + shift + error, valid);
    }

    pub(super) fn push(&mut self, min: glam::DVec2, max: glam::DVec2, valid: bool) {
        self.boxes.push(if valid {
            [min.x, min.y, max.x, max.y]
        } else {
            [f64::NEG_INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY]
        });
    }

    /// Issue adjacent visible runs together. An empty index entry means
    /// that this batch must be drawn in full.
    pub(in crate::scene::pipeline) fn visible(
        &self,
        batch: usize,
        vertices: std::ops::Range<u32>,
        [left, bottom, right, top]: [f64; 4],
        mut draw: impl FnMut(std::ops::Range<u32>),
    ) {
        let boxes = &self.boxes[self.offsets[batch]..self.offsets[batch + 1]];
        let mut first = vertices.start;
        for (i, &[x0, y0, x1, y1]) in boxes.iter().enumerate() {
            if x1 < left || x0 > right || y1 < bottom || y0 > top {
                let at = vertices.start + i as u32 * (Self::RUN * 6);
                if first < at {
                    draw(first..at);
                }
                first = at + Self::RUN * 6;
            }
        }
        if first < vertices.end {
            draw(first..vertices.end);
        }
    }
}

pub(super) enum Packing {
    Append,
    Join,
    Separate,
}

/// One definition's slice of an arena, waiting for the arena's buffers.
pub(super) struct PendingBlockBatch {
    pub(super) first_vertex: u32,
    pub(super) vertex_count: u32,
    pub(super) first_instance: u32,
    pub(super) instance_count: u32,
    pub(super) const_offset: u32,
    pub(super) is_3d_mesh_edge: bool,
    pub(super) geometry: std::sync::Arc<BlockGeometryRecords>,
    /// The records this batch draws, in order: the definitions it joined.
    pub(super) parts: Vec<(std::sync::Arc<BlockGeometryRecords>, std::ops::Range<usize>)>,
    /// Every placement only moves the definition (no turn or scale).
    pub(super) plain: bool,
}

impl BlockArenaBuilder {
    pub(super) fn new(device: &wgpu::Device, mode: WirePipelineMode) -> Self {
        let storage = mode.uses_storage();
        // A uniform binding addressed by dynamic offset must start on the
        // device's alignment, so the constants are written on that stride.
        let align = (device.limits().min_uniform_buffer_offset_alignment as usize).max(1);
        let const_stride = std::mem::size_of::<WireConst>().max(1).div_ceil(align) * align;
        Self {
            mode,
            per_segment: if storage { 1 } else { 6 },
            max_verts: if storage {
                super::super::gpu_budget::max_storage_elements::<BlockWireVertex>(device)
            } else {
                super::super::gpu_budget::max_elements_grouped::<BlockWireVertex>(device, 6)
            },
            max_consts: (super::super::gpu_budget::buffer_budget(device) / const_stride).max(1),
            max_instances: super::super::gpu_budget::max_elements::<BlockWireInstance>(device),
            const_stride,
            chunks: Vec::new(),
            lod: false,
            windowed: false,
            arenas: 0,
            segments: 0,
            bytes: 0,
        }
    }

    /// Append one definition and its placements. With `Packing::Join`, the caller
    /// vouches that the definition pushed just before has the same constants
    /// and the same placements in the same order ([`BlockDraw::shares_draw_with`]);
    /// its segments then extend that definition's draw when they fit in the
    /// same arena, right after it, and draw at the same instances.
    pub(super) fn push(
        &mut self,
        geometry: &std::sync::Arc<BlockGeometryRecords>,
        instances: &[BlockWireInstance],
        mesh_edge: bool,
        packing: Packing,
    ) -> Option<(usize, u32)> {
        if matches!(packing, Packing::Join) {
            if let Some(landed) = self.extend_last(geometry, instances.len(), mesh_edge) {
                return Some(landed);
            }
        }
        self.segments += geometry.records.len();
        // Where the placements landed, when that is a single run in a single
        // arena; a definition split across arenas keeps no in-place record.
        let mut pieces = 0usize;
        let mut landed = None;
        // A definition's geometry, constants and placements must land in the
        // same arena — one bind group and one instance buffer draw them — so a
        // definition too large for one arena is split into pieces that each
        // carry their own copy of the constants.
        for run in instances.chunks(self.max_instances) {
            let mut placed = 0usize;
            while placed < geometry.records.len() {
                let index = self.chunk_with_room(run.len());
                let chunk = &mut self.chunks[index];
                let room = (self.max_verts - chunk.vertex_len()) / self.per_segment;
                let take = room.min(geometry.records.len() - placed);
                // Segments already in this arena, times the six vertices the
                // shader spends on each: storage mode divides `vertex_index` by
                // six to index the record, packed mode finds the six copies.
                let first_vertex = (chunk.vertex_len() / self.per_segment) as u32 * 6;
                let records = &geometry.records[placed..placed + take];
                if self.lod {
                    debug_assert_eq!(self.per_segment, 1);
                    chunk.deferred += take;
                } else if self.per_segment == 1 && matches!(packing, Packing::Separate) {
                    debug_assert!(chunk.batches.is_empty());
                    chunk.direct = Some(placed..placed + take);
                } else if self.per_segment == 1 {
                    chunk.verts.extend_from_slice(records);
                } else {
                    for record in records {
                        chunk.verts.extend_from_slice(&[*record; 6]);
                    }
                }
                let const_offset = (chunk.consts.len() * self.const_stride) as u32;
                chunk.consts.push(geometry.constant);
                let first_instance = chunk.instances.len() as u32;
                chunk.instances.extend_from_slice(run);
                pieces += 1;
                landed = Some((index, first_instance));
                chunk.batches.push(PendingBlockBatch {
                    first_vertex,
                    vertex_count: take as u32 * 6,
                    first_instance,
                    instance_count: run.len() as u32,
                    const_offset,
                    is_3d_mesh_edge: mesh_edge,
                    geometry: std::sync::Arc::clone(geometry),
                    parts: if self.lod {
                        vec![(std::sync::Arc::clone(geometry), placed..placed + take)]
                    } else {
                        Vec::new()
                    },
                    plain: self.lod
                        && run.iter().all(|placement| placement.linear == IDENTITY_ROWS),
                });
                placed += take;
            }
        }
        if pieces == 1 {
            landed
        } else {
            None
        }
    }

    /// Add `geometry` to the last batch of the open arena, when that batch is
    /// the previous definition whole: its segments end where the arena's do,
    /// its placements are the arena's last `instances`, and `geometry` fits.
    pub(super) fn extend_last(
        &mut self,
        geometry: &std::sync::Arc<BlockGeometryRecords>,
        instances: usize,
        mesh_edge: bool,
    ) -> Option<(usize, u32)> {
        let index = self.chunks.len().checked_sub(1)?;
        let chunk = &mut self.chunks[index];
        let room = (self.max_verts - chunk.vertex_len()) / self.per_segment;
        let end = (chunk.vertex_len() / self.per_segment) as u32 * 6;
        let last = chunk.batches.last_mut()?;
        let fits = room >= geometry.records.len()
            && last.is_3d_mesh_edge == mesh_edge
            && last.first_vertex + last.vertex_count == end
            && last.instance_count as usize == instances
            && last.first_instance as usize + instances == chunk.instances.len()
            && last.const_offset as usize == (chunk.consts.len() - 1) * self.const_stride;
        if !fits {
            return None;
        }
        if self.lod {
            chunk.deferred += geometry.records.len();
        } else if self.per_segment == 1 {
            chunk.verts.extend_from_slice(&geometry.records);
        } else {
            for record in &geometry.records {
                chunk.verts.extend_from_slice(&[*record; 6]);
            }
        }
        last.vertex_count += geometry.records.len() as u32 * 6;
        if self.lod {
            last.parts
                .push((std::sync::Arc::clone(geometry), 0..geometry.records.len()));
        }
        self.segments += geometry.records.len();
        Some((index, last.first_instance))
    }

    /// The open arena when it has room for one more segment, one more set of
    /// constants and `instances` placements; a fresh one otherwise. `instances`
    /// never exceeds one arena's budget, so a fresh arena always has room.
    fn chunk_with_room(&mut self, instances: usize) -> usize {
        let fits = self.chunks.last().is_some_and(|chunk| {
            chunk.direct.is_none()
                && self.max_verts - chunk.vertex_len() >= self.per_segment
                && chunk.consts.len() < self.max_consts
                && self.max_instances - chunk.instances.len() >= instances
        });
        if !fits {
            self.chunks.push(BlockArenaChunk::default());
        }
        self.chunks.len() - 1
    }

    /// Upload each arena and turn its pending slices into draw batches.
    pub(super) fn finish(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        const_bgl: &wgpu::BindGroupLayout,
    ) -> Vec<BlockWireGpu> {
        let storage = self.mode.uses_storage();
        let mut out = Vec::new();
        for chunk in std::mem::take(&mut self.chunks) {
            let mut const_bytes = vec![0u8; chunk.consts.len() * self.const_stride];
            for (slot, cst) in chunk.consts.iter().enumerate() {
                let at = slot * self.const_stride;
                const_bytes[at..at + std::mem::size_of::<WireConst>()]
                    .copy_from_slice(bytemuck::bytes_of(cst));
            }
            let consts = super::super::gpu_upload::upload_bytes(
                device,
                queue,
                "block_wire.consts",
                &const_bytes,
                std::mem::size_of::<WireConst>(),
                wgpu::BufferUsages::UNIFORM,
            );
            let geometry = if self.lod {
                super::super::gpu_upload::upload_storage_parts(
                    device,
                    queue,
                    "block_wire.segments",
                    chunk.parts(),
                )
            } else {
                let vertices = match &chunk.direct {
                    Some(range) => &chunk.batches[0].geometry.records[range.clone()],
                    None => chunk.verts.as_slice(),
                };
                let (label, usage) = if storage {
                    ("block_wire.segments", wgpu::BufferUsages::STORAGE)
                } else {
                    ("block_wire.vertices", wgpu::BufferUsages::VERTEX)
                };
                super::super::gpu_upload::upload_buffer(device, queue, label, vertices, usage)
            };
            let run_plan = chunk.run_plan(device, queue, storage, self.const_stride);
            let instance_buffer = upload_instances(
                device,
                queue,
                "block_wire.instances",
                &chunk.instances,
                if run_plan.is_some() {
                    wgpu::BufferUsages::STORAGE
                } else {
                    wgpu::BufferUsages::empty()
                },
            );
            let mut entries = vec![wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &consts,
                    offset: 0,
                    size: std::num::NonZeroU64::new(std::mem::size_of::<WireConst>() as u64),
                }),
            }];
            if storage {
                entries.push(wgpu::BindGroupEntry {
                    binding: 1,
                    resource: geometry.as_entire_binding(),
                });
            }
            let bind_group =
                std::sync::Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("block_wire.const.bg"),
                    layout: const_bgl,
                    entries: &entries,
                }));
            let runs = run_plan.as_ref().map(|plan| {
                let table = plan.table(device, queue, &geometry, |index| {
                    let batch = &chunk.batches[index];
                    (batch.first_vertex / 6, batch.vertex_count / 6)
                });
                let bounds = self.windowed.then(|| BlockDrawBounds::of_runs(&chunk, plan.batches()));
                super::super::block_runs::BlockRuns::new(
                    device,
                    std::sync::Arc::clone(plan),
                    table,
                    &instance_buffer,
                    bounds,
                )
            });
            let bytes = consts.size()
                + geometry.size()
                + instance_buffer.size()
                + runs.as_ref().map_or(0, super::super::block_runs::BlockRuns::bytes);
            self.arenas += 1;
            self.bytes += bytes;
            // In storage mode the bind group owns the segments; in packed mode
            // the draw binds them as vertex buffer 0.
            let draw_bounds = self.windowed.then(|| BlockDrawBounds::new(&chunk));
            let mut chunk = chunk;
            let lod = (self.lod && storage)
                .then(|| chunk.levels_of_detail(consts.clone(), run_plan.as_ref()))
                .flatten()
                .map(std::sync::Arc::new);
            let arena = std::sync::Arc::new(BlockArena {
                vertex_buffer: (!storage).then(|| geometry.clone()),
                instance_buffer,
                bind_group,
                bytes,
                lod,
                draw_bounds,
                runs,
            });
            out.extend(chunk.batches.into_iter().enumerate().map(|(index, pending)| BlockWireGpu {
                arena: std::sync::Arc::clone(&arena),
                first_vertex: pending.first_vertex,
                vertex_count: pending.vertex_count,
                first_instance: pending.first_instance,
                instance_count: pending.instance_count,
                const_offset: pending.const_offset,
                is_3d_mesh_edge: pending.is_3d_mesh_edge,
                geometry: pending.geometry,
                lod_batch: index as u32,
            }));
        }
        out
    }

    /// What a buffer per definition would have cost: payloads of a few hundred
    /// bytes, but a device page each, which is the footprint that ran a 6 GB
    /// card out of memory on a drawing holding 12 MB of block geometry.
    pub(super) fn per_definition_bytes(definitions: usize) -> u64 {
        const PAGE: u64 = 64 * 1024;
        definitions as u64 * 2 * PAGE
    }
}

/// The group a block placement is drawn in, or `None` when it is not drawn at
/// all. Shared by the upload and by in-place patching, so both agree on which
/// placements exist.
pub(super) fn block_key(block: &BlockRef<'_>, color_override: Option<[f32; 4]>) -> Option<(u64, bool)> {
    let wire = block.wire;
    if color_override.is_none() && !(wire.display_visible && block.named().display_visible) {
        return None;
    }
    let instance = wire.render_instance.as_deref().copied()?;
    if wire.points.len() < 2 {
        return None;
    }
    let mesh_edge = color_override.is_none() && wire.fill_is_3d;
    Some((instance.source_id, mesh_edge))
}

/// A wire's points relative to its own translation: the block-local shape that
/// every placement of one definition shares, whatever its position, plus the
/// largest coordinate whose f32 rounding they carry. With split (high + low)
/// points that is the relative one, so far from the origin a turned or scaled
/// copy still differs from its old shape; without, the absolute one.
pub fn relative_points(wire: &WireModel) -> (Vec<[f32; 3]>, f32) {
    let translation = wire
        .render_instance
        .as_deref()
        .map_or([0.0; 3], |instance| instance.translation);
    let split = wire.points_low.len() == wire.points.len();
    let mut magnitude = 0.0f32;
    let points = wire
        .points
        .iter()
        .enumerate()
        .map(|(index, point)| {
            let low = wire.points_low.get(index).unwrap_or([0.0; 3]);
            let mut relative = [0.0f32; 3];
            for axis in 0..3 {
                let absolute = point[axis] as f64 + low[axis] as f64;
                relative[axis] = (absolute - translation[axis]) as f32;
                let rounded = if split {
                    relative[axis]
                } else {
                    absolute as f32
                };
                magnitude = magnitude.max(rounded.abs());
            }
            relative
        })
        .collect();
    (points, magnitude)
}

/// A signature of a wire's look. Placements of one definition share one set of
/// drawing constants, so a patch may only rewrite a placement whose wire still
/// looks the way it did when uploaded.
pub fn wire_look(wire: &WireModel) -> super::super::analytic_slots::WireLook {
    use std::hash::{Hash, Hasher};
    let mut dashes = rustc_hash::FxHasher::default();
    wire.pattern_length().to_bits().hash(&mut dashes);
    wire.pattern().map(f32::to_bits).hash(&mut dashes);
    wire.world_width.to_bits().hash(&mut dashes);
    wire.aci.hash(&mut dashes);
    wire.plinegen.hash(&mut dashes);
    wire.dash_from_start.hash(&mut dashes);
    wire.dash_closure.hash(&mut dashes);
    super::super::analytic_slots::WireLook {
        color: wire.color.map(f32::to_bits),
        selected: wire.selected,
        weight: wire.line_weight_px.to_bits(),
        dashes: dashes.finish(),
    }
}

/// What the given block placements are now, in the form an in-place patch
/// compares against the slots recorded at upload.
pub fn new_blocks(
    blocks: &[BlockRef<'_>],
    depth_map: &crate::scene::slot_table::DrawDepthMap,
) -> Vec<super::super::analytic_slots::NewBlock> {
    blocks
        .iter()
        .filter_map(|block| {
            let (source_id, mesh_edge) = block_key(block, None)?;
            let instance = block.wire.render_instance.as_deref().copied()?;
            let (points, magnitude) = relative_points(block.wire);
            Some(super::super::analytic_slots::NewBlock {
                source_id,
                mesh_edge,
                position: [
                    instance.translation[0] + block.delta[0],
                    instance.translation[1] + block.delta[1],
                    instance.translation[2] + block.delta[2],
                ],
                depth: if mesh_edge {
                    [0.0; 2]
                } else {
                    block.depth_parts(depth_map, block.rank(mesh_edge))
                },
                rank: block.rank(mesh_edge),
                style: wire_look(block.wire),
                points,
                magnitude,
            })
        })
        .collect()
}

/// The rank a group's records carry: its first member's. A member of another
/// rank keeps the difference in its placement's base depth.
pub(super) fn group_rank(group: &[BlockRef<'_>], mesh_edge: bool) -> f32 {
    group.first().map_or(0.0, |first| first.rank(mesh_edge))
}

/// The order to pack `prepared` in, `placed` holding each one's placements.
///
/// The definitions one set of copies draws come out of their expansion one
/// after another, in the order of the block cache's style map, which follows
/// neither their look nor the block's draw order. Each such stretch is packed
/// in the block's draw order: its 3D mesh edges first, which draw at depth 0,
/// behind its lines, then its lines by rank, those of one rank grouped by
/// look and base. The lines of one look the block draws one after another
/// become neighbours, which share a draw ([`BlockDraw::shares_draw_with`]),
/// and a line the block draws between two of another look keeps its place
/// between them. A stretch ends where the copies change, or at a line whose
/// placements hold other depths than the stretch's first line: ranks over
/// other depths do not compare as the depths they draw at. That order decides
/// where depth does not: in previews drawn without it, where depths tie, and
/// where antialiased edges or transparent lines overlap. Elsewhere depth,
/// which every record carries, decides which line covers which.
pub(super) fn pack_order(
    prepared: &[(
        bool,
        Vec<BlockRef<'_>>,
        crate::scene::model::instance_model::RenderInstance,
        std::sync::Arc<BlockGeometryRecords>,
    )],
    placed: &[Vec<BlockWireInstance>],
) -> Vec<usize> {
    let same_copies = |a: usize, b: usize| {
        let ((_, group_a, ..), (_, group_b, ..)) = (&prepared[a], &prepared[b]);
        group_a.len() == group_b.len()
            && group_a
                .iter()
                .zip(group_b)
                .all(|(x, y)| x.named().name == y.named().name)
    };
    // The placements' translations may differ: a nested block drawn from its
    // own expansion measures its placements from another base.
    let same_depths = |a: usize, b: usize| {
        placed[a].len() == placed[b].len()
            && placed[a]
                .iter()
                .zip(&placed[b])
                .all(|(x, y)| x.depth == y.depth)
    };
    let mesh_edge = |index: usize| prepared[index].0;
    // What lines of the same copies and of one rank are grouped by: what
    // they must share to share a draw.
    let look = |index: usize| {
        let (_, _, base, geometry) = &prepared[index];
        (
            bytemuck::bytes_of(&geometry.constant),
            base.translation.map(f64::to_bits),
        )
    };
    let rank = |index: usize| {
        let (mesh_edge, group, ..) = &prepared[index];
        group_rank(group, *mesh_edge)
    };
    let mut order = Vec::with_capacity(prepared.len());
    let mut start = 0;
    while start < prepared.len() {
        // A mesh edge draws at depth 0 in every copy, whatever its stretch.
        let mut first_line = None;
        let mut end = start;
        while end < prepared.len() && same_copies(start, end) {
            if !mesh_edge(end) {
                match first_line {
                    None => first_line = Some(end),
                    Some(first) if !same_depths(first, end) => break,
                    Some(_) => {}
                }
            }
            end += 1;
        }
        let mut stretch: Vec<usize> = (start..end).collect();
        stretch.sort_by(|&a, &b| {
            mesh_edge(b)
                .cmp(&mesh_edge(a))
                .then_with(|| rank(a).total_cmp(&rank(b)))
                .then_with(|| look(a).cmp(&look(b)))
        });
        order.extend(stretch);
        start = end;
    }
    order
}

/// Placements and draw depths relative to the group's first instance.
pub(super) fn block_instances(
    group: &[BlockRef<'_>],
    base: crate::scene::model::instance_model::RenderInstance,
    mesh_edge: bool,
    depth_map: &crate::scene::slot_table::DrawDepthMap,
) -> Vec<BlockWireInstance> {
    let rank = group_rank(group, mesh_edge);
    group
        .iter()
        .filter_map(|block| {
            let instance = block.wire.render_instance.as_deref().copied()?;
            let delta = [
                instance.translation[0] + block.delta[0] - base.translation[0],
                instance.translation[1] + block.delta[1] - base.translation[1],
                instance.translation[2] + block.delta[2] - base.translation[2],
            ];
            let high = delta.map(|value| value as f32);
            Some(BlockWireInstance {
                translation: high,
                translation_low: [
                    (delta[0] - high[0] as f64) as f32,
                    (delta[1] - high[1] as f64) as f32,
                    (delta[2] - high[2] as f64) as f32,
                ],
                depth: if mesh_edge {
                    [0.0; 2]
                } else {
                    block.depth_parts(depth_map, rank)
                },
                linear: block
                    .linear
                    .map_or(IDENTITY_ROWS, |rows| rows.map(|row| row.map(|value| value as f32))),
            })
        })
        .collect()
}
