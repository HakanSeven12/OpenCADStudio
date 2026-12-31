//! Pictures of the window and of the drawing.

use super::*;

impl OpenCADStudio {
    pub(in crate::app) fn control_screenshot(
        &mut self,
        path: String,
        screenshot: Option<iced::window::Screenshot>,
    ) {
        let waited_for_frame = self.control.capture_after_redraw;
        let result = (|| -> Result<Value, String> {
            let s = screenshot
                .ok_or("The window is minimized or has no size; restore it and capture again")?;
            let requested_scope = self
                .control
                .pending
                .as_ref()
                .and_then(|pending| pending.request["scope"].as_str())
                .unwrap_or("viewport");
            let max_dimension = self
                .control
                .pending
                .as_ref()
                .and_then(|pending| pending.request["max_dimension"].as_u64())
                .unwrap_or(1600)
                .clamp(256, 4096) as u32;
            let annotate = self
                .control
                .pending
                .as_ref()
                .and_then(|pending| pending.request["annotate"].as_bool())
                .unwrap_or(false);

            let mut image =
                image::RgbaImage::from_raw(s.size.width, s.size.height, s.rgba.to_vec())
                    .ok_or("Renderer returned malformed image data")?;
            let mut actual_scope = "window";

            let (vp_w, vp_h) = self.tabs[self.active_tab]
                .scene
                .selection
                .borrow()
                .view
                .vp_size;
            let mut vp_logical_width = if vp_w > 0.0 {
                vp_w
            } else {
                image.width() as f32 / s.scale_factor
            };
            let mut vp_logical_height = if vp_h > 0.0 {
                vp_h
            } else {
                image.height() as f32 / s.scale_factor
            };

            if requested_scope == "viewport" {
                if let Some((cropped, bounds)) = crop_to_viewport(&image, s.scale_factor) {
                    image = cropped;
                    actual_scope = "viewport";
                    vp_logical_width = bounds.width;
                    vp_logical_height = bounds.height;
                }
            }
            let longest = image.width().max(image.height());
            if longest > max_dimension {
                let scale = max_dimension as f64 / longest as f64;
                let width = ((image.width() as f64 * scale).round() as u32).max(1);
                let height = ((image.height() as f64 * scale).round() as u32).max(1);
                image = image::imageops::resize(
                    &image,
                    width,
                    height,
                    image::imageops::FilterType::Triangle,
                );
            }

            // Spatial grounding: camera, world bounds, and visible entity centroids
            let grounding = vision::compute_grounding(
                self,
                vp_logical_width,
                vp_logical_height,
                image.width(),
                image.height(),
            );

            // Optional Set-of-Marks visual overlay badges
            if annotate {
                offscreen_capture::draw_som_annotations(&mut image, &grounding.visible_entities);
            }

            // On native, save PNG directly; on web (no filesystem), hand the
            // encoded PNG to the browser as a download named after the path.
            offscreen_capture::save_capture_png(&image, &path)?;

            let doc_unit = crate::app::properties::insunits_name(
                self.tabs[self.active_tab]
                    .scene
                    .session.document
                    .header
                    .insertion_units,
            );

            let spatial_obj =
                offscreen_capture::spatial_metadata_json(doc_unit, &image, &grounding);

            Ok(json!({
                "path": path,
                "scope": actual_scope,
                "layout": self.tabs[self.active_tab].scene.session.current_layout,
                "offscreen": false,
                "width": image.width(),
                "height": image.height(),
                "scale_factor": s.scale_factor,
                "waited_for_frame": waited_for_frame,
                "document_id": self.tabs[self.active_tab].id,
                "revision": self.tabs[self.active_tab].edit_revision,
                "camera_revision": self.tabs[self.active_tab].scene.epochs.camera_generation,
                "_spatial": spatial_obj,
                "pixel_to_world_matrix": grounding.pixel_to_world_matrix,
                "world_to_pixel_matrix": grounding.world_to_pixel_matrix,
                "viewport_world_bounds": grounding.viewport_world_bounds,
                "camera": grounding.camera,
                "annotated": annotate,
                "annotations": grounding.visible_entities.clone(),
                "visible_entities": grounding.visible_entities,
            }))
        })();
        match result {
            Ok(v) => {
                if let Some(p) = self.control.pending.as_mut() {
                    p.result = v;
                }
            }
            Err(e) => self.command_line.push_error(&e),
        }
        // `capture` is parked until this result (or error) arrives, rather
        // than being settled by the task counter used for ordinary actions.
        if let Some(p) = self
            .control
            .pending
            .as_mut()
            .filter(|p| p.request["op"] == "capture")
        {
            p.pending = 0;
        }
        self.control.capture_after_redraw = false;
        self.control_settle();
    }

    /// A frame finished rendering (or the anti-hang timer expired): start the
    /// screenshot only after the capture request has been parked.
    pub(in crate::app) fn on_control_capture_frame(&mut self, redrew: bool) -> Task<Message> {
        if !self.control.capture_frame_pending {
            return Task::none();
        }
        let Some(path) = self
            .control
            .pending
            .as_ref()
            .filter(|p| p.request["op"] == "capture")
            .and_then(|p| p.request["path"].as_str())
            .map(str::to_owned)
        else {
            self.control.capture_frame_pending = false;
            return Task::none();
        };
        // Web: iced's window screenshot needs a synchronous GPU map wasm
        // cannot provide; the canvas readback (the save-thumbnail technique)
        // only sees the drawing right after a presented frame, before the
        // browser clears the WebGL buffer — so wait for a real frame.
        #[cfg(target_arch = "wasm32")]
        {
            let expired = self
                .control
                .capture_deadline
                .is_some_and(|deadline| iced::time::Instant::now() >= deadline);
            if !redrew && !expired && crate::sys::page_visible() {
                return Task::none();
            }
            self.control.capture_frame_pending = false;
            self.control.capture_deadline = None;
            self.control.capture_after_redraw = redrew;
            // No frame to read (hidden tab or nothing redrawing): report the
            // capture as failed rather than hand back a blank canvas.
            let screenshot = if redrew {
                crate::sys::capture_canvas()
            } else {
                None
            };
            Task::done(Message::Control(ControlMsg::Screenshot(path, screenshot)))
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.control.capture_frame_pending = false;
            self.control.capture_after_redraw = redrew;
            // `os_window` names a window of its own (by title, or by what it
            // shows, e.g. "Options" or "CommandHistory") to capture instead.
            let named = self
                .control
                .pending
                .as_ref()
                .and_then(|pending| pending.request["os_window"].as_str())
                .and_then(|name| {
                    self.windows.os_windows
                        .iter()
                        .find(|window| {
                            format!("{:?}", window.content).contains(name)
                                || self
                                    .os_window_title(window.id)
                                    .is_some_and(|title| title.contains(name))
                        })
                        .map(|window| window.id)
                });
            let Some(window) = named.or(self.windows.main_window) else {
                return Task::done(Message::Control(ControlMsg::Screenshot(path, None)));
            };
            // A minimized window reports a failed capture instead.
            crate::app::screenshot_if_drawn(window)
                .map(move |screenshot| Message::Control(ControlMsg::Screenshot(path.clone(), screenshot)))
        }
    }
}

/// The part of a window picture that shows the drawing, with its bounds in
/// logical pixels.
fn crop_to_viewport(
    image: &image::RgbaImage,
    scale: f32,
) -> Option<(image::RgbaImage, iced::Rectangle)> {
    let bounds =
        crate::ui::wrap_bar::dropdown_bounds(crate::app::view::VIEWPORT_CAPTURE_BOUNDS_ID)?;
    let left = (bounds.x * scale).floor().clamp(0.0, image.width() as f32) as u32;
    let top = (bounds.y * scale).floor().clamp(0.0, image.height() as f32) as u32;
    let right = ((bounds.x + bounds.width) * scale)
        .ceil()
        .clamp(0.0, image.width() as f32) as u32;
    let bottom = ((bounds.y + bounds.height) * scale)
        .ceil()
        .clamp(0.0, image.height() as f32) as u32;
    (right > left && bottom > top).then(|| {
        let cropped = image::imageops::crop_imm(image, left, top, right - left, bottom - top);
        (cropped.to_image(), bounds)
    })
}
