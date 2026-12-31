//! Building what a view draws from the scene.

use super::*;
use document::entities::ViewportRenderMode;

mod drawn_wires;
mod fills;
#[cfg(not(target_arch = "wasm32"))]
mod offscreen;
mod overlay;
mod uniforms;
use drawn_wires::ViewWires;
use fills::ViewFills;
use overlay::ViewOverlay;

/// Cumulative stage times for the PERF trace: which step of building a
/// viewport's data is slow after an edit. The clock covers the whole
/// body, the wire-source acquisition included — it used to start after
/// that acquisition, one line below the `mark("wires")` meant to
/// report it, so `vp-build wires=` read 0.0 ms however long it took and
/// an edit frame measured at `build=141.52ms` reported 0.0 ms for every
/// stage it had.
#[derive(Clone, Copy)]
struct BuildClock(Option<iced::time::Instant>);

impl BuildClock {
    fn mark(self, stage: &str) {
        if let Some(started) = self.0 {
            crate::perf_record!(
                "[perf] vp-build {stage}={:.1}ms",
                started.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
}

/// The part of a viewport's rectangle on the canvas.
#[derive(Clone, Copy)]
struct VisiblePart {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    /// The part in the rectangle's own units: its corner and its size.
    crop: [f32; 4],
}

impl VisiblePart {
    /// Clip the viewport rect to the canvas; size the per-viewport MSAA
    /// / depth / resolve textures to that visible portion. Sizing them
    /// to the full vp rect would blow past wgpu's per-dimension texture
    /// limit (8192 on common GPUs) once paper-space zoom grows the rect
    /// far enough off the canvas. `None` when under a pixel is visible.
    fn of(full: Rectangle, canvas: (f32, f32)) -> Option<Self> {
        if full.width <= 0.0 || full.height <= 0.0 {
            return None;
        }
        let visible_x = full.x.max(0.0);
        let visible_y = full.y.max(0.0);
        let visible_x_end = (full.x + full.width).min(canvas.0);
        let visible_y_end = (full.y + full.height).min(canvas.1);
        let visible_w = (visible_x_end - visible_x).max(0.0);
        let visible_h = (visible_y_end - visible_y).max(0.0);
        if visible_w < 1.0 || visible_h < 1.0 {
            return None;
        }
        let uo = ((visible_x - full.x) / full.width).clamp(0.0, 1.0);
        let vo = ((visible_y - full.y) / full.height).clamp(0.0, 1.0);
        let us = (visible_w / full.width).clamp(0.0, 1.0);
        let vs = (visible_h / full.height).clamp(0.0, 1.0);
        Some(Self { x: visible_x, y: visible_y, width: visible_w, height: visible_h, crop: [uo, vo, us, vs] })
    }
}

/// The view whose data is built, and how it is shown.
struct ViewFrame<'a> {
    inst: &'a ViewportInstance,
    canvas: (f32, f32),
    visible: VisiblePart,
    display: ViewportDisplaySettings,
    flags: RenderModeFlags,
    view_wireframe: bool,
    show_interaction: bool,
    show_viewcube: bool,
    hover_region: Option<usize>,
    force_rasterize: bool,
    clock: BuildClock,
}

impl ViewFrame<'_> {
    /// A content viewport of a paper layout, not its sheet or a Model tile.
    fn is_content_viewport(&self) -> bool {
        !self.inst.paper_sheet && self.inst.tile_idx.is_none() && self.inst.handle != document::Handle::NULL
    }
}

/// What a view draws, gathered from the scene.
struct ViewContent {
    wires: ViewWires,
    overlay: ViewOverlay,
    uniforms: Uniforms,
    fills: ViewFills,
    meshes: Arc<MeshList>,
    point_clouds: Arc<crate::scene::model::point_cloud::PointCloudSet>,
    draw_depths: Arc<crate::scene::slot_table::DrawDepthMap>,
    text_verts: Arc<TextSet>,
    preview_text_verts: Arc<Vec<crate::scene::pipeline::text_gpu::TextVertex>>,
}

impl Scene {
    /// Build the unified multi-viewport `Primitive` for the current layout.
    /// Model layout → one full-window viewport (more once tiled); paper
    /// layout → one viewport per floating content viewport. Each entry is
    /// rendered into its own screen rectangle by its own inner pipeline.
    pub fn build_viewports(
        &self,
        bounds: Rectangle,
        model_render_mode: document::entities::ViewportRenderMode,
        _hover_region: Option<usize>,
        show_viewcube: bool,
        show_interaction: bool,
        viewcube_text_color: [f32; 4],
    ) -> Primitive {
        let nav_build_started = iced::time::Instant::now();
        let perf_nav = self.take_nav_perf();
        // Hover comes from the scene cell driven by the app-level
        // `CursorMoved` handler — the cube overlay sits above the shader
        // and would otherwise mask the move event from `Program::update`.
        let hover_region = show_interaction
            .then(|| self.view_state.viewcube_hover.get())
            .flatten();
        self.selection.borrow_mut().view.vp_size = (bounds.width, bounds.height);
        if bounds.height > 0.0 {
            self.set_render_aspect(bounds.width / bounds.height);
            self.set_render_pixel_scale(bounds.width, bounds.height);
        }
        let canvas = (bounds.width.max(1.0), bounds.height.max(1.0));
        let mut instances = self.active_viewports(canvas.0, canvas.1, model_render_mode);
        let views_ms = nav_build_started.elapsed().as_secs_f64() * 1000.0;
        self.push_sheet_over(&mut instances, show_interaction, true);
        let split_ms = nav_build_started.elapsed().as_secs_f64() * 1000.0;
        // Transparent clear — outside drawn geometry the resolve texture
        // stays at alpha=0, so the alpha-blended blit reveals the container
        // background (model bg, or the desk colour in a paper layout).
        let bg_color = [0.0, 0.0, 0.0, 0.0];
        // A content viewport left out has less than a pixel on the canvas:
        // `viewport_screen_rect` never makes one smaller than that.
        let mut off_canvas = Vec::new();
        let viewports: Vec<ViewportData> = instances
            .iter()
            .filter_map(|inst| {
                let force = self.refresh_consume(self.instance_id_for(inst));
                let data = self.viewport_data_for(
                    inst,
                    canvas,
                    hover_region,
                    show_viewcube,
                    show_interaction,
                    force,
                );
                if data.is_none() && inst.tile_idx.is_none() && !inst.paper_sheet {
                    off_canvas.push(self.render_instance_id(inst));
                }
                data
            })
            .collect();
        let built_ms = nav_build_started.elapsed().as_secs_f64() * 1000.0;
        if built_ms >= 1.0 {
            crate::perf_record!(
                "[perf] views-build total={built_ms:.1}ms views={views_ms:.1} sheet-split={:.1} data={:.1} viewports={}",
                split_ms - views_ms,
                built_ms - split_ms,
                viewports.len(),
            );
        }
        // Empty viewports → blit nothing; the container background (model bg
        // or the paper desk colour) stays visible.
        let perf_nav = perf_nav.map(|mut sample| {
            sample.build_ms = nav_build_started.elapsed().as_secs_f64() * 1000.0;
            sample
        });
        Primitive {
            scene_owner: std::sync::Arc::downgrade(&self.epochs.render_lifetime),
            geometry_epoch: self.epochs.geometry_epoch,
            display_scale: Some(std::sync::Arc::clone(&self.view_state.last_display_scale)),
            viewports,
            bg_color,
            viewcube_text_color,
            selection_color: self.display_settings.selection_color,
            selection_effect: true,
            selection_glow: self.display_settings.selection_effect,
            selection_widen: self.display_settings.selection_widen,
            selection_halo: self.display_settings.selection_halo,
            nav_perf: perf_nav,
            off_canvas,
            layer_pick: self.take_layer_pick_source(),
        }
    }

    /// What `build` makes of a view, for a picture off the screen. Nothing draws
    /// it again when the points come that its views ask for, and a plot draws a
    /// view in parts that have to match.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn for_a_picture<T>(&self, build: impl Fn() -> T) -> T {
        use crate::scene::model::point_cloud::detail;
        let before = detail::arrivals();
        self.view_state.picture.set(true);
        let mut made = build();
        if detail::settle() != before {
            made = build();
        }
        self.view_state.picture.set(false);
        made
    }

    /// Build a single-pane Model primitive: the viewport for tile `tile_idx`,
    /// filling the shader widget's own `bounds` (= the pane rectangle the
    /// `pane_grid` laid out). Each Model pane is its own shader widget, so the
    /// camera matrices use the pane aspect for free and the primitive owns
    /// pipeline slot `tile_idx`. The active tile renders the live camera /
    /// render-mode; the rest use their stored snapshot.
    pub(in crate::scene) fn build_viewport_for_pane(
        &self,
        bounds: Rectangle,
        tile_idx: usize,
        model_render_mode: document::entities::ViewportRenderMode,
        show_viewcube: bool,
        show_interaction: bool,
        viewcube_text_color: [f32; 4],
    ) -> Primitive {
        let hover_region = show_interaction
            .then(|| self.view_state.viewcube_hover.get())
            .flatten();
        let canvas = (bounds.width.max(1.0), bounds.height.max(1.0));
        let bg_color = [0.0, 0.0, 0.0, 0.0];
        let tiles = self.view_state.model_tiles.borrow();
        let Some(tile) = tiles.get(tile_idx) else {
            return Primitive {
                scene_owner: std::sync::Arc::downgrade(&self.epochs.render_lifetime),
                geometry_epoch: self.epochs.geometry_epoch,
                display_scale: Some(std::sync::Arc::clone(&self.view_state.last_display_scale)),
                viewports: vec![],
                bg_color,
                viewcube_text_color,
                selection_color: self.display_settings.selection_color,
                selection_effect: true,
                selection_glow: self.display_settings.selection_effect,
                selection_widen: self.display_settings.selection_widen,
                selection_halo: self.display_settings.selection_halo,
                nav_perf: None,
                off_canvas: Vec::new(),
                layer_pick: None,
            };
        };
        let active = self.view_state.active_model_tile.get();
        let is_active = tile_idx == active;
        if is_active && canvas.1 > 0.0 {
            self.set_render_aspect(canvas.0 / canvas.1);
            self.set_render_pixel_scale(canvas.0, canvas.1);
        }
        let nav_build_started = iced::time::Instant::now();
        let perf_nav = if is_active {
            self.take_nav_perf()
        } else {
            None
        };
        let camera = if is_active {
            self.view_state.camera.borrow().clone()
        } else {
            tile.camera.clone()
        };
        let inst = ViewportInstance {
            handle: Handle::NULL,
            tile_idx: Some(tile_idx),
            // Fills the whole widget (= pane); normalized rect is (0,0,1,1).
            screen_rect: Rectangle {
                x: 0.0,
                y: 0.0,
                width: canvas.0,
                height: canvas.1,
            },
            camera,
            render_mode: if is_active {
                model_render_mode
            } else {
                tile.render_mode
            },
            active: is_active,
            grid_on: tile.grid_on,
            spacing: tile.spacing,
            paper_sheet: false,
            sheet_over: false,
        };
        let force = self.refresh_consume(self.instance_id_for(&inst));
        let viewports = self
            .viewport_data_for(
                &inst,
                canvas,
                hover_region,
                show_viewcube,
                show_interaction,
                force,
            )
            .into_iter()
            .collect();
        let perf_nav = perf_nav.map(|mut sample| {
            sample.build_ms = nav_build_started.elapsed().as_secs_f64() * 1000.0;
            sample
        });
        Primitive {
            scene_owner: std::sync::Arc::downgrade(&self.epochs.render_lifetime),
            geometry_epoch: self.epochs.geometry_epoch,
            display_scale: Some(std::sync::Arc::clone(&self.view_state.last_display_scale)),
            viewports,
            bg_color,
            viewcube_text_color,
            selection_color: self.display_settings.selection_color,
            selection_effect: true,
            selection_glow: self.display_settings.selection_effect,
            selection_widen: self.display_settings.selection_widen,
            selection_halo: self.display_settings.selection_halo,
            nav_perf: perf_nav,
            // A Model pane fills its own widget: no viewport of it is off.
            off_canvas: Vec::new(),
            layer_pick: self.take_layer_pick_source(),
        }
    }

    /// Build one `ViewportData` from a `ViewportInstance`: gathers the
    /// viewport's geometry (full model for the Model view / `Handle::NULL`,
    /// or the layer-frozen subset for a paper viewport), its camera
    /// uniforms, and the normalized screen rectangle.
    pub(super) fn viewport_data_for(
        &self,
        inst: &ViewportInstance,
        canvas: (f32, f32),
        hover_region: Option<usize>,
        show_viewcube: bool,
        show_interaction: bool,
        force_rasterize: bool,
    ) -> Option<ViewportData> {
        let clock = BuildClock(crate::perf::enabled().then(iced::time::Instant::now));
        let display = self.viewport_display_settings(inst);
        let mut flags = render_mode_flags(inst.render_mode);
        if let Some(style) = display.visual_style.as_ref() {
            if flags.mesh_fill && style.face_lighting_quality == 1 {
                flags.flat_shade = true;
            }
        }
        let view_wireframe = !flags.face3d_fill;

        let visible = VisiblePart::of(inst.screen_rect, canvas)?;
        let view = ViewFrame {
            inst,
            canvas,
            visible,
            display,
            flags,
            view_wireframe,
            show_interaction,
            show_viewcube,
            hover_region,
            force_rasterize,
            clock,
        };
        let mut wires = self.view_wires(&view)?;
        let mut overlay = self.view_overlay(&view, &wires);
        clock.mark("preview-hatches");

        let lighting_block = if inst.paper_sheet {
            self.current_layout_block_handle()
        } else {
            self.content_render_block_handle()
        };

        let mut uniforms = self.view_uniforms(&view);
        if overlay.preview_wires.iter().any(|wire| wire.name == "from_guide") {
            scale_from_guide_dashes(
                Arc::make_mut(&mut overlay.preview_wires).as_mut_slice(),
                uniforms.world_per_pixel,
                uniforms.linetype_scale,
            );
        }
        clock.mark("before-lighting");
        self.apply_document_lighting(&mut uniforms, lighting_block, &wires.vp_frozen, inst);
        clock.mark("lighting");

        let fills = self.view_fills(&view, &wires);
        // The paper sheet shows the layout's own 2-D content (fills, borders,
        // annotation) — never the model's 3-D solids. Those are drawn inside
        // the floating content viewports, whose model camera + per-viewport
        // scissor place and clip them correctly. Feeding the model mesh set to
        // the sheet piles every solid onto the paper origin, because the sheet
        // camera works in paper coordinates, not model space — the same reason
        // the sheet excludes model hatches and wires above.
        let meshes = if inst.paper_sheet {
            Arc::new(Vec::new())
        } else {
            self.with_arch_bodies(
                self.meshes_for_viewport(inst.handle, &wires.vp_frozen),
                &inst.camera,
                inst.handle,
                &wires.vp_frozen,
            )
        };
        let point_clouds = self.view_point_clouds(&view, &wires);
        clock.mark("meshes-clouds");

        let draw_depths = self.draw_depth_map();
        clock.mark("meshes-depths");
        let text_verts = self.view_text(&view, &mut wires, &draw_depths);
        clock.mark("text");
        // Grip-drag / command-preview glyphs, excluded from the epoch-cached base
        // gather above. Two sources, both tiny (one operation's worth) and walked
        // per frame: the overlay wires' own glyphs (MOVE / COPY / ROTATE / SCALE /
        // STRETCH / MIRROR ghosts carry text_verts) and `self.previews.preview_text` (the
        // grip-slide fast path, which emits bare glyphs with empty preview_wires).
        // The two never overlap — a slide leaves preview_wires empty — so a plain
        // concat is correct, no double-draw (issue #316).
        let preview_text_verts = {
            let mut pv: Vec<crate::scene::pipeline::text_gpu::TextVertex> = Vec::new();
            for w in overlay.preview_wires.iter() {
                if !w.text_verts.is_empty() {
                    pv.extend_from_slice(&w.text_verts);
                }
            }
            if overlay.live {
                pv.extend_from_slice(&self.previews.preview_text);
            }
            Arc::new(pv)
        };
        let content = ViewContent {
            wires,
            overlay,
            uniforms,
            fills,
            meshes,
            point_clouds,
            draw_depths,
            text_verts,
            preview_text_verts,
        };
        Some(self.view_data(&view, content))
    }

    /// The data of a view that draws `content`.
    fn view_data(&self, view: &ViewFrame<'_>, content: ViewContent) -> ViewportData {
        let ViewContent { wires, overlay, uniforms, fills, meshes, point_clouds, draw_depths, .. } = content;
        let ViewFrame { inst, canvas, visible, ref display, flags, view_wireframe, show_interaction, .. } = *view;
        let clip_boundary_ndc = self.view_clip_boundary(view);
        let navigating = !inst.paper_sheet && self.navigating_lod();
        let point_cloud_light = self.view_cloud_light(view, navigating, &point_clouds, &draw_depths);
        let (interaction_selected, interaction_hover, interaction_sig) =
            self.lit_objects(show_interaction, &wires.concealed);
        ViewportData {
            // Stable per-viewport identity, so a reused pipeline slot can tell it
            // changed occupant and reset its caches.
            instance_id: self.render_instance_id(inst),
            active: inst.active,
            model_tile: inst.tile_idx.is_some() && self.session.current_layout == "Model",
            content_viewport: !inst.paper_sheet
                && inst.tile_idx.is_none()
                && !inst.handle.is_null(),
            reuse_visibility_buffers: self.only_visibility_changed(),
            force_rasterize: view.force_rasterize,
            full_mesh_detail: false,
            wires: Arc::downgrade(&wires.all),
            _wires_copy: (!self.is_resident_wire_set(&wires.all)).then(|| Arc::clone(&wires.all)),
            points: wires.points,
            arena_base: wires.arena_base,
            clip_boundary_ndc,
            preview_wires: overlay.preview_wires,
            annotation_context_wires: overlay.annotation_context_wires,
            selected_annotation_context_wires: overlay.selected_annotation_context_wires,
            preview_hatches: overlay.preview_hatches,
            selection_hatches: overlay.selection_hatches,
            halo_wires: overlay.halo_wires,
            face3d_wires: wires.face3d,
            text_verts: content.text_verts,
            preview_text_verts: content.preview_text_verts,
            // Only the depths this viewport draws with: a sheet's own objects,
            // or model content.
            draw_depth_generation: self.draw_depth_side_generation(inst.paper_sheet),
            draw_depths: Arc::downgrade(&draw_depths),
            mesh_orders: self.solid_draw_order(),
            _draw_depths_copy: None,
            hatches: fills.hatches,
            wipeout_hatches: fills.wipeouts,
            images: fills.images,
            point_cloud_clip: if point_clouds.clouds.is_empty() {
                Vec::new()
            } else {
                // The view's own slice first: only so many planes clip.
                [wires.look.planes.clone(), self.live_section_clip_planes()].concat()
            },
            point_clouds,
            point_cloud_light,
            meshes,
            background_image: display.background.image.clone(),
            environment_image: display.background.environment.clone(),
            live_map: show_interaction.then(|| self.map_in_view(inst, &uniforms)).flatten(),
            uniforms,
            view_dir: (inst.camera.rotation * glam::Vec3::NEG_Z).normalize_or(glam::Vec3::NEG_Z),
            cam_rotation: inst.camera.view_rotation_mat() * self.cube_mat(),
            compass_rotation: inst.camera.view_rotation_mat(),
            // Only the active viewport gets the hovered-region highlight.
            hover_region: if inst.active { view.hover_region } else { None },
            viewcube_opacity: self.view_state.viewcube_opacity.get(),
            // The cube shows only on the active viewport, and only while the
            // caller (the widget) says there is room for it beside the render
            // bar — so it hides adaptively when the viewport gets narrow.
            show_viewcube: inst.active && view.show_viewcube,
            fill_mode: self.session.document.header.fill_mode,
            view_wireframe,
            show_2d_solid_fills: flags.show_2d_solid_fills,
            draw_order_share: draw_order_share(inst),
            mesh_fill: flags.mesh_fill,
            show_3d_edges: flags.show_3d_edges,
            // The wireframe styles show silhouettes by DISPSILH alone; the
            // style's silhouette edges apply to the shaded and hidden ones.
            display_silhouette: flags.hidden_line
                || self.session.document.header.display_silhouette
                || (!view_wireframe
                    && display.visual_style.as_ref().is_some_and(|style| {
                        style.silhouette_width > 0 && style.edges_visible()
                    })),
            hidden_line: flags.hidden_line,
            // VSOCCLUDEDEDGES, or the style's obscured edge flag (4).
            occluded_edges: flags.hidden_line
                && (self.display_settings.occluded_edges
                    || display
                        .visual_style
                        .as_ref()
                        .is_some_and(|style| style.edge_style & 4 != 0)),
            // Interaction LOD: suppress the costly hatch pass while the view is
            // actively moving; the scene-render cache holds the full-quality
            // (hatched) frame once it settles. Only applied to the on-screen
            // Model / paper content — the paper *sheet* keeps its fills.
            skip_hatch: self.hatch_lod_enabled() && navigating,
            navigating,
            lod_resting: !self.navigating_lod() && self.geometry_quiet(),
            // A floating viewport shows the page behind it unless it has a
            // background of its own.
            skip_background: inst.sheet_over
                || (!inst.paper_sheet
                    && self.session.current_layout != "Model"
                    && display.background.params[0] < 0.5),
            points_alone: false,
            geometry_epoch: self.epochs.geometry_epoch,
            frame_epoch: if !inst.paper_sheet && inst.tile_idx.is_none() && !inst.handle.is_null() {
                self.epochs.viewport_frame_epoch(inst.handle)
            } else {
                self.epochs.geometry_epoch
            },
            camera_generation: self.epochs.camera_generation,
            wire_content_id: wires.content_id,
            wire_patch: wires.patch,
            selected_handles: interaction_selected,
            hover_handles: interaction_hover,
            selection_generation: self
                .session.selection_set.selection_generation
                .wrapping_mul(2)
                .wrapping_add(u64::from(!show_interaction)),
            hover_generation: self
                .highlights.hover_generation
                .wrapping_mul(2)
                .wrapping_add(u64::from(!show_interaction)),
            // Hover and selection are a halo composited from an overlay over
            // the cached frame: the objects keep their own look, and a hover
            // no longer rasterises the viewport again.
            separate_wire_highlights: true,
            selected_sig: interaction_sig,
            // `screen_rect` carries the *visible* sub-rectangle in normalized
            // canvas coords — that's what `Pipeline::prepare` uses to size
            // the per-viewport textures and what `Primitive::render` uses to
            // pick the surface destination. The UV crop uniform reads as
            // identity here, since the texture already covers exactly the
            // visible portion.
            screen_rect: Rectangle {
                x: visible.x / canvas.0,
                y: visible.y / canvas.1,
                width: visible.width / canvas.0,
                height: visible.height / canvas.1,
            },
        }
    }

    /// A paper content viewport with a non-rectangular clip entity gets its
    /// boundary projected into this render target's NDC (paper shape mapped
    /// through the same visible-sub-rect crop as the content). Rectangular
    /// viewports, the paper sheet and Model tiles clip via their own render
    /// rectangle and need no stencil boundary.
    fn view_clip_boundary(&self, view: &ViewFrame<'_>) -> Arc<Vec<[f32; 2]>> {
        if view.is_content_viewport() && self.session.current_layout != "Model" {
            let [uo, vo, us, vs] = view.visible.crop;
            Arc::new(self.viewport_clip_boundary_ndc(view.inst.handle, uo, vo, us, vs))
        } else {
            Arc::new(vec![])
        }
    }

    /// Whether the last edit only showed or hid objects.
    fn only_visibility_changed(&self) -> bool {
        self.session.current_layout == "Model"
            && self
                .tessellation
                .geometry_deltas
                .borrow()
                .back()
                .is_some_and(|delta| {
                    delta.epoch == self.epochs.geometry_epoch
                        && delta.visibility_only
                        && !delta.full
                })
    }

    /// The selected and the hovered objects a view lights up, and what tells
    /// the selected ones apart.
    fn lit_objects(
        &self,
        show_interaction: bool,
        concealed: &crate::scene::hidden_clouds::HiddenClouds,
    ) -> (Arc<rustc_hash::FxHashSet<Handle>>, Arc<rustc_hash::FxHashSet<Handle>>, u64) {
        // Cached per (selection, hover) generation: rebuilding the two sets
        // and the signature every frame per viewport scaled with the selection
        // size even while idle.
        let (interaction_selected, interaction_hover, interaction_sig) =
            self.cached_viewport_interaction_sets(show_interaction);
        // A cloud selected in another view is not lit in one that hides it.
        let lit = |set: Arc<rustc_hash::FxHashSet<Handle>>| {
            if concealed.iter().any(|handle| set.contains(handle)) {
                Arc::new(set.iter().copied().filter(|handle| !concealed.contains(handle)).collect())
            } else {
                set
            }
        };
        (lit(interaction_selected), lit(interaction_hover), interaction_sig)
    }

    /// Update viewcube hover state from cursor position within `bounds`.
    ///
    /// The cube draws in the top-right of the *active model tile* (which fills
    /// the canvas when there is a single tile), so the hover hit-test maps the
    /// cursor into that tile's local space and uses the tile's dimensions.
    pub(in crate::scene) fn update_viewcube_state(
        &self,
        state: &mut CameraState,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) {
        let pos = cursor.position_in(bounds);
        let cam_rotation = self.view_state.camera.borrow().view_rotation_mat() * self.cube_mat();
        if let Some(p) = pos {
            let tile = self.active_model_tile_bounds(bounds.width, bounds.height);
            state.hover_region = hover_id(
                p.x - tile.x,
                p.y - tile.y,
                tile.width,
                tile.height,
                cam_rotation,
                VIEWCUBE_PX,
            );
        } else {
            state.hover_region = None;
        }
    }

    pub(in crate::scene) fn viewcube_mouse_interaction(
        &self,
        state: &CameraState,
    ) -> mouse::Interaction {
        if state.hover_region.is_some() {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

/// The share of the depth range the draw order takes in a view, and whether
/// it looks straight down.
fn draw_order_share(inst: &ViewportInstance) -> [f32; 2] {
    let from_above = 2.0 * f32::from(u8::from(
        inst.camera.projection == crate::scene::view::camera::Projection::Orthographic
            && (inst.camera.rotation * glam::Vec3::NEG_Z).z < -0.999_999,
    ));
    match inst.render_mode {
        document::entities::ViewportRenderMode::Wireframe3D => {
            [crate::scene::pipeline::WIREFRAME_3D_DRAW_ORDER_SHARE, from_above]
        }
        document::entities::ViewportRenderMode::Wireframe2D => [1.0, 1.0],
        _ => [1.0, from_above],
    }
}
