use super::*;
use super::super::util::*;
use crate::command::result::DocumentEdit;
use crate::ui::messages::SpaceMsg;
use std::ops::ControlFlow;

mod area_select;
mod command_click;
mod press;

/// A click in the pane under the cursor.
struct PaneClick {
    /// The cursor in the pane.
    p: Point,
    /// The cursor on the whole canvas.
    p_full: Point,
    /// Where the pane starts on the canvas.
    offset: Point,
    /// The pane at its own origin.
    bounds: iced::Rectangle,
    /// The camera of the layout viewport that is being edited, if one is.
    edit_cam: Option<crate::scene::view::camera::Camera>,
}

impl OpenCADStudio {
    pub(in crate::app) fn on_viewport_left_press(&mut self) -> Task<Message> {
        self.on_viewport_left_press_at(None)
    }

    pub(in crate::app) fn on_viewport_left_press_at(
        &mut self,
        event: Option<(Point, Instant)>,
    ) -> Task<Message> {
        self.with_entered_viewport_snap_clip(|app| app.press_viewport_pointer(event))
    }

    fn press_viewport_pointer(&mut self, event: Option<(Point, Instant)>) -> Task<Message> {
        let i = self.active_tab;
        let previous_click = self.point_input.layout_click.take();
        // While a plugin dialog belongs to this tab's command, a click on the
        // drawing must not feed that command a point or cancel it. The dialog
        // is a tool window: by the time the drawing is clicked it is parked.
        if self.dialog_open(ModalKind::PluginDialog)
            && self.dialog_target_tab_index() == Some(i)
            && self.tabs[i].active_cmd.is_some()
            && !self.measures_beside(i)
        {
            return Task::none();
        }
        self.tabs[i].measurement.dismiss_result();
        self.block_dialogs.block_palette.pressed = None;
        self.push_modifier_keys_to_cmd(i);
        // A left-click during a command resets the right-click cycle, so
        // the next right-click acts as Enter again rather than opening
        // the context menu.
        self.tabs[i]
            .scene
            .selection
            .borrow_mut()
            .input
            .right_click_entered = false;
        if let Some(task) = self.dismiss_on_press(i) {
            return task;
        }
        let (p, vp_size) = {
            let sel = self.tabs[i].scene.selection.borrow();
            let p = match sel.input.last_move_pos {
                Some(p) => p,
                None => return Task::none(),
            };
            (p, sel.view.vp_size)
        };
        let (vw, vh) = vp_size;
        // A click outside a review note's card folds it away, and does
        // nothing else.
        if self.review_note_card_press(i, p) {
            return Task::none();
        }
        // While a command runs in a layout viewport, a click in another
        // viewport makes that one current and keeps the command going, as
        // Ctrl+R does (#5461).
        if let Some(target) = self.viewport_to_switch_mid_command(i, p, (vw, vh)) {
            self.tabs[i]
                .scene
                .selection
                .borrow_mut()
                .clear_left_selection_gesture();
            self.viewport_switch_keeps_command = true;
            return Task::done(Message::Space(SpaceMsg::EnterViewport(target)));
        }

        if self.tabs[i].active_cmd.is_none() && self.pick_constraint_glyph(i, p) {
            return Task::none();
        }

        if let Some(task) = self.press_with_held_grip(i, p) {
            return task;
        }

        // Interactive navigation tools reuse the middle-button movement path,
        // so no selection/pick logic runs while the left button drives them.
        if self.press_with_navigation_tool(i, p) {
            return Task::none();
        }

        if self.viewcube_under(i, p, (vw, vh)) {
            return Task::none();
        }

        if let Some(task) = self.press_on_sheet(i, p, vp_size, event, previous_click) {
            return task;
        }

        if self.press_on_ucs_icon(i, p, (vw, vh)) {
            return Task::none();
        }

        // Divider resize is handled natively by the input pane_grid
        // (`on_resize`); the active pane already follows the cursor via
        // `focus_model_pane`. So a press here goes straight to picking.

        // From here the click targets the active tile: map the
        // cursor into it and use the tile's size for picking, so
        // grip / selection hit-tests land in the right pane.
        let click = self.pane_click(i, p, (vw, vh));

        if let Some(task) = self.press_in_pane(i, &click) {
            return task;
        }

        // A command step that takes a point or a pick commits on the press,
        // so the cursor moving before the button comes up cannot move it.
        // Selection steps and drag-fence picks still wait for the release.
        let picks_on_press = self.command_picks_on_press();
        // A press on a selected object may become a drag of the selection.
        self.arm_left_press(i, &click);
        if picks_on_press {
            // The command path clears `left_down`, so the real release
            // that follows finds nothing pressed and does nothing.
            return self.on_viewport_left_release();
        }
        self.arm_window_on_press(i, &click, vp_size);
        Task::none()
    }

    /// What a press takes before it can start a selection: grips, links and
    /// parts of objects.
    fn press_in_pane(&mut self, i: usize, click: &PaneClick) -> Option<Task<Message>> {
        // STRETCH: Shift+click an already selected vertex to subtract only
        // that vertex (not its entire entity). Use the same grip hit testing
        // as a normal click, including paper-space and viewport transforms.
        if self.remove_stretch_vertex(i, click) {
            return Some(Task::none());
        }

        // STRETCH: Shift+click on an object (away from its grips) takes the
        // whole object out, which also works where vertices of several
        // objects coincide and a Shift+window would catch them all.
        if self.remove_stretch_object(i, click) {
            return Some(Task::none());
        }

        // Tab or Shift+Space lit a vertex: the click takes it, whatever grip
        // is nearer the cursor.
        if self.tabs[i].active_grip.is_none() {
            if let Some(vertex) = self.lit_cycle_vertex(i) {
                self.take_cycle_vertex(i, vertex, click.p_full);
                return Some(Task::none());
            }
        }

        if self.press_on_grip(i, click) {
            return Some(Task::none());
        }

        // API v11: plugin-declared custom grips engage on press regardless of
        // the selection (always-visible display state). Grips are tested
        // before any wire pick, so a custom grip visually coincident with its
        // own reference-only marker — or any click-through geometry — stays
        // fully hittable and wins the hit.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(task) = self.press_on_plugin_grip(i, click) {
            return Some(task);
        }

        // Navigation, overlays and grips retain priority over document hyperlinks.
        if let Some(task) = self.open_hyperlink_under(i, click) {
            return Some(task);
        }

        // Ctrl+click on a polyline picks the segment or vertex under the
        // cursor; the edit commands then move just that part.
        // SUbobject at a selection prompt picks parts the same way.
        let on_object = match self.press_on_sub_part(i, click) {
            ControlFlow::Break(task) => return Some(task),
            ControlFlow::Continue(on_object) => on_object,
        };

        if let Some(task) = self.press_on_authoring_object(i, click) {
            return Some(task);
        }

        // Ctrl+click on a composite solid picks the solid of it under the
        // cursor — the one the Properties palette and grips then edit.
        if self.pick_solid_operand(i, click) {
            return Some(Task::none());
        }

        // Ctrl+click on any other solid, surface, region or mesh picks the
        // face, edge or vertex under the cursor; only that part is selected
        // and glows. In empty space it picks the closed area there.
        if let Some(task) = self.press_on_body_part(i, click, on_object) {
            return Some(task);
        }
        None
    }

    /// The camera that draws the pane of `click`.
    fn click_view(&self, i: usize, click: &PaneClick) -> PaneView {
        let bounds = click.bounds;
        let (view_rot, eye) = match &click.edit_cam {
            Some(cam) => (cam.view_proj_rte(bounds), cam.eye()),
            None => {
                let cam = self.tabs[i].scene.view_state.camera.borrow();
                (cam.view_proj_rte(bounds), cam.eye())
            }
        };
        PaneView { bounds, view_rot, eye }
    }

    /// Maps a cursor on the canvas into the pane that is being edited.
    fn pane_click(&self, i: usize, p: Point, (vw, vh): (f32, f32)) -> PaneClick {
        let p_full = p;
        // Inside a floating viewport the pane is the viewport's own rect
        // + camera (matches the GPU); otherwise the active model tile.
        let (tile_b, edit_cam) = self.pane_frame(i, (vw, vh));
        let p = iced::Point {
            x: p_full.x - tile_b.x,
            y: p_full.y - tile_b.y,
        };
        let (vw, vh) = (tile_b.width, tile_b.height);
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: vw,
            height: vh,
        };
        PaneClick { p, p_full, offset: Point::new(tile_b.x, tile_b.y), bounds, edit_cam }
    }

    /// The layout viewport a click at `p` (canvas pixels) moves to while a
    /// command runs in model space through another one: none when the
    /// click lands on the current viewport, or a selection window is open.
    pub(in crate::app) fn viewport_to_switch_mid_command(
        &self,
        i: usize,
        p: Point,
        canvas: (f32, f32),
    ) -> Option<document::Handle> {
        let tab = &self.tabs[i];
        if tab.active_cmd.is_none() || tab.scene.session.current_layout == "Model" {
            return None;
        }
        let current = tab.scene.session.active_viewport?;
        if tab.scene.selection.borrow().gesture.box_anchor.is_some() {
            return None;
        }
        let inside_current = tab
            .scene
            .viewport_screen_rect(current, canvas)
            .is_some_and(|r| p.x >= r.x && p.x <= r.x + r.width && p.y >= r.y && p.y <= r.y + r.height);
        if inside_current {
            return None;
        }
        tab.scene
            .viewport_at_screen_point(p.x, p.y, canvas)
            .filter(|target| *target != current)
    }

    /// Whether a plugin-declared grip is under the tile point `p`. Such a
    /// grip wins the press over an entity grip at the same place: a plugin
    /// declares it there to give that point its own drag, such as moving one
    /// end of a block that stands for a straight element, where the entity
    /// grip would move the whole block.
    fn plugin_grip_under(&self, i: usize, p: Point) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.tabs[i].active_plugin_grip.is_none() && self.hit_plugin_grip(i, p).is_some()
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (i, p);
            false
        }
    }

    fn arm_click_selection_window(&mut self, i: usize, anchor: Point, world: glam::DVec3) {
        let mut sel = self.tabs[i].scene.selection.borrow_mut();
        // The overlay uses canvas coordinates, and the world anchor lets a
        // pan or zoom reproject the first corner.
        sel.gesture.box_anchor = Some(anchor);
        sel.gesture.box_current = Some(anchor);
        sel.gesture.box_anchor_world = Some(world);
        if !sel.gesture.box_crossing_locked {
            sel.gesture.box_crossing = false;
        }
        drop(sel);
        self.push_box_corner_prompt();
    }

    fn prepare_empty_selection_click(&mut self, i: usize, selection_pick_add: bool) {
        if selection_pick_add || self.keys.shift_down {
            return;
        }
        // PICKADD 0 drops the old selection on an empty click.
        if let Some(command) = self.tabs[i].active_cmd.as_mut() {
            if let Some(markers) = command.selection_markers_mut() { markers.clear_selection_markers() }
        }
        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].last_crossing_window = None;
        self.queue_properties_refresh(i);
    }

    pub(in crate::app) fn on_viewport_left_release(&mut self) -> Task<Message> {
        let task = self.with_entered_viewport_snap_clip(Self::release_viewport_pointer);
        self.note_recorded_selection();
        task
    }

    /// Whether a click at `p` now is the second click of a double-click
    /// in the Model tab: within 400 ms and 8 pixels of the last click.
    pub(in crate::app) fn is_second_model_click(&self, p: Point, now: Instant) -> bool {
        self.point_input
            .last_vp_click_time
            .map(|t| {
                let dt = now.duration_since(t).as_millis();
                let last = self.point_input.last_vp_click_pos.unwrap_or(p);
                let d = (p.x - last.x).hypot(p.y - last.y);
                dt < 400 && d < 8.0
            })
            .unwrap_or(false)
    }

    fn release_viewport_pointer(&mut self) -> Task<Message> {
        let i = self.active_tab;
        if crate::perf::enabled() {
            let sel = self.tabs[i].scene.selection.borrow();
            crate::perf_record_diagnostic!(
                "[perf] viewport-release left_down={} anchor={:?} dragging={}",
                sel.input.left_down,
                sel.gesture.box_anchor,
                sel.input.left_dragging,
            );
        }
        // A click fires after the cursor has settled — clear any pending
        // deferred snap so the release's own snap runs at full fidelity.
        self.snap_ui.snap_dwell = None;
        self.pointer_pulses.box_preview_pending = None;
        self.pointer_pulses.box_preview_due = None;
        let first_window_release = self.tabs[i].scene.selection.borrow().input.click_window_first_press;
        let box_preview = self.end_box_preview(i, first_window_release);
        // A block dragged from the Blocks palette lands here.
        if let Some(item) = self.take_block_drop() {
            return self.drop_block(item);
        }
        // A dragged selection drops where the button comes up: the release
        // is the MOVE / COPY destination click, and a COPY places one copy.
        if let Some((_, true)) = self.point_input.drag_move.take() {
            return self.drop_dragged_selection(i);
        }
        self.push_modifier_keys_to_cmd(i);
        if let Some(command) = self.tabs[i].active_cmd.as_mut() {
            if command.stretch_edit_mut().is_some_and(|c| c.consume_stretch_remove_release()) {
                self.tabs[i]
                    .scene
                    .selection
                    .borrow_mut()
                    .clear_left_selection_gesture();
                return Task::none();
            }
        }

        // Navigation mode: end this drag but keep the tool armed for the next
        // left drag (exit is Esc / another command). Mirror of the press.
        if self.tabs[i].orbit_mode || self.tabs[i].pan_mode || self.tabs[i].zoom_dynamic_mode {
            return self.end_navigation_drag(i);
        }

        // Commit a UCS icon grip drag: persist the new UCS so it
        // round-trips, and clear the lingering press state. In BEDIT this
        // rebases only the block; elsewhere it writes the model/viewport UCS.
        if self.ucs_icon_ui.ucs_grip_drag.take().is_some() {
            self.end_ucs_grip_drag(i);
            return Task::none();
        }

        let Some((p, is_click, is_down)) = self.release_position(i) else {
            return Task::none();
        };
        if let Some(first) = &mut self.point_input.layout_click {
            first.released = is_click && is_down;
        }

        #[cfg(not(target_arch = "wasm32"))]
        if self.tabs[i].active_plugin_grip.is_some() {
            return self.release_plugin_grip(i, p);
        }

        if let Some(task) = self.release_held_grip(i, p, is_click) {
            return task;
        }

        // Map the release point into the active Model tile so the
        // click's pick / on_point / selection use the active pane's
        // camera + bounds.
        let canvas_sz = self.tabs[i].scene.selection.borrow().view.vp_size;
        let click = self.pane_click(i, p, canvas_sz);

        let is_gathering = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()))
            .unwrap_or(false);
        let selection_box_active = self.tabs[i]
            .scene
            .selection
            .borrow()
            .gesture
            .box_anchor
            .is_some();

        if is_down
            && is_click
            && self.tabs[i].active_cmd.is_some()
            && !is_gathering
            && !selection_box_active
        {
            return self.click_command(i, &click);
        }

        let release = self.selection_release(i, &click, is_click, is_gathering, box_preview);

        // VPAREAS: the second click of a double-click on a viewport area
        // opens its layout. Read before the selection window: the first
        // click on empty space armed one, and this release would complete it
        // and never reach the double-click edit below.
        if is_click && is_down {
            if let Some(task) =
                self.double_click_viewport_area_on_empty(i, click.p, &click.edit_cam, click.bounds)
            {
                return task;
            }
        }

        let selection = &self.tabs[i].scene.session.selection_set;
        let selection_before = (selection.membership_generation, selection.selected.len());
        let mut selection_just_completed = false;

        if first_window_release {
            // The first press set the anchor. Keep the box and its live corner
            // armed across mouse-up; only the next click commits it in mode 0.
            self.prepare_empty_selection_click(i, release.pick_add);
            self.tabs[i].scene.selection.borrow_mut().input.clear_left_buttons();
        } else if release.is_down {
            selection_just_completed = match self.release_selection(i, &click, &release) {
                ControlFlow::Break(task) => return task,
                ControlFlow::Continue(completed) => completed,
            };
        }

        if selection_just_completed {
            self.quick_properties_anchor = click.p_full;
        }

        if is_gathering && selection_just_completed {
            return self.feed_viewport_selection_complete(selection_before);
        }

        // ── Double-click in Model Space: DDEDIT for Text/MText ────
        if is_click
            && is_down
            && (release.box_anchor.is_none() || first_window_release)
            && self.prefs.pick_first
            && self.tabs[i].active_cmd.is_none()
            && self.tabs[i].scene.session.current_layout == "Model"
        {
            if let Some(task) = self.double_click_in_model(i, &click) {
                return task;
            }
        }

        Task::none()
    }

    /// Clears the preview of the selection window and returns its cached hits.
    /// The first click of a window keeps the preview on screen.
    fn end_box_preview(
        &mut self,
        i: usize,
        first_window_release: bool,
    ) -> Option<crate::app::BoxPreviewCache> {
        let box_preview = if first_window_release {
            None
        } else {
            self.pointer_pulses.box_preview_cache.take()
        };
        // The release commits (or restarts) any box; its preview is done. A
        // Fence / polygon being picked keeps its own: the click only adds a
        // vertex where the cursor already stands.
        let path = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.selection_options().and_then(|c| c.selection_path()).is_some());
        if !path && !first_window_release {
            self.tabs[i].scene.set_box_hover_highlights(&[]);
        }
        box_preview
    }

    /// Where the button came up, whether that ends a click, and whether the
    /// button was down.
    fn release_position(&self, i: usize) -> Option<(Point, bool, bool)> {
        let sel = self.tabs[i].scene.selection.borrow();
        let last = sel.input.last_move_pos?;
        let is_click = !sel.input.left_dragging;
        let p = selection_click_position(
            last,
            sel.input.left_press_pos,
            is_click,
            self.tabs[i]
                .active_cmd
                .as_ref()
                .is_none_or(|command| command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())),
        );
        Some((p, is_click, sel.input.left_down))
    }

    /// Drops the selection that the press picked up and dragged.
    fn drop_dragged_selection(&mut self, i: usize) -> Task<Message> {
        {
            // Starting the command reset the press; the drop reads as a
            // click at the cursor.
            let mut sel = self.tabs[i].scene.selection.borrow_mut();
            sel.input.left_down = true;
            sel.input.left_dragging = false;
        }
        let placed = self.on_viewport_left_release();
        let copying = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.name() == "COPY");
        if !copying {
            return placed;
        }
        Task::batch([placed, self.feed_command(crate::command::StepInput::Enter)])
    }

    /// Keeps the coordinate system that the drag of the UCS icon made.
    fn end_ucs_grip_drag(&mut self, i: usize) {
        self.commit_active_ucs_change(i, "UCS");
        self.tabs[i].snap_result = None;
        self.snapper.from_point = None;
        let mut sel = self.tabs[i].scene.selection.borrow_mut();
        sel.input.left_down = false;
        sel.input.left_press_pos = None;
        sel.input.left_dragging = false;
    }

    /// Ends the drag of the orbit, pan or dynamic zoom tool.
    fn end_navigation_drag(&mut self, i: usize) -> Task<Message> {
        let mut sel = self.tabs[i].scene.selection.borrow_mut();
        sel.input.middle_down = false;
        sel.input.middle_last_pos = None;
        sel.orbit.pivot = None;
        sel.gesture.box_anchor = None;
        sel.gesture.box_anchor_world = None;
        sel.gesture.box_current = None;
        sel.gesture.box_crossing_locked = false;
        sel.input.zoom_dir_out = false;
        drop(sel);
        self.arm_hover_after_navigation(i);
        self.refresh_pointer_after_navigation(i)
    }

    /// Custom grips mirror native click-move-click: the engaging bare
    /// click leaves the grip hot; a press-drag release or the next click
    /// settles. The second press first refreshes the event-time point via
    /// the active-grip guard, then this release performs the settle.
    #[cfg(not(target_arch = "wasm32"))]
    fn release_plugin_grip(&mut self, i: usize, p: Point) -> Task<Message> {
        {
            let mut sel = self.tabs[i].scene.selection.borrow_mut();
            sel.clear_left_selection_gesture();
        }
        let engaging_click = self.grip_edit.grip_engage_press.take().is_some_and(|press| {
            let (dx, dy) = (p.x - press.x, p.y - press.y);
            dx * dx + dy * dy <= 12.0 * 12.0
        });
        let moved = self.tabs[i]
            .active_plugin_grip
            .as_ref()
            .is_some_and(|active| active.moved);
        if engaging_click && !moved {
            return Task::none();
        }
        let task = self.settle_plugin_grip_drag();
        self.sync_dyn_fields();
        task
    }

    /// Grip editing: click-move-click (plus legacy press-drag).
    /// The grip engages on press (active_grip set). This release
    /// commits only if the grip has actually moved, or if it was a
    /// press-drag. A bare engaging click (no movement yet) keeps the
    /// grip hot so the user can move the cursor and click again to
    /// place it. Escape cancels (handled elsewhere).
    fn release_held_grip(&mut self, i: usize, p: Point, is_click: bool) -> Option<Task<Message>> {
        if let Some(grip) = self.tabs[i]
            .active_grip
            .clone()
            .filter(|_| self.tabs[i].active_cmd.is_none())
        {
            // Reset mouse state so the lingering press from the engaging
            // click doesn't read as an in-progress drag on later moves.
            {
                let mut sel = self.tabs[i].scene.selection.borrow_mut();
                sel.clear_left_selection_gesture();
            }
            // Grip-menu Base Point: this click re-bases the gesture at the
            // cursor instead of placing anything.
            if self.tabs[i].grip_base_pending {
                self.tabs[i].grip_base_pending = false;
                if let Some(active) = self.tabs[i].active_grip.as_mut() {
                    active.origin_world = active.last_world;
                }
                self.grip_edit.grip_left_start = false;
                return Some(Task::none());
            }
            // The press that picked the grip up, released within the drag
            // threshold, was a click however the hand trembled: stay hot
            // and wait for the placement click.
            let engaging_click = self.grip_edit.grip_engage_press.take().is_some_and(|press| {
                let (dx, dy) = (p.x - press.x, p.y - press.y);
                dx * dx + dy * dy <= 12.0 * 12.0
            });
            if !engaging_click && self.grip_ctrl_one_shot(i).is_some() {
                return Some(self.commit_grip_ctrl_one_shot(i));
            }
            let moved =
                grip.last_world != grip.origin_world || self.grip_edit.grip_left_start;
            if engaging_click || (is_click && !moved) {
                return Some(Task::none());
            }
            return Some(self.commit_active_grip_edit());
        }
        None
    }

    /// Edits the object under the second click of a double-click.
    fn double_click_in_model(&mut self, i: usize, click: &PaneClick) -> Option<Task<Message>> {
        let &PaneClick { p, ref edit_cam, .. } = click;
        let now = Instant::now();
        // A click with a key held picks: it is no part of a double-click,
        // as in a layout.
        let plain = !self.keys.shift_down && !self.keys.ctrl_down && !self.keys.alt_down;
        let is_double_model = plain && self.is_second_model_click(p, now);

        self.point_input.last_vp_click_time = plain.then_some(now);
        self.point_input.last_vp_click_pos = Some(p);

        if is_double_model {
            let (vw, vh) = self.tabs[i].scene.selection.borrow().view.vp_size;
            let bounds = iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: vw,
                height: vh,
            };
            if let Some(task) = self.double_click_edit(i, p, edit_cam, bounds) {
                return Some(task);
            }
            if let Some(task) = self.double_click_viewport_area(i, p, edit_cam, bounds) {
                return Some(task);
            }
        }
        None
    }
}
