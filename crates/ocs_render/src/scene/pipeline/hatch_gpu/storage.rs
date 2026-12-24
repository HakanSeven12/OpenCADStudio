// Batched hatch rendering. The kernel triangulates each boundary once; the
// fragment shader only evaluates the fill pattern inside that mesh.

use crate::scene::model::hatch_model::{HatchModel, HatchPattern, PatFamily};
use iced::wgpu;

// ── GPU structs ────────────────────────────────────────────────────────────
//
// Layout matches the WGSL `HatchInstance` exactly. `repr(C)` + manual
// padding keeps WGSL's 16-byte alignment rules satisfied for arrays of
// this struct.

#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct HatchInstance {
    pub color: [f32; 4],            //   0
    pub color2: [f32; 4],           //  16  (gradient end)
    pub aabb: [f32; 4],             //  32  (local-space xmin,ymin,xmax,ymax)
    pub world_origin: [f32; 2],     //  48  (anchor high half, added back in VS)
    pub world_origin_low: [f32; 2], //  56  (anchor low residual — double-single)
    pub angle_offset: f32,          //  64
    pub scale: f32,                 //  68
    pub grad_cos: f32,              //  72
    pub grad_sin: f32,              //  76
    pub grad_min: f32,              //  80
    pub grad_range: f32,            //  84
    pub mode: u32,                  //  88  (0=pattern, 1=solid, 2=gradient)
    pub visible: u32,               //  92  (CPU sets to 0 to skip)
    pub family_offset: u32,         //  96
    pub family_count: u32,          // 100
    /// Signed draw-order depth (-1,1); 0.0 = neutral. Applied as a clip-z
    /// bias in the vertex shader so this fill orders against other types.
    pub draw_depth: f32, // 104
    /// Gradient shape (`GradientKind::shader_kind`), bit 4 = inverted stops.
    pub grad_kind: u32, // 108
}

const _: () = assert!(std::mem::size_of::<HatchInstance>() == 112);

/// Split a hatch's f64 world-origin anchor into double-single (high, low) f32
/// pairs so the GPU keeps sub-unit precision at UTM-scale coordinates.
#[inline]
fn split_origin_ds(o: [f64; 2]) -> ([f32; 2], [f32; 2]) {
    let hx = o[0] as f32;
    let hy = o[1] as f32;
    (
        [hx, hy],
        [(o[0] - hx as f64) as f32, (o[1] - hy as f64) as f32],
    )
}

/// Cull box of a fill off Z = 0. The screen cull projects an XY box on
/// Z = 0, which says nothing about a fill above or below it in a 3D view;
/// a NaN box is never culled, as for wipeouts off that plane.
const OFF_GROUND_AABB: [f64; 4] = [f64::NAN; 4];

/// Local-space AABB of an instance moved back to its world anchor, in f64.
fn world_aabb(inst: &HatchInstance, offset: [f64; 2]) -> [f64; 4] {
    let origin = [
        inst.world_origin[0] as f64 + inst.world_origin_low[0] as f64 + offset[0],
        inst.world_origin[1] as f64 + inst.world_origin_low[1] as f64 + offset[1],
    ];
    [
        inst.aabb[0] as f64 + origin[0],
        inst.aabb[1] as f64 + origin[1],
        inst.aabb[2] as f64 + origin[0],
        inst.aabb[3] as f64 + origin[1],
    ]
}

/// Mirrors the per-family struct used by the existing per-hatch shader,
/// but the dash slice lives in a separate concatenated DashBuffer (the
/// old shader had it embedded). `dash_offset` / `dash_count` index into
/// that flat array.
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LineFamilyGpu {
    pub cos_a: f32,       //  0
    pub sin_a: f32,       //  4
    pub x0: f32,          //  8
    pub y0: f32,          // 12
    pub dx: f32,          // 16
    pub dy: f32,          // 20
    pub perp_step: f32,   // 24
    pub along_step: f32,  // 28
    pub line_width: f32,  // 32
    pub period: f32,      // 36
    pub n_dashes: u32,    // 40
    pub dash_offset: u32, // 44
}

const _: () = assert!(std::mem::size_of::<LineFamilyGpu>() == 48);

/// Kernel mesh vertex in local space with its source instance.
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct HatchVertex {
    pub local_xy: [f32; 2],  // 0  — local-space position
    pub instance_index: u32, // 8  — index into InstanceBuffer; bits 30-31: dot corner
    pub z: f32,              // 12 — height of the fill plane over this point
    pub pattern_xy: [f32; 2], // 16 — where the point lies in the pattern's frame
}

impl HatchVertex {
    pub(super) fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<HatchVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 8,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Uint32,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 6,
                    format: wgpu::VertexFormat::Float32,
                },
                wgpu::VertexAttribute {
                    offset: 16,
                    shader_location: 8,
                    format: wgpu::VertexFormat::Float32x2,
                },
            ],
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct HatchPlacement {
    pub translation: [f32; 2],
    pub translation_low: [f32; 2],
    pub draw_depth: f32,
    pub visible: u32,
    /// Height the copy is moved by, over its source's plane.
    pub translation_z: f32,
}

impl HatchPlacement {
    pub(super) fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 8,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 16,
                    shader_location: 4,
                    format: wgpu::VertexFormat::Float32,
                },
                wgpu::VertexAttribute {
                    offset: 20,
                    shader_location: 5,
                    format: wgpu::VertexFormat::Uint32,
                },
                wgpu::VertexAttribute {
                    offset: 24,
                    shader_location: 7,
                    format: wgpu::VertexFormat::Float32,
                },
            ],
        }
    }
}

// ── Batch builder ──────────────────────────────────────────────────────────

/// Pack a list of `HatchModel`s into the four concatenated storage
/// buffers + the per-vertex buffer needed by `hatch.wgsl`.
/// Returns `None` when the input slice is empty (caller skips the
/// hatch render pass entirely).
pub(super) struct StorageHatchBatch {
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub placement_buffer: wgpu::Buffer,
    pub draws: Vec<(std::ops::Range<u32>, std::ops::Range<u32>)>,
    // The four storage buffers below are referenced via `bind_group` —
    // dropping them would invalidate it, but the bind group is the
    // only direct consumer. Keep them as fields to keep ownership in
    // one place; `#[allow(dead_code)]` silences the read-never warning.
    #[allow(dead_code)]
    pub instance_buffer: wgpu::Buffer,
    #[allow(dead_code)]
    pub family_buffer: wgpu::Buffer,
    #[allow(dead_code)]
    pub dash_buffer: wgpu::Buffer,
    /// Per-instance visibility (1 = triangles, 2 = dot, 0 = skip). Stored in its
    /// own small storage buffer so per-frame updates don't have to
    /// touch the large `instance_buffer`. Vertex shader reads
    /// `visibility[instance_index]` — when 0 it emits an out-of-NDC
    /// clip position so the GPU clips the primitive before the
    /// fragment stage runs.
    #[allow(dead_code)]
    pub visibility_buffer: wgpu::Buffer,
    pub bind_group: wgpu::BindGroup,
    #[allow(dead_code)]
    pub instance_count: u32,
    /// CPU mirror — `update_visibility` re-uploads this whole slice
    /// when any flag changes. ~4 B per hatch, so 40 KB / 10 k hatches
    /// per pan tick. Far cheaper than touching the instance data.
    pub placements: Vec<HatchPlacement>,
    pub source_visibility: Vec<u32>,
    pub source_aabbs: Vec<[f64; 4]>,
    pub unique_source_count: usize,
    /// CPU-side mirror of each instance's local-space AABB (world-
    /// offset-subtracted, world_origin already added back). Used by
    /// `compute_hatch_lod` to evaluate the frustum cull and the dot of a
    /// fill under 2 px without reading back from the GPU. Kept in f64: at
    /// large drawing coordinates an f32 sum collapses a small fill's box to
    /// zero size, and the fill then shows as a dot at every zoom.
    pub instance_aabbs: Vec<[f64; 4]>,
    /// The same boxes for a fill that lies level at any height (NaN for one
    /// that does not): what a parallel view measures a dot with
    /// (`hatch_fill_state`).
    pub source_sizes: Vec<[f64; 4]>,
    pub instance_sizes: Vec<[f64; 4]>,
}

fn hatch_buffer_cost(hatch: &HatchModel) -> [u64; 7] {
    let boundary = hatch.boundary.len() as u64;
    let (families, dashes) = match &hatch.pattern {
        HatchPattern::Pattern(families) => (
            families.len() as u64,
            families
                .iter()
                .map(|family| family.dashes.len() as u64)
                .sum(),
        ),
        _ => (0, 0),
    };
    [
        boundary.saturating_mul(std::mem::size_of::<HatchVertex>() as u64),
        boundary.saturating_mul(24),
        std::mem::size_of::<HatchInstance>() as u64,
        families.saturating_mul(std::mem::size_of::<LineFamilyGpu>() as u64),
        dashes.saturating_mul(std::mem::size_of::<f32>() as u64),
        std::mem::size_of::<u32>() as u64,
        std::mem::size_of::<HatchPlacement>() as u64,
    ]
}

/// A hatch fill as triangles: local vertices and indices into them.
type FillMesh = std::sync::Arc<(Vec<[f32; 2]>, Vec<u32>)>;

/// Triangulated fills kept between uploads. A fill depends only on its
/// boundary, and a hatch that an edit did not touch keeps the very same
/// boundary allocation, so the allocation's identity finds its triangles
/// again. Each entry holds its boundary alive, which keeps that identity from
/// ever naming a different one.
#[derive(Default)]
pub(super) struct FillMeshCache {
    entries: rustc_hash::FxHashMap<usize, (std::sync::Arc<Vec<[f32; 2]>>, FillMesh)>,
    touched: rustc_hash::FxHashSet<usize>,
}

impl FillMeshCache {
    /// Drop what the upload just finished did not use.
    pub(super) fn finish(&mut self) {
        let touched = std::mem::take(&mut self.touched);
        self.entries.retain(|key, _| touched.contains(key));
    }
}

impl StorageHatchBatch {
    /// Builds whole-hatch chunks within the device's buffer limits.
    pub(super) fn build(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bgl: &wgpu::BindGroupLayout,
        hatches: &[HatchModel],
        cache: &mut FillMeshCache,
    ) -> Vec<Self> {
        if hatches.is_empty() {
            return Vec::new();
        }

        let limits = device.limits();
        // Both device figures are API validation limits, not physical VRAM, so
        // the shared budget caps them (`storage.rs` chunks are allocations, not
        // just size checks — the `*_fits` predicates below are the checks).
        let chunk_limit = limits
            .max_buffer_size
            .min(limits.max_storage_buffer_binding_size)
            .min(crate::scene::pipeline::gpu_budget::buffer_budget(device) as u64);
        let mut ranges = Vec::new();
        let mut start = 0;
        let mut used = [0u64; 7];
        for (index, hatch) in hatches.iter().enumerate() {
            let cost = hatch_buffer_cost(hatch);
            let overflow = used
                .iter()
                .zip(cost)
                .any(|(used, cost)| used.saturating_add(cost) > chunk_limit);
            if overflow && index > start {
                ranges.push(start..index);
                start = index;
                used = [0; 7];
            }
            for (used, cost) in used.iter_mut().zip(cost) {
                *used = used.saturating_add(cost);
            }
        }
        ranges.push(start..hatches.len());
        ranges
            .into_iter()
            .filter_map(|range| Self::build_chunk(device, queue, bgl, &hatches[range], cache))
            .collect()
    }

    fn build_chunk(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bgl: &wgpu::BindGroupLayout,
        hatches: &[HatchModel],
        cache: &mut FillMeshCache,
    ) -> Option<Self> {
        let mut instances: Vec<HatchInstance> = Vec::with_capacity(hatches.len());
        let mut families: Vec<LineFamilyGpu> = Vec::new();
        let mut dashes: Vec<f32> = Vec::new();
        let mut meshes = Vec::with_capacity(hatches.len());
        let mut slots = rustc_hash::FxHashMap::default();
        let mut groups: Vec<Vec<&HatchModel>> = Vec::new();
        for (index, hatch) in hatches.iter().enumerate() {
            let key = hatch
                .render_instance
                .map(|instance| (true, instance.source_id))
                .unwrap_or((false, index as u64));
            let slot = *slots.entry(key).or_insert_with(|| {
                let slot = groups.len();
                groups.push(Vec::new());
                slot
            });
            groups[slot].push(hatch);
        }
        groups.sort_by_key(|group| std::cmp::Reverse(group.len() == 1));
        let unique_source_count = groups.iter().take_while(|group| group.len() == 1).count();

        // Triangulating every unique source is the bulk of a rebuild and each
        // fill is independent, so run them in parallel; the ordered collect
        // keeps the meshes aligned with `groups`.
        let chunk_started = crate::perf::enabled().then(std::time::Instant::now);
        let keys: Vec<usize> = groups
            .iter()
            .map(|group| std::sync::Arc::as_ptr(&group[0].boundary) as usize)
            .collect();
        let missing: Vec<usize> = (0..groups.len())
            .filter(|&index| !cache.entries.contains_key(&keys[index]))
            .collect();
        let computed: Vec<(usize, FillMesh)> = {
            use crate::par::prelude::*;
            missing
                .par_iter()
                .map(|&index| {
                    let mut mesh = groups[index][0].drawn_mesh();
                    super::dot_ready_mesh(&mut mesh.1);
                    (index, std::sync::Arc::new(mesh))
                })
                .collect()
        };
        let triangulated = computed.len();
        for (index, mesh) in computed {
            cache.entries.insert(
                keys[index],
                (std::sync::Arc::clone(&groups[index][0].boundary), mesh),
            );
        }
        let fill_meshes: Vec<FillMesh> = keys
            .iter()
            .map(|key| {
                cache.touched.insert(*key);
                std::sync::Arc::clone(&cache.entries[key].1)
            })
            .collect();
        let meshes_ms = chunk_started.map(|started| started.elapsed().as_secs_f64() * 1000.0);
        for (group_index, group) in groups.iter().enumerate() {
            let h = group[0];
            let mesh = &fill_meshes[group_index];
            let has_mesh = !mesh.0.is_empty() && !mesh.1.is_empty();
            meshes.push(std::sync::Arc::clone(mesh));
            let family_offset = families.len() as u32;
            let mut family_count = 0u32;

            let mut grad_kind = 0u32;
            let (mode, color2, grad_cos, grad_sin, grad_min, grad_range) = match &h.pattern {
                HatchPattern::Solid => (1u32, [0.0; 4], 0.0, 0.0, 0.0, 1.0),
                HatchPattern::Gradient {
                    angle_deg,
                    color2,
                    kind,
                    invert,
                    shift,
                    ..
                } => {
                    grad_kind = kind.shader_kind() | if *invert { 16 } else { 0 };
                    let frame = h.gradient_frame(*angle_deg, *shift);
                    if kind.radial() {
                        let center = frame.map_or([0.0, 0.0], |frame| {
                            [frame.center[0] as f32, frame.center[1] as f32]
                        });
                        let radius = frame.map_or(1.0, |frame| frame.radius as f32);
                        (3u32, *color2, center[0], center[1], 0.0, radius)
                    } else {
                        let r = angle_deg.to_radians();
                        let minimum = frame.map_or(0.0, |frame| frame.projection_min as f32);
                        let span = frame.map_or(1.0, |frame| frame.projection_span as f32);
                        (2u32, *color2, r.cos(), r.sin(), minimum, span)
                    }
                }
                HatchPattern::Pattern(fams) => {
                    for fam in fams {
                        let dash_offset = dashes.len() as u32;
                        for &d in &fam.dashes {
                            dashes.push(d);
                        }
                        let n_dashes = dashes.len() as u32 - dash_offset;
                        // PAT local frame: perpendicular spacing and
                        // along-line phase.
                        let perp_step = fam.dy;
                        let along_step = fam.dx;
                        // Under a pixel too: `display_lineweight` in the
                        // shader keeps one pixel after the layout's scale (#3470).
                        let line_width = h.line_weight_px.max(0.0);
                        let period: f32 = fam.dashes.iter().map(|d| d.abs()).sum();
                        families.push(LineFamilyGpu {
                            cos_a: fam.angle_deg.to_radians().cos(),
                            sin_a: fam.angle_deg.to_radians().sin(),
                            x0: fam.x0,
                            y0: fam.y0,
                            dx: fam.dx,
                            dy: fam.dy,
                            perp_step,
                            along_step,
                            line_width,
                            period: if n_dashes > 0 { period } else { 0.0 },
                            n_dashes,
                            dash_offset,
                        });
                        family_count += 1;
                    }
                    (0u32, [0.0; 4], 0.0, 0.0, 0.0, 1.0)
                }
            };

            // Boundary AABB in local space (matches the corner quad
            // emitted by the vertex shader). The verts are already in
            // `world_origin`-relative coords (see scene/mod.rs hatch
            // packing), so this AABB lives in that frame.
            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for &[x, y] in h.boundary.iter() {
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
            if !min_x.is_finite() {
                // Empty / all-NaN — skip but keep the slot so indices
                // stay in lockstep with the input list (visibility=0).
                let (wo_hi, wo_lo) = split_origin_ds(h.world_origin);
                instances.push(HatchInstance {
                    color: h.color,
                    color2,
                    aabb: [0.0, 0.0, 0.0, 0.0],
                    world_origin: wo_hi,
                    world_origin_low: wo_lo,
                    angle_offset: h.angle_offset,
                    scale: h.scale.max(1e-6),
                    grad_cos,
                    grad_sin,
                    grad_min,
                    grad_range,
                    mode,
                    visible: 0,
                    family_offset,
                    family_count,
                    draw_depth: if group.len() == 1 { h.draw_depth } else { 0.0 },
                    grad_kind,
                });
                continue;
            }

            let (wo_hi, wo_lo) = split_origin_ds(h.world_origin);
            instances.push(HatchInstance {
                color: h.color,
                color2,
                aabb: [min_x, min_y, max_x, max_y],
                world_origin: wo_hi,
                world_origin_low: wo_lo,
                angle_offset: h.angle_offset,
                scale: h.scale.max(1e-6),
                grad_cos,
                grad_sin,
                grad_min,
                grad_range,
                mode,
                visible: u32::from(has_mesh),
                family_offset,
                family_count,
                draw_depth: if group.len() == 1 { h.draw_depth } else { 0.0 },
                grad_kind,
            });
        }
        // Empty fallbacks — storage buffers can't be zero-sized.
        if families.is_empty() {
            families.push(LineFamilyGpu::default_filler());
        }
        if dashes.is_empty() {
            dashes.push(0.0);
        }

        let on_ground: Vec<bool> = groups.iter().map(|group| group[0].lies_on_ground()).collect();
        let level: Vec<bool> = groups.iter().map(|group| group[0].lies_level()).collect();
        // The top bits of each vertex's instance index tag its fill's dot
        // corners (`dot_corner`).
        if meshes.len() >= 1 << super::DOT_CORNER_SHIFT {
            return None;
        }
        let mut verts = Vec::new();
        let mut indices = Vec::new();
        let mut mesh_ranges = Vec::with_capacity(meshes.len());
        for (instance_index, mesh) in meshes.iter().enumerate() {
            let (points, mesh_indices) = &**mesh;
            let place = groups[instance_index][0].drawn_placement();
            let Ok(base) = u32::try_from(verts.len()) else {
                return None;
            };
            let Ok(start) = u32::try_from(indices.len()) else {
                return None;
            };
            verts.extend(points.iter().enumerate().map(|(local, &pattern_xy)| {
                let (local_xy, z) = place(pattern_xy);
                HatchVertex {
                    local_xy,
                    instance_index: instance_index as u32
                        | super::dot_corner(local as u32, mesh_indices) << super::DOT_CORNER_SHIFT,
                    z,
                    pattern_xy,
                }
            }));
            for &index in mesh_indices {
                let Some(index) = base.checked_add(index) else {
                    return None;
                };
                indices.push(index);
            }
            let Ok(end) = u32::try_from(indices.len()) else {
                return None;
            };
            mesh_ranges.push(start..end);
        }
        if indices.is_empty() {
            return None;
        }
        let mut placements = Vec::new();
        let mut draws = Vec::with_capacity(groups.len());
        let mut instance_aabbs = Vec::new();
        let mut instance_sizes = Vec::new();
        if unique_source_count > 0 {
            placements.push(HatchPlacement {
                translation: [0.0; 2],
                translation_low: [0.0; 2],
                draw_depth: 0.0,
                visible: 1,
                translation_z: 0.0,
            });
            let end = mesh_ranges[unique_source_count - 1].end;
            if end > 0 {
                draws.push((0..end, 0..1));
            }
            let mut union = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            for inst in instances.iter().take(unique_source_count) {
                let aabb = world_aabb(inst, [0.0; 2]);
                union[0] = union[0].min(aabb[0]);
                union[1] = union[1].min(aabb[1]);
                union[2] = union[2].max(aabb[2]);
                union[3] = union[3].max(aabb[3]);
            }
            instance_aabbs.push(union);
            instance_sizes.push(OFF_GROUND_AABB);
        }
        for (source_index, group) in groups.iter().enumerate().skip(unique_source_count) {
            let source = group[0];
            let base = source
                .render_instance
                .map_or([0.0; 3], |instance| instance.translation);
            let placement_start = placements.len() as u32;
            for hatch in group {
                let translation = hatch
                    .render_instance
                    .map_or([0.0; 3], |instance| instance.translation);
                let delta = [translation[0] - base[0], translation[1] - base[1]];
                let delta_z = translation[2] - base[2];
                let high = [delta[0] as f32, delta[1] as f32];
                placements.push(HatchPlacement {
                    translation: high,
                    translation_low: [
                        (delta[0] - high[0] as f64) as f32,
                        (delta[1] - high[1] as f64) as f32,
                    ],
                    draw_depth: hatch.draw_depth,
                    visible: 1,
                    translation_z: delta_z as f32,
                });
                instance_sizes.push(if level[source_index] {
                    world_aabb(&instances[source_index], delta)
                } else {
                    OFF_GROUND_AABB
                });
                instance_aabbs.push(if on_ground[source_index] && delta_z == 0.0 {
                    world_aabb(&instances[source_index], delta)
                } else {
                    OFF_GROUND_AABB
                });
            }
            if !mesh_ranges[source_index].is_empty() {
                draws.push((
                    mesh_ranges[source_index].clone(),
                    placement_start..placements.len() as u32,
                ));
            }
        }

        let visibility: Vec<u32> = instances.iter().map(|instance| instance.visible).collect();
        let limits = device.limits();
        let buffer_fits = |count: usize, stride: usize| {
            (count as u64).saturating_mul(stride as u64) <= limits.max_buffer_size
        };
        let storage_fits = |count: usize, stride: usize| {
            (count as u64).saturating_mul(stride as u64) <= limits.max_storage_buffer_binding_size
        };
        if !buffer_fits(verts.len(), std::mem::size_of::<HatchVertex>())
            || !buffer_fits(indices.len(), std::mem::size_of::<u32>())
            || !buffer_fits(placements.len(), std::mem::size_of::<HatchPlacement>())
            || !storage_fits(instances.len(), std::mem::size_of::<HatchInstance>())
            || !storage_fits(families.len(), std::mem::size_of::<LineFamilyGpu>())
            || !storage_fits(dashes.len(), std::mem::size_of::<f32>())
            || !storage_fits(visibility.len(), std::mem::size_of::<u32>())
        {
            return None;
        }

        let packed_ms = chunk_started.map(|started| started.elapsed().as_secs_f64() * 1000.0);
        let vertex_buffer = crate::scene::pipeline::gpu_upload::upload_buffer(
            device,
            queue,
            "hatch.vertex",
            &verts,
            wgpu::BufferUsages::VERTEX,
        );
        let index_buffer = crate::scene::pipeline::gpu_upload::upload_buffer(
            device,
            queue,
            "hatch.index",
            &indices,
            wgpu::BufferUsages::INDEX,
        );
        let placement_buffer = crate::scene::pipeline::gpu_upload::upload_buffer(
            device,
            queue,
            "hatch.placements",
            &placements,
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        );
        let instance_buffer = crate::scene::pipeline::gpu_upload::upload_buffer(
            device,
            queue,
            "hatch.instances",
            &instances,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        let family_buffer = crate::scene::pipeline::gpu_upload::upload_buffer(
            device,
            queue,
            "hatch.families",
            &families,
            wgpu::BufferUsages::STORAGE,
        );
        let dash_buffer = crate::scene::pipeline::gpu_upload::upload_buffer(
            device,
            queue,
            "hatch.dashes",
            &dashes,
            wgpu::BufferUsages::STORAGE,
        );

        let visibility_buffer = crate::scene::pipeline::gpu_upload::upload_buffer(
            device,
            queue,
            "hatch.visibility",
            &visibility,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hatch.bg"),
            layout: bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: instance_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: family_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: dash_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: visibility_buffer.as_entire_binding(),
                },
            ],
        });
        let source_aabbs = instances
            .iter()
            .zip(&on_ground)
            .map(|(inst, &on_ground)| {
                if on_ground {
                    world_aabb(inst, [0.0; 2])
                } else {
                    OFF_GROUND_AABB
                }
            })
            .collect();
        let source_sizes = instances
            .iter()
            .zip(&level)
            .map(|(inst, &level)| {
                if level {
                    world_aabb(inst, [0.0; 2])
                } else {
                    OFF_GROUND_AABB
                }
            })
            .collect();

        if let Some(started) = chunk_started {
            crate::perf_record!(
                "[perf] hatch-chunk meshes={:.1}ms packed={:.1}ms total={:.1}ms hatches={} sources={} triangulated={}",
                meshes_ms.unwrap_or(0.0),
                packed_ms.unwrap_or(0.0),
                started.elapsed().as_secs_f64() * 1000.0,
                hatches.len(),
                groups.len(),
                triangulated,
            );
        }
        Some(Self {
            vertex_buffer,
            index_buffer,
            placement_buffer,
            draws,
            instance_buffer,
            family_buffer,
            dash_buffer,
            visibility_buffer,
            bind_group,
            instance_count: instances.len() as u32,
            placements,
            source_visibility: visibility,
            source_aabbs,
            source_sizes,
            unique_source_count,
            instance_aabbs,
            instance_sizes,
        })
    }

    /// Push the CPU `visibility` slice to GPU. Call when any
    /// element changes (typically per-frame from compute_hatch_lod).
    /// The same fills for another viewport: geometry, instance, family and
    /// dash buffers are shared; the per-view placement and visibility flags
    /// (written by that view's LOD pass) get buffers of its own.
    pub(super) fn share_for_view(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let placement_buffer = crate::scene::pipeline::gpu_upload::upload_buffer(
            device,
            queue,
            "hatch.placements",
            &self.placements,
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        );
        let visibility_buffer = crate::scene::pipeline::gpu_upload::upload_buffer(
            device,
            queue,
            "hatch.visibility",
            &self.source_visibility,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hatch.bg"),
            layout: bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.instance_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.family_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.dash_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: visibility_buffer.as_entire_binding(),
                },
            ],
        });
        Self {
            vertex_buffer: self.vertex_buffer.clone(),
            index_buffer: self.index_buffer.clone(),
            placement_buffer,
            draws: self.draws.clone(),
            instance_buffer: self.instance_buffer.clone(),
            family_buffer: self.family_buffer.clone(),
            dash_buffer: self.dash_buffer.clone(),
            visibility_buffer,
            bind_group,
            instance_count: self.instance_count,
            placements: self.placements.clone(),
            source_visibility: self.source_visibility.clone(),
            source_aabbs: self.source_aabbs.clone(),
            source_sizes: self.source_sizes.clone(),
            unique_source_count: self.unique_source_count,
            instance_aabbs: self.instance_aabbs.clone(),
            instance_sizes: self.instance_sizes.clone(),
        }
    }

    pub(super) fn upload_visibility(&self, queue: &wgpu::Queue) {
        queue.write_buffer(
            &self.placement_buffer,
            0,
            bytemuck::cast_slice(&self.placements),
        );
        queue.write_buffer(
            &self.visibility_buffer,
            0,
            bytemuck::cast_slice(&self.source_visibility),
        );
    }

    /// Shared layout for instance, family, dash, and visibility storage.
    #[allow(dead_code)]
    pub(super) fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        let entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        crate::scene::pipeline::shared_bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
            label: Some("hatch.bgl"),
            entries: &[entry(0), entry(1), entry(2), entry(3)],
        })
    }
}

impl LineFamilyGpu {
    fn default_filler() -> Self {
        Self {
            cos_a: 1.0,
            sin_a: 0.0,
            x0: 0.0,
            y0: 0.0,
            dx: 1.0,
            dy: 0.0,
            perp_step: 1.0,
            along_step: 1.0,
            line_width: 0.0,
            period: 0.0,
            n_dashes: 0,
            dash_offset: 0,
        }
    }
}

// PatFamily is re-exported by hatch_model so we don't need to import
// it explicitly anywhere else — but rust needs the type referenced to
// confirm the layout assumption above.
#[allow(dead_code)]
fn _assert_patfamily_fields(f: &PatFamily) -> (f32, f32, f32) {
    (f.angle_deg, f.x0, f.y0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fill a few units across, far from the origin. Its cull box must keep
    /// its real size and place: an f32 sum of anchor and local box rounds it
    /// to the f32 step there (32 in X, 512 in Y), so the box collapses to zero
    /// size and the fill shows as a dot at every zoom.
    #[test]
    fn small_fill_far_from_origin_keeps_its_cull_box() {
        let origin = [334_050_775.121_066, 6_218_261_561.703_455];
        let (high, low) = split_origin_ds(origin);
        let mut instance: HatchInstance = bytemuck::Zeroable::zeroed();
        instance.world_origin = high;
        instance.world_origin_low = low;
        instance.aabb = [-5.596, -2.926, 5.596, 2.926];

        for offset in [[0.0, 0.0], [1_000.25, -2_000.5]] {
            let aabb = world_aabb(&instance, offset);
            let expected = [
                origin[0] + offset[0] - 5.596,
                origin[1] + offset[1] - 2.926,
                origin[0] + offset[0] + 5.596,
                origin[1] + offset[1] + 2.926,
            ];
            for (actual, expected) in aabb.iter().zip(expected) {
                assert!(
                    (actual - expected).abs() < 1e-3,
                    "offset {offset:?}: {aabb:?} != {expected:?}"
                );
            }

            // 60 units across 512 px, centred on the fill: it covers about
            // 95 x 50 px, so the cull must draw it.
            let view_rot = glam::Mat4::from_scale(glam::Vec3::new(2.0 / 60.0, 2.0 / 60.0, 1e-6));
            let eye = glam::DVec3::new(origin[0] + offset[0], origin[1] + offset[1], 0.0);
            assert!(!crate::scene::pipeline::aabb_below_pixel(
                aabb, view_rot, eye, 512, 512, 2.0
            ));
            assert!(!crate::scene::pipeline::aabb_offscreen(
                aabb, view_rot, eye, 512, 512
            ));
        }
    }
}
