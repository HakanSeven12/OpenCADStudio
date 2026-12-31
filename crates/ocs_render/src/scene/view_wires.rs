//! The wire sets the screen and the plotter ask for, per tile, sheet and
//! viewport.

use super::*;

impl Scene {
    /// Wire set for the Model layout, shared by every tile.
    ///
    /// The model wire geometry is **camera-independent**, so it is tessellated
    /// in full (un-culled, fixed detail) once per geometry epoch, held resident
    /// (`model_static_wires`), and returned for any camera/tile. A pan/zoom only
    /// changes the view uniform — the GPU re-draws the same buffer, with no
    /// frustum cull, no zoom LOD, and no re-tessellation/re-upload on camera
    /// moves. The per-tile camera args are unused (kept for call-site symmetry
    /// with the paper-space wire sources).
    #[doc(hidden)]
    pub fn model_tile_wires_arc(
        &self,
        _tile_idx: usize,
        _cam: &Camera,
        _cam_aspect: f32,
        _tile_pixel_height: f32,
    ) -> WireSet {
        // In a BEDIT block editor the resident set is the edited block's own
        // (block-local) entities; otherwise model space. (#261)
        let block = self
            .block_edit.block_edit_block
            .unwrap_or_else(|| self.model_space_block_handle());
        let scale = crate::scene::annotative::scale_handle_by_name(
            &self.session.document,
            &self.session.document.header.current_annotation_scale,
        );
        self.resident_wires_for(&self.view_spec(block, None, scale, None, None))
    }

    /// Cached tessellation of the current layout block's paper-space entities,
    /// shared by `entity_wires_arc()` and the GPU sheet viewport. A thin
    /// "dressing" layer over the unified resident set (border drop +
    /// printable-area guide + snap points of the sheet) — camera-independent,
    /// epoch-keyed, so paper pan/zoom never re-tessellates the sheet.
    pub(super) fn paper_sheet_wires_arc(&self) -> WireSet {
        // The cache is the screen's: a plot has colours of its own.
        let plotting = self.tessellation.plotting.get();
        if !plotting {
            let cache = self.caches.paper_sheet_cache.borrow();
            if let Some((epoch, gen, arc)) = cache.get(&self.session.current_layout) {
                if *epoch == self.epochs.geometry_epoch {
                    self.tessellation.last_model_wire_gen.set(*gen);
                    return arc.clone();
                }
            }
        }
        let layout_block = self.current_layout_block_handle();
        let scale = self.session.paper_annotation_scale_handle();
        let frozen = self.sheet_frozen_layers();
        let base =
            self.resident_wires_for(&self.view_spec(layout_block, None, scale, frozen.as_ref(), None));
        let mut wires = (*base.wires).clone();
        // The overall "sheet" viewport now IS the paper view itself, so its own
        // border rectangle must not be drawn as an entity on the sheet.
        let sheet = self.current_layout_sheet_viewport_handle();
        if sheet.is_valid() {
            let sheet_name = sheet.value().to_string();
            wires.retain(|w| w.name != sheet_name);
        }
        // Printable-area guide (paper inset by plot margins), paper space only.
        if let Some(pa) = self.printable_area_wire() {
            wires.push(pa);
        }
        // Last, so that an object's point on the edge of the sheet goes first.
        wires.extend(self.sheet_snap_wire());
        let arc = WireSet::new(Arc::new(wires), base.points);
        let gen = WIRE_CONTENT_GEN.fetch_add(1, Ordering::Relaxed);
        self.tessellation.last_model_wire_gen.set(gen);
        if plotting {
            return arc;
        }
        let mut cache = self.caches.paper_sheet_cache.borrow_mut();
        cache.retain(|_, (epoch, _, _)| *epoch == self.epochs.geometry_epoch);
        cache.insert(
            self.session.current_layout.clone(),
            (self.epochs.geometry_epoch, gen, arc.clone()),
        );
        arc
    }

    /// Build WireModels from all document entities for the current layout.
    /// Returns a shared `Arc` so `build_primitive()` can skip the clone during
    /// navigation frames where no preview wires are active.
    pub fn entity_wires_arc(&self) -> WireSet {
        let key = (self.epochs.geometry_epoch, self.epochs.camera_generation);
        {
            let cache = self.tessellation.wire_cache.borrow();
            if let Some((cached_key, gen, ref arc)) = *cache {
                if cached_key == key {
                    self.tessellation.last_model_wire_gen.set(gen);
                    return arc.clone();
                }
            }
        }
        let layout_block = self.current_layout_block_handle();
        // Model space: reuse the resident, camera-independent static wire set the
        // render already holds (keyed on geometry_epoch only). This is the FULL
        // entity set — pick / snap want every entity, not a view-culled subset —
        // and it does NOT re-tessellate on a camera move. The old path went
        // through the camera_generation-keyed, view-culled paper_sheet set, so
        // every pan/rotate cold-missed it and paid a full O(visible) re-tess
        // (~300 ms on large drawings) the first time hit-testing ran after the
        // move — the "jump" at the start of each gesture. The tile args are
        // unused by `model_tile_wires_arc`.
        if self.session.current_layout == "Model" {
            let cam = self.view_state.camera.borrow().clone();
            return self.model_tile_wires_arc(0, &cam, 1.0, 1.0);
        }
        // Paper space: extend sheet wires with projected viewport content.
        // This composite is the CPU pick/snap set; the projection follows the
        // paper camera, so the key keeps `camera_generation`.
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let sheet = self.paper_sheet_wires_arc();
        let mut wires = (*sheet.wires).clone();
        wires.extend(self.viewport_content_wires(layout_block, None, None, false, None));
        if started.is_some() {
            crate::perf_record!(
                "[perf] paper-entity-wires {:.1}ms wires={}",
                crate::perf::elapsed_ms(started),
                wires.len(),
            );
        }
        let arc = WireSet::new(Arc::new(wires), sheet.points);
        let gen = WIRE_CONTENT_GEN.fetch_add(1, Ordering::Relaxed);
        self.tessellation.last_model_wire_gen.set(gen);
        *self.tessellation.wire_cache.borrow_mut() = Some((key, gen, arc.clone()));
        arc
    }

    /// Build WireModels from all document entities + optional preview wire.
    ///
    /// Returns the memoized set by `Arc` — callers only ever iterate it, and
    /// the previous per-call deep clone was a full copy of every wire buffer
    /// (hundreds of MB on large mesh imports, #358).
    pub fn entity_wires(&self) -> Arc<Vec<WireModel>> {
        let wires = self.entity_wires_arc().all();
        match crate::scene::model::instance_model::expand_stubs(&wires) {
            std::borrow::Cow::Borrowed(_) => wires,
            std::borrow::Cow::Owned(expanded) => Arc::new(expanded),
        }
    }

    /// Return paper entities and projected model-viewport entities separately.
    /// A plot-only render override is applied to cloned wires; viewport entities
    /// and their saved display modes remain unchanged.
    pub fn plot_wire_groups(
        &self,
        render_mode_override: Option<document::entities::ViewportRenderMode>,
    ) -> (Vec<WireModel>, Vec<WireModel>) {
        self.plot_wire_groups_skipping(render_mode_override, &[])
    }

    /// The viewports of the current paper layout that plot shaded as they
    /// display, with their paper rectangle `[min_x, min_y, max_x, max_y]`. A
    /// plot draws these as a raster at the layout's shade-plot resolution, the
    /// way the reference application does, instead of as vector triangles.
    pub fn shaded_plot_viewports(
        &self,
        render_mode_override: Option<document::entities::ViewportRenderMode>,
    ) -> Vec<(Handle, [f64; 4])> {
        if self.session.current_layout == "Model" {
            return Vec::new();
        }
        let paper_block = self.current_layout_block_handle();
        let (_, _, viewport_handles) = self.paper_viewport_handles();
        let mut out = Vec::new();
        for handle in viewport_handles.iter().copied() {
            let Some(EntityType::Viewport(viewport)) = self.session.document.get_entity(handle) else {
                continue;
            };
            if viewport.common.owner_handle != paper_block || !viewport.is_on() {
                continue;
            }
            let mode = render_mode_override.unwrap_or(viewport_plot_mode(viewport));
            // The raster is the viewport as the screen draws it, so only a
            // viewport plotting in its own displayed mode can use it.
            let flags = view::render::render_mode_flags(mode);
            if mode != viewport.render_mode || !flags.mesh_fill || flags.hidden_line {
                continue;
            }
            let (half_w, half_h) = (viewport.width * 0.5, viewport.height * 0.5);
            if !(half_w > 0.0 && half_h > 0.0) {
                continue;
            }
            let (cx, cy) = (viewport.center.x, viewport.center.y);
            out.push((handle, [cx - half_w, cy - half_h, cx + half_w, cy + half_h]));
        }
        out
    }

    /// Whether a viewport's visual style draws the edges of its solids
    /// (the shaded-with-edges styles and the wireframes).
    pub fn viewport_shows_mesh_edges(&self, handle: Handle) -> bool {
        match self.session.document.get_entity(handle) {
            Some(EntityType::Viewport(viewport)) => {
                view::render::render_mode_flags(viewport.render_mode).show_3d_edges
            }
            _ => false,
        }
    }

    /// [`Self::plot_wire_groups`] without the model content of the viewports
    /// in `skip`, which a plot draws as rasters.
    pub fn plot_wire_groups_skipping(
        &self,
        render_mode_override: Option<document::entities::ViewportRenderMode>,
        skip: &[Handle],
    ) -> (Vec<WireModel>, Vec<WireModel>) {
        self.plot_wire_groups_seen(render_mode_override, skip, None)
    }

    /// [`Self::plot_wire_groups_skipping`], the Model tab laid flat as the camera `tab`
    /// shows it. Without one it stays in the drawing's coordinates, seen from above.
    pub fn plot_wire_groups_seen(
        &self,
        render_mode_override: Option<document::entities::ViewportRenderMode>,
        skip: &[Handle],
        tab: Option<&view::camera::Camera>,
    ) -> (Vec<WireModel>, Vec<WireModel>) {
        let _constraint_display = self.suppress_constraint_shading();
        let _plotting = self.plotting();
        let apply_mode = |wires: &mut Vec<WireModel>, mode| {
            let flags = view::render::render_mode_flags(mode);
            for wire in wires.iter_mut().filter(|wire| wire.fill_is_3d) {
                // In Hidden a face hides what is behind it and is empty itself.
                if (!flags.face3d_fill && !flags.mesh_fill) || flags.hidden_line {
                    wire.fill_tris.clear();
                    wire.fill_tris_low.clear();
                }
                if !flags.show_3d_edges {
                    wire.points.clear();
                    wire.points_low.clear();
                }
            }
        };
        if self.session.current_layout == "Model" {
            let mode = render_mode_override.unwrap_or_else(|| self.active_model_tile_render_mode());
            let mut wires = match tab {
                Some(camera) => self.tab_view_wires(camera, Some(mode)),
                // A plan, so solids show their top view.
                None => {
                    let wires = self.entity_wires_arc().all();
                    let mut wires =
                        crate::scene::model::instance_model::expand_stubs(&wires).into_owned();
                    let meshes = self.meshes_arc();
                    let above = [0.0, 0.0, 1.0];
                    let sight = plot_hiding::Sight::along(above);
                    let mut hiding = self.hiding_in(sight, &meshes, &wires, Some(mode));
                    let edges = self.mesh_wires_behind(
                        &meshes,
                        &mut wires,
                        sight,
                        None,
                        Some(mode),
                        hiding.as_ref(),
                    );
                    project::hollow_solids_seen_aslant(&mut wires, glam::Vec3::Z);
                    if let Some(hiding) = &mut hiding {
                        hiding.pattern_scale = self.model_pattern_scale();
                        // As a plot takes them; a part of an arc is no longer one.
                        wires.iter_mut().for_each(|wire| wire.resample_plot_curve(None));
                        hiding.cut_wires(&mut wires, &self.session.document);
                    }
                    wires.extend(edges);
                    wires
                }
            };
            apply_mode(&mut wires, mode);
            view::render::resolve_rules_for_bg(&mut wires, self.current_bg());
            // On screen the wire shader multiplies dash patterns by this ratio;
            // a plot has no shader, so apply it to the patterns themselves.
            if let Some(ratio) = view::render::model_linetype_ratio(&self.session.document) {
                for wire in wires.iter_mut().filter(|wire| wire.pattern_length() > 0.0) {
                    wire.scale_dash_pattern(ratio);
                }
            }
            return (wires, Vec::new());
        }
        let paper_block = self.current_layout_block_handle();
        let (_, _, viewport_handles) = self.paper_viewport_handles();
        let mut model_wires = Vec::new();
        for handle in viewport_handles.iter().copied() {
            let Some(EntityType::Viewport(viewport)) = self.session.document.get_entity(handle) else {
                continue;
            };
            if viewport.common.owner_handle != paper_block || !viewport.is_on() || skip.contains(&handle) {
                continue;
            }
            let mode = render_mode_override.unwrap_or(viewport_plot_mode(viewport));
            let mut wires =
                self.viewport_content_wires(paper_block, Some(handle), None, true, Some(mode));
            apply_mode(&mut wires, mode);
            model_wires.extend(wires);
        }
        let mut paper =
            crate::scene::model::instance_model::expand_stubs(&self.paper_sheet_wires_arc().all())
                .into_owned();
        // The sheet itself always displays and plots as a 2-D wireframe:
        // its 3-D faces are outlines, as on screen.
        apply_mode(&mut paper, document::entities::ViewportRenderMode::Wireframe2D);
        view::render::resolve_rules_for_bg(&mut paper, self.current_bg());
        (paper, model_wires)
    }
}
