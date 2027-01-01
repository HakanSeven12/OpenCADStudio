use super::*;
use crate::command::result::DocumentEdit;

impl OpenCADStudio {
    /// Carry out on the faces picked of each partly selected solid in
    /// `handles` the solid edit `edit` makes of them, taking those solids out
    /// of `handles`. One picked only by edges and vertices has those moved by
    /// `transform`, or without one is left as it is. `true` when any was taken
    /// out.
    pub(in crate::app) fn picked_face_edits(
        &mut self,
        i: usize,
        handles: &mut Vec<Handle>,
        transform: Option<&crate::command::EntityTransform>,
        edit: impl Fn(Vec<crate::command::FacePick>, Handle) -> Option<crate::command::SolidEditRequest>,
    ) -> bool {
        let mut requests = Vec::new();
        let mut edges_only = false;
        handles.retain(|&handle| {
            let scene = &self.tabs[i].scene;
            // A mesh moves its own vertices.
            if matches!(scene.session.document.get_entity(handle), Some(document::EntityType::Mesh(_))) {
                return true;
            }
            let Some(parts) = scene.session.picked_parts(handle) else {
                return true;
            };
            let picks: Vec<_> = parts
                .iter()
                .filter(|(part, _)| crate::scene::is_face_part(**part))
                .map(|(_, point)| crate::command::FacePick::Add(glam::DVec3::from_array(*point)))
                .collect();
            if picks.is_empty() {
                match transform.map(|transform| scene.picked_vertex_moves(handle, transform)) {
                    Some(moves) if !moves.is_empty() => requests.push(crate::command::SolidEditRequest {
                        handle,
                        picks,
                        action: crate::command::SolidEditAction::MoveVertices(moves),
                    }),
                    _ => edges_only = true,
                }
                return false;
            }
            match edit(picks, handle) {
                Some(request) => {
                    requests.push(request);
                    false
                }
                None => true,
            }
        });
        if edges_only {
            self.command_line
                .push_error(crate::t!("Picked solid edges are not moved; pick faces instead.").as_ref());
        }
        let taken = edges_only || !requests.is_empty();
        for request in requests {
            let handle = request.handle;
            let _ = self.solid_edit(request);
            // The edit renumbers the faces: the part pick is spent.
            self.tabs[i].scene.session.selection_set.sub_parts.remove(&handle);
            self.tabs[i].scene.deselect_entity(handle);
        }
        taken
    }

    /// Colour the picked faces and edges of the partly selected solids in
    /// `handles`, taking those solids out of it.
    pub(in crate::app) fn color_picked_parts(
        &mut self,
        i: usize,
        handles: &mut Vec<Handle>,
        color: document::types::Color,
    ) {
        use crate::command::{FacePick, SolidEditAction, SolidEditRequest};
        let mut requests = Vec::new();
        handles.retain(|&handle| {
            let session = &self.tabs[i].scene.session;
            let (Some(parts), Some(document::EntityType::Solid3D(_))) =
                (session.picked_parts(handle), session.document.get_entity(handle))
            else {
                return true;
            };
            let picks = |bit: u32| -> Vec<FacePick> {
                parts
                    .iter()
                    .filter(|(part, _)| **part & (crate::scene::SUB_PART_EDGE | crate::scene::SUB_PART_VERTEX) == bit)
                    .map(|(_, at)| FacePick::Add(glam::DVec3::from_array(*at)))
                    .collect()
            };
            for (picks, action) in [
                (picks(0), SolidEditAction::ColorFaces(color)),
                (picks(crate::scene::SUB_PART_EDGE), SolidEditAction::ColorEdges(color)),
            ] {
                if !picks.is_empty() {
                    requests.push(SolidEditRequest { handle, picks, action });
                }
            }
            false
        });
        for request in requests {
            let _ = self.solid_edit(request);
        }
    }

    /// Give the picked faces of the partly selected solids in `handles` the
    /// material `material` (`None`: that of the object), taking those solids
    /// out of it.
    pub(in crate::app) fn give_picked_faces_material(
        &mut self,
        i: usize,
        handles: &mut Vec<Handle>,
        material: Option<Handle>,
    ) {
        use crate::command::{FacePick, SolidEditAction, SolidEditRequest};
        let mut requests = Vec::new();
        handles.retain(|&handle| {
            let session = &self.tabs[i].scene.session;
            let (Some(parts), Some(document::EntityType::Solid3D(_))) =
                (session.picked_parts(handle), session.document.get_entity(handle))
            else {
                return true;
            };
            let picks: Vec<FacePick> = parts
                .iter()
                .filter(|(part, _)| crate::scene::is_face_part(**part))
                .map(|(_, at)| FacePick::Add(glam::DVec3::from_array(*at)))
                .collect();
            if picks.is_empty() {
                return true;
            }
            requests.push(SolidEditRequest { handle, picks, action: SolidEditAction::MaterialFaces(material) });
            false
        });
        for request in requests {
            let _ = self.solid_edit(request);
        }
    }

    pub(super) fn handle_transform_selected(
        &mut self,
        mut handles: Vec<Handle>,
        transform: crate::command::EntityTransform,
        keep_command: bool,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        handles.retain(|handle| {
            !self.tabs[i].scene.is_layer_locked(*handle)
                && !self.tabs[i].scene.native_edit_disabled(*handle)
        });
        // Faces picked on a solid (Ctrl+click) move or turn on their own;
        // the solid reshapes around them.
        let face_edits = self.picked_face_edits(i, &mut handles, Some(&transform), |picks, handle| {
            use crate::command::{EntityTransform, SolidEditAction};
            let action = match transform {
                EntityTransform::Translate(delta) => SolidEditAction::MoveFaces { from: glam::DVec3::ZERO, to: delta },
                EntityTransform::Rotate { center, axis, angle_rad } => {
                    SolidEditAction::RotateFaces { origin: center, axis, angle: angle_rad }
                }
                _ => return None,
            };
            Some(crate::command::SolidEditRequest { handle, picks, action })
        });
        if face_edits {
            self.tabs[i].scene.clear_preview_wire();
            self.tabs[i].snap_result = None;
        }
        if handles.is_empty() {
            self.tabs[i].active_cmd = None;
            return Some(Task::none());
        }
        if matches!(&transform, crate::command::EntityTransform::Translate(_)) {
            let scope = self.tabs[i].current_parametric_scope();
            handles = self.tabs[i]
                .scene
                .parametric_connected_handles(scope, &handles, false);
            handles.retain(|handle| {
                !self.tabs[i].scene.is_layer_locked(*handle)
                    && !self.tabs[i].scene.native_edit_disabled(*handle)
            });
        }
        // A fixed object stays where it is and the command says why, rather
        // than moving the rest of the selection and letting the solve pull it
        // back. The whole command is refused so a partial move is never
        // reported as a failure.
        if self.any_entity_is_fixed(i, &handles) {
            self.command_line
                .push_error(crate::app::properties::HELD_BY_FIXED);
            self.tabs[i].active_cmd = None;
            self.tabs[i].snap_result = None;
            self.tabs[i].scene.clear_preview_wire();
            self.restore_pre_cmd_tangent();
            return Some(Task::none());
        }
        let label = self.history_label_from_active_cmd(i, "MOVE");
        // A translation carries its complete connected constraint
        // component so each member keeps its own dimensions. Other
        // transforms retain their selected-object behavior.
        // Scaling a table rebuilds its picture block and its membership.
        let table_scale = matches!(
            transform,
            crate::command::EntityTransform::Scale { .. }
                | crate::command::EntityTransform::Affine(_)
        ) && handles.iter().any(|h| {
            matches!(
                self.tabs[i].scene.session.document.get_entity(*h),
                Some(document::EntityType::Table(_))
            )
        });
        let pending = self.begin_undo(i, label, handles.len(), !table_scale);
        let handles = self.tabs[i]
            .scene
            .transform_picked_segments(&handles, &transform);
        self.tabs[i].scene.transform_entities(&handles, &transform);
        self.apply_inferred_constraints(i, &handles);
        self.tabs[i].dirty = true;
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].snap_result = None;
        if keep_command {
            // The command goes on (MOCORO): show its next prompt.
            let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
            if let Some(p) = prompt {
                self.command_line.push_info(&p);
            }
        } else {
            self.tabs[i].active_cmd = None;
            self.restore_pre_cmd_tangent();
        }
        self.refresh_properties();
        if let Some(p) = pending {
            self.commit_undo_delta(i, p);
        }
        None
    }

    pub(super) fn handle_copy_selected(
        &mut self,
        mut handles: Vec<Handle>,
        transform: crate::command::EntityTransform,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        handles.retain(|handle| {
            !self.tabs[i].scene.is_layer_locked(*handle)
                && !self.tabs[i].scene.native_edit_disabled(*handle)
        });
        if handles.is_empty() {
            return Some(Task::none());
        }
        let label = self.history_label_from_active_cmd(i, "COPY");
        // Copying a dimension clones a *D block record, so gate delta on
        // the selection being dimension-free.
        let delta_safe = self.delta_copy_safe(i, &handles);
        let pending = self.begin_undo(i, label, handles.len(), delta_safe);
        let new_handles = self.tabs[i].scene.copy_entities(&handles, &transform);
        self.tabs[i].dirty = true;
        self.tabs[i].scene.session.deselect_all();
        let scene = &mut self.tabs[i].scene;
        let mut seen = rustc_hash::FxHashSet::default();
        let selection: Vec<_> = new_handles
            .into_iter()
            .flat_map(|handle| scene.handles_expanded_for_leader_annotations(&[handle]))
            .filter(|handle| seen.insert(*handle))
            .collect();
        scene.replace_selection_exact(&selection);
        self.tabs[i].scene.clear_preview_wire();
        let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
        if let Some(p) = prompt {
            self.command_line.push_info(&p);
        }
        self.queue_properties_refresh(i);
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        None
    }

    pub(super) fn handle_align_selected(&mut self, result: CmdResult) {
        let i = self.active_tab;
        let CmdResult::Edit(DocumentEdit::AlignSelected {
            mut handles,
            src1,
            dst1,
            angle_rad,
            scale,
        }) = result
        else {
            unreachable!("router only routes the matching variant");
        };
        handles.retain(|handle| {
            !self.tabs[i].scene.is_layer_locked(*handle)
                && !self.tabs[i].scene.native_edit_disabled(*handle)
        });
        if handles.is_empty() {
            self.tabs[i].active_cmd = None;
            self.tabs[i].snap_result = None;
            self.tabs[i].scene.clear_preview_wire();
            self.restore_pre_cmd_tangent();
        } else {
            let label = self.history_label_from_active_cmd(i, "ALIGN");
            // A chain of transform_entities on the same handles — the
            // recording keeps each entity's first (pre-align) image, so
            // it's delta-safe like a single transform.
            let pending = self.begin_undo(i, label, handles.len(), true);
            // Step 1: translate so src1 is at origin
            self.tabs[i]
                .scene
                .transform_entities(&handles, &crate::command::EntityTransform::Translate(-src1));
            // Step 2: uniform scale (only when != 1)
            if (scale - 1.0).abs() > 1e-4 {
                self.tabs[i].scene.transform_entities(
                    &handles,
                    &crate::command::EntityTransform::Scale {
                        center: glam::DVec3::ZERO,
                        factor: scale,
                    },
                );
            }
            // Step 3: rotate in the XY plane by angle_rad
            if angle_rad.abs() > 1e-4 {
                self.tabs[i].scene.transform_entities(
                    &handles,
                    &crate::command::EntityTransform::Rotate {
                        center: glam::DVec3::ZERO,
                        axis: glam::DVec3::Z,
                        angle_rad,
                    },
                );
            }
            // Step 4: translate to dst1
            self.tabs[i]
                .scene
                .transform_entities(&handles, &crate::command::EntityTransform::Translate(dst1));
            self.tabs[i].dirty = true;
            self.tabs[i].scene.session.deselect_all();
            for h in &handles {
                self.tabs[i].scene.select_entity(*h, false);
            }
            self.tabs[i].scene.clear_preview_wire();
            self.tabs[i].active_cmd = None;
            self.tabs[i].snap_result = None;
            self.restore_pre_cmd_tangent();
            self.command_line
                .push_output(crate::t!("ALIGN: applied.").as_ref());
            self.refresh_properties();
            if let Some(pd) = pending {
                self.commit_undo_delta(i, pd);
            }
        }
    }

    /// Drop an object taken out of STRETCH from the highlight and the temporary
    /// grips, leaving the vertex filtering of the other objects as it is.
    pub(in crate::app) fn remove_stretch_object_feedback(&mut self, i: usize, handle: Handle) {
        let tab = &mut self.tabs[i];
        tab.scene.deselect_entities(&[handle]);
        let grips = std::mem::take(&mut tab.selected_grips);
        let owners = std::mem::take(&mut tab.selected_grip_handles);
        for (owner, grip) in owners.into_iter().zip(grips) {
            if owner != handle {
                tab.selected_grip_handles.push(owner);
                tab.selected_grips.push(grip);
            }
        }
        tab.hot_grips.retain(|(owner, _)| *owner != handle);
        tab.scene
            .selection
            .borrow_mut()
            .clear_left_selection_gesture();
        self.grip_edit.grip_hover = None;
    }

    pub(super) fn handle_stretch_window(
        &mut self,
        state: crate::command::StretchSelectionState,
        action: Option<crate::command::StretchAction>,
    ) {
        use crate::command::{StretchAction, StretchSelectionState};
        let StretchSelectionState {
            mut handles,
            mut whole,
            areas,
            mut excluded_points,
            removed_handles,
            removing,
        } = state;
        let (subtract_area, pending_selection) = match action {
            Some(StretchAction::Subtract(sub)) => (Some(sub), None),
            Some(StretchAction::Resolve(sel)) => (None, Some(sel)),
            None => (None, None),
        };
        let i = self.active_tab;
        if let Some(sub) = &subtract_area {
            self.exclude_stretch_points(i, sub, &mut excluded_points);
        }

        if let Some(selection) = pending_selection {
            let (found, sel_whole, sel_removing) = self.stretch_selection_objects(i, selection);

            let filtered: Vec<Handle> = {
                let scene = &self.tabs[i].scene;
                found
                    .into_iter()
                    .filter(|&handle| {
                        !scene.is_layer_locked(handle)
                            && !scene.native_edit_disabled(handle)
                            && scene.passes_selection_filter(handle)
                    })
                    .collect()
            };
            let filtered_set: std::collections::HashSet<Handle> =
                filtered.iter().copied().collect();
            let removed_set: std::collections::HashSet<Handle> =
                removed_handles.iter().copied().collect();
            if sel_removing {
                handles.retain(|h| !filtered_set.contains(h));
                whole.retain(|h| !filtered_set.contains(h));
                let kept: std::collections::HashSet<Handle> = handles.iter().copied().collect();
                excluded_points.retain(|excluded| kept.contains(&excluded.handle));
            } else {
                for h in filtered {
                    if removed_set.contains(&h) {
                        continue;
                    }
                    if !handles.contains(&h) {
                        handles.push(h);
                    }
                    if sel_whole && !whole.contains(&h) {
                        whole.push(h);
                    }
                }
            }
        }

        let removed_set: std::collections::HashSet<Handle> =
            removed_handles.iter().copied().collect();
        handles.retain(|handle| {
            !removed_set.contains(handle)
                && !self.tabs[i].scene.is_layer_locked(*handle)
                && !self.tabs[i].scene.native_edit_disabled(*handle)
        });
        handles.sort_unstable_by_key(|handle| handle.value());
        handles.dedup();
        let handle_set: std::collections::HashSet<Handle> = handles.iter().copied().collect();
        whole.retain(|handle| handle_set.contains(handle));
        whole.sort_unstable_by_key(|handle| handle.value());
        whole.dedup();

        if handles.is_empty() {
            self.tabs[i].scene.session.deselect_all();
            self.refresh_selected_grips();
            self.command_line
                .push_output(crate::t!("STRETCH: nothing crosses the window.").as_ref());
        } else {
            self.show_stretch_plan(i, &handles, &whole, &areas, &excluded_points);
        }

        use crate::command::CadCommand;
        use crate::modules::draw::modify::stretch::StretchCommand;

        let wires = self.tabs[i].scene.wire_models_for(&handles);

        let mut cmd = StretchCommand::with_areas(handles, whole, wires, areas, excluded_points)
            .with_removed(removed_handles)
            .with_removing(removing);
        // with_areas resets transient modifier state; re-push it so a second
        // Shift+click before any pointer event still runs in Remove mode.
        if let Some(m) = cmd.modifier_keys_mut() {
            m.set_shift(self.keys.shift_down);
        }

        self.command_line.push_info(&CadCommand::prompt(&cmd));
        self.command_line
            .set_step_options(CadCommand::options(&cmd));
        self.tabs[i].active_cmd = Some(Box::new(cmd));
        self.push_ucs_to_cmd(i);
        self.sync_dyn_fields();
    }

    /// Take the points of the selected grips inside `sub` out of the stretch.
    fn exclude_stretch_points(
        &self,
        i: usize,
        sub: &crate::command::StretchArea,
        excluded_points: &mut Vec<crate::entities::transform::StretchExclusion>,
    ) {
        use crate::command::CompiledStretchAreas;
        use crate::entities::transform::{stretch_point_id_at, StretchExclusion};
        // Subtract only the vertex grips that STRETCH actually selected.
        // Testing whole entities would remove all of their vertices,
        // including points outside the subtraction area.
        let compiled_sub = CompiledStretchAreas::new(std::slice::from_ref(sub));
        for (&handle, grip) in self.tabs[i]
            .selected_grip_handles
            .iter()
            .zip(self.tabs[i].selected_grips.iter())
        {
            let world = grip.world;
            if !compiled_sub.contains(world) {
                continue;
            }
            let Some(point) = self.tabs[i]
                .scene.session.document.get_entity(handle)
                .and_then(|entity| stretch_point_id_at(entity, world))
            else {
                continue;
            };
            let exclusion = StretchExclusion::new(handle, point);
            if !excluded_points.contains(&exclusion) {
                excluded_points.push(exclusion);
            }
        }
    }

    /// The objects a STRETCH selection step finds, whether they move whole,
    /// and whether they leave the set instead.
    fn stretch_selection_objects(
        &mut self,
        i: usize,
        selection: crate::command::StretchSelection,
    ) -> (Vec<Handle>, bool, bool) {
        use crate::command::{StretchKeyword, StretchSelection};
        match selection {
            StretchSelection::Handles {
                handles: hs,
                whole: is_whole,
                removing: rem,
            } => (hs, is_whole, rem),
            StretchSelection::Box {
                a,
                b,
                plane,
                crossing,
                removing: rem,
            } => {
                let hs = self.stretch_box_objects(i, a, b, plane, crossing);
                (hs, false, rem)
            }
            StretchSelection::Polygon {
                mut points,
                plane: _,
                crossing,
                removing: rem,
            } => {
                let hs = if points.len() >= 3 {
                    points.push(points[0]);
                    self.path_pick_handles_3d(i, &points, true, crossing)
                } else {
                    Vec::new()
                };
                (hs, false, rem)
            }
            StretchSelection::Fence {
                points,
                removing: rem,
            } => {
                let hs = if points.len() >= 2 {
                    self.path_pick_handles_3d(i, &points, false, true)
                } else {
                    Vec::new()
                };
                (hs, true, rem)
            }
            StretchSelection::Keyword {
                keyword,
                removing: rem,
            } => {
                let kw = match keyword {
                    StretchKeyword::All => "ALL",
                    StretchKeyword::Last => "L",
                    StretchKeyword::Previous => "P",
                };
                let hs = self
                    .resolve_selection_keyword_handles(i, kw)
                    .unwrap_or_default();
                if hs.is_empty() {
                    // Separate literals so translation extractors can see
                    // each message (`t!(match …)` hides all three).
                    let message = match keyword {
                        StretchKeyword::Previous => crate::t!("No previous selection set."),
                        StretchKeyword::All => crate::t!("Nothing to select."),
                        StretchKeyword::Last => crate::t!("No last object."),
                    };
                    self.command_line.push_info(message.as_ref());
                }
                (hs, true, rem)
            }
        }
    }

    /// The objects a box from `a` to `b` on `plane` selects.
    fn stretch_box_objects(
        &mut self,
        i: usize,
        a: glam::DVec3,
        b: glam::DVec3,
        plane: crate::command::WorkingPlane,
        crossing: bool,
    ) -> Vec<Handle> {
        use crate::command::CompiledStretchAreas;
        // With no usable canvas the box is resolved on its plane below, never
        // as a world-XY box that ignores the plane and the crossing direction.
        let canvas_usable = {
            let (width, height) = self.tabs[i].scene.selection.borrow().view.vp_size;
            width > 1.0 && height > 1.0
        };
        let canvas = self.tabs[i].scene.selection.borrow().view.vp_size;
        if !canvas_usable {
            // No screen projection available (headless / mini view).
            // Resolve against the plane-aware area geometrically
            // instead of the old world-XY AABB that ignored both
            // the plane and the crossing direction.
            use crate::entities::transform::stretchable_points;
            match crate::command::StretchArea::try_box_on_plane(a, b, plane) {
                Ok(area) => {
                    let compiled =
                        CompiledStretchAreas::new(std::slice::from_ref(&area));
                    self.tabs[i]
                        .scene.session.document.entities()
                        .filter(|entity| {
                            stretchable_points(entity)
                                .iter()
                                .any(|point| compiled.contains(point.world))
                        })
                        .map(|entity| entity.common().handle)
                        .collect()
                }
                Err(_) => Vec::new(),
            }
        } else if plane.is_identity() {
            let bounds = iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: canvas.0,
                height: canvas.1,
            };
            let edit_cam = self.tabs[i]
                .scene
                .viewport_edit_frame(canvas)
                .map(|(cam, _)| cam);
            let (view_rot, eye, _) = self.pick_view(i, &edit_cam, bounds);
            let sa =
                crate::scene::pick::hit_test::world_to_screen(a, view_rot, eye, bounds);
            let sb =
                crate::scene::pick::hit_test::world_to_screen(b, view_rot, eye, bounds);
            self.box_selection_handles(i, &edit_cam, bounds, sa, sb, crossing)
                .0
        } else {
            let la = plane.to_local(a);
            let lb = plane.to_local(b);
            let min = la.min(lb);
            let max = la.max(lb);
            let corners = [
                plane.to_world(glam::DVec3::new(min.x, min.y, 0.0)),
                plane.to_world(glam::DVec3::new(max.x, min.y, 0.0)),
                plane.to_world(glam::DVec3::new(max.x, max.y, 0.0)),
                plane.to_world(glam::DVec3::new(min.x, max.y, 0.0)),
                plane.to_world(glam::DVec3::new(min.x, min.y, 0.0)),
            ];
            self.path_pick_handles_3d(i, &corners, true, crossing)
        }
    }

    /// Select the objects a stretch really moves and leave only the grips of
    /// the points it moves.
    fn show_stretch_plan(
        &mut self,
        i: usize,
        handles: &[Handle],
        whole: &[Handle],
        areas: &[crate::command::StretchArea],
        excluded_points: &[crate::entities::transform::StretchExclusion],
    ) {
        use crate::command::CompiledStretchAreas;
        // Visual feedback must only highlight entities that actually move:
        // whole-selected entities or entities with at least one stretchable
        // point inside one of the accumulated areas.
        use crate::entities::transform::{plan_stretch, StretchPlan};
        let compiled_areas = CompiledStretchAreas::new(areas);
        let whole_set: std::collections::HashSet<Handle> = whole.iter().copied().collect();

        // One authoritative plan per handle. Highlights, grips and the
        // commit all read it, so none of them can disagree about which
        // points actually move. No per-handle wire_models_for call.
        let plans: Vec<(Handle, StretchPlan)> = handles
            .iter()
            .copied()
            .filter_map(|handle| {
                let entity = self.tabs[i].scene.session.document.get_entity(handle)?;
                Some((
                    handle,
                    plan_stretch(
                        entity,
                        handle,
                        &compiled_areas,
                        &whole_set,
                        excluded_points,
                    ),
                ))
            })
            .collect();

        let plan_map: std::collections::HashMap<Handle, &StretchPlan> =
            plans.iter().map(|(handle, plan)| (*handle, plan)).collect();

        let visual_handles: Vec<Handle> = plans
            .iter()
            .filter(|(_, plan)| plan.moves_any())
            .map(|(handle, _)| *handle)
            .collect();

        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].scene.select_entities(&visual_handles);
        self.refresh_selected_grips();

        // Mid-segment grips are deliberately excluded: STRETCH moves
        // vertices, not midpoint affordances. Every other grip must be a
        // point the plan really moves.
        let mut stretch_grips = Vec::new();
        let mut stretch_grip_handles = Vec::new();
        for (handle, grip) in std::mem::take(&mut self.tabs[i].selected_grip_handles)
            .into_iter()
            .zip(std::mem::take(&mut self.tabs[i].selected_grips))
        {
            if !grip.is_midpoint
                && plan_map
                    .get(&handle)
                    .is_some_and(|plan| plan.moves_point(grip.world))
            {
                stretch_grip_handles.push(handle);
                stretch_grips.push(grip);
            }
        }

        self.tabs[i].selected_grip_handles = stretch_grip_handles;
        self.tabs[i].selected_grips = stretch_grips;
    }

    pub(super) fn handle_stretch_entities(
        &mut self,
        mut handles: Vec<Handle>,
        whole: Vec<Handle>,
        areas: Vec<crate::command::StretchArea>,
        excluded_points: Vec<crate::entities::transform::StretchExclusion>,
        delta: glam::DVec3,
    ) -> Option<Task<Message>> {
        use crate::command::{CompiledStretchAreas, EntityTransform};
        use crate::entities::transform::{plan_stretch, StretchPlan};
        use crate::modules::draw::modify::stretch::stretch_entity_with_predicate;

        let i = self.active_tab;
        let cleanup = |this: &mut Self| {
            this.tabs[i].active_cmd = None;
            this.tabs[i].snap_result = None;
            this.tabs[i].scene.clear_preview_wire();
            this.restore_pre_cmd_tangent();
        };

        handles.retain(|handle| {
            !self.tabs[i].scene.is_layer_locked(*handle)
                && !self.tabs[i].scene.native_edit_disabled(*handle)
        });

        // One plan decides what moves. Everything downstream — the fixed
        // check, undo capacity, constraints, mutation and the count — reads
        // it instead of re-deriving containment.
        let compiled_areas = CompiledStretchAreas::new(&areas);
        let whole_set: std::collections::HashSet<Handle> = whole.iter().copied().collect();
        let plans: Vec<(Handle, StretchPlan)> = handles
            .iter()
            .copied()
            .filter_map(|handle| {
                let entity = self.tabs[i].scene.session.document.get_entity(handle)?;
                Some((
                    handle,
                    plan_stretch(
                        entity,
                        handle,
                        &compiled_areas,
                        &whole_set,
                        &excluded_points,
                    ),
                ))
            })
            .filter(|(_, plan)| plan.moves_any())
            .collect();

        if plans.is_empty() {
            cleanup(self);
            return Some(Task::none());
        }
        let moving: Vec<Handle> = plans.iter().map(|(handle, _)| *handle).collect();

        // A stretch moves picked points, so a fixed object among them cannot
        // take part; untouched entities merely touched by the window are fine.
        if self.any_entity_is_fixed(i, &moving) {
            self.command_line
                .push_error(crate::app::properties::HELD_BY_FIXED);
            cleanup(self);
            return Some(Task::none());
        }

        let structural = moving.iter().any(|handle| {
            matches!(
                self.tabs[i].scene.session.document.get_entity(*handle),
                Some(document::EntityType::Dimension(_))
            )
        });
        let pending = self.begin_undo(i, "STRETCH", moving.len(), !structural);
        let mut count = 0usize;
        let mut changed_handles = Vec::new();
        let mut driven_refs = Vec::new();

        // Dimensions whose points moved — their baked *D block is stale
        // afterwards and must be dropped (see #398 / #372).
        let mut stretched_dims: Vec<document::Handle> = Vec::new();
        for (handle, plan) in &plans {
            let before = self.tabs[i].scene.session.document.get_entity_arc(*handle);

            add_driven_refs(&mut driven_refs, *handle, plan, before.as_deref());

            let Some(entity) = self.tabs[i].scene.session.document.get_entity_mut(*handle) else {
                continue;
            };
            let stretched = match plan {
                StretchPlan::Translate => {
                    crate::entities::dispatch::apply_transform(
                        entity,
                        &EntityTransform::Translate(delta),
                    );
                    true
                }
                StretchPlan::Vertices(_) => stretch_entity_with_predicate(
                    entity,
                    *handle,
                    &|point| plan.moves_point(point),
                    &[],
                    delta,
                ),
                StretchPlan::Untouched => false,
            };
            if stretched && matches!(entity, document::EntityType::Dimension(_)) {
                stretched_dims.push(*handle);
            }
            if stretched {
                if let Some(before) = before {
                    self.tabs[i].scene.record_undo_before(*handle, Some(before));
                }
                self.tabs[i].scene.mark_entity_dirty(*handle);
                // A hatch or solid draws from its own fill model.
                self.tabs[i].scene.refresh_fill_model(*handle);
                changed_handles.push(*handle);
                count += 1;
            }
        }
        for h in stretched_dims {
            self.tabs[i].scene.invalidate_dim_block_recorded(h);
        }

        if count > 0 {
            let changes: Vec<_> = changed_handles
                .iter()
                .map(|&handle| (handle, crate::scene::ChangeKind::Modified))
                .collect();
            self.tabs[i].scene.bump_entities_with_parametric_policy(
                &changes,
                &driven_refs,
                self.prefs.constraint_solve_mode && !driven_refs.is_empty(),
            );
            self.apply_inferred_constraints(i, &changed_handles);
            self.tabs[i].dirty = true;
        }
        cleanup(self);
        self.tabs[i].last_crossing_window = None;
        self.command_line
            .push_output(crate::tf!("STRETCH: {count} entity(ies) stretched.").as_ref());
        self.refresh_properties();
        // Always close the recording: `commit_undo_delta` discards an empty
        // delta, and leaving it open would leak into the next operation.
        if let Some(pending) = pending {
            self.commit_undo_delta(i, pending);
        }
        None
    }
}

#[cfg(test)]
mod stretch_window_feedback_tests {
    use crate::app::OpenCADStudio;
    use document::{EntityType, Handle};
    use glam::DVec3;

    /// A 20x10 viewport centred on (10, 5).
    fn app_with_viewport() -> (OpenCADStudio, usize, Handle) {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let viewport = document::entities::Viewport {
            center: document::types::Vector3::new(10.0, 5.0, 0.0),
            width: 20.0,
            height: 10.0,
            ..Default::default()
        };
        let handle = app.tabs[i]
            .scene
            .add_entity(EntityType::Viewport(Box::new(viewport)));
        (app, i, handle)
    }

    const OVER_TOP_RIGHT: (DVec3, DVec3) =
        (DVec3::new(19.0, 9.0, 0.0), DVec3::new(21.0, 11.0, 0.0));

    fn box_area(win: (DVec3, DVec3)) -> crate::command::StretchArea {
        crate::command::StretchArea::box_world(win.0, win.1)
    }

    #[test]
    fn a_viewport_corner_in_the_window_highlights_the_viewport() {
        let (mut app, i, handle) = app_with_viewport();
        app.handle_stretch_window(
            crate::command::StretchSelectionState {
                handles: vec![handle],
                areas: vec![box_area(OVER_TOP_RIGHT)],
                excluded_points: Vec::new(),
                ..Default::default()
            },
            None,
            );
        assert!(app.tabs[i].scene.session.selection_set.selected.contains(&handle));
    }

    #[test]
    fn a_window_missing_every_corner_leaves_the_viewport_plain() {
        let (mut app, i, handle) = app_with_viewport();
        let along_an_edge = (DVec3::new(5.0, 9.0, 0.0), DVec3::new(15.0, 11.0, 0.0));
        app.handle_stretch_window(
            crate::command::StretchSelectionState {
                handles: vec![handle],
                areas: vec![box_area(along_an_edge)],
                excluded_points: Vec::new(),
                ..Default::default()
            },
            None,
            );
        assert!(!app.tabs[i].scene.session.selection_set.selected.contains(&handle));
    }

    #[test]
    fn an_excluded_corner_does_not_highlight_the_viewport() {
        let (mut app, i, handle) = app_with_viewport();
        // `stretch_corners` order is (left,bottom),(right,bottom),(left,top),
        // (right,top), so this corner is point id 3.
        app.handle_stretch_window(
            crate::command::StretchSelectionState {
                handles: vec![handle],
                areas: vec![box_area(OVER_TOP_RIGHT)],
                excluded_points: vec![crate::entities::transform::StretchExclusion::new(handle, 3)],
                ..Default::default()
            },
            None,
            );
        assert!(!app.tabs[i].scene.session.selection_set.selected.contains(&handle));
    }

    #[test]
    fn polygon_area_over_rectangle_and_polyline_moves_only_interior_vertices() {
        use document::entities::{LwPolyline, LwVertex};
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 900.0);
        app.tabs[i].scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
            DVec3::new(-5.0, -5.0, 0.0),
            DVec3::new(25.0, 25.0, 0.0),
            1600.0 / 900.0,
        );

        // Rectangle (0,0)-(10,0)-(10,6)-(0,6), closed.
        let mut rect = LwPolyline::new();
        rect.is_closed = true;
        rect.vertices = vec![
            LwVertex::from_coords(0.0, 0.0),
            LwVertex::from_coords(10.0, 0.0),
            LwVertex::from_coords(10.0, 6.0),
            LwVertex::from_coords(0.0, 6.0),
        ];
        let rect_h = app.tabs[i].scene.add_entity(EntityType::LwPolyline(rect));

        // Open polyline with 3 vertices: (0,12), (5,12), (10,12).
        let mut poly = LwPolyline::new();
        poly.vertices = vec![
            LwVertex::from_coords(0.0, 12.0),
            LwVertex::from_coords(5.0, 12.0),
            LwVertex::from_coords(10.0, 12.0),
        ];
        let poly_h = app.tabs[i].scene.add_entity(EntityType::LwPolyline(poly));

        // Diagonal diamond/triangle polygon covering (10,0), (10,6) of rect
        // and middle vertex (5,12) of poly, leaving (0,0), (0,6), (0,12), (10,12) outside.
        let polygon_pts = vec![
            DVec3::new(4.0, 11.0, 0.0),
            DVec3::new(6.0, 11.0, 0.0),
            DVec3::new(12.0, 7.0, 0.0),
            DVec3::new(12.0, -2.0, 0.0),
            DVec3::new(8.0, -2.0, 0.0),
            DVec3::new(8.0, 7.0, 0.0),
            DVec3::new(5.0, 14.0, 0.0),
            DVec3::new(4.0, 13.0, 0.0),
        ];
        let area = crate::command::StretchArea::polygon_world(&polygon_pts).unwrap();
        app.handle_stretch_window(
            crate::command::StretchSelectionState {
                areas: vec![area.clone()],
                ..Default::default()
            },
            Some(crate::command::StretchAction::Resolve(
                crate::command::StretchSelection::Polygon {
                    points: polygon_pts,
                    plane: crate::command::WorkingPlane::default(),
                    crossing: true,
                    removing: false,
                },
            )),
        );
        assert!(app.tabs[i].scene.session.selection_set.selected.contains(&rect_h));
        assert!(app.tabs[i].scene.session.selection_set.selected.contains(&poly_h));
        // Only the 3 vertices inside the polygon (two on rect, one on poly) have grips.
        assert_eq!(app.tabs[i].selected_grips.len(), 3);

        let _ = app.handle_stretch_entities(
            vec![rect_h, poly_h],
            Vec::new(),
            vec![area],
            Vec::new(),
            DVec3::new(3.0, 1.0, 0.0),
        );

        let EntityType::LwPolyline(rect_after) =
            app.tabs[i].scene.session.document.get_entity(rect_h).unwrap()
        else {
            panic!("rect");
        };
        assert_eq!(rect_after.vertices[0].location.x, 0.0);
        assert_eq!(rect_after.vertices[1].location.x, 13.0);
        assert_eq!(rect_after.vertices[1].location.y, 1.0);
        assert_eq!(rect_after.vertices[2].location.x, 13.0);
        assert_eq!(rect_after.vertices[2].location.y, 7.0);
        assert_eq!(rect_after.vertices[3].location.x, 0.0);

        let EntityType::LwPolyline(poly_after) =
            app.tabs[i].scene.session.document.get_entity(poly_h).unwrap()
        else {
            panic!("poly");
        };
        assert_eq!(poly_after.vertices[0].location.x, 0.0);
        assert_eq!(poly_after.vertices[1].location.x, 8.0);
        assert_eq!(poly_after.vertices[1].location.y, 13.0);
        assert_eq!(poly_after.vertices[2].location.x, 10.0);

        // Single undo reverts all area-stretched vertices across both entities.
        app.undo_active_tab();
        let EntityType::LwPolyline(rect_undone) =
            app.tabs[i].scene.session.document.get_entity(rect_h).unwrap()
        else {
            panic!("rect");
        };
        assert_eq!(rect_undone.vertices[1].location.x, 10.0);
        assert_eq!(rect_undone.vertices[2].location.y, 6.0);
        let EntityType::LwPolyline(poly_undone) =
            app.tabs[i].scene.session.document.get_entity(poly_h).unwrap()
        else {
            panic!("poly");
        };
        assert_eq!(poly_undone.vertices[1].location.x, 5.0);
    }

    #[test]
    fn fence_over_lines_moves_whole_entities_and_single_undo_reverts() {
        use document::entities::Line;
        use document::types::Vector3;

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 900.0);
        app.tabs[i].scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
            DVec3::new(-5.0, -5.0, 0.0),
            DVec3::new(25.0, 25.0, 0.0),
            1600.0 / 900.0,
        );

        let crossed = app.tabs[i]
            .scene
            .add_entity(EntityType::Line(Line::from_points(
                Vector3::new(0.0, 5.0, 0.0),
                Vector3::new(10.0, 5.0, 0.0),
            )));
        let untouched = app.tabs[i]
            .scene
            .add_entity(EntityType::Line(Line::from_points(
                Vector3::new(0.0, 15.0, 0.0),
                Vector3::new(10.0, 15.0, 0.0),
            )));

        app.handle_stretch_window(
            crate::command::StretchSelectionState::default(),
            Some(crate::command::StretchAction::Resolve(
                crate::command::StretchSelection::Fence {
                    points: vec![DVec3::new(5.0, 0.0, 0.0), DVec3::new(5.0, 10.0, 0.0)],
                    removing: false,
                },
            )),
        );
        assert!(app.tabs[i].scene.session.selection_set.selected.contains(&crossed));
        assert!(!app.tabs[i].scene.session.selection_set.selected.contains(&untouched));

        let _ = app.handle_stretch_entities(
            vec![crossed],
            vec![crossed],
            Vec::new(),
            Vec::new(),
            DVec3::new(4.0, 2.0, 0.0),
        );
        let EntityType::Line(l) = app.tabs[i].scene.session.document.get_entity(crossed).unwrap() else {
            panic!("line");
        };
        assert_eq!(l.start, Vector3::new(4.0, 7.0, 0.0));
        assert_eq!(l.end, Vector3::new(14.0, 7.0, 0.0));

        // STRETCH commits as one undo step.
        app.undo_active_tab();
        let EntityType::Line(l_undone) = app.tabs[i].scene.session.document.get_entity(crossed).unwrap()
        else {
            panic!("line");
        };
        assert_eq!(l_undone.start, Vector3::new(0.0, 5.0, 0.0));
        assert_eq!(l_undone.end, Vector3::new(10.0, 5.0, 0.0));
    }

    #[test]
    fn polygon_stretch_in_rotated_and_elevated_ucs() {
        use document::entities::Line;
        use document::types::Vector3;

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 900.0);
        app.tabs[i].scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
            DVec3::new(-5.0, -5.0, 0.0),
            DVec3::new(25.0, 25.0, 0.0),
            1600.0 / 900.0,
        );

        let plane =
            crate::command::WorkingPlane::new(DVec3::new(10.0, 10.0, 5.0), DVec3::Y, DVec3::NEG_X);
        let p_in = plane.to_world(DVec3::new(2.0, 2.0, 0.0));
        let p_out = plane.to_world(DVec3::new(12.0, 2.0, 0.0));
        let line_h = app.tabs[i]
            .scene
            .add_entity(EntityType::Line(Line::from_points(
                Vector3::new(p_in.x, p_in.y, p_in.z),
                Vector3::new(p_out.x, p_out.y, p_out.z),
            )));

        let poly_pts = vec![
            plane.to_world(DVec3::new(0.0, 0.0, 0.0)),
            plane.to_world(DVec3::new(5.0, 0.0, 0.0)),
            plane.to_world(DVec3::new(5.0, 5.0, 0.0)),
            plane.to_world(DVec3::new(0.0, 5.0, 0.0)),
        ];
        let area = crate::command::StretchArea::try_polygon_on_plane(&poly_pts, plane).unwrap();
        let delta = plane.vector_to_world(DVec3::new(3.0, 0.0, 0.0));
        let _ =
            app.handle_stretch_entities(vec![line_h], Vec::new(), vec![area], Vec::new(), delta);

        let EntityType::Line(after) = app.tabs[i].scene.session.document.get_entity(line_h).unwrap()
        else {
            panic!("line");
        };
        let expected_in = p_in + delta;
        assert!((after.start.x - expected_in.x).abs() < 1e-9);
        assert!((after.start.y - expected_in.y).abs() < 1e-9);
        assert!((after.start.z - expected_in.z).abs() < 1e-9);
        assert!((after.end.x - p_out.x).abs() < 1e-9);
        assert!((after.end.y - p_out.y).abs() < 1e-9);
        assert!((after.end.z - p_out.z).abs() < 1e-9);
    }

    #[test]
    fn tilted_ucs_box_through_handle_stretch_window_resolves_in_plane() {
        use document::entities::Line;
        use document::types::Vector3;

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;

        let angle = std::f64::consts::FRAC_PI_4;
        let plane = crate::command::WorkingPlane::new(
            DVec3::new(10.0, 5.0, 5.0),
            DVec3::X,
            DVec3::new(0.0, angle.cos(), angle.sin()),
        );
        let p_in = plane.to_world(DVec3::new(2.0, 2.0, 0.0));
        let p_out = plane.to_world(DVec3::new(12.0, 2.0, 0.0));
        let away_a = plane.to_world(DVec3::new(30.0, 30.0, 0.0));
        let away_b = plane.to_world(DVec3::new(40.0, 30.0, 0.0));

        let line_h = app.tabs[i].scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(p_in.x, p_in.y, p_in.z),
            Vector3::new(p_out.x, p_out.y, p_out.z),
        )));
        let away_h = app.tabs[i].scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(away_a.x, away_a.y, away_a.z),
            Vector3::new(away_b.x, away_b.y, away_b.z),
        )));

        let a = plane.to_world(DVec3::new(0.0, 0.0, 0.0));
        let b = plane.to_world(DVec3::new(5.0, 5.0, 0.0));
        let area = crate::command::StretchArea::box_on_plane(a, b, plane);
        app.handle_stretch_window(
            crate::command::StretchSelectionState {
                areas: vec![area],
                ..Default::default()
            },
            Some(crate::command::StretchAction::Resolve(
                crate::command::StretchSelection::Box {
                    a,
                    b,
                    plane,
                    crossing: true,
                    removing: false,
                },
            )),
        );
        assert!(app.tabs[i].scene.session.selection_set.selected.contains(&line_h));
        assert!(!app.tabs[i].scene.session.selection_set.selected.contains(&away_h));
        assert_eq!(app.tabs[i].selected_grips.len(), 1);
    }
}

#[cfg(test)]
mod selectable_custom_tests {
    use crate::app::OpenCADStudio;
    use document::entities::{Line, LwPolyline, LwVertex};
    use document::types::Vector3;
    use document::xdata::{ExtendedDataRecord, XDataValue};
    use document::EntityType;
    use glam::DVec3;

    fn selectable_custom(entity: &mut EntityType) {
        let mut stamp = ExtendedDataRecord::new("CVIFC-CLASS:LINE");
        stamp.add_value(XDataValue::Integer32(1));
        stamp.add_value(XDataValue::String(String::new()));
        stamp.add_value(XDataValue::Integer32(1));
        entity.common_mut().extended_data.add_record(stamp);
    }

    #[test]
    fn copy_and_explode_skip_selectable_custom_entities() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut custom = EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        ));
        selectable_custom(&mut custom);
        let custom = app.tabs[i].scene.add_entity(custom);
        let plain = app.tabs[i]
            .scene
            .add_entity(EntityType::Line(Line::from_points(
                Vector3::new(0.0, 2.0, 0.0),
                Vector3::new(10.0, 2.0, 0.0),
            )));
        app.handle_copy_selected(
            vec![custom, plain],
            crate::command::EntityTransform::Translate(DVec3::new(0.0, 5.0, 0.0)),
        );
        assert_eq!(app.tabs[i].scene.session.document.entities().count(), 3);
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .entities()
                .filter(|entity| crate::entities::owner_stamp::native_edit_disabled(entity))
                .count(),
            1,
            "COPY never clones the custom façade"
        );

        let mut polyline = LwPolyline::new();
        polyline.vertices = vec![
            LwVertex::from_coords(0.0, 0.0),
            LwVertex::from_coords(10.0, 0.0),
        ];
        let mut custom_polyline = EntityType::LwPolyline(polyline);
        selectable_custom(&mut custom_polyline);
        let custom_polyline = app.tabs[i].scene.add_entity(custom_polyline);
        let count = app.tabs[i].scene.session.document.entities().count();
        app.tabs[i].scene.session.deselect_all();
        app.tabs[i].scene.select_entity(custom_polyline, true);
        let _ = app.run_command_line("EXPLODE");
        assert_eq!(app.tabs[i].scene.session.document.entities().count(), count);
        assert!(matches!(
            app.tabs[i].scene.session.document.get_entity(custom_polyline),
            Some(EntityType::LwPolyline(_))
        ));
    }
}

/// Add the constraint references that drive `handle` when `plan` moves it.
fn add_driven_refs(
    driven_refs: &mut Vec<crate::scene::parametric_constraints::ParametricRef>,
    handle: Handle,
    plan: &crate::entities::transform::StretchPlan,
    before: Option<&document::EntityType>,
) {
    use crate::entities::transform::StretchPlan;
    use crate::scene::parametric_constraints::ParametricRef;
    // The plan already says which points move, so the constraint
    // references follow from it instead of a second containment test.
    match plan {
        StretchPlan::Translate => {
            driven_refs.push(ParametricRef::whole(handle));
        }
        StretchPlan::Vertices(points) => match before {
            Some(document::EntityType::Circle(_))
            | Some(document::EntityType::Ellipse(_)) => {
                driven_refs.push(ParametricRef::center(handle));
            }
            // An arc has no addressable endpoint markers; any moved
            // endpoint is a structural change to the whole arc.
            Some(document::EntityType::Arc(_)) => {
                driven_refs.push(ParametricRef::whole(handle));
            }
            Some(document::EntityType::Line(_))
            | Some(document::EntityType::LwPolyline(_))
            | Some(document::EntityType::Polyline2D(_))
            | Some(document::EntityType::Polyline(_))
            | Some(document::EntityType::Polyline3D(_)) => {
                for point in points {
                    driven_refs.push(ParametricRef::point(handle, point.id));
                }
            }
            _ => {}
        },
        StretchPlan::Untouched => {}
    }
}
