//! A release that selects: a click, a window, a crossing or a lasso.

use super::*;
use crate::command::{CmdResult, PointPickContext};
use crate::scene::pick::interaction_index::InteractionCandidates;

/// The selection gesture that a release ends.
pub(super) struct SelectionRelease {
    pub(super) is_down: bool,
    is_dragging: bool,
    /// The first corner of a selection window, in the pane.
    pub(super) box_anchor: Option<Point>,
    box_crossing: bool,
    poly_drag: bool,
    poly_crossing: bool,
    poly_fence: bool,
    is_click: bool,
    /// A command gathers objects.
    is_gathering: bool,
    /// The pick adds to the selection instead of replacing it.
    pub(super) pick_add: bool,
    box_preview: Option<crate::app::BoxPreviewCache>,
}

/// What came of a release: whether it completed a selection, or `Break` with
/// the task when it was used up.
type ReleaseOutcome = ControlFlow<Task<Message>, bool>;

impl OpenCADStudio {
    /// Reads the gesture that the release at `click` ends.
    pub(super) fn selection_release(
        &self,
        i: usize,
        click: &PaneClick,
        is_click: bool,
        is_gathering: bool,
        box_preview: Option<crate::app::BoxPreviewCache>,
    ) -> SelectionRelease {
        let pick_add = self.prefs.pick_add
            || self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.selection_options().is_some_and(|c| c.selection_forces_add()));
        let sel = self.tabs[i].scene.selection.borrow();
        // Active-tile-local selection: tile-sized bounds and the box
        // anchor mapped into the tile, so box / crossing selection
        // matches the active pane (`click.p` is already tile-local).
        let box_anchor = sel.gesture.box_anchor.map(|a| iced::Point {
            x: a.x - click.offset.x,
            y: a.y - click.offset.y,
        });
        let box_crossing = if sel.gesture.box_crossing_locked {
            sel.gesture.box_crossing
        } else {
            sel.gesture
                .box_anchor
                .is_some_and(|anchor| crate::scene::selection_box_crossing(anchor, click.p_full))
        };
        SelectionRelease {
            is_down: sel.input.left_down,
            is_dragging: sel.input.left_dragging,
            box_anchor,
            box_crossing,
            poly_drag: sel.gesture.poly_active,
            poly_crossing: sel.gesture.poly_crossing,
            poly_fence: sel.gesture.poly_fence,
            is_click,
            is_gathering,
            pick_add,
            box_preview,
        }
    }

    /// Ends the gesture. The result says whether it completed a selection.
    pub(super) fn release_selection(
        &mut self,
        i: usize,
        click: &PaneClick,
        release: &SelectionRelease,
    ) -> ReleaseOutcome {
        if !self.prefs.pick_first && self.tabs[i].active_cmd.is_none() {
            self.tabs[i]
                .scene
                .selection
                .borrow_mut()
                .clear_left_selection_gesture();
            return ControlFlow::Continue(false);
        }
        let completed = if release.is_dragging {
            self.release_area_drag(i, click, release)?
        } else if let Some(anchor) = release.box_anchor {
            self.release_second_corner(i, click, release, anchor)?
        } else {
            self.release_click(i, click, release)?
        };
        let mut sel = self.tabs[i].scene.selection.borrow_mut();
        sel.input.left_down = false;
        sel.input.left_press_pos = None;
        sel.input.left_press_time = None;
        sel.input.left_dragging = false;
        ControlFlow::Continue(completed)
    }

    /// Points of the pane on the working plane, and their extents.
    fn pane_fence(
        &self,
        i: usize,
        click: &PaneClick,
        points: impl IntoIterator<Item = Point>,
    ) -> (Vec<glam::DVec3>, (glam::DVec3, glam::DVec3)) {
        let fence = points
            .into_iter()
            .map(|point| self.cursor_model_point(i, &click.edit_cam, point, click.bounds))
            .collect::<Vec<_>>();
        let extents = fence.iter().fold(
            (
                glam::DVec3::splat(f64::INFINITY),
                glam::DVec3::splat(f64::NEG_INFINITY),
            ),
            |(min, max), point| (min.min(*point), max.max(*point)),
        );
        (fence, extents)
    }

    /// Offers an area to a command that reads areas itself.
    fn feed_area_to_command(
        &mut self,
        i: usize,
        fence: &[glam::DVec3],
        window: Option<(glam::DVec3, glam::DVec3)>,
        crossing: bool,
    ) -> Option<CmdResult> {
        let plane = if self.tabs[i].editing_model_space() {
            self.tabs[i].ucs_xform().working_plane()
        } else {
            crate::command::WorkingPlane::default()
        };
        self.tabs[i].active_cmd.as_mut().and_then(|command| {
            if let Some(c) = command.modifier_keys_mut() {
                c.set_shift(self.keys.shift_down);
            }
            command.drag_selection_mut().and_then(|c| {
                c.on_drag_selection_3d(fence, window, crossing, plane)
            })
        })
    }

    /// The release of a drag: a window from corner to corner, or a lasso.
    fn release_area_drag(
        &mut self,
        i: usize,
        click: &PaneClick,
        release: &SelectionRelease,
    ) -> ReleaseOutcome {
        let &PaneClick { p, p_full, offset, bounds, ref edit_cam } = click;
        let &SelectionRelease { box_anchor, box_crossing, poly_drag, poly_crossing, poly_fence, .. } = release;
        let drag_geometry = if poly_drag {
            let mut points = self.tabs[i]
                .scene
                .selection
                .borrow()
                .gesture
                .lasso_path(p_full);
            if !poly_fence {
                points.push(points[0]);
            }
            // Retain the full world point: a tilted UCS needs its Z
            // to build the same plane area the user drew.
            let (fence, extents) = self.pane_fence(
                i,
                click,
                points
                    .into_iter()
                    .map(|point| Point::new(point.x - offset.x, point.y - offset.y)),
            );
            Some((fence, (!poly_fence).then_some(extents)))
        } else if let Some(anchor) = box_anchor {
            let points = [
                anchor,
                iced::Point::new(anchor.x, p.y),
                p,
                iced::Point::new(p.x, anchor.y),
                anchor,
            ];
            let (fence, extents) = self.pane_fence(i, click, points);
            Some((fence, Some(extents)))
        } else {
            None
        };

        if let Some((fence, window)) = drag_geometry {
            let crossing = if poly_drag { poly_crossing } else { box_crossing };
            if self.tabs[i].active_cmd.is_none() {
                self.tabs[i].last_crossing_window = window
                    .filter(|_| crossing)
                    .map(|(a, b)| ([a.x, a.y], [b.x, b.y]));
            }
            if let Some(result) = self.feed_area_to_command(i, &fence, window, crossing) {
                let mut selection = self.tabs[i].scene.selection.borrow_mut();
                selection.input.left_down = false;
                selection.input.left_press_pos = None;
                selection.input.left_press_time = None;
                selection.input.left_dragging = false;
                selection.gesture.poly_active = false;
                selection.gesture.poly_points.clear();
                selection.gesture.poly_crossing = false;
                selection.gesture.box_anchor = None;
                selection.gesture.box_anchor_world = None;
                selection.gesture.box_current = None;
                selection.gesture.box_crossing = false;
                selection.gesture.box_crossing_locked = false;
                drop(selection);
                self.record_gap("a window was dragged here, which a script cannot repeat");
                return ControlFlow::Break(self.apply_cmd_result(result));
            }
        }

        // A drag that starts inside a table cell picks the cells
        // from there to the one under the release.
        let cell_drag = box_anchor
            .filter(|_| self.tabs[i].active_cmd.is_none())
            .and_then(|a| {
                let end = self.cursor_model_point(i, edit_cam, p, bounds);
                let (table, anchor) =
                    self.table_cell_under(i, a, bounds, edit_cam, 0.0)?;
                let (end_table, end) = self.tabs[i].scene.table_cell_pick(end, 0.0)?;
                (end_table == table).then_some(crate::scene::TableCellSelection {
                    table,
                    anchor,
                    end,
                })
            });
        let completed = if let Some(cells) = cell_drag {
            self.tabs[i].scene.select_table_cells(cells);
            self.refresh_properties();
            true
        } else if poly_drag {
            self.commit_lasso(i, click, release);
            true
        } else if let Some(a) = box_anchor {
            // Complete the press-and-drag rectangle on release.
            self.commit_dragged_box(i, click, release, a);
            true
        } else {
            false
        };
        let mut sel = self.tabs[i].scene.selection.borrow_mut();
        sel.gesture.poly_active = false;
        sel.gesture.poly_points.clear();
        sel.gesture.poly_crossing = false;
        sel.gesture.box_anchor = None;
        sel.gesture.box_anchor_world = None;
        sel.gesture.box_current = None;
        ControlFlow::Continue(completed)
    }

    /// Selects what a dragged rectangle holds or crosses.
    fn commit_dragged_box(&mut self, i: usize, click: &PaneClick, release: &SelectionRelease, a: Point) {
        let &PaneClick { p, bounds, ref edit_cam, .. } = click;
        let &SelectionRelease { box_crossing: crossing, is_gathering, pick_add, ref box_preview, .. } = release;
        let (mut handles, timing) =
            self.box_selection_handles_for_commit(
                i,
                edit_cam,
                bounds,
                PickBox { a, p, crossing },
                box_preview.as_ref(),
            );
        // The drag gesture applies the selection filter as the click one does.
        handles.retain(|&h| self.tabs[i].scene.passes_selection_filter(h));
        self.filter_handles_reject_locked(i, &mut handles);
        let polygon = [a, Point::new(p.x, a.y), p, Point::new(a.x, p.y)];
        let marker_hit = is_gathering
            && self.select_command_marker_region(
                i,
                edit_cam,
                bounds,
                MarkerRegion {
                    polygon: &polygon,
                    crossing,
                    replace: !pick_add,
                    geometry_hit: !handles.is_empty(),
                },
            );
        let cand_ms = timing.candidates;
        let hit_ms = timing.hit;
        let corners = [a, p].map(|at| self.cursor_model_point(i, edit_cam, at, bounds));
        self.record_area(if crossing { "C" } else { "W" }, &corners, self.picks_remove());
        let t_apply = crate::perf::enabled().then(Instant::now);
        self.commit_area_selection(
            i,
            &handles,
            marker_hit,
            pick_add,
            is_gathering,
        );
        self.pick_authoring_box(a, p, crossing, !handles.is_empty());
        let apply_ms = t_apply.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
        let t_props = crate::perf::enabled().then(Instant::now);
        self.queue_properties_refresh(i);
        if crate::perf::enabled() {
            crate::perf_record!(
                "[perf] select-commit kind=drag-box crossing={crossing} \
candidates={cand_ms:.1}ms hit={hit_ms:.1}ms apply={apply_ms:.1}ms \
properties={:.1}ms picked={}",
                t_props.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0),
                handles.len(),
            );
        }
    }

    /// Selects what a lasso or fence catches.
    fn commit_lasso(&mut self, i: usize, click: &PaneClick, release: &SelectionRelease) {
        let &PaneClick { p_full, offset, bounds, ref edit_cam, .. } = click;
        let &SelectionRelease { poly_crossing, poly_fence, is_gathering, pick_add, .. } = release;
        let (mut handles, poly_pts) =
            self.lasso_selection_handles(i, edit_cam, bounds, p_full, offset);
        handles.retain(|&h| self.tabs[i].scene.passes_selection_filter(h));
        self.filter_handles_reject_locked(i, &mut handles);
        let marker_hit = is_gathering
            && !poly_fence
            && self.select_command_marker_region(
                i,
                edit_cam,
                bounds,
                MarkerRegion {
                    polygon: &poly_pts,
                    crossing: poly_crossing,
                    replace: !pick_add,
                    geometry_hit: !handles.is_empty(),
                },
            );
        let corners: Vec<_> =
            poly_pts.iter().map(|&at| self.cursor_model_point(i, edit_cam, at, bounds)).collect();
        let option = if poly_fence { "F" } else if poly_crossing { "CP" } else { "WP" };
        self.record_area(option, &corners, self.picks_remove());
        self.commit_area_selection(
            i,
            &handles,
            marker_hit,
            pick_add,
            is_gathering,
        );
        self.queue_properties_refresh(i);
    }

    /// A click with no selection window open.
    fn release_click(
        &mut self,
        i: usize,
        click: &PaneClick,
        release: &SelectionRelease,
    ) -> ReleaseOutcome {
        if release.is_gathering && release.is_click {
            if let Some(task) = self.click_command_marker(i, click, release.pick_add) {
                return ControlFlow::Break(task);
            }
        }
        if self.click_selects_glyph(i, click) {
            return ControlFlow::Continue(true);
        }
        if self.tabs[i].active_cmd.is_none() && self.click_selects_cell(i, click) {
            return ControlFlow::Continue(true);
        }
        self.click_selects_object(i, click, release.pick_add)
    }

    /// Takes or drops the marker of the running command under the cursor.
    fn click_command_marker(
        &mut self,
        i: usize,
        click: &PaneClick,
        pick_add: bool,
    ) -> Option<Task<Message>> {
        let p = click.p;
        let PaneView { bounds, view_rot: view, eye } = self.click_view(i, click);
        let context = PointPickContext {
            view,
            eye,
            bounds,
            aperture_px: crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
        };
        let remove = self.keys.shift_down || self.selection_ui.select_remove_mode;
        let tab = &mut self.tabs[i];
        let hit = tab.active_cmd.as_mut().and_then(|command| {
            command.selection_markers_mut().and_then(|c| c.on_selection_marker_click(
                &tab.scene,
                p,
                context,
                remove,
                !pick_add,
            ))
        });
        if let Some(name) = hit {
            tab.scene
                .selection
                .borrow_mut()
                .clear_left_selection_gesture();
            if !remove && !pick_add {
                tab.scene.session.deselect_all();
            }
            self.command_line.push_info(&format!(
                "{} {}",
                if remove { "−" } else { "+" },
                name
            ));
            if !remove && !pick_add {
                return Some(self.feed_command(
                    crate::command::StepInput::SelectionComplete(Vec::new()),
                ));
            }
            return Some(Task::none());
        }
        None
    }

    /// Selects the constraint whose glyph is under the cursor. It draws
    /// above its geometry and takes click priority over the entity beneath it.
    fn click_selects_glyph(&mut self, i: usize, click: &PaneClick) -> bool {
        if self.tabs[i].scene.session.current_layout != "Model" {
            return false;
        }
        let canvas_sz = self.tabs[i].scene.selection.borrow().view.vp_size;
        let scope = self.tabs[i].current_parametric_scope();
        let glyph_hit = self.tabs[i].scene.constraint_glyph_hit(
            scope,
            canvas_sz,
            self.prefs.show_constraint_values,
            self.prefs.constraint_bar_display,
            self.prefs.constraint_bar_mode,
            click.p_full,
        );
        let Some(id) = glyph_hit else {
            return false;
        };
        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].scene.session.selection_set.selected_constraint = Some(id);
        self.refresh_properties();
        true
    }

    /// A click inside a table cell (clear of its grid lines)
    /// picks the cell; Shift+click stretches the picked range.
    fn click_selects_cell(&mut self, i: usize, click: &PaneClick) -> bool {
        let &PaneClick { p, offset, bounds, ref edit_cam, .. } = click;
        let click_world = self.cursor_model_point(i, edit_cam, p, bounds);
        let aperture = crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box);
        let edge = self.cursor_model_point(
            i,
            edit_cam,
            iced::Point::new(p.x + aperture, p.y),
            bounds,
        );
        let margin = (edge - click_world).length();
        if let Some((table, cell)) =
            self.table_cell_under(i, p, bounds, edit_cam, margin)
        {
            // A quick press-move-release across cells picks the
            // range between them.
            let released = self.tabs[i]
                .scene
                .selection
                .borrow()
                .input
                .last_move_pos
                .map(|last| {
                    iced::Point::new(last.x - offset.x, last.y - offset.y)
                });
            let end = released
                .map(|last| self.cursor_model_point(i, edit_cam, last, bounds))
                .and_then(|world| self.tabs[i].scene.table_cell_pick(world, 0.0))
                .filter(|(end_table, end)| *end_table == table && *end != cell)
                .map(|(_, end)| end);
            let cells = match self.tabs[i]
                .scene
                .session.selection_set.table_cells
                .filter(|c| self.keys.shift_down && c.table == table)
            {
                _ if end.is_some() => crate::scene::TableCellSelection {
                    table,
                    anchor: cell,
                    end: end.unwrap_or(cell),
                },
                Some(c) => crate::scene::TableCellSelection { end: cell, ..c },
                None => crate::scene::TableCellSelection {
                    table,
                    anchor: cell,
                    end: cell,
                },
            };
            self.tabs[i].scene.select_table_cells(cells);
            self.refresh_properties();
            return true;
        }
        false
    }

    /// Selects the object under the cursor, or starts a selection window
    /// where there is none.
    fn click_selects_object(&mut self, i: usize, click: &PaneClick, pick_add: bool) -> ReleaseOutcome {
        let &PaneClick { p, p_full, bounds, ref edit_cam, .. } = click;
        let (view_rot, eye, all_wires) = self.pick_view(i, edit_cam, bounds);
        let click_world = self.cursor_model_point(i, edit_cam, p, bounds);
        let t_arm = crate::perf::enabled().then(Instant::now);
        let prior_selection = self.tabs[i].scene.session.selection_set.selected.len();
        let pick_aperture = crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box);
        let query_started = crate::perf::enabled().then(Instant::now);
        let click_candidates = self.tabs[i].scene.interaction_pick_candidates_near(
            all_wires,
            click_world,
            view_rot,
            eye,
            bounds,
            pick_aperture * 2.0,
        );
        let candidate_ms = crate::perf::elapsed_ms(query_started);
        let handles_started = crate::perf::enabled().then(Instant::now);
        let candidate_handles = self.tabs[i]
            .scene
            .interaction_candidate_handles(&click_candidates);
        let handles_ms = crate::perf::elapsed_ms(handles_started);

        // After Window or Crossing the click is the first
        // corner of the box, whatever lies under it.
        let box_corner = self.awaits_box_corner(i);
        // Tab or Shift+Space lit one of the overlapping
        // objects under the cursor: the click picks that one.
        let holds = self.selection_cycle_holds(i, p_full);
        let lit = self.selection_ui.lit_cycle.take().filter(|_| holds && !box_corner);
        if let Some(crate::app::LitCycle { handle, .. }) = lit {
            self.tabs[i].scene.set_hover_highlight(None);
            return ControlFlow::Continue(self.commit_point_selection(
                i,
                handle,
                self.keys.shift_down,
                self.selection_ui.select_remove_mode,
            ));
        }
        let context = PointPickContext {
            view: view_rot,
            eye,
            bounds,
            aperture_px: pick_aperture,
        };
        // Selection cycling: where two or more objects
        // overlap, open a list box to pick which one; a
        // single object falls through to the normal click.
        // Gated behind the toggle, so default picking is
        // unchanged when off.
        if !box_corner
            && self.selection_ui.selection_cycling == 2
            && self.offer_selection_cycle(i, click, context, &click_candidates, candidate_handles.as_ref())
        {
            return ControlFlow::Continue(false);
        }
        let hit = self
            .selection_click_hit(
                i,
                p,
                context,
                &click_candidates,
                candidate_handles.as_ref(),
                ClickTiming { armed: t_arm, candidate_ms, handles_ms },
            )
            .filter(|&h| !box_corner && self.tabs[i].scene.passes_selection_filter(h));
        if let Some(handle) = hit {
            self.note_clicked_part(
                i,
                handle,
                p,
                context,
                &click_candidates,
            );
            return ControlFlow::Continue(self.commit_point_selection(
                i,
                handle,
                self.keys.shift_down,
                self.selection_ui.select_remove_mode,
            ));
        }
        // Empty-space click only ARMS a box here; it
        // no longer clears the selection, so a box can
        // add to it (issue #83). The box completion
        // (or Esc) decides what happens to the
        // selection.
        self.prepare_empty_selection_click(i, pick_add);
        if !box_corner && (self.prefs.pick_auto & 1 == 0 || self.pick_drag_mode == 1) {
            self.tabs[i]
                .scene
                .selection
                .borrow_mut()
                .input
                .clear_left_buttons();
            // This return skips the double-click
            // timing below; a double-click on a
            // viewport area (VPAREAS) needs this click.
            if self.tabs[i].scene.session.current_layout == "Model" {
                self.point_input.last_vp_click_time = Some(Instant::now());
                self.point_input.last_vp_click_pos = Some(p);
            }
            return ControlFlow::Break(Task::none());
        }
        // Pin the anchor to the world point under it
        // so a zoom/pan mid-drag re-projects it
        // instead of leaving it frozen in pixels
        // (#234). Computed before the selection
        // borrow so the &self projection can't clash.
        let anchor_world = self.cursor_model_point(i, edit_cam, p, bounds);
        if let Some(t) = t_arm {
            let arm_ms = t.elapsed().as_secs_f64() * 1000.0;
            if arm_ms >= 5.0 {
                crate::perf_record!(
                    "[perf] select-arm {arm_ms:>7.1}ms pick+clear, \
was_selected={}",
                    prior_selection,
                );
            }
        }
        self.arm_click_selection_window(i, p_full, anchor_world);
        ControlFlow::Continue(false)
    }

    /// Opens the list box when two or more objects overlap under the cursor.
    fn offer_selection_cycle(
        &mut self,
        i: usize,
        click: &PaneClick,
        context: PointPickContext,
        click_candidates: &InteractionCandidates,
        candidate_handles: Option<&rustc_hash::FxHashSet<Handle>>,
    ) -> bool {
        let &PaneClick { p, p_full, .. } = click;
        let cands = self.overlapping_objects(
            i,
            p,
            context,
            click_candidates,
            candidate_handles,
        );
        if cands.len() < 2 {
            return false;
        }
        // Overlap: open the list box at the cursor.
        let first = cands[0];
        self.selection_ui.cycle_candidates = Some(crate::app::SelectionCycle {
            tab_id: self.tabs[i].id,
            point: p_full,
            handles: cands,
            modifiers: Some((self.keys.shift_down, self.selection_ui.select_remove_mode)),
            entity_pick: None,
            before: Some({
                let set = &self.tabs[i].scene.session.selection_set;
                (set.selected.iter().copied().collect(), set.selected_order.clone())
            }),
            live: None,
        });
        // The first candidate is picked at once.
        self.preview_cycle_pick(first);
        true
    }

    /// The click that sets the second corner of a selection window.
    fn release_second_corner(
        &mut self,
        i: usize,
        click: &PaneClick,
        release: &SelectionRelease,
        a: Point,
    ) -> ReleaseOutcome {
        let &PaneClick { p, bounds, ref edit_cam, .. } = click;
        let &SelectionRelease { box_crossing: crossing, is_gathering, pick_add, ref box_preview, .. } = release;
        let box_points = [
            a,
            iced::Point::new(a.x, p.y),
            p,
            iced::Point::new(p.x, a.y),
            a,
        ];
        let (command_fence, (command_min, command_max)) = self.pane_fence(i, click, box_points);
        let command_window = Some((command_min, command_max));
        if let Some(result) = self.feed_area_to_command(i, &command_fence, command_window, crossing) {
            let mut selection = self.tabs[i].scene.selection.borrow_mut();
            selection.input.left_down = false;
            selection.input.left_press_pos = None;
            selection.input.left_press_time = None;
            selection.input.left_dragging = false;
            selection.gesture.box_anchor = None;
            selection.gesture.box_anchor_world = None;
            selection.gesture.box_current = None;
            selection.gesture.box_crossing = false;
            selection.gesture.box_crossing_locked = false;
            drop(selection);
            self.record_gap("a window was dragged here, which a script cannot repeat");
            return ControlFlow::Break(self.apply_cmd_result(result));
        }

        if self.tabs[i].active_cmd.is_none()
            && !self.keys.shift_down
            && !self.selection_ui.select_remove_mode
        {
            self.tabs[i].last_crossing_window = if crossing {
                Some((
                    [command_min.x, command_min.y],
                    [command_max.x, command_max.y],
                ))
            } else {
                None
            };
        }
        let (mut handles, timing) =
            self.box_selection_handles_for_commit(
                i,
                edit_cam,
                bounds,
                PickBox { a, p, crossing },
                box_preview.as_ref(),
            );
        let (cand_ms, hit_ms) = (timing.candidates, timing.hit);
        let (m_handles, m_wires, m_hatch) =
            (Some(timing.handles), Some(timing.wires), Some(timing.hatch));
        let t_filter = crate::perf::enabled().then(Instant::now);
        // Selection filter: keep only allowed types.
        handles.retain(|&h| self.tabs[i].scene.passes_selection_filter(h));
        self.filter_handles_reject_locked(i, &mut handles);
        // Ctrl+window picks the parts the box catches, as
        // Ctrl+click picks one (sub-objects).
        let sub_picked = self.keys.ctrl_down
            && self.tabs[i].active_cmd.is_none()
            && !is_gathering
            && self.pick_parts_in_box(i, click, a, crossing, &handles);
        let polygon = [a, Point::new(p.x, a.y), p, Point::new(a.x, p.y)];
        let marker_hit = is_gathering
            && self.select_command_marker_region(
                i,
                edit_cam,
                bounds,
                MarkerRegion {
                    polygon: &polygon,
                    crossing,
                    replace: !pick_add,
                    geometry_hit: !handles.is_empty(),
                },
            );
        let filter_ms = t_filter.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
        let t_apply = crate::perf::enabled().then(Instant::now);
        if !sub_picked {
            let corners = [a, p].map(|at| self.cursor_model_point(i, edit_cam, at, bounds));
            self.record_area(if crossing { "C" } else { "W" }, &corners, self.picks_remove());
            self.commit_area_selection(
                i,
                &handles,
                marker_hit,
                pick_add,
                is_gathering,
            );
        }
        let apply_ms = t_apply.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
        let t_props = crate::perf::enabled().then(Instant::now);
        if !sub_picked {
            self.pick_authoring_box(a, p, crossing, !handles.is_empty());
        }
        self.queue_properties_refresh(i);
        if crate::perf::enabled() {
            crate::perf_record!(
                "[perf] select-commit kind=window crossing={crossing} \
candidates={cand_ms:.1}ms hit={hit_ms:.1}ms [handles={:.1} wires={:.1} \
hatch={:.1} mesh={:.1}] filter={filter_ms:.1}ms apply={apply_ms:.1}ms \
properties={:.1}ms picked={}",
                m_handles.unwrap_or(0.0),
                m_wires.unwrap_or(0.0) - m_handles.unwrap_or(0.0),
                m_hatch.unwrap_or(0.0) - m_wires.unwrap_or(0.0),
                hit_ms - m_hatch.unwrap_or(0.0),
                t_props.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0),
                handles.len(),
            );
        }
        let mut sel = self.tabs[i].scene.selection.borrow_mut();
        sel.gesture.box_anchor = None;
        sel.gesture.box_anchor_world = None;
        sel.gesture.box_current = None;
        sel.gesture.box_crossing = false;
        sel.gesture.box_crossing_locked = false;
        ControlFlow::Continue(true)
    }

    /// Picks the parts that a window catches. `handles` are the whole objects
    /// that it caught.
    fn pick_parts_in_box(
        &mut self,
        i: usize,
        click: &PaneClick,
        a: Point,
        crossing: bool,
        handles: &[Handle],
    ) -> bool {
        let &PaneClick { p, bounds, ref edit_cam, .. } = click;
        let (view_rot, eye, _) = self.pick_view(i, edit_cam, bounds);
        let to_screen = |world: glam::DVec3| {
            let s = scene::pick::hit_test::world_to_screen(
                world, view_rot, eye, bounds,
            );
            [f64::from(s.x), f64::from(s.y)]
        };
        let min = [f64::from(a.x.min(p.x)), f64::from(a.y.min(p.y))];
        let max = [f64::from(a.x.max(p.x)), f64::from(a.y.max(p.y))];
        let mut picked = false;
        // A window need not hold the whole object to hold a
        // part of it.
        let mut touched = if crossing {
            handles.to_vec()
        } else {
            self.box_selection_handles_for_commit(
                i,
                edit_cam,
                bounds,
                PickBox { a, p, crossing: true },
                None,
            ).0
        };
        touched.retain(|&h| self.tabs[i].scene.passes_selection_filter(h));
        self.filter_handles_reject_locked(i, &mut touched);
        for handle in touched {
            picked |= self.tabs[i]
                .scene
                .add_box_subs(handle, to_screen, min, max, crossing, self.prefs.sub_modes());
        }
        picked
    }
}
