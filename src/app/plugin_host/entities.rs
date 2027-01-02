// Entity CRUD, transactions, rollback, selection and XDATA.

use super::*;

/// Why a file that a plugin names is not opened: a plugin's path can come from
/// a drawing, so its server needs the user's permission as a drawing's does.
pub(super) fn server_refusal(file: &str) -> String {
    let names = crate::servers::server_of(file).unwrap_or_default();
    crate::tf!("Files on {names} were not loaded: the server is not allowed.").into_owned()
}

/// The size of an image file in pixels. A format the image crate does not read
/// (ECW, a plugin's own) takes it from the region decoder that draws it.
pub(crate) fn image_pixels(file: &str) -> Result<(u32, u32), String> {
    if !crate::servers::allowed(file) {
        return Err(server_refusal(file));
    }
    match image::image_dimensions(file) {
        Ok(size) => Ok(size),
        Err(error) => ocs_model::media::region_decoder::region_decoder(file)
            .map(|(_, info)| (info.width, info.height))
            .ok_or_else(|| format!("cannot read image {file:?}: {error}")),
    }
}

/// The pattern lines of a scripted hatch that only names its pattern. Done
/// before an edit is validated: the checks ask for lines.
pub(super) fn fill_scripted_hatch(entity: &mut EntityType) -> Result<(), String> {
    match entity {
        EntityType::Hatch(hatch) => crate::entities::hatch::normalize_scripted_hatch(hatch),
        _ => Ok(()),
    }
}

impl<'a> HostSession<'a> {
    /// Recompute host-derived state for entities a script created or edited.
    fn normalize_scripted_entity(
        &self,
        old: Option<&EntityType>,
        entity: &mut EntityType,
    ) -> Result<(), String> {
        if let EntityType::Dimension(dimension) = entity {
            crate::entities::dimension::normalize_scripted_dimension(dimension);
        }
        // The start of a justified text goes along now, not when the undo step
        // closes: the plugin reads the drawing back before that.
        let nested = match entity {
            EntityType::AttributeEntity(a) if old.is_none() => {
                match self.document().get_entity(a.common.owner_handle) {
                    Some(EntityType::Insert(insert)) => insert
                        .attributes
                        .iter()
                        .find(|b| b.common.handle == a.common.handle)
                        .cloned()
                        .map(|v| EntityType::AttributeEntity(Box::new(v))),
                    _ => None,
                }
            }
            _ => None,
        };
        let before = old.or(nested.as_ref());
        crate::entities::text_start::follow_edit(self.document(), before, entity);
        if let EntityType::Viewport(viewport) = entity {
            // A viewport needs an id unique in its layout and at least 2 (id 1
            // is the never-drawn sheet viewport, and a lone id 0 can be taken for
            // it), and its scale follows its paper height and model view height;
            // both are what the MVIEW command sets.
            if old.is_none() {
                let owner = viewport.common.owner_handle;
                let highest = self
                    .document()
                    .entities()
                    .filter_map(|e| match e {
                        EntityType::Viewport(other) if other.common.owner_handle == owner => {
                            Some(other.id)
                        }
                        _ => None,
                    })
                    .max()
                    .unwrap_or(1);
                viewport.id = (highest + 1).max(2);
            }
            viewport.custom_scale = viewport.height / viewport.view_height;
        }
        if let EntityType::Ole2Frame(frame) = entity {
            // Scripts set the upper-left and lower-right corners; the frame
            // header keeps the other two, and other programs place the
            // picture from all four (#4641). A frame whose corners did not
            // change keeps its header as read.
            let unchanged = matches!(old, Some(EntityType::Ole2Frame(previous))
                if previous.upper_left_corner == frame.upper_left_corner
                    && previous.lower_right_corner == frame.lower_right_corner);
            if !unchanged {
                crate::entities::ole2frame::square_header_corners(frame);
            }
        }
        if let EntityType::SectionSymbol(symbol) = entity {
            // `points` is the canonical geometry: the point counts follow it
            // (they equal the point count in every verified export) and the
            // end, tick and label projections are refreshed from it. A symbol
            // whose points did not change is left exactly as it was read.
            let unchanged = matches!(old, Some(EntityType::SectionSymbol(previous)) if previous.points == symbol.points);
            if !unchanged {
                let count = i32::try_from(symbol.points.len()).unwrap_or(i32::MAX);
                symbol.raw_point_count_90 = count;
                symbol.raw_point_record_count = count;
                symbol.sync_display_fields();
            }
        }
        if let EntityType::Spline(spline) = entity {
            // The DXF writer emits weights only for a rational spline, so the
            // flag must follow the weights a script sets.
            spline.flags.rational = !spline.weights.is_empty();
        }
        if let EntityType::Helix(new) = entity {
            let old = match old {
                Some(EntityType::Helix(old)) => Some(&**old),
                _ => None,
            };
            crate::entities::helix::normalize_scripted_helix(old, new)?;
        }
        if let EntityType::Table(new) = entity {
            let old = match old {
                Some(EntityType::Table(old)) => Some(&**old),
                _ => None,
            };
            crate::entities::table::normalize_scripted_table(old, new);
        }
        if let EntityType::MLine(new) = entity {
            let old = match old {
                Some(EntityType::MLine(old)) => Some(old),
                _ => None,
            };
            crate::entities::mline::normalize_scripted_mline(old.map(|v| &**v), new, self.document())?;
        }
        Ok(())
    }

    /// A scripted RasterImage names a file; the host creates the image
    /// definition object it needs (pixel size read from the file) and links it.
    fn prepare_scripted_raster_image(&mut self, entity: &mut EntityType) -> Result<(), String> {
        let EntityType::RasterImage(image) = entity else {
            return Ok(());
        };
        if image
            .definition_handle
            .is_some_and(|handle| !handle.is_null())
        {
            return Ok(());
        }
        let (width, height) = image_pixels(&image.file_path)?;
        // One definition per file, as AutoCAD keeps it: reuse an existing one.
        let existing = self
            .document()
            .objects
            .iter()
            .find_map(|(handle, object)| match object {
                document::objects::ObjectType::ImageDefinition(definition)
                    if definition.file_name == image.file_path =>
                {
                    Some(*handle)
                }
                _ => None,
            });
        let handle = match existing {
            Some(handle) => handle,
            None => {
                let handle = self.document_mut().allocate_handle();
                let mut definition = document::objects::ImageDefinition::with_dimensions(
                    image.file_path.clone(),
                    width,
                    height,
                );
                definition.handle = handle;
                definition.is_loaded = true;
                if let Some(dictionary) =
                    crate::app::command_driver::clipboard::register_image_definition(
                        self.document_mut(),
                        handle,
                        &image.file_path,
                    )
                {
                    definition.owner = dictionary;
                }
                self.document_mut().objects.insert(
                    handle,
                    document::objects::ObjectType::ImageDefinition(definition),
                );
                handle
            }
        };
        image.definition_handle = Some(handle);
        // `size` is the image's pixel size, and an untouched clip boundary
        // covers the whole image, so both follow the file.
        let untouched_clip = image.clip_boundary
            == document::entities::ClipBoundary::full_image(image.size.x, image.size.y);
        image.size = document::types::Vector2::new(f64::from(width), f64::from(height));
        if untouched_clip {
            image.clip_boundary =
                document::entities::ClipBoundary::full_image(f64::from(width), f64::from(height));
        }
        Ok(())
    }

    /// True when `entity` (not yet in the document) targets a locked layer.
    /// Additions apply the same lock refusal as stamps and edits (P1-10).
    pub(super) fn new_entity_layer_locked(&self, entity: &EntityType) -> bool {
        self.app.tabs[self.tab]
            .scene
            .session.document
            .layers
            .get(&entity.common().layer)
            .is_some_and(|layer| layer.is_locked())
    }

    /// An entity owned by model space goes there, whatever layout is
    /// current; one without an owner goes to the current space.
    pub fn add_entity(&mut self, entity: EntityType) -> Handle {
        let owner = entity.common().owner_handle;
        let model_space = !owner.is_null() && owner == self.app.tabs[self.tab].scene.model_space_block_handle();
        self.add_entity_in(entity, model_space)
    }

    /// [`Self::add_entity`], with `model_space` into model space whatever
    /// layout is current.
    pub(super) fn add_entity_in(&mut self, mut entity: EntityType, model_space: bool) -> Handle {
        if self.prepare_scripted_raster_image(&mut entity).is_err() {
            return Handle::NULL;
        }
        let epoch = self.document_epoch();
        if fill_scripted_hatch(&mut entity).is_err()
            || self.normalize_scripted_entity(None, &mut entity).is_err()
        {
            return Handle::NULL;
        }
        if let EntityType::AttributeEntity(mut attribute) = entity {
            let owner = attribute.common.owner_handle;
            let Some(EntityType::Insert(mut insert)) = self.document().get_entity(owner).cloned()
            else {
                return Handle::NULL;
            };
            if attribute.common.handle.is_null() {
                attribute.common.handle = self.document_mut().allocate_handle();
            }
            let handle = attribute.common.handle;
            if insert
                .attributes
                .iter()
                .any(|existing| existing.common.handle == handle)
            {
                return Handle::NULL;
            }
            insert.attributes.push(*attribute);
            if insert.seqend_handle.is_none() {
                insert.seqend_handle = Some(self.document_mut().allocate_handle());
            }
            if !self.app.tabs[self.tab]
                .scene
                .update_entity_plugin(EntityType::Insert(insert))
            {
                return Handle::NULL;
            }
            self.app.tabs[self.tab].mark_plugin_entity_dirty(handle, epoch);
            self.publish_document_view();
            return handle;
        }
        // Locked layers refuse additions like every other mutation path
        // (attributes ride their owning insert, which the scene refuses).
        if self.new_entity_layer_locked(&entity) {
            eprintln!("[plugin] add_entity refused: the target layer is locked");
            return Handle::NULL;
        }
        let scene = &mut self.app.tabs[self.tab].scene;
        let handle = if model_space {
            scene.add_entity_to_model_space(entity)
        } else {
            scene.add_entity(entity)
        };
        self.app.sync_registered_layers(self.tab);
        self.app.tabs[self.tab].mark_plugin_entity_dirty(handle, epoch);
        self.publish_document_view();
        handle
    }

    pub fn add_entities(&mut self, mut entities: Vec<EntityType>) -> Vec<Handle> {
        // P1-10: preparation/normalization/locked-layer failures are no
        // longer ignored. A refused item keeps its result slot as NULL (the
        // legacy positional contract holds) instead of entering the document
        // unprepared, unnormalized, or on a locked layer; the valid remainder
        // proceeds.
        let mut flags = Vec::with_capacity(entities.len());
        for entity in &mut entities {
            flags.push(
                self.prepare_scripted_raster_image(entity).is_ok()
                    && fill_scripted_hatch(entity).is_ok()
                    && self.normalize_scripted_entity(None, entity).is_ok()
                    && !self.new_entity_layer_locked(entity),
            );
        }
        let prepared: Vec<EntityType> = entities
            .into_iter()
            .zip(&flags)
            .filter_map(|(entity, &ok)| ok.then_some(entity))
            .collect();
        let epoch = self.document_epoch();
        let added = self.app.tabs[self.tab].scene.add_entities_where_owned(prepared);
        self.app.sync_registered_layers(self.tab);
        let mut added_iter = added.into_iter().peekable();
        let mut handles = Vec::with_capacity(flags.len());
        let mut any_added = false;
        for ok in flags {
            // The scene gives one handle for each prepared entity.
            match added_iter.next_if(|_| ok) {
                Some(handle) => {
                    self.app.tabs[self.tab].mark_plugin_entity_dirty(handle, epoch);
                    handles.push(handle);
                    any_added = true;
                }
                None => handles.push(Handle::NULL),
            }
        }
        if any_added {
            self.publish_document_view();
        }
        handles
    }

    pub fn bump_geometry(&mut self) {
        self.app.tabs[self.tab].scene.bump_geometry();
    }

    pub(super) fn bump_handles_incremental(&mut self, handles: &[Handle]) {
        if handles.is_empty() {
            return;
        }
        let changes: Vec<_> = handles
            .iter()
            .copied()
            .map(|h| (h, crate::scene::ChangeKind::Modified))
            .collect();
        let scene = &mut self.app.tabs[self.tab].scene;
        if scene.changes_touch_block_definition(&changes) {
            scene.bump_geometry();
        } else {
            scene.bump_entities(&changes);
        }
    }

    /// Replace the entity carrying `entity`'s handle in place, refreshing the
    /// scene's derived caches. Returns `false` when no entity has that handle.
    pub fn update_entity(&mut self, entity: EntityType) -> bool {
        let result_handle = entity.common().handle;
        // API v13 dirty regions: mark BEFORE the write's boundary publish
        // (the inner publishes immediately) so the region set is complete
        // when the notification rides.
        let epoch = self.document_epoch();
        self.app.tabs[self.tab].mark_plugin_entity_dirty(result_handle, epoch);
        self.update_entity_inner(entity)
    }

    fn update_entity_inner(&mut self, mut entity: EntityType) -> bool {
        if fill_scripted_hatch(&mut entity).is_err() {
            return false;
        }
        let old = self.document().get_entity(entity.common().handle).cloned();
        // P1-10 route consistency: a direct update runs the same
        // reference-coverage validation as the transaction route (attributes
        // keep their nested replace path, which the scene validates).
        if !matches!(entity, EntityType::AttributeEntity(_)) {
            let Some(existing) = old.as_ref() else {
                return false;
            };
            ocs_plugin_api::entity_coverage::restore_storage_fields(existing, &mut entity);
            let bound = ocs_plugin_api::entity_coverage::bind_canvas_entity_references(
                self.document(),
                &mut entity,
            )
            .is_ok();
            let valid = bound
                && ocs_plugin_api::entity_coverage::validate_entity_mutation(existing, &entity)
                    .is_ok();
            if !valid {
                return false;
            }
        }
        if self
            .normalize_scripted_entity(old.as_ref(), &mut entity)
            .is_err()
        {
            return false;
        }
        let ok = match entity {
            EntityType::AttributeEntity(attribute) => self.replace_nested_attribute(*attribute),
            entity => self.app.tabs[self.tab].scene.update_entity_plugin(entity),
        };
        self.app.sync_registered_layers(self.tab);
        if ok {
            self.publish_document_view();
            self.refresh_grips_of_active_tab();
        }
        ok
    }

    /// Replace several existing entities in one host pass, preserving each
    /// entity's handle and owning block (API v45). Valid items ride a single
    /// batched scene write and one document-view / grip refresh.
    pub fn update_entities(&mut self, entities: Vec<EntityType>) -> Vec<bool> {
        if entities.is_empty() {
            return Vec::new();
        }
        let epoch = self.document_epoch();
        let mut results = vec![false; entities.len()];
        let mut plain_slots: Vec<(usize, Handle)> = Vec::with_capacity(entities.len());
        let mut plain_entities: Vec<EntityType> = Vec::with_capacity(entities.len());
        let mut dirty_handles: Vec<Handle> = Vec::with_capacity(entities.len());

        for (idx, mut entity) in entities.into_iter().enumerate() {
            if fill_scripted_hatch(&mut entity).is_err() {
                continue;
            }
            if matches!(entity, EntityType::AttributeEntity(_)) {
                let handle = entity.common().handle;
                let old = self.document().get_entity(handle).cloned();
                if self
                    .normalize_scripted_entity(old.as_ref(), &mut entity)
                    .is_err()
                {
                    continue;
                }
                if let EntityType::AttributeEntity(attribute) = entity {
                    if self.replace_nested_attribute(*attribute) {
                        results[idx] = true;
                        dirty_handles.push(handle);
                    }
                }
                continue;
            }

            let handle = entity.common().handle;
            let Some(existing) = self.document().get_entity(handle).cloned() else {
                continue;
            };
            ocs_plugin_api::entity_coverage::restore_storage_fields(&existing, &mut entity);
            let bound = ocs_plugin_api::entity_coverage::bind_canvas_entity_references(
                self.document(),
                &mut entity,
            )
            .is_ok();
            let valid = bound
                && ocs_plugin_api::entity_coverage::validate_entity_mutation(&existing, &entity)
                    .is_ok()
                && self
                    .normalize_scripted_entity(Some(&existing), &mut entity)
                    .is_ok();
            if valid {
                plain_slots.push((idx, handle));
                plain_entities.push(entity);
            }
        }

        if !plain_entities.is_empty() {
            let applied = self.app.tabs[self.tab]
                .scene
                .update_entities_plugin_results(plain_entities);
            for ((idx, handle), ok) in plain_slots.into_iter().zip(applied) {
                if ok {
                    results[idx] = true;
                    dirty_handles.push(handle);
                }
            }
        }

        if !dirty_handles.is_empty() {
            for handle in dirty_handles {
                self.app.tabs[self.tab].mark_plugin_entity_dirty(handle, epoch);
            }
            self.app.sync_registered_layers(self.tab);
            self.publish_document_view();
            self.refresh_grips_of_active_tab();
        }
        results
    }

    pub fn update_entities_transaction(
        &mut self,
        label: &str,
        mut entities: Vec<EntityType>,
    ) -> Result<(), String> {
        use std::collections::HashSet;
        if label.trim().is_empty() {
            return Err("transaction label is empty".into());
        }
        if entities.is_empty() {
            return Ok(());
        }
        let mut seen = HashSet::new();
        for entity in &mut entities {
            let handle = entity.common().handle;
            if handle.is_null() || !seen.insert(handle) {
                return Err(format!("null or duplicate entity handle: {handle:?}"));
            }
            let Some(existing) = self.host_model_entity(handle) else {
                return Err(format!("entity {handle:?} does not exist"));
            };
            if std::mem::discriminant(&existing) != std::mem::discriminant(entity) {
                return Err(format!("entity {handle:?} changes kind"));
            }
            if existing.common().owner_handle != entity.common().owner_handle {
                return Err(format!("entity {handle:?} changes owner"));
            }
            fill_scripted_hatch(entity).map_err(|error| format!("entity {handle:?}: {error}"))?;
            ocs_plugin_api::entity_coverage::restore_storage_fields(&existing, entity);
            ocs_plugin_api::entity_coverage::bind_canvas_entity_references(self.document(), entity)
                .map_err(|error| format!("entity {handle:?}: {error}"))?;
            ocs_plugin_api::entity_coverage::validate_entity_mutation(&existing, entity)
                .map_err(|error| format!("entity {handle:?}: {error}"))?;
            self.normalize_scripted_entity(Some(&existing), entity)
                .map_err(|error| format!("entity {handle:?}: {error}"))?;
            let lock_handle = if matches!(entity, EntityType::AttributeEntity(_)) {
                entity.common().owner_handle
            } else {
                handle
            };
            if self.app.tabs[self.tab].scene.is_layer_locked(lock_handle) {
                return Err(format!("entity {handle:?} is on a locked layer"));
            }
        }
        // API v13 dirty regions: mark every entity BEFORE the batch below
        // (the inner publishes immediately) so the region set is complete
        // when the notification rides.
        let epoch = self.document_epoch();
        for entity in &entities {
            self.app.tabs[self.tab].mark_plugin_entity_dirty(entity.common().handle, epoch);
        }
        self.push_undo(label);
        // The plain entities ride ONE batched scene write: a single
        // update_entities_plugin call publishes one geometry bump for the
        // whole set, so the parametric constraint solver (which runs on the
        // bump) sees the FINAL state of every entity at once. A per-entity
        // loop here would solve over each half-updated intermediate and the
        // constrained neighbors would drag the result off the written
        // geometry (the plugin settle drift the consumer walk caught:
        // bonded elements written one by one landed ~1e0 off the records).
        // Nested attributes keep their special replace path (they are not
        // scene-model entities).
        let mut plain = Vec::with_capacity(entities.len());
        // Before-images for a defensive rollback. Validation above makes the
        // commit effectively infallible while the session owns the document
        // exclusively, but the host must never PANIC on plugin input: a late
        // refusal (locked layer re-locked mid-batch, hash miss, memory
        // pressure) previously aborted the process AFTER earlier entries had
        // already mutated. The applied writes are rolled back through the
        // same plugin-write paths, so caches, undo deltas and the geometry
        // bump see a coherent restored state and the caller gets an honest
        // error.
        let mut rollback_nested: Vec<EntityType> = Vec::new();
        let mut rollback_plain: Vec<EntityType> = Vec::new();
        for entity in entities {
            match entity {
                EntityType::AttributeEntity(attribute) => {
                    let owner = attribute.common.owner_handle;
                    if let Some(before) = self.host_model_entity(owner) {
                        rollback_nested.push(before);
                    }
                    if !self.replace_nested_attribute(*attribute) {
                        self.rollback_transaction_writes(
                            &mut rollback_nested,
                            &mut rollback_plain,
                            usize::MAX,
                        );
                        self.discard_pending_transaction_scope();
                        return Err("transaction commit refused a nested attribute write after \
                                    validation; applied writes were rolled back"
                            .into());
                    }
                }
                entity => plain.push(entity),
            }
        }
        if !plain.is_empty() {
            rollback_plain = plain
                .iter()
                .filter_map(|entity| self.host_model_entity(entity.common().handle))
                .collect();
            let expected = plain.len();
            let moved = self.app.tabs[self.tab].scene.update_entities_plugin(plain);
            if moved != expected {
                // Only the first `moved` entries were applied — restore those.
                self.rollback_transaction_writes(&mut rollback_nested, &mut rollback_plain, moved);
                self.discard_pending_transaction_scope();
                return Err(format!(
                    "transaction commit wrote {moved} of {expected} entities after \
                     validation; applied writes were rolled back"
                ));
            }
        }
        self.app.sync_registered_layers(self.tab);
        self.set_dirty();
        self.publish_document_view();
        self.refresh_grips_of_active_tab();
        Ok(())
    }

    /// Restore the before-images of a partially applied transaction commit.
    /// `plain_applied` bounds how many plain before-images to restore
    /// (usize::MAX = all nested images and the whole plain set).
    fn rollback_transaction_writes(
        &mut self,
        nested: &mut Vec<EntityType>,
        plain: &mut Vec<EntityType>,
        plain_applied: usize,
    ) {
        // Exact reverse of the application order (plain entries ride the
        // batched write AFTER the nested attribute writes, and one batch can
        // contain BOTH a nested attribute of insert H and H itself): undo the
        // plain writes first, then the nested attribute writes. Restoring in
        // the other order would splice the pre-plain (but already
        // attribute-mutated) before-image over the original content.
        if !plain.is_empty() {
            let applied = plain.len().min(plain_applied);
            let _ = self.app.tabs[self.tab]
                .scene
                .update_entities_plugin(plain.drain(..applied).collect());
        }
        for before in nested.drain(..).rev() {
            let _ = self.app.tabs[self.tab].scene.update_entity_plugin(before);
        }
        self.app.sync_registered_layers(self.tab);
        self.publish_document_view();
    }

    /// Close a failed transaction's pending undo scope so subsequent plugin
    /// writes cannot silently merge into it: the rollback above restored the
    /// content, and the scope's delta records are dropped (net-zero change,
    /// no undo entry).
    fn discard_pending_transaction_scope(&mut self) {
        if self.app.tabs[self.tab].history.pending.is_some() {
            self.app.discard_last_undo_entry(self.tab);
        }
    }

    pub fn selection(&self) -> Vec<Handle> {
        self.app.tabs[self.tab].scene.selected_handles_in_order()
    }

    pub fn set_selection(&mut self, handles: &[Handle]) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        for handle in handles {
            if !seen.insert(*handle) {
                return Err(format!("duplicate selected entity: {handle:?}"));
            }
            if self.document().get_entity(*handle).is_none() {
                return Err(format!("entity {handle:?} does not exist"));
            }
        }
        if self.selection() == handles {
            return Ok(());
        }
        let scene = &mut self.app.tabs[self.tab].scene;
        scene.replace_selection_exact(handles);
        self.refresh_grips_of_active_tab();
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.tab == self.app.active_tab {
                self.app.plugin_ui.last_plugin_selection = Some((
                    self.tab_id(),
                    self.app.tabs[self.tab].scene.selection_fingerprint(),
                ));
            }
            let revision = self.app.bump_selection_revision(self.tab_id());
            crate::plugin::v4_support::publish_selection_changed_versioned(
                self.tab_id(),
                self.selection(),
                revision,
                false,
            );
        }
        if self.tab == self.app.active_tab {
            self.app.queue_properties_refresh(self.tab);
        }
        Ok(())
    }

    /// Keep the Properties rows `plugin_id` gives for the selection it was
    /// told about as `revision`, and show them (API v86). See
    /// `HostApi::set_selection_properties` for what is refused.
    pub fn set_selection_properties_for_plugin(
        &mut self,
        plugin_id: &str,
        tab_id: u64,
        revision: u64,
        mut sections: Vec<ocs_plugin_api::host::PropertySection>,
    ) -> bool {
        use ocs_plugin_api::host::{MAX_SELECTION_PROPERTY_ROWS, MAX_SELECTION_PROPERTY_TEXT};
        let Some(tab) = self.app.tabs.iter().position(|tab| tab.id == tab_id) else {
            return false;
        };
        sections.retain(|section| !section.rows.is_empty());
        let rows = sections.iter().map(|section| section.rows.len()).sum::<usize>();
        let fits = |text: &String| text.len() <= MAX_SELECTION_PROPERTY_TEXT;
        if revision != self.app.selection_revision(tab_id)
            || self.app.tabs[tab].scene.selected_handles_in_order().is_empty()
            || rows > MAX_SELECTION_PROPERTY_ROWS
            || !sections.iter().all(|section| {
                fits(&section.title) && section.rows.iter().all(|row| fits(&row.label) && fits(&row.value))
            })
        {
            return false;
        }
        self.keep_selection_properties(plugin_id, tab, revision, |given| given.sections = sections);
        true
    }

    /// Keep the editable Properties rows `plugin_id` gives for the selection
    /// it was told about as `revision`, and show them (API v88). See
    /// `HostApi::set_editable_selection_properties` for what is refused.
    pub fn set_editable_selection_properties_for_plugin(
        &mut self,
        plugin_id: &str,
        tab_id: u64,
        revision: u64,
        mut sections: Vec<ocs_plugin_api::host::EditablePropertySection>,
    ) -> bool {
        use ocs_plugin_api::host::{
            PropertyEditor, PropertyValue, MAX_SELECTION_PROPERTY_ROWS, MAX_SELECTION_PROPERTY_TEXT,
        };
        let Some(tab) = self.app.tabs.iter().position(|tab| tab.id == tab_id) else {
            return false;
        };
        sections.retain(|section| !section.rows.is_empty());
        let selected: rustc_hash::FxHashSet<Handle> =
            self.app.tabs[tab].scene.selected_handles_in_order().into_iter().collect();
        let rows = sections.iter().map(|section| section.rows.len()).sum::<usize>();
        let separator = crate::app::properties::PLUGIN_EDIT_KEY_SEPARATOR;
        let fits = |text: &str| text.len() <= MAX_SELECTION_PROPERTY_TEXT;
        let id = |id: &str| !id.is_empty() && fits(id) && !id.contains(separator);
        let unique = |ids: Vec<&str>| {
            let count = ids.len();
            ids.into_iter().collect::<rustc_hash::FxHashSet<_>>().len() == count
        };
        let row_fits = |row: &ocs_plugin_api::host::EditablePropertyRow| {
            let value = match &row.value {
                PropertyValue::Mixed => true,
                PropertyValue::Text(text) => fits(text),
                PropertyValue::Number(number) => number.is_finite(),
            };
            let editor = match &row.editor {
                PropertyEditor::Number { min, max } => {
                    min.zip(*max).is_none_or(|(min, max)| min <= max)
                }
                PropertyEditor::Choice(options) => {
                    !options.is_empty() && options.iter().all(|option| fits(option))
                }
                PropertyEditor::ReadOnly | PropertyEditor::Text => true,
            };
            id(&row.id) && fits(&row.label) && fits(&row.display) && value && editor
        };
        if revision != self.app.selection_revision(tab_id)
            || selected.is_empty()
            || rows > MAX_SELECTION_PROPERTY_ROWS
            || !unique(sections.iter().map(|section| section.id.as_str()).collect())
            || !sections.iter().all(|section| {
                id(&section.id)
                    && fits(&section.title)
                    && !section.targets.is_empty()
                    && section.targets.iter().all(|handle| selected.contains(handle))
                    && unique(section.rows.iter().map(|row| row.id.as_str()).collect())
                    && section.rows.iter().all(row_fits)
            })
        {
            return false;
        }
        self.keep_selection_properties(plugin_id, tab, revision, |given| given.editable = sections);
        true
    }

    /// Keep where `plugin_id` wants its Properties rows for the selection it
    /// was told about as `revision`, and show them there (API v122). See
    /// `HostApi::set_selection_properties_layout` for what is refused.
    pub fn set_selection_properties_layout_for_plugin(
        &mut self,
        plugin_id: &str,
        tab_id: u64,
        revision: u64,
        layout: ocs_plugin_api::host::SelectionPropertiesLayout,
    ) -> bool {
        use ocs_plugin_api::host::{MAX_SELECTION_PROPERTY_ROWS, MAX_SELECTION_PROPERTY_TEXT};
        let Some(tab) = self.app.tabs.iter().position(|tab| tab.id == tab_id) else {
            return false;
        };
        let selected: rustc_hash::FxHashSet<Handle> =
            self.app.tabs[tab].scene.selected_handles_in_order().into_iter().collect();
        if revision != self.app.selection_revision(tab_id)
            || selected.is_empty()
            || !layout.covered_attributes.iter().all(|(handle, tags)| {
                selected.contains(handle)
                    && tags.len() <= MAX_SELECTION_PROPERTY_ROWS
                    && tags.iter().all(|tag| tag.len() <= MAX_SELECTION_PROPERTY_TEXT)
            })
        {
            return false;
        }
        self.keep_selection_properties(plugin_id, tab, revision, |given| given.layout = layout);
        true
    }

    /// Store what `plugin_id` gives for the selection of tab `tab` as
    /// `revision`, the rest of what it gave for that same selection kept,
    /// and show it.
    fn keep_selection_properties(
        &mut self,
        plugin_id: &str,
        tab: usize,
        revision: u64,
        set: impl FnOnce(&mut crate::app::PluginSelectionProperties),
    ) {
        let tab_id = self.app.tabs[tab].id;
        let fingerprint = self.app.tabs[tab].scene.selection_fingerprint();
        let open: Vec<u64> = self.app.tabs.iter().map(|tab| tab.id).collect();
        let kept = &mut self.app.plugin_ui.selection_properties;
        kept.retain(|(tab, _), _| open.contains(tab));
        let given = kept
            .entry((tab_id, plugin_id.to_owned()))
            .or_insert_with(|| crate::app::PluginSelectionProperties {
                revision,
                fingerprint,
                sections: Vec::new(),
                editable: Vec::new(),
                layout: Default::default(),
            });
        if given.revision != revision || given.fingerprint != fingerprint {
            *given = crate::app::PluginSelectionProperties {
                revision,
                fingerprint,
                sections: Vec::new(),
                editable: Vec::new(),
                layout: Default::default(),
            };
        }
        set(given);
        self.app.show_plugin_selection_properties(tab);
    }

    /// Erase through the plugin path while keeping reference-only designations
    /// undoable with the erase (API v9). The designation set is scene state,
    /// not a document write: erasing drops the set entry in
    /// `Scene::remove_entities`, so its first-touch before-image must join the
    /// open plugin scope here — otherwise undoing the erase would restore the
    /// entity without its designation. No-op for undesignated handles and when
    /// no scope is open (then the erase follows the same no-bookkeeping
    /// contract as any other entity write).
    pub(super) fn erase_entities_recording_designations(&mut self, handles: &[Handle]) {
        for &handle in handles {
            if self.app.tabs[self.tab]
                .scene
                .session.visibility.reference_only
                .is_marked(handle)
            {
                self.app
                    .record_reference_designation_before_pending(self.tab, handle, true);
            }
        }
        self.app.tabs[self.tab].scene.erase_entities_plugin(handles);
    }

    /// Delete the entity with `handle`, keeping the scene's render caches in
    /// sync. Returns `false` when the entity is absent or on a locked layer
    /// (which `erase_entities` refuses to remove). A failed removal no longer
    /// marks the entity dirty (P1-17): the dirty-region claim follows the
    /// actual outcome.
    pub fn remove_entity(&mut self, handle: Handle) -> bool {
        self.remove_entity_inner(handle)
    }

    /// Delete several entities in one host pass (API v45), keeping render
    /// caches, block-record member lists, dirty regions, and undo designations
    /// in sync with a single scene erase and one document-view refresh.
    pub fn remove_entities(&mut self, handles: Vec<Handle>) -> Vec<bool> {
        if handles.is_empty() {
            return Vec::new();
        }
        let epoch = self.document_epoch();
        let mut results = vec![false; handles.len()];
        let mut seen = rustc_hash::FxHashSet::default();
        let mut plain_entries: Vec<(usize, Handle, Handle)> = Vec::with_capacity(handles.len());
        let mut nested_entries: Vec<(usize, Handle)> = Vec::new();

        for (idx, handle) in handles.into_iter().enumerate() {
            if handle.is_null() || !seen.insert(handle) {
                continue;
            }
            if let Some(entity) = self.document().get_entity(handle) {
                plain_entries.push((idx, handle, entity.common().owner_handle));
            } else {
                nested_entries.push((idx, handle));
            }
        }

        let mut removed_handles: Vec<Handle> = Vec::with_capacity(plain_entries.len());

        for (idx, handle) in nested_entries {
            let Some(EntityType::AttributeEntity(attribute)) = self.nested_attribute(handle) else {
                continue;
            };
            let owner = attribute.common.owner_handle;
            let Some(EntityType::Insert(mut insert)) = self.document().get_entity(owner).cloned()
            else {
                continue;
            };
            insert
                .attributes
                .retain(|candidate| candidate.common.handle != handle);
            if self.app.tabs[self.tab]
                .scene
                .update_entity(EntityType::Insert(insert))
            {
                results[idx] = true;
                removed_handles.push(handle);
            }
        }

        if !plain_entries.is_empty() {
            let plain_handles: Vec<Handle> = plain_entries.iter().map(|&(_, h, _)| h).collect();
            self.erase_entities_recording_designations(&plain_handles);

            let mut removed_by_owner: rustc_hash::FxHashMap<Handle, rustc_hash::FxHashSet<Handle>> =
                rustc_hash::FxHashMap::default();
            for (idx, handle, owner) in plain_entries {
                if self.document().get_entity(handle).is_none() {
                    results[idx] = true;
                    removed_handles.push(handle);
                    if !owner.is_null() {
                        removed_by_owner.entry(owner).or_default().insert(handle);
                    }
                }
            }
            if !removed_by_owner.is_empty() {
                for record in self.document_mut().block_records.iter_mut() {
                    if let Some(removed_set) = removed_by_owner.get(&record.handle) {
                        record
                            .entity_handles
                            .retain(|member| !removed_set.contains(member));
                    }
                }
            }
        }

        if !removed_handles.is_empty() {
            for handle in removed_handles {
                self.app.tabs[self.tab].mark_plugin_entity_dirty(handle, epoch);
            }
            self.publish_document_view();
            self.refresh_grips_of_active_tab();
        }
        results
    }

    /// Dirty-region mark for a successful removal: a removed handle still
    /// rides the set — consumers detect its absence.
    fn mark_removed_entity_dirty(&mut self, handle: Handle) {
        let epoch = self.document_epoch();
        self.app.tabs[self.tab].mark_plugin_entity_dirty(handle, epoch);
    }

    fn remove_entity_inner(&mut self, handle: Handle) -> bool {
        if self.document().get_entity(handle).is_none() {
            let Some(EntityType::AttributeEntity(attribute)) = self.nested_attribute(handle) else {
                return false;
            };
            let owner = attribute.common.owner_handle;
            let Some(EntityType::Insert(mut insert)) = self.document().get_entity(owner).cloned()
            else {
                return false;
            };
            insert
                .attributes
                .retain(|candidate| candidate.common.handle != handle);
            let removed = self.app.tabs[self.tab]
                .scene
                .update_entity(EntityType::Insert(insert));
            if removed {
                self.mark_removed_entity_dirty(handle);
                self.publish_document_view();
                self.refresh_grips_of_active_tab();
            }
            return removed;
        }
        let owner = self
            .document()
            .get_entity(handle)
            .map(|entity| entity.common().owner_handle);
        self.erase_entities_recording_designations(&[handle]);
        let removed = self.document().get_entity(handle).is_none();
        if removed {
            // The document keeps a block record's member list separately from the
            // entity store, and removing an entity leaves its handle listed; drop
            // it so a definition never lists a member that no longer exists.
            if let Some(owner) = owner {
                if let Some(record) = self
                    .document_mut()
                    .block_records
                    .iter_mut()
                    .find(|record| record.handle == owner)
                {
                    record.entity_handles.retain(|member| *member != handle);
                }
            }
            self.mark_removed_entity_dirty(handle);
            self.publish_document_view();
            self.refresh_grips_of_active_tab();
        }
        removed
    }

    // ── XDATA convenience ──────────────────────────────────────────────────
    // Plugins persist domain data as XDATA on plain entities so it round-trips
    // through DWG/DXF. These wrap the `document::xdata` API keyed by entity
    // handle and keep the APPID table in sync.

    /// Read the XDATA record for `app_name` attached to entity `handle`, if any.
    pub fn read_record(&self, handle: Handle, app_name: &str) -> Option<&ExtendedDataRecord> {
        self.document()
            .get_entity(handle)?
            .common()
            .extended_data
            .get_record(app_name)
    }

    /// Attach `record` to entity `handle`, replacing any existing record for the
    /// same application. Registers the application in the APPID table when
    /// missing so the file stays valid for other CAD apps. Returns `false` when
    /// the entity does not exist, is on a locked layer, or the record is larger
    /// than a DWG keeps for one application.
    pub fn write_record(&mut self, handle: Handle, record: ExtendedDataRecord) -> bool {
        let read = self.app.tabs[self.tab].reads_record(&record.application_name);
        if !self.write_record_quiet(handle, record) {
            return false;
        }
        if read {
            self.app.tabs[self.tab].scene.bump_geometry_after_named_changes();
        }
        self.set_dirty();
        self.publish_document_view();
        true
    }

    /// [`Self::write_record`] without the boundary publish/bump: batch paths
    /// that stamp many records publish ONCE at the end (P1-17). The dirty
    /// (entity, app) mark still runs so the final boundary carries it.
    pub(super) fn write_record_quiet(
        &mut self,
        handle: Handle,
        record: ExtendedDataRecord,
    ) -> bool {
        if self.app.tabs[self.tab].scene.is_layer_locked(handle)
            || dwg_eed_size_bound(&record) > i16::MAX as usize
        {
            return false;
        }
        let app = record.application_name.clone();
        self.ensure_app_id(&app);
        let app_handle = self.document().app_ids.get(&app).map(|a| a.handle.value());
        let Some(entity) = self.document_mut().get_entity_mut(handle) else {
            return false;
        };
        let xd = &mut entity.common_mut().extended_data;
        // Replace the app's record where it is (its place in the entity's
        // order stays), or append it when the app has none yet.
        let mut kept: Vec<_> = xd.records().to_vec();
        match kept.iter().position(|r| r.application_name == app) {
            Some(at) => {
                kept.retain(|r| r.application_name != app);
                kept.insert(at, record);
            }
            None => kept.push(record),
        }
        xd.clear();
        for r in kept {
            xd.add_record(r);
        }
        // Drop stale verbatim EED for this app so the fresh record — not the
        // pre-edit bytes captured on a prior read — wins on the next save.
        // Otherwise a plugin's edit made after a save/reopen (which registered
        // the app in `raw_dwg_eed`) would not persist.
        if let Some(ah) = app_handle {
            xd.raw_dwg_eed.retain(|(a, _)| *a != ah);
        }
        // API v13 dirty regions: the touched (entity, app) pair rides the
        // boundary notification — marked BEFORE the publish that carries it.
        let epoch = self.document_epoch();
        let read = self.app.tabs[self.tab].reads_record(&app);
        self.app.tabs[self.tab].mark_plugin_record_dirty(handle, app, epoch);
        self.note_record_written(handle, read);
        true
    }

    /// Only extended data that the program reads can change what is drawn.
    fn note_record_written(&mut self, handle: Handle, read: bool) {
        if read {
            self.bump_handles_incremental(&[handle]);
        } else {
            self.app.tabs[self.tab].scene.note_record_changes([handle]);
        }
    }

    /// Remove the XDATA record for `app_name` from entity `handle`. Returns
    /// `true` when a record was actually removed.
    pub fn remove_record(&mut self, handle: Handle, app_name: &str) -> bool {
        if self.app.tabs[self.tab].scene.is_layer_locked(handle) {
            return false;
        }
        let app_handle = self
            .document()
            .app_ids
            .get(app_name)
            .map(|a| a.handle.value());
        let Some(entity) = self.document_mut().get_entity_mut(handle) else {
            return false;
        };
        let xd = &mut entity.common_mut().extended_data;
        let kept: Vec<_> = xd
            .records()
            .iter()
            .filter(|r| r.application_name != app_name)
            .cloned()
            .collect();
        let removed_record = kept.len() != xd.records().len();
        // Also drop verbatim EED for this app so the removal persists across a
        // save (a record read back from DWG lives in `raw_dwg_eed`).
        let removed_raw = app_handle
            .map(|ah| xd.raw_dwg_eed.iter().any(|(a, _)| *a == ah))
            .unwrap_or(false);
        if !removed_record && !removed_raw {
            return false;
        }
        xd.clear();
        for r in kept {
            xd.add_record(r);
        }
        if let Some(ah) = app_handle {
            xd.raw_dwg_eed.retain(|(a, _)| *a != ah);
        }
        let read = self.app.tabs[self.tab].reads_record(app_name);
        self.note_record_written(handle, read);
        self.set_dirty();
        self.publish_document_view();
        true
    }

    /// Register `name` in the APPID table if it is not already present, so XDATA
    /// written under it survives a DWG/DXF round-trip. The entry is given a real
    /// handle — a null-handle APPID is written as handle 0, which the DWG EED
    /// reference then can't resolve, so the XDATA would be dropped on reopen.
    fn ensure_app_id(&mut self, name: &str) {
        let doc = self.document_mut();
        if !doc.app_ids.contains(name) {
            let mut app = AppId::new(name);
            app.handle = doc.allocate_handle();
            let _ = doc.app_ids.add(app);
        }
    }
}

/// An upper bound of the bytes `record` takes as one application's DWG EED
/// block (R2007+ UTF-16 strings, the widest form). The DWG writer drops a
/// block above `i16::MAX` bytes on save, so a bigger record is refused.
fn dwg_eed_size_bound(record: &ocs_plugin_api::host::ExtendedDataRecord) -> usize {
    use ocs_plugin_api::host::XDataValue as V;
    record
        .values
        .iter()
        .map(|value| match value {
            V::String(text) => 4 + 2 * text.encode_utf16().count(),
            V::ControlString(_) => 2,
            V::LayerName(_) | V::Handle(_) | V::Real(_) | V::Distance(_) | V::ScaleFactor(_) => 9,
            V::BinaryData(data) => data.len() + 2 * data.len().div_ceil(255),
            V::Point3D(_) | V::Position3D(_) | V::Displacement3D(_) | V::Direction3D(_) => 25,
            V::Integer16(_) => 3,
            V::Integer32(_) => 5,
        })
        .sum()
}
