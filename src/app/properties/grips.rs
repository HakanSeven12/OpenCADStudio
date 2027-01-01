//! The grips shown on the selected objects.

use super::*;

impl OpenCADStudio {
    /// Rebuild the cached selected_grips from the current entity selection.
    ///
    /// Selections past `GRIPOBJLIMIT` get no grips at all. That used to be a
    /// constant here; it is now [`crate::app::settings::UserSettings::grip_object_limit`],
    /// reachable from Options and from the sysvar of the same name.
    pub(in crate::app) fn refresh_selected_grips(&mut self) {
        let i = self.active_tab;
        // Reference-only targets are cancelled like locked-layer ones: the
        // plugin that owns the display geometry may have just designated the
        // entity, and a drag that edits it would be overwritten on refresh.
        let locked_active_grip = self.tabs[i].active_grip.as_ref().is_some_and(|grip| {
            grip.targets.iter().any(|target| {
                self.tabs[i].scene.is_layer_locked(target.handle)
                    || self.tabs[i].scene.session.is_reference_only(target.handle)
                    || self.tabs[i].scene.native_edit_disabled(target.handle)
            })
        });
        if locked_active_grip {
            self.cancel_active_grip_edit();
            return;
        }
        self.keep_drag_start_grips(i);
        // World coordinates, in paper and in model space.
        let wo = [0.0_f64; 3];
        let group_boxes;
        let (new_handle, new_grips, new_grip_handles) = {
            let limit = self.prefs.grip_object_limit;
            // The limit is based on live entities, not raw handles. Count only
            // up to the threshold before allocating or ordering the full set.
            let over_limit = limit > 0
                && self.tabs[i]
                    .scene
                    .session.selection_set.selected
                    .iter()
                    .filter(|handle| self.tabs[i].scene.session.document.get_entity(**handle).is_some())
                    .take(limit as usize + 1)
                    .count()
                    > limit as usize;
            let mut selected = if over_limit {
                Vec::new()
            } else {
                self.tabs[i].scene.selected_entities()
            };
            // The MTEXT open in the in-place editor shows the editor's frame
            // and ruler, not its own grips.
            if let Some(editing) = self.tabs[i].scene.session.mtext_editor_hidden() {
                selected.retain(|entry| entry.0 != editing);
            }
            // Nor does a point cloud in a view that hides it.
            let concealed = self.tabs[i].scene.hidden_clouds();
            selected.retain(|entry| !concealed.contains(&entry.0));
            let single_handle = (selected.len() == 1
                && !self.tabs[i].scene.is_layer_locked(selected[0].0)
                && !self.tabs[i].scene.session.is_reference_only(selected[0].0)
                && !self.tabs[i].scene.native_edit_disabled(selected[0].0))
            .then(|| selected[0].0);
            let mut grips = Vec::new();
            let mut handles = Vec::new();
            // Avoid rebuilding every entity's grip markers above the configured
            // limit. Zero disables the limit.
            let (group_members, boxes) = self.group_grips(i, &mut grips, &mut handles);
            group_boxes = boxes;
            // A table whose cells are picked shows no table grips.
            let picked_table = self.tabs[i].scene.session.table_cells_handle();
            for (handle, entity) in selected {
                if self.tabs[i].scene.native_edit_disabled(handle) {
                    continue;
                }
                if group_members.contains(&handle) {
                    continue;
                }
                if Some(handle) == picked_table {
                    // Picked cells show their own edge and fill grips.
                    if let (document::EntityType::Table(table), Some(cells)) =
                        (entity, self.tabs[i].scene.session.selection_set.table_cells)
                    {
                        for grip in crate::entities::table::cell_range_grips(table, cells.range()) {
                            handles.push(handle);
                            grips.push(grip);
                        }
                    }
                    continue;
                }
                // entity_grips_for errs only for a missing tab/entity; inside
                // the selection walk the entity exists, so a defensive empty
                // keeps the cache build total.
                let segment_grips =
                    picked_segment_grips(entity, self.tabs[i].scene.session.picked_segments(handle));
                for grip in self.entity_grips_for(i, handle).unwrap_or_default() {
                    if segment_grips
                        .as_ref()
                        .is_some_and(|ids| !ids.contains(&grip.id))
                    {
                        continue;
                    }
                    handles.push(handle);
                    grips.push(grip);
                }
            }
            let gizmo = single_handle.and_then(|handle| self.point_cloud_gizmo(i, handle));
            if let Some((handle, gizmo)) = gizmo {
                handles.extend(std::iter::repeat_n(handle, gizmo.len()));
                grips.extend(gizmo);
            }
            let (grips, handles) = apply_grip_budget(grips, handles);
            (single_handle, grips, handles)
        };
        self.tabs[i].selected_handle = new_handle;
        self.tabs[i].selected_grips = new_grips;
        self.tabs[i].selected_grip_handles = new_grip_handles;
        // The box stays where it was while a grip drag moves the group.
        if self.tabs[i].active_grip.is_none() {
            self.tabs[i].group_boxes = group_boxes;
        }
        let available: rustc_hash::FxHashSet<_> = self.tabs[i]
            .selected_grip_handles
            .iter()
            .copied()
            .zip(self.tabs[i].selected_grips.iter().map(|grip| grip.id))
            .collect();
        self.tabs[i].hot_grips.retain(|key| available.contains(key));
        // Append the dynamic-block visibility (lookup) grip, if the lone
        // selection is a visibility-parametric block reference.
        self.refresh_visibility_grip(wo);
        self.refresh_table_grip(wo);
        self.refresh_lookup_grip(wo);
        self.refresh_test_action_grips(wo);
        self.refresh_authoring_grips(wo);
        self.refresh_array_grips(wo);
    }

    /// Keep the grips of the moment a drag starts, before it reshapes
    /// anything, to draw them in place for the whole drag.
    fn keep_drag_start_grips(&mut self, i: usize) {
        let drag_key = self.tabs[i]
            .active_grip
            .as_ref()
            .map(|grip| (grip.handle, grip.grip_id, grip.origin_world));
        let tab = &mut self.tabs[i];
        match drag_key {
            Some(key) if tab.drag_start_grips.as_ref().map(|(k, ..)| *k) != Some(key) => {
                tab.drag_start_grips = Some((
                    key,
                    tab.selected_grips.clone(),
                    tab.selected_grip_handles.clone(),
                ));
            }
            Some(_) => {}
            None => tab.drag_start_grips = None,
        }
    }

    /// A group picked whole shows one grip at the centre of its
    /// extents (GROUPDISPLAYMODE 1, 2) in place of its members' own,
    /// and a box round them (2) 2.5 % of their size out on each side.
    /// Returns the members of those groups and the boxes.
    fn group_grips(
        &self,
        i: usize,
        grips: &mut Vec<GripDef>,
        handles: &mut Vec<Handle>,
    ) -> (rustc_hash::FxHashSet<Handle>, Vec<[glam::DVec3; 2]>) {
        let group_mode = self.prefs.group_display_mode;
        let whole_groups = if group_mode == 0 {
            Vec::new()
        } else {
            self.tabs[i].scene.selected_whole_groups()
        };
        let group_members: rustc_hash::FxHashSet<Handle> = whole_groups
            .iter()
            .flat_map(|(members, _, _)| members.iter().copied())
            .collect();
        let mut boxes = Vec::new();
        for (members, min, max) in &whole_groups {
            let centre = (*min + *max) * 0.5;
            for &member in members {
                if self.tabs[i].scene.is_layer_locked(member)
                    || self.tabs[i].scene.native_edit_disabled(member)
                {
                    continue;
                }
                handles.push(member);
                grips.push(GripDef {
                    id: crate::scene::GROUP_GRIP_ID,
                    world: centre,
                    is_midpoint: true,
                    shape: crate::scene::model::object::GripShape::Square,
                    dir: None,
                    axis: None,
                });
            }
            if group_mode == 2 {
                let pad = (*max - *min) * 0.025;
                boxes.push([*min - pad, *max + pad]);
            }
        }
        (group_members, boxes)
    }

    /// A lone unlocked point cloud in a 3D visual style carries the
    /// move gizmo at its insertion point.
    fn point_cloud_gizmo(&self, i: usize, handle: Handle) -> Option<(Handle, Vec<GripDef>)> {
        let scene = &self.tabs[i].scene;
        if scene.session.current_layout != "Model"
            || scene.active_model_tile_render_mode()
                == document::entities::ViewportRenderMode::Wireframe2D
        {
            return None;
        }
        let entity = scene.session.document.get_entity(handle)?;
        if crate::scene::is_locked_point_cloud(entity) {
            return None;
        }
        let document::EntityType::Extended(extended) = entity else {
            return None;
        };
        match &extended.data {
            document::entities::ExtendedEntityData::PointCloudEx(data) => {
                Some((handle, crate::entities::extended::point_cloud_gizmo_grips(data)))
            }
            _ => None,
        }
    }

    /// Enumerate one entity's built-in grips exactly as the selection cache
    /// builder and the interactive viewport produce them for that entity —
    /// the ONE shared core behind the viewport's selection cache, the
    /// plugin grip read (API v11) and the automation `grips` op.
    ///
    /// Generic over every entity type: the answer is whatever the entity's
    /// own grip producers declare. Reference-only entities and entities on
    /// locked layers answer an empty list — the same answer the viewport
    /// would give (grips exist only for selected, unlocked, editable
    /// entities). The selection-scale grip budget does NOT apply here: it
    /// bounds the on-screen total for multi-selections, not the per-entity
    /// universe.
    pub(in crate::app) fn entity_grips_for(
        &self,
        i: usize,
        handle: Handle,
    ) -> Result<Vec<GripDef>, String> {
        if self.tabs.len() <= i {
            return Err(format!("tab {i} does not exist"));
        }
        let Some(entity) = self.tabs[i].scene.session.document.get_entity(handle) else {
            return Err(format!("entity {handle} does not exist"));
        };
        if self.tabs[i].scene.is_layer_locked(handle)
            || self.tabs[i].scene.session.is_reference_only(handle)
            || self.tabs[i].scene.native_edit_disabled(handle)
        {
            return Ok(Vec::new());
        }
        // The representation the object is drawn at: the sheet's scale for an
        // object on the sheet, whatever viewport is picked with it.
        let annotation_scale_handle = self.tabs[i].scene.drawn_annotation_scale_handle(handle);
        let contextual = crate::scene::annotative::entity_for_annotation_context(
            &self.tabs[i].scene.session.document,
            entity,
            annotation_scale_handle,
        );
        let mut entity_grips = dispatch::grips(contextual.as_ref());
        if let document::EntityType::Insert(insert) = contextual.as_ref() {
            entity_grips = crate::entities::insert::visible_attribute_grips(
                &self.tabs[i].scene.session.document,
                insert,
                self.tabs[i].scene.display_settings.annotation_scale,
                annotation_scale_handle,
            );
        }
        // An underlay's page corners need its definition's page.
        if let document::EntityType::Underlay(underlay) = contextual.as_ref() {
            entity_grips.extend(crate::entities::underlay::corner_grips(
                underlay,
                &self.tabs[i].scene.session.document,
            ));
        }
        if let document::EntityType::MText(mtext) = contextual.as_ref() {
            if let Some(grips) = crate::entities::mtext::grips_on_drawn_box(
                mtext,
                &self.tabs[i].scene.session.document,
            ) {
                entity_grips = grips;
            }
        }
        if crate::scene::model::solid_history::has_specialized_primitive_properties(
            &self.tabs[i].scene.session.document,
            handle,
        ) {
            entity_grips.clear();
        }
        // Dimension::grips() cannot see the document, so an automatic dimension
        // text grip cannot resolve its real DIMSTYLE/annotation-scaled position
        // there. Correct it here, where both the document and displayed annotation
        // scale are available.
        if let document::EntityType::Dimension(dim) = contextual.as_ref() {
            if matches!(
                &**dim,
                document::entities::Dimension::Linear(_)
                    | document::entities::Dimension::Aligned(_)
            ) && !dim.base().text_user_positioned
            {
                // The multiplier the dimension is drawn with: 1 on the sheet,
                // whatever scale the sheet stores.
                let anno_scale = self.tabs[i].scene.drawn_annotation_multiplier(handle);

                if let Some(position) = crate::entities::dimension::dimension_text_grip_position(
                    dim,
                    &self.tabs[i].scene.session.document,
                    anno_scale,
                ) {
                    // The text grip has ID 3 on Linear/Aligned dims.
                    // While the text is still automatic, make this a
                    // point/stretch grip rather than a midpoint-translate
                    // grip. That makes the first drag use the displayed
                    // automatic position as its absolute starting point instead
                    // of translating the stale DWG text_middle_point.
                    if let Some(text_grip) = entity_grips.iter_mut().find(|grip| grip.id == 3) {
                        text_grip.world = glam::DVec3::new(position.x, position.y, position.z);
                        text_grip.is_midpoint = false;
                    }
                }
            }
        }
        self.dynamic_dimension_grips(i, handle, contextual.as_ref(), &mut entity_grips);
        entity_grips.extend(crate::scene::model::solid_history::primitive_grips(
            &self.tabs[i].scene.session.document,
            handle,
        ));
        Ok(entity_grips)
    }

    /// The grips of a dynamic dimension: triangles at its ends and the text square.
    fn dynamic_dimension_grips(
        &self,
        i: usize,
        handle: Handle,
        contextual: &EntityType,
        entity_grips: &mut Vec<GripDef>,
    ) {
        let contextual_dimension = crate::entities::dimension::as_dimension(contextual);
        let dynamic_angle = contextual_dimension
            .filter(|dim| {
                matches!(
                    dim,
                    document::entities::Dimension::Angular2Ln(_)
                        | document::entities::Dimension::Angular3Pt(_)
                )
            })
            .filter(|_| self.tabs[i].scene.is_dynamic_dimension(handle));
        if let Some(dim) = dynamic_angle {
            // A dynamic angle shows a triangle at each end of its arc
            // pointing away from it, and squares at the arc point and
            // the text — nothing on the sides.
            let (arc_id, text_id) = if matches!(dim, document::entities::Dimension::Angular2Ln(_)) {
                (4, 5)
            } else {
                (3, 4)
            };
            if let Some(ends) = crate::entities::dimension::angular_arc_ends(dim) {
                entity_grips.retain(|grip| grip.id == arc_id || grip.id == text_id);
                for (point, away) in ends {
                    entity_grips.insert(
                        0,
                        crate::entities::common::oriented_triangle_grip(arc_id, point, away),
                    );
                }
            }
        } else if self.tabs[i].scene.is_dynamic_dimension(handle) {
            // A dynamic dimension shows the reference's grips: a
            // triangle at each constraint point aimed at the other
            // one, and the text square — no dimension line grip.
            let points: Vec<glam::DVec3> = entity_grips
                .iter()
                .filter(|grip| grip.id <= 1)
                .map(|grip| grip.world)
                .collect();
            entity_grips.retain(|grip| grip.id != 2);
            for grip in entity_grips {
                if grip.id <= 1 {
                    let other = points.get(1 - grip.id).copied().unwrap_or(grip.world);
                    let dir = (other - grip.world).normalize_or(glam::DVec3::X);
                    *grip =
                        crate::entities::common::oriented_triangle_grip(grip.id, grip.world, dir);
                }
            }
        }
    }
}

/// A polyline picked by segment shows only those segments'
/// vertex and mid grips (vertex `k` is grip `k`, the mid grip
/// of segment `k` is `n + k`; a heavy polyline has no mid grips).
fn picked_segment_grips(
    entity: &EntityType,
    picked: Option<&std::collections::BTreeSet<usize>>,
) -> Option<rustc_hash::FxHashSet<usize>> {
    const VERTEX: usize = crate::scene::SUB_PART_VERTEX as usize;
    match (entity, picked) {
        // A spline-fit polyline's segments run between generated
        // vertices, which carry no grips.
        (document::EntityType::Polyline2D(polyline), Some(_))
            if polyline.flags.bits() & 4 != 0 =>
        {
            Some(Default::default())
        }
        // A curve-fit polyline's picked segment shows the
        // original vertices around it, not the fit vertices.
        (document::EntityType::Polyline2D(polyline), Some(segments))
            if polyline.flags.bits() & 2 != 0 =>
        {
            let n = polyline.vertices.len();
            let original =
                |i: usize| polyline.vertices[i % n].flags.bits() & 1 == 0;
            Some(
                segments
                    .iter()
                    .flat_map(|&k| {
                        if k & VERTEX != 0 {
                            return [k & !VERTEX; 2];
                        }
                        let before =
                            (0..=k).rev().find(|&i| original(i)).unwrap_or(k);
                        let after = (k + 1..k + 1 + n)
                            .find(|&i| original(i))
                            .unwrap_or(k + 1)
                            % n;
                        [before, after]
                    })
                    .collect(),
            )
        }
        (
            document::EntityType::LwPolyline(_)
            | document::EntityType::Polyline2D(_)
            | document::EntityType::Polyline3D(_),
            Some(segments),
        ) => {
            let n = match entity {
                document::EntityType::LwPolyline(polyline) => {
                    polyline.vertices.len()
                }
                document::EntityType::Polyline2D(polyline) => {
                    polyline.vertices.len()
                }
                document::EntityType::Polyline3D(polyline) => {
                    polyline.vertices.len()
                }
                _ => 0,
            }
            .max(1);
            Some(
                segments
                    .iter()
                    .flat_map(|&k| match k & VERTEX {
                        0 => [k, (k + 1) % n, n + k],
                        _ => [k & !VERTEX; 3],
                    })
                    .collect(),
            )
        }
        _ => None,
    }
}
