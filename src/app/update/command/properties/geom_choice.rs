//! Values picked from a list in the Properties panel: for the selected objects, or for new ones and the view when nothing is selected.

use super::*;

impl OpenCADStudio {
    pub(in crate::app) fn on_prop_geom_choice_changed(
        &mut self,
        field: &'static str,
        value: String,
    ) -> Task<Message> {
        if let Some(task) = self.write_civil_choice(field, &value) {
            return task;
        }
        if !crate::entities::civil::surface_style_parts(field).is_empty() {
            return self.write_surface_style_part(field, value == "Yes" || value == crate::t!("Yes"));
        }
        let value = if field == "transparency" {
            let Some(transparency) =
                crate::scene::creation_style::parse_current_transparency(&value)
            else {
                self.command_line
                    .push_error(&crate::tr!("properties", "invalid-transparency"));
                return Task::none();
            };
            let panel = &mut self.tabs[self.active_tab].properties;
            panel
                .edit_buf
                .remove(&crate::ui::properties::FieldKey::Geom(field));
            panel.edit_choice_open = None;
            crate::scene::creation_style::current_transparency_label(transparency)
        } else {
            value
        };
        if field == "authoring_alignment_type" {
            return self.set_authoring_alignment_type(&value);
        }
        if field == "authoring_base_location" {
            return self.set_authoring_base_location(&value);
        }
        if field.starts_with("bedit_") {
            return self.set_block_property(field, &value);
        }
        if matches!(field, "dyn_constraint_form" | "dyn_constraint_reference") {
            return self.on_dynamic_dimension_choice(field, &value);
        }
        let i = self.active_tab;
        // Match orientation to layout: an annotative text's AcadAnnoPO flag.
        if field == "anno_po" {
            return self.choose_annotation_orientation(i, &value);
        }
        if field == "ole_lock_aspect" {
            self.set_ole_lock_aspect(i, &value);
            self.tabs[i].properties.edit_choice_open = None;
            return Task::none();
        }
        if field == "ext_pcx_locked" {
            let handles = self.point_cloud_lock_targets(i);
            self.apply_property_op(i, "CHPROP", &handles, |app, handle| {
                if let Some(document::EntityType::Extended(extended)) =
                    app.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    crate::entities::traits::PropertyEditable::apply_geom_prop(
                        extended, field, &value,
                    );
                }
            });
            self.tabs[i].properties.edit_choice_open = None;
            return Task::none();
        }
        let handles = self.property_target_handles(i);
        if crate::app::properties::field_moves_geometry(field)
            && self.any_entity_is_fixed(i, &handles)
        {
            self.command_line
                .push_error(crate::app::properties::HELD_BY_FIXED);
            self.tabs[i].properties.edit_choice_open = None;
            return Task::none();
        }
        // The Annotative Yes/No list drives the per-object annotative toggle
        // (MTEXT's own flag, the annotation context for the rest).
        if field == "annotative" {
            return self.choose_annotative(i, &handles, &value);
        }

        if !handles.is_empty() {
            return self.choose_object_property(i, handles, field, &value);
        } else {
            match field {
                "transparency" => {
                    self.set_drawing_transparency(i, &value);
                }
                "material" => {
                    self.set_drawing_material(i, &value);
                }
                "plot_style" => {
                    if self.tabs[i].scene.session.document.header.plotstyle_mode {
                        self.refresh_properties();
                        return Task::none();
                    }
                    match value.as_str() {
                        "ByBlock" => self.tabs[i].scene.session.document.header.current_plotstyle_type = 1,
                        "Normal" => self.tabs[i].scene.session.document.header.current_plotstyle_type = 2,
                        _ => self.tabs[i].scene.session.document.header.current_plotstyle_type = 0,
                    }
                    self.tabs[i].dirty = true;
                    self.refresh_properties();
                }
                "view_plot_style_table" => {
                    self.set_layout_style_table(i, &value);
                }
                "view_annotation_scale" => {
                    self.set_view_annotation_scale(i, &value);
                }
                "view_ucs_icon_on" => {
                    self.set_ucs_icon_shown(i, &value);
                }
                "view_ucs_icon_at_origin" => {
                    self.set_ucs_icon_at_origin(i, &value);
                }
                "view_ucs_per_viewport" => {
                    self.set_ucs_per_viewport(i, &value);
                }
                "view_visual_style" => {
                    use document::entities::ViewportRenderMode as Mode;
                    let mode = match value.as_str() {
                        "2D Wireframe" | "Wireframe 2D" => Some(Mode::Wireframe2D),
                        "3D Wireframe" | "Wireframe 3D" => Some(Mode::Wireframe3D),
                        "Hidden Line" => Some(Mode::HiddenLine),
                        "Flat Shaded" => Some(Mode::FlatShaded),
                        "Gouraud Shaded" => Some(Mode::GouraudShaded),
                        "Flat Shaded + Edges" => Some(Mode::FlatShadedWithEdges),
                        "Gouraud Shaded + Edges" => Some(Mode::GouraudShadedWithEdges),
                        _ => None,
                    };
                    if let Some(mode) = mode {
                        let task = self.on_set_render_mode(mode);
                        self.refresh_properties();
                        return task;
                    }
                    self.refresh_properties();
                }
                _ => {}
            }
        }
        Task::none()
    }

    /// The rows of civil objects each have a writer of their own.
    fn write_civil_choice(&mut self, field: &'static str, value: &str) -> Option<Task<Message>> {
        if matches!(field, crate::entities::civil::PARCEL_STYLE | crate::entities::civil::PARCEL_AREA_LABEL_STYLE | crate::entities::civil::PARCEL_PINNED | crate::entities::civil::PARCEL_SHOW_TOOLTIPS) {
            return Some(self.write_parcel_property(field, value.to_string()));
        }
        if field == crate::entities::arch::STYLE {
            return Some(self.write_arch_style(value));
        }
        if field == crate::entities::civil::SURFACE_STYLE {
            return Some(self.write_surface_style(value.to_string()));
        }
        if matches!(field, crate::entities::civil::ALIGNMENT_STYLE | crate::entities::civil::PROFILE_STYLE) {
            return Some(self.write_civil_style(field, value));
        }
        if field == crate::entities::civil::PIPE_PART_SIZE {
            return Some(self.write_pipe_part_size(value.to_string()));
        }
        if crate::entities::civil::STRUCTURE_SIZE_FIELDS.iter().any(|f| f.1 == field) {
            return Some(self.write_structure_part_size(field, value.to_string()));
        }
        None
    }

    /// Whether the active viewport keeps a UCS of its own.
    fn set_ucs_per_viewport(&mut self, i: usize, value: &str) {
        let next = value.eq_ignore_ascii_case("Yes");
        let active_viewport = self.tabs[i].scene.session.active_viewport;
        let current = active_viewport
            .and_then(|handle| self.tabs[i].scene.session.document.get_entity(handle))
            .and_then(|entity| match entity {
                document::EntityType::Viewport(viewport) => {
                    Some(viewport.ucs_per_viewport)
                }
                _ => None,
            })
            .or_else(|| {
                self.tabs[i]
                    .scene
                    .session.document
                    .vports
                    .iter()
                    .find(|viewport| {
                        viewport
                            .name
                            .trim_start_matches('*')
                            .eq_ignore_ascii_case("active")
                    })
                    .map(|viewport| viewport.ucs_per_viewport)
            })
            .unwrap_or(true);
        if current != next {
            self.push_undo_snapshot(i, "UCSVP");
            if let Some(handle) = active_viewport {
                if let Some(document::EntityType::Viewport(viewport)) =
                    self.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    viewport.ucs_per_viewport = next;
                }
            } else if let Some(viewport) = self.tabs[i]
                .scene
                .session.document
                .vports
                .iter_mut()
                .find(|viewport| {
                    viewport
                        .name
                        .trim_start_matches('*')
                        .eq_ignore_ascii_case("active")
                })
            {
                viewport.ucs_per_viewport = next;
            }
            self.tabs[i].dirty = true;
        }
        self.refresh_properties();
    }

    /// Whether the UCS icon stands at the origin of the active viewport.
    fn set_ucs_icon_at_origin(&mut self, i: usize, value: &str) {
        let next = value.eq_ignore_ascii_case("Yes");
        let active_viewport = self.tabs[i].scene.session.active_viewport;
        let current = active_viewport
            .and_then(|handle| self.tabs[i].scene.session.document.get_entity(handle))
            .and_then(|entity| match entity {
                document::EntityType::Viewport(viewport) => {
                    Some(viewport.status.ucs_icon_at_origin)
                }
                _ => None,
            })
            .or_else(|| {
                self.tabs[i]
                    .scene
                    .session.document
                    .vports
                    .iter()
                    .find(|viewport| {
                        viewport
                            .name
                            .trim_start_matches('*')
                            .eq_ignore_ascii_case("active")
                    })
                    .map(|viewport| viewport.ucsicon_origin)
            })
            .unwrap_or(self.prefs.ucs_icon_at_origin);
        if current != next {
            self.push_undo_snapshot(i, "UCSICON");
            if let Some(handle) = active_viewport {
                if let Some(document::EntityType::Viewport(viewport)) =
                    self.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    viewport.status.ucs_icon_at_origin = next;
                }
            } else if let Some(viewport) = self.tabs[i]
                .scene
                .session.document
                .vports
                .iter_mut()
                .find(|viewport| {
                    viewport
                        .name
                        .trim_start_matches('*')
                        .eq_ignore_ascii_case("active")
                })
            {
                viewport.ucsicon_origin = next;
            }
            self.prefs.ucs_icon_at_origin = next;
            self.persist_settings_if_changed();
            self.tabs[i].dirty = true;
        }
        self.refresh_properties();
    }

    /// Whether the active viewport shows the UCS icon.
    fn set_ucs_icon_shown(&mut self, i: usize, value: &str) {
        let next = value.eq_ignore_ascii_case("Yes");
        let active_viewport = self.tabs[i].scene.session.active_viewport;
        let current = active_viewport
            .and_then(|handle| self.tabs[i].scene.session.document.get_entity(handle))
            .and_then(|entity| match entity {
                document::EntityType::Viewport(viewport) => {
                    Some(viewport.ucs_icon_visible)
                }
                _ => None,
            })
            .or_else(|| {
                self.tabs[i]
                    .scene
                    .session.document
                    .vports
                    .iter()
                    .find(|viewport| {
                        viewport
                            .name
                            .trim_start_matches('*')
                            .eq_ignore_ascii_case("active")
                    })
                    .map(|viewport| viewport.ucsicon_lower)
            })
            .unwrap_or(self.prefs.show_ucs_icon);
        if current != next {
            self.push_undo_snapshot(i, "UCSICON");
            if let Some(handle) = active_viewport {
                if let Some(document::EntityType::Viewport(viewport)) =
                    self.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    viewport.ucs_icon_visible = next;
                }
            } else if let Some(viewport) = self.tabs[i]
                .scene
                .session.document
                .vports
                .iter_mut()
                .find(|viewport| {
                    viewport
                        .name
                        .trim_start_matches('*')
                        .eq_ignore_ascii_case("active")
                })
            {
                viewport.ucsicon_lower = next;
            }
            self.prefs.show_ucs_icon = next;
            self.persist_settings_if_changed();
            self.tabs[i].dirty = true;
        }
        self.refresh_properties();
    }

    /// Annotation scale of the view.
    fn set_view_annotation_scale(&mut self, i: usize, value: &str) {
        let current = self.tabs[i]
            .scene
            .session.document
            .header
            .current_annotation_scale
            .clone();
        if !current.eq_ignore_ascii_case(value) {
            self.push_undo_snapshot(i, "CANNOSCALE");
            if self.tabs[i]
                .scene
                .set_annotation_scale_named(value)
                .is_some()
            {
                self.tabs[i].dirty = true;
            } else {
                self.discard_last_undo_entry(i);
            }
        }
        self.refresh_properties();
    }

    /// Plot style table of the current layout.
    fn set_layout_style_table(&mut self, i: usize, value: &str) {
        let next = if value.eq_ignore_ascii_case("None") {
            String::new()
        } else {
            value.to_string()
        };
        let layout_name = self.tabs[i].scene.session.current_layout.clone();
        let current = self.tabs[i]
            .scene
            .session.document
            .objects
            .values()
            .find_map(|object| {
                let document::objects::ObjectType::Layout(layout) = object else {
                    return None;
                };
                layout
                    .name
                    .eq_ignore_ascii_case(&layout_name)
                    .then(|| layout.plot_style_sheet.clone())
            })
            .unwrap_or_else(|| self.tabs[i].scene.session.document.header.stylesheet.clone());
        if current != next {
            self.push_undo_snapshot(i, "PLOTSTYLE");
            for object in self.tabs[i].scene.session.document.objects.values_mut() {
                if let document::objects::ObjectType::Layout(layout) = object {
                    if layout.name.eq_ignore_ascii_case(&layout_name) {
                        layout.plot_style_sheet = next.clone();
                        layout.plot_flags.plot_plot_styles = !next.is_empty();
                        layout.plot_flags.show_plot_styles = !next.is_empty();
                        layout.raw_plot_settings_codes = None;
                    }
                }
            }
            self.tabs[i].scene.session.document.header.stylesheet = next;
            self.tabs[i].dirty = true;
        }
        self.refresh_properties();
    }

    /// Material of new objects.
    fn set_drawing_material(&mut self, i: usize, value: &str) {
        let document = &self.tabs[i].scene.session.document;
        if crate::scene::creation_style::current_material_label(document) != value {
            self.push_undo_snapshot(i, "CMATERIAL");
            let document = &mut self.tabs[i].scene.session.document;
            if crate::scene::creation_style::set_current_material(document, value) {
                self.tabs[i].dirty = true;
            } else {
                self.discard_last_undo_entry(i);
            }
        }
        self.tabs[i].properties.edit_choice_open = None;
        self.refresh_properties();
    }

    /// Transparency of new objects.
    fn set_drawing_transparency(&mut self, i: usize, value: &str) {
        let Some(transparency) =
            crate::scene::creation_style::parse_current_transparency(value)
        else {
            self.command_line
                .push_error(&crate::tr!("properties", "invalid-transparency"));
            self.refresh_properties();
            return;
        };
        if self.tabs[i].scene.session.document.current_entity_transparency() != transparency {
            self.push_undo_snapshot(i, "CETRANSPARENCY");
            if self.tabs[i]
                .scene
                .session.document
                .set_current_entity_transparency(transparency)
            {
                self.tabs[i].dirty = true;
            } else {
                self.discard_last_undo_entry(i);
                self.command_line.push_error(
                    "CETRANSPARENCY: drawing variable dictionary is invalid.",
                );
            }
        }
        self.refresh_properties();
    }

    /// Give a picked value to the selected objects.
    fn choose_object_property(
        &mut self,
        i: usize,
        handles: Vec<Handle>,
        field: &'static str,
        value: &str,
    ) -> Task<Message> {
        if matches!(
            field,
            "spline_method"
                | "knot_param"
                | "cv_frame"
                | "fill_type"
                | "gradient_type"
                | "style"
                | "pattern_type_label"
        ) {
            let unchanged = self.choice_unchanged(i, &handles, field, value);
            if unchanged {
                return Task::none();
            }
        }
        // CTB mode has no named plot styles, so the `plot_style` arm
        // below is a no-op early return. Guard here — before the shared
        // snapshot — so the no-op path pushes no undo entry. (No other
        // arm returns early after the snapshot, so nothing else depends
        // on it existing at this point.)
        if field == "plot_style" && self.tabs[i].scene.session.document.header.plotstyle_mode {
            self.refresh_properties();
            return Task::none();
        }
        if field == "transparency" {
            return self.choose_transparency(i, &handles, value);
        }
        if field == "material" {
            return self.choose_material(i, handles, value);
        }
        if field == "tol_text_style" {
            return self.choose_tolerance_text_style(i, &handles, value);
        }
        if field.starts_with("dim_") {
            return self.choose_dimension_override(i, &handles, field, value);
        }
        if field == "vscale_std" {
            return self.choose_viewport_scale(i, &handles, value);
        }
        if field == crate::app::commands::VIEW_TEMPLATE_FIELD {
            self.pick_view_template(i, &handles, value);
            self.tabs[i].properties.edit_choice_open = None;
            return Task::none();
        }
        if field == "vp_ucs_name" {
            return self.choose_viewport_ucs(i, &handles, value);
        }
        if field == "vp_named_view" {
            return self.choose_viewport_view(i, &handles, value);
        }
        if let Some(task) = self.choose_solid_history(i, &handles, field, value) {
            return task;
        }
        if crate::scene::model::solid_history::is_surface_property_choice(field) {
            return self.choose_surface_property(i, &handles, field, value);
        }
        if field == "tol_dim_style" {
            return self.choose_tolerance_dim_style(i, &handles, value);
        }
        if field == "tbl_cell_border_lt" {
            return self.choose_cell_border_linetype(i, &handles, value);
        }
        if field == "tbl_style_handle" {
            return self.choose_table_style(i, &handles, value);
        }
        self.push_undo_snapshot(i, "CHPROP");

        if matches!(
            field,
            "mleader_style"
                | "text_style_handle"
                | "arrowhead_handle"
                | "line_type_handle"
                | "block_content_handle"
        ) {
            self.choose_leader_reference(i, &handles, field, value);
        } else if matches!(field, "arrow_block" | "dim_line_lw" | "text_pos_vert") {
            self.choose_leader_override(i, &handles, field, value);
        } else if field == "dyn_visibility" {
            // A visibility state picked in Properties, applied like a
            // pick from the reference's visibility grip.
            self.tabs[i].properties.edit_choice_open = None;
            for &handle in &handles {
                let state = self.tabs[i]
                    .scene
                    .session.document
                    .dynamic_visibility_for_insert(handle)
                    .and_then(|(_, param)| param.states.iter().position(|s| s.name == value));
                if let Some(state) = state {
                    self.apply_visibility_state(handle, state);
                }
            }
        } else if field == "dyn_lookup" {
            self.choose_lookup_value(i, &handles, value);
        } else if field == "block" {
            self.choose_block(i, &handles, value);
        } else if field == "plot_style" {
            self.choose_plot_style(i, &handles, value);
        } else {
            self.choose_geometry_value(i, &handles, field, value);
        }
        if field.starts_with("tbl_") {
            for &handle in &handles {
                if let Some(document::EntityType::Table(table)) =
                    self.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    table.block_record_handle = None;
                }
            }
        }
        self.invalidate_property_targets(i, &handles);
        self.tabs[i].dirty = true;
        self.tabs[i].properties.edit_choice_open = None;
        if field == "spline_method" {
            self.tabs[i].properties.prop_vertex = 0;
            self.tabs[i].properties.prop_vertex_indicator_active = false;
        }
        self.refresh_properties();
        Task::none()
    }

    /// A list row of a solid's construction history.
    fn choose_solid_history(
        &mut self,
        i: usize,
        handles: &[Handle],
        field: &'static str,
        value: &str,
    ) -> Option<Task<Message>> {
        if crate::scene::model::solid_history::is_loft_geometry_choice(field) {
            // These choices change the generated body, not just history
            // flags. Use the same transactional rebuild as numeric edits.
            self.apply_property_op(i, "CHPROP", handles, |app, handle| {
                if app.tabs[i].scene.is_layer_locked(handle) {
                    return;
                }
                app.tabs[i]
                    .scene
                    .apply_solid_history_property(handle, field, value);
            });
            self.tabs[i].properties.edit_choice_open = None;
            return Some(Task::none());
        }
        if field == crate::scene::model::solid_history::PROP_OPERAND {
            // Which solid of a composite to edit: palette state only.
            for handle in handles {
                crate::scene::model::solid_history::select_operand(
                    &self.tabs[i].scene.session.document,
                    *handle,
                    value,
                );
            }
            self.tabs[i].properties.edit_choice_open = None;
            self.refresh_properties();
            return Some(Task::none());
        }
        if crate::scene::model::solid_history::is_history_choice(field) {
            self.apply_property_op(i, "CHPROP", handles, |app, handle| {
                if app.tabs[i].scene.is_layer_locked(handle) {
                    return;
                }
                app.tabs[i]
                    .scene
                    .apply_solid_history_choice(handle, field, value);
            });
            self.tabs[i].properties.edit_choice_open = None;
            return Some(Task::none());
        }
        None
    }

    /// Any other property: written to each selected object, with what follows
    /// from a text style or a dimension style.
    fn choose_geometry_value(
        &mut self,
        i: usize,
        handles: &[Handle],
        field: &'static str,
        value: &str,
    ) {
        let plane = if self.tabs[i].editing_model_space() {
            self.tabs[i].ucs_xform().working_plane()
        } else {
            crate::command::WorkingPlane::default()
        };
        // A text taking a style takes what the style fixes: its height
        // when the style sets one, its width factor and oblique angle.
        // An annotative style's height is on paper: the text takes it
        // at the current annotation scale.
        let text_style = (field == "style")
            .then(|| self.tabs[i].scene.session.document.text_styles.get(value).cloned())
            .flatten()
            .map(|mut style| {
                if style.annotative {
                    style.height *= self.tabs[i].scene.creation_annotation_multiplier();
                }
                style
            });
        // A dimension taking a style takes its annotative state, as a
        // new dimension would. (#1917)
        let dim_style_annotative = (field == "style_name")
            .then(|| {
                self.tabs[i]
                    .scene
                    .session.document
                    .dim_styles
                    .iter()
                    .find(|style| style.name.eq_ignore_ascii_case(value))
                    .map(|style| style.annotative)
            })
            .flatten();
        let dim_scale = dim_style_annotative
            .filter(|annotative| *annotative)
            .and_then(|_| self.tabs[i].scene.creation_annotation_scale_handle());
        for &handle in handles {
            let mline_style =
                self.tabs[i]
                    .scene
                    .session.document
                    .get_entity(handle)
                    .and_then(|entity| match entity {
                        document::EntityType::MLine(mline) => {
                            crate::entities::mline::resolved_mline_style(
                                mline,
                                &self.tabs[i].scene.session.document,
                            )
                            .cloned()
                        }
                        _ => None,
                    });
            if matches!(field, "text_x" | "text_y") {
                crate::entities::dimension::materialize_large_radial_text_position(
                    &mut self.tabs[i].scene.session.document,
                    handle,
                    value,
                );
            }
            if let Some(entity) = self.tabs[i].scene.session.document.get_entity_mut(handle) {
                crate::scene::view::dispatch::apply_geom_prop_in_working_plane(
                    entity, field, value, plane,
                );
                match (entity as &mut document::EntityType, text_style.as_ref()) {
                    (document::EntityType::Text(text), Some(style)) => {
                        if style.height > 0.0 {
                            text.height = style.height;
                        }
                        text.width_factor = style.width_factor;
                        text.oblique_angle = style.oblique_angle;
                    }
                    (document::EntityType::MText(text), Some(style))
                        if style.height > 0.0 =>
                    {
                        text.height = style.height;
                    }
                    _ => {}
                }
                if matches!(field, "ml_justification" | "ml_scale") {
                    if let (document::EntityType::MLine(mline), Some(style)) =
                        (entity, mline_style.as_ref())
                    {
                        crate::modules::draw::draw::mline::sync_mline_element_parameters(
                            mline, style,
                        );
                    }
                }
            }
            crate::entities::multileader_text::settle_after(
                &mut self.tabs[i].scene.session.document,
                handle,
                field,
            );
            if let Some(annotative) = dim_style_annotative {
                let document = &mut self.tabs[i].scene.session.document;
                let current = match document.get_entity(handle) {
                    Some(document::EntityType::Dimension(dimension))
                        if !matches!(
                            **dimension,
                            document::entities::Dimension::Arc(_)
                        ) =>
                    {
                        crate::scene::annotative::object_is_annotative(
                            document,
                            &dimension.base().common,
                        )
                    }
                    _ => continue,
                };
                if current != annotative {
                    crate::scene::annotative::set_entity_annotative(
                        document, handle, annotative,
                    );
                    if let Some(scale) = dim_scale {
                        crate::scene::annotative::create_annotation_context(
                            document, handle, scale,
                        );
                    }
                }
            }
        }
    }

    /// Named plot style: ByLayer / ByBlock clear the handle.
    fn choose_plot_style(
        &mut self,
        i: usize,
        handles: &[Handle],
        value: &str,
    ) {
        // Named plot-style pick: ByLayer / ByBlock clear the
        // handle; a named style resolves through the drawing's
        // ACAD_PLOTSTYLENAME dictionary to its placeholder handle.
        let ph: Option<document::Handle> =
            crate::app::properties::plot_style_entries(&self.tabs[i].scene.session.document)
                .and_then(|e| e.iter().find(|(n, _)| *n == value).map(|(_, h)| *h));
        for &handle in handles {
            if self.tabs[i].scene.is_layer_locked(handle) {
                continue;
            }
            if let Some(entity) = self.tabs[i].scene.session.document.get_entity_mut(handle) {
                let common = entity.common_mut();
                match value {
                    "ByLayer" => {
                        common.plotstyle_flags = 0;
                        common.plotstyle_handle = None;
                    }
                    "ByBlock" => {
                        common.plotstyle_flags = 1;
                        common.plotstyle_handle = None;
                    }
                    "Normal" => {
                        common.plotstyle_flags = 2;
                        common.plotstyle_handle = None;
                    }
                    _ => {
                        if let Some(h) = ph {
                            common.plotstyle_flags = 3;
                            common.plotstyle_handle = Some(h);
                        }
                    }
                }
            }
        }
    }

    /// Re-point the selected block references to the picked definition.
    fn choose_block(
        &mut self,
        i: usize,
        handles: &[Handle],
        value: &str,
    ) {
        // Name dropdown on a block reference: re-point the
        // selected inserts to the picked definition. A stale
        // typed value in the text buffer would mask the pick,
        // so drop it; the pick also closes the list.
        self.tabs[i]
            .properties
            .edit_buf
            .remove(&crate::ui::properties::FieldKey::Geom("block"));
        self.tabs[i].properties.edit_choice_open = None;
        let canon = self.tabs[i]
            .scene
            .session.document
            .block_records
            .get(value)
            .map(|br| br.name.clone());
        if let Some(canon) = canon {
            let to = self.tabs[i]
                .scene
                .session.document
                .block_records
                .get(&canon)
                .map(|record| record.handle);
            if let Some(to) = to {
                let mut planned = Vec::new();
                for &handle in handles {
                    if self.tabs[i].scene.is_layer_locked(handle) {
                        continue;
                    }
                    let Some((from, differs)) = self.tabs[i]
                        .scene
                        .session.document
                        .get_entity(handle)
                        .and_then(|entity| match entity {
                            document::EntityType::Insert(ins) => {
                                let record = self.tabs[i]
                                    .scene
                                    .session.document
                                    .block_records
                                    .get(&ins.block_name)?;
                                // Compare what the row shows: an
                                // evaluated copy already names this
                                // definition, so re-picking it asks
                                // for no change.
                                let effective =
                                    crate::app::control::block_ops::resolve_effective_block(
                                        &self.tabs[i].scene.session.document,
                                        ins,
                                    )
                                    .1;
                                Some((record.handle, effective != Some(to)))
                            }
                            _ => None,
                        })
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
                        // An evaluated copy must stop resolving
                        // through its old definition before it takes
                        // the new name.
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
            }
        }
    }

    /// A row of a dynamic block's lookup table.
    fn choose_lookup_value(
        &mut self,
        i: usize,
        handles: &[Handle],
        value: &str,
    ) {
        self.tabs[i].properties.edit_choice_open = None;
        let mut changed = false;
        for &handle in handles {
            if self.tabs[i].scene.is_layer_locked(handle) {
                continue;
            }
            let result = if let Some(test) = self.tabs[i]
                .block_test
                .as_ref()
                .filter(|test| test.insert == handle)
            {
                crate::scene::block_lookup::evaluate_test_choice(
                    &self.tabs[i].scene.session.document,
                    &test.baseline,
                    handle,
                    value,
                )
            } else {
                crate::scene::block_lookup::evaluate_reference_choice(
                    &self.tabs[i].scene.session.document,
                    handle,
                    value,
                )
            };
            match result {
                Ok(Some(staged)) => {
                    self.apply_action_document_and_bump(i, staged);
                    self.tabs[i].dirty = true;
                    changed = true;
                }
                Ok(None) => {}
                Err(error) => self.command_line.push_error(crate::t!(error).as_ref()),
            }
        }
        if changed {
            self.finish_pending_history(i);
        }
    }

    /// Leader dim-var overrides picked from a dropdown.
    fn choose_leader_override(
        &mut self,
        i: usize,
        handles: &[Handle],
        field: &'static str,
        value: &str,
    ) {
        // Leader dim-var overrides picked from a dropdown. The
        // arrow block resolves a friendly arrowhead name to a
        // block handle ("Closed filled" clears the override →
        // reverts to the style); the other two map a label to
        // the DIMLWD / DIMTAD enum value.
        use crate::entities::dim_override as dov;
        use document::xdata::XDataValue;
        let arrow_h: Option<document::Handle> =
            if field == "arrow_block" && value != "Closed filled" {
                self.tabs[i]
                    .scene
                    .session.document
                    .block_records
                    .iter()
                    .find(|b| crate::app::properties::arrowhead_label(&b.name) == value)
                    .map(|b| b.handle)
            } else {
                None
            };
        for &handle in handles {
            if self.tabs[i].scene.is_layer_locked(handle) {
                continue;
            }
            // Only leaders carry these rows; skip anything else so
            // a multi-type selection can't get stray overrides.
            if !matches!(
                self.tabs[i].scene.session.document.get_entity(handle),
                Some(document::EntityType::Leader(_))
            ) {
                continue;
            }
            let doc = &mut self.tabs[i].scene.session.document;
            match field {
                "dim_line_lw" => dov::set(
                    doc,
                    handle,
                    dov::DIMLWD,
                    Some(XDataValue::Integer16(
                        crate::app::properties::dim_lineweight_from_label(value),
                    )),
                ),
                "text_pos_vert" => dov::set(
                    doc,
                    handle,
                    dov::DIMTAD,
                    Some(XDataValue::Integer16(
                        crate::app::properties::dimtad_from_label(value),
                    )),
                ),
                "arrow_block" => {
                    // "Closed filled" is an explicit override to
                    // the null-handle default arrow (not a clear),
                    // so the pick sticks even when the style's
                    // arrow differs.
                    if value == "Closed filled" {
                        dov::set(
                            doc,
                            handle,
                            dov::DIMLDRBLK,
                            Some(XDataValue::Handle(document::Handle::NULL)),
                        );
                    } else if let Some(h) = arrow_h {
                        dov::set(doc, handle, dov::DIMLDRBLK, Some(XDataValue::Handle(h)));
                    }
                }
                _ => {}
            }
        }
    }

    /// A style, arrowhead, linetype or block of a multileader, picked by name.
    fn choose_leader_reference(
        &mut self,
        i: usize,
        handles: &[Handle],
        field: &'static str,
        value: &str,
    ) {
        // Resolve a picked name back to the handle the MLEADER
        // stores. The style/text-style rows keep their existing
        // handle on a failed lookup; the arrowhead/linetype rows
        // take the resolved value directly (None = the default
        // "Closed filled" / "ByBlock" option).
        // A standard arrowhead's block is created on first use.
        let picked_arrow = (field == "arrowhead_handle")
            .then(|| {
                crate::entities::arrowheads::resolve(
                    &mut self.tabs[i].scene.session.document,
                    value,
                )
            })
            .flatten()
            .filter(|h| !h.is_null());
        let doc = &self.tabs[i].scene.session.document;
        let resolved_mleader_style = (field == "mleader_style")
            .then(|| {
                doc.objects.values().find_map(|object| match object {
                    document::objects::ObjectType::MultiLeaderStyle(style)
                        if style.name == value =>
                    {
                        Some(style.clone())
                    }
                    _ => None,
                })
            })
            .flatten();
        let resolved: Option<document::Handle> = match field {
            "mleader_style" => resolved_mleader_style.as_ref().map(|style| style.handle),
            "text_style_handle" => doc
                .text_styles
                .iter()
                .find(|s| s.name == value)
                .map(|s| s.handle),
            "arrowhead_handle" => picked_arrow,
            "line_type_handle" => {
                if value == "ByBlock" {
                    None
                } else {
                    doc.line_types
                        .iter()
                        .find(|l| l.name == value)
                        .map(|l| l.handle)
                }
            }
            "block_content_handle" => doc
                .block_records
                .iter()
                .find(|block| block.name == value)
                .map(|block| block.handle),
            _ => None,
        };
        for &handle in handles {
            if self.tabs[i].scene.is_layer_locked(handle) {
                continue;
            }
            let mut style_annotation = None;
            if field == "mleader_style" {
                if let Some(style) = &resolved_mleader_style {
                    crate::scene::annotative::apply_mleader_style_to_object(
                        &mut self.tabs[i].scene.session.document,
                        handle,
                        style,
                    );
                    style_annotation = Some(style.is_annotative);
                }
            } else {
                self.set_leader_reference(i, handle, field, resolved);
            }
            if let Some(annotative) = style_annotation {
                if annotative {
                    if let Some(scale) =
                        self.tabs[i].scene.creation_annotation_scale_handle()
                    {
                        crate::scene::annotative::create_annotation_context(
                            &mut self.tabs[i].scene.session.document,
                            handle,
                            scale,
                        );
                    }
                } else {
                    crate::scene::annotative::clear_annotation_context(
                        &mut self.tabs[i].scene.session.document,
                        handle,
                    );
                }
            }
        }
    }

    /// Write the picked reference to one multileader.
    fn set_leader_reference(
        &mut self,
        i: usize,
        handle: Handle,
        field: &'static str,
        resolved: Option<Handle>,
    ) {
        let Some(document::EntityType::MultiLeader(ml)) =
            self.tabs[i].scene.session.document.get_entity_mut(handle)
        else {
            return;
        };
        match field {
            "text_style_handle" => {
                if let Some(h) = resolved {
                    ml.text_style_handle = Some(h);
                    ml.context.text_style_handle = Some(h);
                    ml.property_override_flags.insert(
                                document::entities::MultiLeaderPropertyOverrideFlags::TEXT_STYLE,
                            );
                }
                crate::entities::multileader_text::settle_in(
                    &mut self.tabs[i].scene.session.document,
                    handle,
                );
            }
            "arrowhead_handle" => {
                ml.arrowhead_handle = resolved;
                for root in &mut ml.context.leader_roots {
                    for line in &mut root.lines {
                        line.arrowhead_handle = resolved;
                        line.override_flags.insert(
                                    document::entities::LeaderLinePropertyOverrideFlags::ARROWHEAD,
                                );
                    }
                }
                ml.property_override_flags.insert(
                    document::entities::MultiLeaderPropertyOverrideFlags::ARROWHEAD,
                );
            }
            "line_type_handle" => {
                ml.line_type_handle = resolved;
                for root in &mut ml.context.leader_roots {
                    for line in &mut root.lines {
                        line.line_type_handle = resolved;
                        line.override_flags.insert(
                                    document::entities::LeaderLinePropertyOverrideFlags::LINE_TYPE,
                                );
                    }
                }
                ml.property_override_flags.insert(
                            document::entities::MultiLeaderPropertyOverrideFlags::LEADER_LINE_TYPE,
                        );
            }
            "block_content_handle" => {
                if let Some(block_handle) = resolved {
                    ml.block_content_handle = Some(block_handle);
                    ml.context.block_content_handle = Some(block_handle);
                    crate::entities::multileader_plane::change_content(ml, |ml| {
                        ml.context.has_block_contents = true;
                    });
                    ml.property_override_flags.insert(
                                document::entities::MultiLeaderPropertyOverrideFlags::BLOCK_CONTENT,
                            );
                }
                crate::entities::multileader_text::settle_after(
                    &mut self.tabs[i].scene.session.document,
                    handle,
                    field,
                );
            }
            _ => {}
        }
    }

    /// Whether every selected object has the picked value already.
    fn choice_unchanged(
        &self,
        i: usize,
        handles: &[Handle],
        field: &'static str,
        value: &str,
    ) -> bool {
        handles.iter().all(|handle| {
            match self.tabs[i].scene.session.document.get_entity(*handle) {
                Some(document::EntityType::Spline(spline)) => match field {
                    "spline_method" => {
                        value
                            == if crate::entities::spline::shows_fit_points(spline) {
                                "Fit"
                            } else {
                                "Control Vertices"
                            }
                    }
                    "knot_param" => {
                        let current = match spline.knot_parameterization {
                            0 => "Chord",
                            1 => "Square Root",
                            2 => "Uniform",
                            _ => "Custom",
                        };
                        value == current
                    }
                    "cv_frame" => {
                        value
                            == if spline.cv_frame_visible {
                                "Show"
                            } else {
                                "Hide"
                            }
                    }
                    _ => false,
                },
                Some(document::EntityType::Hatch(hatch)) => match field {
                    "fill_type" => {
                        value
                            == if hatch.gradient_color.is_single_color {
                                "One color"
                            } else {
                                "Two color"
                            }
                    }
                    "gradient_type" => {
                        let (kind, inverted) =
                            crate::scene::model::hatch_model::GradientKind::from_name(
                                &hatch.gradient_color.name,
                            );
                        value == kind.choice_label(inverted)
                    }
                    "style" => {
                        value
                            == match hatch.style {
                                document::entities::HatchStyleType::Normal => "Normal",
                                document::entities::HatchStyleType::Outer => "Outer",
                                document::entities::HatchStyleType::Ignore => "Ignore",
                            }
                    }
                    "pattern_type_label" => {
                        value
                            == match hatch.pattern_type {
                                document::entities::HatchPatternType::Predefined => {
                                    "Predefined"
                                }
                                document::entities::HatchPatternType::UserDefined => {
                                    "User Defined"
                                }
                                document::entities::HatchPatternType::Custom => "Custom",
                            }
                    }
                    _ => false,
                },
                _ => false,
            }
        })
    }

    /// Style of the selected tables.
    fn choose_table_style(
        &mut self,
        i: usize,
        handles: &[Handle],
        value: &str,
    ) -> Task<Message> {
        let style_handle =
            self.tabs[i]
                .scene
                .session.document
                .objects
                .iter()
                .find_map(|(handle, object)| match object {
                    document::objects::ObjectType::TableStyle(style)
                        if style.name.eq_ignore_ascii_case(value.trim()) =>
                    {
                        Some(*handle)
                    }
                    _ => None,
                });
        if let Some(style_handle) = style_handle {
            self.apply_property_op(i, "CHPROP", handles, |app, handle| {
                if let Some(document::EntityType::Table(table)) =
                    app.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    table.table_style_handle = Some(style_handle);
                    // Shared-tail `tbl_` epilogue, now local: drop
                    // stale block_record refs so the new style takes
                    // effect (same final state as style loop + tail
                    // clearing, independent fields).
                    table.block_record_handle = None;
                }
            });
        } else {
            // Unresolvable name: preserve the old tail's
            // block_record clearing without pushing a snapshot.
            for &handle in handles {
                if let Some(document::EntityType::Table(table)) =
                    self.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    table.block_record_handle = None;
                }
            }
            self.invalidate_property_targets(i, handles);
            self.refresh_properties();
        }
        self.tabs[i].properties.edit_choice_open = None;
        Task::none()
    }

    /// Linetype of the borders of the picked table cells.
    fn choose_cell_border_linetype(
        &mut self,
        i: usize,
        handles: &[Handle],
        value: &str,
    ) -> Task<Message> {
        let linetype = self.tabs[i]
            .scene
            .session.document
            .line_types
            .iter()
            .find(|lt| lt.name.eq_ignore_ascii_case(value.trim()))
            .map(|lt| lt.handle);
        let cells = self.picked_cell_positions(i);
        if linetype.is_some() {
            self.apply_property_op(i, "TABLE CELL BORDER", handles, |app, handle| {
                use crate::entities::table::TableCellBordersExt;
                if let Some(document::EntityType::Table(table)) =
                    app.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    for &(row, column) in &cells {
                        table.edit_cell_borders(row, column, |border| {
                            border.line_type_handle = linetype;
                            document::entities::table::BorderPropertyFlags::LINE_TYPE
                        });
                    }
                    table.block_record_handle = None;
                }
            });
        }
        self.tabs[i].properties.edit_choice_open = None;
        Task::none()
    }

    /// Dimension style of the selected tolerances, with its annotative state.
    fn choose_tolerance_dim_style(
        &mut self,
        i: usize,
        handles: &[Handle],
        value: &str,
    ) -> Task<Message> {
        let style = self.tabs[i]
            .scene
            .session.document
            .dim_styles
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(value))
            .map(|entry| (entry.handle, entry.name.clone(), entry.annotative));
        if let Some((style_handle, style_name, annotative)) = style {
            let scale = self.tabs[i].scene.creation_annotation_scale_handle();
            self.apply_property_op(i, "CHPROP", handles, |app, handle| {
                if app.tabs[i].scene.is_layer_locked(handle) {
                    return;
                }
                if let Some(document::EntityType::Tolerance(tolerance)) =
                    app.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    tolerance.dimension_style_handle = Some(style_handle);
                    tolerance.dimension_style_name = style_name.clone();
                } else {
                    return;
                }
                crate::scene::annotative::set_entity_annotative(
                    &mut app.tabs[i].scene.session.document,
                    handle,
                    annotative,
                );
                if annotative {
                    if let Some(scale) = scale {
                        crate::scene::annotative::create_annotation_context(
                            &mut app.tabs[i].scene.session.document,
                            handle,
                            scale,
                        );
                    }
                }
            });
        } else {
            self.invalidate_property_targets(i, handles);
            self.refresh_properties();
        }
        self.tabs[i].properties.edit_choice_open = None;
        Task::none()
    }

    /// Wireframe type and associativity of the selected surfaces.
    fn choose_surface_property(
        &mut self,
        i: usize,
        handles: &[Handle],
        field: &'static str,
        value: &str,
    ) -> Task<Message> {
        use crate::scene::model::solid_history::{
            PROP_SURFACE_MAINTAIN_ASSOCIATIVITY, PROP_SURFACE_SHOW_ASSOCIATIVITY,
            PROP_SURFACE_WIREFRAME_TYPE,
        };
        self.apply_property_op(i, "CHPROP", handles, |app, handle| {
            if app.tabs[i].scene.is_layer_locked(handle) {
                return;
            }
            let Some(mut state) = app.tabs[i].scene.session.document.get_entity(handle).and_then(
                |entity| match entity {
                    document::EntityType::Surface(surface) => {
                        Some(crate::entities::solid3d::surface_property_state(surface))
                    }
                    _ => None,
                },
            ) else {
                return;
            };
            match field {
                PROP_SURFACE_WIREFRAME_TYPE => {
                    state.isolines = !value.eq_ignore_ascii_case("Isoparms")
                }
                PROP_SURFACE_MAINTAIN_ASSOCIATIVITY => {
                    state.maintain_associativity = value.eq_ignore_ascii_case("Yes")
                }
                PROP_SURFACE_SHOW_ASSOCIATIVITY => {
                    state.show_associativity = value.eq_ignore_ascii_case("Yes")
                }
                _ => return,
            }
            crate::scene::view::dispatch::set_entity_xdata(
                &mut app.tabs[i].scene.session.document,
                handle,
                crate::entities::solid3d::SURFACE_PROPERTIES_APP,
                Some(crate::entities::solid3d::surface_property_xdata_values(
                    state,
                )),
            );
            if field == PROP_SURFACE_WIREFRAME_TYPE {
                app.tabs[i].scene.reseed_derived_caches(handle);
            }
        });
        self.tabs[i].properties.edit_choice_open = None;
        Task::none()
    }

    /// Show a named view in the selected viewports.
    fn choose_viewport_view(
        &mut self,
        i: usize,
        handles: &[Handle],
        value: &str,
    ) -> Task<Message> {
        // Assign a named view to viewport(s): copy camera parameters.
        let view_data = self.tabs[i]
            .scene
            .session.document
            .views
            .iter()
            .find(|v| v.name == value)
            .cloned();
        // The layout's own sheet viewport shows the sheet, never a
        // named view of the model.
        let targets = self.tabs[i].scene.without_sheet_viewports(handles);
        if targets.is_empty() {
            self.command_line
                .push_error(crate::t!("No editable objects selected.").as_ref());
        } else if let Some(view) = view_data {
            self.apply_property_op(i, "CHPROP", &targets, |app, handle| {
                if let Some(document::EntityType::Viewport(vp)) =
                    app.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    vp.view_target = view.target;
                    vp.view_direction = view.direction;
                    if view.height > 0.0 {
                        vp.view_height = view.height;
                    }
                }
            });
            self.tabs[i].scene.epochs.camera_generation += 1;
        } else {
            self.invalidate_property_targets(i, handles);
            self.refresh_properties();
        }
        self.tabs[i].properties.edit_choice_open = None;
        Task::none()
    }

    /// Give the selected viewports a named UCS.
    fn choose_viewport_ucs(
        &mut self,
        i: usize,
        handles: &[Handle],
        value: &str,
    ) -> Task<Message> {
        // Resolve UCS name → cloned data, then mutate viewports.
        let ucs_data = self.tabs[i]
            .scene
            .session.document
            .ucss
            .iter()
            .find(|u| u.name == value)
            .cloned();
        if let Some(ucs) = ucs_data {
            self.apply_property_op(i, "CHPROP", handles, |app, handle| {
                if let Some(document::EntityType::Viewport(vp)) =
                    app.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    vp.ucs_handle = ucs.handle;
                    vp.ucs_origin = ucs.origin;
                    vp.ucs_x_axis = ucs.x_axis;
                    vp.ucs_y_axis = ucs.y_axis;
                    vp.ucs_per_viewport = true;
                }
            });
        } else {
            self.invalidate_property_targets(i, handles);
            self.refresh_properties();
        }
        self.tabs[i].properties.edit_choice_open = None;
        Task::none()
    }

    /// A standard scale for the selected viewports onto the model.
    fn choose_viewport_scale(
        &mut self,
        i: usize,
        handles: &[Handle],
        value: &str,
    ) -> Task<Message> {
        // A standard scale is for the viewports onto the model: the
        // layout's own sheet viewport keeps the scale it stores. With
        // nothing left to scale the drawing stays as it is, with no
        // undo step, and the command line says why.
        let scene = &self.tabs[i].scene;
        let viewports: Vec<_> = scene
            .without_sheet_viewports(handles)
            .into_iter()
            .filter(|handle| {
                matches!(
                    scene.session.document.get_entity(*handle),
                    Some(document::EntityType::Viewport(_))
                )
            })
            .collect();
        let unlocked: Vec<_> = viewports
            .iter()
            .copied()
            .filter(|handle| !scene.session.viewport_display_locked(*handle))
            .collect();
        if unlocked.is_empty() {
            let reason = if viewports.is_empty() {
                crate::t!("Select a viewport or double-click into one to set its scale.")
            } else {
                crate::t!("The viewport's display is locked; unlock it to change its scale.")
            };
            self.command_line.push_error(reason.as_ref());
        } else {
            let auto_scale = self.anno_scale.annotation_auto_scale;
            self.apply_property_op(i, "CHPROP", &unlocked, |app, handle| {
                app.tabs[i]
                    .scene
                    .change_viewport_scale(handle, auto_scale, |scene| {
                        scene.set_viewport_scale_named_for(handle, value).is_some()
                    });
            });
        }
        self.tabs[i].properties.edit_choice_open = None;
        Task::none()
    }

    /// An override of the dimension style on the selected dimensions.
    fn choose_dimension_override(
        &mut self,
        i: usize,
        handles: &[Handle],
        field: &'static str,
        value: &str,
    ) -> Task<Message> {
        self.apply_property_op(i, "CHPROP", handles, |app, handle| {
            if app.tabs[i].scene.is_layer_locked(handle) {
                return;
            }
            if matches!(
                app.tabs[i].scene.session.document.get_entity(handle),
                Some(document::EntityType::Dimension(_))
            ) {
                let applied = crate::entities::dim_override::set_property(
                    &mut app.tabs[i].scene.session.document,
                    handle,
                    field,
                    value,
                );
                if applied && field == "dim_text_inside" {
                    let radial = app.tabs[i]
                        .scene
                        .session.document
                        .get_entity_mut(handle)
                        .and_then(crate::entities::dimension::as_dimension_mut);
                    if let Some(document::entities::Dimension::LargeRadial(dimension)) =
                        radial
                    {
                        dimension.base.text_user_positioned = false;
                    }
                }
            }
        });
        self.tabs[i].properties.edit_choice_open = None;
        Task::none()
    }

    /// Text style of the selected tolerances, kept as an override.
    fn choose_tolerance_text_style(
        &mut self,
        i: usize,
        handles: &[Handle],
        value: &str,
    ) -> Task<Message> {
        use crate::entities::dim_override as dov;
        use document::xdata::XDataValue;
        let style_handle = self.tabs[i]
            .scene
            .session.document
            .text_styles
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(value))
            .map(|entry| entry.handle);
        if let Some(style_handle) = style_handle {
            self.apply_property_op(i, "CHPROP", handles, |app, handle| {
                if app.tabs[i].scene.is_layer_locked(handle)
                    || !matches!(
                        app.tabs[i].scene.session.document.get_entity(handle),
                        Some(document::EntityType::Tolerance(_))
                    )
                {
                    return;
                }
                dov::set(
                    &mut app.tabs[i].scene.session.document,
                    handle,
                    dov::DIMTXSTY,
                    Some(XDataValue::Handle(style_handle)),
                );
            });
        } else {
            self.invalidate_property_targets(i, handles);
            self.refresh_properties();
        }
        self.tabs[i].properties.edit_choice_open = None;
        Task::none()
    }

    /// Material source: ByLayer / ByBlock clear the handle; a named material sets
    /// flag 3 and its handle.
    fn choose_material(
        &mut self,
        i: usize,
        handles: Vec<Handle>,
        value: &str,
    ) -> Task<Message> {
        // Material source: ByLayer / ByBlock clear the handle; a
        // named material sets flag 3 + its handle (resolved here
        // because the update loop holds the document).
        let mat_handle: Option<document::Handle> = self.tabs[i]
            .scene
            .session.document
            .objects
            .iter()
            .find_map(|(h, o)| match o {
                document::objects::ObjectType::Material(m) if m.name == value => Some(*h),
                _ => None,
            });
        // Faces picked with Ctrl+click take it alone; ByLayer and
        // ByBlock give them back that of the object.
        let mut handles = handles;
        let own = mat_handle.filter(|_| !matches!(value, "ByLayer" | "ByBlock"));
        self.give_picked_faces_material(i, &mut handles, own);
        if handles.is_empty() {
            self.tabs[i].properties.edit_choice_open = None;
            return Task::none();
        }
        self.apply_property_op(i, "CHPROP", &handles, |app, handle| {
            if app.tabs[i].scene.is_layer_locked(handle) {
                return;
            }
            if let Some(entity) = app.tabs[i].scene.session.document.get_entity_mut(handle) {
                let common = entity.common_mut();
                match value {
                    "ByLayer" => {
                        common.material_flags = 0;
                        common.material_handle = None;
                    }
                    "ByBlock" => {
                        common.material_flags = 1;
                        common.material_handle = None;
                    }
                    "Global" => {
                        common.material_flags = 2;
                        common.material_handle = None;
                    }
                    _ => {
                        if let Some(h) = mat_handle {
                            common.material_flags = 3;
                            common.material_handle = Some(h);
                        }
                    }
                }
            }
        });
        self.tabs[i].properties.edit_choice_open = None;
        Task::none()
    }

    /// Transparency of the selected objects.
    fn choose_transparency(
        &mut self,
        i: usize,
        handles: &[Handle],
        value: &str,
    ) -> Task<Message> {
        self.apply_property_op(i, "CHPROP", handles, |app, handle| {
            if app.tabs[i].scene.is_layer_locked(handle) {
                return;
            }
            if let Some(entity) = app.tabs[i].scene.session.document.get_entity_mut(handle) {
                crate::scene::view::dispatch::apply_common_prop(
                    entity,
                    "transparency",
                    value,
                );
            }
        });
        self.tabs[i].properties.edit_choice_open = None;
        Task::none()
    }

    /// The Annotative Yes/No list drives the per-object annotative toggle
    /// (MTEXT's own flag, the annotation context for the rest).
    fn choose_annotative(
        &mut self,
        i: usize,
        handles: &[Handle],
        value: &str,
    ) -> Task<Message> {
        let wanted = value == crate::t!("Yes").as_ref() || value.eq_ignore_ascii_case("yes");
        let Some(handle) = handles.first().copied() else {
            return Task::none();
        };
        let document = &self.tabs[i].scene.session.document;
        let (toggle, current) = match document.get_entity(handle) {
            Some(document::EntityType::MText(text)) => ("is_annotative", text.is_annotative),
            // The same per-object state the row shows and the toggle
            // flips; a dimension's style only seeds it. (#1917)
            Some(entity) => (
                "annotative_ctx",
                crate::scene::annotative::is_annotative(document, entity),
            ),
            None => return Task::none(),
        };
        if wanted != current {
            return self.update(Message::Prop(PropMsg::BoolToggle(toggle)));
        }
        Task::none()
    }

    /// Match orientation to layout: an annotative text's AcadAnnoPO flag.
    fn choose_annotation_orientation(
        &mut self,
        i: usize,
        value: &str,
    ) -> Task<Message> {
        let on = value == crate::t!("Yes").as_ref() || value.eq_ignore_ascii_case("Yes");
        let handles = self.property_target_handles(i);
        self.apply_property_op(i, "CHPROP", &handles, |app, handle| {
            let document = &mut app.tabs[i].scene.session.document;
            crate::scene::block_metadata::ensure_application(document, "AcadAnnoPO");
            crate::scene::view::dispatch::set_entity_xdata(
                document,
                handle,
                "AcadAnnoPO",
                on.then(|| vec![document::xdata::XDataValue::Integer16(1)]),
            );
        });
        self.tabs[i].properties.edit_choice_open = None;
        self.refresh_properties();
        Task::none()
    }
}
