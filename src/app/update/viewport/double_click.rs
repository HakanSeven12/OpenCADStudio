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

        // A paper entity drawn over the viewport, and the viewport's own
        // border, have an action of their own.
        let bounds = iced::Rectangle::with_size(iced::Size::new(canvas.0, canvas.1));
        if let Some(editor) = self.double_click_edit(i, p, &None, bounds) {
            return Some(editor);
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

    /// What a double-click on an object does: the command its kind has in
    /// the customization file ([`crate::ui::cui::mouse`]). `None` when
    /// nothing under the cursor has an action. Shared by model space, paper
    /// space and a viewport's model space, which picks through the
    /// viewport's own view.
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
        // Locked layer: double-click must not open any editor
        // (text / attribute / in-place block edit).
        if let Some(layer) = self.tabs[i].scene.session.locked_layer_name(handle) {
            // A locked frame layer still permits entering its viewport.
            if matches!(
                self.tabs[i].scene.session.document.get_entity(handle),
                Some(AcadEntityType::Viewport(_))
            ) {
                return None;
            }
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
        // A constraint dimension edits its parameter from the
        // command line, standing in for the reference's in-place
        // value editor.
        if let Some(prompt) = self.dynamic_dimension_value_command(i, handle) {
            use crate::command::CadCommand;
            self.command_line.push_info(&prompt.prompt());
            self.tabs[i].active_cmd = Some(Box::new(prompt));
            return Some(Task::none());
        }
        self.run_double_click(i, handle, click_world)
    }

    /// The kind of object `handle` is, as a double-click action names it:
    /// that of its right-click menu, told apart further, or the DXF name of
    /// one OCS does not list.
    fn double_click_kind(&self, i: usize, handle: document::Handle) -> Option<&str> {
        use crate::app::update::context_menu::{array_kind, object_kind};
        let scene = &self.tabs[i].scene;
        let doc = &scene.session.document;
        let entity = doc.get_entity(handle)?;
        // A parts list and its balloons are edited together, in the list's
        // window: what is typed in a cell would not last.
        if crate::app::commands::listed_viewport(scene, handle).is_some() {
            return Some("LISTED_VIEWPORT");
        }
        let dynamic = || doc.dynamic_definition_for_insert(handle).is_some();
        let kind = object_kind(doc, entity);
        Some(match kind {
            // A review note's attributes are its conversation.
            "BLOCKREF" | "ATTBLOCKREF"
                if self.tabs[i].active_block_edit.is_none()
                    && self.review_note_insert(i, handle).is_some() =>
            {
                "REVIEWNOTE"
            }
            "BLOCKREF" => match array_kind(doc, handle) {
                Some(array) => array,
                None if dynamic() => "DYNBLOCKREF",
                None => kind,
            },
            "ATTBLOCKREF" if dynamic() => "ATTDYNBLOCKREF",
            "ACAD_TABLE" if ocs_session::keynotes::is_legend(entity.common()) => "KEYNOTE_LEGEND",
            _ if crate::app::commands::composite_surface::is_composite(scene, handle) => {
                "COMPOSITE_SURFACE"
            }
            "ENTITY" => match entity {
                AcadEntityType::Unknown(unknown) => &unknown.dxf_name,
                AcadEntityType::Extended(extended) => match &extended.data {
                    document::entities::ExtendedEntityData::Civil(civil) => &civil.dxf_name,
                    _ => kind,
                },
                _ => kind,
            },
            kind => kind,
        })
    }

    /// Run the double-click action of `handle`'s kind, the object selected.
    /// The commands that edit one object start on it, at the point clicked;
    /// any other runs as from a menu.
    fn run_double_click(
        &mut self,
        i: usize,
        handle: document::Handle,
        at: glam::DVec3,
    ) -> Option<Task<Message>> {
        let kind = self.double_click_kind(i, handle)?;
        let cui = self.cui.resolved();
        let macro_of = |kind: &str| {
            let action = cui.double_click_for(kind)?;
            let command = cui.command(&action.command);
            Some(
                command
                    .map(|command| command.macro_.clone())
                    .unwrap_or_default(),
            )
        };
        let verb_of =
            |macro_: &str| crate::app::shortcuts::macro_action(macro_).unwrap_or_default();
        let Some(mut macro_) = macro_of(kind) else {
            self.tell_activated(i, handle);
            return None;
        };
        let mut verb = verb_of(&macro_);
        // In the block editor the attributes of a nested block are not
        // there to fill in: it opens as one without.
        if verb == "EATTEDIT" && self.tabs[i].active_block_edit.is_some() {
            macro_ = macro_of("BLOCKREF").unwrap_or_default();
            verb = verb_of(&macro_);
        }
        let entity = self.tabs[i].scene.session.document.get_entity(handle)?;
        let is_insert = matches!(entity, AcadEntityType::Insert(_));
        let is_table = matches!(entity, AcadEntityType::Table(_));
        let is_viewport = matches!(entity, AcadEntityType::Viewport(_));
        let is_text = crate::app::text_inline::read_text_field(entity).is_some()
            || matches!(entity, AcadEntityType::Leader(_));
        let has_attributes =
            matches!(entity, AcadEntityType::Insert(insert) if !insert.attributes.is_empty());
        match verb.as_str() {
            // Do nothing.
            _ if macro_.trim().is_empty() => {
                self.tell_activated(i, handle);
                return Some(Task::none());
            }
            "TABLEDIT" if is_table => {
                // A cell that is locked shows as the one in hand, without
                // an editor; a click beside the cells is on no object.
                let start = self.begin_table_cell_edit(i, handle, at);
                if start == crate::modules::annotate::table_cmd::TableCellEditStart::NoCell {
                    self.tell_activated(i, handle);
                    return None;
                }
                return Some(self.focus_cmd_input());
            }
            // The in-place editor (plain box or rich MText editor, per
            // type). A Leader resolves to the entity it annotates.
            "DDEDIT" | "TEXTEDIT" | "TEDIT" if is_text => {
                return Some(self.begin_text_edit(handle));
            }
            "EATTEDIT" if has_attributes => {
                let open = Task::done(Message::Attr(AttrMsg::EditorOpen(handle)));
                // The list opens on the attribute that was double-clicked (#4518).
                return Some(match self.attr_row_near(i, handle, at) {
                    Some(row) => open.chain(Task::done(Message::Attr(AttrMsg::EditorSelect(row)))),
                    None => open,
                });
            }
            // One block at a time is edited in place.
            "BEDIT" | "REFEDIT" if is_insert && self.tabs[i].refedit_session.is_some() => {
                self.tell_activated(i, handle);
                return None;
            }
            "BEDIT" if is_insert && !self.prefs.block_editor.locked => {
                return Some(Task::done(Message::Command(format!(
                    "BEDIT_BEGIN:{}",
                    handle.value()
                ))));
            }
            "REFEDIT" if is_insert => {
                return Some(Task::done(Message::Command(format!(
                    "REFEDIT_BEGIN:{}",
                    handle.value()
                ))));
            }
            // An embedded document opens in its own program.
            #[cfg(not(target_arch = "wasm32"))]
            "OLEOPEN" => {
                if let Some(task) = self.ask_open_ole_package(i, handle) {
                    return Some(task);
                }
            }
            "PARTSLISTEDIT" => {
                let viewport = crate::app::commands::listed_viewport(&self.tabs[i].scene, handle);
                if let Some(viewport) = viewport {
                    let line = format!("_PARTSLISTFOR PARTSLISTEDIT {:X}", viewport.value());
                    return Some(self.dispatch_command(&line));
                }
            }
            "VPMAX" if is_viewport => {
                return crate::app::commands::view::maximize_viewport(self, i, Some(handle));
            }
            _ => {}
        }
        if verb == "PROPERTIES" {
            // Two quick Shift-clicks only change what is selected.
            if self.keys.shift_down {
                self.tell_activated(i, handle);
                return None;
            }
            // The palette shows all that is selected: the object joins it.
            self.tabs[i].scene.select_entity(handle, false);
        } else {
            self.tabs[i].scene.session.deselect_all();
            self.tabs[i].scene.select_entity(handle, true);
        }
        self.tabs[i].selected_handle = Some(handle);
        self.refresh_properties();
        Some(match verb.as_str() {
            "REVIEWNOTE" if self.review_note_insert(i, handle).is_some() => {
                self.open_review_note(crate::ui::window::review_note::ReviewNoteTarget::Existing(
                    handle,
                ));
                Task::none()
            }
            // The command shows and hides the palette; a double-click only
            // shows it. A locked block editor (BLOCKEDITLOCK) too.
            "PROPERTIES" | "BEDIT" if verb == "PROPERTIES" || is_insert => {
                self.tell_activated(i, handle);
                self.dock_set_open(crate::ui::dock::PanelId::Properties, true)
            }
            // For this object, whatever the setting says.
            "QUICKPROPERTIES" => {
                self.tell_activated(i, handle);
                self.quick_properties_anchor = self.tabs[i].last_cursor_screen;
                self.quick_properties_for = Some((self.tabs[i].id, handle));
                Task::none()
            }
            _ => self.update(Message::MenuCommand(macro_)),
        })
    }

    /// Tell the plugins the entity was activated by a double-click that
    /// started no editor (best-effort, never merged or dropped between
    /// qualifying double-clicks), so one of them can open its own for it:
    /// the kind id is the registry's id of the object (`unknown` when the
    /// registry holds no kind for it).
    fn tell_activated(&self, i: usize, handle: document::Handle) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let kind =
                crate::plugin::reads::kind_of_handle(&self.tabs[i].scene.session.document, handle)
                    .map(|kind| kind.id.to_owned())
                    .unwrap_or_else(|| "unknown".to_owned());
            crate::plugin::v4_support::publish_entity_activated(self.tabs[i].id, handle, kind);
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (i, handle);
    }

    /// Whether Quick Properties shows in drawing `i`: always when it is
    /// switched on, else for the one object a double-click opened it for,
    /// while that is what is selected.
    pub(in crate::app) fn quick_properties_shown(&self, i: usize) -> bool {
        self.prefs.quick_properties
            || self.quick_properties_for.is_some_and(|(tab, handle)| {
                let tab_now = &self.tabs[i];
                let selected = &tab_now.scene.session.selection_set.selected;
                tab_now.id == tab && selected.len() == 1 && selected.contains(&handle)
            })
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
