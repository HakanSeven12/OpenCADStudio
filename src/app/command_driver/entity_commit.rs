use super::*;
use crate::command::result::DocumentEdit;

impl OpenCADStudio {
    /// Commits one entity of the active command with its commit preferences:
    /// `preserve_style` keeps layer and appearance, the command's
    /// `preserve_commit_appearance` keeps appearance with the layer chosen by
    /// `preserve_layer`, otherwise the current properties are applied.
    fn commit_entity_for_command(
        &mut self,
        i: usize,
        entity: document::EntityType,
        preserve_style: bool,
        preserve_layer: bool,
    ) -> Option<Handle> {
        let keep_appearance = self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            command
                .commit_preferences()
                .is_some_and(|c| c.preserve_commit_appearance())
        });
        if preserve_style {
            self.commit_entity_handle_preserve_style(entity)
        } else if keep_appearance {
            self.commit_entity_handle_keep_appearance(entity, preserve_layer)
        } else if preserve_layer {
            self.commit_entity_handle_preserve_layer(entity)
        } else {
            self.commit_entity_handle(entity)
        }
    }

    pub(in crate::app) fn handle_commit_entity(
        &mut self,
        entity: document::EntityType,
        preserve_commit_layer: bool,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        let source_handle = entity.common().handle;
        if !source_handle.is_null()
            && self.tabs[i]
                .scene
                .session.document
                .get_entity(source_handle)
                .is_some()
            && self.reject_locked_edit(i, source_handle)
        {
            return Some(Task::none());
        }
        // A line/arc drawn by a repeating command advances the ARC_CONT
        // continuation anchor, so ending one run and launching another
        // keeps continuing from the last segment (mirrors the
        // CommitAndExit arm). Non-continuable repeats (point/ray)
        // leave the anchor untouched. (#327)
        if matches!(
            entity,
            document::EntityType::Line(_)
                | document::EntityType::Arc(_)
                | document::EntityType::LwPolyline(_)
                | document::EntityType::Polyline2D(_)
        ) {
            self.update_cont_anchor(&entity);
        }
        let label = self.history_label_from_active_cmd(i, "ENTITY");
        // Ordinary drawables, viewports and raster images use targeted
        // entity/object deltas. Block sentinels and novel layers retain
        // the structure snapshot fallback.
        let delta_safe = self.delta_add_safe(i, &entity);
        let pending = self.begin_undo(i, label, 1, delta_safe);
        let is_associative_dimension = matches!(
            crate::entities::dimension::as_dimension(&entity),
            Some(
                document::entities::Dimension::Linear(_)
                    | document::entities::Dimension::Aligned(_)
            )
        );
        let association_enabled = self.tabs[i].scene.session.document.header.dimension_associativity == 2;
        let committed = self.commit_entity_for_command(i, entity, false, preserve_commit_layer);
        if is_associative_dimension && association_enabled {
            if let Some(handle) = committed {
                let sources = self.infer_dimension_sources_guarded(i, handle);
                self.tabs[i]
                    .scene
                    .attach_dimension_association(handle, sources);
            }
        }
        if let Some(handle) = committed {
            self.apply_continuous_constraints(i, &[handle]);
            self.notify_entities_committed(i, &[handle]);
        }
        self.tabs[i].dirty = true;
        let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
        if let Some(p) = prompt {
            self.command_line.push_info(&p);
        }
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        None
    }

    pub(super) fn handle_commit_entities(
        &mut self,
        mut entities: Vec<document::EntityType>,
        preserve_commit_style: bool,
        preserve_commit_layer: bool,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        let locked_source = entities.iter().find_map(|entity| {
            let handle = entity.common().handle;
            (!handle.is_null()
                && self.tabs[i].scene.session.document.get_entity(handle).is_some()
                && self.tabs[i].scene.is_layer_locked(handle))
            .then_some(handle)
        });
        if let Some(handle) = locked_source {
            self.reject_locked_edit(i, handle);
            return Some(Task::none());
        }
        let label = self.history_label_from_active_cmd(i, "ENTITY");
        let symbol_names = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.nested_copy().and_then(|c| c.nested_copy_symbol_names()))
            .cloned();
        let delta_safe =
            symbol_names.is_none() && entities.iter().all(|entity| self.delta_add_safe(i, entity));
        let pending = self.begin_undo(i, label, entities.len(), delta_safe);
        if let Some(names) = symbol_names {
            let retained = self.tabs[i]
                .scene
                .session.document
                .localize_nested_copy_symbols(&mut entities, &names);
            if retained > 0 {
                self.command_line.push_info(&format!("{} copied object(s) retain imported style references whose dependencies cannot be localized.", retained));
            }
            self.refresh_layer_panel();
        }
        let mut committed = Vec::new();
        for entity in entities {
            let handle =
                self.commit_entity_for_command(i, entity, preserve_commit_style, preserve_commit_layer);
            committed.extend(handle);
        }
        self.apply_continuous_constraints(i, &committed);
        self.notify_entities_committed(i, &committed);
        self.tabs[i].dirty = true;
        self.tabs[i].scene.clear_preview_wire();
        let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
        if let Some(p) = prompt {
            self.command_line.push_info(&p);
        }
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        None
    }

    /// Hand the stored copies of freshly committed entities to the command
    /// that is still running.
    fn notify_entities_committed(&mut self, i: usize, handles: &[document::Handle]) {
        if self.tabs[i].active_cmd.is_none() {
            return;
        }
        let entities: Vec<document::EntityType> = handles
            .iter()
            .filter_map(|handle| self.tabs[i].scene.session.document.get_entity(*handle).cloned())
            .collect();
        if let Some(command) = self.tabs[i].active_cmd.as_mut() {
            if let Some(c) = command.document_feedback_mut() { c.on_entities_committed(&entities) }
        }
    }

    pub(super) fn handle_commit_entities_and_exit(
        &mut self,
        mut entities: Vec<document::EntityType>,
        preserve_commit_style: bool,
        preserve_commit_layer: bool,
    ) {
        let i = self.active_tab;
        let label = self.history_label_from_active_cmd(i, "ENTITY");
        let symbol_names = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.nested_copy().and_then(|c| c.nested_copy_symbol_names()))
            .cloned();
        let delta_safe =
            symbol_names.is_none() && entities.iter().all(|entity| self.delta_add_safe(i, entity));
        let pending = self.begin_undo(i, label, entities.len(), delta_safe);
        if let Some(names) = symbol_names {
            let retained = self.tabs[i]
                .scene
                .session.document
                .localize_nested_copy_symbols(&mut entities, &names);
            if retained > 0 {
                self.command_line.push_info(&format!("{} copied object(s) retain imported style references whose dependencies cannot be localized.", retained));
            }
            self.refresh_layer_panel();
        }
        let mut committed = Vec::new();
        for entity in entities {
            let handle =
                self.commit_entity_for_command(i, entity, preserve_commit_style, preserve_commit_layer);
            committed.extend(handle);
        }
        self.apply_continuous_constraints(i, &committed);
        self.tabs[i].dirty = true;
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
    }

    pub(super) fn handle_commit_and_exit(
        &mut self,
        mut entity: document::EntityType,
        preserve_commit_layer: bool,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        if let document::EntityType::MultiLeader(leader) = &mut entity {
            crate::entities::multileader_text::settle(
                leader,
                &self.tabs[i].scene.session.document,
            );
        }
        // XATTACH: the definition and its INSERT are created together
        // in one undo step.
        let xattach_request = self.tabs[i]
            .active_cmd
            .as_ref()
            .filter(|cmd| cmd.name() == "XATTACH")
            .and_then(|cmd| cmd.xref_attach().and_then(|c| c.xattach_request()));
        if let Some(request) = xattach_request {
            return Some(self.commit_xref_attach(i, request, entity));
        }
        let insert_block_name = match &entity {
            document::EntityType::Insert(ins) => Some(ins.block_name.clone()),
            _ => None,
        };
        // Record where this draw ended so ARC_CONT can continue from it
        // (before `entity` is moved into commit_entity).
        self.update_cont_anchor(&entity);
        // ATTDEF's height becomes the next text height (TEXTSIZE), as TEXT's does.
        if let document::EntityType::AttributeDefinition(attribute) = &entity {
            if self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|cmd| cmd.name().ends_with("ATTDEF"))
            {
                self.tabs[i].scene.session.document.header.text_height = attribute.height;
            }
        }
        // A field the committed text shows (FIELD, an ATTDEF Default from the
        // Field dialog) is attached once the entity has its handle; the field
        // objects are not part of the add delta, so the step is a snapshot.
        let text_field = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|cmd| cmd.text_editing().and_then(|c| c.text_field()));
        let label = self.history_label_from_active_cmd(i, "ENTITY");
        // A block reference whose attribute definitions carry fields gets
        // them copied onto its attributes (field objects: snapshot step).
        let attribute_fields = match &entity {
            document::EntityType::Insert(insert) if !insert.attributes.is_empty() => {
                crate::entities::field::block_has_attribute_fields(
                    &self.tabs[i].scene.session.document,
                    &insert.block_name,
                )
            }
            _ => false,
        };
        let delta_safe =
            text_field.is_none() && !attribute_fields && self.delta_add_safe(i, &entity);
        let field_value = match &entity {
            document::EntityType::MText(m) => m.value.clone(),
            document::EntityType::AttributeDefinition(a) => a.default_value.clone(),
            _ => String::new(),
        };
        let pending = self.begin_undo(i, label, 1, delta_safe);
        let is_associative_dimension = matches!(
            crate::entities::dimension::as_dimension(&entity),
            Some(
                document::entities::Dimension::Linear(_)
                    | document::entities::Dimension::Aligned(_)
            )
        );
        let association_enabled = self.tabs[i].scene.session.document.header.dimension_associativity == 2;
        let committed = self.commit_entity_for_command(i, entity, false, preserve_commit_layer);
        if is_associative_dimension && association_enabled {
            if let Some(handle) = committed {
                let sources = self.infer_dimension_sources_guarded(i, handle);
                self.tabs[i]
                    .scene
                    .attach_dimension_association(handle, sources);
            }
        }
        if let (Some(handle), Some(field)) = (committed, text_field) {
            crate::entities::field::set_text_field(
                &mut self.tabs[i].scene.session.document,
                handle,
                Some(field),
                &field_value,
            );
        }
        if let (Some(handle), true) = (committed, attribute_fields) {
            crate::entities::field::attach_attribute_fields(
                &mut self.tabs[i].scene.session.document,
                handle,
            );
            self.tabs[i]
                .scene
                .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
        }
        if let Some(handle) = committed {
            self.apply_continuous_constraints(i, &[handle]);
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        if let Some(name) = insert_block_name {
            self.record_block_insert(&name);
            self.ask_annotation_scale_after_insert(&name);
        }
        None
    }

    /// DIMUPT: with the style's text placed by hand, the pick that placed a
    /// linear, aligned or angular dimension line places its text there too,
    /// rather than at the style's spot on the line (#4880).
    fn place_dimension_text_at_pick(&self, i: usize, entity: &mut document::EntityType) {
        use document::entities::Dimension;
        let (Some(pick), document::EntityType::Dimension(dimension)) =
            (self.point_input.last_point, entity)
        else {
            return;
        };
        let lined = matches!(
            **dimension,
            Dimension::Linear(_)
                | Dimension::Aligned(_)
                | Dimension::Angular2Ln(_)
                | Dimension::Angular3Pt(_)
        );
        let by_hand = crate::entities::dimension::dimension_source_style(
            &self.tabs[i].scene.session.document,
            dimension,
        )
        .is_some_and(|style| style.dimupt);
        if !(lined && by_hand) {
            return;
        }
        let base = dimension.base_mut();
        let normal = (base.normal.x, base.normal.y, base.normal.z);
        let (x, y, z) =
            crate::entities::transform::wcs_point_to_ocs((pick.x, pick.y, pick.z), normal);
        base.text_middle_point = document::types::Vector3::new(x, y, z);
        base.text_user_positioned = true;
    }

    pub(super) fn handle_commit_dimension(&mut self, result: CmdResult) -> Option<Task<Message>> {
        let i = self.active_tab;
        let CmdResult::Edit(DocumentEdit::CommitDimension {
            mut entity,
            association,
            preserve_base_style,
            continue_command,
        }) = result
        else {
            unreachable!("router only routes the matching variant");
        };
        let label = self.history_label_from_active_cmd(i, "DIMENSION");
        let association_mode = self.tabs[i].scene.session.document.header.dimension_associativity;
        let single_source_dimension = matches!(
            crate::entities::dimension::as_dimension(&entity),
            Some(document::entities::Dimension::Ordinate(_))
        );
        // A dimension placed on the sheet but measuring model geometry
        // through a viewport carries the compensation as a negative
        // DIMLFAC override.
        if !preserve_base_style {
            crate::scene::creation_style::apply_current_creation_styles(
                &self.tabs[i].scene.session.document,
                &mut entity,
            );
            self.place_dimension_text_at_pick(i, &mut entity);
        }
        if !self.apply_viewport_dimension_measurement(i, &mut entity) {
            return Some(Task::none());
        }
        // Projected points cannot use direct paper-space source inference.
        // A source picked inside a block reference needs its INSERT path,
        // which only the acquired snaps carry.
        let association_allowed = self.dimension_association_allowed(i)
            && !self.accepted_snaps().iter().any(|snap| {
                snap.source
                    .as_ref()
                    .is_some_and(|source| !source.block_path.is_empty())
            });
        let inherited_dimension = if preserve_base_style {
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
        let mut committed = None;
        let pending =
            if association_mode == 0 {
                self.commit_exploded_dimension(i, label, entity, inherited_dimension)
            } else {
                let mut entity = entity;
                if !preserve_base_style {
                    crate::scene::creation_style::apply_drawing_dimdli(
                        &self.tabs[i].scene.session.document,
                        &mut entity,
                    );
                    crate::scene::creation_style::apply_dim_overrides(
                        &self.tabs[i].scene.session.document,
                        self.tabs[i].scene.annotation_edits.dim_overrides.as_ref(),
                        &mut entity,
                    );
                }
                let delta_safe = self.delta_add_safe(i, &entity);
                let pending = self.begin_undo(i, label, 1, delta_safe);
                if let Some(handle) =
                    self.commit_entity_handle_with_dimension_policy(entity, preserve_base_style)
                {
                    committed = Some(handle);
                    if association_mode == 2 && association_allowed {
                        self.associate_committed_dimension(i, handle, association, single_source_dimension);
                    } else if association_mode == 2 {
                        // Preserve the acquired viewport and source paths.
                        self.attach_viewport_dimension_association(i, handle);
                    }
                }
                pending
            };
        // What POWERDIM's dimension lies over steps aside, in the same undo step.
        let powered = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.dimension_input())
            .is_some_and(|input| input.is_power_dimension());
        if let (true, Some(handle)) = (powered, committed) {
            let step = self.current_dimdli(i);
            let scene = &mut self.tabs[i].scene;
            let overlapped = super::dim_edit::overlapping_dimensions(scene, handle);
            super::dim_edit::step_dimensions_aside(scene, handle, overlapped, step);
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].snap_result = None;
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        if let (true, Some(handle)) = (powered && continue_command, committed) {
            let tab = &mut self.tabs[i];
            if let Some(entity) = tab.scene.session.document.get_entity_arc(handle) {
                let lines = super::dim_edit::dimension_lines(&tab.scene, entity.common().owner_handle);
                if let Some(input) = tab.active_cmd.as_mut().and_then(|c| c.dimension_input_mut()) {
                    input.dimension_placed(handle, &entity, lines);
                }
            }
        }
        // The measuring snaps were kept for this commit; a command that goes on
        // (DIM) starts its next dimension without them.
        self.sync_dimension_snaps(i);
        // A dimension DIM placed over another asks what to do with them.
        let in_dim = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.name() == "DIM");
        if let (true, Some(handle)) = (continue_command && in_dim, committed) {
            if self.ask_about_overlap(i, handle) {
                return None;
            }
        }
        if continue_command {
            if let Some(command) = self.tabs[i].active_cmd.as_ref() {
                let (prompt, options) = (command.prompt(), command.options());
                self.command_line.push_info(&prompt);
                if powered {
                    self.command_line.set_step_options(options);
                }
            }
        } else {
            self.tabs[i].active_cmd = None;
            self.restore_pre_cmd_tangent();
        }
        None
    }

    /// Add the pieces of a dimension that keeps no object of its own
    /// (association off): on the dimension layer, in the current appearance,
    /// `inherited` being the layer and style it keeps from its base.
    fn commit_exploded_dimension(
        &mut self,
        i: usize,
        label: String,
        mut entity: document::EntityType,
        inherited: Option<(String, String)>,
    ) -> Option<crate::app::history::PendingDelta> {
        let layer = self.new_variable_layer(i, "DIMLAYER");
        if layer != "0" || entity.as_entity().layer().is_empty() {
            entity.as_entity_mut().set_layer(layer);
        }
        self.apply_current_appearance(i, &mut entity);
        crate::scene::creation_style::apply_current_creation_styles(
            &self.tabs[i].scene.session.document,
            &mut entity,
        );
        if let (Some((layer, style_name)), document::EntityType::Dimension(dimension)) =
            (inherited, &mut entity)
        {
            dimension.base_mut().common.layer = layer;
            dimension.base_mut().style_name = style_name;
        }
        let pieces = crate::modules::draw::modify::explode::explode_entity(
            &entity,
            &self.tabs[i].scene.session.document,
        );
        let delta_safe = pieces.iter().all(|piece| self.delta_add_safe(i, piece));
        let pending = self.begin_undo(i, label, pieces.len(), delta_safe);
        self.tabs[i].scene.add_entities(pieces);
        pending
    }

    /// Tie dimension `handle` to the objects it measures, given or found under
    /// its points.
    fn associate_committed_dimension(
        &mut self,
        i: usize,
        handle: Handle,
        association: crate::command::DimensionAssociationInput,
        single_source: bool,
    ) {
        let mut changes = vec![(handle, crate::scene::ChangeKind::Modified)];
        match association {
            crate::command::DimensionAssociationInput::Infer(source) => {
                let sources: Vec<_> = source.map_or_else(
                    || self.infer_dimension_sources_guarded(i, handle),
                    |source| {
                        if single_source {
                            vec![Some(source)]
                        } else {
                            vec![Some(source), Some(source)]
                        }
                    },
                );
                // A point snapped to a midpoint, a centre or a
                // crossing has no end point to infer from.
                let snaps = self.accepted_snaps().to_vec();
                let scene = &mut self.tabs[i].scene;
                if source.is_some()
                    || !scene.attach_snapped_dimension_association(
                        handle, &sources, &snaps,
                    )
                {
                    scene.attach_dimension_association(handle, sources.clone());
                }
                changes.extend(
                    sources
                        .into_iter()
                        .flatten()
                        .map(|source| (source, crate::scene::ChangeKind::Modified)),
                );
            }
            crate::command::DimensionAssociationInput::Explicit(sources) => {
                self.tabs[i]
                    .scene
                    .attach_dimension_association_sources(handle, sources.clone());
                changes.extend(sources.into_iter().flatten().map(|source| {
                    (source.handle, crate::scene::ChangeKind::Modified)
                }));
            }
        }
        changes.sort_by_key(|(handle, _)| handle.value());
        changes.dedup_by_key(|(handle, _)| handle.value());
        self.tabs[i].scene.bump_entities(&changes);
    }

    /// Ask what to do with the dimensions `handle` was placed over; `false`
    /// when there are none or the command does not ask.
    fn ask_about_overlap(&mut self, i: usize, handle: Handle) -> bool {
        let overlapped = super::dim_edit::overlapping_dimensions(&self.tabs[i].scene, handle);
        if !overlapped.is_empty() {
            let asked = self.tabs[i]
                .active_cmd
                .as_mut()
                .is_some_and(|command| command.dimension_input_mut().is_some_and(|c| c.ask_dim_overlap(handle, overlapped)));
            if asked {
                if let Some(command) = self.tabs[i].active_cmd.as_ref() {
                    let (prompt, options) = (command.prompt(), command.options());
                    self.command_line.push_info(&prompt);
                    self.command_line.set_step_options(options);
                }
                return true;
            }
        }
        false
    }

    pub(super) fn handle_commit_dimensions_and_exit(
        &mut self,
        dimensions: Vec<(
            document::EntityType,
            crate::command::DimensionAssociationInput,
        )>,
    ) {
        let i = self.active_tab;
        let association_mode = self.tabs[i].scene.session.document.header.dimension_associativity;
        let mut made = 0;
        let pending = if association_mode == 0 {
            let mut pieces = Vec::new();
            for (mut entity, _) in dimensions {
                let layer = self.new_variable_layer(i, "DIMLAYER");
                if layer != "0" || entity.as_entity().layer().is_empty() {
                    entity.as_entity_mut().set_layer(layer);
                }
                self.apply_current_appearance(i, &mut entity);
                crate::scene::creation_style::apply_current_creation_styles(
                    &self.tabs[i].scene.session.document,
                    &mut entity,
                );
                let exploded = crate::modules::draw::modify::explode::explode_entity(
                    &entity,
                    &self.tabs[i].scene.session.document,
                );
                if !exploded.is_empty() {
                    made += 1;
                }
                pieces.extend(exploded);
            }
            let delta_safe = pieces.iter().all(|piece| self.delta_add_safe(i, piece));
            let pending = self.begin_undo(i, "QDIM", pieces.len(), delta_safe);
            self.tabs[i].scene.add_entities(pieces);
            pending
        } else {
            let delta_safe = dimensions
                .iter()
                .all(|(entity, _)| self.delta_add_safe(i, entity));
            let pending = self.begin_undo(i, "QDIM", dimensions.len(), delta_safe);
            for (entity, association) in dimensions {
                let Some(handle) = self.commit_entity_handle(entity) else {
                    continue;
                };
                made += 1;
                if association_mode != 2 {
                    continue;
                }
                let sources = match association {
                    crate::command::DimensionAssociationInput::Infer(source) => source.map_or_else(
                        || {
                            self.infer_dimension_sources_guarded(i, handle)
                                .into_iter()
                                .map(|source| {
                                    source.map(crate::command::DimensionAssociationSource::inferred)
                                })
                                .collect()
                        },
                        |source| {
                            vec![Some(crate::command::DimensionAssociationSource::inferred(
                                source,
                            ))]
                        },
                    ),
                    crate::command::DimensionAssociationInput::Explicit(sources) => sources,
                };
                self.tabs[i]
                    .scene
                    .attach_dimension_association_sources(handle, sources.clone());
                let mut changes = vec![(handle, crate::scene::ChangeKind::Modified)];
                changes.extend(
                    sources
                        .into_iter()
                        .flatten()
                        .map(|source| (source.handle, crate::scene::ChangeKind::Modified)),
                );
                changes.sort_by_key(|(handle, _)| handle.value());
                changes.dedup_by_key(|(handle, _)| handle.value());
                self.tabs[i].scene.bump_entities(&changes);
            }
            pending
        };
        if made > 0 {
            self.tabs[i].dirty = true;
        }
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
        self.command_line
            .push_output(crate::tf!("QDIM  {made} dimensions created.").as_ref());
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
    }

    pub(super) fn handle_commit_solid(&mut self, result: CmdResult) {
        let i = self.active_tab;
        let CmdResult::Edit(DocumentEdit::CommitSolid {
            entity,
            solid,
            history,
            erase_source,
        }) = result
        else {
            unreachable!("router only routes the matching variant");
        };
        let label = self.history_label_from_active_cmd(i, "SOLID");
        let erase_source = erase_source.filter(|handle| {
            self.prefs.delete_objects != 0 && !self.tabs[i].scene.is_layer_locked(*handle)
        });
        let pending = self.begin_undo(i, label, 1 + usize::from(erase_source.is_some()), true);
        let handle = self.add_solid_model(entity, *solid, history);
        if !handle.is_null() {
            if let Some(source) = erase_source {
                self.tabs[i].scene.erase_entities(&[source]);
            }
            self.tabs[i].dirty = true;
            if let Some(pd) = pending {
                self.commit_undo_delta(i, pd);
            }
        }
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
    }

    pub(super) fn handle_commit_and_edit_text(
        &mut self,
        entity: document::EntityType,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        let annotative_mleader = matches!(
            &entity,
            document::EntityType::MultiLeader(ml) if ml.enable_annotation_scale
        );
        let label = self.history_label_from_active_cmd(i, "ENTITY");
        let delta_safe = self.delta_add_safe(i, &entity) && !annotative_mleader;
        let pending = self.begin_undo(i, label, 1, delta_safe);
        let handle = self.commit_entity_handle(entity);

        if annotative_mleader {
            let scale_handle = self.tabs[i].scene.creation_annotation_scale_handle();
            if let (Some(handle), Some(scale_handle)) = (handle, scale_handle) {
                crate::scene::annotative::create_annotation_context(
                    &mut self.tabs[i].scene.session.document,
                    handle,
                    scale_handle,
                );
                self.tabs[i]
                    .scene
                    .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
            }
        }

        self.tabs[i].dirty = true;
        // Commit while the command still runs, so the entity joins its run.
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        let run = self.tabs[i].history.command_run;
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
        self.ribbon.deactivate_tool();
        if let Some(h) = handle {
            return Some(self.begin_text_edit_in_run(h, run));
        }
        None
    }

    /// [`Self::begin_text_edit`] for an entity that the command of `run`
    /// made as it ended. The editor's text joins that run, so one UNDO takes
    /// back the entity and its text together.
    fn begin_text_edit_in_run(&mut self, handle: Handle, run: Option<u64>) -> Task<Message> {
        let task = self.begin_text_edit(handle);
        if let Some(editor) = self.mtext_editor.as_mut() {
            if editor.editing == Some(handle) {
                editor.joins_run = run;
            }
        }
        task
    }

    pub(super) fn handle_commit_many_and_edit_text(
        &mut self,
        entities: Vec<document::EntityType>,
        edit_index: usize,
        open_editor: bool,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        let label = self.history_label_from_active_cmd(i, "ENTITY");
        let delta_safe = entities.iter().all(|entity| self.delta_add_safe(i, entity));
        let pending = self.begin_undo(i, label, entities.len(), delta_safe);
        let mut edit_handle = None;
        let mut leader_handle = None;
        for (idx, entity) in entities.into_iter().enumerate() {
            let is_leader = matches!(entity, document::EntityType::Leader(_));
            let h = self.commit_entity_handle(entity);
            if idx == edit_index {
                edit_handle = h;
            }
            if is_leader {
                leader_handle = h;
            }
        }
        // Link the leader to its annotation so the pair edits as a unit
        // (double-click on the leader resolves to the text entity).
        if let (Some(lh), Some(ah)) = (leader_handle, edit_handle) {
            self.color_leader_text(i, lh, ah);
            self.tabs[i].scene.link_leader_annotation(lh, ah);
        }
        self.tabs[i].dirty = true;
        // Commit while the command still runs, so the entities join its run.
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        let run = self.tabs[i].history.command_run;
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
        self.ribbon.deactivate_tool();
        if open_editor {
            if let Some(h) = edit_handle {
                return Some(self.begin_text_edit_in_run(h, run));
            }
        }
        None
    }

    /// Gives a new leader's text the colour of its style's text (DIMCLRT), as
    /// a dimension's text has. ByBlock leaves the current colour.
    fn color_leader_text(&mut self, i: usize, leader: Handle, text: Handle) {
        use crate::entities::dim_override as dov;
        let document = &mut self.tabs[i].scene.session.document;
        let Some(document::EntityType::Leader(value)) = document.get_entity(leader) else {
            return;
        };
        let color = dov::color(&value.common.extended_data, dov::DIMCLRT)
            .or_else(|| {
                crate::entities::dimension::leader_source_style(document, &value.dimension_style)
                    .map(|style| {
                        crate::scene::creation_style::header_color(
                            style.dimclrt,
                            style.dimclrt_true_color,
                        )
                    })
            })
            .unwrap_or(document::types::Color::ByBlock);
        if color == document::types::Color::ByBlock {
            return;
        }
        if let Some(entity) = document.get_entity_mut(text) {
            let common = entity.common_mut();
            common.color = color;
            common.color_name = None;
            common.color_book_handle = None;
        }
    }

    pub(super) fn handle_create_block(
        &mut self,
        mut handles: Vec<Handle>,
        name: String,
        base: glam::DVec3,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        handles.retain(|handle| !self.tabs[i].scene.is_layer_locked(*handle));
        if handles.is_empty() {
            self.command_line
                .push_info(crate::t!("No editable objects selected.").as_ref());
            return Some(Task::none());
        }
        self.push_undo_snapshot(i, "BLOCK");
        let ucs = self.tabs[i].ucs_xform();
        let world_to_block = ucs.to_ucs_transform_at(base);
        let block_to_world = ucs.to_wcs_transform_at(base);
        match self.tabs[i].scene.create_block_from_entities(
            &handles,
            &name,
            &world_to_block,
            &block_to_world,
        ) {
            Ok(insert_handle) => {
                self.tabs[i].dirty = true;
                self.tabs[i].scene.session.deselect_all();
                if !insert_handle.is_null() {
                    self.tabs[i].scene.select_entity(insert_handle, false);
                }
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.command_line
                    .push_output(crate::tf!("Block \"{name}\" created.").as_ref());
                self.refresh_properties();
            }
            Err(err) => {
                self.discard_last_undo_entry(i);
                self.command_line.push_error(&err);
                let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
                if let Some(p) = prompt {
                    self.command_line.push_info(&p);
                }
            }
        }
        None
    }

    pub(super) fn handle_create_block_with_options(
        &mut self,
        mut options: Box<crate::scene::CreateBlockOptions>,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        // No objects at all defines an empty block; objects that were all on
        // locked layers define nothing.
        let picked = options.handles.len();
        options
            .handles
            .retain(|handle| !self.tabs[i].scene.is_layer_locked(*handle));
        if picked > 0 && options.handles.is_empty() {
            self.command_line
                .push_info(crate::t!("No editable objects selected.").as_ref());
            return Some(Task::none());
        }
        self.push_undo_snapshot(i, "BLOCK");
        let name = options.name.clone();
        let redefined = options.redefine
            && self.tabs[i]
                .scene
                .session.document
                .block_records
                .get(&name)
                .is_some();
        let fresh = !self.block_palette_stale();
        match self.tabs[i].scene.create_block_with_options(*options) {
            Ok(insert_handle) => {
                // Only this block's definition changed.
                self.note_block_changes(fresh, [&name]);
                self.tabs[i].dirty = true;
                self.tabs[i].scene.session.deselect_all();
                if !insert_handle.is_null() {
                    self.tabs[i].scene.select_entity(insert_handle, false);
                }
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                // A new definition is not reported; a redefinition is.
                if redefined {
                    self.command_line
                        .push_output(&format!("Block \"{name}\" redefined"));
                }
                self.refresh_properties();
                self.note_recent_block(&name);
                self.refresh_block_palette();
                // The Block Definition dialog asked to edit the new block.
                if self
                    .block_dialogs.block_definition_open_editor
                    .take()
                    .is_some_and(|wanted| wanted.eq_ignore_ascii_case(&name))
                {
                    return Some(self.dispatch_command(&format!("BEDIT_OPEN:{name}")));
                }
            }
            Err(err) => {
                self.discard_last_undo_entry(i);
                self.command_line.push_error(&err);
            }
        }
        None
    }

    /// A hatch whose settings reorder it is undone with its sort table: the
    /// draw order lives in an object, outside the entity delta. So does a
    /// layer that is made for the hatch.
    fn hatch_undo_delta_safe(&self, i: usize) -> bool {
        let layers = &self.tabs[i].scene.session.document.layers;
        if !layers.contains(&self.hatch_layer(i)) {
            return false;
        }
        self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_settings()))
            .is_none_or(|settings| settings.draw_order == 0)
    }

    /// The layer a hatch of the running command goes on (the Hatch panel's,
    /// else that of `hatch_layer`, made when it does not exist yet), and the
    /// panel's settings.
    fn hatch_commit_layer(
        &mut self,
        i: usize,
    ) -> (
        String,
        Option<crate::modules::draw::draw::hatch::HatchSettings>,
    ) {
        let settings = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_settings()));
        let layer = settings
            .as_ref()
            .and_then(|settings| settings.layer.clone())
            .filter(|layer| self.tabs[i].scene.session.document.layers.get(layer).is_some())
            .unwrap_or_else(|| self.hatch_layer(i));
        self.tabs[i].scene.ensure_layer(&layer);
        (layer, settings)
    }

    /// Add a hatch in the drawing's current colour, linetype and lineweight,
    /// as any new object; `inherited` is the colour and transparency of the
    /// hatch it was copied from.
    fn add_new_hatch(
        &mut self,
        i: usize,
        hatch: crate::scene::HatchModel,
        layer: &str,
        inherited: Option<(document::types::Color, document::types::Transparency)>,
    ) -> document::Handle {
        let mut entity = self.tabs[i].scene.hatch_entity(hatch, Some(layer), inherited);
        self.apply_current_appearance(i, &mut entity);
        if let Some((color, _)) = inherited {
            crate::scene::view::dispatch::apply_named_color(&mut entity, color, None);
        }
        self.tabs[i].scene.add_entity(entity)
    }

    /// What the Hatch panel sets on a new hatch entity once it exists:
    /// annotative, draw order, colour, transparency, background and a
    /// user-defined pattern. The GRADIENT command prints that its boundary
    /// associativity was removed.
    fn apply_hatch_commit_options(
        &mut self,
        i: usize,
        handle: document::Handle,
        settings: Option<&crate::modules::draw::draw::hatch::HatchSettings>,
    ) {
        use crate::modules::draw::draw::hatch::HatchFill;
        let Some(settings) = settings else {
            return;
        };
        let Some(document::EntityType::Hatch(mut hatch)) =
            self.tabs[i].scene.session.document.get_entity(handle).cloned()
        else {
            return;
        };
        // The GRADIENT command prints this; HATCH switched to a gradient
        // (on the panel or by -HATCH's Gradient option) does not.
        let gradient_command = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.name() == "GRADIENT");
        if gradient_command {
            self.command_line
                .push_output(&crate::tr!("hatch-cmd", "associativity-removed"));
        }
        if settings.annotative {
            crate::scene::annotative::set_entity_annotative(
                &mut self.tabs[i].scene.session.document,
                handle,
                true,
            );
            if let Some(scale) = self.tabs[i].scene.creation_annotation_scale_handle() {
                crate::scene::annotative::create_annotation_context(
                    &mut self.tabs[i].scene.session.document,
                    handle,
                    scale,
                );
            }
        }
        // HPDRAWORDER: back, front, behind or in front of the boundary.
        let boundary: Vec<document::Handle> = hatch
            .paths
            .iter()
            .flat_map(|path| path.boundary_handles.iter().copied())
            .filter(|h| *h != handle)
            .collect();
        let _ = match settings.draw_order {
            1 => self.apply_draw_order(i, &[handle], Some(false), None),
            2 => self.apply_draw_order(i, &[handle], Some(true), None),
            3 if !boundary.is_empty() => {
                self.apply_draw_order(i, &[handle], None, Some((false, &boundary)))
            }
            4 if !boundary.is_empty() => {
                self.apply_draw_order(i, &[handle], None, Some((true, &boundary)))
            }
            _ => None,
        };
        let user_double = match settings.fill {
            HatchFill::User { double, .. } => Some(double),
            _ => None,
        };
        if settings.color.is_none()
            && settings.transparency.is_none()
            && settings.background.is_none()
            && user_double.is_none()
        {
            return;
        }
        if let Some(color) = &settings.color {
            hatch.common.color = *color;
            hatch.common.color_name = None;
            hatch.common.color_book_handle = None;
        }
        if let Some(percent) = settings.transparency {
            hatch.common.transparency =
                document::types::Transparency::from_percent(f64::from(percent) / 100.0);
        }
        if let Some(background) = &settings.background {
            crate::entities::hatch::set_background_color(&mut hatch, background);
        }
        if let Some(double) = user_double {
            hatch.pattern_type = document::entities::HatchPatternType::UserDefined;
            hatch.is_double = double;
        }
        self.tabs[i]
            .scene
            .update_entity(document::EntityType::Hatch(hatch));
    }

    pub(super) fn handle_commit_hatch(&mut self, hatch: crate::scene::HatchModel) {
        let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
        let boundary_vertices = hatch.boundary.len();
        let i = self.active_tab;
        let label = self.history_label_from_active_cmd(i, "HATCH");
        let pending = self.begin_undo(i, label, 1, self.hatch_undo_delta_safe(i));
        let (layer, hatch_options) = self.hatch_commit_layer(i);
        let new_handle = self.add_new_hatch(i, hatch, &layer, None);
        self.apply_hatch_commit_options(i, new_handle, hatch_options.as_ref());
        if !new_handle.is_null() {
            self.tabs[i].scene.select_entity(new_handle, true);
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
        self.refresh_properties();
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        let commit_ms = crate::perf::elapsed_ms(perf_started);
        if commit_ms >= 1.0 {
            crate::perf_record!(
                "[perf] hatch-commit total={commit_ms:.1}ms boundary_vertices={boundary_vertices} source=direct",
            );
        }
    }

    pub(super) fn handle_commit_styled_hatch(
        &mut self,
        hatch: crate::scene::HatchModel,
        color: document::types::Color,
        transparency: document::types::Transparency,
    ) {
        let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
        let boundary_vertices = hatch.boundary.len();
        let i = self.active_tab;
        let label = self.history_label_from_active_cmd(i, "HATCH");
        let pending = self.begin_undo(i, label, 1, self.hatch_undo_delta_safe(i));
        let (layer, hatch_options) = self.hatch_commit_layer(i);
        let new_handle = self.add_new_hatch(i, hatch, &layer, Some((color, transparency)));
        self.apply_hatch_commit_options(i, new_handle, hatch_options.as_ref());
        if !new_handle.is_null() {
            self.tabs[i].scene.select_entity(new_handle, true);
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
        self.refresh_properties();
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        let commit_ms = crate::perf::elapsed_ms(perf_started);
        if commit_ms >= 1.0 {
            crate::perf_record!(
                "[perf] hatch-commit total={commit_ms:.1}ms boundary_vertices={boundary_vertices} source=styled",
            );
        }
    }

    pub(super) fn handle_commit_hatch_with_boundaries(
        &mut self,
        mut hatch: crate::scene::HatchModel,
        boundaries: Vec<document::EntityType>,
        entity_style: Option<(document::types::Color, document::types::Transparency)>,
    ) {
        let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
        let boundary_vertices = hatch.boundary.len();
        let boundary_count = boundaries.len();
        let i = self.active_tab;
        let label = self.history_label_from_active_cmd(i, "HATCH");
        let delta_safe = self.hatch_undo_delta_safe(i);
        let pending = self.begin_undo(i, label, boundaries.len() + 1, delta_safe);
        let mut sources = Vec::with_capacity(boundaries.len());
        for boundary in boundaries {
            let handles = self
                .commit_entity_handle(boundary)
                .into_iter()
                .collect::<Vec<_>>();
            sources.push(handles);
        }
        if let Some(paths) = hatch.boundary_paths.as_mut() {
            for (path, handles) in std::sync::Arc::make_mut(paths).iter_mut().zip(&sources) {
                path.boundary_handles = handles.clone();
                path.flags.set_external(!handles.is_empty());
            }
        }
        hatch.boundary_sources = Some(std::sync::Arc::new(sources));
        let (layer, hatch_options) = self.hatch_commit_layer(i);
        let new_handle = self.add_new_hatch(i, hatch, &layer, entity_style);
        self.apply_hatch_commit_options(i, new_handle, hatch_options.as_ref());
        if !new_handle.is_null() {
            self.tabs[i].scene.select_entity(new_handle, true);
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
        self.refresh_properties();
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        let commit_ms = crate::perf::elapsed_ms(perf_started);
        if commit_ms >= 1.0 {
            crate::perf_record!(
                "[perf] hatch-commit total={commit_ms:.1}ms boundary_vertices={boundary_vertices} source_boundaries={boundary_count} linked=true",
            );
        }
    }

    /// Commit a drawn HATCH boundary; the command stays at its prompt.
    pub(super) fn handle_commit_hatch_continue(
        &mut self,
        hatch: crate::scene::HatchModel,
        entity_style: Option<(document::types::Color, document::types::Transparency)>,
        message: String,
    ) {
        let i = self.active_tab;
        let label = self.history_label_from_active_cmd(i, "HATCH");
        let pending = self.begin_undo(i, label, 1, self.hatch_undo_delta_safe(i));
        let (layer, hatch_options) = self.hatch_commit_layer(i);
        let new_handle = self.add_new_hatch(i, hatch, &layer, entity_style);
        self.apply_hatch_commit_options(i, new_handle, hatch_options.as_ref());
        self.tabs[i].dirty = true;
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        self.handle_report_measurement(message);
    }

    pub(super) fn handle_commit_hatches(
        &mut self,
        hatches: Vec<crate::scene::HatchModel>,
        entity_style: Option<(document::types::Color, document::types::Transparency)>,
    ) {
        let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
        let hatch_count = hatches.len();
        let boundary_vertices = if crate::perf::enabled() {
            hatches
                .iter()
                .map(|hatch| hatch.boundary.len())
                .sum::<usize>()
        } else {
            0
        };
        let i = self.active_tab;
        let label = self.history_label_from_active_cmd(i, "HATCH");
        let pending = self.begin_undo(i, label, hatches.len(), self.hatch_undo_delta_safe(i));
        let (layer, hatch_options) = self.hatch_commit_layer(i);
        for hatch in hatches {
            let new_handle = self.add_new_hatch(i, hatch, &layer, entity_style);
            self.apply_hatch_commit_options(i, new_handle, hatch_options.as_ref());
            if !new_handle.is_null() {
                self.tabs[i].scene.select_entity(new_handle, true);
            }
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
        self.refresh_properties();
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        let commit_ms = crate::perf::elapsed_ms(perf_started);
        if commit_ms >= 1.0 {
            crate::perf_record!(
                "[perf] hatch-commit total={commit_ms:.1}ms hatches={hatch_count} boundary_vertices={boundary_vertices} source=batch",
            );
        }
    }

    pub(super) fn handle_update_entity_and_finish(
        &mut self,
        handle: Handle,
        mut entity: document::EntityType,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        if self.reject_locked_edit(i, handle) {
            self.tabs[i].active_cmd = None;
            return Some(Task::none());
        }
        let label = self.history_label_from_active_cmd(i, "EDIT");
        self.push_undo_snapshot(i, label);
        let dimension_before = match self.tabs[i].scene.session.document.get_entity(handle) {
            Some(document::EntityType::Dimension(before)) => Some(before.clone()),
            _ => None,
        };
        // The updated object's xdata applications must be registered, as
        // for a new object.
        let apps: Vec<String> = entity
            .common()
            .extended_data
            .records()
            .iter()
            .map(|record| record.application_name.clone())
            .collect();
        for app in &apps {
            self.tabs[i].scene.session.ensure_app_id(app);
        }
        let document = &self.tabs[i].scene.session.document;
        if let (
            Some(document::EntityType::MultiLeader(was)),
            document::EntityType::MultiLeader(label),
        ) = (document.get_entity(handle), &mut entity)
        {
            crate::entities::multileader_text::follow_leaders(was, label, document);
        }
        if let Some(current) = self.tabs[i].scene.session.document.get_entity_mut(handle) {
            *current = entity;
            if let Some(before) = dimension_before {
                self.tabs[i].scene.invalidate_dim_block_recorded(handle);
                // An annotative dimension is drawn from the place its scale
                // keeps, not from the object's own (#5796).
                self.tabs[i].scene.sync_displayed_dimension_edit(handle, &before);
            }
            self.tabs[i]
                .scene
                .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
            self.tabs[i].dirty = true;
        } else {
            self.command_line
                .push_error(crate::t!("The selected object is no longer available.").as_ref());
        }
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.refresh_properties();
        None
    }

    pub(super) fn handle_reassociate_center_mark(
        &mut self,
        target: Handle,
        source: Handle,
        point: glam::DVec3,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        if self.reject_locked_edit(i, target) {
            return Some(Task::none());
        }
        self.push_undo_snapshot(i, "CENTERREASSOCIATE");
        if self.tabs[i]
            .scene
            .reassociate_center_mark(target, source, point)
        {
            self.tabs[i].dirty = true;
        } else {
            self.command_line.push_error(
                crate::t!("CENTERREASSOCIATE: the selected source is not circular.").as_ref(),
            );
        }
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.refresh_properties();
        None
    }

    pub(super) fn handle_reassociate_center_line(
        &mut self,
        target: Handle,
        first: (Handle, glam::DVec3),
        second: (Handle, glam::DVec3),
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        if self.reject_locked_edit(i, target) {
            return Some(Task::none());
        }
        self.push_undo_snapshot(i, "CENTERREASSOCIATE");
        if self.tabs[i]
            .scene
            .reassociate_centerline(target, first, second)
        {
            self.tabs[i].dirty = true;
        } else {
            self.command_line
                .push_error(&crate::tr!("center-cmd", "line-same"));
        }
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.refresh_properties();
        None
    }

    pub(super) fn handle_attreq_needed(&mut self, block_name: String) -> Option<Task<Message>> {
        let i = self.active_tab;
        // When active space is a block editor session (BEDIT), refuse inserting
        // any block that would create a circular nesting dependency.
        if self.refuse_circular_insert(i, &block_name) {
            return None;
        }
        {
            let tab = &mut self.tabs[i];
            if let Some(cmd) = tab.active_cmd.as_mut() {
                if let Some(c) = cmd.attribute_request_mut() { c.attreq_set_document(&tab.scene.session.document) }
            }
        }
        // Collect the full AttributeDefinitions owned by this block
        // record so each created attribute keeps its geometry (#255).
        let mut attdefs: Vec<document::entities::AttributeDefinition> = {
            let doc = &self.tabs[i].scene.session.document;
            if let Some(br) = doc.block_records.get(&block_name) {
                br.entity_handles
                    .iter()
                    .filter_map(|&h| {
                        if let Some(document::EntityType::AttributeDefinition(ad)) =
                            doc.get_entity(h)
                        {
                            Some(ad.as_ref().clone())
                        } else {
                            None
                        }
                    })
                    .collect()
            } else {
                vec![]
            }
        };

        // ATTREQ 0: attributes take their defaults without prompting.
        if !self.tabs[i].scene.session.document.header.attribute_request {
            for attdef in &mut attdefs {
                attdef.flags.preset = true;
            }
        }
        if attdefs.is_empty() {
            // No attribute definitions — commit the INSERT directly.
            let entity = self.tabs[i]
                .active_cmd
                .as_mut()
                .and_then(|c| c.attribute_request_mut().and_then(|c| c.attreq_take_insert()));
            // A leader's block content ends its command like any other leader.
            if let Some(entity) = entity
                .as_ref()
                .filter(|entity| !matches!(entity, document::EntityType::Insert(_)))
            {
                return Some(self.apply_cmd_result(CmdResult::Edit(DocumentEdit::CommitAndExit(entity.clone()))));
            }
            if entity.is_none() {
                // The command goes on (a leader's arrowhead is still to come).
                let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
                if let Some(p) = prompt {
                    self.command_line.push_info(&p);
                }
            }
            if let Some(entity) = entity {
                self.commit_plain_insert(i, entity);
            }
        } else {
            // Attributes are placed through the same base-point convention as
            // the render path, so hand the command the definition's base point.
            let block_base = crate::scene::render_graph::block_base_point(
                &self.tabs[i].scene.session.document,
                &block_name,
            );
            if let Some(cmd) = self.tabs[i].active_cmd.as_mut() {
                if let Some(c) = cmd.attribute_request_mut() { c.attreq_set_block_base(block_base) }
            }
            // A control client answers the attribute prompts itself; a form
            // would sit over the command it feeds.
            let asks = self.tabs[i].scene.session.document.header.attribute_dialog
                && !self.control_owns_command(i)
                && attdefs
                    .iter()
                    .any(|ad| !ad.flags.constant && !ad.flags.preset);
            let askable: Vec<document::entities::AttributeDefinition> = if asks {
                attdefs
                    .iter()
                    .filter(|ad| !ad.flags.constant && !ad.flags.preset)
                    .cloned()
                    .collect()
            } else {
                Vec::new()
            };
            let completed = self.tabs[i]
                .active_cmd
                .as_mut()
                .and_then(|cmd| cmd.attribute_request_mut().and_then(|c| c.attreq_set_attdefs(attdefs)));
            if let Some(entity) = completed {
                if let document::EntityType::Insert(ins) = &entity {
                    let name = ins.block_name.clone();
                    self.record_block_insert(&name);
                }
                let keep = self.tabs[i]
                    .active_cmd
                    .as_ref()
                    .is_some_and(|c| c.attribute_request().is_some_and(|c| c.attreq_continue()));
                return Some(self.apply_cmd_result(if keep {
                    CmdResult::Edit(DocumentEdit::CommitEntity(entity))
                } else {
                    CmdResult::Edit(DocumentEdit::CommitAndExit(entity))
                }));
            }
            if asks {
                self.open_insert_attr_dialog(&block_name, &askable);
                return None;
            }
            if let Some(heading) = self.tabs[i]
                .active_cmd
                .as_ref()
                .and_then(|c| c.prompt_heading())
            {
                self.command_line.push_info(&heading);
            }
            let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
            if let Some(p) = prompt {
                self.command_line.push_info(&p);
            }
        }
        None
    }

    /// Refuse to insert `block_name` into the block being edited when that
    /// block would then hold itself.
    fn refuse_circular_insert(&mut self, i: usize, block_name: &str) -> bool {
        if let Some(edit_handle) = self.tabs[i].scene.block_edit.block_edit_block {
            let container_name = self.tabs[i]
                .scene
                .session.document
                .block_records
                .iter()
                .find(|br| br.handle == edit_handle)
                .map(|br| br.name.clone());
            if let Some(container) = container_name {
                if crate::scene::block_service::would_create_cycle(
                    &self.tabs[i].scene.session.document,
                    &container,
                    block_name,
                ) {
                    self.command_line.push_error(
                        &crate::scene::block_service::circular_dependency_error(
                            &container,
                            block_name,
                        ),
                    );
                    self.tabs[i].active_cmd = None;
                    self.tabs[i].snap_result = None;
                    self.tabs[i].scene.clear_preview_wire();
                    return true;
                }
            }
        }
        false
    }

    /// Add an insertion that has no attributes; a repeating one keeps its
    /// command for the next block.
    fn commit_plain_insert(&mut self, i: usize, entity: document::EntityType) {
        let insert_name = match &entity {
            document::EntityType::Insert(ins) => Some(ins.block_name.clone()),
            _ => None,
        };
        let label = self.history_label_from_active_cmd(i, "INSERT");
        let delta_safe = self.delta_add_safe(i, &entity);
        let pending = self.begin_undo(i, label, 1, delta_safe);
        self.commit_entity(entity);
        self.tabs[i].dirty = true;
        self.tabs[i].scene.clear_preview_wire();
        // A repeating insertion keeps its command for the next block.
        let keep = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|c| c.attribute_request().is_some_and(|c| c.attreq_continue()));
        if keep {
            let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
            if let Some(p) = prompt {
                self.command_line.push_info(&p);
            }
        } else {
            self.tabs[i].active_cmd = None;
        }
        self.tabs[i].snap_result = None;
        if let Some(n) = insert_name {
            self.record_block_insert(&n);
        }
        self.restore_pre_cmd_tangent();
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
    }

    pub(super) fn handle_commit_live_entity(&mut self, entity: document::EntityType) {
        let i = self.active_tab;
        let label = self.history_label_from_active_cmd(i, "ENTITY");
        let delta_safe = self.delta_add_safe(i, &entity);
        let pending = self.begin_undo(i, label, 1, delta_safe);
        let handle = self.commit_entity_handle(entity);
        self.tabs[i].dirty = true;
        self.tabs[i].scene.clear_preview_wire();
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        if let Some(h) = handle {
            // Keep the live document Arc unique while later vertices
            // replace the geometry in place. The final Arc is captured
            // by UpdateLiveEntity when the command completes.
            self.defer_live_entity_history_after(i, h);
            if let Some(cmd) = self.tabs[i].active_cmd.as_mut() {
                if let Some(c) = cmd.document_feedback_mut() { c.set_live_handle(h) }
            }
        }
        let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
        if let Some(p) = prompt {
            self.command_line.push_info(&p);
        }
    }

    pub(super) fn handle_update_live_entity(
        &mut self,
        handle: Handle,
        entity: document::EntityType,
        finish: bool,
    ) {
        let i = self.active_tab;
        let tracks_draw_anchor = matches!(
            &entity,
            document::EntityType::Line(_)
                | document::EntityType::Arc(_)
                | document::EntityType::LwPolyline(_)
                | document::EntityType::Polyline(_)
                | document::EntityType::Polyline2D(_)
                | document::EntityType::Polyline3D(_)
        );
        // Replace the live entity's geometry in place, preserving its
        // handle and layer (the fresh entity from the command carries
        // defaults — a NULL handle would desync it from the document
        // map key and drop it from rendering / hit-test). No undo
        // snapshot — the create already pushed one, so the whole object
        // reverts as a unit.
        if let Some(old) = self.tabs[i].scene.session.document.get_entity_mut(handle) {
            // The initial live commit assigns the handle, owning block,
            // current layer and common display properties.  Geometry
            // refreshes must retain all of that identity; replacing only
            // the handle and layer reset owner_handle to NULL and made
            // the completed entity unavailable to scoped operations such
            // as parametric constraints.
            let common = old.common().clone();
            let mut new = entity;
            *new.common_mut() = common;
            *old = new;
            self.tabs[i]
                .scene
                .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
            self.tabs[i].dirty = true;
        }
        if tracks_draw_anchor {
            self.tabs[i].last_draw_anchor = Some(handle);
        }
        if finish {
            self.finish_live_entity_history(i, handle);
            self.tabs[i].scene.clear_preview_wire();
            self.tabs[i].active_cmd = None;
            self.tabs[i].snap_result = None;
            self.restore_pre_cmd_tangent();
        } else {
            let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
            if let Some(p) = prompt {
                self.command_line.push_info(&p);
            }
        }
    }

    pub(super) fn handle_finalize_live_entity(&mut self, handle: Handle) {
        let i = self.active_tab;
        // The live geometry already matches the command's committed
        // vertices. Close the deferred history image and UI state
        // without publishing a redundant Modified delta.
        self.finish_live_entity_history(i, handle);
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
    }

    pub(super) fn handle_remove_live_entity(&mut self, handle: Handle) {
        let i = self.active_tab;
        // The command backed off below a valid entity (PLINE Undo at
        // one remaining vertex): take the live entity out of the
        // document, drop its provisional history entry and keep
        // prompting. A later second point creates one fresh entry.
        self.tabs[i].scene.erase_entities(&[handle]);
        if self.tabs[i]
            .last_draw_anchor
            .is_some_and(|anchor_handle| anchor_handle == handle)
        {
            self.tabs[i].last_draw_anchor = None;
        }
        self.discard_last_undo_entry(i);
        self.tabs[i].dirty = true;
        let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
        if let Some(p) = prompt {
            self.command_line.push_info(&p);
        }
    }
}

#[cfg(test)]
mod hatch_current_appearance_tests {
    use crate::app::OpenCADStudio;
    use crate::command::StepInput;
    use document::types::Color;

    fn app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        for line in ["CIRCLE 0,0 5", "CIRCLE 20,0 5", "COLOR 1", "CELWEIGHT 50"] {
            let _ = app.run_command_line(line);
        }
        app
    }

    fn last_hatch(app: &OpenCADStudio) -> document::entities::EntityCommon {
        let document = &app.tabs[app.active_tab].scene.session.document;
        document
            .entities()
            .filter(|entity| matches!(entity, document::EntityType::Hatch(_)))
            .max_by_key(|entity| entity.common().handle.value())
            .expect("a hatch")
            .common()
            .clone()
    }

    /// A hatch came out in the colour and lineweight of its layer, whatever
    /// the current ones were.
    #[test]
    fn a_new_hatch_takes_the_current_colour_and_lineweight() {
        let mut app = app();
        let _ = app.run_command_line("-HATCH P S 1,1");
        let _ = app.feed_command(StepInput::Enter);
        let hatch = last_hatch(&app);
        assert_eq!(hatch.color, Color::Index(1));
        assert_eq!(hatch.line_weight.value(), 50);
    }

    /// A colour set on the Hatch panel goes before the current one.
    #[test]
    fn the_panel_colour_goes_before_the_current_one() {
        let mut app = app();
        let i = app.active_tab;
        let _ = app.dispatch_command("HATCH");
        let command = app.tabs[i].active_cmd.as_mut().expect("HATCH runs");
        let mut settings =
            command.hatch_panel().and_then(|c| c.hatch_settings()).expect("panel settings");
        settings.color = Some(Color::Index(3));
        command.hatch_panel_mut().expect("HATCH has a panel").set_hatch_settings(settings);
        let _ = app.feed_command(StepInput::Point(glam::DVec3::new(21.0, 1.0, 0.0)));
        if app.tabs[i].active_cmd.is_some() {
            let _ = app.feed_command(StepInput::Enter);
        }
        assert_eq!(last_hatch(&app).color, Color::Index(3));
    }
}

#[cfg(test)]
mod hatch_transparency_tests {
    use crate::app::OpenCADStudio;
    use crate::command::StepInput;
    use document::types::{Transparency, Vector2};
    use glam::DVec3;

    /// The Hatch panel's transparency is a percent (0–90). A new hatch made
    /// with 50 on the panel is half transparent; before, every non-zero
    /// percent was taken as a 0..1 fraction and the hatch came out fully
    /// transparent (invisible).
    #[test]
    fn a_new_hatch_takes_the_panel_transparency_percent() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut square = document::entities::LwPolyline::from_points(vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(10.0, 0.0),
            Vector2::new(10.0, 10.0),
            Vector2::new(0.0, 10.0),
        ]);
        square.is_closed = true;
        let _ = app.tabs[i]
            .scene
            .add_entity(document::EntityType::LwPolyline(square));

        let _ = app.dispatch_command("HATCH");
        let command = app.tabs[i].active_cmd.as_mut().expect("HATCH runs");
        let mut settings = command.hatch_panel().and_then(|c| c.hatch_settings()).expect("HATCH has panel settings");
        settings.transparency = Some(50);
        command.hatch_panel_mut().expect("HATCH has a panel").set_hatch_settings(settings);
        let _ = app.feed_command(StepInput::Point(DVec3::new(5.0, 5.0, 0.0)));
        if app.tabs[i].active_cmd.is_some() {
            let _ = app.feed_command(StepInput::Enter);
        }

        let hatch = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Hatch(hatch) => Some(hatch.clone()),
                _ => None,
            })
            .expect("HATCH made a hatch");
        assert_eq!(hatch.common.transparency, Transparency::from_percent(0.5));
    }
}
