//! Dragging a grip of an entity or of a plugin: snapping, the edit itself and its preview.

use super::*;

/// What the snap engine found for a dragged grip.
#[derive(Clone, Copy)]
struct GripSnap {
    snap_hit: Option<crate::snap::SnapResult>,
    otrack_hit: Option<crate::snap::OtrackHit>,
    axis_lock: Option<glam::DVec3>,
    /// Time until the candidates were found and until both passes ended,
    /// when performance is measured.
    source: Option<std::time::Duration>,
    pair: Option<std::time::Duration>,
}

impl OpenCADStudio {

    /// Moves the dragged plugin grip to the picked point.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn drag_plugin_grip(
        &mut self,
        i: usize,
        at: PanePointer,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        active: crate::plugin::grip_points::ActivePluginGrip,
    ) -> Task<Message> {
        let PanePointer { p, p_full, tile_b, .. } = at;
        let (view, raw) = self.grip_drag_view(i, at, edit_cam, active.origin_world);
        let PaneView { bounds, view_rot, eye } = view;
        // Dragged with the button down, even a short way, it follows at once.
        if self
            .grip_edit
            .grip_engage_press
            .is_some_and(|press| p_full.distance(press) > 1.0)
        {
            self.grip_edit.grip_held = false;
        }
        if self.grip_still_held(p, active.origin_world, view_rot, eye, bounds) {
            self.tabs[i].last_cursor_world = active.origin_world;
            self.tabs[i].last_cursor_screen = p_full;
            self.tabs[i].snap_result = None;
            return Task::none();
        }
        let all_wires = self.pane_wires(i, edit_cam, bounds);
        let mut snap_candidates = self.tabs[i].scene.interaction_candidates_near(
            all_wires,
            raw,
            view_rot,
            eye,
            bounds,
            self.snapper.osnap_radius_px,
        );
        if let Some(anchor) = active.anchor {
            // Native grips do not snap back onto the entity being edited.
            snap_candidates.exclude_wires(|wire| {
                crate::scene::Scene::handle_from_wire_name(&wire.name) == Some(anchor)
            });
        }
        // API v70: the drafting aids measure from the declared base.
        let base = active.drafting_base.unwrap_or(active.origin_world);
        self.snapper.from_point = Some(base);
        let (go, gr) = self.drafting_grid_basis(i);
        let construction_ray =
            self.active_construction_ray(i, p, raw, base, PaneView { bounds, view_rot, eye });
        self.sync_osnap_z_plane(i, view_rot);
        let snap_hit = self.snapper.snap_stable(
            raw,
            p,
            &snap_candidates,
            view_rot,
            eye,
            bounds,
            go,
            gr,
            construction_ray,
            self.tabs[i].snap_result,
        );
        self.tabs[i].snap_result = snap_hit;
        let dwell_hit = snap_hit.filter(|hit| {
            matches!(
                hit.snap_type,
                crate::snap::SnapType::Endpoint
                    | crate::snap::SnapType::Midpoint
                    | crate::snap::SnapType::Center
                    | crate::snap::SnapType::Node
                    | crate::snap::SnapType::Quadrant
                    | crate::snap::SnapType::Intersection
                    | crate::snap::SnapType::Insertion
                    | crate::snap::SnapType::ApparentIntersection
            )
        });
        self.snapper.update_otrack_dwell(
            dwell_hit,
            &snap_candidates,
            view_rot,
            eye,
            bounds,
            Instant::now(),
        );
        let axis_lock = self.active_axis_lock(i, raw, base, true);
        let otrack_hit = if axis_lock.is_none() {
            self.active_otrack_hit(
                i,
                raw,
                snap_hit,
                Some(base),
                true,
                PaneView { bounds, view_rot, eye },
            )
        } else {
            None
        };
        let drafting_guide = construction_ray
            .and_then(|(base, target)| Some((base, (target - base).try_normalize()?)));
        self.otrack.otrack_active = otrack_hit.map(|hit| (hit.base, hit.dir)).or(drafting_guide);
        self.otrack.otrack_cross = otrack_hit.and_then(|hit| hit.cross);
        self.otrack.otrack_kind = otrack_hit.map(|hit| hit.kind);

        let mut point = if let Some(dir) = axis_lock {
            axis_lock_apply(snap_hit.map(|hit| hit.world).unwrap_or(raw), base, dir)
        } else if let Some(hit) = otrack_hit {
            hit.aligned
        } else {
            snap_hit.map(|hit| hit.world).unwrap_or(raw)
        };
        if let Some(s) = self.tabs[i].snap_result.as_mut() {
            snap_pixels_to_canvas(s, tile_b);
        }
        if axis_lock.is_none()
            && otrack_hit.is_none()
            && !snap_hit.is_some_and(|hit| {
                !matches!(
                    hit.snap_type,
                    crate::snap::SnapType::Grid | crate::snap::SnapType::Extension
                )
            })
        {
            if let Some((drafted, _)) =
                self.drafting_point(i, p, point, base, PaneView { bounds, view_rot, eye })
            {
                point = drafted;
            }
        }
        if let Some(axis) = active.axis {
            let acquired_point = otrack_hit.is_some()
                || snap_hit.is_some_and(|hit| hit.snap_type != crate::snap::SnapType::Grid);
            if acquired_point {
                if let Some(axis) = axis.try_normalize() {
                    let origin = active.origin_world;
                    point = origin + axis * (point - origin).dot(axis);
                }
            } else {
                point = cursor_on_projected_axis(p, bounds, view_rot, eye, active.origin_world, axis)
                    .unwrap_or(point);
            }
        }

        self.tabs[i].last_cursor_world = point;
        self.tabs[i].last_cursor_screen = p_full;
        let anchor_ndc = view_rot.project_point3((base - eye).as_vec3());
        self.tabs[i].last_point_screen = Some(Point::new(
            (anchor_ndc.x + 1.0) * 0.5 * bounds.width + tile_b.x,
            (1.0 - anchor_ndc.y) * 0.5 * bounds.height + tile_b.y,
        ));
        self.move_plugin_grip_drag(i, point)
    }

    /// Moves the dragged entity grip to the picked point and shows the entity
    /// as it would become.
    pub(super) fn drag_entity_grip(
        &mut self,
        i: usize,
        at: PanePointer,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        grip: GripEdit,
    ) -> Task<Message> {
        let PanePointer { p, p_full, .. } = at;
        let perf_move = crate::perf::enabled();
        if grip
            .targets
            .iter()
            .any(|target| self.tabs[i].scene.is_layer_locked(target.handle))
        {
            self.cancel_active_grip_edit();
            return Task::none();
        }
        // Remove Vertex / Convert to Line wait for the next click; the
        // cursor has nothing to place in the meantime.
        if self.grip_ctrl_one_shot(i).is_some() {
            self.tabs[i].last_cursor_screen = p_full;
            return Task::none();
        }
        let grip_started = Instant::now();
        let (view, raw) = self.grip_drag_view(i, at, edit_cam, grip.origin_world);

        let mut seen_handles = rustc_hash::FxHashSet::default();
        let edited_handles: Vec<_> = grip
            .targets
            .iter()
            .map(|target| target.handle)
            .filter(|handle| seen_handles.insert(*handle))
            .collect();

        // Initialize once: constraint solves may add neighbors to this gesture.
        // Wire entities use the overlay; solid meshes stay visible and move live.
        if self.grip_edit.grip_preview_handles.is_empty() {
            self.start_grip_preview(i, &grip, &edited_handles);
        }
        let setup_ms = grip_started.elapsed().as_secs_f64() * 1000.0;
        let snap_started = Instant::now();

        let snap = self.snap_dragged_grip(i, p, view, raw, &grip);
        let GripSnap { source: snap_source, pair: snap_pair, .. } = snap;

        let mut snapped = self.dragged_grip_point(i, at, view, raw, &grip, snap);

        let snap_ms = snap_started.elapsed().as_secs_f64() * 1000.0;
        // The overlay builds the active tracking guide from `otrack_active.base`
        // to `last_cursor_world`. Keep it synchronized with the actual point used
        // by the grip, otherwise the guide and the edited geometry diverge.
        self.tabs[i].last_cursor_world = snapped;
        // A typed (Tab-locked) Distance or Angle pins the stretch, as it
        // pins a command's preview (#356): the preview shows what Enter
        // commits.
        if grip.mode == GripEditMode::Stretch
            && grip.rectangle_frame.is_none()
            && self.tabs[i].dyn_fields.iter().any(|f| f.buffer.is_some())
        {
            if let Some(point) = self.dyn_resolve_point() {
                snapped = point;
                self.tabs[i].last_cursor_world = snapped;
            }
        }
        self.tabs[i].last_cursor_screen = p_full;

        self.anchor_dragged_grip(i, at, view, &grip);

        let apply_started = Instant::now();
        if let Some((opposite, width_axis, height_axis)) = grip.rectangle_frame {
            snapped = self.rectangle_grip_point(i, snapped, (opposite, width_axis, height_axis));
            self.tabs[i].last_cursor_world = snapped;
        }
        let delta = snapped - grip.last_world;
        let absolute_targets = self.absolute_grip_targets(i, &grip);
        let menu_action = grip.mode.menu_action();
        let Some(actions) = self.dragged_grip_actions(i, &grip, &absolute_targets, snapped, delta)
        else {
            return Task::none();
        };
        if let Some(action) = menu_action {
            self.preview_grip_menu_action(i, &grip, action, snapped);
        }
        self.apply_dragged_grip(i, &grip, actions, &absolute_targets);
        if !self.grip_edit.grip_rigid_deferred {
            self.solve_grip_constraints(i, &grip);
        }
        self.refresh_dragged_solids_and_fills(i, &grip, snapped);
        self.tabs[i].dirty = true;
        if let Some(active) = self.tabs[i].active_grip.as_mut() {
            active.last_world = snapped;
            for target in &mut active.targets {
                target.last_world += delta;
            }
        }
        let apply_ms = apply_started.elapsed().as_secs_f64() * 1000.0;
        let preview_started = Instant::now();
        self.show_dragged_grip_preview(i, &grip, &edited_handles, snapped);
        let preview_ms = preview_started.elapsed().as_secs_f64() * 1000.0;
        let geometry_ms = grip_started.elapsed().as_secs_f64() * 1000.0;
        // The grips are drawn where the drag started; a deferred drag
        // has not moved the document, so there is nothing to refresh.
        if !self.grip_edit.grip_rigid_deferred {
            self.refresh_selected_grips();
        }
        self.rebase_dragged_grips(i, &absolute_targets);
        let grips_ms = grip_started.elapsed().as_secs_f64() * 1000.0 - geometry_ms;
        // Properties are refreshed when the grip is committed or cancelled.
        // Rebuilding the inspector on every pointer event adds no drawing
        // value and can monopolize the UI thread during a drag.
        let total_ms = grip_started.elapsed().as_secs_f64() * 1000.0;
        if perf_move && total_ms >= 50.0 {
            if let (Some(source), Some(pair)) = (snap_source, snap_pair) {
                crate::perf_record!(
                    "[perf] grip-snap source={:.2} pair={:.2} rest={:.2}ms",
                    source.as_secs_f64() * 1000.0,
                    (pair - source).as_secs_f64() * 1000.0,
                    snap_ms - pair.as_secs_f64() * 1000.0,
                );
            }
            crate::perf_record!(
                "[perf] grip-move          {:>7.1}ms setup={:.1} snap={:.1} apply={:.1} preview={:.1} grips={:.1}",
                total_ms,
                setup_ms,
                snap_ms,
                apply_ms,
                preview_ms,
                grips_ms,
            );
        }
        Task::none()
    }

    /// Sets the point that the dynamic input measures the drag from.
    fn anchor_dragged_grip(&mut self, i: usize, at: PanePointer, view: PaneView, grip: &GripEdit) {
        let PanePointer { tile_b, .. } = at;
        let PaneView { bounds, view_rot, eye } = view;
        // Project the grip's original position into full-canvas coordinates.
        // Dynamic Input uses this as the polar Distance/Angle anchor; a
        // line's end grip measures from the line's other end, a polyline's
        // vertex from the one before or after it, an arc's grip from its centre.
        let measured = self.grip_dimension_anchor(i);
        if measured.is_some() {
            self.tabs[i].dyn_anchor = measured;
        }
        let anchor = measured.unwrap_or(grip.origin_world);
        let anchor_ndc = view_rot.project_point3((anchor - eye).as_vec3());

        self.tabs[i].last_point_screen = Some(Point::new(
            (anchor_ndc.x + 1.0) * 0.5 * bounds.width + tile_b.x,
            (1.0 - anchor_ndc.y) * 0.5 * bounds.height + tile_b.y,
        ));
    }

    /// Puts each dragged target back on the grip that a history rebuild gave.
    fn rebase_dragged_grips(
        &mut self,
        i: usize,
        absolute_targets: &rustc_hash::FxHashSet<Handle>,
    ) {
        // A history rebuild can clamp a requested value or move a derived
        // construction handle non-linearly. Rebase each active target onto
        // the freshly rebuilt grip so the hot arrow remains attached to the
        // live surface and reverses immediately from a geometric limit.
        // Only history-driven targets: a plain curve grip need not sit at
        // the cursor (a circle quadrant is rebuilt at the new radius on its
        // own axis), and rebasing it would drop the cursor offset (#3187).
        let document = &self.tabs[i].scene.session.document;
        // edit_operand materializes the history tree and clones the
        // operation per call; grips of one solid are consecutive, so
        // memoize the last handle's verdict (document is unchanged here).
        let mut last_history: Option<(document::Handle, bool)> = None;
        let refreshed_targets: Vec<_> = self.tabs[i]
            .selected_grip_handles
            .iter()
            .copied()
            .zip(self.tabs[i].selected_grips.iter())
            .filter(|(handle, _)| match last_history {
                Some((last, verdict)) if last == *handle => verdict,
                _ => {
                    let verdict = crate::scene::model::solid_history::edit_operand(
                        document,
                        *handle,
                    )
                    .is_some()
                        || document.solid_history_operation(*handle).is_some();
                    last_history = Some((*handle, verdict));
                    verdict
                }
            })
            .map(|(handle, grip)| ((handle, grip.id), grip.world))
            .collect();
        if let Some(active) = self.tabs[i].active_grip.as_mut() {
            for target in &mut active.targets {
                if absolute_targets.contains(&target.handle) {
                    continue;
                }
                if let Some((_, world)) = refreshed_targets
                    .iter()
                    .find(|((handle, id), _)| *handle == target.handle && *id == target.grip_id)
                {
                    target.last_world = *world;
                }
            }
        }
    }

    /// Draws the dragged entities over the frozen drawing.
    fn show_dragged_grip_preview(
        &mut self,
        i: usize,
        grip: &GripEdit,
        edited_handles: &[Handle],
        snapped: glam::DVec3,
    ) {
        // Overlay the moved entity (hidden from the base). Pure text
        // moved as a whole slides its drag-start glyphs — no re-shaping
        // and no wire re-tess. Anything else (wire geometry, or a point
        // grip that reshapes text) is re-tessellated for an exact
        // preview; either way the glyphs ride the preview-text buffer
        // so dragged text never vanishes mid-drag (issue #316).
        if self.grip_edit.grip_text_slide {
            let d = snapped - grip.origin_world;
            let slid = crate::scene::pipeline::text_gpu::translate_verts(
                &self.grip_edit.grip_text_verts,
                [d.x, d.y, d.z],
            );
            self.tabs[i].scene.set_preview_text(slid);
            self.tabs[i].scene.set_preview_wires(Vec::new());
        } else {
            // Current deformed geometry. A rigid group move just slides
            // the drag-start wires (glyphs included) by the drag offset.
            let mut preview = if self.grip_edit.grip_rigid_translate {
                let d = snapped - grip.origin_world;
                self.grip_edit
                    .grip_reference_wires
                    .iter()
                    .map(|wire| wire.mapped_preserving_style(|p| p + d))
                    .collect()
            } else {
                self.tabs[i]
                    .scene
                    .grip_wire_models_for(&self.grip_edit.grip_preview_handles)
            };

            // Also show the drag-start geometry as a faint ghost.
            //
            // This is display-only. Preview wires never participate in the resident
            // hit-test/snap set, so keeping the original shape visible does not
            // reintroduce self-snapping.
            let keep_reference_overlay = edited_handles
                .iter()
                .any(|handle| self.tabs[i].scene.previews.preview_hidden.contains(handle));
            let mut reference = if keep_reference_overlay {
                self.grip_edit.grip_reference_wires.clone()
            } else {
                Vec::new()
            };

            for wire in &mut reference {
                wire.selected = false;

                // Preserve the entity colour but strongly fade it.
                wire.color[3] *= 0.48;

                // The original is a positional reference, not another selected object.
                wire.line_weight_px = wire.line_weight_px.min(1.0);
            }

            // Original first, live/deformed geometry over it.
            reference.append(&mut preview);

            self.tabs[i].scene.set_preview_wires(reference);
        }
    }

    /// Redraws the solids and fills that the drag changes.
    fn refresh_dragged_solids_and_fills(&mut self, i: usize, grip: &GripEdit, snapped: glam::DVec3) {
        let mesh_changes: Vec<_> = self
            .grip_edit.grip_preview_handles
            .iter()
            .copied()
            .filter(|handle| self.tabs[i].scene.models.meshes.contains_key(handle))
            .map(|handle| (handle, crate::scene::ChangeKind::Modified))
            .collect();
        if !mesh_changes.is_empty() {
            self.tabs[i]
                .scene
                .bump_entities_after_parametric_solve(&mesh_changes);
        }
        let hatch_preview_started = crate::perf::enabled().then(Instant::now);
        if !self.grip_edit.grip_rigid_deferred {
            self.tabs[i]
                .scene
                .set_preview_hatches(&self.grip_edit.grip_preview_handles);
        } else if !self.grip_edit.grip_rigid_hatches.is_empty() {
            // Slide the drag-start fills by the same offset as the wires.
            let d = snapped - grip.origin_world;
            let slid = self
                .grip_edit
                .grip_rigid_hatches
                .iter()
                .map(|model| translated_hatch_model(model, d))
                .collect();
            self.tabs[i].scene.set_command_preview_hatches(slid);
        }
        let hatch_preview_ms = crate::perf::elapsed_ms(hatch_preview_started);
        if hatch_preview_ms >= 1.0 {
            crate::perf_record!(
                "[perf] grip-hatch-preview build={hatch_preview_ms:.1}ms handles={} models={}",
                self.grip_edit.grip_preview_handles.len(),
                self.tabs[i].scene.previews.preview_hatches.len(),
            );
        }
    }

    /// Applies the grip edits to the document's live copies.
    fn apply_dragged_grip(
        &mut self,
        i: usize,
        grip: &GripEdit,
        actions: Vec<(Handle, usize, GripApply)>,
        absolute_targets: &rustc_hash::FxHashSet<Handle>,
    ) {
        // Arc point grips are coupled: moving one point must rebuild the
        // circle from the drag-start start/middle/end set, otherwise the
        // supposedly fixed points drift a little on every mouse event.
        let mut arc_grip_edits: rustc_hash::FxHashMap<Handle, Vec<(usize, glam::DVec3)>> =
            rustc_hash::FxHashMap::default();
        for (handle, grip_id, apply) in &actions {
            if let GripApply::Absolute(point) = apply {
                if (1..=3).contains(grip_id) {
                    arc_grip_edits
                        .entry(*handle)
                        .or_default()
                        .push((*grip_id, *point));
                }
            }
        }
        let mut rebuilt_arcs = rustc_hash::FxHashSet::default();
        for (handle, edits) in arc_grip_edits {
            if self.refit_picked_arc(i, handle, edits) {
                rebuilt_arcs.insert(handle);
            }
        }
        let refit_arc_targets: Vec<_> = grip
            .targets
            .iter()
            .filter_map(|target| {
                let original = self
                    .grip_edit.grip_originals
                    .iter()
                    .find(|(handle, _)| *handle == target.handle)
                    .map(|(_, entity)| entity)?;
                let current = self.tabs[i].scene.session.document.get_entity(target.handle)?;
                added_arc_bulge(original, current, target.grip_id)
                    .map(|bulge| (target.handle, target.grip_id, bulge))
            })
            .collect();
        for &handle in absolute_targets {
            let original = self
                .grip_edit.grip_originals
                .iter()
                .find(|(original_handle, _)| *original_handle == handle)
                .map(|(_, entity)| entity.clone());
            if let (Some(original), Some(current)) =
                (original, self.tabs[i].scene.session.document.get_entity_mut(handle))
            {
                *current = original;
            }
        }
        self.tabs[i].scene.table_edit.table_fill_drag = None;
        for (handle, grip_id, apply) in actions {
            let fill_point = match &apply {
                GripApply::Absolute(point) => Some(*point),
                _ => None,
            };
            if !rebuilt_arcs.contains(&handle) {
                self.tabs[i].scene.apply_grip(handle, grip_id, apply);
            }
            // A fill shows the cells it reaches, filled or empty.
            if let (true, Some(point), Some(range)) = (
                grip_id == crate::entities::table::CELL_GRIP_FILL
                    && absolute_targets.contains(&handle),
                fill_point,
                crate::entities::table::prop_cell_range(),
            ) {
                if let Some((_, document::EntityType::Table(original))) = self
                    .grip_edit.grip_originals
                    .iter()
                    .find(|(original_handle, _)| *original_handle == handle)
                {
                    let (r0, c0, r1, c1) =
                        crate::entities::table::fill_span(original, range, point);
                    self.tabs[i]
                        .scene
                        .select_table_cells(crate::scene::TableCellSelection {
                            table: handle,
                            anchor: (r0, c0),
                            end: (r1, c1),
                        });
                    self.tabs[i].scene.table_edit.table_fill_drag = Some(handle);
                }
            }
        }
        for (handle, vertex_id, original_bulge) in refit_arc_targets {
            if let Some(entity) = self.tabs[i].scene.session.document.get_entity_mut(handle) {
                crate::entities::lwpolyline::refit_added_arc_vertex(
                    entity,
                    vertex_id,
                    original_bulge,
                );
            }
        }
    }

    /// Shows the value that a grip menu entry (a radius, a fillet...) takes at
    /// the cursor.
    fn preview_grip_menu_action(
        &mut self,
        i: usize,
        grip: &GripEdit,
        action: crate::scene::model::object::GripMenuAction,
        snapped: glam::DVec3,
    ) {
        // Borrow the original for the read-only value probes; the
        // single clone below is the candidate that gets edited.
        let original = self
            .grip_edit.grip_originals
            .iter()
            .find(|(handle, _)| *handle == grip.handle)
            .map(|(_, entity)| entity);
        if let Some(original) = original {
            let value = crate::scene::view::dispatch::grip_menu_point_value(
                original,
                grip.grip_id,
                action,
                snapped,
            );
            if let Some(value) = value {
                let origin_value = crate::scene::view::dispatch::grip_menu_point_value(
                    original,
                    grip.grip_id,
                    action,
                    grip.origin_world,
                );
                let mut candidate = original.clone();
                crate::entities::traits::EntityTypeOps::apply_grip_menu_value(
                    &mut candidate,
                    grip.grip_id,
                    action,
                    value,
                );
                let returns_to_origin = origin_value.is_some_and(|origin_value| {
                    (value - origin_value).abs()
                        <= 1.0e-9 * value.abs().max(origin_value.abs()).max(1.0)
                });
                if let Some(current) =
                    self.tabs[i].scene.session.document.get_entity_mut(grip.handle)
                {
                    // Some radius/parallel positions have no geometric
                    // solution. Their entity edit is deliberately a
                    // no-op; retain the last valid preview instead of
                    // flashing back to the drag-start geometry. The
                    // exact origin remains reachable when the cursor
                    // moves back there.
                    if candidate != *original || returns_to_origin {
                        *current = candidate;
                    }
                }
                // A fill is drawn from a model of its own.
                self.tabs[i].scene.refresh_fill_model(grip.handle);
            }
        }
    }

    /// The grip edits that take the entities to `snapped`. `None` when a
    /// rectangle drag has no frame to resize.
    fn dragged_grip_actions(
        &self,
        i: usize,
        grip: &GripEdit,
        absolute_targets: &rustc_hash::FxHashSet<Handle>,
        snapped: glam::DVec3,
        delta: glam::DVec3,
    ) -> Option<Vec<(Handle, usize, GripApply)>> {
        let actions: Vec<_> = if self.grip_edit.grip_rigid_deferred {
            // Placed by `flush_rigid_grip_drag`.
            Vec::new()
        } else if matches!(grip.mode, GripEditMode::RectangleResize) {
            let (opposite, width_axis, height_axis) = grip.rectangle_frame?;
            let opposite_id = (grip.grip_id + 2) % 4;
            let adjacent_ids = [(opposite_id + 1) % 4, (opposite_id + 3) % 4];
            let mut edits = Vec::with_capacity(3);
            for adjacent_id in adjacent_ids {
                let original = self.tabs[i]
                    .selected_grip_handles
                    .iter()
                    .zip(self.tabs[i].selected_grips.iter())
                    .find(|(owner, candidate)| {
                        **owner == grip.handle && candidate.id == adjacent_id
                    })
                    .map(|(_, candidate)| candidate.world);
                if let Some(original) = original {
                    let original_delta = original - opposite;
                    let axis = if original_delta.dot(width_axis).abs()
                        >= original_delta.dot(height_axis).abs()
                    {
                        width_axis
                    } else {
                        height_axis
                    };
                    let point = opposite + axis * (snapped - opposite).dot(axis);
                    edits.push((grip.handle, adjacent_id, GripApply::Absolute(point)));
                }
            }
            edits.push((grip.handle, grip.grip_id, GripApply::Absolute(snapped)));
            edits
        } else if grip.mode.menu_action().is_some() {
            Vec::new()
        } else {
            grip.targets
                .iter()
                .map(|target| {
                    let apply =
                        if target.is_translate && !absolute_targets.contains(&target.handle) {
                            GripApply::Translate(delta)
                        } else {
                            GripApply::Absolute(target.last_world + delta)
                        };
                    (target.handle, target.grip_id, apply)
                })
                .collect()
        };
        Some(actions)
    }

    /// The dragged entities that are edited from their drag-start shape at the
    /// cursor, not by the distance since the last move.
    fn absolute_grip_targets(&self, i: usize, grip: &GripEdit) -> rustc_hash::FxHashSet<Handle> {
        // A table grip edits the table as it was when the drag started,
        // at the cursor: a fill, a break or a column line need not follow
        // the cursor, so the drag is not rebased onto them. A viewport
        // corner too: dragged past the opposite edge, the rebased frame
        // would take the cursor as its fixed corner and fold flat (#3327).
        self
            .grip_edit.grip_originals
            .iter()
            .filter(|(_, entity)| {
                matches!(
                    entity,
                    document::EntityType::Table(_) | document::EntityType::Viewport(_)
                )
            })
            .map(|(handle, _)| *handle)
            // Visiting an off-axis snap with a minor-axis grip can
            // resize or swap the axes. Keep the perpendicular radius
            // from the drag start, even after crossing a tracking line.
            .chain(grip.targets.iter().filter_map(|target| {
                if matches!(target.grip_id, 2 | 4)
                    && matches!(
                        self.tabs[i].scene.session.document.get_entity(target.handle),
                        Some(document::EntityType::Ellipse(_))
                    )
                {
                    Some(target.handle)
                } else {
                    None
                }
            }))
            .collect()
    }

    /// The dragged corner of a rectangle, with a typed width or height in place
    /// of the picked one.
    fn rectangle_grip_point(
        &self,
        i: usize,
        snapped: glam::DVec3,
        (opposite, width_axis, height_axis): (glam::DVec3, glam::DVec3, glam::DVec3),
    ) -> glam::DVec3 {
        let delta = snapped - opposite;
        let mut width = delta.dot(width_axis);
        let mut height = delta.dot(height_axis);
        for field in &self.tabs[i].dyn_fields {
            let Some(buffer) = field.buffer.as_ref() else {
                continue;
            };
            let Some(value) = crate::entities::common::parse_typed_length(buffer) else {
                continue;
            };
            match field.role {
                crate::command::DynRole::Width => {
                    width = value.abs().copysign(width);
                }
                crate::command::DynRole::Height => {
                    height = value.abs().copysign(height);
                }
                _ => {}
            }
        }
        opposite + width_axis * width + height_axis * height
    }

    /// The point the grip goes to: the snap, the tracking line or the drafting
    /// constraint, held to the grip's own axis or plane.
    fn dragged_grip_point(
        &mut self,
        i: usize,
        at: PanePointer,
        view: PaneView,
        raw: glam::DVec3,
        grip: &GripEdit,
        snap: GripSnap,
    ) -> glam::DVec3 {
        let PanePointer { p, tile_b, .. } = at;
        let PaneView { bounds, view_rot, eye } = view;
        let GripSnap { snap_hit, otrack_hit, axis_lock, .. } = snap;
        let base = grip.origin_world;
        let mut snapped = if let Some(dir) = axis_lock {
            axis_lock_apply(snap_hit.map(|hit| hit.world).unwrap_or(raw), base, dir)
        } else if let Some(hit) = otrack_hit {
            hit.aligned
        } else {
            snap_hit.map(|s| s.world).unwrap_or(raw)
        };
        if let Some(s) = self.tabs[i].snap_result.as_mut() {
            snap_pixels_to_canvas(s, tile_b);
        }

        if axis_lock.is_none()
            && otrack_hit.is_none()
            && !snap_hit.is_some_and(|s| {
                !matches!(
                    s.snap_type,
                    crate::snap::SnapType::Grid | crate::snap::SnapType::Extension
                )
            })
        {
            let base = grip.origin_world;
            if let Some((point, _)) =
                self.drafting_point(i, p, snapped, base, PaneView { bounds, view_rot, eye })
            {
                snapped = point;
            }
        }

        // A table fill drag reaches the cell under the cursor: object
        // snaps on the table's own lines, tracking and polar would pull it
        // to an edge or a far corner.
        if table_fill_follows_cursor(&self.grip_edit.grip_originals, grip.handle, grip.grip_id) {
            snapped = raw;
            self.tabs[i].snap_result = None;
            self.otrack.otrack_active = None;
            self.otrack.otrack_cross = None;
            self.otrack.otrack_kind = None;
        }

        if let Some(axis) = grip.axis {
            let acquired_point = otrack_hit.is_some()
                || snap_hit.is_some_and(|hit| hit.snap_type != crate::snap::SnapType::Grid);
            if acquired_point {
                if let Some(axis) = axis.try_normalize() {
                    // An axis grip still moves on its construction axis, but
                    // an acquired object point supplies the exact coordinate
                    // along that axis. This lets height and draft arrows seat
                    // back onto existing surface/solid geometry.
                    snapped =
                        grip.origin_world + axis * (snapped - grip.origin_world).dot(axis);
                }
            } else {
                snapped =
                    cursor_on_projected_axis(p, bounds, view_rot, eye, grip.origin_world, axis)
                        .unwrap_or(snapped);
            }
        }

        if let Some(normal) = grip.plane {
            if snap_hit.is_none_or(|hit| hit.snap_type == crate::snap::SnapType::Grid) {
                snapped = cursor_on_plane(p, bounds, view_rot, eye, grip.origin_world, normal)
                    .unwrap_or(snapped);
            }
        }
        if grip.gizmo {
            // The cloud follows the cursor by the offset it was grabbed
            // at (measured on the press; the first move as a fallback).
            let grab = match grip.grab {
                Some(grab) => grab,
                None => {
                    let grab = snapped - grip.origin_world;
                    if let Some(active) = self.tabs[i].active_grip.as_mut() {
                        active.grab = Some(grab);
                    }
                    grab
                }
            };
            snapped -= grab;
        }
        // The click itself moves nothing: a press beside the grip's centre
        // would otherwise stretch the object by that distance.
        if table_fill_follows_cursor(&self.grip_edit.grip_originals, grip.handle, grip.grip_id) {
            self.grip_edit.grip_held = false;
        } else if self.grip_still_held(p, grip.origin_world, view_rot, eye, bounds) {
            snapped = grip.origin_world;
            self.tabs[i].snap_result = None;
            self.otrack.otrack_active = None;
            self.otrack.otrack_cross = None;
            self.otrack.otrack_kind = None;
        }
        snapped
    }

    /// Object snap and tracking for a dragged grip, against the rest of the
    /// drawing and against the entity's own shape at the start of the drag.
    fn snap_dragged_grip(
        &mut self,
        i: usize,
        p: Point,
        view: PaneView,
        raw: glam::DVec3,
        grip: &GripEdit,
    ) -> GripSnap {
        let PaneView { bounds, view_rot, eye } = view;
        let perf_move = crate::perf::enabled();
        let snap_started = Instant::now();
        // The edited entity is hidden, so it's already absent from
        // `hit_test_wires` — snap against the set directly, no clone
        // and no self-snap.
        let mut snap_candidates = self.tabs[i].scene.grip_snap_candidates_near(
            &mut self.grip_edit.grip_snap_cache,
            raw,
            view_rot,
            eye,
            bounds,
            self.snapper.osnap_radius_px,
        );
        // A solid stays drawn while its grip moves, so its own edges are
        // still in the set: the grip would snap back onto the shape it is
        // reshaping (a cone's base radius landed on its own side, #1033).
        let edited = &self.grip_edit.grip_preview_handles;
        if !edited.is_empty() {
            snap_candidates.exclude_wires(|wire| {
                crate::scene::Scene::handle_from_wire_name(&wire.name)
                    .is_some_and(|handle| edited.contains(&handle))
            });
        }
        let snap_source = perf_move.then(|| snap_started.elapsed());
        // The engaged grip is the rubber-band origin. Perpendicular
        // snapping must drop its foot from this point, including when a
        // hot-grip set is moved by the same drag vector. A line's end
        // stretched on its own is the exception: the foot drops from its
        // fixed end, so the edited line itself lands perpendicular (or
        // tangent) to the object snapped to.
        self.snapper.from_point =
            Some(self.stretched_line_fixed_end(grip).unwrap_or(grip.origin_world));
        let (go, gr) = self.drafting_grid_basis(i);
        let base = grip.origin_world;
        let construction_ray = self.active_construction_ray(i, p, raw, base, view);
        // `raw` is already model space (viewport camera or paper→model),
        // and the wires are model space, so the snap result is model.
        // Normal snap: only the rest of the drawing participates here.
        // The frozen grip-reference geometry deliberately stays out, so it cannot
        // pull the edited point back onto its old shape.
        self.sync_osnap_z_plane(i, view_rot);
        // The frozen pre-drag geometry gets a SECOND snap pass, limited to
        // its discrete points: a corner can be dropped on the old midpoint
        // of its own edge, or acquired for OTRACK, while nearest/tangent-
        // style snaps can never pull the point back onto the old shape.
        // The grip's own starting point is one of them once the pointer has
        // left it (#6139); before, it would stick where the drag began. The rest of the drawing rides along so a
        // crossing of the old shape with another object is an Intersection
        // (a rectangle corner dropped where an XLINE crosses its edge, #3680).

        let reference =
            ChainedWireSource::new(&snap_candidates, &self.grip_edit.grip_reference_wires);
        let include_reference = !self.grip_edit.grip_reference_wires.is_empty();
        let (snap_hit, reference_hit) = self.snapper.snap_grip_pair(
            raw,
            p,
            &snap_candidates,
            include_reference.then_some(&reference),
            view_rot,
            eye,
            bounds,
            go,
            gr,
            construction_ray,
            self.tabs[i].snap_result,
        );
        let reference_snap_hit = self.reference_grip_snap(p, reference_hit, grip);

        let snap_pair = perf_move.then(|| snap_started.elapsed());
        // The two passes compete by the snap ordering (a coincident real
        // snap on the rest of the drawing keeps the tie); otherwise the
        // reference point both shows and places the grip, so the marker is
        // always the point the grip lands on.
        let snap_hit = match snap_hit {
            Some(hit) if hit.snap_type != crate::snap::SnapType::Grid => {
                crate::snap::merge_snap(Some(hit), reference_snap_hit, p)
            }
            _ => reference_snap_hit.or(snap_hit),
        };

        self.tabs[i].snap_result = snap_hit;

        // Prefer a genuine drawing snap when it is an acquisition-capable point.
        // Otherwise let the frozen-reference snap drive the dwell acquisition.
        let normal_tracking_hit = snap_hit.filter(|hit| {
            matches!(
                hit.snap_type,
                crate::snap::SnapType::Endpoint
                    | crate::snap::SnapType::Midpoint
                    | crate::snap::SnapType::Center
                    | crate::snap::SnapType::Node
                    | crate::snap::SnapType::Quadrant
                    | crate::snap::SnapType::Intersection
                    | crate::snap::SnapType::Insertion
                    | crate::snap::SnapType::ApparentIntersection
            )
        });

        let dwell_hit = normal_tracking_hit.or(reference_snap_hit);

        let tracking_started = perf_move.then(Instant::now);
        self.snapper.update_otrack_dwell(
            dwell_hit,
            &reference,
            view_rot,
            eye,
            bounds,
            Instant::now(),
        );
        let axis_lock = self.active_axis_lock(i, raw, base, true);
        let otrack_hit = if axis_lock.is_none() {
            self.active_otrack_hit(i, raw, snap_hit, Some(base), true, view)
        } else {
            None
        };
        let tracking_ms = crate::perf::elapsed_ms(tracking_started);
        if perf_move && tracking_ms >= 1.0 {
            crate::perf_record!(
                "[perf] grip-snap-tracking {tracking_ms:.2}ms candidates={}",
                snap_candidates.len()
            );
        }
        // If OTRACK has no acquired-object hit, expose the current polar/ortho
        // construction ray through the same visual guide.
        let drafting_guide = construction_ray.and_then(|(base, target)| {
            let dir = (target - base).try_normalize()?;
            Some((base, dir))
        });
        self.otrack.otrack_active = otrack_hit.map(|hit| (hit.base, hit.dir)).or(drafting_guide);
        self.otrack.otrack_cross = otrack_hit.and_then(|hit| hit.cross);

        self.otrack.otrack_kind = otrack_hit.map(|hit| hit.kind);
        GripSnap { snap_hit, otrack_hit, axis_lock, source: snap_source, pair: snap_pair }
    }

    /// The snap onto the entity's own drag-start shape, when it is one that may
    /// place the grip: its discrete points only.
    fn reference_grip_snap(
        &self,
        p: Point,
        reference_hit: Option<crate::snap::SnapResult>,
        grip: &GripEdit,
    ) -> Option<crate::snap::SnapResult> {
        reference_hit.filter(|hit| {
            if !self.grip_edit.grip_left_start
                && hit.world.distance(grip.origin_world) <= 1e-9
            {
                return false;
            }
            // A rim on the frozen outline can offer its centre far
            // from the cursor. Only acquire that centre directly,
            // unless the user explicitly requested it. Other
            // objects still offer their centres in the first pass.
            if hit.snap_type == crate::snap::SnapType::Center {
                return self.snapper.pending_override().is_some()
                    || (hit.screen.x - p.x).hypot(hit.screen.y - p.y)
                        <= self.snapper.osnap_radius_px;
            }
            matches!(
                hit.snap_type,
                crate::snap::SnapType::Endpoint
                    | crate::snap::SnapType::Midpoint
                    | crate::snap::SnapType::Node
                    | crate::snap::SnapType::Quadrant
                    | crate::snap::SnapType::Intersection
                    | crate::snap::SnapType::Insertion
                    | crate::snap::SnapType::ApparentIntersection
            )
        })
    }

    /// Sets up the preview of a grip drag at its first move: the undo originals,
    /// the hidden entities and the frozen drag-start geometry.
    fn start_grip_preview(&mut self, i: usize, grip: &GripEdit, edited_handles: &[Handle]) {
        let init_started = crate::perf::enabled().then(Instant::now);
        let init_mark = |stage: &str| {
            if let Some(started) = init_started {
                crate::perf_record!(
                    "[perf] grip-init {stage}={:.1}ms",
                    started.elapsed().as_secs_f64() * 1000.0
                );
            }
        };
        let preview_handles = self.tabs[i].scene.parametric_connected_handles(
            self.tabs[i].current_parametric_scope(),
            edited_handles,
            true,
        );
        init_mark("connected-handles");
        if self.grip_edit.grip_dirty_before.is_none() {
            self.grip_edit.grip_dirty_before = Some(self.tabs[i].dirty);
        }
        // Interactive Add Vertex seeds this with the entity from
        // before insertion so append + placement is one undo step.
        // Normal grip drags still snapshot their current entities here.
        if self.grip_edit.grip_originals.is_empty() {
            self.grip_edit.grip_originals = preview_handles
                .iter()
                .filter_map(|&handle| {
                    self.tabs[i]
                        .scene
                        .session.document
                        .get_entity(handle)
                        .cloned()
                        .map(|entity| (handle, entity))
                })
                .collect();
        }
        self.capture_grip_history_originals(i, edited_handles);
        init_mark("history-originals");
        for &handle in &preview_handles {
            if !self.tabs[i].scene.models.meshes.contains_key(&handle) {
                self.tabs[i].scene.previews.preview_hidden.insert(handle);
            }
        }
        let changes: Vec<_> = preview_handles
            .iter()
            .map(|&handle| (handle, crate::scene::ChangeKind::Modified))
            .collect();
        self.tabs[i]
            .scene
            .bump_entities_after_parametric_solve(&changes);
        init_mark("bump-after-solve");
        self.grip_edit.grip_preview_handles = preview_handles;
        // Snapshot the entity's glyph quads once so each move can
        // slide the already-shaped text rather than re-shaping it
        // (issue #316). The fast slide path only runs for a rigid
        // whole-entity move of pure text: no wire geometry (so a
        // dimension re-tessellates) and a Square insertion grip (so
        // an MTEXT width handle, a Triangle, still re-tessellates so
        // the re-wrap is exact).
        let snap = self.tabs[i]
            .scene
            .wire_models_for(&self.grip_edit.grip_preview_handles);
        init_mark("wire-models-for");

        // Preserve the exact geometry from the instant the grip drag began.
        // This snapshot is visual/reference-only: do NOT append it to
        // `snap_candidates`, otherwise phantom self-snapping can return.
        self.grip_edit.grip_reference_wires = snap.clone();
        self.grip_edit.grip_snap_cache = None;

        // The engaged grip is always an intentional OTRACK reference.
        self.snapper
            .acquire_grip_tracking_point(grip.origin_world, &self.grip_edit.grip_reference_wires);

        self.grip_edit.grip_text_verts = snap
            .iter()
            .flat_map(|w| w.text_verts.iter().copied())
            .collect();
        let square_grip = self.tabs[i]
            .selected_grip_handles
            .iter()
            .copied()
            .zip(self.tabs[i].selected_grips.iter())
            .find(|(owner, grip_def)| *owner == grip.handle && grip_def.id == grip.grip_id)
            .map(|(_, grip_def)| {
                grip_def.shape == crate::scene::model::object::GripShape::Square
            })
            .unwrap_or(false);
        self.grip_edit.grip_text_slide = self.grip_edit.grip_preview_handles.len() == 1
            && grip.targets.len() == 1
            && !self.grip_edit.grip_text_verts.is_empty()
            && snap.iter().all(|w| w.points.is_empty())
            && square_grip
            // An INSERT can contain several text attributes. A grip
            // moves only one of them, so its glyphs need live tessellation.
            && !self.grip_edit.grip_originals.iter().any(|(handle, entity)| {
                *handle == grip.handle
                    && matches!(entity, document::EntityType::Insert(_))
            });
        self.plan_rigid_grip_drag(i, grip);
    }

    /// Whether the drag only slides the drag-start wires and fills, so that the
    /// document can wait for the placement.
    fn plan_rigid_grip_drag(&mut self, i: usize, grip: &GripEdit) {
        // A group centre grip translates every member rigidly, so the
        // preview can slide the drag-start snapshot like MOVE does.
        self.grip_edit.grip_rigid_translate = !self.grip_edit.grip_text_slide
            && !grip.targets.is_empty()
            && !self.grip_edit.grip_reference_wires.is_empty()
            && grip
                .targets
                .iter()
                .all(|target| target.grip_id == crate::scene::GROUP_GRIP_ID)
            && self.grip_edit.grip_preview_handles.iter().all(|handle| {
                grip.targets.iter().any(|target| target.handle == *handle)
            });
        // Members that are only curves, text, fills, pictures and block
        // references are wholly hidden from the base for the drag and
        // drawn by that sliding snapshot, so the document can wait for
        // the placement: the base frame stays cached on every move.
        // Fills (hatches, solids, fills inside block references) are
        // built once here and their copies slid with the wires.
        self.grip_edit.grip_rigid_hatches = std::sync::Arc::new(Vec::new());
        self.grip_edit.grip_rigid_deferred = self.grip_edit.grip_rigid_translate
            && self.grip_edit.grip_preview_handles.iter().all(|handle| {
                !self.tabs[i].scene.models.meshes.contains_key(handle)
                    && self.tabs[i].scene.previews.preview_hidden.contains(handle)
            })
            && self.grip_edit.grip_originals.iter().all(|(_, entity)| {
                matches!(
                    entity,
                    document::EntityType::Line(_)
                        | document::EntityType::Arc(_)
                        | document::EntityType::Circle(_)
                        | document::EntityType::Ellipse(_)
                        | document::EntityType::LwPolyline(_)
                        | document::EntityType::Polyline(_)
                        | document::EntityType::Polyline2D(_)
                        | document::EntityType::Polyline3D(_)
                        | document::EntityType::Spline(_)
                        | document::EntityType::Text(_)
                        | document::EntityType::MText(_)
                        | document::EntityType::Insert(_)
                        | document::EntityType::Point(_)
                        | document::EntityType::Dimension(_)
                        | document::EntityType::Leader(_)
                        | document::EntityType::MultiLeader(_)
                        | document::EntityType::Ray(_)
                        | document::EntityType::XLine(_)
                        | document::EntityType::Hatch(_)
                        | document::EntityType::Solid(_)
                        // Pictures are hidden for the drag either
                        // way (their frame wires slide); placing
                        // them once on release keeps the base cached.
                        | document::EntityType::Ole2Frame(_)
                        | document::EntityType::RasterImage(_)
                )
            });
        if self.grip_edit.grip_rigid_deferred {
            self.tabs[i]
                .scene
                .set_preview_hatches(&self.grip_edit.grip_preview_handles);
            self.grip_edit.grip_rigid_hatches =
                std::sync::Arc::clone(&self.tabs[i].scene.previews.preview_hatches);
        }
        self.grip_edit.grip_rigid_doc_world = grip.last_world;
    }

    /// The pane's camera for a grip drag, and the model point under the cursor.
    fn grip_drag_view(
        &self,
        i: usize,
        at: PanePointer,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        grip_origin: glam::DVec3,
    ) -> (PaneView, glam::DVec3) {
        let PanePointer { p, vp_size, .. } = at;
        let (vw, vh) = vp_size;
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: vw,
            height: vh,
        };
        // In a viewport, pick the cursor's model point with the
        // viewport camera directly; otherwise project on the paper
        // sheet and map to model. Either way `raw` is model space.
        //
        // A model-space grip moves in the drawing plane through where it
        // started (the UCS XY plane at the grip's own elevation). The
        // plane facing the screen through the orbit target put the point
        // somewhere else in depth in any tilted view, so a circle jumped
        // to another radius and a vertex left its plane (#1033). Seen
        // edge-on that plane cannot be hit; the screen plane takes over.
        let grip_plane = self.tabs[i].editing_model_space().then(|| {
            let normal = self.tabs[i]
                .active_ucs
                .as_ref()
                .map_or(glam::DVec3::Z, ucs_z_axis);
            (normal, grip_origin)
        });
        let pick = |cam: &crate::scene::view::camera::Camera| match grip_plane {
            Some((normal, origin))
                if (cam.rotation * glam::Vec3::NEG_Z)
                    .as_dvec3()
                    .dot(normal)
                    .abs()
                    > 0.05 =>
            {
                cam.pick_on_plane(p, bounds, normal.as_vec3(), origin)
            }
            _ => cam.pick_on_target_plane(p, bounds),
        };
        let raw = match edit_cam {
            Some(cam) => pick(cam),
            None => {
                let paper = pick(&self.tabs[i].scene.view_state.camera.borrow());
                self.tabs[i].scene.paper_to_model(paper)
            }
        };
        let (view_rot, eye) = match edit_cam {
            Some(cam) => (cam.view_proj_rte(bounds), cam.eye()),
            None => {
                let cam = self.tabs[i].scene.view_state.camera.borrow();
                (cam.view_proj_rte(bounds), cam.eye())
            }
        };
        (PaneView { bounds, view_rot, eye }, raw)
    }
}
