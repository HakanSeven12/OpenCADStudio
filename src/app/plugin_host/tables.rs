// Layers, tables, linetypes, layouts, blocks and styles.

use super::entities::fill_scripted_hatch;
use super::validation::{block_nests, validated_layer_name, validated_symbol_name};
use super::*;

impl<'a> HostSession<'a> {
    pub fn add_layer(&mut self, config: ocs_plugin_api::host::LayerConfig) -> Option<Handle> {
        let trimmed = config.name.trim();
        if trimmed.is_empty() {
            return None;
        }

        let doc = self.document_mut();
        if doc.layers.contains(trimmed) {
            return None;
        }

        let resolved_lt = match config.linetype {
            // A name the drawing does not carry would leave the LAYER record
            // pointing at no LTYPE, so it is refused rather than written.
            Some(ref lt_name) => resolve_linetype(doc, lt_name)?,
            None => "Continuous".to_string(),
        };

        let mut layer = document::tables::Layer::new(trimmed);
        let handle = doc.allocate_handle();
        layer.handle = handle;
        layer.color = config.color.unwrap_or(document::types::Color::Index(7));
        layer.line_type = resolved_lt;
        layer.line_weight = config
            .lineweight
            .unwrap_or(document::types::LineWeight::ByLayer);
        layer.flags.off = config.off.unwrap_or(false);
        if let Some(frz) = config.frozen {
            if frz {
                layer.freeze();
            } else {
                layer.thaw();
            }
        }
        layer.flags.locked = config.locked.unwrap_or(false);
        layer.is_plottable = config.plottable.unwrap_or(true);
        layer.transparency = config
            .transparency
            .unwrap_or(document::types::Transparency::ByLayer);
        layer.description = config.description.unwrap_or_default();

        let _ = doc.layers.add(layer);

        self.app.tabs[self.tab].dirty = true;
        self.app.tabs[self.tab]
            .scene
            .invalidate_layer_dependencies(&[trimmed.to_string()]);
        self.app.refresh_layer_panel();
        self.publish_document_view();
        Some(handle)
    }

    /// Validated, undoable layer-table operations (API v7, additive). Every
    /// refusal happens before the undo step is recorded, so a failure leaves the
    /// drawing and its history untouched.
    pub fn table_operation(
        &mut self,
        operation: ocs_plugin_api::host::TableOperation,
    ) -> Result<Handle, String> {
        use ocs_plugin_api::host::TableOperation;
        let layer_handle = |doc: &Document, name: &str| -> Result<Handle, String> {
            doc.layers
                .get(name)
                .map(|layer| layer.handle)
                .ok_or_else(|| format!("layer {name:?} does not exist"))
        };
        let protected = |name: &str| {
            let name = name.trim();
            name == "0" || name.eq_ignore_ascii_case("Defpoints")
        };
        let same_name = |a: &str, b: &str| a.trim().to_uppercase() == b.trim().to_uppercase();
        let check_color = |color: &document::types::Color| match color {
            document::types::Color::ByLayer
            | document::types::Color::ByBlock
            | document::types::Color::None => {
                Err("a layer color must be an index 1-255 or an RGB value".to_owned())
            }
            document::types::Color::Index(0) => Err("a layer color index must be 1-255".to_owned()),
            _ => Ok(()),
        };
        let check_config = |config: &ocs_plugin_api::host::LayerConfig| -> Result<(), String> {
            if let Some(color) = &config.color {
                check_color(color)?;
            }
            if let Some(document::types::LineWeight::Value(value)) = config.lineweight {
                if !(0..=211).contains(&value) {
                    return Err(
                        "a layer lineweight must be between 0 and 211 (1/100 mm)".to_owned()
                    );
                }
            }
            Ok(())
        };
        match operation {
            TableOperation::LayerCreate { config } => {
                let name = validated_layer_name(&config.name)?;
                if self.document().layers.contains(&name) {
                    return Err(format!("layer {name:?} already exists"));
                }
                check_config(&config)?;
                if let Some(linetype) = &config.linetype {
                    if resolve_linetype(self.document_mut(), linetype).is_none() {
                        return Err(format!(
                            "linetype {linetype:?} does not exist in this drawing"
                        ));
                    }
                }
                self.push_undo("Create layer");
                let config = ocs_plugin_api::host::LayerConfig { name, ..config };
                self.add_layer(config)
                    .ok_or_else(|| "the layer could not be created".to_owned())
            }
            TableOperation::LayerModify { config } => {
                let name = config.name.trim().to_owned();
                let handle = layer_handle(self.document(), &name)?;
                if config.color.is_none()
                    && config.linetype.is_none()
                    && config.lineweight.is_none()
                    && config.off.is_none()
                    && config.frozen.is_none()
                    && config.locked.is_none()
                    && config.plottable.is_none()
                    && config.transparency.is_none()
                    && config.description.is_none()
                {
                    return Err("no layer properties to change".to_owned());
                }
                check_config(&config)?;
                if config.frozen == Some(true)
                    && same_name(&self.document().header.current_layer_name, &name)
                {
                    return Err("the current layer cannot be frozen".to_owned());
                }
                if let Some(linetype) = &config.linetype {
                    if resolve_linetype(self.document_mut(), linetype).is_none() {
                        return Err(format!(
                            "linetype {linetype:?} does not exist in this drawing"
                        ));
                    }
                }
                self.push_undo("Modify layer");
                if self.modify_layer(config) {
                    Ok(handle)
                } else {
                    Err("the layer could not be changed".to_owned())
                }
            }
            TableOperation::LayerRename { from, to } => {
                let handle = layer_handle(self.document(), from.trim())?;
                if protected(&from) {
                    return Err(format!("layer {:?} cannot be renamed", from.trim()));
                }
                let to = validated_layer_name(&to)?;
                if from.trim() == to {
                    return Err("the new layer name is the same as the current one".to_owned());
                }
                if !same_name(&from, &to) && self.document().layers.contains(&to) {
                    return Err(format!("layer {to:?} already exists"));
                }
                self.push_undo("Rename layer");
                if !self.app.tabs[self.tab].rename_layer(from.trim(), &to) {
                    return Err("the layer could not be renamed".to_owned());
                }
                self.finish_layer_change(&[from.trim().to_owned(), to]);
                Ok(handle)
            }
            TableOperation::LayerDelete {
                name,
                erase_objects,
            } => {
                let name = name.trim().to_owned();
                let handle = layer_handle(self.document(), &name)?;
                if protected(&name) {
                    return Err(format!("layer {name:?} cannot be deleted"));
                }
                if same_name(&self.document().header.current_layer_name, &name) {
                    return Err("the current layer cannot be deleted".to_owned());
                }
                if name.contains('|') {
                    return Err("an externally referenced layer cannot be deleted".to_owned());
                }
                let key = name.to_uppercase();
                let on_layer: Vec<Handle> = self
                    .document()
                    .entities()
                    .filter(|entity| entity.common().layer.to_uppercase() == key)
                    .map(|entity| entity.common().handle)
                    .collect();
                if !on_layer.is_empty() && !erase_objects {
                    return Err(format!(
                        "layer {name:?} still holds {} object(s); pass erase_objects=True to erase them with the layer",
                        on_layer.len()
                    ));
                }
                self.push_undo("Delete layer");
                self.document_mut().layers.remove(&name);
                if !on_layer.is_empty() {
                    self.erase_entities_recording_designations(&on_layer);
                }
                self.finish_layer_change(&[name]);
                Ok(handle)
            }
            TableOperation::LayerSetCurrent { name } => {
                let name = name.trim().to_owned();
                let handle = layer_handle(self.document(), &name)?;
                let stored = self
                    .document()
                    .layers
                    .get(&name)
                    .map(|l| l.name.clone())
                    .unwrap_or(name);
                self.app.set_current_layer_name(self.tab, &stored)?;
                Ok(handle)
            }
            other @ (TableOperation::BlockCreate { .. }
            | TableOperation::BlockModify { .. }
            | TableOperation::BlockRename { .. }
            | TableOperation::BlockDelete { .. }
            | TableOperation::BlockEntityAdd { .. }) => self.block_operation(other),
            other @ (TableOperation::LinetypeCreate { .. }
            | TableOperation::LinetypeModify { .. }
            | TableOperation::LinetypeRename { .. }
            | TableOperation::LinetypeDelete { .. }
            | TableOperation::LinetypeLoad { .. }) => self.linetype_operation(other),
            other @ (TableOperation::LayoutCreate { .. }
            | TableOperation::LayoutRename { .. }
            | TableOperation::LayoutDelete { .. }
            | TableOperation::LayoutSetCurrent { .. }
            | TableOperation::LayoutSetPage { .. }
            | TableOperation::LayoutSetPlotSettings { .. }
            | TableOperation::LayoutSetTabOrder { .. }) => self.layout_operation(other),
            TableOperation::CustomPropertiesSet { properties } => {
                self.custom_properties_set(properties)
            }
            TableOperation::BlockUnitsSet { name, units } => self.block_units_set(&name, units),
            TableOperation::BlockVisibilitySet { insert, state } => {
                self.block_visibility_set(insert, &state)
            }
            TableOperation::BlockParameterSet {
                insert,
                property,
                value,
            } => self.block_parameter_set(insert, &property, &value),
            TableOperation::GroupCreate { name, members } => self.group_create(&name, &members),
            TableOperation::GroupAppend { name, members } => self.group_append(&name, &members),
            TableOperation::GroupRemove { name, members } => self.group_remove(&name, &members),
            TableOperation::GroupDelete { name } => self.group_delete(&name),
            TableOperation::GroupRename { name, new_name } => self.group_rename(&name, &new_name),
            TableOperation::DrawingSaveAs { path } => self.drawing_save_as(&path),
            TableOperation::UcsCreate { name, origin, x_axis, y_axis } => {
                self.ucs_create(&name, origin, x_axis, y_axis)
            }
            TableOperation::AppIdCreate { name } => {
                let name = validated_symbol_name(&name, "an application name")?;
                if self.document().app_ids.contains(&name) {
                    return Err(format!("application {name:?} is already registered"));
                }
                self.push_undo("Register application");
                self.app.tabs[self.tab].scene.session.ensure_app_id(&name);
                self.app.tabs[self.tab].dirty = true;
                self.publish_document_view();
                self.document()
                    .app_ids
                    .get(&name)
                    .map(|app| app.handle)
                    .ok_or_else(|| "the application could not be registered".to_owned())
            }
            other @ TableOperation::DrawingPropertiesSet { .. } => {
                self.drawing_properties_set(other)
            }
            TableOperation::DrawingOpen { path, layout } => {
                self.drawing_open(path.trim(), layout.as_deref())
            }
            TableOperation::CivilPointStylesSet {
                object,
                style,
                label_style,
            } => self.civil_point_styles_set(object, style, label_style),
            TableOperation::CivilProfileViewStyleSet { view, style } => {
                self.civil_profile_view_style_set(view, style)
            }
            TableOperation::CivilSurfaceStyleSet { surface, style } => {
                self.civil_style_edit(surface, "Surface style", |doc| {
                    document::classes::aec::civil::set_surface_style(doc, surface, style)
                })
            }
            TableOperation::CivilAlignmentStyleSet { alignment, style } => {
                self.civil_style_edit(alignment, "Alignment style", |doc| {
                    document::classes::aec::civil::set_alignment_style(doc, alignment, style)
                })
            }
            TableOperation::CivilProfileStyleSet { profile, style } => {
                self.civil_style_edit(profile, "Profile style", |doc| {
                    document::classes::aec::civil::set_profile_style(doc, profile, style)
                })
            }
            TableOperation::CivilStyleDisplaySet { style, components, marker_kind, marker_size } => {
                self.civil_style_display_set(style, &components, marker_kind, marker_size)
            }
            TableOperation::CivilLabelStyleTextSet { style, component, height, color, orientation } => {
                self.civil_label_style_text_set(style, component, height, color, orientation)
            }
            TableOperation::CivilProfileViewStyleExaggerationSet { style, exaggeration } => {
                self.civil_style_edit(style, "Vertical exaggeration", |doc| {
                    document::classes::aec::civil::set_profile_view_style_vertical_exaggeration(doc, style, exaggeration)
                })
            }
            TableOperation::CivilSurfaceContourIntervalsSet {
                style,
                minor,
                major,
            } => {
                let (user, now) = style_modifier();
                self.civil_style_edit(style, "Surface style contours", |doc| {
                    document::classes::aec::civil::set_surface_contour_intervals(
                        doc, style, minor, major, &user, now,
                    )
                })
            }
            TableOperation::CivilSurfaceStyleComponentsSet { style, shown } => {
                let (user, now) = style_modifier();
                let shown: Vec<(usize, bool)> =
                    shown.into_iter().map(|(i, on)| (i as usize, on)).collect();
                self.civil_style_edit(style, "Surface style components", |doc| {
                    document::classes::aec::civil::set_surface_style_shown(doc, style, &shown, &user, now)
                })
            }
            TableOperation::CivilStyleDuplicate { style, name } => {
                let (user, now) = style_modifier();
                let mut copy = Handle::NULL;
                self.civil_style_edit(style, "Duplicate style", |doc| {
                    copy = document::classes::aec::civil::duplicate_style(doc, style, name.trim(), &user, now)?;
                    Ok(())
                })
                .map(|_| copy)
            }
            TableOperation::CivilTinSurfaceCreate {
                name,
                layer,
                vertices,
                triangles,
                hidden,
            } => self.civil_tin_surface_create(&name, &layer, &vertices, &triangles, hidden),
            TableOperation::CivilAlignmentCreate {
                name,
                layer,
                start_station,
                vertices,
                first_arc,
                curves,
            } => self.civil_alignment_create(name, &layer, start_station, vertices, first_arc, &curves, &[]),
            TableOperation::CivilAlignmentCreateWithEquations {
                name,
                layer,
                start_station,
                vertices,
                first_arc,
                curves,
                equations,
            } => self.civil_alignment_create(name, &layer, start_station, vertices, first_arc, &curves, &equations),
            TableOperation::CivilProfileCreate {
                alignment,
                name,
                layer,
                pvis,
                curves,
            } => self.civil_profile_create(alignment, &name, &layer, &pvis, &curves),
            TableOperation::LayerViewportColor {
                layers,
                layout,
                viewports,
                except,
                color,
            } => self.layer_viewport_color(&layers, layout.as_deref(), &viewports, &except, color),
            other => self.style_operation(other),
        }
    }

    /// Drive a real OCS command one step at a time (see
    /// `ocs_plugin_api::host::CommandRequest`). The same primitives the
    /// automation channel uses, run synchronously on this thread, so a step
    /// never waits on anything that has to arrive from outside.
    /// The user's SCRIPTCOMMANDS switch. Every route a script can take to the
    /// command line goes through this, not only `run_command`.
    pub(super) fn script_commands_allowed(&self) -> Result<(), String> {
        if self.app.prefs.script_commands {
            Ok(())
        } else {
            Err("running commands from a script is turned off (SCRIPTCOMMANDS = 0); turn it on at the command line with SCRIPTCOMMANDS 1".to_owned())
        }
    }

    /// Whether a script may run this command line.
    ///
    /// The alias is resolved first: the dispatcher resolves it too, so a
    /// denylist that reads the token as typed would let a user-defined alias
    /// (`Q` for `QUIT`, added with ALIASEDIT) walk straight past it.
    pub(super) fn script_command_allowed(&self, line: &str) -> Result<(), String> {
        self.app.check_script_command_allowed(line)
    }

    /// `TableOperation::UcsCreate`.
    fn ucs_create(
        &mut self,
        name: &str,
        origin: [f64; 3],
        x_axis: [f64; 3],
        y_axis: [f64; 3],
    ) -> Result<Handle, String> {
        let name = validated_symbol_name(name, "a UCS name")?;
        if self.document().ucss.contains(&name) {
            return Err(format!("UCS {name:?} already exists"));
        }
        let [origin, x, y] = [origin, x_axis, y_axis].map(glam::DVec3::from_array);
        let x = x.try_normalize().ok_or("the X axis has no direction")?;
        let y = y
            .try_normalize()
            .map(|y| y - x * x.dot(y))
            .filter(|y| y.length() > 1e-9)
            .ok_or("the Y axis has no direction of its own")?
            .normalize();
        if !origin.is_finite() {
            return Err("the origin is not finite".to_owned());
        }
        self.push_undo("Create UCS");
        let vector = |v: glam::DVec3| document::types::Vector3::new(v.x, v.y, v.z);
        let mut ucs =
            document::tables::Ucs::from_origin_axes(name, vector(origin), vector(x), vector(y));
        let handle = self.document_mut().allocate_handle();
        ucs.handle = handle;
        self.document_mut()
            .ucss
            .add(ucs)
            .map_err(|e| format!("the UCS could not be created: {e}"))?;
        self.app.tabs[self.tab].scene.bump_ucs_epoch();
        self.app.tabs[self.tab].dirty = true;
        self.publish_document_view();
        Ok(handle)
    }

    /// Simple linetype create/modify/rename/delete.
    pub(super) fn linetype_operation(
        &mut self,
        operation: ocs_plugin_api::host::TableOperation,
    ) -> Result<Handle, String> {
        use crate::scene::linetype_service as service;
        use ocs_plugin_api::host::TableOperation;
        let refused = |error: service::LinetypeError| error.to_string();
        match operation {
            TableOperation::LinetypeCreate {
                name,
                description,
                pattern,
            } => {
                let linetype = service::plan_create(self.document(), &name, &description, &pattern)
                    .map_err(refused)?;
                self.push_undo("Create linetype");
                let name = linetype.name.clone();
                let handle =
                    service::apply_create(self.document_mut(), linetype).map_err(refused)?;
                self.finish_linetype_change(&[name]);
                Ok(handle)
            }
            TableOperation::LinetypeModify {
                name,
                description,
                pattern,
            } => {
                let linetype = service::plan_modify(
                    self.document(),
                    &name,
                    description.as_deref(),
                    pattern.as_deref(),
                )
                .map_err(refused)?;
                self.push_undo("Modify linetype");
                let name = linetype.name.clone();
                let handle = service::apply_modify(self.document_mut(), linetype);
                self.finish_linetype_change(&[name]);
                Ok(handle)
            }
            TableOperation::LinetypeRename { from, to } => {
                if from.trim() != to.trim() && from.trim().eq_ignore_ascii_case(to.trim()) {
                    return Err("the new linetype name matches the current one (a case-only change is not supported)".to_owned());
                }
                let rename = service::plan_rename(self.document(), &from, &to).map_err(refused)?;
                self.push_undo("Rename linetype");
                let handle =
                    service::apply_rename(self.document_mut(), &rename).map_err(refused)?;
                self.finish_linetype_change(&[rename.old, rename.new]);
                Ok(handle)
            }
            TableOperation::LinetypeDelete { name } => {
                let linetype = service::plan_delete(self.document(), &name).map_err(refused)?;
                self.push_undo("Delete linetype");
                let handle = service::apply_delete(self.document_mut(), &linetype);
                self.finish_linetype_change(&[linetype.name]);
                Ok(handle)
            }
            TableOperation::LinetypeLoad { definition } => {
                let names: Vec<String> = crate::io::linetypes::source_entries(&definition)
                    .into_iter()
                    .map(|(name, _, _)| name)
                    .collect();
                let first = names.first().cloned().ok_or("the definition holds no linetype")?;
                if let Some(taken) =
                    names.iter().find(|name| self.document().line_types.get(name).is_some())
                {
                    return Err(format!("linetype {taken:?} already exists"));
                }
                self.push_undo("Load linetype");
                crate::io::linetypes::populate_document_from_source(
                    self.document_mut(),
                    &definition,
                    None,
                );
                self.finish_linetype_change(&names);
                self.document()
                    .line_types
                    .get(&first)
                    .map(|linetype| linetype.handle)
                    .ok_or_else(|| "the linetype could not be added".to_owned())
            }
            _ => Err("unsupported table operation".to_owned()),
        }
    }

    fn finish_linetype_change(&mut self, names: &[String]) {
        self.app.tabs[self.tab].dirty = true;
        self.app.tabs[self.tab]
            .scene
            .invalidate_linetype_dependencies(names);
        if self.tab == self.app.active_tab {
            self.app.sync_ribbon_layers();
            self.app.sync_ribbon_from_selection();
        }
        self.publish_document_view();
    }

    /// Paper-space layout operations (create, rename, delete, switch, page).
    /// They act on the active document because switching layouts drives the
    /// application's view state.
    pub(in crate::app) fn layout_operation(
        &mut self,
        operation: ocs_plugin_api::host::TableOperation,
    ) -> Result<Handle, String> {
        use document::objects::ObjectType;
        use ocs_plugin_api::host::TableOperation;
        if self.tab != self.app.active_tab {
            return Err(
                "layout operations act on the active document; switch to it first".to_owned(),
            );
        }
        let find = |doc: &Document, name: &str| -> Result<(String, Handle), String> {
            doc.objects
                .values()
                .find_map(|object| match object {
                    ObjectType::Layout(layout)
                        if !layout.block_record.is_null()
                            && layout.name.eq_ignore_ascii_case(name) =>
                    {
                        Some((layout.name.clone(), layout.handle))
                    }
                    _ => None,
                })
                .ok_or_else(|| format!("layout {name:?} does not exist"))
        };
        let names_taken = |app: &crate::app::OpenCADStudio, tab: usize, name: &str| {
            app.tabs[tab]
                .scene
                .layout_names()
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(name))
        };
        match operation {
            TableOperation::LayoutCreate { name } => {
                let name = validated_symbol_name(&name, "a layout name")?;
                if names_taken(self.app, self.tab, &name) {
                    return Err(format!("layout {name:?} already exists"));
                }
                self.push_undo("Create layout");
                let handle = self
                    .document_mut()
                    .add_layout(&name)
                    .map_err(|e| format!("the layout could not be created: {e}"))?;
                let flags = i16::from(self.document().header.paper_space_linetype_scaling)
                    | (i16::from(self.document().header.paper_space_limit_check) << 1);
                let plot_style = self
                    .app
                    .plot_style_panel.active_plot_style
                    .as_ref()
                    .map(|style| style.name.clone())
                    .unwrap_or_default();
                for object in self.document_mut().objects.values_mut() {
                    if let ObjectType::Layout(layout) = object {
                        if layout.name == name {
                            layout.flags = flags;
                            crate::scene::apply_default_page_setup(layout, &plot_style);
                            break;
                        }
                    }
                }
                self.app.tabs[self.tab].scene.ensure_sheet_viewport(&name);
                self.finish_layout_change();
                Ok(handle)
            }
            TableOperation::LayoutRename { from, to } => {
                let (from, handle) = find(self.document(), from.trim())?;
                if from.eq_ignore_ascii_case("Model") {
                    return Err("the Model layout cannot be renamed".to_owned());
                }
                let to = validated_symbol_name(&to, "a layout name")?;
                if to.eq_ignore_ascii_case("Model") {
                    return Err("a layout cannot be named Model".to_owned());
                }
                if from.eq_ignore_ascii_case(&to) {
                    return Err("the new layout name matches the current one (a case-only change is not supported)".to_owned());
                }
                if names_taken(self.app, self.tab, &to) {
                    return Err(format!("layout {to:?} already exists"));
                }
                self.push_undo("Rename layout");
                self.app.tabs[self.tab].scene.rename_layout(&from, &to);
                // The layout dictionary is keyed by name; keep it in step.
                let dict = self.document().header.acad_layout_dict_handle;
                if let Some(ObjectType::Dictionary(dictionary)) =
                    self.document_mut().objects.get_mut(&dict)
                {
                    for (key, _) in dictionary.entries.iter_mut() {
                        if *key == from {
                            *key = to.clone();
                        }
                    }
                }
                if self.app.tabs[self.tab].scene.session.current_layout == from {
                    self.app.tabs[self.tab].scene.set_current_layout(to);
                }
                self.finish_layout_change();
                Ok(handle)
            }
            TableOperation::LayoutDelete { name } => {
                let (name, handle) = find(self.document(), name.trim())?;
                if name.eq_ignore_ascii_case("Model") {
                    return Err("the Model layout cannot be deleted".to_owned());
                }
                self.push_undo("Delete layout");
                if self.app.tabs[self.tab].scene.session.current_layout == name {
                    let _ = self.app.on_layout_switch("Model".to_owned());
                }
                if !self.app.tabs[self.tab].scene.delete_layout(&name) {
                    return Err("the layout could not be deleted".to_owned());
                }
                self.finish_layout_change();
                Ok(handle)
            }
            TableOperation::LayoutSetTabOrder { names } => {
                let current: Vec<String> = self.app.tabs[self.tab]
                    .scene
                    .layout_names()
                    .into_iter()
                    .filter(|name| !name.eq_ignore_ascii_case("Model"))
                    .collect();
                let mut ordered = Vec::with_capacity(names.len());
                for name in &names {
                    let name = name.trim();
                    let Some(found) = current.iter().find(|n| n.eq_ignore_ascii_case(name)) else {
                        return Err(format!("layout {name:?} is not a paper-space layout"));
                    };
                    if ordered.contains(found) {
                        return Err(format!("layout {found:?} is listed twice"));
                    }
                    ordered.push(found.clone());
                }
                if let Some(missing) = current.iter().find(|n| !ordered.contains(n)) {
                    return Err(format!(
                        "the order must list every paper-space layout; {missing:?} is missing"
                    ));
                }
                if ordered == current {
                    return Ok(Handle::NULL);
                }
                self.push_undo("Layout order");
                self.app.tabs[self.tab].scene.set_layout_tab_order(&ordered);
                self.finish_layout_change();
                Ok(Handle::NULL)
            }
            TableOperation::LayoutSetCurrent { name } => {
                let name = name.trim();
                if let Some(pending) = self.app.tabs[self.tab].history.pending.as_mut() {
                    pending.switched_layout = true;
                }
                if name.eq_ignore_ascii_case("Model") {
                    let _ = self.app.on_layout_switch("Model".to_owned());
                    return Ok(Handle::NULL);
                }
                let (name, handle) = find(self.document(), name)?;
                let _ = self.app.on_layout_switch(name);
                self.publish_document_view();
                Ok(handle)
            }
            TableOperation::LayoutSetPlotSettings {
                name,
                texts,
                reals,
                ints,
            } => {
                let (name, handle) = find(self.document(), name.trim())?;
                let layout = self
                    .document()
                    .objects
                    .values()
                    .find_map(|object| match object {
                        ObjectType::Layout(layout) if layout.name == name => Some(layout),
                        _ => None,
                    })
                    .ok_or_else(|| format!("layout '{name}' not found"))?;
                let mut edited = layout.as_ref().clone();
                ocs_plugin_api::host::apply_layout_plot_settings(&mut edited, &texts, &reals, &ints)?;
                if edited == **layout {
                    return Ok(handle);
                }
                // The DXF writer repeats the plot groups a layout was read with.
                edited.raw_plot_settings_codes = None;
                self.push_undo("Layout page setup");
                for object in self.document_mut().objects.values_mut() {
                    if let ObjectType::Layout(layout) = object {
                        if layout.name == name {
                            **layout = edited;
                            break;
                        }
                    }
                }
                // A page set on a never-opened layout opens it, as PAGESETUP does.
                let scene = &mut self.app.tabs[self.tab].scene;
                if scene.layout_setup.unopened_layouts.remove(&name) {
                    scene.initialize_layout_default_viewport(&name);
                }
                self.app.tabs[self.tab]
                    .scene
                    .invalidate_display_plot_style();
                self.finish_layout_change();
                Ok(handle)
            }
            TableOperation::LayoutSetPage {
                name,
                paper_size,
                rotation,
                scale,
            } => {
                let (name, handle) = find(self.document(), name.trim())?;
                if name.eq_ignore_ascii_case("Model") {
                    return Err("the Model layout has no sheet setup".to_owned());
                }
                if paper_size.is_none() && rotation.is_none() && scale.is_none() {
                    return Err("no page setup properties to change".to_owned());
                }
                if let Some([width, height]) = paper_size {
                    if !(width.is_finite()
                        && height.is_finite()
                        && width > 0.0
                        && height > 0.0
                        && width <= 100_000.0
                        && height <= 100_000.0)
                    {
                        return Err(
                            "the paper size must be positive and at most 100000 mm each way"
                                .to_owned(),
                        );
                    }
                }
                let rotation_code = match rotation {
                    None => None,
                    Some(0) => Some(document::objects::PlotRotation::None),
                    Some(90) => Some(document::objects::PlotRotation::Degrees90),
                    Some(180) => Some(document::objects::PlotRotation::Degrees180),
                    Some(270) => Some(document::objects::PlotRotation::Degrees270),
                    Some(_) => {
                        return Err(
                            "the plot rotation must be 0, 90, 180 or 270 degrees".to_owned()
                        );
                    }
                };
                if let Some([numerator, denominator]) = scale {
                    if !(numerator.is_finite()
                        && denominator.is_finite()
                        && numerator > 0.0
                        && denominator > 0.0)
                    {
                        return Err(
                            "the plot scale numerator and denominator must be positive".to_owned()
                        );
                    }
                }
                self.push_undo("Layout page setup");
                for object in self.document_mut().objects.values_mut() {
                    let ObjectType::Layout(layout) = object else {
                        continue;
                    };
                    if layout.name != name {
                        continue;
                    }
                    if let Some([width, height]) = paper_size {
                        layout.paper_width = width;
                        layout.paper_height = height;
                        layout.paper_size = String::new();
                        // A sheet set by size alone is printable to its edges,
                        // also when a plot gave the earlier one margins.
                        layout.plot_margin_left = 0.0;
                        layout.plot_margin_bottom = 0.0;
                        layout.plot_margin_right = 0.0;
                        layout.plot_margin_top = 0.0;
                        layout.plot_origin_x = 0.0;
                        layout.plot_origin_y = 0.0;
                    }
                    if let Some(code) = rotation_code {
                        layout.plot_rotation = code.to_code();
                    }
                    if let Some([numerator, denominator]) = scale {
                        layout.plot_scale_numerator = numerator;
                        layout.plot_scale_denominator = denominator;
                        layout.plot_scale_factor = numerator / denominator;
                        layout.plot_scale_type =
                            document::objects::ScaledType::CustomScale.to_code();
                        layout.plot_flags.use_standard_scale = false;
                    }
                    let quarter_turn = layout.plot_rotation
                        == document::objects::PlotRotation::Degrees90.to_code()
                        || layout.plot_rotation
                            == document::objects::PlotRotation::Degrees270.to_code();
                    let (x, y) = if quarter_turn {
                        (layout.paper_height, layout.paper_width)
                    } else {
                        (layout.paper_width, layout.paper_height)
                    };
                    layout.min_limits = (0.0, 0.0);
                    layout.max_limits = (x, y);
                    layout.min_extents = (0.0, 0.0, 0.0);
                    layout.max_extents = (x, y, 0.0);
                    layout.raw_plot_settings_codes = None;
                    break;
                }
                // A page set on a never-opened layout opens it, as PAGESETUP does.
                let scene = &mut self.app.tabs[self.tab].scene;
                if scene.layout_setup.unopened_layouts.remove(&name) {
                    scene.initialize_layout_default_viewport(&name);
                }
                self.app.tabs[self.tab]
                    .scene
                    .invalidate_display_plot_style();
                self.finish_layout_change();
                Ok(handle)
            }
            _ => Err("unsupported table operation".to_owned()),
        }
    }

    /// `TableOperation::CustomPropertiesSet`: what DWGPROPS OK does for the
    /// Custom tab. Listed names replace a property of the same name (trimmed,
    /// ignoring case) or are appended; the rest are kept.
    fn custom_properties_set(
        &mut self,
        properties: Vec<(String, String)>,
    ) -> Result<Handle, String> {
        crate::app::drawing_properties::check_custom_names(&properties)?;
        let mut list = self.document().summary_info.custom_properties.clone();
        for (name, value) in properties {
            let key = name.trim().to_lowercase();
            match list
                .iter_mut()
                .find(|(n, _)| n.trim().to_lowercase() == key)
            {
                Some(entry) => entry.1 = value,
                None => list.push((name.trim().to_owned(), value)),
            }
        }
        if list == self.document().summary_info.custom_properties {
            return Ok(Handle::NULL);
        }
        self.push_undo("Drawing properties");
        let tab = &mut self.app.tabs[self.tab];
        tab.scene.session.document.summary_info.custom_properties = list;
        tab.dirty = true;
        // Fields showing a custom property read it again, as after DWGPROPS OK.
        tab.scene.update_summary_field_hosts();
        self.publish_document_view();
        Ok(Handle::NULL)
    }

    /// `TableOperation::BlockUnitsSet`: the Units row of the block properties.
    fn block_units_set(&mut self, name: &str, units: i16) -> Result<Handle, String> {
        let (name, handle) = editable_block(self.document(), name.trim())?;
        if !(0..=24).contains(&units) {
            return Err(format!("{units} is not an insertion units code (0-24)"));
        }
        if self.document().block_records.get(&name).map(|r| r.units) == Some(units) {
            return Ok(handle);
        }
        self.push_undo("Modify block");
        if let Some(record) = self.document_mut().block_records.get_mut(&name) {
            record.units = units;
        }
        self.finish_block_edit();
        Ok(handle)
    }

    /// `TableOperation::BlockVisibilitySet`: the Visibility row of a block
    /// reference.
    fn block_visibility_set(&mut self, insert: Handle, state: &str) -> Result<Handle, String> {
        let index = OpenCADStudio::visibility_state_index(self.document(), insert, state)?;
        let scene = &self.app.tabs[self.tab].scene;
        if scene.is_layer_locked(insert) {
            return Err(format!("entity {insert:?} is on a locked layer"));
        }
        if scene.native_edit_disabled(insert) {
            return Err(format!("entity {insert:?} cannot be edited"));
        }
        let Some(index) = index else {
            return Ok(insert);
        };
        self.push_undo("Visibility State");
        if !OpenCADStudio::set_visibility_state(&mut self.app.tabs[self.tab].scene, insert, index) {
            return Err(format!("visibility state \"{state}\" could not be shown"));
        }
        self.finish_block_change();
        self.refresh_grips_of_active_tab();
        Ok(insert)
    }

    /// `HostApi::xrefs`: the External References palette's list, a DWG
    /// xref with its model-space references and their bounds.
    pub fn xrefs(&mut self) -> Vec<ocs_plugin_api::host::XrefInfo> {
        use crate::io::xref_model::{RefKind, RefStatus};
        let entries = self.app.refresh_xref_report(self.tab);
        let scene = &self.app.tabs[self.tab].scene;
        let document = &scene.session.document;
        let model = scene.model_space_block_handle();
        entries
            .iter()
            .map(|entry| {
                let placed: Vec<&document::entities::Insert> =
                    if entry.kind == RefKind::DwgXref && entry.parent_key.is_none() {
                        document
                            .entities()
                            .filter_map(|entity| match entity {
                                EntityType::Insert(insert)
                                    if insert.common.owner_handle == model
                                        && insert.block_name.eq_ignore_ascii_case(&entry.name) =>
                                {
                                    Some(insert.as_ref())
                                }
                                _ => None,
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                let local = (entry.status == RefStatus::Loaded)
                    .then(|| document.block_records.get(&entry.name))
                    .flatten()
                    .and_then(|record| scene.visible_block_bounds(record.handle));
                let extents = local.and_then(|(lo, hi)| {
                    let mut bounds: Option<([f64; 3], [f64; 3])> = None;
                    for insert in &placed {
                        let transform = crate::scene::render_graph::insert_transform(document, insert);
                        for corner in 0..8 {
                            let pick = |bit: usize, a: f64, b: f64| if corner & bit == 0 { a } else { b };
                            let p = transform.apply(document::types::Vector3::new(
                                pick(1, lo.x, hi.x),
                                pick(2, lo.y, hi.y),
                                pick(4, lo.z, hi.z),
                            ));
                            let p = [p.x, p.y, p.z];
                            let (min, max) = bounds.get_or_insert((p, p));
                            for axis in 0..3 {
                                min[axis] = min[axis].min(p[axis]);
                                max[axis] = max[axis].max(p[axis]);
                            }
                        }
                    }
                    bounds
                });
                ocs_plugin_api::host::XrefInfo {
                    name: entry.name.clone(),
                    kind: crate::app::control::xrefs::kind_name(entry.kind).to_owned(),
                    status: crate::app::control::ref_status_name(entry.status).to_owned(),
                    saved_path: entry.saved_path.clone(),
                    resolved_path: entry.found_at.clone(),
                    nested: entry.parent_key.is_some(),
                    inserts: placed.iter().map(|insert| insert.common.handle).collect(),
                    extents,
                }
            })
            .collect()
    }

    /// `TableOperation::BlockParameterSet`: one dynamic row of a block
    /// reference, through the evaluation the Properties palette commits.
    fn block_parameter_set(
        &mut self,
        insert: Handle,
        property: &str,
        value: &str,
    ) -> Result<Handle, String> {
        use crate::scene::block_parameter_properties as native;
        use crate::scene::model::object::PropValue;
        let scene = &self.app.tabs[self.tab].scene;
        if !matches!(self.document().get_entity(insert), Some(EntityType::Insert(_))) {
            return Err(format!("entity {insert:?} is not a block reference"));
        }
        if scene.is_layer_locked(insert) {
            return Err(format!("entity {insert:?} is on a locked layer"));
        }
        if scene.native_edit_disabled(insert) {
            return Err(format!("entity {insert:?} cannot be edited"));
        }
        let tab_id = self.app.tabs[self.tab].id;
        let rows = native::properties(self.document(), None, tab_id, insert);
        let row = rows
            .into_iter()
            .find(|row| match &row.value {
                PropValue::BlockNumber { key, .. } | PropValue::BlockChoice { key, .. } => {
                    row.label.eq_ignore_ascii_case(property)
                        || native::field_id(key).eq_ignore_ascii_case(property)
                }
                _ => false,
            })
            .ok_or_else(|| format!("block reference {insert:?} has no dynamic property \"{property}\""))?;
        let (key, input) = match row.value {
            PropValue::BlockNumber { key, .. } => {
                let number =
                    crate::app::block_parameter_properties::parse_row_value(value, key.component)
                        .ok_or_else(|| format!("\"{value}\" is not a finite number"))?;
                (key, native::Input::Number(number))
            }
            PropValue::BlockChoice { key, options, .. } => {
                let index = options
                    .iter()
                    .position(|option| option.eq_ignore_ascii_case(value))
                    .ok_or_else(|| format!("\"{value}\" is not an option of \"{property}\""))?;
                (key, native::Input::Choice(index))
            }
            _ => unreachable!(),
        };
        let staged = native::evaluate(self.document(), None, key, input).map_err(str::to_owned)?;
        if let Some(staged) = staged {
            self.push_undo("Block reference parameter");
            self.app.apply_action_document_and_bump(self.tab, staged);
            self.finish_block_change();
            self.refresh_grips_of_active_tab();
        }
        Ok(insert)
    }

    /// `TableOperation::DrawingPropertiesSet`: what DWGPROPS OK does with the
    /// listed values, the custom list replaced whole when given.
    fn drawing_properties_set(
        &mut self,
        operation: ocs_plugin_api::host::TableOperation,
    ) -> Result<Handle, String> {
        use ocs_plugin_api::host::TableOperation;
        let TableOperation::DrawingPropertiesSet {
            title,
            subject,
            author,
            keywords,
            comments,
            revision_number,
            hyperlink_base,
            custom,
        } = operation
        else {
            return Err("unsupported table operation".to_owned());
        };
        let document = self.document();
        let mut info = document.summary_info.clone();
        if info.hyperlink_base.is_empty() {
            // As DWGPROPS shows it: the summary, else the header.
            info.hyperlink_base = document.header.hyperlink_base.clone();
        }
        let shown = info.clone();
        for (field, value) in [
            (&mut info.title, title),
            (&mut info.subject, subject),
            (&mut info.author, author),
            (&mut info.keywords, keywords),
            (&mut info.comments, comments),
            (&mut info.revision_number, revision_number),
            (&mut info.hyperlink_base, hyperlink_base),
        ] {
            if let Some(value) = value {
                *field = value;
            }
        }
        if let Some(list) = custom {
            crate::app::drawing_properties::check_custom_names(&list)?;
            info.custom_properties = list
                .into_iter()
                .map(|(name, value)| (name.trim().to_owned(), value))
                .collect();
        }
        if info == shown {
            return Ok(Handle::NULL);
        }
        self.push_undo("Drawing properties");
        let tab = &mut self.app.tabs[self.tab];
        let document = &mut tab.scene.session.document;
        document.header.hyperlink_base = info.hyperlink_base.clone();
        document.summary_info = info;
        tab.dirty = true;
        // Fields showing Title, Author or a custom property read it again.
        tab.scene.update_summary_field_hosts();
        self.publish_document_view();
        Ok(Handle::NULL)
    }

    /// `TableOperation::DrawingOpen`: what opening a sheet from the sheet set
    /// manager does — the tab already showing the drawing, else the drawing
    /// opened — driven to the end so the drawing is active on return.
    fn drawing_open(&mut self, path: &str, layout: Option<&str>) -> Result<Handle, String> {
        use crate::app::Message;
        use crate::ui::messages::{FileOpenMsg, TabMsg};
        if self.step_lent() {
            return Err("a plugin that sets up the sheets cannot open a drawing".to_owned());
        }
        let path = std::path::PathBuf::from(path);
        let tab = match self.app.tab_showing(&path) {
            Some(k) => k,
            None => {
                if !path.is_file() {
                    return Err(format!("drawing {:?} does not exist", path.display().to_string()));
                }
                let task = self.app.update(Message::FileOpen(FileOpenMsg::OpenRecent(path.clone())));
                self.app.drive_headless_task(task)?;
                self.app
                    .tab_showing(&path)
                    .ok_or_else(|| format!("drawing {:?} did not open", path.display().to_string()))?
            }
        };
        if self.app.active_tab != tab {
            let task = self.app.update(Message::Tab(TabMsg::Switch(tab)));
            self.app.drive_headless_task(task)?;
        }
        self.tab = tab;
        // Its sheet-set fields as the Sheet Set Manager's open leaves them.
        self.app.refresh_open_sheet_fields(tab);
        match layout {
            Some(name) => self.table_operation(ocs_plugin_api::host::TableOperation::LayoutSetCurrent {
                name: name.to_owned(),
            }),
            None => {
                self.publish_document_view();
                Ok(Handle::NULL)
            }
        }
    }

    /// `TableOperation::CivilPointStylesSet`: the styles a point group's
    /// properties (or a COGO point's label style) set, in one undo step.
    fn civil_point_styles_set(
        &mut self,
        object: Handle,
        style: Option<Handle>,
        label_style: Option<Handle>,
    ) -> Result<Handle, String> {
        use document::classes::aec::civil as c3d;
        use document::objects::ObjectType;
        let doc = &self.app.tabs[self.tab].scene.session.document;
        // A point group keeps the style it is not given.
        let group = match doc.objects.get(&object) {
            Some(ObjectType::Civil(a)) if a.dxf_name == "AECC_POINT_PG" => {
                let refs = a.decode().handles;
                Some((
                    style.map_or(refs.get(1).copied().unwrap_or(0), |h| h.value()),
                    label_style.map_or(refs.first().copied().unwrap_or(0), |h| h.value()),
                ))
            }
            _ => None,
        };
        let point_label = match (group, style, label_style) {
            (Some(_), _, _) => None,
            (None, Some(_), _) => {
                return Err("a COGO point takes a label style only; its point group gives the point style".to_owned())
            }
            (None, None, None) => return Err("no style given".to_owned()),
            (None, None, Some(label)) => Some(label),
        };
        let own_scope = !self.undo_group_open();
        self.push_undo("Civil point styles");
        let doc = &mut self.app.tabs[self.tab].scene.session.document;
        let result = match (group, point_label) {
            (Some((style, label)), _) => c3d::set_point_group_styles(doc, object, style, label),
            (None, Some(label)) => c3d::set_cogo_point_label_style(doc, object, label),
            (None, None) => unreachable!("checked above"),
        };
        if let Err(error) = result {
            if own_scope {
                self.app.discard_last_undo_entry(self.tab);
            }
            return Err(error.to_string());
        }
        self.app.tabs[self.tab].dirty = true;
        self.app.tabs[self.tab].scene.bump_geometry();
        self.publish_document_view();
        Ok(object)
    }

    /// `TableOperation::CivilProfileViewStyleSet`: a profile view's style,
    /// in one undo step. The codec checks the view and the style before it
    /// writes anything.
    fn civil_profile_view_style_set(&mut self, view: Handle, style: Handle) -> Result<Handle, String> {
        let own_scope = !self.undo_group_open();
        self.push_undo("Profile view style");
        let doc = &mut self.app.tabs[self.tab].scene.session.document;
        if let Err(error) = document::classes::aec::civil::set_profile_view_style(doc, view, style) {
            if own_scope {
                self.app.discard_last_undo_entry(self.tab);
            }
            return Err(error.to_string());
        }
        self.app.tabs[self.tab].dirty = true;
        self.app.tabs[self.tab].scene.bump_geometry();
        self.publish_document_view();
        Ok(view)
    }

    /// `TableOperation::CivilStyleDisplaySet`: layers and linetypes are found
    /// by name; the codec checks the rest before it writes anything.
    fn civil_style_display_set(
        &mut self,
        style: Handle,
        components: &[ocs_plugin_api::host::CivilStyleComponent],
        marker_kind: Option<u16>,
        marker_size: Option<f64>,
    ) -> Result<Handle, String> {
        use document::classes::aec::civil::{set_style_display, StyleComponentEdit, StyleDisplayEdit};
        if components.is_empty() && marker_kind.is_none() && marker_size.is_none() {
            return Err("nothing to change is given".to_owned());
        }
        let doc = self.document();
        let mut edit = StyleDisplayEdit {
            components: Vec::with_capacity(components.len()),
            marker_kind: marker_kind.map(u32::from),
            marker_size,
        };
        for c in components {
            let layer = match &c.layer {
                Some(name) => Some(doc.layers.get(name).ok_or_else(|| format!("no layer named {name:?}"))?.handle),
                None => None,
            };
            let linetype = match &c.linetype {
                Some(name) => Some(doc.line_types.get(name).ok_or_else(|| format!("no linetype named {name:?}"))?.handle),
                None => None,
            };
            edit.components.push(StyleComponentEdit {
                list: usize::from(c.view),
                index: usize::from(c.index),
                visible: c.visible,
                color: c.color,
                layer,
                linetype,
                lineweight: c.lineweight,
                linetype_scale: c.linetype_scale,
            });
        }
        let (user, now) = style_modifier();
        self.civil_style_edit(style, "Civil style display", |doc| set_style_display(doc, style, &edit, &user, now))
    }

    /// `TableOperation::CivilLabelStyleTextSet`.
    fn civil_label_style_text_set(
        &mut self,
        style: Handle,
        component: Option<u16>,
        height: Option<f64>,
        color: Option<document::types::Color>,
        orientation: Option<u8>,
    ) -> Result<Handle, String> {
        use document::classes::aec::civil::{label_style, set_label_style};
        if height.is_none() && color.is_none() && orientation.is_none() {
            return Err("nothing to change is given".to_owned());
        }
        if height.is_some_and(|h| !(h.is_finite() && h > 0.0)) {
            return Err("a text height is a positive number".to_owned());
        }
        if orientation.is_some_and(|o| o > 2) {
            return Err("an orientation is 0 the object, 1 the view or 2 the world".to_owned());
        }
        let texts = label_style(self.document(), style).ok_or("not a label style")?.components.len();
        let chosen = match component.map(usize::from) {
            Some(k) if k < texts => k..k + 1,
            Some(_) => return Err("the label style has no such text component".to_owned()),
            None => 0..texts,
        };
        if chosen.is_empty() && (height.is_some() || color.is_some()) {
            return Err("the label style has no text component".to_owned());
        }
        self.civil_style_edit(style, "Label style text", |doc| {
            set_label_style(doc, style, |s| {
                for text in &mut s.components[chosen] {
                    text.height = height.or(text.height);
                    text.text_color = color.or(text.text_color);
                }
                s.settings.orientation = orientation.map(i32::from).or(s.settings.orientation);
            })
        })
    }

    /// A civil object's style or a civil style changed by `edit`, in one
    /// undo step; returns `object`. The codec checks the record before it
    /// writes anything.
    fn civil_style_edit(
        &mut self,
        object: Handle,
        label: &str,
        edit: impl FnOnce(&mut document::CadDocument) -> Result<(), document::error::DxfError>,
    ) -> Result<Handle, String> {
        let own_scope = !self.undo_group_open();
        self.push_undo(label);
        if let Err(error) = edit(&mut self.app.tabs[self.tab].scene.session.document) {
            if own_scope {
                self.app.discard_last_undo_entry(self.tab);
            }
            return Err(error.to_string());
        }
        self.app.tabs[self.tab].dirty = true;
        self.app.tabs[self.tab].scene.bump_geometry();
        self.publish_document_view();
        Ok(object)
    }

    /// `TableOperation::CivilTinSurfaceCreate`: the surface LANDXMLIMPORT
    /// makes of a file's triangles, in one undo step. Everything the request
    /// itself can get wrong is checked before anything is written.
    fn civil_tin_surface_create(
        &mut self,
        name: &str,
        layer: &str,
        vertices: &[[f64; 3]],
        triangles: &[[u32; 3]],
        hidden: Vec<bool>,
    ) -> Result<Handle, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("a surface needs a name".to_owned());
        }
        let doc = self.document();
        if crate::app::commands::surfaces::surfaces(doc)
            .iter()
            .any(|(taken, _)| taken.eq_ignore_ascii_case(name))
        {
            return Err(format!("a surface named {name:?} already exists"));
        }
        if !doc.layers.contains(layer) {
            return Err(format!("layer {layer:?} does not exist"));
        }
        if triangles.is_empty() {
            return Err("a surface needs at least one triangle".to_owned());
        }
        if !hidden.is_empty() && hidden.len() != triangles.len() {
            return Err(format!(
                "hidden has {} flag(s) for {} triangle(s): give one per triangle, or none",
                hidden.len(),
                triangles.len()
            ));
        }
        if let Some(i) = vertices.iter().position(|v| v.iter().any(|c| !c.is_finite())) {
            return Err(format!("vertex {i} is not a finite point"));
        }
        if let Some(i) = triangles
            .iter()
            .position(|t| t.iter().any(|v| *v as usize >= vertices.len()))
        {
            return Err(format!(
                "triangle {i} names a vertex outside the {} given",
                vertices.len()
            ));
        }
        let points: Vec<document::types::Vector3> = vertices
            .iter()
            .map(|[x, y, z]| document::types::Vector3::new(*x, *y, *z))
            .collect();
        let faces: Vec<[usize; 3]> = triangles.iter().map(|t| t.map(|v| v as usize)).collect();
        let hidden = if hidden.is_empty() {
            vec![false; faces.len()]
        } else {
            hidden
        };
        let own_scope = !self.undo_group_open();
        self.push_undo("Create surface");
        let doc = &mut self.app.tabs[self.tab].scene.session.document;
        let handle = match document::classes::aec::civil::add_tin_surface_from_triangles(
            doc,
            name,
            &points,
            &faces,
            &hidden,
            Some(layer),
        ) {
            Ok(handle) => handle,
            Err(error) => {
                if own_scope {
                    self.app.discard_last_undo_entry(self.tab);
                }
                return Err(match error {
                    document::error::DxfError::Parse(message) => message,
                    error => error.to_string(),
                });
            }
        };
        self.app.tabs[self.tab].dirty = true;
        self.app.tabs[self.tab]
            .scene
            .bump_entities(&[(handle, crate::scene::ChangeKind::Added)]);
        self.publish_document_view();
        Ok(handle)
    }

    /// `TableOperation::CivilAlignmentCreate`: the alignment LANDXMLIMPORT
    /// makes of a file's geometry, in one undo step. Everything the request
    /// itself can get wrong is checked before anything is written.
    fn civil_alignment_create(
        &mut self,
        name: String,
        layer: &str,
        start_station: f64,
        vertices: Vec<[f64; 2]>,
        first_arc: Option<[f64; 2]>,
        curves: &[ocs_plugin_api::host::CivilAlignmentCurve],
        equations: &[ocs_plugin_api::host::CivilStationEquation],
    ) -> Result<Handle, String> {
        use ocs_plugin_api::host::CivilAlignmentCurve as Curve;
        use ocs_survey::alignment_in::{Alignment, Corner, StationEquation};
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err("an alignment needs a name".to_owned());
        }
        if !self.document().layers.contains(layer) {
            return Err(format!("layer {layer:?} does not exist"));
        }
        if vertices.len() < 2 {
            return Err("an alignment needs at least two vertices".to_owned());
        }
        if curves.len() != vertices.len() - 2 {
            return Err(format!(
                "{} curve(s) for {} vertices: give one per inner vertex, {}",
                curves.len(),
                vertices.len(),
                vertices.len() - 2
            ));
        }
        if !start_station.is_finite() {
            return Err("start_station is not a finite number".to_owned());
        }
        let finite = |p: &[f64; 2]| p.iter().all(|c| c.is_finite());
        if let Some(i) = vertices.iter().position(|p| !finite(p)) {
            return Err(format!("vertex {i} is not a finite point"));
        }
        if first_arc.is_some_and(|p| !finite(&p)) {
            return Err("first_arc is not a finite point".to_owned());
        }
        let positive = |v: f64| v.is_finite() && v > 0.0;
        let mut corners = Vec::with_capacity(curves.len());
        for (i, curve) in curves.iter().enumerate() {
            corners.push(match *curve {
                Curve::None => Corner::Sharp,
                Curve::Arc { radius } if positive(radius) => Corner::Arc(radius),
                Curve::SpiralCurveSpiral {
                    spiral_in,
                    radius,
                    spiral_out,
                } if positive(spiral_in) && positive(radius) && positive(spiral_out) => Corner::Spiral {
                    spiral_in,
                    radius,
                    spiral_out,
                },
                Curve::FixedArc { mid } if finite(&mid) => Corner::ArcToNext { mid },
                Curve::FixedArc { .. } => {
                    return Err(format!("curve {i}: mid is not a finite point"))
                }
                _ => {
                    return Err(format!(
                        "curve {i}: a radius and a spiral length must be greater than 0"
                    ))
                }
            });
        }
        for (i, e) in equations.iter().enumerate() {
            if !(e.along.is_finite() && e.along > 0.0 && e.ahead.is_finite()) {
                return Err(format!("equation {i}: along must be greater than 0 and ahead a finite number"));
            }
            if i > 0 && e.along <= equations[i - 1].along {
                return Err(format!("equation {i}: along must be greater than the one before"));
            }
        }
        let alignment = Alignment {
            name,
            start_chainage: start_station,
            equations: equations
                .iter()
                .map(|e| StationEquation { along: e.along, ahead: e.ahead, increasing: e.increasing })
                .collect(),
            vertices,
            first_arc,
            corners,
            profiles: Vec::new(),
        };
        let own_scope = !self.undo_group_open();
        self.push_undo("Create alignment");
        let doc = &mut self.app.tabs[self.tab].scene.session.document;
        let mut errors = Vec::new();
        let made = crate::app::commands::alignment_import::add_all(
            doc,
            std::slice::from_ref(&alignment),
            |_| layer.to_owned(),
            &mut errors,
        );
        let Some(handle) = made.handles.first().copied() else {
            if own_scope {
                self.app.discard_last_undo_entry(self.tab);
            }
            return Err(if errors.is_empty() {
                "the alignment could not be created".to_owned()
            } else {
                errors.join("; ")
            });
        };
        if !errors.is_empty() {
            // An equation the codec refused: take the alignment back rather
            // than leave it without its stationing (#5341). Inside the
            // plugin's own undo group, the group holds it.
            if own_scope {
                let visible = std::mem::replace(&mut self.app.active_tab, self.tab);
                self.app.undo_entries_reported(1, false);
                drop(self.app.tabs[self.tab].history.take_redo());
                self.app.active_tab = visible;
                self.publish_document_view();
            }
            return Err(errors.join("; "));
        }
        self.app.tabs[self.tab].dirty = true;
        self.app.tabs[self.tab]
            .scene
            .bump_entities(&[(handle, crate::scene::ChangeKind::Added)]);
        self.publish_document_view();
        Ok(handle)
    }

    /// `TableOperation::CivilProfileCreate`: a layout profile on an
    /// alignment, in one undo step. Everything the request itself can get
    /// wrong is checked before anything is written.
    fn civil_profile_create(
        &mut self,
        alignment: Handle,
        name: &str,
        layer: &str,
        pvis: &[[f64; 2]],
        curves: &[ocs_plugin_api::host::CivilProfileCurve],
    ) -> Result<Handle, String> {
        use document::classes::aec::civil as c3d;
        use ocs_plugin_api::host::CivilProfileCurve as Curve;
        let name = name.trim();
        if name.is_empty() {
            return Err("a profile needs a name".to_owned());
        }
        let doc = self.document();
        let is_alignment = match doc.get_entity(alignment) {
            Some(document::EntityType::Extended(x)) => match &x.data {
                document::entities::ExtendedEntityData::Civil(a) => a.alignment_name().is_some(),
                _ => false,
            },
            _ => false,
        };
        if !is_alignment {
            return Err(format!("{:X} is not an alignment", alignment.value()));
        }
        if !doc.layers.contains(layer) {
            return Err(format!("layer {layer:?} does not exist"));
        }
        if pvis.len() < 2 {
            return Err("a profile needs at least two PVIs".to_owned());
        }
        if curves.len() != pvis.len() - 2 {
            return Err(format!(
                "{} curve(s) for {} PVIs: give one per inner PVI, {}",
                curves.len(),
                pvis.len(),
                pvis.len() - 2
            ));
        }
        if let Some(i) = pvis.iter().position(|p| p.iter().any(|c| !c.is_finite())) {
            return Err(format!("PVI {i} is not a finite station and elevation"));
        }
        let positive = |v: f64| v.is_finite() && v > 0.0;
        let mut vertical = Vec::with_capacity(curves.len());
        for (i, curve) in curves.iter().enumerate() {
            vertical.push(match *curve {
                Curve::None => c3d::VerticalCurve::None,
                Curve::Parabola { length } if positive(length) => c3d::VerticalCurve::Parabola(length),
                Curve::Asymmetric { before, after } if positive(before) && positive(after) => {
                    c3d::VerticalCurve::Asymmetric { before, after }
                }
                Curve::Circular { radius } if positive(radius) => c3d::VerticalCurve::Circular(radius),
                _ => {
                    return Err(format!(
                        "curve {i}: a length and a radius must be greater than 0"
                    ))
                }
            });
        }
        let points: Vec<document::types::Vector2> = pvis
            .iter()
            .map(|[station, elevation]| document::types::Vector2::new(*station, *elevation))
            .collect();
        let own_scope = !self.undo_group_open();
        self.push_undo("Create profile");
        let doc = &mut self.app.tabs[self.tab].scene.session.document;
        let handle = match c3d::add_profile_with_curves(doc, alignment, name, &points, &vertical, Some(layer)) {
            Ok(handle) => handle,
            Err(error) => {
                if own_scope {
                    self.app.discard_last_undo_entry(self.tab);
                }
                return Err(match error {
                    document::error::DxfError::Parse(message) => message,
                    error => error.to_string(),
                });
            }
        };
        self.app.tabs[self.tab].dirty = true;
        self.app.tabs[self.tab]
            .scene
            .bump_entities(&[(handle, crate::scene::ChangeKind::Added)]);
        self.publish_document_view();
        Ok(handle)
    }

    /// `TableOperation::LayerViewportColor`: what VPLAYER COLOR writes, for
    /// every matching layer in every target viewport, under one undo step.
    /// Everything is checked before anything is written.
    fn layer_viewport_color(
        &mut self,
        layers: &str,
        layout: Option<&str>,
        viewports: &[Handle],
        except: &[Handle],
        color: document::types::Color,
    ) -> Result<Handle, String> {
        use document::objects::{KnownXRecordKind as Kind, ObjectType, XRecordValue as Value};
        let packed = crate::scene::view::render::pack_layer_override_color(&color)
            .ok_or_else(|| "the colour must be an index 1-255 or a true colour".to_owned())?;
        let patterns: Vec<&str> = layers
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();
        if patterns.is_empty() {
            return Err("no layer name or pattern given".to_owned());
        }
        let doc = self.document();
        let layer_handles: Vec<Handle> = doc
            .layers
            .iter()
            .filter(|l| {
                patterns
                    .iter()
                    .any(|p| ocs_base::wildcard::wildcard_match_with_digits(&l.name, p))
            })
            .map(|l| l.handle)
            .collect();
        if layer_handles.is_empty() {
            return Err(format!("no layer matches {layers:?}"));
        }
        let layout = layout.map(str::trim).filter(|n| !n.is_empty());
        let blocks: Vec<Handle> = doc
            .objects
            .values()
            .filter_map(|object| match object {
                ObjectType::Layout(l)
                    if !l.block_record.is_null()
                        && !l.name.eq_ignore_ascii_case("Model")
                        && layout.is_none_or(|n| l.name.eq_ignore_ascii_case(n)) =>
                {
                    Some(l.block_record)
                }
                _ => None,
            })
            .collect();
        if let Some(name) = layout {
            if blocks.is_empty() {
                return Err(format!("paper-space layout {name:?} does not exist"));
            }
        }
        let floating: Vec<Handle> = doc
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Viewport(vp)
                    if blocks.contains(&vp.common.owner_handle)
                        && !crate::scene::Scene::is_sheet_viewport(doc, vp) =>
                {
                    Some(vp.common.handle)
                }
                _ => None,
            })
            .collect();
        if let Some(missing) = viewports.iter().find(|h| !floating.contains(h)) {
            return Err(format!(
                "{missing:?} is not a floating viewport of the layout(s) named"
            ));
        }
        let targets: Vec<Handle> = floating
            .into_iter()
            .filter(|h| viewports.is_empty() || viewports.contains(h))
            .filter(|h| !except.contains(h))
            .collect();
        if targets.is_empty() {
            return Err("no viewport to apply the colour to".to_owned());
        }
        self.push_undo("VPLAYER");
        let doc = self.document_mut();
        for layer in &layer_handles {
            for vp in &targets {
                doc.set_layer_viewport_override(
                    *layer,
                    Kind::LayerViewportColorOverride,
                    *vp,
                    Value::Int32(packed),
                );
            }
        }
        let tab = &mut self.app.tabs[self.tab];
        tab.dirty = true;
        tab.scene.bump_geometry();
        let doc_layers = tab.scene.session.document.layers.clone();
        let vp_info = tab.scene.viewport_list();
        tab.layers.sync_with_viewports(&doc_layers, vp_info);
        self.publish_document_view();
        Ok(Handle::NULL)
    }

    fn finish_layout_change(&mut self) {
        self.app.tabs[self.tab].dirty = true;
        // The layout tab bar reads `cached_layout_names`, keyed on this epoch.
        self.app.tabs[self.tab].scene.bump_layout_epoch();
        self.app.tabs[self.tab].scene.bump_geometry();
        self.publish_document_view();
    }

    /// Block definition operations: create from entities, modify settings,
    /// rename (inserts follow) and delete an unreferenced definition.
    fn block_operation(
        &mut self,
        operation: ocs_plugin_api::host::TableOperation,
    ) -> Result<Handle, String> {
        use document::entities::EntityType as E;
        use ocs_plugin_api::host::TableOperation;
        match operation {
            TableOperation::BlockCreate {
                name,
                entities,
                base_point,
                erase_originals,
                description,
            } => {
                let name = validated_symbol_name(&name, "a block name")?;
                if name.starts_with('*') {
                    return Err("a block name cannot start with '*'".to_owned());
                }
                if self.document().block_records.get(&name).is_some() {
                    return Err(format!("block {name:?} already exists"));
                }
                if base_point.iter().any(|v| !v.is_finite()) {
                    return Err("the block base point must be finite".to_owned());
                }
                if entities.is_empty() {
                    return Err("a block needs at least one entity".to_owned());
                }
                let mut seen = std::collections::HashSet::new();
                let mut sources = Vec::with_capacity(entities.len());
                for handle in &entities {
                    if !seen.insert(handle.value()) {
                        return Err(format!("entity {} is listed twice", handle.value()));
                    }
                    let entity = self
                        .document()
                        .get_entity(*handle)
                        .ok_or_else(|| format!("entity {} does not exist", handle.value()))?;
                    let owner = entity.common().owner_handle;
                    let in_canvas = self
                        .document()
                        .block_records
                        .iter()
                        .any(|record| record.handle == owner && record.is_layout());
                    if !in_canvas {
                        return Err(format!(
                            "entity {} is not in model or paper space",
                            handle.value()
                        ));
                    }
                    if matches!(
                        entity,
                        E::Viewport(_)
                            | E::Block(_)
                            | E::BlockEnd(_)
                            | E::AttributeEntity(_)
                            | E::Unknown(_)
                    ) {
                        return Err(format!(
                            "entity {} of this kind cannot be placed in a block",
                            handle.value()
                        ));
                    }
                    sources.push(entity.clone());
                }
                if let Some(text) = &description {
                    if text.chars().any(|c| c.is_control() && c != '\n') {
                        return Err(
                            "a block description cannot contain control characters".to_owned()
                        );
                    }
                }
                self.push_undo("Create block");
                let base = glam::DVec3::new(base_point[0], base_point[1], base_point[2]);
                self.app.tabs[self.tab]
                    .scene
                    .define_block_from_owned_entities(sources, &name, base)?;
                let (stored, handle) = editable_block(self.document(), &name)?;
                if let Some(record) = self.document_mut().block_records.get_mut(&stored) {
                    record.base_point =
                        document::types::Vector3::new(base_point[0], base_point[1], base_point[2]);
                    if let Some(text) = description {
                        record.description = text;
                    }
                }
                let marker = self
                    .document()
                    .block_records
                    .get(&stored)
                    .map(|r| r.block_entity_handle);
                if let Some(marker) = marker {
                    if let Some(E::Block(block)) = self.document_mut().get_entity_mut(marker) {
                        block.base_point = document::types::Vector3::new(
                            base_point[0],
                            base_point[1],
                            base_point[2],
                        );
                    }
                }
                if erase_originals {
                    self.erase_entities_recording_designations(&entities);
                }
                self.finish_block_edit();
                Ok(handle)
            }
            TableOperation::BlockEntityAdd { block, entity }
                if block.trim().eq_ignore_ascii_case("*Model_Space") =>
            {
                let handle = self.add_entity_in(entity, true);
                if handle.is_null() {
                    return Err("the drawing did not take the entity".to_owned());
                }
                Ok(handle)
            }
            TableOperation::BlockEntityAdd { block, mut entity } => {
                let (name, record_handle) = editable_block(self.document(), block.trim())?;
                if matches!(
                    entity,
                    E::Viewport(_)
                        | E::Block(_)
                        | E::BlockEnd(_)
                        | E::AttributeEntity(_)
                        | E::Unknown(_)
                        | E::RasterImage(_)
                ) {
                    return Err(
                        "an entity of this kind cannot be added to a block from a script"
                            .to_owned(),
                    );
                }
                if self.app.tabs[self.tab].scene.block_edit.block_edit_block.is_some() {
                    return Err(
                        "finish the open block editor before adding entities to a block".to_owned(),
                    );
                }
                if let E::Insert(insert) = &entity {
                    if insert.block_name.eq_ignore_ascii_case(&name)
                        || block_nests(self.document(), &insert.block_name, &name, 0)
                    {
                        return Err(format!(
                            "inserting {:?} into {name:?} would nest a block inside itself",
                            insert.block_name
                        ));
                    }
                }
                entity.common_mut().owner_handle = record_handle;
                fill_scripted_hatch(&mut entity)?;
                // As in a space, a hatch may get its boundary after it is made.
                if !matches!(&entity, E::Hatch(hatch) if hatch.paths.is_empty()) {
                    ocs_plugin_api::entity_coverage::validate_new_canvas_entity(&entity)?;
                }
                ocs_plugin_api::entity_coverage::bind_canvas_entity_references(
                    self.document(),
                    &mut entity,
                )?;
                if self
                    .document()
                    .layers
                    .get(&entity.common().layer)
                    .is_some_and(|layer| layer.is_locked())
                {
                    return Err(format!("layer {:?} is locked", entity.common().layer));
                }
                self.push_undo("Add to block");
                entity.common_mut().handle = Handle::NULL;
                entity.common_mut().owner_handle = record_handle;
                // The scene routes an add into the block being edited; reuse that
                // path so the entity gets the same preparation as any new entity.
                self.app.tabs[self.tab].scene.block_edit.block_edit_block = Some(record_handle);
                let handle = self.add_entity(entity);
                self.app.tabs[self.tab].scene.block_edit.block_edit_block = None;
                if handle.is_null() {
                    return Err(format!("the entity could not be added to block {name:?}"));
                }
                self.finish_block_change();
                Ok(handle)
            }
            TableOperation::BlockModify {
                name,
                description,
                explodable,
                scale_uniformly,
            } => {
                let (name, handle) = editable_block(self.document(), name.trim())?;
                if description.is_none() && explodable.is_none() && scale_uniformly.is_none() {
                    return Err("no block properties to change".to_owned());
                }
                if let Some(text) = &description {
                    if text.chars().any(|c| c.is_control() && c != '\n') {
                        return Err(
                            "a block description cannot contain control characters".to_owned()
                        );
                    }
                }
                self.push_undo("Modify block");
                if let Some(record) = self.document_mut().block_records.get_mut(&name) {
                    if let Some(text) = description {
                        record.description = text;
                    }
                    if let Some(value) = explodable {
                        record.explodable = value;
                    }
                    if let Some(value) = scale_uniformly {
                        record.scale_uniformly = value;
                    }
                }
                self.finish_block_edit();
                Ok(handle)
            }
            TableOperation::BlockRename { from, to } => {
                let from = from.trim().to_owned();
                let to = to.trim().to_owned();
                let open_edits = self.open_block_edits();
                let handle = self
                    .document()
                    .block_records
                    .get(&from)
                    .map(|record| record.handle)
                    .unwrap_or(Handle::NULL);
                let own_scope = !self.undo_group_open();
                self.push_undo(&format!("Rename block {from} to {to}"));
                match crate::scene::block_service::rename(
                    &mut self.app.tabs[self.tab].scene,
                    &from,
                    &to,
                    &open_edits,
                ) {
                    Ok(_) => {
                        self.finish_block_change();
                        Ok(handle)
                    }
                    Err(error) => {
                        if own_scope {
                            self.app.discard_last_undo_entry(self.tab);
                        }
                        Err(error.to_string())
                    }
                }
            }
            TableOperation::BlockDelete { name } => {
                let name = name.trim().to_owned();
                // The external API has no force flag, so a referenced block is
                // always refused here — same rule as the palette.
                let open_edits = self.open_block_edits();
                let handle = self
                    .document()
                    .block_records
                    .get(&name)
                    .map(|record| record.handle)
                    .unwrap_or(Handle::NULL);
                let own_scope = !self.undo_group_open();
                self.push_undo(&format!("Delete block {name}"));
                match crate::scene::block_service::delete(
                    &mut self.app.tabs[self.tab].scene,
                    &name,
                    crate::scene::block_service::DeleteOptions {
                        force: false,
                        open_edits: &open_edits,
                    },
                ) {
                    Ok(_) => {
                        self.finish_block_change();
                        Ok(handle)
                    }
                    Err(error) => {
                        if own_scope {
                            self.app.discard_last_undo_entry(self.tab);
                        }
                        Err(error.to_string())
                    }
                }
            }
            _ => Err("unsupported table operation".to_owned()),
        }
    }

    /// Block records this document has open in a BEDIT session. Nested
    /// sessions all count, so the whole stack is handed to the block service,
    /// which refuses delete/rename and skips PURGE for every one of them.
    fn open_block_edits(&self) -> Vec<Handle> {
        self.app.tabs[self.tab]
            .block_edits
            .iter()
            .map(|session| session.br_handle)
            .collect()
    }

    /// After a change that draws nothing by itself, or that named the
    /// objects it changed: the display of all others stays as it is.
    fn finish_block_edit(&mut self) {
        self.app.tabs[self.tab].dirty = true;
        self.publish_document_view();
    }

    fn finish_block_change(&mut self) {
        self.app.tabs[self.tab].dirty = true;
        self.app.tabs[self.tab].scene.invalidate_dependency_index();
        self.app.tabs[self.tab].scene.bump_geometry();
        self.publish_document_view();
    }

    /// Text and dimension style operations. They act on the active document
    /// because the shared style machinery (in-use scan, rename, ribbon sync) is
    /// keyed by the active tab.
    fn style_operation(
        &mut self,
        operation: ocs_plugin_api::host::TableOperation,
    ) -> Result<Handle, String> {
        use crate::app::style_ops::StyleKind;
        use ocs_plugin_api::host::{TableOperation, TableStyleKind};
        if self.tab != self.app.active_tab {
            return Err(
                "style operations act on the active document; switch to it first".to_owned(),
            );
        }
        let kind_of = |kind: TableStyleKind| match kind {
            TableStyleKind::Text => StyleKind::Text,
            TableStyleKind::Dim => StyleKind::Dim,
        };
        let stored = |doc: &Document,
                      kind: TableStyleKind,
                      name: &str|
         -> Result<(String, Handle), String> {
            let found = match kind {
                TableStyleKind::Text => doc
                    .text_styles
                    .get(name)
                    .map(|s| (s.name.clone(), s.handle)),
                TableStyleKind::Dim => doc.dim_styles.get(name).map(|s| (s.name.clone(), s.handle)),
            };
            found.ok_or_else(|| {
                format!(
                    "{} style {name:?} does not exist",
                    match kind {
                        TableStyleKind::Text => "text",
                        TableStyleKind::Dim => "dimension",
                    }
                )
            })
        };
        match operation {
            TableOperation::TextStyleCreate { config } => {
                let name = validated_symbol_name(&config.name, "a text style name")?;
                if self.app.style_exists(StyleKind::Text, &name) {
                    return Err(format!("text style {name:?} already exists"));
                }
                let mut style = document::tables::TextStyle::new(name.clone());
                apply_text_style_config(&mut style, &config)?;
                self.push_undo("Create text style");
                let handle = self.document_mut().allocate_handle();
                style.handle = handle;
                self.document_mut()
                    .text_styles
                    .add(style)
                    .map_err(|e| format!("the text style could not be created: {e}"))?;
                self.finish_style_change(StyleKind::Text);
                Ok(handle)
            }
            TableOperation::TextStyleModify { config } => {
                let (name, handle) =
                    stored(self.document(), TableStyleKind::Text, config.name.trim())?;
                let mut style = self
                    .document()
                    .text_styles
                    .get(&name)
                    .cloned()
                    .expect("checked above");
                let before = style.clone();
                if config
                    == (ocs_plugin_api::host::TextStyleConfig {
                        name: config.name.clone(),
                        ..Default::default()
                    })
                {
                    return Err("no text style properties to change".to_owned());
                }
                apply_text_style_config(&mut style, &config)?;
                if style == before {
                    return Ok(handle);
                }
                self.push_undo("Modify text style");
                if let Some(slot) = self.document_mut().text_styles.get_mut(&name) {
                    *slot = style;
                }
                self.finish_style_change(StyleKind::Text);
                Ok(handle)
            }
            TableOperation::DimStyleCreate {
                name,
                copy_from,
                properties,
            } => {
                let name = validated_symbol_name(&name, "a dimension style name")?;
                if self.app.style_exists(StyleKind::Dim, &name) {
                    return Err(format!("dimension style {name:?} already exists"));
                }
                let base = match &copy_from {
                    Some(source) => {
                        let (source, _) =
                            stored(self.document(), TableStyleKind::Dim, source.trim())?;
                        self.document()
                            .dim_styles
                            .get(&source)
                            .cloned()
                            .expect("checked above")
                    }
                    None => document::tables::DimStyle::new(name.clone()),
                };
                let mut style = apply_dim_style_json(self.document(), &base, &properties)?;
                self.push_undo("Create dimension style");
                let handle = self.document_mut().allocate_handle();
                style.handle = handle;
                style.name = name;
                self.document_mut()
                    .dim_styles
                    .add(style)
                    .map_err(|e| format!("the dimension style could not be created: {e}"))?;
                self.finish_style_change(StyleKind::Dim);
                Ok(handle)
            }
            TableOperation::DimStyleModify { name, properties } => {
                let (name, handle) = stored(self.document(), TableStyleKind::Dim, name.trim())?;
                let base = self
                    .document()
                    .dim_styles
                    .get(&name)
                    .cloned()
                    .expect("checked above");
                let style = apply_dim_style_json(self.document(), &base, &properties)?;
                if style == base {
                    return Ok(handle);
                }
                self.push_undo("Modify dimension style");
                if let Some(slot) = self.document_mut().dim_styles.get_mut(&name) {
                    *slot = style;
                }
                self.finish_style_change(StyleKind::Dim);
                Ok(handle)
            }
            TableOperation::StyleRename { kind, from, to } => {
                let (from, handle) = stored(self.document(), kind, from.trim())?;
                if from.eq_ignore_ascii_case("Standard") {
                    return Err("the Standard style cannot be renamed".to_owned());
                }
                let to = validated_symbol_name(&to, "a style name")?;
                if from.eq_ignore_ascii_case(&to) {
                    return Err("the new style name matches the current one (a case-only change is not supported)".to_owned());
                }
                if self.app.style_exists(kind_of(kind), &to) {
                    return Err(format!("style {to:?} already exists"));
                }
                self.push_undo("Rename style");
                self.app.rename_style_storage(kind_of(kind), &from, &to);
                // dimtxsty follow lives in rename_style_storage (#42).
                self.finish_style_change(kind_of(kind));
                Ok(handle)
            }
            TableOperation::StyleDelete { kind, name } => {
                let (name, handle) = stored(self.document(), kind, name.trim())?;
                if name.eq_ignore_ascii_case("Standard") {
                    return Err("the Standard style cannot be deleted".to_owned());
                }
                if self.app.style_in_use(kind_of(kind), &name) {
                    return Err(format!("style {name:?} is current or still in use"));
                }
                self.push_undo("Delete style");
                if !self.app.remove_style_storage(kind_of(kind), &name) {
                    return Err("the style could not be deleted".to_owned());
                }
                self.finish_style_change(kind_of(kind));
                Ok(handle)
            }
            TableOperation::StyleSetCurrent { kind, name } => {
                let (name, handle) = stored(self.document(), kind, name.trim())?;
                // P1-16 route consistency: the "set current" arm runs the same
                // undo scope + finish path as the rename/delete arms above
                // (it used to bypass both).
                self.push_undo("Set current style");
                let header = &mut self.document_mut().header;
                match kind {
                    TableStyleKind::Text => {
                        header.current_text_style_handle = handle;
                        header.current_text_style_name = name.clone();
                        self.app.ribbon.active_text_style = name;
                    }
                    TableStyleKind::Dim => {
                        header.current_dimstyle_handle = handle;
                        header.current_dimstyle_name = name.clone();
                        self.app.ribbon.active_dim_style = name;
                    }
                }
                self.finish_style_change(kind_of(kind));
                Ok(handle)
            }
            _ => Err("unsupported table operation".to_owned()),
        }
    }

    fn finish_style_change(&mut self, kind: crate::app::style_ops::StyleKind) {
        self.app.tabs[self.tab].dirty = true;
        self.app.after_style_change(kind);
        self.app.tabs[self.tab].scene.bump_geometry();
        self.publish_document_view();
    }

    fn finish_layer_change(&mut self, names: &[String]) {
        self.app.tabs[self.tab].dirty = true;
        self.app.tabs[self.tab]
            .scene
            .invalidate_layer_dependencies(names);
        self.app.refresh_layer_panel();
        self.publish_document_view();
    }

    pub fn modify_layer(&mut self, config: ocs_plugin_api::host::LayerConfig) -> bool {
        let trimmed = config.name.trim();
        if trimmed.is_empty() {
            return false;
        }

        let resolved_lt = match config.linetype {
            Some(ref lt_name) => match resolve_linetype(self.document_mut(), lt_name) {
                Some(name) => Some(name),
                None => return false,
            },
            None => None,
        };

        if self.document().layers.get(trimmed).is_none() {
            return false;
        }
        // P1-16 route consistency: the direct route opens its own undo scope
        // exactly like the table route, so a plugin-driven layer edit is one
        // undoable step instead of landing outside history. Refusals above
        // never touch the scope.
        let own_scope = self.ensure_xrecord_undo_scope("Modify layer");
        let doc = self.document_mut();
        let Some(existing) = doc.layers.get_mut(trimmed) else {
            // Checked above; an empty scope is closed to keep the contract.
            if own_scope {
                self.app.finish_pending_history(self.tab);
            }
            return false;
        };
        let before = existing.clone();

        if let Some(c) = config.color {
            existing.color = c;
            existing.color_name = None;
            existing.book_name = None;
        }
        if let Some(lt) = resolved_lt {
            existing.line_type = lt;
        }
        if let Some(lw) = config.lineweight {
            existing.line_weight = lw;
        }
        if let Some(off) = config.off {
            existing.flags.off = off;
        }
        if let Some(frz) = config.frozen {
            if frz {
                existing.freeze();
            } else {
                existing.thaw();
            }
        }
        if let Some(lck) = config.locked {
            existing.flags.locked = lck;
        }
        if let Some(plt) = config.plottable {
            existing.is_plottable = plt;
        }
        if let Some(tr) = config.transparency {
            existing.transparency = tr;
        }
        if let Some(desc) = config.description {
            existing.description = desc;
        }
        let changed = *existing != before;
        let only_lock = {
            let mut relocked = before;
            relocked.flags.locked = existing.flags.locked;
            *existing == relocked
        };

        if changed {
            self.app.tabs[self.tab].dirty = true;
            let scene = &mut self.app.tabs[self.tab].scene;
            let names = [trimmed.to_string()];
            if only_lock {
                scene.invalidate_layer_locking(&names);
            } else {
                scene.invalidate_layer_dependencies(&names);
            }
            self.app.refresh_layer_panel();
            self.publish_document_view();
        }
        if own_scope {
            self.app.finish_pending_history(self.tab);
        }
        true
    }
}

fn apply_text_style_config(
    style: &mut document::tables::TextStyle,
    config: &ocs_plugin_api::host::TextStyleConfig,
) -> Result<(), String> {
    let text = |what: &str, value: &str| {
        if value.chars().any(|c| c.is_control()) || value.chars().count() > 255 {
            Err(format!("{what} must be text of at most 255 characters"))
        } else {
            Ok(value.trim().to_owned())
        }
    };
    if let Some(height) = config.height {
        if !height.is_finite() || height < 0.0 {
            return Err(
                "text style height must be finite and not negative (0 = variable)".to_owned(),
            );
        }
        style.height = height;
    }
    if let Some(width) = config.width_factor {
        if !width.is_finite() || width <= 0.0 || width > 100.0 {
            return Err(
                "text style width factor must be greater than 0 and at most 100".to_owned(),
            );
        }
        style.width_factor = width;
    }
    if let Some(angle) = config.oblique_angle {
        if !angle.is_finite() || angle.abs() > 85f64.to_radians() + 1e-9 {
            return Err("text style oblique angle must be within 85 degrees either way".to_owned());
        }
        style.oblique_angle = angle;
    }
    if let Some(font) = &config.font_file {
        style.font_file = text("font file", font)?;
    }
    if let Some(font) = &config.big_font_file {
        style.big_font_file = text("big font file", font)?;
    }
    if let Some(font) = &config.true_type_font {
        style.true_type_font = text("TrueType font", font)?;
    }
    if let Some(value) = config.backward {
        style.flags.backward = value;
    }
    if let Some(value) = config.upside_down {
        style.flags.upside_down = value;
    }
    if let Some(value) = config.vertical {
        style.is_vertical = value;
    }
    if let Some(value) = config.annotative {
        style.annotative = value;
    }
    if style.font_file.is_empty() && style.true_type_font.is_empty() {
        return Err("a text style needs a font file or a TrueType font".to_owned());
    }
    Ok(())
}

/// Apply a JSON object of DimStyle fields on top of `base`. Handles and xref
/// fields belong to the host and the name is set separately, so those keys are
/// refused; unknown keys and wrongly typed values are refused too. `dimtxsty`
/// must name an existing text style, whose handle is linked here.
fn apply_dim_style_json(
    doc: &Document,
    base: &document::tables::DimStyle,
    properties: &str,
) -> Result<document::tables::DimStyle, String> {
    let patch: serde_json::Value = serde_json::from_str(properties)
        .map_err(|e| format!("dimension style properties are not valid JSON: {e}"))?;
    let serde_json::Value::Object(patch) = patch else {
        return Err("dimension style properties must be an object".to_owned());
    };
    let mut value = serde_json::to_value(base).map_err(|e| e.to_string())?;
    let object = value
        .as_object_mut()
        .ok_or("dimension style did not serialize to an object")?;
    for (key, new) in patch {
        if key == "handle" || key == "name" || key.starts_with("xref_") || key.ends_with("_handle")
        {
            return Err(format!(
                "dimension style property {key:?} is managed by the host"
            ));
        }
        if !object.contains_key(&key) {
            return Err(format!("unknown dimension style property {key:?}"));
        }
        object.insert(key, new);
    }
    let mut style: document::tables::DimStyle =
        serde_json::from_value(value).map_err(|e| format!("invalid dimension style value: {e}"))?;
    if !(style.dimscale.is_finite() && style.dimscale > 0.0) {
        return Err("dimscale must be greater than zero".to_owned());
    }
    if !(style.dimtxt.is_finite() && style.dimtxt > 0.0) {
        return Err("dimtxt (text height) must be greater than zero".to_owned());
    }
    if !(style.dimasz.is_finite() && style.dimasz >= 0.0) {
        return Err("dimasz (arrow size) cannot be negative".to_owned());
    }
    let Some(text_style) = doc.text_styles.get(&style.dimtxsty) else {
        return Err(format!(
            "dimtxsty {:?} is not a text style in this drawing",
            style.dimtxsty
        ));
    };
    style.dimtxsty = text_style.name.clone();
    style.dimtxsty_handle = text_style.handle;
    Ok(style)
}

/// The stored spelling of `name` in the drawing's linetype table, loading it
/// from the catalog first when the drawing lacks it, as a pick in a linetype
/// list does: that one linetype, whichever the catalog has, and no other.
/// `None` when neither has it: a layer must not reference a linetype that
/// does not exist.
fn resolve_linetype(doc: &mut document::Document, name: &str) -> Option<String> {
    crate::io::linetypes::ensure_catalog_linetype(doc, name);
    doc.line_types.get(name).map(|lt| lt.name.clone())
}

/// The block `name` (any case) a plugin may change: its stored name and
/// handle, or why not (missing, a layout, anonymous, external).
fn editable_block(doc: &Document, name: &str) -> Result<(String, Handle), String> {
    let record = doc
        .block_records
        .get(name)
        .ok_or_else(|| format!("block {name:?} does not exist"))?;
    if record.is_layout()
        || record.is_anonymous()
        || record.flags.is_xref
        || record.flags.is_xref_overlay
        || record.name.contains('|')
    {
        return Err(format!(
            "block {:?} is a layout, anonymous or externally referenced block",
            record.name
        ));
    }
    Ok((record.name.clone(), record.handle))
}

/// The user and time (seconds since 1970) a style edit records as its last
/// modification.
fn style_modifier() -> (String, f64) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64());
    (crate::app::commands::parcels::user_name(), now)
}
