use super::*;
use crate::command::result::DocumentEdit;

mod line;
mod object_pick;

/// Whether a command's first point may align the UCS to a solid face. Commands
/// that only pick points to measure a displacement or locate an edit have no
/// use for a plane, and changing the UCS under them moves the UCS icon and
/// reinterprets typed coordinates (#2721). ROTATE, MIRROR and ALIGN keep it:
/// their result depends on the working plane.
fn dynamic_ucs_applies(command: &str) -> bool {
    !command.starts_with("UCS")
        && !matches!(
            command,
            "SELECT"
                | "MOVE"
                | "COPY"
                | "NCOPY"
                | "SCALE"
                | "STRETCH"
                | "OFFSET"
                | "TRIM"
                | "EXTEND"
                | "FILLET"
                | "CHAMFER"
                | "BREAK"
                | "BREAKATPOINT"
                | "LENGTHEN"
                | "ARRAYRECT"
                | "ARRAYPOLAR"
                | "ARRAYPATH"
                | "ARRAY3D"
        )
}

impl OpenCADStudio {
    pub(in crate::app) fn reject_locked_edit(&mut self, i: usize, handle: Handle) -> bool {
        if self.tabs[i].scene.native_edit_disabled(handle) {
            self.command_line.push_info(
                crate::t!("Object is selectable custom geometry — use its plugin custom grips or panel to edit it.")
                    .as_ref(),
            );
            return true;
        }
        let Some(layer) = self.tabs[i].scene.session.locked_layer_name(handle) else {
            return false;
        };
        self.command_line.push_info(
            crate::tf!("Object is on locked layer \"{layer}\" — unlock the layer to edit it.")
                .as_ref(),
        );
        true
    }

    pub(in crate::app) fn refresh_area_preview(&mut self, i: usize) {
        // HATCHEDIT: the hatch shows as the panel's settings and the loops
        // picked so far leave it, before OK or Enter writes it (#5372).
        let editing = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.hatch_panel())
            .is_some_and(|panel| panel.hatch_panel_edit().is_some());
        if editing {
            self.refresh_hatch_panel_preview(i);
            return;
        }
        let hatches = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_preview_models()));
        if let Some(hatches) = hatches {
            self.tabs[i].scene.set_command_preview_hatches(hatches);
            return;
        }
        let regions = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.host_display().and_then(|c| c.area_preview_regions()));
        if let Some(regions) = regions {
            self.tabs[i].scene.set_area_preview_regions(&regions);
        }
    }

    /// Point supplied by a bare Enter before LINE/PLINE's first click. Prefer
    /// the current endpoint of the most recently created path drawable in the
    /// active space. A loaded drawing has no runtime anchor, so recover its
    /// newest line/arc/polyline endpoint. An empty space starts at the active
    /// UCS origin (0,0,0 in user coordinates).
    fn default_draw_start(&self, i: usize) -> glam::DVec3 {
        let tab = &self.tabs[i];
        let endpoint = |entity: &document::EntityType| {
            let last_grip = match entity {
                document::EntityType::Line(line) => {
                    return Some(glam::DVec3::new(line.end.x, line.end.y, line.end.z));
                }
                document::EntityType::Arc(_) => Some(2),
                document::EntityType::LwPolyline(polyline) => {
                    polyline.vertices.len().checked_sub(1)
                }
                document::EntityType::Polyline(polyline) => polyline.vertices.len().checked_sub(1),
                document::EntityType::Polyline2D(polyline) => {
                    polyline.vertices.len().checked_sub(1)
                }
                document::EntityType::Polyline3D(polyline) => {
                    polyline.vertices.len().checked_sub(1)
                }
                _ => None,
            }?;
            crate::scene::view::dispatch::grips(entity)
                .into_iter()
                .find(|grip| grip.id == last_grip)
                .map(|grip| grip.world)
        };

        if let Some(handle) = tab.last_draw_anchor {
            if tab.scene.entity_belongs_to_active_space(handle) {
                if let Some(point) = tab.scene.session.document.get_entity(handle).and_then(endpoint) {
                    return point;
                }
            }
        }

        let recovered = tab
            .scene
            .session.document
            .entities()
            .filter_map(|entity| {
                let handle = entity.common().handle;
                tab.scene
                    .entity_belongs_to_active_space(handle)
                    .then(|| endpoint(entity).map(|point| (handle, point)))
                    .flatten()
            })
            .max_by_key(|(handle, _)| handle.value())
            .map(|(_, point)| point);

        recovered.unwrap_or_else(|| tab.ucs_origin_world())
    }

    /// Drop cursor-relative state that was computed in the drawing space being
    /// left. This is also used by MVIEW, whose command object survives its
    /// intentional paper/model round-trip while its old-space overlays cannot.
    pub(in crate::app) fn reset_space_interaction_state(&mut self) {
        let i = self.active_tab;
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].snap_result = None;
        self.point_input.last_point = None;
        self.point_input.last_entered_point = None;
        // Points collected in the space being left are meaningless in the new
        // one.
        self.clear_accepted_snaps();
        self.pending.pending_click_snap = None;
        self.snapper.from_point = None;
        self.snapper.clear_tracking();
        self.otrack.otrack_active = None;
        self.otrack.otrack_cross = None;
        self.otrack.otrack_kind = None;
        self.keys.axis_lock_dir = None;
        self.keys.angle_override = None;
        self.dyn_ui.dyn_user_reshaped = false;
        self.dyn_ui.dyn_coord_absolute = self.prefs.dyn_pointer_absolute;
        self.dyn_ui.dyn_coord_wcs = false;
        self.dyn_ui.dyn_at_typed = false;
        self.grip_edit.grip_hover = None;
        self.grip_edit.grip_popup = None;
        self.grip_edit.grip_pending = None;
        self.block_dialogs.visibility_popup = None;
        self.table_edit_ui.table_popup = None;
        self.pointer_pulses.hover_dwell = None;
        self.ucs_icon_ui.ucs_grip_drag = None;
        self.ucs_icon_ui.ucs_icon_selected = false;
        self.ucs_icon_ui.ucs_icon_hover = false;
        self.tabs[i].pan_mode = false;
        self.tabs[i].orbit_mode = false;
        self.tabs[i].zoom_dynamic_mode = false;
        let _ = self.on_viewport_exit();
    }

    /// Whether an enabled `Fixed` constraint holds `handle` in the scope being
    /// edited right now. A Fixed pins the whole curve or one picked point;
    /// either way the object cannot move freely, so both count.
    fn entity_is_fixed(&self, i: usize, handle: Handle) -> bool {
        use crate::scene::parametric_constraints::ConstraintKind;
        self.tabs[i]
            .scene
            .parametric_constraint_set(self.tabs[i].current_parametric_scope())
            .is_some_and(|set| {
                set.constraints_touching(handle)
                    .any(|constraint| constraint.kind == ConstraintKind::Fixed)
            })
    }

    /// Whether any of `handles` is held by an enabled `Fixed` constraint.
    pub(in crate::app) fn any_entity_is_fixed(&self, i: usize, handles: &[Handle]) -> bool {
        handles
            .iter()
            .any(|&handle| self.entity_is_fixed(i, handle))
    }

    pub(in crate::app) fn solve_grip_constraints(
        &mut self,
        i: usize,
        grip: &crate::scene::pick::grip::GripEdit,
    ) {
        let touched: Vec<_> = grip.targets.iter().map(|target| target.handle).collect();
        let connected = self.tabs[i].scene.parametric_connected_handles(
            self.tabs[i].current_parametric_scope(),
            &touched,
            true,
        );
        for handle in connected {
            if !self
                .grip_edit.grip_originals
                .iter()
                .any(|(original, _)| *original == handle)
            {
                if let Some(entity) = self.tabs[i].scene.session.document.get_entity(handle).cloned() {
                    self.grip_edit.grip_originals.push((handle, entity));
                }
            }
            if !self.grip_edit.grip_preview_handles.contains(&handle) {
                self.grip_edit.grip_preview_handles.push(handle);
                if !self.tabs[i].scene.models.meshes.contains_key(&handle) {
                    self.tabs[i].scene.previews.preview_hidden.insert(handle);
                }
            }
        }
        let driven_refs: Vec<_> = grip
            .targets
            .iter()
            .flat_map(|target| {
                self.tabs[i]
                    .scene
                    .session.document
                    .get_entity(target.handle)
                    .map(|entity| {
                        crate::scene::parametric_constraints::grip_solve_anchor_refs(
                            entity,
                            target.handle,
                            target.grip_id,
                        )
                    })
                    .unwrap_or_default()
            })
            .collect();
        let retain_size = self.prefs.constraint_solve_mode
            && !driven_refs.is_empty()
            && driven_refs
                .iter()
                .all(|reference| reference.marker.is_some());
        let solved = self.tabs[i].scene.solve_parametric_constraints_preview(
            &touched,
            &driven_refs,
            retain_size,
            &self.grip_edit.grip_originals,
        );
        for (handle, entity) in solved {
            if let Some(slot) = self.tabs[i].scene.session.document.get_entity_mut(handle) {
                *slot = entity;
            }
        }
    }

    pub(in crate::app) fn capture_grip_history_originals(&mut self, i: usize, handles: &[Handle]) {
        if !self.grip_edit.grip_history_originals.is_empty() {
            return;
        }
        self.grip_edit.grip_history_originals = handles
            .iter()
            .filter_map(|&handle| {
                let mut objects = self.tabs[i].scene.session.solid_history_objects(handle);
                // An annotative object's per-scale context records follow the
                // grip too (INSERT attributes, a dimension's points), so the
                // undo has to put them back with the entity (#3102).
                if let Some(entity) = self.tabs[i].scene.session.document.get_entity(handle) {
                    objects.extend(
                        crate::scene::annotative::annotation_context_objects_for_entity(
                            &self.tabs[i].scene.session.document,
                            entity,
                        ),
                    );
                }
                (!objects.is_empty()).then_some((handle, objects))
            })
            .collect();
    }

    /// Write a deferred rigid group drag into the document: the members
    /// still sit where the document last had them, while the grip has been
    /// carried to `last_world`. Afterwards the drag is an ordinary live one.
    pub(in crate::app) fn flush_rigid_grip_drag(&mut self) {
        if !self.grip_edit.grip_rigid_deferred {
            return;
        }
        self.grip_edit.grip_rigid_deferred = false;
        self.grip_edit.grip_rigid_hatches = std::sync::Arc::new(Vec::new());
        let i = self.active_tab;
        let Some(grip) = self.tabs[i].active_grip.clone() else {
            return;
        };
        let delta = grip.last_world - self.grip_edit.grip_rigid_doc_world;
        self.grip_edit.grip_rigid_doc_world = grip.last_world;
        if delta == glam::DVec3::ZERO {
            return;
        }
        for target in &grip.targets {
            let apply = if target.is_translate {
                crate::scene::model::object::GripApply::Translate(delta)
            } else {
                crate::scene::model::object::GripApply::Absolute(target.last_world)
            };
            self.tabs[i].scene.apply_grip(target.handle, target.grip_id, apply);
        }
        self.solve_grip_constraints(i, &grip);
        self.tabs[i].dirty = true;
        self.refresh_selected_grips();
    }

    pub(in crate::app) fn cancel_active_grip_edit(&mut self) -> bool {
        let i = self.active_tab;
        self.grip_edit.grip_engage_press = None;
        self.grip_edit.grip_held = false;
        self.grip_edit.grip_ctrl_cycle = None;
        // API v11/v12: a custom plugin-grip drag cancels through the same
        // lifecycle exit every other interruption uses (Esc, another command
        // starting, tab switches): the owning plugin gets the cancel phase
        // and drops its preview state with zero writes — the drawing stays
        // byte-identical. While the drag's SETTLE is streaming (the plugin
        // write window), the watchdog owns the window instead: a cancel
        // would race the plugin's authoritative writes.
        #[cfg(not(target_arch = "wasm32"))]
        let had_plugin_grip = {
            let had_plugin_grip = self.tabs[i].active_plugin_grip.is_some();
            if had_plugin_grip && !self.is_plugin_grip_settling() {
                let _ = self.cancel_plugin_grip_drag();
            }
            had_plugin_grip && !self.is_plugin_grip_settling()
        };
        #[cfg(target_arch = "wasm32")]
        let had_plugin_grip = false;
        // Grip-menu toggles live only as long as the gesture.
        self.tabs[i].grip_copy = false;
        self.tabs[i].grip_base_pending = false;
        self.tabs[i].scene.table_edit.table_fill_fields = None;
        let had_grip = self.tabs[i].active_grip.take().is_some()
            || had_plugin_grip
            || self.grip_edit.grip_add_provisional.is_some()
            || !self.grip_edit.grip_preview_handles.is_empty()
            || !self.grip_edit.grip_history_originals.is_empty();
        if !had_grip {
            return false;
        }
        // A typed `<angle` does not outlive the grip it was typed at, nor
        // does a one-shot snap override.
        self.keys.angle_override = None;
        self.snapper.clear_override();

        // An Add-Leader arrow being placed is still provisional.
        if let Some((handle, grip_id)) = self.grip_edit.grip_add_provisional.take() {
            use crate::entities::traits::EntityTypeOps;
            if let Some(entity) = self.tabs[i].scene.session.document.get_entity_mut(handle) {
                entity.apply_grip_menu(
                    grip_id,
                    crate::scene::model::object::GripMenuAction::RemoveLeader,
                );
            }
            self.tabs[i]
                .scene
                .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
        }

        let handles = std::mem::take(&mut self.grip_edit.grip_preview_handles);
        let originals = std::mem::take(&mut self.grip_edit.grip_originals);
        let history_originals = std::mem::take(&mut self.grip_edit.grip_history_originals);
        let history_handles: rustc_hash::FxHashSet<_> = history_originals
            .iter()
            .map(|(handle, _)| *handle)
            .collect();
        for (_, objects) in history_originals {
            for (object_handle, object) in objects {
                self.tabs[i]
                    .scene
                    .session.document
                    .objects
                    .insert(object_handle, object);
            }
        }
        let mut changed_handles: rustc_hash::FxHashSet<_> = handles.iter().copied().collect();
        for (handle, original) in originals {
            changed_handles.insert(handle);
            if !history_handles.contains(&handle) {
                let current = self.tabs[i]
                    .scene
                    .session.document
                    .get_entity(handle)
                    .and_then(crate::entities::solid3d::point_of_reference)
                    .map(|point| [point.x, point.y, point.z]);
                let target = crate::entities::solid3d::point_of_reference(&original)
                    .map(|point| [point.x, point.y, point.z]);
                if let (Some(current), Some(target)) = (current, target) {
                    self.tabs[i].scene.translate_solid_geometry(
                        handle,
                        [
                            target[0] - current[0],
                            target[1] - current[1],
                            target[2] - current[2],
                        ],
                    );
                }
            }
            if let Some(entity) = self.tabs[i].scene.session.document.get_entity_mut(handle) {
                *entity = original;
            }
        }
        for handle in history_handles {
            let restored = self.tabs[i]
                .scene
                .session.document
                .solid_history_operation(handle)
                .cloned()
                .is_some_and(|operation| {
                    self.tabs[i].scene.rebuild_solid_history(handle, operation)
                });
            if !restored {
                self.tabs[i].scene.reseed_derived_caches(handle);
            }
        }
        for &handle in &handles {
            self.tabs[i].scene.previews.preview_hidden.remove(&handle);
        }
        let changes: Vec<_> = changed_handles
            .into_iter()
            .map(|handle| (handle, crate::scene::ChangeKind::Modified))
            .collect();
        self.tabs[i]
            .scene
            .bump_entities_after_parametric_solve(&changes);
        if let Some(dirty_before) = self.grip_edit.grip_dirty_before.take() {
            self.tabs[i].dirty = dirty_before;
        }

        self.grip_edit.grip_reference_wires.clear();
        self.grip_edit.grip_snap_cache = None;
        self.grip_edit.grip_text_verts.clear();
        self.grip_edit.grip_text_slide = false;
        self.grip_edit.grip_rigid_translate = false;
        self.grip_edit.grip_rigid_deferred = false;
        self.grip_edit.grip_rigid_hatches = std::sync::Arc::new(Vec::new());
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].snap_result = None;
        self.refresh_selected_grips();
        self.refresh_properties();
        true
    }

    /// End an interactive command before its drawing coordinate context
    /// changes. This is a full interaction boundary, not only an `active_cmd`
    /// check: grip drags, suspended editor commands, snaps, tracking, dynamic
    /// input and pointer gestures all carry coordinates from the old space.
    pub(in crate::app) fn cancel_active_command_for_space_change(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let mut tasks = Vec::new();
        let mut cancellation_reported = false;

        if let Some(result) = self.tabs[i]
            .active_cmd
            .as_mut()
            .map(|command| command.on_space_change())
        {
            let (result, message_pending) = match result {
                CmdResult::Cancel => (CmdResult::CancelForSpaceChange, false),
                other => (other, true),
            };
            tasks.push(self.apply_cmd_result(result));

            // `on_space_change` must be terminal. Force a plain cancellation
            // if an external/plugin command violates that contract.
            if self.tabs[i].active_cmd.is_some() {
                tasks.push(self.apply_cmd_result(CmdResult::CancelForSpaceChange));
            } else if message_pending {
                self.command_line.push_info(
                    crate::t!("Command cancelled because the active drawing space changed.")
                        .as_ref(),
                );
            }
            cancellation_reported = true;
        }

        let grip_cancelled = self.cancel_active_grip_edit();
        let suspended_cancelled = self.tabs[i].suspended_cmd.take().is_some();
        let editor_cancelled = self.text_inline.is_some() || self.mtext_editor.is_some();
        if editor_cancelled {
            self.text_inline_cancel();
            self.mtext_cancel();
        }
        if !cancellation_reported && (grip_cancelled || suspended_cancelled || editor_cancelled) {
            self.command_line.push_info(
                crate::t!("Command cancelled because the active drawing space changed.").as_ref(),
            );
        }

        self.command_line.input.clear();
        self.command_line.reset_autocomplete();
        self.command_line.close_history();
        self.reset_space_interaction_state();
        if tasks.is_empty() {
            Task::none()
        } else {
            Task::batch(tasks)
        }
    }

    /// Cancel any in-flight interactive command, grip drag, or inline editor on
    /// `self.active_tab` before switching active focus to another visible
    /// drawing window, so no command or dynamic input stays stuck on the
    /// outgoing window.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn cancel_active_command_for_window_switch(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let mut tasks = Vec::new();
        let had_interaction = self.tabs[i].active_cmd.is_some()
            || self.tabs[i].active_grip.is_some()
            || self.tabs[i].suspended_cmd.is_some()
            || self.text_inline.is_some()
            || self.mtext_editor.is_some();

        if let Some(result) = self.tabs[i]
            .active_cmd
            .as_mut()
            .map(|command| command.on_space_change())
        {
            tasks.push(self.apply_cmd_result(result));
            if self.tabs[i].active_cmd.is_some() {
                tasks.push(self.apply_cmd_result(CmdResult::Cancel));
            }
        }

        let _ = self.cancel_active_grip_edit();
        let _ = self.tabs[i].suspended_cmd.take();
        if self.text_inline.is_some() {
            self.text_inline_cancel();
        }
        if self.mtext_editor.is_some() {
            self.mtext_cancel();
        }

        self.tabs[i].multiple_cmd = None;
        self.tabs[i].measurement.clear();
        self.tabs[i].dyn_fields.clear();
        self.tabs[i].dyn_anchor = None;
        self.tabs[i].scene.set_hover_highlight(None);

        if had_interaction {
            self.ribbon.deactivate_tool();
            self.command_line.input.clear();
            self.command_line.reset_autocomplete();
            self.command_line.close_history();
        }
        self.reset_space_interaction_state();

        if tasks.is_empty() {
            Task::none()
        } else {
            Task::batch(tasks)
        }
    }

    /// Apply LIMCHECK/PLIMCHECK to a point before an interactive command
    /// consumes it. LIMITS itself must be able to redefine a rectangle beyond
    /// the old boundary, so it is the sole bypass.
    pub(in crate::app) fn command_point_allowed(&mut self, i: usize, point: glam::DVec3) -> bool {
        let checks_limits = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.name() != "LIMITS")
            && self.tabs[i].scene.session.drawing_limit_check_enabled();
        if checks_limits && !self.tabs[i].scene.point_inside_drawing_limits(point) {
            self.command_line
                .push_error(crate::t!("Outside limits.").as_ref());
            return false;
        }
        true
    }

    /// Refresh screen-space feature picking immediately before point dispatch.
    pub(in crate::app) fn refresh_command_point_pick_context(&mut self, i: usize) {
        if self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.scene_placement().is_some_and(|c| c.wants_point_pick_context()))
        {
            let scene = &self.tabs[i].scene;
            let size = scene.selection.borrow().view.vp_size;
            let edit = scene.viewport_edit_frame(size);
            let tile = edit
                .as_ref()
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| scene.active_model_tile_bounds(size.0, size.1));
            let bounds = iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: tile.width,
                height: tile.height,
            };
            let context = if bounds.width > 0.0 && bounds.height > 0.0 {
                let (view, eye) = if let Some((camera, _)) = edit {
                    (camera.view_proj_rte(bounds), camera.eye())
                } else {
                    let camera = scene.view_state.camera.borrow();
                    (camera.view_proj_rte(bounds), camera.eye())
                };
                Some(crate::command::PointPickContext {
                    view,
                    eye,
                    bounds,
                    aperture_px: crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
                })
            } else {
                None
            };
            let tab = &mut self.tabs[i];
            if let Some(command) = tab.active_cmd.as_mut() {
                if let Some(c) = command.scene_placement_mut() { c.set_point_pick_context(context) }
                if let Some(c) = command.insert_placement_mut() { c.refresh_point_pick_scene(&tab.scene) }
            }
        }
    }

    /// Drive the active command's step machine with one [`StepInput`], then
    /// apply the result. This is the single entry point every input source
    /// (command line, headless, dynamic input, plugin API, viewport) funnels
    /// through, so the routing from input → `on_*` method → `apply_cmd_result`
    /// lives in exactly one place. No-op when no command is active.
    pub(in crate::app) fn feed_command(&mut self, input: StepInput) -> Task<Message> {
        let task = self.feed_command_consumed(input).0;
        if self.active_tab < self.tabs.len() {
            self.refresh_picked_faces(self.active_tab);
        }
        task
    }

    /// Keeps only associative dimensions in a completed selection when the
    /// active command asks for that, deselecting the rest and reporting how
    /// many objects were dropped.
    fn filter_associative_dimension_selection(&mut self, input: StepInput) -> StepInput {
        let StepInput::SelectionComplete(handles) = input else {
            return input;
        };
        let i = self.active_tab;
        if !self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.selection_options().is_some_and(|c| c.selection_keeps_associative_dimensions()))
        {
            return StepInput::SelectionComplete(handles);
        }
        let (kept, dropped): (Vec<Handle>, Vec<Handle>) = handles.into_iter().partition(|handle| {
            // A dimension that already drives a constraint is not one to
            // convert either.
            crate::scene::parametric_constraints::dynamic_dimension_constraint(
                &self.tabs[i].scene.session.parametric_constraints,
                *handle,
            )
            .is_none()
                && crate::scene::dimension_assoc::constraint_from_associative_dimension(
                    &self.tabs[i].scene.session.document,
                    *handle,
                )
                .is_some()
        });
        for handle in &dropped {
            self.tabs[i].scene.deselect_entity(*handle);
        }
        if !dropped.is_empty() {
            let count = dropped.len();
            self.command_line.push_info(
                if count == 1 {
                    crate::t!("1 was filtered out.")
                } else {
                    crate::tf!("{count} were filtered out.")
                }
                .as_ref(),
            );
            self.refresh_properties();
        }
        StepInput::SelectionComplete(kept)
    }

    /// Keeps only block references in a completed selection when the active
    /// command asks for that (XCLIP), deselecting the rest and saying how many
    /// were ineligible.
    fn filter_block_reference_selection(&mut self, input: StepInput) -> StepInput {
        let StepInput::SelectionComplete(handles) = input else {
            return input;
        };
        let i = self.active_tab;
        if !self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.selection_options().is_some_and(|c| c.selection_keeps_block_references()))
        {
            return StepInput::SelectionComplete(handles);
        }
        let (kept, dropped): (Vec<Handle>, Vec<Handle>) = handles.into_iter().partition(|h| {
            matches!(
                self.tabs[i].scene.session.document.get_entity(*h),
                Some(document::EntityType::Insert(_))
            )
        });
        for handle in &dropped {
            self.tabs[i].scene.deselect_entity(*handle);
        }
        if !dropped.is_empty() {
            let count = dropped.len();
            self.command_line.push_info(&if count == 1 {
                "1 was ineligible for clipping.".to_string()
            } else {
                format!("{count} were ineligible for clipping.")
            });
            self.refresh_properties();
        }
        StepInput::SelectionComplete(kept)
    }

    /// Keeps only the kinds of object the active command takes, dropping
    /// the rest of a completed selection silently.
    fn filter_command_entity_selection(&mut self, input: StepInput) -> StepInput {
        let StepInput::SelectionComplete(handles) = input else {
            return input;
        };
        let i = self.active_tab;
        let Some(keep) = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.selection_options().and_then(|c| c.selection_entity_filter()))
        else {
            return StepInput::SelectionComplete(handles);
        };
        let reports = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.selection_options().is_some_and(|c| c.selection_entity_filter_reports()));
        let (kept, dropped): (Vec<Handle>, Vec<Handle>) = handles
            .into_iter()
            .partition(|h| self.tabs[i].scene.session.document.get_entity(*h).is_some_and(keep));
        for handle in &dropped {
            self.tabs[i].scene.deselect_entity(*handle);
        }
        if !dropped.is_empty() {
            if reports {
                let count = dropped.len();
                self.command_line.push_info(
                    if count == 1 {
                        crate::t!("1 was filtered out.")
                    } else {
                        crate::tf!("{count} were filtered out.")
                    }
                    .as_ref(),
                );
            }
            self.refresh_properties();
        }
        StepInput::SelectionComplete(kept)
    }

    /// Drops locked point clouds from a completed selection when the active
    /// command would move them, saying which were locked and how many went.
    fn filter_locked_point_cloud_selection(&mut self, input: StepInput) -> StepInput {
        let StepInput::SelectionComplete(handles) = input else {
            return input;
        };
        let i = self.active_tab;
        if !self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.selection_options().is_some_and(|c| c.selection_drops_locked_point_clouds()))
        {
            return StepInput::SelectionComplete(handles);
        }
        let (dropped, kept): (Vec<Handle>, Vec<Handle>) = handles.into_iter().partition(|h| {
            self.tabs[i]
                .scene
                .session.document
                .get_entity(*h)
                .is_some_and(crate::scene::is_locked_point_cloud)
        });
        for handle in &dropped {
            self.tabs[i].scene.deselect_entity(*handle);
        }
        if !dropped.is_empty() {
            let count = dropped.len();
            self.command_line.push_info(&if count == 1 {
                crate::t!("1 point cloud is locked.").into_owned()
            } else {
                crate::tf!("{count} point clouds are locked.").into_owned()
            });
            self.command_line.push_info(&if count == 1 {
                crate::t!("1 was filtered out.").into_owned()
            } else {
                crate::tf!("{count} were filtered out.").into_owned()
            });
            self.refresh_properties();
        }
        StepInput::SelectionComplete(kept)
    }

    /// Drops entities on locked layers from a completed selection when the active
    /// command rejects them (e.g. ssget ":L"), deselecting them and reporting
    /// how many were on a locked layer.
    pub(in crate::app) fn filter_locked_layer_selection(&mut self, input: StepInput) -> StepInput {
        let StepInput::SelectionComplete(handles) = input else {
            return input;
        };
        let i = self.active_tab;
        if !self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.selection_options().is_some_and(|c| c.selection_rejects_locked_layers()))
        {
            return StepInput::SelectionComplete(handles);
        }
        let (kept, dropped): (Vec<Handle>, Vec<Handle>) = handles
            .into_iter()
            .partition(|handle| !self.tabs[i].scene.is_layer_locked(*handle));
        for handle in &dropped {
            self.tabs[i].scene.deselect_entity(*handle);
        }
        if !dropped.is_empty() {
            let count = dropped.len();
            self.command_line.push_info(&if count == 1 {
                "1 was on a locked layer.".to_string()
            } else {
                format!("{count} were on a locked layer.")
            });
            self.refresh_properties();
        }
        StepInput::SelectionComplete(kept)
    }

    /// What one selection step picked, as the reference words it: `N found`
    /// for the first step, `N found, M total`, `N found (D duplicate), M
    /// total` when some were chosen already, `N found, R removed, M total` in
    /// remove mode. Returns the command's key while it gathers.
    /// Group selection: a pick or window of a gathering prompt takes every
    /// member of each selectable group it touches, when removing too, and
    /// the report counts those groups. Group by name is reported without.
    fn apply_group_pick(&mut self) -> bool {
        self.point_input.last_pick_groups = 0;
        let named = std::mem::take(&mut self.selection_ui.selection_group_named);
        let i = self.active_tab;
        let Some((picked, remove)) = self.point_input.last_pick.as_ref() else {
            return false;
        };
        if named
            || !self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|c| c.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()))
        {
            return false;
        }
        let remove = *remove;
        let (expanded, groups) = self.tabs[i].scene.expand_selectable_group_pick(picked);
        if groups == 0 {
            return false;
        }
        let expanded: Vec<_> = expanded.into_iter().collect();
        if remove {
            self.tabs[i].scene.deselect_entities(&expanded);
        } else {
            self.tabs[i].scene.select_entities(&expanded);
        }
        self.point_input.last_pick = Some((expanded, remove));
        self.point_input.last_pick_groups = groups;
        self.queue_properties_refresh(i);
        true
    }

    fn report_selection_found(&mut self, input: &StepInput) -> Option<usize> {
        let StepInput::SelectionComplete(handles) = input else {
            return None;
        };
        // A pick belongs to this step only; never to a later one.
        let last_pick = self.point_input.last_pick.take();
        let command = self.tabs[self.active_tab].active_cmd.as_ref()?;
        if !command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()) {
            return None;
        }
        let key = &**command as *const dyn crate::command::CadCommand as *const () as usize;
        if std::mem::take(&mut self.selection_ui.selection_undoing) {
            return Some(key);
        }
        let report = self.selection_ui.selection_report.as_ref()
            .filter(|report| report.command == key);
        let empty = rustc_hash::FxHashSet::default();
        let previous = report.map_or(&empty, |report| &report.handles);
        let now: rustc_hash::FxHashSet<Handle> = handles.iter().copied().collect();
        // The report counts the picked objects, including duplicates and misses.
        let (picked, remove): (rustc_hash::FxHashSet<_>, _) = match last_pick {
            Some((picked, remove)) => (picked.into_iter().collect(), remove),
            None => {
                let lost: rustc_hash::FxHashSet<_> = previous.difference(&now).copied().collect();
                if lost.is_empty() {
                    (now.difference(previous).copied().collect(), false)
                } else {
                    (lost, true)
                }
            }
        };
        let undo = picked.iter().copied()
            .filter(|handle| previous.contains(handle) == remove)
            .collect();
        self.record_selection_pick(
            key, picked.len(), now.len(), report.is_none(), remove, undo,
        );
        Some(key)
    }

    fn record_selection_pick(
        &mut self,
        key: usize,
        found: usize,
        total: usize,
        first: bool,
        remove: bool,
        undo: Vec<Handle>,
    ) {
        let known = if remove { undo.len() } else { found - undo.len() };
        if self.selection_ui.selection_undo.0 != key {
            self.selection_ui.selection_undo = (key, Vec::new());
        }
        self.selection_ui.selection_undo.1.push((undo, remove));
        let groups = std::mem::take(&mut self.point_input.last_pick_groups);
        let line = if groups > 0 && found > 0 {
            let groups = if groups == 1 {
                crate::tf!("{groups} group")
            } else {
                crate::tf!("{groups} groups")
            };
            if first && !remove {
                crate::tf!("{found} found, {groups}")
            } else if remove && known > 0 {
                crate::tf!("{found} found, {known} removed, {groups}, {total} total")
            } else if !remove && known > 0 {
                crate::tf!("{found} found ({known} duplicate), {groups}, {total} total")
            } else {
                crate::tf!("{found} found, {groups}, {total} total")
            }
        } else if found == 0 || first && !remove {
            crate::tf!("{found} found")
        } else if remove && known > 0 {
            crate::tf!("{found} found, {known} removed, {total} total")
        } else if !remove && known > 0 {
            crate::tf!("{found} found ({known} duplicate), {total} total")
        } else {
            crate::tf!("{found} found, {total} total")
        };
        self.command_line.push_info(line.as_ref());
        self.selection_ui.selection_reprompt = true;
    }

    pub(in crate::app) fn feed_viewport_selection_complete(
        &mut self,
        selection_before: (u64, usize),
    ) -> Task<Message> {
        self.feed_command_inner(StepInput::SelectionComplete(Vec::new()), Some(selection_before)).0
    }

    /// The previous report matches the set at the start of this pointer event.
    /// Check all touched members, including linked entities, before accepting an
    /// additive or subtractive pick. Replacement and mixed toggles use a snapshot.
    fn report_viewport_selection_delta(&mut self, (generation_before, count_before): (u64, usize)) -> bool {
        if self.selection_ui.selection_undoing {
            return false;
        }
        let tab = &self.tabs[self.active_tab];
        let Some(command) = tab.active_cmd.as_ref().filter(|c| c.selection_entities().is_some_and(|c| c.can_defer_viewport_selection())) else {
            return false;
        };
        let key = &**command as *const dyn crate::command::CadCommand as *const () as usize;
        let report = self.selection_ui.selection_report.as_ref()
            .filter(|report| report.command == key);
        let empty = rustc_hash::FxHashSet::default();
        let previous = match report {
            Some(report) if report.generation == generation_before && report.handles.len() == count_before => &report.handles,
            None if count_before == 0 => &empty,
            _ => return false,
        };
        let first = report.is_none();
        let Some((picked, remove)) = self.point_input.last_pick.as_ref() else {
            return false;
        };
        let remove = *remove;
        let selected = &tab.scene.session.selection_set;
        let mut changed = tab.scene.handles_expanded_for_leader_annotations(picked);
        changed.retain(|handle| {
            if remove {
                previous.contains(handle) && !selected.selected.contains(handle)
            } else {
                !previous.contains(handle) && selected.selected.contains(handle)
            }
        });
        let total = selected.selected.len();
        let expected = if remove {
            previous.len() - changed.len()
        } else {
            previous.len() + changed.len()
        };
        if expected != total
            || (!remove && changed.iter().any(|handle| {
                tab.scene.session.document.get_entity(*handle).is_none_or(|entity| {
                    command.selection_options().is_some_and(|options| {
                        options.selection_drops_locked_point_clouds()
                            && crate::scene::is_locked_point_cloud(entity)
                    })
                })
            }))
        {
            return false;
        }
        let picked: rustc_hash::FxHashSet<_> = picked.iter().copied().collect();
        let undo = picked.iter().copied()
            .filter(|handle| previous.contains(handle) == remove)
            .collect();
        if first {
            // What another command reported does not count here.
            self.selection_ui.selection_report = None;
        }
        let report = self.selection_ui.selection_report.get_or_insert_with(|| {
            crate::app::SelectionReport {
                command: key,
                generation: generation_before,
                handles: rustc_hash::FxHashSet::default(),
                deferred: false,
            }
        });
        if remove {
            for handle in changed {
                report.handles.remove(&handle);
            }
        } else {
            report.handles.extend(changed);
        }
        report.generation = selected.membership_generation;
        report.deferred = true;
        self.point_input.last_pick = None;
        self.record_selection_pick(key, picked.len(), total, first, remove, undo);
        true
    }

    fn command_selection_handles(&self) -> Vec<Handle> {
        let scene = &self.tabs[self.active_tab].scene;
        scene.selected_handles_in_order().into_iter()
            .filter(|handle| scene.session.document.get_entity(*handle).is_some())
            .collect()
    }

    /// What the running command has gathered: the selected objects in the
    /// order they were picked, or the set a script handed over.
    fn gathered_handles(&self) -> Vec<Handle> {
        let selected = self.command_selection_handles();
        if !selected.is_empty() {
            return selected;
        }
        let Some(command) = self.tabs[self.active_tab].active_cmd.as_ref() else {
            return selected;
        };
        let key = &**command as *const dyn crate::command::CadCommand as *const () as usize;
        let mut handles: Vec<Handle> = self
            .selection_ui
            .selection_report
            .as_ref()
            .filter(|report| report.command == key)
            .map(|report| report.handles.iter().copied().collect())
            .unwrap_or_default();
        handles.sort_unstable_by_key(|handle| handle.value());
        handles
    }

    fn sync_deferred_viewport_selection(&mut self) {
        let i = self.active_tab;
        let Some(command) = self.tabs[i].active_cmd.as_ref() else {
            return;
        };
        let key = &**command as *const dyn crate::command::CadCommand as *const () as usize;
        let Some(report) = self.selection_ui.selection_report.as_mut()
            .filter(|report| report.command == key && report.deferred)
        else {
            return;
        };
        report.deferred = false;
        let handles = self.command_selection_handles();
        if let Some(command) = self.tabs[i].active_cmd.as_mut() {
            let _ = command.selection_gathering_mut().map_or(CmdResult::Cancel, |cap| cap.on_selection_complete(handles));
        }
    }

    /// Dynamic UCS: a command's first point picked on a planar solid face sets
    /// the UCS to that face for the rest of the command. Returns the picked
    /// point on the face. A snapped point (`snapped`) off the face's plane
    /// belongs to other geometry, so it leaves the UCS alone.
    /// Dynamic UCS: outline the solid face under the cursor while a command
    /// that would align to it waits for its first point.
    /// `UCS FACE`'s pick outlines the face it would take the same way.
    pub(in crate::app) fn refresh_ducs_face_highlight(&mut self, i: usize, cursor: iced::Point) {
        let command = self.tabs[i].active_cmd.as_ref();
        let ucs_face_pick = command.is_some_and(|command| {
            command.name() == "UCS" && command.entity_pick_options().is_some_and(|c| c.entity_pick_uses_surface_point())
        });
        // Not while the command picks an object or a part of one: the face
        // it would align to is a drawing command's first point's.
        let dynamic = self.prefs.dynamic_ucs
            && self.drafting_settings.dynamic_ucs_restore.is_none()
            && self.point_input.last_point.is_none()
            && command.is_some_and(|command| dynamic_ucs_applies(command.name()) && !command.needs_entity_pick());
        let wanted = self.tabs[i].editing_model_space() && (ucs_face_pick || dynamic);
        let at = wanted.then(|| {
            let (vw, vh) = self.tabs[i].scene.selection.borrow().view.vp_size;
            let bounds = self.tabs[i].scene.active_model_tile_bounds(vw, vh);
            (
                bounds,
                iced::Point::new(cursor.x - bounds.x, cursor.y - bounds.y),
            )
        });
        self.tabs[i].scene.set_ducs_face_at(at);
        self.refresh_picked_faces(i);
    }

    pub(in crate::app) fn apply_dynamic_ucs(
        &mut self,
        snapped: Option<glam::DVec3>,
    ) -> Option<glam::DVec3> {
        let i = self.active_tab;
        if !self.prefs.dynamic_ucs
            || self.drafting_settings.dynamic_ucs_restore.is_some()
            || self.point_input.last_point.is_some()
            || !self.tabs[i].editing_model_space()
            || self.tabs[i]
                .active_cmd
                .as_ref()
                .is_none_or(|command| !dynamic_ucs_applies(command.name()))
        {
            return None;
        }
        let cursor = self.tabs[i].scene.selection.borrow().input.last_move_pos?;
        let (vw, vh) = self.tabs[i].scene.selection.borrow().view.vp_size;
        let bounds = self.tabs[i].scene.active_model_tile_bounds(vw, vh);
        let local = iced::Point::new(cursor.x - bounds.x, cursor.y - bounds.y);
        let (ucs, pick) = self.tabs[i].scene.planar_face_ucs_at(bounds, local)?;
        if let Some(point) = snapped {
            let normal = glam::DVec3::new(ucs.x_axis.x, ucs.x_axis.y, ucs.x_axis.z)
                .cross(glam::DVec3::new(ucs.y_axis.x, ucs.y_axis.y, ucs.y_axis.z))
                .normalize_or_zero();
            let off_plane = (point - pick).dot(normal).abs();
            if off_plane > 1.0e-6 * (1.0 + point.length().max(pick.length())) {
                return None;
            }
        }
        let saved = self.tabs[i].active_ucs.take();
        self.drafting_settings.dynamic_ucs_restore = Some((self.tabs[i].id, saved));
        self.tabs[i].active_ucs = Some(ucs);
        self.tabs[i].sync_ucs_to_scene();
        self.push_ucs_to_cmd(i);
        Some(pick)
    }

    /// `feed_command`, also reporting whether the step actually took the input.
    /// Only a `Text` token can come back unclaimed (`on_text_input` returning
    /// `None`), which is what lets the caller read it as something else — a
    /// typed distance, say — instead of guessing beforehand.
    pub(in crate::app) fn feed_command_consumed(
        &mut self,
        input: StepInput,
    ) -> (Task<Message>, bool) {
        if let StepInput::Point(point) = &input {
            self.note_recorded_point(*point);
        }
        let step = input.clone();
        self.recorded(|app| app.step_row(&step), |app| app.feed_command_inner(input, None))
    }

    pub(in crate::app) fn prepare_hatch_boundaries(&mut self, i: usize, input: &StepInput) {
        let tab = &mut self.tabs[i];
        let Some(panel) = tab.active_cmd.as_mut().and_then(|command| command.hatch_panel_mut()) else {
            return;
        };
        let Some(plane) = panel.hatch_boundary_plane(input) else {
            return;
        };
        match input {
            StepInput::Point(_) => {
                let sources = tab.scene.boundary_sources_on_screen(plane, 1.0e-6);
                panel.add_hatch_boundary_sources(sources, true);
            }
            StepInput::SelectionComplete(handles) => {
                let missing: Vec<_> = handles.iter().copied()
                    .filter(|&handle| panel.hatch_boundary_source_missing(handle))
                    .collect();
                let sources = tab.scene.boundary_sources_for_selection(plane, 1.0e-6, &missing);
                panel.add_hatch_boundary_sources(sources, false);
            }
            _ => {}
        }
    }

    /// A pick or selection without a boundary in the command's plane is given
    /// again in the plane of the objects themselves, when they lie at another
    /// height. `None` when no plane has one.
    pub(in crate::app) fn hatch_at_another_height(
        &mut self,
        i: usize,
        input: &StepInput,
    ) -> Option<CmdResult> {
        const FLAT: f64 = 1.0e-6;
        let tab = &mut self.tabs[i];
        let command = tab.active_cmd.as_mut()?;
        let panel = command.hatch_panel_mut()?;
        let plane = panel.hatch_missed_plane()?;
        let planes = match input {
            StepInput::Point(point) => {
                let local = plane.to_local(*point);
                tab.scene.boundary_planes(plane, FLAT, None, Some([local.x, local.y]))
            }
            StepInput::SelectionComplete(handles) if !handles.is_empty() => {
                let planes = tab.scene.boundary_planes(plane, FLAT, Some(handles), None);
                // Objects at several heights have no plane in common.
                if planes.len() == 1 { planes } else { Vec::new() }
            }
            _ => return None,
        };
        planes.into_iter().filter(|(height, ..)| height.abs() > FLAT).find(|(_, plane, handles)| {
            let sources = tab.scene.boundary_sources_for_selection(*plane, FLAT, handles);
            panel.move_hatch_plane(*plane, sources, input)
        })?;
        match input {
            StepInput::Point(point) => Some(command.on_point(*point)),
            StepInput::SelectionComplete(handles) => {
                let gathering = command.selection_gathering_mut()?;
                Some(gathering.on_selection_complete(handles.clone()))
            }
            _ => None,
        }
    }

    fn feed_command_inner(
        &mut self,
        input: StepInput,
        viewport_selection_before: Option<(u64, usize)>,
    ) -> (Task<Message>, bool) {
        if let Some(task) = self.answer_beside_command(&input) {
            return (task, true);
        }
        if matches!(input, StepInput::Point(_)) {
            let _ = self.apply_dynamic_ucs(None);
        }
        // Typed, scripted and API input reaches the command without a cursor
        // move, which is what otherwise hands it the current UCS: a
        // dimension started after a UCS change was drawn in the world plane.
        self.push_ucs_to_cmd(self.active_tab);
        // Whatever reaches the command ends a typed window still waiting
        // for its opposite corner.
        if let Some((_, first)) = self.point_input.typed_window_corner.take() {
            self.close_typed_window_box(self.active_tab, first);
        }
        let Some(input) = self.settle_selection_input(input, viewport_selection_before) else {
            return (self.apply_cmd_result(CmdResult::NeedPoint), true);
        };
        self.tell_clipped_references(self.active_tab);
        // Selection keywords (P / PREVIOUS, L / LAST) consume the token
        // before it reaches the command (#426).
        if let StepInput::Text(s) = &input {
            let kw_input = s.clone();
            if let Some(task) = self.try_selection_keyword(&kw_input) {
                return (task, true);
            }
        }
        let i = self.active_tab;
        let Some(input) = self.settle_point_input(i, input) else {
            return (Task::none(), true);
        };
        if let StepInput::EntityPick(handle, point) = &input {
            if !self.prepare_entity_pick(i, *handle, *point) {
                return (Task::none(), true);
            }
        }
        let selection_entities = match &input {
            StepInput::SelectionComplete(handles)
                if self.tabs[i].active_cmd.as_ref().is_some_and(|command| command.selection_entities().is_some_and(|c| c.needs_selection_entities())) => Some(handles),
            _ => None,
        };
        if let Some(handles) = selection_entities {
            self.inject_selection_entities(i, handles);
        }
        self.refresh_command_point_pick_context(i);
        let ctrl = self.keys.ctrl_down;
        let shift = self.keys.shift_down;
        self.prepare_hatch_boundaries(i, &input);
        let picked_handle = if let StepInput::EntityPick(h, _) = &input {
            Some(*h)
        } else {
            None
        };
        // HATCHEDIT starts over on the hatch picked, with its own values; once it
        // has one, the pick is of a hatch to take the settings from.
        if let Some(handle) = picked_handle.filter(|handle| {
            !handle.is_null()
                && self.tabs[i]
                    .active_cmd
                    .as_ref()
                    .is_some_and(|c| {
                        c.name() == "HATCHEDIT"
                            && c.needs_entity_pick()
                            && c.hatch_panel().is_none_or(|panel| panel.hatch_panel_edit().is_none())
                    })
        }) {
            self.start_hatchedit_over(i, handle);
            return (Task::none(), true);
        }
        let is_escape = matches!(&input, StepInput::Escape);
        let keyed = matches!(&input, StepInput::Text(_) | StepInput::Enter);
        let typed = matches!(&input, StepInput::Text(_));
        let displacement_target =
            matches!(&input, StepInput::Enter).then(|| self.first_point_displacement(i)).flatten();
        let refusal = picked_handle.and_then(|handle| self.entity_pick_refusal(i, handle));
        let hatch_input = (matches!(&input, StepInput::Point(_) | StepInput::SelectionComplete(_))
            && self.tabs[i].active_cmd.as_ref().is_some_and(|command| command.hatch_panel().is_some()))
        .then(|| input.clone());
        let (result, panel_updates, moved_step): (Option<CmdResult>, Vec<_>, bool) = {
            let Some(cmd) = self.tabs[i].active_cmd.as_mut() else {
                return (Task::none(), false);
            };
            if let Some(c) = cmd.modifier_keys_mut() { c.set_ctrl(ctrl) }
            if let Some(c) = cmd.modifier_keys_mut() { c.set_shift(shift) }
            let before = typed.then(|| crate::command::step_signature(cmd.as_ref()));
            let res = step_result(cmd.as_mut(), input, refusal, displacement_target);
            let updates = cmd.plugin_command_mut().map_or(Vec::new(), |c| c.take_pending_panel_updates());
            // Text a step took without a result (a count, a toggle) still
            // moved the prompt on; read as unclaimed, it was fed again as a
            // distance into the next step (#1571).
            let moved_step = res.is_none()
                && before.is_some_and(|b| b != crate::command::step_signature(cmd.as_ref()));
            (res, updates, moved_step)
        };
        let result = hatch_input
            .and_then(|input| self.hatch_at_another_height(i, &input))
            .or(result);
        self.apply_panel_or_dialog_updates(panel_updates);
        if let Some(handle) = picked_handle {
            self.record_dimension_entity_points(i, None, handle, Vec::new());
        }
        // A committed dimension still needs the snaps its command just let
        // go of (DIM resets its inner command); the commit resyncs (#3203).
        if !matches!(result, Some(CmdResult::Edit(DocumentEdit::CommitDimension { .. }))) {
            self.sync_dimension_snaps(i);
        }
        if is_escape {
            self.tabs[i].pending_pause_tokens = None;
        }
        match result {
            Some(r) => {
                let task = self.apply_cmd_result(r);
                // A keyword can move the step without the cursor moving
                // (PEDIT Next vertex): redraw its preview now (#1628).
                if keyed && self.active_tab == i {
                    self.refresh_active_cmd_preview(i);
                }
                (task, true)
            }
            None => {
                if moved_step && self.active_tab == i {
                    self.refresh_active_cmd_preview(i);
                }
                (Task::none(), moved_step)
            }
        }
    }

    /// XCLIP / CLIP learn which chosen references carry a clip already.
    fn tell_clipped_references(&mut self, i: usize) {
        let tab = &mut self.tabs[i];
        if let Some(command) = tab.active_cmd.as_mut() {
            let document = &tab.scene.session.document;
            if let Some(c) = command.selection_options_mut() { c.inject_clipped(&|h| {
                crate::scene::pick::xclip::filter_handle(document, h).is_some()
            }) }
        }
    }

    /// Input that something beside the running command takes: the name of a
    /// COGO point, or the OK of the Hatch panel.
    fn answer_beside_command(&mut self, input: &StepInput) -> Option<Task<Message>> {
        // A COGO point's name asked for the command (point creation settings).
        if matches!(self.point_ui.point_name, crate::app::civil::PointName::Asking)
            && self.tabs[self.active_tab].active_cmd.as_ref().is_some_and(|c| c.point_field().is_some())
        {
            match input {
                StepInput::Text(t) => return Some(self.take_point_name(&t.clone())),
                StepInput::Enter => return Some(self.take_point_name("")),
                _ => {}
            }
        }
        // Enter (or Space) on HATCHEDIT with edits on its Hatch panel, or
        // loops picked to add or remove, is the panel's OK: the edits go onto the hatch. With no edits, or while an
        // option's own prompt is up, Enter goes to the command as usual.
        if matches!(input, StepInput::Enter) {
            let edit = self.tabs[self.active_tab].active_cmd.as_ref().and_then(|command| {
                let panel = command.hatch_panel()?;
                panel.hatch_settings()?;
                panel.hatch_panel_edit().filter(|_| panel.hatch_edit_changes())
            });
            if let Some((handle, before, after)) = edit {
                self.apply_hatch_panel_edit(handle, &before, &after);
                return Some(Task::none());
            }
        }
        None
    }

    /// The selection a step gets: with whole groups, without what the command
    /// does not take, and handed over at Enter where the command gathers until
    /// then. `None` when the prompt only comes back.
    fn settle_selection_input(
        &mut self,
        input: StepInput,
        viewport_selection_before: Option<(u64, usize)>,
    ) -> Option<StepInput> {
        let input = if matches!(&input, StepInput::SelectionComplete(_)) {
            let grouped = self.apply_group_pick();
            if viewport_selection_before.is_some_and(|before| self.report_viewport_selection_delta(before)) {
                return None;
            }
            if grouped || viewport_selection_before.is_some() {
                StepInput::SelectionComplete(self.command_selection_handles())
            } else {
                input
            }
        } else {
            if matches!(&input, StepInput::Enter | StepInput::Text(_) | StepInput::EntityPick(..)) {
                self.sync_deferred_viewport_selection();
            }
            input
        };
        let gathering = self.report_selection_found(&input);
        // A command that takes associative dimensions only keeps just those:
        // the rest leave the selection and the count of what went is reported,
        // as the reference does while gathering.
        let input = self.filter_associative_dimension_selection(input);
        let input = self.filter_block_reference_selection(input);
        let input = self.filter_locked_point_cloud_selection(input);
        let input = self.filter_locked_layer_selection(input);
        let input = self.filter_command_entity_selection(input);
        if let (Some(key), StepInput::SelectionComplete(kept)) = (gathering, &input) {
            let scene = &self.tabs[self.active_tab].scene;
            self.selection_ui.selection_report = Some(crate::app::SelectionReport {
                command: key,
                generation: scene.session.selection_set.membership_generation,
                handles: kept.iter().copied().collect(),
                deferred: false,
            });
        }
        // A command that takes its set at Enter: a pick only adds to it, and
        // Enter hands over what is selected by then.
        let until_enter = self.tabs[self.active_tab].active_cmd.as_ref().is_some_and(|command| {
            command
                .selection_gathering()
                .is_some_and(|cap| cap.is_selection_gathering() && cap.gathers_until_enter())
        });
        Some(match input {
            StepInput::SelectionComplete(_) if until_enter => {
                return None;
            }
            StepInput::Enter if until_enter => match self.gathered_handles() {
                handles if handles.is_empty() => StepInput::Enter,
                handles => StepInput::SelectionComplete(handles),
            },
            other => other,
        })
    }

    /// The point a step gets: the default start for Enter, a typed point where
    /// its object snap puts it. `None` when the point is refused.
    fn settle_point_input(&mut self, i: usize, input: StepInput) -> Option<StepInput> {
        let default_start = matches!(&input, StepInput::Enter)
            && self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.enter_accepts_default_start());
        let default_start = default_start.then(|| self.default_draw_start(i));
        let input = match default_start {
            Some(start) => StepInput::Point(start),
            None => input,
        };
        // A typed point after an object snap override snaps where it lands.
        let mut snapped = None;
        let input = match input {
            StepInput::Point(point) if default_start.is_none() => match self.typed_override_snap(i, point) {
                Some(Err(())) => return None,
                Some(Ok(Some(hit))) => {
                    let world = hit.world;
                    snapped = Some(hit);
                    StepInput::Point(world)
                }
                _ => StepInput::Point(point),
            },
            other => other,
        };
        if let StepInput::Point(point) = &input {
            if !self.command_point_allowed(i, *point) {
                return None;
            }
            self.keys.angle_override = None;
            // Typed / dynamic-input / headless points carry no snap (unless an
            // override snapped them), but the accepted-snap list must stay
            // index-parallel with the points the command collects.
            // Interactive picks record themselves in the click handler and
            // never reach here.
            if !self.record_accepted_snap(i, snapped, None, *point) {
                return None;
            }
            self.snapper.clear_override();
        }
        if let Some(start) = default_start {
            self.point_input.last_point = Some(start);
            self.dyn_ui.dyn_user_reshaped = false;
            self.dyn_ui.dyn_coord_absolute = self.prefs.dyn_pointer_absolute;
            self.dyn_ui.dyn_coord_wcs = false;
            self.dyn_ui.dyn_at_typed = false;
            self.sync_dyn_fields();
            self.reset_tracking_after_point();
            self.push_ucs_to_cmd(i);
        }
        Some(input)
    }

    /// Give the command what it wants to know of the object about to be picked.
    /// `false` when the pick is refused.
    fn prepare_entity_pick(&mut self, i: usize, handle: Handle, point: glam::DVec3) -> bool {
        if !self.dimension_acquisition_allowed(i, None) {
            return false;
        }
        let solid_pick = matches!(
            self.tabs[i].scene.session.document.get_entity(handle),
            Some(
                document::EntityType::Solid3D(_)
                    | document::EntityType::Surface(_)
                    | document::EntityType::Region(_)
                    | document::EntityType::Body(_)
            )
        );
        let direction = if solid_pick {
            self.tabs[i]
                .scene
                .solid_planar_face_normal_at(handle, point)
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
        };
        if let Some(command) = self.tabs[i].active_cmd.as_mut() {
            if let Some(c) = command.entity_pick_options_mut() { c.set_entity_pick_direction(direction) }
        }
        if self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.pick_injection().is_some_and(|c| c.inject_before_entity_pick()))
        {
            if let Some(entity) = self.tabs[i].scene.session.document.get_entity(handle).cloned() {
                let tab = &mut self.tabs[i];
                if let Some(command) = tab.active_cmd.as_mut() {
                    if let Some(c) = command.pick_injection_mut() { c.inject_picked_entity(entity) }
                    if let Some(c) = command.pick_injection_mut() { c.inject_picked_from(&tab.scene.session.document) }
                }
            }
        }
        true
    }

    /// Give the command the objects of `handles` themselves.
    fn inject_selection_entities(&mut self, i: usize, handles: &[Handle]) {
        let exclude_locked = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.selection_options().is_some_and(|c| c.selection_entities_exclude_locked()));
        let entities = {
            let scene = &self.tabs[i].scene;
            handles
                .iter()
                .filter(|handle| !exclude_locked || !scene.is_layer_locked(**handle))
                .filter_map(|handle| {
                    scene.session.document.get_entity(*handle).cloned().map(|entity| {
                        let surface_area = scene
                            .models.meshes
                            .get(handle)
                            .or_else(|| scene.models.block_meshes.get(handle))
                            .map(|mesh| mesh.metrics.surface_area);
                        SelectionEntity {
                            handle: *handle,
                            entity,
                            surface_area,
                        }
                    })
                })
                .collect()
        };
        if let Some(command) = self.tabs[i].active_cmd.as_mut() {
            if let Some(c) = command.selection_entities_mut() { c.inject_selection_entities(entities) }
        }
    }

    /// HATCHEDIT on hatch `handle`; anything else ends the command.
    fn start_hatchedit_over(&mut self, i: usize, handle: Handle) {
        if let Some(cmd) = self.hatchedit_on(i, handle) {
            self.command_line.push_info(&crate::command::CadCommand::prompt(&cmd));
            self.tabs[i].active_cmd = Some(Box::new(cmd));
        } else {
            self.command_line
                .push_error(crate::t!("HATCHEDIT: not a hatch entity.").as_ref());
            self.tabs[i].active_cmd = None;
        }
    }

    /// Classify one typed token into a [`StepInput`] and route it through the
    /// shared [`Self::feed_command`]. An object-pick step takes a hex handle; a
    /// coordinate is parsed (and, like the GUI command line, interpreted in the
    /// active UCS); anything else is an option keyword / value. Used by both the
    /// GUI command line and headless automation.
    pub(in crate::app) fn feed_active_cmd(&mut self, token: &str) -> Task<Message> {
        self.recorded(|_| Some(token.trim().to_string()), |app| app.feed_active_cmd_token(token))
    }

    fn feed_active_cmd_token(&mut self, token: &str) -> Task<Message> {
        let i = self.active_tab;
        if self.point_input.typed_window_corner.is_some() {
            if let Some(task) = self.typed_object_pick(token) {
                return task;
            }
        }
        let trimmed = token.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("ENTER")
            || trimmed.eq_ignore_ascii_case("RETURN")
        {
            return self.feed_command(StepInput::Enter);
        }
        // Object-pick step: the token is a handle (as returned by `query`).
        if self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|c| c.needs_entity_pick() || c.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()))
        {
            return self.feed_object_token(i, token);
        }
        // Keywords, distances and points fed here (option buttons, the
        // context menu, scripts) join the Recent Input list like typed ones.
        self.command_line.record_recent_input(token);
        if self.take_point_modifier(i, token) {
            return Task::none();
        }
        let resolved = match self.resolve_snap_word(i, token) {
            Ok(word) => word,
            Err(kind) => {
                self.apply_snap_override(kind);
                return Task::none();
            }
        };
        let token = resolved.as_deref().unwrap_or(token);
        if self.try_angle_override(token) {
            return Task::none();
        }
        if let Some(wcs) = self.typed_coordinate_wcs(i, token, self.relative_input_base(i)) {
            // Match the GUI command line: typed coordinates are in the active
            // UCS (relative offsets are rotated by the UCS axes), so a multi-
            // token `LINE 0,0 10,10` under a rotated UCS lands correctly.
            if !self.command_point_allowed(i, wcs) {
                return Task::none();
            }
            let typed_base = self.relative_input_base(i);
            self.point_input.last_point = Some(wcs);
            self.push_ucs_to_cmd(i);
            // A relative `@d<a` carries a direction: commands with a deferred
            // TAN/PER pick resolve it from that direction, not from the
            // provisional point the host computed.
            if crate::app::helpers::parse_coord(token).is_some_and(|(_, kind)| kind.is_relative()) {
                let offset = wcs - typed_base.unwrap_or(glam::DVec3::ZERO);
                let distance = offset.length();
                let dir = offset.normalize_or_zero();
                if dir.length_squared() > 0.5 {
                    if let Some(result) = self.tabs[i]
                        .active_cmd
                        .as_mut()
                        .and_then(|c| c.on_typed_point(wcs, Some(dir), Some(distance)))
                    {
                        if !self.record_accepted_snap(i, None, None, wcs) {
                            return Task::none();
                        }
                        return self.apply_cmd_result(result);
                    }
                }
            }
            self.feed_command(StepInput::Point(wcs))
        } else {
            // The step reads the token first: at a great many point prompts a
            // bare number is the step's own value, not a distance — ROTATE's
            // angle, SCALE's factor, CIRCLE's radius. Only a token no step
            // claims becomes direct distance entry, measured along the cursor
            // direction from the command's anchor. Under a typed `<angle`
            // the number is the distance along it first.
            if self.keys.angle_override.is_some() {
                if let Some(distance) = self.try_direct_distance_entry(token) {
                    return distance;
                }
            }
            // A read before this one must not answer for the step.
            let _ = crate::entities::entry::take_last_entry_error();
            let (task, consumed) = self.feed_command_consumed(StepInput::Text(token.to_string()));
            if consumed {
                return task;
            }
            let step_error = crate::entities::entry::take_last_entry_error();
            if let Some(distance) = self.try_direct_distance_entry(token) {
                return distance;
            }
            self.refuse_typed_text(token, step_error);
            task
        }
    }

    /// Take a word that changes how the next point is given: FROM, MTP,
    /// tracking or a point filter.
    fn take_point_modifier(&mut self, i: usize, token: &str) -> bool {
        if token.trim_start_matches('_').eq_ignore_ascii_case("FROM") && self.point_modifier_step(i)
        {
            self.start_from_modifier(i);
            return true;
        }
        let is_mtp = token.trim_start_matches('_').eq_ignore_ascii_case("MTP")
            || token.trim_start_matches('_').eq_ignore_ascii_case("M2P");
        if is_mtp && self.point_modifier_step(i) {
            self.start_mtp_modifier(i);
            return true;
        }
        if crate::command::is_tracking_token(token) && self.point_modifier_step(i) {
            self.start_tracking_modifier(i);
            return true;
        }
        if crate::command::is_temporary_tracking_token(token) && self.point_modifier_step(i) {
            self.start_temporary_tracking_modifier(i);
            return true;
        }
        if let Some(filter) =
            crate::command::PointFilter::parse(token).filter(|_| self.point_modifier_step(i))
        {
            self.start_point_filter_modifier(i, filter);
            return true;
        }
        false
    }

}

/// What the command answers to `input`: `refusal` in place of an object it
/// cannot take, and `displacement_target` for Enter at a move's second point.
fn step_result(
    cmd: &mut dyn crate::command::CadCommand,
    input: StepInput,
    refusal: Option<CmdResult>,
    displacement_target: Option<glam::DVec3>,
) -> Option<CmdResult> {
    // Enter at a step that offers it as an answer ("Done", "Exit")
    // finishes the command; only Esc and a bare Enter cancel it.
    let finishes = matches!(&input, StepInput::Enter)
        && cmd.options().iter().any(|option| option.keyword.is_empty());
    let res = match input {
        StepInput::Point(p) => Some(cmd.on_point(p)),
        StepInput::Text(s) => {
            let s = crate::i18n::source_option(&cmd.prompt(), &s).unwrap_or(s);
            let s = normalize_global_option_keyword(cmd, &s).unwrap_or(s);
            cmd.on_text_input(&s)
        }
        StepInput::EntityPick(h, p) => Some(refusal.unwrap_or_else(|| cmd.on_entity_pick(h, p))),
        StepInput::StructurePick(h, p) => Some(cmd.object_point_pick_mut().map_or(crate::command::CmdResult::Cancel, |c| c.on_structure_pick(h, p))),
        StepInput::SelectionComplete(hs) => Some(cmd.selection_gathering_mut().map_or(CmdResult::Cancel, |cap| cap.on_selection_complete(hs))),
        StepInput::Tangent(o, p) => Some(crate::command::tangent_point(cmd, o, p)),
        StepInput::EditorClosed(c) => Some(cmd.on_editor_closed(c)),
        StepInput::Enter => Some(match displacement_target {
            Some(target) => cmd.on_point(target),
            None => cmd.on_enter(),
        }),
        StepInput::Escape => Some(cmd.on_escape()),
    };
    match res {
        Some(CmdResult::Cancel) if finishes => Some(CmdResult::Done),
        other => other,
    }
}

/// The words of a command line, a `"double quoted"` run (a layer or style
/// name with spaces) staying one word with its quotes, so the line can be
/// rejoined for the next command unchanged. Only a quote that starts a word
/// opens a run, so inch marks (`@5'6",0`) stay plain words.
pub(in crate::app) fn quoted_words(line: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut start = None;
    let mut quoted = false;
    for (at, c) in line.char_indices() {
        if c == '"' && (quoted || start.is_none()) {
            quoted = !quoted;
        }
        if c.is_whitespace() && !quoted {
            if let Some(from) = start.take() {
                words.push(&line[from..at]);
            }
        } else if start.is_none() {
            start = Some(at);
        }
    }
    words.extend(start.map(|from| &line[from..]));
    words
}

/// A word as a prompt takes it: without the quotes that kept it whole.
pub(in crate::app) fn unquote(word: &str) -> &str {
    word.strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(word)
}

/// Strip a leading global-keyword `_` prefix (standard CAD LISP convention, e.g.
/// `"_N"`, `"_C"`, `"_E"`) only when the bare token matches one of the active
/// command's declared options or bracketed prompt keywords. Free-text prompts
/// (such as `TEXT` content or layer names) have no matching option, so
/// `_`-prefixed strings are preserved verbatim.
fn normalize_global_option_keyword(cmd: &dyn crate::command::CadCommand, raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix('_')?;
    if stripped.is_empty() || stripped.starts_with('_') {
        return None;
    }
    let upper = stripped.to_ascii_uppercase();
    for opt in cmd.options() {
        let kw = opt.keyword.trim().to_ascii_uppercase();
        let lbl = opt.label.trim().to_ascii_uppercase();
        if (!kw.is_empty() && upper == kw)
            || (!lbl.is_empty() && upper == lbl)
            || (!kw.is_empty() && upper.len() >= kw.len() && lbl.starts_with(&upper))
        {
            return Some(stripped.to_string());
        }
    }
    let prompt = cmd.prompt();
    let mut rest = prompt.as_str();
    while let Some(open) = rest.find('[') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find(']') else {
            break;
        };
        let inside = &after_open[..close];
        for part in inside.split(['/', ' ']) {
            let clean = part.trim().trim_matches(|c: char| !c.is_alphanumeric() && c != '=');
            if clean.is_empty() {
                continue;
            }
            if let Some((lhs, rhs)) = clean.split_once('=') {
                if upper.eq_ignore_ascii_case(lhs) || upper.eq_ignore_ascii_case(rhs) {
                    return Some(stripped.to_string());
                }
                continue;
            }
            let part_upper = clean.to_ascii_uppercase();
            let caps: String = clean.chars().take_while(|c| c.is_ascii_uppercase()).collect();
            if upper == part_upper
                || (!caps.is_empty() && upper == caps)
                || (!caps.is_empty() && upper.len() >= caps.len() && part_upper.starts_with(&upper))
            {
                return Some(stripped.to_string());
            }
        }
        rest = &after_open[close + 1..];
    }
    None
}

#[cfg(test)]
mod quoted_word_tests {
    use super::{quoted_words, unquote};

    #[test]
    fn a_quoted_name_stays_one_word() {
        let words = quoted_words(r#"-LAYER N "Power Cables" 0,0  "" end"#);
        assert_eq!(words, ["-LAYER", "N", r#""Power Cables""#, "0,0", r#""""#, "end"]);
        assert_eq!(unquote(words[2]), "Power Cables");
        assert_eq!(unquote(words[4]), "");
        assert_eq!(unquote("Walls"), "Walls");
        assert_eq!(quoted_words("LINE 0,0 10,0"), ["LINE", "0,0", "10,0"]);
        assert_eq!(quoted_words(r#"LINE 0,0 @5'6",0 @0,2" "#), ["LINE", "0,0", r#"@5'6",0"#, r#"@0,2""#]);
    }

    #[test]
    fn issue_17_hex_handles_and_underscore_keywords_work_in_script_commands() {
        use document::entities::{EntityType, Line};

        let mut app = crate::app::OpenCADStudio::new_for_test();
        app.tabs[0].is_start = false;
        app.prefs.script_commands = true;

        // Add lines whose handles may be purely decimal digits (e.g. 0x100)
        let h1 = app.tabs[0]
            .scene
            .session
            .document
            .add_entity(EntityType::Line(Line::from_coords(
                0.0, 0.0, 0.0, 10.0, 0.0, 0.0,
            )))
            .expect("add line");
        let h2 = app.tabs[0]
            .scene
            .session
            .document
            .add_entity(EntityType::Line(Line::from_coords(
                0.0, 5.0, 0.0, 10.0, 5.0, 0.0,
            )))
            .expect("add line 2");

        // 1. MIRROR with 0x handle and "_N" global keyword keeps source and adds copy
        let mirror_cmd = format!("_.MIRROR 0x{:X} ENTER 0,0 0,10 _N", h1.value());
        let task = app.run_script_command_line(&mirror_cmd, true, true);
        let _ = app.drive_headless_task(task);
        assert_eq!(
            app.tabs[0].scene.session.document.entities().count(),
            3,
            "MIRROR with 0x handle and _N should keep source and add mirrored copy"
        );

        // 2. ERASE with 0x handle deletes that exact entity without triggering a window box
        let erase_cmd = format!("_.ERASE 0x{:X} ENTER", h2.value());
        let task = app.run_script_command_line(&erase_cmd, true, true);
        let _ = app.drive_headless_task(task);
        assert!(
            app.tabs[0].scene.session.document.get_entity(h2).is_none(),
            "ERASE with 0x handle should erase target entity"
        );
        assert_eq!(app.tabs[0].scene.session.document.entities().count(), 2);

        // 3. Selection keyword with leading "_" ("_ALL") works in ERASE
        let task = app.run_script_command_line("_.ERASE _ALL ENTER", true, true);
        let _ = app.drive_headless_task(task);
        assert_eq!(
            app.tabs[0].scene.session.document.entities().count(),
            0,
            "ERASE _ALL should erase all entities"
        );

        // 4. _.ARC _C (Center option with "_" prefix) creates an arc centered at (0,0) R=10
        let task = app.run_script_command_line("_.ARC _C 0,0 10,0 0,10", true, true);
        let _ = app.drive_headless_task(task);
        let arc = app.tabs[0]
            .scene
            .session
            .document
            .entities()
            .find_map(|e| match e {
                EntityType::Arc(a) => Some(a),
                _ => None,
            })
            .expect("_.ARC _C 0,0 10,0 0,10 should create an ARC");
        assert!((arc.center.x - 0.0).abs() < 1e-6 && (arc.center.y - 0.0).abs() < 1e-6);
        assert!((arc.radius - 10.0).abs() < 1e-6);

        // 5. _.ZOOM _E executes ZOOM EXTENTS cleanly without stranding ZOOM WINDOW
        let task = app.run_script_command_line("_.ZOOM _E", true, true);
        let _ = app.drive_headless_task(task);
        assert!(
            app.tabs[0].active_cmd.is_none(),
            "_.ZOOM _E should finish ZOOM EXTENTS rather than staying in ZOOM WINDOW"
        );
    }
}
