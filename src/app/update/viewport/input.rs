use super::*;
use super::super::util::*;
use crate::ui::messages::ViewportMsg;
use crate::ui::messages::BackgroundMsg;

impl OpenCADStudio {
    // Both editors can suspend the command. That looks like an idle canvas
    // to rollover picking, even though the pointer is over the editor.
    pub(in crate::app) fn editing_text_without_pick(&self, i: usize) -> bool {
        (self.text_inline.is_some() || self.mtext_editor.is_some())
            && self.tabs[i].active_cmd.is_none()
            && !self.client_pick_pending(i)
    }

    pub(in crate::app) fn arm_hover_after_navigation(&mut self, i: usize) {
        if i >= self.tabs.len()
            || self.editing_text_without_pick(i)
            || self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| !command.presspull().is_some_and(|c| c.entity_pick_deferred_hover()))
        {
            return;
        }
        let (cursor, canvas_size) = {
            let selection = self.tabs[i].scene.selection.borrow();
            (selection.input.last_move_pos, selection.view.vp_size)
        };
        let Some(cursor) = cursor else {
            return;
        };
        let tile = self.tabs[i]
            .scene
            .viewport_edit_frame(canvas_size)
            .map(|(_, rect)| rect)
            .unwrap_or_else(|| {
                self.tabs[i]
                    .scene
                    .active_model_tile_bounds(canvas_size.0, canvas_size.1)
            });
        self.pointer_pulses.hover_dwell = Some(crate::app::HoverDwell {
            last_move_at: Instant::now(),
            point: Point::new(cursor.x - tile.x, cursor.y - tile.y),
            tile_size: (tile.width, tile.height),
            tab: i,
            camera_generation: self.tabs[i].scene.epochs.camera_generation,
        });
    }

    pub(in crate::app) fn on_viewport_middle_press(&mut self) -> Task<Message> {
        let i = self.active_tab;
        self.tabs[i].measurement.dismiss_result();
        self.clear_navigation_hover(i);
        self.ribbon.close_dropdown();
        self.tabs[i].scene.remember_current_view();
        let now = Instant::now();
        let is_double = {
            let mut sel = self.tabs[i].scene.selection.borrow_mut();
            let Some(p) = sel.input.last_move_pos else {
                return Task::none();
            };
            // Two presses in quick succession at one spot (#4877): a press
            // just after a pan stroke ended elsewhere is the next pan, and the
            // press after a double click starts afresh.
            let is_double = sel.input.middle_last_press_time.is_some_and(|t| now.duration_since(t).as_millis() < 300)
                && sel.input.middle_last_press_pos.is_some_and(|q| (q.x - p.x).hypot(q.y - p.y) <= 4.0);
            sel.input.middle_down = true;
            sel.input.middle_last_pos = Some(p);
            sel.input.middle_last_press_time = (!is_double).then_some(now);
            sel.input.middle_last_press_pos = Some(p);
            sel.input.middle_pan_from = None;
            is_double
        };
        if is_double {
            self.tabs[i].scene.fit_all();
            self.tabs[i]
                .scene
                .record_nav_perf(crate::scene::NavPerfOp::Zoom, now);
            self.command_line
                .push_output(crate::t!("Zoom Extents").as_ref());
        }
        Task::none()
    }

    /// Orbit the active view by a screen-pixel movement: the active paper
    /// viewport's view, or the model camera about the selection or the
    /// surface at the view centre.
    pub(in crate::app) fn orbit_active_view(&mut self, i: usize, dx: f32, dy: f32) {
        if self.tabs[i].scene.session.active_viewport.is_some() {
            self.tabs[i].scene.orbit_active_viewport(dx, dy);
        } else if self.tabs[i].scene.session.current_layout == "Model" {
            let scene = &self.tabs[i].scene;
            let (vw, vh) = scene.selection.borrow().view.vp_size;
            let bounds = scene.active_model_tile_bounds(vw, vh);
            let pivot = scene
                .orbit_pivot()
                .or_else(|| scene.view_center_pivot(bounds))
                .unwrap_or_else(|| scene.view_state.camera.borrow().target);
            self.tabs[i].scene.refresh_projection_bounds();
            self.tabs[i]
                .scene
                .view_state.camera
                .borrow_mut()
                .orbit(dx, dy, Some(pivot));
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.tabs[i].scene.prepare_projected_interaction();
        self.tabs[i].scene.epochs.camera_generation += 1;
    }

    /// Apply the user's scroll navigation preference to either delta unit.
    pub(in crate::app) fn on_viewport_scroll(&mut self, delta: mouse::ScrollDelta) -> Task<Message> {
        let source = crate::input::trackpad::last_scroll_source();
        match scroll_intent(
            delta,
            self.prefs.touchpad_pan,
            self.keys.ctrl_down,
            self.keys.shift_down,
            source,
        ) {
            ScrollIntent::Zoom { notches } => {
                crate::perf::note_scroll_zoom();
                let mut s = notches * crate::app::settings::zoom_notch_steps(self.prefs.zoom_factor);
                if self.prefs.zoom_wheel_reversed {
                    s = -s;
                }
                self.zoom_view_at_cursor(s)
            }
            ScrollIntent::Orbit { dx, dy } => {
                let i = self.active_tab;
                if !self.tabs[i].is_start && !self.plan_locked(i) {
                    self.tabs[i].scene.remember_view_before_step(Instant::now());
                    self.clear_navigation_hover(i);
                    self.orbit_active_view(i, dx, dy);
                }
                Task::none()
            }
            ScrollIntent::Pan { dx, dy } => {
                let i = self.active_tab;
                self.tabs[i].scene.remember_view_before_step(Instant::now());
                self.clear_navigation_hover(i);
                self.pan_active_view(i, dx, dy, Instant::now());
                self.arm_hover_after_navigation(i);
                Task::none()
            }
        }
    }

    /// Pinch the active view to zoom, as reported by the trackpad monitor
    /// (`src/input/trackpad.rs`). The pivot is the cursor, like the wheel, and
    /// the direction is the fingers' own, so ZOOMWHEEL does not apply to it.
    /// A touch screen finger event: multi-finger gestures pan, zoom and
    /// orbit the view (see `input::touch`).
    pub(in crate::app) fn on_touch(&mut self, event: iced::touch::Event) -> Task<Message> {
        use crate::input::touch::TouchAction;
        let i = self.active_tab;
        if self.tabs[i].is_start {
            return Task::none();
        }
        #[cfg(target_os = "android")]
        {
            self.nav_input.touch_offset = crate::app::view::PINCH_ORIGIN.with(|origin| {
                origin.get().map(|(window, pane)| {
                    window - pane.map_or(Point::ORIGIN, |idx| self.pane_canvas_point(idx, Point::ORIGIN))
                })
            });
        }
        #[cfg(not(target_os = "android"))]
        // A lone finger drives the cursor, so where it is in the window and
        // in the drawing area tells the drawing area's offset.
        if let iced::touch::Event::FingerMoved { position, .. } = event {
            let cursor = self.tabs[i].scene.selection.borrow().input.last_move_pos;
            if let Some(cursor) = cursor.filter(|_| self.nav_input.touch.fingers() == 1) {
                self.nav_input.touch_offset = Some(position - cursor);
            }
        }
        let mut tasks = Vec::new();
        #[cfg(target_os = "android")]
        let actions = self.nav_input.touch.android_event(event);
        #[cfg(not(target_os = "android"))]
        let actions = self.nav_input.touch.event(event);
        #[cfg(target_os = "android")]
        {
            if !matches!(event, iced::touch::Event::FingerMoved { .. }) {
                self.nav_input.pinch_anchor = None;
            }
            let centre = self.nav_input.touch.pinch_centre();
            if let (Some(centre), Some(offset)) = (centre, self.nav_input.touch_offset) {
                let scene = &self.tabs[i].scene;
                let (w, h) = scene.selection.borrow().view.vp_size;
                let tile = scene.active_model_tile_bounds(w, h);
                if tile.width > 0.0 && tile.height > 0.0
                    && (scene.session.active_viewport.is_none() || scene.session.navigation_locked())
                {
                    let cursor = centre - offset;
                    let local = cursor - iced::Vector::new(tile.x, tile.y);
                    let bounds = iced::Rectangle::new(Point::ORIGIN, tile.size());
                    if self.nav_input.pinch_anchor.is_none_or(|(tab, _)| tab != i) {
                        let anchor = scene.view_state.camera.borrow().pick_on_target_plane(local, bounds);
                        self.nav_input.pinch_anchor = Some((i, anchor));
                    }
                    // A complete pair produces Pan, with optional Zoom. Apply both
                    // in one camera update, independent of the selection cursor.
                    if matches!(actions.first(), Some(TouchAction::Pan(_))) {
                        let (_, anchor) = self.nav_input.pinch_anchor.unwrap();
                        let now = Instant::now();
                        self.tabs[i].scene.remember_view_before_step(now);
                        self.clear_navigation_hover(i);
                        let scene = &mut self.tabs[i].scene;
                        {
                            let mut cam = scene.view_state.camera.borrow_mut();
                            if let Some(TouchAction::Zoom { factor, .. }) = actions.get(1) {
                                cam.zoom(pinch_zoom_steps(*factor - 1.0));
                            }
                            let under = cam.pick_on_target_plane(local, bounds);
                            let target = cam.target + (anchor - under);
                            if target.is_finite() {
                                cam.target = target;
                            }
                        }
                        scene.epochs.camera_generation += 1;
                        self.reproject_box_anchor(i, w, h);
                        self.reproject_dyn_guide(i);
                        self.arm_hover_after_navigation(i);
                        return Task::none();
                    }
                }
            }
        }
        for action in actions {
            match action {
                TouchAction::Cancel => {
                    self.tabs[i]
                        .scene
                        .selection
                        .borrow_mut()
                        .clear_left_selection_gesture();
                    self.point_input.drag_move = None;
                    self.tabs[i].scene.remember_current_view();
                    self.clear_navigation_hover(i);
                }
                TouchAction::Pan(delta) => {
                    self.pan_active_view(i, delta.x, delta.y, Instant::now());
                }
                TouchAction::Zoom { factor, centre } => {
                    // Zoom about the fingers once the drawing area's place in
                    // the window is known; until then about the first finger.
                    if let Some(offset) = self.nav_input.touch_offset {
                        self.tabs[i]
                            .scene
                            .selection
                            .borrow_mut()
                            .input
                            .last_move_pos = Some(centre - offset);
                    }
                    tasks.push(self.zoom_view_at_cursor(pinch_zoom_steps(factor - 1.0)));
                }
                TouchAction::Orbit(delta) => {
                    if !self.plan_locked(i) {
                        self.orbit_active_view(i, delta.x, delta.y);
                    }
                }
                TouchAction::Tap(2) => {
                    tasks.push(self.update(Message::Viewport(ViewportMsg::RightPress)));
                    tasks.push(self.update(Message::Viewport(ViewportMsg::RightRelease)));
                }
                TouchAction::Tap(_) => {
                    tasks.push(Task::done(Message::Command("ZOOM E".to_string())));
                }
                TouchAction::SwipeUp => tasks.push(self.apply_view_preset("SEISO")),
            }
        }
        Task::batch(tasks)
    }

    pub(in crate::app) fn on_pinch_zoom(&mut self, magnification: f32) -> Task<Message> {
        if magnification == 0.0 {
            return Task::none();
        }
        self.zoom_view_at_cursor(pinch_zoom_steps(magnification))
    }

    /// Pan the active view by `dx`/`dy` screen pixels: the body shared by the
    /// middle-button drag and the two-finger gesture.
    pub(in crate::app) fn pan_active_view(&mut self, i: usize, dx: f32, dy: f32, started: Instant) {
        // Pan scale uses the active tile's size (ortho size is relative to
        // viewport height), so a tiled pane pans at the correct rate.
        let (vw, vh) = self.tabs[i].scene.selection.borrow().view.vp_size;
        let bounds = self.tabs[i].scene.active_model_tile_bounds(vw, vh);
        // A display-locked viewport keeps its scale: navigating inside it
        // pans the sheet instead.
        if self.tabs[i].scene.session.active_viewport.is_some() && !self.tabs[i].scene.session.navigation_locked() {
            self.tabs[i].scene.pan_active_viewport(dx, dy, bounds);
            // Bump so the GPU re-uploads the viewport's re-culled wire set —
            // otherwise newly-revealed lines stay invisible until MSPACE is
            // exited.
            self.tabs[i].scene.epochs.camera_generation += 1;
        } else {
            // `bounds` is the active tile; pan by its height so the point
            // under the cursor tracks correctly.
            self.tabs[i]
                .scene
                .view_state.camera
                .borrow_mut()
                .pan_screen(dx, dy, bounds.height);
            self.tabs[i].scene.epochs.camera_generation += 1;
            // Keep an in-progress box selection pinned to the drawing as the
            // view pans under it (#234).
            self.reproject_box_anchor(i, vw, vh);
        }
        self.reproject_dyn_guide(i);
        self.tabs[i]
            .scene
            .record_nav_perf(crate::scene::NavPerfOp::Pan, started);
    }

    /// Zoom the active view by `s`, in the camera's own steps
    /// (`Camera::zoom`: `distance *= ZOOM_STEP.powf(s)`). Shared by the
    /// wheel and the pinch.
    pub(in crate::app) fn zoom_view_at_cursor(&mut self, s: f32) -> Task<Message> {
        let nav_started = Instant::now();
        let i = self.active_tab;
        self.tabs[i].scene.remember_view_before_step(nav_started);
        self.clear_navigation_hover(i);
        let cursor = self.tabs[i].scene.selection.borrow().input.last_move_pos;
        let (vw, vh) = self.tabs[i].scene.selection.borrow().view.vp_size;
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: vw,
            height: vh,
        };
        if self.tabs[i].scene.session.active_viewport.is_some() && !self.tabs[i].scene.session.navigation_locked() {
            // In MSPACE: zoom the active viewport's model-space view,
            // keeping the model point under the cursor stationary. A
            // display-locked viewport keeps its scale, so the sheet zooms.
            let cursor_paper = cursor.map(|cp| {
                let pt = self.tabs[i]
                    .scene
                    .view_state.camera
                    .borrow()
                    .pick_on_target_plane(cp, bounds);
                glam::Vec2::new(pt.x as f32, pt.y as f32)
            });
            self.tabs[i].scene.zoom_active_viewport(s, cursor_paper);
            // Bump so the GPU re-uploads the viewport's re-culled wire
            // set after zooming inside it.
            self.tabs[i].scene.epochs.camera_generation += 1;
        } else {
            // Model space: zoom about the cursor within the active
            // tile so the point under it stays put in that pane.
            let tile_b = self.tabs[i].scene.active_model_tile_bounds(vw, vh);
            let mut cam = self.tabs[i].scene.view_state.camera.borrow_mut();
            if let Some(cursor) = cursor {
                let local = iced::Point {
                    x: cursor.x - tile_b.x,
                    y: cursor.y - tile_b.y,
                };
                let tb = iced::Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: tile_b.width,
                    height: tile_b.height,
                };
                cam.zoom_about_point(local, tb, s);
            } else {
                cam.zoom(s);
            }
            drop(cam);
            self.tabs[i].scene.epochs.camera_generation += 1;
            // Keep an in-progress box selection pinned to the drawing
            // as the view zooms under it (#234).
            self.reproject_box_anchor(i, vw, vh);
        }
        self.reproject_dyn_guide(i);
        self.tabs[i]
            .scene
            .record_nav_perf(crate::scene::NavPerfOp::Zoom, nav_started);
        self.arm_hover_after_navigation(i);
        Task::none()
    }

    /// A view drag ended while a command or a grip drag waits for a point:
    /// run the cursor's place through the move path again, so the rubber
    /// band, the guide and the value boxes come back where the cursor is now
    /// and not where it was before the view moved.
    pub(in crate::app) fn refresh_pointer_after_navigation(&mut self, i: usize) -> Task<Message> {
        if i >= self.tabs.len()
            || (self.tabs[i].active_cmd.is_none() && self.tabs[i].active_grip.is_none())
        {
            return Task::none();
        }
        let at = self.tabs[i].scene.selection.borrow().input.last_move_pos;
        match at {
            Some(at) => self.on_viewport_move(at),
            None => Task::none(),
        }
    }

    /// Re-project the dynamic-input guide anchors (`last_point_screen`,
    /// `dyn_ref_screen`) from their world points after the view moves
    /// (zoom/pan), using the same projection as the cursor-move handler, so
    /// the guide and value boxes stay on the geometry instead of waiting for
    /// the next cursor move.
    pub(in crate::app) fn reproject_dyn_guide(&mut self, i: usize) {
        if self.tabs[i].active_cmd.is_none() && self.tabs[i].active_grip.is_none() {
            return;
        }
        let vp_size = self.tabs[i].scene.selection.borrow().view.vp_size;
        let edit_frame = self.tabs[i].scene.viewport_edit_frame(vp_size);
        let tile_b = match &edit_frame {
            Some((_, full)) => *full,
            None => self.tabs[i]
                .scene
                .active_model_tile_bounds(vp_size.0, vp_size.1),
        };
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: tile_b.width,
            height: tile_b.height,
        };
        let (view_rot, eye) = match &edit_frame {
            Some((cam, _)) => (cam.view_proj_rte(bounds), cam.eye()),
            None => {
                let cam = self.tabs[i].scene.view_state.camera.borrow();
                (cam.view_proj_rte(bounds), cam.eye())
            }
        };
        let proj = |bp: glam::DVec3| {
            let ndc = view_rot.project_point3((bp - eye).as_vec3());
            iced::Point::new(
                (ndc.x + 1.0) * 0.5 * bounds.width + tile_b.x,
                (1.0 - ndc.y) * 0.5 * bounds.height + tile_b.y,
            )
        };
        let anchor = self.tabs[i].dyn_anchor.or(self.point_input.last_point);
        let dyn_ref = self.tabs[i].dyn_ref;
        self.tabs[i].last_point_screen = anchor.map(&proj);
        self.tabs[i].dyn_ref_screen = dyn_ref.map(&proj);
        // A command's selection window picked by points (STRETCH's crossing
        // window): its first corner is a drawing point, so the marquee
        // stays on it when the view pans or zooms, like a box selection.
        let window_first = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|cmd| cmd.drag_selection().and_then(|c| c.window_first_corner()));
        if let Some(first) = window_first {
            let mut sel = self.tabs[i].scene.selection.borrow_mut();
            let cursor = sel.input.last_move_pos;
            if let Some(marquee) = sel.gesture.preview_box.as_mut() {
                marquee.0 = proj(first);
                // The far corner is the cursor, which a pan or zoom leaves
                // where it was on screen.
                if let Some(cursor) = cursor {
                    marquee.1 = cursor;
                }
            }
        }
    }

    /// Re-pin an active box-selection anchor to its stored world point after the
    /// model-space view moves (zoom/pan), so the selection rectangle tracks the
    /// drawing instead of staying frozen at its original pixel. No-op when no
    /// box is in progress. (#234)
    pub(in crate::app) fn reproject_box_anchor(&mut self, i: usize, vw: f32, vh: f32) {
        let tile_b = self.tabs[i].scene.active_model_tile_bounds(vw, vh);
        let tile_local = iced::Rectangle::new(iced::Point::ORIGIN, tile_b.size());
        let camera = self.tabs[i].scene.view_state.camera.borrow();
        let to_screen = |world| {
            camera
                .project(world, tile_local)
                .map(|sp| iced::Point::new(sp.x + tile_b.x, sp.y + tile_b.y))
        };
        let mut selection = self.tabs[i].scene.selection.borrow_mut();
        let gesture = &mut selection.gesture;
        if let Some(sp) = gesture.box_anchor_world.and_then(to_screen) {
            gesture.box_anchor = Some(sp);
        }
        // A lasso drawn with the button held follows the drawing too (#4860).
        if gesture.poly_active && gesture.poly_points_world.len() == gesture.poly_points.len() {
            for (point, &world) in gesture.poly_points.iter_mut().zip(&gesture.poly_points_world) {
                if let Some(sp) = to_screen(world) {
                    *point = sp;
                }
            }
        }
    }

    pub(in crate::app) fn on_viewport_click(
        &mut self,
        expected_viewport: Option<document::Handle>,
    ) -> Task<Message> {
        if self.table_edit_ui.table_cell_editor.is_some() && self.tabs[self.active_tab].active_cmd.is_none() {
            return self.table_editor_click(self.cursor_pos);
        }
        let i = self.active_tab;
        if self.tabs[i].scene.session.active_viewport != expected_viewport
            || (expected_viewport.is_none() && self.tabs[i].scene.session.current_layout != "Model")
        {
            return Task::none();
        }
        let rot = self.tabs[i].scene.active_view_rotation_mat();
        let (vw, vh) = self.tabs[i].scene.selection.borrow().view.vp_size;
        // The ViewCube draws in the top-right of whichever area
        // owns it: the full canvas in model space, or the active
        // viewport's screen rectangle in a paper layout. Map the
        // cursor into that area before hit-testing so paper-space
        // picks line up with the gizmo.
        let (cx, cy, w, h) = match self.tabs[i]
            .scene
            .session.active_viewport
            .and_then(|hndl| self.tabs[i].scene.viewport_screen_rect(hndl, (vw, vh)))
        {
            Some(rect) => (
                self.cursor_pos.x - rect.x,
                self.cursor_pos.y - rect.y,
                rect.width,
                rect.height,
            ),
            None => {
                // Model layout: hit-test within the active tile.
                let tb = self.tabs[i].scene.active_model_tile_bounds(vw, vh);
                (
                    self.cursor_pos.x - tb.x,
                    self.cursor_pos.y - tb.y,
                    tb.width,
                    tb.height,
                )
            }
        };
        // Prefer the currently-highlighted region: hover is recomputed
        // on every move straight from the cube's own overlay, so it is
        // immune to `cursor_pos` being overwritten by the viewport's
        // move handler between the last move and this press.
        if let Some(id) = self.tabs[i].scene.view_state.viewcube_hover.get() {
            let region = if id < 6 {
                scene::CubeRegion::Face(id)
            } else if id < 18 {
                scene::CubeRegion::Edge(id)
            } else {
                scene::CubeRegion::Corner(id)
            };
            return self.on_view_cube_snap(region);
        }
        if let Some(region) = scene::hit_test(cx, cy, w, h, rot, VIEWCUBE_PX) {
            return self.on_view_cube_snap(region);
        }
        // Compass cardinals are world-fixed: hit-test through the camera-
        // only rotation (strip the UCS) so the target matches the drawn
        // N/E/S/W, and snap in world frame.
        let rot_world = rot * self.tabs[i].scene.cube_mat().inverse();
        if let Some(card) = scene::hit_test_cardinal(cx, cy, w, h, rot_world, VIEWCUBE_PX) {
            return self.on_view_cube_snap_world(card.face_region());
        }
        Task::none()
    }

    /// NAVVCUBEORIENT, for every drawing.
    pub(in crate::app) fn set_viewcube_follows_ucs(&mut self, on: bool) {
        self.prefs.viewcube_follows_ucs = on;
        for tab in &mut self.tabs {
            tab.scene.view_state.viewcube_on_world.set(!on);
            tab.scene.epochs.camera_generation += 1;
        }
    }

    pub(in crate::app) fn on_view_cube_snap(&mut self, region: CubeRegion) -> Task<Message> {
        // Snap in the frame the cube is shown in: the active UCS, or the world.
        let i = self.active_tab;
        let r_ucs = self.tabs[i].scene.cube_mat();
        let task = self.snap_view_region(region, r_ucs);
        // Alt+click on a face also sets the UCS to that view (#2272).
        if self.keys.alt_down
            && matches!(region, CubeRegion::Face(_))
            && self.tabs[i].active_cmd.is_none()
        {
            return task.chain(self.dispatch_command("UCS V"));
        }
        task
    }

    /// Compass cardinals are world-fixed, so they snap in the world frame
    /// (no UCS composition).
    pub(in crate::app) fn on_view_cube_snap_world(&mut self, region: CubeRegion) -> Task<Message> {
        self.snap_view_region(region, glam::Mat4::IDENTITY)
    }

    pub(in crate::app) fn snap_view_region(&mut self, region: CubeRegion, r_ucs: glam::Mat4) -> Task<Message> {
        self.snap_view_region_as(region, r_ucs, true)
    }

    /// A standard view preset (-VIEW): the world view itself, kept when it
    /// is shown already, with no cube message.
    pub(in crate::app) fn snap_view_preset(&mut self, region: CubeRegion) -> Task<Message> {
        self.snap_view_region_as(region, glam::Mat4::IDENTITY, false)
    }

    pub(in crate::app) fn snap_view_region_as(
        &mut self,
        region: CubeRegion,
        r_ucs: glam::Mat4,
        cube: bool,
    ) -> Task<Message> {
        let i = self.active_tab;
        self.clear_navigation_hover(i);
        self.tabs[i].scene.remember_current_view();
        let mut region = region;
        // "Already there → flip to opposite" check for a cube click: compare
        // the current gaze direction with the region's target gaze.
        let target_dir = r_ucs.transform_vector3(region.snap_direction());
        let cur_dir = self.tabs[i].scene.active_gaze_dir();
        if cube && cur_dir.dot(target_dir) > 0.9999 {
            region = region.opposite();
        }
        let eye_dir = r_ucs.transform_vector3(region.snap_direction());

        // Faces and edges/corners all snap deterministically (world +Z
        // horizon, north +Y for top/bottom) so a cube click is repeatable
        // and matches the turntable orbit; snap_to_direction preserves an
        // intentional upside-down sense by sign-flipping only.
        // A preset names one view: it is upright whatever was shown before.
        let upright = !cube || matches!(region, scene::CubeRegion::Face(_));
        if self.tabs[i].scene.session.active_viewport.is_some() {
            if upright {
                self.tabs[i]
                    .scene
                    .mutate_active_viewport_camera(|c| c.snap_to_face(eye_dir, r_ucs));
            } else {
                self.tabs[i]
                    .scene
                    .snap_active_viewport_to_direction(eye_dir, r_ucs);
            }
        } else {
            let scene = &self.tabs[i].scene;
            let (vw, vh) = scene.selection.borrow().view.vp_size;
            let pivot = scene.view_center_pivot(scene.active_model_tile_bounds(vw, vh));
            self.tabs[i].scene.refresh_projection_bounds();
            let mut cam = self.tabs[i].scene.view_state.camera.borrow_mut();
            let old_rot = cam.rotation;
            if upright {
                cam.snap_to_face(eye_dir, r_ucs);
            } else {
                cam.snap_to_direction(eye_dir, r_ucs);
            }
            if let Some(pivot) = pivot {
                cam.carry_target_round(pivot, old_rot);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.tabs[i].scene.prepare_projected_interaction();
        self.tabs[i].scene.epochs.camera_generation += 1;
        if cube {
            self.command_line
                .push_output(crate::tf!("View: {}", crate::t!(region.label())).as_ref());
        }
        Task::none()
    }

    pub(in crate::app) fn hover_dwell_needs_frame(&self) -> bool {
        let Some(dwell) = &self.pointer_pulses.hover_dwell else {
            return false;
        };
        let i = self.active_tab;
        if self.interaction_index.waiting_hover_since != Some(dwell.last_move_at)
            || dwell.tab != i
            || i >= self.tabs.len()
        {
            return true;
        }
        let tab = &self.tabs[i];
        // Only a stationary, idle Model rollover can sleep. Commands and
        // navigation must still get their next tick to handle changed input.
        tab.scene.session.current_layout != "Model"
            || tab.scene.epochs.camera_generation != dwell.camera_generation
            || tab.active_cmd.is_some()
            || self.client_pick_pending(i)
            || self.text_inline.is_some()
            || self.mtext_editor.is_some()
            || self
                .interaction_index
                .active_interaction_index
                .is_none_or(|(id, ..)| id != tab.id)
    }

    pub(in crate::app) fn on_hover_dwell_tick(&mut self) -> Task<Message> {
        let Some(dwell) = self.pointer_pulses.hover_dwell.clone() else {
            return Task::none();
        };
        let dwell_ms = crate::app::HOVER_DWELL_MS;
        let now = Instant::now();
        if now.duration_since(dwell.last_move_at).as_millis() < dwell_ms
            && now < self.pointer_pulses.hover_pick_due
        {
            return Task::none();
        }
        let perf = crate::perf::enabled();
        let hover_started = Instant::now();
        let i = dwell.tab;
        // Re-check the gate — drag / command may have started
        // between the move that armed the dwell and this tick.
        if i >= self.tabs.len() || i != self.active_tab || self.editing_text_without_pick(i) {
            self.pointer_pulses.hover_dwell = None;
            return Task::none();
        }
        // A wheel zoom keeps the cursor still, so a dwell armed before the
        // zoom would otherwise fire mid-navigation and stall it with the
        // O(N) settled pick. The camera generation moved since the cursor
        // came to rest: restart the rest clock on the new view and pick
        // only once that has settled too (#3339).
        if self.tabs[i].scene.epochs.camera_generation != dwell.camera_generation {
            self.pointer_pulses.hover_dwell = Some(crate::app::HoverDwell {
                last_move_at: Instant::now(),
                point: dwell.point,
                tile_size: dwell.tile_size,
                tab: dwell.tab,
                camera_generation: self.tabs[i].scene.epochs.camera_generation,
            });
            return Task::none();
        }
        // While the quad's own hover dwell is counting with no quad open
        // (its configured delay is beyond the rollover's), re-running the
        // whole settled pick below would repeat identically: none of its
        // inputs moved since the last completed pick. Skip the O(N) sweep
        // and only drive the quad step / re-arm (docs/quad-menu.md §3.4) —
        // the sweep re-runs as soon as the cursor (move count) or a scene /
        // camera pick token changed.
        if self.quad_hover_counting() && self.tabs[i].active_cmd.is_none() {
            let unchanged = self.quad_menu.quad_dwell_pick.as_ref().is_some_and(|pick| {
                pick.tab == i
                    && pick.point == dwell.point
                    && pick.move_seq == self.pointer_pulses.hover_move_seq
                    && pick.geometry_epoch == self.tabs[i].scene.epochs.geometry_epoch
                    && pick.camera_generation == self.tabs[i].scene.epochs.camera_generation
                    && pick.selection_preview == self.theme.model_space.selection_preview
                    && pick.pick_box == self.prefs.pick_box
            });
            if unchanged {
                let rest = dwell.last_move_at.elapsed().as_millis() as u64;
                self.quad_hover_step(i, dwell.point, rest);
                // The settled pick's re-arm discipline when it leaves the
                // dwell counting, applied here too: keep polling at the
                // rollover cadence until the quad opened or the rest
                // disqualified (a further move re-arms from the move).
                if self.quad_hover_counting() {
                    self.pointer_pulses.hover_dwell = Some(crate::app::HoverDwell {
                        last_move_at: Instant::now(),
                        point: dwell.point,
                        tile_size: dwell.tile_size,
                        tab: dwell.tab,
                        camera_generation: self.tabs[dwell.tab].scene.epochs.camera_generation,
                    });
                } else {
                    self.pointer_pulses.hover_dwell = None;
                }
                return Task::none();
            }
        }
        self.push_ucs_to_cmd(i);
        if let Some(command) = self.tabs[i].active_cmd.as_mut() {
            if let Some(c) = command.modifier_keys_mut() { c.set_ctrl(self.keys.ctrl_down) }
            if let Some(c) = command.modifier_keys_mut() { c.set_shift(self.keys.shift_down) }
        }
        let deferred_command = self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            command.needs_entity_pick() && command.presspull().is_some_and(|c| c.entity_pick_deferred_hover())
        });
        let is_gathering = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()));
        let navigating = self.tabs[i].scene.selection.borrow().input.middle_down;
        if (self.tabs[i].active_cmd.is_some() && !deferred_command && !is_gathering) || navigating {
            self.clear_navigation_hover(i);
            return Task::none();
        }
        let cursor = self.tabs[i].scene.selection.borrow().input.last_move_pos;
        self.constraint_ui.constraint_glyph_tooltip =
            cursor.and_then(|point| self.constraint_glyph_under(i, point).map(|(kind, _)| kind));
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: dwell.tile_size.0,
            height: dwell.tile_size.1,
        };
        let p = dwell.point;
        // Inside a viewport, hover-pick through the viewport camera +
        // model wires so the rollover highlights the entity under the
        // cursor (dwell.point / dwell.tile_size are already pane-local).
        let canvas_sz = self.tabs[i].scene.selection.borrow().view.vp_size;
        let edit_cam = self.tabs[i]
            .scene
            .viewport_edit_frame(canvas_sz)
            .map(|(cam, _)| cam);
        let (view_rot, eye, all_wires) = self.pick_view(i, &edit_cam, bounds);
        if let Some(task) =
            self.prepare_interaction_index_task(i, Arc::clone(&all_wires.wires), bounds.height)
        {
            // InteractionIndexReady wakes the main window. Keep the pick
            // armed, but don't have each redraw ask for another frame while
            // waiting. In particular a layer toggle can take longer to draw
            // than the worker takes to finish the previous view's index.
            self.interaction_index.waiting_hover_since = Some(dwell.last_move_at);
            return task;
        }
        // The same while a tilted view's projected search is still being
        // built: picking now would build it here (~350 ms on a large sheet).
        if self.tabs[i].scene.projected_pick_pending(&all_wires.wires) {
            return Task::none();
        }
        let hover_world = self.cursor_model_point(i, &edit_cam, p, bounds);
        let candidate_started = Instant::now();
        let hover_candidates = self.tabs[i].scene.interaction_hover_candidates_near(
            all_wires,
            hover_world,
            view_rot,
            eye,
            bounds,
            (crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box) * 2.0)
                .max(self.cycle_vertex_reach()),
        );
        let candidate_ms = candidate_started.elapsed().as_secs_f64() * 1000.0;
        let candidate_count = hover_candidates.len();
        // A wire hit resolves the usual rollover on its own. Asking for
        // handles first would also build the fill index of a newly entered
        // space, walking the drawing's block references in the middle of
        // navigation. Cycling still needs every overlapping object.
        let mut handles_ms = 0.0;
        let mut query_handles = |app: &Self| {
            let started = Instant::now();
            let handles = app.tabs[i].scene.interaction_candidate_handles(&hover_candidates);
            handles_ms = started.elapsed().as_secs_f64() * 1000.0;
            handles
        };
        // Mirror the click-selection pick order so the rollover
        // highlights every selectable object: wire → hatch →
        // block-internal hatch → shaded 3D solid body.
        // A pathological draw (tens of thousands of segments inside the pick
        // aperture) would still cost more than a hover highlight is worth;
        // skip the wire test rather than stall the UI thread (#3339). Click
        // picks keep their full sweep — a deliberate user action earns it.
        let over_candidate_cap = candidate_count > crate::app::HOVER_CANDIDATE_CAP;
        let can_cycle = self.selection_ui.selection_cycling > 0
            && !over_candidate_cap
            && (is_gathering || (self.tabs[i].active_cmd.is_none() && self.prefs.pick_first));
        // The object the cycle lit stays lit over a small move: the list under
        // the cursor is the one the next step goes on with.
        let held = cursor
            .filter(|&cursor| {
                (can_cycle || !self.status_ui.cycle_parts.is_empty()) && self.selection_cycle_holds(i, cursor)
            })
            .and(self.selection_ui.lit_cycle)
            .map(|lit| lit.handle);
        // Ctrl let go over the parts it showed: Tab goes on stepping through
        // them there.
        let parts_hold = !self.keys.ctrl_down && cursor.is_some_and(|cursor| self.cycle_parts_hold(i, cursor));
        let gather_hits = held.is_none() && !parts_hold;
        let queried_for_cycle = gather_hits && can_cycle;
        let mut candidate_handles = if queried_for_cycle {
            query_handles(self)
        } else {
            None
        };
        let wire_started = Instant::now();
        if gather_hits {
            let context = crate::command::PointPickContext {
                view: view_rot,
                eye,
                bounds,
                aperture_px: crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
            };
            let hits = if can_cycle {
                self.overlapping_objects(i, p, context, &hover_candidates, candidate_handles.as_ref())
            } else {
                Vec::new()
            };
            // A command that gathers objects has no use for their vertices.
            let vertices = match cursor {
                Some(cursor) if can_cycle && self.tabs[i].active_cmd.is_none() => {
                    let pane = cursor - p;
                    self.vertices_in_reach(i, p, pane, context, &hover_candidates, &hits)
                }
                _ => Vec::new(),
            };
            self.status_ui.cycle_point = cursor
                .filter(|_| hits.len() >= 2 || !vertices.is_empty())
                .map(|point| (self.tabs[i].id, point));
            self.status_ui.cycle_hits = hits;
            self.status_ui.cycle_vertices = vertices;
            self.status_ui.cycle_parts.clear();
            if self.keys.ctrl_down && self.tabs[i].active_cmd.is_none() && !over_candidate_cap {
                let parts = self.parts_in_reach(i, p, bounds);
                if parts.len() >= 2 {
                    self.status_ui.cycle_parts = parts;
                    self.status_ui.cycle_point = cursor.map(|point| (self.tabs[i].id, point));
                }
            }
            let epochs = &self.tabs[i].scene.epochs;
            self.status_ui.cycle_vertices_at = (epochs.camera_generation, epochs.geometry_epoch);
            self.selection_ui.lit_cycle = None;
        }
        let mut hovered = if held.is_some() {
            held
        } else if over_candidate_cap {
            None
        } else {
            scene::pick::hit_test::click_hit(
                p,
                &hover_candidates,
                view_rot,
                eye,
                bounds,
                self.tabs[i].scene.lineweights_shown(),
                crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
                &self.tabs[i].scene.draw_depth_map(),
            )
            .and_then(Scene::handle_from_wire_name)
        };
        let wire_ms = wire_started.elapsed().as_secs_f64() * 1000.0;
        if over_candidate_cap && perf {
            crate::perf_record!(
                "[perf] hover-capped   candidates={} wire sweep skipped",
                candidate_count
            );
        }
        let mut hatch_ms = 0.0;
        let mut insert_ms = 0.0;
        let mut solid_ms = 0.0;
        if hovered.is_none() {
            // None can also be the result of a query (unindexed wires).
            // Preserve that fallback without issuing the query a second time.
            if !queried_for_cycle {
                candidate_handles = query_handles(self);
            }
            let started = Instant::now();
            hovered = scene::pick::hit_test::click_hit_hatch(
                p,
                &self.tabs[i]
                    .scene
                    .visible_hatches_for_click(candidate_handles.as_ref()),
                view_rot,
                eye,
                bounds,
                crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
                &self.tabs[i].scene.draw_depth_map(),
                candidate_handles.as_ref(),
            );
            hatch_ms = started.elapsed().as_secs_f64() * 1000.0;
        }
        if hovered.is_none() {
            let started = Instant::now();
            hovered = scene::pick::hit_test::click_hit_insert_hatch(
                p,
                self.tabs[i].scene.insert_hatches_for_click().as_ref(),
                view_rot,
                eye,
                bounds,
                crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
                &self.tabs[i].scene.draw_depth_map(),
                candidate_handles.as_ref(),
            );
            insert_ms = started.elapsed().as_secs_f64() * 1000.0;
        }
        if hovered.is_none() {
            let started = Instant::now();
            hovered = if deferred_command {
                self.tabs[i]
                    .scene
                    .solid_click_hit(p, view_rot, eye, bounds, candidate_handles.as_ref())
                    .or_else(|| {
                        self.tabs[i].scene.solid_edge_hover_hit(
                            p,
                            view_rot,
                            eye,
                            bounds,
                            candidate_handles.as_ref(),
                            crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
                        )
                    })
            } else {
                self.solid_select_hit(
                    i,
                    p,
                    view_rot,
                    eye,
                    bounds,
                    candidate_handles.as_ref(),
                    crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
                )
            };
            solid_ms = started.elapsed().as_secs_f64() * 1000.0;
        }
        if deferred_command {
            let surface_point = hovered.and_then(|handle| {
                self.solid_pick_point(i, handle, &edit_cam, p, bounds, view_rot, eye)
                    .or_else(|| self.profile_pick_point(i, handle, &edit_cam, p, bounds))
            });
            let point = surface_point.unwrap_or(hover_world);
            let is_solid = hovered.is_some_and(|handle| {
                matches!(
                    self.tabs[i].scene.session.document.get_entity(handle),
                    Some(document::EntityType::Solid3D(_)),
                )
            });
            // An aperture may catch an edge beside, rather than on, a face.
            // Never send its XY-plane fallback as a 3D face pick.
            if is_solid && surface_point.is_none() {
                self.tabs[i].scene.set_hover_highlight(None);
                self.tabs[i].scene.clear_preview_wire();
                self.pointer_pulses.hover_dwell = None;
                return Task::none();
            }
            let handles = self.tabs[i]
                .scene
                .session.document
                .entities()
                .filter_map(|entity| {
                    matches!(entity, document::EntityType::Solid3D(_))
                        .then_some(entity.common().handle)
                })
                .collect::<Vec<_>>();
            self.tabs[i].scene.restore_solid_models(&handles);
            let show = (self.theme.model_space.selection_preview & 2) != 0;
            let previews = if show {
                let tab = &mut self.tabs[i];
                tab.active_cmd
                    .as_mut()
                    .map(|command| command.presspull_mut().map_or(Vec::new(), |c| c.on_deferred_entity_hover(&tab.scene, hovered, point)))
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            self.tabs[i].scene.set_hover_highlight(None);
            self.tabs[i].scene.set_preview_wires(previews);
            self.pointer_pulses.hover_dwell = None;
            return Task::none();
        }
        // A click drops what the selection filter (or PICKLOCKED) leaves out, so
        // the rollover must not light it either.
        hovered = hovered.filter(|&h| self.tabs[i].scene.passes_selection_filter(h));
        let preview_enabled = if self.tabs[i].active_cmd.is_none() {
            (self.theme.model_space.selection_preview & 1) != 0
        } else {
            (self.theme.model_space.selection_preview & 2) != 0
        };
        if self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|c| c.selection_options().is_some_and(|c| c.selection_rejects_locked_layers()))
        {
            if let Some(h) = hovered {
                if self.tabs[i].scene.is_layer_locked(h) {
                    hovered = None;
                }
            }
        }
        // Ctrl held with no command running, or SUbobject mode at a prompt:
        // the part a Ctrl+click would pick glows, not the whole object. What
        // the cycle lit stays lit.
        let picks_parts = self.keys.ctrl_down && self.tabs[i].active_cmd.is_none() || self.subobject_mode();
        let lit_part = self
            .selection_ui
            .lit_cycle
            .filter(|_| held.is_some())
            .and_then(|lit| lit.vertex.filter(|vertex| vertex.part.is_some()).map(|vertex| (lit.handle, vertex.grip_id as u32)));
        let mut part = lit_part;
        let mut boundary = None;
        if part.is_none() && held.is_none() && preview_enabled && picks_parts && !over_candidate_cap {
            let (path, hit) = self.path_part_under(i, p, bounds);
            let body = path.is_none().then(|| self.body_part_under(i, p, bounds)).flatten();
            let on_face = match &body {
                Some((_, key, _)) => crate::scene::is_face_part(*key),
                None => hit.is_none(),
            };
            part = path.or(body).map(|(handle, key, _)| (handle, key));
            if on_face && self.tabs[i].active_cmd.is_none() {
                boundary = self.boundary_under(i, p, bounds);
            }
        }
        if boundary.is_some() {
            part = None;
        }
        self.tabs[i].scene.set_part_hover(part);
        if part.is_none() {
            self.tabs[i].scene.set_boundary_hover(boundary.as_ref().map_or(&[], |picked| &picked.outline));
        }
        if part.is_some() || boundary.is_some() {
            hovered = None;
        }
        if held.is_some() {
            // What the user stepped to shows with the rollover off too.
            self.tabs[i].scene.set_hover_highlight(hovered);
        } else if preview_enabled {
            let filter = self.theme.model_space.preview_filter;
            let lit = hovered.filter(|&h| !preview_filtered(&self.tabs[i].scene, h, filter));
            self.tabs[i].scene.set_hover_highlight(lit);
        } else {
            self.tabs[i].scene.set_hover_highlight(None);
        }
        // Record what this settled pick saw so this tick's quad poll can
        // skip an identical repetition while the cursor rests (see the skip
        // gate at the top; the tokens are the pick's own inputs).
        self.quad_menu.quad_dwell_pick = Some(crate::app::QuadDwellPick {
            tab: i,
            point: p,
            move_seq: self.pointer_pulses.hover_move_seq,
            geometry_epoch: self.tabs[i].scene.epochs.geometry_epoch,
            camera_generation: self.tabs[i].scene.epochs.camera_generation,
            selection_preview: self.theme.model_space.selection_preview,
            pick_box: self.prefs.pick_box,
        });
        // The quad cursor menu's hover dwell (docs/quad-menu.md §3.4) feeds
        // off this authoritative settled pick: `rest_ms` is how long the
        // cursor has been resting, so a dwell that already crossed the
        // configured delay opens the quad at once. While the quad's own
        // delay is still counting, the tick re-arms itself — a cursor that
        // rests forever generates no move events, and without the re-arm a
        // delay beyond this tick would never be crossed.
        self.quad_hover_step(i, p, dwell.last_move_at.elapsed().as_millis() as u64);
        self.rollover_rest(i);
        if self.quad_hover_counting() {
            // Restart the dwell clock so polling happens at the original
            // rollover cadence (a tick every HOVER_DWELL_MS), not every
            // frame; a cancellation on the next move re-arms from the move.
            self.pointer_pulses.hover_dwell = Some(crate::app::HoverDwell {
                last_move_at: Instant::now(),
                point: dwell.point,
                tile_size: dwell.tile_size,
                tab: dwell.tab,
                camera_generation: self.tabs[i].scene.epochs.camera_generation,
            });
        } else {
            self.pointer_pulses.hover_dwell = None;
        }
        let gap = std::time::Duration::from_millis(crate::app::SNAP_MOVING_MS)
            .max(hover_started.elapsed() * 4);
        self.pointer_pulses.hover_pick_due = Instant::now() + gap;
        let hover_ms = hover_started.elapsed().as_secs_f64() * 1000.0;
        if perf && hover_ms >= 5.0 {
            crate::perf_record!(
                "[perf] hover-detail       query={candidate_ms:.1} handles={handles_ms:.1} wire={wire_ms:.1} hatch={hatch_ms:.1} insert={insert_ms:.1} solid={solid_ms:.1} candidates={candidate_count}",
            );
            crate::perf_record!(
                "[perf] hover-dwell        {:>7.1}ms wires={} hit={}",
                hover_ms,
                self.tabs[i].scene.tessellation.last_tess_wires.get(),
                hovered.is_some(),
            );
        }
        Task::none()
    }

    /// Grips resolve OSNAP on each move, outside the command snap throttle.
    /// Arm the timer only while a stationary grip needs OTRACK.
    pub(in crate::app) fn grip_otrack_deadline(&self) -> Option<Instant> {
        let tab = self.tabs.get(self.active_tab)?;
        if !self.snapper.otrack_enabled
            || tab.active_grip.is_none()
            || tab.active_cmd.is_some()
            || tab.snap_result.is_none()
            || self.pointer_pulses.move_owed.is_some()
        {
            return None;
        }
        self.snapper.tracking_dwell_deadline()
    }

    /// Resolve a stationary grip's tracking point or a command's deferred
    /// snap. Moving command previews rebuild at most once per frame.
    pub(in crate::app) fn on_snap_dwell_tick(&mut self) -> Task<Message> {
        if self.pointer_pulses.move_owed.is_some() && self.coalesced_point_preview_allowed() {
            return self.on_move_coalesce_tick();
        }
        if let Some(deadline) = self.grip_otrack_deadline() {
            if Instant::now() < deadline {
                return Task::none();
            }
            // Revalidate at the current canvas position once, while both
            // the drawing and the grip's frozen edges are still in range.
            return self.on_viewport_move(self.tabs[self.active_tab].last_cursor_screen);
        }
        let Some(dwell) = self.snap_ui.snap_dwell.clone() else {
            return Task::none();
        };
        if dwell.snap_resolved && !dwell.preview_dirty {
            return Task::none();
        }
        // Re-check the gate — command may have ended or the tab changed
        // between the move that armed the dwell and this tick.
        let i = dwell.tab;
        if i >= self.tabs.len() || i != self.active_tab || self.tabs[i].active_cmd.is_none() {
            self.snap_ui.snap_dwell = None;
            return Task::none();
        }
        let now = Instant::now();
        if now.duration_since(dwell.last_move_at).as_millis() < crate::app::SNAP_DWELL_MS
            && now < dwell.full_snap_due
        {
            if dwell.preview_dirty {
                self.refresh_active_cmd_preview(i);
                if let Some(pending) = self.snap_ui.snap_dwell.as_mut() {
                    pending.preview_dirty = false;
                }
            }
            return Task::none();
        }
        // Resolve synchronously. Queuing ViewportMove here can replay this
        // old position AFTER a newer move/press and send the cursor backwards.
        self.snap_ui.snap_dwell = None;
        // on_viewport_move re-arms the throttle. Pending stationary tracking
        // acquisition keeps it unresolved until the candidate is acquired.
        // Other resolved snaps stop requesting ticks until the next move.
        let task = self.on_viewport_move(dwell.point);
        let cost = now.elapsed();
        if let Some(armed) = self.snap_ui.snap_dwell.as_mut() {
            let gap = std::time::Duration::from_millis(crate::app::SNAP_MOVING_MS).max(cost * 4);
            armed.full_snap_due = Instant::now() + gap;
        }
        task
    }
    pub(in crate::app) fn prepare_interaction_index_task(
        &mut self,
        i: usize,
        wires: Arc<Vec<crate::scene::WireModel>>,
        screen_height_px: f32,
    ) -> Option<Task<Message>> {
        let (epoch, source) = self.tabs[i]
            .scene
            .interaction_index_build_key(&wires, screen_height_px)?;
        let tab_id = self.tabs[i].id;
        let key = (tab_id, epoch, source);
        if let Some(active) = self.interaction_index.active_interaction_index {
            if active != key {
                if let Some(position) = self
                    .interaction_index.queued_interaction_indices
                    .iter()
                    .position(|(queued_tab, ..)| *queued_tab == tab_id)
                {
                    self.interaction_index.queued_interaction_indices.remove(position);
                }
                self.interaction_index.queued_interaction_indices.push_back((
                    tab_id,
                    epoch,
                    source,
                    Arc::downgrade(&wires),
                    screen_height_px,
                ));
            }
            return Some(Task::none());
        }
        self.tabs[i]
            .scene
            .mark_interaction_index_pending(epoch, source);
        Some(self.start_pick_index_worker(i, (epoch, source), Some(wires)))
    }

    /// Reserve the worker before changing visibility. It may finish while
    /// the layer table, undo entry and ribbon are being updated. Dropping
    /// the sender without a replacement leaves the original result intact.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn reserve_layer_pick(
        &self,
    ) -> Option<iced::futures::channel::oneshot::Sender<crate::app::LayerPickChange>> {
        let sender = self.interaction_index.layer_pick.as_ref()?;
        let (send, receive) = iced::futures::channel::oneshot::channel();
        sender.send(receive).ok()?;
        Some(send)
    }

    /// The next view will have a different regional wire set. A redraw tick
    /// just to request it, or a stale worker result, would put a second
    /// surface acquisition in front of input on a busy Model window.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn follow_model_layer_pick(
        &mut self,
        i: usize,
        pending: Option<iced::futures::channel::oneshot::Sender<crate::app::LayerPickChange>>,
    ) -> Task<Message> {
        let Some(dwell) = &self.pointer_pulses.hover_dwell else {
            return Task::none();
        };
        let tab = &self.tabs[i];
        if dwell.tab != i
            || tab.scene.session.current_layout != "Model"
            || !tab.scene.has_regional_pick_source()
            || tab.scene.epochs.camera_generation != dwell.camera_generation
            || tab.active_cmd.is_some()
            || tab.suspended_cmd.is_some()
            || tab.active_block_edit.is_some()
            || self.client_pick_pending(i)
            || self.text_inline.is_some()
            || self.mtext_editor.is_some()
            || tab.scene.selection.borrow().input.middle_down
            || !self.interaction_index.queued_interaction_indices.is_empty()
            || (dwell.last_move_at.elapsed().as_millis() < crate::app::HOVER_DWELL_MS
                && Instant::now() < self.pointer_pulses.hover_pick_due)
        {
            return Task::none();
        }
        let since = dwell.last_move_at;
        let epoch = tab.scene.epochs.geometry_epoch;
        let task = match self.interaction_index.active_interaction_index {
            Some((id, ..))
                if id == tab.id && self.interaction_index.waiting_hover_since == Some(since) =>
            {
                Task::none()
            }
            Some(_) => return Task::none(),
            // The previous result may have arrived just before the switch.
            // Reserve the one worker slot until the frame supplies its source.
            None => {
                let worker = self.start_pick_index_worker(i, (epoch, 0), None);
                if self.control.routing {
                    self.control.idle_rollover = Some(worker);
                    Task::none()
                } else {
                    worker
                }
            }
        };
        if let Some(send) = pending.or_else(|| self.reserve_layer_pick()) {
            let frame = self.tabs[i].scene.request_layer_pick_source();
            if send.send((epoch, frame)).is_ok() {
                self.interaction_index.waiting_hover_since = Some(since);
                if crate::perf::enabled() {
                    crate::perf_record!("[perf] layer-pick requested epoch={epoch}");
                }
            }
        }
        task
    }

    fn start_pick_index_worker(
        &mut self,
        i: usize,
        request: (u64, usize),
        wires: Option<Arc<Vec<crate::scene::WireModel>>>,
    ) -> Task<Message> {
        let tab = &self.tabs[i];
        let tab_id = tab.id;
        self.interaction_index.active_interaction_index = Some((tab_id, request.0, request.1));
        let document_generation = tab.document_generation;
        let model_space = wires
            .as_ref()
            .and_then(|w| tab.scene.interaction_base_space_for(w));
        #[cfg(not(target_arch = "wasm32"))]
        let projected = tab.scene.interaction_may_need_projection();
        #[cfg(not(target_arch = "wasm32"))]
        let replacements = (tab.scene.session.current_layout == "Model"
            && crate::scene::Scene::low_memory_viewing())
        .then(|| {
            let (send, receive) = std::sync::mpsc::channel();
            self.interaction_index.layer_pick = Some(send);
            receive
        });
        Task::perform(
            async move {
                let started = Instant::now();
                let mut next = wires;
                let (mut epoch, mut source) = request;
                let mut space = model_space;
                let mut weak = std::sync::Weak::new();
                let mut index = None;
                loop {
                    if let Some(wires) = next.take() {
                        weak = Arc::downgrade(&wires);
                        // Task::perform still polls on the GUI executor, which
                        // normally has one worker. Building a large Model index
                        // there can stall redraws on a layout switch. Await
                        // just the CPU work here so replacements stay serial.
                        use crate::scene::pick::interaction_index::InteractionIndex;
                        let build = move || Arc::new(InteractionIndex::build(&wires));
                        #[cfg(not(target_arch = "wasm32"))]
                        let built = smol::unblock(build).await;
                        #[cfg(target_arch = "wasm32")]
                        let built = build();
                        #[cfg(not(target_arch = "wasm32"))]
                        if projected {
                            built.prepare_screen_in_background();
                        }
                        index = Some(built);
                    }
                    #[cfg(target_arch = "wasm32")]
                    break;
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let Some(change) =
                            replacements.as_ref().and_then(|rx| rx.try_iter().last())
                        else {
                            break;
                        };
                        let Ok((new_epoch, frame)) = change.await else {
                            continue;
                        };
                        // A newer frame replaces a pending sender. A window
                        // that never draws (e.g. minimised) must not hold up
                        // the index queue indefinitely.
                        index = None;
                        space = None;
                        use iced::futures::future::{select, Either};
                        let timeout = smol::Timer::after(std::time::Duration::from_secs(2));
                        if let Either::Left((Ok(region), _)) = select(frame, timeout).await {
                            epoch = new_epoch;
                            source = region.as_ptr() as usize;
                            next = region.upgrade();
                            if crate::perf::enabled() {
                                crate::perf_record!("[perf] layer-pick frame epoch={epoch}");
                            }
                        }
                    }
                }
                Message::Background(BackgroundMsg::InteractionIndexReady {
                    request,
                    document_generation,
                    model_space: space,
                    tab_id,
                    epoch,
                    source,
                    wires: weak,
                    index,
                    build_ms: started.elapsed().as_secs_f64() * 1000.0,
                })
            },
            |message| message,
        )
    }
}

/// Whether PREVIEWFILTER `filter` keeps the rollover off object `handle`: a
/// reference (2), a table (4), multiline text (8), a hatch (16) or a group
/// member (32) (#5346). Locked layers (1) follow PICKLOCKED, as picking does.
fn preview_filtered(scene: &crate::scene::Scene, handle: document::Handle, filter: u8) -> bool {
    use document::EntityType;
    if filter == 0 {
        return false;
    }
    let document = &scene.session.document;
    let Some(entity) = document.get_entity(handle) else {
        return false;
    };
    let reference = || match entity {
        EntityType::Insert(insert) => document
            .block_records
            .get(&insert.block_name)
            .is_some_and(|record| record.flags.is_xref || record.flags.is_xref_overlay),
        _ => false,
    };
    (filter & 2 != 0 && reference())
        || (filter & 4 != 0 && matches!(entity, EntityType::Table(_)))
        || (filter & 8 != 0 && matches!(entity, EntityType::MText(_)))
        || (filter & 16 != 0 && matches!(entity, EntityType::Hatch(_)))
        || (filter & 32 != 0 && scene.handles_expanded_for_selectable_groups(&[handle]).len() > 1)
}
