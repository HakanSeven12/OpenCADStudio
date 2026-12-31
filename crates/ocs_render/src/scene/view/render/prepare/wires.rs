//! The wires of a view and its solids: the persistent arena, patched where the
//! drawing changed, and the shared buffers of the views without one.

use super::*;
use crate::scene::pipeline::wire_arena::{self, PersistentWireArena as WireArena};
use crate::scene::pipeline::{ArenaPatch, Pipeline, WireGpu};
use crate::scene::WireGpuPatch;

/// The wires of each changed object that go into one of the arenas.
type ChangedRuns<'a> = rustc_hash::FxHashMap<Handle, Vec<&'a WireModel>>;

/// What became of a slot's wire arena.
#[derive(Default)]
struct ArenaUpload {
    /// The arena holds the view's content.
    served: bool,
    /// It was patched, not built.
    patched: bool,
}

impl ViewTurn<'_> {
    /// Bring the slot's wires to the view's content: borrowed from the slot
    /// that holds them, patched, or uploaded.
    pub(super) fn upload_wires(
        &self,
        inner: &mut Pipeline,
        arena_owner: Option<&Pipeline>,
        shared: &mut SharedUploads<'_>,
        set: &ViewSet,
    ) {
        let Self { device, queue, vp, headless, arena_content, arena_patch, .. } = *self;
        let split_upload = !headless
            && inner.cached_wire_id == u64::MAX
            && set.wires.len() >= 100_000
            && split_cold_upload_enabled(device);
        if split_upload {
            // Retire copies for fills and glyphs while the CPU packs the
            // wire arena. The first draw still uses the same resources.
            queue.submit([]);
            self.memory_stage("after-text-submit");
        }
        if let Some(owner) = arena_owner.filter(|_| arena_content != inner.cached_arena_id) {
            self.borrow_arena(inner, owner);
            return;
        }
        if arena_content == inner.cached_arena_id {
            return;
        }
        inner.wire_borrowed = false;
        // Persistent per-entity wire arena (OCS_WIRE_GPU_PATCH): patch
        // just the changed entities' instance slabs instead of rebuilding
        // the whole wire buffer. Only for the scissor-free, mesh-free
        // (single-batch) Model set; scissored paper viewports and mixed
        // 2D/3D sets fall through to the shared batched path below.
        let mut arena = ArenaUpload::default();
        let perf = crate::perf::enabled();
        let started = iced::time::Instant::now();
        // Storage arenas preserve the existing per-slot fast path.
        // Packed arenas start only after the first edit (cold-open keeps
        // the exact-sized shared buffer), and one slot owns each shared
        // content id so split panes do not duplicate 1.5× headroom.
        let packed_arena_owner = self
            .earlier
            .iter()
            .all(|other| arena_content_of(other) != arena_content);
        let use_wire_arena = crate::scene::wire_gpu_patch_enabled()
            && (inner.wire_const_bgl.is_some()
                || ((arena_patch.is_some() || inner.wire_arena_id != u64::MAX)
                    && packed_arena_owner));
        if use_wire_arena {
            arena = self.upload_arena(inner, shared, set, split_upload);
        } else if inner.wire_const_bgl.is_none() {
            // This packed slot is no longer the owner of its shared
            // content. Drop stale arena state before the shared-cache
            // buffer is installed; otherwise the camera-cull refresh
            // below could resurrect its old draw ranges.
            drop_arena(inner);
        }
        if !arena.served {
            self.share_wire_buffers(inner, shared, set);
        }
        inner.cached_wire_id = vp.wire_content_id;
        inner.cached_arena_id = arena_content;
        if perf {
            let gi: u32 = inner.gpu_wires.iter().map(|w| w.instance_count).sum();
            let bi: u32 = inner.gpu_block_wires.iter().map(|w| w.instance_count).sum();
            let outcome = if !arena.served {
                "shared-fullupload"
            } else if arena.patched {
                "arena-patch"
            } else if inner.wire_arena_fallback_kind.is_some() {
                "arena-hybrid"
            } else {
                "arena-build"
            };
            crate::perf_record!(
                "[perf] wire {:>7.1}ms  {:<18} wires={} gpu_instances={} block_instances={}",
                started.elapsed().as_secs_f64() * 1000.0,
                outcome,
                set.wires.len(),
                gi,
                bi,
            );
        }
    }

    /// Draw the arena of `owner`, which holds this view's content.
    fn borrow_arena(&self, inner: &mut Pipeline, owner: &Pipeline) {
        let Self { vp, arena_content, .. } = *self;
        // Borrow the owner's buffers; its own arena would be a copy.
        inner.wire_arena = None;
        inner.wire_arena_mesh = None;
        inner.wire_arena_fallback = std::sync::Arc::clone(&owner.wire_arena_fallback);
        inner.wire_arena_fallback_kind = owner.wire_arena_fallback_kind;
        inner.wire_arena_fallback_handles.clear();
        inner.wire_arena_id = u64::MAX;
        // A frozen-layer view's uploads are its own: built below
        // from the base instead.
        if owner.analytic_own {
            // Keep this slot's own base uploads (shared from another
            // slot drawing the base, see the top of the loop).
            if inner.analytic_own {
                inner.analytic_key = u64::MAX;
            }
        } else {
            inner.gpu_block_wires = std::sync::Arc::clone(&owner.gpu_block_wires);
            inner.gpu_circles = std::sync::Arc::clone(&owner.gpu_circles);
            inner.gpu_ellipses = std::sync::Arc::clone(&owner.gpu_ellipses);
            inner.analytic_key = owner.analytic_key;
        }
        inner.analytic_own = false;
        inner.wire_handle_index = std::sync::Arc::clone(&owner.wire_handle_index);
        inner.wire_cull_key = (u64::MAX, 0, 0, 0);
        inner.wire_borrowed = true;
        inner.cached_wire_id = vp.wire_content_id;
        inner.cached_arena_id = arena_content;
        if crate::perf::enabled() {
            crate::perf_record!("[perf] wire arena-borrow content_id={}", vp.wire_content_id);
        }
    }

    /// Patch the slot's own arena to the view's content, or build it.
    fn upload_arena(
        &self,
        inner: &mut Pipeline,
        shared: &mut SharedUploads<'_>,
        set: &ViewSet,
        split_upload: bool,
    ) -> ArenaUpload {
        let Self { queue, vp, arena_content, arena_patch, index: i, .. } = *self;
        let clip_size = self.placement.size;
        let draw_depths = &set.draw_depths;
        let perf = crate::perf::enabled();
        let adopted = self.adopt_pooled_arena(inner, shared);
        // The patch the held arena can take.
        // A full draw-depth rebuild moves every label, which a patch
        // of the changed entities alone would leave stale.
        let base_patch = arena_patch
            .filter(|(base, patch)| {
                inner.wire_arena_depth_generation == vp.draw_depth_generation
                    && inner.wire_arena_id == *base
                    && !patch.changes.is_empty()
            })
            .map(|(_, patch)| patch);
        let patch = arena_patch.map(|(_, patch)| patch);
        if perf {
            crate::perf_record!(
                "[perf] arena-base ok={} held={} patch={:?} changes={} index={i} based={}",
                base_patch.is_some(),
                inner.wire_arena_id,
                arena_patch.map(|(base, _)| *base),
                patch.map_or(0, |p| p.changes.len()),
                vp.arena_base.is_some(),
            );
        }

        let (regular_changed, mesh_changed) = changed_runs(patch);
        let fallback_touched = |mesh_edge: bool| {
            patch.is_none_or(|patch| {
                patch.changes.iter().any(|(handle, _)| {
                    inner.wire_arena_fallback_handles.contains(handle)
                        || if mesh_edge {
                            mesh_changed.get(handle).is_some_and(|run| !run.is_empty())
                        } else {
                            regular_changed
                                .get(handle)
                                .is_some_and(|run| !run.is_empty())
                        }
                })
            })
        };
        // Snapshot before any arena allocation, so a rejected
        // upload cannot claim this content id below.
        let arena_errors_before = crate::scene::pipeline::gpu_errors_seen();
        // The retained ranges belong to this exact patch base and camera.
        // Limit validation to small edits so bulk changes take one scan.
        let mut reuse_cull = arena_patch.and_then(|(base, patch)| {
            if base_patch.is_none()
                || patch.changes.len() > 64
                || inner.wire_cull_key
                    != (*base, camera_view_key(vp), clip_size.width, clip_size.height)
            {
                return None;
            }
            // Refitting projection depth can leave the camera generation unchanged.
            let view = wire_arena::WireCullView::new(
                vp.uniforms.view_rot,
                self.eye(),
                clip_size.width,
                clip_size.height,
            );
            (inner.wire_cull_view == Some(view)).then_some(view)
        });
        let edit = base_patch.map(|patch| ArenaPatch {
            changes: &patch.changes,
            runs: &regular_changed,
            new_handles_are_suffix: patch.new_handles_are_suffix,
            preserve_hidden: patch.preserve_hidden,
            depth_map: draw_depths,
        });
        let reg_ok = edit.is_some_and(|patch| {
            if let Some(arena) = inner.wire_arena.as_mut() {
                arena.patch(queue, patch, &mut reuse_cull)
            } else {
                inner.wire_arena_fallback_kind == Some(false)
                    && !fallback_touched(false)
            }
        });
        let mesh_ok = edit.is_some_and(|patch| {
            if let Some(arena) = inner.wire_arena_mesh.as_mut() {
                let patch = ArenaPatch { runs: &mesh_changed, ..patch };
                arena.patch(queue, patch, &mut reuse_cull)
            } else {
                inner.wire_arena_fallback_kind == Some(true) && !fallback_touched(true)
            }
        });
        if !reg_ok || !mesh_ok {
            self.rebuild_arenas(inner, shared, set, reg_ok, mesh_ok);
        }
        let patched = reg_ok && mesh_ok;

        let regular_ready =
            inner.wire_arena.is_some() || inner.wire_arena_fallback_kind == Some(false);
        let mesh_ready = inner.wire_arena_mesh.is_some()
            || inner.wire_arena_fallback_kind == Some(true);
        if !regular_ready
            || !mesh_ready
            || (inner.wire_arena.is_none() && inner.wire_arena_mesh.is_none())
        {
            drop_arena(inner);
            return ArenaUpload { served: false, patched };
        }
        if patched
            && reuse_cull.is_some()
            && crate::scene::pipeline::gpu_errors_seen() == arena_errors_before
        {
            inner.wire_cull_key.0 = arena_content;
            if perf {
                crate::perf_record!("[perf] wire-cull reused after patch");
            }
        } else {
            inner.gpu_wires = std::sync::Arc::new(arena_gpus(inner));
        }
        let patch = patch.filter(|_| patched && !adopted);
        self.upload_analytical(inner, shared, set, patch, split_upload);
        inner.analytic_key = self.base_analytic_key();
        inner.analytic_own = false;
        match patch.filter(|patch| !patch.rebuild_handle_index) {
            Some(patch) => wire_arena::patch_handle_index(&mut inner.wire_handle_index, &patch.index_edits),
            None => inner.wire_handle_index = wire_arena::build_handle_index(&set.arena_wires[..]),
        }
        // Only claim the content id when the device accepted
        // the upload; otherwise the slot believes it holds this
        // content and never rebuilds it.
        inner.wire_arena_id =
            if crate::scene::pipeline::gpu_errors_seen() == arena_errors_before {
                arena_content
            } else {
                u64::MAX
            };
        inner.wire_arena_depth_generation = vp.draw_depth_generation;
        ArenaUpload { served: true, patched }
    }

    /// A slot holding no arena yet takes one built ahead for
    /// this patch's base, so the patch brings it forward instead
    /// of the whole content being built here (edits made
    /// between a sheet's preparation and its first frame).
    /// Only the arena comes from there: what the slot derives from
    /// the wires (fills of curves and blocks, the handle index)
    /// is built in full below, never patched from nothing.
    fn adopt_pooled_arena(&self, inner: &mut Pipeline, shared: &mut SharedUploads<'_>) -> bool {
        let Self { vp, arena_patch, .. } = *self;
        let mut adopted = std::mem::take(&mut inner.wire_arena_adopted);
        if inner.wire_arena.is_none() && inner.wire_const_bgl.is_some() {
            if let Some((base, _)) = arena_patch {
                if let Some(arena) =
                    shared.arena_pool.take(*base, vp.draw_depth_generation)
                {
                    inner.wire_arena = Some(arena);
                    inner.wire_arena_id = *base;
                    inner.wire_arena_depth_generation = vp.draw_depth_generation;
                    adopted = true;
                }
            }
        }
        adopted
    }

    /// Initial upload or a patch that outgrew arena capacity:
    /// only then pay the full regular/mesh split.
    fn rebuild_arenas(
        &self,
        inner: &mut Pipeline,
        shared: &mut SharedUploads<'_>,
        set: &ViewSet,
        reg_ok: bool,
        mesh_ok: bool,
    ) {
        let Self { device, queue, vp, arena_content, arena_patch, .. } = *self;
        let draw_depths = &set.draw_depths;
        let const_bgl = inner.wire_const_bgl.clone();
        let const_bgl = const_bgl.as_ref();
        let (regular, mesh) = wire_arena::split_wires(&set.arena_wires);
        if !reg_ok {
            inner.wire_arena = shared
                .arena_pool
                .take(arena_content, vp.draw_depth_generation)
                .or_else(|| {
                    // A rejected patch may already have changed the CPU
                    // mirror. Only compare with an untouched full build.
                    let previous = (vp.reuse_visibility_buffers
                        && arena_patch.is_none()
                        && const_bgl.is_some()
                        && inner.wire_arena_id != u64::MAX
                        && inner.wire_arena_depth_generation
                            == vp.draw_depth_generation)
                        .then(|| inner.wire_arena.take())
                        .flatten();
                    WireArena::build_reusing(
                        device,
                        queue,
                        &regular,
                        draw_depths,
                        const_bgl,
                        false,
                        previous,
                    )
                });
            if inner.wire_arena.is_none() && !regular.is_empty() {
                hold_fallback(self, inner, &regular, false, draw_depths);
            } else if inner.wire_arena_fallback_kind == Some(false) {
                drop_fallback(inner);
            }
        }
        if !mesh_ok {
            inner.wire_arena_mesh = WireArena::build(
                device,
                queue,
                &mesh,
                draw_depths,
                const_bgl,
                true,
            );
            if inner.wire_arena_mesh.is_none() && !mesh.is_empty() {
                hold_fallback(self, inner, &mesh, true, draw_depths);
            } else if inner.wire_arena_fallback_kind == Some(true) {
                drop_fallback(inner);
            }
        }
    }

    /// Write the blocks, circles and ellipses of the arena's wires. `patch`
    /// is what changed since the uploads the slot holds, `None` when they are
    /// not those of the content before it.
    fn upload_analytical(
        &self,
        inner: &mut Pipeline,
        shared: &mut SharedUploads<'_>,
        set: &ViewSet,
        patch: Option<&Arc<WireGpuPatch>>,
        split_upload: bool,
    ) {
        let perf = crate::perf::enabled();
        let analytical_untouched = self.analytical_current(inner, set, patch);
        let t_part = perf.then(iced::time::Instant::now);
        let partitioned = (!analytical_untouched)
            .then(|| wire_arena::partition_wires(&set.arena_wires, &set.draw_depths));
        let part_ms = t_part.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
        let mut blk_ms = 0.0f64;
        let mut curve_ms = 0.0f64;
        // `None` means the three uploads this slot holds are
        // still the answer, so they are left alone.
        if let Some(partitioned) = &partitioned {
            (blk_ms, curve_ms) = self.upload_partition(inner, shared, set, partitioned, split_upload);
        }
        if perf {
            // Report counts only when partitioning ran.
            match &partitioned {
                Some(partitioned) => crate::perf_record!(
                    "[perf] arena-post partition={part_ms:.1}ms \
blocks={blk_ms:.1}ms curves={curve_ms:.1}ms skipped=false wires={} instanced={} \
circles={} ellipses={}",
                    set.wires.len(),
                    partitioned.instanced.len(),
                    partitioned.circle_instances.len(),
                    partitioned.ellipse_instances.len(),
                ),
                None => crate::perf_record!(
                    "[perf] arena-post skipped=true wires={} \
retained_contributors={}",
                    set.wires.len(),
                    inner.partition_contributors.len(),
                ),
            }
        }
    }

    /// Whether the blocks, circles and ellipses the slot holds are those of
    /// the content after `patch`, written over where only values changed.
    fn analytical_current(&self, inner: &mut Pipeline, set: &ViewSet, patch: Option<&Arc<WireGpuPatch>>) -> bool {
        let Self { queue, vp, .. } = *self;
        let Some(patch) = patch.filter(|_| !inner.analytic_own) else {
            return false;
        };
        // Retain analytical uploads when a patch changes neither
        // their contributors nor their baked draw depths.
        let analytical_untouched = inner.partition_depth_generation == vp.draw_depth_generation
            && patch.changes.iter().all(|(handle, _)| {
                !inner.partition_contributors.contains(handle)
                    && !patch.runs.get(handle).is_some_and(|run| {
                        run.iter().any(wire_arena::feeds_analytical_uploads)
                    })
            });
        if analytical_untouched {
            return true;
        }
        // A move leaves how many analytical instances an object has
        // unchanged, only their values: write the new values over the
        // old ones instead of rebuilding every block, circle and ellipse
        // buffer. Anything else falls through to the full rebuild.
        if !crate::scene::pipeline::analytic_patch_enabled() {
            return false;
        }
        let perf = crate::perf::enabled();
        let t_in_place = perf.then(iced::time::Instant::now);
        match inner.patch_analytic_in_place(
            queue,
            patch,
            &set.draw_depths,
            vp.draw_depth_generation,
        ) {
            Ok(edits) => {
                if let Some(started) = t_in_place {
                    crate::perf_record!(
                        "[perf] analytic-patch in-place edits={edits} {:.1}ms",
                        started.elapsed().as_secs_f64() * 1000.0
                    );
                }
                true
            }
            Err(reason) => {
                if perf {
                    crate::perf_record!(
                        "[perf] analytic-patch rebuild reason={reason}"
                    );
                }
                false
            }
        }
    }

    /// Upload the blocks, circles and ellipses of `partitioned`. Returns how
    /// long the blocks and the curves took, when timings are recorded.
    fn upload_partition(
        &self,
        inner: &mut Pipeline,
        shared: &mut SharedUploads<'_>,
        set: &ViewSet,
        partitioned: &wire_arena::PartitionedWires<'_>,
        split_upload: bool,
    ) -> (f64, f64) {
        let Self { device, queue, vp, .. } = *self;
        let draw_depths = &set.draw_depths;
        let perf = crate::perf::enabled();
        let t_blk = perf.then(iced::time::Instant::now);
        self.memory_stage("before-block-upload");
        if split_upload {
            // Start the wire copies before packing block
            // definitions. Submitting also reclaims staging
            // from any earlier submission that has finished.
            queue.submit([]);
            self.memory_stage("after-arena-submit");
        }
        let track = crate::scene::pipeline::analytic_patch_enabled();
        let (block_gpus, block_tracking) = if track {
            inner.upload_block_wires_tracked(
                device,
                queue,
                &partitioned.instanced,
                draw_depths,
                shared.block_geometry,
            )
        } else {
            (
                inner.upload_block_wires(
                    device,
                    queue,
                    &partitioned.instanced,
                    draw_depths,
                    shared.block_geometry,
                ),
                None,
            )
        };
        inner.gpu_block_wires = std::sync::Arc::new(block_gpus);
        self.memory_stage("after-block-upload");
        let blk_ms = t_blk.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
        let t_curve = perf.then(iced::time::Instant::now);
        let (circle_gpus, circle_slots) = if track {
            inner.upload_circles_tracked(
                device,
                queue,
                &partitioned.circle_instances,
                &partitioned.circle_owners,
            )
        } else {
            (
                inner.upload_circles_from_instances(
                    device,
                    queue,
                    &partitioned.circle_instances,
                ),
                Vec::new(),
            )
        };
        inner.gpu_circles = std::sync::Arc::new(circle_gpus);
        let (ellipse_gpus, ellipse_slots) = if track {
            inner.upload_ellipses_tracked(
                device,
                queue,
                &partitioned.ellipse_instances,
                &partitioned.ellipse_owners,
            )
        } else {
            (
                inner.upload_ellipses_from_instances(
                    device,
                    queue,
                    &partitioned.ellipse_instances,
                ),
                Vec::new(),
            )
        };
        inner.gpu_ellipses = std::sync::Arc::new(ellipse_gpus);
        inner.record_analytic_slots(
            block_tracking,
            circle_slots,
            ellipse_slots,
            vp.draw_depth_generation,
        );
        inner
            .partition_contributors
            .clone_from(&partitioned.contributors);
        inner.partition_depth_generation = vp.draw_depth_generation;
        let curve_ms = t_curve.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
        (blk_ms, curve_ms)
    }

    /// Share one copy of the resident wire buffers across every slot
    /// (and every pane — one MultiPipeline backs them all) rendering
    /// this content id: build on a cache miss, then hand out Arc
    /// clones. Two paper viewports showing the same model, or four
    /// Model tiles, upload the wire vertices once between them.
    /// `.cloned()` releases the immutable cache borrow before the
    /// miss branch takes a mutable one.
    fn share_wire_buffers(&self, inner: &mut Pipeline, shared: &mut SharedUploads<'_>, set: &ViewSet) {
        let Self { device, queue, vp, .. } = *self;
        let perf = crate::perf::enabled();
        let cached = shared.wire_buffer_cache.get(&vp.wire_content_id).cloned();
        let built = match cached {
            Some(entry) => entry,
            None => {
                // Release superseded buffers before allocating replacements.
                // Other panes retain their own references to shared geometry.
                inner.gpu_wires = std::sync::Arc::new(Vec::new());
                inner.gpu_block_wires = std::sync::Arc::new(Vec::new());
                inner.gpu_circles = std::sync::Arc::new(Vec::new());
                inner.gpu_ellipses = std::sync::Arc::new(Vec::new());
                let held_before = shared.wire_buffer_cache.len();
                shared.wire_buffer_cache.retain(|_, (w, b, _, c, e)| {
                    std::sync::Arc::strong_count(w) > 1
                        || std::sync::Arc::strong_count(b) > 1
                        || std::sync::Arc::strong_count(c) > 1
                        || std::sync::Arc::strong_count(e) > 1
                });
                if perf {
                    crate::perf_record!(
                        "[perf] wire-cache evicted={} held={}",
                        held_before - shared.wire_buffer_cache.len(),
                        shared.wire_buffer_cache.len(),
                    );
                }
                let t_upload = perf.then(iced::time::Instant::now);
                let errors_before = crate::scene::pipeline::gpu_errors_seen();
                let entry = inner.build_wire_buffers(
                    device,
                    queue,
                    &set.wires[..],
                    &set.draw_depths,
                    shared.block_geometry,
                );
                if let Some(start) = t_upload {
                    crate::perf_record!(
                        "[perf] wire-upload {:.1}ms wires={} content_id={}",
                        start.elapsed().as_secs_f64() * 1000.0,
                        set.wires.len(),
                        vp.wire_content_id,
                    );
                }

                // Buffers the device rejected are still `Buffer`s.
                // Cached under a content id that keeps matching,
                // they render nothing for the rest of the session
                // and nothing ever rebuilds them. Draw the degraded
                // frame, but let the next one try again.
                if crate::scene::pipeline::gpu_errors_seen() == errors_before {
                    shared
                        .wire_buffer_cache
                        .insert(vp.wire_content_id, entry.clone());
                }
                entry
            }
        };
        inner.gpu_wires = built.0;
        inner.gpu_block_wires = built.1;
        inner.wire_handle_index = built.2;
        inner.gpu_circles = built.3;
        inner.gpu_ellipses = built.4;
    }

    /// Batched solid meshes stay resident while unrelated entity
    /// categories change.
    pub(super) fn upload_meshes(&self, inner: &mut Pipeline, shared: &mut SharedUploads<'_>) {
        let Self { device, queue, vp, .. } = *self;
        // Only a wireframe draws them by their place in the order.
        let moved_in_order = vp.view_wireframe
            && inner.meshes_moved_in_order(&vp.meshes, &vp.mesh_orders);
        if moved_in_order {
            shared.mesh_batch_cache.remove(&(Arc::as_ptr(&vp.meshes) as usize));
        }
        if moved_in_order
            || inner
                .cached_mesh_source
                .as_ref()
                .is_none_or(|source| !Arc::ptr_eq(source, &vp.meshes))
        {
            let patched = !moved_in_order && vp.wire_patch.as_ref().is_some_and(|(previous, patch)| {
                *previous == inner.cached_mesh_content_id
                    && inner.patch_mesh_batch(
                        device,
                        queue,
                        &vp.meshes,
                        &vp.mesh_orders,
                        &patch.changes,
                        shared.mesh_batch_cache,
                    )
            });
            if !patched {
                inner.upload_mesh_batch(
                    device,
                    queue,
                    &vp.meshes,
                    &vp.mesh_orders,
                    shared.mesh_batch_cache,
                );
            }
            inner.cached_mesh_source = Some(Arc::clone(&vp.meshes));
        }
        inner.cached_mesh_content_id = vp.wire_content_id;
        inner.select_mesh_lods();
        if vp.full_mesh_detail {
            inner.draw_full_mesh_detail();
        }
    }
}

/// Let go of the slot's arena and of what stands in for it.
fn drop_arena(inner: &mut Pipeline) {
    inner.wire_arena = None;
    inner.wire_arena_mesh = None;
    drop_fallback(inner);
    inner.wire_arena_id = u64::MAX;
}

fn drop_fallback(inner: &mut Pipeline) {
    inner.wire_arena_fallback = std::sync::Arc::new(Vec::new());
    inner.wire_arena_fallback_kind = None;
    inner.wire_arena_fallback_handles.clear();
}

/// Hold `wires`, which no arena takes, in plain buffers.
fn hold_fallback(
    turn: &ViewTurn<'_>,
    inner: &mut Pipeline,
    wires: &[&WireModel],
    mesh_edges: bool,
    draw_depths: &crate::scene::slot_table::DrawDepthMap,
) {
    let const_bgl = inner.wire_const_bgl.as_ref();
    inner.wire_arena_fallback = std::sync::Arc::new(WireGpu::from_run_refs(
        turn.device,
        turn.queue,
        wires,
        draw_depths,
        mesh_edges,
        const_bgl,
    ));
    inner.wire_arena_fallback_kind = Some(mesh_edges);
    inner.wire_arena_fallback_handles = wires
        .iter()
        .filter_map(|wire| {
            wire.name.parse::<u64>().ok().map(document::Handle::new)
        })
        .collect();
}

/// The buffers of the slot's arenas, and of what stands in for them.
fn arena_gpus(inner: &Pipeline) -> Vec<WireGpu> {
    let mut gpus = if inner.wire_arena_fallback_kind == Some(false) {
        inner.wire_arena_fallback.as_ref().clone()
    } else {
        inner
            .wire_arena
            .as_ref()
            .map(WireArena::wire_gpus)
            .unwrap_or_default()
    };
    if inner.wire_arena_fallback_kind == Some(true) {
        gpus.extend(inner.wire_arena_fallback.iter().cloned());
    } else if let Some(arena) = inner.wire_arena_mesh.as_ref() {
        gpus.extend(arena.wire_gpus());
    }
    gpus
}

/// Split only changed runs on a patch. The previous path
/// scanned/parses all resident wires repeatedly here even
/// though WireArena emits just one changed entity.
fn changed_runs(patch: Option<&Arc<WireGpuPatch>>) -> (ChangedRuns<'_>, ChangedRuns<'_>) {
    let mut regular_changed = ChangedRuns::default();
    let mut mesh_changed = ChangedRuns::default();
    if let Some(patch) = patch {
        for &(handle, _) in patch.changes.iter() {
            let run = patch
                .runs
                .get(&handle)
                .map(|wires| wires.as_slice())
                .unwrap_or(&[]);
            let (regular, mesh) = wire_arena::split_wires(run);
            regular_changed.insert(handle, regular);
            mesh_changed.insert(handle, mesh);
        }
    }
    (regular_changed, mesh_changed)
}
