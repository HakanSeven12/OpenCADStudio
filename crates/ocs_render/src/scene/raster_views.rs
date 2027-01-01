//! The view rectangles and pixel scales the underlays and reduced surfaces are
//! drawn for.

use super::*;

impl Scene {
    /// Called by the render pipeline once per frame so camera fit operations
    /// know the active widget's aspect ratio.
    pub fn set_render_aspect(&self, aspect: f32) {
        if aspect.is_finite() && aspect > 0.0 {
            self.view_state.last_render_aspect.set(aspect);
        }
    }

    /// Draws again the surfaces drawn with less detail whose contours the
    /// model view's new scale changes (see `civil::less_detail_step`).
    pub fn refresh_reduced_surfaces(&mut self) {
        // The scale a frame drew at: a camera change is seen before the
        // frame that measures the view's new scale.
        let Some(wpp) = self.world_per_pixel() else { return };
        if self.raster_refresh.surface_view_scale == Some(wpp.to_bits()) {
            return;
        }
        self.raster_refresh.surface_view_scale = Some(wpp.to_bits());
        let wpp = f64::from(wpp);
        crate::entities::civil::set_view_scale(wpp);
        let steps = &mut self.raster_refresh.surface_steps;
        let changed: Vec<(Handle, ChangeKind)> = crate::entities::civil::reduced_surfaces(&self.session.document)
            .into_iter()
            .filter_map(|(handle, data)| {
                let step = crate::entities::civil::less_detail_step(data, wpp).to_bits();
                // A surface not seen yet was drawn at the scale of whatever
                // view came before: draw it again.
                (steps.insert(handle, step) != Some(step)).then_some((handle, ChangeKind::Modified))
            })
            .collect();
        if !changed.is_empty() {
            self.bump_entities_restyled(&changed);
        }
    }

    /// Rasterise the underlays again when the view's scale has moved to
    /// another quarter-octave step and stayed there briefly (not on every
    /// frame of a zoom), and likewise the OLE pictures of the current layout
    /// and the underlays on its sheet.
    pub fn refresh_underlay_resolution(&mut self, now: iced::time::Instant) {
        let generation = self.epochs.camera_generation;
        // The model view of a sheet takes the model's bounds: asked only
        // when some underlay will be drawn again for it.
        #[cfg(not(target_arch = "wasm32"))]
        self.refresh_viewport_rasters(now);
        let model_rasters = self.has_underlays() || self.shared_model_images();
        if let Some((wpp, view)) = model_rasters.then(|| self.model_view_scale()).flatten() {
            let layout = self.session.current_layout.clone();
            if self
                .raster_refresh.underlay_scale
                .settle(wpp, view, &layout, generation, now)
            {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    // With a sheet in view, the pages of the model alone: one
                    // on a sheet follows that sheet's view (below).
                    let mut sheets = HashSet::default();
                    if layout != "Model" {
                        sheets = self.session.layout_block_handles();
                        sheets.remove(&self.model_space_block_handle());
                    }
                    let model = self.model_space_block_handle();
                    self.queue_reseed(|e| {
                        matches!(e, EntityType::Underlay(u)
                            if !sheets.contains(&u.common.owner_handle))
                            || matches!(e, EntityType::RasterImage(img)
                                if layout == "Model" && (img.common.owner_handle.is_null()
                                    || img.common.owner_handle == model))
                    });
                }
                #[cfg(target_arch = "wasm32")]
                self.reseed_underlays();
            }
        }
        if let Some(wpp) = self.layout_world_per_pixel() {
            let view = self.layout_plan_view_rect();
            let layout = self.session.current_layout.clone();
            let sheet_rasters = self.sheet_may_hold_rasters();
            if self.raster_refresh.ole_scale.settle(wpp, view, &layout, generation, now)
                && (self.has_ole_frames() || sheet_rasters)
            {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let sheet = self.current_layout_block_handle();
                    self.queue_reseed(|e| match e {
                        EntityType::Ole2Frame(_) => true,
                        EntityType::Underlay(u) => sheet_rasters && u.common.owner_handle == sheet,
                        EntityType::RasterImage(img) => {
                            sheet_rasters && img.common.owner_handle == sheet
                        }
                        _ => false,
                    });
                }
                #[cfg(target_arch = "wasm32")]
                {
                    if self.has_ole_frames() {
                        self.reseed_ole_frames();
                    }
                    if sheet_rasters {
                        self.reseed_underlays();
                    }
                }
            }
        }
    }

    /// The view has moved to another scale step than the underlay or OLE
    /// rasters were made for, or out of their sharp region (frames are
    /// requested until they are made again).
    pub fn underlay_resolution_stale(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if self.viewport_rasters_stale() {
            return true;
        }
        let underlays = (self.has_underlays() || self.shared_model_images())
            && self.model_view_scale().is_some_and(|(wpp, view)| {
                self.raster_refresh.underlay_scale.stale(wpp, view, &self.session.current_layout)
            });
        underlays
            || ((self.has_ole_frames() || self.sheet_may_hold_rasters())
                && self.layout_world_per_pixel().is_some_and(|wpp| {
                    self.raster_refresh.ole_scale
                        .stale(wpp, self.layout_plan_view_rect(), &self.session.current_layout)
                }))
    }

    // On desktop, floating viewports sample images independently. The
    // synchronous web renderer still uses the shared model view.
    fn shared_model_images(&self) -> bool {
        (self.session.current_layout == "Model" || cfg!(target_arch = "wasm32"))
            && self.has_region_images()
    }

    /// The scale the model is seen at now (model units per physical pixel) and
    /// the plan rectangle of it in sight: those of the model view, or with a
    /// sheet in view those of its viewports. `None` when the model is not in
    /// sight, or before a frame has told the size of the view.
    fn model_view_scale(&self) -> Option<(f32, Option<[f64; 4]>)> {
        match self.world_per_pixel() {
            Some(wpp) => Some((wpp / self.display_scale_factor(), self.plan_view_rect())),
            None => self.sheet_model_view(),
        }
    }

    /// Current display HiDPI scale factor (falls back to global `device_scale`,
    /// or `1.0` in headless/unit-test contexts).
    pub fn display_scale_factor(&self) -> f32 {
        let v = f32::from_bits(
            self.view_state
                .last_display_scale
                .load(std::sync::atomic::Ordering::Relaxed),
        );
        if v.is_finite() && v >= 1.0 {
            return v;
        }
        let global = view::device_scale();
        if global.is_finite() && global >= 1.0 {
            global
        } else {
            1.0
        }
    }

    /// Record the display HiDPI scale factor (`viewport.scale_factor()`).
    pub fn set_display_scale_factor(&self, scale: f32) {
        if scale.is_finite() && scale >= 1.0 {
            self.view_state
                .last_display_scale
                .store(scale.to_bits(), std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Rasters on the active sheet follow the sheet's view.
    fn sheet_may_hold_rasters(&self) -> bool {
        self.session.current_layout != "Model" && (self.has_underlays() || self.has_region_images())
    }

    /// World units per physical pixel of the current layout's view: the model
    /// camera's in Model, the sheet camera's in a paper layout. `None` until
    /// a render captured real bounds.
    pub(super) fn layout_world_per_pixel(&self) -> Option<f32> {
        let v = self.view_state.last_world_per_pixel.get();
        (v > 0.0 && v.is_finite()).then(|| v / self.display_scale_factor())
    }

    /// World XY rectangle of the model view when it looks straight down
    /// (orthographic plan view); `None` otherwise.
    pub(super) fn plan_view_rect(&self) -> Option<[f64; 4]> {
        if self.session.current_layout != "Model" {
            return None;
        }
        self.layout_plan_view_rect()
    }

    /// World XY rectangle of the current layout's view when it looks straight
    /// down (orthographic plan view) — model space in Model, the sheet in a
    /// paper layout; `None` otherwise.
    pub(super) fn layout_plan_view_rect(&self) -> Option<[f64; 4]> {
        Self::plan_rect_of(&self.view_state.camera.borrow(), self.view_aspect())
    }

    /// World XY rectangle a camera shows in a view `aspect` wide for its
    /// height, when it looks straight down (orthographic plan view); `None`
    /// otherwise.
    pub fn plan_rect_of(cam: &view::camera::Camera, aspect: f64) -> Option<[f64; 4]> {
        if !matches!(cam.projection, view::camera::Projection::Orthographic) {
            return None;
        }
        if (cam.rotation * glam::Vec3::NEG_Z).z > -0.9999 {
            return None;
        }
        let h = f64::from(cam.ortho_size());
        let w = h * aspect;
        let right = (cam.rotation * glam::Vec3::X).as_dvec3();
        let up = (cam.rotation * glam::Vec3::Y).as_dvec3();
        let (hx, hy) = (
            (right.x * w).abs() + (up.x * h).abs(),
            (right.y * w).abs() + (up.y * h).abs(),
        );
        let t = cam.target;
        let rect = [t.x - hx, t.y - hy, t.x + hx, t.y + hy];
        rect.iter().all(|v| v.is_finite()).then_some(rect)
    }

    /// Width over height of the view last drawn (1 before the first frame).
    pub fn view_aspect(&self) -> f64 {
        let aspect = f64::from(self.view_state.last_view_aspect.get());
        if aspect.is_finite() && aspect > 0.0 {
            aspect
        } else {
            1.0
        }
    }

    /// World units per screen pixel at the current viewport size. Returns
    /// `None` until the first render captures real bounds.
    ///
    /// Also returns `None` in paper space: `last_world_per_pixel` tracks the
    /// model camera, so a cached value applied to mm-sheet entity AABBs would
    /// be a stale model-world wpp and cull every paper-space annotation.
    /// Paper-space callers use their own scale instead.
    pub fn world_per_pixel(&self) -> Option<f32> {
        if self.session.current_layout != "Model" {
            return None;
        }
        let v = self.view_state.last_world_per_pixel.get();
        if v > 0.0 && v.is_finite() {
            Some(v)
        } else {
            None
        }
    }

    /// Called from the render path with the current widget bounds so the
    /// LOD pixel-size culler knows how big one world unit projects to.
    pub fn set_render_pixel_scale(&self, width_px: f32, height_px: f32) {
        if !width_px.is_finite() || !height_px.is_finite() || height_px <= 0.0 {
            return;
        }
        let cam = self.view_state.camera.borrow();
        // Orthographic only. (Perspective varies with depth — we'd want a
        // depth-aware scale per entity. Skipped for now.)
        self.view_state.last_view_aspect.set(width_px / height_px);
        let h = cam.ortho_size();
        let world_per_px = (2.0 * h) / height_px;
        if world_per_px.is_finite() && world_per_px > 0.0 {
            self.view_state.last_world_per_pixel.set(world_per_px);
        }
    }
}
