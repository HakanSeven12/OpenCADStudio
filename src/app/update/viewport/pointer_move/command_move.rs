//! The full pass of a pointer move while a command runs: snapping, tracking and the command's preview.

use super::*;

/// What the running command wants at its current step.
#[derive(Clone, Copy)]
struct CommandStep {
    needs_entity: bool,
    needs_structure: bool,
    is_gathering: bool,
    is_window_corner: bool,
    raw_pick: bool,
    free_point: bool,
    needs_tan: bool,
    entity_pick_takes_points: bool,
    wants_point: bool,
    skip_entity_hover: bool,
    uses_command_cursor_plane: bool,
}

/// One pointer move of a running command.
#[derive(Clone, Copy)]
struct CommandPick {
    at: PanePointer,
    view: PaneView,
    /// The cursor in model space.
    cursor_world: glam::DVec3,
    step: CommandStep,
}

impl OpenCADStudio {
    /// Snaps the cursor for the running command and shows its preview.
    pub(super) fn move_command_point(
        &mut self,
        i: usize,
        at: PanePointer,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        state: CommandMove,
    ) {
        let PanePointer { p, p_full, tile_b, vp_size } = at;
        let CommandMove { fast_point, move_started, .. } = state;
        let perf_move = crate::perf::enabled();
        let (vw, vh) = vp_size;
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: vw,
            height: vh,
        };
        // Inside a floating viewport the cursor, camera and wires are
        // all model-space (the viewport's own camera draws the
        // content), so snap / hit-test / preview run exactly like the
        // main model view — no paper projection, tracks pan/zoom/twist.
        let cursor_world = self.cursor_model_point(i, edit_cam, p, bounds);
        let (view_rot, eye, grid_spacing) = self.pane_projection(i, edit_cam, bounds);
        // Sync the adaptive visible-grid step. It drives display and
        // snap-aperture tolerances — grid *snap* itself locks to the
        // fixed SNAPUNIT X/Y spacing from the Drafting Settings dialog.
        self.snapper.grid_spacing = grid_spacing;

        let skip_entity_hover = self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            command.needs_entity_pick()
                && command
                    .entity_pick_options()
                    .is_some_and(|c| c.entity_pick_skips_hover())
        });
        let view = PaneView { bounds, view_rot, eye };
        let snap_candidates = self.command_snap_candidates(
            i,
            view,
            edit_cam,
            cursor_world,
            (skip_entity_hover, fast_point),
        );
        // A pick that skips hover deliberately has no candidates. It
        // must not keep scheduling more passes for a pending index.
        let snap_pending = !skip_entity_hover && snap_candidates.is_pending();
        let step = self.command_step(i, skip_entity_hover);
        let CommandStep {
            needs_entity,
            free_point,
            wants_point,
            uses_command_cursor_plane,
            ..
        } = step;
        let pick = CommandPick { at, view, cursor_world, step };
        let axis_lock = if let Some(base) = self.point_input.last_point {
            self.active_axis_lock(
                i,
                cursor_world,
                base,
                wants_point && !free_point && !uses_command_cursor_plane,
            )
        } else {
            self.keys.axis_lock_dir = None;
            None
        };
        let tracking_probe = (axis_lock.is_none() && !free_point)
            .then(|| {
                self.active_otrack_hit(
                    i,
                    cursor_world,
                    None,
                    self.point_input.last_point,
                    true,
                    PaneView { bounds, view_rot, eye },
                )
            })
            .flatten();
        self.snap_command_point(i, pick, &snap_candidates, tracking_probe);

        self.snap_beyond_wires(i, pick, edit_cam.is_some());

        let otrack_hit = self.track_command_point(i, pick, &snap_candidates, axis_lock);

        let effective = self.effective_command_point(i, pick, axis_lock, otrack_hit);
        self.tabs[i].last_cursor_world = effective;
        self.tabs[i].last_cursor_screen = p_full;
        // Unsnapped fallback used when a curved Tangent snap has no valid
        // contact on the visible linework (prevents sticking to Nearest).
        let unsnapped_effective = self.unsnapped_command_point(i, pick, axis_lock, otrack_hit);
        self.place_dyn_anchors(i, at, view);

        self.show_picked_window(i, pick, effective);

        // Move Extension's acquired endpoints along with the snap glyph.
        // Previously only s.screen moved to canvas pixels, leaving the
        // dashed Extension line offset from the actual endpoint.
        if let Some(s) = self.tabs[i].snap_result.as_mut() {
            snap_pixels_to_canvas(s, tile_b);
        }

        // Give the command the current UCS + Ctrl state before it
        // builds its rubber-band preview (and, by persistence, its
        // commit).
        self.push_ucs_to_cmd(i);
        self.push_ctrl_to_cmd(i);
        let preview_started = perf_move.then(Instant::now);
        let (mut previews, modifier_hidden) = self.command_step_preview(
            i,
            pick,
            edit_cam,
            &snap_candidates,
            state,
            (effective, unsnapped_effective),
        );
        // While a command selection box (or lasso) is being drawn,
        // preview the operation for all touched objects before release.
        if let Some(box_preview) = self.drag_selection_preview(i, pick, edit_cam) {
            previews = box_preview;
        }
        self.push_tracking_guides(i, effective, needs_entity, otrack_hit, &mut previews);
        self.tint_creation_preview(i, &mut previews);
        let preview_hidden = modifier_hidden.unwrap_or_else(|| {
            self.tabs[i]
                .active_cmd
                .as_ref()
                .map(|command| command.preview_extras().map_or(&[][..], |c| c.preview_hidden_handles()).to_vec())
                .unwrap_or_default()
        });
        self.tabs[i]
            .scene
            .set_command_preview_hidden(&preview_hidden);
        self.tabs[i].scene.set_preview_wires(previews);
        let preview_ms = crate::perf::elapsed_ms(preview_started);
        if perf_move && preview_ms >= 1.0 {
            crate::perf_record!(
                "[perf] command-preview-compute {preview_ms:.2}ms wires={}",
                self.tabs[i].scene.previews.preview_wires.len(),
            );
        }
        self.arm_snap_dwell(i, p_full, move_started, snap_pending);
    }

    /// Project the step anchor (an explicit `dyn_anchor` or the
    /// last point) so the dynamic-input overlay can place its
    /// guide geometry and labels.
    fn place_dyn_anchors(&mut self, i: usize, at: PanePointer, view: PaneView) {
        // `proj` returns a pane-local pixel; shift by the active pane
        // origin (`tile_b`, the viewport rect inside a viewport) so
        // the DYN guide/labels share the canvas frame with
        // `last_cursor_screen` (= p_full, canvas space).
        let proj = |bp: glam::DVec3| at.canvas_point(&view, bp);
        // Anchors are stored in model coords and `proj` (view_rot /
        // eye) is the model→screen view — the viewport camera inside
        // a viewport, the model/paper camera otherwise — so feed them
        // straight through; no paper mapping needed.
        let anchor = self.tabs[i].dyn_anchor.or(self.point_input.last_point);
        let dyn_ref = self.tabs[i].dyn_ref;
        let lps = anchor.map(proj);
        let drs = dyn_ref.map(proj);
        self.tabs[i].last_point_screen = lps;
        self.tabs[i].dyn_ref_screen = drs;
    }

    /// The wires near the cursor that the snaps of this step may use.
    fn command_snap_candidates(
        &self,
        i: usize,
        view: PaneView,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        snap_cursor: glam::DVec3,
        (skip_entity_hover, fast_point): (bool, bool),
    ) -> scene::pick::interaction_index::InteractionCandidates {
        let perf_move = crate::perf::enabled();
        let PaneView { bounds, view_rot, eye } = view;
        let hit_test_started = perf_move.then(Instant::now);
        let all_wires = if skip_entity_hover {
            scene::WireSet::default()
        } else {
            self.pane_wires(i, edit_cam, bounds)
        };
        let hit_test_ms = crate::perf::elapsed_ms(hit_test_started);
        let all_wire_count = all_wires.len();
        let candidate_started = perf_move.then(Instant::now);
        let snap_candidates = if skip_entity_hover {
            scene::pick::interaction_index::InteractionCandidates::pending(all_wires.wires)
        } else {
            self.tabs[i].scene.interaction_snap_hover_candidates_near(
                all_wires,
                snap_cursor,
                crate::scene::PickView { view_rot, eye, bounds },
                self.snapper.osnap_radius_px,
                fast_point,
            )
        };
        let candidate_ms = crate::perf::elapsed_ms(candidate_started);
        if perf_move && (hit_test_ms >= 1.0 || candidate_ms >= 1.0) {
            crate::perf_record!(
                "[perf] snap-candidates hit-test={hit_test_ms:.2}ms query={candidate_ms:.2}ms wires={} candidates={}",
                all_wire_count,
                snap_candidates.len(),
            );
        }
        snap_candidates
    }

    /// Keep the throttle gate armed. The current position has already
    /// completed the full snap pass; a later pointer move will defer
    /// snapping until its own dwell expires.
    fn arm_snap_dwell(&mut self, i: usize, p_full: Point, move_started: Instant, snap_pending: bool) {
        self.snap_ui.snap_dwell = Some(crate::app::SnapDwell {
            last_move_at: Instant::now(),
            last_preview_snap_at: Instant::now(),
            preview_snap_interval: crate::app::SnapDwell::sample_interval(move_started.elapsed()),
            point: p_full,
            tab: i,
            preview_dirty: false,
            // Stationary OTRACK acquisition needs repeated observations,
            // not just the first resolved snap. Keep ticks alive only
            // until that candidate has acquired (or disappeared).
            snap_resolved: !snap_pending && !(self.snapper.tracking_active()
                && self.snapper.last_snap_world.is_some()
                && !self.snapper.dwell_acquired),
            full_snap_due: Instant::now()
                + std::time::Duration::from_millis(crate::app::SNAP_MOVING_MS),
        });
    }

    /// The preview of the running step, and the objects it hides when a point
    /// modifier or a block parameter draws them instead.
    fn command_step_preview(
        &mut self,
        i: usize,
        pick: CommandPick,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        snap_candidates: &scene::pick::interaction_index::InteractionCandidates,
        state: CommandMove,
        (effective, unsnapped_effective): (glam::DVec3, glam::DVec3),
    ) -> (Vec<crate::scene::WireModel>, Option<Vec<Handle>>) {
        let CommandStep { needs_entity, needs_structure, is_gathering, skip_entity_hover, .. } = pick.step;
        let CommandMove { dragging, deferred_command_hover, .. } = state;
        let modifier_tangent = self.tabs[i]
            .snap_result
            .filter(|s| s.snap_type == crate::snap::SnapType::Tangent)
            .and_then(|s| s.tangent_obj);
        let mut modifier_hidden = None;
        let parameter_preview = self.block_parameter_geometry_preview(i, effective);
        let previews = if let Some((wires, hidden)) =
            self.point_modifier_preview(i, effective, modifier_tangent)
        {
            modifier_hidden = Some(hidden);
            wires
        } else if let Some(preview) = parameter_preview {
            // Same branch as refresh_active_cmd_preview: without it the
            // move pass and the dwell tick alternate frames (#3010).
            self.tabs[i]
                .scene
                .set_command_preview_hatches(preview.hatches);
            modifier_hidden = Some(preview.hidden);
            preview.wires
        } else if needs_structure {
            self.structure_pick_preview(i, pick, effective, unsnapped_effective)
        } else if needs_entity && (deferred_command_hover || skip_entity_hover) {
            // Either a dwell callback resolves bounded areas once, or the
            // command resolves strictly on click with zero hover overhead.
            if skip_entity_hover {
                self.tabs[i].scene.set_hover_highlight(None);
            }
            Vec::new()
        } else if needs_entity {
            self.entity_pick_preview(i, pick, edit_cam, snap_candidates, effective)
        } else if is_gathering
            && self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.selection_options().is_some_and(|c| c.selection_hover_preview_enabled()))
        {
            self.gathering_hover_preview(i, pick, snap_candidates, dragging)
        } else if let Some(wires) = self.dimension_preview_wires(i, effective) {
            wires
        } else {
            self.point_step_preview(i, pick, effective, unsnapped_effective)
        };
        (previews, modifier_hidden)
    }

    /// The preview of a plain point step.
    fn point_step_preview(
        &mut self,
        i: usize,
        pick: CommandPick,
        effective: glam::DVec3,
        unsnapped_effective: glam::DVec3,
    ) -> Vec<crate::scene::WireModel> {
        let CommandPick { at, view, .. } = pick;
        let proj = |bp: glam::DVec3| at.canvas_point(&view, bp);
        let nearest_snap_on = self.snapper.is_on(crate::snap::SnapType::Nearest);
        let live_tangent = self.tabs[i].snap_result.and_then(|s| {
            if s.snap_type == crate::snap::SnapType::Tangent {
                s.tangent_obj
            } else {
                None
            }
        });
        let live_deferred = self.tabs[i].snap_result.and_then(|s| s.deferred);
        self.refresh_command_point_pick_context(i);
        let tab = &mut self.tabs[i];
        if let Some(cmd) = tab.active_cmd.as_mut() {
            let mut preview_pt = effective;
            let mut wires = cmd.on_preview_wires_with_deferred(
                effective,
                live_tangent,
                live_deferred,
            );
            if live_tangent.is_some() {
                match cmd
                    .tangent_input()
                    .map(|t| t.preview_tangent_state())
                    .unwrap_or(crate::command::PreviewTangentState::Unresolved)
                {
                    crate::command::PreviewTangentState::Contact(contact_world) => {
                        let screen = proj(contact_world);
                        if screen.x.is_finite() && screen.y.is_finite() {
                            if let Some(s) = tab.snap_result.as_mut() {
                                if s.snap_type == crate::snap::SnapType::Tangent {
                                    s.screen = screen;
                                }
                            }
                        }
                    }
                    crate::command::PreviewTangentState::Rejected => {
                        if nearest_snap_on {
                            if let Some(s) = tab.snap_result.as_mut() {
                                if s.snap_type == crate::snap::SnapType::Tangent {
                                    s.snap_type = crate::snap::SnapType::Nearest;
                                    s.tangent_obj = None;
                                }
                            }
                        } else {
                            if tab
                                .snap_result
                                .is_some_and(|s| s.snap_type == crate::snap::SnapType::Tangent)
                            {
                                tab.snap_result = None;
                            }
                            preview_pt = unsnapped_effective;
                            tab.last_cursor_world = unsnapped_effective;
                            wires = cmd.on_preview_wires_with_deferred(
                                unsnapped_effective,
                                None,
                                None,
                            );
                        }
                    }
                    crate::command::PreviewTangentState::Unresolved => {}
                }
            }
            // STRETCH replaces its source entities while the pointer moves.
            // Without the edited-entity overlay, its source hide-set makes
            // the selected lines disappear until the final click.
            let entities = cmd.preview_extras_mut().map_or(Vec::new(), |c| c.preview_entities(&tab.scene.session.document, preview_pt));
            wires.extend(tab.scene.wires_for_entities(&entities));
            wires.extend(cmd.preview_extras().map_or(vec![], |c| c.persistent_preview_wires()));
            wires
        } else {
            Vec::new()
        }
    }

    /// The guide lines of polar tracking and object snap tracking.
    fn push_tracking_guides(
        &self,
        i: usize,
        effective: glam::DVec3,
        needs_entity: bool,
        otrack_hit: Option<crate::snap::OtrackHit>,
        previews: &mut Vec<crate::scene::WireModel>,
    ) {
        // Polar tracking guide line: dotted line from last_point along
        // the snapped angle direction, extending across the drawing.
        if self.prefs.polar && !needs_entity {
            let origin = self.command_drafting_base(i).or(self.point_input.last_point);
            if let Some(guide) = origin.and_then(|base| {
                crate::app::helpers::polar_guide(
                    base,
                    effective,
                    self.prefs.polar_increment_deg,
                    self.polar_start(i).unwrap_or(0.0),
                    &self.tabs[i].ucs_xform(),
                )
            }) {
                previews.push(guide);
            }
        }
        // OTRACK alignment guide: dashed ray through the tracking
        // point along the aligned direction (issue #69).
        if let Some(h) = otrack_hit {
            if !needs_entity {
                let far = 1e5_f64;
                let far_pos = h.base + h.dir * far;
                let far_neg = h.base - h.dir * far;
                let mut guide = crate::scene::WireModel::solid_f64(
                    "__otrack_guide__".into(),
                    vec![
                        [far_neg.x, far_neg.y, far_neg.z],
                        [far_pos.x, far_pos.y, far_pos.z],
                    ],
                    [0.2, 0.9, 0.5, 0.6],
                    false,
                );
                guide.set_dash_pattern(0.8, [0.5, -0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
                previews.push(guide);
            }
        }
    }

    /// The preview for all objects that the selection box or lasso touches.
    /// `None` without one, or when the command does not offer it.
    fn drag_selection_preview(
        &mut self,
        i: usize,
        pick: CommandPick,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
    ) -> Option<Vec<crate::scene::WireModel>> {
        let CommandPick { at: PanePointer { p_full, tile_b, .. }, view, .. } = pick;
        let bounds = view.bounds;
        // While a command selection box (or lasso) is being drawn,
        // preview the operation for all touched objects before release.
        // The actual selection/commit path remains authoritative. This
        // opt-in only affects commands exposing a drag-selection preview.
        let (box_anchor, box_crossing, poly_active, poly_crossing, poly_points) = {
            let selection = self.tabs[i].scene.selection.borrow();
            (
                selection.gesture.box_anchor,
                selection.gesture.box_crossing,
                selection.gesture.poly_active,
                selection.gesture.poly_crossing,
                if selection.gesture.poly_active {
                    selection.gesture.poly_points.clone()
                } else {
                    Vec::new()
                },
            )
        };
        if self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.drag_selection().is_some_and(|c| c.drag_selection_preview_enabled()))
        {
            let (screen_fence, window, crossing) = if poly_active {
                let mut points = poly_points;
                if points.last().is_none_or(|last| {
                    (last.x - p_full.x).abs() > f32::EPSILON
                        || (last.y - p_full.y).abs() > f32::EPSILON
                }) {
                    points.push(p_full);
                }
                if let Some(first) = points.first().copied() {
                    points.push(first);
                }
                (points, None, poly_crossing)
            } else {
                let anchor = box_anchor?;
                let corners = vec![
                    anchor,
                    iced::Point::new(anchor.x, p_full.y),
                    p_full,
                    iced::Point::new(p_full.x, anchor.y),
                    anchor,
                ];
                let window = Some((
                    [anchor.x.min(p_full.x), anchor.y.min(p_full.y)],
                    [anchor.x.max(p_full.x), anchor.y.max(p_full.y)],
                ));
                (corners, window, box_crossing)
            };
            let fence: Vec<[f64; 2]> = screen_fence
                .iter()
                .map(|point| {
                    let local = iced::Point::new(point.x - tile_b.x, point.y - tile_b.y);
                    let world = self.cursor_model_point(i, edit_cam, local, bounds);
                    [world.x, world.y]
                })
                .collect();
            if fence.len() >= 3 {
                let xy_min_max = fence.iter().fold(
                    ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
                    |(mut min, mut max), point| {
                        for axis in 0..2 {
                            min[axis] = min[axis].min(point[axis]);
                            max[axis] = max[axis].max(point[axis]);
                        }
                        (min, max)
                    },
                );
                let area = [
                    xy_min_max.0[0],
                    xy_min_max.0[1],
                    xy_min_max.1[0],
                    xy_min_max.1[1],
                ];
                // For rectangles, use model-space corners: a pixel box
                // may not map 1:1 onto world coordinates when rotated.
                let window = window.map(|_| xy_min_max);
                let mut nearby: Vec<_> = self.tabs[i]
                    .scene
                    .interaction_handles_in_world_aabb(area)
                    .into_iter()
                    .collect();
                nearby.sort_unstable_by_key(|handle| handle.value());
                if let Some(box_preview) =
                    self.tabs[i].active_cmd.as_mut().and_then(|command| {
                        command.drag_selection_mut().and_then(|c| c.on_drag_selection_preview(&fence, window, crossing, &nearby))
                    })
                {
                    self.tabs[i].scene.set_hover_highlight(None);
                    return Some(box_preview);
                }
            }
        }
        None
    }

    /// The preview while a command gathers its selection: the entity under the
    /// cursor as it would be added.
    fn gathering_hover_preview(
        &mut self,
        i: usize,
        pick: CommandPick,
        snap_candidates: &scene::pick::interaction_index::InteractionCandidates,
        dragging: bool,
    ) -> Vec<crate::scene::WireModel> {
        let CommandPick { at: PanePointer { p, .. }, view, .. } = pick;
        let PaneView { bounds, view_rot, eye } = view;
        let candidate_handles = self.tabs[i]
            .scene
            .interaction_candidate_handles(snap_candidates);
        let hovered = if dragging {
            None
        } else {
            scene::pick::hit_test::click_hit(
                p,
                snap_candidates,
                PaneView { bounds, view_rot, eye },
                self.tabs[i].scene.lineweights_shown(),
                crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
                &self.tabs[i].scene.draw_depth_map(),
            )
            .and_then(Scene::handle_from_wire_name)
            .or_else(|| {
                scene::pick::hit_test::click_hit_hatch(
                    p,
                    &self.tabs[i]
                        .scene
                        .visible_hatches_for_click(candidate_handles.as_ref()),
                    PaneView { bounds, view_rot, eye },
                    crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
                    &self.tabs[i].scene.draw_depth_map(),
                    candidate_handles.as_ref(),
                )
            })
            .or_else(|| {
                scene::pick::hit_test::click_hit_insert_hatch(
                    p,
                    self.tabs[i].scene.insert_hatches_for_click().as_ref(),
                    PaneView { bounds, view_rot, eye },
                    crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
                    &self.tabs[i].scene.draw_depth_map(),
                    candidate_handles.as_ref(),
                )
            })
            .or_else(|| {
                self.tabs[i].scene.solid_hover_hit(
                    p,
                    view_rot,
                    eye,
                    bounds,
                    candidate_handles.as_ref(),
                )
            })
            // A fill the preview hides no longer hit-tests; its
            // stand-in does, or the hover would flicker.
            .or_else(|| {
                self.tabs[i].scene.preview_hidden_hatch_hit(
                    p,
                    view_rot,
                    eye,
                    bounds,
                    crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
                )
            })
        };
        let preview = self.tabs[i].active_cmd.as_ref().and_then(|command| {
            command.selection_options().and_then(|c| c.selection_hover_preview(&self.tabs[i].scene, hovered))
        });
        if let Some(preview) = preview {
            self.tabs[i].scene.set_command_preview_hidden(&preview.hidden);
            self.tabs[i]
                .scene
                .set_command_preview_hatches(preview.hatches);
            preview.wires
        } else {
            Vec::new()
        }
    }

    /// The preview of a step that picks an entity: what the command would do to
    /// the one under the cursor.
    fn entity_pick_preview(
        &mut self,
        i: usize,
        pick: CommandPick,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        snap_candidates: &scene::pick::interaction_index::InteractionCandidates,
        effective: glam::DVec3,
    ) -> Vec<crate::scene::WireModel> {
        let CommandPick { at: PanePointer { p, .. }, view, .. } = pick;
        let PaneView { bounds, view_rot, eye } = view;
        let hovered = self.pickable_entity_at(i, pick, snap_candidates);
        let preview_in_command = (self.theme.model_space.selection_preview & 2) != 0;
        // A part pick hovers the part (below), never the whole object.
        let part = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.entity_pick_options().and_then(|c| c.entity_pick_part()));
        let highlights_hover = part.is_none()
            && self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
                command.entity_pick_options().is_some_and(|c| c.entity_pick_highlights_hover())
                    && command.name() != "MATCHPROP"
                    && preview_in_command
            });
        if highlights_hover {
            self.tabs[i].scene.set_hover_highlight(hovered);
        } else {
            self.tabs[i].scene.set_hover_highlight(None);
        }
        let hover_handle = hovered.unwrap_or(document::Handle::NULL);
        let wants_entity = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.hover_entity().is_some_and(|c| c.wants_hover_entity(hover_handle)));
        if wants_entity {
            if let Some(entity) = self.tabs[i]
                .scene
                .session.document
                .get_entity(hover_handle)
                .cloned()
            {
                if let Some(command) = self.tabs[i].active_cmd.as_mut() {
                    if let Some(c) = command.hover_entity_mut() { c.inject_hover_entity(hover_handle, entity) }
                }
            }
        }
        // A command that picks on a solid's surface (an edge, a face)
        // hovers the same point a click would pick, not the plane's.
        let hover_point = hovered
            .filter(|&handle| {
                self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
                    command.entity_pick_options().is_some_and(|c| c.entity_pick_uses_surface_point())
                }) || (part == Some(crate::scene::sub_select::PartPick::Segment)
                    && self.tabs[i]
                        .scene
                        .session
                        .document
                        .get_entity(handle)
                        .is_some_and(crate::scene::sub_select::is_brep_entity))
            })
            .and_then(|handle| self.solid_pick_point(
                i,
                handle,
                edit_cam,
                p,
                PaneView { bounds, view_rot, eye },
            ))
            .unwrap_or(effective);
        let shift = self.keys.shift_down;
        let mut p = self.tabs[i]
            .active_cmd
            .as_mut()
            .map(|c| {
                // Live shift state drives TRIM/EXTEND's
                // shift-swap preview (#336).
                if let Some(c) = c.modifier_keys_mut() { c.set_shift(shift) }
                match c.hover_entity_mut() {
                    Some(c) => c.on_hover_entity(hover_handle, hover_point),
                    // Without its own hover a command's kept wires (a
                    // first pick's halo) stay up while the cursor moves.
                    None => c.preview_extras().map_or(vec![], |c| c.persistent_preview_wires()),
                }
            })
            .unwrap_or_default();
        if !hover_handle.is_null() {
            if let Some(cmd) = self.tabs[i].active_cmd.as_ref() {
                p.extend(
                    cmd.entity_pick_options().map_or(vec![], |c| c.entity_pick_acquire_previews(&self.tabs[i].scene, hover_handle)),
                );
            }
            if let Some(part) = part.filter(|_| preview_in_command) {
                p.extend(self.tabs[i].scene.part_hover_halo(hover_handle, hover_point, part));
            }
            let as_dimension = self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
                command.hover_entity().is_some_and(|c| c.hover_shows_dimension())
            });
            if as_dimension {
                p.extend(self.dimension_preview_wires(i, hover_point).unwrap_or_default());
            }
        }
        p
    }

    /// The entity under the cursor that the command may pick: a wire, or a fill
    /// or solid when it takes those.
    fn pickable_entity_at(
        &self,
        i: usize,
        pick: CommandPick,
        snap_candidates: &scene::pick::interaction_index::InteractionCandidates,
    ) -> Option<Handle> {
        let CommandPick { at: PanePointer { p, .. }, view, .. } = pick;
        let PaneView { bounds, view_rot, eye } = view;
        let pick_aperture = crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box);
        let include_fills = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.entity_pick_options().is_some_and(|c| c.entity_pick_includes_fills()))
            .unwrap_or(false);
        let candidate_handles = if include_fills {
            self.tabs[i]
                .scene
                .interaction_candidate_handles(snap_candidates)
        } else {
            None
        };
        scene::pick::hit_test::click_hit(
            p,
            snap_candidates,
            PaneView { bounds, view_rot, eye },
            self.tabs[i].scene.lineweights_shown(),
            pick_aperture,
            &self.tabs[i].scene.draw_depth_map(),
        )
        .and_then(Scene::handle_from_wire_name)
        .or_else(|| {
            if !include_fills {
                return None;
            }
            scene::pick::hit_test::click_hit_hatch(
                p,
                &self.tabs[i]
                    .scene
                    .visible_hatches_for_click(candidate_handles.as_ref()),
                PaneView { bounds, view_rot, eye },
                crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
                &self.tabs[i].scene.draw_depth_map(),
                candidate_handles.as_ref(),
            )
        })
        .or_else(|| {
            include_fills.then(|| {
                scene::pick::hit_test::click_hit_insert_hatch(
                    p,
                    self.tabs[i].scene.insert_hatches_for_click().as_ref(),
                    PaneView { bounds, view_rot, eye },
                    crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
                    &self.tabs[i].scene.draw_depth_map(),
                    candidate_handles.as_ref(),
                )
            })?
        })
        .or_else(|| {
            include_fills.then(|| {
                self.tabs[i].scene.solid_hover_hit(
                    p,
                    view_rot,
                    eye,
                    bounds,
                    candidate_handles.as_ref(),
                )
            })?
        })
    }

    /// The preview of a step that picks points on objects.
    fn structure_pick_preview(
        &mut self,
        i: usize,
        pick: CommandPick,
        effective: glam::DVec3,
        unsnapped_effective: glam::DVec3,
    ) -> Vec<crate::scene::WireModel> {
        let CommandPick { at, view, .. } = pick;
        let proj = |bp: glam::DVec3| at.canvas_point(&view, bp);
        let nearest_snap_on = self.snapper.is_on(crate::snap::SnapType::Nearest);
        let mut p = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.object_point_pick().map_or(vec![], |c| c.object_pick_hover_previews(&self.tabs[i].scene, effective)))
            .unwrap_or_default();
        let live_tangent = self.tabs[i].snap_result.and_then(|s| {
            if s.snap_type == crate::snap::SnapType::Tangent {
                s.tangent_obj
            } else {
                None
            }
        });
        let live_deferred = self.tabs[i].snap_result.and_then(|s| s.deferred);
        self.refresh_command_point_pick_context(i);
        let tab = &mut self.tabs[i];
        if let Some(cmd) = tab.active_cmd.as_mut() {
            let mut preview_pt = effective;
            let mut cmd_wires = cmd.on_preview_wires_with_deferred(
                effective,
                live_tangent,
                live_deferred,
            );
            if live_tangent.is_some() {
                match cmd
                    .tangent_input()
                    .map(|t| t.preview_tangent_state())
                    .unwrap_or(crate::command::PreviewTangentState::Unresolved)
                {
                    crate::command::PreviewTangentState::Contact(contact_world) => {
                        let screen = proj(contact_world);
                        if screen.x.is_finite() && screen.y.is_finite() {
                            if let Some(s) = tab.snap_result.as_mut() {
                                if s.snap_type == crate::snap::SnapType::Tangent {
                                    s.screen = screen;
                                }
                            }
                        }
                    }
                    crate::command::PreviewTangentState::Rejected => {
                        if nearest_snap_on {
                            if let Some(s) = tab.snap_result.as_mut() {
                                if s.snap_type == crate::snap::SnapType::Tangent {
                                    s.snap_type = crate::snap::SnapType::Nearest;
                                    s.tangent_obj = None;
                                }
                            }
                        } else {
                            if tab
                                .snap_result
                                .is_some_and(|s| s.snap_type == crate::snap::SnapType::Tangent)
                            {
                                tab.snap_result = None;
                            }
                            preview_pt = unsnapped_effective;
                            tab.last_cursor_world = unsnapped_effective;
                            cmd_wires = cmd.on_preview_wires_with_deferred(
                                unsnapped_effective,
                                None,
                                None,
                            );
                        }
                    }
                    crate::command::PreviewTangentState::Unresolved => {}
                }
            }
            p.extend(cmd_wires);
            if !cmd.preview_extras().is_some_and(|c| c.preview_wires_replace_entities()) {
                let entities = cmd.preview_extras_mut().map_or(Vec::new(), |c| c.preview_entities(&tab.scene.session.document, preview_pt));
                p.extend(tab.scene.wires_for_entities(&entities));
            }
        }
        p
    }

    /// Shows the window that a command picks by its two corners.
    fn show_picked_window(&mut self, i: usize, pick: CommandPick, effective: glam::DVec3) {
        let CommandPick { at, view, step: CommandStep { is_window_corner, .. }, .. } = pick;
        let p_full = at.p_full;
        let proj = |bp: glam::DVec3| at.canvas_point(&view, bp);
        // Point-picked selection window (STRETCH): draw a filled
        // crossing marquee from the first corner to the cursor so it
        // reads like a normal box selection, not a bare outline (#291).
        let window_first = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|c| c.drag_selection().and_then(|c| c.window_first_corner()));
        let window_crossing = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|c| c.drag_selection())
            .is_some_and(|c| c.window_is_crossing(effective));
        self.tabs[i]
            .scene
            .selection
            .borrow_mut()
            .gesture
            .preview_box = if is_window_corner {
            window_first.map(|c1| (proj(c1), p_full, window_crossing))
        } else {
            None
        };
    }

    /// The point the command gets when its snap turns out not to hold.
    fn unsnapped_command_point(
        &self,
        i: usize,
        pick: CommandPick,
        axis_lock: Option<glam::DVec3>,
        otrack_hit: Option<crate::snap::OtrackHit>,
    ) -> glam::DVec3 {
        let CommandPick { cursor_world, step, .. } = pick;
        let CommandStep { needs_entity, uses_command_cursor_plane, .. } = step;
        {
            let mut pt = if let (Some(dir), Some(base)) =
                (axis_lock, self.point_input.last_point)
            {
                axis_lock_apply(cursor_world, base, dir)
            } else if let Some(h) = otrack_hit {
                h.aligned
            } else {
                cursor_world
            };
            if self.tabs[i].active_cmd.is_some()
                && self.tabs[i].active_ucs.is_none()
                && !uses_command_cursor_plane
            {
                pt.z = self.drafting_elevation(i);
            }
            let locked = !needs_entity
                && self.tabs[i].active_cmd.is_some()
                && self.tabs[i].dyn_fields.iter().any(|f| f.buffer.is_some());
            if locked {
                self.dyn_resolve_point().unwrap_or(pt)
            } else {
                pt
            }
        }
    }

    /// The point the command gets: the snap or tracking point, held to the
    /// drafting constraint, the command's axis and the typed fields.
    fn effective_command_point(
        &mut self,
        i: usize,
        pick: CommandPick,
        axis_lock: Option<glam::DVec3>,
        otrack_hit: Option<crate::snap::OtrackHit>,
    ) -> glam::DVec3 {
        let CommandPick { at: PanePointer { p, .. }, view, cursor_world, step } = pick;
        let PaneView { bounds, view_rot, eye } = view;
        let CommandStep { needs_entity, free_point, uses_command_cursor_plane, .. } = step;
        let pull = crate::snap::pulling_snap(
            self.tabs[i].snap_result,
            p,
            self.snapper.osnap_radius_px,
        );
        let effective = {
            // Ortho / polar from the last point keep its elevation.
            let mut drafted_elevation = false;
            let mut pt: glam::DVec3 = if let (Some(dir), Some(base)) =
                (axis_lock, self.point_input.last_point)
            {
                let point = pull.map(|snap| snap.world).unwrap_or(cursor_world);
                axis_lock_apply(point, base, dir)
            } else if let Some(h) = otrack_hit.filter(|_| {
                // Exact object snaps win over tracking alignment, but
                // Extension is a construction guide and must remain
                // eligible for OTRACK intersections.
                !pull.is_some_and(|s| {
                    !matches!(
                        s.snap_type,
                        crate::snap::SnapType::Grid | crate::snap::SnapType::Extension
                    )
                })
            }) {
                h.aligned
            } else {
                // Snap runs in model space (viewport camera or the
                // model/paper view), so the result is already model.
                let mut pt = pull.map(|s| s.world).unwrap_or(cursor_world);
                let osnap_locked =
                    pull.is_some_and(|s| s.snap_type != crate::snap::SnapType::Grid);
                let drafted = (!osnap_locked && !free_point)
                    .then(|| {
                        if uses_command_cursor_plane {
                            self.command_drafting_base(i)
                        } else {
                            self.point_input.last_point
                        }
                    })
                    .flatten()
                    .and_then(|base| {
                        let hit = self.drafting_point(
                            i,
                            p,
                            pt,
                            base,
                            PaneView { bounds, view_rot, eye },
                        )?;
                        Some((base, hit))
                    });
                if let Some((base, (point, on_z))) = drafted {
                    pt = point;
                    drafted_elevation = true;
                    // Straight up or down from the last point: the
                    // tracking ray carries typed distances and its
                    // guide, and the tip reads +Z / -Z (#2000).
                    let up = (point - base).dot(self.tabs[i].ucs_xform().axes().3);
                    if on_z && up != 0.0 {
                        self.otrack.otrack_active = Some((base, (point - base).normalize()));
                        self.otrack.otrack_cross = None;
                        self.otrack.otrack_kind = Some(if up > 0.0 {
                            crate::snap::TrackingKind::PlusZ
                        } else {
                            crate::snap::TrackingKind::MinusZ
                        });
                    }
                }
                pt
            };
            // Clamp to world XY only when no UCS is active; with a
            // UCS the point already lies on the UCS XY plane. A genuine
            // 3D object snap keeps its elevation — only grid snaps and
            // misses are flattened.
            if self.tabs[i].active_cmd.is_some()
                && self.tabs[i].active_ucs.is_none()
                && !uses_command_cursor_plane
                && !drafted_elevation
                && !snap_keeps_elevation(pull.map(|s| s.snap_type))
            {
                pt.z = self.drafting_elevation(i);
            }
            pt
        };
        let effective = if needs_entity
            && self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.entity_pick_options().is_some_and(|c| c.entity_pick_accepts_points()))
        {
            cursor_world
        } else {
            self.tabs[i]
                .active_cmd
                .as_ref()
                .and_then(|command| command.cursor_constraint().and_then(|c| c.cursor_axis()))
                .and_then(|(origin, direction)| {
                    command_axis_point(pull, p, bounds, view_rot, eye, origin, direction)
                })
                .unwrap_or(effective)
        };
        // Dynamic-input locked fields constrain the preview point
        // (#356): a typed angle pins the direction, a typed
        // distance pins the radius — the same resolution the Enter
        // commit uses, so preview and commit agree. The lock wins
        // over osnap/ortho/polar.
        {
            let locked = !needs_entity
                && self.tabs[i].active_cmd.is_some()
                && self.tabs[i].dyn_fields.iter().any(|f| f.buffer.is_some());
            if locked {
                self.tabs[i].last_cursor_world = effective;
                self.dyn_resolve_point().unwrap_or(effective)
            } else {
                effective
            }
        }
    }

    /// Object snap tracking, parallel and extended intersection for the point
    /// that was snapped.
    fn track_command_point(
        &mut self,
        i: usize,
        pick: CommandPick,
        snap_candidates: &scene::pick::interaction_index::InteractionCandidates,
        axis_lock: Option<glam::DVec3>,
    ) -> Option<crate::snap::OtrackHit> {
        let CommandPick { view, cursor_world, step, .. } = pick;
        let PaneView { bounds, view_rot, eye } = view;
        let CommandStep { is_gathering, raw_pick, free_point, .. } = step;
        let perf_move = crate::perf::enabled();
        // OTRACK's construction ray was included in the primary snap pass,
        // so discovering its intersection does not evaluate every snap mode
        // over this candidate set a second time.
        let snap_tracking_started = perf_move.then(Instant::now);
        self.snapper.update_otrack_dwell(
            self.tabs[i].snap_result,
            snap_candidates,
            view_rot,
            eye,
            bounds,
            Instant::now(),
        );
        self.snapper.update_parallel(
            cursor_world,
            snap_candidates,
            view_rot,
            eye,
            bounds,
            Instant::now(),
        );
        self.snapper.update_apparent_ref(
            cursor_world,
            snap_candidates,
            view_rot,
            eye,
            bounds,
        );
        let otrack_hit = if axis_lock.is_none() && !is_gathering {
            self.active_otrack_hit(
                i,
                cursor_world,
                self.tabs[i].snap_result,
                self.point_input.last_point,
                !free_point,
                PaneView { bounds, view_rot, eye },
            )
        } else {
            None
        };
        self.otrack.otrack_active = otrack_hit.map(|h| (h.base, h.dir));
        self.otrack.otrack_cross = otrack_hit.and_then(|h| h.cross);
        self.otrack.otrack_kind = otrack_hit.map(|h| h.kind);

        // Parallel snap: with nothing else snapped or tracked, lock
        // the point onto the line through last_point parallel to the
        // acquired reference, and drive the alignment guide off it.
        // (#277)
        if axis_lock.is_none()
            && !raw_pick
            && !is_gathering
            && self.tabs[i].snap_result.is_none()
            && otrack_hit.is_none()
        {
            if let Some(par) =
                self.snapper
                    .parallel_snap(cursor_world, self.point_input.last_point, view_rot, eye, bounds)
            {
                if let (Some(base), Some((dir, _))) =
                    (self.point_input.last_point, self.snapper.parallel_ref)
                {
                    self.otrack.otrack_active = Some((base, dir));
                    self.otrack.otrack_cross = None;
                }
                self.tabs[i].snap_result = Some(par);
            }
        }
        // Extended Apparent Intersection: the first line hovered and the
        // one under the cursor, met where both would run if extended.
        // (#5311)
        if axis_lock.is_none()
            && !raw_pick
            && !is_gathering
            && self.tabs[i].snap_result.is_none()
            && otrack_hit.is_none()
        {
            self.tabs[i].snap_result = self.snapper.extended_apparent_snap(
                cursor_world,
                snap_candidates,
                view_rot,
                eye,
                bounds,
            );
        }
        let snap_tracking_ms = crate::perf::elapsed_ms(snap_tracking_started);
        if perf_move && snap_tracking_ms >= 1.0 {
            crate::perf_record!(
                "[perf] snap-tracking {snap_tracking_ms:.2}ms candidates={}",
                snap_candidates.len()
            );
        }
        otrack_hit
    }

    /// Adds the snaps that the pane's own wires do not have: through a layout
    /// viewport, on solid faces and on point clouds.
    fn snap_beyond_wires(&mut self, i: usize, pick: CommandPick, in_viewport: bool) {
        let CommandPick { at: PanePointer { p, p_full, vp_size, .. }, view, cursor_world, step } = pick;
        let PaneView { bounds, view_rot, eye } = view;
        let CommandStep {
            needs_entity,
            needs_structure,
            is_gathering,
            raw_pick,
            free_point,
            needs_tan,
            ..
        } = step;
        // Paper-space snapping through layout viewports. `edit_cam`
        // is None here, so `cursor_world` is the paper point and the sheet
        // fills the canvas (pane-local == canvas pixels). The viewport hit
        // arrives already projected onto the sheet, so everything
        // downstream keeps working in paper coordinates — LINE still draws
        // at the projected paper point.
        self.point_input.vp_snap_frame = None;
        if !in_viewport
            && !needs_entity
            && !is_gathering
            && !needs_structure
            && !needs_tan
            && !raw_pick
        {
            if let Some((vp_hit, frame)) =
                self.paper_viewport_snap(i, p_full, vp_size, cursor_world)
            {
                let merged =
                    crate::snap::merge_snap(self.tabs[i].snap_result, Some(vp_hit), p_full);
                if merged.is_some_and(|hit| hit.viewport.is_some()) {
                    self.point_input.vp_snap_frame = Some(frame);
                }
                self.tabs[i].snap_result = merged;
            }
        }

        // Solid mesh snaps (Nearest/Perpendicular to face, and Nearest,
        // Perpendicular and rim Centre on drawn solid edges): live mesh
        // evaluation merged priority-aware with the wire snap above.
        // Gated like ordinary point picks.
        if !needs_entity
            && !is_gathering
            && !needs_structure
            && !needs_tan
            && !free_point
            && self.snapper.solid_mesh_modes().any()
        {
            let face_hit = self.tabs[i].scene.solid_mesh_snaps(
                p,
                crate::scene::PickView { view_rot, eye, bounds },
                self.snapper.osnap_radius_px,
                self.point_input.last_point,
                self.snapper.solid_mesh_modes(),
                self.snapper.viewport_clip(),
            );
            if face_hit.is_some() {
                self.tabs[i].snap_result =
                    crate::snap::merge_snap(self.tabs[i].snap_result, face_hit, p);
            }
        }

        if !needs_entity
            && !is_gathering
            && !needs_structure
            && !needs_tan
            && !free_point
            && self.snapper.is_on_3d(crate::snap::SnapType::CloudNode)
        {
            let cloud_hit = self.tabs[i].scene.point_cloud_snap(
                p,
                view_rot,
                eye,
                bounds,
                self.snapper.osnap_radius_px,
                self.snapper.viewport_clip(),
                &self.snapper.cloud_classes,
            );
            self.tabs[i].snap_result =
                crate::snap::merge_snap(self.tabs[i].snap_result, cloud_hit, p);
        }
    }

    /// Object snap against the wires near the cursor, with the lines that the
    /// step offers as extra targets.
    fn snap_command_point(
        &mut self,
        i: usize,
        pick: CommandPick,
        snap_candidates: &scene::pick::interaction_index::InteractionCandidates,
        tracking_probe: Option<crate::snap::OtrackHit>,
    ) {
        let CommandPick { at: PanePointer { p, .. }, view, cursor_world: snap_cursor, step } = pick;
        let PaneView { bounds, view_rot, eye } = view;
        let CommandStep {
            needs_entity,
            needs_structure,
            is_gathering,
            raw_pick,
            free_point,
            needs_tan,
            entity_pick_takes_points,
            skip_entity_hover,
            ..
        } = step;
        let perf_move = crate::perf::enabled();
        let snap_started = perf_move.then(Instant::now);
        // OSNAPZ follows the tab's UCS and elevation (#5366).
        self.sync_osnap_z_plane(i, view_rot);
        self.tabs[i].snap_result = if (needs_entity && !entity_pick_takes_points)
            || skip_entity_hover
            || is_gathering
            || needs_structure
            || raw_pick
        {
            None
        } else if needs_tan {
            self.snapper.snap_tangent_only(
                snap_cursor.as_vec3(),
                p,
                snap_candidates,
                view_rot,
                eye,
                bounds,
            )
        } else {
            let (go, gr) = self.drafting_grid_basis(i);
            self.sync_tangent_snaps(i);

            let construction_ray = if free_point {
                None
            } else {
                self.point_input.last_point.and_then(|base| {
                    self.active_construction_ray(
                        i,
                        p,
                        snap_cursor,
                        base,
                        PaneView { bounds, view_rot, eye },
                    )
                })
            };
            let additional_rays =
                tracking_probe.map(|track| [(track.base, track.base + track.dir)]);

            self.snapper.snap_with_additional_construction_rays_stable(
                snap_cursor,
                p,
                snap_candidates,
                view_rot,
                eye,
                bounds,
                go,
                gr,
                construction_ray,
                additional_rays.as_ref().map_or(&[], |rays| rays.as_slice()),
                self.tabs[i].snap_result,
            )
        };
        // Restore discrete snap targets from STRETCH's original snapshot
        // even though the corresponding resident objects are hidden.
        let original_snap = self.command_original_snap_hit(i, p, view_rot, eye, bounds);
        self.tabs[i].snap_result =
            crate::snap::merge_snap(self.tabs[i].snap_result, original_snap, p);
        let snap_ms = crate::perf::elapsed_ms(snap_started);
        if perf_move && snap_ms >= 1.0 {
            crate::perf_record!(
                "[perf] snap-evaluate {snap_ms:.2}ms candidates={}",
                snap_candidates.len()
            );
        }
    }

    /// What the running command wants at its current step.
    fn command_step(&self, i: usize, skip_entity_hover: bool) -> CommandStep {
        let needs_entity = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.needs_entity_pick())
            .unwrap_or(false);
        let needs_structure = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.object_point_pick().is_some_and(|c| c.needs_structure_point_pick()))
            .unwrap_or(false);
        let is_gathering = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()))
            .unwrap_or(false);
        // A selection-window corner (STRETCH crossing window) is a
        // free point — Ortho/Polar must not pin it to an axis through
        // the first corner, or the rectangle collapses to a line
        // (#291).
        let is_window_corner = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.drag_selection().is_some_and(|c| c.window_corner_pick()))
            .unwrap_or(false);
        // An internal-point pick (HATCH/BOUNDARY) takes the bare cursor:
        // no object snap, tracking or Ortho/Polar (#2009).
        let raw_pick = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|c| c.point_step_details().is_some_and(|cap| cap.wants_raw_point()));
        let free_point = is_window_corner || raw_pick || skip_entity_hover;
        let needs_tan = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.tangent_input().is_some_and(|c| c.needs_tangent_pick()))
            .unwrap_or(false);
        // An entity pick that also takes points (constraint point picks)
        // keeps object snap: the point is only recognised when the pick
        // lands exactly on it, and the markers show where that is. (#1526)
        let entity_pick_takes_points = needs_entity
            && self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.entity_pick_options().is_some_and(|c| c.entity_pick_accepts_points()));
        let wants_point = self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            !command.needs_entity_pick()
                && !command.tangent_input().is_some_and(|c| c.needs_tangent_pick())
                && !command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())
        });
        let uses_command_cursor_plane = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.cursor_constraint().and_then(|c| c.cursor_plane()))
            .is_some();
        CommandStep {
            needs_entity,
            needs_structure,
            is_gathering,
            is_window_corner,
            raw_pick,
            free_point,
            needs_tan,
            entity_pick_takes_points,
            wants_point,
            skip_entity_hover,
            uses_command_cursor_plane,
        }
    }
}
