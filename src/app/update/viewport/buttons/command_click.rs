//! A click that gives the running command a point or an object.

use super::*;
use crate::command::CmdResult;
use crate::scene::pick::interaction_index::InteractionCandidates;
use crate::snap::SnapResult;

/// What the running command wants from a click.
#[derive(Clone, Copy)]
struct ClickStep {
    /// The step picks an object.
    picks_entity: bool,
    /// The object pick also takes a snapped point.
    takes_points: bool,
    /// The object pick runs at the bare cursor.
    skips_hover: bool,
    is_gathering: bool,
    needs_tan: bool,
    /// The step takes the cursor position as it is.
    raw_pick: bool,
    /// Ortho, polar and tracking leave the point alone.
    free_point: bool,
    /// The command draws in a plane of its own.
    uses_command_cursor_plane: bool,
}

/// One click for the running command.
#[derive(Clone, Copy)]
struct CommandClick<'a> {
    click: &'a PaneClick,
    view: PaneView,
    /// The cursor in model space.
    raw: glam::DVec3,
    step: ClickStep,
}

/// The guides that move a click off the bare cursor.
#[derive(Clone, Copy)]
struct ClickGuides {
    elevation: f64,
    drafting_base: Option<glam::DVec3>,
    axis_lock: Option<glam::DVec3>,
    otrack: Option<crate::snap::OtrackHit>,
}

/// The point that a click stands for.
#[derive(Clone, Copy)]
struct ClickPoint {
    world: glam::DVec3,
    /// The point without the object snap.
    unsnapped: glam::DVec3,
    snapped: bool,
    tangent_obj: Option<crate::snap::TangentObject>,
    deferred: Option<crate::snap::DeferredPick>,
    /// The Nearest snap was on when the click came.
    nearest_on: bool,
}

/// What came of a click: a result for the command, or `Break` when the click
/// was refused or a list now waits for the choice.
type ClickOutcome = ControlFlow<(), Option<CmdResult>>;

/// The object and the point that the command took from a click, for a
/// recorded script.
type Clicked = (Option<Handle>, glam::DVec3);

impl OpenCADStudio {
    /// Gives the click at the cursor to the running command.
    pub(super) fn click_command(&mut self, i: usize, click: &PaneClick) -> Task<Message> {
        if self.tabs[i].active_cmd.as_ref().is_some_and(|cmd| {
            cmd.block_parameter_test().and_then(|c| c.block_parameter_target()).is_some() && cmd.input_kind().wants_text()
        }) {
            if let Some(task) = self.try_dyn_commit() {
                return task;
            }
        }
        let point = self.command_click_point(i, click);

        self.push_modifier_keys_to_cmd(i);
        let mut clicked = (None, point.world);
        let result = match self.feed_command_click(i, click, point, &mut clicked) {
            ControlFlow::Break(()) => return Task::none(),
            ControlFlow::Continue(result) => result,
        };

        let panel_updates = self.tabs[i]
            .active_cmd
            .as_mut()
            .map(|c| c.plugin_command_mut().map_or(Vec::new(), |c| c.take_pending_panel_updates()))
            .unwrap_or_default();
        self.apply_panel_or_dialog_updates(panel_updates);

        if !matches!(
            result,
            Some(crate::command::CmdResult::Edit(DocumentEdit::CommitDimension { .. }))
        ) {
            self.sync_dimension_snaps(i);
        }
        let task = result.map(|r| {
            self.record_click(clicked.0, clicked.1);
            self.apply_cmd_result(r)
        });
        let mut sel = self.tabs[i].scene.selection.borrow_mut();
        sel.input.left_down = false;
        sel.input.left_press_pos = None;
        sel.input.left_press_time = None;
        sel.input.left_dragging = false;
        drop(sel);
        self.arm_resolved_command_snap_dwell(i, click.p_full);
        task.unwrap_or_else(Task::none)
    }

    /// Hands the click to the kind of step that the command is at.
    fn feed_command_click(
        &mut self,
        i: usize,
        click: &PaneClick,
        point: ClickPoint,
        clicked: &mut Clicked,
    ) -> ClickOutcome {
        let world_pt = point.world;
        let structure_point = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.object_point_pick().is_some_and(|c| c.needs_structure_point_pick()))
            .unwrap_or(false);
        if structure_point {
            return ControlFlow::Continue(self.click_structure_point(i, world_pt));
        }
        if self.tabs[i].active_cmd.as_ref().map(|c| c.needs_entity_pick()).unwrap_or(false) {
            return self.click_entity(i, click, world_pt, clicked);
        }
        let needs_tan = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.tangent_input().is_some_and(|c| c.needs_tangent_pick()))
            .unwrap_or(false);
        if needs_tan {
            let Some(obj) = point.tangent_obj else {
                self.command_line
                    .push_info(crate::t!("Select a tangent object.").as_ref());
                return ControlFlow::Continue(None);
            };
            return ControlFlow::Continue(
                self.tabs[i]
                    .active_cmd
                    .as_mut()
                    .map(|c| crate::command::tangent_point(&mut **c, obj, world_pt)),
            );
        }
        if !self.command_point_allowed(i, world_pt) {
            return ControlFlow::Continue(None);
        }
        self.click_point_step(i, point, clicked)
    }

    /// What the running command wants from this click.
    fn click_step(&self, i: usize) -> ClickStep {
        // A committed window corner must stay free of the Ortho/Polar
        // lock too, so the picked rectangle isn't flattened (#291).
        let is_window_corner = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.drag_selection().is_some_and(|c| c.window_corner_pick()))
            .unwrap_or(false);
        // An internal-point pick commits the bare cursor position (#2009).
        let raw_pick = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|c| c.point_step_details().is_some_and(|cap| cap.wants_raw_point()));
        let entity_pick = self.tabs[i]
            .active_cmd
            .as_ref()
            .filter(|c| c.needs_entity_pick());
        let picks_entity = entity_pick.is_some();
        let takes_points =
            entity_pick.is_some_and(|command| command.entity_pick_options().is_some_and(|c| c.entity_pick_accepts_points()));
        let skips_hover =
            entity_pick.is_some_and(|command| command.entity_pick_options().is_some_and(|c| c.entity_pick_skips_hover()));
        let is_gathering = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|c| c.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()));
        let needs_tan = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.tangent_input().is_some_and(|c| c.needs_tangent_pick()))
            .unwrap_or(false);
        let uses_command_cursor_plane = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.cursor_constraint().and_then(|c| c.cursor_plane()))
            .is_some();
        ClickStep {
            picks_entity,
            takes_points,
            skips_hover,
            is_gathering,
            needs_tan,
            raw_pick,
            free_point: is_window_corner || raw_pick,
            uses_command_cursor_plane,
        }
    }

    /// Snaps and constrains the click as the preview of the move did.
    fn command_click_point(&mut self, i: usize, click: &PaneClick) -> ClickPoint {
        let &PaneClick { p, p_full, bounds, ref edit_cam, .. } = click;
        // Keep the visible discrete candidate only as a ranking hint for
        // this click. The snap engine MUST rediscover it from the actual
        // clicked geometry; we never commit a stale cached coordinate.
        // Results on the tab are canvas-space, while the snap engine
        // receives tile-local pixels.
        let visible_before_click = self.tabs[i].snap_result.filter(|hit| {
            let dx = hit.screen.x - p_full.x;
            let dy = hit.screen.y - p_full.y;
            dx * dx + dy * dy <= self.snapper.osnap_radius_px.powi(2)
        });
        self.tabs[i].snap_result = None;
        let nearest_on = self.snapper.is_on(crate::snap::SnapType::Nearest);
        // Cursor → model point (viewport camera inside a viewport,
        // else paper sheet → model). Model space throughout.
        let raw = self.cursor_model_point(i, edit_cam, p, bounds);
        let view = self.click_view(i, click);
        let step = self.click_step(i);
        let at = CommandClick { click, view, raw, step };
        let snap_hit = self.snap_command_click(i, at, visible_before_click);
        let guides = self.click_guides(i, at, snap_hit);
        let pt = self.constrained_click_point(i, at, snap_hit, guides);
        let unsnapped = self.unsnapped_click_point(i, at, guides);
        let world = if step.skips_hover {
            raw
        } else if step.takes_points {
            snap_hit.map_or(raw, |hit| hit.world)
        } else {
            pt
        };
        ClickPoint {
            world,
            unsnapped,
            snapped: snap_hit.is_some(),
            tangent_obj: snap_hit.and_then(|hit| hit.tangent_obj),
            deferred: snap_hit.and_then(|hit| hit.deferred),
            nearest_on,
        }
    }

    /// The object snap of a click. Also remembers it for the point record.
    fn snap_command_click(
        &mut self,
        i: usize,
        at: CommandClick,
        visible_before_click: Option<SnapResult>,
    ) -> Option<SnapResult> {
        let CommandClick { click, view, raw, step } = at;
        let edit_cam = &click.edit_cam;
        let PaneView { bounds, view_rot, eye } = view;
        let ClickStep { picks_entity, takes_points, skips_hover, is_gathering, needs_tan, .. } = step;
        // An entity pick (unless it also takes snapped points) or a
        // selection gather never snaps, so it skips the snap candidate
        // query too.
        let skips_snap = (picks_entity
            && (!takes_points || skips_hover))
            || is_gathering;
        let click_source_started = crate::perf::enabled().then(Instant::now);
        let all_wires = self.pane_wires(i, edit_cam, bounds);
        let click_source_ms = crate::perf::elapsed_ms(click_source_started);
        let click_wire_count = all_wires.len();
        let click_query_started = crate::perf::enabled().then(Instant::now);
        let snap_candidates = if skips_snap {
            scene::pick::interaction_index::InteractionCandidates::pending(all_wires.wires)
        } else {
            self.tabs[i].scene.interaction_candidates_near(
                all_wires,
                raw,
                view_rot,
                eye,
                bounds,
                self.snapper.osnap_radius_px,
            )
        };
        let click_query_ms = crate::perf::elapsed_ms(click_query_started);
        let click_evaluate_started = crate::perf::enabled().then(Instant::now);
        let mut snap_hit = if skips_snap {
            // OSNAPZ follows the tab's UCS and elevation (#5366).
            self.sync_osnap_z_plane(i, view_rot);
            None
        } else {
            self.snap_click_wires(i, at, &snap_candidates, visible_before_click)
        };
        let click_frame = self.snap_click_beyond_wires(i, at, &mut snap_hit);
        let click_evaluate_ms = crate::perf::elapsed_ms(click_evaluate_started);
        if crate::perf::enabled()
            && click_source_ms + click_query_ms + click_evaluate_ms >= 1.0
        {
            crate::perf_record!(
                "[perf] snap-click source={click_source_ms:.2}ms query={click_query_ms:.2}ms evaluate={click_evaluate_ms:.2}ms input_wires={click_wire_count} candidates={} snap_on={} snap3d_on={} tangent={needs_tan}",
                snap_candidates.len(),
                self.snapper.snap_enabled,
                self.snapper.snap3d_enabled,
            );
        }
        if step.raw_pick {
            snap_hit = None;
        }
        // OSNAPZ also covers the hits merged in above (sheet
        // viewports, solid faces, the command's original geometry).
        snap_hit = snap_hit.map(|hit| self.snapper.on_osnap_z_plane(hit));
        self.pending.pending_click_snap = snap_hit.map(|hit| (hit, click_frame));
        snap_hit
    }

    /// Object snap of a click against the wires near the cursor.
    fn snap_click_wires(
        &mut self,
        i: usize,
        at: CommandClick,
        snap_candidates: &InteractionCandidates,
        visible_before_click: Option<SnapResult>,
    ) -> Option<SnapResult> {
        let CommandClick { click: &PaneClick { p, .. }, view, raw, step } = at;
        let PaneView { bounds, view_rot, eye } = view;
        let ClickStep { picks_entity, needs_tan, free_point, .. } = step;
        // Probe the active OTRACK ray before snapping so its geometry
        // intersection can be tested in the same candidate pass.
        let tracking_probe = if !picks_entity && !needs_tan && !free_point {
            self.active_otrack_hit(
                i,
                raw,
                None,
                self.point_input.last_point,
                true,
                PaneView { bounds, view_rot, eye },
            )
        } else {
            None
        };
        // OSNAPZ follows the tab's UCS and elevation (#5366).
        self.sync_osnap_z_plane(i, view_rot);
        if needs_tan {
            self.snapper.snap_tangent_only(
                raw.as_vec3(),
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
                        raw,
                        base,
                        PaneView { bounds, view_rot, eye },
                    )
                })
            };
            let additional_rays =
                tracking_probe.map(|track| [(track.base, track.base + track.dir)]);

            self.snapper.snap_with_additional_construction_rays_stable(
                raw,
                p,
                snap_candidates,
                view_rot,
                eye,
                bounds,
                go,
                gr,
                construction_ray,
                additional_rays.as_ref().map_or(&[], |rays| rays.as_slice()),
                visible_before_click,
            )
        }
    }

    /// Adds the snaps that the pane's own wires do not have: through a layout
    /// viewport, on solid faces, on point clouds and on what the command
    /// edits. Returns the frame of the viewport that the snap came through.
    fn snap_click_beyond_wires(
        &mut self,
        i: usize,
        at: CommandClick,
        snap_hit: &mut Option<SnapResult>,
    ) -> Option<crate::scene::viewport_ref::ViewportFrame> {
        let CommandClick { click, view, raw, step } = at;
        let &PaneClick { p, p_full, ref edit_cam, .. } = click;
        let PaneView { bounds, view_rot, eye } = view;
        let ClickStep { picks_entity, needs_tan, free_point, .. } = step;
        // Paper-space snapping through layout viewports. Mirrors
        // the cursor-move pass: the click recomputes snapping from
        // scratch, so the viewport query has to run here too. The hit
        // comes back already projected onto the sheet.
        let mut click_frame: Option<crate::scene::viewport_ref::ViewportFrame> = None;
        if edit_cam.is_none() && !picks_entity && !needs_tan {
            if let Some((vp_hit, frame)) =
                self.paper_viewport_snap(i, p_full, (bounds.width, bounds.height), raw)
            {
                let merged = crate::snap::merge_snap(*snap_hit, Some(vp_hit), p_full);
                if merged.is_some_and(|hit| hit.viewport.is_some()) {
                    click_frame = Some(frame);
                }
                *snap_hit = merged;
            }
        }
        // Solid mesh snaps (faces and drawn solid edges), mirroring
        // the cursor-move pass so click and preview agree. Merged
        // before the accepted-snap record so face sources associate.
        if !picks_entity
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
                *snap_hit = crate::snap::merge_snap(*snap_hit, face_hit, p);
            }
        }
        if !picks_entity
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
            *snap_hit = crate::snap::merge_snap(*snap_hit, cloud_hit, p);
        }
        // Mouse-up must resolve the same original snap as mouse-move;
        // otherwise the highlighted reference point and committed
        // STRETCH destination could disagree.
        *snap_hit = crate::snap::merge_snap(
            *snap_hit,
            self.command_original_snap_hit(i, p, view_rot, eye, bounds),
            p,
        );
        click_frame
    }

    /// The axis lock and tracking lines that hold this click.
    fn click_guides(&mut self, i: usize, at: CommandClick, snap_hit: Option<SnapResult>) -> ClickGuides {
        let CommandClick { view, raw, step, .. } = at;
        let PaneView { bounds, view_rot, eye } = view;
        let ClickStep { picks_entity, needs_tan, free_point, uses_command_cursor_plane, .. } = step;
        let elevation = self.drafting_elevation(i);
        // ORTHO / polar draw from the last point, or in a command's
        // own plane from the base the command names.
        let drafting_base = if uses_command_cursor_plane {
            self.command_drafting_base(i)
        } else {
            self.point_input.last_point
        };
        let axis_lock = if let Some(base) = self.point_input.last_point {
            self.active_axis_lock(
                i,
                raw,
                base,
                !picks_entity
                    && !needs_tan
                    && !free_point
                    && !uses_command_cursor_plane,
            )
        } else {
            self.keys.axis_lock_dir = None;
            None
        };
        // An object pick tests the bare cursor: tracking from the
        // previous point would pull it off the object under it.
        let otrack = if axis_lock.is_none() && !picks_entity {
            self.active_otrack_hit(
                i,
                raw,
                snap_hit,
                self.point_input.last_point,
                !free_point,
                PaneView { bounds, view_rot, eye },
            )
        } else {
            None
        };
        ClickGuides { elevation, drafting_base, axis_lock, otrack }
    }

    /// The snapped click on the guides, or where typed values put it.
    fn constrained_click_point(
        &mut self,
        i: usize,
        at: CommandClick,
        snap_hit: Option<SnapResult>,
        guides: ClickGuides,
    ) -> glam::DVec3 {
        let CommandClick { click: &PaneClick { p, .. }, view, raw, step } = at;
        let PaneView { bounds, view_rot, eye } = view;
        let ClickStep { picks_entity, free_point, uses_command_cursor_plane, .. } = step;
        let ClickGuides { elevation, drafting_base, axis_lock, otrack } = guides;
        // Snap runs in model space; the result is already model.
        let mut pt = snap_hit.map(|s| s.world).unwrap_or(raw);
        // When no UCS is active clamp to world XY; with a UCS the point is
        // already constrained to that plane by the ray–plane intersection.
        // A genuine 3D object snap keeps its elevation — only grid snaps
        // and misses are flattened.
        let clamp_world_xy = self.tabs[i].active_ucs.is_none()
            && !uses_command_cursor_plane
            && !snap_keeps_elevation(snap_hit.map(|s| s.snap_type));
        if clamp_world_xy {
            pt.z = elevation;
        }
        if let (Some(dir), Some(base)) = (axis_lock, self.point_input.last_point) {
            pt = axis_lock_apply(pt, base, dir);
            if clamp_world_xy {
                pt.z = elevation;
            }
        }
        if let Some(h) = otrack.filter(|_| {
            // Match the hover path: preserve exact object snaps, but
            // allow Extension to resolve a crossing with OTRACK.
            !snap_hit.is_some_and(|s| {
                !matches!(
                    s.snap_type,
                    crate::snap::SnapType::Grid | crate::snap::SnapType::Extension
                )
            })
        }) {
            // Commit the actual OTRACK intersection, not the cursor
            // projection onto Extension.
            pt = h.aligned;
            if clamp_world_xy {
                pt.z = elevation;
            }
        } else if axis_lock.is_none()
            && !free_point
            && !picks_entity
            && !snap_hit.is_some_and(|s| s.snap_type != crate::snap::SnapType::Grid)
        {
            // Object snap wins over ortho/polar — a snapped point
            // commits as-is. Grid snap still combines. (#132)
            if let Some((point, _)) = drafting_base
                .and_then(|base| self.drafting_point(
                    i,
                    p,
                    pt,
                    base,
                    PaneView { bounds, view_rot, eye },
                ))
            {
                pt = point;
            }
        }
        pt = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.cursor_constraint().and_then(|c| c.cursor_axis()))
            .and_then(|(origin, direction)| {
                command_axis_point(snap_hit, p, bounds, view_rot, eye, origin, direction)
            })
            .unwrap_or(pt);
        // A click while dynamic-input fields hold typed values
        // commits the CONSTRAINED point — the same resolution
        // the preview shows and Enter would commit (#356).
        if !picks_entity
            && self.tabs[i].active_cmd.is_some()
            && self.tabs[i].dyn_fields.iter().any(|f| f.buffer.is_some())
        {
            self.tabs[i].last_cursor_world = pt;
            if let Some(r) = self.dyn_resolve_point() {
                pt = r;
            }
        }
        pt
    }

    /// Unsnapped equivalent of this click (used if a curved Tangent
    /// snap has no valid contact on visible linework and Nearest is off).
    fn unsnapped_click_point(&mut self, i: usize, at: CommandClick, guides: ClickGuides) -> glam::DVec3 {
        let CommandClick { click: &PaneClick { p, .. }, view, raw, step } = at;
        let PaneView { bounds, view_rot, eye } = view;
        let ClickStep { picks_entity, free_point, uses_command_cursor_plane, .. } = step;
        let ClickGuides { elevation, drafting_base, axis_lock, otrack } = guides;
        let mut u = raw;
        let clamp_u = self.tabs[i].active_ucs.is_none() && !uses_command_cursor_plane;
        if clamp_u {
            u.z = elevation;
        }
        if let (Some(dir), Some(base)) = (axis_lock, self.point_input.last_point) {
            u = axis_lock_apply(u, base, dir);
            if clamp_u {
                u.z = elevation;
            }
        } else if let Some(h) = otrack {
            u = h.aligned;
            if clamp_u {
                u.z = elevation;
            }
        } else if !free_point && !picks_entity {
            if let Some((point, _)) = drafting_base
                .and_then(|base| self.drafting_point(
                    i,
                    p,
                    u,
                    base,
                    PaneView { bounds, view_rot, eye },
                ))
            {
                u = point;
            }
        }
        if !picks_entity
            && self.tabs[i].active_cmd.is_some()
            && self.tabs[i].dyn_fields.iter().any(|f| f.buffer.is_some())
        {
            self.tabs[i].last_cursor_world = u;
            if let Some(r) = self.dyn_resolve_point() {
                u = r;
            }
        }
        u
    }

    /// A click for a step that wants an object with a point structure: here
    /// it found none.
    fn click_structure_point(&mut self, i: usize, pick_wcs: glam::DVec3) -> Option<CmdResult> {
        let msg = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.object_point_pick().map_or("No object near click.", |c| c.object_pick_miss_message()))
            .unwrap_or("No object near click.");
        if msg.is_empty() {
            self.tabs[i]
                .active_cmd
                .as_mut()
                .map(|c| c.on_point(pick_wcs))
        } else {
            self.command_line.push_error(msg);
            None
        }
    }

    /// A click for a step that picks an object.
    fn click_entity(
        &mut self,
        i: usize,
        click: &PaneClick,
        pick_wcs: glam::DVec3,
        clicked: &mut Clicked,
    ) -> ClickOutcome {
        let &PaneClick { p, bounds, ref edit_cam, .. } = click;
        let pick_aperture = crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box);
        let (view_rot, eye, all_wires) = self.pick_view(i, edit_cam, bounds);
        // The hit test runs at the cursor, so the candidates come from
        // around the cursor too: an object snap that pulled `world_pt`
        // onto a nearby point would leave the object under the pick
        // box out of the set, and the click became that point (#4016).
        let click_candidates = self.tabs[i].scene.interaction_pick_candidates_near(
            all_wires,
            self.cursor_model_point(i, edit_cam, p, bounds),
            view_rot,
            eye,
            bounds,
            pick_aperture * 2.0,
        );
        let view = PaneView { bounds, view_rot, eye };
        let (hit, drawn_layer) = self.entity_under_click(i, p, view, &click_candidates);
        // A dimension pick inside a viewport measures the model
        // geometry shown there, never the viewport entity itself: with
        // nothing under the cursor the click is a sheet point (#3203).
        let hit = hit.filter(|&handle| {
            !self.command_measures_parts(i)
                || !matches!(
                    self.tabs[i].scene.session.document.get_entity(handle),
                    Some(document::EntityType::Viewport(_))
                )
        });
        // Selection cycling: where two or more objects overlap under
        // the pick box, the list box picks which one the command gets.
        // Commands that read more than the object and the point (a
        // solid's face, a dimension's measured edge, an injected
        // body) keep the nearest hit.
        let plain_pick = self.tabs[i].active_cmd.as_ref().is_some_and(|c| {
            !c.entity_pick_options().is_some_and(|c| c.entity_pick_uses_surface_point())
                && !c.dimension_input().is_some_and(|c| c.measures_through_viewports())
                && !c.pick_injection().is_some_and(|c| c.inject_before_entity_pick())
        });
        if hit.is_some()
            && plain_pick
            && self.selection_ui.selection_cycling == 2
            && self.offer_entity_cycle(i, click, view, &click_candidates, pick_wcs)
        {
            return ControlFlow::Break(());
        }
        match hit {
            Some(handle) => self.pick_clicked_entity(i, click, view, (handle, drawn_layer), clicked),
            None => self.click_beside_entities(i, click, pick_wcs),
        }
    }

    /// The object that a pick at `p` takes, and the layer the part under the
    /// cursor is drawn on, which on a block reference is not always the
    /// reference's own.
    fn entity_under_click(
        &self,
        i: usize,
        p: Point,
        view: PaneView,
        click_candidates: &InteractionCandidates,
    ) -> (Option<Handle>, Option<std::sync::Arc<str>>) {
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
                .interaction_candidate_handles(click_candidates)
        } else {
            None
        };
        let mut drawn_layer = None;
        let hit = scene::pick::hit_test::click_hit_wire(
            p,
            click_candidates,
            PaneView { bounds, view_rot, eye },
            self.tabs[i].scene.lineweights_shown(),
            pick_aperture,
            &self.tabs[i].scene.draw_depth_map(),
        )
        .and_then(|wire| {
            drawn_layer = wire.effective_layer().cloned();
            Scene::handle_from_wire_name(&wire.name)
        })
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
                let hatches = self.tabs[i].scene.insert_hatches_for_click();
                let handle = scene::pick::hit_test::click_hit_insert_hatch(
                    p,
                    hatches.as_ref(),
                    PaneView { bounds, view_rot, eye },
                    pick_aperture,
                    &self.tabs[i].scene.draw_depth_map(),
                    candidate_handles.as_ref(),
                )?;
                drawn_layer = scene::pick::hit_test::insert_hatch_layer_at(
                    p,
                    hatches.as_ref(),
                    handle,
                    view_rot,
                    eye,
                    bounds,
                    pick_aperture,
                );
                Some(handle)
            })?
        })
        .or_else(|| {
            include_fills.then(|| {
                self.tabs[i].scene.solid_click_hit(
                    p,
                    view_rot,
                    eye,
                    bounds,
                    candidate_handles.as_ref(),
                )
            })?
        })
        .or_else(|| {
            // A solid's edge: a face seen edge-on draws only there.
            include_fills.then(|| {
                self.tabs[i].scene.solid_edge_hover_hit(
                    p,
                    view_rot,
                    eye,
                    bounds,
                    candidate_handles.as_ref(),
                    pick_aperture,
                )
            })?
        });
        (hit, drawn_layer)
    }

    /// Opens the list box when two or more objects overlap under the pick
    /// box. The choice there then answers the command.
    fn offer_entity_cycle(
        &mut self,
        i: usize,
        click: &PaneClick,
        view: PaneView,
        click_candidates: &InteractionCandidates,
        pick_wcs: glam::DVec3,
    ) -> bool {
        let &PaneClick { p, p_full, .. } = click;
        let PaneView { bounds, view_rot, eye } = view;
        let pick_aperture = crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box);
        let mut seen = std::collections::HashSet::new();
        let cands: Vec<Handle> = scene::pick::hit_test::click_hits_all(
            p,
            click_candidates,
            view_rot,
            eye,
            bounds,
            self.tabs[i].scene.lineweights_shown(),
            pick_aperture,
        )
        .into_iter()
        .filter_map(Scene::handle_from_wire_name)
        .filter(|&h| !self.tabs[i].scene.session.is_reference_only(h))
        .filter(|h| seen.insert(*h))
        .collect();
        if cands.len() >= 2 {
            self.selection_ui.cycle_candidates = Some(crate::app::SelectionCycle {
                tab_id: self.tabs[i].id,
                point: p_full,
                handles: cands,
                modifiers: None,
                entity_pick: Some(pick_wcs),
                before: None,
                live: None,
            });
            return true;
        }
        false
    }

    /// Whether the running command measures the part of an object that is
    /// under the cursor, also through layout viewports.
    fn command_measures_parts(&self, i: usize) -> bool {
        self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|c| c.dimension_input().is_some_and(|c| c.measures_through_viewports()))
    }

    /// The point that an object pick reports to the command.
    fn entity_pick_point(
        &self,
        i: usize,
        click: &PaneClick,
        view: PaneView,
        handle: Handle,
        pick_wcs: glam::DVec3,
        uses_surface_point: bool,
    ) -> glam::DVec3 {
        let &PaneClick { p, ref edit_cam, .. } = click;
        let PaneView { bounds, view_rot, eye } = view;
        if uses_surface_point {
            self.solid_pick_point(i, handle, edit_cam, p, PaneView { bounds, view_rot, eye })
                .or_else(|| {
                    self.tabs[i]
                        .active_cmd
                        .as_ref()
                        .is_some_and(|command| command.presspull().is_some_and(|c| c.entity_pick_deferred_hover()))
                        .then(|| {
                            self.profile_pick_point(i, handle, edit_cam, p, bounds)
                        })
                        .flatten()
                })
                .unwrap_or_else(|| {
                    let bounded_pick = self.tabs[i]
                        .active_cmd
                        .as_ref()
                        .is_some_and(|command| command.presspull().is_some_and(|c| c.entity_pick_deferred_hover()));
                    if bounded_pick
                        && matches!(
                            self.tabs[i].scene.session.document.get_entity(handle),
                            Some(document::EntityType::Solid3D(_)),
                        )
                    {
                        // The aperture caught an edge outside its face.
                        // Do not reinterpret the working-plane point as
                        // a hit on another cap of the same body.
                        glam::DVec3::NAN
                    } else {
                        pick_wcs
                    }
                })
        } else if self.command_measures_parts(i) {
            // A dimension pick measures the part of the object
            // under the cursor: a snap that pulled the point onto
            // a polyline corner would make the two segments there
            // a tie, and the first one won (#4672). On a solid,
            // body or surface the point is on its surface, where
            // the edge under the cursor is nearest (#4929).
            self.tabs[i]
                .scene
                .session
                .document
                .get_entity(handle)
                .filter(|e| crate::scene::sub_select::is_brep_entity(e))
                .and_then(|_| self.solid_pick_point(
                    i,
                    handle,
                    edit_cam,
                    p,
                    PaneView { bounds, view_rot, eye },
                ))
                .unwrap_or_else(|| self.cursor_model_point(i, edit_cam, p, bounds))
        } else {
            pick_wcs
        }
    }

    /// The direction the picked face or profile looks in.
    fn entity_pick_direction(
        &mut self,
        i: usize,
        handle: Handle,
        entity_pick_point: glam::DVec3,
    ) -> Option<glam::DVec3> {
        if matches!(
            self.tabs[i].scene.session.document.get_entity(handle),
            Some(document::EntityType::Solid3D(_))
        ) {
            self.tabs[i]
                .scene
                .solid_planar_face_normal_at(handle, entity_pick_point)
        } else {
            self.tabs[i]
                .scene
                .session.document
                .get_entity(handle)
                .and_then(|entity| {
                    crate::scene::model::sweep_model::extrusion_axis(
                        entity,
                        self.tabs[i].ucs_xform().axes().3.to_array(),
                    )
                })
                .map(glam::DVec3::from_array)
        }
    }

    /// Gives the object under the click to the command.
    fn pick_clicked_entity(
        &mut self,
        i: usize,
        click: &PaneClick,
        view: PaneView,
        (handle, drawn_layer): (Handle, Option<std::sync::Arc<str>>),
        clicked: &mut Clicked,
    ) -> ClickOutcome {
        let pick_wcs = clicked.1;
        let uses_surface_point = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.entity_pick_options().is_some_and(|c| c.entity_pick_uses_surface_point()));
        let entity_pick_point =
            self.entity_pick_point(i, click, view, handle, pick_wcs, uses_surface_point);
        let entity_pick_direction = if uses_surface_point && entity_pick_point.is_finite() {
            self.entity_pick_direction(i, handle, entity_pick_point)
        } else {
            None
        };
        // A dimension pick on a block reference measures the
        // nested entity under the click, as a pick through a
        // viewport does.
        let nested = if self.command_measures_parts(i)
            && matches!(
                self.tabs[i].scene.session.document.get_entity(handle),
                Some(document::EntityType::Insert(_))
            ) {
            let scene = &self.tabs[i].scene;
            scene.resolve_measurable_entity(handle, entity_pick_point, None)
        } else {
            None
        };
        let (handle, block_path) = match &nested {
            Some((entity, path)) => {
                let nested_handle = entity.as_entity().handle();
                (
                    if nested_handle.is_valid() {
                        nested_handle
                    } else {
                        handle
                    },
                    path.clone(),
                )
            }
            None => (handle, Vec::new()),
        };
        // Some commands (e.g. SS_CATCHMENT) need the entity
        // body before `on_entity_pick` can advance.
        let inject_first = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.pick_injection().is_some_and(|c| c.inject_before_entity_pick()))
            .unwrap_or(false);
        // A dimension pick on a solid, body or surface measures
        // the edge under the cursor (#4929).
        let edge_line = if nested.is_none()
            && self.command_measures_parts(i)
        {
            self.tabs[i].scene.picked_edge_line(handle, entity_pick_point)
        } else {
            None
        };
        if inject_first {
            if let Some(entity) = nested
                .map(|(entity, _)| entity)
                .or(edge_line)
                .or_else(|| self.tabs[i].scene.session.document.get_entity(handle).cloned())
            {
                let tab = &mut self.tabs[i];
                if let Some(cmd) = tab.active_cmd.as_mut() {
                    if let Some(c) = cmd.pick_injection_mut() {
                        c.inject_picked_entity(entity);
                        if let Some(layer) = &drawn_layer {
                            c.inject_picked_layer(layer);
                        }
                        c.inject_picked_from(&tab.scene.session.document);
                    }
                }
            }
        }

        if !self.dimension_acquisition_allowed(i, None) {
            self.finish_command_click(i);
            return ControlFlow::Break(());
        }
        *clicked = (Some(handle), entity_pick_point);
        let shift = self.keys.shift_down;
        let refusal = self.entity_pick_refusal(i, handle);
        let result = self.tabs[i].active_cmd.as_mut().map(|c| {
            // Shift-swap state for TRIM/EXTEND (#336).
            if let Some(c) = c.modifier_keys_mut() { c.set_shift(shift) }
            if let Some(c) = c.entity_pick_options_mut() { c.set_entity_pick_direction(entity_pick_direction) }
            refusal.unwrap_or_else(|| c.on_entity_pick(handle, entity_pick_point))
        });
        self.record_dimension_entity_points(i, None, handle, block_path);
        self.load_picked_entity(i, handle);
        ControlFlow::Continue(result)
    }

    /// Fills the edit commands that read the picked object themselves.
    fn load_picked_entity(&mut self, i: usize, handle: Handle) {
        // HATCHEDIT: after pick, inject hatch model data into the command. A
        // command that edits a hatch already picked another one to take its
        // settings (#6522).
        if self.tabs[i].active_cmd.as_ref().is_some_and(|c| {
            c.name() == "HATCHEDIT"
                && c.hatch_panel().is_none_or(|panel| panel.hatch_panel_edit().is_none())
        }) {
            if let Some(cmd) = self.hatchedit_on(i, handle) {
                use crate::command::CadCommand;
                self.command_line.push_info(&cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
            } else {
                self.command_line
                    .push_error(crate::t!("HATCHEDIT: not a hatch entity.").as_ref());
                self.tabs[i].active_cmd = None;
            }
        }
        // DIMTEDIT: inject cloned entity via trait.
        let needs_inject = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| matches!(c.name(), "DIMTEDIT"))
            .unwrap_or(false);
        if needs_inject {
            if let Some(entity) =
                self.tabs[i].scene.session.document.get_entity(handle).cloned()
            {
                if let Some(cmd) = self.tabs[i].active_cmd.as_mut() {
                    if let Some(c) = cmd.pick_injection_mut() { c.inject_picked_entity(entity) }
                    let prompt = cmd.prompt();
                    self.command_line.push_info(&prompt);
                }
            }
        }
    }

    /// A click of an object pick with no object under it.
    fn click_beside_entities(&mut self, i: usize, click: &PaneClick, pick_wcs: glam::DVec3) -> ClickOutcome {
        let &PaneClick { p, p_full, bounds, ref edit_cam, .. } = click;
        if self.command_measures_parts(i) {
            let per_px = self.tabs[i].scene.view_state.camera.borrow().ortho_size() as f64 * 2.0
                / (bounds.height as f64).max(1.0);
            let result = self.try_dimension_viewport_entity_pick(
                i,
                pick_wcs,
                crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box) as f64 * per_px,
            );
            if result.is_some() {
                return ControlFlow::Continue(result);
            }
        }
        let takes_points = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.entity_pick_options().is_some_and(|c| c.entity_pick_accepts_points()));
        if takes_points {
            let pending = self.pending.pending_click_snap.take();
            if !self.record_accepted_snap(
                i,
                pending.map(|(hit, _)| hit),
                pending.and_then(|(_, frame)| frame),
                pick_wcs,
            ) {
                self.finish_command_click(i);
                return ControlFlow::Break(());
            }
            self.refresh_command_point_pick_context(i);
            let result = self.tabs[i]
                .active_cmd
                .as_mut()
                .map(|command| command.on_point(pick_wcs));
            return ControlFlow::Continue(result);
        }
        if let Some(result) = self.tabs[i]
            .active_cmd
            .as_mut()
            .and_then(|command| command.drag_selection_mut().and_then(|c| c.on_empty_pick(pick_wcs)))
        {
            return ControlFlow::Continue(Some(result));
        }
        let drags_selection = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.drag_selection().is_some_and(|c| c.accepts_drag_selection()));
        if drags_selection {
            let anchor_world = self.cursor_model_point(i, edit_cam, p, bounds);
            let mut selection = self.tabs[i].scene.selection.borrow_mut();
            selection.gesture.box_anchor = Some(p_full);
            selection.gesture.box_current = Some(p_full);
            selection.gesture.box_anchor_world = Some(anchor_world);
            if !selection.gesture.box_crossing_locked {
                selection.gesture.box_crossing = false;
            }
        } else {
            self.command_line
                .push_info(crate::t!("Nothing found at that point.").as_ref());
        }
        ControlFlow::Continue(None)
    }

    /// A click for a step that takes a point.
    fn click_point_step(&mut self, i: usize, point: ClickPoint, clicked: &mut Clicked) -> ClickOutcome {
        let ClickPoint { world: world_pt, unsnapped, snapped, tangent_obj, deferred, nearest_on } = point;
        // A scalar typed into the dynamic-input box but not
        // yet confirmed with Enter is applied before the
        // point pick — e.g. an OFFSET distance typed and then
        // clicked takes effect rather than being discarded.
        let wants_text = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.input_kind().wants_text())
            .unwrap_or(false);
        if wants_text {
            if let Some(text) = self.tabs[i]
                .dyn_fields
                .iter()
                .find_map(|f| f.buffer.clone())
            {
                // As at the command line, the step's reader
                // evaluates the text.
                let text = text.trim().to_string();
                self.recorded(|_| Some(text.clone()), |_| ());
                if let Some(c) = self.tabs[i].active_cmd.as_mut() {
                    c.on_text_input(&text);
                }
                for f in self.tabs[i].dyn_fields.iter_mut() {
                    f.buffer = None;
                }
                self.tabs[i].dyn_active = 0;
            }
        }
        // Record what this point step accepted, alongside the point
        // itself: paper point, model point, viewport, frame and
        // geometry identity. Commands that don't care keep consuming
        // `world_pt` exactly as before.
        let pending = self.pending.pending_click_snap.take();
        if !self.record_accepted_snap(
            i,
            pending.map(|(hit, _)| hit),
            pending.and_then(|(_, frame)| frame),
            world_pt,
        ) {
            self.finish_command_click(i);
            return ControlFlow::Break(());
        }
        // An unsnapped first point on a solid face lands on the face.
        let world_pt = match self.apply_dynamic_ucs(snapped.then_some(world_pt)) {
            Some(on_face) if !snapped => on_face,
            _ => world_pt,
        };
        self.point_input.last_point = Some(world_pt);
        clicked.1 = world_pt;
        // The one-shot snap override is spent by this pick —
        // restore the running osnap configuration (#337).
        self.snapper.clear_override();
        self.dyn_ui.dyn_user_reshaped = false;
        self.dyn_ui.dyn_coord_absolute = self.prefs.dyn_pointer_absolute;
        self.dyn_ui.dyn_coord_wcs = false;
        self.dyn_ui.dyn_at_typed = false;
        self.sync_dyn_fields();
        self.reset_tracking_after_point();
        // A running Tangent snap may carry a tangent object; a
        // command can consume it to resolve a deferred tangent
        // (LINE tangent to two circles, which needs both). When
        // it does, sync last_point to the command's resolved
        // anchor since it replaced the picked coordinate.
        self.refresh_command_point_pick_context(i);
        let handled = self.tabs[i].active_cmd.as_mut().and_then(|c| {
            c.on_point_with_deferred(world_pt, tangent_obj, deferred)
        });
        let result = if handled.is_some() {
            if let Some(cap) = self.tabs[i].active_cmd.as_ref().and_then(|c| c.point_step_details()) {
                if let Some(a) = cap.resolved_anchor() {
                    self.point_input.last_point = Some(a);
                } else if cap.pending_anchor().is_some() {
                    // The click is not the line's start yet (#4808).
                    self.point_input.last_point = None;
                }
            }
            handled
        } else {
            let rejected_curved_tangent = tangent_obj.is_some()
                && !nearest_on
                && self.tabs[i]
                    .active_cmd
                    .as_ref()
                    .is_some_and(|c| c.tangent_input().is_some_and(|t| t.tangent_to_lines()));
            let fallback_pt = if rejected_curved_tangent {
                self.point_input.last_point = Some(unsnapped);
                clicked.1 = unsnapped;
                unsnapped
            } else {
                world_pt
            };
            let pick = crate::command::StepInput::Point(fallback_pt);
            self.prepare_hatch_boundaries(i, &pick);
            let result = self.tabs[i]
                .active_cmd
                .as_mut()
                .map(|c| c.on_point(fallback_pt));
            let result = self.hatch_at_another_height(i, &pick).or(result);
            self.sync_last_point_to_anchor(i);
            result
        };
        ControlFlow::Continue(result)
    }
}
