use super::*;
pub use crate::entities::block_ref::normalize_block_terminators;

#[derive(Debug, Clone)]
pub struct CreateBlockOptions {
    pub name: String,
    pub handles: Vec<Handle>,
    pub base_point: glam::DVec3,
    pub world_to_block: document::types::Transform,
    pub block_to_world: document::types::Transform,
    pub mode: BlockObjectMode,
    pub annotative: bool,
    pub match_orientation: bool,
    pub scale_uniformly: bool,
    pub allow_exploding: bool,
    pub unit: i16,
    pub description: String,
    pub hyperlink_url: String,
    pub hyperlink_desc: String,
    pub redefine: bool,
}

/// Order sampled boundary edges into one tip-to-tail loop.
pub(super) fn chain_path_edges(polys: Vec<Vec<[f64; 2]>>) -> Vec<[f64; 2]> {
    chain_path_edges_with_directions(polys).0
}

pub(super) fn chain_path_edges_with_directions(
    polys: Vec<Vec<[f64; 2]>>,
) -> (Vec<[f64; 2]>, Vec<f64>) {
    let d2 = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2);
    let mut directions = vec![0.0; polys.len()];
    let mut polys: Vec<_> = polys
        .into_iter()
        .enumerate()
        .filter(|(_, points)| !points.is_empty())
        .collect();
    if polys.is_empty() {
        return (Vec::new(), directions);
    }
    let (first_index, first) = polys.swap_remove(0);
    directions[first_index] = 1.0;
    let mut chain: std::collections::VecDeque<[f64; 2]> = first.into();
    while !polys.is_empty() {
        let head = *chain.front().unwrap();
        let tail = *chain.back().unwrap();
        // (distance, index, reverse-points, attach-at-front)
        let mut best = (f64::MAX, 0usize, false, false);
        for (i, (_, p)) in polys.iter().enumerate() {
            let s = p[0];
            let e = *p.last().unwrap();
            let candidates = [
                (d2(tail, s), i, false, false),
                (d2(tail, e), i, true, false),
                (d2(head, e), i, false, true),
                (d2(head, s), i, true, true),
            ];
            // Most edges cannot improve the current match. Reject them
            // together before updating the index and orientation.
            if !candidates.iter().any(|c| c.0 < best.0) {
                continue;
            }
            for c in candidates {
                if c.0 < best.0 {
                    best = c;
                }
            }
            // No later edge can beat the first exact join. Strict comparison
            // above preserves the original choice when several ends coincide.
            if best.0 == 0.0 {
                break;
            }
        }
        let (_, idx, rev, at_front) = best;
        let (original_index, mut p) = polys.swap_remove(idx);
        directions[original_index] = if rev { -1.0 } else { 1.0 };
        if rev {
            p.reverse();
        }
        if at_front {
            if d2(p[p.len() - 1], head) < 1e-18 {
                p.pop();
            }
            for q in p.into_iter().rev() {
                chain.push_front(q);
            }
        } else {
            let mut it = p.into_iter();
            if let Some(first) = it.next() {
                if d2(first, tail) >= 1e-18 {
                    chain.push_back(first);
                }
            }
            chain.extend(it);
        }
    }
    (chain.into(), directions)
}

#[cfg(test)]
mod path_edge_tests {
    use super::chain_path_edges_with_directions;

    #[test]
    fn hatch_edge_joins_keep_tie_order_reversals_and_gaps() {
        let (a, b, c, d) = ([0., 0.], [1., 0.], [2., 0.], [2., 1.]);
        let (ring, directions) = chain_path_edges_with_directions(vec![
            vec![a, b],
            vec![],
            vec![b, c],
            vec![c, d],
            vec![a, d],
        ]);
        assert_eq!(ring, [c, d, a, b, c]);
        assert_eq!(directions, [1., 0., 1., 1., -1.]);

        let (open, directions) =
            chain_path_edges_with_directions(vec![vec![a, b], vec![[4., 0.], c]]);
        assert_eq!(open, [a, b, c, [4., 0.]]);
        assert_eq!(directions, [1., -1.]);
    }
}

fn family_from_stored_line(
    ln: &document::entities::hatch::HatchPatternLine,
) -> crate::scene::model::hatch_model::PatFamily {
    let (ca, sa) = (ln.angle.cos(), ln.angle.sin());
    let dx = ln.offset.x * ca + ln.offset.y * sa;
    let dy = -ln.offset.x * sa + ln.offset.y * ca;
    crate::scene::model::hatch_model::PatFamily {
        angle_deg: ln.angle.to_degrees() as f32,
        x0: 0.0,
        y0: 0.0,
        dx: dx as f32,
        dy: dy as f32,
        dashes: ln.dash_lengths.iter().map(|&d| d as f32).collect(),
    }
}

/// Whether a hatch loop's edges, taken in their stored order, run end to end
/// and come back to where they began (each edge may be stored either way
/// round). A closed polyline edge closes its loop by itself.
fn loop_runs_round(
    path: &document::entities::BoundaryPath,
    edge_polys: &[Vec<[f64; 2]>],
) -> bool {
    if path.edges.iter().any(|edge| {
        matches!(edge, document::entities::BoundaryEdge::Polyline(poly) if poly.is_closed)
    }) {
        return true;
    }
    let ends: Vec<([f64; 2], [f64; 2])> = edge_polys
        .iter()
        .filter_map(|poly| Some((*poly.first()?, *poly.last()?)))
        .collect();
    let Some(&(a, b)) = ends.first() else {
        return false;
    };
    let size = ends
        .iter()
        .flat_map(|&(p, q)| [p, q])
        .fold(0.0_f64, |m, p| m.max((p[0] - a[0]).abs()).max((p[1] - a[1]).abs()));
    let tolerance = (size * 1e-6).max(1e-9);
    let same = |p: [f64; 2], q: [f64; 2]| {
        (p[0] - q[0]).abs() <= tolerance && (p[1] - q[1]).abs() <= tolerance
    };
    'start: for (start, mut at) in [(a, b), (b, a)] {
        for &(p, q) in &ends[1..] {
            if same(p, at) {
                at = q;
            } else if same(q, at) {
                at = p;
            } else {
                continue 'start;
            }
        }
        if same(at, start) {
            return true;
        }
    }
    false
}

/// Preserve the selected hue while moving its HSL lightness towards the
/// persisted one-colour tint/shade target (0 = black, 1 = white).
pub fn gradient_tint_color(base: [f32; 4], target: f32) -> [f32; 4] {
    let max = base[0].max(base[1]).max(base[2]);
    let min = base[0].min(base[1]).min(base[2]);
    let lightness = (max + min) * 0.5;
    let target = target.clamp(0.0, 1.0);
    let mut result = base;
    if target <= lightness {
        let factor = if lightness > 1.0e-6 {
            target / lightness
        } else {
            0.0
        };
        for channel in &mut result[..3] {
            *channel *= factor;
        }
    } else {
        let factor = if lightness < 1.0 - 1.0e-6 {
            (target - lightness) / (1.0 - lightness)
        } else {
            1.0
        };
        for channel in &mut result[..3] {
            *channel += (1.0 - *channel) * factor;
        }
    }
    result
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
        let hatch_seed = if let EntityType::Hatch(dxf) = &entity {
            let color = self.render_style(&entity).0;
            Self::hatch_model_from_dxf(dxf, color)
        } else if let EntityType::Solid(solid) = &entity {
            let color = self.render_style(&entity).0;
            Some(Self::solid_hatch_model(solid, color))
        } else {
            None
        };
        let image_seed = self.image_seed_for(&entity);
        let facet_res = self.session.document.header.facet_resolution;
        let chordal_deflection =
            crate::entities::solid3d::display_deflection(&self.session.document.header, facet_res);
        let isolines =
            crate::entities::solid3d::clamp_header_isolines(self.session.document.header.isolines);
        let edge_smooth = self.display_settings.edge_smooth;
        // Meshed here: a background mesh of what the handle held is stale.
        self.models.pending_meshes.remove(&entity.common().handle);
        let mesh_seed = if matches!(
            &entity,
            EntityType::Solid3D(_)
                | EntityType::Region(_)
                | EntityType::Body(_)
                | EntityType::Surface(_)
                | EntityType::Mesh(_)
                | EntityType::PolygonMesh(_)
                | EntityType::PolyfaceMesh(_)
        ) {
            let color = self.render_style(&entity).0;
            crate::scene::convert::solid3d_tess::tessellate_volume(
                &entity,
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

        // Route to the correct block based on current editing mode:
        //   - BEDIT block editor: geometry belongs to the edited block record,
        //     so it becomes part of the block definition (issue #261).
        //   - An owner that is a paper layout's block: that layout, whichever
        //     tab is current (a copy of a sheet onto another sheet).
        //   - PSPACE (paper layout, no active viewport): paper-space layout block.
        //   - MSPACE or model layout: model space (document default).
        let handle = if let Some(br) = self.block_edit.block_edit_block {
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
        };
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
        if super::TEST_PANIC_AFTER_DOCUMENT_ADD.with(|point| point.replace(false)) {
            panic!("test panic after the document add");
        }

        if !handle.is_null() {
            Self::adopt_attributes(&mut self.session.document, handle);
            if let Some(keep) = self.session.visibility.refedit_keep.as_mut() {
                keep.insert(handle);
            }
            self.note_dependency_changes(&[(handle, ChangeKind::Added)]);
            self.invalidate_association_hints();
            if let Some(mut model) = hatch_seed {
                model.entity = Some(handle);
                self.models.hatches.insert(handle, model);
            }
            if let Some(model) = image_seed {
                self.models.images.insert(handle, model);
            }
            if let Some(mut model) = mesh_seed {
                // Tessellated before the document assigned the handle, so the
                // mesh still carries handle 0 as its name — the entity key that
                // picking and plotting read back through `entity_handle`.
                for mesh in &mut model.lods {
                    mesh.name = handle.value().to_string();
                }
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
            if bump {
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
        }
        handle
    }

    pub fn rename_layer(&mut self, old: &str, new: &str) -> bool {
        if self.session.document.rename_layer(old, new).is_err() {
            return false;
        }
        self.invalidate_dependency_index();
        true
    }

    /// Rename a block definition: re-key its record, update the Block marker's
    /// name, and repoint every INSERT that referenced the old name so all
    /// instances keep resolving. Returns false if `old` is missing or
    /// anonymous/xref, `new` is invalid or already taken, or the names are
    /// equal (case-insensitive). (#261)
    pub fn rename_block(&mut self, old: &str, new: &str) -> bool {
        if !crate::scene::valid_block_name(new) {
            return false;
        }
        if old.eq_ignore_ascii_case(new) {
            return false;
        }
        if self.session.document.block_records.get(new).is_some() {
            return false;
        }
        // Anonymous (*) names are program-owned and re-numbered on save; an
        // xref('|') symbol name is bound to the referenced file.
        if self
            .session.document
            .block_records
            .get(old)
            .map(|br| {
                br.is_anonymous() || br.flags.is_xref || br.flags.is_xref_overlay || br.name.contains('|')
            })
            .unwrap_or(true)
        {
            return false;
        }
        let Ok(record) =
            super::block_authoring::rename_definition(&mut self.session.document, old, new)
        else {
            return false;
        };
        // Repoint every INSERT reference so all instances keep resolving.
        let mut repointed = Vec::new();
        for e in self.session.document.entities_mut() {
            if let EntityType::Insert(ins) = e {
                if ins.block_name.eq_ignore_ascii_case(old) {
                    ins.block_name = new.to_string();
                    repointed.push((ins.common.handle, ChangeKind::Modified));
                }
            }
        }
        self.invalidate_dependency_index();
        self.bump_entities_restyled_with_block_deps(
            &repointed,
            &[record],
            &[old.to_string(), new.to_string()],
        );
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
        let hatch_seed = if let EntityType::Hatch(dxf) = &entity {
            let color = self.render_style(&entity).0;
            Self::hatch_model_from_dxf(dxf, color)
        } else if let EntityType::Solid(solid) = &entity {
            let color = self.render_style(&entity).0;
            Some(Self::solid_hatch_model(solid, color))
        } else {
            None
        };
        let image_seed = self.image_seed_for(&entity);
        let facet_res = self.session.document.header.facet_resolution;
        let chordal_deflection =
            crate::entities::solid3d::display_deflection(&self.session.document.header, facet_res);
        let isolines =
            crate::entities::solid3d::clamp_header_isolines(self.session.document.header.isolines);
        let edge_smooth = self.display_settings.edge_smooth;
        // Meshed here: a background mesh of what the handle held is stale.
        self.models.pending_meshes.remove(&entity.common().handle);
        let mesh_seed = if matches!(
            &entity,
            EntityType::Solid3D(_)
                | EntityType::Region(_)
                | EntityType::Body(_)
                | EntityType::Surface(_)
                | EntityType::Mesh(_)
                | EntityType::PolygonMesh(_)
                | EntityType::PolyfaceMesh(_)
        ) {
            let color = self.render_style(&entity).0;
            crate::scene::convert::solid3d_tess::tessellate_volume(
                &entity,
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
        if let Some(mut model) = hatch_seed {
            model.entity = Some(handle);
            self.models.hatches.insert(handle, model);
        }
        if let Some(model) = image_seed {
            self.models.images.insert(handle, model);
        }
        if let Some(mut model) = mesh_seed {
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

    /// The definitions an operator can place by name. Generated records
    /// (`*U`, `*D`, …) are not definitions anybody authored, so listing them
    /// would advertise a block nobody made. Sorted by name, ignoring case,
    /// as the block lists show them.
    pub fn custom_block_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.placeable_block_names().map(str::to_string).collect();
        names.sort_by_cached_key(|name| name.to_lowercase());
        names
    }

    /// The names of [`Self::custom_block_names`], unsorted and not copied.
    pub fn placeable_block_names(&self) -> impl Iterator<Item = &str> {
        self.session.document
            .block_records
            .iter()
            .filter(|br| !br.is_standard() && !br.is_layout() && !br.is_anonymous())
            .map(|br| br.name.as_str())
    }

    pub fn create_block_from_entities(
        &mut self,
        handles: &[Handle],
        name: &str,
        world_to_block: &document::types::Transform,
        block_to_world: &document::types::Transform,
    ) -> Result<Handle, String> {
        self.create_block_with_options(CreateBlockOptions {
            name: name.to_string(),
            handles: handles.to_vec(),
            base_point: glam::DVec3::ZERO,
            world_to_block: *world_to_block,
            block_to_world: *block_to_world,
            mode: BlockObjectMode::Convert,
            annotative: false,
            match_orientation: false,
            scale_uniformly: false,
            allow_exploding: true,
            unit: 0,
            description: String::new(),
            hyperlink_url: String::new(),
            hyperlink_desc: String::new(),
            redefine: false,
        })
    }

    pub fn create_block_with_options(
        &mut self,
        options: CreateBlockOptions,
    ) -> Result<Handle, String> {
        // Base-point contract: the contents are stored *relative to the picked
        // base* because `world_to_block` already subtracts it, so the
        // definition's own `Block.base_point` stays ZERO and the picked base
        // becomes the block origin (inserting at a point puts that point where
        // the base was). Callers must not also store the picked base in the
        // definition — that would subtract it twice. Imported definitions,
        // whose geometry arrives relative to their own base point, keep that
        // base point and are never rewritten here.
        let name = options.name.trim();
        if name.is_empty() {
            return Err("Block name cannot be empty.".into());
        }
        if name.starts_with('*') {
            return Err("Block name cannot start with '*'.".into());
        }

        let existing = self
            .session.document
            .block_records
            .get(name)
            .map(|br| (br.handle, br.block_entity_handle));

        let mut member_changes: Vec<(Handle, ChangeKind)> = Vec::new();
        let (br_handle, block_handle, stale_end) =
            if let Some((existing_br_h, existing_blk_h)) = existing {
                if !options.redefine {
                    return Err(format!("Block \"{name}\" already exists."));
                }
                // Redefining: remove all existing entities owned by this block record (except Block/BlockEnd)
                let owned: Vec<Handle> = self
                    .session.document
                    .entities()
                    .filter(|e| {
                        e.common().owner_handle == existing_br_h
                            && !matches!(e, EntityType::Block(_) | EntityType::BlockEnd(_))
                    })
                    .map(|e| e.common().handle)
                    .collect();
                for h in owned {
                    self.remove_image_definition_reactor(h);
                    self.session.document.remove_entity(h);
                    self.clear_derived_caches_for(h);
                    member_changes.push((h, ChangeKind::Removed));
                }
                // Update existing BlockRecord fields
                if let Some(br) = self.session.document.block_records.get_mut(name) {
                    br.units = options.unit;
                    br.description = options.description.clone();
                    br.explodable = options.allow_exploding;
                    br.scale_uniformly = options.scale_uniformly || options.annotative;
                }
                // Update existing Block entity fields
                if let Some(EntityType::Block(b)) = self.session.document.get_entity_mut(existing_blk_h) {
                    b.description = options.description.clone();
                    // The new contents are baked relative to the picked base (see
                    // the contract above), so the definition's base point has to
                    // go back to ZERO. Leaving an imported definition's non-zero
                    // base point here would subtract the picked base twice.
                    b.base_point = document::types::Vector3::ZERO;
                }
                let stale_end = self
                    .session.document
                    .block_records
                    .get(name)
                    .map(|br| br.block_end_handle)
                    .filter(|handle| !handle.is_null());
                (existing_br_h, existing_blk_h, stale_end)
            } else {
                let next = self.session.document.next_handle();
                let br_handle = Handle::new(next);
                let block_handle = Handle::new(next + 1);

                let mut block_record = document::tables::BlockRecord::new(name);
                block_record.handle = br_handle;
                block_record.block_entity_handle = block_handle;
                block_record.units = options.unit;
                block_record.description = options.description.clone();
                block_record.explodable = options.allow_exploding;
                block_record.scale_uniformly = options.scale_uniformly || options.annotative;
                self.session.document
                    .block_records
                    .add(block_record)
                    .map_err(|e| e.to_string())?;

                let mut block = Block::new(name, document::types::Vector3::ZERO);
                block.common.handle = block_handle;
                block.common.owner_handle = br_handle;
                block.description = options.description.clone();
                self.session.document
                    .add_entity(EntityType::Block(Box::new(block)))
                    .map_err(|e| e.to_string())?;
                (br_handle, block_handle, None)
            };
        self.write_block_definition_xdata(br_handle, block_handle, &options);

        // The definition draws its contents in the order they are added, so
        // they go in as they are drawn, not as they were picked.
        let sources =
            ocs_session::copy_entities::in_drawing_order(&self.session.document, &options.handles);
        let source_entities: Vec<_> = sources
            .into_iter()
            .filter_map(|h| self.session.document.get_entity(h).cloned().map(|e| (h, e)))
            .collect();
        // No objects at all defines an empty block (the reference's
        // "Continue" / an empty selection at -BLOCK); objects that all vanished
        // are an error.
        if source_entities.is_empty() && !options.handles.is_empty() {
            // A rejected body still leaves a structurally complete definition.
            let _ = self.close_block_definition(name, br_handle, stale_end);
            return Err("No valid entities selected for block creation.".into());
        }

        let local = EntityTransform::Affine(options.world_to_block);
        let mut taken = rustc_hash::FxHashMap::default();
        for (old_handle, mut entity) in source_entities {
            crate::entities::dispatch::apply_transform(&mut entity, &local);
            entity = crate::scene::explode::normalize_entity_for_block(entity);
            if matches!(&entity, EntityType::Table(_)) {
                Self::reset_clone_subhandles(&mut self.session.document, &mut entity);
            }
            entity.common_mut().handle = Handle::NULL;
            entity.common_mut().owner_handle = br_handle;
            self.session.ensure_image_definition(&mut entity);
            let handle = match self.session.document.add_entity(entity) {
                Ok(handle) => handle,
                Err(error) => {
                    let _ = self.close_block_definition(name, br_handle, stale_end);
                    return Err(error.to_string());
                }
            };
            // An image draws from its cached model, not the entity (#2149).
            self.reseed_derived_caches(handle);
            member_changes.push((handle, ChangeKind::Added));
            taken.insert(old_handle, handle);
        }
        // The members go with one another before the originals go: a leader still
        // pointing at the original of its text would be erased with it.
        self.own_extension_dictionaries(&taken);
        let document = &mut self.session.document;
        ocs_session::copy_fixups::remap_leader_annotations(document, &taken);
        crate::scene::modify::remap_copied_reactors(document, &taken);
        self.copy_hatch_associations(&taken);
        if options.mode != BlockObjectMode::Retain {
            // Only what the block took: a text left out of it stays when its
            // leader went in.
            let originals: Vec<Handle> = taken.into_keys().collect();
            self.erase_entities_exact(&originals);
        }

        self.close_block_definition(name, br_handle, stale_end)?;

        // The record advertises an attributed block whenever its body holds
        // attribute definitions, and those definitions are what the reference
        // below is built from.
        let definitions: Vec<document::entities::AttributeDefinition> = {
            let cloned: Vec<document::entities::AttributeDefinition> = self
                .session.document
                .entities_in_block(name)
                .filter_map(|entity| match entity {
                    EntityType::AttributeDefinition(definition) => Some(definition.as_ref().clone()),
                    _ => None,
                })
                .collect();
            Self::sync_attribute_flag(&mut self.session.document, name);
            cloned
        };

        let mut insert_handle = Handle::NULL;
        // An empty definition has nothing to convert into a reference.
        if options.mode == BlockObjectMode::Convert
            && !options.handles.is_empty()
        {
            let mut insert = DxfInsert::new(name, document::types::Vector3::ZERO);
            document::Entity::apply_transform(&mut insert, &options.block_to_world);
            // Each definition contributes a reference of its own, seeded from
            // its default and placed where the definition draws it, so the
            // converted objects read as the attributed block they became.
            let base = crate::scene::render_graph::block_base_point(&self.session.document, name);
            let place = crate::scene::render_graph::insert_transform_with_base(&insert, base);
            for definition in &definitions {
                let mut attribute =
                    document::entities::AttributeEntity::from_definition(definition, None);
                document::Entity::apply_transform(&mut attribute, &place);
                insert.attributes.push(attribute);
            }
            insert_handle = self.add_entity(EntityType::Insert(Box::new(insert)));
        }

        // The definition's thumbnail (BLOCK_RECORD 310), as the format keeps it.
        let thumbnail = self.block_thumbnail(name);
        if let Some(br) = self.session.document.block_records.get_mut(name) {
            br.preview_data = thumbnail;
        }

        // Advance the block epoch for the touched definition and any consumers.
        self.bump_entities_restyled_with_block_deps(
            &member_changes,
            &[br_handle],
            &[name.to_string()],
        );
        Ok(insert_handle)
    }

    /// Give each member taken into a block (`taken`: original to member) an
    /// extension dictionary of its own: the member came with a reference to
    /// the original's, which still named the original as its owner (#6385).
    fn own_extension_dictionaries(&mut self, taken: &rustc_hash::FxHashMap<Handle, Handle>) {
        let mut roots: Vec<(Handle, Handle, Handle)> = taken
            .iter()
            .filter_map(|(&old, &new)| {
                let root = self.session.document.get_entity(new)?.common().xdictionary_handle?;
                Some((old, new, root))
            })
            .collect();
        if roots.is_empty() {
            return;
        }
        roots.sort_unstable_by_key(|(old, ..)| old.value());
        let none = rustc_hash::FxHashMap::default();
        for (old, new, root) in roots {
            let copy = ocs_session::Session::clone_xdict_tree(
                &mut self.session.document,
                old,
                root,
                new,
                &none,
                &none,
                &mut Vec::new(),
            );
            if let Some(entity) = self.session.document.get_entity_mut(new) {
                entity.common_mut().xdictionary_handle = copy;
            }
        }
    }

    /// Finish the definition `name`: append an ENDBLK whose handle follows
    /// every body entity, then point the record at it. `stale` — the ENDBLK a
    /// redefine replaces — is dropped once the fresh terminator exists. A
    /// definition whose body is rejected still gets its terminator, so the
    /// record never names a missing object.
    fn close_block_definition(
        &mut self,
        name: &str,
        br_handle: Handle,
        stale: Option<Handle>,
    ) -> Result<(), String> {
        let end_handle = self.session.document.allocate_handle();
        let mut block_end = BlockEnd::new();
        block_end.common.handle = end_handle;
        block_end.common.owner_handle = br_handle;
        self.session.document
            .add_entity(EntityType::BlockEnd(block_end))
            .map_err(|e| e.to_string())?;
        if let Some(stale) = stale {
            // A record can name body geometry as its terminator; removing it
            // blindly would delete the drawing, so only a real ENDBLK owned by
            // this record (or unowned) is replaced.
            let removable = matches!(
                self.session.document.get_entity(stale),
                Some(EntityType::BlockEnd(block))
                    if block.common.owner_handle.is_null()
                        || block.common.owner_handle == br_handle
            );
            if removable {
                self.session.document.remove_entity(stale);
            }
        }
        if let Some(record) = self.session.document.block_records.get_mut(name) {
            record.block_end_handle = end_handle;
        }
        Ok(())
    }

    /// Re-append the terminator of `name` after its current body — for a
    /// definition whose contents grew after it was created (a block-editor
    /// save, a reference-edit save). A definition already terminated after its
    /// body is left untouched.
    pub fn reterminate_block_definition(&mut self, name: &str) -> Result<(), String> {
        let Some((br_handle, end, last_body)) =
            self.session.document.block_records.get(name).map(|record| {
                let last_body = record
                    .entity_handles
                    .iter()
                    .map(|handle| handle.value())
                    .max()
                    .unwrap_or(0);
                (record.handle, record.block_end_handle, last_body)
            })
        else {
            return Err(format!("Block \"{name}\" does not exist."));
        };
        if !end.is_null()
            && end.value() > last_body
            && matches!(self.session.document.get_entity(end), Some(EntityType::BlockEnd(_)))
        {
            return Ok(());
        }
        let stale = (!end.is_null()).then_some(end);
        self.close_block_definition(name, br_handle, stale)
    }

    /// A 40 × 40, 32-bit bottom-up DIB of the block's geometry: white strokes
    /// on the dark preview background, fitted with a one-pixel margin. Empty
    /// for a block without drawable geometry.
    pub fn block_thumbnail(&self, name: &str) -> Vec<u8> {
        const SIZE: usize = 40;
        let Some(pixels) = wire_thumbnail_bgra(&self.block_preview_wires(name), SIZE) else {
            return Vec::new();
        };
        let mut dib = Vec::with_capacity(40 + SIZE * SIZE * 4);
        for value in [40u32, SIZE as u32, SIZE as u32] {
            dib.extend_from_slice(&value.to_le_bytes());
        }
        dib.extend_from_slice(&1u16.to_le_bytes());
        dib.extend_from_slice(&32u16.to_le_bytes());
        for value in [0u32, (SIZE * SIZE * 4) as u32, 1, 1, 0, 0] {
            dib.extend_from_slice(&value.to_le_bytes());
        }
        for pixel in pixels {
            dib.extend_from_slice(&pixel);
        }
        dib
    }

    /// The definition-level xdata of a block, kept on its block record the
    /// way the format stores it: `AcadAnnotative` (`AnnotativeData { 1 1 }`)
    /// for an annotative block, `AcadAnnoPO` when its orientation matches the
    /// layout, and the `PE_URL` hyperlink. Markers an older definition kept
    /// on its BLOCK entity are dropped.
    pub fn write_block_definition_xdata(
        &mut self,
        br_handle: Handle,
        block_handle: Handle,
        options: &CreateBlockOptions,
    ) {
        use document::xdata::{ExtendedDataRecord, XDataValue as V};
        for app in ["AcadAnnotative", "AcadAnnoPO", "PE_URL"] {
            crate::entities::dispatch::set_entity_xdata(&mut self.session.document, block_handle, app, None);
            self.session.document.remove_object_xdata_record(br_handle, app);
        }
        let mut records = Vec::new();
        if options.annotative {
            let mut anno = ExtendedDataRecord::new("AcadAnnotative");
            for value in [
                V::String("AnnotativeData".into()),
                V::ControlString("{".into()),
                V::Integer16(1),
                V::Integer16(1),
                V::ControlString("}".into()),
            ] {
                anno.add_value(value);
            }
            records.push(anno);
            if options.match_orientation {
                let mut po = ExtendedDataRecord::new("AcadAnnoPO");
                po.add_value(V::Integer16(1));
                records.push(po);
            }
        }
        let url = options.hyperlink_url.trim();
        if !url.is_empty() {
            let mut link = ExtendedDataRecord::new("PE_URL");
            link.add_value(V::String(url.to_string()));
            link.add_value(V::ControlString("{".into()));
            let description = options.hyperlink_desc.trim();
            if !description.is_empty() {
                link.add_value(V::String(description.to_string()));
            }
            link.add_value(V::ControlString("{".into()));
            link.add_value(V::Integer32(0));
            link.add_value(V::ControlString("}".into()));
            link.add_value(V::ControlString("}".into()));
            records.push(link);
        }
        for record in records {
            if !self.session.document.app_ids.contains(&record.application_name) {
                let mut app = document::tables::AppId::new(&record.application_name);
                app.handle = self.session.document.allocate_handle();
                let _ = self.session.document.app_ids.add(app);
            }
            self.session.document.set_object_xdata_record(br_handle, record);
        }
    }

    /// Define a new block named `name` from `entities` (owned, not yet in the
    /// document), with `base` as its insertion origin. Unlike
    /// [`create_block_from_entities`] this does NOT place an insert — the
    /// caller starts an interactive insert so paste-as-block can prompt for the
    /// drop point. The geometry comes from the clipboard rather than live
    /// entities, so there is nothing to stage or erase. (#129)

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

    /// Create a block definition from already-owned entities (no source
    /// entities in the document are read or erased). Entities are translated by
    /// `-base` into block-local coordinates, added into the new block record,
    /// and sealed with a BlockEnd terminator.
    pub fn define_block_from_owned_entities(
        &mut self,
        entities: Vec<EntityType>,
        name: &str,
        base: glam::DVec3,
    ) -> Result<Vec<Handle>, String> {
        let (_, handles) = self.define_block_from_owned_entities_with_bump(entities, name, &EntityTransform::Translate(-base), true, false)?;
        Ok(handles)
    }

    /// [`Self::define_block_from_owned_entities`] that leaves the solids
    /// unmeshed: they are marked pending, and the caller has them meshed
    /// together (`finish_pending_meshes`, or the background job).
    pub fn define_block_with_pending_solids(
        &mut self,
        entities: Vec<EntityType>,
        name: &str,
        base: glam::DVec3,
    ) -> Result<Vec<Handle>, String> {
        let (_, handles) = self.define_block_from_owned_entities_with_bump(entities, name, &EntityTransform::Translate(-base), true, true)?;
        Ok(handles)
    }

    pub fn define_block_from_owned_entities_unbumped(
        &mut self,
        entities: Vec<EntityType>,
        name: &str,
        local: &EntityTransform,
    ) -> Result<(Handle, Vec<Handle>), String> {
        self.define_block_from_owned_entities_with_bump(entities, name, local, false, false)
    }

    fn define_block_from_owned_entities_with_bump(
        &mut self,
        entities: Vec<EntityType>,
        name: &str,
        local: &EntityTransform,
        bump: bool,
        defer_solids: bool,
    ) -> Result<(Handle, Vec<Handle>), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Block name cannot be empty.".into());
        }
        if name.starts_with('*') {
            return Err("Block name cannot start with '*'.".into());
        }
        if self.session.document.block_records.get(name).is_some() {
            return Err(format!("Block \"{name}\" already exists."));
        }
        if entities.is_empty() {
            return Err("Nothing to make into a block.".into());
        }

        let br_handle = self.session.add_block_record(name, document::types::Vector3::ZERO)?;
        let mut entity_handles = Vec::with_capacity(entities.len());
        for mut entity in entities {
            crate::entities::dispatch::apply_transform(&mut entity, local);
            let mut entity = crate::scene::explode::normalize_entity_for_block(entity);
            // An OLE frame's picture is sized by whether its owner is in view.
            entity.common_mut().owner_handle = br_handle;
            let image = self.image_seed_for(&entity);
            let handle = self.session.add_block_member(br_handle, entity)?;
            if let Some(image) = image {
                self.models.images.insert(handle, image);
            }
            entity_handles.push(handle);
        }
        self.session.close_block_definition(br_handle, name)?;
        // Solids, surfaces and meshes of a definition draw through their
        // instanced block meshes, which only a tessellation pass creates.
        if defer_solids {
            let (pending, now): (Vec<Handle>, Vec<Handle>) = entity_handles
                .iter()
                .partition(|&&handle| self.solid_can_wait(handle));
            self.models.pending_meshes.extend(pending);
            self.refresh_meshes_for_handles(&now);
        } else {
            self.refresh_meshes_for_handles(&entity_handles);
        }
        if bump {
            let changes: Vec<(Handle, ChangeKind)> = entity_handles
                .iter()
                .copied()
                .map(|h| (h, ChangeKind::Added))
                .collect();
            // Block defns don't render on their own, but the geometry cache must
            // pick up the new definition so the interactive insert can preview it.
            self.bump_entities_restyled_with_block_deps(
                &changes,
                &[br_handle],
                &[name.to_string()],
            );
        }
        Ok((br_handle, entity_handles))
    }

    /// Recreate a block definition verbatim — the entities are already in
    /// block-local coordinates (unlike `define_block_from_owned_entities`,
    /// which folds in a base offset). No-op if the block already exists.
    /// Used when pasting an INSERT whose block this drawing lacks. (#135)
    pub fn define_block_raw(
        &mut self,
        name: &str,
        base_point: document::types::Vector3,
        entities: Vec<EntityType>,
    ) {
        self.define_block_raw_with_bump(name, base_point, entities, true);
    }

    pub fn define_block_raw_unbumped(
        &mut self,
        name: &str,
        base_point: document::types::Vector3,
        entities: Vec<EntityType>,
    ) {
        self.define_block_raw_with_bump(name, base_point, entities, false);
    }

    fn define_block_raw_with_bump(
        &mut self,
        name: &str,
        base_point: document::types::Vector3,
        entities: Vec<EntityType>,
        bump: bool,
    ) {
        let Some((br_handle, added)) = self.session.define_block_raw(name, base_point, entities) else {
            return;
        };
        self.refresh_meshes_for_handles(&added);
        if bump {
            let changes: Vec<(Handle, ChangeKind)> = added
                .iter()
                .copied()
                .map(|h| (h, ChangeKind::Added))
                .collect();
            self.bump_entities_restyled_with_block_deps(
                &changes,
                &[br_handle],
                &[name.to_string()],
            );
        }
    }

    /// Replace the contents and base point of block `name`, defining it when
    /// absent. References keep pointing at it and show the new contents.
    /// Refuses and returns Err if the new contents lead back to `name` directly or transitively.
    pub fn redefine_block_raw(
        &mut self,
        name: &str,
        base_point: document::types::Vector3,
        entities: Vec<EntityType>,
    ) -> Result<(), String> {
        self.redefine_block_members(name, base_point, entities, false)
    }

    /// [`Self::redefine_block_raw`] for contents drawn again: an entity that has the handle of
    /// a member of the block takes that member's place under the same handle, so that what
    /// refers to it, such as a dimension, follows.
    pub fn redraw_block_raw(&mut self, name: &str, entities: Vec<EntityType>) -> Result<(), String> {
        self.redefine_block_members(name, document::types::Vector3::ZERO, entities, true)
    }

    fn redefine_block_members(
        &mut self,
        name: &str,
        base_point: document::types::Vector3,
        entities: Vec<EntityType>,
        keep_handles: bool,
    ) -> Result<(), String> {
        for entity in &entities {
            if let EntityType::Insert(ins) = entity {
                if crate::scene::block_service::would_create_cycle(
                    &self.session.document,
                    name,
                    &ins.block_name,
                ) {
                    return Err(crate::scene::block_service::circular_dependency_error(
                        name,
                        &ins.block_name,
                    ));
                }
            }
        }
        let Some((br_handle, block_handle)) = self
            .session.document
            .block_records
            .get(name)
            .map(|br| (br.handle, br.block_entity_handle))
        else {
            self.define_block_raw(name, base_point, entities);
            return Ok(());
        };
        let stale_end = self
            .session.document
            .block_records
            .get(name)
            .map(|br| br.block_end_handle)
            .filter(|handle| !handle.is_null());
        if self.block_edit.block_edit_block == Some(br_handle) {
            return Err(format!(
                "block \"{name}\" is open in the Block Editor; close it before redefining"
            ));
        }
        let owned: Vec<Handle> = self
            .session.document
            .entities()
            .filter(|e| {
                e.common().owner_handle == br_handle
                    && !matches!(e, EntityType::Block(_) | EntityType::BlockEnd(_))
            })
            .map(|e| e.common().handle)
            .collect();
        for h in &owned {
            self.remove_image_definition_reactor(*h);
            self.session.document.remove_entity(*h);
            self.clear_derived_caches_for(*h);
        }
        if let Some(EntityType::Block(block)) = self.session.document.get_entity_mut(block_handle) {
            block.base_point = base_point;
        }
        // The old contents' meshes go with them; the new ones are built.
        let mut added = Vec::with_capacity(entities.len());
        let mut changes = Vec::with_capacity(owned.len() + entities.len());
        let mut left: rustc_hash::FxHashSet<Handle> = owned.iter().copied().collect();
        for entity in entities {
            let handle = Some(entity.common().handle)
                .filter(|h| keep_handles && left.remove(h))
                .unwrap_or(Handle::NULL);
            if let Ok(h) = self.session.add_block_member_as(br_handle, entity, handle) {
                added.push(h);
                changes.push((h, if h == handle { ChangeKind::Modified } else { ChangeKind::Added }));
            }
        }
        changes.extend(owned.iter().filter(|h| left.contains(h)).map(|h| (*h, ChangeKind::Removed)));
        self.close_block_definition(name, br_handle, stale_end)?;
        Self::sync_attribute_flag(&mut self.session.document, name);
        self.refresh_meshes_for_handles(&added);
        self.bump_entities_restyled_with_block_deps(&changes, &[br_handle], &[name.to_string()]);
        Ok(())
    }

    /// Whether the resident hatch set draws `handle`'s own fill.
    pub(super) fn hatch_fill_shown(
        &self,
        handle: Handle,
        target_block: Handle,
        frozen: Option<&rustc_hash::FxHashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
    ) -> bool {
        let Some(entity) = self.session.document.get_entity(handle) else {
            return true;
        };
        // SOLID already renders through its WCS-aware fill triangles.
        // Its cached HatchModel is an XY-only plot fallback; sending
        // that to the screen too adds a flattened, grip-less copy at
        // z=0 for elevated or angled geometry (#617).
        if matches!(entity, EntityType::Solid(_)) {
            return false;
        }
        let c = entity.common();
        if self.display_entity_invisible(c)
            || self.entity_temporarily_hidden(handle)
            || self.entity_layer_hidden(handle, &c.layer)
            || crate::scene::annotative::annotative_offscale_for(
                &self.session.document,
                c,
                annotation_scale_handle,
                all_visible,
            )
        {
            return false;
        }
        // Per-viewport layer freeze: a content viewport that freezes
        // this layer hides its fills too, not just its wires.
        if self.entity_layer_frozen_in(handle, &c.layer, frozen) {
            return false;
        }
        // Reject block-defn-only hatches (entities owned by a
        // BLOCK record that's neither model nor a paper layout
        // block) — the scene graph emits only their laid-out copies.
        self.belongs_to_visible_block(handle, c.owner_handle, target_block)
    }

    /// Solid backdrop for a hatch's HATCHBACKGROUNDCOLOR, drawn behind `fill`;
    /// `style` is the fill's resolved (colour, ACI), which ByBlock takes.
    pub(super) fn hatch_backdrop(
        &self,
        dxf: &DxfHatch,
        fill: &HatchModel,
        style: ([f32; 4], u8),
        viewport: Option<Handle>,
    ) -> Option<HatchModel> {
        let bg = crate::entities::hatch::background_color(dxf)?;
        let mut b = fill.clone();
        b.pattern = model::hatch_model::HatchPattern::Solid;
        // ByLayer / ByBlock backgrounds resolve through the normal style chain
        // instead of the raw ACI table (#415).
        let (bg_color, bg_aci) = match bg {
            document::types::Color::ByLayer => {
                // The index a plot style table maps, of the colour the layer
                // has in this viewport.
                let mut common = dxf.common.clone();
                common.color = document::types::Color::ByLayer;
                let aci = crate::scene::view::render::render_style_for_common_viewport(
                    &self.session.document,
                    &common,
                    viewport,
                )
                .4;
                (
                    crate::scene::view::render::layer_render_style_viewport(
                        &self.session.document,
                        &dxf.common.layer,
                        viewport,
                    )
                    .color,
                    aci,
                )
            }
            document::types::Color::ByBlock => style,
            document::types::Color::Index(index) => {
                let color = document::types::Color::Index(index);
                (crate::scene::convert::tess_util::aci_to_rgba(&color), index)
            }
            other => (crate::scene::convert::tess_util::aci_to_rgba(&other), 0),
        };
        b.color = bg_color;
        b.aci = bg_aci;
        b.name = "SOLID".into();
        Some(b)
    }

    /// LAYLOCKFADECTL on a fill: its colour, a gradient's second colour and
    /// its backdrop fade toward the background, as the lines on a locked
    /// layer do (`layer_lock_fade`).
    fn fade_locked_fill(&self, model: &mut HatchModel, backdrop: Option<&mut HatchModel>, bg: [f32; 4]) {
        use crate::scene::cache::block_cache::layer_lock_fade;
        let options = self.display_settings.display_options;
        model.color = layer_lock_fade(model.color, bg, options);
        if let model::hatch_model::HatchPattern::Gradient { color2, .. } = &mut model.pattern {
            *color2 = layer_lock_fade(*color2, bg, options);
        }
        if let Some(backdrop) = backdrop {
            backdrop.color = layer_lock_fade(backdrop.color, bg, options);
        }
    }

    /// `model` synced to its entity's current display style: the fill and
    /// its optional background (HATCHBACKGROUNDCOLOR) backdrop.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn synced_hatch_model(
        &self,
        handle: Handle,
        model: &HatchModel,
        annotation_scale_handle: Option<Handle>,
        viewport: Option<Handle>,
        hatch_bg: [f32; 4],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        tint_selected: bool,
    ) -> (Option<HatchModel>, HatchModel) {
        let contextual = self.session.document.get_entity(handle).map(|entity| {
            crate::scene::annotative::entity_for_annotation_context(
                &self.session.document,
                entity,
                annotation_scale_handle,
            )
        });
        let entity = contextual.as_deref();
        let mut m = match entity {
            Some(EntityType::Hatch(dxf))
                if crate::scene::annotative::active_object_context_for_scale(
                    &self.session.document,
                    handle,
                    annotation_scale_handle,
                )
                .is_some() =>
            {
                Self::hatch_model_from_dxf(dxf, model.color).unwrap_or_else(|| model.clone())
            }
            _ => model.clone(),
        };
        // Optional solid backdrop drawn behind the pattern/gradient when
        // the hatch carries a HATCHBACKGROUNDCOLOR. Same draw_depth +
        // emitted first so LessEqual layering keeps it underneath.
        let mut backdrop: Option<HatchModel> = None;
        if let Some(e) = entity {
            let mut style =
                crate::scene::view::render::render_style_for_viewport(&self.session.document, e, viewport);
            style.0 = crate::scene::view::render::adapt_to_bg(style.0, hatch_bg);
            m.aci = style.4;
            m.line_weight_px = style.3;
            // Gradient RGB comes from its own colour stops, while
            // transparency remains an entity property shared by both
            // stops. Solid/pattern fills take the complete style.
            if matches!(m.pattern, model::hatch_model::HatchPattern::Gradient { .. }) {
                m.set_alpha(style.0[3]);
            } else {
                m.color = style.0;
            }
            if let EntityType::Hatch(dxf) = e {
                backdrop = self.hatch_backdrop(dxf, &m, (style.0, style.4), viewport);
                match &mut m.pattern {
                    // Pattern built from the hatch's own stored lines is
                    // already final (scale 1 / angle 0) — don't re-apply
                    // pattern_scale/angle. Only the catalog-derived path
                    // (empty stored lines) needs the override.
                    model::hatch_model::HatchPattern::Pattern(_)
                        if dxf.pattern.lines.is_empty() =>
                    {
                        m.angle_offset = dxf.pattern_angle as f32;
                        m.scale = dxf.pattern_scale as f32;
                    }
                    model::hatch_model::HatchPattern::Gradient {
                        angle_deg, shift, ..
                    } => {
                        *angle_deg = dxf.gradient_color.angle.to_degrees() as f32;
                        *shift = dxf.gradient_color.shift as f32;
                    }
                    model::hatch_model::HatchPattern::Pattern(_)
                    | model::hatch_model::HatchPattern::Solid => {}
                }
            }
        }
        if entity.is_some_and(|e| crate::scene::view::render::layer_locked(&self.session.document, e)) {
            self.fade_locked_fill(&mut m, backdrop.as_mut(), hatch_bg);
        }
        m.color = self.count_color(handle, m.color, self.current_bg());
        if let Some(b) = &mut backdrop {
            b.color = self.count_color(handle, b.color, self.current_bg());
        }
        if tint_selected && self.session.selection_set.selected.contains(&handle) {
            m.color = [0.15, 0.55, 1.00, m.color[3]];
        }
        let d = depth_map.get(&handle.value()).map_or(0.0, |d| d[0]);
        m.draw_depth = d;
        if let Some(b) = &mut backdrop {
            b.draw_depth = d;
        }
        (backdrop, m)
    }

    pub(super) fn synced_hatch_models(&self, spec: &ViewSpec, tint_selected: bool) -> Vec<HatchModel> {
        self.synced_hatch_models_hosted(spec, tint_selected).0
    }

    /// `synced_hatch_models` plus, for every model, the top-level reference
    /// that draws it (`Handle::NULL` for a fill drawn directly), index for
    /// index.
    pub(super) fn synced_hatch_models_hosted(
        &self,
        spec: &ViewSpec,
        tint_selected: bool,
    ) -> (Vec<HatchModel>, Vec<Handle>) {
        let ViewSpec {
            block: target_block,
            bg: hatch_bg,
            anno_override: _,
            annotation_scale: annotation_scale_handle,
            all_visible,
            frozen,
            style_viewport: viewport,
        } = *spec;
        // synced_hatch_models is cached on geometry_epoch and the GPU
        // upload is keyed on geometry_epoch only (see render.rs — hatch
        // buffers are "static"). Don't view-cull here; the per-frame
        // state in compute_hatch_lod handles the frustum cull and the dot of
        // a fill under 2 px at draw time, which keeps the GPU upload set stable
        // across pan/zoom.
        //
        // Every content viewport supplies the block it renders. Do not depend
        // on camera/frustum culling to separate paper and model coordinates:
        // overlapping coordinates otherwise make foreign fills visible.
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let depth_map = self.draw_depth_map();
        let constraint_display = (self.constraint_shading_active()
            && self.block_edit.block_edit_block == Some(target_block))
        .then(|| {
            (
                self.block_constraint_report(target_block),
                self.constraint_palette(),
            )
        });
        let (mut models, mut hosts): (Vec<_>, Vec<_>) = self
            .models.hatches
            .iter()
            .filter(|(&handle, _)| {
                self.hatch_fill_shown(
                    handle,
                    target_block,
                    frozen,
                    annotation_scale_handle,
                    all_visible,
                )
            })
            .flat_map(|(&handle, model)| {
                let (backdrop, mut model) = self.synced_hatch_model(
                    handle,
                    model,
                    annotation_scale_handle,
                    viewport,
                    hatch_bg,
                    &depth_map,
                    tint_selected,
                );
                if let Some((report, palette)) = &constraint_display {
                    if let Some(mut color) = self.constraint_display_color(report, handle, palette)
                    {
                        color[3] = model.color[3];
                        model.color = color;
                        if let crate::scene::model::hatch_model::HatchPattern::Gradient {
                            color2,
                            ..
                        } = &mut model.pattern
                        {
                            *color2 = color;
                        }
                    }
                }
                backdrop
                    .into_iter()
                    .chain(std::iter::once(model))
                    .map(move |model| (model, handle))
            })
            .unzip();

        let direct_ms = crate::perf::elapsed_ms(started);
        let direct = models.len();
        // Background for adapting block-child hatch colours at the leaf (#221).
        // Instanced/owned hatch leaves are produced by the shared scene graph.
        for (host, model) in self
            .instanced_fills_for_scale(spec, tint_selected)
            .iter()
        {
            hosts.push(*host);
            models.push(model.clone());
        }

        // Wide polyline bands remain on the wire path, including inside block
        // instances; the graph does not reclassify them as hatch fills.
        if started.is_some() {
            crate::perf_record!(
                "[perf] hatch-models-detail direct={direct} {direct_ms:.1}ms instanced={} total={:.1}ms",
                models.len() - direct,
                crate::perf::elapsed_ms(started)
            );
        }
        (models, hosts)
    }

    /// Fills placed through references, as `synced_hatch_models` draws them.
    /// The last walk under the same inputs at another scale is reused for
    /// every reference the scale does not reach; only those are walked again.
    #[allow(clippy::too_many_arguments)]
    fn instanced_fills_for_scale(
        &self,
        spec: &ViewSpec,
        tint_selected: bool,
    ) -> std::sync::Arc<Vec<(Handle, HatchModel)>> {
        let ViewSpec {
            block: target_block,
            bg: hatch_bg,
            anno_override: _,
            annotation_scale: annotation_scale_handle,
            all_visible,
            frozen,
            style_viewport: viewport,
        } = *spec;
        use std::hash::{Hash, Hasher};
        let mut hasher = rustc_hash::FxHasher::default();
        (
            target_block,
            // The layer walk is the one input the active layout changes: a
            // sheet showing the same model reuses the walk of another.
            Self::layer_walk_sig(self.render_space_layer_walk(target_block, viewport)),
            hatch_bg.map(f32::to_bits),
            tint_selected,
            frozen.map(Self::frozen_layers_sig),
            all_visible,
            // A viewport changes its fills only through layer overrides.
            viewport.filter(|_| self.viewport_style_key(viewport) != 0),
            // Only a tinted walk depends on the selection.
            tint_selected.then(|| self.selected_hatch_sig()),
        )
            .hash(&mut hasher);
        let inputs = hasher.finish();
        let walk = |targets: Option<&rustc_hash::FxHashSet<Handle>>| {
            self.instanced_hatch_models_hosted_for_document(
                &self.session.document,
                target_block,
                hatch_bg,
                tint_selected,
                frozen,
                annotation_scale_handle,
                all_visible,
                viewport,
                targets,
                false,
                false,
            )
        };
        // Still the walk's answer while no fill and no reference changed, as
        // the viewport fill cache judges it (a new viewport is such an edit).
        let last = self.memos.instanced_fills.borrow().get(&inputs).and_then(|last| {
            self.category_cache_valid(
                    last.epoch,
                    crate::scene::CACHE_CATEGORY_HATCH | crate::scene::CACHE_CATEGORY_INSERT_HATCH,
                    |h| {
                        self.models.hatches.contains_key(&h)
                            || matches!(self.session.document.get_entity(h), Some(EntityType::Insert(_)))
                    },
                )
            .then(|| (last.scale, std::sync::Arc::clone(&last.fills)))
        });
        let fills = match last {
            Some((scale, fills)) if scale == annotation_scale_handle => return fills,
            Some((_, fills)) => {
                let started = crate::perf::enabled().then(iced::time::Instant::now);
                let reached = self.scale_reaching_blocks();
                let document = &self.session.document;
                let mut affected: rustc_hash::FxHashSet<Handle> = rustc_hash::FxHashSet::default();
                if let Some(record) = document.block_records.iter().find(|record| record.handle == target_block) {
                    for &handle in &record.entity_handles {
                        if let Some(entity @ EntityType::Insert(insert)) = document.get_entity(handle) {
                            if reached.contains(&insert.block_name.to_ascii_uppercase())
                                || crate::scene::annotative::is_annotative(document, entity)
                            {
                                affected.insert(handle);
                            }
                        }
                    }
                }
                let mut derived: Vec<(Handle, HatchModel)> =
                    fills.iter().filter(|(host, _)| !affected.contains(host)).cloned().collect();
                if !affected.is_empty() {
                    derived.extend(walk(Some(&affected)));
                }
                if let Some(started) = started {
                    crate::perf_record!(
                        "[perf] fills-derive {:.1}ms affected={} kept={} total={}",
                        crate::perf::elapsed_ms(Some(started)),
                        affected.len(),
                        fills.len(),
                        derived.len()
                    );
                }
                derived
            }
            None => match self.fills_from_unfrozen(spec, tint_selected, &walk) {
                // Not kept: the unfrozen fills are, and this costs a filter.
                Some(fills) => return std::sync::Arc::new(fills),
                None => {
                    if crate::perf::enabled() {
                        crate::perf_record!(
                            "[perf] fills-walk full inputs={inputs:x} known={}",
                            self.memos.instanced_fills.borrow().len()
                        );
                    }
                    let targets =
                        self.content_walk_targets(self.render_scene_root(target_block).content_block());
                    walk(Some(&targets))
                }
            },
        };
        let fills = std::sync::Arc::new(fills);
        let mut memo = self.memos.instanced_fills.borrow_mut();
        // One per source drawn (the sheet's own fills and its viewports');
        // a bound keeps abandoned ones from piling up. The model's own walk
        // serves every sheet: it goes last.
        if memo.len() >= 8 && !memo.contains_key(&inputs) {
            memo.retain(|_, walk| walk.model);
            if memo.len() >= 8 {
                memo.clear();
            }
        }
        memo.insert(
            inputs,
            crate::scene::InstancedFills {
                epoch: self.epochs.geometry_epoch,
                scale: annotation_scale_handle,
                fills: std::sync::Arc::clone(&fills),
                model: frozen.is_none_or(|frozen| frozen.is_empty())
                    && target_block == self.model_space_block_handle(),
            },
        );
        fills
    }

    /// A view freezing layers draws the fills of the same view with nothing
    /// frozen, less the references the frozen layers reach, which are walked
    /// again with the layers frozen: the walk of every reference is the
    /// bulk of the time a sheet takes to show its viewports.
    ///
    /// `None` when the view freezes nothing, overrides a layer's style, or
    /// the layer index is not built: the full walk answers it then.
    fn fills_from_unfrozen(
        &self,
        spec: &ViewSpec,
        tint_selected: bool,
        walk: &dyn Fn(Option<&rustc_hash::FxHashSet<Handle>>) -> Vec<(Handle, HatchModel)>,
    ) -> Option<Vec<(Handle, HatchModel)>> {
        let frozen = spec.frozen.filter(|frozen| !frozen.is_empty())?;
        if self.viewport_style_key(spec.style_viewport) != 0 {
            return None;
        }
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let (hidden, changed, _) = self.frozen_view_hidden(frozen, &[])?;
        let unfrozen = self.instanced_fills_for_scale(&ViewSpec { frozen: None, ..*spec }, tint_selected);
        let mut affected: rustc_hash::FxHashSet<Handle> = (*hidden).clone();
        affected.extend(changed.iter().copied());
        let mut fills: Vec<(Handle, HatchModel)> =
            unfrozen.iter().filter(|(host, _)| !affected.contains(host)).cloned().collect();
        let kept = fills.len();
        fills.extend(walk(Some(&affected)));
        if let Some(started) = started {
            crate::perf_record!(
                "[perf] fills-unfrozen {:.1}ms affected={} kept={kept} total={}",
                crate::perf::elapsed_ms(Some(started)),
                affected.len(),
                fills.len()
            );
        }
        Some(fills)
    }

    /// Fresh fills for just the given INSERTs (as `synced_hatch_models`
    /// would produce them), each with its host reference.
    pub(super) fn hatch_models_for_hosts(
        &self,
        target_block: Handle,
        hosts: &rustc_hash::FxHashSet<Handle>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
    ) -> Vec<(Handle, HatchModel)> {
        let hatch_bg = self.current_bg();
        self.instanced_hatch_models_hosted_for_document(
            &self.session.document,
            target_block,
            hatch_bg,
            false,
            None,
            annotation_scale_handle,
            all_visible,
            None,
            Some(hosts),
            false,
            false,
        )
    }

    /// Materialize hatch leaves reached through visible scene containers in
    /// `layout_block`, with transforms and inherited styles already resolved.
    ///
    /// Shared by the on-screen hatch set (`synced_hatch_models`) and the
    /// paper/export hatch set (`paper_canvas_hatches`) so a plot draws
    /// block-internal hatches identically to the viewport.
    ///
    /// `hatch_bg` adapts pure black/white leaf colours to the target
    /// background; `tint_selected` re-colours fills of a selected INSERT
    /// (screen highlight) and should be `false` for export.
    pub(super) fn instanced_hatch_models(
        &self,
        layout_block: Handle,
        hatch_bg: [f32; 4],
        tint_selected: bool,
        frozen: Option<&rustc_hash::FxHashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
    ) -> Vec<(Handle, HatchModel)> {
        // Each fill with the top-level reference that places it, so a cache
        // can tell which references to watch.
        self.instanced_hatch_models_hosted_for_document(
            &self.session.document,
            layout_block,
            hatch_bg,
            tint_selected,
            frozen,
            annotation_scale_handle,
            all_visible,
            viewport,
            None,
            false,
            false,
        )
    }

    fn layer_plottable_in_context(
        &self,
        entity: &EntityType,
        context: &crate::scene::render_graph::InstanceContext,
    ) -> bool {
        let layer = context.effective_layer(&entity.common().layer);
        self.session.document
            .layers
            .get(&layer)
            .map(|layer| layer.is_plottable)
            .unwrap_or(true)
    }

    pub(super) fn instanced_plot_hatch_models(
        &self,
        layout_block: Handle,
        hatch_bg: [f32; 4],
        frozen: Option<&rustc_hash::FxHashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
    ) -> Vec<HatchModel> {
        self.instanced_hatch_models_filtered(
            layout_block,
            hatch_bg,
            false,
            frozen,
            annotation_scale_handle,
            all_visible,
            viewport,
            None,
            false,
            true,
        )
    }
    /// Build live hatch overlays for INSERT grip previews. The edited INSERT
    /// is intentionally hidden from the resident scene while its current
    /// document entity moves, so include that hidden target and reuse the full
    /// block-expansion path for nested inserts, inherited styles and XCLIP.
    /// [`Self::preview_insert_hatch_models`] tinted as selected, taken from
    /// the untinted walk of the whole space (memoized across selections)
    /// instead of walking every selected reference again: SELECT ALL walked
    /// every reference holding a fill (~100 ms).
    pub(super) fn selected_insert_hatch_models(&self, handles: &[Handle]) -> Vec<HatchModel> {
        if !self.previews.preview_hidden.is_empty() {
            return self.preview_insert_hatch_models(handles);
        }
        let targets: rustc_hash::FxHashSet<Handle> = handles.iter().copied().collect();
        if targets.is_empty() {
            return Vec::new();
        }
        let frozen = self.interaction_frozen_set();
        let fills = self.instanced_fills_for_scale(&self.interaction_view_spec(&frozen), false);
        fills
            .iter()
            .filter(|(host, _)| targets.contains(host))
            .map(|(_, model)| {
                let mut model = model.clone();
                model.color = [0.15, 0.55, 1.00, model.color[3]];
                model
            })
            .collect()
    }

    pub(super) fn preview_insert_hatch_models(&self, handles: &[Handle]) -> Vec<HatchModel> {
        let targets: rustc_hash::FxHashSet<Handle> = handles
            .iter()
            .copied()
            .filter(|&handle| {
                matches!(
                    self.session.document.get_entity(handle),
                    Some(EntityType::Insert(_))
                )
            })
            .collect();
        if targets.is_empty() {
            return Vec::new();
        }
        let frozen = self.interaction_frozen_set();
        let spec = self.interaction_view_spec(&frozen);
        self.instanced_hatch_models_filtered(
            spec.block,
            spec.bg,
            true,
            spec.frozen,
            spec.annotation_scale,
            spec.all_visible,
            spec.style_viewport,
            Some(&targets),
            true,
            false,
        )
    }

    fn instanced_hatch_models_filtered(
        &self,
        layout_block: Handle,
        hatch_bg: [f32; 4],
        tint_selected: bool,
        frozen: Option<&rustc_hash::FxHashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
        targets: Option<&rustc_hash::FxHashSet<Handle>>,
        include_preview_hidden: bool,
        plot_only: bool,
    ) -> Vec<HatchModel> {
        self.instanced_hatch_models_for_document(
            &self.session.document,
            layout_block,
            hatch_bg,
            tint_selected,
            frozen,
            annotation_scale_handle,
            all_visible,
            viewport,
            targets,
            include_preview_hidden,
            plot_only,
        )
    }

    pub(super) fn instanced_hatch_models_for_document(
        &self,
        document: &Document,
        layout_block: Handle,
        hatch_bg: [f32; 4],
        tint_selected: bool,
        frozen: Option<&rustc_hash::FxHashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
        targets: Option<&rustc_hash::FxHashSet<Handle>>,
        include_preview_hidden: bool,
        plot_only: bool,
    ) -> Vec<HatchModel> {
        self.instanced_hatch_models_hosted_for_document(
            document,
            layout_block,
            hatch_bg,
            tint_selected,
            frozen,
            annotation_scale_handle,
            all_visible,
            viewport,
            targets,
            include_preview_hidden,
            plot_only,
        )
        .into_iter()
        .map(|(_, model)| model)
        .collect()
    }

    /// The same models, each paired with the top-level reference that draws
    /// it, so a later edit of one reference can replace just its fills.
    pub(super) fn instanced_hatch_models_hosted_for_document(
        &self,
        document: &Document,
        layout_block: Handle,
        hatch_bg: [f32; 4],
        tint_selected: bool,
        frozen: Option<&rustc_hash::FxHashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
        targets: Option<&rustc_hash::FxHashSet<Handle>>,
        include_preview_hidden: bool,
        plot_only: bool,
    ) -> Vec<(Handle, HatchModel)> {
        // Only fills placed through a block reference come out of this walk;
        // with no hatch in any block definition there are none, and the walk
        // of every object in the space would find nothing.
        if !crate::scene::render_graph::any_block_definition_holds(document, |entity| {
            matches!(entity, EntityType::Hatch(_))
        }) {
            return Vec::new();
        }
        let constraint_display = (!plot_only
            && self.constraint_shading_active()
            && self.block_edit.block_edit_block == Some(layout_block))
        .then(|| {
            (
                self.block_constraint_report(layout_block),
                self.constraint_palette(),
            )
        });
        let depth_map = self.draw_depth_map();
        let visibility_reveal = if plot_only {
            rustc_hash::FxHashSet::default()
        } else {
            self.visibility_reveal_handles()
        };
        // Plot passes draw the stored drawing; live renders of the walked
        // space hide layers outside its visible set (foreign viewports
        // resolve to `None` inside `render_space_layer_walk`).
        let layer_walk = (!plot_only)
            .then(|| self.render_space_layer_walk(layout_block, viewport))
            .flatten();
        let graph = crate::scene::render_graph::RenderSceneGraph::new(
            document,
            frozen,
            annotation_scale_handle,
            all_visible,
            depth_map.as_ref(),
        )
        .with_refedit_placements(&self.caches.refedit_placements)
        .with_visibility_reveal(&visibility_reveal)
        .with_revealed((!plot_only).then_some(&self.session.visibility.revealed))
        .with_layer_walk(layer_walk)
        .with_annotation_scale(self.display_settings.annotation_scale)
        .with_viewport(viewport);
        let mut hatch_block_memo = std::collections::HashMap::new();
        let mut models = Vec::new();
        let mut hatch_sources = rustc_hash::FxHashMap::default();
        graph.walk_root_filtered(
            self.render_scene_root(layout_block),
            targets,
            |entity, context| {
                let common = entity.common();

                if plot_only && !self.layer_plottable_in_context(entity, context) {
                    return false;
                }

                if context.is_instanced() {
                    return crate::scene::render_graph::member_leads_to_kind(
                        document,
                        entity,
                        &mut hatch_block_memo,
                        &|entity| matches!(entity, EntityType::Hatch(_)),
                    );
                }
                // REFEDIT draws the working hatches separately. Hide only
                // the checked-out INSERT, including its nested fills.
                if !plot_only && self.session.visibility.refedit_hidden == Some(common.handle) {
                    return false;
                }
                if (self.session.visibility.object_isolation.hides(common.handle)
                    && (plot_only || !self.session.is_revealed(common.handle)))
                    || (!include_preview_hidden && self.previews.preview_hidden.contains(&common.handle))
                    || self.parametrics.hidden_dynamic_dimensions.contains(&common.handle)
                    // A dynamic dimension never plots.
                    || (plot_only && self.is_dynamic_dimension(common.handle))
                {
                    return false;
                }
                if targets.is_some() {
                    return matches!(entity, EntityType::Insert(_));
                }
                let block_uses: Vec<_> =
                    crate::scene::render_graph::entity_render_block_uses(document, entity, 1.0)
                        .into_iter()
                        .filter(|block_use| block_use.active)
                        .collect();
                if block_uses.is_empty() {
                    true
                } else {
                    block_uses.into_iter().any(|block_use| {
                        crate::scene::render_graph::block_contains_hatch(
                            document,
                            &block_use.insert.block_name,
                            &mut hatch_block_memo,
                        )
                    })
                }
            },
            |entity, context| {
                if !context.is_instanced() {
                    return;
                }
                let EntityType::Hatch(source_hatch) = entity else {
                    return;
                };
                if plot_only && !self.layer_plottable_in_context(entity, context) {
                    return;
                }
                let style = context.style_for(document, entity);
                let color = crate::scene::view::render::adapt_to_bg(style.0, hatch_bg);

                let mut hatch = source_hatch.clone();
                crate::entities::hatch::place_hatch(&mut hatch, &context.transform);
                let Some(mut model) = Self::hatch_model_from_dxf(&hatch, color) else {
                    return;
                };
                model.entity = Some(source_hatch.common.handle);
                model.effective_layer = Some(std::sync::Arc::from(
                    context.effective_layer(&source_hatch.common.layer),
                ));
                // On screen, a fill on a locked layer, or placed by a reference
                // on one at any depth, fades as the lines of that reference do.
                // A plot does not fade.
                let locked = |layer: &str| crate::scene::view::render::layer_locked_by_name(document, layer);
                if !plot_only
                    && (model.effective_layer.as_deref().is_some_and(locked)
                        || context.insert_path.iter().any(|insert| locked(&insert.common.layer)))
                {
                    self.fade_locked_fill(&mut model, None, hatch_bg);
                }
                // A fill inside a referenced drawing fades by XDWGFADECTL, as
                // the reference's lines do (#4793).
                let in_xref = context.insert_path.iter().any(|insert| {
                    document
                        .block_records
                        .get(&insert.block_name)
                        .is_some_and(|record| record.flags.is_xref || record.flags.is_xref_overlay)
                });
                if !plot_only && in_xref {
                    use crate::scene::cache::block_cache::xref_fade;
                    let options = self.display_settings.display_options;
                    model.color = xref_fade(model.color, hatch_bg, options);
                    if let crate::scene::model::hatch_model::HatchPattern::Gradient { color2, .. } =
                        &mut model.pattern
                    {
                        *color2 = xref_fade(*color2, hatch_bg, options);
                    }
                }
                if let Some((report, palette)) = &constraint_display {
                    if let Some(mut color) =
                        self.constraint_display_color(report, context.root_handle, palette)
                    {
                        color[3] = model.color[3];
                        model.color = color;
                        if let crate::scene::model::hatch_model::HatchPattern::Gradient {
                            color2,
                            ..
                        } = &mut model.pattern
                        {
                            *color2 = color;
                        }
                    }
                }
                model.aci = style.4;
                model.line_weight_px = style.3;
                model.draw_depth =
                    context.draw_depth(source_hatch.common.handle, depth_map.as_ref());
                if !pick::xclip::clip_hatch(&mut model, &context.clips, &context.turned_clips) {
                    return;
                }
                model.color = self.count_color(context.root_handle, model.color, hatch_bg);
                if tint_selected && self.session.selection_set.selected.contains(&context.root_handle) {
                    model.color = [0.15, 0.55, 1.00, model.color[3]];
                }
                let matrix = &context.transform.matrix.m;
                let linear = [
                    matrix[0][0].to_bits(),
                    matrix[0][1].to_bits(),
                    matrix[0][2].to_bits(),
                    matrix[1][0].to_bits(),
                    matrix[1][1].to_bits(),
                    matrix[1][2].to_bits(),
                    matrix[2][0].to_bits(),
                    matrix[2][1].to_bits(),
                    matrix[2][2].to_bits(),
                ];
                // Two cuts of an upright fill may look the same from above.
                let upright = model
                    .fill_plane_boundary
                    .iter()
                    .filter(|_| !context.turned_clips.is_empty())
                    .flat_map(|outline| outline.iter());
                let key = (
                    source_hatch.common.handle.value(),
                    linear,
                    model
                        .boundary
                        .iter()
                        .chain(upright)
                        .flat_map(|point| point.map(f32::to_bits))
                        .collect::<Vec<_>>(),
                    model.color.map(f32::to_bits),
                    model.angle_offset.to_bits(),
                    model.scale.to_bits(),
                    model.line_weight_px.to_bits(),
                    model.aci,
                );
                let source_id = *hatch_sources
                    .entry(key)
                    .or_insert_with(crate::scene::model::instance_model::next_source_id);
                model.render_instance = Some(crate::scene::model::instance_model::RenderInstance {
                    source_id,
                    translation: [matrix[0][3], matrix[1][3], matrix[2][3]],
                });
                models.push((context.root_handle, model));
            },
        );
        models
    }

    /// Wipeout fill models — rendered in a separate pass AFTER wires so that
    /// wipeouts correctly mask everything below them in the draw order.
    pub fn wipeout_models(
        &self,
        target_block: Handle,
        frozen: Option<&rustc_hash::FxHashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
    ) -> Vec<HatchModel> {
        let bg_color = self.current_bg();
        self.wipeout_models_for_block_graph(
            target_block,
            frozen,
            annotation_scale_handle,
            all_visible,
            bg_color,
            false,
            viewport,
        )
    }

    pub(super) fn wipeout_models_for_block_graph(
        &self,
        target_block: Handle,
        frozen: Option<&rustc_hash::FxHashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        bg_color: [f32; 4],
        plot_only: bool,
        viewport: Option<Handle>,
    ) -> Vec<HatchModel> {
        let attached = self.attached_masks(
            target_block,
            frozen,
            annotation_scale_handle,
            all_visible,
            bg_color,
            plot_only,
            viewport,
        );
        // Without a single mask in the drawing there is nothing to place;
        // skip the walk of every object in the space.
        if !self
            .session.document
            .entities()
            .any(|entity| matches!(entity, EntityType::Wipeout(_)))
        {
            return attached;
        }
        let depth_map = self.draw_depth_map();
        let visibility_reveal = if plot_only {
            rustc_hash::FxHashSet::default()
        } else {
            self.visibility_reveal_handles()
        };
        // LAYWALK hides block-tree wipeouts only in the walked space itself.
        let layer_walk = (!plot_only)
            .then(|| self.render_space_layer_walk(target_block, viewport))
            .flatten();
        let graph = crate::scene::render_graph::RenderSceneGraph::new(
            &self.session.document,
            frozen,
            annotation_scale_handle,
            all_visible,
            depth_map.as_ref(),
        )
        .with_refedit_placements(&self.caches.refedit_placements)
        .with_visibility_reveal(&visibility_reveal)
        .with_revealed((!plot_only).then_some(&self.session.visibility.revealed))
        .with_layer_walk(layer_walk)
        .with_annotation_scale(self.display_settings.annotation_scale);
        let mut models = attached;
        let mut wipeout_sources = rustc_hash::FxHashMap::default();
        let mut wipeout_block_memo = std::collections::HashMap::new();
        graph.walk_root(
            self.render_scene_root(target_block),
            |entity, context| {
                let common = entity.common();
                if plot_only && !self.layer_plottable_in_context(entity, context) {
                    return false;
                }
                if context.is_instanced() {
                    return crate::scene::render_graph::member_leads_to_kind(
                        &self.session.document,
                        entity,
                        &mut wipeout_block_memo,
                        &|entity| matches!(entity, EntityType::Wipeout(_)),
                    );
                }
                if self.entity_temporarily_hidden(common.handle)
                    || (plot_only
                        && self
                            .session
                            .visibility
                            .object_isolation
                            .hides(common.handle))
                {
                    return false;
                }
                // Skip the placements of blocks that hold no mask, as the
                // hatch walk does: they are most of a large drawing.
                let block_uses: Vec<_> =
                    crate::scene::render_graph::entity_render_block_uses(&self.session.document, entity, 1.0)
                        .into_iter()
                        .filter(|block_use| block_use.active)
                        .collect();
                block_uses.is_empty()
                    || block_uses.into_iter().any(|block_use| {
                        crate::scene::render_graph::block_contains_wipeout(
                            &self.session.document,
                            &block_use.insert.block_name,
                            &mut wipeout_block_memo,
                        )
                    })
            },
            |entity, context| {
                let EntityType::Wipeout(source) = entity else {
                    return;
                };
                // Show image, Show clipped and Background transparency: the
                // mask hides what is behind only when shown, clipped and opaque.
                if !crate::entities::raster_image::wipeout_masks(source) {
                    return;
                }
                let mut wipeout = source.clone();
                if context.is_instanced() {
                    wipeout.insertion_point = context.transform.apply(source.insertion_point);
                    wipeout.u_vector = context.transform.apply_rotation(source.u_vector);
                    wipeout.v_vector = context.transform.apply_rotation(source.v_vector);
                }
                let Some(mut fill_plane) = Self::wipeout_fill_plane(&wipeout) else {
                    return;
                };
                let (world_origin, mut boundary) = Self::wipeout_boundary_2d(&wipeout);
                // One that does not lie level is cut in its own plane: from above it may have
                // no area.
                let [x_axis, y_axis] =
                    [fill_plane.0.x_axis, fill_plane.0.y_axis].map(glam::DVec3::from);
                let level = x_axis.cross(y_axis).normalize_or_zero().z.abs() > 1.0 - 1e-9;
                let from_above = if level { context.clips.as_slice() } else { &[] };
                for clip in from_above {
                    let clip = clip.holding(pick::xclip::fill_points(&boundary, world_origin, None));
                    let outline = clip.outline();
                    boundary = pick::xclip::clip_hatch_boundary(&boundary, world_origin, outline);
                }
                if boundary.len() < 3 {
                    return;
                }
                if !from_above.is_empty() {
                    let Some(local) =
                        Self::wipeout_boundary_at_xy(fill_plane.0, world_origin, &boundary)
                    else {
                        return;
                    };
                    fill_plane.1 = local;
                }
                let in_plane = &context.clips[from_above.len()..];
                for clip in in_plane.iter().chain(&context.turned_clips) {
                    fill_plane.1 = clip.cut_in_plane(&fill_plane.0, &fill_plane.1);
                    boundary =
                        pick::xclip::outline_from_above(&fill_plane.0, world_origin, &fill_plane.1);
                }
                if boundary.len() < 3 {
                    return;
                }
                // A selected mask keeps its look; the halo shows the
                // selection (`selected_hatch_overlay_models`).
                let color = bg_color;
                let render_instance = if context.is_instanced() {
                    let matrix = &context.transform.matrix.m;
                    let linear = [
                        matrix[0][0].to_bits(),
                        matrix[0][1].to_bits(),
                        matrix[0][2].to_bits(),
                        matrix[1][0].to_bits(),
                        matrix[1][1].to_bits(),
                        matrix[1][2].to_bits(),
                        matrix[2][0].to_bits(),
                        matrix[2][1].to_bits(),
                        matrix[2][2].to_bits(),
                    ];
                    let upright = fill_plane.1.iter().filter(|_| {
                        !in_plane.is_empty() || !context.turned_clips.is_empty()
                    });
                    let key = (
                        source.common.handle.value(),
                        linear,
                        boundary
                            .iter()
                            .chain(upright)
                            .flat_map(|point| point.map(f32::to_bits))
                            .collect::<Vec<_>>(),
                        color.map(f32::to_bits),
                    );
                    let source_id = *wipeout_sources
                        .entry(key)
                        .or_insert_with(crate::scene::model::instance_model::next_source_id);
                    Some(crate::scene::model::instance_model::RenderInstance {
                        source_id,
                        translation: [matrix[0][3], matrix[1][3], matrix[2][3]],
                    })
                } else {
                    None
                };
                models.push(HatchModel {
                    // The object a pick or selection names: the reference
                    // drawing it, for a mask inside a block.
                    entity: Some(if context.is_instanced() {
                        context.root_handle
                    } else {
                        source.common.handle
                    }),
                    effective_layer: Some(std::sync::Arc::from(
                        context.effective_layer(&source.common.layer),
                    )),
                    render_instance,
                    draw_depth: context.draw_depth(source.common.handle, depth_map.as_ref()),
                    ..Self::mask_model(world_origin, boundary, fill_plane, color)
                });
            },
        );
        models
    }

    /// A mask of `color` over `boundary`, of no object yet.
    fn mask_model(
        world_origin: [f64; 2],
        boundary: Vec<[f32; 2]>,
        (plane, plane_boundary): (model::hatch_model::FillPlane, Vec<[f32; 2]>),
        color: [f32; 4],
    ) -> HatchModel {
        HatchModel {
            entity: None,
            effective_layer: None,
            pattern_origin: None,
            render_instance: None,
            boundary: Arc::new(boundary),
            boundary_wcs: None,
            fill_plane: Some(plane),
            fill_plane_boundary: Some(Arc::new(plane_boundary)),
            boundary_exterior: None,
            boundary_sources: None,
            boundary_paths: None,
            style: document::entities::HatchStyleType::Normal,
            pattern: model::hatch_model::HatchPattern::Solid,
            name: "WIPEOUT_FILL".into(),
            color,
            aci: 0,
            line_weight_px: 1.0,
            angle_offset: 0.0,
            scale: 1.0,
            world_origin,
            draw_depth: 0.0,
        }
    }

    /// The masks plugins show with objects of `target_block` (#5990). Each
    /// lies just under its object: over all that is drawn before the object,
    /// and under the object's own lines and the parts shown with it.
    #[allow(clippy::too_many_arguments)]
    fn attached_masks(
        &self,
        target_block: Handle,
        frozen: Option<&rustc_hash::FxHashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        bg_color: [f32; 4],
        plot_only: bool,
        viewport: Option<Handle>,
    ) -> Vec<HatchModel> {
        let store = &self.session.visibility.attached_graphics;
        let mut owners: Vec<Handle> = store.masked().map(|(owner, _)| owner).collect();
        if owners.is_empty() {
            return Vec::new();
        }
        // Two plugins can each show one with the same object.
        owners.sort_unstable();
        owners.dedup();
        let document = &self.session.document;
        let depth_map = self.draw_depth_map();
        let layer_walk = (!plot_only)
            .then(|| self.render_space_layer_walk(target_block, viewport))
            .flatten();
        let scale = self.mask_scale(target_block, annotation_scale_handle);
        let mut models = Vec::new();
        for owner in owners {
            let Some(entity) = document.get_entity(owner) else { continue };
            let common = entity.common();
            let layer = document.layers.get(&common.layer);
            let plots = !plot_only
                || layer.is_none_or(|layer| {
                    layer.is_plottable
                        && !crate::scene::render_graph::layer_hides_entity(document, entity, layer)
                });
            if !plots
                || !self.resident_entity_visible_for_walk(
                    entity,
                    target_block,
                    frozen,
                    annotation_scale_handle,
                    all_visible,
                    layer_walk,
                )
            {
                continue;
            }
            let [depth, half] = depth_map.get(&owner.value()).copied().unwrap_or_default();
            for part in store.entities(common, scale) {
                let EntityType::Wipeout(mask) = part else { continue };
                let Some(fill_plane) = Self::wipeout_fill_plane(&mask) else { continue };
                let (world_origin, boundary) = Self::wipeout_boundary_2d(&mask);
                models.push(HatchModel {
                    entity: Some(owner),
                    effective_layer: Some(Arc::from(common.layer.as_str())),
                    draw_depth: depth - half * 0.5,
                    ..Self::mask_model(world_origin, boundary, fill_plane, bg_color)
                });
            }
        }
        models
    }

    /// What a paper unit of a mask measures in a view of `block` at the
    /// annotation scale `scale`, as the lines beside it are drawn
    /// ([`Self::effective_anno`]).
    fn mask_scale(&self, block: Handle, scale: Option<Handle>) -> f64 {
        if self.session.current_layout != "Model" && block == self.current_layout_block_handle() {
            return 1.0;
        }
        match scale.and_then(|handle| self.session.document.objects.get(&handle)) {
            Some(ObjectType::Scale(scale)) => scale.inverse_factor(),
            _ => f64::from(self.display_settings.annotation_scale),
        }
    }

    /// [`Self::mask_scale`] as a cache key; 0 while no mask is in paper units.
    pub(super) fn paper_mask_sig(&self, block: Handle, scale: Option<Handle>) -> u64 {
        if self.session.visibility.attached_graphics.masked().any(|(_, paper)| paper) {
            self.mask_scale(block, scale).to_bits() | 1
        } else {
            0
        }
    }

    /// Has every view work its masks out again: a plugin showed or took away
    /// one, which no change of the drawing tells.
    pub fn forget_masks(&mut self) {
        self.caches.wipeout_cache.get_mut().clear();
        self.caches.frozen_wipeout_cache.get_mut().clear();
        self.caches.paper_sheet_render_cache.get_mut().clear();
    }

    /// Compute the 2D (XY) boundary polygon for a Wipeout entity.
    /// Wipeout fill boundary as small f32 offsets from the returned world_origin
    /// (the insertion point, kept in f64).
    pub(super) fn wipeout_boundary_2d(
        wo: &document::entities::Wipeout,
    ) -> ([f64; 2], Vec<[f32; 2]>) {
        let origin = [wo.insertion_point.x, wo.insertion_point.y];
        let plane = ocs_geom::space::Plane::from_axes(
            [
                wo.insertion_point.x,
                wo.insertion_point.y,
                wo.insertion_point.z,
            ],
            [wo.u_vector.x, wo.u_vector.y, wo.u_vector.z],
            [wo.v_vector.x, wo.v_vector.y, wo.v_vector.z],
        );
        let boundary = Self::wipeout_local_boundary(wo)
            .into_iter()
            .map(|point| {
                if point[0].is_finite() && point[1].is_finite() {
                    let offset = plane.vector_at(point);
                    [offset[0] as f32, offset[1] as f32]
                } else {
                    [f32::NAN; 2]
                }
            })
            .collect();
        (origin, boundary)
    }

    fn wipeout_local_boundary(wo: &document::entities::Wipeout) -> Vec<[f64; 2]> {
        use document::entities::{WipeoutClipMode, WipeoutClipType};
        let mut outer = vec![
            [0.0, 0.0],
            [wo.size.x, 0.0],
            [wo.size.x, wo.size.y],
            [0.0, wo.size.y],
            [0.0, 0.0],
        ];
        if !wo.clipping_enabled
            || wo.clip_boundary_vertices.len() < 3
            || !matches!(wo.clip_type, WipeoutClipType::Polygonal)
        {
            return outer;
        }
        let mut clip: Vec<[f64; 2]> = wo
            .clip_boundary_vertices
            .iter()
            .map(|point| [point.x + wo.size.x * 0.5, wo.size.y * 0.5 - point.y])
            .collect();
        if clip.last() != clip.first() {
            clip.push(clip[0]);
        }
        if matches!(wo.clip_mode, WipeoutClipMode::Inside) {
            outer.push([f64::NAN; 2]);
            outer.extend(clip);
            outer
        } else {
            clip
        }
    }

    fn wipeout_fill_plane(
        wipeout: &document::entities::Wipeout,
    ) -> Option<(model::hatch_model::FillPlane, Vec<[f32; 2]>)> {
        let origin = [
            wipeout.insertion_point.x,
            wipeout.insertion_point.y,
            wipeout.insertion_point.z,
        ];
        let x_axis = [wipeout.u_vector.x, wipeout.u_vector.y, wipeout.u_vector.z];
        let y_axis = [wipeout.v_vector.x, wipeout.v_vector.y, wipeout.v_vector.z];
        ocs_geom::space::Plane::from_axes(origin, x_axis, y_axis).normal()?;
        let boundary = Self::wipeout_local_boundary(wipeout)
            .into_iter()
            .map(|point| [point[0] as f32, point[1] as f32])
            .collect();
        Some((
            model::hatch_model::FillPlane {
                origin,
                x_axis,
                y_axis,
            },
            boundary,
        ))
    }

    fn wipeout_boundary_at_xy(
        plane: model::hatch_model::FillPlane,
        world_origin: [f64; 2],
        boundary: &[[f32; 2]],
    ) -> Option<Vec<[f32; 2]>> {
        let plane = ocs_geom::space::Plane::from_axes(plane.origin, plane.x_axis, plane.y_axis);
        boundary
            .iter()
            .map(|point| {
                if point[0].is_finite() && point[1].is_finite() {
                    plane
                        .coordinates_at_xy([
                            world_origin[0] + point[0] as f64,
                            world_origin[1] + point[1] as f64,
                        ])
                        .map(|point| [point[0] as f32, point[1] as f32])
                } else {
                    Some([f32::NAN; 2])
                }
            })
            .collect()
    }

    pub fn hatch_model_from_dxf(dxf: &DxfHatch, color: [f32; 4]) -> Option<HatchModel> {
        let normal = (dxf.normal.x, dxf.normal.y, dxf.normal.z);
        // Build the boundary in f64 first so the precision-preserving
        // origin computation below sees full WCS precision. We only cast
        // to f32 once at the end, after subtracting the AABB centre, so
        // the stored offsets are small-magnitude with high f32 precision
        // even on large UTM-scale drawings.
        let to_xy = |x: f64, y: f64| -> [f64; 2] {
            let (wx, wy, _) =
                crate::entities::transform::ocs_point_to_wcs((x, y, dxf.elevation), normal);
            [wx, wy]
        };
        if dxf.paths.is_empty() {
            return None;
        }

        let mut rings = Vec::new();
        let mut local_rings = Vec::new();
        let mut ring_sources = Vec::new();
        let mut text_boxes = Vec::new();

        for path in &dxf.paths {
            // TEXTBOX boundary paths (flag bit 3) are the boxes around the
            // texts the hatch leaves clear. They never fill on their own (one
            // taken as a fill boundary paints its rectangle solid: a phantom
            // bar), so they are set apart here and cut a hole further down
            // only where they lie inside the filled area.
            let text_box = path.flags.bits() & 8 != 0;
            // Skip loops flagged not closed (flag bit 5) in a solid or gradient
            // fill: such a loop is left out even when its edges meet, so it
            // neither fills nor cuts an island. A pattern hatch keeps it like
            // any other loop.
            let fills_area = dxf.is_solid || dxf.gradient_color.enabled;
            if fills_area && path.flags.is_not_closed() {
                continue;
            }
            let mut edge_polys: Vec<Vec<[f64; 2]>> = Vec::new();
            for edge in &path.edges {
                if let Some(curve) = crate::entities::hatch::edge_curve(edge) {
                    edge_polys.push(curve.tessellate_angle(ocs_geom::tessellation::DEFAULT_ANGLE));
                }
            }
            // A pattern hatch keeps a loop flagged not closed (#2549) only
            // when its edges really run end to end back to where they began.
            // A remnant whose edges do not meet (a jump back, zero-length
            // edges) is left out, as a fill leaves it out: closing it by force
            // made a sliver that cut a stray hole.
            if path.flags.is_not_closed() && !loop_runs_round(path, &edge_polys) {
                continue;
            }
            let mut local_ring = chain_path_edges(edge_polys);
            if local_ring.is_empty() {
                continue;
            }
            if local_ring.len() >= 3 {
                let first = local_ring[0];
                let last = *local_ring.last().unwrap();
                if (first[0] - last[0]).abs() > 1e-5 || (first[1] - last[1]).abs() > 1e-5 {
                    local_ring.push(first);
                }
            }
            let ring: Vec<[f64; 2]> = local_ring
                .iter()
                .map(|point| to_xy(point[0], point[1]))
                .collect();
            if text_box {
                if local_ring.len() >= 4 {
                    text_boxes.push((ring, local_ring, path));
                }
                continue;
            }
            rings.push(ring);
            local_rings.push((local_ring, path));
            ring_sources.push(path.boundary_handles.clone());
        }

        if rings.is_empty() {
            return None;
        }

        // A single loop cannot nest inside anything, and nothing nests inside
        // it: its depth is definitionally zero, `Outer` and `Ignore` keep it
        // and `Normal` keeps it. Asking the kernel still runs the full
        // simplify pass, which turned a cadastral parcel boundary carrying
        // hundreds of thousands of folded-back segments into minutes per
        // hatch while opening.
        let depths = if rings.len() > 1 {
            ocs_geom::geom2d::ring_nesting_depths(&rings)
        } else {
            vec![0]
        };
        // The island style picks loops by their path flags: Normal keeps the
        // loops flagged external (bit 0), derived (bit 2) or outermost
        // (bit 4), and any loop one level in — a selected island of island
        // the reference flags 0 is not filled, while a first island flagged
        // 0 by another writer still cuts its hole — Outer those flagged
        // external or outermost, and a first island flagged 0 too (the
        // hole a band such as a bent bar's outline leaves, #3503), Ignore only
        // those flagged external. A counter stored as an external loop is a
        // hole even with Ignore. When no loop carries the flag the style
        // needs, nesting depth picks them instead.
        let style_keeps = |path: &document::entities::BoundaryPath| {
            use document::entities::hatch::BoundaryPathFlags;
            let external = BoundaryPathFlags::EXTERNAL.bits();
            let derived = BoundaryPathFlags::DERIVED.bits();
            let outermost = BoundaryPathFlags::OUTERMOST.bits();
            let bits = path.flags.bits();
            match dxf.style {
                document::entities::HatchStyleType::Normal => {
                    bits & (external | derived | outermost) != 0
                }
                document::entities::HatchStyleType::Outer => bits & (external | outermost) != 0,
                document::entities::HatchStyleType::Ignore => bits & external != 0,
            }
        };
        let by_flags = local_rings.iter().any(|(_, path)| style_keeps(path));
        let mut boundary = Vec::new();
        let mut local_boundary = Vec::new();
        let mut boundary_exterior = Vec::new();
        let mut boundary_sources = Vec::new();
        let mut spline_paths = Vec::new();
        for (((ring, (local_ring, path)), sources), depth) in rings
            .into_iter()
            .zip(local_rings)
            .zip(ring_sources)
            .zip(depths)
        {
            let keep = if by_flags {
                style_keeps(path)
                    || (matches!(
                        dxf.style,
                        document::entities::HatchStyleType::Normal
                            | document::entities::HatchStyleType::Outer
                    ) && depth <= 1)
            } else {
                match dxf.style {
                    document::entities::HatchStyleType::Normal => true,
                    document::entities::HatchStyleType::Outer => depth <= 1,
                    document::entities::HatchStyleType::Ignore => depth == 0,
                }
            };
            if !keep {
                continue;
            }
            if !boundary.is_empty() {
                boundary.push([f64::NAN, f64::NAN]);
                local_boundary.push([f32::NAN, f32::NAN]);
            }
            let range = boundary.len()..boundary.len() + ring.len();
            boundary.extend(ring);
            local_boundary.extend(local_ring.iter().map(|&[x, y]| [x as f32, y as f32]));
            if path
                .edges
                .iter()
                .any(|edge| matches!(edge, document::entities::BoundaryEdge::Spline(_)))
            {
                spline_paths.push((path, local_ring, range));
            }
            boundary_exterior.push(depth == 0);
            boundary_sources.push(sources);
        }
        // A text box cuts a hole only where it lies wholly inside the filled
        // area: every corner filled, no edge crossing a kept loop or an
        // earlier box, and no kept loop or earlier box inside it (holes that
        // overlap garble the even-odd fill). Any other box is left out, as
        // before. The Ignore style hatches over islands and text alike.
        if !text_boxes.is_empty() && !matches!(dxf.style, document::entities::HatchStyleType::Ignore)
        {
            // Even-odd: whether `p` lies in the area the closed rings fill.
            fn filled(rings: &[Vec<[f64; 2]>], p: [f64; 2]) -> bool {
                let mut inside = false;
                for ring in rings {
                    for s in ring.windows(2) {
                        let (a, b) = (s[0], s[1]);
                        if (a[1] > p[1]) != (b[1] > p[1])
                            && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
                        {
                            inside = !inside;
                        }
                    }
                }
                inside
            }
            fn cross(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
                let side = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
                    (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]) > 0.0
                };
                let lo = |v: &[[f64; 2]], i: usize| v.iter().map(|p| p[i]).fold(f64::INFINITY, f64::min);
                let hi = |v: &[[f64; 2]], i: usize| v.iter().map(|p| p[i]).fold(f64::NEG_INFINITY, f64::max);
                let (min, max) = ([lo(a, 0), lo(a, 1)], [hi(a, 0), hi(a, 1)]);
                b.windows(2).any(|t| {
                    let (t0, t1) = (t[0], t[1]);
                    if t0[0].max(t1[0]) < min[0]
                        || t0[0].min(t1[0]) > max[0]
                        || t0[1].max(t1[1]) < min[1]
                        || t0[1].min(t1[1]) > max[1]
                    {
                        return false;
                    }
                    a.windows(2).any(|s| {
                        side(t0, t1, s[0]) != side(t0, t1, s[1])
                            && side(s[0], s[1], t0) != side(s[0], s[1], t1)
                    })
                })
            }
            let kept: Vec<Vec<[f64; 2]>> = boundary
                .split(|p| p[0].is_nan())
                .map(<[[f64; 2]]>::to_vec)
                .collect();
            let mut cut: Vec<Vec<[f64; 2]>> = Vec::new();
            for (ring, local_ring, path) in text_boxes {
                let own = std::slice::from_ref(&ring);
                let clear = ring.iter().all(|&p| filled(&kept, p))
                    && !kept.iter().chain(&cut).any(|other| cross(&ring, other))
                    && !kept.iter().chain(&cut).any(|other| other.iter().any(|&p| filled(own, p)))
                    && !cut.iter().any(|other| ring.iter().any(|&p| filled(std::slice::from_ref(other), p)));
                if !clear {
                    continue;
                }
                boundary.push([f64::NAN, f64::NAN]);
                local_boundary.push([f32::NAN, f32::NAN]);
                boundary.extend(ring.iter().copied());
                local_boundary.extend(local_ring.iter().map(|&[x, y]| [x as f32, y as f32]));
                boundary_exterior.push(false);
                boundary_sources.push(path.boundary_handles.clone());
                cut.push(ring);
            }
        }
        // The kernel triangulates each boundary on the CPU, so a hatch keeps
        // at most this many boundary vertices. Every loop must survive the
        // limit or even-odd island detection breaks: a dropped outline leaves
        // only its islands filled. Past the limit the loops are thinned below,
        // after spline refinement, not dropped.
        const MAX_HATCH_MODEL_VERTS: usize = 16_384;

        // When the HATCH carries its own resolved pattern-line geometry
        // (angle + world-unit offset, exactly as the DWG stores it), use THAT
        // instead of re-deriving spacing from the name-matched catalog entry
        // × pattern_scale. The catalog's base spacing (e.g. metric acadiso
        // ANSI31 = 3.175) rarely matches what the drawing was authored against
        // (imperial 0.125), so the catalog path rendered lines up to ~25×
        // (= inch→mm) too coarse — a dense fill collapsed to a few stray
        // lines. The stored offset is the authoritative world-unit spacing, so
        // the resulting families are already final: no pattern_scale / angle
        // is re-applied (see `prebaked` below and the HatchModel fields).
        let prebaked =
            !dxf.is_solid && !dxf.gradient_color.is_enabled() && !dxf.pattern.lines.is_empty();

        // The gradient's first stop is the fill's start colour (not the
        // entity colour); capture it so the HatchModel draws stop-0 → stop-1.
        let mut gradient_color1: Option<[f32; 4]> = None;
        let pattern = if dxf.gradient_color.is_enabled() {
            let stop = |i: usize| {
                dxf.gradient_color
                    .colors
                    .get(i)
                    .and_then(|e| e.color.rgb())
                    .map(|(r, g, b)| {
                        [
                            r as f32 / 255.0,
                            g as f32 / 255.0,
                            b as f32 / 255.0,
                            color[3],
                        ]
                    })
            };
            gradient_color1 = stop(0);
            let color1 = gradient_color1.unwrap_or(color);
            let color2 = if dxf.gradient_color.is_single_color {
                gradient_tint_color(color1, dxf.gradient_color.color_tint as f32)
            } else {
                stop(1).unwrap_or(color)
            };
            let angle_deg = dxf.gradient_color.angle.to_degrees() as f32;
            let (kind, invert) =
                model::hatch_model::GradientKind::from_name(&dxf.gradient_color.name);
            model::hatch_model::HatchPattern::Gradient {
                angle_deg,
                color2,
                kind,
                invert,
                shift: dxf.gradient_color.shift as f32,
                frame: None,
            }
        } else if dxf.is_solid {
            model::hatch_model::HatchPattern::Solid
        } else if prebaked {
            model::hatch_model::HatchPattern::Pattern(
                dxf.pattern
                    .lines
                    .iter()
                    .map(family_from_stored_line)
                    .collect(),
            )
        } else {
            let pat_name = &dxf.pattern.name;
            if let Some(entry) = crate::scene::model::hatch_patterns::find(pat_name) {
                // A hatch with no stored lines is drawn from the catalog at
                // its size in the current drawing, imperial or metric.
                crate::scene::model::hatch_patterns::drawing_pattern(entry)
            } else if matches!(
                dxf.pattern_type,
                document::entities::hatch::HatchPatternType::UserDefined
            ) {
                // User-defined hatch: parallel lines at `pattern_angle`, spaced
                // `pattern_scale` apart, plus a perpendicular set when
                // `is_double`. Its name ("_U") is not a catalog pattern.
                // Build BASE families (angle 0, and 90 for the cross set) with
                // unit perpendicular spacing; the HatchModel's angle_offset
                // (= pattern_angle) and scale (= pattern_scale) below rotate and
                // space them — exactly as a predefined .PAT pattern is applied —
                // so the angle/scale is applied once, not doubled. Replaces the
                // old fallback that forced every user-defined hatch to flat
                // horizontal lines at the wrong spacing (#278).
                let fam = |angle_deg: f32| model::hatch_model::PatFamily {
                    angle_deg,
                    x0: 0.0,
                    y0: 0.0,
                    dx: 0.0,
                    dy: 1.0,
                    dashes: vec![],
                };
                let mut fams = vec![fam(0.0)];
                if dxf.is_double {
                    fams.push(fam(90.0));
                }
                model::hatch_model::HatchPattern::Pattern(fams)
            } else {
                model::hatch_model::HatchPattern::Pattern(vec![model::hatch_model::PatFamily {
                    angle_deg: 0.0,
                    x0: 0.0,
                    y0: 0.0,
                    dx: 0.0,
                    dy: 5.0 * dxf.pattern_scale as f32,
                    dashes: vec![],
                }])
            }
        };

        let name = if dxf.gradient_color.is_enabled() {
            dxf.gradient_color.name.clone()
        } else if dxf.is_solid {
            "SOLID".into()
        } else {
            dxf.pattern.name.clone()
        };

        // Precision-preserving cast f64 → f32: pick an `world_origin`
        // anchor (boundary AABB centre in f64) and store every vertex
        // as a small f32 offset from it. NaN separators are preserved
        // so the in_polygon ray-cast still sees the path breaks.
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for &[x, y] in &boundary {
            if x.is_finite() && y.is_finite() {
                if x < min_x {
                    min_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if x > max_x {
                    max_x = x;
                }
                if y > max_y {
                    max_y = y;
                }
            }
        }
        let world_origin = if min_x.is_finite() && min_y.is_finite() {
            [(min_x + max_x) * 0.5, (min_y + max_y) * 0.5]
        } else {
            [0.0, 0.0]
        };

        let project = |point: [f64; 2]| {
            let [x, y] = to_xy(point[0], point[1]);
            [
                (x - world_origin[0]) as f32 as f64,
                (y - world_origin[1]) as f32 as f64,
            ]
        };
        for (path, ring, range) in spline_paths.into_iter().rev() {
            if range.end > boundary.len() {
                continue;
            }
            let curves = || {
                path.edges
                    .iter()
                    .filter_map(crate::entities::hatch::edge_curve)
                    .collect()
            };
            if let Some(refined) = ocs_geom::geom2d::refine_spline_boundary(&ring, curves, project) {
                if boundary.len() - range.len() + refined.len() > MAX_HATCH_MODEL_VERTS {
                    continue;
                }
                boundary.splice(range.clone(), refined.iter().map(|p| to_xy(p[0], p[1])));
                local_boundary.splice(
                    range,
                    refined.into_iter().map(|[x, y]| [x as f32, y as f32]),
                );
            }
        }

        if boundary.len() > MAX_HATCH_MODEL_VERTS {
            thin_hatch_boundary(&mut boundary, &mut local_boundary, MAX_HATCH_MODEL_VERTS);
        }

        let boundary_f32: Vec<[f32; 2]> = boundary
            .iter()
            .map(|&[x, y]| {
                if x.is_finite() && y.is_finite() {
                    [(x - world_origin[0]) as f32, (y - world_origin[1]) as f32]
                } else {
                    [f32::NAN, f32::NAN]
                }
            })
            .collect();

        let storage = crate::entities::curve::ocs_plane(dxf.normal, dxf.elevation);
        let mut model = HatchModel {
            entity: None,
            effective_layer: None,
            pattern_origin: Some([dxf.pattern_origin().x, dxf.pattern_origin().y]),
            render_instance: None,
            boundary: std::sync::Arc::new(boundary_f32),
            boundary_wcs: None,
            fill_plane: Some(model::hatch_model::FillPlane {
                origin: storage.origin,
                x_axis: storage.x_axis,
                y_axis: storage.y_axis,
            }),
            fill_plane_boundary: Some(std::sync::Arc::new(local_boundary)),
            boundary_exterior: Some(std::sync::Arc::new(boundary_exterior)),
            boundary_sources: Some(std::sync::Arc::new(boundary_sources)),
            boundary_paths: Some(std::sync::Arc::new(dxf.paths.clone())),
            style: dxf.style,
            pattern,
            name,
            // A gradient starts from its first stop; other fills use the
            // entity colour.
            color: gradient_color1.unwrap_or(color),
            aci: 0,
            line_weight_px: 1.0,
            angle_offset: if prebaked {
                0.0
            } else {
                dxf.pattern_angle as f32
            },
            scale: if prebaked {
                1.0
            } else {
                dxf.pattern_scale as f32
            },
            world_origin,
            draw_depth: 0.0,
        };
        // Anchor the prebaked families near the geometry, tracking the pattern
        // origin. The DWG base points sit at the pattern's *authored* origin,
        // which on a UTM drawing can be ~1e6 units from the hatch. Handing the
        // shader `base - world_origin` (~1e6) is wrong two ways: it consumes
        // `x0/y0` as f32 (so ~0.5 m quantization shreds the phase — boundaries
        // are unaffected, they ride the double-single relative-to-eye path), AND
        // it evaluates the pattern that far from its origin. Multi-family
        // aggregate patterns (AR-CONC, AR-SAND, GRAVEL, …) are effectively
        // quasi-periodic: their families only cohere into the intended
        // stones/grains near their shared origin and dissolve into scattered
        // dashes at large offsets.
        //
        // So fold the origin's offset from `world_origin` down to a small,
        // coherence-safe remainder on a grid of `spacing * 64` (many multiples
        // of the pattern spacing — well inside the coherence range yet far
        // larger than any realistic grip drag). Applying ONE common fold (from
        // the reference line) preserves each family's relative phase, which is
        // what forms the stones. Because the origin grip / Origin X/Y edit
        // shifts every base point by the same delta, the sub-grid remainder
        // tracks that delta 1:1, so the grip still moves the fill; a grid
        // crossing (a whole `spacing * 64` drag) is never hit in practice.
        // A fill that does not lie level is patterned in its own plane, from
        // its anchor there rather than from `world_origin` (#4896).
        let anchor = model.pattern_anchor();
        if prebaked {
            if let model::hatch_model::HatchPattern::Pattern(fams) = &mut model.pattern {
                if let Some(reference) = dxf.pattern.lines.first() {
                    let rb = reference.base_point;
                    let spacing = dxf
                        .pattern
                        .lines
                        .iter()
                        .map(|l| l.offset.length())
                        .fold(0.0_f64, f64::max)
                        .max(1e-6);
                    let cell = spacing * 64.0;
                    // The fold must be a shift the reference family maps onto
                    // itself, or its lines move: a grid of `cell` in X and Y
                    // is one only for level and plumb lines. At 45° a fold
                    // of (cell, 0) moved ANSI31 by a quarter of its spacing
                    // on a UTM drawing. So fold across the lines by 64 of the
                    // family's offsets, and along them by whole dash periods.
                    let dir = [reference.angle.cos(), reference.angle.sin()];
                    let normal = [-dir[1], dir[0]];
                    let offset = [reference.offset.x, reference.offset.y];
                    let across = offset[0] * normal[0] + offset[1] * normal[1];
                    let mut d = [rb.x - anchor[0], rb.y - anchor[1]];
                    if across.abs() > 1e-9 {
                        let lines = (d[0] * normal[0] + d[1] * normal[1]) / across;
                        let k = (lines / 64.0).round() * 64.0;
                        d = [d[0] - k * offset[0], d[1] - k * offset[1]];
                    }
                    let period: f64 = reference.dash_lengths.iter().map(|l| l.abs()).sum();
                    let along = if period > 1e-9 {
                        period * (cell / period).round().max(1.0)
                    } else {
                        cell
                    };
                    let m = ((d[0] * dir[0] + d[1] * dir[1]) / along).round();
                    let (ox, oy) = (d[0] - m * along * dir[0], d[1] - m * along * dir[1]);
                    for (fam, ln) in fams.iter_mut().zip(dxf.pattern.lines.iter()) {
                        fam.x0 = (ln.base_point.x - rb.x + ox) as f32;
                        fam.y0 = (ln.base_point.y - rb.y + oy) as f32;
                    }
                }
            }
        }
        Some(model)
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
                render_instance: shown.render_instance.clone(),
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

    /// Build a solid-fill HatchModel for a DXF Solid entity.
    /// SOLID corners use Z-order. Preserve it in the projected hatch as well so
    /// intentionally crossing geometry is not silently rewritten.
    pub(super) fn solid_hatch_model(solid: &DxfSolid, color: [f32; 4]) -> HatchModel {
        // Keep the corners in f64 until the AABB centre is known, then store
        // each as a small f32 offset from it — same precision-preserving anchor
        // `hatch_model_from_dxf` uses. Casting the absolute WCS corner straight
        // to f32 costs ~0.06 units of resolution at UTM magnitudes (~1e6), so
        // the quad snapped to a grid and the fill drifted off its outline.
        let wcs = crate::entities::solid::wcs_corners(solid);
        let order = [0, 1, 3, 2];
        let corners: [[f64; 2]; 4] = order.map(|index| [wcs[index][0], wcs[index][1]]);
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        for c in &corners {
            for i in 0..2 {
                if c[i] < min[i] {
                    min[i] = c[i];
                }
                if c[i] > max[i] {
                    max[i] = c[i];
                }
            }
        }
        let world_origin = if min[0].is_finite() && min[1].is_finite() {
            [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5]
        } else {
            [0.0, 0.0]
        };
        let boundary = corners
            .iter()
            .map(|c| {
                [
                    (c[0] - world_origin[0]) as f32,
                    (c[1] - world_origin[1]) as f32,
                ]
            })
            .collect();
        HatchModel {
            entity: None,
            effective_layer: None,
            pattern_origin: None,
            render_instance: None,
            boundary: std::sync::Arc::new(boundary),
            boundary_wcs: None,
            fill_plane: None,
            fill_plane_boundary: None,
            boundary_exterior: None,
            boundary_sources: None,
            boundary_paths: None,
            style: document::entities::HatchStyleType::Normal,
            pattern: model::hatch_model::HatchPattern::Solid,
            name: "SOLID".into(),
            color,
            aci: 0,
            line_weight_px: 1.0,
            angle_offset: 0.0,
            scale: 1.0,
            world_origin,
            draw_depth: 0.0,
        }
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
            // Otherwise reconstruct every ring from render offsets.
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
                    dxf.paths.push(path);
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
            dxf.pattern = pattern;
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

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum BlockObjectMode {
    Retain,
    #[default]
    Convert,
    Delete,
}

#[cfg(test)]
mod image_definition_graph_tests {
    use super::*;
    use document::entities::RasterImage;
    use document::objects::ObjectType;

    fn image(path: &str) -> EntityType {
        EntityType::RasterImage(Box::new(RasterImage::with_size(
            path,
            document::types::Vector3::ZERO,
            4.0,
            4.0,
            40.0,
            40.0,
        )))
    }

    fn raster(scene: &Scene, handle: Handle) -> &RasterImage {
        let Some(EntityType::RasterImage(image)) = scene.session.document.get_entity(handle) else {
            panic!("expected image {handle:?}");
        };
        image
    }

    fn assert_reactor(scene: &Scene, handle: Handle, definition: Handle) -> Handle {
        let image = raster(scene, handle);
        assert_eq!(image.definition_handle, Some(definition));
        let reactor_handle = image.definition_reactor_handle.expect("image reactor link");
        let Some(ObjectType::ImageDefinitionReactor(reactor)) =
            scene.session.document.objects.get(&reactor_handle)
        else {
            panic!("missing image reactor");
        };
        assert_eq!(reactor.handle, reactor_handle);
        assert_eq!(reactor.owner, handle);
        assert_eq!(reactor.image_handle, handle);
        let Some(ObjectType::ImageDefinition(def)) = scene.session.document.objects.get(&definition) else {
            panic!("missing image definition");
        };
        assert!(def.reactors.contains(&reactor_handle));
        reactor_handle
    }

    #[test]
    fn attach_same_file_shares_registered_definition_and_owns_reactors() {
        let mut scene = Scene::new();
        let first = scene.add_entity(image("shared.png"));
        let second = scene.add_entity(image("shared.png"));
        let definitions: Vec<_> = scene
            .session.document
            .objects
            .iter()
            .filter_map(|(h, o)| {
                if let ObjectType::ImageDefinition(def) = o {
                    Some((*h, def))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(definitions.len(), 1, "one definition per file");
        let (definition, def) = definitions[0];
        let root = scene.session.document.header.named_objects_dict_handle;
        let Some(ObjectType::Dictionary(root)) = scene.session.document.objects.get(&root) else {
            panic!("missing named object dictionary");
        };
        let dictionary = root.get("ACAD_IMAGE_DICT").expect("image dictionary entry");
        let Some(ObjectType::Dictionary(entries)) = scene.session.document.objects.get(&dictionary) else {
            panic!("missing image dictionary");
        };
        assert_eq!(
            entries.owner,
            scene.session.document.header.named_objects_dict_handle
        );
        assert_eq!(entries.get("shared"), Some(definition));
        assert_eq!(def.owner, dictionary);
        assert!(def.reactors.contains(&dictionary));
        assert_ne!(
            assert_reactor(&scene, first, definition),
            assert_reactor(&scene, second, definition)
        );
        assert_eq!(def.reactors.len(), 3);
    }

    #[test]
    fn copy_shares_definition_with_fresh_owned_reactor() {
        let mut scene = Scene::new();
        let source = scene.add_entity(image("shared.png"));
        scene.begin_undo_recording();
        let copies = scene.copy_entities(
            &[source],
            &crate::entities::transform::EntityTransform::Translate(glam::DVec3::new(
                20.0, 0.0, 0.0,
            )),
        );
        assert_eq!(copies.len(), 1);
        let copy = copies[0];
        assert_ne!(
            raster(&scene, copy).definition_reactor_handle,
            raster(&scene, source).definition_reactor_handle
        );
        let definition = raster(&scene, source)
            .definition_handle
            .expect("source definition");
        let source_reactor = assert_reactor(&scene, source, definition);
        let copy_reactor = assert_reactor(&scene, copy, definition);
        let recording = scene.session.take_undo_recording().expect("undo recording");
        assert!(!recording.is_poisoned());
        let (_, objects, _, _, _) = recording.into_recorded_images();
        assert!(objects
            .iter()
            .any(|(h, before)| *h == copy_reactor && before.is_none()));
        let before = objects
            .iter()
            .find(|(h, _)| *h == definition)
            .expect("shared definition before-image");
        let Some(ObjectType::ImageDefinition(def)) = &before.1 else {
            panic!("missing definition before-image");
        };
        assert!(def.reactors.contains(&source_reactor));
        assert!(!def.reactors.contains(&copy_reactor));
    }

    #[test]
    fn erase_image_copy_removes_only_its_owned_reactor() {
        let mut scene = Scene::new();
        let source = scene.add_entity(image("shared.png"));
        let copy = scene.copy_entities(
            &[source],
            &crate::entities::transform::EntityTransform::Translate(glam::DVec3::new(
                20.0, 0.0, 0.0,
            )),
        )[0];
        let definition = raster(&scene, source).definition_handle.unwrap();
        let source_reactor = assert_reactor(&scene, source, definition);
        let copy_reactor = assert_reactor(&scene, copy, definition);

        scene.erase_entities(&[copy]);

        assert!(scene.session.document.get_entity(copy).is_none());
        assert!(!scene.session.document.objects.contains_key(&copy_reactor));
        assert_eq!(assert_reactor(&scene, source, definition), source_reactor);
        let Some(ObjectType::ImageDefinition(def)) = scene.session.document.objects.get(&definition) else {
            panic!("missing image definition");
        };
        assert!(!def.reactors.contains(&copy_reactor));
        assert!(def.reactors.contains(&def.owner));

        // Removing the final image keeps the definition and dictionary entry.
        let dictionary = def.owner;
        let source_image = scene.session.document.get_entity_arc(source).unwrap();
        scene.erase_entities(&[source]);
        assert!(!scene.session.document.objects.contains_key(&source_reactor));
        let Some(ObjectType::ImageDefinition(def)) = scene.session.document.objects.get(&definition) else {
            panic!("missing retained image definition");
        };
        assert_eq!(def.reactors, vec![dictionary]);
        let Some(ObjectType::Dictionary(entries)) = scene.session.document.objects.get(&dictionary) else {
            panic!("missing retained image dictionary");
        };
        assert_eq!(entries.get("shared"), Some(definition));

        assert_eq!(
            scene.restore_erased_entities(vec![source_image]),
            vec![source]
        );
        let restored_reactor = assert_reactor(&scene, source, definition);
        assert_ne!(restored_reactor, source_reactor);
    }

    #[test]
    fn erase_image_copy_undo_restores_reactor_exactly_once() {
        let mut scene = Scene::new();
        let source = scene.add_entity(image("shared.png"));
        let copy = scene.copy_entities(
            &[source],
            &crate::entities::transform::EntityTransform::Translate(glam::DVec3::new(
                20.0, 0.0, 0.0,
            )),
        )[0];
        let definition = raster(&scene, source).definition_handle.unwrap();
        let source_reactor = assert_reactor(&scene, source, definition);
        let copy_reactor = assert_reactor(&scene, copy, definition);
        scene.begin_undo_recording();
        scene.erase_entities(&[copy]);
        let recording = scene.session.take_undo_recording().expect("erase undo recording");
        assert!(!recording.is_poisoned());
        let (entities, objects, _, _, _) = recording.into_recorded_images();
        assert_eq!(entities.len(), 1);
        assert_eq!(entities[0].0, copy);
        assert_eq!(
            objects.len(),
            2,
            "definition and owned reactor before-images"
        );
        assert!(objects.iter().any(|(h, before)| *h == copy_reactor
            && matches!(
                before, Some(ObjectType::ImageDefinitionReactor(r)) if r.owner == copy
            )));
        assert!(objects.iter().any(|(h, before)| *h == definition && matches!(
            before, Some(ObjectType::ImageDefinition(def)) if def.reactors.contains(&copy_reactor)
        )));
        let entities: Vec<_> = entities
            .into_iter()
            .map(|(h, before)| (h, before, scene.session.document.get_entity_arc(h)))
            .collect();
        let objects: Vec<_> = objects
            .into_iter()
            .map(|(h, before)| (h, before, scene.session.document.objects.get(&h).cloned()))
            .collect();

        for undo in [true, false, true] {
            // Match history replay: object images first, then entity images.
            for (h, before, after) in &objects {
                if let Some(object) = if undo { before } else { after } {
                    scene.session.document.objects.insert(*h, object.clone());
                } else {
                    scene.session.document.objects.remove(h);
                }
            }
            scene.apply_entity_delta(&entities, undo);
            assert_eq!(assert_reactor(&scene, source, definition), source_reactor);
            if undo {
                assert_eq!(assert_reactor(&scene, copy, definition), copy_reactor);
                let mut restored = scene.session.document.get_entity(copy).unwrap().clone();
                let object_count = scene.session.document.objects.len();
                scene.session.ensure_image_definition(&mut restored);
                scene.session.ensure_image_definition(&mut restored);
                assert_eq!(scene.session.document.objects.len(), object_count);
                let EntityType::RasterImage(restored) = restored else {
                    panic!("expected restored image");
                };
                assert_eq!(restored.definition_reactor_handle, Some(copy_reactor));
            } else {
                assert!(scene.session.document.get_entity(copy).is_none());
                assert!(!scene.session.document.objects.contains_key(&copy_reactor));
            }
            let Some(ObjectType::ImageDefinition(def)) = scene.session.document.objects.get(&definition)
            else {
                panic!("missing image definition");
            };
            assert_eq!(
                def.reactors.iter().filter(|h| **h == copy_reactor).count(),
                usize::from(undo)
            );
        }
    }
}

#[cfg(test)]
mod attribute_instantiation_tests {
    use super::*;
    use document::entities::{AttributeDefinition, AttributeEntity, Insert};

    fn definition(tag: &str, value: &str, at: document::types::Vector3) -> AttributeDefinition {
        let mut definition =
            AttributeDefinition::new(tag.to_string(), format!("{tag}:"), value.to_string());
        definition.insertion_point = at;
        definition.height = 1.0;
        definition
    }

    fn insert(scene: &Scene, handle: Handle) -> Insert {
        let Some(EntityType::Insert(insert)) = scene.session.document.get_entity(handle) else {
            panic!("expected the inserted reference {handle:?}");
        };
        insert.as_ref().clone()
    }

    /// A reference placed without attributes of its own still has to show the
    /// ones its definition declares: an array copy and a scripted add both
    /// commit the bare reference, and the attributes belong to it.
    #[test]
    fn a_reference_placed_without_attributes_takes_them_from_its_definition() {
        let mut scene = Scene::new();
        scene.define_block_raw(
            "ATTRIB_PLAIN",
            document::types::Vector3::ZERO,
            vec![EntityType::AttributeDefinition(Box::new(definition(
                "WIDTH",
                "100",
                document::types::Vector3::new(2.0, 3.0, 0.0),
            )))],
        );

        let handle = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "ATTRIB_PLAIN".to_string(),
            document::types::Vector3::new(10.0, 0.0, 0.0),
        ))));
        let insert = insert(&scene, handle);
        assert_eq!(
            insert.attributes.len(),
            1,
            "the reference carries the attribute its definition declares"
        );
        let attribute = &insert.attributes[0];
        assert_eq!(attribute.tag, "WIDTH");
        assert_eq!(attribute.value, "100");
        assert_eq!(
            attribute.insertion_point,
            document::types::Vector3::new(12.0, 3.0, 0.0),
            "the definition's place travels with the reference"
        );
        assert!(!attribute.common.handle.is_null());
        assert_eq!(attribute.common.owner_handle, handle);
        assert!(
            insert.seqend_handle.is_some(),
            "the attributes need a terminator"
        );
        assert_eq!(
            scene
                .session.document
                .block_records
                .get("ATTRIB_PLAIN")
                .map(|record| record.flags.has_attributes),
            Some(true),
            "the definition is marked attributed"
        );
    }

    /// A constant attribute belongs to the definition it is painted from, but
    /// it is still part of the reference: a preset or constant value has to
    /// exist on the instance so that saving the drawing writes it back.
    #[test]
    fn the_fill_carries_every_declared_attribute_in_definition_order() {
        let mut scene = Scene::new();
        let mut constant = definition(
            "CONST",
            "fixed",
            document::types::Vector3::new(0.0, 5.0, 0.0),
        );
        constant.flags.constant = true;
        scene.define_block_raw(
            "ATTRIB_MIXED",
            document::types::Vector3::ZERO,
            vec![
                EntityType::AttributeDefinition(Box::new(definition(
                    "WIDTH",
                    "100",
                    document::types::Vector3::new(2.0, 3.0, 0.0),
                ))),
                EntityType::AttributeDefinition(Box::new(constant)),
            ],
        );

        let handle = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "ATTRIB_MIXED".to_string(),
            document::types::Vector3::new(10.0, 0.0, 0.0),
        ))));
        let tags: Vec<String> = insert(&scene, handle)
            .attributes
            .iter()
            .map(|attribute| attribute.tag.clone())
            .collect();
        assert_eq!(tags, vec!["WIDTH".to_string(), "CONST".to_string()]);
        let handles: Vec<Handle> = insert(&scene, handle)
            .attributes
            .iter()
            .map(|attribute| attribute.common.handle)
            .collect();
        assert!(
            handles.iter().all(|h| !h.is_null()),
            "each carried attribute is its own object"
        );
        assert_ne!(handles[0], handles[1], "each attribute is its own");
        assert_ne!(handles[0], handle, "not the reference's own handle");
    }

    /// The fill is a fallback for a bare reference. A route that asked the
    /// operator for values commits a filled list, and that list is the
    /// answer — replacing it would lose what was typed.
    #[test]
    fn a_reference_that_arrives_with_attributes_keeps_them() {
        let mut scene = Scene::new();
        scene.define_block_raw(
            "ATTRIB_ASKED",
            document::types::Vector3::ZERO,
            vec![EntityType::AttributeDefinition(Box::new(definition(
                "WIDTH",
                "100",
                document::types::Vector3::new(2.0, 3.0, 0.0),
            )))],
        );
        let mut answer = AttributeEntity::from_definition(
            &definition("WIDTH", "100", document::types::Vector3::new(2.0, 3.0, 0.0)),
            Some("250".to_string()),
        );
        answer.common.handle = Handle::new(0x1234);
        answer.insertion_point = document::types::Vector3::new(12.0, 3.0, 0.0);
        let mut bare = Insert::new(
            "ATTRIB_ASKED".to_string(),
            document::types::Vector3::new(10.0, 0.0, 0.0),
        );
        bare.attributes = vec![answer];

        let handle = scene.add_entity(EntityType::Insert(Box::new(bare)));
        let insert = insert(&scene, handle);
        assert_eq!(insert.attributes.len(), 1, "nothing was invented");
        assert_eq!(insert.attributes[0].value, "250");
        assert_eq!(
            insert.attributes[0].common.handle,
            Handle::new(0x1234),
            "the placed attribute keeps its identity"
        );
    }

    /// A definition with nothing to declare must not gain an attribute list or
    /// a terminator, so the fill cannot invent records for every insert.
    #[test]
    fn a_reference_of_a_plain_definition_stays_without_attributes() {
        let mut scene = Scene::new();
        scene.define_block_raw(
            "PLAIN_ONLY",
            document::types::Vector3::ZERO,
            vec![EntityType::Line(document::entities::Line::from_points(
                document::types::Vector3::ZERO,
                document::types::Vector3::new(4.0, 0.0, 0.0),
            ))],
        );
        let handle = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "PLAIN_ONLY".to_string(),
            document::types::Vector3::new(20.0, 0.0, 0.0),
        ))));
        let insert = insert(&scene, handle);
        assert!(insert.attributes.is_empty());
        assert!(insert.seqend_handle.is_none());
    }

    /// A definition is attributed because of what its body holds, not because
    /// a reference of it was placed. Writing the body out — from the editor,
    /// from a paste, or from a file — has to say so on the record, and a body
    /// that no longer holds a definition has to unsay it.
    #[test]
    fn a_written_definition_is_attributed_because_of_its_body() {
        let mut scene = Scene::new();
        scene.define_block_raw(
            "WRITTEN",
            document::types::Vector3::ZERO,
            vec![EntityType::AttributeDefinition(Box::new(definition(
                "TAG",
                "value",
                document::types::Vector3::ZERO,
            )))],
        );
        assert_eq!(
            scene
                .session.document
                .block_records
                .get("WRITTEN")
                .map(|record| record.flags.has_attributes),
            Some(true),
            "a body that declares an attribute marks the record"
        );
        scene
            .redefine_block_raw(
                "WRITTEN",
                document::types::Vector3::ZERO,
                vec![EntityType::Line(document::entities::Line::from_points(
                    document::types::Vector3::ZERO,
                    document::types::Vector3::new(4.0, 0.0, 0.0),
                ))],
            )
            .unwrap();
        assert_eq!(
            scene
                .session.document
                .block_records
                .get("WRITTEN")
                .map(|record| record.flags.has_attributes),
            Some(false),
            "a body without one leaves the record unmarked"
        );
    }
}

#[cfg(test)]
mod attribute_identity_tests {
    use super::*;
    use document::entities::{AttributeDefinition, AttributeEntity, Insert, MText};

    fn attributed_scene() -> (Scene, Handle) {
        let mut scene = Scene::new();
        let mut definition =
            AttributeDefinition::new("WIDTH".to_string(), "Width:".to_string(), "100".to_string());
        definition.insertion_point = document::types::Vector3::new(2.0, 3.0, 0.0);
        definition.height = 1.0;
        scene.define_block_raw(
            "ATTRIB_ID",
            document::types::Vector3::ZERO,
            vec![EntityType::AttributeDefinition(Box::new(definition))],
        );
        let source = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "ATTRIB_ID".to_string(),
            document::types::Vector3::ZERO,
        ))));
        (scene, source)
    }

    fn copied(scene: &mut Scene, source: Handle) -> Handle {
        scene.begin_undo_recording();
        let copies = scene.copy_entities(
            &[source],
            &crate::entities::transform::EntityTransform::Translate(glam::DVec3::new(
                20.0, 0.0, 0.0,
            )),
        );
        assert_eq!(copies.len(), 1);
        copies[0]
    }

    fn attributes(scene: &Scene, handle: Handle) -> Vec<AttributeEntity> {
        let Some(EntityType::Insert(insert)) = scene.session.document.get_entity(handle) else {
            panic!("expected the reference {handle:?}");
        };
        insert.attributes.clone()
    }

    /// The reference is the owner of its attribute children, so a copy that
    /// still names its source as owner writes two children under one owner.
    #[test]
    fn a_copied_reference_owns_its_attribute_children() {
        let (mut scene, source) = attributed_scene();
        let copy = copied(&mut scene, source);
        let children = attributes(&scene, copy);
        assert_eq!(children.len(), 1);
        assert_ne!(
            children[0].common.handle,
            attributes(&scene, source)[0].common.handle
        );
        assert_eq!(
            children[0].common.owner_handle, copy,
            "the copy owns the attribute it was cloned with"
        );
    }

    /// A multiline attribute carries its text object inside the reference. The
    /// clone deep-copies it, so the text has to come out with a handle of its
    /// own and the attribute as its owner — two objects cannot share one handle.
    #[test]
    fn a_copied_reference_rehandles_its_embedded_text() {
        let (mut scene, source) = attributed_scene();
        let mut text = MText::new();
        text.value = "100".to_string();
        text.common.handle = scene.session.document.allocate_handle();
        let Some(EntityType::Insert(insert)) = scene.session.document.get_entity_mut(source) else {
            panic!("expected the source reference");
        };
        insert.attributes[0].embedded_mtext = Some(Box::new(text));
        let copy = copied(&mut scene, source);
        let source_text = attributes(&scene, source)[0]
            .embedded_mtext
            .as_ref()
            .expect("source text")
            .common
            .handle;
        let child = &attributes(&scene, copy)[0];
        let copy_text = child
            .embedded_mtext
            .as_ref()
            .expect("the copy keeps its text");
        assert_ne!(
            copy_text.common.handle, source_text,
            "the copy's text is a separate object"
        );
        assert_eq!(
            copy_text.common.owner_handle, child.common.handle,
            "and its attribute owns it"
        );
    }
}

// A single-loop boundary has nesting depth zero by definition; `Outer` and
// `Ignore` styles keep it, and `Normal` keeps it. The shortcut in
// `hatch_model_from_dxf` relies on exactly that, so pin it here.
#[cfg(test)]
mod hatch_single_loop_depth_tests {
    use super::*;
    use document::entities::{BoundaryEdge, BoundaryPath, HatchStyleType, PolylineEdge};
    use document::types::Vector2;

    fn single_loop_hatch(style: HatchStyleType, flags: bool) -> Box<document::entities::Hatch> {
        let mut hatch = Box::new(document::entities::Hatch::new());
        hatch.style = style;
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            vec![
                Vector2::new(0.0, 0.0),
                Vector2::new(10.0, 0.0),
                Vector2::new(10.0, 10.0),
                Vector2::new(0.0, 10.0),
            ],
            true,
        )));
        if flags {
            path.flags.set_external(true);
        }
        hatch.paths.push(path);
        hatch
    }

    #[test]
    fn an_unflagged_single_loop_is_kept_in_every_style() {
        // No flag decides: the depth is the only remaining caller here, and it
        // is zero. The model must build for all three styles.
        for style in [
            HatchStyleType::Normal,
            HatchStyleType::Outer,
            HatchStyleType::Ignore,
        ] {
            let hatch = single_loop_hatch(style, false);
            let model = Scene::hatch_model_from_dxf(&hatch, [1.0, 1.0, 1.0, 1.0])
                .unwrap_or_else(|| panic!("{style:?}: single boundary loop must render"));
            let exterior = model
                .boundary_exterior
                .as_ref()
                .expect("loop exterior flags stored");
            assert_eq!(
                exterior.as_ref(),
                &[true],
                "{style:?}: sole loop is exterior"
            );
            let (_, fill_mesh) = model.fill_mesh();
            assert!(!fill_mesh.is_empty(), "{style:?}: fill mesh is built");
        }
    }

    /// An Outer hatch whose island is stored without flags, as the band of
    /// a bent bar is (#3503): the island still cuts its hole.
    #[test]
    fn an_unflagged_first_island_cuts_its_hole_in_an_outer_hatch() {
        let mut hatch = single_loop_hatch(HatchStyleType::Outer, true);
        let mut island = BoundaryPath::new();
        island.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            vec![
                Vector2::new(2.0, 2.0),
                Vector2::new(8.0, 2.0),
                Vector2::new(8.0, 8.0),
                Vector2::new(2.0, 8.0),
            ],
            true,
        )));
        hatch.paths.push(island);
        let model = Scene::hatch_model_from_dxf(&hatch, [1.0, 1.0, 1.0, 1.0])
            .expect("the hatch renders");
        let exterior = model
            .boundary_exterior
            .as_ref()
            .expect("loop exterior flags stored");
        assert_eq!(exterior.as_ref(), &[true, false], "the island is kept as a hole");
    }

    #[test]
    fn a_flagged_single_loop_is_kept_in_every_style() {
        for style in [
            HatchStyleType::Normal,
            HatchStyleType::Outer,
            HatchStyleType::Ignore,
        ] {
            let hatch = single_loop_hatch(style, true);
            let model = Scene::hatch_model_from_dxf(&hatch, [1.0, 1.0, 1.0, 1.0])
                .unwrap_or_else(|| panic!("{style:?}: flagged sole loop must render"));
            let (_, fill_mesh) = model.fill_mesh();
            assert!(!fill_mesh.is_empty(), "{style:?}: fill mesh is built");
        }
    }
}

/// `size` × `size` bottom-up BGRA pixels of `wires` seen from above: white
/// strokes on the dark preview background, fitted with a one-pixel margin.
/// `None` when nothing in `wires` is drawable.
pub fn wire_thumbnail_bgra(wires: &[WireModel], size: usize) -> Option<Vec<[u8; 4]>> {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for wire in wires {
        for p in &wire.points {
            if p[0].is_finite() && p[1].is_finite() {
                lo = [lo[0].min(p[0] as f64), lo[1].min(p[1] as f64)];
                hi = [hi[0].max(p[0] as f64), hi[1].max(p[1] as f64)];
            }
        }
    }
    if !lo[0].is_finite() {
        return None;
    }
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-9);
    let scale = (size as f64 - 3.0) / span;
    let offset = [
        (size as f64 - (hi[0] - lo[0]) * scale) / 2.0,
        (size as f64 - (hi[1] - lo[1]) * scale) / 2.0,
    ];
    let to_px = |p: &[f32; 3]| {
        (
            ((p[0] as f64 - lo[0]) * scale + offset[0]).floor() as i64,
            ((p[1] as f64 - lo[1]) * scale + offset[1]).floor() as i64,
        )
    };
    // Bottom-up rows of BGRA pixels.
    let mut pixels = vec![[0x30u8, 0x28, 0x21, 0xFF]; size * size];
    let mut plot = |x: i64, y: i64| {
        if (0..size as i64).contains(&x) && (0..size as i64).contains(&y) {
            pixels[y as usize * size + x as usize] = [0xFF; 4];
        }
    };
    for wire in wires {
        let mut prev: Option<(i64, i64)> = None;
        for p in &wire.points {
            if !(p[0].is_finite() && p[1].is_finite()) {
                prev = None;
                continue;
            }
            let (x1, y1) = to_px(p);
            let (mut x0, mut y0) = prev.unwrap_or((x1, y1));
            let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
            let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
            let mut err = dx + dy;
            loop {
                plot(x0, y0);
                if x0 == x1 && y0 == y1 {
                    break;
                }
                let e2 = 2 * err;
                if e2 >= dy {
                    err += dy;
                    x0 += sx;
                }
                if e2 <= dx {
                    err += dx;
                    y0 += sy;
                }
            }
            prev = Some((x1, y1));
        }
    }
    Some(pixels)
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    /// The image rasters drawn on this thread, for the tests that count them.
    pub(super) static IMAGE_SEEDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Thins a hatch boundary longer than `cap` vertices until it fits, keeping
/// every loop. Loops are separated by a NaN vertex; `local` runs parallel to
/// `boundary` and keeps the same vertices. Each loop is simplified with a
/// tolerance that starts at a millionth of the boundary's extent and doubles
/// until the whole boundary fits. Only when even the smallest loops cannot fit
/// are trailing loops dropped, whole.
fn thin_hatch_boundary(boundary: &mut Vec<[f64; 2]>, local: &mut Vec<[f32; 2]>, cap: usize) {
    let is_break = |p: &[f64; 2]| !(p[0].is_finite() && p[1].is_finite());
    let parallel = local.len() == boundary.len();
    let mut loops = Vec::new();
    let mut start = 0;
    for (index, point) in boundary.iter().enumerate() {
        if is_break(point) {
            loops.push(start..index);
            start = index + 1;
        }
    }
    loops.push(start..boundary.len());
    let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for point in boundary.iter().filter(|p| !is_break(p)) {
        for axis in 0..2 {
            min[axis] = min[axis].min(point[axis]);
            max[axis] = max[axis].max(point[axis]);
        }
    }
    let extent = (max[0] - min[0]).hypot(max[1] - min[1]);
    if parallel && extent.is_finite() && extent > 0.0 {
        let mut tolerance = extent * 1e-6;
        for _ in 0..48 {
            let mut keep: Vec<bool> = boundary.iter().map(is_break).collect();
            let mut total = loops.len() - 1;
            for range in &loops {
                total += keep_loop_vertices(boundary, range.clone(), tolerance, &mut keep);
            }
            if total <= cap {
                let kept = |index: &usize| keep[*index];
                *boundary = (0..boundary.len()).filter(kept).map(|i| boundary[i]).collect();
                *local = (0..local.len()).filter(kept).map(|i| local[i]).collect();
                return;
            }
            tolerance *= 2.0;
        }
    }
    let cut = boundary[..cap]
        .iter()
        .rposition(is_break)
        .unwrap_or(boundary.len());
    boundary.truncate(cut);
    if parallel {
        local.truncate(cut);
    }
}

/// Marks in `keep` the vertices of the loop `range` that a Douglas-Peucker
/// pass with `tolerance` retains, and returns how many that is. The loop is
/// split at the vertex farthest from its first, so a closed loop keeps at
/// least three vertices; loops of four or fewer are kept whole.
fn keep_loop_vertices(
    points: &[[f64; 2]],
    range: std::ops::Range<usize>,
    tolerance: f64,
    keep: &mut [bool],
) -> usize {
    if range.len() <= 4 {
        keep[range.clone()].iter_mut().for_each(|k| *k = true);
        return range.len();
    }
    let distance = |p: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx * dx + dy * dy;
        let t = if length > 0.0 {
            (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
    };
    let (first, last) = (range.start, range.end - 1);
    let far = (first + 1..last)
        .max_by(|&i, &j| {
            let di = distance(points[i], points[first], points[first]);
            let dj = distance(points[j], points[first], points[first]);
            di.total_cmp(&dj)
        })
        .unwrap_or(last);
    keep[first] = true;
    keep[far] = true;
    keep[last] = true;
    let mut count = if far == last { 2 } else { 3 };
    let mut stack = vec![(first, far), (far, last)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (index, worst) = (a + 1..b)
            .map(|i| (i, distance(points[i], points[a], points[b])))
            .max_by(|x, y| x.1.total_cmp(&y.1))
            .unwrap();
        if worst > tolerance {
            keep[index] = true;
            count += 1;
            stack.push((a, index));
            stack.push((index, b));
        }
    }
    count
}
