use super::*;
use super::super::util::*;

mod command_move;
mod grip_drag;
mod middle_drag;
mod plain_point;

/// One pointer move in the pane under the cursor.
#[derive(Clone, Copy)]
struct PanePointer {
    /// The cursor in the pane.
    p: Point,
    /// The cursor on the whole canvas.
    p_full: Point,
    /// The pane on the canvas.
    tile_b: iced::Rectangle,
    /// The pane's size.
    vp_size: (f32, f32),
}

/// What a pointer move found out before it reached the running command.
#[derive(Clone, Copy)]
struct CommandMove {
    /// A mouse button is held.
    dragging: bool,
    /// The command's entity hover waits until the cursor rests.
    deferred_command_hover: bool,
    /// The command wants a plain point, so snaps may be sampled.
    fast_point: bool,
    move_started: Instant,
}

impl PanePointer {
    /// Where a model point is on the canvas.
    fn canvas_point(&self, view: &PaneView, bp: glam::DVec3) -> iced::Point {
        let PaneView { bounds, view_rot, eye } = *view;
        let ndc = view_rot.project_point3((bp - eye).as_vec3());
        iced::Point::new(
            (ndc.x + 1.0) * 0.5 * bounds.width + self.tile_b.x,
            (1.0 - ndc.y) * 0.5 * bounds.height + self.tile_b.y,
        )
    }
}

impl OpenCADStudio {
    pub(in crate::app) fn on_viewport_move_inner(&mut self, p: Point) -> Task<Message> {
        self.with_entered_viewport_snap_clip(|app| app.move_viewport_pointer(p))
    }

    /// The end that stays put while a plain line's other end is stretched by
    /// its grip alone: where the line's perpendicular and tangent feet drop
    /// from. `None` for any other grip edit.
    fn stretched_line_fixed_end(
        &self,
        grip: &crate::scene::pick::grip::GripEdit,
    ) -> Option<glam::DVec3> {
        let [target] = grip.targets.as_slice() else {
            return None;
        };
        if grip.mode != crate::scene::pick::grip::GripEditMode::Stretch || target.is_translate {
            return None;
        }
        // The line as it was before the drag: the document copy follows the
        // cursor.
        let Some((_, document::EntityType::Line(line))) = self
            .grip_edit
            .grip_originals
            .iter()
            .find(|(handle, _)| *handle == grip.handle)
        else {
            return None;
        };
        let start = glam::DVec3::new(line.start.x, line.start.y, line.start.z);
        let end = glam::DVec3::new(line.end.x, line.end.y, line.end.z);
        let tolerance = 1e-9 * (1.0 + start.distance(end));
        if grip.origin_world.distance(start) <= tolerance {
            Some(end)
        } else if grip.origin_world.distance(end) <= tolerance {
            Some(start)
        } else {
            None
        }
    }

    pub(in crate::app) fn plain_point_preview_allowed(&self, i: usize, viewport_editing: bool) -> bool {
        (self.tabs[i].scene.session.current_layout == "Model" || viewport_editing)
            && self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
                !command.needs_entity_pick()
                    && !command.object_point_pick().is_some_and(|c| c.needs_structure_point_pick())
                    && !command.tangent_input().is_some_and(|c| c.needs_tangent_pick())
                    && !command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())
                    && !command.drag_selection().is_some_and(|c| c.window_corner_pick())
                    && !command.point_step_details().is_some_and(|cap| cap.wants_raw_point())
                    && command.cursor_constraint().and_then(|c| c.cursor_axis()).is_none()
            })
            && !self.keys.shift_down
            && self.keys.angle_override.is_none()
            && self.keys.axis_lock_dir.is_none()
            && !(self.snapper.grid_snap()
                || !self.snapper.tracking_points.is_empty()
                || self.snapper.parallel_ref.is_some()
                || (self.snapper.snap_enabled
                    && self.snapper.is_on(crate::snap::SnapType::Parallel)))
    }

    /// What the current step says about TAN and PER: the point to draw from,
    /// and whether a pick may be deferred (only where the step resolves it).
    pub(in crate::app) fn sync_tangent_snaps(&mut self, i: usize) {
        // Construction anchor for perpendicular and tangent snaps
        // in full f64 precision.
        self.snapper.from_point = self.point_input.last_point;
        let input = self.tabs[i].active_cmd.as_ref().and_then(|c| c.tangent_input());
        self.snapper.tangent_lines = input.is_some_and(|c| c.tangent_to_lines());
        self.snapper.deferred_tangent = input.is_some();
        self.snapper.deferred_perpendicular = input.is_some_and(|c| c.deferred_perpendicular());
    }

    fn move_viewport_pointer(&mut self, p: Point) -> Task<Message> {
        crate::perf::note_pointer_move();
        // A ribbon dropdown is open over the viewport. Its backdrop
        // cannot swallow cursor motion — in iced 0.14 mouse_area/opaque
        // capture only button presses, never CursorMoved — so the move
        // leaks through the stack to the pane mouse_area beneath and
        // would track the crosshair over the dropdown's empty areas.
        // Drop the move here instead. (#227) Its position is still kept: a
        // middle press over the dropdown closes it and starts a pan from
        // there, and a stale position made the view jump by the distance
        // the cursor had travelled meanwhile (#5098).
        if self.ribbon.open_dropdown.is_some() || self.colors.color_picker.is_some() {
            let i = self.active_tab;
            self.tabs[i].scene.selection.borrow_mut().input.last_move_pos = Some(p);
            return Task::none();
        }
        let i = self.active_tab;
        let perf_move = crate::perf::enabled();
        let move_started = Instant::now();
        self.tabs[i].measurement.live_visible = true;
        self.tabs[i].scene.selection.borrow_mut().input.pointer_away = false;
        // Geometry Cleanup: a marker under the pointer opens its menu.
        self.geometry_cleanup_pointer(i, p);
        self.nav_pointer_moved(i, p);
        if let Some(task) = self.start_drag_move(i, p) {
            return Task::batch([task, self.on_viewport_move(p)]);
        }
        self.constraint_ui.constraint_glyph_tooltip = None;
        self.hover_constraint_glyph(i, p);
        self.refresh_ducs_face_highlight(i, p);
        if self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.selection_options().and_then(|c| c.selection_path()).is_some())
        {
            let world = self.cursor_world_at(i, p);
            self.refresh_path_selection_preview(i, world);
        }
        // Modifier-driven selection must be known before cursor_plane/axis and
        // drafting constraints are read, not merely before the final callback.
        self.push_modifier_keys_to_cmd(i);
        self.drop_left_areas(i, p);
        let pre_grip_ms = crate::perf::elapsed_ms(perf_move.then_some(move_started));

        // UCS icon grip drag: map the cursor onto the UCS plane and
        // slide the origin / rotate the axis. Short-circuits pan & snap.
        if let Some(kind) = self.ucs_icon_ui.ucs_grip_drag {
            self.drag_ucs_grip(i, kind, p);
            self.tabs[i]
                .scene
                .selection
                .borrow_mut()
                .input
                .last_move_pos = Some(p);
            return Task::none();
        }

        self.hover_viewcube(i, p);

        let grip_hover_started = perf_move.then(Instant::now);
        self.hover_grips_and_ucs_icon(i, p);
        let grip_hover_ms = crate::perf::elapsed_ms(grip_hover_started);
        self.update_selection_gesture(i, p);
        self.queue_box_selection_preview(i, p);
        let mut sel = self.tabs[i].scene.selection.borrow_mut();

        let (mid_down, mid_last, vp_size) = (
            sel.input.middle_down,
            sel.input.middle_last_pos,
            sel.view.vp_size,
        );
        if mid_down {
            if let Some(last) = mid_last {
                drop(sel);
                return self.drag_view_by_middle_button(i, p, last, vp_size, move_started);
            }
            sel.input.middle_last_pos = Some(p);
        }

        let dragging = sel.input.left_down || sel.input.right_down || sel.input.middle_down;
        let vp_size = sel.view.vp_size;
        drop(sel);

        if let Some(task) = self.move_in_pane(i, p, vp_size, dragging, move_started) {
            return task;
        }

        self.sync_dyn_fields();
        let move_ms = move_started.elapsed().as_secs_f64() * 1000.0;
        if perf_move && move_ms >= 10.0 {
            let mode = if self.tabs[i].active_cmd.is_some() {
                "command"
            } else if self.tabs[i].scene.session.active_viewport.is_some() {
                "MSPACE"
            } else {
                "idle"
            };
            crate::perf_record!(
                "[perf] pointer-move mode={mode:<7} {:>7.1}ms pre_grip={pre_grip_ms:.2}ms grip_hover={grip_hover_ms:.2}ms",
                move_ms,
            );
        }
        Task::none()
    }

    /// Handles a move at the canvas point `p_full` in the pane under it: a
    /// grip drag, the rollover, or the running command's point. Returns the
    /// task of a drag or of a throttled point, which end the move.
    fn move_in_pane(
        &mut self,
        i: usize,
        p_full: Point,
        vp_size: (f32, f32),
        dragging: bool,
        move_started: Instant,
    ) -> Option<Task<Message>> {
        // The active pane already follows the cursor (each pane's own
        // mouse_area focuses it via `PaneMove` → `focus_model_pane`), so
        // the camera + tile bounds used for picking below are already the
        // pane the cursor is in.

        // Tile-relative picking: `p` is the cursor mapped
        // into the active Model tile and `vp_size` becomes the tile's
        // size, so every pick / snap / view_proj below operates in
        // the active pane. `p_full` keeps the canvas-space cursor
        // for screen overlays (cursor marker, snap glyph).
        // Idle moves too: a command started without moving the mouse places
        // its dynamic input here.
        self.tabs[i].last_cursor_screen = p_full;
        // Inside a floating viewport (MSPACE) the active "pane" is the
        // viewport's own screen rectangle and its own camera — the very
        // camera the GPU draws the content with. Routing picking / snap
        // / projection through it makes in-viewport editing behave like
        // the main model view (model coords, no paper round-trip) and
        // track the viewport's pan / zoom / twist exactly.
        let (tile_b, edit_cam) = self.pane_frame(i, vp_size);
        let p = iced::Point {
            x: p_full.x - tile_b.x,
            y: p_full.y - tile_b.y,
        };
        let vp_size = (tile_b.width, tile_b.height);
        let at = PanePointer { p, p_full, tile_b, vp_size };
        self.drag_table_cells(i, p, tile_b, &edit_cam);

        // ── Custom plugin-grip drag (API v11) ────────────────────────────
        // Picking is the native entity-grip path: the UCS drafting plane,
        // object/grid snap, OTRACK, ortho/polar and Shift axis lock all feed
        // the same Snapper and the visible snap_result marker. The declared
        // custom axis remains a hard constraint, including native projection
        // of an acquired object point onto that axis.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(active) = self.tabs[i].active_plugin_grip.clone() {
            return Some(self.drag_plugin_grip(i, at, &edit_cam, active));
        }

        // ── Grip drag ─────────────────────────────────────────────
        if let Some(grip) = self.tabs[i].active_grip.clone() {
            return Some(self.drag_entity_grip(i, at, &edit_cam, grip));
        }

        // Keep the coordinate readout live on every move, even with no
        // active command. When a command is running the snap path below
        // overwrites this with the snapped point.
        {
            let bounds = iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: vp_size.0,
                height: vp_size.1,
            };
            let world = self.cursor_model_point(i, &edit_cam, p, bounds);
            self.tabs[i].last_cursor_world = world;
        }

        // A pending client pick (`getpoint` or `user_select`) is a command-grade
        // pick without a command: run the object-snap engine here too, so the
        // snap marker shows while the person aims. `getpoint` answers with the
        // snapped point (`on_viewport_left_press` resolves from
        // `last_cursor_world`); for `user_select` the marker is aiming feedback
        // — the click still selects the entity under the cursor. Inputs mirror
        // the command snap path below; OTRACK/polar/axis locks stay command-only.
        if self.tabs[i].active_cmd.is_none() && self.client_pick_pending(i) {
            self.snap_client_pick(i, at, &edit_cam);
        }

        let deferred_command_hover = self.restart_rollover_rest(i, p, vp_size, dragging);
        // The quad cursor menu's hover dwell (docs/quad-menu.md §3.4) rides
        // the same settled-rollover machinery: a move restarts nothing on its
        // own clock (the set-hover step sees the live rollover highlight), a
        // quad already open closes once the cursor drifts or leaves the
        // entity. `rest_ms = 0`: the cursor only just moved.
        self.quad_hover_step(i, p, 0);
        self.rollover_move(i);

        // Throttle: while a plain point pick is active and the cursor is still
        // settling, defer the full snap pass to SnapDwellTick. Keep discrete
        // features, Nearest, and bounded geometric Intersection live so the
        // marker and rubber band can still attach while moving.
        // Entity/structure/tangent picks, selection windows, grid snap,
        // active tracking/parallel guides, explicit angle overrides, active
        // Shift axis locks, and custom command cursor axes take the full pass
        // below to preserve their authoritative constraint resolution. Ortho
        // and Polar constraints take the fast path when none of those special
        // constraints are active.
        let fast_point = self.plain_point_preview_allowed(i, edit_cam.is_some());
        if fast_point && self.snap_ui.snap_dwell.is_some() {
            return Some(self.move_plain_point(i, at, &edit_cam));
        }
        // Command finished between the last move and now — clear any stale
        // deferred snap so the next command starts with a clean slate.
        if self.tabs[i].active_cmd.is_none() {
            self.snap_ui.snap_dwell = None;
        }

        if self.tabs[i].active_cmd.is_some() {
            self.move_command_point(
                i,
                at,
                &edit_cam,
                CommandMove { dragging, deferred_command_hover, fast_point, move_started },
            );
        } else if !self.client_pick_pending(i) {
            // Idle (no command, no pending client pick): the snap marker is
            // command-only, so clear it — a pending client pick keeps the
            // marker its move-time snap block above computed.
            self.tabs[i].snap_result = None;
        }
        None
    }

    /// Rollover highlight: when idle (no active command, no
    /// drag), defer the pick until the cursor stops. The full
    /// pick (wires + hatches + block hatches + shaded meshes) is
    /// O(N) per frame and stalls the cursor on large drawings,
    /// so each move resets the dwell timer — `HoverDwellTick` runs the hit-test only
    /// once the cursor has been still for `HOVER_DWELL_MS`. Returns whether the
    /// running command takes its hover from that pick too.
    fn restart_rollover_rest(&mut self, i: usize, p: Point, vp_size: (f32, f32), dragging: bool) -> bool {
        let is_gathering_cmd = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|c| c.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()));
        let deferred_command_hover = self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            command.needs_entity_pick() && command.presspull().is_some_and(|c| c.entity_pick_deferred_hover())
        });
        if !dragging
            && !self.editing_text_without_pick(i)
            && (self.tabs[i].active_cmd.is_none() || deferred_command_hover || is_gathering_cmd)
        {
            // Keep the previous highlight: the throttled moving pick
            // (`hover_pick_due`) replaces it while the cursor travels.
            // A cursor move is the strongest "the pick's inputs changed"
            // signal for the quad dwell poll: bump the move count first so
            // the recorded (or pending) settled pick is disqualified.
            self.pointer_pulses.hover_move_seq += 1;
            self.pointer_pulses.hover_dwell = Some(crate::app::HoverDwell {
                last_move_at: Instant::now(),
                point: p,
                tile_size: vp_size,
                tab: i,
                camera_generation: self.tabs[i].scene.epochs.camera_generation,
            });
        } else {
            // Suppress the rollover during a command or a drag.
            self.tabs[i].scene.set_hover_highlight(None);
            self.pointer_pulses.hover_dwell = None;
        }
        deferred_command_hover
    }

    /// Lights the grip, or the UCS icon, under the canvas point `p`.
    fn hover_grips_and_ucs_icon(&mut self, i: usize, p: Point) {
        let (svw, svh) = self.tabs[i].scene.selection.borrow().view.vp_size;
        let navigating = self.tabs[i].scene.selection.borrow().input.middle_down;
        if navigating {
            self.clear_navigation_hover(i);
        } else {
            // Multi-functional grip hover: detect cursor sitting on a
            // selected entity's grip and, after a dwell, open the
            // popup menu. See scene::model::object::GripMenuItem.
            self.update_grip_hover(i, p);

            // UCS icon hover highlight (suppressed mid grip-drag).
            self.ucs_icon_ui.ucs_icon_hover = self.ucs_icon_ui.ucs_grip_drag.is_none()
                && !self.custom_block_grip_at_cursor(i, p, svw, svh)
                && self
                    .ucs_icon_hit_info(i, svw, svh)
                    .map(|h| over_ucs_icon(p, &h))
                    .unwrap_or(false);
        }
    }

    /// Keep the ViewCube hover in sync as the cursor leaves the
    /// hit-area overlay and moves over the rest of the viewport.
    /// `hover_id` returns None outside the cube box, which clears
    /// any stale highlight from the previous `CursorMoved`.
    fn hover_viewcube(&mut self, i: usize, p: Point) {
        let (svw, svh) = self.tabs[i].scene.selection.borrow().view.vp_size;
        let cube_tile = match self.tabs[i]
            .scene
            .session.active_viewport
            .and_then(|h| self.tabs[i].scene.viewport_screen_rect(h, (svw, svh)))
        {
            Some(rect) => rect,
            None => self.tabs[i].scene.active_model_tile_bounds(svw, svh),
        };
        let cam_rot = self.tabs[i].scene.active_view_rotation_mat();
        self.tabs[i].scene.view_state.viewcube_hover.set(hover_id(
            p.x - cube_tile.x,
            p.y - cube_tile.y,
            cube_tile.width,
            cube_tile.height,
            cam_rot,
            VIEWCUBE_PX,
        ));
        self.tabs[i].scene.view_state.viewcube_opacity.set(
            crate::scene::pipeline::viewcube::viewcube_opacity(
                p.x - cube_tile.x,
                p.y - cube_tile.y,
                cube_tile.width,
                self.prefs.navvcube_opacity,
            ),
        );
    }

    /// Lights the objects of the constraint glyph under the canvas point `p`.
    fn hover_constraint_glyph(&mut self, i: usize, p: Point) {
        if self.tabs[i].active_cmd.is_none() {
            let constraint_hover = self
                .constraint_glyph_under(i, p)
                .map(|(_, references)| references)
                .unwrap_or_default();
            self.tabs[i]
                .scene
                .set_constraint_hover_highlights(&constraint_hover);
        } else {
            // Constraint pills are not command targets: command clicks resolve
            // through the command's own picker. Avoid rebuilding the glyph
            // placement cache key (which scans selection/visibility sets) on
            // every pointer event while drawing, and clear any idle hover once.
            self.tabs[i].scene.set_constraint_hover_highlights(&[]);
        }
    }

    /// Object snap for a pick that a plugin or another client waits for.
    fn snap_client_pick(
        &mut self,
        i: usize,
        at: PanePointer,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
    ) {
        let PanePointer { p, vp_size, .. } = at;
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: vp_size.0,
            height: vp_size.1,
        };
        let cursor_world = self.cursor_model_point(i, edit_cam, p, bounds);
        let (view_rot, eye, grid_spacing) = self.pane_projection(i, edit_cam, bounds);
        self.snapper.grid_spacing = grid_spacing;
        let all_wires = self.pane_wires(i, edit_cam, bounds);
        let snap_candidates = self.tabs[i].scene.interaction_candidates_near(
            all_wires,
            cursor_world,
            view_rot,
            eye,
            bounds,
            self.snapper.osnap_radius_px,
        );
        let (go, gr) = self.drafting_grid_basis(i);
        self.sync_osnap_z_plane(i, view_rot);
        let snap_hit = self.snapper.snap_stable(
            cursor_world,
            p,
            &snap_candidates,
            view_rot,
            eye,
            bounds,
            go,
            gr,
            None,
            self.tabs[i].snap_result,
        );
        self.tabs[i].snap_result = snap_hit;
        self.tabs[i].last_cursor_world = snap_hit.map(|hit| hit.world).unwrap_or(cursor_world);
    }

}

/// A copy of a fill moved rigidly by `d`. The pattern and gradient are laid
/// out relative to `world_origin`, so they ride along with the boundary.
fn translated_hatch_model(
    model: &crate::scene::model::hatch_model::HatchModel,
    d: glam::DVec3,
) -> crate::scene::model::hatch_model::HatchModel {
    let mut moved = model.clone();
    moved.world_origin = [model.world_origin[0] + d.x, model.world_origin[1] + d.y];
    if let Some(origin) = moved.pattern_origin.as_mut() {
        origin[0] += d.x;
        origin[1] += d.y;
    }
    if let Some(plane) = moved.fill_plane.as_mut() {
        plane.origin[0] += d.x;
        plane.origin[1] += d.y;
        plane.origin[2] += d.z;
    }
    if let Some(instance) = moved.render_instance.as_mut() {
        instance.translation[0] += d.x;
        instance.translation[1] += d.y;
        instance.translation[2] += d.z;
    }
    if let Some(boundary) = model.boundary_wcs.as_ref() {
        moved.boundary_wcs = Some(std::sync::Arc::new(
            boundary.iter().map(|p| [p[0] + d.x, p[1] + d.y]).collect(),
        ));
    }
    moved
}
