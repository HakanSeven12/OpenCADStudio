//! One viewport's turn in a frame: what its phases read, and what they share
//! with the other viewports.

use super::*;
use crate::scene::pipeline::{self, wire_arena, wire_gpu, Pipeline};
use crate::scene::slot_table::DrawDepthMap;

/// What the phases of a viewport's turn read.
pub(super) struct ViewTurn<'a> {
    pub(super) device: &'a iced::wgpu::Device,
    pub(super) queue: &'a iced::wgpu::Queue,
    pub(super) vp: &'a ViewportData,
    /// The viewport's place in the frame, and the slots of the frame's
    /// viewports.
    pub(super) index: usize,
    pub(super) slots: &'a [usize],
    /// The viewports of the frame before this one.
    pub(super) earlier: &'a [ViewportData],
    pub(super) headless: bool,
    pub(super) scale: f32,
    pub(super) lod_now: pipeline::wire_lod::Now,
    pub(super) placement: PhysicalViewport,
    /// The shared base the wire arena draws, when the view has one.
    pub(super) base: Option<(&'a ArenaBase, Arc<Vec<WireModel>>)>,
    /// The content id and the patch of what the wire arena draws.
    pub(super) arena_content: u64,
    pub(super) arena_patch: Option<&'a (u64, Arc<crate::scene::WireGpuPatch>)>,
    /// The frame to report memory for, while a new slot fills.
    pub(super) frame_memory: Option<u64>,
}

/// The uploads the slots of a [`MultiPipeline`] share.
pub(super) struct SharedUploads<'a> {
    pub(super) arena_pool: &'a mut pipeline::ArenaPool,
    pub(super) block_geometry: &'a mut wire_gpu::BlockGeometryCache,
    pub(super) wire_buffer_cache: &'a mut rustc_hash::FxHashMap<u64, WireBuffers>,
    pub(super) mesh_batch_cache: &'a mut pipeline::MeshBatchCache,
    pub(super) point_buffers: &'a mut pipeline::point_gpu::PointBuffers,
    pub(super) hidden_placements: &'a mut rustc_hash::FxHashMap<u64, pipeline::HiddenPlacements>,
    pub(super) analytic_base: &'a mut Option<(u64, pipeline::AnalyticCopy)>,
    pub(super) analytic_base_unshared: &'a mut Option<u64>,
    pub(super) shared_overlays: &'a mut rustc_hash::FxHashMap<u64, std::sync::Weak<pipeline::SharedOverlayGpu>>,
    pub(super) previous_overlay: &'a mut wire_gpu::PreviousOverlay,
}

/// The wires, blocks, handle index, circles and ellipses of one wire set.
type WireBuffers = (
    Arc<Vec<pipeline::WireGpu>>,
    Arc<Vec<pipeline::BlockWireGpu>>,
    Arc<rustc_hash::FxHashMap<u64, Vec<u32>>>,
    Arc<Vec<pipeline::CircleGpu>>,
    Arc<Vec<pipeline::EllipseGpu>>,
);

/// The wires of a view and their draw order, held while it uploads.
pub(super) struct ViewSet {
    /// Everything the view shows.
    pub(super) wires: Arc<Vec<WireModel>>,
    /// What its wire arena draws: the shared base's wires, or its own.
    pub(super) arena_wires: Arc<Vec<WireModel>>,
    pub(super) draw_depths: Arc<DrawDepthMap>,
}

impl ViewTurn<'_> {
    pub(super) fn memory_stage(&self, stage: &str) {
        if let Some(frame) = self.frame_memory {
            report_frame_memory(frame, Some(self.index), stage, Some(self.device));
        }
    }

    /// The eye the view is drawn relative to.
    pub(super) fn eye(&self) -> glam::DVec3 {
        let vp = self.vp;
        glam::DVec3::new(
            vp.uniforms.eye_high[0] as f64 + vp.uniforms.eye_low[0] as f64,
            vp.uniforms.eye_high[1] as f64 + vp.uniforms.eye_low[1] as f64,
            vp.uniforms.eye_high[2] as f64 + vp.uniforms.eye_low[2] as f64,
        )
    }

    /// The wires the view's arena draws.
    pub(super) fn wires(&self) -> Option<Arc<Vec<WireModel>>> {
        match &self.base {
            Some((_, base)) => Some(Arc::clone(base)),
            None => self.vp.wires.upgrade(),
        }
    }

    /// The view's wires and draw order, `None` once the scene let them go.
    pub(super) fn set(&self) -> Option<ViewSet> {
        let wires = self.vp.wires.upgrade()?;
        let arena_wires = self.base.as_ref().map_or_else(|| Arc::clone(&wires), |(_, base)| Arc::clone(base));
        let draw_depths = self.vp.draw_depths.upgrade()?;
        Some(ViewSet { wires, arena_wires, draw_depths })
    }

    /// The key of the arena content's own block, circle and ellipse uploads.
    pub(super) fn base_analytic_key(&self) -> u64 {
        self.arena_content ^ self.vp.draw_depth_generation.rotate_left(7) ^ 0xBA5E_0000
    }

    /// The levels of detail the wire arena the view draws is shown at, and
    /// what tells them apart.
    pub(super) fn base_lod_choice(
        &self,
        inner: &Pipeline,
        owner: Option<&Pipeline>,
        lod_step: Option<i32>,
    ) -> (u64, Vec<u64>) {
        let source = if inner.wire_borrowed { owner } else { Some(inner) };
        source
            .filter(|source| source.wire_arena_id == self.arena_content)
            .and_then(|source| source.wire_arena.as_ref())
            .map_or((0, Vec::new()), |arena| arena.lod_choice(lod_step, self.lod_now))
    }

    /// Set the slot for a frame of signature `sig`. Returns whether the frame
    /// it drew last is kept.
    pub(super) fn settle(&self, inner: &mut Pipeline, sig: u64) -> bool {
        let Self { vp, placement, .. } = *self;
        // REDRAW bypass: pin render_sig to force a full pass this frame
        // even if the signature is otherwise unchanged. The request is
        // one-shot per viewport (consumed by the builder that produced
        // this `ViewportData`), so this frame only.
        if vp.force_rasterize || inner.silhouettes_due() {
            inner.render_sig = u64::MAX;
        }
        let skip = settle_slot(
            &mut inner.render_sig,
            &mut inner.render_origin,
            sig,
            placement.origin_bits(),
            vp.navigating,
        );
        inner.skip_geometry = skip;
        if !skip && !vp.preview_wires.is_empty() && crate::perf::enabled() {
            crate::perf_record!(
                "[perf] preview-render full-scene=1 direct-overlay={} wires={}",
                inner.preview_overlay_direct,
                vp.preview_wires.len(),
            );
        }
        // Interaction LOD: skip the hatch draw this frame while navigating.
        inner.skip_hatch_frame = vp.skip_hatch;
        inner.skip_background = vp.skip_background;
        inner.points_alone = vp.points_alone;
        inner.occluded_edges = vp.occluded_edges;
        skip
    }

    pub(super) fn note_see_through_wires(&self, inner: &mut Pipeline, set: &ViewSet) {
        let Self { queue, vp, arena_content, arena_patch, .. } = *self;
        let overlay = vp
            .arena_base
            .as_ref()
            .map_or((0, &[][..]), |base| (base.overlay_id, base.overlay.as_slice()));
        inner.note_see_through_wires(
            queue,
            [(arena_content, set.arena_wires.as_slice()), overlay],
            arena_patch.map(|(base, patch)| (*base, patch.as_ref())),
            &set.draw_depths,
            vp.draw_depth_generation,
        );
    }

    /// Upload simple wire previews before checking the base-scene cache.
    /// Their dedicated overlay pass can then follow a cached resolve
    /// without making the resident geometry dirty on every cursor move.
    /// Returns whether they are uploaded, `None` when the scene let the
    /// view's draw order go.
    pub(super) fn upload_direct_preview(&self, inner: &mut Pipeline) -> Option<bool> {
        let Self { device, queue, vp, ref placement, .. } = *self;
        // Preview text (MOVE / COPY of annotation, text grips) rides the
        // same direct overlay; before, any glyph in the preview forced a
        // full re-render of the whole drawing on every cursor move.
        let preview_wires_preuploaded = (!vp.preview_wires.is_empty()
            || !vp.preview_text_verts.is_empty())
            && vp.preview_hatches.is_empty()
            && vp.clip_boundary_ndc.is_empty();
        if preview_wires_preuploaded {
            let Some(draw_depths) = vp.draw_depths.upgrade() else {
                inner.render_sig = u64::MAX;
                inner.skip_geometry = true;
                return None;
            };
            inner.upload_preview_wires(device, queue, &vp.preview_wires[..], &draw_depths);
            inner.upload_preview_text(device, queue, &vp.preview_text_verts[..]);
            // The direct pass draws straight into `surface_dest`, so it
            // lines up with the cached scene only when that rectangle is
            // the whole pixel-aligned raster (not cropped off the window).
            // Block wires, circles, ellipses and glyphs have overlay
            // pipelines of their own, so they no longer force a full pass.
            inner.preview_overlay_direct = placement.surface_matches_raster()
                && (inner
                    .gpu_preview_wires
                    .iter()
                    .any(|wire| wire.instance_count > 0)
                    || inner
                        .gpu_preview_block_wires
                        .iter()
                        .any(|wire| wire.instance_count > 0)
                    || inner
                        .gpu_preview_circles
                        .iter()
                        .any(|circle| circle.instance_count > 0)
                    || inner
                        .gpu_preview_ellipses
                        .iter()
                        .any(|ellipse| ellipse.instance_count > 0)
                    || !inner.text_preview_gpu.is_empty());
        } else {
            inner.preview_overlay_direct = false;
        }
        Some(preview_wires_preuploaded)
    }

    /// The culls and the outlines that follow the camera: points, silhouettes,
    /// and which hatches and wipeouts are too small to draw.
    pub(super) fn update_view_culls(&self, inner: &mut Pipeline) {
        let Self { device, queue, vp, headless, .. } = *self;
        let clip_size = self.placement.size;
        let fill_mode = vp.fill_mode;
        // Cull / scissor / LOD project AABBs relative-to-eye (matching the
        // GPU's RTE path) so the math stays precise at UTM-scale coords.
        let view_rot = vp.uniforms.view_rot;
        let eye = self.eye();
        inner.points.cull(&vp.points, view_rot, eye, [clip_size.width, clip_size.height]);
        let silhouette_enabled =
            vp.display_silhouette && (vp.view_wireframe || vp.show_3d_edges);
        let silhouette_min =
            crate::scene::pipeline::silhouette_min_size(vp.uniforms.world_per_pixel, &vp.uniforms.view_rot);
        let silhouette_region = crate::scene::pipeline::SilhouetteRegion::new(&view_rot, eye);
        let silhouette_key = (
            Arc::as_ptr(&vp.meshes) as usize,
            vp.wire_content_id,
            vp.view_dir.to_array().map(f32::to_bits),
            silhouette_min.to_bits(),
            crate::scene::pipeline::SilhouetteRegion::key(silhouette_region),
            silhouette_enabled,
        );
        inner.update_silhouettes(
            device,
            queue,
            if silhouette_enabled { &vp.meshes[..] } else { &[] },
            silhouette_key,
            vp.view_dir,
            silhouette_min,
            silhouette_region,
            !headless,
        );
        inner.upload_clip_boundary(device, queue, &vp.clip_boundary_ndc);
        let hatch_lod_key = (
            Arc::as_ptr(&vp.hatches) as usize,
            camera_view_key(vp),
            clip_size.width,
            clip_size.height,
            fill_mode,
        );
        if inner.hatch_lod_key != hatch_lod_key {
            inner.compute_hatch_lod(queue, view_rot, eye, clip_size.width, clip_size.height);
            inner.hatch_lod_key = hatch_lod_key;
        }
        let wipeout_lod_key = (
            Arc::as_ptr(&vp.wipeout_hatches) as usize,
            camera_view_key(vp),
            clip_size.width,
            clip_size.height,
            fill_mode,
        );
        if inner.wipeout_lod_key != wipeout_lod_key {
            inner.compute_wipeout_lod(view_rot, eye, clip_size.width, clip_size.height);
            inner.wipeout_lod_key = wipeout_lod_key;
        }
    }

    /// Draw the ranges of the wire arena the view's camera sees.
    pub(super) fn cull_wires(&self, inner: &mut Pipeline, arena_owner: Option<&Pipeline>, lod_step: Option<i32>) {
        let Self { vp, arena_content, lod_now, .. } = *self;
        let clip_size = self.placement.size;
        let view_rot = vp.uniforms.view_rot;
        let eye = self.eye();
        let hidden = self.base.as_ref().and_then(|(base, _)| base.hidden.as_deref());
        let hidden_sig = self.base.as_ref().map_or(0, |(base, _)| base.hidden_sig);
        let cull_key = (
            arena_content ^ hidden_sig ^ self.base_lod_choice(inner, arena_owner, lod_step).0,
            camera_view_key(vp),
            clip_size.width,
            clip_size.height,
        );
        let culls = if inner.wire_borrowed { arena_owner } else { Some(&*inner) }
            .filter(|source| source.wire_arena_id == arena_content);
        if let Some(source) = culls.filter(|_| inner.wire_cull_key != cull_key) {
            let t_cull = iced::time::Instant::now();
            let mut visible = if source.wire_arena_fallback_kind == Some(false) {
                source.wire_arena_fallback.as_ref().clone()
            } else {
                source
                    .wire_arena
                    .as_ref()
                    .map(|arena| {
                        arena.wire_gpus_visible_lod(
                            lod_step,
                            lod_now,
                            view_rot,
                            eye,
                            clip_size.width,
                            clip_size.height,
                            hidden,
                        )
                    })
                    .unwrap_or_default()
            };
            if source.wire_arena_fallback_kind == Some(true) {
                visible.extend(source.wire_arena_fallback.iter().cloned());
            } else if let Some(arena) = source.wire_arena_mesh.as_ref() {
                visible.extend(arena.wire_gpus_visible(
                    view_rot,
                    eye,
                    clip_size.width,
                    clip_size.height,
                    hidden,
                ));
            }
            let cull_ms = t_cull.elapsed().as_secs_f64() * 1000.0;
            if crate::perf::enabled() {
                crate::perf_record!(
                    "[perf] wire-cull {:>7.2}ms items={}",
                    cull_ms,
                    visible.len()
                );
            }
            inner.gpu_wires = std::sync::Arc::new(visible);
            inner.wire_cull_key = cull_key;
            inner.wire_cull_view = Some(wire_arena::WireCullView::new(
                view_rot,
                eye,
                clip_size.width,
                clip_size.height,
            ));
        }
    }
}

/// The arena a slot borrows from its owner, `None` when it draws its own.
pub(super) fn lent_arena<'a>(inner: &Pipeline, arena_owner: Option<&'a Pipeline>) -> Option<pipeline::LentArena<'a>> {
    arena_owner.filter(|_| inner.wire_borrowed).and_then(|owner| {
        Some(crate::scene::pipeline::LentArena {
            arena: owner.wire_arena.as_ref()?,
            content_id: owner.wire_arena_id,
            depth_generation: owner.wire_arena_depth_generation,
        })
    })
}
