//! The batched solids of a view: upload, in-place patches, highlight ranges and
//! levels of detail.

use super::*;

impl Pipeline {
    /// Whether a mesh whose edges are uploaded lies elsewhere in the draw
    /// order since (DRAWORDER, Undo). Looks only when the order changed.
    pub fn meshes_moved_in_order(
        &mut self,
        meshes: &[std::sync::Arc<MeshLodSet>],
        orders: &std::sync::Arc<crate::scene::slot_table::DrawDepthMap>,
    ) -> bool {
        let known = self.mesh_order_source.as_ref().and_then(std::sync::Weak::upgrade);
        if known.is_some_and(|known| std::sync::Arc::ptr_eq(&known, orders)) {
            return false;
        }
        self.mesh_order_source = Some(std::sync::Arc::downgrade(orders));
        let now: rustc_hash::FxHashMap<_, _> = meshes
            .iter()
            .filter_map(|set| Some((set.entity_handle()?, mesh_gpu::order_of(set, orders))))
            .collect();
        let moved = now
            .iter()
            .any(|(handle, order)| self.mesh_orders.get(handle).is_some_and(|before| before != order));
        self.mesh_orders = now;
        if moved {
            self.silhouette_source_key = Default::default();
            self.silhouette_key = NO_SILHOUETTE_KEY;
        }
        moved
    }

    /// Build the batched mesh buffers (a few large buffers for the whole solid
    /// set, drawn in a handful of calls). Selection/hover tint is intentionally
    /// not applied here — the batch is geometry-only and stays resident across
    /// camera moves and pick changes.
    pub fn upload_mesh_batch(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        meshes: &std::sync::Arc<MeshList>,
        orders: &std::sync::Arc<crate::scene::slot_table::DrawDepthMap>,
        cache: &mut MeshBatchCache,
    ) {
        let started = iced::time::Instant::now();
        // Release this slot's previous batch, then drop batches no slot draws.
        self.gpu_mesh_batch = Default::default();
        cache.retain(|_, (source, chunks)| {
            source.strong_count() > 0 && std::sync::Arc::strong_count(chunks) > 1
        });
        // Several viewports (and panes) showing the same mesh set share one
        // copy instead of each packing and uploading the whole drawing.
        let key = std::sync::Arc::as_ptr(meshes) as usize;
        let shared = cache.get(&key).and_then(|(source, chunks)| {
            source
                .upgrade()
                .is_some_and(|source| std::sync::Arc::ptr_eq(&source, meshes))
                .then(|| std::sync::Arc::clone(chunks))
        });
        let (chunks, triangles) = match shared {
            Some(chunks) => (chunks, 0),
            None => {
                let errors_before = gpu_errors_seen();
                let (mut chunks, triangles) = mesh_gpu::build_mesh_batch(device, queue, meshes, orders);
                mesh_gpu::upload_chunk_material_bind_groups(
                    device,
                    queue,
                    &self.mesh_material_bgl,
                    &mut chunks,
                );
                mesh_gpu::MeshUpload::stamp(&mut chunks);
                let chunks = std::sync::Arc::new(chunks);
                // A rejected upload must not be handed to the other slots.
                if gpu_errors_seen() == errors_before {
                    cache.insert(
                        key,
                        (
                            std::sync::Arc::downgrade(meshes),
                            std::sync::Arc::clone(&chunks),
                        ),
                    );
                }
                (chunks, triangles)
            }
        };
        let built_at = iced::time::Instant::now();
        self.mesh_ranges_by_handle.clear();
        self.index_mesh_ranges(&chunks, 0);
        self.mesh_highlight_draws.clear();
        self.cached_highlight_key = (u64::MAX, u64::MAX);
        self.meshes_moved_in_order(meshes, orders);
        self.gpu_mesh_dynamic.clear();
        self.mesh_disabled_chunks.clear();
        self.mesh_dynamic_handles.clear();
        self.gpu_mesh_batch = chunks;
        self.mesh_lod_levels.clear();
        self.mesh_lod_draws.clear();
        self.mesh_hidden_chunks.clear();
        let indexed_at = iced::time::Instant::now();
        if crate::perf::enabled() {
            let instances: u64 = self
                .gpu_mesh_batch
                .iter()
                .map(|chunk| chunk.instance_count as u64)
                .sum();
            let compact_chunks = self
                .gpu_mesh_batch
                .iter()
                .filter(|chunk| chunk.compact_vertices)
                .count();
            crate::perf_record!(
                "[perf] mesh-batch {:>7.1}ms build={:.1} index={:.1} sets={} chunks={} compact={} instances={} triangles={}",
                started.elapsed().as_secs_f64() * 1000.0,
                built_at.duration_since(started).as_secs_f64() * 1000.0,
                indexed_at.duration_since(built_at).as_secs_f64() * 1000.0,
                meshes.len(),
                self.gpu_mesh_batch.len(),
                compact_chunks,
                instances,
                triangles,
            );
        }
    }

    /// Note where the objects of `chunks[from..]` lie in the resident batch.
    fn index_mesh_ranges(&mut self, chunks: &[mesh_gpu::MeshBatchChunk], from: usize) {
        for (chunk_index, chunk) in chunks.iter().enumerate().skip(from) {
            for range in &chunk.highlight_ranges {
                self.mesh_ranges_by_handle
                    .entry(range.handle)
                    .or_default()
                    .push(MeshResidentRange {
                        chunk: chunk_index,
                        dynamic: false,
                        index_start: range.index_start,
                        index_count: range.index_count,
                        transparent: range.transparent,
                        instance_start: range.instance_start,
                        instance_count: range.instance_count,
                    });
            }
        }
    }

    fn rebuild_mesh_range_map(&mut self) {
        self.mesh_ranges_by_handle.clear();
        for (chunk_index, chunk) in self.gpu_mesh_batch.iter().enumerate() {
            if self.mesh_disabled_chunks.contains(&chunk_index) {
                continue;
            }
            for range in &chunk.highlight_ranges {
                self.mesh_ranges_by_handle
                    .entry(range.handle)
                    .or_default()
                    .push(MeshResidentRange {
                        chunk: chunk_index,
                        dynamic: false,
                        index_start: range.index_start,
                        index_count: range.index_count,
                        transparent: range.transparent,
                        instance_start: range.instance_start,
                        instance_count: range.instance_count,
                    });
            }
        }
        for (chunk_index, chunk) in self.gpu_mesh_dynamic.iter().enumerate() {
            for range in &chunk.highlight_ranges {
                self.mesh_ranges_by_handle
                    .entry(range.handle)
                    .or_default()
                    .push(MeshResidentRange {
                        chunk: chunk_index,
                        dynamic: true,
                        index_start: range.index_start,
                        index_count: range.index_count,
                        transparent: range.transparent,
                        instance_start: range.instance_start,
                        instance_count: range.instance_count,
                    });
            }
        }
        self.mesh_highlight_draws.clear();
        self.cached_highlight_key = (u64::MAX, u64::MAX);
    }

    /// Patch an entity-only geometry change without rebuilding the resident
    /// mesh set. Any 32 MiB static chunk containing a changed handle is retired;
    /// the current versions of all its handles are rebuilt into a small dynamic
    /// working set. A bounded threshold falls back to a full rebuild before the
    /// working set can grow into a second copy of the drawing.
    pub fn patch_mesh_batch(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        meshes: &std::sync::Arc<MeshList>,
        orders: &crate::scene::slot_table::DrawDepthMap,
        changes: &[(document::Handle, crate::scene::ChangeKind)],
        cache: &mut MeshBatchCache,
    ) -> bool {
        let started = iced::time::Instant::now();
        if self.gpu_mesh_batch.is_empty() || changes.is_empty() {
            return false;
        }
        let current_handles: rustc_hash::FxHashSet<_> = meshes
            .iter()
            .filter_map(|set| set.entity_handle())
            .collect();
        let changed: rustc_hash::FxHashSet<_> = changes
            .iter()
            .map(|(handle, _)| *handle)
            .filter(|handle| {
                current_handles.contains(handle)
                    || self.mesh_dynamic_handles.contains(handle)
                    || self
                        .gpu_mesh_batch
                        .iter()
                        .any(|chunk| chunk.handles.contains(handle))
            })
            .collect();
        if changed.is_empty() {
            return true;
        }
        let all_new = changed.iter().all(|handle| {
            !self.mesh_dynamic_handles.contains(handle)
                && !self
                    .gpu_mesh_batch
                    .iter()
                    .any(|chunk| chunk.handles.contains(handle))
        });
        if all_new {
            let uploads: Vec<_> = self.gpu_mesh_batch.iter().map(|chunk| chunk.upload).collect();
            let kept = mesh_gpu::chunks_kept_by_append(&uploads, changed.len(), |chunk| {
                !self.mesh_disabled_chunks.contains(&chunk)
            });
            if let Some(kept) = kept {
                return kept > 0
                    && self.append_mesh_batch(device, queue, meshes, orders, (changed, kept), cache);
            }
        }
        for (chunk_index, chunk) in self.gpu_mesh_batch.iter().enumerate() {
            if chunk.handles.iter().any(|handle| changed.contains(handle)) {
                self.mesh_disabled_chunks.insert(chunk_index);
                self.mesh_dynamic_handles
                    .extend(chunk.handles.iter().copied());
            }
        }
        self.mesh_dynamic_handles.extend(changed.iter().copied());
        let disabled_limit = self.gpu_mesh_batch.len().div_ceil(2).max(8);
        if self.mesh_disabled_chunks.len() > disabled_limit
            || self.mesh_dynamic_handles.len() > 4096
        {
            return false;
        }
        let (mut chunks, _) = mesh_gpu::build_mesh_batch_filtered(
            device,
            queue,
            meshes,
            Some(&self.mesh_dynamic_handles),
            orders,
        );
        mesh_gpu::upload_chunk_material_bind_groups(
            device,
            queue,
            &self.mesh_material_bgl,
            &mut chunks,
        );
        self.gpu_mesh_dynamic = chunks;
        self.mesh_lod_levels.clear();
        self.mesh_lod_draws.clear();
        self.mesh_hidden_chunks.clear();
        self.rebuild_mesh_range_map();
        if crate::perf::enabled() {
            crate::perf_record!(
                "[perf] mesh-patch {:>7.1}ms changed={} retired={} dynamic_handles={} dynamic_chunks={}",
                started.elapsed().as_secs_f64() * 1000.0,
                changed.len(),
                self.mesh_disabled_chunks.len(),
                self.mesh_dynamic_handles.len(),
                self.gpu_mesh_dynamic.len(),
            );
        }
        true
    }

    /// Pack the `added` objects into chunks of their own behind the first
    /// `kept` chunks, together with what the chunks after those hold. `false`
    /// when another slot packed this set already: the full path shares that.
    fn append_mesh_batch(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        meshes: &std::sync::Arc<MeshList>,
        orders: &crate::scene::slot_table::DrawDepthMap,
        (added, kept): (rustc_hash::FxHashSet<document::Handle>, usize),
        cache: &mut MeshBatchCache,
    ) -> bool {
        let started = iced::time::Instant::now();
        // What only this slot draws is not for the others.
        let shareable = self.mesh_disabled_chunks.is_empty() && self.mesh_dynamic_handles.is_empty();
        let key = std::sync::Arc::as_ptr(meshes) as usize;
        if shareable
            && cache.get(&key).and_then(|(source, _)| source.upgrade()).is_some_and(|source| {
                std::sync::Arc::ptr_eq(&source, meshes)
            })
        {
            return false;
        }
        let errors_before = gpu_errors_seen();
        let new_objects = added.len();
        let mut wanted = added;
        wanted.extend(
            self.gpu_mesh_batch[kept..]
                .iter()
                .flat_map(|chunk| chunk.handles.iter().copied()),
        );
        let (mut packed, _) =
            mesh_gpu::build_mesh_batch_filtered(device, queue, meshes, Some(&wanted), orders);
        mesh_gpu::upload_chunk_material_bind_groups(
            device,
            queue,
            &self.mesh_material_bgl,
            &mut packed,
        );
        mesh_gpu::MeshUpload::stamp(&mut packed);
        let repacked = kept < self.gpu_mesh_batch.len();
        let mut chunks = self.gpu_mesh_batch[..kept].to_vec();
        chunks.extend(packed);
        let chunks = std::sync::Arc::new(chunks);
        self.gpu_mesh_batch = std::sync::Arc::clone(&chunks);
        cache.retain(|_, (source, chunks)| {
            source.strong_count() > 0 && std::sync::Arc::strong_count(chunks) > 1
        });
        if shareable && gpu_errors_seen() == errors_before {
            cache.insert(
                key,
                (std::sync::Arc::downgrade(meshes), std::sync::Arc::clone(&chunks)),
            );
        }
        self.mesh_lod_levels.clear();
        self.mesh_lod_draws.clear();
        self.mesh_hidden_chunks.clear();
        if repacked {
            self.rebuild_mesh_range_map();
        } else {
            self.index_mesh_ranges(&chunks, kept);
            self.mesh_highlight_draws.clear();
            self.cached_highlight_key = (u64::MAX, u64::MAX);
        }
        if crate::perf::enabled() {
            crate::perf_record!(
                "[perf] mesh-append {:>7.1}ms new={} packed={} chunks={} kept={}",
                started.elapsed().as_secs_f64() * 1000.0,
                new_objects,
                wanted.len(),
                chunks.len(),
                kept,
            );
        }
        true
    }

    /// Refresh selection/hover draw ranges. The overlay references resident
    /// chunk buffers; changing hover never allocates or uploads mesh geometry.
    pub fn update_mesh_highlight(
        &mut self,
        selected: &rustc_hash::FxHashSet<document::Handle>,
        hovered: &rustc_hash::FxHashSet<document::Handle>,
        edge_wires: &[WireModel],
        selected_edge_wires: &[WireModel],
    ) {
        // A solid picked by one edge or face highlights that part alone (its
        // wire carries the bare handle); any other fills the halo mask with
        // its faces, so the halo rings its outline only.
        let part_picked: rustc_hash::FxHashSet<document::Handle> = edge_wires
            .iter()
            .chain(selected_edge_wires)
            .filter_map(|wire| wire.name.parse::<u64>().ok())
            .map(document::Handle::new)
            .collect();
        self.mesh_highlight_handles = selected
            .iter()
            .chain(hovered)
            .filter(|handle| {
                self.mesh_ranges_by_handle.contains_key(handle) && !part_picked.contains(handle)
            })
            .copied()
            .collect();
        self.mesh_highlight_draws = Self::mesh_highlight_draws(
            &self.mesh_ranges_by_handle,
            selected,
            hovered,
            &part_picked,
        );
    }

    /// The highlight draws for the picked and the hovered solids: the resident
    /// ranges of each, leaving out `parts` (solids picked by one part).
    pub(super) fn mesh_highlight_draws(
        ranges_by_handle: &rustc_hash::FxHashMap<document::Handle, Vec<MeshResidentRange>>,
        selected: &rustc_hash::FxHashSet<document::Handle>,
        hovered: &rustc_hash::FxHashSet<document::Handle>,
        parts: &rustc_hash::FxHashSet<document::Handle>,
    ) -> Vec<MeshHighlightDraw> {
        let mut out = Vec::new();
        for handle in selected
            .iter()
            .filter(|handle| !parts.contains(handle))
        {
            if let Some(ranges) = ranges_by_handle.get(handle) {
                out.extend(ranges.iter().copied().map(|range| MeshHighlightDraw {
                    range,
                    kind: MeshHighlightKind::Selected,
                }));
            }
        }
        for handle in hovered
            .iter()
            .filter(|handle| !selected.contains(handle) && !parts.contains(handle))
        {
            if let Some(ranges) = ranges_by_handle.get(handle) {
                out.extend(ranges.iter().copied().map(|range| MeshHighlightDraw {
                    range,
                    kind: MeshHighlightKind::Hover,
                }));
            }
        }
        Self::joined_highlight_draws(out)
    }

    /// Highlight draws that read the same buffers and follow one another, as
    /// one draw.
    ///
    /// Each reference of a block is a range of one instance and each solid a
    /// range of its own triangles, so with thousands of them picked the
    /// highlight was a draw call apiece on every frame, over solids that are
    /// drawn in a handful. What is drawn stays the same: the same triangles
    /// for the same instances, as often as they were listed.
    fn joined_highlight_draws(mut draws: Vec<MeshHighlightDraw>) -> Vec<MeshHighlightDraw> {
        draws.sort_unstable_by_key(|draw| {
            let range = &draw.range;
            (
                draw.kind == MeshHighlightKind::Hover,
                range.dynamic,
                range.chunk,
                range.transparent,
                range.index_start,
                range.index_count,
                range.instance_start,
                range.instance_count,
            )
        });
        let mut joined: Vec<MeshHighlightDraw> = Vec::with_capacity(draws.len());
        for draw in draws {
            let next = draw.range;
            let last = joined.last_mut().filter(|last| {
                last.kind == draw.kind
                    && last.range.dynamic == next.dynamic
                    && last.range.chunk == next.chunk
                    && last.range.transparent == next.transparent
            });
            if let Some(last) = last {
                let range = &mut last.range;
                // The same triangles, for the instances that follow.
                if range.index_start == next.index_start
                    && range.index_count == next.index_count
                    && range.instance_start.checked_add(range.instance_count)
                        == Some(next.instance_start)
                {
                    if let Some(count) = range.instance_count.checked_add(next.instance_count) {
                        range.instance_count = count;
                        continue;
                    }
                }
                // The triangles that follow, for the same instances.
                if range.instance_start == next.instance_start
                    && range.instance_count == next.instance_count
                    && range.index_count % 3 == 0
                    && range.index_start.checked_add(range.index_count) == Some(next.index_start)
                {
                    if let Some(count) = range.index_count.checked_add(next.index_count) {
                        range.index_count = count;
                        continue;
                    }
                }
            }
            joined.push(draw);
        }
        joined
    }

    /// Chooses each LOD chunk's opaque draws for this frame from the view of
    /// the last uniform upload. Call after the mesh batch is current; the
    /// GPU buffers are not touched.
    /// Draw every mesh at its full level of detail, as a plot does.
    pub(in crate::scene) fn draw_full_mesh_detail(&mut self) {
        self.mesh_lod_draws.clear();
        self.mesh_hidden_chunks.clear();
    }

    pub fn select_mesh_lods(&mut self) {
        let Some((view_rot, eye, viewport)) = self.mesh_lod_view else {
            self.mesh_lod_draws.clear();
            self.mesh_hidden_chunks.clear();
            return;
        };
        let mut levels = std::mem::take(&mut self.mesh_lod_levels);
        let mut draws = std::mem::take(&mut self.mesh_lod_draws);
        draws.clear();
        let mut hidden = std::mem::take(&mut self.mesh_hidden_chunks);
        hidden.clear();
        for (index, chunk) in self.active_mesh_chunks_indexed() {
            if chunk.bounds.is_some_and(|bounds| mesh_gpu::off_screen(bounds, &view_rot, eye)) {
                hidden.insert(index);
                continue;
            }
            if chunk.lod_entries.is_empty() || chunk.lod_index_buffers.len() != 2 {
                continue;
            }
            let current = levels.entry(index).or_default();
            if current.len() != chunk.lod_entries.len() {
                current.clear();
            }
            // Ranges per level; opaque draw order does not matter (depth
            // test), so each level's touching ranges merge into one draw.
            let mut per_level: [Vec<(u32, u32)>; 3] = Default::default();
            for (at, entry) in chunk.lod_entries.iter().enumerate() {
                let pixels = match chunk.instance_lod_bounds {
                    // Every instance draws one level: the one the largest
                    // of them needs where the chunk comes closest.
                    Some(bounds) => mesh_gpu::instance_lod_boxes(entry.aabb, bounds, eye)
                        .into_iter()
                        .map(|aabb| mesh_gpu::projected_diagonal(aabb, &view_rot, eye, viewport))
                        .fold(0.0, f32::max),
                    None => mesh_gpu::projected_diagonal(entry.aabb, &view_rot, eye, viewport),
                };
                let level = mesh_gpu::lod_level(pixels, current.get(at).copied());
                if at < current.len() {
                    current[at] = level;
                } else {
                    current.push(level);
                }
                let level = mesh_gpu::drawn_level(entry, level);
                let (start, count) = entry.ranges[level];
                match per_level[level].last_mut() {
                    Some(last) if last.0 + last.1 == start => last.1 += count,
                    _ => per_level[level].push((start, count)),
                }
            }
            draws.insert(
                index,
                per_level
                    .iter()
                    .enumerate()
                    .flat_map(|(level, ranges)| {
                        ranges
                            .iter()
                            .map(move |&(start, count)| (level as u8, start, count))
                    })
                    .collect(),
            );
        }
        levels.retain(|index, _| draws.contains_key(index));
        if crate::perf::enabled() {
            // What the opaque fills draw this frame: the parts at each level
            // and the triangles they come to, of those of every part in full.
            let mut parts = [0usize; 3];
            let (mut drawn, mut full) = (0u64, 0u64);
            for (index, chunk) in self.active_mesh_chunks_indexed() {
                let instances = u64::from(chunk.instance_count.max(1));
                full += u64::from(chunk.index_count / 3) * instances;
                if hidden.contains(&index) {
                    continue;
                }
                match draws.get(&index) {
                    Some(ranges) => {
                        for &(_, _, count) in ranges {
                            drawn += u64::from(count / 3) * instances;
                        }
                        for level in levels.get(&index).into_iter().flatten() {
                            parts[usize::from(*level).min(2)] += 1;
                        }
                    }
                    None => drawn += u64::from(chunk.index_count / 3) * instances,
                }
            }
            crate::perf_record!(
                "[perf] mesh-lod parts={}/{}/{} triangles={} of {}",
                parts[0],
                parts[1],
                parts[2],
                drawn,
                full,
            );
        }
        self.mesh_lod_levels = levels;
        self.mesh_lod_draws = draws;
        self.mesh_hidden_chunks = hidden;
    }

    /// The active chunks but those off the screen, as [`Self::select_mesh_lods`] last found them.
    pub(super) fn shown_mesh_chunks_indexed(
        &self,
    ) -> impl Iterator<Item = (usize, &mesh_gpu::MeshBatchChunk)> {
        self.active_mesh_chunks_indexed()
            .filter(|(index, _)| !self.mesh_hidden_chunks.contains(index))
    }

    pub(super) fn active_mesh_chunks_indexed(
        &self,
    ) -> impl Iterator<Item = (usize, &mesh_gpu::MeshBatchChunk)> {
        let dynamic_offset = self.gpu_mesh_batch.len();
        self.gpu_mesh_batch
            .iter()
            .enumerate()
            .filter(|(index, _)| !self.mesh_disabled_chunks.contains(index))
            .chain(
                self.gpu_mesh_dynamic
                    .iter()
                    .enumerate()
                    .map(move |(index, chunk)| (dynamic_offset + index, chunk)),
            )
    }
}
