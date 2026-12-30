use super::*;
use crate::app::update::qselect::QSelectMsg;
use crate::command::result::DocumentEdit;
use crate::command::WorkingPlane;
use crate::ui::window::find_replace::FindMsg;
use glam::DVec3;

impl OpenCADStudio {
    /// Align every selected object or complete group by one edge or center.
    fn align_selected_bounds(&mut self, i: usize, command: &str) {
        use crate::command::EntityTransform;
        use glam::DVec3;
        use ocs_geom::space::BoundsAlignment;

        let (alignment, label) = match command {
            "ALIGNLEFT" => (BoundsAlignment::Left, "Align Left"),
            "ALIGNHCENTER" => (
                BoundsAlignment::HorizontalCenter,
                "Align Horizontal Centers",
            ),
            "ALIGNRIGHT" => (BoundsAlignment::Right, "Align Right"),
            "ALIGNTOP" => (BoundsAlignment::Top, "Align Top"),
            "ALIGNVCENTER" => (BoundsAlignment::VerticalCenter, "Align Vertical Centers"),
            "ALIGNBOTTOM" => (BoundsAlignment::Bottom, "Align Bottom"),
            _ => return,
        };

        let handles: Vec<_> = self.tabs[i]
            .scene
            .selected_handles_in_order()
            .into_iter()
            .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
            .collect();
        if handles.len() < 2 {
            self.command_line
                .push_info(crate::t!("Select objects").as_ref());
            return;
        }
        if self.any_entity_is_fixed(i, &handles) {
            self.command_line
                .push_error(crate::app::properties::HELD_BY_FIXED);
            return;
        }

        let units = self.tabs[i].scene.session.selected_object_units(&handles);
        let bounds: Vec<_> = units
            .into_iter()
            .filter_map(|unit| {
                let bounds = self.unit_bounds(i, &unit)?;
                Some((unit, bounds))
            })
            .collect();
        if bounds.len() < 2 {
            return;
        }

        let extents: Vec<_> = bounds.iter().map(|(_, bounds)| *bounds).collect();
        let offsets = ocs_geom::space::align_aabbs_2d(&extents, alignment)
            .expect("validated at least two finite bounds");
        let pending = self.begin_undo(i, label, handles.len(), true);
        for ((unit, before), [dx, dy]) in bounds.iter().zip(offsets) {
            // A hatch, dimension or center mark goes along with the object it
            // is attached to. One that has moved already stays there.
            if self.unit_bounds(i, unit).as_ref() != Some(before) {
                continue;
            }
            self.tabs[i]
                .scene
                .transform_entities(unit, &EntityTransform::Translate(DVec3::new(dx, dy, 0.0)));
        }
        self.tabs[i].dirty = true;
        self.refresh_properties();
        if let Some(pending) = pending {
            self.commit_undo_delta(i, pending);
        }
        self.command_line
            .push_output(crate::tf!("{command}: aligned {} object(s).", bounds.len()).as_ref());
    }

    /// What the objects of `unit` take up together: `[min x, min y, max x, max y]`.
    fn unit_bounds(&self, i: usize, unit: &[document::Handle]) -> Option<[f64; 4]> {
        let document = &self.tabs[i].scene.session.document;
        let mut bounds = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for handle in unit {
            let entity = document.get_entity(*handle)?;
            let (min, max) = crate::scene::convert::tess::entity_bounds_in(document, entity);
            bounds = [
                bounds[0].min(min[0]),
                bounds[1].min(min[1]),
                bounds[2].max(max[0]),
                bounds[3].max(max[1]),
            ];
        }
        bounds.iter().all(|value| value.is_finite()).then_some(bounds)
    }

    pub(super) fn dispatch_inquiry(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        match cmd {

            crate::modules::draw::select::IMPLIED_PATH_DONE => {
                self.tabs[i].prev_selection = self.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
            }

            _ => return None,
        }
        Some(self.finish_dispatch(cmd))
    }

    pub(in crate::app) fn start_block_edit_session(
        &mut self,
        i: usize,
        block_name: String,
        br_handle: document::Handle,
        unpersisted_pre_document: Option<document::Document>,
    ) {
        if self.prefs.block_editor.locked {
            self.command_line
                .push_error(crate::t!("The Block Editor is locked by BLOCKEDITLOCK.").as_ref());
            return;
        }
        use crate::modules::draw::modify::block_edit::BlockEditSession;
        self.tabs[i].action_bars = Default::default();
        // Capture the camera before the editor reframes it, so leaving
        // the block editor returns the view exactly where it was (#425).
        let current_camera = self.tabs[i].scene.view_state.camera.borrow().clone();
        let current_ucs = self.tabs[i].active_ucs.clone();
        let (return_layout, return_block, return_camera) =
            if let Some(parent_index) = self.tabs[i].active_block_edit {
                let parent = &mut self.tabs[i].block_edits[parent_index];
                parent.editor_camera = current_camera.clone();
                parent.editor_ucs = current_ucs;
                (
                    parent.return_layout.clone(),
                    Some(parent.block_name.clone()),
                    parent.return_camera.clone(),
                )
            } else {
                self.tabs[i].scene.sync_camera_to_document();
                (
                    self.tabs[i].scene.session.current_layout.clone(),
                    None,
                    current_camera.clone(),
                )
            };
        // A block editor renders in model style; switch to Model first so
        // the paper-space code paths stay off, then scope to the block.
        if self.tabs[i].scene.session.current_layout != "Model" {
            self.tabs[i].scene.set_current_layout("Model".to_string());
        }
        self.tabs[i].scene.block_edit.block_edit_block = Some(br_handle);
        self.reset_block_constraint_display(i);
        self.tabs[i].block_edits.push(BlockEditSession {
            block_name: block_name.clone(),
            br_handle,
            return_layout,
            return_block,
            return_camera,
            editor_camera: current_camera,
            editor_ucs: None,
            unpersisted_pre_document,
        });
        self.tabs[i].active_block_edit = Some(self.tabs[i].block_edits.len() - 1);
        // Every BEDIT tab owns an isolated local UCS. Never inherit or
        // overwrite the drawing's model-space UCS.
        self.tabs[i].refresh_active_ucs();

        self.tabs[i].scene.session.deselect_all();
        // The first click of a double-click selects the model-space
        // INSERT and populates the cached grip overlay. Clearing only
        // Scene::selected leaves that INSERT's grips active inside the
        // block editor, where dragging one moves the outer reference
        // instead of block-local geometry (#517).
        self.tabs[i].active_grip = None;
        self.grip_edit.grip_hover = None;
        self.grip_edit.grip_popup = None;
        self.block_dialogs.visibility_popup = None;
        self.table_edit_ui.table_popup = None;
        // Entering BEDIT changes which block is assembled, not the
        // cached geometry of that block's entities or Model space.
        self.tabs[i].scene.bump_active_space();
        // Frame the camera on the block's own geometry (block-local, near
        // origin) — fit_all() goes through current_layout_block_handle so
        // it already scopes to the edited block. Without this the view
        // stays wherever model/paper space was. (#261)
        self.tabs[i].scene.fit_all();
        let editor_camera = self.tabs[i].scene.view_state.camera.borrow().clone();
        if let Some(session) = self.tabs[i].active_block_edit_session_mut() {
            session.editor_camera = editor_camera;
        }
        self.tabs[i].last_synced_camera_gen = self.tabs[i].scene.epochs.camera_generation;
        self.refresh_properties();
        self.tabs[i].active_cmd = None;
        self.begin_block_edit_history(i);
        self.command_line
            .push_info(crate::tf!("Block Editor: editing {}", block_name).as_ref());
    }

    pub(in crate::app) fn restore_after_block_edit_close(
        &mut self,
        i: usize,
        return_block: Option<&str>,
        return_layout: &str,
        return_camera: &crate::scene::view::camera::Camera,
        saved: bool,
    ) {
        self.tabs[i].scene.block_edit.block_edit_block = None;
        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].active_grip = None;
        self.grip_edit.grip_hover = None;
        self.grip_edit.grip_popup = None;
        self.block_dialogs.visibility_popup = None;
        self.table_edit_ui.table_popup = None;

        let parent_index = return_block.and_then(|parent_name| {
            self.tabs[i]
                .block_edits
                .iter()
                .position(|candidate| candidate.block_name == parent_name)
        });
        if let Some(parent_index) = parent_index {
            let (br_handle, editor_camera) = {
                let parent = &self.tabs[i].block_edits[parent_index];
                (parent.br_handle, parent.editor_camera.clone())
            };
            self.tabs[i].scene.set_current_layout("Model".to_string());
            self.tabs[i].scene.block_edit.block_edit_block = Some(br_handle);
            self.reset_block_constraint_display(i);
            self.tabs[i].active_block_edit = Some(parent_index);
            *self.tabs[i].scene.view_state.camera.borrow_mut() = editor_camera;
        } else {
            let return_layout = if self.tabs[i]
                .scene
                .layout_names()
                .iter()
                .any(|name| name == return_layout)
            {
                return_layout.to_string()
            } else {
                "Model".to_string()
            };
            self.tabs[i].active_block_edit = None;
            self.tabs[i].scene.set_current_layout(return_layout);
            *self.tabs[i].scene.view_state.camera.borrow_mut() = return_camera.clone();
        }

        self.tabs[i].scene.epochs.camera_generation += 1;
        self.tabs[i].last_synced_camera_gen = self.tabs[i].scene.epochs.camera_generation;
        if !saved {
            self.tabs[i].scene.bump_geometry_no_blocks();
        }
        let layers = self.tabs[i].scene.session.document.layers.clone();
        let viewports = self.tabs[i].scene.viewport_list();
        self.tabs[i].layers.sync_with_viewports(&layers, viewports);
        self.sync_ribbon_layers();
        self.tabs[i].refresh_active_ucs();
        self.refresh_properties();
        self.adopt_view_display(i);
        self.sync_dyn_fields();
    }

    /// ADDSELECTED — start the draw command that creates the same kind of
    /// object as the currently-selected one, adopting its general properties
    /// (layer, colour, linetype, lineweight, linetype scale) as the current
    /// defaults so the new object is drawn to match. Issue #239.
    /// With nothing selected it asks for the object first.
    pub(super) fn cmd_add_selected(&mut self, i: usize) -> Task<Message> {
        // Use the first selected object as the template.
        let Some(handle) = self.tabs[i].scene.session.selection_set.selected.iter().next().copied() else {
            // Nothing preselected: ask for the object, then start again with it
            // selected (#1794).
            let cmd = crate::modules::draw::select::SelectObjectsCommand::instant("ADDSELECTED");
            self.command_line.push_info(&cmd.prompt());
            self.tabs[i].active_cmd = Some(Box::new(cmd));
            return Task::none();
        };
        // Pull the template's type + general properties into owned values, then
        // drop the borrow so the document can be mutated below.
        let info = self.tabs[i].scene.session.document.get_entity(handle).map(|e| {
            let c = e.common();
            (
                add_selected_verb(e),
                crate::entities::names::dxf_name(e).to_string(),
                c.layer.clone(),
                c.color,
                c.transparency,
                c.linetype.clone(),
                c.linetype_scale,
                c.line_weight,
                // A dimension template also carries its dimension style, adopted
                // as the current DIMSTYLE so the cloned dimension matches (#239).
                match e {
                    document::EntityType::Dimension(d) => Some(d.base().style_name.clone()),
                    _ => None,
                },
                // A block reference template adopts the block name: a new
                // reference of the same definition is drawn through the typed
                // insert command (ADDSELECTED, issue #239).
                match e {
                    document::EntityType::Insert(ins) => Some(ins.block_name.clone()),
                    _ => None,
                },
            )
        });
        let Some((
            verb,
            kind,
            layer,
            color,
            transparency,
            linetype,
            lt_scale,
            lw,
            template_dimstyle,
            template_block,
        )) = info
        else {
            self.command_line
                .push_error(crate::t!("ADDSELECTED: selected object not found.").as_ref());
            return Task::none();
        };
        let Some(verb) = verb else {
            // A block reference is created by a typed insert command seeded
            // with the template's definition name. Never route the name through
            // a command string: DWG-loaded names are not guaranteed to have
            // passed validate_block_name.
            let Some(block_name) = template_block else {
                self.command_line.push_error(
                    crate::tf!("ADDSELECTED: creating a new {kind} is not supported.").as_ref(),
                );
                return Task::none();
            };
            if self.tabs[i].scene.session.document.block_records.get(&block_name).is_none() {
                self.command_line.push_error(
                    crate::tf!("ADDSELECTED: block \"{block_name}\" is not defined in this drawing.").as_ref(),
                );
                return Task::none();
            }
            let preview = self.tabs[i].scene.block_preview_wires(&block_name);
            let units = self.tabs[i]
                .scene.session.document.header
                .insertion_units
                .to_string();
            let cmd = crate::modules::insert::insert_block::InsertBlockCommand::classic_for_block(
                block_name,
                preview,
                units,
            );
            self.command_line.set_step_options(cmd.options());
            self.command_line.push_info(&crate::command::CadCommand::prompt(&cmd));
            self.tabs[i].active_cmd = Some(Box::new(cmd));
            return Task::none();
        };

        // Clear the selection so adopting the properties as defaults doesn't
        // rewrite the template, and so the draw starts on a clean slate.
        self.tabs[i].scene.session.deselect_all();

        // Snapshot the current drawing defaults so the override below reverts
        // once the launched draw command ends — ADDSELECTED must adopt the
        // template's properties for the new object without permanently changing
        // CLAYER / CECOLOR / CELTYPE / CELWEIGHT (issue #239).
        let restore = crate::app::AddSelectedRestore {
            layer_name: self.tabs[i]
                .scene
                .session.document
                .header
                .current_layer_name
                .clone(),
            layer_handle: self.tabs[i].scene.session.document.header.current_layer_handle,
            color: self.tabs[i].scene.session.document.header.current_entity_color,
            transparency: self.tabs[i].scene.session.document.current_entity_transparency(),
            linetype_name: self.tabs[i]
                .scene
                .session.document
                .header
                .current_linetype_name
                .clone(),
            linetype_handle: self.tabs[i].scene.session.document.header.current_linetype_handle,
            line_weight: self.tabs[i].scene.session.document.header.current_line_weight,
            lt_scale: self.tabs[i]
                .scene
                .session.document
                .header
                .current_entity_linetype_scale,
            dimstyle_name: self.tabs[i]
                .scene
                .session.document
                .header
                .current_dimstyle_name
                .clone(),
            dimstyle_handle: self.tabs[i].scene.session.document.header.current_dimstyle_handle,
            tab_active_layer: self.tabs[i].active_layer.clone(),
            tab_layers_current: self.tabs[i].layers.current_layer.clone(),
            ribbon_layer: self.ribbon.active_layer.clone(),
            ribbon_color: self.ribbon.active_color,
            ribbon_linetype: self.ribbon.active_linetype.clone(),
            ribbon_lineweight: self.ribbon.active_lineweight,
        };
        self.selection_ui.add_selected_restore = Some(restore);
        if !self.tabs[i]
            .scene
            .session.document
            .set_current_entity_transparency(transparency)
        {
            self.selection_ui.add_selected_restore = None;
            self.command_line
                .push_error("ADDSELECTED: template transparency cannot be adopted.");
            return Task::none();
        }

        // Adopt the template's general properties as the current defaults. The
        // entity-creation path stamps new objects from the tab's active layer
        // and the ribbon's active colour / linetype / lineweight, mirrored into
        // the header so they persist (CLAYER / CECOLOR / CELTYPE / CELWEIGHT /
        // CELTSCALE).
        let layer_handle = self.tabs[i]
            .scene
            .session.document
            .layers
            .get(&layer)
            .map(|l| l.handle)
            .unwrap_or(document::types::Handle::NULL);
        let lt_handle = self.tabs[i]
            .scene
            .session.document
            .line_types
            .iter()
            .find(|x| x.name.eq_ignore_ascii_case(&linetype))
            .map(|x| x.handle)
            .unwrap_or(document::types::Handle::NULL);
        {
            let header = &mut self.tabs[i].scene.session.document.header;
            header.current_layer_name = layer.clone();
            header.current_layer_handle = layer_handle;
            header.current_entity_color = color;
            header.current_linetype_name = linetype.clone();
            header.current_linetype_handle = lt_handle;
            header.current_line_weight = lw.value();
            header.current_entity_linetype_scale = lt_scale;
        }
        // A dimension template also sets the current DIMSTYLE so the cloned
        // dimension inherits the template's dimension style (#239).
        if let Some(ds) = &template_dimstyle {
            let ds_handle = self.tabs[i]
                .scene
                .session.document
                .dim_styles
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(ds))
                .map(|s| s.handle)
                .unwrap_or(document::types::Handle::NULL);
            let header = &mut self.tabs[i].scene.session.document.header;
            header.current_dimstyle_name = ds.clone();
            header.current_dimstyle_handle = ds_handle;
        }
        self.tabs[i].active_layer = layer.clone();
        self.tabs[i].layers.current_layer = layer.clone();
        self.tabs[i].dirty = true;
        self.ribbon.active_layer = layer.clone();
        self.ribbon.active_color = Some(color);
        self.ribbon.active_linetype = linetype;
        self.ribbon.active_lineweight = Some(lw);
        self.refresh_properties();

        self.command_line.push_output(
            crate::tf!("Add Selected: drawing a new {kind} on layer \"{layer}\".").as_ref(),
        );
        // Launch the matching draw command (installs its interactive step).
        self.dispatch_command(verb)
    }

    /// Restore the drawing defaults ADDSELECTED overrode, once the draw command
    /// it launched ends (commit / cancel / interrupt). No-op unless an
    /// ADDSELECTED override is pending. Issue #239.
    pub(crate) fn restore_add_selected_defaults(&mut self) {
        let Some(r) = self.selection_ui.add_selected_restore.take() else {
            return;
        };
        let i = self.active_tab;
        {
            let h = &mut self.tabs[i].scene.session.document.header;
            h.current_layer_name = r.layer_name;
            h.current_layer_handle = r.layer_handle;
            h.current_entity_color = r.color;
            h.current_linetype_name = r.linetype_name;
            h.current_linetype_handle = r.linetype_handle;
            h.current_line_weight = r.line_weight;
            h.current_entity_linetype_scale = r.lt_scale;
            h.current_dimstyle_name = r.dimstyle_name;
            h.current_dimstyle_handle = r.dimstyle_handle;
        }
        if !self.tabs[i]
            .scene
            .session.document
            .set_current_entity_transparency(r.transparency)
        {
            self.command_line
                .push_error("ADDSELECTED: current transparency could not be restored.");
        }
        self.tabs[i].active_layer = r.tab_active_layer;
        self.tabs[i].layers.current_layer = r.tab_layers_current;
        self.ribbon.active_layer = r.ribbon_layer;
        self.ribbon.active_color = r.ribbon_color;
        self.ribbon.active_linetype = r.ribbon_linetype;
        self.ribbon.active_lineweight = r.ribbon_lineweight;
        self.refresh_properties();
    }
}

/// Map a template entity to the draw-command verb that creates the same kind of
/// object, or `None` when there is no interactive creator for it. Used by
/// ADDSELECTED (issue #239).
fn add_selected_verb(entity: &document::EntityType) -> Option<&'static str> {
    use document::EntityType;
    Some(match entity {
        EntityType::Point(_) => "POINT",
        EntityType::Line(_) => "LINE",
        EntityType::Circle(_) => "CIRCLE",
        EntityType::Arc(_) => "ARC",
        EntityType::Ellipse(_) => "ELLIPSE",
        EntityType::LwPolyline(_)
        | EntityType::Polyline(_)
        | EntityType::Polyline2D(_)
        | EntityType::Polyline3D(_) => "PLINE",
        EntityType::Text(_) => "TEXT",
        EntityType::MText(_) => "MTEXT",
        EntityType::Spline(_) => "SPLINE",
        EntityType::Hatch(_) => "HATCH",
        EntityType::Solid(_) => "SOLID",
        EntityType::Ray(_) => "RAY",
        EntityType::XLine(_) => "XLINE",
        // Dimensions launch the matching dimension command by their stored type
        // (issue #239). Angular 2-line and 3-point both use DIMANGULAR.
        EntityType::Dimension(d) => {
            use document::entities::DimensionType;
            match d.base().dimension_type {
                DimensionType::Linear => "DIMLINEAR",
                DimensionType::Aligned => "DIMALIGNED",
                DimensionType::Angular | DimensionType::Angular3Point => "DIMANGULAR",
                DimensionType::Diameter => "DIMDIAMETER",
                DimensionType::Radius => "DIMRADIUS",
                DimensionType::Ordinate => "DIMORDINATE",
                DimensionType::ArcLength => "DIMARC",
                DimensionType::LargeRadial => "DIMJOGGED",
            }
        }
        _ => return None,
    })
}

/// The details LIST and DBLIST print for one object: points in the current
/// UCS, as ID reports them, and numbers in the drawing's units with every
/// place LUPREC and AUPREC ask for, as a prompt default shows them.
fn entity_list_details(
    scene: &crate::scene::Scene,
    entity: &document::EntityType,
    plane: WorkingPlane,
) -> String {
    let mut details = entity_list_geometry(entity, plane);
    if let Some(normal) = list_normal(entity).and_then(|normal| tilted_normal(normal, plane)) {
        let [x, y, z] = normal.to_array().map(crate::entities::prompt_values::decimal);
        details.push_str(&format!("\n    {}=({x},{y},{z})", crate::t!("Normal")));
    }
    let measures = [entity_list_style(scene, entity), entity_list_measures(entity)]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("  ");
    if !measures.is_empty() {
        if !details.is_empty() {
            details.push_str("\n    ");
        }
        details.push_str(&measures);
    }
    details
}

/// What a dimension, a hatch or a solid shows by its style, its pattern or its
/// shape, as the Properties panel gives it.
fn entity_list_style(scene: &crate::scene::Scene, entity: &document::EntityType) -> String {
    use crate::entities::dimension;
    use crate::entities::prompt_values::decimal;
    match entity {
        document::EntityType::Dimension(dim) => {
            let document = &scene.session.document;
            let base = dim.base();
            let style = document
                .dim_styles
                .get(&base.style_name)
                .map(|style| dimension::resolved_dimension_style(style, dim, document));
            let measured = dimension::displayed_measurement(dim, style.as_ref());
            let mut listed = format!(
                "{}={}  {}={}",
                crate::t!("Dimension style"),
                base.style_name,
                crate::t!("Measurement"),
                decimal(measured)
            );
            if let Some(text) = dimension::dimension_text_override(base) {
                listed.push_str(&format!("  {}=\"{text}\"", crate::t!("Text override")));
            }
            listed
        }
        document::EntityType::Hatch(hatch) => {
            let mut listed = format!("{}={}", crate::t!("Pattern name"), hatch.pattern.name);
            if !hatch.is_solid {
                listed.push_str(&format!(
                    "  {}={}  {}={}",
                    crate::t!("Scale"),
                    decimal(hatch.pattern_scale),
                    crate::t!("Angle"),
                    crate::entities::prompt_values::angle(hatch.pattern_angle)
                ));
            }
            listed
        }
        document::EntityType::Solid3D(_) | document::EntityType::Body(_) => scene
            .models
            .meshes
            .get(&entity.common().handle)
            .filter(|mesh| mesh.complete)
            .map(|mesh| format!("{}={}", crate::t!("Volume"), decimal(mesh.metrics.volume)))
            .unwrap_or_default(),
        _ => String::new(),
    }
}

/// The normal of a flat object that LIST describes by points and angles.
fn list_normal(entity: &document::EntityType) -> Option<document::types::Vector3> {
    use document::EntityType;
    match entity {
        EntityType::Circle(c) => Some(c.normal),
        EntityType::Arc(a) => Some(a.normal),
        EntityType::Ellipse(e) => Some(e.normal),
        EntityType::LwPolyline(p) => Some(p.normal),
        EntityType::Polyline2D(p) => Some(p.normal),
        EntityType::Text(t) => Some(t.normal),
        EntityType::MText(t) => Some(t.normal),
        EntityType::Insert(i) => Some(i.normal),
        _ => None,
    }
}

/// `normal` in the UCS, when its plane is not parallel to the UCS XY plane.
fn tilted_normal(normal: document::types::Vector3, plane: WorkingPlane) -> Option<DVec3> {
    let normal = plane.vector_to_local(world_point(normal)).try_normalize()?;
    (normal.z.abs() < 1.0 - 1e-9).then_some(normal)
}

/// The computed values of an object, as the Properties panel shows them:
/// lengths and areas.
fn entity_list_measures(entity: &document::EntityType) -> String {
    use crate::entities::object::PropValue;
    use crate::entities::traits::EntityTypeOps;
    // The geometry line of these holds them already.
    if matches!(
        entity,
        document::EntityType::Line(_)
            | document::EntityType::Circle(_)
            | document::EntityType::Arc(_)
    ) {
        return String::new();
    }
    let wanted = [
        crate::t!("Length"),
        crate::t!("Total length"),
        crate::t!("Perimeter"),
        crate::t!("Area"),
    ];
    entity
        .geometry_properties(&[])
        .iter()
        .flat_map(|section| &section.props)
        .filter(|property| wanted.iter().any(|label| *label == property.label))
        .filter_map(|property| match &property.value {
            PropValue::ReadOnly(value) if !value.is_empty() => {
                Some(format!("{}={value}", property.label))
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("  ")
}

fn entity_list_geometry(entity: &document::EntityType, plane: WorkingPlane) -> String {
    use crate::entities::prompt_values::{angle, area, decimal, length};
    use std::f64::consts::PI;
    let xyz = |world: DVec3| {
        let p = plane.to_local(world);
        [length(p.x), length(p.y), length(p.z)]
    };
    // A direction in the UCS XY plane, counted as DIST counts its angle.
    let direction = |from: DVec3, to: DVec3| {
        angle(crate::modules::draw::inquiry::dist::measure(plane, from, to).angle_xy)
    };
    // An angle in the plane of an object. Out of a plane that is not parallel to
    // the UCS XY plane it has no such direction, and is given as it is stored.
    let turned = |at: DVec3, stored: f64, normal: document::types::Vector3| {
        if tilted_normal(normal, plane).is_some() {
            angle(stored)
        } else {
            direction(at, at + ocs_direction(stored, normal))
        }
    };
    // One line for each point that defines the object.
    let points = |world: &mut dyn Iterator<Item = DVec3>| {
        world
            .map(|point| {
                let [x, y, z] = xyz(point);
                format!("({x},{y},{z})")
            })
            .collect::<Vec<_>>()
            .join("\n    ")
    };
    let counted = |count: usize, closed: bool, list: String| {
        let yes_no = if closed { crate::t!("Yes") } else { crate::t!("No") };
        format!(
            "{}={count}  {}={yes_no}\n    {list}",
            crate::t!("Vertices"),
            crate::t!("Closed"),
        )
    };
    match entity {
        document::EntityType::Point(p) => points(&mut [world_point(p.location)].into_iter()),
        document::EntityType::Polyline3D(p) => {
            let vertices = crate::entities::polyline::polyline3d_controls(p);
            let list = points(&mut vertices.iter().map(|v| world_point(v.position)));
            counted(vertices.len(), p.is_closed(), list)
        }
        document::EntityType::Polyline2D(p) => {
            // The vertices the user placed, not those of a fitted curve.
            let vertices = crate::entities::polyline::defining_vertices(p);
            let list = points(&mut vertices.iter().map(|v| {
                let at = document::types::Vector3::new(v.location.x, v.location.y, p.elevation);
                ocs_point(at, p.normal)
            }));
            counted(vertices.len(), p.is_closed(), list)
        }
        document::EntityType::MLine(m) => {
            let list = points(&mut m.vertices.iter().map(|v| world_point(v.position)));
            counted(m.vertices.len(), m.is_closed(), list)
        }
        document::EntityType::Leader(l) => {
            points(&mut l.vertices.iter().map(|v| world_point(*v)))
        }
        document::EntityType::MultiLeader(m) => {
            let content = &m.context;
            let mut listed = if content.has_text_contents {
                format!("\"{}\"\n    ", content.text_string)
            } else {
                String::new()
            };
            listed.push_str(&points(
                &mut content
                    .leader_roots
                    .iter()
                    .flat_map(|root| &root.lines)
                    .flat_map(|line| &line.points)
                    .map(|point| world_point(*point)),
            ));
            listed
        }
        document::EntityType::Table(t) => format!(
            "{}={}  {}={}\n    {}",
            crate::t!("Rows"),
            t.row_count(),
            crate::t!("Columns"),
            t.column_count(),
            points(&mut [world_point(t.insertion_point)].into_iter())
        ),
        document::EntityType::Viewport(v) => format!(
            "{}  {}={}  {}={}",
            points(&mut [world_point(v.center)].into_iter()),
            crate::t!("Width"),
            length(v.width),
            crate::t!("Height"),
            length(v.height)
        ),
        document::EntityType::PolyfaceMesh(m) => format!(
            "{}={}  {}={}\n    {}",
            crate::t!("Vertices"),
            m.vertices.len(),
            crate::t!("Faces"),
            m.faces.len(),
            points(&mut m.vertices.iter().map(|v| world_point(v.location)))
        ),
        document::EntityType::PolygonMesh(m) => format!(
            "{}={} x {}\n    {}",
            crate::t!("Vertices"),
            m.m_vertex_count,
            m.n_vertex_count,
            points(&mut m.vertices.iter().map(|v| world_point(v.location)))
        ),
        document::EntityType::Ray(document::entities::Ray { base_point, direction: along, .. })
        | document::EntityType::XLine(document::entities::XLine {
            base_point,
            direction: along,
            ..
        }) => {
            let base = world_point(*base_point);
            format!(
                "{}  {}={}",
                points(&mut [base].into_iter()),
                crate::t!("Angle"),
                direction(base, base + world_point(*along))
            )
        }
        document::EntityType::Solid(s) => points(
            &mut [s.first_corner, s.second_corner, s.third_corner, s.fourth_corner]
                .into_iter()
                .map(|corner| ocs_point(corner, s.normal)),
        ),
        document::EntityType::Face3D(f) => points(
            &mut [f.first_corner, f.second_corner, f.third_corner, f.fourth_corner]
                .into_iter()
                .map(world_point),
        ),
        document::EntityType::Line(l) => {
            let (start, end) = (world_point(l.start), world_point(l.end));
            let ([x1, y1, z1], [x2, y2, z2]) = (xyz(start), xyz(end));
            format!(
                "{}  {}={}",
                crate::tf!(
                    "from ({},{},{}) to ({},{},{})  len={}",
                    x1,
                    y1,
                    z1,
                    x2,
                    y2,
                    z2,
                    length(start.distance(end))
                ),
                crate::t!("Angle"),
                direction(start, end)
            )
        }
        document::EntityType::Circle(c) => {
            let [x, y, z] = xyz(ocs_point(c.center, c.normal));
            crate::tf!(
                "center ({},{},{})  r={}  area={}",
                x,
                y,
                z,
                length(c.radius),
                area(PI * c.radius * c.radius)
            )
            .into_owned()
        }
        document::EntityType::Arc(a) => {
            let center = ocs_point(a.center, a.normal);
            let [x, y, z] = xyz(center);
            crate::tf!(
                "center ({},{},{})  r={}  start={} end={}",
                x,
                y,
                z,
                length(a.radius),
                turned(center, a.start_angle, a.normal),
                turned(center, a.end_angle, a.normal)
            )
            .into_owned()
        }
        document::EntityType::LwPolyline(p) => {
            let mut details = crate::tf!(
                "{} vertices  closed={}  elevation={}",
                p.vertices.len(),
                p.is_closed,
                length(p.elevation)
            )
            .into_owned();
            for v in &p.vertices {
                let vertex = document::types::Vector3::new(v.location.x, v.location.y, p.elevation);
                let [x, y, z] = xyz(ocs_point(vertex, p.normal));
                details.push_str(&format!("\n    ({x},{y},{z})"));
            }
            details
        }
        document::EntityType::Text(t) => {
            let [x, y, z] = xyz(ocs_point(t.insertion_point, t.normal));
            crate::tf!(
                "\"{}\"  h={}  at ({},{})",
                t.value,
                length(t.height),
                x,
                format!("{y},{z}")
            )
            .into_owned()
        }
        // MTEXT stores its insertion point in world coordinates.
        document::EntityType::MText(t) => {
            let [x, y, z] = xyz(world_point(t.insertion_point));
            crate::tf!(
                "\"{}\"  h={}  at ({},{})",
                t.value.chars().take(40).collect::<String>(),
                length(t.height),
                x,
                format!("{y},{z}")
            )
            .into_owned()
        }
        document::EntityType::Insert(ins) => {
            let base = ocs_point(ins.insert_point, ins.normal);
            let [x, y, z] = xyz(base);
            let mut listed = crate::tf!(
                "block=\"{}\"  at ({},{},{})  scale=({},{},{})  rot={}",
                ins.block_name,
                x,
                y,
                z,
                decimal(ins.x_scale()),
                decimal(ins.y_scale()),
                decimal(ins.z_scale()),
                turned(base, ins.rotation, ins.normal)
            )
            .into_owned();
            if ins.column_count > 1 || ins.row_count > 1 {
                listed.push_str(&format!(
                    "\n    {}={}  {}={}  {}={}  {}={}",
                    crate::t!("Columns"),
                    ins.column_count,
                    crate::t!("Rows"),
                    ins.row_count,
                    crate::t!("Column spacing"),
                    length(ins.column_spacing),
                    crate::t!("Row spacing"),
                    length(ins.row_spacing)
                ));
            }
            for attribute in &ins.attributes {
                listed.push_str(&format!("\n    {}=\"{}\"", attribute.tag, attribute.value));
            }
            listed
        }
        document::EntityType::AttributeDefinition(a) => format!(
            "{}={}  {}=\"{}\"  {}=\"{}\"\n    {}",
            crate::t!("Tag"),
            a.tag,
            crate::t!("Prompt"),
            a.prompt,
            crate::t!("Default"),
            a.default_value,
            points(&mut [ocs_point(a.insertion_point, a.normal)].into_iter())
        ),
        document::EntityType::Wipeout(w) => {
            points(&mut w.world_boundary_vertices().into_iter().map(world_point))
        }
        // A spline through points may carry no control points at all.
        document::EntityType::Spline(s) if crate::entities::spline::shows_fit_points(s) => {
            let closed = s.flags.closed || s.flags.periodic;
            format!(
                "{}={}  {}={}  {}={}\n    {}",
                crate::t!("Number of fit points"),
                s.fit_points.len(),
                crate::t!("Degree"),
                s.degree,
                crate::t!("Closed"),
                if closed { crate::t!("Yes") } else { crate::t!("No") },
                points(&mut s.fit_points.iter().map(|p| world_point(*p)))
            )
        }
        document::EntityType::Spline(s) => format!(
            "{}\n    {}",
            crate::tf!(
                "{} ctrl pts  degree={}  closed={}",
                s.control_points.len(),
                s.degree,
                s.flags.closed
            ),
            points(&mut s.control_points.iter().map(|p| world_point(*p)))
        ),
        // An ellipse stores its center in world coordinates.
        document::EntityType::Ellipse(e) => {
            let [x, y, z] = xyz(world_point(e.center));
            crate::tf!(
                "center ({},{})  major_len={}  ratio={}",
                x,
                format!("{y},{z}"),
                length(e.major_axis_length()),
                decimal(e.minor_axis_ratio)
            )
            .into_owned()
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod list_details_tests {
    use super::*;
    use document::entities::{EntityType, Point, Polyline3D, Ray, Solid};
    use document::types::Vector3;

    fn details(entity: EntityType) -> String {
        let scene = crate::scene::Scene::new();
        entity_list_details(&scene, &entity, WorkingPlane::default())
    }

    #[test]
    fn points_and_rays_are_listed_with_their_place() {
        let mut point = Point::new();
        point.location = Vector3::new(1.0, 2.0, 3.0);
        assert_eq!(details(EntityType::Point(point)), "(1.0000,2.0000,3.0000)");
        let ray = Ray::new(Vector3::new(1.0, 1.0, 0.0), Vector3::new(0.0, 1.0, 0.0));
        let listed = details(EntityType::Ray(ray));
        assert_eq!(listed, "(1.0000,1.0000,0.0000)  Angle=90");
    }

    /// Objects drawn in a vertical plane show their heights and angles.
    #[test]
    fn objects_in_a_vertical_plane_are_listed_with_their_height() {
        let front = Vector3::new(0.0, -1.0, 0.0);
        let mut polyline = document::entities::LwPolyline::from_points(vec![
            document::types::Vector2::new(2.0, 1.0),
            document::types::Vector2::new(2.0, 7.0),
        ]);
        polyline.normal = front;
        let listed = details(EntityType::LwPolyline(polyline));
        assert!(listed.contains("(2.0000,0.0000,1.0000)"), "{listed}");
        assert!(listed.contains("(2.0000,0.0000,7.0000)"), "{listed}");
        assert!(listed.contains("Normal=("), "{listed}");

        let arc = document::entities::Arc {
            center: Vector3::new(10.0, 5.0, 0.0),
            radius: 5.0,
            start_angle: 270f64.to_radians(),
            end_angle: 90f64.to_radians(),
            normal: front,
            ..Default::default()
        };
        let listed = details(EntityType::Arc(arc));
        assert!(listed.contains("(10.0000,0.0000,5.0000)"), "{listed}");
        assert!(listed.contains("start=270 end=90"), "{listed}");

        let mut insert = document::entities::Insert::new("b", Vector3::new(5.0, 5.0, 0.0));
        insert.rotation = 90f64.to_radians();
        insert.normal = front;
        let listed = details(EntityType::Insert(Box::new(insert)));
        assert!(listed.contains("rot=90"), "{listed}");
    }

    #[test]
    fn a_3d_polyline_is_listed_with_its_vertices_and_length() {
        let polyline = Polyline3D::from_points(vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(3.0, 0.0, 4.0),
            Vector3::new(3.0, 5.0, 4.0),
        ]);
        let listed = details(EntityType::Polyline3D(Box::new(polyline)));
        let lines: Vec<_> = listed.lines().map(str::trim).collect();
        assert_eq!(
            lines,
            [
                "Vertices=3  Closed=No",
                "(0.0000,0.0000,0.0000)",
                "(3.0000,0.0000,4.0000)",
                "(3.0000,5.0000,4.0000)",
                "Length=10.0000",
            ]
        );
    }

    #[test]
    fn a_polyface_mesh_is_listed_with_its_name_and_vertices() {
        let mut mesh = document::entities::PolyfaceMesh::new();
        mesh.add_vertex_xyz(0.0, 0.0, 1.0);
        mesh.add_vertex_xyz(4.0, 0.0, 1.0);
        mesh.add_vertex_xyz(4.0, 3.0, 2.0);
        mesh.add_triangle(1, 2, 3);
        let entity = EntityType::PolyfaceMesh(Box::new(mesh));
        assert_eq!(crate::entities::names::dxf_name(&entity), "POLYFACEMESH");
        let listed = details(entity);
        let lines: Vec<_> = listed.lines().map(str::trim).take(4).collect();
        assert_eq!(
            lines,
            [
                "Vertices=3  Faces=1",
                "(0.0000,0.0000,1.0000)",
                "(4.0000,0.0000,1.0000)",
                "(4.0000,3.0000,2.0000)",
            ]
        );
    }

    #[test]
    fn a_spline_is_listed_with_the_points_it_was_drawn_through() {
        let mut spline = document::entities::Spline::new();
        spline.degree = 3;
        spline.fit_points = vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(5.0, 5.0, 0.0),
            Vector3::new(10.0, 0.0, 2.0),
        ];
        let listed = details(EntityType::Spline(Box::new(spline)));
        let lines: Vec<_> = listed.lines().map(str::trim).take(4).collect();
        assert_eq!(
            lines,
            [
                "Number of fit points=3  Degree=3  Closed=No",
                "(0.0000,0.0000,0.0000)",
                "(5.0000,5.0000,0.0000)",
                "(10.0000,0.0000,2.0000)",
            ]
        );
    }

    #[test]
    fn dimensions_and_hatches_are_listed_with_what_they_show() {
        use document::entities::{Dimension, DimensionLinear, Hatch};
        let mut scene = crate::scene::Scene::new();
        let list = |scene: &crate::scene::Scene, entity: EntityType| {
            entity_list_details(scene, &entity, WorkingPlane::default())
        };
        scene.session.document.dim_styles.get_mut("Standard").expect("a style").dimlfac = 2.0;
        let mut dim = DimensionLinear::new(Vector3::ZERO, Vector3::new(20.0, 0.0, 0.0));
        dim.base.style_name = "Standard".into();
        let dimension = |dim| EntityType::Dimension(Box::new(Dimension::Linear(dim)));
        assert_eq!(
            list(&scene, dimension(dim.clone())),
            "Dimension style=Standard  Measurement=40.0000"
        );
        dim.base.user_text = Some("<> mm".into());
        assert_eq!(
            list(&scene, dimension(dim)),
            "Dimension style=Standard  Measurement=40.0000  Text override=\"<> mm\""
        );

        let mut hatch = Hatch::new();
        hatch.is_solid = false;
        hatch.pattern.name = "ANSI31".into();
        hatch.pattern_scale = 3.0;
        let listed = list(&scene, EntityType::Hatch(Box::new(hatch)));
        assert!(listed.starts_with("Pattern name=ANSI31  Scale=3.0000  Angle=0"), "{listed}");
    }

    #[test]
    fn a_block_reference_is_listed_with_its_attributes_and_grid() {
        use document::entities::{AttributeDefinition, AttributeEntity, Insert};
        let mut insert = Insert::new("DOOR", Vector3::new(1.0, 2.0, 0.0));
        insert.column_count = 3;
        insert.column_spacing = 6.0;
        insert.attributes.push(AttributeEntity::new("WIDTH".into(), "900".into()));
        let listed = details(EntityType::Insert(Box::new(insert)));
        let lines: Vec<_> = listed.lines().map(str::trim).skip(1).collect();
        assert_eq!(lines[1..], ["WIDTH=\"900\""]);
        assert!(lines[0].starts_with("Columns=3  Rows=1  Column spacing=6.0000"), "{listed}");

        let mut definition =
            AttributeDefinition::new("WIDTH".into(), "Door width".into(), "800".into());
        definition.insertion_point = Vector3::new(4.0, 5.0, 0.0);
        let listed = details(EntityType::AttributeDefinition(definition.into()));
        let lines: Vec<_> = listed.lines().map(str::trim).collect();
        assert_eq!(
            lines[..2],
            [
                "Tag=WIDTH  Prompt=\"Door width\"  Default=\"800\"",
                "(4.0000,5.0000,0.0000)",
            ]
        );
    }

    /// Corners of an object facing down are listed where they are.
    #[test]
    fn a_solid_facing_down_is_listed_in_the_ucs() {
        let mut solid = Solid::new(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(-5.0, 0.0, 0.0),
            Vector3::new(0.0, 2.0, 0.0),
            Vector3::new(-5.0, 2.0, 0.0),
        );
        solid.normal = Vector3::new(0.0, 0.0, -1.0);
        let listed = details(EntityType::Solid(Box::new(solid)));
        assert!(listed.contains("(5.0000,2.0000,"), "{listed}");
        assert!(!listed.contains("(-5.0000"), "{listed}");
    }
}

fn world_point(p: document::types::Vector3) -> DVec3 {
    DVec3::new(p.x, p.y, p.z)
}

/// A point stored in the object coordinate system of `normal`, in world
/// coordinates.
fn ocs_point(p: document::types::Vector3, normal: document::types::Vector3) -> DVec3 {
    let (x, y, z) = crate::entities::transform::ocs_point_to_wcs(
        (p.x, p.y, p.z),
        (normal.x, normal.y, normal.z),
    );
    DVec3::new(x, y, z)
}

/// The world direction at `angle` in the object coordinate plane of `normal`.
fn ocs_direction(angle: f64, normal: document::types::Vector3) -> DVec3 {
    let (ax, ay) = crate::entities::transform::ocs_axes((normal.x, normal.y, normal.z));
    let (cos, sin) = (angle.cos(), angle.sin());
    DVec3::new(ax.0, ax.1, ax.2) * cos + DVec3::new(ay.0, ay.1, ay.2) * sin
}

#[cfg(test)]
mod align_selected_bounds_tests {
    use super::*;
    use document::entities::{EntityType, Line};
    use document::types::Vector3;

    fn add_line(app: &mut OpenCADStudio, x1: f64, y1: f64, x2: f64, y2: f64) -> document::Handle {
        app.tabs[app.active_tab]
            .scene
            .add_entity(EntityType::Line(Line::from_points(
                Vector3::new(x1, y1, 0.0),
                Vector3::new(x2, y2, 0.0),
            )))
    }

    fn line_start_x(app: &OpenCADStudio, handle: document::Handle) -> f64 {
        match app.tabs[app.active_tab].scene.session.document.get_entity(handle) {
            Some(EntityType::Line(l)) => l.start.x.min(l.end.x),
            other => panic!("expected a Line, got {other:?}"),
        }
    }

    fn line_max_y(app: &OpenCADStudio, handle: document::Handle) -> f64 {
        match app.tabs[app.active_tab].scene.session.document.get_entity(handle) {
            Some(EntityType::Line(l)) => l.start.y.max(l.end.y),
            other => panic!("expected a Line, got {other:?}"),
        }
    }

    /// A single selected object has no "other object" to align to — refuse
    /// with an informational message rather than silently moving nothing
    /// (or panicking on the empty-bounds case).
    #[test]
    fn refuses_with_fewer_than_two_selected_objects() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let a = add_line(&mut app, 0.0, 0.0, 2.0, 1.0);
        app.tabs[app.active_tab].scene.select_entities(&[a]);
        let i = app.active_tab;

        app.dispatch_families("ALIGNLEFT", i);
        assert_eq!(line_start_x(&app, a), 0.0, "the lone object must not move");
    }

    /// ALIGNLEFT moves every selected object's left edge to the leftmost
    /// edge already present in the selection; ALIGNTOP does the same for
    /// the topmost edge. Both are undoable as one step.
    #[test]
    fn aligns_left_and_top_edges_and_is_undoable() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let left = add_line(&mut app, 0.0, 0.0, 1.0, 1.0); // leftmost & topmost already
        let right = add_line(&mut app, 5.0, -3.0, 8.0, -2.0); // further right and lower
        app.tabs[app.active_tab]
            .scene
            .select_entities(&[left, right]);
        let i = app.active_tab;

        app.dispatch_families("ALIGNLEFT", i);
        assert_eq!(
            line_start_x(&app, left),
            0.0,
            "the already-leftmost object must not move"
        );
        assert_eq!(
            line_start_x(&app, right),
            0.0,
            "the other object's left edge should meet it"
        );

        app.dispatch_families("ALIGNTOP", i);
        assert_eq!(
            line_max_y(&app, left),
            1.0,
            "the already-topmost object must not move"
        );
        assert_eq!(
            line_max_y(&app, right),
            1.0,
            "the other object's top edge should meet it"
        );

        app.undo_steps(1); // undo ALIGNTOP
        assert_eq!(
            line_max_y(&app, right),
            -2.0,
            "undo should restore the pre-ALIGNTOP position"
        );
        app.undo_steps(1); // undo ALIGNLEFT
        assert_eq!(
            line_start_x(&app, right),
            5.0,
            "undo should restore the original geometry"
        );
    }

    /// A hatch and a dimension move with the object they are attached to, once.
    #[test]
    fn attached_objects_align_with_what_they_belong_to() {
        for command in ["ALIGNRIGHT", "ALIGNLEFT", "ALIGNTOP", "ALIGNBOTTOM", "ALIGNHCENTER", "ALIGNVCENTER"] {
            let mut app = OpenCADStudio::new_for_test();
            let _ = app.automation_op(r#"{"op":"new"}"#);
            let i = app.active_tab;
            for line in [
                "RECTANG 0,0 10,6",
                "-HATCH 5,3 \"\"",
                "CIRCLE 25,3 3",
                "DIMRADIUS 28,3 32,6",
                "CENTERMARK 28,3 \"\"",
                "LINE -30,-10 -30,10 \"\"",
                "LINE 50,-20 50,30 \"\"",
            ] {
                let task = app.run_command_line(line);
                app.drive_headless_task(task).unwrap();
            }
            let bounds = |app: &OpenCADStudio, kind: fn(&document::EntityType) -> bool| {
                let document = &app.tabs[i].scene.session.document;
                let entity = document.entities().find(|e| kind(e)).expect("the object is drawn");
                let (min, max) = crate::scene::convert::tess::entity_bounds_in(document, entity);
                [min[0], min[1], max[0], max[1]]
            };
            let kinds: [(&str, fn(&document::EntityType) -> bool, fn(&document::EntityType) -> bool); 2] = [
                (
                    "hatch",
                    |e| matches!(e, document::EntityType::LwPolyline(_)),
                    |e| matches!(e, document::EntityType::Hatch(_)),
                ),
                (
                    "radius",
                    |e| matches!(e, document::EntityType::Circle(_)),
                    |e| matches!(e, document::EntityType::Dimension(_)),
                ),
            ];
            let gaps = |app: &OpenCADStudio| {
                kinds.map(|(name, base, attached)| {
                    let (base, attached) = (bounds(app, base), bounds(app, attached));
                    (name, [attached[0] - base[0], attached[1] - base[1]])
                })
            };
            let before = gaps(&app);
            let start = bounds(&app, kinds[0].1);
            let handles: Vec<_> =
                app.tabs[i].scene.session.document.entities().map(|e| e.common().handle).collect();
            app.tabs[i].scene.select_entities(&handles);
            app.dispatch_families(command, i);
            assert_ne!(bounds(&app, kinds[0].1), start, "{command} moves the rectangle");
            for ((name, was), (_, is)) in before.iter().zip(gaps(&app)) {
                assert!(
                    (was[0] - is[0]).abs() < 1e-6 && (was[1] - is[1]).abs() < 1e-6,
                    "{command}: the {name} left its object, {was:?} is now {is:?}"
                );
            }
        }
    }

    /// The edge met is the one drawn: round the arc of a polyline, and round
    /// what a block reference draws rather than its insertion point.
    #[test]
    fn aligns_arcs_and_block_references_by_what_they_draw() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        for line in ["LINE 2,0 3,0 ", "-BLOCK B 0,0 ALL ", "ERASE ALL ", "-INSERT B 20,0 1 1 0"] {
            let _ = app.run_command_line(line);
        }
        let _ = app.run_command_line("PLINE 0,0 A S -5,5 0,10 ");
        let i = app.active_tab;
        let place = |app: &OpenCADStudio| {
            let document = &app.tabs[i].scene.session.document;
            document.entities().find_map(|e| match e {
                document::EntityType::Insert(insert) => Some(insert.insert_point.x),
                _ => None,
            })
        };
        let arc = |app: &OpenCADStudio| {
            let document = &app.tabs[i].scene.session.document;
            document.entities().find_map(|e| match e {
                document::EntityType::LwPolyline(pl) => Some((pl.common.handle, pl.vertices[0].location.x)),
                _ => None,
            })
        };
        let (polyline, at) = arc(&app).expect("a polyline");
        assert_eq!((at, place(&app)), (0.0, Some(20.0)));
        let insert = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .find(|e| matches!(e, document::EntityType::Insert(_)))
            .map(|e| e.common().handle)
            .expect("a block reference");
        app.tabs[i].scene.select_entities(&[polyline, insert]);
        app.dispatch_families("ALIGNLEFT", i);
        assert_eq!(arc(&app).map(|(_, x)| x), Some(0.0));
        // The line in the block starts 2 to the right of the insertion point.
        let x = place(&app).expect("a block reference");
        assert!((x + 7.0).abs() < 1e-9, "{x}");
    }

    /// A complete, fully-selected group (`Scene::selected_object_units`)
    /// moves as one rigid unit instead of each member line sliding to meet
    /// the *other* members of its own group.
    #[test]
    fn a_complete_group_aligns_as_one_rigid_unit() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let a = add_line(&mut app, 5.0, 0.0, 6.0, 1.0);
        let b = add_line(&mut app, 7.0, 0.0, 8.0, 1.0);
        let other = add_line(&mut app, 0.0, 0.0, 1.0, 1.0);
        app.tabs[app.active_tab]
            .scene
            .create_group("pair".to_string(), vec![a, b]);
        app.tabs[app.active_tab]
            .scene
            .select_entities(&[a, b, other]);
        let i = app.active_tab;

        app.dispatch_families("ALIGNLEFT", i);
        // The group's own left edge (a's, at x=5) moves to meet `other`'s
        // left edge (x=0): a shifts by -5, and b — sharing the same
        // transform — must shift by exactly the same amount, not collapse
        // onto `a`.
        assert_eq!(line_start_x(&app, a), 0.0);
        assert_eq!(
            line_start_x(&app, b),
            2.0,
            "b must keep its offset from a, not collapse onto it"
        );
    }
}

#[cfg(test)]
mod find_replace_command_tests {
    use super::*;

    /// Unicode case mapping can change a string's byte length (`ı` uppercases
    /// to `I`), so the REPLACE keyword split must not slice with offsets
    /// taken from a case-mapped copy.
    #[test]
    fn find_replace_accepts_search_text_whose_case_mapping_changes_length() {
        use crate::entities::traits::EntityTypeOps;
        for (cmd, search, replacement) in [
            ("FIND ı REPLACE x", "ı", "x"),
            ("FINDALL ﬁ REPLACE fi", "ﬁ", "fi"),
            ("FIND ŉ replace n", "ŉ", "n"),
        ] {
            let mut app = OpenCADStudio::new_for_test();
            let i = app.active_tab;
            let mut text = document::entities::Text::new();
            text.value = search.into();
            let handle = app.tabs[i]
                .scene
                .add_entity(document::EntityType::Text(Box::new(text)));
            let _ = app.dispatch_families(cmd, i);
            let entity = app.tabs[i]
                .scene
                .session.document
                .get_entity(handle)
                .expect("the text is still there");
            assert_eq!(
                entity.text_content().as_deref(),
                Some(replacement),
                "{cmd}"
            );
        }
    }

    #[test]
    fn dist_command_respects_drawing_units_precision() {
        let mut app = OpenCADStudio::new_for_test();
        let i = app.active_tab;
        // Simulate changing linear precision to 0 via UNITS dialog apply
        app.dialogs.drawing_units = Some(crate::ui::window::drawing_units::State {
            linear_format: 2,
            linear_precision: 0,
            angular_format: 0,
            angular_precision: 0,
            clockwise: false,
            base_angle: "0".into(),
            insertion_units: 4,
        });
        let _ = app.update(Message::DrawingUnits(crate::ui::window::drawing_units::DrawingUnitsMsg::Apply));

        // Run DIST command
        let _ = app.dispatch_families("DIST", i);
        assert!(app.tabs[i].active_cmd.is_some());

        // First point
        let _ = app.tabs[i]
            .active_cmd
            .as_mut()
            .unwrap()
            .on_point(glam::DVec3::new(0.0, 0.0, 0.0));
        // Second point
        let res = app.tabs[i]
            .active_cmd
            .as_mut()
            .unwrap()
            .on_point(glam::DVec3::new(10.0, 0.0, 0.0));
        match res {
            crate::command::CmdResult::Measurement(msg) => {
                assert!(
                    msg.contains("Distance = 10"),
                    "Expected 'Distance = 10', got: {msg}"
                );
                assert!(
                    msg.contains("Delta X = 10"),
                    "Expected 'Delta X = 10', got: {msg}"
                );
                assert!(
                    msg.contains("Delta Y = 0"),
                    "Expected 'Delta Y = 0', got: {msg}"
                );
                assert!(
                    msg.contains("Delta Z = 0"),
                    "Expected 'Delta Z = 0', got: {msg}"
                );
            }
            _ => panic!("Expected CmdResult::Measurement"),
        }
    }
}

#[cfg(test)]
mod cal_tests {
    use super::*;

    #[test]
    fn cal_evaluates_on_the_shared_engine() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.session.document.header.insertion_units = 4;
        // The prompt takes free text, spaces included; variables, ans and
        // the drawing unit carry through every CAL.
        let _ = app.dispatch_command("CAL");
        let _ = app.feed_active_cmd("$wall = (2 + 1.6) * 1m");
        for (cmd, expected) in [
            ("CAL $wall + 90", "= 3690"),
            ("CAL *2", "= 7380"),
            ("CAL dist([0,0],[3,4])", "= 5"),
            ("CAL 1/0", "CAL:"),
        ] {
            let _ = app.dispatch_command(cmd);
            let last = &app.command_line.history.last().unwrap().text;
            assert!(last.contains(expected), "{cmd}: {last}");
        }
        app.tabs[i].scene.session.document.header.insertion_units = 6;
        let _ = app.dispatch_command("CAL 1500mm");
        let last = &app.command_line.history.last().unwrap().text;
        assert!(last.ends_with("= 1.5"), "{last}");
    }
}

#[cfg(test)]
mod select_similar_clipboard_tests {
    use super::*;
    use iced::futures::StreamExt;

    #[test]
    fn select_similar_releases_command_focus_for_copy_shortcut() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let handles = app.tabs[i].scene.add_entities(
            (0..2)
                .map(|y| {
                    document::EntityType::Line(document::entities::Line::from_points(
                        document::types::Vector3::new(0.0, y as f64, 0.0),
                        document::types::Vector3::new(10.0, y as f64, 0.0),
                    ))
                })
                .collect(),
        );
        app.tabs[i].scene.select_entities(&handles[..1]);
        type Paragraph = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph;
        let mut input = iced::widget::text_input::State::<Paragraph>::new();
        input.focus();
        let task = app.dispatch_command("SELECTSIMILAR");
        if let Some(mut stream) = iced_runtime::task::into_stream(task) {
            while let Some(action) = iced::futures::executor::block_on(stream.next()) {
                if let iced_runtime::Action::Widget(mut operation) = action {
                    operation.focusable(
                        Some(&iced::widget::Id::new(
                            crate::ui::command_line::CMD_INPUT_ID,
                        )),
                        iced::Rectangle::default(),
                        &mut input,
                    );
                }
            }
        }
        assert_eq!(app.tabs[i].scene.session.selection_set.selected.len(), 2);
        assert!(
            !input.is_focused(),
            "empty command input must not capture Ctrl+C"
        );
        let shortcut = if cfg!(target_os = "macos") {
            "CMD+C"
        } else {
            "CTRL+C"
        };
        let _ = app.run_shortcut(shortcut);
        assert_eq!(app.copied.clipboard.len(), 2, "both similar entities must copy");
    }
}

fn start_3dorbit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.plan_lock_holds_orbit(i) {
        return Some(app.finish_dispatch(command_text));
    }
    app.tabs[i].orbit_mode = true;
    app.clear_navigation_hover(i);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["3DORBIT"],
    start_3dorbit
));

fn start_deselect(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].scene.session.deselect_all();
    app.command_line
        .push_output(crate::t!("Deselected.").as_ref());
    app.refresh_properties();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DESELECT", "DESELALL"],
    start_deselect
));

fn start_selectprevious(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    match app.tabs[i].scene.select_previous() {
        Some(count) => app.command_line.push_output(
            crate::tf!("SELECTPREVIOUS: {} object(s) selected.", count).as_ref(),
        ),
        None => app
            .command_line
            .push_error(crate::t!("SELECTPREVIOUS: no previous selection.").as_ref()),
    }
    app.refresh_properties();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SELECTPREVIOUS"],
    start_selectprevious
));

/// ADDSELECTED — draw a new object of the same type as the selected
/// one, inheriting its general properties. (#239)
fn start_addselected(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    Some(app.cmd_add_selected(i))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ADDSELECTED"],
    start_addselected
));

/// QSELECT builds a selection set from one or a few conditions;
/// FILTER is the advanced one, with groups and NOT (#2611).
fn start_qselect(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::QSelect(QSelectMsg::Open)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["QSELECT"],
    start_qselect
));

/// COMMANDHISTORY (and TEXTSCR, the text window) shows or hides the
/// Command History pallet.
fn start_commandhistory(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    let id = crate::ui::dock::PanelId::CommandHistory;
    let open = !app.dock_panel_wanted(id);
    if open {
        app.float_on_first_open(id);
    }
    Some(app.dock_set_open(id, open))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["COMMANDHISTORY", "TEXTSCR"],
    start_commandhistory
));

/// SELHANDLES — report the current selection for diagnostics: the
/// active space (Model / which paper layout), a per-type and
/// per-block breakdown, and the raw comma-separated hex handle list
/// (so what renders on screen can be compared against the file).
fn start_selhandles(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let scene = &app.tabs[i].scene;
    let selected = scene.selected_entities();
    if selected.is_empty() {
        app.command_line.push_error(
            crate::t!("SELHANDLES: no entities selected. Select entities first.")
                .as_ref(),
        );
    } else {
        use std::collections::BTreeMap;
        let space = if scene.session.current_layout == "Model" {
            crate::t!("Model space").into_owned()
        } else {
            crate::tf!("Paper space '{}'", scene.session.current_layout).into_owned()
        };
        let mut handles: Vec<u64> = Vec::with_capacity(selected.len());
        let mut type_counts: BTreeMap<&'static str, usize> = BTreeMap::new();
        let mut block_counts: BTreeMap<String, usize> = BTreeMap::new();
        for (h, e) in &selected {
            handles.push(h.value());
            *type_counts
                .entry(crate::entities::names::dxf_name(e))
                .or_default() += 1;
            if let document::EntityType::Insert(ins) = e {
                *block_counts.entry(ins.block_name.clone()).or_default() += 1;
            }
        }
        handles.sort_unstable();
        let types: Vec<String> = type_counts
            .iter()
            .map(|(t, n)| format!("{t}×{n}"))
            .collect();
        let list: Vec<String> = handles.iter().map(|h| format!("{:X}", h)).collect();
        let mut msg = crate::tf!(
            "SELHANDLES: {} selected in {}\n  Types: {}",
            handles.len(),
            space,
            types.join(", ")
        )
        .into_owned();
        if !block_counts.is_empty() {
            let blocks: Vec<String> = block_counts
                .iter()
                .map(|(b, n)| format!("{b}×{n}"))
                .collect();
            msg.push_str(&crate::tf!("\n  Blocks: {}", blocks.join(", ")).into_owned());
        }
        msg.push_str(&crate::tf!("\n  Handles: {}", list.join(",")).into_owned());
        app.command_line.push_output(&msg);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SELHANDLES", "SELH"],
    start_selhandles
));

/// DBLIST — list data for every entity in the drawing (LIST over the
/// whole database rather than the current selection).
fn start_dblist(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    // Format every entity first so the immutable document borrow is
    // released before writing to the command line.
    let plane = app.tabs[i].ucs_xform().working_plane();
    let lines: Vec<String> = app.tabs[i]
        .scene
        .session.document
        .entities()
        .map(|entity| {
            let type_name = crate::entities::names::dxf_name(entity);
            let common = entity.common();
            let color_str = crate::entities::common::color_label(common.color);
            let linetype = if common.linetype.is_empty() || common.linetype == "ByLayer"
            {
                "ByLayer".to_string()
            } else {
                common.linetype.clone()
            };
            let details = entity_list_details(&app.tabs[i].scene, entity, plane);
            format!(
                "{type_name}  {}:{:X}  {}:{}  {}:{}  LT:{}{}",
                crate::t!("Handle"),
                common.handle.value(),
                crate::t!("Layer"),
                common.layer,
                crate::t!("Color"),
                color_str,
                linetype,
                if details.is_empty() {
                    String::new()
                } else {
                    format!("\n    {details}")
                }
            )
        })
        .collect();
    if lines.is_empty() {
        app.command_line
            .push_info(crate::t!("DBLIST: drawing has no entities.").as_ref());
    } else {
        let count = lines.len();
        for l in lines {
            app.command_line.push_output(&l);
        }
        app.command_line
            .push_output(crate::tf!("DBLIST: {count} objects.").as_ref());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DBLIST"],
    start_dblist
));

/// ── Break / Join ─────────────────────────────────────────────────
fn start_join(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::join::JoinCommand;
    // Pickfirst: with objects already selected, join them right
    // away instead of asking for a selection again.
    // In pick order: the first object picked gives the result its layer and
    // other properties (#4862).
    let selected: Vec<document::Handle> = app.tabs[i].scene.selected_handles_in_order();
    if selected.len() >= 2 {
        let task =
            app.apply_cmd_result(crate::command::CmdResult::Edit(DocumentEdit::JoinEntities(selected)));
        return Some(task);
    }
    let mut cmd = JoinCommand::new();
    if let Some(handle) = selected.first() {
        if let Some(entity) = app.tabs[i].scene.session.document.get_entity(*handle).cloned() {
            cmd = cmd.with_source(*handle, entity);
        }
    }
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["JOIN"],
    start_join
));

fn start_pedit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::pedit::{PeditCommand, PeditTarget};
    let info = app.tabs[i]
        .scene
        .session.document
        .entities()
        .filter_map(|e| {
            let h = e.common().handle.value();
            match e {
                document::EntityType::LwPolyline(_)
                | document::EntityType::Polyline2D(_)
                | document::EntityType::Polyline3D(_) => Some((
                    h,
                    PeditTarget {
                        is_poly: true,
                        convertible: false,
                        mesh_size: None,
                        mesh_closed: None,
                    },
                )),
                document::EntityType::Line(_) | document::EntityType::Arc(_) => Some((
                    h,
                    PeditTarget {
                        is_poly: false,
                        convertible: true,
                        mesh_size: None,
                        mesh_closed: None,
                    },
                )),
                document::EntityType::PolygonMesh(mesh) => Some((
                    h,
                    PeditTarget {
                        is_poly: true,
                        convertible: false,
                        mesh_size: Some((
                            mesh.m_vertex_count.max(0) as usize,
                            mesh.n_vertex_count.max(0) as usize,
                        )),
                        mesh_closed: Some((mesh.is_closed_m(), mesh.is_closed_n())),
                    },
                )),
                _ => None,
            }
        })
        .collect();
    // Pickfirst: an already-selected polyline (or line/arc, via
    // the convert prompt) skips the select step.
    let preselected: Vec<document::Handle> =
        app.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
    let header = &app.tabs[i].scene.session.document.header;
    let cmd_obj = PeditCommand::new(
        info,
        header.surface_type,
        header.surface_u_density,
        header.surface_v_density,
    )
    .with_entities(app.tabs[i].scene.session.document.entities().cloned())
    .with_preselection(&preselected);
    app.command_line.push_info(&cmd_obj.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd_obj));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PEDIT"],
    start_pedit
));

fn start_mledit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::mledit::{MlineEditCommand, MlineEditTarget};
    let document = &app.tabs[i].scene.session.document;
    let targets = document
        .entities()
        .filter_map(|entity| {
            let document::EntityType::MLine(mline) = entity else {
                return None;
            };
            let style = crate::entities::mline::resolved_mline_style(mline, document)
                .cloned()
                .unwrap_or_else(document::objects::MLineStyle::standard);
            Some((
                entity.common().handle.value(),
                MlineEditTarget {
                    entity: mline.as_ref().clone(),
                    style,
                },
            ))
        })
        .collect();
    let command = MlineEditCommand::new(targets);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MLEDIT"],
    start_mledit
));

fn start_splinedit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::splinedit::SplineditCommand;
    let mut cmd_obj =
        SplineditCommand::new().with_delete_source(app.prefs.delete_objects != 0);
    let selected: Vec<_> = app.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
    if let [handle] = selected.as_slice() {
        if let Some(entity @ document::EntityType::Spline(_)) =
            app.tabs[i].scene.session.document.get_entity(*handle).cloned()
        {
            if app.reject_locked_edit(i, *handle) {
                return Some(Task::none());
            }
            if let Some(c) = cmd_obj.pick_injection_mut() { c.inject_picked_entity(entity) }
            cmd_obj.on_entity_pick(*handle, glam::DVec3::ZERO);
        }
    }
    app.command_line.push_info(&cmd_obj.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd_obj));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SPLINEDIT"],
    start_splinedit
));

/// Bare ATTEDIT (and the ATE/EATTEDIT forms) open the attribute
/// editor dialog. If a single block with attributes is already
/// selected it opens on that block; otherwise the pick command runs
/// and the editor opens once a block is chosen (see `command_driver`).
fn start_eattedit(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_attedit_dialog();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EATTEDIT"],
    start_eattedit
));

/// ATTEDIT edits the values in the attribute value form.
fn start_attedit(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.start_attedit_pick(
        crate::modules::draw::modify::attedit::AtteditKind::Classic,
        None,
    );
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ATTEDIT"],
    start_attedit
));

fn start_eattedit_value(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].active_cmd = None;
    app.attr_editor_value_back();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_EATTEDIT_VALUE"],
    start_eattedit_value
));

fn start_attedit_form_value(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].active_cmd = None;
    app.attribute_form_value_back();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_ATTEDIT_FORM_VALUE"],
    start_attedit_form_value
));

fn start_bedit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].refedit_session.is_some() {
        app.command_line.push_error(
            crate::t!("BEDIT: finish the active REFEDIT (REFCLOSE) first.").as_ref(),
        );
    } else {
        // Jump straight to begin when a single INSERT is preselected.
        let selected: Vec<_> =
            app.tabs[i].scene.selected_entities().into_iter().collect();
        if selected.len() == 1 {
            if let Some(document::EntityType::Insert(_)) =
                selected.first().map(|(_, e)| e)
            {
                let handle = selected[0].0;
                let _ =
                    app.dispatch_command(&format!("BEDIT_BEGIN:{}", handle.value()));
                return Some(Task::none());
            }
        }
        app.open_bedit_dialog(i);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BEDIT"],
    start_bedit
));

fn start_bsave(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    // The saved block reaches the recovery copy now rather than at
    // the next SAVETIME tick, so a crash before leaving the editor
    // keeps it.
    #[cfg(not(target_arch = "wasm32"))]
    if app.save_block_edit(i) {
        let target = app.autosave_target(i);
        let version = app.tabs[i].scene.session.document.version;
        return Some(app.queue_native_save(
            i,
            target,
            version,
            crate::app::SavePurpose::Autosave,
            crate::app::SaveContinuation::None,
            false,
            false,
        ));
    }
    #[cfg(target_arch = "wasm32")]
    app.save_block_edit(i);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BSAVE"],
    start_bsave
));

fn start_bclose(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].active_block_edit.is_none() {
        app.command_line
            .push_error(crate::t!("No block editor is open.").as_ref());
    } else {
        return Some(app.request_block_edit_close(
            i,
            crate::app::block_editor::BlockEditContinuation::Close,
        ));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BCLOSE"],
    start_bclose
));

fn start_bedit_save(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.save_block_edit(i) {
        app.close_block_edit(i, false);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BEDIT_SAVE"],
    start_bedit_save
));

fn start_bedit_discard(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].active_block_edit.is_none() {
        app.command_line
            .push_error(crate::t!("No block editor is open.").as_ref());
    } else {
        app.close_block_edit(i, true);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BEDIT_DISCARD"],
    start_bedit_discard
));

fn start_alignleft(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.align_selected_bounds(i, cmd);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &[
        "ALIGNLEFT",
        "ALIGNHCENTER",
        "ALIGNRIGHT",
        "ALIGNTOP",
        "ALIGNVCENTER",
        "ALIGNBOTTOM"
    ],
    start_alignleft
));

fn start_divide(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::inquiry::divide::DivideCommand;
    let cmd = DivideCommand::new().with_blocks(app.tabs[i].scene.custom_block_names());
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIVIDE"],
    start_divide
));

fn start_measure(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::inquiry::divide::MeasureCommand;
    let cmd =
        MeasureCommand::new().with_blocks(app.tabs[i].scene.custom_block_names());
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MEASURE"],
    start_measure
));

/// ── FLATTEN — move selected (or all) entities to Z=0 ─────────────
fn start_flatten(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    // Without a selection, ask for the objects first.
    if app.tabs[i].scene.selected_entities().is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("FLATTEN");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
        return Some(Task::none());
    }
    let scene = &app.tabs[i].scene;
    let handles = crate::modules::draw::modify::flatten::collect_flatten_handles(scene);
    if handles.is_empty() {
        app.command_line
            .push_error(crate::t!("FLATTEN: no entities.").as_ref());
    } else {
        let candidate_count = handles.len();
        let updates = crate::modules::draw::modify::flatten::plan_flatten(
            &app.tabs[i].scene,
            &handles,
        );
        let moved = if updates.is_empty() {
            0
        } else {
            app.push_undo_snapshot(i, "FLATTEN");
            let moved = crate::modules::draw::modify::flatten::apply_flatten_updates(
                &mut app.tabs[i].scene,
                updates,
            );
            if moved == 0 {
                app.discard_last_undo_entry(i);
            }
            moved
        };
        if moved > 0 {
            app.tabs[i].dirty = true;
            app.refresh_properties();
        }
        app.command_line.push_output(
            crate::tf!(
                "FLATTEN: {} entity(ies) moved to Z=0; {} unchanged or unsupported.",
                moved,
                candidate_count.saturating_sub(moved)
            )
            .as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FLATTEN"],
    start_flatten
));

/// -DATAEXTRACTION: run a saved extraction from the command line.
fn start_dataextraction(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let command = crate::modules::annotate::data_extract::TemplateCommand {
        drawing_dir: app.tabs[i]
            .current_path
            .as_deref()
            .and_then(std::path::Path::parent)
            .map(std::path::Path::to_path_buf),
    };
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["-DATAEXTRACTION"],
    start_dataextraction
));

fn start_find_objects_gathered(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.find_objects_gathered(i);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["FIND_OBJECTS_GATHERED"],
    start_find_objects_gathered
));

/// FILTER <name>: a saved filter, applied without the dialog.
fn start_filter_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    Some(app.apply_saved_filter(&cmd["FILTER ".len()..]))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "FILTER ",
    start: start_filter_args,
});

fn start_bedit_new_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    if app.tabs[i].refedit_session.is_some() {
        app.command_line.push_error(
            crate::t!("BEDIT: finish the active REFEDIT (REFCLOSE) first.").as_ref(),
        );
        return Some(Task::none());
    }
    let raw_name = &cmd["BEDIT_NEW:".len()..];
    let block_name = match crate::scene::block_service::validate_block_name(raw_name) {
        Ok(n) => n,
        Err(e) => {
            app.command_line.push_error(&e.to_string());
            return Some(Task::none());
        }
    };
    if let Some(br) = app.tabs[i].scene.session.document.block_records.get(&block_name) {
        let real_name = br.name.clone();
        return Some(app.dispatch_command(&format!("BEDIT_OPEN:{real_name}")));
    }
    if app.tabs[i].active_block_edit_session().is_some() {
        return Some(app.request_block_edit_close(
            i,
            crate::app::block_editor::BlockEditContinuation::Create(block_name),
        ));
    }
    let pre_doc = app.tabs[i].scene.session.document.clone();
    app.tabs[i].scene.define_block_raw(
        &block_name,
        document::types::Vector3::ZERO,
        vec![],
    );
    let Some(record) = app.tabs[i].scene.session.document.block_records.get(&block_name)
    else {
        return Some(Task::none());
    };
    let br_handle = record.handle;
    app.start_block_edit_session(i, block_name, br_handle, Some(pre_doc));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "BEDIT_NEW:",
    start: start_bedit_new_args,
});

fn start_bsaveas_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    app.save_block_edit_as(i, &cmd["BSAVEAS:".len()..]);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "BSAVEAS:",
    start: start_bsaveas_args,
});

fn start_dataextraction_run_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let path = cmd
        .trim_start_matches("-DATAEXTRACTION _RUN ")
        .trim()
        .to_string();
    app.run_extraction_template(&path);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-DATAEXTRACTION _RUN ",
    start: start_dataextraction_run_args,
});

fn start_bedit_begin_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    if app.tabs[i].refedit_session.is_some() {
        app.command_line.push_error(
            crate::t!("BEDIT: finish the active REFEDIT (REFCLOSE) first.").as_ref(),
        );
        return Some(Task::none());
    }
    use document::Handle;

    let block_name = if let Some(name) = cmd.strip_prefix("BEDIT_OPEN:") {
        name.to_string()
    } else {
        let handle_u64: u64 = cmd["BEDIT_BEGIN:".len()..].parse().unwrap_or(0);
        let insert_handle = Handle::new(handle_u64);
        if app.reject_locked_edit(i, insert_handle) {
            return Some(Task::none());
        }
        match app.tabs[i].scene.session.document.get_entity(insert_handle) {
            Some(document::EntityType::Insert(ins)) => {
                // Evaluated INSERTs point at anonymous geometry variants.
                // Their authoring graph belongs to the original definition.
                let doc = &app.tabs[i].scene.session.document;
                doc.dynamic_definition_for_insert(insert_handle)
                    .and_then(|definition| {
                        doc.block_records.iter().find(|br| br.handle == definition)
                    })
                    .map(|br| br.name.clone())
                    .unwrap_or_else(|| ins.block_name.clone())
            }
            _ => {
                app.command_line.push_error(
                    crate::t!("BEDIT: selected object is not a block reference.")
                        .as_ref(),
                );
                return Some(Task::none());
            }
        }
    };

    // Resolve the block record; reject external references (xrefs).
    let (br_handle, is_xref) =
        match app.tabs[i].scene.session.document.block_records.get(&block_name) {
            Some(br) => (br.handle, br.flags.is_xref || br.flags.is_xref_overlay),
            None => {
                app.command_line.push_error(
                    crate::tf!("BEDIT: block \"{}\" not found.", block_name).as_ref(),
                );
                return Some(Task::none());
            }
        };
    if is_xref {
        app.command_line.push_error(
            crate::t!("BEDIT: cannot edit an external reference (xref).").as_ref(),
        );
        return Some(Task::none());
    }
    if let Some(session) = app.tabs[i].active_block_edit_session() {
        if session.br_handle == br_handle {
            return Some(Task::none());
        }
        return Some(app.request_block_edit_close(
            i,
            crate::app::block_editor::BlockEditContinuation::Switch(block_name),
        ));
    }

    app.start_block_edit_session(i, block_name, br_handle, None);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "BEDIT_BEGIN:",
    start: start_bedit_begin_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "BEDIT_OPEN:",
    start: start_bedit_begin_args,
});

fn start_find_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let all_mode = cmd.starts_with("FINDALL");
    let rest = cmd.split_once(' ').map(|(_, r)| r.trim()).unwrap_or("");

    // Split at " REPLACE " keyword (case-insensitive). ASCII case
    // mapping keeps byte offsets valid for slicing `rest`.
    let (search, replacement) =
        if let Some(pos) = rest.to_ascii_uppercase().find(" REPLACE ") {
            (&rest[..pos], Some(rest[pos + 9..].trim()))
        } else {
            (rest, None)
        };

    if search.is_empty() {
        app.command_line
            .push_error(crate::t!("FIND: specify search text.").as_ref());
    } else {
        let search_lc = search.to_lowercase();
        let mut count = 0usize;
        let handles: Vec<document::Handle> = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|e| {
                use crate::entities::traits::EntityTypeOps;
                let txt = e.text_content()?;
                if txt.to_lowercase().contains(&search_lc) {
                    Some(e.common().handle)
                } else {
                    None
                }
            })
            .collect();

        if let Some(rep) = replacement {
            // Replace mode
            let targets: Vec<_> = if all_mode {
                handles.clone()
            } else {
                handles.iter().copied().take(1).collect()
            }
            .into_iter()
            .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
            .collect();
            if targets.is_empty() {
                app.command_line.push_output(
                    crate::tf!("FIND: \"{}\" not found.", search).as_ref(),
                );
            } else {
                app.push_undo_snapshot(i, "FIND/REPLACE");
                for h in &targets {
                    if let Some(e) = app.tabs[i].scene.session.document.get_entity_mut(*h) {
                        crate::entities::traits::EntityTypeOps::replace_text(
                            e, search, rep,
                        );
                        count += 1;
                    }
                }
                app.tabs[i].dirty = true;
                app.command_line.push_output(
                    crate::tf!(
                        "FIND/REPLACE: replaced {} occurrence(s) of \"{}\" → \"{}\".",
                        count,
                        search,
                        rep
                    )
                    .as_ref(),
                );
                app.refresh_properties();
            }
        } else {
            // List mode
            if handles.is_empty() {
                app.command_line.push_output(
                    crate::tf!("FIND: \"{}\" not found.", search).as_ref(),
                );
            } else {
                for h in &handles {
                    if let Some(e) = app.tabs[i].scene.session.document.get_entity(*h) {
                        use crate::entities::traits::EntityTypeOps;
                        let txt = e.text_content().unwrap_or_default();
                        app.command_line.push_output(
                            crate::tf!("  Handle {:X}: \"{}\"", h.value(), txt)
                                .as_ref(),
                        );
                    }
                }
                app.command_line.push_output(
                    crate::tf!("FIND: {} match(es) for \"{}\".", handles.len(), search)
                        .as_ref(),
                );
            }
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "FIND ",
    start: start_find_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "FINDALL ",
    start: start_find_args,
});

fn start_selectsimilar_settings(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.dialogs.select_similar_settings = Some(app.prefs.select_similar_mode);
    app.active_modal = Some(crate::app::ModalKind::SelectSimilarSettings);
    app.reset_modal_geometry();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SELECTSIMILAR SETTINGS", "SELECTSIMILAR SE"],
    start_selectsimilar_settings
));

fn start_selectsimilar(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].scene.session.selection_set.selected.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let command = SelectObjectsCommand::with_settings(
            "SELECTSIMILAR",
            "SELECTSIMILAR",
            "Select objects or [SEttings]:",
            || crate::command::CmdResult::Dispatch("SELECTSIMILAR SETTINGS".to_string()),
        );
        app.command_line.push_info(&command.prompt());
        app.command_line.set_step_options(command.options());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else {
        let added = app.tabs[i].scene.select_similar(app.prefs.select_similar_mode);
        app.command_line
            .push_output(crate::tf!("Select Similar: {} added.", added).as_ref());
        if added != 0 {
            app.queue_properties_refresh(i);
        }
        // The completed selection belongs to the canvas; an empty
        // focused command field would swallow the next Ctrl+C.
        return Some(app.unfocus_widgets());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SELECTSIMILAR", "SELSIM"],
    start_selectsimilar
));

fn start_filter(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::FilterDialog(
        crate::app::filter_dialog::FilterMsg::Open(None),
    )))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FILTER"],
    start_filter
));

fn start_bsaveas(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.open_block_save_as_dialog(i);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BSAVEAS"],
    start_bsaveas
));

/// BSAVEFILE — the block open in the Block Editor, to a file of its own.
fn start_bsavefile(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let picked = app.save_edited_block_as_file(i);
    Some(Task::batch([app.finish_dispatch(command_text), picked]))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BSAVEFILE"],
    start_bsavefile
));

/// ── MASSPROP — area, perimeter, centroid of selected entities ────
///
/// The values are in the current UCS, as the Reference Application measures
/// them, and in the drawing's units with every place LUPREC asks for, as LIST
/// writes them. A closed curve or region in the UCS XY plane also has the
/// moments of its section. The report can then go to a file or a table.
fn start_massprop(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::entities::prompt_values::{area_value as area, decimal, length};
    let selected = app.tabs[i].scene.selected_entities();
    let plane = app.tabs[i].ucs_xform().working_plane();
    let mut report = super::massprop::MassPropReport::default();
    if selected.is_empty() {
        // Without a selection, ask for the objects first.
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("MASSPROP");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
        return Some(Task::none());
    } else {
        // Running totals for a closing summary line over several objects:
        // (count, area or volume, perimeter, weighted centroid, all in the XY plane).
        let mut flat = (0usize, 0.0, 0.0, DVec3::ZERO, true);
        let mut solid = (0usize, 0.0, DVec3::ZERO);
        // The flat objects as one built-up section, while every one has its own.
        let mut built_up: Option<ocs_geom::geom2d::Section> = None;
        let mut every_section = true;
        for (handle, _) in &selected {
            if let Some(entity) = app.tabs[i].scene.session.document.get_entity(*handle) {
                use crate::entities::traits::EntityTypeOps;
                // A solid's properties come from its B-rep:
                // integrated over its faces to about ten digits,
                // a fine mesh only where a trim cannot be
                // followed — not the display mesh.
                let acis = match entity {
                    document::EntityType::Solid3D(solid) => Some(&solid.acis_data),
                    document::EntityType::Body(body) => Some(&body.acis_data),
                    _ => None,
                };
                if let Some(acis) = acis {
                    let properties = crate::scene::convert::solid3d_tess::acis_record(acis)
                        .and_then(|body| ocs_solid::model::mass_properties(&body).ok())
                        .map(|estimate| {
                            crate::scene::model::mass::MassProperties::from_estimate(&estimate)
                                .in_frame(plane)
                        });
                    let Some(p) = properties else {
                        app.command_line.push_error(
                            crate::tf!(
                                "MASSPROP: {} has no closed body to measure.",
                                crate::entities::names::dxf_name(entity),
                            )
                            .as_ref(),
                        );
                        continue;
                    };
                    // Volume and moments are not lengths: they keep the
                    // decimal form at LUPREC in every LUNITS mode.
                    solid.0 += 1;
                    solid.1 += p.volume;
                    solid.2 += DVec3::from(p.centroid) * p.volume;
                    let [x, y, z] = p.centroid.map(length);
                    let [ix, iy, iz] = p.moment_of_inertia.map(decimal);
                    let [pxy, pyz, pzx] = p.product_of_inertia.map(decimal);
                    let [rx, ry, rz] = p.radii_of_gyration.map(length);
                    let [i1, i2, i3] = p.principal_moments.map(decimal);
                    report.object(
                        crate::tf!(
                            "{}  Volume={}  Centroid=({},{},{})",
                            crate::entities::names::dxf_name(entity),
                            decimal(p.volume),
                            x,
                            y,
                            z,
                        )
                        .as_ref(),
                    );
                    report.values(
                        crate::tf!("Moments of inertia  X={}  Y={}  Z={}", ix, iy, iz,).as_ref(),
                    );
                    report.values(
                        crate::tf!("Products of inertia  XY={}  YZ={}  ZX={}", pxy, pyz, pzx,)
                            .as_ref(),
                    );
                    report.values(
                        crate::tf!("Radii of gyration  X={}  Y={}  Z={}", rx, ry, rz,).as_ref(),
                    );
                    report.values(
                        crate::tf!(
                            "Principal moments about centroid  I={}  J={}  K={}",
                            i1,
                            i2,
                            i3,
                        )
                        .as_ref(),
                    );
                    continue;
                }
                if let Some(props) = entity.mass_props() {
                    let world = DVec3::new(props.cx, props.cy, props.cz);
                    let centroid = plane.to_local(world);
                    // An object in the UCS XY plane has a 2D centroid; any
                    // other a 3D one, as the Reference Application gives a region's.
                    let in_plane = lies_in_xy_plane(entity, plane, world);
                    flat.0 += 1;
                    flat.1 += props.area;
                    flat.2 += props.perimeter;
                    flat.3 += centroid * props.area;
                    flat.4 &= in_plane;
                    let text = if in_plane {
                        crate::tf!(
                            "{}  Area={}  Perimeter={}  Centroid=({},{})",
                            crate::entities::names::dxf_name(entity),
                            area(props.area),
                            length(props.perimeter),
                            length(centroid.x),
                            length(centroid.y),
                        )
                    } else {
                        crate::tf!(
                            "{}  Area={}  Perimeter={}  Centroid=({},{},{})",
                            crate::entities::names::dxf_name(entity),
                            area(props.area),
                            length(props.perimeter),
                            length(centroid.x),
                            length(centroid.y),
                            length(centroid.z),
                        )
                    };
                    report.object(text.as_ref());
                    let section = in_plane
                        .then(|| super::massprop::section_of(entity, plane, props.area))
                        .flatten();
                    every_section &= section.is_some();
                    if let Some(section) = section {
                        for line in super::massprop::section_lines(&section) {
                            report.values(&line);
                        }
                        built_up = Some(built_up.map_or(section, |sum| sum.joined(section)));
                    }
                }
            }
        }
        // Several objects: one line with their sum, for quantities (#4981).
        // The centroid is the area- (or volume-) weighted mean of theirs.
        if flat.0 > 1 {
            let c = if flat.1.abs() > 0.0 { flat.3 / flat.1 } else { DVec3::ZERO };
            let text = if flat.4 {
                crate::tf!(
                    "Total ({})  Area={}  Perimeter={}  Centroid=({},{})",
                    flat.0,
                    area(flat.1),
                    length(flat.2),
                    length(c.x),
                    length(c.y),
                )
            } else {
                crate::tf!(
                    "Total ({})  Area={}  Perimeter={}  Centroid=({},{},{})",
                    flat.0,
                    area(flat.1),
                    length(flat.2),
                    length(c.x),
                    length(c.y),
                    length(c.z),
                )
            };
            report.object(text.as_ref());
            if let Some(section) = built_up.filter(|_| every_section) {
                for line in super::massprop::section_lines(&section) {
                    report.values(&line);
                }
            }
        }
        if solid.0 > 1 {
            let c = if solid.1.abs() > 0.0 { solid.2 / solid.1 } else { DVec3::ZERO };
            report.object(
                crate::tf!(
                    "Total ({})  Volume={}  Centroid=({},{},{})",
                    solid.0,
                    decimal(solid.1),
                    length(c.x),
                    length(c.y),
                    length(c.z),
                )
                .as_ref(),
            );
        }
    }
    for line in report.lines() {
        app.command_line.push_output(line);
    }
    app.offer_massprop_output(i, report);
    // The report runs past the few overlay lines (a solid's Volume line
    // scrolled out of sight, #4004): show it in the expanded history.
    let finish = app.finish_dispatch(command_text);
    if app.command_line.history_open {
        return Some(finish);
    }
    Some(Task::batch([
        finish,
        Task::done(Message::CommandHistory(
            crate::ui::command_line::CommandHistoryMsg::Toggle,
        )),
    ]))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MASSPROP"],
    start_massprop
));

/// Whether a curve or region lies in the XY plane of `plane` (the current
/// UCS): its plane is parallel to it and its `centroid` at Z 0. A line lies in
/// it when both ends do. An object with no plane to read uses its centroid.
fn lies_in_xy_plane(entity: &document::EntityType, plane: WorkingPlane, centroid: DVec3) -> bool {
    const TOLERANCE: f64 = 1e-9;
    // The tolerance grows with the distance from the world origin, so rounding
    // in survey coordinates does not lift an object out of the plane.
    let at_zero =
        |world: DVec3| plane.to_local(world).z.abs() <= TOLERANCE * (1.0 + world.length());
    if let document::EntityType::Line(line) = entity {
        return at_zero(world_point(line.start)) && at_zero(world_point(line.end));
    }
    // A parallel plane puts every point at the centroid's Z.
    let parallel = match crate::entities::profile::profile_geometry(entity) {
        Some((profile, _, _)) => profile
            .normal()
            .is_some_and(|normal| DVec3::from_array(normal).cross(plane.z).length() <= TOLERANCE),
        None => true,
    };
    parallel && at_zero(centroid)
}

fn start_dataextraction_2(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_data_extraction();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DATAEXTRACTION", "EATTEXT"],
    start_dataextraction_2
));

/// ATTEXT works on an unsaved drawing: it keeps its settings in memory
/// instead of writing a `.dxex` file next to the drawing.
fn start_attext(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_attext();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ATTEXT"],
    start_attext
));

fn start_findall(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    use crate::command::ValuePromptCommand;
    let c = ValuePromptCommand::new(
        "FINDALL",
        "FINDALL  text to find  (add REPLACE <text> by typing):",
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[app.active_tab].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FINDALL"],
    start_findall
));

/// ── QSELECT — quick-select entities by property ───────────────────
/// QSELECT TYPE <type>            — select all entities of a type
/// QSELECT LAYER <name>           — equality on any property
/// QSELECT RADIUS >= 10           — compare a numeric property
/// QSELECT NOT LINETYPE Hidden    — turn the whole test around
/// QSELECT EDGES LAYER Walls      — their edges (VERTICES, SEGMENTS, FACES)
/// Values take the dialog's wildcards (`*`, `?`, `#`, `~`, a
/// comma-separated list). Bare QSELECT opens the dialog above.
fn start_qselect_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd.split_once(' ').map(|(_, r)| r.trim()).unwrap_or("");
    let parse = crate::filter::qselect::parse_command_line;
    // A part's name leads a whole condition; before a value it is a property.
    let of_parts = rest.split_once(char::is_whitespace).and_then(|(word, rest)| {
        let starts_with_op = rest.trim_start().starts_with(['=', '!', '<', '>']);
        let parts = crate::app::QSelectParts::from_word(word).filter(|_| !starts_with_op)?;
        Some((parts, parse(rest).ok()?))
    });
    let (parts, filter) = match of_parts.map_or_else(|| parse(rest).map(|filter| (Default::default(), filter)), Ok) {
        Ok(found) => found,
        Err(message) => {
            app.command_line.push_info(message);
            return Some(Task::none());
        }
    };
    let matched = app.tabs[i].scene.filter_matches(
        crate::app::QSelectScope::CurrentSpace,
        &filter,
        false,
    );

    if matched.is_empty() {
        app.command_line
            .push_output(crate::t!("QSELECT: no matching entities.").as_ref());
    } else {
        app.tabs[i].scene.session.deselect_all();
        let message = if parts == crate::app::QSelectParts::Objects {
            for h in &matched {
                app.tabs[i].scene.select_entity(*h, false);
            }
            crate::tf!("QSELECT: {} entity(ies) selected.", matched.len())
        } else {
            let count = app.select_found(i, matched, crate::app::QSelectResult::New, parts);
            crate::tf!("QSELECT: {} object(s) selected.", count)
        };
        app.command_line.push_output(message.as_ref());
        app.refresh_properties();
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "QSELECT ",
    start: start_qselect_args,
});

/// ── Selection utilities ───────────────────────────────────────
fn start_selectall(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    let count = app.tabs[i].scene.select_all_visible();
    app.command_line
        .push_output(crate::tf!("SELECTALL: {} object(s) selected.", count).as_ref());
    app.refresh_properties();
    // Same as SELECTSIMILAR: leave the command field so Ctrl+C
    // reaches COPYCLIP.
    Some(app.unfocus_widgets())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SELECTALL"],
    start_selectall
));

/// ── SELECT — a selection set for the next command ─────────────
/// Objects already selected are taken as they are; otherwise the
/// prompt gathers them. PICKADD=2 also leaves them selected.
fn start_select(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    if cmd != "_SELECT_DONE" {
        let found = app.tabs[i].scene.session.selection_set.selected.len();
        if found == 0 {
            use crate::modules::draw::select::SelectObjectsCommand;
            let cmd = SelectObjectsCommand::routed("SELECT", "_SELECT_DONE");
            app.command_line.push_info(&cmd.prompt());
            app.tabs[i].active_cmd = Some(Box::new(cmd));
            return Some(Task::none());
        }
        app.command_line
            .push_output(crate::tf!("{found} found").as_ref());
    }
    let tab = &mut app.tabs[i];
    tab.scene.remember_selection_set();
    tab.prev_selection = tab.scene.session.selection_set.selected.iter().copied().collect();
    if !app.prefs.pick_add_retains {
        tab.scene.session.deselect_all();
        app.queue_properties_refresh(i);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SELECT", "PSELECT"],
    start_select
));
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_SELECT_DONE"],
    start_select
));

/// ── LIST — entity info ────────────────────────────────────────
fn start_list(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let selected: Vec<_> = app.tabs[i].scene.selected_entities();
    if selected.is_empty() {
        // Without a selection, ask for the objects first.
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("LIST");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
        return Some(Task::none());
    } else {
        let plane = app.tabs[i].ucs_xform().working_plane();
        for (handle, _) in &selected {
            if let Some(entity) = app.tabs[i].scene.session.document.get_entity(*handle) {
                let type_name = crate::entities::names::dxf_name(entity);
                let common = entity.common();
                let color_str = crate::entities::common::color_label(common.color);
                let linetype =
                    if common.linetype.is_empty() || common.linetype == "ByLayer" {
                        "ByLayer".to_string()
                    } else {
                        common.linetype.clone()
                    };
                // Entity-specific details
                let details = entity_list_details(&app.tabs[i].scene, entity, plane);
                let object = crate::ui::command_line::HistoryObject {
                    tab: app.tabs[i].id,
                    generation: app.tabs[i].document_generation,
                    layout: app.tabs[i].scene.session.current_layout.clone(),
                    handle: *handle,
                };
                app.command_line.push_object(
                    crate::tf!(
                        "{type_name}  Handle:{:X}  Layer:{}  Color:{}  LT:{}{}",
                        handle.value(),
                        common.layer,
                        color_str,
                        linetype,
                        if details.is_empty() {
                            String::new()
                        } else {
                            format!("\n    {details}")
                        }
                    )
                    .as_ref(),
                    object,
                );
            }
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LIST"],
    start_list
));

fn start_align(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::align::AlignCommand;

    let selected: Vec<document::Handle> =
        app.tabs[i].scene.session.selection_set.selected.iter().copied().collect();

    let cmd = AlignCommand::with_selection(selected);

    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ALIGN"],
    start_align
));

fn start_fit_transform(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::fit_transform::FitTransformCommand;

    let selected: Vec<document::Handle> =
        app.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
    let cmd = FitTransformCommand::with_selection(selected);
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TRANSFORM"],
    start_fit_transform
));

/// ── Find / Replace ────────────────────────────────────────────────
/// FIND <search>              — list all Text/MText/Dimension containing <search>
/// FIND <search> REPLACE <rep> — replace first occurrence (case-insensitive)
/// FINDALL <search> REPLACE <rep> — replace all occurrences
fn start_find(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::Find(FindMsg::Open)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FIND"],
    start_find
));

fn start_cal(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    use crate::command::FreeTextValuePromptCommand;
    let c = FreeTextValuePromptCommand::new("CAL", "CAL  expression  (e.g. (2+3)*4):");
    app.command_line.push_info(&c.prompt());
    app.tabs[app.active_tab].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CAL"],
    start_cal
));

/// CAL <expression> — evaluate an expression on the
/// shared calculator engine (`calc`): arithmetic, points,
/// functions, unit suffixes, variables and `ans`. Free text, so
/// spaces inside the expression don't end the input.
/// QUICKCALC / QC show or hide the QuickCalc pallet.
fn start_quickcalc(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.toggle_quick_calc())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["QUICKCALC", "QC"],
    start_quickcalc
));

/// ASSISTANT shows or hides the Assistant pallet.
fn start_assistant(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.toggle_assistant())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ASSISTANT"],
    start_assistant
));

fn start_btestblock(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    Some(app.open_block_test(i))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BTESTBLOCK"],
    start_btestblock
));

fn start_bclosetestblock(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    Some(app.close_block_test(i))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BCLOSETESTBLOCK"],
    start_bclosetestblock
));

fn start_cal_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let expr = cmd
        .split_once(char::is_whitespace)
        .map(|x| x.1)
        .unwrap_or("")
        .trim();
    if expr.is_empty() {
        app.command_line.push_error(
            crate::t!("Usage: CAL <expression>   e.g. CAL (2+3)*4").as_ref(),
        );
    } else {
        app.palettes.cal_context.base_unit = crate::app::quick_calc::base_unit(&app.tabs[i]);
        app.palettes.cal_context.sysvars = Some(crate::app::quick_calc::sysvars(&app.tabs[i]));
        match crate::calc::evaluate(expr, &mut app.palettes.cal_context) {
            Ok(v) => {
                let v = v.display();
                app.command_line.push_output(crate::tf!("= {v}").as_ref())
            }
            Err(e) => app
                .command_line
                .push_error(crate::tf!("CAL: {e}").as_ref()),
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CAL ",
    start: start_cal_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "QUICKCALC ",
    start: start_cal_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "QC ",
    start: start_cal_args,
});

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 390,
    dispatch: |app, cmd, i| app.dispatch_inquiry(cmd, i),
});
