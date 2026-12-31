// Many meshes packed into few GPU buffers.

use super::*;
use crate::scene::pipeline::gpu_budget;

/// The meshes to draw, split by material and colour. `handles` keeps those of
/// the named objects only.
fn batch_parts<'a>(
    sets: &'a [impl std::borrow::Borrow<MeshLodSet>],
    handles: Option<&rustc_hash::FxHashSet<document::Handle>>,
) -> Vec<MeshBatchPart<'a>> {
    let mut ordered: Vec<MeshBatchPart<'_>> = Vec::new();
    type SourceIndices = (
        std::sync::Arc<[u32]>,
        u64,
        [Option<std::sync::Arc<[u32]>>; 2],
    );
    let mut source_indices: rustc_hash::FxHashMap<(bool, u64), SourceIndices> =
        rustc_hash::FxHashMap::default();
    let mut face_partitions: rustc_hash::FxHashMap<FacePartitionKey, Vec<CachedFacePart<'_>>> =
        rustc_hash::FxHashMap::default();
    for set in sets {
        let set: &MeshLodSet = set.borrow();
        let Some(mesh) = set
            .geometry_lods()
            .iter()
            .find(|mesh| !mesh.indices.is_empty())
        else {
            continue;
        };
        let display_handle = set.entity_handle();
        if handles
            .is_some_and(|wanted| display_handle.is_none_or(|handle| !wanted.contains(&handle)))
        {
            continue;
        }
        let display_color = set.display_color().unwrap_or(mesh.color);
        let source_identity = set.instance_source.as_ref().map_or_else(
            || (false, mesh as *const MeshModel as usize as u64),
            |source| (true, source.key()),
        );
        let triangle_count = mesh.indices.len() / 3;
        let has_face_materials = mesh.triangle_material_handles.len() == triangle_count
            && !set.face_materials.is_empty();
        let has_face_colors = mesh.triangle_colors.len() == triangle_count
            && mesh.triangle_colors.iter().any(Option::is_some);
        let include_faces = set
            .visual_style
            .as_ref()
            .is_none_or(|style| style.face_visible());
        let include_edges = set
            .visual_style
            .as_ref()
            .is_none_or(|style| style.edges_visible());
        if !has_face_materials && !has_face_colors {
            let base_color = set
                .material
                .as_ref()
                .map_or(display_color, |material| material.diffuse);
            let color = set
                .visual_style
                .as_ref()
                .map_or(base_color, |style| style.face_color(base_color));
            let (shared_indices, shared_hash, lods) = source_indices
                .entry(source_identity)
                .or_insert_with(|| {
                    let indices = optimize_triangle_indices(&mesh.indices, mesh.verts.len());
                    let hash = index_hash(indices.as_ref());
                    let lods = [1, 2].map(|level| {
                        set.display_lod(level)
                            .map(|lod| optimize_triangle_indices(&lod.indices, mesh.verts.len()))
                    });
                    (indices, hash, lods)
                })
                .clone();
            ordered.push(MeshBatchPart {
                set,
                mesh,
                uv_mesh: mesh,
                entity_handle: display_handle,
                display_color,
                material: set.material.as_ref(),
                color,
                indices: shared_indices,
                index_hash: shared_hash,
                lods,
                include_faces,
                include_edges,
                part_slot: 0,
            });
            continue;
        }
        let mut face_materials: Vec<_> = set
            .face_materials
            .iter()
            .map(|(handle, material)| {
                (
                    handle.value(),
                    material_key(Some(material), material.diffuse),
                )
            })
            .collect();
        face_materials.sort_by_key(|(handle, _)| *handle);
        let partition_key = FacePartitionKey {
            instanced: source_identity.0,
            source: source_identity.1,
            base_material: material_key(set.material.as_ref(), display_color),
            face_materials,
            visual_style: visual_style_partition_key(set.visual_style.as_ref()),
            display_color: display_color.map(f32::to_bits),
            include_faces,
            include_edges,
        };
        let cached_parts = if let Some(parts) = face_partitions.get(&partition_key) {
            parts.clone()
        } else {
            let parts = face_parts(set, mesh, has_face_materials, has_face_colors);
            face_partitions.insert(partition_key, parts.clone());
            parts
        };
        for (part_index, part) in cached_parts.into_iter().enumerate() {
            ordered.push(MeshBatchPart {
                set,
                mesh,
                uv_mesh: mesh,
                entity_handle: display_handle,
                display_color,
                material: part.material,
                color: part.color,
                indices: part.indices,
                index_hash: part.index_hash,
                lods: part.lods,
                include_faces,
                include_edges: include_edges && part_index == 0,
                part_slot: part_index as u32,
            });
        }
    }
    ordered
}

/// The triangles of one look: its material, its colour, and their indices.
type LookTriangles<'a> =
    (Option<&'a crate::scene::model::material_model::MeshMaterial>, [f32; 4], Vec<u32>);

/// The triangles of a mesh whose faces have materials or colours of their own,
/// a part for each.
fn face_parts<'a>(
    set: &'a MeshLodSet,
    mesh: &MeshModel,
    has_face_materials: bool,
    has_face_colors: bool,
) -> Vec<CachedFacePart<'a>> {
    let mut groups: std::collections::BTreeMap<MaterialBatchKey, LookTriangles<'_>> =
        std::collections::BTreeMap::new();
    // A triangle's material and colour, from the per-triangle lists
    // of the full mesh or of a display LOD.
    let style = |handles: &[Option<document::Handle>],
                 colors: &[Option<[f32; 4]>],
                 triangle: usize| {
        let handles = if has_face_materials { handles } else { &[] };
        let colors = if has_face_colors { colors } else { &[] };
        set.triangle_look(handles, colors, triangle)
    };
    for (triangle, indices) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        let (material, color) = style(
            &mesh.triangle_material_handles,
            &mesh.triangle_colors,
            triangle,
        );
        groups
            .entry(material_key(material, color))
            .or_insert_with(|| (material, color, Vec::new()))
            .2
            .extend_from_slice(indices);
    }
    // The same grouping of each display LOD's triangles.
    let lod_groups = [1, 2].map(|level| {
        let lod = set.display_lod(level)?;
        let mut by_key: rustc_hash::FxHashMap<MaterialBatchKey, Vec<u32>> =
            rustc_hash::FxHashMap::default();
        for (triangle, indices) in lod.indices.as_chunks::<3>().0.iter().enumerate() {
            let (material, color) = style(
                &lod.triangle_material_handles,
                &lod.triangle_colors,
                triangle,
            );
            by_key
                .entry(material_key(material, color))
                .or_default()
                .extend_from_slice(indices);
        }
        Some(by_key)
    });
    groups
        .into_iter()
        .map(|(key, (material, color, indices))| {
            let indices = optimize_triangle_indices(&indices, mesh.verts.len());
            let index_hash = index_hash(indices.as_ref());
            let lods = [0, 1].map(|level| {
                let lod = lod_groups[level].as_ref()?.get(&key)?;
                Some(optimize_triangle_indices(lod, mesh.verts.len()))
            });
            CachedFacePart {
                material,
                color,
                indices,
                index_hash,
                lods,
            }
        })
        .collect()
}

/// The box of every set.
fn spatial_bounds(sets: &[impl std::borrow::Borrow<MeshLodSet>]) -> [f32; 6] {
    sets.iter().fold(
        [
            f32::INFINITY,
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ],
        |mut bounds, set| {
            let set: &MeshLodSet = set.borrow();
            bounds[0] = bounds[0].min(set.world_aabb[0]);
            bounds[1] = bounds[1].min(set.world_aabb[1]);
            bounds[2] = bounds[2].min(set.z_aabb[0]);
            bounds[3] = bounds[3].max(set.world_aabb[2]);
            bounds[4] = bounds[4].max(set.world_aabb[3]);
            bounds[5] = bounds[5].max(set.z_aabb[1]);
            bounds
        },
    )
}

type InstanceGroups<'a> = std::collections::BTreeMap<InstanceGroupKey, Vec<MeshBatchPart<'a>>>;

/// The parts drawn as instances of one shared geometry, and the others in the
/// order they are packed.
fn group_parts<'a>(
    mut ordered: Vec<MeshBatchPart<'a>>,
    bounds: [f32; 6],
) -> (InstanceGroups<'a>, Vec<MeshBatchPart<'a>>) {
    ordered.sort_by_key(|part| {
        (
            material_key(part.material, part.color),
            mesh_spatial_key(part.set, bounds),
        )
    });
    let mut instance_groups: std::collections::BTreeMap<InstanceGroupKey, Vec<MeshBatchPart<'_>>> =
        std::collections::BTreeMap::new();
    let mut direct_parts = Vec::with_capacity(ordered.len());
    for part in ordered {
        let instanced = part.set.instance_source.as_ref().filter(|_| {
            part.set.instance_transform.is_some()
                && part
                    .indices
                    .iter()
                    .all(|index| (*index as usize) < part.mesh.verts.len())
        });
        if let Some(source) = instanced.map(|source| source.key()) {
            instance_groups
                .entry(InstanceGroupKey {
                    material: material_key(part.material, part.color),
                    source,
                    part_slot: part.part_slot,
                    index_count: part.indices.len(),
                    index_hash: part.index_hash,
                    include_faces: part.include_faces,
                    include_edges: part.include_edges,
                    edge_color: part.set.edge_color.map(|color| color.map(f32::to_bits)),
                })
                .or_default()
                .push(part);
        } else {
            direct_parts.push(part);
        }
    }
    direct_parts.sort_by_key(|part| {
        (
            part.set.backdrop,
            material_key(part.material, part.color),
            mesh_spatial_key(part.set, bounds),
        )
    });
    (instance_groups, direct_parts)
}

/// What the vertices and lines of one part are made from.
struct PartDraw<'p, 'a> {
    part: &'p MeshBatchPart<'a>,
    has_normals: bool,
    local_bounds: [f32; 6],
    model_bounds: [f32; 6],
    order: f32,
    /// A solid whose baked colour is not fully opaque routes into the
    /// transparent index stream so it is drawn last, without depth writes.
    transparent: bool,
    /// Feature edges present (ACIS solid) → emit the B-rep edges as a line
    /// list and skip the triangulation wireframe. Absent (plain mesh) → keep
    /// the triangle edges so the mesh still shows a wireframe.
    triangle_wire: bool,
}

impl<'p, 'a> PartDraw<'p, 'a> {
    fn of(part: &'p MeshBatchPart<'a>, orders: &DrawDepthMap) -> Self {
        let set = part.set;
        // A mesh made from a B-rep with no edge lines left (every join smooth, no
        // isolines) shows none: drawing its triangles as edges covers curved
        // parts with the tessellation.
        let from_brep = !set.curved_gens.is_empty()
            || set.brep_snaps.is_some()
            || set
                .instance_source
                .as_ref()
                .is_some_and(|source| !source.curved_gens.is_empty());
        Self {
            part,
            has_normals: part.mesh.normals.len() == part.mesh.verts.len(),
            local_bounds: mesh_bounds(part.uv_mesh),
            model_bounds: mesh_bounds(part.mesh),
            order: order_of(set, orders),
            transparent: material_is_transparent(part.material, part.color),
            triangle_wire: set.edge_verts.is_empty() && !from_brep,
        }
    }

    fn vertex(
        &self,
        vi: usize,
        local_mapping_normal: Option<[f32; 3]>,
        model_mapping_normal: Option<[f32; 3]>,
    ) -> MeshVertex {
        let MeshBatchPart { mesh, uv_mesh, material, .. } = *self.part;
        let normal = if self.has_normals {
            mesh.normals[vi]
        } else {
            [0.0, 1.0, 0.0]
        };
        let local_position = uv_mesh.verts.get(vi).copied().unwrap_or(mesh.verts[vi]);
        let local_position_low = uv_mesh
            .verts_low
            .get(vi)
            .copied()
            .unwrap_or_else(|| mesh.verts_low.get(vi).copied().unwrap_or([0.0; 3]));
        let local_normal = uv_mesh.normals.get(vi).copied().unwrap_or(normal);
        let uv = material_uvs(
            material,
            MappedPoint {
                position: local_position,
                position_low: local_position_low,
                normal: local_mapping_normal.unwrap_or(local_normal),
                bounds: self.local_bounds,
            },
            MappedPoint {
                position: mesh.verts[vi],
                position_low: mesh.verts_low.get(vi).copied().unwrap_or([0.0; 3]),
                normal: model_mapping_normal.unwrap_or(normal),
                bounds: self.model_bounds,
            },
        );
        MeshVertex {
            position: mesh.verts[vi],
            normal,
            position_low: mesh.verts_low.get(vi).copied().unwrap_or([0.0; 3]),
            uv_diffuse: uv[0],
            uv_specular: uv[1],
            uv_reflection: uv[2],
            uv_opacity: uv[3],
            uv_bump: uv[4],
            uv_refraction: uv[5],
            uv_normal: uv[6],
        }
    }
}

/// Fills one chunk after another with the parts of like material.
struct MeshPacker<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    stubs: &'a MeshBatchStubs,
    max_verts: usize,
    max_tris: usize,
    chunks: Vec<MeshBatchChunk>,
    total_tris: u64,
    // The chunk being filled.
    verts: Vec<MeshVertex>,
    indices: Vec<u32>,
    transp_indices: Vec<u32>,
    wire_indices: Vec<WireEnd>,
    edge_verts: Vec<MeshEdgeVertex>,
    highlight_ranges: Vec<MeshBatchRange>,
    chunk_handles: rustc_hash::FxHashSet<document::Handle>,
    key: Option<(bool, MaterialBatchKey)>,
    instance: [MeshInstanceGpu; 1],
    material: Option<&'a crate::scene::model::material_model::MeshMaterial>,
    color: [f32; 4],
    /// Opaque parts of the accumulating chunk, with their display LODs: the
    /// chunk they land in is the one pushed next (every other push flushes
    /// the accumulator first), so `chunks.len()` names it.
    lod_pending: Vec<PendingLod>,
}

impl<'a> MeshPacker<'a> {
    fn new(device: &'a wgpu::Device, queue: &'a wgpu::Queue, stubs: &'a MeshBatchStubs) -> Self {
        // Derive the caps from the real device limit and vertex size. The previous
        // fixed 6 M-vertex cap assumed 40 B/vertex, but `position_low` (RTE) grew
        // MeshVertex to 52 B, so 6 M × 52 B = 312 MB blew past the 256 MB cap.
        let budget = gpu_budget::buffer_budget(device);
        Self {
            device,
            queue,
            stubs,
            max_verts: gpu_budget::max_elements::<MeshVertex>(device).max(3),
            // A triangle contributes three line segments (six standalone edge
            // vertices). Bound chunks by the largest buffer produced for wire meshes.
            max_tris: (budget / (6 * std::mem::size_of::<MeshEdgeVertex>())).max(1),
            chunks: Vec::new(),
            total_tris: 0,
            verts: Vec::new(),
            indices: Vec::new(),
            transp_indices: Vec::new(),
            wire_indices: Vec::new(),
            edge_verts: Vec::new(),
            highlight_ranges: Vec::new(),
            chunk_handles: rustc_hash::FxHashSet::default(),
            key: None,
            instance: [MeshInstanceGpu::identity()],
            material: None,
            color: [1.0; 4],
            lod_pending: Vec::new(),
        }
    }

    /// Upload the chunk being filled and start the next one.
    fn flush(&mut self) {
        self.chunks.push(make_chunk(
            MeshUploads { device: self.device, queue: self.queue, stubs: self.stubs },
            ChunkContents {
                verts: &self.verts,
                indices: &self.indices,
                transp_indices: &self.transp_indices,
                wire_indices: &self.wire_indices,
                edge_verts: &self.edge_verts,
                highlight_ranges: &self.highlight_ranges,
                instances: &self.instance,
                ..ChunkContents::none_of(&self.chunk_handles, self.material, self.color)
            },
        ));
        self.verts.clear();
        self.indices.clear();
        self.transp_indices.clear();
        self.wire_indices.clear();
        self.edge_verts.clear();
        self.highlight_ranges.clear();
        self.chunk_handles.clear();
    }

    /// [`Self::flush`] amid a part, whose object is in the next chunk too.
    fn flush_within(&mut self, entity_handle: Option<document::Handle>) {
        self.flush();
        if let Some(handle) = entity_handle {
            self.chunk_handles.insert(handle);
        }
    }

    fn add(&mut self, part: &MeshBatchPart<'a>, orders: &DrawDepthMap) {
        let key = (part.set.backdrop, material_key(part.material, part.color));
        if self.key.is_some_and(|active| active != key)
            && (!self.verts.is_empty() || !self.edge_verts.is_empty())
        {
            self.flush();
        }
        self.key = Some(key);
        self.instance = [MeshInstanceGpu::in_place(part.set.backdrop)];
        self.material = part.material;
        self.color = part.color;
        if let Some(handle) = part.entity_handle {
            self.chunk_handles.insert(handle);
        }
        let draw = PartDraw::of(part, orders);
        let mesh_tris = part.indices.len() / 3;
        if part.include_faces {
            self.total_tris += mesh_tris as u64;
        }
        if !part.set.edge_verts.is_empty() && part.include_edges {
            self.add_feature_edges(&draw);
        }
        // A single mesh larger than a whole chunk: emit as triangle-soup
        // sub-chunks (corners expanded, no vertex sharing) so each buffer fits.
        let box_projected = part.include_faces && material_has_box_projection(part.material);
        if part.mesh.verts.len() > self.max_verts || mesh_tris > self.max_tris || box_projected {
            self.add_split(&draw, box_projected);
        } else {
            self.add_whole(&draw);
        }
    }

    fn add_feature_edges(&mut self, draw: &PartDraw<'_, 'a>) {
        let MeshBatchPart { set, entity_handle, display_color, .. } = *draw.part;
        let order = draw.order;
        let edge_base = set.edge_color.unwrap_or(display_color);
        let edge_color = set
            .visual_style
            .as_ref()
            .map_or(edge_base, |style| style.edge_color(edge_base));
        // Feature edges use their own vertex buffer, so they need their
        // own cap. Large ACIS models can have relatively few faces but
        // millions of B-rep edge vertices; only checking `mesh.verts`
        // allowed `edge_vbuf` to exceed wgpu's max_buffer_size.
        let mut edge_start = 0;
        let edge_end = set.edge_verts.len() & !1usize;
        let spacing = edge_spacing(set);
        while edge_start < edge_end {
            let available = self.max_verts.saturating_sub(self.edge_verts.len());
            // LineList consumes pairs. Never split a segment between
            // chunks even when the vertex budget is odd.
            let take = available.min(edge_end - edge_start) & !1usize;
            if take == 0 {
                self.flush_within(entity_handle);
                continue;
            }
            for i in edge_start..edge_start + take {
                // An edge's own colour, unless a visual style draws
                // every edge in one.
                let own = set
                    .edge_vert_colors
                    .get(i)
                    .copied()
                    .flatten()
                    .filter(|_| edge_color == edge_base);
                self.edge_verts.push(MeshEdgeVertex {
                    position: set.edge_verts[i],
                    color: spaced(own.unwrap_or(edge_color), spacing),
                    position_low: set.edge_verts_low.get(i).copied().unwrap_or([0.0; 3]),
                    order,
                });
            }
            edge_start += take;
            if edge_start < edge_end {
                self.flush_within(entity_handle);
            }
        }
    }

    fn add_split(&mut self, draw: &PartDraw<'_, 'a>, box_projected: bool) {
        let PartDraw { part, order, transparent: is_transp, triangle_wire, .. } = *draw;
        let MeshBatchPart { mesh, uv_mesh, entity_handle, .. } = *part;
        let mesh_tris = part.indices.len() / 3;
        if !self.verts.is_empty() || !self.edge_verts.is_empty() {
            self.flush_within(entity_handle);
        }
        let tris_per = (self.max_verts / 3).min(self.max_tris).max(1);
        let mut t = 0;
        while t < mesh_tris {
            let end = (t + tris_per).min(mesh_tris);
            let (mut sv, mut si, mut swi) = (Vec::new(), Vec::new(), Vec::new());
            for tri in t..end {
                let ix = &part.indices[tri * 3..tri * 3 + 3];
                let local_mapping_normal =
                    box_projected.then(|| triangle_mapping_normal(uv_mesh, ix));
                let model_mapping_normal =
                    box_projected.then(|| triangle_mapping_normal(mesh, ix));
                let b = sv.len() as u32;
                sv.push(draw.vertex(
                    ix[0] as usize,
                    local_mapping_normal,
                    model_mapping_normal,
                ));
                sv.push(draw.vertex(
                    ix[1] as usize,
                    local_mapping_normal,
                    model_mapping_normal,
                ));
                sv.push(draw.vertex(
                    ix[2] as usize,
                    local_mapping_normal,
                    model_mapping_normal,
                ));
                if part.include_faces {
                    si.extend_from_slice(&[b, b + 1, b + 2]);
                }
                if part.include_edges && triangle_wire {
                    swi.extend(triangle_edges([b, b + 1, b + 2], order));
                }
            }
            // The whole mesh shares one colour, so a sub-chunk is entirely
            // opaque or entirely transparent.
            let sub_ranges: Vec<MeshBatchRange> = if part.include_faces {
                entity_handle
                    .map(|handle| {
                        vec![MeshBatchRange {
                            handle,
                            index_start: 0,
                            index_count: si.len() as u32,
                            transparent: is_transp,
                            instance_start: 0,
                            instance_count: 1,
                        }]
                    })
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let sub_handles: rustc_hash::FxHashSet<_> = entity_handle.into_iter().collect();
            let (opaque, see_through) = if is_transp { (&[][..], &si[..]) } else { (&si[..], &[][..]) };
            self.chunks.push(make_chunk(
                MeshUploads { device: self.device, queue: self.queue, stubs: self.stubs },
                ChunkContents {
                    verts: &sv,
                    indices: opaque,
                    transp_indices: see_through,
                    wire_indices: &swi,
                    highlight_ranges: &sub_ranges,
                    instances: &self.instance,
                    ..ChunkContents::none_of(&sub_handles, self.material, self.color)
                },
            ));
            t = end;
        }
        self.chunk_handles.clear();
    }

    fn add_whole(&mut self, draw: &PartDraw<'_, 'a>) {
        let PartDraw { part, order, transparent: is_transp, triangle_wire, .. } = *draw;
        let MeshBatchPart { set, mesh, entity_handle, .. } = *part;
        let mesh_tris = part.indices.len() / 3;
        // Flush when adding this mesh would overflow either the surface vertex
        // buffer or the expanded wire-vertex buffer.
        if !self.verts.is_empty()
            && (self.verts.len() + mesh.verts.len() > self.max_verts
                || self.wire_indices.len() / 6 + mesh_tris > self.max_tris)
        {
            self.flush_within(entity_handle);
        }
        let base = self.verts.len() as u32;
        for i in 0..mesh.verts.len() {
            self.verts.push(draw.vertex(i, None, None));
        }
        if part.include_faces {
            let fill = if is_transp {
                &mut self.transp_indices
            } else {
                &mut self.indices
            };
            let index_start = fill.len() as u32;
            for &idx in part.indices.iter() {
                fill.push(base + idx);
            }
            if !is_transp {
                self.lod_pending.push(PendingLod {
                    chunk: self.chunks.len(),
                    aabb: [
                        set.world_aabb[0],
                        set.world_aabb[1],
                        set.z_aabb[0],
                        set.world_aabb[2],
                        set.world_aabb[3],
                        set.z_aabb[1],
                    ],
                    range: (index_start, part.indices.len() as u32),
                    lods: part
                        .lods
                        .clone()
                        .map(|lod| lod.map(|lod| lod.iter().map(|idx| base + idx).collect())),
                });
            }
            if let Some(handle) = entity_handle {
                self.highlight_ranges.push(MeshBatchRange {
                    handle,
                    index_start,
                    index_count: part.indices.len() as u32,
                    transparent: is_transp,
                    instance_start: 0,
                    instance_count: 1,
                });
            }
        }
        if part.include_edges && triangle_wire {
            for tri in part.indices.as_chunks::<3>().0 {
                let corners = [base + tri[0], base + tri[1], base + tri[2]];
                self.wire_indices.extend(triangle_edges(corners, order));
            }
        }
    }

    /// The chunks and the number of triangles in them.
    fn finish(mut self) -> (Vec<MeshBatchChunk>, u64) {
        if !self.indices.is_empty()
            || !self.transp_indices.is_empty()
            || !self.wire_indices.is_empty()
            || !self.edge_verts.is_empty()
        {
            self.flush();
        }
        attach_lods(self.device, self.queue, &mut self.chunks, self.lod_pending);
        (self.chunks, self.total_tris)
    }
}

pub fn build_mesh_batch_filtered(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    sets: &[impl std::borrow::Borrow<MeshLodSet>],
    handles: Option<&rustc_hash::FxHashSet<document::Handle>>,
    orders: &DrawDepthMap,
) -> (Vec<MeshBatchChunk>, u64) {
    let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
    let stubs = MeshBatchStubs::new(device, queue);
    let ordered = batch_parts(sets, handles);
    let prepared_at = iced::time::Instant::now();
    let (instance_groups, direct_parts) = group_parts(ordered, spatial_bounds(sets));
    let grouped_at = iced::time::Instant::now();
    let mut packer = MeshPacker::new(device, queue, &stubs);
    for part in &direct_parts {
        packer.add(part, orders);
    }
    let (mut chunks, mut total_tris) = packer.finish();
    let direct_at = iced::time::Instant::now();
    let mut instanced_profile = InstancedBuildProfile::default();
    let mut instanced_buffers = InstancedBufferCache::default();
    for parts in instance_groups.values() {
        if let Some((instanced, triangles, profile)) = build_instanced_chunks(
            device,
            queue,
            &stubs,
            &mut instanced_buffers,
            parts,
            orders,
            perf_started.is_some(),
        ) {
            total_tris += triangles;
            chunks.extend(instanced);
            instanced_profile.add(profile);
        }
    }
    if let Some(started) = perf_started {
        let done = iced::time::Instant::now();
        crate::perf_record!(
            "[perf] mesh-build-detail prepare={:.1} group={:.1} direct={:.1} instanced={:.1}",
            prepared_at.duration_since(started).as_secs_f64() * 1000.0,
            grouped_at.duration_since(prepared_at).as_secs_f64() * 1000.0,
            direct_at.duration_since(grouped_at).as_secs_f64() * 1000.0,
            done.duration_since(direct_at).as_secs_f64() * 1000.0,
        );
        instanced_profile.record();
    }
    (chunks, total_tris)
}
