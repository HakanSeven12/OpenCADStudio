//! Values typed in the Properties panel.

use super::*;

impl OpenCADStudio {
    pub(in crate::app) fn on_prop_geom_commit(&mut self, field: &'static str) -> Task<Message> {
        if field == "transparency" {
            return self.commit_typed_transparency(field);
        }
        if let Some(task) = self.commit_own_editor(field) {
            return task;
        }
        let i = self.active_tab;
        self.tabs[i].properties.active_field = None;
        let handles = self.property_target_handles(i);
        let typed = crate::ui::properties::FieldKey::Geom(field);
        if handles.is_empty() && self.has_property_selection(i) && self.tabs[i].properties.edit_buf.remove(&typed).is_some() {
            self.say_why_the_selection_kept_its_properties(i);
            return Task::none();
        }
        if field == crate::app::commands::VIEWPORT_NAME_FIELD {
            if let Some(name) = self.tabs[i].properties.edit_buf.remove(&typed) {
                self.rename_viewports(i, &handles, &name);
            }
            return Task::none();
        }
        // A custom scale is for the viewports onto the model: the layout's own
        // sheet viewport keeps the scale it stores and its view.
        let handles = if field == "vscale" { self.viewports_to_scale(i, &handles) } else { handles };
        if crate::app::properties::field_moves_geometry(field)
            && self.any_entity_is_fixed(i, &handles)
        {
            self.tabs[i]
                .properties
                .edit_buf
                .remove(&crate::ui::properties::FieldKey::Geom(field));
            self.command_line
                .push_error(crate::app::properties::HELD_BY_FIXED);
            return Task::none();
        }
        if field.starts_with("assoc_array_") {
            self.on_assoc_array_field_commit(i, field, &handles);
            return Task::none();
        }
        if !handles.is_empty() {
            let driven_reference = Self::driven_reference(field);
            let retain_size = self.prefs.constraint_solve_mode
                && driven_reference.is_some_and(|marker| marker.is_some());
            let retained_originals =
                if retain_size { self.copies_of(i, &handles) } else { Vec::new() };
            let row = self.tabs[i]
                .properties
                .sections
                .iter()
                .flat_map(|section| section.props.iter())
                .find(|property| property.field == field);
            let evaluates_expression = row.is_some_and(|property| {
                matches!(
                    property.value,
                    PropValue::EditText(_) | PropValue::EditNumber(..)
                )
            });
            let number_kind = row.and_then(|property| match property.value {
                PropValue::EditNumber(_, kind) => Some(kind),
                _ => None,
            });
            if let Some(raw_val) = self.tabs[i]
                .properties
                .edit_buf
                .remove(&crate::ui::properties::FieldKey::Geom(field))
            {
                let Some((val, binding)) =
                    self.read_typed_property(i, &handles, field, &raw_val, evaluates_expression)
                else {
                    return Task::none();
                };
                // A number row keeps text that does not read with its kind and
                // shows why: nothing changes and no undo step is made.
                if let Some(kind) = number_kind.filter(|_| binding.is_none()) {
                    if !val.trim().is_empty()
                        && crate::entities::common::parse_prop(&val, kind).is_none()
                    {
                        return self.keep_refused_row(i, field, raw_val, kind);
                    }
                }
                if self.typed_property_settled(i, &handles, field, &val) {
                    return Task::none();
                }
                let (field, val) = match field {
                    "ul_width" | "ul_height" => {
                        let scale = handles.iter().find_map(|handle| {
                            match self.tabs[i].scene.session.document.get_entity(*handle) {
                                Some(document::EntityType::Underlay(underlay)) => {
                                    crate::entities::underlay::size_to_scale(
                                        underlay,
                                        &self.tabs[i].scene.session.document,
                                        field,
                                        &val,
                                    )
                                }
                                _ => None,
                            }
                        });
                        match scale {
                            Some(scale) => ("ul_scale", scale),
                            None => return Task::none(),
                        }
                    }
                    _ => (field, val),
                };
                if matches!(
                    field,
                    "current_fit_point" | "current_control_point" | "pm_current_vertex"
                ) {
                    return self.go_to_typed_vertex(i, &handles, field, &val);
                }
                self.push_undo_snapshot(i, "CHPROP");
                self.write_typed_property(i, &handles, field, &val, binding);
                if field.starts_with("tbl_") {
                    for &handle in &handles {
                        if let Some(document::EntityType::Table(table)) =
                            self.tabs[i].scene.session.document.get_entity_mut(handle)
                        {
                            table.block_record_handle = None;
                        }
                    }
                }
                let driven_refs = Self::driven_refs(&handles, driven_reference);
                self.invalidate_property_targets_with_originals(
                    i,
                    &handles,
                    &driven_refs,
                    retain_size,
                    &retained_originals,
                );
                self.tabs[i].dirty = true;
                self.refresh_properties();
            }
        } else {
            let _ = self.tabs[i]
                .properties
                .edit_buf
                .remove(&crate::ui::properties::FieldKey::Geom(field));
            self.refresh_properties();
        }
        Task::none()
    }

    /// Typed values and presets share validation, undo and the current-entity
    /// default when no object is selected.
    fn commit_typed_transparency(&mut self, field: &'static str) -> Task<Message> {
        let panel = &mut self.tabs[self.active_tab].properties;
        panel.active_field = None;
        if let Some(value) = panel
            .edit_buf
            .remove(&crate::ui::properties::FieldKey::Geom(field))
        {
            // Typed values and presets share validation, undo and the
            // current-entity default when no object is selected.
            let value = if value.trim() == crate::t!("ByLayer").as_ref() {
                "ByLayer".to_owned()
            } else if value.trim() == crate::t!("ByBlock").as_ref() {
                "ByBlock".to_owned()
            } else {
                value
            };
            return self.on_prop_geom_choice_changed(field, value);
        }
        Task::none()
    }

    /// Copies of the objects as they are before the value is written.
    fn copies_of(&self, i: usize, handles: &[Handle]) -> Vec<(Handle, document::EntityType)> {
        handles
            .iter()
            .filter_map(|handle| {
                self.tabs[i]
                    .scene
                    .session.document
                    .get_entity(*handle)
                    .cloned()
                    .map(|entity| (*handle, entity))
            })
            .collect()
    }

    /// The same part of each selected object, as constraints name it.
    fn driven_refs(
        handles: &[Handle],
        driven_reference: Option<Option<i32>>,
    ) -> Vec<crate::scene::parametric_constraints::ParametricRef> {
        driven_reference
            .into_iter()
            .flat_map(|marker| {
                handles.iter().copied().map(move |handle| match marker {
                    Some(marker) => {
                        crate::scene::parametric_constraints::ParametricRef::point(
                            handle, marker,
                        )
                    }
                    None => {
                        crate::scene::parametric_constraints::ParametricRef::whole(handle)
                    }
                })
            })
            .collect()
    }

    /// Which part of the object a row moves for its constraints: one of its
    /// points, or (`Some(None)`) the whole of it.
    fn driven_reference(field: &str) -> Option<Option<i32>> {
        match field {
            "start_x" | "start_y" | "start_z" => Some(Some(0)),
            "end_x" | "end_y" | "end_z" => Some(Some(1)),
            "center_x" | "center_y" | "center_z" => Some(Some(-3)),
            "radius" | "diameter" | "circumference" | "area" | "major_r" | "minor_r"
            | "ratio" => Some(None),
            _ => None,
        }
    }

    /// The viewports a typed scale is for; says so when there is none.
    fn viewports_to_scale(&mut self, i: usize, handles: &[Handle]) -> Vec<Handle> {
        let viewports = self.tabs[i].scene.without_sheet_viewports(handles);
        if viewports.is_empty() && !handles.is_empty() {
            self.command_line.push_error(
                crate::t!("Select a viewport or double-click into one to set its scale.")
                    .as_ref(),
            );
        }
        viewports
    }

    /// Write a typed value to the selected objects.
    fn write_typed_property(
        &mut self,
        i: usize,
        handles: &[Handle],
        field: &'static str,
        val: &str,
        binding: Option<(&str, f64)>,
    ) {
        if field == "tbl_style_handle" {
            let style_handle =
                self.tabs[i]
                    .scene
                    .session.document
                    .objects
                    .iter()
                    .find_map(|(handle, object)| match object {
                        document::objects::ObjectType::TableStyle(style)
                            if style.name.eq_ignore_ascii_case(val.trim()) =>
                        {
                            Some(*handle)
                        }
                        _ => None,
                    });
            if let Some(style_handle) = style_handle {
                for &handle in handles {
                    if let Some(document::EntityType::Table(table)) =
                        self.tabs[i].scene.session.document.get_entity_mut(handle)
                    {
                        table.table_style_handle = Some(style_handle);
                    }
                }
            }
        } else if let Some(axis) = match field {
            "xref_x_scale" => Some(0),
            "xref_y_scale" => Some(1),
            "xref_z_scale" => Some(2),
            _ => None,
        } {
            // An xref's Scale rows show the scale without the
            // unit conversion its INSERT carries; write it back
            // with that conversion.
            let value = crate::entities::common::parse_prop(
                val,
                crate::entities::common::PropKind::Factor,
            )
            .filter(|v| v.is_finite() && *v != 0.0);
            if let Some(value) = value {
                self.set_xref_scale(i, handles, axis, value);
            }
        } else if field == "block" {
            // Name row on a block reference: an existing name
            // re-points the selected inserts; a new one renames
            // the definition they share. Commit closes the list.
            self.tabs[i].properties.edit_choice_open = None;
            self.apply_block_name_commit(i, handles, val.trim());
        } else if field == "frozen_layers" {
            // Resolve layer names → handles, then apply to viewports.
            let layer_handles: Vec<document::Handle> = val
                .split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .filter_map(|name| {
                    self.tabs[i]
                        .scene
                        .session.document
                        .layers
                        .iter()
                        .find(|l| l.name.eq_ignore_ascii_case(name))
                        .map(|l| l.handle)
                })
                .collect();
            for &handle in handles {
                if let Some(document::EntityType::Viewport(vp)) =
                    self.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    vp.frozen_layers = layer_handles.clone();
                }
            }
        } else {
            // Per-vertex geometry edits (vertex_x/y, widths) target
            // the vertex the Current Vertex stepper is on. (polyline)
            crate::scene::view::dispatch::set_prop_current_vertex(
                self.tabs[i].properties.prop_vertex,
            );
            let plane = if self.tabs[i].editing_model_space() {
                self.tabs[i].ucs_xform().working_plane()
            } else {
                crate::command::WorkingPlane::default()
            };
            for &handle in handles {
                self.commit_property_on(i, handle, field, val, plane, binding);
            }
        }
        // A cloud's Arc Length is REVCLOUD's arc length from now on.
        if field == "revcloud_arc_length" {
            if let Some(length) = crate::entities::common::parse_prop(
                val,
                crate::entities::common::PropKind::Length,
            ) {
                if length.is_finite() && length > 0.0 {
                    crate::io::set_drawing_variable(
                        &mut self.tabs[i].scene.session.document,
                        crate::entities::revcloud::ARC_LENGTH_VARIABLE,
                        &format!("{length:.6}"),
                    );
                }
            }
        }
    }

    /// Write a typed value to one object, with the link to the drawing parameter
    /// it names.
    fn commit_property_on(
        &mut self,
        i: usize,
        handle: Handle,
        field: &'static str,
        val: &str,
        plane: crate::command::WorkingPlane,
        binding: Option<(&str, f64)>,
    ) {
        use crate::entities::property_link::{self, Target};
        // Skip objects on a locked layer.
        if self.tabs[i].scene.is_layer_locked(handle) {
            return;
        }
        let insert_before = matches!(field, "ins_x" | "ins_y" | "ins_z")
            .then(|| self.tabs[i].scene.session.document.get_entity(handle))
            .flatten()
            .and_then(|entity| match entity {
                document::EntityType::Insert(insert) => Some(insert.clone()),
                _ => None,
            });
        match field {
            "tol_text_height" => {
                self.commit_tolerance_height(i, handle, val);
            }
            _ if field.starts_with("dim_") => {
                self.commit_dimension_override(i, handle, field, val);
            }
            // Annotative multiline text: the distance is on the
            // model height of the shown representation.
            "line_space_distance"
                if self.tabs[i]
                    .scene
                    .annotative_text_height_factor(handle)
                    .is_some() =>
            {
                self.commit_line_distance(i, handle, field, val, plane);
            }
            // An annotative hatch's scale rows are on paper.
            "pattern_scale" | "spacing" | "iso_pen_width"
                if self.tabs[i]
                    .scene
                    .annotative_hatch_model_per_paper(handle)
                    .is_some() =>
            {
                self.commit_paper_pattern(i, handle, field, val, plane);
            }
            // Annotative text: the row holds the paper height
            // (and, for multiline text, the paper width and
            // height of its box).
            "height" | "att_h" | "rect_w" | "rect_h"
                if self.tabs[i]
                    .scene
                    .annotative_text_height_factor(handle)
                    .is_some() =>
            {
                self.commit_paper_text_size(i, handle, field, val, plane);
            }
            "hyperlink" => {
                // The address of the PE_URL record; its
                // text and named location stay.
                crate::scene::hyperlink::set_url(
                    &mut self.tabs[i].scene.session.document,
                    handle,
                    val,
                );
            }
            "arrow_size" | "text_offset" | "dim_scale_overall" => {
                self.commit_leader_override(i, handle, field, val);
            }
            "linetype_scale" | "transparency" | "thickness" => {
                // Thickness (DXF 39 extrusion) is a General-
                // group common prop, not a geometry-group one:
                // route it to apply_common_prop (which handles
                // it via set_entity_thickness). apply_geom_prop
                // ignores it, so the edit would otherwise be a
                // silent no-op and revert to the old value.
                if let Some(entity) =
                    self.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    crate::scene::view::dispatch::apply_common_prop(
                        entity, field, val,
                    );
                }
            }
            _ => {
                self.commit_shape_property(i, handle, field, val, plane);
            }
        }
        let doc = &mut self.tabs[i].scene.session.document;
        crate::entities::multileader_text::settle_after(doc, handle, field);
        if let Some(target) = doc
            .get_entity(handle)
            .and_then(|e| Target::for_field(e, field))
        {
            if target.accepts_literal(val) {
                if binding.is_some() && doc.header.fingerprint_guid.is_empty() {
                    doc.header.fingerprint_guid = format!(
                        "{{{}}}",
                        crate::app::control::new_guid_v4().to_uppercase()
                    );
                }
                property_link::set(doc, handle, target, binding);
            }
        }
        if let Some(before) = insert_before {
            self.tabs[i]
                .scene
                .carry_insert_attribute_contexts_after_position_edit(
                    handle, &before,
                );
        }
    }

    /// A row of a solid's primitive or position, else of the geometry.
    fn commit_shape_property(
        &mut self,
        i: usize,
        handle: Handle,
        field: &'static str,
        val: &str,
        plane: crate::command::WorkingPlane,
    ) {
        if crate::scene::model::solid_history::is_primitive_property(field)
        {
            if !self.tabs[i]
                .scene
                .apply_solid_history_property(handle, field, val)
            {
                if let Some(code) = self.tabs[i]
                    .scene
                    .solid_history_property_refusal(handle, field, val)
                {
                    self.command_line.push_output(
                        crate::t!("Modeling Operation Error:").as_ref(),
                    );
                    self.command_line.push_output(
                        crate::tf!(
                            "Error Code Number is {code}",
                            code = code
                        )
                        .as_ref(),
                    );
                }
            }
        } else if self.tabs[i]
            .scene
            .apply_solid_position_property(handle, field, val, plane)
            .is_none()
        {
            let mline_style =
                self.tabs[i].scene.session.document.get_entity(handle).and_then(
                    |entity| match entity {
                        document::EntityType::MLine(mline) => {
                            crate::entities::mline::resolved_mline_style(
                                mline,
                                &self.tabs[i].scene.session.document,
                            )
                            .cloned()
                        }
                        _ => None,
                    },
                );
            if matches!(field, "text_x" | "text_y") {
                crate::entities::dimension::materialize_large_radial_text_position(
                            &mut self.tabs[i].scene.session.document,
                            handle,
                            val,
                        );
            }
            if let Some(entity) =
                self.tabs[i].scene.session.document.get_entity_mut(handle)
            {
                crate::scene::view::dispatch::apply_geom_prop_in_working_plane(
                            entity,
                            field,
                            val,
                            plane,
                        );
                if field == "ml_scale" {
                    if let (
                        document::EntityType::MLine(mline),
                        Some(style),
                    ) = (entity, mline_style.as_ref())
                    {
                        crate::modules::draw::draw::mline::sync_mline_element_parameters(
                                    mline, style,
                                );
                    }
                }
            }
            if matches!(field, "srf_u_isolines" | "srf_v_isolines") {
                self.tabs[i].scene.reseed_derived_caches(handle);
            }
        }
    }

    /// A number of a leader's style; blank goes back to the style.
    fn commit_leader_override(
        &mut self,
        i: usize,
        handle: Handle,
        field: &'static str,
        val: &str,
    ) {
        // Real-valued leader dim-var overrides
        // (ACAD_DSTYLE). A blank value clears the
        // override → reverts to the style; an
        // unparseable entry is ignored so a typo
        // can't silently wipe a stored override.
        use crate::entities::dim_override as dov;
        let code = match field {
            "arrow_size" => dov::DIMASZ,
            "text_offset" => dov::DIMGAP,
            _ => dov::DIMSCALE,
        };
        let trimmed = val.trim();
        if trimmed.is_empty() {
            dov::set(&mut self.tabs[i].scene.session.document, handle, code, None);
        } else if let Some(n) = crate::entities::common::parse_prop(
            trimmed,
            if code == dov::DIMSCALE {
                crate::entities::common::PropKind::Factor
            } else {
                crate::entities::common::PropKind::Length
            },
        ) {
            dov::set(
                &mut self.tabs[i].scene.session.document,
                handle,
                code,
                Some(document::xdata::XDataValue::Real(n)),
            );
        }
    }

    /// The size rows of annotative text are on paper.
    fn commit_paper_text_size(
        &mut self,
        i: usize,
        handle: Handle,
        field: &'static str,
        val: &str,
        plane: crate::command::WorkingPlane,
    ) {
        let mut factor = self.tabs[i]
            .scene
            .annotative_text_height_factor(handle)
            .unwrap_or(1.0);
        // The box rows are the shown representation's:
        // its model size is the paper size times that
        // scale's model-per-paper.
        if matches!(field, "rect_w" | "rect_h") {
            let shown =
                self.tabs[i].scene.drawn_annotation_scale_handle(handle);
            factor *= crate::scene::annotative::text_context_ratio(
                &self.tabs[i].scene.session.document,
                handle,
                shown,
            )
            .unwrap_or(1.0);
        }
        if let (Ok(paper), Some(entity)) = (
            crate::entities::common::parse_prop(
                val,
                crate::entities::common::PropKind::Length,
            )
            .ok_or(()),
            self.tabs[i].scene.session.document.get_entity_mut(handle),
        ) {
            crate::scene::view::dispatch::apply_geom_prop_in_working_plane(
                entity,
                field,
                &(paper * factor).to_string(),
                plane,
            );
        }
        // The shown representation keeps the new box.
        if matches!(field, "rect_w" | "rect_h") {
            self.tabs[i].scene.sync_displayed_annotation_context(handle);
        }
    }

    /// The scale rows of an annotative hatch are on paper.
    fn commit_paper_pattern(
        &mut self,
        i: usize,
        handle: Handle,
        field: &'static str,
        val: &str,
        plane: crate::command::WorkingPlane,
    ) {
        let per_paper = self.tabs[i]
            .scene
            .annotative_hatch_model_per_paper(handle)
            .unwrap_or(1.0);
        if let (Ok(paper), Some(entity)) = (
            crate::entities::common::parse_prop(
                if field == "iso_pen_width" {
                    val.trim().trim_end_matches("mm").trim()
                } else {
                    val
                },
                if field == "spacing" {
                    crate::entities::common::PropKind::Length
                } else {
                    crate::entities::common::PropKind::Factor
                },
            )
            .ok_or(()),
            self.tabs[i].scene.session.document.get_entity_mut(handle),
        ) {
            crate::scene::view::dispatch::apply_geom_prop_in_working_plane(
                entity,
                field,
                &(paper * per_paper).to_string(),
                plane,
            );
        }
        self.tabs[i].scene.sync_displayed_annotation_context(handle);
    }

    /// Line distance of annotative multiline text, on the shown model height.
    fn commit_line_distance(
        &mut self,
        i: usize,
        handle: Handle,
        field: &'static str,
        val: &str,
        plane: crate::command::WorkingPlane,
    ) {
        let shown =
            self.tabs[i].scene.drawn_annotation_scale_handle(handle);
        let ratio = crate::scene::annotative::text_context_ratio(
            &self.tabs[i].scene.session.document,
            handle,
            shown,
        )
        .unwrap_or(1.0)
        .max(1.0e-12);
        if let (Ok(model), Some(entity)) = (
            crate::entities::common::parse_prop(
                val,
                crate::entities::common::PropKind::Length,
            )
            .ok_or(()),
            self.tabs[i].scene.session.document.get_entity_mut(handle),
        ) {
            crate::scene::view::dispatch::apply_geom_prop_in_working_plane(
                entity,
                field,
                &(model / ratio).to_string(),
                plane,
            );
        }
    }

    /// An override of the dimension style on one dimension.
    fn commit_dimension_override(
        &mut self,
        i: usize,
        handle: Handle,
        field: &'static str,
        val: &str,
    ) {
        if matches!(
            self.tabs[i].scene.session.document.get_entity(handle),
            Some(document::EntityType::Dimension(_))
        ) {
            let applied = crate::entities::dim_override::set_property(
                &mut self.tabs[i].scene.session.document,
                handle,
                field,
                val,
            );
            if applied && field == "dim_text_inside" {
                if let Some(document::entities::Dimension::LargeRadial(
                    dimension,
                )) = self.tabs[i]
                    .scene
                    .session.document
                    .get_entity_mut(handle)
                    .and_then(crate::entities::dimension::as_dimension_mut)
                {
                    dimension.base.text_user_positioned = false;
                }
            }
        }
    }

    /// Text height of a tolerance; blank goes back to the style.
    fn commit_tolerance_height(
        &mut self,
        i: usize,
        handle: Handle,
        val: &str,
    ) {
        use crate::entities::dim_override as dov;
        let trimmed = val.trim();
        if trimmed.is_empty() {
            dov::set(
                &mut self.tabs[i].scene.session.document,
                handle,
                dov::DIMTXT,
                None,
            );
        } else if let Some(height) = crate::entities::common::parse_prop(
            trimmed,
            crate::entities::common::PropKind::Length,
        ) {
            if height > 0.0 {
                dov::set(
                    &mut self.tabs[i].scene.session.document,
                    handle,
                    dov::DIMTXT,
                    Some(document::xdata::XDataValue::Real(height)),
                );
            }
        }
    }

    /// An xref's Scale rows show the scale without the unit conversion its INSERT
    /// carries; write it back with that conversion.
    fn set_xref_scale(&mut self, i: usize, handles: &[Handle], axis: i32, value: f64) {
        let host = self.tabs[i].scene.session.document.header.insertion_units;
        for &handle in handles {
            let factor = match self.tabs[i].scene.session.document.get_entity(handle) {
                Some(document::EntityType::Insert(ins)) => self.tabs[i]
                    .scene
                    .session.document
                    .block_records
                    .get(&ins.block_name)
                    .and_then(|br| {
                        crate::app::properties::insert_unit_scale(host, br.units)
                    })
                    .unwrap_or(1.0),
                _ => continue,
            };
            if let Some(document::EntityType::Insert(ins)) =
                self.tabs[i].scene.session.document.get_entity_mut(handle)
            {
                match axis {
                    0 => ins.set_x_scale(value * factor),
                    1 => ins.set_y_scale(value * factor),
                    _ => ins.set_z_scale(value * factor),
                }
            }
        }
    }

    /// Go to the vertex or point whose number was typed.
    fn go_to_typed_vertex(
        &mut self,
        i: usize,
        handles: &[Handle],
        field: &'static str,
        val: &str,
    ) -> Task<Message> {
        let count = handles
            .iter()
            .filter_map(|handle| {
                let entity = self.tabs[i].scene.session.document.get_entity(*handle)?;
                match (field, entity) {
                    ("current_fit_point", document::EntityType::Spline(spline)) => {
                        Some(spline.fit_points.len())
                    }
                    ("current_control_point", document::EntityType::Spline(spline)) => {
                        Some(crate::entities::spline::control_vertex_count(spline))
                    }
                    ("pm_current_vertex", document::EntityType::PolygonMesh(mesh)) => {
                        Some(mesh.vertices.len())
                    }
                    _ => None,
                }
            })
            .min()
            .unwrap_or(0);
        if let Ok(requested) = crate::entities::entry::parse_entry(
            val,
            crate::entities::entry::EntryKind::Count,
        )
        .map(|n| n.max(0.0) as usize)
        {
            if count > 0 {
                let next = requested.clamp(1, count) - 1;
                self.tabs[i].properties.prop_vertex = next;
                self.tabs[i].properties.prop_vertex_indicator_active = true;
            }
        }
        self.refresh_properties();
        Task::none()
    }

    /// Refuse a value the row's object cannot take, and say why. The size rows of
    /// an OLE frame are written here, as they resize the frame.
    fn typed_property_settled(
        &mut self,
        i: usize,
        handles: &[Handle],
        field: &'static str,
        val: &str,
    ) -> bool {
        // Underlay rows: reject what the reference rejects, and
        // write a Width / Height as the scale that produces it.
        if field.starts_with("ext_pcx_") {
            if let Err(message) =
                crate::entities::extended::validate_point_cloud_property(field, val)
            {
                self.command_line.push_error(message);
                return true;
            }
        }
        if field.starts_with("ole_") {
            if let Err(message) = crate::entities::ole2frame::validate_property(field, val)
            {
                self.command_line.push_error(message);
                return true;
            }
            if matches!(
                field,
                "ole_width" | "ole_height" | "ole_scale_width" | "ole_scale_height"
            ) {
                self.resize_ole_frames(i, handles, field, val);
                return true;
            }
        }
        if field.starts_with("att_") {
            if let Err(message) =
                crate::entities::attribute::validate_definition_property(field, val)
            {
                self.command_line.push_error(message);
                return true;
            }
        }
        if field.starts_with("ul_")
            || matches!(field, "ri_bright" | "ri_contrast" | "ri_fade")
        {
            if let Err(message) = crate::entities::underlay::validate_property(field, val)
            {
                self.command_line.push_error(message);
                return true;
            }
        }
        false
    }

    /// What a typed row stands for: its text, or the value of the drawing
    /// parameter it names, with the link to keep. `None` when it was refused.
    fn read_typed_property<'a>(
        &mut self,
        i: usize,
        handles: &[Handle],
        field: &'static str,
        raw_val: &'a str,
        evaluates_expression: bool,
    ) -> Option<(String, Option<(&'a str, f64)>)> {
        use crate::entities::property_link::Target;
        let doc = &self.tabs[i].scene.session.document;
        let target = handles
            .iter()
            .find_map(|h| Target::for_field(doc.get_entity(*h)?, field));
        // The row's reader evaluates the text with the row's kind
        // (unit names, arithmetic, QuickCalc names); nothing
        // evaluates it before.
        let mut val = raw_val.to_string();
        let name = raw_val.trim();
        let mut binding = None;
        if let Some(target) = target {
            let scene = &self.tabs[i].scene;
            // A drawing parameter's name wins over a QuickCalc name such as `pi`.
            if scene.named_parameters().contains(name) {
                let doc = &scene.session.document;
                let linkable = handles.iter().all(|handle| {
                    doc.get_entity(*handle).is_some_and(|entity| {
                        Target::for_field(entity, field) == Some(target)
                            && (target != Target::MTextHeight
                                || !crate::entities::annotative::is_annotative(
                                    doc, entity,
                                ))
                    })
                });
                if !evaluates_expression || !linkable {
                    self.command_line.push_error("Select only objects with an editable, supported property to link a parameter.");
                    return None;
                }
                match scene.named_parameters().resolve(name) {
                    Ok(value) if target.accepts(value) => {
                        val = value.to_string();
                        binding = Some((name, value));
                    }
                    _ => {
                        self.command_line.push_error(&format!(
                            "Parameter {name} has no valid size for this property."
                        ));
                        return None;
                    }
                }
            } else if evaluates_expression && !target.accepts_literal(&val) {
                self.command_line.push_error(
                    "Enter a valid size or an existing drawing parameter name.",
                );
                return None;
            }
        }
        Some((val, binding))
    }

    /// Rows whose text goes to an editor of their own: civil objects, block
    /// authoring and dynamic dimensions.
    fn commit_own_editor(&mut self, field: &'static str) -> Option<Task<Message>> {
        if field == crate::entities::civil::SURFACE_MINOR_INTERVAL || field == crate::entities::civil::SURFACE_MAJOR_INTERVAL {
            return Some(self.commit_surface_interval(field));
        }
        if crate::entities::arch::is_size(field) {
            return Some(self.commit_arch_size(field));
        }
        if field == crate::entities::civil::COGO_POINT_NAME {
            return Some(self.commit_cogo_point_name());
        }
        if field == crate::entities::civil::NETWORK_PART_NAME {
            return Some(self.commit_network_part_name());
        }
        if [crate::entities::civil::STRUCTURE_EASTING, crate::entities::civil::STRUCTURE_NORTHING, crate::entities::civil::STRUCTURE_ELEVATION].contains(&field) {
            return Some(self.commit_structure_position(field));
        }
        if field == crate::entities::civil::PIPE_SLOPE {
            return Some(self.commit_pipe_slope());
        }
        if field == crate::entities::civil::PARCEL_NUMBER_FIELD {
            return Some(self.commit_parcel_number());
        }
        if field == crate::entities::civil::PARCEL_ADDRESS || field == crate::entities::civil::PARCEL_TAX_ID {
            return Some(self.commit_parcel_info(field));
        }
        if field == crate::entities::civil::PARCEL_NAME_FIELD || field == crate::entities::civil::PARCEL_DESCRIPTION {
            let typed = self.tabs[self.active_tab].properties.edit_buf.remove(&crate::ui::properties::FieldKey::Geom(field));
            self.tabs[self.active_tab].properties.active_field = None;
            return Some(match typed {
                Some(v) => self.write_parcel_property(field, v),
                None => Task::none(),
            });
        }
        if field == "authoring_grip_count" {
            return Some(self.commit_block_grip_count());
        }
        if field.starts_with("authoring_display_grip_") {
            return Some(self.commit_native_grip_location(field));
        }
        if field.starts_with("authoring_action_") {
            return Some(self.commit_authoring_action_option(field));
        }
        if field == "authoring_name" {
            return Some(self.commit_authoring_name());
        }
        if crate::scene::block_authoring::metadata::Field::from_key(field).is_some() {
            return Some(self.commit_authoring_metadata(field));
        }
        if field.starts_with("authoring_set_") {
            return Some(self.commit_authoring_value_set(field));
        }
        if field.starts_with("bedit_") {
            return Some(self.commit_block_property(field));
        }
        use crate::ui::window::named_parameters::ParamField;
        // A dynamic dimension's Name/Expression rows edit its parameter.
        let dynamic_field = match field {
            "dyn_constraint_name" => Some(ParamField::Name),
            "dyn_constraint_expression" => Some(ParamField::Formula),
            _ => None,
        };
        if let Some(param_field) = dynamic_field {
            return Some(self.on_dynamic_dimension_field_commit(field, param_field));
        }
        if field == "dyn_constraint_description" {
            return Some(self.on_dynamic_dimension_description_commit(field));
        }
        None
    }
}
