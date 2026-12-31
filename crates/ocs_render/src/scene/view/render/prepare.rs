//! Uploading what the viewports of a frame draw.

use super::*;

mod arena;
mod fills;
mod highlights;
mod overlay;
mod turn;
mod wires;
use turn::{lent_arena, SharedUploads, ViewSet, ViewTurn};

/// A view that asks for a level of detail.
struct LodRequest {
    slot: usize,
    owner: Option<usize>,
    arena_content: u64,
    wires: Option<Arc<Vec<WireModel>>>,
    step: i32,
}

/// What the viewports of one frame are prepared with, and what they ask for.
struct FramePass<'a> {
    device: &'a iced::wgpu::Device,
    queue: &'a iced::wgpu::Queue,
    bounds: &'a Rectangle,
    physical_size: iced::Size<u32>,
    scale: f32,
    headless: bool,
    /// The slot of each viewport of the frame.
    slots: &'a [usize],
    /// The frame levels of detail are drawn and judged at.
    lod_now: crate::scene::pipeline::wire_lod::Now,
    profile_memory: bool,
    /// The views at rest that ask for levels of detail, once every view of
    /// the frame has drawn.
    lod_requests: Vec<LodRequest>,
    /// Whether a viewport built what it draws.
    built_any: bool,
}

/// What a view does not upload again: other viewports of the frame, or its own
/// direct preview, have it on the GPU.
struct Reused {
    hatches: bool,
    texts: Option<crate::scene::pipeline::SharedText>,
    wipeouts: Option<Arc<Vec<crate::scene::pipeline::wipeout_gpu::WipeoutGpu>>>,
    preview_wires: bool,
}

/// The device errors the frame began with, and whether it rebuilds for them.
struct ErrorState {
    recovering: bool,
    at_entry: usize,
}

// Each viewport's share of the frame, said when it is noticeable.
struct ViewportTimer(Option<iced::time::Instant>, usize);
impl Drop for ViewportTimer {
    fn drop(&mut self) {
        if let Some(started) = self.0 {
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            if ms >= 5.0 {
                crate::perf_record!("[perf] prepare-viewport index={} {ms:.1}ms", self.1);
            }
        }
    }
}

impl Primitive {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare_inner(
        &self,
        pipeline: &mut MultiPipeline,
        device: &iced::wgpu::Device,
        queue: &iced::wgpu::Queue,
        bounds: &Rectangle,
        physical_size: iced::Size<u32>,
        scale: f32,
        headless: bool,
    ) {
        if !headless && scale.is_finite() && scale >= 1.0 {
            DEVICE_SCALE.store(scale.to_bits(), std::sync::atomic::Ordering::Relaxed);
            CANVAS_ORIGIN[0].store((bounds.x * scale).to_bits(), std::sync::atomic::Ordering::Relaxed);
            CANVAS_ORIGIN[1].store((bounds.y * scale).to_bits(), std::sync::atomic::Ordering::Relaxed);
            if let Some(ds) = &self.display_scale {
                ds.store(scale.to_bits(), std::sync::atomic::Ordering::Relaxed);
            }
        }
        let closed = pipeline.release_closed_slots(device);
        if self.viewports.is_empty() {
            if !headless && closed > 0 {
                report_gpu_live(pipeline);
            }
            return;
        }
        let nav_prepare_started = iced::time::Instant::now();
        if !headless {
            if let Some((gap_ms, parts)) = crate::perf::take_view_to_prepare() {
                if gap_ms >= 1.0 && crate::perf::has_pending_pointer_moves() {
                    crate::perf_record!("[perf] view-to-prepare {gap_ms:>7.1}ms {parts}");
                }
            }
        }
        let errors_at_entry = if headless {
            0
        } else {
            crate::scene::pipeline::gpu_errors_seen()
        };
        let recovering = recover_from_gpu_errors(pipeline, headless, errors_at_entry);
        if !headless {
            DEVICE_SCALE.store(scale.to_bits(), std::sync::atomic::Ordering::Relaxed);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !headless {
            let const_bgl = pipeline.inners.first().and_then(|inner| inner.wire_const_bgl.clone());
            pipeline.arena_pool.start(device, queue, const_bgl.as_ref());
        }
        let instance_ids: Vec<u64> = self.viewports.iter().map(|vp| vp.instance_id).collect();
        let slots_started = crate::perf::enabled().then(iced::time::Instant::now);
        let slots = pipeline.resolve_slots(device, queue, &instance_ids);
        let lod_now = pipeline.lod_now();
        #[cfg(not(target_arch = "wasm32"))]
        if !headless {
            install_built_levels(pipeline, queue, lod_now);
        }
        if !headless {
            pipeline.note_off_canvas(&slots, &self.off_canvas, self.geometry_epoch);
        }
        if let Some(started) = slots_started.filter(|started| started.elapsed().as_secs_f64() > 0.005) {
            crate::perf_record!("[perf] prepare-slots {:.1}ms", started.elapsed().as_secs_f64() * 1000.0);
        }
        let mut pass = FramePass {
            device,
            queue,
            bounds,
            physical_size,
            scale,
            headless,
            slots: &slots,
            lod_now,
            profile_memory: !headless && frame_memory_enabled(),
            lod_requests: Vec::new(),
            built_any: false,
        };
        for (i, vp) in self.viewports.iter().enumerate() {
            self.prepare_viewport(pipeline, &mut pass, i, vp);
        }
        pipeline.point_buffers.prune();
        // The workers that built those viewports go idle holding what they
        // freed; once the building stops, they give it back.
        if pass.built_any {
            ocs_base::memory_trim::trim_soon();
        }
        if !headless {
            let errors = ErrorState { recovering, at_entry: errors_at_entry };
            self.finish_frame(pipeline, pass, nav_prepare_started, errors);
        }
    }

    /// The reports of a prepared frame, the levels of detail its views ask
    /// for, and the slots it no longer needs.
    fn finish_frame(
        &self,
        pipeline: &mut MultiPipeline,
        pass: FramePass<'_>,
        nav_prepare_started: iced::time::Instant,
        errors: ErrorState,
    ) {
        let FramePass { device, queue, slots, lod_now, lod_requests, .. } = pass;
        let prepare_ms = nav_prepare_started.elapsed().as_secs_f64() * 1000.0;
        crate::perf::note_prepare_time(prepare_ms);
        // The views this frame draws again; the others keep their frame.
        let drawn = || {
            slots
                .iter()
                .filter(|&&slot| !pipeline.inners[slot].skip_geometry)
                .count()
        };
        if let Some(sample) = self.nav_perf {
            crate::perf::record(format_args!(
                "[perf] nav-prepare op={} cause={} space={} mode={} input={:.2}ms build={:.2}ms prepare={:.2}ms elapsed={:.2}ms viewports={} drawn={}",
                sample.op.label(),
                sample.cause,
                sample.space,
                sample.mode,
                sample.input_ms,
                sample.build_ms,
                prepare_ms,
                sample.started.elapsed().as_secs_f64() * 1000.0,
                self.viewports.len(),
                drawn(),
            ));
        } else if crate::perf::enabled() {
            crate::perf_record!(
                "[perf] frame-prepare {:>7.2}ms viewports={} drawn={}",
                prepare_ms,
                self.viewports.len(),
                drawn(),
            );
        }
        // Drop old levels, then process requests once every view of the
        // frame has drawn (a level drawn in it is in use).
        pipeline.shed_lod_levels(lod_now, crate::scene::pipeline::wire_lod::IDLE_MS, slots);
        for request in lod_requests {
            request_lod_levels(
                &pipeline.inners[request.slot],
                request.owner.map(|owner| &pipeline.inners[owner]),
                request.arena_content,
                request.wires,
                request.step,
                &pipeline.wire_lod,
                device,
                queue,
                lod_now,
            );
        }
        // Memory pressure shortens cold-slot retention without evicting siblings.
        let errors_now = crate::scene::pipeline::gpu_errors_seen();
        let urgent = errors.recovering || errors_now != errors.at_entry;
        if matches!(self.viewports.as_slice(), [view] if view.model_tile) {
            pipeline.note_model_slot(slots[0]);
        } else {
            let mut content = self
                .viewports
                .iter()
                .zip(slots)
                .filter_map(|(view, &slot)| view.content_viewport.then_some(slot));
            pipeline.note_layout_slot(match (content.next(), content.next()) {
                (Some(slot), None) => Some(slot),
                _ => None,
            });
        }
        let released = pipeline.release_idle_slots(device, slots, urgent);
        if released > 0 && crate::perf::enabled() {
            crate::perf_record!(
                "[perf] slots-released n={released} urgent={urgent} slots={}",
                pipeline.inners.len(),
            );
        }
        report_gpu_live(pipeline);
    }

    /// Upload what viewport `i` draws into its slot, unless the frame it
    /// drew last still stands.
    fn prepare_viewport<'a>(
        &'a self,
        pipeline: &mut MultiPipeline,
        pass: &mut FramePass<'a>,
        i: usize,
        vp: &'a ViewportData,
    ) {
        let FramePass { device, queue, headless, slots, lod_now, .. } = *pass;
        let wire_before = pipeline.inners[slots[i]].cached_wire_id;
        let _viewport_timer = ViewportTimer(crate::perf::enabled().then(iced::time::Instant::now), i);
        let turn = self.view_turn(pipeline, pass, i, vp);
        let owner_slot = turn.arena_owner_slot(pipeline);
        turn.adopt_base_arena(pipeline, owner_slot);
        turn.take_base_analytic(pipeline);
        let hatches = turn.share_hatches(pipeline);
        let texts = turn.text_donor(pipeline, owner_slot);
        let wipeouts = turn.wipeout_donor(pipeline);
        let (inner, arena_owner) = slot_and_owner(&mut pipeline.inners, slots[i], owner_slot);
        // A slot that drew a borrowed arena last frame and owns its content
        // now holds no arena of its own: build one.
        if inner.wire_borrowed && arena_owner.is_none() {
            inner.wire_borrowed = false;
            inner.cached_wire_id = u64::MAX;
            inner.cached_arena_id = u64::MAX;
        }
        if !headless {
            inner.sync_gpu_error_epoch();
        }
        // Do not latch rejected uploads as current content.
        let slot_errors_before = if headless {
            0
        } else {
            crate::scene::pipeline::gpu_errors_seen()
        };
        self.set_up_slot(&turn, inner);

        // ── Scene-render cache ────────────────────────────────────────
        // A pure cursor move — or any frame where the view, geometry,
        // selection and live preview are all unchanged — produces a
        // pixel-identical image. The resolve texture still holds it, so we
        // skip every geometry pass + the MSAA resolve (in `Pipeline::render`
        // via `skip_geometry`) and its per-frame O(N) scissor / LOD
        // recompute below, letting the frame reduce to a single blit. This
        // is the main fix for the per-mouse-move stall that scales with
        // drawing size. The ViewCube is excluded from the signature and
        // keeps updating in its own always-on pass, so cube hover still
        // tracks while the scene is cached.
        let Some(preview_wires) = turn.upload_direct_preview(inner) else {
            return;
        };
        let reused = Reused { hatches, texts, wipeouts, preview_wires };
        // Solids highlight in the halo mask too: a hover leaves the frame.
        let hover_changes_base = !vp.separate_wire_highlights;
        // The step the view draws its wires at and the levels of detail
        // ready for it: one that lands makes another frame. A view at
        // rest asks for the levels it lacks.
        let lod_step = lod_step(vp, turn.placement.size, headless, || {
            inner.faces_among_wires(vp.wire_content_id, || vp.wires.upgrade())
        });
        let (base_mark, base_chosen) = turn.base_lod_choice(inner, arena_owner, lod_step);
        let lod_mark = inner.choose_block_lod(lod_step, lod_now) ^ base_mark;
        inner.block_lod.set_base_chosen(base_chosen);
        let request = |wires, step| LodRequest { slot: slots[i], owner: owner_slot, arena_content: turn.arena_content, wires, step };
        if let (Some(step), true) = (lod_step, vp.lod_resting) {
            pass.lod_requests.push(request(turn.wires(), step));
        }
        let base_sig = render_signature(
            vp,
            &turn.placement,
            inner.preview_overlay_direct,
            hover_changes_base,
        );
        if turn.settle(inner, base_sig ^ lod_mark) {
            self.refresh_kept_frame(&turn, inner, arena_owner, hover_changes_base);
            return;
        }
        let Some(set) = turn.set() else {
            inner.render_sig = u64::MAX;
            inner.skip_geometry = true;
            return;
        };
        let mut shared = SharedUploads {
            arena_pool: &mut pipeline.arena_pool,
            block_geometry: &mut pipeline.block_geometry,
            wire_buffer_cache: &mut pipeline.wire_buffer_cache,
            mesh_batch_cache: &mut pipeline.mesh_batch_cache,
            point_buffers: &mut pipeline.point_buffers,
            hidden_placements: &mut pipeline.hidden_placements,
            analytic_base: &mut pipeline.analytic_base,
            analytic_base_unshared: &mut pipeline.analytic_base_unshared,
            shared_overlays: &mut pipeline.shared_overlays,
            previous_overlay: &mut pipeline.previous_overlay,
        };
        self.upload_view(&turn, inner, arena_owner, &mut shared, &set, reused);
        turn.cull_wires(inner, arena_owner, lod_step);
        // Blocks uploaded again this frame have no level yet: the frame
        // is drawn as chosen now, and so is its signature.
        let (base_mark, base_chosen) = turn.base_lod_choice(inner, arena_owner, lod_step);
        let lod_mark_after = inner.choose_block_lod(lod_step, lod_now) ^ base_mark;
        inner.block_lod.set_base_chosen(base_chosen);
        if lod_mark_after != lod_mark {
            inner.render_sig = base_sig ^ lod_mark_after;
        }
        // The arena patched or built this frame, and blocks uploaded
        // again, ask with what they hold now.
        if let (Some(step), true) = (lod_step, vp.lod_resting) {
            let asked = pass.lod_requests.iter_mut().rev().find(|request| request.slot == slots[i]);
            if let Some(asked) = asked {
                asked.wires = turn.wires();
            } else {
                pass.lod_requests.push(request(turn.wires(), step));
            }
        } else if let Some(step) = lod_step.filter(|_| {
            vp.navigating && inner.overlay_blocks.use_lod && !Scene::low_memory_viewing()
        }) {
            // A zoom can outgrow the window's ready level before the
            // mouse wheel stops. Queue the current step for the blocks
            // already on the device. Leave the base wire gather for rest.
            pass.lod_requests.push(request(None, step));
        }
        self.upload_viewcube(inner, queue, vp);

        turn.memory_stage("after-viewport");
        // A rejected allocation leaves buffers that are invalid but
        // indistinguishable from good ones at every cache key. Forget
        // them all, so the next frame rebuilds this slot instead of
        // drawing nothing for the rest of the session — which is what
        // sent a user to REGENALL to get the model back.
        if !headless && crate::scene::pipeline::gpu_errors_seen() != slot_errors_before {
            inner.forget_cached_keys();
        }
        if let Some(frame) = turn.frame_memory {
            pipeline.pending_frame_memory.store(frame, std::sync::atomic::Ordering::Relaxed);
        }
        // A viewport that built what it draws has just queued its
        // uploads. Send them now: the GPU copies them while the next
        // viewport builds, and their staging memory is recycled instead of
        // a whole sheet's being held until the frame is submitted.
        if !headless && inner.cached_wire_id != wire_before {
            pass.built_any = true;
            queue.submit([]);
            let _ = device.poll(iced::wgpu::PollType::Poll);
        }
    }

    /// Where viewport `i` draws and what its arena holds, once its slot has
    /// the shared text atlas and targets of its size.
    fn view_turn<'a>(
        &'a self,
        pipeline: &mut MultiPipeline,
        pass: &FramePass<'a>,
        i: usize,
        vp: &'a ViewportData,
    ) -> ViewTurn<'a> {
        let FramePass { device, queue, bounds, physical_size, scale, headless, slots, lod_now, profile_memory, .. } =
            *pass;
        let frame_memory = (profile_memory
            && pipeline.inners[slots[i]].cached_wire_id == u64::MAX
            && vp.wire_content_id != 0)
            .then(|| self.content_key());
        if let Some(frame) = frame_memory {
            report_frame_memory(frame, Some(i), "before-viewport", Some(device));
        }
        pipeline.share_text_atlas(device, queue, slots[i]);
        // Round texture coverage, retaining fractional raster placement.
        let placement = physical_viewport(
            Rectangle {
                x: (bounds.x + vp.screen_rect.x * bounds.width) * scale,
                y: (bounds.y + vp.screen_rect.y * bounds.height) * scale,
                width: vp.screen_rect.width * bounds.width * scale,
                height: vp.screen_rect.height * bounds.height * scale,
            },
            physical_size,
        );
        if !headless {
            pipeline.adopt_idle_targets(device, slots[i], placement.size, &self.scene_owner);
        }
        // What the wire arena draws: the shared scale-free base when the
        // view has one (and the slot holds storage arenas), else the
        // view's own set. Text, fills and highlights keep the view's.
        let base_wires = vp
            .arena_base
            .as_ref()
            .filter(|_| pipeline.inners[slots[i]].wire_const_bgl.is_some())
            .and_then(|base| Some((base, base.wires.upgrade()?)));
        let arena_content = base_wires.as_ref().map_or(vp.wire_content_id, |(base, _)| base.content_id);
        let arena_patch: Option<&(u64, Arc<crate::scene::WireGpuPatch>)> = match &base_wires {
            Some((base, _)) => base.patch.as_ref(),
            None => vp.wire_patch.as_ref(),
        };
        ViewTurn {
            device,
            queue,
            vp,
            index: i,
            slots,
            earlier: &self.viewports[..i],
            headless,
            scale,
            lod_now,
            placement,
            base: base_wires,
            arena_content,
            arena_patch,
            frame_memory,
        }
    }

    /// Upload what a view draws again: its fills, texts, faces, wires and
    /// solids, then the marks and the overlay over them.
    fn upload_view(
        &self,
        turn: &ViewTurn<'_>,
        inner: &mut crate::scene::pipeline::Pipeline,
        arena_owner: Option<&crate::scene::pipeline::Pipeline>,
        shared: &mut SharedUploads<'_>,
        set: &ViewSet,
        reused: Reused,
    ) {
        let ViewTurn { device, queue, vp, .. } = *turn;
        turn.note_see_through_wires(inner, set);
        let solid_fill_active = vp.fill_mode && vp.show_2d_solid_fills;
        let solid_visibility_key = turn.solid_visibility_key(inner, set, solid_fill_active);
        turn.memory_stage("before-fills");
        turn.upload_fills(inner, arena_owner, reused.hatches, reused.wipeouts);
        turn.upload_images_and_clouds(inner);
        turn.upload_texts(inner, arena_owner, set, reused.texts);
        inner.cached_fill_mode = vp.fill_mode;
        // Third component is the *selected-set* signature (not
        // selection_generation, which also bumps on hover) so a rollover
        // doesn't re-upload the static hatch / face3d buffers.
        inner.cached_epoch = (vp.geometry_epoch, vp.camera_generation, vp.selected_sig);
        turn.upload_faces(inner, set, solid_fill_active, solid_visibility_key);
        // Wire buffers are world-space, so a camera move alone doesn't
        // change them — only the view_proj uniform (uploaded every frame).
        // Gate the upload on the wire content id instead of the camera tick:
        // the Model wire set is held static, so its id is unchanged across
        // camera moves and the vertex re-pack + GPU write is skipped. Kept
        // independent of the `cur_key` block so a preview/interim wire change
        // still uploads even when the camera didn't move.
        turn.memory_stage("before-wire-upload");
        turn.upload_wires(inner, arena_owner, shared, set);
        let lent = lent_arena(inner, arena_owner);
        let glyph_layout = inner.point_glyph_bgl.clone();
        inner.points.prepare(
            device,
            queue,
            &glyph_layout,
            shared.point_buffers,
            &vp.points,
            (&set.draw_depths, vp.draw_depth_generation),
        );
        turn.memory_stage("after-wire-upload");
        turn.upload_meshes(inner, shared);
        let (selected_annotation_changed, annotation_context_changed) =
            annotation_sources_changed(inner, vp);
        // Selection / hover highlight overlay — tinted copies of just the
        // picked solids, rebuilt only when the highlight set (or geometry)
        // changes. Drawn over the static batch so the base never re-packs.
        highlight_meshes(inner, vp, selected_annotation_changed || annotation_context_changed);
        // After the solids: their edges go into the mask of their faces.
        self.prepare_wire_highlights(turn, inner, &set.arena_wires, &set.draw_depths, lent);
        inner.prepare_selection_hatches(device, queue, &vp.selection_hatches);
        inner.prepare_halo_wires(device, queue, &vp.halo_wires, &set.draw_depths);
        inner.prepare_wire_highlight_overlay(device, vp.separate_wire_highlights, true);
        // Live overlay (command preview / interim / grip drag) — small and
        // refreshed every frame it's present, so a drag never re-uploads
        // the resident base wire buffer.
        if !reused.preview_wires {
            inner.upload_preview_wires(device, queue, &vp.preview_wires[..], &set.draw_depths);
            inner.upload_preview_text(device, queue, &vp.preview_text_verts[..]);
        }
        turn.update_view_culls(inner);
        turn.memory_stage("before-overlay");
        let overlay_analytical = turn.place_analytical(inner, arena_owner, shared, set);
        turn.upload_overlay(inner, shared, set, overlay_analytical);
        turn.show_motion_preview(inner, set);
    }

    /// The parts of a slot every frame sets, whether its geometry is drawn
    /// again or not: the targets, the halo, the background and the uniforms.
    fn set_up_slot(&self, turn: &ViewTurn<'_>, inner: &mut crate::scene::pipeline::Pipeline) {
        let ViewTurn { device, queue, vp, scale, headless, placement, .. } = *turn;
        // Pipeline slots are addressed by list index, but off-canvas
        // viewports are dropped from the list — so a slot can be reused by a
        // DIFFERENT viewport across frames (e.g. the first viewport scrolls
        // off the canvas and the second slides into its slot). When that
        // happens every cache key below belongs to the previous occupant;
        // reset them so wires, text, hatches, meshes and Face3D all
        // re-upload for the new viewport instead of showing the previous
        // one's (differently frustum-culled) content — which otherwise makes
        // the surviving viewport's text/geometry vanish.
        if inner.slot_id != vp.instance_id {
            inner.slot_id = vp.instance_id;
            inner.slot_owner = self.scene_owner.clone();
            inner.forget_cached_keys();
        }
        let clip_size = placement.size;
        inner.viewport = Some(placement);
        inner.ensure_depth_texture(device, clip_size);
        if vp.show_viewcube {
            let viewcube_side = (crate::scene::VIEWCUBE_RENDER_PX.ceil() * scale)
                .ceil()
                .max(1.0) as u32;
            inner
                .viewcube
                .ensure_depth_texture(device, Size::new(viewcube_side, viewcube_side));
        } else {
            inner.viewcube.release_targets();
        }
        inner.upload_blit_uv(queue, placement.uv_offset, placement.uv_scale);
        // The halo stays behind other objects only where the frame is
        // cleared to a known plain colour.
        let plain = vp.background_image.is_none()
            && vp.live_map.is_none()
            && vp.environment_image.is_none()
            && vp.clip_boundary_ndc.is_empty()
            && !inner.skip_background
            && self.bg_color[3] >= 1.0;
        let [r, g, b, _] = self.bg_color;
        inner.upload_halo(
            queue,
            self.selection_color[3],
            self.selection_widen,
            self.selection_halo,
            self.selection_glow,
            plain.then_some([r, g, b]),
        );
        inner.upload_background_images(
            device,
            queue,
            vp.background_image.as_ref(),
            vp.environment_image.as_ref(),
        );
        // The scene works in logical pixels; an image background keeps
        // its size in device pixels.
        let mut uniforms = vp.uniforms;
        // The image's size and offset are in device pixels.
        for value in &mut uniforms.background_image_transform {
            *value /= scale.max(1e-3);
        }
        // The pixels of this frame's target per logical pixel.
        uniforms.pixel_scale[1] = scale.max(1e-3);
        inner.block_view = vp.arena_base
            .as_ref()
            .and_then(|base| base.draw_window)
            .filter(|_| !headless && uniforms.lineweight_scale.is_finite())
            .map(|window| window.draw_bounds(uniforms.lineweight_scale));
        inner.upload_uniforms(device, queue, &uniforms);
        inner.upload_live_map(device, queue, vp.live_map.as_deref(), &uniforms);
        inner.set_draw_order_share(queue, vp.draw_order_share);
    }

    /// The highlights and the ViewCube over a frame that is kept.
    fn refresh_kept_frame(
        &self,
        turn: &ViewTurn<'_>,
        inner: &mut crate::scene::pipeline::Pipeline,
        arena_owner: Option<&crate::scene::pipeline::Pipeline>,
        hover_changes_base: bool,
    ) {
        let ViewTurn { device, queue, vp, .. } = *turn;
        // The solids the halo mask rings: the frame is kept, so a
        // selection or hover change reaches them here.
        highlight_meshes(inner, vp, false);
        // The outlines of the selected and hovered objects are built
        // again for the zoom step the view rests at (they keep their
        // step while it moves): a kept frame takes them as well.
        let (selected_outline, hovered_outline) = annotation_sources_changed(inner, vp);
        if !hover_changes_base
            && (inner.cached_hover_generation != Some(vp.hover_generation)
                || selected_outline
                || hovered_outline)
        {
            if let (Some(wires), Some(depths)) = (turn.wires(), vp.draw_depths.upgrade()) {
                let lent = lent_arena(inner, arena_owner);
                self.prepare_wire_highlights(turn, inner, &wires, &depths, lent);
                inner.prepare_selection_hatches(device, queue, &vp.selection_hatches);
                inner.prepare_halo_wires(device, queue, &vp.halo_wires, &depths);
                inner.prepare_wire_highlight_overlay(device, true, true);
            } else {
                inner.prepare_wire_highlight_overlay(device, false, false);
            }
        } else {
            let hatches = inner.prepare_selection_hatches(device, queue, &vp.selection_hatches);
            let halo = vp
                .draw_depths
                .upgrade()
                .is_some_and(|depths| inner.prepare_halo_wires(device, queue, &vp.halo_wires, &depths));
            inner.prepare_wire_highlight_overlay(device, vp.separate_wire_highlights, hatches || halo);
        }
        self.upload_viewcube(inner, queue, vp);
    }

    fn upload_viewcube(
        &self,
        inner: &mut crate::scene::pipeline::Pipeline,
        queue: &iced::wgpu::Queue,
        vp: &ViewportData,
    ) {
        if vp.show_viewcube {
            inner.viewcube.upload(
                queue,
                vp.cam_rotation,
                vp.compass_rotation,
                vp.hover_region,
                vp.viewcube_opacity,
                self.viewcube_text_color,
            );
        }
    }
}

/// Mark the picked solids of a view again when the highlight set, or the
/// solids, changed, or when `forced`.
fn highlight_meshes(inner: &mut crate::scene::pipeline::Pipeline, vp: &ViewportData, forced: bool) {
    let hl_key = (
        Arc::as_ptr(&vp.meshes) as usize as u64,
        vp.selection_generation,
    );
    if hl_key != inner.cached_highlight_key
        || inner.cached_mesh_hover_generation != Some(vp.hover_generation)
        || forced
    {
        inner.update_mesh_highlight(
            &vp.selected_handles,
            &vp.hover_handles,
            &vp.annotation_context_wires,
            &vp.selected_annotation_context_wires,
        );
        inner.cached_highlight_key = hl_key;
        inner.cached_mesh_hover_generation = Some(vp.hover_generation);
    }
}

/// Take note of the device errors since the last frame. After an error the
/// shared caches are emptied, so that the frame builds them again; returns
/// whether it does.
fn recover_from_gpu_errors(pipeline: &mut MultiPipeline, headless: bool, errors_at_entry: usize) -> bool {
    let mut recovering = !headless && pipeline.gpu_error_epoch != errors_at_entry;
    if !headless {
        if recovering {
            pipeline.gpu_error_streak = pipeline.gpu_error_streak.saturating_add(1);
            pipeline.gpu_clean_frames = 0;
        } else {
            // Not every prepare is followed by a draw that can fail, so one
            // clean prepare does not end a run of failing frames.
            pipeline.gpu_clean_frames = pipeline.gpu_clean_frames.saturating_add(1);
            if pipeline.gpu_clean_frames >= 8 {
                pipeline.gpu_error_streak = 0;
            }
        }
    }
    // Rebuilding the caches answers a rejected allocation. When the
    // frame keeps failing after that, the fault is in the draw itself:
    // rebuilding again only re-uploads the whole scene every frame, and
    // that memory piles up until the system runs out (#3189). Keep the
    // caches then, and retry the rebuild only now and then.
    const REBUILD_TRIES: u32 = 4;
    const RETRY_EVERY: u32 = 256;
    let streak = pipeline.gpu_error_streak;
    if !headless && streak > REBUILD_TRIES && !streak.is_multiple_of(RETRY_EVERY) {
        static REPORTED: std::sync::Once = std::sync::Once::new();
        REPORTED.call_once(|| {
            eprintln!(
                "[gpu] every frame fails the same way; keeping GPU caches instead of rebuilding them each frame"
            );
        });
        pipeline.gpu_error_epoch = errors_at_entry;
        for inner in &mut pipeline.inners {
            inner.absorb_gpu_errors(errors_at_entry);
        }
        recovering = false;
    }
    if recovering {
        pipeline.wire_buffer_cache.clear();
        pipeline.shared_overlays.clear();
        pipeline.text_atlas = None;
        pipeline.analytic_base = None;
        pipeline.analytic_base_unshared = None;
        pipeline.mesh_batch_cache.clear();
        pipeline.block_geometry.clear();
        pipeline.previous_overlay = Default::default();
        pipeline.wire_lod.clear();
        pipeline.gpu_error_epoch = errors_at_entry;
    }
    recovering
}

/// Hand the base arena levels built since the last frame to their arenas.
#[cfg(not(target_arch = "wasm32"))]
fn install_built_levels(
    pipeline: &mut MultiPipeline,
    queue: &iced::wgpu::Queue,
    lod_now: crate::scene::pipeline::wire_lod::Now,
) {
    // Base arena levels built since, before the views draw: each
    // goes to the arena it was built for, wherever that is now; the
    // rest are let go.
    let mut no_room = Vec::new();
    for (arena, level) in pipeline.wire_lod.take_built() {
        let step = level.step;
        let mut level = Some(level);
        for inner in &mut pipeline.inners {
            let Some(owned) = inner.wire_arena.as_mut() else {
                continue;
            };
            let Some(built) = level.take() else {
                break;
            };
            match owned.install_level(arena, built, queue, lod_now) {
                crate::scene::pipeline::wire_arena::Installed::Done => break,
                crate::scene::pipeline::wire_arena::Installed::NoRoom => {
                    no_room.push((arena, step));
                    break;
                }
                crate::scene::pipeline::wire_arena::Installed::NotHere(back) => {
                    level = Some(*back);
                }
            }
        }
    }
    for (arena, step) in no_room {
        pipeline.wire_lod.base_no_room(arena, step);
    }
}

/// The zoom step a view draws its wires at, `None` for the full detail: a
/// perspective view, a capture (headless), and a view whose wires are tested
/// against shaded or hidden faces, where a thinned chord could sink under the
/// surface it lies on. The faces of blocks come among the wires.
pub(super) fn lod_step(
    vp: &ViewportData,
    clip: Size<u32>,
    headless: bool,
    faces_among_wires: impl FnOnce() -> bool,
) -> Option<i32> {
    let faces = (vp.mesh_fill || vp.hidden_line)
        && (!vp.meshes.is_empty() || !vp.face3d_wires.is_empty() || faces_among_wires());
    if headless || faces || !crate::scene::pipeline::wire_lod::enabled() {
        return None;
    }
    crate::scene::pipeline::wire_lod::view_step(vp.uniforms.view_rot, [clip.width, clip.height])
}

/// Ask `pool` for the levels of detail a view lacks at `step`, once
/// every view of frame `now` has drawn: its block arenas' and its base
/// arena's (`owner`'s when it draws that one's).
#[allow(clippy::too_many_arguments)]
fn request_lod_levels(
    inner: &crate::scene::pipeline::Pipeline,
    owner: Option<&crate::scene::pipeline::Pipeline>,
    arena_content: u64,
    wires: Option<Arc<Vec<WireModel>>>,
    step: i32,
    pool: &crate::scene::pipeline::wire_lod::LevelPool,
    device: &iced::wgpu::Device,
    queue: &iced::wgpu::Queue,
    now: crate::scene::pipeline::wire_lod::Now,
) {
    if let Some(layout) = inner.block_lod_layout() {
        inner.block_lod.request(pool, step, now, device, queue, layout);
    }
    let source = if inner.wire_borrowed { owner } else { Some(inner) };
    let arena = source
        .filter(|source| source.wire_arena_id == arena_content)
        .and_then(|source| source.wire_arena.as_ref());
    if let (Some(arena), Some(wires)) = (arena, wires) {
        arena.request_levels(step, &wires, pool, device, queue, now);
    }
}
