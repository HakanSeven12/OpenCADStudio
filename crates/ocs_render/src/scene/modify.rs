// Auto-split from scene/mod.rs. Pure text-move; behaviour unchanged.
use super::*;
pub use ocs_session::copy_fixups::{remap_copied_reactors, remap_copied_viewport_clips};
use ocs_session::copy_entities::{
    capture_text_orient, dimension_part_orient, mirror_true_text_flags, restore_text_orient,
    TextOrient, transform_dimension_part,
};

mod solid_history;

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

/// What transforming single objects leaves to do for all of them.
#[derive(Default)]
struct Transformed {
    /// The solids whose meshes are to be made again.
    solids: Vec<Handle>,
    /// The tables that got a new picture.
    tables: Vec<Handle>,
}

/// What a drag of an INSERT's grip moves besides the grip's own point.
struct InsertDrag {
    /// The drag itself, by a distance where the scale shown needs one.
    apply: GripApply,
    /// The whole reference: how far, and its attributes before.
    whole: Option<(glam::DVec3, Vec<document::entities::AttributeEntity>)>,
    /// One attribute painted from its annotation context, and how far.
    attribute: Option<(document::entities::AttributeEntity, glam::DVec3)>,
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
        if let Some(entity) = self.session.document.get_entity_mut(annotation) {
            let reactors = &mut entity.common_mut().reactors;
            if !reactors.contains(&leader) {
                reactors.push(leader);
            }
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
        let driven_refs = if has_constraints && !matches!(t, EntityTransform::Translate(_)) {
            self.direction_followers(&selection)
        } else {
            Vec::new()
        };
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
        let dim_block_subs = if relayout {
            Vec::new()
        } else {
            self.dimension_picture_parts(handles)
        };
        let mut done = Transformed::default();
        for &h in handles {
            self.transform_one(h, t, relayout, mirror_true, &mut done);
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
        self.transform_dimension_pictures(&dim_block_subs, t);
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
            self.record_new_table_pictures(done.tables);
        }
        self.refresh_meshes_for_handles(&done.solids);
        self.note_native_edit(t, moved);
    }

    /// The points that stay where they are when a turn of `selection` turns a
    /// line outside it through a direction constraint.
    fn direction_followers(
        &self,
        selection: &rustc_hash::FxHashSet<Handle>,
    ) -> Vec<parametric_constraints::ParametricRef> {
        let mut driven_refs = Vec::new();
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
        driven_refs
    }

    /// The parts of the baked pictures of the dimensions in `handles`, each
    /// with the placement its picture still waits for.
    fn dimension_picture_parts(
        &self,
        handles: &[Handle],
    ) -> Vec<(Handle, Option<EntityTransform>)> {
        handles
            .iter()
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
            .collect()
    }

    /// Transform the object `h` itself, with its history and display models.
    fn transform_one(
        &mut self,
        h: Handle,
        t: &EntityTransform,
        relayout: bool,
        mirror_true: bool,
        done: &mut Transformed,
    ) {
        if self.session.is_recording_undo() {
            self.record_annotation_contexts_before(h);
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
            done.tables.push(h);
        }
        if scaled_table.is_some() && self.session.is_recording_undo() {
            for member in self.table_picture_members(h) {
                let before = self.session.document.get_entity_arc(member);
                self.record_undo_before(member, before);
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
            done.tables.push(h);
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
            done.solids.push(h);
        }
        self.remake_fill_and_image(h);
    }

    fn table_picture_members(&self, h: Handle) -> Vec<Handle> {
        match self.session.document.get_entity(h) {
            Some(EntityType::Table(table)) => {
                crate::entities::table::scaling::picture_members(table, &self.session.document)
            }
            _ => Vec::new(),
        }
    }

    fn record_annotation_contexts_before(&mut self, h: Handle) {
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

    /// Make the fill and the image of the moved object `h` again.
    fn remake_fill_and_image(&mut self, h: Handle) {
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

    /// Move the baked dimension-block sub-entities too (see `dimension_picture_parts`).
    /// These are entities not named in the reported change set, so a delta
    /// must capture their before-images here or a dimension move won't undo.
    fn transform_dimension_pictures(
        &mut self,
        parts: &[(Handle, Option<EntityTransform>)],
        t: &EntityTransform,
    ) {
        for (h, placement) in parts {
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
        if !parts.is_empty() {
            self.epochs.block_epoch =
                super::GEOMETRY_EPOCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Record the pictures the scaled or turned `tables` have now.
    fn record_new_table_pictures(&mut self, tables: Vec<Handle>) {
        for handle in tables {
            for member in self.table_picture_members(handle) {
                    // First-touch recording keeps any old member's before
                    // image; newly allocated picture entities undo to None.
                    self.record_undo_before(member, None);
            }
        }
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
            if self.reframe_attributes(handle, &attribute_transform) {
                changed.push(handle);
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

    /// Transform the attributes of the INSERT `handle`, in every annotation
    /// scale. False when `handle` is no INSERT.
    fn reframe_attributes(
        &mut self,
        handle: Handle,
        attribute_transform: &document::types::Transform,
    ) -> bool {
        if self.session.is_recording_undo() {
            let before = self.session.document.get_entity_arc(handle);
            self.record_undo_before(handle, before);
        }
        let Some(EntityType::Insert(reference)) = self.session.document.get_entity_mut(handle) else {
            return false;
        };
        let before = reference.attributes.clone();
        for attribute in &mut reference.attributes {
            document::Entity::apply_transform(attribute, attribute_transform);
        }
        if self.session.is_recording_undo() {
            self.record_annotation_contexts_before(handle);
        }
        crate::scene::annotative::transform_insert_attribute_contexts(
            &mut self.session.document,
            &before,
            &EntityTransform::Affine(*attribute_transform),
        );
        true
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
        let InsertDrag { apply, whole, attribute } = self.insert_drag(handle, grip_id, apply);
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
        let leader_landing_before = self.stretched_landing(handle, grip_id);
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
            self.keep_table_grip_off_text(handle, &before, grip_id);
        }
        self.carry_insert_contexts(handle, whole, attribute);
        self.sync_diameter_association_angle(handle);
        if let Some((annotation_handle, old_landing)) = leader_landing_before {
            self.carry_leader_annotation(handle, annotation_handle, old_landing);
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

        self.refresh_models_after_grip(handle, grip_id);
        // A grip edit can move geometry used as the boundary of an associative hatch.
        // The source entity has already been mutated above, so rebuild any dependent
        // hatch from the live document geometry immediately.
        let source_change = [(handle, ChangeKind::Modified)];
        let hatch_changes = self.refresh_associative_hatches(&source_change);

        if !hatch_changes.is_empty() {
            self.bump_entities(&hatch_changes);
        }
    }

    fn insert_drag(&self, handle: Handle, grip_id: usize, apply: GripApply) -> InsertDrag {
        // The representation the grips were taken from: the sheet's for an
        // object on the sheet, whatever viewport is picked with it.
        let displayed_scale = self.drawn_annotation_scale_handle(handle);
        let whole = (grip_id == 0)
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
        let attribute = self.session.document.get_entity(handle).and_then(|entity| {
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
            &whole,
            &attribute,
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
        InsertDrag { apply, whole, attribute }
    }

    /// Move the annotation contexts of an INSERT after its drag.
    fn carry_insert_contexts(
        &mut self,
        handle: Handle,
        whole: Option<(glam::DVec3, Vec<document::entities::AttributeEntity>)>,
        attribute: Option<(document::entities::AttributeEntity, glam::DVec3)>,
    ) {
        if let Some((attribute, delta)) = attribute {
            crate::scene::annotative::translate_insert_attribute_contexts(
                &mut self.session.document,
                &attribute,
                delta,
            );
        }
        if let Some((delta, attributes)) = whole {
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
    }

    /// The annotation of the LEADER `handle` and the end of its landing, when
    /// the grip stretches that landing.
    fn stretched_landing(&self, handle: Handle, grip_id: usize) -> Option<(Handle, glam::DVec3)> {
        let EntityType::Leader(leader) = self.session.document.get_entity(handle)? else {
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
    }

    /// Move the annotation of a LEADER by as much as the end of its landing
    /// went from `old_landing`.
    fn carry_leader_annotation(
        &mut self,
        handle: Handle,
        annotation_handle: Handle,
        old_landing: glam::DVec3,
    ) {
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

    fn keep_table_grip_off_text(
        &mut self,
        handle: Handle,
        before: &document::entities::Table,
        grip_id: usize,
    ) {
        if let Some(EntityType::Table(dragged)) = self.session.document.get_entity(handle) {
            let mut held = dragged.clone();
            crate::entities::table::keep_grip_off_text(
                before,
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

    /// Make the fill and the image of an object again after a drag of its grip.
    fn refresh_models_after_grip(&mut self, handle: Handle, grip_id: usize) {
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
mod leader_annotation_reactor_tests;

#[cfg(test)]
mod mirror_text_tests;

#[cfg(test)]
mod define_transformed_block_xdict_tests;

#[cfg(test)]
mod add_entity_clone_xdict_tests;

#[cfg(test)]
mod copy_entities_xdict_tests;

#[cfg(test)]
mod copy_entities_subhandle_tests;

#[cfg(test)]
mod copy_viewport_clip_tests;

#[cfg(test)]
mod copy_field_tests;
