use super::*;
pub use crate::entities::block_ref::normalize_block_terminators;

mod blocks;
pub use blocks::{BlockObjectMode, CreateBlockOptions, wire_thumbnail_bgra};

mod hatch_model;
pub use hatch_model::filled_hatch_paths;
pub(super) use hatch_model::{chain_path_edges, chain_path_edges_with_directions};

mod fills;
pub(in crate::scene) use fills::FillWalk;

mod masks;

#[cfg(test)]
mod path_edge_tests;

/// The display models made from an entity before the document holds it.
struct ModelSeeds {
    hatch: Option<HatchModel>,
    image: Option<ImageModel>,
    mesh: Option<MeshLodSet>,
}

impl Scene {
    // ── Entity management ─────────────────────────────────────────────────

    /// Register `name` in the layer table if it isn't already there, giving the
    /// new layer a real handle so it survives a DWG save (handle-based format;
    /// issue #67). Called whenever an entity is added or edited: an entity that
    /// names a layer no explicit LAYER command ever created — e.g. one supplied
    /// by a plugin through `add_entity` — otherwise has no table entry, so the
    /// DWG writer resolves its layer name to a NULL handle and it reopens on
    /// layer 0. Auto-registering keeps it on its own layer (#252). Names are
    /// registered verbatim so the writer's (case-insensitive) lookup matches;
    /// the always-present default layer "0" and empty names are no-ops.
    /// Flags `layer_table_dirty` so the app refreshes its layer lists.
    pub fn ensure_layer(&mut self, name: &str) {
        if name.trim().is_empty() || self.session.document.layers.contains(name) {
            return;
        }
        let mut layer = document::tables::Layer::new(name);
        layer.handle = self.session.document.allocate_handle();
        let _ = self.session.document.layers.add(layer);
        self.invalidate_layer_dependencies(&[name.to_string()]);
        self.session.layer_table_dirty = true;
    }

    fn prepare_section_objects(&mut self, entity: &mut EntityType) -> bool {
        use document::entities::ExtendedEntityData;
        use document::objects::{
            ClassObject, ClassObjectData, SectionManager, SectionSettings, SectionTypeSettings,
        };

        let EntityType::Extended(extended) = entity else {
            return false;
        };
        let ExtendedEntityData::SectionObject(data) = &mut extended.data else {
            return false;
        };

        if extended.common.handle.is_null() {
            extended.common.handle = self.session.document.allocate_handle();
        }
        let entity_handle = extended.common.handle;

        let valid_settings = matches!(
            self.session.document.objects.get(&data.settings_handle),
            Some(ObjectType::ClassObject(object))
                if matches!(&object.data, ClassObjectData::SectionSettings(_))
        );
        if !valid_settings {
            let settings_handle = self.session.document.allocate_handle();
            let mut settings =
                ClassObject::new(ClassObjectData::SectionSettings(SectionSettings {
                    current_type: 4,
                    types: vec![SectionTypeSettings {
                        section_type: 4,
                        generation: 17,
                        ..SectionTypeSettings::default()
                    }],
                }));
            settings.handle = settings_handle;
            settings.owner = entity_handle;
            self.session.document
                .objects
                .insert(settings_handle, ObjectType::ClassObject(settings));
            data.settings_handle = settings_handle;
        } else if let Some(ObjectType::ClassObject(settings)) =
            self.session.document.objects.get_mut(&data.settings_handle)
        {
            settings.owner = entity_handle;
        }

        let root = crate::scene::annotative::root_named_dict_handle(&mut self.session.document);
        let manager_handle = self
            .session.document
            .objects
            .get(&root)
            .and_then(|object| match object {
                ObjectType::Dictionary(dictionary) => dictionary
                    .entries
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case("ACAD_SECTION_MANAGER"))
                    .map(|(_, handle)| *handle),
                _ => None,
            })
            .filter(|handle| {
                matches!(
                    self.session.document.objects.get(handle),
                    Some(ObjectType::ClassObject(object))
                        if matches!(&object.data, ClassObjectData::SectionManager(_))
                )
            })
            .unwrap_or_else(|| {
                let handle = self.session.document.allocate_handle();
                let mut manager =
                    ClassObject::new(ClassObjectData::SectionManager(SectionManager::default()));
                manager.handle = handle;
                manager.owner = root;
                self.session.document
                    .objects
                    .insert(handle, ObjectType::ClassObject(manager));
                if let Some(ObjectType::Dictionary(dictionary)) =
                    self.session.document.objects.get_mut(&root)
                {
                    dictionary
                        .entries
                        .retain(|(name, _)| !name.eq_ignore_ascii_case("ACAD_SECTION_MANAGER"));
                    dictionary.add_entry("ACAD_SECTION_MANAGER", handle);
                }
                handle
            });
        if let Some(ObjectType::ClassObject(manager)) =
            self.session.document.objects.get_mut(&manager_handle)
        {
            manager.owner = root;
            if let ClassObjectData::SectionManager(manager) = &mut manager.data {
                if !manager.sections.contains(&entity_handle) {
                    manager.sections.push(entity_handle);
                }
            }
        }
        true
    }

    fn block_def_owner_if_not_model(&self, owner: Handle) -> Option<Handle> {
        if owner.is_null() || owner == self.model_space_block_handle() {
            return None;
        }
        let layout_blocks = self.session.layout_block_handles();
        self.session.document
            .block_records
            .iter()
            .find(|r| r.handle == owner && Self::is_block_definition_record(r, &layout_blocks))
            .map(|r| r.handle)
    }

    /// The paper layout a new entity goes to: the one whose block `owner` is,
    /// else the current sheet when no viewport is active (PSPACE).
    fn paper_layout_for(&self, owner: Handle) -> Option<String> {
        if !owner.is_null() && owner != self.model_space_block_handle() {
            let owned = self.session.document.objects.values().find_map(|o| match o {
                ObjectType::Layout(l) if l.block_record == owner => Some(l.name.clone()),
                _ => None,
            });
            if owned.is_some() {
                return owned;
            }
        }
        (self.session.current_layout != "Model" && self.session.active_viewport.is_none())
            .then(|| self.session.current_layout.clone())
    }

    pub fn add_entity(&mut self, entity: EntityType) -> Handle {
        self.add_entity_internal(entity, true, false)
    }

    /// [`Self::add_entity`] into model space, also while a layout is current.
    pub fn add_entity_to_model_space(&mut self, mut entity: EntityType) -> Handle {
        entity.common_mut().owner_handle = self.model_space_block_handle();
        self.add_entity_internal(entity, true, true)
    }

    /// Batch-add several entities, publishing geometry changes once at the end.
    /// This is the fast path used by plugin `add_entities` requests.
    pub fn add_entities(&mut self, entities: Vec<EntityType>) -> Vec<Handle> {
        self.add_entities_internal(entities, false)
    }

    /// [`Self::add_entities`] for entities whose owner names the space asked
    /// for: one owned by model space goes there also while a layout is
    /// current. One without an owner goes to the current space.
    pub fn add_entities_where_owned(&mut self, entities: Vec<EntityType>) -> Vec<Handle> {
        self.add_entities_internal(entities, true)
    }

    fn add_entities_internal(&mut self, entities: Vec<EntityType>, where_owned: bool) -> Vec<Handle> {
        let mut handles = Vec::with_capacity(entities.len());
        let mut changes = Vec::with_capacity(entities.len());
        let mut block_owners = Vec::new();
        let in_bedit = self.block_edit.block_edit_block.is_some();

        for entity in entities {
            let affects_blocks = matches!(&entity, EntityType::Block(_) | EntityType::BlockEnd(_));
            let explicit_owner = entity.common().owner_handle;
            let explicit_block_owner = if !affects_blocks && !in_bedit {
                self.block_def_owner_if_not_model(explicit_owner)
            } else {
                None
            };
            let model_space = where_owned && explicit_owner == self.model_space_block_handle();
            let handle = self.add_entity_internal(entity, false, model_space);
            handles.push(handle);
            if handle.is_null() {
                continue;
            }
            changes.push((handle, ChangeKind::Added));
            if affects_blocks {
                if !explicit_owner.is_null() {
                    block_owners.push(explicit_owner);
                } else if let Some(owner) = self
                    .session.document
                    .get_entity(handle)
                    .map(|e| e.common().owner_handle)
                    .filter(|oh| !oh.is_null())
                {
                    block_owners.push(owner);
                }
            } else if let Some(br) = explicit_block_owner {
                block_owners.push(br);
            }
        }

        if !block_owners.is_empty() {
            self.bump_entities_restyled_with_block_deps(&changes, &block_owners, &[]);
        } else if !changes.is_empty() {
            self.bump_entities(&changes);
        }

        handles
    }

    /// The attributes `insert` gets from its block's definitions, placed by
    /// the reference. `value` answers each definition; `None` keeps its
    /// default value.
    pub fn attributes_from_definitions(
        document: &document::Document,
        insert: &document::entities::Insert,
        value: impl FnMut(&document::entities::AttributeDefinition) -> Option<String>,
    ) -> Vec<document::entities::AttributeEntity> {
        ocs_session::attributes::attributes_from_definitions(document, insert, value)
    }

    /// Give the attributes a reference arrives with their own identity. Whoever
    /// builds a reference cannot know its handle yet, so the attributes are
    /// adopted here: one already carrying a handle keeps it, one without gets a
    /// fresh handle, the reference always becomes their owner, and the set is
    /// terminated once there is something to terminate.
    pub fn adopt_attributes(document: &mut document::Document, insert_handle: Handle) {
        ocs_session::attributes::adopt_attributes(document, insert_handle)
    }

    /// Say on the record whether its own body declares attribute definitions.
    /// A DXF file writes the definition's "has attribute definitions" marker
    /// from the record flag alone, so the record has to state what its body
    /// actually holds: read back from the body every time a body is written —
    /// by the block editor, by a definition replace, by a pasted definition's
    /// twin — rather than left to whichever command set it first.
    pub fn sync_attribute_flag(document: &mut document::Document, name: &str) {
        crate::entities::doc_edit::sync_attribute_flag(document, name);
    }

    fn add_entity_internal(
        &mut self,
        mut entity: EntityType,
        bump: bool,
        model_space: bool,
    ) -> Handle {
        // Only block sentinels mutate a block definition and require rebuilding
        // the block cache. A top-level INSERT merely references an existing
        // definition, so adding it can patch just that new render handle.
        let affects_blocks = matches!(&entity, EntityType::Block(_) | EntityType::BlockEnd(_));
        let explicit_block_owner = if !affects_blocks && self.block_edit.block_edit_block.is_none() {
            self.block_def_owner_if_not_model(entity.common().owner_handle)
        } else {
            None
        };
        // INSERT invalidates rendered block instances, but it does not mutate
        // the referenced block definition. Only block sentinels require a
        // structure image for undo; ordinary owner membership is intrinsic add
        // bookkeeping and remains in place while an entity delta is undone.
        let mutates_block_structure =
            matches!(&entity, EntityType::Block(_) | EntityType::BlockEnd(_));
        let creates_section_structure = self.prepare_section_objects(&mut entity);
        let mut seeds = self.model_seeds(&entity);

        self.session.ensure_image_definition(&mut entity);

        // Register the entity's layer if it names one no LAYER command created
        // (e.g. a plugin-supplied layer) so it survives a DWG save instead of
        // collapsing to layer 0 in the reopened file (#252).
        let layer = entity.common().layer.clone();
        // Delta-undo poison inputs (captured before the mutations below): an
        // add that also creates a new layer, adds a block, or inserts an image
        // definition mutates non-entity state a pure-entity delta can't undo.
        let creates_layer = self.session.is_recording_undo()
            && !layer.trim().is_empty()
            && !self.session.document.layers.contains(&layer);
        self.ensure_layer(&layer);
        let app_ids: Vec<String> = entity
            .common()
            .extended_data
            .records()
            .iter()
            .map(|record| record.application_name.clone())
            .collect();
        let creates_app_id = self.session.is_recording_undo()
            && app_ids
                .iter()
                .any(|name| !name.trim().is_empty() && !self.session.document.app_ids.contains(name));
        for name in &app_ids {
            self.session.ensure_app_id(name);
        }

        let handle = self.add_to_edited_space(entity, model_space);
        // Delta-undo: the new handle's before-image is "nothing" (it did not
        // exist). Poison the recording if this add also mutated non-entity
        // state (a new layer, application ID, or block). This is the first
        // step after the document has the entity: a panic in a later step
        // (the display models, the material) then leaves an entity that the
        // undo history can take back.
        if !handle.is_null() && self.session.is_recording_undo() {
            self.record_undo_before(handle, None);
            if creates_layer
                || creates_app_id
                || mutates_block_structure
                || creates_section_structure
            {
                self.session.poison_undo_recording();
            }
        }
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(stop) = super::TEST_PANIC_AFTER_DOCUMENT_ADD.take() {
            stop();
        }

        if !handle.is_null() {
            Self::adopt_attributes(&mut self.session.document, handle);
            if let Some(keep) = self.session.visibility.refedit_keep.as_mut() {
                keep.insert(handle);
            }
            self.note_dependency_changes(&[(handle, ChangeKind::Added)]);
            self.invalidate_association_hints();
            // Tessellated before the document assigned the handle, so the
            // mesh still carries handle 0 as its name — the entity key that
            // picking and plotting read back through `entity_handle`.
            for mesh in seeds.mesh.iter_mut().flat_map(|model| &mut model.lods) {
                mesh.name = handle.value().to_string();
            }
            self.place_model_seeds(handle, seeds);
            if bump {
                self.publish_added_entity(handle, affects_blocks, explicit_block_owner);
            }
        }
        handle
    }

    /// The display models of an entity on its way into the document.
    fn model_seeds(&mut self, entity: &EntityType) -> ModelSeeds {
        let hatch = if let EntityType::Hatch(dxf) = entity {
            let color = self.render_style(entity).0;
            Self::hatch_model_from_dxf(dxf, color)
        } else if let EntityType::Solid(solid) = entity {
            let color = self.render_style(entity).0;
            Some(Self::solid_hatch_model(solid, color))
        } else {
            None
        };
        let image = self.image_seed_for(entity);
        let facet_res = self.session.document.header.facet_resolution;
        let chordal_deflection =
            crate::entities::solid3d::display_deflection(&self.session.document.header, facet_res);
        let isolines =
            crate::entities::solid3d::clamp_header_isolines(self.session.document.header.isolines);
        let edge_smooth = self.display_settings.edge_smooth;
        // Meshed here: a background mesh of what the handle held is stale.
        self.models.pending_meshes.remove(&entity.common().handle);
        let mesh = if matches!(
            entity,
            EntityType::Solid3D(_)
                | EntityType::Region(_)
                | EntityType::Body(_)
                | EntityType::Surface(_)
                | EntityType::Mesh(_)
                | EntityType::PolygonMesh(_)
                | EntityType::PolyfaceMesh(_)
        ) {
            let color = self.render_style(entity).0;
            crate::scene::convert::solid3d_tess::tessellate_volume(
                entity,
                color,
                facet_res,
                chordal_deflection,
                isolines,
                edge_smooth,
            )
            .map(offset_mesh_lod_set)
        } else {
            None
        };
        ModelSeeds { hatch, image, mesh }
    }

    /// Give the entity `handle` the display models made for it.
    fn place_model_seeds(&mut self, handle: Handle, seeds: ModelSeeds) {
        if let Some(mut model) = seeds.hatch {
            model.entity = Some(handle);
            self.models.hatches.insert(handle, model);
        }
        if let Some(model) = seeds.image {
            self.models.images.insert(handle, model);
        }
        if let Some(mut model) = seeds.mesh {
            if let Some(entity) = self.session.document.get_entity(handle) {
                let color = self.render_style(entity).0;
                let material = crate::scene::model::material_model::resolve_material_with_base(
                    &self.session.document,
                    entity,
                    color,
                    None,
                    self.models.material_base_dir.as_deref(),
                );
                material.apply_to_with_face_overrides(
                    &mut model,
                    &self.session.document,
                    self.models.material_base_dir.as_deref(),
                );
                crate::scene::model::visual_style_model::apply_mesh_visual_style(
                    &mut model,
                    &self.session.document,
                    entity,
                );
            }
            self.models.meshes.insert(handle, model);
        }
    }

    /// Add `entity` to the block the current editing mode draws in:
    ///   - BEDIT block editor: geometry belongs to the edited block record,
    ///     so it becomes part of the block definition (issue #261).
    ///   - An owner that is a paper layout's block: that layout, whichever
    ///     tab is current (a copy of a sheet onto another sheet).
    ///   - PSPACE (paper layout, no active viewport): paper-space layout block.
    ///   - MSPACE or model layout: model space (document default).
    fn add_to_edited_space(&mut self, mut entity: EntityType, model_space: bool) -> Handle {
        if let Some(br) = self.block_edit.block_edit_block {
            entity.common_mut().owner_handle = br;
            let authored_definition = matches!(&entity, EntityType::AttributeDefinition(_));
            let handle = self.session.document.add_entity(entity).unwrap_or(Handle::NULL);
            // The definition is attributed from the moment it holds one, not
            // only once the editor saves: a file writes the marker for the
            // definition from this flag.
            if authored_definition && !handle.is_null() {
                if let Some(record) = self
                    .session.document
                    .block_records
                    .iter_mut()
                    .find(|entry| entry.handle == br)
                {
                    record.flags.has_attributes = true;
                }
            }
            if !handle.is_null() {
                let current = match self.session.visibility.visibility_states.get(&br) {
                    Some(&index) => index,
                    None => super::block_visibility::parameter(&self.session.document, br).map_or(
                        0,
                        |parameter| {
                            super::block_visibility::shown_state(&self.session.document, parameter.handle)
                        },
                    ),
                };
                super::block_visibility::admit_member(&mut self.session.document, br, handle, current);
            }
            handle
        } else if let Some(layout_name) = (!model_space)
            .then(|| self.paper_layout_for(entity.common().owner_handle))
            .flatten()
        {
            self.session.document
                .add_entity_to_layout(entity, &layout_name)
                .unwrap_or(Handle::NULL)
        } else {
            self.session.document.add_entity(entity).unwrap_or(Handle::NULL)
        }
    }

    /// Announce a new entity to the caches drawn from the document.
    fn publish_added_entity(
        &mut self,
        handle: Handle,
        affects_blocks: bool,
        explicit_block_owner: Option<Handle>,
    ) {
        if affects_blocks {
            let owner = self
                .session.document
                .get_entity(handle)
                .map(|e| e.common().owner_handle)
                .filter(|oh| !oh.is_null());
            if let Some(br) = owner {
                self.bump_entities_restyled_with_block_deps(
                    &[(handle, ChangeKind::Added)],
                    &[br],
                    &[],
                );
            } else {
                self.bump_entities_restyled_with_block_deps(
                    &[(handle, ChangeKind::Added)],
                    &[],
                    &[],
                );
            }
        } else if let Some(br) = explicit_block_owner {
            self.bump_entities_with_block_deps(
                &[(handle, ChangeKind::Added)],
                &[br],
                &[],
                false,
            );
        } else {
            // Plain top-level add: name the new handle so every derived cache
            // patches in just this one entity instead of rebuilding.
            self.bump_entities(&[(handle, ChangeKind::Added)]);
        }
    }

    pub fn rename_layer(&mut self, old: &str, new: &str) -> bool {
        if self.session.document.rename_layer(old, new).is_err() {
            return false;
        }
        self.invalidate_dependency_index();
        true
    }

    /// Replace the entity stored under `entity`'s handle with `entity`, keeping
    /// its identity (handle + owning block), and refresh the derived
    /// hatch/image/mesh caches so the edit is visible. Returns `false` when no
    /// entity has that handle. This is the in-place counterpart to
    /// [`add_entity`](Self::add_entity) used to commit a plugin's edit of an
    /// existing entity.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn update_entity(&mut self, entity: EntityType) -> bool {
        self.update_entities_policy(vec![entity], false)
            .first()
            .copied()
            .unwrap_or(false)
    }

    /// Batched variant of [`update_entity`]: writes every replacement, then
    /// issues a single geometry bump for the whole set instead of one bump per
    /// entity.
    pub fn update_entities(&mut self, updates: Vec<EntityType>) -> usize {
        self.update_entities_policy(updates, false)
            .into_iter()
            .filter(|&ok| ok)
            .count()
    }

    /// Like [`update_entity`](Self::update_entity) but without the
    /// reference-only refusal. The plugin owns reference-only entities and
    /// keeps full write access through the plugin host API, so a plugin's own
    /// refresh of derived display geometry must not be refused. Locked-layer
    /// policy stays enforced either way.
    pub fn update_entity_plugin(&mut self, entity: EntityType) -> bool {
        self.update_entities_policy(vec![entity], true)
            .first()
            .copied()
            .unwrap_or(false)
    }

    /// Like [`update_entities`](Self::update_entities) but without the
    /// reference-only refusal (see [`update_entity_plugin`](Self::update_entity_plugin)).
    pub fn update_entities_plugin(&mut self, updates: Vec<EntityType>) -> usize {
        self.update_entities_policy(updates, true)
            .into_iter()
            .filter(|&ok| ok)
            .count()
    }

    /// Batch-replace entities through the plugin policy, returning one outcome
    /// per input entity in request order and publishing one geometry bump for
    /// the whole batch.
    pub fn update_entities_plugin_results(&mut self, updates: Vec<EntityType>) -> Vec<bool> {
        self.update_entities_policy(updates, true)
    }

    /// Shared write path of the `update_entity*` entry points. Locked layers
    /// always refuse (inside `update_entity_impl`); reference-only entities
    /// refuse every caller except the plugin-owned `_plugin` variants,
    /// mirroring the `remove_entities` edit-policy split.
    fn update_entities_policy(
        &mut self,
        updates: Vec<EntityType>,
        allow_reference_only: bool,
    ) -> Vec<bool> {
        let mut results = Vec::with_capacity(updates.len());
        let mut changed = Vec::with_capacity(updates.len());
        let mut block_owners = Vec::new();
        let mut leftovers = Vec::new();
        for entity in updates {
            if !allow_reference_only
                && (self.session.is_reference_only(entity.common().handle)
                    || self.native_edit_disabled(entity.common().handle))
            {
                results.push(false);
                continue;
            }
            let ok =
                self.update_entity_impl(entity, &mut changed, &mut block_owners, &mut leftovers);
            results.push(ok);
        }
        if !changed.is_empty() || !block_owners.is_empty() {
            self.publish_entity_updates(changed, block_owners);
        }
        for left in leftovers {
            self.drop_constraint_leftovers(left);
        }
        results
    }

    /// One geometry bump for a set of slot writes already reflected in
    /// `changed` / `block_owners`.
    fn publish_entity_updates(
        &mut self,
        changed: Vec<(Handle, ChangeKind)>,
        block_owners: Vec<Handle>,
    ) {
        if !block_owners.is_empty() {
            self.bump_entities_with_block_deps(&changed, &block_owners, &[], false);
        } else if !changed.is_empty() {
            self.bump_entities(&changed);
        }
    }

    /// Shared write path for `update_entity` / `update_entities`: validates,
    /// records undo, writes the slot, and reseeds derived caches, recording
    /// the change instead of bumping geometry.
    fn update_entity_impl(
        &mut self,
        mut entity: EntityType,
        changed: &mut Vec<(Handle, ChangeKind)>,
        block_owners: &mut Vec<Handle>,
        leftovers: &mut Vec<crate::scene::ConstraintLeftovers>,
    ) -> bool {
        let handle = entity.common().handle;
        if self.is_layer_locked(handle) {
            return false;
        }
        let Some(existing) = self.session.document.get_entity(handle) else {
            return false;
        };
        // IPC snapshots omit storage-only payloads (notably Unknown/Extended
        // entities). Preserve them when replacing a clone from a plugin.
        entity.preserve_storage_data_from(existing);
        // The caller edited a snapshot copy; keep the live entity in its block.
        let owner_handle = existing.common().owner_handle;
        entity.common_mut().owner_handle = owner_handle;
        if let (EntityType::MultiLeader(was), EntityType::MultiLeader(label)) =
            (existing, &mut entity)
        {
            crate::entities::multileader_text::follow_edit(was, label, &self.session.document);
        }

        let affects_blocks = matches!(existing, EntityType::Block(_) | EntityType::BlockEnd(_))
            || matches!(&entity, EntityType::Block(_) | EntityType::BlockEnd(_));
        let touched_block_owner = if affects_blocks && !owner_handle.is_null() {
            Some(owner_handle)
        } else {
            self.block_def_owner_if_not_model(owner_handle)
        };

        // A plugin edit may retarget the entity to a novel layer; register it
        // so the edited entity keeps that layer on save instead of collapsing
        // to layer 0 in the reopened file (#252).
        let new_layer = entity.common().layer.clone();
        let creates_layer = self.session.is_recording_undo()
            && !new_layer.trim().is_empty()
            && !self.session.document.layers.contains(&new_layer);
        self.ensure_layer(&new_layer);

        // Rebuild the derived-model seeds from the new entity (as add_entity).
        let seeds = self.model_seeds(&entity);

        // Delta-undo: capture the entity's pre-edit image (before the slot is
        // overwritten) so an undo can restore it, and poison if this replace
        // also created a layer or crossed a block boundary.
        if self.session.is_recording_undo() {
            let before = self.session.document.get_entity_arc(handle);
            self.record_undo_before(handle, before);
            if creates_layer || affects_blocks {
                self.session.poison_undo_recording();
            }
        }

        if let Some(before) = self.session.document.get_entity_arc(handle) {
            leftovers.push(self.follow_constraint_edit(&before, &entity));
        }

        // Write the new entity into the live slot.
        let Some(slot) = self.session.document.get_entity_mut(handle) else {
            return false;
        };
        *slot = entity;
        self.note_dependency_changes(&[(handle, ChangeKind::Modified)]);
        self.invalidate_association_hints();

        // Drop stale derived caches for this handle, then reseed for the new
        // entity's type (which may differ from the old one).
        self.models.hatches.remove(&handle);
        self.models.images.remove(&handle);
        self.models.meshes.remove(&handle);
        self.models.solid_models.remove(&handle);
        self.place_model_seeds(handle, seeds);

        if affects_blocks {
            self.mark_entity_dirty(handle);
        }
        if let Some(br) = touched_block_owner {
            block_owners.push(br);
        }
        changed.push((handle, ChangeKind::Modified));
        true
    }

    /// Rebuild the per-entity derived caches (hatch fill / raster image / solid
    /// mesh) for a single handle from whatever entity currently lives at it —
    /// or drop them all if the handle is now absent. Mirrors the reseed block in
    /// [`Scene::update_entity`]; used by delta-undo when it re-applies an
    /// entity's before / after image so the fills and meshes follow.
    /// Rebuild every underlay's raster and wire, after a setting they draw
    /// or snap by (PDFOSNAP / UOSNAP) changed.
    pub fn reseed_underlays(&mut self) {
        let handles: Vec<Handle> = self
            .session.document
            .entities()
            .filter(|entity| matches!(entity, EntityType::Underlay(_)))
            .map(|entity| entity.common().handle)
            .collect();
        // The bump draws each picture again (its loop over the modified
        // image-bearing objects): drawing it here first too made every
        // zoom step cost two renders of each picture.
        let changes: Vec<_> = handles
            .iter()
            .map(|handle| (*handle, crate::scene::ChangeKind::Modified))
            .collect();
        self.bump_entities(&changes);
    }

    /// Rebuild every OLE picture's raster, after the view scale it follows
    /// moved.
    #[cfg(target_arch = "wasm32")]
    pub fn reseed_ole_frames(&mut self) {
        let handles: Vec<Handle> = self
            .session.document
            .entities()
            .filter(|entity| matches!(entity, EntityType::Ole2Frame(_)))
            .map(|entity| entity.common().handle)
            .collect();
        // The bump draws each picture again (its loop over the modified
        // image-bearing objects): drawing it here first too made every
        // zoom step cost two renders of each picture.
        let changes: Vec<_> = handles
            .iter()
            .map(|handle| (*handle, crate::scene::ChangeKind::Modified))
            .collect();
        self.bump_entities(&changes);
    }

    pub fn reseed_derived_caches(&mut self, handle: Handle) {
        let (hatch_seed, image_seed) = match self.session.document.get_entity(handle) {
            None => (None, None),
            Some(entity) => {
                let hatch_seed = if let EntityType::Hatch(dxf) = entity {
                    let color = self.render_style(entity).0;
                    Self::hatch_model_from_dxf(dxf, color)
                } else if let EntityType::Solid(solid) = entity {
                    let color = self.render_style(entity).0;
                    Some(Self::solid_hatch_model(solid, color))
                } else {
                    None
                };
                let image_seed = self.image_seed_for(entity);
                (hatch_seed, image_seed)
            }
        };
        self.models.hatches.remove(&handle);
        self.models.images.remove(&handle);
        self.models.meshes.remove(&handle);
        self.models.solid_models.remove(&handle);
        if let Some(mut model) = hatch_seed {
            model.entity = Some(handle);
            self.models.hatches.insert(handle, model);
        }
        if let Some(model) = image_seed {
            self.models.images.insert(handle, model);
        }
        self.refresh_meshes_for_handles(&[handle]);
        self.restore_solid_models(&[handle]);
    }

    pub fn restore_solid_models(&mut self, handles: &[Handle]) {
        /// The box around a body's surface, from a coarse tessellation.
        fn body_box(body: &ocs_solid::model::Brep) -> Option<([f64; 3], [f64; 3])> {
            if let Ok(found) = ocs_solid::model::bounds(body) {
                return Some(found);
            }
            let mesh = crate::scene::model::solid_model::tessellate(body, crate::scene::model::solid_model::DisplayTolerance::new(0.5))?;
            let mut points = mesh.positions.iter().copied();
            let first = points.next()?;
            Some(points.fold((first, first), |(lo, hi), p| {
                (
                    [lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])],
                    [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])],
                )
            }))
        }
        /// Whether two bodies fill the same box, to a hundredth of its size
        /// (the coarse tessellation cuts curved sides differently).
        fn same_place(a: &ocs_solid::model::Brep, b: &ocs_solid::model::Brep) -> bool {
            let (Some((alo, ahi)), Some((blo, bhi))) = (body_box(a), body_box(b)) else {
                return true;
            };
            let size = (0..3).map(|k| ahi[k] - alo[k]).fold(0.0_f64, f64::max);
            let slack = size * 1e-2 + 1e-9;
            (0..3).all(|k| (alo[k] - blo[k]).abs() <= slack && (ahi[k] - bhi[k]).abs() <= slack)
        }

        let bodies: Vec<(Handle, ocs_solid::model::Brep)> = handles
            .iter()
            .filter(|handle| !self.models.solid_models.contains_key(handle))
            .filter_map(|&handle| {
                let tree = self.session.document.solid_history_tree(handle);
                let rebuilt = || {
                    tree.as_ref()
                        .and_then(|tree| ocs_solid::rebuild_history_tree(tree).ok())
                };
                let stored = || match self.session.document.get_entity(handle) {
                    Some(EntityType::Solid3D(solid)) => {
                        crate::scene::convert::solid3d_tess::solid_record(solid)
                    }
                    Some(EntityType::Region(region)) => {
                        crate::scene::convert::solid3d_tess::region_record(region)
                    }
                    Some(EntityType::Surface(surface)) => {
                        crate::scene::convert::solid3d_tess::surface_record(surface)
                    }
                    _ => None,
                };
                // A composite's saved body is what its booleans produced;
                // replaying them is for edits, not for reading the file.
                let body = if tree.as_ref().is_some_and(|tree| tree.has_boolean()) {
                    stored().or_else(rebuilt)
                } else {
                    match (rebuilt(), stored()) {
                        // A history that no longer matches the saved body
                        // (moved by a path that left it behind) would cut or
                        // join the solid where it is not drawn.
                        (Some(rebuilt), Some(stored)) if !same_place(&rebuilt, &stored) => {
                            Some(stored)
                        }
                        (rebuilt, stored) => rebuilt.or(stored),
                    }
                }?;
                Some((handle, body))
            })
            .collect();
        self.models.solid_models.extend(bodies);
    }

    /// Re-tessellate only the named ACIS entities. The former edit path
    /// cleared and rebuilt every solid in the drawing when one selected solid
    /// moved or was copied.
    pub fn refresh_meshes_for_handles(&mut self, handles: &[Handle]) {
        if handles.is_empty() {
            return;
        }
        let mesh_entities: Vec<(Handle, std::sync::Arc<EntityType>)> = handles
            .iter()
            .filter_map(|&handle| {
                let entity = self.session.document.get_entity_arc(handle)?;
                matches!(
                    entity.as_ref(),
                    EntityType::Solid3D(_)
                        | EntityType::Region(_)
                        | EntityType::Body(_)
                        | EntityType::Surface(_)
                        | EntityType::Mesh(_)
                        | EntityType::PolygonMesh(_)
                        | EntityType::PolyfaceMesh(_)
                )
                .then_some((handle, entity))
            })
            .collect();
        for handle in handles {
            self.models.meshes.remove(handle);
            self.models.block_meshes.remove(handle);
            self.models.solid_models.remove(handle);
            self.models.pending_meshes.remove(handle);
        }
        // The overwhelmingly common Undo/Redo target is 2-D geometry. Return
        // before scanning every Layout object just to discover there is no mesh
        // to rebuild.
        if mesh_entities.is_empty() {
            return;
        }
        let layout_blocks: std::collections::HashSet<Handle> = self
            .session.document
            .objects
            .values()
            .filter_map(|o| match o {
                document::objects::ObjectType::Layout(l) if !l.block_record.is_null() => {
                    Some(l.block_record)
                }
                _ => None,
            })
            .collect();
        let entries: Vec<(Handle, std::sync::Arc<EntityType>, [f32; 4], bool)> = mesh_entities
            .into_iter()
            .map(|(handle, entity)| {
                let color = self.render_style(entity.as_ref()).0;
                let top_level = layout_blocks.contains(&entity.common().owner_handle);
                (handle, entity, color, top_level)
            })
            .collect();
        let facet_res = self.session.document.header.facet_resolution;
        let chordal_deflection =
            crate::entities::solid3d::display_deflection(&self.session.document.header, facet_res);
        let reduced = crate::entities::solid3d::reduced_blocks(&self.session.document);
        let isolines =
            crate::entities::solid3d::clamp_header_isolines(self.session.document.header.isolines);
        let edge_smooth = self.display_settings.edge_smooth;
        use crate::par::prelude::*;
        let built: Vec<(Handle, MeshLodSet, bool)> = entries
            .into_par_iter()
            .filter_map(|(handle, entity, color, top_level)| {
                crate::scene::convert::solid3d_tess::tessellate_volume(
                    entity.as_ref(),
                    color,
                    facet_res,
                    crate::entities::solid3d::placed_deflection(
                        chordal_deflection,
                        &reduced,
                        entity.common().owner_handle,
                    ),
                    isolines,
                    edge_smooth,
                )
                .map(|mut mesh| {
                    crate::scene::model::material_model::resolve_material_with_base(
                        &self.session.document,
                        entity.as_ref(),
                        color,
                        None,
                        self.models.material_base_dir.as_deref(),
                    )
                    .apply_to_with_face_overrides(
                        &mut mesh,
                        &self.session.document,
                        self.models.material_base_dir.as_deref(),
                    );
                    crate::scene::model::visual_style_model::apply_mesh_visual_style(
                        &mut mesh,
                        &self.session.document,
                        entity.as_ref(),
                    );
                    let mesh = if top_level {
                        offset_mesh_lod_set(mesh)
                    } else {
                        mesh
                    };
                    (handle, mesh, top_level)
                })
            })
            .collect();
        for (handle, mut mesh, top_level) in built {
            if top_level {
                self.models.meshes.insert(handle, mesh);
            } else {
                mesh.prepare_instance_source(handle);
                self.models.block_meshes.insert(handle, mesh);
            }
        }
    }

    /// Returns the RGBA color for the given layer name.
    pub fn layer_color(&self, layer: &str) -> [f32; 4] {
        let layer_entry = self.session.document.layers.get(layer);
        let color = layer_entry
            .map(|l| &l.color)
            .unwrap_or(&document::types::Color::WHITE);
        let [r, g, b, _] = crate::scene::convert::tess_util::aci_to_rgba(color);
        let alpha = layer_entry
            .map(|layer| 1.0 - layer.transparency.as_percent() as f32)
            .unwrap_or(1.0);
        [r, g, b, alpha]
    }

    /// Remove an erased image's owned reactor, retaining its shared definition.
    pub(super) fn remove_image_definition_reactor(&mut self, handle: Handle) {
        let Some(EntityType::RasterImage(img)) = self.session.document.get_entity(handle) else {
            return;
        };
        let Some(reactor) = img.definition_reactor_handle else {
            return;
        };
        if !matches!(self.session.document.objects.get(&reactor),
            Some(ObjectType::ImageDefinitionReactor(r)) if r.owner == handle)
        {
            return;
        }
        let definition = img.definition_handle;
        if self.session.is_recording_undo() {
            for h in [Some(reactor), definition].into_iter().flatten() {
                let before = self.session.document.objects.get(&h).cloned();
                self.session.record_undo_object_before(h, before);
            }
        }
        self.session.document.objects.remove(&reactor);
        if let Some(ObjectType::ImageDefinition(def)) =
            definition.and_then(|h| self.session.document.objects.get_mut(&h))
        {
            def.reactors.retain(|h| *h != reactor);
        }
    }

    pub fn clear_derived_caches_for(&mut self, handle: Handle) {
        self.models.hatches.remove(&handle);
        self.models.images.remove(&handle);
        self.models.meshes.remove(&handle);
        self.models.block_meshes.remove(&handle);
        self.models.solid_models.remove(&handle);
    }

    /// Decode and cache all RasterImage entities from the current document.
    /// Silently skips images whose files cannot be read.
    pub fn populate_images_from_document(&mut self) {
        self.populate_images_from_document_unbumped();
        self.bump_geometry();
    }

    /// Web drop flow: `names` are raster files whose bytes were just
    /// registered (name-keyed). When this drawing references one of them by
    /// name but carries no model for it — the reference pointed at the
    /// author's machine and was unresolvable at open time — rebuild the image
    /// models so the entity finally renders. Returns whether a rebuild ran.
    pub fn resolve_registered_image_names(&mut self, names: &[String]) -> bool {
        let matches_name = |img: &document::entities::RasterImage| {
            names
                .iter()
                .any(|name| crate::scene::model::image_model::same_file_name(&img.file_path, name))
        };
        let unresolved = self.session.document.entities().any(|entity| match entity {
            EntityType::RasterImage(img) => {
                matches_name(img) && !self.models.images.contains_key(&img.common.handle)
            }
            _ => false,
        });
        if unresolved {
            self.populate_images_from_document();
        }
        unresolved
    }

    /// Rebuild the image models after a change that reaches only pictures
    /// (an image's path, a reload), leaving out those `hidden` says are
    /// unloaded. Like a finished reseed, this takes no geometry bump when
    /// every picture it draws was drawn before: the wires, draw order and
    /// spatial index are untouched, and the fresh pictures go into the
    /// cached gathered lists in place. On a drawing of millions of objects
    /// the bump is a full rebuild that holds the window for seconds. A
    /// picture drawn for the first time is not in any cached list, so then
    /// only the image lists are gathered again.
    pub fn refresh_images_in_place(&mut self, hidden: impl Fn(&EntityType) -> bool) {
        let before: rustc_hash::FxHashSet<Handle> = self.models.images.keys().copied().collect();
        let epoch = self.epochs.geometry_epoch;
        // Which images a zoom step reads again is found once per geometry
        // epoch; with no bump here, an image that was missing would stay
        // out of it and never be drawn sharper.
        self.raster_refresh.forget_sources();
        self.populate_images_from_document_unbumped();
        let hide: Vec<Handle> = self
            .session
            .document
            .entities()
            .filter(|entity| hidden(entity))
            .map(|entity| entity.common().handle)
            .collect();
        for handle in hide {
            self.models.images.remove(&handle);
        }
        if self.models.images.keys().any(|handle| !before.contains(handle)) {
            // A picture drawn for the first time is in no cached list: drop
            // the gathered image lists so the next frame gathers them again.
            // The wires, draw order and spatial index stay as they are.
            self.caches.image_cache.borrow_mut().clear();
            self.caches.frozen_image_cache.borrow_mut().clear();
            self.caches.paper_sheet_render_cache.borrow_mut().clear();
            return;
        }
        let mut handles: Vec<Handle> = before.into_iter().collect();
        handles.sort_unstable_by_key(|handle| handle.value());
        self.patch_image_caches(epoch, &handles);
    }

    fn populate_images_from_document_unbumped(&mut self) {
        self.models.images.clear();
        let entries: Vec<(Handle, document::entities::EntityType)> = self
            .session.document
            .entities()
            .filter(|e| {
                matches!(
                    e,
                    EntityType::RasterImage(_) | EntityType::Ole2Frame(_) | EntityType::Underlay(_)
                )
            })
            .map(|e| (e.common().handle, e.clone()))
            .collect();
        // Decode each referenced picture once, all at the same time: many
        // placements share a few large files (clipped orthophotos), and the
        // models below then find them in the cache instead of decoding one
        // file after another.
        let mut paths: Vec<&str> = entries
            .iter()
            .filter_map(|(_, entity)| match entity {
                EntityType::RasterImage(img) if img.is_visible() => Some(img.file_path.as_str()),
                _ => None,
            })
            .collect();
        paths.sort_unstable();
        paths.dedup();
        if paths.len() > 1 {
            use crate::par::prelude::*;
            paths.into_par_iter().for_each(|path| {
                let _ = crate::media::image_source::resolve_image(path);
            });
        }
        for (handle, entity) in entries {
            if let Some(model) = self.image_seed_for(&entity) {
                self.models.images.insert(handle, model);
            }
        }
    }

    /// Rebuild the cached fill model (hatch / DXF SOLID) for `handle` after
    /// its document entity was edited in place. The fill models are prebuilt
    /// at load, so a pattern-scale / background / boundary edit stays
    /// invisible until the cached model is refreshed (#415).
    pub fn refresh_fill_model(&mut self, handle: Handle) {
        let contextual = self.session.document.get_entity(handle).map(|entity| {
            crate::scene::annotative::entity_for_annotation_context(
                &self.session.document,
                entity,
                self.displayed_annotation_scale_handle(),
            )
        });
        let new_model = match contextual.as_deref() {
            Some(EntityType::Hatch(dxf)) => {
                let color = convert::tess_util::aci_to_rgba(&dxf.common.color);
                Self::hatch_model_from_dxf(dxf, color)
            }
            Some(EntityType::Solid(s)) => {
                let color = convert::tess_util::aci_to_rgba(&s.common.color);
                Some(Self::solid_hatch_model(s, color))
            }
            _ => None,
        };
        if let Some(mut model) = new_model {
            model.entity = Some(handle);
            self.models.hatches.insert(handle, model);
        }
    }

    pub fn populate_hatches_from_document(&mut self) {
        self.populate_hatches_from_document_unbumped();
        self.bump_geometry();
    }

    fn populate_hatches_from_document_unbumped(&mut self) {
        self.models.hatches.clear();

        let entries: Vec<(Handle, EntityType)> = self
            .session.document
            .entities()
            .filter_map(|e| match e {
                EntityType::Hatch(h) => Some((
                    h.common.handle,
                    crate::scene::annotative::entity_for_annotation_context(
                        &self.session.document,
                        e,
                        self.displayed_annotation_scale_handle(),
                    )
                    .into_owned(),
                )),
                EntityType::Solid(s) => Some((s.common.handle, e.clone())),
                _ => None,
            })
            .collect();

        use crate::par::prelude::*;
        self.models.hatches = entries
            .into_par_iter()
            .filter_map(|(handle, kind)| {
                // Paper-space entities live in sheet coordinates — world_offset must not
                let mut model = match &kind {
                    EntityType::Hatch(dxf) => {
                        let color = convert::tess_util::aci_to_rgba(&dxf.common.color);
                        Self::hatch_model_from_dxf(dxf, color)
                    }
                    EntityType::Solid(solid) => {
                        let color = convert::tess_util::aci_to_rgba(&solid.common.color);
                        Some(Self::solid_hatch_model(solid, color))
                    }
                    _ => None,
                };
                if let Some(m) = model.as_mut() {
                    m.entity = Some(handle);
                }
                model.map(|m| (handle, m))
            })
            .collect();
    }

    /// ImageModel for an image-bearing entity. `None` when it cannot decode.
    pub(super) fn image_seed_for(
        &self,
        entity: &document::entities::EntityType,
    ) -> Option<ImageModel> {
        match entity {
            EntityType::RasterImage(img) => match self.raster_input_for(entity) {
                Some(input) => self.render_raster_input(&input),
                None => ImageModel::from_raster_image(img),
            },
            EntityType::Ole2Frame(_) | EntityType::Underlay(_) => {
                let input = self.raster_input_for(entity)?;
                self.render_raster_input(&input)
            }
            _ => None,
        }
    }

    /// A PDF underlay's image for a plot, drawn at print resolution, a DWF
    /// underlay's whole, and an OLE metafile's, not as the view shows it;
    /// `None` for anything else, which plots as it is shown.
    pub(super) fn print_underlay_image(
        &self,
        entity: &document::entities::EntityType,
    ) -> Option<ImageModel> {
        if let EntityType::Ole2Frame(ole) = entity {
            let shown = self.models.images.get(&ole.common.handle)?;
            return ImageModel::from_ole2frame_for_print(ole).map(|model| ImageModel {
                render_instance: shown.render_instance,
                draw_depth: shown.draw_depth,
                ..model
            });
        }
        let EntityType::Underlay(u) = entity else {
            return None;
        };
        let Some(document::objects::ObjectType::UnderlayDefinition(def)) =
            self.session.document.objects.get(&u.definition_handle)
        else {
            return None;
        };
        if def.underlay_type == document::entities::UnderlayType::Dgn {
            return None;
        }
        // A plot is on white paper, whatever the background on screen is: the
        // background adjustment would turn the page's black ink nearly white
        // for a dark one.
        ImageModel::from_underlay_for_print(u, def, [1.0; 4])
    }

    /// VSEDGESMOOTH: draw mesh edges at `degrees`; the meshes are built
    /// again when the angle changes (block definitions hold meshes too).
    pub fn set_edge_smooth(&mut self, degrees: f32) {
        let degrees = degrees.clamp(0.0, 180.0);
        if (self.display_settings.edge_smooth - degrees).abs() > f32::EPSILON {
            self.display_settings.edge_smooth = degrees;
            self.populate_meshes_from_document();
        }
    }

    pub fn populate_meshes_from_document(&mut self) {
        self.populate_meshes_impl(false, true);
    }

    /// Like [`populate_meshes_from_document`] but tessellates only solids
    /// whose handle is not already cached — the existing meshes are kept.
    ///
    /// Used after an XREF merge: the host document's solids were already
    /// tessellated by the background loader, and the merge assigns brand-new
    /// handles to every imported xref entity (see `merge_xref_into_block`),
    /// so cached handles are guaranteed to be host solids. This turns the
    /// post-xref pass from "re-tessellate host + all xrefs" into "tessellate
    /// only the newly merged xref solids" — the dominant cost when a drawing
    /// attaches several large xrefs. (#203)
    pub fn populate_missing_meshes_from_document(&mut self) {
        self.populate_meshes_impl(true, true);
    }

    fn populate_meshes_impl(&mut self, incremental: bool, bump: bool) {
        if !incremental {
            self.models.meshes.clear();
            self.models.block_meshes.clear();
            // The B-rep cache follows the entities too: an undo that rebuilds
            // everything left the undone fillet's body here, and the next
            // edge operation brought it back (#1107). Restored on demand.
            self.models.solid_models.clear();
        }
        // BLOCK-entity handles of the layout (model + paper) blocks. A solid
        // owned by one of these is top-level; anything else lives in a block
        // definition and is instanced per INSERT instead. (#123)
        let layout_blocks: std::collections::HashSet<Handle> = self
            .session.document
            .objects
            .values()
            .filter_map(|o| match o {
                document::objects::ObjectType::Layout(l) if !l.block_record.is_null() => {
                    Some(l.block_record)
                }
                _ => None,
            })
            .collect();
        // Resolve color through `render_style` so the same bg adaptation
        // wires use kicks in (pure black on dark bg → white, pure white
        // on light bg → black). Without this, ACIS meshes ignore
        // `adapt_to_bg` and stay invisible against matching bg colours.
        let entries: Vec<(Handle, &EntityType, [f32; 4], bool)> = self
            .session.document
            .entities()
            .filter_map(|e| match e {
                EntityType::Solid3D(_)
                | EntityType::Region(_)
                | EntityType::Body(_)
                | EntityType::Surface(_)
                | EntityType::Mesh(_)
                | EntityType::PolygonMesh(_)
                | EntityType::PolyfaceMesh(_) => {
                    let handle = e.common().handle;
                    // Its mesh is being built off the UI thread: never here.
                    if self.models.pending_meshes.contains(&handle) {
                        return None;
                    }
                    // Incremental (post-xref) pass: leave already-tessellated
                    // host solids untouched, only build the newly merged ones.
                    if incremental
                        && (self.models.meshes.contains_key(&handle)
                            || self.models.block_meshes.contains_key(&handle))
                    {
                        return None;
                    }
                    let color = self.render_style(e).0;
                    let top_level = layout_blocks.contains(&e.common().owner_handle);
                    Some((handle, e, color, top_level))
                }
                _ => None,
            })
            .collect();

        use crate::par::prelude::*;
        let facet_res = self.session.document.header.facet_resolution;
        let chordal_deflection =
            crate::entities::solid3d::display_deflection(&self.session.document.header, facet_res);
        let reduced = crate::entities::solid3d::reduced_blocks(&self.session.document);
        let isolines =
            crate::entities::solid3d::clamp_header_isolines(self.session.document.header.isolines);
        let edge_smooth = self.display_settings.edge_smooth;
        // Top-level solids: offset into the render frame, drawn flat.
        // Block-definition solids: keep block-local coords for per-INSERT
        // instancing (no offset applied here).
        let built: Vec<(Handle, MeshLodSet, bool)> = entries
            .into_par_iter()
            .filter_map(|(handle, entity, color, top_level)| {
                crate::scene::convert::solid3d_tess::tessellate_volume(
                    entity,
                    color,
                    facet_res,
                    crate::entities::solid3d::placed_deflection(
                        chordal_deflection,
                        &reduced,
                        entity.common().owner_handle,
                    ),
                    isolines,
                    edge_smooth,
                )
                .map(|mut mesh| {
                    let material = crate::scene::model::material_model::resolve_material_with_base(
                        &self.session.document,
                        entity,
                        color,
                        None,
                        self.models.material_base_dir.as_deref(),
                    );
                    material.apply_to_with_face_overrides(
                        &mut mesh,
                        &self.session.document,
                        self.models.material_base_dir.as_deref(),
                    );
                    crate::scene::model::visual_style_model::apply_mesh_visual_style(
                        &mut mesh,
                        &self.session.document,
                        entity,
                    );
                    let mesh = if top_level {
                        offset_mesh_lod_set(mesh)
                    } else {
                        mesh
                    };
                    (handle, mesh, top_level)
                })
            })
            .collect();
        // An incremental pass that found nothing new changed no mesh, so it
        // must not force a whole-drawing rebuild (every paste runs one).
        let changed = !incremental || !built.is_empty();
        for (handle, mut m, top_level) in built {
            if top_level {
                self.models.meshes.insert(handle, m);
            } else {
                m.prepare_instance_source(handle);
                self.models.block_meshes.insert(handle, m);
            }
        }

        if bump && changed {
            self.bump_geometry();
        }
    }

    /// Rebuild hatch / image / mesh caches after the document is modified
    /// outside the normal `add_entity` path (e.g. REFCLOSE SAVE).
    pub fn rebuild_derived_caches(&mut self) {
        self.rebuild_derived_models();
        self.bump_geometry();
        ocs_base::memory_trim::trim_soon();
    }

    fn rebuild_derived_models(&mut self) {
        self.invalidate_dependency_index();
        self.populate_hatches_from_document_unbumped();
        self.populate_images_from_document_unbumped();
        self.populate_meshes_impl(false, false);
    }

    /// Removing the REFEDIT fade needs a new resident assembly, but only
    /// placements of the reloaded reference need new tessellation.
    pub fn rebuild_after_refedit(&mut self, redraw: Option<block_service::RefeditRedraw>) {
        let Some(redraw) = redraw else {
            self.rebuild_derived_caches();
            return;
        };
        self.rebuild_derived_models();
        self.mark_block_definitions_dirty(redraw.definitions);
        for root in redraw.roots {
            self.mark_entity_dirty(root);
        }
        self.content_hints.has_associative_centers.set(None);
        self.bump_geometry_no_blocks();
        if let Some(cache) = self.caches.draw_depth_cache.get_mut() {
            cache.refedit_reload = Some(self.epochs.geometry_epoch);
        }
        ocs_base::memory_trim::trim_soon();
    }

    pub fn add_hatch(
        &mut self,
        model: HatchModel,
        layer: Option<&str>,
        entity_style: Option<(document::types::Color, document::types::Transparency)>,
    ) -> Handle {
        let entity = self.hatch_entity(model, layer, entity_style);
        self.add_entity(entity)
    }

    /// The hatch entity that draws `model`, not yet in the drawing.
    pub fn hatch_entity(
        &self,
        model: HatchModel,
        layer: Option<&str>,
        entity_style: Option<(document::types::Color, document::types::Transparency)>,
    ) -> EntityType {
        let mut dxf = DxfHatch::new();
        dxf.style = model.style;
        if let Some(plane) = model.fill_plane {
            let x = glam::DVec3::from_array(plane.x_axis);
            let y = glam::DVec3::from_array(plane.y_axis);
            let normal = x.cross(y).normalize_or(glam::DVec3::Z);
            dxf.normal = document::types::Vector3::new(normal.x, normal.y, normal.z);
            dxf.elevation = glam::DVec3::from_array(plane.origin).dot(normal);
        }
        dxf.is_solid = matches!(
            model.pattern,
            crate::scene::model::hatch_model::HatchPattern::Solid
        );
        // Persist analytic command geometry when available.
        if let Some(paths) = model.boundary_paths.as_deref() {
            dxf.paths = paths.clone();
        } else {
            dxf.paths = Self::boundary_paths_of(&model);
        }
        dxf.is_associative = dxf
            .paths
            .iter()
            .any(|path| !path.boundary_handles.is_empty());
        let pattern_scale = if model.scale.abs() > 1e-6 {
            model.scale as f64
        } else {
            1.0
        };
        let pattern_origin = model
            .fill_plane_boundary
            .as_deref()
            .and_then(|points| {
                points
                    .iter()
                    .find(|point| point[0].is_finite() && point[1].is_finite())
            })
            .map(|point| [point[0] as f64, point[1] as f64])
            .unwrap_or(model.world_origin);
        if let crate::scene::model::hatch_model::HatchPattern::Pattern(families) = &model.pattern {
            dxf.pattern = stored_pattern(&model, families, pattern_origin, pattern_scale);
        }
        dxf.pattern_angle = model.angle_offset as f64;
        dxf.pattern_scale = pattern_scale;
        // A gradient fill must be encoded on the DXF entity itself: the render
        // model is rebuilt from the entity below (`add_entity` →
        // `hatch_model_from_dxf`), so a gradient kept only on the command's
        // model silently degraded to a plain pattern hatch.
        if let crate::scene::model::hatch_model::HatchPattern::Gradient {
            angle_deg,
            color2,
            kind,
            invert,
            shift,
            ..
        } = &model.pattern
        {
            let to_color = |c: [f32; 4]| document::types::Color::Rgb {
                r: (c[0] * 255.0).round().clamp(0.0, 255.0) as u8,
                g: (c[1] * 255.0).round().clamp(0.0, 255.0) as u8,
                b: (c[2] * 255.0).round().clamp(0.0, 255.0) as u8,
            };
            dxf.is_solid = true;
            dxf.gradient_color.enabled = true;
            dxf.gradient_color.name = kind.dxf_name(*invert).to_string();
            // Keep both persisted angle fields aligned.
            dxf.pattern_angle = (*angle_deg as f64).to_radians();
            dxf.gradient_color.angle = (*angle_deg as f64).to_radians();
            dxf.gradient_color.shift = *shift as f64;
            dxf.gradient_color.is_single_color = false;
            // Linear has no INV name in the standard set: persist an inverted
            // linear by swapping the colour stops instead.
            let (c0, c1) = if *invert
                && matches!(kind, crate::scene::model::hatch_model::GradientKind::Linear)
            {
                (*color2, model.color)
            } else {
                (model.color, *color2)
            };
            dxf.gradient_color.colors = vec![
                document::entities::hatch::GradientColorEntry {
                    value: 0.0,
                    color: to_color(c0),
                    ..Default::default()
                },
                document::entities::hatch::GradientColorEntry {
                    value: 1.0,
                    color: to_color(c1),
                    ..Default::default()
                },
            ];
        }
        // `add_entity` already builds the render model from the DXF entity via
        // `hatch_model_from_dxf` and inserts it with a correct `world_origin`
        // (AABB-centred) for the relative-to-eye fill. The command-built `model`
        // carries `world_origin: [0, 0]`, which after the world_offset removal
        // leaves the fill mis-placed and effectively invisible until a later
        // edit rebuilds it from the DXF — so keep the seed, don't overwrite it.
        if let Some(origin) = model.pattern_origin {
            dxf.record_pattern_origin(Vector2::new(origin[0], origin[1]));
        }
        let mut entity = EntityType::Hatch(Box::new(dxf));

        if let Some(layer) = layer {
            entity.as_entity_mut().set_layer(layer.to_string());
        }
        if let Some((color, transparency)) = entity_style {
            entity.common_mut().color = color;
            entity.common_mut().transparency = transparency;
        } else {
            entity.common_mut().transparency = self.session.document.current_entity_transparency();
        }

        entity
    }

    /// The boundary paths of a model that keeps none: every ring rebuilt
    /// from its render offsets.
    fn boundary_paths_of(model: &HatchModel) -> Vec<BoundaryPath> {
        let mut paths = Vec::new();
        let reconstructed_wcs: Vec<[f64; 2]> = if model.boundary_wcs.is_none() {
            let [wx, wy] = model.world_origin;
            model
                .boundary
                .iter()
                .map(|&[x, y]| {
                    if x.is_finite() && y.is_finite() {
                        [x as f64 + wx, y as f64 + wy]
                    } else {
                        [f64::NAN, f64::NAN]
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        let wcs = model
            .boundary_wcs
            .as_deref()
            .map(|points| points.as_slice())
            .unwrap_or(reconstructed_wcs.as_slice());
        let mut ring: Vec<Vector2> = Vec::new();
        let mut first = true;
        let mut ring_index = 0usize;
        let mut push_ring = |r: &mut Vec<Vector2>, is_outer: bool, index: usize| {
            if !r.is_empty() {
                let edge = PolylineEdge::new(std::mem::take(r), true);
                let handles: Vec<_> = model
                    .boundary_sources
                    .as_deref()
                    .and_then(|sources| sources.get(index))
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|handle| handle.is_valid())
                    .collect();
                let mut bits = 0;
                if is_outer {
                    bits |= document::entities::hatch::BoundaryPathFlags::OUTERMOST.bits();
                    bits |= document::entities::hatch::BoundaryPathFlags::EXTERNAL.bits();
                }
                let mut path = BoundaryPath::with_flags(
                    document::entities::hatch::BoundaryPathFlags::from_bits(bits),
                );
                path.add_edge(BoundaryEdge::Polyline(edge));
                for handle in handles {
                    path.add_boundary_handle(handle);
                }
                paths.push(path);
            }
        };
        for &[x, y] in wcs {
            if x.is_finite() && y.is_finite() {
                ring.push(Vector2::new(x, y));
            } else {
                let is_outer = model
                    .boundary_exterior
                    .as_deref()
                    .and_then(|roles| roles.get(ring_index))
                    .copied()
                    .unwrap_or(first);
                first = false;
                if !ring.is_empty() {
                    push_ring(&mut ring, is_outer, ring_index);
                    ring_index += 1;
                }
            }
        }
        let is_outer = model
            .boundary_exterior
            .as_deref()
            .and_then(|roles| roles.get(ring_index))
            .copied()
            .unwrap_or(first);
        push_ring(&mut ring, is_outer, ring_index);
        paths
    }

    pub fn clear(&mut self) {
        self.session.document.record_all_entities_for_transaction();
        self.session.document = Document::new();
        self.replace_selection(HashSet::default());
        self.reset_transient_visibility();
        self.previews.preview_wires = vec![];
        self.previews.preview_text = vec![];
        self.session.current_layout = "Model".to_string();
        self.models.hatches = HashMap::default();
        self.caches.associative_hatch_source_cache.borrow_mut().take();
        self.models.images = HashMap::default();
        self.models.meshes = HashMap::default();
        self.models.block_meshes = HashMap::default();
        self.models.solid_models = HashMap::default();
        *self.view_state.camera.borrow_mut() = Camera::default();
        self.epochs.camera_generation += 1;
        // A brand-new/replaced document has none of these yet — without
        // resetting them, a "new"/"open" (e.g. via automation, which reuses
        // this same reset) would leak the previous document's constraints
        // and named parameters into the fresh one.
        self.session.parametric_constraints.clear();
        self.session.named_parameters = crate::scene::named_parameters::ParameterTable::new();
        // Nor its never-opened layouts: a layout of the next drawing with the
        // same name would be fitted to its page on its first showing, losing
        // the view it was saved with.
        self.layout_setup.unopened_layouts.clear();
        self.bump_constraints_epoch();
        self.bump_geometry();
        self.bump_layout_epoch();
        self.bump_scale_epoch();
    }

    /// Reset to the drawing File → New produces. Every path that starts a
    /// fresh drawing (the New tab, CLEAR, the automation `new` op) goes
    /// through here so they all agree on what a blank drawing contains.
    pub fn reset_to_new_drawing(&mut self) {
        self.clear();
        self.populate_new_drawing_defaults();
    }

    /// What a blank document gets on top of the codec's defaults: the
    /// standard linetypes and a compatible page setup on every paper layout.
    pub fn populate_new_drawing_defaults(&mut self) {
        self.session.document.header.fingerprint_guid = crate::scene::block_authoring::new_guid();
        self.session.document.header.code_page = crate::sys::new_drawing_code_page();
        // Metric before the linetypes go in: they take the drawing's sizes.
        self.session.document.header.measurement = 1;
        crate::catalog::linetypes::populate_document(&mut self.session.document);
        // The visual styles of the reference's new drawing.
        crate::catalog::visual_styles::populate_document(&mut self.session.document);
        // A new drawing is metric, as the reference's new drawing: metre
        // insertion units, metric measurement (set above), and the ISO-25
        // dimension style current. Standard stays available for imperial work.
        self.session.document.header.insertion_units = 6;
        // And the metric template's limits, an A3 sheet from the origin:
        // ZOOM All, and the view a new drawing opens on, show the origin at
        // the lower left (#4517).
        self.session.document.header.model_space_limits_min = document::types::Vector2::new(0.0, 0.0);
        self.session.document.header.model_space_limits_max = document::types::Vector2::new(420.0, 297.0);
        // Its solids are drawn with eight isolines.
        self.session.document.header.isolines = 8;
        let iso = crate::scene::creation_style::ensure_iso_dim_style(&mut self.session.document);
        // The metric template also has an annotative dimension style.
        crate::scene::creation_style::ensure_annotative_dim_style(&mut self.session.document);
        // Its Standard text style draws with Arial, and it has an annotative
        // text style.
        crate::scene::creation_style::ensure_metric_text_styles(&mut self.session.document);
        self.session.document.header.current_dimstyle_name = "ISO-25".to_string();
        crate::scene::creation_style::sync_header_dim_vars(&mut self.session.document);
        // The name alone leaves the header pointing at the previous style, and
        // a DWG writes the current style by handle only.
        self.session.document.header.current_dimstyle_handle = iso;
        // The annotation multiplier depends on those units; Scene::new()
        // left it at the unitless 1, which drew annotative objects 1000x too
        // large until the first CANNOSCALE change shrank them. (#1674)
        self.sync_annotation_scale_from_header();
        let by_block_linetype = self
            .session.document
            .line_types
            .get("ByBlock")
            .map(|linetype| linetype.handle);
        for obj in self.session.document.objects.values_mut() {
            match obj {
                document::objects::ObjectType::Layout(l) if l.name != "Model" => {
                    crate::scene::apply_default_page_setup(l, "");
                    self.layout_setup.unopened_layouts.insert(l.name.clone());
                }
                // The Model tab plots shaded views at normal quality too.
                document::objects::ObjectType::Layout(l) => {
                    l.shade_plot_resolution =
                        document::objects::ShadePlotResolutionLevel::Normal.to_code();
                }
                // The codec's Standard multileader style is sized in inches;
                // the metric template's is in millimetres. Left as-is, a new
                // leader's arrow and landing were a fraction of a millimetre,
                // invisible on a sheet. (#2027)
                document::objects::ObjectType::MultiLeaderStyle(s)
                    if s.name.eq_ignore_ascii_case("Standard") =>
                {
                    s.text_height = 4.0;
                    s.arrowhead_size = 4.0;
                    s.landing_gap = 2.0;
                    s.landing_distance = 8.0;
                    s.break_gap_size = 3.75;
                    // The hidden text alignment spacing follows the text
                    // height, as in the metric template.
                    s.align_space = 4.0;
                    // The rest as the metric template's Standard: its name as
                    // the description, a ByBlock linetype, leader drawn first,
                    // the middle of the top line on both sides, centred top
                    // and bottom attachments, the leader not extended to the
                    // text.
                    s.description = s.name.clone();
                    if by_block_linetype.is_some() {
                        s.line_type_handle = by_block_linetype;
                    }
                    s.multileader_draw_order =
                        document::objects::MultiLeaderDrawOrderType::LeaderFirst;
                    s.text_left_attachment = document::objects::TextAttachmentType::MiddleOfTopLine;
                    s.text_right_attachment =
                        document::objects::TextAttachmentType::MiddleOfTopLine;
                    s.text_top_attachment = document::objects::TextAttachmentType::CenterOfText;
                    s.text_bottom_attachment =
                        document::objects::TextAttachmentType::CenterOfText;
                    s.unknown_flag_298 = false;
                    s.enable_block_scale = true;
                    s.enable_block_rotation = true;
                }
                // Likewise the Standard table style: the metric template's
                // cells are 4.5 high (title 6) with 1.5 margins, not 0.18.
                document::objects::ObjectType::TableStyle(s)
                    if s.name.eq_ignore_ascii_case("Standard") =>
                {
                    s.set_margins(1.5);
                    s.data_row_style.text_height = 4.5;
                    s.header_row_style.text_height = 4.5;
                    s.title_row_style.text_height = 6.0;
                }
                _ => {}
            }
        }
    }
}

/// The linear part of a placement, as a key.
fn linear_bits(matrix: &[[f64; 4]; 4]) -> [u64; 9] {
    [
        matrix[0][0].to_bits(),
        matrix[0][1].to_bits(),
        matrix[0][2].to_bits(),
        matrix[1][0].to_bits(),
        matrix[1][1].to_bits(),
        matrix[1][2].to_bits(),
        matrix[2][0].to_bits(),
        matrix[2][1].to_bits(),
        matrix[2][2].to_bits(),
    ]
}

/// The pattern lines a HATCH stores for the `families` of `model`.
fn stored_pattern(
    model: &HatchModel,
    families: &[crate::scene::model::hatch_model::PatFamily],
    pattern_origin: [f64; 2],
    pattern_scale: f64,
) -> document::entities::HatchPattern {
    let mut pattern = document::entities::HatchPattern::new(&model.name);
    let rotation = model.angle_offset as f64;
    let (rotation_sin, rotation_cos) = rotation.sin_cos();
    for family in families {
        let family_angle = (family.angle_deg as f64).to_radians();
        let angle = family_angle + rotation;
        let (family_sin, family_cos) = family_angle.sin_cos();
        let local_offset_x = family.dx as f64 * family_cos - family.dy as f64 * family_sin;
        let local_offset_y = family.dx as f64 * family_sin + family.dy as f64 * family_cos;
        let base_x = family.x0 as f64 * pattern_scale;
        let base_y = family.y0 as f64 * pattern_scale;
        pattern.lines.push(document::entities::HatchPatternLine {
            angle,
            base_point: Vector2::new(
                pattern_origin[0] + base_x * rotation_cos - base_y * rotation_sin,
                pattern_origin[1] + base_x * rotation_sin + base_y * rotation_cos,
            ),
            offset: Vector2::new(
                (local_offset_x * rotation_cos - local_offset_y * rotation_sin)
                    * pattern_scale,
                (local_offset_x * rotation_sin + local_offset_y * rotation_cos)
                    * pattern_scale,
            ),
            dash_lengths: family
                .dashes
                .iter()
                .map(|dash| *dash as f64 * pattern_scale)
                .collect(),
        });
    }
    pattern
}

#[cfg(test)]
mod image_definition_graph_tests;

#[cfg(test)]
mod attribute_instantiation_tests;

#[cfg(test)]
mod attribute_identity_tests;

// A single-loop boundary has nesting depth zero by definition; `Outer` and
// `Ignore` styles keep it, and `Normal` keeps it. The shortcut in
// `hatch_model_from_dxf` relies on exactly that, so pin it here.
#[cfg(test)]
mod hatch_single_loop_depth_tests;

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    /// The image rasters drawn on this thread, for the tests that count them.
    pub(super) static IMAGE_SEEDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
