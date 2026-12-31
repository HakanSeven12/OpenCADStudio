//! The pointer in the drawing area and around it: viewport and pane input (handled together, as whole messages, since a press or release reaches both), the ViewCube, render modes, model and paper space, snaps, polar angles, grips and selection.

use super::*;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::ViewportMsg;
use crate::ui::messages::PaneMsg;
use crate::ui::messages::ViewCubeMsg;
use crate::ui::messages::RenderMenuMsg;
use crate::ui::messages::SpaceMsg;
use crate::ui::messages::SnapMsg;
use crate::ui::messages::PolarCustomMsg;
use crate::ui::messages::GripMsg;
use crate::ui::messages::SelectionMsg;
use crate::ui::messages::SelectionEditMsg;
use crate::ui::popup::cycle_popup::SelectionCycleMsg;
use crate::ui::messages::SelectSimilarSettingsMsg;

// ── pointer ──
// The pointer in the drawing area and its panes: `ViewportMsg` and `PaneMsg`. The two share arms (a press or release reaches both), so they are handled together, as whole messages.

impl OpenCADStudio {
    pub(super) fn update_pointer(&mut self, msg: Message) -> Task<Message> {
        match msg {
            // A multi-finger gesture owns the pointer while it runs.
            Message::Viewport(ViewportMsg::Move(_))
            | Message::Viewport(ViewportMsg::LeftPressAt(_))
            | Message::Viewport(ViewportMsg::LayoutPressAt { .. })
            | Message::Viewport(ViewportMsg::LeftPress)
            | Message::Viewport(ViewportMsg::LeftRelease)
            | Message::Pane(PaneMsg::Move(..))
            | Message::Pane(PaneMsg::Press(_))
            | Message::Pane(PaneMsg::PressAt(..))
            | Message::Pane(PaneMsg::Release(_))
                if self.nav_input.touch.active() =>
            {
                Task::none()
            }

            // With the list of matches open at the cursor, a click in the
            // drawing closes the list and picks nothing. Its release finds no
            // press to end.
            Message::Viewport(ViewportMsg::LeftPressAt(_))
            | Message::Viewport(ViewportMsg::LayoutPressAt { .. })
            | Message::Viewport(ViewportMsg::LeftPress)
            | Message::Pane(PaneMsg::Press(_))
            | Message::Pane(PaneMsg::PressAt(..))
                if !self.nav_input.nav_replay && self.cursor_list_open() =>
            {
                self.command_line.close_cursor_list();
                Task::none()
            }

            // The navigation style may take a left or right press (and its
            // release) for a view drag; otherwise it runs its normal path.
            message @ (Message::Viewport(ViewportMsg::LeftPressAt(_))
            | Message::Viewport(ViewportMsg::LayoutPressAt { .. })
            | Message::Viewport(ViewportMsg::LeftPress)
            | Message::Pane(PaneMsg::Press(_))
            | Message::Pane(PaneMsg::PressAt(..)))
                if !self.nav_input.nav_replay =>
            {
                match self.nav_press(true, &message) {
                    Some(task) => task,
                    None => self.update_navigation_passthrough(message),
                }
            }
            message @ (Message::Viewport(ViewportMsg::LeftRelease) | Message::Pane(PaneMsg::Release(_)))
                if !self.nav_input.nav_replay =>
            {
                match self.nav_release(true) {
                    Some(task) => task,
                    None => self.update_navigation_passthrough(message),
                }
            }
            Message::Viewport(ViewportMsg::RightPress) if !self.nav_input.nav_replay => {
                match self.nav_press(false, &Message::Viewport(ViewportMsg::RightPress)) {
                    Some(task) => task,
                    None => self.update_navigation_passthrough(Message::Viewport(ViewportMsg::RightPress)),
                }
            }
            Message::Viewport(ViewportMsg::RightRelease) if !self.nav_input.nav_replay => match self.nav_release(false) {
                Some(task) => task,
                None => self.update_navigation_passthrough(Message::Viewport(ViewportMsg::RightRelease)),
            },

            Message::Viewport(ViewportMsg::Move(p)) => self.on_pointer_move_coalesced(p),

            Message::Viewport(ViewportMsg::Exit) => self.on_viewport_exit(),

            // ── Per-pane Model viewport ───────────────────────────────────
            Message::Pane(PaneMsg::Resized(ev)) => self.on_pane_resized(ev),
            Message::Pane(PaneMsg::Clicked(pane)) => self.on_pane_clicked(pane),
            Message::Pane(PaneMsg::Dragged(ev)) => self.on_pane_dragged(ev),
            Message::Pane(PaneMsg::Move(idx, local)) => {
                if self.colors.color_picker.is_some() {
                    return Task::none();
                }
                let p = self.pane_canvas_point(idx, local);
                // While dragging a pane, just track the cursor (no focus swap or
                // snap) so the drop target reads cleanly.
                if self.layout_ui.pane_move_from.is_some() {
                    let mut sel = self.tabs[self.active_tab].scene.selection.borrow_mut();
                    sel.input.last_move_pos = Some(p);
                    sel.input.pointer_away = false;
                    return Task::none();
                }
                self.focus_model_pane(idx);
                self.on_pointer_move_coalesced(p)
            }
            Message::Viewport(ViewportMsg::HighlightToggle) => {
                let on = !self.theme.model_space.viewport_hover_highlight;
                self.theme.model_space.viewport_hover_highlight = on;
                self.command_line
                    .push_info(&format!("VPHIGHLIGHT = {}", on as u8));
                self.persist_settings_if_changed();
                Task::none()
            }
            Message::Viewport(ViewportMsg::HighlightOpacity(op)) => {
                let op = op.min(100);
                if op != self.theme.model_space.viewport_hover_opacity {
                    self.theme.model_space.viewport_hover_opacity = op;
                    // No echo: a wheel spin is many steps, and the chip's
                    // tooltip and the outline itself show the value.
                    self.persist_settings_if_changed();
                }
                Task::none()
            }
            Message::Viewport(ViewportMsg::OutlineSwitchHover(on)) => {
                self.outline_switch_hover = on;
                Task::none()
            }
            Message::Pane(PaneMsg::MoveStart) => {
                let i = self.active_tab;
                self.layout_ui.pane_move_from = Some(self.tabs[i].scene.view_state.active_model_tile.get());
                Task::none()
            }
            Message::Pane(PaneMsg::PressAt(idx, local)) => {
                self.layout_ui.pane_move_from = None;
                self.focus_model_pane(idx);
                self.follow_clicked_view(idx);
                let position = self.pane_canvas_point(idx, local);
                self.update(Message::Viewport(ViewportMsg::LeftPressAt(position)))
            }
            Message::Pane(PaneMsg::Press(idx)) => {
                // A click-away into the drawing area re-syncs the active-row
                // highlight against real focus before the pick runs.
                // The press takes the focus from a Properties field: what was typed
                // there is applied before the pick can change the selection.
                let applied = Task::batch([self.rollover_press_beside(), self.commit_active_prop_field()]);
                let sweep = Task::batch([applied, self.sync_active_field_if_any()]);
                // A fresh press ends any stale (un-dropped) pane move.
                self.layout_ui.pane_move_from = None;
                self.focus_model_pane(idx);
                self.follow_clicked_view(idx);
                Task::batch(vec![sweep, self.on_viewport_left_press()])
            }
            Message::Pane(PaneMsg::Release(idx)) => {
                // Finishing a pane-move drag: swap the source pane with the one
                // released over, instead of the normal release handling.
                if let Some(from) = self.layout_ui.pane_move_from.take() {
                    let i = self.active_tab;
                    self.tabs[i].scene.swap_model_panes(from, idx);
                    self.tabs[i].scene.epochs.camera_generation += 1;
                    return Task::none();
                }
                self.focus_model_pane(idx);
                self.on_viewport_left_release()
            }
            Message::Pane(PaneMsg::RightPress(idx)) => {
                self.focus_model_pane(idx);
                self.update(Message::Viewport(ViewportMsg::RightPress))
            }
            Message::Pane(PaneMsg::RightRelease(idx)) => {
                self.focus_model_pane(idx);
                self.update(Message::Viewport(ViewportMsg::RightRelease))
            }
            Message::Pane(PaneMsg::MiddlePress(idx)) => {
                self.focus_model_pane(idx);
                self.update(Message::Viewport(ViewportMsg::MiddlePress))
            }
            Message::Pane(PaneMsg::MiddleRelease(idx)) => {
                self.focus_model_pane(idx);
                self.update(Message::Viewport(ViewportMsg::MiddleRelease))
            }
            Message::Pane(PaneMsg::Scroll(idx, d)) => {
                self.focus_model_pane(idx);
                self.update(Message::Viewport(ViewportMsg::Scroll(d)))
            }

            Message::Viewport(
                ViewportMsg::LeftPressAt(position) | ViewportMsg::LayoutPressAt { position, .. },
            ) => {
                let layout_press = match msg {
                    Message::Viewport(ViewportMsg::LayoutPressAt { window_position, time, .. }) => {
                        Some((window_position, time))
                    }
                    _ => None,
                };
                // Use the pointer location captured by the actual button
                // event. The last hover can lag behind fast cursor motion,
                // particularly while expensive OSNAP/OTRACK previews run.
                self.snap_ui.snap_dwell = None;
                // Clicking the drawing ends the walk list's claim on the arrow
                // keys; the pallet stays open and keeps its selection.
                self.layer_walk_lost_focus();
                let tab = &self.tabs[self.active_tab];
                // Ordinary selection does not consume a snapped point. Running
                // ViewportMove here repeated the full snap/hover query at click
                // time, even though the selection handlers pick from the exact
                // screen position themselves. Keep command picks on the full
                // path unless they use the existing lightweight point-pick path.
                let plain_selection_press = tab.active_cmd.is_none()
                    && tab.active_grip.is_none()
                    && !tab.orbit_mode
                    && !tab.pan_mode
                    && !tab.zoom_dynamic_mode;
                // A point command resolves snapping and Dynamic UCS from this
                // exact press in on_viewport_left_release. Running a full move
                // pass first would repeat the dense-scene snap before the click.
                let press_move_started = crate::perf::enabled().then(Instant::now);
                let (moved, cursor_path) = if plain_selection_press {
                    self.set_cursor_for_press(position);
                    (Task::none(), "selection-projection")
                } else if self.command_picks_on_press()
                    && tab.active_cmd.as_ref().is_some_and(|command| {
                        !command.needs_entity_pick() && !command.object_point_pick().is_some_and(|c| c.needs_structure_point_pick())
                    })
                    && tab.active_grip.is_none()
                    && !tab.orbit_mode
                    && !tab.pan_mode
                    && !tab.zoom_dynamic_mode
                {
                    self.set_cursor_for_press(position);
                    (Task::none(), "point-projection")
                } else {
                    (self.on_viewport_move(position), "full-move")
                };
                let press_move_ms = crate::perf::elapsed_ms(press_move_started);
                if press_move_ms >= 1.0 {
                    crate::perf_record!(
                        "[perf] pointer-press-cursor path={cursor_path} total={press_move_ms:.1}ms"
                    );
                }
                self.palettes.graphic_attributes.open_menu = None;
                // The press takes the focus from a Properties field: what was typed
                // there is applied before the pick can change the selection.
                let applied = Task::batch([self.rollover_press_beside(), self.commit_active_prop_field()]);
                let sweep = Task::batch([applied, self.sync_active_field_if_any()]);
                Task::batch(vec![moved, sweep, self.on_viewport_left_press_at(layout_press)])
            }

            Message::Viewport(ViewportMsg::LeftPress) => {
                self.palettes.graphic_attributes.open_menu = None;
                // The press takes the focus from a Properties field: what was typed
                // there is applied before the pick can change the selection.
                let applied = Task::batch([self.rollover_press_beside(), self.commit_active_prop_field()]);
                let sweep = Task::batch([applied, self.sync_active_field_if_any()]);
                Task::batch(vec![sweep, self.on_viewport_left_press()])
            }

            Message::Viewport(ViewportMsg::LeftRelease) => self.on_viewport_left_release(),
            Message::Viewport(ViewportMsg::LeftReleaseCaptured) => {
                // The press that closed a popup reached the viewport, its
                // release did not: without this the held press turns every
                // later move into a lasso that no click can end.
                let i = self.active_tab;
                let mut sel = self.tabs[i].scene.selection.borrow_mut();
                if sel.input.left_down {
                    sel.clear_left_selection_gesture();
                    drop(sel);
                    self.point_input.drag_move = None;
                }
                Task::none()
            }

            Message::Viewport(ViewportMsg::RightPress) => {
                self.palettes.graphic_attributes.open_menu = None;
                let i = self.active_tab;
                self.tabs[i].measurement.dismiss_result();
                self.ribbon.close_dropdown();
                // Shift/Ctrl+RMB run what the CUI gives them (#3955): as OCS
                // comes, the one-shot snap override menu at the cursor — a
                // snap for just the next point (#337).
                if self.keys.shift_down || self.keys.ctrl_down {
                    if let Some(task) = self.run_mouse_button(crate::ui::cui::mouse::RIGHT) {
                        return task;
                    }
                }
                let mut sel = self.tabs[i].scene.selection.borrow_mut();
                let Some(p) = sel.input.last_move_pos else {
                    return Task::none();
                };
                sel.menu.close();
                sel.input.right_down = true;
                sel.input.right_press_pos = Some(p);
                sel.input.right_press_time = Some(iced::time::Instant::now());
                sel.input.right_last_pos = Some(p);
                sel.input.right_dragging = false;
                drop(sel);
                // A press on a selected object may become a drag of the
                // selection; the drop asks what to do with it (#4062).
                self.point_input.drag_right = true;
                self.point_input.drag_move = (self.tabs[i].active_cmd.is_none()
                    && self.prefs.pick_first
                    && !self.tabs[i].scene.session.selection_set.selected.is_empty()
                    && self.selected_object_at(i, p))
                .then_some((self.tabs[i].last_cursor_world, false));
                Task::none()
            }

            Message::Viewport(ViewportMsg::RightRelease) => {
                let i = self.active_tab;
                let mut sel = self.tabs[i].scene.selection.borrow_mut();
                let Some(click_pos) = sel.input.last_move_pos else {
                    return Task::none();
                };
                if !sel.input.right_down {
                    return Task::none();
                }
                let dropped = self.point_input.drag_right
                    && matches!(self.point_input.drag_move, Some((_, true)));
                if self.point_input.drag_right {
                    self.point_input.drag_move = None;
                }
                if dropped {
                    sel.input.right_down = false;
                    sel.input.right_press_pos = None;
                    sel.input.right_press_time = None;
                    sel.input.right_last_pos = None;
                    sel.input.right_dragging = false;
                    // The release is MOVE's destination click; MOVE hands the
                    // point back as the drop menu's request.
                    sel.input.left_down = true;
                    sel.input.left_dragging = false;
                    sel.input.left_press_pos = None;
                    drop(sel);
                    return self.on_viewport_left_release();
                }
                let was_click = !sel.input.right_dragging;
                // Moved further than a click's tremble.
                let moved = sel.input.right_press_pos.is_some_and(|press| {
                    let (dx, dy) = (click_pos.x - press.x, click_pos.y - press.y);
                    dx * dx + dy * dy > 9.0
                });
                // How long the button was held, for the time-sensitive mode.
                let held_ms = sel
                    .input
                    .right_press_time
                    .map_or(0, |t| t.elapsed().as_millis() as i32);
                sel.input.right_down = false;
                sel.input.right_press_pos = None;
                sel.input.right_press_time = None;
                sel.input.right_last_pos = None;
                sel.input.right_dragging = false;
                sel.orbit.pivot = None;
                if !was_click {
                    return Task::none();
                }
                // A command name (or option keyword / value) typed into the
                // command line but not yet entered runs on right-click, exactly
                // as pressing Enter would. Route through CommandFinalize — the
                // canonical Enter action — so the same MText / grip-popup guards
                // apply and a non-empty line is forwarded to the submit path.
                // Without this the typed text would be swallowed by the context
                // menu (when idle) or the Enter cycle. Every other right-click
                // behaviour below is unchanged and only applies when the command
                // line is empty. Pending text always runs and resets the Enter
                // cycle so the next right-click acts as Enter again.
                if !self.command_line.input.trim().is_empty() {
                    sel.input.right_click_entered = false;
                    drop(sel);
                    return self.update(Message::CommandLine(CommandLineMsg::Finalize));
                }
                // The Quad cursor menu, when it exists, owns the right-click
                // like commercial solutions do (docs/quad-menu.md §3.4): the
                // hovered default command launches, the Selection quad
                // replaces the legacy menu on a selection, the No Selection
                // quad appears in the void — and the legacy path below
                // answers everything else (a command running keeps it
                // entirely).
                drop(sel);
                // A command the user gave the plain right button goes in
                // place of all that, after a click: a drag does nothing.
                if !self.keys.shift_down && !self.keys.ctrl_down {
                    let right = crate::ui::cui::mouse::RIGHT;
                    if moved && self.mouse_button_runs(right) {
                        return Task::none();
                    }
                    if let Some(task) = self.run_mouse_button(right) {
                        return task;
                    }
                }
                if self.prefs.quad && self.tabs[i].active_cmd.is_none() {
                    // The takeover needs the press duration the time-sensitive
                    // modes use below: a quick click launches, a hold opens
                    // the No Selection quad (docs/quad-menu.md §3.4).
                    if let Some(task) = self.quad_right_click_takeover(click_pos, held_ms) {
                        return task;
                    }
                }
                let mut sel = self.tabs[i].scene.selection.borrow_mut();
                // A right-click. What it does is the user's choice (Options →
                // User Preferences, SHORTCUTMENU in commercial solutions):
                //  • Shortcut menu — always open the context menu, whose
                //    default row (Enter / Repeat) sits under the pointer.
                //  • Time-sensitive — a quick click is Enter while a command
                //    runs (repeat the last command when idle); a held click
                //    opens the menu.
                //  • Enter first — while a command is active the first
                //    right-click acts as Enter and a second consecutive one
                //    opens the menu; idle always opens the menu. Any other
                //    interaction — a left-click pick or a new command — resets
                //    that cycle so the next right-click is Enter again.
                let has_cmd = self.tabs[i].active_cmd.is_some();
                let open_menu = match self.prefs.right_click_mode {
                    super::super::settings::RightClickMode::ShortcutMenu => true,
                    super::super::settings::RightClickMode::TimeSensitive => {
                        held_ms >= self.prefs.right_click_hold_ms
                    }
                    super::super::settings::RightClickMode::EnterFirst => {
                        !(has_cmd && !sel.input.right_click_entered)
                    }
                };
                if !open_menu {
                    sel.input.right_click_entered = true;
                    drop(sel);
                    // CommandFinalize is Enter during a command and "repeat
                    // the last command" when idle — exactly the quick
                    // right-click.
                    return self.update(Message::CommandLine(CommandLineMsg::Finalize));
                }
                sel.input.right_click_entered = false;
                sel.menu.open(click_pos);
                drop(sel);
                self.note_object_menus();
                // The notifications above the command line go now, not
                // while the menu is open (#334).
                self.command_line.collapse_overlay_lines();
                // Take the keyboard away from the command-line field so keys
                // reach the menu through the global subscription; the field
                // is re-focused when the menu closes.
                self.unfocus_widgets()
            }

            Message::Viewport(ViewportMsg::MiddlePress) => {
                self.palettes.graphic_attributes.open_menu = None;
                // MBUTTONPAN 0: the middle button runs what the CUI gives it
                // instead of panning: as OCS comes, the snap override menu
                // at the cursor. With Shift or Ctrl and nothing given, it
                // navigates as ever.
                if !self.prefs.mbutton_pan {
                    if let Some(task) = self.run_mouse_button(crate::ui::cui::mouse::MIDDLE) {
                        return task;
                    }
                    if !self.keys.shift_down && !self.keys.ctrl_down {
                        return Task::none();
                    }
                }
                let i = self.active_tab;
                self.nav_resync_held();
                self.nav_input.nav_held.middle = true;
                self.nav_input.nav_drag_by_button = false;
                self.nav_input.nav_middle_press = self.tabs[i].scene.selection.borrow().input.last_move_pos;
                self.on_viewport_middle_press()
            }

            Message::Viewport(ViewportMsg::MiddleRelease) => {
                self.nav_input.nav_held.middle = false;
                self.nav_input.nav_zoom_latched = false;
                let i = self.active_tab;
                // FreeCAD CAD: once the right button is down the orbit goes
                // on without the middle one.
                if self.nav_input.nav_claimed.right
                    && self
                        .prefs.navigation_style
                        .action(
                            self.nav_input.nav_held,
                            self.keys.shift_down,
                            self.keys.ctrl_down,
                            self.keys.alt_down,
                            true,
                        )
                        .is_some()
                {
                    self.nav_input.nav_drag_by_button = true;
                    return Task::none();
                }
                let at = self.tabs[i].scene.selection.borrow().input.last_move_pos;
                let click = matches!(
                    (self.nav_input.nav_middle_press.take(), at),
                    (Some(from), Some(at)) if (at.x - from.x).hypot(at.y - from.y) < 3.0
                );
                if click && self.prefs.navigation_style.middle_click_recenters() {
                    if let Some(at) = at {
                        self.nav_recenter_at(i, at);
                    }
                }
                let mut sel = self.tabs[i].scene.selection.borrow_mut();
                sel.input.middle_down = false;
                sel.input.middle_last_pos = None;
                // End of a Shift+MMB orbit — drop the captured pivot so the next
                // gesture recomputes it against the current selection. (#229)
                sel.orbit.pivot = None;
                drop(sel);
                self.arm_hover_after_navigation(i);
                self.refresh_pointer_after_navigation(i)
            }

            Message::Viewport(ViewportMsg::Scroll(delta)) => self.on_viewport_scroll(delta),

            Message::Viewport(ViewportMsg::Click(viewport)) => self.on_viewport_click(viewport),

            Message::Viewport(ViewportMsg::SyncViewportAnnotationScale) => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    if tab.scene.sync_viewport_annotation_scale() {
                        tab.dirty = true;
                    }
                }
                Task::none()
            }
            // `update_inner` routes only Pane and Viewport messages here.
            other => unreachable!("update_pointer got {other:?}"),
        }
    }
}

// ── view_cube ──
// How the application handles `ViewCubeMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_view_cube(&mut self, msg: ViewCubeMsg) -> Task<Message> {
        match msg {
            // ── Cursor / viewport messages ─────────────────────────────────
            ViewCubeMsg::CursorMoved(p, viewport) => self.on_cursor_moved(p, viewport),
            ViewCubeMsg::Snap(region) => self.on_view_cube_snap(region),
            ViewCubeMsg::SnapWorld(region) => self.on_view_cube_snap_world(region),
            ViewCubeMsg::PlanLock(on) => {
                self.set_plan_lock(on);
                Task::none()
            }
            ViewCubeMsg::Home => {
                let i = self.active_tab;
                self.clear_navigation_hover(i);
                self.tabs[i].scene.remember_current_view();
                let r_ucs = self.tabs[i].scene.cube_mat();
                if self.tabs[i].scene.session.active_viewport.is_some() {
                    self.tabs[i]
                        .scene
                        .mutate_active_viewport_camera(|c| c.home_view(r_ucs));
                } else {
                    self.tabs[i].scene.view_state.camera.borrow_mut().home_view(r_ucs);
                }
                self.tabs[i].scene.epochs.camera_generation += 1;
                self.command_line
                    .push_output(crate::t!("View: Home").as_ref());
                Task::none()
            }
            ViewCubeMsg::Roll(cw) => {
                let i = self.active_tab;
                self.clear_navigation_hover(i);
                self.tabs[i].scene.remember_current_view();
                let ang = if cw {
                    std::f32::consts::FRAC_PI_2
                } else {
                    -std::f32::consts::FRAC_PI_2
                };
                if self.tabs[i].scene.session.active_viewport.is_some() {
                    self.tabs[i]
                        .scene
                        .mutate_active_viewport_camera(|c| c.roll_by(ang));
                } else {
                    self.tabs[i].scene.view_state.camera.borrow_mut().roll_by(ang);
                }
                self.tabs[i].scene.epochs.camera_generation += 1;
                Task::none()
            }
            ViewCubeMsg::Nudge(dir) => {
                use crate::scene::NudgeDir;
                let (horizontal, positive) = match dir {
                    NudgeDir::Up => (false, false),
                    NudgeDir::Down => (false, true),
                    NudgeDir::Left => (true, false),
                    NudgeDir::Right => (true, true),
                };
                let i = self.active_tab;
                self.clear_navigation_hover(i);
                self.tabs[i].scene.remember_current_view();
                if self.tabs[i].scene.session.active_viewport.is_some() {
                    self.tabs[i]
                        .scene
                        .mutate_active_viewport_camera(|c| c.nudge_90(horizontal, positive));
                } else {
                    self.tabs[i]
                        .scene
                        .view_state.camera
                        .borrow_mut()
                        .nudge_90(horizontal, positive);
                }
                self.tabs[i].scene.epochs.camera_generation += 1;
                Task::none()
            }
            ViewCubeMsg::SetViewcubeUcs(name) => {
                let i = self.active_tab;
                let mut changed = false;
                if name.is_empty() || name == "WCS" {
                    self.tabs[i].active_ucs = None;
                    self.command_line
                        .push_output(crate::t!("UCS: World").as_ref());
                    changed = true;
                } else if let Some(named) = self.tabs[i].scene.session.document.ucss.get(&name).cloned() {
                    self.tabs[i].active_ucs = Some(named);
                    self.command_line
                        .push_output(crate::tf!("UCS: {}", name).as_ref());
                    changed = true;
                }
                if changed {
                    self.commit_active_ucs_change(i, "UCS");
                    self.tabs[i].scene.epochs.camera_generation += 1;
                }
                Task::none()
            }
        }
    }
}

// ── render_menu ──
// How the application handles `RenderMenuMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_render_menu(&mut self, msg: RenderMenuMsg) -> Task<Message> {
        match msg {
            RenderMenuMsg::SetRenderMode(mode) => {
                self.render_menu.render_mode_menu_open = false;
                self.render_menu.render_mode_preview = None;
                self.on_set_render_mode(mode)
            }
            RenderMenuMsg::DismissRenderModeMenu => {
                self.render_menu.render_mode_menu_open = false;
                self.render_menu.render_mode_preview = None;
                Task::none()
            }
            RenderMenuMsg::PreviewRenderMode(mode) => {
                if self.render_menu.render_mode_menu_open {
                    self.render_menu.render_mode_preview = Some(mode);
                }
                Task::none()
            }
            RenderMenuMsg::SetProjection(ortho) => {
                use crate::scene::Projection;
                let proj = if ortho {
                    Projection::Orthographic
                } else {
                    Projection::Perspective
                };
                let i = self.active_tab;
                self.tabs[i].scene.set_projection_preserving_frame(proj);
                self.ribbon.set_ortho(ortho);
                self.command_line.push_output(
                    crate::t!(if ortho {
                        "Projection: Orthographic"
                    } else {
                        "Projection: Perspective"
                    })
                    .as_ref(),
                );
                Task::none()
            }
        }
    }
}

// ── space ──
// How the application handles `SpaceMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(in crate::app) fn update_space(&mut self, msg: SpaceMsg) -> Task<Message> {
        match msg {
            SpaceMsg::SplitModelViewport(horizontal) => {
                let i = self.active_tab;
                self.tabs[i].scene.split_active_pane(horizontal);
                self.tabs[i].scene.epochs.camera_generation += 1;
                Task::none()
            }
            SpaceMsg::CloseModelViewport => {
                let i = self.active_tab;
                self.tabs[i].scene.close_active_pane();
                self.tabs[i].scene.epochs.camera_generation += 1;
                self.sync_render_mode_to_active_tile(i);
                self.adopt_view_display(i);
                Task::none()
            }
            SpaceMsg::EnterViewport(handle) => {
                let i = self.active_tab;
                let context_changed = self.tabs[i].scene.session.active_viewport != Some(handle);
                // Ctrl+R and CHSPACE's target choice move within the command.
                let keep_command = std::mem::take(&mut self.viewport_switch_keeps_command)
                    || self.pending.chspace_pending.is_some();
                let cancel_task = if context_changed && !keep_command {
                    self.cancel_active_command_for_space_change()
                } else {
                    Task::none()
                };
                let perf = crate::perf::enabled();
                let total = Instant::now();
                if context_changed {
                    self.tabs[i].scene.clear_preview_wire();
                }
                // Clear paper-space selection before entering model space.
                if !keep_command {
                    self.tabs[i].scene.session.deselect_all();
                }
                self.tabs[i].scene.session.active_viewport = Some(handle);
                // Fold a stale UTM saved view onto the effective (auto-fit)
                // centre so pan/zoom, paper↔model and the display all agree —
                // otherwise the camera auto-fits to the model while the cursor
                // math stays at the origin, jittering as pan toggles the two.
                let phase = Instant::now();
                self.tabs[i].scene.normalize_active_viewport_view();
                let normalize_ms = phase.elapsed().as_secs_f64() * 1000.0;
                // Grid/snap follow the entered viewport.
                let phase = Instant::now();
                self.adopt_view_display(i);
                let display_ms = phase.elapsed().as_secs_f64() * 1000.0;
                // Adopt the entered viewport's own per-viewport UCS.
                let phase = Instant::now();
                self.tabs[i].refresh_active_ucs();
                let ucs_ms = phase.elapsed().as_secs_f64() * 1000.0;
                let phase = Instant::now();
                self.refresh_properties();
                let properties_ms = phase.elapsed().as_secs_f64() * 1000.0;
                // The entered viewport is now the space being walked.
                self.walk_space_changed();
                self.command_line.push_output(crate::t!("MSPACE").as_ref());
                if perf {
                    crate::perf_record!(
                        "[perf] viewport-enter total={:.2}ms normalize={:.2}ms display={:.2}ms ucs={:.2}ms properties={:.2}ms handle={}",
                        total.elapsed().as_secs_f64() * 1000.0,
                        normalize_ms,
                        display_ms,
                        ucs_ms,
                        properties_ms,
                        handle.value(),
                    );
                }
                if context_changed {
                    self.sync_dyn_fields();
                }
                cancel_task
            }
            SpaceMsg::ExitViewport => {
                let i = self.active_tab;
                let context_changed = self.tabs[i].scene.session.active_viewport.is_some();
                let keep_command = std::mem::take(&mut self.viewport_switch_keeps_command);
                let cancel_task = if context_changed && !keep_command {
                    self.cancel_active_command_for_space_change()
                } else {
                    Task::none()
                };
                if context_changed {
                    self.tabs[i].scene.clear_preview_wire();
                }
                // Clear model-space selection before returning to paper space.
                self.tabs[i].scene.session.deselect_all();
                self.tabs[i].scene.session.active_viewport = None;
                // Grid/snap return to the paper sheet's own state.
                self.adopt_view_display(i);
                // Paper space has no UCS — drop the viewport's UCS.
                self.tabs[i].refresh_active_ucs();
                self.refresh_properties();
                // Back on the sheet, the walk follows the space it belongs to.
                self.walk_space_changed();
                self.command_line.push_output(crate::t!("PSPACE").as_ref());
                if context_changed {
                    self.sync_dyn_fields();
                }
                cancel_task
            }
            SpaceMsg::MspaceCommand => {
                let i = self.active_tab;
                if self.tabs[i].scene.session.current_layout == "Model" {
                    self.command_line.push_error(
                        crate::t!("MS is only available in paper space layouts.").as_ref(),
                    );
                    return Task::none();
                }
                if self.tabs[i].scene.session.active_viewport.is_some() {
                    // Already in MSPACE — nothing to do.
                    return Task::none();
                }
                match self.tabs[i].scene.first_user_viewport() {
                    Some(handle) => self.update(Message::Space(SpaceMsg::EnterViewport(handle))),
                    None => {
                        self.command_line
                            .push_error(crate::t!("No viewport found in this layout.").as_ref());
                        Task::none()
                    }
                }
            }
            SpaceMsg::PspaceCommand => self.update(Message::Space(SpaceMsg::ExitViewport)),
        }
    }
}

// ── snap ──
// How the application handles `SnapMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_snap(&mut self, msg: SnapMsg) -> Task<Message> {
        match msg {
            SnapMsg::OverridePick(t) => {
                self.apply_snap_override(crate::snap::SnapOverrideKind::Mode(t));
                Task::none()
            }
            SnapMsg::OverrideNone => {
                self.apply_snap_override(crate::snap::SnapOverrideKind::None);
                Task::none()
            }
            SnapMsg::OverrideTracking | SnapMsg::OverrideTemporaryTracking => {
                let i = self.active_tab;
                self.tabs[i].scene.selection.borrow_mut().menu.close();
                if self.point_modifier_step(i) {
                    if matches!(msg, SnapMsg::OverrideTracking) {
                        self.start_tracking_modifier(i);
                    } else {
                        self.start_temporary_tracking_modifier(i);
                    }
                }
                Task::none()
            }
            SnapMsg::OverrideMtp | SnapMsg::OverrideFrom => {
                let from = matches!(msg, SnapMsg::OverrideFrom);
                self.tabs[self.active_tab]
                    .scene
                    .selection
                    .borrow_mut()
                    .menu
                    .close();
                // Same guard as typed MTP/M2P: point step, not entity pick.
                let i = self.active_tab;
                let allowed = self.tabs[i].active_cmd.as_ref().is_some_and(|c| {
                    (!c.input_kind().wants_text() || c.point_step_accepts_keywords())
                        && !c.needs_entity_pick()
                }) || (!from && self.grip_point_prompt(i));
                if allowed {
                    if from {
                        self.start_from_modifier(i);
                    } else {
                        self.start_mtp_modifier(i);
                    }
                } else {
                    self.command_line.push_info(
                        crate::t!(if from {
                            "FROM needs an active point prompt."
                        } else {
                            "MTP needs an active point prompt."
                        })
                        .as_ref(),
                    );
                }
                Task::none()
            }
            SnapMsg::DwellTick => self.on_snap_dwell_tick(),
            SnapMsg::SelectAll => {
                self.snapper.enable_all();
                Task::none()
            }
            SnapMsg::ClearAll => {
                self.snapper.disable_all();
                Task::none()
            }
            SnapMsg::MarkerColorChanged(value) => {
                self.snap_ui.snap_marker_color_input = value.clone();
                if value.trim().is_empty() {
                    self.prefs.snap_marker_color = None;
                    self.persist_settings_if_changed();
                } else if let Some(rgb) = crate::app::config::parse_hex(&value) {
                    self.prefs.snap_marker_color = Some(rgb);
                    self.persist_settings_if_changed();
                }
                Task::none()
            }
            SnapMsg::MarkerSizeChanged(size) => {
                self.theme.model_space.snap_marker_size = size.clamp(1, 20);
                self.persist_settings_if_changed();
                Task::none()
            }
            // Typed into freely; only committed when it parses, so clearing
            // the field to retype does not snap the crosshair back to zero.
            SnapMsg::AngleInputChanged(value) => {
                self.snap_ui.snap_angle_input = value;
                // In degrees; an angle unit name converts (`50g`).
                if let Some(angle) =
                    crate::entities::common::parse_typed_degrees(&self.snap_ui.snap_angle_input)
                {
                    if angle.is_finite() {
                        self.prefs.snap_angle_deg = (angle as f32).rem_euclid(360.0);
                        self.persist_settings_if_changed();
                    }
                }
                Task::none()
            }
        }
    }
}

// ── polar_custom ──
// How the application handles `PolarCustomMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_polar_custom(&mut self, msg: PolarCustomMsg) -> Task<Message> {
        match msg {
            PolarCustomMsg::Input(s) => {
                self.status_ui.polar_custom_input = s;
                Task::none()
            }
            PolarCustomMsg::SubmitPolarCustom => {
                // Accept any positive angle up to a full turn; ignore garbage.
                // In degrees; an angle unit name converts (`50g`).
                if let Some(v) =
                    crate::entities::common::parse_typed_degrees(&self.status_ui.polar_custom_input)
                        .map(|v| v as f32)
                {
                    if v > 0.0 && v <= 360.0 {
                        self.prefs.polar_increment_deg = v;
                        self.prefs.polar = true;
                        self.drafting_settings.ortho_mode = false;
                    }
                }
                self.status_ui.polar_custom_input.clear();
                self.status_ui.polar_popup_open = false;
                Task::none()
            }
        }
    }
}

// ── grip ──
// How the application handles `GripMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_grip(&mut self, msg: GripMsg) -> Task<Message> {
        match msg {
            GripMsg::DwellTick => {
                let i = self.active_tab;
                // Reuse the move-time logic — `p` is the last cursor
                // position the viewport saw, which is also what the
                // hover state was last set with.
                let p = self.tabs[i]
                    .scene
                    .selection
                    .borrow()
                    .input
                    .last_move_pos
                    .unwrap_or(self.cursor_pos);
                self.update_grip_hover(i, p);
                Task::none()
            }
            GripMsg::MenuPick(idx) => self.on_grip_menu_pick(idx),
            GripMsg::SizeChanged(size) => {
                self.theme.model_space.grip_size = size.clamp(1, 25);
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            GripMsg::ColorChanged(color) => {
                self.theme.model_space.grip_color = color;
                self.theme.model_space.grip_rgb = None;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            GripMsg::HotChanged(color) => {
                self.theme.model_space.grip_hot = color;
                self.theme.model_space.grip_hot_rgb = None;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            GripMsg::HoverChanged(color) => {
                self.theme.model_space.grip_hover = color;
                self.theme.model_space.grip_hover_rgb = None;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            GripMsg::ObjectLimitChanged(limit) => {
                self.prefs.grip_object_limit = limit.clamp(0, 32767);
                self.persist_settings_if_changed();
                Task::none()
            }
        }
    }
}

// ── selection ──
// How the application handles `SelectionMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_selection(&mut self, msg: SelectionMsg) -> Task<Message> {
        match msg {
            SelectionMsg::FilterSelectAll => {
                self.tabs[self.active_tab].scene.session.selection_set.selection_filter.clear();
                Task::none()
            }
            SelectionMsg::FilterClearAll => {
                let i = self.active_tab;
                let types = self.tabs[i].scene.entity_type_names_in_layout();
                let f = &mut self.tabs[i].scene.session.selection_set.selection_filter;
                for t in types.iter() {
                    f.insert(t.clone());
                }
                Task::none()
            }
            SelectionMsg::AreaToggled(enabled) => {
                self.theme.model_space.selection_area = enabled;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::OpacityChanged(opacity) => {
                self.theme.model_space.selection_opacity = opacity.clamp(0, 100);
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::WindowColorChanged(color) => {
                self.theme.model_space.selection_window_color = color;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::CrossingColorChanged(color) => {
                self.theme.model_space.selection_crossing_color = color;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::HighlightColorChanged(color) => {
                self.theme.model_space.selection_highlight_color = color;
                self.theme.model_space.selection_highlight_rgb = None;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::HoverColorChanged(color) => {
                self.theme.model_space.hover_highlight_color = color;
                self.theme.model_space.hover_highlight_rgb = None;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::TrimColorChanged(color) => {
                self.theme.model_space.trim_highlight_color = color;
                self.theme.model_space.trim_highlight_rgb = None;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::HighlightOpacityChanged(opacity) => {
                self.theme.model_space.selection_highlight_opacity = opacity.clamp(10, 100);
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::HighlightWidenChanged(widen) => {
                self.theme.model_space.selection_highlight_widen = widen.min(6);
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::HaloWidthChanged(width) => {
                self.theme.model_space.selection_halo_width = width.min(14);
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::EffectToggled(enabled) => {
                self.theme.model_space.selection_effect = enabled;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            // SELECTIONPREVIEW is a bitmask and the two checkboxes own one bit
            // each: 1 = rollover while idle, 2 = rollover during a command.
            SelectionMsg::PreviewIdleToggled(enabled) => {
                self.theme.model_space.selection_preview =
                    set_preview_bit(self.theme.model_space.selection_preview, 1, enabled);
                self.persist_settings_if_changed();
                Task::none()
            }
            SelectionMsg::PreviewCommandToggled(enabled) => {
                self.theme.model_space.selection_preview =
                    set_preview_bit(self.theme.model_space.selection_preview, 2, enabled);
                self.persist_settings_if_changed();
                Task::none()
            }

            // "Use Shift to add" is the inverse of PICKADD.
            SelectionMsg::CyclingChanged(on) => {
                self.toggle_selection_cycling(on);
                self.persist_settings_if_changed();
                Task::none()
            }
        }
    }
}

// ── selection_edit ──
// How the application handles `SelectionEditMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_selection_edit(&mut self, msg: SelectionEditMsg) -> Task<Message> {
        match msg {
            SelectionEditMsg::DeleteSelected => {
                // In the MText preview, Delete removes text at the caret.
                if self.mtext_editor.as_ref().is_some_and(|e| e.show_preview) {
                    self.mtext_delete();
                    return Task::none();
                }
                let i = self.active_tab;
                self.tabs[i].scene.selection.borrow_mut().menu.close();
                // A selected constraint-glyph pill takes Delete before entity
                // erase — the two selections are mutually exclusive (see
                // `Scene::selected_constraint`).
                if let Some(id) = self.tabs[i].scene.session.selection_set.selected_constraint {
                    self.delete_parametric_constraint(id);
                    return Task::none();
                }
                if let (Some(handle), Some(session)) = (
                    self.tabs[i].selected_authoring,
                    self.tabs[i].active_block_edit_session(),
                ) {
                    let definition = session.br_handle;
                    let mut staged = self.tabs[i].scene.session.document.clone();
                    match crate::scene::block_authoring::edit::remove_parameter(
                        &mut staged,
                        definition,
                        handle,
                    ) {
                        Ok(()) => {
                            self.push_undo_snapshot(i, "Delete block parameter");
                            // Deleting a visibility parameter unhides objects.
                            self.tabs[i]
                                .scene
                                .session.document
                                .record_all_entities_for_transaction();
                            self.tabs[i].scene.session.document = staged;
                            self.tabs[i].selected_authoring = None;
                            self.tabs[i].scene.bump_geometry();
                            self.tabs[i].dirty = true;
                            self.finish_pending_history(i);
                            self.refresh_properties();
                        }
                        Err(message) => self.command_line.push_error(crate::t!(message).as_ref()),
                    }
                    return Task::none();
                }
                // Picked table cells: Delete empties them, not the table.
                if self.tabs[i].scene.session.selection_set.table_cells.is_some() {
                    if let Some(task) = self.dispatch_table_cells("_TCELLCLEAR", i) {
                        return task;
                    }
                }
                let handles: Vec<_> = self.tabs[i].scene.session.selection_set.selected.iter().cloned().collect();
                if !handles.is_empty() {
                    self.erase_selected_handles(i, &handles);
                }
                Task::none()
            }
            SelectionEditMsg::SelectAllShortcut => {
                if self.mtext_editor.as_ref().is_some_and(|e| e.show_preview) {
                    // Ctrl+A in the MText editor selects all of its text.
                    self.mtext_select_all();
                    Task::none()
                } else if let Some(task) = self.layer_table_select_all() {
                    // Cmd+A and remapped shortcuts use the same focus and filter
                    // checks as Ctrl+A in the docked or detached layer table.
                    task
                } else if let Some(task) = self.try_selection_keyword("ALL") {
                    // At "Select objects:" it answers the running command,
                    // which SELECTALL would end (#6372).
                    task
                } else {
                    self.dispatch_command("SELECTALL")
                }
            }
            SelectionEditMsg::DrawOrderPickRef(above) => {
                let i = self.active_tab;
                self.tabs[i].scene.selection.borrow_mut().menu.close();
                let to_move: Vec<_> = self.tabs[i].scene.session.selection_set.selected.iter().cloned().collect();
                if to_move.is_empty() {
                    self.command_line
                        .push_error(crate::t!("DRAWORDER: select entities first.").as_ref());
                } else {
                    use crate::command::CadCommand;
                    let cmd = super::super::commands::DrawOrderCommand::for_reference_pick(to_move, above);
                    self.command_line.push_info(&cmd.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(cmd));
                }
                Task::none()
            }
            SelectionEditMsg::SelectSimilar => {
                let i = self.active_tab;
                self.tabs[i].scene.selection.borrow_mut().menu.close();
                let added = self.tabs[i].scene.select_similar(self.prefs.select_similar_mode);
                self.command_line
                    .push_output(crate::tf!("Select Similar: {} added.", added).as_ref());
                if added != 0 {
                    self.queue_properties_refresh(i);
                }
                Task::none()
            }
            SelectionEditMsg::InvertSelection => {
                let i = self.active_tab;
                self.tabs[i].scene.selection.borrow_mut().menu.close();
                let count = self.tabs[i].scene.invert_selection();
                self.command_line.push_output(
                    crate::tf!("Invert Selection: {} object(s) selected.", count).as_ref(),
                );
                self.refresh_properties();
                Task::none()
            }
        }
    }
}

// ── selection_cycle ──
// How the application handles `SelectionCycleMsg`, the messages of `crate::ui::popup::cycle_popup`.

impl OpenCADStudio {
    /// A selection click's list box picks live: the selection from before it
    /// opened comes back and `handle` is picked on top, as the click would
    /// have picked it. Other list boxes (a command's object pick, a table
    /// cell) wait for a row to be chosen.
    pub(in crate::app) fn preview_cycle_pick(&mut self, handle: document::Handle) {
        let i = self.active_tab;
        let Some(cycle) = self.selection_ui.cycle_candidates.as_mut() else {
            return;
        };
        let (Some((shift, remove)), Some((set, order))) = (cycle.modifiers, cycle.before.as_ref()) else {
            return;
        };
        if cycle.live == Some(handle) || cycle.tab_id != self.tabs[i].id || !cycle.handles.contains(&handle) {
            return;
        }
        cycle.live = Some(handle);
        let (set, order) = (set.clone(), order.clone());
        let session = &mut self.tabs[i].scene.session;
        session.selection_set.selected = set.into_iter().collect();
        session.selection_set.selected_order = order;
        session.bump_selection_set();
        self.commit_point_selection(i, handle, shift, remove);
    }

    /// Closes a live list box keeping its pick; a command gathering a
    /// selection takes it.
    fn finish_live_cycle(&mut self, cycle: crate::app::SelectionCycle) -> Task<Message> {
        let i = self.active_tab;
        self.tabs[i].scene.set_hover_highlight(None);
        if cycle.live.is_none() || cycle.tab_id != self.tabs[i].id {
            return Task::none();
        }
        self.quick_properties_anchor = cycle.point;
        if let (Some(handle), Some((shift, remove))) = (cycle.live, cycle.modifiers) {
            self.record_cycled(handle, remove || shift && self.prefs.pick_add);
        }
        if self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|cmd| cmd.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()))
        {
            let handles = self.tabs[i].scene.selected_entities().into_iter().map(|(handle, _)| handle).collect();
            return self.feed_command(crate::command::StepInput::SelectionComplete(handles));
        }
        Task::none()
    }

    pub(super) fn update_selection_cycle(&mut self, msg: SelectionCycleMsg) -> Task<Message> {
        let live = self.selection_ui.cycle_candidates.as_ref().is_some_and(|cycle| cycle.before.is_some());
        match msg {
            SelectionCycleMsg::Select(handle) if live => {
                self.preview_cycle_pick(handle);
                match self.selection_ui.cycle_candidates.take() {
                    Some(cycle) => self.finish_live_cycle(cycle),
                    None => Task::none(),
                }
            }
            SelectionCycleMsg::Cancel | SelectionCycleMsg::Accept if live => match self.selection_ui.cycle_candidates.take() {
                Some(cycle) => self.finish_live_cycle(cycle),
                None => Task::none(),
            },
            // Enter takes the row under the cursor, else the first one.
            SelectionCycleMsg::Accept => {
                let Some(cycle) = self.selection_ui.cycle_candidates.as_ref() else {
                    return Task::none();
                };
                let lit = self.tabs[self.active_tab].scene.highlights.hover_highlight.filter(|h| cycle.handles.contains(h));
                match lit.or_else(|| cycle.handles.first().copied()) {
                    Some(handle) => self.update_selection_cycle(SelectionCycleMsg::Select(handle)),
                    None => self.update_selection_cycle(SelectionCycleMsg::Cancel),
                }
            }
            SelectionCycleMsg::Select(handle) => {
                let Some(cycle) = self.selection_ui.cycle_candidates.take() else {
                    return Task::none();
                };
                let i = self.active_tab;
                if cycle.tab_id != self.tabs[i].id || !cycle.handles.contains(&handle) {
                    return Task::none();
                }
                self.tabs[i].scene.set_hover_highlight(None);
                if let Some(point) = cycle.entity_pick {
                    return self.feed_command(crate::command::StepInput::EntityPick(handle, point));
                }
                if let Some((shift, remove)) = cycle.modifiers {
                    if !self.commit_point_selection(i, handle, shift, remove) {
                        return Task::none();
                    }
                    self.quick_properties_anchor = cycle.point;
                    if self.tabs[i]
                        .active_cmd
                        .as_ref()
                        .is_some_and(|cmd| cmd.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()))
                    {
                        let handles = self.tabs[i]
                            .scene
                            .selected_entities()
                            .into_iter()
                            .map(|(handle, _)| handle)
                            .collect();
                        return self
                            .feed_command(crate::command::StepInput::SelectionComplete(handles));
                    }
                } else {
                    self.tabs[i].scene.select_entity(handle, false);
                    self.tabs[i].scene.expand_selection_for_groups(&[handle]);
                    self.queue_properties_refresh(i);
                    self.quick_properties_anchor = cycle.point;
                }
                Task::none()
            }
            SelectionCycleMsg::Hover(handle) => {
                let i = self.active_tab;
                self.tabs[i].scene.set_hover_highlight(handle);
                if let Some(handle) = handle {
                    self.preview_cycle_pick(handle);
                }
                Task::none()
            }
            SelectionCycleMsg::HoverExit(handle) => {
                // Only clear if another row hasn't already taken the highlight;
                // enter/exit can fire out of order when moving between rows.
                let i = self.active_tab;
                if self.tabs[i].scene.highlights.hover_highlight == Some(handle) {
                    self.tabs[i].scene.set_hover_highlight(None);
                }
                Task::none()
            }
            SelectionCycleMsg::Cancel => {
                self.selection_ui.cycle_candidates = None;
                self.tabs[self.active_tab].scene.set_hover_highlight(None);
                Task::none()
            }
        }
    }
}

// ── select_similar_settings ──
// How the application handles `SelectSimilarSettingsMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_select_similar_settings(&mut self, msg: SelectSimilarSettingsMsg) -> Task<Message> {
        match msg {
            SelectSimilarSettingsMsg::Toggle(bit) => {
                if let Some(mode) = self.dialogs.select_similar_settings.as_mut() {
                    *mode ^= bit;
                }
                Task::none()
            }
            SelectSimilarSettingsMsg::Ok => {
                if let Some(mode) = self.dialogs.select_similar_settings {
                    self.prefs.select_similar_mode = mode;
                    self.persist_settings_if_changed();
                }
                self.close_active_modal();
                Task::none()
            }
        }
    }
}
