use super::*;

impl OpenCADStudio {
    /// Closes the menus, popups and editors that a press on the drawing closes,
    /// or answers a waiting point request. `Some` when that used the press up.
    pub(super) fn dismiss_on_press(&mut self, i: usize) -> Option<Task<Message>> {
        // A click in the viewport dismisses any open ribbon dropdown
        // (e.g. the annotation style combo), which has no backdrop of
        // its own to catch outside clicks.
        self.ribbon.close_dropdown();
        // Likewise dismiss the Properties color dropdowns — a viewport
        // press starts a box selection, so without this they'd only
        // close on the second click (issue #104).
        self.tabs[i].properties.color_picker_open = false;
        // Click anywhere outside the popup dismisses it. A hover popup must
        // not swallow a grip click beneath it; a pinned popup was opened by an
        // explicit click, so its outside click only dismisses the menu.
        if let Some(popup) = self.grip_edit.grip_popup.take() {
            self.grip_edit.grip_hover = None;
            if popup.pinned {
                return Some(Task::none());
            }
        }
        // Outside-click dismiss for the visibility-state dropdown
        // (its buttons sit above this mouse_area).
        if self.block_dialogs.visibility_popup.take().is_some() {
            return Some(Task::none());
        }
        if self.table_edit_ui.table_popup.take().is_some() {
            return Some(Task::none());
        }
        // Same dismiss-on-outside-click for the right-click
        // context menu: its panel is opaque, so a press that
        // reaches here is outside the menu.
        {
            let mut sel = self.tabs[i].scene.selection.borrow_mut();
            if sel.menu.open_at.take().is_some() {
                return Some(Task::none());
            }
        }
        // A click on the drawing ends editing an existing text in place and
        // keeps the change (#4160). While TEXT types a new line the click
        // belongs to that command.
        if self.text_inline.is_some() && self.tabs[i].suspended_cmd.is_none() {
            let committed = self.text_inline_commit();
            return Some(self.post_editor_closed(committed));
        }
        // A pending client `getpoint` request turns this click into the
        // answer: the snapped world point under the cursor. The pick must
        // not change the selection while the person is answering, and only
        // the pinned document's viewport may answer.
        if self.tabs[i].active_cmd.is_none() {
            let answers = self
                .control
                .get_point
                .as_ref()
                .is_some_and(|session| session.document_id == self.tabs[i].id);
            if answers {
                let world = self.tabs[i].last_cursor_world;
                self.resolve_get_point(Some([world.x, world.y, world.z]));
                return Some(Task::none());
            }
        }
        None
    }

    /// Selects the objects that the constraint glyph under the cursor holds
    /// together.
    pub(super) fn pick_constraint_glyph(&mut self, i: usize, p: Point) -> bool {
        if let Some((kind, references)) = self.constraint_glyph_under(i, p) {
            let mut handles: Vec<_> = references
                .iter()
                .map(|reference| reference.entity)
                .collect();
            handles.sort_unstable_by_key(|handle| handle.value());
            handles.dedup();
            self.tabs[i].scene.session.deselect_all();
            self.tabs[i].scene.select_entities(&handles);
            self.refresh_selected_grips();
            self.refresh_properties();
            self.command_line
                .push_info(&format!("{kind:?} constraint selected."));
            self.tabs[i]
                .scene
                .selection
                .borrow_mut()
                .clear_left_selection_gesture();
            return true;
        }
        false
    }

    /// Gives the press to the grip that is being dragged, if there is one.
    pub(super) fn press_with_held_grip(&mut self, i: usize, p: Point) -> Option<Task<Message>> {
        // An engaged grip owns the next left press (click-move-click placement
        // or the release of a press-drag). Do not let the same press arm the
        // normal box/lasso state or trigger another viewport control; the
        // release path below will commit the grip.
        #[cfg(not(target_arch = "wasm32"))]
        let plugin_grip_active = self.tabs[i].active_plugin_grip.is_some();
        #[cfg(target_arch = "wasm32")]
        let plugin_grip_active = false;
        // While MTP / M2P runs from a hot grip, its point picks are clicks
        // for that modifier, not the grip placement.
        let grip_owns_press =
            self.tabs[i].active_grip.is_some() && self.tabs[i].active_cmd.is_none();
        if grip_owns_press || plugin_grip_active {
            // The press position can be newer than the last ViewportMove.
            // Refresh the custom drag through the native snap/constraint path
            // before consuming the gesture; its release then settles at the
            // exact event-time point. ViewportLeftPressAt's plain-selection
            // path has not already run a full move, so this emits one Move.
            let task = if plugin_grip_active {
                self.on_viewport_move(p)
            } else {
                Task::none()
            };
            self.tabs[i]
                .scene
                .selection
                .borrow_mut()
                .clear_left_selection_gesture();
            return Some(task);
        }
        None
    }

    /// Starts a drag of the orbit, pan or dynamic zoom tool when one is on.
    pub(super) fn press_with_navigation_tool(&mut self, i: usize, p: Point) -> bool {
        if self.tabs[i].orbit_mode || self.tabs[i].pan_mode || self.tabs[i].zoom_dynamic_mode {
            self.clear_navigation_hover(i);
            self.tabs[i].scene.remember_current_view();
            let mut sel = self.tabs[i].scene.selection.borrow_mut();
            sel.input.middle_down = true;
            sel.input.middle_last_pos = Some(p);
            sel.input.middle_pan_from = None;
            if self.tabs[i].zoom_dynamic_mode {
                sel.gesture.box_anchor = Some(p);
                sel.gesture.box_current = Some(p);
                sel.gesture.box_crossing = false;
                sel.gesture.box_crossing_locked = true;
                // A fresh drag starts neutral: the magnifier shows "+" until
                // the pointer has actually moved far enough to mean zoom out.
                sel.input.zoom_dir_out = false;
            }
            return true;
        }
        false
    }

    /// Whether a press at `p` lands on the ViewCube, which handles it itself.
    pub(super) fn viewcube_under(&self, i: usize, p: Point, (vw, vh): (f32, f32)) -> bool {
        if vw > 1.0 && vh > 1.0 {
            let rot = self.tabs[i].scene.active_view_rotation_mat();
            // Map the cursor into whichever area owns the cube (active
            // viewport rect in paper, active tile in model) so the
            // consume-check lines up with the gizmo — same framing as
            // ViewportClick's snap hit-test.
            let (cx, cy, w, h) = match self.tabs[i]
                .scene
                .session.active_viewport
                .and_then(|hndl| self.tabs[i].scene.viewport_screen_rect(hndl, (vw, vh)))
            {
                Some(rect) => (p.x - rect.x, p.y - rect.y, rect.width, rect.height),
                None => {
                    let tb = self.tabs[i].scene.active_model_tile_bounds(vw, vh);
                    (p.x - tb.x, p.y - tb.y, tb.width, tb.height)
                }
            };
            if self.viewcube_visible_in(&self.tabs[i], w)
                && scene::hit_test(cx, cy, w, h, rot, VIEWCUBE_PX).is_some()
            {
                return true;
            }
        }
        false
    }

    /// A press on a sheet: the second one of a double-click enters or leaves a
    /// viewport or edits what is there, a first one is remembered.
    pub(super) fn press_on_sheet(
        &mut self,
        i: usize,
        p: Point,
        vp_size: (f32, f32),
        event: Option<(Point, Instant)>,
        previous_click: Option<crate::app::LayoutClick>,
    ) -> Option<Task<Message>> {
        if self.tabs[i].scene.session.current_layout != "Model"
            && self.tabs[i].active_cmd.is_none()
            && self.pending_pick_label().is_none()
            && !self.keys.shift_down
            && !self.keys.ctrl_down
            && !self.keys.alt_down
        {
            let (position, pressed_at) = event.unwrap_or_else(|| (p, Instant::now()));
            let tab = &self.tabs[i];
            let active = tab.scene.session.active_viewport;
            #[cfg(target_os = "windows")]
            let interval =
                // SAFETY: this reads the user's double-click interval without passing pointers.
                unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() }
                    as u64;
            #[cfg(not(target_os = "windows"))]
            let interval = 400;
            let double = previous_click.is_some_and(|last| {
                last.released
                    && last.document == tab.id
                    && last.layout == tab.scene.session.current_layout
                    && last.viewport == active
                    && position.distance(last.position) < 8.0
                    && pressed_at
                        .checked_duration_since(last.pressed_at)
                        .is_some_and(|d| d <= std::time::Duration::from_millis(interval))
            });
            if double {
                if let Some(task) = self.layout_double_click(i, p, vp_size) {
                    self.tabs[i]
                        .scene
                        .selection
                        .borrow_mut()
                        .clear_left_selection_gesture();
                    self.point_input.drag_move = None;
                    return Some(task);
                }
            } else {
                self.point_input.layout_click = Some(crate::app::LayoutClick {
                    document: tab.id,
                    layout: tab.scene.session.current_layout.clone(),
                    viewport: active,
                    position,
                    pressed_at,
                    released: false,
                });
            }
        }
        None
    }

    /// Selects the UCS icon, or starts the drag of one of its grips.
    pub(super) fn press_on_ucs_icon(&mut self, i: usize, p: Point, (vw, vh): (f32, f32)) -> bool {
        let custom_grip_at_cursor =
            self.tabs[i].active_cmd.is_none() && self.custom_block_grip_at_cursor(i, p, vw, vh);
        if custom_grip_at_cursor {
            self.ucs_icon_ui.ucs_icon_selected = false;
            self.ucs_icon_ui.ucs_icon_hover = false;
        }

        // UCS icon: click to select (grips appear), then drag a grip to
        // move/rotate. A click off the icon clears the selection. Works
        // in the corner too (parked icon), not just at the origin.
        if self.prefs.show_ucs_icon
            && self.tabs[i].active_cmd.is_none()
            && self.tabs[i].active_block_edit_session().is_none()
            && !custom_grip_at_cursor
        {
            if let Some(hit) = self.ucs_icon_hit_info(i, vw, vh) {
                // Already selected → a press on a grip starts the drag.
                if self.ucs_icon_ui.ucs_icon_selected {
                    if let Some(kind) = ucs_grip_under(p, &hit) {
                        self.ucs_icon_ui.ucs_grip_drag = Some(kind);
                        return true;
                    }
                }
                // Press on the icon body selects it (and shows grips).
                if over_ucs_icon(p, &hit) {
                    self.ucs_icon_ui.ucs_icon_selected = true;
                    self.ucs_icon_ui.ucs_icon_hover = true;
                    return true;
                }
            }
            // Press elsewhere drops the selection, then falls through to
            // the normal pick / box-select so the click still lands.
            self.ucs_icon_ui.ucs_icon_selected = false;
        }
        false
    }

    /// Takes the grip point under the cursor out of what STRETCH moves.
    pub(super) fn remove_stretch_vertex(&mut self, i: usize, click: &PaneClick) -> bool {
        if self.keys.shift_down
            && self.tabs[i].active_cmd.is_some()
            && !self.tabs[i].selected_grips.is_empty()
        {
            let grip_hit = self.selected_grip_under(i, click.p, click.bounds, &click.edit_cam);
            if let Some((index, grip_id, _, world)) = grip_hit {
                if let Some(&handle) = self.tabs[i].selected_grip_handles.get(index) {
                    // Resolve the clicked grip to the entity's stable point id
                    // before mutating the command, so the exclusion is keyed by
                    // index rather than by a float world position.
                    let point = self.tabs[i]
                        .scene.session.document.get_entity(handle)
                        .and_then(|entity| {
                            crate::entities::transform::stretch_point_id_at(entity, world)
                        });
                    let removed = self.tabs[i]
                        .active_cmd
                        .as_mut()
                        .is_some_and(|command| command.stretch_edit_mut().is_some_and(|c| c.remove_stretch_point(handle, point)));
                    if removed {
                        self.tabs[i].selected_grips.remove(index);
                        self.tabs[i].selected_grip_handles.remove(index);
                        self.tabs[i].hot_grips.remove(&(handle, grip_id));
                        self.grip_edit.grip_hover = None;
                        self.tabs[i]
                            .scene
                            .selection
                            .borrow_mut()
                            .clear_left_selection_gesture();
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Takes the object under the cursor out of what STRETCH moves.
    pub(super) fn remove_stretch_object(&mut self, i: usize, click: &PaneClick) -> bool {
        let &PaneClick { p, bounds, ref edit_cam, .. } = click;
        if self.keys.shift_down
            && self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.name() == "STRETCH")
        {
            let PaneView { view_rot, eye, .. } = self.click_view(i, click);
            let wires = self.tabs[i].scene.pick_wires_near(
                self.cursor_model_point(i, edit_cam, p, bounds),
                crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box) * 2.0,
                view_rot,
                eye,
                bounds,
            );
            let hit = scene::pick::hit_test::click_hit(
                p,
                &wires,
                PaneView { bounds, view_rot, eye },
                self.tabs[i].scene.lineweights_shown(),
                crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
                &self.tabs[i].scene.draw_depth_map(),
            )
            .and_then(Scene::handle_from_wire_name);
            drop(wires);
            if let Some(handle) = hit {
                let removed = self.tabs[i]
                    .active_cmd
                    .as_mut()
                    .is_some_and(|command| command.stretch_edit_mut().is_some_and(|c| c.remove_stretch_entity(handle)));
                if removed {
                    self.remove_stretch_object_feedback(i, handle);
                    return true;
                }
            }
        }
        false
    }

    /// A press on a grip of the selection: opens its menu or starts its drag.
    pub(super) fn press_on_grip(&mut self, i: usize, click: &PaneClick) -> bool {
        if self.tabs[i].active_cmd.is_some()
            || self.tabs[i].active_grip.is_some()
            || self.tabs[i].selected_grips.is_empty()
            || self.plugin_grip_under(i, click.p)
        {
            return false;
        }
        let grip_hit = if self.tabs[i].active_block_edit_session().is_some()
            && self.tabs[i].selected_authoring.is_some()
        {
            self.authoring_grip_hit(click.p, click.bounds)
        } else {
            self.selected_grip_under(i, click.p, click.bounds, &click.edit_cam)
        };
        let Some((grip_index, grip_id, is_translate, world)) = grip_hit else {
            return false;
        };
        let Some(&handle) = self.tabs[i].selected_grip_handles.get(grip_index) else {
            return true;
        };
        if !self.press_on_special_grip(i, click, grip_index, (handle, grip_id)) {
            let edit = self.grip_edit_for_hit(i, handle, grip_id, is_translate, world);
            self.start_grip_drag(i, click, edit, world);
        }
        true
    }

    /// Handles the grips that a press does not drag: menus, block parameters
    /// and arrays, and Shift+click, which only makes a grip hot.
    fn press_on_special_grip(
        &mut self,
        i: usize,
        click: &PaneClick,
        grip_index: usize,
        (handle, grip_id): (Handle, usize),
    ) -> bool {
        let &PaneClick { p, p_full, .. } = click;
        let grip_shape = self.tabs[i].selected_grips[grip_index].shape;
        if matches!(
            grip_shape,
            crate::scene::model::object::GripShape::Dropdown
                | crate::scene::model::object::GripShape::DropdownAdjacent
        ) {
            use crate::entities::traits::EntityTypeOps;
            let items = self.tabs[i]
                .scene
                .session.document
                .get_entity(handle)
                .map(|entity| entity.grip_menu(grip_id))
                .unwrap_or_default();
            if !items.is_empty() {
                let selected = items
                    .iter()
                    .position(|item| item.label.starts_with('✓'))
                    .unwrap_or(0);
                self.grip_edit.grip_popup = Some(crate::app::GripPopup {
                    handle,
                    grip_id,
                    anchor: p_full,
                    items,
                    selected,
                    pinned: true,
                });
            }
            self.grip_edit.grip_hover = None;
            return true;
        }
        // The visibility (lookup) grip opens a state
        // dropdown instead of starting a stretch drag.
        if grip_id == crate::app::visibility::VIS_GRIP_ID {
            self.open_visibility_popup(p);
            self.grip_edit.grip_hover = None;
            self.grip_edit.grip_popup = None;
            return true;
        }
        if grip_id == crate::app::visibility::TABLE_GRIP_ID {
            self.open_table_popup();
            self.grip_edit.grip_hover = None;
            self.grip_edit.grip_popup = None;
            return true;
        }
        if grip_id == crate::app::visibility::LOOKUP_GRIP_ID {
            self.open_lookup_popup();
            self.grip_edit.grip_hover = None;
            self.grip_edit.grip_popup = None;
            return true;
        }
        if self.start_test_action_grip(handle, grip_id) {
            self.sync_dyn_fields();
            return true;
        }
        if self.start_authoring_grip(handle, grip_id) {
            return true;
        }
        if self.start_array_grip(handle, grip_id) {
            return true;
        }
        if self.keys.shift_down {
            let key = (handle, grip_id);
            if !self.tabs[i].hot_grips.remove(&key) {
                self.tabs[i].hot_grips.insert(key);
            }
            self.grip_edit.grip_hover = None;
            self.grip_edit.grip_popup = None;
            return true;
        }
        false
    }

    /// Starts the drag of the grip at `world`.
    fn start_grip_drag(&mut self, i: usize, click: &PaneClick, mut edit: GripEdit, world: glam::DVec3) {
        let &PaneClick { p, bounds, .. } = click;
        if edit.gizmo {
            // Where the gizmo part was grabbed: the drag keeps
            // that offset from the cloud's insertion point.
            let PaneView { view_rot, eye, .. } = self.click_view(i, click);
            let grabbed = match (edit.axis, edit.plane) {
                (Some(axis), _) => {
                    cursor_on_projected_axis(p, bounds, view_rot, eye, world, axis)
                }
                (_, Some(normal)) => {
                    cursor_on_plane(p, bounds, view_rot, eye, world, normal)
                }
                _ => None,
            };
            edit.grab = grabbed.map(|point| point - world);
        }
        if edit.mode == GripEditMode::Radius {
            self.grip_edit.grip_pending = Some(crate::app::GripPendingValue {
                handle: edit.handle,
                grip_id: edit.grip_id,
                action: crate::scene::model::object::GripMenuAction::Radius,
                label: "New radius",
                diameter: false,
            });
            self.command_line.push_info(
                crate::t!("Specify point or enter radius or [Diameter]:").as_ref(),
            );
        }
        self.engage_grip(i, edit, p);
    }

    /// Starts the drag of the plugin grip under the cursor.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn press_on_plugin_grip(&mut self, i: usize, click: &PaneClick) -> Option<Task<Message>> {
        let &PaneClick { p, p_full, .. } = click;
        if self.tabs[i].active_cmd.is_none() && self.tabs[i].active_grip.is_none() {
            if let Some(candidate) = self.hit_plugin_grip(i, p) {
                self.grip_edit.grip_hover = None;
                self.grip_edit.grip_popup = None;
                self.tabs[i]
                    .scene
                    .selection
                    .borrow_mut()
                    .clear_left_selection_gesture();
                let task = self.begin_plugin_grip_drag(i, &candidate);
                self.grip_edit.grip_engage_press = Some(p_full);
                self.grip_edit.grip_held = true;
                self.grip_edit.grip_left_start = false;
                self.sync_dyn_fields();
                return Some(task);
            }
        }
        None
    }

    /// Opens the hyperlink of the object under a Ctrl+click.
    pub(super) fn open_hyperlink_under(&mut self, i: usize, click: &PaneClick) -> Option<Task<Message>> {
        let &PaneClick { p, bounds, .. } = click;
        if self.keys.ctrl_down
            && self.tabs[i].active_cmd.is_none()
            && self.tabs[i].scene.session.current_layout == "Model"
        {
            let (view_rot, eye) = {
                let cam = self.tabs[i].scene.view_state.camera.borrow();
                (cam.view_proj_rte(bounds), cam.eye())
            };
            let wires = self.tabs[i].scene.pick_wires_near(
                self.cursor_model_point(i, &None, p, bounds),
                crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box) * 2.0,
                view_rot,
                eye,
                bounds,
            );
            let url = scene::pick::hit_test::click_hit(
                p,
                &wires,
                PaneView { bounds, view_rot, eye },
                self.tabs[i].scene.lineweights_shown(),
                crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
                &self.tabs[i].scene.draw_depth_map(),
            )
            .and_then(Scene::handle_from_wire_name)
            .and_then(|handle| self.tabs[i].scene.session.document.get_entity(handle))
            .and_then(scene::pe_url_of)
            .and_then(crate::sys::web_hyperlink);
            if let Some(url) = url {
                self.tabs[i]
                    .scene
                    .selection
                    .borrow_mut()
                    .clear_left_selection_gesture();
                self.command_line
                    .push_info(&format!("{}: {url}", crate::t!("Hyperlink")));
                return Some(crate::sys::open_url(&url, self.windows.main_window));
            }
        }
        None
    }

    /// Picks a segment or vertex under the cursor. When nothing was picked, says
    /// whether an object is there.
    pub(super) fn press_on_sub_part(
        &mut self,
        i: usize,
        click: &PaneClick,
    ) -> ControlFlow<Task<Message>, bool> {
        let &PaneClick { p, bounds, .. } = click;
        let subobject = self.subobject_mode();
        let picks_parts = self.keys.ctrl_down && self.tabs[i].active_cmd.is_none() || subobject;
        let mut on_object = false;
        if picks_parts {
            let (path, hit) = self.path_part_under(i, p, bounds);
            on_object = hit.is_some();
            if let Some((handle, key, point)) = path {
                return ControlFlow::Break(self.take_sub_part(i, handle, key, point, subobject));
            }
            let has_parts = |entity: &document::EntityType| {
                crate::scene::sub_select::is_brep_entity(entity) || matches!(entity, document::EntityType::Mesh(_))
            };
            if subobject {
                if let Some((handle, key, point)) = self.body_part_under(i, p, bounds) {
                    return ControlFlow::Break(self.take_sub_part(i, handle, key, point, true));
                }
                if hit.is_some_and(|handle| {
                    !self.tabs[i].scene.session.document.get_entity(handle).is_some_and(has_parts)
                }) {
                    self.tabs[i]
                        .scene
                        .selection
                        .borrow_mut()
                        .clear_left_selection_gesture();
                    return ControlFlow::Break(self.feed_subobject_pick(None));
                }
            }
        }
        ControlFlow::Continue(on_object)
    }

    /// Picks a block parameter or action under the cursor; a double-click on its
    /// name edits the name in the Properties palette.
    pub(super) fn press_on_authoring_object(
        &mut self,
        i: usize,
        click: &PaneClick,
    ) -> Option<Task<Message>> {
        let &PaneClick { p, bounds, .. } = click;
        let authoring_label = self.authoring_label_at(p, bounds);
        if self.pick_authoring_object(p, bounds) {
            if let Some((handle, name)) = authoring_label
                .filter(|(handle, _)| self.tabs[i].selected_authoring == Some(*handle))
            {
                let now = Instant::now();
                let is_double = self.point_input.last_vp_click_time.is_some_and(|last| {
                    now.duration_since(last).as_millis() < 400
                        && self.point_input.last_vp_click_pos.is_some_and(|previous| {
                            (p.x - previous.x).hypot(p.y - previous.y) < 8.0
                        })
                });
                self.point_input.last_vp_click_time = Some(now);
                self.point_input.last_vp_click_pos = Some(p);
                if is_double && self.authoring_name_is_editable(handle) {
                    use crate::scene::block_authoring::metadata::{self, Field};
                    let (field, name) = self.tabs[i]
                        .active_block_edit_session()
                        .and_then(|session| {
                            metadata::read(&self.tabs[i].scene.session.document, session.br_handle, handle)
                                .ok()
                        })
                        .and_then(|metadata| {
                            let text = metadata
                                .text
                                .iter()
                                .find(|text| {
                                    matches!(text.field, Field::Name | Field::SecondaryName)
                                        && text.value == name
                                })
                                .or_else(|| {
                                    metadata.text.iter().find(|text| text.field == Field::Name)
                                })?;
                            Some((text.field.key(), text.value.to_owned()))
                        })
                        .unwrap_or(("authoring_name", name));
                    let key = crate::ui::properties::FieldKey::Geom(field);
                    self.tabs[i].properties.edit_buf.insert(key, name);
                    self.tabs[i].properties.active_field = None;
                    let id = crate::ui::properties::prop_geom_field_id(field);
                    return Some(Task::batch([
                        iced::widget::operation::focus(id.clone()),
                        iced::widget::operation::select_all(id),
                    ]));
                }
            }
            return Some(Task::none());
        }
        None
    }

    /// Selects the solid under a Ctrl+click that is part of a composite one.
    pub(super) fn pick_solid_operand(&mut self, i: usize, click: &PaneClick) -> bool {
        let &PaneClick { p, bounds, .. } = click;
        if self.keys.ctrl_down
            && self.tabs[i].active_cmd.is_none()
            && self.tabs[i].scene.session.current_layout == "Model"
        {
            let (view_rot, eye) = {
                let cam = self.tabs[i].scene.view_state.camera.borrow();
                (cam.view_proj_rte(bounds), cam.eye())
            };
            let hit = self.tabs[i]
                .scene
                .solid_click_hit_point(p, view_rot, eye, bounds);
            if let Some((handle, _)) = hit.filter(|(handle, point)| {
                crate::scene::model::solid_history::select_operand_at(
                    &self.tabs[i].scene.session.document,
                    *handle,
                    *point,
                )
            }) {
                self.tabs[i]
                    .scene
                    .selection
                    .borrow_mut()
                    .clear_left_selection_gesture();
                self.tabs[i].scene.session.deselect_all();
                self.tabs[i].scene.select_entity(handle, false);
                self.refresh_properties();
                return true;
            }
        }
        false
    }

    /// Picks the face, edge, vertex or closed area under a Ctrl+click.
    pub(super) fn press_on_body_part(
        &mut self,
        i: usize,
        click: &PaneClick,
        on_object: bool,
    ) -> Option<Task<Message>> {
        let &PaneClick { p, bounds, .. } = click;
        if self.keys.ctrl_down && self.tabs[i].active_cmd.is_none() {
            let part = self.body_part_under(i, p, bounds);
            let on_face = part.map_or(!on_object, |(_, key, _)| crate::scene::is_face_part(key));
            let boundary = on_face.then(|| self.boundary_under(i, p, bounds)).flatten();
            if let Some((handle, key, point)) = part.filter(|_| boundary.is_none()) {
                return Some(self.take_sub_part(i, handle, key, point, false));
            }
            if let Some(picked) = boundary {
                self.tabs[i].scene.selection.borrow_mut().clear_left_selection_gesture();
                self.toggle_boundary(i, picked);
                self.refresh_properties();
                return Some(Task::none());
            }
        }
        None
    }

    /// Records the press, which its release or a drag then reads.
    pub(super) fn arm_left_press(&mut self, i: usize, click: &PaneClick) {
        let &PaneClick { p, p_full, bounds, ref edit_cam, .. } = click;
        self.point_input.drag_move = (self.tabs[i].active_cmd.is_none()
            && self.prefs.pick_first
            && (self.pick_drag_mode == 0 || self.prefs.pick_auto & 2 == 0)
            && self.tabs[i].scene.selection.borrow().gesture.box_anchor.is_none()
            && !self.keys.shift_down
            && !self.tabs[i].scene.session.selection_set.selected.is_empty()
            // A press inside a table cell drags out a cell range instead.
            && self.table_cell_under(i, p, bounds, edit_cam, 0.0).is_none()
            && self.selected_object_under(i, p, bounds, edit_cam))
        .then_some((self.tabs[i].last_cursor_world, false));
        self.point_input.drag_right = false;
        let mut sel = self.tabs[i].scene.selection.borrow_mut();
        sel.input.left_down = true;
        if crate::perf::enabled() {
            crate::perf_record_diagnostic!(
                "[perf] viewport-press  press_pos={:?} cmd_active={}",
                sel.input.left_press_pos,
                self.tabs[i].active_cmd.is_some(),
            );
        }
        // Stored in full-canvas space (like ViewportMove's cursor and
        // the overlay box / lasso drawing); release maps it into the
        // active tile. Tile-local here would double-offset the anchor.
        sel.input.left_press_pos = Some(p_full);
        sel.input.left_press_time = Some(Instant::now());
        sel.input.left_dragging = false;
        sel.input.click_window_first_press = false;
        sel.input.area_drag_blocked = false;
    }

    /// Starts a selection window on empty space: this press is its first corner.
    pub(super) fn arm_window_on_press(&mut self, i: usize, click: &PaneClick, vp_size: (f32, f32)) {
        let &PaneClick { p, p_full, bounds, ref edit_cam, .. } = click;
        if self.pick_drag_mode == 0
            && self.prefs.pick_auto & 1 != 0
            && self.point_input.drag_move.is_none()
            && self.tabs[i].scene.selection.borrow().gesture.box_anchor.is_none()
            && self.tabs[i].active_cmd.as_ref().map_or(self.prefs.pick_first, |command| {
                command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())
                    && !command.drag_selection().is_some_and(|drag| drag.accepts_drag_selection())
                    && command.selection_markers().is_none()
                    && command.selection_options().and_then(|options| options.selection_path()).is_none()
            })
        {
            let scene = &self.tabs[i].scene;
            let anchor_world = self.cursor_model_point(i, edit_cam, p, bounds);
            let cell_hit = self.tabs[i].active_cmd.is_none() && {
                let aperture = crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box);
                let edge = self.cursor_model_point(i, edit_cam, Point::new(p.x + aperture, p.y), bounds);
                self.table_cell_under(i, p, bounds, edit_cam, (edge - anchor_world).length()).is_some()
            };
            let glyph_hit = self.tabs[i].active_cmd.is_some()
                && scene.session.current_layout == "Model"
                && scene.constraint_glyph_hit(
                    self.tabs[i].current_parametric_scope(),
                    vp_size,
                    self.prefs.show_constraint_values,
                    self.prefs.constraint_bar_display,
                    self.prefs.constraint_bar_mode,
                    p_full,
                ).is_some();
            if !cell_hit && !glyph_hit && self.selection_object_under(i, p, bounds, edit_cam).is_none() {
                self.arm_click_selection_window(i, p_full, anchor_world);
                self.tabs[i].scene.selection.borrow_mut().input.click_window_first_press = true;
            }
        }
    }
}
