// Auto-split from scene/mod.rs. Pure text-move; behaviour unchanged.
use super::point_table::PointTable;
use super::*;

/// A visible part of a model viewport, measured on the physical display.
/// A non-plan camera can size underlays but has no rectangular image crop.
pub(super) struct SheetRasterView {
    pub handle: Handle,
    pub world_per_pixel: f32,
    pub bounds: Option<[f64; 4]>,
}

/// The hatches, masks and pictures of a sheet.
pub(super) type SheetModels = (
    Arc<Vec<HatchModel>>,
    Arc<Vec<HatchModel>>,
    Arc<Vec<ImageModel>>,
);

impl Scene {
    pub fn paper_viewport_handles(&self) -> (Handle, Handle, Arc<Vec<Handle>>) {
        {
            let cache = self.caches.paper_viewport_cache.borrow();
            if let Some(cache) = cache.get(&self.session.current_layout) {
                if cache.epoch == self.epochs.geometry_epoch && cache.layout == self.session.current_layout {
                    return (cache.layout_block, cache.sheet, Arc::clone(&cache.content));
                }
            }
        }

        let layout_block = self.current_layout_block_handle();
        let sheet = self.current_layout_sheet_viewport_handle();
        let paper_limits = self.paper_limits();
        let is_content = |handle: Handle| {
            let Some(EntityType::Viewport(vp)) = self.session.document.get_entity(handle) else {
                return false;
            };
            vp.common.owner_handle == layout_block
                && if sheet.is_valid() {
                    handle != sheet
                } else {
                    !Self::is_sheet_viewport(&self.session.document, vp)
                }
        };
        // The block record's owned list keeps the drawing's stored order on a
        // healthy layout, but it is a hint, never the sole source: an import
        // whose assigned handles no longer match the stored list (or one holding
        // handles the entity table cannot resolve) must not silently drop the
        // layout's whole content. Union the resolving list entries with the same
        // ownership scan the empty-list path already used.
        let record = self
            .session.document
            .block_records
            .iter()
            .find(|block| block.handle == layout_block);
        let record_list = record
            .map(|block| block.entity_handles.as_slice())
            .unwrap_or(&[]);
        let record_unresolved = record_list
            .iter()
            .any(|handle| self.session.document.get_entity(*handle).is_none());
        let mut content: Vec<Handle> = record_list
            .iter()
            .copied()
            .filter(|handle| is_content(*handle))
            .collect();
        if record.is_none() || record_unresolved || content.is_empty() {
            for entity in self.session.document.entities() {
                let handle = entity.common().handle;
                if is_content(handle) && !content.contains(&handle) {
                    content.push(handle);
                }
            }
        }
        let content = Arc::new(content);
        self.caches.paper_viewport_cache.borrow_mut().insert(
            self.session.current_layout.clone(),
            PaperViewportCache {
                epoch: self.epochs.geometry_epoch,
                layout: self.session.current_layout.clone(),
                layout_block,
                sheet,
                content: Arc::clone(&content),
                paper_limits,
            },
        );
        (layout_block, sheet, content)
    }

    /// Could any viewport in this layout draw a grid?
    ///
    /// Read from the same fields `active_viewports` copies into
    /// `ViewportInstance::grid_on`, and deliberately without the visibility
    /// filters that function also applies: answering "maybe" only costs the
    /// work that would have happened anyway, while answering "no" wrongly
    /// would drop a grid the user asked for.
    fn any_viewport_grid_on(&self) -> bool {
        if self.session.current_layout == "Model" {
            return self.view_state.model_tiles.borrow().iter().any(|tile| tile.grid_on);
        }
        let (_, sheet, content) = self.paper_viewport_handles();
        let grid_on = |handle: Handle| {
            matches!(
                self.session.document.get_entity(handle),
                Some(EntityType::Viewport(vp)) if vp.status.grid_on
            )
        };
        grid_on(sheet) || content.iter().copied().any(grid_on)
    }

    pub fn grid_views(
        &self,
        vw: f32,
        vh: f32,
    ) -> Vec<(iced::Rectangle, Camera, Handle, ViewSpacing)> {
        // `active_viewports` resolves a camera for every viewport, and
        // `camera_for_viewport` reaches `model_space_extents`, which outside the
        // Model layout tessellates the whole drawing. Filtering on `grid_on`
        // afterwards threw all of that away: on the reproducer the first paper
        // frame spent 7.8 s here to produce `n=0` views. Ask first.
        if !self.any_viewport_grid_on() {
            return Vec::new();
        }
        self.active_viewports(vw, vh, document::entities::ViewportRenderMode::Wireframe2D)
            .into_iter()
            .filter(|inst| inst.grid_on)
            .map(|inst| (inst.screen_rect, inst.camera, inst.handle, inst.spacing))
            .collect()
    }
    /// The viewports to render this frame, one entry per scissor pass.
    ///
    /// - **Model layout**: a single full-canvas instance driven by the
    ///   scene camera (tiled splits will append more later). `model_mode`
    ///   supplies its render mode (held on the tab, not the scene).
    /// - **Paper layout**: one instance per content viewport entity
    ///   (`id > 1`, owned by the current layout block, switched on), using each
    ///   viewport's own camera and render mode. `model_mode` temporarily
    ///   overrides the active viewport so the visual-style gallery can preview
    ///   on hover without modifying the document.
    pub fn active_viewports(
        &self,
        canvas_w: f32,
        canvas_h: f32,
        model_mode: document::entities::ViewportRenderMode,
    ) -> Vec<ViewportInstance> {
        if self.session.current_layout == "Model" {
            let tiles = self.view_state.model_tiles.borrow();
            let active = self
                .view_state.active_model_tile
                .get()
                .min(tiles.len().saturating_sub(1));
            return tiles
                .iter()
                .enumerate()
                .map(|(i, tile)| {
                    // The active tile renders the live camera (orbit/pan act
                    // on it); inactive tiles use their stored snapshot.
                    let camera = if i == active {
                        self.view_state.camera.borrow().clone()
                    } else {
                        tile.camera.clone()
                    };
                    ViewportInstance {
                        handle: Handle::NULL,
                        tile_idx: Some(i),
                        screen_rect: iced::Rectangle {
                            x: tile.rect.x * canvas_w,
                            y: tile.rect.y * canvas_h,
                            width: tile.rect.width * canvas_w,
                            height: tile.rect.height * canvas_h,
                        },
                        camera,
                        // The active tile shows the live mode the picker
                        // drives; every other tile keeps its own stored
                        // style so editing one never disturbs the rest.
                        render_mode: if i == active {
                            model_mode
                        } else {
                            tile.render_mode
                        },
                        active: i == active,
                        grid_on: tile.grid_on,
                        spacing: tile.spacing,
                        paper_sheet: false,
                        sheet_over: false,
                    }
                })
                .collect();
        }
        let (_, sheet_handle, content_handles) = self.paper_viewport_handles();
        let mut out: Vec<ViewportInstance> = Vec::new();
        // The full-canvas sheet viewport renders the paper-space entities
        // themselves — the layout's own view, drawn first so the floating
        // content viewports overlay it. Its camera keeps the paper pan/zoom
        // (target + ortho size) but is LOCKED to the top/plan orientation:
        // paper is 2-D, so the sheet never orbits.
        let mut sheet_cam = self.view_state.camera.borrow().clone();
        sheet_cam.yaw = 0.0;
        sheet_cam.pitch = std::f32::consts::FRAC_PI_2;
        sheet_cam.rotation = view::camera::yaw_pitch_to_quat(0.0, std::f32::consts::FRAC_PI_2, 0.0);
        sheet_cam.projection = view::camera::Projection::Orthographic;
        let metric = self.drawing_is_metric();
        let (sheet_grid_on, sheet_spacing) = match self.session.document.get_entity(sheet_handle) {
            Some(EntityType::Viewport(vp)) => {
                (vp.status.grid_on, ViewSpacing::of_viewport(vp, metric))
            }
            _ => (false, ViewSpacing::of_units(metric)),
        };
        out.push(ViewportInstance {
            handle: Handle::NULL,
            tile_idx: None,
            screen_rect: iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: canvas_w,
                height: canvas_h,
            },
            camera: sheet_cam,
            render_mode: document::entities::ViewportRenderMode::Wireframe2D,
            active: false,
            grid_on: sheet_grid_on,
            spacing: sheet_spacing,
            paper_sheet: true,
            sheet_over: false,
        });
        for &handle in content_handles.iter() {
            let Some(EntityType::Viewport(vp)) = self.session.document.get_entity(handle) else {
                continue;
            };
            // A grip drag hides only the frame (the overlay redraws it); the
            // document viewport already follows the drag, so keep its model
            // contents live instead of blanking them until release (#3100).
            if !vp.is_on()
                || (self.entity_temporarily_hidden(handle)
                    && !self.previews.preview_hidden.contains(&handle))
            {
                continue;
            }
            let h = vp.common.handle;
            let (Some(screen_rect), Some(camera)) = (
                self.viewport_screen_rect(h, (canvas_w, canvas_h)),
                self.camera_for_viewport(h),
            ) else {
                continue;
            };
            out.push(ViewportInstance {
                handle: h,
                tile_idx: None,
                screen_rect,
                camera,
                render_mode: if self.session.active_viewport == Some(h) {
                    model_mode
                } else {
                    vp.render_mode
                },
                active: self.session.active_viewport == Some(h),
                grid_on: vp.status.grid_on,
                spacing: ViewSpacing::of_viewport(vp, metric),
                paper_sheet: false,
                sheet_over: false,
            });
        }
        out
    }

    /// Appends the second sheet pass to a frame's `instances` when the sheet
    /// has entities after the first content viewport in draw order: they go
    /// over the viewports. `tint_selected` as the frame's sheet pass has it;
    /// `enabled` false keeps the sheet whole. The frame's sheet passes read
    /// the outcome through [`Self::sheet_split_for`].
    pub(super) fn push_sheet_over(&self, instances: &mut Vec<ViewportInstance>, tint_selected: bool, enabled: bool) {
        let over = enabled
            .then(|| instances.iter().find(|i| i.paper_sheet && !i.sheet_over))
            .flatten()
            .filter(|_| instances.iter().any(|i| !i.paper_sheet))
            .filter(|_| self.paper_sheet_split(tint_selected).is_some())
            .map(|sheet| ViewportInstance { sheet_over: true, grid_on: false, ..sheet.clone() });
        self.caches.paper_sheet_split_cache.borrow_mut().frame_split = over.is_some();
        instances.extend(over);
    }

    /// The split a sheet pass of this frame draws with (see
    /// [`Self::push_sheet_over`]); `None` for every other view.
    pub(super) fn sheet_split_for(&self, inst: &ViewportInstance, tint_selected: bool) -> Option<SheetSplit> {
        (inst.paper_sheet && self.caches.paper_sheet_split_cache.borrow().frame_split)
            .then(|| self.paper_sheet_split(tint_selected))
            .flatten()
    }

    /// Where the sheet splits into the passes under and over the content
    /// viewports: after the first content viewport shown, in draw order.
    /// `None` in Model, without a content viewport on, or when nothing of the
    /// sheet comes after it.
    pub(super) fn paper_sheet_split(&self, tint_selected: bool) -> Option<SheetSplit> {
        if self.session.current_layout == "Model" {
            return None;
        }
        let (_, _, content) = self.paper_viewport_handles();
        let depths = self.draw_depth_map();
        let first = content
            .iter()
            .filter(|h| self.session.viewport_displays_content(**h))
            .filter_map(|h| depths.get(&h.value()).copied())
            .min_by(|a, b| (a[0], a[1]).partial_cmp(&(b[0], b[1])).unwrap_or(std::cmp::Ordering::Equal))?;
        let key = self.epochs.geometry_epoch.rotate_left(32)
            ^ (Arc::as_ptr(&depths) as usize as u64)
            ^ (u64::from(first[0].to_bits()) << 32 | u64::from(first[1].to_bits())).rotate_left(7);
        let viewports = content.iter().map(|h| h.value()).collect();
        let split = SheetSplit { depths, first, viewports, key };
        let wires = self.paper_sheet_wires_arc();
        let (hatches, wipeouts, images) = self.paper_sheet_render_models_for_view(tint_selected);
        let sources = key
            ^ (Arc::as_ptr(&wires.wires) as usize as u64).rotate_left(11)
            ^ wires.points.content_gen().rotate_left(17)
            ^ (Arc::as_ptr(&hatches) as usize as u64).rotate_left(23)
            ^ (Arc::as_ptr(&wipeouts) as usize as u64).rotate_left(37)
            ^ (Arc::as_ptr(&images) as usize as u64).rotate_left(51);
        let known = self.caches.paper_sheet_split_cache.borrow().any_over.filter(|(k, _)| *k == sources);
        let any_over = known.map(|(_, any)| any).unwrap_or_else(|| {
            let entity_over = |e: &Option<Handle>| e.is_some_and(|h| split.is_over(h.value()));
            let any = wires.wires.iter().any(|w| split.is_over_name(&w.name))
                || wires.points.rows().any(|row| split.is_over(row.handle.value()))
                || hatches.iter().any(|h| entity_over(&h.entity))
                || wipeouts.iter().any(|h| entity_over(&h.entity))
                || images.iter().any(|i| entity_over(&i.entity));
            self.caches.paper_sheet_split_cache.borrow_mut().any_over = Some((sources, any));
            any
        });
        any_over.then_some(split)
    }

    pub(super) fn paper_sheet_render_models(
        &self,
    ) -> SheetModels {
        self.paper_sheet_render_models_for_view(true)
    }

    pub(super) fn paper_sheet_render_models_for_view(
        &self,
        tint_selected: bool,
    ) -> SheetModels {
        let selected = if tint_selected {
            self.selected_hatch_sig()
        } else {
            0
        };
        let annotation_scale = self.session.paper_annotation_scale_handle();
        let annotation_all_visible = self.annotation_all_visible();
        let sheet_frozen = self
            .sheet_frozen_layers()
            .map_or(0, |frozen| Self::frozen_layers_sig(&frozen));
        let layer_walk = self.view_walk_sig(self.current_layout_block_handle());
        let reuse = {
            let cache = self.caches.paper_sheet_render_cache.borrow();
            if let Some(cache) = cache.get(&self.session.current_layout) {
                // A block reference places the fills, masks and images of its
                // block, and the sheet's annotation scale can hide it.
                let hatch_memo = std::cell::RefCell::new(std::collections::HashMap::new());
                if cache.layout == self.session.current_layout
                    && cache.sheet_frozen == sheet_frozen
                    && cache.layer_walk == layer_walk
                    && cache.selected == selected
                    && cache.paper_bg == self.view_state.paper_bg_color
                    && cache.annotation_scale == annotation_scale
                    && cache.annotation_all_visible == annotation_all_visible
                    && self.category_cache_valid(
                        cache.epoch,
                        super::CACHE_CATEGORY_HATCH | super::CACHE_CATEGORY_INSERT_HATCH,
                        |handle| {
                            self.models.hatches.contains_key(&handle)
                                || self.insert_may_place_hatches(handle, &hatch_memo)
                                // A reference that placed fills before the
                                // edit (repointed to a block without them)
                                // still changes the list.
                                || cache.fill_hosts.contains(&handle)
                        },
                    )
                    && self.wipeout_cache_current(cache.epoch, cache.wipeouts.is_empty())
                    && self.category_cache_valid(
                        cache.epoch,
                        super::CACHE_CATEGORY_IMAGE,
                        |handle| self.affects_image_cache(handle),
                    )
                {
                    Some((
                        Arc::clone(&cache.hatches),
                        Arc::clone(&cache.wipeouts),
                        Arc::clone(&cache.images),
                    ))
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some(models) = reuse {
            if let Some(cache) = self
                .caches.paper_sheet_render_cache
                .borrow_mut()
                .get_mut(&self.session.current_layout)
            {
                cache.epoch = self.epochs.geometry_epoch;
            }
            return models;
        }

        let mut hatches = Vec::new();
        if let Some(sheet) = self.paper_sheet_fill() {
            hatches.push(sheet);
        }
        let (canvas, fill_hosts) = self.paper_canvas_hatches(tint_selected);
        hatches.extend(canvas);
        let hatches = Arc::new(hatches);
        let wipeouts = self.paper_canvas_wipeouts();
        let images = self.paper_sheet_images();
        self.caches.paper_sheet_render_cache.borrow_mut().insert(
            self.session.current_layout.clone(),
            PaperSheetRenderCache {
                epoch: self.epochs.geometry_epoch,
                layer_walk,
                layout: self.session.current_layout.clone(),
                selected,
                paper_bg: self.view_state.paper_bg_color,
                annotation_scale,
                annotation_all_visible,
                sheet_frozen,
                hatches: Arc::clone(&hatches),
                fill_hosts,
                wipeouts: Arc::clone(&wipeouts),
                images: Arc::clone(&images),
            },
        );
        (hatches, wipeouts, images)
    }

    /// Convert a paper-space Viewport entity's position/size into a pixel
    /// `Rectangle` relative to the top-left of the canvas.
    ///
    /// Uses the same top-down ortho transform as the GPU sheet viewport so the
    /// overlay lands exactly over the drawn viewport border regardless of zoom
    /// or pan level.
    pub fn viewport_screen_rect(
        &self,
        vp_handle: Handle,
        canvas_px: (f32, f32),
    ) -> Option<iced::Rectangle> {
        let vp = match self.session.document.get_entity(vp_handle) {
            Some(EntityType::Viewport(vp)) => vp,
            _ => return None,
        };

        let (canvas_w, canvas_h) = canvas_px;
        if canvas_w < 1.0 || canvas_h < 1.0 {
            return None;
        }

        let cam = self.view_state.camera.borrow();
        let aspect = canvas_w / canvas_h;
        let half_h = cam.ortho_size();
        let half_w = half_h * aspect;
        let tx = cam.target.x as f32;
        let ty = cam.target.y as f32;
        drop(cam);

        // Top-down ortho mapping matching the GPU sheet viewport's camera.
        let to_px = |wx: f32, wy: f32| -> (f32, f32) {
            let x = (wx - tx + half_w) / (2.0 * half_w) * canvas_w;
            let y = (ty + half_h - wy) / (2.0 * half_h) * canvas_h;
            (x, y)
        };

        let cx = vp.center.x as f32;
        let cy = vp.center.y as f32;
        let hw = (vp.width / 2.0) as f32;
        let hh = (vp.height / 2.0) as f32;

        let (x0, y0) = to_px(cx - hw, cy + hh); // top-left in screen
        let (x1, y1) = to_px(cx + hw, cy - hh); // bottom-right in screen

        let w = (x1 - x0).max(1.0);
        let h = (y1 - y0).max(1.0);

        Some(iced::Rectangle {
            x: x0,
            y: y0,
            width: w,
            height: h,
        })
    }

    /// Physical sheet bounds in canvas pixels. Uses the same forced top-down
    /// paper transform as the GPU sheet viewport, ignoring stored camera twist.
    pub fn paper_sheet_screen_rect(&self, canvas_px: (f32, f32)) -> Option<iced::Rectangle> {
        let ((x0, y0), (x1, y1)) = self.paper_limits()?;
        let (canvas_w, canvas_h) = canvas_px;
        if canvas_w < 1.0 || canvas_h < 1.0 {
            return None;
        }

        let cam = self.view_state.camera.borrow();
        let half_h = cam.ortho_size();
        let half_w = half_h * canvas_w / canvas_h;
        let tx = cam.target.x as f32;
        let ty = cam.target.y as f32;
        drop(cam);
        let to_px = |wx: f32, wy: f32| -> (f32, f32) {
            let x = (wx - tx + half_w) / (2.0 * half_w) * canvas_w;
            let y = (ty + half_h - wy) / (2.0 * half_h) * canvas_h;
            (x, y)
        };
        let min_x = x0.min(x1) as f32;
        let max_x = x0.max(x1) as f32;
        let min_y = y0.min(y1) as f32;
        let max_y = y0.max(y1) as f32;
        let (left, top) = to_px(min_x, max_y);
        let (right, bottom) = to_px(max_x, min_y);
        Some(iced::Rectangle {
            x: left,
            y: top,
            width: (right - left).max(0.0),
            height: (bottom - top).max(0.0),
        })
    }
    // ── Paper-space helpers ───────────────────────────────────────────────

    /// Paper-layout hatch fills, restricted to the active layout block (used by
    /// paper-space hatch hit-testing / export). The GPU-rendered
    /// content viewports already draw model-block hatches inside their
    /// own scissor; including those here would also draw them on the
    /// paper sheet through the paper camera (huge / off-position), so
    /// restrict the canvas list to entities owned by the active paper
    /// layout block. Iterates the source `self.hatches` map (keyed by
    /// entity handle) rather than the already-flattened arc — the
    /// flattened arc carries pattern names, not handles, so filtering
    /// there is unreliable.
    ///
    /// Also returns the block references whose fills it placed.
    fn paper_canvas_hatches(
        &self,
        tint_selected: bool,
    ) -> (Vec<HatchModel>, rustc_hash::FxHashSet<Handle>) {
        let layout_block = self.current_layout_block_handle();
        // LAYWALK: when the sheet's own space is walked, layers outside the
        // visible set hide here as if frozen — captured once, like the walk
        // never changes within a build.
        let layer_walk = self.render_space_layer_walk(layout_block, None);
        let sheet_frozen = self.sheet_frozen_layers();
        let layer_hidden = |layer: &str| {
            self.session.document.layers.get(layer).is_some_and(|l| {
                l.flags.off
                    || l.flags.frozen
                    || layer_walk.is_some_and(|walk| !walk.contains(&l.handle))
                    || sheet_frozen.as_ref().is_some_and(|frozen| frozen.contains(&l.handle))
            })
        };
        let mut models: Vec<HatchModel> = Vec::new();
        let annotation_scale_handle = self.session.paper_annotation_scale_handle();
        let all_visible = self.annotation_all_visible();
        for (&handle, model) in self.models.hatches.iter() {
            let Some(source) = self.session.document.get_entity(handle) else {
                continue;
            };
            let contextual = crate::scene::annotative::entity_for_annotation_context(
                &self.session.document,
                source,
                annotation_scale_handle,
            );
            let entity = contextual.as_ref();
            // Paper-space SOLIDs already carry WCS-aware wire fill triangles.
            // Keep their cached XY HatchModel out of the sheet set so the same
            // entity is not emitted twice (#617). Model fills projected through
            // floating viewports still use `plot_hatches_for_block` below.
            if matches!(entity, EntityType::Solid(_)) {
                continue;
            }
            let c = entity.common();
            if c.invisible
                || self.entity_temporarily_hidden(handle)
                || layer_hidden(&c.layer)
                || crate::scene::annotative::annotative_offscale_for(
                    &self.session.document,
                    c,
                    annotation_scale_handle,
                    all_visible,
                )
            {
                continue;
            }
            if !self.belongs_to_visible_block(handle, c.owner_handle, layout_block) {
                continue;
            }
            let mut m = match entity {
                EntityType::Hatch(dxf)
                    if crate::scene::annotative::active_object_context_for_scale(
                        &self.session.document,
                        handle,
                        annotation_scale_handle,
                    )
                    .is_some() =>
                {
                    Self::hatch_model_from_dxf(dxf, model.color).unwrap_or_else(|| model.clone())
                }
                _ => model.clone(),
            };
            let style = self.render_style(entity);
            if matches!(m.pattern, model::hatch_model::HatchPattern::Gradient { .. }) {
                m.set_alpha(style.0[3]);
            } else {
                m.color = style.0;
            }
            m.aci = style.4;
            m.line_weight_px = style.3;
            if let EntityType::Hatch(dxf) = entity {
                // Only re-apply pattern_scale/angle for catalog-derived patterns
                // (empty stored lines). A pattern built from the hatch's own
                // stored lines is already final (scale 1 / angle 0).
                if let model::hatch_model::HatchPattern::Pattern(_) = &m.pattern {
                    if dxf.pattern.lines.is_empty() {
                        m.angle_offset = dxf.pattern_angle as f32;
                        m.scale = dxf.pattern_scale as f32;
                    }
                }
            }
            if tint_selected && self.session.selection_set.selected.contains(&handle) {
                m.color = [0.15, 0.55, 1.00, m.color[3]];
            }
            models.push(m);
        }
        // Hatch fills nested inside a block INSERT are owned by the block
        // record, so the loop above — which only keeps hatches owned by
        // `layout_block` — never sees them. Walk the layout's visible block
        // instances and materialize their fills at world position, so export
        // carries the block's colours instead of bare outlines.
        let view = ViewSpec {
            all_visible,
            ..self.view_spec(layout_block, None, annotation_scale_handle, None, None)
        };
        let mut hosts = rustc_hash::FxHashSet::default();
        for (host, model) in self.instanced_hatch_models_hosted_for_document(
            &self.session.document,
            &view,
            super::entity::FillWalk::default(),
        ) {
            hosts.insert(host);
            models.push(model);
        }
        (models, hosts)
    }
    pub fn paper_plot_hatches(&self) -> Arc<Vec<HatchModel>> {
        let layout_block = self.current_layout_block_handle();
        let frozen = self.sheet_frozen_layers();
        Arc::new(self.plot_hatches_for_block(
            layout_block,
            frozen.as_ref(),
            self.session.paper_annotation_scale_handle(),
            self.annotation_all_visible(),
            None,
        ))
    }

    /// Plot-only hatch set for a specific block. Paper PDF generation uses this
    /// for the model block behind each floating viewport; unlike
    /// `paper_canvas_hatches`, it must not include the active paper block.
    /// The fills take the layer overrides of `viewport`, as its lines do.
    pub(super) fn plot_hatches_for_block(
        &self,
        block: Handle,
        frozen: Option<&rustc_hash::FxHashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
    ) -> Vec<HatchModel> {
        // The walked space hides its outside-set layers in sheet fills too;
        // foreign blocks / plot passes resolve to `None` and stay complete.
        let layer_walk = self.render_space_layer_walk(block, None);
        let layer_hidden = |layer: &str| {
            self.session.document.layers.get(layer).is_some_and(|l| {
                l.flags.off
                    || l.flags.frozen
                    || layer_walk.is_some_and(|walk| !walk.contains(&l.handle))
            })
        };
        let layer_plottable = |layer: &str| {
            self.session.document
                .layers
                .get(layer)
                .map(|l| l.is_plottable)
                .unwrap_or(true)
        };
        // Plot items are stacked by draw depth; a fill left at 0 lands above
        // or below lines by chance instead of where DRAWORDER put it. (#1345)
        let depth_map = self.draw_depth_map();
        let mut models = Vec::new();
        for (&handle, model) in self.models.hatches.iter() {
            let Some(source) = self.session.document.get_entity(handle) else {
                continue;
            };
            let contextual = crate::scene::annotative::entity_for_annotation_context(
                &self.session.document,
                source,
                annotation_scale_handle,
            );
            let entity = contextual.as_ref();
            // A SOLID is filled by its wire.
            if matches!(entity, EntityType::Solid(_)) {
                continue;
            }
            let common = entity.common();
            if common.invisible
                || self.entity_temporarily_hidden(handle)
                // A plot shows what HIDEOBJECTS hides as hidden, revealed or not.
                || self.session.visibility.object_isolation.hides(handle)
                || layer_hidden(&common.layer)
                || !layer_plottable(&common.layer)
                || self.layer_frozen_in(&common.layer, frozen)
                || crate::scene::annotative::annotative_offscale_for(
                    &self.session.document,
                    common,
                    annotation_scale_handle,
                    all_visible,
                )
                || !self.belongs_to_visible_block(handle, common.owner_handle, block)
            {
                continue;
            }
            let mut hatch = match entity {
                EntityType::Hatch(dxf)
                    if crate::scene::annotative::active_object_context_for_scale(
                        &self.session.document,
                        handle,
                        annotation_scale_handle,
                    )
                    .is_some() =>
                {
                    Self::hatch_model_from_dxf(dxf, model.color).unwrap_or_else(|| model.clone())
                }
                _ => model.clone(),
            };
            hatch.entity = Some(handle);
            // Resolve against the sheet, like the block-child fills below, not
            // the screen: in Model the screen is dark, so colour 7 / ByBlock
            // fills stayed white and vanished on the white page.
            let mut style = view::render::render_style_for_viewport(&self.session.document, entity, viewport);
            style.0 = view::render::adapt_to_bg(style.0, self.view_state.paper_bg_color);
            if matches!(
                hatch.pattern,
                model::hatch_model::HatchPattern::Gradient { .. }
            ) {
                hatch.set_alpha(style.0[3]);
            } else {
                hatch.color = style.0;
            }
            hatch.aci = style.4;
            hatch.line_weight_px = style.3;
            hatch.draw_depth = depth_map.get(&handle.value()).map_or(0.0, |depth| depth[0]);
            if let EntityType::Hatch(dxf) = entity {
                // The background fill plots under the pattern, as on screen.
                let fill_style = (style.0, style.4);
                if let Some(mut backdrop) = self.hatch_backdrop(dxf, &hatch, fill_style, viewport) {
                    backdrop.color = view::render::adapt_to_bg(backdrop.color, self.view_state.paper_bg_color);
                    backdrop.name = hatch.name.clone();
                    backdrop.entity = Some(handle);
                    models.push(backdrop);
                }
                if let model::hatch_model::HatchPattern::Pattern(_) = &hatch.pattern {
                    if dxf.pattern.lines.is_empty() {
                        hatch.angle_offset = dxf.pattern_angle as f32;
                        hatch.scale = dxf.pattern_scale as f32;
                    }
                }
            }
            models.push(hatch);
        }
        let view = ViewSpec {
            block,
            bg: self.view_state.paper_bg_color,
            anno_override: None,
            annotation_scale: annotation_scale_handle,
            all_visible,
            frozen,
            style_viewport: viewport,
        };
        models.extend(self.instanced_hatch_models_for_document(
            &self.session.document,
            &view,
            super::entity::FillWalk { plot_only: true, ..Default::default() },
        ));
        models
    }

    /// Plot-only wipeout masks for a specific block. Nested instances follow
    /// the same scene graph as the on-screen model path.
    pub(super) fn plot_wipeouts_for_block(
        &self,
        block: Handle,
        frozen: Option<&rustc_hash::FxHashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
    ) -> Vec<HatchModel> {
        let view = ViewSpec {
            block,
            bg: self.view_state.paper_bg_color,
            anno_override: None,
            annotation_scale: annotation_scale_handle,
            all_visible,
            frozen,
            style_viewport: None,
        };
        self.wipeout_models_for_block_graph(&view, true)
    }

    /// The layers frozen in the current layout's sheet viewport (the paper
    /// itself, id 1): the sheet hides its own objects on them, in that layout
    /// only. What a viewport onto the model shows follows that viewport's own
    /// list. `None` in Model, or when the sheet freezes no layer.
    pub(super) fn sheet_frozen_layers(&self) -> Option<HashSet<Handle>> {
        if self.session.current_layout == "Model" {
            return None;
        }
        match self
            .session
            .document
            .get_entity(self.current_layout_sheet_viewport_handle())
        {
            Some(EntityType::Viewport(sheet)) if !sheet.frozen_layers.is_empty() => {
                Some(sheet.frozen_layers.iter().copied().collect())
            }
            _ => None,
        }
    }

    /// Paper-layout wipeout fills (paper hit-testing / export). Same rationale as
    /// `paper_canvas_hatches` — only include wipeouts owned by the
    /// active paper layout block, so model wipeouts (drawn through their
    /// content viewport's GPU pipeline) don't get a second mis-projected
    /// copy on the paper sheet.
    pub fn paper_canvas_wipeouts(&self) -> Arc<Vec<HatchModel>> {
        let layout_block = self.current_layout_block_handle();
        let frozen = self.sheet_frozen_layers();
        let scale = self.session.paper_annotation_scale_handle();
        let view = self
            .view_spec(layout_block, None, scale, frozen.as_ref(), None)
            .with_bg(self.view_state.paper_bg_color);
        Arc::new(self.wipeout_models_for_block_graph(&view, false))
    }

    pub fn paper_plot_wipeouts(&self) -> Arc<Vec<HatchModel>> {
        let layout_block = self.current_layout_block_handle();
        let frozen = self.sheet_frozen_layers();
        Arc::new(self.plot_wipeouts_for_block(
            layout_block,
            frozen.as_ref(),
            self.session.paper_annotation_scale_handle(),
            self.annotation_all_visible(),
        ))
    }

    /// Build a Camera oriented and scaled to match a paper-space Viewport entity.
    /// Used by `active_viewports` to render model-space content through each
    /// content viewport's own view direction and scale.
    pub fn camera_for_viewport(&self, vp_handle: Handle) -> Option<view::camera::Camera> {
        let mut camera = self.viewport_view_camera(vp_handle)?;
        // The view decides where the camera looks; its depth range must still
        // hold the whole model. Sized from the view height alone (64 times
        // it, around the target), a viewport whose target sits far above or
        // below the geometry lost it: a top view with its target 808 above
        // the drawing and a view height under 12.6 showed nothing, although
        // a view straight down sees the drawing wherever the target is.
        if let Some((min, max)) = self.model_space_extents() {
            camera.fit_depth_to_bounds_f64(min, max);
        }
        // DVIEW Clip: the planes sit at their distance from the target,
        // positive toward the eye. A front plane "at eye" clips at the eye.
        if let Some(EntityType::Viewport(vp)) = self.session.document.get_entity(vp_handle) {
            let distance = camera.distance;
            let front = vp.status.front_clipping.then_some(if vp.status.front_clip_not_at_eye {
                distance - vp.front_clip_z as f32
            } else {
                0.0
            });
            let back = vp
                .status
                .back_clipping
                .then_some(distance - vp.back_clip_z as f32);
            camera.clip_depth = (front, back);
        }
        Some(camera)
    }

    /// Compute the visible crop separately for each content viewport. The
    /// sheet camera supplies physical pixel density, even inside a viewport.
    pub(super) fn sheet_raster_views(&self) -> Vec<SheetRasterView> {
        let mut views = Vec::new();
        let Some(sheet_per_pixel) = self.layout_world_per_pixel() else {
            return views;
        };
        let in_sight = self.layout_plan_view_rect();
        for &handle in self.layout_content_viewports().iter() {
            let Some(EntityType::Viewport(vp)) = self.session.document.get_entity(handle) else {
                continue;
            };
            if !vp.is_on()
                || vp.width <= 0.0
                || vp.height <= 0.0
                || (self.entity_temporarily_hidden(handle)
                    && !self.previews.preview_hidden.contains(&handle))
            {
                continue;
            }
            // The viewport on the sheet, and the part of it in sight.
            let frame = [
                vp.center.x - vp.width * 0.5,
                vp.center.y - vp.height * 0.5,
                vp.center.x + vp.width * 0.5,
                vp.center.y + vp.height * 0.5,
            ];
            let part = match in_sight {
                Some(view) => [
                    frame[0].max(view[0]),
                    frame[1].max(view[1]),
                    frame[2].min(view[2]),
                    frame[3].min(view[3]),
                ],
                None => frame,
            };
            if part[0] >= part[2] || part[1] >= part[3] {
                continue;
            }
            let Some(camera) = self.viewport_view_camera(handle) else {
                continue;
            };
            if !matches!(camera.projection, view::camera::Projection::Orthographic) {
                continue;
            }
            let model_per_sheet = 2.0 * f64::from(camera.ortho_size()) / vp.height;
            if !(model_per_sheet.is_finite() && model_per_sheet > 0.0) {
                continue;
            }
            let world_per_pixel = (f64::from(sheet_per_pixel) * model_per_sheet) as f32;
            if !world_per_pixel.is_finite() || world_per_pixel <= 0.0 {
                continue;
            }
            // Crop in the viewport's axes first. Cropping its world bounding
            // box instead would miss visible pixels in a twisted viewport.
            let bounds = Self::plan_rect_of(&camera, vp.width / vp.height).map(|full| {
                if part == frame {
                    return full;
                }
                let right = (camera.rotation * glam::Vec3::X).as_dvec3() * model_per_sheet;
                let up = (camera.rotation * glam::Vec3::Y).as_dvec3() * model_per_sheet;
                let center = camera.target
                    + right * ((part[0] + part[2]) * 0.5 - vp.center.x)
                    + up * ((part[1] + part[3]) * 0.5 - vp.center.y);
                let half = right.abs() * ((part[2] - part[0]) * 0.5)
                    + up.abs() * ((part[3] - part[1]) * 0.5);
                [
                    center.x - half.x,
                    center.y - half.y,
                    center.x + half.x,
                    center.y + half.y,
                ]
            });
            views.push(SheetRasterView {
                handle,
                world_per_pixel,
                bounds,
            });
        }
        views
    }

    /// How the model is seen through the viewports of the sheet in view: the
    /// scale of the one that shows it largest (model units per pixel) and
    /// the plan rectangle of the model that those in sight show, each for
    /// the part of it that is in sight. No rectangle when one of them does
    /// not look straight down; `None` when none is in sight.
    ///
    /// A raster has one part drawn again at the scale of the view, of
    /// `REGION_SIDE` pixels at most. When what the viewports show together
    /// is longer than that at the scale of the one that shows the model
    /// largest, say a whole plan beside a detail of it, the rectangle is that
    /// one's alone: the detail is drawn at its scale, and the plan is left
    /// to the whole raster.
    pub(super) fn sheet_model_view(&self) -> Option<(f32, Option<[f64; 4]>)> {
        let views = self.sheet_raster_views();
        let finest = views
            .iter()
            .min_by(|a, b| a.world_per_pixel.total_cmp(&b.world_per_pixel))?;
        let mut together = finest.bounds;
        for view in &views {
            together = together.zip(view.bounds).map(|(a, b)| {
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ]
            });
        }
        let too_long = together.is_some_and(|all| {
            (all[2] - all[0]).max(all[3] - all[1]) / f64::from(finest.world_per_pixel)
                > crate::scene::model::pdf_raster::REGION_SIDE
        });
        Some((
            finest.world_per_pixel,
            if too_long { finest.bounds } else { together },
        ))
    }

    /// The camera a floating viewport's view (or its auto-fit) aims, before
    /// its depth range is sized to the model.
    fn viewport_view_camera(&self, vp_handle: Handle) -> Option<view::camera::Camera> {
        let vp = match self.session.document.get_entity(vp_handle) {
            Some(EntityType::Viewport(vp)) => vp,
            _ => return None,
        };
        let view = self.viewport_view(vp_handle)?;
        Self::camera_from_view_mode(
            vp.view_direction,
            view.target,
            view.center,
            view.height,
            vp.twist_angle,
            vp.status.perspective,
            vp.lens_length,
        )
    }

    /// The target, view centre and height a floating viewport's camera is
    /// made from: its saved view, or the auto-fit's. Kept apart from the
    /// camera, which holds its height in f32, for what measures through the
    /// viewport ([`Scene::viewport_frame`]).
    pub(super) fn viewport_view(&self, vp_handle: Handle) -> Option<ViewportView> {
        let vp = match self.session.document.get_entity(vp_handle) {
            Some(EntityType::Viewport(vp)) => vp,
            _ => return None,
        };

        // Floating-viewport–specific step: decide saved-view vs auto-fit, then
        // hand the effective view to the shared `camera_from_view` decoder so
        // twist / view_center / distance behave identically to a model VPORT.
        //
        // UTM / coordinate-shifted drawings often arrive with
        // `view_target = (0, 0, 0)` and a stale `view_center` from before the
        // file was geo-referenced; the saved view points at empty WCS while the
        // actual model sits ~`world_offset` away. Decode the saved view first
        // and keep it only if its target actually frames the model cluster.
        //
        // The overlap test runs on the *decoded* target (wire-space, so the
        // cluster is `±cluster_half` about the origin), NOT a raw
        // `view_target + view_center` sum: under a view twist `view_center` is a
        // DCS offset, so the raw sum lands far from the real WCS centre and
        // would wrongly trip the auto-fit — replacing the saved view_height with
        // the whole-cluster fit and rendering the content at the wrong zoom.
        let saved_h = vp.view_height.abs();
        let aspect_d = (vp.width / vp.height.max(1.0)).max(1e-9);
        let cluster_half = self.display_settings.local_extent_max.max(1.0) as f64;
        // Full model-space bounds. The overlap test below accepts the saved view
        // when its frame touches ANY drawn geometry — not just the dense median
        // cluster (`local_center ± cluster_half`). A drawing with a second,
        // sparser cluster (e.g. model-documentation view geometry sitting apart
        // from a big symbol library) has viewports legitimately aimed at that
        // second cluster; testing only the dense one wrongly auto-fits them onto
        // the library. Fall back to the cluster box when no extents are known.
        let full_bounds = self
            .model_space_extents()
            .map(|(mn, mx)| (mn.x, mn.y, mx.x, mx.y));
        // Absolute drawing centre. Geometry now reaches the scene at absolute
        // (UTM) coordinates — the old code centred the overlap test and the
        // auto-fit on the origin, which was right only while world_offset
        // re-centred the model there. Without it a UTM drawing sits ~5.7e6 away,
        // so a stale `(0,0,0)` saved view failed the overlap test AND the
        // auto-fit aimed at empty origin → blank viewports.
        // Frame the overlap test / auto-fit on the robust cluster centre (median
        // of entity centroids), NOT the raw extents centre: a drawing with a
        // far second cluster (e.g. a small-coordinate legend beside a UTM survey)
        // has an extents centre in the empty gap, which would reject a valid
        // saved view and then auto-fit onto blank space. Fall back to the extents
        // centre only when no cluster centre was computed.
        let (cx, cy) = if self.display_settings.local_center != [0.0, 0.0] {
            (self.display_settings.local_center[0], self.display_settings.local_center[1])
        } else {
            self.model_space_extents()
                .map(|(mn, mx)| ((mn.x + mx.x) * 0.5, (mn.y + mx.y) * 0.5))
                .unwrap_or((0.0, 0.0))
        };

        // A non-zero `view_target` is a deliberately-aimed saved view (a model
        // documentation drawing view, a detail/section viewport, any viewport
        // panned onto a specific WCS point). It is authoritative — use it as-is.
        // The overlap test / auto-fit below only rescues the STALE default,
        // where `view_target == (0,0,0)` points at empty WCS while the model
        // sits at UTM. Guarding on the target avoids the tight median cluster
        // (which collapses onto the densest sub-cluster) wrongly rejecting a
        // valid view that frames a smaller, off-centre sub-cluster.
        let target_set = vp.view_target.x.abs() > 1e-6 || vp.view_target.y.abs() > 1e-6;
        // A fully-uninitialised view (target AND centre both zero) is a stale
        // placeholder viewport — frame its saved view (the origin) and leave it
        // empty rather than auto-fitting the whole model into it. The auto-fit
        // rescue is meant only for a stale target=(0,0,0) paired with a NON-zero
        // (pre-georeference) view_centre that points at empty WCS while the model
        // sits far away — that case still falls through to the overlap test.
        let center_set = vp.view_center.x.abs() > 1e-6 || vp.view_center.y.abs() > 1e-6;

        let saved = ViewportView {
            target: vp.view_target,
            center: document::types::Vector2 {
                x: vp.view_center.x,
                y: vp.view_center.y,
            },
            height: saved_h,
        };
        if let Some(cam) = Self::camera_from_view_mode(
            vp.view_direction,
            saved.target,
            saved.center,
            saved.height,
            vp.twist_angle,
            vp.status.perspective,
            vp.lens_length,
        ) {
            if target_set || !center_set {
                return Some(saved);
            }
            let half_h = saved_h * 0.5;
            let half_w = half_h * aspect_d;
            let (tx, ty) = (cam.target.x, cam.target.y);
            // The frame's own model-space box: a twisted view turns it, so
            // its plan extent along X/Y mixes width and height (a sheet
            // viewport twisted 129.5° showed a 2:1 frame whose upright box
            // missed the model it framed, and fell back to the auto-fit). A
            // view that is not straight down reaches without bound along its
            // own direction.
            let (right, up, dir) = (
                (cam.rotation * glam::Vec3::X).as_dvec3(),
                (cam.rotation * glam::Vec3::Y).as_dvec3(),
                (cam.rotation * glam::Vec3::Z).as_dvec3(),
            );
            let reach = |r: f64, u: f64, d: f64| {
                if d.abs() > 1e-6 {
                    f64::INFINITY
                } else {
                    r.abs() * half_w + u.abs() * half_h
                }
            };
            let (half_w, half_h) = (reach(right.x, up.x, dir.x), reach(right.y, up.y, dir.y));
            // Prefer the true model bounds; fall back to the median cluster box.
            let (bx0, by0, bx1, by1) = full_bounds.unwrap_or((
                cx - cluster_half,
                cy - cluster_half,
                cx + cluster_half,
                cy + cluster_half,
            ));
            let overlaps = tx + half_w >= bx0
                && tx - half_w <= bx1
                && ty + half_h >= by0
                && ty - half_h <= by1;
            if overlaps {
                return Some(saved);
            }
        }

        // Auto-fit: aim at the content cluster centre, drop the stale view_center.
        let fit_h = cluster_half * 2.0 * 1.05;
        let tgt = document::types::Vector3 {
            x: cx,
            y: cy,
            z: vp.view_target.z,
        };
        // A view no camera can be made from has none (`camera_from_view_mode`).
        (fit_h.abs() >= 1e-9).then_some(ViewportView {
            target: tgt,
            center: document::types::Vector2::ZERO,
            height: fit_h,
        })
    }

    /// Collect model-space WireModels visible through `vp_handle`, respecting
    /// global layer visibility, the viewport's per-viewport layer freeze list,
    /// and the per-viewport frustum + LOD cull derived from
    /// `screen_height_px` (the on-paper pixel height of this viewport).
    fn model_wires_for_viewport(
        &self,
        vp_handle: Handle,
        _screen_height_px: f32,
    ) -> WireSet {
        use rustc_hash::FxHashSet as HSet;

        // The viewport's live zoom is camera magnification, not CANNOSCALE:
        // tying annotation geometry to view_height rebuilt the entire model on
        // every wheel tick whenever the drawing contained one annotative object.
        // Explicit viewport annotation-scale changes still rebuild the resident
        // set; PSLTSCALE is a viewport GPU uniform, except for complex linetypes,
        // which rebuild once when the zoom settles.
        //
        // The resident set is built without the viewport's frozen layers and
        // they are left out of it afterwards: a set per frozen-layer list was
        // tessellated in full, past the per-entity memo, for every viewport of
        // a sheet set, seconds each time a layout was opened (#3260).
        let frozen: HSet<Handle> = self.viewport_hidden_handles(vp_handle);

        let scale_handle = self.viewport_scale_handle(vp_handle);
        let complex_lt = self.viewport_complex_lt(vp_handle, false);
        self.tessellation.viewport_complex_lt.set(complex_lt);
        let spec = self.view_spec(
            self.model_space_block_handle(),
            Some(self.viewport_annotation_multiplier(vp_handle)),
            scale_handle,
            None,
            Some(vp_handle),
        );
        let WireSet { wires, points } = self.resident_wires_for(&spec);
        self.tessellation.viewport_complex_lt.set(None);
        let gen = self.tessellation.last_model_wire_gen.get();
        self.make_walks_ahead(vp_handle, &spec, complex_lt, &wires);
        let sig = Self::frozen_layers_sig(&frozen);
        let patch = (!frozen.is_empty())
            .then(|| self.derive_frozen_wire_patch(gen, sig, &frozen))
            .flatten();
        let shown =
            self.without_viewport_frozen_members(vp_handle, Arc::clone(&wires), &frozen, gen, patch);
        if !Arc::ptr_eq(&shown, &wires) {
            // Content ids key the GPU buffers, the splits and the patches,
            // and viewports with equal ids share one arena: a viewport that
            // leaves layers out must not be taken for one that shows them.
            self.tessellation.last_model_wire_gen.set(frozen_content_id(gen, sig));
        }
        WireSet::new(shown, self.without_viewport_frozen_points(points, &frozen, sig))
    }

    /// `points` without the ones the viewport hides, by handle or with the
    /// layer they are on. The same tables are asked for on every frame, and
    /// viewports that hide the same share the answer.
    fn without_viewport_frozen_points(
        &self,
        points: Arc<PointTable>,
        frozen: &rustc_hash::FxHashSet<Handle>,
        signature: u64,
    ) -> Arc<PointTable> {
        if frozen.is_empty() || points.is_empty() {
            return points;
        }
        self.derived_points(points, ("frozen", signature), |points| {
            let layers = &self.session.document.layers;
            let on_frozen: Vec<bool> = points
                .styles()
                .iter()
                .map(|style| {
                    layers.get(style.layer()).is_some_and(|layer| frozen.contains(&layer.handle))
                })
                .collect();
            points.without(|row| on_frozen[row.style as usize] || frozen.contains(&row.handle))
        })
    }

    /// The table `change` makes of `points`, kept under `name`: the same ones
    /// are asked for on every frame, and views that ask for the same share it.
    pub(super) fn derived_points(
        &self,
        points: Arc<PointTable>,
        name: impl std::hash::Hash,
        change: impl FnOnce(&PointTable) -> PointTable,
    ) -> Arc<PointTable> {
        use std::hash::Hasher;
        let mut hasher = rustc_hash::FxHasher::default();
        name.hash(&mut hasher);
        let key = (points.content_gen(), hasher.finish());
        let mut cache = self.caches.derived_points.borrow_mut();
        if let Some(at) = cache.iter().position(|(known, _)| *known == key) {
            let entry = cache.remove(at);
            let shown = entry.1.clone();
            cache.push(entry);
            return shown.unwrap_or(points);
        }
        let made = change(&points);
        let shown = (made.content_gen() != points.content_gen()).then(|| Arc::new(made));
        // What one frame asks for, frozen and recoloured, before and after an
        // edit.
        let kept = 4 * self.frame_wire_set_count() + 4;
        while cache.len() >= kept {
            cache.remove(0);
        }
        cache.push((key, shown.clone()));
        shown.unwrap_or(points)
    }

    /// The edit that led the viewport's source set to `gen`, made fit for its
    /// set with `frozen` left out: a hidden object's run is empty and block
    /// members on a frozen layer are dropped from the others. Without it a
    /// viewport freezing a layer rebuilt its whole GPU arena on every edit.
    fn derive_frozen_wire_patch(
        &self,
        gen: u64,
        sig: u64,
        frozen: &rustc_hash::FxHashSet<Handle>,
    ) -> Option<(u64, Arc<WireGpuPatch>)> {
        let derived = frozen_content_id(gen, sig);
        if let Some((base, patch)) = self.tessellation.frozen_wire_gpu_patch.borrow().get(&derived) {
            return Some((*base, Arc::clone(patch)));
        }
        let (base, patch) = self.peek_model_wire_patch(gen)?;
        let document = &self.session.document;
        let layer_frozen = |layer: &str| {
            !crate::scene::view::render::is_effective_layer_zero(layer)
                && document
                    .layers
                    .get(layer)
                    .is_some_and(|record| frozen.contains(&record.handle))
        };
        let runs = patch
            .runs
            .iter()
            .map(|(&handle, run)| {
                let hidden = document.get_entity(handle).is_some_and(|entity| {
                    frozen.contains(&handle) || layer_frozen(&entity.common().layer)
                });
                let run = if hidden {
                    Arc::new(Vec::new())
                } else {
                    match crate::scene::model::instance_model::without_layers(run, layer_frozen) {
                        Some(kept) => Arc::new(kept),
                        None => Arc::clone(run),
                    }
                };
                (handle, run)
            })
            .collect();
        let derived_patch = WireGpuPatch {
            preserve_hidden: patch.preserve_hidden,
            changes: Arc::clone(&patch.changes),
            runs: Arc::new(runs),
            index_edits: Arc::new(Vec::new()),
            new_handles_are_suffix: patch.new_handles_are_suffix,
            face_pass_changed: patch.face_pass_changed,
            text_pass_changed: patch.text_pass_changed,
            rebuild_handle_index: true,
        };
        let derived_patch = Arc::new(derived_patch);
        let mut pending = self.tessellation.frozen_wire_gpu_patch.borrow_mut();
        pending.insert(derived, (frozen_content_id(base, sig), Arc::clone(&derived_patch)));
        // Content ids only grow: keep the newest few.
        const KEPT: usize = 16;
        while pending.len() > KEPT {
            let Some(&stalest) = pending.keys().min() else {
                break;
            };
            pending.remove(&stalest);
        }
        // The caller patches against the source's base, not the derived one.
        Some((base, derived_patch))
    }

    /// `wires` without what the viewport hides: the objects it hides by
    /// handle or on a layer it freezes, and the block lines on such a layer.
    ///
    /// A block reference is drawn from definitions shared by every viewport,
    /// so the lines its members draw on a frozen layer come along with it.
    /// Each such line knows the layer it shows on (`effective_layer`) and the
    /// layers of the references and dimensions inside the block it is drawn
    /// through (`container_layers`): a layer frozen here hides it if it is
    /// any of them. A copy of a block drawn as a stub is expanded only when
    /// its definition holds one.
    pub(super) fn without_viewport_frozen_members(
        &self,
        viewport: Handle,
        wires: Arc<Vec<WireModel>>,
        frozen: &rustc_hash::FxHashSet<Handle>,
        source_gen: u64,
        patch: Option<(u64, Arc<WireGpuPatch>)>,
    ) -> Arc<Vec<WireModel>> {
        if frozen.is_empty() {
            self.caches.viewport_frozen_member_cache.borrow_mut().remove(&viewport);
            return wires;
        }
        let signature = Self::frozen_layers_sig(frozen);
        let source = Arc::downgrade(&wires);
        {
            let mut cache = self.caches.viewport_frozen_member_cache.borrow_mut();
            let matches = |entry: &ViewportFrozenWires| {
                entry.signature == signature && entry.source.ptr_eq(&source)
            };
            if let Some(cached) = cache.get(&viewport).filter(|entry| matches(entry)) {
                return cached.shown.clone().unwrap_or(wires);
            }
            if let Some(shared) = cache.values().find(|entry| matches(entry)).cloned() {
                let shown = shared.shown.clone().unwrap_or(wires);
                cache.insert(viewport, shared);
                return shown;
            }
            // These layers hid nothing of the content the patch starts from,
            // and hide nothing of what it changes.
            if patch.as_ref().is_some_and(|(base, patch)| {
                self.caches.frozen_hides_nothing.borrow().contains(&(*base, signature))
                    && self.patch_hides_nothing(source_gen, patch)
            }) {
                self.note_hides_nothing(source_gen, signature);
                cache.retain(|_, entry| entry.source.strong_count() > 0);
                cache.insert(viewport, ViewportFrozenWires {
                    signature,
                    source,
                    shown: None,
                    source_gen,
                    layout: None,
                });
                return wires;
            }
            // The source moved on by an edit this viewport's set can follow:
            // patch the changed objects' runs into it instead of copying the
            // whole model again (100 ms per edit on a 100k-object sheet).
            if let Some(patched) = Self::patch_frozen_wires(&mut cache, viewport, signature, patch.as_ref()) {
                if let Some(entry) = cache.get_mut(&viewport) {
                    entry.source = source.clone();
                    entry.source_gen = source_gen;
                }
                return patched;
            }
        }
        // Each layer is looked up once: `layers.get` normalises the name into
        // a new string, and doing that twice per wire made this filter cost
        // 200 ms on every edit of a sheet with a frozen layer.
        let document = &self.session.document;
        let layer_cache: std::cell::RefCell<std::collections::HashMap<&str, bool>> =
            std::cell::RefCell::new(std::collections::HashMap::new());
        let layer_frozen_by_record = |layer: &str| {
            document
                .layers
                .get(layer)
                .is_some_and(|record| frozen.contains(&record.handle))
        };
        let layer_frozen = |layer: &str| {
            if crate::scene::view::render::is_effective_layer_zero(layer) {
                return false;
            }
            if let Some(&known) = layer_cache.borrow().get(layer) {
                return known;
            }
            let known = layer_frozen_by_record(layer);
            // The key borrows the name from the document, which outlives
            // this call; a name not held there is answered uncached.
            if let Some(record) = document.layers.get(layer) {
                layer_cache.borrow_mut().insert(record.name.as_str(), known);
            }
            known
        };
        #[cfg(test)]
        self.caches.frozen_member_scans.set(self.caches.frozen_member_scans.get() + 1);
        let filter_started = crate::perf::enabled().then(iced::time::Instant::now);
        // An object's wires carry its handle as their name.
        let hidden: Vec<bool> = wires
            .iter()
            .map(|wire| {
                crate::scene::pipeline::wire_gpu::fast_parse_u64(&wire.name)
                    .and_then(|value| document.get_entity(Handle::new(value)))
                    .is_some_and(|entity| {
                        let common = entity.common();
                        frozen.contains(&common.handle) || layer_frozen_by_name(&layer_cache, document, frozen, &common.layer)
                    })
            })
            .collect();
        let flags_ms = crate::perf::elapsed_ms(filter_started);
        // `None`: nothing to leave out, the set is drawn as it is. The set
        // itself is not kept here: an edit patches it in place only while the
        // scene alone holds it (#358).
        let kept = crate::scene::model::instance_model::without_objects_and_layers(
            &wires,
            &hidden,
            layer_frozen,
        )
        .map(Arc::new);
        let copy_ms = crate::perf::elapsed_ms(filter_started);
        if filter_started.is_some() {
            crate::perf_record!(
                "[perf] viewport-frozen-filter {:.1}ms flags={flags_ms:.1} copy={copy_ms:.1} wires={} kept={}",
                crate::perf::elapsed_ms(filter_started),
                wires.len(),
                kept.as_ref().map_or(wires.len(), |kept| kept.len()),
            );
        }
        // Only a set the scene numbers and keeps can be the base of a patch.
        if kept.is_none() && self.is_resident_set(source_gen, &wires) {
            self.note_hides_nothing(source_gen, signature);
        }
        let mut cache = self.caches.viewport_frozen_member_cache.borrow_mut();
        // Keep other viewports' displayed results so their frame can finish.
        // Repeated freeze/thaw replaces this viewport's previous result.
        cache.retain(|_, entry| entry.source.strong_count() > 0);
        let layout = kept.as_deref().and_then(|kept| frozen_wires_layout(kept));
        if let (Some(kept), Some(layout)) = (kept.as_deref(), layout.as_ref()) {
            self.note_frozen_layers_patch(&cache, viewport, &wires, source_gen, signature, kept, layout);
        }
        cache.insert(viewport, ViewportFrozenWires {
            signature,
            source,
            shown: kept.clone(),
            source_gen,
            layout,
        });
        kept.unwrap_or(wires)
    }

    /// The layers of `signature` hide nothing of the content `gen`.
    fn note_hides_nothing(&self, gen: u64, signature: u64) {
        // Enough for the viewports of a sheet and the edits between two frames.
        const KEPT: usize = 64;
        let mut known = self.caches.frozen_hides_nothing.borrow_mut();
        if known.contains(&(gen, signature)) {
            return;
        }
        if known.len() == KEPT {
            known.pop_front();
        }
        known.push_back((gen, signature));
    }

    /// Whether `wires` is the resident set of the content `gen`.
    fn is_resident_set(&self, gen: u64, wires: &Arc<Vec<WireModel>>) -> bool {
        self.tessellation
            .resident_wire_sets
            .borrow()
            .values()
            .any(|set| set.gen == gen && Arc::ptr_eq(&set.wires, wires))
    }

    /// Whether `patch`, the edit that led to the source content `gen` as a
    /// viewport sees it, leaves nothing of that edit out.
    fn patch_hides_nothing(&self, gen: u64, patch: &WireGpuPatch) -> bool {
        self.peek_model_wire_patch(gen).is_some_and(|(_, whole)| {
            patch.runs.len() == whole.runs.len()
                && patch
                    .runs
                    .iter()
                    .all(|(handle, run)| whole.runs.get(handle).is_some_and(|all| Arc::ptr_eq(run, all)))
        })
    }

    /// A viewport that freezes other layers than before shows the same model
    /// with other objects left out: hand the GPU the objects whose runs
    /// differ, so it patches the buffers it holds instead of building them all
    /// again (~150 ms on a large sheet for each VPLAYER freeze).
    #[allow(clippy::too_many_arguments)]
    fn note_frozen_layers_patch(
        &self,
        cache: &HashMap<Handle, ViewportFrozenWires>,
        viewport: Handle,
        source: &Arc<Vec<WireModel>>,
        source_gen: u64,
        signature: u64,
        kept: &[WireModel],
        layout: &FrozenWiresLayout,
    ) {
        // More changed objects than this rebuild the buffers as before.
        const LIMIT: usize = 16_384;
        let sets = self.tessellation.resident_wire_sets.borrow();
        let (held, before, before_ranges) = match cache.get(&viewport) {
            Some(entry) if entry.source.ptr_eq(&Arc::downgrade(source)) && entry.signature != signature => {
                match (entry.shown.as_ref(), entry.layout.as_ref()) {
                    (Some(shown), Some(shown_layout)) => (
                        frozen_content_id(source_gen, entry.signature),
                        shown.as_slice(),
                        &shown_layout.ranges,
                    ),
                    _ => return,
                }
            }
            // Nothing frozen before: the viewport showed the source itself.
            None => match sets
                .values()
                .find(|set| Arc::ptr_eq(&set.wires, source))
                .and_then(|set| set.layout.as_ref())
            {
                Some(source_layout) => (source_gen, source.as_slice(), &source_layout.ranges),
                None => return,
            },
            _ => return,
        };
        let same_run = |a: &[WireModel], b: &[WireModel]| {
            a.len() == b.len()
                && a.iter().zip(b).all(|(a, b)| Arc::ptr_eq(&a.geom, &b.geom) && a.color == b.color)
        };
        let mut changes = Vec::new();
        let mut runs: HashMap<Handle, Arc<Vec<WireModel>>> = HashMap::default();
        let (mut face_pass_changed, mut text_pass_changed) = (false, false);
        // `false` once there are more changes than `LIMIT`.
        let mut note = |handle: Handle, kind: ChangeKind, old: &[WireModel], new: &[WireModel]| {
            face_pass_changed |= old.iter().chain(new).any(|wire| !wire.fill_tris.is_empty());
            text_pass_changed |= old.iter().chain(new).any(WireModel::has_block_text);
            changes.push((handle, kind));
            runs.insert(handle, Arc::new(new.to_vec()));
            changes.len() <= LIMIT
        };
        for (handle, &(start, len)) in before_ranges.iter() {
            let (start, len) = (start as usize, len as usize);
            let old = &before[start..start + len];
            match layout.ranges.get(&handle) {
                Some(&(new_start, new_len)) => {
                    let new = &kept[new_start as usize..new_start as usize + new_len as usize];
                    if !same_run(old, new) && !note(handle, ChangeKind::Modified, old, new) {
                        return;
                    }
                }
                None => {
                    if !note(handle, ChangeKind::Removed, old, &[]) {
                        return;
                    }
                }
            }
        }
        for (handle, &(start, len)) in layout.ranges.iter() {
            let (start, len) = (start as usize, len as usize);
            if !before_ranges.contains_key(&handle)
                && !note(handle, ChangeKind::Added, &[], &kept[start..start + len])
            {
                return;
            }
        }
        // The synthesized markers at the tail have no object to patch.
        if before.len() - before_ranges.values().map(|&(_, len)| len as usize).sum::<usize>()
            != kept.len() - layout.ranges.values().map(|&(_, len)| len as usize).sum::<usize>()
        {
            return;
        }
        drop(sets);
        let patch = WireGpuPatch {
            preserve_hidden: false,
            changes: Arc::new(changes),
            runs: Arc::new(runs),
            index_edits: Arc::new(Vec::new()),
            new_handles_are_suffix: false,
            face_pass_changed,
            text_pass_changed,
            rebuild_handle_index: true,
        };
        let mut pending = self.tessellation.frozen_wire_gpu_patch.borrow_mut();
        pending.insert(frozen_content_id(source_gen, signature), (held, Arc::new(patch)));
        const KEPT: usize = 16;
        while pending.len() > KEPT {
            let Some(&stalest) = pending.keys().min() else {
                break;
            };
            pending.remove(&stalest);
        }
    }

    /// `viewport`'s cached set brought forward by `patch` (the edit from the
    /// source content it was taken from, its runs already filtered for the
    /// viewport). `None` when it cannot be: another base, a set still held
    /// elsewhere, or too many vacated slots.
    fn patch_frozen_wires(
        cache: &mut HashMap<Handle, ViewportFrozenWires>,
        viewport: Handle,
        signature: u64,
        patch: Option<&(u64, Arc<WireGpuPatch>)>,
    ) -> Option<Arc<Vec<WireModel>>> {
        let (base, patch) = patch?;
        {
            let entry = cache.get(&viewport)?;
            if entry.signature != signature || entry.source_gen != *base || entry.layout.is_none() {
                return None;
            }
            // Viewports freezing the same layers share this set: let go of
            // theirs, so it can be patched; they take the result up again.
            let shared = entry.shown.clone()?;
            cache.retain(|&other, entry| {
                other == viewport
                    || !entry.shown.as_ref().is_some_and(|shown| Arc::ptr_eq(shown, &shared))
            });
        }
        let entry = cache.get_mut(&viewport)?;
        let shown = entry.shown.take()?;
        let mut wires = match Arc::try_unwrap(shown) {
            Ok(wires) => wires,
            Err(shown) => {
                entry.shown = Some(shown);
                return None;
            }
        };
        let mut layout = entry.layout.take()?;
        for (handle, _) in patch.changes.iter() {
            if let Some((start, len)) = layout.ranges.remove(handle) {
                let (start, len) = (start as usize, len as usize);
                for slot in &mut wires[start..start + len] {
                    *slot = crate::scene::resident_wires::blank_resident_wire();
                }
                layout.blanks += len;
            }
            if let Some(run) = patch.runs.get(handle).filter(|run| !run.is_empty()) {
                let at = layout.marker_start;
                let (Ok(at_u32), Ok(len_u32)) =
                    (u32::try_from(at), u32::try_from(run.len()))
                else {
                    return None;
                };
                wires.splice(at..at, run.iter().cloned());
                layout.marker_start += run.len();
                layout.ranges.insert(*handle, (at_u32, len_u32));
            }
        }
        if layout.blanks > wires.len() / 2 {
            // Compact through a full filter next time.
            return None;
        }
        let shown = Arc::new(wires);
        entry.shown = Some(Arc::clone(&shown));
        entry.layout = Some(layout);
        Some(shown)
    }

    /// PSLTSCALE's factor on linetypes in a viewport: 1 / viewport scale, which
    /// keeps a pattern at its length on the sheet. `None` when it doesn't apply.
    pub(super) fn viewport_psltscale_factor(&self, vp_handle: Handle) -> Option<f32> {
        if !self.session.document.header.paper_space_linetype_scaling {
            return None;
        }
        let Some(EntityType::Viewport(vp)) = self.session.document.get_entity(vp_handle) else {
            return None;
        };
        let scale = vp_effective_scale(vp.custom_scale, vp.view_height, vp.height);
        (scale.is_finite() && scale > 1e-9).then(|| (1.0 / scale) as f32)
    }

    /// The factor a viewport's complex linetypes are baked at: see
    /// [`Scene::viewport_complex_lt`].
    #[cfg(test)]
    pub(super) fn viewport_complex_lt_factor(
        &self,
        vp_handle: Handle,
        settle: bool,
    ) -> Option<f32> {
        self.viewport_complex_lt(vp_handle, settle).map(|lt| lt.factor)
    }

    /// How complex linetypes are walked in a tessellation pass: as the
    /// viewport's bake says, else at factor 1 for any other viewport content.
    pub(super) fn viewport_lt_for(
        &self,
        anno_scale_override: Option<f32>,
    ) -> Option<crate::scene::viewport_walk::ViewportLt> {
        self.tessellation.viewport_complex_lt
            .get()
            .or(anno_scale_override.map(|_| crate::scene::viewport_walk::ViewportLt::plain(1.0)))
    }

    /// Part of the resident memo's guard: what the memo holds is baked as
    /// this says.
    pub(super) fn viewport_complex_lt_guard(&self) -> u64 {
        self.tessellation.viewport_complex_lt
            .get()
            .map_or(0, |lt| lt.key().wrapping_add(1).rotate_left(31))
    }

    /// Resident model wires for a paper content viewport. Just the unified
    /// static-hold (`resident_wires_for`) keyed on the viewport's frozen set +
    /// explicit CANNOSCALE — no per-viewport height/view cache: the set is
    /// camera-independent, so paper zoom and MSPACE zoom reuse it as-is.
    pub fn model_wires_for_viewport_arc(
        &self,
        vp_handle: Handle,
        screen_height_px: f32,
    ) -> WireSet {
        self.model_wires_for_viewport(vp_handle, screen_height_px)
    }
}

/// The draw order a layout's sheet splits at (see
/// [`Scene::paper_sheet_split`]).
pub(super) struct SheetSplit {
    depths: Arc<crate::scene::slot_table::DrawDepthMap>,
    first: [f32; 2],
    /// The content viewports, whose frames stay under.
    viewports: HashSet<u64>,
    /// Changes whenever the split can: the edit epoch, the order, the
    /// threshold.
    pub(super) key: u64,
}

impl SheetSplit {
    /// `true` for an entity drawn after the first content viewport, other
    /// than a content viewport's own frame.
    pub(super) fn is_over(&self, handle: u64) -> bool {
        !self.viewports.contains(&handle)
            && self
                .depths
                .get(&handle)
                .is_some_and(|d| (d[0], d[1]) > (self.first[0], self.first[1]))
    }

    /// [`Self::is_over`] for a wire, named by its entity's handle (synthetic
    /// wires stay under).
    pub(super) fn is_over_name(&self, name: &str) -> bool {
        name.parse::<u64>().is_ok_and(|h| self.is_over(h))
    }
}

/// One model list split under / over, kept while its source and the split
/// stay the same.
pub(super) struct SplitList<T> {
    key: Option<(usize, u64)>,
    /// Held so the source's address is not reused while it is the key.
    source: Option<Arc<Vec<T>>>,
    under: Arc<Vec<T>>,
    over: Arc<Vec<T>>,
}

impl<T> Default for SplitList<T> {
    fn default() -> Self {
        Self { key: None, source: None, under: Arc::new(Vec::new()), over: Arc::new(Vec::new()) }
    }
}

impl<T: Clone> SplitList<T> {
    pub(super) fn part(&mut self, source: &Arc<Vec<T>>, key: u64, over: bool, is_over: impl Fn(&T) -> bool) -> Arc<Vec<T>> {
        let id = (Arc::as_ptr(source) as usize, key);
        if self.key != Some(id) {
            let (o, u): (Vec<T>, Vec<T>) = source.iter().cloned().partition(|m| is_over(m));
            self.over = Arc::new(o);
            self.under = Arc::new(u);
            self.key = Some(id);
            self.source = Some(Arc::clone(source));
        }
        Arc::clone(if over { &self.over } else { &self.under })
    }
}

#[derive(Default)]
pub struct SheetSplitCache {
    /// Whether anything of the sheet is over, by split and sources.
    any_over: Option<(u64, bool)>,
    /// The frame being built has the pass over the viewports.
    frame_split: bool,
    pub(super) wires: SplitList<WireModel>,
    pub(super) hatches: SplitList<HatchModel>,
    pub(super) wipeouts: SplitList<HatchModel>,
    pub(super) images: SplitList<ImageModel>,
}

/// Whether `layer` is one of `frozen`'s layers, remembered per layer name in
/// `cache` (the name as the layer table holds it).
fn layer_frozen_by_name<'a>(
    cache: &std::cell::RefCell<std::collections::HashMap<&'a str, bool>>,
    document: &'a Document,
    frozen: &rustc_hash::FxHashSet<Handle>,
    layer: &str,
) -> bool {
    if let Some(&known) = cache.borrow().get(layer) {
        return known;
    }
    let Some(record) = document.layers.get(layer) else {
        return false;
    };
    let known = frozen.contains(&record.handle);
    cache.borrow_mut().insert(record.name.as_str(), known);
    known
}

/// The content id of a viewport set that leaves out the layers whose
/// signature is `sig`, from the id of the set it is taken from.
fn frozen_content_id(gen: u64, sig: u64) -> u64 {
    gen ^ sig.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(17) ^ (1 << 62)
}

/// Where each object's run sits in a viewport's filtered set, and where its
/// trailing synthesized markers (wires naming no object) start.
fn frozen_wires_layout(wires: &[WireModel]) -> Option<FrozenWiresLayout> {
    let mut layout = FrozenWiresLayout {
        marker_start: wires.len(),
        ..FrozenWiresLayout::default()
    };
    let mut index = 0;
    while index < wires.len() {
        let Some(value) = crate::scene::pipeline::wire_gpu::fast_parse_u64(&wires[index].name) else {
            // Markers stay at the tail; a nameless wire before an object
            // (a vacated slot) belongs to no run.
            if wires[index..]
                .iter()
                .all(|wire| crate::scene::pipeline::wire_gpu::fast_parse_u64(&wire.name).is_none())
            {
                layout.marker_start = index;
                break;
            }
            index += 1;
            continue;
        };
        let start = index;
        while index < wires.len()
            && crate::scene::pipeline::wire_gpu::fast_parse_u64(&wires[index].name) == Some(value)
        {
            index += 1;
        }
        // An object whose wires are not side by side cannot be patched by
        // its run: leave the set to the full filter.
        if layout
            .ranges
            .insert(
                Handle::new(value),
                (u32::try_from(start).ok()?, u32::try_from(index - start).ok()?),
            )
            .is_some()
        {
            return None;
        }
    }
    Some(layout)
}

/// The view a floating viewport's camera is made from ([`Scene::viewport_view`]).
#[derive(Clone, Copy, Debug)]
pub(super) struct ViewportView {
    /// WCS point the view looks at.
    pub target: document::types::Vector3,
    /// Offset of the view's centre from `target`, in the view plane.
    pub center: document::types::Vector2,
    /// Model units shown across the viewport's height.
    pub height: f64,
}
