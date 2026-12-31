use super::*;
use crate::command::result::DocumentEdit;
use crate::ui::command_line::CommandLineMsg;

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
        let report = if first {
            self.selection_ui.selection_report.insert(crate::app::SelectionReport {
                command: key,
                generation: generation_before,
                handles: rustc_hash::FxHashSet::default(),
                deferred: false,
            })
        } else {
            self.selection_ui.selection_report.as_mut().expect("matched command selection report")
        };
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
        // A COGO point's name asked for the command (point creation settings).
        if matches!(self.point_ui.point_name, crate::app::civil::PointName::Asking)
            && self.tabs[self.active_tab].active_cmd.as_ref().is_some_and(|c| c.point_field().is_some())
        {
            match &input {
                StepInput::Text(t) => return (self.take_point_name(&t.clone()), true),
                StepInput::Enter => return (self.take_point_name(""), true),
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
                return (Task::none(), true);
            }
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
        let input = if matches!(&input, StepInput::SelectionComplete(_)) {
            let grouped = self.apply_group_pick();
            if viewport_selection_before.is_some_and(|before| self.report_viewport_selection_delta(before)) {
                return (self.apply_cmd_result(CmdResult::NeedPoint), true);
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
        let input = match input {
            StepInput::SelectionComplete(_) if until_enter => {
                return (self.apply_cmd_result(CmdResult::NeedPoint), true);
            }
            StepInput::Enter if until_enter => match self.gathered_handles() {
                handles if handles.is_empty() => StepInput::Enter,
                handles => StepInput::SelectionComplete(handles),
            },
            other => other,
        };
        // XCLIP / CLIP learn which chosen references carry a clip already.
        {
            let i = self.active_tab;
            let tab = &mut self.tabs[i];
            if let Some(command) = tab.active_cmd.as_mut() {
                let document = &tab.scene.session.document;
                if let Some(c) = command.selection_options_mut() { c.inject_clipped(&|h| {
                    crate::scene::pick::xclip::filter_handle(document, h).is_some()
                }) }
            }
        }
        // Selection keywords (P / PREVIOUS, L / LAST) consume the token
        // before it reaches the command (#426).
        if let StepInput::Text(s) = &input {
            let kw_input = s.clone();
            if let Some(task) = self.try_selection_keyword(&kw_input) {
                return (task, true);
            }
        }
        let i = self.active_tab;
        let default_start = matches!(&input, StepInput::Enter)
            && self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.enter_accepts_default_start());
        let input = if default_start {
            StepInput::Point(self.default_draw_start(i))
        } else {
            input
        };
        // A typed point after an object snap override snaps where it lands.
        let mut snapped = None;
        let input = match input {
            StepInput::Point(point) if !default_start => match self.typed_override_snap(i, point) {
                Some(Err(())) => return (Task::none(), true),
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
                return (Task::none(), true);
            }
            self.keys.angle_override = None;
            // Typed / dynamic-input / headless points carry no snap (unless an
            // override snapped them), but the accepted-snap list must stay
            // index-parallel with the points the command collects.
            // Interactive picks record themselves in the click handler and
            // never reach here.
            if !self.record_accepted_snap(i, snapped, None, *point) {
                return (Task::none(), true);
            }
            self.snapper.clear_override();
        }
        if default_start {
            let StepInput::Point(point) = &input else {
                unreachable!("default command start must be a point");
            };
            self.point_input.last_point = Some(*point);
            self.dyn_ui.dyn_user_reshaped = false;
            self.dyn_ui.dyn_coord_absolute = self.prefs.dyn_pointer_absolute;
            self.dyn_ui.dyn_coord_wcs = false;
            self.dyn_ui.dyn_at_typed = false;
            self.sync_dyn_fields();
            self.reset_tracking_after_point();
            self.push_ucs_to_cmd(i);
        }
        if let StepInput::EntityPick(handle, point) = &input {
            if !self.dimension_acquisition_allowed(i, None) {
                return (Task::none(), true);
            }
            let solid_pick = matches!(
                self.tabs[i].scene.session.document.get_entity(*handle),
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
                    .solid_planar_face_normal_at(*handle, *point)
            } else {
                self.tabs[i]
                    .scene
                    .session.document
                    .get_entity(*handle)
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
                if let Some(entity) = self.tabs[i].scene.session.document.get_entity(*handle).cloned() {
                    let tab = &mut self.tabs[i];
                    if let Some(command) = tab.active_cmd.as_mut() {
                        if let Some(c) = command.pick_injection_mut() { c.inject_picked_entity(entity) }
                        if let Some(c) = command.pick_injection_mut() { c.inject_picked_from(&tab.scene.session.document) }
                    }
                }
            }
        }
        let selection_entities = match &input {
            StepInput::SelectionComplete(handles)
                if self.tabs[i].active_cmd.as_ref().is_some_and(|command| command.selection_entities().is_some_and(|c| c.needs_selection_entities())) => Some(handles),
            _ => None,
        };
        if let Some(handles) = selection_entities {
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
        self.refresh_command_point_pick_context(i);
        let ctrl = self.keys.ctrl_down;
        let shift = self.keys.shift_down;
        self.prepare_hatch_boundaries(i, &input);
        let picked_handle = if let StepInput::EntityPick(h, _) = &input {
            Some(*h)
        } else {
            None
        };
        // HATCHEDIT starts over on the hatch picked, with its own values.
        if let Some(handle) = picked_handle.filter(|handle| {
            !handle.is_null()
                && self.tabs[i]
                    .active_cmd
                    .as_ref()
                    .is_some_and(|c| c.name() == "HATCHEDIT" && c.needs_entity_pick())
        }) {
            if let Some(cmd) = self.hatchedit_on(i, handle) {
                self.command_line.push_info(&crate::command::CadCommand::prompt(&cmd));
                self.tabs[i].active_cmd = Some(Box::new(cmd));
            } else {
                self.command_line
                    .push_error(crate::t!("HATCHEDIT: not a hatch entity.").as_ref());
                self.tabs[i].active_cmd = None;
            }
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
            // Enter at a step that offers it as an answer ("Done", "Exit")
            // finishes the command; only Esc and a bare Enter cancel it.
            let finishes = matches!(&input, StepInput::Enter)
                && cmd.options().iter().any(|option| option.keyword.is_empty());
            let res = match input {
                StepInput::Point(p) => Some(cmd.on_point(p)),
                StepInput::Text(s) => {
                    let s = crate::i18n::source_option(&cmd.prompt(), &s).unwrap_or(s);
                    let s = normalize_global_option_keyword(cmd.as_ref(), &s).unwrap_or(s);
                    cmd.on_text_input(&s)
                }
                StepInput::EntityPick(h, p) => Some(refusal.unwrap_or_else(|| cmd.on_entity_pick(h, p))),
                StepInput::StructurePick(h, p) => Some(cmd.object_point_pick_mut().map_or(crate::command::CmdResult::Cancel, |c| c.on_structure_pick(h, p))),
                StepInput::SelectionComplete(hs) => Some(cmd.selection_gathering_mut().map_or(CmdResult::Cancel, |cap| cap.on_selection_complete(hs))),
                StepInput::Tangent(o, p) => Some(crate::command::tangent_point(&mut **cmd, o, p)),
                StepInput::EditorClosed(c) => Some(cmd.on_editor_closed(c)),
                StepInput::Enter => Some(match displacement_target {
                    Some(target) => cmd.on_point(target),
                    None => cmd.on_enter(),
                }),
                StepInput::Escape => Some(cmd.on_escape()),
            };
            let res = match res {
                Some(CmdResult::Cancel) if finishes => Some(CmdResult::Done),
                other => other,
            };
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

    /// Process queued tokens buffered after a PAUSE (or `\`) until the queue is
    /// empty or another PAUSE / cancellation is encountered.
    pub(in crate::app) fn drain_pending_pause_tokens(&mut self, tab_idx: usize) -> Task<Message> {
        let Some(mut tokens) = self.tabs[tab_idx].pending_pause_tokens.take() else {
            return Task::none();
        };
        let mut tasks = Vec::new();
        while !tokens.is_empty() {
            if self.tabs[tab_idx].active_cmd.is_none() {
                break;
            }
            // A command that waits for a read takes the rest when it ends.
            if self.tabs[tab_idx]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.import_read().is_some_and(|c| c.waits_for_read()))
            {
                self.tabs[tab_idx].pending_pause_tokens = Some(tokens);
                break;
            }
            let token = tokens.remove(0);
            let trimmed = token.trim();
            if trimmed.eq_ignore_ascii_case("PAUSE") || trimmed == "\\" {
                self.tabs[tab_idx].pending_pause_tokens = Some(tokens);
                break;
            }
            if trimmed.is_empty()
                || trimmed.eq_ignore_ascii_case("ENTER")
                || trimmed.eq_ignore_ascii_case("RETURN")
                || trimmed == "\n"
            {
                tasks.push(self.feed_command(StepInput::Enter));
            } else if trimmed.eq_ignore_ascii_case("ESC")
                || trimmed.eq_ignore_ascii_case("ESCAPE")
                || trimmed.eq_ignore_ascii_case("CANCEL")
            {
                self.tabs[tab_idx].pending_pause_tokens = None;
                tasks.push(self.feed_command(StepInput::Escape));
                break;
            } else {
                tasks.push(self.feed_active_cmd(&token));
            }
        }
        Task::batch(tasks)
    }

    /// Run one whole command-line string. A single word or an inline-argument
    /// command (`PDMODE 3`, `LAYER Walls`, `UCS Z 90` pasted as one line)
    /// dispatches as-is; for a multi-token line whose first word starts an
    /// interactive tool (`LINE 0,0 10,10`) the first word starts the tool and the
    /// remaining tokens are fed as points / option keywords, then the command is
    /// terminated as if Enter were pressed. Shared by the GUI command line and
    /// the headless automation feeder so both behave identically.
    pub(in crate::app) fn run_command_line(&mut self, cmd: &str) -> Task<Message> {
        self.run_command_line_impl(cmd, true, true, false)
    }

    /// `run_command_line` for a caller that sends one command per call. A word
    /// the command never asked for is leftover input of *this* line, reported
    /// in `command_line.unconsumed`, rather than the next command: a caller
    /// sending `BEDIT CONSTTEST` means one command, and running `CONSTTEST` as
    /// its own command answers with a failure the caller never asked for.
    pub(in crate::app) fn run_one_command_line(&mut self, cmd: &str) -> Task<Message> {
        self.run_command_line_impl(cmd, true, false, false)
    }

    /// `run_command_line`, with the trailing Enter left off when `finish` is
    /// false: the line is one instalment and the tool stays at its next prompt
    /// for the following one. Only a plugin streaming a command feeds it that
    /// way; the command line and the automation feeder always finish.
    pub(in crate::app) fn run_command_line_streaming(
        &mut self,
        cmd: &str,
        finish: bool,
    ) -> Task<Message> {
        self.run_command_line_impl(cmd, finish, true, false)
    }

    /// Whether a script may run this command line: the one denylist every
    /// script route (plugin `run_command`, `execute_command`, plugin scripts)
    /// checks. The alias is resolved first, as the dispatcher does, so a
    /// user alias (`Q` for `QUIT`) cannot walk past it, and so are the lines
    /// of a command the user made.
    pub(in crate::app) fn check_script_command_allowed(&self, line: &str) -> Result<(), String> {
        self.check_script_line_allowed(line, &mut Vec::new())
    }

    /// `within`: the user's commands whose lines are being checked.
    fn check_script_line_allowed(
        &self,
        line: &str,
        within: &mut Vec<String>,
    ) -> Result<(), String> {
        fn normalize_script_verb(token: &str) -> String {
            let stripped = token.trim_start_matches(['\'', '_', '.']);
            let base = stripped.split(':').next().unwrap_or(stripped);
            base.to_ascii_uppercase()
        }

        fn check_denied_script_verb(verb: &str) -> Result<(), String> {
            const DENIED: &[&str] = &[
                "QUIT",
                "EXIT",
                "CLOSE",
                "CLOSEALL",
                "NEW",
                "QNEW",
                "OPEN",
                "OPEN_RECENT",
                "SAVE",
                "QSAVE",
                "SAVEAS",
                "SAVEALL",
                "RECOVER",
                "RECOVERALL",
                "DWGCONVERT",
                "-DWGCONVERT",
                "SCRIPT",
                "SCR",
                "RUNSCRIPT",
                "SCRIPTCOMMANDS",
            ];
            if DENIED.contains(&verb) || verb.starts_with("PY_") {
                Err(format!("the command {verb} cannot be run from a script"))
            } else {
                Ok(())
            }
        }

        let Some(raw_token) = line.split_whitespace().next() else {
            return Ok(());
        };
        let raw_verb = normalize_script_verb(raw_token);
        check_denied_script_verb(&raw_verb)?;
        if let Some(cmd) = self.typed_internal_step(line) {
            return Err(crate::tf!("Unknown command: {cmd}").to_string());
        }

        let stripped = raw_token.trim_start_matches(['\'', '_', '.']);
        let base = stripped.split(':').next().unwrap_or(stripped);
        let resolved = self
            .resolve_alias(base)
            .or_else(|| self.resolve_alias(stripped));
        let resolved_verb = resolved
            .as_deref()
            .and_then(|res| res.split_whitespace().next())
            .map(normalize_script_verb);
        if let Some(ref verb) = resolved_verb {
            check_denied_script_verb(verb)?;
        }

        let is_setvar = raw_verb.trim_start_matches('-') == "SETVAR"
            || resolved_verb
                .as_deref()
                .is_some_and(|v| v.trim_start_matches('-') == "SETVAR");
        if is_setvar {
            let second = resolved
                .as_deref()
                .and_then(|res| res.split_whitespace().nth(1))
                .or_else(|| line.split_whitespace().nth(1));
            if second.is_some_and(|arg| {
                arg.trim_start_matches(['\'', '_', '.'])
                    .eq_ignore_ascii_case("SCRIPTCOMMANDS")
            }) {
                return Err(
                    "the command SETVAR SCRIPTCOMMANDS cannot be run from a script".to_owned(),
                );
            }
        }
        if !within.contains(&raw_verb) {
            if let Some(rows) = self.user_command_rows(&raw_verb) {
                within.push(raw_verb);
                for row in rows {
                    // Any word of a row may start the next command.
                    let mut rest = row.as_str();
                    while !rest.is_empty() {
                        self.check_script_line_allowed(rest, within)?;
                        rest = rest
                            .split_once(char::is_whitespace)
                            .map_or("", |(_, rest)| rest.trim_start());
                    }
                }
            }
        }
        Ok(())
    }

    pub(in crate::app) fn run_script_command_line(
        &mut self,
        cmd: &str,
        finish: bool,
        chain: bool,
    ) -> Task<Message> {
        self.script_command_rejected = None;
        self.run_command_line_impl(cmd, finish, chain, true)
    }

    /// `INSERT B1 40,20 …` as `-INSERT B1 40,20 …`; `BLOCK` and `TABLE 3 4 …`
    /// the same. `TABLE INSERTROW 2` stays: it edits the selected table.
    /// `BCLOSE S` / `BCLOSE D` answer the save question on the line.
    fn command_line_form(&self, line: &str) -> Option<String> {
        let (typed, rest) = line.trim_start().split_once(char::is_whitespace)?;
        let first = rest.split_whitespace().next()?;
        let verb = self
            .resolve_alias(typed)
            .unwrap_or_else(|| typed.to_string())
            .to_ascii_uppercase();
        let dashed = match verb.trim_start_matches(['_', '.']) {
            // The default LA opens LAYERS. With options, LA NEW Walls
            // must reach LAYER as one line before NEW can start a drawing.
            "LAYERS" if typed.eq_ignore_ascii_case("LA") => "LAYER",
            "INSERT" => "-INSERT",
            "BLOCK" | "BMAKE" => "-BLOCK",
            "TABLE" if first.parse::<u32>().is_ok() => "-TABLE",
            "BCLOSE" if self.tabs[self.active_tab].active_block_edit.is_some() => {
                let word = first.trim_start_matches('_').to_ascii_uppercase();
                let close = match word.as_str() {
                    "" => return None,
                    word if "SAVE".starts_with(word) => "BEDIT_SAVE",
                    word if "DISCARD".starts_with(word) => "BEDIT_DISCARD",
                    _ => return None,
                };
                let rest = rest.trim_start()[first.len()..].trim_start();
                return Some(format!("{close} {rest}").trim_end().to_string());
            }
            _ => return None,
        };
        Some(format!("{dashed} {rest}"))
    }

    /// `chain`: words a command that took none leaves behind start the next
    /// command, as a script line (`REGEN CIRCLE 0,0 5`) expects. Off, they stay
    /// unconsumed.
    pub(in crate::app) fn run_command_line_impl(
        &mut self,
        cmd: &str,
        finish: bool,
        chain: bool,
        script_restricted: bool,
    ) -> Task<Message> {
        // A word alone is a command typed or clicked, unless a script sent it.
        let fed = u32::from(!finish || script_restricted || quoted_words(cmd).len() > 1);
        self.fed_lines += fed;
        let task = self.recorded(
            |_| Some(cmd.trim().to_string()),
            |app| app.run_command_line_words(cmd, finish, chain, script_restricted),
        );
        self.fed_lines -= fed;
        task
    }

    fn run_command_line_words(
        &mut self,
        cmd: &str,
        finish: bool,
        chain: bool,
        script_restricted: bool,
    ) -> Task<Message> {
        // A script or a user command row starts a command as typed; the
        // command line uppercases the verb on Enter, so do the same here.
        // An answer to a running command keeps its case.
        let upper;
        let starts = self.tabs[self.active_tab].active_cmd.is_none() && self.text_inline.is_none();
        let cmd = match upper_verb(cmd).filter(|_| starts) {
            Some(line) => {
                upper = line;
                upper.as_str()
            }
            None => cmd,
        };
        if script_restricted {
            if !self.prefs.script_commands {
                let err = "running commands from a script is turned off (SCRIPTCOMMANDS = 0); turn it on at the command line with SCRIPTCOMMANDS 1".to_owned();
                self.script_command_rejected = Some(err.clone());
                self.command_line.push_error(&err);
                return Task::none();
            }
            if let Err(err) = self.check_script_command_allowed(cmd) {
                self.script_command_rejected = Some(err.clone());
                self.command_line.push_error(&err);
                return Task::none();
            }
        }
        let trimmed = cmd.trim_start();
        if trimmed
            .split_whitespace()
            .next()
            .is_some_and(|verb| verb.eq_ignore_ascii_case("TABLEDIT"))
        {
            return self.run_command_line_impl(
                &format!("-TABLEDIT{}", &trimmed[8..]),
                finish,
                chain,
                script_restricted,
            );
        }
        // The bare verb opens a palette or window, which takes no words: with
        // values on the line the command line form answers them.
        if starts {
            if let Some(line) = self.command_line_form(cmd) {
                return self.run_command_line_impl(&line, finish, chain, script_restricted);
            }
        }
        // Words after -WBLOCK answer its prompts, the file name first: no file
        // dialog opens.
        if let Some((verb, words)) = trimmed.split_once(char::is_whitespace) {
            if starts
                && matches!(verb.to_ascii_uppercase().as_str(), "-WBLOCK" | "-WB")
                && !words.trim().is_empty()
            {
                // A script was let through above, and may not name a step.
                return self.run_command_line_impl(
                    &format!("_-WBLOCKFILE {words}"),
                    finish,
                    chain,
                    false,
                );
            }
        }
        // A plugin command runs beside the window: nothing new until it ends.
        if self.plugin_run_refuses(cmd) {
            return Task::none();
        }
        let i = self.active_tab;
        self.command_line.unconsumed.clear();
        let tokens = quoted_words(cmd);
        if tokens.len() <= 1 {
            return self.dispatch_command(cmd);
        }
        // Plugin commands parse their own inline arguments from the whole line
        // (e.g. `HC_PIPE 2B 2C 1.25 0.013`), so offer the full command to plugin
        // dispatch first. A built-in interactive tool matches only its bare name
        // (`LINE`), so the full line is not a plugin command and falls through to
        // the first-word + fed-tokens path below. (#162)
        // The window draws once before a plugin command starts (#3650).
        let frame_drawn = self.plugins.plugin_frame_drawn;
        if !self.plugin_ui.suppress_plugin_dispatch {
            if let Some(task) =
                self.defer_plugin_line(cmd, || crate::app::plugin_frame::Resume::Line {
                    line: cmd.to_string(),
                    finish,
                    chain,
                    script_restricted,
                })
            {
                return task;
            }
            if let Some(task) = self.begin_plugin_run(i, cmd, frame_drawn) {
                self.tabs[i].remember_command(cmd);
                self.command_line.record_recent(cmd);
                return task;
            }
        }
        if !self.plugin_ui.suppress_plugin_dispatch && crate::plugin::try_dispatch(self, i, cmd) {
            self.tabs[i].remember_command(cmd);
            self.command_line.record_recent(cmd);
            // The plugin read the whole line, so its words were that command's
            // arguments. A prompt the command opened is waiting for the user:
            // feeding it those words and the line's Enter would answer or
            // cancel it before it is shown.
            let plugin_prompt_open = self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.name() == "PLUGIN");
            if cmd.trim().starts_with('(') || plugin_prompt_open {
                return self.finish_dispatch(cmd);
            }
            let toks: Vec<String> = tokens.iter().map(|s| s.to_string()).collect();
            return self.finish_active_command(&toks, finish);
        }
        // A line no plugin took goes the built-in way as it came.
        self.plugins.plugin_frame_drawn = frame_drawn;
        // Bare XREF opens the External References palette, so probing the
        // verb alone would open it (and refresh every entry) before the
        // argument form `XREF Reload A` runs.
        if tokens[0].eq_ignore_ascii_case("BACKGROUND")
            || tokens[0].eq_ignore_ascii_case("COLORSCHEME")
            || tokens[0].eq_ignore_ascii_case("XREF")
            // Probing LAYER first would print every layer before each option.
            || tokens[0].trim_start_matches(['_', '.']).eq_ignore_ascii_case("LAYER")
            // `VIEW WINDOW <name> <x1,y1> <x2,y2>` takes its arguments in one line.
            || tokens[0].eq_ignore_ascii_case("VIEW")
            // `UNDO 3` is three steps; the bare verb already takes one back.
            // So does `UNDO Mark`: the word is an option, not the next command.
            || (tokens[0].eq_ignore_ascii_case("UNDO")
                && (tokens[1].parse::<usize>().is_ok()
                    || crate::app::commands::is_undo_option(tokens[1])))
            // A path after OPEN / SAVEAS may hold spaces; it is one answer.
            || tokens[0].eq_ignore_ascii_case("OPEN")
            || tokens[0].eq_ignore_ascii_case("SAVEAS")
            // A calculator expression may hold spaces; it is one answer.
            || tokens[0].eq_ignore_ascii_case("CAL")
            || tokens[0].eq_ignore_ascii_case("QUICKCALC")
            || tokens[0].eq_ignore_ascii_case("QC")
            // Bare TABLE opens the Insert Table window; `TABLE INSERTROW 2`
            // edits the selected table.
            || tokens[0].eq_ignore_ascii_case("TABLE")
            // Attribute editing takes a handle and tag/value on one line
            // (`-ATTEDIT 20A TITLE new`); probing the verb alone would start
            // the reference pick instead.
            || tokens[0].eq_ignore_ascii_case("-ATTEDIT")
            || tokens[0].eq_ignore_ascii_case("ATTEDIT")
            // LAYERFILTER takes its whole argument list on one line, and
            // FILTER the name of a saved filter.
            || tokens[0].eq_ignore_ascii_case("FILTER")
            // QSELECT takes its property, operator and value on one line; a
            // bare QSELECT still opens the dialog.
            || tokens[0].eq_ignore_ascii_case("QSELECT")
            // DRAPEIMAGE takes where the image lies and its file on one line.
            || tokens[0].eq_ignore_ascii_case("DRAPEIMAGE")
            // XPLODE takes its property overrides on one line.
            || tokens[0].eq_ignore_ascii_case("XPLODE")
            // -SETBYLAYER takes its keyword list on one line.
            || tokens[0].eq_ignore_ascii_case("-SETBYLAYER")
            // BLOCKREPLACE's picked pair arrives as one private apply line.
            || tokens[0].eq_ignore_ascii_case("_BLOCKREPLACE_APPLY")
            // Bare LINETYPE opens the Linetype Manager, so probing the verb
            // alone would open it before `LINETYPE SET X` runs.
            || tokens[0].eq_ignore_ascii_case("LINETYPE")
            || tokens[0].eq_ignore_ascii_case("LT")
            // Bare IMPORT opens its window or asks for the file; `IMPORT /YUP
            // pole.stp` names it.
            || tokens[0].eq_ignore_ascii_case("IMPORT")
            // -LINETYPE takes its option and quoted names on one line.
            || tokens[0].eq_ignore_ascii_case("-LINETYPE")
            // -DIMSTYLE takes its finished answers as a list, and the write
            // form of VARIABLES, `-DIMSTYLE VARIABLES ISO-25 DIMTXT 3.0`, on
            // one line. Anything else typed after it answers its prompts.
            || (tokens[0].eq_ignore_ascii_case("-DIMSTYLE")
                && (tokens.get(1).is_some_and(|word| word.starts_with('['))
                    || dimstyle_write_form(&tokens[1..])))
            || tokens[0].eq_ignore_ascii_case("LAYERFILTER")
            || tokens[0].eq_ignore_ascii_case("-LAYERFILTER")
            || tokens[0].eq_ignore_ascii_case("LAYERGROUP")
            || tokens[0].eq_ignore_ascii_case("TOOLBAR")
            || tokens[0].eq_ignore_ascii_case("-TOOLBAR")
            || tokens[0].eq_ignore_ascii_case("WSCURRENT")
            || tokens[0].eq_ignore_ascii_case("WSSAVE")
            // `OBJECTSCALE ADD|DELETE <scale>` names its scale on the same
            // line; a bare OBJECTSCALE asks for objects first.
            || tokens[0].eq_ignore_ascii_case("OBJECTSCALE")
            // IMAGEBIND takes ALL and the answer about the size on one line.
            || tokens[0].trim_start_matches(['_', '.']).eq_ignore_ascii_case("IMAGEBIND")
            // DIMUPDATE takes its KEEP / CLEAR answer on the same line.
            || tokens[0].eq_ignore_ascii_case("DIMUPDATE")
            // TEXTMASK takes OFFSET <n> / OFF on the same line.
            || tokens[0].eq_ignore_ascii_case("TEXTMASK")
            || tokens[0].eq_ignore_ascii_case("-TEXTMASK")
            // TCIRCLE takes its shape, factor and sizing on the same line.
            || tokens[0].eq_ignore_ascii_case("TCIRCLE")
            // PUBLISH <path> [sheets…] must not open the batch dialog first.
            || tokens[0].eq_ignore_ascii_case("PUBLISH")
            || tokens[0].eq_ignore_ascii_case("-PUBLISH")
            // VPORTS SAVE/RESTORE take their name on the same line.
            || tokens[0].eq_ignore_ascii_case("VPORTS")
            || tokens[0].eq_ignore_ascii_case("-VPORTS")
            // SETVAR <name> [value] sets or queries a variable on one line; bare
            // SETVAR still opens the two-step prompt. What follows a value that
            // ends for certain is the next command, see `inline` below.
            || (tokens[0].eq_ignore_ascii_case("SETVAR") && setvar_words(&tokens).is_none())
            // GROUP editing (`GROUP RENAME/ADD/REMOVE ...`) takes its names
            // and handles on one line; a bare `GROUP <name>` still creates a
            // group through the interactive command.
            || (tokens[0].eq_ignore_ascii_case("GROUP")
                && tokens.get(1).is_some_and(|sub| {
                    matches!(
                        sub.to_ascii_uppercase().as_str(),
                        "LIST" | "?" | "RENAME" | "NAME" | "ADD" | "REMOVE"
                    )
                }))
            // -PAGESETUP takes SAVE/APPLY/RENAME and names on one line.
            || tokens[0].eq_ignore_ascii_case("-PAGESETUP")
            // XBIND takes its reference, symbol type and names on one line.
            || tokens[0].eq_ignore_ascii_case("XBIND")
            || tokens[0].eq_ignore_ascii_case("-XBIND")
            // -LAYERSTATE takes SAVE/RESTORE/EXPORT and names on one line.
            || tokens[0].eq_ignore_ascii_case("-LAYERSTATE")
            // LAYERSTATE SAVE … must not probe the manager dialog first.
            || tokens[0].eq_ignore_ascii_case("LAYERSTATE")
            || tokens[0].eq_ignore_ascii_case("LAS")
            || tokens[0].eq_ignore_ascii_case("LMAN")
            // VIEWTEMPLATE takes its step and names on one line; a bare one
            // opens the window.
            || tokens[0].eq_ignore_ascii_case("VIEWTEMPLATE")
            // LAYTRANS takes its standards file and FROM=TO pairs on one line.
            || tokens[0].eq_ignore_ascii_case("LAYTRANS")
            || tokens[0].eq_ignore_ascii_case("-LAYTRANS")
            // LAYOFF MODE INSTANT/BATCH changes how the next picks work.
            // Dispatch this form as a whole so its new pick prompt stays open.
            || (tokens[0].eq_ignore_ascii_case("LAYOFF")
                && tokens.get(1).is_some_and(|sub| {
                    matches!(sub.to_ascii_uppercase().as_str(), "MODE" | "SETTINGS" | "INSTANT" | "BATCH")
                }))
            // ATTSYNC <block> names its block on the line; a bare ATTSYNC
            // still asks its [?/Name/Select] question.
            || (tokens[0].eq_ignore_ascii_case("ATTSYNC") && tokens.len() > 1)
            // CELTYPE names its linetype on the same line.
            || (tokens[0].eq_ignore_ascii_case("CELTYPE") && tokens.len() > 1)
            // COUNT C counts the preselection; probing the verb alone would
            // install the area-asking command and swallow the answer.
            || tokens[0].eq_ignore_ascii_case("COUNT")
            // CREATECOMPOSITESURFACE takes its options and quoted names on one
            // line; a bare one opens the palette.
            || tokens[0].eq_ignore_ascii_case("CREATECOMPOSITESURFACE")
            // EXTENDGRADE the same.
            || tokens[0].eq_ignore_ascii_case("EXTENDGRADE")
            // ALIGNMENTREPORT the same.
            || tokens[0].eq_ignore_ascii_case("ALIGNMENTREPORT")
            // SURFACEELEVATIONS the same.
            || tokens[0].eq_ignore_ascii_case("SURFACEELEVATIONS")
            // SHRINKWRAP the same.
            || tokens[0].eq_ignore_ascii_case("SHRINKWRAP")
            // SURFACEOFFSET the same.
            || tokens[0].eq_ignore_ascii_case("SURFACEOFFSET")
            // CUTFILLMAP the same.
            || tokens[0].eq_ignore_ascii_case("CUTFILLMAP")
            // CHANGEELEVATION the same.
            || tokens[0].eq_ignore_ascii_case("CHANGEELEVATION")
            // SECTIONVOLUMES the same.
            || tokens[0].eq_ignore_ascii_case("SECTIONVOLUMES")
            // SECTIONSHEETS the same.
            || tokens[0].eq_ignore_ascii_case("SECTIONSHEETS")
            // POINTCLOUDCLASSIFY the same.
            || tokens[0].eq_ignore_ascii_case("POINTCLOUDCLASSIFY")
            || tokens[0].eq_ignore_ascii_case("STOCKPILEVOLUME")
            // With or without the `_` a script writes before it.
            || tokens[0].trim_start_matches(['_', '.']).eq_ignore_ascii_case("POINTCLOUDHIDE")
            || tokens[0].trim_start_matches(['_', '.']).eq_ignore_ascii_case("POINTCLOUDALIGN")
            || tokens[0].trim_start_matches(['_', '.']).eq_ignore_ascii_case("POINTCLOUDCOMPARE")
            || tokens[0].trim_start_matches(['_', '.']).eq_ignore_ascii_case("POINTCLOUDWEED")
            // `SLICE [X|Y|Z] <value> [TOP|BOTTOM]` cuts at a world plane in
            // one line; probing the verb alone would start the interactive
            // SLICE and take X as an unknown option.
            || ((tokens[0].eq_ignore_ascii_case("SLICE") || tokens[0].eq_ignore_ascii_case("SL"))
                && slice_line_form(&tokens[1..]))
            // `3DROTATE [X|Y|Z] <angle>` turns the selected solid in one
            // line; the interactive command would take X as its base point.
            || ((tokens[0].eq_ignore_ascii_case("3DROTATE")
                || tokens[0].eq_ignore_ascii_case("ROTATE3D"))
                && rotate3d_line_form(&tokens[1..]))
            // 3DALIGN takes all its points on one line; the bare verb only
            // prints how to use it.
            || tokens[0].eq_ignore_ascii_case("3DALIGN")
            || tokens[0].eq_ignore_ascii_case("ALIGN3D")
        {
            return self.dispatch_command(cmd);
        }
        // `ORTHO ON`, `SNAP 5`: the verb alone would switch the aid over. The
        // rest of the line goes on to the next command.
        // `SETVAR LTSCALE 2` the same, with the name before the value.
        let inline = match setvar_words(&tokens) {
            Some(value) => Some((format!("SETVAR {} {value}", tokens[1]), 3)),
            None => drafting_aid_with_value(&tokens)
                .then(|| (format!("{} {}", tokens[0], tokens[1]), 2)),
        };
        if let Some((line, taken)) = inline {
            let set = self.dispatch_command(&line);
            if tokens.len() == taken {
                return set;
            }
            if !chain {
                self.command_line.unconsumed =
                    tokens[taken..].iter().map(|s| s.to_string()).collect();
                return set;
            }
            let rest = tokens[taken..].join(" ");
            return Task::batch([
                set,
                self.run_command_line_impl(&rest, finish, chain, script_restricted),
            ]);
        }
        // Close an earlier step first so only what the probe opens is dropped below.
        self.finish_pending_history(i);
        let pending_before = self.pending.pending_setvar.clone();
        let Some(start_task) =
            self.try_dispatch_command(tokens[0], crate::app::commands::CommandSource::Program)
        else {
            // The first word is no command; the whole line may still be one.
            return self.dispatch_command(cmd);
        };
        self.clear_idle_tool_highlight();
        if self.tabs[i].active_cmd.is_none() {
            // A variable the bare word asked a value for: the next word is
            // that answer, as Enter would send it; the rest goes on.
            if self.pending.pending_setvar.is_some() && self.pending.pending_setvar != pending_before {
                self.drop_unchanged_pending_history(i);
                let name = self.pending.pending_setvar.take().unwrap_or_default();
                if script_restricted && name.eq_ignore_ascii_case("SCRIPTCOMMANDS") {
                    let err =
                        "the command SETVAR SCRIPTCOMMANDS cannot be run from a script".to_owned();
                    self.script_command_rejected = Some(err.clone());
                    self.command_line.push_error(&err);
                    return start_task;
                }
                self.command_line.restate_last_command(tokens[0]);
                self.command_line.answer_last_prompt(tokens[1]);
                let answer = self.dispatch_command(&format!("SETVAR {name} {}", tokens[1]));
                if tokens.len() == 2 {
                    return Task::batch([start_task, answer]);
                }
                if !chain {
                    self.command_line.unconsumed =
                        tokens[2..].iter().map(|s| s.to_string()).collect();
                    return Task::batch([start_task, answer]);
                }
                let rest = tokens[2..].join(" ");
                return Task::batch([
                    start_task,
                    answer,
                    self.run_command_line_impl(&rest, finish, chain, script_restricted),
                ]);
            }
            // Not an interactive tool — an inline-argument command (`PDMODE 3`).
            // The bare word only probed it: a step it kept without changing
            // anything is not an undo step of its own.
            self.drop_unchanged_pending_history(i);
            if let Some(task) =
                self.try_dispatch_command(cmd, crate::app::commands::CommandSource::Program)
            {
                self.clear_idle_tool_highlight();
                return task;
            }
            // The command takes no words after it and has run: the rest of
            // the line goes on to the next command, as Enter would send it.
            if !chain {
                self.command_line.unconsumed = tokens[1..].iter().map(|s| s.to_string()).collect();
                return start_task;
            }
            let rest = tokens[1..].join(" ");
            return Task::batch([
                start_task,
                self.run_command_line_impl(&rest, finish, chain, script_restricted),
            ]);
        }
        let toks: Vec<String> = tokens.iter().map(|s| s.to_string()).collect();
        let finish_task = self.finish_active_command(&toks, finish);
        Task::batch([start_task, finish_task])
    }

    /// Feed `tokens[1..]` to the active interactive command as points / option
    /// keywords, then terminate it as if Enter were pressed. No-op when no
    /// command is active.
    ///
    /// Two things happen when the tokens run out mid-way, both needed so a
    /// headless caller can tell what actually happened:
    ///
    /// * If the in-place text editor took over (the `TEXT` content step — the
    ///   command itself has already ended by then, `active_cmd` is `None`), the
    ///   remaining tokens are that text: they are typed into the editor and
    ///   committed, the same messages the control surface's `text_input` /
    ///   `text_commit` actions dispatch. Without this the tail of the line was
    ///   silently dropped and `TEXT 0,0 5 0 hi` created nothing at all.
    /// * Anything still left over was never claimed by any prompt; it is
    ///   recorded in [`CommandLine::unconsumed`] instead of vanishing.
    pub(in crate::app) fn finish_active_command(
        &mut self,
        tokens: &[String],
        finish: bool,
    ) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].active_cmd.is_none() {
            return Task::none();
        }
        self.point_input.last_point = None;
        // An editor that is *already* open belongs to someone else (an earlier
        // line that stopped at the content step). Only the editor this line
        // opens by feeding its own tokens may be handed the tail.
        let editor_was_open = self.text_inline.is_some();
        let mtext_was_open = self.mtext_editor.is_some();
        let mut tasks = Vec::new();
        // First token is the command verb itself; prompts start consuming after it.
        let mut consumed = 1;
        let mut paused = false;
        for (idx, tok) in tokens[1..].iter().enumerate() {
            if self.tabs[i].active_cmd.is_none() {
                break;
            }
            let trimmed = tok.trim();
            if trimmed.eq_ignore_ascii_case("PAUSE") || trimmed == "\\" {
                let mut remainder: Vec<String> = tokens[1 + idx + 1..].to_vec();
                // The line still ends with an Enter; it waits behind the pause
                // instead of being dropped with it.
                if finish {
                    remainder.push("ENTER".to_string());
                }
                self.tabs[i].pending_pause_tokens = Some(remainder);
                consumed = tokens.len();
                paused = true;
                break;
            }
            let before = self.typed_step_state(i);
            tasks.push(self.feed_active_cmd(unquote(tok)));
            consumed += 1;
            // A refused value stops the line: the next word is no answer to
            // this prompt, and Enter would take its default instead. A point
            // more than the command asks for is no value and stops nothing.
            if finish
                && crate::app::helpers::parse_coord(unquote(tok)).is_none()
                && before.is_some_and(|before| self.typed_step_refused(i, before))
            {
                self.command_line.unconsumed = tokens[consumed..].to_vec();
                // Inside an option the first Escape only leaves the option.
                for _ in 0..4 {
                    if self.tabs[i].active_cmd.is_none() {
                        break;
                    }
                    tasks.push(self.feed_command(StepInput::Escape));
                }
                return Task::batch(tasks);
            }
            // A command that waits for a read takes the rest of the line
            // when the read ends, as after a PAUSE.
            if self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.import_read().is_some_and(|c| c.waits_for_read()))
            {
                let mut remainder: Vec<String> = tokens[1 + idx + 1..].to_vec();
                if finish {
                    remainder.push("ENTER".to_string());
                }
                self.tabs[i].pending_pause_tokens = Some(remainder);
                consumed = tokens.len();
                paused = true;
                break;
            }
        }
        if !editor_was_open && self.text_inline.is_some() && consumed < tokens.len() {
            // Fill the editor the same way `|v0| Message::TextInline(TextInlineMsg::Input(v0))` does, then
            // commit *synchronously* so the outcome is observable: dispatching
            // `TextInlineOk` as a task would hide whether the entity was really
            // created, and the tail token would be counted as consumed either
            // way — the caller would have no way to tell "text created" from
            // "text silently dropped".
            if let Some(editor) = self.text_inline.as_mut() {
                editor.value = tokens[consumed..].join(" ");
            }
            let committed = self.text_inline_commit();
            tasks.push(self.post_editor_closed(committed));
            if committed {
                consumed = tokens.len();
                // `TEXT` repeats by design: on a committed string it re-arms for
                // the next line (`open_next_line`), which re-opens the editor. A
                // batch line is a complete unit, and leaving that repeat armed
                // would make the *next* line get eaten as the next text position,
                // so end the command here, exactly as Esc does in the GUI.
                self.scripts.escape_keeps_rows = self.scripts.script_running;
                tasks.push(Task::done(Message::CommandLine(CommandLineMsg::Escape)));
            }
            // On a failed commit the tokens stay unconsumed (assigned below), so
            // the caller still sees the text it passed in.
        }
        // The same for a note typed after the points of MLEADER or MTEXT: it is
        // the text of the editor this line opened. A last empty word ends it.
        let note = tokens[consumed.min(tokens.len())..]
            .iter()
            .map(|word| unquote(word))
            .collect::<Vec<_>>()
            .join(" ");
        if !mtext_was_open && !note.trim().is_empty() {
            if let Some(editor) = self.mtext_editor.as_mut() {
                editor.content =
                    iced::widget::text_editor::Content::with_text(note.trim_end());
                let committed = self.mtext_commit();
                if self.mtext_editor.is_none() {
                    tasks.push(self.post_editor_closed(committed));
                    consumed = tokens.len();
                }
            }
        }
        if consumed < tokens.len() {
            self.command_line.unconsumed = tokens[consumed..].to_vec();
        }
        if !paused && finish {
            tasks.push(self.feed_command(StepInput::Enter));
            tasks.push(self.finish_line_attributes(i));
        }
        Task::batch(tasks)
    }

    /// A line that runs an insert to its end answers the block's attributes
    /// too: the ones it gives no value for keep their default. The attribute
    /// form that opened over the insert has nothing left to ask.
    fn finish_line_attributes(&mut self, i: usize) -> Task<Message> {
        let rows = |app: &Self| {
            app.attribute_dialogs
                .insert_attr_dialog
                .as_ref()
                .filter(|dialog| dialog.edit.is_none())
                .map(|dialog| dialog.rows.len())
        };
        let Some(count) = rows(self) else {
            return Task::none();
        };
        let mut tasks = Vec::new();
        for _ in 0..count {
            if self.tabs[i].active_cmd.is_none() {
                break;
            }
            tasks.push(self.feed_command(StepInput::Enter));
        }
        if self.tabs[i].active_cmd.is_none() && rows(self).is_some() {
            self.attribute_dialogs.insert_attr_dialog = None;
            self.close_active_modal();
        }
        Task::batch(tasks)
    }

    /// What a typed value is checked against by [`Self::typed_step_refused`]:
    /// the errors printed so far and what the step shows. `None` while objects
    /// are selected, where a word that finds nothing does not end the step.
    fn typed_step_state(&self, i: usize) -> Option<(u64, (String, Vec<String>))> {
        let command = self.tabs[i].active_cmd.as_deref()?;
        let selecting = command.needs_entity_pick()
            || command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering());
        (!selecting)
            .then(|| (self.command_line.error_revision, crate::command::step_signature(command)))
    }

    /// True when the value just typed was refused: an error was printed and
    /// the command still asks the same question.
    fn typed_step_refused(&self, i: usize, before: (u64, (String, Vec<String>))) -> bool {
        self.command_line.error_revision != before.0
            && self.typed_step_state(i).is_some_and(|now| now.1 == before.1)
    }

    /// Classify one typed token into a [`StepInput`] and route it through the
    /// shared [`Self::feed_command`]. An object-pick step takes a hex handle; a
    /// coordinate is parsed (and, like the GUI command line, interpreted in the
    /// active UCS); anything else is an option keyword / value. Used by both the
    /// GUI command line and headless automation.
    /// Standard selection keywords at a "Select objects:" prompt (#426):
    /// P / PREVIOUS re-selects the set the last command worked on, and
    /// L / LAST selects the most recently created object in the current
    /// space. Returns `Some` when the token was consumed as a keyword.
    /// Handled centrally so every gathering command gets them for free.
    pub(in crate::app) fn try_selection_keyword(&mut self, text: &str) -> Option<Task<Message>> {
        let i = self.active_tab;
        let gathering = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|c| c.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()));
        if !gathering {
            return None;
        }
        let kw = text.trim().trim_start_matches('_').to_ascii_uppercase();
        let key = self.tabs[i].active_cmd.as_ref().map(|command| {
            &**command as *const dyn crate::command::CadCommand as *const () as usize
        });
        let reprompt = |app: &mut Self| {
            if let Some(prompt) = app.tabs[app.active_tab]
                .active_cmd
                .as_ref()
                .map(|c| c.prompt())
            {
                app.command_line.push_info(&prompt);
            }
        };

        // The name Group asked for: its members join the set; an unknown
        // name asks again and Enter gives up on the group.
        if std::mem::take(&mut self.selection_ui.selection_group_pending) {
            let name = text.trim();
            if name.is_empty() {
                let found = 0;
                self.command_line
                    .push_info(crate::tf!("{found} found").as_ref());
                reprompt(self);
                return Some(Task::none());
            }
            let members: Option<Vec<Handle>> = self.tabs[i]
                .scene
                .session.groups()
                .find(|group| group.name.eq_ignore_ascii_case(name))
                .map(|group| {
                    group
                        .entities
                        .iter()
                        .copied()
                        .filter(|h| self.tabs[i].scene.session.document.get_entity(*h).is_some())
                        .collect()
                });
            let Some(add) = members else {
                self.command_line
                    .push_error(crate::t!("Invalid group name.").as_ref());
                self.command_line
                    .push_info(crate::t!("Enter group name:").as_ref());
                self.selection_ui.selection_group_pending = true;
                return Some(Task::none());
            };
            let remove = self.selection_ui.select_remove_mode;
            self.selection_ui.selection_group_named = true;
            self.point_input.last_pick = Some((add.clone(), remove));
            for handle in add {
                if remove {
                    self.tabs[i].scene.deselect_entity(handle);
                } else {
                    self.tabs[i].scene.select_entity(handle, false);
                }
            }
            self.refresh_properties();
            let handles: Vec<Handle> = self.tabs[i]
                .scene
                .selected_entities()
                .into_iter()
                .map(|(h, _)| h)
                .collect();
            return Some(self.feed_command(StepInput::SelectionComplete(handles)));
        }
        // The name Named asked for: the members of that selection set that
        // are in this space join the set (or leave it in Remove mode); an
        // unknown name asks again and Enter gives up on the set.
        if std::mem::take(&mut self.selection_ui.selection_named_set_pending) {
            let name = text.trim();
            if name.is_empty() {
                let found = 0;
                self.command_line
                    .push_info(crate::tf!("{found} found").as_ref());
                reprompt(self);
                return Some(Task::none());
            }
            let Some(recall) = self.tabs[i].scene.named_selection_recall(name) else {
                self.command_line
                    .push_error(crate::t!("Invalid selection set name.").as_ref());
                self.command_line
                    .push_info(crate::t!("Enter selection set name:").as_ref());
                self.selection_ui.selection_named_set_pending = true;
                return Some(Task::none());
            };
            self.report_named_selection_left_out(&recall);
            let add = recall.selectable;
            let remove = self.selection_ui.select_remove_mode;
            self.selection_ui.selection_group_named = true;
            self.point_input.last_pick = Some((add.clone(), remove));
            for handle in add {
                if remove {
                    self.tabs[i].scene.deselect_entity(handle);
                } else {
                    self.tabs[i].scene.select_entity(handle, false);
                }
            }
            self.refresh_properties();
            let handles: Vec<Handle> = self.tabs[i]
                .scene
                .selected_entities()
                .into_iter()
                .map(|(h, _)| h)
                .collect();
            return Some(self.feed_command(StepInput::SelectionComplete(handles)));
        }
        // What the step lists as an option of its own is that option: LAYMRG's
        // N is a layer Name, not a Named set.
        if self.step_names_own_option(i, text) {
            return None;
        }
        if let "G" | "GROUP" = kw.as_str() {
            self.selection_ui.selection_group_pending = true;
            self.command_line
                .push_info(crate::t!("Enter group name:").as_ref());
            return Some(Task::none());
        }
        if let "N" | "NAMED" = kw.as_str() {
            self.selection_ui.selection_named_set_pending = true;
            self.command_line
                .push_info(crate::t!("Enter selection set name:").as_ref());
            return Some(Task::none());
        }
        // SUbobject: picks take faces, edges and vertices of 3D objects
        // only; Object goes back to whole objects.
        if let "SU" | "SUBOBJECT" | "O" | "OBJECT" = kw.as_str() {
            self.selection_ui.selection_subobject = matches!(kw.as_str(), "SU" | "SUBOBJECT")
                .then_some(key)
                .flatten();
            reprompt(self);
            return Some(Task::none());
        }
        // A bare number is a direct distance: the point that far from the
        // last point toward the cursor, picked like a typed point.
        if !kw.contains(',') {
            if let (Ok(distance), Some(anchor)) = (
                kw.parse::<f64>(),
                self.point_input.last_point.or_else(|| self.last_entered_point(i)),
            ) {
                let toward = self.tabs[i].last_cursor_world - anchor;
                let toward = glam::DVec3::new(toward.x, toward.y, 0.0);
                if distance.is_finite() {
                    // With the cursor on the last point the distance has no
                    // direction: the pick is the last point itself.
                    let on_anchor = toward.length() <= 1e-6 * (1.0 + anchor.length());
                    let world = if on_anchor {
                        anchor
                    } else {
                        anchor + toward.normalize() * distance
                    };
                    let typed = self.tabs[i].ucs_xform().to_ucs(world);
                    return self.typed_object_pick(&format!("{},{},{}", typed.x, typed.y, typed.z));
                }
            }
        }

        // `?` lists the ways objects can be selected and asks again.
        if kw == "?" {
            self.command_line
                .push_error(crate::t!("*Invalid selection*").as_ref());
            self.command_line.push_info(
                crate::t!("Expects a point or Window/Last/Crossing/BOX/ALL/Fence/WPolygon/CPolygon/Group/Named/Add/Remove/Multiple/Previous/Undo/AUto/SIngle/SUbobject/Object")
                    .as_ref(),
            );
            if let Some(prompt) = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt()) {
                self.command_line.push_info(&prompt);
            }
            return Some(Task::none());
        }
        // BOX / AUto / Multiple: a pick takes the object under it and a pick
        // in empty space opens a box whose direction decides window or
        // crossing, which is how picks already behave.
        if let "BOX" | "AU" | "AUTO" | "M" | "MULTIPLE" = kw.as_str() {
            self.tabs[i]
                .scene
                .selection
                .borrow_mut()
                .gesture
                .box_crossing_locked = false;
            if let Some(prompt) = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt()) {
                self.command_line.push_info(&prompt);
            }
            return Some(Task::none());
        }
        // Undo takes back the selection steps of this prompt, newest first.
        if let "U" | "UNDO" = kw.as_str() {
            let key = self.tabs[i].active_cmd.as_ref().map(|command| {
                &**command as *const dyn crate::command::CadCommand as *const () as usize
            });
            let step = (Some(self.selection_ui.selection_undo.0) == key)
                .then(|| self.selection_ui.selection_undo.1.pop())
                .flatten();
            let Some((handles, removed)) = step else {
                self.command_line
                    .push_info(crate::t!("All selections have been undone.").as_ref());
                if let Some(prompt) = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt()) {
                    self.command_line.push_info(&prompt);
                }
                return Some(Task::none());
            };
            for handle in handles {
                if removed {
                    self.tabs[i].scene.select_entity(handle, false);
                } else {
                    self.tabs[i].scene.deselect_entity(handle);
                }
            }
            self.selection_ui.select_remove_mode = false;
            crate::modules::draw::select::set_remove_mode(false);
            self.refresh_properties();
            self.selection_ui.selection_undoing = true;
            let handles: Vec<Handle> = self.tabs[i]
                .scene
                .selected_entities()
                .into_iter()
                .map(|(h, _)| h)
                .collect();
            return Some(self.feed_command(StepInput::SelectionComplete(handles)));
        }

        // Modes that arm the next gesture rather than selecting anything now.
        // Dragging normally decides window-vs-crossing from the direction the
        // corner travels; asking for one by name has to override that, and hold
        // the override until the box is finished. (#596)
        if let "W" | "WINDOW" | "C" | "CROSSING" = kw.as_str() {
            let crossing = matches!(kw.as_str(), "C" | "CROSSING");
            {
                let mut selection = self.tabs[i].scene.selection.borrow_mut();
                selection.gesture.box_crossing = crossing;
                selection.gesture.box_crossing_locked = true;
            }
            let hint = if crossing {
                crate::t!("Crossing: specify first corner.")
            } else {
                crate::t!("Window: specify first corner.")
            };
            self.command_line.push_info(hint.as_ref());
            return Some(Task::none());
        }

        // Whether a pick adds to the set or takes away from it, for the rest of
        // this selection. Mirrors PICKADD, which the pick paths already read.
        // The step's prompt turns to "Remove objects:" and back (the
        // per-message prompt mirror shows it); no separate mode line.
        if let "R" | "REMOVE" | "A" | "ADD" = kw.as_str() {
            self.selection_ui.select_remove_mode = !matches!(kw.as_str(), "A" | "ADD");
            crate::modules::draw::select::set_remove_mode(self.selection_ui.select_remove_mode);
            return Some(Task::none());
        }

        let Some(add) = self.resolve_selection_keyword_handles(i, &kw) else {
            return None;
        };
        if add.is_empty() {
            self.command_line.push_info(
                crate::t!(match kw.as_str() {
                    "P" | "PREVIOUS" => "No previous selection set.",
                    "ALL" => "Nothing to select.",
                    _ => "No last object.",
                })
                .as_ref(),
            );
            return Some(Task::none());
        }
        // ALL and Previous report a count without groups; Last takes the
        // last object's whole group and counts it, as a pick does.
        self.selection_ui.selection_group_named = !matches!(kw.as_str(), "L" | "LAST");
        let remove = self.selection_ui.select_remove_mode;
        self.point_input.last_pick = Some((add.clone(), remove));
        for h in add {
            if remove {
                self.tabs[i].scene.deselect_entity(h);
            } else {
                self.tabs[i].scene.select_entity(h, false);
            }
        }
        self.refresh_properties();
        let handles: Vec<Handle> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        Some(self.feed_command(StepInput::SelectionComplete(handles)))
    }

    /// Resolve `ALL`, `L`/`LAST`, or `P`/`PREVIOUS` in tab `i`. Returns `None`
    /// for any other token.
    pub(in crate::app) fn resolve_selection_keyword_handles(
        &self,
        i: usize,
        kw: &str,
    ) -> Option<Vec<Handle>> {
        // The selectable objects of the current space: those drawn with wires,
        // and fills (hatches have no wire of their own). On a layout the wires
        // include the model seen through its viewports, which is not on the
        // sheet, so every object is checked for its owner.
        let space_objects = || -> Vec<Handle> {
            let scene = &self.tabs[i].scene;
            let space = scene.interaction_block_handle();
            let in_space = |h: &Handle| {
                scene.session.document.get_entity(*h).is_some_and(|e| {
                    let owner = e.common().owner_handle;
                    owner == space || owner.is_null()
                })
            };
            let mut seen = std::collections::HashSet::new();
            scene
                .entity_wires()
                .iter()
                .filter_map(|w| crate::scene::Scene::handle_from_wire_name(&w.name))
                .chain(scene.models.hatches.keys().copied())
                .filter(|h| seen.insert(*h) && in_space(h))
                .collect()
        };
        match kw.trim().trim_start_matches('_').to_ascii_uppercase().as_str() {
            // Every selectable object of the current space.
            "ALL" => Some(space_objects()),
            "P" | "PREVIOUS" => Some(
                self.tabs[i]
                    .prev_selection
                    .iter()
                    .copied()
                    .filter(|&h| self.tabs[i].scene.session.document.get_entity(h).is_some())
                    .collect(),
            ),
            // Highest handle among the selectable wires of the current space —
            // handles are handed out monotonically, so that is the most
            // recently created object.
            "L" | "LAST" => Some(
                space_objects()
                    .into_iter()
                    .max_by_key(|h| h.value())
                    .into_iter()
                    .collect(),
            ),
            _ => None,
        }
    }

    /// The prompt a box clicked in empty space shows while it waits for its
    /// opposite corner: the corner, or a Fence / WPolygon / CPolygon that
    /// starts from the clicked point.
    pub(in crate::app) fn push_box_corner_prompt(&mut self) {
        self.command_line
            .push_info(&crate::command::box_corner_prompt());
    }

    /// Whether a clicked box waits for its opposite corner where a Fence,
    /// WPolygon or CPolygon may still take its place: with no command
    /// running, or in the generic object gathering. A box opened by a typed
    /// corner offers none, and a command with a Fence of its own (TRIM) reads
    /// the word itself.
    pub(in crate::app) fn box_corner_prompt_pending(&self) -> bool {
        if self.point_input.typed_window_corner.is_some() {
            return false;
        }
        let tab = &self.tabs[self.active_tab];
        let open = {
            let selection = tab.scene.selection.borrow();
            let gesture = &selection.gesture;
            gesture.box_anchor.is_some()
                && gesture.box_anchor_world.is_some()
                && !gesture.poly_active
        };
        open && match tab.active_cmd.as_ref() {
            None => true,
            Some(command) => command.name() == "SELECT" && command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()),
        }
    }

    /// The prompt and the options of that box, for the command line to pin
    /// and to show as it does a command step's: the three paths as buttons,
    /// their shortcuts marked.
    pub(in crate::app) fn box_corner_step(
        &self,
    ) -> Option<(String, Vec<crate::command::CmdOption>)> {
        self.box_corner_prompt_pending().then(|| {
            (
                crate::command::box_corner_prompt(),
                crate::command::box_corner_options(),
            )
        })
    }

    /// Fence / WPolygon / CPolygon typed while a clicked box waits for its
    /// opposite corner: the box goes and the path starts at the clicked
    /// point, the next clicks adding its vertices and Enter applying it, as
    /// the reference does. With no command running the path is picked by a
    /// SELECT that ends with it, so the objects stay selected as a box would
    /// leave them. `None` when no clicked box is open or the token is none of
    /// the three; a box opened by a typed corner refuses them, as the
    /// reference does.
    pub(in crate::app) fn try_box_path_keyword(&mut self) -> Option<Task<Message>> {
        use crate::modules::draw::select::{SelectObjectsCommand, IMPLIED_PATH_DONE};
        let i = self.active_tab;
        let word = self
            .command_line
            .input
            .trim()
            .trim_start_matches('_')
            .to_ascii_uppercase();
        if !matches!(
            word.as_str(),
            "F" | "FENCE" | "WP" | "WPOLYGON" | "CP" | "CPOLYGON"
        ) || !self.box_corner_prompt_pending()
        {
            return None;
        }
        let anchor = self.tabs[i]
            .scene
            .selection
            .borrow()
            .gesture
            .box_anchor_world?;
        let implied = self.tabs[i].active_cmd.is_none();
        let mut command: Box<dyn crate::command::CadCommand> = match self.tabs[i].active_cmd.take()
        {
            Some(command) => command,
            None => Box::new(SelectObjectsCommand::routed("SELECT", IMPLIED_PATH_DONE)),
        };
        let started = command.on_text_input(&word).is_some() && !command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering());
        if !started {
            if !implied {
                self.tabs[i].active_cmd = Some(command);
            }
            return None;
        }
        let _ = command.on_point(anchor);
        self.tabs[i].active_cmd = Some(command);
        self.tabs[i]
            .scene
            .selection
            .borrow_mut()
            .gesture
            .clear_left();
        self.point_input.last_point = Some(anchor);
        self.command_line.input.clear();
        self.command_line.answer_last_prompt(&word);
        if let Some(prompt) = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt()) {
            self.command_line.push_info(&prompt);
        }
        Some(Task::none())
    }

    /// A typed coordinate in world space: relative to the last point when it
    /// starts with `@`, through the active UCS otherwise.
    fn typed_wcs(&self, i: usize, token: &str) -> Option<glam::DVec3> {
        let (coord, kind) = crate::app::helpers::parse_coord(token)?;
        let ucs = &self.tabs[i].active_ucs.clone().filter(|_| !kind.is_world());
        Some(
            match (kind.is_relative(), self.relative_input_base(i)) {
                (true, Some(base)) => {
                    base + match ucs {
                        Some(value) => crate::app::helpers::ucs_rotate_vec(coord, value),
                        None => coord,
                    }
                }
                _ => match ucs {
                    Some(value) => crate::app::helpers::ucs_to_wcs(coord, value),
                    None => coord,
                },
            },
        )
    }

    /// Window or Crossing was asked for by name at the running "Select
    /// objects" prompt and its first corner is still to come.
    pub(in crate::app) fn awaits_box_corner(&self, i: usize) -> bool {
        let gesture = &self.tabs[i].scene.selection.borrow().gesture;
        gesture.box_crossing_locked
            && gesture.box_anchor.is_none()
            && self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
                command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())
            })
    }

    /// A typed first corner draws its box out to the cursor, as a clicked
    /// one does; a click then finishes it through the same machinery.
    fn open_typed_window_box(&mut self, i: usize, corner: glam::DVec3) {
        let (vw, vh) = {
            let mut selection = self.tabs[i].scene.selection.borrow_mut();
            selection.gesture.box_anchor_world = Some(corner);
            selection.view.vp_size
        };
        self.reproject_box_anchor(i, vw, vh);
        let mut selection = self.tabs[i].scene.selection.borrow_mut();
        let Some(anchor) = selection.gesture.box_anchor else {
            return;
        };
        let current = selection.input.last_move_pos.unwrap_or(anchor);
        selection.gesture.box_current = Some(current);
        if !selection.gesture.box_crossing_locked {
            selection.gesture.box_crossing = crate::scene::selection_box_crossing(anchor, current);
        }
    }

    /// Drops the box a typed corner opened, if it is still that one.
    pub(in crate::app) fn close_typed_window_box(&mut self, i: usize, corner: glam::DVec3) {
        let mut selection = self.tabs[i].scene.selection.borrow_mut();
        if selection.gesture.box_anchor_world == Some(corner) {
            selection.gesture.box_anchor = None;
            selection.gesture.box_anchor_world = None;
            selection.gesture.box_current = None;
        }
    }

    /// A typed coordinate at an object prompt picks the object under it, as
    /// a click there would: while objects are gathered it adds the object
    /// found there (or, on empty space, starts a window whose opposite
    /// corner is the next typed coordinate), and at a single-object prompt
    /// that takes no points it is the pick itself. `None` when the token is
    /// no coordinate or the prompt reads it some other way. Shared by the
    /// command line and the token feeder so both read a typed point the same.
    /// SUbobject mode of the running gathering prompt.
    pub(in crate::app) fn subobject_mode(&self) -> bool {
        let i = self.active_tab;
        self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())
                && self.selection_ui.selection_subobject
                    == Some(
                        &**command as *const dyn crate::command::CadCommand as *const () as usize,
                    )
        })
    }

    /// A segment of polyline `handle` just picked as a sub-object (`None`:
    /// an object without sub-objects, so nothing): report it and hand the
    /// selection to the prompt.
    pub(in crate::app) fn feed_subobject_pick(&mut self, handle: Option<Handle>) -> Task<Message> {
        let i = self.active_tab;
        self.point_input.last_pick = Some((handle.into_iter().collect(), false));
        self.refresh_properties();
        let handles: Vec<Handle> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        self.feed_command(StepInput::SelectionComplete(handles))
    }

    /// Says that the object prompt has no use for a token, as the command
    /// line does, and leaves the prompt open.
    fn refuse_object_token(&mut self, i: usize) -> Task<Message> {
        if let Some(command) = self.tabs[i].active_cmd.as_deref() {
            let line = crate::command::point_rejection_line(command);
            self.command_line.push_rejection(&line);
        }
        Task::none()
    }

    /// Whether the active step lists `token` among its own options.
    fn step_names_option(&self, i: usize, token: &str) -> bool {
        let word = token.trim().trim_start_matches('_');
        self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            command.options().iter().any(|option| {
                !option.keyword.is_empty()
                    && (option.keyword.eq_ignore_ascii_case(word)
                        || option.label.eq_ignore_ascii_case(word))
            })
        })
    }

    /// Like [`Self::step_names_option`], without the selection words a
    /// "Select objects:" step lists as buttons (Window, ALL, Last, ...).
    fn step_names_own_option(&self, i: usize, token: &str) -> bool {
        const SELECTION: [(&str, &str); 11] = [
            ("Window", "W"),
            ("Crossing", "C"),
            ("Fence", "F"),
            ("WPolygon", "WP"),
            ("CPolygon", "CP"),
            ("Box", "BOX"),
            ("All", "ALL"),
            ("Add", "A"),
            ("Remove", "R"),
            ("Previous", "P"),
            ("Last", "L"),
        ];
        let word = token.trim().trim_start_matches('_');
        self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            command.options().iter().any(|option| {
                !option.keyword.is_empty()
                    && (option.keyword.eq_ignore_ascii_case(word)
                        || option.label.eq_ignore_ascii_case(word))
                    && !SELECTION.iter().any(|(label, keyword)| {
                        option.keyword == *keyword && option.label == crate::t!(label).as_ref()
                    })
            })
        })
    }

    /// Whether `text` is a coordinate at a prompt that takes an object, or
    /// gathers objects, and no point: it names the object there (or a corner
    /// of the selection window), and the step's text reader has no use for it.
    pub(in crate::app) fn coordinate_names_object(&self, i: usize, text: &str) -> bool {
        crate::app::helpers::parse_coord(text).is_some()
            && self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
                (command.needs_entity_pick()
                    || command
                        .selection_gathering()
                        .is_some_and(|cap| cap.is_selection_gathering()))
                    && command
                        .entity_pick_options()
                        .is_none_or(|c| c.typed_point_picks_entity() && !c.entity_pick_accepts_points())
            })
    }

    /// Add the picked object to the set a selection prompt gathers, or take it
    /// out in Remove mode.
    fn gather_picked_object(&mut self, i: usize, handle: Handle) -> Task<Message> {
        self.point_input.last_pick = Some((vec![handle], self.selection_ui.select_remove_mode));
        if self.selection_ui.select_remove_mode {
            self.tabs[i].scene.deselect_entity(handle);
        } else {
            self.tabs[i].scene.select_entity(handle, false);
        }
        self.refresh_properties();
        let handles: Vec<Handle> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        self.feed_command(StepInput::SelectionComplete(handles))
    }

    /// An object named by its handle: a pick at a prompt for one object, and
    /// one more object of the set at a prompt that gathers a selection.
    pub(in crate::app) fn feed_picked_object(&mut self, handle: Handle, point: glam::DVec3) -> Task<Message> {
        let i = self.active_tab;
        let gathers = self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            !command.needs_entity_pick()
                && command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())
        });
        if gathers {
            self.gather_picked_object(i, handle)
        } else {
            self.feed_command(StepInput::EntityPick(handle, point))
        }
    }

    pub(in crate::app) fn typed_object_pick(&mut self, token: &str) -> Option<Task<Message>> {
        let i = self.active_tab;
        let (gathering, picks_entity, key, keep) = self.tabs[i].active_cmd.as_ref().map(|command| {
            (
                command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()),
                command.needs_entity_pick()
                    && command.entity_pick_options().is_none_or(|c| c.typed_point_picks_entity()),
                &**command as *const dyn crate::command::CadCommand as *const () as usize,
                command.selection_options().and_then(|c| c.selection_entity_filter()),
            )
        })?;
        if let Some((pending, first)) = self.point_input.typed_window_corner.take() {
            // The box a typed corner opened may already be gone: a click
            // finished it, or Esc dropped it.
            let still_open = self.tabs[i]
                .scene
                .selection
                .borrow()
                .gesture
                .box_anchor_world
                == Some(first);
            if gathering && pending == key && still_open {
                let Some(second) = self.typed_wcs(i, token) else {
                    // Enter or a word where the opposite corner belongs: the
                    // selection prompt comes back with the corner still open.
                    self.point_input.typed_window_corner = Some((pending, first));
                    self.command_line
                        .push_error(crate::t!("Invalid window specification.").as_ref());
                    if let Some(prompt) = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt()) {
                        self.command_line.push_info(&prompt);
                    }
                    self.command_line
                        .push_info(crate::t!("Specify opposite corner:").as_ref());
                    return Some(Task::none());
                };
                self.point_input.last_point = Some(second);
                self.close_typed_window_box(i, first);
                return Some(self.select_typed_window(first, second));
            }
        }
        if !gathering && !picks_entity {
            return None;
        }
        let last = picks_entity
            && matches!(token.trim().to_ascii_uppercase().as_str(), "L" | "LAST")
            && self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.entity_pick_options().is_some_and(|c| c.entity_pick_accepts_last()));
        if last {
            // The object the selection's Last finds, hatches included.
            let handle = self
                .resolve_selection_keyword_handles(i, "L")
                .and_then(|found| found.first().copied())
                .unwrap_or(Handle::NULL);
            self.push_ucs_to_cmd(i);
            return Some(self.feed_command(StepInput::EntityPick(handle, glam::DVec3::ZERO)));
        }
        let wcs = self.typed_wcs(i, token)?;
        let owner = self.tabs[i].edited_space();
        // A typed point off the screen finds nothing, as a click there could
        // not: the object prompt then reads it as empty space.
        // It finds what a click there would: an object within the pick box
        // (measured: a point 6 pixels off a line picks it, 7.5 does not, at
        // PICKBOX 5).
        let (_, pixels) = self.tabs[i].scene.selection.borrow().view.vp_size;
        let tolerance = (pixels > 0.0).then(|| {
            let per_px = self.tabs[i].scene.view_state.camera.borrow().ortho_size() as f64 * 2.0 / f64::from(pixels);
            f64::from(crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box)) * per_px
        });
        let upright = self.tabs[i].ucs_xform().axes().3.z.abs() < 1.0 - 1.0e-9;
        // After Window or Crossing the point is the first corner of the box,
        // whatever lies under it.
        let found = (!self.awaits_box_corner(i) && self.typed_point_in_view(i, wcs))
            .then(|| {
                entity_at_typed_point(&self.tabs[i].scene.session.document, owner, wcs, keep, tolerance, upright)
                    .or_else(|| drawn_object_at_typed_point(&self.tabs[i].scene, owner, wcs, keep, tolerance))
            })
            .flatten();
        // A prompt for a face: a point on a solid's face finds the solid, as a
        // click on that face does.
        use crate::scene::sub_select::PartPick;
        let part = self.tabs[i]
            .active_cmd
            .as_ref()
            .filter(|_| !gathering)
            .and_then(|command| command.entity_pick_options()?.entity_pick_part());
        let found = match (found, part) {
            (None, Some(PartPick::Face | PartPick::EdgeOrFace)) if self.typed_point_in_view(i, wcs) => {
                self.body_with_face_at(i, owner, wcs, tolerance)
            }
            (found, _) => found,
        };
        if found.is_none() && matches!(part, Some(PartPick::Face | PartPick::Edge | PartPick::EdgeOrFace)) {
            self.command_line
                .push_error(crate::t!("Nothing found at that point.").as_ref());
            return Some(Task::none());
        }
        if gathering {
            self.point_input.last_point = Some(wcs);
            // In SUbobject mode a polyline gives the segment under the
            // point; an object with no sub-objects of its own to pick is
            // passed over: nothing is found.
            if let Some(handle) = found.filter(|_| self.selection_ui.selection_subobject == Some(key)) {
                // Seen in plan, as the point was typed; a body at the point.
                let pick = crate::scene::sub_select::SubPick {
                    to_screen: &|p: glam::DVec3| [p.x, p.y],
                    at: [wcs.x, wcs.y],
                    reach: tolerance.unwrap_or(0.0),
                    modes: self.prefs.sub_modes(),
                };
                let scene = &mut self.tabs[i].scene;
                if let Some(key) = scene.sub_part_at(handle, &pick, Some(wcs)) {
                    scene.toggle_sub(handle, key, wcs);
                    return Some(self.feed_subobject_pick(Some(handle)));
                }
            }
            let found = match found {
                Some(handle)
                    if self.selection_ui.selection_subobject == Some(key)
                        && !matches!(
                            self.tabs[i].scene.session.document.get_entity(handle),
                            Some(
                                document::EntityType::Solid3D(_)
                                    | document::EntityType::Region(_)
                                    | document::EntityType::Body(_)
                                    | document::EntityType::Surface(_)
                                    | document::EntityType::Mesh(_)
                            )
                        ) =>
                {
                    self.point_input.last_pick = Some((Vec::new(), false));
                    let handles: Vec<Handle> = self.tabs[i]
                        .scene
                        .selected_entities()
                        .into_iter()
                        .map(|(h, _)| h)
                        .collect();
                    return Some(self.feed_command(StepInput::SelectionComplete(handles)));
                }
                other => other,
            };
            let Some(handle) = found else {
                self.point_input.typed_window_corner = Some((key, wcs));
                self.open_typed_window_box(i, wcs);
                self.command_line
                    .push_info(crate::t!("Specify opposite corner:").as_ref());
                return Some(Task::none());
            };
            return Some(self.gather_picked_object(i, handle));
        }
        if !self.command_point_allowed(i, wcs) {
            return Some(Task::none());
        }
        self.point_input.last_point = Some(wcs);
        self.push_ucs_to_cmd(i);
        // A fill has no line of its own: it is found where a click would
        // find it, when the prompt takes fills.
        let found = found.or_else(|| {
            let takes_fills = self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|c| c.entity_pick_options().is_some_and(|c| c.entity_pick_includes_fills()));
            (takes_fills && self.typed_point_in_view(i, wcs))
                .then(|| self.tabs[i].scene.fill_at_point_xy(owner, wcs.truncate(), tolerance.unwrap_or(1.0e-6)))
                .flatten()
        });
        Some(self.feed_command(StepInput::EntityPick(found.unwrap_or(Handle::NULL), wcs)))
    }

    /// The solid or surface of `owner` with a face within `reach` of `point`, the nearest
    /// one if several.
    fn body_with_face_at(
        &mut self,
        i: usize,
        owner: Handle,
        point: glam::DVec3,
        reach: Option<f64>,
    ) -> Option<Handle> {
        let reach = reach.unwrap_or(1.0e-6);
        let scene = &self.tabs[i].scene;
        let bodies: Vec<Handle> = scene
            .session
            .document
            .entities()
            .filter(|entity| {
                matches!(entity, document::EntityType::Solid3D(_) | document::EntityType::Surface(_))
                    && entity.common().owner_handle == owner
                    && scene.entity_pickable(entity.common().handle)
            })
            .map(|entity| entity.common().handle)
            .collect();
        bodies
            .into_iter()
            .filter_map(|handle| {
                let body = self.surfacing_body(i, handle)?;
                let faces: Vec<u32> = (0..body.faces.len() as u32).collect();
                let (_, distance) = ocs_solid::model::nearest_face(&body, &faces, point.to_array())?;
                (distance <= reach).then_some((distance, handle))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, handle)| handle)
    }

    /// A handle typed (or sent by LISP as `0x…`) at a selection prompt adds
    /// that object to the set, as a click on it would; fed as an object pick
    /// it ended the command instead. `None` when the command is not
    /// gathering a selection or the handle names no object.
    fn select_typed_handle(&mut self, i: usize, handle: Handle) -> Option<Task<Message>> {
        let gathering = self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            command
                .selection_gathering()
                .is_some_and(|cap| cap.is_selection_gathering())
        });
        if !gathering || self.tabs[i].scene.session.document.get_entity(handle).is_none() {
            return None;
        }
        self.point_input.last_pick = Some((vec![handle], self.selection_ui.select_remove_mode));
        if self.selection_ui.select_remove_mode {
            self.tabs[i].scene.deselect_entity(handle);
        } else {
            self.tabs[i].scene.select_entity(handle, false);
        }
        self.refresh_properties();
        let handles: Vec<Handle> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        Some(self.feed_command(StepInput::SelectionComplete(handles)))
    }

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
            // Explicit `0x<HEX>` handles (emitted by LISP `(command ...)` for
            // enames and selection-set members) unambiguously refer to an entity
            // and must bypass typed-coordinate / window-box / keyword parsing.
            if let Some(hex) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")) {
                if !hex.is_empty() {
                    if let Ok(v) = u64::from_str_radix(hex, 16) {
                        let handle = Handle::new(v);
                        if let Some(task) = self.select_typed_handle(i, handle) {
                            return task;
                        }
                        let pt = self.tabs[i]
                            .scene
                            .session
                            .document
                            .get_entity(handle)
                            .map(|e| {
                                let bb = e.as_entity().bounding_box();
                                glam::Vec3::new(
                                    ((bb.min.x + bb.max.x) * 0.5) as f32,
                                    ((bb.min.y + bb.max.y) * 0.5) as f32,
                                    0.0,
                                )
                            })
                            .unwrap_or(glam::Vec3::ZERO);
                        return self.feed_command(StepInput::EntityPick(handle, pt.as_dvec3()));
                    }
                }
            }
            // What the step does not name as an option of its own is a
            // selection word or a point on an object first, as on the command
            // line: a step whose reader takes every word would swallow it.
            // A step that asks for a name keeps the word: a layer may be called
            // "B" or "All".
            let free_text = self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.input_kind() == crate::command::InputKind::FreeText);
            if !free_text && !self.step_names_option(i, token) {
                if let Some(task) = self.try_selection_keyword(token) {
                    return task;
                }
                if self.coordinate_names_object(i, token) {
                    if let Some(task) = self.typed_object_pick(token) {
                        return task;
                    }
                }
            }
            // Option keywords take precedence over the handle reading —
            // "F"/"C"/"E" are valid hex, but during TRIM/EXTEND they are the
            // Fence/Crossing/Edge options (#336). Only an unconsumed token
            // falls through to the handle interpretation.
            let consumed = self.tabs[i].active_cmd.as_mut().and_then(|c| {
                let norm = normalize_global_option_keyword(c.as_ref(), token);
                c.on_text_input(norm.as_deref().unwrap_or(token))
            });
            if let Some(r) = consumed {
                return self.apply_cmd_result(r);
            }
            if let Some(task) = self.try_selection_keyword(token) {
                return task;
            }
            if let Some(task) = self.typed_object_pick(token) {
                return task;
            }
            let accepts_points = self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.entity_pick_options().is_some_and(|c| c.entity_pick_accepts_points()));
            if accepts_points {
                if let Some(wcs) = self.typed_wcs(i, token) {
                    if self.command_point_allowed(i, wcs) {
                        self.point_input.last_point = Some(wcs);
                        self.push_ucs_to_cmd(i);
                        return self.feed_command(StepInput::Point(wcs));
                    }
                    return Task::none();
                }
            }
            if let Ok(v) = u64::from_str_radix(token.trim_start_matches("0x"), 16) {
                let handle = Handle::new(v);
                if let Some(task) = self.select_typed_handle(i, handle) {
                    return task;
                }
                if self.tabs[i].scene.session.document.get_entity(handle).is_none() {
                    // "A" reads as a handle too: no object has it, so it is
                    // a word this step does not know.
                    return self.refuse_object_token(i);
                }
                let pt = self.tabs[i]
                    .scene
                    .session.document
                    .get_entity(handle)
                    .map(|e| {
                        let bb = e.as_entity().bounding_box();
                        glam::Vec3::new(
                            ((bb.min.x + bb.max.x) * 0.5) as f32,
                            ((bb.min.y + bb.max.y) * 0.5) as f32,
                            0.0,
                        )
                    })
                    .unwrap_or(glam::Vec3::ZERO);
                return self.feed_command(StepInput::EntityPick(handle, pt.as_dvec3()));
            }
            return self.refuse_object_token(i);
        }
        // Keywords, distances and points fed here (option buttons, the
        // context menu, scripts) join the Recent Input list like typed ones.
        self.command_line.record_recent_input(token);
        if token.trim_start_matches('_').eq_ignore_ascii_case("FROM") && self.point_modifier_step(i)
        {
            self.start_from_modifier(i);
            return Task::none();
        }
        let is_mtp = token.trim_start_matches('_').eq_ignore_ascii_case("MTP")
            || token.trim_start_matches('_').eq_ignore_ascii_case("M2P");
        if is_mtp && self.point_modifier_step(i) {
            self.start_mtp_modifier(i);
            return Task::none();
        }
        if crate::command::is_tracking_token(token) && self.point_modifier_step(i) {
            self.start_tracking_modifier(i);
            return Task::none();
        }
        if crate::command::is_temporary_tracking_token(token) && self.point_modifier_step(i) {
            self.start_temporary_tracking_modifier(i);
            return Task::none();
        }
        if let Some(filter) =
            crate::command::PointFilter::parse(token).filter(|_| self.point_modifier_step(i))
        {
            self.start_point_filter_modifier(i, filter);
            return Task::none();
        }
        if let Some(kind) = self.typed_snap_override(i, token) {
            self.apply_snap_override(kind);
            return Task::none();
        }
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

    /// Feed one line from a command script (.scr) into the command pipeline.
    ///
    /// If an interactive command is active, the line (or its tokens) is routed to
    /// the active command's prompts (e.g. coordinates or options). If no command
    /// is active, the line starts a new command (supporting both bare verbs and
    /// inline single-line commands).
    pub(in crate::app) fn feed_script_line(&mut self, line: &str) -> Task<Message> {
        let i = self.active_tab;
        let trimmed = line.trim();

        // 1. Text editor currently open (e.g. TEXT command content step).
        if self.text_inline.is_some() {
            if let Some(editor) = self.text_inline.as_mut() {
                editor.value = line.to_string();
            }
            let committed = self.text_inline_commit();
            let task = self.post_editor_closed(committed);
            return if committed {
                self.scripts.escape_keeps_rows = self.scripts.script_running;
                Task::batch([task, Task::done(Message::CommandLine(CommandLineMsg::Escape))])
            } else {
                task
            };
        }

        // The multiline editor an earlier row opened for a new note (MTEXT,
        // MLEADER): each row is a line of it, a blank one ends it.
        if self
            .mtext_editor
            .as_ref()
            .is_some_and(|editor| editor.editing.is_none() || editor.joins_run.is_some())
        {
            if trimmed.is_empty() {
                return self.end_script_note();
            }
            let started = std::mem::replace(&mut self.scripts.note_rows, true);
            if let Some(editor) = self.mtext_editor.as_mut() {
                let text = match started {
                    true => format!("{}\\P{line}", editor.content.text().trim_end_matches('\n')),
                    false => line.to_string(),
                };
                editor.content = iced::widget::text_editor::Content::with_text(&text);
            }
            return Task::none();
        }

        // 2. Blank line submits Enter to the active command (or repeats last).
        if trimmed.is_empty() {
            if self.tabs[i].active_cmd.is_some() {
                return self.feed_command(StepInput::Enter);
            }
            // Same repeat the command line's empty Enter gives.
            if let Some(cmd) = self.tabs[i].last_cmd.clone() {
                return self.dispatch_command(&cmd);
            }
            return Task::none();
        }

        // A bare LINETYPE keeps its prompts in a script, as a window has no
        // answers to read from the following lines.
        if self.tabs[i].active_cmd.is_none()
            && (self.scripts.user_runs.is_empty() || self.script_answers())
            && (trimmed.eq_ignore_ascii_case("LINETYPE") || trimmed.eq_ignore_ascii_case("LT"))
        {
            return self.dispatch_command("LINETYPE PROMPT");
        }

        // 3. A command is currently active: route to its prompt handlers.
        if self.tabs[i].active_cmd.is_some() {
            if self.tabs[i]
                .active_cmd
                .as_ref()
                .map(|c| c.input_kind().is_free_text())
                .unwrap_or(false)
            {
                return self.feed_command(StepInput::Text(trimmed.to_string()));
            }

            let tokens: Vec<&str> = trimmed.split_whitespace().collect();
            let mut tasks = Vec::new();
            for tok in tokens {
                if self.tabs[i].active_cmd.is_none() {
                    // Preceding token finished the active command; remaining tokens start a new one.
                    tasks.push(self.run_command_line(tok));
                } else {
                    tasks.push(self.feed_active_cmd(tok));
                }
            }
            return Task::batch(tasks);
        }

        // 4. No command is active: run as top-level command.
        self.run_command_line(trimmed)
    }

    /// Close the text editor script rows wrote a note into, keeping the note.
    pub(in crate::app) fn end_script_note(&mut self) -> Task<Message> {
        self.scripts.note_rows = false;
        if self.mtext_editor.is_none() {
            return Task::none();
        }
        let committed = self.mtext_commit();
        if self.mtext_editor.is_some() {
            return Task::none();
        }
        self.post_editor_closed(committed)
    }
}

/// Whether the line starts with a drafting aid and the state or the spacing to
/// give it. Any other word after the verb is a command of its own.
fn drafting_aid_with_value<S: AsRef<str>>(tokens: &[S]) -> bool {
    let (Some(verb), Some(value)) = (tokens.first(), tokens.get(1)) else {
        return false;
    };
    let verb = verb.as_ref().to_ascii_uppercase();
    let value = value.as_ref();
    matches!(verb.as_str(), "ORTHO" | "POLAR" | "SNAP" | "GRID")
        && (value.eq_ignore_ascii_case("ON")
            || value.eq_ignore_ascii_case("OFF")
            || value.starts_with(|c: char| c.is_ascii_digit() || "+-.=".contains(c)))
}

/// The value of a `SETVAR <name> <value>` line whose value ends for certain, a
/// number or a quoted text: the words after it are the next command. Any other
/// value takes the whole line, since a name may hold spaces.
fn setvar_words<'a>(tokens: &[&'a str]) -> Option<&'a str> {
    let [verb, _, value, ..] = tokens else { return None };
    (verb.eq_ignore_ascii_case("SETVAR")
        && (value.starts_with('"') || value.parse::<f64>().is_ok()))
    .then(|| unquote(value))
}

/// Whether the words after 3DROTATE are its one-line form, an optional axis
/// letter and an angle. Anything else answers the interactive prompts.
fn rotate3d_line_form(words: &[&str]) -> bool {
    let axis = |word: &str| matches!(word.to_ascii_uppercase().as_str(), "X" | "Y" | "Z");
    let angle = |word: &str| crate::entities::common::parse_angle(word).is_some();
    match words {
        [only] => !axis(only) && angle(only),
        [first, second] => axis(first) && angle(second),
        _ => false,
    }
}

/// Whether the words after SLICE are its world-plane form: an optional
/// X / Y / Z and a plain number (`Z 10`, `X -3.5 TOP`, `10`). A point such
/// as `10,0,0` is not a number, so the interactive options keep it.
fn slice_line_form(args: &[&str]) -> bool {
    let number = |word: Option<&&str>| word.is_some_and(|word| word.parse::<f64>().is_ok());
    match args.first() {
        Some(axis) if ["X", "Y", "Z"].iter().any(|a| axis.eq_ignore_ascii_case(a)) => {
            number(args.get(1))
        }
        first => number(first),
    }
}

/// Whether the words after -DIMSTYLE write a variable of a style:
/// `VARIABLES ISO-25 DIMTXT 3.0`.
fn dimstyle_write_form(args: &[&str]) -> bool {
    args.len() >= 4
        && ["V", "VARIABLES"]
            .iter()
            .any(|option| args[0].eq_ignore_ascii_case(option))
}

/// `line` with its first word in uppercase, as the command line sends it, or
/// `None` when nothing changes. Arguments keep their case (names, paths,
/// text), and a LISP expression or variable is left alone.
fn upper_verb(line: &str) -> Option<String> {
    let line = line.trim_start();
    if line.starts_with(['(', '!']) {
        return None;
    }
    let (verb, rest) = match line.split_once(char::is_whitespace) {
        Some((verb, _)) => (verb, &line[verb.len()..]),
        None => (line, ""),
    };
    if !verb.chars().any(char::is_lowercase) {
        return None;
    }
    Some(format!("{}{rest}", verb.to_uppercase()))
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

#[cfg(test)]
mod upper_verb_tests {
    use super::upper_verb;

    #[test]
    fn only_the_first_word_is_uppercased() {
        assert_eq!(upper_verb("-layer New Ab").as_deref(), Some("-LAYER New Ab"));
        assert_eq!(upper_verb("zoom").as_deref(), Some("ZOOM"));
        assert_eq!(upper_verb("ZOOM e"), None);
        assert_eq!(upper_verb("(setq a 1)"), None);
        assert_eq!(upper_verb("!a"), None);
    }
}
