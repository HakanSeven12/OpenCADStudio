// One geometry drawn at many places: instanced mesh chunks.

use super::*;
use crate::scene::model::mesh_model::MeshInstanceSource;
use crate::scene::pipeline::{gpu_budget, gpu_upload};

type Material = crate::scene::model::material_model::MeshMaterial;

/// What tells the vertex buffer of a source: its texture coordinates follow
/// the material.
fn vertex_key(source: u64, material: Option<&Material>) -> InstancedVertexKey {
    let compact_vertices = !material_has_textures(material);
    let material_identity = if material_has_textures(material) {
        material.map_or(0, |material| {
            let handle = material
                .handle
                .map_or(material as *const _ as usize as u64, |handle| {
                    handle.value()
                });
            handle ^ material_mapper_key(material).rotate_left(17)
        })
    } else {
        0
    };
    InstancedVertexKey {
        source,
        material: material_identity,
        compact: compact_vertices,
    }
}

/// Whether one of the buffers of a source would outgrow the budget.
fn exceeds_budget(
    first: &MeshBatchPart<'_>,
    source: &MeshInstanceSource,
    needs_wire_vertices: bool,
    budget: usize,
) -> bool {
    first
        .mesh
        .verts
        .len()
        .saturating_mul(std::mem::size_of::<MeshVertex>())
        > budget
        || first
            .indices
            .len()
            .saturating_mul(std::mem::size_of::<u32>())
            > budget
        || (needs_wire_vertices
            && first
                .indices
                .len()
                .saturating_mul(2 * std::mem::size_of::<MeshEdgeVertex>())
                > budget)
        || (first.include_edges
            && source
                .edge_verts
                .len()
                .saturating_mul(std::mem::size_of::<MeshEdgeVertex>())
                > budget)
}

struct SourceVertices<'a> {
    mesh: &'a MeshModel,
    material: Option<&'a Material>,
    has_normals: bool,
    /// The box its textures are laid out over.
    bounds: [f32; 6],
}

impl<'a> SourceVertices<'a> {
    fn of(
        mesh: &'a MeshModel,
        material: Option<&'a Material>,
        source: &MeshInstanceSource,
    ) -> Self {
        let bounds = match &source.cut {
            Some(cut) => std::array::from_fn(|i| cut.whole[i / 3][i % 3]),
            None => mesh_bounds(mesh),
        };
        Self {
            mesh,
            material,
            has_normals: mesh.normals.len() == mesh.verts.len(),
            bounds,
        }
    }

    fn at(&self, index: usize, mapping_normal: Option<[f32; 3]>) -> MeshVertex {
        let normal = if self.has_normals {
            self.mesh.normals[index]
        } else {
            [0.0, 1.0, 0.0]
        };
        let mapping_normal = mapping_normal.unwrap_or(normal);
        let position = self.mesh.verts[index];
        let position_low = self.mesh.verts_low.get(index).copied().unwrap_or([0.0; 3]);
        let point =
            MappedPoint { position, position_low, normal: mapping_normal, bounds: self.bounds };
        let uvs = material_uvs(self.material, point, point);
        MeshVertex {
            position,
            normal,
            position_low,
            uv_diffuse: uvs[0],
            uv_specular: uvs[1],
            uv_reflection: uvs[2],
            uv_opacity: uvs[3],
            uv_bump: uvs[4],
            uv_refraction: uvs[5],
            uv_normal: uvs[6],
        }
    }
}

/// The edges of a source, then the border a cut leaves.
fn edge_vertices(source: &MeshInstanceSource, color: [f32; 4]) -> Vec<MeshEdgeVertex> {
    let end = |high: &[[f32; 3]], low: &[[f32; 3]], index: usize| MeshEdgeVertex {
        position: high[index],
        color,
        position_low: low.get(index).copied().unwrap_or([0.0; 3]),
        order: 0.0,
    };
    let edges = (0..source.edge_verts.len())
        .map(|index| end(&source.edge_verts, &source.edge_verts_low, index));
    let border = source.cut.iter().flat_map(|cut| {
        (0..cut.border.len()).map(move |index| end(&cut.border, &cut.border_low, index))
    });
    edges.chain(border).collect()
}

/// Every instance of one geometry.
struct PlacedInstances {
    instances: Vec<MeshInstanceGpu>,
    highlights: Vec<MeshBatchRange>,
    handles: rustc_hash::FxHashSet<document::Handle>,
    /// The box of them all.
    whole: [f32; 6],
    /// Whether every instance has a box.
    placed: bool,
    /// The box of the largest instance, with its squared diagonal.
    largest: ([f32; 6], f32),
}

impl PlacedInstances {
    /// `None` when a part has no placement.
    fn of(parts: &[MeshBatchPart<'_>], orders: &DrawDepthMap, transparent: bool) -> Option<Self> {
        let mut instances = Vec::with_capacity(parts.len());
        let mut highlights: Vec<MeshBatchRange> = Vec::with_capacity(parts.len());
        let mut handles = rustc_hash::FxHashSet::default();
        let mut bounds = [
            f32::INFINITY,
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ];
        // Whether every instance has a box.
        let mut placed = true;
        // The box of the largest instance, with its squared diagonal.
        let mut largest = ([0.0f32; 6], f32::NEG_INFINITY);
        for part in parts {
            let transform = part.set.instance_transform?;
            let instance_start = instances.len() as u32;
            let mut instance = MeshInstanceGpu::from_transform(transform, order_of(part.set, orders));
            instance.translation_low[3] += backdrop_order(part.set.backdrop);
            instances.push(instance);
            let own = [
                part.set.world_aabb[0],
                part.set.world_aabb[1],
                part.set.z_aabb[0],
                part.set.world_aabb[2],
                part.set.world_aabb[3],
                part.set.z_aabb[1],
            ];
            let diagonal: f32 = (0..3).map(|axis| (own[axis + 3] - own[axis]).powi(2)).sum();
            if diagonal.is_finite() && diagonal > largest.1 {
                largest = (own, diagonal);
            }
            for axis in 0..3 {
                bounds[axis] = bounds[axis].min(own[axis]);
                bounds[axis + 3] = bounds[axis + 3].max(own[axis + 3]);
            }
            placed &= own.iter().all(|v| v.is_finite());
            if let Some(handle) = part.entity_handle {
                handles.insert(handle);
                if part.include_faces {
                    highlights.push(MeshBatchRange {
                        handle,
                        index_start: 0,
                        index_count: part.indices.len() as u32,
                        transparent,
                        instance_start,
                        instance_count: 1,
                    });
                }
            }
        }
        Some(Self { instances, highlights, handles, whole: bounds, placed, largest })
    }

    fn bounds(&self) -> Option<[f32; 6]> {
        self.placed.then_some(self.whole)
    }

    /// Every chunk of the geometry, drawn at every instance.
    fn spread(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        parts: &[MeshBatchPart<'_>],
        geometry: &[MeshBatchChunk],
    ) -> Vec<MeshBatchChunk> {
        let mut chunks = Vec::new();
        let max_instances = gpu_budget::max_elements::<MeshInstanceGpu>(device);
        for (group, instance_data) in self.instances.chunks(max_instances).enumerate() {
            let start = group * max_instances;
            let end = start + instance_data.len();
            let instance_buffer = gpu_upload::upload_buffer(
                device,
                queue,
                "mesh.batch.instances",
                instance_data,
                wgpu::BufferUsages::VERTEX,
            );
            let group_handles: rustc_hash::FxHashSet<_> = parts[start..end]
                .iter()
                .filter_map(|part| part.entity_handle)
                .collect();
            for source_chunk in geometry {
                let mut chunk = source_chunk.clone();
                chunk.instance_buffer = instance_buffer.clone();
                chunk.instance_count = instance_data.len() as u32;
                chunk.handles = group_handles.clone();
                let index_count = chunk.index_count + chunk.transp_index_count;
                chunk.highlight_ranges = self
                    .highlights
                    .iter()
                    .filter(|range| {
                        (start..end).contains(&(range.instance_start as usize)) && index_count > 0
                    })
                    .map(|range| MeshBatchRange {
                        instance_start: range.instance_start - start as u32,
                        index_count,
                        ..*range
                    })
                    .collect();
                chunks.push(chunk);
            }
        }
        chunks
    }
}

/// A geometry that needs more than one chunk.
struct SplitSource<'p, 'a> {
    first: &'p MeshBatchPart<'a>,
    source: &'p MeshInstanceSource,
    vertices: SourceVertices<'a>,
    needs_wire_vertices: bool,
    transparent: bool,
}

impl SplitSource<'_, '_> {
    /// Its faces, then its edges, then its border.
    fn chunks(
        &self,
        uploads: MeshUploads<'_>,
        edge_verts: &[MeshEdgeVertex],
        placed: &PlacedInstances,
        geometry: &mut Vec<MeshBatchChunk>,
    ) {
        let device = uploads.device;
        let Self { first, source, ref vertices, needs_wire_vertices, transparent } = *self;
        let max_triangles = (gpu_budget::max_elements::<MeshVertex>(device) / 3)
            .min(gpu_budget::max_elements::<u32>(device) / 3)
            .min(gpu_budget::max_elements::<MeshEdgeVertex>(device) / 6)
            .max(1);
        if first.include_faces || needs_wire_vertices {
            for triangles in first.indices.chunks(max_triangles * 3) {
                let mut corners = Vec::with_capacity(triangles.len());
                for triangle in triangles.as_chunks::<3>().0 {
                    let mapping_normal = material_has_box_projection(first.material)
                        .then(|| triangle_mapping_normal(first.mesh, triangle));
                    corners.extend(
                        triangle
                            .iter()
                            .map(|index| vertices.at(*index as usize, mapping_normal)),
                    );
                }
                let indices: Vec<_> = (0..corners.len() as u32).collect();
                let wire_indices: Vec<_> = if needs_wire_vertices {
                    indices
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .flat_map(|&triangle| triangle_edges(triangle, 0.0))
                        .collect()
                } else {
                    Vec::new()
                };
                geometry.push(make_chunk(
                    uploads,
                    ChunkContents {
                        verts: &corners,
                        indices: if first.include_faces && !transparent {
                            &indices
                        } else {
                            &[]
                        },
                        transp_indices: if first.include_faces && transparent {
                            &indices
                        } else {
                            &[]
                        },
                        wire_indices: &wire_indices,
                        bounds: placed.bounds(),
                        ..ChunkContents::none_of(&placed.handles, first.material, first.color)
                    },
                ));
            }
        }
        let at_once = gpu_budget::max_elements_grouped::<MeshEdgeVertex>(device, 2);
        let (edges, border) = edge_verts.split_at(source.edge_verts.len().min(edge_verts.len()));
        let edges = edges.chunks(at_once).map(|edges| (edges, false));
        for (edges, border) in edges.chain(border.chunks(at_once).map(|border| (border, true))) {
            let mut chunk = make_chunk(
                uploads,
                ChunkContents {
                    edge_verts: edges,
                    bounds: placed.bounds(),
                    ..ChunkContents::none_of(&placed.handles, first.material, first.color)
                },
            );
            if border {
                chunk.border_vertex_count = std::mem::take(&mut chunk.edge_vertex_count);
            }
            geometry.push(chunk);
        }
    }
}

fn span(start: Option<iced::time::Instant>, end: Option<iced::time::Instant>) -> std::time::Duration {
    start
        .zip(end)
        .map(|(start, end)| end.duration_since(start))
        .unwrap_or_default()
}

/// The edges of a mesh's triangles, as line indices.
fn wire_indices(indices: &[u32]) -> Vec<WireEnd> {
    let mut lines = Vec::with_capacity(indices.len() * 2);
    for &triangle in indices.as_chunks::<3>().0 {
        lines.extend(triangle_edges(triangle, 0.0));
    }
    lines
}

pub(super) fn build_instanced_chunks(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    stubs: &MeshBatchStubs,
    buffers: &mut InstancedBufferCache,
    parts: &[MeshBatchPart<'_>],
    orders: &DrawDepthMap,
    profile_enabled: bool,
) -> Option<(Vec<MeshBatchChunk>, u64, InstancedBuildProfile)> {
    let started = profile_enabled.then(iced::time::Instant::now);
    let first = parts.first()?;
    let source = first.set.instance_source.as_ref()?;
    let mesh = first.mesh;
    let material = first.material;
    let color = first.color;
    let source_key = source.key();
    let vertex_key = vertex_key(source_key, material);
    let budget = gpu_budget::buffer_budget(device);
    // A mesh made from a B-rep (its curved faces give silhouettes) draws its
    // B-rep edges or nothing: its triangulation is no edge of the part.
    let from_brep = !source.curved_gens.is_empty();
    let needs_wire_vertices = first.include_edges && !first.set.has_edges() && !from_brep;
    let split_geometry = (first.include_faces && material_has_box_projection(material))
        || exceeds_budget(first, source, needs_wire_vertices, budget);
    let shared_vertex_buffer = (!split_geometry)
        .then(|| buffers.vertices.get(&vertex_key).cloned())
        .flatten();

    let vertices = SourceVertices::of(mesh, material, source);
    let verts: Vec<_> =
        if !split_geometry && (shared_vertex_buffer.is_none() || needs_wire_vertices) {
            (0..mesh.verts.len())
                .map(|index| vertices.at(index, None))
                .collect()
        } else {
            Vec::new()
        };
    let vertices_at = profile_enabled.then(iced::time::Instant::now);
    let edge_base = first.set.edge_color.unwrap_or(first.display_color);
    let edge_color = first
        .set
        .visual_style
        .as_ref()
        .map_or(edge_base, |style| style.edge_color(edge_base));
    let edge_key = (source_key, edge_color.map(f32::to_bits));
    let shared_edge_buffer = (first.include_edges && !split_geometry)
        .then(|| buffers.edges.get(&edge_key).cloned())
        .flatten();
    let edge_verts: Vec<_> = if first.include_edges && shared_edge_buffer.is_none() {
        edge_vertices(source, spaced(edge_color, edge_spacing(first.set)))
    } else {
        Vec::new()
    };
    let has_feature_edges = first.include_edges && first.set.has_edges();
    let wire_indices =
        if first.include_edges && !has_feature_edges && !from_brep && !split_geometry {
            wire_indices(&first.indices)
        } else {
            Vec::new()
        };
    let edges_at = profile_enabled.then(iced::time::Instant::now);
    let transparent = material_is_transparent(material, color);
    let face_indices: &[u32] = if first.include_faces { &first.indices } else { &[] };
    let (opaque_indices, transparent_indices): (&[u32], &[u32]) =
        if transparent { (&[], face_indices) } else { (face_indices, &[]) };
    let placed = PlacedInstances::of(parts, orders, transparent)?;
    let instances_at = profile_enabled.then(iced::time::Instant::now);
    let triangles = if first.include_faces {
        (first.indices.len() / 3) as u64 * placed.instances.len() as u64
    } else {
        0
    };
    // Upload each source chunk once, then share it across all instance chunks.
    let mut geometry = Vec::new();
    if split_geometry {
        let split = SplitSource { first, source, vertices, needs_wire_vertices, transparent };
        split.chunks(MeshUploads { device, queue, stubs }, &edge_verts, &placed, &mut geometry);
    } else {
        let mut chunk = make_chunk(
            MeshUploads { device, queue, stubs },
            ChunkContents {
                verts: &verts,
                indices: opaque_indices,
                transp_indices: transparent_indices,
                wire_indices: &wire_indices,
                edge_verts: &edge_verts,
                bounds: placed.bounds(),
                shared_vertex_buffer,
                shared_edge_buffer,
                ..ChunkContents::none_of(&placed.handles, material, color)
            },
        );
        if first.include_edges {
            // Cached buffers still carry the complete source edge count.
            chunk.edge_vertex_count = source.edge_verts.len() as u32;
            chunk.border_vertex_count = source.cut.as_ref().map_or(0, |cut| cut.border.len() as u32);
            buffers
                .edges
                .entry(edge_key)
                .or_insert_with(|| chunk.edge_vertex_buffer.clone());
        }
        buffers
            .vertices
            .entry(vertex_key)
            .or_insert_with(|| chunk.vertex_buffer.clone());
        // The coarser levels of the shared geometry, for the opaque fill.
        if first.include_faces && !transparent && placed.largest.1.is_finite() {
            attach_instance_lods(
                device,
                queue,
                &mut chunk,
                &first.lods,
                placed.largest.0,
                placed.whole,
            );
        }
        geometry.push(chunk);
    }
    let chunks = placed.spread(device, queue, parts, &geometry);
    let uploaded_at = profile_enabled.then(iced::time::Instant::now);
    let chunk_count = chunks.len();
    Some((
        chunks,
        triangles,
        InstancedBuildProfile {
            vertices: span(started, vertices_at),
            edges: span(vertices_at, edges_at),
            instances: span(edges_at, instances_at),
            upload: span(instances_at, uploaded_at),
            vertex_count: if split_geometry && (first.include_faces || needs_wire_vertices) {
                first.indices.len()
            } else {
                verts.len()
            },
            edge_count: edge_verts.len(),
            index_count: first.indices.len(),
            chunk_count,
        },
    ))
}
