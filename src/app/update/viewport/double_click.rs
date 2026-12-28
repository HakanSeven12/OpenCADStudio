use super::*;
use super::super::util::*;
use crate::ui::window::attribute_editor::AttrMsg;

impl OpenCADStudio {
    /// Resolve layout navigation in paper pixels, even when the active camera
    /// is looking at a model millions of drawing units away.
    pub(super) fn layout_double_click(
        &mut self,
        i: usize,
        p: Point,
        canvas: (f32, f32),
    ) -> Option<Task<Message>> {
        use crate::ui::messages::SpaceMsg;
        let scene = &self.tabs[i].scene;
        let hit = scene.viewport_at_screen_point(p.x, p.y, canvas);
        if let Some(active) = scene.session.active_viewport {
            if hit != Some(active) {
                let change = hit.map_or(SpaceMsg::ExitViewport, SpaceMsg::EnterViewport);
                return Some(self.switch_viewport_at(change, p));
            }
            let (camera, frame) = scene.viewport_edit_frame(canvas)?;
            let local = Point::new(p.x - frame.x, p.y - frame.y);
            return self.double_click_edit(
                i,
                local,
                &Some(camera),
                iced::Rectangle::with_size(frame.size()),
            );
        }

        // A paper entity drawn over the viewport can have its own editor.
        // A selected viewport frame itself never needs a model geometry pick.
        let picked_frame = hit.is_some_and(|handle| {
            scene.session.selection_set.selected.len() == 1
                && scene.session.selection_set.selected.contains(&handle)
        });
        if !picked_frame {
            let bounds = iced::Rectangle::with_size(iced::Size::new(canvas.0, canvas.1));
            if let Some(editor) = self.double_click_edit(i, p, &None, bounds) {
                return Some(editor);
            }
        }
        hit.map(|handle| self.switch_viewport_at(SpaceMsg::EnterViewport(handle), p))
    }

    fn switch_viewport_at(&mut self, change: crate::ui::messages::SpaceMsg, p: Point) -> Task<Message> {
        let task = self.update_space(change);
        // Space changes clear hover and snapping. A stationary mouse already
        // has a valid canvas position in the new space.
        self.set_cursor_for_press(p);
        self.tabs[self.active_tab].scene.selection.borrow_mut().input.pointer_away = false;
        task
    }

    /// What a double-click on an object opens: a table cell, a constraint
    /// value, a text editor, HATCHEDIT, the attribute editor, or BEDIT /
    /// REFEDIT for a block. `None` when nothing under the cursor has an
    /// editor. Shared by model space, paper space and a viewport's model
    /// space, which picks through the viewport's own view.
    pub(in crate::app) fn double_click_edit(
        &mut self,
        i: usize,
        p: Point,
        edit_cam: &Option<crate::scene::view::camera::Camera>,
        bounds: iced::Rectangle,
    ) -> Option<Task<Message>> {
        let (view_rot, eye, all_wires) = self.pick_view(i, edit_cam, bounds);
        let click_world = self.cursor_model_point(i, edit_cam, p, bounds);
        let click_candidates = self.tabs[i].scene.interaction_pick_candidates_near(
            all_wires,
            click_world,
            view_rot,
            eye,
            bounds,
            crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box) * 2.0,
        );
        let candidate_handles = self.tabs[i]
            .scene
            .interaction_candidate_handles(&click_candidates);
        // Resolve the double-clicked object the way a single click
        // picks it — its wire, then a hatch by its fill (a hatch has
        // no boundary wire), then a block's hatch (its INSERT), or
        // for a block/solid with no wire under the cursor its shaded
        // body, which maps to the parent INSERT.
        let hit = scene::pick::hit_test::click_hit(
            p,
            &click_candidates,
            view_rot,
            eye,
            bounds,
            self.tabs[i].scene.lineweights_shown(),
            crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
            &self.tabs[i].scene.draw_depth_map(),
        )
        .and_then(Scene::handle_from_wire_name)
        .or_else(|| {
            let hatches = self.tabs[i]
                .scene
                .visible_hatches_for_click(candidate_handles.as_ref());
            scene::pick::hit_test::click_hit_hatch(
                p,
                &hatches,
                view_rot,
                eye,
                bounds,
                crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
                &self.tabs[i].scene.draw_depth_map(),
                candidate_handles.as_ref(),
            )
        })
        .or_else(|| {
            scene::pick::hit_test::click_hit_insert_hatch(
                p,
                self.tabs[i].scene.insert_hatches_for_click().as_ref(),
                view_rot,
                eye,
                bounds,
                crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
                &self.tabs[i].scene.draw_depth_map(),
                candidate_handles.as_ref(),
            )
        })
        .or_else(|| {
            self.solid_select_hit(
                i,
                p,
                view_rot,
                eye,
                bounds,
                candidate_handles.as_ref(),
                crate::ui::overlay::pick_box_aperture_px(self.prefs.pick_box),
            )
        })
        // Inside an empty table cell nothing is drawn to hit: the
        // cell under the cursor takes the double-click.
        .or_else(|| {
            self.tabs[i]
                .scene
                .table_cell_pick(click_world, 0.0)
                .map(|(table, _)| table)
        });
        let handle = hit?;
        // A locked frame layer still permits entering its viewport.
        if matches!(self.tabs[i].scene.session.document.get_entity(handle), Some(AcadEntityType::Viewport(_))) {
            return None;
        }
        // Locked layer: double-click must not open any editor
        // (text / attribute / in-place block edit).
        if let Some(layer) = self.tabs[i].scene.session.locked_layer_name(handle) {
            self.command_line.push_info(
                crate::tf!("Object is on locked layer \"{layer}\" — unlock the layer to edit it.")
                    .as_ref(),
            );
            return Some(Task::none());
        }
        // An entity a plugin owns: the plugin takes it first (API v53).
        #[cfg(not(target_arch = "wasm32"))]
        if self.plugin_double_click(i, handle, click_world.to_array()) {
            return Some(Task::none());
        }
        // An embedded document opens in its own program.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(task) = self.ask_open_ole_package(i, handle) {
            return Some(task);
        }
        // A parts list and its balloons are edited together, in the list's
        // window: what is typed in a cell would not last.
        if let Some(viewport) = crate::app::commands::listed_viewport(&self.tabs[i].scene, handle) {
            return Some(self.dispatch_command(&format!("_PARTSLISTFOR PARTSLISTEDIT {:X}", viewport.value())));
        }
        // Table double-click: shared TABLEDIT editor setup. A
        // grid miss returns NoCell and falls through to the
        // other text/entity editors below; an editable cell or
        // a locked cell (indicator armed, no editor) ends the
        // double-click handling here.
        if self.begin_table_cell_edit(i, handle, click_world)
            != crate::modules::annotate::table_cmd::TableCellEditStart::NoCell
        {
            return Some(self.focus_cmd_input());
        }
        // A constraint dimension edits its parameter from the
        // command line, standing in for the reference's in-place
        // value editor.
        if let Some(prompt) = self.dynamic_dimension_value_command(i, handle) {
            use crate::command::CadCommand;
            self.command_line.push_info(&prompt.prompt());
            self.tabs[i].active_cmd = Some(Box::new(prompt));
            return Some(Task::none());
        }
        // Any text-bearing entity opens its in-place editor
        // (plain box or rich MText editor, per type). A
        // Leader resolves to the entity it annotates.
        let is_editable_text = self.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .is_some_and(|e| {
                crate::app::text_inline::read_text_field(e).is_some()
                    || matches!(e, AcadEntityType::Leader(_))
            });
        if is_editable_text {
            return Some(self.begin_text_edit(handle));
        }
        // A hatch starts HATCHEDIT on itself; selected, the
        // command skips its pick. (The reference program's
        // default double-click action for a hatch is Quick
        // Properties, but Properties already follows a single
        // click here, so the double-click edits.)
        // A polyline starts PEDIT the same way (#4322).
        let edit_command = match self.tabs[i].scene.session.document.get_entity(handle) {
            Some(AcadEntityType::Hatch(_)) => Some("HATCHEDIT"),
            Some(AcadEntityType::LwPolyline(_) | AcadEntityType::Polyline2D(_)) => Some("PEDIT"),
            _ => None,
        };
        if let Some(command) = edit_command {
            self.tabs[i].scene.session.deselect_all();
            self.tabs[i].scene.select_entity(handle, true);
            self.tabs[i].selected_handle = Some(handle);
            self.refresh_properties();
            return Some(self.dispatch_command(command));
        }
        // A review note opens its own dialog, whatever the attribute
        // double-click option says: its attributes are its conversation.
        if self.tabs[i].active_block_edit.is_none() && self.review_note_insert(i, handle).is_some()
        {
            self.tabs[i].scene.session.deselect_all();
            self.tabs[i].scene.select_entity(handle, true);
            self.tabs[i].selected_handle = Some(handle);
            self.refresh_properties();
            self.open_review_note(crate::ui::window::review_note::ReviewNoteTarget::Existing(
                handle,
            ));
            return Some(Task::none());
        }
        // Double-clicking a block with attributes opens the
        // attribute editor (edit its values). For blocks without
        // attributes, Options > Drawing chooses BEDIT (default)
        // or in-place REFEDIT. (#136, #192, #261)
        let insert_has_attrs = matches!(
            self.tabs[i].scene.session.document.get_entity(handle),
            Some(AcadEntityType::Insert(ins)) if !ins.attributes.is_empty()
        );
        if insert_has_attrs
            && self.prefs.double_click_block_attedit
            && self.tabs[i].active_block_edit.is_none()
        {
            let open = Task::done(Message::Attr(AttrMsg::EditorOpen(handle)));
            // The list opens on the attribute that was double-clicked (#4518).
            return Some(match self.attr_row_near(i, handle, click_world) {
                Some(row) => open.chain(Task::done(Message::Attr(AttrMsg::EditorSelect(row)))),
                None => open,
            });
        }
        let is_insert = matches!(
            self.tabs[i].scene.session.document.get_entity(handle),
            Some(AcadEntityType::Insert(_))
        );
        if is_insert && self.tabs[i].refedit_session.is_none() {
            if self.prefs.block_editor.locked && !self.prefs.double_click_block_refedit {
                self.tabs[i].scene.session.deselect_all();
                self.tabs[i].scene.select_entity(handle, true);
                self.tabs[i].selected_handle = Some(handle);
                self.refresh_properties();
                return Some(self.dock_set_open(crate::ui::dock::PanelId::Properties, true));
            }
            let command = if self.prefs.double_click_block_refedit {
                "REFEDIT_BEGIN"
            } else {
                "BEDIT_BEGIN"
            };
            return Some(Task::done(Message::Command(format!(
                "{}:{}",
                command,
                handle.value()
            ))));
        }
        // The double-click resolved this entity and took none of the
        // editors above: no command started and no table cell was edited,
        // the double-click's own result stays untouched. The plugins are
        // told the entity was activated (best-effort, never merged or
        // dropped between qualifying double-clicks), so one of them can
        // open its own editor for it: the kind id is the registry's id of
        // the object (`unknown` when the registry holds no kind for it).
        #[cfg(not(target_arch = "wasm32"))]
        {
            let kind = crate::plugin::reads::kind_of_handle(
                &self.tabs[i].scene.session.document,
                handle,
            )
            .map(|kind| kind.id.to_owned())
            .unwrap_or_else(|| "unknown".to_owned());
            crate::plugin::v4_support::publish_entity_activated(self.tabs[i].id, handle, kind);
        }
        None
    }

    /// Remove cursor-derived highlights and cancel a queued rollover pick before
    /// moving the camera. A later idle cursor move re-arms hover normally.
    pub(in crate::app) fn clear_navigation_hover(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        self.tabs[i].scene.set_hover_highlight(None);
        self.pointer_pulses.hover_dwell = None;
        self.snap_ui.snap_dwell = None;
        self.constraint_ui.constraint_glyph_tooltip = None;
        self.grip_edit.grip_hover = None;
        self.ucs_icon_ui.ucs_icon_hover = false;
    }

    /// Queue a fresh rollover pick at the stationary cursor after camera motion
    /// ends. Repeated wheel events replace this timestamp, so the pick runs only
    /// after the final zoom step settles.
    /// Keep the command-move snap throttle armed after a point click has
    /// already resolved the exact snap at that button position.
    pub(in crate::app) fn arm_resolved_command_snap_dwell(&mut self, i: usize, point: iced::Point) {
        let point_pick_pending = self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            !command.needs_entity_pick()
                && !command.object_point_pick().is_some_and(|c| c.needs_structure_point_pick())
                && !command.tangent_input().is_some_and(|c| c.needs_tangent_pick())
                && !command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())
        });
        if point_pick_pending {
            self.snap_ui.snap_dwell = Some(crate::app::SnapDwell {
                last_move_at: Instant::now(),
                last_preview_snap_at: Instant::now(),
                preview_snap_interval: crate::app::SnapDwell::sample_interval(std::time::Duration::ZERO),
                point,
                tab: i,
                preview_dirty: false,
                snap_resolved: true,
                full_snap_due: Instant::now()
                    + std::time::Duration::from_millis(crate::app::SNAP_MOVING_MS),
            });
        }
    }

}

impl OpenCADStudio {
    /// The attribute editor row (editable attributes, in order) whose text
    /// lies nearest `click`: each text is taken as its baseline run from the
    /// insertion point, about 0.7 of a height per character, at mid height.
    fn attr_row_near(&self, i: usize, handle: document::Handle, click: glam::DVec3) -> Option<usize> {
        let doc = &self.tabs[i].scene.session.document;
        let Some(AcadEntityType::Insert(ins)) = doc.get_entity(handle) else {
            return None;
        };
        let meta = crate::app::update::command::block_attr_meta(doc, &ins.block_name);
        let distance = |a: &document::entities::AttributeEntity| {
            let (sin, cos) = a.rotation.sin_cos();
            let dx = click.x - a.insertion_point.x;
            let dy = click.y - a.insertion_point.y;
            let along = dx * cos + dy * sin;
            let across = -dx * sin + dy * cos - 0.5 * a.height;
            let chars = a.get_value().chars().count().max(1) as f64;
            let run = 0.7 * a.height * a.width_factor.abs().max(0.01) * chars;
            let off = (along - along.clamp(0.0, run)).abs();
            off.hypot(across)
        };
        ins.attributes
            .iter()
            .filter(|a| {
                !(a.flags.constant || meta.get(&a.tag).is_some_and(|m| m.constant))
            })
            .enumerate()
            .min_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b)))
            .map(|(row, _)| row)
    }
}
