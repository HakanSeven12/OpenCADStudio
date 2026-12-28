// Auto-split from scene/mod.rs. Pure text-move; behaviour unchanged.
use super::*;

impl Scene {
    // ── Layout management ─────────────────────────────────────────────────

    pub fn model_pane_min_px(&self) -> f32 {
        let measured = f32::from_bits(
            self.view_state.model_pane_min_px
                .load(std::sync::atomic::Ordering::Relaxed),
        );
        if measured.is_finite() && measured > 1.0 {
            measured
        } else {
            MODEL_PANE_MIN_FALLBACK_PX
        }
    }

    pub fn model_pane_min_reporter(&self) -> std::sync::Arc<std::sync::atomic::AtomicU32> {
        self.view_state.model_pane_min_px.clone()
    }

    /// Create a paper-space layout. Wraps `document.add_layout` so the
    /// cached layout-name list is invalidated on insert.
    pub fn add_layout(&mut self, name: &str) -> document::Result<Handle> {
        let handle = self.session.document.add_layout(name)?;
        // Opening it fits the sheet the document made for it (placed at the
        // origin) to its page and, with LAYOUTCREATEVIEWPORT, gives it its
        // first viewport; saved before that, it is written with none.
        self.layout_setup.unopened_layouts.insert(name.to_string());
        self.bump_layout_epoch();
        Ok(handle)
    }

    /// Create the normal first model-content viewport for a layout without
    /// activating it. The document mutation belongs to the caller's undo step.
    pub fn initialize_layout_default_viewport(&mut self, layout_name: &str) {
        if self.session.current_layout == layout_name {
            self.add_layout_default_viewport(layout_name);
            return;
        }
        // Viewport placement and the current-layout content list are scoped to
        // the target sheet. Restore the view's current name directly afterward;
        // no camera, persisted active-tab state, or selection is switched.
        let previous = std::mem::replace(&mut self.session.current_layout, layout_name.to_owned());
        self.add_layout_default_viewport(layout_name);
        self.session.current_layout = previous;
    }

    /// Give layout `name` the page of layout `source`: its page setup,
    /// limits and UCS, and the sheet viewport's view. It opens as it is, so
    /// it does not get the first viewport a new layout gets. The paper-space
    /// objects are copied by the caller.
    pub fn copy_layout_page(&mut self, source: &str, name: &str) {
        let (Some(from), Some(to)) = (
            layout_named(&self.session.document, source),
            layout_named(&self.session.document, name),
        ) else {
            return;
        };
        // The sheets are the layouts' overall viewports: `viewport` records
        // the one last entered, which can be a viewport onto the model.
        let source_sheet = Self::layout_sheet_viewport_handle(&self.session.document, &from);
        let target_sheet = Self::layout_sheet_viewport_handle(&self.session.document, &to);
        if let Some(ObjectType::Layout(layout)) = self.session.document.objects.get_mut(&to.handle) {
            *layout = Box::new(document::objects::Layout {
                handle: to.handle,
                owner: to.owner,
                name: to.name.clone(),
                tab_order: to.tab_order,
                block_record: to.block_record,
                viewport: to.viewport,
                viewports: to.viewports.clone(),
                reactors: to.reactors.clone(),
                xdictionary_handle: to.xdictionary_handle,
                ..from.clone()
            });
        }
        // The copy gets its own clone of the source's extension dictionary
        // (records other tools keep on the layout), as AutoCAD's copy does.
        if let (Some(root), None) = (from.xdictionary_handle, to.xdictionary_handle) {
            let none = rustc_hash::FxHashMap::default();
            let mut created = Vec::new();
            if let Some(xdict) = ocs_session::Session::clone_xdict_tree(
                &mut self.session.document,
                from.handle,
                root,
                to.handle,
                &none,
                &none,
                &mut created,
            ) {
                if let Some(ObjectType::Layout(layout)) = self.session.document.objects.get_mut(&to.handle)
                {
                    layout.xdictionary_handle = Some(xdict);
                }
            }
        }
        // The copy shows every scale when its source does, wherever the
        // source keeps that: in its own record or in its xdata.
        let shows_every_scale =
            Self::stored_annotation_visibility(&self.session.document, from.handle);
        self.store_annotation_visibility(to.handle, shows_every_scale);
        let transparency = ocs_session::plot_transparency(&self.session.document, from.handle);
        self.session.set_plot_transparency(to.handle, transparency);
        if let Some(EntityType::Viewport(sheet)) = self.session.document.get_entity(source_sheet).cloned()
        {
            if let Some(EntityType::Viewport(target)) = self.session.document.get_entity_mut(target_sheet) {
                **target = document::entities::Viewport {
                    common: target.common.clone(),
                    ..*sheet
                };
            }
        }
        self.session
            .copy_viewport_layer_overrides([(source_sheet, target_sheet)]);
        // The scale the source sheet stores decides which annotative objects
        // on it show; the copy shows the same ones.
        if let Some(scale) =
            crate::scene::annotative::sheet_annotation_scale(&self.session.document, &from)
        {
            self.store_sheet_annotation_scale(target_sheet, scale);
        }
        self.layout_setup.unopened_layouts.remove(name);
        self.bump_layout_epoch();
    }

    /// Make `scale` the annotation scale sheet viewport `sheet` stores.
    fn store_sheet_annotation_scale(&mut self, sheet: Handle, scale: Handle) {
        if matches!(
            self.session.document.get_entity(sheet),
            Some(EntityType::Viewport(_))
        ) {
            self.session
                .document
                .set_viewport_annotation_scale(sheet, scale);
        }
    }

    /// [`Self::copy_layout_page`] from layout `source` of another drawing
    /// (LAYOUT Template): the page setup, limits and sheet view. The UCS,
    /// plot view and visual style it names are that drawing's objects, so
    /// the layout keeps its own; extension dictionary records stay behind,
    /// but for whether the layout shows every scale.
    pub fn copy_layout_page_from(
        &mut self,
        from_doc: &document::Document,
        source: &str,
        name: &str,
    ) {
        let (Some(from), Some(to)) = (
            layout_named(from_doc, source),
            layout_named(&self.session.document, name),
        ) else {
            return;
        };
        let source_sheet = Self::layout_sheet_viewport_handle(from_doc, &from);
        let target_sheet = Self::layout_sheet_viewport_handle(&self.session.document, &to);
        let stored = crate::scene::annotative::sheet_annotation_scale(from_doc, &from)
            .and_then(|handle| match from_doc.objects.get(&handle) {
                Some(ObjectType::Scale(scale)) => Some(scale.clone()),
                _ => None,
            });
        if let Some(ObjectType::Layout(layout)) = self.session.document.objects.get_mut(&to.handle) {
            *layout = Box::new(document::objects::Layout {
                handle: to.handle,
                owner: to.owner,
                name: to.name.clone(),
                tab_order: to.tab_order,
                block_record: to.block_record,
                viewport: to.viewport,
                viewports: to.viewports.clone(),
                base_ucs: to.base_ucs,
                named_ucs: to.named_ucs,
                reactors: to.reactors.clone(),
                xdictionary_handle: to.xdictionary_handle,
                plot_view_handle: to.plot_view_handle,
                visual_style_handle: to.visual_style_handle,
                ..from
            });
        }
        if let Some(EntityType::Viewport(sheet)) = from_doc.get_entity(source_sheet).cloned() {
            let mut sheet = *sheet;
            rebase_viewport(&mut sheet, from_doc, &self.session.document);
            if let Some(EntityType::Viewport(target)) = self.session.document.get_entity_mut(target_sheet) {
                **target = document::entities::Viewport {
                    common: target.common.clone(),
                    ..sheet
                };
            }
        }
        // The source sheet's annotation scale, matched by name in this
        // drawing (and added to it when missing), as the copy above does.
        if let Some(scale) = stored {
            // A drawing that owns no scales gets its standard set first: a
            // standard name then resolves to this drawing's own ratio, and
            // the list is not left holding that one scale alone.
            self.ensure_real_scale_list();
            let scale =
                crate::scene::annotative::ensure_scale_object(&mut self.session.document, &scale);
            self.store_sheet_annotation_scale(target_sheet, scale);
        }
        // Whether the layout shows every scale comes along too.
        let shows_every_scale = Self::stored_annotation_visibility(from_doc, from.handle);
        self.store_annotation_visibility(to.handle, shows_every_scale);
        let transparency = ocs_session::plot_transparency(from_doc, from.handle);
        self.session.set_plot_transparency(to.handle, transparency);
        self.layout_setup.unopened_layouts.remove(name);
        self.bump_layout_epoch();
    }

    /// The paper-space objects of layout `name`, without its sheet viewport.
    pub fn layout_paper_entities(&self, name: &str) -> Vec<Handle> {
        paper_entities_of(&self.session.document, name)
    }

    /// Rename a paper-space layout, including its ACAD_LAYOUT dictionary key.
    pub fn rename_layout(&mut self, old_name: &str, new_name: &str) {
        let mut renamed = false;
        for obj in self.session.document.objects.values_mut() {
            if let ObjectType::Layout(l) = obj {
                if l.name == old_name {
                    l.name = new_name.to_string();
                    renamed = true;
                    break;
                }
            }
        }
        if !renamed {
            return;
        }
        self.view_state.history.rename_layout(old_name, new_name);
        // The drawing says which sheet it was left on by its name.
        let document = &mut self.session.document;
        if crate::entities::drawing_vars::saved_active_layout(document).as_deref() == Some(old_name) {
            crate::entities::drawing_vars::set_saved_active_layout(document, new_name);
        }
        if self.layout_setup.unopened_layouts.remove(old_name) {
            self.layout_setup.unopened_layouts.insert(new_name.to_string());
        }
        let dictionary = self.session.document.header.acad_layout_dict_handle;
        if let Some(ObjectType::Dictionary(dictionary)) = self.session.document.objects.get_mut(&dictionary)
        {
            for (key, _) in dictionary.entries.iter_mut() {
                if *key == old_name {
                    *key = new_name.to_string();
                }
            }
        }
        self.bump_layout_epoch();
    }

    /// Delete a paper-space layout and all entities owned by it. A drawing
    /// keeps one, so an empty one takes the place of the last.
    /// Returns `false` if the layout was not found or is "Model".
    pub fn delete_layout(&mut self, name: &str) -> bool {
        if name == "Model" {
            return false;
        }

        let layout_info = self.session.document.objects.values().find_map(|obj| {
            if let ObjectType::Layout(l) = obj {
                if l.name == name {
                    return Some((l.handle, l.block_record));
                }
            }
            None
        });

        let (layout_handle, block_handle) = match layout_info {
            Some(info) => info,
            None => return false,
        };

        // Remove all entities that belong to this layout's block record.
        let to_remove: Vec<Handle> = self
            .session.document
            .entities()
            .filter(|e| e.common().owner_handle == block_handle)
            .map(|e| e.common().handle)
            .collect();
        for h in &to_remove {
            self.models.hatches.remove(h);
            self.models.meshes.remove(h);
            self.models.solid_models.remove(h);
            self.session.document.remove_entity(*h);
        }

        // Remove the Layout object itself.
        self.session.document.objects.remove(&layout_handle);
        self.view_state.history.forget_layout(name);

        // Drop the layout's dictionary entry so it does not dangle.
        let dict_handle = self.session.document.header.acad_layout_dict_handle;
        if let Some(ObjectType::Dictionary(d)) = self.session.document.objects.get_mut(&dict_handle) {
            d.entries.retain(|(k, _)| k != name);
        }

        // Remove the now-empty paper-space block record.
        let block_name = self
            .session.document
            .block_records
            .iter()
            .find(|b| b.handle == block_handle)
            .map(|b| b.name.clone());
        if let Some(bn) = block_name {
            self.session.document.block_records.remove(&bn);
        }
        if !self.session.document.objects.values().any(|object| {
            matches!(object, ObjectType::Layout(l) if !l.name.eq_ignore_ascii_case("Model"))
        }) {
            // Not under the name just deleted, which undo brings back.
            let free = if name.eq_ignore_ascii_case("Layout1") { "Layout2" } else { "Layout1" };
            let _ = self.add_layout(free);
        }

        // If the deleted layout was active, fall back to Model space.
        if self.session.current_layout == name {
            self.session.current_layout = "Model".to_string();
            self.sync_active_space_to_document();
        }

        self.bump_geometry();
        self.bump_layout_epoch();
        true
    }

    /// Swap the `tab_order` of two paper layouts so they appear in swapped order.
    pub fn swap_layout_order(&mut self, name_a: &str, name_b: &str) {
        let mut order_a: Option<i16> = None;
        let mut order_b: Option<i16> = None;
        for obj in self.session.document.objects.values() {
            if let ObjectType::Layout(l) = obj {
                if l.name == name_a {
                    order_a = Some(l.tab_order);
                }
                if l.name == name_b {
                    order_b = Some(l.tab_order);
                }
            }
        }
        if let (Some(oa), Some(ob)) = (order_a, order_b) {
            for obj in self.session.document.objects.values_mut() {
                if let ObjectType::Layout(l) = obj {
                    if l.name == name_a {
                        l.tab_order = ob;
                    } else if l.name == name_b {
                        l.tab_order = oa;
                    }
                }
            }
            self.bump_layout_epoch();
        }
    }

    /// Apply a complete paper-layout tab order. Model remains fixed at zero.
    pub fn set_layout_tab_order(&mut self, ordered_names: &[String]) {
        for obj in self.session.document.objects.values_mut() {
            if let ObjectType::Layout(layout) = obj {
                if layout.name == "Model" {
                    layout.tab_order = 0;
                } else if let Some(index) =
                    ordered_names.iter().position(|name| name == &layout.name)
                {
                    layout.tab_order = index as i16 + 1;
                }
            }
        }
        self.bump_layout_epoch();
    }

    /// Rebuild the `pane_grid` layout from the current `model_tiles` rects
    /// (each pane value = its tile index) — used after loading a tiled config
    /// from the VPort table so the panes match the restored tiles.
    pub fn rebuild_panes_from_tiles(&mut self) {
        let items: Vec<(usize, iced::Rectangle)> = self
            .view_state.model_tiles
            .borrow()
            .iter()
            .enumerate()
            .map(|(i, t)| (i, t.rect))
            .collect();
        let full = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        };
        let config = if items.is_empty() {
            iced::widget::pane_grid::Configuration::Pane(0)
        } else {
            config_from_rects(&items, full)
        };
        self.view_state.model_panes = iced::widget::pane_grid::State::with_configuration(config);
    }

    /// Replace the Model pane layout with a `pane_grid` configuration (VPORTS
    /// presets). Each resulting pane inherits the active tile's camera / style;
    /// pane values are compacted to `0..N` and `model_tiles` rebuilt to match.
    pub fn set_model_panes(&mut self, config: iced::widget::pane_grid::Configuration<usize>) {
        let cam = self.view_state.camera.borrow().clone();
        let (mode, grid_on, snap_on, spacing, plan_lock, hidden_clouds, cloud_look, geo_map) = {
            let tiles = self.view_state.model_tiles.borrow();
            let active = self
                .view_state.active_model_tile
                .get()
                .min(tiles.len().saturating_sub(1));
            tiles
                .get(active)
                .map(|t| {
                    (
                        t.render_mode,
                        t.grid_on,
                        t.snap_on,
                        t.spacing,
                        t.plan_lock.clone(),
                        Arc::clone(&t.hidden_clouds),
                        Arc::clone(&t.cloud_look),
                        t.geo_map,
                    )
                })
                .unwrap_or((
                    document::entities::ViewportRenderMode::Wireframe2D,
                    false,
                    false,
                    ViewSpacing::default(),
                    PlanLock::default(),
                    Default::default(),
                    Default::default(),
                    live_map::GeoMapMode::OFF,
                ))
        };
        self.view_state.model_panes = iced::widget::pane_grid::State::with_configuration(config);
        let order: Vec<iced::widget::pane_grid::Pane> =
            self.view_state.model_panes.iter().map(|(p, _)| *p).collect();
        let mut tiles = Vec::with_capacity(order.len());
        for (i, pane) in order.iter().enumerate() {
            if let Some(v) = self.view_state.model_panes.get_mut(*pane) {
                *v = i;
            }
            tiles.push(ModelTile {
                rect: iced::Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: 1.0,
                    height: 1.0,
                },
                camera: cam.clone(),
                render_mode: mode,
                grid_on,
                snap_on,
                spacing,
                plan_lock: plan_lock.clone(),
                hidden_clouds: Arc::clone(&hidden_clouds),
                cloud_look: Arc::clone(&cloud_look),
                geo_map,
            });
        }
        *self.view_state.model_tiles.borrow_mut() = tiles;
        self.view_state.active_model_tile.set(0);
    }

    /// Split the active Model pane through `pane_grid`, adding a new pane that
    /// inherits the active pane's camera / render-mode / grid. `horizontal`
    /// true → a horizontal divider (panes stacked); false → vertical (panes
    /// side by side). The active pane stays active.
    pub fn split_active_pane(&mut self, horizontal: bool) {
        use iced::widget::pane_grid::Axis;
        let active_idx = self.view_state.active_model_tile.get();
        // Keep the active tile's stored camera current before cloning it.
        if let Some(t) = self.view_state.model_tiles.borrow_mut().get_mut(active_idx) {
            t.camera = self.view_state.camera.borrow().clone();
        }
        let Some(active_pane) = self
            .view_state.model_panes
            .iter()
            .find(|(_, &v)| v == active_idx)
            .map(|(p, _)| *p)
        else {
            return;
        };
        let Some(clone) = self.view_state.model_tiles.borrow().get(active_idx).cloned() else {
            return;
        };
        let new_val = self.view_state.model_tiles.borrow().len();
        self.view_state.model_tiles.borrow_mut().push(clone);
        let axis = if horizontal {
            Axis::Horizontal
        } else {
            Axis::Vertical
        };
        if self.view_state.model_panes.split(axis, active_pane, new_val).is_none() {
            self.view_state.model_tiles.borrow_mut().pop();
            return;
        }
        self.compact_panes(active_pane);
    }

    /// Close the active Model pane (no-op on the last pane); the sibling that
    /// absorbs the space becomes active and its camera goes live.
    pub fn close_active_pane(&mut self) {
        if self.view_state.model_panes.len() <= 1 {
            return;
        }
        let active_idx = self.view_state.active_model_tile.get();
        if let Some(t) = self.view_state.model_tiles.borrow_mut().get_mut(active_idx) {
            t.camera = self.view_state.camera.borrow().clone();
        }
        let Some(active_pane) = self
            .view_state.model_panes
            .iter()
            .find(|(_, &v)| v == active_idx)
            .map(|(p, _)| *p)
        else {
            return;
        };
        if let Some((_, sibling)) = self.view_state.model_panes.close(active_pane) {
            self.compact_panes(sibling);
            let cam = self
                .view_state.model_tiles
                .borrow()
                .get(self.view_state.active_model_tile.get())
                .map(|t| t.camera.clone());
            if let Some(c) = cam {
                *self.view_state.camera.borrow_mut() = c;
                self.epochs.projection_bounds_epoch.set(0);
            }
        }
    }

    /// Swap two Model panes (by tile index) in the `pane_grid` layout — each
    /// viewport moves to the other's position, keeping its own camera / style.
    pub fn swap_model_panes(&mut self, a: usize, b: usize) {
        if a == b {
            return;
        }
        let pa = self
            .view_state.model_panes
            .iter()
            .find(|(_, &v)| v == a)
            .map(|(p, _)| *p);
        let pb = self
            .view_state.model_panes
            .iter()
            .find(|(_, &v)| v == b)
            .map(|(p, _)| *p);
        if let (Some(pa), Some(pb)) = (pa, pb) {
            self.view_state.model_panes.swap(pa, pb);
        }
    }

    /// Renumber pane values to a compact `0..N` in layout order and rebuild
    /// `model_tiles` to match (preserving each pane's data), so the pane value
    /// is always a valid `model_tiles` index. `active_pane` becomes the new
    /// active tile.
    fn compact_panes(&mut self, active_pane: iced::widget::pane_grid::Pane) {
        let old = self.view_state.model_tiles.borrow().clone();
        let order: Vec<iced::widget::pane_grid::Pane> =
            self.view_state.model_panes.iter().map(|(p, _)| *p).collect();
        let fallback = old.first().cloned().unwrap_or_else(|| ModelTile {
            rect: iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            },
            camera: self.view_state.camera.borrow().clone(),
            render_mode: document::entities::ViewportRenderMode::Wireframe2D,
            grid_on: false,
            snap_on: false,
            spacing: ViewSpacing::default(),
            plan_lock: PlanLock::default(),
            hidden_clouds: Default::default(),
            cloud_look: Default::default(),
            geo_map: live_map::GeoMapMode::OFF,
        });
        let mut new_tiles = Vec::with_capacity(order.len());
        let mut new_active = 0usize;
        for (new_idx, pane) in order.iter().enumerate() {
            let old_idx = *self.view_state.model_panes.get(*pane).unwrap_or(&0);
            new_tiles.push(
                old.get(old_idx)
                    .cloned()
                    .unwrap_or_else(|| fallback.clone()),
            );
            if let Some(v) = self.view_state.model_panes.get_mut(*pane) {
                *v = new_idx;
            }
            if *pane == active_pane {
                new_active = new_idx;
            }
        }
        *self.view_state.model_tiles.borrow_mut() = new_tiles;
        self.view_state.active_model_tile.set(new_active);
    }

    /// CVPORT: the number of the current viewport. In Model the tiled
    /// viewports count from 2 in pane order; on a layout's sheet it is 1, in
    /// a layout viewport that viewport's id.
    pub fn current_viewport_number(&self) -> i16 {
        if self.session.current_layout == "Model" {
            let last = self.view_state.model_tiles.borrow().len().saturating_sub(1);
            return 2 + self.view_state.active_model_tile.get().min(last) as i16;
        }
        self.session
            .active_viewport
            .and_then(|h| match self.session.document.get_entity(h) {
                Some(document::EntityType::Viewport(vp)) => Some(vp.id),
                _ => None,
            })
            .unwrap_or(1)
    }

    /// Make Model tile `idx` active, stashing the live camera into the outgoing
    /// tile and loading the incoming one. Returns `true` if the active tile
    /// changed. The caller bumps `camera_generation` and syncs the display.
    pub fn set_active_model_tile(&self, idx: usize) -> bool {
        if self.session.current_layout != "Model" {
            return false;
        }
        let old = self.view_state.active_model_tile.get();
        if idx == old || idx >= self.view_state.model_tiles.borrow().len() {
            return false;
        }
        let incoming = {
            let mut tiles = self.view_state.model_tiles.borrow_mut();
            if let Some(t) = tiles.get_mut(old) {
                t.camera = self.view_state.camera.borrow().clone();
            }
            tiles.get(idx).map(|t| t.camera.clone())
        };
        if let Some(cam) = incoming {
            *self.view_state.camera.borrow_mut() = cam;
            self.epochs.projection_bounds_epoch.set(0);
        }
        self.view_state.active_model_tile.set(idx);
        true
    }

    /// Divider bars between Model panes, as pixel rectangles within a
    /// `(vw, vh)` canvas — derived from the `pane_grid` split regions so they
    /// land exactly in the spacing gaps the renderer leaves. Each bar is
    /// `TILE_DIVIDER_PX` thick. Empty outside Model / for a single pane.
    pub fn model_pane_dividers(&self, vw: f32, vh: f32) -> Vec<iced::Rectangle> {
        use iced::widget::pane_grid::Axis;
        if self.session.current_layout != "Model" || vw < 1.0 || vh < 1.0 {
            return vec![];
        }
        let half = TILE_DIVIDER_PX * 0.5;
        self.view_state.model_panes
            .layout()
            .split_regions(
                TILE_DIVIDER_PX,
                self.model_pane_min_px(),
                iced::Size::new(vw, vh),
            )
            .values()
            .map(|(axis, region, ratio)| match axis {
                Axis::Vertical => {
                    let x = region.x + ratio * region.width;
                    iced::Rectangle {
                        x: x - half,
                        y: region.y,
                        width: TILE_DIVIDER_PX,
                        height: region.height,
                    }
                }
                Axis::Horizontal => {
                    let y = region.y + ratio * region.height;
                    iced::Rectangle {
                        x: region.x,
                        y: y - half,
                        width: region.width,
                        height: TILE_DIVIDER_PX,
                    }
                }
            })
            .collect()
    }

    /// Pixel rect of the Model pane under `cursor` (canvas-relative), for
    /// the hover outline. `None` outside Model, with a single pane (nothing to
    /// tell apart), or when the cursor is off every pane, e.g. on a divider.
    pub fn hovered_model_pane_px(
        &self,
        vw: f32,
        vh: f32,
        cursor: Option<iced::Point>,
    ) -> Option<iced::Rectangle> {
        if self.session.current_layout != "Model" || vw < 1.0 || vh < 1.0 {
            return None;
        }
        let cursor = cursor?;
        let regions = self.view_state.model_panes.layout().pane_regions(
            TILE_DIVIDER_PX,
            self.model_pane_min_px(),
            iced::Size::new(vw, vh),
        );
        if regions.len() < 2 {
            return None;
        }
        regions.values().find(|r| r.contains(cursor)).copied()
    }

    /// Top-left pixel corner of Model pane `idx` within a `(vw, vh)` canvas,
    /// derived from the `pane_grid` layout (so it matches the rendered pane).
    pub fn pane_origin_px(&self, idx: usize, vw: f32, vh: f32) -> iced::Point {
        if vw < 1.0 || vh < 1.0 {
            return iced::Point::ORIGIN;
        }
        let regions = self.view_state.model_panes.layout().pane_regions(
            TILE_DIVIDER_PX,
            self.model_pane_min_px(),
            iced::Size::new(vw, vh),
        );
        self.view_state.model_panes
            .iter()
            .find(|(_, &v)| v == idx)
            .and_then(|(pane, _)| regions.get(pane))
            .map(|r| iced::Point::new(r.x, r.y))
            .unwrap_or(iced::Point::ORIGIN)
    }

    /// Replace the Model tiled layout with the given normalized rectangles
    /// (each in 0..1). Every tile inherits the current camera; the first
    /// tile becomes active. Used by VPORTS presets and `reset_model_tiles`.
    /// Derive `model_tiles` rects from the `pane_grid` layout (the layout
    /// source of truth) for a canvas of `(canvas_w, canvas_h)` pixels — each
    /// pane's value is its `model_tiles` index. Called before the renderer /
    /// hit-test read tile rects so they track the live pane_grid layout and any
    /// in-flight resize, with the divider gap applied exactly as pane_grid draws
    /// it. No-op outside the Model layout.
    #[allow(dead_code)]
    pub fn sync_tiles_from_panes(&self, canvas_w: f32, canvas_h: f32) {
        if self.session.current_layout != "Model" || canvas_w < 1.0 || canvas_h < 1.0 {
            return;
        }
        let regions = self.view_state.model_panes.layout().pane_regions(
            TILE_DIVIDER_PX,
            self.model_pane_min_px(),
            iced::Size::new(canvas_w, canvas_h),
        );
        let mut tiles = self.view_state.model_tiles.borrow_mut();
        for (pane, &idx) in self.view_state.model_panes.iter() {
            if let (Some(r), Some(tile)) = (regions.get(pane), tiles.get_mut(idx)) {
                tile.rect = iced::Rectangle {
                    x: r.x / canvas_w,
                    y: r.y / canvas_h,
                    width: r.width / canvas_w,
                    height: r.height / canvas_h,
                };
            }
        }
    }

    /// Screen-pixel rectangle of the active Model tile within a canvas of
    /// `(vw, vh)`. Full canvas outside the Model layout or for a single
    /// tile. Used to map cursor coordinates into the active tile so pick /
    /// pan / ViewCube work per-pane in a tiled layout.
    /// Canvas bounds + camera for every Model tile whose grid display is on.
    /// Each pane renders its own grid independently of which tile is active or
    /// hovered, so the grid never flickers as the cursor crosses panes. The
    /// active tile uses the live camera (mid-orbit/pan); others use their
    /// stored camera. (#121)
    /// Screen rect + camera for every grid-on sub-view in the current layout —
    /// model tiles in model space, the sheet plus each floating viewport
    /// (clipped to its rectangle) in paper space. Derived from the same
    /// `active_viewports` enumeration the renderer uses, so the grid overlay can
    /// never drift from the views actually on screen (issue #121). The grid
    pub fn active_model_tile_bounds(&self, vw: f32, vh: f32) -> iced::Rectangle {
        if self.session.current_layout != "Model" {
            return iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: vw,
                height: vh,
            };
        }
        let tiles = self.view_state.model_tiles.borrow();
        let active = self
            .view_state.active_model_tile
            .get()
            .min(tiles.len().saturating_sub(1));
        match tiles.get(active) {
            Some(t) => iced::Rectangle {
                x: t.rect.x * vw,
                y: t.rect.y * vh,
                width: (t.rect.width * vw).max(1.0),
                height: (t.rect.height * vh).max(1.0),
            },
            None => iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: vw,
                height: vh,
            },
        }
    }
}

/// Reconstruct a `pane_grid` configuration from a set of (tile-index, rect)
/// items covering `region`, by recursively finding a full vertical or
/// horizontal guillotine cut. Non-guillotine input falls back to chained panes.
fn config_from_rects(
    items: &[(usize, iced::Rectangle)],
    region: iced::Rectangle,
) -> iced::widget::pane_grid::Configuration<usize> {
    use iced::widget::pane_grid::{Axis, Configuration as C};
    if items.len() == 1 {
        return C::Pane(items[0].0);
    }
    let eps = 1e-3;
    // Try a vertical cut: a boundary x where every rect is wholly left or right.
    let mut cuts: Vec<f32> = items.iter().map(|(_, r)| r.x + r.width).collect();
    cuts.sort_by(|a, b| a.total_cmp(b));
    for &x in &cuts {
        if x <= region.x + eps || x >= region.x + region.width - eps {
            continue;
        }
        let split_ok = items
            .iter()
            .all(|(_, r)| r.x + r.width <= x + eps || r.x >= x - eps);
        if !split_ok {
            continue;
        }
        let (a, b): (Vec<_>, Vec<_>) = items
            .iter()
            .cloned()
            .partition(|(_, r)| r.x + r.width <= x + eps);
        if a.is_empty() || b.is_empty() {
            continue;
        }
        let ra = iced::Rectangle {
            width: x - region.x,
            ..region
        };
        let rb = iced::Rectangle {
            x,
            width: region.x + region.width - x,
            ..region
        };
        return C::Split {
            axis: Axis::Vertical,
            ratio: ((x - region.x) / region.width).clamp(0.05, 0.95),
            a: Box::new(config_from_rects(&a, ra)),
            b: Box::new(config_from_rects(&b, rb)),
        };
    }
    // Try a horizontal cut: a boundary y where every rect is wholly above/below.
    let mut cuts: Vec<f32> = items.iter().map(|(_, r)| r.y + r.height).collect();
    cuts.sort_by(|a, b| a.total_cmp(b));
    for &y in &cuts {
        if y <= region.y + eps || y >= region.y + region.height - eps {
            continue;
        }
        let split_ok = items
            .iter()
            .all(|(_, r)| r.y + r.height <= y + eps || r.y >= y - eps);
        if !split_ok {
            continue;
        }
        let (a, b): (Vec<_>, Vec<_>) = items
            .iter()
            .cloned()
            .partition(|(_, r)| r.y + r.height <= y + eps);
        if a.is_empty() || b.is_empty() {
            continue;
        }
        let ra = iced::Rectangle {
            height: y - region.y,
            ..region
        };
        let rb = iced::Rectangle {
            y,
            height: region.y + region.height - y,
            ..region
        };
        return C::Split {
            axis: Axis::Horizontal,
            ratio: ((y - region.y) / region.height).clamp(0.05, 0.95),
            a: Box::new(config_from_rects(&a, ra)),
            b: Box::new(config_from_rects(&b, rb)),
        };
    }
    // Non-guillotine fallback: peel the first pane off the rest.
    let (first, rest) = items.split_first().unwrap();
    C::Split {
        axis: Axis::Vertical,
        ratio: 0.5,
        a: Box::new(C::Pane(first.0)),
        b: Box::new(config_from_rects(rest, region)),
    }
}

#[cfg(test)]
mod copy_layout_page_tests {
    use super::*;
    use document::objects::{Dictionary, XRecord};

    fn layout_xdict(scene: &Scene, name: &str) -> (Handle, Option<Handle>) {
        scene
            .session.document
            .objects
            .values()
            .find_map(|object| match object {
                ObjectType::Layout(layout) if layout.name == name => {
                    Some((layout.handle, layout.xdictionary_handle))
                }
                _ => None,
            })
            .expect("layout")
    }

    #[test]
    fn copy_gets_its_own_extension_dictionary() {
        let mut scene = Scene::new();
        scene.add_layout("Sheet").expect("add source");
        let (source, _) = layout_xdict(&scene, "Sheet");
        let root_h = scene.session.document.allocate_handle();
        let rec_h = scene.session.document.allocate_handle();
        let mut rec = XRecord::named("NOTE");
        rec.handle = rec_h;
        rec.owner = root_h;
        rec.add_string(1, "KEEP_ME");
        let mut root = Dictionary::new();
        root.handle = root_h;
        root.owner = source;
        root.add_entry("NOTE", rec_h);
        scene
            .session.document
            .objects
            .insert(root_h, ObjectType::Dictionary(root));
        scene
            .session.document
            .objects
            .insert(rec_h, ObjectType::XRecord(rec));
        if let Some(ObjectType::Layout(layout)) = scene.session.document.objects.get_mut(&source) {
            layout.xdictionary_handle = Some(root_h);
        }

        scene.add_layout("Copy").expect("add copy");
        scene.copy_layout_page("Sheet", "Copy");

        let (copy, xdict) = layout_xdict(&scene, "Copy");
        let xdict = xdict.expect("copy has an extension dictionary");
        assert_ne!(
            xdict, root_h,
            "the copy must not share the source's dictionary"
        );
        let Some(ObjectType::Dictionary(dict)) = scene.session.document.objects.get(&xdict) else {
            panic!("copied dictionary");
        };
        assert_eq!(dict.owner, copy);
        let (_, rec_copy) = dict
            .entries
            .iter()
            .find(|(k, _)| k == "NOTE")
            .expect("NOTE");
        assert_ne!(*rec_copy, rec_h);
        let Some(ObjectType::XRecord(rec)) = scene.session.document.objects.get(rec_copy) else {
            panic!("copied record");
        };
        assert_eq!(rec.owner, xdict);
        assert_eq!(layout_xdict(&scene, "Sheet").1, Some(root_h));
    }
}

/// The paper layouts of `document` whose names match `pattern` (wildcards,
/// comma-separated; `*` for all), in tab order.
pub fn sheet_layouts(document: &document::Document, pattern: &str) -> Vec<String> {
    let mut found: Vec<(i16, String)> = document
        .objects
        .values()
        .filter_map(|object| match object {
            document::objects::ObjectType::Layout(layout)
                if !layout.name.eq_ignore_ascii_case("Model")
                    && pattern
                        .split(',')
                        .any(|p| ocs_base::wildcard::wildcard_match(&layout.name, p.trim())) =>
            {
                Some((layout.tab_order, layout.name.clone()))
            }
            _ => None,
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, name)| name).collect()
}

/// The paper-space objects of layout `name` of `document`, without its
/// sheet viewport.
pub fn paper_entities_of(document: &document::Document, name: &str) -> Vec<Handle> {
    let Some(layout) = layout_named(document, name) else {
        return Vec::new();
    };
    // `viewport` records the viewport last entered, which can be one onto
    // the model: the sheet is the layout's overall viewport.
    let sheet = Scene::layout_sheet_viewport_handle(document, &layout);
    document
        .block_records
        .iter()
        .find(|br| br.handle == layout.block_record)
        .map(|br| {
            br.entity_handles
                .iter()
                .copied()
                .filter(|handle| *handle != sheet)
                .filter(|handle| {
                    !matches!(
                        document.get_entity(*handle),
                        None | Some(EntityType::Block(_) | EntityType::BlockEnd(_))
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The layout object called `name`.
pub(super) fn layout_named(document: &document::Document, name: &str) -> Option<document::objects::Layout> {
    document.objects.values().find_map(|object| match object {
        ObjectType::Layout(layout) if layout.name == name => Some((**layout).clone()),
        _ => None,
    })
}

/// Points viewport `vp`, read from drawing `from`, at the objects of drawing
/// `to`: its frozen layers by name (a layer `to` lacks is dropped), and its
/// clip boundary, UCS, background, shade plot, visual style and sun cleared,
/// as `from` holds those.
pub fn rebase_viewport(
    vp: &mut document::entities::Viewport,
    from: &document::Document,
    to: &document::Document,
) {
    vp.frozen_layers = vp
        .frozen_layers
        .iter()
        .filter_map(|handle| {
            let name = &from.layers.iter().find(|layer| layer.handle == *handle)?.name;
            to.layers.get(name).map(|layer| layer.handle)
        })
        .collect();
    vp.clip_boundary_handle = Handle::NULL;
    vp.ucs_handle = Handle::NULL;
    vp.base_ucs_handle = Handle::NULL;
    vp.background_handle = Handle::NULL;
    vp.shade_plot_handle = Handle::NULL;
    vp.visual_style_handle = Handle::NULL;
    vp.sun_handle = Handle::NULL;
}
