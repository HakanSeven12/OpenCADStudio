//! How the application handles `PropMsg`, the messages of `crate::ui::properties`, and commits the Properties panel's edits.

use crate::ui::window::parameters_manager::ParametersMsg;
use crate::ui::window::layers::LayerMsg;
use crate::ui::properties::PropMsg;
use crate::ui::messages::StyleRenameMsg;
use iced::Task;
use crate::app::{Message, OpenCADStudio};
use crate::ui::properties::FieldKey;

/// Sets one of a multileader's colours and marks it as its own.
fn set_multileader_color(
    leader: &mut document::entities::MultiLeader,
    field: &str,
    color: document::types::Color,
) {
    match field {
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

impl OpenCADStudio {
    pub(in crate::app) fn update_prop(&mut self, msg: PropMsg) -> Task<Message> {
        // A property action arriving before the redraw must use the new selection.
        if self.pointer_pulses.properties_refresh_pending == Some(self.active_tab) {
            self.refresh_properties();
        }
        match msg {
            PropMsg::HyperlinkOpen => self.on_prop_hyperlink_open(),
            PropMsg::BackToViewTemplate => {
                self.back_to_view_template(self.active_tab);
                Task::none()
            }
            PropMsg::SelectionGroupChanged(group) => {
                self.tabs[self.active_tab].properties.selected_group = Some(group);
                self.refresh_properties();
                Task::none()
            }
            PropMsg::LayerChanged(layer) => self.on_prop_layer_changed(layer),
            PropMsg::ColorChanged(color) => self.set_property_color(color, None),
            PropMsg::LwChanged(lw) => self.on_prop_lw_changed(lw),
            PropMsg::FieldLwChanged { field, value } => self.on_prop_field_lw_changed(field, value),
            PropMsg::LinetypeChanged(lt) => self.on_prop_linetype_changed(lt),
            PropMsg::HatchPatternChanged(name) => {
                let panel = &mut self.tabs[self.active_tab].properties;
                panel.hatch_pattern_picker_open = false;
                panel.hatch_pattern_search.clear();
                self.on_prop_hatch_pattern_changed(name)
            }
            PropMsg::HatchPatternPickerToggle(current) => self.on_prop_hatch_pattern_picker_toggle(current),
            PropMsg::HatchPatternSearchChanged(search) => {
                let panel = &mut self.tabs[self.active_tab].properties;
                panel.hatch_pattern_search = search;
                panel.hatch_pattern_focus = 0;
                Task::none()
            }
            PropMsg::HatchPatternFocus(index) => self.on_prop_hatch_pattern_focus(index),
            PropMsg::HatchPatternNavigate(delta) => self.on_prop_hatch_pattern_navigate(delta),
            PropMsg::HatchPatternConfirm => self.on_prop_hatch_pattern_confirm(),
            PropMsg::BoolToggle(field) => self.on_prop_bool_toggle(field),
            PropMsg::VertexStep(delta) => self.on_prop_vertex_step(delta),
            PropMsg::GeomChoiceChanged { field, value } => self.on_prop_geom_choice_picked(field, value),
            PropMsg::ChoiceToggle { field, quick } => self.on_prop_choice_toggle(field, quick),
            PropMsg::ChoiceDismiss { field, quick } => self.on_prop_choice_dismiss(field, quick),
            PropMsg::GeomInput { field, value } => self.on_prop_geom_input(field, value),
            PropMsg::GeomCommit(field) => self.on_prop_geom_commit(field),
            PropMsg::BlockInput { key, value } => self.on_prop_block_input(key, value),
            PropMsg::BlockCommit(key) => self.commit_block_parameter_property(key, None),
            PropMsg::BlockChoice { key, index } => self.on_prop_block_choice(key, index),
            PropMsg::BlockPickerToggle { key, quick } => self.on_prop_block_picker_toggle(key, quick),
            PropMsg::BlockPickerDismiss { key, quick } => self.on_prop_block_picker_dismiss(key, quick),
            PropMsg::GroupToggle(key) => self.on_prop_group_toggle(key),
            PropMsg::RowSelect(key) => {
                let i = self.active_tab;
                self.tabs[i].properties.selected_row = Some(key);
                Task::none()
            }
            PropMsg::SectionToggle(title) => self.on_prop_section_toggle(title),
            PropMsg::EditChoiceToggle(field) => self.on_prop_edit_choice_toggle(field),
            PropMsg::AttrInput { tag, nth, value } => self.on_prop_attr_input(tag, nth, value),
            PropMsg::AttrCommit(tag, nth) => self.on_prop_attr_commit(tag, nth),
            PropMsg::PluginParamInput { name, value } => self.on_prop_plugin_param_input(name, value),
            PropMsg::PluginParamCommit(name) => self.on_prop_plugin_param_commit(name),
            PropMsg::PluginEditInput { key, value } => self.on_prop_plugin_edit_input(key, value),
            PropMsg::PluginEditCommit(key) => self.on_prop_plugin_edit_commit(key),
            PropMsg::PluginEditToggle { key, quick } => self.on_prop_plugin_edit_toggle(key, quick),
            PropMsg::PluginEditPick { key, value } => {
                let panel = &mut self.tabs[self.active_tab].properties;
                panel.open_choice = None;
                self.commit_plugin_selection_edit(&key, value);
                Task::none()
            }
            PropMsg::PointerPressed => {
                // A press anywhere ends typing in QuickCalc; its own
                // buttons set it again after their release.
                self.palettes.quick_calc.typing = false;
                self.update(Message::Prop(PropMsg::FocusMoved))
            }
            PropMsg::FocusMoved => self.on_prop_focus_moved(),
            PropMsg::SyncActive(focused) => self.on_prop_sync_active(focused),
            PropMsg::PickerSurface(quick, message) => {
                let task = self.update(*message);
                let i = self.active_tab;
                self.tabs[i].properties.picker_in_quick = quick;
                task
            }
            PropMsg::ColorPickerToggle => self.on_prop_color_picker_toggle(),
            PropMsg::BgColorPickerToggle => self.on_prop_bg_color_picker_toggle(),
            PropMsg::BgColorChanged(color) => self.on_prop_bg_color_changed(color),
            PropMsg::ColorFieldToggle(field) => self.on_prop_color_field_toggle(field),
            PropMsg::ColorFieldChanged { field, color } => self.on_prop_color_field_changed(field, color),
            PropMsg::ComboOpen(false) => self.on_prop_combo_open(),
            PropMsg::ColorPickerClose | PropMsg::ComboOpen(true) => {
                let i = self.active_tab;
                self.tabs[i].properties.combo_open = matches!(msg, PropMsg::ComboOpen(true));
                self.tabs[i].properties.color_picker_open = false;
                self.tabs[i].properties.hatch_pattern_picker_open = false;
                self.tabs[i].properties.hatch_pattern_search.clear();
                Task::none()
            }
            PropMsg::ParamInput {
                index,
                field,
                value,
            } => self.on_prop_param_input(index, field, value),
            PropMsg::ParamCommit { index, field } => self.on_prop_param_commit(index, field),
            PropMsg::ParamDelete(index) => self.on_prop_param_delete(index),
            PropMsg::ParamAddNew => self.on_prop_param_add_new(),
            PropMsg::ConstraintDelete(id) => {
                self.delete_parametric_constraint(id);
                Task::none()
            }
            PropMsg::ConstraintLinkClick(handles) => self.on_prop_constraint_link_click(handles),
        }
    }

    /// Move the visual pattern grid focus to a hovered card.
    fn on_prop_hatch_pattern_focus(&mut self, index: usize) -> Task<Message> {
        let panel = &mut self.tabs[self.active_tab].properties;
        let len =
            crate::ui::properties::filtered_hatch_patterns(&panel.hatch_pattern_search)
                .len();
        if index < len {
            panel.hatch_pattern_focus = index;
        }
        Task::none()
    }

    /// User is typing in an editable geometry field (live buffer update).
    fn on_prop_geom_input(&mut self, field: &'static str, value: String) -> Task<Message> {
        self.tabs[self.active_tab]
            .properties
            .edit_buf
            .insert(crate::ui::properties::FieldKey::Geom(field), value);
        Task::none()
    }

    fn on_prop_block_input(
        &mut self,
        key: crate::scene::model::object::BlockParameterKey,
        value: String,
    ) -> Task<Message> {
        if self.block_property_target_is_current(key) {
            self.tabs[self.active_tab]
                .properties
                .edit_buf
                .insert(crate::ui::properties::FieldKey::BlockParameter(key), value);
        }
        Task::none()
    }

    /// Open or close the dynamic-value list of one row. It carries the surface
    /// it was clicked on, so the same row's two copies toggle independently.
    fn on_prop_block_picker_toggle(
        &mut self,
        key: crate::scene::model::object::BlockParameterKey,
        quick: bool,
    ) -> Task<Message> {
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

    /// Toggle a collapsed coordinate group ("Position", "Scale", …) open or
    /// closed in the Properties panel, keyed `section:base`.
    fn on_prop_group_toggle(&mut self, key: String) -> Task<Message> {
        let panel = &mut self.tabs[self.active_tab].properties;
        // A collapsed group can take the open list's row off screen.
        panel.open_block_picker = None;
        panel.open_choice = None;
        if !panel.expanded_groups.remove(&key) {
            panel.expanded_groups.insert(key);
        }
        Task::none()
    }

    /// User is typing in a block-attribute value field (live buffer update),
    /// keyed by the attribute tag and its index among same-tag attributes.
    fn on_prop_attr_input(&mut self, tag: String, nth: usize, value: String) -> Task<Message> {
        self.tabs[self.active_tab]
            .properties
            .edit_buf
            .insert(crate::ui::properties::attr_edit_key(&tag, nth), value);
        Task::none()
    }

    /// User is typing in a plugin class parameter value field (API v14,
    /// live buffer update), keyed by the declared parameter name.
    fn on_prop_plugin_param_input(&mut self, name: String, value: String) -> Task<Message> {
        self.tabs[self.active_tab]
            .properties
            .edit_buf
            .insert(crate::ui::properties::plugin_param_edit_key(&name), value);
        Task::none()
    }

    /// Typing in a plugin's editable selection row (API v88), by its key.
    fn on_prop_plugin_edit_input(&mut self, key: String, value: String) -> Task<Message> {
        self.tabs[self.active_tab]
            .properties
            .edit_buf
            .insert(FieldKey::PluginEdit(key), value);
        Task::none()
    }

    /// The list of a layer, linetype or lineweight row opened or closed.
    fn on_prop_combo_open(&mut self) -> Task<Message> {
        let panel = &mut self.tabs[self.active_tab].properties;
        panel.combo_open = false;
        // An Esc that closed the list comes once more, as a shortcut.
        self.block_dialogs.block_picker_dismissed |= panel.in_tooltip;
        Task::none()
    }

    /// Live text of one column of parameter row `index`, keyed by its
    /// `ParameterTable::iter()` position — see `PropValue::ParamRow`.
    fn on_prop_param_input(
        &mut self,
        index: usize,
        field: crate::ui::window::named_parameters::ParamField,
        value: String,
    ) -> Task<Message> {
        self.tabs[self.active_tab]
            .properties
            .edit_buf
            .insert(crate::ui::properties::FieldKey::Param(index, field), value);
        Task::none()
    }

    /// A Constraints-section row was clicked: select every entity in the
    /// list (replacing the current selection) in the viewport.
    fn on_prop_constraint_link_click(&mut self, handles: Vec<document::Handle>) -> Task<Message> {
        let i = self.active_tab;
        self.tabs[i].scene.session.deselect_all();
        for h in handles {
            self.tabs[i].scene.select_entity(h, false);
        }
        self.refresh_properties();
        Task::none()
    }

    /// Open and edit the selected objects' PE_URL hyperlink collection.
    fn on_prop_hyperlink_open(&mut self) -> Task<Message> {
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

    /// User selected a layer from the layer pick_list in the Properties panel.
    fn on_prop_layer_changed(&mut self, layer: String) -> Task<Message> {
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

    /// User selected a lineweight from the Properties pick_list.
    fn on_prop_lw_changed(&mut self, lw: document::types::LineWeight) -> Task<Message> {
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

    /// User selected an object-specific lineweight override.
    fn on_prop_field_lw_changed(
        &mut self,
        field: &'static str,
        value: document::types::LineWeight,
    ) -> Task<Message> {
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

    /// User selected a linetype from the linetype pick_list.
    fn on_prop_linetype_changed(&mut self, lt: String) -> Task<Message> {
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

    /// Open or close the visual hatch-pattern picker.
    fn on_prop_hatch_pattern_picker_toggle(&mut self, current: String) -> Task<Message> {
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

    /// Move keyboard focus by one card or one two-column row.
    fn on_prop_hatch_pattern_navigate(&mut self, delta: i8) -> Task<Message> {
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

    /// Select the keyboard-focused visual pattern card.
    fn on_prop_hatch_pattern_confirm(&mut self) -> Task<Message> {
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

    /// Gives the object its own annotative state, or takes it away.
    fn toggle_entity_annotative(&mut self, i: usize, handle: document::Handle) {
        let doc = &self.tabs[i].scene.session.document;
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
            &mut self.tabs[i].scene.session.document,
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
                self.tabs[i].scene.creation_annotation_scale_handle()
            {
                crate::scene::annotative::create_annotation_context(
                    &mut self.tabs[i].scene.session.document,
                    handle,
                    sh,
                );
            }
        }
    }

    /// Checks or clears "uniform scale" of a block reference.
    fn toggle_uniform_insert_scale(&mut self, i: usize, handle: document::Handle) {
        let scales = match self.tabs[i].scene.session.document.get_entity(handle) {
            Some(document::EntityType::Insert(ins)) => {
                Some((ins.x_scale(), ins.y_scale(), ins.z_scale()))
            }
            _ => None,
        };
        let Some((sx, sy, sz)) = scales else { return };
        let eq = (sx - sy).abs() < 1e-12 && (sx - sz).abs() < 1e-12;
        let checked =
            eq && !self.tabs[i].props_asym_scale.contains(&handle.value());
        if checked {
            self.tabs[i].props_asym_scale.insert(handle.value());
        } else {
            self.tabs[i].props_asym_scale.remove(&handle.value());
            if let Some(document::EntityType::Insert(ins)) =
                self.tabs[i].scene.session.document.get_entity_mut(handle)
            {
                ins.set_y_scale(sx);
                ins.set_z_scale(sx);
            }
        }
    }

    /// Shows or hides the title or header row of a table; false when `handle`
    /// is no table.
    fn toggle_table_suppressed_row(
        &mut self,
        i: usize,
        handle: document::Handle,
        field: &str,
    ) -> bool {
        let next = {
            let document = &self.tabs[i].scene.session.document;
            let Some(document::EntityType::Table(table)) =
                document.get_entity(handle)
            else {
                return false;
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
                    (table_style).map(|b| &**b),
                )
            } else {
                crate::entities::table::resolved_header_suppressed(
                    table,
                    (table_style).map(|b| &**b),
                )
            };
            !current
        };
        if let Some(entity) =
            self.tabs[i].scene.session.document.get_entity_mut(handle)
        {
            crate::scene::view::dispatch::apply_geom_prop(
                entity,
                field,
                if next { "true" } else { "false" },
            );
        }
        true
    }

    /// User toggled a boolean property (e.g. Invisible).
    fn on_prop_bool_toggle(&mut self, field: &'static str) -> Task<Message> {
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
                        app.toggle_entity_annotative(i, handle);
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
                        app.toggle_uniform_insert_scale(i, handle);
                    }
                    "tbl_title_suppressed" | "tbl_header_suppressed" => {
                        if !app.toggle_table_suppressed_row(i, handle, field) {
                            return;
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
                        crate::entities::multileader_text::settle_after(
                            &mut app.tabs[i].scene.session.document,
                            handle,
                            field,
                        );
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

    /// User stepped the Current Vertex selector by ±1 (polyline vertex nav).
    fn on_prop_vertex_step(&mut self, delta: i8) -> Task<Message> {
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

    /// User selected a generic choice field in the Properties panel.
    fn on_prop_geom_choice_picked(&mut self, field: &'static str, value: String) -> Task<Message> {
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

    /// Open or close one generic choice row's list. It carries the surface it
    /// was clicked on, so the docked panel and Quick Properties each keep
    /// their own open state.
    fn on_prop_choice_toggle(&mut self, field: &'static str, quick: bool) -> Task<Message> {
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

    /// The list dismissed itself: the overlay's Escape or a click outside; the
    /// global shortcut repeats the same Escape a moment later.
    fn on_prop_choice_dismiss(&mut self, field: &'static str, quick: bool) -> Task<Message> {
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

    fn on_prop_block_choice(
        &mut self,
        key: crate::scene::model::object::BlockParameterKey,
        index: usize,
    ) -> Task<Message> {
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

    /// The list's overlay dismissed itself: a click outside it, or the same
    /// Escape whose global shortcut arrives a moment later.
    fn on_prop_block_picker_dismiss(
        &mut self,
        key: crate::scene::model::object::BlockParameterKey,
        quick: bool,
    ) -> Task<Message> {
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

    /// Toggle an entire Properties-panel section, keyed by
    /// `PropertiesPanel::fold_key`.
    fn on_prop_section_toggle(&mut self, title: String) -> Task<Message> {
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

    /// Toggle an editable-dropdown row's option list open/closed, by field.
    fn on_prop_edit_choice_toggle(&mut self, field: &'static str) -> Task<Message> {
        let panel = &mut self.tabs[self.active_tab].properties;
        let opening = panel.edit_choice_open != Some(field);
        if opening {
            panel.close_popups();
        }
        panel.edit_choice_open = opening.then_some(field);
        if opening {
            self.block_dialogs.block_picker_dismissed = false;
            return iced::widget::operation::focus(panel.field_id(&FieldKey::Geom(field)));
        }
        Task::none()
    }

    /// Open or close a plugin's choice row (API v88).
    fn on_prop_plugin_edit_toggle(&mut self, key: String, quick: bool) -> Task<Message> {
        let field = crate::ui::properties::PLUGIN_EDIT_FIELD;
        let panel = &mut self.tabs[self.active_tab].properties;
        let opening = panel.open_choice != Some((field, quick))
            || panel.open_plugin_choice.as_ref() != Some(&key);
        if opening {
            panel.close_popups();
            panel.open_choice = Some((field, quick));
            panel.open_plugin_choice = Some(key);
        } else {
            panel.open_choice = None;
        }
        self.block_dialogs.block_picker_dismissed = false;
        Task::none()
    }

    /// The keyboard focus may have left a field (a press, or Tab in a
    /// panel): the field it left applies what was typed.
    fn on_prop_focus_moved(&mut self) -> Task<Message> {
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
        if !self.rollover_open()
            && !self.quick_properties_shown(self.active_tab)
            && !self.dock_panel_visible(crate::ui::dock::PanelId::Properties)
            && !self.dock_panel_visible(crate::ui::dock::PanelId::GraphicAttributes)
        {
            return rename_blur;
        }
        Task::batch([crate::ui::properties::sync_active_field_task(), rename_blur])
    }

    /// Reports the currently keyboard-focused widget (if any) after a
    /// [`sync_active_field_task`](sync_active_field_task)
    /// sweep, so the update handler can keep the active-row marker reconciled
    /// against real focus instead of pointer hover.
    fn on_prop_sync_active(&mut self, focused: Option<iced::widget::Id>) -> Task<Message> {
        let (focused, in_tooltip) = self.rollover_focus(focused);
        // The field the focus left keeps what was typed into it.
        let left = self.tabs[self.active_tab]
            .properties
            .active_field
            .clone()
            .filter(|key| {
                !crate::ui::properties::active_key_focused(Some(key), focused.as_ref())
            });
        let commit = match left {
            Some(key) => self.leave_prop_field(key),
            None => Task::none(),
        };
        let commit = Task::batch([in_tooltip, commit]);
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

    /// Toggle the inline color picker dropdown open/closed.
    fn on_prop_color_picker_toggle(&mut self) -> Task<Message> {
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

    /// Toggle the MTEXT background-colour picker dropdown open/closed.
    fn on_prop_bg_color_picker_toggle(&mut self) -> Task<Message> {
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

    /// User picked an MTEXT background fill colour — sets `background_color`
    /// and switches the background mode to Fill so it shows immediately.
    fn on_prop_bg_color_changed(&mut self, color: document::types::Color) -> Task<Message> {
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

    /// Toggle the generic per-field colour picker (e.g. a hatch gradient colour)
    /// identified by its property field name.
    fn on_prop_color_field_toggle(&mut self, field: String) -> Task<Message> {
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

    /// Writes a dimension colour override to the leaders and dimensions among
    /// `handles`.
    fn set_dim_color_override(
        &mut self,
        i: usize,
        handles: &[document::Handle],
        field: &str,
        color: document::types::Color,
    ) {
        let fill_mode = (field == "dim_text_fill_color").then_some(match color {
            document::types::Color::None => 0,
            document::types::Color::ByBlock => 1,
            _ => 2,
        });
        let aci = color.approximate_index();
        let code = match field {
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
    }

    /// Colours the picked cells of the selected tables.
    fn set_table_cell_color(
        &mut self,
        i: usize,
        handles: &[document::Handle],
        field: &str,
        color: document::types::Color,
    ) {
        let cells = self.picked_cell_positions(i);
        if !handles.is_empty() {
            self.apply_property_op(i, "TABLE CELL COLOR", handles, |app, handle| {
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
    }

    /// User picked a colour for a generic per-field colour row (hatch gradient
    /// `Color 1` / `Color 2`), routed by the field name.
    fn on_prop_color_field_changed(
        &mut self,
        field: String,
        color: document::types::Color,
    ) -> Task<Message> {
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
            self.set_dim_color_override(i, &handles, &field, color);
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
                    set_multileader_color(leader, &field, color);
                }
            });
            self.tabs[i].properties.open_color_field = None;
            return Task::none();
        }
        if matches!(
            field.as_str(),
            "tbl_cell_content_color" | "tbl_cell_background_color"
        ) {
            self.set_table_cell_color(i, &handles, &field, color);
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
                    if idx == 0 {
                        crate::entities::hatch::store_tinted_color(&mut h.gradient_color);
                    }
                }
            });
            // Rebuild hatch seeds so the gradient fill picks up the new
            // colour (synced_hatch_models only patches the main colour).
            self.tabs[i].scene.populate_hatches_from_document();
            self.tabs[i].properties.open_color_field = None;
        }
        Task::none()
    }
}

// ── prop_commit ──
// A value typed into a Properties field is applied when the field is left — by Enter, Tab, or a click elsewhere — not only on Enter. Esc still drops it (`command.rs`, the palette-cell revert).

impl OpenCADStudio {
    /// Apply what was typed into `key`, as Enter on that field would. A field
    /// with nothing typed changes nothing.
    pub(super) fn commit_prop_field(&mut self, key: FieldKey) -> Task<Message> {
        let i = self.active_tab;
        if !self.tabs[i].properties.edit_buf.contains_key(&key) {
            return Task::none();
        }
        match key {
            FieldKey::Geom(field) => self.on_prop_geom_commit(field),
            FieldKey::Attr(tag, nth) => self.on_prop_attr_commit(tag, nth),
            FieldKey::BlockParameter(key) => self.commit_block_parameter_property(key, None),
            FieldKey::PluginParam(name) => self.on_prop_plugin_param_commit(name),
            FieldKey::PluginEdit(key) => self.on_prop_plugin_edit_commit(key),
            FieldKey::Param(index, field) => self.on_prop_param_commit(index, field),
        }
    }

    /// [`commit_prop_field`](Self::commit_prop_field) for a field the focus
    /// leaves (a click elsewhere, Tab, a press in the drawing). A value the
    /// row refuses is dropped, and the caret goes where the user put it;
    /// only Enter keeps a refused value in its row.
    fn leave_prop_field(&mut self, key: FieldKey) -> Task<Message> {
        let commit = self.commit_prop_field(key.clone());
        let panel = &mut self.tabs[self.active_tab].properties;
        if panel.edit_buf.remove(&key).is_some() {
            if panel.active_field.as_ref() == Some(&key) {
                panel.active_field = None;
            }
            return Task::none();
        }
        commit
    }

    /// A press in the drawing takes the focus from the panel. The typed value
    /// is applied now, before the press can pick another selection (which
    /// would rebuild the panel and drop the value).
    pub(in crate::app) fn commit_active_prop_field(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let Some(key) = self.tabs[i].properties.active_field.take() else {
            return Task::none();
        };
        self.leave_prop_field(key)
    }

    /// Tab / Shift+Tab in a Properties field: apply it, then move to the next
    /// (previous) field on screen, wrapping round. `None` when no Properties
    /// field holds the keyboard, so the key keeps its usual meaning.
    pub(in crate::app) fn prop_tab(&mut self, forward: bool) -> Option<Task<Message>> {
        let i = self.active_tab;
        let key = self.tabs[i].properties.active_field.clone()?;
        let commit = self.leave_prop_field(key.clone());
        let order = self.prop_tab_order(i);
        let panel = &mut self.tabs[i].properties;
        let next = match order.iter().position(|k| *k == key) {
            Some(at) if forward => order.get((at + 1) % order.len()),
            Some(at) => order.get((at + order.len() - 1) % order.len()),
            None => order.first(),
        }
        .cloned();
        let Some(next) = next else {
            panel.active_field = None;
            return Some(commit);
        };
        let id = panel.field_id(&next);
        panel.active_field = Some(next);
        Some(Task::batch([
            commit,
            iced::widget::operation::focus(id.clone()),
            iced::widget::operation::select_all(id),
        ]))
    }
}

#[cfg(test)]
mod prop_commit_tests {
    use crate::ui::messages::ViewportMsg;
    use crate::ui::properties::PropMsg;
    use crate::ui::window::shortcuts::ShortcutMsg;
    use crate::app::{Message, OpenCADStudio};
    use crate::ui::properties::FieldKey;

    /// A drawing with one line (0,0)–(10,0) selected and shown in the panel.
    fn line_selected() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.panels_shown.show_properties = true;
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
        let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
            ["entities"][0]["handle"]
            .as_str()
            .expect("the drawn line has a handle")
            .to_owned();
        app.automation_op(&format!(r#"{{"op":"select","handles":["{handle}"]}}"#));
        app.refresh_properties();
        app
    }

    fn start_x(app: &mut OpenCADStudio) -> f64 {
        let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
        q["entities"][0]["start"][0].as_f64().expect("start x")
    }

    fn undo_len(app: &mut OpenCADStudio) -> usize {
        app.finish_all_pending_history();
        app.tabs[app.active_tab].history.undo_stack.len()
    }

    /// Focus lands on `field` and `value` is typed into it.
    fn type_into(app: &mut OpenCADStudio, field: &'static str, value: &str) {
        let key = FieldKey::Geom(field);
        let _ = app.update(Message::Prop(PropMsg::SyncActive(Some(key.widget_id()))));
        assert_eq!(app.tabs[app.active_tab].properties.active_field, Some(key));
        let _ = app.update(Message::Prop(PropMsg::GeomInput {
            field,
            value: value.to_string(),
        }));
    }

    #[test]
    fn a_value_is_applied_when_the_focus_leaves_the_field() {
        let mut app = line_selected();
        type_into(&mut app, "start_x", "3");
        let undo_before = undo_len(&mut app);
        // A click on a widget outside the panel.
        let _ = app.update(Message::Prop(PropMsg::SyncActive(None)));
        assert_eq!(start_x(&mut app), 3.0);
        assert_eq!(undo_len(&mut app), undo_before + 1);
        assert!(app.tabs[app.active_tab].properties.edit_buf.is_empty());
        assert_eq!(app.tabs[app.active_tab].properties.active_field, None);
    }

    #[test]
    fn a_value_is_applied_when_another_field_takes_the_focus() {
        let mut app = line_selected();
        type_into(&mut app, "start_x", "4");
        let next = FieldKey::Geom("start_y");
        let _ = app.update(Message::Prop(PropMsg::SyncActive(Some(next.widget_id()))));
        assert_eq!(start_x(&mut app), 4.0);
        assert_eq!(app.tabs[app.active_tab].properties.active_field, Some(next));
    }

    #[test]
    fn a_click_in_the_drawing_applies_the_value_before_the_pick() {
        let mut app = line_selected();
        type_into(&mut app, "start_x", "2");
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
        assert_eq!(start_x(&mut app), 2.0);
    }

    #[test]
    fn tab_applies_the_value_and_moves_to_the_next_field() {
        let mut app = line_selected();
        let order = app.tabs[app.active_tab].properties.tab_order();
        assert!(!order.is_empty(), "the line has typed-value fields");
        let first = order[0].clone();
        let FieldKey::Geom(field) = first else {
            panic!("a geometry field first: {first:?}");
        };
        type_into(&mut app, field, "1");
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("TAB".into())));
        let order = app.tabs[app.active_tab].properties.tab_order();
        let active = app.tabs[app.active_tab].properties.active_field.clone();
        assert_eq!(active.as_ref(), order.get(1 % order.len()));
        assert!(app.tabs[app.active_tab].properties.edit_buf.is_empty());

        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("SHIFT+TAB".into())));
        assert_eq!(
            app.tabs[app.active_tab].properties.active_field,
            Some(FieldKey::Geom(field))
        );
    }

    #[test]
    fn escape_still_drops_the_typed_value() {
        let mut app = line_selected();
        type_into(&mut app, "start_x", "6");
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
        let _ = app.update(Message::Prop(PropMsg::SyncActive(None)));
        assert_eq!(start_x(&mut app), 0.0);
    }

    #[test]
    fn an_invalid_value_left_by_a_click_is_handled_as_enter_handles_it() {
        let mut app = line_selected();
        type_into(&mut app, "start_x", "abc");
        let _ = app.update(Message::Prop(PropMsg::SyncActive(None)));
        assert_eq!(start_x(&mut app), 0.0);
        assert!(app.tabs[app.active_tab].properties.edit_buf.is_empty());
    }

    #[test]
    fn tab_without_a_panel_field_keeps_its_usual_meaning() {
        let mut app = line_selected();
        assert_eq!(app.tabs[app.active_tab].properties.active_field, None);
        assert!(app.prop_tab(true).is_none());
    }
}
