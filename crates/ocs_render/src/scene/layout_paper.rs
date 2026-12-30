use super::*;

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    /// How many times this thread went through a list of objects to leave
    /// the layouts' sheet viewports out (`without_sheet_viewports`).
    pub static SHEET_FILTER_PASSES: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

impl Scene {
    pub fn layout_sheet_viewport_handle(
        document: &document::Document,
        layout: &document::objects::Layout,
    ) -> Handle {
        crate::entities::layout_sheet::layout_sheet_viewport_handle(document, layout)
    }

    pub fn is_sheet_viewport(
        document: &document::Document,
        vp: &document::entities::Viewport,
    ) -> bool {
        document
            .objects
            .values()
            .find_map(|object| match object {
                ObjectType::Layout(layout) if layout.block_record == vp.common.owner_handle => {
                    Some(Self::layout_sheet_viewport_handle(document, layout) == vp.common.handle)
                }
                _ => None,
            })
            // Keep the legacy classification for orphaned viewport entities.
            .unwrap_or(vp.id == 1)
    }

    pub fn sheet_viewport_handles(&self) -> std::collections::HashSet<Handle> {
        self.session.document
            .objects
            .values()
            .filter_map(|object| match object {
                ObjectType::Layout(layout) => {
                    let handle = Self::layout_sheet_viewport_handle(&self.session.document, layout);
                    handle.is_valid().then_some(handle)
                }
                _ => None,
            })
            .collect()
    }

    /// The names of the layouts that hold anything besides the viewport of
    /// their own sheet.
    pub fn layouts_with_content(&self) -> std::collections::HashSet<String> {
        let document = &self.session.document;
        let sheets = self.sheet_viewport_handles();
        let filled: std::collections::HashSet<Handle> = document
            .entities()
            .filter(|entity| {
                !matches!(entity, EntityType::Block(_) | EntityType::BlockEnd(_))
                    && !sheets.contains(&entity.common().handle)
            })
            .map(|entity| entity.common().owner_handle)
            .collect();
        document
            .objects
            .values()
            .filter_map(|object| match object {
                ObjectType::Layout(layout) if filled.contains(&layout.block_record) => Some(layout.name.clone()),
                _ => None,
            })
            .collect()
    }

    /// The handles an edit command may act on: layout sheet viewports are
    /// not user-editable. Model space has no sheet viewport.
    pub fn without_sheet_viewports(&self, handles: &[Handle]) -> Vec<Handle> {
        #[cfg(any(test, feature = "test-hooks"))]
        SHEET_FILTER_PASSES.with(|count| count.set(count.get() + 1));
        let any_viewport = handles.iter().any(|handle| {
            matches!(
                self.session.document.get_entity(*handle),
                Some(EntityType::Viewport(_))
            )
        });
        if !any_viewport {
            return handles.to_vec();
        }
        let sheets: std::collections::HashSet<Handle> = self
            .session.document
            .objects
            .values()
            .filter_map(|object| match object {
                ObjectType::Layout(layout) if layout.name != "Model" => {
                    Some(Self::layout_sheet_viewport_handle(&self.session.document, layout))
                }
                _ => None,
            })
            .collect();
        handles
            .iter()
            .copied()
            .filter(|handle| !sheets.contains(handle))
            .collect()
    }

    pub fn current_layout_sheet_viewport_handle(&self) -> Handle {
        self.session
            .find_layout(|name| name == self.session.current_layout)
            .map(|(_, layout)| Self::layout_sheet_viewport_handle(&self.session.document, layout))
            .unwrap_or(Handle::NULL)
    }

    /// Ensure a paper layout has its overall (`id == 1`) viewport; true when
    /// it had none (the layout opens for the first time).
    pub fn ensure_sheet_viewport(&mut self, layout_name: &str) -> bool {
        Self::ensure_layout_sheet_viewport(&mut self.session.document, layout_name)
    }

    /// [`Self::ensure_sheet_viewport`] on a document, for the copy a save
    /// writes.
    pub fn ensure_layout_sheet_viewport(
        document: &mut document::Document,
        layout_name: &str,
    ) -> bool {
        crate::entities::layout_sheet::ensure_layout_sheet_viewport(document, layout_name)
    }

    /// Fit a layout's sheet viewport to its page. (Taking the sheet out
    /// instead would leave a viewport onto the model looking like the sheet.)
    pub fn fit_layout_sheet(&mut self, layout_name: &str) {
        let layout = self
            .session.document
            .objects
            .values()
            .find_map(|object| match object {
                ObjectType::Layout(layout) if layout.name == layout_name => Some(layout.clone()),
                _ => None,
            });
        let Some(layout) = layout else {
            return;
        };
        let sheet = Self::layout_sheet_viewport_handle(&self.session.document, &layout);
        if let Some(EntityType::Viewport(vp)) = self.session.document.get_entity_mut(sheet) {
            crate::entities::layout_sheet::fit_sheet_viewport(
                vp,
                layout.min_limits,
                layout.max_limits,
            );
        }
    }

    /// Gives a layout whose page setup was never initialized (no paper size
    /// and no media name, as the reference leaves a layout until it is first
    /// opened) the default page setup; true when it did.
    pub fn initialize_layout_page_setup(&mut self, layout_name: &str) -> bool {
        let plot_style = self.layout_setup.new_layout_plot_style.clone();
        for object in self.session.document.objects.values_mut() {
            if let ObjectType::Layout(layout) = object {
                if layout.name == layout_name {
                    if !page_setup_uninitialized(layout) {
                        return false;
                    }
                    crate::scene::apply_default_page_setup(layout, &plot_style);
                    // A sheet written for a layout never set up is not the
                    // page's; it is fitted to the page.
                    self.fit_layout_sheet(layout_name);
                    self.bump_layout_epoch();
                    return true;
                }
            }
        }
        false
    }

    /// Whether `layout_name` has never been opened, so that opening it gives it
    /// its first viewport (LAYOUTCREATEVIEWPORT).
    pub fn layout_awaits_first_open(&self, layout_name: &str) -> bool {
        self.layout_setup.unopened_layouts.contains(layout_name)
            || self.session.document.objects.values().any(|object| {
                matches!(object, ObjectType::Layout(layout)
                    if layout.name == layout_name && page_setup_uninitialized(layout))
            })
    }

    /// The area of the current layout MVIEW fits viewports to.
    pub fn mview_paper_bounds(&self) -> ((f64, f64), (f64, f64)) {
        self.printable_area_limits()
            .or_else(|| self.paper_limits())
            .unwrap_or(((0.0, 0.0), (297.0, 210.0)))
    }

    /// The scales MVIEW places a view at, as (name, paper per drawing unit).
    pub fn mview_scales(&self) -> Vec<(String, f64)> {
        self.scale_picker_list()
            .into_iter()
            .filter(|(_, _, factor)| factor.is_finite() && *factor > 0.0)
            .map(|(name, _, factor)| (name, factor))
            .collect()
    }

    /// The viewport a layout gets when it first opens (LAYOUTCREATEVIEWPORT),
    /// as the reference makes it: centred on the printable area, 0.8 of its
    /// width and height, showing the model's extents.
    pub fn add_layout_default_viewport(&mut self, layout_name: &str) {
        if !self.layout_setup.create_viewport || !self.layout_content_viewports().is_empty() {
            return;
        }
        let Some(((x0, y0), (x1, y1))) = self.printable_area_limits() else {
            return;
        };
        let mut viewport = document::entities::Viewport::new();
        viewport.center = document::types::Vector3::new((x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.0);
        viewport.width = (x1 - x0).abs() * 0.8;
        viewport.height = (y1 - y0).abs() * 0.8;
        viewport.id = 2;
        viewport.status = document::entities::ViewportStatusFlags::default_on();
        crate::entities::layout_sheet::show_ucs_icon_at_origin(&mut viewport);
        if let Ok(handle) = self
            .session.document
            .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), layout_name)
        {
            // The reference zooms the new viewport to the model's extents
            // with a margin of under one percent.
            self.fit_viewport_to_model(handle, 1.0075);
            self.notify_viewport_changed(handle);
            self.bump_entities(&[(handle, ChangeKind::Added)]);
        }
    }

    pub fn is_content_viewport_in_layout(
        &self,
        vp: &document::entities::Viewport,
        layout_block: Handle,
    ) -> bool {
        if vp.common.owner_handle != layout_block {
            return false;
        }
        let sheet_handle = self.current_layout_sheet_viewport_handle();
        if sheet_handle.is_valid() {
            vp.common.handle != sheet_handle
        } else {
            !Self::is_sheet_viewport(&self.session.document, vp)
        }
    }

    /// Public accessor for the block-record handle of the current layout.
    /// Used by external callers (e.g. `commit_entity`) that need the handle
    /// without going through private API.
    pub fn current_layout_block_handle_pub(&self) -> Handle {
        self.current_layout_block_handle()
    }

    /// A unique id for a new viewport on the current layout: one past the
    /// largest id there, at least 2 (1 is the layout's own paper viewport).
    pub fn next_viewport_id(&self) -> i16 {
        let layout_block = self.current_layout_block_handle();
        let max_id = self
            .session.document
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Viewport(v) if v.common.owner_handle == layout_block => {
                    Some(v.id)
                }
                _ => None,
            })
            .max()
            .unwrap_or(1);
        (max_id + 1).max(2)
    }

    /// True when an entity belongs directly to `block_handle`, matching the
    /// ownership fallback rules used by rendering and hit-testing.
    pub fn entity_belongs_to_block(
        &self,
        entity_handle: Handle,
        owner_handle: Handle,
        block_handle: Handle,
    ) -> bool {
        self.belongs_to_visible_block(entity_handle, owner_handle, block_handle)
    }

    /// Returns `true` when `entity` is visible and eligible for off-screen
    /// rendering & grounding under `require_plottable` (CPU plot mode vs. GPU
    /// WYSIWYG canvas), `scale_handle`, optional active `layer_walk`, and
    /// optional per-viewport frozen layer set `vp_hidden`.
    pub fn entity_visible_for_offscreen(
        &self,
        entity: &EntityType,
        require_plottable: bool,
        scale_handle: Option<Handle>,
        layer_walk: Option<&HashSet<Handle>>,
        vp_hidden: Option<&HashSet<Handle>>,
    ) -> bool {
        if matches!(entity, EntityType::Block(_) | EntityType::BlockEnd(_)) {
            return false;
        }
        let common = entity.common();
        if self.display_entity_invisible(common)
            || self.entity_temporarily_hidden(common.handle)
            || self.reveal_only(common.handle)
        {
            return false;
        }
        let layer = self.session.document.layers.get(&common.layer);
        if layer.is_some_and(|l| {
            crate::scene::render_graph::layer_hides_entity(&self.session.document, entity, l)
        }) {
            return false;
        }
        if require_plottable && layer.is_some_and(|l| !l.is_plottable) {
            return false;
        }
        if layer_walk.is_some_and(|walk| layer.is_some_and(|l| !walk.contains(&l.handle))) {
            return false;
        }
        if vp_hidden.is_some_and(|hid| layer.is_some_and(|l| hid.contains(&l.handle))) {
            return false;
        }
        !super::annotative::annotative_offscale_for(
            &self.session.document,
            common,
            scale_handle,
            self.annotation_all_visible(),
        )
    }

    /// Temporarily switch the scene's active layout context to `layout` (with
    /// active viewport and BEDIT block-edit mode disengaged for the duration of
    /// `f`), then restore the prior layout, camera, paper-space header fields,
    /// mesh background colors, and wire/resident caches even on unwind without
    /// thrashing live display-style caches.
    pub fn with_transient_layout<T>(
        &mut self,
        layout: &str,
        f: impl FnOnce(&mut Self) -> T,
    ) -> T {
        struct RestoreGuard<'a> {
            scene: &'a mut Scene,
            restore_wire_cache: bool,
            crossing_space: bool,
            original_layout: String,
            original_viewport: Option<Handle>,
            original_block_edit: Option<Handle>,
            original_camera: Camera,
            original_camera_generation: u64,
            original_wire_cache: Option<((u64, u64), u64, WireSet)>,
            original_last_model_wire_gen: u64,
            original_prune_floor: usize,
            original_ps_linetype_scaling: bool,
            original_ps_limit_check: bool,
            original_ps_insertion_base: document::types::Vector3,
            original_ps_extents_min: document::types::Vector3,
            original_ps_extents_max: document::types::Vector3,
            original_ps_limits_min: document::types::Vector2,
            original_ps_limits_max: document::types::Vector2,
        }

        impl Drop for RestoreGuard<'_> {
            fn drop(&mut self) {
                let header = &mut self.scene.session.document.header;
                header.paper_space_linetype_scaling = self.original_ps_linetype_scaling;
                header.paper_space_limit_check = self.original_ps_limit_check;
                header.paper_space_insertion_base = self.original_ps_insertion_base;
                header.paper_space_extents_min = self.original_ps_extents_min;
                header.paper_space_extents_max = self.original_ps_extents_max;
                header.paper_space_limits_min = self.original_ps_limits_min;
                header.paper_space_limits_max = self.original_ps_limits_max;

                self.scene.session.current_layout = std::mem::take(&mut self.original_layout);
                self.scene.session.active_viewport = self.original_viewport;
                self.scene.block_edit.block_edit_block = self.original_block_edit;
                *self.scene.view_state.camera.borrow_mut() = self.original_camera.clone();
                self.scene.epochs.camera_generation = self.original_camera_generation;
                self.scene
                    .tessellation.last_model_wire_gen
                    .set(self.original_last_model_wire_gen);
                self.scene
                    .tessellation.transient_prune_floor
                    .set(self.original_prune_floor);

                if self.restore_wire_cache {
                    *self.scene.tessellation.wire_cache.borrow_mut() = self.original_wire_cache.take();
                }
                if self.crossing_space {
                    self.scene.recolor_meshes();
                }
            }
        }

        let original_layout = self.session.current_layout.clone();
        let original_viewport = self.session.active_viewport;
        let original_block_edit = self.block_edit.block_edit_block;
        let layout_changed = original_layout != layout;
        let mode_disengaged = original_viewport.is_some() || original_block_edit.is_some();
        let restore_wire_cache = layout_changed || mode_disengaged;
        let crossing_space = (original_layout == "Model") != (layout == "Model")
            && (!self.models.meshes.is_empty() || !self.models.block_meshes.is_empty());

        let original_camera = self.view_state.camera.borrow().clone();
        let original_camera_generation = self.epochs.camera_generation;
        let original_wire_cache = if restore_wire_cache {
            self.tessellation.wire_cache.borrow_mut().take()
        } else {
            None
        };
        let original_last_model_wire_gen = self.tessellation.last_model_wire_gen.get();
        let original_prune_floor = self.tessellation.transient_prune_floor.get();
        let protected_resident_len = self.tessellation.resident_wire_sets.borrow().len();
        let (
            original_ps_linetype_scaling,
            original_ps_limit_check,
            original_ps_insertion_base,
            original_ps_extents_min,
            original_ps_extents_max,
            original_ps_limits_min,
            original_ps_limits_max,
        ) = {
            let header = &self.session.document.header;
            (
                header.paper_space_linetype_scaling,
                header.paper_space_limit_check,
                header.paper_space_insertion_base,
                header.paper_space_extents_min,
                header.paper_space_extents_max,
                header.paper_space_limits_min,
                header.paper_space_limits_max,
            )
        };

        let guard = RestoreGuard {
            scene: self,
            restore_wire_cache,
            crossing_space,
            original_layout,
            original_viewport,
            original_block_edit,
            original_camera,
            original_camera_generation,
            original_wire_cache,
            original_last_model_wire_gen,
            original_prune_floor,
            original_ps_linetype_scaling,
            original_ps_limit_check,
            original_ps_insertion_base,
            original_ps_extents_min,
            original_ps_extents_max,
            original_ps_limits_min,
            original_ps_limits_max,
        };

        guard.scene.tessellation.transient_prune_floor.set(protected_resident_len);
        if layout_changed {
            guard.scene.session.current_layout = layout.to_string();
            guard.scene.session.load_layout_header_fields();
        }
        if mode_disengaged {
            guard.scene.session.active_viewport = None;
            guard.scene.block_edit.block_edit_block = None;
        }
        if crossing_space {
            guard.scene.recolor_meshes();
        }

        let out = f(guard.scene);
        drop(guard);
        out
    }

    /// True when an entity belongs to the active layout, including imported
    /// DXF entities whose owner handle is NULL but whose BlockRecord still
    /// lists the entity. Keep command validation aligned with the same
    /// ownership fallback used by rendering and hit-testing.
    pub fn entity_belongs_to_current_layout(&self, handle: Handle) -> bool {
        let Some(entity) = self.session.document.get_entity(handle) else {
            return false;
        };
        self.belongs_to_visible_block(
            handle,
            entity.common().owner_handle,
            self.current_layout_block_handle(),
        )
    }

    /// True when an entity belongs to the space receiving newly drawn
    /// entities: BEDIT's block, paper space, or model space (including MSPACE).
    pub fn entity_belongs_to_active_space(&self, handle: Handle) -> bool {
        let Some(entity) = self.session.document.get_entity(handle) else {
            return false;
        };
        let block = if let Some(block) = self.block_edit.block_edit_block {
            block
        } else if self.session.current_layout != "Model" && self.session.active_viewport.is_none() {
            self.current_layout_block_handle()
        } else {
            self.model_space_block_handle()
        };
        self.belongs_to_visible_block(handle, entity.common().owner_handle, block)
    }

    /// Returns the block-record handle for `current_layout`.
    ///
    /// Primary path: the Layout object's `block_record` field (set correctly
    /// by the DWG reader).
    ///
    /// Fallback for DXF files: the DXF reader never reads group code 340
    /// (block_record handle), so `block_record` is NULL after loading DXF.
    /// In that case we derive the block-record name from the DXF convention:
    ///   Model            → "*Model_Space"
    ///   first paper tab  → "*Paper_Space"
    ///   second paper tab → "*Paper_Space0"
    ///   Nth paper tab    → "*Paper_Space{N-2}"
    pub fn current_layout_block_handle(&self) -> Handle {
        // BEDIT block editor: the active space IS a block record — draw / pick /
        // own only its own (block-local) entities (issue #261).
        if let Some(h) = self.block_edit.block_edit_block {
            if !h.is_null() {
                return h;
            }
        }
        self.layout_block_handle(&self.session.current_layout)
    }

    /// Resolve the block-record handle owning entities for `layout_name`
    /// (`"Model"` or a Paper Space layout name), independent of the active tab.
    pub fn layout_block_handle(&self, layout_name: &str) -> Handle {
        // Locate the Layout object for the requested layout name.
        let layout = self.session.find_layout(|name| name == layout_name).map(|(_, l)| l);

        if let Some(l) = layout {
            // Fast path: block_record already set (DWG reader).
            if !l.block_record.is_null() {
                return l.block_record;
            }

            // Fallback: resolve via conventional DXF block-record name.
            let br_name: String = if layout_name == "Model" {
                "*Model_Space".into()
            } else {
                // tab_order 1 → "*Paper_Space",  2 → "*Paper_Space0", etc.
                let tab = l.tab_order;
                if tab <= 1 {
                    "*Paper_Space".into()
                } else {
                    format!("*Paper_Space{}", tab - 2)
                }
            };

            if let Some(br) = self.session.document.block_records.get(&br_name) {
                return br.handle;
            }

            // Last resort: match by position among paper layouts when tab_order
            // is unreliable (some exporters set it to 0 for all layouts).
            if layout_name != "Model" {
                let mut ps_brs: Vec<_> = self
                    .session.document
                    .block_records
                    .iter()
                    .filter(|br| br.is_paper_space())
                    .collect();
                ps_brs.sort_by(|a, b| a.name.cmp(&b.name));

                let mut paper_layouts: Vec<(i16, &str)> = self
                    .session.document
                    .objects
                    .values()
                    .filter_map(|obj| {
                        if let ObjectType::Layout(l) = obj {
                            if l.name != "Model" {
                                Some((l.tab_order, l.name.as_str()))
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    })
                    .collect();
                paper_layouts.sort_by_key(|(o, n)| (*o, *n));

                if let Some(pos) = paper_layouts
                    .iter()
                    .position(|(_, n)| *n == layout_name)
                {
                    if let Some(br) = ps_brs.get(pos) {
                        return br.handle;
                    }
                }
            } else if let Some(br) = self.session.document.block_records.get("*Model_Space") {
                return br.handle;
            }
        }

        Handle::NULL
    }

    /// Returns `(min, max)` paper-space limits for the current layout, or `None`
    /// when in Model space.  Falls back to A4 landscape if nothing reliable is found.
    /// A solid white fill covering the paper sheet's printable area, rendered
    /// by the GPU hatch pipeline behind the paper entities. Replaces the 2-D
    /// white-rectangle the old PaperCanvas drew. `None` in model space or when
    /// the layout has no limits.
    pub fn paper_sheet_fill(&self) -> Option<HatchModel> {
        let ((x0, y0), (x1, y1)) = self.paper_limits()?;
        let (x0, y0, x1, y1) = (x0 as f32, y0 as f32, x1 as f32, y1 as f32);
        Some(HatchModel {
            entity: None,
            effective_layer: None,
            pattern_origin: None,
            render_instance: None,
            world_origin: [0.0, 0.0],
            boundary: Arc::new(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]),
            boundary_wcs: None,
            fill_plane: None,
            fill_plane_boundary: None,
            boundary_exterior: None,
            boundary_sources: None,
            boundary_paths: None,
            style: document::entities::HatchStyleType::Normal,
            pattern: crate::scene::model::hatch_model::HatchPattern::Solid,
            name: "SOLID".to_string(),
            color: self.view_state.paper_bg_color,
            aci: 0,
            line_weight_px: 1.0,
            angle_offset: 0.0,
            scale: 1.0,
            // Draw-order bias is signed: entity fills/wires land in (-1, 1)
            // (0 = neutral). A value below -1 marks the page: the draw-order
            // shader puts it at the far end of the depth range, behind every
            // object the sheet holds, whatever its Z. The sheet is the
            // canvas, never on top.
            draw_depth: -2.0,
        })
    }

    /// Dashed rectangle marking the printable area — the paper inset by the
    /// layout's plot margins. `None` in model space, when
    /// the layout has no margins, or when the inset would be degenerate.
    pub fn printable_area_wire(&self) -> Option<WireModel> {
        if self.session.current_layout == "Model" {
            return None;
        }
        let ((x0, y0), (x1, y1)) = self.paper_limits()?;
        let (left, bottom, right, top, rot) = self
            .session
            .find_layout(|name| name == self.session.current_layout)
            .map(|(_, l)| {
                (
                    l.plot_margin_left,
                    l.plot_margin_bottom,
                    l.plot_margin_right,
                    l.plot_margin_top,
                    l.plot_rotation,
                )
            })?;
        // `paper_limits()` already swaps the sheet for a 90°/270° rotation, so the
        // margins must rotate to the same edges.
        let (ml, mb, mr, mt) = page_setup::rotated_margins((left, bottom, right, top), rot);
        // Plot margins are millimetres like the paper size; scale them into the
        // layout's paper-space units so the inset matches the (already scaled)
        // sheet rect. Without this an inch paper space insets an ~8-inch sheet
        // by ~6 "inches" of margin and the printable rect collapses.
        let f = self.paper_space_unit_factor();
        let (ml, mb, mr, mt) = (ml * f, mb * f, mr * f, mt * f);
        // Nothing to show when there are no margins (printable area == sheet).
        if ml <= 0.0 && mb <= 0.0 && mr <= 0.0 && mt <= 0.0 {
            return None;
        }
        let (px0, py0, px1, py1) = (x0 + ml, y0 + mb, x1 - mr, y1 - mt);
        if px1 - px0 < 1e-3 || py1 - py0 < 1e-3 {
            return None;
        }
        let (px0, py0, px1, py1) = (px0 as f32, py0 as f32, px1 as f32, py1 as f32);
        let mut wire = WireModel::solid(
            "paper_printable_area".to_string(),
            vec![
                [px0, py0, 0.0],
                [px1, py0, 0.0],
                [px1, py1, 0.0],
                [px0, py1, 0.0],
                [px0, py0, 0.0],
            ],
            [0.5, 0.5, 0.5, 1.0],
            false,
        );
        // Dashed: 4 mm dash, 3 mm gap. The dash lengths are millimetres, so
        // scale them into the layout's paper-space units too (`f`) — otherwise
        // an inch paper space draws 4-"inch" dashes (25.4× too long).
        let ff = f as f32;
        wire.set_dash_pattern(7.0 * ff, [4.0 * ff, -3.0 * ff, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        Some(wire)
    }

    /// The sheet as snap geometry: its corners answer Endpoint and the middles
    /// of its sides Midpoint. Nothing of it is drawn, picked or plotted. `None`
    /// in model space.
    pub fn sheet_snap_wire(&self) -> Option<WireModel> {
        let ((x0, y0), (x1, y1)) = self.paper_limits()?;
        // A sheet at the origin starts at -0.0, which a snap would hand on.
        let [x0, y0, x1, y1] = [x0, y0, x1, y1].map(|v| v + 0.0);
        let mut wire =
            WireModel::solid("paper_sheet_edge".to_string(), Vec::new(), [0.0; 4], false);
        wire.key_vertices = vec![
            [x0, y0, 0.0],
            [x1, y0, 0.0],
            [x1, y1, 0.0],
            [x0, y1, 0.0],
            [x0, y0, 0.0],
        ];
        wire.aabb = [x0 as f32, y0 as f32, x1 as f32, y1 as f32];
        wire.snap_only = true;
        wire.display_visible = false;
        wire.plot_visible = false;
        Some(wire)
    }

    /// Replace the plot-settings portion embedded in one layout.
    pub fn set_layout_plot_settings(
        &mut self,
        name: &str,
        ps: &document::objects::PlotSettings,
    ) -> bool {
        let Some(layout) = self.session.document.objects.values_mut().find_map(|object| {
            let ObjectType::Layout(layout) = object else {
                return None;
            };
            (layout.name == name).then_some(layout)
        }) else {
            return false;
        };

        layout.plot_page_name = ps.page_name.clone();
        layout.plot_printer_name = ps.printer_name.clone();
        layout.paper_size = ps.paper_size.clone();
        layout.plot_view_name = ps.plot_view_name.clone();
        layout.plot_style_sheet = ps.current_style_sheet.clone();
        layout.plot_margin_left = ps.margins.left;
        layout.plot_margin_bottom = ps.margins.bottom;
        layout.plot_margin_right = ps.margins.right;
        layout.plot_margin_top = ps.margins.top;
        layout.paper_width = ps.paper_width;
        layout.paper_height = ps.paper_height;
        layout.plot_origin_x = ps.origin_x;
        layout.plot_origin_y = ps.origin_y;
        layout.plot_window_min_x = ps.plot_window.lower_left_x;
        layout.plot_window_min_y = ps.plot_window.lower_left_y;
        layout.plot_window_max_x = ps.plot_window.upper_right_x;
        layout.plot_window_max_y = ps.plot_window.upper_right_y;
        layout.plot_scale_numerator = ps.scale_numerator;
        layout.plot_scale_denominator = ps.scale_denominator;
        layout.plot_paper_units = ps.paper_units.to_code();
        layout.plot_rotation = ps.rotation.to_code();
        layout.plot_type = ps.plot_type.to_code();
        layout.plot_scale_type = ps.scale_type.to_code();
        layout.shade_plot_mode = ps.shade_plot_mode.to_code();
        layout.shade_plot_resolution = ps.shade_plot_resolution.to_code();
        layout.shade_plot_dpi = ps.shade_plot_dpi;
        layout.plot_flags = ps.flags;
        layout.plot_scale_factor = ps.standard_scale_factor;
        layout.paper_image_origin_x = ps.paper_image_origin_x;
        layout.paper_image_origin_y = ps.paper_image_origin_y;
        layout.plot_view_handle = ps.plot_view_handle;
        layout.visual_style_handle = ps.visual_style_handle;
        layout.raw_plot_settings_codes = None;
        if name != "Model" {
            Self::place_centred_window_sheet(layout);
        }
        let layout = layout.handle;
        if !ps.handle.is_null() {
            let transparency = ocs_session::plot_transparency(&self.session.document, ps.handle);
            self.session.set_plot_transparency(layout, transparency);
        }
        // The sheet bounds derive from the paper size, scale and units just
        // written; drop the layout's cached copy so the next draw or plot
        // reads the new sheet instead of the one from before this change.
        self.caches.paper_viewport_cache.borrow_mut().remove(name);
        // The white sheet is cached per layout too, and only a geometry bump
        // would drop it; a page setup that does not bump (a plugin's) would
        // keep drawing the old sheet.
        self.caches.paper_sheet_render_cache.borrow_mut().remove(name);
        self.memos.display_plot_style_cache
            .borrow_mut()
            .retain(|(layout_name, _), _| layout_name != name);
        self.caches.styled_wire_cache.borrow_mut().clear();
        self.caches.styled_hatch_cache.borrow_mut().clear();
        self.caches.styled_wire_fill_cache.borrow_mut().clear();
        true
    }

    pub fn invalidate_display_plot_style(&self) {
        self.memos.display_plot_style_cache.borrow_mut().clear();
        self.caches.styled_wire_cache.borrow_mut().clear();
        self.caches.styled_hatch_cache.borrow_mut().clear();
        self.caches.styled_wire_fill_cache.borrow_mut().clear();
    }

    /// DWGUNITS: carry the layouts laid out in the drawing's old unit
    /// (`from_mm` millimetres per unit) over to the new one, `factor` new units
    /// per old unit. Their limits, extents and plot window are rescaled and
    /// the page setup says the new unit, so the sheet plots as before. Layouts
    /// in a unit of their own are left alone. Returns the paper-space objects
    /// of the converted layouts, for the caller to scale with the model.
    pub fn convert_layout_units(
        &mut self,
        from_mm: f64,
        to: i16,
        factor: f64,
    ) -> Vec<Handle> {
        let scale2 = |p: &mut (f64, f64)| *p = (p.0 * factor, p.1 * factor);
        let scale3 = |p: &mut (f64, f64, f64)| *p = (p.0 * factor, p.1 * factor, p.2 * factor);
        let mut blocks = Vec::new();
        let mut names = Vec::new();
        for object in self.session.document.objects.values_mut() {
            let ObjectType::Layout(l) = object else {
                continue;
            };
            let is_model = l.name.eq_ignore_ascii_case("Model");
            let mm_per_unit = 1.0 / Self::layout_unit_factor(l);
            if !is_model && ((mm_per_unit - from_mm) / from_mm).abs() > 1e-6 {
                continue;
            }
            scale2(&mut l.min_limits);
            scale2(&mut l.max_limits);
            scale3(&mut l.insertion_base);
            scale3(&mut l.min_extents);
            scale3(&mut l.max_extents);
            if is_model {
                continue;
            }
            l.plot_window_min_x *= factor;
            l.plot_window_min_y *= factor;
            l.plot_window_max_x *= factor;
            l.plot_window_max_y *= factor;
            // A fitted plot takes its unit from the window just scaled.
            if !(l.plot_flags.use_standard_scale && l.plot_scale_type == 0) {
                match to {
                    1 | 4 => {
                        l.plot_paper_units = if to == 1 { 0 } else { 1 };
                        l.plot_scale_numerator = 1.0;
                        l.plot_scale_denominator = 1.0;
                    }
                    _ => l.plot_scale_denominator *= factor,
                }
            }
            l.raw_plot_settings_codes = None;
            blocks.push(l.block_record);
            names.push(l.name.clone());
        }
        let paper_space = self
            .session.document
            .block_records
            .get("*Paper_Space")
            .map(|record| record.handle);
        if paper_space.is_some_and(|handle| blocks.contains(&handle)) {
            let header = &mut self.session.document.header;
            header.paper_space_limits_min = header.paper_space_limits_min * factor;
            header.paper_space_limits_max = header.paper_space_limits_max * factor;
            header.paper_space_extents_min = header.paper_space_extents_min * factor;
            header.paper_space_extents_max = header.paper_space_extents_max * factor;
            header.paper_space_insertion_base = header.paper_space_insertion_base * factor;
        }
        for name in &names {
            self.caches.paper_viewport_cache.borrow_mut().remove(name);
            self.caches.paper_sheet_render_cache.borrow_mut().remove(name);
        }
        self.session.document
            .entities()
            .filter(|entity| blocks.contains(&entity.common().owner_handle))
            .map(|entity| entity.common().handle)
            .collect()
    }

    /// PlotSettings store the paper size and plot margins in millimetres, but a
    /// layout's paper space is laid out in its own units — its viewports,
    /// drawing limits and the sheet the user sees can be in inches, millimetres,
    /// or an arbitrary scaled unit. Return the factor that converts those
    /// millimetre plot-settings values into the active layout's paper-space
    /// units (`1.0` for a millimetre paper space, `1/25.4` for an inch one, and
    /// anything else for a scaled layout).
    ///
    /// The unit is derived from the plot scale, which maps paper-space units to
    /// the physical page: `mm_per_unit = (scale_num / scale_den) × page_unit_mm`
    /// where `page_unit_mm` is 25.4 for an inch page (code 72 == 0) or 1 for a
    /// millimetre page. The scale and the page unit are a matched pair, so this
    /// is correct even when the page unit alone looks wrong (an inch page at
    /// scale 1:25.4 is a millimetre paper space). Falls back to `1.0` when the
    /// scale is missing or degenerate.
    pub fn paper_space_unit_factor(&self) -> f64 {
        if self.session.current_layout == "Model" {
            return 1.0;
        }
        self.session.document
            .objects
            .values()
            .find_map(|obj| match obj {
                ObjectType::Layout(l) if l.name == self.session.current_layout => {
                    Some(Self::layout_unit_factor(l))
                }
                _ => None,
            })
            .unwrap_or(1.0)
    }

    /// Millimetre → paper-space-unit factor for a specific layout (see
    /// [`Scene::paper_space_unit_factor`]).
    pub fn layout_unit_factor(l: &document::objects::Layout) -> f64 {
        crate::entities::layout_sheet::layout_unit_factor(l)
    }

    /// The sheet of a paper layout in paper-space units, from its plot
    /// settings; none when the layout has no paper size.
    pub fn layout_sheet(l: &document::objects::Layout) -> Option<((f64, f64), (f64, f64))> {
        crate::entities::layout_sheet::layout_sheet(l)
    }

    /// A centred window plot places the sheet around its window. The paper
    /// image origin and the limits other programs open the sheet with follow
    /// that window, or they keep the place of the window the layout had
    /// before (#3209). Other layouts are left as they are. True when a value
    /// changed.
    pub fn place_centred_window_sheet(layout: &mut document::objects::Layout) -> bool {
        crate::entities::layout_sheet::place_centred_window_sheet(layout)
    }

    pub fn paper_limits(&self) -> Option<((f64, f64), (f64, f64))> {
        if self.session.current_layout == "Model" {
            return None;
        }

        if let Some(cache) = self.caches.paper_viewport_cache.borrow().get(&self.session.current_layout) {
            if cache.epoch == self.epochs.geometry_epoch && cache.layout == self.session.current_layout {
                return cache.paper_limits;
            }
        }

        self.session.document
            .objects
            .values()
            .find_map(|obj| {
                if let ObjectType::Layout(l) = obj {
                    if l.name != self.session.current_layout {
                        return None;
                    }

                    if let Some(sheet) = Self::layout_sheet(l) {
                        return Some(sheet);
                    }

                    // Fall back to the Layout's drawing limits.
                    let (min, max) = (l.min_limits, l.max_limits);
                    let w = (max.0 - min.0).abs();
                    let h = (max.1 - min.1).abs();
                    if w < 1e-6 || h < 1e-6 {
                        return Some(((0.0, 0.0), (297.0, 210.0)));
                    }
                    Some((min, max))
                } else {
                    None
                }
            })
            .or(Some(((0.0, 0.0), (297.0, 210.0))))
    }

    /// Printable rectangle of the current paper layout, in paper-space units.
    /// Falls back to the whole sheet when the layout has no usable margins.
    pub fn printable_area_limits(&self) -> Option<((f64, f64), (f64, f64))> {
        let ((x0, y0), (x1, y1)) = self.paper_limits()?;
        let margins = self.session.document.objects.values().find_map(|object| {
            if let ObjectType::Layout(layout) = object {
                if layout.name == self.session.current_layout {
                    return Some((
                        layout.plot_margin_left,
                        layout.plot_margin_bottom,
                        layout.plot_margin_right,
                        layout.plot_margin_top,
                        layout.plot_rotation,
                    ));
                }
            }
            None
        });
        let Some((left, bottom, right, top, rotation)) = margins else {
            return Some(((x0, y0), (x1, y1)));
        };
        let (left, bottom, right, top) =
            crate::scene::rotated_margins((left, bottom, right, top), rotation);
        let factor = self.paper_space_unit_factor();
        let printable = (
            (x0 + left * factor, y0 + bottom * factor),
            (x1 - right * factor, y1 - top * factor),
        );
        if printable.1 .0 - printable.0 .0 < 1e-6 || printable.1 .1 - printable.0 .1 < 1e-6 {
            Some(((x0, y0), (x1, y1)))
        } else {
            Some(printable)
        }
    }

    /// Scale of the active, selected, or first content viewport in the current
    /// paper layout. Returns `None` in Model space or when no viewport exists.
    pub fn first_viewport_scale(&self) -> Option<f64> {
        let handle = self.target_viewport_handle()?;
        let EntityType::Viewport(vp) = self.session.document.get_entity(handle)? else {
            return None;
        };
        Some(vp_effective_scale(
            vp.custom_scale,
            vp.view_height,
            vp.height,
        ))
    }

    /// Annotation/viewport scales defined in the drawing's scale list
    /// (the `ACAD_SCALELIST` dictionary), as `(label, annotation_multiplier,
    /// viewport_factor)`. The annotation multiplier sizes model-space
    /// text/dims (50.0 for "1:50"); the viewport factor is the paper/drawing
    /// ratio (0.02 for "1:50"). Sorted smallest ratio first (1:100 … 1:1 …
    /// 10:1). Falls back to a standard ratio set when the drawing carries no
    /// scale list of its own, so the scale picker is always usable. (#154)
    /// Standard fallback sets as (label, paper/drawing factor). The drawing's
    /// INSUNITS selects metric ratios or imperial architectural labels. Used
    /// when no file scales exist and materialised on demand by
    /// [`Scene::ensure_real_scale_list`].
    pub const DEFAULT_METRIC_SCALES: &'static [(&'static str, f64)] = &[
        ("1:1000", 0.001),
        ("1:500", 0.002),
        ("1:200", 0.005),
        ("1:100", 0.01),
        ("1:50", 0.02),
        ("1:25", 0.04),
        ("1:20", 0.05),
        ("1:10", 0.1),
        ("1:5", 0.2),
        ("1:2", 0.5),
        ("1:1", 1.0),
        ("2:1", 2.0),
        ("5:1", 5.0),
        ("10:1", 10.0),
    ];

    pub const DEFAULT_IMPERIAL_SCALES: &'static [(&'static str, f64)] = &[
        ("1/128\" = 1'-0\"", 1.0 / 1536.0),
        ("1/64\" = 1'-0\"", 1.0 / 768.0),
        ("1/32\" = 1'-0\"", 1.0 / 384.0),
        ("1/16\" = 1'-0\"", 1.0 / 192.0),
        ("3/32\" = 1'-0\"", 1.0 / 128.0),
        ("1/8\" = 1'-0\"", 1.0 / 96.0),
        ("3/16\" = 1'-0\"", 1.0 / 64.0),
        ("1/4\" = 1'-0\"", 1.0 / 48.0),
        ("3/8\" = 1'-0\"", 1.0 / 32.0),
        ("1/2\" = 1'-0\"", 1.0 / 24.0),
        ("3/4\" = 1'-0\"", 1.0 / 16.0),
        ("1\" = 1'-0\"", 1.0 / 12.0),
        ("1-1/2\" = 1'-0\"", 1.0 / 8.0),
        ("3\" = 1'-0\"", 1.0 / 4.0),
        ("6\" = 1'-0\"", 1.0 / 2.0),
        ("1'-0\" = 1'-0\"", 1.0),
    ];

}
