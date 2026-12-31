//! The device bytes a view holds, by kind.

use super::*;

/// Logical sizes of live resources held by viewport slots and shared caches.
/// Shared handles count once. Excludes driver heaps/alignment, staging, iced
/// and ViewCube resources; Depth24Plus storage is estimated at 4 bytes/texel.
#[derive(Default, Clone, Copy, PartialEq, serde::Serialize)]
pub struct GpuLiveBytes {
    pub slots: usize,
    pub shadow: u64,
    pub render_targets: u64,
    pub text_atlas: u64,
    pub wire_arena: u64,
    pub block_geometry: u64,
    /// Levels of detail of the wire pass: thinned copies drawn far out.
    pub wire_lod: u64,
    pub wires: u64,
    pub meshes: u64,
    pub images: u64,
    pub materials: u64,
    pub text: u64,
    pub overlays: u64,
    pub hatches: u64,
    pub point_clouds: u64,
    pub other: u64,
}

impl GpuLiveBytes {
    pub fn total(&self) -> u64 {
        self.shadow
            + self.render_targets
            + self.text_atlas
            + self.wire_arena
            + self.block_geometry
            + self.wire_lod
            + self.wires
            + self.meshes
            + self.images
            + self.materials
            + self.text
            + self.overlays
            + self.hatches
            + self.point_clouds
            + self.other
    }
    pub(super) fn accumulate(&mut self, other: Self) {
        self.slots += other.slots;
        self.shadow += other.shadow;
        self.render_targets += other.render_targets;
        self.text_atlas += other.text_atlas;
        self.wire_arena += other.wire_arena;
        self.block_geometry += other.block_geometry;
        self.wire_lod += other.wire_lod;
        self.wires += other.wires;
        self.meshes += other.meshes;
        self.images += other.images;
        self.materials += other.materials;
        self.text += other.text;
        self.overlays += other.overlays;
        self.hatches += other.hatches;
        self.point_clouds += other.point_clouds;
        self.other += other.other;
    }
}

impl Pipeline {
    pub(super) fn collect_gpu_live<'a>(&'a self, counter: &mut gpu_memory::ResourceCounter<'a>) -> GpuLiveBytes {
        let mut bytes = GpuLiveBytes {
            slots: 1,
            ..Default::default()
        };
        bytes.shadow = counter.texture(&self._shadow_fallback_texture)
            + self
                .shadow_full
                .as_ref()
                .map_or(0, |(texture, _)| counter.texture(texture));
        bytes.render_targets = counter.texture(self.depth_view.texture())
            + counter.texture(self.msaa_view.texture())
            + counter.texture(self.resolve_view.texture())
            + self
                .wire_highlight_target
                .iter()
                .chain(&self.wire_highlight_solids)
                .flat_map(|targets| [&targets.mask, &targets.tiles, &targets.rows, &targets.halo])
                .map(|view| counter.texture(view.texture()))
                .sum::<u64>();
        bytes.text_atlas = self
            .text_atlas_gpu
            .as_ref()
            .map_or(0, |atlas| atlas.counted_gpu_bytes(counter));
        // Arenas first: draw-range WireGpu clones below must not charge them again.
        for arena in [&self.wire_arena, &self.wire_arena_mesh]
            .into_iter()
            .flatten()
        {
            bytes.wire_arena += arena.gpu_bytes(counter);
            bytes.wire_lod += arena.level_gpu_bytes(counter);
        }
        bytes.wires += counter.wires(&self.gpu_wires)
            + counter.wires(&self.wire_arena_fallback)
            + counter.wires(&self.gpu_face3d_edges);
        for buffer in self.points.buffers() {
            bytes.wires += counter.buffer(buffer);
        }
        for circle in self.gpu_circles.iter() {
            bytes.wires += counter.buffer(&circle.instance_buffer);
        }
        for ellipse in self.gpu_ellipses.iter() {
            bytes.wires += counter.buffer(&ellipse.instance_buffer);
        }
        bytes.block_geometry += counter.blocks(&self.gpu_block_wires);
        bytes.wire_lod += counter.block_lods(&self.gpu_block_wires);
        if self.overlay_blocks.use_lod {
            bytes.wire_lod += counter.block_lods(&self.gpu_overlay_block_wires);
        }
        bytes.text += counter.text(self.text_gpu.iter().flat_map(|chunk| &chunk.buffers))
            + counter.block_text(&self.block_text_gpu);
        for chunks in [
            self.gpu_mesh_batch.as_slice(),
            self.gpu_mesh_dynamic.as_slice(),
        ] {
            let (meshes, materials) = counter.meshes(chunks);
            bytes.meshes += meshes;
            bytes.materials += materials;
        }
        bytes.materials += self.mesh_default_material_memory.gpu_bytes(counter);
        for image in &self.gpu_images {
            bytes.images += image.gpu_bytes(counter);
        }
        bytes.images += self.gpu_live_map.gpu_bytes(counter);
        bytes.point_clouds += self.gpu_point_clouds.gpu_bytes(counter);
        bytes.hatches +=
            self.hatch_gpu.gpu_bytes(counter) + self.hatch_translucent_gpu.gpu_bytes(counter);
        for wipeout in self.gpu_wipeouts.iter() {
            bytes.hatches +=
                counter.buffer(&wipeout.vertex_buffer) + counter.buffer(&wipeout.instance_buffer)
                + counter.buffer(&wipeout.uniform_buffers[0])
                + counter.buffer(&wipeout.uniform_buffers[1]);
        }
        if let Some(fill) = &self.gpu_face3d_fill {
            for chunk in fill.chunks_3d.iter().chain(&fill.chunks_2d) {
                bytes.meshes += counter.buffer(&chunk.vertex_buffer);
            }
            for chunk in fill.block_chunks_3d.iter().chain(&fill.block_chunks_2d) {
                bytes.meshes +=
                    counter.buffer(&chunk.vertex_buffer) + counter.buffer(&chunk.instance_buffer);
            }
        }
        self.add_overlay_bytes(&mut bytes, counter);
        if let Some((buffer, _)) = &self.clip_boundary {
            bytes.other += counter.buffer(buffer);
        }
        bytes.other += counter.buffer(&self.uniform_buffer)
            + counter.buffer(&self.selection_uniform_buffer)
            + counter.buffer(&self.blit_uniform_buffer)
            + counter.texture(&self.background_texture)
            + counter.texture(&self.environment_texture);
        bytes
    }

    /// What the selection, hover, preview and overlay lists hold.
    fn add_overlay_bytes<'a>(
        &'a self,
        bytes: &mut GpuLiveBytes,
        counter: &mut gpu_memory::ResourceCounter<'a>,
    ) {
        bytes.overlays += counter.wires(&self.gpu_selected_wires)
            + counter.wires(&self.solid_edges.wires)
            + counter.wires(&self.gpu_preview_wires)
            + counter.text(&self.text_highlight_gpu)
            + counter.text(&self.text_preview_gpu)
            + counter.block_text(&self.block_text_highlight_gpu)
            + counter.wires(&self.gpu_overlay_wires)
            + self.plan_preview.as_ref().map_or(0, |(_, plan)| counter.wires(&plan.wires))
            + counter.text(
                self.overlay_text_gpu
                    .iter()
                    .flat_map(|chunk| &chunk.buffers),
            )
            + counter.block_text(&self.overlay_block_text_gpu);
        bytes.block_geometry += counter.blocks(&self.gpu_selected_block_wires)
            + counter.blocks(&self.solid_edges.blocks)
            + counter.blocks(&self.gpu_preview_block_wires)
            + counter.blocks(&self.gpu_overlay_block_wires);
        for circle in self
            .gpu_selected_circles
            .iter()
            .chain(&self.solid_edges.circles)
            .chain(&self.gpu_preview_circles)
            .chain(&self.gpu_overlay_circles)
        {
            bytes.overlays += counter.buffer(&circle.instance_buffer);
        }
        for ellipse in self
            .gpu_selected_ellipses
            .iter()
            .chain(&self.solid_edges.ellipses)
            .chain(&self.gpu_preview_ellipses)
            .chain(&self.gpu_overlay_ellipses)
        {
            bytes.overlays += counter.buffer(&ellipse.instance_buffer);
        }
        for wires in self.highlight_wire_cache.values() {
            bytes.overlays += counter.wires(wires);
        }
        for chunk in self.highlight_wire_chunks.values() {
            bytes.overlays += counter.wires(&chunk.gpu);
        }
        if let Some(cache) = &self.selected_highlight_gpu_cache {
            bytes.overlays += counter.wires(&cache.wires)
                + counter.text(&cache.text)
                + counter.block_text(&cache.block_text);
            bytes.block_geometry += counter.blocks(&cache.blocks);
            for circle in &cache.circles {
                bytes.overlays += counter.buffer(&circle.instance_buffer);
            }
            for ellipse in &cache.ellipses {
                bytes.overlays += counter.buffer(&ellipse.instance_buffer);
            }
        }
        for chunk in &self.silhouette_chunks {
            bytes.overlays +=
                counter.buffer(&chunk.vertex_buffer) + counter.buffer(&chunk.instance_buffer);
        }
        for group in self.silhouette_source_groups.iter() {
            for (buffer, _) in &group.instance_buffers {
                bytes.overlays += counter.buffer(buffer);
            }
        }
    }
}
