//! Copies of the block, circle and ellipse uploads, patched in place.

use super::*;

/// The block, circle and ellipse uploads of a slot, the objects that went into
/// them, and the draw-depth generation they were split under.
pub type AnalyticLists = (
    std::sync::Arc<Vec<BlockWireGpu>>,
    std::sync::Arc<Vec<CircleGpu>>,
    std::sync::Arc<Vec<EllipseGpu>>,
    wire_arena::ContributorSet,
    u64,
);

impl Pipeline {
    /// Remember where every reference's analytical instances landed in the
    /// uploads this slot now holds. Without a complete record (or with the
    /// feature off) in-place patching stays disabled until the next full
    /// upload.
    /// GPU copies of this slot's block, circle and ellipse uploads with their
    /// recorded slots pointed at the copies: a slot drawing a content patched
    /// forward from this one's (another viewport scale) patches them in
    /// place instead of rebuilding every block placement (~90 ms).
    pub fn analytic_copy(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Option<AnalyticCopy> {
        let slots = self.analytic_slots.as_ref()?;
        if slots.blocks_id != std::sync::Arc::as_ptr(&self.gpu_block_wires) as usize
            || slots.circles_id != std::sync::Arc::as_ptr(&self.gpu_circles) as usize
            || slots.ellipses_id != std::sync::Arc::as_ptr(&self.gpu_ellipses) as usize
        {
            return None;
        }
        duplicate_analytic(
            device,
            queue,
            AnalyticSource {
                blocks: &self.gpu_block_wires,
                circles: &self.gpu_circles,
                ellipses: &self.gpu_ellipses,
                by_handle: &slots.by_handle,
                block_buffers: &slots.block_buffers,
                shapes: &slots.shapes,
                depth_generation: slots.depth_generation,
                contributors: &self.partition_contributors,
                partition_depth_generation: self.partition_depth_generation,
            },
        )
    }

    /// A viewport borrowing the arena has no placement map of its own.
    /// Share the owner's geometry and copy just the placements it can hide.
    pub(in crate::scene) fn copy_base_placements(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: u64,
        depth: u64,
    ) -> Option<AnalyticCopy> {
        if self.analytic_own || self.analytic_key != key || self.partition_depth_generation != depth
        {
            return None;
        }
        self.analytic_copy(device, queue)
    }

    /// This slot's analytical uploads and their recorded slots, moved out
    /// whole; the slot is left without any.
    pub fn take_analytic(&mut self) -> Option<AnalyticCopy> {
        let slots = self.analytic_slots.take()?;
        if slots.blocks_id != std::sync::Arc::as_ptr(&self.gpu_block_wires) as usize
            || slots.circles_id != std::sync::Arc::as_ptr(&self.gpu_circles) as usize
            || slots.ellipses_id != std::sync::Arc::as_ptr(&self.gpu_ellipses) as usize
        {
            return None;
        }
        self.analytic_key = u64::MAX;
        self.analytic_own = false;
        Some(AnalyticCopy {
            blocks: std::mem::take(&mut self.gpu_block_wires),
            circles: std::mem::take(&mut self.gpu_circles),
            ellipses: std::mem::take(&mut self.gpu_ellipses),
            by_handle: slots.by_handle,
            block_buffers: slots.block_buffers,
            shapes: slots.shapes,
            depth_generation: slots.depth_generation,
            contributors: std::mem::take(&mut self.partition_contributors),
            partition_depth_generation: self.partition_depth_generation,
        })
    }

    /// Hide `hidden`'s placements in this slot's analytical uploads, written
    /// in place as a patch hides an erased object. The number of references
    /// hidden, or why the uploads could not be written.
    pub fn hide_analytic(
        &self,
        queue: &wgpu::Queue,
        hidden: &rustc_hash::FxHashSet<document::Handle>,
    ) -> Result<usize, &'static str> {
        let slots = self.analytic_slots.as_ref().ok_or("no recorded slots")?;
        let none = analytic_slots::Contribution { blocks: &[], circles: &[], ellipses: &[] };
        let mut edits = Vec::new();
        let mut references = 0;
        for handle in hidden {
            let Some(old) = slots.by_handle.get(handle) else {
                continue;
            };
            match analytic_slots::plan_reference(Some(old), &none, &slots.shapes) {
                analytic_slots::Outcome::Edits(mut more) => {
                    references += 1;
                    edits.append(&mut more);
                }
                analytic_slots::Outcome::Unchanged => {}
                analytic_slots::Outcome::Rebuild(reason) => return Err(reason),
            }
        }
        slots.apply(queue, &edits)?;
        Ok(references)
    }

    /// Take an [`AnalyticCopy`] as this slot's own uploads.
    pub fn install_analytic_copy(&mut self, copy: AnalyticCopy) {
        self.gpu_block_wires = copy.blocks;
        self.gpu_circles = copy.circles;
        self.gpu_ellipses = copy.ellipses;
        self.partition_contributors = copy.contributors;
        self.partition_depth_generation = copy.partition_depth_generation;
        self.analytic_slots = Some(analytic_slots::AnalyticSlots {
            by_handle: copy.by_handle,
            block_buffers: copy.block_buffers,
            shapes: copy.shapes,
            circle_buffer: self.gpu_circles.first().map(|gpu| gpu.instance_buffer.clone()),
            ellipse_buffer: self.gpu_ellipses.first().map(|gpu| gpu.instance_buffer.clone()),
            blocks_id: std::sync::Arc::as_ptr(&self.gpu_block_wires) as usize,
            circles_id: std::sync::Arc::as_ptr(&self.gpu_circles) as usize,
            ellipses_id: std::sync::Arc::as_ptr(&self.gpu_ellipses) as usize,
            depth_generation: copy.depth_generation,
        });
    }

    pub fn record_analytic_slots(
        &mut self,
        blocks: Option<wire_gpu::BlockTracking>,
        circles: Vec<(document::Handle, analytic_slots::CurveSlot)>,
        ellipses: Vec<(document::Handle, analytic_slots::CurveSlot)>,
        depth_generation: u64,
    ) {
        self.analytic_slots = None;
        let Some(blocks) = blocks.filter(|_| analytic_slots::enabled()) else {
            return;
        };
        if self.gpu_circles.len() > 1 || self.gpu_ellipses.len() > 1 {
            return;
        }
        let mut by_handle: rustc_hash::FxHashMap<document::Handle, analytic_slots::HandleSlots> =
            rustc_hash::FxHashMap::default();
        for (handle, slot) in blocks.slots {
            by_handle.entry(handle).or_default().blocks.push(slot);
        }
        for (handle, slot) in circles {
            by_handle.entry(handle).or_default().circles.push(slot);
        }
        for (handle, slot) in ellipses {
            by_handle.entry(handle).or_default().ellipses.push(slot);
        }
        self.analytic_slots = Some(analytic_slots::AnalyticSlots {
            by_handle,
            block_buffers: blocks.buffers,
            shapes: blocks.shapes,
            circle_buffer: self
                .gpu_circles
                .first()
                .map(|gpu| gpu.instance_buffer.clone()),
            ellipse_buffer: self
                .gpu_ellipses
                .first()
                .map(|gpu| gpu.instance_buffer.clone()),
            blocks_id: std::sync::Arc::as_ptr(&self.gpu_block_wires) as usize,
            circles_id: std::sync::Arc::as_ptr(&self.gpu_circles) as usize,
            ellipses_id: std::sync::Arc::as_ptr(&self.gpu_ellipses) as usize,
            depth_generation,
        });
    }

    /// Apply an edit patch to the analytical uploads by overwriting the
    /// changed references' instances. `Err` names why that was not possible,
    /// and nothing was written.
    pub fn patch_analytic_in_place(
        &mut self,
        queue: &wgpu::Queue,
        patch: &crate::scene::WireGpuPatch,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        depth_generation: u64,
    ) -> Result<usize, &'static str> {
        let Some(slots) = self.analytic_slots.as_ref() else {
            return Err("no recorded slots");
        };
        if slots.depth_generation != depth_generation {
            return Err("draw order was relabelled");
        }
        if slots.blocks_id != std::sync::Arc::as_ptr(&self.gpu_block_wires) as usize
            || slots.circles_id != std::sync::Arc::as_ptr(&self.gpu_circles) as usize
            || slots.ellipses_id != std::sync::Arc::as_ptr(&self.gpu_ellipses) as usize
        {
            return Err("uploads were replaced");
        }
        let mut edits = Vec::new();
        for &(handle, _) in patch.changes.iter() {
            let run = patch
                .runs
                .get(&handle)
                .map(|wires| wires.as_slice())
                .unwrap_or(&[]);
            let part = wire_arena::partition_run(run, depth_map);
            let blocks = wire_gpu::new_blocks(&part.instanced, depth_map);
            let contribution = analytic_slots::Contribution {
                blocks: &blocks,
                circles: &part.circle_instances,
                ellipses: &part.ellipse_instances,
            };
            match analytic_slots::plan_reference(
                slots.by_handle.get(&handle),
                &contribution,
                &slots.shapes,
            ) {
                analytic_slots::Outcome::Unchanged => {}
                analytic_slots::Outcome::Edits(mut more) => edits.append(&mut more),
                analytic_slots::Outcome::Rebuild(reason) => return Err(reason),
            }
        }
        slots.apply(queue, &edits)?;
        Ok(edits.len())
    }
}

/// [`Pipeline::analytic_copy`].
pub struct AnalyticCopy {
    pub(super) blocks: std::sync::Arc<Vec<BlockWireGpu>>,
    pub(super) circles: std::sync::Arc<Vec<CircleGpu>>,
    pub(super) ellipses: std::sync::Arc<Vec<EllipseGpu>>,
    pub(super) by_handle: rustc_hash::FxHashMap<document::Handle, analytic_slots::HandleSlots>,
    pub(super) block_buffers: Vec<wgpu::Buffer>,
    pub(super) shapes: Vec<Vec<[f32; 3]>>,
    pub(super) depth_generation: u64,
    pub(super) contributors: wire_arena::ContributorSet,
    pub(super) partition_depth_generation: u64,
}

impl AnalyticCopy {
    /// GPU copies of these uploads' placements, drawing the same geometry.
    pub fn duplicate(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Option<AnalyticCopy> {
        duplicate_analytic(
            device,
            queue,
            AnalyticSource {
                blocks: &self.blocks,
                circles: &self.circles,
                ellipses: &self.ellipses,
                by_handle: &self.by_handle,
                block_buffers: &self.block_buffers,
                shapes: &self.shapes,
                depth_generation: self.depth_generation,
                contributors: &self.contributors,
                partition_depth_generation: self.partition_depth_generation,
            },
        )
    }

    /// The uploads themselves, for a slot that draws them unchanged.
    pub fn lists(&self) -> AnalyticLists {
        (
            std::sync::Arc::clone(&self.blocks),
            std::sync::Arc::clone(&self.circles),
            std::sync::Arc::clone(&self.ellipses),
            self.contributors.clone(),
            self.partition_depth_generation,
        )
    }
}

/// What [`duplicate_analytic`] copies: a slot's analytical uploads and where
/// their placements were recorded.
struct AnalyticSource<'a> {
    blocks: &'a [BlockWireGpu],
    circles: &'a [CircleGpu],
    ellipses: &'a [EllipseGpu],
    by_handle: &'a rustc_hash::FxHashMap<document::Handle, analytic_slots::HandleSlots>,
    block_buffers: &'a [wgpu::Buffer],
    shapes: &'a [Vec<[f32; 3]>],
    depth_generation: u64,
    contributors: &'a wire_arena::ContributorSet,
    partition_depth_generation: u64,
}

/// A view's copy of the base's block, circle and ellipse placements with the
/// objects it hides left out, held weakly by the pipeline for the other views
/// hiding the same objects (`MultiPipeline::hidden_placements`).
pub(in crate::scene) struct HiddenPlacements {
    pub(super) blocks: std::sync::Weak<Vec<BlockWireGpu>>,
    pub(super) circles: std::sync::Weak<Vec<CircleGpu>>,
    pub(super) ellipses: std::sync::Weak<Vec<EllipseGpu>>,
    pub(super) contributors: wire_arena::ContributorSet,
    pub(super) partition_depth_generation: u64,
}

impl HiddenPlacements {
    /// The copy `slot` draws.
    pub(in crate::scene) fn of(slot: &Pipeline) -> Self {
        Self {
            blocks: std::sync::Arc::downgrade(&slot.gpu_block_wires),
            circles: std::sync::Arc::downgrade(&slot.gpu_circles),
            ellipses: std::sync::Arc::downgrade(&slot.gpu_ellipses),
            contributors: slot.partition_contributors.clone(),
            partition_depth_generation: slot.partition_depth_generation,
        }
    }

    /// The copy while a slot still draws it.
    pub(in crate::scene) fn upgrade(&self) -> Option<AnalyticLists> {
        Some((
            self.blocks.upgrade()?,
            self.circles.upgrade()?,
            self.ellipses.upgrade()?,
            self.contributors.clone(),
            self.partition_depth_generation,
        ))
    }
}

/// GPU copies of `source`'s instance buffers, with its recorded slots pointed
/// at the copies. The block geometry and constants stay shared.
fn duplicate_analytic(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    source: AnalyticSource<'_>,
) -> Option<AnalyticCopy> {
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("analytic.duplicate"),
    });
    // A buffer hashes and compares by its id, which never changes.
    #[allow(clippy::mutable_key_type)]
    let mut copies: rustc_hash::FxHashMap<wgpu::Buffer, wgpu::Buffer> = rustc_hash::FxHashMap::default();
    let mut copy = |buf: &wgpu::Buffer| -> Option<wgpu::Buffer> {
        if let Some(done) = copies.get(buf) {
            return Some(done.clone());
        }
        if !buf.usage().contains(wgpu::BufferUsages::COPY_SRC) {
            return None;
        }
        let new = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("analytic.copy"),
            size: buf.size(),
            usage: buf.usage(),
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(buf, 0, &new, 0, buf.size());
        copies.insert(buf.clone(), new.clone());
        Some(new)
    };
    let mut arenas: rustc_hash::FxHashMap<usize, std::sync::Arc<wire_gpu::BlockArena>> =
        rustc_hash::FxHashMap::default();
    let mut blocks = Vec::with_capacity(source.blocks.len());
    for gpu in source.blocks.iter() {
        let key = std::sync::Arc::as_ptr(&gpu.arena) as usize;
        let arena = match arenas.get(&key) {
            Some(arena) => std::sync::Arc::clone(arena),
            None => {
                let instance_buffer = copy(&gpu.arena.instance_buffer)?;
                let runs = gpu.arena.runs.as_ref();
                let arena = std::sync::Arc::new(wire_gpu::BlockArena {
                    vertex_buffer: gpu.arena.vertex_buffer.clone(),
                    runs: runs.map(|runs| runs.with_placements(device, &instance_buffer)),
                    instance_buffer,
                    bind_group: std::sync::Arc::clone(&gpu.arena.bind_group),
                    bytes: gpu.arena.bytes,
                    // Same records, own placements: the same levels.
                    lod: gpu.arena.lod.clone(),
                    draw_bounds: None,
                });
                arenas.insert(key, std::sync::Arc::clone(&arena));
                arena
            }
        };
        blocks.push(BlockWireGpu { arena, ..gpu.clone() });
    }
    let circles = source
        .circles
        .iter()
        .map(|gpu| {
            Some(CircleGpu {
                instance_buffer: copy(&gpu.instance_buffer)?,
                instance_count: gpu.instance_count,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let ellipses = source
        .ellipses
        .iter()
        .map(|gpu| {
            Some(EllipseGpu {
                instance_buffer: copy(&gpu.instance_buffer)?,
                instance_count: gpu.instance_count,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let block_buffers = source
        .block_buffers
        .iter()
        .map(&mut copy)
        .collect::<Option<Vec<_>>>()?;
    queue.submit([encoder.finish()]);
    Some(AnalyticCopy {
        blocks: std::sync::Arc::new(blocks),
        circles: std::sync::Arc::new(circles),
        ellipses: std::sync::Arc::new(ellipses),
        by_handle: source.by_handle.clone(),
        block_buffers,
        shapes: source.shapes.to_vec(),
        depth_generation: source.depth_generation,
        contributors: source.contributors.clone(),
        partition_depth_generation: source.partition_depth_generation,
    })
}
