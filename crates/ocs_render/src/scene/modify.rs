// Auto-split from scene/mod.rs. Pure text-move; behaviour unchanged.
use super::*;
pub use ocs_session::copy_fixups::{remap_copied_reactors, remap_copied_viewport_clips};
use ocs_session::copy_entities::{
    capture_text_orient, dimension_part_orient, mirror_true_text_flags, restore_text_orient,
    TextOrient, transform_dimension_part,
};

pub fn inverse_affine(
    transform: &document::types::Transform,
) -> Option<document::types::Transform> {
    use document::types::{Matrix3, Matrix4, Transform, Vector3};
    let matrix = &transform.matrix.m;
    // With axes as long as one, so that a block drawn very small can be undone too.
    let size = [0, 1, 2].map(|j| (0..3).map(|i| matrix[i][j].powi(2)).sum::<f64>().sqrt());
    if !size.iter().all(|size| *size > 0.0) {
        return None;
    }
    let row = |i: usize| [0, 1, 2].map(|j| matrix[i][j] / size[j]);
    let mut inverse = Matrix3::from_rows(row(0), row(1), row(2)).inverse()?;
    for (row, size) in inverse.m.iter_mut().zip(size) {
        row.iter_mut().for_each(|v| *v /= size);
    }
    let translation = Vector3::new(matrix[0][3], matrix[1][3], matrix[2][3]);
    let inverse_translation = inverse * (translation * -1.0);
    Some(Transform::from_matrix(Matrix4 {
        m: [
            [
                inverse.m[0][0],
                inverse.m[0][1],
                inverse.m[0][2],
                inverse_translation.x,
            ],
            [
                inverse.m[1][0],
                inverse.m[1][1],
                inverse.m[1][2],
                inverse_translation.y,
            ],
            [
                inverse.m[2][0],
                inverse.m[2][1],
                inverse.m[2][2],
                inverse_translation.z,
            ],
            [0.0, 0.0, 0.0, 1.0],
        ],
    }))
}

impl Scene {
    /// Link a leader and its annotation, including the annotation's persistent reactor.
    pub fn link_leader_annotation(&mut self, leader: Handle, annotation: Handle) -> bool {
        let old_annotation = match self.session.document.get_entity(leader) {
            Some(EntityType::Leader(value)) => value.annotation_handle,
            _ => return false,
        };
        if annotation == leader || self.session.document.get_entity(annotation).is_none() {
            return false;
        }
        let mut touched = vec![leader, annotation];
        if old_annotation != annotation && self.session.document.get_entity(old_annotation).is_some() {
            touched.push(old_annotation);
        }
        if self.session.is_recording_undo() {
            for &handle in &touched {
                let before = self.session.document.get_entity_arc(handle);
                self.record_undo_before(handle, before);
            }
        }
        if old_annotation != annotation {
            if let Some(entity) = self.session.document.get_entity_mut(old_annotation) {
                entity
                    .common_mut()
                    .reactors
                    .retain(|&handle| handle != leader);
            }
        }
        if let Some(EntityType::Leader(value)) = self.session.document.get_entity_mut(leader) {
            value.annotation_handle = annotation;
        }
        let reactors = &mut self
            .session.document
            .get_entity_mut(annotation)
            .unwrap()
            .common_mut()
            .reactors;
        if !reactors.contains(&leader) {
            reactors.push(leader);
        }
        // The context may have been created before the annotation handle was known.
        self.sync_displayed_annotation_context(leader);
        let changes: Vec<_> = touched
            .into_iter()
            .map(|h| (h, ChangeKind::Modified))
            .collect();
        self.bump_entities(&changes);
        true
    }

    /// Copy `handle`'s own geometry into the representation it is drawn at:
    /// the sheet's scale for an object on the sheet, else the displayed one.
    pub fn sync_displayed_annotation_context(&mut self, handle: Handle) -> bool {
        let scale = self.drawn_annotation_scale_handle(handle);
        crate::scene::annotative::sync_annotation_context_from_entity(
            &mut self.session.document,
            handle,
            scale,
        )
    }

    /// [`Self::sync_displayed_annotation_context`] for a dimension edited
    /// from `before`: only what the edit changed goes to the displayed scale.
    pub fn sync_displayed_dimension_edit(
        &mut self,
        handle: Handle,
        before: &document::entities::Dimension,
    ) -> bool {
        let scale = self.drawn_annotation_scale_handle(handle);
        crate::scene::annotative::sync_dimension_edit(&mut self.session.document, handle, scale, before)
    }

    /// Invalidate a dimension's baked block inside an edit.
    ///
    /// Only the reference goes: the old picture stays a block of its own,
    /// which an undo (recorded here, or a grip edit's own snapshot) points
    /// back to, and the next save drops it once nothing names it.
    pub fn invalidate_dim_block_recorded(&mut self, handle: Handle) {
        let Some(before) = self.session.document.get_entity_arc(handle) else {
            return;
        };
        if !matches!(&*before, EntityType::Dimension(d) if !d.base().block_name.is_empty()) {
            return;
        }
        if self.session.is_recording_undo() {
            self.record_undo_before(handle, Some(before));
        }
        if let Some(EntityType::Dimension(d)) = self.session.document.get_entity_mut(handle) {
            d.base_mut().block_name.clear();
        }
    }

    // ── Modify (transform / copy) ─────────────────────────────────────────

    /// Moves `handles` by the records of their classes. Returns the entities
    /// that changed.
    fn move_records(&mut self, handles: &[Handle], t: &EntityTransform) -> Vec<Handle> {
        crate::entities::arch::transform(&mut self.session.document, handles, t)
            .map_or_else(Vec::new, |written| self.keep_written(written))
    }

    /// Keeps what an edit of architectural records changed for an undo, and
    /// returns the entities that changed.
    pub(super) fn keep_written(&mut self, written: crate::entities::arch::Written) -> Vec<Handle> {
        let changed = written.changed().collect();
        if self.session.is_recording_undo() {
            for (handle, object) in written.objects {
                self.session.record_undo_object_before(handle, object);
            }
            for (handle, entity) in written.entities {
                self.record_undo_before(handle, entity);
            }
        }
        changed
    }

    /// Keeps the edit just made for the plugins (`ocs_session::native_edits`).
    fn note_native_edit(&mut self, t: &EntityTransform, handles: Vec<(Handle, Option<Handle>)>) {
        if handles.is_empty() {
            return;
        }
        self.session.native_edits.push(ocs_session::native_edits::NativeEdit {
            epoch: self.epochs.document_epoch(),
            operation: match t {
                EntityTransform::Translate(_) => "move",
                EntityTransform::Rotate { .. } => "rotate",
                EntityTransform::Scale { .. } => "scale",
                EntityTransform::Mirror { .. } => "mirror",
                EntityTransform::Affine(_) => "transform",
            },
            matrix: crate::entities::transform::codec_transform(t).matrix.m,
            handles,
        });
    }

    pub fn transform_entities(&mut self, handles: &[Handle], t: &EntityTransform) {
        // Never transform objects on a locked layer (defense-in-depth: the pick
        // path already excludes them, but programmatic callers may not).
        self.transform_entities_on(handles, t, false);
    }

    /// Turns objects a paste has just added, also those that came onto a
    /// locked layer: they are not finished yet.
    pub fn turn_pasted(&mut self, handles: &[Handle], t: &EntityTransform) {
        self.transform_entities_on(handles, t, true);
    }

    fn transform_entities_on(&mut self, handles: &[Handle], t: &EntityTransform, locked_too: bool) {
        let can_move =
            |h: &Handle| (locked_too || !self.is_layer_locked(*h)) && !self.session.stays_put(*h, t);
        let mut handles: Vec<Handle> =
            self.without_sheet_viewports(handles).into_iter().filter(can_move).collect();
        // An object takes its tags along.
        let tags = crate::entities::arch::tags_held_by(&self.session.document, &handles);
        handles.extend(tags.into_iter().filter(can_move));
        let moved = handles.iter().map(|&handle| (handle, None)).collect();
        // What is left of these follows by its record, and may take along or
        // change others.
        let (by_record, handles): (Vec<Handle>, Vec<Handle>) =
            handles.into_iter().partition(|&h| self.session.is_fixed_in_place(h));
        let moved_records = self.move_records(&by_record, t);
        let handles = &handles[..];
        let selection: rustc_hash::FxHashSet<Handle> = handles.iter().copied().collect();
        // The only consumer of these pre-edit images is the parametric solve:
        // they feed its retained sizes and its collapse refusal, and the solve
        // runs only when a constraint scope exists. Without one, skip the
        // clones entirely.
        let has_constraints = self
            .session.parametric_constraints
            .iter()
            .any(|set| !set.constraints.is_empty());
        let retained_originals: Vec<(Handle, EntityType)> = if has_constraints {
            handles
                .iter()
                .filter_map(|handle| {
                    self.session.document
                        .get_entity(*handle)
                        .cloned()
                        .map(|entity| (*handle, entity))
                })
                .collect()
        } else {
            Vec::new()
        };
        let transformed_refs: Vec<_> = if has_constraints {
            handles
                .iter()
                .copied()
                .map(parametric_constraints::ParametricRef::whole)
                .collect()
        } else {
            Vec::new()
        };
        let mut driven_refs = Vec::new();
        if has_constraints && !matches!(t, EntityTransform::Translate(_)) {
            let mut seen_driven = rustc_hash::FxHashSet::default();
            for set in &self.session.parametric_constraints {
                for constraint in &set.constraints {
                    if !constraint.enabled
                        || !matches!(
                            constraint.kind,
                            parametric_constraints::ConstraintKind::Parallel
                                | parametric_constraints::ConstraintKind::Perpendicular
                                | parametric_constraints::ConstraintKind::Colinear
                        )
                    {
                        continue;
                    }
                    let selected_refs = constraint
                        .refs
                        .iter()
                        .filter(|reference| selection.contains(&reference.entity))
                        .count();
                    if selected_refs == 0 || selected_refs == constraint.refs.len() {
                        continue;
                    }
                    for reference in constraint
                        .refs
                        .iter()
                        .copied()
                        .filter(|reference| !selection.contains(&reference.entity))
                    {
                        let anchor = if let Some(index) = reference.segment_index() {
                            parametric_constraints::ParametricRef::point(
                                reference.entity,
                                index as i32,
                            )
                        } else if reference.directional_axis().is_some()
                            && matches!(
                                self.session.document.get_entity(reference.entity),
                                Some(EntityType::Ellipse(_))
                            )
                        {
                            parametric_constraints::ParametricRef::center(reference.entity)
                        } else {
                            parametric_constraints::ParametricRef::point(reference.entity, 0)
                        };
                        let follows_selected_point = set.constraints.iter().any(|link| {
                            link.enabled
                                && link.kind == parametric_constraints::ConstraintKind::Coincident
                                && link.refs.contains(&anchor)
                                && link
                                    .refs
                                    .iter()
                                    .any(|item| selection.contains(&item.entity))
                        });
                        if !follows_selected_point && seen_driven.insert(anchor) {
                            driven_refs.push(anchor);
                        }
                    }
                }
            }
        }
        // Preserve readable text orientation when MIRRTEXT is disabled.
        let preserve_text_orientation =
            matches!(t, EntityTransform::Mirror { .. }) && !self.session.document.header.mirror_text;
        // Toggle group-71 flags when glyph mirroring is enabled.
        let mirror_true =
            matches!(t, EntityTransform::Mirror { .. }) && self.session.document.header.mirror_text;
        // The labels whose text goes by its landing, and has to go on after a
        // mirror whatever MIRRTEXT says.
        let labels: Vec<Handle> = match t {
            EntityTransform::Mirror { .. } => handles
                .iter()
                .copied()
                .filter(|&h| match self.session.document.get_entity(h) {
                    Some(EntityType::MultiLeader(label)) => {
                        crate::entities::multileader_text::stands_by_its_landing(
                            label,
                            &self.session.document,
                        )
                    }
                    _ => false,
                })
                .collect(),
            _ => Vec::new(),
        };
        let mut text_orient_backup: Vec<(Handle, TextOrient)> = Vec::new();
        if preserve_text_orientation {
            for &h in handles {
                if let Some(entity) = self.session.document.get_entity(h) {
                    if let Some(o) = capture_text_orient(entity, &self.session.document) {
                        text_orient_backup.push((h, o));
                    }
                }
            }
        }
        // A dimension's final geometry is baked into a per-instance `*D`
        // block, and the render draws those sub-entities directly (not the
        // definition points). Transform them with the dimension, or it would
        // stay drawn in place while only its def points move.
        // Turning or mirroring a dimension lays its text out again (it keeps
        // reading upright), which moving the baked picture can't do: those
        // detach the picture, so the dimension draws from its definition and
        // the next save bakes it anew.
        let relayout = matches!(
            t,
            EntityTransform::Rotate { .. }
                | EntityTransform::Mirror { .. }
                | EntityTransform::Affine(_)
        );
        let dim_block_subs: Vec<(Handle, Option<EntityTransform>)> = handles
            .iter()
            .filter(|_| !relayout)
            .filter_map(|&h| match self.session.document.get_entity(h) {
                Some(entity @ EntityType::Dimension(d)) => {
                    let bn = d.base().block_name.clone();
                    if bn.trim().is_empty() {
                        None
                    } else {
                        Some((bn, render_graph::dim_picture_placement(entity)))
                    }
                }
                _ => None,
            })
            .filter_map(|(bn, placement)| {
                self.session.document
                    .block_records
                    .iter()
                    .find(|br| br.name.eq_ignore_ascii_case(&bn))
                    .map(|br| {
                        br.entity_handles
                            .iter()
                            .map(|&sh| (sh, placement.clone()))
                            .collect::<Vec<_>>()
                    })
            })
            .flatten()
            .collect();
        let mut refresh_solid_handles = Vec::new();
        let mut scaled_table_handles = Vec::new();
        for &h in handles {
            if self.session.is_recording_undo() {
                let context_objects = self
                    .session.document
                    .get_entity(h)
                    .map(|entity| {
                        crate::scene::annotative::annotation_context_objects_for_entity(
                            &self.session.document,
                            entity,
                        )
                    })
                    .unwrap_or_default();
                for (handle, object) in context_objects {
                    self.session.record_undo_object_before(handle, Some(object));
                }
            }
            let insert_attributes_before = self.session.document.get_entity(h).and_then(|entity| {
                let EntityType::Insert(insert) = entity else {
                    return None;
                };
                insert
                    .attributes
                    .iter()
                    .any(|attribute| attribute.common.xdictionary_handle.is_some())
                    .then(|| insert.attributes.clone())
            });
            // Delta-undo: capture the pre-transform image before mutating.
            if self.session.is_recording_undo() {
                let before = self.session.document.get_entity_arc(h);
                self.record_undo_before(h, before);
            }
            let scaled_table = match self.session.document.get_entity(h) {
                Some(EntityType::Table(table)) => {
                    crate::entities::table::scaling::prepare(table, &self.session.document, t)
                }
                _ => None,
            };
            if scaled_table.is_some() {
                scaled_table_handles.push(h);
            }
            if scaled_table.is_some() && self.session.is_recording_undo() {
                if let Some(EntityType::Table(table)) = self.session.document.get_entity(h) {
                    let members =
                        crate::entities::table::scaling::picture_members(table, &self.session.document);
                    for member in members {
                        let before = self.session.document.get_entity_arc(member);
                        self.record_undo_before(member, before);
                    }
                }
            }
            let scaled = scaled_table.is_some();
            let had_picture = matches!(
                self.session.document.get_entity(h),
                Some(EntityType::Table(table)) if table.block_record_handle.is_some()
            );
            if let Some(entity) = self.session.document.get_entity_mut(h) {
                if let (EntityType::Table(table), Some(prepared)) = (&mut *entity, scaled_table) {
                    **table = prepared;
                }
                crate::entities::dispatch::apply_transform(entity, t);
                render_graph::clear_dim_picture_placement(entity);
                if mirror_true {
                    mirror_true_text_flags(entity);
                }
            }
            // A turned table lets go of its picture, which is written anew
            // along the new direction: its members change as when scaled.
            let detached = match self.session.document.get_entity(h) {
                Some(EntityType::Table(table))
                    if !scaled && had_picture && table.block_record_handle.is_none() =>
                {
                    Some(crate::entities::table::scaling::picture_members(
                        table,
                        &self.session.document,
                    ))
                }
                _ => None,
            };
            if let Some(members) = detached {
                scaled_table_handles.push(h);
                if self.session.is_recording_undo() {
                    for member in members {
                        let before = self.session.document.get_entity_arc(member);
                        self.record_undo_before(member, before);
                    }
                }
            }
            if let Some(attributes) = insert_attributes_before {
                crate::scene::annotative::transform_insert_attribute_contexts(
                    &mut self.session.document,
                    &attributes,
                    t,
                );
            }
            // Only the reference goes: the old picture stays a block of its
            // own, which an undo points back to, and is not saved again.
            if relayout {
                if let Some(EntityType::Dimension(d)) = self.session.document.get_entity_mut(h) {
                    d.base_mut().block_name.clear();
                }
            }
            let rebuilt_history = self.transform_solid_history(h, t);
            if !rebuilt_history
                && self.session.document.get_entity(h).is_some_and(|entity| {
                    matches!(
                        entity,
                        EntityType::Solid3D(_)
                            | EntityType::Region(_)
                            | EntityType::Body(_)
                            | EntityType::Surface(_)
                            | EntityType::Mesh(_)
                            | EntityType::PolygonMesh(_)
                            | EntityType::PolyfaceMesh(_)
                    )
                })
            {
                refresh_solid_handles.push(h);
            }
            if self.models.hatches.contains_key(&h) {
                let existing_color = self.models.hatches[&h].color;
                let new_model = match self.session.document.get_entity(h) {
                    Some(EntityType::Hatch(dxf)) => Self::hatch_model_from_dxf(dxf, existing_color),
                    // A DXF SOLID renders as a solid-fill hatch; rebuild it from
                    // the moved corners so the fill follows the transform.
                    Some(EntityType::Solid(s)) => Some(Self::solid_hatch_model(s, existing_color)),
                    _ => None,
                };
                if let Some(mut model) = new_model {
                    model.entity = Some(h);
                    self.models.hatches.insert(h, model);
                }
            }
            let image_bearing = self.session.document.get_entity(h).is_some_and(|entity| {
                matches!(
                    entity,
                    EntityType::RasterImage(_) | EntityType::Ole2Frame(_) | EntityType::Underlay(_)
                )
            });
            if image_bearing {
                let model = self
                    .session.document
                    .get_entity(h)
                    .and_then(|entity| self.image_seed_for(entity));
                self.models.images.remove(&h);
                if let Some(model) = model {
                    self.models.images.insert(h, model);
                }
            }
        }
        if preserve_text_orientation {
            for (h, o) in text_orient_backup {
                if let Some(entity) = self.session.document.get_entity_mut(h) {
                    restore_text_orient(entity, &o, t);
                }
            }
        }
        for label in labels {
            crate::entities::multileader_text::settle_in(&mut self.session.document, label);
        }
        for &h in handles {
            crate::scene::annotative::transform_annotation_contexts(&mut self.session.document, h, t);
        }
        // Move the baked dimension-block sub-entities too (collected above).
        // These are entities not named in the reported change set, so a delta
        // must capture their before-images here or a dimension move won't undo.
        for (h, placement) in &dim_block_subs {
            if self.session.is_recording_undo() {
                let before = self.session.document.get_entity_arc(*h);
                self.record_undo_before(*h, before);
            }
            let orient = self
                .session.document
                .get_entity(*h)
                .and_then(|entity| dimension_part_orient(entity, &self.session.document, t));
            if let Some(entity) = self.session.document.get_entity_mut(*h) {
                if let Some(placement) = placement {
                    crate::entities::dispatch::apply_transform(entity, placement);
                }
                transform_dimension_part(entity, orient, t);
            }
        }
        // The moved `*D` contents are a block definition the block cache holds;
        // without a fresh block epoch a reopened drawing's dimensions stay
        // drawn where they were until REGEN. (#1342)
        if !dim_block_subs.is_empty() {
            self.epochs.block_epoch =
                super::GEOMETRY_EPOCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        // Only the transformed entities changed (a top-level move/rotate/scale/
        // mirror never edits a block definition) — report just those so the
        // resident set re-tessellates only them and every derived cache patches
        // per-handle, keeping the block cache + all other memoized wires.
        let changes: Vec<(Handle, ChangeKind)> =
            handles.iter().chain(&moved_records).map(|&h| (h, ChangeKind::Modified)).collect();
        self.bump_entities_with_parametric_transform_policy(
            &changes,
            &driven_refs,
            &transformed_refs,
            &retained_originals,
        );
        if self.session.is_recording_undo() {
            for handle in scaled_table_handles {
                if let Some(EntityType::Table(table)) = self.session.document.get_entity(handle) {
                    let members =
                        crate::entities::table::scaling::picture_members(table, &self.session.document);
                    for member in members {
                        // First-touch recording keeps any old member's before
                        // image; newly allocated picture entities undo to None.
                        self.record_undo_before(member, None);
                    }
                }
            }
        }
        self.refresh_meshes_for_handles(&refresh_solid_handles);
        self.note_native_edit(t, moved);
    }

    /// Entities in anonymous dimension blocks that visually belong to
    /// dimensions inside `block_record`. They must follow a block-coordinate
    /// reframe and be included in BEDIT's discard snapshot.
    pub fn block_definition_dependent_handles(&self, block_record: Handle) -> Vec<Handle> {
        let Some(record) = self
            .session.document
            .block_records
            .iter()
            .find(|record| record.handle == block_record)
        else {
            return Vec::new();
        };
        let root_handles: HashSet<Handle> = record.entity_handles.iter().copied().collect();
        let mut result = Vec::new();
        let mut seen = HashSet::default();
        for handle in &record.entity_handles {
            let Some(EntityType::Dimension(dimension)) = self.session.document.get_entity(*handle) else {
                continue;
            };
            let name = dimension.base().block_name.trim();
            if name.is_empty() {
                continue;
            }
            let Some(dependent) = self
                .session.document
                .block_records
                .iter()
                .find(|candidate| candidate.name.eq_ignore_ascii_case(name))
            else {
                continue;
            };
            for dependent_handle in &dependent.entity_handles {
                if !root_handles.contains(dependent_handle) && seen.insert(*dependent_handle) {
                    result.push(*dependent_handle);
                }
            }
        }
        result
    }

    /// Bake a transient BEDIT UCS into one block definition.
    ///
    /// `local_from_old` maps the currently stored block coordinates into the
    /// newly selected UCS frame. No UCS record is attached to the block: the
    /// content is transformed and remains canonical around identity/zero.
    pub fn reframe_block_definition(
        &mut self,
        block_record: Handle,
        local_from_old: &document::types::Transform,
    ) -> usize {
        let Some(record) = self
            .session.document
            .block_records
            .iter()
            .find(|record| record.handle == block_record)
        else {
            return 0;
        };
        let block_name = record.name.clone();
        let root_handles: HashSet<Handle> = record.entity_handles.iter().copied().collect();
        let dependent_handles = self.block_definition_dependent_handles(block_record);
        let mut handles = record.entity_handles.clone();
        handles.extend(dependent_handles.iter().copied());
        let owned: HashSet<Handle> = handles.iter().copied().collect();
        let transform = EntityTransform::Affine(*local_from_old);
        let matrix = &local_from_old.matrix.m;
        let dependent_transform = EntityTransform::Affine(document::types::Transform::from_matrix(
            document::types::Matrix4 {
                m: [
                    [matrix[0][0], matrix[0][1], matrix[0][2], 0.0],
                    [matrix[1][0], matrix[1][1], matrix[1][2], 0.0],
                    [matrix[2][0], matrix[2][1], matrix[2][2], 0.0],
                    [0.0, 0.0, 0.0, 1.0],
                ],
            },
        ));
        let mut changed = Vec::new();

        for handle in handles {
            let is_structural = self.session.document.get_entity(handle).is_some_and(|entity| {
                matches!(entity, EntityType::Block(_) | EntityType::BlockEnd(_))
            });
            if is_structural {
                continue;
            }
            if self.session.is_recording_undo() {
                let before = self.session.document.get_entity_arc(handle);
                self.record_undo_before(handle, before);
            }
            if let Some(entity) = self.session.document.get_entity_mut(handle) {
                // A nested dimension's anonymous `*D` picture is placed by
                // adding the dimension insertion point. That point already
                // receives the affine translation with the root dimension, so
                // its picture receives only the new basis here; applying the
                // translation twice would shift dimensions on origin changes.
                let entity_transform = if root_handles.contains(&handle) {
                    &transform
                } else {
                    &dependent_transform
                };
                crate::entities::dispatch::apply_transform(entity, entity_transform);
                changed.push(handle);
            }
        }

        let old_base = crate::scene::render_graph::block_base_point(&self.session.document, &block_name);
        let basepoint_changes =
            super::block_basepoint::reframe(&mut self.session.document, block_record, local_from_old);
        // ATTRIBs live inline on each INSERT in that reference's owner space.
        // Conjugate the block-local reframe through the INSERT transform:
        // owner' = M_new · local_from_old · M_old⁻¹ · owner. A native
        // Basepoint follows the frame too, so the two maps can differ.
        // M is the block-local →
        // world map the render path uses (`insert_transform`), because that is
        // the map the attribute positions on the INSERT were placed through;
        // the codec's base-ignoring transform would conjugate them through a
        // displaced frame whenever the definition has a non-zero base point.
        let references: Vec<(Handle, document::types::Transform)> = self
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                EntityType::Insert(reference)
                    if reference.block_name.eq_ignore_ascii_case(&block_name)
                        && !reference.attributes.is_empty()
                        && !owned.contains(&reference.common.handle) =>
                {
                    let old_insertion =
                        crate::scene::render_graph::insert_transform_with_base(reference, old_base);
                    let insertion =
                        crate::scene::render_graph::insert_transform(&self.session.document, reference);
                    let inverse = inverse_affine(&old_insertion)?;
                    Some((
                        reference.common.handle,
                        document::types::Transform::from_matrix(
                            insertion.matrix * local_from_old.matrix * inverse.matrix,
                        ),
                    ))
                }
                _ => None,
            })
            .collect();
        for (handle, attribute_transform) in references {
            if self.session.is_recording_undo() {
                let before = self.session.document.get_entity_arc(handle);
                self.record_undo_before(handle, before);
            }
            let attributes_before =
                if let Some(EntityType::Insert(reference)) = self.session.document.get_entity_mut(handle) {
                    let before = reference.attributes.clone();
                    for attribute in &mut reference.attributes {
                        document::Entity::apply_transform(attribute, &attribute_transform);
                    }
                    changed.push(handle);
                    Some(before)
                } else {
                    None
                };
            if let Some(before) = attributes_before {
                if self.session.is_recording_undo() {
                    let context_objects = self
                        .session.document
                        .get_entity(handle)
                        .map(|entity| {
                            crate::scene::annotative::annotation_context_objects_for_entity(
                                &self.session.document,
                                entity,
                            )
                        })
                        .unwrap_or_default();
                    for (object_handle, object) in context_objects {
                        self.session.record_undo_object_before(object_handle, Some(object));
                    }
                }
                crate::scene::annotative::transform_insert_attribute_contexts(
                    &mut self.session.document,
                    &before,
                    &EntityTransform::Affine(attribute_transform),
                );
            }
        }

        for handle in changed.iter().copied() {
            let _ = self.sync_displayed_annotation_context(handle);
        }
        let parameter_changes =
            super::block_visibility::reframe(&mut self.session.document, block_record, local_from_old)
                + super::block_point_parameter::reframe(
                    &mut self.session.document,
                    block_record,
                    local_from_old,
                );
        let parameter_changes = parameter_changes
            + super::block_distance_parameter::reframe(
                &mut self.session.document,
                block_record,
                local_from_old,
            );
        let parameter_changes = parameter_changes
            + super::block_orientation_parameter::reframe(
                &mut self.session.document,
                block_record,
                local_from_old,
            );
        let parameter_changes = parameter_changes
            + basepoint_changes
            + super::block_lookup::reframe(&mut self.session.document, block_record, local_from_old)
            + super::block_actions::reframe(&mut self.session.document, block_record, local_from_old);
        if !changed.is_empty() || parameter_changes > 0 {
            self.rebuild_derived_caches();
        }
        changed.len() + parameter_changes
    }

    /// Give a freshly-cloned entity brand-new handles for every *inline*
    /// sub-entity that stores one (INSERT attributes and SEQEND, 3D-polyline
    /// vertices, polyface vertices / faces / SEQEND, polygon-mesh vertices).
    /// `document.add_entity` only assigns the top-level handle, and the DWG
    /// writer reuses every non-null stored sub-handle, so without this a copy
    /// writes its source's sub-handles again — duplicate handles that corrupt
    /// the saved DWG (other CAD apps attach the copies to the source's
    /// vertices, or drop them). Vertices that don't store a handle
    /// (LwPolyline / heavy 2D polyline) get one from the writer, so they need
    /// no fix-up here. Shared with the clipboard paste path. (#129)
    pub fn reset_clone_subhandles(doc: &mut document::Document, entity: &mut EntityType) {
        crate::entities::doc_edit::reset_clone_subhandles(doc, entity);
    }

    /// Add a clone to the active space with fresh top-level and inline handles.
    /// Source owner handles are document-local and must not cross drawings.
    /// (#129, #934)
    pub fn add_entity_clone(&mut self, mut entity: EntityType) -> Handle {
        Self::reset_clone_subhandles(&mut self.session.document, &mut entity);
        let common = entity.common_mut();
        common.handle = Handle::NULL;
        common.owner_handle = Handle::NULL;
        // An extension dictionary is exclusively owned; the clone must not
        // claim the source's, or the copy dangles into a document that does
        // not own that object.
        common.xdictionary_handle = None;
        common.entity_mode = Some(
            if self.session.current_layout != "Model" && self.session.active_viewport.is_none() {
                1
            } else {
                2
            },
        );
        self.add_entity(entity)
    }

    pub fn copy_entities(&mut self, handles: &[Handle], t: &EntityTransform) -> Vec<Handle> {
        self.copy_entities_at_transforms(handles, std::slice::from_ref(t))
    }

    /// `handles` and what a copy of them takes along: the annotation of a
    /// leader, the doors, windows and openings in a wall, and tags.
    pub fn handles_copied_with(&self, handles: &[Handle]) -> Vec<Handle> {
        let mut all = self.handles_expanded_for_leader_annotations(handles);
        all.extend(crate::entities::arch::held_by(&self.session.document, &all));
        all
    }

    pub fn copy_entities_at_transforms(
        &mut self,
        handles: &[Handle],
        transforms: &[EntityTransform],
    ) -> Vec<Handle> {
        let handles = self.without_sheet_viewports(handles);
        let copy_handles = self.handles_copied_with(&handles);
        // Objects on a locked layer can be selected but not copied.
        let sources: Vec<Handle> = copy_handles
            .into_iter()
            .filter(|&h| !self.is_layer_locked(h) && transforms.iter().all(|t| !self.session.stays_put(h, t)))
            .collect();
        let has_constraints = self.session.parametric_constraints.iter()
            .any(|set| !set.constraints.is_empty());
        let mut new_handles = Vec::new();
        let mut all_solids = Vec::new();
        let mut copied = Vec::new();
        for transform in transforms {
            let (handles, handle_map, solids) = self.copy_entity_placement(&sources, transform);
            if has_constraints {
                // Constraint duplication observes the just-published placement.
                self.publish_copied_entities(&handles);
                self.duplicate_parametric_constraints_for(&handle_map);
                self.refresh_meshes_for_handles(&solids);
            } else {
                all_solids.extend(solids);
            }
            new_handles.extend(handles);
            let pairs: Vec<_> = sources
                .iter()
                .filter_map(|source| Some((*source, Some(*handle_map.get(source)?))))
                .filter(|(_, copy)| copy.is_some_and(|copy| !copy.is_null()))
                .collect();
            copied.push((transform, pairs));
        }
        if !has_constraints {
            self.publish_copied_entities(&new_handles);
            self.refresh_meshes_for_handles(&all_solids);
        }
        for (transform, pairs) in copied {
            self.note_native_edit(transform, pairs);
        }
        new_handles
    }

    fn copy_entity_placement(
        &mut self,
        sources: &[Handle],
        t: &EntityTransform,
    ) -> (Vec<Handle>, rustc_hash::FxHashMap<Handle, Handle>, Vec<Handle>) {
        let ocs_session::copy_entities::CopiedRecords { copies, handle_map } =
            self.session.copy_entity_records(sources, t);
        self.place_record_copies(&handle_map, t);
        let mut refresh_solid_handles = Vec::new();
        for &(src_handle, h) in &copies {
            if h.is_null() {
                continue;
            }
            let new_model = match self.session.document.get_entity(h) {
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
                model.entity = Some(h);
                self.models.hatches.insert(h, model);
            }
            // Images draw from a derived model, not the wire frame; without
            // one the copy shows only its frame. (#829)
            let image = self.session.document.get_entity(h).and_then(|entity| {
                matches!(
                    entity,
                    EntityType::RasterImage(_)
                        | EntityType::Ole2Frame(_)
                        | EntityType::Underlay(_)
                )
                .then(|| self.image_seed_for(entity))
                .flatten()
            });
            if let Some(model) = image {
                self.models.images.insert(h, model);
            }
            let rebuilt_history =
                self.copy_solid_history(src_handle, h) && self.transform_solid_history(h, t);
            // A moved history only moves a mesh the copy does not have yet.
            if (!rebuilt_history || !self.models.meshes.contains_key(&h))
                && self.session.document.get_entity(h).is_some_and(|entity| {
                    matches!(
                        entity,
                        EntityType::Solid3D(_)
                            | EntityType::Region(_)
                            | EntityType::Body(_)
                            | EntityType::Surface(_)
                    )
                })
            {
                refresh_solid_handles.push(h);
            }
        }
        // A copied LEADER shows the copied annotation's context.
        let leaders: Vec<Handle> = handle_map
            .iter()
            .filter(|(source, _)| {
                matches!(self.session.document.get_entity(**source), Some(EntityType::Leader(_)))
            })
            .map(|(_, &copy)| copy)
            .collect();
        for leader in leaders {
            let _ = self.sync_displayed_annotation_context(leader);
        }
        let new_handles: Vec<Handle> = copies.iter().map(|&(_, copy)| copy).collect();
        // Complete group copies record their new Group objects and dictionary
        // entry as targeted object deltas inside copy_complete_groups.
        self.copy_complete_groups(&handle_map);
        self.copy_dimension_associations(&handle_map);
        self.copy_hatch_associations(&handle_map);
        // A copied associative array gets its own blocks and action, so
        // editing one array leaves the other alone.
        let arrays: Vec<(Handle, Handle)> = handle_map
            .iter()
            .filter(|(source, _)| {
                self.session.document.get_entity(**source).is_some_and(|entity| {
                    matches!(entity, EntityType::Insert(_))
                        && entity.common().reactors.iter().any(|reactor| {
                            matches!(
                                self.session.document.objects.get(reactor),
                                Some(document::objects::ObjectType::Associative(_))
                            )
                        })
                })
            })
            .map(|(&source, &copy)| (source, copy))
            .collect();
        for (source, copy) in arrays {
            super::assoc_array::clone_array_for_copy(self, source, copy, &handle_map);
        }
        (new_handles, handle_map, refresh_solid_handles)
    }

    /// Puts the copies that follow `t` by their records, which still stand on
    /// their sources, in place.
    fn place_record_copies(&mut self, copies: &rustc_hash::FxHashMap<Handle, Handle>, t: &EntityTransform) {
        let copies: rustc_hash::FxHashMap<Handle, Handle> =
            copies.iter().filter(|(_, copy)| self.session.is_fixed_in_place(**copy)).map(|(s, c)| (*s, *c)).collect();
        if copies.is_empty() {
            return;
        }
        let document = &mut self.session.document;
        let new_id = ocs_session::block_authoring::new_guid;
        let Some(added) = crate::entities::arch::adopt_copies(document, &copies, new_id) else {
            return;
        };
        if self.session.is_recording_undo() {
            for object in added {
                self.session.record_undo_object_before(object, None);
            }
        }
        let handles: Vec<Handle> = copies.values().copied().collect();
        let changed = self.move_records(&handles, t);
        // The copies are published with the others; a wall that one of them
        // cuts or joins is not.
        let others: Vec<_> = changed
            .into_iter()
            .filter(|handle| !handles.contains(handle))
            .map(|handle| (handle, ChangeKind::Modified))
            .collect();
        if !others.is_empty() {
            self.bump_entities(&others);
        }
    }

    fn publish_copied_entities(&mut self, handles: &[Handle]) {
        if handles.is_empty() {
            return;
        }
        // Copies made during REFEDIT join the working set, as drawn objects do.
        if let Some(keep) = self.session.visibility.refedit_keep.as_mut() {
            keep.extend(handles.iter().copied());
        }
        let changes: Vec<_> = handles.iter().map(|&handle| (handle, ChangeKind::Added)).collect();
        self.bump_entities(&changes);
    }

    // ── Grip editing ──────────────────────────────────────────────────────

    fn record_solid_history_before(&mut self, handle: Handle) {
        if !self.session.is_recording_undo() {
            return;
        }
        for (object_handle, object) in self.session.solid_history_objects(handle) {
            self.session.record_undo_object_before(object_handle, Some(object));
        }
    }

    pub fn create_solid_history(
        &mut self,
        handle: Handle,
        operation: document::objects::SolidHistoryOperation,
    ) -> bool {
        let Some(graph) = self.session.document.create_solid_history(handle, operation) else {
            return false;
        };
        self.session.record_undo_object_before(graph.root, None);
        for node in graph.nodes.into_iter().chain(graph.evaluation_graph) {
            self.session.record_undo_object_before(node, None);
        }
        self.sync_solid_reference_point(handle);
        true
    }

    pub fn append_solid_history(
        &mut self,
        handle: Handle,
        operation: document::objects::SolidHistoryOperation,
    ) -> bool {
        let previous: Vec<Handle> = self
            .session.document
            .solid_history_graph(handle)
            .map(|graph| {
                graph
                    .nodes
                    .into_iter()
                    .chain(graph.evaluation_graph)
                    .collect()
            })
            .unwrap_or_default();
        self.record_solid_history_before(handle);
        let Some(graph) = self.session.document.append_solid_history(handle, operation) else {
            return false;
        };
        // A history saved without an evaluation graph gets one on append.
        for node in graph.nodes.into_iter().chain(graph.evaluation_graph) {
            if !previous.contains(&node) {
                self.session.record_undo_object_before(node, None);
            }
        }
        self.sync_solid_reference_point(handle);
        true
    }

    /// Make `target`'s history the boolean steps that built it: starting from
    /// `first`'s history, each of `steps` joins a solid's history into the
    /// result so far. When `first` is `target` its own history is kept; a
    /// solid with no history starts from its body in `bodies`.
    ///
    /// False, with `target` left without a history, when one of the solids
    /// cannot carry one.
    pub fn join_boolean_histories(
        &mut self,
        target: Handle,
        first: Handle,
        steps: &[(Handle, u8)],
        bodies: &std::collections::HashMap<Handle, ocs_solid::model::Brep>,
    ) -> bool {
        let solids = std::iter::once(target)
            .chain(std::iter::once(first))
            .chain(steps.iter().map(|(handle, _)| *handle))
            .collect::<Vec<_>>();
        let solid = |handle: &Handle| {
            matches!(
                self.session.document.get_entity(*handle),
                Some(EntityType::Solid3D(_))
            )
        };
        if !solids.iter().all(solid) {
            return false;
        }
        for handle in solids.iter().skip(1) {
            if self.session.document.solid_history_graph(*handle).is_some() {
                continue;
            }
            let Some(body) = bodies.get(handle) else {
                return false;
            };
            if !self
                .create_solid_history(*handle, crate::scene::model::solid_history::brep_op(body))
            {
                return false;
            }
        }
        if first != target {
            self.delete_solid_history(target);
            if self.session.is_recording_undo() {
                let before = self.session.document.get_entity_arc(target);
                self.record_undo_before(target, before);
            }
            if !self.copy_solid_history(first, target) {
                return false;
            }
        }
        for &(tool, operation) in steps {
            if !self.merge_solid_history_boolean(target, tool, operation) {
                self.delete_solid_history(target);
                return false;
            }
        }
        true
    }

    fn merge_solid_history_boolean(&mut self, target: Handle, tool: Handle, operation: u8) -> bool {
        let previous: Vec<Handle> = [target, tool]
            .iter()
            .filter_map(|handle| self.session.document.solid_history_graph(*handle))
            .flat_map(|graph| graph.nodes.into_iter().chain(graph.evaluation_graph))
            .collect();
        self.record_solid_history_before(target);
        self.record_solid_history_before(tool);
        if self.session.is_recording_undo() {
            // The tool loses its history link; undo must give it back.
            let before = self.session.document.get_entity_arc(tool);
            self.record_undo_before(tool, before);
        }
        let Some(graph) = self
            .session.document
            .merge_solid_history_boolean(target, tool, operation)
        else {
            return false;
        };
        for node in graph.nodes.into_iter().chain(graph.evaluation_graph) {
            if !previous.contains(&node) {
                self.session.record_undo_object_before(node, None);
            }
        }
        true
    }

    pub fn sync_solid_reference_point(&mut self, handle: Handle) {
        let reference = self
            .session.document
            .solid_history_operations(handle)
            .and_then(|operations| {
                operations
                    .iter()
                    .rev()
                    .find_map(crate::scene::model::solid_history::reference_point)
            });
        let Some(reference) = reference else {
            return;
        };
        let point = document::types::Vector3::new(reference.x, reference.y, reference.z);
        match self.session.document.get_entity_mut(handle) {
            Some(EntityType::Solid3D(entity)) => entity.point_of_reference = point,
            Some(EntityType::Surface(entity)) => entity.point_of_reference = point,
            _ => {}
        }
    }

    fn copy_solid_history(&mut self, source: Handle, target: Handle) -> bool {
        let Some(graph) = self.session.document.copy_solid_history(source, target) else {
            return false;
        };
        self.session.record_undo_object_before(graph.root, None);
        for node in graph.nodes.into_iter().chain(graph.evaluation_graph) {
            self.session.record_undo_object_before(node, None);
        }
        true
    }

    pub fn delete_solid_history(&mut self, handle: Handle) {
        if self.session.is_recording_undo() {
            // The codec also clears the entity's history handle. Capture that
            // link before deletion so undo reconnects the restored graph.
            let before = self.session.document.get_entity_arc(handle);
            self.record_undo_before(handle, before);
        }
        self.record_solid_history_before(handle);
        self.session.document.delete_solid_history(handle);
    }

    fn rebuild_history_body(
        &self,
        handle: Handle,
        operation: &document::objects::SolidHistoryOperation,
    ) -> Option<ocs_solid::model::Brep> {
        use document::objects::SolidHistoryOperation;

        match (self.session.document.get_entity(handle)?, operation) {
            (EntityType::Surface(_), SolidHistoryOperation::Extrusion(value)) => {
                ocs_solid::rebuild_extrusion_with_mode(value, true).ok()
            }
            (EntityType::Surface(_), SolidHistoryOperation::Loft(_)) => {
                ocs_solid::rebuild_body(operation).ok()
            }
            (EntityType::Solid3D(_), _) => {
                let mut tree = self.session.document.solid_history_tree(handle)?;
                tree.find_mut(operation.base()?.node_id())?.operation = operation.clone();
                ocs_solid::rebuild_history_tree(&tree).ok()
            }
            _ => None,
        }
    }

    fn history_surface_data(
        &self,
        handle: Handle,
        operation: &document::objects::SolidHistoryOperation,
    ) -> Option<Option<document::entities::SurfaceData>> {
        use document::objects::SolidHistoryOperation;

        match (self.session.document.get_entity(handle)?, operation) {
            (EntityType::Surface(_), SolidHistoryOperation::Extrusion(value)) => {
                crate::scene::model::solid_history::extrusion_surface_data(value).map(Some)
            }
            (EntityType::Surface(_), SolidHistoryOperation::Loft(value)) => {
                let EntityType::Surface(surface) =
                    crate::scene::model::loft_command_model::surface_entity(value)
                else {
                    return None;
                };
                Some(Some(surface.surface_data))
            }
            (EntityType::Solid3D(_), _) => Some(None),
            _ => None,
        }
    }

    /// Swept surfaces linked to scale/twist expressions follow the named
    /// parameters: re-evaluated and rebuilt when a value changes, as the
    /// reference keeps them associative. Returns the surfaces rebuilt.
    pub fn refresh_expression_sweeps(&mut self) -> Vec<Handle> {
        use crate::scene::model::sweep_model;
        let linked = self
            .session.document
            .entities()
            .filter_map(|entity| {
                Some((
                    entity.common().handle,
                    sweep_model::sweep_expressions(entity)?,
                ))
            })
            .collect::<Vec<_>>();
        let mut rebuilt = Vec::new();
        for (handle, [scale, twist]) in linked {
            let Some(entity) = self.session.document.get_entity(handle) else {
                continue;
            };
            let Some(mut record) = sweep_model::surface_sweep_record(entity) else {
                continue;
            };
            let evaluate = |expression: &str| {
                let mut table = self.named_parameters().clone();
                table.set("sweepExpression", expression).ok()?;
                table
                    .resolve("sweepExpression")
                    .ok()
                    .filter(|value| value.is_finite())
            };
            let mut changed = false;
            if let Some(value) = scale.as_deref().and_then(evaluate) {
                changed |= (record.scale_factor - value).abs() > 1e-12;
                record.scale_factor = value;
            }
            if let Some(value) = twist.as_deref().and_then(evaluate).map(f64::to_radians) {
                changed |= (record.twist_angle - value).abs() > 1e-12;
                record.twist_angle = value;
            }
            if !changed {
                continue;
            }
            let Ok(body) = ocs_solid::rebuild_sweep_with_mode(&record, true) else {
                continue;
            };
            let Some(document) = crate::scene::convert::acis_export::solid_to_sat(&body) else {
                continue;
            };
            let Some(display) = self.prepare_solid_model_display(handle, &body) else {
                continue;
            };
            let before = self
                .session.document
                .get_entity(handle)
                .cloned()
                .map(std::sync::Arc::new);
            self.record_undo_before(handle, before);
            if let Some(EntityType::Surface(surface)) = self.session.document.get_entity_mut(handle) {
                surface.acis_data =
                    document::entities::AcisData::from_sat(&document.to_sat_string());
                if let document::entities::SurfaceData::Swept { options, .. } =
                    &mut surface.surface_data
                {
                    options.scale_factor = record.scale_factor;
                    options.twist_angle = record.twist_angle;
                }
            }
            self.register_prepared_solid_model(handle, body, display);
            rebuilt.push(handle);
        }
        rebuilt
    }

    /// Associative swept surfaces follow edits of their profile or path:
    /// swept again from them with the options they were made with. A
    /// surface edited along with its sources keeps its own edit. Returns the
    /// surfaces rebuilt.
    pub fn refresh_associative_sweeps(
        &mut self,
        changes: &[(Handle, crate::scene::ChangeKind)],
    ) -> Vec<(Handle, crate::scene::ChangeKind)> {
        use crate::scene::model::sweep_model;
        let changed = changes
            .iter()
            .filter(|(_, kind)| !matches!(kind, crate::scene::ChangeKind::Removed))
            .map(|(handle, _)| *handle)
            .collect::<rustc_hash::FxHashSet<_>>();
        // Every edit passes through here: a drawing with no associative
        // swept surface (no application registered for them) skips the scan.
        if changed.is_empty()
            || !self
                .session.document
                .app_ids
                .contains(sweep_model::SWEEP_SOURCES_APP)
        {
            return Vec::new();
        }
        let linked = self
            .session.document
            .entities()
            .filter(|entity| matches!(entity, EntityType::Surface(_)))
            .filter_map(|entity| {
                let handle = entity.common().handle;
                let (profile, path) = sweep_model::sweep_sources(entity)?;
                (!changed.contains(&handle)
                    && (changed.contains(&profile) || changed.contains(&path)))
                .then_some((handle, profile, path))
            })
            .collect::<Vec<_>>();
        let mut rebuilt = Vec::new();
        for (handle, profile, path) in linked {
            let (Some(surface), Some(profile), Some(path)) = (
                self.session.document.get_entity(handle),
                self.session.document.get_entity(profile),
                self.session.document.get_entity(path),
            ) else {
                continue;
            };
            let Some((record, body)) = sweep_model::resweep_from_sources(surface, profile, path)
            else {
                continue;
            };
            let EntityType::Surface(fresh) = sweep_model::swept_surface_entity(&record) else {
                continue;
            };
            let Some(document) = crate::scene::convert::acis_export::solid_to_sat(&body) else {
                continue;
            };
            let Some(display) = self.prepare_solid_model_display(handle, &body) else {
                continue;
            };
            let before = self
                .session.document
                .get_entity(handle)
                .cloned()
                .map(std::sync::Arc::new);
            self.record_undo_before(handle, before);
            if let Some(EntityType::Surface(surface)) = self.session.document.get_entity_mut(handle) {
                surface.acis_data =
                    document::entities::AcisData::from_sat(&document.to_sat_string());
                surface.surface_data = fresh.surface_data;
                surface.point_of_reference = fresh.point_of_reference;
            }
            self.register_prepared_solid_model(handle, body, display);
            rebuilt.push((handle, crate::scene::ChangeKind::Modified));
        }
        rebuilt
    }

    /// Associative extruded, revolved and lofted surfaces follow edits of
    /// their sources: made again from them with the values they were made
    /// with. A surface edited along with its sources keeps its own edit.
    /// Returns the surfaces rebuilt.
    pub fn refresh_associative_surfaces(
        &mut self,
        changes: &[(Handle, crate::scene::ChangeKind)],
    ) -> Vec<(Handle, crate::scene::ChangeKind)> {
        use crate::scene::model::surface_sources::{
            axis_points, surface_sources, SurfaceSources, SURFACE_SOURCES_APP,
        };
        use crate::scene::model::sweep_model;
        use document::objects::SolidHistoryOperation;
        let changed = changes
            .iter()
            .filter(|(_, kind)| !matches!(kind, crate::scene::ChangeKind::Removed))
            .map(|(handle, _)| *handle)
            .collect::<rustc_hash::FxHashSet<_>>();
        if changed.is_empty() || !self.session.document.app_ids.contains(SURFACE_SOURCES_APP) {
            return Vec::new();
        }
        let linked = self
            .session.document
            .entities()
            .filter(|entity| matches!(entity, EntityType::Surface(_)))
            .filter_map(|entity| {
                let handle = entity.common().handle;
                let sources = surface_sources(entity)?;
                (!changed.contains(&handle)
                    && sources
                        .handles()
                        .iter()
                        .any(|source| changed.contains(source)))
                .then_some((handle, sources))
            })
            .collect::<Vec<_>>();
        let mut rebuilt = Vec::new();
        for (handle, sources) in linked {
            let source = |handle: Handle| self.session.document.get_entity(handle).cloned();
            // The surface made again: a history step, or a body with its data.
            let made: Option<
                Result<
                    SolidHistoryOperation,
                    (ocs_solid::model::Brep, document::entities::SurfaceData),
                >,
            > = match &sources {
                SurfaceSources::Extrude {
                    profile,
                    height,
                    direction,
                    taper,
                } => (|| {
                    let entity = source(*profile)?;
                    let (shape, _) = sweep_model::extrusion_profile_of(&entity)?;
                    let direction = match direction {
                        Some(direction) => *direction,
                        None => glam::DVec3::from_array(shape.plane.normal()?) * *height,
                    };
                    if self.session.document.solid_history_operations(handle).is_some() {
                        return sweep_model::extrusion_history(
                            &entity,
                            None,
                            direction.to_array(),
                            *taper,
                            shape.plane.origin,
                        )
                        .map(Ok);
                    }
                    let body =
                        sweep_model::extruded_surface(&entity, direction.to_array(), *taper)?;
                    let EntityType::Surface(fresh) =
                        crate::scene::model::sweep_model::empty_extruded_surface(
                            direction, *taper,
                        )
                    else {
                        return None;
                    };
                    Some(Err((body, fresh.surface_data)))
                })(),
                SurfaceSources::Revolve {
                    profile,
                    axis,
                    start,
                    end,
                    angle,
                    start_angle,
                } => (|| {
                    let entity = source(*profile)?;
                    let (start, end) = axis
                        .and_then(|axis| self.session.document.get_entity(axis).and_then(axis_points))
                        .unwrap_or((*start, *end));
                    let body = sweep_model::revolved_surface(
                        &entity,
                        start.to_array(),
                        end.to_array(),
                        *angle,
                        *start_angle,
                    )?;
                    let EntityType::Surface(fresh) =
                        crate::scene::model::sweep_model::empty_revolved_surface(
                            &entity,
                            start,
                            end,
                            *angle,
                            *start_angle,
                        )
                    else {
                        return None;
                    };
                    Some(Err((body, fresh.surface_data)))
                })(),
                SurfaceSources::Loft { sections } => (|| {
                    let operations = self.session.document.solid_history_operations(handle)?;
                    let mut record =
                        operations
                            .into_iter()
                            .find_map(|operation| match operation {
                                SolidHistoryOperation::Loft(record) => Some(record),
                                _ => None,
                            })?;
                    if record.cross_sections.len() != sections.len() {
                        return None;
                    }
                    record.cross_sections = sections
                        .iter()
                        .map(|section| {
                            source(*section)
                                .as_ref()
                                .and_then(crate::scene::model::loft_command_model::embedded_section)
                        })
                        .collect::<Option<Vec<_>>>()?;
                    Some(Ok(SolidHistoryOperation::Loft(record)))
                })(),
            };
            let before = self
                .session.document
                .get_entity(handle)
                .cloned()
                .map(std::sync::Arc::new);
            match made {
                Some(Ok(operation)) => {
                    self.record_undo_before(handle, before);
                    if self.rebuild_solid_history(handle, operation) {
                        rebuilt.push((handle, crate::scene::ChangeKind::Modified));
                    }
                }
                Some(Err((body, data))) => {
                    let Some(document) = crate::scene::convert::acis_export::solid_to_sat(&body)
                    else {
                        continue;
                    };
                    let Some(display) = self.prepare_solid_model_display(handle, &body) else {
                        continue;
                    };
                    self.record_undo_before(handle, before);
                    if let Some(EntityType::Surface(surface)) = self.session.document.get_entity_mut(handle)
                    {
                        surface.acis_data =
                            document::entities::AcisData::from_sat(&document.to_sat_string());
                        surface.surface_data = data;
                    }
                    self.register_prepared_solid_model(handle, body, display);
                    rebuilt.push((handle, crate::scene::ChangeKind::Modified));
                }
                None => {}
            }
        }
        rebuilt
    }

    /// Swept surfaces the reference keeps associative to a scale or twist
    /// expression (an associative swept surface action whose value parameter
    /// depends on an expression variable) are linked the same way here.
    pub fn import_sweep_expression_links(&mut self) {
        use document::objects::{AssocSurfaceActionKind, AssociativeData, ObjectType};
        let object = |handle: Handle| match self.session.document.objects.get(&handle) {
            Some(ObjectType::Associative(object)) => Some(&object.data),
            _ => None,
        };
        let mut links = Vec::new();
        let mut sources = Vec::new();
        let mut others = Vec::new();
        for item in self.session.document.objects.values() {
            let ObjectType::Associative(action) = item else {
                continue;
            };
            let AssociativeData::Action(action) = &action.data else {
                continue;
            };
            let Some(AssociativeData::SurfaceActionBody(body)) = object(action.action_body) else {
                continue;
            };
            let Some(AssociativeData::Dependency(written)) = object(body.surface_body.dependency)
            else {
                continue;
            };
            // The entities a named path parameter reads (an edge of a region
            // reads through a geometry dependency).
            let read = |name: &str| -> Vec<Handle> {
                action
                    .owned_parameters
                    .iter()
                    .filter_map(|parameter| {
                        let Some(AssociativeData::PathActionParam(path)) = object(*parameter)
                        else {
                            return None;
                        };
                        if path.compound.action_param.name != name {
                            return None;
                        }
                        let Some(AssociativeData::EdgeActionParam(edge)) =
                            object(*path.compound.parameters.first()?)
                        else {
                            return None;
                        };
                        match object(edge.single_dependency.dependency) {
                            Some(AssociativeData::Dependency(dependency)) => {
                                Some(dependency.dependent_on)
                            }
                            Some(AssociativeData::GeomDependency(dependency)) => {
                                Some(dependency.dependency.dependent_on)
                            }
                            _ => None,
                        }
                    })
                    .collect()
            };
            let real = |name: &str| {
                action
                    .values
                    .iter()
                    .find(|value| value.name == name)
                    .and_then(|value| value.variables.first())
                    .and_then(|variable| match variable.value.value {
                        document::objects::AssocEvalValue::Real(value) => Some(value),
                        _ => None,
                    })
            };
            match body.kind {
                AssocSurfaceActionKind::Extruded => {
                    if let (Some(profile), Some(height), Some(taper)) = (
                        read("ExtrudeProfile").first().copied(),
                        real("ExtrusionHeight"),
                        real("ExtrusionTaperAngle"),
                    ) {
                        others.push((
                            written.dependent_on,
                            (body.kind, vec![profile], None, height, taper),
                        ));
                    }
                    continue;
                }
                AssocSurfaceActionKind::Revolved => {
                    if let (Some(profile), Some(angle)) = (
                        read("RevolveProfile").first().copied(),
                        real("RevolveAngle"),
                    ) {
                        others.push((
                            written.dependent_on,
                            (
                                body.kind,
                                vec![profile],
                                read("RevolvePath").first().copied(),
                                angle,
                                0.0,
                            ),
                        ));
                    }
                    continue;
                }
                AssocSurfaceActionKind::Lofted => {
                    let sections = read("CrossSection");
                    if sections.len() >= 2 {
                        others.push((written.dependent_on, (body.kind, sections, None, 0.0, 0.0)));
                    }
                    continue;
                }
                AssocSurfaceActionKind::Swept => {}
                _ => continue,
            }
            let mut expressions: [Option<String>; 2] = [None, None];
            for value in &action.values {
                let slot = match value.name.as_str() {
                    "ScaleFactor" => 0,
                    "TwistAngle" => 1,
                    _ => continue,
                };
                for variable in &value.variables {
                    let Some(AssociativeData::ValueDependency(dependency)) =
                        object(variable.handle)
                    else {
                        continue;
                    };
                    let Some(AssociativeData::Variable(source)) =
                        object(dependency.dependency.dependent_on)
                    else {
                        continue;
                    };
                    if !source.expression.trim().is_empty()
                        && source.expression.trim().parse::<f64>().is_err()
                    {
                        expressions[slot] = Some(source.expression.trim().to_string());
                    }
                }
            }
            if expressions.iter().any(Option::is_some) {
                links.push((written.dependent_on, expressions));
            }
            // The profile and path the action reads.
            if let (Some(profile), Some(path)) = (
                read("SweepProfile").first().copied(),
                read("SweepPath").first().copied(),
            ) {
                sources.push((written.dependent_on, profile, path));
            }
        }
        for (surface, profile, path) in sources {
            let Some(entity @ EntityType::Surface(value)) = self.session.document.get_entity(surface)
            else {
                continue;
            };
            if crate::scene::model::sweep_model::sweep_sources(entity).is_some() {
                continue;
            }
            let document::entities::SurfaceData::Swept { options, .. } = &value.surface_data else {
                continue;
            };
            let linked = crate::scene::model::sweep_model::SweepOptions {
                align: options.sweep_alignment_flags == 1,
                bank: options.bank,
                ..crate::scene::model::sweep_model::SweepOptions::default()
            };
            crate::scene::model::sweep_model::link_sweep_sources(
                &mut self.session.document,
                surface,
                profile,
                path,
                &linked,
            );
        }
        for (handle, expressions) in links {
            let Some(entity) = self.session.document.get_entity(handle) else {
                continue;
            };
            if crate::scene::model::sweep_model::sweep_expressions(entity).is_some() {
                continue;
            }
            crate::scene::model::sweep_model::link_sweep_expressions(
                &mut self.session.document,
                handle,
                &expressions,
            );
        }
        // Associative extruded, revolved and lofted surfaces follow their
        // sources here too.
        use crate::scene::model::surface_sources::{
            link_surface_sources, surface_sources, SurfaceSources,
        };
        for (surface, (kind, handles, axis, amount, taper)) in others {
            let Some(entity @ EntityType::Surface(value)) = self.session.document.get_entity(surface)
            else {
                continue;
            };
            if surface_sources(entity).is_some() {
                continue;
            }
            let linked = match (kind, &value.surface_data) {
                (
                    AssocSurfaceActionKind::Extruded,
                    document::entities::SurfaceData::Extruded { sweep_vector, .. },
                ) => {
                    let profile = handles[0];
                    let along = glam::DVec3::new(sweep_vector.x, sweep_vector.y, sweep_vector.z);
                    // A direction other than the profile's normal is kept.
                    let normal = self
                        .session.document
                        .get_entity(profile)
                        .and_then(|entity| {
                            crate::scene::model::sweep_model::extrusion_profile_of(entity)
                        })
                        .and_then(|(shape, _)| shape.plane.normal())
                        .map(glam::DVec3::from_array);
                    let direction = match normal {
                        Some(normal)
                            if (normal * amount - along).length()
                                <= 1e-9 * amount.abs().max(1.0) =>
                        {
                            None
                        }
                        _ if along.length() > 1e-12 => Some(along),
                        _ => None,
                    };
                    SurfaceSources::Extrude {
                        profile,
                        height: amount,
                        direction,
                        taper,
                    }
                }
                (
                    AssocSurfaceActionKind::Revolved,
                    document::entities::SurfaceData::Revolved {
                        axis_point,
                        axis_vector,
                        start_angle,
                        ..
                    },
                ) => {
                    let start = glam::DVec3::new(axis_point.x, axis_point.y, axis_point.z);
                    SurfaceSources::Revolve {
                        profile: handles[0],
                        axis,
                        start,
                        end: start + glam::DVec3::new(axis_vector.x, axis_vector.y, axis_vector.z),
                        angle: amount,
                        start_angle: *start_angle,
                    }
                }
                (AssocSurfaceActionKind::Lofted, _) => SurfaceSources::Loft { sections: handles },
                _ => continue,
            };
            link_surface_sources(&mut self.session.document, surface, &linked);
        }
    }

    pub fn rebuild_solid_history(
        &mut self,
        handle: Handle,
        operation: document::objects::SolidHistoryOperation,
    ) -> bool {
        let Some(body) = self.rebuild_history_body(handle, &operation) else {
            return false;
        };
        let Some(document) = crate::scene::convert::acis_export::solid_to_sat(&body) else {
            return false;
        };
        let Some(surface_data) = self.history_surface_data(handle, &operation) else {
            return false;
        };
        let Some(display) = self.prepare_solid_model_display(handle, &body) else {
            return false;
        };
        if matches!(
            &operation,
            document::objects::SolidHistoryOperation::Loft(_)
                | document::objects::SolidHistoryOperation::Extrusion(_)
        ) && !display.0.complete
        {
            return false;
        }
        self.record_solid_history_before(handle);
        if self
            .session.document
            .update_solid_history_step(handle, operation)
            .is_none()
        {
            return false;
        }
        match self.session.document.get_entity_mut(handle) {
            Some(EntityType::Solid3D(entity)) => entity.set_sat_document(&document),
            Some(EntityType::Surface(entity)) => {
                entity.acis_data =
                    document::entities::AcisData::from_sat(&document.to_sat_string());
                if let Some(data) = surface_data {
                    if matches!(&data, document::entities::SurfaceData::Extruded { .. }) {
                        entity.kind = document::entities::SurfaceKind::Extruded;
                    }
                    entity.surface_data = data;
                }
            }
            _ => return false,
        }
        self.register_prepared_solid_model(handle, body, display);
        self.previews.solid_history_preview_wires.remove(&handle);
        true
    }

    pub fn finalize_solid_history(&mut self, handle: Handle) -> bool {
        let Some(operation) = self.session.document.solid_history_operation(handle).cloned() else {
            return false;
        };
        let Some(body) = self.rebuild_history_body(handle, &operation) else {
            return false;
        };
        let Some(document) = crate::scene::convert::acis_export::solid_to_sat(&body) else {
            return false;
        };
        let Some(surface_data) = self.history_surface_data(handle, &operation) else {
            return false;
        };
        let Some(display) = self.prepare_solid_model_display(handle, &body) else {
            return false;
        };
        if matches!(
            &operation,
            document::objects::SolidHistoryOperation::Loft(_)
                | document::objects::SolidHistoryOperation::Extrusion(_)
        ) && !display.0.complete
        {
            return false;
        }
        match self.session.document.get_entity_mut(handle) {
            Some(EntityType::Solid3D(entity)) => entity.set_sat_document(&document),
            Some(EntityType::Surface(entity)) => {
                entity.acis_data =
                    document::entities::AcisData::from_sat(&document.to_sat_string());
                if let Some(data) = surface_data {
                    if matches!(&data, document::entities::SurfaceData::Extruded { .. }) {
                        entity.kind = document::entities::SurfaceKind::Extruded;
                    }
                    entity.surface_data = data;
                }
            }
            _ => return false,
        }
        self.register_prepared_solid_model(handle, body, display);
        self.previews.solid_history_preview_wires.remove(&handle);
        true
    }

    fn preview_solid_history(
        &mut self,
        handle: Handle,
        operation: document::objects::SolidHistoryOperation,
    ) -> bool {
        let Some(body) = self.rebuild_history_body(handle, &operation) else {
            return false;
        };
        if self.history_surface_data(handle, &operation).is_none() {
            return false;
        }
        // An operand inside a composite is a step below the active one.
        let active = self
            .session.document
            .solid_history_operation(handle)
            .and_then(|active| active.base())
            .map(|base| base.node_id());
        let updated = if operation.base().map(|base| base.node_id()) == active {
            self.session.document
                .update_solid_history(handle, operation)
                .is_some()
        } else {
            self.session.document
                .update_solid_history_step(handle, operation)
                .is_some()
        };
        if !updated {
            return false;
        }
        let (isoline_counts, planar_isolines) = match self.session.document.get_entity(handle) {
            Some(EntityType::Surface(surface)) => (
                crate::entities::solid3d::surface_isoline_counts(surface),
                crate::entities::solid3d::surface_property_state(surface).isolines,
            ),
            _ => ([0; 2], false),
        };
        self.previews.solid_history_preview_wires.insert(
            handle,
            crate::scene::model::solid_model::grip_preview_wires(
                &body,
                handle,
                isoline_counts,
                planar_isolines,
            ),
        );
        true
    }

    fn transform_solid_history(&mut self, handle: Handle, transform: &EntityTransform) -> bool {
        let Some(mut operation) = self.session.document.solid_history_operation(handle).cloned() else {
            return false;
        };
        if !crate::scene::model::solid_history::transform_operation(&mut operation, transform) {
            return false;
        }
        if let EntityTransform::Translate(delta) = transform {
            self.record_solid_history_before(handle);
            let surface_data = match (&operation, self.session.document.get_entity(handle)) {
                (
                    document::objects::SolidHistoryOperation::Extrusion(value),
                    Some(EntityType::Surface(_)),
                ) => {
                    let Some(data) =
                        crate::scene::model::solid_history::extrusion_surface_data(value)
                    else {
                        return false;
                    };
                    Some(data)
                }
                _ => None,
            };
            if self
                .session.document
                .update_solid_history(handle, operation)
                .is_none()
            {
                return false;
            }
            if let (Some(data), Some(EntityType::Surface(entity))) =
                (surface_data, self.session.document.get_entity_mut(handle))
            {
                entity.surface_data = data;
            }
            self.translate_solid_geometry(handle, delta.to_array());
            return true;
        }
        self.rebuild_solid_history(handle, operation)
    }

    pub fn apply_solid_history_choice(&mut self, handle: Handle, field: &str, value: &str) -> bool {
        self.record_solid_history_before(handle);
        let mut created = false;
        if self.session.document.solid_history_graph(handle).is_none() {
            let create = match field {
                crate::scene::model::solid_history::PROP_HISTORY => {
                    if value.eq_ignore_ascii_case("Record") {
                        true
                    } else if value.eq_ignore_ascii_case("None") {
                        return false;
                    } else {
                        return false;
                    }
                }
                crate::scene::model::solid_history::PROP_SHOW_HISTORY
                    if self.session.document.header.show_solid_history.clamp(0, 2) == 1 =>
                {
                    if value.eq_ignore_ascii_case("Yes") {
                        true
                    } else if value.eq_ignore_ascii_case("No") {
                        return false;
                    } else {
                        return false;
                    }
                }
                _ => return false,
            };
            if create {
                if !matches!(
                    self.session.document.get_entity(handle),
                    Some(EntityType::Solid3D(_))
                ) {
                    return false;
                }
                self.restore_solid_models(&[handle]);
                let Some(body) = self.models.solid_models.get(&handle).cloned() else {
                    return false;
                };
                if self.session.is_recording_undo() {
                    let before = self.session.document.get_entity_arc(handle);
                    self.record_undo_before(handle, before);
                }
                if !self.create_solid_history(
                    handle,
                    crate::scene::model::solid_history::brep_op(&body),
                ) {
                    return false;
                }
                // A solid without a graph was displayed as History=None.
                // Preserve that object state before applying the requested
                // choice, independent of the drawing-wide SOLIDHIST setting.
                crate::scene::model::solid_history::apply_history_choice(
                    &mut self.session.document,
                    handle,
                    crate::scene::model::solid_history::PROP_HISTORY,
                    "None",
                );
                created = true;
            }
        }
        let applied = crate::scene::model::solid_history::apply_history_choice(
            &mut self.session.document,
            handle,
            field,
            value,
        );
        if created || applied {
            self.bump_entities(&[(handle, ChangeKind::Modified)]);
        }
        created || applied
    }

    fn apply_solid_history_grip(
        &mut self,
        handle: Handle,
        grip_id: usize,
        apply: GripApply,
    ) -> bool {
        let Some(mut operation) =
            crate::scene::model::solid_history::edit_operand(&self.session.document, handle)
                .or_else(|| self.session.document.solid_history_operation(handle).cloned())
        else {
            return false;
        };
        if grip_id == crate::scene::model::solid_history::GRIP_FILLET_RADIUS {
            let document::objects::SolidHistoryOperation::Fillet(value) = &mut operation else {
                return false;
            };
            let Some(radius) = value.radii.first().copied() else {
                return false;
            };
            self.restore_solid_models(&[handle]);
            let Some(definition) = self.models.solid_models.get(&handle).and_then(|body| {
                crate::scene::model::solid_history::fillet_radius_grip(body, radius)
            }) else {
                return false;
            };
            let Some(axis) = definition.axis else {
                return false;
            };
            let change = match apply {
                GripApply::Absolute(world) => (world - definition.world).dot(axis),
                GripApply::Translate(delta) => delta.dot(axis),
            };
            let radius = radius + change;
            if !radius.is_finite() || radius <= 1.0e-6 {
                return false;
            }
            value.radii.clear();
            value.radii.push(radius);
            return self.preview_solid_history(handle, operation);
        }
        if matches!(
            grip_id,
            crate::scene::model::solid_history::GRIP_CHAMFER_DISTANCE1
                | crate::scene::model::solid_history::GRIP_CHAMFER_DISTANCE2
        ) {
            let definitions = {
                let document::objects::SolidHistoryOperation::Chamfer(value) = &operation else {
                    return false;
                };
                crate::scene::model::solid_history::chamfer_distance_grips(
                    &self.session.document,
                    handle,
                    value,
                )
            };
            let Some(definition) = definitions.into_iter().find(|grip| grip.id == grip_id) else {
                return false;
            };
            let Some(axis) = definition.axis else {
                return false;
            };
            let change = match apply {
                GripApply::Absolute(world) => (world - definition.world).dot(axis),
                GripApply::Translate(delta) => delta.dot(axis),
            };
            let document::objects::SolidHistoryOperation::Chamfer(value) = &mut operation else {
                return false;
            };
            let distance = if grip_id == crate::scene::model::solid_history::GRIP_CHAMFER_DISTANCE1
            {
                &mut value.base_distance
            } else {
                &mut value.other_distance
            };
            *distance += change;
            if !distance.is_finite() || *distance <= 1.0e-6 {
                return false;
            }
            return self.preview_solid_history(handle, operation);
        }
        if !crate::scene::model::solid_history::apply_primitive_grip(&mut operation, grip_id, apply)
        {
            return false;
        }
        let Some(operation) = crate::scene::model::solid_history::operand_to_history(
            &self.session.document,
            handle,
            operation,
        ) else {
            return false;
        };
        self.preview_solid_history(handle, operation)
    }

    pub fn apply_solid_history_property(
        &mut self,
        handle: Handle,
        field: &str,
        value: &str,
    ) -> bool {
        let Some(mut operation) = crate::scene::model::solid_history::primitive_property_operation(
            &self.session.document,
            handle,
        ) else {
            return false;
        };
        if !crate::scene::model::solid_history::apply_primitive_property(
            &mut operation,
            field,
            value,
        ) {
            return false;
        }
        let Some(operation) = crate::scene::model::solid_history::operand_to_history(
            &self.session.document,
            handle,
            operation,
        ) else {
            return false;
        };
        self.rebuild_solid_history(handle, operation)
    }

    /// The modeler error code the reference reports when it refuses a sweep
    /// property edit (twist or scale along a path with a corner).
    pub fn solid_history_property_refusal(
        &self,
        handle: Handle,
        field: &str,
        value: &str,
    ) -> Option<u32> {
        let mut operation = crate::scene::model::solid_history::primitive_property_operation(
            &self.session.document,
            handle,
        )?;
        if !crate::scene::model::solid_history::apply_primitive_property(
            &mut operation,
            field,
            value,
        ) {
            return None;
        }
        let document::objects::SolidHistoryOperation::Sweep(record) = &operation else {
            return None;
        };
        ocs_solid::sweep_history_refusal(record)
            .map(crate::scene::model::sweep_model::sweep_refusal_code)
    }

    pub fn apply_solid_position_property(
        &mut self,
        handle: Handle,
        field: &str,
        value: &str,
        plane: crate::entities::transform::WorkingPlane,
    ) -> Option<bool> {
        let axis = match field {
            "s3d_px" | "rgn_px" | "bdy_px" | "srf_px" => 0,
            "s3d_py" | "rgn_py" | "bdy_py" | "srf_py" => 1,
            "s3d_pz" | "rgn_pz" | "bdy_pz" | "srf_pz" => 2,
            _ => return None,
        };
        let Ok(target) = value.trim().parse::<f64>() else {
            return Some(false);
        };
        if !target.is_finite() {
            return Some(false);
        }
        let Some(point) = self
            .session.document
            .get_entity(handle)
            .and_then(crate::entities::solid3d::point_of_reference)
        else {
            return Some(false);
        };
        let world = glam::DVec3::new(point.x, point.y, point.z);
        let mut local = plane.to_local(world);
        local[axis] = target;
        let delta = plane.to_world(local) - world;
        if delta.length_squared() <= f64::EPSILON {
            return Some(true);
        }
        self.transform_entities(&[handle], &EntityTransform::Translate(delta));
        Some(true)
    }

    pub fn translate_solid_geometry(&mut self, handle: Handle, delta: [f64; 3]) {
        if delta.iter().all(|value| value.abs() <= f64::EPSILON) {
            return;
        }
        let placement = ocs_solid::model::Placement { origin: delta, ..ocs_solid::model::Placement::IDENTITY };
        if let Some(body) = self.models.solid_models.get(&handle).cloned() {
            if let Ok(moved) = ocs_solid::model::placed(&body, &placement) {
                self.models.solid_models.insert(handle, moved);
            }
        }
        let Some(set) = self.models.meshes.get_mut(&handle) else {
            return;
        };
        let translate_split = |high: &mut [f32; 3], low: &mut [f32; 3]| {
            let absolute = [
                high[0] as f64 + low[0] as f64 + delta[0],
                high[1] as f64 + low[1] as f64 + delta[1],
                high[2] as f64 + low[2] as f64 + delta[2],
            ];
            *high = [absolute[0] as f32, absolute[1] as f32, absolute[2] as f32];
            *low = [
                (absolute[0] - high[0] as f64) as f32,
                (absolute[1] - high[1] as f64) as f32,
                (absolute[2] - high[2] as f64) as f32,
            ];
        };
        for lod in &mut set.lods {
            if lod.verts_low.len() != lod.verts.len() {
                lod.verts_low = vec![[0.0; 3]; lod.verts.len()];
            }
            for (high, low) in lod.verts.iter_mut().zip(lod.verts_low.iter_mut()) {
                translate_split(high, low);
            }
        }
        if set.edge_verts_low.len() != set.edge_verts.len() {
            set.edge_verts_low = vec![[0.0; 3]; set.edge_verts.len()].into();
        }
        for (high, low) in set.edge_verts.iter_mut().zip(set.edge_verts_low.iter_mut()) {
            translate_split(high, low);
        }
        for generator in &mut set.curved_gens {
            if let Some(source) = generator.source.transformed([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], delta) {
                generator.source = source;
            }
        }
        set.metrics.translate(delta);
        if let Some(snaps) = &mut set.brep_snaps {
            std::sync::Arc::make_mut(snaps).translate(delta);
        }
        set.recompute_aabb();
    }

    /// Where the text of a linear/aligned dimension is drawn now, when its
    /// effective DIMTMOVE is 0 (the dimension line moves with the text).
    fn dimension_text_drag_origin(&self, handle: Handle) -> Option<glam::DVec3> {
        let document = &self.session.document;
        let EntityType::Dimension(dim) = document.get_entity(handle)? else {
            return None;
        };
        if !matches!(
            &**dim,
            document::entities::Dimension::Linear(_) | document::entities::Dimension::Aligned(_)
        ) {
            return None;
        }
        let style = crate::entities::dimension::dimension_source_style(document, dim)
            .map(|style| crate::entities::dimension::resolved_dimension_style(style, dim, document));
        if style.as_ref().map(|style| style.dimtmove).unwrap_or(0) != 0 {
            return None;
        }
        // The multiplier the dimension is drawn with: 1 on the sheet,
        // whatever scale the sheet stores.
        let anno_scale = self.drawn_annotation_multiplier(handle);
        let p = crate::entities::dimension::dimension_text_grip_position(dim, document, anno_scale)?;
        Some(glam::DVec3::new(p.x, p.y, p.z))
    }

    /// Automatic dimension text stores no point (zero). Before its grip
    /// drags it, it gets the point it shows at, where its grip is drawn, so
    /// the drag moves it from there and not from the origin.
    fn give_automatic_dimension_text_its_point(
        &mut self,
        handle: Handle,
        grip_id: usize,
        apply: &GripApply,
    ) {
        if !matches!(apply, GripApply::Translate(_)) {
            return;
        }
        let anno_scale = self.drawn_annotation_multiplier(handle);
        let document = &self.session.document;
        let Some(EntityType::Dimension(dim)) = document.get_entity(handle) else {
            return;
        };
        let p = dim.base().text_middle_point;
        if grip_id != crate::entities::dimension::dimension_text_grip_id(dim)
            || p.x * p.x + p.y * p.y + p.z * p.z > 1e-16
        {
            return;
        }
        let Some(shown) =
            crate::entities::dimension::dimension_text_grip_position(dim, document, anno_scale)
        else {
            return;
        };
        if let Some(EntityType::Dimension(dim)) = self.session.document.get_entity_mut(handle) {
            dim.base_mut().text_middle_point = shown;
        }
    }

    pub fn apply_grip(&mut self, handle: Handle, grip_id: usize, apply: GripApply) {
        // Objects on a locked layer can't be grip-edited.
        if self.is_layer_locked(handle) {
            return;
        }
        // A table fill needs the drawing: a formula cell is a field.
        if grip_id == crate::entities::table::CELL_GRIP_FILL
            && matches!(self.session.document.get_entity(handle), Some(EntityType::Table(_)))
        {
            self.table_edit.table_fill_fields =
                crate::entities::table::apply_fill_grip(&mut self.session.document, handle, apply)
                    .map(|pairs| (handle, pairs));
            return;
        }
        if grip_id == GROUP_GRIP_ID {
            if let GripApply::Translate(delta) = apply {
                self.transform_entities(
                    &[handle],
                    &crate::entities::transform::EntityTransform::Translate(delta),
                );
            }
            return;
        }
        // The representation the grips were taken from: the sheet's for an
        // object on the sheet, whatever viewport is picked with it.
        let displayed_scale = self.drawn_annotation_scale_handle(handle);
        let whole_insert_before = (grip_id == 0)
            .then(|| self.session.document.get_entity(handle))
            .flatten()
            .and_then(|entity| match entity {
                EntityType::Insert(insert) => {
                    let contextual = crate::scene::annotative::entity_for_annotation_context(
                        &self.session.document,
                        entity,
                        displayed_scale,
                    );
                    let displayed_world = match contextual.as_ref() {
                        EntityType::Insert(displayed) => {
                            document::types::Matrix3::arbitrary_axis(displayed.normal)
                                * displayed.insert_point
                        }
                        _ => {
                            document::types::Matrix3::arbitrary_axis(insert.normal)
                                * insert.insert_point
                        }
                    };
                    let delta = match &apply {
                        GripApply::Absolute(target) => {
                            *target
                                - glam::DVec3::new(
                                    displayed_world.x,
                                    displayed_world.y,
                                    displayed_world.z,
                                )
                        }
                        GripApply::Translate(delta) => *delta,
                    };
                    Some((delta, insert.attributes.clone()))
                }
                _ => None,
            });
        // An INSERT-owned attribute may be painted from an annotation context
        // rather than from its base fields. Move both representations by the
        // displayed grip's delta so the text follows during the live preview.
        let context_move = self.session.document.get_entity(handle).and_then(|entity| {
            let EntityType::Insert(insert) = entity else {
                return None;
            };
            let attribute = insert.attributes.get(grip_id.checked_sub(1)?)?.clone();
            if attribute.flags.constant
                || attribute.lock_position
                || attribute.flags.locked_position
            {
                return None;
            }
            let mut displayed = attribute.clone();
            crate::scene::annotative::place_attribute_for_annotation_scale(
                &self.session.document,
                &mut displayed,
                displayed_scale,
            )
            .then(|| {
                let delta = match &apply {
                    GripApply::Absolute(target) => {
                        *target
                            - glam::DVec3::new(
                                displayed.insertion_point.x,
                                displayed.insertion_point.y,
                                displayed.insertion_point.z,
                            )
                    }
                    GripApply::Translate(delta) => *delta,
                };
                (attribute, delta)
            })
        });
        let apply = match (
            self.session.document.get_entity(handle),
            &whole_insert_before,
            &context_move,
        ) {
            (_, Some((delta, _)), _) => GripApply::Translate(*delta),
            (_, None, Some((_, delta))) => GripApply::Translate(*delta),
            (Some(EntityType::Insert(insert)), None, None) => {
                crate::entities::insert::unscale_attribute_grip(
                    insert,
                    self.display_settings.annotation_scale,
                    grip_id,
                    apply,
                )
            }
            _ => apply,
        };
        if self.apply_solid_history_grip(handle, grip_id, apply.clone()) {
            return;
        }
        // For Solid3D / Region / Body, record the old point_of_reference so we
        // can translate the pre-tessellated MeshModel by the same delta after
        // the grip is applied (the ACIS data itself is not modified).
        let old_por: Option<[f64; 3]> = self
            .session.document
            .get_entity(handle)
            .and_then(crate::entities::solid3d::point_of_reference)
            .map(|p| [p.x, p.y, p.z]);
        // A LEADER's final vertex is the end of its horizontal landing.
        // Remember its old position and linked MTEXT so the annotation can follow
        // when that grip stretches the landing.
        let leader_landing_before = self.session.document.get_entity(handle).and_then(|entity| {
            let EntityType::Leader(leader) = entity else {
                return None;
            };

            let n = leader.vertices.len();
            if n < 3 || (grip_id != n - 1 && grip_id != n - 2) || leader.annotation_handle.is_null()
            {
                return None;
            }

            let point = leader.vertices.last()?;

            Some((
                leader.annotation_handle,
                glam::DVec3::new(point.x, point.y, point.z),
            ))
        });
        // DIMTMOVE 0: the dimension line follows its dragged text (one middle
        // grip, as in the reference CAD). Read the displayed text point first:
        // automatic text has no stored point to measure the drag from.
        let dim_line_follow = (grip_id == 3)
            .then(|| self.dimension_text_drag_origin(handle))
            .flatten();
        self.give_automatic_dimension_text_its_point(handle, grip_id, &apply);
        let table_before = match self.session.document.get_entity(handle) {
            Some(EntityType::Table(table)) => Some(table.clone()),
            _ => None,
        };
        // The grips of a text in columns stand on those it takes.
        let drawn_columns = match self.session.document.get_entity(handle) {
            Some(EntityType::MText(text)) => {
                crate::entities::mtext::with_drawn_columns(text, &self.session.document)
            }
            _ => None,
        };
        let settles = matches!(self.session.document.get_entity(handle),
            Some(EntityType::MultiLeader(leader))
                if crate::entities::multileader::grip_moves_the_text(leader, grip_id));
        let came = crate::entities::multileader_block::approach(&self.session.document, handle);
        // An underlay's page-corner grip scales it by its page frame.
        let underlay_page = (grip_id >= crate::entities::underlay::CORNER_GRIP_BASE)
            .then(|| match self.session.document.get_entity(handle) {
                Some(EntityType::Underlay(underlay)) => {
                    crate::entities::underlay::page_quad(underlay, &self.session.document)
                }
                _ => None,
            })
            .flatten();
        if let (Some(quad), Some(EntityType::Underlay(underlay))) =
            (underlay_page, self.session.document.get_entity_mut(handle))
        {
            crate::entities::underlay::apply_corner_grip(underlay, quad, grip_id, apply);
        } else if let Some(entity) = self.session.document.get_entity_mut(handle) {
            if let (Some(drawn), EntityType::MText(text)) = (drawn_columns, &mut *entity) {
                **text = drawn;
            }
            crate::entities::dispatch::apply_grip(entity, grip_id, apply);
            if let (Some(old_text), EntityType::Dimension(dim)) = (dim_line_follow, entity) {
                let new_text = dim.base().text_middle_point;
                crate::entities::dimension::keep_dimension_line_with_text(
                    dim,
                    old_text,
                    glam::DVec3::new(new_text.x, new_text.y, new_text.z),
                );
            }
        }
        if settles {
            crate::entities::multileader_text::settle_in(&mut self.session.document, handle);
        }
        crate::entities::multileader_block::meet_from(&mut self.session.document, handle, came);
        // A table's grips stop at its text.
        if let Some(before) = table_before {
            if let Some(EntityType::Table(dragged)) = self.session.document.get_entity(handle) {
                let mut held = dragged.clone();
                crate::entities::table::keep_grip_off_text(
                    &before,
                    &mut held,
                    grip_id,
                    crate::entities::table::prop_cell_range(),
                    &self.session.document,
                );
                if let Some(EntityType::Table(table)) = self.session.document.get_entity_mut(handle)
                {
                    *table = held;
                }
            }
        }
        if let Some((attribute, delta)) = context_move {
            crate::scene::annotative::translate_insert_attribute_contexts(
                &mut self.session.document,
                &attribute,
                delta,
            );
        }
        if let Some((delta, attributes)) = whole_insert_before {
            if crate::scene::annotative::translate_annotation_contexts(
                &mut self.session.document,
                handle,
                delta,
            ) {
                self.session.poison_undo_recording();
            }
            for attribute in &attributes {
                crate::scene::annotative::translate_insert_attribute_contexts(
                    &mut self.session.document,
                    attribute,
                    delta,
                );
            }
        }
        self.sync_diameter_association_angle(handle);
        if let Some((annotation_handle, old_landing)) = leader_landing_before {
            let new_landing = self.session.document.get_entity(handle).and_then(|entity| {
                let EntityType::Leader(leader) = entity else {
                    return None;
                };

                let point = leader.vertices.last()?;
                Some(glam::DVec3::new(point.x, point.y, point.z))
            });

            if let Some(new_landing) = new_landing {
                let delta = new_landing - old_landing;

                if delta.length_squared() > 1.0e-20 {
                    if self.session.is_recording_undo() {
                        if let Some(before) = self.session.document.get_entity_arc(annotation_handle) {
                            self.record_undo_before(annotation_handle, Some(before));
                        }
                    }

                    if let Some(annotation) = self.session.document.get_entity_mut(annotation_handle) {
                        crate::entities::dispatch::apply_transform(
                            annotation,
                            &crate::entities::transform::EntityTransform::Translate(delta),
                        );
                    }

                    if self.sync_displayed_annotation_context(annotation_handle) {
                        self.session.poison_undo_recording();
                    }
                    self.bump_entities(&[(annotation_handle, crate::scene::ChangeKind::Modified)]);
                }
            }
        }
        // INSERT grips handle their own per-scale contexts above (grip 0
        // translates every BlkRef context; attribute grips leave the insert's
        // BlkRef contexts untouched). Syncing from the base insert here would
        // overwrite the displayed scale's placement and scale with the default
        // representation.
        if !matches!(self.session.document.get_entity(handle), Some(EntityType::Insert(_)))
            && self.sync_displayed_annotation_context(handle)
        {
            self.session.poison_undo_recording();
        }
        // A dimension loaded from a file renders through its baked *D block;
        // the grip only moved a definition point, so the baked graphics are
        // stale — drop them so tessellation falls back to the live geometry
        // and the next save re-bakes (no-op for non-dimensions). (#398)
        self.invalidate_dim_block_recorded(handle);

        // Translate MeshModel vertices by the same delta the grip applied.
        if let Some(old) = old_por {
            let new_por: Option<[f64; 3]> = self
                .session.document
                .get_entity(handle)
                .and_then(crate::entities::solid3d::point_of_reference)
                .map(|p| [p.x, p.y, p.z]);
            if let Some(new) = new_por {
                let delta = [new[0] - old[0], new[1] - old[1], new[2] - old[2]];
                let moved_history = self.transform_solid_history(
                    handle,
                    &EntityTransform::Translate(glam::DVec3::from_array(delta)),
                );
                if !moved_history {
                    self.translate_solid_geometry(handle, delta);
                }
            }
        }

        // Rebuild GPU hatch/solid model when a boundary vertex or corner moves.
        match self.session.document.get_entity(handle) {
            Some(EntityType::Hatch(dxf)) => {
                let color = convert::tess_util::aci_to_rgba(&dxf.common.color);
                if let Some(model) = Self::hatch_model_from_dxf(dxf, color) {
                    self.models.hatches.insert(handle, model);
                } else {
                    self.models.hatches.remove(&handle);
                }
            }
            Some(EntityType::Solid(solid)) => {
                let color = convert::tess_util::aci_to_rgba(&solid.common.color);
                self.models.hatches
                    .insert(handle, Self::solid_hatch_model(solid, color));
            }
            _ => {}
        }
        // The grip-drag caller refreshes changed resident meshes per move.
        // Raster images, OLE frames and PDF underlays keep a derived ImageModel
        // with their textured quad geometry. A grip edit mutates the entity directly,
        // so rebuild that cache as well or only the wire frame follows the grip.
        let image_bearing = self.session.document.get_entity(handle).is_some_and(|entity| {
            matches!(
                entity,
                EntityType::RasterImage(_) | EntityType::Ole2Frame(_) | EntityType::Underlay(_)
            )
        });

        // A vertex of an image's clip boundary changes only what is cut out
        // of the picture shown: its pixels stay, so no move reads the file
        // again, and the lists in view take the new cut as they are.
        let reclipped = match self.session.document.get_entity(handle) {
            Some(EntityType::RasterImage(img))
                if grip_id >= crate::entities::raster_image::CLIP_GRIP_BASE =>
            {
                self.models.images.get(&handle).map(|shown| shown.reclipped(img))
            }
            _ => None,
        };
        if let Some(model) = reclipped {
            self.models.images.insert(handle, model);
            self.patch_image_caches(self.epochs.geometry_epoch, &[handle]);
            self.note_clip_edit(handle, grip_id);
        } else if image_bearing {
            let model = self
                .session.document
                .get_entity(handle)
                .and_then(|entity| self.image_seed_for(entity));

            self.models.images.remove(&handle);

            if let Some(model) = model {
                self.models.images.insert(handle, model);
            }
        }
        // A grip edit can move geometry used as the boundary of an associative hatch.
        // The source entity has already been mutated above, so rebuild any dependent
        // hatch from the live document geometry immediately.
        let source_change = [(handle, ChangeKind::Modified)];
        let hatch_changes = self.refresh_associative_hatches(&source_change);

        if !hatch_changes.is_empty() {
            self.bump_entities(&hatch_changes);
        }
    }

    /// A Properties edit of INSERT Position moves the inline ATTRIB fields in
    /// `apply_geom_prop`; move their per-scale drawing positions by that same
    /// world-space displacement before the resident wires are rebuilt.
    pub fn carry_insert_attribute_contexts_after_position_edit(
        &mut self,
        handle: Handle,
        before: &document::entities::Insert,
    ) {
        let Some(EntityType::Insert(after)) = self.session.document.get_entity(handle) else {
            return;
        };
        let old_world =
            document::types::Matrix3::arbitrary_axis(before.normal) * before.insert_point;
        let new_world = document::types::Matrix3::arbitrary_axis(after.normal) * after.insert_point;
        let movement = new_world - old_world;
        let delta = glam::DVec3::new(movement.x, movement.y, movement.z);
        if delta.length_squared() <= 1.0e-24 {
            return;
        }
        if self.session.is_recording_undo() {
            let context_objects = self
                .session.document
                .get_entity(handle)
                .map(|entity| {
                    crate::scene::annotative::annotation_context_objects_for_entity(
                        &self.session.document,
                        entity,
                    )
                })
                .unwrap_or_default();
            for (object_handle, object) in context_objects {
                self.session.record_undo_object_before(object_handle, Some(object));
            }
        }
        for attribute in &before.attributes {
            crate::scene::annotative::translate_insert_attribute_contexts(
                &mut self.session.document,
                attribute,
                delta,
            );
        }
    }
}

#[cfg(test)]
mod leader_annotation_reactor_tests {
    use super::*;

    fn add_pair(scene: &mut Scene) -> (Handle, Handle) {
        let leader = scene.add_entity(EntityType::Leader(Box::new(document::entities::Leader::default())));
        let annotation = scene.add_entity(EntityType::MText(Box::new(
            document::entities::MText::with_value(
                "note",
                document::types::Vector3::new(10.0, 5.0, 0.0),
            ),
        )));
        (leader, annotation)
    }

    #[test]
    fn linking_adds_annotation_reactor_exactly_once() {
        let mut scene = Scene::new();
        let (leader, annotation) = add_pair(&mut scene);
        assert!(scene.link_leader_annotation(leader, annotation));
        assert!(scene.link_leader_annotation(leader, annotation));

        let Some(EntityType::Leader(value)) = scene.session.document.get_entity(leader) else {
            panic!("leader missing");
        };
        assert_eq!(value.annotation_handle, annotation);
        let reactors = &scene
            .session.document
            .get_entity(annotation)
            .unwrap()
            .common()
            .reactors;
        assert_eq!(reactors.iter().filter(|&&h| h == leader).count(), 1);
    }

    #[test]
    fn copy_pair_remaps_annotation_reactor() {
        let mut scene = Scene::new();
        let (leader, annotation) = add_pair(&mut scene);
        assert!(scene.link_leader_annotation(leader, annotation));
        let copies = scene.copy_entities(
            &[leader, annotation],
            &EntityTransform::Translate(glam::DVec3::new(20.0, 0.0, 0.0)),
        );
        assert_eq!(copies.len(), 2);
        assert_ne!(copies[0], leader);
        assert_ne!(copies[1], annotation);
        let Some(EntityType::Leader(value)) = scene.session.document.get_entity(copies[0]) else {
            panic!("copied leader missing");
        };
        assert_eq!(value.annotation_handle, copies[1]);
        let reactors = &scene
            .session.document
            .get_entity(copies[1])
            .unwrap()
            .common()
            .reactors;
        assert_eq!(reactors.iter().filter(|&&h| h == copies[0]).count(), 1);
        assert!(!reactors.contains(&leader));
        assert!(scene
            .session.document
            .get_entity(annotation)
            .unwrap()
            .common()
            .reactors
            .contains(&leader));
    }

    #[test]
    fn linking_new_pair_preserves_absent_undo_before_images() {
        let mut scene = Scene::new();
        scene.begin_undo_recording();
        let (leader, annotation) = add_pair(&mut scene);
        assert!(scene.link_leader_annotation(leader, annotation));
        let recording = scene.session.take_undo_recording().unwrap();
        assert!(matches!(recording.before.get(&leader), Some(None)));
        assert!(matches!(recording.before.get(&annotation), Some(None)));
        assert!(scene
            .session.document
            .get_entity(annotation)
            .unwrap()
            .common()
            .reactors
            .contains(&leader));
    }
}

#[cfg(test)]
mod mirror_text_tests {
    use super::*;
    use glam::DVec3;

    fn mirror(p2: DVec3) -> EntityTransform {
        EntityTransform::Mirror {
            p1: DVec3::ZERO,
            p2,
            working_normal: DVec3::Z,
        }
    }

    fn text(scene: &mut Scene, rotation_deg: f64) -> Handle {
        let mut t = document::entities::Text::new();
        t.value = "ABC".to_string();
        t.rotation = rotation_deg.to_radians();
        scene.session.document.add_entity(EntityType::Text(Box::new(t))).unwrap()
    }

    fn orient(scene: &Scene, handle: Handle) -> (f64, i16) {
        match scene.session.document.get_entity(handle) {
            Some(EntityType::Text(t)) => (t.rotation.to_degrees(), t.generation_flags),
            other => panic!("expected a text, got {other:?}"),
        }
    }

    /// MIRRTEXT on: rotation and group 71 as AutoCAD writes them, for a
    /// vertical, horizontal and sloped axis through the origin.
    #[test]
    fn mirrtext_on_matches_autocad() {
        let cases = [
            (DVec3::Y, 0.0, 0.0),
            (DVec3::Y, 30.0, 330.0),
            (DVec3::X, 0.0, 180.0),
            (DVec3::X, 30.0, 150.0),
            (DVec3::new(1.0, 1.0, 0.0), 0.0, 270.0),
            (DVec3::new(2.0, 1.0, 0.0), 90.0, 143.130),
        ];
        for (axis, rotation, expected) in cases {
            let mut scene = Scene::new();
            scene.session.document.header.mirror_text = true;
            let moved = text(&mut scene, rotation);
            scene.transform_entities(&[moved], &mirror(axis));
            let source = text(&mut scene, rotation);
            let copy = scene.copy_entities(&[source], &mirror(axis))[0];
            for handle in [moved, copy] {
                let (got, flags) = orient(&scene, handle);
                assert!(
                    (got - expected).abs() < 1e-3,
                    "rot {rotation} about {axis:?}: got {got}, AutoCAD {expected}"
                );
                assert_eq!(
                    flags, 2,
                    "rot {rotation} about {axis:?}: only backward is set"
                );
            }
        }
    }

    /// What a level text draws: left, bottom, right and top.
    fn ink_box(t: &document::entities::Text, scene: &Scene) -> [f64; 4] {
        let document = &scene.session.document;
        let line = crate::entities::text::text_run_placement_at_scale(t, document, 1.0);
        // A turned text goes back along its line and down from it.
        let turn = (line.rotation as f64).cos().signum();
        let along = turn * f64::from(line.width_factor.signum());
        let [left, bottom, right, top] = line.line.ink.map(f64::from);
        let [x, y] = line.origin;
        let (a, b) = (x + along * left, x + along * right);
        let (c, d) = (y + turn * bottom, y + turn * top);
        [a.min(b), c.min(d), a.max(b), c.max(d)]
    }

    /// The text `source` is mirrored into about `axis` with MIRRTEXT off.
    fn mirrored(
        source: document::entities::Text,
        axis: DVec3,
    ) -> (Scene, document::entities::Text) {
        let mut scene = Scene::new();
        scene.session.document.header.mirror_text = false;
        let source = scene.session.document.add_entity(EntityType::Text(Box::new(source))).unwrap();
        let copy = scene.copy_entities(&[source], &mirror(axis))[0];
        let Some(EntityType::Text(copy)) = scene.session.document.get_entity(copy) else {
            panic!("expected a text");
        };
        let copy = copy.clone();
        (scene, *copy)
    }

    fn assert_near(got: [f64; 4], want: [f64; 4], case: &str) {
        let near = got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-4);
        assert!(near, "{case}: got {got:?}, want {want:?}");
    }

    /// MIRRTEXT off: a text reads as it did, its ink in the mirror image of its
    /// box, whichever point it is justified by. A backward one runs the other
    /// way from its start and an upside down one hangs from it. (Measured.)
    #[test]
    fn mirrtext_off_keeps_a_text_in_its_mirrored_box() {
        use document::entities::{TextHorizontalAlignment as HA, TextVerticalAlignment as VA};
        let justifications = [
            (HA::Left, VA::Baseline),
            (HA::Left, VA::Top),
            (HA::Center, VA::Baseline),
            (HA::Center, VA::Middle),
            (HA::Right, VA::Bottom),
            (HA::Middle, VA::Baseline),
        ];
        for (horizontal, vertical) in justifications {
            for (axis, flags) in [DVec3::Y, DVec3::X].into_iter().flat_map(|a| [0, 2, 4, 6].map(|f| (a, f))) {
                let mut t = document::entities::Text::new();
                t.value = "Ag C".to_string();
                t.insertion_point = document::types::Vector3::new(10.0, 5.0, 0.0);
                if (horizontal, vertical) != (HA::Left, VA::Baseline) {
                    t.alignment_point = Some(t.insertion_point);
                }
                (t.horizontal_alignment, t.vertical_alignment) = (horizontal, vertical);
                t.generation_flags = flags;
                let (scene, copy) = mirrored(t.clone(), axis);
                let [left, bottom, right, top] = ink_box(&t, &scene);
                let want = match axis {
                    DVec3::Y => [-right, bottom, -left, top],
                    _ => [left, -top, right, -bottom],
                };
                let case = format!("{horizontal:?} {vertical:?}, flags {flags}, about {axis:?}");
                assert_near(ink_box(&copy, &scene), want, &case);
                assert!(copy.rotation.sin().abs() < 1e-9 && copy.rotation.cos() > 0.0, "{case}");
                assert_eq!(copy.generation_flags, flags, "{case}");
            }
        }
    }

    /// The two ends of a text that runs between two points, or ends at one,
    /// change places when it turns back to be read (measured).
    #[test]
    fn mirrtext_off_swaps_the_ends_of_a_text() {
        use document::entities::TextHorizontalAlignment as HA;
        for horizontal in [HA::Right, HA::Aligned, HA::Fit] {
            let mut t = document::entities::Text::new();
            t.value = "ABC".to_string();
            t.insertion_point = document::types::Vector3::new(40.0, 20.0, 0.0);
            t.alignment_point = Some(document::types::Vector3::new(70.0, 20.0, 0.0));
            t.horizontal_alignment = horizontal;
            let start = {
                let scene = Scene::new();
                let line = crate::entities::text::text_run_placement_at_scale(&t, &scene.session.document, 1.0);
                line.origin
            };
            let (_, copy) = mirrored(t, DVec3::Y);
            let end = copy.alignment_point.expect("its second point");
            let ends = [copy.insertion_point.x, copy.insertion_point.y, end.x, end.y];
            assert_near(ends, [-70.0, 20.0, -start[0], 20.0], &format!("{horizontal:?}"));
        }
    }

    /// A text that is read upside down goes on so, and a paragraph and a leader
    /// with a text do as a line of text does (measured).
    #[test]
    fn mirrtext_off_keeps_a_text_as_upright_as_it_was() {
        for (rotation, axis, want) in [
            (120.0, DVec3::Y, 240.0),
            (120.0, DVec3::X, 240.0),
            (91.0, DVec3::X, 269.0),
            (90.0, DVec3::X, 90.0),
            (180.0, DVec3::Y, 180.0),
            (30.0, DVec3::Y, 330.0),
        ] {
            let mut t = document::entities::Text::new();
            t.value = "ABC".to_string();
            t.rotation = f64::to_radians(rotation);
            let (_, copy) = mirrored(t, axis);
            let got = copy.rotation.to_degrees().rem_euclid(360.0);
            assert!((got - want).abs() < 1e-6, "{rotation} about {axis:?}: {got}");

            let mut scene = Scene::new();
            scene.session.document.header.mirror_text = false;
            let mut paragraph = document::entities::MText::with_value("ABC", Default::default());
            paragraph.rotation = f64::to_radians(rotation);
            let paragraph = scene
                .session
                .document
                .add_entity(EntityType::MText(Box::new(paragraph)))
                .unwrap();
            let mut leader = document::entities::Leader::default();
            let (sin, cos) = f64::to_radians(rotation).sin_cos();
            leader.horizontal_direction = document::types::Vector3::new(cos, sin, 0.0);
            leader.annotation_handle = paragraph;
            let leader = scene.session.document.add_entity(EntityType::Leader(Box::new(leader))).unwrap();
            scene.transform_entities(&[paragraph, leader], &mirror(axis));
            let got = match scene.session.document.get_entity(paragraph) {
                Some(EntityType::MText(m)) => m.rotation.to_degrees().rem_euclid(360.0),
                _ => panic!("expected a paragraph"),
            };
            assert!((got - want).abs() < 1e-6, "paragraph {rotation} about {axis:?}: {got}");
            let got = match scene.session.document.get_entity(leader) {
                Some(EntityType::Leader(l)) => {
                    let along = l.horizontal_direction;
                    along.y.atan2(along.x).to_degrees().rem_euclid(360.0)
                }
                _ => panic!("expected a leader"),
            };
            assert!((got - want).abs() < 1e-6, "leader {rotation} about {axis:?}: {got}");
        }
    }

    /// A paragraph in an attribute is what the attribute shows: it is kept
    /// readable as one of its own.
    #[test]
    fn mirrtext_off_turns_the_paragraph_of_an_attribute() {
        use document::entities::attribute_definition::MTextFlag;
        use document::entities::AttachmentPoint;
        let mut a = document::entities::AttributeEntity::new("NOTE".into(), "A\\PB".into());
        a.is_multiline = true;
        a.mtext_flag = MTextFlag::MultiLine;
        let at = document::types::Vector3::new(10.0, 5.0, 0.0);
        a.insertion_point = at;
        a.embedded_mtext = Some(Box::new(document::entities::MText::with_value("A\\PB", at)));
        let mut scene = Scene::new();
        scene.session.document.header.mirror_text = false;
        let source = scene.session.document.add_entity(EntityType::AttributeEntity(Box::new(a))).unwrap();
        let copy = scene.copy_entities(&[source], &mirror(DVec3::Y))[0];
        let Some(EntityType::AttributeEntity(a)) = scene.session.document.get_entity(copy) else {
            panic!("expected an attribute");
        };
        let m = a.embedded_mtext.as_ref().expect("its paragraph");
        assert_eq!(m.attachment_point, AttachmentPoint::TopRight);
        assert!((m.insertion_point.x + 10.0).abs() < 1e-9);
        for rotation in [a.rotation, m.rotation] {
            assert!(rotation.sin().abs() < 1e-9 && rotation.cos() > 0.0, "{rotation}");
        }
    }
}

#[cfg(test)]
mod define_transformed_block_xdict_tests {
    use super::*;

    /// No extension dictionary may be referenced by more than one entity.
    fn assert_no_shared_xdicts(doc: &document::Document) {
        use std::collections::HashMap;
        let mut owners: HashMap<document::Handle, usize> = HashMap::new();
        for entity in doc.entities() {
            if let Some(xd) = entity.common().xdictionary_handle {
                if !xd.is_null() {
                    *owners.entry(xd).or_default() += 1;
                }
            }
        }
        let shared: Vec<_> = owners
            .iter()
            .filter(|(_, &n)| n > 1)
            .map(|(h, n)| format!("{h:?} x{n}"))
            .collect();
        assert!(
            shared.is_empty(),
            "shared extension dictionaries: {}",
            shared.join(", ")
        );
    }

    #[test]
    fn clone_block_is_flagged_anonymous() {
        let mut scene = Scene::new();
        let line = scene
            .session.document
            .add_entity(document::EntityType::Line(document::entities::Line::new()))
            .unwrap();
        let subs = vec![scene.session.document.get_entity(line).unwrap().clone()];
        let name = scene
            .session
            .define_transformed_block(
                &subs,
                &crate::entities::transform::EntityTransform::Translate(glam::DVec3::ZERO),
            )
            .expect("clone block must be created");
        let record = scene.session.document.block_records.get(&name).unwrap();
        assert!(record.flags.anonymous);
    }

    /// Cloned sub-entities must not share the source's extension dictionary.
    /// `define_transformed_block` clones each sub wholesale; without clearing
    /// `xdictionary_handle` the clone claims the source's dictionary and
    /// file validation reports "Extension dictionary <H> Cannot access".
    #[test]
    fn cloned_subs_do_not_share_source_xdict() {
        let mut scene = Scene::new();

        let dict_handle = scene.session.document.allocate_handle();
        let mut dict = document::objects::Dictionary::new();
        dict.handle = dict_handle;
        scene
            .session.document
            .objects
            .insert(dict_handle, document::objects::ObjectType::Dictionary(dict));

        let mut br = document::tables::BlockRecord::new("SRC");
        br.handle = scene.session.document.allocate_handle();
        scene.session.document.block_records.add(br).unwrap();
        let mut line = document::entities::Line::new();
        line.common.xdictionary_handle = Some(dict_handle);
        let src_handle = scene
            .session.document
            .add_entity(document::EntityType::Line(line))
            .unwrap();
        scene
            .session.document
            .block_records
            .get_mut("SRC")
            .unwrap()
            .entity_handles
            .push(src_handle);

        let subs = vec![scene.session.document.get_entity(src_handle).unwrap().clone()];
        let name = scene
            .session
            .define_transformed_block(
                &subs,
                &crate::entities::transform::EntityTransform::Translate(glam::DVec3::ZERO),
            )
            .expect("clone block must be created");
        assert!(
            name.starts_with("*D"),
            "anonymous block expected, got {name}"
        );

        assert_no_shared_xdicts(&scene.session.document);
        // Source keeps its dictionary.
        match scene.session.document.get_entity(src_handle) {
            Some(e) => assert_eq!(
                e.common().xdictionary_handle,
                Some(dict_handle),
                "the source must keep its own dictionary"
            ),
            None => panic!("source entity missing"),
        }
        // Clones carry none.
        let owned = scene
            .session.document
            .block_records
            .get(&name)
            .unwrap()
            .entity_handles
            .clone();
        assert!(!owned.is_empty(), "clone block should own sub-entities");
        for h in &owned {
            match scene.session.document.get_entity(*h) {
                Some(e) => assert!(
                    e.common().xdictionary_handle.is_none(),
                    "cloned child {h:?} must not carry an extension dictionary"
                ),
                None => panic!("cloned child {h:?} missing"),
            }
        }
    }
}

#[cfg(test)]
mod add_entity_clone_xdict_tests {
    use super::*;

    /// A cross-document copy must not carry the source's extension dictionary:
    /// the target document does not own that object, so sharing it leaves a
    /// dangling reference. An extension dictionary is exclusively owned, and a
    /// second claimant fails file validation with
    /// "Extension dictionary <H> Cannot access".
    #[test]
    fn exported_clone_does_not_share_source_xdict() {
        let mut source = Scene::new();

        let dict_handle = source.session.document.allocate_handle();
        let mut dict = document::objects::Dictionary::new();
        dict.handle = dict_handle;
        source
            .session.document
            .objects
            .insert(dict_handle, document::objects::ObjectType::Dictionary(dict));

        let mut line = document::entities::Line::new();
        line.common.xdictionary_handle = Some(dict_handle);
        let src_handle = source
            .session.document
            .add_entity(document::EntityType::Line(line))
            .unwrap();

        let cloned = source.session.document.get_entity(src_handle).unwrap().clone();
        let mut target = Scene::new();
        let new_handle = target.add_entity_clone(cloned);
        assert!(!new_handle.is_null(), "clone must be added");

        // Source keeps its dictionary.
        match source.session.document.get_entity(src_handle) {
            Some(e) => assert_eq!(
                e.common().xdictionary_handle,
                Some(dict_handle),
                "the source must keep its own dictionary"
            ),
            None => panic!("source entity missing"),
        }
        // The copy carries none.
        match target.session.document.get_entity(new_handle) {
            Some(e) => assert!(
                e.common().xdictionary_handle.is_none(),
                "exported clone must not carry an extension dictionary"
            ),
            None => panic!("exported clone missing"),
        }
    }
}

#[cfg(test)]
mod copy_entities_xdict_tests {
    use super::*;
    use crate::entities::transform::EntityTransform;
    use document::objects::{
        Dictionary, ObjectType, ProxyObjectReference, ProxyReferenceKind, XRecord, XRecordValue,
    };
    use glam::DVec3;

    /// Line with an extension-dictionary tree:
    /// root { SUB -> sub { DEEP -> deep }, REC -> rec("CLONE_ME") };
    /// root owner and reactors both name the source entity.
    #[allow(clippy::type_complexity)]
    fn scene_with_xdict_tree() -> (
        Scene,
        document::Handle,
        document::Handle,
        document::Handle,
        document::Handle,
        document::Handle,
    ) {
        let mut scene = Scene::new();
        let root_h = scene.session.document.allocate_handle();
        let sub_h = scene.session.document.allocate_handle();
        let deep_h = scene.session.document.allocate_handle();
        let rec_h = scene.session.document.allocate_handle();

        let mut deep = XRecord::named("DEEP");
        deep.handle = deep_h;
        deep.owner = sub_h;
        deep.add_string(1, "DEEP_VALUE");
        let mut sub = Dictionary::new();
        sub.handle = sub_h;
        sub.owner = root_h;
        sub.add_entry("DEEP", deep_h);
        let mut rec = XRecord::named("REC");
        rec.handle = rec_h;
        rec.owner = root_h;
        rec.add_string(1, "CLONE_ME");
        let mut root = Dictionary::new();
        root.handle = root_h;
        root.add_entry("SUB", sub_h);
        root.add_entry("REC", rec_h);

        scene
            .session.document
            .objects
            .insert(root_h, ObjectType::Dictionary(root));
        scene
            .session.document
            .objects
            .insert(sub_h, ObjectType::Dictionary(sub));
        scene
            .session.document
            .objects
            .insert(deep_h, ObjectType::XRecord(deep));
        scene
            .session.document
            .objects
            .insert(rec_h, ObjectType::XRecord(rec));

        let mut line = document::entities::Line::new();
        line.common.xdictionary_handle = Some(root_h);
        let src = scene
            .session.document
            .add_entity(document::EntityType::Line(line))
            .expect("add source entity");
        if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&root_h) {
            d.owner = src;
            d.reactors.push(src);
        }
        (scene, src, root_h, sub_h, deep_h, rec_h)
    }

    /// Every object reachable from `root` through dictionary entries and
    /// xdictionary links (cycle-safe).
    fn tree_handles(doc: &document::Document, root: document::Handle) -> Vec<document::Handle> {
        let mut out = Vec::new();
        let mut stack = vec![root];
        let mut seen = std::collections::BTreeSet::new();
        while let Some(h) = stack.pop() {
            if !seen.insert(h) {
                continue;
            }
            out.push(h);
            match doc.objects.get(&h) {
                Some(ObjectType::Dictionary(d)) => {
                    for (_, c) in &d.entries {
                        stack.push(*c);
                    }
                    if let Some(xd) = d.xdictionary_handle {
                        stack.push(xd);
                    }
                }
                Some(ObjectType::XRecord(x)) => {
                    if let Some(xd) = x.xdictionary_handle {
                        stack.push(xd);
                    }
                }
                _ => {}
            }
        }
        out.sort_unstable();
        out
    }

    /// Byte-for-byte image of a tree for source-unchanged assertions.
    fn tree_image(
        doc: &document::Document,
        root: document::Handle,
    ) -> Vec<(document::Handle, ObjectType)> {
        tree_handles(doc, root)
            .into_iter()
            .map(|h| (h, doc.objects.get(&h).expect("tree object").clone()))
            .collect()
    }

    #[test]
    fn copy_deep_clones_extension_dictionary_tree() {
        let (mut scene, src, root, _sub, _deep, rec) = scene_with_xdict_tree();
        let before = tree_image(&scene.session.document, root);

        let copies = scene.copy_entities(&[src], &EntityTransform::Translate(DVec3::ZERO));
        assert_eq!(copies.len(), 1);
        let copy = copies[0];
        assert!(!copy.is_null() && copy != src);

        let copy_root = scene
            .session.document
            .get_entity(copy)
            .expect("copy entity")
            .common()
            .xdictionary_handle
            .expect("copy must own a deep-cloned extension dictionary");
        assert_ne!(copy_root, root, "copy must not claim the source's root");

        // Structure mirrors the source shape on fresh handles.
        let copy_tree = tree_handles(&scene.session.document, copy_root);
        assert_eq!(
            copy_tree.len(),
            4,
            "cloned tree must mirror the source: {copy_tree:?}"
        );
        for h in &copy_tree {
            assert!(
                !tree_handles(&scene.session.document, root).contains(h),
                "clone must not reuse source handles"
            );
        }

        // Root wiring: owner and reactor rewritten to the copy.
        let ObjectType::Dictionary(copy_root_obj) = scene
            .session.document
            .objects
            .get(&copy_root)
            .expect("copy root object")
        else {
            panic!("copy root must be a dictionary");
        };
        assert_eq!(
            copy_root_obj.owner, copy,
            "cloned root must be owned by the copy"
        );
        assert_eq!(
            copy_root_obj.reactors,
            vec![copy],
            "reactor naming the source must be rewritten to the copy"
        );

        // Children resolve by key with preserved content.
        let sub_h = copy_root_obj.get("SUB").expect("SUB entry on copy");
        let copy_rec = copy_root_obj.get("REC").expect("REC entry on copy");
        let ObjectType::Dictionary(sub_obj) =
            scene.session.document.objects.get(&sub_h).expect("copy sub object")
        else {
            panic!("copy SUB must be a dictionary");
        };
        assert_eq!(
            sub_obj.owner, copy_root,
            "nested owner must point at the cloned parent"
        );
        let deep_h = sub_obj.get("DEEP").expect("DEEP entry on copy");
        let ObjectType::XRecord(deep_obj) = scene
            .session.document
            .objects
            .get(&deep_h)
            .expect("copy deep object")
        else {
            panic!("copy DEEP must be an XRecord");
        };
        assert_eq!(deep_obj.name, "DEEP");
        let ObjectType::XRecord(copy_rec_obj) = scene
            .session.document
            .objects
            .get(&copy_rec)
            .expect("copy REC object")
        else {
            panic!("copy REC must be an XRecord");
        };
        assert_eq!(copy_rec_obj.name, "REC");
        assert!(
            copy_rec_obj
                .entries
                .iter()
                .any(|e| matches!(&e.value, XRecordValue::String(s) if s == "CLONE_ME")),
            "cloned XRecord must carry the string content"
        );

        // Mutation independence: edit the copy, source stays untouched.
        if let Some(ObjectType::XRecord(x)) = scene.session.document.objects.get_mut(&copy_rec) {
            if let Some(e) = x
                .entries
                .iter_mut()
                .find(|e| matches!(&e.value, XRecordValue::String(s) if s == "CLONE_ME"))
            {
                e.value = XRecordValue::String("MUTATED".into());
            }
        }
        let ObjectType::XRecord(src_rec_obj) =
            scene.session.document.objects.get(&rec).expect("source REC object")
        else {
            panic!("source REC must be an XRecord");
        };
        assert!(
            src_rec_obj
                .entries
                .iter()
                .any(|e| matches!(&e.value, XRecordValue::String(s) if s == "CLONE_ME")),
            "source XRecord must be unaffected by edits on the copy"
        );

        // Source tree byte-for-byte unchanged.
        let after = tree_image(&scene.session.document, root);
        assert_eq!(
            before, after,
            "source extension-dictionary tree must be byte-for-byte unchanged"
        );
    }

    #[test]
    fn copy_without_xdict_adds_no_objects_and_keeps_delta_undo() {
        let mut scene = Scene::new();
        let line = document::entities::Line::new();
        let src = scene
            .session.document
            .add_entity(document::EntityType::Line(line))
            .expect("add source entity");
        let objects_before = scene.session.document.objects.len();

        scene.begin_undo_recording();
        let copies = scene.copy_entities(&[src], &EntityTransform::Translate(DVec3::ZERO));
        let objects_after = scene.session.document.objects.len();

        assert_eq!(copies.len(), 1);
        assert_ne!(copies[0], src);
        assert_eq!(
            objects_before, objects_after,
            "xdict-free copy must add no document.objects entries"
        );
        let recording = scene.session.take_undo_recording().expect("recording open");
        assert!(
            !recording.poisoned,
            "xdict-free copy must stay on the delta-undo path"
        );
    }

    #[test]
    fn copy_with_dangling_xdict_root_leaves_copy_without_one() {
        let mut scene = Scene::new();
        let missing = scene.session.document.allocate_handle();
        let mut line = document::entities::Line::new();
        line.common.xdictionary_handle = Some(missing);
        let src = scene
            .session.document
            .add_entity(document::EntityType::Line(line))
            .expect("add source entity");
        let objects_before = scene.session.document.objects.len();

        let copies = scene.copy_entities(&[src], &EntityTransform::Translate(DVec3::ZERO));

        let copy_root = scene
            .session.document
            .get_entity(copies[0])
            .expect("copy entity")
            .common()
            .xdictionary_handle;
        assert!(
            copy_root.is_none(),
            "dangling root must leave the copy without an extension dictionary, never shared"
        );
        assert_eq!(
            objects_before,
            scene.session.document.objects.len(),
            "dangling root must not invent objects"
        );
    }

    #[test]
    fn copy_cloned_xdict_cycle_terminates_and_remaps() {
        let (mut scene, src, root, ..) = scene_with_xdict_tree();
        if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&root) {
            d.add_entry("BACK", root);
        }

        let copies = scene.copy_entities(&[src], &EntityTransform::Translate(DVec3::ZERO));
        let copy_root = scene
            .session.document
            .get_entity(copies[0])
            .expect("copy entity")
            .common()
            .xdictionary_handle
            .expect("copy dictionary");
        let ObjectType::Dictionary(d) = scene.session.document.objects.get(&copy_root).expect("dict")
        else {
            panic!("dictionary");
        };
        assert_eq!(
            d.get("BACK"),
            Some(copy_root),
            "cyclic entry must be remapped to the cloned root, consistently"
        );
        assert_eq!(
            tree_handles(&scene.session.document, copy_root).len(),
            4,
            "cycle must not duplicate the tree"
        );
    }

    #[test]
    fn copy_keeps_references_outside_the_cloned_tree() {
        let (mut scene, src, root, ..) = scene_with_xdict_tree();
        let (_, rec) = {
            let ObjectType::Dictionary(d) = scene.session.document.objects.get(&root).expect("root") else {
                panic!("root must be a dictionary");
            };
            ((), d.get("REC").expect("REC entry"))
        };
        // An entity recorded inside the tree (e.g. a field pointing back at a
        // drawing entity) stays pointed at the original; entities are never
        // part of the object-tree clone.
        let mut other_line = document::entities::Line::new();
        other_line.common.handle = Handle::NULL;
        let other = scene
            .session.document
            .add_entity(document::EntityType::Line(other_line))
            .expect("other entity");
        // An object outside the reachable closure, referenced only through
        // the XRecord handle stream, likewise stays pointed at the original.
        let outside_h = scene.session.document.allocate_handle();
        let mut outside = Dictionary::new();
        outside.handle = outside_h;
        scene
            .session.document
            .objects
            .insert(outside_h, ObjectType::Dictionary(outside));
        if let Some(ObjectType::XRecord(x)) = scene.session.document.objects.get_mut(&rec) {
            x.add_handle(340, other);
            x.object_references.push(ProxyObjectReference {
                handle: outside_h,
                kind: ProxyReferenceKind::SoftPointer,
            });
        }

        let copies = scene.copy_entities(&[src], &EntityTransform::Translate(DVec3::ZERO));
        let copy_root = scene
            .session.document
            .get_entity(copies[0])
            .expect("copy entity")
            .common()
            .xdictionary_handle
            .expect("copy dictionary");
        let ObjectType::Dictionary(d) = scene.session.document.objects.get(&copy_root).expect("dict")
        else {
            panic!("dictionary");
        };
        let copy_rec = d.get("REC").expect("REC entry on copy");
        let ObjectType::XRecord(copy_rec_obj) =
            scene.session.document.objects.get(&copy_rec).expect("copy REC")
        else {
            panic!("copy REC must be an XRecord");
        };
        assert!(
            copy_rec_obj
                .entries
                .iter()
                .any(|e| matches!(&e.value, XRecordValue::Handle(h) if *h == other)),
            "entity references leaving the object tree must stay pointed at the original"
        );
        assert!(
            copy_rec_obj
                .object_references
                .iter()
                .any(|r| r.handle == outside_h),
            "handle-stream references leaving the source tree must stay pointed at the original"
        );
    }

    #[test]
    fn each_copy_gets_its_own_disjoint_tree() {
        let (mut scene, src, root, ..) = scene_with_xdict_tree();
        let source_tree = tree_handles(&scene.session.document, root);
        let mut all_trees = vec![source_tree];

        for _ in 0..3 {
            let copies = scene.copy_entities(&[src], &EntityTransform::Translate(DVec3::ZERO));
            let copy_root = scene
                .session.document
                .get_entity(copies[0])
                .expect("copy entity")
                .common()
                .xdictionary_handle
                .expect("each copy must own a dictionary");
            all_trees.push(tree_handles(&scene.session.document, copy_root));
        }

        for (i, a) in all_trees.iter().enumerate() {
            for (j, b) in all_trees.iter().enumerate() {
                if i == j {
                    continue;
                }
                let overlap = a.iter().any(|h| b.contains(h));
                assert!(!overlap, "tree {i} and tree {j} must be disjoint");
            }
        }
    }

    /// A line whose extension dictionary is a fresh single-root dictionary
    /// owned by (and reactor-linked to) that line.
    fn add_line_with_root(scene: &mut Scene) -> (document::Handle, document::Handle) {
        let root_h = scene.session.document.allocate_handle();
        let mut root = Dictionary::new();
        root.handle = root_h;
        scene
            .session.document
            .objects
            .insert(root_h, ObjectType::Dictionary(root));
        let mut line = document::entities::Line::new();
        line.common.xdictionary_handle = Some(root_h);
        let src = scene
            .session.document
            .add_entity(document::EntityType::Line(line))
            .expect("add line");
        if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&root_h) {
            d.owner = src;
            d.reactors.push(src);
        }
        (src, root_h)
    }

    fn xdict_root_of(scene: &Scene, entity: document::Handle) -> document::Handle {
        scene
            .session.document
            .get_entity(entity)
            .expect("entity")
            .common()
            .xdictionary_handle
            .expect("entity must own an extension dictionary")
    }

    #[test]
    fn copy_entities_remaps_cross_tree_refs_between_copied_owners() {
        let mut scene = Scene::new();
        let (a, a_root) = add_line_with_root(&mut scene);
        let (b, b_root) = add_line_with_root(&mut scene);
        if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&a_root) {
            d.add_entry("XREF", b_root);
        }

        let copies = scene.copy_entities(&[a, b], &EntityTransform::Translate(DVec3::ZERO));
        assert_eq!(copies.len(), 2);
        let (a_copy, b_copy) = (copies[0], copies[1]);
        let a_copy_root = xdict_root_of(&scene, a_copy);
        let b_copy_root = xdict_root_of(&scene, b_copy);
        assert_ne!(a_copy_root, a_root);
        assert_ne!(b_copy_root, b_root);

        let Some(ObjectType::Dictionary(a_copy_d)) = scene.session.document.objects.get(&a_copy_root)
        else {
            panic!("copied root must be a dictionary");
        };
        let xref = a_copy_d
            .get("XREF")
            .expect("cross-tree entry must survive on the copy");
        assert_eq!(
            xref, b_copy_root,
            "a cross-owner ref inside the copy set must land on the sibling's clone"
        );
        assert_ne!(
            xref, b_root,
            "a cross-owner ref must never stay pointed at the source sibling"
        );
    }

    #[test]
    fn copy_entities_remaps_cross_tree_ref_cycles_between_owners() {
        let mut scene = Scene::new();
        let (a, a_root) = add_line_with_root(&mut scene);
        let (b, b_root) = add_line_with_root(&mut scene);
        if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&a_root) {
            d.add_entry("TO_B", b_root);
        }
        if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&b_root) {
            d.add_entry("TO_A", a_root);
        }

        let copies = scene.copy_entities(&[a, b], &EntityTransform::Translate(DVec3::ZERO));
        let a_copy_root = xdict_root_of(&scene, copies[0]);
        let b_copy_root = xdict_root_of(&scene, copies[1]);
        let Some(ObjectType::Dictionary(a_copy_d)) = scene.session.document.objects.get(&a_copy_root)
        else {
            panic!("A copy root must be a dictionary");
        };
        let Some(ObjectType::Dictionary(b_copy_d)) = scene.session.document.objects.get(&b_copy_root)
        else {
            panic!("B copy root must be a dictionary");
        };
        assert_eq!(
            a_copy_d.get("TO_B"),
            Some(b_copy_root),
            "A's cross-ref must land on B's clone"
        );
        assert_eq!(
            b_copy_d.get("TO_A"),
            Some(a_copy_root),
            "B's cross-ref must land on A's clone"
        );
    }

    #[test]
    fn copy_entities_remaps_cross_refs_to_nested_sibling_objects() {
        let mut scene = Scene::new();
        let (a, a_root) = add_line_with_root(&mut scene);
        let (b, b_root) = add_line_with_root(&mut scene);
        let b_sub = scene.session.document.allocate_handle();
        let mut sub = Dictionary::new();
        sub.handle = b_sub;
        sub.owner = b_root;
        scene
            .session.document
            .objects
            .insert(b_sub, ObjectType::Dictionary(sub));
        if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&b_root) {
            d.add_entry("SUB", b_sub);
        }
        if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&a_root) {
            d.add_entry("XREF_SUB", b_sub);
        }

        let copies = scene.copy_entities(&[a, b], &EntityTransform::Translate(DVec3::ZERO));
        let a_copy_root = xdict_root_of(&scene, copies[0]);
        let b_copy_root = xdict_root_of(&scene, copies[1]);
        let Some(ObjectType::Dictionary(b_copy_d)) = scene.session.document.objects.get(&b_copy_root)
        else {
            panic!("B copy root must be a dictionary");
        };
        let b_copy_sub = b_copy_d.get("SUB").expect("SUB entry on B's clone");
        let Some(ObjectType::Dictionary(a_copy_d)) = scene.session.document.objects.get(&a_copy_root)
        else {
            panic!("A copy root must be a dictionary");
        };
        let xref_sub = a_copy_d
            .get("XREF_SUB")
            .expect("cross-tree entry to a nested object must survive");
        assert_eq!(
            xref_sub, b_copy_sub,
            "a cross-owner ref to a nested tree object must land on that object's clone"
        );
        assert_ne!(
            xref_sub, b_sub,
            "a nested cross-ref must never stay pointed at the source object"
        );
    }

    #[test]
    fn copy_entities_remaps_tree_refs_to_copied_entities() {
        let mut scene = Scene::new();
        let (a, a_root) = add_line_with_root(&mut scene);
        let (b, _b_root) = add_line_with_root(&mut scene);
        let rec_h = scene.session.document.allocate_handle();
        let mut rec = XRecord::named("LINK");
        rec.handle = rec_h;
        rec.owner = a_root;
        rec.add_handle(340, b);
        scene
            .session.document
            .objects
            .insert(rec_h, ObjectType::XRecord(rec));
        if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&a_root) {
            d.add_entry("LINK", rec_h);
        }

        let copies = scene.copy_entities(&[a, b], &EntityTransform::Translate(DVec3::ZERO));
        let b_copy = copies[1];
        let a_copy_root = xdict_root_of(&scene, copies[0]);
        let Some(ObjectType::Dictionary(a_copy_d)) = scene.session.document.objects.get(&a_copy_root)
        else {
            panic!("A copy root must be a dictionary");
        };
        let copy_rec_h = a_copy_d.get("LINK").expect("LINK entry on the copy");
        let Some(ObjectType::XRecord(copy_rec)) = scene.session.document.objects.get(&copy_rec_h) else {
            panic!("LINK must be an XRecord");
        };
        assert!(
            copy_rec
                .entries
                .iter()
                .any(|e| matches!(&e.value, XRecordValue::Handle(h) if *h == b_copy)),
            "a tree ref to a copied entity must land on that entity's copy"
        );
    }

    /// Same cross-tree structure as the both-copied test, but the sibling
    /// holding the cross-ref is copied second: ownership of a shared root
    /// must stay with its own entity regardless of selection order.
    #[test]
    fn copy_entities_remaps_cross_tree_refs_regardless_of_selection_order() {
        let mut scene = Scene::new();
        let (a, a_root) = add_line_with_root(&mut scene);
        let (b, b_root) = add_line_with_root(&mut scene);
        if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&a_root) {
            d.add_entry("XREF", b_root);
        }

        // Copies come back in ascending source-handle order regardless of
        // the order picked.
        let copies = scene.copy_entities(&[b, a], &EntityTransform::Translate(DVec3::ZERO));
        assert_eq!(copies.len(), 2);
        let (a_copy, b_copy) = (copies[0], copies[1]);
        let a_copy_root = xdict_root_of(&scene, a_copy);
        let b_copy_root = xdict_root_of(&scene, b_copy);
        let Some(ObjectType::Dictionary(a_copy_d)) = scene.session.document.objects.get(&a_copy_root)
        else {
            panic!("copied root must be a dictionary");
        };
        assert_eq!(
            a_copy_d.get("XREF"),
            Some(b_copy_root),
            "a cross-owner ref must land on the sibling's clone in any copy order"
        );
    }

    /// A sibling root ref'd by TWO other copied trees must stay owned by its
    /// own entity: ownership clobbered to the last entity whose tree reaches
    /// it would make the true owner's pass skip its own root and panic.
    #[test]
    fn copy_entities_shared_root_owner_survives_multiple_cross_refs() {
        let mut scene = Scene::new();
        let (a, a_root) = add_line_with_root(&mut scene);
        let (b, b_root) = add_line_with_root(&mut scene);
        let (c, c_root) = add_line_with_root(&mut scene);
        if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&a_root) {
            d.add_entry("XREF", b_root);
        }
        if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&c_root) {
            d.add_entry("XREF", b_root);
        }

        let copies = scene.copy_entities(&[a, b, c], &EntityTransform::Translate(DVec3::ZERO));
        assert_eq!(copies.len(), 3);
        let a_copy_root = xdict_root_of(&scene, copies[0]);
        let b_copy_root = xdict_root_of(&scene, copies[1]);
        let c_copy_root = xdict_root_of(&scene, copies[2]);
        let Some(ObjectType::Dictionary(a_copy_d)) = scene.session.document.objects.get(&a_copy_root)
        else {
            panic!("A copy root must be a dictionary");
        };
        let Some(ObjectType::Dictionary(c_copy_d)) = scene.session.document.objects.get(&c_copy_root)
        else {
            panic!("C copy root must be a dictionary");
        };
        assert_eq!(
            a_copy_d.get("XREF"),
            Some(b_copy_root),
            "A's cross-ref must land on B's clone"
        );
        assert_eq!(
            c_copy_d.get("XREF"),
            Some(b_copy_root),
            "C's cross-ref must land on B's clone"
        );
    }

    /// A ref to a tree outside the copy set must not dangle at the source:
    /// the reference product deep-clones the out-of-set dictionary target
    /// (measured via console probe on the drawing under test), so the copy
    /// owns an isomorphic private clone.
    #[test]
    fn copy_entities_deep_clones_uncopied_owner_trees() {
        let mut scene = Scene::new();
        let (a, a_root) = add_line_with_root(&mut scene);
        let (_b, b_root) = add_line_with_root(&mut scene);
        let b_sub = scene.session.document.allocate_handle();
        let mut sub = Dictionary::new();
        sub.handle = b_sub;
        sub.owner = b_root;
        scene
            .session.document
            .objects
            .insert(b_sub, ObjectType::Dictionary(sub));
        if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&b_root) {
            d.add_entry("SUB", b_sub);
        }
        if let Some(ObjectType::Dictionary(d)) = scene.session.document.objects.get_mut(&a_root) {
            d.add_entry("XREF", b_root);
        }

        let copies = scene.copy_entities(&[a], &EntityTransform::Translate(DVec3::ZERO));
        let a_copy_root = xdict_root_of(&scene, copies[0]);
        let Some(ObjectType::Dictionary(a_copy_d)) = scene.session.document.objects.get(&a_copy_root)
        else {
            panic!("A copy root must be a dictionary");
        };
        let xref = a_copy_d
            .get("XREF")
            .expect("cross-tree entry must survive on the copy");
        assert_ne!(
            xref, b_root,
            "an out-of-set target must be deep-cloned, never kept verbatim"
        );
        assert_ne!(
            xref, b_sub,
            "the inline clone is a fresh root, not the source's nested object"
        );
        // The inline clone is isomorphic: it carries its own SUB entry.
        let Some(ObjectType::Dictionary(cloned)) = scene.session.document.objects.get(&xref) else {
            panic!("out-of-set target clone must be a dictionary");
        };
        let cloned_sub = cloned.get("SUB").expect("SUB entry on the inline clone");
        assert_ne!(
            cloned_sub, b_sub,
            "the inline clone's subtree must also be cloned, not shared"
        );
        // The source's own tree is untouched by the copy.
        let Some(ObjectType::Dictionary(b_d)) = scene.session.document.objects.get(&b_root) else {
            panic!("source B root must still exist");
        };
        assert_eq!(b_d.get("SUB"), Some(b_sub));
    }
}

#[cfg(test)]
mod copy_entities_subhandle_tests {
    use super::*;
    use crate::entities::transform::EntityTransform;
    use document::entities::{
        AttributeEntity, Insert, PolyfaceFace, PolyfaceMesh, PolyfaceVertex, PolygonMeshEntity,
        PolygonMeshVertex,
    };
    use document::types::Vector3;
    use glam::DVec3;

    /// A polyface mesh as the DWG reader returns it: every vertex, face and
    /// the SEQEND carry their own handle.
    fn loaded_polyface(doc: &mut document::Document) -> PolyfaceMesh {
        let mut mesh = PolyfaceMesh::new();
        for (x, y) in [(20.0, 0.0), (30.0, 0.0), (30.0, 10.0), (20.0, 10.0)] {
            let mut v = PolyfaceVertex::new(Vector3::new(x, y, 0.0));
            v.common.handle = doc.allocate_handle();
            mesh.add_vertex(v);
        }
        let mut face = PolyfaceFace::quad(1, 2, 3, 4);
        face.common.handle = doc.allocate_handle();
        mesh.add_face(face);
        mesh.seqend_handle = Some(doc.allocate_handle());
        mesh
    }

    fn sub_handles(e: &EntityType) -> Vec<document::Handle> {
        match e {
            EntityType::Insert(ins) => ins
                .attributes
                .iter()
                .map(|a| a.common.handle)
                .chain(ins.seqend_handle)
                .collect(),
            EntityType::PolyfaceMesh(m) => m
                .vertices
                .iter()
                .map(|v| v.common.handle)
                .chain(m.faces.iter().map(|f| f.common.handle))
                .chain(m.seqend_handle)
                .collect(),
            EntityType::PolygonMesh(m) => m
                .vertices
                .iter()
                .map(|v| v.common.handle)
                .chain(m.seqend_handle)
                .collect(),
            EntityType::Polyline2D(p) => p.vertices.iter().map(|v| v.handle).chain(p.seqend_handle).collect(),
            EntityType::Polyline3D(p) => p.vertices.iter().map(|v| v.handle).chain(p.seqend_handle).collect(),
            _ => Vec::new(),
        }
    }

    /// COPY must give every stored sub-entity handle of the copy a new value.
    /// The DWG writer reuses non-null sub-handles, so a shared one makes the
    /// copy point at the source's vertices / SEQEND in the saved file.
    #[test]
    fn copy_gives_complex_entities_fresh_sub_handles() {
        let mut scene = Scene::new();
        let doc = &mut scene.session.document;

        let mesh = loaded_polyface(doc);
        let mut grid = PolygonMeshEntity::new();
        grid.m_vertex_count = 2;
        grid.n_vertex_count = 2;
        for (x, y) in [(40.0, 0.0), (40.0, 10.0), (50.0, 0.0), (50.0, 10.0)] {
            let mut v = PolygonMeshVertex::at(Vector3::new(x, y, 0.0));
            v.common.handle = doc.allocate_handle();
            grid.vertices.push(v);
        }
        grid.seqend_handle = Some(doc.allocate_handle());
        let mut flat = document::entities::Polyline2D::new();
        let mut spatial = document::entities::Polyline3D::new();
        for x in [60.0, 70.0] {
            let mut v = document::entities::Vertex2D::new(Vector3::new(x, 0.0, 0.0));
            v.handle = doc.allocate_handle();
            flat.vertices.push(v);
            let mut v = document::entities::Vertex3DPolyline::new(Vector3::new(x, 0.0, x));
            v.handle = doc.allocate_handle();
            spatial.vertices.push(v);
        }
        flat.seqend_handle = Some(doc.allocate_handle());
        spatial.seqend_handle = Some(doc.allocate_handle());
        let mut ins = Insert::new("B", Vector3::new(0.0, 0.0, 0.0));
        let mut att = AttributeEntity::new("TAG1".into(), "val".into());
        att.common.handle = doc.allocate_handle();
        ins.attributes.push(att);
        ins.seqend_handle = Some(doc.allocate_handle());

        let sources: Vec<document::Handle> = [
            EntityType::PolyfaceMesh(Box::new(mesh)),
            EntityType::PolygonMesh(grid),
            EntityType::Polyline2D(Box::new(flat)),
            EntityType::Polyline3D(Box::new(spatial)),
            EntityType::Insert(Box::new(ins)),
        ]
        .into_iter()
        .map(|e| doc.add_entity(e).unwrap())
        .collect();

        let copies = scene.copy_entities(
            &sources,
            &EntityTransform::Translate(DVec3::new(100.0, 0.0, 0.0)),
        );
        assert_eq!(copies.len(), sources.len());

        let mut seen = std::collections::HashSet::new();
        for h in sources.iter().chain(copies.iter()) {
            let subs = sub_handles(scene.session.document.get_entity(*h).unwrap());
            assert!(!subs.is_empty());
            for s in subs {
                assert!(!s.is_null(), "sub-handle of {h:?} must be set");
                assert!(
                    seen.insert(s),
                    "sub-handle {s:?} is shared between entities"
                );
            }
        }
    }

    /// End to end through DWG: two copies of a polyface each read back with
    /// their own four vertices and face, at their own position.
    #[test]
    fn copied_polyfaces_keep_their_vertices_through_a_dwg_roundtrip() {
        let mut scene = Scene::new();
        let mesh = loaded_polyface(&mut scene.session.document);
        let src = scene
            .session.document
            .add_entity(EntityType::PolyfaceMesh(Box::new(mesh)))
            .unwrap();
        for dx in [100.0, 200.0] {
            scene.copy_entities(
                &[src],
                &EntityTransform::Translate(DVec3::new(dx, 0.0, 0.0)),
            );
        }

        let bytes = document::DwgWriter::write_to_vec(&scene.session.document).unwrap();
        let reopened = document::DwgReader::from_stream(std::io::Cursor::new(bytes))
            .read()
            .unwrap();
        let mut first_x: Vec<f64> = reopened
            .entities()
            .filter_map(|e| match e {
                EntityType::PolyfaceMesh(m) => {
                    assert_eq!(m.vertices.len(), 4, "every polyface keeps its vertices");
                    assert_eq!(m.faces.len(), 1, "every polyface keeps its face");
                    Some(m.vertices[0].location.x)
                }
                _ => None,
            })
            .collect();
        first_x.sort_by(f64::total_cmp);
        assert_eq!(first_x, vec![20.0, 120.0, 220.0]);
    }
}

#[cfg(test)]
mod copy_viewport_clip_tests {
    use super::*;
    use crate::entities::transform::EntityTransform;
    use document::entities::{LwPolyline, Viewport};
    use glam::DVec3;

    fn clipped_viewport(scene: &mut Scene) -> (Handle, Handle) {
        let mut boundary = LwPolyline::new();
        boundary.add_point(document::types::Vector2::new(0.0, 0.0));
        boundary.add_point(document::types::Vector2::new(10.0, 0.0));
        boundary.add_point(document::types::Vector2::new(5.0, 8.0));
        boundary.is_closed = true;
        let boundary = scene.add_entity(EntityType::LwPolyline(boundary));
        let mut viewport = Viewport::new();
        viewport.clip_boundary_handle = boundary;
        viewport.status.non_rectangular_clipping = true;
        let viewport = scene.add_entity(EntityType::Viewport(Box::new(viewport)));
        (viewport, boundary)
    }

    fn clip_of(scene: &Scene, viewport: Handle) -> Handle {
        match scene.session.document.get_entity(viewport) {
            Some(EntityType::Viewport(v)) => v.clip_boundary_handle,
            other => panic!("expected a viewport, got {other:?}"),
        }
    }

    #[test]
    fn copied_viewport_is_clipped_by_the_copied_boundary() {
        let mut scene = Scene::new();
        let (viewport, boundary) = clipped_viewport(&mut scene);
        let copies = scene.copy_entities(
            &[viewport, boundary],
            &EntityTransform::Translate(DVec3::new(100.0, 0.0, 0.0)),
        );
        let copied_viewport = copies
            .iter()
            .copied()
            .find(|&h| matches!(scene.session.document.get_entity(h), Some(EntityType::Viewport(_))))
            .expect("copied viewport");
        let copied_boundary = copies
            .iter()
            .copied()
            .find(|&h| {
                matches!(
                    scene.session.document.get_entity(h),
                    Some(EntityType::LwPolyline(_))
                )
            })
            .expect("copied boundary");
        assert_eq!(clip_of(&scene, copied_viewport), copied_boundary);
        assert_eq!(clip_of(&scene, viewport), boundary);
    }
}

#[cfg(test)]
mod copy_field_tests {
    use super::*;
    use crate::entities::transform::EntityTransform;
    use document::objects::{Dictionary, Field, ObjectType};
    use glam::DVec3;

    /// `owner`'s extension dictionary: ACAD_FIELD { TEXT -> field(child) }.
    /// Returns (root, text field, child field).
    fn add_field_tree(doc: &mut document::Document, owner: Handle) -> (Handle, Handle, Handle) {
        let root_h = doc.allocate_handle();
        let fields_h = doc.allocate_handle();
        let text_h = doc.allocate_handle();
        let child_h = doc.allocate_handle();
        let mut root = Dictionary::new();
        root.handle = root_h;
        root.owner = owner;
        root.add_entry("ACAD_FIELD", fields_h);
        let mut fields = Dictionary::new();
        fields.handle = fields_h;
        fields.owner = root_h;
        fields.add_entry("TEXT", text_h);
        let text = Field {
            handle: text_h,
            owner: fields_h,
            evaluator_id: "_text".to_string(),
            child_fields: vec![child_h],
            ..Default::default()
        };
        let child = Field {
            handle: child_h,
            owner: text_h,
            evaluator_id: "AcVar".to_string(),
            code: r"\AcVar CustomDP.Client".to_string(),
            ..Default::default()
        };
        doc.objects.insert(root_h, ObjectType::Dictionary(root));
        doc.objects.insert(fields_h, ObjectType::Dictionary(fields));
        doc.objects.insert(text_h, ObjectType::Field(Box::new(text)));
        doc.objects.insert(child_h, ObjectType::Field(Box::new(child)));
        (root_h, text_h, child_h)
    }

    fn entry(doc: &document::Document, dict: Handle, key: &str) -> Handle {
        match doc.objects.get(&dict) {
            Some(ObjectType::Dictionary(d)) => d
                .entries
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, h)| *h)
                .expect("dictionary entry"),
            other => panic!("expected a dictionary, got {other:?}"),
        }
    }

    fn field(doc: &document::Document, h: Handle) -> &Field {
        match doc.objects.get(&h) {
            Some(ObjectType::Field(f)) => f,
            other => panic!("expected a field, got {other:?}"),
        }
    }

    /// The copy's ACAD_FIELD tree is its own: fresh handles stored on the
    /// objects themselves, owners and child links inside the new tree.
    fn assert_own_field_tree(
        doc: &document::Document,
        copy_root: Handle,
        src_text: Handle,
        src_child: Handle,
    ) {
        let fields = entry(doc, copy_root, "ACAD_FIELD");
        let text_h = entry(doc, fields, "TEXT");
        assert_ne!(text_h, src_text);
        let text = field(doc, text_h);
        assert_eq!(text.handle, text_h, "field object keeps its source handle");
        assert_eq!(text.owner, fields);
        assert_eq!(text.child_fields.len(), 1);
        let child_h = text.child_fields[0];
        assert_ne!(child_h, src_child, "copy shares the source's child field");
        let child = field(doc, child_h);
        assert_eq!(child.handle, child_h);
        assert_eq!(child.owner, text_h);
        assert_eq!(child.code, r"\AcVar CustomDP.Client");
    }

    #[test]
    fn copied_text_gets_its_own_field_tree() {
        let mut scene = Scene::new();
        let src = scene
            .session.document
            .add_entity(EntityType::MText(
                Box::new(document::entities::MText::new()),
            ))
            .unwrap();
        let (root, text, child) = add_field_tree(&mut scene.session.document, src);
        scene
            .session.document
            .get_entity_mut(src)
            .unwrap()
            .common_mut()
            .xdictionary_handle = Some(root);
        let copies = scene.copy_entities(
            &[src],
            &EntityTransform::Translate(DVec3::new(100.0, 0.0, 0.0)),
        );
        let copy_root = scene
            .session.document
            .get_entity(copies[0])
            .unwrap()
            .common()
            .xdictionary_handle
            .expect("copy has an extension dictionary");
        assert_ne!(copy_root, root);
        assert_own_field_tree(&scene.session.document, copy_root, text, child);
        assert_eq!(field(&scene.session.document, text).child_fields, vec![child]);
    }

    #[test]
    fn copied_insert_attribute_gets_its_own_field_tree() {
        let mut scene = Scene::new();
        let mut insert =
            document::entities::Insert::new("TITLE".to_string(), document::types::Vector3::ZERO);
        insert
            .attributes
            .push(document::entities::AttributeEntity::new(
                "CLIENT".to_string(),
                "ACME".to_string(),
            ));
        let src = scene
            .session.document
            .add_entity(EntityType::Insert(Box::new(insert)))
            .unwrap();
        let src_attribute = match scene.session.document.get_entity(src) {
            Some(EntityType::Insert(ins)) => ins.attributes[0].common.handle,
            _ => unreachable!(),
        };
        let (root, text, child) = add_field_tree(&mut scene.session.document, src_attribute);
        if let Some(EntityType::Insert(ins)) = scene.session.document.get_entity_mut(src) {
            ins.attributes[0].common.xdictionary_handle = Some(root);
        }
        let copies = scene.copy_entities(
            &[src],
            &EntityTransform::Translate(DVec3::new(100.0, 0.0, 0.0)),
        );
        let (copy_attribute, copy_root) = match scene.session.document.get_entity(copies[0]) {
            Some(EntityType::Insert(ins)) => (
                ins.attributes[0].common.handle,
                ins.attributes[0].common.xdictionary_handle,
            ),
            other => panic!("expected the copied insert, got {other:?}"),
        };
        let copy_root = copy_root.expect("copied attribute has an extension dictionary");
        assert_ne!(
            copy_root, root,
            "copied attribute shares the source's dictionary"
        );
        match scene.session.document.objects.get(&copy_root) {
            Some(ObjectType::Dictionary(d)) => assert_eq!(d.owner, copy_attribute),
            other => panic!("expected a dictionary, got {other:?}"),
        }
        match scene.session.document.objects.get(&root) {
            Some(ObjectType::Dictionary(d)) => assert_eq!(d.owner, src_attribute),
            other => panic!("expected a dictionary, got {other:?}"),
        }
        assert_own_field_tree(&scene.session.document, copy_root, text, child);
    }
}

