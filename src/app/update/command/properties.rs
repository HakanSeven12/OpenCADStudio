use super::*;
use super::super::util::*;
use crate::ui::properties::PropMsg;

mod geom_commit;
mod geom_choice;

impl OpenCADStudio {
    pub(in crate::app) fn on_ribbon_layer_changed(&mut self, layer: String) -> Task<Message> {
        let i = self.active_tab;
        self.ribbon.close_dropdown();
        let handles = self.property_target_handles(i);
        if handles.is_empty() {
            if self.has_property_selection(i) {
                self.say_why_the_selection_kept_its_properties(i);
                return Task::none();
            }
            self.push_undo_snapshot(i, "CLAYER");
            // No selection — change the creation default. Persist
            // into the tab's header (CLAYER) so it survives a tab
            // switch and rides the next save. #21.
            let handle = self.tabs[i]
                .scene
                .session.document
                .layers
                .get(&layer)
                .map(|l| l.handle)
                .unwrap_or(document::types::Handle::NULL);
            self.tabs[i].scene.session.document.header.current_layer_name = layer.clone();
            self.tabs[i].scene.session.document.header.current_layer_handle = handle;
            self.tabs[i].active_layer = layer.clone();
            self.tabs[i].layers.current_layer = layer.clone();
            self.tabs[i].dirty = true;
            self.ribbon.active_layer = layer;
        } else {
            // Apply to the selection; leave the creation default alone
            // ("Make current" is a separate action).
            // Layer drives by-layer colour/linetype/lineweight, which are
            // baked into the cached wire geometry — re-tessellate so the
            // change shows immediately (issue #231 class).
            self.apply_property_op(i, "CHPROP", &handles, |app, handle| {
                if let Some(entity) = app.tabs[i].scene.session.document.get_entity_mut(handle) {
                    crate::scene::view::dispatch::apply_common_prop(entity, "layer", &layer);
                }
            });
            self.ribbon.active_layer = layer;
        }
        Task::none()
    }

    pub(in crate::app) fn on_ribbon_color_changed(&mut self, color: AcadColor) -> Task<Message> {
        let i = self.active_tab;
        self.ribbon.prop_color_palette_open = false;
        self.ribbon.close_dropdown();
        self.note_recent_color(color);
        let handles = self.property_target_handles(i);
        if handles.is_empty() {
            if self.has_property_selection(i) {
                self.say_why_the_selection_kept_its_properties(i);
                return Task::none();
            }
            self.push_undo_snapshot(i, "CECOLOR");
            // Persist the new default into the tab's header so it
            // round-trips through tab switches and writes back on
            // save (CECOLOR). #21.
            self.tabs[i].scene.session.document.header.current_entity_color = color;
            self.tabs[i].dirty = true;
            self.ribbon.active_color = Some(color);
        } else {
            self.apply_appearance_property_op(i, &handles, |app, handle| {
                if let Some(entity) = app.tabs[i].scene.session.document.get_entity_mut(handle) {
                    crate::scene::view::dispatch::apply_color(entity, color);
                }
            });
            self.ribbon.active_color = Some(color);
        }
        Task::none()
    }

    pub(in crate::app) fn on_ribbon_lineweight_changed(
        &mut self,
        lw: document::types::LineWeight,
    ) -> Task<Message> {
        let i = self.active_tab;
        self.ribbon.close_dropdown();
        let handles = self.property_target_handles(i);
        if handles.is_empty() {
            if self.has_property_selection(i) {
                self.say_why_the_selection_kept_its_properties(i);
                return Task::none();
            }
            self.push_undo_snapshot(i, "CELWEIGHT");
            // Persist into the tab's header (CELWEIGHT). #21.
            self.tabs[i].scene.session.document.header.current_line_weight = lw.value();
            self.tabs[i].dirty = true;
            self.ribbon.active_lineweight = Some(lw);
        } else {
            // Lineweight is baked into the cached wire geometry —
            // re-tessellate so the change shows immediately (issue #231
            // class).
            self.apply_appearance_property_op(i, &handles, |app, handle| {
                if let Some(entity) = app.tabs[i].scene.session.document.get_entity_mut(handle) {
                    crate::scene::view::dispatch::apply_line_weight(entity, lw);
                }
            });
            self.ribbon.active_lineweight = Some(lw);
        }
        Task::none()
    }

    pub(in crate::app) fn ensure_tab_catalog_linetype(&mut self, i: usize, name: &str) -> bool {
        if crate::catalog::linetypes::ensure_catalog_linetype(&mut self.tabs[i].scene.session.document, name) {
            self.tabs[i]
                .scene
                .invalidate_linetype_dependencies(&[name.to_string()]);
            true
        } else {
            false
        }
    }

    pub(in crate::app) fn on_ribbon_linetype_changed(&mut self, lt: String) -> Task<Message> {
        let i = self.active_tab;
        self.ribbon.close_dropdown();
        let handles = self.property_target_handles(i);
        if handles.is_empty() {
            if self.has_property_selection(i) {
                self.say_why_the_selection_kept_its_properties(i);
                return Task::none();
            }
            self.push_undo_snapshot(i, "CELTYPE");
            let _ = self.ensure_tab_catalog_linetype(i, &lt);
            // Persist into the tab's header (CELTYPE). Resolve to a
            // handle when the name matches a line_types entry so the
            // handle-based lookup stays in sync. #21.
            let handle = self.tabs[i]
                .scene
                .session.document
                .line_types
                .iter()
                .find(|x| x.name.eq_ignore_ascii_case(&lt))
                .map(|x| x.handle)
                .unwrap_or(document::types::Handle::NULL);
            self.tabs[i].scene.session.document.header.current_linetype_name = lt.clone();
            self.tabs[i].scene.session.document.header.current_linetype_handle = handle;
            self.tabs[i].dirty = true;
            self.ribbon.active_linetype = lt;
        } else {
            // Linetype is baked into the cached wire geometry —
            // re-tessellate so the dashed/solid look updates immediately
            // (issue #231 class).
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
            self.ribbon.active_linetype = lt;
        }
        Task::none()
    }

    pub(in crate::app) fn on_ribbon_style_changed(
        &mut self,
        key: crate::modules::StyleKey,
        name: String,
    ) -> Task<Message> {
        use crate::modules::StyleKey;
        let i = self.active_tab;
        match key {
            StyleKey::TextStyle => {
                let found = self.tabs[i]
                    .scene
                    .session.document
                    .text_styles
                    .iter()
                    .find(|s| s.name == name)
                    .map(|ts| ts.handle);
                if let Some(h) = found {
                    let header = &self.tabs[i].scene.session.document.header;
                    if header.current_text_style_handle != h
                        || header.current_text_style_name != name
                    {
                        self.push_undo_snapshot(i, "STYLE");
                    }
                }
            }
            StyleKey::DimStyle => {
                let found = self.tabs[i]
                    .scene
                    .session.document
                    .dim_styles
                    .get(&name)
                    .map(|ds| ds.handle);
                if let Some(h) = found {
                    let header = &self.tabs[i].scene.session.document.header;
                    if header.current_dimstyle_handle != h
                        || header.current_dimstyle_name != name
                    {
                        self.push_undo_snapshot(i, "DIMSTYLE");
                    }
                }
            }
            StyleKey::MLeaderStyle => {
                if self.tabs[i].scene.session.document.header.current_mleader_style_name != name {
                    self.push_undo_snapshot(i, "MLEADERSTYLE");
                }
            }
            StyleKey::TableStyle => {
                let found = self.tabs[i].scene.session.document.objects.values().any(
                    |o| matches!(o, document::objects::ObjectType::TableStyle(ts) if ts.name == name),
                );
                if found && self.tabs[i].scene.session.document.header.current_table_style_name != name {
                    self.push_undo_snapshot(i, "TABLESTYLE");
                }
            }
        }
        self.apply_ribbon_style_changed(key, name)
    }

    pub(in crate::app) fn apply_ribbon_style_changed(
        &mut self,
        key: crate::modules::StyleKey,
        name: String,
    ) -> Task<Message> {
        use crate::modules::StyleKey;
        self.ribbon.close_dropdown();
        match key {
            StyleKey::TextStyle => {
                self.ribbon.active_text_style = name.clone();
                let i = self.active_tab;
                let found = self.tabs[i]
                    .scene
                    .session.document
                    .text_styles
                    .iter()
                    .find(|s| s.name == name)
                    .map(|ts| ts.handle);
                if let Some(h) = found {
                    let header = &mut self.tabs[i].scene.session.document.header;
                    if header.current_text_style_handle != h
                        || header.current_text_style_name != name
                    {
                        header.current_text_style_handle = h;
                        header.current_text_style_name = name;
                        self.tabs[i].dirty = true;
                    }
                }
            }
            StyleKey::DimStyle => {
                self.ribbon.active_dim_style = name.clone();
                let i = self.active_tab;
                let found = self.tabs[i]
                    .scene
                    .session.document
                    .dim_styles
                    .get(&name)
                    .map(|ds| ds.handle);
                if let Some(h) = found {
                    let header = &mut self.tabs[i].scene.session.document.header;
                    let changed = header.current_dimstyle_handle != h
                        || header.current_dimstyle_name != name;
                    header.current_dimstyle_handle = h;
                    header.current_dimstyle_name = name;
                    crate::scene::creation_style::sync_header_dim_vars(
                        &mut self.tabs[i].scene.session.document,
                    );
                    if changed {
                        self.tabs[i].dirty = true;
                    }
                }
            }
            StyleKey::MLeaderStyle => {
                let i = self.active_tab;

                self.ribbon.active_mleader_style = name.clone();
                self.tabs[i].active_mleader_style = name.clone();

                self.tabs[i]
                    .scene
                    .session.document
                    .header
                    .current_mleader_style_name = name;

                self.tabs[i].dirty = true;
            }
            StyleKey::TableStyle => {
                self.ribbon.active_table_style = name.clone();
                let i = self.active_tab;
                let found = self.tabs[i].scene.session.document.objects.values().any(
                    |o| matches!(o, document::objects::ObjectType::TableStyle(ts) if ts.name == name),
                );
                if found {
                    self.tabs[i].scene.session.document.header.current_table_style_name = name;
                    self.tabs[i].dirty = true;
                }
            }
        }
        Task::none()
    }

    pub(in crate::app) fn on_prop_hatch_pattern_changed(&mut self, name: String) -> Task<Message> {
        let i = self.active_tab;
        let handles = self.property_target_handles(i);
        self.apply_hatch_pattern(i, &handles, name)
    }

    pub(in crate::app) fn apply_hatch_pattern(
        &mut self,
        i: usize,
        handles: &[document::Handle],
        name: String,
    ) -> Task<Message> {
        if !handles.is_empty() {
            use crate::scene::model::hatch_patterns;
            if let Some(entry) = hatch_patterns::find(&name) {
                self.push_undo_snapshot(i, "HATCHEDIT");
                for &handle in handles {
                    if let Some(document::EntityType::Hatch(dxf)) =
                        self.tabs[i].scene.session.document.get_entity_mut(handle)
                    {
                        let mut pattern = hatch_patterns::build_dxf_pattern(entry);
                        // Stored pattern lines are final world-space
                        // geometry. Preserve the selected hatch's scale,
                        // angle and origin when replacing the catalog
                        // pattern.
                        crate::entities::hatch::scale_pattern_geometry(
                            &mut pattern,
                            dxf.pattern_scale,
                        );
                        crate::entities::hatch::rotate_pattern_geometry(
                            &mut pattern,
                            dxf.pattern_angle,
                        );
                        let origin = dxf.pattern_origin();
                        crate::entities::hatch::translate_pattern_geometry(
                            &mut pattern,
                            origin.x,
                            origin.y,
                        );
                        dxf.pattern = pattern;
                        dxf.is_solid = matches!(
                            entry.gpu,
                            crate::scene::model::hatch_model::HatchPattern::Solid
                        );
                        dxf.pattern_type = document::entities::HatchPatternType::Predefined;
                        dxf.gradient_color.enabled = false;
                    }
                    if let Some(model) = self.tabs[i].scene.models.hatches.get_mut(&handle) {
                        model.pattern = crate::scene::model::hatch_patterns::drawing_pattern(entry);
                        model.name = name.clone();
                    }
                }
                self.invalidate_property_targets(i, handles);
                self.tabs[i].dirty = true;
                self.refresh_properties();
            }
        }
        Task::none()
    }

    /// An associative array row: the typed value changes the array's
    /// parameter and its items are placed again, in one undo step.
    pub(in crate::app) fn on_assoc_array_field_commit(&mut self, i: usize, field: &'static str, handles: &[Handle]) {
        let Some(text) = self.tabs[i]
            .properties
            .edit_buf
            .remove(&crate::ui::properties::FieldKey::Geom(field))
        else {
            return;
        };
        let arrays: Vec<_> = handles
            .iter()
            .filter_map(|handle| {
                crate::scene::assoc_array::array_of_insert(&self.tabs[i].scene.session.document, *handle)
            })
            .collect();
        if arrays.is_empty() {
            return;
        }
        self.push_undo_snapshot(i, "ARRAYEDIT");
        for array in &arrays {
            if let Err(error) = crate::scene::assoc_array::apply_field(
                &mut self.tabs[i].scene,
                array,
                field,
                &crate::app::expr_eval::eval_to_string(&text),
            ) {
                self.command_line.push_error(&format!("ARRAYEDIT: {error}"));
            }
        }
        self.tabs[i].dirty = true;
        self.refresh_properties();
    }

    /// Puts refused text back in its row, which shows the reason, and keeps
    /// the caret there; the command line says why as well.
    fn keep_refused_row(
        &mut self,
        i: usize,
        field: &'static str,
        text: String,
        kind: crate::entities::common::PropKind,
    ) -> Task<Message> {
        let reason = crate::ui::style::panel_look::number_error(&text, kind.entry_kind());
        let key = crate::ui::properties::FieldKey::Geom(field);
        let panel = &mut self.tabs[i].properties;
        let id = panel.field_id(&key);
        panel.edit_buf.insert(key.clone(), text);
        panel.active_field = Some(key);
        if let Some(reason) = reason {
            self.command_line.push_error(&reason);
        }
        iced::widget::operation::focus(id)
    }

    /// A size of the selected walls, doors, windows or multi-view blocks.
    fn commit_arch_size(&mut self, field: &'static str) -> Task<Message> {
        let i = self.active_tab;
        self.tabs[i].properties.active_field = None;
        let Some(typed) = self.tabs[i].properties.edit_buf.remove(&crate::ui::properties::FieldKey::Geom(field)) else {
            return Task::none();
        };
        self.push_undo_snapshot(i, "PROPERTIES");
        let handles = self.property_target_handles(i);
        let (_, written) =
            crate::entities::arch::set_size(&mut self.tabs[i].scene.session.document, &handles, field, &typed);
        let changes: Vec<_> =
            written.changed().map(|handle| (handle, crate::scene::ChangeKind::Modified)).collect();
        if changes.is_empty() {
            self.command_line.push_error(&crate::t!("Invalid input"));
        } else {
            self.tabs[i].dirty = true;
            self.tabs[i].scene.bump_entities(&changes);
        }
        self.refresh_properties();
        Task::none()
    }

    /// Properties-panel Name commit for block references. A `new` matching an
    /// existing regular block re-points the selected inserts to it; otherwise
    /// the definition the selection references is renamed and every insert of
    /// it follows, including a reference showing an evaluated copy of it.
    /// Anonymous/xref definitions are refused.
    pub(in crate::app) fn apply_block_name_commit(&mut self, i: usize, handles: &[document::Handle], new: &str) {
        if new.is_empty() {
            return;
        }
        // Existing target → swap the selected references to it. Anonymous,
        // xref and xref-dependent definitions are not valid targets.
        let target = self.tabs[i]
            .scene
            .session.document
            .block_records
            .get(new)
            .map(|br| {
                (
                    br.name.clone(),
                    br.handle,
                    br.is_anonymous() || br.flags.is_xref || br.name.contains('|'),
                )
            });
        if let Some((canon, to, protected)) = target {
            if protected {
                return;
            }
            let mut planned = Vec::new();
            for &handle in handles {
                if self.tabs[i].scene.is_layer_locked(handle) {
                    continue;
                }
                let Some((from, differs)) =
                    self.tabs[i].scene.session.document.get_entity(handle).and_then(
                        |entity| match entity {
                            document::EntityType::Insert(ins) => {
                                let record = self.tabs[i]
                                    .scene
                                    .session.document
                                    .block_records
                                    .get(&ins.block_name)?;
                                // An evaluated copy already carries the
                                // definition's name in this row.
                                let effective =
                                    crate::app::control::block_ops::resolve_effective_block(
                                        &self.tabs[i].scene.session.document,
                                        ins,
                                    )
                                    .1;
                                Some((record.handle, effective != Some(to)))
                            }
                            _ => None,
                        },
                    )
                else {
                    continue;
                };
                if differs {
                    planned.push((handle, from));
                }
            }
            if !planned.is_empty() {
                let mut changes = Vec::new();
                for (handle, from) in planned {
                    // An evaluated copy must stop resolving through its old
                    // definition before it takes the new name.
                    crate::app::control::block_ops::detach_representation(
                        &mut self.tabs[i].scene.session.document,
                        handle,
                    );
                    self.tabs[i]
                        .scene
                        .session.repoint_representation(handle, from, to, &canon);
                    changes.push((handle, crate::scene::ChangeKind::Modified));
                }
                self.tabs[i].scene.bump_entities(&changes);
            }
            return;
        }
        // New name → rename. Only when every selected insert references the
        // same definition; a mixed selection makes the rename target ambiguous.
        let mut old: Option<Option<document::Handle>> = None;
        for &handle in handles {
            if let Some(document::EntityType::Insert(ins)) =
                self.tabs[i].scene.session.document.get_entity(handle)
            {
                let (name, definition, _) = crate::app::control::block_ops::resolve_effective_block(
                    &self.tabs[i].scene.session.document,
                    ins,
                );
                let definition = definition.or_else(|| {
                    self.tabs[i]
                        .scene
                        .session.document
                        .block_records
                        .get(&name)
                        .map(|record| record.handle)
                });
                match old {
                    None => old = Some(definition),
                    Some(current) if current == definition => {}
                    _ => return,
                }
            }
        }
        let Some(Some(old)) = old else {
            return;
        };
        let Some(old) = self.tabs[i]
            .scene
            .session.document
            .block_records
            .iter()
            .find(|record| record.handle == old)
            .map(|record| record.name.clone())
        else {
            return;
        };
        self.push_undo_snapshot(i, "BLOCK RENAME");
        if !self.tabs[i].scene.rename_block(&old, new) {
            self.command_line
                .push_error(crate::tf!("Could not rename block \"{old}\" to \"{new}\".").as_ref());
        }
    }

    /// Commit an edited block-attribute value from the Properties panel.
    /// Writes the new value into the `nth` attribute with `tag` of every
    /// selected INSERT, then re-tessellates so the attribute text repaints.
    /// The value is stored verbatim (attribute values are free-form text, so
    /// it is not run through the expression evaluator like numeric fields).
    pub(in crate::app) fn on_prop_attr_commit(&mut self, tag: String, nth: usize) -> Task<Message> {
        let i = self.active_tab;
        self.tabs[i].properties.active_field = None;
        let key = crate::ui::properties::attr_edit_key(&tag, nth);
        let handles = self.property_target_handles(i);
        if handles.is_empty() {
            return Task::none();
        }
        let Some(val) = self.tabs[i].properties.edit_buf.remove(&key) else {
            return Task::none();
        };
        self.push_undo_snapshot(i, "ATTEDIT");
        for &handle in &handles {
            let doc = &mut self.tabs[i].scene.session.document;
            // A block-content leader stores the value per definition of its
            // block (#4926).
            let leader_target = match doc.get_entity(handle) {
                Some(document::EntityType::MultiLeader(ml)) => {
                    crate::entities::multileader::block_content_definitions(doc, ml)
                        .iter()
                        .enumerate()
                        .filter(|(_, d)| d.tag == tag)
                        .nth(nth)
                        .map(|(index, d)| (d.common.handle, index))
                }
                _ => None,
            };
            match doc.get_entity_mut(handle) {
                Some(document::EntityType::Insert(ins)) => {
                    if let Some(attr) = ins.attributes.iter_mut().filter(|a| a.tag == tag).nth(nth) {
                        attr.set_value(val.clone());
                    }
                }
                Some(document::EntityType::MultiLeader(ml)) => {
                    if let Some((definition, index)) = leader_target {
                        crate::entities::multileader::set_block_attribute_value(ml, definition, index, &val);
                    }
                }
                _ => {}
            }
        }
        self.invalidate_property_targets(i, &handles);
        self.tabs[i].dirty = true;
        self.refresh_properties();
        Task::none()
    }

    /// Commit one plugin class parameter's edit (API v14): the stamped
    /// selection writes through the session's class-parameter path — one
    /// undo step inside the record update, the declaring plugin re-stages
    /// from the record's dirty notification; a refusal (unknown or
    /// non-editable parameter, unparseable value, unresolved record)
    /// reports and changes nothing. The section binds to one entity and
    /// exists only on the native build (the wasm build has no plugin
    /// registry the section could bind to), so the wasm route stays inert.
    pub(in crate::app) fn on_prop_plugin_param_commit(&mut self, name: String) -> Task<Message> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let i = self.active_tab;
            self.tabs[i].properties.active_field = None;
            let key = crate::ui::properties::plugin_param_edit_key(&name);
            let handles = self.property_target_handles(i);
            if handles.len() != 1 {
                return Task::none();
            }
            let Some(value) = self.tabs[i].properties.edit_buf.remove(&key) else {
                return Task::none();
            };
            let result;
            {
                let mut host = crate::app::plugin_host::HostSession::new(self, i);
                result = host.update_plugin_class_instance_parameter(handles[0], &name, &value);
            }
            if let Err(err) = result {
                self.command_line.push_error(&err);
            }
            self.refresh_properties();
        }
        #[cfg(target_arch = "wasm32")]
        let _ = name;
        Task::none()
    }

    /// Enter in a plugin's editable selection row (API v88): what was typed
    /// goes to [`Self::commit_plugin_selection_edit`]. Nothing typed, as on
    /// a mixed row only focused, sends nothing.
    pub(in crate::app) fn on_prop_plugin_edit_commit(&mut self, key: String) -> Task<Message> {
        let i = self.active_tab;
        self.tabs[i].properties.active_field = None;
        let field = crate::ui::properties::FieldKey::PluginEdit(key.clone());
        if let Some(value) = self.tabs[i].properties.edit_buf.remove(&field) {
            self.commit_plugin_selection_edit(&key, value);
        }
        Task::none()
    }

    /// Check an edit of a plugin's selection row against the row's editor,
    /// the selection it was given for and the targets' layers, and send it
    /// to that plugin alone (API v88, #5646). The plugin applies it and
    /// gives the rows again; a refused value is reported here and nothing is
    /// sent.
    pub(in crate::app) fn commit_plugin_selection_edit(&mut self, key: &str, typed: String) {
        if self.commit_property_set_edit(key, &typed) {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            use ocs_plugin_api::host::{PropertyEditor, PropertyValue};
            let i = self.active_tab;
            let tab_id = self.tabs[i].id;
            let mut parts = key.splitn(3, crate::app::properties::PLUGIN_EDIT_KEY_SEPARATOR);
            let (Some(plugin), Some(section_id), Some(row_id)) =
                (parts.next(), parts.next(), parts.next())
            else {
                return;
            };
            let revision = self.selection_revision(tab_id);
            let fingerprint = self.tabs[i].scene.selection_fingerprint();
            // Rows of another selection are no longer shown: nothing to send.
            let Some(given) = self
                .plugin_ui
                .selection_properties
                .get(&(tab_id, plugin.to_owned()))
                .filter(|given| given.revision == revision && given.fingerprint == fingerprint)
            else {
                return;
            };
            let Some(section) = given.editable.iter().find(|section| section.id == section_id) else {
                return;
            };
            let Some(row) = section.rows.iter().find(|row| row.id == row_id) else {
                return;
            };
            let value = match &row.editor {
                PropertyEditor::ReadOnly => return,
                PropertyEditor::Text => PropertyValue::Text(typed),
                PropertyEditor::Number { min, max } => {
                    let Some(number) = typed.trim().parse::<f64>().ok().filter(|n| n.is_finite())
                    else {
                        self.command_line.push_error(&crate::tf!("{} is not a number.", typed.trim()));
                        return;
                    };
                    if min.is_some_and(|min| number < min) || max.is_some_and(|max| number > max) {
                        self.command_line.push_error(&crate::t!("Invalid value."));
                        return;
                    }
                    PropertyValue::Number(number)
                }
                PropertyEditor::Choice(options) => {
                    if !options.contains(&typed) {
                        self.command_line.push_error(&crate::t!("Invalid value."));
                        return;
                    }
                    PropertyValue::Text(typed)
                }
            };
            if value == row.value {
                return;
            }
            let targets = section.targets.clone();
            let scene = &self.tabs[i].scene;
            if targets.iter().any(|&handle| scene.is_layer_locked(handle)) {
                self.command_line.push_error(&crate::t!("The object is on a locked layer."));
                return;
            }
            crate::plugin::v4_support::publish_selection_property_edit(
                plugin,
                ocs_plugin_api::host::HostNotification::SelectionPropertyEdited {
                    tab_id,
                    revision,
                    section_id: section_id.to_owned(),
                    row_id: row_id.to_owned(),
                    targets,
                    value,
                },
            );
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (key, typed);
    }

    /// The currently-selected editor row, for the Text Options / Properties
    /// edit handlers (which all act on that one attribute).
    pub(in crate::app) fn attr_row_selected_mut(&mut self) -> Option<&mut AttrRow> {
        let sel = self.attribute_editor.attr_editor_selected;
        self.attribute_editor.attr_editor_rows.get_mut(sel)
    }
}

pub(crate) struct BlockAttrMeta {
    pub(crate) prompt: String,
    pub(crate) constant: bool,
}

/// Map each attribute tag to the metadata (prompt text, constant flag) declared on
/// the block's matching ATTDEF. Tags with no definition are absent.
pub(crate) fn block_attr_meta(
    doc: &document::Document,
    block_name: &str,
) -> rustc_hash::FxHashMap<String, BlockAttrMeta> {
    let mut map = rustc_hash::FxHashMap::default();
    if let Some(br) = doc.block_records.get(block_name) {
        for &eh in &br.entity_handles {
            if let Some(document::EntityType::AttributeDefinition(ad)) = doc.get_entity(eh) {
                map.insert(
                    ad.tag.clone(),
                    BlockAttrMeta {
                        prompt: ad.prompt.clone(),
                        constant: ad.flags.constant,
                    },
                );
            }
        }
    }
    map
}

/// Build the editor's working copy of one attribute. Angles are shown in
/// degrees; numeric fields become strings so the user can type freely.
pub(crate) fn attr_row_from_entity(
    a: &document::entities::AttributeEntity,
    meta: &rustc_hash::FxHashMap<String, BlockAttrMeta>,
) -> AttrRow {
    // Shown as the reference prints them: no trailing zeros.
    let fmt = |v: f64| crate::app::attr_editor::number(v);
    let ad_meta = meta.get(&a.tag);
    let prompt = ad_meta.map(|m| m.prompt.clone()).unwrap_or_default();
    let is_constant = a.flags.constant || ad_meta.is_some_and(|m| m.constant);
    AttrRow {
        tag: a.tag.clone(),
        prompt,
        value: a
            .embedded_mtext
            .as_ref()
            .map_or_else(|| a.get_value().to_string(), |m| m.value.clone()),
        text_style: a.text_style.clone(),
        height: fmt(a.height),
        rotation: fmt(a.rotation.to_degrees()),
        width_factor: fmt(a.width_factor),
        oblique: fmt(a.oblique_angle.to_degrees()),
        // A multi-line attribute is placed by its text box's attachment.
        h_align: a
            .embedded_mtext
            .as_ref()
            .map(|m| crate::app::attr_editor::alignment_of(m.attachment_point).0)
            .unwrap_or(a.horizontal_alignment),
        v_align: a
            .embedded_mtext
            .as_ref()
            .map(|m| crate::app::attr_editor::alignment_of(m.attachment_point).1)
            .unwrap_or(a.vertical_alignment),
        backwards: a.text_generation_flags & 0x2 != 0,
        upside_down: a.text_generation_flags & 0x4 != 0,
        layer: a.common.layer.clone(),
        color: a.common.color,
        linetype: a.common.linetype.clone(),
        line_weight: a.common.line_weight,
        is_constant,
        index: 0,
        multiline: a.is_multiline || a.embedded_mtext.is_some(),
        boundary_width: a
            .embedded_mtext
            .as_ref()
            .map(|m| fmt(m.rectangle_width))
            .unwrap_or_else(|| "0".to_string()),
        annotative: crate::app::attr_editor::attribute_is_annotative(a),
        field: None,
        field_changed: false,
    }
}

/// Write one edited row back onto its attribute; returns whether anything
/// changed. Numeric fields are parsed (angles from degrees); an unparseable
/// field is left as-is. Constant attributes ignore edits to their value.
pub(crate) fn apply_attr_row(a: &mut document::entities::AttributeEntity, row: &AttrRow) -> bool {
    let mut ch = false;
    let active_value = a
        .embedded_mtext
        .as_ref()
        .map_or(a.get_value(), |m| m.value.as_str());
    if !row.is_constant && active_value != row.value {
        // An explicit edit updates both forms. An unchanged row preserves its fallback.
        a.set_value(row.value.clone());
        if let Some(m) = a.embedded_mtext.as_mut() {
            m.value = row.value.clone();
        }
        ch = true;
    }
    if a.text_style != row.text_style {
        a.text_style = row.text_style.clone();
        ch = true;
    }
    // A zero height is ignored, as the reference does; the window refuses a
    // negative one, an unreadable one, and the out-of-range factors.
    use crate::app::attr_editor::read_field;
    use crate::ui::window::attribute_editor::AttrField;
    if let Some(h) = read_field(AttrField::Height, &row.height).filter(|h| *h > 0.0) {
        if a.height != h {
            a.height = h;
            ch = true;
        }
    }
    if let Some(deg) = read_field(AttrField::Rotation, &row.rotation) {
        // 400 is kept as 40.
        let rad = deg.rem_euclid(360.0).to_radians();
        if (a.rotation - rad).abs() > 1e-12 {
            a.rotation = rad;
            ch = true;
        }
    }
    if let Some(w) = read_field(AttrField::Width, &row.width_factor)
        .filter(|w| (0.01..=100.0).contains(w) && !row.multiline)
    {
        if a.width_factor != w {
            a.width_factor = w;
            ch = true;
        }
    }
    if let Some(deg) =
        read_field(AttrField::Oblique, &row.oblique).filter(|d| d.abs() <= 85.0 && !row.multiline)
    {
        let rad = deg.to_radians();
        if (a.oblique_angle - rad).abs() > 1e-12 {
            a.oblique_angle = rad;
            ch = true;
        }
    }
    // A multi-line attribute is placed by its text box's attachment (below);
    // its own single-line justification stays as it is.
    use document::entities::{HorizontalAlignment, VerticalAlignment};
    let justification = (a.horizontal_alignment, a.vertical_alignment);
    if !row.multiline && justification != (row.h_align, row.v_align) {
        // Left goes by the start and has no alignment point to give.
        if justification == (HorizontalAlignment::Left, VerticalAlignment::Baseline) {
            a.alignment_point = a.insertion_point;
        }
        (a.horizontal_alignment, a.vertical_alignment) = (row.h_align, row.v_align);
        ch = true;
    }
    // Text generation flags: bit 0x2 = backwards, bit 0x4 = upside down.
    let new_flags = (a.text_generation_flags & !0x6)
        | if row.backwards { 0x2 } else { 0 }
        | if row.upside_down { 0x4 } else { 0 };
    if new_flags != a.text_generation_flags {
        a.text_generation_flags = new_flags;
        ch = true;
    }
    if a.common.layer != row.layer {
        a.common.layer = row.layer.clone();
        ch = true;
    }
    if a.common.color != row.color {
        a.common.color = row.color;
        a.common.color_name = None;
        a.common.color_book_handle = None;
        ch = true;
    }
    if a.common.linetype != row.linetype {
        a.common.linetype = row.linetype.clone();
        ch = true;
    }
    if a.common.line_weight != row.line_weight {
        a.common.line_weight = row.line_weight;
        ch = true;
    }
    // A multi-line attribute draws from its embedded text: it follows.
    if let Some(m) = a.embedded_mtext.as_mut() {
        if let Some(w) = read_field(AttrField::Boundary, &row.boundary_width).filter(|w| *w >= 0.0)
        {
            if m.rectangle_width != w {
                m.rectangle_width = w;
                ch = true;
            }
        }
        if m.height != a.height || m.rotation != a.rotation || m.style != a.text_style {
            m.height = a.height;
            m.rotation = a.rotation;
            m.style = a.text_style.clone();
            ch = true;
        }
        if let Some(p) = crate::app::attr_editor::attachment_for(row.h_align, row.v_align) {
            if m.attachment_point != p {
                m.attachment_point = p;
                ch = true;
            }
        }
    }
    ch
}
