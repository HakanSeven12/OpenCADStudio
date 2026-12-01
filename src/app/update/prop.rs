//! How the application handles `PropMsg`, the messages of `crate::ui::properties`.

use super::*;
use crate::ui::window::parameters_manager::ParametersMsg;
use crate::ui::window::layers::LayerMsg;
use crate::ui::properties::PropMsg;
use crate::ui::messages::StyleRenameMsg;

impl OpenCADStudio {
    pub(super) fn update_prop(&mut self, msg: PropMsg) -> Task<Message> {
        // A property action arriving before the redraw must use the new selection.
        if self.pointer_pulses.properties_refresh_pending == Some(self.active_tab) {
            self.refresh_properties();
        }
        match msg {
            PropMsg::HyperlinkOpen => {
                let i = self.active_tab;
                self.hyperlink_dialog.hyperlink_editor_block = None;
                let handles = self.property_target_handles(i);
                if handles.is_empty() && self.open_block_property_hyperlink(i) {
                    return Task::none();
                }
                if handles.is_empty() {
                    return Task::none();
                }
                self.open_hyperlink_dialog(i, handles);
                Task::none()
            }
            PropMsg::SelectionGroupChanged(group) => {
                self.tabs[self.active_tab].properties.selected_group = Some(group);
                self.refresh_properties();
                Task::none()
            }
            PropMsg::LayerChanged(layer) => {
                let i = self.active_tab;
                let handles = self.property_target_handles(i);
                if handles.is_empty() {
                    let task = self.on_ribbon_layer_changed(layer);
                    self.refresh_properties();
                    return task;
                }
                self.apply_property_op(i, "CHPROP", &handles, |app, handle| {
                    let document = &mut app.tabs[i].scene.session.document;
                    let layer_handle = document
                        .layers
                        .get(&layer)
                        .map(|entry| entry.handle)
                        .filter(|handle| !handle.is_null());
                    if let Some(entity) = document.get_entity_mut(handle) {
                        crate::scene::view::dispatch::apply_common_prop(entity, "layer", &layer);
                        if entity.common().layer == layer {
                            entity.common_mut().layer_handle = layer_handle;
                        }
                    }
                });
                Task::none()
            }
            PropMsg::ColorChanged(color) => self.set_property_color(color, None),
            PropMsg::LwChanged(lw) => {
                let i = self.active_tab;
                let handles = self.property_target_handles(i);
                if handles.is_empty() {
                    let task = self.on_ribbon_lineweight_changed(lw);
                    self.refresh_properties();
                    return task;
                }
                self.apply_appearance_property_op(i, &handles, |app, handle| {
                    if let Some(entity) = app.tabs[i].scene.session.document.get_entity_mut(handle) {
                        crate::scene::view::dispatch::apply_line_weight(entity, lw);
                    }
                });
                Task::none()
            }
            PropMsg::FieldLwChanged { field, value } => {
                let i = self.active_tab;
                let handles = self.property_target_handles(i);
                if field == "tbl_cell_border_lw" {
                    let cells = self.picked_cell_positions(i);
                    self.apply_property_op(i, "TABLE CELL BORDER", &handles, |app, handle| {
                        use crate::entities::table::TableCellBordersExt;
                        if let Some(document::EntityType::Table(table)) =
                            app.tabs[i].scene.session.document.get_entity_mut(handle)
                        {
                            for &(row, column) in &cells {
                                table.edit_cell_borders(row, column, |border| {
                                    border.line_weight = value;
                                    document::entities::table::BorderPropertyFlags::LINE_WEIGHT
                                });
                            }
                            table.block_record_handle = None;
                        }
                    });
                    return Task::none();
                }
                self.apply_property_op(i, "CHPROP", &handles, |app, handle| {
                    if let Some(document::EntityType::MultiLeader(leader)) =
                        app.tabs[i].scene.session.document.get_entity_mut(handle)
                    {
                        if field == "line_weight" {
                            leader.line_weight = value;
                            leader.property_override_flags.insert(
                                document::entities::MultiLeaderPropertyOverrideFlags::LEADER_LINE_WEIGHT,
                            );
                            for root in &mut leader.context.leader_roots {
                                for line in &mut root.lines {
                                    line.line_weight = value;
                                    line.override_flags.insert(
                                        document::entities::LeaderLinePropertyOverrideFlags::LINE_WEIGHT,
                                    );
                                }
                            }
                        }
                    }
                });
                Task::none()
            }
            PropMsg::LinetypeChanged(lt) => {
                let i = self.active_tab;
                let handles = self.property_target_handles(i);
                if handles.is_empty() {
                    let task = self.on_ribbon_linetype_changed(lt);
                    self.refresh_properties();
                    return task;
                }
                let mut catalog_checked = false;
                self.apply_property_op(i, "CHPROP", &handles, |app, handle| {
                    if !catalog_checked {
                        catalog_checked = true;
                        let _ = app.ensure_tab_catalog_linetype(i, &lt);
                    }
                    if let Some(entity) = app.tabs[i].scene.session.document.get_entity_mut(handle) {
                        crate::scene::view::dispatch::apply_common_prop(entity, "linetype", &lt);
                    }
                });
                Task::none()
            }
            PropMsg::HatchPatternChanged(name) => {
                let panel = &mut self.tabs[self.active_tab].properties;
                panel.hatch_pattern_picker_open = false;
                panel.hatch_pattern_search.clear();
                self.on_prop_hatch_pattern_changed(name)
            }
            PropMsg::HatchPatternPickerToggle(current) => {
                let panel = &mut self.tabs[self.active_tab].properties;
                let opening = !panel.hatch_pattern_picker_open;
                if opening {
                    panel.close_popups();
                    panel.hatch_pattern_focus = crate::ui::properties::filtered_hatch_patterns("")
                        .iter()
                        .position(|entry| entry.name.eq_ignore_ascii_case(&current))
                        .unwrap_or(0);
                }
                panel.hatch_pattern_picker_open = opening;
                if opening {
                    self.block_dialogs.block_picker_dismissed = false;
                    return iced::widget::operation::focus(iced::widget::Id::new(
                        "hatch-pattern-search",
                    ));
                }
                panel.hatch_pattern_search.clear();
                panel.hatch_pattern_focus = 0;
                Task::none()
            }
            PropMsg::HatchPatternSearchChanged(search) => {
                let panel = &mut self.tabs[self.active_tab].properties;
                panel.hatch_pattern_search = search;
                panel.hatch_pattern_focus = 0;
                Task::none()
            }
            PropMsg::HatchPatternFocus(index) => {
                let panel = &mut self.tabs[self.active_tab].properties;
                let len =
                    crate::ui::properties::filtered_hatch_patterns(&panel.hatch_pattern_search)
                        .len();
                if index < len {
                    panel.hatch_pattern_focus = index;
                }
                Task::none()
            }
            PropMsg::HatchPatternNavigate(delta) => {
                if let Some(editor) = self.palettes.graphic_attributes.hatch_editor.as_mut() {
                    let len = crate::ui::properties::filtered_hatch_patterns(&editor.search).len();
                    if len > 0 {
                        editor.focus = (editor.focus as isize + delta as isize)
                            .rem_euclid(len as isize)
                            as usize;
                    }
                    return Task::none();
                }
                let panel = &mut self.tabs[self.active_tab].properties;
                let len =
                    crate::ui::properties::filtered_hatch_patterns(&panel.hatch_pattern_search)
                        .len();
                if len > 0 {
                    panel.hatch_pattern_focus =
                        (panel.hatch_pattern_focus as isize + delta as isize)
                            .rem_euclid(len as isize) as usize;
                }
                Task::none()
            }
            PropMsg::HatchPatternConfirm => {
                let panel = &self.tabs[self.active_tab].properties;
                let name =
                    crate::ui::properties::filtered_hatch_patterns(&panel.hatch_pattern_search)
                        .get(panel.hatch_pattern_focus)
                        .map(|entry| entry.name.clone());
                if let Some(name) = name {
                    self.update(Message::Prop(PropMsg::HatchPatternChanged(name)))
                } else {
                    Task::none()
                }
            }
            PropMsg::BoolToggle(field) => {
                if field == "authoring_show_properties" {
                    return self.commit_authoring_metadata(field);
                }
                if field == "authoring_action_base_dependent" {
                    return self.commit_authoring_action_base(field);
                }
                if field == "authoring_chain_actions" {
                    return self.toggle_authoring_chain_actions();
                }
                if field.starts_with("authoring_set_") && field.ends_with("_enabled") {
                    return self.toggle_authoring_value_set_flag(field);
                }
                let i = self.active_tab;
                let handles = self.property_target_handles(i);
                if crate::app::properties::field_moves_geometry(field)
                    && self.any_entity_is_fixed(i, &handles)
                {
                    self.command_line
                        .push_error(crate::app::properties::HELD_BY_FIXED);
                    return Task::none();
                }
                if !handles.is_empty() {
                    self.apply_property_op(i, "CHPROP", &handles, |app, handle| {
                        match field {
                            // Per-object annotative toggle: MTEXT/MULTILEADER carry
                            // a native flag; single-line TEXT is annotative purely
                            // by the presence of a per-object context. A doc-aware
                            // toggle so turning it on synthesizes a real per-scale
                            // representation and turning it off removes it (not just
                            // the flag).
                            "is_annotative" | "enable_annotation_scale" | "annotative_ctx" => {
                                let doc = &app.tabs[i].scene.session.document;
                                let cur = match doc.get_entity(handle) {
                                    Some(document::EntityType::MText(t)) => t.is_annotative,
                                    Some(document::EntityType::MultiLeader(m)) => {
                                        m.enable_annotation_scale
                                    }
                                    // TEXT (and any other context-only type): its
                                    // annotative state is whether a context exists.
                                    Some(e) => crate::scene::annotative::is_annotative(doc, e),
                                    None => return,
                                };
                                crate::scene::annotative::set_entity_annotative(
                                    &mut app.tabs[i].scene.session.document,
                                    handle,
                                    !cur,
                                );
                                // Turning it on also gives the object a real
                                // per-scale representation at the current
                                // annotation scale (not just the native flag),
                                // so it interoperates as a genuine annotative
                                // object. Off is handled inside set_entity_*.
                                if !cur {
                                    if let Some(sh) =
                                        app.tabs[i].scene.creation_annotation_scale_handle()
                                    {
                                        crate::scene::annotative::create_annotation_context(
                                            &mut app.tabs[i].scene.session.document,
                                            handle,
                                            sh,
                                        );
                                    }
                                }
                            }
                            "invisible" => {
                                if let Some(entity) =
                                    app.tabs[i].scene.session.document.get_entity_mut(handle)
                                {
                                    crate::scene::view::dispatch::toggle_invisible(entity);
                                }
                            }
                            // Uniform-scale checkbox on a block reference
                            // (#427): checking collapses Y/Z onto X; unchecking
                            // only switches the panel to per-axis rows.
                            "ins_uniform" => {
                                let scales = match app.tabs[i].scene.session.document.get_entity(handle) {
                                    Some(document::EntityType::Insert(ins)) => {
                                        Some((ins.x_scale(), ins.y_scale(), ins.z_scale()))
                                    }
                                    _ => None,
                                };
                                let Some((sx, sy, sz)) = scales else { return };
                                let eq = (sx - sy).abs() < 1e-12 && (sx - sz).abs() < 1e-12;
                                let checked =
                                    eq && !app.tabs[i].props_asym_scale.contains(&handle.value());
                                if checked {
                                    app.tabs[i].props_asym_scale.insert(handle.value());
                                } else {
                                    app.tabs[i].props_asym_scale.remove(&handle.value());
                                    if let Some(document::EntityType::Insert(ins)) =
                                        app.tabs[i].scene.session.document.get_entity_mut(handle)
                                    {
                                        ins.set_y_scale(sx);
                                        ins.set_z_scale(sx);
                                    }
                                }
                            }
                            "tbl_title_suppressed" | "tbl_header_suppressed" => {
                                let next = {
                                    let document = &app.tabs[i].scene.session.document;
                                    let Some(document::EntityType::Table(table)) =
                                        document.get_entity(handle)
                                    else {
                                        return;
                                    };
                                    let table_style =
                                        table.table_style_handle.and_then(|style_handle| {
                                            document.objects.get(&style_handle).and_then(|object| {
                                                match object {
                                                    document::objects::ObjectType::TableStyle(
                                                        style,
                                                    ) => Some(style),
                                                    _ => None,
                                                }
                                            })
                                        });
                                    let current = if field == "tbl_title_suppressed" {
                                        crate::entities::table::resolved_title_suppressed(
                                            table,
                                            table_style,
                                        )
                                    } else {
                                        crate::entities::table::resolved_header_suppressed(
                                            table,
                                            table_style,
                                        )
                                    };
                                    !current
                                };
                                if let Some(entity) =
                                    app.tabs[i].scene.session.document.get_entity_mut(handle)
                                {
                                    crate::scene::view::dispatch::apply_geom_prop(
                                        entity,
                                        field,
                                        if next { "true" } else { "false" },
                                    );
                                }
                            }
                            _ => {
                                if let Some(entity) =
                                    app.tabs[i].scene.session.document.get_entity_mut(handle)
                                {
                                    crate::scene::view::dispatch::apply_geom_prop(
                                        entity, field, "toggle",
                                    );
                                }
                            }
                        }
                        if field.starts_with("tbl_") {
                            if let Some(document::EntityType::Table(table)) =
                                app.tabs[i].scene.session.document.get_entity_mut(handle)
                            {
                                table.block_record_handle = None;
                            }
                        }
                    });
                }
                Task::none()
            }
            PropMsg::VertexStep(delta) => {
                let i = self.active_tab;
                let handles = self.property_target_handles(i);
                // Navigate the active vertex or table cell.
                let n = if handles.len() == 1 {
                    match self.tabs[i].scene.session.document.get_entity(handles[0]) {
                        Some(document::EntityType::LwPolyline(p)) => p.vertices.len(),
                        Some(document::EntityType::Polyline2D(p)) => {
                            crate::entities::polyline::polyline2d_frame_indices(p).len()
                        }
                        Some(document::EntityType::PolygonMesh(p)) => p.vertices.len(),
                        Some(document::EntityType::Face3D(face)) => {
                            if face.is_triangle() {
                                3
                            } else {
                                4
                            }
                        }
                        Some(document::EntityType::Polyline3D(p)) => {
                            crate::entities::polyline::polyline3d_control_vertex_count(p)
                        }
                        Some(document::EntityType::Table(table)) => {
                            table.row_count().saturating_mul(table.column_count())
                        }
                        _ => 0,
                    }
                } else {
                    0
                };
                if n > 0 {
                    let cur = self.tabs[i].properties.prop_vertex.min(n - 1) as i64;
                    // Wrap around so ◀ from the first vertex lands on the last.
                    let next = (cur + delta as i64).rem_euclid(n as i64) as usize;
                    self.tabs[i].properties.prop_vertex = next;
                    self.tabs[i].properties.prop_vertex_indicator_active = next != cur as usize;
                    crate::entities::table::set_prop_current_cell(next);
                    self.refresh_properties();
                }
                Task::none()
            }
            PropMsg::GeomChoiceChanged { field, value } => {
                // Picking a row closes the list it came from, whichever panel
                // rendered it.
                for tab in &mut self.tabs {
                    if tab
                        .properties
                        .open_choice
                        .is_some_and(|(open, _)| open == field)
                    {
                        tab.properties.open_choice = None;
                    }
                }
                self.on_prop_geom_choice_changed(field, value)
            }
            PropMsg::ChoiceToggle { field, quick } => {
                let panel = &mut self.tabs[self.active_tab].properties;
                let opening = panel.open_choice != Some((field, quick));
                if opening {
                    // One list at a time: another list left open behind this
                    // row would stack two overlays.
                    panel.close_popups();
                }
                panel.open_choice = if opening { Some((field, quick)) } else { None };
                self.block_dialogs.block_picker_dismissed = false;
                Task::none()
            }
            PropMsg::ChoiceDismiss { field, quick } => {
                for tab in &mut self.tabs {
                    if tab
                        .properties
                        .open_choice
                        .is_some_and(|open| open == (field, quick))
                    {
                        tab.properties.open_choice = None;
                    }
                }
                self.block_dialogs.block_picker_dismissed = true;
                Task::none()
            }
            PropMsg::GeomInput { field, value } => {
                self.tabs[self.active_tab]
                    .properties
                    .edit_buf
                    .insert(crate::ui::properties::FieldKey::Geom(field), value);
                Task::none()
            }
            PropMsg::GeomCommit(field) => self.on_prop_geom_commit(field),
            PropMsg::BlockInput { key, value } => {
                if self.block_property_target_is_current(key) {
                    self.tabs[self.active_tab]
                        .properties
                        .edit_buf
                        .insert(crate::ui::properties::FieldKey::BlockParameter(key), value);
                }
                Task::none()
            }
            PropMsg::BlockCommit(key) => self.commit_block_parameter_property(key, None),
            PropMsg::BlockChoice { key, index } => {
                for tab in &mut self.tabs {
                    if tab
                        .properties
                        .open_block_picker
                        .is_some_and(|(open, _)| open == key)
                    {
                        tab.properties.open_block_picker = None;
                    }
                }
                self.commit_block_parameter_property(key, Some(index))
            }
            PropMsg::BlockPickerToggle { key, quick } => {
                let panel = &mut self.tabs[self.active_tab].properties;
                if panel.open_block_picker == Some((key, quick)) {
                    panel.open_block_picker = None;
                } else {
                    panel.close_popups();
                    panel.open_block_picker = Some((key, quick));
                }
                self.block_dialogs.block_picker_dismissed = false;
                Task::none()
            }
            PropMsg::BlockPickerDismiss { key, quick } => {
                for tab in &mut self.tabs {
                    if tab
                        .properties
                        .open_block_picker
                        .is_some_and(|open| open == (key, quick))
                    {
                        tab.properties.open_block_picker = None;
                    }
                }
                self.block_dialogs.block_picker_dismissed = true;
                Task::none()
            }
            PropMsg::GroupToggle(key) => {
                let panel = &mut self.tabs[self.active_tab].properties;
                // A collapsed group can take the open list's row off screen.
                panel.open_block_picker = None;
                panel.open_choice = None;
                if !panel.expanded_groups.remove(&key) {
                    panel.expanded_groups.insert(key);
                }
                Task::none()
            }
            PropMsg::RowSelect(key) => {
                let i = self.active_tab;
                self.tabs[i].properties.selected_row = Some(key);
                Task::none()
            }
            PropMsg::SectionToggle(title) => {
                let sections = &mut self.collapsed_property_sections;
                if !sections.remove(&title) {
                    sections.insert(title);
                }
                // Keep already-built panels in other open documents in sync,
                // rather than waiting for each one to rebuild on selection.
                let sections = self.collapsed_property_sections.clone();
                for tab in &mut self.tabs {
                    tab.properties.collapsed_sections = sections.clone();
                    tab.properties.open_block_picker = None;
                    tab.properties.open_choice = None;
                }
                Task::none()
            }
            PropMsg::EditChoiceToggle(field) => {
                let panel = &mut self.tabs[self.active_tab].properties;
                let opening = panel.edit_choice_open != Some(field);
                if opening {
                    panel.close_popups();
                }
                panel.edit_choice_open = opening.then_some(field);
                if opening {
                    self.block_dialogs.block_picker_dismissed = false;
                    return iced::widget::operation::focus(
                        crate::ui::properties::prop_geom_field_id(field),
                    );
                }
                Task::none()
            }
            PropMsg::AttrInput { tag, value } => {
                self.tabs[self.active_tab]
                    .properties
                    .edit_buf
                    .insert(crate::ui::properties::attr_edit_key(&tag), value);
                Task::none()
            }
            PropMsg::AttrCommit(tag) => self.on_prop_attr_commit(tag),
            PropMsg::PluginParamInput { name, value } => {
                self.tabs[self.active_tab]
                    .properties
                    .edit_buf
                    .insert(crate::ui::properties::plugin_param_edit_key(&name), value);
                Task::none()
            }
            PropMsg::PluginParamCommit(name) => self.on_prop_plugin_param_commit(name),
            PropMsg::PointerPressed => {
                // A press anywhere ends typing in QuickCalc; its own
                // buttons set it again after their release.
                self.palettes.quick_calc.typing = false;
                let mut rename_blur = if self.tabs[self.active_tab].layers.editing.is_some() {
                    crate::ui::properties::focused_widget_task(|v0| Message::Layer(LayerMsg::RenameFocus(v0)))
                } else {
                    Task::none()
                };
                if self.tabs[self.active_tab]
                    .layers
                    .transparency_edit
                    .is_some()
                {
                    rename_blur = Task::batch([
                        rename_blur,
                        crate::ui::properties::focused_widget_task(|v0| Message::Layer(LayerMsg::TransparencyFocus(v0))),
                    ]);
                }
                if self.tabs[self.active_tab].layers.description_edit.is_some() {
                    rename_blur = Task::batch([
                        rename_blur,
                        crate::ui::properties::focused_widget_task(|v0| Message::Layer(LayerMsg::DescriptionFocus(v0))),
                    ]);
                }
                if self.style_manager.style_rename.is_some() {
                    rename_blur = Task::batch([
                        rename_blur,
                        crate::ui::properties::focused_widget_task(|v0| Message::StyleRename(StyleRenameMsg::Focus(v0))),
                    ]);
                }
                if self.tabs[self.active_tab]
                    .parameters_panel
                    .editing
                    .is_some()
                {
                    rename_blur = Task::batch([
                        rename_blur,
                        crate::ui::properties::focused_widget_task(|v0| Message::Parameters(ParametersMsg::ManagerFocus(v0))),
                    ]);
                }
                if !self.dock_panel_visible(crate::ui::dock::PanelId::Properties)
                    && !self.dock_panel_visible(crate::ui::dock::PanelId::GraphicAttributes)
                {
                    return rename_blur;
                }
                Task::batch([crate::ui::properties::sync_active_field_task(), rename_blur])
            }
            PropMsg::SyncActive(focused) => {
                // The field the focus left keeps what was typed into it.
                let left = self.tabs[self.active_tab]
                    .properties
                    .active_field
                    .clone()
                    .filter(|key| {
                        !crate::ui::properties::active_key_focused(Some(key), focused.as_ref())
                    });
                let commit = match left {
                    Some(key) => self.commit_prop_field(key),
                    None => Task::none(),
                };
                // The Graphic Attributes linetype scale field behaves like a
                // Properties field: the first click selects its value.
                let scale_field = iced::widget::Id::new(
                    crate::ui::window::graphic_attributes::LINETYPE_SCALE_FIELD,
                );
                if focused.as_ref() == Some(&scale_field) {
                    if !std::mem::replace(&mut self.palettes.graphic_attributes.linetype_scale_focused, true)
                    {
                        return Task::batch([
                            commit,
                            iced::widget::operation::select_all(scale_field),
                        ]);
                    }
                    return commit;
                }
                self.palettes.graphic_attributes.linetype_scale_focused = false;
                self.palettes.graphic_attributes.linetype_scale_input = None;
                let panel = &mut self.tabs[self.active_tab].properties;
                if let Some(id) = focused.as_ref() {
                    if let Some(key) = panel.prop_field_key_for_id(id) {
                        let changed = panel.active_field.as_ref() != Some(&key);
                        panel.active_field = Some(key);
                        // Only select the whole value when focus landed on a
                        // field that wasn't already the active one; re-focusing
                        // the same field (or sweeping after a click elsewhere
                        // left its focus in place) must keep caret placement.
                        if changed {
                            return Task::batch([
                                commit,
                                iced::widget::operation::select_all(id.clone()),
                            ]);
                        }
                        return commit;
                    }
                }
                if !crate::ui::properties::active_key_focused(
                    panel.active_field.as_ref(),
                    focused.as_ref(),
                ) {
                    panel.active_field = None;
                }
                commit
            }
            PropMsg::PickerSurface(quick, message) => {
                let task = self.update(*message);
                let i = self.active_tab;
                self.tabs[i].properties.picker_in_quick = quick;
                task
            }
            PropMsg::ColorPickerToggle => {
                let panel = &mut self.tabs[self.active_tab].properties;
                let opening = !panel.color_picker_open;
                if opening {
                    panel.close_popups();
                }
                panel.color_picker_open = opening;
                if opening {
                    self.block_dialogs.block_picker_dismissed = false;
                }
                Task::none()
            }
            PropMsg::BgColorPickerToggle => {
                let panel = &mut self.tabs[self.active_tab].properties;
                let opening = !panel.bg_color_picker_open;
                if opening {
                    panel.close_popups();
                }
                panel.bg_color_picker_open = opening;
                if opening {
                    self.block_dialogs.block_picker_dismissed = false;
                }
                Task::none()
            }
            PropMsg::BgColorChanged(color) => {
                let i = self.active_tab;
                let handles = self.property_target_handles(i);
                if !handles.is_empty() {
                    self.apply_property_op(i, "CHPROP", &handles, |app, handle| {
                        match app.tabs[i].scene.session.document.get_entity_mut(handle) {
                            // None turns the background mask off.
                            Some(document::EntityType::MText(m))
                                if color == document::types::Color::None =>
                            {
                                m.background_fill_flags &= !0x03;
                            }
                            Some(document::EntityType::MText(m)) => {
                                m.background_color = color;
                                // Picking a colour turns the background on in Fill
                                // mode (specific colour), preserving the frame bit.
                                m.background_fill_flags = (m.background_fill_flags & !0x02) | 0x01;
                            }
                            Some(document::EntityType::Hatch(h)) => {
                                if color == document::types::Color::None {
                                    crate::entities::hatch::clear_background_color(h);
                                } else {
                                    crate::entities::hatch::set_background_color(h, &color);
                                }
                            }
                            _ => {}
                        }
                    });
                    self.tabs[i].properties.bg_color_picker_open = false;
                }
                Task::none()
            }
            PropMsg::ColorFieldToggle(field) => {
                let i = self.active_tab;
                let p = &mut self.tabs[i].properties;
                if p.open_color_field.as_deref() == Some(field.as_str()) {
                    p.open_color_field = None;
                } else {
                    p.close_popups();
                    p.open_color_field = Some(field);
                    self.block_dialogs.block_picker_dismissed = false;
                }
                Task::none()
            }
            PropMsg::ColorFieldChanged { field, color } => {
                let i = self.active_tab;
                let handles = self.property_target_handles(i);
                if field == "indicator_fill_color" {
                    self.apply_property_op(i, "CHPROP", &handles, |app, handle| {
                        if let Some(document::EntityType::Extended(extended)) =
                            app.tabs[i].scene.session.document.get_entity_mut(handle)
                        {
                            if let document::entities::ExtendedEntityData::SectionObject(data) =
                                &mut extended.data
                            {
                                data.indicator_color = color;
                            }
                        }
                    });
                    self.tabs[i].properties.open_color_field = None;
                    return Task::none();
                }
                // Dim-line colour override (Leader / Dimension): write it as an
                // ACAD_DSTYLE code-176 override (an ACI index) so it round-trips
                // through DWG and DXF. RGB picks collapse to the nearest ACI, in
                // line with the rest of the dim-colour stack (index-only through
                // the file layer). Guarded to leaders / dimensions so a mixed
                // selection can't stamp the override onto other entities.
                if matches!(
                    field.as_str(),
                    "dim_line_color"
                        | "dim_ext_line_color"
                        | "dim_text_color"
                        | "dim_text_fill_color"
                ) {
                    let fill_mode = (field == "dim_text_fill_color").then_some(match color {
                        document::types::Color::None => 0,
                        document::types::Color::ByBlock => 1,
                        _ => 2,
                    });
                    let aci = color.approximate_index();
                    let code = match field.as_str() {
                        "dim_ext_line_color" => crate::entities::dim_override::DIMCLRE,
                        "dim_text_color" => crate::entities::dim_override::DIMCLRT,
                        "dim_text_fill_color" => crate::entities::dim_override::DIMTFILLCLR,
                        _ => crate::entities::dim_override::DIMCLRD,
                    };
                    let targets: Vec<document::Handle> = handles
                        .iter()
                        .copied()
                        .filter(|&h| {
                            matches!(
                                self.tabs[i].scene.session.document.get_entity(h),
                                Some(document::EntityType::Leader(_))
                                    | Some(document::EntityType::Dimension(_))
                            )
                        })
                        .collect();
                    if !targets.is_empty() {
                        self.apply_property_op(i, "CHPROP", &targets, |app, handle| {
                            if field == "dim_text_fill_color" {
                                crate::entities::dim_override::set(
                                    &mut app.tabs[i].scene.session.document,
                                    handle,
                                    crate::entities::dim_override::DIMTFILL,
                                    Some(document::xdata::XDataValue::Integer16(
                                        fill_mode.unwrap_or(2),
                                    )),
                                );
                                if fill_mode != Some(2) {
                                    return;
                                }
                            }
                            crate::entities::dim_override::set(
                                &mut app.tabs[i].scene.session.document,
                                handle,
                                code,
                                Some(document::xdata::XDataValue::Integer16(aci)),
                            );
                        });
                        self.tabs[i].properties.open_color_field = None;
                    }
                    return Task::none();
                }
                if matches!(
                    field.as_str(),
                    "line_color" | "text_color" | "block_content_color" | "background_fill_color"
                ) {
                    self.apply_property_op(i, "CHPROP", &handles, |app, handle| {
                            if let Some(document::EntityType::MultiLeader(leader)) =
                                app.tabs[i].scene.session.document.get_entity_mut(handle)
                            {
                                match field.as_str() {
                                    "line_color" => {
                                        leader.line_color = color;
                                        leader.property_override_flags.insert(
                                            document::entities::MultiLeaderPropertyOverrideFlags::LINE_COLOR,
                                        );
                                        for root in &mut leader.context.leader_roots {
                                            for line in &mut root.lines {
                                                line.line_color = color;
                                                line.override_flags.insert(
                                                    document::entities::LeaderLinePropertyOverrideFlags::LINE_COLOR,
                                                );
                                            }
                                        }
                                    }
                                    "text_color" => {
                                        leader.text_color = color;
                                        leader.context.text_color = color;
                                        leader.property_override_flags.insert(
                                            document::entities::MultiLeaderPropertyOverrideFlags::TEXT_COLOR,
                                        );
                                    }
                                    "block_content_color" => {
                                        leader.block_content_color = color;
                                        leader.context.block_content_color = color;
                                        leader.property_override_flags.insert(
                                            document::entities::MultiLeaderPropertyOverrideFlags::BLOCK_CONTENT_COLOR,
                                        );
                                    }
                                    "background_fill_color" => {
                                        leader.context.background_fill_color = color;
                                    }
                                    _ => {}
                                }
                            }
                    });
                    self.tabs[i].properties.open_color_field = None;
                    return Task::none();
                }
                if matches!(
                    field.as_str(),
                    "tbl_cell_content_color" | "tbl_cell_background_color"
                ) {
                    let cells = self.picked_cell_positions(i);
                    if !handles.is_empty() {
                        self.apply_property_op(i, "TABLE CELL COLOR", &handles, |app, handle| {
                            let Some(document::EntityType::Table(table)) =
                                app.tabs[i].scene.session.document.get_entity_mut(handle)
                            else {
                                return;
                            };
                            for &(row, column) in &cells {
                            if let Some(cell) = table.cell_mut(row, column) {
                                use document::entities::table::CellStateFlags;
                                if cell.state.intersects(
                                    CellStateFlags::FORMAT_LOCKED
                                        | CellStateFlags::FORMAT_READ_ONLY,
                                ) {
                                    continue;
                                }
                                let style = cell.style.get_or_insert_with(Default::default);
                                if field == "tbl_cell_content_color" {
                                    style.content_color = color;
                                    style.property_flags.insert(
                                        document::entities::table::CellStylePropertyFlags::CONTENT_COLOR,
                                    );
                                    // The picture of a table that has no block name
                                    // is redrawn from the cell's content, which
                                    // takes its text colour from there, not from
                                    // the cell style.
                                    let flag = document::entities::table::CellStylePropertyFlags::CONTENT_COLOR
                                        .bits() as i32;
                                    for content in &mut cell.contents {
                                        content.color = color;
                                        content.format_override_flags |= flag;
                                    }
                                } else {
                                    style.background_color = color;
                                    style.fill_enabled = true;
                                    style.property_flags.insert(
                                        document::entities::table::CellStylePropertyFlags::BACKGROUND_COLOR,
                                    );
                                }
                            }
                            }
                            table.block_record_handle = None;
                        });
                        self.tabs[i].properties.open_color_field = None;
                    }
                    return Task::none();
                }
                if !handles.is_empty() {
                    let idx = if field == "gradient_color_2" { 1 } else { 0 };
                    self.apply_property_op(i, "CHPROP", &handles, |app, handle| {
                        if let Some(document::EntityType::Hatch(h)) =
                            app.tabs[i].scene.session.document.get_entity_mut(handle)
                        {
                            while h.gradient_color.colors.len() <= idx {
                                let value = if h.gradient_color.colors.is_empty() {
                                    0.0
                                } else {
                                    1.0
                                };
                                h.gradient_color.colors.push(
                                    document::entities::hatch::GradientColorEntry {
                                        value,
                                        color: document::types::Color::Index(7),
                                        ..Default::default()
                                    },
                                );
                            }
                            h.gradient_color.colors[idx].color = color;
                        }
                    });
                    // Rebuild hatch seeds so the gradient fill picks up the new
                    // colour (synced_hatch_models only patches the main colour).
                    self.tabs[i].scene.populate_hatches_from_document();
                    self.tabs[i].properties.open_color_field = None;
                }
                Task::none()
            }
            PropMsg::ColorPickerClose => {
                let i = self.active_tab;
                self.tabs[i].properties.color_picker_open = false;
                self.tabs[i].properties.hatch_pattern_picker_open = false;
                self.tabs[i].properties.hatch_pattern_search.clear();
                Task::none()
            }
            PropMsg::ParamInput {
                index,
                field,
                value,
            } => {
                self.tabs[self.active_tab]
                    .properties
                    .edit_buf
                    .insert(crate::ui::properties::FieldKey::Param(index, field), value);
                Task::none()
            }
            PropMsg::ParamCommit { index, field } => self.on_prop_param_commit(index, field),
            PropMsg::ParamDelete(index) => self.on_prop_param_delete(index),
            PropMsg::ParamAddNew => self.on_prop_param_add_new(),
            PropMsg::ConstraintDelete(id) => {
                self.delete_parametric_constraint(id);
                Task::none()
            }
            PropMsg::ConstraintLinkClick(handles) => {
                let i = self.active_tab;
                self.tabs[i].scene.session.deselect_all();
                for h in handles {
                    self.tabs[i].scene.select_entity(h, false);
                }
                self.refresh_properties();
                Task::none()
            }
        }
    }
}
