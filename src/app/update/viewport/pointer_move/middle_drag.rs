//! Dragging with the middle button: pan, zoom, orbit and roll.

use super::*;

impl OpenCADStudio {

    /// The view follows a drag with the middle button from `last` to `p`: the
    /// navigation style and the held keys say whether it zooms, rolls, orbits or
    /// pans.
    pub(super) fn drag_view_by_middle_button(
        &mut self,
        i: usize,
        p: Point,
        last: Point,
        vp_size: (f32, f32),
        move_started: Instant,
    ) -> Task<Message> {
        let mut sel = self.tabs[i].scene.selection.borrow_mut();
        let (mut dx, mut dy) = (p.x - last.x, p.y - last.y);
        // Shift held during a pan constrains it to the axis it has
        // mostly moved along; the orbit Shift brings is for a drag
        // that starts with it (#2155).
        let constrained_from = sel.input.middle_pan_from.filter(|_| {
            self.keys.shift_down
                && !self.tabs[i].orbit_mode
                && self.prefs.navigation_style == crate::app::settings::NavigationStyle::Cad
        });
        if let Some(from) = constrained_from {
            if (p.x - from.x).abs() >= (p.y - from.y).abs() {
                dy = 0.0;
            } else {
                dx = 0.0;
            }
        }
        use crate::app::settings::NavAction;
        let action = self.nav_drag_action(i);
        if action == NavAction::Zoom {
            let bounds = self.tabs[i]
                .scene
                .active_model_tile_bounds(vp_size.0, vp_size.1);
            drop(sel);
            let zoom_delta = -dy * 0.03;
            // ZOOM Dynamic also pans sideways; a style's zoom drag
            // only zooms.
            let dx = if self.tabs[i].zoom_dynamic_mode {
                dx
            } else {
                0.0
            };
            if self.tabs[i].scene.session.active_viewport.is_some()
                && !self.tabs[i].scene.session.navigation_locked()
            {
                self.tabs[i].scene.pan_active_viewport(dx, 0.0, bounds);
                self.tabs[i].scene.zoom_active_viewport(zoom_delta, None);
            } else {
                let local = iced::Point {
                    x: p.x - bounds.x,
                    y: p.y - bounds.y,
                };
                let local_bounds = iced::Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: bounds.width,
                    height: bounds.height,
                };
                let mut camera = self.tabs[i].scene.view_state.camera.borrow_mut();
                camera.pan_screen(dx, 0.0, bounds.height);
                camera.zoom_about_point(local, local_bounds, zoom_delta);
            }
            self.tabs[i].scene.epochs.camera_generation += 1;
            self.tabs[i]
                .scene
                .record_nav_perf(crate::scene::NavPerfOp::Zoom, move_started);
            let mut sel = self.tabs[i].scene.selection.borrow_mut();
            // Latch the direction for the magnifier cursor. A dead
            // zone keeps the +/- glyph from strobing when a slow drag
            // wobbles a pixel either side of where it started.
            if dy.abs() >= ZOOM_DIR_FLIP_PX {
                sel.input.zoom_dir_out = dy > 0.0;
            }
            sel.input.middle_last_pos = Some(p);
            return Task::none();
        }
        // Shift+MMB drag orbits the model view instead of panning
        // — the requested Zoom=wheel / Pan=MMB / Rotate=Shift+MMB
        // scheme (#229). Floating viewports and paper keep the
        // plain MMB pan.
        if action == NavAction::Roll {
            drop(sel);
            let scene = &self.tabs[i].scene;
            if scene.session.active_viewport.is_none() && scene.session.current_layout == "Model" {
                scene.view_state.camera.borrow_mut().roll_by(dx * 0.005);
                self.tabs[i].scene.epochs.camera_generation += 1;
            }
            self.tabs[i]
                .scene
                .selection
                .borrow_mut()
                .input
                .middle_last_pos = Some(p);
            return Task::none();
        }
        if action == NavAction::Orbit && constrained_from.is_none() {
            drop(sel);
            if self.orbit_by_middle_button(i, p, last, vp_size, (dx, dy), move_started) {
                return Task::none();
            }
            sel = self.tabs[i].scene.selection.borrow_mut();
        }
        sel.input.middle_pan_from.get_or_insert(last);
        // Drop `sel` before calling mutable scene methods.
        drop(sel);
        self.pan_active_view(i, dx, dy, move_started);
        self.tabs[i]
            .scene
            .selection
            .borrow_mut()
            .input
            .middle_last_pos = Some(p);
        Task::none()
    }

    /// Orbits the view by (`dx`, `dy`). `false` on a paper sheet, which does not
    /// turn: the drag pans it.
    fn orbit_by_middle_button(
        &mut self,
        i: usize,
        p: Point,
        last: Point,
        vp_size: (f32, f32),
        (dx, dy): (f32, f32),
        move_started: Instant,
    ) -> bool {
        let mut sel = self.tabs[i].scene.selection.borrow_mut();
        if self.tabs[i].scene.session.active_viewport.is_some() {
            // Orbit the floating viewport's own model view.
            drop(sel);
            self.tabs[i].scene.orbit_active_viewport(dx, dy);
            self.tabs[i].scene.epochs.camera_generation += 1;
            self.tabs[i]
                .scene
                .record_nav_perf(crate::scene::NavPerfOp::Rotate, move_started);
            self.tabs[i]
                .scene
                .selection
                .borrow_mut()
                .input
                .middle_last_pos = Some(p);
            return true;
        } else if self.tabs[i].scene.session.current_layout == "Model"
            && self.prefs.navigation_style == crate::app::settings::NavigationStyle::Catia
            && !self.tabs[i].orbit_mode
        {
            // CATIA turns the view about the screen centre: an
            // arcball inside a ring of 42 % of the smaller side,
            // a roll about the view axis outside it.
            drop(sel);
            let bounds = self.tabs[i]
                .scene
                .active_model_tile_bounds(vp_size.0, vp_size.1);
            let center = Point::new(
                bounds.x + bounds.width * 0.5,
                bounds.y + bounds.height * 0.5,
            );
            let ring = 0.42 * bounds.width.min(bounds.height);
            let (ax, ay) = (last.x - center.x, last.y - center.y);
            let (bx, by) = (p.x - center.x, p.y - center.y);
            {
                let mut camera = self.tabs[i].scene.view_state.camera.borrow_mut();
                if ax.hypot(ay) <= ring {
                    camera.trackball(dx, dy);
                } else {
                    camera.roll_by((ax * by - ay * bx).atan2(ax * bx + ay * by));
                }
            }
            self.tabs[i].scene.epochs.camera_generation += 1;
            self.tabs[i]
                .scene
                .record_nav_perf(crate::scene::NavPerfOp::Rotate, move_started);
            self.tabs[i]
                .scene
                .selection
                .borrow_mut()
                .input
                .middle_last_pos = Some(p);
            return true;
        } else if self.tabs[i].scene.session.current_layout == "Model" {
            if sel.orbit.pivot.is_none() {
                let scene = &self.tabs[i].scene;
                let bounds = scene.active_model_tile_bounds(vp_size.0, vp_size.1);
                // The surface under the pointer where the drag
                // began, so the model turns about what is grabbed —
                // even with a selection or a command picking points.
                // The selection centre only stands in over empty space.
                let grabbed = iced::Point::new(last.x - bounds.x, last.y - bounds.y);
                sel.orbit.pivot = Some(
                    scene
                        .surface_pivot_at(bounds, grabbed)
                        .or_else(|| scene.orbit_pivot())
                        .or_else(|| scene.view_center_pivot(bounds))
                        .unwrap_or_else(|| scene.view_state.camera.borrow().target),
                );
            }
            let pivot = sel.orbit.pivot;
            drop(sel);
            self.tabs[i].scene.refresh_projection_bounds();
            self.tabs[i].scene.view_state.camera.borrow_mut().orbit(dx, dy, pivot);
            self.tabs[i].scene.epochs.camera_generation += 1;
            self.tabs[i]
                .scene
                .record_nav_perf(crate::scene::NavPerfOp::Rotate, move_started);
            self.tabs[i]
                .scene
                .selection
                .borrow_mut()
                .input
                .middle_last_pos = Some(p);
            return true;
        }
        // Paper sheet is top-locked. Shift+MMB keeps its existing
        // pan fallback; the explicit orbit tool does nothing here.
        if self.tabs[i].orbit_mode {
            sel.input.middle_last_pos = Some(p);
            return true;
        }
        false
    }
}
