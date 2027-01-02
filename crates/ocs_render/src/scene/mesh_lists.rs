//! The solids, surfaces and meshes a view draws, block members included, and
//! the live section that cuts them.

use super::*;

pub(super) fn mesh_list(models: Vec<MeshLodSet>) -> Arc<MeshList> {
    Arc::new(models.into_iter().map(Arc::new).collect())
}

pub(super) fn mesh_interaction_aabb(set: &model::mesh_model::MeshLodSet) -> Option<[f64; 6]> {
    if let Some(aabb) = set.instance_aabb {
        return Some(aabb);
    }
    *set.cached_interaction_aabb.get_or_init(|| {
        let mut aabb = [
            f64::INFINITY,
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        let mut include = |high: [f32; 3], low: [f32; 3]| {
            let point = [
                high[0] as f64 + low[0] as f64,
                high[1] as f64 + low[1] as f64,
                high[2] as f64 + low[2] as f64,
            ];
            if point.iter().all(|value| value.is_finite()) {
                for axis in 0..3 {
                    aabb[axis] = aabb[axis].min(point[axis]);
                    aabb[axis + 3] = aabb[axis + 3].max(point[axis]);
                }
            }
        };
        for mesh in &set.lods {
            for (index, &high) in mesh.verts.iter().enumerate() {
                include(high, mesh.verts_low.get(index).copied().unwrap_or([0.0; 3]));
            }
        }
        for (index, &high) in set.edge_verts.iter().enumerate() {
            include(
                high,
                set.edge_verts_low.get(index).copied().unwrap_or([0.0; 3]),
            );
        }
        aabb.iter().all(|value| value.is_finite()).then_some(aabb)
    })
}

/// Shift every vertex of a freshly tessellated `MeshLodSet` into the
/// scene's local f32 space by subtracting `world_offset`. ACIS / SAT
/// tessellation hands us WCS coordinates; the wire / hatch / face3d
/// paths run in `(WCS - world_offset)` so meshes at large UTM-scale
/// origins would otherwise float far away from the rest of the
/// geometry. Also recomputes `world_aabb` so per-frame LOD / cull math
/// uses the same space.
pub(super) fn offset_mesh_lod_set(mut set: MeshLodSet) -> MeshLodSet {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for lod in &mut set.lods {
        // Reconstruct the f64 absolute position from the double-single pair,
        // subtract world_offset in f64, then re-split into (high, low) so the
        // relative-to-eye shader keeps sub-unit precision at UTM scale.
        let has_low = lod.verts_low.len() == lod.verts.len();
        if !has_low {
            lod.verts_low = vec![[0.0; 3]; lod.verts.len()];
        }
        for (v, vl) in lod.verts.iter_mut().zip(lod.verts_low.iter_mut()) {
            let ax = v[0] as f64 + vl[0] as f64;
            let ay = v[1] as f64 + vl[1] as f64;
            let az = v[2] as f64 + vl[2] as f64;
            let hx = ax as f32;
            let hy = ay as f32;
            let hz = az as f32;
            *v = [hx, hy, hz];
            *vl = [
                (ax - hx as f64) as f32,
                (ay - hy as f64) as f32,
                (az - hz as f64) as f32,
            ];
            if hx < min_x {
                min_x = hx;
            }
            if hy < min_y {
                min_y = hy;
            }
            if hx > max_x {
                max_x = hx;
            }
            if hy > max_y {
                max_y = hy;
            }
        }
    }
    // Re-split the feature edges the same way so they track the mesh at scale.
    {
        let n = set.edge_verts.len();
        if set.edge_verts_low.len() != n {
            set.edge_verts_low = vec![[0.0; 3]; n].into();
        }
        for (v, vl) in set.edge_verts.iter_mut().zip(set.edge_verts_low.iter_mut()) {
            let ax = v[0] as f64 + vl[0] as f64;
            let ay = v[1] as f64 + vl[1] as f64;
            let az = v[2] as f64 + vl[2] as f64;
            let (hx, hy, hz) = (ax as f32, ay as f32, az as f32);
            *v = [hx, hy, hz];
            *vl = [
                (ax - hx as f64) as f32,
                (ay - hy as f64) as f32,
                (az - hz as f64) as f32,
            ];
        }
    }
    if min_x.is_finite() {
        set.world_aabb = [min_x, min_y, max_x, max_y];
    }
    set.recompute_aabb();
    set
}

/// Build a lightweight placement over immutable block-local geometry.
pub(super) fn transform_block_mesh_lod_set(
    set: &MeshLodSet,
    xform: &document::types::Transform,
) -> MeshLodSet {
    use document::types::Vector3;
    let source = set.instance_source.clone().unwrap_or_else(|| {
        std::sync::Arc::new(model::mesh_model::MeshInstanceSource {
            handle: set.entity_handle().unwrap_or(Handle::new(0)),
            lods: set.lods.clone(),
            triangle_bvhs: model::mesh_model::new_triangle_bvh_slots(set.lods.len()),
            edge_verts: set.edge_verts.clone(),
            edge_verts_low: set.edge_verts_low.clone(),
            curved_gens: set.curved_gens.clone(),
            display_lods: set.display_lods.clone(),
            cut: None,
        })
    });
    let mut bounds = [
        f64::INFINITY,
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for x in [set.world_aabb[0], set.world_aabb[2]] {
        for y in [set.world_aabb[1], set.world_aabb[3]] {
            for z in [set.z_aabb[0], set.z_aabb[1]] {
                let point = xform.apply(Vector3::new(x as f64, y as f64, z as f64));
                for (axis, value) in [point.x, point.y, point.z].into_iter().enumerate() {
                    bounds[axis] = bounds[axis].min(value);
                    bounds[axis + 3] = bounds[axis + 3].max(value);
                }
            }
        }
    }
    MeshLodSet {
        lods: Default::default(),
        triangle_bvhs: Default::default(),
        effective_layer: set.effective_layer.clone(),
        backdrop: set.backdrop,
        material: set.material.clone(),
        face_materials: set.face_materials.clone(),
        visual_style: set.visual_style.clone(),
        complete: set.complete,
        edge_verts: Default::default(),
        edge_verts_low: Default::default(),
        edge_vert_colors: Vec::new(),
        curved_gens: Default::default(),
        metrics: set.metrics,
        brep_snaps: set.brep_snaps.clone(),
        world_aabb: [
            bounds[0] as f32,
            bounds[1] as f32,
            bounds[3] as f32,
            bounds[4] as f32,
        ],
        z_aabb: [bounds[2] as f32, bounds[5] as f32],
        instance_source: Some(source),
        instance_transform: Some(*xform),
        instance_handle: None,
        instance_path: Default::default(),
        instance_color: set.display_color(),
        edge_color: set.edge_color,
        edge_weight_px: set.edge_weight_px,
        instance_aabb: bounds
            .iter()
            .all(|value| value.is_finite())
            .then_some(bounds),
        cached_interaction_aabb: Default::default(),
        display_lods: Default::default(),
    }
}

#[derive(Clone)]
pub(super) struct BlockMeshInherit {
    pub(super) insert_color: [f32; 4],
    layer0_color: [f32; 4],
    insert_material: crate::scene::model::material_model::MeshMaterial,
    layer0_material: crate::scene::model::material_model::MeshMaterial,
}

fn section_frame(
    data: &document::entities::SectionObjectData,
) -> Option<(glam::DVec3, glam::DVec3, glam::DVec3, glam::DVec3)> {
    let first = data.vertices.first()?;
    let last = data.vertices.last()?;
    let origin = glam::DVec3::new(first.x, first.y, first.z);
    let tangent = (glam::DVec3::new(last.x, last.y, last.z) - origin).try_normalize()?;
    let raw_vertical = glam::DVec3::new(
        data.vertical_direction.x,
        data.vertical_direction.y,
        data.vertical_direction.z,
    );
    let vertical = (raw_vertical - tangent * raw_vertical.dot(tangent)).try_normalize()?;
    let base_view = vertical.cross(tangent).try_normalize()?;
    let viewing = if data.flags & 4 != 0 {
        base_view
    } else {
        -base_view
    };
    Some((origin, tangent, vertical, viewing))
}

/// A section object entity (live or not); see `Scene::active_live_section`.
pub(super) fn is_section_object(entity: &EntityType) -> bool {
    matches!(
        entity,
        EntityType::Extended(extended)
            if matches!(
                extended.data,
                document::entities::ExtendedEntityData::SectionObject(_)
            )
    )
}

#[derive(Clone)]
pub(super) struct LiveSection {
    pub(super) data: document::entities::SectionObjectData,
    pub(super) slice_depth: Option<f64>,
}

fn section_plane(
    origin: glam::DVec3,
    tangent: glam::DVec3,
    normal: glam::DVec3,
    body_to_world: Option<&document::types::Transform>,
) -> Option<ocs_geom::space::Plane> {
    let Some(transform) = body_to_world else {
        return ocs_geom::space::Plane::orthonormal(
            origin.to_array(),
            tangent.to_array(),
            normal.to_array(),
        );
    };
    let matrix = transform.matrix.m;
    let linear = document::types::Matrix3::from_rows(
        [matrix[0][0], matrix[0][1], matrix[0][2]],
        [matrix[1][0], matrix[1][1], matrix[1][2]],
        [matrix[2][0], matrix[2][1], matrix[2][2]],
    );
    let inverse = linear.inverse()?;
    let translation = document::types::Vector3::new(matrix[0][3], matrix[1][3], matrix[2][3]);
    let origin = inverse
        .transform_point(document::types::Vector3::new(origin.x, origin.y, origin.z) - translation);
    let tangent = inverse.transform_point(document::types::Vector3::new(
        tangent.x, tangent.y, tangent.z,
    ));
    let normal = linear
        .transpose()
        .transform_point(document::types::Vector3::new(normal.x, normal.y, normal.z));
    ocs_geom::space::Plane::orthonormal(
        [origin.x, origin.y, origin.z],
        [tangent.x, tangent.y, tangent.z],
        [normal.x, normal.y, normal.z],
    )
}

pub(super) fn keep_section_positive(
    body: &ocs_solid::model::Brep,
    plane: ocs_geom::space::Plane,
) -> Result<Option<ocs_solid::model::Brep>, ()> {
    let normal = plane.normal().ok_or(())?;
    // A body wholly on one side, by its box, is decided here: the kernel's
    // slice of a plane that misses the body can hand back the whole body as
    // the front (CLIPBOUNDARY kept bodies beyond its edges, #4373).
    let bounds = ocs_solid::model::aabb(body).ok_or(())?;
    let size = (0..3).map(|axis| bounds.max[axis] - bounds.min[axis]).fold(1.0, f64::max);
    let tolerance = 1e-9 * size;
    let distances: Vec<f64> = (0..8usize)
        .filter_map(|corner| {
            let pick = |axis: usize| if corner >> axis & 1 == 0 { bounds.min[axis] } else { bounds.max[axis] };
            plane.distance_to([pick(0), pick(1), pick(2)])
        })
        .collect();
    if distances.iter().all(|d| *d >= -tolerance) {
        return Ok(Some(body.clone()));
    }
    if distances.iter().all(|d| *d <= tolerance) {
        return Ok(None);
    }
    match ocs_solid::model::slice(body, plane.origin, normal) {
        Ok(Some((_, front))) => Ok(Some(front)),
        Ok(None) => {
            // The plane misses the body, which lies on the side of its centroid (the middle of
            // its box can lie on the other side of a slanting plane).
            let centroid = ocs_solid::model::mass_properties(body).map_err(|_| ())?.centroid;
            Ok((plane.distance_to(centroid).ok_or(())? >= 0.0).then(|| body.clone()))
        }
        Err(_) => Err(()),
    }
}

/// Whether `entity` places the members of blocks as a block reference does.
pub(super) fn places_blocks(entity: &EntityType) -> bool {
    matches!(entity, EntityType::Insert(_)) || crate::entities::arch::places_blocks(entity)
}

impl Scene {
    /// Bring a stale mesh list up to date by redoing only the solids and
    /// INSERTs that changed since it was built. `None` whenever that is not
    /// provably the same as a full rebuild (no replayable journal, a block's
    /// own solid or a section changed), and the caller rebuilds.
    fn patch_mesh_models(
        &self,
        key: &super::state::FillKey,
        target_block: Handle,
        scale: Option<Handle>,
    ) -> Option<Arc<MeshList>> {
        if self.constraint_shading_active() || self.active_live_section(target_block).is_some() {
            return None;
        }
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let (epoch, cached) = {
            let cache = self.caches.mesh_cache.borrow();
            let (epoch, arc) = cache.get(key)?;
            (*epoch, Arc::clone(arc))
        };
        let changes = self.replay_since(epoch)?;
        let mut redo: HashSet<Handle> = HashSet::default();
        let mut inserts: HashSet<Handle> = HashSet::default();
        for (handle, _) in &changes {
            if self.models.block_meshes.contains_key(handle) {
                return None;
            }
            match self.session.document.get_entity(*handle) {
                Some(EntityType::Insert(_)) => {
                    inserts.insert(*handle);
                }
                // Section objects cut the solids they cross.
                Some(EntityType::Extended(_)) => return None,
                _ => {}
            }
            redo.insert(*handle);
        }
        let mut fresh = if inserts.is_empty() {
            Vec::new()
        } else {
            self.instanced_block_meshes(
                &self.view_spec(target_block, None, scale, None, None),
                None,
                Some(&inserts),
            )
        };
        fresh.extend(redo.iter().filter_map(|handle| {
            let set = self.models.meshes.get(handle)?;
            self.solid_model(*handle, set, target_block, None, None, None)
        }));
        let fresh_count = fresh.len();
        let stale = |set: &MeshLodSet| {
            set.instance_handle
                .or_else(|| set.entity_handle())
                .is_some_and(|handle| redo.contains(&handle))
        };
        let arc = if fresh.is_empty() && !cached.iter().any(|set| stale(set)) {
            cached
        } else {
            let mut models: MeshList =
                cached.iter().filter(|set| !stale(set)).cloned().collect();
            models.extend(fresh.into_iter().map(Arc::new));
            Arc::new(models)
        };
        self.caches.mesh_cache
            .borrow_mut()
            .insert(key.clone(), (self.epochs.geometry_epoch, Arc::clone(&arc)));
        if let Some(started) = started {
            crate::perf_record!(
                "[perf] mesh-models patch={:.1}ms hosts={} fresh={} models={}",
                started.elapsed().as_secs_f64() * 1000.0,
                redo.len(),
                fresh_count,
                arc.len(),
            );
        }
        Some(arc)
    }

    pub fn meshes_arc(&self) -> Arc<MeshList> {
        let shaded = self.block_edit.block_edit_block.filter(|_| self.constraint_shading_active());
        if let Some(block) = shaded {
            let _ = self.block_constraint_report(block);
        }
        let target_block = self.content_render_block_handle();
        let key = (
            target_block,
            if self.constraint_shading_active() {
                format!("{}:constraint-status", self.session.current_layout)
            } else {
                self.session.current_layout.clone()
            },
            self.view_walk_sig(target_block),
        );
        {
            let reuse = {
                let mesh_memo = RefCell::new(std::collections::HashMap::new());
                let hosts: std::cell::OnceCell<HashSet<Handle>> = std::cell::OnceCell::new();
                let cache = self.caches.mesh_cache.borrow();
                match cache.get(&key) {
                    // Top-level solids seed self.models.meshes; the instanced_block part
                    // is driven by INSERTs, so an INSERT edit (e.g. a move) must
                    // also invalidate. Block-definition edits route through
                    // bump_geometry (a full delta) and invalidate regardless.
                    // An INSERT can only place a mesh when a block it uses,
                    // directly or nested, holds one; moving an INSERT of plain
                    // geometry keeps this warm.
                    Some((cached_epoch, arc))
                        if self.category_cache_valid(*cached_epoch, CACHE_CATEGORY_MESH, |h| {
                            self.models.meshes.contains_key(&h)
                                // An INSERT that placed solids before the
                                // edit (repointed to a plain block).
                                || hosts
                                    .get_or_init(|| {
                                        arc.iter().filter_map(|set| set.instance_handle).collect()
                                    })
                                    .contains(&h)
                                || match self.session.document.get_entity(h) {
                                    Some(entity) if places_blocks(entity) => {
                                        !self.models.block_meshes.is_empty()
                                            && render_graph::entity_render_block_uses(
                                                &self.session.document,
                                                entity,
                                                self.display_settings.annotation_scale,
                                            )
                                            .into_iter()
                                            .filter(|block_use| block_use.active)
                                            .any(|block_use| {
                                                render_graph::block_contains_mesh(
                                                    &self.session.document,
                                                    &block_use.insert.block_name,
                                                    &mut mesh_memo.borrow_mut(),
                                                )
                                            })
                                    }
                                    Some(EntityType::Extended(extended)) => matches!(
                                        extended.data,
                                        document::entities::ExtendedEntityData::SectionObject(_)
                                    ),
                                    _ => false,
                                }
                        }) =>
                    {
                        Some(Arc::clone(arc))
                    }
                    _ => None,
                }
            };
            if let Some(arc) = reuse {
                if let Some((e, _)) = self.caches.mesh_cache.borrow_mut().get_mut(&key) {
                    *e = self.epochs.geometry_epoch;
                }
                return arc;
            }
        }
        let scale = if self.session.current_layout == "Model" {
            self.displayed_annotation_scale_handle()
        } else {
            self.session.paper_annotation_scale_handle()
        };
        if let Some(arc) = self.patch_mesh_models(&key, target_block, scale) {
            return arc;
        }
        let rebuild_started = crate::perf::enabled().then(iced::time::Instant::now);
        let mut models = self.mesh_models(
            target_block,
            None,
            scale,
            self.annotation_all_visible(),
            None,
        );
        self.shade_constraint_meshes(target_block, &mut models);
        if let Some(started) = rebuild_started {
            crate::perf_record!(
                "[perf] mesh-models rebuild={:.1}ms models={}",
                started.elapsed().as_secs_f64() * 1000.0,
                models.len(),
            );
        }
        let arc = mesh_list(models);
        self.caches.mesh_cache
            .borrow_mut()
            .insert(key, (self.epochs.geometry_epoch, Arc::clone(&arc)));
        arc
    }

    /// The meshes the pointer meets in the view it is in.
    pub(super) fn interaction_meshes_arc(&self) -> Arc<MeshList> {
        let solids = self.interaction_solids_arc();
        if self.interaction_block_handle() != self.content_render_block_handle() {
            return solids;
        }
        let frozen = self.interaction_viewport_frozen_layers().unwrap_or_default().iter().copied().collect();
        let viewport = self.session.active_viewport.unwrap_or(Handle::NULL);
        self.with_arch_bodies(solids, &self.navigation_camera(), viewport, &frozen)
    }

    fn interaction_solids_arc(&self) -> Arc<MeshList> {
        let block = self.interaction_block_handle();
        if self.block_edit.block_edit_block.is_none() && block == self.model_space_block_handle() {
            let Some(frozen) = self.interaction_viewport_frozen_layers() else {
                return self.meshes_arc();
            };
            if frozen.is_empty() {
                return self.meshes_arc();
            }
            let key = self.interaction_space_key();
            if let Some((epoch, cached_key, meshes)) = self.caches.interaction_mesh_cache.borrow().as_ref()
            {
                if *epoch == self.epochs.geometry_epoch && *cached_key == key {
                    return Arc::clone(meshes);
                }
            }
            let frozen: HashSet<Handle> = frozen.iter().copied().collect();
            let viewport = self.session.active_viewport.unwrap_or(Handle::NULL);
            let meshes = self.meshes_for_viewport(viewport, &frozen);
            *self.caches.interaction_mesh_cache.borrow_mut() =
                Some((self.epochs.geometry_epoch, key, Arc::clone(&meshes)));
            return meshes;
        }
        let key = self.interaction_space_key();
        if let Some((epoch, cached_key, meshes)) = self.caches.interaction_mesh_cache.borrow().as_ref() {
            if *epoch == self.epochs.geometry_epoch && *cached_key == key {
                return Arc::clone(meshes);
            }
        }
        // Meshes on the sheet are picked where the sheet places them: at the
        // scale it stores, whatever viewport is picked.
        let meshes = mesh_list(self.mesh_models(
            block,
            None,
            self.interaction_annotation_scale_handle(),
            self.annotation_all_visible(),
            self.session.active_viewport,
        ));
        *self.caches.interaction_mesh_cache.borrow_mut() =
            Some((self.epochs.geometry_epoch, key, Arc::clone(&meshes)));
        meshes
    }

    pub(super) fn mesh_pick_lookup(&self, meshes: &Arc<MeshList>) -> Arc<HashMap<Handle, Vec<u32>>> {
        let source = Arc::as_ptr(meshes) as usize;
        {
            let cache = self.caches.mesh_pick_lookup_cache.borrow();
            if let Some((ptr, weak, lookup)) = cache.as_ref() {
                if *ptr == source
                    && weak
                        .upgrade()
                        .is_some_and(|cached| Arc::ptr_eq(&cached, meshes))
                {
                    return Arc::clone(lookup);
                }
            }
        }
        let mut lookup: HashMap<Handle, Vec<u32>> = HashMap::default();
        for (index, set) in meshes.iter().enumerate() {
            let Some(handle) = set.entity_handle() else {
                continue;
            };
            lookup.entry(handle).or_default().push(index as u32);
        }
        let lookup = Arc::new(lookup);
        *self.caches.mesh_pick_lookup_cache.borrow_mut() =
            Some((source, Arc::downgrade(meshes), Arc::clone(&lookup)));
        lookup
    }

    /// The box around the vertices of each mesh `meshes` draws, in the mesh's
    /// own coordinates, by the mesh's address. A mesh with no vertices, or
    /// with one that is not finite, has none. Measured once for a mesh list:
    /// a selection box asked every solid of the drawing for its vertices on
    /// every pointer move.
    pub(super) fn mesh_pick_boxes(
        &self,
        meshes: &Arc<MeshList>,
    ) -> Arc<rustc_hash::FxHashMap<usize, [glam::DVec3; 2]>> {
        let source = Arc::as_ptr(meshes) as usize;
        {
            let cache = self.caches.mesh_pick_boxes_cache.borrow();
            if let Some((ptr, weak, boxes)) = cache.as_ref() {
                if *ptr == source
                    && weak
                        .upgrade()
                        .is_some_and(|cached| Arc::ptr_eq(&cached, meshes))
                {
                    return Arc::clone(boxes);
                }
            }
        }
        let mut boxes = rustc_hash::FxHashMap::default();
        let mut measured = rustc_hash::FxHashSet::default();
        for set in meshes.iter() {
            let Some(mesh) = set.geometry_lods().first() else {
                continue;
            };
            let address = std::ptr::from_ref(mesh) as usize;
            if measured.insert(address) {
                if let Some(local) = pick::hit_test::mesh_local_box(mesh) {
                    boxes.insert(address, local);
                }
            }
        }
        let boxes = Arc::new(boxes);
        *self.caches.mesh_pick_boxes_cache.borrow_mut() =
            Some((source, Arc::downgrade(meshes), Arc::clone(&boxes)));
        boxes
    }

    /// The mesh a top-level solid is drawn with in `target_block`. `None` when
    /// its layer is off or frozen, or the solid is flagged invisible or
    /// isolated-hidden (mirroring the 2D wire path), or when its layer is
    /// frozen in the requesting viewport.
    pub(super) fn solid_model(
        &self,
        handle: Handle,
        set: &MeshLodSet,
        target_block: Handle,
        frozen: Option<&HashSet<Handle>>,
        viewport: Option<Handle>,
        live_section: Option<&LiveSection>,
    ) -> Option<MeshLodSet> {
        if !self.mesh_entity_visible(handle) {
            return None;
        }
        let common = self.session.document.get_entity(handle)?.common();
        if self.entity_layer_frozen_in(handle, &common.layer, frozen)
            || !self.belongs_to_visible_block(handle, common.owner_handle, target_block)
        {
            return None;
        }
        let mut set = if let Some(section) = live_section {
            match self.sectioned_body(handle, section) {
                Ok(Some(body)) => self
                    .prepare_solid_model_display(handle, &body)
                    .map(|display| display.0)
                    .unwrap_or_else(|| set.clone()),
                Ok(None) => return None,
                Err(()) => set.clone(),
            }
        } else {
            set.clone()
        };
        if let Some(entity) = self.session.document.get_entity(handle) {
            set.backdrop = backdrop::is_backdrop(entity);
            let style = crate::scene::view::render::render_style_for_viewport(
                &self.session.document,
                entity,
                viewport,
            );
            // Colour 7 lines contrast with what the solid is drawn
            // on; shaded faces keep the colour so they still read as
            // lit. White edges on a white sheet hid a wireframe solid
            // in a layout viewport. (#1446)
            let edge = crate::scene::view::render::adapt_to_bg(style.0, self.current_bg());
            set.edge_color = Some(edge);
            let attached_material = set
                .material
                .as_ref()
                .is_some_and(|material| material.handle.is_some());
            // The object's own transparency, on top of its material's.
            let alpha = style.0[3] * set.material.as_ref().map_or(1.0, |material| material.opacity);
            for mesh in &mut set.lods {
                if !attached_material {
                    mesh.color[0..3].copy_from_slice(&style.0[0..3]);
                }
                mesh.color[3] = alpha;
            }
            if let Some(material) = set.material.as_mut() {
                if !attached_material {
                    material.diffuse[0..3].copy_from_slice(&style.0[0..3]);
                }
                material.diffuse[3] = alpha;
            }
        }
        // The style colours above took the place of the faded ones: outside the
        // working set of REFEDIT the solid fades here again (#6389). The faces
        // of one with a material of its own are still faded
        // (`recolor_meshes`), and only their edges are left.
        let bg = self.current_bg();
        let outside = self
            .session
            .visibility
            .refedit_keep
            .as_ref()
            .is_some_and(|keep| !keep.contains(&handle));
        if outside {
            let own_material = set
                .material
                .as_ref()
                .is_some_and(|material| material.handle.is_some());
            let fade = |color| {
                crate::scene::cache::block_cache::refedit_fade(
                    color,
                    bg,
                    self.display_settings.display_options,
                )
            };
            if !own_material {
                for mesh in &mut set.lods {
                    mesh.color = fade(mesh.color);
                }
                if let Some(material) = set.material.as_mut() {
                    material.diffuse = fade(material.diffuse);
                }
            }
            set.edge_color = set.edge_color.map(fade);
        }
        if self.visibility_revealed(handle) {
            let fade = |color| crate::scene::cache::block_cache::fade_toward_bg(color, bg);
            for mesh in &mut set.lods {
                mesh.color = fade(mesh.color);
            }
            if let Some(material) = set.material.as_mut() {
                material.diffuse = fade(material.diffuse);
            }
            // The edges carry their own colour now; fade them too.
            set.edge_color = set.edge_color.map(fade);
        }
        Some(set)
    }

    /// Solid-mesh set (top-level + block-instanced), optionally dropping those
    /// whose layer is frozen in a content viewport (`frozen`). `None` reproduces
    /// the full set.
    fn mesh_models(
        &self,
        target_block: Handle,
        frozen: Option<&HashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
    ) -> Vec<MeshLodSet> {
        let live_section = self.active_live_section(target_block);
        let mut all: Vec<MeshLodSet> = self
            .models.meshes
            .iter()
            .filter_map(|(&handle, set)| {
                self.solid_model(handle, set, target_block, frozen, viewport, live_section.as_ref())
            })
            .collect();
        // Block-definition solids are instanced per INSERT of the ACTIVE space's
        // block so a block placed at an INSERT scale renders at the right size
        // (#123) — model space normally, the edited block in a BEDIT editor so
        // model-space solids don't leak into it (#261).
        let view = ViewSpec {
            all_visible,
            ..self.view_spec(target_block, None, annotation_scale_handle, frozen, viewport)
        };
        all.extend(self.instanced_block_meshes(&view, live_section.as_ref(), None));
        all
    }

    /// The planes a live section keeps the positive side of, in model space,
    /// as `[nx, ny, nz, d]` with `n·p + d >= 0` kept: what point clouds are
    /// clipped by, as solids are cut.
    pub fn live_section_clip_planes(&self) -> Vec<[f64; 4]> {
        let Some(section) = self.active_live_section(self.model_space_block_handle()) else {
            return Vec::new();
        };
        Self::section_planes(&section.data, section.slice_depth, None)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|plane| {
                let normal = glam::DVec3::from(plane.normal()?).normalize_or_zero();
                (normal != glam::DVec3::ZERO).then(|| {
                    let d = -normal.dot(glam::DVec3::from(plane.origin));
                    [normal.x, normal.y, normal.z, d]
                })
            })
            .collect()
    }

    pub(super) fn active_live_section(&self, target_block: Handle) -> Option<LiveSection> {
        if !self.has_section_objects() {
            return None;
        }
        self.session.document
            .entities()
            .filter_map(|entity| {
                let EntityType::Extended(extended) = entity else {
                    return None;
                };
                let document::entities::ExtendedEntityData::SectionObject(data) = &extended.data
                else {
                    return None;
                };
                let owner = extended.common.owner_handle;
                (data.flags & 1 != 0
                    && !extended.common.invisible
                    && (owner.is_null() || owner == target_block))
                    .then(|| LiveSection {
                        data: data.clone(),
                        slice_depth: crate::entities::extended::section_is_slice(extended).then(
                            || {
                                crate::entities::extended::section_slice_depth(extended)
                                    .unwrap_or(0.0)
                            },
                        ),
                    })
            })
            .last()
    }

    pub(super) fn sectioned_body(
        &self,
        handle: Handle,
        section: &LiveSection,
    ) -> Result<Option<ocs_solid::model::Brep>, ()> {
        let body = self.section_source_body(handle).ok_or(())?;
        Self::section_body(&body, &section.data, section.slice_depth, None)
    }

    /// Build a temporary entity whose wire data matches the live-section body.
    /// The document entity stays unchanged so disabling the section restores
    /// the complete source geometry and saving never persists the clipped body.
    pub(super) fn sectioned_wire_entity(
        &self,
        handle: Handle,
        section: &LiveSection,
    ) -> Result<Option<EntityType>, ()> {
        let Some(body) = self.sectioned_body(handle, section)? else {
            return Ok(None);
        };
        let (_, wires, center) = self.prepare_solid_model_display(handle, &body).ok_or(())?;
        let mut entity = self.session.document.get_entity(handle).cloned().ok_or(())?;
        let reference = document::types::Vector3::new(center[0], center[1], center[2]);
        match &mut entity {
            EntityType::Solid3D(solid) => {
                solid.point_of_reference = reference;
                solid.wires = wires;
                solid.silhouettes.clear();
            }
            EntityType::Surface(surface) => {
                surface.point_of_reference = reference;
                surface.wires = wires;
                surface.silhouettes.clear();
            }
            EntityType::Region(region) => {
                region.point_of_reference = reference;
                region.wires = wires;
                region.silhouettes.clear();
            }
            EntityType::Body(body) => {
                body.point_of_reference = reference;
                body.wires = wires;
                body.silhouettes.clear();
            }
            // The cut mesh is drawn as the solid it bounds.
            EntityType::Mesh(_) | EntityType::PolygonMesh(_) | EntityType::PolyfaceMesh(_) => {
                let mut solid = document::entities::Solid3D::new();
                solid.common = entity.common().clone();
                solid.point_of_reference = reference;
                solid.wires = wires;
                entity = EntityType::Solid3D(Box::new(solid));
            }
            _ => return Err(()),
        }
        Ok(Some(entity))
    }

    pub(super) fn section_source_body(
        &self,
        handle: Handle,
    ) -> Option<std::borrow::Cow<'_, ocs_solid::model::Brep>> {
        if let Some(body) = self.models.solid_models.get(&handle) {
            return Some(std::borrow::Cow::Borrowed(body));
        }
        let body = match self.session.document.get_entity(handle) {
            Some(EntityType::Solid3D(solid)) => {
                crate::scene::convert::solid3d_tess::solid_record(solid)
            }
            Some(EntityType::Region(region)) => {
                crate::scene::convert::solid3d_tess::region_record(region)
            }
            Some(EntityType::Body(body)) => {
                crate::scene::convert::solid3d_tess::acis_record(&body.acis_data)
            }
            Some(EntityType::Surface(surface)) => {
                crate::scene::convert::solid3d_tess::surface_record(surface)
            }
            // A mesh that closes a volume is cut as the solid it bounds.
            Some(
                mesh @ (EntityType::Mesh(_)
                | EntityType::PolygonMesh(_)
                | EntityType::PolyfaceMesh(_)),
            ) => crate::entities::mesh::closed_mesh_body(mesh),
            _ => None,
        }?;
        Some(std::borrow::Cow::Owned(body))
    }

    pub(super) fn section_body(
        body: &ocs_solid::model::Brep,
        data: &document::entities::SectionObjectData,
        slice_depth: Option<f64>,
        body_to_world: Option<&document::types::Transform>,
    ) -> Result<Option<ocs_solid::model::Brep>, ()> {
        let planes = Self::section_planes(data, slice_depth, body_to_world).ok_or(())?;
        let mut current = body.clone();
        for plane in planes {
            match keep_section_positive(&current, plane)? {
                Some(next) => current = next,
                None => return Ok(None),
            }
        }
        Ok(Some(current))
    }

    /// The planes bounding what section `data` keeps, each facing inward:
    /// the section plane, then the back of a slice, the ends of a boundary
    /// and the top and bottom of a volume.
    pub(super) fn section_planes(
        data: &document::entities::SectionObjectData,
        slice_depth: Option<f64>,
        body_to_world: Option<&document::types::Transform>,
    ) -> Option<Vec<ocs_geom::space::Plane>> {
        let (origin, tangent, vertical, viewing) = section_frame(data)?;
        let mut planes = vec![section_plane(origin, tangent, viewing, body_to_world)?];
        if data.state == 1 && slice_depth.is_none() {
            return Some(planes);
        }

        let depth = slice_depth.unwrap_or_else(|| {
            data.vertices
                .first()
                .zip(data.back_line_vertices.first())
                .map_or(0.0, |(front, back)| {
                    (glam::DVec3::new(back.x, back.y, back.z)
                        - glam::DVec3::new(front.x, front.y, front.z))
                    .dot(viewing)
                    .abs()
                })
        });
        if depth <= 1e-12 {
            return Some(planes);
        }
        planes.push(section_plane(
            origin + viewing * depth,
            tangent,
            -viewing,
            body_to_world,
        )?);
        if data.state == 1 {
            return Some(planes);
        }

        let first = data.vertices.first()?;
        let last = data.vertices.last()?;
        let first = glam::DVec3::new(first.x, first.y, first.z);
        let last = glam::DVec3::new(last.x, last.y, last.z);
        if (last - first).length() <= 1e-12 {
            return Some(planes);
        }
        planes.push(section_plane(first, vertical, tangent, body_to_world)?);
        planes.push(section_plane(last, vertical, -tangent, body_to_world)?);
        if data.state != 4 {
            return Some(planes);
        }

        planes.push(section_plane(
            origin - vertical * data.bottom_height,
            tangent,
            vertical,
            body_to_world,
        )?);
        planes.push(section_plane(
            origin + vertical * data.top_height,
            tangent,
            -vertical,
            body_to_world,
        )?);
        Some(planes)
    }

    /// Solid meshes for a content viewport, with its frozen layers removed.
    pub fn meshes_for_viewport(
        &self,
        viewport: Handle,
        frozen: &HashSet<Handle>,
    ) -> Arc<MeshList> {
        if viewport.is_null() && frozen.is_empty() {
            return self.meshes_arc();
        }
        let target_block = self.content_render_block_handle();
        let scale = self.viewport_scale_handle(viewport).filter(|_| self.solids_follow_scale());
        let all_visible = self.annotation_all_visible();
        let context_sig = scale.map_or(0, |handle| handle.value())
            ^ u64::from(all_visible).rotate_left(61)
            ^ self.viewport_style_key(Some(viewport)).rotate_left(23);
        let layer_walk =
            self.render_space_layer_walk(target_block, (!viewport.is_null()).then_some(viewport));
        let sig = Self::frozen_layers_sig(frozen) ^ context_sig ^ Self::layer_walk_sig(layer_walk);
        let key = (target_block, self.session.current_layout.clone(), sig);
        // Still the answer while no solid and no reference that may place one
        // changed, as for the view's own list (`meshes_arc`): an edit of a
        // line or a layer switched off rebuilt every viewport's solids
        // (~60 ms each on a large sheet).
        let reuse = {
            let mesh_memo = RefCell::new(std::collections::HashMap::new());
            match self.caches.frozen_mesh_cache.borrow().get(&key) {
                Some((cached_epoch, arc))
                    if self.category_cache_valid(*cached_epoch, CACHE_CATEGORY_MESH, |h| {
                        self.models.meshes.contains_key(&h)
                            || arc.iter().any(|set| set.instance_handle == Some(h))
                            || match self.session.document.get_entity(h) {
                                Some(entity) if places_blocks(entity) => {
                                    !self.models.block_meshes.is_empty()
                                        && render_graph::entity_render_block_uses(
                                            &self.session.document,
                                            entity,
                                            self.display_settings.annotation_scale,
                                        )
                                        .into_iter()
                                        .filter(|block_use| block_use.active)
                                        .any(|block_use| {
                                            render_graph::block_contains_mesh(
                                                &self.session.document,
                                                &block_use.insert.block_name,
                                                &mut mesh_memo.borrow_mut(),
                                            )
                                        })
                                }
                                Some(EntityType::Extended(extended)) => matches!(
                                    extended.data,
                                    document::entities::ExtendedEntityData::SectionObject(_)
                                ),
                                _ => false,
                            }
                    }) =>
                {
                    Some(Arc::clone(arc))
                }
                _ => None,
            }
        };
        if let Some(arc) = reuse {
            if let Some((e, _)) = self.caches.frozen_mesh_cache.borrow_mut().get_mut(&key) {
                *e = self.epochs.geometry_epoch;
            }
            return arc;
        }
        let arc = mesh_list(self.mesh_models(
            target_block,
            Some(frozen),
            scale,
            all_visible,
            Some(viewport),
        ));
        self.caches.frozen_mesh_cache
            .borrow_mut()
            .insert(key, (self.epochs.geometry_epoch, Arc::clone(&arc)));
        arc
    }

    /// File-backed visibility shared by top-level and block-definition meshes.
    /// Object isolation is intentionally absent: a retained INSERT must retain
    /// every visible child of its block definition.
    fn mesh_definition_entity_visible(&self, handle: Handle) -> bool {
        let Some(c) = self.session.document.get_entity(handle).map(|e| e.common()) else {
            return false;
        };
        if self.display_entity_invisible(c) {
            return false;
        }
        !self.entity_layer_hidden(handle, &c.layer)
    }

    /// Visibility test for a top-level solid mesh entity, mirroring the direct
    /// 2D wire path.
    pub(super) fn mesh_entity_visible(&self, handle: Handle) -> bool {
        if !self.mesh_definition_entity_visible(handle) {
            return false;
        }
        if self.entity_temporarily_hidden(handle) {
            return false;
        }
        true
    }

    /// The box of a solid in a block definition, as that has it, by what is drawn of it.
    pub fn block_solid_bounds(&self, handle: Handle) -> Option<([f64; 3], [f64; 3])> {
        let set = self.models.block_meshes.get(&handle)?;
        let ([x0, y0, x1, y1], [z0, z1]) = (set.world_aabb, set.z_aabb);
        Some(([x0, y0, z0].map(f64::from), [x1, y1, z1].map(f64::from)))
    }

    /// One transformed mesh per block-definition solid instance reached from an
    /// INSERT owned by the block of `view`. Nested INSERTs accumulate their
    /// transform. Empty when no block solids exist. (#123)
    pub(super) fn instanced_block_meshes(
        &self,
        view: &ViewSpec,
        live_section: Option<&LiveSection>,
        // `Some`: only the placements of these INSERTs, as when patching a
        // cached list after they changed.
        targets: Option<&HashSet<Handle>>,
    ) -> Vec<MeshLodSet> {
        let &ViewSpec {
            block: layout_block,
            frozen,
            annotation_scale: annotation_scale_handle,
            all_visible,
            style_viewport: viewport,
            ..
        } = view;
        if self.models.block_meshes.is_empty() {
            return Vec::new();
        }
        // A drawing whose solids sit in blocks this space never references
        // walked every reference of it to find nothing (~60 ms on each list
        // asked for: a sheet, each viewport). Ask its references first.
        if targets.is_none() && !self.block_places_meshes(layout_block) {
            return Vec::new();
        }
        let depth_map = self.draw_depth_map();
        let visibility_reveal = self.visibility_reveal_handles();
        let layer_walk = self.render_space_layer_walk(layout_block, viewport);
        let graph = render_graph::RenderSceneGraph::new(
            &self.session.document,
            frozen,
            annotation_scale_handle,
            all_visible,
            depth_map.as_ref(),
        )
        .with_refedit_placements(&self.caches.refedit_placements)
        .with_visibility_reveal(&visibility_reveal)
        .with_layer_walk(layer_walk)
        .with_annotation_scale(self.display_settings.annotation_scale)
        .with_viewport(viewport);
        let mut out = Vec::new();
        // Skip block subtrees that hold no mesh at all, the way the instanced
        // hatch walk skips hatch-free ones. Without it every INSERT's whole
        // definition tree is enumerated to ask, which on a drawing whose
        // blocks carry no solids is ~795 ms spent producing nothing. The
        // presence test is memoised across instances by block name.
        let mut mesh_block_memo = std::collections::HashMap::new();
        let mut cut_solids = model::mesh_cut::CutSolids::default();
        graph.walk_root(
            self.render_scene_root(layout_block),
            |entity, context| {
                if context.is_instanced() {
                    return self.models.block_meshes.contains_key(&entity.common().handle)
                        || render_graph::member_leads_to_kind(
                            &self.session.document,
                            entity,
                            &mut mesh_block_memo,
                            &render_graph::draws_through_mesh_cache,
                        );
                }
                let handle = entity.common().handle;
                if self.entity_temporarily_hidden(handle) {
                    return false;
                }
                if !targets.is_none_or(|targets| {
                    matches!(entity, EntityType::Insert(_)) && targets.contains(&handle)
                }) {
                    return false;
                }
                // The graph walks at `self.display_settings.annotation_scale`, so the presence
                // test has to resolve representations at that same scale: at
                // a different one an annotative INSERT can resolve to another
                // block, and skipping on that answer would hide real meshes.
                let block_uses: Vec<_> = render_graph::entity_render_block_uses(
                    &self.session.document,
                    entity,
                    self.display_settings.annotation_scale,
                )
                .into_iter()
                .filter(|block_use| block_use.active)
                .collect();
                block_uses.is_empty()
                    || block_uses.into_iter().any(|block_use| {
                        render_graph::block_contains_mesh(
                            &self.session.document,
                            &block_use.insert.block_name,
                            &mut mesh_block_memo,
                        )
                    })
            },
            |entity, context| {
                if !context.is_instanced() {
                    return;
                }
                let handle = entity.common().handle;
                let Some(original) = self.models.block_meshes.get(&handle) else {
                    return;
                };
                let sectioned;
                let set = if let Some((section, body)) = live_section.and_then(|section| {
                    self.section_source_body(handle).map(|body| (section, body))
                }) {
                    match Self::section_body(
                        &body,
                        &section.data,
                        section.slice_depth,
                        Some(&context.transform),
                    ) {
                        Ok(Some(body)) => {
                            if let Some((mut mesh, _, _)) =
                                self.prepare_solid_model_display(handle, &body)
                            {
                                mesh.prepare_instance_source(handle);
                                sectioned = mesh;
                                &sectioned
                            } else {
                                original
                            }
                        }
                        Ok(None) => return,
                        Err(()) => original,
                    }
                } else {
                    original
                };
                let Some(set) = cut_solids.shown(set, context) else {
                    return;
                };
                let mut transformed = transform_block_mesh_lod_set(set, &context.transform);
                self.color_instanced_mesh(&mut transformed, set, entity, context);
                transformed.edge_weight_px =
                    Some(context.style_for(&self.session.document, entity).3);
                transformed.instance_handle = Some(context.root_handle);
                transformed.instance_path = context.insert_handles();
                transformed.backdrop = backdrop::is_backdrop_in(entity, &context.insert_path);
                transformed.effective_layer = Some(std::sync::Arc::from(
                    context.effective_layer(&entity.common().layer),
                ));
                out.push(transformed);
            },
        );
        out
    }

    /// Whether an active block reference among the members of `layout_block`
    /// leads to a solid or mesh.
    fn block_places_meshes(&self, layout_block: Handle) -> bool {
        let document = &self.session.document;
        let mut memo = std::collections::HashMap::new();
        let members = self.block_members();
        members.1.get(&layout_block).is_none_or(|handles| {
            handles.iter().any(|&handle| match document.get_entity(handle) {
                Some(entity) if places_blocks(entity) => {
                    render_graph::entity_render_block_uses(
                        document,
                        entity,
                        self.display_settings.annotation_scale,
                    )
                    .into_iter()
                    .filter(|block_use| block_use.active)
                    .any(|block_use| {
                        render_graph::block_contains_mesh(document, &block_use.insert.block_name, &mut memo)
                    })
                }
                _ => false,
            })
        })
    }

    /// Colours a mesh a reference places: with what the block's member
    /// inherits, its material, and the tints of counting and revealing.
    fn color_instanced_mesh(
        &self,
        transformed: &mut MeshLodSet,
        set: &MeshLodSet,
        entity: &EntityType,
        context: &render_graph::InstanceContext,
    ) {
        let inherit = self.mesh_inherit_for_path(&context.insert_path);
        let own_alpha = set.display_color().map_or(1.0, |color| color[3]);
        let override_color =
            self.block_mesh_override_color(entity, entity.common().handle, inherit.as_ref(), own_alpha);
        // As `solid_model` colours the edges of a solid outside a block: in the colour
        // of the object, not its material's, and colour 7 in contrast with what it is
        // drawn on. White edges hid a block's bodies on a white sheet.
        transformed.edge_color = override_color
            .or(set.edge_color)
            .or(set.display_color())
            .map(|color| crate::scene::view::render::adapt_to_bg(color, self.current_bg()));
        if let Some(color) = override_color {
            transformed.instance_color = Some(color);
            if let Some(material) = transformed.material.as_mut() {
                if material.handle.is_none() {
                    material.diffuse = color;
                }
            }
        }
        if let Some(mut material) =
            self.block_mesh_override_material(entity, inherit.as_ref())
        {
            // A material that takes the object's colour takes this
            // child's, not the insert's it was resolved with.
            if material.diffuse_by_object {
                if let Some(own) = transformed.instance_color.or(set.display_color()) {
                    material.diffuse = [own[0], own[1], own[2], material.diffuse[3]];
                    let own = crate::scene::view::render::adapt_to_bg(own, self.current_bg());
                    material.ambient = [own[0], own[1], own[2]];
                }
            }
            material.apply_to_with_face_overrides(
                transformed,
                &self.session.document,
                self.models.material_base_dir.as_deref(),
            );
        }
        if self.highlights.count_display.is_some() || self.visibility_revealed(context.root_handle) {
            let own = transformed
                .instance_color
                .or(set.display_color())
                .unwrap_or([1.0; 4]);
            let color = self.count_color(context.root_handle, own, self.current_bg());
            transformed.instance_color = Some(color);
            // A material pinned the edges to the object's colour.
            if transformed.edge_color.is_some() {
                transformed.edge_color = Some(color);
            }
            if let Some(material) = transformed.material.as_mut() {
                material.diffuse = color;
            }
        }
    }

    pub(super) fn mesh_inherit_for_path(&self, path: &[DxfInsert]) -> Option<BlockMeshInherit> {
        let first = path.first()?;
        let entity = EntityType::Insert(Box::new(first.clone()));
        // The faces keep colour 7 on a light background, as those of a solid
        // outside a block do (`solid_model`): black ones show no shading
        // (#6388). The edges contrast with what they are drawn on, and the
        // materials (their ambient light) are resolved with that colour too.
        let bg = self.current_bg();
        let shown = |color| crate::scene::view::render::adapt_to_bg(color, bg);
        let insert_color =
            crate::scene::view::render::render_style_for(&self.session.document, &entity).0;
        let layer0_color =
            crate::scene::view::render::layer_render_style(&self.session.document, &first.common.layer)
                .color;
        let mut inherit = BlockMeshInherit {
            insert_color,
            layer0_color,
            insert_material: crate::scene::model::material_model::resolve_material_with_base(
                &self.session.document,
                &entity,
                shown(insert_color),
                None,
                self.models.material_base_dir.as_deref(),
            ),
            layer0_material: crate::scene::model::material_model::resolve_layer_material_with_base(
                &self.session.document,
                &first.common.layer,
                shown(layer0_color),
                self.models.material_base_dir.as_deref(),
            ),
        };
        for insert in &path[1..] {
            inherit = self.chain_mesh_inherit(insert, &inherit);
        }
        Some(inherit)
    }

    /// Chain block-child colour inheritance into a nested INSERT, mirroring
    /// `expand_insert`: ByBlock keeps the parent source; a nested insert on
    /// layer "0" with ByLayer colour adopts the parent layer-0 target; else it
    /// uses its own resolved colour / layer.
    fn chain_mesh_inherit(
        &self,
        ins: &document::entities::Insert,
        parent: &BlockMeshInherit,
    ) -> BlockMeshInherit {
        use document::types::Color;
        let bg = self.current_bg();
        let shown = |color| crate::scene::view::render::adapt_to_bg(color, bg);
        let on_l0 = crate::scene::view::render::is_effective_layer_zero(&ins.common.layer);
        let insert_entity = EntityType::Insert(Box::new(ins.clone()));
        let has_book_color =
            crate::scene::view::render::has_resolved_book_color(&self.session.document, &insert_entity);
        let child_ins_color = if !has_book_color && ins.common.color == Color::ByBlock {
            parent.insert_color
        } else if !has_book_color && on_l0 && ins.common.color == Color::ByLayer {
            parent.layer0_color
        } else {
            crate::scene::view::render::render_style_for(&self.session.document, &insert_entity).0
        };
        let child_l0 = if on_l0 {
            parent.layer0_color
        } else {
            crate::scene::view::render::layer_render_style(&self.session.document, &ins.common.layer)
                .color
        };
        let child_insert_material = if ins.common.material_flags == 1 {
            parent.insert_material.clone()
        } else if on_l0 && ins.common.material_flags == 0 {
            parent.layer0_material.clone()
        } else {
            crate::scene::model::material_model::resolve_material_with_base(
                &self.session.document,
                &insert_entity,
                shown(child_ins_color),
                Some(&parent.insert_material),
                self.models.material_base_dir.as_deref(),
            )
        };
        let child_l0_material = if on_l0 {
            parent.layer0_material.clone()
        } else {
            crate::scene::model::material_model::resolve_layer_material_with_base(
                &self.session.document,
                &ins.common.layer,
                shown(child_l0),
                self.models.material_base_dir.as_deref(),
            )
        };
        BlockMeshInherit {
            insert_color: child_ins_color,
            layer0_color: child_l0,
            insert_material: child_insert_material,
            layer0_material: child_l0_material,
        }
    }

    /// Per-instance colour override for a block-internal solid mesh: ByBlock →
    /// insert colour, layer-0 + ByLayer → insert-layer colour, a colour the
    /// background turned → that colour, else `None` (keep the cached one). Applies the same REFEDIT fade as
    /// `recolor_meshes`, keyed on the inner solid handle. (#221)
    pub(super) fn block_mesh_override_color(
        &self,
        e: &EntityType,
        h: Handle,
        inherit: Option<&BlockMeshInherit>,
        own_alpha: f32,
    ) -> Option<[f32; 4]> {
        let inherit = inherit?;
        use document::types::Color;
        let common = e.common();
        let on_l0 = crate::scene::view::render::is_effective_layer_zero(&common.layer);
        let has_book_color = crate::scene::view::render::has_resolved_book_color(&self.session.document, e);
        let mut c = if !has_book_color && common.color == Color::ByBlock {
            inherit.insert_color
        } else if !has_book_color && on_l0 && common.color == Color::ByLayer {
            // Inherit the insert layer's RGB but keep the solid's own alpha,
            // matching the wire/hatch path (render_style_for_block_sub).
            [
                inherit.layer0_color[0],
                inherit.layer0_color[1],
                inherit.layer0_color[2],
                own_alpha,
            ]
        } else {
            // Its own colour is on the mesh already, turned black or white
            // where that contrasts with the background: the faces take the
            // colour itself back (#6388).
            let own = crate::scene::view::render::render_style_for(&self.session.document, e).0;
            if crate::scene::view::render::adapt_to_bg(own, self.current_bg()) == own {
                return None;
            }
            [own[0], own[1], own[2], own_alpha]
        };
        if let Some(keep) = &self.session.visibility.refedit_keep {
            if !keep.contains(&h) {
                c = crate::scene::cache::block_cache::refedit_fade(c, self.current_bg(), self.display_settings.display_options);
            }
        }
        Some(c)
    }

    fn block_mesh_override_material(
        &self,
        entity: &EntityType,
        inherit: Option<&BlockMeshInherit>,
    ) -> Option<crate::scene::model::material_model::MeshMaterial> {
        let inherit = inherit?;
        let common = entity.common();
        if common.material_flags == 1 {
            Some(inherit.insert_material.clone())
        } else if common.material_flags == 0
            && crate::scene::view::render::is_effective_layer_zero(&common.layer)
        {
            Some(inherit.layer0_material.clone())
        } else {
            None
        }
    }
}
