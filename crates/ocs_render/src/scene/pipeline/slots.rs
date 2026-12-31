//! The view slots: which view draws from which slot, and what idle slots give back.

use super::*;

/// Rendered frames a slot nobody draws keeps what it holds.
pub(super) const SLOT_IDLE_FRAMES: u64 = 64;
/// Idle slots of each kind kept whole while the budget holds them
/// ([`MultiPipeline::idle_slots_within`]).
const KEPT_IDLE_ARENAS: usize = 4;
/// A budget sweep can fall just two frames after switching tabs. Give one
/// recent, expensive upload at most one sweep interval from its last
/// use, independent of the phase of the global frame counter.
pub(super) const BUDGET_INTERVAL: u64 = 16;
const DEFAULT_VIEW_MIB: u64 = 512;

#[derive(Clone, Copy)]
pub(super) struct ViewVisit {
    pub(super) slot: usize,
    pub(super) instance: u64,
    pub(super) drawn: iced::time::Instant,
}

impl ViewVisit {
    pub(super) fn recent(self, instance: u64, idle: u64, age: std::time::Duration) -> bool {
        self.instance == instance
            && (URGENT_IDLE_FRAMES..BUDGET_INTERVAL).contains(&idle)
            && age < std::time::Duration::from_secs(4)
    }
}

/// Only defer discarding a large block upload. The slot gives back its
/// targets as usual. The incremental cost of its uploads must itself fit
/// the cache limit, even when the visible sheet alone exceeds that limit.
pub(super) fn recent_uploads_fit(bytes: GpuLiveBytes, budget: u64) -> bool {
    // At 64 bytes per storage segment, a million segments to upload again.
    const LARGE_BLOCKS: u64 = 64 << 20;
    bytes.block_geometry >= LARGE_BLOCKS
        && bytes.total() - bytes.render_targets - bytes.shadow <= budget.min(DEFAULT_VIEW_MIB << 20)
}

/// A layout may also hold a large raster set. Leave at least a sixteenth
/// of RAM free and use at most half the rest for a quick return. This only
/// tightens the GPU limit and grants nothing without memory information.
pub(super) fn layout_return_budget(budget: u64, total: u64, free: Option<u64>) -> u64 {
    if total == 0 {
        return 0;
    }
    budget.min(free.unwrap_or(0).saturating_sub(total / 16) / 2)
}

/// GPU bytes the views may hold: the slots on screen plus the idle slots that
/// keep their uploads for a quick way back (other open drawings, other
/// layouts, viewports off the canvas). Tunable with `OCS_GPU_VIEW_CACHE_MB`;
/// 512 MiB by default.
pub(super) fn gpu_view_budget() -> u64 {
    std::env::var("OCS_GPU_VIEW_CACHE_MB")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_VIEW_MIB)
        .saturating_mul(1 << 20)
}
/// The same under memory pressure.
pub(super) const URGENT_IDLE_FRAMES: u64 = 2;
/// Rendered frames a slot nobody draws keeps its render targets, which are
/// sized to its viewport and quick to make again (a few milliseconds): only
/// the frame they hold for a blit is lost, and the slot draws once more on
/// its way back. The window draws only when something changes, so the
/// [`SLOT_IDLE_FRAMES`] a slot keeps its uploads can take minutes, and the
/// targets of a layout left behind (~150 MiB for a full-window slot) would
/// stay all that time.
pub(super) const TARGETS_IDLE_FRAMES: u64 = URGENT_IDLE_FRAMES;

/// What an idle slot gives back ([`idle_release`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IdleRelease {
    Keep,
    /// Its render targets ([`Pipeline::release_render_targets`]).
    Targets,
    /// Everything ([`Pipeline::release_heavy_resources`]).
    Everything,
}

/// What a slot nobody drew for `idle` rendered frames gives back.
///
/// A viewport of the layout on screen that the zoom or a pan left off the
/// canvas comes back with the next zoom or pan, and rebuilding what it draws
/// took 0.56-0.77 s a viewport on a sheet of nine. While the device is healthy
/// it gives back only its render targets; under memory pressure, or once no
/// layout on screen has left it off the canvas for [`SLOT_IDLE_FRAMES`], it
/// goes like any other slot. Until then, any idle slot that still holds
/// render targets gives them back after [`TARGETS_IDLE_FRAMES`].
pub(super) fn idle_release(
    idle: u64,
    urgent: bool,
    off_canvas: bool,
    holds_targets: bool,
    holds_uploads: bool,
) -> IdleRelease {
    let after = if urgent {
        URGENT_IDLE_FRAMES
    } else {
        SLOT_IDLE_FRAMES
    };
    if idle < after {
        if !urgent && holds_targets && idle >= TARGETS_IDLE_FRAMES {
            IdleRelease::Targets
        } else {
            IdleRelease::Keep
        }
    } else if off_canvas && !urgent {
        if holds_targets {
            IdleRelease::Targets
        } else {
            IdleRelease::Keep
        }
    } else if holds_targets || holds_uploads {
        IdleRelease::Everything
    } else {
        // Nothing to give back: releasing again would only churn the render
        // targets it just rebuilt at their smallest size.
        IdleRelease::Keep
    }
}

impl MultiPipeline {
    /// After a panic in `prepare` the caches can be half written: forget
    /// them, so that the next draw builds them again.
    pub(in crate::scene) fn forget_after_draw_panic(&mut self) {
        self.wire_buffer_cache.clear();
        self.shared_overlays.clear();
        self.text_atlas = None;
        self.analytic_base = None;
        self.analytic_base_unshared = None;
        self.hidden_placements.clear();
        self.mesh_batch_cache.clear();
        self.block_geometry.clear();
        self.previous_overlay = Default::default();
        for inner in &mut self.inners {
            inner.forget_cached_keys();
        }
    }

    /// A closed scene no longer owns any GPU slot, even on the Start tab.
    pub(in crate::scene) fn release_closed_slots(&mut self, device: &wgpu::Device) -> usize {
        let mut released = 0;
        for inner in &mut self.inners {
            if inner.slot_id != u64::MAX && inner.slot_owner.strong_count() == 0 {
                self.slot_by_instance.remove(&inner.slot_id);
                inner.release_heavy_resources(device);
                inner.slot_id = u64::MAX;
                released += 1;
            }
        }
        if released > 0 {
            self.prune_shared_resources();
        }
        released
    }

    /// Give back everything a headless capture uploaded: every slot's render
    /// targets and uploads, the caches the slots share and this thread's
    /// raster tiles.
    ///
    /// The GUI frees a slot when its scene closes or after it sits idle for a
    /// number of frames. A headless capture has neither: its viewports belong
    /// to a scene that stays open, and no later frame ages them, so each
    /// layout captured kept its slots, sized to the capture, and its raster
    /// tiles until the device ran out of memory. Each capture is drawn
    /// whole from the scene, so there is nothing to keep between two.
    /// Returns the number of slots that held something.
    pub fn release_after_capture(&mut self, device: &wgpu::Device) -> usize {
        let mut released = 0;
        for inner in &mut self.inners {
            if inner.slot_id != u64::MAX
                || inner.alloc_size != Size::new(0, 0)
                || inner.shadow_full.is_some()
            {
                released += 1;
            }
            inner.release_heavy_resources(device);
            inner.slot_id = u64::MAX;
            inner.slot_owner = std::sync::Weak::new();
        }
        self.slot_by_instance.clear();
        self.wire_buffer_cache.clear();
        self.mesh_batch_cache.clear();
        self.block_geometry.clear();
        self.previous_overlay = Default::default();
        image_gpu::release_tile_cache();
        live_map_gpu::release_uploaded();
        released
    }

    fn prune_shared_resources(&mut self) {
        self.wire_buffer_cache.retain(|_, entry| {
            std::sync::Arc::strong_count(&entry.0) > 1
                || std::sync::Arc::strong_count(&entry.1) > 1
                || std::sync::Arc::strong_count(&entry.3) > 1
                || std::sync::Arc::strong_count(&entry.4) > 1
        });
        self.mesh_batch_cache
            .retain(|_, entry| std::sync::Arc::strong_count(&entry.1) > 1);
        self.block_geometry.clear();
        self.previous_overlay = Default::default();
        self.prune_shared_overlays();
        self.hidden_placements.retain(|_, copy| copy.upgrade().is_some());
        if self.inners.iter().all(|inner| inner.slot_id == u64::MAX) {
            self.analytic_base = None;
            self.analytic_base_unshared = None;
        }
    }

    /// Hand `slot` the glyph atlas the other slots draw with.
    ///
    /// The atlas is the process's one CPU atlas, so every slot uploaded the
    /// same texture: a sheet of thirty viewports held thirty copies, about
    /// 450 MB of video memory. The first slot to need a newer revision
    /// brings the copy up to date, and the rest take it.
    pub(in crate::scene) fn share_text_atlas(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, slot: usize) {
        let Ok(revision) = crate::text::sdf_atlas::text_atlas().lock().map(|atlas| atlas.revision()) else {
            return;
        };
        let inner = &mut self.inners[slot];
        match &self.text_atlas {
            Some((shared, atlas)) if *shared == revision => {
                if !inner
                    .text_atlas_gpu
                    .as_ref()
                    .is_some_and(|own| std::sync::Arc::ptr_eq(own, atlas))
                {
                    inner.text_atlas_gpu = Some(std::sync::Arc::clone(atlas));
                }
                inner.text_atlas_revision = revision;
            }
            _ => {
                // Holding the shared copy, it writes the new glyphs into it in
                // place when they fit, as each slot did into its own.
                inner.sync_text_atlas(device, queue);
                self.text_atlas = inner
                    .text_atlas_gpu
                    .as_ref()
                    .map(|atlas| (inner.text_atlas_revision, std::sync::Arc::clone(atlas)));
            }
        }
    }

    /// Forget the overlay parts no slot draws any longer.
    pub(in crate::scene) fn prune_shared_overlays(&mut self) {
        self.shared_overlays.retain(|_, part| part.strong_count() > 0);
    }

    pub(super) fn visit(&self, slot: usize) -> ViewVisit {
        ViewVisit {
            slot,
            instance: self.inners[slot].slot_id,
            drawn: iced::time::Instant::now(),
        }
    }

    pub(in crate::scene) fn note_model_slot(&mut self, slot: usize) {
        self.last_model = Some(self.visit(slot));
    }

    pub(in crate::scene) fn note_layout_slot(&mut self, slot: Option<usize>) {
        self.last_viewport = slot.map(|slot| self.visit(slot));
    }

    pub(super) fn recent_view(&self, reserved: &[usize]) -> Option<usize> {
        let visit = if self.last_model.is_some_and(|model| {
            reserved == [model.slot] && self.inners[model.slot].slot_id == model.instance
        }) {
            self.last_viewport?
        } else {
            self.last_model?
        };
        let candidate = self.inners.get(visit.slot)?;
        let idle = self
            .slot_clock
            .saturating_sub(self.slot_last_used[visit.slot]);
        if reserved.contains(&visit.slot)
            || candidate.slot_owner.strong_count() == 0
            || !visit.recent(candidate.slot_id, idle, visit.drawn.elapsed())
            || !reserved.iter().any(|&index| {
                self.inners
                    .get(index)
                    .is_some_and(|view| view.slot_owner.ptr_eq(&candidate.slot_owner))
            })
        {
            return None;
        }
        Some(visit.slot)
    }

    fn defer_uploads(&mut self, slot: usize, reserved: &[usize], budget: u64) -> bool {
        let mut counter = gpu_memory::ResourceCounter::default();
        for &index in reserved {
            if let Some(view) = self.inners.get(index) {
                view.collect_gpu_live(&mut counter);
            }
        }
        let view = &self.inners[slot];
        if self.last_model.is_some_and(|model| model.slot == slot) {
            return recent_uploads_fit(view.collect_gpu_live(&mut counter), budget);
        }
        // Count only this viewport's raster uploads separately. Live maps
        // and any other images still count against the retained bytes.
        let raster: u64 = view
            .gpu_images
            .iter()
            .map(|image| image.gpu_bytes(&mut counter))
            .sum();
        let bytes = view.collect_gpu_live(&mut counter);
        if !recent_uploads_fit(bytes, budget) {
            return false;
        }
        let limit = layout_return_budget(
            budget.min(DEFAULT_VIEW_MIB << 20),
            ocs_base::sysinfo::system_info().ram_total,
            ocs_base::sysinfo::available_memory(),
        );
        if !recent_uploads_fit(bytes, limit) {
            return false;
        }
        if bytes.total() - bytes.render_targets - bytes.shadow + raster > limit {
            // sync_images must upload again even at an unchanged camera.
            let view = &mut self.inners[slot];
            view.gpu_images.clear();
            view.cached_image_source = None;
            view.render_sig = u64::MAX;
        }
        true
    }

    /// Release cold slots after 64 frames, or two frames under memory pressure.
    /// Current and previous frame slots remain reserved for sibling widgets.
    /// While the device is healthy, a viewport of the layout on screen that is
    /// off the canvas gives back only its render targets ([`idle_release`]),
    /// and idle slots that own a wire arena keep it as long as the GPU budget
    /// holds them ([`Self::idle_slots_within`]).
    pub fn release_idle_slots(
        &mut self,
        device: &wgpu::Device,
        reserved: &[usize],
        urgent: bool,
    ) -> usize {
        // Other shader widgets may prepare later in this frame. Keep every
        // slot used in this or the previous frame, even under memory pressure.
        let now = self.slot_clock;
        let tick = now.is_multiple_of(BUDGET_INTERVAL);
        let budget = gpu_view_budget();
        let keep_off_canvas = !crate::scene::Scene::low_memory_viewing();
        let recent = if !urgent && keep_off_canvas && (tick || self.deferred_view.is_some()) {
            self.recent_view(reserved)
        } else {
            None
        };
        // Between sweeps recheck only the deferred slot. A return cancels
        // the deferral without advancing another slot's eviction.
        let expired = self.deferred_view.filter(|&slot| {
            !urgent
                && !tick
                && recent != Some(slot)
                && !reserved.contains(&slot)
                && self.gpu_live_bytes().total() > budget
        });
        // Past the budget, the idle slots that are not kept go after two idle
        // frames instead of 64.
        let over_budget = !urgent
            && tick
            && self.inners.iter().enumerate().any(|(index, inner)| {
                !reserved.contains(&index)
                    && now.saturating_sub(self.slot_last_used[index]) >= URGENT_IDLE_FRAMES
                    && (inner.wire_arena.is_some()
                        || inner.wire_arena_mesh.is_some()
                        || inner.alloc_size != Size::new(0, 0)
                        || inner.shadow_full.is_some()
                        || self.deferred_view == Some(index))
            })
            && self.gpu_live_bytes().total() > budget;
        // Levels of detail off the screen go before any idle view's arena:
        // first, and the budget is weighed again without them.
        if urgent || over_budget {
            self.previous_overlay = Default::default();
            let lod_now = self.lod_now();
            self.shed_lod_levels(lod_now, 0, reserved);
        }
        let budget_pressure = over_budget && self.gpu_live_bytes().total() > budget;
        if urgent || tick || recent.is_none() {
            self.deferred_view = recent
                .filter(|&slot| budget_pressure && self.defer_uploads(slot, reserved, budget));
            if let Some(slot) = self.deferred_view.filter(|_| crate::perf::enabled()) {
                if self.last_model.is_some_and(|model| model.slot == slot) {
                    crate::perf_record!("[perf] model-return deferred frame={now}");
                } else {
                    crate::perf_record!("[perf] layout-return deferred frame={now}");
                }
            }
        }
        let off_canvas: Vec<bool> = self
            .slot_last_off_canvas
            .iter()
            .map(|&last| {
                keep_off_canvas && last != 0 && now.saturating_sub(last) < SLOT_IDLE_FRAMES
            })
            .collect();
        if urgent {
            self.kept_idle_slots.clear();
        } else if tick {
            self.kept_idle_slots = self.idle_slots_within(budget, reserved, &off_canvas);
        }
        let kept_arenas: Vec<(usize, bool)> = self
            .kept_idle_slots
            .iter()
            .copied()
            .filter(|&(index, _)| {
                let inner = &self.inners[index];
                !reserved.contains(&index)
                    && (inner.wire_arena.is_some() || inner.wire_arena_mesh.is_some())
            })
            .collect();
        let (mut released, mut parked) = (0, 0);
        for (index, &last_used) in self.slot_last_used.iter().enumerate().take(self.inners.len()) {
            if reserved.contains(&index) {
                continue;
            }
            let inner = &self.inners[index];
            let holds_targets = inner.alloc_size != Size::new(0, 0) || inner.shadow_full.is_some();
            let idle = now.saturating_sub(last_used);
            if kept_arenas.iter().any(|&(kept, _)| kept == index) {
                // A kept slot holds on to its uploads; its render targets,
                // sized to the window, are quick to make again.
                if holds_targets && idle >= TARGETS_IDLE_FRAMES {
                    self.inners[index].release_render_targets(device);
                    parked += 1;
                }
                continue;
            }
            let holds_uploads = inner.targets_released
                || inner.wire_arena.is_some()
                || inner.wire_arena_mesh.is_some();
            let release_now = urgent
                || expired == Some(index)
                || (budget_pressure && self.deferred_view != Some(index));
            match idle_release(
                idle,
                release_now,
                off_canvas[index],
                holds_targets,
                holds_uploads,
            ) {
                IdleRelease::Keep => {}
                IdleRelease::Targets => {
                    self.inners[index].release_render_targets(device);
                    parked += 1;
                }
                IdleRelease::Everything => {
                    self.inners[index].release_heavy_resources(device);
                    released += 1;
                }
            }
        }
        if parked > 0 && crate::perf::enabled() {
            crate::perf_record!("[perf] slots-parked n={parked} slots={}", self.inners.len());
        }
        if released > 0 {
            self.prune_shared_resources();
        }
        released
    }

    /// The idle slots that own a wire arena and keep it, while the slots on
    /// screen and these stay within `budget` bytes, each with whether it keeps
    /// its render targets too.
    ///
    /// Going back to a layout, a viewport or another open drawing whose slot
    /// kept its arena needs no rebuild of the drawing on the GPU (~200 ms for
    /// a million segments; up to a second for a tab switch between 20 open
    /// drawings, #2304). Off-canvas viewports of the layout on screen and the
    /// other idle slots each have [`KEPT_IDLE_ARENAS`] seats, the most
    /// recently used, that keep the slot whole: ranked together, four
    /// off-canvas owners would push out the slot that lends its arena to the
    /// viewports on the canvas. Past those seats, idle slots keep their arena
    /// and give back their render targets, the most recently used first, as
    /// many as the budget holds.
    fn idle_slots_within(
        &self,
        budget: u64,
        reserved: &[usize],
        off_canvas: &[bool],
    ) -> Vec<(usize, bool)> {
        let owners = |off: bool| {
            let mut owners: Vec<usize> = (0..self.inners.len())
                .filter(|&index| !reserved.contains(&index) && off_canvas[index] == off)
                .filter(|&index| {
                    let inner = &self.inners[index];
                    inner.wire_arena.is_some() || inner.wire_arena_mesh.is_some()
                })
                .collect();
            owners.sort_unstable_by_key(|&index| std::cmp::Reverse(self.slot_last_used[index]));
            owners
        };
        let mut off = owners(true);
        off.truncate(KEPT_IDLE_ARENAS);
        let others = owners(false);
        if off.is_empty() && others.is_empty() {
            return Vec::new();
        }
        let ranked = others
            .iter()
            .take(KEPT_IDLE_ARENAS)
            .map(|&index| (index, true))
            .chain(off.into_iter().map(|index| (index, true)))
            .chain(others.iter().skip(KEPT_IDLE_ARENAS).map(|&index| (index, false)));
        let mut counter = gpu_memory::ResourceCounter::default();
        let mut total: u64 = reserved
            .iter()
            .filter_map(|&index| self.inners.get(index))
            .map(|inner| inner.collect_gpu_live(&mut counter).total())
            .sum();
        let mut kept = Vec::new();
        for (index, whole) in ranked {
            let bytes = self.inners[index].collect_gpu_live(&mut counter);
            total += if whole {
                bytes.total()
            } else {
                bytes.total() - bytes.render_targets - bytes.shadow
            };
            if total > budget {
                break;
            }
            kept.push((index, whole));
        }
        kept
    }

    /// Sum across slots, plus the caches held once for all of them.
    pub fn gpu_live_bytes(&self) -> GpuLiveBytes {
        let mut total = GpuLiveBytes::default();
        let mut counter = gpu_memory::ResourceCounter::default();
        for inner in &self.inners {
            total.accumulate(inner.collect_gpu_live(&mut counter));
        }
        // Cold cached resources are still live even without an active slot.
        for entry in self.wire_buffer_cache.values() {
            total.wires += counter.wires(&entry.0);
            total.block_geometry += counter.blocks(&entry.1);
            for circle in entry.3.iter() {
                total.wires += counter.buffer(&circle.instance_buffer);
            }
            for ellipse in entry.4.iter() {
                total.wires += counter.buffer(&ellipse.instance_buffer);
            }
        }
        for entry in self.mesh_batch_cache.values() {
            let (meshes, materials) = counter.meshes(&entry.1);
            total.meshes += meshes;
            total.materials += materials;
        }
        total
    }

    /// Grow slot storage without disturbing sibling shader widgets.
    pub fn ensure_len(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, n: usize) {
        let n = n.max(1);
        while self.inners.len() < n {
            let started = crate::perf::enabled().then(iced::time::Instant::now);
            let mut inner = Pipeline::new(device, queue, self.format);
            inner.mesh_depth_copy = self.mesh_depth_copy;
            self.inners.push(inner);
            self.slot_last_used.push(0);
            self.slot_last_off_canvas.push(0);
            self.slot_drawn_epoch.push(u64::MAX);
            if let Some(started) = started {
                crate::perf_record!(
                    "[perf] pipeline-slot-new {:.1}ms slots={}",
                    started.elapsed().as_secs_f64() * 1000.0,
                    self.inners.len()
                );
            }
        }
    }

    /// The moment levels of detail are drawn and judged at in this frame
    /// (after [`Self::resolve_slots`] counted it).
    pub(crate) fn lod_now(&self) -> wire_lod::Now {
        wire_lod::Now::at_frame(self.slot_clock)
    }

    /// Let go of the levels of detail off the screen in frame `now` and not
    /// drawn for `idle` milliseconds (0: every one off the screen), in every
    /// slot's base and block arenas. A slot drawn neither in this frame nor
    /// the one before (other widgets may still draw theirs in this frame)
    /// then forgets the ranges and levels it held over them, so that the
    /// memory of a level let go (or put out to make room) is freed; it culls
    /// and chooses again before it draws. Whether any went.
    pub(crate) fn shed_lod_levels(
        &mut self,
        now: wire_lod::Now,
        idle: u64,
        reserved: &[usize],
    ) -> bool {
        // Idle levels a slot that keeps its frame shows stay: a window not
        // drawn for a while (another window drew the frames) shows them on
        // its next frame. Memory pressure (no idle time) lets them go too.
        let retained: rustc_hash::FxHashSet<u64> = if idle == 0 {
            Default::default()
        } else {
            self.inners
                .iter()
                .filter(|inner| !inner.targets_released)
                .flat_map(|inner| inner.block_lod.chosen_ids())
                .collect()
        };
        let mut shed = false;
        for inner in &mut self.inners {
            if let Some(arena) = inner.wire_arena.as_mut() {
                shed |= arena.shed_levels(now, idle, &retained);
            }
            for lod in wire_lod::block_lods(&inner.gpu_block_wires) {
                shed |= lod.shed(now, idle, &retained);
            }
            if inner.overlay_blocks.use_lod {
                for lod in wire_lod::block_lods(&inner.gpu_overlay_block_wires) {
                    shed |= lod.shed(now, idle, &retained);
                }
            }
        }
        if shed {
            let clock = self.slot_clock;
            for (index, inner) in self.inners.iter_mut().enumerate() {
                let idle_frames = clock.saturating_sub(self.slot_last_used[index]);
                if !reserved.contains(&index) && idle_frames >= URGENT_IDLE_FRAMES {
                    inner.forget_level_ranges();
                }
            }
        }
        shed
    }

    /// Before `slot` allocates render targets for `size`, hand it those of a
    /// slot of the same scene that holds them at that size and that no
    /// widget has drawn this frame: the layout just left. Its slot would give
    /// them back two frames later ([`TARGETS_IDLE_FRAMES`]); until then a
    /// return to a sheet held a full-window set twice (~160 MiB each).
    pub(in crate::scene) fn adopt_idle_targets(
        &mut self,
        device: &wgpu::Device,
        slot: usize,
        size: Size<u32>,
        owner: &std::sync::Weak<()>,
    ) {
        let want = Pipeline::target_alloc_size(device, size);
        let recipient = &self.inners[slot];
        // Only sizes worth moving: the smallest are what a parked slot holds.
        if recipient.alloc_size == want || want.width.max(want.height) <= 128 {
            return;
        }
        let now = self.slot_clock;
        let format = recipient.surface_format;
        let donor = self.inners.iter().enumerate().position(|(index, inner)| {
            index != slot
                && self.slot_last_used[index] < now
                && inner.alloc_size == want
                && inner.surface_format == format
                && inner.slot_owner.ptr_eq(owner)
        });
        if let Some(donor) = donor {
            let (recipient, donor) = if slot < donor {
                let (low, high) = self.inners.split_at_mut(donor);
                (&mut low[slot], &mut high[0])
            } else {
                let (low, high) = self.inners.split_at_mut(slot);
                (&mut high[0], &mut low[donor])
            };
            recipient.adopt_render_targets(donor, device);
        }
    }

    /// Preserve viewport slots across frames; recycle only cold slots above the limit.
    pub fn resolve_slots(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        instance_ids: &[u64],
    ) -> Vec<usize> {
        const SOFT_LIMIT: usize = 32;
        const HOT_WINDOW: u64 = 8;

        if self
            .frame_rendered
            .swap(false, std::sync::atomic::Ordering::Relaxed)
            || self.slot_clock == 0
        {
            self.slot_clock = self.slot_clock.wrapping_add(1).max(1);
        }
        let now = self.slot_clock;
        let reserved: rustc_hash::FxHashSet<u64> = instance_ids.iter().copied().collect();
        // `inner.slot_id` is updated later in `prepare`, after this whole
        // method returns. Without a per-call claim set, two new viewports in
        // the same primitive both see the freshly-grown slot as `MAX` and get
        // assigned to it. Paper then blits the final occupant's resolve texture
        // once as the full sheet and again as the floating viewport.
        let mut claimed: rustc_hash::FxHashSet<usize> = rustc_hash::FxHashSet::default();
        let mut slots = Vec::with_capacity(instance_ids.len());

        for &instance_id in instance_ids {
            let existing = self
                .slot_by_instance
                .get(&instance_id)
                .copied()
                .filter(|slot| !claimed.contains(slot));
            let slot = if let Some(slot) = existing {
                slot
            } else {
                self.slot_by_instance.remove(&instance_id);
                let vacant = self
                    .inners
                    .iter()
                    .enumerate()
                    .find(|(slot, inner)| !claimed.contains(slot) && inner.slot_id == u64::MAX)
                    .map(|(slot, _)| slot);
                let recyclable = vacant.or_else(|| {
                    (self.inners.len() >= SOFT_LIMIT)
                        .then(|| {
                            self.inners
                                .iter()
                                .enumerate()
                                .filter(|(slot, _)| !claimed.contains(slot))
                                .filter(|(_, inner)| !reserved.contains(&inner.slot_id))
                                .filter(|(slot, _)| {
                                    now.saturating_sub(self.slot_last_used[*slot]) > HOT_WINDOW
                                })
                                .min_by_key(|(slot, _)| self.slot_last_used[*slot])
                                .map(|(slot, _)| slot)
                        })
                        .flatten()
                });
                let slot = recyclable.unwrap_or_else(|| {
                    let slot = self.inners.len();
                    self.ensure_len(device, queue, slot + 1);
                    slot
                });
                let old_id = self.inners[slot].slot_id;
                if old_id != u64::MAX {
                    self.slot_by_instance.remove(&old_id);
                }
                self.slot_by_instance.insert(instance_id, slot);
                slot
            };
            claimed.insert(slot);
            self.slot_last_used[slot] = now;
            slots.push(slot);
        }
        slots
    }

    /// The slots this frame draws, at the scene's `geometry_epoch`, and the
    /// viewports of the layout on screen that it leaves off the canvas: their
    /// slots keep their uploads while the device is healthy (see
    /// [`Self::release_idle_slots`]), as long as the drawing has not changed
    /// since they were drawn. After an edit, whose changes they would rebuild
    /// when they come back anyway, they go as before. A viewport never drawn
    /// has no slot.
    pub fn note_off_canvas(&mut self, drawn: &[usize], instance_ids: &[u64], geometry_epoch: u64) {
        for &slot in drawn {
            self.slot_drawn_epoch[slot] = geometry_epoch;
        }
        for id in instance_ids {
            if let Some(&slot) = self.slot_by_instance.get(id) {
                if self.slot_drawn_epoch[slot] == geometry_epoch {
                    self.slot_last_off_canvas[slot] = self.slot_clock;
                }
            }
        }
    }
}
