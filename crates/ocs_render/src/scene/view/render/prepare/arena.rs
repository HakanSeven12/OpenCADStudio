//! The arena and the uploads a view takes over from another slot, instead of
//! building its own.

use super::*;
use crate::scene::pipeline::{wire_arena, SharedText};
use crate::scene::pipeline::wipeout_gpu::WipeoutGpu;

impl ViewTurn<'_> {
    /// A storage slot showing content an earlier viewport of this frame
    /// already holds an arena for draws that arena, culled for its own
    /// camera: twelve viewports of one model used to upload twelve full
    /// copies of it (1.4 GB) and build each on the first frame.
    pub(super) fn arena_owner_slot(&self, pipeline: &MultiPipeline) -> Option<usize> {
        let Self { vp, index: i, slots, arena_content, .. } = *self;
        if crate::scene::wire_gpu_patch_enabled()
            && pipeline.inners[slots[i]].wire_const_bgl.is_some()
        {
            earlier_arena_owner(
                self.earlier
                    .iter()
                    .zip(&slots[..i])
                    .map(|(other, &slot)| (arena_content_of(other), slot)),
                arena_content,
                |slot| {
                    let owner = &pipeline.inners[slot];
                    !owner.wire_borrowed
                        && owner.wire_arena_id == arena_content
                        && owner.wire_const_bgl.is_some()
                },
            )
                // Or a slot no viewport draws this frame that still holds
                // it: the Model view's while a sheet is shown, now that
                // both draw one set. Building a second copy cost ~100 ms
                // and its memory on the first switch.
                .or_else(|| {
                    let slot = slots[i];
                    (pipeline.inners[slot].wire_arena_id != arena_content)
                        .then(|| {
                            (0..pipeline.inners.len()).find(|&other| {
                                let owner = &pipeline.inners[other];
                                other != slot
                                    && !slots[..i].contains(&other)
                                    && !owner.wire_borrowed
                                    && owner.wire_arena_id == arena_content
                                    && owner.wire_arena_depth_generation == vp.draw_depth_generation
                                    && owner.wire_arena.is_some()
                                    && owner.wire_const_bgl.is_some()
                            })
                        })
                        .flatten()
                })
        } else {
            None
        }
    }

    /// Content patched from a base another slot holds (the model at
    /// another viewport scale): copy that arena on the GPU and let the
    /// patch bring it forward, instead of packing and uploading every
    /// wire again (~220 ms for a large model).
    pub(super) fn adopt_base_arena(&self, pipeline: &mut MultiPipeline, owner_slot: Option<usize>) {
        let Self { vp, index: i, slots, arena_content, arena_patch, .. } = *self;
        if owner_slot.is_some() || !crate::scene::wire_gpu_patch_enabled() {
            return;
        }
        let Some((base, _)) = arena_patch else {
            return;
        };
        let slot = slots[i];
        let target = &pipeline.inners[slot];
        let bgl = target.wire_const_bgl.clone().filter(|_| {
            target.wire_arena_id != *base
                && target.wire_arena_id != arena_content
                && target.cached_arena_id != arena_content
        });
        let donor = bgl.as_ref().and_then(|_| {
            (0..pipeline.inners.len()).find(|&other| {
                let donor = &pipeline.inners[other];
                other != slot
                    && !donor.wire_borrowed
                    && donor.wire_arena_id == *base
                    && donor.wire_arena_depth_generation == vp.draw_depth_generation
                    && donor.wire_arena.is_some()
                    && donor.wire_arena_fallback_kind.is_none()
            })
        });
        // A donor no viewport draws this frame (the Model view's
        // slot while a sheet is shown) hands its arena over
        // instead: a copy left a stale full arena behind it.
        if let Some(donor) = donor.filter(|donor| bgl.is_some() && !slots.contains(donor)) {
            hand_arena_over(pipeline, donor, slot, *base, vp.draw_depth_generation);
        } else if let (Some(bgl), Some(donor)) = (bgl, donor) {
            let started = crate::perf::enabled().then(iced::time::Instant::now);
            self.copy_arena(pipeline, donor, *base, &bgl);
            if let Some(started) = started {
                crate::perf_record!(
                    "[perf] arena-duplicate {:.1}ms base={base} from_slot={donor}",
                    crate::perf::elapsed_ms(Some(started))
                );
            }
        }
    }

    /// Copy the arena of slot `donor`, which holds the content `base`, into
    /// this view's slot, for the patch to bring forward.
    fn copy_arena(&self, pipeline: &mut MultiPipeline, donor: usize, base: u64, bgl: &iced::wgpu::BindGroupLayout) {
        let Self { device, queue, vp, arena_patch, .. } = *self;
        let slot = self.slots[self.index];
        let source = &pipeline.inners[donor];
        let copy = source
            .wire_arena
            .as_ref()
            .and_then(|arena| arena.duplicate(device, queue, bgl));
        // The mesh-edge arena goes along, so both patch forward.
        let mesh = match source.wire_arena_mesh.as_ref() {
            Some(arena) => arena.duplicate(device, queue, bgl).map(Some),
            None => Some(None),
        };
        // Its block, circle and ellipse uploads are the base's
        // too when the patch reaches none of them: drawn from
        // the same buffers, never written through this slot
        // (no recorded slots), rebuilt here once touched.
        let shared_analytic = !source.analytic_own && arena_patch.is_some_and(|(_, patch)| {
            patch.changes.iter().all(|(handle, _)| {
                !source.partition_contributors.contains(handle)
                    && !patch.runs.get(handle).is_some_and(|run| {
                        run.iter().any(wire_arena::feeds_analytical_uploads)
                    })
            })
        }) && source.partition_depth_generation == vp.draw_depth_generation;
        let analytic = shared_analytic.then(|| {
            (
                std::sync::Arc::clone(&source.gpu_block_wires),
                std::sync::Arc::clone(&source.gpu_circles),
                std::sync::Arc::clone(&source.gpu_ellipses),
                source.partition_contributors.clone(),
                source.partition_depth_generation,
                std::sync::Arc::clone(&source.wire_handle_index),
            )
        });
        // Touched: copies of them, which the patch then writes.
        let analytic_copy = (!shared_analytic
            && !source.analytic_own
            && source.partition_depth_generation == vp.draw_depth_generation)
            .then(|| source.analytic_copy(device, queue))
            .flatten()
            .map(|copy| (copy, std::sync::Arc::clone(&source.wire_handle_index)));
        if let (Some(copy), Some(mesh)) = (copy, mesh) {
            let target = &mut pipeline.inners[slot];
            target.wire_arena = Some(copy);
            target.wire_arena_mesh = mesh;
            target.wire_arena_fallback_kind = None;
            target.wire_arena_id = base;
            target.wire_arena_depth_generation = vp.draw_depth_generation;
            target.wire_borrowed = false;
            match analytic {
                Some((blocks, circles, ellipses, contributors, depth, index)) => {
                    target.gpu_block_wires = blocks;
                    target.gpu_circles = circles;
                    target.gpu_ellipses = ellipses;
                    target.partition_contributors = contributors;
                    target.partition_depth_generation = depth;
                    target.analytic_slots = None;
                    target.wire_handle_index = index;
                }
                None => match analytic_copy {
                    Some((copy, index)) => {
                        target.install_analytic_copy(copy);
                        target.wire_handle_index = index;
                    }
                    None => target.wire_arena_adopted = true,
                },
            }
        }
    }

    /// A base-drawing slot whose arena owner freezes layers builds its
    /// block, circle and ellipse uploads from the base: take them from
    /// a slot that already did, instead of one copy per viewport.
    pub(super) fn take_base_analytic(&self, pipeline: &mut MultiPipeline) {
        let Self { index: i, slots, .. } = *self;
        if self.base.as_ref().is_none_or(|(base, _)| base.hidden.is_some()) {
            return;
        }
        let want = self.base_analytic_key();
        let slot = slots[i];
        if pipeline.inners[slot].analytic_key != want {
            let donor = (0..pipeline.inners.len()).find(|&other| {
                other != slot
                    && !pipeline.inners[other].analytic_own
                    && pipeline.inners[other].analytic_key == want
            });
            let stored = pipeline
                .analytic_base
                .as_ref()
                .filter(|(key, _)| donor.is_none() && *key == want)
                .map(|(_, uploads)| uploads.lists());
            if let Some(lists) = stored {
                let target = &mut pipeline.inners[slot];
                (
                    target.gpu_block_wires,
                    target.gpu_circles,
                    target.gpu_ellipses,
                    target.partition_contributors,
                    target.partition_depth_generation,
                ) = lists;
                target.analytic_slots = None;
                target.analytic_key = want;
                target.analytic_own = false;
            } else if let Some(donor) = donor {
                let source = &pipeline.inners[donor];
                let lists = (
                    Arc::clone(&source.gpu_block_wires),
                    Arc::clone(&source.gpu_circles),
                    Arc::clone(&source.gpu_ellipses),
                    source.partition_contributors.clone(),
                    source.partition_depth_generation,
                );
                let target = &mut pipeline.inners[slot];
                (
                    target.gpu_block_wires,
                    target.gpu_circles,
                    target.gpu_ellipses,
                    target.partition_contributors,
                    target.partition_depth_generation,
                ) = lists;
                target.analytic_slots = None;
                target.analytic_key = want;
                target.analytic_own = false;
            }
        }
    }

    /// Another viewport of this frame uploaded this very fill set:
    /// share its buffers (ten same-scale viewports uploaded 2967
    /// hatches each, ~12 ms apiece, when only the wire owner counted).
    pub(super) fn share_hatches(&self, pipeline: &mut MultiPipeline) -> bool {
        let Self { device, queue, vp, index: i, slots, .. } = *self;
        let slot = slots[i];
        let target = &pipeline.inners[slot];
        let stale = target.cached_fill_mode != vp.fill_mode
            || target
                .cached_hatch_source
                .as_ref()
                .is_none_or(|source| !Arc::ptr_eq(source, &vp.hatches));
        let donor = stale
            .then(|| {
                slots[..i].iter().copied().find(|&other| {
                    let owner = &pipeline.inners[other];
                    other != slot
                        && owner.cached_fill_mode == vp.fill_mode
                        && owner
                            .cached_hatch_source
                            .as_ref()
                            .is_some_and(|source| Arc::ptr_eq(source, &vp.hatches))
                })
            })
            .flatten();
        donor.is_some_and(|donor| {
            let (target, owner) = slot_and_owner(&mut pipeline.inners, slot, Some(donor));
            owner.is_some_and(|owner| target.share_hatches_from(device, queue, owner))
        })
    }

    /// Another viewport of this frame uploaded this very text over this
    /// arena, though not the one whose arena this view draws: viewports
    /// freezing the same layers show the same text, whichever layers
    /// the first viewport freezes.
    pub(super) fn text_donor(&self, pipeline: &MultiPipeline, owner_slot: Option<usize>) -> Option<SharedText> {
        let Self { vp, index: i, slots, arena_content, .. } = *self;
        let target = &pipeline.inners[slots[i]];
        let stale = target.cached_arena_id != arena_content
            || target
                .cached_text_source
                .as_ref()
                .is_none_or(|source| !Arc::ptr_eq(source, &vp.text_verts));
        stale
            .then(|| {
                slots[..i].iter().copied().find(|&other| {
                    let donor = &pipeline.inners[other];
                    other != slots[i]
                        && Some(other) != owner_slot
                        && donor.cached_arena_id == arena_content
                        && donor
                            .cached_text_source
                            .as_ref()
                            .is_some_and(|source| Arc::ptr_eq(source, &vp.text_verts))
                })
            })
            .flatten()
            .map(|donor| pipeline.inners[donor].text_buffers())
    }

    /// Another viewport of this frame uploaded this very wipeout set
    /// (and fill mode): draw its buffers.
    pub(super) fn wipeout_donor(&self, pipeline: &MultiPipeline) -> Option<Arc<Vec<WipeoutGpu>>> {
        let Self { vp, index: i, slots, .. } = *self;
        let target = &pipeline.inners[slots[i]];
        let stale = target.cached_fill_mode != vp.fill_mode
            || target
                .cached_wipeout_source
                .as_ref()
                .is_none_or(|source| !Arc::ptr_eq(source, &vp.wipeout_hatches));
        stale
            .then(|| {
                slots[..i].iter().copied().find(|&other| {
                    let owner = &pipeline.inners[other];
                    other != slots[i]
                        && owner.cached_fill_mode == vp.fill_mode
                        && owner
                            .cached_wipeout_source
                            .as_ref()
                            .is_some_and(|source| Arc::ptr_eq(source, &vp.wipeout_hatches))
                })
            })
            .flatten()
            .map(|donor| pipeline.inners[donor].wipeout_buffers())
    }
}

/// Move the arena of slot `donor`, which holds the content `base`, and the
/// uploads built from it to `slot`.
fn hand_arena_over(pipeline: &mut MultiPipeline, donor: usize, slot: usize, base: u64, depth_generation: u64) {
    let source = &mut pipeline.inners[donor];
    let arena = source.wire_arena.take();
    let mesh = source.wire_arena_mesh.take();
    let blocks = std::mem::take(&mut source.gpu_block_wires);
    let circles = std::mem::take(&mut source.gpu_circles);
    let ellipses = std::mem::take(&mut source.gpu_ellipses);
    let contributors = std::mem::take(&mut source.partition_contributors);
    let analytic_slots = source.analytic_slots.take();
    let handle_index = std::mem::take(&mut source.wire_handle_index);
    let (depth, key, own) =
        (source.partition_depth_generation, source.analytic_key, source.analytic_own);
    source.wire_arena_id = u64::MAX;
    source.cached_arena_id = u64::MAX;
    source.cached_wire_id = u64::MAX;
    source.analytic_key = u64::MAX;
    // Its ranges over the arena would keep it alive after
    // the new owner rebuilds it, as long as the donor
    // keeps its uploads off the canvas.
    source.forget_arena_ranges();
    let target = &mut pipeline.inners[slot];
    target.wire_arena = arena;
    target.wire_arena_mesh = mesh;
    target.wire_arena_fallback_kind = None;
    target.wire_arena_id = base;
    target.wire_arena_depth_generation = depth_generation;
    target.wire_borrowed = false;
    target.gpu_block_wires = blocks;
    target.gpu_circles = circles;
    target.gpu_ellipses = ellipses;
    target.partition_contributors = contributors;
    target.partition_depth_generation = depth;
    target.analytic_slots = analytic_slots;
    target.analytic_key = key;
    target.analytic_own = own;
    target.wire_handle_index = handle_index;
    if crate::perf::enabled() {
        crate::perf_record!("[perf] arena-handover base={base} from_slot={donor}");
    }
}
