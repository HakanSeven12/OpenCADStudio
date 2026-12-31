//! The page of one plot area: window, display, limits, named view or extents.

use super::*;

impl OpenCADStudio {
    pub(in crate::app) fn window_plot_job(&self) -> Option<PdfPageInput> {
        self.area_plot_job(self.plot_ui.plot_window?)
    }

    pub(in crate::app) fn display_plot_job(&self) -> Option<PdfPageInput> {
        self.area_plot_job(self.display_plot_window()?)
    }

    pub(in crate::app) fn limits_plot_job(&self) -> Option<PdfPageInput> {
        // The limits are those of a plan; any other view plots whole.
        if self.model_plot_view().camera.is_some() {
            return self.extents_plot_job();
        }
        let (min, max) = self.tabs[self.active_tab].scene.current_drawing_limits()?;
        self.area_plot_job(self.view_frame_box((min.x, min.y, max.x, max.y)))
    }

    pub(in crate::app) fn named_view_plot_job(&self, name: &str) -> Option<PdfPageInput> {
        let view = self.tabs[self.active_tab]
            .scene
            .session.document
            .views
            .iter()
            .find(|view| {
                view.name.eq_ignore_ascii_case(name)
                    && view.paper_space
                        == (self.tabs[self.active_tab].scene.session.current_layout != "Model")
            })?;
        let half_w = view.width.abs() * 0.5;
        let half_h = view.height.abs() * 0.5;
        (half_w > 1e-9 && half_h > 1e-9).then_some(())?;
        let scene = &self.tabs[self.active_tab].scene;
        // It plots the way it is saved, whatever the screen shows.
        let through = match scene.session.current_layout.as_str() {
            "Model" => PlotView::of(&scene.camera_of_named_view(view)),
            _ => PlotView::plan(0.0),
        };
        let center = through.place(crate::scene::named_view_center(view));
        self.area_plot_job_seen(
            (center.x - half_w, center.y - half_h, center.x + half_w, center.y + half_h),
            &through,
        )
    }

    pub(in crate::app) fn extents_plot_job(&self) -> Option<PdfPageInput> {
        let scene = &self.tabs[self.active_tab].scene;
        let view = self.model_plot_view();
        if let Some(camera) = &view.camera {
            // An eye among the objects has some beside it and behind it, which take no
            // end of paper: it plots what it sees.
            if !is_orthographic(camera) && self.model_reaches_the_eye(camera) {
                return self.display_plot_job();
            }
            let mut content = plot_scene_content_seen(
                scene,
                self.plot_ui.plot_dialog.paperspace_last,
                plot_render_mode_override(&self.plot_ui.plot_dialog),
                Vec::new(),
                Some(camera),
            );
            // Construction lines have no end, and count for no extents.
            let endless = |wire: &crate::output::pdf_export::PlotWire| {
                let handle = crate::scene::Scene::handle_from_wire_name(&wire.name);
                let entity = handle.and_then(|handle| scene.session.document.get_entity(handle));
                matches!(entity, Some(AcadEntityType::XLine(_) | AcadEntityType::Ray(_)))
            };
            std::sync::Arc::make_mut(&mut content.wires).retain(|wire| !endless(wire));
            let from = view.content_origin();
            // A cloud has no line that would reach its ends.
            let mode = plot_render_mode_override(&self.plot_ui.plot_dialog)
                .unwrap_or_else(|| scene.active_model_tile_render_mode());
            let clouds = match mode {
                document::entities::ViewportRenderMode::Wireframe2D => Vec::new(),
                // The GPU starts only for a drawing with a cloud.
                _ if !scene.has_point_cloud_definition() => Vec::new(),
                _ if !crate::app::control::plots_points() => Vec::new(),
                _ => scene.plotted_cloud_corners(),
            };
            let corners = clouds.into_iter().map(|corner| view.place(corner) - from);
            let (x0, y0, x1, y1) = corners.fold(plot_content_extents(&content), |extents, at| {
                let (x0, y0, x1, y1) = extents.unwrap_or((at.x, at.y, at.x, at.y));
                Some((x0.min(at.x), y0.min(at.y), x1.max(at.x), y1.max(at.y)))
            })?;
            return self.area_plot_job((x0 + from.x, y0 + from.y, x1 + from.x, y1 + from.y));
        }
        if scene.session.current_layout == "Model" {
            if let Some((min, max)) = scene.visible_block_bounds(scene.model_space_block_handle()) {
                return self.area_plot_job(self.view_frame_box((min.x, min.y, max.x, max.y)));
            }
            let (min, max) = scene.model_space_extents()?;
            return self.area_plot_job(self.view_frame_box((min.x, min.y, max.x, max.y)));
        }
        let content = plot_scene_content(
            scene,
            self.plot_ui.plot_dialog.paperspace_last,
            plot_render_mode_override(&self.plot_ui.plot_dialog),
        );
        let extents = plot_content_extents(&content)?;
        self.area_plot_job(extents)
    }

    /// Whether part of the model lies beside the eye of `camera` or behind it.
    fn model_reaches_the_eye(&self, camera: &crate::scene::view::camera::Camera) -> bool {
        let Some((min, max)) = self.tabs[self.active_tab].scene.model_space_extents() else {
            return false;
        };
        let eye = (camera.rotation * glam::Vec3::Z).as_dvec3();
        let corners = (0..8).map(|i| {
            let pick = |bit: usize| if i & bit == 0 { min } else { max };
            glam::DVec3::new(pick(1).x, pick(2).y, pick(4).z)
        });
        let nearest = f64::from(camera.distance) * 0.99;
        corners.into_iter().any(|at| (at - camera.target).dot(eye) > nearest)
    }

    /// The view the Model tab shows, which its plots go by; a sheet plots flat.
    pub(in crate::app) fn model_plot_view(&self) -> PlotView {
        let scene = &self.tabs[self.active_tab].scene;
        match scene.session.current_layout.as_str() {
            "Model" => PlotView::of(&scene.view_state.camera.borrow()),
            _ => PlotView::plan(0.0),
        }
    }

    /// A world-space box as a window in the view's own axes.
    pub(in crate::app) fn view_frame_box(
        &self,
        (x0, y0, x1, y1): (f64, f64, f64, f64),
    ) -> (f64, f64, f64, f64) {
        let twist = self.model_plot_view().twist;
        let [x0, y0, x1, y1] =
            crate::output::plot::turned_bounds(-twist, [x0, y0, x1, y1]);
        (x0, y0, x1, y1)
    }

    /// Current visible rectangle in the active space. The result is deliberately
    /// not clamped to the paper sheet: Display and Window may include the grey
    /// canvas outside the sheet, matching Model-space plotting.
    pub(in crate::app) fn display_plot_window(&self) -> Option<(f64, f64, f64, f64)> {
        let scene = &self.tabs[self.active_tab].scene;
        let (canvas_w, canvas_h) = scene.selection.borrow().view.vp_size;
        let viewport = if scene.session.current_layout == "Model" {
            scene.active_model_tile_bounds(canvas_w, canvas_h)
        } else {
            iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: canvas_w,
                height: canvas_h,
            }
        };
        if viewport.width < 1.0 || viewport.height < 1.0 {
            return None;
        }
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: viewport.width,
            height: viewport.height,
        };
        let view = self.model_plot_view();
        if let Some(camera) = &view.camera {
            let half_h = f64::from(camera.ortho_size());
            let half_w = half_h * f64::from(viewport.width / viewport.height);
            let middle = view.content_origin();
            return (half_w > 1e-6 && half_h > 1e-6).then_some((
                middle.x - half_w,
                middle.y - half_h,
                middle.x + half_w,
                middle.y + half_h,
            ));
        }
        let camera = scene.view_state.camera.borrow();
        let mut x0 = f64::INFINITY;
        let mut y0 = f64::INFINITY;
        let mut x1 = f64::NEG_INFINITY;
        let mut y1 = f64::NEG_INFINITY;
        for point in [
            iced::Point::new(0.0, 0.0),
            iced::Point::new(bounds.width, 0.0),
            iced::Point::new(bounds.width, bounds.height),
            iced::Point::new(0.0, bounds.height),
        ] {
            let world = camera.unproject_on_plane(point, bounds, glam::Vec3::Z, glam::DVec3::ZERO);
            let seen = view.place(world);
            x0 = x0.min(seen.x);
            y0 = y0.min(seen.y);
            x1 = x1.max(seen.x);
            y1 = y1.max(seen.y);
        }
        (x0.is_finite()
            && y0.is_finite()
            && x1.is_finite()
            && y1.is_finite()
            && x1 - x0 > 1e-6
            && y1 - y0 > 1e-6)
            .then_some((x0, y0, x1, y1))
    }

    /// `Ok(None)` means the drawing has no CRS, or a projected CRS without the
    /// drawing units needed to georeference it. Those drawings still export as
    /// plain PDF. Malformed GEODATA and unsupported plot frames remain errors.
    pub(in crate::app) fn geopdf_eligibility(&self) -> Result<Option<crate::io::crs::CrsDefinition>, String> {
        let scene = &self.tabs[self.active_tab].scene;
        if scene.session.current_layout != "Model"
            || scene.block_edit.block_edit_block.is_some()
            || self.plot_ui.plot_dialog.area == "Layout"
        {
            return Err(
                "GeoPDF export requires a root model-space plot frame, not a layout or block editor"
                    .to_string(),
            );
        }
        let camera = scene.view_state.camera.borrow();
        if camera.projection != crate::scene::view::camera::Projection::Orthographic {
            return Err("GeoPDF export does not support perspective scenes".to_string());
        }
        let eye = (camera.rotation * glam::Vec3::Z).as_dvec3();
        if eye.x.abs() > 1e-6 || eye.y.abs() > 1e-6 || eye.z <= 0.0 {
            return Err("GeoPDF export requires a top-down orthographic XY scene".to_string());
        }
        drop(camera);
        let Some(crs) = crate::io::crs::document_crs(&scene.session.document)? else {
            return Ok(None);
        };
        if !crs.is_geographic()
            && crate::app::properties::insunits_to_mm(scene.session.document.header.insertion_units)
                .is_none()
        {
            return Ok(None);
        }
        Ok(Some(crs))
    }

    pub(in crate::app) fn geopdf_frame_for_window(
        &self,
        window: (f64, f64, f64, f64),
    ) -> Result<Option<crate::output::geopdf_export::GeoPdfFrame>, String> {
        if !self.plot_ui.plot_dialog.geopdf {
            return Ok(None);
        }
        let Some(crs) = self.geopdf_eligibility()? else {
            return Ok(None);
        };
        let units = crate::app::properties::insunits_to_mm(
            self.tabs[self.active_tab]
                .scene
                .session.document
                .header
                .insertion_units,
        );
        crate::output::geopdf_export::GeoPdfFrame::for_window(&crs, units, window).map(Some)
    }

    /// `area_plot_job` has an established Option-returning API, so its callers
    /// explicitly validate a missing opted-in frame. Missing CRS/units select
    /// the plain-PDF fallback; every other missing frame remains an error.
    pub(in crate::app) fn validate_geopdf_page(&self, page: &PdfPageInput) -> Result<(), String> {
        let scene = &self.tabs[self.active_tab].scene;
        if !self.plot_ui.plot_dialog.geopdf
            || self.plot_ui.plot_dialog.area == "Layout"
            || scene.session.current_layout != "Model"
            || page.geopdf.is_some()
        {
            return Ok(());
        }
        match self.geopdf_eligibility()? {
            Some(_) => {
                Err("The selected model window cannot be represented as a GeoPDF frame".to_string())
            }
            None => Ok(()),
        }
    }

    /// Render a selected rectangle through one shared Model/Paper path. The
    /// window may lie partly or wholly outside a paper sheet.
    pub(in crate::app) fn area_plot_job(&self, window: (f64, f64, f64, f64)) -> Option<PdfPageInput> {
        self.area_plot_job_seen(window, &self.model_plot_view())
    }

    /// [`Self::area_plot_job`] of a window framed in `view`, which the Model tab
    /// plots as.
    fn area_plot_job_seen(
        &self,
        window: (f64, f64, f64, f64),
        view: &PlotView,
    ) -> Option<PdfPageInput> {
        use crate::entities::layout_sheet::{window_to_printable, PlotScale};
        let i = self.active_tab;
        // What a camera laid flat starts from the point it looks at.
        let from = view.content_origin();
        let (x0, y0, x1, y1) =
            (window.0 - from.x, window.1 - from.y, window.2 - from.x, window.3 - from.y);
        // A single horizontal or vertical line has an area without height or
        // width, and still plots (#6387).
        if (x1 - x0) < 1e-6 && (y1 - y0) < 1e-6 {
            return None;
        }
        let (sheet_w, sheet_h) = plot_dialog_sheet_mm(&self.plot_ui.plot_dialog);
        let win_w = (x1 - x0).max(1e-9);
        let win_h = (y1 - y0).max(1e-9);
        let scale_sel = if self.plot_ui.plot_dialog.fit_to_paper {
            PlotScale::Fit
        } else {
            let mm_per_unit = self.dialog_plot_mm_per_unit();
            if mm_per_unit > 0.0 {
                // Millimetres per drawing unit in paper space too: a layout's
                // paper unit comes from its own plot scale, so applying that
                // again plotted a 1:200 window at 1:40000 (#3437).
                PlotScale::Ratio(mm_per_unit)
            } else {
                PlotScale::Fit
            }
        };
        // Fitted and centred on the printable area, as the page setup plots.
        let (scale, centered_x, centered_y) = window_to_printable(
            (win_w, win_h),
            (sheet_w, sheet_h),
            self.dialog_margins_mm(),
            scale_sel,
        );
        let (origin_x, origin_y) = self.dialog_plot_origin_mm();
        let target_x = if self.plot_ui.plot_dialog.center {
            centered_x
        } else {
            origin_x
        };
        let target_y = if self.plot_ui.plot_dialog.center {
            centered_y
        } else {
            origin_y
        };
        let scene = &self.tabs[i].scene;
        // The window is in the view's own axes; keep what its turned outline
        // touches in world space.
        let twist = view.twist;
        let [wx0, wy0, wx1, wy1] =
            crate::output::plot::turned_bounds(twist, [x0, y0, x1, y1]).map(|v| v as f32);
        let mut content = plot_scene_content_seen(
            scene,
            self.plot_ui.plot_dialog.paperspace_last,
            plot_render_mode_override(&self.plot_ui.plot_dialog),
            Vec::new(),
            view.camera.as_ref(),
        );
        let in_window = |wire: &crate::output::pdf_export::PlotWire| {
            wire.name != "paper_printable_area"
                && wire.aabb[0] <= wx1
                && wire.aabb[2] >= wx0
                && wire.aabb[1] <= wy1
                && wire.aabb[3] >= wy0
        };
        content.group_splits.wires = content.wires
            [..content.group_splits.wires.min(content.wires.len())]
            .iter()
            .filter(|wire| in_window(wire))
            .count();
        std::sync::Arc::make_mut(&mut content.wires).retain(in_window);
        self.lay_points_in_window(&mut content, view, [x0, y0, x1, y1], scale);
        let (sin, cos) = twist.sin_cos();
        let (frame_x, frame_y) = ((target_x / scale) - x0, (target_y / scale) - y0);
        let offset_x = cos * frame_x - sin * frame_y;
        let offset_y = sin * frame_x + cos * frame_y;
        let clip = Some((
            (target_x / scale) as f32,
            (target_y / scale) as f32,
            win_w as f32,
            win_h as f32,
        ));
        let rotation = if self.plot_ui.plot_dialog.upside_down { 180 } else { 0 };
        let (page_w, page_h) = match rotation {
            90 | 270 => (sheet_h, sheet_w),
            _ => (sheet_w, sheet_h),
        };
        let page = PdfPageInput {
            content,
            paper_w: page_w,
            paper_h: page_h,
            offset_x,
            offset_y,
            rotation_deg: rotation,
            content_rotation: -twist,
            scale: scale as f32,
            clip,
            options: Self::pdf_plot_options(&self.plot_ui.plot_dialog),
            plot_style: self.dialog_plot_style(&self.plot_ui.plot_dialog),
            geopdf: (twist == 0.0 && view.camera.is_none())
                .then(|| self.geopdf_frame_for_window(window).ok().flatten())
                .flatten(),
            stamp: None,
        };
        Some(self.with_stamp(page, None))
    }
}
