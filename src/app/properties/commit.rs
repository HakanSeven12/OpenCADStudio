//! Adding new objects to the drawing with the layer and style they start with.

use super::*;

impl OpenCADStudio {
    /// Add an entity to the correct space (model or paper space layout).
    pub(in crate::app) fn commit_entity(&mut self, entity: document::EntityType) {
        let _ = self.commit_entity_handle(entity);
    }

    /// Like [`commit_entity`] but returns the handle the new entity was given
    /// (or `None` if it could not be added). Lets callers follow up — e.g.
    /// open the in-place text editor on a freshly created MultiLeader.
    pub(in crate::app) fn commit_entity_handle(&mut self, entity: document::EntityType) -> Option<Handle> {
        self.commit_entity_handle_with_policies(entity, false, false, false, true)
    }

    pub(in crate::app) fn commit_entity_handle_with_dimension_policy(
        &mut self,
        entity: document::EntityType,
        preserve_dimension_layer_and_style: bool,
    ) -> Option<Handle> {
        self.commit_entity_handle_with_policies(
            entity,
            preserve_dimension_layer_and_style,
            false,
            false,
            true,
        )
    }

    /// [`Self::commit_entity_handle`]; an INSERT is scaled for its block's
    /// unit only when `apply_insert_units`.
    pub(in crate::app) fn commit_entity_handle_with_units(
        &mut self,
        entity: document::EntityType,
        apply_insert_units: bool,
    ) -> Option<Handle> {
        self.commit_entity_handle_with_policies(entity, false, false, false, apply_insert_units)
    }

    pub(in crate::app) fn commit_entity_handle_preserve_layer(
        &mut self,
        entity: document::EntityType,
    ) -> Option<Handle> {
        self.commit_entity_handle_with_policies(entity, false, true, false, true)
    }

    /// Keeps the entity's own appearance (colour, linetype, lineweight,
    /// linetype scale, creation styles); the layer is kept only when
    /// `preserve_layer`, otherwise the current one is applied.
    pub(in crate::app) fn commit_entity_handle_keep_appearance(
        &mut self,
        mut entity: document::EntityType,
        preserve_layer: bool,
    ) -> Option<Handle> {
        // The general rule keeps an entity's own layer when the current layer
        // is "0"; a copy asked onto the current layer must land there anyway.
        if !preserve_layer {
            let layer = self.tabs[self.active_tab].active_layer.clone();
            entity.as_entity_mut().set_layer(layer);
        }
        self.commit_entity_handle_with_policies(entity, false, true, true, true)
    }

    pub(in crate::app) fn commit_entity_handle_preserve_style(
        &mut self,
        entity: document::EntityType,
    ) -> Option<Handle> {
        self.commit_entity_handle_with_policies(entity, false, true, true, true)
    }

    fn commit_entity_handle_with_policies(
        &mut self,
        mut entity: document::EntityType,
        preserve_dimension_layer_and_style: bool,
        preserve_entity_layer: bool,
        preserve_entity_style: bool,
        apply_insert_units: bool,
    ) -> Option<Handle> {
        let i = self.active_tab;
        let tracks_dimension_chain = matches!(
            crate::entities::dimension::as_dimension(&entity),
            Some(
                document::entities::Dimension::Linear(_)
                    | document::entities::Dimension::Aligned(_)
                    | document::entities::Dimension::Angular2Ln(_)
                    | document::entities::Dimension::Angular3Pt(_)
                    | document::entities::Dimension::Ordinate(_)
            )
        );
        let inherited_dimension = if preserve_dimension_layer_and_style {
            match &entity {
                document::EntityType::Dimension(dimension) => Some((
                    dimension.base().common.layer.clone(),
                    dimension.base().style_name.clone(),
                )),
                _ => None,
            }
        } else {
            None
        };
        if let document::EntityType::Table(table) = &mut entity {
            Self::connect_pending_table(&mut self.tabs[i].scene.session.document, table);
        }
        let tracks_draw_anchor = self.tabs[i].active_cmd.is_some()
            && matches!(
                &entity,
                document::EntityType::Line(_)
                    | document::EntityType::Arc(_)
                    | document::EntityType::LwPolyline(_)
                    | document::EntityType::Polyline(_)
                    | document::EntityType::Polyline2D(_)
                    | document::EntityType::Polyline3D(_)
            );
        self.set_creation_layer(i, &mut entity, preserve_entity_layer);

        if let (true, document::EntityType::Insert(ins)) = (apply_insert_units, &mut entity) {
            if !self.scale_insert_to_units(i, ins) {
                return None;
            }
        }

        if !preserve_entity_style {
            self.apply_current_appearance(i, &mut entity);
        }

        if !preserve_entity_style {
            crate::scene::creation_style::apply_current_creation_styles(
                &self.tabs[i].scene.session.document,
                &mut entity,
            );
        }
        if let (Some((layer, style_name)), document::EntityType::Dimension(dimension)) =
            (inherited_dimension, &mut entity)
        {
            dimension.base_mut().common.layer = layer;
            dimension.base_mut().style_name = style_name;
        }

        // The xdata the new object carries (a plugin made it with some) must name
        // applications the drawing lists, or a saved file loses the xdata.
        let xdata_apps: Vec<String> = entity
            .common()
            .extended_data
            .records()
            .iter()
            .map(|record| record.application_name.clone())
            .collect();
        for app in &xdata_apps {
            self.tabs[i].scene.session.ensure_app_id(app);
        }

        self.style_center_object(i, &mut entity);
        let needs_annotation_context = self.mark_annotative(i, &mut entity);

        let new_handle = self.place_entity(i, entity);

        // A linked table is one of its data link's connected objects.
        if let Some(handle) = new_handle {
            let link = match self.tabs[i].scene.session.document.get_entity(handle) {
                Some(document::EntityType::Table(table)) => table
                    .rows
                    .iter()
                    .flat_map(|row| row.cells.iter())
                    .find_map(|cell| cell.data_link_handle),
                _ => None,
            };
            if let Some(link) = link {
                crate::app::annotation_data::connect_data_link(
                    &mut self.tabs[i].scene.session.document,
                    link,
                    handle,
                );
            }
        }

        if needs_annotation_context {
            if let (Some(handle), Some(scale)) = (
                new_handle,
                self.tabs[i].scene.creation_annotation_scale_handle(),
            ) {
                crate::scene::annotative::create_annotation_context(
                    &mut self.tabs[i].scene.session.document,
                    handle,
                    scale,
                );
                self.tabs[i]
                    .scene
                    .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
            }
        }

        if tracks_draw_anchor {
            if let Some(handle) = new_handle {
                self.tabs[i].last_draw_anchor = Some(handle);
            }
        }
        if tracks_dimension_chain {
            self.tabs[i].scene.annotation_edits.last_created_dimension = new_handle;
        }
        if let Some(handle) = new_handle {
            self.ole_frame_placed(i, handle);
        }
        self.sync_registered_layers(i);
        new_handle
    }

    /// INSUNITS: when inserting a block whose BlockRecord.units differ
    /// from the host's header.insertion_units, scale the new INSERT so
    /// 1 source-unit equals the matching host length.
    /// False, with a message, when the result is outside the supported range.
    fn scale_insert_to_units(&mut self, i: usize, ins: &mut document::entities::Insert) -> bool {
        let host_units = self.tabs[i].scene.session.document.header.insertion_units;
        let src_units = self.tabs[i]
            .scene
            .session.document
            .block_records
            .get(&ins.block_name)
            .map(|br| br.units)
            .unwrap_or(0);
        if let Some(ratio) = insert_unit_scale(host_units, src_units) {
            if !apply_insert_unit_scale(ins, ratio) {
                self.command_line.push_error(
                    t!("INSERT unit scale is outside the supported range.").as_ref(),
                );
                return false;
            }
        }
        true
    }

    /// Turn the pending link or extraction a new table carries in its name into
    /// a data link of the drawing.
    fn connect_pending_table(
        document: &mut document::Document,
        table: &mut document::entities::Table,
    ) {
        if let Some(settings) = table
            .name
            .strip_prefix(crate::modules::annotate::data_link::EXTRACTION_PENDING)
            .map(str::to_string)
        {
            table.name.clear();
            let link = crate::app::annotation_data::add_extraction_link(
                document,
                &settings,
            );
            crate::modules::annotate::data_link::link_cells(table, link, 1);
        }
        const PREFIX: &str = "__OPENCAD_LINK_PENDING__";
        if let Some(pending) = table.name.strip_prefix(PREFIX).map(str::to_string) {
            // A file; or a file, a sheet of it and the cells of the
            // sheet, each on a line (`DataLinkPlaceCommand::of_cells`).
            let mut lines = pending.split('\n');
            let path = lines.next().unwrap_or_default().to_string();
            let sheet = lines.next().unwrap_or_default();
            let cells = lines.next().filter(|cells| !cells.is_empty());
            let stem = std::path::Path::new(&path)
                .file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or("Data Link")
                .to_string();
            let names = crate::app::annotation_data::data_link_entries(document);
            let mut name = stem.clone();
            let mut n = 1;
            while names
                .iter()
                .any(|(known, _)| known.eq_ignore_ascii_case(&name))
            {
                n += 1;
                name = format!("{stem} ({n})");
            }
            let mut link = document::objects::DataLink::default();
            crate::app::annotation_data::set_spreadsheet_link(
                &mut link,
                &crate::app::annotation_data::SpreadsheetLinkSettings {
                    path: &path,
                    stored_path: &path,
                    sheet,
                    kind: match cells {
                        Some(_) => crate::ui::window::annotation_data::LinkRange::CellRange,
                        None => crate::ui::window::annotation_data::LinkRange::EntireSheet,
                    },
                    range: cells,
                    path_option: 1,
                    allow_write: false,
                    use_source_formatting: true,
                    keep_source_formatting: true,
                },
            );
            let link_handle = crate::app::annotation_data::add_data_link(document, &name, link);
            crate::modules::annotate::data_link::link_cells(table, link_handle, 0);
            table.name = std::path::Path::new(&path)
                .file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or("Linked table")
                .to_string();
            table.description = path;
        }
    }

    /// The layer a new object goes on, unless it brings its own.
    fn set_creation_layer(
        &mut self,
        i: usize,
        entity: &mut document::EntityType,
        preserve_entity_layer: bool,
    ) {
        let explicit_mleader_layer = match &*entity {
            document::EntityType::MultiLeader(leader) => leader
                .common
                .layer
                .strip_prefix("__MLEADER_LAYER__")
                .map(str::to_owned),
            _ => None,
        };
        if let Some(layer) = explicit_mleader_layer {
            entity.as_entity_mut().set_layer(layer);
        } else if !preserve_entity_layer {
            // DIMLAYER and MLEADERLAYER put new dimensions and
            // multileaders on their own layers; the other layer variables
            // put new hatches, external references and the new objects of
            // REVCLOUD, TABLE, MVIEW, XLINE and RAY on theirs.
            let xref = match &*entity {
                document::EntityType::Insert(insert) => self.tabs[i]
                    .scene
                    .session.document
                    .block_records
                    .get(&insert.block_name)
                    .is_some_and(|record| record.flags.is_xref),
                _ => false,
            };
            let layer = if matches!(entity, document::EntityType::Dimension(_)) {
                self.new_variable_layer(i, "DIMLAYER")
            } else if matches!(entity, document::EntityType::MultiLeader(_)) {
                self.new_variable_layer(i, "MLEADERLAYER")
            } else if matches!(entity, document::EntityType::Hatch(_)) {
                let layer = self.hatch_layer(i);
                self.tabs[i].scene.ensure_layer(&layer);
                layer
            } else if xref {
                self.new_variable_layer(i, "XREFLAYER")
            } else if let Some(name) = self.tabs[i]
                .active_cmd
                .as_ref()
                .and_then(|command| crate::app::commands::command_layer_variable(command.name()))
            {
                self.new_variable_layer(i, name)
            } else {
                self.tabs[i].active_layer.clone()
            };
            if layer != "0" || entity.as_entity().layer().is_empty() {
                entity.as_entity_mut().set_layer(layer);
            }
        }
    }

    /// Give a centre line or centre mark the drawing's own creation style.
    fn style_center_object(&mut self, i: usize, entity: &mut document::EntityType) {
        // Smart centre objects carry their own drawing-level creation style.
        // Apply it after the generic ribbon style so ordinary LINE entities
        // keep the existing path while centre lines honour their settings.
        let center_line =
            document::entities::CenterLineAssociation::read(&entity.common().extended_data)
                .is_some();
        let center_mark =
            document::entities::CenterMarkAssociation::read(&entity.common().extended_data)
                .is_some();
        if center_line || center_mark {
            let settings = self.tabs[i].scene.centerline_settings();
            // CENTERLAYER: "." is the current layer; a named layer is made
            // when the drawing does not have it yet.
            let layer = settings.layer.trim();
            if !layer.is_empty() && layer != "." {
                self.tabs[i].scene.ensure_layer(layer);
                entity.common_mut().layer = layer.to_string();
            }
            // CENTERLTYPE: empty is CENTER2, "." the current linetype.
            let linetype = match settings.linetype.trim() {
                "" => "CENTER2".to_string(),
                "." => self.tabs[i]
                    .scene
                    .session.document
                    .header
                    .current_linetype_name
                    .clone(),
                other => other.to_string(),
            };
            crate::io::linetypes::ensure_catalog_linetype(
                &mut self.tabs[i].scene.session.document,
                &linetype,
            );
            entity.common_mut().linetype = linetype;
            entity.common_mut().linetype_scale = settings.linetype_scale;
            let application = if center_mark {
                document::entities::CENTERMARK_XDATA_APPLICATION
            } else {
                document::entities::CENTERLINE_XDATA_APPLICATION
            };
            if !self.tabs[i].scene.session.document.app_ids.contains(application) {
                let mut app = document::tables::AppId::new(application);
                app.handle = self.tabs[i].scene.session.document.allocate_handle();
                let _ = self.tabs[i].scene.session.document.app_ids.add(app);
            }
        }
    }

    /// Give the object what an annotative style asks for; true when it needs a
    /// representation at the current scale.
    fn mark_annotative(&mut self, i: usize, entity: &mut document::EntityType) -> bool {
        let text_style_annotative = match &*entity {
            document::EntityType::Text(text) => crate::scene::annotative::text_style_is_annotative(
                &self.tabs[i].scene.session.document,
                &text.style,
            ),
            document::EntityType::MText(text) => {
                crate::scene::annotative::text_style_is_annotative(
                    &self.tabs[i].scene.session.document,
                    &text.style,
                )
            }
            document::EntityType::AttributeEntity(attribute) => {
                crate::scene::annotative::text_style_is_annotative(
                    &self.tabs[i].scene.session.document,
                    &attribute.text_style,
                )
            }
            document::EntityType::AttributeDefinition(attribute) => {
                crate::scene::annotative::text_style_is_annotative(
                    &self.tabs[i].scene.session.document,
                    &attribute.text_style,
                )
            }
            _ => false,
        };
        if text_style_annotative {
            match entity {
                document::EntityType::MText(text) => text.is_annotative = true,
                document::EntityType::AttributeEntity(attribute) => {
                    attribute.flags.annotative = true
                }
                document::EntityType::AttributeDefinition(attribute) => {
                    attribute.flags.annotative = true
                }
                _ => {}
            }
        }
        let needs_annotation_context =
            crate::scene::annotative::is_annotative(&self.tabs[i].scene.session.document, entity)
                || crate::scene::annotative::annotation_style_is_annotative(
                    &self.tabs[i].scene.session.document,
                    entity,
                );
        // A newly placed annotative block reference keeps the scale typed for
        // it on paper; the drawing stores its model size at the scale it is
        // placed at (as the reference application does: 0.1 for scale 1 at a
        // 1000/100 metre scale), and that scale's record copies it.
        if needs_annotation_context {
            if let document::EntityType::Insert(insert) = entity {
                if insert.common.xdictionary_handle.is_none() {
                    let model_per_paper = self.tabs[i]
                        .scene
                        .creation_annotation_scale_handle()
                        .and_then(|scale| {
                            match self.tabs[i].scene.session.document.objects.get(&scale) {
                                Some(document::objects::ObjectType::Scale(scale)) => {
                                    Some(scale.inverse_factor())
                                }
                                _ => None,
                            }
                        })
                        .filter(|factor| factor.is_finite() && *factor > 1.0e-12);
                    // About the insertion point, so its attributes follow.
                    if let Some(factor) = model_per_paper {
                        apply_insert_unit_scale(insert, factor);
                    }
                }
            }
        }
        needs_annotation_context
    }

    /// Add the object to the space on screen; a new viewport to its layout.
    fn place_entity(&mut self, i: usize, mut entity: document::EntityType) -> Option<Handle> {
        if matches!(&entity, document::EntityType::Viewport(_))
            && self.tabs[i].scene.session.current_layout != "Model"
        {
            // Assign a unique viewport ID (max existing id + 1, min 2).
            if let document::EntityType::Viewport(ref mut vp) = entity {
                vp.id = self.tabs[i].scene.next_viewport_id();
            }

            let layout = self.tabs[i].scene.session.current_layout.clone();
            match self.tabs[i]
                .scene
                .session.document
                .add_entity_to_layout(entity, &layout)
            {
                Ok(new_handle) => {
                    if self.tabs[i].scene.session.is_recording_undo() {
                        self.tabs[i].scene.record_undo_before(new_handle, None);
                    }
                    self.tabs[i].scene.auto_fit_viewport(new_handle);
                    // Adding a viewport straight onto the document layout
                    // bypasses Scene::add_entity; publish the exact new handle
                    // so only its border is tessellated.
                    self.tabs[i]
                        .scene
                        .bump_entities(&[(new_handle, crate::scene::ChangeKind::Added)]);
                    Some(new_handle)
                }
                Err(e) => {
                    self.command_line
                        .push_error(crate::tf!("Viewport could not be added: {e}").as_ref());
                    None
                }
            }
        } else {
            Some(self.tabs[i].scene.add_entity(entity))
        }
    }
}
